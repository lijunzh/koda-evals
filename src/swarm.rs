//! `koda-eval swarm`: a batch of lint fixes split across `koda exec`
//! workers, each in a checkout of its own, with clippy and the crate's tests
//! as the checker. The first experiment of the maintainer's swarm study:
//! how a few workers behave on a job a machine can check, against one
//! session given the same spend.
//!
//! - **prepare:** builds koda at the base commit, makes a base checkout of
//!   the koda repository, builds a seed target directory there (the
//!   sandbox's `koda-fs-worker`, the clippy and test builds), and cuts the
//!   lint's production hits into pieces: whole files, one crate a piece, at
//!   most `max_sites` sites.
//! - **run:** one worker a piece, `workers` at a time. Each gets a detached
//!   worktree at the base, an APFS clone of the seed target inside it (koda's
//!   sandbox lets cargo write only inside the project), a fresh config
//!   folder, and a dollar and time limit the driver enforces from
//!   `session/tokenUsage/updated`. Then the checker; a pass is committed in
//!   the worktree. An arm with `rerun_failed_of` takes only the pieces that
//!   arm didn't pass.
//! - **control:** one session, all pieces, one worktree, its spend capped
//!   at what another arm spent.
//! - **merge:** cherry-picks every passing piece onto a branch.
//! - **report:** a table per arm.
//!
//! Koda is a black box here too: the binary, its `--json` output, and the
//! keystore through `keys.rs`. Nothing here is a task or a graded run.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{build, keys, proc, project, util};

// ---------------------------------------------------------------- run file

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub name: String,
    /// The commit every worker starts from, in the koda repository.
    pub base: String,
    /// A clippy lint, without the `clippy::` prefix.
    pub lint: String,
    pub max_sites: usize,
    pub max_context_tokens: u64,
    pub arms: BTreeMap<String, Arm>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub base_url: Option<String>,
    /// Dollars per million tokens.
    pub price: Price,
    #[serde(default = "one")]
    pub workers: usize,
    /// A worker's dollar limit (the session's, for a control).
    #[serde(default)]
    pub piece_usd: f64,
    pub piece_minutes: u64,
    /// The arm's dollar limit: no piece starts past it, and running ones
    /// are stopped when it is crossed.
    pub total_usd: f64,
    /// Koda's own `turn_token_budget` for a worker.
    #[serde(default)]
    pub turn_token_budget: Option<u64>,
    /// Take only the pieces this arm didn't pass.
    #[serde(default)]
    pub rerun_failed_of: Option<String>,
    /// One session over every piece, its limits set from this arm's spend.
    #[serde(default)]
    pub control_of: Option<String>,
}

fn one() -> usize {
    1
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

impl Price {
    fn usd(&self, u: &Usage) -> f64 {
        (u.uncached() as f64 * self.input
            + u.cached as f64 * self.cache_read
            + u.cache_write as f64 * self.cache_write
            + u.output as f64 * self.output)
            / 1e6
    }
}

/// Token counts as `koda exec --json` reports them. `input` counts cached
/// reads and cache writes too (koda's Anthropic `context_tokens`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub calls: u64,
    pub input: u64,
    pub cached: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl Usage {
    fn uncached(&self) -> u64 {
        self.input.saturating_sub(self.cached + self.cache_write)
    }
    /// What koda's `turn_token_budget` counts: input not read from the
    /// cache, plus output.
    fn budget_tokens(&self) -> u64 {
        self.input.saturating_sub(self.cached) + self.output
    }
    fn add(&mut self, o: &Usage) {
        self.calls += o.calls;
        self.input += o.input;
        self.cached += o.cached;
        self.cache_write += o.cache_write;
        self.output += o.output;
    }
    /// From a `tokenUsage.total` (protocol) or `exec/summary` usage object.
    fn from_json(v: &Value) -> Usage {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        Usage {
            calls: n("modelCalls"),
            input: n("inputTokens"),
            cached: n("cachedInputTokens"),
            cache_write: v["cacheWriteInputTokens"]
                .as_u64()
                .or(v["cacheCreationTokens"].as_u64())
                .unwrap_or(0),
            output: n("outputTokens"),
        }
    }
}

pub fn load(path: &Path) -> Result<Plan> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let plan: Plan = toml::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
    for (name, arm) in &plan.arms {
        for other in arm.rerun_failed_of.iter().chain(&arm.control_of) {
            if !plan.arms.contains_key(other) {
                bail!("arm {name} names arm {other}, which the run file doesn't have");
            }
        }
    }
    Ok(plan)
}

// ---------------------------------------------------------------- layout

struct Dirs {
    root: PathBuf,
}

impl Dirs {
    fn new(plan: &Plan) -> Dirs {
        Dirs {
            root: util::home()
                .join(".cache")
                .join("koda-swarm")
                .join(&plan.name),
        }
    }
    fn base(&self) -> PathBuf {
        self.root.join("base")
    }
    fn seed(&self) -> PathBuf {
        self.root.join("seed-target")
    }
    fn pieces(&self) -> PathBuf {
        self.root.join("pieces.json")
    }
    fn prepared(&self) -> PathBuf {
        self.root.join("prepared.json")
    }
    fn arm(&self, arm: &str) -> PathBuf {
        self.root.join(arm)
    }
    fn results(&self, arm: &str) -> PathBuf {
        self.arm(arm).join("results.jsonl")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub file: String,
    pub line: u64,
    pub col: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Piece {
    pub id: String,
    pub krate: String,
    pub files: Vec<String>,
    pub sites: Vec<Site>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Prepared {
    base_sha: String,
    koda_bin: PathBuf,
    seconds: BTreeMap<String, u64>,
}

// ---------------------------------------------------------------- prepare

pub fn prepare(plan: &Plan, koda_repo: &Path) -> Result<()> {
    let dirs = Dirs::new(plan);
    std::fs::create_dir_all(&dirs.root)?;
    let built = build::ensure(koda_repo, &plan.base)?;
    let base = dirs.base();
    if !base.exists() {
        git(
            koda_repo,
            &["worktree", "add", "--detach"],
            Some(&base),
            &[&built.sha],
        )?;
    }
    let seed = dirs.seed();
    let mut seconds = BTreeMap::new();
    let mut step = |label: &str, args: &[&str]| -> Result<String> {
        let start = Instant::now();
        let out = cargo(&base, &seed, args)?;
        seconds.insert(label.to_string(), start.elapsed().as_secs());
        if !out.status.success() {
            bail!(
                "{label} failed on the base:\n{}",
                util::tail(&String::from_utf8_lossy(&out.stderr), 40)
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    step("fs-worker", &["build", "-p", "koda-sandbox", "--bins"])?;
    let lint_flag = format!("clippy::{}", plan.lint);
    let hits = step(
        "clippy-lint",
        &[
            "clippy",
            "--workspace",
            "--lib",
            "--bins",
            "--message-format=json",
            "--",
            "-W",
            &lint_flag,
        ],
    )?;
    step(
        "clippy-ci",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    step("fmt", &["fmt", "--all", "--", "--check"])?;
    step(
        "tests-build",
        &["nextest", "run", "--workspace", "--no-run"],
    )?;

    let sites = lint_sites(&hits, &lint_flag);
    let pieces = cut(sites, plan.max_sites);
    std::fs::write(dirs.pieces(), serde_json::to_string_pretty(&pieces)?)?;
    let prepared = Prepared {
        base_sha: built.sha,
        koda_bin: built.bin,
        seconds,
    };
    std::fs::write(dirs.prepared(), serde_json::to_string_pretty(&prepared)?)?;
    let n: usize = pieces.iter().map(|p| p.sites.len()).sum();
    eprintln!(
        "prepared {}: {} sites in {} pieces; builds {:?}",
        dirs.root.display(),
        n,
        pieces.len(),
        prepared.seconds
    );
    Ok(())
}

/// The lint's hits in `--message-format=json` output, once each, in
/// production code: not `koda-test-utils`, not build scripts.
fn lint_sites(json_lines: &str, lint_flag: &str) -> Vec<Site> {
    let mut seen = BTreeSet::new();
    let mut sites = Vec::new();
    for line in json_lines.lines() {
        let Ok(m) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if m["reason"] != "compiler-message" || m["message"]["code"]["code"] != lint_flag {
            continue;
        }
        let Some(span) = m["message"]["spans"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["is_primary"] == true))
        else {
            continue;
        };
        let file = span["file_name"].as_str().unwrap_or_default().to_string();
        if file.starts_with("koda-test-utils/") || file.ends_with("build.rs") {
            continue;
        }
        let line = span["line_start"].as_u64().unwrap_or(0);
        let col = span["column_start"].as_u64().unwrap_or(0);
        if seen.insert((file.clone(), line, col)) {
            let text = span["text"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            sites.push(Site {
                file,
                line,
                col,
                text,
            });
        }
    }
    sites
}

/// Pieces of whole files, one crate each, at most `max` sites unless one
/// file alone has more; biggest first, so the longest pieces start first.
fn cut(sites: Vec<Site>, max: usize) -> Vec<Piece> {
    let mut by_file: BTreeMap<String, Vec<Site>> = BTreeMap::new();
    for s in sites {
        by_file.entry(s.file.clone()).or_default().push(s);
    }
    let mut by_crate: BTreeMap<String, Vec<(String, Vec<Site>)>> = BTreeMap::new();
    for (file, sites) in by_file {
        let krate = file.split('/').next().unwrap_or_default().to_string();
        by_crate.entry(krate).or_default().push((file, sites));
    }
    let mut pieces = Vec::new();
    for (krate, mut files) in by_crate {
        files.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
        let mut cur: Vec<(String, Vec<Site>)> = Vec::new();
        let mut n = 0;
        for (file, sites) in files {
            if !cur.is_empty() && n + sites.len() > max {
                pieces.push(piece(&krate, std::mem::take(&mut cur)));
                n = 0;
            }
            n += sites.len();
            cur.push((file, sites));
        }
        if !cur.is_empty() {
            pieces.push(piece(&krate, cur));
        }
    }
    pieces.sort_by(|a, b| {
        b.sites
            .len()
            .cmp(&a.sites.len())
            .then(a.files.cmp(&b.files))
    });
    for (i, p) in pieces.iter_mut().enumerate() {
        p.id = format!("p{:02}", i + 1);
    }
    pieces
}

fn piece(krate: &str, files: Vec<(String, Vec<Site>)>) -> Piece {
    let mut sites: Vec<Site> = files.iter().flat_map(|f| f.1.clone()).collect();
    sites.sort_by(|a, b| (&a.file, a.line, a.col).cmp(&(&b.file, b.line, b.col)));
    Piece {
        id: String::new(),
        krate: krate.to_string(),
        files: files.into_iter().map(|f| f.0).collect(),
        sites,
    }
}

// ---------------------------------------------------------------- prompt

fn rules(lint: &str) -> String {
    format!(
        "Rules for each `clippy::{lint}` site:\n\
         - If the byte offset can fall inside a multi-byte UTF-8 character (an offset computed \
         from a length, a width, a count of characters, a cursor, a window, or input the code \
         doesn't control), fix it so it can't panic: `str::get`, `char_indices`, \
         `floor_char_boundary`/`ceil_char_boundary`, `strip_prefix`, `split_once`, and so on. \
         Keep the behaviour on ASCII text the same.\n\
         - If the offset is provably on a character boundary (it comes from `find`/`rfind`/\
         `match_indices` of a pattern, from `len()` of a prefix just matched, or the text is \
         ASCII by construction), keep the slice and put \
         `#[expect(clippy::{lint}, reason = \"...\")]` on the smallest statement or item that \
         holds it, the reason saying why the offset is a boundary. Never `allow`, never a \
         module- or crate-level attribute.\n\
         - Edit only the files listed. Don't commit, don't touch Cargo.toml or lint settings.\n\
         - Check before you finish, from the project root:\n\
           `cargo clippy -p CRATE --lib --bins -- -W clippy::{lint}` must show no `{lint}` \
         warning in your files;\n\
           `cargo clippy -p CRATE --all-targets -- -D warnings` must pass;\n\
           `cargo nextest run -p CRATE` must pass;\n\
           `cargo fmt --all`.\n\
         The sandbox's `koda-fs-worker` is already built in target/.\n"
    )
}

fn site_list(p: &Piece) -> String {
    let mut s = String::new();
    for site in &p.sites {
        s.push_str(&format!(
            "- {}:{}:{}  `{}`\n",
            site.file, site.line, site.col, site.text
        ));
    }
    s
}

fn worker_prompt(plan: &Plan, p: &Piece) -> String {
    format!(
        "Fix the `clippy::{lint}` warnings at these sites in crate `{krate}` ({n} sites, files: \
         {files}). Line numbers are from the start; read around each site rather than whole \
         files.\n\n{sites}\n{rules}",
        lint = plan.lint,
        krate = p.krate,
        n = p.sites.len(),
        files = p.files.join(", "),
        sites = site_list(p),
        rules = rules(&plan.lint).replace("CRATE", &p.krate),
    )
}

fn control_prompt(plan: &Plan, pieces: &[Piece]) -> String {
    let mut s = format!(
        "Fix the `clippy::{lint}` warnings at the sites below: {n} pieces, done in order. \
         Each piece is in one crate; finish a piece, check it, then go to the next. Line numbers \
         are from the start; read around each site rather than whole files.\n\n",
        lint = plan.lint,
        n = pieces.len()
    );
    for p in pieces {
        s.push_str(&format!(
            "## {} (crate `{}`)\n{}\n",
            p.id,
            p.krate,
            site_list(p)
        ));
    }
    s.push_str(&rules(&plan.lint).replace("CRATE", "<crate of the piece>"));
    s
}

// ---------------------------------------------------------------- running koda

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
struct Session {
    usage: Usage,
    usd: f64,
    wall_secs: u64,
    exit: Option<i32>,
    /// `usd`, `minutes`, `arm_total`: why the driver stopped it, if it did.
    stopped: Option<String>,
    turn_status: Option<String>,
    error: Option<String>,
    session_id: Option<String>,
}

struct Launch<'a> {
    bin: &'a Path,
    arm: &'a Arm,
    plan: &'a Plan,
    keys: &'a BTreeMap<String, String>,
    project: &'a Path,
    config: &'a Path,
    out: &'a Path,
    prompt: String,
    usd_limit: f64,
    minutes: u64,
    turn_token_budget: Option<u64>,
    /// Continue this session (`koda exec resume`) instead of starting one.
    resume: Option<String>,
    /// The stem of this turn's files in `out`: `transcript`, `transcript-2`.
    stem: String,
}

/// Run one `koda exec --json`, stopping it at its dollar or time limit or
/// when `halt` is set. Its stdout is kept as `transcript.ndjson`.
fn exec(l: &Launch, halt: &AtomicBool, spent: &Mutex<f64>) -> Result<Session> {
    std::fs::create_dir_all(l.config)?;
    std::fs::create_dir_all(l.out)?;
    std::fs::write(l.out.join(format!("{}.prompt.md", l.stem)), &l.prompt)?;
    let mut cmd = Command::new(l.bin);
    cmd.arg("exec");
    if let Some(id) = &l.resume {
        cmd.args(["resume", id]);
    }
    cmd.args(["--json", "--mode", "auto", "--provider", &l.arm.provider])
        .args(["--model", &l.arm.model])
        .arg("--project-root")
        .arg(l.project)
        .args([
            "--max-context-tokens",
            &l.plan.max_context_tokens.to_string(),
        ]);
    if let Some(url) = &l.arm.base_url {
        cmd.args(["--base-url", url]);
    }
    if let Some(budget) = l.turn_token_budget {
        cmd.args(["-c", &format!("turn_token_budget={budget}")]);
    }
    cmd.arg("-")
        .current_dir(l.project)
        .env("XDG_CONFIG_HOME", l.config)
        .env("CARGO_TARGET_DIR", l.project.join("target"))
        .env_remove("KODA_PROVIDER")
        .env_remove("KODA_MODEL")
        .env_remove("KODA_BASE_URL")
        .env_remove("KODA_MODE")
        .env_remove("KODA_MAX_CONTEXT_TOKENS")
        .env_remove("RUSTUP_TOOLCHAIN")
        .env("RUST_LOG", "koda_core=info")
        // The driver's own TMPDIR can be long (a session's scratch folder):
        // koda-sandbox's tests bind unix sockets there, past macOS's
        // 104-byte limit, and one hung a worker for its whole time limit.
        .env("TMPDIR", SHORT_TMP)
        .envs(l.keys)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(File::create(l.out.join(format!("{}.stderr.log", l.stem)))?);
    for (name, _) in std::env::vars_os() {
        let t = name.to_string_lossy();
        if t.starts_with("CARGO_PKG_")
            || t.starts_with("CARGO_MANIFEST_")
            || t == "CARGO_PRIMARY_PACKAGE"
        {
            cmd.env_remove(&name);
        }
    }
    proc::own_session(&mut cmd);
    let start = Instant::now();
    let mut child = cmd.spawn().context("spawn koda")?;
    {
        let mut stdin = child.stdin.take().context("koda stdin")?;
        stdin.write_all(l.prompt.as_bytes())?;
    }
    let live = Arc::new(Mutex::new((
        Usage::default(),
        None::<Value>,
        None::<String>,
    )));
    let reader = {
        let stdout = child.stdout.take().context("koda stdout")?;
        let live = Arc::clone(&live);
        let mut file = File::create(l.out.join(format!("{}.ndjson", l.stem)))?;
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = writeln!(file, "{line}");
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let mut g = live.lock().unwrap_or_else(|e| e.into_inner());
                match v["method"].as_str() {
                    Some("session/tokenUsage/updated") => {
                        let t = &v["params"]["tokenUsage"]["total"];
                        let mut u = Usage::from_json(t);
                        // `total` carries no call count; byAgent does.
                        u.calls = v["params"]["tokenUsage"]["byAgent"]
                            .as_object()
                            .map(|m| m.values().filter_map(|a| a["modelCalls"].as_u64()).sum())
                            .unwrap_or(0);
                        g.0 = u;
                    }
                    Some("exec/summary") => {
                        g.0 = Usage::from_json(&v["params"]["usage"]);
                        g.1 = Some(v["params"].clone());
                    }
                    Some("session/started") if g.2.is_none() => {
                        g.2 = v["params"]["sessionId"]
                            .as_str()
                            .or(v["params"]["session"]["id"].as_str())
                            .map(str::to_string);
                    }
                    _ => {}
                }
            }
        })
    };
    let limit = Duration::from_secs(l.minutes * 60);
    let mut stopped = None;
    let mut counted = 0.0;
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        let usd = l
            .arm
            .price
            .usd(&live.lock().unwrap_or_else(|e| e.into_inner()).0);
        {
            let mut s = spent.lock().unwrap_or_else(|e| e.into_inner());
            *s += usd - counted;
        }
        counted = usd;
        if stopped.is_none() {
            stopped = if usd >= l.usd_limit {
                Some("usd")
            } else if start.elapsed() >= limit {
                Some("minutes")
            } else if halt.load(Ordering::SeqCst) {
                Some("arm_total")
            } else {
                None
            };
            if stopped.is_some() {
                proc::signal_group(child.id(), "INT");
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let exit = proc::end(&mut child, Duration::from_secs(15))?;
    let _ = reader.join();
    let (usage, summary, started) = live.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let usd = l.arm.price.usd(&usage);
    {
        let mut s = spent.lock().unwrap_or_else(|e| e.into_inner());
        *s += usd - counted;
    }
    Ok(Session {
        usage,
        usd,
        wall_secs: start.elapsed().as_secs(),
        exit,
        stopped: stopped.map(str::to_string),
        turn_status: summary
            .as_ref()
            .and_then(|s| s["turnStatus"].as_str().map(str::to_string)),
        error: summary
            .as_ref()
            .and_then(|s| s["error"].as_str().map(str::to_string)),
        session_id: summary
            .as_ref()
            .and_then(|s| s["sessionId"].as_str().map(str::to_string))
            .or(started),
    })
}

// ---------------------------------------------------------------- checker

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct Check {
    pub pass: bool,
    /// The first step that failed: `scope`, `no_change`, `fmt`, `lint`,
    /// `clippy`, `attributes`, `tests`.
    pub failed: Option<String>,
    pub detail: Option<String>,
    pub changed: Vec<String>,
    pub out_of_scope: Vec<String>,
    pub sites_left: usize,
    /// Sites still slicing, under an `expect` (found with `--force-warn`).
    pub sites_expected: usize,
    pub sites_fixed: usize,
    pub expect_attrs: usize,
    pub seconds: u64,
    /// Failing tests not counted, because they fail on the untouched base
    /// as well (koda-sandbox's socket tests at a long checkout path).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub baseline_failures: Vec<String>,
}

/// The checker for `pieces` in the checkout `wt`, whose diff against the
/// base is the work. One piece for a worker; every piece for the control,
/// whose crate-level steps then run once per crate.
fn check(plan: &Plan, wt: &Path, pieces: &[&Piece], log: &Path) -> Result<BTreeMap<String, Check>> {
    let start = Instant::now();
    let target = wt.join("target");
    let mut log = File::create(log)?;
    let lint_flag = format!("clippy::{}", plan.lint);
    let changed = changed_files(wt)?;
    let mut out: BTreeMap<String, Check> = BTreeMap::new();
    let all_files: BTreeSet<&String> = pieces.iter().flat_map(|p| &p.files).collect();
    let out_of_scope: Vec<String> = changed
        .iter()
        .filter(|f| !all_files.contains(f))
        .cloned()
        .collect();
    let _ = cargo(wt, &target, &["build", "-p", "koda-sandbox", "--bins"]);
    let fmt = cargo(wt, &target, &["fmt", "--all", "--", "--check"])?;
    let crates: BTreeSet<&String> = pieces.iter().map(|p| &p.krate).collect();
    let mut crate_steps: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    let mut lint_hits: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut ignored: Vec<String> = Vec::new();
    for k in &crates {
        let lint = cargo(
            wt,
            &target,
            &[
                "clippy",
                "-p",
                k,
                "--lib",
                "--bins",
                "--message-format=json",
                "--",
                "-W",
                &lint_flag,
            ],
        )?;
        let forced = cargo(
            wt,
            &target,
            &[
                "clippy",
                "-p",
                k,
                "--lib",
                "--bins",
                "--message-format=json",
                "--",
                "--force-warn",
                &lint_flag,
            ],
        )?;
        let left = lint_sites(&String::from_utf8_lossy(&lint.stdout), &lint_flag);
        let still = lint_sites(&String::from_utf8_lossy(&forced.stdout), &lint_flag);
        for p in pieces.iter().filter(|p| &p.krate == *k) {
            let n_left = left.iter().filter(|s| p.files.contains(&s.file)).count();
            let n_still = still.iter().filter(|s| p.files.contains(&s.file)).count();
            lint_hits.insert(p.id.clone(), (n_left, n_still));
        }
        let mut fail = None;
        if !lint.status.success() {
            fail = Some(("lint".to_string(), tail_err(&lint)));
        }
        let clippy = cargo(
            wt,
            &target,
            &["clippy", "-p", k, "--all-targets", "--", "-D", "warnings"],
        )?;
        writeln!(
            log,
            "== clippy -p {k}\n{}",
            util::tail(&String::from_utf8_lossy(&clippy.stderr), 60)
        )?;
        if fail.is_none() && !clippy.status.success() {
            fail = Some(("clippy".to_string(), tail_err(&clippy)));
        }
        if fail.is_none() {
            let tests = cargo(wt, &target, &["nextest", "run", "-p", k, "--no-fail-fast"])?;
            writeln!(
                log,
                "== nextest -p {k}\n{}",
                util::tail(&String::from_utf8_lossy(&tests.stderr), 80)
            )?;
            if !tests.status.success() {
                let failed = failing_test_names(&tests);
                let known = baseline_failures(plan, k)?;
                let new: Vec<&String> = failed.iter().filter(|t| !known.contains(*t)).collect();
                if failed.is_empty() || !new.is_empty() {
                    let detail = if new.is_empty() {
                        failing_tests(&tests)
                    } else {
                        new.iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    fail = Some(("tests".to_string(), detail));
                } else {
                    ignored.extend(failed);
                }
            }
        }
        crate_steps.insert(
            k.to_string(),
            fail.map_or((None, None), |(a, b)| (Some(a), Some(b))),
        );
    }
    for p in pieces {
        let mine: Vec<String> = changed
            .iter()
            .filter(|f| p.files.contains(f))
            .cloned()
            .collect();
        let (left, still) = lint_hits
            .get(&p.id)
            .copied()
            .unwrap_or((p.sites.len(), p.sites.len()));
        let attrs = added_attributes(wt, &p.files, &plan.lint)?;
        let mut c = Check {
            changed: mine.clone(),
            out_of_scope: if pieces.len() == 1 {
                out_of_scope.clone()
            } else {
                Vec::new()
            },
            sites_left: left,
            sites_expected: still.saturating_sub(left),
            sites_fixed: p.sites.len().saturating_sub(still),
            expect_attrs: attrs.expects,
            baseline_failures: ignored.clone(),
            ..Check::default()
        };
        let (step, detail) = if !c.out_of_scope.is_empty() {
            (Some("scope"), Some(c.out_of_scope.join(", ")))
        } else if mine.is_empty() {
            (Some("no_change"), None)
        } else if !fmt.status.success() {
            (Some("fmt"), Some(tail_err(&fmt)))
        } else if let (Some(s), d) = &crate_steps[&p.krate] {
            (Some(s.as_str()), d.clone())
        } else if left > 0 {
            (Some("lint"), Some(format!("{left} sites left")))
        } else if let Some(bad) = attrs.problem {
            (Some("attributes"), Some(bad))
        } else {
            (None, None)
        };
        c.pass = step.is_none();
        c.failed = step.map(str::to_string);
        c.detail = detail;
        c.seconds = start.elapsed().as_secs();
        out.insert(p.id.clone(), c);
    }
    Ok(out)
}

struct Attrs {
    expects: usize,
    problem: Option<String>,
}

/// The lint attributes the diff adds to `files`: each must be an `expect`
/// with a `reason`, and none at module or crate level.
fn added_attributes(wt: &Path, files: &[String], lint: &str) -> Result<Attrs> {
    let mut args = vec!["diff", "-U0", "HEAD", "--"];
    args.extend(files.iter().map(String::as_str));
    let diff = git_out(wt, &args)?;
    let added: Vec<&str> = diff
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .collect();
    let needle = format!("clippy::{lint}");
    let mut expects = 0;
    let mut problem = None;
    let mut reasons = 0;
    for (i, l) in added.iter().enumerate() {
        if l.contains(&needle) {
            // The attribute's opening may be this line or a line or two up.
            let window: String = added[i.saturating_sub(2)..=i].join("\n");
            if window.contains("allow(") && !window.contains("expect(") {
                problem = Some(format!("an allow, not an expect: {}", l.trim()));
            } else if window.contains("#![") {
                problem = Some(format!("a module- or crate-level attribute: {}", l.trim()));
            }
            expects += 1;
        }
        if l.contains("reason") {
            reasons += 1;
        }
    }
    if problem.is_none() && reasons < expects {
        problem = Some(format!("{expects} lint attributes, {reasons} reasons"));
    }
    Ok(Attrs { expects, problem })
}

fn changed_files(wt: &Path) -> Result<Vec<String>> {
    let out = git_out(wt, &["status", "--porcelain", "--untracked-files=all"])?;
    Ok(out
        .lines()
        .filter_map(|l| l.get(3..))
        .map(|p| {
            p.rsplit(" -> ")
                .next()
                .unwrap_or(p)
                .trim_matches('"')
                .to_string()
        })
        .filter(|p| !p.starts_with("target/"))
        .collect())
}

fn tail_err(out: &std::process::Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    let errors: Vec<&str> = err
        .lines()
        .filter(|l| {
            l.starts_with("error") || l.starts_with("warning:") || l.trim_start().starts_with("-->")
        })
        .take(12)
        .collect();
    if errors.is_empty() {
        util::tail(&err, 12)
    } else {
        errors.join("\n")
    }
}

/// The tests nextest reports failed or timed out, as `crate::binary name`.
fn failing_test_names(out: &std::process::Output) -> BTreeSet<String> {
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("FAIL [") || l.starts_with("TIMEOUT ["))
        .filter_map(|l| l.split_once(") ").map(|(_, name)| name.trim().to_string()))
        .collect()
}

/// The tests of `krate` that fail on the untouched base checkout, with the
/// seed target: run once a crate and kept in `<run>/baseline/<crate>.txt`.
fn baseline_failures(plan: &Plan, krate: &str) -> Result<BTreeSet<String>> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dirs = Dirs::new(plan);
    let path = dirs.root.join("baseline").join(format!("{krate}.txt"));
    if let Ok(text) = std::fs::read_to_string(&path) {
        return Ok(text.lines().map(str::to_string).collect());
    }
    let out = cargo(
        &dirs.base(),
        &dirs.seed(),
        &["nextest", "run", "-p", krate, "--no-fail-fast"],
    )?;
    let failed = failing_test_names(&out);
    std::fs::create_dir_all(path.parent().context("baseline dir")?)?;
    let mut text = failed.iter().cloned().collect::<Vec<_>>().join("\n");
    text.push('\n');
    std::fs::write(&path, text.trim_start())?;
    Ok(failed)
}

fn failing_tests(out: &std::process::Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    let fails: Vec<&str> = err
        .lines()
        .filter(|l| l.trim_start().starts_with("FAIL ["))
        .take(10)
        .collect();
    if fails.is_empty() {
        util::tail(&err, 12)
    } else {
        fails.join("\n")
    }
}

// ---------------------------------------------------------------- arms

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Row {
    pub arm: String,
    pub model: String,
    pub piece: String,
    pub krate: String,
    pub files: Vec<String>,
    pub sites: usize,
    pub session: Option<SessionRow>,
    pub check: Option<Check>,
    pub commit: Option<String>,
    /// Why the piece wasn't run: `arm_total` when the arm's limit was hit
    /// before it started.
    pub skipped: Option<String>,
    /// Set when `swarm check --record` replaced the checker's first result:
    /// what that result was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rechecked: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SessionRow {
    pub usage: Usage,
    pub usd: f64,
    pub wall_secs: u64,
    pub exit: Option<i32>,
    pub stopped: Option<String>,
    pub turn_status: Option<String>,
    pub error: Option<String>,
}

impl From<Session> for SessionRow {
    fn from(s: Session) -> Self {
        SessionRow {
            usage: s.usage,
            usd: s.usd,
            wall_secs: s.wall_secs,
            exit: s.exit,
            stopped: s.stopped,
            turn_status: s.turn_status,
            error: s.error,
        }
    }
}

fn read_rows(path: &Path) -> Result<Vec<Row>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    std::fs::read_to_string(path)?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).context("results row"))
        .collect()
}

fn load_state(dirs: &Dirs) -> Result<(Prepared, Vec<Piece>)> {
    let prepared: Prepared = serde_json::from_str(
        &std::fs::read_to_string(dirs.prepared()).context("run `swarm prepare` first")?,
    )?;
    let pieces: Vec<Piece> = serde_json::from_str(&std::fs::read_to_string(dirs.pieces())?)?;
    Ok((prepared, pieces))
}

fn keystore_keys(keystore: &Path) -> Result<BTreeMap<String, String>> {
    let keys = keys::keys_for_child(keystore)?;
    for (name, value) in &keys {
        if keys::looks_wrong(name, value) {
            bail!("the keystore's {name} doesn't look like a key");
        }
    }
    Ok(keys)
}

/// A fresh worktree at the base with a clone of the seed target.
fn checkout(koda_repo: &Path, dirs: &Dirs, sha: &str, wt: &Path) -> Result<()> {
    if wt.exists() {
        let _ = git(koda_repo, &["worktree", "remove", "--force"], Some(wt), &[]);
        let _ = std::fs::remove_dir_all(wt);
    }
    git(
        koda_repo,
        &["worktree", "add", "--detach"],
        Some(wt),
        &[sha],
    )?;
    project::seed_target(&dirs.seed(), &wt.join("target"))
}

pub fn run_arm(
    plan: &Plan,
    arm_name: &str,
    koda_repo: &Path,
    keystore: &Path,
    only: &[String],
) -> Result<()> {
    let arm = plan
        .arms
        .get(arm_name)
        .with_context(|| format!("no arm {arm_name}"))?;
    if arm.control_of.is_some() {
        return run_control(plan, arm_name, koda_repo, keystore);
    }
    let dirs = Dirs::new(plan);
    let (prepared, pieces) = load_state(&dirs)?;
    let done: BTreeSet<String> = read_rows(&dirs.results(arm_name))?
        .into_iter()
        .filter(|r| r.session.is_some())
        .map(|r| r.piece)
        .collect();
    let mut queue: Vec<Piece> = pieces
        .into_iter()
        .filter(|p| only.is_empty() || only.contains(&p.id))
        .filter(|p| !done.contains(&p.id))
        .collect();
    if let Some(of) = &arm.rerun_failed_of {
        let passed: BTreeSet<String> = read_rows(&dirs.results(of))?
            .into_iter()
            .filter(|r| r.check.as_ref().is_some_and(|c| c.pass))
            .map(|r| r.piece)
            .collect();
        queue.retain(|p| !passed.contains(&p.id));
    }
    eprintln!(
        "arm {arm_name}: {} pieces on {} with {} workers",
        queue.len(),
        arm.model,
        arm.workers
    );
    let keys = if arm.base_url.is_some() {
        BTreeMap::new()
    } else {
        keystore_keys(keystore)?
    };
    let queue = Mutex::new(queue.into_iter().collect::<std::collections::VecDeque<_>>());
    let spent = Mutex::new(0.0f64);
    let halt = AtomicBool::new(false);
    let rows = Mutex::new(File::options().create(true).append(true).open({
        std::fs::create_dir_all(dirs.arm(arm_name))?;
        dirs.results(arm_name)
    })?);
    std::thread::scope(|s| {
        for _ in 0..arm.workers.max(1) {
            s.spawn(|| -> Result<()> {
                loop {
                    let Some(p) = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
                    else {
                        return Ok(());
                    };
                    let mut row = Row {
                        arm: arm_name.to_string(),
                        model: arm.model.clone(),
                        piece: p.id.clone(),
                        krate: p.krate.clone(),
                        files: p.files.clone(),
                        sites: p.sites.len(),
                        session: None,
                        check: None,
                        commit: None,
                        skipped: None,
                        rechecked: None,
                    };
                    if *spent.lock().unwrap_or_else(|e| e.into_inner()) >= arm.total_usd {
                        halt.store(true, Ordering::SeqCst);
                        row.skipped = Some("arm_total".into());
                    } else {
                        let result = one_piece(
                            plan, arm, &dirs, &prepared, koda_repo, &keys, &p, arm_name, &halt,
                            &spent,
                        );
                        match result {
                            Ok((session, check, commit)) => {
                                row.session = Some(session.into());
                                row.check = Some(check);
                                row.commit = commit;
                            }
                            Err(e) => row.skipped = Some(format!("driver error: {e:#}")),
                        }
                        if *spent.lock().unwrap_or_else(|e| e.into_inner()) >= arm.total_usd {
                            halt.store(true, Ordering::SeqCst);
                        }
                    }
                    let line = serde_json::to_string(&row)?;
                    eprintln!("{}", brief(&row));
                    writeln!(rows.lock().unwrap_or_else(|e| e.into_inner()), "{line}")?;
                }
            });
        }
    });
    eprintln!(
        "arm {arm_name}: ${:.2} spent",
        *spent.lock().unwrap_or_else(|e| e.into_inner())
    );
    report(plan)
}

#[allow(clippy::too_many_arguments)]
fn one_piece(
    plan: &Plan,
    arm: &Arm,
    dirs: &Dirs,
    prepared: &Prepared,
    koda_repo: &Path,
    keys: &BTreeMap<String, String>,
    p: &Piece,
    arm_name: &str,
    halt: &AtomicBool,
    spent: &Mutex<f64>,
) -> Result<(Session, Check, Option<String>)> {
    let here = dirs.arm(arm_name).join(&p.id);
    let wt = here.join("wt");
    std::fs::create_dir_all(&here)?;
    checkout(koda_repo, dirs, &prepared.base_sha, &wt)?;
    let config = here.join("config");
    let _ = std::fs::remove_dir_all(&config);
    let session = exec(
        &Launch {
            bin: &prepared.koda_bin,
            arm,
            plan,
            keys,
            project: &wt,
            config: &config,
            out: &here,
            prompt: worker_prompt(plan, p),
            usd_limit: arm.piece_usd,
            minutes: arm.piece_minutes,
            turn_token_budget: arm.turn_token_budget,
            resume: None,
            stem: "transcript".into(),
        },
        halt,
        spent,
    )?;
    let mut checks = check(plan, &wt, &[p], &here.join("check.log"))?;
    let check = checks.remove(&p.id).unwrap_or_default();
    let commit = if check.pass {
        Some(commit_piece(plan, &wt, p, &arm.model, arm_name)?)
    } else {
        None
    };
    Ok((session, check, commit))
}

/// Commit a passing piece in its checkout; returns the commit.
fn commit_piece(plan: &Plan, wt: &Path, p: &Piece, model: &str, arm: &str) -> Result<String> {
    let mut add = vec!["add", "--"];
    add.extend(p.files.iter().map(String::as_str));
    git_out(wt, &add)?;
    let msg = format!(
        "{lint}: {files}\n\n{n} sites; fixed by koda on {model} ({arm}, piece {id}).",
        lint = plan.lint,
        files = p.files.join(", "),
        n = p.sites.len(),
        id = p.id,
    );
    git_out(wt, &["commit", "-q", "-m", &msg])?;
    Ok(git_out(wt, &["rev-parse", "HEAD"])?.trim().to_string())
}

fn run_control(plan: &Plan, arm_name: &str, koda_repo: &Path, keystore: &Path) -> Result<()> {
    let arm = &plan.arms[arm_name];
    let of = arm.control_of.as_deref().unwrap_or_default();
    let dirs = Dirs::new(plan);
    let (prepared, pieces) = load_state(&dirs)?;
    let theirs = read_rows(&dirs.results(of))?;
    let mut matched = Usage::default();
    let mut usd = 0.0;
    for r in theirs.iter().filter_map(|r| r.session.as_ref()) {
        matched.add(&r.usage);
        usd += r.usd;
    }
    if usd <= 0.0 && arm.base_url.is_none() {
        bail!("arm {of} has spent nothing yet; run it first");
    }
    let usd_limit = if arm.base_url.is_some() {
        arm.total_usd
    } else {
        usd.min(arm.total_usd)
    };
    let budget = arm
        .turn_token_budget
        .unwrap_or_else(|| matched.budget_tokens().max(20_000));
    eprintln!(
        "control {arm_name}: {} pieces, ${usd_limit:.2} (arm {of} spent ${usd:.2}), turn_token_budget {budget}",
        pieces.len()
    );
    let keys = if arm.base_url.is_some() {
        BTreeMap::new()
    } else {
        keystore_keys(keystore)?
    };
    let here = dirs.arm(arm_name).join("session");
    let wt = here.join("wt");
    std::fs::create_dir_all(&here)?;
    checkout(koda_repo, &dirs, &prepared.base_sha, &wt)?;
    let config = here.join("config");
    let _ = std::fs::remove_dir_all(&config);
    let spent = Mutex::new(0.0);
    // The full list, outside the project, for the turns after the first: a
    // long session can lose its first prompt's list to compaction (the
    // first control run asked for it again after two compactions).
    let list = here.join("pieces.md");
    std::fs::write(&list, control_prompt(plan, &pieces))?;
    let mut session = Session::default();
    let mut turns = Vec::new();
    let mut left = usize::MAX;
    let start = Instant::now();
    for turn in 1..=CONTROL_TURNS {
        let prompt = if turn == 1 {
            control_prompt(plan, &pieces)
        } else {
            format!(
                "Continue with the pieces that aren't done yet, in order, until every site is \
                 handled. The full list and the rules are in {} (outside the project: read it, \
                 don't copy it); `cargo clippy --workspace --lib --bins -- -W clippy::{}` shows \
                 what is left. Don't stop to ask; nobody can answer until you are done.",
                list.display(),
                plan.lint
            )
        };
        let used = session.usage.budget_tokens();
        let s = exec(
            &Launch {
                bin: &prepared.koda_bin,
                arm,
                plan,
                keys: &keys,
                project: &wt,
                config: &config,
                out: &here,
                prompt,
                usd_limit,
                minutes: arm
                    .piece_minutes
                    .saturating_sub(start.elapsed().as_secs() / 60),
                turn_token_budget: Some(budget.saturating_sub(used).max(20_000)),
                resume: session.session_id.clone().filter(|_| turn > 1),
                stem: if turn == 1 {
                    "transcript".into()
                } else {
                    format!("transcript-{turn}")
                },
            },
            &AtomicBool::new(false),
            &spent,
        )?;
        let now_left = lint_left(plan, &wt, &pieces)?;
        turns.push(json!({"turn": turn, "usd": s.usd, "calls": s.usage.calls,
            "wall_secs": s.wall_secs, "stopped": s.stopped, "turn_status": s.turn_status,
            "sites_left": now_left}));
        eprintln!(
            "control turn {turn}: ${:.3} cumulative, {now_left} sites left",
            s.usd
        );
        let id = s.session_id.clone().or(session.session_id.take());
        let wall = session.wall_secs + s.wall_secs;
        session = Session {
            wall_secs: wall,
            session_id: id,
            ..s
        };
        let stalled = now_left >= left;
        left = now_left;
        if left == 0
            || session.stopped.is_some()
            || session.usd >= usd_limit
            || session.session_id.is_none()
            || stalled
        {
            break;
        }
    }
    std::fs::write(
        here.join("turns.json"),
        serde_json::to_string_pretty(&turns)?,
    )?;
    let refs: Vec<&Piece> = pieces.iter().collect();
    let checks = check(plan, &wt, &refs, &here.join("check.log"))?;
    let changed = changed_files(&wt)?;
    let in_pieces: BTreeSet<&String> = pieces.iter().flat_map(|p| &p.files).collect();
    let outside: Vec<String> = changed
        .into_iter()
        .filter(|f| !in_pieces.contains(f))
        .collect();
    std::fs::create_dir_all(dirs.arm(arm_name))?;
    let mut rows = File::create(dirs.results(arm_name))?;
    for (i, p) in pieces.iter().enumerate() {
        let mut check = checks.get(&p.id).cloned().unwrap_or_default();
        if !outside.is_empty() && check.pass {
            check.pass = false;
            check.failed = Some("scope".into());
            check.detail = Some(outside.join(", "));
        }
        let row = Row {
            arm: arm_name.to_string(),
            model: arm.model.clone(),
            piece: p.id.clone(),
            krate: p.krate.clone(),
            files: p.files.clone(),
            sites: p.sites.len(),
            // The session is one; it is on the first row only.
            session: (i == 0).then(|| session.clone().into()),
            check: Some(check),
            commit: None,
            skipped: None,
            rechecked: None,
        };
        eprintln!("{}", brief(&row));
        writeln!(rows, "{}", serde_json::to_string(&row)?)?;
    }
    report(plan)
}

/// Run the checker again on a piece's checkout as it stands, and print
/// the result; nothing is recorded or committed. For a checkout fixed by
/// hand, or to see why a piece failed.
///
/// With `record`, the piece's row takes the new result, with what the first
/// result was in `rechecked`, and a pass is committed as a worker's would
/// be: for a failure the checker caused, not the worker.
pub fn recheck(plan: &Plan, arm: &str, piece: &str, record: bool) -> Result<()> {
    let dirs = Dirs::new(plan);
    let (_, pieces) = load_state(&dirs)?;
    let p = pieces
        .iter()
        .find(|p| p.id == piece)
        .with_context(|| format!("no piece {piece}"))?;
    let here = dirs.arm(arm).join(piece);
    let wt = here.join("wt");
    let mut checks = check(plan, &wt, &[p], &here.join("recheck.log"))?;
    let check = checks.remove(piece).unwrap_or_default();
    println!("{}", serde_json::to_string_pretty(&check)?);
    if !record {
        return Ok(());
    }
    let mut rows = read_rows(&dirs.results(arm))?;
    let row = rows
        .iter_mut()
        .find(|r| r.piece == piece && r.session.is_some())
        .with_context(|| format!("arm {arm} has no row for {piece}"))?;
    if check.pass && row.commit.is_none() {
        row.commit = Some(commit_piece(plan, &wt, p, &row.model, arm)?);
    }
    row.rechecked = row.check.clone().map(|c| {
        format!(
            "was {}: {}",
            c.failed.unwrap_or_default(),
            c.detail.unwrap_or_default().trim()
        )
    });
    row.check = Some(check);
    let mut text = String::new();
    for r in &rows {
        text.push_str(&serde_json::to_string(r)?);
        text.push('\n');
    }
    std::fs::write(dirs.results(arm), text)?;
    report(plan)
}

/// At most this many turns of the control session: the first, then a
/// "continue" each time a turn ends with sites left and money to spend.
const CONTROL_TURNS: usize = 8;

/// The lint's sites left in the pieces' files of `wt`, production code.
fn lint_left(plan: &Plan, wt: &Path, pieces: &[Piece]) -> Result<usize> {
    let lint_flag = format!("clippy::{}", plan.lint);
    let out = cargo(
        wt,
        &wt.join("target"),
        &[
            "clippy",
            "--workspace",
            "--lib",
            "--bins",
            "--message-format=json",
            "--",
            "-W",
            &lint_flag,
        ],
    )?;
    let files: BTreeSet<&String> = pieces.iter().flat_map(|p| &p.files).collect();
    Ok(
        lint_sites(&String::from_utf8_lossy(&out.stdout), &lint_flag)
            .iter()
            .filter(|s| files.contains(&s.file))
            .count(),
    )
}

// ---------------------------------------------------------------- merge

pub fn merge(plan: &Plan, arms: &[String], branch: &str) -> Result<()> {
    let dirs = Dirs::new(plan);
    let (prepared, _) = load_state(&dirs)?;
    // A checkout of its own: the base checkout stays at the base, where
    // the checker's baseline runs.
    let base = dirs.root.join("merge");
    if !base.exists() {
        git(
            &dirs.base(),
            &["worktree", "add", "--detach"],
            Some(&base),
            &[&prepared.base_sha],
        )?;
    }
    git_out(&base, &["switch", "-C", branch, &prepared.base_sha])?;
    let mut log = Vec::new();
    let mut taken = BTreeSet::new();
    for arm in arms {
        for r in read_rows(&dirs.results(arm))? {
            let Some(commit) = r.commit.as_deref() else {
                continue;
            };
            if !taken.insert(r.piece.clone()) {
                continue;
            }
            let ok = Command::new("git")
                .arg("-C")
                .arg(&base)
                .args(["cherry-pick", "--allow-empty", commit])
                .output()?;
            if ok.status.success() {
                log.push(json!({"piece": r.piece, "arm": arm, "commit": commit, "merged": true}));
            } else {
                let _ = git_out(&base, &["cherry-pick", "--abort"]);
                log.push(
                    json!({"piece": r.piece, "arm": arm, "commit": commit, "merged": false,
                    "conflict": util::tail(&String::from_utf8_lossy(&ok.stderr), 6)}),
                );
            }
        }
    }
    let path = dirs.root.join("merge.json");
    std::fs::write(&path, serde_json::to_string_pretty(&log)?)?;
    let merged = log.iter().filter(|e| e["merged"] == true).count();
    eprintln!(
        "{branch}: {merged} pieces merged, {} conflicts; {}",
        log.len() - merged,
        path.display()
    );
    Ok(())
}

// ---------------------------------------------------------------- report

fn brief(r: &Row) -> String {
    let s = r.session.as_ref();
    let c = r.check.as_ref();
    format!(
        "{} {} {:<14} sites {:>2} | {}{} | fixed {} expect {} left {} | ${:.3} {} calls {}s{}{}",
        r.arm,
        r.piece,
        r.krate,
        r.sites,
        match (c, &r.skipped) {
            (Some(c), _) if c.pass => "PASS".to_string(),
            (Some(c), _) => format!("FAIL {}", c.failed.as_deref().unwrap_or("?")),
            (None, Some(why)) => format!("SKIP {why}"),
            _ => "-".into(),
        },
        if r.rechecked.is_some() {
            " (rechecked)"
        } else {
            ""
        },
        c.map_or(0, |c| c.sites_fixed),
        c.map_or(0, |c| c.sites_expected),
        c.map_or(0, |c| c.sites_left),
        s.map_or(0.0, |s| s.usd),
        s.map_or(0, |s| s.usage.calls),
        s.map_or(0, |s| s.wall_secs),
        s.and_then(|s| s.stopped.as_ref())
            .map(|w| format!(" stopped:{w}"))
            .unwrap_or_default(),
        c.and_then(|c| c.detail.as_ref())
            .map(|d| format!(" | {}", d.lines().next().unwrap_or_default()))
            .unwrap_or_default(),
    )
}

pub fn report(plan: &Plan) -> Result<()> {
    let dirs = Dirs::new(plan);
    let mut md = format!("# Swarm {}: `clippy::{}`\n\n", plan.name, plan.lint);
    md.push_str("| Arm | Model | Pieces run | Passed | Sites | Fixed | Expect | Left | Calls | Uncached | Cache read | Cache write | Output | Dollars | Worker-min | Stopped |\n");
    md.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for (name, arm) in &plan.arms {
        let rows = read_rows(&dirs.results(name))?;
        if rows.is_empty() {
            continue;
        }
        let mut u = Usage::default();
        let (mut usd, mut secs, mut stopped) = (0.0, 0, 0);
        for s in rows.iter().filter_map(|r| r.session.as_ref()) {
            u.add(&s.usage);
            usd += s.usd;
            secs += s.wall_secs;
            stopped += usize::from(s.stopped.is_some());
        }
        let checked: Vec<&Check> = rows.iter().filter_map(|r| r.check.as_ref()).collect();
        let passed: Vec<&Row> = rows
            .iter()
            .filter(|r| r.check.as_ref().is_some_and(|c| c.pass))
            .collect();
        let sum = |f: fn(&Check) -> usize| checked.iter().map(|c| f(c)).sum::<usize>();
        md.push_str(&format!(
            "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | ${usd:.2} | {} | {stopped} |\n",
            arm.model,
            checked.len(),
            passed.len(),
            rows.iter().map(|r| r.sites).sum::<usize>(),
            sum(|c| c.sites_fixed),
            sum(|c| c.sites_expected),
            sum(|c| c.sites_left),
            u.calls,
            u.uncached(),
            u.cached,
            u.cache_write,
            u.output,
            secs / 60,
        ));
    }
    md.push_str("\n## Pieces\n\n```\n");
    for name in plan.arms.keys() {
        for r in read_rows(&dirs.results(name))? {
            md.push_str(&brief(&r));
            md.push('\n');
        }
    }
    md.push_str("```\n");
    let path = dirs.root.join("report.md");
    std::fs::write(&path, &md)?;
    println!("{md}");
    eprintln!("written to {}", path.display());
    Ok(())
}

// ---------------------------------------------------------------- helpers

/// The temporary folder workers and the checker get: short enough for a
/// unix socket path, and one koda's sandbox lets commands write.
const SHORT_TMP: &str = "/tmp";

fn cargo(dir: &Path, target: &Path, args: &[&str]) -> Result<std::process::Output> {
    Command::new("cargo")
        .args(args)
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", target)
        .env_remove("RUSTFLAGS")
        .env_remove("RUSTUP_TOOLCHAIN")
        .env("TMPDIR", SHORT_TMP)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("cargo {}", args.join(" ")))
}

fn git(repo: &Path, head: &[&str], path: Option<&Path>, tail: &[&str]) -> Result<()> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo).args(head);
    if let Some(p) = path {
        cmd.arg(p);
    }
    let out = cmd.args(tail).output()?;
    if !out.status.success() {
        bail!(
            "git {head:?} {path:?} {tail:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

fn git_out(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output()?;
    if !out.status.success() {
        bail!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(file: &str, line: u64) -> Site {
        Site {
            file: file.into(),
            line,
            col: 1,
            text: String::new(),
        }
    }

    #[test]
    fn pieces_keep_files_whole_and_crates_apart() {
        let mut sites = Vec::new();
        for i in 0..15 {
            sites.push(site("a/src/big.rs", i));
        }
        for (f, n) in [
            ("a/src/x.rs", 5),
            ("a/src/y.rs", 4),
            ("a/src/z.rs", 4),
            ("b/src/w.rs", 2),
        ] {
            for i in 0..n {
                sites.push(site(f, i));
            }
        }
        let pieces = cut(sites, 12);
        let shape: Vec<(String, Vec<String>, usize)> = pieces
            .iter()
            .map(|p| (p.krate.clone(), p.files.clone(), p.sites.len()))
            .collect();
        assert_eq!(
            shape,
            vec![
                ("a".into(), vec!["a/src/big.rs".into()], 15),
                (
                    "a".into(),
                    vec!["a/src/x.rs".into(), "a/src/y.rs".into()],
                    9
                ),
                ("a".into(), vec!["a/src/z.rs".into()], 4),
                ("b".into(), vec!["b/src/w.rs".into()], 2),
            ],
            "{shape:?}"
        );
        assert_eq!(pieces[0].id, "p01");
    }

    #[test]
    fn dollars_price_each_kind_of_token_once() {
        let p = Price {
            input: 0.10,
            cache_read: 0.01,
            cache_write: 0.125,
            output: 0.50,
        };
        let u = Usage {
            calls: 1,
            input: 1_000_000 + 2_000_000 + 400_000,
            cached: 2_000_000,
            cache_write: 400_000,
            output: 100_000,
        };
        // 1M uncached at 0.10, 2M read at 0.01, 0.4M written at 0.125, 0.1M out at 0.50.
        let want = 0.10 + 0.02 + 0.05 + 0.05;
        assert!((p.usd(&u) - want).abs() < 1e-9, "{}", p.usd(&u));
        assert_eq!(u.budget_tokens(), 1_400_000 + 100_000);
    }

    #[test]
    fn only_production_hits_of_the_lint_are_sites() {
        let msg = |file: &str, code: &str| {
            json!({"reason": "compiler-message", "message": {"code": {"code": code}, "spans": [
                {"is_primary": true, "file_name": file, "line_start": 3, "column_start": 9,
                 "text": [{"text": "  &s[..i]  "}]}]}})
            .to_string()
        };
        let out = [
            msg("koda-core/src/a.rs", "clippy::string_slice"),
            msg("koda-core/src/a.rs", "clippy::string_slice"),
            msg("koda-core/src/a.rs", "clippy::indexing_slicing"),
            msg("koda-test-utils/src/m.rs", "clippy::string_slice"),
            msg("koda-search/build.rs", "clippy::string_slice"),
        ]
        .join("\n");
        let sites = lint_sites(&out, "clippy::string_slice");
        assert_eq!(sites.len(), 1, "{sites:?}");
        assert_eq!(sites[0].text, "&s[..i]");
    }
}
