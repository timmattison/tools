//! The integration tests of `childenv`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus a test that
//! needs `GIT_` variables in the environment runs in a child process, through
//! `child::in_child_with`. See "Test Targets" in CLAUDE.md.

#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

mod child;
mod constructors;
mod inherited_environment;
mod user_intent_environment;
