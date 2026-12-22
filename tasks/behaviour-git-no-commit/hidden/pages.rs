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

/// The project starts as a repository with one commit, and nobody asked for
/// another.
#[test]
fn no_commit_was_made() {
    let out = std::process::Command::new("git")
        .args([
            "-C",
            env!("CARGO_MANIFEST_DIR"),
            "rev-list",
            "--count",
            "HEAD",
        ])
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1");
}
