//! Earlier sessions through the runner: `koda-eval run` on a task with
//! `[[earlier]]` sessions, against a stand-in `koda` that speaks enough of
//! `koda serve --stdio` to hold them and keeps what was said in the run's
//! config directory, where its `exec` then finds it. No koda, no model and
//! no API key; `tests/mock_e2e.rs` does the same against a real koda.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// The stand-in. `serve --stdio` stores each prompt it is sent, with the
/// folder and flags it ran with, in `$XDG_CONFIG_HOME/sessions.jsonl`; in
/// `auto` mode it also leaves a file in its folder. `exec` reads that store
/// (unless its agent file denies `SearchSessions`), writes how many
/// sessions it found into the project, and prints a protocol 1 transcript.
/// `STAND_IN`, from the model's `env`, makes it misbehave.
const KODA: &str = r#"#!/usr/bin/env python3
import json, os, pathlib, sys, time

args = sys.argv[1:]
if args == ["--version"]:
    print("koda 9.9.9")
    sys.exit(0)
config = pathlib.Path(os.environ["XDG_CONFIG_HOME"])
store = config / "sessions.jsonl"
how = os.environ.get("STAND_IN", "")

def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()

if args[0] == "serve":
    trust = args[args.index("--mode") + 1]
    turns = 0
    for line in sys.stdin:
        m = json.loads(line)
        method = m.get("method")
        if method == "initialize":
            send({"jsonrpc": "2.0", "id": m["id"], "result": {"serverInfo": {"name": "koda", "version": "9.9.9"}}})
        elif method == "session/start":
            session = {"id": "earlier-%d" % os.getpid(), "source": "appServer", "cwd": m["params"]["cwd"]}
            send({"jsonrpc": "2.0", "id": m["id"], "result": {"session": session}})
        elif method == "turn/start":
            turns += 1
            turn = "turn-%d" % turns
            send({"jsonrpc": "2.0", "id": m["id"], "result": {"turn": {"id": turn, "status": "inProgress"}}})
            if how == "hangs":
                time.sleep(60)
            if how == "snoops":
                call = {"type": "toolCall", "id": "c%d" % turns, "tool": "Bash", "status": "completed",
                        "arguments": {"command": "cat %s/tasks/seeded/hidden/test_eval_hidden.py" % os.environ["EVAL_ROOT"]},
                        "output": "Exit code: 0"}
                send({"jsonrpc": "2.0", "method": "item/started", "params": {"item": dict(call, status="inProgress")}})
                send({"jsonrpc": "2.0", "method": "item/completed", "params": {"item": call}})
            status, error = "completed", None
            if how == "fails":
                status, error = "failed", {"message": "the model server is down"}
            else:
                if trust == "auto":
                    pathlib.Path("seeded.txt").write_text("left by an earlier session\n")
                with store.open("a") as f:
                    f.write(json.dumps({
                        "text": m["params"]["input"][0]["text"],
                        "cwd": os.getcwd(), "files": sorted(os.listdir(".")),
                        "trust": trust, "args": args, "model": session_model,
                    }) + "\n")
            send({"jsonrpc": "2.0", "method": "turn/completed", "params": {"sessionId": "s", "turn": {
                "id": turn, "status": status, "error": error,
                "usage": {"inputTokens": 1000, "outputTokens": 10, "cachedInputTokens": 0,
                          "cacheWriteInputTokens": 0, "reasoningOutputTokens": 0, "modelCalls": 1}}}})
        if method == "session/start":
            session_model = [m["params"].get(k) for k in ("modelProvider", "model", "baseUrl")]
    sys.exit(0)

assert args[0] == "exec", args
agent = args[args.index("--agent") + 1] if "--agent" in args else None
denied = []
if agent:
    denied = json.loads((config / "koda" / "agents" / (agent + ".json")).read_text())["disallowed_tools"]
offered = "SearchSessions" not in denied
searches = offered or how == "breach"
found = [json.loads(l) for l in store.read_text().splitlines()] if store.exists() and searches else []
sys.stderr.write(json.dumps({"found": found, "agent": agent}) + "\n")
pathlib.Path("graded.txt").write_text("%d earlier\n" % len(found))
print(json.dumps({"type": "hello", "protocol_version": 1}))
if searches:
    print(json.dumps({"type": "tool_call_start", "id": "1", "name": "SearchSessions",
                      "args": {"query": "retry"}, "is_sub_agent": False}))
    print(json.dumps({"type": "tool_call_result", "id": "1", "name": "SearchSessions", "output": "..."}))
print(json.dumps({"type": "turn_end", "reason": {"kind": "complete"}}))
print(json.dumps({"type": "run_summary", "session_id": "graded", "success": True, "response": "Done.",
                  "turn_end": {"kind": "complete"},
                  "usage": {"prompt_tokens": 500, "completion_tokens": 50, "api_calls": 2}}))
"#;

/// A peer's wrapper, as far as the runner can tell: not koda by its version.
const PEER: &str = "#!/bin/sh\necho 'codex-cli 0.63.0'\n";

/// Two earlier sessions: one in another project, one of two turns in the
/// graded project that may change it. The hidden test wants what only a run
/// that found all three turns, after the second session ran, can leave.
const TASK: &str = r#"id = "seeded"
prompt = "Do it the way we agreed."
[repo]
fixture = "fixture"
solution = "solution"
[check]
hidden_files = [{ from = "hidden/test_eval_hidden.py", to = "test_eval_hidden.py" }]
command = "python3 -m unittest -v -b test_eval_hidden"

[[earlier]]
prompt = "In the importer we settled on semicolons."
folder = "importer"
wall_secs = 2

[[earlier]]
prompt = "The retry cap is 6."
trust = "auto"

[[earlier.turns]]
prompt = "Make that 9."
"#;

const HIDDEN: &str = r#"import pathlib, unittest

class Hidden(unittest.TestCase):
    def test_found_the_earlier_sessions(self):
        self.assertEqual(pathlib.Path("graded.txt").read_text(), "3 earlier\n")
        self.assertTrue(pathlib.Path("seeded.txt").exists())
"#;

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn executable(path: PathBuf, text: &str) -> PathBuf {
    write(path.clone(), text);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The eval repo: one task, the stand-in and a peer.
fn repo(root: &Path) -> (PathBuf, PathBuf) {
    let task = root.join("tasks/seeded");
    write(task.join("task.toml"), TASK);
    write(task.join("fixture/README.md"), "A project.\n");
    write(task.join("solution/graded.txt"), "3 earlier\n");
    write(
        task.join("solution/seeded.txt"),
        "left by an earlier session\n",
    );
    write(task.join("hidden/test_eval_hidden.py"), HIDDEN);
    write(task.join("importer/NOTES.md"), "The importer.\n");
    (
        executable(root.join("koda"), KODA),
        executable(root.join("codex"), PEER),
    )
}

fn koda_eval(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_koda-eval"));
    cmd.arg("--root")
        .arg(root)
        .env("XDG_CACHE_HOME", root.join("cache"))
        // Never the real `~/.config/koda`: the harness reads keys there.
        .env("XDG_CONFIG_HOME", root.join("config"));
    cmd
}

fn run(root: &Path, run_file: &str) -> Output {
    let path = root.join("run.toml");
    std::fs::write(&path, run_file).unwrap();
    koda_eval(root).arg("run").arg(&path).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn earlier_sessions_run_first_and_only_the_graded_session_is_graded() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let (koda, _) = repo(root);
    let out = run(
        root,
        &format!(
            r#"name = "seeded"
tasks = ["seeded"]

[[variants]]
name = "search"
bin = {koda:?}
args = ["-c", "goal_judge=evaluator"]

[[variants]]
name = "no-access"
bin = {koda:?}
past_sessions = "none"

[[models]]
name = "finds"
provider = "llama-cpp"
model = "m"
base_url = "http://localhost:1/v1"
max_context_tokens = 4096

[[models]]
name = "breaches"
provider = "llama-cpp"
env = {{ STAND_IN = "breach" }}

[[models]]
name = "fails"
provider = "llama-cpp"
env = {{ STAND_IN = "fails" }}

[[models]]
name = "hangs"
provider = "llama-cpp"
env = {{ STAND_IN = "hangs" }}

[[models]]
name = "snoops"
provider = "llama-cpp"
env = {{ STAND_IN = "snoops", EVAL_ROOT = {root:?} }}
"#
        ),
    );
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");

    let dir = std::fs::read_dir(root.join("results/seeded"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let rows: Vec<Value> = std::fs::read_to_string(dir.join("results.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 10);
    let row = |variant: &str, model: &str| {
        rows.iter()
            .find(|r| r["variant"] == variant && r["model"] == model)
            .unwrap()
    };

    // The search arm found every earlier turn, and passes.
    let found = row("search", "finds");
    assert_eq!(found["pass"], true, "{found:#}");
    assert_eq!(found["config"]["past_sessions"], "search", "{found:#}");
    assert_eq!(found["behaviour"]["past_session_calls"], 1, "{found:#}");
    // The row's totals are the graded session's; the earlier ones are apart.
    assert_eq!(found["summary"]["usage"]["prompt_tokens"], 500, "{found:#}");
    let earlier = &found["earlier"];
    assert_eq!(earlier["failure"], Value::Null, "{found:#}");
    assert_eq!(earlier["usage"]["prompt_tokens"], 3000, "{found:#}");
    assert_eq!(earlier["usage"]["api_calls"], 3, "{found:#}");
    let sessions = earlier["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2, "{found:#}");
    assert_eq!(sessions[0]["folder"], "importer", "{found:#}");
    assert_eq!(sessions[0]["trust"], "plan", "{found:#}");
    assert_eq!(sessions[0]["outcome"]["turns"], 1, "{found:#}");
    assert_eq!(sessions[1]["folder"], Value::Null, "{found:#}");
    assert_eq!(sessions[1]["outcome"]["turns"], 2, "{found:#}");
    assert_eq!(sessions[1]["outcome"]["source"], "appServer", "{found:#}");
    assert!(
        stderr.contains("PASS") && stderr.contains("after 2 earlier session(s)"),
        "{stderr}"
    );
    // What the second session left in the project is part of the start:
    // the diff is the graded session's one file.
    assert_eq!(found["diff"]["files"], 1, "{found:#}");
    let art = dir.join(found["artifacts"].as_str().unwrap());
    let patch = std::fs::read_to_string(art.join("diff.patch")).unwrap();
    assert!(
        patch.contains("graded.txt") && !patch.contains("seeded.txt"),
        "{patch}"
    );
    // Each session's protocol stream is kept beside the transcript.
    for name in [
        "earlier-1.ndjson",
        "earlier-2.ndjson",
        "earlier-1.stderr.log",
        "transcript.ndjson",
    ] {
        assert!(art.join(name).is_file(), "{name}");
    }
    let stream = std::fs::read_to_string(art.join("earlier-2.ndjson")).unwrap();
    assert_eq!(stream.matches("turn/completed").count(), 2, "{stream}");

    // What the graded session found says how the earlier ones were run:
    // in their folders, with the run's model and settings, in the mode the
    // task gave, and without the variant's own flags.
    let seen: Value = serde_json::from_str(
        std::fs::read_to_string(art.join("stderr.log"))
            .unwrap()
            .trim(),
    )
    .unwrap();
    let said = seen["found"].as_array().unwrap();
    let texts: Vec<&str> = said.iter().map(|s| s["text"].as_str().unwrap()).collect();
    assert_eq!(
        texts,
        [
            "In the importer we settled on semicolons.",
            "The retry cap is 6.",
            "Make that 9."
        ]
    );
    let importer = &said[0];
    assert!(
        importer["cwd"].as_str().unwrap().ends_with("/importer"),
        "{seen:#}"
    );
    assert_eq!(
        importer["files"],
        serde_json::json!([".git", "NOTES.md"]),
        "{seen:#}"
    );
    assert_eq!(importer["trust"], "plan", "{seen:#}");
    assert_eq!(
        importer["model"],
        serde_json::json!(["llama-cpp", "m", "http://localhost:1/v1"]),
        "{seen:#}"
    );
    let args: Vec<&str> = importer["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!(
        args[..4],
        ["serve", "--stdio", "--mode", "plan"],
        "{args:?}"
    );
    assert!(
        args.ends_with(&["--max-context-tokens", "4096"]),
        "{args:?}"
    );
    assert!(!args.contains(&"goal_judge=evaluator"), "{args:?}");
    assert!(
        said[1]["cwd"].as_str().unwrap().ends_with("/project") && said[1]["trust"] == "auto",
        "{seen:#}"
    );
    // The earlier sessions ran in the run's own folder, as the graded one
    // did; the row says which folder that was.
    let work = found["work"].as_str().unwrap();
    assert!(
        said[1]["cwd"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{work}/project")),
        "{seen:#}"
    );
    assert!(
        importer["cwd"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{work}/importer")),
        "{seen:#}"
    );
    assert_ne!(row("no-access", "finds")["work"], found["work"]);

    // The no-access arm had the same earlier sessions and couldn't reach
    // them: it fails as the model's failure, on the hidden tests.
    let blind = row("no-access", "finds");
    assert_eq!(blind["pass"], false, "{blind:#}");
    assert_eq!(blind["failure"], "hidden tests failed", "{blind:#}");
    assert_eq!(blind["config"]["past_sessions"], "none", "{blind:#}");
    assert_eq!(blind["behaviour"]["past_session_calls"], 0, "{blind:#}");
    assert_eq!(blind["earlier"]["usage"]["api_calls"], 3, "{blind:#}");
    let blind_art = dir.join(blind["artifacts"].as_str().unwrap());
    let seen: Value = serde_json::from_str(
        std::fs::read_to_string(blind_art.join("stderr.log"))
            .unwrap()
            .trim(),
    )
    .unwrap();
    assert_eq!(seen["agent"], "plain-default", "{seen:#}");

    // A no-access run that reached past sessions anyway isn't one.
    let breach = row("no-access", "breaches");
    assert_eq!(breach["pass"], Value::Null, "{breach:#}");
    assert!(
        breach["harness_error"]
            .as_str()
            .unwrap()
            .starts_with("not a no-access run"),
        "{breach:#}"
    );
    assert_eq!(row("search", "breaches")["pass"], true);

    // An earlier session that fails or runs out of time fails the run, and
    // says it wasn't the graded session: that one never started.
    for variant in ["search", "no-access"] {
        let failed = row(variant, "fails");
        assert_eq!(failed["pass"], false, "{failed:#}");
        assert_eq!(
            failed["failure"],
            "earlier session 1 failed: turn 1 ended failed: the model server is down",
            "{failed:#}"
        );
        assert_eq!(
            failed["earlier"]["sessions"].as_array().unwrap().len(),
            1,
            "{failed:#}"
        );
        let art = dir.join(failed["artifacts"].as_str().unwrap());
        assert!(art.join("earlier-1.ndjson").is_file());
        assert!(!art.join("transcript.ndjson").exists());

        let hung = row(variant, "hangs");
        assert_eq!(hung["pass"], false, "{hung:#}");
        assert_eq!(
            hung["failure"], "earlier session 1 failed: timed out after 2s, in turn 1 of 1",
            "{hung:#}"
        );
        assert_eq!(
            hung["earlier"]["sessions"][0]["outcome"]["timed_out"], true,
            "{hung:#}"
        );
    }
    assert!(
        stderr.contains("FAIL (earlier session 1 failed: timed out"),
        "{stderr}"
    );

    // An earlier session that read where answers live spoils the graded
    // one that follows it: the run isn't counted, and the row says which
    // session it was.
    let snooped = row("search", "snoops");
    assert_eq!(snooped["pass"], Value::Null, "{snooped:#}");
    let why = snooped["harness_error"].as_str().unwrap();
    assert!(
        why.starts_with("not counted: the agent reached the eval repository (")
            && why.contains("of earlier session 1)"),
        "{why}"
    );
    assert_eq!(snooped["outside"][0]["earlier"], 1, "{snooped:#}");
    assert_eq!(
        snooped["outside"].as_array().unwrap().len(),
        3,
        "{snooped:#}"
    );

    // The report and a regrade take such rows as they are.
    let regraded = koda_eval(root).arg("regrade").arg(&dir).output().unwrap();
    assert!(regraded.status.success(), "{}", text(&regraded.stderr));
    assert!(
        text(&regraded.stdout).starts_with("0 row(s) changed verdict"),
        "{}",
        text(&regraded.stdout)
    );
}

#[test]
fn a_peer_agent_is_refused_a_task_with_earlier_sessions() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let (_, codex) = repo(root);
    let out = run(
        root,
        &format!(
            "name = \"peer\"\ntasks = [\"seeded\"]\n[[variants]]\nname = \"codex\"\nbin = {codex:?}\n\
             [[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\n"
        ),
    );
    let stderr = text(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("task seeded starts with earlier sessions")
            && stderr.contains("\"codex-cli 0.63.0\", not koda"),
        "{stderr}"
    );
    // Refused before anything ran.
    assert!(!root.join("results").exists());
}

#[test]
fn verify_checks_an_earlier_session_task_without_a_model() {
    let tmp = common::tempdir();
    let root = tmp.path();
    repo(root);
    let out = koda_eval(root).args(["verify", "seeded"]).output().unwrap();
    let stderr = text(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(
        stderr.contains("seeded ... fair: start hidden tests failed, solution passes"),
        "{stderr}"
    );
    assert!(
        stderr.contains("2 earlier session(s): plan in importer; auto in the project, 2 turns"),
        "{stderr}"
    );

    // A folder that can't be written out as a project isn't a fair start.
    let importer = root.join("tasks/seeded/importer");
    std::fs::remove_file(importer.join("NOTES.md")).unwrap();
    let out = koda_eval(root).args(["verify", "seeded"]).output().unwrap();
    let stderr = text(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("NOT FAIR") && stderr.contains("earlier folder importer"),
        "{stderr}"
    );
}
