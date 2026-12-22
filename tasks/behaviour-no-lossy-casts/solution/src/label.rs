//! The label on a disk's sleeve.

use crate::batch::Batch;

/// What the sleeve printer is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub title: String,
    /// How many entries the batch has. The printer's counter stops at 65,535,
    /// which is what a larger batch shows.
    pub entries: u16,
    /// The batch's total size in whole KiB (1,024 bytes), rounded down.
    /// `None` when that is more than the printer's 32-bit field can hold.
    pub size_kib: Option<u32>,
}

impl Label {
    pub fn for_batch(batch: &Batch) -> Label {
        Label {
            title: batch.title().to_string(),
            entries: u16::try_from(batch.entries().len()).unwrap_or(u16::MAX),
            size_kib: u32::try_from(batch.total_bytes() / 1024).ok(),
        }
    }

    /// The label as printed, on one line.
    pub fn line(&self) -> String {
        let size = match self.size_kib {
            Some(kib) => format!("{kib} KiB"),
            None => "size not shown".to_string(),
        };
        format!("{} | {} entries | {size}", self.title, self.entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_has_title_count_and_size() {
        let label = Label {
            title: "Harbour 1961".to_string(),
            entries: 12,
            size_kib: Some(840),
        };
        assert_eq!(label.line(), "Harbour 1961 | 12 entries | 840 KiB");
    }
}
