//! The run of the command `sculta`, which makes the model from the script.
//!
//! Sculta has the license GPL-3.0, and this crate has the license MIT. Thus
//! `sculta` is a separate program, and this crate has no dependency on it.

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use tempfile::NamedTempFile;

use crate::skyline::script::SCULTA_VERSION;

/// The start of the name of the file that holds the script during a run.
const SCRIPT_PREFIX: &str = "ccviz-skyline-";
/// The end of that name.
const SCRIPT_SUFFIX: &str = ".sculta";
/// The extension of an image.
const IMAGE_EXTENSION: &str = "png";
/// The most lines of the standard error of `sculta` in a message.
const MESSAGE_LINES: usize = 10;

/// `sculta` made no model. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The script cannot be written for `sculta`.
    #[error(
        "cannot write the script of the model to a temporary file: {0}. Set TMPDIR to a directory \
         that you can write to, or write only the script with --script-only."
    )]
    Script(io::Error),
    /// The command cannot be started.
    #[error(
        "cannot start {}: {source}. To install Sculta {SCULTA_VERSION}, run `{}`. If it is \
         installed, give its path with --sculta <PATH>. To write only the script of the model, \
         use --script-only.",
        command.display(),
        install_command()
    )]
    Start {
        /// The command that the user gave.
        command: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The command stopped with a status that is not 0.
    #[error(
        "{} stopped with {status}:\n{message}\nThe script of the model stays in {}. To see the \
         full message, run this command:\n{command_line}",
        command.display(),
        script.display()
    )]
    Failed {
        /// The command that the user gave.
        command: PathBuf,
        /// How the command stopped.
        status: ExitStatus,
        /// The first lines of its standard error.
        message: String,
        /// The script, which stays there.
        script: PathBuf,
        /// The command with its arguments, for a shell.
        command_line: String,
    },
}

/// The command that installs the version of Sculta that the script is written
/// for.
#[must_use]
pub fn install_command() -> String {
    format!("npm install --global sculta-3d@{SCULTA_VERSION}")
}

/// Starts `command`, which makes each file of `outputs` from the text `script`.
/// The extension of a file selects its format.
///
/// The script is in a temporary file. The file stays there when `command`
/// fails, thus the user can look at it.
///
/// # Errors
///
/// Returns an [`EngineError`] when `command` does not start or does not pass.
pub fn make_model(command: &Path, script: &str, outputs: &[PathBuf]) -> Result<(), EngineError> {
    let mut file = write_script(script).map_err(EngineError::Script)?;
    let arguments = arguments(outputs, file.path());
    let output = childenv::command(command)
        .args(&arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| EngineError::Start {
            command: command.to_path_buf(),
            source,
        })?;
    if output.status.success() {
        return Ok(());
    }
    file.disable_cleanup(true);
    Err(EngineError::Failed {
        command: command.to_path_buf(),
        status: output.status,
        message: first_lines(&output.stderr),
        script: file.path().to_path_buf(),
        command_line: command_line(command, &arguments),
    })
}

/// Writes the script to a new temporary file. The drop of the file deletes it.
fn write_script(script: &str) -> io::Result<NamedTempFile> {
    let mut file = tempfile::Builder::new()
        .prefix(SCRIPT_PREFIX)
        .suffix(SCRIPT_SUFFIX)
        .tempfile()?;
    file.write_all(script.as_bytes())?;
    Ok(file)
}

/// The arguments of `sculta` that make `outputs` from the file `script`.
fn arguments(outputs: &[PathBuf], script: &Path) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = vec!["eval".into(), "--strict".into()];
    let mut has_render = false;
    for output in outputs {
        let is_image = output
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(IMAGE_EXTENSION));
        // sculta keeps only the last --render. --out takes an image too.
        let is_render = is_image && !has_render;
        has_render |= is_render;
        arguments.push(if is_render { "--render" } else { "--out" }.into());
        // sculta reads a value that starts with two hyphens as an option. The
        // join does not change an absolute path.
        arguments.push(Path::new(".").join(output).into());
    }
    arguments.push(script.into());
    arguments
}

/// The first lines of the standard error of `sculta`.
fn first_lines(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.trim().lines().take(MESSAGE_LINES).collect();
    if lines.is_empty() {
        return "(it wrote no message)".to_owned();
    }
    lines.join("\n")
}

/// The command and its arguments as one line for a shell.
fn command_line(command: &Path, arguments: &[OsString]) -> String {
    let words = std::iter::once(command.as_os_str()).chain(arguments.iter().map(|word| &**word));
    let words: Vec<String> = words
        .map(|word| shellquote::shell_quote(&word.to_string_lossy()))
        .collect();
    words.join(" ")
}
