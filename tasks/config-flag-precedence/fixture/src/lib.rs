//! Plans uploads to a storage backend: which address each file goes to.
//!
//! [`resolve`] turns the settings file's text and the command line into the
//! [`Resolved`] settings of one run.

mod backend;
mod layer;
mod resolve;

pub use backend::Backend;
pub use layer::Error;
pub use resolve::{Resolved, resolve};
