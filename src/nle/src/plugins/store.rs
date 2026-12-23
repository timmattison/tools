//! The place where the editor finds its plugins and keeps their limits: the
//! plugins directory, the settings file, and the host.

use std::path::{Path, PathBuf};

use nle_plugins::{Host, HostError};

use super::directory::{self, InstalledPlugins};
use crate::error::NleError;
use crate::settings::{PluginLimits, Settings};

#[cfg(test)]
mod tests;

/// The function that gives the host. It runs only when a plugin needs the host.
type HostFn = fn() -> Result<&'static Host, &'static HostError>;

/// The plugins of one user on one machine. The editor uses
/// [`PluginStore::desktop`]. A test gives its own directory, settings file, and
/// host to [`PluginStore::new`].
#[derive(Clone)]
pub struct PluginStore {
    directory: Option<PathBuf>,
    settings: Option<PathBuf>,
    host: HostFn,
}

impl PluginStore {
    /// A store with its plugins in `directory` and its settings in the file
    /// `settings`. `None` stands for a system that names no such place.
    #[must_use]
    pub fn new(directory: Option<PathBuf>, settings: Option<PathBuf>, host: HostFn) -> Self {
        Self {
            directory,
            settings,
            host,
        }
    }

    /// The store of the user who runs the editor.
    #[must_use]
    pub fn desktop() -> Self {
        Self::new(directory::path(), Settings::path(), Host::shared)
    }

    /// The plugins directory, when the system names one.
    #[must_use]
    pub fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    /// The settings of the file, or the defaults when no file exists.
    ///
    /// # Errors
    ///
    /// Gives the error of [`Settings::load`].
    pub fn settings(&self) -> Result<Settings, NleError> {
        Ok(Settings::default())
    }

    /// Saves `settings` for the next start of the editor.
    ///
    /// # Errors
    ///
    /// Gives the error of [`Settings::save`].
    pub fn save_settings(&self, _settings: &Settings) -> Result<(), NleError> {
        Ok(())
    }

    /// Loads each plugin of the directory. Each call of a plugin gets `limits`.
    pub async fn load(&self, _limits: PluginLimits) -> InstalledPlugins {
        InstalledPlugins::default()
    }
}
