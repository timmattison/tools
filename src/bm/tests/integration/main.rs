//! The integration tests of `bm`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap in these tests is an assertion, not an unhandled error: on the fixture files that a test just made, on the spawn of the freshly built binary, or on the bm API under test. None of them stands in front of a production error path, which is why src/lib.rs raises both lints only under cfg(not(test)). No `.expect` appears here yet; the allow covers it so the first one does not silently change the position of these tests"
)]

mod cli;
mod library;
