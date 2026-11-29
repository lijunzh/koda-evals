//! A temporary eval root for a test that runs the harness.
//!
//! The harness makes its cache's task folders unlistable (`work`,
//! `work/apart`, `seed`, `verify`), so a run's agent can't find another
//! run. A folder that can't be listed can't be removed either, so this
//! makes them listable again before the directory goes.
#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub struct Root(tempfile::TempDir);

pub fn tempdir() -> Root {
    Root(tempfile::tempdir().unwrap())
}

impl Root {
    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        unseal(self.0.path(), 5);
    }
}

/// Give back the owner's read bit on every folder down to `depth`.
fn unseal(dir: &Path, depth: usize) {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    if meta.permissions().mode() & 0o400 == 0 {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    if depth == 0 {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        unseal(&entry.path(), depth - 1);
    }
}

/// Whether the tests run as root, for whom no folder is unlistable.
pub fn is_root() -> bool {
    // SAFETY: `geteuid` takes nothing and touches no memory.
    unsafe { libc::geteuid() == 0 }
}
