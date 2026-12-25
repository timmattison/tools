//! The plugins directory: it loads each plugin folder of the user, and it keeps
//! the reason for each folder that does not load.

use std::cell::LazyCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use nle_plugins::{Host, HostError, Limits, PluginFolder, PluginName};

use super::development::DevelopmentFolder;
use super::{install, load_folder, LoadedPlugin, PluginWork};
use crate::analysis::AnalyzerRegistry;
use crate::pipeline::FilterRegistry;
use crate::renderers::RendererRegistry;
use crate::types::FilterKind;

#[cfg(test)]
mod tests;

/// The start of the kind of each plugin. A built-in kind never holds a
/// colon, thus a plugin never takes the place of a built-in filter.
pub(crate) const KIND_PREFIX: &str = "plugin:";

/// The next step for two folders of the plugins directory with one plugin name.
const KEEP_ONE: &str = "Keep one of them, or give each plugin its own `name` in plugin.json. Then \
     start the editor again.";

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

/// What a load of the plugins directory gave, and what each development folder
/// gave.
#[derive(Clone, Default)]
pub struct InstalledPlugins {
    /// Each plugin of the directory that loaded, in the order of the folder names.
    /// [`Self::active`] gives the plugins that the editor runs.
    pub loaded: Vec<LoadedPlugin>,
    /// Each development folder, in the order of the flags.
    pub development: Vec<DevelopmentFolder>,
    /// Each folder that did not load, in the order of the folder names.
    pub failed: Vec<FailedFolder>,
    /// The reason why the editor cannot read the directory itself.
    pub problem: Option<String>,
}

impl InstalledPlugins {
    /// The plugins that the editor runs: the plugin of each development folder,
    /// and then each of [`Self::not_replaced`]. No two of them have the same name.
    pub fn active(&self) -> impl Iterator<Item = &LoadedPlugin> {
        self.in_development().chain(self.not_replaced())
    }

    /// Each plugin of the directory whose place no plugin of a development folder
    /// takes.
    pub fn not_replaced(&self) -> impl Iterator<Item = &LoadedPlugin> {
        self.loaded.iter().filter(|installed| {
            let name = installed.manifest.name();
            !self
                .in_development()
                .any(|plugin| plugin.manifest.name() == name)
        })
    }

    /// The plugin of each development folder that has one.
    fn in_development(&self) -> impl Iterator<Item = &LoadedPlugin> {
        let folders = self.development.iter();
        folders.filter_map(|folder| folder.plugin.as_ref())
    }

    /// The plugin of the directory whose place `development`, the plugin of a
    /// development folder, takes.
    #[must_use]
    pub fn replaced_by(&self, development: &LoadedPlugin) -> Option<&LoadedPlugin> {
        let name = development.manifest.name();
        self.loaded
            .iter()
            .find(|plugin| plugin.manifest.name() == name)
    }

    /// A registry with each filter that ships with the app, and each filter
    /// plugin under its [`kind`].
    #[must_use]
    pub fn registry(&self) -> FilterRegistry {
        let mut registry = crate::filters::registry();
        for plugin in self.active() {
            if let PluginWork::Filter(filter) = &plugin.work {
                filter.register(&mut registry, kind(plugin.manifest.name()));
            }
        }
        registry
    }

    /// A registry with each analyzer plugin under its [`kind`].
    #[must_use]
    pub fn analyzers(&self) -> AnalyzerRegistry {
        let mut registry = AnalyzerRegistry::new();
        for plugin in self.active() {
            if let PluginWork::Analyzer(analyzer) = &plugin.work {
                registry.register(kind(plugin.manifest.name()), Arc::clone(analyzer));
            }
        }
        registry
    }

    /// A registry with each renderer plugin under its [`kind`].
    #[must_use]
    pub fn renderers(&self) -> RendererRegistry {
        let mut registry = RendererRegistry::new();
        for plugin in self.active() {
            if let PluginWork::Renderer(renderer) = &plugin.work {
                registry.register(kind(plugin.manifest.name()), Arc::clone(renderer));
            }
        }
        registry
    }

    /// Adds a folder that did not load.
    fn fail(&mut self, folder: PathBuf, reason: String) {
        self.failed.push(FailedFolder { folder, reason });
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

/// The kind of the filter, of the analyzer, or of the renderer of the plugin
/// `name`: `plugin:<name>`.
#[must_use]
pub fn kind(name: &PluginName) -> FilterKind {
    FilterKind::new(format!("{KIND_PREFIX}{name}"))
}

/// The name of the plugin of a filter, of an analyzer, or of a renderer of the
/// kind `kind`, or `None` for a kind with no prefix `plugin:`, as a built-in
/// filter has. No plugin with this name has to be there.
#[must_use]
pub fn plugin_of(kind: &FilterKind) -> Option<&str> {
    kind.as_str().strip_prefix(KIND_PREFIX)
}

/// The name that the window shows for an analyzer or a renderer of the kind
/// `kind`: the name of its plugin, or the complete kind when the kind has no
/// prefix `plugin:`. No built-in analyzer and no built-in renderer exists, thus
/// one with such a kind always fails, and the window must show it.
#[must_use]
pub fn shown_name(kind: &FilterKind) -> &str {
    plugin_of(kind).unwrap_or(kind.as_str())
}

/// The reason for an analyzer or a renderer whose `kind` is not in the registry,
/// and the next step. `role` is the word for it: "analyzer" or "renderer".
pub(crate) fn not_loaded(kind: &FilterKind, role: &str) -> String {
    match plugin_of(kind) {
        Some(name) => format!(
            "no {role} plugin `{name}` is loaded. Put its folder into the plugins directory and \
             start the editor again, or remove the {role}."
        ),
        None => format!(
            "the kind `{}` names no plugin, because it has no prefix `{KIND_PREFIX}`. Remove the \
             {role}. If its plugin is loaded, add it again.",
            kind.as_str()
        ),
    }
}

/// Loads each plugin folder in `directory`. Each call of a plugin gets
/// `limits`.
///
/// - A folder whose name starts with `.` is not a plugin folder, and neither is
///   a file. An install writes into such a folder until it is complete.
/// - A folder that fails to load does not stop the load of the others.
/// - When two folders have the same plugin name, neither loads. Each folder with
///   a valid manifest counts, also when its component is absent or broken.
/// - A directory that does not exist holds no plugin.
/// - What a crash of an install left goes away first, and an old copy goes back
///   into its place.
///
/// `host` gives the host of the plugins. The load calls it only when a folder
/// has a valid manifest, because the start of the host takes time.
#[must_use]
pub fn load<'h>(
    directory: &Path,
    limits: Limits,
    host: impl FnOnce() -> Result<&'h Host, &'h HostError>,
) -> InstalledPlugins {
    // An old copy of a plugin can come back into its place, thus this step is
    // before the list of the folders.
    let rests = install::recover(directory);
    let folders = match plugin_folders(directory) {
        Ok(folders) => folders,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            return InstalledPlugins {
                problem: Some(format!(
                    "cannot read the plugins directory {}: {error}. Make sure that it is a \
                     directory that you can read, and start the editor again.",
                    directory.display()
                )),
                ..InstalledPlugins::default()
            }
        }
    };
    let mut plugins = InstalledPlugins {
        failed: rests,
        ..InstalledPlugins::default()
    };
    let mut opened = Vec::new();
    for path in folders {
        match PluginFolder::open(&path) {
            Ok(folder) => opened.push((path, folder)),
            Err(error) => plugins.fail(path, error.to_string()),
        }
    }
    // The first folder that needs the host starts it, and each other one takes
    // the same answer.
    let host = LazyCell::new(host);
    for (path, folder) in &opened {
        let name = folder.manifest().name();
        let same = opened
            .iter()
            .filter(|(_, other)| other.manifest().name() == name)
            .map(|(path, _)| folder_name(path));
        let outcome = refuse_a_shared_name(name, same, KEEP_ONE).and_then(|()| {
            let host = (*host).map_err(ToString::to_string)?;
            load_folder(host, folder, limits).map_err(|error| error.to_string())
        });
        match outcome {
            Ok(plugin) => plugins.loaded.push(plugin),
            Err(reason) => plugins.fail(path.clone(), reason),
        }
    }
    plugins.failed.sort_by(|a, b| a.folder.cmp(&b.folder));
    plugins
}

/// The plugin folders in `directory`, in the order of their names. A broken
/// link counts as a folder, thus the user sees why it does not load.
pub(super) fn plugin_folders(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let hidden = entry.file_name().as_encoded_bytes().starts_with(b".");
        let other = fs::metadata(&path).is_ok_and(|metadata| !metadata.is_dir());
        if !hidden && !other {
            folders.push(path);
        }
    }
    folders.sort();
    Ok(folders)
}

/// Refuses the plugin `name` when more than one folder has it. `folders` gives the
/// name of each such folder for a person to read, and `next_step` comes after the
/// fact.
pub(super) fn refuse_a_shared_name(
    name: &PluginName,
    folders: impl Iterator<Item = String>,
    next_step: &str,
) -> Result<(), String> {
    let mut same: Vec<String> = folders.map(|folder| format!("`{folder}`")).collect();
    match same.pop() {
        Some(last) if !same.is_empty() => Err(format!(
            "the folders {} and {last} have the same plugin name `{name}`, thus none of them \
             loads. {next_step}",
            same.join(", ")
        )),
        _ => Ok(()),
    }
}

/// The name of the folder at `path`, for a person to read.
#[must_use]
pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
