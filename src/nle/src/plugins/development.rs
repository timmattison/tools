//! The development folders: the plugins that an author names with the flag
//! `--plugin-dev`. The editor loads such a plugin again after each change of its
//! files.
//!
//! A folder keeps the last version of its plugin that loaded. When its files do
//! not load after a change, the editor runs that old version, and it shows the
//! reason.

use std::path::{Path, PathBuf};

use nle_plugins::{Limits, PluginFolder, PluginName};
use sha2::{Digest, Sha256};

use super::directory::refuse_a_shared_name;
use super::store::HostFn;
use super::{load_folder, LoadedPlugin};

#[cfg(test)]
mod tests;
mod watch;

pub use watch::FolderWatch;

/// The next step for two development folders with one plugin name.
const GIVE_EACH_ITS_NAME: &str = "Give each plugin its own `name` in plugin.json, or start the \
     editor with only one of the folders.";

/// A development folder, and what its last load gave.
#[derive(Clone)]
pub struct DevelopmentFolder {
    /// The path of the folder.
    pub folder: PathBuf,
    /// The last version of the plugin that loaded, or `None` when no version
    /// loaded.
    pub plugin: Option<LoadedPlugin>,
    /// The reason why the files that are in the folder now do not load. The
    /// `plugin` is then an old version.
    pub failure: Option<String>,
    /// What the files held at the last look.
    contents: Contents,
    /// What the files held when `plugin` loaded.
    loaded_from: Option<Contents>,
}

/// What the files of a plugin folder hold. Two equal values give the same plugin.
#[derive(Clone, PartialEq)]
struct Contents {
    /// The folder with its manifest, or the reason why the manifest is not usable.
    manifest: Result<PluginFolder, String>,
    /// The SHA-256 of the component, or the reason why the component is not
    /// readable. It is `None` when no manifest names a component.
    component: Option<Result<[u8; 32], String>>,
}

impl Contents {
    /// Reads the files of `folder`.
    fn of(folder: &Path) -> Self {
        let manifest = PluginFolder::open(folder).map_err(|error| error.to_string());
        let component = manifest.as_ref().ok().map(|opened| {
            let path = opened.component().map_err(|error| error.to_string())?;
            let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
            Ok(Sha256::digest(bytes).into())
        });
        Self {
            manifest,
            component,
        }
    }

    /// The name of the plugin, when the manifest is usable.
    fn name(&self) -> Option<&PluginName> {
        Some(self.manifest.as_ref().ok()?.manifest().name())
    }
}

/// Loads the plugin of each of the `folders`. Each call of a plugin gets `limits`.
///
/// `old` is what the last load gave, for plugins with the same `limits`:
///
/// - A plugin does not load again while its files hold what it loaded from, thus its
///   log stays. This is also true after a failure, for example a shared name.
/// - A folder whose files do not load keeps its old plugin, and the reason shows.
///
/// When two folders have the same plugin name, neither of the new versions loads.
/// Each folder with a valid manifest counts, also when its component is absent or
/// broken.
pub(super) fn load(
    folders: &[PathBuf],
    old: &[DevelopmentFolder],
    limits: Limits,
    host: HostFn,
) -> Vec<DevelopmentFolder> {
    let read = folders
        .iter()
        .map(|folder| (folder.clone(), Contents::of(folder)))
        .collect();
    load_read(read, old, limits, host)
}

/// Loads the `old` folders again when the files of one of them changed, by the
/// rules of [`load`]. The answer is `None` when no file changed.
pub(super) fn reload(
    old: &[DevelopmentFolder],
    limits: Limits,
    host: HostFn,
) -> Option<Vec<DevelopmentFolder>> {
    let read: Vec<(PathBuf, Contents)> = old
        .iter()
        .map(|old| (old.folder.clone(), Contents::of(&old.folder)))
        .collect();
    let changed = old
        .iter()
        .zip(&read)
        .any(|(old, (_, contents))| old.contents != *contents);
    changed.then(|| load_read(read, old, limits, host))
}

/// Loads the plugin of each folder of `read`, by the rules of [`load`].
fn load_read(
    read: Vec<(PathBuf, Contents)>,
    old: &[DevelopmentFolder],
    limits: Limits,
    host: HostFn,
) -> Vec<DevelopmentFolder> {
    let outcomes: Vec<Result<LoadedPlugin, String>> = read
        .iter()
        .map(|(folder, contents)| {
            let opened = contents.manifest.as_ref().map_err(String::clone)?;
            let name = opened.manifest().name();
            let same = read
                .iter()
                .filter(|(_, other)| other.name() == Some(name))
                .map(|(folder, _)| folder.display().to_string());
            refuse_a_shared_name(name, same, GIVE_EACH_ITS_NAME)?;
            if let Some(plugin) = unchanged(old, folder, contents) {
                return Ok(plugin.clone());
            }
            let host = host().map_err(ToString::to_string)?;
            load_folder(host, opened, limits).map_err(|error| error.to_string())
        })
        .collect();
    // A plugin that loads takes its name from an old version in a different
    // folder, thus two plugins with one name never run together.
    let taken: Vec<PluginName> = outcomes
        .iter()
        .flatten()
        .map(|plugin| plugin.manifest.name().clone())
        .collect();
    read.into_iter()
        .zip(outcomes)
        .map(|((folder, contents), outcome)| {
            let (plugin, loaded_from, failure) = match outcome {
                Ok(plugin) => (Some(plugin), Some(contents.clone()), None),
                Err(reason) => {
                    let (plugin, loaded_from) = of_folder(old, &folder)
                        .and_then(|old| Some((old.plugin.clone()?, old.loaded_from.clone()?)))
                        .filter(|(plugin, _)| !taken.contains(plugin.manifest.name()))
                        .unzip();
                    (plugin, loaded_from, Some(reason))
                }
            };
            DevelopmentFolder {
                folder,
                plugin,
                failure,
                contents,
                loaded_from,
            }
        })
        .collect()
}

/// What the last load gave for `folder`.
fn of_folder<'o>(old: &'o [DevelopmentFolder], folder: &Path) -> Option<&'o DevelopmentFolder> {
    old.iter().find(|old| old.folder == folder)
}

/// The plugin of `folder`, when it loaded from the same `contents`.
fn unchanged<'o>(
    old: &'o [DevelopmentFolder],
    folder: &Path,
    contents: &Contents,
) -> Option<&'o LoadedPlugin> {
    of_folder(old, folder)
        .filter(|old| old.loaded_from.as_ref() == Some(contents))?
        .plugin
        .as_ref()
}
