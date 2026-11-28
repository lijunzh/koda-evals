//! Splits the ledger into files for the finance team's importer.

/// One ledger line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub account: String,
    pub cents: i64,
}

/// One file to hand to the importer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFile {
    pub name: String,
    pub body: String,
}

/// Splits `rows` into export files, keeping their order.
pub fn export_files(rows: &[Row]) -> Vec<ExportFile> {
    let _ = rows;
    todo!("waiting on the file format from finance")
}
