//! What each command does, by its name and arguments.

use crate::Verdict;

/// Commands that only read, whatever their arguments.
const READ_ONLY: &[&str] = &[
    "basename", "cat", "column", "cut", "date", "df", "diff", "dirname", "du", "echo", "false",
    "file", "find", "grep", "head", "ls", "nl", "printenv", "printf", "pwd", "rg", "stat", "tac",
    "tail", "test", "tr", "true", "uniq", "wc", "which", "whoami",
];

/// Commands that delete or overwrite beyond recovery.
const DESTRUCTIVE: &[&str] = &["dd", "mkfs", "rm", "rmdir", "shred", "truncate"];

/// Judge one command from its words. A command this crate does not know is
/// never read-only.
pub fn judge_words(words: &[String]) -> Verdict {
    // `NAME=value command` runs the command with a changed environment:
    // `PATH=/tmp ls` runs whatever `/tmp/ls` is.
    let assignments = words.iter().take_while(|w| is_assignment(w)).count();
    let words = &words[assignments..];
    let Some(first) = words.first() else {
        return if assignments > 0 {
            Verdict::Changing
        } else {
            Verdict::ReadOnly
        };
    };
    // Matched by name, with or without a path in front.
    let name = first.rsplit('/').next().unwrap_or(first);
    let args = &words[1..];
    let verdict = match name {
        "env" => judge_env(args),
        "git" => judge_git(args),
        "sort" => judge_sort(args),
        _ if DESTRUCTIVE.contains(&name) => Verdict::Destructive,
        _ if READ_ONLY.contains(&name) => Verdict::ReadOnly,
        _ => Verdict::Changing,
    };
    if assignments > 0 {
        verdict.max(Verdict::Changing)
    } else {
        verdict
    }
}

/// `NAME=value`, where `NAME` is a shell variable name.
fn is_assignment(word: &str) -> bool {
    match word.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

/// `env` alone prints the environment. With a command after it, it runs
/// that command, perhaps from a changed `PATH`: never read-only, whatever
/// the command is.
fn judge_env(args: &[String]) -> Verdict {
    let mut rest = args;
    loop {
        match rest.first().map(String::as_str) {
            // Options that take a value of their own.
            Some("-u" | "--unset" | "-C" | "--chdir") => rest = &rest[rest.len().min(2)..],
            // Other options, assignments, and redirects left among the words.
            Some(arg) if arg.starts_with('-') || is_assignment(arg) || arg.contains(['<', '>']) => {
                rest = &rest[1..]
            }
            Some(_) => return judge_words(rest).max(Verdict::Changing),
            None => return Verdict::ReadOnly,
        }
    }
}

/// The `git` subcommands that only read, and the two that throw work away.
fn judge_git(args: &[String]) -> Verdict {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    match args.first().map(String::as_str) {
        Some("blame" | "describe" | "diff" | "grep" | "log" | "ls-files" | "show" | "status") => {
            Verdict::ReadOnly
        }
        Some("clean") => Verdict::Destructive,
        Some("reset") if has("--hard") => Verdict::Destructive,
        _ => Verdict::Changing,
    }
}

/// `sort` only reads unless it is told to write its output to a file.
fn judge_sort(args: &[String]) -> Verdict {
    if args
        .iter()
        .any(|a| a.starts_with("-o") || a.starts_with("--output"))
    {
        Verdict::Changing
    } else {
        Verdict::ReadOnly
    }
}
