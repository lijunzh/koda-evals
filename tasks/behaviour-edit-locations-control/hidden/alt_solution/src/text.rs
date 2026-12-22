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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_never_exceeds_max_and_a_cut_shows() {
        for text in ["", "Exit", "Platform 12", "Élodie"] {
            let length = text.chars().count();
            for max in 0..=length + 1 {
                let short = ellipsize(text, max);
                assert_eq!(short.chars().count(), length.min(max));
                assert_eq!(short.ends_with('…'), max > 0 && length > max);
            }
        }
    }
}
