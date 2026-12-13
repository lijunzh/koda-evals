//! A release replay's plan study: the same feature-sized task goes to a
//! planner on several models, a few times each, and each plan is scored by
//! script against what the release's history shows.
//!
//! The task is a replay (`replays/<name>`, built by `bin/replay-prepare`):
//! rebuild the features one koda release added, starting from that release
//! with the features taken out. Its `features.json` says which files each
//! feature's commit changed, so a plan can be scored without running it:
//! which features it puts side by side that met in the same files, whether
//! it orders the ones that build on each other, how well it foresaw each
//! piece's files, and how much of the work can run at once.
//!
//! A planner is one read-only `koda exec` (`--mode plan`), its answer held
//! to [`PLAN_SCHEMA`], in a copy of the starting repository that has none
//! of koda's later history. Paid planners need the maintainer's yes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::swarm::{self, Launch, Planner, Session};
use crate::{build, util};

// ---------------------------------------------------------------- run file

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Study {
    pub name: String,
    /// The replay's folder, from the eval repository's root.
    pub replay: PathBuf,
    /// The koda that runs the planners: a commit of the koda repository,
    /// not the release being rebuilt.
    pub agent: String,
    pub max_context_tokens: u64,
    /// Koda's `turn_token_budget` for a planner, the same for every model:
    /// near it koda tells the model to wrap up.
    pub turn_token_budget: u64,
    /// How many plans each planner writes.
    pub repeats: usize,
    /// The study's dollar limit: no run starts that could pass it.
    pub total_usd: f64,
    /// Features that build on one another: `[later, earlier]` pairs.
    #[serde(default)]
    pub builds_on: Vec<[String; 2]>,
    /// Features a plan should keep in one piece or in order, since the
    /// history shows them meeting in many files.
    #[serde(default)]
    pub cluster: Vec<String>,
    pub planners: BTreeMap<String, Planner>,
}

pub fn load(path: &Path) -> Result<Study> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

/// One feature of the replay, as `bin/replay-features` wrote it.
#[derive(Debug, Clone, Deserialize)]
pub struct Feature {
    pub id: String,
    /// Source files its commit changed, with the lines it added to each.
    pub source: BTreeMap<String, u64>,
    /// Those of `source` that the commit created.
    #[serde(default)]
    pub new: Vec<String>,
}

pub(crate) fn features(root: &Path, replay: &Path) -> Result<Vec<Feature>> {
    let path = root.join(replay).join("features.json");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

pub(crate) struct Dirs {
    /// Records: `~/.cache/koda-swarm/<name>`.
    pub(crate) root: PathBuf,
    /// Trees and checkouts: `/tmp/ks/<name>`.
    pub(crate) work: PathBuf,
}

impl Dirs {
    pub(crate) fn new(name: &str) -> Dirs {
        Dirs {
            root: util::home().join(".cache").join("koda-swarm").join(name),
            work: Path::new("/tmp/ks").join(name),
        }
    }
    pub(crate) fn tree(&self, which: &str) -> PathBuf {
        self.work.join("trees").join(which)
    }
    pub(crate) fn start(&self) -> PathBuf {
        self.tree("start")
    }
    fn run(&self, planner: &str, n: usize) -> PathBuf {
        self.root.join(planner).join(n.to_string())
    }
}

// ---------------------------------------------------------------- prompt

/// What a planner's last reply must be (`--output-schema`).
pub(crate) const PLAN_SCHEMA: &str = r#"{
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
        "required": ["id", "features", "files", "notes", "after"],
        "properties": {
          "id": {"type": "string"},
          "features": {"type": "array", "items": {"type": "string"}},
          "files": {"type": "array", "items": {"type": "string"}},
          "notes": {"type": "string"},
          "after": {"type": "array", "items": {"type": "string"}}
        }
      }
    }
  }
}"#;

/// The task every arm gets: the replay's `TASK.md`.
pub fn task_text(root: &Path, replay: &Path) -> Result<String> {
    let path = root.join(replay).join("TASK.md");
    std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))
}

pub(crate) fn planner_prompt(workers: usize, task: &str) -> String {
    format!(
        "Plan the work below for {workers} workers who run at the same time. Each worker has \
         its own copy of this repository and sees only its own piece and your notes for it; \
         they can't talk to each other. Read and search the repository as much as you need; \
         don't edit anything.\n\n\
         Answer with only a JSON object:\n\
         - `pieces`: each with an `id`; the `features` it covers, by the ids in the task; the \
         source `files` its worker will have to edit or create, as well as you can tell, as \
         paths from the repository's root (leave test files out); `notes` for its worker \
         (what to watch for, what other pieces do in the same files, names to agree on); and \
         `after`, the ids of pieces whose finished work is put into this piece's copy before \
         it starts. `after` makes a piece wait, so use it only where a piece needs another's \
         result.\n\
         - When a piece finishes, its work is merged with the pieces that finished before it. \
         Where two pieces that ran side by side changed the same part of a file, a merge \
         worker has to reconcile them, which costs time and can break either piece.\n\
         - Every feature in exactly one piece. A piece may hold several features. A piece may \
         also hold none, if it does groundwork that other pieces start `after`; its `notes` \
         then say exactly what.\n\
         - `rationale`: how you split the work and why.\n\n\
         Your token budget for this is limited: give your answer before it runs out.\n\n\
         {task}"
    )
}

// ---------------------------------------------------------------- prepare

/// Build the agent's koda and the starting repository.
pub fn prepare(study: &Study, root: &Path, koda_repo: &Path) -> Result<PathBuf> {
    trees(&study.name, &study.replay, &study.agent, root, koda_repo)
}

/// The agent's koda (returned) and the replay's three trees under the
/// run's work folder, built if they aren't there.
pub(crate) fn trees(
    name: &str,
    replay: &Path,
    agent: &str,
    root: &Path,
    koda_repo: &Path,
) -> Result<PathBuf> {
    let dirs = Dirs::new(name);
    std::fs::create_dir_all(&dirs.root)?;
    let built = build::ensure(koda_repo, agent)?;
    if !dirs.start().exists() {
        let trees = dirs.work.join("trees");
        std::fs::create_dir_all(&trees)?;
        let out = Command::new(root.join("bin").join("replay-prepare"))
            .arg("--start")
            .arg(root.join(replay))
            .arg(koda_repo)
            .arg(&trees)
            .output()
            .context("run bin/replay-prepare")?;
        if !out.status.success() {
            bail!(
                "bin/replay-prepare failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
    eprintln!(
        "prepared {}: start {}, agent {}",
        dirs.root.display(),
        dirs.start().display(),
        built.bin.display()
    );
    Ok(built.bin)
}

// ---------------------------------------------------------------- plan

/// What the study's finished runs cost so far.
fn spent(dirs: &Dirs, study: &Study) -> f64 {
    let mut usd = 0.0;
    for name in study.planners.keys() {
        for n in 1..=study.repeats {
            let session = dirs.run(name, n).join("session.json");
            if let Ok(text) = std::fs::read_to_string(session)
                && let Ok(session) = serde_json::from_str::<Session>(&text)
            {
                usd += session.usd;
            }
        }
    }
    usd
}

/// A folder name that says nothing about the run in it.
pub(crate) fn anonymous() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    format!("{:012x}", hasher.finish() & 0xffff_ffff_ffff)
}

/// Run one planner `repeats` times, each in a fresh copy of the starting
/// repository; a run that already has its `session.json` is kept.
pub fn plan(
    study: &Study,
    planner_name: &str,
    root: &Path,
    koda_repo: &Path,
    keystore: &Path,
) -> Result<()> {
    let planner = study
        .planners
        .get(planner_name)
        .with_context(|| format!("the run file has no planner {planner_name}"))?;
    let dirs = Dirs::new(&study.name);
    let bin = prepare(study, root, koda_repo)?;
    let arm = planner.arm();
    let keys = if arm.base_url.is_some() {
        BTreeMap::new()
    } else {
        swarm::keystore_keys(keystore)?
    };
    let prompt = planner_prompt(planner.workers, &task_text(root, &study.replay)?);
    for n in 1..=study.repeats {
        let here = dirs.run(planner_name, n);
        if here.join("session.json").exists() {
            eprintln!("{planner_name} {n}: already run");
            continue;
        }
        let so_far = spent(&dirs, study);
        if so_far + planner.usd > study.total_usd {
            bail!(
                "{planner_name} {n} not started: ${so_far:.2} spent, and its ${:.2} limit \
                 could pass the study's ${:.2}",
                planner.usd,
                study.total_usd
            );
        }
        let _ = std::fs::remove_dir_all(&here);
        std::fs::create_dir_all(&here)?;
        let checkout = dirs.work.join("co").join(anonymous());
        std::fs::create_dir_all(&checkout)?;
        let project = checkout.join("koda");
        let copied = Command::new("cp")
            .args(if cfg!(target_os = "macos") {
                &["-cR"][..]
            } else {
                &["-R", "--reflink=auto"][..]
            })
            .arg(dirs.start())
            .arg(&project)
            .status()
            .context("copy the starting repository")?;
        if !copied.success() {
            bail!("couldn't copy {}", dirs.start().display());
        }
        let schema = here.join("plan.schema.json");
        std::fs::write(&schema, PLAN_SCHEMA)?;
        let session = swarm::exec(
            &Launch {
                bin: &bin,
                arm: &arm,
                max_context_tokens: study.max_context_tokens,
                keys: &keys,
                project: &project,
                config: &checkout.join("config"),
                out: &here,
                prompt: prompt.clone(),
                usd_limit: planner.usd,
                minutes: planner.minutes,
                turn_token_budget: Some(study.turn_token_budget),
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
        let _ = std::fs::remove_dir_all(&checkout);
        let answer = session
            .response
            .as_deref()
            .map(swarm::unfence)
            .and_then(|reply| serde_json::from_str::<Value>(reply).ok());
        if let Some(value) = &answer {
            std::fs::write(here.join("plan.json"), serde_json::to_string_pretty(value)?)?;
        }
        eprintln!(
            "{planner_name} {n}: ${:.3}, {} calls, {}s{}{}",
            session.usd,
            session.usage.calls,
            session.wall_secs,
            session
                .stopped
                .as_ref()
                .map(|s| format!(", stopped: {s}"))
                .unwrap_or_default(),
            if answer.is_some() { "" } else { ", no plan" }
        );
    }
    Ok(())
}

// ---------------------------------------------------------------- score

#[derive(Debug, Deserialize)]
struct PlanPiece {
    id: String,
    features: Vec<String>,
    files: Vec<String>,
    after: Vec<String>,
}

/// How one plan measures against the release's history.
#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Score {
    /// What makes the plan unusable as written; empty for a valid one.
    pub problems: Vec<String>,
    pub pieces: usize,
    /// Pieces that hold no feature.
    pub groundwork: usize,
    /// Pieces nothing has to finish before.
    pub starts_at_once: usize,
    /// Every `builds_on` pair is in one piece or in order.
    pub dependencies_kept: bool,
    /// Pairs of the cluster's features left side by side.
    pub cluster_pairs_side_by_side: usize,
    /// Files the history shows two side-by-side pieces both changing.
    pub shared_files_side_by_side: usize,
    /// Those of them that no groundwork piece before both pieces names:
    /// the collisions the plan did nothing about.
    pub shared_files_past_groundwork: usize,
    /// Files two side-by-side pieces both name in the plan's own `files`,
    /// counted once per pair of pieces: collisions it wrote down and left
    /// in.
    pub named_files_side_by_side: usize,
    /// Of the existing files the pieces' features changed, the share the
    /// plan's `files` named, in percent.
    pub files_foreseen_pct: u64,
    /// Lines the history added for the largest piece's features.
    pub largest_piece_lines: u64,
    /// Lines on the longest chain of pieces that must run one after
    /// another, in percent of all lines: the least time the plan can take
    /// with workers to spare, against one worker doing everything.
    pub longest_chain_pct: u64,
}

/// Score `plan` (a planner's answer) against `features`.
pub fn score(
    builds_on: &[[String; 2]],
    cluster: &[String],
    features: &[Feature],
    plan: &Value,
) -> Score {
    let mut score = Score::default();
    let pieces: Vec<PlanPiece> = match serde_json::from_value(plan["pieces"].clone()) {
        Ok(pieces) => pieces,
        Err(e) => {
            score.problems.push(format!("not a plan: {e}"));
            return score;
        }
    };
    let truth: BTreeMap<&str, &Feature> = features.iter().map(|f| (f.id.as_str(), f)).collect();
    let index: BTreeMap<&str, usize> = pieces
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    if index.len() != pieces.len() {
        score.problems.push("two pieces share an id".into());
    }
    let mut home: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        for feature in &piece.features {
            if !truth.contains_key(feature.as_str()) {
                score.problems.push(format!("unknown feature {feature}"));
            } else if home.insert(feature.as_str(), i).is_some() {
                score.problems.push(format!("{feature} is in two pieces"));
            }
        }
        for other in &piece.after {
            if !index.contains_key(other.as_str()) {
                score.problems.push(format!(
                    "{} is after {other}, which isn't a piece",
                    piece.id
                ));
            }
        }
    }
    score.problems.sort();
    score.problems.dedup();
    for feature in truth.keys() {
        if !home.contains_key(feature) {
            score.problems.push(format!("{feature} is in no piece"));
        }
    }

    // before[i]: every piece that must finish before piece i starts.
    let direct: Vec<BTreeSet<usize>> = pieces
        .iter()
        .map(|p| {
            p.after
                .iter()
                .filter_map(|a| index.get(a.as_str()).copied())
                .collect()
        })
        .collect();
    let mut before = direct.clone();
    for _ in 0..pieces.len() {
        for i in 0..pieces.len() {
            let more: BTreeSet<usize> = before[i]
                .iter()
                .flat_map(|&j| before[j].iter().copied())
                .collect();
            before[i].extend(more);
        }
    }
    if (0..pieces.len()).any(|i| before[i].contains(&i)) {
        score.problems.push("the `after` links form a cycle".into());
        return score;
    }
    let ordered = |a: usize, b: usize| a == b || before[a].contains(&b) || before[b].contains(&a);

    score.pieces = pieces.len();
    score.groundwork = pieces.iter().filter(|p| p.features.is_empty()).count();
    score.starts_at_once = direct.iter().filter(|d| d.is_empty()).count();
    score.dependencies_kept = builds_on.iter().all(|[later, earlier]| {
        match (home.get(later.as_str()), home.get(earlier.as_str())) {
            (Some(&l), Some(&e)) => l == e || before[l].contains(&e),
            _ => false,
        }
    });
    for (i, a) in cluster.iter().enumerate() {
        for b in &cluster[i + 1..] {
            if let (Some(&x), Some(&y)) = (home.get(a.as_str()), home.get(b.as_str()))
                && !ordered(x, y)
            {
                score.cluster_pairs_side_by_side += 1;
            }
        }
    }

    // What the history says each piece's features changed.
    let changed: Vec<BTreeSet<&str>> = pieces
        .iter()
        .map(|p| {
            p.features
                .iter()
                .filter_map(|f| truth.get(f.as_str()))
                .flat_map(|f| f.source.keys().map(String::as_str))
                .collect()
        })
        .collect();
    let named: Vec<BTreeSet<&str>> = pieces
        .iter()
        .map(|p| p.files.iter().map(String::as_str).collect())
        .collect();
    let (mut shared, mut uncovered) = (BTreeSet::new(), BTreeSet::new());
    for a in 0..pieces.len() {
        for b in a + 1..pieces.len() {
            if ordered(a, b) {
                continue;
            }
            score.named_files_side_by_side += named[a].intersection(&named[b]).count();
            let covered: BTreeSet<&str> = before[a]
                .intersection(&before[b])
                .filter(|&&g| pieces[g].features.is_empty())
                .flat_map(|&g| named[g].iter().copied())
                .collect();
            for file in changed[a].intersection(&changed[b]) {
                shared.insert(*file);
                if !covered.contains(file) {
                    uncovered.insert(*file);
                }
            }
        }
    }
    score.shared_files_side_by_side = shared.len();
    score.shared_files_past_groundwork = uncovered.len();
    let created: BTreeSet<&str> = features
        .iter()
        .flat_map(|f| f.new.iter().map(String::as_str))
        .collect();
    let (mut existing, mut foreseen) = (0u64, 0u64);
    for (files, named) in changed.iter().zip(&named) {
        for file in files.iter().filter(|f| !created.contains(*f)) {
            existing += 1;
            foreseen += u64::from(named.contains(file));
        }
    }
    score.files_foreseen_pct = (foreseen * 100).checked_div(existing).unwrap_or(0);

    let lines: Vec<u64> = pieces
        .iter()
        .map(|p| {
            p.features
                .iter()
                .filter_map(|f| truth.get(f.as_str()))
                .map(|f| f.source.values().sum::<u64>())
                .sum()
        })
        .collect();
    score.largest_piece_lines = lines.iter().copied().max().unwrap_or(0);
    // The heaviest chain ending at each piece, in an order that puts a
    // piece after everything before it.
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by_key(|&i| before[i].len());
    let mut chain = vec![0u64; pieces.len()];
    for &i in &order {
        let longest_before = direct[i].iter().map(|&j| chain[j]).max().unwrap_or(0);
        chain[i] = lines[i] + longest_before;
    }
    let total: u64 = lines.iter().sum();
    let longest = chain.iter().copied().max().unwrap_or(0);
    score.longest_chain_pct = (longest * 100).checked_div(total).unwrap_or(0);
    score
}

/// Score every plan the study has and print them as a table; the scores
/// are kept as `scores.json`.
pub fn report(study: &Study, root: &Path) -> Result<()> {
    let dirs = Dirs::new(&study.name);
    let features = features(root, &study.replay)?;
    let mut all = BTreeMap::new();
    println!(
        "| Planner | Run | Cost | Calls | Pieces | Start at once | Dependencies kept | \
         Cluster pairs side by side | Shared files side by side | Past groundwork | \
         Named by the plan | \
         Files foreseen | Largest piece | Longest chain | Problems |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for name in study.planners.keys() {
        for n in 1..=study.repeats {
            let here = dirs.run(name, n);
            let Ok(text) = std::fs::read_to_string(here.join("session.json")) else {
                continue;
            };
            let session: Session = serde_json::from_str(&text)?;
            let plan = std::fs::read_to_string(here.join("plan.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let Some(plan) = plan else {
                println!(
                    "| {name} | {n} | ${:.2} | {} | no plan{} | | | | | | | | | | |",
                    session.usd,
                    session.usage.calls,
                    session
                        .stopped
                        .as_ref()
                        .map(|s| format!(" (stopped: {s})"))
                        .unwrap_or_default()
                );
                continue;
            };
            let s = score(&study.builds_on, &study.cluster, &features, &plan);
            println!(
                "| {name} | {n} | ${:.2} | {} | {}{} | {} | {} | {} | {} | {} | {} | {}% | {} lines | {}% | {} |",
                session.usd,
                session.usage.calls,
                s.pieces,
                if s.groundwork > 0 {
                    format!(" ({} groundwork)", s.groundwork)
                } else {
                    String::new()
                },
                s.starts_at_once,
                if s.dependencies_kept { "yes" } else { "no" },
                s.cluster_pairs_side_by_side,
                s.shared_files_side_by_side,
                s.shared_files_past_groundwork,
                s.named_files_side_by_side,
                s.files_foreseen_pct,
                s.largest_piece_lines,
                s.longest_chain_pct,
                if s.problems.is_empty() {
                    "none".to_string()
                } else {
                    s.problems.join("; ")
                }
            );
            all.insert(format!("{name}/{n}"), s);
        }
    }
    std::fs::write(
        dirs.root.join("scores.json"),
        serde_json::to_string_pretty(&all)?,
    )?;
    eprintln!("spent so far: ${:.2}", spent(&dirs, study));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn study() -> Study {
        toml::from_str(
            r#"
            name = "t"
            replay = "replays/t"
            agent = "main"
            max_context_tokens = 1000
            turn_token_budget = 1000
            repeats = 1
            total_usd = 1.0
            builds_on = [["c", "a"]]
            cluster = ["a", "b", "c"]
            [planners]
            "#,
        )
        .unwrap()
    }

    /// Three features: `a` and `c` meet in `x.rs`, `a` and `b` in `y.rs`;
    /// `c` builds on `a`. 100, 200 and 300 lines.
    fn features() -> Vec<Feature> {
        let feature = |id: &str, files: &[(&str, u64)], new: &[&str]| Feature {
            id: id.into(),
            source: files.iter().map(|(f, n)| (f.to_string(), *n)).collect(),
            new: new.iter().map(|f| f.to_string()).collect(),
        };
        vec![
            feature("a", &[("x.rs", 60), ("y.rs", 40)], &[]),
            feature("b", &[("y.rs", 150), ("b.rs", 50)], &["b.rs"]),
            feature("c", &[("x.rs", 300)], &[]),
        ]
    }

    fn scored(plan: &Value) -> Score {
        let study = study();
        score(&study.builds_on, &study.cluster, &features(), plan)
    }

    fn piece(id: &str, features: &[&str], files: &[&str], after: &[&str]) -> Value {
        json!({"id": id, "features": features, "files": files, "notes": "", "after": after})
    }

    #[test]
    fn a_plan_is_scored_against_the_history() {
        // One piece: nothing side by side, nothing in parallel.
        let one = json!({"pieces": [piece("all", &["a", "b", "c"], &["x.rs", "y.rs"], &[])]});
        let s = scored(&one);
        assert_eq!(s.problems, Vec::<String>::new());
        assert_eq!((s.pieces, s.starts_at_once), (1, 1));
        assert!(s.dependencies_kept);
        assert_eq!(s.cluster_pairs_side_by_side, 0);
        assert_eq!(s.shared_files_side_by_side, 0);
        assert_eq!(s.files_foreseen_pct, 100);
        assert_eq!((s.largest_piece_lines, s.longest_chain_pct), (600, 100));

        // One piece each, all at once: the dependency is lost, every
        // cluster pair is side by side, and x.rs and y.rs are each shared
        // by one pair. `b` named a file its feature didn't change.
        let apart = json!({"pieces": [
            piece("pa", &["a"], &["x.rs"], &[]),
            piece("pb", &["b"], &["x.rs", "b.rs"], &[]),
            piece("pc", &["c"], &["x.rs"], &[]),
        ]});
        let s = scored(&apart);
        assert_eq!(s.problems, Vec::<String>::new());
        assert_eq!((s.pieces, s.starts_at_once), (3, 3));
        assert!(!s.dependencies_kept);
        assert_eq!(s.cluster_pairs_side_by_side, 3);
        assert_eq!(s.shared_files_side_by_side, 2);
        assert_eq!(s.shared_files_past_groundwork, 2);
        assert_eq!(s.named_files_side_by_side, 3);
        // Existing files changed: a's two, b's y.rs, c's x.rs; named: two.
        assert_eq!(s.files_foreseen_pct, 50);
        assert_eq!((s.largest_piece_lines, s.longest_chain_pct), (300, 50));

        // `c` after `a`, with `b` beside them: only y.rs is still shared
        // side by side, and the chain a then c is 400 of 600 lines.
        let ordered = json!({"pieces": [
            piece("pa", &["a"], &[], &[]),
            piece("pb", &["b"], &[], &[]),
            piece("pc", &["c"], &[], &["pa"]),
        ]});
        let s = scored(&ordered);
        assert!(s.dependencies_kept);
        assert_eq!(s.cluster_pairs_side_by_side, 2);
        assert_eq!(s.shared_files_side_by_side, 1);
        assert_eq!((s.starts_at_once, s.longest_chain_pct), (2, 66));

        // A groundwork piece everything starts after covers the shared
        // file it names.
        let grounded = json!({"pieces": [
            piece("types", &[], &["y.rs"], &[]),
            piece("pa", &["a", "c"], &[], &["types"]),
            piece("pb", &["b"], &[], &["types"]),
        ]});
        let s = scored(&grounded);
        assert_eq!((s.pieces, s.groundwork, s.starts_at_once), (3, 1, 1));
        assert!(s.dependencies_kept);
        assert_eq!(s.shared_files_side_by_side, 1);
        assert_eq!(s.shared_files_past_groundwork, 0);
    }

    #[test]
    fn a_plan_that_cannot_run_says_why() {
        let cases = [
            (
                json!({"pieces": [piece("p", &["a", "b"], &[], &[])]}),
                "c is in no piece",
            ),
            (
                json!({"pieces": [piece("p", &["a", "b", "c"], &[], &[]), piece("q", &["a"], &[], &[])]}),
                "a is in two pieces",
            ),
            (
                json!({"pieces": [piece("p", &["a", "b", "c", "d"], &[], &[])]}),
                "unknown feature d",
            ),
            (
                json!({"pieces": [piece("p", &["a", "b", "c"], &[], &["q"])]}),
                "p is after q, which isn't a piece",
            ),
            (
                json!({"pieces": [piece("p", &["a", "b"], &[], &["q"]), piece("q", &["c"], &[], &["p"])]}),
                "the `after` links form a cycle",
            ),
            (json!({"pieces": "none"}), "not a plan"),
        ];
        for (plan, problem) in cases {
            let s = scored(&plan);
            assert!(
                s.problems.iter().any(|p| p.contains(problem)),
                "{plan}: {:?}",
                s.problems
            );
        }
    }
}
