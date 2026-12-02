//! `wb` ("Whoa, Buddy!") holds the combined CPU use of all processes of one
//! name to a limit, on macOS.
//!
//! ```text
//! wb node -c 1 --dry-run     # all node processes together, at most 1 core
//! wb node -p 150 --dry-run   # all node processes together, at most 150%
//! ```
//!
//! Each change that `wb` makes must be one that `wb` can undo completely, and
//! a user must always be able to find what `wb` limits. This version sends no
//! signal: it finds the processes, measures their CPU use, and shows each
//! process that it never touches, with the reason.

pub mod budget;
pub mod cli;
#[cfg(target_os = "macos")]
pub mod dry_run;
pub mod limit;
pub mod limiter;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod meter;
pub mod name;
pub mod report;
pub mod rules;
pub mod scan;
pub mod snapshot;
pub mod startup;
