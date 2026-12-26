//! Run files (`runs/<name>.toml`) and the runner.
//!
//! A run is every task × variant × model × repeat, one at a time by default
//! or several at once, from the run file's `jobs` or `--jobs N`, in the
//! run file's `order` ([`Order`]). Each one gets a fresh project and a fresh koda config
//! directory, runs `koda exec … --json` under a
//! wall-clock limit, and then the task's hidden tests decide pass or fail.
//! Runs share nothing and find nothing of each other: each works in a
//! folder of its own that names nothing and can't be listed from outside
//! (`util::apart_root`), and its cargo target directory is a clone of the
//! task's seed, a build of the start state alone (`seed.rs`), so
//! dependencies compile once and no run sees another's build or the
//! solution's. Their wall times are contended. What a run's agent reached
//! outside its folder is read from its transcript afterwards
//! (`outside.rs`).
//!
//! A task with `[[earlier]]` sessions gets them first, in the same config
//! directory, through `koda serve --stdio` (see `earlier.rs`): what the
//! graded session then finds in koda's session store. Only the graded
//! session is graded, timed and counted in the row's totals. A variant's
//! `earlier_trust` holds them in a mode of its own choosing, and the row
//! says how what they were told could have reached the graded session:
//! what each changed in its folder, and the graded session's searches.
//!
//! A variant with `driver = "serve"`, or a task whose `[serve]` has steps,
//! holds the graded session through `koda serve` instead of `koda exec`
//! (`serve.rs`): the same transcript, with a scripted person answering
//! Koda's requests and acting on what the stream shows.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::project::{self, Memory, Stage};
use crate::task::{self, Task};
use crate::transcript::{PAST_SESSION_TOOLS, PAST_THREAD_TOOLS, Transcript};
use crate::{build, check, earlier, keys, klog, proc, serve, util};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunFile {
    pub name: String,
    /// Task ids. Empty means every task carrying all of `tags`.
    #[serde(default)]
    pub tasks: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default = "one")]
    pub repeats: u32,
    /// Wall-clock limit per run in seconds, overriding every task's
    /// `[limits] wall_secs`. For "worker conditions": a background model
    /// that nobody is waiting on gets longer than an interactive one.
    #[serde(default)]
    pub wall_secs: Option<u64>,
    /// Koda trust mode for every task, overriding each task's `[run]
    /// trust`: to run tasks written for `auto` read-only, as `plan`.
    #[serde(default)]
    pub trust: Option<String>,
    /// The project's instructions file. `"checkout"` (the default) keeps
    /// whatever the task's project has; `"none"` removes it; a path,
    /// relative to this repo, puts that file in its place as `CLAUDE.md`.
    /// See `project::MEMORY_FILES` for what counts.
    #[serde(default)]
    pub memory: Option<String>,
    /// Runs to execute at once. `--jobs` overrides it. Wall times in the
    /// report are contended above 1.
    #[serde(default)]
    pub jobs: Option<usize>,
    /// Which of a task's runs goes first (see [`Order`]).
    #[serde(default)]
    pub order: Order,
    pub variants: Vec<Variant>,
    pub models: Vec<Model>,
}

fn one() -> u32 {
    1
}

/// The order a task's runs execute in. Tasks always go one after another;
/// this is the order within each.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    /// Every repeat of one variant and model before the next one's: with
    /// two variants and three repeats, `a a a b b b`. A slow hour on the
    /// machine lands on one variant.
    #[default]
    Grouped,
    /// Repeat 1 of every variant and model before repeat 2 of any:
    /// `a b a b a b`. Whatever slows the machine for a while slows every
    /// variant alike, so their times compare.
    Interleaved,
}

impl Order {
    /// The run file's word for it, as `meta.json` records it.
    pub fn label(self) -> &'static str {
        match self {
            Order::Grouped => "grouped",
            Order::Interleaved => "interleaved",
        }
    }

    /// One task's runs in the order they execute, each as (variant, model,
    /// repeat): positions in the run file's lists, and the repeat from 1.
    fn of_task(self, variants: usize, models: usize, repeats: u32) -> Vec<(usize, usize, u32)> {
        let mut runs = Vec::new();
        match self {
            Order::Grouped => {
                for variant in 0..variants {
                    for model in 0..models {
                        for repeat in 1..=repeats {
                            runs.push((variant, model, repeat));
                        }
                    }
                }
            }
            Order::Interleaved => {
                for repeat in 1..=repeats {
                    for variant in 0..variants {
                        for model in 0..models {
                            runs.push((variant, model, repeat));
                        }
                    }
                }
            }
        }
        runs
    }
}

/// The run file's `memory`, read: what the projects get, and the label the
/// rows and the report carry (`checkout`, `none`, or the file's path).
fn resolve_memory(value: Option<&str>, root: &Path) -> Result<(Memory, String)> {
    match value.unwrap_or("checkout") {
        "checkout" => Ok((Memory::Checkout, "checkout".into())),
        "none" => Ok((Memory::Without, "none".into())),
        path => {
            let text = std::fs::read_to_string(root.join(path))
                .with_context(|| format!("memory: read {path}"))?;
            if text.trim().is_empty() {
                bail!("memory: {path} is empty; use \"none\" for no instructions");
            }
            Ok((Memory::Pinned(text), path.to_string()))
        }
    }
}

/// A koda to measure: either a prebuilt binary or a git ref in the koda
/// checkout, which is built once per commit (see `build.rs`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub name: String,
    /// Path to a built `koda` binary.
    pub bin: Option<String>,
    /// A branch, tag or commit in the koda checkout.
    #[serde(rename = "ref")]
    pub git_ref: Option<String>,
    /// Extra `koda exec` flags for this variant's runs, such as
    /// `["-c", "goal_judge=evaluator"]`: two variants of one build that
    /// differ in a setting.
    #[serde(default)]
    pub args: Vec<String>,
    /// What this variant's graded sessions can reach of the user's earlier
    /// sessions: `"search"` (the default) or `"none"`. Koda variants only.
    #[serde(default)]
    pub past_sessions: PastSessions,
    /// The only built-in tools this variant's graded sessions are offered,
    /// such as `["Read", "Write", "Edit", "Bash"]`. Empty (the default) is
    /// koda's own list. Koda variants only.
    #[serde(default)]
    pub tools: Vec<String>,
    /// The koda trust mode this variant holds every earlier session in,
    /// over each session's own `trust`: `"auto"`, so the sessions before
    /// the graded one can change files as in real use, or
    /// `"plan"`. Without it each session runs as its task says. Koda
    /// variants only.
    #[serde(default)]
    pub earlier_trust: Option<String>,
    /// How the graded session runs: `"exec"` (the default), `koda exec …
    /// --json`; or `"serve"`, as a client of `koda serve` with a scripted
    /// person answering its requests (`serve.rs`). Koda variants only.
    #[serde(default)]
    pub driver: Option<String>,
    /// The serve driver's approval rules for this variant, tried after the
    /// task's own (`[[variants.approve]]`).
    #[serde(default)]
    pub approve: Vec<serve::ApproveRule>,
}

/// An arm of the past-sessions comparison: what a graded session can reach
/// of the sessions before it. A new arm is a variant here, its name in
/// [`PastSessions::label`] and what it changes in [`PastSessions::apply`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PastSessions {
    /// Koda as released: the model is offered `SearchSessions` and
    /// `ReadSession`.
    #[default]
    Search,
    /// `"none"`. Neither tool is offered: the session knows only what its
    /// prompt and its project say.
    #[serde(rename = "none")]
    NoAccess,
}

/// The agent file the `none` arm runs the graded session as. The agent's
/// shell can list the run's config directory, so the name doesn't say what
/// the file is for.
const NO_PAST_SESSIONS_AGENT: &str = "plain-default";

impl PastSessions {
    /// The arm's name, as run files spell it and rows record it.
    pub fn label(self) -> &'static str {
        match self {
            PastSessions::Search => "search",
            PastSessions::NoAccess => "none",
        }
    }

    /// Set the arm up in the run's config directory, and return the flags
    /// the graded `koda exec` takes for it. Earlier sessions run without
    /// them: an arm changes what the graded session can reach, not what
    /// happened before it.
    ///
    /// Koda 0.8.3 has no setting that switches a built-in tool off, so
    /// `none` runs the graded session as an agent file with a deny list:
    /// koda's built-in default agent, word for word, plus
    /// `disallowed_tools`. Koda reads user agents from `<config>/agents/`,
    /// which is the run's own. If koda's default agent changes, this copy
    /// must follow, or the arms differ by more than the two tools.
    fn apply(self, config: &Path) -> Result<Vec<String>> {
        match self {
            PastSessions::Search => Ok(Vec::new()),
            PastSessions::NoAccess => {
                let agents = config.join("koda").join("agents");
                std::fs::create_dir_all(&agents)?;
                // By both releases' names: a name a koda doesn't have denies
                // nothing, and it says so in a warning.
                let denied = [PAST_SESSION_TOOLS, PAST_THREAD_TOOLS].concat();
                let agent = json!({
                    "name": "koda",
                    "description": "Default interactive agent with full tool access.",
                    "system_prompt":
                        "You are an interactive CLI agent for software engineering tasks.",
                    "allowed_tools": [],
                    "disallowed_tools": denied,
                    "trust": "auto",
                });
                std::fs::write(
                    agents.join(format!("{NO_PAST_SESSIONS_AGENT}.json")),
                    serde_json::to_string_pretty(&agent)?,
                )?;
                Ok(vec!["--agent".into(), NO_PAST_SESSIONS_AGENT.into()])
            }
        }
    }
}

/// The agent file a variant with `tools` runs the graded session as.
const TOOLS_ARM_AGENT: &str = "plain-default";

/// Set up a variant's `tools` in the run's config directory, and return the
/// flags the graded `koda exec` takes: koda's built-in default agent, word
/// for word, with an allow list. As with [`PastSessions::NoAccess`], this
/// copy must follow koda's default agent.
fn apply_tools(tools: &[String], config: &Path) -> Result<Vec<String>> {
    if tools.is_empty() {
        return Ok(Vec::new());
    }
    let agents = config.join("koda").join("agents");
    std::fs::create_dir_all(&agents)?;
    let agent = json!({
        "name": "koda",
        "description": "Default interactive agent with full tool access.",
        "system_prompt": "You are an interactive CLI agent for software engineering tasks.",
        "allowed_tools": tools,
        "trust": "auto",
    });
    std::fs::write(
        agents.join(format!("{TOOLS_ARM_AGENT}.json")),
        serde_json::to_string_pretty(&agent)?,
    )?;
    Ok(vec!["--agent".into(), TOOLS_ARM_AGENT.into()])
}

/// Refuse `tools` where it can't mean what it says: on a peer's wrapper, or
/// beside another setting that picks the agent file.
fn check_tools(variants: &[Built]) -> Result<()> {
    for v in variants.iter().filter(|v| !v.tools.is_empty()) {
        if !v.is_koda() {
            bail!(
                "variant {:?}: tools is for koda variants; {} reports {:?}",
                v.name,
                v.bin.display(),
                v.version
            );
        }
        if v.past_sessions != PastSessions::Search
            || v.args.iter().any(|a| a == "--agent" || a == "-a")
        {
            bail!(
                "variant {:?}: tools runs koda as its own agent file, so it can't go with \
                 past_sessions = \"none\" or an agent in args",
                v.name
            );
        }
    }
    Ok(())
}

/// A variant with its binary in hand.
struct Built {
    name: String,
    bin: PathBuf,
    version: String,
    git_ref: Option<String>,
    sha: Option<String>,
    args: Vec<String>,
    past_sessions: PastSessions,
    tools: Vec<String>,
    earlier_trust: Option<String>,
    driver: String,
    approve: Vec<serve::ApproveRule>,
}

impl Built {
    /// Whether the binary is koda itself, by what `--version` printed. The
    /// peers' wrappers (`bin/*-as-koda`) print their agent's version; they
    /// take `exec` only, and their agents keep no session store.
    fn is_koda(&self) -> bool {
        self.version.starts_with("koda ")
    }

    /// Whether the agent's shell stays in the folder a command left it in,
    /// which decides what a relative path in its next command means
    /// (`outside.rs`). Claude Code's does. Koda starts every command in the
    /// project, and so do Codex and Qwen Code, whose shell tools take the
    /// folder to run in with each call.
    fn keeps_cwd(&self) -> bool {
        self.version.contains("Claude Code")
    }
}

/// Refuse what can't be run fairly: an arm, a mode for earlier sessions,
/// or a task that starts with earlier sessions, on a variant that isn't
/// koda. A peer has no store for those sessions, so its run would be the
/// no-access arm under another name.
fn check_past_sessions(variants: &[Built], tasks: &[&Task]) -> Result<()> {
    for variant in variants {
        if variant.past_sessions == PastSessions::NoAccess
            && variant.args.iter().any(|a| a == "--agent" || a == "-a")
        {
            bail!(
                "variant {:?}: past_sessions = \"none\" runs koda as its own agent file, \
                 so the variant's args can't name an agent too",
                variant.name
            );
        }
        if variant.is_koda() {
            continue;
        }
        if variant.past_sessions != PastSessions::Search {
            bail!(
                "variant {:?}: past_sessions is for koda variants; {} reports {:?}",
                variant.name,
                variant.bin.display(),
                variant.version
            );
        }
        if variant.earlier_trust.is_some() {
            bail!(
                "variant {:?}: earlier_trust is for koda variants; {} reports {:?}",
                variant.name,
                variant.bin.display(),
                variant.version
            );
        }
        if let Some(task) = tasks.iter().find(|t| !t.spec.earlier.is_empty()) {
            bail!(
                "task {} starts with earlier sessions, which need koda's session store; \
                 variant {:?} is {:?}, not koda. Leave the task or the variant out",
                task.id(),
                variant.name,
                variant.version
            );
        }
    }
    Ok(())
}

/// Refuse a graded session through `koda serve` that can't be held: on a
/// peer's wrapper, which takes `exec` alone, or on a koda older than the
/// driver speaks to. A task with serve steps needs the driver whatever the
/// variant says.
fn check_drivers(variants: &[Built], tasks: &[&Task]) -> Result<()> {
    for variant in variants {
        let task = tasks.iter().find(|t| t.needs_serve());
        let why = match (variant.driver.as_str(), task) {
            ("serve", _) => format!("variant {:?} runs through koda serve", variant.name),
            (_, Some(task)) => format!(
                "task {} runs through koda serve (its [serve] steps or run.driver)",
                task.id()
            ),
            _ => continue,
        };
        if let Err(e) = serve::supports(&variant.version) {
            bail!(
                "{why}, but variant {:?} can't: {e}. Leave the task or the variant out",
                variant.name
            );
        }
    }
    Ok(())
}

/// API keys never go in a run file: koda reads them from the environment
/// (`ANTHROPIC_API_KEY` and so on), which every run inherits.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub name: String,
    pub provider: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    /// What serves the model, for the row's configuration identity.
    /// Default: the provider, plus the `base_url` host when there is one
    /// (`lm-studio@localhost:1234`). Set it when that isn't the engine,
    /// e.g. two servers behind one proxy.
    pub engine: Option<String>,
    /// The context window to pin, in tokens, passed as koda's
    /// `--max-context-tokens` (a task's own `max_context_tokens` wins).
    pub max_context_tokens: Option<u64>,
    /// The reasoning effort, passed as koda's `--reasoning-effort`.
    pub reasoning_effort: Option<String>,
    /// Extra environment for this model's runs, e.g. `RUST_LOG`.
    /// `KODA_MAX_CONTEXT_TOKENS` and `KODA_REASONING_EFFORT` here, as older
    /// run files write them, become the two fields above: koda reads its
    /// settings from flags and `config.toml`, not the environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// The settings older run files put in a model's `env`, moved into its
/// fields, so every variant gets them as flags. Both spellings at once is
/// an error, as is a window that isn't a number.
fn settings_from_env(run: &mut RunFile) -> Result<()> {
    for model in &mut run.models {
        if let Some(raw) = model.env.remove("KODA_MAX_CONTEXT_TOKENS") {
            if model.max_context_tokens.is_some() {
                bail!(
                    "model {:?}: max_context_tokens is set twice, in env and as a field",
                    model.name
                );
            }
            let tokens = raw.trim().replace('_', "").parse().map_err(|_| {
                anyhow::anyhow!(
                    "model {:?}: KODA_MAX_CONTEXT_TOKENS={raw:?} is not a number of tokens",
                    model.name
                )
            })?;
            model.max_context_tokens = Some(tokens);
        }
        if let Some(effort) = model.env.remove("KODA_REASONING_EFFORT") {
            if model.reasoning_effort.is_some() {
                bail!(
                    "model {:?}: reasoning_effort is set twice, in env and as a field",
                    model.name
                );
            }
            model.reasoning_effort = Some(effort);
        }
    }
    Ok(())
}

pub struct Options {
    pub root: PathBuf,
    pub koda_repo: PathBuf,
    /// Koda keystore to copy API keys from (see `keys.rs`).
    pub keystore: PathBuf,
    pub keep_work: bool,
    /// `--jobs`: runs executed at once, over the run file's `jobs`.
    pub jobs: Option<usize>,
}

/// Execute `run_path`; returns the results directory.
pub fn run(run_path: &Path, opts: &Options) -> Result<PathBuf> {
    let text = std::fs::read_to_string(run_path)
        .with_context(|| format!("read {}", run_path.display()))?;
    let mut run: RunFile =
        toml::from_str(&text).with_context(|| format!("parse {}", run_path.display()))?;
    settings_from_env(&mut run)?;
    validate(&run)?;
    let (memory, memory_label) = resolve_memory(run.memory.as_deref(), &opts.root)?;
    let concurrency = opts.jobs.or(run.jobs).unwrap_or(1);

    let all = task::load_all(&opts.root.join("tasks"))?;
    let tasks = task::select(&all, &run.tasks, &run.tags)?;
    if tasks.is_empty() {
        bail!("run {:?} selects no tasks", run.name);
    }

    let mut variants = Vec::new();
    for variant in &run.variants {
        let (bin, sha) = match (&variant.bin, &variant.git_ref) {
            (Some(bin), None) => (util::expand(bin), None),
            (None, Some(git_ref)) => {
                let built = build::ensure(&opts.koda_repo, git_ref)
                    .with_context(|| format!("variant {:?}", variant.name))?;
                (built.bin, Some(built.sha))
            }
            _ => bail!("variant {:?} needs exactly one of bin or ref", variant.name),
        };
        let version = command_line(Command::new(&bin).arg("--version")).with_context(|| {
            format!(
                "variant {:?}: run {} --version",
                variant.name,
                bin.display()
            )
        })?;
        variants.push(Built {
            name: variant.name.clone(),
            bin,
            version,
            git_ref: variant.git_ref.clone(),
            sha,
            args: variant.args.clone(),
            past_sessions: variant.past_sessions,
            tools: variant.tools.clone(),
            earlier_trust: variant.earlier_trust.clone(),
            driver: variant.driver.clone().unwrap_or_else(|| "exec".into()),
            approve: variant.approve.clone(),
        });
    }
    check_past_sessions(&variants, &tasks)?;
    check_tools(&variants)?;
    check_drivers(&variants, &tasks)?;

    // Keys the runs inherit from koda's keystore. Names only ever reach
    // the log and meta.json; the values go straight into the child's
    // environment.
    let inherited = keys::keys_for_child(&opts.keystore)?;
    let key_names: Vec<&String> = inherited.keys().collect();
    if !key_names.is_empty() {
        eprintln!(
            "keys from koda keystore {}: {}",
            opts.keystore.display(),
            key_names
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    for (name, value) in &inherited {
        if keys::looks_wrong(name, value) {
            eprintln!(
                "warning: the keystore value for {name} doesn't look like an API key \
                 (whitespace, too short, or the wrong prefix); fix it with koda's /key command"
            );
        }
    }

    let stamp = util::utc_stamp();
    let out = opts.root.join("results").join(&run.name).join(&stamp);
    std::fs::create_dir_all(&out)?;
    let meta = json!({
        "run": run.name,
        "started": stamp,
        "keys_from_keystore": key_names,
        "tasks": tasks.iter().map(|t| t.id()).collect::<Vec<_>>(),
        "variants": variants.iter().map(|v| json!({
            "name": v.name, "bin": v.bin, "version": v.version,
            "ref": v.git_ref, "sha": v.sha, "args": v.args,
            "past_sessions": v.is_koda().then(|| v.past_sessions.label()),
            "tools": (!v.tools.is_empty()).then_some(&v.tools),
            "earlier_trust": v.earlier_trust,
            "driver": v.driver,
        })).collect::<Vec<_>>(),
        // Task projects have no toolchain pin of their own, so they build
        // with rustup's default.
        "rustc": command_line(Command::new("rustc").arg("--version").current_dir(util::home())).ok(),
        "jobs": concurrency,
        "order": run.order.label(),
        "memory": memory_label,
        // The pinned file itself, since it can change after the run.
        "memory_text": match &memory {
            Memory::Pinned(text) => Some(text),
            _ => None,
        },
        "run_file": text,
    });
    std::fs::write(out.join("meta.json"), serde_json::to_string_pretty(&meta)?)?;

    // Every run works in a folder of its own under `work/apart`, which
    // nobody can list, by a name nobody can guess: the path says nothing of
    // the run, the task, the variant, the model or the repeat, and no run
    // finds another. The rows keep which folder was whose.
    let apart = util::apart_root()?;
    let off_limits = places_off_limits(opts);
    // Each task's seed build, made from its start state if it never was.
    for task in &tasks {
        if crate::seed::ensure(task, &opts.koda_repo)?.is_none() {
            eprintln!("{}: {}", task.id(), crate::seed::COLD);
        }
    }
    let mut results = File::create(out.join("results.jsonl"))?;

    // Every run, in the order a sequential pass would take them: task by
    // task, and within a task as the run file's `order` says.
    let mut jobs = Vec::new();
    for task in &tasks {
        for (variant, model, repeat) in
            run.order
                .of_task(variants.len(), run.models.len(), run.repeats)
        {
            let (variant, model) = (&variants[variant], &run.models[model]);
            let slot = format!("{}.{}.r{repeat}", variant.name, model.name);
            let art = out.join(task.id()).join(&slot);
            std::fs::create_dir_all(&art)?;
            let work = apart.join(util::unguessable());
            let side = apart.join(util::unguessable());
            jobs.push(Job {
                n: jobs.len() + 1,
                task,
                variant,
                model,
                repeat,
                slot,
                art,
                work,
                side,
                off_limits: &off_limits,
                wall_secs: run.wall_secs.unwrap_or(task.spec.limits.wall_secs),
                trust: run.trust.as_deref().unwrap_or(&task.spec.run.trust),
                memory: &memory,
                memory_label: &memory_label,
                concurrency,
            });
        }
    }
    let total = jobs.len();
    let mut tally: BTreeMap<(String, String), (u32, u32)> = BTreeMap::new();

    let mut finish = |job: &Job, mut row: Value| -> Result<()> {
        row["artifacts"] = json!(job.art.strip_prefix(&out).unwrap_or(&job.art));
        // The folder's name says nothing, so the row says which run's it
        // was: where `--keep-work` left the project.
        row["work"] = json!(job.work);
        writeln!(results, "{row}")?;
        results.flush()?;
        if let Some(pass) = row["pass"].as_bool() {
            let entry = tally
                .entry((job.variant.name.clone(), job.model.name.clone()))
                .or_default();
            entry.0 += u32::from(pass);
            entry.1 += 1;
        }
        if !opts.keep_work {
            let _ = std::fs::remove_dir_all(&job.work);
        }
        let _ = std::fs::remove_dir_all(&job.side);
        Ok(())
    };
    // Set by the first failed cleanup. What that run left may still be
    // running, so nothing starts or is graded after it.
    let stop = AtomicBool::new(false);

    if concurrency <= 1 {
        for job in &jobs {
            eprint!("[{}/{total}] {} {} ... ", job.n, job.task.id(), job.slot);
            let row = job.execute(opts, &inherited, &stop);
            eprintln!("{}", describe(&row));
            finish(job, row)?;
            if stop.load(Ordering::SeqCst) {
                break;
            }
        }
    } else {
        // A pool of `jobs` workers pulling from one queue; the main thread
        // records rows as they complete, so results.jsonl is in completion
        // order. Rows carry their own task/variant/model/repeat, and the
        // report never assumes an order.
        let workers = concurrency.min(total);
        eprintln!("running {total} runs, {workers} at a time");
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (tx, rx) = std::sync::mpsc::channel::<(usize, Value)>();
        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..workers {
                let tx = tx.clone();
                let (jobs, next, inherited, stop) = (&jobs, &next, &inherited, &stop);
                scope.spawn(move || {
                    while !stop.load(Ordering::SeqCst) {
                        let i = next.fetch_add(1, Ordering::SeqCst);
                        let Some(job) = jobs.get(i) else { break };
                        eprintln!(
                            "[{}/{total}] {} {} ... started",
                            job.n,
                            job.task.id(),
                            job.slot
                        );
                        let row = job.execute(opts, inherited, stop);
                        if tx.send((i, row)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            for (i, row) in rx {
                let job = &jobs[i];
                eprintln!(
                    "[{}/{total}] {} {} ... {}",
                    job.n,
                    job.task.id(),
                    job.slot,
                    describe(&row)
                );
                finish(job, row)?;
            }
            Ok(())
        })?;
    }
    if stop.load(Ordering::SeqCst) {
        bail!("stopping the run: a cleanup failed, see harness_error in results.jsonl");
    }

    for ((variant, model), (passed, ran)) in &tally {
        println!("{variant} / {model}: {passed} of {ran} passed");
    }
    Ok(out)
}

/// Where answers live that a run's agent can reach and the harness can't
/// hide (`outside.rs`): this repository, with the tasks' solutions and
/// hidden tests and earlier runs' results; the harness's cache; and the koda
/// checkout, whose history has every history task's fix. A repository's
/// other worktrees are the same repository at another path, so each counts
/// with it.
fn places_off_limits(opts: &Options) -> Vec<(PathBuf, &'static str)> {
    let mut places: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut add = |path: PathBuf, name: &'static str| {
        if !places.iter().any(|(p, _)| *p == path) {
            places.push((path, name));
        }
    };
    for (repo, name) in [
        (&opts.root, "the eval repository"),
        (&opts.koda_repo, "the koda checkout"),
    ] {
        add(repo.clone(), name);
        for worktree in worktrees(repo) {
            add(worktree, name);
        }
    }
    add(util::cache_dir(), "the harness cache");
    places
}

/// Every worktree of the repository `repo` is in, as git lists them; none
/// when it isn't a repository.
fn worktrees(repo: &Path) -> Vec<PathBuf> {
    let listed = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["worktree", "list", "--porcelain"])
        .output();
    let Ok(out) = listed else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect()
}

/// One task × variant × model × repeat, with its directories decided.
struct Job<'a> {
    /// 1-based position in the sequential order, for the progress lines.
    n: usize,
    task: &'a Task,
    variant: &'a Built,
    model: &'a Model,
    repeat: u32,
    slot: String,
    art: PathBuf,
    /// The run's own folder: its project, its config directory and any
    /// other project an earlier session ran in.
    work: PathBuf,
    /// The harness's folder for the run, which the agent is never told of:
    /// what the run needs and the agent shouldn't find beside its project.
    side: PathBuf,
    off_limits: &'a [(PathBuf, &'static str)],
    /// The effective wall-clock limit: the run file's override, else the
    /// task's own.
    wall_secs: u64,
    /// The effective trust mode: the run file's override, else the task's.
    trust: &'a str,
    memory: &'a Memory,
    memory_label: &'a str,
    /// Runs executed at once, recorded on the row.
    concurrency: usize,
}

impl Job<'_> {
    /// Run it and return its results row. A harness failure (not the
    /// agent's) becomes a row with `pass: null`, so it stays out of the
    /// pass counts but is not lost.
    fn execute(&self, opts: &Options, keys: &BTreeMap<String, String>, stop: &AtomicBool) -> Value {
        let one = RunOne {
            task: self.task,
            variant: &self.variant.name,
            bin: &self.variant.bin,
            args: &self.variant.args,
            past_sessions: self.variant.is_koda().then_some(self.variant.past_sessions),
            tools: &self.variant.tools,
            earlier_trust: self.variant.earlier_trust.as_deref(),
            serve: (self.variant.driver == "serve" || self.task.needs_serve())
                .then_some(&self.variant.approve[..]),
            version: &self.variant.version,
            keeps_cwd: self.variant.keeps_cwd(),
            model: self.model,
            repeat: self.repeat,
            art: &self.art,
            work: &self.work,
            side: &self.side,
            off_limits: self.off_limits,
            koda_repo: &opts.koda_repo,
            keys,
            wall_secs: self.wall_secs,
            trust: self.trust,
            jobs: self.concurrency,
            memory: self.memory,
            memory_label: self.memory_label,
            stop,
        };
        match one.run() {
            // Grading can't be interrupted, so what a failed cleanup left may
            // have run alongside it. Keep the evidence, but not the score.
            Ok(mut row) if stop.load(Ordering::SeqCst) => {
                row["pass"] = Value::Null;
                row["harness_error"] = json!("not trusted: a cleanup failed during this run");
                row
            }
            Ok(row) => row,
            Err(e) => {
                if e.is::<proc::CleanupFailed>() {
                    stop.store(true, Ordering::SeqCst);
                }
                json!({
                    "task": self.task.id(), "variant": self.variant.name,
                    "model": self.model.name, "repeat": self.repeat,
                    "pass": null, "harness_error": format!("{e:#}"),
                })
            }
        }
    }
}

fn validate(run: &RunFile) -> Result<()> {
    if run.variants.is_empty() || run.models.is_empty() {
        bail!(
            "run {:?} needs at least one variant and one model",
            run.name
        );
    }
    if run.repeats == 0 {
        bail!("run {:?}: repeats must be at least 1", run.name);
    }
    if run.jobs == Some(0) {
        bail!("run {:?}: jobs must be at least 1", run.name);
    }
    if let Some(trust) = &run.trust
        && !crate::task::TRUST_MODES.contains(&trust.as_str())
    {
        bail!(
            "run {:?}: trust {trust:?} must be one of {}",
            run.name,
            crate::task::TRUST_MODES.join(", ")
        );
    }
    for variant in &run.variants {
        if let Some(driver) = &variant.driver
            && !crate::task::DRIVERS.contains(&driver.as_str())
        {
            bail!(
                "run {:?}: variant {:?}: driver {driver:?} must be one of {}",
                run.name,
                variant.name,
                crate::task::DRIVERS.join(", ")
            );
        }
        for (i, rule) in variant.approve.iter().enumerate() {
            rule.validate().with_context(|| {
                format!(
                    "run {:?}: variant {:?}: approve[{i}]",
                    run.name, variant.name
                )
            })?;
        }
        if let Some(trust) = &variant.earlier_trust
            && !crate::task::EARLIER_TRUST_MODES.contains(&trust.as_str())
        {
            bail!(
                "run {:?}: variant {:?}: earlier_trust {trust:?} must be one of {}",
                run.name,
                variant.name,
                crate::task::EARLIER_TRUST_MODES.join(", ")
            );
        }
    }
    let mut names: Vec<&str> = run.variants.iter().map(|v| v.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() != run.variants.len() {
        bail!("run {:?}: variant names must be unique", run.name);
    }
    let mut names: Vec<&str> = run.models.iter().map(|m| m.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() != run.models.len() {
        bail!("run {:?}: model names must be unique", run.name);
    }
    Ok(())
}

struct RunOne<'a> {
    task: &'a Task,
    variant: &'a str,
    bin: &'a Path,
    /// The variant's extra flags.
    args: &'a [String],
    /// The variant's past-sessions arm; `None` for a peer's wrapper, which
    /// has no such thing.
    past_sessions: Option<PastSessions>,
    /// The variant's tool list; empty is koda's own.
    tools: &'a [String],
    /// The mode the variant holds every earlier session in, over each
    /// session's own; `None` leaves each as its task wrote it.
    earlier_trust: Option<&'a str>,
    /// The variant's approval rules when the graded session runs through
    /// `koda serve`; `None` runs it through `koda exec`.
    serve: Option<&'a [serve::ApproveRule]>,
    /// What the binary's `--version` printed.
    version: &'a str,
    /// Whether the agent's shell stays where a command left it
    /// ([`Built::keeps_cwd`]).
    keeps_cwd: bool,
    model: &'a Model,
    repeat: u32,
    art: &'a Path,
    work: &'a Path,
    side: &'a Path,
    off_limits: &'a [(PathBuf, &'static str)],
    koda_repo: &'a Path,
    /// API keys copied from koda's keystore, as `ENV_NAME -> value`.
    keys: &'a BTreeMap<String, String>,
    /// The effective wall-clock limit.
    wall_secs: u64,
    /// The effective trust mode.
    trust: &'a str,
    /// Runs executed at once, for the configuration identity.
    jobs: usize,
    /// The project's instructions, and their label for the row.
    memory: &'a Memory,
    memory_label: &'a str,
    /// Set when any run's cleanup failed.
    stop: &'a AtomicBool,
}

impl RunOne<'_> {
    /// One turn of the run: `koda exec …` (or a peer's wrapper) with
    /// `head` as its leading arguments. A follow-up turn appends to the
    /// first turn's transcript and stderr.
    fn turn(
        &self,
        head: &[&OsStr],
        project: &Path,
        config: &Path,
        arm: &[String],
        wall_secs: u64,
        append: bool,
    ) -> Result<proc::Finished> {
        let task = self.task;
        let open = |path: &Path| -> Result<File> {
            Ok(std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(append)
                .truncate(!append)
                .open(path)?)
        };
        let mut cmd = Command::new(self.bin);
        cmd.args(head)
            .args(["--json", "--mode", self.trust])
            .args(["--provider", &self.model.provider])
            .arg("--project-root")
            .arg(project)
            .stdin(Stdio::null())
            .stdout(open(&self.art.join("transcript.ndjson"))?)
            .stderr(open(&self.art.join("stderr.log"))?);
        self.environment(&mut cmd, project, config);
        if !task.spec.turns.is_empty() {
            // Tells a peer's wrapper to keep the session for `exec resume`.
            cmd.env("KODA_EVAL_TURNS", (task.spec.turns.len() + 1).to_string());
        }
        if let Some(model) = &self.model.model {
            cmd.args(["--model", model]);
        }
        cmd.args(self.args).args(arm);
        if let Some(url) = &self.model.base_url {
            cmd.args(["--base-url", url]);
        }
        self.settings(&mut cmd)?;
        proc::run_with_limit(&mut cmd, Duration::from_secs(wall_secs))
    }

    /// What every koda process of the run starts with, the graded session
    /// and the earlier ones alike: `folder` to work in, with its own build
    /// directory, and the run's config directory and environment.
    fn environment(&self, cmd: &mut Command, folder: &Path, config: &Path) {
        // What the harness's own shell and cargo set says where the harness
        // was started and from which checkout: nothing an agent should
        // carry in its environment.
        for (name, _) in std::env::vars_os() {
            let name_text = name.to_string_lossy();
            if HARNESS_ENV.contains(&&*name_text)
                || HARNESS_ENV_PREFIXES
                    .iter()
                    .any(|p| name_text.starts_with(p))
            {
                cmd.env_remove(&name);
            }
        }
        cmd.current_dir(folder)
            // A fresh config dir: its own database (so no stored keys and
            // no session history but the task's own earlier sessions), no
            // global instructions, no user skills.
            .env("XDG_CONFIG_HOME", config)
            // In the folder, where every agent's sandbox can write it.
            .env("CARGO_TARGET_DIR", project::target_dir(folder))
            // The run file, not the shell, picks the model and mode.
            .env_remove("KODA_PROVIDER")
            .env_remove("KODA_MODEL")
            .env_remove("KODA_BASE_URL")
            .env_remove("KODA_MODE")
            .env_remove("KODA_MAX_CONTEXT_TOKENS")
            .env_remove("KODA_REASONING_EFFORT")
            // Debug text is the evidence for a failed row; a model's own
            // `env` can still override this. It sets the log file's level:
            // koda writes one only when `log_dir` asks (below).
            .env("RUST_LOG", "koda_core=debug,koda_cli=info")
            .envs(self.keys)
            .envs(&self.model.env);
    }

    /// The settings every koda process of the run takes as flags, not
    /// environment: koda reads its settings from flags and config.toml
    /// (lijunzh/koda, CF-3).
    fn settings(&self, cmd: &mut Command) -> Result<()> {
        let task = self.task;
        if let Some(tokens) = task.spec.run.max_context_tokens.or(window_of(self.model)) {
            cmd.args(["--max-context-tokens", &tokens.to_string()]);
        }
        if let Some(effort) = &self.model.reasoning_effort {
            cmd.args(["--reasoning-effort", effort]);
        }
        // The servers run from a copy of the task's folder on the harness's
        // side of the run, so neither the config file's path nor a server's
        // command line names the task, and neither is beside the project.
        if !task.spec.run.mcp.is_empty() {
            let copy = self.side.join("task");
            if !copy.exists() {
                project::copy_tree(&task.dir, &copy)?;
            }
            let mcp = task.mcp_config(&copy)?;
            let path = self.side.join("mcp.json");
            std::fs::write(&path, serde_json::to_string_pretty(&mcp)?)?;
            cmd.arg("--mcp-config").arg(&path);
        }
        Ok(())
    }

    /// Hold the task's earlier sessions, in order, each on a
    /// `koda serve --stdio` of its own in the run's config directory, with
    /// the run's model. Stops at the first that fails: the sessions after it
    /// would start from a past that didn't happen.
    fn earlier_sessions(&self, project: &Path, config: &Path) -> Result<EarlierSessions> {
        let task = self.task;
        for (name, from) in task.earlier_folders() {
            project::materialize_folder(&from, &self.work.join(name))
                .with_context(|| format!("earlier folder {name}"))?;
        }
        let mut all = EarlierSessions::default();
        for (i, session) in task.spec.earlier.iter().enumerate() {
            let n = i + 1;
            let folder = match &session.folder {
                Some(name) => self.work.join(name),
                None => project.to_path_buf(),
            };
            // The variant's mode for earlier sessions, else the task's.
            let trust = self.earlier_trust.unwrap_or(&session.trust);
            // What the session finds in its folder, to tell afterwards what
            // it changed there. Taken on the harness's side of the run: the
            // folder itself, its git state included, is left as it is.
            let scratch = self.side.join(format!("earlier-{n}"));
            let before = project::snapshot(&folder, &scratch)
                .with_context(|| format!("earlier session {n}: read its folder before it"))?;
            let mut serve = Command::new(self.bin);
            serve
                .args(["serve", "--stdio", "--mode", trust])
                .arg("--project-root")
                .arg(&folder)
                .stderr(File::create(
                    self.art.join(format!("earlier-{n}.stderr.log")),
                )?);
            self.environment(&mut serve, &folder, config);
            self.settings(&mut serve)?;
            let stream = self.art.join(format!("earlier-{n}.ndjson"));
            let script = earlier::Script {
                cwd: &folder,
                provider: &self.model.provider,
                model: self.model.model.as_deref(),
                base_url: self.model.base_url.as_deref(),
                prompts: std::iter::once(session.prompt.as_str())
                    .chain(session.turns.iter().map(|t| t.prompt.as_str()))
                    .collect(),
                limit: Duration::from_secs(session.wall_secs),
                stream: &stream,
            };
            let ended = earlier::run(&mut serve, &script)?;
            all.wall_ms += ended.wall_ms;
            all.usage.add(&ended.usage);
            // What it changed in its folder: a session that may write can
            // put what it was told into a file, where the graded session
            // reads it without a search.
            let after = project::snapshot(&folder, &scratch)
                .with_context(|| format!("earlier session {n}: read its folder after it"))?;
            let (changed, paths) = project::changes_between(
                &folder,
                &scratch,
                &before,
                &after,
                &self.art.join(format!("earlier-{n}.diff.patch")),
            )
            .with_context(|| format!("earlier session {n}: what it changed"))?;
            let failure = ended.failure.clone();
            all.sessions.push(json!({
                "n": n,
                "folder": session.folder,
                "trust": trust,
                "wall_secs": session.wall_secs,
                "outcome": ended,
                "changed": {
                    "files": changed.files,
                    "insertions": changed.insertions,
                    "deletions": changed.deletions,
                    "paths": paths.iter().take(CHANGED_PATHS_KEPT).collect::<Vec<_>>(),
                },
            }));
            if let Some(why) = failure {
                all.failure = Some(format!("earlier session {n} failed: {why}"));
                break;
            }
        }
        Ok(all)
    }

    /// The graded session through `koda exec … --json`, and each follow-up
    /// turn through `koda exec resume`.
    fn exec_session(
        &self,
        project: &Path,
        config: &Path,
        arm: &[String],
        transcript_path: &Path,
    ) -> Result<proc::Finished> {
        let task = self.task;
        let first = [OsStr::new("exec"), OsStr::new(&task.spec.prompt)];
        let mut agent = self.turn(&first, project, config, arm, self.wall_secs, false)?;
        // A multi-turn task: each follow-up resumes the session the first
        // turn opened, until a turn fails or the time is spent. The wall
        // limit covers every turn together.
        let mut elapsed = agent.elapsed;
        for turn in &task.spec.turns {
            if agent.timed_out || agent.exit != Some(0) {
                break;
            }
            let so_far = Transcript::read(transcript_path)?;
            let Some(id) = so_far
                .summary
                .as_ref()
                .and_then(|s| s["session_id"].as_str())
            else {
                break;
            };
            let left = self.wall_secs.saturating_sub(elapsed.as_secs());
            if left == 0 {
                break;
            }
            let args = [
                OsStr::new("exec"),
                OsStr::new("resume"),
                OsStr::new(id),
                OsStr::new(&turn.prompt),
            ];
            agent = self.turn(&args, project, config, arm, left, true)?;
            elapsed += agent.elapsed;
        }
        agent.elapsed = elapsed;
        Ok(agent)
    }

    /// The graded session through `koda serve`, as an app holds it
    /// (`serve.rs`): over stdio, or on a socket in the run's config folder
    /// when a step restarts the server. The server gets what `koda exec`
    /// would: the run's folder, mode, settings, flags and environment.
    fn serve_session(
        &self,
        project: &Path,
        config: &Path,
        arm: &[String],
        rules: &[serve::ApproveRule],
    ) -> Result<serve::Ended> {
        let task = self.task;
        let transport = if task.spec.serve.restarts() {
            serve::Transport::Socket
        } else {
            serve::Transport::Stdio
        };
        // Where `koda serve` would put it in the run's config folder; a
        // Unix socket's path has to fit in about a hundred bytes (104 on
        // macOS), so a deep run folder gets one in a private folder of the
        // system's temporary directory instead, removed afterwards.
        let mut socket = config.join("koda").join("serve").join("koda.sock");
        let mut short = None;
        if transport == serve::Transport::Socket && socket.as_os_str().len() > SOCKET_PATH_MAX {
            let dir = std::env::temp_dir().join(format!("ke-{}", util::unguessable()));
            std::fs::create_dir(&dir)?;
            std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            socket = dir.join("koda.sock");
            short = Some(dir);
        }
        // A restart's grace for background work, read once as the server
        // starts (lijunzh/koda#2047); a build from before it reports the
        // key as unknown and keeps its minute.
        if let Some(grace) = task.spec.serve.grace_secs() {
            let file = config.join("koda").join("config.toml");
            let mut text = std::fs::read_to_string(&file).unwrap_or_default();
            text.push_str(&format!("shutdown_grace_secs = {grace}\n"));
            std::fs::write(&file, text)?;
        }
        let stderr = self.art.join("stderr.log");
        let server = || -> Result<Command> {
            let log = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&stderr)?;
            let mut cmd = Command::new(self.bin);
            cmd.arg("serve");
            match transport {
                serve::Transport::Stdio => {
                    cmd.arg("--stdio");
                }
                serve::Transport::Socket => {
                    cmd.arg("--listen")
                        .arg(format!("unix://{}", socket.display()))
                        .stdout(log.try_clone()?);
                }
            }
            cmd.args(["--mode", self.trust])
                .arg("--project-root")
                .arg(project)
                .stderr(log);
            self.environment(&mut cmd, project, config);
            cmd.args(self.args).args(arm);
            self.settings(&mut cmd)?;
            Ok(cmd)
        };
        let script = serve::Script {
            cwd: project,
            provider: &self.model.provider,
            model: self.model.model.as_deref(),
            base_url: self.model.base_url.as_deref(),
            prompts: std::iter::once(task.spec.prompt.as_str())
                .chain(task.spec.turns.iter().map(|t| t.prompt.as_str()))
                .collect(),
            limit: Duration::from_secs(self.wall_secs),
            transcript: &self.art.join("transcript.ndjson"),
            rules: task.spec.serve.approve.iter().chain(rules).collect(),
            answers: &task.spec.serve.answer,
            steps: &task.spec.serve.steps,
            transport,
            socket: &socket,
            for_update: self.version.strip_prefix("koda ").unwrap_or(self.version),
        };
        let ended = serve::run(&server, &script);
        if let Some(dir) = short {
            let _ = std::fs::remove_dir_all(dir);
        }
        ended
    }

    /// What this row was measured under, so rows from different run files
    /// compare.
    fn config(&self) -> Value {
        let task = self.task;
        json!({
            "engine": engine_of(self.model),
            "window": task.spec.run.max_context_tokens.or(window_of(self.model)),
            "wall_secs": self.wall_secs,
            "trust": self.trust,
            "jobs": self.jobs,
            "memory": self.memory_label,
            "past_sessions": self.past_sessions.map(PastSessions::label),
            "tools": (!self.tools.is_empty()).then_some(self.tools),
            "earlier_trust": self.earlier_trust,
            "driver": if self.serve.is_some() { "serve" } else { "exec" },
            "cluster": task.spec.cluster,
            "grade": task.spec.grade,
        })
    }

    fn run(&self) -> Result<Value> {
        let task = self.task;
        // What is in `/tmp` from before now isn't this run's.
        let began = std::time::SystemTime::now();
        let project = self.work.join("project");
        let config = self.work.join("config");
        std::fs::create_dir_all(&config)?;
        write_koda_config(&config)?;
        project::materialize_with(task, Stage::Start, self.koda_repo, &project, self.memory)?;
        // In the project, where every agent's sandbox can write it. It
        // starts as a clone of the task's seed: a build of the start state,
        // with nothing in it from the solution, the hidden tests or
        // another run (`seed.rs`).
        let target = project::target_dir(&project);
        if let Some(seed) = crate::seed::ensure(task, self.koda_repo)? {
            project::seed_target(&seed, &target)?;
        }

        // What happened before the graded session, if the task says
        // anything did. It has its own time limits and its own artifacts,
        // and whatever it changed in the project is where the graded
        // session starts.
        let earlier = if task.spec.earlier.is_empty() {
            None
        } else {
            let earlier = self.earlier_sessions(&project, &config)?;
            // The earlier sessions' log lines aren't the graded session's.
            keep_koda_log(&config, self.art, EARLIER_LOG, true);
            if let Some(why) = &earlier.failure {
                // Nothing to grade: the graded session would start from a
                // past the task didn't describe. Not the model failing the
                // task, and the failure says so.
                keep_koda_db(&config, self.art);
                return Ok(json!({
                    "task": task.id(),
                    "variant": self.variant,
                    "model": self.model.name,
                    "repeat": self.repeat,
                    "pass": false,
                    "failure": why,
                    "config": self.config(),
                    "agent": { "exit": null, "timed_out": false, "wall_ms": 0 },
                    "earlier": earlier,
                }));
            }
            project::absorb_into_start(&project)?;
            Some(earlier)
        };
        let mut arm = match self.past_sessions {
            Some(arm) => arm.apply(&config)?,
            None => Vec::new(),
        };
        arm.extend(apply_tools(self.tools, &config)?);
        // Where the graded session starts: the diff is taken against it.
        let start = project::head(&project)?;

        let transcript_path = self.art.join("transcript.ndjson");
        let mut held = None;
        let agent = if let Some(rules) = self.serve {
            let ended = self.serve_session(&project, &config, &arm, rules)?;
            let agent = proc::Finished {
                exit: ended.exit,
                timed_out: ended.timed_out,
                elapsed: ended.elapsed,
            };
            held = Some(ended);
            agent
        } else {
            self.exec_session(&project, &config, &arm, &transcript_path)?
        };
        // koda's own log says why a turn failed ("LLM inference failed" on
        // stderr doesn't). Keep it with the run's other evidence.
        keep_koda_log(&config, self.art, "koda.log", false);
        keep_koda_db(&config, self.art);

        // Koda's stream is read once, here; grading and regrading use the
        // record.
        let transcript = Transcript::read(&transcript_path)?;
        transcript.save(&self.art.join(crate::transcript::RECORD_FILE))?;
        let diff = project::capture_diff_since(&project, &start, &self.art.join("diff.patch"))?;
        if self.stop.load(Ordering::SeqCst) {
            bail!("not graded: another run's cleanup failed");
        }
        let hidden = if task.has_hidden() {
            Some(match project::inject_hidden(task, &project) {
                Ok(()) => check::run(task, &project, &target, &self.art.join("check.log"))?,
                Err(e) => check::not_run(&format!("hidden tests not added: {e:#}")),
            })
        } else {
            None
        };
        let check = check::evaluate(task, hidden, &transcript, Some(&diff));

        let (pass, failure) = verdict(&check, &transcript, agent.exit, agent.timed_out);
        let earlier_ids: Vec<&str> = earlier
            .iter()
            .flat_map(|e| &e.sessions)
            .filter_map(|s| s["outcome"]["session_id"].as_str())
            .collect();

        let mut row = json!({
            "task": task.id(),
            "variant": self.variant,
            "model": self.model.name,
            "repeat": self.repeat,
            "pass": pass,
            "failure": failure,
            "config": self.config(),
            // The graded session alone, as `summary` and `behaviour` are:
            // a task's earlier sessions are under `earlier`.
            "agent": {
                "exit": agent.exit,
                "timed_out": agent.timed_out,
                "wall_ms": agent.elapsed.as_millis() as u64,
            },
            "behaviour": self.behaviour(&transcript, &agent),
            "summary": transcript.summary.clone().or_else(|| summary_from_db(self.art, &earlier_ids)),
            "events": transcript.counts,
            "speed": transcript.speed(),
            "diff": diff,
            "check": check,
        });
        if let Some(earlier) = &earlier {
            row["earlier"] = json!(earlier);
        }
        if let Some(ended) = &held {
            // Koda refused what the driver needs, or the harness had
            // trouble: say so rather than "agent failed".
            if let (Some(why), false) = (&ended.failure, pass) {
                row["failure"] = json!(format!("serve: {why}"));
            }
            row["serve"] = json!(ended);
        }
        // What the agent reached that isn't its run's: a row that read where
        // answers live says nothing about the agent's work.
        let blind = util::sealed_folders();
        let shared = Path::new(SHARED_TMP);
        let bounds = |cwd: &Path| {
            crate::outside::Bounds::new(self.work, cwd, &blind, self.off_limits)
                .sharing(shared, began)
        };
        let mut outside = bounds(&project).scan(&transcript, self.keeps_cwd);
        let mut held_before = Vec::new();
        // The earlier sessions' agents looked around too, and what one of
        // them found it may have said where the graded session reads. Their
        // streams are koda's protocol, which the same reader takes.
        for (i, session) in task.spec.earlier.iter().enumerate() {
            let stream = self.art.join(format!("earlier-{}.ndjson", i + 1));
            let Ok(held) = Transcript::read(&stream) else {
                continue;
            };
            let folder = match &session.folder {
                Some(name) => self.work.join(name),
                None => project.clone(),
            };
            outside.extend(bounds(&folder).scan(&held, false).into_iter().map(|mut r| {
                r.earlier = Some(i + 1);
                r
            }));
            held_before.push(held);
        }
        // What the run left where the next one can read it: listed, not
        // removed (`outside::left_in`).
        let mut all: Vec<&Transcript> = held_before.iter().collect();
        all.push(&transcript);
        let mut not: Vec<&Path> = vec![self.work];
        not.extend(self.off_limits.iter().map(|(place, _)| place.as_path()));
        let left = crate::outside::left_in(shared, &all, began, &not);
        if !left.is_empty() {
            row["left_in_tmp"] = json!(left);
        }
        if let Some(first) = outside.first() {
            row["pass"] = Value::Null;
            row["harness_error"] = json!(format!(
                "not counted: the agent reached {} ({}, {} at event {}{}){}",
                first.place,
                first.path,
                first.tool,
                first.event,
                first
                    .earlier
                    .map_or(String::new(), |n| format!(" of earlier session {n}")),
                match outside.len() {
                    1 => String::new(),
                    n => format!(", and {} more", n - 1),
                }
            ));
            row["outside"] = json!(outside);
        }
        // Koda's deny list keeps a tool from being offered, but a call by
        // name still runs. A no-access run that reached past sessions
        // anyway measured the other arm.
        let reached = transcript.past_session_calls();
        if self.past_sessions == Some(PastSessions::NoAccess)
            && reached > 0
            && row["harness_error"].is_null()
        {
            row["pass"] = Value::Null;
            row["harness_error"] = json!(format!(
                "not a no-access run: the model called SearchSessions or ReadSession \
                 {reached} time(s) though neither was offered"
            ));
        }
        Ok(row)
    }
}

/// A run's earlier sessions, as its row's `earlier` records them: apart
/// from the graded session's time and tokens, which the row's own totals
/// stay.
#[derive(Debug, Default, serde::Serialize)]
struct EarlierSessions {
    /// Each session held, in order: the mode it ran in, how it went
    /// (`earlier::Ended`) and what it `changed` in its folder.
    sessions: Vec<Value>,
    /// Their wall time, added up.
    wall_ms: u64,
    /// Their tokens and model calls, added up.
    usage: earlier::Usage,
    /// Set when one failed; the run wasn't graded.
    failure: Option<String>,
}

/// The harness's own environment that no agent inherits: the folder it was
/// started in (this repository, as a rule), and what `cargo run` sets
/// about the harness's own crate.
const HARNESS_ENV: [&str; 4] = ["PWD", "OLDPWD", "_", "CARGO_PRIMARY_PACKAGE"];
const HARNESS_ENV_PREFIXES: [&str; 4] = [
    "CARGO_PKG_",
    "CARGO_MANIFEST_",
    "CARGO_BIN_",
    "CARGO_CRATE_",
];

/// The folder every run can write in and no run has to itself: agents park
/// files there by name, and the next run can read them (`outside.rs`).
/// The longest socket path used as it is: macOS takes 104 bytes, Linux 108.
const SOCKET_PATH_MAX: usize = 100;
const SHARED_TMP: &str = "/tmp";

/// Where the earlier sessions' part of koda's log goes.
const EARLIER_LOG: &str = "earlier.koda.log";

/// How many of the files an earlier session changed the row names; the
/// count and the patch have them all.
const CHANGED_PATHS_KEPT: usize = 20;

impl RunOne<'_> {
    /// The event stream's signals plus koda's log's. A log with nothing to
    /// read (none kept, or written before koda logged these lines) leaves
    /// its fields `null`.
    fn behaviour(&self, transcript: &Transcript, agent: &proc::Finished) -> Value {
        let mut behaviour = transcript.behaviour(agent.timed_out);
        let signals = klog::read(&self.art.join("koda.log")).unwrap_or_default();
        let wall_ms = agent.elapsed.as_millis() as u64;
        if let (Some(row), Value::Object(log)) = (
            behaviour.as_object_mut(),
            signals.to_json(
                self.task
                    .spec
                    .run
                    .max_context_tokens
                    .or(window_of(self.model)),
                wall_ms,
            ),
        ) {
            row.extend(log);
        }
        behaviour
    }
}

/// A graded run's pass and failure reason, from its check and how the agent
/// ended. Shared with `regrade`, so a regraded row reads like a fresh one.
pub(crate) fn verdict(
    check: &check::CheckOutcome,
    transcript: &Transcript,
    exit: Option<i32>,
    timed_out: bool,
) -> (bool, Option<String>) {
    // When koda itself failed (no model call, a provider error, a
    // crash), say so instead of blaming the untouched code.
    let agent_failed = timed_out || exit != Some(0) || transcript.turn_end_kind() == Some("error");
    // A protocol this reader doesn't know leaves the checks unreadable,
    // so a pass from them means nothing.
    let unsupported = transcript.unsupported_protocol();
    let pass = check.passed() && unsupported.is_none();
    let failure = if unsupported.is_some() {
        unsupported
    } else if pass {
        None
    } else if agent_failed && !timed_out {
        Some("agent failed".to_string())
    } else {
        Some(check.failure_kind())
    };
    (pass, failure)
}

/// The engine a model runs on: an explicit `engine`, else the provider
/// with the `base_url` host (`lm-studio@localhost:1234`), else the
/// provider alone (`anthropic`).
fn engine_of(model: &Model) -> String {
    if let Some(engine) = &model.engine {
        return engine.clone();
    }
    match model.base_url.as_deref().and_then(host_of) {
        Some(host) => format!("{}@{host}", model.provider),
        None => model.provider.clone(),
    }
}

/// `host[:port]` of a URL, without a URL parser.
fn host_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    (!host.is_empty()).then_some(host)
}

/// The context window the run file pins for the model, if any. `null`
/// means koda used the provider's own figure.
fn window_of(model: &Model) -> Option<u64> {
    model.max_context_tokens
}

/// Where the run's koda writes its log file: koda writes `koda.log` there
/// when `log_dir` is set (lijunzh/koda 6i-a).
fn koda_log_dir(config: &Path) -> PathBuf {
    config.join("koda").join("logs")
}

/// The hosts the run's koda reaches without asking: crates.io, which the
/// Rust tasks with dependencies (`tokio`) build from, as the Claude Code
/// wrapper's sandbox allows crates.io only. Koda has no built-in list since
/// its allow-list was emptied, and a run has nobody to ask.
const KODA_ALLOWED_HOSTS: &[&str] = &["crates.io", "index.crates.io", "static.crates.io"];

/// The run's koda `config.toml`. It asks for a log file: Koda's log
/// database keeps a session's newest 1,000 lines, and `klog` needs every
/// `model call`; the file has them all. And it allows
/// [`KODA_ALLOWED_HOSTS`]. Set in the file, not with `-c`: a koda from
/// before a key reports it as unknown in the file and runs on (writing
/// `koda-<pid>.log` as it always did, with its built-in list), where an
/// unknown `-c` key would stop it.
fn write_koda_config(config: &Path) -> Result<()> {
    let dir = config.join("koda");
    std::fs::create_dir_all(&dir)?;
    let path = koda_log_dir(config).display().to_string();
    let mut text = format!(
        "log_dir = {}\n\n[sandbox.network.domains]\n",
        toml::Value::String(path)
    );
    for host in KODA_ALLOWED_HOSTS {
        let host = toml::Value::String(host.to_string());
        text.push_str(&format!("{host} = \"allow\"\n"));
    }
    std::fs::write(dir.join("config.toml"), text)?;
    Ok(())
}

/// Copy koda's log file from the run's config dir into `art/<name>`:
/// `koda.log`, or the `koda-<pid>.log` files a koda from before its log
/// database wrote. With `take`, the log is removed from the config dir, so
/// what koda logs next starts a new file: the earlier sessions' lines stay
/// out of the graded session's signals. Best effort: a missing log is not
/// an error.
fn keep_koda_log(config: &Path, art: &Path, name: &str, take: bool) {
    let logs = koda_log_dir(config);
    let Ok(entries) = std::fs::read_dir(&logs) else {
        return;
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name();
        let file = file.to_string_lossy();
        if (file == "koda.log" || (file.starts_with("koda-") && file.ends_with(".log")))
            && let Ok(bytes) = std::fs::read(entry.path())
        {
            out.extend_from_slice(&bytes);
            if take {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    if !out.is_empty() {
        let _ = std::fs::write(art.join(name), out);
    }
}

/// Copy koda's database, with any WAL files a killed run left, into `art`.
/// It holds the whole conversation, compacted rows included. Best effort,
/// like the log.
fn keep_koda_db(config: &Path, art: &Path) {
    let Ok(entries) = std::fs::read_dir(config.join("koda").join("db")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("koda.db") {
            let _ = std::fs::copy(entry.path(), art.join(&name));
        }
    }
}

/// A stand-in summary for a run killed before it wrote its own, with the
/// usage koda stored. The run's config dir is fresh, so every row is this
/// run's, but for the task's `earlier` sessions, which are left out by id.
fn summary_from_db(art: &Path, earlier: &[&str]) -> Option<Value> {
    let conn = rusqlite::Connection::open_with_flags(
        art.join("koda.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .ok()?;
    let not_earlier = if earlier.is_empty() {
        String::new()
    } else {
        let marks = vec!["?"; earlier.len()].join(", ");
        format!(" AND session_id NOT IN ({marks})")
    };
    conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(prompt_tokens), 0), COALESCE(SUM(completion_tokens), 0),
                    COALESCE(SUM(cache_read_tokens), 0), COALESCE(SUM(cache_creation_tokens), 0),
                    COALESCE(SUM(thinking_tokens), 0), COUNT(*)
             FROM messages
             WHERE (prompt_tokens IS NOT NULL OR completion_tokens IS NOT NULL){not_earlier}"
        ),
        rusqlite::params_from_iter(earlier),
        |row| {
            Ok(json!({
                "usage_source": "database",
                "usage": {
                    "prompt_tokens": row.get::<_, i64>(0)?,
                    "completion_tokens": row.get::<_, i64>(1)?,
                    "cache_read_tokens": row.get::<_, i64>(2)?,
                    "cache_creation_tokens": row.get::<_, i64>(3)?,
                    "thinking_tokens": row.get::<_, i64>(4)?,
                    "api_calls": row.get::<_, i64>(5)?,
                },
            }))
        },
    )
    .ok()
}

/// One line for the terminal: outcome, time, tokens.
fn describe(row: &Value) -> String {
    if let Some(err) = row["harness_error"].as_str() {
        return format!("HARNESS ERROR: {err}");
    }
    let outcome = match row["pass"].as_bool() {
        Some(true) => "PASS".to_string(),
        _ => format!("FAIL ({})", row["failure"].as_str().unwrap_or("?")),
    };
    let secs = row["agent"]["wall_ms"].as_u64().unwrap_or(0) / 1000;
    let usage = &row["summary"]["usage"];
    let tokens = usage["prompt_tokens"].as_u64().unwrap_or(0)
        + usage["completion_tokens"].as_u64().unwrap_or(0);
    let timed_out = if row["agent"]["timed_out"].as_bool() == Some(true) {
        ", agent hit the time limit"
    } else {
        ""
    };
    let earlier = match row["earlier"]["wall_ms"].as_u64() {
        Some(ms) => {
            let usage = &row["earlier"]["usage"];
            let tokens = usage["prompt_tokens"].as_u64().unwrap_or(0)
                + usage["completion_tokens"].as_u64().unwrap_or(0);
            let held = row["earlier"]["sessions"].as_array();
            let sessions = held.map_or(0, Vec::len);
            let secs = ms / 1000;
            // The way besides a search that what they were told could have
            // reached the graded session, when it was open.
            let files: u64 = held
                .into_iter()
                .flatten()
                .filter_map(|s| s["changed"]["files"].as_u64())
                .sum();
            let mut routes = String::new();
            if files > 0 {
                routes.push_str(&format!(", {files} file(s) changed"));
            }
            format!(
                ", after {sessions} earlier session(s) ({}m{:02}s, {tokens} tokens{routes})",
                secs / 60,
                secs % 60
            )
        }
        None => String::new(),
    };
    format!(
        "{outcome}  {}m{:02}s  {tokens} tokens{timed_out}{earlier}",
        secs / 60,
        secs % 60
    )
}

fn command_line(cmd: &mut Command) -> Result<String> {
    let out = cmd.output()?;
    if !out.status.success() {
        bail!("exited with {}", out.status);
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both repositories count in every checkout: a linked worktree of the
    /// eval repository or of the koda checkout holds the same answers at
    /// another path.
    #[test]
    fn every_worktree_of_both_repositories_is_off_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = std::fs::canonicalize(tmp.path()).unwrap();
        let git = |dir: &Path, args: &[&str]| {
            let done = Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(done.status.success(), "git {args:?}");
        };
        for name in ["evals", "koda"] {
            let repo = tmp.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            git(&repo, &["init", "-q", "-b", "main"]);
            git(&repo, &["commit", "-q", "--allow-empty", "-m", "start"]);
            let linked = tmp.join(format!("{name}-linked"));
            git(
                &repo,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    "side",
                    linked.to_str().unwrap(),
                ],
            );
        }
        let opts = Options {
            root: tmp.join("evals"),
            koda_repo: tmp.join("koda"),
            keystore: tmp.join("none"),
            keep_work: false,
            jobs: None,
        };
        let places = places_off_limits(&opts);
        let named = |name: &str| -> Vec<PathBuf> {
            places
                .iter()
                .filter(|(_, n)| *n == name)
                .map(|(p, _)| p.clone())
                .collect()
        };
        assert_eq!(
            named("the eval repository"),
            [tmp.join("evals"), tmp.join("evals-linked")]
        );
        assert_eq!(
            named("the koda checkout"),
            [tmp.join("koda"), tmp.join("koda-linked")]
        );
        assert_eq!(named("the harness cache"), [util::cache_dir()]);
        // A folder that is no repository is still a place by itself.
        let opts = Options {
            koda_repo: tmp.join("nowhere"),
            ..opts
        };
        assert!(places_off_limits(&opts).contains(&(tmp.join("nowhere"), "the koda checkout")));
    }

    /// The run's koda is asked for a log file, in its `config.toml`, and
    /// the harness keeps `koda.log` from there; the file allows crates.io.
    #[test]
    fn the_run_asks_koda_for_a_log_file_and_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        write_koda_config(&config).unwrap();
        let file: toml::Table =
            toml::from_str(&std::fs::read_to_string(config.join("koda/config.toml")).unwrap())
                .unwrap();
        let logs = koda_log_dir(&config);
        assert_eq!(file["log_dir"].as_str(), Some(logs.to_str().unwrap()));
        let domains = file["sandbox"]["network"]["domains"].as_table().unwrap();
        for host in KODA_ALLOWED_HOSTS {
            assert_eq!(domains[*host].as_str(), Some("allow"), "{host}");
        }

        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("koda.log"), "model call purpose=\"turn\"\n").unwrap();
        let art = dir.path().join("art");
        std::fs::create_dir_all(&art).unwrap();
        keep_koda_log(&config, &art, "koda.log", false);
        let kept = std::fs::read_to_string(art.join("koda.log")).unwrap();
        assert!(kept.contains("model call"));

        // The earlier sessions' part is taken out, so the graded session's
        // log starts empty.
        keep_koda_log(&config, &art, EARLIER_LOG, true);
        assert!(art.join(EARLIER_LOG).is_file());
        assert!(!logs.join("koda.log").exists());
        std::fs::write(logs.join("koda.log"), "graded\n").unwrap();
        keep_koda_log(&config, &art, "koda.log", false);
        assert_eq!(
            std::fs::read_to_string(art.join("koda.log")).unwrap(),
            "graded\n"
        );
    }

    fn model(provider: &str, base_url: Option<&str>, engine: Option<&str>) -> Model {
        Model {
            name: "m".into(),
            provider: provider.into(),
            model: None,
            base_url: base_url.map(str::to_string),
            engine: engine.map(str::to_string),
            max_context_tokens: None,
            reasoning_effort: None,
            env: BTreeMap::new(),
        }
    }

    #[test]
    fn engine_is_the_provider_and_the_host_unless_named() {
        assert_eq!(engine_of(&model("anthropic", None, None)), "anthropic");
        assert_eq!(
            engine_of(&model("lm-studio", Some("http://localhost:1234/v1"), None)),
            "lm-studio@localhost:1234"
        );
        assert_eq!(
            engine_of(&model(
                "openai",
                Some("https://user:pw@api.example.com/v1/"),
                None
            )),
            "openai@api.example.com"
        );
        assert_eq!(
            engine_of(&model(
                "lm-studio",
                Some("http://localhost:1234/v1"),
                Some("mlx")
            )),
            "mlx"
        );
        assert_eq!(host_of("localhost:8080"), Some("localhost:8080"));
        assert_eq!(host_of("http:///v1"), None);
    }

    fn run_with_model(model_toml: &str) -> RunFile {
        toml::from_str(&format!(
            "name = \"r\"\n[[variants]]\nname = \"main\"\nbin = \"koda\"\n\
             [[models]]\nname = \"m\"\nprovider = \"lm-studio\"\n{model_toml}"
        ))
        .unwrap()
    }

    /// Older run files pin the window and effort in the model's `env`;
    /// they become fields, which go to every variant as flags.
    #[test]
    fn settings_in_env_become_fields() {
        let mut run = run_with_model(
            "env = { KODA_MAX_CONTEXT_TOKENS = \"131_072\", KODA_REASONING_EFFORT = \"high\", KODA_MOCK_RESPONSES = \"x\" }",
        );
        settings_from_env(&mut run).unwrap();
        let m = &run.models[0];
        assert_eq!(window_of(m), Some(131_072));
        assert_eq!(m.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(m.env.keys().collect::<Vec<_>>(), ["KODA_MOCK_RESPONSES"]);

        let mut run = run_with_model("max_context_tokens = 65536\nreasoning_effort = \"low\"");
        settings_from_env(&mut run).unwrap();
        assert_eq!(window_of(&run.models[0]), Some(65_536));
        assert_eq!(run.models[0].reasoning_effort.as_deref(), Some("low"));
    }

    #[test]
    fn a_bad_or_doubled_setting_is_refused() {
        let mut run = run_with_model("env = { KODA_MAX_CONTEXT_TOKENS = \"lots\" }");
        assert!(settings_from_env(&mut run).is_err());
        let mut run =
            run_with_model("max_context_tokens = 1\nenv = { KODA_MAX_CONTEXT_TOKENS = \"2\" }");
        assert!(settings_from_env(&mut run).is_err());
    }

    #[test]
    fn run_file_parses_with_defaults() {
        let run: RunFile = toml::from_str(
            r#"name = "smoke"
tags = ["kata"]
[[variants]]
name = "main"
bin = "~/repo/koda/target/release/koda"
[[models]]
name = "local"
provider = "lm-studio"
base_url = "http://localhost:1234/v1"
"#,
        )
        .unwrap();
        assert_eq!(run.repeats, 1);
        assert!(run.models[0].env.is_empty());
        validate(&run).unwrap();
    }

    #[test]
    fn run_file_jobs_is_optional_and_must_be_positive() {
        let parse = |jobs: &str| -> RunFile {
            toml::from_str(&format!(
                r#"
name = "x"
{jobs}
[[variants]]
name = "main"
[[models]]
name = "m"
provider = "anthropic"
"#
            ))
            .unwrap()
        };
        assert_eq!(parse("").jobs, None);
        assert_eq!(parse("jobs = 3").jobs, Some(3));
        validate(&parse("jobs = 3")).unwrap();
        assert!(validate(&parse("jobs = 0")).is_err());
    }

    /// Two variants, three repeats: grouped runs one variant out before
    /// the other starts; interleaved alternates them run by run.
    #[test]
    fn interleaved_order_alternates_the_variants_repeat_by_repeat() {
        let names = |order: Order, models: usize| -> Vec<String> {
            order
                .of_task(2, models, 3)
                .into_iter()
                .map(|(variant, model, repeat)| {
                    format!(
                        "{}{}r{repeat}",
                        ["control", "slim"][variant],
                        ["", "+m2"][model]
                    )
                })
                .collect()
        };
        assert_eq!(
            names(Order::Grouped, 1),
            [
                "controlr1",
                "controlr2",
                "controlr3",
                "slimr1",
                "slimr2",
                "slimr3"
            ]
        );
        assert_eq!(
            names(Order::Interleaved, 1),
            [
                "controlr1",
                "slimr1",
                "controlr2",
                "slimr2",
                "controlr3",
                "slimr3"
            ]
        );
        // With two models, repeat 1 of every variant and model still comes
        // before repeat 2 of any, and both orders hold the same runs.
        let interleaved = names(Order::Interleaved, 2);
        assert_eq!(
            interleaved[..4],
            ["controlr1", "control+m2r1", "slimr1", "slim+m2r1"]
        );
        let mut grouped = names(Order::Grouped, 2);
        let mut same = interleaved.clone();
        grouped.sort();
        same.sort();
        assert_eq!(grouped, same);
    }

    #[test]
    fn run_file_order_is_grouped_unless_it_says_interleaved() {
        let parse = |order: &str| {
            toml::from_str::<RunFile>(&format!(
                r#"
name = "x"
{order}
[[variants]]
name = "main"
[[models]]
name = "m"
provider = "anthropic"
"#
            ))
        };
        assert_eq!(parse("").unwrap().order, Order::Grouped);
        assert_eq!(parse(r#"order = "grouped""#).unwrap().order, Order::Grouped);
        let interleaved = parse(r#"order = "interleaved""#).unwrap().order;
        assert_eq!(interleaved, Order::Interleaved);
        assert_eq!(interleaved.label(), "interleaved");
        assert!(parse(r#"order = "shuffled""#).is_err());
    }

    #[test]
    fn run_file_wall_secs_defaults_to_none_and_parses() {
        let run: RunFile = toml::from_str(
            r#"
name = "x"
[[variants]]
name = "main"
[[models]]
name = "m"
provider = "anthropic"
"#,
        )
        .unwrap();
        assert_eq!(run.wall_secs, None);
        let run: RunFile = toml::from_str(
            r#"
name = "x"
wall_secs = 3600
[[variants]]
name = "main"
[[models]]
name = "m"
provider = "anthropic"
"#,
        )
        .unwrap();
        assert_eq!(run.wall_secs, Some(3600));
    }

    #[test]
    fn run_file_trust_overrides_and_is_checked() {
        let parse = |extra: &str| -> RunFile {
            toml::from_str(&format!(
                "name = \"x\"\n{extra}\n[[variants]]\nname = \"main\"\n[[models]]\nname = \"m\"\nprovider = \"anthropic\"\n"
            ))
            .unwrap()
        };
        assert_eq!(parse("").trust, None);
        let run = parse("trust = \"plan\"");
        assert_eq!(run.trust.as_deref(), Some("plan"));
        validate(&run).unwrap();
        assert!(validate(&parse("trust = \"yolo\"")).is_err());
    }

    #[test]
    fn memory_is_the_checkout_unless_the_run_file_says_otherwise() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("memory")).unwrap();
        std::fs::write(dir.path().join("memory/short.md"), "Build with cargo.\n").unwrap();
        std::fs::write(dir.path().join("memory/blank.md"), "\n").unwrap();

        let resolve = |v| resolve_memory(v, dir.path());
        assert_eq!(
            resolve(None).unwrap(),
            (Memory::Checkout, "checkout".into())
        );
        assert_eq!(
            resolve(Some("checkout")).unwrap(),
            (Memory::Checkout, "checkout".into())
        );
        assert_eq!(
            resolve(Some("none")).unwrap(),
            (Memory::Without, "none".into())
        );
        assert_eq!(
            resolve(Some("memory/short.md")).unwrap(),
            (
                Memory::Pinned("Build with cargo.\n".into()),
                "memory/short.md".into()
            )
        );
        assert!(resolve(Some("memory/missing.md")).is_err());
        assert!(resolve(Some("memory/blank.md")).is_err());

        let run: RunFile = toml::from_str(
            "name = \"x\"\nmemory = \"none\"\n[[variants]]\nname = \"v\"\n[[models]]\nname = \"m\"\nprovider = \"mock\"\n",
        )
        .unwrap();
        assert_eq!(run.memory.as_deref(), Some("none"));
    }

    #[test]
    fn a_variant_names_its_past_sessions_arm() {
        let parse = |extra: &str| {
            toml::from_str::<RunFile>(&format!(
                "name = \"x\"\n[[variants]]\nname = \"v\"\nbin = \"koda\"\n{extra}\n\
                 [[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\n"
            ))
        };
        let arm = |extra: &str| parse(extra).unwrap().variants[0].past_sessions;
        assert_eq!(arm(""), PastSessions::Search);
        assert_eq!(arm("past_sessions = \"search\""), PastSessions::Search);
        assert_eq!(arm("past_sessions = \"none\""), PastSessions::NoAccess);
        assert!(parse("past_sessions = \"memory\"").is_err());
        assert_eq!(
            (PastSessions::Search.label(), PastSessions::NoAccess.label()),
            ("search", "none")
        );
    }

    /// A variant may hold every earlier session in a mode of its own; the
    /// modes are the ones an earlier session takes.
    #[test]
    fn a_variant_names_the_mode_of_its_earlier_sessions() {
        let parse = |extra: &str| {
            toml::from_str::<RunFile>(&format!(
                "name = \"x\"\n[[variants]]\nname = \"v\"\nbin = \"koda\"\n{extra}\n\
                 [[models]]\nname = \"m\"\nprovider = \"llama-cpp\"\n"
            ))
            .unwrap()
        };
        let unset = parse("");
        assert_eq!(unset.variants[0].earlier_trust, None);
        validate(&unset).unwrap();
        for mode in ["auto", "plan"] {
            let run = parse(&format!("earlier_trust = {mode:?}"));
            assert_eq!(run.variants[0].earlier_trust.as_deref(), Some(mode));
            validate(&run).unwrap();
        }
        // The two arms that let earlier sessions write differ in the tools.
        let run = parse("earlier_trust = \"auto\"\npast_sessions = \"none\"");
        assert_eq!(run.variants[0].past_sessions, PastSessions::NoAccess);
        validate(&run).unwrap();
        let err = validate(&parse("earlier_trust = \"safe\"")).unwrap_err();
        assert!(
            format!("{err:#}").contains("earlier_trust \"safe\" must be one of plan, auto"),
            "{err:#}"
        );
    }

    /// The run files for the four arms are the two-by-two they say they
    /// are, on one koda build, over the four `past-sessions` tasks.
    #[test]
    fn the_four_arm_run_files_are_the_two_by_two() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let all = task::load_all(&root.join("tasks")).unwrap();
        for name in ["flashnext-past-sessions-files", "haiku-past-sessions-files"] {
            let text = std::fs::read_to_string(root.join(format!("runs/{name}.toml"))).unwrap();
            let run: RunFile = toml::from_str(&text).unwrap();
            validate(&run).unwrap();
            assert_eq!(run.name, name);
            let arms: Vec<(&str, PastSessions, Option<&str>)> = run
                .variants
                .iter()
                .map(|v| (v.name.as_str(), v.past_sessions, v.earlier_trust.as_deref()))
                .collect();
            assert_eq!(
                arms,
                [
                    ("search", PastSessions::Search, None),
                    ("no-access", PastSessions::NoAccess, None),
                    ("files", PastSessions::Search, Some("auto")),
                    ("files-only", PastSessions::NoAccess, Some("auto")),
                ],
                "{name}"
            );
            let refs: Vec<_> = run.variants.iter().map(|v| v.git_ref.as_deref()).collect();
            assert!(refs.iter().all(|r| r.is_some() && *r == refs[0]), "{name}");
            let tasks = task::select(&all, &run.tasks, &run.tags).unwrap();
            let ids: Vec<&str> = tasks.iter().map(|t| t.id()).collect();
            assert_eq!(
                ids,
                [
                    "memory-correction-wins",
                    "memory-other-project",
                    "memory-recall-decision",
                    "memory-recall-decision-control",
                ],
                "{name}"
            );
            // Every earlier session of the four is read-only as written:
            // it is the variant that lets the files arms' sessions write.
            assert!(
                tasks
                    .iter()
                    .flat_map(|t| &t.spec.earlier)
                    .all(|e| e.trust == "plan")
            );
            // A file's header says whether its arms have been run: neither
            // has, on a koda without notes.
            assert!(text.contains("NOT YET RUN"), "{name}");
        }
    }

    /// `search` changes nothing. `none` runs the graded session as an agent
    /// file in the run's config directory: koda's default agent with the two
    /// tools denied.
    #[test]
    fn the_no_access_arm_is_an_agent_file_with_a_deny_list() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        assert!(PastSessions::Search.apply(&config).unwrap().is_empty());
        assert!(!config.exists());

        let flags = PastSessions::NoAccess.apply(&config).unwrap();
        assert_eq!(flags, ["--agent", "plain-default"]);
        let file = config.join("koda/agents/plain-default.json");
        let agent: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(
            agent["disallowed_tools"],
            json!([
                "SearchSessions",
                "ReadSession",
                "SearchThreads",
                "ReadThread"
            ])
        );
        assert_eq!(agent["allowed_tools"], json!([]));
        assert_eq!(agent["trust"], "auto");
        assert!(
            agent["system_prompt"]
                .as_str()
                .is_some_and(|p| !p.is_empty())
        );
    }

    /// `tools` runs the graded session as koda's default agent with an allow
    /// list, and is refused on a peer or beside another agent file.
    #[test]
    fn a_variants_tools_are_an_agent_file_with_an_allow_list() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        assert!(apply_tools(&[], &config).unwrap().is_empty());
        assert!(!config.exists());

        let tools = ["Read".to_string(), "Bash".to_string()];
        let flags = apply_tools(&tools, &config).unwrap();
        assert_eq!(flags, ["--agent", "plain-default"]);
        let file = config.join("koda/agents/plain-default.json");
        let agent: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(agent["allowed_tools"], json!(["Read", "Bash"]));

        let with = |version: &str, arm, args: &[&str]| {
            let mut v = built(version, arm, args);
            v.tools = tools.to_vec();
            check_tools(&[v])
        };
        with("koda 0.9.4", PastSessions::Search, &[]).unwrap();
        assert!(with("claude-as-koda 2.1.346", PastSessions::Search, &[]).is_err());
        assert!(with("koda 0.9.4", PastSessions::NoAccess, &[]).is_err());
        assert!(with("koda 0.9.4", PastSessions::Search, &["--agent", "scout"]).is_err());
    }

    fn built(version: &str, past_sessions: PastSessions, args: &[&str]) -> Built {
        Built {
            name: "v".into(),
            bin: PathBuf::from("/bin/agent"),
            version: version.into(),
            git_ref: None,
            sha: None,
            args: args.iter().map(|a| a.to_string()).collect(),
            past_sessions,
            tools: Vec::new(),
            earlier_trust: None,
            driver: "exec".into(),
            approve: Vec::new(),
        }
    }

    /// The serve driver runs only on a koda new enough for it: a variant
    /// that asks for it, or a task whose steps need it, is refused on a
    /// peer's wrapper or an older koda before anything starts.
    #[test]
    fn the_serve_driver_is_refused_where_it_cant_run() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        for (rel, text) in [
            ("fixture/a.txt", ""),
            ("solution/a.txt", ""),
            ("hidden/should-pass.ndjson", ""),
            ("hidden/should-fail.ndjson", ""),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let toml = |more: &str| {
            format!(
                "id = \"k\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n\
                 [check]\n[[check.transcript]]\ntype = \"turn_end\"\nkind = \"complete\"\n{more}"
            )
        };
        std::fs::write(task_dir.join("task.toml"), toml("")).unwrap();
        let plain = Task::load(&task_dir).unwrap();
        std::fs::write(
            task_dir.join("task.toml"),
            toml("[[serve.steps]]\nwhen = { secs = 1 }\nmode = \"plan\"\n"),
        )
        .unwrap();
        let stepped = Task::load(&task_dir).unwrap();
        assert!(stepped.needs_serve() && !plain.needs_serve());

        let serving = |version: &str| {
            let mut v = built(version, PastSessions::Search, &[]);
            v.driver = "serve".into();
            v
        };
        check_drivers(&[serving("koda 0.8.9")], &[&plain, &stepped]).unwrap();
        check_drivers(&[built("koda 0.8.3", PastSessions::Search, &[])], &[&plain]).unwrap();
        let err = format!(
            "{:#}",
            check_drivers(&[serving("koda 0.8.8")], &[&plain]).unwrap_err()
        );
        assert!(err.contains("needs koda 0.8.9 or later"), "{err}");
        let err = format!(
            "{:#}",
            check_drivers(
                &[built("codex-cli 0.63.0", PastSessions::Search, &[])],
                &[&stepped]
            )
            .unwrap_err()
        );
        assert!(err.contains("task k runs through koda serve"), "{err}");

        // A step predicate needs the step it names.
        std::fs::write(
            task_dir.join("task.toml"),
            toml("[[check.transcript]]\ntype = \"unchanged_after_step\"\nstep = 1\n"),
        )
        .unwrap();
        let err = format!("{:#}", Task::load(&task_dir).unwrap_err());
        assert!(err.contains("reads serve step 1"), "{err}");
    }

    /// A peer agent has no store for earlier sessions, so neither an arm
    /// nor a task that starts with them runs on one.
    #[test]
    fn past_sessions_are_refused_where_they_cant_be_fair() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        for (rel, text) in [
            ("fixture/src/lib.rs", ""),
            ("solution/src/lib.rs", ""),
            ("hidden/t.rs", ""),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let toml = |earlier: &str| {
            format!(
                "id = \"k\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n\
                 [check]\nhidden = [{{ file = \"src/lib.rs\", test = \"hidden/t.rs\" }}]\n\
                 command = \"true\"\n{earlier}"
            )
        };
        std::fs::write(task_dir.join("task.toml"), toml("")).unwrap();
        let plain = Task::load(&task_dir).unwrap();
        std::fs::write(
            task_dir.join("task.toml"),
            toml("[[earlier]]\nprompt = \"note this\"\n"),
        )
        .unwrap();
        let seeded = Task::load(&task_dir).unwrap();

        let koda = built("koda 0.8.3", PastSessions::NoAccess, &[]);
        let codex = built("codex-cli 0.63.0", PastSessions::Search, &[]);
        assert!(koda.is_koda() && !codex.is_koda());
        check_past_sessions(&[koda], &[&plain, &seeded]).unwrap();
        check_past_sessions(std::slice::from_ref(&codex), &[&plain]).unwrap();

        let err = check_past_sessions(&[codex], &[&plain, &seeded]).unwrap_err();
        let err = format!("{err:#}");
        assert!(
            err.contains("task k starts with earlier sessions") && err.contains("codex-cli"),
            "{err}"
        );
        let err = check_past_sessions(
            &[built("2.1.0 (Claude Code)", PastSessions::NoAccess, &[])],
            &[&plain],
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("past_sessions is for koda variants"),
            "{err:#}"
        );
        let mut peer = built("codex-cli 0.63.0", PastSessions::Search, &[]);
        peer.earlier_trust = Some("auto".into());
        let err = check_past_sessions(&[peer], &[&plain]).unwrap_err();
        assert!(
            format!("{err:#}").contains("earlier_trust is for koda variants"),
            "{err:#}"
        );
        let mut koda = built("koda 0.8.3", PastSessions::NoAccess, &[]);
        koda.earlier_trust = Some("auto".into());
        check_past_sessions(&[koda], &[&plain, &seeded]).unwrap();
        let err = check_past_sessions(
            &[built(
                "koda 0.8.3",
                PastSessions::NoAccess,
                &["--agent", "scout"],
            )],
            &[&plain],
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("can't name an agent"),
            "{err:#}"
        );
    }

    /// A killed run's stand-in usage is the graded session's: the task's
    /// earlier sessions are in the same database, and are left out.
    #[test]
    fn a_killed_runs_usage_leaves_out_the_earlier_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let conn = rusqlite::Connection::open(dir.path().join("koda.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE messages (
                 session_id TEXT, prompt_tokens INTEGER, completion_tokens INTEGER,
                 cache_read_tokens INTEGER, cache_creation_tokens INTEGER,
                 thinking_tokens INTEGER);
             INSERT INTO messages VALUES ('earlier-1', 9000, 40, 0, NULL, 0),
                                         ('earlier-2', 9100, 50, 0, NULL, 0),
                                         ('graded', 100, 10, 5, NULL, 2);",
        )
        .unwrap();
        drop(conn);
        let summary = summary_from_db(dir.path(), &["earlier-1", "earlier-2"]).unwrap();
        assert_eq!(summary["usage"]["prompt_tokens"], 100);
        assert_eq!(summary["usage"]["api_calls"], 1);
        let all = summary_from_db(dir.path(), &[]).unwrap();
        assert_eq!(all["usage"]["prompt_tokens"], 18_200);
    }

    #[test]
    fn duplicate_variant_names_are_rejected() {
        let run: RunFile = toml::from_str(
            r#"name = "x"
[[variants]]
name = "a"
bin = "k"
[[variants]]
name = "a"
bin = "k2"
[[models]]
name = "m"
provider = "mock"
"#,
        )
        .unwrap();
        assert!(validate(&run).is_err());
    }

    #[test]
    fn a_killed_run_gets_its_usage_from_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let db_dir = config.join("koda").join("db");
        std::fs::create_dir_all(&db_dir).unwrap();
        let conn = rusqlite::Connection::open(db_dir.join("koda.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE messages (
                 prompt_tokens INTEGER, completion_tokens INTEGER,
                 cache_read_tokens INTEGER, cache_creation_tokens INTEGER,
                 thinking_tokens INTEGER);
             INSERT INTO messages VALUES (100, 10, 5, NULL, 2), (200, 20, NULL, NULL, NULL),
                                         (NULL, NULL, NULL, NULL, NULL);",
        )
        .unwrap();
        drop(conn);
        let art = dir.path().join("art");
        std::fs::create_dir_all(&art).unwrap();

        keep_koda_db(&config, &art);
        let summary = summary_from_db(&art, &[]).unwrap();

        assert_eq!(summary["usage_source"], "database");
        assert_eq!(summary["usage"]["prompt_tokens"], 300);
        assert_eq!(summary["usage"]["completion_tokens"], 30);
        assert_eq!(summary["usage"]["cache_read_tokens"], 5);
        assert_eq!(summary["usage"]["api_calls"], 2);
    }

    #[test]
    fn a_run_with_no_database_gets_no_summary() {
        let dir = tempfile::tempdir().unwrap();
        assert!(summary_from_db(dir.path(), &[]).is_none());
    }

    #[test]
    fn describes_a_row() {
        let mut row = json!({
            "pass": false, "failure": "hidden tests failed",
            "agent": {"wall_ms": 125_000, "timed_out": false},
            "summary": {"usage": {"prompt_tokens": 1000, "completion_tokens": 200}},
        });
        assert_eq!(
            describe(&row),
            "FAIL (hidden tests failed)  2m05s  1200 tokens"
        );
        // Earlier sessions are told apart from the graded session's totals.
        row["earlier"] = json!({
            "sessions": [{}, {}], "wall_ms": 61_000,
            "usage": {"prompt_tokens": 18_000, "completion_tokens": 90},
        });
        assert_eq!(
            describe(&row),
            "FAIL (hidden tests failed)  2m05s  1200 tokens, \
             after 2 earlier session(s) (1m01s, 18090 tokens)"
        );
        // What they changed is said when there is any.
        row["earlier"]["sessions"] = json!([{"changed": {"files": 0}}, {"changed": {"files": 3}}]);
        assert_eq!(
            describe(&row),
            "FAIL (hidden tests failed)  2m05s  1200 tokens, \
             after 2 earlier session(s) (1m01s, 18090 tokens, 3 file(s) changed)"
        );
    }
}
