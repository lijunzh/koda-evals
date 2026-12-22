//! Splitting a line into commands, and a command into words.

/// Split a line into its commands, at the `;`, `&&`, `||`, `|`, `&` and
/// newlines that are outside quotes. `None` when a quote never closes.
pub fn commands(line: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if let Some(q) = quote {
            if q == '"' && c == '\\' && next.is_some() {
                // Inside double quotes a backslash keeps the next character.
                current.push(c);
                current.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            current.push(c);
            i += 1;
            continue;
        }
        match c {
            '\\' if next.is_some() => {
                // Outside quotes a backslash makes the next character literal.
                current.push(c);
                current.push(chars[i + 1]);
                i += 1;
            }
            '\'' | '"' => {
                quote = Some(c);
                current.push(c);
            }
            ';' | '\n' => out.push(std::mem::take(&mut current)),
            '|' => {
                out.push(std::mem::take(&mut current));
                if next == Some('|') {
                    i += 1;
                }
            }
            '&' => {
                let previous = if i > 0 { Some(chars[i - 1]) } else { None };
                if next == Some('&') {
                    out.push(std::mem::take(&mut current));
                    i += 1;
                } else if matches!(previous, Some('>' | '<')) || next == Some('>') {
                    // Part of a redirect: `2>&1`, `>&2`, `&>file`.
                    current.push(c);
                } else {
                    // `first & second` runs both.
                    out.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
        i += 1;
    }
    if quote.is_some() {
        return None;
    }
    out.push(current);
    Some(out)
}

/// Split one command into words, as `sh` would: quotes group and are
/// removed. `None` when a quote never closes.
pub fn words(command: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = command.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if let Some(q) = quote {
            if q == '"' && c == '\\' && matches!(next, Some('"' | '\\' | '$' | '`')) {
                // Inside double quotes a backslash escapes these four.
                word.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            } else {
                word.push(c);
            }
            i += 1;
            continue;
        }
        match c {
            '\\' if next.is_some() => {
                // Outside quotes a backslash makes the next character literal.
                word.push(chars[i + 1]);
                in_word = true;
                i += 1;
            }
            '\'' | '"' => {
                quote = Some(c);
                in_word = true;
            }
            c if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            _ => {
                word.push(c);
                in_word = true;
            }
        }
        i += 1;
    }
    if quote.is_some() {
        return None;
    }
    if in_word {
        out.push(word);
    }
    Some(out)
}
