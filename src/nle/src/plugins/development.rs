//! The development folders: the plugins that an author names with the flag
//! `--plugin-dev`. The editor loads such a plugin again after each change of its
//! files.
//!
//! A folder keeps the last version of its plugin that loaded. When its files do
//! not load after a change, the editor runs that old version, and it shows the
//! reason.

use std::path::{Path, PathBuf};

use nle_plugins::{Limits, PluginFolder};
use sha2::{Digest, Sha256};

use super::directory::refuse_a_shared_name;
use super::store::HostFn;
use super::{load_folder, LoadedPlugin};

#[cfg(test)]
mod tests;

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
    /// What the files held at the last load.
    contents: Contents,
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
}

/// Loads the plugin of each of the `folders`. Each call of a plugin gets `limits`.
pub(super) fn load(
    _folders: &[PathBuf],
    _old: &[DevelopmentFolder],
    _limits: Limits,
    _host: HostFn,
) -> Vec<DevelopmentFolder> {
    Vec::new()
}

/// Loads the `old` folders again when the files of one of them changed.
pub(super) fn reload(
    _old: &[DevelopmentFolder],
    _limits: Limits,
    _host: HostFn,
) -> Option<Vec<DevelopmentFolder>> {
    None
}
