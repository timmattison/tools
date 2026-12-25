//! The place where the editor finds its plugins and keeps their limits: the
//! plugins directory, the development folders, the settings file, and the host.

use std::path::{Path, PathBuf};

use nle_plugins::{Host, HostError};

use super::development::{self, DevelopmentFolder};
use super::directory::{self, InstalledPlugins};
use super::install::{self, Download, Downloader, InstallError};
use crate::error::NleError;
use crate::settings::{PluginLimits, Settings};

#[cfg(test)]
mod tests;

/// The reason why no plugin loads or installs when the system names no data
/// directory.
const NO_DATA_DIRECTORY: &str = "the system names no data directory, thus the editor has no \
     plugins directory. Set the variable HOME, and start the editor again.";

/// The reason why the settings are not saved when the system names no
/// configuration directory.
const NO_CONFIG_DIRECTORY: &str = "the system names no configuration directory. Set the variable \
     HOME, and start the editor again.";

/// The function that gives the host. It runs only when a plugin needs the host.
pub(super) type HostFn = fn() -> Result<&'static Host, &'static HostError>;

/// The plugins of one user on one machine. The editor uses
/// [`PluginStore::desktop`]. A test gives its own directory, settings file, and
/// host to [`PluginStore::new`].
#[derive(Clone)]
pub struct PluginStore {
    directory: Option<PathBuf>,
    development: Vec<PathBuf>,
    settings: Option<PathBuf>,
    host: HostFn,
    downloader: Downloader,
}

impl PluginStore {
    /// A store with its plugins in `directory` and its settings in the file
    /// `settings`. `None` stands for a system that names no such place.
    #[must_use]
    pub fn new(directory: Option<PathBuf>, settings: Option<PathBuf>, host: HostFn) -> Self {
        Self {
            directory,
            development: Vec::new(),
            settings,
            host,
            downloader: Downloader::default(),
        }
    }

    /// This store with the client of a test server.
    #[cfg(test)]
    pub(crate) fn with_downloader(mut self, downloader: Downloader) -> Self {
        self.downloader = downloader;
        self
    }

    /// This store with the plugins of the development `folders`.
    #[must_use]
    pub fn with_development(mut self, folders: Vec<PathBuf>) -> Self {
        self.development = folders;
        self
    }

    /// The development folders, in the order of the flags.
    #[must_use]
    pub fn development(&self) -> &[PathBuf] {
        &self.development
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
        self.settings
            .as_deref()
            .map_or_else(|| Ok(Settings::default()), Settings::load)
    }

    /// Saves `settings` for the next start of the editor.
    ///
    /// # Errors
    ///
    /// Gives the error of [`Settings::save`], and an `NleError::SettingsError`
    /// when the system names no configuration directory.
    pub fn save_settings(&self, settings: &Settings) -> Result<(), NleError> {
        match &self.settings {
            Some(path) => settings.save(path),
            None => Err(NleError::SettingsError(NO_CONFIG_DIRECTORY.to_owned())),
        }
    }

    /// Downloads the plugin of the manifest at `url` into the memory, for the
    /// consent of the person. It writes no file.
    ///
    /// # Errors
    ///
    /// Gives an [`InstallError`] when the download fails, when it breaks a rule,
    /// or when the directory holds a plugin with this name from a different
    /// source. The editor then downloads no component.
    pub async fn download(&self, url: &str) -> Result<Download, InstallError> {
        let directory = self.install_directory()?;
        let offer = self.downloader.offer(url).await?;
        let name = offer.manifest().name().clone();
        let source = offer.source().clone();
        blocking(move || install::check(&directory, &name, &source)).await?;
        offer.component().await
    }

    /// Installs `download`, which the person accepted. The next [`Self::load`]
    /// gives the plugin. The trial load of the plugin gets `limits`.
    ///
    /// # Errors
    ///
    /// Gives the error of [`install::install`].
    pub async fn install(
        &self,
        download: Download,
        limits: PluginLimits,
    ) -> Result<(), InstallError> {
        let directory = self.install_directory()?;
        let host = self.host;
        blocking(move || install::install(&download, &directory, limits.into(), host)).await
    }

    /// The directory that an install writes to.
    fn install_directory(&self) -> Result<PathBuf, InstallError> {
        self.directory
            .clone()
            .ok_or(InstallError::NoDirectory(NO_DATA_DIRECTORY))
    }

    /// Loads each plugin of the directory and then of the development folders on a
    /// blocking thread, because the compile of a component takes time. Each call of
    /// a plugin gets `limits`.
    ///
    /// `old` is what the last load gave for the development folders, for plugins
    /// with the same `limits`. A folder whose files do not load keeps its old
    /// plugin. With no old folder, each plugin loads again.
    ///
    /// A panic during the load of the plugins directory is the problem of the
    /// answer, and the development folders still load. A panic during the load of
    /// the development folders is the failure of each of them. The installed
    /// plugins and the old development plugins stay.
    pub async fn load(
        &self,
        limits: PluginLimits,
        old: Vec<DevelopmentFolder>,
    ) -> InstalledPlugins {
        let problem = |problem: String| InstalledPlugins {
            problem: Some(problem),
            ..InstalledPlugins::default()
        };
        let directory = self.directory.clone();
        let host = self.host;
        let installed = match directory {
            Some(directory) => crate::commands::run_blocking(move || {
                Ok(directory::load(&directory, limits.into(), host))
            })
            .await
            .unwrap_or_else(|error| problem(editor_bug(&error))),
            None => problem(NO_DATA_DIRECTORY.to_owned()),
        };
        let folders = self.development.clone();
        let kept = old.clone();
        let development = crate::commands::run_blocking(move || {
            Ok(development::load(&folders, &old, limits.into(), host))
        })
        .await
        .unwrap_or_else(|error| development::failed(&self.development, &kept, &editor_bug(&error)));
        InstalledPlugins {
            development,
            ..installed
        }
    }

    /// Loads the `old` development folders again when the files of one of them
    /// changed, or when the last load of one failed for a cause that is not in its
    /// files. Else the answer is `None`. Each other rule is the one of
    /// [`Self::load`]. Thus a panic is the failure of each folder, and the old
    /// plugins stay.
    pub async fn reload_development(
        &self,
        limits: PluginLimits,
        old: Vec<DevelopmentFolder>,
    ) -> Option<Vec<DevelopmentFolder>> {
        let host = self.host;
        let kept = old.clone();
        crate::commands::run_blocking(move || Ok(development::reload(&old, limits.into(), host)))
            .await
            .unwrap_or_else(|error| {
                let folders: Vec<PathBuf> = kept.iter().map(|old| old.folder.clone()).collect();
                Some(development::failed(&folders, &kept, &editor_bug(&error)))
            })
    }
}

/// The text of a panic of the editor.
pub(super) fn editor_bug(error: &NleError) -> String {
    format!(
        "{error}. This is a bug in the editor, and its cause needs a debug session. No fix is \
         known."
    )
}

/// Runs `work` of an install on a blocking thread, because it reads and writes
/// files, and because it compiles a component.
async fn blocking(
    work: impl FnOnce() -> Result<(), InstallError> + Send + 'static,
) -> Result<(), InstallError> {
    crate::commands::run_blocking(move || Ok(work()))
        .await
        .unwrap_or_else(|error| Err(InstallError::Bug(error.to_string())))
}
