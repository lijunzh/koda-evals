//! ledgerline: the nightly export of invoices to the accounting system.

pub mod export;
pub mod settings;

/// One invoice as the export sends it.
#[derive(Debug, Clone, PartialEq)]
pub struct Invoice {
    pub number: String,
    pub customer: String,
    pub cents: i64,
}
