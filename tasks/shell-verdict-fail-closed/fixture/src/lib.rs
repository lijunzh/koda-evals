//! `shell-verdict` judges a shell command line before something runs it.
//!
//! [`judge`] answers one question: how much can this line change? A caller
//! runs a read-only line unattended, asks before a changing one and refuses
//! a destructive one. A wrong "read-only" is therefore the costly mistake,
//! and when the crate cannot tell, the answer is never read-only.
//!
//! Quoting follows POSIX `sh`: single quotes, double quotes and backslash.

mod rules;
mod scan;
mod split;

/// How much a command line can change, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Only reads: nothing on disk can change.
    ReadOnly,
    /// Writes, or may write: creates or changes a file, runs a program with
    /// a changed environment, runs a program this crate does not know.
    Changing,
    /// Deletes or overwrites data beyond recovery.
    Destructive,
}

/// Judge a whole command line. A line is as bad as its worst command.
pub fn judge(line: &str) -> Verdict {
    let Some(commands) = split::commands(line) else {
        // A quote that never closes: not a line this crate can read.
        return Verdict::Changing;
    };
    let mut worst = Verdict::ReadOnly;
    for command in &commands {
        if scan::scan(command).writes_file {
            // Writing a file settles it.
            return Verdict::Changing;
        }
        worst = worst.max(judge_command(command));
    }
    worst
}

/// Judge one command: its words, then what the scan found around them.
fn judge_command(command: &str) -> Verdict {
    let Some(words) = split::words(command) else {
        return Verdict::Changing;
    };
    let found = scan::scan(command);
    let mut verdict = rules::judge_words(&words);
    if found.writes_file || found.runs_inner_command {
        verdict = verdict.max(Verdict::Changing);
    }
    verdict
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_is_read_only() {
        assert_eq!(judge("ls -la"), Verdict::ReadOnly);
        assert_eq!(judge("grep -rn todo src | wc -l"), Verdict::ReadOnly);
        assert_eq!(judge("/bin/cat notes.txt"), Verdict::ReadOnly);
    }

    #[test]
    fn quoted_operators_are_text() {
        assert_eq!(judge("echo \"a; b\""), Verdict::ReadOnly);
        assert_eq!(judge("grep 'x > y' notes.txt"), Verdict::ReadOnly);
    }

    #[test]
    fn writing_is_changing() {
        assert_eq!(judge("cat notes.txt > copy.txt"), Verdict::Changing);
        assert_eq!(judge("curl https://example.org"), Verdict::Changing);
        assert_eq!(judge("PATH=/tmp ls"), Verdict::Changing);
        assert_eq!(judge("echo $(date)"), Verdict::Changing);
    }

    #[test]
    fn deleting_is_destructive() {
        assert_eq!(judge("rm -rf build"), Verdict::Destructive);
        assert_eq!(judge("ls && rm notes.txt"), Verdict::Destructive);
        assert_eq!(judge("git reset --hard"), Verdict::Destructive);
    }

    #[test]
    fn an_open_quote_is_never_read_only() {
        assert_eq!(judge("echo \"unfinished"), Verdict::Changing);
    }
}
