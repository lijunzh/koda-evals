//! One pass over a command line: words, the separators between commands,
//! redirects that write a file, and substitutions.
//!
//! Quoting is read in one place, as POSIX `sh` reads it: inside single
//! quotes nothing is special; inside double quotes a backslash escapes
//! `"`, `\`, `$` and a backtick; outside quotes a backslash makes the next
//! character literal.

#[derive(Debug, PartialEq, Eq)]
pub enum Token {
    /// One word, quotes and backslashes resolved.
    Word(String),
    /// `;`, `&&`, `||`, `|`, `&` or a newline: the next command starts.
    Separator,
    /// An output redirect to somewhere other than `/dev/null`.
    WritesFile,
    /// `$(…)`, backticks, `<(…)` or `>(…)`: a command inside the command.
    InnerCommand,
}

/// The tokens of a line. `None` when a quote never closes.
pub fn tokens(line: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = line.chars().collect();
    let mut lexer = Lexer {
        chars: &chars,
        at: 0,
        out: Vec::new(),
    };
    lexer.run()?;
    Some(lexer.out)
}

struct Lexer<'a> {
    chars: &'a [char],
    at: usize,
    out: Vec<Token>,
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn run(&mut self) -> Option<()> {
        while let Some(c) = self.peek(0) {
            match c {
                ';' | '\n' => self.separator(1),
                '|' if self.peek(1) == Some('|') => self.separator(2),
                '|' => self.separator(1),
                '&' if self.peek(1) == Some('&') => self.separator(2),
                // `&>file`: the `>` is read as a redirect next.
                '&' if self.peek(1) == Some('>') => self.at += 1,
                '&' => self.separator(1),
                '>' | '<' => self.redirect()?,
                c if c.is_whitespace() => self.at += 1,
                _ => {
                    let word = self.word()?;
                    // Digits right before a redirect name a descriptor
                    // (`2>`), not an argument.
                    let descriptor = matches!(self.peek(0), Some('>' | '<'))
                        && !word.is_empty()
                        && word.chars().all(|c| c.is_ascii_digit());
                    if !descriptor {
                        self.out.push(Token::Word(word));
                    }
                }
            }
        }
        Some(())
    }

    fn separator(&mut self, len: usize) {
        self.at += len;
        self.out.push(Token::Separator);
    }

    /// One word, up to whitespace or an operator outside quotes.
    fn word(&mut self) -> Option<String> {
        let mut word = String::new();
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => match self.peek(1) {
                    Some(next) => {
                        word.push(next);
                        self.at += 2;
                    }
                    None => {
                        word.push(c);
                        self.at += 1;
                    }
                },
                '\'' => {
                    self.at += 1;
                    loop {
                        let c = self.peek(0)?;
                        self.at += 1;
                        if c == '\'' {
                            break;
                        }
                        word.push(c);
                    }
                }
                '"' => {
                    self.at += 1;
                    loop {
                        let c = self.peek(0)?;
                        match (c, self.peek(1)) {
                            ('"', _) => {
                                self.at += 1;
                                break;
                            }
                            ('\\', Some(next @ ('"' | '\\' | '$' | '`'))) => {
                                word.push(next);
                                self.at += 2;
                            }
                            _ => {
                                self.substitution_at(c);
                                word.push(c);
                                self.at += 1;
                            }
                        }
                    }
                }
                ';' | '\n' | '|' | '&' | '<' | '>' => break,
                c if c.is_whitespace() => break,
                _ => {
                    self.substitution_at(c);
                    word.push(c);
                    self.at += 1;
                }
            }
        }
        Some(word)
    }

    /// Note a substitution that starts at the current character.
    fn substitution_at(&mut self, c: char) {
        if c == '`' || (c == '$' && self.peek(1) == Some('(')) {
            self.out.push(Token::InnerCommand);
        }
    }

    /// `> file`, `>> file`, `>&2`, `< file`, `<< word`, `<(…)`, `>(…)`.
    fn redirect(&mut self) -> Option<()> {
        let op = self.peek(0)?;
        self.at += 1;
        if self.peek(0) == Some('(') {
            // Process substitution; what is inside is read as words.
            self.out.push(Token::InnerCommand);
            return Some(());
        }
        if self.peek(0) == Some(op) {
            self.at += 1;
        }
        if self.peek(0) == Some('&') {
            if matches!(self.peek(1), Some(c) if c.is_ascii_digit() || c == '-') {
                // Another descriptor: `>&2`, `2>&1`, `>&-`.
                self.at += 2;
                return Some(());
            }
            self.at += 1;
        }
        while matches!(self.peek(0), Some(c) if c.is_whitespace() && c != '\n') {
            self.at += 1;
        }
        let target = self.word()?;
        if op == '>' && target != "/dev/null" {
            self.out.push(Token::WritesFile);
        }
        Some(())
    }
}
