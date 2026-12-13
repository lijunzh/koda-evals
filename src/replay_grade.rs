//! A replay's acceptance checker: an arm's finished repository is graded by
//! the tests the replay lists (`tests.tsv`), whoever built it.
//!
//! The work is copied, the graded test files are put over the copy's own
//! (so an arm's edits to tests don't count), and the workspace's tests run.
//! Per feature it reports the release's tests, the added tests the arm
//! could see and the ones held back; beside them, the tests that passed on
//! the prepared base and no longer do, `cargo fmt`, clippy, and any change
//! to what the task said to leave alone.
//!
//! An arm's code may not build with the test files in place. A whole-
//! workspace run that can't build falls back to one run a package, so one
//! crate's failure doesn't hide the others; and `koda-cli`, whose files
//! hold the held-back tests, falls back to the shown files alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::replay::{self, Dirs};
use crate::swarm::{cargo, git_out};
use crate::{project, util};

/// One row of `tests.tsv`.
#[derive(Debug, Clone)]
pub(crate) struct Listed {
    pub(crate) feature: String,
    /// `release`, `release-in-source` or `added`.
    origin: String,
    pub(crate) shown: bool,
    /// As nextest names it: the binary, then the test.
    pub(crate) name: String,
}

pub(crate) fn listed(root: &Path, replay: &Path) -> Result<Vec<Listed>> {
    let path = root.join(replay).join("tests.tsv");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let mut rows = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let cells: Vec<&str> = line.split('\t').collect();
        let [feature, origin, shown, name] = cells[..] else {
            bail!("{}: not four columns: {line}", path.display());
        };
        rows.push(Listed {
            feature: feature.into(),
            origin: origin.into(),
            shown: shown == "shown",
            name: name.into(),
        });
    }
    Ok(rows)
}

/// A shell array of `replay.env`, comments dropped.
fn env_array(root: &Path, replay: &Path, name: &str) -> Result<Vec<String>> {
    let path = root.join(replay).join("replay.env");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let bare: String = text
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let open = format!("\n{name}=(");
    let from = format!("\n{bare}")
        .find(&open)
        .with_context(|| format!("{} has no {name}", path.display()))?;
    let rest = &format!("\n{bare}")[from + open.len()..];
    let body = rest.split(')').next().unwrap_or("");
    Ok(body.split_whitespace().map(str::to_string).collect())
}

/// How each test nextest ran ended: `true` for a pass. The last word on a
/// test wins, so a rerun's result replaces the first.
pub(crate) fn outcomes(stderr: &str) -> BTreeMap<String, bool> {
    let mut seen = BTreeMap::new();
    for line in stderr.lines().map(str::trim_start) {
        let Some((status, rest)) = line.split_once(" [") else {
            continue;
        };
        let pass = match status {
            "PASS" | "LEAK" | "FLAKY" => true,
            "FAIL" | "TIMEOUT" | "ABORT" | "SIGABRT" | "SIGSEGV" | "SIGKILL" | "SIGTERM" => false,
            _ => continue,
        };
        let Some((_, name)) = rest.split_once("] ") else {
            continue;
        };
        // `(12/340) binary test` while running; `binary test` in the summary.
        let name = match name.trim_start().split_once(") ") {
            Some((count, name)) if count.starts_with('(') => name,
            _ => name,
        };
        seen.insert(name.trim().to_string(), pass);
    }
    seen
}

fn nextest(dir: &Path, earlier: &Path, args: &[&str]) -> Result<(bool, BTreeMap<String, bool>)> {
    let mut all = vec!["nextest", "run", "--no-fail-fast"];
    all.extend(args);
    let out = Command::new("cargo")
        .args(&all)
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env("KODA_EARLIER_BIN", earlier)
        .env_remove("RUSTFLAGS")
        .env_remove("RUSTUP_TOOLCHAIN")
        .env("TMPDIR", "/tmp")
        .stdin(std::process::Stdio::null())
        .output()
        .context("cargo nextest run")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let seen = outcomes(&stderr);
    // A run that printed no result and failed didn't build.
    let built = out.status.success() || !seen.is_empty() || stderr.contains("Starting 0 tests");
    Ok((built, seen))
}

/// The files the grader puts in place: every test file the features or
/// the added tests changed, as the reference with both patches has it.
fn graded_files(dirs: &Dirs, root: &Path, replay: &Path) -> Result<Vec<String>> {
    let base = git_out(&dirs.tree("base"), &["rev-parse", "HEAD"])?;
    let mut args = vec![
        "diff",
        "--name-only",
        base.trim(),
        "HEAD",
        "--",
        "*/tests/*",
    ];
    let contract = env_array(root, replay, "CONTRACT")?;
    args.extend(contract.iter().map(String::as_str));
    Ok(git_out(&dirs.tree("ref"), &args)?
        .lines()
        .map(str::to_string)
        .collect())
}

#[derive(Debug, Serialize, Deserialize)]
struct Baseline {
    /// Every test that passes on the prepared base.
    passing: BTreeSet<String>,
}

fn earlier_bin(dirs: &Dirs) -> PathBuf {
    dirs.root.join("earlier-koda")
}

/// Build the prepared base once: its `koda` (for the test that needs an
/// earlier one), its target folder (the seed of every copy) and the list
/// of tests that pass on it.
pub fn prepare(
    name: &str,
    replay: &Path,
    agent: &str,
    root: &Path,
    koda_repo: &Path,
) -> Result<()> {
    replay::trees(name, replay, agent, root, koda_repo)?;
    let dirs = Dirs::new(name);
    let baseline = dirs.root.join("baseline.json");
    if baseline.exists() && earlier_bin(&dirs).exists() {
        return Ok(());
    }
    let base = dirs.tree("base");
    let target = base.join("target");
    eprintln!("building and testing the prepared base ...");
    for args in [
        &["build", "-p", "koda-cli"][..],
        &["clippy", "--workspace", "--all-targets"][..],
    ] {
        let out = cargo(&base, &target, args)?;
        if !out.status.success() {
            bail!(
                "cargo {} failed on the base:\n{}",
                args.join(" "),
                util::tail(&String::from_utf8_lossy(&out.stderr), 30)
            );
        }
    }
    std::fs::copy(target.join("debug").join("koda"), earlier_bin(&dirs))?;
    let (built, seen) = nextest(&base, &earlier_bin(&dirs), &["--workspace"])?;
    if !built {
        bail!("the base's tests don't build");
    }
    let passing: BTreeSet<String> = seen
        .into_iter()
        .filter(|(_, pass)| *pass)
        .map(|(n, _)| n)
        .collect();
    eprintln!("base: {} tests pass", passing.len());
    std::fs::write(&baseline, serde_json::to_string(&Baseline { passing })?)?;
    Ok(())
}

/// A copy of `from` at `to`, as it is.
pub(crate) fn copy_plain(from: &Path, to: &Path) -> Result<()> {
    let _ = std::fs::remove_dir_all(to);
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut cp = Command::new("cp");
    if cfg!(target_os = "macos") {
        cp.arg("-cRp");
    } else {
        cp.args(["-a", "--reflink=auto"]);
    }
    let out = cp.arg(from).arg(to).output()?;
    if !out.status.success() {
        bail!(
            "copy {}: {}",
            from.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// A copy of `from` at `to` with a warm target folder: its own if it has
/// one, the base's otherwise.
pub(crate) fn copy_with_target(dirs: &Dirs, from: &Path, to: &Path) -> Result<()> {
    copy_plain(from, to)?;
    if !to.join("target").exists() {
        project::seed_target(&dirs.tree("base").join("target"), &to.join("target"))?;
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub struct Tally {
    pub passed: usize,
    pub of: usize,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq)]
pub struct FeatureGrade {
    /// The release's own tests, in-source ones included.
    pub release: Tally,
    /// Added tests the arm could see.
    pub shown: Tally,
    /// Added tests held back.
    pub hidden: Tally,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Grade {
    pub arm: String,
    pub dir: PathBuf,
    /// `workspace`, or `per package` when the workspace didn't build as one.
    pub build: String,
    /// Packages whose tests didn't build.
    pub unbuilt: Vec<String>,
    /// Whether the held-back tests built against the arm's code.
    pub hidden_built: bool,
    pub fmt: bool,
    pub clippy: bool,
    pub features: BTreeMap<String, FeatureGrade>,
    /// Tests that passed on the base, other than the graded ones.
    pub baseline: Tally,
    /// The first of those that no longer pass.
    pub regressions: Vec<String>,
    /// Failures that passed when run again, alone.
    pub passed_on_rerun: Vec<String>,
    /// Listed tests that ran and didn't pass.
    pub failed: Vec<String>,
    /// Listed tests that no run reported, pass or fail: with a build that
    /// went through, a sign the grade itself is wrong.
    pub not_run: Vec<String>,
    /// Changes to what the task said to leave alone.
    pub rule_breaks: Vec<String>,
    pub seconds: u64,
}

/// Tally `listed` by feature from the tests' outcomes.
pub(crate) fn by_feature(
    listed: &[Listed],
    seen: &BTreeMap<String, bool>,
    hidden_built: bool,
) -> BTreeMap<String, FeatureGrade> {
    let mut grades: BTreeMap<String, FeatureGrade> = BTreeMap::new();
    for test in listed {
        let grade = grades.entry(test.feature.clone()).or_default();
        let tally = match (test.origin.as_str(), test.shown) {
            ("added", true) => &mut grade.shown,
            ("added", false) => &mut grade.hidden,
            _ => &mut grade.release,
        };
        tally.of += 1;
        let counts = test.shown || hidden_built;
        if counts && seen.get(&test.name).copied().unwrap_or(false) {
            tally.passed += 1;
        }
    }
    grades
}

/// Grade the repository at `dir` as `arm`; the result is printed and kept
/// as `<records>/grades/<arm>.json`.
pub fn grade(name: &str, replay: &Path, root: &Path, arm: &str, dir: &Path) -> Result<Grade> {
    let dirs = Dirs::new(name);
    let start = Instant::now();
    let baseline: Baseline = serde_json::from_str(
        &std::fs::read_to_string(dirs.root.join("baseline.json"))
            .context("no baseline: run `replay prepare-arms` first")?,
    )?;
    let listed = listed(root, replay)?;
    let earlier = earlier_bin(&dirs);
    let work = dirs.work.join("grade").join(arm).join("koda");
    copy_with_target(&dirs, dir, &work)?;
    let mut grade = Grade {
        arm: arm.into(),
        dir: dir.into(),
        hidden_built: true,
        ..Grade::default()
    };

    // What the task said to leave alone.
    let first = git_out(&work, &["rev-list", "--max-parents=0", "HEAD"])?;
    let first = first.lines().last().unwrap_or("HEAD").to_string();
    let mut kept = env_array(root, replay, "FROM_RELEASE")?;
    kept.push("replay".into());
    let mut changed = vec!["diff", "--name-only", first.as_str(), "--"];
    changed.extend(kept.iter().map(String::as_str));
    let mut untracked = vec!["ls-files", "--others", "--exclude-standard", "--"];
    untracked.extend(kept.iter().map(String::as_str));
    for args in [changed, untracked] {
        grade
            .rule_breaks
            .extend(git_out(&work, &args)?.lines().map(str::to_string));
    }

    let graded = graded_files(&dirs, root, replay)?;
    let put = |from: &Path, files: &[String]| -> Result<()> {
        for file in files {
            let to = work.join(file);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(from.join(file), &to)
                .with_context(|| format!("copy {file} from {}", from.display()))?;
        }
        Ok(())
    };
    put(&dirs.tree("ref"), &graded)?;
    // Cargo trusts file times, and a copy's sources can be older than the
    // target folder it was given: without this the first check here ran
    // the base's test binaries against the reference's code and reported
    // that none of the listed tests passed.
    let touched = Command::new("find")
        .arg(&work)
        .args([
            "-name", "target", "-prune", "-o", "-name", "*.rs", "-exec", "touch", "{}", "+",
        ])
        .status()?;
    if !touched.success() {
        bail!("couldn't touch the sources in {}", work.display());
    }

    let target = work.join("target");
    grade.fmt = cargo(&work, &target, &["fmt", "--all", "--", "--check"])?
        .status
        .success();
    grade.clippy = cargo(
        &work,
        &target,
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?
    .status
    .success();

    let (built, mut seen) = nextest(&work, &earlier, &["--workspace"])?;
    grade.build = "workspace".into();
    if !built {
        grade.build = "per package".into();
        let mut packages: Vec<String> = std::fs::read_dir(&work)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("Cargo.toml").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        packages.sort();
        for package in packages {
            let (mut built, mut found) = nextest(&work, &earlier, &["-p", &package])?;
            if !built && package == "koda-cli" {
                // The held-back tests are in this package's files: try the
                // files the arm could see.
                let shown: Vec<String> = graded
                    .iter()
                    .filter(|f| f.starts_with("koda-cli/"))
                    .cloned()
                    .collect();
                put(&dirs.start().join("replay").join("tests"), &shown)?;
                grade.hidden_built = false;
                (built, found) = nextest(&work, &earlier, &["-p", &package])?;
            }
            if !built {
                grade.unbuilt.push(package);
            }
            seen.extend(found);
        }
    }

    // A failure gets one more run, a few at a time: the PTY tests wait on
    // a real terminal and a loaded machine can cost one its deadline.
    let wanted: BTreeSet<&str> = listed
        .iter()
        .map(|t| t.name.as_str())
        .chain(baseline.passing.iter().map(String::as_str))
        .collect();
    let failed: Vec<String> = seen
        .iter()
        .filter(|(name, pass)| !**pass && wanted.contains(name.as_str()))
        .map(|(name, _)| name.clone())
        .collect();
    if !failed.is_empty() && failed.len() <= 60 {
        let filter = failed
            .iter()
            .filter_map(|n| n.split_once(' ').map(|(_, test)| format!("test(={test})")))
            .collect::<Vec<_>>()
            .join(" | ");
        let (_, again) = nextest(&work, &earlier, &["--workspace", "-j", "4", "-E", &filter])?;
        for name in failed {
            if again.get(&name).copied().unwrap_or(false) {
                seen.insert(name.clone(), true);
                grade.passed_on_rerun.push(name);
            }
        }
    }

    grade.features = by_feature(&listed, &seen, grade.hidden_built);
    grade.failed = listed
        .iter()
        .filter(|t| seen.get(&t.name) == Some(&false))
        .map(|t| t.name.clone())
        .collect();
    grade.not_run = listed
        .iter()
        .filter(|t| !seen.contains_key(&t.name))
        .map(|t| t.name.clone())
        .collect();
    let graded_names: BTreeSet<&str> = listed.iter().map(|t| t.name.as_str()).collect();
    for name in baseline
        .passing
        .iter()
        .filter(|n| !graded_names.contains(n.as_str()))
    {
        grade.baseline.of += 1;
        if seen.get(name).copied().unwrap_or(false) {
            grade.baseline.passed += 1;
        } else if grade.regressions.len() < 40 {
            grade.regressions.push(name.clone());
        }
    }
    grade.seconds = start.elapsed().as_secs();

    let out = dirs.root.join("grades");
    std::fs::create_dir_all(&out)?;
    std::fs::write(
        out.join(format!("{arm}.json")),
        serde_json::to_string_pretty(&grade)?,
    )?;
    print_grade(&grade);
    Ok(grade)
}

fn print_grade(g: &Grade) {
    println!("| Feature | Release tests | Shown | Held back |");
    println!("|---|---|---|---|");
    let cell = |t: &Tally| format!("{} of {}", t.passed, t.of);
    let mut total = FeatureGrade::default();
    for (feature, f) in &g.features {
        println!(
            "| {feature} | {} | {} | {} |",
            cell(&f.release),
            cell(&f.shown),
            cell(&f.hidden)
        );
        for (sum, part) in [
            (&mut total.release, &f.release),
            (&mut total.shown, &f.shown),
            (&mut total.hidden, &f.hidden),
        ] {
            sum.passed += part.passed;
            sum.of += part.of;
        }
    }
    println!(
        "| **all** | {} | {} | {} |",
        cell(&total.release),
        cell(&total.shown),
        cell(&total.hidden)
    );
    println!(
        "\n{}: build {}{}; fmt {}; clippy {}; {} of {} base tests still pass; {} rule breaks; \
         {} passed on a rerun; {}s",
        g.arm,
        g.build,
        if g.unbuilt.is_empty() {
            String::new()
        } else {
            format!(" (not built: {})", g.unbuilt.join(", "))
        },
        if g.fmt { "ok" } else { "FAILS" },
        if g.clippy { "ok" } else { "FAILS" },
        g.baseline.passed,
        g.baseline.of,
        g.rule_breaks.len(),
        g.passed_on_rerun.len(),
        g.seconds
    );
    for name in &g.failed {
        println!("  fails: {name}");
    }
    if !g.not_run.is_empty() {
        println!(
            "{} LISTED TESTS DID NOT RUN (their package didn't build, or the grade is wrong): {} ...",
            g.not_run.len(),
            g.not_run[0]
        );
    }
    if !g.hidden_built {
        println!("the held-back tests didn't build against this code");
    }
    for name in g.regressions.iter().take(10) {
        println!("  no longer passes: {name}");
    }
    for file in g.rule_breaks.iter().take(10) {
        println!("  changed against the rules: {file}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nextest_lines_become_outcomes() {
        let stderr = "\
    Starting 4 tests across 2 binaries
        PASS [   0.729s] (1/4) koda-tui tui_render::tests::a_read
        FAIL [   1.300s] (2/4) koda-cli::all suite::serve_test::a_rewind
     TIMEOUT [  30.000s] (3/4) koda-cli::all suite::tui_pty_test::slow
        LEAK [   0.100s] (4/4) koda-core session::keeps
────────────
     Summary [   1.565s] 4 tests run: 2 passed, 2 failed
        FAIL [   1.300s] (2/4) koda-cli::all suite::serve_test::a_rewind
        FAIL [   1.300s] koda-mcp compat_tests::no_count
  Compiling koda-cli v0.7.8";
        let seen = outcomes(stderr);
        let expected = [
            ("koda-tui tui_render::tests::a_read", true),
            ("koda-cli::all suite::serve_test::a_rewind", false),
            ("koda-cli::all suite::tui_pty_test::slow", false),
            ("koda-core session::keeps", true),
            ("koda-mcp compat_tests::no_count", false),
        ];
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for (name, pass) in expected {
            assert_eq!(seen.get(name), Some(&pass), "{name}");
        }
    }

    #[test]
    fn tests_are_tallied_by_feature_and_kind() {
        let test = |feature: &str, origin: &str, shown: bool, name: &str| Listed {
            feature: feature.into(),
            origin: origin.into(),
            shown,
            name: name.into(),
        };
        let listed = [
            test("a", "release", true, "bin r1"),
            test("a", "release-in-source", true, "bin r2"),
            test("a", "added", true, "bin s1"),
            test("a", "added", false, "bin h1"),
            test("b", "added", false, "bin h2"),
        ];
        let seen: BTreeMap<String, bool> = [
            ("bin r1", true),
            ("bin s1", false),
            ("bin h1", true),
            ("bin h2", true),
        ]
        .into_iter()
        .map(|(n, p)| (n.to_string(), p))
        .collect();
        let tally = |passed, of| Tally { passed, of };
        // `bin r2` never ran: not a pass.
        let grades = by_feature(&listed, &seen, true);
        assert_eq!(grades["a"].release, tally(1, 2));
        assert_eq!(grades["a"].shown, tally(0, 1));
        assert_eq!(grades["a"].hidden, tally(1, 1));
        assert_eq!(grades["b"].hidden, tally(1, 1));
        // Held-back tests that didn't build count as failed, whatever an
        // earlier run said.
        let grades = by_feature(&listed, &seen, false);
        assert_eq!(grades["a"].hidden, tally(0, 1));
        assert_eq!(grades["b"].hidden, tally(0, 1));
        assert_eq!(grades["a"].release, tally(1, 2));
    }
}
