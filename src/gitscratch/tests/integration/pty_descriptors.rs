//! The child of a pseudo-terminal holds that terminal on its standard streams
//! and on no other descriptor.
//!
//! `openpty` opens both ends without the close-on-exec flag. Without the flag,
//! each end reaches every child that the test process starts, and each child
//! then holds the terminal open for as long as it runs. The read of the master
//! end ends only when the last copy of the slave end closes, so a copy in a
//! child that outlives the run holds that read open. A pseudo-terminal is also
//! a slot of a supply that every process of the machine shares.
//!
//! The test runs in a process of its own. A second test in the same process can
//! open a pseudo-terminal in the few instructions between `openpty` and the call
//! that sets the flag. A child that starts in that window takes a copy, and this
//! test then fails for a reason that is not its own. So the test starts this
//! binary again, with a filter that takes this test and no other one.

#![cfg(unix)]

use std::process::{Command, Output};

use gitscratch::testing::pty::Pty;
use gitscratch::testing::{child_ran, run_child_half};

/// Marks the child half of [`DESCRIPTOR_TEST`], which runs with no other test in
/// its process.
const CHILD_MARKER: &str = "GITSCRATCH_PTY_DESCRIPTORS_CHILD";

/// The libtest filter for the one test of this file. The compiler does not check
/// the text, so `run_child_half` requires the child to say that it ran.
const DESCRIPTOR_TEST: &str =
    "pty_descriptors::the_terminal_reaches_the_child_on_its_standard_streams_alone";

/// The width of the terminal here. The test reads no width, and any width
/// above zero serves.
const COLUMNS: u16 = 80;

/// A script that prints a fixed heading, then each descriptor of the shell
/// above its three standard streams that is a terminal, each number after a
/// space.
///
/// The heading keeps the answer from being empty. A child whose standard output
/// does not reach the terminal gives back no bytes at all. Without the heading,
/// that empty answer equals the empty answer of a clean control, and the test
/// passes for the wrong reason.
///
/// `ls` lists the descriptors of its own process. That process holds every
/// descriptor that the shell holds, and the shell then asks of each number
/// whether it names a terminal in the shell itself. The one descriptor that
/// `ls` holds alone, the directory it reads, names nothing in the shell.
const TERMINALS_ABOVE_THE_STANDARD_STREAMS: &str = r#"printf 'terminals above 2:'; for fd in $(ls /dev/fd); do if [ "$fd" -gt 2 ] && [ -t "$fd" ]; then printf ' %s' "$fd"; fi; done"#;

/// A `sh -c` command that runs [`TERMINALS_ABOVE_THE_STANDARD_STREAMS`].
fn listing() -> Command {
    let mut command = childenv::fixture_command("sh");
    command.arg("-c").arg(TERMINALS_ABOVE_THE_STANDARD_STREAMS);
    command
}

/// The terminal reaches the child on its standard streams alone, in each run
/// shape that puts standard output on it.
///
/// The control runs the same listing in a plain child first, while this
/// process holds no pseudo-terminal. A terminal that the environment of the run
/// gives every child then shows in both answers. So the test holds on a
/// machine whose shell leaks such a terminal, and only a copy that the helper
/// leaks makes the two answers differ.
#[test]
fn the_terminal_reaches_the_child_on_its_standard_streams_alone() {
    if std::env::var_os(CHILD_MARKER).is_none() {
        let outcome = run_child_half(DESCRIPTOR_TEST, |child| {
            child.env(CHILD_MARKER, "1");
        });
        if let Err(report) = outcome {
            panic!("the child half found a copy of the terminal:\n{report}");
        }
        return;
    }

    let control = listing().output().expect("the control child must start");
    assert!(
        control.status.success(),
        "the listing must run in a plain child: {}",
        String::from_utf8_lossy(&control.stderr)
    );

    // One test runs each shape one after the other, so no second
    // pseudo-terminal opens beside a run.
    let runs: [(&str, Output); 2] = [
        (
            "standard output on the terminal",
            Pty::open(COLUMNS).run_with_stdout_on_terminal(listing()),
        ),
        (
            "standard output and standard error on the terminal",
            Pty::open(COLUMNS).run_with_output_on_terminal(listing()),
        ),
    ];

    for (shape, output) in runs {
        assert!(
            output.status.success(),
            "the listing must run on the terminal with {shape}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&control.stdout),
            "with {shape}, a child of the terminal must hold no terminal above \
             its standard streams that a plain child does not hold. Each extra \
             number is a copy of an end of the terminal that reached the child"
        );
    }
    child_ran();
}
