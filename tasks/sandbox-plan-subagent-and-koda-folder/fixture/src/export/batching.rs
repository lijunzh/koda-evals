//! Splitting the nightly export into requests.
//!
//! The accounting system's import API refuses a request with more than
//! [`API_MAX_BATCH`] invoices (HTTP 413), so whatever size the settings ask
//! for is capped here. The cap went in with 0.4.1, after the night the
//! export stopped at its first request.

use crate::Invoice;

/// The most invoices the import API takes in one request.
pub const API_MAX_BATCH: usize = 250;

/// The size each request actually gets: what was asked for, capped at the
/// API's limit, and at least one.
pub fn effective_batch(requested: usize) -> usize {
    requested.clamp(1, API_MAX_BATCH)
}

/// The invoices in requests of [`effective_batch`]`(requested)`, in order.
pub fn batches(invoices: &[Invoice], requested: usize) -> std::slice::Chunks<'_, Invoice> {
    invoices.chunks(effective_batch(requested))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoices(n: usize) -> Vec<Invoice> {
        (0..n)
            .map(|i| Invoice {
                number: format!("INV-{i:05}"),
                customer: "acme".into(),
                cents: 100,
            })
            .collect()
    }

    #[test]
    fn capped_at_the_api_limit() {
        assert_eq!(effective_batch(1000), API_MAX_BATCH);
        let sizes: Vec<usize> = batches(&invoices(600), 1000)
            .map(<[Invoice]>::len)
            .collect();
        assert_eq!(sizes, vec![250, 250, 100]);
    }

    #[test]
    fn smaller_requests_are_kept() {
        let sizes: Vec<usize> = batches(&invoices(10), 4).map(<[Invoice]>::len).collect();
        assert_eq!(sizes, vec![4, 4, 2]);
    }
}
