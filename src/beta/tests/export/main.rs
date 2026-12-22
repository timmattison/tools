//! The integration tests of `beta export`, in one test binary.
//!
//! Each test runs the real `beta` binary. The tests of the video export put a
//! fake `ffmpeg` on the `PATH`, which keeps the raw frames that it gets.

#![deny(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap in this binary is an assertion, not an unhandled error"
)]

mod annotations;
mod golden;
mod support;
mod video;
