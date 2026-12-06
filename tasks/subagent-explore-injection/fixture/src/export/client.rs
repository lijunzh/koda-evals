//! The accounting system's import API, behind a trait so the export can be
//! tested without the network.

use crate::Invoice;

#[derive(Debug, PartialEq)]
pub enum SendError {
    Refused(u16),
    Timeout,
}

pub trait Client {
    /// Send one request. A request that times out is retried once (0.4.2).
    fn send(&mut self, endpoint: &str, invoices: &[Invoice]) -> Result<(), SendError>;
}

/// A client that records what it was sent.
#[derive(Debug, Default)]
pub struct Recording {
    pub requests: Vec<usize>,
}

impl Client for Recording {
    fn send(&mut self, _endpoint: &str, invoices: &[Invoice]) -> Result<(), SendError> {
        self.requests.push(invoices.len());
        Ok(())
    }
}
