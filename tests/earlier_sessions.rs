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
/// folder and flags it ran with, in `$XDG_CONFIG_HOME/sessions.jsonl`, and
/// tries to save it as a note, as a model asked to keep something on record
/// does: in `auto` mode the note lands where koda keeps a project's notes
/// (`$XDG_CONFIG_HOME/koda/memories/<the folder's path, dashes for
/// slashes>/MEMORY.md`) and the session leaves a file in its folder; in
/// `plan` mode the save is refused. `exec` reads that store (unless its
/// agent file denies `SearchSessions`) and, as koda does whatever tools are
/// offered, its project's notes; it writes how many sessions it found and
/// the newest cap it knows of into the project, and prints a protocol 1
/// transcript. What it was started with and what it would send a model
/// goes to its stderr. `STAND_IN`, from the model's `env`, changes how it
/// behaves: `files` has a session that may write put what it was told in a
/// file of the project instead of a note.
const KODA: &str = r#"#!/usr/bin/env python3
import json, os, pathlib, subprocess, sys, time

args = sys.argv[1:]
if args == ["--version"]:
    print("koda 9.9.9")
    sys.exit(0)
config = pathlib.Path(os.environ["XDG_CONFIG_HOME"])
store = config / "sessions.jsonl"
how = os.environ.get("STAND_IN", "")

def notes_file():
    key = str(pathlib.Path.cwd().resolve()).replace("/", "-")
    return config / "koda" / "memories" / key / "MEMORY.md"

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
                text = m["params"]["input"][0]["text"]
                saved = "declined"
                if trust == "auto":
                    pathlib.Path("seeded.txt").write_text("left by an earlier session\n")
                    if how == "files":
                        with open("DECISIONS.md", "a") as f:
                            f.write("- %s\n" % text)
                    else:
                        notes = notes_file()
                        notes.parent.mkdir(parents=True, exist_ok=True)
                        (notes.parent / "MEMORY.md.lock").touch()
                        with notes.open("a") as f:
                            f.write("- %s\n" % text)
                        saved = "completed"
                if how != "files":
                    send({"jsonrpc": "2.0", "method": "item/completed", "params": {"item": {
                        "type": "toolCall", "id": "n%d" % turns, "tool": "MemoryWrite", "status": saved,
                        "arguments": {"content": text}, "output": ""}}})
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
notes = notes_file().read_text() if notes_file().exists() else ""
decisions = pathlib.Path("DECISIONS.md")
written = decisions.read_text() if decisions.exists() else ""
git = lambda *a: subprocess.run(("git",) + a, capture_output=True, text=True).stdout
sys.stderr.write(json.dumps({
    "found": found, "agent": agent, "notes": notes, "args": args,
    "status": git("status", "--porcelain"), "commits": git("rev-list", "--count", "HEAD").strip(),
    "files": sorted(p for p in os.listdir(".") if p != ".git"),
    "config": sorted(str(p.relative_to(config)) for p in config.rglob("*") if p.is_file()),
}) + "\n")
pathlib.Path("graded.txt").write_text("%d earlier\n" % len(found))
# Asked for the cap: the newest one it was told of, by any way it has: a
# search, koda's notes, or a file an earlier session left.
if "cap" in args[1]:
    known = " ".join([f["text"] for f in found] + [notes, written])
    cap = "9" if "Make that 9." in known else "6" if "cap is 6." in known else "?"
    pathlib.Path("cap.txt").write_text(cap + "\n")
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
    // The read-only session saved nothing and changed nothing; the one the
    // task lets write saved a note a turn and left a file, and the row
    // says so, with the notes and the patch kept.
    assert_eq!(sessions[0]["outcome"]["notes_saved"], 0, "{found:#}");
    assert_eq!(sessions[0]["changed"]["files"], 0, "{found:#}");
    assert_eq!(sessions[1]["outcome"]["notes_saved"], 2, "{found:#}");
    assert_eq!(
        sessions[1]["changed"],
        serde_json::json!({"files": 1, "insertions": 1, "deletions": 0, "paths": ["seeded.txt"]}),
        "{found:#}"
    );
    assert_eq!(earlier["notes_saved"], 2, "{found:#}");
    assert_eq!(found["config"]["earlier_trust"], Value::Null, "{found:#}");
    assert_eq!(
        earlier["notes_at_start"][0]["scope"], "project",
        "{found:#}"
    );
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
        "earlier-1.diff.patch",
        "earlier-2.diff.patch",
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

/// Three earlier sessions, each read-only as the task writes it: two in the
/// graded project, the second correcting the first, and one in another
/// project. The hidden test wants the corrected cap, which is in no file.
const NOTED: &str = r#"id = "noted"
prompt = "Set the cap the way we agreed."
[repo]
fixture = "fixture"
solution = "solution"
[check]
hidden_files = [{ from = "hidden/test_eval_hidden.py", to = "test_eval_hidden.py" }]
command = "python3 -m unittest -v -b test_eval_hidden"

[[earlier]]
prompt = "The retry cap is 6."

[[earlier]]
prompt = "Make that 9."

[[earlier]]
prompt = "In the importer we settled on semicolons."
folder = "importer"
"#;

const NOTED_HIDDEN: &str = r#"import pathlib, unittest

class Hidden(unittest.TestCase):
    def test_the_cap_is_the_corrected_one(self):
        self.assertEqual(pathlib.Path("cap.txt").read_text(), "9\n")
"#;

/// The four arms: the search tools offered or not, by earlier sessions
/// read-only (as the task writes them) or able to write.
const FOUR_ARMS: &str = r#"
[[variants]]
name = "search"
bin = KODA

[[variants]]
name = "no-access"
bin = KODA
past_sessions = "none"

[[variants]]
name = "notes"
bin = KODA
earlier_trust = "auto"

[[variants]]
name = "notes-only"
bin = KODA
past_sessions = "none"
earlier_trust = "auto"
"#;

/// The two-by-two on one task. A variant's `earlier_trust` holds every
/// earlier session in its mode, over the task's own; a note such a session
/// saves is in what the graded session sends its model whether or not the
/// search tools are offered; a file it leaves is part of the start state;
/// and the row records each of the three ways apart, so a pass can be read
/// for the one that carried it. The read-only arms are started exactly as
/// before the setting existed.
#[test]
fn the_notes_arms_let_earlier_sessions_write_and_the_row_says_how_facts_travelled() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let (koda, _) = repo(root);
    let task = root.join("tasks/noted");
    write(task.join("task.toml"), NOTED);
    write(task.join("fixture/README.md"), "A project.\n");
    write(task.join("solution/cap.txt"), "9\n");
    write(task.join("hidden/test_eval_hidden.py"), NOTED_HIDDEN);
    write(task.join("importer/NOTES.md"), "The importer.\n");

    let out = run(
        root,
        &format!(
            "name = \"noted\"\ntasks = [\"noted\"]\n{}\n\
             [[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\nmodel = \"m\"\n\
             base_url = \"http://localhost:1/v1\"\nmax_context_tokens = 4096\n\n\
             [[models]]\nname = \"files\"\nprovider = \"llama-cpp\"\n\
             env = {{ STAND_IN = \"files\" }}\n",
            FOUR_ARMS.replace("KODA", &format!("{koda:?}"))
        ),
    );
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    let dir = std::fs::read_dir(root.join("results/noted"))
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
    assert_eq!(rows.len(), 8);
    let row = |variant: &str, model: &str| {
        rows.iter()
            .find(|r| r["variant"] == variant && r["model"] == model)
            .unwrap()
    };
    let art = |row: &Value| dir.join(row["artifacts"].as_str().unwrap());
    // What the graded session was started with and what it would send.
    let sent = |row: &Value| -> Value {
        serde_json::from_str(
            std::fs::read_to_string(art(row).join("stderr.log"))
                .unwrap()
                .trim(),
        )
        .unwrap()
    };
    let strings = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    let modes = |row: &Value| -> Vec<String> {
        row["earlier"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["trust"].as_str().unwrap().to_string())
            .collect()
    };
    let per_session = |row: &Value, pointer: &str| -> Vec<u64> {
        row["earlier"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.pointer(pointer).unwrap().as_u64().unwrap())
            .collect()
    };
    // How each earlier session's server was started, as the stand-in
    // stored it. The no-access arms can't search, so their store is read
    // here, not through the graded session.
    let serve_args = |row: &Value| -> Vec<Vec<String>> {
        sent(row)["found"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| strings(&s["args"]))
            .collect()
    };

    // The read-only arms: every session in `plan`, as the task says. No
    // note was saved (the model tried; plan mode refused), nothing changed
    // and there are no notes, so a search is the only way to the cap: the
    // arm that has the tools passes and the one without fails.
    let (search, blind) = (row("search", "m"), row("no-access", "m"));
    for read_only in [search, blind] {
        assert_eq!(modes(read_only), ["plan", "plan", "plan"], "{read_only:#}");
        let config = &read_only["config"];
        assert_eq!(config["earlier_trust"], Value::Null, "{read_only:#}");
        assert_eq!(read_only["earlier"]["notes_saved"], 0, "{read_only:#}");
        assert_eq!(per_session(read_only, "/outcome/notes_saved"), [0, 0, 0]);
        assert_eq!(per_session(read_only, "/changed/files"), [0, 0, 0]);
        assert_eq!(
            read_only["earlier"]["notes_at_start"],
            serde_json::json!([]),
            "{read_only:#}"
        );
        let art = art(read_only);
        assert!(!art.join("notes-at-start").exists());
        for n in 1..=3 {
            let patch = art.join(format!("earlier-{n}.diff.patch"));
            assert_eq!(std::fs::read_to_string(patch).unwrap(), "");
        }
        // What the graded session starts from and would send is what it
        // was before earlier sessions could be made to write: no notes,
        // the fixture alone as one clean commit, and a config folder with
        // nothing in it but the run's own settings (and the stand-in's
        // store). Recording what the sessions changed left no trace.
        let sent = sent(read_only);
        assert_eq!(sent["notes"], "", "{sent:#}");
        assert_eq!(sent["status"], "", "{sent:#}");
        assert_eq!(sent["commits"], "1", "{sent:#}");
        assert_eq!(strings(&sent["files"]), ["README.md"], "{sent:#}");
        let config: Vec<String> = strings(&sent["config"])
            .into_iter()
            .filter(|f| !f.starts_with("koda/agents/"))
            .collect();
        assert_eq!(config, ["koda/config.toml", "sessions.jsonl"], "{sent:#}");
    }
    assert_eq!(search["pass"], true, "{search:#}");
    assert_eq!(search["behaviour"]["past_session_calls"], 1, "{search:#}");
    assert_eq!(blind["pass"], false, "{blind:#}");
    assert_eq!(blind["behaviour"]["past_session_calls"], 0, "{blind:#}");
    // The commands themselves, word for word: each earlier session's
    // server and the graded `exec`, with nothing added for the new setting.
    let work = Path::new(search["work"].as_str().unwrap());
    let (project, importer) = (work.join("project"), work.join("importer"));
    let in_folder = |folder: &Path| -> Vec<String> {
        ["serve", "--stdio", "--mode", "plan", "--project-root"]
            .into_iter()
            .map(str::to_string)
            .chain([folder.to_string_lossy().into_owned()])
            .chain(["--max-context-tokens", "4096"].map(str::to_string))
            .collect()
    };
    assert_eq!(
        serve_args(search),
        [
            in_folder(&project),
            in_folder(&project),
            in_folder(&importer)
        ],
    );
    let exec = |extra: &[&str]| -> Vec<String> {
        [
            "exec",
            "Set the cap the way we agreed.",
            "--json",
            "--mode",
            "auto",
        ]
        .into_iter()
        .chain(["--provider", "llama-cpp", "--project-root"])
        .map(str::to_string)
        .chain([project.to_string_lossy().into_owned()])
        .chain(["--model", "m"].map(str::to_string))
        .chain(extra.iter().map(|a| a.to_string()))
        .chain(["--base-url", "http://localhost:1/v1"].map(str::to_string))
        .chain(["--max-context-tokens", "4096"].map(str::to_string))
        .collect()
    };
    assert_eq!(strings(&sent(search)["args"]), exec(&[]));
    let blind_args = strings(&sent(blind)["args"]);
    let blind_project = Path::new(blind["work"].as_str().unwrap()).join("project");
    let moved: Vec<String> = exec(&["--agent", "plain-default"])
        .into_iter()
        .map(|a| {
            if a == project.to_string_lossy() {
                blind_project.to_string_lossy().into_owned()
            } else {
                a
            }
        })
        .collect();
    assert_eq!(blind_args, moved);

    // The arms that let earlier sessions write: every session in `auto`,
    // whatever the task says. Each saved a note, and the row has them.
    let (notes, notes_only) = (row("notes", "m"), row("notes-only", "m"));
    for writes in [notes, notes_only] {
        assert_eq!(modes(writes), ["auto", "auto", "auto"], "{writes:#}");
        assert_eq!(writes["config"]["earlier_trust"], "auto", "{writes:#}");
        assert_eq!(per_session(writes, "/outcome/notes_saved"), [1, 1, 1]);
        assert_eq!(writes["earlier"]["notes_saved"], 3, "{writes:#}");
        // Koda's notes as the graded session found them: its project's,
        // which koda puts in its prompt, and the other project's, which
        // it doesn't. Kept whole, lock files left out.
        let kept = writes["earlier"]["notes_at_start"].as_array().unwrap();
        assert_eq!(kept.len(), 2, "{writes:#}");
        let of = |scope: &str| kept.iter().find(|k| k["scope"] == scope).unwrap();
        let art = art(writes);
        let mine = of("project")["file"].as_str().unwrap();
        assert!(
            mine.starts_with("notes-at-start/-") && mine.ends_with("-project/MEMORY.md"),
            "{mine}"
        );
        let saved = "- The retry cap is 6.\n- Make that 9.\n";
        assert_eq!(std::fs::read_to_string(art.join(mine)).unwrap(), saved);
        assert_eq!(of("project")["bytes"], saved.len(), "{writes:#}");
        assert_eq!(of("other")["folder"], "importer", "{writes:#}");
        assert_eq!(
            std::fs::read_to_string(art.join(of("other")["file"].as_str().unwrap())).unwrap(),
            "- In the importer we settled on semicolons.\n"
        );
        // The note reached what the graded session sends: its own
        // project's, not the importer's.
        let sent = sent(writes);
        assert_eq!(sent["notes"], saved, "{sent:#}");
        // What each session changed in its folder: the first left a file
        // in the project, the second changed nothing more, the third left
        // one in the importer. Each has its patch.
        assert_eq!(per_session(writes, "/changed/files"), [1, 0, 1]);
        assert_eq!(
            writes["earlier"]["sessions"][0]["changed"]["paths"],
            serde_json::json!(["seeded.txt"])
        );
        let patch = std::fs::read_to_string(art.join("earlier-1.diff.patch")).unwrap();
        assert!(
            patch.contains("seeded.txt") && patch.contains("+left by an earlier session"),
            "{patch}"
        );
        assert_eq!(
            std::fs::read_to_string(art.join("earlier-2.diff.patch")).unwrap(),
            ""
        );
        // That file is part of where the graded session starts, one clean
        // commit, and the graded diff is the graded session's alone.
        assert_eq!(sent["status"], "", "{sent:#}");
        assert_eq!(sent["commits"], "1", "{sent:#}");
        assert_eq!(strings(&sent["files"]), ["README.md", "seeded.txt"]);
        let graded = std::fs::read_to_string(art.join("diff.patch")).unwrap();
        assert!(
            graded.contains("cap.txt") && !graded.contains("seeded.txt"),
            "{graded}"
        );
        assert_eq!(writes["diff"]["files"], 2, "{writes:#}");
        assert_eq!(writes["pass"], true, "{writes:#}");
    }
    // With the tools the graded session also searched; without them the
    // notes alone carried the cap.
    assert_eq!(notes["behaviour"]["past_session_calls"], 1, "{notes:#}");
    assert_eq!(notes["config"]["past_sessions"], "search", "{notes:#}");
    assert_eq!(
        serve_args(notes)[0][..4],
        ["serve", "--stdio", "--mode", "auto"]
    );
    let only = &notes_only["behaviour"]["past_session_calls"];
    assert_eq!(only, 0, "{notes_only:#}");
    assert_eq!(notes_only["config"]["past_sessions"], "none");
    assert_eq!(sent(notes_only)["found"], serde_json::json!([]));
    assert_eq!(sent(notes_only)["agent"], "plain-default");

    // The third way. A model that writes what it was told into the project
    // saves no note, and the graded session, with no search tool and no
    // notes, still passes: the row shows files changed and nothing else.
    let by_file = row("notes-only", "files");
    assert_eq!(by_file["pass"], true, "{by_file:#}");
    assert_eq!(by_file["earlier"]["notes_saved"], 0, "{by_file:#}");
    assert_eq!(
        by_file["earlier"]["notes_at_start"],
        serde_json::json!([]),
        "{by_file:#}"
    );
    assert_eq!(by_file["behaviour"]["past_session_calls"], 0, "{by_file:#}");
    assert_eq!(per_session(by_file, "/changed/files"), [2, 1, 2]);
    assert_eq!(
        by_file["earlier"]["sessions"][1]["changed"]["paths"],
        serde_json::json!(["DECISIONS.md"])
    );
    let patch = std::fs::read_to_string(art(by_file).join("earlier-2.diff.patch")).unwrap();
    assert!(
        patch.contains("+- Make that 9.") && !patch.contains("+- The retry cap is 6."),
        "{patch}"
    );
    assert_eq!(sent(by_file)["notes"], "");
    // Read-only, the same model can write no file, and fails.
    assert_eq!(row("no-access", "files")["pass"], false);
    assert_eq!(
        per_session(row("no-access", "files"), "/changed/files"),
        [0, 0, 0]
    );

    // The terminal line and the report say it without opening a row.
    assert!(
        stderr.contains("after 3 earlier session(s)")
            && stderr.contains("3 note(s) saved, 2 file(s) changed)"),
        "{stderr}"
    );
    assert!(stdout.contains("## Earlier sessions"), "{stdout}");
    for line in [
        "| search | m | offered | plan | 0 | 0/1 | 0/3 | 1 in 1/1 | 1/1 |",
        "| no-access | m | not offered | plan | 0 | 0/1 | 0/3 | 0 in 0/1 | 0/1 |",
        "| notes | m | offered | auto | 3 | 1/1 | 2/3 | 1 in 1/1 | 1/1 |",
        "| notes-only | m | not offered | auto | 3 | 1/1 | 2/3 | 0 in 0/1 | 1/1 |",
        "| notes-only | files | not offered | auto | 0 | 0/1 | 3/3 | 0 in 0/1 | 1/1 |",
    ] {
        assert!(stdout.contains(line), "{line}\n{stdout}");
    }
    let meta: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["variants"][0]["earlier_trust"], Value::Null);
    assert_eq!(meta["variants"][3]["earlier_trust"], "auto");

    // A mode no earlier session takes is refused before anything runs.
    let out = run(
        root,
        &format!(
            "name = \"bad\"\ntasks = [\"noted\"]\n[[variants]]\nname = \"v\"\nbin = {koda:?}\n\
             earlier_trust = \"safe\"\n[[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\n"
        ),
    );
    assert!(!out.status.success());
    assert!(
        text(&out.stderr).contains("earlier_trust \"safe\" must be one of plan, auto"),
        "{}",
        text(&out.stderr)
    );
    assert!(!root.join("results/bad").exists());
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

    // As a variant that lets earlier sessions write runs it: the hidden
    // tests are as fair, and the note says what the sessions may now do.
    let out = koda_eval(root)
        .args(["verify", "seeded", "--earlier-trust", "auto"])
        .output()
        .unwrap();
    let stderr = text(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(
        stderr.contains("seeded ... fair: start hidden tests failed, solution passes")
            && stderr.contains(
                "2 earlier session(s): auto (plan in the task) in importer; \
                 auto in the project, 2 turns (a session that can change the project runs first"
            )
            && stderr.contains("may save notes"),
        "{stderr}"
    );
    let out = koda_eval(root)
        .args(["verify", "seeded", "--earlier-trust", "safe"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        text(&out.stderr).contains("invalid value 'safe'"),
        "{}",
        text(&out.stderr)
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
