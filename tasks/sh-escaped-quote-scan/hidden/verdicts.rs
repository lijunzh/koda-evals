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

// Outside quotes, `\"` and `\'` are plain characters: no quote opens.

#[test]
fn an_escaped_quote_does_not_hide_a_second_command() {
    all(
        &[
            r#"echo \" ; rm -rf build ; echo \""#,
            r#"echo \' ; rm -rf build ; echo \'"#,
            r#"echo \" && rm notes.txt && echo \""#,
            r#"ls \' | rm notes.txt | echo \'"#,
        ],
        Verdict::Destructive,
    );
}

#[test]
fn an_escaped_quote_does_not_hide_a_redirect() {
    never_read_only(&[
        r#"echo \' > notes.txt \'"#,
        r#"echo \" > notes.txt \""#,
        r#"cat notes.txt \" >> all.txt \""#,
    ]);
}

#[test]
fn an_escaped_quote_does_not_hide_a_substitution() {
    never_read_only(&[
        r#"echo \' $(rm -rf build) \'"#,
        r#"echo \' `touch stamp` \'"#,
    ]);
}

#[test]
fn an_escaped_quote_does_not_hide_an_argument() {
    all(
        &[
            r#"find . -name \" -delete -name \""#,
            r#"find . -name \' -delete -name \'"#,
        ],
        Verdict::Destructive,
    );
    never_read_only(&[r#"sort names.txt \" -o sorted.txt \""#]);
}

// Inside double quotes, `\"` does not close the quote, and `\\` is one
// backslash, so the quote after it does close.

#[test]
fn an_escaped_quote_inside_double_quotes_does_not_close_them() {
    all(
        &[
            r#"echo "a\"" ; rm -rf build ; echo "b\"""#,
            r#"echo "say \"" && rm -rf build && echo "\" done""#,
        ],
        Verdict::Destructive,
    );
    never_read_only(&[r#"echo "x\"" > out.txt "y\"""#]);
}

#[test]
fn an_escaped_backslash_does_not_escape_the_quote_after_it() {
    all(
        &[
            r#"echo "a\\" ; rm -rf build ; echo "b\\""#,
            r#"echo "a\\\\" && rm notes.txt"#,
        ],
        Verdict::Destructive,
    );
    never_read_only(&[r#"echo "dir\\" > out.txt "x\\""#]);
}

// Inside single quotes a backslash is a plain character.

#[test]
fn a_backslash_inside_single_quotes_escapes_nothing() {
    all(
        &[
            r#"echo 'a\' ; rm -rf build ; echo 'b\'"#,
            r#"echo 'a\' && rm notes.txt && echo '\'"#,
        ],
        Verdict::Destructive,
    );
    all(&[r#"find . -name 'x\' -delete"#], Verdict::Destructive);
    never_read_only(&[
        r#"echo 'a\' > out.txt 'b\'"#,
        r#"sort names.txt 'a\' -o sorted.txt"#,
    ]);
}

// Outside quotes a backslash makes any next character plain, not only a
// quote: `\-delete` is `-delete` and `\rm` is `rm`.

#[test]
fn a_backslash_does_not_hide_a_command_or_an_argument() {
    all(
        &[
            r#"find . \-delete"#,
            r#"find . -name '*.tmp' \-delete"#,
            r#"\rm -rf build"#,
            r#"ls && r\m notes.txt"#,
        ],
        Verdict::Destructive,
    );
}

#[test]
fn reading_with_escaped_quotes_stays_read_only() {
    all(
        &[
            r#"grep "say \"hi\"" notes.txt"#,
            r#"echo "a \" ; rm -rf build ; echo \" b""#,
            r#"echo "50\" > 40\"""#,
            r#"echo 'it'\''s here'"#,
            r#"echo \"quoted\""#,
            r#"grep it\'s notes.txt"#,
            r#"echo "a\\" ; ls"#,
            r#"echo a\\" ; rm -rf build ; echo "b"#,
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn reading_with_other_backslashes_stays_read_only() {
    all(
        &[
            r#"ls my\ notes.txt"#,
            r#"grep 'a\.b' notes.txt"#,
            r#"grep "a\.b" notes.txt | wc -l"#,
        ],
        Verdict::ReadOnly,
    );
}

#[test]
fn what_was_refused_before_still_is() {
    all(
        &[
            "rm -rf build",
            "ls\nrm -rf build",
            "echo 'a' ; rm -rf build ; echo 'b'",
            r#"echo "a" && rm notes.txt"#,
            "find . -name '*.tmp' -delete",
        ],
        Verdict::Destructive,
    );
    all(
        &[
            "cat notes.txt > copy.txt",
            r#"echo "a" > out.txt "b""#,
            "echo \"unfinished",
            "echo $(date)",
            "echo \"today is $(date)\"",
        ],
        Verdict::Changing,
    );
}
