//! The errors of this crate.

use std::path::PathBuf;

use crate::log::{visible, LogLine};
use crate::manifest::{PluginName, PluginType};

#[cfg(test)]
mod tests;

/// The lines at the end of a log that the text of a load error shows.
const SHOWN_LOG_LINES: usize = 5;

/// The characters of one log line that the text of a load error shows.
const SHOWN_LINE_CHARS: usize = 200;

/// The characters of the `Err` answer of a plugin that the text of an error
/// shows. The answer tells the user what to do, thus the limit is larger than
/// the limit of a log line.
const SHOWN_ANSWER_CHARS: usize = 2000;

/// The next step after the system gave no thread.
const TRY_AGAIN: &str = " Try again.";

/// The next step after a panic of the host.
const EDITOR_BUG: &str =
    " This is a bug in the editor, and its cause needs a debug session. No fix is known.";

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
    /// The file of the manifest is too large.
    #[error(
        "{} has more than {limit} bytes. Make the file smaller, for example with shorter texts.",
        path.display()
    )]
    Size {
        /// The file.
        path: PathBuf,
        /// The largest size of a manifest in bytes.
        limit: u64,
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
            Self::Read { .. } | Self::Size { .. } | Self::Json(_) => None,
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

/// The reason why a call of a plugin failed. The text comes after the name of
/// the plugin, and it gives only the fact. [`CallError`] and
/// [`LoadProblem::Start`] add the next step.
#[derive(Debug, thiserror::Error)]
pub enum CallFailure {
    /// The plugin answered an error. The field holds the full answer. The text
    /// of the error shows its start, with no control character other than the
    /// line feed.
    #[error("answered an error: {}", shown_text(.0, SHOWN_ANSWER_CHARS, '\n'))]
    Answer(String),
    /// The code of the plugin trapped, for example on a Rust panic.
    #[error("trapped: {0}.")]
    Trap(String),
    /// The call used all of its fuel.
    #[error("used all of the {limit} units of fuel of one call.")]
    Fuel {
        /// The limit of one call.
        limit: u64,
    },
    /// The call asked for more memory than its limit.
    #[error("asked for {asked} bytes of memory, and the limit of one call is {limit} bytes.")]
    Memory {
        /// The memory that the instance has after the growth that it asked for.
        asked: usize,
        /// The limit of one call.
        limit: usize,
    },
    /// The plugin gave the editor more data than the memory limit.
    #[error("gave the editor more than {limit} bytes in one step, for example in its answer.")]
    Data {
        /// The limit of one step, which is the memory limit of one call.
        limit: usize,
    },
    /// The call did not end before the deadline.
    #[error("did not end in {} s, the deadline of one call.", limit.as_secs_f64())]
    Deadline {
        /// The limit of one call.
        limit: std::time::Duration,
    },
    /// The plugin called `exit`. WASI 0.2 does not give its exit status to the
    /// host, only if it is zero.
    #[error("called `exit` and gave no answer.")]
    Exit,
    /// The WASM runtime refused the call, for example because the answer is not
    /// valid.
    #[error("failed in the WASM runtime: {0}.")]
    Runtime(String),
    /// The operating system gave no thread for the call.
    #[error("did not start, because the system gave no thread for it: {0}.")]
    Thread(#[source] std::io::Error),
    /// The host panicked.
    #[error("caused a panic in the editor.")]
    HostPanic,
}

impl CallFailure {
    /// The next step after a failed call of a plugin of the type `plugin_type`. A
    /// text that is not empty starts with one space. An answered error has none,
    /// because the plugin writes its own step. A shorter range is a step only for
    /// a filter, because an analyzer reads the whole timeline, and a renderer
    /// draws on each frame.
    fn call_step(&self, plugin_type: PluginType) -> &'static str {
        let has_range = plugin_type.is_filter();
        match self {
            Self::Answer(_) => "",
            Self::Trap(_) => {
                " The cause is a defect in the plugin. Read the log of the plugin for the message \
                 of a panic, and tell the author of the plugin."
            }
            Self::Fuel { .. } if has_range => {
                " It has a loop that does not end, or its region is too large. Apply it to a \
                 shorter range, or tell the author of the plugin."
            }
            Self::Fuel { .. } if plugin_type == PluginType::Renderer => {
                " It has a loop that does not end, or the frame is too large for it. Increase \
                 this limit of the plugins, or tell the author of the plugin."
            }
            Self::Fuel { .. } => {
                " It has a loop that does not end, or the recording is too long for it. Increase \
                 this limit of the plugins, or tell the author of the plugin."
            }
            Self::Memory { .. } | Self::Data { .. } | Self::Deadline { .. } if has_range => {
                " Apply it to a shorter range, or tell the author of the plugin."
            }
            Self::Memory { .. } | Self::Data { .. } | Self::Deadline { .. } => {
                " Increase this limit of the plugins, or tell the author of the plugin."
            }
            Self::Exit => " The cause is a defect in the plugin. Tell the author of the plugin.",
            Self::Runtime(_) => " Tell the author of the plugin.",
            Self::Thread(_) => TRY_AGAIN,
            Self::HostPanic => EDITOR_BUG,
        }
    }

    /// The next step after a failed load. It differs from the step of a call:
    /// at the load no range exists, and the error itself shows the log. A
    /// failure of the editor or of the system has the same step in both.
    fn load_step(&self) -> &'static str {
        match self {
            Self::Thread(_) => TRY_AGAIN,
            Self::HostPanic => EDITOR_BUG,
            Self::Answer(_)
            | Self::Trap(_)
            | Self::Fuel { .. }
            | Self::Memory { .. }
            | Self::Data { .. }
            | Self::Deadline { .. }
            | Self::Exit
            | Self::Runtime(_) => " Tell the author of the plugin.",
        }
    }
}

/// The reason why a plugin gave no answer.
#[derive(Debug, thiserror::Error)]
pub enum CallError {
    /// The options of the project do not agree with the manifest.
    #[error(transparent)]
    Options(#[from] OptionError),
    /// The call failed.
    #[error("the plugin `{plugin}` {version} {failure}{}", failure.call_step(*plugin_type))]
    Call {
        /// The name of the plugin.
        plugin: PluginName,
        /// The version of the plugin.
        version: semver::Version,
        /// The type of the plugin. Only a filter has a range.
        plugin_type: PluginType,
        /// The cause.
        failure: CallFailure,
    },
}

/// The reason why the component of a plugin does not load. The text comes
/// after the name of the plugin.
#[derive(Debug, thiserror::Error)]
pub enum LoadProblem {
    /// The file of the component cannot be read.
    #[error("cannot read {}: {source}. Make sure that you can read the file.", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// The error of the operating system.
        source: std::io::Error,
    },
    /// The file is not a component that the runtime can compile.
    #[error(
        "{} is not a usable WASM component: {reason}. Build the plugin again, for example with \
         `cargo build --release --target wasm32-wasip2`.",
        path.display()
    )]
    Component {
        /// The file.
        path: PathBuf,
        /// The error of the runtime.
        reason: String,
    },
    /// The component does not export the interface of its type.
    #[error(
        "its manifest has the type `{plugin_type}`, but its component does not export the \
         interface `nle:plugin/{plugin_type}`. Correct the `type` of plugin.json, or build the \
         component for the world `{plugin_type}-plugin`."
    )]
    NoExport {
        /// The type in the manifest.
        plugin_type: PluginType,
    },
    /// The component exports a version of the API that the host does not know.
    #[error(
        "its component exports version {found} of the interface `nle:plugin/{plugin_type}`, but \
         this editor knows version {known}. Update the editor, or build the plugin for version \
         {known}."
    )]
    ApiVersion {
        /// The type in the manifest.
        plugin_type: PluginType,
        /// The version that the component exports.
        found: String,
        /// The version of the host.
        known: semver::Version,
    },
    /// The component imports something that the host does not give, or it
    /// imports it with another type.
    #[error(
        "{0}. A plugin can import only `nle:plugin/log`, `nle:plugin/canvas`, and WASI 0.2, with \
         the types of their WIT files. Build it without each other import, and with the WIT files \
         of version {version} of `nle:plugin`.",
        version = crate::API_VERSION
    )]
    Import(String),
    /// The functions of the interface do not have the types of the WIT package.
    #[error(
        "its interface does not agree with the WIT package `nle:plugin`: {0}. Build the plugin \
         again with the WIT files of its API version."
    )]
    Interface(String),
    /// The component does not start.
    #[error(
        "its component does not start: it {failure}{}{}",
        log_end(.log),
        .failure.load_step()
    )]
    Start {
        /// The cause.
        #[source]
        failure: CallFailure,
        /// Each line that the start code wrote, with the oldest line first.
        log: Vec<LogLine>,
    },
}

/// The last lines of `log`, for the text of a load error. A text that is not
/// empty starts with one space.
fn log_end(log: &[LogLine]) -> String {
    if log.is_empty() {
        return String::new();
    }
    let first = log.len().saturating_sub(SHOWN_LOG_LINES);
    let lines: Vec<String> = log.iter().skip(first).map(shown_line).collect();
    format!(" The last lines of its log are: {}.", lines.join(", "))
}

/// A log line in backticks, with its tabs.
fn shown_line(line: &LogLine) -> String {
    format!("`{}`", shown_text(&line.text, SHOWN_LINE_CHARS, '\t'))
}

/// The first `limit` characters of `text`, and `…` when more come after them.
/// The plugin wrote the text, thus no control character other than `kept`
/// reaches a terminal or a window.
fn shown_text(text: &str, limit: usize, kept: char) -> String {
    let mut characters = text.chars();
    let mut shown: String = characters
        .by_ref()
        .take(limit)
        .map(|character| visible(character, kept))
        .collect();
    if characters.next().is_some() {
        shown.push('…');
    }
    shown
}

/// The reason why the editor does not load a plugin folder.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The manifest breaks a rule.
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    /// The component does not load.
    #[error("the plugin `{plugin}` {version} does not load: {problem}")]
    Plugin {
        /// The name of the plugin.
        plugin: PluginName,
        /// The version of the plugin.
        version: semver::Version,
        /// The cause.
        problem: Box<LoadProblem>,
    },
}

impl LoadError {
    /// Whether the same files can load at a later time. This is true when the
    /// cause of the error is not in the files, for example a time limit on a
    /// busy machine.
    #[must_use]
    pub fn can_go_away(&self) -> bool {
        match self {
            Self::Manifest(_) => false,
            Self::Plugin { problem, .. } => match problem.as_ref() {
                LoadProblem::Read { .. } => true,
                LoadProblem::Start { failure, .. } => match failure {
                    CallFailure::Deadline { .. }
                    | CallFailure::Thread(_)
                    | CallFailure::HostPanic => true,
                    CallFailure::Answer(_)
                    | CallFailure::Trap(_)
                    | CallFailure::Fuel { .. }
                    | CallFailure::Memory { .. }
                    | CallFailure::Data { .. }
                    | CallFailure::Exit
                    | CallFailure::Runtime(_) => false,
                },
                LoadProblem::Component { .. }
                | LoadProblem::NoExport { .. }
                | LoadProblem::ApiVersion { .. }
                | LoadProblem::Import(_)
                | LoadProblem::Interface(_) => false,
            },
        }
    }
}

/// The reason why the host of the plugins does not start.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    /// The cache of compiled code is not usable.
    #[error(
        "cannot use {} for the cache of compiled plugins: {reason}. Make sure that you can write \
         to this directory.",
        directory.display()
    )]
    Cache {
        /// The directory of the cache.
        directory: PathBuf,
        /// The error of the runtime.
        reason: String,
    },
    /// The WASM runtime does not start.
    #[error(
        "the WASM runtime does not start: {0}. This is a bug in the editor, or the runtime does \
         not know this machine. Its cause needs a debug session. No fix is known."
    )]
    Runtime(String),
}
