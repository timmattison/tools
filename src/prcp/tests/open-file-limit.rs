//! End-to-end test of a copy at the limit of open files. The system can refuse
//! each step that needs one more open file. A run that fails for this reason must
//! leave no destination file, because an empty file has the name of the complete
//! one.

#![cfg(unix)]
// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![warn(clippy::panic)]
#![deny(clippy::unimplemented)]
#![warn(clippy::cast_possible_truncation)]
#![warn(clippy::cast_sign_loss)]
#![warn(clippy::cast_precision_loss)]
#![deny(clippy::print_stdout)]
#![deny(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "each unwrap here acts on the temporary directory the test just made, or on the spawn of the freshly built binary. A failure of either is a broken harness, not the behavior under test"
)]

mod common;

use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};

use tempfile::TempDir;

/// Terminal width that every run states, so the layout does not depend on the real terminal.
const TEST_COLUMNS: &str = "80";

/// The lowest limit of the test: the three standard streams and no other file.
const LOWEST_LIMIT: u32 = 3;

/// A limit at which each copy completes. The test never gets near it.
const HIGHEST_LIMIT: u32 = 256;

/// Copy `source` to `destination` with at most `limit` open files.
///
/// The shell sets the limit, and then becomes `prcp`. The run has no terminal,
/// because a run at the limit can fail to open `/dev/tty` again to leave raw
/// mode.
fn copy_with_open_file_limit(limit: u32, source: &Path, destination: &Path) -> Output {
    let mut command = childenv::fixture_command("/bin/sh");
    command
        .args(["-c", r#"ulimit -n "$0" && exec "$@""#])
        .arg(limit.to_string())
        .arg(env!("CARGO_BIN_EXE_prcp"))
        .args([source, destination])
        .env("COLUMNS", TEST_COLUMNS)
        .stdin(Stdio::null());
    common::take_the_terminal_away(&mut command);
    command.output().unwrap()
}

// The number of files that `prcp` opens before the destination differs between
// platforms. So the test tries each limit, up to the first one that lets the copy
// complete.
#[test]
fn a_copy_that_the_limit_of_open_files_stops_leaves_no_destination() {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("source");
    let destination = temp.path().join("destination");
    let content = "the whole content";
    fs::write(&source, content).unwrap();

    let first_complete = (LOWEST_LIMIT..=HIGHEST_LIMIT).find(|&limit| {
        let output = copy_with_open_file_limit(limit, &source, &destination);
        if output.status.success() {
            return true;
        }
        assert!(
            !destination.exists(),
            "limit {limit}: a destination of {} bytes stays after {}\nstderr: {}",
            fs::metadata(&destination).unwrap().len(),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        false
    });

    assert!(first_complete > Some(LOWEST_LIMIT), "{first_complete:?}");
    assert_eq!(fs::read_to_string(&destination).unwrap(), content);
}
