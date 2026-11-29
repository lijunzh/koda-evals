//! A task's seed: what a run's build directory starts with.
//!
//! A run gets its own `target/`, and compiling a project's dependencies
//! from nothing in every run would cost more than the task. So each task
//! has a build made once and cloned into every run. What that build is
//! made from decides what an agent can find in it: a compiled test binary
//! holds its tests' strings, and `strings` reads them back.
//!
//! The seed is built from the start state alone: the project as the agent
//! gets it (the fixture, or the base commit), never the solution, the fix
//! commit, the hidden tests or anything a run left. It is made by running
//! the task's own check command there, with no hidden test added, so cargo
//! builds what the check will need (the same packages, profile and
//! features) and runs nothing. A start that doesn't compile still leaves
//! its dependencies built. Until 2026-11-28 the seed was whatever `verify`
//! or the task's first run left in the task's shared build directory,
//! which included the solved stage's test binary.
//!
//! A project without a root `Cargo.toml` has no seed and starts cold;
//! nothing here builds for another toolchain. A seed isn't rebuilt when a
//! task changes: delete `~/.cache/koda-eval/seed/<task>` to have the next
//! `verify` or `run` make it again. A stale seed is safe, only slower.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::project::{self, Stage};
use crate::task::Task;
use crate::{check, util};

/// What a cargo project without a check command is built with.
const DEFAULT_BUILD: &str = "cargo test --no-run";

/// A seed's first build gets at least this long: a koda checkout compiles
/// from nothing here, which a task's check, run against a warm build
/// directory, never has to.
const MIN_BUILD_SECS: u64 = 1800;

/// What `run` and `verify` say of a task that has no seed.
pub const COLD: &str = "no seed (no Cargo.toml at the project's root): \
                        its runs start with an empty build directory";

/// The file that says a seed is complete, with how it was built.
const BUILT: &str = "built";

/// The task's seed build directory, made now if it never was. `None` when
/// the task's project has nothing cargo builds.
pub fn ensure(task: &Task, koda_repo: &Path) -> Result<Option<PathBuf>> {
    let seeds = util::cache_dir().join("seed");
    util::unlistable(&seeds)?;
    let dir = seeds.join(task.id());
    if !dir.join(BUILT).is_file() {
        build(task, koda_repo, &seeds, &dir).with_context(|| format!("seed for {}", task.id()))?;
    }
    let target = dir.join("target");
    Ok(target.is_dir().then_some(target))
}

/// Build the seed beside where it goes, then move it into place whole, so
/// a run never clones half a build and two processes can't mix theirs.
fn build(task: &Task, koda_repo: &Path, seeds: &Path, dir: &Path) -> Result<()> {
    let tmp = seeds.join(format!(".{}", util::unguessable()));
    let made = (|| -> Result<()> {
        let project = tmp.join("project");
        std::fs::create_dir_all(&tmp)?;
        // The start state, and nothing added to it.
        project::materialize(task, Stage::Start, koda_repo, &project)?;
        let out = tmp.join("out");
        std::fs::create_dir_all(&out)?;
        let how = if project.join("Cargo.toml").is_file() {
            let command = match task.spec.check.command.as_deref() {
                Some(c) if c.trim_start().starts_with("cargo ") => c,
                _ => DEFAULT_BUILD,
            };
            eprintln!(
                "building {}'s seed from its start state: {command} ...",
                task.id()
            );
            let limit = Duration::from_secs(task.spec.check.timeout_secs.max(MIN_BUILD_SECS));
            let started = Instant::now();
            let done = check::run_command(
                command,
                &project,
                &out.join("target"),
                &tmp.join("seed.log"),
                limit,
            )?;
            // A start that doesn't compile, or has no such test target,
            // exits nonzero; what did compile is the seed all the same.
            format!(
                "{command}\nexit {:?}, timed out {}, {}s\n",
                done.exit,
                done.timed_out,
                started.elapsed().as_secs()
            )
        } else {
            "no Cargo.toml at the project's root: no seed\n".to_string()
        };
        std::fs::write(out.join(BUILT), how)?;
        // A seed a crashed build left has no `built` file; ours replaces it.
        if dir.exists() && !dir.join(BUILT).is_file() {
            std::fs::remove_dir_all(dir)?;
        }
        // Another process may have finished the same seed meanwhile; theirs
        // is as good.
        if std::fs::rename(&out, dir).is_err() && !dir.join(BUILT).is_file() {
            anyhow::bail!("couldn't move the seed to {}", dir.display());
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    made
}
