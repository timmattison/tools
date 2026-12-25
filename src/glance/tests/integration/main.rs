//! The integration tests of `glance`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

#![deny(unsafe_code)]

mod background;
mod cli;
mod connection;
mod remote_host;
