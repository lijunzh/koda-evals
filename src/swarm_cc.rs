//! The Claude Code arms of the swarm study, measured from outside: their
//! token use from Claude Code's transcripts (`swarm usage`), and a watcher
//! that records an agent team's shared tree and mailboxes as the team works
//! (`swarm watch`). Claude Code is a black box here as koda is: its
//! transcripts are read, never written.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Dollars per million tokens: input, 5-minute cache write, 1-hour cache
/// write, cache read, output. Anthropic's list prices, read 2026-12-11
/// from platform.claude.com/docs/en/about-claude/pricing. Haiku's prices
/// are for prompts up to 100,000 tokens; above that every rate is 5 times.
const PRICES: [(&str, [f64; 5]); 3] = [
    ("opus", [4.0, 5.0, 8.0, 0.20, 20.0]),
    ("sonnet", [2.0, 2.50, 4.0, 0.10, 10.0]),
    ("haiku", [0.10, 0.125, 0.20, 0.01, 0.50]),
];

const HAIKU_STEP: u64 = 100_000;

#[derive(Debug, Default, Clone, PartialEq)]
struct Tokens {
    requests: u64,
    input: u64,
    write_5m: u64,
    write_1h: u64,
    read: u64,
    output: u64,
    usd: f64,
}

impl Tokens {
    fn add(&mut self, o: &Tokens) {
        self.requests += o.requests;
        self.input += o.input;
        self.write_5m += o.write_5m;
        self.write_1h += o.write_1h;
        self.read += o.read;
        self.output += o.output;
        self.usd += o.usd;
    }
}

/// One request's tokens and list-price dollars from an assistant message's
/// `usage`; `None` for a model the study doesn't allow or know.
fn priced(model: &str, usage: &Value) -> (Tokens, Option<&'static str>) {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let total_write = n(&usage["cache_creation_input_tokens"]);
    let write_1h = n(&usage["cache_creation"]["ephemeral_1h_input_tokens"]);
    let write_5m = usage["cache_creation"]["ephemeral_5m_input_tokens"]
        .as_u64()
        .unwrap_or(total_write.saturating_sub(write_1h));
    let mut t = Tokens {
        requests: 1,
        input: n(&usage["input_tokens"]),
        write_5m,
        write_1h,
        read: n(&usage["cache_read_input_tokens"]),
        output: n(&usage["output_tokens"]),
        usd: 0.0,
    };
    let family = PRICES.iter().find(|(f, _)| model.contains(f));
    if let Some((name, p)) = family {
        let prompt = t.input + t.write_5m + t.write_1h + t.read;
        let k = if *name == "haiku" && prompt > HAIKU_STEP {
            5.0
        } else {
            1.0
        };
        t.usd = k
            * (t.input as f64 * p[0]
                + t.write_5m as f64 * p[1]
                + t.write_1h as f64 * p[2]
                + t.read as f64 * p[3]
                + t.output as f64 * p[4])
            / 1e6;
        (t, Some(name))
    } else {
        (t, None)
    }
}

/// The `.jsonl` transcripts under `paths` (files or folders, recursively).
fn transcripts(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = paths.to_vec();
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            for e in std::fs::read_dir(&p).with_context(|| format!("read {}", p.display()))? {
                stack.push(e?.path());
            }
        } else if p.extension().is_some_and(|e| e == "jsonl") {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

/// Per model and per transcript: requests, tokens and list-price dollars,
/// each assistant message counted once (Claude Code writes a line per
/// content block, each with the message's usage). `since`/`until` are
/// RFC 3339 times compared with each line's `timestamp`.
struct Count {
    by_model: BTreeMap<String, Tokens>,
    by_file: BTreeMap<PathBuf, Tokens>,
    /// Models outside opus, sonnet and haiku, with their request counts.
    disallowed: BTreeMap<String, u64>,
}

fn count(paths: &[PathBuf], since: Option<&str>, until: Option<&str>) -> Result<Count> {
    let mut c = Count {
        by_model: BTreeMap::new(),
        by_file: BTreeMap::new(),
        disallowed: BTreeMap::new(),
    };
    for file in transcripts(paths)? {
        let mut last: BTreeMap<String, (String, Value)> = BTreeMap::new();
        let reader = BufReader::new(std::fs::File::open(&file)?);
        for line in reader.lines() {
            let Ok(v) = serde_json::from_str::<Value>(&line?) else {
                continue;
            };
            if v["type"] != "assistant" {
                continue;
            }
            let ts = v["timestamp"].as_str().unwrap_or_default();
            if since.is_some_and(|s| ts < s) || until.is_some_and(|u| ts > u) {
                continue;
            }
            let m = &v["message"];
            let id = m["id"].as_str().unwrap_or_default().to_string();
            let model = m["model"].as_str().unwrap_or_default().to_string();
            if id.is_empty() || m["usage"].is_null() {
                continue;
            }
            last.insert(id, (model, m["usage"].clone()));
        }
        for (model, usage) in last.into_values() {
            let (t, family) = priced(&model, &usage);
            if t.input + t.read + t.write_5m + t.write_1h + t.output == 0 {
                continue;
            }
            if family.is_none() {
                *c.disallowed.entry(model.clone()).or_default() += 1;
            }
            c.by_model.entry(model).or_default().add(&t);
            c.by_file.entry(file.clone()).or_default().add(&t);
        }
    }
    Ok(c)
}

/// `swarm usage`: print the table, and fail if a model the study doesn't
/// allow (anything but Opus, Sonnet and Haiku) made a request.
pub fn usage(paths: &[PathBuf], since: Option<&str>, until: Option<&str>) -> Result<()> {
    let c = count(paths, since, until)?;
    println!(
        "| Model | Requests | Input | Cache write 5m | Cache write 1h | Cache read | Output | API-equivalent $ |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    let mut total = Tokens::default();
    for (model, t) in &c.by_model {
        println!(
            "| {model} | {} | {} | {} | {} | {} | {} | {:.2} |",
            t.requests, t.input, t.write_5m, t.write_1h, t.read, t.output, t.usd
        );
        total.add(t);
    }
    println!(
        "| total | {} | {} | {} | {} | {} | {} | {:.2} |",
        total.requests,
        total.input,
        total.write_5m,
        total.write_1h,
        total.read,
        total.output,
        total.usd
    );
    println!("\n{} transcripts:", c.by_file.len());
    for (file, t) in &c.by_file {
        println!(
            "  {}  {} requests  ${:.2}",
            file.display(),
            t.requests,
            t.usd
        );
    }
    if !c.disallowed.is_empty() {
        bail!(
            "models outside Opus, Sonnet and Haiku made requests: {:?}; the arm doesn't count",
            c.disallowed
        );
    }
    Ok(())
}

/// `swarm watch`: every `every` seconds, record the working tree of `dir`
/// (tracked and new files, `.gitignore` respected) as a commit under
/// `refs/swarm-watch/<name>`, each snapshot's parent the one before, and
/// copy every changed file of `~/.claude/teams/` and `~/.claude/tasks/` into
/// `out`, so an agent team's overwrites and messages can be read after the
/// lead's exit removes them. Runs until interrupted.
pub fn watch(dir: &Path, out: &Path, every: u64, name: &str) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let index = out.join("watch.index");
    let reference = format!("refs/swarm-watch/{name}");
    let mut parent: Option<String> =
        git(dir, &[], &["rev-parse", "--verify", "-q", &reference]).ok();
    let mut last_tree = String::new();
    let mut copied: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    let home = crate::util::home().join(".claude");
    let log_path = out.join("watch.log");
    eprintln!(
        "watching {} every {every}s into {} and {}; Ctrl-C stops",
        dir.display(),
        reference,
        out.display()
    );
    loop {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let env = [("GIT_INDEX_FILE", index.to_string_lossy().into_owned())];
        git(dir, &env, &["read-tree", "HEAD"])?;
        git(dir, &env, &["add", "-A", "--", ".", ":(exclude).claude"])?;
        let tree = git(dir, &env, &["write-tree"])?;
        if tree != last_tree {
            let mut args = vec![
                "commit-tree".to_string(),
                tree.clone(),
                "-m".into(),
                format!("watch {now}"),
            ];
            if let Some(p) = &parent {
                args.push("-p".into());
                args.push(p.clone());
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let commit = git(dir, &[], &refs)?;
            git(dir, &[], &["update-ref", &reference, &commit])?;
            let changed = match &parent {
                Some(p) => git(dir, &[], &["diff", "--name-only", p, &commit])?,
                None => String::new(),
            };
            append(
                &log_path,
                &format!("{now} {commit} {}\n", changed.replace('\n', " ")),
            )?;
            parent = Some(commit);
            last_tree = tree;
        }
        for sub in ["teams", "tasks"] {
            for f in files_under(&home.join(sub)) {
                let Ok(bytes) = std::fs::read(&f) else {
                    continue;
                };
                if copied.get(&f) == Some(&bytes) {
                    continue;
                }
                let rel = f.strip_prefix(&home).unwrap_or(&f);
                let dest = out.join("claude").join(rel).with_extension(format!(
                    "{now}.{}",
                    f.extension().and_then(|e| e.to_str()).unwrap_or("json")
                ));
                if let Some(p) = dest.parent() {
                    std::fs::create_dir_all(p)?;
                }
                std::fs::write(&dest, &bytes)?;
                copied.insert(f, bytes);
            }
        }
        std::thread::sleep(Duration::from_secs(every.max(5)));
    }
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(p) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&p) {
            for e in entries.flatten() {
                let path = e.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push(path);
                }
            }
        }
    }
    out
}

fn append(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(text.as_bytes())?;
    Ok(())
}

fn git(dir: &Path, env: &[(&str, String)], args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        bail!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prices_follow_the_model_and_haikus_long_prompt_step() {
        let usage = |input: u64, w5: u64, w1: u64, read: u64, out: u64| {
            json!({"input_tokens": input, "cache_creation_input_tokens": w5 + w1,
                "cache_creation": {"ephemeral_5m_input_tokens": w5, "ephemeral_1h_input_tokens": w1},
                "cache_read_input_tokens": read, "output_tokens": out})
        };
        // (model, usage, dollars)
        let cases = [
            // 1M each of input, 5m write, 1h write, read, output on Opus.
            (
                "claude-opus-5-5",
                usage(1_000_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000),
                4.0 + 5.0 + 8.0 + 0.20 + 20.0,
            ),
            (
                "claude-sonnet-5-5",
                usage(0, 0, 0, 1_000_000, 100_000),
                0.10 + 1.0,
            ),
            // 90K prompt: below the step.
            (
                "claude-haiku-5-5",
                usage(0, 0, 0, 90_000, 1_000),
                (90_000.0 * 0.01 + 1_000.0 * 0.50) / 1e6,
            ),
            // 110K prompt: every rate five times.
            (
                "claude-haiku-5-5",
                usage(0, 0, 0, 110_000, 1_000),
                5.0 * (110_000.0 * 0.01 + 1_000.0 * 0.50) / 1e6,
            ),
        ];
        for (model, u, want) in cases {
            let (t, family) = priced(model, &u);
            assert!(family.is_some(), "{model}");
            assert!((t.usd - want).abs() < 1e-9, "{model}: {} != {want}", t.usd);
        }
        let (_, family) = priced("claude-fable-5-2", &usage(1, 0, 0, 0, 1));
        assert_eq!(
            family, None,
            "a model above Opus is not priced, and is flagged"
        );
    }

    #[test]
    fn a_message_written_over_several_lines_counts_once_and_disallowed_models_are_flagged() {
        let dir = tempfile::tempdir().unwrap();
        let line = |id: &str, model: &str, ts: &str| {
            json!({"type": "assistant", "timestamp": ts, "message": {"id": id, "model": model,
                "usage": {"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 100,
                          "cache_creation_input_tokens": 0}}})
            .to_string()
        };
        let text = [
            line("m1", "claude-opus-5-5", "2026-12-11T10:00:00Z"),
            line("m1", "claude-opus-5-5", "2026-12-11T10:00:00Z"),
            line("m2", "claude-sonnet-5-5", "2026-12-11T11:00:00Z"),
            line("m3", "claude-fable-5-2", "2026-12-11T12:00:00Z"),
        ]
        .join("\n");
        std::fs::create_dir_all(dir.path().join("s/subagents")).unwrap();
        std::fs::write(dir.path().join("s/subagents/agent-a.jsonl"), text).unwrap();
        let c = count(&[dir.path().to_path_buf()], None, None).unwrap();
        assert_eq!(c.by_model["claude-opus-5-5"].requests, 1);
        assert_eq!(c.disallowed.get("claude-fable-5-2"), Some(&1));
        let windowed = count(
            &[dir.path().to_path_buf()],
            Some("2026-12-11T10:30:00Z"),
            Some("2026-12-11T11:30:00Z"),
        )
        .unwrap();
        assert_eq!(
            windowed.by_model.keys().collect::<Vec<_>>(),
            vec!["claude-sonnet-5-5"]
        );
    }
}
