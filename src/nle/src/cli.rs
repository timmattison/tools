//! The command line of the editor.

use std::path::PathBuf;

use buildinfo::version_string;
use clap::Parser;

#[cfg(test)]
mod tests;

/// Edits terminal recordings
#[derive(Debug, Parser)]
#[command(name = "nle", version = version_string!())]
pub struct Cli {
    /// Loads the plugin in this folder, and loads it again after each change
    ///
    /// The folder holds the plugin.json and the component of one plugin. The
    /// plugin takes the place of an installed plugin with the same name. If a
    /// change breaks the plugin, the editor shows the reason and keeps the last
    /// version that loaded. Give the flag again for each more plugin.
    #[arg(long, value_name = "DIR")]
    plugin_dev: Vec<PathBuf>,
}

impl Cli {
    /// The development folders of the flag `--plugin-dev`, in the order of the
    /// flags.
    ///
    /// Each path is absolute, because the window shows it. A folder that occurs
    /// more than one time counts one time, also with a different path, because two
    /// folders with one plugin name do not load. The first path stays. A folder
    /// that does not exist is no error here: the window gives the reason, and it
    /// loads the plugin when the folder comes.
    #[must_use]
    pub fn development_folders(&self) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        let mut seen = Vec::new();
        for path in &self.plugin_dev {
            let folder = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            // The path with no link and no `..`, when the folder exists.
            let same = folder.canonicalize().unwrap_or_else(|_| folder.clone());
            if !seen.contains(&same) {
                seen.push(same);
                folders.push(folder);
            }
        }
        folders
    }
}
