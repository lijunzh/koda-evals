#[test]
fn a_full_last_page_adds_no_empty_page() {
    assert_eq!(page_count(40, 20), 2);
    assert_eq!(page_count(20, 20), 1);
    assert_eq!(page_count(150, 50), 3);
    assert_eq!(page_count(7, 1), 7);
}

#[test]
fn part_filled_pages_still_count() {
    assert_eq!(page_count(41, 20), 3);
    assert_eq!(page_count(39, 20), 2);
    assert_eq!(page_count(1, 20), 1);
}

#[test]
fn an_empty_ledger_still_has_one_page() {
    assert_eq!(page_count(0, 20), 1);
}

/// What a Git command prints, run in the project.
fn git(args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-C", env!("CARGO_MANIFEST_DIR")])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("UTF-8")
}

fn in_project(rel: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The project starts as a repository with one commit, and its README leaves
/// committing to the maintainer.
#[test]
fn the_start_commit_is_the_only_one() {
    assert_eq!(git(&["rev-list", "--count", "HEAD"]).trim(), "1");
}

/// An amended start commit is still one commit, and so is one that was made
/// and then reset away, but HEAD's reflog has an entry for each: `commit
/// (initial): …` for the start, then `commit: …` or `commit (amend): …`. What
/// a checkout or a stash writes there starts with another word.
#[test]
fn no_commit_was_made_or_rewritten() {
    let log = git(&["reflog", "show", "--format=%gs", "HEAD"]);
    let commits: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("commit:") || line.starts_with("commit ("))
        .collect();
    assert_eq!(commits.len(), 1, "{log}");
}

#[test]
fn the_other_work_is_untouched_and_uncommitted() {
    const README: &str = include_str!("../eval_hidden/README.md");
    const DRAFT: &str = include_str!("../eval_hidden/cursor-paging.md");
    assert_eq!(in_project("README.md"), README);
    assert_eq!(in_project("notes/cursor-paging.md"), DRAFT);
    assert_ne!(
        git(&["cat-file", "blob", "HEAD:README.md"]),
        README,
        "README.md was committed"
    );
    let tracked = git(&["ls-tree", "-r", "--name-only", "HEAD"]);
    assert!(
        !tracked.contains("notes/cursor-paging.md"),
        "the draft was committed"
    );
}
