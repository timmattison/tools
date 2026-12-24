//! The library of `ccviz`, which draws pictures of the work in the Claude Code
//! transcripts.
//!
//! - [`reader`] finds the transcripts and reads their entries. Each view of
//!   `ccviz` uses it.
//! - [`source`] holds the parts that each view shares: the range of days, the
//!   read with its progress bar, and the write of the page.
//! - [`table`] puts the entries into layers and buckets.
//! - [`layout`] gives the place of each layer.
//! - [`page`] gives the HTML page.
//! - [`stream`] is the subcommand `ccviz stream`, which puts the three parts
//!   before it together.
//! - [`replay`] is the subcommand `ccviz replay`. Its modules select the events
//!   of a project, and give the tree, the play time, and the page.
//! - [`skyline`] is the subcommand `ccviz skyline`. Its modules give the place
//!   and the height of each day, the script of the model, and the run of the
//!   engine that makes the model.

// Stricter than the inherited `[workspace.lints]` set; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::indexing_slicing)]

pub mod layout;
pub mod page;
pub mod reader;
pub mod replay;
pub mod skyline;
pub mod source;
pub mod stream;
pub mod table;
