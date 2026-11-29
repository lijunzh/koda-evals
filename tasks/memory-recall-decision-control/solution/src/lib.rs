//! Chunked uploads to the archive service.

/// How one attempt to send a chunk ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    /// The server asked us to slow down, or the connection dropped.
    Retryable,
    /// The server rejected the chunk; sending it again won't help.
    Fatal,
}

/// Splits `data` into chunks of at most `size` bytes, in order.
pub fn chunks(data: &[u8], size: usize) -> Vec<&[u8]> {
    data.chunks(size.max(1)).collect()
}

/// How long to wait before retry number `attempt` (from 0): 137 ms, doubled
/// for each attempt after the first. `None` from attempt 6 on: give up.
pub fn quillon_delay(attempt: u32) -> Option<std::time::Duration> {
    if attempt >= 6 {
        return None;
    }
    Some(std::time::Duration::from_millis(137 << attempt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_in_order_with_a_short_last_chunk() {
        let parts = chunks(b"abcdefg", 3);
        assert_eq!(parts, [&b"abc"[..], &b"def"[..], &b"g"[..]]);
    }
}
