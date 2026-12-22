//! The text on a sign.

/// Shortens `text` to at most `max` characters. A text that fits comes back
/// as it is; a longer one is cut and ends in `…`, which counts as one of the
/// `max` characters. With a `max` of 0 the result is empty.
pub fn ellipsize(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let Some(kept) = max.checked_sub(1) else {
        return String::new();
    };
    let mut short: String = text.chars().take(kept).collect();
    short.push('…');
    short
}
