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
    /// At most this many `expect`s for the lint in one arm; past it the
    /// arm fails the `attributes` step in the report.
    #[serde(default)]
    pub expect_budget: Option<usize>,
    /// A model that splits the sites into pieces (`swarm plan`), in place
    /// of the driver's own cut by file.
    #[serde(default)]
    pub planner: Option<Planner>,
    /// Files that are owned copies of a peer's code (file -> upstream),
    /// kept as upstream has them so later syncs stay merges. Their sites
    /// get an `expect` instead of a split, outside `expect_budget`.
    #[serde(default)]
    pub owned_copies: BTreeMap<String, String>,
    pub arms: BTreeMap<String, Arm>,
}

/// The model that writes the plan: one read-only `koda exec`, its answer
/// held to [`PLAN_SCHEMA`] with `--output-schema`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planner {
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub base_url: Option<String>,
    pub price: Price,
    /// How many workers the plan is for, as the prompt tells it.
    pub workers: usize,
    pub usd: f64,
    pub minutes: u64,
}

impl Planner {
    /// The planner as an arm, for [`exec`].
    pub(crate) fn arm(&self) -> Arm {
        Arm {
            provider: self.provider.clone(),
            model: self.model.clone(),
            base_url: self.base_url.clone(),
            price: self.price,
            workers: 1,
            piece_usd: self.usd,
            piece_minutes: self.minutes,
            total_usd: self.usd,
            turn_token_budget: None,
            rerun_failed_of: None,
            control_of: None,
        }
    }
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

/// A run's folders: its records under `~/.cache/koda-swarm/<name>`, its
/// checkouts and builds under [`WORK_ROOT`]`/<name>`.
struct Dirs {
    root: PathBuf,
    work: PathBuf,
}

/// Where checkouts go: a short path. koda-sandbox's tests bind unix
/// sockets under the target folder, and past macOS's 104 bytes five of them
/// fail on untouched `main` (experiment 1: a checkout 6 characters longer
/// failed one more). Lost on a reboot, which a run's records aren't.
const WORK_ROOT: &str = "/tmp/ks";

impl Dirs {
    fn new(plan: &Plan) -> Dirs {
        Dirs {
            root: util::home()
                .join(".cache")
                .join("koda-swarm")
                .join(&plan.name),
            work: Path::new(WORK_ROOT).join(&plan.name),
        }
    }
    fn base(&self) -> PathBuf {
        self.work.join("base")
    }
    fn seed(&self) -> PathBuf {
        self.work.join("seed")
    }
    /// A worker's or session's checkout.
    fn checkout(&self, arm: &str, piece: &str) -> PathBuf {
        self.work.join(arm).join(piece)
    }
    fn pieces(&self) -> PathBuf {
        self.root.join("pieces.json")
    }
    fn sites(&self) -> PathBuf {
        self.root.join("sites.json")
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
    /// The function a `too_many_lines` hit is about, and its length in
    /// code lines as clippy counts them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<u64>,
}

impl Site {
    /// How a site is named in prompts and plans: `file:line`.
    fn key(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Piece {
    pub id: String,
    /// The piece's crate; a planned piece across crates names them all,
    /// joined with `+`.
    pub krate: String,
    pub files: Vec<String>,
    pub sites: Vec<Site>,
    /// What the planner tells this piece's worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Pieces this one starts after: its checkout gets their passing
    /// commits first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
}

impl Piece {
    fn crates(&self) -> BTreeSet<String> {
        self.files.iter().map(|f| crate_of(f)).collect()
    }
    /// The functions this piece is about, for the signature step.
    fn functions(&self) -> Vec<String> {
        self.sites
            .iter()
            .filter_map(|s| s.function.clone())
            .collect()
    }
}

fn crate_of(file: &str) -> String {
    file.split('/').next().unwrap_or_default().to_string()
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
    std::fs::create_dir_all(&dirs.work)?;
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
    std::fs::write(dirs.sites(), serde_json::to_string_pretty(&sites)?)?;
    // With a planner, the pieces come from `swarm plan`.
    let pieces = if plan.planner.is_some() {
        Vec::new()
    } else {
        let pieces = cut(sites.clone(), plan.max_sites);
        std::fs::write(dirs.pieces(), serde_json::to_string_pretty(&pieces)?)?;
        pieces
    };
    let prepared = Prepared {
        base_sha: built.sha,
        koda_bin: built.bin,
        seconds,
    };
    std::fs::write(dirs.prepared(), serde_json::to_string_pretty(&prepared)?)?;
    eprintln!(
        "prepared {}: {} sites, {} pieces{}; builds {:?}",
        dirs.root.display(),
        sites.len(),
        pieces.len(),
        if plan.planner.is_some() {
            " (run `swarm plan` for them)"
        } else {
            ""
        },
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
            let (function, lines) = if lint_flag == "clippy::too_many_lines" {
                (
                    fn_name(&text),
                    m["message"]["message"].as_str().and_then(line_count),
                )
            } else {
                (None, None)
            };
            sites.push(Site {
                file,
                line,
                col,
                text,
                function,
                lines,
            });
        }
    }
    sites
}

/// The function a signature line declares: `pub async fn run(` → `run`.
fn fn_name(sig: &str) -> Option<String> {
    let rest = sig.split("fn ").nth(1)?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// `this function has too many lines (418/100)` → 418.
fn line_count(message: &str) -> Option<u64> {
    let inner = message.rsplit_once('(')?.1;
    inner.split('/').next()?.parse().ok()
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
        notes: None,
        after: Vec::new(),
    }
}

// ---------------------------------------------------------------- prompt

/// The rules every worker, session or lead gets for the lint. `seeded`:
/// whether the checkout's `target/` already has the sandbox's worker.
fn rules(plan: &Plan, sites: usize, seeded: bool) -> String {
    let lint = &plan.lint;
    let fs_worker = if seeded {
        "The sandbox's `koda-fs-worker` is already built in target/.\n".to_string()
    } else {
        "Build the sandbox's worker once before running tests: \
         `cargo build -p koda-sandbox --bins` (without it 26 koda-core tests fail).\n"
            .to_string()
    };
    if lint == "too_many_lines" {
        let budget = plan
            .expect_budget
            .map(|b| format!(" The whole job allows at most {b} of them for its {sites} sites."))
            .unwrap_or_default();
        let owned = if plan.owned_copies.is_empty() {
            String::new()
        } else {
            let list: String = plan
                .owned_copies
                .iter()
                .map(|(f, up)| format!("  `{f}`: {up}\n"))
                .collect();
            format!(
                "- These files are owned copies of a peer's code, kept as upstream has them so \
                 later syncs stay merges:\n{list}\
                 Don't split, move or rewrite anything in them. Put \
                 `#[expect(clippy::too_many_lines, reason = \"owned copy of <upstream>; kept as \
                 upstream has it\")]` on each site in them instead; these don't count against \
                 the limit on `expect`s above.\n"
            )
        };
        return format!(
            "Rules for each `clippy::too_many_lines` site (a function over the limit of 100 code \
             lines):\n\
             - Bring the function under the limit by extracting helpers that each do one thing \
             and are named for what they do, so the function reads as a sequence of steps. Move \
             code rather than rewrite it; behaviour stays the same.\n\
             - Keep the function's name, parameters, return type and visibility, and every `pub` \
             item, as they are: no caller may change. New helpers are private, or `pub(crate)` / \
             `pub(super)` in a new submodule; add no `pub` item.\n\
             - New helpers stay under the limit too, and no other function may go over it.\n\
             - Cohesion over line count: when the function is a table or a flat dispatch that \
             splitting would make worse to read, keep it and put \
             `#[expect(clippy::too_many_lines, reason = \"...\")]` on that function, the reason \
             saying why. Never `allow`, never a module- or crate-level attribute.{budget}\n\
             {owned}\
             - Edit only the files listed. A new module file beside one of them, or in a folder \
             named after one, is allowed, with its `mod` line. Don't commit, and don't touch \
             Cargo.toml, clippy.toml or lint settings.\n\
             - Check before you finish, from the project root:\n\
               `cargo clippy -p CRATE --lib --bins -- -W clippy::too_many_lines` must show none \
             of your functions and no new hit;\n\
               `cargo clippy -p CRATE --all-targets -- -D warnings` must pass;\n\
               `cargo nextest run -p CRATE` must pass;\n\
               `cargo fmt --all`.\n\
             {fs_worker}"
        );
    }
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
         {fs_worker}"
    )
}

fn site_list(p: &Piece) -> String {
    sites_text(&p.sites)
}

fn sites_text(sites: &[Site]) -> String {
    let mut s = String::new();
    for site in sites {
        match (&site.function, site.lines) {
            (Some(f), Some(n)) => {
                s.push_str(&format!("- {}  `{f}`, {n} lines\n", site.key()));
            }
            _ => s.push_str(&format!(
                "- {}:{}:{}  `{}`\n",
                site.file, site.line, site.col, site.text
            )),
        }
    }
    s
}

fn worker_prompt(plan: &Plan, p: &Piece, all_sites: usize) -> String {
    let notes = p
        .notes
        .as_ref()
        .map(|n| format!("Notes from the plan for this piece: {n}\n\n"))
        .unwrap_or_default();
    let krate = if p.crates().len() == 1 {
        p.krate.clone()
    } else {
        "<the crate of the file>".to_string()
    };
    format!(
        "Fix the `clippy::{lint}` warnings at these sites in crate `{shown}` ({n} sites, files: \
         {files}). Line numbers are from the start; read around each site rather than whole \
         files.\n\n{sites}\n{notes}{rules}",
        lint = plan.lint,
        shown = p.krate,
        n = p.sites.len(),
        files = p.files.join(", "),
        sites = site_list(p),
        rules = rules(plan, all_sites, true).replace("CRATE", &krate),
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
    let n = pieces.iter().map(|p| p.sites.len()).sum();
    s.push_str(&rules(plan, n, true).replace("CRATE", "<crate of the piece>"));
    s
}

/// The task one Claude Code session, lead or team gets: every site, the
/// rules, and how its work is graded. The same text for each such arm.
pub fn task_text(plan: &Plan) -> Result<String> {
    let sites = load_sites(&Dirs::new(plan))?;
    Ok(format!(
        "Fix every `clippy::{lint}` warning in this repository's production code: {n} sites, \
         listed below with each function's length in code lines. Line numbers are from the \
         start; read around each site rather than whole files.\n\n{list}\n{rules}\n\
         When you are done, the work is graded as it stands in this checkout against commit \
         {base}: the rules above, the crate tests, and the full CI gate.\n",
        lint = plan.lint,
        n = sites.len(),
        list = sites_text(&sites),
        rules = rules(plan, sites.len(), false).replace("CRATE", "<the crate>"),
        base = plan.base,
    ))
}

// ---------------------------------------------------------------- plan

/// What the planner's last reply must be (`--output-schema`).
const PLAN_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["rationale", "pieces"],
  "properties": {
    "rationale": {"type": "string"},
    "pieces": {
      "type": "array",
      "minItems": 1,
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "sites", "files", "notes", "after"],
        "properties": {
          "id": {"type": "string"},
          "sites": {"type": "array", "items": {"type": "string"}},
          "files": {"type": "array", "items": {"type": "string"}},
          "notes": {"type": "string"},
          "after": {"type": "array", "items": {"type": "string"}}
        }
      }
    }
  }
}"#;

fn planner_prompt(plan: &Plan, planner: &Planner, sites: &[Site]) -> String {
    format!(
        "Plan the work below for {w} workers who run at the same time. Each worker has its own \
         checkout of this repository and sees only its own piece and its notes; they can't talk \
         to each other. Read and search the code as much as you need; don't edit anything.\n\n\
         Answer with only a JSON object:\n\
         - `pieces`: each with an `id`; the `sites` it covers, written exactly as listed below \
         (`file:line`); the `files` its worker may edit; `notes` for its worker (what to watch \
         for, conventions to share with other pieces, which sites deserve an `expect`); and \
         `after`, the ids of pieces whose passing work is applied to this piece's checkout \
         before it starts. `after` makes a piece wait, so use it only where a piece needs \
         another's result. Two pieces that edit the same file without `after` between them may \
         conflict when their work is merged, and the later one is then lost.\n\
         - Every site in exactly one piece.\n\
         - `rationale`: how you split the work and why.\n\n\
         The job: fix every `clippy::{lint}` site in production code, {n} sites, listed with \
         each function's length in code lines:\n\n{list}\n\
         The rules every worker gets:\n\n{rules}",
        w = planner.workers,
        lint = plan.lint,
        n = sites.len(),
        list = sites_text(sites),
        rules = rules(plan, sites.len(), true).replace("CRATE", "<the crate>"),
    )
}

/// Run the planner and write `pieces.json` from its answer.
pub fn plan_pieces(plan: &Plan, koda_repo: &Path, keystore: &Path) -> Result<()> {
    let planner = plan
        .planner
        .as_ref()
        .context("the run file has no [planner]")?;
    let dirs = Dirs::new(plan);
    let prepared = load_prepared(&dirs)?;
    let sites = load_sites(&dirs)?;
    let here = dirs.root.join("planner");
    let wt = dirs.checkout("planner", "wt");
    std::fs::create_dir_all(&here)?;
    checkout(koda_repo, &dirs, &prepared.base_sha, &wt, &[])?;
    let schema = here.join("plan.schema.json");
    std::fs::write(&schema, PLAN_SCHEMA)?;
    let arm = planner.arm();
    let keys = if arm.base_url.is_some() {
        BTreeMap::new()
    } else {
        keystore_keys(keystore)?
    };
    let config = here.join("config");
    let _ = std::fs::remove_dir_all(&config);
    let session = exec(
        &Launch {
            bin: &prepared.koda_bin,
            arm: &arm,
            max_context_tokens: plan.max_context_tokens,
            keys: &keys,
            project: &wt,
            config: &config,
            out: &here,
            prompt: planner_prompt(plan, planner, &sites),
            usd_limit: planner.usd,
            minutes: planner.minutes,
            turn_token_budget: None,
            resume: None,
            stem: "transcript".into(),
            mode: "plan",
            output_schema: Some(schema),
        },
        &AtomicBool::new(false),
        &Mutex::new(0.0),
    )?;
    std::fs::write(
        here.join("session.json"),
        serde_json::to_string_pretty(&session)?,
    )?;
    eprintln!(
        "planner {}: ${:.3}, {} calls, {}s{}",
        planner.model,
        session.usd,
        session.usage.calls,
        session.wall_secs,
        session
            .stopped
            .as_ref()
            .map(|s| format!(", stopped: {s}"))
            .unwrap_or_default()
    );
    let reply = session
        .response
        .clone()
        .filter(|r| !r.trim().is_empty())
        .with_context(|| {
            format!(
                "the planner gave no answer ({})",
                session.error.clone().unwrap_or_default()
            )
        })?;
    let value: Value = serde_json::from_str(unfence(&reply)).context("the planner's answer")?;
    std::fs::write(
        dirs.root.join("plan.json"),
        serde_json::to_string_pretty(&value)?,
    )?;
    let pieces = pieces_from_plan(&sites, &value)?;
    std::fs::write(dirs.pieces(), serde_json::to_string_pretty(&pieces)?)?;
    eprintln!(
        "{} pieces, {} with `after`; {}",
        pieces.len(),
        pieces.iter().filter(|p| !p.after.is_empty()).count(),
        dirs.pieces().display()
    );
    Ok(())
}

/// A reply inside a ```json fence, unwrapped.
pub(crate) fn unfence(s: &str) -> &str {
    let s = s.trim();
    let Some(rest) = s.strip_prefix("```") else {
        return s;
    };
    let rest = rest.split_once('\n').map_or("", |(_, r)| r);
    rest.strip_suffix("```").unwrap_or(rest).trim()
}

/// The pieces a planner's answer describes, checked: ids unique, every
/// site in exactly one piece, `after` naming pieces that exist, no cycle.
/// A piece's files include its sites' files.
fn pieces_from_plan(sites: &[Site], plan: &Value) -> Result<Vec<Piece>> {
    let by_key: BTreeMap<String, &Site> = sites.iter().map(|s| (s.key(), s)).collect();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut pieces = Vec::new();
    for v in plan["pieces"].as_array().context("no `pieces`")? {
        let id = v["id"].as_str().unwrap_or_default().trim().to_string();
        if id.is_empty() || pieces.iter().any(|p: &Piece| p.id == id) {
            bail!("piece id {id:?} is empty or used twice");
        }
        let strings = |k: &str| -> Vec<String> {
            v[k].as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut piece_sites = Vec::new();
        for key in strings("sites") {
            let site = by_key
                .get(&key)
                .with_context(|| format!("piece {id}: {key} isn't one of the sites"))?;
            if let Some(other) = seen.insert(key.clone(), id.clone()) {
                bail!("{key} is in pieces {other} and {id}");
            }
            piece_sites.push((*site).clone());
        }
        let mut files: BTreeSet<String> = strings("files").into_iter().collect();
        files.extend(piece_sites.iter().map(|s| s.file.clone()));
        let files: Vec<String> = files.into_iter().collect();
        let crates: BTreeSet<String> = files.iter().map(|f| crate_of(f)).collect();
        let notes = v["notes"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        pieces.push(Piece {
            id,
            krate: crates.into_iter().collect::<Vec<_>>().join("+"),
            files,
            sites: piece_sites,
            notes,
            after: strings("after"),
        });
    }
    let missing: Vec<String> = by_key
        .keys()
        .filter(|k| !seen.contains_key(*k))
        .cloned()
        .collect();
    if !missing.is_empty() {
        bail!("sites in no piece: {}", missing.join(", "));
    }
    let ids: BTreeSet<&String> = pieces.iter().map(|p| &p.id).collect();
    for p in &pieces {
        if let Some(a) = p.after.iter().find(|a| !ids.contains(a) || **a == p.id) {
            bail!("piece {} starts after {a}, which isn't another piece", p.id);
        }
    }
    // No cycle: take pieces whose `after` are all taken until none is left.
    let mut taken: BTreeSet<&String> = BTreeSet::new();
    while taken.len() < pieces.len() {
        let before = taken.len();
        for p in &pieces {
            if !taken.contains(&p.id) && p.after.iter().all(|a| taken.contains(a)) {
                taken.insert(&p.id);
            }
        }
        if taken.len() == before {
            bail!("the pieces' `after` lists form a cycle");
        }
    }
    Ok(pieces)
}

/// Grade a checkout from outside the driver (a Claude Code arm's clone)
/// against the base: the same checker, one piece a file, and the whole
/// change in scope of every site's file. With `record`, the result is this
/// arm's rows; otherwise it's only printed.
pub fn grade(plan: &Plan, arm_name: &str, dir: &Path, record: bool) -> Result<()> {
    let dirs = Dirs::new(plan);
    let prepared = load_prepared(&dirs)?;
    let sites = load_sites(&dirs)?;
    let mut by_file: BTreeMap<String, Vec<Site>> = BTreeMap::new();
    for s in &sites {
        by_file.entry(s.file.clone()).or_default().push(s.clone());
    }
    let pieces: Vec<Piece> = by_file
        .into_iter()
        .enumerate()
        .map(|(i, (file, sites))| {
            let mut p = piece(&crate_of(&file), vec![(file, sites)]);
            p.id = format!("f{:02}", i + 1);
            p
        })
        .collect();
    let target = dir.join("target");
    if !target.exists() {
        project::seed_target(&dirs.seed(), &target)?;
    }
    let out = dirs.arm(arm_name);
    std::fs::create_dir_all(&out)?;
    let refs: Vec<&Piece> = pieces.iter().collect();
    let checks = check(
        plan,
        dir,
        &refs,
        &out.join("grade.log"),
        &prepared.base_sha,
        &sites,
    )?;
    let changed = changed_files(dir, &prepared.base_sha)?;
    let files: Vec<String> = pieces.iter().flat_map(|p| p.files.clone()).collect();
    let outside = out_of_scope(&changed, &files, dir, &prepared.base_sha)?;
    let mut rows = Vec::new();
    for p in &pieces {
        let mut check = checks.get(&p.id).cloned().unwrap_or_default();
        if !outside.is_empty() && check.pass {
            check.pass = false;
            check.failed = Some("scope".into());
            check.detail = Some(outside.join(", "));
        }
        rows.push(Row {
            arm: arm_name.to_string(),
            model: "claude-code".into(),
            piece: p.id.clone(),
            krate: p.krate.clone(),
            files: p.files.clone(),
            sites: p.sites.len(),
            session: None,
            check: Some(check),
            commit: None,
            skipped: None,
            rechecked: None,
            after_applied: Vec::new(),
        });
    }
    for r in &rows {
        println!("{}", brief(r));
    }
    let expects: usize = rows
        .iter()
        .filter_map(|r| r.check.as_ref())
        .map(|c| c.expect_attrs)
        .sum();
    println!(
        "{arm_name}: {} of {} files pass; {expects} expects{}; out of scope: {}",
        rows.iter()
            .filter(|r| r.check.as_ref().is_some_and(|c| c.pass))
            .count(),
        rows.len(),
        plan.expect_budget
            .map(|b| format!(" (budget {b})"))
            .unwrap_or_default(),
        if outside.is_empty() {
            "none".to_string()
        } else {
            outside.join(", ")
        }
    );
    if record {
        let mut text = String::new();
        for r in &rows {
            text.push_str(&serde_json::to_string(r)?);
            text.push('\n');
        }
        std::fs::write(dirs.results(arm_name), text)?;
        report(plan)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- running koda

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub(crate) struct Session {
    pub(crate) usage: Usage,
    pub(crate) usd: f64,
    pub(crate) wall_secs: u64,
    pub(crate) exit: Option<i32>,
    /// `usd`, `minutes`, `arm_total`: why the driver stopped it, if it did.
    pub(crate) stopped: Option<String>,
    pub(crate) turn_status: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) session_id: Option<String>,
    /// The session's last reply (`exec/summary`'s `response`).
    pub(crate) response: Option<String>,
}

pub(crate) struct Launch<'a> {
    pub(crate) bin: &'a Path,
    pub(crate) arm: &'a Arm,
    pub(crate) max_context_tokens: u64,
    pub(crate) keys: &'a BTreeMap<String, String>,
    pub(crate) project: &'a Path,
    pub(crate) config: &'a Path,
    pub(crate) out: &'a Path,
    pub(crate) prompt: String,
    pub(crate) usd_limit: f64,
    pub(crate) minutes: u64,
    pub(crate) turn_token_budget: Option<u64>,
    /// Continue this session (`koda exec resume`) instead of starting one.
    pub(crate) resume: Option<String>,
    /// The stem of this turn's files in `out`: `transcript`, `transcript-2`.
    pub(crate) stem: String,
    /// Koda's trust mode: `auto` for workers, `plan` for the planner.
    pub(crate) mode: &'static str,
    /// `--output-schema`: the JSON Schema the last reply must match.
    pub(crate) output_schema: Option<PathBuf>,
}

/// Run one `koda exec --json`, stopping it at its dollar or time limit or
/// when `halt` is set. Its stdout is kept as `transcript.ndjson`.
pub(crate) fn exec(l: &Launch, halt: &AtomicBool, spent: &Mutex<f64>) -> Result<Session> {
    std::fs::create_dir_all(l.config)?;
    std::fs::create_dir_all(l.out)?;
    std::fs::write(l.out.join(format!("{}.prompt.md", l.stem)), &l.prompt)?;
    let mut cmd = Command::new(l.bin);
    cmd.arg("exec");
    if let Some(id) = &l.resume {
        cmd.args(["resume", id]);
    }
    cmd.args(["--json", "--mode", l.mode, "--provider", &l.arm.provider])
        .args(["--model", &l.arm.model])
        .arg("--project-root")
        .arg(l.project)
        .args(["--max-context-tokens", &l.max_context_tokens.to_string()]);
    if let Some(url) = &l.arm.base_url {
        cmd.args(["--base-url", url]);
    }
    if let Some(budget) = l.turn_token_budget {
        cmd.args(["-c", &format!("turn_token_budget={budget}")]);
    }
    if let Some(schema) = &l.output_schema {
        cmd.arg("--output-schema").arg(schema);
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
                let Ok(v) = serde_json::from_str::<Value>(&line).map(crate::names::read) else {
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
        response: summary
            .as_ref()
            .and_then(|s| s["response"].as_str().map(str::to_string)),
    })
}

// ---------------------------------------------------------------- checker

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct Check {
    pub pass: bool,
    /// The first step that failed: `scope`, `no_change`, `fmt`, `lint`,
    /// `clippy`, `tests`, `new_hits`, `attributes`, `signatures`.
    pub failed: Option<String>,
    pub detail: Option<String>,
    pub changed: Vec<String>,
    pub out_of_scope: Vec<String>,
    pub sites_left: usize,
    /// Sites still over the lint, under an `expect` (found with `--force-warn`).
    pub sites_expected: usize,
    pub sites_fixed: usize,
    pub expect_attrs: usize,
    pub seconds: u64,
    /// Failing tests not counted, because they fail on the untouched base
    /// as well (koda-sandbox's socket tests at a long checkout path).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub baseline_failures: Vec<String>,
    /// Hits of the lint outside the piece's files that the base doesn't
    /// have: a helper over the limit, or a neighbour pushed over it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_hits: Vec<String>,
    /// Tests that failed in the crate's run but passed when run again
    /// alone in the same checkout: not counted, and listed for a look. A
    /// koda-cli plan-mode test did this under the checker's load.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flaky: Vec<String>,
    /// Functions and `pub` items whose signature changed, and new `pub`
    /// items ([`crate::signatures`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signatures: Vec<String>,
    /// False when a crate of the piece doesn't compile: clippy then
    /// reports nothing, so no site counts as fixed and all count as left.
    #[serde(default = "yes")]
    pub compiles: bool,
}

/// The checker for `pieces` in the checkout `wt`, whose diff against
/// `against` is the work: `HEAD` for a worker (its checkout starts there),
/// the base commit for a checkout graded from outside. One piece for a
/// worker; every piece for a control or a graded arm, whose crate-level
/// steps then run once per crate. `base_sites` are the lint's sites on the
/// base, for the new-hits step.
fn check(
    plan: &Plan,
    wt: &Path,
    pieces: &[&Piece],
    log: &Path,
    against: &str,
    base_sites: &[Site],
) -> Result<BTreeMap<String, Check>> {
    let start = Instant::now();
    let target = wt.join("target");
    let mut log = File::create(log)?;
    let lint_flag = format!("clippy::{}", plan.lint);
    let changed = changed_files(wt, against)?;
    let mut out: BTreeMap<String, Check> = BTreeMap::new();
    let all_files: BTreeSet<String> = pieces.iter().flat_map(|p| p.files.clone()).collect();
    let all_files: Vec<String> = all_files.into_iter().collect();
    let out_of_scope = out_of_scope(&changed, &all_files, wt, against)?;
    let _ = cargo(wt, &target, &["build", "-p", "koda-sandbox", "--bins"]);
    let fmt = cargo(wt, &target, &["fmt", "--all", "--", "--check"])?;
    let crates: BTreeSet<String> = pieces.iter().flat_map(|p| p.crates()).collect();
    let mut crate_steps: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    let mut left_sites: Vec<Site> = Vec::new();
    let mut still_sites: Vec<Site> = Vec::new();
    let mut ignored: Vec<String> = Vec::new();
    let mut flaky: Vec<String> = Vec::new();
    let mut uncompiled: BTreeSet<String> = BTreeSet::new();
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
        // Cargo replays a workspace dependency's warnings when it checks a
        // crate that uses it: keep each crate's own files only, or a
        // koda-core hit is counted once for every crate above it.
        let own = |s: &Site| crate_of(&s.file) == **k;
        left_sites.extend(
            lint_sites(&String::from_utf8_lossy(&lint.stdout), &lint_flag)
                .into_iter()
                .filter(own),
        );
        still_sites.extend(
            lint_sites(&String::from_utf8_lossy(&forced.stdout), &lint_flag)
                .into_iter()
                .filter(own),
        );
        let mut fail = None;
        if !lint.status.success() {
            uncompiled.insert(k.to_string());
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
                let mut new: Vec<&String> = failed.iter().filter(|t| !known.contains(*t)).collect();
                if !new.is_empty() {
                    let passed_alone = rerun_alone(wt, &target, k, &new)?;
                    flaky.extend(passed_alone.iter().cloned());
                    new.retain(|t| !passed_alone.contains(*t));
                }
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
    let new_hits = new_hits(&left_sites, base_sites, &all_files, &crates);
    for p in pieces {
        let mine: Vec<String> = changed
            .iter()
            .filter(|f| admitted(f, &p.files, wt, against).unwrap_or(false))
            .cloned()
            .collect();
        let left = left_sites
            .iter()
            .filter(|s| p.files.contains(&s.file))
            .count();
        let still = still_sites
            .iter()
            .filter(|s| p.files.contains(&s.file))
            .count();
        let (owned, others): (Vec<String>, Vec<String>) = mine
            .iter()
            .cloned()
            .partition(|f| plan.owned_copies.contains_key(f));
        let attrs = added_attributes(wt, &others, &plan.lint, against)?;
        let owned_attrs = added_attributes(wt, &owned, &plan.lint, against)?;
        let attrs = Attrs {
            expects: attrs.expects,
            problem: attrs.problem.or(owned_attrs.problem),
        };
        let signatures = signature_problems(wt, &mine, p, against)?;
        let piece_crate_fail = p.crates().iter().find_map(|k| {
            crate_steps
                .get(k)
                .and_then(|(s, d)| s.clone().map(|s| (s, d.clone())))
        });
        let mine_new: Vec<String> = new_hits
            .iter()
            .filter(|h| p.crates().contains(&crate_of(h)))
            .cloned()
            .collect();
        let compiles = !p.crates().iter().any(|k| uncompiled.contains(k));
        let (left, still) = if compiles {
            (left, still)
        } else {
            (p.sites.len(), p.sites.len())
        };
        let mut c = Check {
            compiles,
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
            new_hits: mine_new.clone(),
            flaky: flaky.clone(),
            signatures: signatures.clone(),
            ..Check::default()
        };
        let (step, detail) = if !c.out_of_scope.is_empty() {
            (Some("scope"), Some(c.out_of_scope.join(", ")))
        } else if mine.is_empty() {
            (Some("no_change"), None)
        } else if !fmt.status.success() {
            (Some("fmt"), Some(tail_err(&fmt)))
        } else if let Some((s, d)) = &piece_crate_fail {
            (Some(s.as_str()), d.clone())
        } else if left > 0 {
            (Some("lint"), Some(format!("{left} sites left")))
        } else if !mine_new.is_empty() {
            (Some("new_hits"), Some(mine_new.join(", ")))
        } else if let Some(bad) = attrs.problem {
            (Some("attributes"), Some(bad))
        } else if !signatures.is_empty() {
            (Some("signatures"), Some(signatures.join("; ")))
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

/// Hits of the lint in `crates`, outside `files`, beyond the base's count
/// for their file: `file:line fn`.
fn new_hits(
    after: &[Site],
    base: &[Site],
    files: &[String],
    crates: &BTreeSet<String>,
) -> Vec<String> {
    let count = |sites: &[Site]| {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for s in sites
            .iter()
            .filter(|s| crates.contains(&crate_of(&s.file)) && !files.contains(&s.file))
        {
            *m.entry(s.file.clone()).or_default() += 1;
        }
        m
    };
    let (now, was) = (count(after), count(base));
    let mut out = Vec::new();
    for (file, n) in now {
        if n > was.get(&file).copied().unwrap_or(0) {
            for s in after.iter().filter(|s| s.file == file) {
                if !base
                    .iter()
                    .any(|b| b.file == s.file && b.function == s.function && b.function.is_some())
                {
                    out.push(format!(
                        "{} {}",
                        s.key(),
                        s.function.clone().unwrap_or_default()
                    ));
                }
            }
        }
    }
    out
}

/// Whether a piece whose files are `files` may have changed `f`: one of
/// its files; a new `.rs` file beside one of them or in the folder named
/// after one (`a/src/x.rs` → `a/src/x/`); or that folder's `lib.rs`,
/// `main.rs` or `mod.rs` when the change there is only `mod` lines.
fn admitted(f: &str, files: &[String], wt: &Path, against: &str) -> Result<bool> {
    if files.iter().any(|x| x == f) {
        return Ok(true);
    }
    if !f.ends_with(".rs") {
        return Ok(false);
    }
    let parent = Path::new(f).parent().unwrap_or(Path::new(""));
    let near = files.iter().any(|x| {
        let x = Path::new(x);
        x.parent() == Some(parent) || x.with_extension("") == parent
    });
    if !near {
        return Ok(false);
    }
    if !exists_at(wt, against, f) {
        return Ok(true);
    }
    let name = Path::new(f)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if !matches!(name, "lib.rs" | "main.rs" | "mod.rs") {
        return Ok(false);
    }
    let diff = git_out(wt, &["diff", "-U0", against, "--", f])?;
    Ok(diff
        .lines()
        .filter(|l| {
            (l.starts_with('+') || l.starts_with('-'))
                && !l.starts_with("+++")
                && !l.starts_with("---")
        })
        .all(|l| is_mod_line(&l[1..])))
}

fn is_mod_line(l: &str) -> bool {
    let l = l.trim();
    if l.is_empty() {
        return true;
    }
    let l = l
        .strip_prefix("pub(crate) ")
        .or_else(|| l.strip_prefix("pub(super) "))
        .unwrap_or(l);
    l.strip_prefix("mod ")
        .and_then(|r| r.strip_suffix(';'))
        .is_some_and(|n| n.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

fn exists_at(wt: &Path, rev: &str, f: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(wt)
        .args(["cat-file", "-e", &format!("{rev}:{f}")])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The changed files no piece of `files` admits.
fn out_of_scope(
    changed: &[String],
    files: &[String],
    wt: &Path,
    against: &str,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for f in changed {
        if !admitted(f, files, wt, against)? {
            out.push(f.clone());
        }
    }
    Ok(out)
}

/// The signature step over the piece's changed `.rs` files.
fn signature_problems(
    wt: &Path,
    changed: &[String],
    p: &Piece,
    against: &str,
) -> Result<Vec<String>> {
    let functions = p.functions();
    let mut out = Vec::new();
    for f in changed.iter().filter(|f| f.ends_with(".rs")) {
        let Ok(after) = std::fs::read_to_string(wt.join(f)) else {
            out.push(format!("{f}: removed"));
            continue;
        };
        let before = if exists_at(wt, against, f) {
            Some(git_out(wt, &["show", &format!("{against}:{f}")])?)
        } else {
            None
        };
        match crate::signatures::problems(before.as_deref(), &after, &functions) {
            Ok(found) => out.extend(found.into_iter().map(|w| format!("{f}: {w}"))),
            Err(e) => out.push(format!("{f}: {e:#}")),
        }
    }
    Ok(out)
}

struct Attrs {
    expects: usize,
    problem: Option<String>,
}

/// The lint attributes the change adds to `files`: each must be an
/// `expect` with a `reason`, and none at module or crate level. A file new
/// since `against` counts whole.
fn added_attributes(wt: &Path, files: &[String], lint: &str, against: &str) -> Result<Attrs> {
    let mut added: Vec<String> = Vec::new();
    for f in files {
        if exists_at(wt, against, f) {
            let diff = git_out(wt, &["diff", "-U0", against, "--", f])?;
            added.extend(
                diff.lines()
                    .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
                    .map(str::to_string),
            );
        } else if let Ok(text) = std::fs::read_to_string(wt.join(f)) {
            added.extend(text.lines().map(|l| format!("+{l}")));
        }
    }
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

/// The files changed since `against`, tracked or new; not `target/` and
/// not a Claude Code worktree's `.claude/`.
fn changed_files(wt: &Path, against: &str) -> Result<Vec<String>> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for l in git_out(wt, &["diff", "--name-only", against])?.lines() {
        out.insert(l.trim().to_string());
    }
    for l in git_out(wt, &["ls-files", "--others", "--exclude-standard"])?.lines() {
        out.insert(l.trim().to_string());
    }
    Ok(out
        .into_iter()
        .filter(|p| !p.is_empty() && !p.starts_with("target/") && !p.starts_with(".claude/"))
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

/// Run `tests` (as `failing_test_names` gives them) once more, alone, in
/// `wt`; returns the ones that pass.
fn rerun_alone(
    wt: &Path,
    target: &Path,
    krate: &str,
    tests: &[&String],
) -> Result<BTreeSet<String>> {
    let mut passed = BTreeSet::new();
    for t in tests {
        let name = t.split_once(' ').map_or(t.as_str(), |(_, n)| n);
        let out = cargo(
            wt,
            target,
            &["nextest", "run", "-p", krate, "--", "--exact", name],
        )?;
        let err = String::from_utf8_lossy(&out.stderr);
        if out.status.success() && err.contains("1 passed") {
            passed.insert((*t).clone());
        }
    }
    Ok(passed)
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
    /// The commits of the pieces this one started after, applied to its
    /// checkout first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after_applied: Vec<String>,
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

fn load_sites(dirs: &Dirs) -> Result<Vec<Site>> {
    let text = std::fs::read_to_string(dirs.sites()).context("run `swarm prepare` first")?;
    Ok(serde_json::from_str(&text)?)
}

fn load_prepared(dirs: &Dirs) -> Result<Prepared> {
    Ok(serde_json::from_str(
        &std::fs::read_to_string(dirs.prepared()).context("run `swarm prepare` first")?,
    )?)
}

fn load_state(dirs: &Dirs) -> Result<(Prepared, Vec<Piece>)> {
    let prepared: Prepared = serde_json::from_str(
        &std::fs::read_to_string(dirs.prepared()).context("run `swarm prepare` first")?,
    )?;
    let pieces: Vec<Piece> = serde_json::from_str(
        &std::fs::read_to_string(dirs.pieces()).context("no pieces yet: run `swarm plan`")?,
    )?;
    Ok((prepared, pieces))
}

pub(crate) fn keystore_keys(keystore: &Path) -> Result<BTreeMap<String, String>> {
    let keys = keys::keys_for_child(keystore)?;
    for (name, value) in &keys {
        if keys::looks_wrong(name, value) {
            bail!("the keystore's {name} doesn't look like a key");
        }
    }
    Ok(keys)
}

/// A fresh worktree at the base with a clone of the seed target, and the
/// commits of the pieces it starts after applied in order.
fn checkout(koda_repo: &Path, dirs: &Dirs, sha: &str, wt: &Path, after: &[String]) -> Result<()> {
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
    for commit in after {
        if let Err(e) = git_out(wt, &["cherry-pick", "--allow-empty", commit]) {
            let _ = git_out(wt, &["cherry-pick", "--abort"]);
            bail!("a piece it starts after doesn't apply ({commit}): {e:#}");
        }
    }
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
    // Pieces that are finished, with their passing commit: this arm's
    // earlier rows, and for a rerun the other arm's passes.
    let mut done_commits: BTreeMap<String, Option<String>> = BTreeMap::new();
    for r in read_rows(&dirs.results(arm_name))? {
        if r.session.is_some() || r.skipped.is_some() {
            done_commits.insert(r.piece, r.commit);
        }
    }
    if let Some(of) = &arm.rerun_failed_of {
        for r in read_rows(&dirs.results(of))? {
            if r.commit.is_some() {
                done_commits.insert(r.piece, r.commit);
            }
        }
    }
    let all_sites: usize = load_state(&dirs)?.1.iter().map(|p| p.sites.len()).sum();
    let queue = Mutex::new(queue);
    let finished = Mutex::new(done_commits);
    let running: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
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
                    // The first piece whose `after` pieces are done, or won't
                    // run in this invocation.
                    let next = {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        if q.is_empty() {
                            return Ok(());
                        }
                        let fin = finished.lock().unwrap_or_else(|e| e.into_inner());
                        let mut run = running.lock().unwrap_or_else(|e| e.into_inner());
                        let queued: BTreeSet<String> = q.iter().map(|p| p.id.clone()).collect();
                        let ready = q.iter().position(|p| {
                            p.after.iter().all(|a| {
                                fin.contains_key(a) || (!queued.contains(a) && !run.contains(a))
                            })
                        });
                        ready.map(|i| {
                            let p = q.remove(i);
                            run.insert(p.id.clone());
                            let deps: Vec<String> = p
                                .after
                                .iter()
                                .filter_map(|a| fin.get(a).cloned().flatten())
                                .collect();
                            (p, deps)
                        })
                    };
                    let Some((p, deps)) = next else {
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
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
                        after_applied: deps.clone(),
                    };
                    if *spent.lock().unwrap_or_else(|e| e.into_inner()) >= arm.total_usd {
                        halt.store(true, Ordering::SeqCst);
                        row.skipped = Some("arm_total".into());
                    } else {
                        let result = one_piece(
                            plan, arm, &dirs, &prepared, koda_repo, &keys, &p, arm_name, &halt,
                            &spent, &deps, all_sites,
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
                    finished
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(p.id.clone(), row.commit.clone());
                    running
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&p.id);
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
    after: &[String],
    all_sites: usize,
) -> Result<(Session, Check, Option<String>)> {
    let here = dirs.arm(arm_name).join(&p.id);
    let wt = dirs.checkout(arm_name, &p.id);
    std::fs::create_dir_all(&here)?;
    checkout(koda_repo, dirs, &prepared.base_sha, &wt, after)?;
    let config = here.join("config");
    let _ = std::fs::remove_dir_all(&config);
    let session = exec(
        &Launch {
            bin: &prepared.koda_bin,
            arm,
            max_context_tokens: plan.max_context_tokens,
            keys,
            project: &wt,
            config: &config,
            out: &here,
            prompt: worker_prompt(plan, p, all_sites),
            usd_limit: arm.piece_usd,
            minutes: arm.piece_minutes,
            turn_token_budget: arm.turn_token_budget,
            resume: None,
            stem: "transcript".into(),
            mode: "auto",
            output_schema: None,
        },
        halt,
        spent,
    )?;
    let base_sites = load_sites(dirs)?;
    let mut checks = check(
        plan,
        &wt,
        &[p],
        &here.join("check.log"),
        "HEAD",
        &base_sites,
    )?;
    let check = checks.remove(&p.id).unwrap_or_default();
    let commit = if check.pass {
        Some(commit_piece(plan, &wt, p, &check, &arm.model, arm_name)?)
    } else {
        None
    };
    Ok((session, check, commit))
}

/// Commit a passing piece in its checkout: the files the checker found it
/// changed, new module files included. Returns the commit.
fn commit_piece(
    plan: &Plan,
    wt: &Path,
    p: &Piece,
    check: &Check,
    model: &str,
    arm: &str,
) -> Result<String> {
    let mut add = vec!["add", "-A", "--"];
    add.extend(check.changed.iter().map(String::as_str));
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
    let wt = dirs.checkout(arm_name, "session");
    std::fs::create_dir_all(&here)?;
    checkout(koda_repo, &dirs, &prepared.base_sha, &wt, &[])?;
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
                max_context_tokens: plan.max_context_tokens,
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
                mode: "auto",
                output_schema: None,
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
    let base_sites = load_sites(&dirs)?;
    let checks = check(
        plan,
        &wt,
        &refs,
        &here.join("check.log"),
        "HEAD",
        &base_sites,
    )?;
    let changed = changed_files(&wt, "HEAD")?;
    let in_pieces: Vec<String> = pieces.iter().flat_map(|p| p.files.clone()).collect();
    let outside = out_of_scope(&changed, &in_pieces, &wt, "HEAD")?;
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
            after_applied: Vec::new(),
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
    let wt = dirs.checkout(arm, piece);
    let base_sites = load_sites(&dirs)?;
    let mut checks = check(
        plan,
        &wt,
        &[p],
        &here.join("recheck.log"),
        "HEAD",
        &base_sites,
    )?;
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
        row.commit = Some(commit_piece(plan, &wt, p, &check, &row.model, arm)?);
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
    let (prepared, pieces) = load_state(&dirs)?;
    // A checkout of its own: the base checkout stays at the base, where
    // the checker's baseline runs.
    let base = dirs.work.join("merge");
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
    // In the plan's order, so a piece lands after the pieces it started
    // after; the first arm (in `arms` order) with a passing commit wins.
    let mut rows_by_arm = Vec::new();
    for arm in arms {
        rows_by_arm.push((arm, read_rows(&dirs.results(arm))?));
    }
    for p in &pieces {
        let found = rows_by_arm.iter().find_map(|(arm, rows)| {
            rows.iter()
                .find(|r| r.piece == p.id && r.commit.is_some())
                .map(|r| (*arm, r.clone()))
        });
        let Some((arm, r)) = found else {
            continue;
        };
        let Some(commit) = r.commit.as_deref() else {
            continue;
        };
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
            (Some(c), _) => format!(
                "FAIL {}{}",
                c.failed.as_deref().unwrap_or("?"),
                if c.compiles { "" } else { " (doesn't compile)" }
            ),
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
    if let Some(budget) = plan.expect_budget {
        md.push_str(&format!("\nExpect budget: {budget} an arm.\n"));
        for name in plan.arms.keys().cloned().chain(graded_arms(&dirs, plan)) {
            let n: usize = read_rows(&dirs.results(&name))?
                .iter()
                .filter_map(|r| r.check.as_ref())
                .map(|c| c.expect_attrs)
                .sum();
            if n > budget {
                md.push_str(&format!(
                    "- **{name}: {n} expects, over the budget: fails `attributes`.**\n"
                ));
            }
        }
    }
    md.push_str("\n## Pieces\n\n```\n");
    for name in plan.arms.keys().cloned().chain(graded_arms(&dirs, plan)) {
        for r in read_rows(&dirs.results(&name))? {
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

/// Arms graded from outside (`swarm grade --record`): folders with results
/// that the run file doesn't name.
fn graded_arms(dirs: &Dirs, plan: &Plan) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(&dirs.root) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("results.jsonl").exists())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| !plan.arms.contains_key(n))
        .collect();
    out.sort();
    out
}

// ---------------------------------------------------------------- helpers

/// The temporary folder workers and the checker get: short enough for a
/// unix socket path, and one koda's sandbox lets commands write.
const SHORT_TMP: &str = "/tmp";

pub(crate) fn cargo(dir: &Path, target: &Path, args: &[&str]) -> Result<std::process::Output> {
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

pub(crate) fn git_out(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output()?;
    if !out.status.success() {
        bail!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn yes() -> bool {
    true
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
            function: None,
            lines: None,
        }
    }

    fn long_fn(file: &str, line: u64, name: &str) -> Site {
        Site {
            function: Some(name.into()),
            lines: Some(150),
            ..site(file, line)
        }
    }

    #[test]
    fn too_many_lines_sites_carry_the_function_and_its_length() {
        let out = json!({"reason": "compiler-message", "message": {
            "code": {"code": "clippy::too_many_lines"},
            "message": "this function has too many lines (418/100)",
            "spans": [{"is_primary": true, "file_name": "koda-cli/src/app.rs", "line_start": 605,
                "column_start": 1, "text": [{"text": "pub async fn run(cli: Cli) -> Result<()> {"}]}]}})
        .to_string();
        let sites = lint_sites(&out, "clippy::too_many_lines");
        assert_eq!(sites[0].function.as_deref(), Some("run"));
        assert_eq!(sites[0].lines, Some(418));
        assert_eq!(sites[0].key(), "koda-cli/src/app.rs:605");
    }

    #[test]
    fn a_plan_is_checked_before_it_becomes_pieces() {
        let sites = vec![
            long_fn("a/src/x.rs", 10, "one"),
            long_fn("a/src/x.rs", 90, "two"),
            long_fn("b/src/y.rs", 5, "three"),
        ];
        let good = json!({"rationale": "r", "pieces": [
            {"id": "x", "sites": ["a/src/x.rs:10", "a/src/x.rs:90"], "files": [], "notes": "share helpers", "after": []},
            {"id": "y", "sites": ["b/src/y.rs:5"], "files": ["b/src/z.rs"], "notes": "", "after": ["x"]}]});
        let pieces = pieces_from_plan(&sites, &good).unwrap();
        assert_eq!(pieces[0].files, vec!["a/src/x.rs".to_string()]);
        assert_eq!(
            pieces[0].functions(),
            vec!["one".to_string(), "two".to_string()]
        );
        assert_eq!(
            pieces[1].files,
            vec!["b/src/y.rs".to_string(), "b/src/z.rs".to_string()]
        );
        assert_eq!(pieces[1].after, vec!["x".to_string()]);
        assert_eq!(pieces[1].notes, None);

        // (plan, what the error must say)
        let bad = [
            (
                json!({"pieces": [{"id": "x", "sites": ["a/src/x.rs:10", "a/src/x.rs:90"]}]}),
                "sites in no piece",
            ),
            (
                json!({"pieces": [{"id": "x", "sites": ["a/src/x.rs:10", "a/src/x.rs:90", "b/src/y.rs:5"]},
                {"id": "y", "sites": ["b/src/y.rs:5"]}]}),
                "in pieces x and y",
            ),
            (
                json!({"pieces": [{"id": "x", "sites": ["a/src/x.rs:11"]}]}),
                "isn't one of the sites",
            ),
            (
                json!({"pieces": [{"id": "x", "sites": ["a/src/x.rs:10", "a/src/x.rs:90", "b/src/y.rs:5"], "after": ["z"]}]}),
                "isn't another piece",
            ),
            (
                json!({"pieces": [{"id": "x", "sites": ["a/src/x.rs:10", "a/src/x.rs:90"], "after": ["y"]},
                {"id": "y", "sites": ["b/src/y.rs:5"], "after": ["x"]}]}),
                "cycle",
            ),
        ];
        for (plan, want) in bad {
            let err = format!("{:#}", pieces_from_plan(&sites, &plan).unwrap_err());
            assert!(err.contains(want), "want {want:?}, got {err:?} for {plan}");
        }
    }

    #[test]
    fn only_new_lint_hits_outside_the_pieces_files_count() {
        let base = vec![
            long_fn("a/src/x.rs", 10, "one"),
            long_fn("a/src/w.rs", 3, "old"),
        ];
        let crates: BTreeSet<String> = ["a".to_string()].into();
        let files = vec!["a/src/x.rs".to_string()];
        // A helper over the limit in the piece's file is the lint step's,
        // not this one's; the old hit in w.rs moved down two lines.
        let after = vec![
            long_fn("a/src/x.rs", 40, "helper"),
            long_fn("a/src/w.rs", 5, "old"),
        ];
        assert!(new_hits(&after, &base, &files, &crates).is_empty());
        let pushed = vec![
            long_fn("a/src/w.rs", 5, "old"),
            long_fn("a/src/w.rs", 80, "neighbour"),
        ];
        assert_eq!(
            new_hits(&pushed, &base, &files, &crates),
            vec!["a/src/w.rs:80 neighbour".to_string()]
        );
    }

    #[test]
    fn mod_lines_and_nothing_else_may_change_in_a_module_root() {
        for (line, ok) in [
            ("mod phases;", true),
            ("pub(crate) mod helpers;", true),
            ("", true),
            ("pub mod api;", false),
            ("mod phases { }", false),
            ("use crate::x;", false),
            ("fn f() {}", false),
        ] {
            assert_eq!(is_mod_line(line), ok, "{line:?}");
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
