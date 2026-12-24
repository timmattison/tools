//! The helpers that the tests of `beta export` share.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Output;

use gitscratch::testing::executable::write_executable;
use image::{Rgb, RgbImage};
use tempfile::TempDir;

/// The width of a terminal cell, in pixels, at the natural size.
pub const CELL_WIDTH: u32 = 23;

/// The height of a terminal cell, in pixels, at the natural size.
pub const CELL_HEIGHT: u32 = 53;

/// The space to the left of the terminal and above it, in pixels.
pub const MARGIN: u32 = 80;

/// The background of the theme `dracula`, which each frame of these tests has.
pub const BACKGROUND: Rgb<u8> = Rgb([40, 42, 54]);

/// The text color of the theme `dracula`.
pub const THEME_TEXT: Rgb<u8> = Rgb([248, 248, 242]);

/// The sequence that hides the cursor.
pub const HIDE_CURSOR: &str = "\u{1b}[?25l";

/// A fake `ffmpeg`: it writes the raw frames from stdin to the file that the
/// last argument names, and its arguments to a file with `.args` after that
/// name, one on each line.
const FAKE_FFMPEG: &str = "#!/bin/sh
# A fake ffmpeg: keep the arguments and the raw frames from stdin.
for last in \"$@\"; do :; done
printf '%s\\n' \"$@\" > \"$last.args\"
cat > \"$last\"
";

/// The directory of the fixtures, found from the manifest and not from the cwd.
/// The read is at run time, so that the compiled test does not name the checkout.
pub fn fixtures_dir() -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs the tests");
    PathBuf::from(package).join("tests/fixtures")
}

/// The font of each frame, so that no frame depends on the fonts of the machine.
/// It is a fixture of `termvideo`, whose own tests use it too.
pub fn font_path() -> PathBuf {
    fixtures_dir().join("../../../termvideo/tests/fixtures/fonts/SourceCodePro-Regular.ttf")
}

/// Runs `beta` with `args`, with `path_prefix` (if any) before the inherited
/// `PATH`, and asserts that it succeeds.
pub fn run_beta(args: &[OsString], path_prefix: Option<&Path>) {
    assert_success(args, &beta_output(args, path_prefix));
}

/// Asserts that the run of `beta` with `args` that gave `output` succeeded.
fn assert_success(args: &[OsString], output: &Output) {
    assert!(
        output.status.success(),
        "beta {args:?} failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

/// Runs `beta` with `args`, with `path_prefix` (if any) before the inherited
/// `PATH`, and returns its output, also when it fails.
fn beta_output(args: &[OsString], path_prefix: Option<&Path>) -> Output {
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_beta"));
    command.args(args);
    if let Some(prefix) = path_prefix {
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let joined = std::env::join_paths(
            std::iter::once(prefix.to_path_buf()).chain(std::env::split_paths(&inherited)),
        )
        .expect("a path prefix has no separator");
        command.env("PATH", joined);
    }
    command.output().expect("beta starts")
}

/// Writes the fake `ffmpeg` into `<dir>/bin` and returns that directory.
pub fn install_fake_ffmpeg(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("make the bin directory");
    write_executable(bin.join("ffmpeg"), FAKE_FFMPEG).expect("write the fake ffmpeg");
    bin
}

/// One run of `beta export video`.
pub struct Export {
    /// The directory of the run, which holds its files.
    dir: TempDir,
    args: Vec<OsString>,
    pub output: Output,
}

impl Export {
    /// The path of the video.
    pub fn video_file(&self, output_name: &str) -> PathBuf {
        self.dir.path().join(output_name)
    }

    /// The lines that `beta` wrote to its stdout. The run must succeed.
    pub fn stdout_lines(&self) -> Vec<String> {
        assert_success(&self.args, &self.output);
        std::str::from_utf8(&self.output.stdout)
            .expect("the stdout is UTF-8")
            .lines()
            .map(ToString::to_string)
            .collect()
    }

    /// The file with the arguments of `ffmpeg`. It is there only when `ffmpeg`
    /// started.
    pub fn ffmpeg_args_file(&self, output_name: &str) -> PathBuf {
        self.dir.path().join(format!("{output_name}.args"))
    }
}

/// Runs `beta export video` on `recording` with the theme `dracula`, the
/// fixture font, a fake `ffmpeg`, and `extra_args`. `output_name` is the name
/// of the video, whose ending picks the encoder.
pub fn export(recording: &serde_json::Value, output_name: &str, extra_args: &[&str]) -> Export {
    let tmp = TempDir::new().expect("temp dir");
    let bin = install_fake_ffmpeg(tmp.path());
    let input = tmp.path().join("recording.json");
    std::fs::write(&input, recording.to_string()).expect("write the recording");
    let out = tmp.path().join(output_name);
    let mut args: Vec<OsString> = vec![
        "export".into(),
        "video".into(),
        input.into(),
        "-o".into(),
        out.into(),
        "--theme".into(),
        "dracula".into(),
        "--font".into(),
        font_path().into(),
    ];
    args.extend(extra_args.iter().map(OsString::from));
    let output = beta_output(&args, Some(&bin));
    Export {
        dir: tmp,
        args,
        output,
    }
}

/// Runs [`export`], asserts that it succeeds, and returns each frame that
/// `ffmpeg` gets.
pub fn export_frames(
    recording: &serde_json::Value,
    output_name: &str,
    extra_args: &[&str],
) -> Vec<RgbImage> {
    let run = export(recording, output_name, extra_args);
    assert_success(&run.args, &run.output);

    let (width, height) = frame_size(&run.ffmpeg_args_file(output_name));
    let raw =
        std::fs::read(run.dir.path().join(output_name)).expect("the fake ffmpeg wrote the frames");
    let frame_bytes = width as usize * height as usize * 3;
    assert_eq!(
        raw.len() % frame_bytes,
        0,
        "the output must hold whole {width}x{height} RGB frames"
    );
    raw.chunks_exact(frame_bytes)
        .map(|bytes| {
            RgbImage::from_raw(width, height, bytes.to_vec())
                .expect("the frame has the size of its buffer")
        })
        .collect()
}

/// The frame size that `beta` gave to `ffmpeg`, from the value of its `-s`.
fn frame_size(args_file: &Path) -> (u32, u32) {
    let args = std::fs::read_to_string(args_file).expect("the fake ffmpeg wrote its arguments");
    let mut lines = args.lines();
    lines.find(|arg| *arg == "-s").expect("ffmpeg gets -s");
    let (width, height) = lines
        .next()
        .and_then(|size| size.split_once('x'))
        .expect("the size has the form WIDTHxHEIGHT");
    (
        width.parse().expect("a width"),
        height.parse().expect("a height"),
    )
}
