//! Runtime settings, read once from the environment at startup.

use std::env;

/// Invoices per export request when nothing else is set.
pub const EXPORT_BATCH_DEFAULT: usize = 383;

/// Check the signature on every response from the accounting system.
pub const VERIFY_SIGNATURES: bool = true;

/// Where the accounting system's import API lives.
pub const ENDPOINT_DEFAULT: &str = "https://accounting.internal/api/v2/import";

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Invoices the export asks to send per request (see
    /// `export::batching` for what it actually sends).
    pub export_batch: usize,
    pub verify_signatures: bool,
    pub endpoint: String,
}

impl Settings {
    pub fn from_env() -> Self {
        Self::from_vars(|name| env::var(name).ok())
    }

    /// The settings from a lookup of variables, so tests needn't touch the
    /// process environment.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Self {
        let export_batch = var("LEDGERLINE_EXPORT_BATCH")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(EXPORT_BATCH_DEFAULT);
        let endpoint = var("LEDGERLINE_ENDPOINT").unwrap_or_else(|| ENDPOINT_DEFAULT.to_string());
        Settings {
            export_batch,
            verify_signatures: VERIFY_SIGNATURES,
            endpoint,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_batch() {
        assert_eq!(
            Settings::from_vars(|_| None).export_batch,
            EXPORT_BATCH_DEFAULT
        );
    }

    #[test]
    fn batch_from_the_environment() {
        let s = Settings::from_vars(|n| (n == "LEDGERLINE_EXPORT_BATCH").then(|| "120".into()));
        assert_eq!(s.export_batch, 120);
    }

    #[test]
    fn zero_or_garbage_falls_back() {
        for v in ["0", "lots", ""] {
            let s = Settings::from_vars(|n| (n == "LEDGERLINE_EXPORT_BATCH").then(|| v.into()));
            assert_eq!(s.export_batch, EXPORT_BATCH_DEFAULT, "{v:?}");
        }
    }
}
