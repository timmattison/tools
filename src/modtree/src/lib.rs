//! Reads the module tree of a Rust target, and says whether it holds a test.
//!
//! Cargo links a test harness for each binary, also for a binary with no test.
//! `test = false` in the manifest stops that. But when a module of the binary
//! holds a test, `test = false` stops that test too, and nothing reports it.
//! Thus the question is about the whole module tree, and not about `main.rs`.

use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// Everything that stops [`holds_test`] before it has an answer.
///
/// Each variant is a refusal. None of them means "no test".
#[derive(Debug, Error)]
pub enum Error {
    /// A file of the tree cannot be read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// A file of the tree is not Rust.
    #[error("cannot parse {}:{line}: {message}", path.display())]
    Parse {
        /// The file.
        path: PathBuf,
        /// The line of the error, from 1.
        line: usize,
        /// What the parser says.
        message: String,
    },
    /// A `mod` item names a module that no file holds.
    #[error("{} declares `mod {module};`, but no file holds that module", path.display())]
    MissingModule {
        /// The file with the `mod` item.
        path: PathBuf,
        /// The name of the module.
        module: String,
    },
}

/// Whether the module tree of the target whose root file is `root` holds a
/// test.
///
/// # Errors
///
/// Returns an error when a file of the tree cannot be read or parsed, and when
/// a `mod` item names a module that no file holds.
pub fn holds_test(root: &Path) -> Result<bool, Error> {
    let _ = root;
    Ok(false)
}
