//! The manifest of a plugin, `plugin.json`.

use std::fmt;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};
use unicode_width::UnicodeWidthChar;

use crate::error::{LoadError, LoadProblem, ManifestError, OptionError};
use crate::fields::{json_type, Fields};
use crate::options::{parse_options, typed_options, DeclaredOption, OptionEntry};

#[cfg(test)]
mod tests;

/// Each field that a manifest can have.
const FIELDS: [&str; 7] = [
    "name",
    "version",
    "type",
    "description",
    "entry",
    "options",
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

/// The first control character of `text`.
fn control_character(text: &str) -> Option<char> {
    text.chars().find(|character| character.is_control())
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
    let visible = |character: char| {
        !character.is_whitespace() && character.width().is_some_and(|width| width > 0)
    };
    if !text.chars().any(visible) {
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
    if let Some(control) = control_character(text) {
        return Err(field_error(
            "description",
            format!("has the control character {control:?}. Remove it."),
        ));
    }
    Ok(text.to_owned())
}

/// Reads the seconds of recent input. An absent field is 0.
fn parse_lookback(value: Option<Value>, plugin_type: PluginType) -> Result<f64, ManifestError> {
    let Some(value) = value else {
        return Ok(0.0);
    };
    let refuse = |problem: String| Err(field_error("lookback", problem));
    if plugin_type != PluginType::Renderer {
        return refuse(format!(
            "is only for a renderer. Remove it, because the type is `{plugin_type}`."
        ));
    }
    match value.as_f64() {
        Some(seconds) if seconds.is_finite() && seconds >= 0.0 => Ok(seconds),
        Some(_) => refuse("is below zero. Write 0 or a larger number of seconds.".to_owned()),
        None => refuse(format!(
            "is {}. Write a number of seconds.",
            json_type(&value)
        )),
    }
}

/// Reads the path of the component. This check looks only at the text.
/// [`PluginFolder::component`] looks at the files.
fn parse_entry(text: &str) -> Result<PathBuf, ManifestError> {
    let path = Path::new(text);
    let refuse = |problem: &str| Err(field_error("entry", format!("is {text:?}{problem}")));
    // A URL drops a tab and a line break, thus `..` with a tab becomes `..` in
    // the URL of an install.
    if let Some(control) = control_character(text) {
        return refuse(&format!(
            ", which has the control character {control:?}. Remove it."
        ));
    }
    // On Windows, `PathBuf::push` of a part `C:` replaces the path, thus an
    // install writes outside the folder.
    if text.contains(':') {
        return refuse(
            ", which has a `:`. Remove each `:`, because Windows reads a name such as `C:` \
             as a drive.",
        );
    }
    for part in path.components() {
        match part {
            Component::RootDir | Component::Prefix(_) => {
                return refuse(
                    ", which is an absolute path. Write a path relative to the plugin folder, \
                     for example \"./plugin.wasm\".",
                );
            }
            Component::ParentDir => {
                return refuse(
                    ", which has a `..` part. Remove each `..` part, and keep the component \
                     inside the plugin folder.",
                );
            }
            Component::Normal(_) | Component::CurDir => {}
        }
    }
    // `Path::components` drops a last `/` and `/.`, thus this check reads the text.
    let last = text.rsplit(std::path::is_separator).next();
    if !matches!(last, None | Some("" | ".")) {
        Ok(path.to_path_buf())
    } else {
        refuse(
            ", which names no file. Write the relative path of the component, \
             for example \"./plugin.wasm\".",
        )
    }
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

    /// Whether the plugin is a filter, in one of its three forms.
    #[must_use]
    pub fn is_filter(self) -> bool {
        match self {
            Self::Filter | Self::InPlaceFilter | Self::SpanFilter => true,
            Self::Analyzer | Self::Renderer => false,
        }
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

/// A manifest that obeys the rules. Two manifests are equal when each field is
/// equal, thus a change of the layout of the file is no change.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    name: PluginName,
    version: semver::Version,
    plugin_type: PluginType,
    description: String,
    /// The relative path of the component. A caller that joins it goes around
    /// the check of the symbolic link, thus [`PluginFolder::component`] gives the
    /// checked path. [`Manifest::entry_parts`] is for a component that is not in
    /// a folder yet.
    entry: PathBuf,
    lookback: f64,
    options: Vec<DeclaredOption>,
}

impl Manifest {
    /// The name of the manifest file in a plugin folder.
    pub const FILE_NAME: &'static str = "plugin.json";

    /// The largest size of the manifest file in bytes. The install from a URL
    /// has the same limit.
    pub const MAX_BYTES: u64 = 64 * 1024;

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
        let entry = parse_entry(&fields.string("entry", "the relative path of the component")?)?;
        let lookback = parse_lookback(fields.optional("lookback")?, plugin_type)?;
        let options = parse_options(&fields)?;
        Ok(Self {
            name,
            version,
            plugin_type,
            description,
            entry,
            lookback,
            options,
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

    /// The seconds of recent input that a renderer gets. It is 0 when the
    /// manifest has no `lookback`, and for each type that is not a renderer.
    #[must_use]
    pub fn lookback_seconds(&self) -> f64 {
        self.lookback
    }

    /// The options of the plugin, in the order of the file.
    #[must_use]
    pub fn options(&self) -> &[DeclaredOption] {
        &self.options
    }

    /// The names of the path from the plugin folder to the component, for example
    /// `dist` and `plugin.wasm`. No name is `.` or `..`, and none holds a
    /// separator. An install makes the URL and the new file of the component from
    /// them. [`PluginFolder::component`] finds the component of a folder.
    pub fn entry_parts(&self) -> impl Iterator<Item = &str> {
        // `parse_entry` made the path from text, and it refused each part that is
        // not a name or `.`.
        self.entry.components().filter_map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
    }

    /// The typed value of each declared option for a project, in the declared
    /// order. `project` is the options that the project sets.
    ///
    /// # Errors
    ///
    /// Gives an [`OptionError`] when `project` has a key that the manifest does
    /// not declare, or a value that breaks the rule of its option. A `null` is
    /// a value, and not an absent key.
    pub fn typed_options(
        &self,
        project: &Map<String, Value>,
    ) -> Result<Vec<OptionEntry>, OptionError> {
        typed_options(&self.name, &self.version, &self.options, project)
    }

    /// One line of text for the list of plugins.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }
}

/// Reads the text of the manifest in `file`: a regular file of at most
/// [`Manifest::MAX_BYTES`].
fn read_manifest(file: &Path) -> Result<String, ManifestError> {
    let read_error = |source| ManifestError::Read {
        path: file.to_path_buf(),
        source,
    };
    // The open of a FIFO waits for a writer, thus this check comes before it.
    if !std::fs::metadata(file).map_err(read_error)?.is_file() {
        return Err(read_error(io::Error::other("it is not a regular file")));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|open| open.take(Manifest::MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(read_error)?;
    if u64::try_from(bytes.len()).is_ok_and(|length| length <= Manifest::MAX_BYTES) {
        String::from_utf8(bytes)
            .map_err(|error| read_error(io::Error::new(io::ErrorKind::InvalidData, error)))
    } else {
        Err(ManifestError::Size {
            path: file.to_path_buf(),
            limit: Manifest::MAX_BYTES,
        })
    }
}

/// The component of a plugin folder, as its file held it at one moment. An
/// editor that compares these bytes can then load the same bytes, also when a
/// build writes the file again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentFile {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl ComponentFile {
    /// The bytes of the file.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The canonical path of the file.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

/// A plugin folder whose manifest obeys the rules. [`PluginFolder::component`]
/// checks the file that `entry` gives.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginFolder {
    manifest: Manifest,
    folder: PathBuf,
}

impl PluginFolder {
    /// Opens the plugin in `folder`: reads the manifest. It does not look at
    /// the component, thus a folder with an unusable component also gives its
    /// name.
    ///
    /// # Errors
    ///
    /// Gives a [`ManifestError`] when the manifest cannot be read, or when it
    /// breaks a rule.
    pub fn open(folder: &Path) -> Result<Self, ManifestError> {
        let manifest = Manifest::parse(&read_manifest(&folder.join(Manifest::FILE_NAME))?)?;
        Ok(Self {
            manifest,
            folder: folder.to_path_buf(),
        })
    }

    /// The manifest of the plugin.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Finds the component, and gives its canonical path. A symbolic link is
    /// valid only when its target is inside the plugin folder. Each call looks
    /// at the files again.
    ///
    /// # Errors
    ///
    /// Gives a [`ManifestError`] when the plugin folder cannot be read, or when
    /// `entry` does not give a regular file inside the folder.
    pub fn component(&self) -> Result<PathBuf, ManifestError> {
        let root = self
            .folder
            .canonicalize()
            .map_err(|source| ManifestError::Read {
                path: self.folder.clone(),
                source,
            })?;
        let entry = &self.manifest.entry;
        let unusable = |error: std::io::Error| {
            field_error(
                "entry",
                format!("is {entry:?}: {error}. Put the component at that path."),
            )
        };
        let component = root.join(entry).canonicalize().map_err(unusable)?;
        if !component.starts_with(&root) {
            return Err(field_error(
                "entry",
                format!(
                    "is {entry:?}, and a symbolic link leaves the plugin folder. \
                     Put the component inside the folder."
                ),
            ));
        }
        if !std::fs::metadata(&component).map_err(unusable)?.is_file() {
            return Err(field_error(
                "entry",
                format!("is {entry:?}, which is not a regular file. Write the path of a file."),
            ));
        }
        Ok(component)
    }

    /// Reads the component one time.
    ///
    /// # Errors
    ///
    /// Gives a [`LoadError`] when `entry` does not give a regular file inside
    /// the folder, or when the file cannot be read.
    pub fn read_component(&self) -> Result<ComponentFile, LoadError> {
        let path = self.component()?;
        match std::fs::read(&path) {
            Ok(bytes) => Ok(ComponentFile { path, bytes }),
            Err(source) => Err(LoadError::Plugin {
                plugin: self.manifest.name().clone(),
                version: self.manifest.version().clone(),
                problem: Box::new(LoadProblem::Read { path, source }),
            }),
        }
    }
}
