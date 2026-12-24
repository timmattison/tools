//! The integration tests of `subito`, in one test binary.
//!
//! [`arguments`] and [`binary`] run the binary with a command line that
//! connects to nothing. [`session`] drives the session of the library against
//! the [`broker`] of the tests, and [`connected`] runs the binary against it.
//! [`signals`] sends the stop signals to such a run.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap and expect in this test binary is an assertion about the harness that the test built: the binary it started, the listener it bound, the socket it accepted, the packets it wrote, and the lines the tool printed back. A failure of one of them is a broken harness and not behavior under test, so it must stop the test where it happens and name what was missing. The failures of the tool and of the session are never unwrapped: each test reads the exit status or the `Result`, and asserts on it"
)]

mod arguments;
mod binary;
mod broker;
#[cfg(unix)]
mod connected;
mod session;
#[cfg(unix)]
mod signals;
