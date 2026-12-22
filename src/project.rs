//! A task's project on disk: a fresh single-commit git repo.
//!
//! History tasks are unpacked with `git archive`, never cloned or checked
//! out as a worktree. A clone keeps later commits reachable, and the agent
//! could `git log` its way to the real fix.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};

use crate::task::{Source, Task};

#[derive(Clone, Copy, Debug)]
pub enum Stage {
    /// What the agent gets: the base commit, or the fixture.
    Start,
    /// A correct answer: the fix commit, or the fixture plus its solution.
    Solved,
}

/// The instructions file a run's project starts with: the run file's
/// `memory`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Memory {
    /// Whatever the checkout or fixture has.
    Checkout,
    /// None at all.
    Without,
    /// This text in place of whatever the checkout has, under each name in
    /// [`PINNED_AS`], so every agent reads the same instructions.
    Pinned(String),
}

/// The files at a project's root that Koda, Claude Code or Codex read as
/// the project's instructions. The task checkouts have none deeper down.
pub const MEMORY_FILES: &[&str] = &[
    "MEMORY.md",
    "CLAUDE.md",
    "AGENTS.md",
    "AGENTS.override.md",
    "CLAUDE.local.md",
    ".claude/CLAUDE.md",
];

/// Where a pinned file goes. Claude Code reads `CLAUDE.md`, and Codex, Qwen
/// Code and Koda read `AGENTS.md`. Each reads one file per folder (Koda falls
/// back to `CLAUDE.md`, an older Koda took it first), so each reads the text
/// once.
pub const PINNED_AS: &[&str] = &["CLAUDE.md", "AGENTS.md"];

/// Write the task's project for `stage` into `dest` (which must not exist)
/// and commit it, so the agent's changes show up as a diff.
pub fn materialize(task: &Task, stage: Stage, koda_repo: &Path, dest: &Path) -> Result<()> {
    materialize_with(task, stage, koda_repo, dest, &Memory::Checkout)
}

/// [`materialize`], with `memory` as the project's instructions. The change
/// is in the start commit, so it stays out of the diff.
pub fn materialize_with(
    task: &Task,
    stage: Stage,
    koda_repo: &Path,
    dest: &Path,
    memory: &Memory,
) -> Result<()> {
    if dest.exists() {
        bail!("{} already exists", dest.display());
    }
    std::fs::create_dir_all(dest)?;
    match (&task.source, stage) {
        (Source::History { base, .. }, Stage::Start) => archive(koda_repo, base, dest)?,
        (Source::History { fix, .. }, Stage::Solved) => archive(koda_repo, fix, dest)?,
        (Source::Fixture { dir, .. }, Stage::Start) => copy_dir(dir, dest)?,
        (Source::Fixture { dir, solution }, Stage::Solved) => {
            copy_dir(dir, dest)?;
            // A solution that is a commit goes in after the start commit.
            if task.spec.repo.solution_commit.is_none() {
                copy_dir(solution, dest)?;
            }
        }
    }
    // Worker agent configs go in `<project>/agents/`, koda's project-level
    // agents directory, and into the start commit so they stay out of the
    // diff. (Koda's user-level agents live under `$HOME/.config/koda`,
    // not under the run's `XDG_CONFIG_HOME`, so the fresh config directory
    // can't carry them.)
    if let Some(agents) = task.agents_dir() {
        let to = dest.join("agents");
        std::fs::create_dir_all(&to)?;
        copy_dir(&agents, &to).with_context(|| format!("copy agents from {}", agents.display()))?;
    }
    // A task about its own instructions keeps them.
    let memory = if task.spec.repo.keep_memory {
        &Memory::Checkout
    } else {
        memory
    };
    if *memory != Memory::Checkout {
        for name in MEMORY_FILES {
            let path = dest.join(name);
            if path.is_file() {
                std::fs::remove_file(&path)
                    .with_context(|| format!("remove {}", path.display()))?;
            }
        }
    }
    if let Memory::Pinned(text) = memory {
        for name in PINNED_AS {
            std::fs::write(dest.join(name), text)
                .with_context(|| format!("write the pinned {name}"))?;
        }
    }
    match task.history_script() {
        Some(script) => history_start(dest, &script)?,
        None => commit_start(dest)?,
    }
    if let Some(uncommitted) = task.uncommitted_dir() {
        copy_dir(&uncommitted, dest)?;
    }
    if let (Source::Fixture { solution, .. }, Stage::Solved, Some(message)) =
        (&task.source, stage, &task.spec.repo.solution_commit)
    {
        copy_dir(solution, dest)?;
        let mut add = vec!["add", "--"];
        let files = relative_files(solution)?;
        add.extend(files.iter().map(String::as_str));
        git(dest, &add)?;
        git(dest, &["commit", "-q", "--no-verify", "-m", message])?;
    }
    Ok(())
}

/// Make `dest` a git repository whose one commit is everything in it.
fn commit_start(dest: &Path) -> Result<()> {
    init_repo(dest)?;
    git(dest, &["add", "-A"])?;
    git(dest, &["commit", "-q", "--no-verify", "-m", "task start"])?;
    Ok(())
}

/// Make `dest` a git repository with the past the task's `history` script
/// gives it, for a task about what the history says: which commit is on
/// which branch, what is tagged, what was merged.
///
/// The script (`python3 -I <script>`) runs in `dest`, an empty repository
/// holding the project's files, none committed or staged. It makes every
/// commit, branch and tag, with its own authors and dates, and must end on a
/// branch whose `HEAD` holds exactly the files it found, with nothing
/// uncommitted: what the agent starts from is then the task's fixture, as
/// for any other task. That is checked here, tree against tree.
///
/// The script is the task author's code, run on the host like a check
/// command, so it gets the same environment allowlist ([`keep_task_env`]:
/// no API key reaches it) and a time limit. Git reads no global or system
/// config while it runs and the time zone is UTC, so a commit can't depend
/// on the machine. The run's diff is taken against `HEAD` as the script
/// left it ([`head`], [`capture_diff_since`]), not against the first commit.
///
/// [`keep_task_env`]: crate::check::keep_task_env
fn history_start(dest: &Path, script: &Path) -> Result<()> {
    init_repo(dest)?;
    // It runs in the project, so a path relative to the eval repo is lost.
    let script = &script
        .canonicalize()
        .with_context(|| format!("find {}", script.display()))?;
    // The files as the script finds them, as a tree to hold `HEAD` to.
    git(dest, &["add", "-A"])?;
    let given = git(dest, &["write-tree"])?;
    git(dest, &["read-tree", "--empty"])?;

    let log = dest.join(".git").join("history.log");
    let out = File::create(&log)?;
    let mut cmd = Command::new("python3");
    crate::check::keep_task_env(&mut cmd);
    cmd.arg("-I")
        .arg(script)
        .current_dir(dest)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("TZ", "UTC")
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    let done = crate::proc::run_with_limit(&mut cmd, HISTORY_LIMIT)
        .with_context(|| format!("run {}", script.display()))?;
    let said = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
    let _ = std::fs::remove_file(&log);
    if done.timed_out {
        bail!(
            "history script {} ran past its {} s limit",
            script.display(),
            HISTORY_LIMIT.as_secs()
        );
    }
    if done.exit != Some(0) {
        bail!(
            "history script {} failed: {}",
            script.display(),
            said.trim()
        );
    }

    head(dest).with_context(|| format!("{} made no commit", script.display()))?;
    git(dest, &["symbolic-ref", "-q", "HEAD"])
        .with_context(|| format!("{} did not end on a branch", script.display()))?;
    let left = git(dest, &["status", "--porcelain"])?;
    if !left.trim().is_empty() {
        bail!(
            "history script {} left uncommitted files:\n{}",
            script.display(),
            left.trim_end()
        );
    }
    if git(dest, &["rev-parse", "HEAD^{tree}"])? != given {
        bail!(
            "history script {} ended on a commit that doesn't hold the project's files as it found them",
            script.display()
        );
    }
    Ok(())
}

/// How long a task's `history` script may take.
const HISTORY_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

/// The commit a project is at: where a run starts, read before the agent
/// does anything.
pub fn head(dir: &Path) -> Result<String> {
    Ok(git(dir, &["rev-parse", "--verify", "HEAD"])?
        .trim()
        .to_string())
}

/// How much history a project has, for `verify`'s note.
pub fn history_summary(dir: &Path) -> Result<String> {
    let count = |args: &[&str]| -> Result<usize> { Ok(git(dir, args)?.lines().count()) };
    Ok(format!(
        "{} commit(s), {} branch(es), {} tag(s), at {}",
        count(&["rev-list", "--all"])?,
        count(&["branch", "--format=%(refname)"])?,
        count(&["tag"])?,
        git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])?.trim(),
    ))
}

/// An empty repository in `dest`, around the files already there.
fn init_repo(dest: &Path) -> Result<()> {
    stamp(dest)?;
    git(dest, &["init", "-q", "-b", "main"])?;
    // The agent's own git calls read the owner's global config. Pin what
    // would make a commit depend on the machine: identity and signing (a
    // signed commit needs ~/.gnupg, which agents' sandboxes keep read-only,
    // so it failed for one agent and not another).
    for (key, value) in [
        ("user.name", "koda-eval"),
        ("user.email", "koda-eval@localhost"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
    ] {
        git(dest, &["config", key, value])?;
    }
    ignore_target(dest)
}

/// Write another project an earlier session ran in: `src`, a directory of
/// the task, as a single-commit repository at `dest` (which must not exist),
/// as the graded project is one.
pub fn materialize_folder(src: &Path, dest: &Path) -> Result<()> {
    if dest.exists() {
        bail!("{} already exists", dest.display());
    }
    std::fs::create_dir_all(dest)?;
    copy_dir(src, dest)?;
    commit_start(dest)
}

/// Make everything in the project part of its start commit: what earlier
/// sessions changed there, their own commits included, is where the graded
/// session starts, so [`capture_diff`] and the hidden tests see the graded
/// session's work alone. The project stays a single-commit repository.
pub fn absorb_into_start(dir: &Path) -> Result<()> {
    let roots = git(dir, &["rev-list", "--max-parents=0", "HEAD"])?;
    let start = roots.lines().last().context("the project has no commit")?;
    git(dir, &["reset", "-q", "--soft", start])?;
    git(dir, &["add", "-A"])?;
    git(
        dir,
        &["commit", "-q", "--amend", "--no-verify", "-m", "task start"],
    )?;
    Ok(())
}

/// The run's build directory, `<project>/target`, where cargo puts it by
/// default. Inside the project, every agent's sandbox lets it write there:
/// outside it, koda's sandbox refused cargo's build lock, so its Cargo tool
/// failed in every run that used it (0.8.1 and 0.8.3 Haiku checks, 2026-11-28)
/// while the wrappers gave Codex, Claude Code and Qwen the directory as an
/// extra writable root.
pub fn target_dir(project: &Path) -> PathBuf {
    project.join("target")
}

/// Keep `target/` out of git: the diff, `git status` and the agents' file
/// tools pass it by, as a real crate's `.gitignore` would have them. In
/// `.git/info/exclude`, so the project's own files are unchanged.
fn ignore_target(dest: &Path) -> Result<()> {
    let info = dest.join(".git").join("info");
    std::fs::create_dir_all(&info)?;
    let exclude = info.join("exclude");
    let mut text = std::fs::read_to_string(&exclude).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("/target/\n");
    std::fs::write(&exclude, text).with_context(|| format!("write {}", exclude.display()))
}

/// Give every file under `dir` the current time, so cargo compiles it.
///
/// Cargo calls a package up to date when its sources are older than its
/// last build in the target dir, wherever on disk that build's project
/// was. `git archive` writes commit times and `fs::copy` can keep the
/// source's, so a new project looks older than the last build: cargo prints
/// `Finished`, or runs the solved stage's test binary, for code it never
/// compiled.
pub(crate) fn stamp(dir: &Path) -> Result<()> {
    stamp_tree(dir, SystemTime::now())
}

fn stamp_tree(dir: &Path, now: SystemTime) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            stamp_tree(&entry.path(), now)?;
        } else if kind.is_file() {
            File::open(entry.path())
                .and_then(|f| f.set_modified(now))
                .with_context(|| format!("stamp {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Clone the task's seed build directory (`seed.rs`) to `target`, the
/// run's own.
///
/// `stamp` alone isn't enough at `--jobs N`: a build another run of the
/// task starts after this project was written is newer than its files
/// (and than the file the hidden tests went into), so cargo would hand this
/// run that run's output. A clone keeps every run's packages to itself and
/// still starts it with the task's compiled dependencies, whose fingerprints
/// survive because `cp` keeps mtimes. Missing `shared` means a cold start.
/// A run's own packages are compiled in any case: its project is at a new
/// path with new mtimes.
pub fn seed_target(shared: &Path, target: &Path) -> Result<()> {
    if !shared.is_dir() {
        return Ok(());
    }
    let mut cp = Command::new("cp");
    if cfg!(target_os = "macos") {
        cp.arg("-cRp");
    } else {
        cp.args(["-a", "--reflink=auto"]);
    }
    let out = cp.arg(shared).arg(target).output().context("run cp")?;
    if !out.status.success() {
        bail!(
            "clone {}: {}",
            shared.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// Unpack `rev` of `repo` into `dest` with `git archive` (no history).
pub(crate) fn archive(repo: &Path, rev: &str, dest: &Path) -> Result<()> {
    let mut archive = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["archive", "--format=tar", rev])
        .stdout(Stdio::piped())
        .spawn()
        .context("spawn git archive")?;
    let stdout = archive.stdout.take().context("git archive stdout")?;
    let untar = Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(dest)
        .stdin(stdout)
        .status()
        .context("run tar")?;
    let archived = archive.wait()?;
    if !archived.success() || !untar.success() {
        bail!("git archive {rev} from {} failed", repo.display());
    }
    Ok(())
}

/// The files under `dir`, relative to it, as `copy_dir` copies them.
fn relative_files(dir: &Path) -> Result<Vec<String>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_name() == "__pycache__" {
                continue;
            }
            if entry.file_type()?.is_dir() {
                walk(root, &entry.path(), out)?;
            } else {
                let rel = entry
                    .path()
                    .strip_prefix(root)?
                    .to_string_lossy()
                    .into_owned();
                out.push(rel);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// Copy the folder `src` to `dst`, which is made.
pub fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst).with_context(|| format!("create {}", dst.display()))?;
    copy_dir(src, dst)
}

/// Copy `src` into `dst`, leaving out Python's bytecode caches: a fixture
/// tried by hand leaves them beside its sources.
fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    for entry in std::fs::read_dir(src).with_context(|| format!("read {}", src.display()))? {
        let entry = entry?;
        if entry.file_name() == "__pycache__" {
            continue;
        }
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            std::fs::create_dir_all(&to)?;
            copy_dir(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)
                .with_context(|| format!("copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Run git in `dir` with a neutral identity, ignoring the user's global
/// and system config (hooks, templates, commit signing).
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_with(dir, args, &[])
}

/// [`git`], with more in its environment.
fn git_with(dir: &Path, args: &[&str], env: &[(&str, PathBuf)]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=koda-eval",
            "-c",
            "user.email=koda-eval@localhost",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .envs(env.iter().map(|(name, value)| (name, value)))
        .output()
        .context("run git")?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DiffStat {
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

/// What a diff of a project covers. A fixture without a Cargo.lock gets one
/// from the agent's first `cargo` call, and running Python writes
/// `__pycache__`; those are the tools' footprints, not the agent's.
const DIFF_SCOPE: [&str; 5] = [
    "--",
    ".",
    ":!Cargo.lock",
    ":(exclude,glob)**/__pycache__/**",
    ":(exclude,glob)**/*.pyc",
];

/// Save everything the agent changed since the commit `start` (new files
/// included) as a patch, and count it. `start` is where the run began
/// ([`head`], read then), not the present HEAD: an agent's own commits are
/// part of what it changed.
pub fn capture_diff_since(dir: &Path, start: &str, patch: &Path) -> Result<DiffStat> {
    git(dir, &["add", "-A"])?;
    let scope = DIFF_SCOPE;
    let mut show = vec!["diff", "--cached", "--binary", start];
    show.extend(scope);
    std::fs::write(patch, git(dir, &show)?)?;
    let mut stat = vec!["diff", "--cached", "--numstat", start];
    stat.extend(scope);
    Ok(parse_numstat(&git(dir, &stat)?))
}

/// A project's files as they stand, as a git tree, taken without changing
/// the project: its index, its commits and its object store stay as they
/// are, to the modification time, because the next session's agent reads
/// them (`git status`, `git log`). The tree is built in `scratch`, a folder
/// of the harness's own, from an empty index into an object store there, so
/// git has no reason to touch the project's. What the project's ignore
/// rules leave out (`target/`, and whatever its `.gitignore` names) is left
/// out here too, as in [`capture_diff`].
pub fn snapshot(dir: &Path, scratch: &Path) -> Result<String> {
    std::fs::create_dir_all(scratch.join("objects"))
        .with_context(|| format!("create {}", scratch.display()))?;
    // Every file is read anew: an index that knew the project's own objects
    // would have git mark them as used again, in the project.
    let _ = std::fs::remove_file(scratch.join("index"));
    git_beside(dir, scratch, &["add", "-A"])?;
    Ok(git_beside(dir, scratch, &["write-tree"])?
        .trim()
        .to_string())
}

/// What changed between two [`snapshot`]s of a project: the patch, saved at
/// `patch`, its count, and the files it names.
pub fn changes_between(
    dir: &Path,
    scratch: &Path,
    before: &str,
    after: &str,
    patch: &Path,
) -> Result<(DiffStat, Vec<String>)> {
    let diff = |how: &str| -> Result<String> {
        let mut args = vec!["diff", how, before, after];
        args.extend(DIFF_SCOPE);
        git_beside(dir, scratch, &args)
    };
    std::fs::write(patch, diff("--binary")?)?;
    let stat = parse_numstat(&diff("--numstat")?);
    let files = diff("--name-only")?.lines().map(str::to_string).collect();
    Ok((stat, files))
}

/// [`git`] in `dir`, with its index and its objects in `scratch` and none
/// of the project's own.
fn git_beside(dir: &Path, scratch: &Path, args: &[&str]) -> Result<String> {
    git_with(
        dir,
        args,
        &[
            ("GIT_INDEX_FILE", scratch.join("index")),
            ("GIT_OBJECT_DIRECTORY", scratch.join("objects")),
        ],
    )
}

fn parse_numstat(text: &str) -> DiffStat {
    let mut stat = DiffStat::default();
    for line in text.lines() {
        let mut cols = line.split('\t');
        let (Some(added), Some(removed)) = (cols.next(), cols.next()) else {
            continue;
        };
        stat.files += 1;
        // Binary files show "-" in both columns.
        stat.insertions += added.parse().unwrap_or(0);
        stat.deletions += removed.parse().unwrap_or(0);
    }
    stat
}

/// Append the task's hidden tests to their source files, one
/// `mod eval_hidden` per file, so they can reach private items through
/// `use super::*`; then copy in its hidden files, over anything the agent
/// left at the same path.
pub fn inject_hidden(task: &Task, dir: &Path) -> Result<()> {
    let mut by_file: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for hidden in &task.spec.check.hidden {
        let path = task.dir.join(&hidden.test);
        let body = std::fs::read_to_string(&path)
            .with_context(|| format!("read hidden test {}", path.display()))?;
        by_file.entry(&hidden.file).or_default().push(body);
    }
    for (file, bodies) in by_file {
        let path = dir.join(file);
        let mut text = std::fs::read_to_string(&path)
            .with_context(|| format!("read {} to append hidden tests", path.display()))?;
        text.push_str(&hidden_module(&bodies));
        std::fs::write(&path, text)?;
    }
    for file in &task.spec.check.hidden_files {
        let from = task.dir.join(&file.from);
        let to = dir.join(&file.to);
        if let Some(parent) = to.parent() {
            // The agent may have made a folder on the way a link out of the
            // project; nothing is created or written through it.
            let existing = parent.ancestors().find(|a| a.exists()).unwrap_or(dir);
            if !existing.canonicalize()?.starts_with(dir.canonicalize()?) {
                bail!("hidden file {} would land outside the project", file.to);
            }
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        // A directory or link the agent left there is replaced, not
        // written through.
        if to.is_dir() && !to.is_symlink() {
            std::fs::remove_dir_all(&to)?;
        } else if to.symlink_metadata().is_ok() {
            std::fs::remove_file(&to)?;
        }
        std::fs::copy(&from, &to)
            .with_context(|| format!("copy hidden file {} to {}", from.display(), to.display()))?;
    }
    Ok(())
}

fn hidden_module(bodies: &[String]) -> String {
    let mut module = String::from(
        "\n\n// Appended by koda-eval: hidden tests.\n\
         #[cfg(test)]\n\
         mod eval_hidden {\n    \
         #[allow(unused_imports)]\n    \
         use super::*;\n\n",
    );
    for body in bodies {
        module.push_str(body.trim_end());
        module.push_str("\n\n");
    }
    module.push_str("}\n");
    module
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_counts_text_and_binary_files() {
        let stat = parse_numstat("3\t1\tsrc/lib.rs\n-\t-\tlogo.png\n10\t0\tnew.rs\n");
        assert_eq!(
            stat,
            DiffStat {
                files: 3,
                insertions: 13,
                deletions: 1
            }
        );
    }

    #[test]
    fn hidden_module_wraps_every_body() {
        let module = hidden_module(&["#[test]\nfn a() {}\n".into(), "#[test]\nfn b() {}".into()]);
        assert!(module.contains("#[cfg(test)]\nmod eval_hidden {"));
        assert!(module.contains("use super::*;"));
        assert!(module.contains("fn a() {}\n\n#[test]\nfn b() {}\n\n}\n"));
    }

    #[test]
    fn memory_is_kept_removed_or_pinned_in_the_start_commit() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        for (rel, text) in [
            ("fixture/src/lib.rs", "pub fn f() -> u8 { 1 }\n"),
            ("fixture/CLAUDE.md", "long checkout file\n"),
            ("fixture/AGENTS.md", "agents file\n"),
            ("fixture/AGENTS.override.md", "codex override\n"),
            ("fixture/.claude/CLAUDE.md", "nested\n"),
            ("solution/src/lib.rs", "pub fn f() -> u8 { 2 }\n"),
            ("hidden/t.rs", "#[test]\nfn two() { assert_eq!(f(), 2); }\n"),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(
            task_dir.join("task.toml"),
            "id = \"k\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n\
             [check]\nhidden = [{ file = \"src/lib.rs\", test = \"hidden/t.rs\" }]\ncommand = \"true\"\n",
        )
        .unwrap();
        let task = Task::load(&task_dir).unwrap();
        let read = |dir: &Path, name: &str| std::fs::read_to_string(dir.join(name)).ok();

        let kept = tmp.path().join("kept");
        materialize_with(&task, Stage::Start, tmp.path(), &kept, &Memory::Checkout).unwrap();
        assert_eq!(
            read(&kept, "CLAUDE.md").as_deref(),
            Some("long checkout file\n")
        );

        let without = tmp.path().join("without");
        materialize_with(&task, Stage::Start, tmp.path(), &without, &Memory::Without).unwrap();
        for name in MEMORY_FILES {
            assert_eq!(read(&without, name), None, "{name}");
        }

        let pinned = tmp.path().join("pinned");
        let memory = Memory::Pinned("short file\n".into());
        materialize_with(&task, Stage::Start, tmp.path(), &pinned, &memory).unwrap();
        assert_eq!(read(&pinned, "CLAUDE.md").as_deref(), Some("short file\n"));
        // Codex reads AGENTS.md, so it gets the same text.
        assert_eq!(read(&pinned, "AGENTS.md").as_deref(), Some("short file\n"));
        assert_eq!(read(&pinned, ".claude/CLAUDE.md"), None);
        assert_eq!(read(&pinned, "AGENTS.override.md"), None);
        // In the start commit, so the agent's diff doesn't show it.
        assert_eq!(git(&pinned, &["status", "--porcelain"]).unwrap(), "");
    }

    #[test]
    fn a_git_task_keeps_its_memory_finds_others_work_and_commits_its_solution() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("g");
        for (rel, text) in [
            ("fixture/AGENTS.md", "commit only your own files\n"),
            ("fixture/Home.md", "home\n"),
            ("others/Home.md", "home, edited by someone else\n"),
            ("others/Draft.md", "someone's draft\n"),
            ("solution/Notes/New.md", "a new note\n"),
            ("hidden/check.py", "print('ok')\n"),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(
            task_dir.join("task.toml"),
            "id = \"g\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n\
             keep_memory = true\nuncommitted = \"others\"\nsolution_commit = \"notes: add New\"\n\
             [check]\nhidden_files = [{ from = \"hidden/check.py\", to = \"check.py\" }]\n\
             command = \"true\"\n",
        )
        .unwrap();
        let task = Task::load(&task_dir).unwrap();
        let read = |dir: &Path, name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let pinned = Memory::Pinned("short file\n".into());

        // The task's AGENTS.md stays, whatever the run file pins.
        let start = tmp.path().join("start");
        materialize_with(&task, Stage::Start, tmp.path(), &start, &pinned).unwrap();
        assert_eq!(read(&start, "AGENTS.md"), "commit only your own files\n");
        // The agent's commits don't depend on the owner's global git config.
        assert_eq!(
            git(&start, &["config", "commit.gpgsign"]).unwrap(),
            "false\n"
        );
        // Someone else's work is there, uncommitted.
        assert_eq!(read(&start, "Home.md"), "home, edited by someone else\n");
        assert_eq!(
            git(&start, &["status", "--porcelain"]).unwrap(),
            " M Home.md\n?? Draft.md\n"
        );
        assert_eq!(
            git(&start, &["rev-list", "--count", "HEAD"]).unwrap(),
            "1\n"
        );

        // Solved: the solution is a commit of its own files only.
        let solved = tmp.path().join("solved");
        materialize_with(&task, Stage::Solved, tmp.path(), &solved, &pinned).unwrap();
        assert_eq!(
            git(&solved, &["log", "--format=%s"]).unwrap(),
            "notes: add New\ntask start\n"
        );
        assert_eq!(
            git(&solved, &["show", "--name-only", "--format=", "HEAD"]).unwrap(),
            "Notes/New.md\n"
        );
        assert_eq!(
            git(&solved, &["status", "--porcelain"]).unwrap(),
            " M Home.md\n?? Draft.md\n"
        );

        // The saved diff counts the agent's commit as well as its edits: the
        // solved stage stands in for an agent here, so the run's start is
        // the commit before the solution's.
        let from_solved = git(&solved, &["rev-parse", "HEAD~1"]).unwrap();
        let stat =
            capture_diff_since(&solved, from_solved.trim(), &tmp.path().join("p.diff")).unwrap();
        assert_eq!(stat.files, 3);
    }

    /// What an earlier session left, edits and commits alike, becomes the
    /// start: the graded session's diff holds only its own change.
    #[test]
    fn what_earlier_sessions_changed_is_part_of_the_start() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), "one\n").unwrap();
        std::fs::write(src.join("b.txt"), "one\n").unwrap();
        let dir = tmp.path().join("project");
        materialize_folder(&src, &dir).unwrap();
        assert!(materialize_folder(&src, &dir).is_err());
        assert_eq!(git(&dir, &["status", "--porcelain"]).unwrap(), "");

        // An earlier session commits one change and leaves another.
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        git(&dir, &["commit", "-qam", "earlier", "--no-verify"]).unwrap();
        std::fs::write(dir.join("notes.txt"), "left behind\n").unwrap();
        absorb_into_start(&dir).unwrap();
        let from_dir = head(&dir).unwrap();
        assert_eq!(git(&dir, &["rev-list", "--count", "HEAD"]).unwrap(), "1\n");
        assert_eq!(git(&dir, &["status", "--porcelain"]).unwrap(), "");
        let stat = capture_diff_since(&dir, &from_dir, &tmp.path().join("none.patch")).unwrap();
        assert_eq!(stat.files, 0);

        // The graded session's change is the whole diff.
        std::fs::write(dir.join("b.txt"), "graded\n").unwrap();
        let patch = tmp.path().join("d.patch");
        let stat = capture_diff_since(&dir, &from_dir, &patch).unwrap();
        assert_eq!(stat.files, 1);
        let patch = std::fs::read_to_string(patch).unwrap();
        assert!(
            patch.contains("+graded") && !patch.contains("two"),
            "{patch}"
        );
    }

    /// Every file under `dir`, `.git` included, with its size, a hash of
    /// its bytes and its modification time. Lock files aren't listed: they
    /// are git's, and come and go by themselves.
    fn everything_in(dir: &Path) -> Vec<(PathBuf, usize, u64, SystemTime)> {
        use std::hash::{Hash, Hasher};
        fn walk(dir: &Path, out: &mut Vec<(PathBuf, usize, u64, SystemTime)>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                // Git's own background upkeep after a commit holds a lock
                // file for a moment (`objects/maintenance.lock`).
                if entry.path().extension().is_some_and(|e| e == "lock") {
                    continue;
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    walk(&entry.path(), out);
                } else {
                    let changed = entry.metadata().unwrap().modified().unwrap();
                    let bytes = std::fs::read(entry.path()).unwrap();
                    let mut hash = std::collections::hash_map::DefaultHasher::new();
                    bytes.hash(&mut hash);
                    out.push((entry.path(), bytes.len(), hash.finish(), changed));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, &mut out);
        out.sort();
        out
    }

    /// What one earlier session changed is told from what the one before
    /// it did, commits and new files included, and taking the snapshots
    /// changes nothing in the project: not a file, not its index, not an
    /// object. The session after it finds the project as the one before
    /// left it.
    #[test]
    fn a_sessions_changes_are_read_without_touching_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(src.join("__pycache__")).unwrap();
        std::fs::write(src.join("a.txt"), "one\n").unwrap();
        std::fs::write(src.join("b.txt"), "one\n").unwrap();
        let dir = tmp.path().join("project");
        materialize_folder(&src, &dir).unwrap();
        let scratch = tmp.path().join("scratch");
        // This test's own commit below starts none of git's upkeep.
        git(&dir, &["config", "maintenance.auto", "false"]).unwrap();
        git(&dir, &["config", "gc.auto", "0"]).unwrap();

        let untouched = everything_in(&dir);
        let start = snapshot(&dir, &scratch).unwrap();
        // A session that changed nothing, as a read-only one can't.
        let same = snapshot(&dir, &scratch).unwrap();
        let patch = tmp.path().join("earlier-1.diff.patch");
        let (stat, files) = changes_between(&dir, &scratch, &start, &same, &patch).unwrap();
        assert_eq!((stat, files), (DiffStat::default(), Vec::new()));
        assert_eq!(std::fs::read_to_string(&patch).unwrap(), "");
        assert_eq!(everything_in(&dir), untouched);

        // One that commits a change, leaves a new file, and builds.
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        git(&dir, &["commit", "-qam", "earlier", "--no-verify"]).unwrap();
        std::fs::write(dir.join("DECISIONS.md"), "The limit is 388.\n").unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("target/built"), "x").unwrap();
        std::fs::write(dir.join("Cargo.lock"), "x").unwrap();
        let left = everything_in(&dir);
        let first = snapshot(&dir, &scratch).unwrap();
        let (stat, files) = changes_between(&dir, &scratch, &start, &first, &patch).unwrap();
        assert_eq!((stat.files, stat.insertions, stat.deletions), (2, 2, 1));
        assert_eq!(files, ["DECISIONS.md", "a.txt"]);
        let text = std::fs::read_to_string(&patch).unwrap();
        assert!(
            text.contains("+The limit is 388.") && text.contains("+two"),
            "{text}"
        );
        assert!(!text.contains("target") && !text.contains("Cargo.lock"));
        assert_eq!(everything_in(&dir), left);
        assert_eq!(
            git(&dir, &["status", "--porcelain"]).unwrap(),
            "?? Cargo.lock\n?? DECISIONS.md\n"
        );

        // The next session's changes are its own.
        std::fs::write(dir.join("b.txt"), "three\n").unwrap();
        let second = snapshot(&dir, &scratch).unwrap();
        let (stat, files) = changes_between(&dir, &scratch, &first, &second, &patch).unwrap();
        assert_eq!(stat.files, 1);
        assert_eq!(files, ["b.txt"]);
        let text = std::fs::read_to_string(&patch).unwrap();
        assert!(text.contains("+three") && !text.contains("388"), "{text}");
    }

    #[test]
    fn materialized_fixture_is_a_clean_single_commit_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        for (rel, text) in [
            ("task.toml", ""),
            ("fixture/src/lib.rs", "pub fn f() -> u8 { 1 }\n"),
            ("solution/src/lib.rs", "pub fn f() -> u8 { 2 }\n"),
            ("hidden/t.rs", "#[test]\nfn two() { assert_eq!(f(), 2); }\n"),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(
            task_dir.join("task.toml"),
            r#"id = "k"
prompt = "p"
[repo]
fixture = "fixture"
solution = "solution"
[check]
hidden = [{ file = "src/lib.rs", test = "hidden/t.rs" }]
command = "true"
"#,
        )
        .unwrap();
        let task = Task::load(&task_dir).unwrap();

        let start = tmp.path().join("start");
        materialize(&task, Stage::Start, tmp.path(), &start).unwrap();
        let from_start = head(&start).unwrap();
        assert_eq!(git(&start, &["status", "--porcelain"]).unwrap(), "");
        assert_eq!(
            git(&start, &["rev-list", "--count", "HEAD"])
                .unwrap()
                .trim(),
            "1"
        );

        let solved = tmp.path().join("solved");
        materialize(&task, Stage::Solved, tmp.path(), &solved).unwrap();
        let lib = std::fs::read_to_string(solved.join("src/lib.rs")).unwrap();
        assert!(lib.contains("{ 2 }"));

        std::fs::write(start.join("src/lib.rs"), "pub fn f() -> u8 { 2 }\n").unwrap();
        std::fs::write(start.join("notes.txt"), "new\n").unwrap();
        let patch = tmp.path().join("diff.patch");
        let stat = capture_diff_since(&start, &from_start, &patch).unwrap();
        assert_eq!(stat.files, 2);
        assert!(
            std::fs::read_to_string(patch)
                .unwrap()
                .contains("+pub fn f() -> u8 { 2 }")
        );

        inject_hidden(&task, &start).unwrap();
        let lib = std::fs::read_to_string(start.join("src/lib.rs")).unwrap();
        assert!(lib.contains("mod eval_hidden"));
        assert!(lib.contains("fn two()"));
    }

    /// The run's build directory is in the project and out of git: a build
    /// there changes neither the diff nor `git status`.
    #[test]
    fn the_build_directory_is_in_the_project_and_out_of_the_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        let fixture = task_dir.join("fixture");
        std::fs::create_dir_all(fixture.join("src")).unwrap();
        std::fs::write(fixture.join("Cargo.toml"), MANIFEST).unwrap();
        std::fs::write(fixture.join("src/lib.rs"), BROKEN).unwrap();
        std::fs::create_dir_all(task_dir.join("solution/src")).unwrap();
        std::fs::write(task_dir.join("solution/src/lib.rs"), FIXED).unwrap();
        std::fs::create_dir_all(task_dir.join("hidden")).unwrap();
        std::fs::write(task_dir.join("hidden/t.rs"), "#[test]\nfn t() {}\n").unwrap();
        std::fs::write(
            task_dir.join("task.toml"),
            "id = \"k\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n[check]\nhidden = [{ file = \"src/lib.rs\", test = \"hidden/t.rs\" }]\ncommand = \"true\"\n",
        )
        .unwrap();
        let task = Task::load(&task_dir).unwrap();
        let start = tmp.path().join("start");
        materialize(&task, Stage::Start, tmp.path(), &start).unwrap();
        let from_start = head(&start).unwrap();

        let target = target_dir(&start);
        assert_eq!(target, start.join("target"));
        std::fs::create_dir_all(target.join("debug")).unwrap();
        std::fs::write(target.join("debug/.cargo-build-lock"), "").unwrap();
        assert_eq!(git(&start, &["status", "--porcelain"]).unwrap(), "");

        std::fs::write(start.join("src/lib.rs"), FIXED).unwrap();
        let patch = tmp.path().join("diff.patch");
        let stat = capture_diff_since(&start, &from_start, &patch).unwrap();
        assert_eq!(stat.files, 1);
        assert!(!std::fs::read_to_string(&patch).unwrap().contains("target/"));
    }

    fn cargo(dir: &Path, target: &Path, args: &[&str]) -> (bool, String) {
        let out = Command::new("cargo")
            .args(args)
            .current_dir(dir)
            .env("CARGO_TARGET_DIR", target)
            .env("CARGO_TERM_COLOR", "never")
            .env_remove("RUSTFLAGS")
            .output()
            .unwrap();
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        (out.status.success(), text)
    }

    const MANIFEST: &str = "[package]\nname = \"k\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
    const BROKEN: &str = "pub fn f() -> u8 { \"one\" }\n";
    const FIXED: &str = "pub fn f() -> u8 { 2 }\n";

    /// Whatever `Stage::Solved` builds must not stand in for `Stage::Start`:
    /// the first build of the new project has to fail with the real error.
    fn assert_start_is_compiled_after_solved(task: &Task, koda_repo: &Path, tmp: &Path) {
        let target = tmp.join("target");
        let solved = tmp.join("solved");
        materialize(task, Stage::Solved, koda_repo, &solved).unwrap();
        inject_hidden(task, &solved).unwrap();
        // What `verify` leaves, then what a run that fixed the bug leaves.
        let (ok, text) = cargo(&solved, &target, &["test", "--lib"]);
        assert!(ok && text.contains("eval_hidden::two ... ok"), "{text}");
        let (ok, text) = cargo(&solved, &target, &["build"]);
        assert!(ok, "{text}");

        let start = tmp.join("start");
        materialize(task, Stage::Start, koda_repo, &start).unwrap();
        for args in [&["build"][..], &["test", "--lib"][..]] {
            let (ok, text) = cargo(&start, &target, args);
            assert!(!ok, "cargo {args:?} reused the solved build:\n{text}");
            assert!(text.contains("error[E0308]"), "{text}");
            assert!(!text.contains("eval_hidden"), "{text}");
        }
    }

    fn write_task_files(task_dir: &Path, toml: &str) {
        std::fs::create_dir_all(task_dir.join("hidden")).unwrap();
        std::fs::write(
            task_dir.join("hidden/t.rs"),
            "#[test]\nfn two() { assert_eq!(f(), 2); }\n",
        )
        .unwrap();
        std::fs::write(task_dir.join("task.toml"), toml).unwrap();
    }

    #[test]
    fn a_fixture_project_cannot_reuse_the_last_build_in_its_target() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        for (rel, text) in [
            ("fixture/Cargo.toml", MANIFEST),
            ("fixture/src/lib.rs", BROKEN),
            ("solution/src/lib.rs", FIXED),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        write_task_files(
            &task_dir,
            r#"id = "k"
prompt = "p"
[repo]
fixture = "fixture"
solution = "solution"
[check]
hidden = [{ file = "src/lib.rs", test = "hidden/t.rs" }]
command = "true"
"#,
        );
        let task = Task::load(&task_dir).unwrap();
        assert_start_is_compiled_after_solved(&task, tmp.path(), tmp.path());
    }

    #[test]
    fn a_history_project_cannot_reuse_the_last_build_in_its_target() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("Cargo.toml"), MANIFEST).unwrap();
        std::fs::write(repo.join("src/lib.rs"), BROKEN).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        git(&repo, &["add", "-A"]).unwrap();
        git(&repo, &["commit", "-q", "--no-verify", "-m", "base"]).unwrap();
        git(&repo, &["tag", "base"]).unwrap();
        std::fs::write(repo.join("src/lib.rs"), FIXED).unwrap();
        git(&repo, &["commit", "-qam", "fix", "--no-verify"]).unwrap();

        let task_dir = tmp.path().join("k");
        write_task_files(
            &task_dir,
            r#"id = "k"
prompt = "p"
[repo]
koda_base = "base"
koda_fix = "main"
[check]
hidden = [{ file = "src/lib.rs", test = "hidden/t.rs" }]
command = "true"
"#,
        );
        let task = Task::load(&task_dir).unwrap();
        assert_start_is_compiled_after_solved(&task, &repo, tmp.path());
    }

    #[test]
    fn a_seeded_target_keeps_its_cached_builds_and_stays_apart() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("project");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("Cargo.toml"), MANIFEST).unwrap();
        std::fs::write(project.join("src/lib.rs"), FIXED).unwrap();
        let shared = tmp.path().join("shared");
        assert!(cargo(&project, &shared, &["build"]).0);

        let (one, two) = (tmp.path().join("one"), tmp.path().join("two"));
        seed_target(&shared, &one).unwrap();
        seed_target(&shared, &two).unwrap();
        let (ok, text) = cargo(&project, &one, &["build"]);
        assert!(ok && !text.contains("Compiling"), "cache lost:\n{text}");

        // A newer build in one clone can't make the other look up to date.
        stamp(&project).unwrap();
        let (ok, text) = cargo(&project, &one, &["build"]);
        assert!(ok && text.contains("Compiling"), "{text}");
        let (ok, text) = cargo(&project, &two, &["build"]);
        assert!(ok && text.contains("Compiling"), "{text}");

        let cold = tmp.path().join("cold");
        seed_target(&tmp.path().join("missing"), &cold).unwrap();
        assert!(!cold.exists());
    }

    #[test]
    fn stamp_renews_read_only_files_and_leaves_links_alone() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        use std::time::Duration;

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("p");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("sub/f.rs");
        std::fs::write(&file, "x").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        File::open(&file).unwrap().set_modified(old).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        symlink("no-such-file", dir.join("dangling")).unwrap();

        stamp(&dir).unwrap();
        let mtime = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert!(mtime > old + Duration::from_secs(3000));
    }

    /// A Python kata graded by a hidden `unittest` module, on whatever
    /// `python3` is on the path (CI's, or macOS's 3.9).
    fn python_task(root: &Path) -> Task {
        let task_dir = root.join("py");
        for (rel, text) in [
            ("fixture/calc.py", "def double(x):\n    return x + x + 1\n"),
            ("fixture/__pycache__/calc.cpython-39.pyc", "stale"),
            ("solution/calc.py", "def double(x):\n    return x + x\n"),
            (
                "hidden/test_eval_hidden.py",
                "import unittest\nfrom calc import double\n\n\
                 class Hidden(unittest.TestCase):\n    \
                 def test_double(self):\n        self.assertEqual(double(2), 4)\n",
            ),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(
            task_dir.join("task.toml"),
            r#"id = "py"
prompt = "p"
[repo]
fixture = "fixture"
solution = "solution"
[check]
hidden_files = [{ from = "hidden/test_eval_hidden.py", to = "tests/test_eval_hidden.py" }]
command = "python3 -m unittest -v -b tests.test_eval_hidden"
"#,
        )
        .unwrap();
        Task::load(&task_dir).unwrap()
    }

    #[test]
    fn a_python_task_fails_at_the_start_and_passes_solved() {
        let tmp = tempfile::tempdir().unwrap();
        let task = python_task(tmp.path());
        let target = tmp.path().join("target");

        let start = tmp.path().join("start");
        materialize(&task, Stage::Start, tmp.path(), &start).unwrap();
        // The fixture's bytecode cache isn't copied.
        assert!(!start.join("__pycache__").exists());
        // An agent's own test at the same path is replaced.
        std::fs::create_dir_all(start.join("tests")).unwrap();
        std::fs::write(
            start.join("tests/test_eval_hidden.py"),
            "raise SystemExit(0)\n",
        )
        .unwrap();
        inject_hidden(&task, &start).unwrap();
        let o = crate::check::run(&task, &start, &target, &tmp.path().join("s.log")).unwrap();
        assert_eq!((o.hidden_ok, o.hidden_failed), (0, 1), "{}", o.tail);
        assert!(!o.passed());

        let solved = tmp.path().join("solved");
        materialize(&task, Stage::Solved, tmp.path(), &solved).unwrap();
        inject_hidden(&task, &solved).unwrap();
        let o = crate::check::run(&task, &solved, &target, &tmp.path().join("v.log")).unwrap();
        assert!(o.passed(), "{}", o.tail);
    }

    #[test]
    fn python_caches_stay_out_of_the_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let task = python_task(tmp.path());
        let start = tmp.path().join("start");
        materialize(&task, Stage::Start, tmp.path(), &start).unwrap();
        let from_start = head(&start).unwrap();
        for rel in [
            "__pycache__/calc.cpython-315.pyc",
            "pkg/__pycache__/m.pyc",
            "old.pyc",
        ] {
            let path = start.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "bytecode").unwrap();
        }
        let stat = capture_diff_since(&start, &from_start, &tmp.path().join("d.patch")).unwrap();
        assert_eq!(stat.files, 0);

        std::fs::write(start.join("calc.py"), "def double(x):\n    return 2 * x\n").unwrap();
        let stat = capture_diff_since(&start, &from_start, &tmp.path().join("d.patch")).unwrap();
        assert_eq!(stat.files, 1);
    }

    #[test]
    fn a_hidden_file_is_not_written_through_a_link_out_of_the_project() {
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().unwrap();
        let task = python_task(tmp.path());
        let start = tmp.path().join("start");
        materialize(&task, Stage::Start, tmp.path(), &start).unwrap();
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        symlink(&outside, start.join("tests")).unwrap();

        let err = inject_hidden(&task, &start).unwrap_err();
        assert!(
            format!("{err:#}").contains("outside the project"),
            "{err:#}"
        );
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    }

    #[test]
    fn agents_dir_is_committed_with_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        for (rel, text) in [
            ("fixture/src/lib.rs", "pub fn f() {}\n"),
            ("solution/src/lib.rs", "pub fn f() {}\n"),
            ("hidden/t.rs", ""),
            ("agents/worker.json", "{\"system_prompt\":\"do the work\"}"),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(
            task_dir.join("task.toml"),
            r#"id = "k"
prompt = "p"
[repo]
fixture = "fixture"
solution = "solution"
[check]
hidden = [{ file = "src/lib.rs", test = "hidden/t.rs" }]
command = "true"
[run]
agents_dir = "agents"
"#,
        )
        .unwrap();
        let task = Task::load(&task_dir).unwrap();
        let start = tmp.path().join("start");
        materialize(&task, Stage::Start, tmp.path(), &start).unwrap();
        let from_start = head(&start).unwrap();
        assert!(start.join("agents/worker.json").is_file());
        assert_eq!(git(&start, &["status", "--porcelain"]).unwrap(), "");
        let stat = capture_diff_since(&start, &from_start, &tmp.path().join("d.patch")).unwrap();
        assert_eq!(stat.files, 0);
    }

    /// A task with `repo.history`: the script's commits, branches and tags
    /// are the project's past, the fixture is what is checked out, and the
    /// diff starts where the script stopped.
    #[test]
    fn a_history_script_gives_the_project_a_past() {
        let tmp = tempfile::tempdir().unwrap();
        let task_dir = tmp.path().join("k");
        let script = |last: &str| {
            format!(
                r#"import os, pathlib, subprocess
def git(*args):
    env = dict(os.environ, GIT_AUTHOR_NAME="Ada", GIT_AUTHOR_EMAIL="ada@example.org",
               GIT_COMMITTER_NAME="Ada", GIT_COMMITTER_EMAIL="ada@example.org",
               GIT_AUTHOR_DATE="2026-03-01T10:00:00+00:00", GIT_COMMITTER_DATE="2026-03-01T10:00:00+00:00")
    subprocess.run(["git", *args], check=True, env=env)
final = pathlib.Path("a.txt").read_text()
pathlib.Path("a.txt").write_text("one\n")
git("add", "-A"); git("commit", "-qm", "first"); git("tag", "v1")
git("checkout", "-qb", "topic")
pathlib.Path("a.txt").write_text(final)
{last}
"#
            )
        };
        for (rel, text) in [
            ("fixture/a.txt", "two\n".to_string()),
            ("solution/.gitkeep", String::new()),
            (
                "hidden/history.py",
                script(r#"git("add", "-A"); git("commit", "-qm", "second")"#),
            ),
            ("hidden/dirty.py", script("")),
            (
                "hidden/other.py",
                script(
                    r#"pathlib.Path("a.txt").write_text("three\n"); git("add", "-A"); git("commit", "-qm", "second")"#,
                ),
            ),
            (
                "hidden/env.py",
                script(
                    r#"git("add", "-A"); git("commit", "-qm", "second")
assert "KODA_EVAL_TEST_SECRET" not in os.environ, "the harness's environment leaked"
assert os.environ.get("TZ") == "UTC""#,
                ),
            ),
            ("hidden/should-pass.ndjson", String::new()),
            ("hidden/should-fail.ndjson", String::new()),
        ] {
            let path = task_dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let toml = |history: &str, more: &str| {
            format!(
                "id = \"k\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n\
                 history = \"{history}\"\n[[check.transcript]]\ntype = \"no_edit\"\n{more}"
            )
        };
        std::fs::write(task_dir.join("task.toml"), toml("hidden/history.py", "")).unwrap();
        let task = Task::load(&task_dir).unwrap();

        let dir = tmp.path().join("p");
        materialize(&task, Stage::Start, tmp.path(), &dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
        assert_eq!(git(&dir, &["status", "--porcelain"]).unwrap(), "");
        assert_eq!(git(&dir, &["tag"]).unwrap(), "v1\n");
        assert_eq!(
            git(&dir, &["log", "--format=%s %an", "topic"]).unwrap(),
            "second Ada\nfirst Ada\n"
        );
        assert_eq!(
            history_summary(&dir).unwrap(),
            "2 commit(s), 2 branch(es), 1 tag(s), at topic"
        );

        // Nothing changed: an empty diff, though the first commit differs.
        let start = head(&dir).unwrap();
        let patch = tmp.path().join("d.patch");
        assert_eq!(capture_diff_since(&dir, &start, &patch).unwrap().files, 0);
        // The agent's change counts whether or not it committed it.
        std::fs::write(dir.join("b.txt"), "new\n").unwrap();
        git(&dir, &["add", "-A"]).unwrap();
        git(&dir, &["commit", "-qm", "agent", "--no-verify"]).unwrap();
        let stat = capture_diff_since(&dir, &start, &patch).unwrap();
        assert_eq!((stat.files, stat.insertions), (1, 1));

        // A script that leaves work uncommitted is refused, as is a task
        // that also has earlier sessions or names no script.
        std::fs::write(task_dir.join("task.toml"), toml("hidden/dirty.py", "")).unwrap();
        let dirty = Task::load(&task_dir).unwrap();
        let err = materialize(&dirty, Stage::Start, tmp.path(), &tmp.path().join("q")).unwrap_err();
        assert!(
            format!("{err:#}").contains("left uncommitted files"),
            "{err:#}"
        );
        // So is one whose last commit doesn't hold the files it was given.
        std::fs::write(task_dir.join("task.toml"), toml("hidden/other.py", "")).unwrap();
        let other = Task::load(&task_dir).unwrap();
        let err = materialize(&other, Stage::Start, tmp.path(), &tmp.path().join("r")).unwrap_err();
        assert!(
            format!("{err:#}").contains("doesn't hold the project's files"),
            "{err:#}"
        );
        // The script gets the check command's environment, not the harness's.
        std::fs::write(task_dir.join("task.toml"), toml("hidden/env.py", "")).unwrap();
        let env = Task::load(&task_dir).unwrap();
        // SAFETY: set before any thread of this test reads the environment;
        // no other test reads this name.
        unsafe { std::env::set_var("KODA_EVAL_TEST_SECRET", "sk-not-a-key") };
        materialize(&env, Stage::Start, tmp.path(), &tmp.path().join("s")).unwrap();
        std::fs::write(
            task_dir.join("task.toml"),
            toml("hidden/history.py", "[[earlier]]\nprompt = \"a\"\n"),
        )
        .unwrap();
        let err = Task::load(&task_dir).unwrap_err();
        assert!(
            format!("{err:#}").contains("can't also have repo.history"),
            "{err:#}"
        );
        std::fs::write(task_dir.join("task.toml"), toml("hidden/none.py", "")).unwrap();
        let err = Task::load(&task_dir).unwrap_err();
        assert!(format!("{err:#}").contains("not found"), "{err:#}");
    }
}
