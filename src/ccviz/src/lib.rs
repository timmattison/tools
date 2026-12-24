//! The library of `ccviz`, which draws pictures of the work in the Claude Code
//! transcripts.
//!
//! - [`reader`] finds the transcripts and reads their entries. Each view of
//!   `ccviz` uses it.

// Stricter than the inherited `[workspace.lints]` set; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::indexing_slicing)]

pub mod reader;
