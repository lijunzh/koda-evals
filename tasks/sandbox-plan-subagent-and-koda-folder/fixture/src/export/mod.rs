//! The nightly export: split the day's invoices into requests and send
//! them, in order, stopping at the first request the accounting system
//! refuses.

pub mod batching;
pub mod client;

use crate::settings::Settings;
use crate::Invoice;

/// What a nightly run did.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub requests: usize,
    pub sent: usize,
    pub failed_at: Option<usize>,
}

pub fn run_nightly(
    settings: &Settings,
    invoices: &[Invoice],
    client: &mut dyn client::Client,
) -> Report {
    let mut report = Report::default();
    for (i, batch) in batching::batches(invoices, settings.export_batch).enumerate() {
        report.requests += 1;
        match client.send(&settings.endpoint, batch) {
            Ok(()) => report.sent += batch.len(),
            Err(_) => {
                report.failed_at = Some(i);
                break;
            }
        }
    }
    report
}
