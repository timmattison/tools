//! The export of an edited project: the stages of an export, its settings, and
//! the write of each kind of file. `beta` writes a web page. The editor writes a
//! recording file itself, and it draws a video in its own process.

use std::fmt;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use self::video::Video;
use crate::commands::{run_beta, run_blocking, save_recording_to, web_export_args, Machine};
use crate::error::NleError;
use crate::renderers::PreparedRenderers;
use crate::types::{ExportOptions, Recording};

pub(crate) mod video;

/// A stage of an export, for a progress display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportProgress {
    /// The editor gets the render of the project as one recording. The doc of
    /// `Editor::export` states when it uses the render that the editor keeps,
    /// and when it renders a copy of the project.
    Rendering,
    /// The rendered recording goes to its file. For a web page, `beta` runs. For a
    /// video, FFmpeg got no frame yet.
    Writing,
    /// FFmpeg got `done` of `total` frames of a video.
    Frames {
        /// The number of frames that FFmpeg got.
        done: u64,
        /// The number of frames in the video.
        total: u64,
        /// The part of the frames that FFmpeg got, in percent. It is 100 only
        /// when FFmpeg got each frame.
        percent: u8,
    },
}

/// A theme of a web page or a video. `beta export` has the same themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// The colors that `beta` and the video use with no other choice.
    #[default]
    Auto,
    /// The Dracula colors.
    Dracula,
    /// The Monokai colors.
    Monokai,
    /// The dark Solarized colors.
    SolarizedDark,
    /// The light Solarized colors.
    SolarizedLight,
}

impl Theme {
    /// Each theme, in the order of a menu.
    pub const ALL: [Theme; 5] = [
        Theme::Auto,
        Theme::Dracula,
        Theme::Monokai,
        Theme::SolarizedDark,
        Theme::SolarizedLight,
    ];

    /// The name that `beta --theme` takes.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dracula => "dracula",
            Self::Monokai => "monokai",
            Self::SolarizedDark => "solarized-dark",
            Self::SolarizedLight => "solarized-light",
        }
    }
}

impl FromStr for Theme {
    type Err = NleError;

    /// Read a theme from the name that `beta --theme` takes.
    ///
    /// # Errors
    /// Returns `NleError::ExportError` for any other text.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|theme| theme.as_str() == text)
            .ok_or_else(|| {
                NleError::ExportError(format!(
                    "the theme \"{text}\" is not one of auto, dracula, monokai, solarized-dark, solarized-light"
                ))
            })
    }
}

/// A video size in pixels. Both numbers are above zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    width: NonZeroU32,
    height: NonZeroU32,
}

impl FromStr for Resolution {
    type Err = NleError;

    /// Read `WIDTHxHEIGHT`, with a lowercase `x`, whole numbers above zero,
    /// and no spaces.
    ///
    /// # Errors
    /// Returns `NleError::ExportError` for any other text.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let parse_error = || {
            NleError::ExportError(format!(
                "the resolution \"{text}\" is not WIDTHxHEIGHT, for example 1920x1080"
            ))
        };
        let (width, height) = text.split_once('x').ok_or_else(parse_error)?;
        Ok(Self {
            width: parse_dimension(width).ok_or_else(parse_error)?,
            height: parse_dimension(height).ok_or_else(parse_error)?,
        })
    }
}

/// Read one side of a resolution: digits only, and above zero.
fn parse_dimension(text: &str) -> Option<NonZeroU32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl From<Resolution> for termvideo::Resolution {
    fn from(size: Resolution) -> Self {
        Self {
            width: size.width.get(),
            height: size.height.get(),
        }
    }
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

/// What an export writes.
#[derive(Debug, Clone, PartialEq)]
pub enum ExportTarget {
    /// A `beta` recording file. The name ends in `.json` or `.json.gz`.
    /// `compress: None` follows the `.gz` ending.
    Recording {
        /// Whether to gzip the file.
        compress: Option<bool>,
    },
    /// A web page with a player, through `beta export web`. The name ends in
    /// `.html`.
    Web {
        /// The colors of the page.
        theme: Theme,
        /// Whether `beta` compresses the recording in the page.
        compress: bool,
    },
    /// A video that the editor draws and FFmpeg encodes. The name ends in `.mp4`
    /// or `.gif`, and the ending gives the encoder.
    Video {
        /// The colors of the video.
        theme: Theme,
        /// The frame rate. `None` gives the default of `beta export video`.
        fps: Option<NonZeroU32>,
        /// The size of the video. `None` gives the size of the recording.
        resolution: Option<Resolution>,
        /// Whether FFmpeg makes a small file for the web, with a loss of quality.
        optimize_web: bool,
    },
}

impl ExportTarget {
    /// Whether the renderers of a project draw on this export. Only a video has
    /// frames.
    #[must_use]
    pub fn takes_renderers(&self) -> bool {
        matches!(self, Self::Video { .. })
    }

    /// The theme that the export draws the terminal in. A recording file has no
    /// theme, because the viewer picks it.
    #[must_use]
    pub fn theme(&self) -> Option<Theme> {
        match self {
            Self::Recording { .. } => None,
            Self::Web { theme, .. } | Self::Video { theme, .. } => Some(*theme),
        }
    }
}

/// One export: where it goes and what it writes.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRequest {
    /// The file to write.
    pub output_path: PathBuf,
    /// What to write.
    pub target: ExportTarget,
}

/// Write the rendered `recording` as `request` asks, and report each stage
/// through `progress`. The `renderers` draw on each frame of a video. A recording
/// file and a web page have no frame, thus they ignore the renderers.
///
/// The output path goes to `beta` and to the writer of a recording as text.
/// Thus an output path that is not valid UTF-8 is refused before the first
/// stage. `beta` gets the file at the end of a link as text too, thus a web
/// page whose link ends at such a path is refused before the first stage.
///
/// # Errors
/// Returns `NleError::ExportError` when the output path is not valid UTF-8,
/// `NleError::SaveError` when a recording file is refused or cannot be
/// written, and `NleError::ExportError` when the output path of a web page
/// or a video is refused, when the work file cannot be written, when `beta`
/// or FFmpeg cannot start, or when it fails. A renderer that fails gives
/// `NleError::RenderError`, and a panic in the work gives `NleError::TaskError`.
pub async fn export_recording(
    recording: Arc<Recording>,
    renderers: PreparedRenderers,
    request: ExportRequest,
    progress: impl FnMut(ExportProgress) + Send + 'static,
) -> Result<PathBuf, NleError> {
    let machine = Machine::of_the_user();
    export_recording_with(recording, renderers, request, progress, machine).await
}

/// The name of the work file that holds the rendered recording for `beta`.
const WORK_FILE_NAME: &str = "render.json";

/// `export_recording` on `machine`, so that a test finds a `beta` and an FFmpeg of
/// its own.
pub(crate) async fn export_recording_with(
    recording: Arc<Recording>,
    renderers: PreparedRenderers,
    request: ExportRequest,
    progress: impl FnMut(ExportProgress) + Send + 'static,
    machine: Machine,
) -> Result<PathBuf, NleError> {
    let output = output_path_text(&request.output_path)?.to_owned();
    match request.target {
        ExportTarget::Recording { compress } => {
            write_recording_file(recording, output, compress, progress).await?;
        }
        ExportTarget::Web { theme, compress } => {
            write_web_page(recording, output, theme, compress, progress, machine).await?;
        }
        ExportTarget::Video {
            theme,
            fps,
            resolution,
            optimize_web,
        } => {
            let video = Video {
                output,
                theme,
                fps,
                resolution,
                optimize_web,
            };
            video::export(recording, renderers, video, machine, progress).await?;
        }
    }
    Ok(request.output_path)
}

/// Write `recording` to `output_path` as a web page through `beta export web`, and
/// report the `Writing` stage.
async fn write_web_page(
    recording: Arc<Recording>,
    output_path: String,
    theme: Theme,
    compress: bool,
    mut progress: impl FnMut(ExportProgress),
    machine: Machine,
) -> Result<(), NleError> {
    let work_dir = run_blocking(|| {
        tempfile::tempdir()
            .map_err(|e| NleError::ExportError(format!("Failed to make a work directory: {e}")))
    })
    .await?;
    let input = work_dir.path().join(WORK_FILE_NAME);
    let work_file = input.clone();
    run_blocking(move || {
        recording.save(&work_file, false).map_err(|e| {
            NleError::ExportError(format!("Failed to write the work file for beta: {e}"))
        })
    })
    .await?;
    let args = web_export_args(&ExportOptions {
        input_path: input.to_string_lossy().into_owned(),
        output_path: output_path.clone(),
        theme: Some(theme.as_str().to_string()),
        compress: Some(compress),
    })?;

    progress(ExportProgress::Writing);
    run_beta(&args, &output_path, machine.var).await?;
    // The work directory goes away here, and also when `?` returns early.
    drop(work_dir);
    Ok(())
}

/// Write `recording` to `output_path` as a recording file, and report the
/// `Writing` stage. `compress: None` follows the `.gz` ending.
async fn write_recording_file(
    recording: Arc<Recording>,
    output_path: String,
    compress: Option<bool>,
    mut progress: impl FnMut(ExportProgress),
) -> Result<(), NleError> {
    progress(ExportProgress::Writing);
    run_blocking(move || save_recording_to(&output_path, &recording, compress)).await
}

/// The text of the output path `path`. `beta` and the writer of a recording
/// take a path as text, and a lossy conversion writes a file with a different
/// name.
///
/// # Errors
/// Returns `NleError::ExportError` when `path` is not valid UTF-8.
pub(crate) fn output_path_text(path: &Path) -> Result<&str, NleError> {
    path.to_str().ok_or_else(|| {
        NleError::ExportError(format!(
            "the output path {} is not valid UTF-8",
            path.display()
        ))
    })
}

#[cfg(test)]
pub(crate) mod tests;
