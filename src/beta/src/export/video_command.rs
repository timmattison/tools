//! The command `beta export video`: it reads the recording, gives the options of
//! the command line to the video export, and writes the report.

use std::path::{Path, PathBuf};

use anyhow::Result;
use termstate::TerminalTheme;
use termvideo::annotation::Annotation;
use termvideo::{Progress, Settings, Source};

use super::progress::ProgressFormat;
use crate::Recording;

/// The FFmpeg program, which `PATH` finds.
const FFMPEG: &str = "ffmpeg";

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one option of the command line, and a settings struct would only move the list"
)]
pub async fn export_video(
    input: PathBuf,
    output: Option<PathBuf>,
    fps: u32,
    resolution: Option<String>,
    theme: String,
    optimize_web: bool,
    font: Option<PathBuf>,
    progress: ProgressFormat,
) -> Result<()> {
    let recording = Recording::load(&input)?;

    let output_path = output.unwrap_or_else(|| {
        let mut path = input.clone();
        path.set_extension("mp4");
        path
    });

    let source = Source {
        columns: recording.width,
        rows: recording.height,
        duration: recording.duration,
        events: &recording.events,
        chapters: &recording.chapters,
        annotations: &recording.annotations,
    };
    let settings = Settings {
        output: &output_path,
        fps,
        resolution: resolution.as_deref().map(str::parse).transpose()?,
        theme: TerminalTheme::from_name(&theme),
        optimize_web,
        font: font.as_deref(),
        ffmpeg: Path::new(FFMPEG),
    };

    let mut report = |step| match step {
        Progress::Started {
            resolution,
            chapters,
        } => {
            let total = recording.chapters.len();
            if chapters.is_none() && total > 0 {
                progress.message(&format!(
                    "GIF has no chapters: the {total} chapter(s) are not in the GIF."
                ));
            }
            let highlights = recording
                .annotations
                .iter()
                .filter(|annotation| matches!(annotation, Annotation::Highlight(_)))
                .count();
            if highlights > 0 {
                progress.message(&format!(
                    "A video does not show the highlights: the {highlights} highlight(s) are not \
                     in the video. `beta export web` shows them."
                ));
            }
            let zooms = recording.zooms.len();
            if zooms > 0 {
                progress.message(&format!(
                    "A video does not show the zooms: the {zooms} zoom(s) are not in the video. \
                     `beta export web` shows them."
                ));
            }
            progress.message("Generating and encoding video...");
            progress.message(&format!(
                "Resolution: {}x{}",
                resolution.width, resolution.height
            ));
            progress.message(&format!("FPS: {fps}"));
            progress.message(&format!("Theme: {theme}"));
            if let Some(kept) = chapters {
                for line in chapter_report(total, kept) {
                    progress.message(&line);
                }
            }
        }
        Progress::FontsLoaded(count) => {
            progress.message(&format!("Loaded {count} fonts for better Unicode coverage"));
        }
        Progress::Frame { done, total } => progress.frame(done, total),
    };
    let total_frames = termvideo::export_video(&source, &settings, &mut report, None)?;

    progress.message(&format!("Video export saved to: {}", output_path.display()));
    progress.message(&format!("Duration: {:.1}s", recording.duration));
    progress.message(&format!("Frames: {total_frames}"));

    Ok(())
}

/// Why an MP4 export drops a chapter: the rules of `chapter_metadata` in
/// `termvideo`.
const DROPPED_CHAPTER_RULE: &str = "a chapter must start at 0 s or later, and at least 1 ms before the next chapter and before the end";

/// The lines that an MP4 export prints about the chapters of a recording that
/// has `total` chapters, of which the MP4 holds `kept`.
///
/// A recording with no chapter gives no line. Else the first line gives the
/// count in the MP4, and a second line says how many chapters the export
/// dropped, when it dropped any.
fn chapter_report(total: usize, kept: usize) -> Vec<String> {
    if total == 0 {
        return Vec::new();
    }
    let mut lines = vec![format!("Chapters: {kept}")];
    let dropped = total.saturating_sub(kept);
    if dropped > 0 {
        lines.push(format!(
            "{dropped} of {total} chapter(s) are not in the MP4: {DROPPED_CHAPTER_RULE}."
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::chapter_report;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn the_report_of_a_recording_with_no_chapter_is_empty() {
        assert!(chapter_report(0, 0).is_empty());
    }

    #[test]
    fn the_report_gives_the_count_when_the_export_keeps_each_chapter() {
        assert_eq!(chapter_report(2, 2), list(&["Chapters: 2"]));
    }

    #[test]
    fn the_report_says_how_many_chapters_the_export_drops() {
        assert_eq!(
            chapter_report(3, 1),
            list(&[
                "Chapters: 1",
                "2 of 3 chapter(s) are not in the MP4: a chapter must start at 0 s or later, and at least 1 ms before the next chapter and before the end.",
            ])
        );
    }

    #[test]
    fn the_report_says_so_when_the_export_drops_each_chapter() {
        assert_eq!(
            chapter_report(2, 0),
            list(&[
                "Chapters: 0",
                "2 of 2 chapter(s) are not in the MP4: a chapter must start at 0 s or later, and at least 1 ms before the next chapter and before the end.",
            ])
        );
    }
}
