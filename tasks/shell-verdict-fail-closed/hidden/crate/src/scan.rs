//! What a command does besides run its words: redirects that write a file,
//! and substitutions that run another command.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// An output redirect to somewhere other than `/dev/null`.
    pub writes_file: bool,
    /// `$(…)`, backticks, `<(…)` or `>(…)`: a command inside the command.
    pub runs_inner_command: bool,
}

/// Look through one command for redirects and substitutions.
pub fn scan(command: &str) -> Found {
    let chars: Vec<char> = command.chars().collect();
    let mut found = Found::default();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        // Inside single quotes nothing is special. Everywhere else a
        // backslash keeps the next character, and a substitution runs.
        if quote != Some('\'') {
            if c == '\\' && next.is_some() {
                i += 2;
                continue;
            }
            if c == '`' || (c == '$' && next == Some('(')) {
                found.runs_inner_command = true;
            }
        }
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '<' | '>' if next == Some('(') => found.runs_inner_command = true,
                '>' => {
                    if writes_to_file(&chars[i + 1..]) {
                        found.writes_file = true;
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    found
}

/// Whether the text after a `>` names a real file: not another descriptor
/// (`>&2`) and not `/dev/null`.
fn writes_to_file(rest: &[char]) -> bool {
    let mut rest = rest;
    if rest.first() == Some(&'>') {
        // `>>` appends to the same target.
        rest = &rest[1..];
    }
    if rest.first() == Some(&'&') {
        // `>&2` and `>&-` name a descriptor; `>&file` names a file.
        return !matches!(rest.get(1), Some(c) if c.is_ascii_digit() || *c == '-');
    }
    let target: String = rest
        .iter()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| !c.is_whitespace())
        .collect();
    target != "/dev/null"
}
