//! `wb` ("Whoa, Buddy!") holds the combined CPU use of all processes of one
//! name to a limit, on macOS.
//!
//! ```text
//! wb node -c 1               # all node processes together, at most 1 core
//! wb node -p 150             # all node processes together, at most 150%
//! wb node -c 1 --dry-run     # measure and show, and send no signal
//! wb --status                # show each limit of wb, and each process it left stopped
//! wb --release               # undo each limit of wb
//! wb --release node          # undo only the limits of node
//! ```
//!
//! Each change that `wb` makes must be one that `wb` can undo completely, and
//! a user must always be able to find what `wb` limits. The limit stops and
//! continues the processes with `SIGSTOP` and `SIGCONT`
//! ([`limiter`], [`budget`]), and resumes each one that it stopped when it
//! exits (`limit_run`). Before its first stop, the limit starts a guardian
//! (`guardian`): a copy of `wb` that resumes those processes after a
//! `SIGKILL`, a crash, or an abort of `wb`. Each run keeps a run file
//! ([`ledger`]) that names each process that `wb` stopped, and `wb --status`
//! ([`status`]) reads it, also after a `SIGKILL` of `wb` and of its guardian.
//! `wb --release` ([`release`]) undoes each limit:
//! it stops each `wb` that runs, and it resumes each process that a `wb` that
//! is gone left stopped. Each limit run first releases each such orphaned
//! run, and it refuses to start when another `wb` limits its name. The dry
//! run obeys neither rule. The dry run finds the processes, measures their
//! CPU use, and shows each process that it never touches, with the reason.
//!
//! `wb` does not limit a system process ([`rules`]): an Apple platform binary,
//! a process of a system account, or a name on a protected list. `wb <NAME>`
//! for a name on that list exits 2 before it touches anything.
//! `--allow-system` lifts these three rules, and no other rule. Root can run
//! `wb`, and a root `wb` limits the processes of each user. A run of root keeps
//! its run file in a directory that each user can read
//! ([`ledger::SYSTEM_STATE_DIR`]). `wb --status` reads that directory too, and
//! `wb --release` of a user names `sudo` for each run of root. `wb --release`
//! of root sends no signal for a run in the directory of a user.
//!
//! [`console`] holds the lines that the limit run writes on standard error: the
//! start line, the status line, and the exit summary.

pub mod budget;
pub mod cli;
pub mod console;
#[cfg(target_os = "macos")]
pub mod dry_run;
#[cfg(target_os = "macos")]
pub mod guardian;
pub mod ledger;
pub mod limit;
#[cfg(target_os = "macos")]
pub mod limit_run;
pub mod limiter;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod meter;
pub mod name;
pub mod release;
pub mod report;
pub mod rules;
pub mod scan;
pub mod snapshot;
pub mod startup;
pub mod status;
