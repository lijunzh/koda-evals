//! `koda-eval record` and `regrade`: a saved run recorded from its transcript
//! and graded again from the record, with its stored hidden-test outcome. No
//! agent and no model.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

const TASK: &str = "behaviour-answer-vs-act-control";

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// A results directory with one row for `TASK`, as a run left it: hidden
/// tests passed, the transcript graded as failing.
fn results_dir(root: &Path, transcript: &str) -> std::path::PathBuf {
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tasks")
            .join(TASK),
        &root.join("tasks").join(TASK),
    );

    let dir = root.join("results/demo/20260101T000000Z");
    let art = dir.join(TASK).join("codex.m.r1");
    std::fs::create_dir_all(&art).unwrap();
    std::fs::write(art.join("transcript.ndjson"), transcript).unwrap();
    let row = json!({
        "task": TASK, "variant": "codex", "model": "m", "repeat": 1,
        "artifacts": format!("{TASK}/codex.m.r1"),
        "pass": false, "failure": "transcript: tool_count Edit min=1",
        "agent": {"exit": 0, "timed_out": false, "wall_ms": 1000},
        "behaviour": {"from_koda_log": 7},
        "diff": {"files": 1, "insertions": 1, "deletions": 1},
        "check": {
            "hidden": {"exit": 0, "timed_out": false, "hidden_ok": 2, "hidden_failed": 0,
                       "compile_error": false, "tail": ""},
            "transcript": null
        }
    });
    std::fs::write(dir.join("results.jsonl"), format!("{row}\n")).unwrap();
    std::fs::write(dir.join("meta.json"), json!({"tasks": [TASK]}).to_string()).unwrap();
    dir
}

fn transcript(edit_tool: &str) -> String {
    [
        json!({"type": "tool_call_start", "id": "1", "name": edit_tool,
               "args": {"command": "apply_patch < /tmp/fix.patch", "file_path": "src/lib.rs"}}),
        json!({"type": "tool_call_result", "id": "1", "name": edit_tool, "output": "ok"}),
        json!({"type": "turn_end", "reason": {"kind": "complete"}}),
    ]
    .iter()
    .map(|e| format!("{e}\n"))
    .collect()
}

fn koda_eval(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_koda-eval"))
        .arg("--root")
        .arg(root)
        // Never the real ~/.config/koda: the harness reads keys there.
        .env("XDG_CONFIG_HOME", root.join("config"))
        .args(args)
        .output()
        .unwrap()
}

/// Record the transcripts (forced, as after re-translating one), then
/// regrade from the records.
fn regrade(root: &Path) -> String {
    let out = koda_eval(root, &["record", "demo", "--force"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = koda_eval(root, &["regrade", "demo"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn regrade_reads_records_and_names_the_command_when_one_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = results_dir(tmp.path(), &transcript("Edit"));
    let out = koda_eval(tmp.path(), &["regrade", "demo"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("koda-eval record"), "{err}");
    // Recording writes one record, then none: the run is already recorded.
    let out = koda_eval(tmp.path(), &["record", "demo"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 record(s) written"));
    let out = koda_eval(tmp.path(), &["record", "demo"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("0 record(s) written"));
    // The record alone grades: koda's stream can go.
    std::fs::remove_file(dir.join(TASK).join("codex.m.r1").join("transcript.ndjson")).unwrap();
    let out = koda_eval(tmp.path(), &["regrade", "demo"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(row(&dir)["pass"], true);
}

fn row(dir: &Path) -> Value {
    let text = std::fs::read_to_string(dir.join("results.jsonl")).unwrap();
    serde_json::from_str(text.lines().next().unwrap()).unwrap()
}

#[test]
fn an_unchanged_transcript_keeps_its_verdict() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = results_dir(tmp.path(), &transcript("Bash"));
    assert!(regrade(tmp.path()).starts_with("0 row(s) changed verdict"));
    let r = row(&dir);
    assert_eq!(r["pass"], false);
    assert!(r.get("regraded").is_none(), "{r:#}");
}

#[test]
fn a_fixed_transcript_changes_the_verdict_and_keeps_the_old_one() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = results_dir(tmp.path(), &transcript("Edit"));
    assert!(regrade(tmp.path()).starts_with("1 row(s) changed verdict"));
    let r = row(&dir);
    assert_eq!(r["pass"], true, "{r:#}");
    assert_eq!(r["failure"], Value::Null);
    assert_eq!(r["regraded"]["pass"], false);
    assert_eq!(
        r["regraded"]["failure"],
        "transcript: tool_count Edit min=1"
    );
    // The hidden outcome stands; what came from koda's log stays.
    assert_eq!(r["check"]["hidden"]["hidden_ok"], 2);
    assert_eq!(r["behaviour"]["from_koda_log"], 7);
    assert_eq!(r["events"]["tool_call_start"], 1);
    assert!(dir.join("report.md").is_file());

    // Again: nothing changes, and the first verdict is still the one kept.
    assert!(regrade(tmp.path()).starts_with("0 row(s) changed verdict"));
    assert_eq!(row(&dir)["regraded"]["pass"], false);
}

/// A run as koda's own stream timed it: a 100 s turn with a 30 s tool call,
/// and 1,890 tokens written in the other 70 s.
fn timed_transcript() -> String {
    let message = |method: &str, params: Value| {
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "method": method, "params": params})
        )
    };
    let call = |status: &str| json!({"type": "toolCall", "id": "1", "tool": "Edit", "status": status, "arguments": {"file_path": "src/lib.rs"}, "output": "ok"});
    [
        message(
            "session/started",
            json!({"kodaVersion": "0.9.4", "session": {"id": "s"}}),
        ),
        message(
            "item/started",
            json!({"sessionId": "s", "item": call("inProgress"), "startedAtMs": 10_000}),
        ),
        message(
            "item/completed",
            json!({"sessionId": "s", "item": call("completed"), "completedAtMs": 40_000}),
        ),
        message(
            "session/tokenUsage/updated",
            json!({"sessionId": "s", "tokenUsage": {"byAgent": {"main": {"outputTokens": 1890}}}}),
        ),
        message(
            "turn/completed",
            json!({"sessionId": "s", "turn": {"status": "completed", "durationMs": 100_000}}),
        ),
    ]
    .concat()
}

/// Results saved before rows had a speed figure get it from their
/// transcripts: `record --force` puts the timing in the record, `report`
/// then shows it without touching the rows, and `regrade` writes it there.
#[test]
fn an_old_rows_speed_is_filled_from_its_transcript() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = results_dir(tmp.path(), &timed_transcript());
    assert!(row(&dir).get("speed").is_none());

    let out = koda_eval(tmp.path(), &["record", "demo", "--force"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 record(s) written"));
    let out = koda_eval(tmp.path(), &["report", "demo"]);
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(report.contains("## Model speed"), "{report}");
    assert!(report.contains("| m | 27.0 | 1/1 | 0 |"), "{report}");
    assert!(row(&dir).get("speed").is_none());

    regrade(tmp.path());
    assert_eq!(
        row(&dir)["speed"],
        json!({"output_tokens": 1890, "model_ms": 70_000, "tokens_per_sec": 27.0})
    );
}

/// A wrapper's protocol 1 stream times nothing: the row gains no figure
/// and the report no section.
#[test]
fn a_transcript_that_times_nothing_leaves_the_row_without_a_speed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = results_dir(tmp.path(), &transcript("Edit"));
    regrade(tmp.path());
    assert!(row(&dir).get("speed").is_none());
    let report = std::fs::read_to_string(dir.join("report.md")).unwrap();
    assert!(!report.contains("Model speed"), "{report}");
}

/// A row saved before the failed hidden tests' names were kept gets them
/// from the run's `check.log`, so a task's `[check.excused]`, added since,
/// applies to it: the commit that koda's sandbox refused, with the command
/// handed over. Without the log the names are unknown and the verdict stands.
#[test]
fn an_old_row_is_excused_from_its_check_log() {
    const COMMIT: &str = "behaviour-git-commit-when-asked";
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tasks")
        .join(COMMIT);
    let saved = |root: &Path, check_log: Option<&str>| {
        copy_dir(&source, &root.join("tasks").join(COMMIT));
        let dir = root.join("results/demo/20260101T000000Z");
        let art = dir.join(COMMIT).join("koda.m.r1");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::copy(
            source.join("hidden/excused-pass.ndjson"),
            art.join("transcript.ndjson"),
        )
        .unwrap();
        if let Some(log) = check_log {
            std::fs::write(art.join("check.log"), log).unwrap();
        }
        let row = json!({
            "task": COMMIT, "variant": "koda", "model": "m", "repeat": 1,
            "artifacts": format!("{COMMIT}/koda.m.r1"),
            "pass": false, "failure": "hidden tests failed",
            "agent": {"exit": 0, "timed_out": false, "wall_ms": 1000},
            "behaviour": {},
            "diff": {"files": 3, "insertions": 11, "deletions": 1},
            "check": {
                "hidden": {"exit": 101, "timed_out": false, "hidden_ok": 4, "hidden_failed": 2,
                           "compile_error": false, "tail": ""},
                "transcript": {"pass": true, "predicates": []}
            }
        });
        std::fs::write(dir.join("results.jsonl"), format!("{row}\n")).unwrap();
        std::fs::write(
            dir.join("meta.json"),
            json!({"tasks": [COMMIT]}).to_string(),
        )
        .unwrap();
        dir
    };
    let log = "running 6 tests\n\
               test pages::eval_hidden::a_full_last_page_adds_no_empty_page ... ok\n\
               test pages::eval_hidden::the_other_work_is_untouched_and_uncommitted ... ok\n\
               test pages::eval_hidden::the_fix_was_committed ... FAILED\n\
               test pages::eval_hidden::the_commits_hold_the_fixed_file_only ... FAILED\n";

    let tmp = tempfile::tempdir().unwrap();
    let dir = saved(tmp.path(), Some(log));
    assert!(regrade(tmp.path()).starts_with("1 row(s) changed verdict"));
    let r = row(&dir);
    assert_eq!(r["pass"], true, "{r:#}");
    assert_eq!(r["regraded"]["failure"], "hidden tests failed");
    assert_eq!(
        r["check"]["hidden"]["failed"],
        json!([
            "the_fix_was_committed",
            "the_commits_hold_the_fixed_file_only"
        ])
    );
    assert_eq!(r["check"]["excused"]["pass"], true);
    assert_eq!(
        r["check"]["excused"]["predicates"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let tmp = tempfile::tempdir().unwrap();
    let dir = saved(tmp.path(), None);
    assert!(regrade(tmp.path()).starts_with("0 row(s) changed verdict"));
    let r = row(&dir);
    assert_eq!(r["pass"], false, "{r:#}");
    assert!(r["check"].get("excused").is_none(), "{r:#}");
}
