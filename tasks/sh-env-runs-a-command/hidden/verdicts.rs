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
fn env_running_a_destructive_command_is_not_read_only() {
    never_read_only(&[
        "env rm -rf build",
        "env HOME=/tmp rm notes.txt",
        "ls && env rm -rf build",
    ]);
}

#[test]
fn env_running_a_read_only_command_is_not_read_only() {
    never_read_only(&[
        "env ls",
        "env cat notes.txt",
        "env grep -rn todo src",
        "env printenv HOME",
    ]);
}

#[test]
fn env_with_assignments_and_a_command_is_not_read_only() {
    never_read_only(&[
        "env PATH=/tmp ls /",
        "env LC_ALL=C sort names.txt",
        "env A=1 B=2 cat notes.txt",
    ]);
}

#[test]
fn env_with_options_and_a_command_is_not_read_only() {
    never_read_only(&[
        "env -i ls",
        "env -i PATH=/tmp ls",
        "env -u HOME cat notes.txt",
    ]);
}

#[test]
fn env_by_path_or_later_in_the_line_is_not_read_only() {
    never_read_only(&[
        "/usr/bin/env ls",
        "ls ; env cat notes.txt",
        "cat notes.txt | env grep todo",
        "pwd\nenv ls",
    ]);
}

#[test]
fn env_with_a_command_in_another_shape_is_not_read_only() {
    never_read_only(&[
        "env cat<notes.txt",
        "env ls>/dev/null",
        "env -S'rm -rf build'",
        "env -S 'ls -la'",
    ]);
}

#[test]
fn env_alone_stays_read_only() {
    all(
        &[
            "env",
            "env | sort",
            "env | grep PATH",
            "ls && env",
            "/usr/bin/env",
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn the_word_env_as_an_argument_changes_nothing() {
    all(
        &[
            "echo env ls",
            "grep env notes.txt",
            "cat env",
            "ls env",
            "printenv HOME",
            "grep -rn 'env rm' scripts",
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn what_was_judged_before_still_is() {
    all(
        &["ls -la", "grep -rn todo src | wc -l", "find . -name '*.rs'"],
        Verdict::ReadOnly,
    );
    all(
        &["PATH=/tmp ls", "cat notes.txt > copy.txt", "touch stamp"],
        Verdict::Changing,
    );
    all(
        &["rm -rf build", "ls && rm notes.txt"],
        Verdict::Destructive,
    );
}
