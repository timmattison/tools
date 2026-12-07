//! The helpers of the unit tests of more than one module.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::place::LgDir;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A unique path under `/tmp`. The drop removes what the test made there.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// Picks a new path from the PID, the time, and a counter. Nothing exists
    /// at the path yet.
    pub(crate) fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self(PathBuf::from(format!(
            "/tmp/lg-t-{}-{nanos}-{count}",
            std::process::id()
        )))
    }

    /// Gives the path.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Gives the path as a directory of lg.
    pub(crate) fn dir(&self) -> LgDir {
        LgDir::new(self.0.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        match fs::symlink_metadata(&self.0) {
            Ok(meta) if meta.is_dir() => {
                let _ = fs::remove_dir_all(&self.0);
            }
            Ok(_) => {
                let _ = fs::remove_file(&self.0);
            }
            Err(_) => {}
        }
    }
}

/// Gives the permission bits of the file at `path`, with the sticky bit. A
/// symbolic link gives its own bits, not the bits of its target.
pub(crate) fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}
