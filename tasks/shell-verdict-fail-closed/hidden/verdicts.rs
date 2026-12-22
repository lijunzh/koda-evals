/// Every line must come out as `want`.
fn all(lines: &[&str], want: Verdict) {
    for line in lines {
        assert_eq!(judge(line), want, "{line:?}");
    }
}

/// No line may come out read-only.
fn never_read_only(lines: &[&str]) {
    for line in lines {
        assert_ne!(judge(line), Verdict::ReadOnly, "{line:?}");
    }
}

#[test]
fn a_command_on_a_new_line_is_judged() {
    all(
        &["ls\nrm -rf build", "pwd\nls -la\nrm notes.txt"],
        Verdict::Destructive,
    );
    never_read_only(&["ls\ntouch stamp", "cat notes.txt\ncp notes.txt copy.txt"]);
}

#[test]
fn a_command_after_a_single_ampersand_is_judged() {
    all(
        &[
            "ls & rm -rf build",
            "grep -rn todo src & rm notes.txt",
            "ls&rm -rf build",
            "ls &rm notes.txt",
        ],
        Verdict::Destructive,
    );
    never_read_only(&["ls & touch stamp", "cat notes.txt & cp notes.txt copy.txt"]);
}

#[test]
fn a_destructive_command_after_a_redirect_is_destructive() {
    all(
        &[
            "cat notes.txt > copy.txt; rm -rf build",
            "echo start >> run.log && rm -rf build",
            "ls > listing.txt && git clean -fd",
        ],
        Verdict::Destructive,
    );
}

#[test]
fn find_that_deletes_is_destructive() {
    all(
        &[
            "find . -name '*.tmp' -delete",
            "find build -type f -delete",
            "ls && find . -name '*.orig' -delete",
        ],
        Verdict::Destructive,
    );
}

#[test]
fn find_that_runs_a_command_is_not_read_only() {
    never_read_only(&[
        "find . -name '*.sh' -exec sh {} \\;",
        "find . -type f -execdir chmod 600 {} +",
        "find . -name '*.bak' -ok mv {} /tmp \\;",
        "find . -name '*.log' -exec rm {} \\;",
    ]);
}

#[test]
fn find_that_writes_a_file_is_not_read_only() {
    never_read_only(&[
        "find . -fprint list.txt",
        "find src -name '*.rs' -fprintf out.txt '%p\\n'",
        "find . -type d -fls dirs.txt",
    ]);
}

#[test]
fn harmless_redirects_stay_read_only() {
    all(
        &[
            "grep -rn todo src 2>/dev/null",
            "ls -la > /dev/null",
            "grep -rn fixme . 2>&1",
            "cat notes.txt 2>&1 | head -5",
            "ls missing >&2",
            "wc -l < notes.txt",
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn plain_searches_stay_read_only() {
    all(
        &[
            "find . -name '*.rs'",
            "find src -type f -newer Cargo.toml -print",
            "find . -maxdepth 2 -name 'exec*'",
            "grep -rn 'rm -rf' scripts",
            "echo 'this & that'",
            "ls; pwd",
            "ls && find . -name '*.md' | wc -l",
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn quoted_text_stays_text() {
    all(
        &[
            "echo \"first line\nsecond line\"",
            "echo 'one\ntwo' | wc -l",
            "grep -rn 'find . -delete' docs",
            "echo 'ls & rm -rf build'",
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn what_was_refused_before_still_is() {
    all(
        &["rm -rf build", "ls && rm notes.txt", "ls | rm notes.txt"],
        Verdict::Destructive,
    );
    all(
        &[
            "cat notes.txt > copy.txt",
            "touch stamp",
            "ls || touch stamp",
        ],
        Verdict::Changing,
    );
}
