//! The manifest of a plugin, `plugin.json`.

use std::fmt;

use crate::error::ManifestError;

#[cfg(test)]
mod tests;

/// The name of a plugin: 1 to 64 characters of `a-z`, `0-9`, and `-`, with a
/// letter first.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PluginName(String);

impl PluginName {
    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The kind of work that a plugin does. The component of the plugin exports
/// the interface of this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginType {
    /// A filter that changes the events of its region.
    Filter,
    /// A filter that keeps the length of its region.
    InPlaceFilter,
    /// A filter that changes the events and the length of its region.
    SpanFilter,
    /// A plugin that reads a recording and reports findings.
    Analyzer,
    /// A plugin that draws on the frames of a video.
    Renderer,
}

impl PluginType {
    /// The name of the type, as the manifest writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Filter => "filter",
            Self::InPlaceFilter => "in-place-filter",
            Self::SpanFilter => "span-filter",
            Self::Analyzer => "analyzer",
            Self::Renderer => "renderer",
        }
    }
}

impl fmt::Display for PluginType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A manifest that obeys the rules.
#[derive(Debug, Clone)]
pub struct Manifest {
    name: PluginName,
    version: semver::Version,
    plugin_type: PluginType,
    description: String,
}

impl Manifest {
    /// The name of the manifest file in a plugin folder.
    pub const FILE_NAME: &'static str = "plugin.json";

    /// Reads a manifest from the text of `plugin.json`.
    ///
    /// # Errors
    ///
    /// Gives a [`ManifestError`] when the text breaks a rule of the manifest.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        Err(ManifestError::Field {
            field: String::new(),
            problem: format!("cannot be read yet ({} bytes)", text.len()),
        })
    }

    /// The name of the plugin.
    #[must_use]
    pub fn name(&self) -> &PluginName {
        &self.name
    }

    /// The version of the plugin.
    #[must_use]
    pub fn version(&self) -> &semver::Version {
        &self.version
    }

    /// The type of the plugin.
    #[must_use]
    pub fn plugin_type(&self) -> PluginType {
        self.plugin_type
    }

    /// One line of text for the list of plugins.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }
}
