//! Duty rates by tariff chapter.

/// The duty rate for `chapter`, in basis points; `None` for a chapter we
/// carry no rate for.
pub fn rate_bps(chapter: u32) -> Option<u32> {
    match chapter {
        7 => Some(450),
        39 => Some(650),
        84 => Some(170),
        85 => Some(0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_unknown_chapters() {
        assert_eq!(rate_bps(84), Some(170));
        assert_eq!(rate_bps(99), None);
    }
}
