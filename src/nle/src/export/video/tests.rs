//! Tests for the video export. A fake `ffmpeg` keeps the frames that it gets.

#![cfg(unix)]

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use gitscratch::testing::executable::write_executable;
use tempfile::TempDir;
use termstate::TerminalTheme;
use termvideo::annotation as video_annotation;

use super::*;
use crate::annotation::{
    Annotation, AnnotationContent, AnnotationPosition, AnnotationShape, AnnotationStyle,
    AnnotationText, AnnotationTransition, HexColor, Highlight,
};
use crate::commands::tests::block_on;
use crate::commands::Machine;
use crate::export::{
    export_recording_with, ExportProgress, ExportRequest, ExportTarget, Resolution, Theme,
};
use crate::plugins::fixtures::workspace_root;
use crate::renderers::PreparedRenderers;
use crate::types::{Chapter, Event, EventType, Recording};

/// A fake `ffmpeg` that writes the raw frames to the file that its last argument
/// names. It writes its arguments to the name of the script plus `.args`, one
/// for each line. The text of the chapters file takes the place of its random name.
const KEEP_FRAMES: &str = r#"#!/bin/sh
for last in "$@"; do :; done
for arg in "$@"; do
    case $arg in
        *termvideo-chapters-*) cat "$arg" ;;
        *) printf '%s\n' "$arg" ;;
    esac
done > "$0.args"
exec cat > "$last"
"#;

/// A fake `ffmpeg` that fails, as an `ffmpeg` with no H.265 encoder.
const NO_ENCODER: &str = "#!/bin/sh
echo \"Unknown encoder 'libx265'\" >&2
exit 1
";

/// The size of a frame of [`recording`]: 23 px for each column, 53 px for each
/// row, and a margin of 320 px in each direction.
pub(crate) const FRAME_WIDTH: usize = 366;
pub(crate) const FRAME_HEIGHT: usize = 373;
const FRAME_BYTES: usize = FRAME_WIDTH * FRAME_HEIGHT * 3;

/// A machine whose `PATH` starts with a directory that holds a fake `ffmpeg`.
pub(crate) struct FakeMachine {
    home: TempDir,
}

impl FakeMachine {
    /// A machine whose `ffmpeg` runs `script`.
    fn new(script: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        write_executable(home.path().join("ffmpeg"), script).unwrap();
        Self { home }
    }

    /// A machine whose `ffmpeg` writes the raw frames to the output path.
    pub(crate) fn that_keeps_frames() -> Self {
        Self::new(KEEP_FRAMES)
    }

    /// The value for an export. Each frame has the font of the tests of
    /// `termvideo`, thus no frame depends on the fonts of the machine.
    pub(crate) fn machine(&self) -> Machine {
        let path = std::env::join_paths([self.home.path(), Path::new("/usr/bin")]).unwrap();
        Machine {
            font: Some(font()),
            ..Machine::with_vars(move |name| (name == "PATH").then(|| path.clone()))
        }
    }
}

fn font() -> PathBuf {
    workspace_root().join("src/termvideo/tests/fixtures/fonts/SourceCodePro-Regular.ttf")
}

/// A fake `ffmpeg` that writes a part of a video to the file that its last
/// argument names, and then fails, as an `ffmpeg` on a full disk.
const STOPS_IN_THE_WRITE: &str = r#"#!/bin/sh
for last in "$@"; do :; done
cat > /dev/null
printf 'part' > "$last"
exit 1
"#;

/// A recording of 1 s on a terminal of 2 columns and 1 row, thus its frames are
/// small. The terminal shows `a` from 0 s and `ab` from 0.5 s.
pub(crate) fn recording() -> Recording {
    let event = |time, event_type, data: &str| Event {
        time,
        event_type,
        data: data.to_owned(),
    };
    Recording {
        width: 2,
        height: 1,
        duration: 1.0,
        events: vec![
            event(0.0, EventType::Output, "a"),
            event(0.25, EventType::Input, "é"),
            event(0.5, EventType::Output, "b"),
        ],
        ..Recording::test_fixture()
    }
}

/// The settings of a video of 4 frames for each second, in the size of the
/// recording.
pub(crate) fn four_frames(theme: Theme) -> ExportTarget {
    ExportTarget::Video {
        theme,
        fps: NonZeroU32::new(4),
        resolution: None,
        optimize_web: false,
    }
}

/// The 4 frames of a video of [`recording`] that `renderers` drew on.
pub(crate) fn frames_with(renderers: PreparedRenderers) -> Result<Vec<Vec<u8>>, NleError> {
    let machine = FakeMachine::that_keeps_frames();
    let out = tempfile::tempdir().unwrap();
    let request = ExportRequest {
        output_path: out.path().join("out.mp4"),
        target: four_frames(Theme::Dracula),
    };
    let video = block_on(export_recording_with(
        Arc::new(recording()),
        renderers,
        request,
        |_| {},
        machine.machine(),
    ))?;
    let frames = std::fs::read(video).unwrap();
    Ok(frames.chunks(FRAME_BYTES).map(<[u8]>::to_vec).collect())
}

/// The color of the pixel at (`x`, `y`) of a frame of [`frames_with`].
pub(crate) fn pixel(frame: &[u8], x: usize, y: usize) -> [u8; 3] {
    let start = (y * FRAME_WIDTH + x) * 3;
    frame[start..start + 3].try_into().unwrap()
}

type Reported = Arc<Mutex<Vec<ExportProgress>>>;

/// Exports `recording` to `output` on `machine`. The answer is the result, and
/// each stage that the export reported.
fn export(
    recording: Recording,
    output: &Path,
    target: ExportTarget,
    machine: Machine,
) -> (Result<PathBuf, NleError>, Vec<ExportProgress>) {
    let reported = Reported::default();
    let stages = Arc::clone(&reported);
    let request = ExportRequest {
        output_path: output.to_path_buf(),
        target,
    };
    let result = block_on(export_recording_with(
        Arc::new(recording),
        PreparedRenderers::default(),
        request,
        move |progress| stages.lock().unwrap().push(progress),
        machine,
    ));
    let reported = reported.lock().unwrap().clone();
    (result, reported)
}

/// The lines that [`KEEP_FRAMES`] wrote in its last run on `machine`.
fn written_args(machine: &FakeMachine) -> Vec<String> {
    let name = machine.home.path().join("ffmpeg.args");
    let text = std::fs::read_to_string(name).unwrap();
    text.lines().map(ToOwned::to_owned).collect()
}

/// The name of each entry of `directory`.
fn names_in(directory: &Path) -> Vec<OsString> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect()
}

/// No `beta` is on the `PATH` of the test, thus the editor draws the frames.
#[test]
fn the_editor_draws_each_frame_and_reports_it() {
    let machine = FakeMachine::that_keeps_frames();
    let out = tempfile::tempdir().unwrap();
    let output = out.path().join("日本語.mp4");

    let (result, reported) = export(
        recording(),
        &output,
        four_frames(Theme::Dracula),
        machine.machine(),
    );

    assert_eq!(result.unwrap(), output);
    let frames = |done, percent| ExportProgress::Frames {
        done,
        total: 4,
        percent,
    };
    assert_eq!(
        reported,
        [ExportProgress::Writing, frames(1, 25), frames(4, 100)]
    );
    let video = std::fs::read(&output).unwrap();
    let frames: Vec<&[u8]> = video.chunks(FRAME_BYTES).collect();
    let [first, second, third, _] = frames[..] else {
        panic!("the video has {} bytes", video.len());
    };
    assert_eq!(first, second, "the screen is the same");
    assert_ne!(second, third, "the screen got a `b`");
}

/// Each part of a recording and each setting gets into the video, thus the video
/// is the one of `termvideo`, which `beta` also uses.
#[test]
fn a_video_has_each_part_of_the_recording_and_each_setting() {
    let style = |scale| AnnotationStyle {
        background: HexColor::from_rgb(0xff, 0xff, 0),
        foreground: HexColor::from_rgb(1, 2, 3),
        font_scale: scale,
        corner_radius: 0.5,
    };
    let note = |start, text: &str, position, transition, scale| Annotation {
        start,
        duration: 0.5,
        content: AnnotationContent {
            shape: AnnotationShape::Text(AnnotationText {
                text: text.to_owned(),
                position,
                style: style(scale),
            }),
            transition,
        },
    };
    let fade = AnnotationTransition::Fade { seconds: 0.25 };
    let mut recording = recording();
    recording.chapters = vec![
        Chapter {
            time: 0.0,
            label: "Café".to_owned(),
        },
        Chapter {
            time: 0.5,
            label: "日本語".to_owned(),
        },
    ];
    recording.annotations = vec![
        note(0.0, "one", AnnotationPosition::Above, fade.clone(), 0.5),
        note(0.25, "two", AnnotationPosition::Below, fade, 1.0),
        note(
            0.5,
            "é",
            AnnotationPosition::Overlay { row: 0, column: 1 },
            AnnotationTransition::Instant,
            0.5,
        ),
        // A video draws no highlight, thus the expected frames do not hold it.
        Annotation {
            start: 0.0,
            duration: 1.0,
            content: AnnotationContent {
                shape: AnnotationShape::Highlight {
                    highlight: Highlight::Rows {
                        first_row: 0,
                        last_row: 0,
                    },
                },
                transition: AnnotationTransition::Instant,
            },
        },
    ];

    let video_style = |scale| video_annotation::AnnotationStyle {
        background: "#ffff00".to_owned(),
        foreground: "#010203".to_owned(),
        font_scale: scale,
        corner_radius: 0.5,
    };
    let video_note = |start, text: &str, position, transition, scale| {
        video_annotation::Annotation::Text(video_annotation::TextAnnotation {
            start,
            duration: 0.5,
            text: text.to_owned(),
            position,
            style: video_style(scale),
            transition,
        })
    };
    let video_fade = video_annotation::AnnotationTransition::Fade { seconds: 0.25 };
    let annotations = [
        video_note(
            0.0,
            "one",
            video_annotation::AnnotationPosition::Above,
            video_fade.clone(),
            0.5,
        ),
        video_note(
            0.25,
            "two",
            video_annotation::AnnotationPosition::Below,
            video_fade,
            1.0,
        ),
        video_note(
            0.5,
            "é",
            video_annotation::AnnotationPosition::Overlay { row: 0, column: 1 },
            video_annotation::AnnotationTransition::Instant,
            0.5,
        ),
    ];
    let chapters = [(0.0, "Café"), (0.5, "日本語")].map(|(time, label)| termvideo::Chapter {
        time,
        label: label.to_owned(),
    });
    let events = [(0.0, "a"), (0.5, "b")].map(|(time, data)| termvideo::Event {
        time,
        event_type: termvideo::EventType::Output,
        data: data.to_owned(),
    });
    let source = termvideo::Source {
        columns: 2,
        rows: 1,
        duration: 1.0,
        events: &events,
        chapters: &chapters,
        annotations: &annotations,
    };

    let machine = FakeMachine::that_keeps_frames();
    let font = font();
    let ffmpeg = machine.home.path().join("ffmpeg");
    // With no frame rate, the video has the default of `beta export video`.
    for (name, theme, fps, resolution, optimize_web, expected_theme, expected_fps) in [
        (
            "out.mp4",
            Theme::Dracula,
            None,
            Some("400x380"),
            true,
            TerminalTheme::dracula(),
            60,
        ),
        (
            "out.gif",
            Theme::SolarizedLight,
            NonZeroU32::new(5),
            None,
            false,
            TerminalTheme::solarized_light(),
            5,
        ),
    ] {
        let out = tempfile::tempdir().unwrap();
        // `beta` gets the canonical path too.
        let directory = out.path().canonicalize().unwrap();
        let output = directory.join(name);
        let target = ExportTarget::Video {
            theme,
            fps,
            resolution: resolution.map(|size| size.parse::<Resolution>().unwrap()),
            optimize_web,
        };
        let (result, _) = export(recording.clone(), &output, target, machine.machine());
        result.unwrap();
        let mut args = written_args(&machine);

        let expected = tempfile::tempdir().unwrap();
        let expected = expected.path().join(name);
        let settings = termvideo::Settings {
            output: &expected,
            fps: expected_fps,
            resolution: resolution.map(|size| size.parse().unwrap()),
            theme: expected_theme,
            optimize_web,
            font: Some(&font),
            ffmpeg: &ffmpeg,
        };
        termvideo::export_video(&source, &settings, &mut |_| {}, None).unwrap();

        args.pop();
        let mut expected_args = written_args(&machine);
        expected_args.pop();
        assert_eq!(args, expected_args, "{name}");
        assert!(
            std::fs::read(&output).unwrap() == std::fs::read(&expected).unwrap(),
            "{name}: the frames differ"
        );
    }
}

#[test]
fn a_failed_ffmpeg_gives_an_export_error_with_its_message() {
    let machine = FakeMachine::new(NO_ENCODER);
    let out = tempfile::tempdir().unwrap();

    let (result, _) = export(
        recording(),
        &out.path().join("out.mp4"),
        four_frames(Theme::Auto),
        machine.machine(),
    );

    let Err(NleError::ExportError(text)) = result else {
        panic!("expected an ExportError, got {result:?}");
    };
    assert!(
        text.contains("FFmpeg failed: Unknown encoder 'libx265'"),
        "{text}"
    );
}

/// The export gives FFmpeg no name that the user picked, thus a video that is
/// not complete does not take the place of the old file.
#[test]
fn a_failed_export_keeps_the_old_file_and_leaves_no_other_file() {
    let machine = FakeMachine::new(STOPS_IN_THE_WRITE);
    let out = tempfile::tempdir().unwrap();
    let output = out.path().join("out.mp4");
    std::fs::write(&output, "old").unwrap();

    let (result, _) = export(
        recording(),
        &output,
        four_frames(Theme::Auto),
        machine.machine(),
    );

    assert!(
        matches!(result, Err(NleError::ExportError(_))),
        "{result:?}"
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "old");
    assert_eq!(names_in(out.path()), ["out.mp4"]);
}

#[test]
fn ffmpeg_comes_from_the_path_and_an_absent_one_gives_the_next_step() {
    let machine = FakeMachine::that_keeps_frames();
    let empty = tempfile::tempdir().unwrap();
    let path = std::env::join_paths([empty.path(), machine.home.path()]).unwrap();
    assert_eq!(
        find_ffmpeg(Some(path)).unwrap(),
        machine.home.path().join("ffmpeg")
    );

    for path in [Some(empty.path().as_os_str().to_owned()), None] {
        let Err(NleError::ExportError(text)) = find_ffmpeg(path) else {
            panic!("the directory holds no ffmpeg");
        };
        assert_eq!(
            text,
            "no program `ffmpeg` is on the PATH, and FFmpeg encodes each video. Install it, for \
             example with `brew install ffmpeg` on macOS or `sudo apt install ffmpeg` on Ubuntu, \
             and export the video again."
        );
    }
}

/// A refused path writes no file, and it reports no stage.
#[test]
fn a_video_export_refuses_an_output_path_that_it_cannot_write() {
    let machine = FakeMachine::that_keeps_frames();
    let out = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(out.path().join("real.gif"), out.path().join("link.mp4")).unwrap();
    for (name, reason) in [
        ("out.txt", "must end in one of .mp4, .gif"),
        ("missing/out.mp4", "Parent directory does not exist"),
        ("link.mp4", "must end in .mp4"),
    ] {
        let (result, reported) = export(
            recording(),
            &out.path().join(name),
            four_frames(Theme::Auto),
            machine.machine(),
        );

        let Err(NleError::ExportError(text)) = result else {
            panic!("{name}: expected an ExportError, got {result:?}");
        };
        assert!(text.contains(reason), "{name}: {text}");
        assert_eq!(reported, [], "{name}");
        assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 1, "{name}");
    }
}

/// The export writes the file at the end of a link, and it keeps the link. The
/// case of the ending can differ.
#[test]
fn a_video_export_writes_through_a_link_to_the_canonical_path() {
    let machine = FakeMachine::that_keeps_frames();
    let out = tempfile::tempdir().unwrap();
    let directory = out.path().canonicalize().unwrap();
    std::fs::create_dir(directory.join("sub")).unwrap();
    let link = directory.join("OUT.MP4");
    std::os::unix::fs::symlink(directory.join("real.mp4"), &link).unwrap();
    for (picked, written) in [("OUT.MP4", "real.mp4"), ("sub/../out.gif", "out.gif")] {
        let picked = directory.join(picked);

        let (result, _) = export(
            recording(),
            &picked,
            four_frames(Theme::Auto),
            machine.machine(),
        );

        assert_eq!(result.unwrap(), picked);
        let written = directory.join(written);
        let given = PathBuf::from(written_args(&machine).pop().unwrap());
        assert_eq!(
            given.parent(),
            written.parent(),
            "FFmpeg writes in the folder of the real file"
        );
        assert_eq!(given.extension(), written.extension());
        assert_ne!(given, written, "FFmpeg gets a temp file");
        assert_eq!(std::fs::read(&written).unwrap().len(), 4 * FRAME_BYTES);
    }
    assert!(link.is_symlink());
}

/// A drop of the export stops it before the next frame, for example when the
/// window closes. The export then draws no more frames, it stops FFmpeg, and it
/// leaves no file.
#[tokio::test]
async fn a_dropped_export_stops_before_the_next_frame() {
    let machine = FakeMachine::that_keeps_frames();
    let out = tempfile::tempdir().unwrap();
    let (sender, mut reported) = tokio::sync::mpsc::unbounded_channel();
    let (go_on, wait) = mpsc::channel::<()>();
    let progress = move |stage| {
        let is_frame = matches!(stage, ExportProgress::Frames { .. });
        sender.send(stage).ok();
        if is_frame {
            // The export waits here until the test dropped it. A closed channel
            // ends the wait too, thus a failed test does not hang.
            wait.recv().ok();
        }
    };
    let request = ExportRequest {
        output_path: out.path().join("out.mp4"),
        // The export reports the frames 1, 31, and 60.
        target: ExportTarget::Video {
            theme: Theme::Auto,
            fps: None,
            resolution: Some("64x48".parse().unwrap()),
            optimize_web: false,
        },
    };
    let mut export = Box::pin(export_recording_with(
        Arc::new(recording()),
        PreparedRenderers::default(),
        request,
        progress,
        machine.machine(),
    ));
    loop {
        tokio::select! {
            result = &mut export => panic!("the export ended: {result:?}"),
            stage = reported.recv() => match stage {
                Some(ExportProgress::Frames { .. }) => break,
                Some(_) => {}
                None => panic!("the export dropped its callback"),
            },
        }
    }

    drop(export);
    drop(go_on);

    // The export drops the callback at its end, which closes the channel.
    let later = tokio::time::timeout(testwait::EVENT_BOUND, reported.recv())
        .await
        .expect("the export ends");
    assert_eq!(later, None, "the export drew more frames");
    assert_eq!(names_in(out.path()), Vec::<OsString>::new());
}
