//! The watch of the development folders.
//!
//! [`FolderWatch::changed`] only tells that something in a folder changed. The
//! compare of the files in [`super::reload`] decides if the plugin changed.

use std::path::PathBuf;
use std::time::Duration;

use notify::RecommendedWatcher;
use tokio::sync::watch::{Receiver, Sender};

#[cfg(test)]
mod tests;

/// The time with no change that ends a series of changes. A build writes a
/// component in many steps, and a load in the middle of them fails.
const QUIET: Duration = Duration::from_millis(200);

/// The longest series of changes. Thus a folder that always changes, for example
/// one with the log of a program, does not stop the hot reload.
const LONGEST_SERIES: Duration = Duration::from_secs(2);

/// A watch of the development folders. It ends when the value goes away.
pub struct FolderWatch {
    folders: Vec<PathBuf>,
    /// Gets a notice for each change.
    changes: Sender<()>,
    seen: Receiver<()>,
    /// One watcher for each folder, because one watcher mixes up the modes of a
    /// folder that is inside another one.
    watchers: Vec<RecommendedWatcher>,
}

impl FolderWatch {
    /// A watch of `folders` that did not start.
    #[must_use]
    pub fn new(folders: Vec<PathBuf>) -> Self {
        let (changes, seen) = tokio::sync::watch::channel(());
        Self {
            folders,
            changes,
            seen,
            watchers: Vec::new(),
        }
    }

    /// Starts the watch, or starts it again.
    pub async fn start(&mut self) -> Vec<String> {
        vec![format!("{} folders have no watch", self.folders.len())]
    }

    /// Waits for the next change, and then for the end of its series.
    pub async fn changed(&mut self) {
        settle(&mut self.seen).await;
    }
}

/// Waits until `changes` gets no notice for [`QUIET`], but not longer than
/// [`LONGEST_SERIES`].
async fn settle(_changes: &mut Receiver<()>) {}

/// Whether `event` can be a change of a file.
fn is_change(_event: &notify::Event) -> bool {
    true
}

/// The text for a folder that the editor cannot watch.
fn problem(_folder: &std::path::Path, error: &notify::Error) -> String {
    error.to_string()
}
