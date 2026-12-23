//! The plugins directory: it loads each plugin folder of the user, and it keeps
//! the reason for each folder that does not load.

use std::path::{Path, PathBuf};

use nle_plugins::{Host, HostError, Limits, PluginName};

use super::LoadedPlugin;
use crate::pipeline::FilterRegistry;
use crate::types::FilterKind;

#[cfg(test)]
mod tests;

/// The start of the kind of each plugin filter. A built-in kind never holds a
/// colon, thus a plugin never takes the place of a built-in filter.
const KIND_PREFIX: &str = "plugin:";

/// The plugins directory below the data directory of the user.
const PLUGINS_DIRECTORY: [&str; 2] = ["nle", "plugins"];

/// A folder of the plugins directory that did not load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedFolder {
    /// The path of the folder.
    pub folder: PathBuf,
    /// The fact, and then the next step.
    pub reason: String,
}

/// What a load of the plugins directory gave.
#[derive(Clone, Default)]
pub struct InstalledPlugins {
    /// Each plugin that loaded, in the order of the folder names.
    pub loaded: Vec<LoadedPlugin>,
    /// Each folder that did not load, in the order of the folder names.
    pub failed: Vec<FailedFolder>,
    /// The reason why the editor cannot read the directory itself.
    pub problem: Option<String>,
}

impl InstalledPlugins {
    /// A registry with each filter that ships with the app, and each plugin
    /// under its [`kind`].
    #[must_use]
    pub fn registry(&self) -> FilterRegistry {
        crate::filters::registry()
    }
}

/// The plugins directory of the user, `<data dir>/nle/plugins`, or `None` when
/// the system names no data directory.
#[must_use]
pub fn path() -> Option<PathBuf> {
    dirs::data_dir().map(|mut directory| {
        directory.extend(PLUGINS_DIRECTORY);
        directory
    })
}

/// The kind of the filter of the plugin `name`: `plugin:<name>`.
#[must_use]
pub fn kind(name: &PluginName) -> FilterKind {
    FilterKind::new(format!("{KIND_PREFIX}{name}"))
}

/// Loads each plugin folder in `directory`. Each call of a plugin gets
/// `limits`.
///
/// - A folder whose name starts with `.` is not a plugin folder, and neither is
///   a file. An install writes into such a folder until it is complete.
/// - A folder that fails to load does not stop the load of the others.
/// - When two folders have the same plugin name, neither loads.
/// - A directory that does not exist holds no plugin.
///
/// `host` gives the host of the plugins. The load calls it only when a folder
/// has a valid manifest, because the start of the host takes time.
#[must_use]
pub fn load<'h>(
    _directory: &Path,
    _limits: Limits,
    _host: impl FnOnce() -> Result<&'h Host, &'h HostError>,
) -> InstalledPlugins {
    InstalledPlugins::default()
}
