//! Earlier sessions: the conversations a task's graded session finds in
//! koda's session store (`[[earlier]]` in `task.toml`).
//!
//! Koda's `SearchSessions` and `ReadSession` tools return only sessions a
//! person started. A `koda exec` run is never one of them: its words are a
//! script's. So an earlier session can't be made with `koda exec`; it is
//! made the way an app makes one, over the client protocol, with
//! `koda serve --stdio` in the run's own config directory: `initialize`,
//! `session/start`, then one `turn/start` per prompt, each waited on until
//! its `turn/completed`. The harness is the user who isn't there: it
//! declines every approval, answers a question with nothing and stops a
//! turn at its loop cap. Closing the server's stdin ends it.
//!
//! This and `transcript.rs` are the two places that know koda's protocol.
//! Capture there reads what `koda exec --json` wrote; this speaks the few
//! requests above and reads their answers, `turn/completed`, a completed
//! `MemoryWrite` item and koda's own four requests. The server's messages
//! are kept as they came, less the streamed deltas, beside the run's
//! transcript.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::proc;

/// How long the server gets to exit once its stdin is closed. Koda stops
/// its sessions and exits 0.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

/// The sources koda gives a session that no later session's model may see
/// (`session/list`'s `sourceKinds`). An earlier session reported as one of
/// these would be run and paid for, and never found.
const UNSEEN_SOURCES: [&str; 2] = ["exec", "subAgent"];

/// The notifications that stream an item as it is written. `koda exec
/// --json` leaves them out too: each item arrives whole when it completes,
/// so the kept stream reads like a transcript and stays small.
const STREAMED: [&str; 3] = [
    "item/agentMessage/delta",
    "item/reasoning/textDelta",
    "item/toolCall/outputDelta",
];

/// Tokens and model calls, in the names a row's `summary.usage` has.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub thinking_tokens: u64,
    pub api_calls: u64,
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.prompt_tokens += other.prompt_tokens;
        self.completion_tokens += other.completion_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_creation_tokens += other.cache_creation_tokens;
        self.thinking_tokens += other.thinking_tokens;
        self.api_calls += other.api_calls;
    }

    /// A finished turn's `usage`, in koda's protocol names.
    fn of_turn(usage: &Value) -> Usage {
        let n = |key: &str| usage[key].as_u64().unwrap_or(0);
        Usage {
            prompt_tokens: n("inputTokens"),
            completion_tokens: n("outputTokens"),
            cache_read_tokens: n("cachedInputTokens"),
            cache_creation_tokens: n("cacheWriteInputTokens"),
            thinking_tokens: n("reasoningOutputTokens"),
            api_calls: n("modelCalls"),
        }
    }
}

/// What to say to the server once it is up.
pub struct Script<'a> {
    /// The folder the session works in.
    pub cwd: &'a Path,
    pub provider: &'a str,
    pub model: Option<&'a str>,
    pub base_url: Option<&'a str>,
    /// The user's messages, in order: one turn each.
    pub prompts: Vec<&'a str>,
    /// Wall-clock limit for the whole session.
    pub limit: Duration,
    /// Where the server's messages are kept, one JSON-RPC line each.
    pub stream: &'a Path,
}

/// How one earlier session went.
#[derive(Debug, Default, Serialize)]
pub struct Ended {
    /// Koda's id for the session, once it had one.
    pub session_id: Option<String>,
    /// How koda says the session came to be (`appServer`).
    pub source: Option<String>,
    /// Turns that completed.
    pub turns: usize,
    /// Approvals, questions and loop-cap decisions koda sent, all answered no.
    pub declined: u64,
    /// Notes the session saved with koda's `MemoryWrite`. Every later
    /// session of the project is given koda's notes, whatever tools it is
    /// offered, so a session that saved some told the graded one by a way
    /// that isn't a search. A read-only (`plan`) session can't save any;
    /// one a variant's `earlier_trust` holds in `auto` can, which is what
    /// the notes arms measure (`run.rs` keeps the notes themselves).
    pub notes_saved: u64,
    pub wall_ms: u64,
    pub timed_out: bool,
    /// The server's exit code; `None` when a signal ended it.
    pub exit: Option<i32>,
    pub usage: Usage,
    /// Why the session can't be counted on, when it can't.
    pub failure: Option<String>,
}

/// Why a conversation stopped early.
enum Stop {
    TimedOut,
    /// The server closed its side, or stopped reading.
    Closed,
    /// Koda refused a request, or a turn didn't complete.
    Failed(String),
}

/// The client's side of the connection.
struct Client {
    to: ChildStdin,
    from: Receiver<Value>,
    deadline: Instant,
    next_id: u64,
    /// Finished turns not yet claimed, by id.
    finished: HashMap<String, Value>,
    declined: u64,
    notes_saved: u64,
}

impl Client {
    fn send(&mut self, message: &Value) -> Result<(), Stop> {
        writeln!(self.to, "{message}")
            .and_then(|()| self.to.flush())
            .map_err(|_| Stop::Closed)
    }

    /// The server's next message, within the session's limit.
    fn next(&mut self) -> Result<Value, Stop> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        match self.from.recv_timeout(left) {
            Ok(message) => Ok(message),
            Err(RecvTimeoutError::Timeout) => Err(Stop::TimedOut),
            Err(RecvTimeoutError::Disconnected) => Err(Stop::Closed),
        }
    }

    /// Send a request and wait for its answer, dealing with whatever koda
    /// sends meanwhile.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, Stop> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            let message = self.next()?;
            if message.get("method").is_none() && message["id"].as_u64() == Some(id) {
                return match message.get("error") {
                    Some(error) => Err(Stop::Failed(format!(
                        "koda refused {method}: {}",
                        error["message"].as_str().unwrap_or("no reason given")
                    ))),
                    None => Ok(message["result"].clone()),
                };
            }
            self.take(&message)?;
        }
    }

    /// One message that isn't the answer being waited for: a notification,
    /// of which a finished turn and a saved note matter here, or a request
    /// of koda's own, which gets a no. Koda numbers its requests apart from
    /// ours.
    fn take(&mut self, message: &Value) -> Result<(), Stop> {
        let Some(method) = message["method"].as_str() else {
            return Ok(());
        };
        let id = &message["id"];
        if id.is_null() {
            if method == "turn/completed" {
                let turn = &message["params"]["turn"];
                if let Some(turn_id) = turn["id"].as_str() {
                    self.finished.insert(turn_id.to_string(), turn.clone());
                }
            }
            let item = &message["params"]["item"];
            if method == "item/completed"
                && item["type"] == "toolCall"
                && item["tool"] == "MemoryWrite"
                && item["status"] == "completed"
            {
                self.notes_saved += 1;
            }
            return Ok(());
        }
        let no = match method {
            "item/toolCall/requestApproval" => Some(json!({"decision": "decline"})),
            "item/tool/requestUserInput" => Some(json!({"answer": ""})),
            "turn/loopCap/requestDecision" => Some(json!({"decision": "stop"})),
            "mcpServer/elicitation/request" => Some(json!({"action": "decline"})),
            _ => None,
        };
        self.declined += 1;
        self.send(&match no {
            Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": format!("koda-eval doesn't answer {method}")}}),
        })
    }

    /// Run one turn to its end and return it as `turn/completed` gave it.
    fn turn(&mut self, session: &str, prompt: &str) -> Result<Value, Stop> {
        let started = self.request(
            "turn/start",
            json!({"sessionId": session, "input": [{"type": "text", "text": prompt}]}),
        )?;
        let Some(id) = started["turn"]["id"].as_str() else {
            return Err(Stop::Failed("turn/start answered without a turn".into()));
        };
        loop {
            if let Some(turn) = self.finished.remove(id) {
                return Ok(turn);
            }
            let message = self.next()?;
            self.take(&message)?;
        }
    }
}

/// Start `serve` (`koda serve --stdio …`, with its flags, environment,
/// folder and stderr already set), hold the session `script` describes, and
/// end the server. A session that didn't go as written comes back with a
/// `failure`; an `Err` is the harness's own trouble, such as a server that
/// couldn't be started or cleaned up.
pub fn run(serve: &mut Command, script: &Script) -> Result<Ended> {
    let mut keep = File::create(script.stream)
        .with_context(|| format!("create {}", script.stream.display()))?;
    serve.stdin(Stdio::piped()).stdout(Stdio::piped());
    proc::own_session(serve);
    let start = Instant::now();
    let mut child = serve
        .spawn()
        .with_context(|| format!("spawn {:?}", serve.get_program()))?;
    let (to, stdout) = (child.stdin.take(), child.stdout.take());
    let (to, stdout) = (
        to.context("server stdin")?,
        stdout.context("server stdout")?,
    );

    // Koda's turns don't wait for a slow reader, so its output is read on a
    // thread of its own, and kept whole whether or not anyone still listens.
    let (tx, from) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        let mut line = Vec::new();
        loop {
            line.clear();
            match stdout.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let _ = keep.write_all(&line);
            if !line.ends_with(b"\n") {
                let _ = keep.write_all(b"\n");
            }
            if let Ok(message) = serde_json::from_slice::<Value>(&line) {
                let _ = tx.send(message);
            }
        }
    });

    let mut client = Client {
        to,
        from,
        deadline: start + script.limit,
        next_id: 1,
        finished: HashMap::new(),
        declined: 0,
        notes_saved: 0,
    };
    let mut ended = Ended::default();
    let stop = converse(&mut client, script, &mut ended).err();
    ended.declined = client.declined;
    ended.notes_saved = client.notes_saved;
    ended.timed_out = matches!(stop, Some(Stop::TimedOut));

    // Closing stdin asks the server to stop; a session that overran gets no
    // time to tidy up.
    drop(client);
    let grace = if ended.timed_out {
        Duration::ZERO
    } else {
        SHUTDOWN_GRACE
    };
    ended.exit = proc::end(&mut child, grace)?;
    let _ = reader.join();
    ended.wall_ms = start.elapsed().as_millis() as u64;

    let turn = ended.turns + 1;
    ended.failure = match stop {
        Some(Stop::TimedOut) => Some(format!(
            "timed out after {}s, in turn {turn} of {}",
            script.limit.as_secs(),
            script.prompts.len()
        )),
        Some(Stop::Closed) => Some(format!(
            "koda serve ended before turn {turn} finished (exit {})",
            ended
                .exit
                .map_or("by signal".to_string(), |c| c.to_string())
        )),
        Some(Stop::Failed(why)) => Some(why),
        None if ended.exit != Some(0) => Some(format!(
            "koda serve didn't exit cleanly after the session (exit {})",
            ended
                .exit
                .map_or("by signal".to_string(), |c| c.to_string())
        )),
        None => None,
    };
    Ok(ended)
}

/// The session itself: who we are, a new session, then each prompt.
fn converse(client: &mut Client, script: &Script, ended: &mut Ended) -> Result<(), Stop> {
    client.request(
        "initialize",
        json!({
            "clientInfo": {"name": "koda-eval", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"optOutNotificationMethods": STREAMED},
        }),
    )?;
    let mut params = json!({"cwd": script.cwd, "modelProvider": script.provider});
    if let Some(model) = script.model {
        params["model"] = json!(model);
    }
    if let Some(url) = script.base_url {
        params["baseUrl"] = json!(url);
    }
    let session = client.request("session/start", params)?["session"].take();
    let Some(id) = session["id"].as_str() else {
        return Err(Stop::Failed(
            "session/start answered without a session".into(),
        ));
    };
    ended.session_id = Some(id.to_string());
    ended.source = session["source"].as_str().map(str::to_string);
    if let Some(source) = &ended.source
        && UNSEEN_SOURCES.contains(&source.as_str())
    {
        return Err(Stop::Failed(format!(
            "koda started the session as {source:?}, which later sessions can't search"
        )));
    }
    for (n, prompt) in script.prompts.iter().enumerate() {
        let turn = client.turn(id, prompt)?;
        ended.usage.add(&Usage::of_turn(&turn["usage"]));
        match turn["status"].as_str() {
            Some("completed") => ended.turns += 1,
            status => {
                let why = turn["error"]["message"]
                    .as_str()
                    .unwrap_or("no reason given");
                return Err(Stop::Failed(format!(
                    "turn {} ended {}: {why}",
                    n + 1,
                    status.unwrap_or("with no status")
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for `koda serve --stdio`: answers `initialize` and
    /// `session/start`, and runs each turn as `MODE` says. Before it
    /// completes a turn it asks for an approval and waits for the answer,
    /// which it writes to its stderr.
    const STAND_IN: &str = r#"
import json, os, sys, time
mode = os.environ.get("MODE", "ok")
def send(m):
    sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
turns = 0
for line in sys.stdin:
    m = json.loads(line)
    method = m.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"serverInfo": {"name": "koda", "version": "0.8.3"}}})
    elif method == "session/start":
        if mode == "refuse":
            send({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32600, "message": "unknown provider"}})
            continue
        source = "exec" if mode == "exec" else "appServer"
        send({"jsonrpc": "2.0", "method": "session/started", "params": {}})
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"session": {"id": "s-1", "source": source, "cwd": m["params"]["cwd"]}}})
    elif method == "turn/start":
        turns += 1
        turn = "t-%d" % turns
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"turn": {"id": turn, "status": "inProgress"}}})
        if mode == "hang":
            time.sleep(60)
        if mode == "die":
            sys.exit(3)
        # Koda's own request, numbered apart from the client's: the same id
        # as the client's turn/start here.
        send({"jsonrpc": "2.0", "id": m["id"], "method": "item/toolCall/requestApproval", "params": {"tool": "Write"}})
        answer = json.loads(sys.stdin.readline())
        sys.stderr.write("answer %s\n" % json.dumps(answer.get("result"))); sys.stderr.flush()
        sys.stdout.write("not json\n")
        for status in (["declined", "completed"] if mode == "notes" else []):
            send({"jsonrpc": "2.0", "method": "item/completed", "params": {"item": {
                "type": "toolCall", "tool": "MemoryWrite", "status": status}}})
        status = "failed" if mode == "fail" and turns == 2 else "completed"
        error = {"message": "the model server is down"} if status == "failed" else None
        send({"jsonrpc": "2.0", "method": "turn/completed", "params": {"sessionId": "s-1", "turn": {
            "id": turn, "status": status, "error": error,
            "usage": {"inputTokens": 100, "outputTokens": 7, "cachedInputTokens": 40,
                      "cacheWriteInputTokens": 0, "reasoningOutputTokens": 2, "modelCalls": 1}}}})
sys.exit(5 if mode == "dirty" else 0)
"#;

    fn hold(mode: &str, prompts: &[&str], limit: Duration) -> (Ended, String, String) {
        let tmp = tempfile::tempdir().unwrap();
        let program = tmp.path().join("serve.py");
        std::fs::write(&program, STAND_IN).unwrap();
        let stream = tmp.path().join("earlier-1.ndjson");
        let stderr = tmp.path().join("stderr.log");
        let mut serve = Command::new("python3");
        serve
            .arg(&program)
            .env("MODE", mode)
            .stderr(File::create(&stderr).unwrap());
        let script = Script {
            cwd: tmp.path(),
            provider: "llama-cpp",
            model: Some("m"),
            base_url: None,
            prompts: prompts.to_vec(),
            limit,
            stream: &stream,
        };
        let ended = run(&mut serve, &script).unwrap();
        (
            ended,
            std::fs::read_to_string(&stream).unwrap(),
            std::fs::read_to_string(&stderr).unwrap(),
        )
    }

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn a_session_runs_its_turns_declines_requests_and_adds_up_usage() {
        let (ended, stream, stderr) = hold("ok", &["note this", "and this"], LONG);
        assert_eq!(ended.failure, None, "{stream}");
        assert_eq!(ended.session_id.as_deref(), Some("s-1"));
        assert_eq!(ended.source.as_deref(), Some("appServer"));
        assert_eq!((ended.turns, ended.declined), (2, 2));
        assert_eq!(ended.exit, Some(0));
        assert!(!ended.timed_out);
        assert_eq!(
            ended.usage,
            Usage {
                prompt_tokens: 200,
                completion_tokens: 14,
                cache_read_tokens: 80,
                cache_creation_tokens: 0,
                thinking_tokens: 4,
                api_calls: 2,
            }
        );
        // Every approval was declined, by koda's own request id.
        assert_eq!(
            stderr.matches(r#"answer {"decision": "decline"}"#).count(),
            2
        );
        // The server's side is kept whole, lines that aren't JSON included.
        assert_eq!(stream.matches("turn/completed").count(), 2);
        assert!(stream.contains("session/started") && stream.contains("not json"));
    }

    /// A note the session saved reaches every later session of the project;
    /// one that plan mode refused doesn't.
    #[test]
    fn notes_a_session_saved_are_counted() {
        let (ended, _, _) = hold("notes", &["keep this"], LONG);
        assert_eq!((ended.failure, ended.notes_saved), (None, 1));
        let (ended, _, _) = hold("ok", &["keep this"], LONG);
        assert_eq!(ended.notes_saved, 0);
    }

    #[test]
    fn a_turn_that_fails_stops_the_session_and_says_why() {
        let (ended, _, _) = hold("fail", &["one", "two", "three"], LONG);
        assert_eq!(
            ended.failure.as_deref(),
            Some("turn 2 ended failed: the model server is down")
        );
        assert_eq!(ended.turns, 1);
        assert_eq!(ended.usage.api_calls, 2);
    }

    #[test]
    fn a_session_past_its_limit_is_stopped_and_marked() {
        let started = Instant::now();
        let (ended, _, _) = hold("hang", &["one"], Duration::from_millis(1500));
        assert!(ended.timed_out);
        assert_eq!(
            ended.failure.as_deref(),
            Some("timed out after 1s, in turn 1 of 1")
        );
        assert!(started.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_refusal_a_dead_server_and_an_unclean_exit_are_failures() {
        let (ended, _, _) = hold("refuse", &["one"], LONG);
        assert_eq!(
            ended.failure.as_deref(),
            Some("koda refused session/start: unknown provider")
        );
        assert_eq!(ended.session_id, None);

        let (ended, _, _) = hold("die", &["one"], LONG);
        assert_eq!(
            ended.failure.as_deref(),
            Some("koda serve ended before turn 1 finished (exit 3)")
        );

        let (ended, _, _) = hold("dirty", &["one"], LONG);
        assert_eq!(ended.turns, 1);
        assert_eq!(
            ended.failure.as_deref(),
            Some("koda serve didn't exit cleanly after the session (exit 5)")
        );
    }

    #[test]
    fn a_session_later_ones_cant_see_is_a_failure() {
        let (ended, _, _) = hold("exec", &["one"], LONG);
        assert_eq!(
            ended.failure.as_deref(),
            Some("koda started the session as \"exec\", which later sessions can't search")
        );
        assert_eq!(ended.turns, 0);
    }
}
