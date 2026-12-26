//! `koda-eval`: runs koda binaries on fixed coding tasks and records
//! whether each task's hidden tests pass, with tokens and time.
//!
//! It reads koda only through `koda exec … --json`, so any two koda builds
//! that have it (0.7 and later) can be compared without linking koda's
//! crates. A task's earlier sessions are held over the same protocol, with
//! `koda serve --stdio`, and so is a graded session the serve driver holds
//! (`serve.rs`), on a socket server when a step restarts it.

mod build;
mod check;
mod earlier;
mod keys;
mod klog;
mod names;
mod outside;
mod proc;
mod project;
mod regrade;
mod replay;
mod replay_arm;
mod replay_grade;
mod report;
mod run;
mod seed;
mod serve;
mod signatures;
mod swarm;
mod swarm_cc;
mod task;
mod transcript;
mod util;
mod verify;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "koda-eval", version, about)]
struct Cli {
    /// The eval repo: holds tasks/, runs/ and results/.
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,

    /// Koda checkout that history tasks are unpacked from.
    #[arg(long, global = true, env = "KODA_REPO", default_value = "~/repo/koda")]
    koda_repo: String,

    /// Koda keystore to copy API keys from, for keys not already in the
    /// environment. Default: ~/.config/koda/db/koda.db.
    #[arg(long, global = true, value_name = "PATH")]
    keystore: Option<PathBuf>,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the tasks with their cluster, grade and tags.
    List,
    /// Fail-first check: hidden tests must fail where the agent starts and
    /// pass on the task's solution; transcript predicates must pass the
    /// task's should-pass transcript and fail its should-fail one.
    Verify {
        /// Task ids (default: every task).
        tasks: Vec<String>,
        /// Check the tasks as a variant with this `earlier_trust` runs
        /// them: every earlier session in this mode (`plan` or `auto`),
        /// whatever its task says.
        #[arg(long, value_name = "MODE", value_parser = task::EARLIER_TRUST_MODES)]
        earlier_trust: Option<String>,
    },
    /// Run every task × variant × model × repeat in a run file.
    Run {
        run_file: PathBuf,
        /// Keep each run's scratch project. It is in a folder of
        /// ~/.cache/koda-eval/work/apart, which can't be listed: each
        /// row's `work` in results.jsonl says which.
        #[arg(long)]
        keep_work: bool,
        /// Runs to execute at once, over the run file's `jobs`; 1 if neither
        /// says. 3 or 4 suits an API model, bounded by the cargo builds of
        /// the hidden tests, not by the API. A local model shares one GPU
        /// and, by default, one context cache across its slots, so measure
        /// before going above 1 (see `bin/lms-parallel-probe`). Wall times
        /// in the report are contended above 1.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        jobs: Option<u16>,
    },
    /// Summarize a results directory: passes, pass^k, tokens, time, and the
    /// tasks where variants disagree. Also written there as report.md.
    Report {
        /// A results directory, or a run name (its latest results).
        what: PathBuf,
    },
    /// Grade a results directory again from its saved records, against
    /// the tasks' current checks, and rewrite its report. The stored hidden
    /// test outcomes stand. For a grading fix that changes no run.
    Regrade {
        /// A results directory, or a run name (its latest results).
        what: PathBuf,
    },
    /// A batch of lint fixes split across koda workers, with clippy and the
    /// crate's tests as the checker (`src/swarm.rs`). Paid arms need the
    /// maintainer's yes, like any model run.
    Swarm {
        #[command(subcommand)]
        step: SwarmStep,
    },
    /// A release replay's plan study: one feature-sized task planned by
    /// several models, each plan scored against the release's history
    /// (`src/replay.rs`). Paid planners need the maintainer's yes.
    Replay {
        #[command(subcommand)]
        step: ReplayStep,
    },
    /// Write each run's `record.json` from its `transcript.ndjson`: once for
    /// a results directory saved before records existed, or with `--force`
    /// after re-translating a wrapper's transcript.
    Record {
        /// Results directories, or run names (their latest results).
        what: Vec<PathBuf>,
        /// Rewrite records that already exist.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum ReplayStep {
    /// Print the task every arm gets.
    Task { run_file: PathBuf },
    /// Build the planners' koda and the starting repository.
    Prepare { run_file: PathBuf },
    /// Run one planner its `repeats` times; finished runs are kept.
    Plan { run_file: PathBuf, planner: String },
    /// Score every plan so far against the history, as a table.
    Score { run_file: PathBuf },
    /// For the arms' run file: build the three trees, the prepared base's
    /// `koda` and target folder, and the list of tests that pass on it.
    PrepareArms { run_file: PathBuf },
    /// The koda arm's planner: one plan, kept and scored.
    PlanArm { run_file: PathBuf },
    /// The koda arm: build the plan's pieces with workers and merge them.
    RunArm { run_file: PathBuf },
    /// Grade an arm's finished repository with the replay's tests.
    Grade {
        run_file: PathBuf,
        /// The arm's name in the records.
        arm: String,
        /// Its repository.
        dir: PathBuf,
    },
}

#[derive(Subcommand)]
enum SwarmStep {
    /// Build koda and the seed target at the base, record the lint's sites,
    /// and cut the pieces (unless the run file has a planner).
    Prepare { run_file: PathBuf },
    /// Have the run file's planner model split the sites into pieces.
    Plan { run_file: PathBuf },
    /// Print the task a Claude Code session, lead or team gets: every
    /// site and the rules.
    Task { run_file: PathBuf },
    /// Grade a checkout made outside the driver (a Claude Code arm's)
    /// against the base, with the same checker.
    Grade {
        run_file: PathBuf,
        arm: String,
        dir: PathBuf,
        /// Keep the result as this arm's rows in the report.
        #[arg(long)]
        record: bool,
    },
    /// Tokens and list-price dollars from Claude Code transcripts (files
    /// or folders), per model; fails if a model other than Opus, Sonnet or
    /// Haiku made a request.
    Usage {
        paths: Vec<PathBuf>,
        /// Only lines at or after this RFC 3339 time.
        #[arg(long)]
        since: Option<String>,
        /// Only lines at or before this RFC 3339 time.
        #[arg(long)]
        until: Option<String>,
    },
    /// Record a shared working tree under `refs/swarm-watch/<name>`, and
    /// copy Claude Code's team and task files as they change, until
    /// interrupted: for an agent team, whose teammates share one tree.
    Watch {
        dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 60)]
        every: u64,
        #[arg(long, default_value = "team")]
        name: String,
    },
    /// Run one arm: its workers, or its single session for a control.
    Run {
        run_file: PathBuf,
        arm: String,
        /// Only these pieces (`p01,p07`).
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
    },
    /// Cherry-pick the passing pieces of these arms onto a branch of the
    /// base checkout.
    Merge {
        run_file: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        arms: Vec<String>,
        #[arg(long)]
        branch: String,
    },
    /// Run the checker again on one piece's checkout and print the result.
    Check {
        run_file: PathBuf,
        arm: String,
        piece: String,
        /// Replace the piece's recorded result with this one, and commit a
        /// pass: for a failure the checker caused, not the worker.
        #[arg(long)]
        record: bool,
    },
    /// The table of every arm run so far.
    Report { run_file: PathBuf },
}

fn main() -> ExitCode {
    match real_main() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn real_main() -> Result<ExitCode> {
    let cli = Cli::parse();
    let koda_repo = util::expand(&cli.koda_repo);
    let tasks_dir = cli.root.join("tasks");
    match cli.command {
        Cmd::List => {
            for t in task::load_all(&tasks_dir)? {
                println!(
                    "{:<28} {:<14} {:<6} {}",
                    t.id(),
                    t.spec.cluster,
                    t.spec.grade,
                    t.spec.tags.join(", ")
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Verify {
            tasks,
            earlier_trust,
        } => {
            let all = task::load_all(&tasks_dir)?;
            let selected = task::select(&all, &tasks, &[])?;
            let fair = verify::verify(&selected, &koda_repo, earlier_trust.as_deref())?;
            Ok(if fair {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Cmd::Run {
            run_file,
            keep_work,
            jobs,
        } => {
            let opts = run::Options {
                root: cli.root,
                koda_repo,
                keystore: cli.keystore.unwrap_or_else(keys::default_keystore),
                keep_work,
                jobs: jobs.map(usize::from),
            };
            let out = run::run(&run_file, &opts)?;
            println!("results: {}", out.display());
            report::report(&out)?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Report { what } => {
            let dir = report::locate(&cli.root, &what)?;
            report::report(&dir)?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Replay { step } => {
            let keystore = cli.keystore.unwrap_or_else(keys::default_keystore);
            match step {
                ReplayStep::Task { run_file } => {
                    print!(
                        "{}",
                        replay::task_text(&cli.root, &replay::load(&run_file)?.replay)?
                    )
                }
                ReplayStep::Prepare { run_file } => {
                    replay::prepare(&replay::load(&run_file)?, &cli.root, &koda_repo)?;
                }
                ReplayStep::Plan { run_file, planner } => replay::plan(
                    &replay::load(&run_file)?,
                    &planner,
                    &cli.root,
                    &koda_repo,
                    &keystore,
                )?,
                ReplayStep::Score { run_file } => {
                    replay::report(&replay::load(&run_file)?, &cli.root)?
                }
                ReplayStep::PrepareArms { run_file } => {
                    let arms = replay_arm::load(&run_file)?;
                    replay_grade::prepare(
                        &arms.name,
                        &arms.replay,
                        &arms.agent,
                        &cli.root,
                        &koda_repo,
                    )?
                }
                ReplayStep::PlanArm { run_file } => replay_arm::plan_arm(
                    &replay_arm::load(&run_file)?,
                    &cli.root,
                    &koda_repo,
                    &keystore,
                )?,
                ReplayStep::RunArm { run_file } => replay_arm::run_arm(
                    &replay_arm::load(&run_file)?,
                    &cli.root,
                    &koda_repo,
                    &keystore,
                )?,
                ReplayStep::Grade { run_file, arm, dir } => {
                    let arms = replay_arm::load(&run_file)?;
                    replay_grade::grade(&arms.name, &arms.replay, &cli.root, &arm, &dir)?;
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Swarm { step } => {
            let keystore = cli.keystore.unwrap_or_else(keys::default_keystore);
            match step {
                SwarmStep::Prepare { run_file } => {
                    swarm::prepare(&swarm::load(&run_file)?, &koda_repo)?
                }
                SwarmStep::Plan { run_file } => {
                    swarm::plan_pieces(&swarm::load(&run_file)?, &koda_repo, &keystore)?
                }
                SwarmStep::Task { run_file } => {
                    print!("{}", swarm::task_text(&swarm::load(&run_file)?)?)
                }
                SwarmStep::Grade {
                    run_file,
                    arm,
                    dir,
                    record,
                } => swarm::grade(&swarm::load(&run_file)?, &arm, &dir, record)?,
                SwarmStep::Usage {
                    paths,
                    since,
                    until,
                } => swarm_cc::usage(&paths, since.as_deref(), until.as_deref())?,
                SwarmStep::Watch {
                    dir,
                    out,
                    every,
                    name,
                } => swarm_cc::watch(&dir, &out, every, &name)?,
                SwarmStep::Run {
                    run_file,
                    arm,
                    only,
                } => swarm::run_arm(&swarm::load(&run_file)?, &arm, &koda_repo, &keystore, &only)?,
                SwarmStep::Merge {
                    run_file,
                    arms,
                    branch,
                } => swarm::merge(&swarm::load(&run_file)?, &arms, &branch)?,
                SwarmStep::Check {
                    run_file,
                    arm,
                    piece,
                    record,
                } => swarm::recheck(&swarm::load(&run_file)?, &arm, &piece, record)?,
                SwarmStep::Report { run_file } => swarm::report(&swarm::load(&run_file)?)?,
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Record { what, force } => {
            for what in &what {
                let dir = report::locate(&cli.root, what)?;
                let written = regrade::record(&dir, force)?;
                println!("{}: {written} record(s) written", dir.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Regrade { what } => {
            let dir = report::locate(&cli.root, &what)?;
            let changed = regrade::regrade(&dir, &task::load_all(&tasks_dir)?)?;
            println!("{changed} row(s) changed verdict");
            report::report(&dir)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
