//! The install of a plugin from a URL.
//!
//! 1. [`Downloader::offer`] gets the manifest, and [`Offer::component`] gets the
//!    component. The two stay in memory.
//! 2. The window shows the facts of the [`Download`]. When the person refuses,
//!    the download goes away, and no file exists.
//! 3. [`install`] writes the plugin into a new folder whose name starts with
//!    [`NEW_PREFIX`], and it loads the plugin from there. When a step fails, it
//!    deletes that folder.
//! 4. For an update, it renames the old folder to [`OLD_PREFIX`] and the name of
//!    the plugin. Then it renames the new folder into place, and it deletes the
//!    old one.
//!
//! A crash can leave a folder of step 3 or step 4. The next load of the plugins
//! directory calls [`recover`], which puts the old folder back when no new one is
//! in its place, and which deletes each other rest. [`Lock`] keeps the two apart,
//! also in two editors.

use std::fs::{self, File, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use nle_plugins::{Host, HostError, Limits, Manifest, PluginFolder, PluginName};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use super::directory::{folder_name, plugin_folders, FailedFolder};

mod download;
#[cfg(test)]
mod tests;

pub use download::{Download, Downloader, Offer, PluginUrl, MAX_COMPONENT_BYTES};

/// The file beside the manifest that keeps the source of an installed plugin.
const RECORD_FILE: &str = "source.json";

/// The start of the name of the folder that an install writes.
const NEW_PREFIX: &str = ".nle-new-";

/// The start of the name of the old folder during an update. The name of the
/// plugin comes after it.
const OLD_PREFIX: &str = ".nle-old-";

/// The file that an install and a recovery lock.
const LOCK_FILE: &str = ".nle-lock";

/// The reason why the editor does not install a plugin: the fact, and then the
/// next step.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// The text is not a URL that the editor installs from.
    #[error("cannot install from {url:?}: {problem}")]
    Url {
        /// The text.
        url: String,
        /// The fact, and then the next step.
        problem: String,
    },
    /// The URL holds a user name or a password. The text does not show the URL.
    #[error(
        "the URL holds a user name or a password, and the editor writes the URL of a plugin to a \
         file that other programs can read. Remove that part of the URL."
    )]
    Credentials,
    /// The server sends the editor to an address that is not on `https`.
    #[error(
        "the server of {url} sends the editor to {target}, which is not on `https`. The editor \
         installs only from `https`. Tell the author of the plugin."
    )]
    Redirect {
        /// The URL of the request.
        url: String,
        /// The address in the answer of the server.
        target: String,
    },
    /// The request gave no complete answer.
    #[error(
        "cannot get {url}: {reason}. Make sure that the URL is correct, that this computer \
         has a connection to the server, and that the certificate of the server is from a \
         public authority. Then try again."
    )]
    Request {
        /// The URL of the request.
        url: String,
        /// The error of the connection.
        reason: String,
    },
    /// The server answered with a status that is not a success.
    #[error(
        "the server answered {status} for {url}. Make sure that the URL is correct, or tell the \
         author of the plugin."
    )]
    Status {
        /// The URL of the request.
        url: String,
        /// The status of the answer.
        status: reqwest::StatusCode,
    },
    /// The file is larger than its limit.
    #[error(
        "{url} has more than {limit} bytes, the largest size that the editor takes for this file. \
         Tell the author of the plugin."
    )]
    Size {
        /// The URL of the request.
        url: String,
        /// The largest size in bytes.
        limit: usize,
    },
    /// The manifest breaks a rule.
    #[error("the editor refuses the manifest {url}: {reason} Tell the author of the plugin.")]
    Manifest {
        /// The URL of the manifest.
        url: String,
        /// One or more sentences.
        reason: String,
    },
    /// The plugins directory holds a plugin with this name from a different
    /// source.
    #[error(
        "the plugin `{name}` is installed already in the folder {}, {}. An install \
         replaces only the one copy of a plugin that came from the same URL. Delete that folder, \
         and install the plugin again.",
        folder.display(),
        source_text(.source_url.as_deref())
    )]
    Occupied {
        /// The name of the plugin.
        name: PluginName,
        /// The folder of the installed plugin.
        folder: PathBuf,
        /// The URL of the installed plugin, or `None` when no install wrote the
        /// folder.
        source_url: Option<String>,
    },
    /// The component has the name of a file that the install writes.
    #[error(
        "the component of the plugin has the name of a different file of the plugin folder: \
         {name:?}. Tell the author of the plugin to give the component a different name."
    )]
    Entry {
        /// The path of the component in the folder.
        name: String,
    },
    /// The plugin does not load. The old copy of it stays.
    #[error(
        "the downloaded plugin does not load, thus the editor deleted its files and installed \
         nothing: {0}"
    )]
    Load(String),
    /// A different install runs.
    #[error("a different editor installs a plugin now. Wait for its end, and try again.")]
    Busy,
    /// A file or a folder has the name that a rename of the install needs.
    #[error(
        "the install needs the name of a file or a folder that it cannot replace: {}. Move or \
         delete it, and install the plugin again.",
        path.display()
    )]
    InTheWay {
        /// The file or the folder.
        path: PathBuf,
    },
    /// A file or a folder of the plugins directory gave an error.
    #[error(
        "the install cannot use {}: {source}. Make sure that you can read and write the plugins \
         directory and that the disk has space. Then try again.",
        path.display()
    )]
    Write {
        /// The file or the folder.
        path: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// The system names no data directory.
    #[error("{0}")]
    NoDirectory(&'static str),
    /// A panic of the editor.
    #[error(
        "{0}. This is a bug in the editor, and its cause needs a debug session. No fix is known."
    )]
    Bug(String),
}

/// The source of an installed plugin, for the text of an error.
fn source_text(url: Option<&str>) -> String {
    url.map_or_else(
        || "and that folder names no URL, thus a person put it there".to_owned(),
        |url| format!("and it came from {url}"),
    )
}

/// The content of [`RECORD_FILE`].
#[derive(Serialize, Deserialize)]
struct Record {
    /// The URL of the manifest.
    url: String,
    /// The SHA-256 of the component.
    sha256: String,
}

/// Makes sure that [`install`] can put the plugin `name` of `source` into
/// `directory`. The editor calls it before it downloads the component.
///
/// # Errors
///
/// Gives [`InstallError::Occupied`] when the directory holds a plugin with this
/// name from a different source, and [`InstallError::Write`] when it cannot be
/// read.
pub fn check(directory: &Path, name: &PluginName, source: &PluginUrl) -> Result<(), InstallError> {
    Place::find(directory, name, source).map(drop)
}

/// Installs `download` in `directory`, or updates the plugin that came from the
/// same URL. The caller has the consent of the person. Each call of the plugin
/// during its trial load gets `limits`.
///
/// # Errors
///
/// Gives an [`InstallError`] when a plugin with this name has a different source,
/// when the new plugin does not load, or when a file cannot be written. The
/// directory then holds the same plugins as before.
pub fn install<'h>(
    download: &Download,
    directory: &Path,
    limits: Limits,
    host: impl FnOnce() -> Result<&'h Host, &'h HostError>,
) -> Result<(), InstallError> {
    fs::create_dir_all(directory).map_err(|source| cannot_use(directory, source))?;
    let _lock = Lock::take(directory)
        .map_err(|source| cannot_use(&directory.join(LOCK_FILE), source))?
        .ok_or(InstallError::Busy)?;
    // An old copy that stays here stops the first rename, and the error of that
    // rename names it.
    clean(directory);
    let name = download.manifest().name();
    let place = Place::find(directory, name, download.source())?;
    // Each error from here on drops `new`, which deletes its folder.
    let new = write(download, directory)?;
    host()
        .map_err(|error| InstallError::Load(error.to_string()))?
        .load(new.path(), limits)
        .map_err(|error| InstallError::Load(error.to_string()))?;
    let old = place
        .old
        .map(|folder| OldCopy::set_aside(folder, directory, name))
        .transpose()?;
    rename(new.path(), &place.folder, &place.folder)?;
    // The folder has its new name, thus nothing is there to delete.
    let _ = new.keep();
    if let Some(old) = old {
        old.delete();
    }
    Ok(())
}

/// The error of a file or a folder of the plugins directory.
fn cannot_use(path: &Path, source: io::Error) -> InstallError {
    InstallError::Write {
        path: path.to_path_buf(),
        source,
    }
}

/// Renames the folder `from` to `to`. The error names `to` when something has
/// that name already. Else it names `place`, the folder of the plugin.
fn rename(from: &Path, to: &Path, place: &Path) -> Result<(), InstallError> {
    fs::rename(from, to).map_err(|source| {
        if fs::symlink_metadata(to).is_ok() {
            InstallError::InTheWay {
                path: to.to_path_buf(),
            }
        } else {
            cannot_use(place, source)
        }
    })
}

/// The lock of a plugins directory. An install holds it from its first file to
/// its last, and a recovery holds it too. The system releases the lock of a
/// process that ends, thus a crash does not keep it.
struct Lock(File);

impl Lock {
    /// Takes the lock of `directory`, or gives `None` when a different install or
    /// a different recovery holds it.
    fn take(directory: &Path) -> io::Result<Option<Self>> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(directory.join(LOCK_FILE))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // The close alone is not sufficient. A child process that starts at this
        // moment has a copy of the file, and the copy keeps the lock.
        self.0.unlock().ok();
    }
}

/// The place of a plugin in the plugins directory.
struct Place {
    /// The folder that the plugin gets.
    folder: PathBuf,
    /// The folder of the installed copy, for an update.
    old: Option<PathBuf>,
}

impl Place {
    /// Finds the place of the plugin `name` of `source`. A folder with the name
    /// of the plugin also counts when its manifest is absent or broken.
    fn find(directory: &Path, name: &PluginName, source: &PluginUrl) -> Result<Self, InstallError> {
        let folder = directory.join(name.as_str());
        let folders = match plugin_folders(directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            folders => folders.map_err(|source| cannot_use(directory, source))?,
        };
        let mut same: Vec<(PathBuf, Option<String>)> = folders
            .into_iter()
            .filter(|path| {
                *path == folder
                    || PluginFolder::open(path)
                        .is_ok_and(|installed| installed.manifest().name() == name)
            })
            .map(|path| {
                let url = recorded_url(&path);
                (path, url)
            })
            .collect();
        let several = same.len() > 1;
        let other = same
            .iter()
            .position(|(_, url)| url.as_deref() != Some(source.as_str()))
            .or(several.then_some(0));
        if let Some(other) = other {
            let (folder, source_url) = same.swap_remove(other);
            return Err(InstallError::Occupied {
                name: name.clone(),
                folder,
                source_url,
            });
        }
        Ok(Self {
            folder,
            old: same.pop().map(|(path, _)| path),
        })
    }
}

/// The URL that the install of the plugin in `folder` recorded. A folder that a
/// person put there has none.
fn recorded_url(folder: &Path) -> Option<String> {
    let record = fs::read(folder.join(RECORD_FILE)).ok()?;
    let record: Record = serde_json::from_slice(&record).ok()?;
    Some(record.url)
}

/// Writes `download` into a new folder of `directory`. The drop of the answer
/// deletes the folder.
fn write(download: &Download, directory: &Path) -> Result<TempDir, InstallError> {
    let new = tempfile::Builder::new()
        .prefix(NEW_PREFIX)
        .tempdir_in(directory)
        .map_err(|source| cannot_use(directory, source))?;
    let manifest = new.path().join(Manifest::FILE_NAME);
    create(&manifest, download.manifest_text().as_bytes())
        .map_err(|source| cannot_use(&manifest, source))?;
    let record = new.path().join(RECORD_FILE);
    serde_json::to_vec_pretty(&Record {
        url: download.source().as_str().to_owned(),
        sha256: download.sha256().to_owned(),
    })
    .map_err(io::Error::from)
    .and_then(|text| create(&record, &text))
    .map_err(|source| cannot_use(&record, source))?;
    let mut component = new.path().to_path_buf();
    component.extend(download.manifest().entry_parts());
    create(&component, download.component()).map_err(|source| {
        if source.kind() == io::ErrorKind::AlreadyExists {
            let parts: Vec<&str> = download.manifest().entry_parts().collect();
            InstallError::Entry {
                name: parts.join("/"),
            }
        } else {
            cannot_use(&component, source)
        }
    })?;
    Ok(new)
}

/// Writes a new file with `content`, and makes its folder. It never changes a
/// file that exists, thus a component does not take the place of the manifest
/// that the person accepted.
fn create(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = File::create_new(path)?;
    file.write_all(content)?;
    // The rename of the folder must not come to the disk before the content.
    file.sync_all()
}

/// The old copy of a plugin during an update. A drop puts it back into its place,
/// and [`OldCopy::delete`] deletes it.
struct OldCopy {
    /// The folder before the update.
    folder: PathBuf,
    /// The folder during the update.
    aside: PathBuf,
    /// Whether the new copy is in place.
    replaced: bool,
}

impl OldCopy {
    /// Renames `folder`, which holds the plugin `name`, to a name that does not
    /// load.
    fn set_aside(
        folder: PathBuf,
        directory: &Path,
        name: &PluginName,
    ) -> Result<Self, InstallError> {
        let aside = directory.join(format!("{OLD_PREFIX}{name}"));
        rename(&folder, &aside, &folder)?;
        Ok(Self {
            folder,
            aside,
            replaced: false,
        })
    }

    /// Deletes the old copy, because the new one is in place.
    fn delete(mut self) {
        self.replaced = true;
        // The new copy is complete. The next load deletes what stays here.
        fs::remove_dir_all(&self.aside).ok();
    }
}

impl Drop for OldCopy {
    fn drop(&mut self) {
        if !self.replaced {
            // When this rename fails, the next load puts the old copy back.
            fs::rename(&self.aside, &self.folder).ok();
        }
    }
}

/// Removes what a crash of an install left in `directory`, and gives each folder
/// that it cannot move or delete. When the crash was between the two renames of
/// an update, the old copy of the plugin goes back into its place.
///
/// It changes only the folders whose names start with [`NEW_PREFIX`] or
/// [`OLD_PREFIX`]. It does nothing while an install runs, because the folders of
/// that install are then in use.
pub(super) fn recover(directory: &Path) -> Vec<FailedFolder> {
    let rests = Rest::find(directory);
    if rests.is_empty() {
        // Most loads end here, and they write no lock file.
        return Vec::new();
    }
    match Lock::take(directory) {
        Ok(Some(_lock)) => clean(directory),
        Ok(None) => Vec::new(),
        Err(error) => rests.iter().map(|rest| rest.failed(&error)).collect(),
    }
}

/// Removes each rest of a crash in `directory`, and gives each one that stays.
/// The caller holds the lock.
fn clean(directory: &Path) -> Vec<FailedFolder> {
    Rest::find(directory)
        .iter()
        .filter_map(|rest| rest.remove().err().map(|error| rest.failed(&error)))
        .collect()
}

/// A folder of an install that did not come to its end.
struct Rest {
    folder: PathBuf,
    /// The place of an old copy that no new copy replaced. Each other rest has
    /// none.
    place: Option<PathBuf>,
}

impl Rest {
    /// Finds each rest in `directory`.
    fn find(directory: &Path) -> Vec<Self> {
        let Ok(entries) = fs::read_dir(directory) else {
            // The load gives the reason.
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_file()))
            .filter_map(|entry| {
                let name = entry.file_name();
                let name = name.to_str()?;
                let place = match name.strip_prefix(OLD_PREFIX) {
                    Some(plugin) => Some(directory.join(plugin)),
                    None if name.starts_with(NEW_PREFIX) => None,
                    None => return None,
                };
                Some(Self {
                    folder: entry.path(),
                    place: place.filter(|place| fs::symlink_metadata(place).is_err()),
                })
            })
            .collect()
    }

    /// Puts an old copy back into its place, and deletes each other rest.
    fn remove(&self) -> io::Result<()> {
        match &self.place {
            Some(place) => fs::rename(&self.folder, place),
            None => fs::remove_dir_all(&self.folder),
        }
    }

    /// This rest in the list of the folders that did not load.
    fn failed(&self, error: &io::Error) -> FailedFolder {
        let reason = match &self.place {
            Some(place) => format!(
                "an update of this plugin stopped before its end, and the editor cannot put the \
                 old copy back: {error}. Rename the folder to `{}`, and start the editor again.",
                folder_name(place)
            ),
            None => format!(
                "an install stopped before its end, and the editor cannot delete its temporary \
                 folder: {error}. Delete the folder."
            ),
        };
        FailedFolder {
            folder: self.folder.clone(),
            reason,
        }
    }
}
