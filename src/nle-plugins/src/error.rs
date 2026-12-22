//! The errors of this crate.

use std::path::PathBuf;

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
    #[error("the field `{field}` of plugin.json {problem}")]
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
