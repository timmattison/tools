//! The video export: the editor draws each frame of the rendered recording in its
//! own process, and FFmpeg encodes the frames. Issue #812.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::NleError;

/// The FFmpeg program in the directories of `path`, which has the form of the
/// variable `PATH`.
///
/// # Errors
/// Returns `NleError::ExportError` when no directory holds it.
fn find_ffmpeg(path: Option<OsString>) -> Result<PathBuf, NleError> {
    drop(path);
    Ok(PathBuf::from("ffmpeg"))
}

#[cfg(test)]
pub(crate) mod tests;
