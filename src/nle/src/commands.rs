use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::NleError;
use crate::export::output_path_text;
use crate::types::{ExportOptions, LoadedRecording, Recording, RecordingMetadata};

/// Run blocking file work on the blocking pool of the tokio runtime that the
/// caller runs on (dioxus-desktop starts a multi-thread tokio runtime), so that
/// the work does not hold a worker of that runtime.
/// A panic in the work becomes `NleError::TaskError`.
pub(crate) async fn run_blocking<T, F>(work: F) -> Result<T, NleError>
where
    F: FnOnce() -> Result<T, NleError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| NleError::TaskError(e.to_string()))?
}

/// Canonicalize a path and verify it exists, returning the resolved path.
fn validate_path(path: &str) -> Result<PathBuf, NleError> {
    let file_path = PathBuf::from(path);
    if !file_path.exists() {
        return Err(NleError::FileNotFound(path.to_string()));
    }
    file_path
        .canonicalize()
        .map_err(|e| NleError::LoadError(format!("Failed to resolve path {path}: {e}")))
}

/// Load a recording from a file path, returning both the recording and its metadata.
///
/// # Errors
/// Returns `NleError::FileNotFound` when the path does not exist, and the
/// error of `Recording::load` when the file cannot be loaded. A panic in the
/// work becomes `NleError::TaskError`.
pub async fn load_recording(path: String) -> Result<LoadedRecording, NleError> {
    run_blocking(move || load_recording_from(&path)).await
}

/// Load the recording at `path` and pair it with its metadata.
/// The metadata holds the canonical path of the file.
fn load_recording_from(path: &str) -> Result<LoadedRecording, NleError> {
    let file_path = validate_path(path)?;
    let recording = Recording::load(&file_path)?;
    let display_path = file_path.to_string_lossy();
    let metadata = recording.metadata(&display_path);
    Ok(LoadedRecording {
        recording,
        metadata,
    })
}

/// File name endings that a saved recording may have.
const RECORDING_ENDINGS: &[&str] = &[".json", ".json.gz"];
/// File name endings that a video export may have.
pub(crate) const VIDEO_ENDINGS: &[&str] = &[".mp4", ".gif"];
/// File name endings that a web export may have.
const WEB_ENDINGS: &[&str] = &[".html"];
/// The file name ending of a gzip recording.
const GZIP_ENDINGS: &[&str] = &[".gz"];

/// Return the longest of `endings` that `name`, in lowercase, ends with, or
/// `None` when it ends with none of them. Each ending in `endings` must be
/// lowercase.
fn matching_ending<'a>(name: &str, endings: &[&'a str]) -> Option<&'a str> {
    let lowercase_name = name.to_lowercase();
    endings
        .iter()
        .copied()
        .filter(|ending| lowercase_name.ends_with(ending))
        .max_by_key(|ending| ending.len())
}

/// Return true when `name`, in lowercase, ends with one of `endings`.
/// Each ending in `endings` must be lowercase.
fn has_ending(name: &str, endings: &[&str]) -> bool {
    matching_ending(name, endings).is_some()
}

/// The longest chain of symbolic links that `follow_links` accepts.
const MAX_LINKS: usize = 40;

/// Follow the chain of symbolic links that starts at `path`. Return the end of
/// the chain. A relative target resolves against the directory of the link.
/// A link to a file that does not exist ends at that missing file. It refuses a
/// chain of more than `MAX_LINKS` links, so a loop ends. Each error goes
/// through `to_error`.
fn follow_links(path: &Path, to_error: fn(String) -> NleError) -> Result<PathBuf, NleError> {
    let mut current = path.to_path_buf();
    for _ in 0..=MAX_LINKS {
        let is_link = std::fs::symlink_metadata(&current)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false);
        if !is_link {
            return Ok(current);
        }
        let target = std::fs::read_link(&current).map_err(|e| {
            to_error(format!(
                "Failed to read the symbolic link {}: {e}",
                current.display()
            ))
        })?;
        current = match current.parent() {
            Some(parent) => parent.join(target),
            None => target,
        };
    }
    Err(to_error(format!(
        "Refusing to write {}: more than {MAX_LINKS} symbolic links",
        path.display()
    )))
}

/// Resolve an output path that nle writes, or that it asks `beta` to write.
///
/// It refuses a path whose file name, in lowercase, does not end with one of
/// `endings`. It refuses a path with no file name. Then it follows the chain of
/// symbolic links that starts at the path, so the write changes the file at the
/// end of the chain and keeps each link. That file must end with the same one
/// of `endings` as the path, so a link to a file of another format is refused.
/// A link to a file that does not exist ends at that file, and the write creates
/// it. A chain of more than `MAX_LINKS` links is refused. It refuses an end of
/// the chain with no parent directory, or whose parent directory does not
/// exist. Otherwise it returns the canonical parent directory joined with the
/// file name. It does not confine the path: a `..` or a symbolic link in the
/// parent resolves to wherever it points. Each error goes through `to_error`.
pub(crate) fn resolve_output_path(
    path: &str,
    endings: &[&str],
    to_error: fn(String) -> NleError,
) -> Result<PathBuf, NleError> {
    let file_path = PathBuf::from(path);
    let file_name = file_path
        .file_name()
        .ok_or_else(|| to_error(format!("Invalid path (no filename): {path}")))?;
    let ending = matching_ending(&file_name.to_string_lossy(), endings).ok_or_else(|| {
        to_error(format!(
            "Refusing to write {path}: the file name must end in one of {}",
            endings.join(", ")
        ))
    })?;
    let file_path = follow_links(&file_path, to_error)?;
    let file_name = file_path
        .file_name()
        .ok_or_else(|| to_error(format!("Invalid path (no filename): {path}")))?
        .to_os_string();
    if !has_ending(&file_name.to_string_lossy(), &[ending]) {
        return Err(to_error(format!(
            "Refusing to write {path}: it links to {}, and the file name must end in {ending}",
            file_path.display()
        )));
    }
    let parent = file_path
        .parent()
        .ok_or_else(|| to_error(format!("Invalid path (no parent directory): {path}")))?;
    if !parent.exists() {
        return Err(to_error(format!(
            "Parent directory does not exist: {}",
            parent.display()
        )));
    }
    let canonical_parent = parent.canonicalize().map_err(|e| {
        to_error(format!(
            "Failed to resolve parent directory {}: {e}",
            parent.display()
        ))
    })?;
    Ok(canonical_parent.join(file_name))
}

/// Save `recording` to `path`. It refuses a file name that does not end in
/// `.json` or `.json.gz` in any case, and a parent directory that does not
/// exist. If `path` is a symbolic link, it writes the file at the end of the
/// link and keeps the link. That file must have the same ending as `path`. An
/// absent `compress` falls back to the `.gz` suffix of the file name, in any
/// case.
pub(crate) fn save_recording_to(
    path: &str,
    recording: &Recording,
    compress: Option<bool>,
) -> Result<(), NleError> {
    let canonical_path = resolve_output_path(path, RECORDING_ENDINGS, NleError::SaveError)?;
    let should_compress =
        compress.unwrap_or_else(|| has_ending(&canonical_path.to_string_lossy(), GZIP_ENDINGS));
    recording.save(&canonical_path, should_compress)
}

/// List recordings in a directory, returning metadata for each.
/// Only considers files ending in `.json` or `.json.gz`, in any case.
///
/// # Errors
/// Returns `NleError::FileNotFound` when `directory` is not a directory, and
/// `NleError::LoadError` when it cannot be read. A panic in the work becomes
/// `NleError::TaskError`.
pub async fn list_recordings(directory: String) -> Result<Vec<RecordingMetadata>, NleError> {
    run_blocking(move || list_recordings_in(&directory)).await
}

/// Read the metadata of each loadable file in `directory` whose name ends in
/// `.json` or `.json.gz`, in any case.
/// The order of the result is not defined.
fn list_recordings_in(directory: &str) -> Result<Vec<RecordingMetadata>, NleError> {
    let dir_path = PathBuf::from(directory);
    if !dir_path.is_dir() {
        return Err(NleError::FileNotFound(format!(
            "Directory not found: {directory}"
        )));
    }

    let mut recordings = Vec::new();

    let entries = std::fs::read_dir(&dir_path)
        .map_err(|e| NleError::LoadError(format!("Failed to read directory: {e}")))?;

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                eprintln!(
                    "Warning: failed to read directory entry in {}: {e}",
                    dir_path.display()
                );
                continue;
            }
        };
        let path = entry.path();
        let filename = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
        if has_ending(filename, RECORDING_ENDINGS) {
            if let Ok(recording) = Recording::load(&path) {
                recordings.push(recording.metadata(&path.to_string_lossy()));
            }
        }
    }

    Ok(recordings)
}

/// Validate that an export input path exists and return a canonicalized version.
fn validate_export_input(input_path: &str) -> Result<PathBuf, NleError> {
    validate_path(input_path).map_err(|e| match e {
        NleError::FileNotFound(_) => {
            NleError::FileNotFound(format!("Export input file not found: {input_path}"))
        }
        NleError::LoadError(msg) => NleError::ExportError(msg),
        other => other,
    })
}

/// Build the full `beta` argument list for a web export: the subcommand, the
/// canonical input path, the resolved output path, and the options.
///
/// It fails if the input file is missing, or the output file name, or the file
/// that it links to, does not end in `.html`, or the resolved output path is not
/// valid UTF-8, or the output directory does not exist. If the output path is a
/// symbolic link, `beta` gets the file at the end of the link. `beta` takes the
/// resolved output path as text, thus that path must be valid UTF-8.
pub(crate) fn web_export_args(options: &ExportOptions) -> Result<Vec<String>, NleError> {
    let input = validate_export_input(&options.input_path)?;
    let output = resolve_output_path(&options.output_path, WEB_ENDINGS, NleError::ExportError)?;
    let mut args = vec![
        "export".to_string(),
        "web".to_string(),
        input.to_string_lossy().to_string(),
        "--output".to_string(),
        output_path_text(&output)?.to_owned(),
    ];
    if let Some(theme) = &options.theme {
        args.push("--theme".to_string());
        args.push(theme.clone());
    }
    if options.compress.unwrap_or(false) {
        args.push("--compress".to_string());
    }
    Ok(args)
}

/// What an export takes from the machine that it runs on. A test gives a value of
/// its own, thus it does not depend on the programs and the fonts of the machine.
pub(crate) struct Machine {
    /// The variables of the environment.
    pub(crate) var: Box<dyn Fn(&'static str) -> Option<OsString> + Send + Sync>,
    /// The font file of the text of a video. `None` takes the fonts of the system.
    pub(crate) font: Option<PathBuf>,
}

impl Machine {
    /// The machine of the user: the environment of this process, and the fonts
    /// of the system.
    pub(crate) fn of_the_user() -> Self {
        Self::with_vars(std::env::var_os)
    }

    /// A machine with the variables of the environment from `var`, and the fonts
    /// of the system.
    pub(crate) fn with_vars(
        var: impl Fn(&'static str) -> Option<OsString> + Send + Sync + 'static,
    ) -> Self {
        Self {
            var: Box::new(var),
            font: None,
        }
    }
}

/// Directories where Homebrew puts binaries such as `ffmpeg`, which a video
/// export runs. A macOS app that starts from Finder or the Dock does not have
/// them on its PATH.
const HOMEBREW_BIN_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// The environment variable that lists the directories where a program is
/// found.
const PATH_VAR: &str = "PATH";

/// Build the PATH where an export finds `beta` and `ffmpeg`, from the variables
/// that `var` gives (`std::env::var_os` in the app): each entry of `PATH` in its
/// order, then `$CARGO_HOME/bin`, `$HOME/.cargo/bin`, and `HOMEBREW_BIN_DIRS`.
/// It adds no directory that is already an entry. When `std::env::join_paths`
/// fails, it returns the `PATH` of `var` with no change.
pub(crate) fn program_path(var: impl Fn(&'static str) -> Option<OsString>) -> Option<OsString> {
    let mut entries: Vec<PathBuf> = var(PATH_VAR)
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let extras = var("CARGO_HOME")
        .map(|dir| PathBuf::from(dir).join("bin"))
        .into_iter()
        .chain(var("HOME").map(|dir| PathBuf::from(dir).join(".cargo").join("bin")))
        .chain(HOMEBREW_BIN_DIRS.iter().map(PathBuf::from));
    for extra in extras {
        if !entries.contains(&extra) {
            entries.push(extra);
        }
    }
    std::env::join_paths(entries).ok().or_else(|| var(PATH_VAR))
}

/// Build the `beta` command with `args`. Its PATH is the one that `program_path`
/// builds from `var`. When `program_path` gives `None`, the command keeps the PATH
/// of the app. The command sheds the inherited `GIT_`
/// variables, because `childenv::command` builds it. The child gets `/dev/null`
/// as its stdin, so it never reads the terminal of the app.
fn beta_command(
    args: &[String],
    var: impl Fn(&'static str) -> Option<OsString>,
) -> std::process::Command {
    let mut command = childenv::command("beta");
    command.args(args);
    command.stdin(std::process::Stdio::null());
    if let Some(path) = program_path(var) {
        command.env(PATH_VAR, path);
    }
    command
}

/// The exit status of `beta` when it refuses its command line. `clap` sets it.
const BETA_USAGE_ERROR: i32 = 2;

/// Run the `beta` CLI with `args` as a child process.
/// Returns `output_path` when `beta` succeeds. When `beta` fails, the error
/// holds its stderr. When `beta` refuses its command line, the last line of the
/// error is the command that installs the newest `beta`.
///
/// The stderr is read in full while `beta` runs, so a full pipe never stops
/// `beta`. The child is killed when the future is dropped.
pub(crate) async fn run_beta(
    args: &[String],
    output_path: &str,
    var: impl Fn(&'static str) -> Option<OsString>,
) -> Result<String, NleError> {
    let output = tokio::process::Command::from(beta_command(args, var))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            NleError::ExportError(format!(
                "Failed to run beta CLI (is it on PATH or in ~/.cargo/bin?): {e}"
            ))
        })?
        .wait_with_output()
        .await
        .map_err(|e| NleError::ExportError(format!("Failed to wait for beta: {e}")))?;

    if output.status.success() {
        return Ok(output_path.to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The editor writes each option itself, thus the user cannot cause this.
    let next_step = if output.status.code() == Some(BETA_USAGE_ERROR) {
        "\nThe installed beta refused an option of this editor, thus it is a different \
         version. To install the newest one, run:\n\
         cargo install --git https://github.com/timmattison/tools beta"
    } else {
        ""
    };
    Err(NleError::ExportError(format!(
        "beta export failed: {stderr}{next_step}"
    )))
}

/// Export a recording to web (HTML) format by shelling out to the beta CLI.
///
/// # Errors
/// Returns `NleError::FileNotFound` when the input is missing, and
/// `NleError::ExportError` when the output path is refused, `beta` cannot start,
/// or `beta` fails.
pub async fn export_web(options: ExportOptions) -> Result<String, NleError> {
    let args = web_export_args(&options)?;
    run_beta(&args, &options.output_path, std::env::var_os).await
}

#[cfg(test)]
pub(crate) mod tests;
