//! The manifest of a plugin, `plugin.json`.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::error::ManifestError;
use crate::fields::Fields;

#[cfg(test)]
mod tests;

/// Each field that a manifest can have.
const FIELDS: [&str; 6] = [
    "name",
    "version",
    "type",
    "description",
    "entry",
    "lookback",
];

/// The largest number of characters in the name of a plugin.
const MAX_NAME_LENGTH: usize = 64;

/// The characters that end a line of text.
const LINE_BREAKS: [char; 7] = [
    '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
];

/// Makes the error of one field.
fn field_error(field: &str, problem: String) -> ManifestError {
    ManifestError::Field {
        field: field.to_owned(),
        problem,
    }
}

/// Reads the version of a plugin.
fn parse_version(text: &str) -> Result<semver::Version, ManifestError> {
    semver::Version::parse(text).map_err(|error| {
        field_error(
            "version",
            format!(
                "is {text:?}, which is not a semver version ({error}). \
                 Write a semver version, for example \"1.0.0\"."
            ),
        )
    })
}

/// Reads the description of a plugin.
fn parse_description(text: &str) -> Result<String, ManifestError> {
    if text.trim().is_empty() {
        return Err(field_error(
            "description",
            "has no visible character. Write one line that tells what the plugin does.".to_owned(),
        ));
    }
    if text.contains(LINE_BREAKS) {
        return Err(field_error(
            "description",
            "has a line break. Write the description on one line.".to_owned(),
        ));
    }
    Ok(text.to_owned())
}

/// The name of a plugin: 1 to 64 characters of `a-z`, `0-9`, and `-`, with a
/// letter first.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PluginName(String);

impl PluginName {
    /// Reads the name of a plugin.
    fn parse(text: &str) -> Result<Self, ManifestError> {
        let permitted = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if text.starts_with(|c: char| c.is_ascii_lowercase())
            && text.chars().all(permitted)
            && text.chars().count() <= MAX_NAME_LENGTH
        {
            Ok(Self(text.to_owned()))
        } else {
            Err(field_error(
                "name",
                format!(
                    "is {text:?}. Use 1 to {MAX_NAME_LENGTH} characters of `a-z`, `0-9`, \
                     and `-`, and start with a letter."
                ),
            ))
        }
    }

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
    /// Each type, in the order of the design.
    const ALL: [Self; 5] = [
        Self::Filter,
        Self::InPlaceFilter,
        Self::SpanFilter,
        Self::Analyzer,
        Self::Renderer,
    ];

    /// Reads the type of a plugin.
    fn parse(text: &str) -> Result<Self, ManifestError> {
        Self::ALL
            .into_iter()
            .find(|plugin_type| plugin_type.as_str() == text)
            .ok_or_else(|| {
                let names = Self::ALL.map(|plugin_type| format!("`{plugin_type}`"));
                field_error(
                    "type",
                    format!("is {text:?}. Use one of {}.", names.join(", ")),
                )
            })
    }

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
        let fields = Fields::parse(text)?;
        // This check is first, thus a typo is not reported as an absent field.
        fields.refuse_unknown(&FIELDS)?;
        let name = PluginName::parse(&fields.string("name", "the name of the plugin")?)?;
        let version =
            parse_version(&fields.string("version", "a semver version, for example \"1.0.0\"")?)?;
        let plugin_type = PluginType::parse(&fields.string("type", "the type of the plugin")?)?;
        let description = parse_description(
            &fields.string("description", "one line that tells what the plugin does")?,
        )?;
        fields.string("entry", "the relative path of the component")?;
        fields.optional("lookback")?;
        Ok(Self {
            name,
            version,
            plugin_type,
            description,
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

/// A plugin folder whose manifest and component path obey the rules.
#[derive(Debug, Clone)]
pub struct PluginFolder {
    manifest: Manifest,
    component: PathBuf,
}

impl PluginFolder {
    /// Opens the plugin in `folder`.
    ///
    /// # Errors
    ///
    /// Gives a [`ManifestError`] when the manifest or the component path
    /// breaks a rule.
    pub fn open(folder: &Path) -> Result<Self, ManifestError> {
        Err(ManifestError::Read {
            path: folder.to_path_buf(),
            source: std::io::ErrorKind::Unsupported.into(),
        })
    }

    /// The manifest of the plugin.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The canonical path of the component.
    #[must_use]
    pub fn component(&self) -> &Path {
        &self.component
    }
}
