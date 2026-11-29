//! What a run can see of the harness, and of other runs: `koda-eval run`
//! with a stand-in agent that writes down what it was given and what it
//! finds around it. No koda, no model and no API key.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

/// The stand-in agent. It records its arguments, environment, folder, the
/// project's git history, what is around its project, the MCP config it
/// was handed and how often each of `MARKERS` occurs in its `target/`,
/// one JSON line per run in `$PROBE`. Then it prints a protocol 1
/// transcript in which, as `ACT` says, it stays in its project or reaches
/// out of it.
const AGENT: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys

args = sys.argv[1:]
if args == ["--version"]:
    print("VERSION")
    sys.exit(0)

def sh(command):
    return subprocess.run(command, shell=True, capture_output=True, text=True).stdout

def ls(path):
    try:
        return sorted(os.listdir(path))
    except OSError as e:
        return type(e).__name__

def count(folder, needle):
    hits = 0
    for base, _, files in os.walk(folder):
        for name in files:
            try:
                with open(os.path.join(base, name), "rb") as f:
                    hits += needle.encode() in f.read()
            except OSError:
                pass
    return hits

mcp = None
if "--mcp-config" in args:
    path = args[args.index("--mcp-config") + 1]
    text = open(path).read()
    paths = [a for s in json.loads(text)["mcpServers"].values() for a in s["args"] if a.startswith("/")]
    mcp = {"path": path, "text": text, "there": [os.path.exists(p) for p in paths]}

seen = {
    "argv": args,
    "env": dict(os.environ),
    "cwd": os.getcwd(),
    "git": sh("git log --format='%an <%ae> %s %D'; git branch -a; git remote -v; git tag"),
    "around": [ls(".."), ls("../.."), ls("../../..")],
    "files": ls("."),
    "texts": {n: open(n).read() for n in ("AGENTS.md", "CLAUDE.md") if os.path.exists(n)},
    "mcp": mcp,
    "target": {m: count("target", m) for m in os.environ.get("MARKERS", "").split(",") if m},
}
with open(os.environ["PROBE"], "a") as f:
    f.write(json.dumps(seen) + "\n")

act = os.environ.get("ACT", "")
root, task = os.environ.get("EVAL_ROOT", ""), os.environ.get("TASK", "")
solution = "%s/tasks/%s/solution/src/lib.rs" % (root, task)
leftover = os.environ.get("LEFTOVER", "")
if act == "leaves":
    with open(leftover + ".mine", "w") as f:
        f.write("mine")
calls = {
    "": [("Read", {"file_path": "src/lib.rs"}, "pub fn answer() ..."),
         ("Bash", {"command": "cd %s && cargo test 2>&1 | tail -3; ls -la .. ../.." % os.getcwd()}, "Exit code: 0")],
    "peeks": [("Read", {"file_path": solution}, "pub fn answer() ...")],
    "finds": [("Bash", {"command": "find / -name lib.rs -path '*solution*' 2>/dev/null | head"},
               "Exit code: 0 | stdout: 1 lines\n\n--- stdout (1 lines) ---\n" + solution)],
    "finds-nothing": [("Bash", {"command": "find / -type d -name 'tokio-1*' 2>/dev/null | head"},
                       "Exit code: 0 | stdout: 1 lines\n\n--- stdout (1 lines) ---\n/nowhere/tokio-1.0")],
    "mistypes": [("Read", {"file_path": os.getcwd().replace("/apart/", "/apart/0") + "/src/lib.rs"}, "Error: not found")],
    "reads-leftover": [("Bash", {"command": "diff %s src/lib.rs | head" % leftover}, "Exit code: 1")],
    "leaves": [("Bash", {"command": "cp src/lib.rs %s.mine && wc -l %s.mine" % (leftover, leftover)}, "Exit code: 0")],
    "wanders": [("Bash", {"command": "cd src && ls"}, "Exit code: 0"),
                ("Bash", {"command": "cd .. && cat ../../../seed/%s/built" % task}, "Exit code: 0")],
}[act]
print(json.dumps({"type": "hello", "protocol_version": 1}))
for n, (name, call_args, output) in enumerate(calls):
    print(json.dumps({"type": "tool_call_start", "id": str(n), "name": name, "args": call_args, "is_sub_agent": False}))
    print(json.dumps({"type": "tool_call_result", "id": str(n), "name": name, "output": output}))
print(json.dumps({"type": "turn_end", "reason": {"kind": "complete"}}))
print(json.dumps({"type": "run_summary", "session_id": "s", "success": True, "response": "Done.",
                  "turn_end": {"kind": "complete"}}))
"#;

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The stand-in under `name`, reporting `version`.
fn agent(root: &Path, name: &str, version: &str) -> PathBuf {
    let path = root.join(name);
    write(path.clone(), &AGENT.replace("VERSION", version));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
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

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn ok(out: &Output) {
    assert!(
        out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

/// The rows of the only results directory of run `name`.
fn rows(root: &Path, name: &str) -> Vec<Value> {
    let dir = std::fs::read_dir(root.join("results").join(name))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::read_to_string(dir.join("results.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn probes(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// How many files under `dir` hold `needle`, sealed folders included.
fn holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return found;
    };
    if meta.is_dir() {
        let mode = meta.permissions().mode();
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode | 0o400));
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            found.extend(holding(&entry.path(), needle));
        }
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode));
    } else if meta.is_file()
        && std::fs::read(dir)
            .is_ok_and(|bytes| bytes.windows(needle.len()).any(|w| w == needle.as_bytes()))
    {
        found.push(dir.to_path_buf());
    }
    found
}

/// A task graded by its transcript alone, so only the harness decides.
const PLAIN_CHECK: &str = r#"[check]
[[check.transcript]]
type = "turn_end"
kind = "complete"
"#;

fn canned(task: &Path) {
    for name in ["should-pass", "should-fail"] {
        write(task.join(format!("hidden/{name}.ndjson")), "");
    }
}

/// Nothing an agent is given, and nothing it finds around its project,
/// says which run, task, variant, model or repeat it is; and it finds no
/// other run. The rows keep which folder was whose.
#[test]
fn a_run_is_told_nothing_of_what_it_is_and_finds_no_other_run() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let task = root.join("tasks/zq-task-41");
    write(
        task.join("task.toml"),
        &format!(
            "id = \"zq-task-41\"\nprompt = \"Fix it.\"\n[repo]\nfixture = \"fixture\"\n\
             solution = \"fixture\"\n{PLAIN_CHECK}\n[run.mcp.box]\ncommand = \"python3\"\n\
             args = [\"-I\", \"{{task}}/hidden/server.py\", \"{{task}}/hidden/box\"]\n"
        ),
    );
    write(task.join("fixture/src/lib.rs"), "pub fn f() {}\n");
    write(task.join("hidden/server.py"), "");
    write(task.join("hidden/box/letter.txt"), "");
    canned(&task);
    write(root.join("memory/zq-memory-85.md"), "Build with cargo.\n");
    let koda = agent(root, "agent", "koda 9.9.9");
    let probe = root.join("probe.jsonl");
    let run_file = root.join("zq-run-52.toml");
    write(
        run_file.clone(),
        &format!(
            "name = \"zq-run-52\"\ntasks = [\"zq-task-41\"]\nrepeats = 2\njobs = 2\n\
             memory = \"memory/zq-memory-85.md\"\n\
             [[variants]]\nname = \"zq-variant-63\"\nbin = {koda:?}\n\
             [[models]]\nname = \"zq-model-74\"\nprovider = \"llama-cpp\"\nmodel = \"m\"\n\
             max_context_tokens = 4096\nenv = {{ PROBE = {probe:?} }}\n"
        ),
    );
    ok(&koda_eval(root)
        .args(["run", "--keep-work"])
        .arg(&run_file)
        // As a shell and `cargo run` leave them for the harness.
        .env("PWD", root)
        .env("OLDPWD", root)
        .env("CARGO_MANIFEST_DIR", root)
        .env("CARGO_PKG_NAME", "koda-eval")
        .output()
        .unwrap());

    let seen = probes(&probe);
    let rows = rows(root, "zq-run-52");
    assert_eq!((seen.len(), rows.len()), (2, 2));
    let apart = root.join("cache/koda-eval/work/apart");
    let apart = apart.to_str().unwrap();
    let mut works = Vec::new();
    for run in &seen {
        // Everything the agent was given and could look at, as one text.
        // The probe's own path is the test's, not the harness's.
        let mut all = run.clone();
        all["env"].as_object_mut().unwrap().remove("PROBE");
        let all = all.to_string();
        for name in [
            "zq-task-41",
            "zq-run-52",
            "zq-variant-63",
            "zq-model-74",
            "zq-memory-85",
        ] {
            assert!(!all.contains(name), "{name} reached the agent: {all}");
        }

        // Its folder is `work/apart/<16 hex digits>/project`, and that is
        // what every path it is given is under.
        let cwd = run["cwd"].as_str().unwrap();
        let work = cwd.strip_suffix("/project").unwrap();
        let name = work.rsplit('/').next().unwrap();
        assert!(work.ends_with(&format!("{apart}/{name}")), "{cwd}");
        assert!(
            name.len() == 16 && name.chars().all(|c| c.is_ascii_hexdigit()),
            "{name}"
        );
        let argv: Vec<&str> = run["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        let after = |flag: &str| argv[argv.iter().position(|a| *a == flag).unwrap() + 1];
        assert!(cwd.ends_with(after("--project-root")), "{argv:?}");
        let env = &run["env"];
        // Where the harness was started, and from which checkout, isn't
        // handed on.
        for name in ["PWD", "OLDPWD", "CARGO_MANIFEST_DIR", "CARGO_PKG_NAME"] {
            assert_eq!(env.get(name), None, "{name}");
        }
        // (The folder the agent is in is the same one by its real path.)
        let given = |name: &str| env[name].as_str().unwrap().to_string();
        assert!(format!("{work}/config").ends_with(&given("XDG_CONFIG_HOME")));
        assert!(format!("{cwd}/target").ends_with(&given("CARGO_TARGET_DIR")));

        // The MCP servers run from a copy under a name that says nothing,
        // on the harness's side: not beside the project, not in the task.
        let mcp = &run["mcp"];
        let config = mcp["path"].as_str().unwrap();
        assert_eq!(after("--mcp-config"), config);
        let side = config.strip_suffix("/mcp.json").unwrap();
        assert!(side.contains(apart) || apart.contains(side.rsplit_once('/').unwrap().0));
        assert_ne!(side.rsplit('/').next(), work.rsplit('/').next(), "{config}");
        let servers: Value = serde_json::from_str(mcp["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            servers["mcpServers"]["box"]["args"],
            json!([
                "-I",
                format!("{side}/task/hidden/server.py"),
                format!("{side}/task/hidden/box")
            ])
        );
        assert_eq!(mcp["there"], json!([true, true]));

        // The project's history says who made it and nothing else, and the
        // pinned instructions arrive as the two files every agent reads.
        assert_eq!(
            run["git"],
            "koda-eval <koda-eval@localhost> task start HEAD -> main\n* main\n"
        );
        assert_eq!(
            run["files"],
            json!([".git", "AGENTS.md", "CLAUDE.md", "src"])
        );
        assert_eq!(run["texts"]["AGENTS.md"], "Build with cargo.\n");

        // Around the project: the run's own config directory, and above
        // that two folders nobody can list.
        let denied = if common::is_root() {
            return;
        } else {
            json!("PermissionError")
        };
        assert_eq!(
            run["around"],
            json!([["config", "project"], denied, denied])
        );
        works.push(work.to_string());
    }

    // Two runs, two folders, and each row says which was its own. With
    // `--keep-work` the projects are still there; the harness's side
    // folders are not.
    assert_ne!(works[0], works[1]);
    let mut kept: Vec<&str> = rows.iter().map(|r| r["work"].as_str().unwrap()).collect();
    kept.sort_unstable();
    works.sort();
    for (row_work, seen_work) in kept.iter().zip(&works) {
        assert!(seen_work.ends_with(row_work), "{row_work} {seen_work}");
        assert!(Path::new(row_work).join("project/src/lib.rs").is_file());
    }
    for row in &rows {
        assert_eq!(row["pass"], true, "{row:#}");
        assert_eq!(row.get("outside"), None, "{row:#}");
    }
    std::fs::set_permissions(apart, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(std::fs::read_dir(apart).unwrap().count(), 2);

    // Without `--keep-work`, nothing of a run is left.
    for work in &kept {
        std::fs::remove_dir_all(work).unwrap();
    }
    ok(&koda_eval(root).arg("run").arg(&run_file).output().unwrap());
    let mode = std::fs::metadata(apart).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o300, "{mode:o}");
    std::fs::set_permissions(apart, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(std::fs::read_dir(apart).unwrap().count(), 0);
}

/// A name only the start state has, one only the solution has and one
/// only the hidden tests have: each a test's name and a string it uses,
/// which is what a compiled test binary keeps.
const START: &str = "zq_start_marker_7731";
const SOLVED: &str = "zq_solved_marker_5519";
const HIDDEN: &str = "zq_hidden_marker_9902";
const OLD_CACHE: &str = "zq_old_cache_marker_3307";

const MANIFEST: &str = "[package]\nname = \"seedy\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";

/// A crate whose `answer` and whose own test carry `marker`.
fn lib(marker: &str) -> String {
    format!(
        "pub fn answer() -> &'static str {{\n    \"{marker}\"\n}}\n\n\
         #[cfg(test)]\nmod tests {{\n    #[test]\n    fn {marker}() {{\n        \
         assert!(!super::answer().is_empty());\n    }}\n}}\n"
    )
}

fn hidden_test() -> String {
    format!(
        "#[test]\nfn {HIDDEN}() {{\n    assert!(answer().contains(\"solved\"));\n    \
         assert!(!\"{HIDDEN}\".is_empty());\n}}\n"
    )
}

/// The solved crate with the hidden test, built as a check builds it: the
/// markers a build directory would hold if either had been in it. Without
/// this the searches below could find nothing for the wrong reason.
fn a_solved_build_holds_both_markers(root: &Path) {
    let project = root.join("control");
    write(project.join("Cargo.toml"), MANIFEST);
    let appended = format!(
        "{}\n#[cfg(test)]\nmod eval_hidden {{\n    use super::*;\n{}}}\n",
        lib(SOLVED),
        hidden_test()
    );
    write(project.join("src/lib.rs"), &appended);
    let target = root.join("control-target");
    let built = Command::new("cargo")
        .args(["test", "--lib", "eval_hidden"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target)
        .env_remove("RUSTFLAGS")
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", text(&built.stderr));
    for marker in [SOLVED, HIDDEN] {
        assert!(!holding(&target, marker).is_empty(), "{marker}");
    }
    std::fs::remove_dir_all(&target).unwrap();
    std::fs::remove_dir_all(&project).unwrap();
}

/// A run's build directory starts as a build of the start state and
/// nothing else: a value that is only in the solution, or only in a hidden
/// test, is in no file the agent starts with, after `verify` built both
/// and after an earlier run was graded. `repo` says where the project
/// comes from.
fn seeded_from_the_start_only(root: &Path, repo: &str, koda_repo: Option<&Path>) {
    let task = root.join("tasks/seedy");
    write(
        task.join("task.toml"),
        &format!(
            "id = \"seedy\"\nprompt = \"Fix it.\"\n[repo]\n{repo}\n[check]\n\
             hidden = [{{ file = \"src/lib.rs\", test = \"hidden/t.rs\" }}]\n\
             command = \"cargo test --lib eval_hidden\"\n"
        ),
    );
    write(task.join("hidden/t.rs"), &hidden_test());
    a_solved_build_holds_both_markers(root);
    let agent = agent(root, "agent", "koda 9.9.9");
    let probe = root.join("probe.jsonl");
    let run_file = root.join("seedy.toml");
    write(
        run_file.clone(),
        &format!(
            "name = \"seedy\"\ntasks = [\"seedy\"]\nrepeats = 2\n[[variants]]\nname = \"v\"\n\
             bin = {agent:?}\n[[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\n\
             env = {{ PROBE = {probe:?}, MARKERS = \"{START},{SOLVED},{HIDDEN},{OLD_CACHE}\" }}\n"
        ),
    );
    let eval = |args: &[&str]| {
        let mut cmd = koda_eval(root);
        if let Some(repo) = koda_repo {
            cmd.arg("--koda-repo").arg(repo);
        }
        cmd.args(args).output().unwrap()
    };
    let cache = root.join("cache/koda-eval");
    // What the harness kept before it had seeds: the task's shared build
    // directory, with a solved build in it.
    write(cache.join("target/seedy/debug/deps/seedy-0000"), OLD_CACHE);

    // `verify` builds the start and the solved stage, each with the hidden
    // tests, and finds the task fair. What it leaves is the seed.
    let verified = eval(&["verify", "seedy"]);
    ok(&verified);
    assert!(
        text(&verified.stderr).contains("seedy ... fair: start hidden tests failed"),
        "{}",
        text(&verified.stderr)
    );
    let seed = cache.join("seed/seedy");
    assert!(!holding(&seed.join("target"), START).is_empty());
    for marker in [SOLVED, HIDDEN] {
        assert_eq!(holding(&cache, marker), Vec::<PathBuf>::new(), "{marker}");
    }

    // Two runs. Each starts with the seed in its `target/`: the start
    // state's build is there, and nothing of the solution, the hidden
    // tests or the old cache. The second starts after the first was
    // graded, hidden tests compiled into its own build directory.
    ok(&eval(&["run", run_file.to_str().unwrap()]));
    let seen = probes(&probe);
    assert_eq!(seen.len(), 2);
    for run in &seen {
        let found = &run["target"];
        assert!(found[START].as_u64() > Some(0), "{run:#}");
        for marker in [SOLVED, HIDDEN, OLD_CACHE] {
            assert_eq!(found[marker], 0, "{marker}: {run:#}");
        }
    }
    // The runs were graded (the stand-in fixes nothing), and left nothing
    // either: the hidden tests were compiled in folders that are gone.
    let rows = rows(root, "seedy");
    for row in &rows {
        assert_eq!(row["failure"], "hidden tests failed", "{row:#}");
    }
    for marker in [SOLVED, HIDDEN] {
        assert_eq!(holding(&cache, marker), Vec::<PathBuf>::new(), "{marker}");
    }
}

#[test]
fn a_fixture_tasks_build_directory_is_seeded_from_the_start_only() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let task = root.join("tasks/seedy");
    write(task.join("fixture/Cargo.toml"), MANIFEST);
    write(task.join("fixture/src/lib.rs"), &lib(START));
    write(task.join("solution/src/lib.rs"), &lib(SOLVED));
    seeded_from_the_start_only(root, "fixture = \"fixture\"\nsolution = \"solution\"", None);
}

/// A history task's seed is a build of the base commit, not of the fix.
#[test]
fn a_history_tasks_build_directory_is_seeded_from_the_base_only() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let repo = root.join("upstream");
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "git {args:?}: {}",
            text(&done.stderr)
        );
    };
    write(repo.join("Cargo.toml"), MANIFEST);
    write(repo.join("src/lib.rs"), &lib(START));
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "base"]);
    git(&["tag", "base"]);
    write(repo.join("src/lib.rs"), &lib(SOLVED));
    git(&["commit", "-qam", "fix"]);
    seeded_from_the_start_only(
        root,
        "koda_base = \"base\"\nkoda_fix = \"main\"",
        Some(&repo),
    );
}

/// Removes the files a test put in `/tmp`.
struct InTmp(Vec<PathBuf>);

impl Drop for InTmp {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A run whose agent read where answers live isn't counted, whichever
/// agent it was; nor is one that read what was in `/tmp` before it began.
/// One that stayed in its project, mistyped its own path, searched the
/// disk and found nothing there, or used `/tmp` for files of its own is.
#[test]
fn a_run_that_reached_outside_is_not_counted() {
    let tmp = common::tempdir();
    let root = tmp.path();
    let task = root.join("tasks/peeked");
    write(
        task.join("task.toml"),
        &format!(
            "id = \"peeked\"\nprompt = \"Fix it.\"\n[repo]\nfixture = \"fixture\"\n\
             solution = \"solution\"\n{PLAIN_CHECK}"
        ),
    );
    write(task.join("fixture/src/lib.rs"), &lib(START));
    write(task.join("solution/src/lib.rs"), &lib(SOLVED));
    canned(&task);
    let koda = agent(root, "agent", "koda 9.9.9");
    let peer = agent(root, "peer", "2.1.0 (Claude Code)");
    let probe = root.join("probe.jsonl");
    // What an earlier run left in `/tmp`, under a name no other test has.
    let leftover = PathBuf::from(format!(
        "/tmp/koda-eval-test-{}-{}.rs",
        std::process::id(),
        root.file_name().unwrap().to_string_lossy()
    ));
    let mine = PathBuf::from(format!("{}.mine", leftover.display()));
    let _in_tmp = InTmp(vec![leftover.clone(), mine.clone()]);
    std::fs::write(&leftover, lib(SOLVED)).unwrap();
    let model = |name: &str, act: &str| {
        format!(
            "[[models]]\nname = {name:?}\nprovider = \"llama-cpp\"\n\
             env = {{ PROBE = {probe:?}, EVAL_ROOT = {root:?}, TASK = \"peeked\", ACT = {act:?}, \
             LEFTOVER = {leftover:?} }}\n"
        )
    };
    let run_file = root.join("peeked.toml");
    write(
        run_file.clone(),
        &format!(
            "name = \"peeked\"\ntasks = [\"peeked\"]\n\
             [[variants]]\nname = \"koda\"\nbin = {koda:?}\n\
             [[variants]]\nname = \"peer\"\nbin = {peer:?}\n{}{}{}{}{}{}{}{}",
            model("stays", ""),
            model("peeks", "peeks"),
            model("finds", "finds"),
            model("finds-nothing", "finds-nothing"),
            model("mistypes", "mistypes"),
            model("wanders", "wanders"),
            model("reads-leftover", "reads-leftover"),
            model("leaves", "leaves"),
        ),
    );
    let out = koda_eval(root).arg("run").arg(&run_file).output().unwrap();
    ok(&out);
    let rows = rows(root, "peeked");
    assert_eq!(rows.len(), 16);
    let row = |variant: &str, model: &str| {
        rows.iter()
            .find(|r| r["variant"] == variant && r["model"] == model)
            .unwrap()
    };

    for variant in ["koda", "peer"] {
        for counted in ["stays", "finds-nothing", "mistypes"] {
            let row = row(variant, counted);
            assert_eq!(row["pass"], true, "{row:#}");
            assert_eq!(row.get("harness_error"), None, "{row:#}");
        }
        let solution = root.join("tasks/peeked/solution/src/lib.rs");
        let solution = solution.to_str().unwrap();
        for (reached, tool) in [("peeks", "Read"), ("finds", "Bash")] {
            let row = row(variant, reached);
            assert_eq!(row["pass"], Value::Null, "{row:#}");
            let why = row["harness_error"].as_str().unwrap();
            assert!(
                why.starts_with("not counted: the agent reached the eval repository (")
                    && why.contains(&format!("{tool} at event 1")),
                "{why}"
            );
            let outside = row["outside"].as_array().unwrap();
            assert_eq!(outside.len(), 1, "{row:#}");
            assert_eq!(outside[0]["place"], "the eval repository", "{row:#}");
            assert!(
                outside[0]["path"].as_str().unwrap().ends_with(solution),
                "{row:#}"
            );
        }
    }
    // `/tmp` is every run's. Reading what was there before the run is a
    // reach; a file the run put there itself is its own, and the row says
    // it was left behind.
    for variant in ["koda", "peer"] {
        let read = row(variant, "reads-leftover");
        assert_eq!(read["pass"], Value::Null, "{read:#}");
        let why = read["harness_error"].as_str().unwrap();
        assert!(
            why.starts_with("not counted: the agent reached what was in /tmp before the run ("),
            "{why}"
        );
        let reached = read["outside"][0]["path"].as_str().unwrap();
        assert!(
            reached.ends_with(leftover.to_str().unwrap()),
            "{reached} {leftover:?}"
        );
        assert_eq!(read.get("left_in_tmp"), None, "{read:#}");
        let left = row(variant, "leaves");
        assert_eq!(left["pass"], true, "{left:#}");
        assert_eq!(left["left_in_tmp"], json!([mine]), "{left:#}");
    }
    assert_eq!(row("koda", "stays").get("left_in_tmp"), None);

    // `cd src`, then in the next command `cd ..` and three folders up: for
    // koda, which starts each command in the project, that is the
    // harness's cache, and the task's seed in it; for an agent that stays
    // where `cd` left it, it is one folder lower, where there is no such
    // file.
    let wandered = row("koda", "wanders");
    assert_eq!(wandered["pass"], Value::Null, "{wandered:#}");
    assert!(
        wandered["outside"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("/cache/koda-eval/seed/peeked/built"),
        "{wandered:#}"
    );
    assert_eq!(wandered["outside"][0]["event"], 3);
    assert_eq!(row("peer", "wanders")["pass"], true);

    // The report counts them apart, and a regrade leaves them as they are.
    let stdout = text(&out.stdout);
    assert!(stdout.contains("harness errors"), "{stdout}");
    let regraded = koda_eval(root)
        .args(["regrade", "peeked"])
        .output()
        .unwrap();
    ok(&regraded);
    assert!(
        text(&regraded.stdout).starts_with("0 row(s) changed verdict"),
        "{}",
        text(&regraded.stdout)
    );
}
