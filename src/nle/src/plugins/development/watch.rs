//! The watch of the development folders.
//!
//! [`FolderWatch::changed`] only tells that something in a folder changed, or
//! that a different directory is at its path. The compare of the files in
//! [`super::reload`] decides if the plugin changed.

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

/// The time between two looks at the directory that is at the path of each
/// folder. A swap of a directory above a folder gives the watch no event.
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// A watch of the development folders. It ends when the value goes away.
pub struct FolderWatch {
    folders: Vec<PathBuf>,
    /// Gets a notice for each change.
    changes: Sender<()>,
    seen: Receiver<()>,
    /// One watcher for each folder, because one watcher mixes up the modes of a
    /// folder that is inside another one.
    watchers: Vec<RecommendedWatcher>,
    /// The place of each folder at the last start.
    places: Vec<Option<Place>>,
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
            places: Vec::new(),
        }
    }

    /// Starts the watch, or starts it again. Each watcher is new, thus a folder
    /// that a build deleted and made again has a watch. Look at the files after
    /// each start, because a change before it gives no notice.
    ///
    /// The answer has one text for each folder whose watch failed. Each text gives
    /// the fact, and then the next step. An absent folder gives no text, because
    /// [`Self::changed`] tells when it comes.
    pub async fn start(&mut self) -> Vec<String> {
        self.watchers.clear();
        self.places.clear();
        let folders = self.folders.clone();
        let changes = self.changes.clone();
        // The start walks through the folders, thus a large folder takes time.
        let started = run_blocking(move || {
            Ok(folders
                .iter()
                .map(|folder| {
                    let (place, watched) = watcher(folder, &changes);
                    (place, watched.map_err(|error| problem(folder, &error)))
                })
                .collect::<Vec<_>>())
        });
        let mut problems = Vec::new();
        match started.await {
            Ok(started) => {
                for (place, watched) in started {
                    self.places.push(place);
                    match watched {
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
        while timeout(POLL_INTERVAL, self.seen.changed()).await.is_err() {
            if self.has_new_place().await {
                break;
            }
        }
        settle(&mut self.seen).await;
    }

    /// Whether the place of a folder is not the place at the last start.
    async fn has_new_place(&self) -> bool {
        let folders = self.folders.clone();
        // A file system can be slow.
        let places = run_blocking(move || {
            Ok(folders
                .iter()
                .map(|folder| place(folder))
                .collect::<Vec<_>>())
        });
        places.await.is_ok_and(|places| places != self.places)
    }
}

/// The identity of a directory. A different directory at the same path has a
/// different one.
#[cfg(unix)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    device: u64,
    inode: u64,
}

/// The identity of a directory. A different directory at the same path has a
/// different one.
#[cfg(not(unix))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    path: PathBuf,
    created: Option<std::time::SystemTime>,
}

/// The place of the directory at `folder`, through each link. `None` when no
/// directory is there.
#[cfg(unix)]
fn place(folder: &Path) -> Option<Place> {
    use std::os::unix::fs::MetadataExt;

    let metadata = folder.metadata().ok()?;
    metadata.is_dir().then(|| Place {
        device: metadata.dev(),
        inode: metadata.ino(),
    })
}

/// The place of the directory at `folder`, through each link. `None` when no
/// directory is there.
#[cfg(not(unix))]
fn place(folder: &Path) -> Option<Place> {
    let metadata = folder.metadata().ok().filter(std::fs::Metadata::is_dir)?;
    Some(Place {
        path: folder.canonicalize().ok()?,
        created: metadata.created().ok(),
    })
}

/// Waits until `changes` gets no notice for [`QUIET`], but not longer than
/// [`LONGEST_SERIES`].
async fn settle(changes: &mut Receiver<()>) {
    let series = async { while let Ok(Ok(())) = timeout(QUIET, changes.changed()).await {} };
    // The end of the longest series is no error.
    timeout(LONGEST_SERIES, series).await.ok();
}

/// The place of `folder`, and a watcher that sends a notice to `changes` for
/// each change in it.
fn watcher(
    folder: &Path,
    changes: &Sender<()>,
) -> (Option<Place>, notify::Result<RecommendedWatcher>) {
    let events = changes.clone();
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // After an error, each file can be different.
        if event.as_ref().map_or(true, is_change) {
            events.send_replace(());
        }
    });
    match watcher {
        Ok(mut watcher) => {
            let (place, watched) = watch_folder(&mut watcher, folder, changes);
            (place, watched.map(|()| watcher))
        }
        Err(error) => (place(folder), Err(error)),
    }
}

/// Watches `folder` with `watcher`, if it is there. The answer has the place of
/// the folder before the watch. An error tells that the folder has no watch.
fn watch_folder(
    watcher: &mut impl Watcher,
    folder: &Path,
    changes: &Sender<()>,
) -> (Option<Place>, notify::Result<()>) {
    // The look comes before the watch. Thus a swap between the two gives one
    // notice too many, and not a lost one.
    let place = place(folder);
    if place.is_none() {
        return (place, Ok(()));
    }
    let watched = match watcher.watch(folder, RecursiveMode::Recursive) {
        // A build deleted the folder after the look. A file system can give its
        // inode to the next folder, thus the compare of the places can miss that.
        Err(error) if is_absent(&error) => {
            changes.send_replace(());
            Ok(())
        }
        watched => watched,
    };
    (place, watched)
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
        "cannot watch the development folder {} ({error}), thus the editor can miss a change of a \
         file in it. {next_step} Then start the editor again.",
        folder.display()
    )
}
