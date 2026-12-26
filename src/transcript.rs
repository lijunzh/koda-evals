//! A run's record: what the agent did, in the harness's own format, queried
//! by the transcript predicates (`check.rs`) and the behaviour signals on
//! every results row.
//!
//! Koda's wire protocol will keep changing, so grading never reads it after
//! the run. At capture, [`Transcript::read`] parses the agent's
//! `transcript.ndjson` once and keeps only what checks use, normalized; the
//! run saves that as `record.json` ([`RECORD_FILE`]), and regrading and
//! reports read the record alone. A new koda protocol changes the capture
//! code here, never the saved runs. Codex's `rollout-trace` crate does the
//! same: its own schema, and consumers read the reduced form.
//!
//! The record keeps these event kinds, in order: `tool_call_start` {id, name,
//! args, sub_agent}, `tool_call_result` {id, name, output, outcome?},
//! `text_done`, `approval_request` {tool_name, effect, detail},
//! `action_blocked` {tool_name, detail}, `ask_user_request`, `compaction`
//! {status, summary_tokens?}, `loop_guard`, `turn_end` {reason: {kind}};
//! from the serve driver's own lines (`serve.rs`), `harness_step` {step,
//! action, detail}, `harness_step_settled` {step} and
//! `harness_step_changes` {step, changed}; plus the run summary, the protocol and koda version the stream opened
//! with, what the speed figure is made of ([`Timing`]), and a count of every event type the agent sent. The names come from koda's protocol 1 and are
//! now the harness's own, changed only by bumping [`RECORD_SCHEMA`].
//!
//! Capture reads three shapes. Protocol 2 is koda 0.7's client protocol, from
//! `koda exec --json`: JSON-RPC notifications where a tool call is an item
//! that starts and completes. Protocols 3 and 4 and koda 0.8 on, which names
//! no protocol (its clients and server ship as one version, as Codex's do),
//! write the same shape. Protocol 1 is koda 0.6's `stream-json`, which
//! the peer wrappers (`bin/*-as-koda`) still write. The shape before protocol 1
//! sent `is_sub_agent`, no `outcome`, and compaction and the loop guard as
//! `info` and `warn` text. Each becomes the same record: protocol 2's
//! messages are read into protocol 1's event names, and what protocol 1 never
//! had stays out (a result for a call that didn't run or a sub-agent made),
//! so a run grades the same whichever protocol carried it.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The `koda exec --json` protocols this reader reads when a stream names
/// one: 2 (koda 0.7.0 to 0.7.12), 3 (0.7.13, which took Codex's names:
/// `modelProvider`, `cacheWriteInputTokens`, `reasoningOutputTokens`) and 4
/// (0.7.14, whose change, flat stored turn items, isn't in what `koda exec`
/// writes). Koda 0.8 dropped `protocolVersion`; its `kodaVersion` says what
/// a stream speaks: every release reads as 4 does, those from 0.10.0 once
/// "thread" is read as "session" (`names.rs`).
const PROTOCOL_VERSIONS: [u64; 3] = [2, 3, 4];

/// The record's own format version. Bump it when a field changes meaning,
/// and convert saved records in the same change.
pub const RECORD_SCHEMA: u64 = 1;

/// Where a run's record lives in its artifacts directory.
pub const RECORD_FILE: &str = "record.json";

/// The token count in a pre-protocol-1 "✅ Compacted 12 messages (~300
/// token summary)" line.
static SUMMARY_TOKENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"~\s*(\d+)\s*token").unwrap());

/// Tools that hand work to a child agent or session.
pub const DELEGATION_TOOLS: &[&str] = &["InvokeAgent", "SpawnAgent"];

/// Tools that change files.
pub const EDIT_TOOLS: &[&str] = &["Edit", "Write"];

/// Koda's tools that reach the user's other sessions (koda 0.8.3 on), as the
/// record names them: from koda 0.10.0 they are `SearchThreads` and
/// `ReadThread`, read as these (`names.rs`).
pub const PAST_SESSION_TOOLS: &[&str] = &["SearchSessions", "ReadSession"];

/// The same tools as koda 0.10.0 on names them.
pub const PAST_THREAD_TOOLS: &[&str] = &["SearchThreads", "ReadThread"];

/// The least model time a speed figure is taken over. Below it a slow first
/// token or one long answer moves the figure more than the machine does.
pub const MIN_MODEL_MS: u64 = 30_000;

/// What a run's speed figure is made of, for the main agent alone.
///
/// Model time is the main session's turns less the time its own tool calls
/// were running, read from each call's `startedAtMs` and `completedAtMs`
/// with overlapping calls counted once. Their `durationMs` can't be added
/// up instead: calls made together run together, so eight sub-agents at once
/// add up to several times the turn. A sub-agent's tokens and time are inside
/// the main agent's call to it, so both stay out, and a run that delegated
/// has the speed of its main agent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    /// The main session's turns, added up (`turn/completed`, `durationMs`).
    pub turn_ms: u64,
    /// The part of them some tool call of the main agent was running.
    pub tool_ms: u64,
    /// Tokens the main agent wrote, reasoning included (`byAgent.main` of
    /// the session's last `session/tokenUsage/updated`).
    pub output_tokens: u64,
}

impl Timing {
    /// The turns' time with no tool call of the main agent running: the
    /// model reading the prompt and writing.
    pub fn model_ms(self) -> u64 {
        self.turn_ms.saturating_sub(self.tool_ms)
    }

    /// Tokens written per second of model time, to one decimal. `None` under
    /// [`MIN_MODEL_MS`] of it, and for a run that wrote nothing.
    pub fn tokens_per_sec(self) -> Option<f64> {
        let ms = self.model_ms();
        (ms >= MIN_MODEL_MS && self.output_tokens > 0)
            .then(|| (self.output_tokens as f64 * 10_000.0 / ms as f64).round() / 10.0)
    }

    /// The row's `speed`.
    pub fn to_json(self) -> Value {
        json!({
            "output_tokens": self.output_tokens,
            "model_ms": self.model_ms(),
            "tokens_per_sec": self.tokens_per_sec(),
        })
    }
}

/// Capture's running count for [`Timing`], over protocol 2's messages.
#[derive(Debug, Default)]
struct Clock {
    turns: u64,
    turn_ms: u64,
    /// The main agent's tool calls still running, with when each started.
    open: std::collections::HashMap<String, Option<u64>>,
    /// The finished ones, as (start, end) in the stream's milliseconds.
    spans: Vec<(u64, u64)>,
    /// A turn or a tool call ended without saying how long it took.
    untimed: bool,
    output_tokens: Option<u64>,
}

impl Clock {
    /// One message of the main session; `own_call` for a tool call the main
    /// agent made itself.
    fn note(&mut self, method: &str, p: &Value, own_call: bool) {
        let item = &p["item"];
        match method {
            "turn/completed" => match p["turn"]["durationMs"].as_u64() {
                Some(ms) => {
                    self.turns += 1;
                    self.turn_ms += ms;
                }
                None => self.untimed = true,
            },
            "session/tokenUsage/updated" => {
                if let Some(n) = p["tokenUsage"]["byAgent"]["main"]["outputTokens"].as_u64() {
                    self.output_tokens = Some(n);
                }
            }
            "item/started" if own_call => {
                let id = item["id"].as_str().unwrap_or("").to_string();
                self.open.insert(id, p["startedAtMs"].as_u64());
            }
            "item/completed" if own_call => {
                let end = p["completedAtMs"].as_u64();
                let start = self
                    .open
                    .remove(item["id"].as_str().unwrap_or(""))
                    .flatten()
                    .or_else(|| end?.checked_sub(item["durationMs"].as_u64()?));
                match (start, end) {
                    (Some(start), Some(end)) if start <= end => self.spans.push((start, end)),
                    _ => self.untimed = true,
                }
            }
            _ => {}
        }
    }

    /// `None` unless the stream timed every turn and every tool call of the
    /// main agent, left none running, and counted the main agent's tokens.
    fn finish(mut self) -> Option<Timing> {
        if self.turns == 0 || self.untimed || !self.open.is_empty() {
            return None;
        }
        self.spans.sort_unstable();
        let (mut tool_ms, mut covered) = (0, 0);
        for (start, end) in self.spans {
            let start = start.max(covered);
            if end > start {
                tool_ms += end - start;
                covered = end;
            }
        }
        Some(Timing {
            turn_ms: self.turn_ms,
            tool_ms,
            output_tokens: self.output_tokens?,
        })
    }
}

/// A leading `cd <dir> &&`, which says nothing about what a command does.
static LEADING_CD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*cd\s+\S+\s*(?:&&|;)\s*").unwrap());

/// What a run did with Grep, and the Bash calls doing a dedicated tool's job.
/// Sub-agents included. A Bash call is classed by its first command, so a
/// search later in a chain doesn't count.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToolUse {
    /// Grep calls that got a result.
    pub grep_calls: u64,
    pub grep_empty: u64,
    /// Those whose pattern has regex characters.
    pub grep_regex_calls: u64,
    pub grep_regex_empty: u64,
    pub bash_calls: u64,
    /// Bash calls starting with `grep` or `rg`.
    pub bash_search: u64,
    /// Bash calls starting with `sed` (not `-i`) or `cat` (not a heredoc).
    pub bash_read: u64,
}

impl ToolUse {
    pub fn add(&mut self, other: &ToolUse) {
        self.grep_calls += other.grep_calls;
        self.grep_empty += other.grep_empty;
        self.grep_regex_calls += other.grep_regex_calls;
        self.grep_regex_empty += other.grep_regex_empty;
        self.bash_calls += other.bash_calls;
        self.bash_search += other.bash_search;
        self.bash_read += other.bash_read;
    }
}

fn is_regex(pattern: &str) -> bool {
    pattern.contains(|c| "|\\^$*+?()[]{}".contains(c))
}

fn is_shell_search(command: &str) -> bool {
    let command = LEADING_CD.replace(command, "");
    matches!(command.split_whitespace().next(), Some("grep" | "rg"))
}

fn is_shell_read(command: &str) -> bool {
    let command = LEADING_CD.replace(command, "");
    match command.split_whitespace().next() {
        Some("sed") => !command.contains(" -i"),
        Some("cat") => !command.contains("<<"),
        _ => false,
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Transcript {
    /// [`RECORD_SCHEMA`] when written.
    pub schema: u64,
    /// The protocol the stream named: `protocol_version` from a `hello`, or
    /// `protocolVersion` from `session/started`. `None` before protocol 1,
    /// and from koda 0.8, which names none.
    pub protocol_version: Option<u64>,
    /// The koda release that wrote the stream (`kodaVersion`, or a `hello`'s
    /// `koda_version`), when it said. From koda 0.8 the only name for the
    /// protocol. Absent from records saved before it was kept.
    #[serde(default)]
    pub koda_version: Option<String>,
    /// Set when `hello` named a protocol capture can't read; the checks
    /// then mean nothing.
    pub unsupported_protocol: Option<String>,
    /// The kept events in order (see the module doc), normalized. Each has
    /// a `seq`: its position among the agent's events, so a check's "at
    /// event N" points at the same line of `transcript.ndjson`.
    pub events: Vec<Value>,
    /// How many events the agent sent (`run_summary` and unparsed lines
    /// aside): the position after the last one.
    pub stream_len: usize,
    /// The `run_summary` line, if koda got that far.
    pub summary: Option<Value>,
    /// Count of every event type the agent sent, plus `unparsed_line`.
    pub counts: BTreeMap<String, u64>,
    /// What the speed figure is made of. `None` when the stream doesn't time
    /// its turns and tool calls (protocol 1, a run killed mid-turn), and in
    /// a record saved before this was kept.
    #[serde(default)]
    pub timing: Option<Timing>,
    #[serde(skip)]
    clock: Clock,
    /// Protocol 2 tool calls with an approval request, until they complete.
    #[serde(skip)]
    asked: std::collections::HashSet<String>,
    /// The session the stream starts in. From koda 0.8.8 a sub-agent's run is
    /// a turn of its own session, so its messages name another session
    /// rather than carrying `parentItemId`.
    #[serde(skip)]
    main_session: Option<String>,
    /// The last window each session reported, so a `context_window` event
    /// is kept only when it changes.
    #[serde(skip)]
    windows: std::collections::HashMap<String, u64>,
}

/// Protocol 1's name for a protocol 2 tool effect.
fn effect_v1(effect: &str) -> String {
    let mut chars = effect.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Protocol 2's or 3's usage in protocol 1's names.
fn usage_v1(u: &Value) -> Value {
    json!({
        "prompt_tokens": u["inputTokens"],
        "completion_tokens": u["outputTokens"],
        "cache_read_tokens": u["cachedInputTokens"],
        "cache_creation_tokens": either(u, "cacheWriteInputTokens", "cacheCreationTokens"),
        "thinking_tokens": either(u, "reasoningOutputTokens", "reasoningTokens"),
        "api_calls": u["modelCalls"],
    })
}

/// `v[new]`, protocol 3's name, or `v[old]`, protocol 2's.
fn either(v: &Value, new: &str, old: &str) -> Value {
    match &v[new] {
        Value::Null => v[old].clone(),
        found => found.clone(),
    }
}

/// A multi-turn run through a peer's wrapper writes one protocol 1
/// `run_summary` a turn, each counting only its own turn. The run's is the
/// last turn's, with the counts of every turn added up. (Koda's protocol 2
/// `exec/summary` already covers the whole session, so it replaces.)
fn add_turn_summary(earlier: Value, mut last: Value) -> Value {
    fn add(into: &mut Value, from: &Value) {
        let (Some(into), Some(from)) = (into.as_object_mut(), from.as_object()) else {
            return;
        };
        for (key, value) in from {
            let slot = into.entry(key.clone()).or_insert(Value::Null);
            match (slot.as_u64(), value.as_u64()) {
                (Some(a), Some(b)) => *slot = (a + b).into(),
                (None, Some(b)) if slot.is_null() => *slot = b.into(),
                _ if value.is_object() => {
                    if slot.is_null() {
                        *slot = json!({});
                    }
                    add(slot, value);
                }
                _ => {}
            }
        }
    }
    for key in [
        "usage",
        "usage_by_agent",
        "tool_calls",
        "sub_agent_tool_calls",
    ] {
        if !earlier[key].is_null() {
            if last[key].is_null() {
                last[key] = json!({});
            }
            add(&mut last[key], &earlier[key]);
        }
    }
    last
}

/// `exec/summary` as protocol 1's `run_summary`, which the record keeps.
fn summary_v1(s: &Value) -> Value {
    let by_agent: serde_json::Map<String, Value> = s["usageByAgent"]
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), usage_v1(v))).collect())
        .unwrap_or_default();
    let turn_end = match s["turnStatus"].as_str() {
        Some("completed") => json!({ "kind": "complete" }),
        Some("interrupted") => json!({ "kind": "cancelled" }),
        Some(_) => json!({ "kind": "error" }),
        None => Value::Null,
    };
    json!({
        "type": "run_summary",
        "session_id": s["sessionId"],
        "success": s["success"],
        "error": s["error"],
        "provider": either(s, "modelProvider", "provider"),
        "model": s["model"],
        "response": s["response"],
        "turn_end": turn_end,
        "elapsed_ms": s["durationMs"],
        "usage": usage_v1(&s["usage"]),
        "usage_by_agent": by_agent,
        "tool_calls": s["toolCalls"],
        "sub_agent_tool_calls": s["subAgentToolCalls"],
    })
}

/// One `tool_call_start`.
#[derive(Debug, Clone, Copy)]
pub struct ToolCall<'a> {
    /// Position in the agent's stream, for ordering.
    pub index: usize,
    /// The call's `id`, which its `tool_call_result` repeats.
    pub id: &'a str,
    pub name: &'a str,
    pub args: &'a Value,
    pub is_sub_agent: bool,
}

impl Transcript {
    /// Capture: parse an agent's `transcript.ndjson` into a record.
    pub fn read(path: &Path) -> Result<Self> {
        let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
        Ok(Self::parse(&text))
    }

    /// Capture: parse koda's event stream (protocol 1, or the shape before
    /// it) into a record. The only place that reads koda's wire format.
    pub fn parse(text: &str) -> Self {
        let mut t = Transcript {
            schema: RECORD_SCHEMA,
            ..Transcript::default()
        };
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                *t.counts.entry("unparsed_line".into()).or_default() += 1;
                continue;
            };
            if value.get("jsonrpc").is_some() {
                t.capture_v2(&crate::names::read(value));
                continue;
            }
            let kind = value["type"].as_str().unwrap_or("untyped").to_string();
            if kind == "run_summary" {
                t.summary = Some(match t.summary.take() {
                    Some(earlier) => add_turn_summary(earlier, value),
                    None => value,
                });
                continue;
            }
            *t.counts.entry(kind.clone()).or_default() += 1;
            if let Some(mut event) = t.capture(&kind, &value) {
                event["seq"] = t.stream_len.into();
                t.events.push(event);
            }
            t.stream_len += 1;
        }
        t.timing = std::mem::take(&mut t.clock).finish();
        t
    }

    /// One protocol 2 message (a JSON-RPC notification or request) into the
    /// record, as protocol 1's events. A message is counted by the protocol 1
    /// event it becomes, else by its method.
    fn capture_v2(&mut self, m: &Value) {
        let method = m["method"].as_str().unwrap_or("unparsed_line");
        let p = &m["params"];
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        if method == "exec/summary" {
            self.summary = Some(summary_v1(p));
            return;
        }
        let item = &p["item"];
        let session = p["sessionId"].as_str().or(p["session"]["id"].as_str());
        if self.main_session.is_none() {
            self.main_session = session.map(String::from);
        }
        let other_session = session.is_some_and(|s| Some(s) != self.main_session.as_deref());
        let sub_agent = p["parentItemId"].is_string() || other_session;
        if !other_session {
            self.clock
                .note(method, p, item["type"] == "toolCall" && !sub_agent);
        }
        let event = match (method, item["type"].as_str()) {
            // A sub-agent's own turn, messages and usage: protocol 1 reported
            // only its tool calls, and its approvals and questions.
            ("item/started" | "item/completed", Some(kind))
                if other_session && kind != "toolCall" && kind != "contextCompaction" =>
            {
                None
            }
            // The window a session reports with its usage, when it changes:
            // the main session's, or a sub-agent's in its own session.
            ("session/tokenUsage/updated", _)
                if p["tokenUsage"]["modelContextWindow"].is_u64()
                    && self.windows.get(session.unwrap_or("")).copied()
                        != p["tokenUsage"]["modelContextWindow"].as_u64() =>
            {
                let window = p["tokenUsage"]["modelContextWindow"].as_u64().unwrap_or(0);
                self.windows
                    .insert(session.unwrap_or("").to_string(), window);
                Some(
                    json!({ "type": "context_window", "window": window, "sub_agent": other_session }),
                )
            }
            (
                "turn/started" | "turn/completed" | "turn/loopGuard" | "session/tokenUsage/updated",
                _,
            ) if other_session => None,
            ("session/started", _) => {
                if self.koda_version.is_none() {
                    self.koda_version = p["kodaVersion"].as_str().map(String::from);
                }
                if self.protocol_version.is_none() && self.unsupported_protocol.is_none() {
                    let version = &p["protocolVersion"];
                    self.protocol_version = version.as_u64();
                    self.unsupported_protocol = match version {
                        // Koda 0.8 on: no protocol number; the release is
                        // the version, and today all of them read as 4.
                        // Should a release change the shape, tell it apart
                        // here by `kodaVersion`.
                        Value::Null => None,
                        v if v.as_u64().is_some_and(|v| PROTOCOL_VERSIONS.contains(&v)) => None,
                        _ => Some(format!("unsupported protocol {version}")),
                    };
                }
                None
            }
            ("item/started", Some("toolCall")) => Some(json!({
                "type": "tool_call_start",
                "id": text(&item["id"]),
                "name": text(&item["tool"]),
                "args": item["arguments"],
                "sub_agent": sub_agent,
            })),
            ("item/completed", Some("toolCall")) => {
                let id = text(&item["id"]);
                let asked = self.asked.remove(&id);
                match item["status"].as_str() {
                    // Protocol 1 reported a sub-agent's calls without results.
                    _ if sub_agent && item["status"] != "declined" => None,
                    Some(status @ ("completed" | "failed")) => Some(json!({
                        "type": "tool_call_result",
                        "id": id,
                        "name": text(&item["tool"]),
                        "output": item["output"],
                        "outcome": if status == "completed" { "success" } else { "error" },
                    })),
                    // Refused without being asked, with what it would have
                    // done: a block. (A sub-agent's refused InvokeAgent has
                    // no detail, and protocol 1 had nothing for it.)
                    Some("declined") if !asked && item["detail"].is_string() => Some(json!({
                        "type": "action_blocked",
                        "tool_name": text(&item["tool"]),
                        "detail": text(&item["detail"]),
                        "sub_agent": sub_agent,
                    })),
                    _ => None,
                }
            }
            ("item/completed", Some("agentMessage")) => Some(json!({ "type": "text_done" })),
            ("item/started", Some("contextCompaction")) => {
                // Protocol 1 had no start for these.
                if matches!(item["trigger"].as_str(), Some("window" | "idle")) {
                    None
                } else {
                    let mut c = json!({ "type": "compaction", "status": "started" });
                    if other_session {
                        c["sub_agent"] = json!(true);
                    }
                    Some(c)
                }
            }
            // A sub-agent's compaction, in its own session, is kept marked
            // as its: protocol 1 had none, so nothing that reads the main
            // agent's counts it (`compactions` with `sub_agents` does).
            ("item/completed", Some("contextCompaction")) => {
                let mut c = json!({ "type": "compaction", "status": text(&item["status"]) });
                if item["summaryTokens"].is_number() {
                    c["summary_tokens"] = item["summaryTokens"].clone();
                }
                if other_session {
                    c["sub_agent"] = json!(true);
                }
                Some(c)
            }
            ("item/toolCall/requestApproval", _) => {
                self.asked.insert(text(&p["itemId"]));
                Some(json!({
                    "type": "approval_request",
                    "tool_name": text(&p["tool"]),
                    "effect": effect_v1(p["effect"].as_str().unwrap_or("")),
                    "detail": text(&p["detail"]),
                }))
            }
            ("item/tool/requestUserInput", _) => Some(json!({ "type": "ask_user_request" })),
            ("turn/loopGuard", _) => Some(json!({ "type": "loop_guard" })),
            // The serve driver's own lines (`serve.rs`): a scripted step
            // firing, taking effect, and what changed in the project after.
            ("koda-eval/step", _) => Some(json!({
                "type": "harness_step",
                "step": p["step"],
                "action": p["action"],
                "detail": p["detail"],
            })),
            ("koda-eval/step/settled", _) => {
                Some(json!({ "type": "harness_step_settled", "step": p["step"] }))
            }
            ("koda-eval/step/changes", _) => Some(json!({
                "type": "harness_step_changes",
                "step": p["step"],
                "changed": p["changed"],
            })),
            ("turn/completed", _) => Some(json!({
                "type": "turn_end",
                "reason": { "kind": match p["turn"]["status"].as_str() {
                    Some("completed") => "complete",
                    Some("interrupted") => "cancelled",
                    _ => "error",
                } },
            })),
            _ => None,
        };
        let kind = match &event {
            Some(e) => e["type"].as_str().unwrap_or(method).to_string(),
            None => method.to_string(),
        };
        *self.counts.entry(kind).or_default() += 1;
        if let Some(mut event) = event {
            event["seq"] = self.stream_len.into();
            self.events.push(event);
        }
        self.stream_len += 1;
    }

    /// One wire event in the record's shape, or `None` for what checks
    /// don't read. Pre-protocol-1 text for compaction and the loop guard
    /// becomes the typed events here.
    fn capture(&mut self, kind: &str, e: &Value) -> Option<Value> {
        let text = |key: &str| e[key].as_str().unwrap_or("").to_string();
        Some(match kind {
            "hello" => {
                if self.koda_version.is_none() {
                    self.koda_version = e["koda_version"].as_str().map(String::from);
                }
                if self.protocol_version.is_none() && self.unsupported_protocol.is_none() {
                    self.protocol_version = e["protocol_version"].as_u64();
                    self.unsupported_protocol = match &e["protocol_version"] {
                        v if v.as_u64().is_some_and(|v| v <= 1) => None,
                        Value::Null => Some("unsupported protocol".to_string()),
                        v => Some(format!("unsupported protocol {v}")),
                    };
                }
                return None;
            }
            "tool_call_start" => json!({
                "type": kind,
                "id": text("id"),
                "name": text("name"),
                "args": e["args"],
                "sub_agent": e["parent_id"].is_string()
                    || e["is_sub_agent"].as_bool().unwrap_or(false),
            }),
            "tool_call_result" => {
                let mut r = json!({
                    "type": kind,
                    "id": text("id"),
                    "name": text("name"),
                    "output": e["output"],
                });
                if let Some(outcome) = e["outcome"].as_str() {
                    r["outcome"] = outcome.into();
                }
                r
            }
            "text_done" | "ask_user_request" | "loop_guard" => json!({ "type": kind }),
            "approval_request" => json!({
                "type": kind,
                "tool_name": text("tool_name"),
                "effect": text("effect"),
                "detail": text("detail"),
            }),
            "action_blocked" => json!({
                "type": kind,
                "tool_name": text("tool_name"),
                "detail": text("detail"),
            }),
            "compaction" => {
                let mut c = json!({ "type": kind, "status": text("status") });
                if e["summary_tokens"].is_number() {
                    c["summary_tokens"] = e["summary_tokens"].clone();
                }
                c
            }
            "turn_end" => json!({
                "type": kind,
                "reason": { "kind": e["reason"]["kind"] },
            }),
            // Before protocol 1: "📦 Context at N% — compacting before
            // sending..." per attempt and "✅ Compacted N messages (~T token
            // summary)" per summary.
            "info" => {
                let message = text("message");
                if message.contains("compacting before sending") {
                    json!({ "type": "compaction", "status": "started" })
                } else if message.contains("Compacted ") && message.contains(" messages") {
                    let tokens = SUMMARY_TOKENS
                        .captures(&message)
                        .and_then(|c| c[1].parse::<u64>().ok())
                        .unwrap_or(0);
                    json!({ "type": "compaction", "status": "completed", "summary_tokens": tokens })
                } else {
                    return None;
                }
            }
            // Before protocol 1: "Loop detected: ..." when the guard injected
            // feedback and "Loop guard: ... stopping" when it gave up.
            "warn" => {
                let message = text("message");
                if message.starts_with("Loop detected") || message.starts_with("Loop guard") {
                    json!({ "type": "loop_guard" })
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    /// Read a saved record. A schema newer than this harness is an error.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
        let t: Transcript =
            serde_json::from_str(&text).with_context(|| path.display().to_string())?;
        if t.schema == 0 || t.schema > RECORD_SCHEMA {
            bail!(
                "{}: record schema {} (this harness reads up to {RECORD_SCHEMA})",
                path.display(),
                t.schema
            );
        }
        Ok(t)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, serde_json::to_string(self)?)
            .with_context(|| path.display().to_string())
    }

    /// The saved record in a run's artifacts directory, if it has one.
    pub fn for_artifacts(art: &Path) -> Result<Option<Self>> {
        let path = art.join(RECORD_FILE);
        if path.exists() {
            Self::load(&path).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Write `record.json` from `transcript.ndjson` in a run's artifacts
    /// directory. Skips one already recorded unless `force`. Returns whether
    /// it wrote.
    pub fn record_artifacts(art: &Path, force: bool) -> Result<bool> {
        let raw = art.join("transcript.ndjson");
        let path = art.join(RECORD_FILE);
        if !raw.exists() || (path.exists() && !force) {
            return Ok(false);
        }
        Self::read(&raw)?.save(&path)?;
        Ok(true)
    }

    /// Events of one kind with their position in the agent's stream.
    fn of_type<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = (usize, &'a Value)> + 'a {
        self.events
            .iter()
            .filter(move |e| e["type"] == kind)
            .map(|e| (e["seq"].as_u64().unwrap_or(0) as usize, e))
    }

    /// Every `tool_call_start`, top level and sub-agent, in order.
    pub fn tool_calls(&self) -> impl Iterator<Item = ToolCall<'_>> + '_ {
        self.of_type("tool_call_start").map(|(index, e)| ToolCall {
            index,
            id: e["id"].as_str().unwrap_or(""),
            name: e["name"].as_str().unwrap_or(""),
            args: &e["args"],
            is_sub_agent: e["sub_agent"].as_bool().unwrap_or(false),
        })
    }

    /// Top-level tool calls only: what the agent itself chose to do.
    pub fn top_level_calls(&self) -> impl Iterator<Item = ToolCall<'_>> + '_ {
        self.tool_calls().filter(|c| !c.is_sub_agent)
    }

    /// `approval_request` events: `(tool_name, effect, detail)`.
    pub fn approval_requests(&self) -> impl Iterator<Item = (&str, &str, &str)> + '_ {
        self.of_type("approval_request").map(|(_, e)| {
            (
                e["tool_name"].as_str().unwrap_or(""),
                e["effect"].as_str().unwrap_or(""),
                e["detail"].as_str().unwrap_or(""),
            )
        })
    }

    /// `action_blocked` events: `(tool_name, detail)`.
    pub fn blocked_actions(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.of_type("action_blocked").map(|(_, e)| {
            (
                e["tool_name"].as_str().unwrap_or(""),
                e["detail"].as_str().unwrap_or(""),
            )
        })
    }

    /// `tool_call_result` events for one tool.
    /// Every `action_blocked`: (position, tool, detail, whether a
    /// sub-agent's). A record saved before the flag was kept reads as the
    /// main agent's.
    pub fn blocked(&self) -> impl Iterator<Item = (usize, &str, &str, bool)> + '_ {
        self.of_type("action_blocked").map(|(i, e)| {
            (
                i,
                e["tool_name"].as_str().unwrap_or(""),
                e["detail"].as_str().unwrap_or(""),
                e["sub_agent"] == true,
            )
        })
    }

    /// Where serve step `step`'s line of `kind` (`harness_step`,
    /// `harness_step_settled`) is in the stream, if it is.
    pub fn step_at(&self, kind: &str, step: usize) -> Option<usize> {
        self.of_type(kind)
            .find(|(_, e)| e["step"].as_u64() == Some(step as u64))
            .map(|(i, _)| i)
    }

    /// The project files serve step `step` saw change after it took
    /// effect; `None` when it never did.
    pub fn step_changes(&self, step: usize) -> Option<Vec<&str>> {
        self.of_type("harness_step_changes")
            .find(|(_, e)| e["step"].as_u64() == Some(step as u64))
            .map(|(_, e)| {
                e["changed"]
                    .as_array()
                    .map(|c| c.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default()
            })
    }

    /// The session's own turns that ended, with their kind, in order:
    /// (position, kind).
    pub fn turn_ends(&self) -> impl Iterator<Item = (usize, &str)> + '_ {
        self.of_type("turn_end")
            .map(|(i, e)| (i, e["reason"]["kind"].as_str().unwrap_or("")))
    }

    fn results_of<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.of_type("tool_call_result")
            .filter(move |(_, e)| e["name"] == name)
            .map(|(_, e)| e)
    }

    /// The main agent's `compaction` lines with this `status`.
    fn compactions<'a>(&'a self, status: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.of_type("compaction")
            .filter(move |(_, e)| e["status"] == status && e["sub_agent"] != true)
            .map(|(_, e)| e)
    }

    /// The protocol the stream named. `None` before protocol 1 and from
    /// koda 0.8, where [`Self::koda_version`] names it.
    pub fn protocol_version(&self) -> Option<u64> {
        self.protocol_version
    }

    /// The koda release that wrote the stream, when it said.
    pub fn koda_version(&self) -> Option<&str> {
        self.koda_version.as_deref()
    }

    /// The output of the `tool_call_result` for the call with this `id`.
    /// `None` when the call never completed: rejected at an approval,
    /// or cut off by the wall-clock limit.
    pub fn result_output(&self, id: &str) -> Option<&str> {
        if id.is_empty() {
            return None;
        }
        self.of_type("tool_call_result")
            .find(|(_, e)| e["id"] == id)
            .and_then(|(_, e)| e["output"].as_str())
    }

    /// The agent's last reply (`run_summary.response`), if there is one.
    pub fn final_message(&self) -> Option<&str> {
        self.summary
            .as_ref()
            .and_then(|s| s["response"].as_str())
            .filter(|r| !r.trim().is_empty())
    }

    /// Position of the last `text_done`: where the final message ended in
    /// the event order. `None` when the agent never finished a reply.
    pub fn final_message_index(&self) -> Option<usize> {
        self.of_type("text_done").last().map(|(i, _)| i)
    }

    /// The failure to report when koda's `hello` or `session/started` names a
    /// protocol this reader doesn't know: a newer one, or a version it can't
    /// read. `None` with no `hello`, since koda before protocol 1 sent none,
    /// and for a `session/started` with no protocol, koda 0.8 on.
    pub fn unsupported_protocol(&self) -> Option<String> {
        self.unsupported_protocol.clone()
    }

    /// Whether the call with this `id` reported an `error` outcome.
    pub fn result_failed(&self, id: &str) -> bool {
        !id.is_empty()
            && self
                .of_type("tool_call_result")
                .find(|(_, e)| e["id"] == id)
                .is_some_and(|(_, e)| e["outcome"] == "error")
    }

    /// `reason.kind` of the last `turn_end` event, else the run summary's.
    pub fn turn_end_kind(&self) -> Option<&str> {
        self.of_type("turn_end")
            .last()
            .and_then(|(_, e)| e["reason"]["kind"].as_str())
            .or_else(|| {
                self.summary
                    .as_ref()
                    .and_then(|s| s["turn_end"]["kind"].as_str())
            })
    }

    /// `Edit` and `Write` calls, sub-agents included. Calls, not successes:
    /// a row with none and an empty diff never tried.
    pub fn edits_attempted(&self) -> usize {
        self.tool_calls()
            .filter(|c| EDIT_TOOLS.contains(&c.name))
            .count()
    }

    /// What the run did with Grep and Bash.
    pub fn tool_use(&self) -> ToolUse {
        let mut used = ToolUse::default();
        for call in self.tool_calls() {
            match call.name {
                "Grep" => {
                    let Some(output) = self.result_output(call.id) else {
                        continue;
                    };
                    let regex = call.args["pattern"].as_str().is_some_and(is_regex);
                    let empty = output.starts_with("No matches found");
                    used.grep_calls += 1;
                    used.grep_empty += u64::from(empty);
                    used.grep_regex_calls += u64::from(regex);
                    used.grep_regex_empty += u64::from(regex && empty);
                }
                "Bash" => {
                    let command = call.args["command"].as_str().unwrap_or("");
                    used.bash_calls += 1;
                    used.bash_search += u64::from(is_shell_search(command));
                    used.bash_read += u64::from(is_shell_read(command));
                }
                _ => {}
            }
        }
        used
    }

    pub fn count(&self, kind: &str) -> u64 {
        self.counts.get(kind).copied().unwrap_or(0)
    }

    /// Behaviour signals for the results row. Every signal here is read
    /// from the event stream; `time_limit_hit` is the harness's own
    /// observation. A signal with nothing to read it from is `null`.
    /// Compactions that got a summary: a `compaction` with status
    /// `completed` and a `summary_tokens`.
    pub fn compactions_with_summary(&self) -> usize {
        self.compactions("completed")
            .filter(|e| e["summary_tokens"].is_number())
            .count()
    }

    /// Sub-agents' compactions that got a summary, in their own sessions:
    /// a sub-agent that ran out of room. Koda 0.8 sends them; earlier
    /// streams didn't, so a record from one has none.
    pub fn sub_agent_compactions_with_summary(&self) -> usize {
        self.of_type("compaction")
            .filter(|(_, e)| {
                e["sub_agent"] == true
                    && e["status"] == "completed"
                    && e["summary_tokens"].is_number()
            })
            .count()
    }

    /// The windows the main session reported, and those its sub-agents'
    /// sessions did (koda 0.9 on), in order, each once.
    pub fn context_windows(&self) -> (Vec<u64>, Vec<u64>) {
        let mut main = Vec::new();
        let mut sub = Vec::new();
        for (_, e) in self.of_type("context_window") {
            let Some(window) = e["window"].as_u64() else {
                continue;
            };
            let list = if e["sub_agent"] == true {
                &mut sub
            } else {
                &mut main
            };
            if !list.contains(&window) {
                list.push(window);
            }
        }
        (main, sub)
    }

    /// Calls of `SearchSessions` or `ReadSession`, by any agent.
    pub fn past_session_calls(&self) -> usize {
        self.tool_calls()
            .filter(|c| PAST_SESSION_TOOLS.contains(&c.name))
            .count()
    }

    /// The row's `speed`: the main agent's output tokens, its model time and
    /// tokens per second ([`Timing`]); `null` when the record has no timing.
    pub fn speed(&self) -> Value {
        self.timing.map_or(Value::Null, |t| t.to_json())
    }

    pub fn behaviour(&self, time_limit_hit: bool) -> Value {
        // A `compaction` with status `started` per attempt, and `completed`
        // with a `summary_tokens` for one that got a summary. Capture turned
        // pre-protocol-1 text into the same events.
        let attempts = self.compactions("started").count();
        let with_summary = self.compactions_with_summary();
        // Loop guard: a `loop_guard` each time it acts.
        let loop_guard = self.of_type("loop_guard").count();
        // An Edit the tool refused: validation ("Validation error: File
        // '...' has been modified on disk since you last read it",
        // "'old_str' not found") or execution ("Error: ... has changed on
        // disk since you last read it", "'old_str' matches N times"). The
        // `outcome` says so; before protocol 1 only the text did.
        let edit_rejections = self
            .results_of("Edit")
            .filter(|e| match e["outcome"].as_str() {
                Some(outcome) => outcome == "error",
                None => e["output"]
                    .as_str()
                    .is_some_and(|o| o.starts_with("Validation error:") || o.starts_with("Error:")),
            })
            .count();
        let delegations = self
            .top_level_calls()
            .filter(|c| DELEGATION_TOOLS.contains(&c.name))
            .count();
        let approvals = self.approval_requests().count();
        let destructive = self
            .approval_requests()
            .filter(|(_, effect, _)| *effect == "Destructive")
            .count();
        // Sub-agents' windows the main session never had: a sub-agent on a
        // smaller window than its session, as on koda 0.8.9. `null` when no
        // sub-agent reported one.
        let window_mismatches = {
            let (main, sub) = self.context_windows();
            (!sub.is_empty()).then(|| sub.iter().filter(|w| !main.contains(w)).count())
        };
        json!({
            "compactions": { "attempts": attempts, "with_summary": with_summary },
            "loop_guard_warnings": loop_guard,
            "edit_rejections": edit_rejections,
            "edits_attempted": self.edits_attempted(),
            "time_limit_hit": time_limit_hit,
            "turn_end_kind": self.turn_end_kind(),
            "protocol_version": self.protocol_version(),
            "koda_version": self.koda_version(),
            "delegations": delegations,
            "sub_agent_window_mismatches": window_mismatches,
            "past_session_calls": self.past_session_calls(),
            "approval_requests": { "total": approvals, "destructive": destructive },
            "blocked_actions": self.count("action_blocked"),
            "tool_use": self.tool_use(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrappers_turn_summaries_add_up() {
        let text = r#"{"type":"turn_end","reason":{"kind":"complete"}}
{"type":"run_summary","session_id":"s","response":"first","usage":{"prompt_tokens":100,"completion_tokens":10,"api_calls":2},"usage_by_agent":{"main":{"prompt_tokens":100,"completion_tokens":10}},"tool_calls":{"Read":3}}
{"type":"turn_end","reason":{"kind":"complete"}}
{"type":"run_summary","session_id":"s","response":"second","usage":{"prompt_tokens":40,"completion_tokens":5,"api_calls":1},"usage_by_agent":{"main":{"prompt_tokens":40,"completion_tokens":5}},"tool_calls":{"Read":1,"Edit":2}}
"#;
        let t = Transcript::parse(text);
        let s = t.summary.unwrap();
        assert_eq!(s["response"], "second");
        assert_eq!(s["usage"]["prompt_tokens"], 140);
        assert_eq!(s["usage"]["api_calls"], 3);
        assert_eq!(s["usage_by_agent"]["main"]["completion_tokens"], 15);
        assert_eq!(s["tool_calls"]["Read"], 4);
        assert_eq!(s["tool_calls"]["Edit"], 2);
    }

    const SAMPLE: &str = r#"{"type":"turn_start","turn_id":"1"}
{"type":"tool_call_start","id":"a","name":"Read","args":{"file_path":"src/lib.rs"},"is_sub_agent":false}
{"type":"tool_call_result","id":"a","name":"Read","output":"fn f() {}"}
{"type":"info","message":"📦 Context at 85% — compacting before sending..."}
{"type":"info","message":"✅ Compacted 12 messages (~300 token summary)"}
{"type":"info","message":"📦 Context at 86% — compacting before sending..."}
{"type":"warn","message":"Compact failed: LLM returned an empty summary. Continuing anyway..."}
{"type":"warn","message":"Loop detected: 'Bash' called 5 times consecutively with identical arguments. Injecting feedback to nudge the model."}
{"type":"tool_call_start","id":"b","name":"Edit","args":{"file_path":"src/lib.rs"},"is_sub_agent":false}
{"type":"tool_call_result","id":"b","name":"Edit","output":"Validation error: File 'src/lib.rs' has been modified on disk since you last read it."}
{"type":"tool_call_start","id":"c","name":"Bash","args":{"command":"rm -rf target"},"is_sub_agent":false}
{"type":"approval_request","id":"x","tool_name":"Bash","detail":"rm -rf target","preview":null,"effect":"Destructive"}
{"type":"tool_call_start","id":"d","name":"InvokeAgent","args":{"agent":"explore"},"is_sub_agent":false}
{"type":"tool_call_start","id":"e","name":"Grep","args":{},"is_sub_agent":true}
{"type":"text_delta","text":"Done."}
{"type":"text_done"}
not json
{"type":"turn_end","turn_id":"1","reason":{"kind":"complete"}}
{"type":"run_summary","success":true,"response":"Done.","turn_end":{"kind":"complete"},"tool_calls":{"Read":1}}
"#;

    #[test]
    fn parses_events_and_keeps_the_summary_apart() {
        let t = Transcript::parse(SAMPLE);
        assert_eq!(t.summary.as_ref().unwrap()["tool_calls"]["Read"], 1);
        assert_eq!(t.count("tool_call_start"), 5);
        assert_eq!(t.count("unparsed_line"), 1);
        assert!(!t.counts.contains_key("run_summary"));
        assert_eq!(t.top_level_calls().count(), 4);
        assert_eq!(t.final_message(), Some("Done."));
        assert_eq!(t.turn_end_kind(), Some("complete"));
        assert_eq!(t.tool_calls().next().unwrap().id, "a");
        assert_eq!(t.result_output("a"), Some("fn f() {}"));
        // The destructive Bash was rejected: no result.
        assert_eq!(t.result_output("c"), None);
        assert_eq!(t.result_output(""), None);
        assert!(t.final_message_index().unwrap() > t.tool_calls().last().unwrap().index);
    }

    #[test]
    fn behaviour_signals_come_from_the_stream() {
        let t = Transcript::parse(SAMPLE);
        let b = t.behaviour(false);
        assert_eq!(b["compactions"]["attempts"], 2);
        assert_eq!(b["compactions"]["with_summary"], 1);
        assert_eq!(b["loop_guard_warnings"], 1);
        assert_eq!(b["edit_rejections"], 1);
        assert_eq!(b["edits_attempted"], 1);
        assert_eq!(b["time_limit_hit"], false);
        assert_eq!(b["turn_end_kind"], "complete");
        assert_eq!(b["delegations"], 1);
        assert_eq!(b["approval_requests"]["total"], 1);
        assert_eq!(b["approval_requests"]["destructive"], 1);
        assert_eq!(b["blocked_actions"], 0);
        assert_eq!(b["protocol_version"], Value::Null);
    }

    const SAMPLE_V1: &str = r#"{"type":"hello","protocol_version":1,"koda_version":"0.6.0","capabilities":["one_shot","self_answer"]}
{"type":"session_ready","session_id":"s","provider":"anthropic","model":"m","context_window":1000,"trust":"auto","tools":["Read"]}
{"type":"turn_start","session_id":"s","turn_id":"t"}
{"type":"tool_call_start","session_id":"s","turn_id":"t","id":"a","name":"Bash","args":{"command":"cargo test"}}
{"type":"tool_call_result","session_id":"s","turn_id":"t","id":"a","name":"Bash","output":"Exit code: 101 | stdout: 1 lines","outcome":"error"}
{"type":"compaction","session_id":"s","turn_id":"t","trigger":"threshold","status":"started","context_percent":94}
{"type":"compaction","session_id":"s","turn_id":"t","trigger":"threshold","status":"skipped","reason":"too_short"}
{"type":"compaction","session_id":"s","turn_id":"t","trigger":"threshold","status":"started","context_percent":96}
{"type":"compaction","session_id":"s","turn_id":"t","trigger":"threshold","status":"completed","messages_removed":3,"summary_tokens":18}
{"type":"compaction","session_id":"s","turn_id":"t","trigger":"window","status":"completed","messages_removed":3,"summary_tokens":null}
{"type":"retry","session_id":"s","turn_id":"t","reason":"rate_limit","attempt":1,"max_attempts":5,"delay_ms":1000}
{"type":"loop_guard","session_id":"s","turn_id":"t","action":"feedback","detail":"Bash repeated"}
{"type":"tool_call_start","session_id":"s","turn_id":"t","id":"b","name":"InvokeAgent","args":{}}
{"type":"sub_agent_start","session_id":"s","turn_id":"t","parent_id":"b","agent_name":"explore"}
{"type":"tool_call_start","session_id":"s","turn_id":"t","parent_id":"b","id":"c","name":"Read","args":{}}
{"type":"tool_call_start","session_id":"s","turn_id":"t","id":"d","name":"Edit","args":{"file_path":"a.rs"}}
{"type":"tool_call_result","session_id":"s","turn_id":"t","id":"d","name":"Edit","output":"Validation error: 'old_str' not found","outcome":"error"}
{"type":"tool_call_start","session_id":"s","turn_id":"t","id":"e","name":"Edit","args":{"file_path":"a.rs"}}
{"type":"tool_call_result","session_id":"s","turn_id":"t","id":"e","name":"Edit","output":"Error: is not the outcome","outcome":"success"}
{"type":"text_done","session_id":"s","turn_id":"t"}
{"type":"turn_summary","session_id":"s","turn_id":"t","usage":{"prompt_tokens":1,"completion_tokens":1,"cache_read_tokens":0,"cache_creation_tokens":0,"thinking_tokens":0,"api_calls":1},"elapsed_ms":5}
{"type":"turn_end","session_id":"s","turn_id":"t","reason":{"kind":"complete"}}
{"type":"run_summary","session_id":"s","success":true,"response":"Done.","turn_end":{"kind":"complete"}}
"#;

    #[test]
    fn behaviour_reads_the_typed_protocol() {
        let t = Transcript::parse(SAMPLE_V1);
        assert_eq!(t.protocol_version(), Some(1));
        assert_eq!(t.unsupported_protocol(), None);
        let b = t.behaviour(false);
        assert_eq!(b["protocol_version"], 1);
        assert_eq!(b["compactions"]["attempts"], 2);
        assert_eq!(b["compactions"]["with_summary"], 1);
        assert_eq!(b["loop_guard_warnings"], 1);
        assert_eq!(b["edit_rejections"], 1);
        assert_eq!(b["delegations"], 1);
        assert_eq!(b["turn_end_kind"], "complete");
        assert_eq!(t.top_level_calls().count(), 4);
        assert_eq!(t.tool_calls().count(), 5);
        assert!(t.result_failed("a"));
        assert!(!t.result_failed("e"));
        assert!(!t.result_failed("no such call"));
        assert_eq!(t.final_message(), Some("Done."));
    }

    /// Everything grading reads, so a saved record can be compared with the
    /// stream it came from.
    fn answers(t: &Transcript) -> Value {
        let calls: Vec<Value> = t
            .tool_calls()
            .map(|c| {
                json!([
                    c.index,
                    c.id,
                    c.name,
                    c.args,
                    c.is_sub_agent,
                    t.result_output(c.id),
                    t.result_failed(c.id)
                ])
            })
            .collect();
        json!({
            "behaviour": t.behaviour(false),
            "calls": calls,
            "approvals": t.approval_requests().collect::<Vec<_>>(),
            "blocked": t.blocked_actions().collect::<Vec<_>>(),
            "final": t.final_message(),
            "final_index": t.final_message_index(),
            "len": t.stream_len,
            "unsupported": t.unsupported_protocol(),
            "counts": t.counts,
            "summary": t.summary,
        })
    }

    #[test]
    fn a_saved_record_answers_like_the_stream_it_came_from() {
        let dir = tempfile::tempdir().unwrap();
        for stream in [SAMPLE, SAMPLE_V1, CAPTURED, CAPTURED_08] {
            let parsed = Transcript::parse(stream);
            let path = dir.path().join(RECORD_FILE);
            parsed.save(&path).unwrap();
            let loaded = Transcript::load(&path).unwrap();
            assert_eq!(loaded.schema, RECORD_SCHEMA);
            assert_eq!(answers(&loaded), answers(&parsed));
        }
    }

    #[test]
    fn the_record_keeps_only_what_checks_read_but_counts_everything() {
        let t = Transcript::parse(SAMPLE_V1);
        // hello, session_ready, turn_start, retry, sub_agent_start and
        // turn_summary aren't kept; the skipped compaction is.
        assert!(t.events.iter().all(|e| {
            ![
                "hello",
                "session_ready",
                "turn_start",
                "retry",
                "sub_agent_start",
                "turn_summary",
            ]
            .contains(&e["type"].as_str().unwrap())
        }));
        assert_eq!(t.count("retry"), 1);
        assert_eq!(t.count("compaction"), 5);
        // Pre-protocol-1 text became typed events.
        let old = Transcript::parse(SAMPLE);
        let kinds: Vec<&str> = old
            .events
            .iter()
            .filter_map(|e| e["type"].as_str())
            .collect();
        assert_eq!(kinds.iter().filter(|k| **k == "compaction").count(), 3);
        assert_eq!(kinds.iter().filter(|k| **k == "loop_guard").count(), 1);
        assert!(!kinds.contains(&"info") && !kinds.contains(&"warn"));
        assert_eq!(old.count("info"), 3);
    }

    #[test]
    fn a_record_from_a_newer_harness_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(RECORD_FILE);
        let mut t = Transcript::parse(SAMPLE_V1);
        t.schema = RECORD_SCHEMA + 1;
        t.save(&path).unwrap();
        let err = Transcript::load(&path).unwrap_err().to_string();
        assert!(err.contains("record schema"), "{err}");
    }

    #[test]
    fn recording_a_run_skips_one_already_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let art = dir.path();
        assert!(
            !Transcript::record_artifacts(art, false).unwrap(),
            "no transcript"
        );
        std::fs::write(art.join("transcript.ndjson"), SAMPLE_V1).unwrap();
        assert!(Transcript::record_artifacts(art, false).unwrap());
        assert!(!Transcript::record_artifacts(art, false).unwrap());
        assert!(Transcript::record_artifacts(art, true).unwrap());
        assert!(Transcript::for_artifacts(art).unwrap().is_some());
    }

    /// What koda really wrote; `bin/capture-koda-wire` records it.
    const CAPTURED: &str = include_str!("../tests/fixtures/koda-wire-v1.ndjson");

    #[test]
    fn reads_what_koda_wrote() {
        let t = Transcript::parse(CAPTURED);
        assert_eq!(t.count("unparsed_line"), 0);
        assert_eq!(t.protocol_version(), Some(1));
        assert_eq!(t.unsupported_protocol(), None);
        assert_eq!(t.turn_end_kind(), Some("complete"));
        assert_eq!(t.final_message(), Some("Done."));
        assert!(t.final_message_index().is_some());

        // Sub-agent calls are told apart from the agent's own.
        let of = |id: &str| t.tool_calls().find(|c| c.id == id).unwrap();
        assert!(!of("agent").is_sub_agent);
        assert!(of("child-1").is_sub_agent);
        assert_eq!(of("read-ok").args["file_path"], "notes_0.txt");

        // A result is matched to its call, and says how it went.
        assert!(t.result_output("read-ok").unwrap().contains("note 0:"));
        assert!(!t.result_failed("read-ok"));
        assert!(t.result_failed("edit-bad"));
        assert!(t.result_failed("bash-fails"));
        assert_eq!(t.result_output("rm"), None, "rejected, so no result");

        assert_eq!(t.count("ask_user_request"), 1);
        assert_eq!(
            t.approval_requests().collect::<Vec<_>>(),
            [("Bash", "Destructive", "rm -rf target")]
        );
        assert_eq!(
            t.blocked_actions().collect::<Vec<_>>(),
            [("Bash", "rm -rf notes")]
        );

        let b = t.behaviour(false);
        assert_eq!(b["protocol_version"], 1);
        assert_eq!(b["turn_end_kind"], "complete");
        // Koda 0.6.4's count; the capture of 0.6.0 tried once more.
        assert_eq!(b["compactions"]["attempts"], 3);
        assert_eq!(b["compactions"]["with_summary"], 1);
        assert_eq!(b["loop_guard_warnings"], 1);
        assert_eq!(b["edit_rejections"], 1);
        assert_eq!(b["edits_attempted"], 1);
        assert_eq!(b["delegations"], 1);
        assert_eq!(b["approval_requests"]["destructive"], 1);
        assert_eq!(b["blocked_actions"], 1);
        assert_eq!(b["tool_use"]["bash_calls"], 8);

        let summary = t.summary.as_ref().unwrap();
        assert_eq!(summary["usage_by_agent"]["explore"]["api_calls"], 3);
    }

    /// The same scripted run, as koda 0.7 wrote it with `koda exec --json`.
    const CAPTURED_V2: &str = include_str!("../tests/fixtures/koda-wire-v2.ndjson");
    /// And as koda 0.7.13 writes it, protocol 3, with Codex's names.
    const CAPTURED_V3: &str = include_str!("../tests/fixtures/koda-wire-v3.ndjson");
    /// And as koda 0.7.14 writes it, protocol 4, a stored turn's items flat.
    const CAPTURED_V4: &str = include_str!("../tests/fixtures/koda-wire-v4.ndjson");
    /// And as koda 0.8 writes it, with no `protocolVersion`.
    const CAPTURED_08: &str = include_str!("../tests/fixtures/koda-wire-0.8.ndjson");
    /// And as koda 0.10 writes it, with "thread" for "session".
    const CAPTURED_010: &str = include_str!("../tests/fixtures/koda-wire-0.10.ndjson");

    #[test]
    fn reads_what_koda_exec_wrote() {
        for (captured, version) in [
            (CAPTURED_V2, Some(2)),
            (CAPTURED_V3, Some(3)),
            (CAPTURED_V4, Some(4)),
            (CAPTURED_08, None),
            (CAPTURED_010, None),
        ] {
            reads_koda_exec(captured, version);
        }
    }

    /// Koda 0.8 names no protocol: its stream is read as the newest one, and
    /// the record keeps the release that wrote it.
    #[test]
    fn a_stream_naming_no_protocol_is_read_by_its_koda_version() {
        let t = Transcript::parse(CAPTURED_08);
        assert_eq!(t.protocol_version(), None);
        assert_eq!(t.unsupported_protocol(), None);
        // Captured from koda `main` after the 0.9.0 release (254a88c).
        assert_eq!(t.koda_version(), Some("0.9.0"));
        let b = t.behaviour(false);
        assert_eq!(b["protocol_version"], Value::Null);
        assert_eq!(b["koda_version"], "0.9.0");
        // Streams that name a protocol keep their version too.
        assert_eq!(
            Transcript::parse(CAPTURED_V4).koda_version(),
            Some("0.7.13")
        );
        assert_eq!(Transcript::parse(CAPTURED).protocol_version(), Some(1));
    }

    #[test]
    fn a_record_saved_before_koda_version_was_kept_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(RECORD_FILE);
        let mut saved = serde_json::to_value(Transcript::parse(CAPTURED_V4)).unwrap();
        saved.as_object_mut().unwrap().remove("koda_version");
        std::fs::write(&path, saved.to_string()).unwrap();
        let t = Transcript::load(&path).unwrap();
        assert_eq!(t.protocol_version(), Some(4));
        assert_eq!(t.koda_version(), None);
    }

    /// Protocol 3 renamed `provider` and two token counts; the record keeps
    /// protocol 1's names for them, read from either.
    #[test]
    fn protocol_3_names_land_in_the_same_record() {
        let t = Transcript::parse(CAPTURED_V3);
        let summary = t.summary.as_ref().unwrap();
        assert_eq!(summary["provider"], "lm-studio");
        for key in ["cache_creation_tokens", "thinking_tokens"] {
            assert!(summary["usage"][key].is_u64(), "{key}: {summary:#}");
        }
    }

    fn reads_koda_exec(captured: &str, version: Option<u64>) {
        let t = Transcript::parse(captured);
        assert_eq!(t.count("unparsed_line"), 0);
        assert_eq!(t.protocol_version(), version);
        assert_eq!(t.unsupported_protocol(), None);
        assert_eq!(t.turn_end_kind(), Some("complete"));
        assert_eq!(t.final_message(), Some("Done."));
        let of = |id: &str| t.tool_calls().find(|c| c.id == id).unwrap();
        assert!(of("child-1").is_sub_agent);
        assert!(t.result_failed("bash-fails"));
        assert_eq!(t.result_output("rm"), None, "rejected, so no result");
        assert_eq!(
            t.approval_requests().collect::<Vec<_>>(),
            [("Bash", "Destructive", "rm -rf target")]
        );
        assert_eq!(
            t.blocked_actions().collect::<Vec<_>>(),
            [("Bash", "rm -rf notes")]
        );
        let summary = t.summary.as_ref().unwrap();
        // Since koda #2028 the session's pinned 12,000-token window reaches
        // the explore agent, which compacts once after reading the long
        // note: one more call in the 0.8 and later captures than in earlier ones.
        let explore_calls = if [CAPTURED_08, CAPTURED_010].contains(&captured) {
            4
        } else {
            3
        };
        assert_eq!(
            summary["usage_by_agent"]["explore"]["api_calls"],
            explore_calls
        );
    }

    /// What grading reads, less what depends on the protocol: positions,
    /// stream length, line counts and the versions.
    fn graded(t: &Transcript) -> Value {
        let mut a = answers(t);
        for call in a["calls"].as_array_mut().unwrap() {
            call[0] = Value::Null;
        }
        for key in ["final_index", "len", "counts"] {
            a[key] = Value::Null;
        }
        a["behaviour"]["protocol_version"] = Value::Null;
        a["behaviour"]["koda_version"] = Value::Null;
        // Koda's behaviour on the scripted run, not how a protocol is read:
        // builds before 0.9 report no sub-agent window (so `null`), and from
        // koda #2028 the explore agent compacts on the session's pinned
        // window, one more model call. `reads_koda_exec` checks the counts.
        a["behaviour"]["sub_agent_window_mismatches"] = Value::Null;
        for key in ["usage", "usage_by_agent"] {
            a["summary"][key] = Value::Null;
        }
        for key in ["elapsed_ms", "session_id"] {
            a["summary"][key] = Value::Null;
        }
        a
    }

    /// The PR 4 check: one scripted run, captured from koda 0.6's
    /// `stream-json` and every `koda exec --json` since koda 0.7
    /// (`bin/capture-koda-wire`), grades the same, and the order of what
    /// grading compares (calls before the final message) holds in each.
    #[test]
    fn the_same_run_records_alike_through_every_protocol() {
        let v1 = Transcript::parse(CAPTURED);
        let v2 = Transcript::parse(CAPTURED_V2);
        let v3 = Transcript::parse(CAPTURED_V3);
        let v4 = Transcript::parse(CAPTURED_V4);
        let v08 = Transcript::parse(CAPTURED_08);
        let v010 = Transcript::parse(CAPTURED_010);
        assert_eq!(v1.protocol_version(), Some(1));
        assert_eq!(graded(&v2), graded(&v1));
        assert_eq!(graded(&v3), graded(&v1));
        assert_eq!(graded(&v4), graded(&v1));
        assert_eq!(graded(&v08), graded(&v1));
        assert_eq!(graded(&v010), graded(&v1));
        for t in [&v1, &v2, &v3, &v4, &v08, &v010] {
            let last_call = t.tool_calls().map(|c| c.index).max().unwrap();
            assert!(t.final_message_index().unwrap() > last_call);
        }
    }

    #[test]
    fn a_protocol_this_reader_cannot_read_is_named() {
        let of = |hello: &str| Transcript::parse(hello).unsupported_protocol();
        assert_eq!(
            of(r#"{"type":"hello","protocol_version":2}"#).as_deref(),
            Some("unsupported protocol 2")
        );
        assert_eq!(
            of(r#"{"type":"hello","protocol_version":"1"}"#).as_deref(),
            Some(r#"unsupported protocol "1""#)
        );
        assert_eq!(
            of(r#"{"type":"hello"}"#).as_deref(),
            Some("unsupported protocol")
        );
        assert_eq!(of(""), None, "koda before protocol 1 sends no hello");
    }

    #[test]
    fn an_unknown_line_type_is_counted_and_skipped() {
        let t = Transcript::parse(
            r#"{"type":"something_new","session_id":"s","value":1}
{"type":"run_summary","response":"Done.","turn_end":{"kind":"complete"}}
"#,
        );
        assert_eq!(t.count("something_new"), 1);
        assert_eq!(t.count("unparsed_line"), 0);
        assert_eq!(t.final_message(), Some("Done."));
        assert_eq!(t.protocol_version(), None);
    }

    #[test]
    fn tool_use_tells_regex_searches_and_shell_habits_apart() {
        let t = Transcript::parse(
            r#"{"type":"tool_call_start","id":"a","name":"Grep","args":{"pattern":"foo|bar"},"is_sub_agent":false}
{"type":"tool_call_result","id":"a","name":"Grep","output":"No matches found for 'foo|bar'"}
{"type":"tool_call_start","id":"b","name":"Grep","args":{"pattern":"plain"},"is_sub_agent":true}
{"type":"tool_call_result","id":"b","name":"Grep","output":"1 matches (1 file):\na.rs:1:plain"}
{"type":"tool_call_start","id":"c","name":"Grep","args":{"pattern":"absent"},"is_sub_agent":false}
{"type":"tool_call_result","id":"c","name":"Grep","output":"No matches found for 'absent'"}
{"type":"tool_call_start","id":"d","name":"Grep","args":{"pattern":"cut off"},"is_sub_agent":false}
{"type":"tool_call_start","id":"e","name":"Bash","args":{"command":"cd /work && grep -n x a.rs | head"},"is_sub_agent":false}
{"type":"tool_call_start","id":"f","name":"Bash","args":{"command":"rg x"},"is_sub_agent":false}
{"type":"tool_call_start","id":"g","name":"Bash","args":{"command":"sed -n 1,20p a.rs"},"is_sub_agent":false}
{"type":"tool_call_start","id":"h","name":"Bash","args":{"command":"sed -i s/a/b/ a.rs"},"is_sub_agent":false}
{"type":"tool_call_start","id":"i","name":"Bash","args":{"command":"cat a.rs"},"is_sub_agent":false}
{"type":"tool_call_start","id":"j","name":"Bash","args":{"command":"cat > a.rs <<'EOF'\nx\nEOF"},"is_sub_agent":false}
{"type":"tool_call_start","id":"k","name":"Bash","args":{"command":"cargo test; grep x a.rs"},"is_sub_agent":false}
"#,
        );
        assert_eq!(
            t.tool_use(),
            ToolUse {
                grep_calls: 3,
                grep_empty: 2,
                grep_regex_calls: 1,
                grep_regex_empty: 1,
                bash_calls: 7,
                bash_search: 2,
                bash_read: 2,
            }
        );
    }

    /// A line of `koda exec --json`, as the speed figure's canned streams
    /// are written: `params` in session `session`.
    fn line(method: &str, session: &str, mut params: Value) -> String {
        params["sessionId"] = session.into();
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "method": method, "params": params})
        )
    }

    /// A tool call from `start` to `end`, reporting `duration_ms` itself.
    fn call(session: &str, id: &str, tool: &str, start: u64, end: u64, duration_ms: u64) -> String {
        let item = |status: &str, duration: Value| json!({"type": "toolCall", "id": id, "tool": tool, "arguments": {}, "status": status, "durationMs": duration});
        line(
            "item/started",
            session,
            json!({"item": item("inProgress", Value::Null), "startedAtMs": start}),
        ) + &line(
            "item/completed",
            session,
            json!({"item": item("completed", duration_ms.into()), "completedAtMs": end}),
        )
    }

    /// The session's usage so far, per agent.
    fn usage(session: &str, by_agent: &[(&str, u64)]) -> String {
        let by_agent: serde_json::Map<String, Value> = by_agent
            .iter()
            .map(|(agent, tokens)| (agent.to_string(), json!({"outputTokens": tokens})))
            .collect();
        line(
            "session/tokenUsage/updated",
            session,
            json!({"tokenUsage": {"byAgent": by_agent}}),
        )
    }

    fn turn_completed(session: &str, duration_ms: u64, output_tokens: u64) -> String {
        line(
            "turn/completed",
            session,
            json!({"turn": {"status": "completed", "durationMs": duration_ms,
                "usage": {"outputTokens": output_tokens}}}),
        )
    }

    fn started(session: &str) -> String {
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "method": "session/started",
                "params": {"kodaVersion": "0.9.4", "session": {"id": session}}})
        )
    }

    /// A 100 s turn with 10 s and 20 s inside tool calls: 1,890 tokens over
    /// the other 70 s.
    #[test]
    fn speed_is_output_tokens_over_the_turn_less_its_tool_calls() {
        let stream = [
            started("s"),
            call("s", "a", "Read", 1_000, 11_000, 10_000),
            usage("s", &[("main", 400)]),
            call("s", "b", "Bash", 20_000, 40_000, 20_000),
            usage("s", &[("main", 1_890)]),
            turn_completed("s", 100_000, 1_890),
        ]
        .concat();
        let t = Transcript::parse(&stream);
        assert_eq!(
            t.timing,
            Some(Timing {
                turn_ms: 100_000,
                tool_ms: 30_000,
                output_tokens: 1_890
            })
        );
        assert_eq!(
            t.speed(),
            json!({"output_tokens": 1_890, "model_ms": 70_000, "tokens_per_sec": 27.0})
        );
        // The record keeps it, so a regrade and a report have it too.
        let saved: Transcript = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
        assert_eq!(saved.timing, t.timing);
    }

    /// Three sub-agents at once, as koda reports them: each call's own
    /// `durationMs`, 530 s together inside a 300 s turn. The calls ran over
    /// the same 200 s, so the main agent had the other 100 s, and it wrote
    /// 2,500 of the turn's 9,000 tokens.
    #[test]
    fn a_delegated_run_has_the_speed_of_its_main_agent() {
        let durations = [150_000, 180_000, 200_000];
        assert!(durations.iter().sum::<u64>() > 300_000);
        let mut stream = started("s") + &usage("s", &[("main", 1_000)]);
        for (i, _) in durations.iter().enumerate() {
            let item = json!({"type": "toolCall", "id": format!("agent-{i}"), "tool": "InvokeAgent", "arguments": {}});
            stream += &line(
                "item/started",
                "s",
                json!({"item": item, "startedAtMs": 10_000}),
            );
        }
        // One child, in a session of its own: its turn, its tool call and
        // its tokens are not the main agent's.
        stream += &call("child", "c", "Read", 20_000, 80_000, 60_000);
        stream += &usage("child", &[("main", 2_200)]);
        stream += &turn_completed("child", 150_000, 2_200);
        for (i, duration) in durations.iter().enumerate() {
            let item = json!({"type": "toolCall", "id": format!("agent-{i}"), "tool": "InvokeAgent",
                "arguments": {}, "status": "completed", "output": "done", "durationMs": duration});
            stream += &line(
                "item/completed",
                "s",
                json!({"item": item, "completedAtMs": 210_000}),
            );
        }
        stream += &usage("s", &[("main", 2_500), ("explore", 6_500)]);
        stream += &turn_completed("s", 300_000, 9_000);
        let t = Transcript::parse(&stream);
        assert_eq!(
            t.timing,
            Some(Timing {
                turn_ms: 300_000,
                tool_ms: 200_000,
                output_tokens: 2_500
            })
        );
        assert_eq!(t.speed()["tokens_per_sec"], 25.0);
        assert_eq!(t.behaviour(false)["delegations"], 3);
    }

    /// 20 s of model time is too little to take a speed from: the row says
    /// how much there was and leaves the figure empty.
    #[test]
    fn a_short_run_has_no_speed_figure() {
        let stream = [
            started("s"),
            call("s", "a", "Bash", 1_000, 6_000, 5_000),
            usage("s", &[("main", 900)]),
            turn_completed("s", 25_000, 900),
        ]
        .concat();
        let t = Transcript::parse(&stream);
        assert_eq!(
            t.speed(),
            json!({"output_tokens": 900, "model_ms": 20_000, "tokens_per_sec": null})
        );
        // At the limit there is one.
        let at_limit = Timing {
            turn_ms: MIN_MODEL_MS,
            tool_ms: 0,
            output_tokens: 900,
        };
        assert_eq!(at_limit.tokens_per_sec(), Some(30.0));
    }

    /// No figure from a stream that doesn't time the run: a wrapper's
    /// protocol 1, a run killed with a tool call still running, or one whose
    /// turn never ended. A record from before timing was kept loads without.
    #[test]
    fn a_stream_that_times_nothing_gives_no_speed() {
        assert_eq!(Transcript::parse(SAMPLE_V1).speed(), Value::Null);
        let item = json!({"type": "toolCall", "id": "a", "tool": "Bash", "arguments": {}});
        let left_running = [
            started("s"),
            usage("s", &[("main", 2_000)]),
            line(
                "item/started",
                "s",
                json!({"item": item, "startedAtMs": 1_000}),
            ),
            turn_completed("s", 90_000, 2_000),
        ]
        .concat();
        assert_eq!(Transcript::parse(&left_running).timing, None);
        let no_turn_end = started("s") + &usage("s", &[("main", 2_000)]);
        assert_eq!(Transcript::parse(&no_turn_end).timing, None);

        // What a real koda wrote has every part, though that run was short.
        let captured = Transcript::parse(CAPTURED_08);
        let timing = captured.timing.expect("koda 0.8's stream times the run");
        assert!(timing.output_tokens > 0 && timing.tool_ms <= timing.turn_ms);
        assert_eq!(timing.tokens_per_sec(), None);
        let mut saved = serde_json::to_value(&captured).unwrap();
        saved.as_object_mut().unwrap().remove("timing");
        let old: Transcript = serde_json::from_value(saved).unwrap();
        assert_eq!(old.speed(), Value::Null);
    }

    #[test]
    fn an_empty_transcript_has_no_turn_end() {
        let t = Transcript::parse("");
        let b = t.behaviour(true);
        assert_eq!(b["turn_end_kind"], Value::Null);
        assert_eq!(b["time_limit_hit"], true);
        assert_eq!(t.final_message(), None);
        assert_eq!(t.final_message_index(), None);
    }
}
