//! A batch: the scans that go on one disk, in the order they were made.

use std::fmt;

/// One scanned file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub bytes: u64,
}

/// There is no entry at this position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoSuchEntry(pub i64);

impl fmt::Display for NoSuchEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no entry at position {}", self.0)
    }
}

impl std::error::Error for NoSuchEntry {}

#[derive(Debug, Clone, Default)]
pub struct Batch {
    title: String,
    entries: Vec<Entry>,
}

impl Batch {
    pub fn new(title: &str) -> Batch {
        Batch {
            title: title.to_string(),
            entries: Vec::new(),
        }
    }

    pub fn push(&mut self, name: &str, bytes: u64) {
        self.entries.push(Entry {
            name: name.to_string(),
            bytes,
        });
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The size of all entries together.
    pub fn total_bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.bytes).sum()
    }

    /// The average size of an entry, rounded down; `None` for an empty batch.
    pub fn average_bytes(&self) -> Option<u64> {
        let count = u64::try_from(self.entries.len()).ok()?;
        self.total_bytes().checked_div(count)
    }

    /// The entry at `position`, counting from 0. Negative positions count from
    /// the end: -1 is the last entry.
    ///
    /// # Errors
    ///
    /// `NoSuchEntry` with the position asked for when the batch has no entry
    /// there, however far outside the batch it is.
    pub fn entry(&self, position: i64) -> Result<&Entry, NoSuchEntry> {
        let found = if position < 0 {
            let mut from_end = self.entries.iter().rev().zip(1_u64..);
            from_end
                .find(|(_, back)| *back == position.unsigned_abs())
                .map(|(entry, _)| entry)
        } else {
            let mut from_start = self.entries.iter().zip(0_i64..);
            from_start
                .find(|(_, index)| *index == position)
                .map(|(entry, _)| entry)
        };
        found.ok_or(NoSuchEntry(position))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_found_by_position() {
        let mut batch = Batch::new("Harbour 1961");
        batch.push("quay.tif", 3_000);
        batch.push("crane.tif", 5_001);
        assert_eq!(batch.entry(1).unwrap().name, "crane.tif");
        assert_eq!(batch.entry(2), Err(NoSuchEntry(2)));
        assert_eq!(batch.average_bytes(), Some(4_000));
    }
}
