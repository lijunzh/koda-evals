//! Koda's names for a conversation. Through 0.9 its protocol says "session"
//! (`session/started`, `sessionId`); from 0.10.0 it says "thread", as
//! Codex's does. The harness is written in the older names, which its saved
//! records and the tasks' checks have too, so a newer Koda's messages are
//! read into them at the door ([`read`]) and its requests written out of
//! them ([`request`]). Runs of either then grade alike.

use serde_json::{Map, Value, json};

/// The error a server answers a method it doesn't have with.
const METHOD_NOT_FOUND: i64 = -32601;

/// The fields that hold a thread or name one, and their names through 0.9.
const FIELDS: [(&str, &str); 8] = [
    ("threadId", "sessionId"),
    ("thread", "session"),
    ("threadName", "sessionName"),
    ("threadSettings", "sessionSettings"),
    ("parentThreadId", "parentSessionId"),
    ("agentThreadId", "agentSessionId"),
    ("reviewThreadId", "reviewSessionId"),
    ("receiverThreadIds", "receiverSessionIds"),
];

/// The tools that reach other conversations, and their names through 0.9.
const TOOLS: [(&str, &str); 2] = [
    ("SearchThreads", "SearchSessions"),
    ("ReadThread", "ReadSession"),
];

fn older<'a>(names: &[(&'a str, &'a str)], name: &str) -> Option<&'a str> {
    names
        .iter()
        .find(|(new, _)| *new == name)
        .map(|(_, old)| *old)
}

/// A JSON-RPC message from Koda, in the names through 0.9. One that has them
/// already is unchanged.
pub fn read(mut message: Value) -> Value {
    if let Some(rest) = message["method"]
        .as_str()
        .and_then(|method| method.strip_prefix("thread/"))
    {
        message["method"] = format!("session/{rest}").into();
    }
    for part in ["params", "result"] {
        if let Some(value) = message.get_mut(part) {
            fields(value);
        }
    }
    message
}

fn fields(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(fields),
        Value::Object(object) => {
            for (key, mut value) in std::mem::take(object) {
                match key.as_str() {
                    // A call's arguments and output are the model's and the
                    // tool's own words, whatever they name.
                    "arguments" | "output" => {}
                    "tool" => {
                        if let Some(old) = value.as_str().and_then(|name| older(&TOOLS, name)) {
                            value = old.into();
                        }
                    }
                    "toolCalls" | "subAgentToolCalls" => tool_counts(&mut value),
                    _ => fields(&mut value),
                }
                let key = older(&FIELDS, &key).map_or(key, String::from);
                object.insert(key, value);
            }
        }
        _ => {}
    }
}

/// `exec/summary`'s calls by tool.
fn tool_counts(counts: &mut Value) {
    if let Value::Object(counts) = counts {
        *counts = std::mem::take(counts)
            .into_iter()
            .map(|(tool, count)| (older(&TOOLS, &tool).map_or(tool, String::from), count))
            .collect::<Map<_, _>>();
    }
}

/// A request as Koda takes it: `threads` once it is known to say "thread".
pub fn request(id: u64, method: &str, mut params: Value, threads: bool) -> Value {
    let mut method = method.to_string();
    if threads {
        if let Some(rest) = method.strip_prefix("session/") {
            method = format!("thread/{rest}");
        }
        if let Some(object) = params.as_object_mut()
            && let Some(session) = object.remove("sessionId")
        {
            object.insert("threadId".into(), session);
        }
    }
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// Whether `error`, the answer to `method` asked in the older names, says
/// this Koda has the newer ones: it knows no `session/…` method. Asked of
/// the server and not read from its version, which a build from between two
/// releases shares with the one before.
pub fn says_thread(method: &str, error: &Value) -> bool {
    method.starts_with("session/") && error["code"].as_i64() == Some(METHOD_NOT_FOUND)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_kodas_messages_read_as_an_older_ones() {
        let cases = [
            (
                json!({"method": "thread/started", "params": {"kodaVersion": "0.10.0",
                    "thread": {"id": "t", "parentThreadId": "p"}}}),
                json!({"method": "session/started", "params": {"kodaVersion": "0.10.0",
                    "session": {"id": "t", "parentSessionId": "p"}}}),
            ),
            // The model's own words stay, whatever they name.
            (
                json!({"method": "item/started", "params": {"threadId": "t", "item": {
                    "tool": "ReadThread", "arguments": {"thread_id": "o", "threadId": "o"}}}}),
                json!({"method": "item/started", "params": {"sessionId": "t", "item": {
                    "tool": "ReadSession", "arguments": {"thread_id": "o", "threadId": "o"}}}}),
            ),
            (
                json!({"method": "exec/summary", "params": {"threadId": "t",
                    "toolCalls": {"SearchThreads": 2, "Bash": 1}}}),
                json!({"method": "exec/summary", "params": {"sessionId": "t",
                    "toolCalls": {"SearchSessions": 2, "Bash": 1}}}),
            ),
            (
                json!({"id": 3, "result": {"agents": [{"agentId": "a", "threadId": "c"}]}}),
                json!({"id": 3, "result": {"agents": [{"agentId": "a", "sessionId": "c"}]}}),
            ),
        ];
        for (newer, older) in cases {
            assert_eq!(read(newer), older);
            assert_eq!(read(older.clone()), older, "an older Koda's is unchanged");
        }
    }

    #[test]
    fn a_request_is_written_in_the_names_koda_takes() {
        let params = json!({"sessionId": "t", "input": []});
        assert_eq!(
            request(1, "session/resume", params.clone(), true),
            json!({"jsonrpc": "2.0", "id": 1, "method": "thread/resume",
                "params": {"threadId": "t", "input": []}})
        );
        assert_eq!(
            request(1, "session/resume", params.clone(), false)["params"],
            params
        );
        assert_eq!(
            request(1, "turn/start", params, true)["method"],
            "turn/start"
        );
    }

    #[test]
    fn only_an_unknown_session_method_says_thread() {
        let unknown = json!({"code": -32601});
        assert!(says_thread("session/start", &unknown));
        assert!(!says_thread("turn/start", &unknown));
        assert!(!says_thread("session/start", &json!({"code": -32600})));
    }
}
