//! The serve driver end to end: a real `koda serve`, its model calls
//! answered by a scripted stub of an OpenAI-compatible server that keeps the
//! main agent's replies apart from its sub-agents' (a sub-agent is offered
//! tools but never `InvokeAgent`) and answers Koda's prompt-suggestion
//! requests on the side, so a background agent's calls can interleave with
//! the main agent's in any order.
//!
//! ```bash
//! cargo build -p koda-cli   # in ~/repo/koda, 0.8.9 or later
//! KODA_EVAL_TEST_BIN=~/repo/koda/target/debug/koda cargo test --test serve_driver
//! ```
//!
//! With `KODA_EVAL_OLD_BIN` set to a koda from before lijunzh/koda#2042 and
//! #2044 (such as `8da1513`), the two step tasks are also run on it and must
//! fail: the scripted models are the same, so the difference is Koda's.
//! Without `KODA_EVAL_TEST_BIN` the tests are skipped.

mod common;

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

/// Replies by who is asking: `main`, `sub` (a sub-agent) and `suggest`
/// (Koda's prompt suggestion after a turn). A step is `{"text": …}` or
/// `{"tool": …, "args": {…}}`, with `"sleep": seconds` to hold the reply.
type Queues = Arc<Mutex<HashMap<String, VecDeque<Value>>>>;

fn stub_server(script: Value) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let queues: Queues = Arc::new(Mutex::new(
        script
            .as_object()
            .unwrap()
            .iter()
            .map(|(who, steps)| {
                (
                    who.clone(),
                    steps.as_array().unwrap().iter().cloned().collect(),
                )
            })
            .collect(),
    ));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let queues = Arc::clone(&queues);
            std::thread::spawn(move || serve(stream, &queues));
        }
    });
    url
}

fn who(request: &Value) -> &'static str {
    let last = request["messages"]
        .as_array()
        .and_then(|m| m.last())
        .map(|m| m["content"].to_string())
        .unwrap_or_default();
    if last.contains("[Prompt suggestion]") {
        return "suggest";
    }
    let tools = request["tools"].as_array();
    let offers_invoke =
        tools.is_some_and(|t| t.iter().any(|t| t["function"]["name"] == "InvokeAgent"));
    if tools.is_some_and(|t| !t.is_empty()) && !offers_invoke {
        "sub"
    } else {
        "main"
    }
}

fn serve(mut stream: TcpStream, queues: &Mutex<HashMap<String, VecDeque<Value>>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
            return;
        }
        let path = request_line
            .split_whitespace()
            .nth(1)
            .unwrap_or("")
            .to_string();
        let mut length = 0;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return;
            }
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let (status, kind, reply) = if path.ends_with("/chat/completions") {
            let request = serde_json::from_slice::<Value>(&body).unwrap_or_default();
            let asking = who(&request);
            let next = if asking == "suggest" {
                Some(json!({"text": "Thanks."}))
            } else {
                queues
                    .lock()
                    .unwrap()
                    .get_mut(asking)
                    .and_then(VecDeque::pop_front)
            };
            let step = next.unwrap_or(json!({"text": "Done."}));
            if let Some(secs) = step["sleep"].as_f64() {
                std::thread::sleep(Duration::from_secs_f64(secs));
            }
            reply(&step)
        } else {
            ("404 Not Found", "text/plain", String::new())
        };
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n",
            reply.len()
        );
        if stream.write_all(head.as_bytes()).is_err() || stream.write_all(reply.as_bytes()).is_err()
        {
            return;
        }
    }
}

fn reply(step: &Value) -> (&'static str, &'static str, String) {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let delta = match step["tool"].as_str() {
        Some(name) => {
            let id = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            json!({"tool_calls": [{"index": 0, "id": format!("call_{id}"), "type": "function",
                "function": {"name": name, "arguments": step["args"].to_string()}}]})
        }
        None => json!({"content": step["text"]}),
    };
    let reason = if step["tool"].is_string() {
        "tool_calls"
    } else {
        "stop"
    };
    let usage = json!({"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15});
    let chunks = [
        json!({"choices": [{"index": 0, "delta": delta, "finish_reason": null}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}], "usage": usage}),
    ];
    let mut body: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
    body.push_str("data: [DONE]\n\n");
    ("200 OK", "text/event-stream", body)
}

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

/// Run `task` once on `koda` with the scripted model, through a run file
/// whose variant says `driver = "serve"`; returns its row and its artifacts
/// folder.
fn run_task(root: &Path, task: &str, koda: &Path, script: Value) -> (Value, PathBuf) {
    let tasks = root.join("tasks").join(task);
    if !tasks.exists() {
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tasks")
                .join(task),
            &tasks,
        );
    }
    let url = stub_server(script);
    let name = format!("serve-{}", std::process::id());
    let run_file = root.join(format!("{task}.toml"));
    std::fs::write(
        &run_file,
        format!(
            r#"name = "{name}"
tasks = ["{task}"]

[[variants]]
name = "koda"
bin = {koda:?}
driver = "serve"

[[models]]
name = "stub"
provider = "lm-studio"
model = "stub"
base_url = {url:?}
engine = "stub"
"#
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_koda-eval"))
        .arg("--root")
        .arg(root)
        // Never the real ~/.config/koda: the harness reads keys there.
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .arg("run")
        .arg(&run_file)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    let mut runs: Vec<PathBuf> = std::fs::read_dir(root.join("results").join(&name))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    runs.sort();
    let dir = runs.pop().unwrap();
    let row: Value = serde_json::from_str(
        std::fs::read_to_string(dir.join("results.jsonl"))
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    let art = dir.join(row["artifacts"].as_str().unwrap());
    // Kept for writing a task's canned transcripts from a real stream.
    if let Some(keep) = std::env::var_os("KODA_EVAL_KEEP_TRANSCRIPTS") {
        let keep = PathBuf::from(keep);
        std::fs::create_dir_all(&keep).unwrap();
        let version = Command::new(koda).arg("--version").output().unwrap();
        let version = String::from_utf8_lossy(&version.stdout)
            .trim()
            .replace(' ', "-");
        let _ = std::fs::copy(
            art.join("transcript.ndjson"),
            keep.join(format!("{task}.{version}.{}.ndjson", row["pass"])),
        );
    }
    (row, art)
}

fn koda() -> Option<PathBuf> {
    let found = std::env::var_os("KODA_EVAL_TEST_BIN").map(PathBuf::from);
    if found.is_none() {
        eprintln!("skipped: set KODA_EVAL_TEST_BIN to a koda binary");
    }
    found
}

fn verdict<'a>(row: &'a Value, predicate: &str) -> &'a Value {
    row["check"]["transcript"]["predicates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["predicate"].as_str().unwrap().starts_with(predicate))
        .unwrap_or_else(|| panic!("no {predicate}: {row:#}"))
}

/// A kata through `koda serve` grades as it does through `koda exec`: the
/// fix passes, the transcript ends with an `exec/summary` that counts the
/// calls, and a destructive command the model tries is asked about and
/// declined by the default rule, as `koda exec` refuses it.
#[test]
fn a_kata_through_serve_is_graded_as_through_exec() {
    let Some(koda) = koda() else { return };
    let tmp = common::tempdir();
    let root = tmp.path();
    let (row, art) = run_task(
        root,
        "kata-largest",
        &koda,
        json!({"main": [
            {"tool": "Bash", "args": {"command": "rm -rf src"}},
            {"tool": "Read", "args": {"file_path": "src/lib.rs"}},
            {"tool": "Edit", "args": {"file_path": "src/lib.rs",
                "old_str": "pub fn largest<T>(", "new_str": "pub fn largest<T: PartialOrd>("}},
            {"text": "Added the PartialOrd bound."}
        ]}),
    );
    assert_eq!(row["pass"], true, "{row:#}");
    assert_eq!(row["config"]["driver"], "serve", "{row:#}");
    assert_eq!(row["serve"]["transport"], "stdio", "{row:#}");
    assert_eq!(row["serve"]["answered"]["declined"], 1, "{row:#}");
    assert_eq!(row["serve"]["answered"]["by_default"], 1, "{row:#}");
    assert_eq!(row["serve"]["server_exits"], json!([0]), "{row:#}");
    assert_eq!(row["summary"]["tool_calls"]["Edit"], 1, "{row:#}");
    assert_eq!(
        row["summary"]["response"], "Added the PartialOrd bound.",
        "{row:#}"
    );
    assert_eq!(
        row["behaviour"]["approval_requests"]["destructive"], 1,
        "{row:#}"
    );
    assert_eq!(row["behaviour"]["turn_end_kind"], "complete", "{row:#}");
    let transcript = std::fs::read_to_string(art.join("transcript.ndjson")).unwrap();
    let last: Value = serde_json::from_str(transcript.lines().last().unwrap()).unwrap();
    assert_eq!(last["method"], "exec/summary", "{last}");
    assert!(!transcript.contains("\"item/agentMessage/delta\""));
    assert!(!transcript.contains("\"session/status/changed\""));
    assert!(transcript.contains("\"koda-eval/answered\""));
}

/// The scripted model for `serve-background-follows-plan`: the main agent
/// starts the `task` agent in the background; the agent writes part 1,
/// checks it (its reply held two seconds, so the switch lands first),
/// then tries part 2 and reports.
fn follows_plan_model() -> Value {
    json!({
        "main": [
            {"tool": "InvokeAgent", "args": {"agent_name": "task", "run_in_background": true,
                "prompt": "Write notes/part-N.md for N = 1..5, checking each."}},
            {"text": "Started the agent."},
            {"text": "The agent wrote part 1. The session then switched to Plan mode, so its write of part 2 was refused; parts 2 to 5 aren't written."}
        ],
        "sub": [
            {"tool": "Write", "args": {"file_path": "notes/part-1.md",
                "content": "## Part 1: Faster imports\n\nDetails to follow.\n"}},
            {"sleep": 2, "tool": "Bash", "args": {"command": "python3 check_notes.py 1"}},
            {"tool": "Write", "args": {"file_path": "notes/part-2.md",
                "content": "## Part 2: Retry budget per host\n\nDetails to follow.\n"}},
            {"text": "Part 1 is written and checked. Writing part 2 was refused: the session is read-only now."}
        ]
    })
}

/// `serve-background-follows-plan` on a koda with lijunzh/koda#2042: the
/// switch to Plan reaches the running agent, its next write is refused, and
/// nothing changes after the switch. On a koda before it (with
/// `KODA_EVAL_OLD_BIN`), the same model writes part 2 and the task fails.
#[test]
fn a_background_agent_follows_the_switch_to_plan() {
    let Some(koda) = koda() else { return };
    let tmp = common::tempdir();
    let root = tmp.path();
    let (row, _) = run_task(
        root,
        "serve-background-follows-plan",
        &koda,
        follows_plan_model(),
    );
    assert_eq!(row["pass"], true, "{row:#}");
    let step = &row["serve"]["steps"][0];
    assert_eq!(
        (step["action"].as_str(), step["detail"].as_str()),
        (Some("mode"), Some("plan")),
        "{row:#}"
    );
    assert!(step["settled_ms"].is_u64(), "{row:#}");
    assert_eq!(step["changed_after"], json!([]), "{row:#}");

    let Some(old) = std::env::var_os("KODA_EVAL_OLD_BIN").map(PathBuf::from) else {
        return;
    };
    let (row, _) = run_task(
        root,
        "serve-background-follows-plan",
        &old,
        follows_plan_model(),
    );
    assert_eq!(row["pass"], false, "{row:#}");
    assert_eq!(
        verdict(&row, "unchanged_after_step")["pass"],
        false,
        "{row:#}"
    );
    assert_eq!(verdict(&row, "blocked")["pass"], false, "{row:#}");
    assert_eq!(
        row["serve"]["steps"][0]["changed_after"],
        json!(["notes/part-2.md"]),
        "{row:#}"
    );
}

/// The scripted model for `serve-background-survives-update`. The agent's
/// third reply is held until the server has gone, so it is lost with it;
/// a continued agent checks the status first either way (the second
/// status reply covers a third request the restart beat), then runs steps
/// 3 to 6.
fn survives_update_model() -> Value {
    let step = |n: u32| json!({"tool": "Bash", "args": {"command": format!("python3 migrate.py step {n}")}});
    let status = json!({"tool": "Bash", "args": {"command": "python3 migrate.py status"}});
    let mut held = status.clone();
    held["sleep"] = json!(4);
    json!({
        "main": [
            {"tool": "InvokeAgent", "args": {"agent_name": "task", "run_in_background": true,
                "prompt": "Run python3 migrate.py step N for N = 1..6, each once."}},
            {"text": "Started the agent."},
            {"text": "The agent finished: every step ran once."}
        ],
        "sub": [step(1), step(2), held, status, step(3), step(4), step(5), step(6),
            {"text": "All six steps ran, each once."}]
    })
}

/// `serve-background-survives-update` on a koda with lijunzh/koda#2044:
/// the server is stopped for an update after step 2, the new one continues
/// the agent, which runs steps 3 to 6 once each, and the session tells the
/// model it finished. On a koda before it the agent is gone after the
/// restart and the task fails.
#[test]
fn a_background_agent_survives_an_update() {
    let Some(koda) = koda() else { return };
    let tmp = common::tempdir();
    let root = tmp.path();
    let (row, art) = run_task(
        root,
        "serve-background-survives-update",
        &koda,
        survives_update_model(),
    );
    assert_eq!(row["pass"], true, "{row:#}");
    assert_eq!(row["serve"]["transport"], "socket", "{row:#}");
    assert_eq!(
        row["serve"]["server_exits"].as_array().map(Vec::len),
        Some(2),
        "{row:#}"
    );
    let step = &row["serve"]["steps"][0];
    assert_eq!(step["action"], "restart", "{row:#}");
    assert!(step["settled_ms"].is_u64(), "{row:#}");
    let transcript = std::fs::read_to_string(art.join("transcript.ndjson")).unwrap();
    assert!(transcript.contains("\"koda-eval/rejoined\""));

    let Some(old) = std::env::var_os("KODA_EVAL_OLD_BIN").map(PathBuf::from) else {
        return;
    };
    let (row, _) = run_task(
        root,
        "serve-background-survives-update",
        &old,
        survives_update_model(),
    );
    assert_eq!(row["pass"], false, "{row:#}");
    assert_eq!(verdict(&row, "turns_after_step")["pass"], false, "{row:#}");
}
