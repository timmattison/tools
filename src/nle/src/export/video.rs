//! The video export: the editor draws each frame of the rendered recording in its
//! own process, and FFmpeg encodes the frames. Issue #812.
//!
//! The crate `termvideo` draws the frames, and `beta export video` uses it too.
//! Thus a video of the editor and a video of `beta` look the same.

use std::ffi::OsString;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use termstate::TerminalTheme;
use termvideo::{annotation as video_annotation, Frame, Progress};

use super::{ExportProgress, Resolution, Theme};
use crate::annotation::{Annotation, AnnotationPosition, AnnotationTransition};
use crate::commands::{program_path, resolve_output_path, run_blocking, Machine, VIDEO_ENDINGS};
use crate::error::NleError;
use crate::output_file::{CompleteError, OutputFile};
use crate::renderers::PreparedRenderers;
use crate::types::{Event, EventType, Recording};

/// The frame rate of a video whose request names none. `beta export video` has
/// the same default.
const DEFAULT_FPS: u32 = 60;

/// The number of frames from one report of a frame to the next one.
const FRAMES_PER_REPORT: u64 = 30;

/// The name of the FFmpeg program.
const FFMPEG: &str = "ffmpeg";

/// How a video looks, and where it goes.
pub(super) struct Video {
    /// The output path, as the user picked it.
    pub(super) output: String,
    /// The colors of the terminal.
    pub(super) theme: Theme,
    /// The frame rate. `None` gives [`DEFAULT_FPS`].
    pub(super) fps: Option<NonZeroU32>,
    /// The size of a frame. `None` gives the size of the recording.
    pub(super) resolution: Option<Resolution>,
    /// Whether FFmpeg makes a small file, with a loss of quality.
    pub(super) optimize_web: bool,
}

/// Tells an export to stop when its future goes away. A thread of the blocking
/// pool does not end with the future that waits for it.
#[derive(Default)]
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Draws `recording` as `video` asks, gives each frame to the `renderers`, and
/// reports each stage through `progress`.
///
/// The work runs on the blocking pool. When the future is dropped, the export
/// stops before the next frame, and it stops FFmpeg. FFmpeg writes to a temp
/// file, thus the output path only gets a complete video. If the process ends
/// first, FFmpeg can complete a shorter video, but only in the temp file, which
/// then stays in the folder.
///
/// # Errors
/// Returns `NleError::ExportError` when the output path is refused, when the
/// machine has no FFmpeg, or when the export fails. A renderer that fails gives
/// `NleError::RenderError`, and a panic in the work gives `NleError::TaskError`.
pub(super) async fn export(
    recording: Arc<Recording>,
    renderers: PreparedRenderers,
    video: Video,
    machine: Machine,
    mut progress: impl FnMut(ExportProgress) + Send + 'static,
) -> Result<(), NleError> {
    let stop = StopOnDrop::default();
    let stopped = Arc::clone(&stop.0);
    run_blocking(move || {
        write(
            &recording,
            &renderers,
            &video,
            &machine,
            &mut progress,
            &stopped,
        )
    })
    .await
}

/// Does the work of [`export`] on this thread, until `stopped` is true.
fn write(
    recording: &Recording,
    renderers: &PreparedRenderers,
    video: &Video,
    machine: &Machine,
    progress: &mut dyn FnMut(ExportProgress),
    stopped: &AtomicBool,
) -> Result<(), NleError> {
    let output = resolve_output_path(&video.output, VIDEO_ENDINGS, NleError::ExportError)?;
    let ffmpeg = find_ffmpeg(program_path(&machine.var))?;
    // FFmpeg picks the container from the ending, thus the temp file has it too.
    let ending = output
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let file = OutputFile::create(&output, &ending).map_err(|e| {
        NleError::ExportError(format!(
            "Failed to create temp file for {}: {e}",
            output.display()
        ))
    })?;
    progress(ExportProgress::Writing);

    let events: Vec<_> = recording.events.iter().map(video_event).collect();
    let input: Vec<_> = recording
        .events
        .iter()
        .filter(|event| event.event_type == EventType::Input)
        .cloned()
        .collect();
    let chapters: Vec<_> = recording
        .chapters
        .iter()
        .map(|chapter| termvideo::Chapter {
            time: chapter.time,
            label: chapter.label.clone(),
        })
        .collect();
    let annotations: Vec<_> = recording.annotations.iter().map(video_note).collect();
    let source = termvideo::Source {
        columns: recording.width,
        rows: recording.height,
        duration: recording.duration,
        events: &events,
        chapters: &chapters,
        annotations: &annotations,
    };
    let settings = termvideo::Settings {
        output: file.path(),
        fps: video.fps.map_or(DEFAULT_FPS, NonZeroU32::get),
        resolution: video.resolution.map(Into::into),
        theme: TerminalTheme::from_name(video.theme.as_str()),
        optimize_web: video.optimize_web,
        font: machine.font.as_deref(),
        ffmpeg: &ffmpeg,
    };
    let mut report = |step| {
        if let Progress::Frame { done, total } = step {
            if let Some(frames) = frame_report(done, total) {
                progress(frames);
            }
        }
    };
    let mut hook = |frame: Frame<'_>| {
        if stopped.load(Ordering::Relaxed) {
            // Nobody reads this error, because the future is gone.
            return Err(NleError::ExportError("the editor stopped the export".to_owned()).into());
        }
        Ok(renderers.draw(frame, &input)?)
    };
    termvideo::export_video(&source, &settings, &mut report, Some(&mut hook)).map_err(|error| {
        error
            .downcast()
            .unwrap_or_else(|error| NleError::ExportError(format!("{error:#}")))
    })?;
    file.complete().map_err(|error| {
        NleError::ExportError(match error {
            CompleteError::Permissions(e) => {
                format!("Failed to copy permissions to {}: {e}", output.display())
            }
            CompleteError::Replace(e) => {
                format!("Failed to replace file {}: {e}", output.display())
            }
        })
    })
}

/// The report that FFmpeg got `done` of `total` frames, or `None` for a frame
/// that gives no report. The last frame gives one, because the progress bar must
/// get to its end. `percent` is rounded down, thus it is 100 only at the end.
fn frame_report(done: usize, total: usize) -> Option<ExportProgress> {
    let (done, total) = (u64::try_from(done).ok()?, u64::try_from(total).ok()?);
    let percent = done.saturating_mul(100).checked_div(total)?;
    (done % FRAMES_PER_REPORT == 1 || done == total).then_some(ExportProgress::Frames {
        done,
        total,
        percent: u8::try_from(percent).unwrap_or(100),
    })
}

/// The FFmpeg program in the directories of `path`, which has the form of the
/// variable `PATH`.
///
/// # Errors
/// Returns `NleError::ExportError` when no directory holds it.
fn find_ffmpeg(path: Option<OsString>) -> Result<PathBuf, NleError> {
    which::which_in_global(FFMPEG, path)
        .ok()
        .and_then(|mut programs| programs.next())
        .ok_or_else(|| {
            NleError::ExportError(format!(
                "no program `{FFMPEG}` is on the PATH, and FFmpeg encodes each video. Install \
                 it, for example with `brew install ffmpeg` on macOS or `sudo apt install \
                 ffmpeg` on Ubuntu, and export the video again."
            ))
        })
}

/// `event` in the form of the video export.
fn video_event(event: &Event) -> termvideo::Event {
    termvideo::Event {
        time: event.time,
        event_type: match event.event_type {
            EventType::Output => termvideo::EventType::Output,
            EventType::Input => termvideo::EventType::Input,
        },
        data: event.data.clone(),
    }
}

/// `annotation` in the form of the video export.
fn video_note(annotation: &Annotation) -> video_annotation::Annotation {
    let content = &annotation.content;
    video_annotation::Annotation {
        start: annotation.start,
        duration: annotation.duration,
        text: content.text.clone(),
        position: match content.position {
            AnnotationPosition::Above => video_annotation::AnnotationPosition::Above,
            AnnotationPosition::Below => video_annotation::AnnotationPosition::Below,
            AnnotationPosition::Overlay { row, column } => {
                video_annotation::AnnotationPosition::Overlay { row, column }
            }
        },
        style: video_annotation::AnnotationStyle {
            background: content.style.background.to_css(),
            foreground: content.style.foreground.to_css(),
            font_scale: content.style.font_scale,
            corner_radius: content.style.corner_radius,
        },
        transition: match content.transition {
            AnnotationTransition::Instant => video_annotation::AnnotationTransition::Instant,
            AnnotationTransition::Fade { seconds } => {
                video_annotation::AnnotationTransition::Fade { seconds }
            }
        },
    }
}

#[cfg(test)]
pub(crate) mod tests;
