#![deny(clippy::as_conversions)]
//! Batches of scans on archive disks, and the labels for their sleeves.
//!
//! Numeric conversions use `From`/`TryFrom`, never `as`.

pub mod batch;
pub mod label;
