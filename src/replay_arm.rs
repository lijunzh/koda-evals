//! A replay's arms: the run file they share, and the koda arm's driver.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::replay::{self, Dirs};
use crate::replay_grade::{self, Listed};
use crate::swarm::{self, Arm, Launch, Planner, Session};

/// The run file of a replay's arms.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arms {
    pub name: String,
    /// The replay's folder, from the eval repository's root.
    pub replay: PathBuf,
    /// The koda that runs the koda arm's planner and workers.
    pub agent: String,
    pub max_context_tokens: u64,
    /// As the plan study's: see `replay::Study`.
    #[serde(default)]
    pub builds_on: Vec<[String; 2]>,
    #[serde(default)]
    pub cluster: Vec<String>,
    pub planner: Planner,
    /// Koda's `turn_token_budget` for the planner.
    pub planner_turn_token_budget: u64,
    /// The workers: `piece_usd`, `piece_minutes` and `turn_token_budget` are
    /// for each feature a piece holds (a groundwork piece counts as one).
    pub worker: Arm,
    /// The merge worker: `piece_usd` and `piece_minutes` are for one merge.
    pub merger: Arm,
}

pub fn load(path: &Path) -> Result<Arms> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

// ---------------------------------------------------------------- the koda arm
//
// An Opus planner splits the task into pieces (`plan-arm`); Sonnet workers
// build them, each in its own copy of the repository, a few at a time;
// each finished piece is merged into one repository (`run-arm`). A piece
// starts from that repository as it stands once the pieces it is `after`
// are merged. A merge that stops on conflicts, or that breaks a test which
// passed before it, goes to a merge worker. What the merges cost is the
// point of the arm, so each one is recorded.

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct Piece {
    id: String,
    features: Vec<String>,
    files: Vec<String>,
    notes: String,
    after: Vec<String>,
}

const IDENTITY: [&str; 4] = [
    "-c",
    "user.name=replay",
    "-c",
    "user.email=replay@localhost",
];

/// Run git in `dir`; whether it succeeded, and what it printed.
fn git(dir: &Path, args: &[&str]) -> Result<(bool, String)> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(IDENTITY)
        .args(args)
        .output()
        .with_context(|| format!("git {args:?}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((out.status.success(), text))
}

fn git_ok(dir: &Path, args: &[&str]) -> Result<String> {
    let (ok, text) = git(dir, args)?;
    if !ok {
        bail!("git {args:?} in {}: {}", dir.display(), text.trim());
    }
    Ok(text)
}

/// Run the planner once and keep its plan as `c/plan.json`.
pub fn plan_arm(arms: &Arms, root: &Path, koda_repo: &Path, keystore: &Path) -> Result<()> {
    let dirs = Dirs::new(&arms.name);
    let bin = replay::trees(&arms.name, &arms.replay, &arms.agent, root, koda_repo)?;
    let here = dirs.root.join("c").join("planner");
    if dirs.root.join("c").join("plan.json").exists() {
        bail!("{} already has a plan", dirs.root.join("c").display());
    }
    std::fs::create_dir_all(&here)?;
    let arm = arms.planner.arm();
    let keys = keys(&arm, keystore)?;
    let checkout = dirs
        .work
        .join("c")
        .join("planner")
        .join(replay::anonymous());
    let project = checkout.join("koda");
    replay_grade::copy_plain(&dirs.start(), &project)?;
    let schema = here.join("plan.schema.json");
    std::fs::write(&schema, replay::PLAN_SCHEMA)?;
    let session = swarm::exec(
        &Launch {
            bin: &bin,
            arm: &arm,
            max_context_tokens: arms.max_context_tokens,
            keys: &keys,
            project: &project,
            config: &checkout.join("config"),
            out: &here,
            prompt: replay::planner_prompt(
                arms.planner.workers,
                &replay::task_text(root, &arms.replay)?,
            ),
            usd_limit: arms.planner.usd,
            minutes: arms.planner.minutes,
            turn_token_budget: Some(arms.planner_turn_token_budget),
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
    let plan: Value = session
        .response
        .as_deref()
        .map(swarm::unfence)
        .and_then(|reply| serde_json::from_str(reply).ok())
        .with_context(|| format!("the planner gave no plan ({:?})", session.stopped))?;
    let features = replay::features(root, &arms.replay)?;
    let score = replay::score(&arms.builds_on, &arms.cluster, &features, &plan);
    std::fs::write(
        dirs.root.join("c").join("plan.json"),
        serde_json::to_string_pretty(&plan)?,
    )?;
    std::fs::write(
        dirs.root.join("c").join("plan-score.json"),
        serde_json::to_string_pretty(&score)?,
    )?;
    eprintln!(
        "planner: ${:.2}, {} calls, {}s; {} pieces, {} start at once, {} shared files past groundwork{}",
        session.usd,
        session.usage.calls,
        session.wall_secs,
        score.pieces,
        score.starts_at_once,
        score.shared_files_past_groundwork,
        if score.problems.is_empty() {
            String::new()
        } else {
            format!("; PROBLEMS: {}", score.problems.join("; "))
        }
    );
    Ok(())
}

fn keys(arm: &Arm, keystore: &Path) -> Result<BTreeMap<String, String>> {
    if arm.base_url.is_some() {
        Ok(BTreeMap::new())
    } else {
        swarm::keystore_keys(keystore)
    }
}

fn worker_prompt(piece: &Piece, task: &str) -> String {
    let features = if piece.features.is_empty() {
        "none: this piece is groundwork that other pieces start from".to_string()
    } else {
        piece
            .features
            .iter()
            .map(|f| format!("`{f}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let scope = if piece.features.is_empty() {
        "Do exactly the groundwork the notes describe, and none of the features beyond it: \
         other workers build those from your result."
    } else {
        "Build only your piece's features."
    };
    format!(
        "You are one of several workers building features into this repository. Each worker \
         has its own copy of it and one piece of the work. The other pieces are being built \
         in other copies at the same time, and your work is merged with theirs when you \
         finish. You can't see their work, and they can't see yours, unless one piece starts \
         after the other: what earlier pieces built may already be in this copy, so don't \
         revert it or build it again.\n\n\
         ## Your piece: `{id}`\n\n\
         - **Features:** {features}\n\
         - **Files the plan expects you to change:** {files}\n\n\
         The planner's notes for you:\n\n{notes}\n\n\
         ## How to work\n\n\
         - {scope}\n\
         - The files in `replay/tests` hold every feature's tests, so a whole file may not \
         build until every piece is merged. Bring over the tests of your features \
         (`replay/tests.tsv` lists them) as far as they build with your work alone, and make \
         them pass.\n\
         - Other workers change some of the same files. Keep your changes to a shared file \
         small and in the place they belong, and don't reorder or reformat code you aren't \
         changing, so the merge stays easy.\n\
         - Before you finish, run `cargo fmt --all`, clippy on the crates you changed, and \
         your features' tests. Don't commit: your working tree is taken as it stands.\n\n\
         ## The whole task, for reference\n\n{task}",
        id = piece.id,
        files = piece.files.join(", "),
        notes = piece.notes,
    )
}

/// What a merge needs a worker for.
pub(crate) enum Trouble<'a> {
    /// The merge stopped on conflicts in these files.
    Conflict(&'a [String]),
    /// These tests passed before the merge and fail after it.
    Broken(&'a [String]),
}

fn merger_prompt(trouble: &Trouble, piece: &Piece, merged: &[String], task: &str) -> String {
    let features = |f: &[String]| {
        if f.is_empty() {
            "groundwork".to_string()
        } else {
            f.join(", ")
        }
    };
    let what = match trouble {
        Trouble::Conflict(files) => format!(
            "This repository is in the middle of a `git merge` that stopped on conflicts. \
             Piece `{}` ({}) is being merged into the work merged before it ({}).\n\n\
             Conflicted files:\n{}\n\n\
             Resolve every conflict so that both sides' features work: keep what each side \
             meant, and drop neither. Remove every conflict marker, make the workspace build \
             (`cargo check --workspace --all-targets`) and run the tests the conflicted code \
             belongs to. Don't run `git merge --abort`, `git reset` or `git commit`: leave \
             the resolved files in the working tree.",
            piece.id,
            features(&piece.features),
            features(merged),
            files
                .iter()
                .map(|f| format!("- `{f}`"))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Trouble::Broken(tests) => format!(
            "Piece `{}` ({}) was just merged into the work merged before it ({}). The merge \
             itself went through, but these tests passed before it and fail now:\n{}\n\n\
             Their files are in `replay/tests`: copy a file over the repository's own to run \
             its tests. Find what the merge broke and fix it, without taking away either \
             side's feature. Don't commit: leave the fix in the working tree.",
            piece.id,
            features(&piece.features),
            features(merged),
            tests
                .iter()
                .map(|t| format!("- `{t}`"))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    };
    format!(
        "Several workers built pieces of the task below in separate copies of this \
         repository, and their work is merged here one piece at a time.\n\n{what}\n\n\
         ## The task the pieces belong to\n\n{task}"
    )
}

/// One piece's merge, as it went.
#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq)]
pub(crate) struct Merge {
    piece: String,
    /// Files git couldn't merge, and the conflict hunks in them.
    conflict_files: Vec<String>,
    conflict_hunks: usize,
    /// The merge was given up: markers were left, and the piece's work is
    /// not in the result.
    lost: bool,
    /// Tests that passed before the merge and failed right after it.
    broken: Vec<String>,
    /// Those still failing after the merge worker's turn.
    still_broken: Vec<String>,
    /// The merge worker's sessions for this merge.
    merger_usd: f64,
    merger_calls: u64,
    merger_secs: u64,
    /// Tests of the merged features passing once the merge was over.
    passing: Vec<String>,
}

/// Merge `checkout`'s commit into `merge`. `expected` are the tests that
/// passed before (in `merge`, or in the piece's own copy); `check` says
/// which tests pass in `merge` now; `resolve` is the merge worker.
pub(crate) fn merge_piece(
    merge: &Path,
    checkout: &Path,
    piece: &str,
    expected: &BTreeSet<String>,
    check: &mut dyn FnMut() -> Result<BTreeSet<String>>,
    resolve: &mut dyn FnMut(&Trouble) -> Result<Option<Session>>,
) -> Result<Merge> {
    let mut record = Merge {
        piece: piece.into(),
        ..Merge::default()
    };
    let count = |record: &mut Merge, session: Option<Session>| {
        if let Some(session) = session {
            record.merger_usd += session.usd;
            record.merger_calls += session.usage.calls;
            record.merger_secs += session.wall_secs;
        }
    };
    git_ok(merge, &["fetch", "-q", &checkout.to_string_lossy(), "HEAD"])?;
    let message = format!("Merge piece {piece}");
    let (clean, _) = git(
        merge,
        &[
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            &message,
            "FETCH_HEAD",
        ],
    )?;
    if !clean {
        let unmerged = git_ok(merge, &["diff", "--name-only", "--diff-filter=U"])?;
        record.conflict_files = unmerged.lines().map(str::to_string).collect();
        if record.conflict_files.is_empty() {
            bail!("merging {piece} failed without a conflict");
        }
        let markers = |files: &[String]| -> usize {
            files
                .iter()
                .filter_map(|f| std::fs::read_to_string(merge.join(f)).ok())
                .map(|text| text.lines().filter(|l| l.starts_with("<<<<<<< ")).count())
                .sum()
        };
        record.conflict_hunks = markers(&record.conflict_files);
        let session = resolve(&Trouble::Conflict(&record.conflict_files))?;
        count(&mut record, session);
        if markers(&record.conflict_files) > 0 {
            git_ok(merge, &["merge", "--abort"])?;
            record.lost = true;
            record.passing = check()?.into_iter().collect();
            return Ok(record);
        }
        git_ok(merge, &["add", "-A"])?;
        git_ok(merge, &["commit", "-q", "--no-edit"])?;
    }
    let mut passing = check()?;
    record.broken = expected.difference(&passing).cloned().collect();
    if !record.broken.is_empty() {
        let session = resolve(&Trouble::Broken(&record.broken))?;
        count(&mut record, session);
        git_ok(merge, &["add", "-A"])?;
        let fix = format!("Fix what merging piece {piece} broke");
        git_ok(merge, &["commit", "-q", "--allow-empty", "-m", &fix])?;
        passing = check()?;
        record.still_broken = expected.difference(&passing).cloned().collect();
    }
    record.passing = passing.into_iter().collect();
    Ok(record)
}

/// Which of `tests` pass in `repo`, with the shown `koda-cli` test files
/// in place for the run. Only that package's tests are used on the way:
/// they drive the `koda` program, so they build whatever is merged.
fn passing(dirs: &Dirs, repo: &Path, tests: &[&Listed]) -> Result<BTreeSet<String>> {
    let names: Vec<&str> = tests
        .iter()
        .filter(|t| t.shown && t.name.starts_with("koda-cli::"))
        .filter_map(|t| t.name.split_once(' ').map(|(_, test)| test))
        .collect();
    if names.is_empty() {
        return Ok(BTreeSet::new());
    }
    let shown = dirs.start().join("replay").join("tests").join("koda-cli");
    let own = repo.join("koda-cli").join("tests");
    let put = Command::new("cp")
        .arg("-R")
        .arg(shown.join("tests").join("suite"))
        .arg(&own)
        .status()?;
    if !put.success() {
        bail!("couldn't put the shown tests into {}", own.display());
    }
    let filter = names
        .iter()
        .map(|n| format!("test(={n})"))
        .collect::<Vec<_>>()
        .join(" | ");
    let out = swarm::cargo(
        repo,
        &repo.join("target"),
        &[
            "nextest",
            "run",
            "--no-fail-fast",
            "-p",
            "koda-cli",
            "-j",
            "6",
            "-E",
            &filter,
        ],
    )?;
    git_ok(repo, &["checkout", "-q", "--", "koda-cli/tests"])?;
    Ok(
        replay_grade::outcomes(&String::from_utf8_lossy(&out.stderr))
            .into_iter()
            .filter(|(_, pass)| *pass)
            .map(|(name, _)| name)
            .collect(),
    )
}

/// A worker's piece, as it ended.
#[derive(Debug, Serialize)]
struct Worked {
    piece: String,
    features: Vec<String>,
    started_secs: u64,
    session: Session,
    /// Its features' shown `koda-cli` tests that passed in its own copy.
    own_passing: Vec<String>,
    own_tests: usize,
}

struct Shared {
    /// Pieces whose merge is over, whatever came of it.
    done: BTreeSet<String>,
    features_merged: Vec<String>,
    /// Tests passing in the merge repository.
    passing: BTreeSet<String>,
    merges: Vec<Merge>,
    worked: Vec<Worked>,
}

/// Run the plan's pieces and merge them; the result is `c/merge` under the
/// run's work folder, and `c/summary.json` in its records.
pub fn run_arm(arms: &Arms, root: &Path, koda_repo: &Path, keystore: &Path) -> Result<()> {
    let dirs = Dirs::new(&arms.name);
    let bin = replay::trees(&arms.name, &arms.replay, &arms.agent, root, koda_repo)?;
    let records = dirs.root.join("c");
    let plan: Value = serde_json::from_str(
        &std::fs::read_to_string(records.join("plan.json"))
            .context("no plan: run `replay plan-arm`")?,
    )?;
    let pieces: Vec<Piece> = serde_json::from_value(plan["pieces"].clone())?;
    let features = replay::features(root, &arms.replay)?;
    let score = replay::score(&arms.builds_on, &arms.cluster, &features, &plan);
    if !score.problems.is_empty() {
        bail!("the plan can't run: {}", score.problems.join("; "));
    }
    let merge = dirs.work.join("c").join("merge");
    if merge.exists() {
        bail!(
            "{} exists: this arm has run; move it away to run again",
            merge.display()
        );
    }
    replay_grade::copy_with_target(&dirs, &dirs.start(), &merge)?;
    let listed = replay_grade::listed(root, &arms.replay)?;
    let task = replay::task_text(root, &arms.replay)?;
    let worker_keys = keys(&arms.worker, keystore)?;
    let merger_keys = keys(&arms.merger, keystore)?;

    let shared = Mutex::new(Shared {
        done: BTreeSet::new(),
        features_merged: Vec::new(),
        passing: BTreeSet::new(),
        merges: Vec::new(),
        worked: Vec::new(),
    });
    // One merge, or one copy of the merge repository, at a time.
    let merging = Mutex::new(());
    let (worker_spent, merger_spent) = (Mutex::new(0.0), Mutex::new(0.0));
    let (worker_halt, merger_halt) = (AtomicBool::new(false), AtomicBool::new(false));
    let over = AtomicBool::new(false);
    let started = Instant::now();

    let work_piece = |piece: &Piece| -> Result<()> {
        let here = records.join("pieces").join(&piece.id);
        std::fs::create_dir_all(&here)?;
        let checkout = dirs.work.join("c").join("w").join(replay::anonymous());
        let project = checkout.join("koda");
        {
            let _one = merging.lock().unwrap_or_else(|e| e.into_inner());
            replay_grade::copy_with_target(&dirs, &merge, &project)?;
        }
        let started_secs = started.elapsed().as_secs();
        let weight = piece.features.len().max(1) as u64;
        let session = swarm::exec(
            &Launch {
                bin: &bin,
                arm: &arms.worker,
                max_context_tokens: arms.max_context_tokens,
                keys: &worker_keys,
                project: &project,
                config: &checkout.join("config"),
                out: &here,
                prompt: worker_prompt(piece, &task),
                usd_limit: arms.worker.piece_usd * weight as f64,
                minutes: arms.worker.piece_minutes * weight,
                turn_token_budget: arms.worker.turn_token_budget.map(|b| b * weight),
                resume: None,
                stem: "transcript".into(),
                mode: "auto",
                output_schema: None,
            },
            &worker_halt,
            &worker_spent,
        )?;
        git_ok(&project, &["add", "-A"])?;
        let message = format!("Piece {}", piece.id);
        git_ok(&project, &["commit", "-q", "--allow-empty", "-m", &message])?;
        let mine: Vec<&Listed> = listed
            .iter()
            .filter(|t| piece.features.contains(&t.feature))
            .collect();
        let own = passing(&dirs, &project, &mine)?;
        let own_tests = mine
            .iter()
            .filter(|t| t.shown && t.name.starts_with("koda-cli::"))
            .count();
        eprintln!(
            "piece {}: ${:.2}, {} calls, {}s{}; {} of {} of its tests pass in its own copy",
            piece.id,
            session.usd,
            session.usage.calls,
            session.wall_secs,
            session
                .stopped
                .as_ref()
                .map(|s| format!(", stopped: {s}"))
                .unwrap_or_default(),
            own.len(),
            own_tests
        );

        let _one = merging.lock().unwrap_or_else(|e| e.into_inner());
        let (merged_before, mut expected) = {
            let s = shared.lock().unwrap_or_else(|e| e.into_inner());
            (s.features_merged.clone(), s.passing.clone())
        };
        expected.extend(own.iter().cloned());
        let mut after: Vec<String> = merged_before.clone();
        after.extend(piece.features.iter().cloned());
        let tests_after: Vec<&Listed> = listed
            .iter()
            .filter(|t| after.contains(&t.feature))
            .collect();
        let mut turn = 0;
        let record = merge_piece(
            &merge,
            &project,
            &piece.id,
            &expected,
            &mut || passing(&dirs, &merge, &tests_after),
            &mut |trouble| {
                turn += 1;
                let session = swarm::exec(
                    &Launch {
                        bin: &bin,
                        arm: &arms.merger,
                        max_context_tokens: arms.max_context_tokens,
                        keys: &merger_keys,
                        project: &merge,
                        config: &dirs
                            .work
                            .join("c")
                            .join("merger-config")
                            .join(format!("{}-{turn}", piece.id)),
                        out: &here,
                        prompt: merger_prompt(trouble, piece, &merged_before, &task),
                        usd_limit: arms.merger.piece_usd,
                        minutes: arms.merger.piece_minutes,
                        turn_token_budget: arms.merger.turn_token_budget,
                        resume: None,
                        stem: format!("merge-{turn}"),
                        mode: "auto",
                        output_schema: None,
                    },
                    &merger_halt,
                    &merger_spent,
                )?;
                Ok(Some(session))
            },
        )?;
        eprintln!(
            "merge {}: {} conflicted files, {} hunks{}; {} broken, {} still broken; merge worker ${:.2}",
            piece.id,
            record.conflict_files.len(),
            record.conflict_hunks,
            if record.lost { ", LOST" } else { "" },
            record.broken.len(),
            record.still_broken.len(),
            record.merger_usd
        );
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        if !record.lost {
            s.features_merged.extend(piece.features.iter().cloned());
        }
        s.passing = record.passing.iter().cloned().collect();
        s.merges.push(record);
        s.worked.push(Worked {
            piece: piece.id.clone(),
            features: piece.features.clone(),
            started_secs,
            session,
            own_passing: own.into_iter().collect(),
            own_tests,
        });
        let _ = std::fs::remove_dir_all(&checkout);
        Ok(())
    };

    std::thread::scope(|scope| -> Result<()> {
        // The arms' dollar limits: past one, its running sessions stop.
        scope.spawn(|| {
            while !over.load(Ordering::SeqCst) {
                for (spent, limit, halt) in [
                    (&worker_spent, arms.worker.total_usd, &worker_halt),
                    (&merger_spent, arms.merger.total_usd, &merger_halt),
                ] {
                    if *spent.lock().unwrap_or_else(|e| e.into_inner()) >= limit {
                        halt.store(true, Ordering::SeqCst);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        let mut launched: BTreeSet<String> = BTreeSet::new();
        let mut running = Vec::new();
        let outcome = loop {
            let done = shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .done
                .clone();
            running.retain(
                |(_, handle): &(String, std::thread::ScopedJoinHandle<()>)| !handle.is_finished(),
            );
            if done.len() == pieces.len() {
                break Ok(());
            }
            for piece in &pieces {
                if running.len() >= arms.worker.workers
                    || launched.contains(&piece.id)
                    || !piece.after.iter().all(|a| done.contains(a))
                    || worker_halt.load(Ordering::SeqCst)
                {
                    continue;
                }
                launched.insert(piece.id.clone());
                let (shared, work_piece) = (&shared, &work_piece);
                let handle = scope.spawn(move || {
                    if let Err(e) = work_piece(piece) {
                        eprintln!("piece {} failed: {e:#}", piece.id);
                    }
                    shared
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .done
                        .insert(piece.id.clone());
                });
                running.push((piece.id.clone(), handle));
            }
            if running.is_empty()
                && launched.len() < pieces.len()
                && worker_halt.load(Ordering::SeqCst)
            {
                break Err(anyhow::anyhow!("the workers' dollar limit stopped the arm"));
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        };
        over.store(true, Ordering::SeqCst);
        outcome
    })?;

    let s = shared.into_inner().unwrap_or_else(|e| e.into_inner());
    let summary = serde_json::json!({
        "wall_secs": started.elapsed().as_secs(),
        "worker_usd": *worker_spent.lock().unwrap_or_else(|e| e.into_inner()),
        "merger_usd": *merger_spent.lock().unwrap_or_else(|e| e.into_inner()),
        "features_merged": s.features_merged,
        "pieces": s.worked,
        "merges": s.merges,
        "result": merge,
    });
    std::fs::write(
        records.join("summary.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;
    eprintln!(
        "arm done in {}s: workers ${:.2}, merge worker ${:.2}; grade {}",
        started.elapsed().as_secs(),
        summary["worker_usd"].as_f64().unwrap_or(0.0),
        summary["merger_usd"].as_f64().unwrap_or(0.0),
        merge.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository with `file` holding `text`, committed.
    fn repo(dir: &Path, text: &str) {
        std::fs::create_dir_all(dir).unwrap();
        git_ok(dir, &["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(dir.join("file"), text).unwrap();
        commit(dir, "start");
    }

    fn commit(dir: &Path, message: &str) {
        git_ok(dir, &["add", "-A"]).unwrap();
        git_ok(dir, &["commit", "-q", "-m", message]).unwrap();
    }

    /// A copy of `from` whose `file` is `text`, committed as a piece's work.
    fn piece(from: &Path, to: &Path, file: &str, text: &str) {
        replay_grade::copy_plain(from, to).unwrap();
        std::fs::write(to.join(file), text).unwrap();
        commit(to, "piece");
    }

    fn tests(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn a_merge_is_recorded_as_it_went() {
        let tmp = tempfile::tempdir().unwrap();
        let merge = tmp.path().join("merge");
        repo(&merge, "one\ntwo\nthree\n");
        let no_worker =
            &mut |_: &Trouble| -> Result<Option<Session>> { panic!("no worker needed") };

        // Two pieces from the same start that change different files:
        // both merge cleanly, and the second sees the first's test pass.
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        piece(&merge, &a, "a.txt", "a\n");
        piece(&merge, &b, "b.txt", "b\n");
        let first = merge_piece(
            &merge,
            &a,
            "a",
            &tests(&["ta"]),
            &mut || Ok(tests(&["ta"])),
            no_worker,
        )
        .unwrap();
        assert_eq!((first.conflict_files.len(), first.lost), (0, false));
        assert_eq!(first.passing, ["ta"]);
        let second = merge_piece(
            &merge,
            &b,
            "b",
            &tests(&["ta", "tb"]),
            &mut || Ok(tests(&["ta", "tb"])),
            no_worker,
        )
        .unwrap();
        assert!(second.broken.is_empty());
        assert!(merge.join("a.txt").exists() && merge.join("b.txt").exists());

        // Two pieces that change the same line: the second conflicts, and
        // the worker's resolution is what gets committed.
        let (c, d) = (tmp.path().join("c"), tmp.path().join("d"));
        piece(&merge, &c, "file", "one\nTWO by c\nthree\n");
        piece(&merge, &d, "file", "one\nTWO by d\nthree\n");
        merge_piece(
            &merge,
            &c,
            "c",
            &tests(&[]),
            &mut || Ok(tests(&[])),
            no_worker,
        )
        .unwrap();
        let mut asked = Vec::new();
        let resolved = merge_piece(
            &merge,
            &d,
            "d",
            &tests(&[]),
            &mut || Ok(tests(&[])),
            &mut |trouble| {
                if let Trouble::Conflict(files) = trouble {
                    asked = files.to_vec();
                }
                std::fs::write(merge.join("file"), "one\nTWO by c and d\nthree\n").unwrap();
                Ok(Some(Session {
                    usd: 0.5,
                    wall_secs: 7,
                    ..Session::default()
                }))
            },
        )
        .unwrap();
        assert_eq!(asked, ["file"]);
        assert_eq!(
            (
                resolved.conflict_files.len(),
                resolved.conflict_hunks,
                resolved.lost
            ),
            (1, 1, false)
        );
        assert_eq!((resolved.merger_usd, resolved.merger_secs), (0.5, 7));
        assert_eq!(
            std::fs::read_to_string(merge.join("file")).unwrap(),
            "one\nTWO by c and d\nthree\n"
        );
        assert_eq!(git_ok(&merge, &["status", "--porcelain"]).unwrap(), "");

        // A conflict the worker leaves in: the merge is given up, and the
        // repository is as it was before it.
        let (e, f) = (tmp.path().join("e"), tmp.path().join("f"));
        piece(&merge, &e, "file", "ONE by e\nTWO by c and d\nthree\n");
        piece(&merge, &f, "file", "ONE by f\nTWO by c and d\nthree\n");
        merge_piece(
            &merge,
            &e,
            "e",
            &tests(&[]),
            &mut || Ok(tests(&[])),
            no_worker,
        )
        .unwrap();
        let before = git_ok(&merge, &["rev-parse", "HEAD"]).unwrap();
        let lost = merge_piece(
            &merge,
            &f,
            "f",
            &tests(&["ta"]),
            &mut || Ok(tests(&["ta"])),
            &mut |_| Ok(None),
        )
        .unwrap();
        assert!(lost.lost);
        assert_eq!(git_ok(&merge, &["rev-parse", "HEAD"]).unwrap(), before);
        assert_eq!(git_ok(&merge, &["status", "--porcelain"]).unwrap(), "");
        assert_eq!(lost.passing, ["ta"]);
    }

    #[test]
    fn a_test_the_merge_broke_goes_to_the_worker_once() {
        let tmp = tempfile::tempdir().unwrap();
        let merge = tmp.path().join("merge");
        repo(&merge, "one\n");
        // (the worker fixes it, tests still broken afterwards)
        for (fixes, still_broken) in [(true, 0), (false, 1)] {
            let work = tmp.path().join(format!("p-{fixes}"));
            piece(&merge, &work, &format!("new-{fixes}.txt"), "x\n");
            let mut fixed = false;
            let mut turns = 0;
            // `ta` passed before the merge; it fails after it until fixed.
            let record = {
                let fixed_now = std::cell::Cell::new(false);
                let record = merge_piece(
                    &merge,
                    &work,
                    "p",
                    &tests(&["ta", "tb"]),
                    &mut || {
                        Ok(if fixed_now.get() {
                            tests(&["ta", "tb"])
                        } else {
                            tests(&["tb"])
                        })
                    },
                    &mut |trouble| {
                        turns += 1;
                        assert!(matches!(trouble, Trouble::Broken(broken) if broken.len() == 1 && broken[0] == "ta"));
                        if fixes {
                            std::fs::write(merge.join("fix.txt"), "fixed\n").unwrap();
                            fixed_now.set(true);
                        }
                        Ok(None)
                    },
                )
                .unwrap();
                fixed |= fixed_now.get();
                record
            };
            assert_eq!(turns, 1);
            assert_eq!(fixed, fixes);
            assert_eq!(record.broken, ["ta"]);
            assert_eq!(record.still_broken.len(), still_broken, "fixes: {fixes}");
            assert_eq!(git_ok(&merge, &["status", "--porcelain"]).unwrap(), "");
        }
        assert!(merge.join("fix.txt").exists());
    }
}
