//! The tests of [`termvideo::export_video`] with a fake `ffmpeg`.
//!
//! The tests of `beta export video` in `src/beta/tests/cli` hold the look of a
//! frame. These tests hold what only a caller of the library can see.

#![deny(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use gitscratch::testing::executable::write_executable;
use image::{Rgb, RgbImage};
use rustix::io::Errno;
use rustix::process::{test_kill_process, Pid};
use tempfile::TempDir;
use termstate::TerminalTheme;
use termvideo::annotation::{
    Annotation, AnnotationPosition, AnnotationStyle, AnnotationTransition,
};
use termvideo::{export_video, Event, EventType, Frame, FrameHook, Settings, Source};

/// The size of the terminal of each test.
const COLUMNS: u16 = 2;
const ROWS: u16 = 1;

/// The size of a frame of that terminal: 23 px for each column, 53 px for each
/// row, and a margin of 320 px in each direction.
const FRAME_WIDTH: u32 = 366;
const FRAME_HEIGHT: u32 = 373;

/// The number of frames for each second. The recording of [`export`] is 1 s
/// long, thus it is also the number of frames.
const FPS: u32 = 4;

/// A pixel in the first cell of the terminal. The box of the annotation of
/// [`export`] covers it, but the text does not.
const MARKED_PIXEL: (u32, u32) = (90, 90);

/// The color of [`MARKED_PIXEL`]. No theme and no annotation of the tests has
/// it.
const MARK: Rgb<u8> = Rgb([1, 2, 3]);

/// A fake `ffmpeg` that writes the raw frames to the file that its last argument
/// names.
const KEEP_FRAMES: &str = "#!/bin/sh
for last in \"$@\"; do :; done
exec cat > \"$last\"
";

/// The fake `ffmpeg` of [`KEEP_FRAMES`], but it does not end at the end of its
/// input, as an `ffmpeg` that still encodes. It writes its process ID beside
/// itself before it reads a frame.
fn endless_ffmpeg() -> String {
    format!(
        "#!/bin/sh\necho $$ > \"$0.pid\"\ncat > /dev/null\nexec sleep {}\n",
        testwait::PARTNER_LIFE.as_secs()
    )
}

/// A fake `ffmpeg` that writes 1 MiB to its stderr before it reads a frame, which
/// is more than a pipe holds. It reads each frame, and then it fails.
const FULL_STDERR: &str = "#!/bin/sh
head -c 1048576 /dev/zero | tr '\\0' '.' >&2
cat > /dev/null
echo 'the encoder failed' >&2
exit 1
";

/// The font of each frame, so that no frame depends on the fonts of the machine.
fn font_path() -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs the tests");
    PathBuf::from(package).join("tests/fixtures/fonts/SourceCodePro-Regular.ttf")
}

fn output(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    }
}

/// Exports a recording of 1 s into `dir` with a fake `ffmpeg` that runs
/// `script`, and gives each frame to `hook`. The video is the file `out.mp4`.
///
/// The terminal shows `a` from 0 s and `ab` from 0.5 s. An annotation covers its
/// first cell for the full time.
fn export(dir: &Path, script: &str, hook: Option<&mut FrameHook<'_>>) -> anyhow::Result<usize> {
    let ffmpeg = dir.join("ffmpeg");
    write_executable(&ffmpeg, script).expect("write the fake ffmpeg");
    let source = Source {
        columns: COLUMNS,
        rows: ROWS,
        duration: 1.0,
        events: &[output(0.0, "a"), output(0.5, "b")],
        chapters: &[],
        annotations: &[Annotation {
            start: 0.0,
            duration: 1.0,
            text: "note".to_string(),
            position: AnnotationPosition::Overlay { row: 0, column: 0 },
            style: AnnotationStyle {
                background: "#ffff00".to_string(),
                foreground: "#000000".to_string(),
                font_scale: 1.0,
                corner_radius: 0.0,
            },
            transition: AnnotationTransition::Instant,
        }],
    };
    let settings = Settings {
        output: &dir.join("out.mp4"),
        fps: FPS,
        resolution: None,
        theme: TerminalTheme::dracula(),
        optimize_web: false,
        font: Some(&font_path()),
        ffmpeg: &ffmpeg,
    };
    export_video(&source, &settings, &mut |_| {}, hook)
}

/// The frames that the fake `ffmpeg` gets when each frame goes through `hook`.
fn frames_with(hook: Option<&mut FrameHook<'_>>) -> Vec<RgbImage> {
    let dir = TempDir::new().expect("temp dir");
    let total = export(dir.path(), KEEP_FRAMES, hook).expect("the export succeeds");
    let raw = std::fs::read(dir.path().join("out.mp4")).expect("the fake ffmpeg wrote the frames");
    let frame_bytes = FRAME_WIDTH as usize * FRAME_HEIGHT as usize * 3;
    assert_eq!(
        raw.len(),
        total * frame_bytes,
        "the video holds {total} frames"
    );
    raw.chunks_exact(frame_bytes)
        .map(|bytes| {
            RgbImage::from_raw(FRAME_WIDTH, FRAME_HEIGHT, bytes.to_vec())
                .expect("the frame has the size of its buffer")
        })
        .collect()
}

#[test]
fn ffmpeg_gets_the_pixel_that_a_hook_changes_in_each_frame() {
    let (x, y) = MARKED_PIXEL;
    let mut expected = frames_with(None);
    assert_eq!(expected.len(), FPS as usize);
    for frame in &mut expected {
        assert_eq!(*frame.get_pixel(x, y), Rgb([255, 255, 0]), "the annotation");
        frame.put_pixel(x, y, MARK);
    }

    let frames = frames_with(Some(&mut |mut frame| {
        frame.pixels.put_pixel(x, y, MARK);
        Ok(())
    }));

    for (index, (frame, expected)) in frames.iter().zip(&expected).enumerate() {
        assert_eq!(*frame.get_pixel(x, y), MARK, "frame {index}");
        assert!(frame == expected, "frame {index}: another pixel changed");
    }
    assert_eq!(frames.len(), expected.len());
}

#[test]
fn a_hook_gets_the_time_and_the_terminal_of_each_frame() {
    let mut seen = Vec::new();
    frames_with(Some(&mut |frame| {
        let row = frame.terminal.get_grid()[0].iter().map(|cell| cell.ch);
        seen.push((frame.time, row.collect::<String>()));
        Ok(())
    }));
    let expected = [(0.0, "a "), (0.25, "a "), (0.5, "ab"), (0.75, "ab")];
    assert_eq!(seen, expected.map(|(time, row)| (time, row.to_string())));
}

/// Runs [`export`] in a thread, and waits for its end. Returns the result of the
/// export, or `None` when the export panicked.
fn export_that_ends(
    dir: &Path,
    script: String,
    mut hook: impl FnMut(Frame<'_>) -> anyhow::Result<()> + Send + 'static,
) -> Option<anyhow::Result<usize>> {
    let (sender, receiver) = mpsc::channel();
    let path = dir.to_path_buf();
    let run = std::thread::spawn(move || {
        let result = export(&path, &script, Some(&mut hook));
        // A run that panics sends nothing, and its end drops the sender.
        sender.send(result).expect("the test waits for the result");
    });
    let result = match receiver.recv_timeout(testwait::EVENT_BOUND) {
        Ok(result) => Some(result),
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("the export waits for ffmpeg"),
    };
    assert_eq!(run.join().is_err(), result.is_none());
    result
}

/// Runs [`export`] with an [`endless_ffmpeg`] and a hook that calls `fail` at
/// the second frame. Returns the result of [`export_that_ends`]. The `ffmpeg`
/// process must not exist after it.
fn stop_at_the_second_frame(
    fail: impl Fn() -> anyhow::Result<()> + Send + 'static,
) -> Option<anyhow::Result<usize>> {
    let dir = TempDir::new().expect("temp dir");
    let mut frames = 0;
    let result = export_that_ends(dir.path(), endless_ffmpeg(), move |_| {
        frames += 1;
        if frames == 2 {
            fail()
        } else {
            Ok(())
        }
    });

    // The first frame is larger than the buffer of a pipe. Thus `ffmpeg` read
    // from it, and before that it wrote its process ID.
    let pid = std::fs::read_to_string(dir.path().join("ffmpeg.pid"))
        .expect("the fake ffmpeg wrote its process ID");
    let pid = pid.trim().parse().ok().and_then(Pid::from_raw);
    assert_eq!(
        test_kill_process(pid.expect("a process ID")),
        Err(Errno::SRCH),
        "the ffmpeg process stays"
    );
    result
}

#[test]
fn the_error_of_a_hook_reaches_the_caller_and_no_ffmpeg_process_stays() {
    let result = stop_at_the_second_frame(|| anyhow::bail!("the renderer failed"));
    let error = result
        .expect("the export does not panic")
        .expect_err("the export stops");
    assert_eq!(error.to_string(), "the renderer failed");
}

#[test]
fn no_ffmpeg_process_stays_after_a_panic_of_a_hook() {
    let result = stop_at_the_second_frame(|| panic!("the renderer has a bug"));
    assert!(result.is_none(), "the panic reaches the caller");
}

#[test]
fn an_ffmpeg_that_fills_its_stderr_gets_each_frame_and_its_error_reaches_the_caller() {
    let dir = TempDir::new().expect("temp dir");
    let error = export_that_ends(dir.path(), FULL_STDERR.to_string(), |_| Ok(()))
        .expect("the export does not panic")
        .expect_err("ffmpeg fails")
        .to_string();
    assert!(error.starts_with("FFmpeg failed: ..."), "the start");
    assert!(error.ends_with("...the encoder failed\n"), "the end");
}
