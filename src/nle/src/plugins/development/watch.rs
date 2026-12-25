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

/// The most links that the walk to a folder follows. It is the limit of Linux,
/// thus a link to itself does not stop the start of the watch.
const MOST_LINKS: usize = 40;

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
    /// The answer has one text for each folder that has no watch, and one for
    /// each directory above a folder that has no watch. Each text gives the fact,
    /// and then the next step.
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
                        Ok((watcher, above)) => {
                            self.watchers.push(watcher);
                            problems.extend(above);
                        }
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
/// for a new folder at that path, or a new link on the way to it. The texts are
/// the answer of [`watch_folder`].
fn watcher(
    folder: &Path,
    changes: &Sender<()>,
) -> notify::Result<(RecommendedWatcher, Vec<String>)> {
    let events = changes.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // After an error, each file can be different.
        if event.as_ref().map_or(true, is_change) {
            events.send_replace(());
        }
    })?;
    let problems = watch_folder(&mut watcher, folder, changes)?;
    Ok((watcher, problems))
}

/// Watches `folder` and the directories above it with `watcher`. The answer has
/// one text for each directory above that has no watch. An error tells that the
/// folder itself has no watch.
fn watch_folder(
    watcher: &mut impl Watcher,
    folder: &Path,
    changes: &Sender<()>,
) -> notify::Result<Vec<String>> {
    // The watch of the folder ends when the folder goes away, thus the
    // directories above it tell of a new one. They come first, thus no new
    // folder falls between the two.
    let above = directories_above(folder);
    let mut problems = Vec::new();
    for directory in &above {
        if !directory.is_dir() {
            continue;
        }
        match watcher.watch(directory, RecursiveMode::NonRecursive) {
            Ok(()) => {}
            // A build deleted a directory during the walk. The notice makes the
            // editor start the watch again.
            Err(error) if is_absent(&error) => {
                changes.send_replace(());
            }
            // The watch of the folder can still start.
            Err(error) => problems.push(problem_above(folder, directory, &error)),
        }
    }
    if folder.is_dir() {
        match watcher.watch(folder, RecursiveMode::Recursive) {
            Ok(()) => {}
            Err(error) if is_absent(&error) => {
                changes.send_replace(());
            }
            Err(error) => return Err(error),
        }
    }
    // A directory that came before its parent had a watch gave no event, and it
    // has no watch. The notice makes the editor start the watch again.
    if directories_above(folder) != above {
        changes.send_replace(());
    }
    Ok(problems)
}

/// The directories that tell of a new `folder`: each directory that holds a link
/// on the way to it, and the nearest directory above its real path that exists.
fn directories_above(folder: &Path) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    let mut path = folder.to_path_buf();
    for _ in 0..MOST_LINKS {
        // A path with a slash at its end names the target of a link, not the link.
        path = path.components().collect();
        let Some((holder, next)) = follow_first_link(&path) else {
            break;
        };
        directories.push(holder);
        path = next;
    }
    let nearest = path.ancestors().skip(1).find(|above| above.is_dir());
    directories.extend(nearest.map(Path::to_path_buf));
    directories.sort();
    directories.dedup();
    directories
}

/// The directory that holds the first link of `path`, from the root down, and
/// `path` with the target in place of that link.
fn follow_first_link(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut parts: Vec<_> = path.ancestors().collect();
    parts.reverse();
    parts.into_iter().find_map(|link| {
        let target = std::fs::read_link(link).ok()?;
        let holder = link.parent()?;
        let below = path.strip_prefix(link).ok()?;
        // A relative target starts at the directory that holds the link.
        Some((holder.to_path_buf(), holder.join(target).join(below)))
    })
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

/// The next step for an `error` of a watch.
fn next_step(error: &notify::Error) -> &'static str {
    match error.kind {
        ErrorKind::MaxFilesWatch => {
            "Give the user more watches (on Linux, the setting `fs.inotify.max_user_watches`), or \
             use a folder with fewer directories."
        }
        _ => "Correct the cause.",
    }
}

/// The text for the `folder` that the editor cannot watch.
fn problem(folder: &Path, error: &notify::Error) -> String {
    let next_step = next_step(error);
    format!(
        "cannot watch the development folder {} ({error}), thus the editor does not load its \
         changes. {next_step} Then start the editor again.",
        folder.display()
    )
}

/// The text for a `directory` above `folder` that the editor cannot watch.
fn problem_above(folder: &Path, directory: &Path, error: &notify::Error) -> String {
    let next_step = next_step(error);
    format!(
        "cannot watch the directory {} ({error}). Thus, when a build replaces the development \
         folder {} or a link on the way to it, the editor can miss the new files. {next_step} \
         Then start the editor again.",
        directory.display(),
        folder.display()
    )
}
