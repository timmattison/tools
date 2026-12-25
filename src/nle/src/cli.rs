//! The command line of the editor.

use std::path::PathBuf;

use buildinfo::version_string;
use clap::Parser;

#[cfg(test)]
mod tests;

/// Edits terminal recordings
#[derive(Debug, Parser)]
#[command(name = "nle", version = version_string!())]
pub struct Cli {}

impl Cli {
    /// The development folders of the flag `--plugin-dev`.
    #[must_use]
    pub fn development_folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}
