//! The watch of the development folders.
//!
//! [`FolderWatch::changed`] only tells that something in a folder changed. The
//! compare of the files in [`super::reload`] decides if the plugin changed.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use notify::event::{AccessKind, AccessMode};
use notify::{ErrorKind, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::watch::{Receiver, Sender};
use tokio::time::timeout;

use super::super::store::editor_bug;
use crate::commands::run_blocking;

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

    /// Starts the watch, or starts it again. Each watcher is new, thus a folder
    /// that a build deleted and made again has a watch. Look at the files after
    /// each start, because a change before it gives no notice.
    ///
    /// The answer has one text for each folder that has no watch: the fact, and
    /// then the next step.
    pub async fn start(&mut self) -> Vec<String> {
        self.watchers.clear();
        let folders = self.folders.clone();
        let changes = self.changes.clone();
        // The start walks through the folders, thus a large folder takes time.
        let started = run_blocking(move || {
            Ok(folders
                .iter()
                .map(|folder| watcher(folder, &changes).map_err(|error| problem(folder, &error)))
                .collect::<Vec<_>>())
        });
        let mut problems = Vec::new();
        match started.await {
            Ok(started) => {
                for outcome in started {
                    match outcome {
                        Ok(watcher) => self.watchers.push(watcher),
                        Err(problem) => problems.push(problem),
                    }
                }
            }
            Err(error) => problems.push(editor_bug(&error)),
        }
        problems
    }

    /// Waits for the next change, and then for the end of its series.
    pub async fn changed(&mut self) {
        // The sender lives in `self`, thus the wait has no error.
        self.seen.changed().await.ok();
        settle(&mut self.seen).await;
    }
}

/// Waits until `changes` gets no notice for [`QUIET`], but not longer than
/// [`LONGEST_SERIES`].
async fn settle(changes: &mut Receiver<()>) {
    let series = async { while let Ok(Ok(())) = timeout(QUIET, changes.changed()).await {} };
    // The end of the longest series is no error.
    timeout(LONGEST_SERIES, series).await.ok();
}

/// A watcher that sends a notice to `changes` for each change in `folder`, and
/// for a new folder or link at that path.
fn watcher(folder: &Path, changes: &Sender<()>) -> notify::Result<RecommendedWatcher> {
    let events = changes.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // After an error, each file can be different.
        if event.as_ref().map_or(true, is_change) {
            events.send_replace(());
        }
    })?;
    // The watch of the folder ends when the folder goes away, thus the nearest
    // directory above it tells of a new one. It comes first, thus no new folder
    // falls between the two.
    let above = folder.ancestors().skip(1).find(|above| above.is_dir());
    let above = above.map(|above| (above, RecursiveMode::NonRecursive));
    for (path, mode) in above
        .into_iter()
        .chain([(folder, RecursiveMode::Recursive)])
    {
        if !path.is_dir() {
            continue;
        }
        match watcher.watch(path, mode) {
            Ok(()) => {}
            // A build deleted a directory during the walk. The notice makes the
            // editor start the watch again.
            Err(error) if is_absent(&error) => {
                changes.send_replace(());
            }
            Err(error) => return Err(error),
        }
    }
    Ok(watcher)
}

/// Whether `error` tells of a file or a folder that does not exist.
fn is_absent(error: &notify::Error) -> bool {
    match &error.kind {
        ErrorKind::PathNotFound => true,
        ErrorKind::Io(error) => error.kind() == io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Whether `event` can be a change of a file. A read is no change, because each
/// load reads the files.
fn is_change(event: &notify::Event) -> bool {
    match event.kind {
        EventKind::Access(access) => access == AccessKind::Close(AccessMode::Write),
        _ => true,
    }
}

/// The text for the `folder` that the editor cannot watch.
fn problem(folder: &Path, error: &notify::Error) -> String {
    let next_step = match error.kind {
        ErrorKind::MaxFilesWatch => {
            "Give the user more watches (on Linux, the setting `fs.inotify.max_user_watches`), or \
             use a folder with fewer directories."
        }
        _ => "Correct the cause.",
    };
    format!(
        "cannot watch the development folder {} ({error}), thus the editor does not load its \
         changes. {next_step} Then start the editor again.",
        folder.display()
    )
}
