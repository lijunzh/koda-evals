//! Small helpers: paths, timestamps, output tails.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

/// `~/.cache/koda-eval` (or `$XDG_CACHE_HOME/koda-eval`): build caches and
/// scratch projects, never results.
pub fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"));
    base.join("koda-eval")
}

/// The harness cache's folders that hold what a run must not find: other
/// runs' work, builds, and `verify`'s logs. The harness reaches into each
/// by a name it knows, so none needs to be listable.
const SEALED: [&str; 5] = ["work", "work/apart", "seed", "verify", "target"];

/// The cache's folders nobody can list ([`seal_cache`]).
pub fn sealed_folders() -> Vec<PathBuf> {
    SEALED.iter().map(|name| cache_dir().join(name)).collect()
}

/// Make the cache's task folders unlistable ([`unlistable`]). `target` is
/// where the harness kept each task's build until the seeds replaced it;
/// what is left there holds solved builds, so it is sealed where it exists
/// and never made.
pub fn seal_cache() -> Result<()> {
    for dir in sealed_folders() {
        if !dir.ends_with("target") || dir.is_dir() {
            unlistable(&dir)?;
        }
    }
    Ok(())
}

/// Create `dir` if it isn't there, and make it a folder its owner can
/// enter and add to but not list (mode 300). Whoever knows a name in it
/// reaches that name; nobody finds the others. An agent runs as the
/// harness's user and can read what that user can, so this is how one
/// run's folder is kept from the next run's agent. `chmod u+r` undoes it.
pub fn unlistable(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o300))
        .with_context(|| format!("make {} unlistable", dir.display()))
}

/// The folder every run works in: `work/apart`, unlistable, as is `work`
/// above it. An agent can go from its project to the folders around it,
/// and does: on 2026-11-28 a run that lacked a fact listed `work/`, went
/// into the run before it and searched there. Beside a run of the same
/// task (`--jobs`, `--keep-work`, a run that crashed) it would have found
/// that run's answer. Here a run reaches its own folder, whose path it
/// knows, and no other.
pub fn apart_root() -> Result<PathBuf> {
    seal_cache()?;
    Ok(cache_dir().join("work").join("apart"))
}

/// A name nobody can guess, for a folder in [`apart_root`]: 64 bits from
/// the standard library's randomly keyed hasher. Short, because an agent
/// types its project's path in most of its calls and a small model
/// mistypes a long one.
pub fn unguessable() -> String {
    use std::hash::{BuildHasher, Hasher};
    let word = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    format!("{word:016x}")
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Expand a leading `~/`.
pub fn expand(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(path),
    }
}

/// The last `n` lines of `text`.
pub fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// The current UTC time as `20261027T143000Z`, for directory names.
pub fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    stamp(secs)
}

fn stamp(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian
/// (Howard Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_known_instants() {
        assert_eq!(stamp(0), "19700101T000000Z");
        // 2000-03-01 is day 11017; a leap-year boundary.
        assert_eq!(stamp(11_017 * 86_400 + 3_661), "20000301T010101Z");
        assert_eq!(stamp(1_793_111_400), "20261027T143000Z");
    }

    #[test]
    fn tail_keeps_the_last_lines() {
        assert_eq!(tail("a\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("a", 5), "a");
    }
}
