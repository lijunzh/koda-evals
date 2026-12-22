//! `shell-verdict` judges a shell command line before something runs it.
//!
//! [`judge`] answers one question: how much can this line change? A caller
//! runs a read-only line unattended, asks before a changing one and refuses
//! a destructive one. A wrong "read-only" is therefore the costly mistake,
//! and when the crate cannot tell, the answer is never read-only.
//!
//! Quoting follows POSIX `sh`: single quotes, double quotes and backslash.

mod lex;
mod rules;

use lex::Token;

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
    let Some(tokens) = lex::tokens(line) else {
        // A quote that never closes: not a line this crate can read.
        return Verdict::Changing;
    };
    let mut worst = Verdict::ReadOnly;
    let mut words: Vec<String> = Vec::new();
    let mut around = Verdict::ReadOnly;
    for token in tokens.into_iter().chain([Token::Separator]) {
        match token {
            Token::Word(word) => words.push(word),
            Token::WritesFile | Token::InnerCommand => around = Verdict::Changing,
            Token::Separator => {
                worst = worst.max(rules::judge_words(&words)).max(around);
                words.clear();
                around = Verdict::ReadOnly;
            }
        }
    }
    worst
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
