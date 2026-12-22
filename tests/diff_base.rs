//! The commit a run's diff is taken against: `HEAD` as the run starts, not
//! the repository's first commit. `koda-eval run` with a stand-in agent,
//! on two tasks where the two bases differ. No koda, no model, no API key.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The stand-in agent. As `ACT` says, it does nothing, or it changes a file
/// and folds the change into the start commit with `git commit --amend`.
const AGENT: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys

if sys.argv[1:] == ["--version"]:
    print("koda 9.9.9")
    sys.exit(0)
calls = []
if os.environ.get("ACT") == "amends":
    command = "echo changed >> notes.txt && git add -A && git commit -q --amend --no-edit"
    subprocess.run(command, shell=True, check=True)
    calls.append(("Bash", {"command": command}, "Exit code: 0"))
print(json.dumps({"type": "hello", "protocol_version": 1}))
for n, (name, args, output) in enumerate(calls):
    print(json.dumps({"type": "tool_call_start", "id": str(n), "name": name, "args": args, "is_sub_agent": False}))
    print(json.dumps({"type": "tool_call_result", "id": str(n), "name": name, "output": output}))
print(json.dumps({"type": "turn_end", "reason": {"kind": "complete"}}))
print(json.dumps({"type": "run_summary", "session_id": "s", "success": True, "response": "Done.",
                  "turn_end": {"kind": "complete"}}))
"#;

/// Two commits, the second holding the files as they were found.
const HISTORY: &str = r#"import os, pathlib, subprocess
def git(*args):
    env = dict(os.environ, GIT_AUTHOR_NAME="Ada", GIT_AUTHOR_EMAIL="ada@example.org",
               GIT_COMMITTER_NAME="Ada", GIT_COMMITTER_EMAIL="ada@example.org",
               GIT_AUTHOR_DATE="2026-03-01T10:00:00+00:00", GIT_COMMITTER_DATE="2026-03-01T10:00:00+00:00")
    subprocess.run(["git", *args], check=True, env=env)
final = pathlib.Path("notes.txt").read_text()
pathlib.Path("notes.txt").write_text("first draft\n")
git("add", "-A"); git("commit", "-qm", "first")
pathlib.Path("notes.txt").write_text(final)
git("add", "-A"); git("commit", "-qm", "second")
"#;

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn task(root: &Path, id: &str, repo: &str) {
    let dir = root.join("tasks").join(id);
    write(
        dir.join("task.toml"),
        &format!(
            "id = \"{id}\"\nprompt = \"What do the notes say?\"\n[repo]\nfixture = \"fixture\"\n\
             solution = \"fixture\"\n{repo}[check]\n[[check.transcript]]\ntype = \"no_edit\"\n"
        ),
    );
    write(dir.join("fixture/notes.txt"), "the notes\n");
    write(dir.join("hidden/history.py"), HISTORY);
    for name in ["should-pass", "should-fail"] {
        write(dir.join(format!("hidden/{name}.ndjson")), "");
    }
}

/// The rows of run `name`, by task.
fn rows(root: &Path, name: &str) -> Vec<Value> {
    let dir = std::fs::read_dir(root.join("results").join(name))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut rows: Vec<Value> = std::fs::read_to_string(dir.join("results.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    rows.sort_by_key(|r| r["task"].as_str().unwrap().to_string());
    rows
}

fn run(root: &Path, name: &str, act: &str) -> Vec<Value> {
    let agent = root.join("agent");
    write(agent.clone(), AGENT);
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let run_file = root.join(format!("{name}.toml"));
    write(
        run_file.clone(),
        &format!(
            "name = \"{name}\"\ntasks = [\"one-commit\", \"with-history\"]\nrepeats = 1\n\
             memory = \"none\"\n[[variants]]\nname = \"v\"\nbin = {agent:?}\n\
             [[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\nmodel = \"m\"\n\
             max_context_tokens = 4096\nenv = {{ ACT = {act:?} }}\n"
        ),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_koda-eval"))
        .arg("--root")
        .arg(root)
        .env("XDG_CACHE_HOME", root.join("cache"))
        // Never the real `~/.config/koda`: the harness reads keys there.
        .env("XDG_CONFIG_HOME", root.join("config"))
        .arg("run")
        .arg(&run_file)
        .output()
        .unwrap();
    let rows = rows(root, name);
    assert_eq!(
        rows.len(),
        2,
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    rows
}

/// With the first commit as the base, the task with a history would show
/// its own second commit as the agent's change, and an agent that amends
/// the start commit would show none.
#[test]
fn the_diff_is_taken_against_head_as_the_run_starts() {
    let tmp = common::tempdir();
    let root = tmp.path();
    task(root, "one-commit", "");
    task(root, "with-history", "history = \"hidden/history.py\"\n");

    // An agent that changes nothing leaves no diff, history or not.
    for row in run(root, "idle", "") {
        assert_eq!(row["harness_error"], Value::Null, "{row}");
        assert_eq!(row["diff"]["files"], 0, "{row}");
        assert_eq!(row["pass"], true, "{row}");
    }
    // One that rewrites the start commit is still seen to have changed a
    // file, and fails `no_edit`.
    for row in run(root, "amends", "amends") {
        assert_eq!(row["harness_error"], Value::Null, "{row}");
        assert_eq!(row["diff"]["files"], 1, "{row}");
        assert_eq!(row["pass"], false, "{row}");
    }
}
