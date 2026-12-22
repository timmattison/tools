//! The errors of this crate.

use std::path::PathBuf;

use crate::manifest::PluginName;

/// The reason why the editor refuses the manifest of a plugin.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    /// A file or a folder of the plugin cannot be read. A `plugin.json` that
    /// is not UTF-8 gives this error too.
    #[error(
        "cannot read {}: {source}. Make sure that the plugin folder holds a readable \
         `plugin.json` file that is UTF-8 text.",
        path.display()
    )]
    Read {
        /// The file or the folder.
        path: PathBuf,
        /// The error of the operating system.
        source: std::io::Error,
    },
    /// The text is not JSON, or its top level is not an object.
    #[error("plugin.json is not a JSON object: {0}. Write one valid JSON object in the file.")]
    Json(#[source] serde_json::Error),
    /// One field breaks a rule.
    #[error("the field `{}` of plugin.json {problem}", field.escape_debug())]
    Field {
        /// The dotted path of the field, for example `name`.
        field: String,
        /// The fact, and then the next step.
        problem: String,
    },
}

impl ManifestError {
    /// The dotted path of the field that breaks a rule, or `None` when the
    /// error is not about one field.
    #[must_use]
    pub fn field(&self) -> Option<&str> {
        match self {
            Self::Field { field, .. } => Some(field),
            Self::Read { .. } | Self::Json(_) => None,
        }
    }
}

/// The reason why the options of a project do not agree with a plugin.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the option `{}` of the plugin `{plugin}` {version} {problem}", key.escape_debug())]
pub struct OptionError {
    pub(crate) plugin: PluginName,
    pub(crate) version: semver::Version,
    pub(crate) key: String,
    /// The fact, and then the next step.
    pub(crate) problem: String,
}

impl OptionError {
    /// The key of the option, as the project writes it.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The name of the plugin.
    #[must_use]
    pub fn plugin(&self) -> &PluginName {
        &self.plugin
    }
}
