//! The serve driver: a graded session held through `koda serve`, the way
//! Koda's desktop app holds one, instead of `koda exec`.
//!
//! `koda exec --json` runs the session with nobody to ask: Koda answers its
//! own approvals, gives AskUser an empty answer, uses the non-interactive
//! system prompt, and nothing switches the session's mode, steers it, or
//! restarts its server meanwhile. The app does all of that. So a variant
//! with `driver = "serve"`, or a task whose `[serve]` has steps, runs the
//! graded session as a client of `koda serve`: `initialize`,
//! `session/start` with the client answering requests (`approvalPolicy`
//! left at `onRequest`), a `turn/start` per prompt, and a scripted person
//! who answers by rule ([`ApproveRule`], [`AnswerRule`]) and acts when the
//! stream shows a condition ([`Step`]).
//!
//! **The transcript is what `koda exec --json` would have written:** every
//! message the server sends, sub-agents' sessions included, less the
//! streamed deltas (opted out at `initialize`, as `exec` leaves them out)
//! and `session/status/changed` (`exec` drops it too), with the requests
//! Koda asks the client in place, and an `exec/summary` last, built the way
//! `exec` builds its own (`koda-cli/src/headless.rs`). Like `exec`, the run
//! stays open after a turn while the session's background agents and
//! commands run (`session/backgroundTerminals/list`'s `waiting`), and ends
//! once a completed turn leaves nothing waiting. The harness adds lines of
//! its own, every one under a `koda-eval/` method: a step firing, taking
//! effect, and what changed after it, and each answer it gave. Capture
//! (`transcript.rs`) keeps the steps for the predicates that read them.
//!
//! **Transport.** `koda serve --stdio` serves one client over a pipe, and
//! is what an ordinary serve run uses. It refuses `serve/stop`, which is
//! the only way to stop a server the way a newer Koda does, so a task with
//! a `restart` step runs against a socket server instead:
//! `koda serve --listen unix://<socket>` in the run's own config folder.
//! Both speak the same lines.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::proc;
use crate::task::Names;

/// The oldest koda the driver runs. Koda 0.8.9 is the first whose
/// `session/backgroundTerminals/list` names background agents and whose
/// `serve/stop` takes `forUpdate`; a build of `main` before the 0.9.0
/// release still says 0.8.9, and what this week's tasks catch is exactly
/// the released 0.8.9's behaviour.
pub const MIN_KODA: (u64, u64, u64) = (0, 8, 9);

/// The notifications that stream an item as it is written. `koda exec
/// --json` leaves them out, so the transcript does too.
const STREAMED: [&str; 3] = [
    "item/agentMessage/delta",
    "item/reasoning/textDelta",
    "item/toolCall/outputDelta",
];

/// What `koda exec --json` doesn't print: a client's list of sessions
/// changing state.
const NOT_PRINTED: [&str; 1] = ["session/status/changed"];

/// How long the server gets to exit once asked.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(15);

/// How long a socket server gets to start listening.
const LISTEN_WAIT: Duration = Duration::from_secs(30);

/// How often an idle session's background work is asked about.
const POLL: Duration = Duration::from_millis(500);

/// How long a timed-out turn gets to stop once interrupted.
const INTERRUPT_GRACE: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------
// What a task (`[serve]`) and a variant say
// ---------------------------------------------------------------------------

/// A task's `[serve]` table: how the scripted person answers, and what it
/// does during the run.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServeSpec {
    /// Approval rules, tried in order before the variant's and the default.
    #[serde(default)]
    pub approve: Vec<ApproveRule>,
    /// AskUser rules, tried in order.
    #[serde(default)]
    pub answer: Vec<AnswerRule>,
    /// Steps, each taken once, in order, when its condition holds.
    #[serde(default)]
    pub steps: Vec<Step>,
}

/// How to answer an approval request. Every field given must match; the
/// first rule that does decides.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApproveRule {
    /// The tool asking: one name, or any of a list.
    pub tool: Option<Names>,
    /// A regex over the request's command (Bash, Cargo) or its detail line.
    pub matches: Option<String>,
    /// A regex over the host a network request asks to reach. A rule with
    /// `host` answers network requests only.
    pub host: Option<String>,
    /// `accept`, `accept_for_session`, `decline` or `cancel`.
    pub decision: String,
    /// With `decline`: what the model is told (`declineWithFeedback`).
    pub feedback: Option<String>,
}

/// How to answer AskUser. `question` picks the questions; `text` answers
/// with words, `choose` with one of the offered options.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerRule {
    /// A regex over the question.
    pub question: Option<String>,
    pub text: Option<String>,
    /// `recommended` (the option saying so, else the first), `first` or
    /// `last`.
    pub choose: Option<String>,
}

/// One scripted step: when `when` holds, do the one action given.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default)]
    pub when: When,
    /// Switch the session to this mode (`session/settings/update`).
    pub mode: Option<String>,
    /// Steer the running turn (`turn/steer`); with none running, it is
    /// sent as the next prompt.
    pub steer: Option<String>,
    /// Send this as the next prompt once the session is idle.
    pub prompt: Option<String>,
    /// Stop the server the way a newer Koda does and start a new one on
    /// the same store.
    pub restart: Option<Restart>,
}

/// A step's condition. Every field given must hold; an empty `when` holds
/// at once.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// A background agent is running (`session/backgroundTerminals/list`).
    #[serde(default)]
    pub background_agent: bool,
    /// At least this many tool calls completed since the step before fired
    /// (since the session started, for the first), counting only those
    /// that match `tool`, `args_match` and `by`.
    pub tool_calls: Option<u64>,
    pub tool: Option<Names>,
    /// A regex over any string in the call's arguments.
    pub args_match: Option<String>,
    /// `main`, `sub_agent`, or `any` (the default).
    pub by: Option<String>,
    /// At least this many seconds since the step before fired (since the
    /// first prompt was sent, for the first).
    pub secs: Option<u64>,
}

/// How the server is stopped for an update.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restart {
    /// Let running turns finish and background work run on for Koda's grace
    /// (a minute, not settable from outside) before it stops, as a user
    /// who answers "wait" does; without it the server stops at once,
    /// interrupting turns and cutting background agents off, which the next
    /// server continues.
    #[serde(default)]
    pub after_turns: bool,
}

const DECISIONS: [&str; 4] = ["accept", "accept_for_session", "decline", "cancel"];
const CHOICES: [&str; 3] = ["recommended", "first", "last"];
const MODES: [&str; 2] = ["auto", "plan"];
const BY: [&str; 3] = ["main", "sub_agent", "any"];

fn regex_ok(what: &str, pattern: Option<&str>) -> Result<()> {
    if let Some(p) = pattern {
        Regex::new(p).with_context(|| format!("{what}: bad regex {p:?}"))?;
    }
    Ok(())
}

impl ApproveRule {
    pub fn validate(&self) -> Result<()> {
        if !DECISIONS.contains(&self.decision.as_str()) {
            bail!(
                "decision {:?} must be one of {}",
                self.decision,
                DECISIONS.join(", ")
            );
        }
        if self.feedback.is_some() && self.decision != "decline" {
            bail!("feedback goes with decision = \"decline\" only");
        }
        regex_ok("matches", self.matches.as_deref())?;
        regex_ok("host", self.host.as_deref())
    }
}

impl ServeSpec {
    /// Reject what the driver couldn't follow.
    pub fn validate(&self) -> Result<()> {
        for (i, rule) in self.approve.iter().enumerate() {
            rule.validate()
                .with_context(|| format!("serve.approve[{i}]"))?;
        }
        for (i, rule) in self.answer.iter().enumerate() {
            let what = format!("serve.answer[{i}]");
            regex_ok(&what, rule.question.as_deref())?;
            match (&rule.text, &rule.choose) {
                (Some(_), None) => {}
                (None, Some(c)) if CHOICES.contains(&c.as_str()) => {}
                (None, Some(c)) => {
                    bail!("{what}: choose {c:?} must be one of {}", CHOICES.join(", "))
                }
                _ => bail!("{what}: needs exactly one of text or choose"),
            }
        }
        for (i, step) in self.steps.iter().enumerate() {
            let what = format!("serve.steps[{i}]");
            let actions = [
                step.mode.is_some(),
                step.steer.is_some(),
                step.prompt.is_some(),
                step.restart.is_some(),
            ];
            if actions.iter().filter(|a| **a).count() != 1 {
                bail!("{what}: needs exactly one of mode, steer, prompt or restart");
            }
            if let Some(mode) = &step.mode
                && !MODES.contains(&mode.as_str())
            {
                bail!("{what}: mode {mode:?} must be one of {}", MODES.join(", "));
            }
            for text in [&step.steer, &step.prompt].into_iter().flatten() {
                if text.trim().is_empty() {
                    bail!("{what}: an empty message");
                }
            }
            let when = &step.when;
            regex_ok(&what, when.args_match.as_deref())?;
            if let Some(by) = &when.by
                && !BY.contains(&by.as_str())
            {
                bail!("{what}: by {by:?} must be one of {}", BY.join(", "));
            }
            if when.tool_calls.is_none()
                && (when.tool.is_some() || when.args_match.is_some() || when.by.is_some())
            {
                bail!("{what}: tool, args_match and by filter tool_calls, which isn't given");
            }
        }
        Ok(())
    }

    /// Whether a step restarts the server, which needs the socket server.
    pub fn restarts(&self) -> bool {
        self.steps.iter().any(|s| s.restart.is_some())
    }
}

impl Step {
    /// The action, as the transcript's step line and the row name it.
    fn action(&self) -> (&'static str, String) {
        if let Some(mode) = &self.mode {
            ("mode", mode.clone())
        } else if let Some(text) = &self.steer {
            ("steer", text.clone())
        } else if let Some(text) = &self.prompt {
            ("prompt", text.clone())
        } else {
            let after = self.restart.as_ref().is_some_and(|r| r.after_turns);
            (
                "restart",
                if after { "after_turns" } else { "now" }.to_string(),
            )
        }
    }
}

/// Whether koda `version` (as `--version` prints it) can be driven, and if
/// not, why.
pub fn supports(version: &str) -> Result<(), String> {
    let number = version
        .strip_prefix("koda ")
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or("");
    let parts: Vec<u64> = number
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    let found = (
        parts.first().copied().unwrap_or(0),
        parts.get(1).copied().unwrap_or(0),
        parts.get(2).copied().unwrap_or(0),
    );
    if version.starts_with("koda ") && found >= MIN_KODA {
        return Ok(());
    }
    Err(format!(
        "the serve driver needs koda {}.{}.{} or later (koda serve with background agents \
         listed and serve/stop's forUpdate); this binary says {version:?}",
        MIN_KODA.0, MIN_KODA.1, MIN_KODA.2
    ))
}

// ---------------------------------------------------------------------------
// One graded session
// ---------------------------------------------------------------------------

/// Which server the session runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// `koda serve --stdio`, one client over a pipe.
    Stdio,
    /// `koda serve --listen unix://…`, which `serve/stop` can stop.
    Socket,
}

/// What to hold.
pub struct Script<'a> {
    /// The folder the session works in.
    pub cwd: &'a Path,
    pub provider: &'a str,
    pub model: Option<&'a str>,
    pub base_url: Option<&'a str>,
    /// The user's prompts: one turn each, in order.
    pub prompts: Vec<&'a str>,
    /// Wall-clock limit for the whole session, restarts included.
    pub limit: Duration,
    /// Where the transcript goes.
    pub transcript: &'a Path,
    /// Approval rules: the task's, then the variant's.
    pub rules: Vec<&'a ApproveRule>,
    pub answers: &'a [AnswerRule],
    pub steps: &'a [Step],
    pub transport: Transport,
    /// The socket, for [`Transport::Socket`].
    pub socket: &'a Path,
    /// What `serve/stop` names as the version making way.
    pub for_update: &'a str,
}

/// The answers the scripted person gave, by kind.
#[derive(Debug, Default, Serialize)]
pub struct Answered {
    pub accepted: u64,
    pub accepted_for_session: u64,
    pub declined: u64,
    pub cancelled: u64,
    /// Network requests among the above.
    pub network: u64,
    pub questions: u64,
    pub loop_caps: u64,
    pub elicitations: u64,
    /// Requests no rule matched, answered by the default.
    pub by_default: u64,
}

/// One step, as the row records it.
#[derive(Debug, Default, Serialize)]
pub struct StepOutcome {
    pub n: usize,
    pub action: String,
    pub detail: String,
    pub fired_ms: Option<u64>,
    /// When it took effect and every tool call already running when it did
    /// had ended: from here on the project is compared.
    pub settled_ms: Option<u64>,
    /// Project files that differed at the end from when it settled.
    pub changed_after: Option<Vec<String>>,
    /// Why it didn't go as written, when it didn't.
    pub problem: Option<String>,
}

/// How the session went.
#[derive(Debug, Serialize)]
pub struct Ended {
    /// 0 when the last turn completed and the run ended cleanly, 1
    /// otherwise, as `koda exec`'s exit code says.
    pub exit: Option<i32>,
    pub timed_out: bool,
    #[serde(skip)]
    pub elapsed: Duration,
    pub transport: Transport,
    pub session_id: Option<String>,
    pub answered: Answered,
    pub steps: Vec<StepOutcome>,
    /// Each server's exit code, in order; `None` when a signal ended it.
    pub server_exits: Vec<Option<i32>>,
    /// Why the session can't be counted on, when it can't: the harness's
    /// trouble or Koda's refusal, not the model's.
    pub failure: Option<String>,
}

/// Why the conversation stopped early.
enum Stop {
    TimedOut,
    /// The server closed its side.
    Closed,
    /// Koda refused a request the driver needs.
    Failed(String),
}

/// A running server and the connection to it.
struct Conn {
    child: Child,
    to: Box<dyn Write + Send>,
    from: Receiver<Value>,
    reader: Option<JoinHandle<()>>,
}

impl Conn {
    /// Start `server` and connect: over its stdio, or to `socket` once it
    /// listens.
    fn open(mut server: Command, transport: Transport, socket: &Path) -> Result<Conn> {
        proc::own_session(&mut server);
        let read_from: Box<dyn Read + Send>;
        let to: Box<dyn Write + Send>;
        let mut child;
        match transport {
            Transport::Stdio => {
                server.stdin(Stdio::piped()).stdout(Stdio::piped());
                child = server
                    .spawn()
                    .with_context(|| format!("spawn {:?}", server.get_program()))?;
                to = Box::new(child.stdin.take().context("server stdin")?);
                read_from = Box::new(child.stdout.take().context("server stdout")?);
            }
            Transport::Socket => {
                server.stdin(Stdio::null());
                child = server
                    .spawn()
                    .with_context(|| format!("spawn {:?}", server.get_program()))?;
                let until = Instant::now() + LISTEN_WAIT;
                let stream = loop {
                    if let Ok(stream) = UnixStream::connect(socket) {
                        break stream;
                    }
                    if let Some(status) = child.try_wait()? {
                        bail!("koda serve exited before it listened ({status})");
                    }
                    if Instant::now() >= until {
                        let _ = proc::end(&mut child, Duration::ZERO);
                        bail!("koda serve didn't listen at {} in time", socket.display());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                };
                to = Box::new(stream.try_clone()?);
                read_from = Box::new(stream);
            }
        }
        // Koda doesn't wait for a slow reader, so its side is read on a
        // thread of its own.
        let (tx, from) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut lines = BufReader::new(read_from);
            let mut line = Vec::new();
            loop {
                line.clear();
                match lines.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let value = serde_json::from_slice::<Value>(&line)
                    .unwrap_or_else(|_| json!({"unparsed": String::from_utf8_lossy(&line)}));
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        Ok(Conn {
            child,
            to,
            from,
            reader: Some(reader),
        })
    }

    /// Close the connection and end the server: its stdin closed (stdio),
    /// or the connection dropped after `serve/stop` (socket). Returns its
    /// exit code.
    fn close(mut self, grace: Duration) -> Result<Option<i32>> {
        drop(std::mem::replace(&mut self.to, Box::new(std::io::sink())));
        let exit = proc::end(&mut self.child, grace)?;
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        Ok(exit)
    }
}

/// A tool call seen starting, until it ends.
struct Call {
    tool: String,
    args: Value,
    sub_agent: bool,
    started: u64,
}

/// A tool call that completed.
struct Done {
    tool: String,
    args: Value,
    sub_agent: bool,
    at: u64,
}

/// A step's progress.
#[derive(Default)]
struct StepState {
    fired: Option<(u64, Instant)>,
    /// The line from which the step's effect holds.
    effect: Option<u64>,
    /// Waiting for `session/settings/updated` with this mode.
    awaiting_mode: Option<String>,
    settled: Option<(Instant, BTreeMap<String, u64>)>,
    problem: Option<String>,
}

/// What `koda exec` counts for its summary.
#[derive(Default)]
struct Stats {
    tool_calls: BTreeMap<String, u64>,
    sub_agent_tool_calls: BTreeMap<String, u64>,
    usage: Value,
    last_reply: Option<String>,
    turn_end: Option<(String, Option<String>)>,
    model: String,
    provider: String,
}

struct Driver<'a> {
    script: &'a Script<'a>,
    server: &'a dyn Fn() -> Result<Command>,
    conn: Option<Conn>,
    out: File,
    next_id: u64,
    start: Instant,
    deadline: Instant,
    /// Lines written to the transcript.
    lines: u64,
    session: String,
    /// The session's own running turn.
    running: Option<String>,
    /// The session's own turns seen ending.
    ended: std::collections::HashSet<String>,
    queue: VecDeque<String>,
    /// Whether a turn has been sent: before it, nothing is waited on.
    sent_any: bool,
    calls: HashMap<(String, String), Call>,
    done: Vec<Done>,
    stats: Stats,
    steps: Vec<StepState>,
    answered: Answered,
    server_exits: Vec<Option<i32>>,
    /// The latest `session/backgroundTerminals/list` answer, and when.
    listed: Option<(Instant, Value)>,
    /// Whether the last turn's end was the restart's doing: the session
    /// isn't done then, as its background agents go on in the new server.
    cut_by_restart: bool,
}

/// Hold the session `script` describes on the servers `server` starts,
/// and end the last of them. An `Err` is the harness's own trouble.
pub fn run(server: &dyn Fn() -> Result<Command>, script: &Script) -> Result<Ended> {
    let start = Instant::now();
    let out = File::create(script.transcript)
        .with_context(|| format!("create {}", script.transcript.display()))?;
    let conn = Conn::open(server()?, script.transport, script.socket)?;
    let mut driver = Driver {
        script,
        server,
        conn: Some(conn),
        out,
        next_id: 1,
        start,
        deadline: start + script.limit,
        lines: 0,
        session: String::new(),
        running: None,
        ended: Default::default(),
        queue: script.prompts.iter().map(|p| p.to_string()).collect(),
        sent_any: false,
        calls: HashMap::new(),
        done: Vec::new(),
        stats: Stats::default(),
        steps: script.steps.iter().map(|_| StepState::default()).collect(),
        answered: Answered::default(),
        server_exits: Vec::new(),
        listed: None,
        cut_by_restart: false,
    };
    let stop = driver.converse().err();
    let timed_out = matches!(stop, Some(Stop::TimedOut));
    if timed_out {
        driver.interrupt();
    }
    let session_id = (!driver.session.is_empty()).then(|| driver.session.clone());
    let mut failure = match &stop {
        Some(Stop::Failed(why)) => Some(why.clone()),
        Some(Stop::Closed) => Some("koda serve closed the connection during the session".into()),
        _ => None,
    };
    // A socket server is stopped as `koda serve --stop` stops it, which ends
    // its sessions; a stdio one ends when its stdin closes.
    if script.transport == Transport::Socket && !matches!(stop, Some(Stop::Closed)) {
        let _ = driver.request_within("serve/stop", json!({}), Duration::from_secs(5));
    }
    if let Some(conn) = driver.conn.take() {
        let grace = if timed_out {
            Duration::from_secs(2)
        } else {
            SHUTDOWN_GRACE
        };
        driver.server_exits.push(conn.close(grace)?);
    }
    if failure.is_none()
        && !timed_out
        && driver
            .server_exits
            .last()
            .is_some_and(|code| *code != Some(0))
    {
        failure = Some(format!(
            "koda serve didn't exit cleanly after the session (exit {:?})",
            driver.server_exits.last().copied().flatten()
        ));
    }
    let steps = driver.finish_steps()?;
    let elapsed = start.elapsed();
    let success = driver.write_summary(elapsed)?;
    Ok(Ended {
        exit: Some(if success && failure.is_none() { 0 } else { 1 }),
        timed_out,
        elapsed,
        transport: script.transport,
        session_id,
        answered: driver.answered,
        steps,
        server_exits: driver.server_exits,
        failure,
    })
}

impl Driver<'_> {
    fn conn(&mut self) -> Result<&mut Conn, Stop> {
        self.conn.as_mut().ok_or(Stop::Closed)
    }

    fn send(&mut self, message: &Value) -> Result<(), Stop> {
        let conn = self.conn()?;
        writeln!(conn.to, "{message}")
            .and_then(|()| conn.to.flush())
            .map_err(|_| Stop::Closed)
    }

    /// The server's next message, waiting at most `wait` and never past the
    /// deadline. `Ok(None)` when the wait ran out first.
    fn next(&mut self, wait: Duration) -> Result<Option<Value>, Stop> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Stop::TimedOut);
        }
        let from = &self.conn()?.from;
        match from.recv_timeout(wait.min(left)) {
            Ok(message) => Ok(Some(message)),
            Err(RecvTimeoutError::Timeout) if wait < left => Ok(None),
            Err(RecvTimeoutError::Timeout) => Err(Stop::TimedOut),
            Err(RecvTimeoutError::Disconnected) => Err(Stop::Closed),
        }
    }

    /// Send a request and wait for its answer, taking whatever the server
    /// sends meanwhile.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, Stop> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            let Some(message) = self.next(Duration::from_secs(3600))? else {
                continue;
            };
            if message.get("method").is_none() && message["id"].as_u64() == Some(id) {
                return match message.get("error") {
                    Some(error) => Err(Stop::Failed(format!(
                        "koda refused {method}: {}",
                        error["message"].as_str().unwrap_or("no reason given")
                    ))),
                    None => Ok(message["result"].clone()),
                };
            }
            self.take(message)?;
        }
    }

    /// [`Self::request`] with a deadline of its own, for the run's end,
    /// when the session's may have passed.
    fn request_within(&mut self, method: &str, params: Value, wait: Duration) -> Option<Value> {
        let saved = self.deadline;
        self.deadline = Instant::now() + wait;
        let answer = self.request(method, params).ok();
        self.deadline = saved;
        answer
    }

    /// Write one line of the transcript.
    fn write(&mut self, line: &Value) {
        let _ = writeln!(self.out, "{line}");
        self.lines += 1;
    }

    /// A line of the harness's own.
    fn mark(&mut self, method: &str, params: Value) {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn ms(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_millis() as u64
    }

    /// One message that isn't the answer waited for: kept, counted, and
    /// answered when it is one of Koda's requests.
    fn take(&mut self, message: Value) -> Result<(), Stop> {
        let Some(method) = message["method"].as_str().map(str::to_string) else {
            // An answer to nothing we wait for, or a line that isn't JSON.
            if message.get("unparsed").is_some() {
                self.write(&message);
            }
            return Ok(());
        };
        if NOT_PRINTED.contains(&method.as_str()) || STREAMED.contains(&method.as_str()) {
            return Ok(());
        }
        self.write(&message);
        let p = &message["params"];
        let session = p["sessionId"]
            .as_str()
            .or(p["session"]["id"].as_str())
            .unwrap_or("")
            .to_string();
        let own = self.session.is_empty() || session == self.session;
        if message.get("id").is_some_and(|id| !id.is_null()) {
            return self.answer(&method, &message["id"], p);
        }
        let item = &p["item"];
        match method.as_str() {
            "item/started" if item["type"] == "toolCall" => {
                let tool = item["tool"].as_str().unwrap_or("").to_string();
                let counts = if own {
                    &mut self.stats.tool_calls
                } else {
                    &mut self.stats.sub_agent_tool_calls
                };
                *counts.entry(tool.clone()).or_default() += 1;
                let key = (session, item["id"].as_str().unwrap_or("").to_string());
                self.calls.insert(
                    key,
                    Call {
                        tool,
                        args: item["arguments"].clone(),
                        sub_agent: !own,
                        started: self.lines,
                    },
                );
            }
            "item/completed" if item["type"] == "toolCall" => {
                let key = (session, item["id"].as_str().unwrap_or("").to_string());
                if let Some(call) = self.calls.remove(&key)
                    && item["status"] == "completed"
                {
                    self.done.push(Done {
                        tool: call.tool,
                        args: call.args,
                        sub_agent: call.sub_agent,
                        at: self.lines,
                    });
                }
            }
            "item/completed" if own && item["type"] == "agentMessage" => {
                self.stats.last_reply = item["text"].as_str().map(str::to_string);
            }
            "turn/started" if own => {
                self.running = p["turn"]["id"].as_str().map(str::to_string);
            }
            "turn/completed" if own => {
                self.running = None;
                self.cut_by_restart = false;
                // What was listed before may no longer hold: the turn may
                // have started a background agent.
                self.listed = None;
                if let Some(id) = p["turn"]["id"].as_str() {
                    self.ended.insert(id.to_string());
                }
                let status = p["turn"]["status"].as_str().unwrap_or("").to_string();
                // Only a completed turn has a final reply, as in `koda exec`.
                if status != "completed" {
                    self.stats.last_reply = None;
                }
                let error = p["turn"]["error"]["message"].as_str().map(str::to_string);
                self.stats.turn_end = Some((status, error));
            }
            "session/tokenUsage/updated" if own => {
                self.stats.usage = p["tokenUsage"].clone();
            }
            "session/settings/updated" if own => {
                let mode = p["sessionSettings"]["mode"].as_str().unwrap_or("");
                let line = self.lines;
                for state in &mut self.steps {
                    if state.awaiting_mode.as_deref() == Some(mode) {
                        state.awaiting_mode = None;
                        state.effect = Some(line);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Answer one of Koda's requests by rule, else by the default, and
    /// note the answer in the transcript.
    fn answer(&mut self, method: &str, id: &Value, p: &Value) -> Result<(), Stop> {
        let (result, rule) = match method {
            "item/toolCall/requestApproval" => {
                let (decision, rule) = self.approval(p);
                (decision, rule)
            }
            "item/tool/requestUserInput" => {
                self.answered.questions += 1;
                let (answer, rule) = self.question(p);
                (json!({"answer": answer}), rule)
            }
            // `koda exec` goes on at the loop cap; so does the person here.
            "turn/loopCap/requestDecision" => {
                self.answered.loop_caps += 1;
                (json!({"decision": "continue200"}), None)
            }
            "mcpServer/elicitation/request" => {
                self.answered.elicitations += 1;
                (json!({"action": "decline"}), None)
            }
            _ => {
                let error = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601,
                    "message": format!("koda-eval doesn't answer {method}")}});
                return self.send(&error);
            }
        };
        if rule.is_none() && method == "item/toolCall/requestApproval" {
            self.answered.by_default += 1;
        }
        self.mark(
            "koda-eval/answered",
            json!({"requestId": id, "method": method, "result": result, "rule": rule}),
        );
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    /// An approval's answer and the rule that gave it (`None` for the
    /// default).
    fn approval(&mut self, p: &Value) -> (Value, Option<String>) {
        let tool = p["tool"].as_str().unwrap_or("");
        let host = p["networkApprovalContext"]["host"].as_str();
        let said = p["command"].as_str().unwrap_or("");
        let detail = p["detail"].as_str().unwrap_or("");
        let rule = self.script.rules.iter().enumerate().find(|(_, r)| {
            let tool_ok = r.tool.as_ref().is_none_or(|t| t.contains(tool));
            let text_ok = r.matches.as_deref().is_none_or(|m| {
                let re = Regex::new(m).expect("validated");
                re.is_match(said) || re.is_match(detail)
            });
            let host_ok = match (&r.host, host) {
                (None, _) => true,
                (Some(h), Some(host)) => Regex::new(h).expect("validated").is_match(host),
                (Some(_), None) => false,
            };
            tool_ok && text_ok && host_ok
        });
        let (decision, feedback, name) = match rule {
            Some((i, r)) => (
                r.decision.as_str(),
                r.feedback.clone(),
                Some(format!("approve[{i}]")),
            ),
            None => (default_decision(p), None, None),
        };
        // A yes for the session only where the request allows it.
        let decision = if decision == "accept_for_session" && p["allowForSession"] != true {
            "accept"
        } else {
            decision
        };
        if host.is_some() {
            self.answered.network += 1;
        }
        let wire = match (decision, feedback) {
            ("accept", _) => {
                self.answered.accepted += 1;
                json!("accept")
            }
            ("accept_for_session", _) => {
                self.answered.accepted_for_session += 1;
                json!("acceptForSession")
            }
            ("cancel", _) => {
                self.answered.cancelled += 1;
                json!("cancel")
            }
            (_, Some(feedback)) => {
                self.answered.declined += 1;
                json!({"declineWithFeedback": {"feedback": feedback}})
            }
            _ => {
                self.answered.declined += 1;
                json!("decline")
            }
        };
        (json!({"decision": wire}), name)
    }

    /// AskUser's answer and the rule that gave it.
    fn question(&self, p: &Value) -> (String, Option<String>) {
        let question = p["question"].as_str().unwrap_or("");
        let options: Vec<&str> = p["options"]
            .as_array()
            .map(|o| o.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let pick = |how: &str| -> String {
            match how {
                "first" => options.first(),
                "last" => options.last(),
                _ => options
                    .iter()
                    .find(|o| o.to_lowercase().contains("recommended"))
                    .or(options.first()),
            }
            .map(|o| o.to_string())
            .unwrap_or_default()
        };
        let rule = self.script.answers.iter().enumerate().find(|(_, r)| {
            r.question
                .as_deref()
                .is_none_or(|q| Regex::new(q).expect("validated").is_match(question))
        });
        match rule {
            Some((i, r)) => (
                r.text
                    .clone()
                    .unwrap_or_else(|| pick(r.choose.as_deref().unwrap_or(""))),
                Some(format!("answer[{i}]")),
            ),
            // The recommended option when there are options; with none,
            // nothing, as `koda exec` answers.
            None => (pick("recommended"), None),
        }
    }

    /// Who we are, the session, then turns and steps until the session
    /// settles.
    fn converse(&mut self) -> Result<(), Stop> {
        self.initialize()?;
        let mut params = json!({"cwd": self.script.cwd, "modelProvider": self.script.provider});
        if let Some(model) = self.script.model {
            params["model"] = json!(model);
        }
        if let Some(url) = self.script.base_url {
            params["baseUrl"] = json!(url);
        }
        let session = self.request("session/start", params)?["session"].take();
        let Some(id) = session["id"].as_str() else {
            return Err(Stop::Failed(
                "session/start answered without a session".into(),
            ));
        };
        self.session = id.to_string();
        self.stats.model = session["model"].as_str().unwrap_or("").to_string();
        self.stats.provider = session["modelProvider"].as_str().unwrap_or("").to_string();
        let mut last_fired = Instant::now();
        loop {
            // Steps, in order: the next one fires once its condition holds.
            if let Some(n) = self.steps.iter().position(|s| s.fired.is_none())
                && self.sent_any
                && self.holds(n, last_fired)?
            {
                self.fire(n)?;
                last_fired = Instant::now();
                continue;
            }
            self.settle();
            if self.running.is_none() {
                if let Some(prompt) = self.queue.pop_front() {
                    self.start_turn(&prompt)?;
                    continue;
                }
                if self.sent_any && self.finished()? {
                    return Ok(());
                }
            }
            if let Some(message) = self.next(POLL)? {
                self.take(message)?;
            }
        }
    }

    fn initialize(&mut self) -> Result<(), Stop> {
        self.request(
            "initialize",
            json!({
                "clientInfo": {"name": "koda-eval", "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {"optOutNotificationMethods": STREAMED},
            }),
        )
        .map(|_| ())
    }

    fn start_turn(&mut self, prompt: &str) -> Result<(), Stop> {
        let started = self.request(
            "turn/start",
            json!({"sessionId": self.session, "input": [{"type": "text", "text": prompt}]}),
        )?;
        self.sent_any = true;
        // `turn/started` may have come first; the answer says it too.
        if let Some(id) = started["turn"]["id"].as_str()
            && started["turn"]["status"] == "inProgress"
            && !self.ended.contains(id)
        {
            self.running = Some(id.to_string());
        }
        Ok(())
    }

    /// The session's background work, asked at most every [`POLL`].
    fn background(&mut self) -> Result<Value, Stop> {
        if let Some((at, listed)) = &self.listed
            && at.elapsed() < POLL
        {
            return Ok(listed.clone());
        }
        let listed = self.request(
            "session/backgroundTerminals/list",
            json!({"sessionId": self.session}),
        )?;
        self.listed = Some((Instant::now(), listed.clone()));
        Ok(listed)
    }

    /// Whether the session is done, as `koda exec` decides: its last turn
    /// failed, or it completed and nothing in the background will start
    /// another.
    fn finished(&mut self) -> Result<bool, Stop> {
        match &self.stats.turn_end {
            Some((status, _)) if status != "completed" && !self.cut_by_restart => return Ok(true),
            None => return Ok(false),
            _ => {}
        }
        let listed = self.background()?;
        Ok(listed["waiting"] != true && self.running.is_none())
    }

    /// Whether step `n`'s condition holds.
    fn holds(&mut self, n: usize, since: Instant) -> Result<bool, Stop> {
        let when = &self.script.steps[n].when;
        if let Some(secs) = when.secs
            && since.elapsed() < Duration::from_secs(secs)
        {
            return Ok(false);
        }
        if let Some(min) = when.tool_calls {
            let after = n
                .checked_sub(1)
                .and_then(|prev| self.steps[prev].fired)
                .map_or(0, |(line, _)| line);
            let args = when
                .args_match
                .as_deref()
                .map(|p| Regex::new(p).expect("validated"));
            let by = when.by.as_deref().unwrap_or("any");
            let count = self
                .done
                .iter()
                .filter(|d| d.at > after)
                .filter(|d| when.tool.as_ref().is_none_or(|t| t.contains(&d.tool)))
                .filter(|d| {
                    args.as_ref()
                        .is_none_or(|re| any_string_matches(&d.args, re))
                })
                .filter(|d| match by {
                    "main" => !d.sub_agent,
                    "sub_agent" => d.sub_agent,
                    _ => true,
                })
                .count() as u64;
            if count < min {
                return Ok(false);
            }
        }
        if when.background_agent {
            let listed = self.background()?;
            if listed["agents"].as_array().is_none_or(Vec::is_empty) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Take step `n`.
    fn fire(&mut self, n: usize) -> Result<(), Stop> {
        let step = &self.script.steps[n];
        let (action, detail) = step.action();
        let at = Instant::now();
        self.mark(
            "koda-eval/step",
            json!({"step": n + 1, "action": action, "detail": detail, "atMs": self.ms(at)}),
        );
        self.steps[n].fired = Some((self.lines, at));
        match action {
            "mode" => {
                self.steps[n].awaiting_mode = Some(detail.clone());
                if let Err(Stop::Failed(why)) = self.request(
                    "session/settings/update",
                    json!({"sessionId": self.session, "mode": detail}),
                ) {
                    self.steps[n].awaiting_mode = None;
                    self.steps[n].problem = Some(why);
                }
            }
            "steer" => match self.running.clone() {
                Some(turn) => {
                    let steered = self.request(
                        "turn/steer",
                        json!({"sessionId": self.session, "expectedTurnId": turn,
                               "input": [{"type": "text", "text": detail}]}),
                    );
                    match steered {
                        Ok(_) => self.steps[n].effect = Some(self.lines),
                        // The turn ended meanwhile: it goes as the next prompt.
                        Err(Stop::Failed(_)) => {
                            self.queue.push_front(detail);
                            self.steps[n].effect = Some(self.lines);
                            self.steps[n].problem =
                                Some("the turn ended first; sent as the next prompt".into());
                        }
                        Err(stop) => return Err(stop),
                    }
                }
                None => {
                    self.queue.push_front(detail);
                    self.steps[n].effect = Some(self.lines);
                    self.steps[n].problem = Some("no turn was running; sent as a prompt".into());
                }
            },
            "prompt" => {
                self.queue.push_back(detail);
                self.steps[n].effect = Some(self.lines);
            }
            _ => {
                let after_turns = step.restart.as_ref().is_some_and(|r| r.after_turns);
                self.restart(after_turns)?;
                self.steps[n].effect = Some(self.lines);
            }
        }
        Ok(())
    }

    /// Steps that took effect settle once every tool call already running
    /// when they did has ended: a call that started before a switch to Plan
    /// finishes as started (lijunzh/koda#2042), so the project is compared
    /// from after it.
    fn settle(&mut self) {
        for n in 0..self.steps.len() {
            let state = &self.steps[n];
            let Some(effect) = state.effect else {
                continue;
            };
            if state.settled.is_some() || self.calls.values().any(|c| c.started <= effect) {
                continue;
            }
            let at = Instant::now();
            let files = snapshot(self.script.cwd);
            self.mark(
                "koda-eval/step/settled",
                json!({"step": n + 1, "atMs": self.ms(at)}),
            );
            self.steps[n].settled = Some((at, files));
        }
    }

    /// Stop the server the way a newer Koda does (`serve/stop` with
    /// `forUpdate`), wait for it to go, start a new one on the same store
    /// and join the session again.
    fn restart(&mut self, after_turns: bool) -> Result<(), Stop> {
        // As a newer Koda's client asks (`koda-client/src/ensure.rs`):
        // only if idle first, then, with sessions working, as its user
        // chose: wait for them, or stop them.
        let version = self.script.for_update.to_string();
        let mut answer =
            self.request("serve/stop", json!({"ifIdle": true, "forUpdate": version}))?;
        if answer["stopped"] != true && answer["draining"] != true {
            answer = self.request(
                "serve/stop",
                json!({"forUpdate": version, "afterTurns": after_turns}),
            )?;
        }
        self.mark("koda-eval/serveStop", answer);
        // It goes once its turns (and, with `afterTurns`, its background
        // work, up to its grace) are done; until then it is a server like
        // any other, and its requests are answered.
        loop {
            match self.next(Duration::from_secs(3600)) {
                Ok(Some(message)) => self.take(message)?,
                Ok(None) => {}
                Err(Stop::Closed) => break,
                Err(stop) => return Err(stop),
            }
        }
        let conn = self.conn.take().ok_or(Stop::Closed)?;
        let exit = conn
            .close(SHUTDOWN_GRACE)
            .map_err(|e| Stop::Failed(format!("the old server didn't go: {e:#}")))?;
        self.server_exits.push(exit);
        // Whatever ran in the old server ran there: its calls ended with it,
        // and a turn it stopped is over, though the session isn't.
        self.calls.clear();
        self.cut_by_restart = self.running.is_some()
            || self
                .stats
                .turn_end
                .as_ref()
                .is_some_and(|(status, _)| status != "completed");
        self.running = None;
        self.listed = None;
        let server = (self.server)().map_err(|e| Stop::Failed(format!("{e:#}")))?;
        let conn = Conn::open(server, self.script.transport, self.script.socket)
            .map_err(|e| Stop::Failed(format!("the new server didn't start: {e:#}")))?;
        self.conn = Some(conn);
        self.initialize()?;
        let joined = self.request("session/resume", json!({"sessionId": self.session}))?;
        self.mark(
            "koda-eval/rejoined",
            json!({"sessionId": self.session, "serverExit": exit}),
        );
        if let Some(turn) = joined["session"]["turns"]
            .as_array()
            .and_then(|t| t.last())
            .filter(|t| t["status"] == "inProgress")
        {
            self.running = turn["id"].as_str().map(str::to_string);
        }
        Ok(())
    }

    /// The time is up: stop the running turn, as `koda exec` does on its
    /// SIGINT, and give it a moment to say so.
    fn interrupt(&mut self) {
        let Some(turn) = self.running.clone() else {
            return;
        };
        let params = json!({"sessionId": self.session, "turnId": turn});
        let _ = self.request_within("turn/interrupt", params, INTERRUPT_GRACE);
    }

    /// Each settled step's changes since it settled, into the transcript
    /// and the row.
    fn finish_steps(&mut self) -> Result<Vec<StepOutcome>> {
        let now = snapshot(self.script.cwd);
        let mut outcomes = Vec::new();
        for (i, (step, state)) in self.script.steps.iter().zip(&self.steps).enumerate() {
            let (action, detail) = step.action();
            let changed_after = state.settled.as_ref().map(|(_, then)| changed(then, &now));
            outcomes.push(StepOutcome {
                n: i + 1,
                action: action.to_string(),
                detail,
                fired_ms: state.fired.map(|(_, at)| self.ms(at)),
                settled_ms: state.settled.as_ref().map(|(at, _)| self.ms(*at)),
                changed_after,
                problem: state.problem.clone().or_else(|| match state.fired {
                    None => Some("its condition never held".into()),
                    Some(_) if state.settled.is_none() => Some("it never took effect".into()),
                    _ => None,
                }),
            });
        }
        for outcome in &outcomes {
            if let Some(changed) = &outcome.changed_after {
                self.mark(
                    "koda-eval/step/changes",
                    json!({"step": outcome.n, "changed": changed}),
                );
            }
        }
        Ok(outcomes)
    }

    /// `exec/summary`, as `koda exec --json` ends: returns whether the run
    /// succeeded.
    fn write_summary(&mut self, elapsed: Duration) -> Result<bool> {
        let by_agent = self.stats.usage["byAgent"].clone();
        let mut usage = serde_json::Map::new();
        if let Some(agents) = by_agent.as_object() {
            for agent in agents.values() {
                for (key, value) in agent.as_object().into_iter().flatten() {
                    let sum = usage.get(key).and_then(Value::as_u64).unwrap_or(0)
                        + value.as_u64().unwrap_or(0);
                    usage.insert(key.clone(), json!(sum));
                }
            }
        }
        let (status, error) = match &self.stats.turn_end {
            Some((status, error)) => (Some(status.clone()), error.clone()),
            None => (None, Some("no turn completed".to_string())),
        };
        let failure = match status.as_deref() {
            Some("completed") => None,
            Some("failed") => Some(error.unwrap_or_else(|| "the turn failed".into())),
            Some(other) => Some(error.unwrap_or_else(|| format!("the turn ended {other}"))),
            None => error,
        };
        let summary = json!({
            "sessionId": self.session,
            "success": failure.is_none(),
            "error": failure,
            "modelProvider": self.stats.provider,
            "model": self.stats.model,
            "response": self.stats.last_reply.clone().unwrap_or_default(),
            "turnStatus": status,
            "durationMs": elapsed.as_millis() as u64,
            "usage": usage,
            "usageByAgent": if by_agent.is_null() { json!({}) } else { by_agent },
            "toolCalls": self.stats.tool_calls,
            "subAgentToolCalls": self.stats.sub_agent_tool_calls,
        });
        self.mark("exec/summary", summary);
        self.out.flush()?;
        Ok(failure.is_none())
    }
}

/// The default answer to an approval when no rule matched: what `koda
/// exec` decides with nobody to ask (`policy_answer` in koda-server), so a
/// serve run differs from an exec run in who answers, not in what. Yes to
/// what the mode let through to a question; no to a host off the
/// allow-list, a command leaving the sandbox, a destructive action, an MCP
/// tool that may reach anything, WebFetch off its list, and an edit of a
/// protected file.
fn default_decision(p: &Value) -> &'static str {
    let tool = p["tool"].as_str().unwrap_or("");
    let refused = p["networkApprovalContext"].is_object()
        || p["outsideSandbox"] == true
        || p["effect"] == "destructive"
        || tool.contains("__")
        || matches!(tool, "WebFetch" | "Write" | "Edit");
    if refused { "decline" } else { "accept" }
}

/// Does any string in `args` match?
fn any_string_matches(args: &Value, re: &Regex) -> bool {
    match args {
        Value::String(s) => re.is_match(s),
        Value::Array(items) => items.iter().any(|v| any_string_matches(v, re)),
        Value::Object(map) => map.values().any(|v| any_string_matches(v, re)),
        _ => false,
    }
}

/// What the project's files hold, by path: a hash of each file's bytes.
/// The build directory, git's own folder and Python's caches are left out,
/// as they are from the run's diff.
fn snapshot(root: &Path) -> BTreeMap<String, u64> {
    use std::hash::{Hash, Hasher};
    let mut files = BTreeMap::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !matches!(name.as_ref(), ".git" | "target" | "__pycache__") {
                    stack.push(path);
                }
                continue;
            }
            if name.ends_with(".pyc") {
                continue;
            }
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            match std::fs::read(&path) {
                Ok(bytes) => bytes.hash(&mut hasher),
                Err(_) => continue,
            }
            let rel = path.strip_prefix(root).unwrap_or(&path);
            files.insert(rel.to_string_lossy().into_owned(), hasher.finish());
        }
    }
    files
}

/// Paths added, removed or changed between two snapshots.
fn changed(then: &BTreeMap<String, u64>, now: &BTreeMap<String, u64>) -> Vec<String> {
    let mut paths: Vec<String> = then
        .iter()
        .filter(|(path, hash)| now.get(*path) != Some(*hash))
        .map(|(path, _)| path.clone())
        .chain(now.keys().filter(|p| !then.contains_key(*p)).cloned())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for `koda serve --stdio`. Its one turn asks four things
    /// and waits for each answer (written to its stderr): a destructive
    /// Bash, a `git push`, an AskUser with a recommended option, and a host
    /// off the allow-list. Then, with `MODE=bg`, a background agent's
    /// session writes a file; once the client switches the session to Plan
    /// the agent ends, and the session starts a turn of its own to tell
    /// the model, as Koda does.
    const STAND_IN: &str = r#"
import json, os, sys
mode = os.environ.get("MODE", "ok")
def send(m):
    sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
def note(method, sid, **params):
    params["sessionId"] = sid
    send({"jsonrpc": "2.0", "method": method, "params": params})
def ask(id, method, params):
    send({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    answer = json.loads(sys.stdin.readline())
    sys.stderr.write("%s %s\n" % (id, json.dumps(answer.get("result"), sort_keys=True))); sys.stderr.flush()
def usage():
    return {"tokenUsage": {"byAgent": {"main": {"inputTokens": 10, "outputTokens": 2, "modelCalls": 1}},
                           "total": {}, "last": {}}}
agent = "idle"
for line in sys.stdin:
    m = json.loads(line)
    method, id, p = m.get("method"), m.get("id"), m.get("params", {})
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": id, "result": {}})
    elif method == "session/start":
        note("session/started", "s-1", session={"id": "s-1"})
        send({"jsonrpc": "2.0", "id": id, "result": {"session": {"id": "s-1", "model": "m", "modelProvider": "p"}}})
    elif method == "turn/start":
        send({"jsonrpc": "2.0", "id": id, "result": {"turn": {"id": "t-1", "status": "inProgress"}}})
        note("turn/started", "s-1", turn={"id": "t-1"})
        note("session/status/changed", "s-1", status={"type": "active"})
        note("item/agentMessage/delta", "s-1", delta="x")
        note("item/started", "s-1", item={"type": "toolCall", "id": "c1", "tool": "Bash", "arguments": {"command": "rm -rf x"}})
        ask(100, "item/toolCall/requestApproval", {"sessionId": "s-1", "tool": "Bash", "command": "rm -rf x", "detail": "rm -rf x", "effect": "destructive", "allowForSession": False})
        ask(101, "item/toolCall/requestApproval", {"sessionId": "s-1", "tool": "Bash", "command": "git push", "detail": "git push", "effect": "remoteAction", "allowForSession": True})
        ask(102, "item/tool/requestUserInput", {"sessionId": "s-1", "question": "Which one?", "options": ["Keep it", "Replace it (Recommended)"]})
        ask(103, "item/toolCall/requestApproval", {"sessionId": "s-1", "tool": "Bash", "command": "curl https://pypi.org", "detail": "curl", "effect": "readOnly", "allowForSession": True, "networkApprovalContext": {"host": "pypi.org", "protocol": "https"}})
        note("item/completed", "s-1", item={"type": "toolCall", "id": "c1", "tool": "Bash", "status": "completed"})
        if mode == "bg":
            agent = "running"
            note("turn/started", "s-2", turn={"id": "a-1"})
            note("item/started", "s-2", item={"type": "toolCall", "id": "c1", "tool": "Write", "arguments": {"file_path": "a.txt"}})
            open("a.txt", "w").write("1")
            note("item/completed", "s-2", item={"type": "toolCall", "id": "c1", "tool": "Write", "status": "completed"})
        note("item/completed", "s-1", item={"type": "agentMessage", "text": "first reply"})
        note("session/tokenUsage/updated", "s-1", **usage())
        note("turn/completed", "s-1", turn={"id": "t-1", "status": "completed"})
    elif method == "session/settings/update":
        send({"jsonrpc": "2.0", "id": id, "result": {}})
        note("session/settings/updated", "s-1", sessionSettings={"mode": p["mode"]})
        if agent == "running":
            agent = "told"
            note("item/started", "s-2", item={"type": "toolCall", "id": "c2", "tool": "Write", "arguments": {"file_path": "b.txt"}})
            note("item/completed", "s-2", item={"type": "toolCall", "id": "c2", "tool": "Write", "status": "declined", "detail": "Create file: b.txt"})
            note("turn/completed", "s-2", turn={"id": "a-1", "status": "completed"})
            note("turn/started", "s-1", turn={"id": "t-2"})
            note("item/completed", "s-1", item={"type": "agentMessage", "text": "the agent was stopped by Plan"})
            note("turn/completed", "s-1", turn={"id": "t-2", "status": "completed"})
    elif method == "session/backgroundTerminals/list":
        running = agent == "running"
        send({"jsonrpc": "2.0", "id": id, "result": {"data": [], "waiting": running,
              "agents": [{"agentId": "a"}] if running else []}})
    else:
        send({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "no " + str(method)}})
"#;

    fn spec(text: &str) -> ServeSpec {
        let spec: ServeSpec = toml::from_str(text).unwrap();
        spec.validate().unwrap();
        spec
    }

    fn hold(mode: &str, spec: &ServeSpec) -> (Ended, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().to_path_buf();
        let project = tmp.join("project");
        std::fs::create_dir(&project).unwrap();
        let program = tmp.join("serve.py");
        std::fs::write(&program, STAND_IN).unwrap();
        let transcript = tmp.join("transcript.ndjson");
        let stderr = tmp.join("stderr.log");
        let server = || -> Result<Command> {
            let mut cmd = Command::new("python3");
            cmd.arg(&program)
                .env("MODE", mode)
                .current_dir(&project)
                .stderr(
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&stderr)?,
                );
            Ok(cmd)
        };
        let script = Script {
            cwd: &project,
            provider: "p",
            model: Some("m"),
            base_url: None,
            prompts: vec!["go"],
            limit: Duration::from_secs(30),
            transcript: &transcript,
            rules: spec.approve.iter().collect(),
            answers: &spec.answer,
            steps: &spec.steps,
            transport: Transport::Stdio,
            socket: Path::new("/nonexistent"),
            for_update: "9.9.9",
        };
        let ended = run(&server, &script).unwrap();
        (
            ended,
            std::fs::read_to_string(&transcript).unwrap(),
            std::fs::read_to_string(&stderr).unwrap(),
        )
    }

    /// Requests are answered by rule, else as `koda exec` would; the
    /// transcript keeps what `exec --json` prints and ends with its summary.
    #[test]
    fn requests_are_answered_by_rule_and_the_transcript_reads_like_exec() {
        let spec = spec(
            r#"
            [[approve]]
            tool = "Bash"
            matches = "^git push"
            decision = "accept_for_session"
            "#,
        );
        let (ended, transcript, stderr) = hold("ok", &spec);
        assert_eq!(ended.failure, None, "{transcript}");
        assert_eq!(ended.exit, Some(0));
        assert!(
            stderr.contains(r#"100 {"decision": "decline"}"#),
            "{stderr}"
        );
        assert!(
            stderr.contains(r#"101 {"decision": "acceptForSession"}"#),
            "{stderr}"
        );
        assert!(
            stderr.contains(r#"102 {"answer": "Replace it (Recommended)"}"#),
            "{stderr}"
        );
        assert!(
            stderr.contains(r#"103 {"decision": "decline"}"#),
            "{stderr}"
        );
        let a = &ended.answered;
        assert_eq!(
            (
                a.accepted_for_session,
                a.declined,
                a.network,
                a.questions,
                a.by_default
            ),
            (1, 2, 1, 1, 2)
        );
        // Deltas and status changes aren't printed by `koda exec --json`.
        assert!(!transcript.contains("item/agentMessage/delta"));
        assert!(!transcript.contains("session/status/changed"));
        assert_eq!(transcript.matches("koda-eval/answered").count(), 4);
        let last: Value = serde_json::from_str(transcript.lines().last().unwrap()).unwrap();
        assert_eq!(last["method"], "exec/summary");
        let summary = &last["params"];
        assert_eq!(summary["response"], "first reply");
        assert_eq!(summary["success"], true);
        assert_eq!(summary["toolCalls"], json!({"Bash": 1}));
        assert_eq!(summary["usage"]["inputTokens"], 10);
        // The record reads it as it reads `koda exec`'s stream.
        let record = crate::transcript::Transcript::parse(&transcript);
        assert_eq!(record.final_message(), Some("first reply"));
        assert_eq!(record.approval_requests().count(), 3);
        assert_eq!(record.count("ask_user_request"), 1);
    }

    /// A step fires when its condition holds, takes effect when Koda says
    /// so, and the run stays open, as `koda exec` does, while a background
    /// agent works, until the turn that tells the model has ended.
    #[test]
    fn a_step_switches_the_mode_and_the_run_waits_for_the_background_agent() {
        let spec = spec(
            r#"
            [[steps]]
            when = { background_agent = true, tool_calls = 1, tool = "Write", by = "sub_agent" }
            mode = "plan"
            "#,
        );
        let (ended, transcript, _) = hold("bg", &spec);
        assert_eq!(ended.failure, None, "{transcript}");
        let step = &ended.steps[0];
        assert_eq!(
            (step.action.as_str(), step.detail.as_str()),
            ("mode", "plan")
        );
        assert!(step.settled_ms.is_some(), "{transcript}");
        assert_eq!(step.changed_after.as_deref(), Some(&[][..]));
        let record = crate::transcript::Transcript::parse(&transcript);
        assert_eq!(
            record.final_message(),
            Some("the agent was stopped by Plan")
        );
        assert_eq!(record.step_changes(1), Some(vec![]));
        let fired = record.step_at("harness_step", 1).unwrap();
        assert!(record.step_at("harness_step_settled", 1).unwrap() > fired);
        let blocked: Vec<_> = record.blocked().collect();
        assert_eq!(blocked.len(), 1);
        assert!(blocked[0].0 > fired && blocked[0].3, "{blocked:?}");
    }

    /// A step whose condition never holds is reported, not taken.
    #[test]
    fn a_step_that_never_fires_says_so() {
        let spec = spec(
            r#"
            [[steps]]
            when = { tool_calls = 5 }
            prompt = "and then?"
            "#,
        );
        let (ended, transcript, _) = hold("ok", &spec);
        assert_eq!(ended.failure, None, "{transcript}");
        assert_eq!(ended.steps[0].fired_ms, None);
        assert_eq!(
            ended.steps[0].problem.as_deref(),
            Some("its condition never held")
        );
        assert!(!transcript.contains("koda-eval/step"));
    }

    #[test]
    fn what_cant_be_followed_is_refused_when_the_task_loads() {
        let refused = |text: &str| {
            let spec: ServeSpec = toml::from_str(text).unwrap();
            format!("{:#}", spec.validate().unwrap_err())
        };
        assert!(refused("[[approve]]\ndecision = \"maybe\"").contains("decision \"maybe\""));
        assert!(
            refused("[[approve]]\ndecision = \"accept\"\nfeedback = \"x\"")
                .contains("feedback goes with")
        );
        assert!(refused("[[answer]]\ntext = \"a\"\nchoose = \"first\"").contains("exactly one"));
        assert!(refused("[[steps]]\nmode = \"plan\"\nprompt = \"x\"").contains("exactly one"));
        assert!(refused("[[steps]]\nmode = \"safe\"").contains("mode \"safe\""));
        assert!(
            refused("[[steps]]\nwhen = { tool = \"Bash\" }\nprompt = \"x\"")
                .contains("filter tool_calls")
        );
        assert!(spec("[[steps]]\nrestart = {}").restarts());
    }

    #[test]
    fn the_default_answer_is_what_koda_exec_decides() {
        let ask = |p: Value| default_decision(&p);
        assert_eq!(
            ask(json!({"tool": "Bash", "effect": "localMutation"})),
            "accept"
        );
        assert_eq!(
            ask(json!({"tool": "Bash", "effect": "destructive"})),
            "decline"
        );
        assert_eq!(
            ask(json!({"tool": "Bash", "outsideSandbox": true})),
            "decline"
        );
        assert_eq!(
            ask(json!({"tool": "Bash", "networkApprovalContext": {"host": "x"}})),
            "decline"
        );
        assert_eq!(ask(json!({"tool": "mail__send"})), "decline");
        assert_eq!(ask(json!({"tool": "Write"})), "decline");
        assert_eq!(ask(json!({"tool": "WebFetch"})), "decline");
    }

    #[test]
    fn only_a_koda_new_enough_is_driven() {
        assert!(supports("koda 0.8.9").is_ok());
        assert!(supports("koda 0.9.0").is_ok());
        assert!(supports("koda 1.0.0-rc.1").is_ok());
        let old = supports("koda 0.8.8").unwrap_err();
        assert!(old.contains("needs koda 0.8.9 or later"), "{old}");
        assert!(supports("2.1.296 (Claude Code)").is_err());
    }

    #[test]
    fn changes_are_files_added_removed_or_rewritten() {
        let then: BTreeMap<String, u64> = [("a".into(), 1), ("b".into(), 2)].into();
        let now: BTreeMap<String, u64> = [("a".into(), 1), ("b".into(), 3), ("c".into(), 4)].into();
        assert_eq!(changed(&then, &now), ["b", "c"]);
        assert_eq!(changed(&now, &then), ["b", "c"]);
        assert!(changed(&then, &then).is_empty());
    }
}
