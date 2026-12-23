// Clippy lints to catch common issues
#![warn(clippy::unwrap_used)] // Prefer explicit error handling
#![warn(clippy::expect_used)] // Prefer explicit error handling
#![warn(clippy::panic)] // Avoid panics in library code
#![deny(clippy::unimplemented)] // Don't leave unimplemented!() in code
#![warn(clippy::cast_possible_truncation)] // Warn on lossy casts (e.g., f64 to u64)
#![warn(clippy::cast_sign_loss)] // Warn when casting signed to unsigned
#![warn(clippy::cast_precision_loss)] // Warn when casting to float loses precision
#![deny(clippy::print_stdout)] // println! panics on a closed terminal; use output::out_line!
#![deny(clippy::print_stderr)] // eprintln! panics on a closed terminal; use output::err_line!

mod final_stop;
mod landing;
mod move_gate;
mod node_identity;
mod output;
mod plan;
mod terminal;

use anyhow::{Context, Result};
use buildinfo::version_string;
use clap::Parser;
use colored::Colorize;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use final_stop::{FinalStop, NO_SOURCE_REMOVED_AFTER_STOP};
use indicatif::{HumanBytes, MultiProgress, ProgressBar};
use move_gate::{FileStamp, RunLedger, Verification};
use output::{err_line, err_text, out_line};
use plan::{CopyPlan, EntryKind};
use termbar::{ProgressStyleBuilder, TerminalWidthWatcher};
// Blake3 imported via blake3 crate (no Digest trait needed)
use std::ffi::c_int;
use std::fs::{self, File};
use std::future::Future;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task;

/// Create a buffer without zeroing memory.
///
/// This is an optimization to avoid the cost of zeroing large buffers
/// when they will be immediately overwritten by file reads.
///
/// # Safety
/// The returned Vec has uninitialized contents. Callers MUST:
/// - Only read bytes that have been written to (e.g., by `File::read`)
/// - Never access uninitialized portions of the buffer
#[inline]
#[expect(clippy::uninit_vec, reason = "see the SAFETY note in the body")]
fn create_uninit_buffer(size: usize) -> Vec<u8> {
    let mut buffer = Vec::with_capacity(size);
    // SAFETY: We're setting length to capacity. The memory is uninitialized,
    // but callers will only access bytes that File::read has written to.
    // File::read returns the number of bytes actually read, so we never
    // access uninitialized memory as long as we respect that count.
    unsafe {
        buffer.set_len(size);
    }
    buffer
}

/// RAII guard for terminal raw mode state management.
/// Ensures raw mode is properly restored even if an error occurs.
struct RawModeGuard<'a> {
    was_enabled: bool,
    currently_raw: bool,
    /// Refuses raw mode after a final stop gave the terminal back.
    final_stop: &'a FinalStop,
}

impl<'a> RawModeGuard<'a> {
    /// Create a new guard and enable raw mode if possible
    fn new(final_stop: &'a FinalStop) -> Self {
        let was_enabled = final_stop.enable_raw_mode();
        Self {
            was_enabled,
            currently_raw: was_enabled,
            final_stop,
        }
    }

    /// Create a disabled guard that never enables raw mode.
    /// Used for multi-file copies where raw mode breaks MultiProgress.
    fn disabled(final_stop: &'a FinalStop) -> Self {
        Self {
            was_enabled: false,
            currently_raw: false,
            final_stop,
        }
    }

    /// Temporarily disable raw mode for user input (returns true if was enabled)
    fn disable_temporarily(&mut self) -> bool {
        if self.currently_raw {
            let _ = crossterm::terminal::disable_raw_mode();
            self.currently_raw = false;
            true
        } else {
            false
        }
    }

    /// Re-enable raw mode if it was previously enabled
    fn restore(&mut self) {
        if self.was_enabled && !self.currently_raw {
            self.final_stop.enable_raw_mode();
            self.currently_raw = true;
        }
    }
}

impl Drop for RawModeGuard<'_> {
    fn drop(&mut self) {
        if self.currently_raw {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}

/// RAII guard for cleaning up partial destination files on error.
/// Ensures the destination file is properly closed and removed if the copy fails.
/// This handles all error paths consistently, including Ctrl+C cancellation,
/// I/O errors, and any other failures during the copy operation.
/// The [`FinalStop`] holds the path, so SIGHUP and SIGTERM remove the same file.
struct PartialFileGuard<'a> {
    final_stop: &'a FinalStop,
    file: Option<File>,
    defused: bool,
}

impl<'a> PartialFileGuard<'a> {
    /// Create the destination file, and a guard that will clean it up on drop unless defused.
    ///
    /// # Errors
    /// Returns an error if the destination file cannot be created.
    fn create(destination: &Path, final_stop: &'a FinalStop) -> Result<Self> {
        let file = final_stop
            .create_destination(destination)
            .context("Failed to create destination file")?;
        Ok(Self {
            final_stop,
            file: Some(file),
            defused: false,
        })
    }

    /// Get a mutable reference to the underlying file for I/O operations.
    ///
    /// # Panics
    /// Panics if called after `defuse()` - this is a programming error.
    #[expect(
        clippy::expect_used,
        reason = "invariant: file is always Some until defuse()"
    )]
    fn file_mut(&mut self) -> &mut File {
        self.file
            .as_mut()
            .expect("PartialFileGuard: file already consumed")
    }

    /// Defuse the guard and return the file for final operations.
    /// After calling this, the guard will NOT clean up the destination file on drop.
    /// A final stop still removes the file, until the watch of the caller ends.
    /// Returns the file so the caller can perform final flush/sync operations.
    ///
    /// # Panics
    /// Panics if called more than once - this is a programming error.
    #[expect(
        clippy::expect_used,
        reason = "invariant: file is always Some until defuse()"
    )]
    fn defuse(mut self) -> File {
        self.defused = true;
        self.file
            .take()
            .expect("PartialFileGuard: file already consumed")
    }
}

impl Drop for PartialFileGuard<'_> {
    fn drop(&mut self) {
        if !self.defused {
            // Close the file handle first (important for Windows compatibility)
            drop(self.file.take());
            // Now remove the partial file - ignore errors since we're already in cleanup
            self.final_stop.remove_unfinished();
        }
    }
}

/// What a step of the run needs before it makes a file or asks a question.
struct RunControl {
    /// Pauses the key listener while a question waits for its answer.
    input_active: Arc<AtomicBool>,
    /// The stop on SIGHUP or SIGTERM, which no question can decline.
    final_stop: Arc<FinalStop>,
}

/// The longest wait for the end of the key listener. A listener with a terminal
/// ends in one of its waits for a key, which is 150 ms.
const KEY_LISTENER_LIMIT: Duration = Duration::from_secs(1);

/// Wait for the end of the key listener, for at most [`KEY_LISTENER_LIMIT`].
///
/// The listener lets go of the other end of `ended` when it ends. It never ends
/// after its terminal closed, because the read of `crossterm` then never
/// returns. The run goes on without it, and the end of the process ends it.
async fn wait_for_key_listener(ended: oneshot::Receiver<()>) {
    let _ = tokio::time::timeout(KEY_LISTENER_LIMIT, ended).await;
}

/// The wait for the first stop signal, with the signals registered.
type StopSignal = Pin<Box<dyn Future<Output = io::Result<c_int>> + Send>>;

/// Register the stop signals now, and give the wait for the first one.
///
/// `stopsignals::first_stop_signal` registers at its first poll. This function
/// makes that poll, so no signal has its default action after the return.
///
/// # Errors
///
/// Returns the error of the system when a signal cannot be registered.
async fn register_stop_signals() -> io::Result<StopSignal> {
    let mut first: StopSignal = Box::pin(stopsignals::first_stop_signal());
    match std::future::poll_fn(|context| Poll::Ready(first.as_mut().poll(context))).await {
        Poll::Pending => Ok(first),
        Poll::Ready(signal) => {
            signal.map(|signal| -> StopSignal { Box::pin(std::future::ready(Ok(signal))) })
        }
    }
}

/// Obey each stop signal until the run ends.
///
/// SIGINT sets `shutdown`, the cancel request that a question can confirm. Each
/// other stop signal is a final stop, and this function does not return from it.
///
/// One wait stays alive from one signal to the next. A new wait for each look
/// at a timer loses a signal that arrives between two of them.
///
/// If a new registration fails, this function shows a warning and ends. `prcp`
/// then reads no more stop signals.
async fn obey_stop_signals(
    mut signals: StopSignal,
    shutdown: Arc<AtomicBool>,
    final_stop: Arc<FinalStop>,
) {
    while let Ok(signal) = signals.await {
        let next = register_stop_signals().await;
        if signal == libc::SIGINT {
            shutdown.store(true, Ordering::SeqCst);
        } else {
            final_stop.stop(signal);
        }
        match next {
            Ok(next) => signals = next,
            Err(error) => {
                err_line!("\nWarning: prcp cannot read the stop signals now: {error}");
                return;
            }
        }
    }
}

#[derive(Parser, Debug)]
#[command(author, version = version_string!(), about = "Progress copy - copy files with progress bar", long_about = None)]
struct Args {
    /// Source file(s) and destination (last argument is destination)
    #[arg(num_args = 0..)]
    paths: Vec<PathBuf>,

    /// Move: remove each source only after every copy of that source passed its Blake3 check and the final check for changes from outside prcp. A source with a problem stays whole, and the run fails. -r is --rm, not recursion (use -R)
    // Maintainers: never give --recursive the short form -r. In cp, -r means recursive, but in
    // prcp -r was --rm first, and a recursive -r turns a habit from cp into a move.
    #[arg(long, short = 'r')]
    rm: bool,

    /// Copy directories and everything in them. Before the first copy, prcp shows where each source lands, and on a terminal it asks first (-y skips the question). The short form is -R only, because -r is --rm
    // Maintainers: never give this flag the short form -r. In cp, -r means recursive, but in
    // prcp -r was --rm first, and a recursive -r turns a habit from cp into a move.
    #[arg(long, short = 'R')]
    recursive: bool,

    /// Skip Blake3 verification after copy (not allowed with --rm)
    #[arg(long)]
    no_verify: bool,

    /// Continue copying remaining files if one fails
    #[arg(long)]
    continue_on_error: bool,

    /// Skip all confirmation prompts (assume yes)
    #[arg(long, short = 'y')]
    yes: bool,

    /// Skip all existing destination files without prompting
    #[arg(long, short = 's')]
    skip_existing: bool,

    /// I/O buffer size (e.g., 16M, 64M, 1G). Default: 16M. Range: 4K-1G.
    #[arg(long, default_value = "16M", value_parser = parse_buffer_size)]
    buffer_size: usize,

    /// Force sequential copy even for cross-device transfers (useful for benchmarking)
    #[arg(long)]
    sequential: bool,

    /// Disable buffer pool for parallel copy (allocates new buffer per chunk instead of reusing)
    #[arg(long)]
    no_buffer_pool: bool,

    /// Treat all source paths as literal filenames (disable glob expansion)
    #[arg(long)]
    literal: bool,

    /// Suppress per-file status messages (only show progress bar)
    #[arg(long, short = 'q')]
    quiet: bool,
}

/// Minimum allowed buffer size (4KB)
const MIN_BUFFER_SIZE: usize = 4 * 1024;
/// Maximum allowed buffer size (1GB)
const MAX_BUFFER_SIZE: usize = 1024 * 1024 * 1024;

/// Parse a human-readable buffer size string (e.g., "16M", "64M", "1G").
///
/// Supported suffixes:
/// - K/KB: kilobytes (1024 bytes)
/// - M/MB: megabytes (1024^2 bytes)
/// - G/GB: gigabytes (1024^3 bytes)
///
/// Returns an error if the value is outside the valid range (4KB - 1GB).
fn parse_buffer_size(s: &str) -> Result<usize, String> {
    let s = s.trim().to_uppercase();

    // Find where the numeric part ends and suffix begins
    let (num_str, suffix) = match s.find(|c: char| !c.is_ascii_digit()) {
        Some(idx) => s.split_at(idx),
        None => (s.as_str(), ""),
    };

    if num_str.is_empty() {
        return Err("Buffer size must start with a number (e.g., 16M, 64M, 1G)".to_string());
    }

    let base: usize = num_str
        .parse()
        .map_err(|_| format!("Invalid number: {}", num_str))?;

    let multiplier: usize = match suffix {
        "" => 1,
        "K" | "KB" => 1024,
        "M" | "MB" => 1024 * 1024,
        "G" | "GB" => 1024 * 1024 * 1024,
        _ => return Err(format!("Unknown suffix: {}. Use K, M, or G.", suffix)),
    };

    let size = base
        .checked_mul(multiplier)
        .ok_or_else(|| "Buffer size overflow".to_string())?;

    if size < MIN_BUFFER_SIZE {
        return Err(format!(
            "Buffer size {} is below minimum of 4KB ({})",
            format_buffer_size(size),
            MIN_BUFFER_SIZE
        ));
    }

    if size > MAX_BUFFER_SIZE {
        return Err(format!(
            "Buffer size {} exceeds maximum of 1GB ({})",
            format_buffer_size(size),
            MAX_BUFFER_SIZE
        ));
    }

    Ok(size)
}

/// Format a buffer size for display (e.g., 16777216 -> "16MB")
fn format_buffer_size(size: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = 1024 * 1024;
    const GB: usize = 1024 * 1024 * 1024;

    if size >= GB && size.is_multiple_of(GB) {
        format!("{}GB", size / GB)
    } else if size >= MB && size.is_multiple_of(MB) {
        format!("{}MB", size / MB)
    } else if size >= KB && size.is_multiple_of(KB) {
        format!("{}KB", size / KB)
    } else {
        format!("{} bytes", size)
    }
}

/// Hint that tells the user how to copy a directory. Error and warning messages share it.
const RECURSIVE_HINT: &str = "use --recursive/-R to copy directories";

/// Resolve source patterns into a list of source paths.
///
/// The list holds files. It also holds directories when `recursive` is true.
///
/// # Behavior
///
/// For each pattern:
/// 1. If the path exists as a literal file, use it directly (no glob expansion)
/// 2. If `recursive` is true and the path is a literal directory, keep it as given.
///    A symlink to a directory counts as a directory
/// 3. If `literal` is false and the path contains glob characters (*, ?, []),
///    expand the glob. Keep each matched file. Keep each matched directory when
///    `recursive` is true. Without `recursive`, skip each matched directory and
///    print a warning that names `--recursive`
/// 4. Otherwise, return an error (path doesn't exist or is neither a file nor an
///    allowed directory)
///
/// This "literal-first" approach (like `mv` and `cp`) allows filenames containing
/// glob characters (e.g., `[Artist Name] - Song.mp3`) to work without escaping.
///
/// # Arguments
///
/// * `patterns` - Paths that may be literal files, literal directories, or glob patterns
/// * `literal` - If true, disable glob expansion entirely (all paths treated as literals)
/// * `recursive` - If true, accept directories as sources. The caller copies each directory
///   itself, with everything in it
///
/// # Errors
///
/// Returns an error if:
/// - A glob pattern matches nothing that it can keep
/// - A literal path doesn't exist
/// - A literal path is a directory and `recursive` is false (the error names `--recursive`)
/// - A literal path is neither a file nor a directory
/// - Glob iteration encounters errors and nothing matched (the errors are collected into
///   the message)
///
/// Glob iteration errors are only a warning when the pattern also matched something.
fn resolve_sources(patterns: &[PathBuf], literal: bool, recursive: bool) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut glob_errors: Vec<String> = Vec::new();

    for pattern in patterns {
        // Check if literal path exists first (like `mv` does) - this allows paths
        // with glob characters (e.g., [brackets]) to work when they're literal filenames.
        // This single is_file() check avoids redundant syscalls in the common case.
        if pattern.is_file() {
            files.push(pattern.clone());
            continue;
        }

        // With --recursive, a literal directory is a source. Keep the path as given.
        // is_dir() follows a symlink on purpose. A later step decides what to do with it.
        if recursive && pattern.is_dir() {
            files.push(pattern.clone());
            continue;
        }

        let pattern_str = pattern.to_string_lossy();

        // Check if pattern contains glob characters (skip glob expansion if --literal is set)
        if !literal
            && (pattern_str.contains('*') || pattern_str.contains('?') || pattern_str.contains('['))
        {
            let glob_iter = glob::glob(&pattern_str)
                .with_context(|| format!("Invalid glob pattern '{}'", pattern_str))?;

            let mut matches = Vec::new();
            for entry in glob_iter {
                match entry {
                    Ok(path) => {
                        if path.is_file() || (recursive && path.is_dir()) {
                            matches.push(path);
                        } else if path.is_dir() {
                            // Without --recursive, a move would leave the directory behind
                            // and say nothing. Warn so the user sees it.
                            err_line!(
                                "Warning: Skipping directory '{}' ({RECURSIVE_HINT})",
                                path.display()
                            );
                        }
                    }
                    Err(e) => {
                        // Collect glob errors (e.g., permission denied) for reporting
                        glob_errors.push(format!("{}: {}", e.path().display(), e.error()));
                    }
                }
            }

            if matches.is_empty() {
                if glob_errors.is_empty() {
                    anyhow::bail!("No files match pattern '{}'", pattern_str);
                } else {
                    anyhow::bail!(
                        "No files match pattern '{}'. Errors encountered:\n  {}",
                        pattern_str,
                        glob_errors.join("\n  ")
                    );
                }
            }
            files.extend(matches);
        } else {
            // Literal path that doesn't exist as a file - provide specific error
            if !pattern.exists() {
                anyhow::bail!("Source '{}' does not exist", pattern.display());
            }
            // A directory needs --recursive. Any other kind of path is not a file.
            if pattern.is_dir() {
                anyhow::bail!(
                    "Source '{}' is a directory ({RECURSIVE_HINT})",
                    pattern.display()
                );
            }
            anyhow::bail!("Source '{}' is not a file", pattern.display());
        }
    }

    // Warn about glob errors even if we found some files
    if !glob_errors.is_empty() {
        err_line!(
            "Warning: Some paths could not be accessed during glob expansion:\n  {}",
            glob_errors.join("\n  ")
        );
    }

    // Note: Empty sources are handled upstream (args.paths.len() < 2 check),
    // so resolve_sources is never called with an empty slice.

    Ok(files)
}

/// The end of the warning for a node that prcp does not copy.
const SKIP_WARNING_TAIL: &str = "prcp copies only files, directories, and symlinks";

/// The headline of the error for a part of the source tree that prcp cannot read.
const WALK_ERROR_HEADLINE: &str =
    "Cannot read part of the source tree (use --continue-on-error to copy the rest):";

/// The failure text for a destination that exists and that prcp did not overwrite.
const SKIPPED_DESTINATION_EXISTS: &str = "Skipped (destination exists)";

/// The start of the failure text for a symlink that prcp could not recreate.
const SYMLINK_FAILURE: &str = "Failed to create symlink";

/// Create a symlink at `link` that points to `target`.
///
/// On Unix this calls the `symlink` system call. On other platforms it returns
/// an `Unsupported` error.
#[cfg(unix)]
fn recreate_symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// Create a symlink at `link` that points to `target`.
///
/// On Unix this calls the `symlink` system call. On other platforms it returns
/// an `Unsupported` error.
#[cfg(not(unix))]
fn recreate_symlink(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlinks are not supported on this platform",
    ))
}

/// Recreate one symlink at `link` and check the result.
///
/// Makes the parent directory when it is missing, creates the link, then reads
/// the link back. The function does not follow the link and does not replace an
/// existing node. The caller removes an existing destination first.
///
/// # Errors
///
/// Returns an error when the parent directory or the link cannot be created, when
/// the link cannot be read back, or when the link reads back with another target.
fn copy_symlink(target: &Path, link: &Path) -> Result<()> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).context("cannot create the parent directory")?;
    }
    recreate_symlink(target, link)?;
    let written = fs::read_link(link).context("cannot read the new link back")?;
    if written != target {
        anyhow::bail!(
            "the new link points to '{}' and not to '{}'",
            written.display(),
            target.display()
        );
    }
    Ok(())
}

/// Decide if prcp may overwrite an existing destination.
///
/// `--yes` allows it and `--skip-existing` refuses it. Without either flag, this
/// function pauses the key listener, leaves raw mode, and asks the user. Returns
/// true when the destination may be overwritten.
///
/// # Errors
///
/// Returns an error when prcp cannot write the prompt or read the answer.
fn confirm_overwrite(
    dest: &Path,
    args: &Args,
    raw_mode_guard: &mut RawModeGuard<'_>,
    input_active: &AtomicBool,
) -> Result<bool> {
    if args.yes {
        return Ok(true);
    }
    if args.skip_existing {
        return Ok(false);
    }

    raw_mode_guard.final_stop.wait_if_stopping();

    // Pause key listener while prompting
    input_active.store(true, Ordering::SeqCst);

    err_text!(
        "\nDestination '{}' already exists. Overwrite? (y/N): ",
        dest.display()
    );
    io::stderr().flush()?;

    // Temporarily disable raw mode for input (guard ensures restoration)
    raw_mode_guard.disable_temporarily();

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;

    // Re-enable raw mode and resume key listener
    raw_mode_guard.restore();
    input_active.store(false, Ordering::SeqCst);

    Ok(input.trim().eq_ignore_ascii_case("y"))
}

/// The question that lets a person stop the run before the first copy.
const CONTINUE_QUESTION: &str = "Continue? (y/N): ";

/// The message for a run that a person stopped at a question before the first copy.
const OPERATION_CANCELLED: &str = "Operation cancelled";

/// Ask the question that lets a person stop the run before the first copy.
///
/// Writes [`CONTINUE_QUESTION`] to `output`, then reads one line from `input`.
/// Only `y` or `Y` continues. Any other line, an empty line, and the end of the
/// input all stop the run, so the safe answer is the default.
///
/// # Errors
///
/// Returns an error when the question cannot be written or the answer cannot be read.
fn ask_to_continue(input: &mut impl io::BufRead, output: &mut impl Write) -> io::Result<bool> {
    write!(output, "{CONTINUE_QUESTION}")?;
    output.flush()?;
    let mut answer = String::new();
    input.read_line(&mut answer)?;
    Ok(answer.trim().eq_ignore_ascii_case("y"))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Validate flag combinations
    if args.rm && args.no_verify {
        anyhow::bail!("Cannot use --rm with --no-verify: verification is required to safely remove source files.");
    }

    if args.yes && args.skip_existing {
        anyhow::bail!(
            "Cannot use --yes with --skip-existing: these options are mutually exclusive."
        );
    }

    // Parse paths: all but last are sources, last is destination
    if args.paths.len() < 2 {
        anyhow::bail!("Usage: prcp <source>... <destination>\n\nAt least one source and a destination are required.");
    }

    let (source_paths, destination) = args.paths.split_at(args.paths.len() - 1);
    let destination = destination[0].clone();
    let source_paths: Vec<PathBuf> = source_paths.to_vec();

    // Resolve all source files (handles glob patterns)
    let sources = resolve_sources(&source_paths, args.literal, args.recursive)?;
    // Decide every destination before any copy starts
    let plan = CopyPlan::build(&sources, &destination, args.recursive)?;
    // A move must not touch what another operand checks or removes
    if args.rm {
        move_gate::refuse_overlapping_operands(&plan)?;
    }
    let total_files = plan.file_count();

    // Tell the user about each node that the plan skips, before any copy starts
    for skipped in plan.skipped() {
        err_line!(
            "Warning: Skipping '{}' ({}): {SKIP_WARNING_TAIL}",
            skipped.path.display(),
            skipped.reason
        );
    }

    // A part of the tree that prcp cannot read stops the run before any copy,
    // unless the user asks to copy the rest
    if !plan.walk_errors().is_empty() && !args.continue_on_error {
        let lines: String = plan
            .walk_errors()
            .iter()
            .map(|error| format!("\n  {}: {}", error.path.display(), error.message))
            .collect();
        anyhow::bail!("{WALK_ERROR_HEADLINE}{lines}");
    }

    // Show where each source of a recursive run lands, before the first copy. A
    // person at a terminal can then stop a run that would land in the wrong place.
    let action = if args.rm {
        landing::Action::Move
    } else {
        landing::Action::Copy
    };
    if let Some(preview) = landing::describe(&plan, action) {
        err_text!("{preview}");
        if !args.yes
            && io::stdin().is_terminal()
            && !ask_to_continue(&mut io::stdin().lock(), &mut io::stderr())?
        {
            out_line!("{OPERATION_CANCELLED}");
            return Ok(());
        }
    }

    // Warn about potentially dangerous combination
    if args.rm && args.continue_on_error && total_files > 1 && !args.yes {
        err_line!("Warning: Using --rm with --continue-on-error may result in partial moves.");
        err_line!("Some source files may be deleted while others remain if errors occur.");
        if !ask_to_continue(&mut io::stdin().lock(), &mut io::stderr())? {
            out_line!("{OPERATION_CANCELLED}");
            return Ok(());
        }
    }

    // Set up shutdown flag (can be reset if user declines cancellation)
    let shutdown = Arc::new(AtomicBool::new(false));

    // Set up key listener done flag (only set when operation is truly complete)
    let key_listener_done = Arc::new(AtomicBool::new(false));

    // Set up input active flag (pauses key listener while prompting user)
    let input_active = Arc::new(AtomicBool::new(false));

    // Set up pause/resume handling
    let paused = Arc::new(AtomicBool::new(false));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let shutdown_key_listener = shutdown.clone();
    let done_key_listener = key_listener_done.clone();
    let input_active_key_listener = input_active.clone();

    // Set up terminal width watcher for dynamic resize handling.
    // Uses the termbar library for consistent width detection and SIGWINCH handling.
    let term_width_watcher = TerminalWidthWatcher::new();
    let term_width_rx = term_width_watcher.receiver();

    // Read the stop signals from here on. The registration comes before the first copy, so
    // each copy has its cleanup. SIGINT is the backup of the key listener, for example when
    // raw mode does not capture Ctrl+C. The task runs until the process ends, because a
    // SIGHUP or a SIGTERM must also stop the final check.
    let final_stop = Arc::new(FinalStop::new(action));
    let stop_signals = register_stop_signals()
        .await
        .context("Cannot register the stop signals, so prcp cannot clean up after one")?;
    task::spawn(obey_stop_signals(
        stop_signals,
        shutdown.clone(),
        final_stop.clone(),
    ));
    let control = RunControl {
        input_active: input_active.clone(),
        final_stop: final_stop.clone(),
    };

    // Spawn SIGWINCH signal handler for terminal resize (Unix only).
    // This catches resize events even when raw mode is disabled (multi-file mode).
    // In single-file mode (raw mode enabled), crossterm's Event::Resize may also
    // fire; watch channels handle duplicate updates gracefully.
    //
    // Uses channel-based shutdown for clean termination without polling overhead.
    // Wrapped in Option because we may consume it in an early exit path.
    let (resize_shutdown_tx, resize_shutdown_rx) = oneshot::channel();
    let mut resize_shutdown_tx = Some(resize_shutdown_tx);
    let resize_task = term_width_watcher.spawn_sigwinch_handler_with_shutdown(resize_shutdown_rx);

    // Clone sender for key_task to handle crossterm Event::Resize
    let term_width_tx_key = term_width_watcher.sender().clone();

    // Start the key listener. It blocks in each wait for a key, so it has a thread of its own
    // and does not keep a worker thread from the task that reads the stop signals.
    let (key_listener_alive, key_listener_ended) = oneshot::channel::<()>();
    std::thread::spawn(move || {
        // The drop of this end tells the run that the listener ended.
        let _alive = key_listener_alive;
        loop {
            // Only exit when operation is truly complete (not just when user pressed Ctrl+C)
            if done_key_listener.load(Ordering::SeqCst) {
                break;
            }

            // Skip event reading while user is being prompted for input
            // This prevents the key listener from consuming keystrokes meant for stdin.
            // Also skip it in the background, where the keys are for a different program.
            if input_active_key_listener.load(Ordering::SeqCst) || !terminal::is_usable() {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }

            // Poll with 150ms timeout to balance CPU usage and key responsiveness.
            // This provides acceptable latency for Ctrl+C and pause toggle while
            // still reducing idle CPU consumption compared to shorter intervals.
            // Handles both key events (pause/cancel) and resize events (terminal width).
            // An error means that the terminal gives no keys, and a new poll gives it again.
            let Ok(has_event) = event::poll(Duration::from_millis(150)) else {
                break;
            };
            if has_event {
                if let Ok(event) = event::read() {
                    match event {
                        Event::Key(key_event) => match key_event.code {
                            KeyCode::Char(' ') => {
                                let _ = tx.send(());
                            }
                            KeyCode::Char('c')
                                if key_event.modifiers.contains(KeyModifiers::CONTROL) =>
                            {
                                // Just set the flag, don't break - user may decline cancellation
                                shutdown_key_listener.store(true, Ordering::SeqCst);
                            }
                            _ => {}
                        },
                        Event::Resize(width, _) => {
                            // Update terminal width for progress bar resizing
                            let _ = term_width_tx_key.send(width);
                        }
                        _ => {}
                    }
                }
            }
        }
    });

    // Enable raw mode for keyboard input (uses RAII guard for safety)
    // Only enable for single-file copies - raw mode breaks indicatif's MultiProgress
    // because \n doesn't include \r in raw mode, causing progress bars to scroll.
    // For multi-file copies, Ctrl+C still works via terminal SIGINT.
    let mut raw_mode_guard = if plan.is_single_file() {
        RawModeGuard::new(&final_stop)
    } else {
        RawModeGuard::disabled(&final_stop)
    };

    // Set up multi-progress display
    let multi = MultiProgress::new();

    // Get initial terminal width for progress bar styles
    let initial_width = *term_width_rx.borrow();

    // Calculate total bytes upfront for batch progress (only for multiple files)
    let verify_enabled = !args.no_verify;
    let total_batch_bytes = if total_files > 1 {
        // Calculate total batch work; if it fails, we'll continue without the batch progress bar
        calculate_total_batch_bytes(&plan.file_sources(), verify_enabled).ok()
    } else {
        None
    };

    // Track current total batch work (may decrease if files are skipped)
    let mut current_total_batch_bytes = total_batch_bytes.unwrap_or(0);
    let mut batch_bytes_processed = 0_u64;

    // Combined batch progress bar (only shown for multiple files)
    // Shows both file count and byte progress in a single bar to avoid
    // raw mode conflicts with multiple progress bars
    let batch_pb = if total_files > 1 && total_batch_bytes.is_some() {
        // Configure progress bar fully before adding to MultiProgress to minimize redraws
        // Show file count initially - speed/ETA will show once progress starts
        let initial_msg = format!("(0/{})", total_files);
        let pb = ProgressBar::new(current_total_batch_bytes)
            .with_style(
                ProgressStyleBuilder::batch()
                    .build(initial_width)
                    .map_err(|e| anyhow::anyhow!("{}", e))?,
            )
            .with_prefix("Batch")
            .with_message(initial_msg);
        Some(multi.add(pb))
    } else {
        None
    };

    // Track failures for --continue-on-error mode
    let mut failures: Vec<(PathBuf, String)> = Vec::new();
    // Track files skipped due to --skip-existing (not counted as failures)
    let mut skipped_existing: Vec<PathBuf> = Vec::new();
    // With --continue-on-error, a part of the tree that prcp cannot read is a failure
    for error in plan.walk_errors() {
        failures.push((
            error.path.clone(),
            format!("Cannot read: {}", error.message),
        ));
    }
    let mut successful_copies = 0_u64;
    let mut total_bytes_copied = 0_u64;
    let mut total_copy_duration = Duration::ZERO;
    let mut total_verify_duration = Duration::ZERO;

    // Track early exit errors (for proper cleanup before returning)
    let mut early_exit_error: Option<String> = None;

    // Track a stop before the end of the plan (cancel, declined prompt, or fatal error)
    let mut stopped_early = false;

    // Track completed files for batch progress display
    let mut completed_files = 0_usize;

    // The ledger holds what the loop proved, and a snapshot of the destination as the
    // copy finds it. The final check after the loop compares both with the tree.
    let mut ledger = RunLedger::new(&plan, action);

    // Run each plan entry. The plan lists every directory before its contents.
    for (index, entry) in plan.entries().iter().enumerate() {
        // Check for shutdown
        if shutdown.load(Ordering::SeqCst) {
            err_line!("\nCopy cancelled by user");
            stopped_early = true;
            break;
        }

        // A destination path that somebody else made, changed, or removed after the
        // snapshot is not prcp's to write over. Stop, or go on with the next entry.
        if let Some(change) = ledger.change_before_copy(index) {
            if entry.kind == EntryKind::File {
                if let (Some(pb), Ok(metadata)) = (&batch_pb, fs::metadata(&entry.source)) {
                    current_total_batch_bytes = current_total_batch_bytes
                        .saturating_sub(batch_bytes_of(metadata.len(), verify_enabled));
                    pb.set_length(current_total_batch_bytes);
                }
            }
            if args.continue_on_error {
                failures.push((entry.source.clone(), change.to_string()));
                continue;
            }
            early_exit_error = Some(change.to_string());
            stopped_early = true;
            break;
        }

        // Make the directory. A file entry makes its own parent, so this keeps empty ones.
        if entry.kind == EntryKind::Directory {
            if let Err(e) = fs::create_dir_all(&entry.destination) {
                if args.continue_on_error {
                    failures.push((
                        entry.source.clone(),
                        format!("Failed to create directory: {}", e),
                    ));
                    continue;
                }
                early_exit_error = Some(format!(
                    "Failed to create directory '{}': {}",
                    entry.destination.display(),
                    e
                ));
                stopped_early = true;
                break;
            }
            ledger.record_directory(index);
            continue;
        }
        // Recreate the symlink. prcp never follows it, so a link that points nowhere copies too.
        if let EntryKind::Symlink { target } = &entry.kind {
            let dest = &entry.destination;
            if fs::symlink_metadata(dest).is_ok() {
                if !confirm_overwrite(dest, &args, &mut raw_mode_guard, &input_active)? {
                    if args.skip_existing {
                        skipped_existing.push(entry.source.clone());
                        ledger.record_existing_kept(index);
                    } else {
                        failures
                            .push((entry.source.clone(), SKIPPED_DESTINATION_EXISTS.to_string()));
                    }
                    continue;
                }
                if let Err(e) = fs::remove_file(dest) {
                    let error_msg =
                        format!("{SYMLINK_FAILURE}: cannot replace the destination: {e}");
                    if args.continue_on_error {
                        failures.push((entry.source.clone(), error_msg));
                        continue;
                    }
                    early_exit_error = Some(format!("{error_msg} ('{}')", dest.display()));
                    stopped_early = true;
                    break;
                }
            }
            match copy_symlink(target, dest) {
                Ok(()) => {
                    ledger.record_symlink(index);
                    if !args.quiet {
                        let _ = multi.println(format!(
                            "{} link '{}' -> '{}'",
                            "ok".green(),
                            dest.display(),
                            target.display()
                        ));
                    }
                }
                Err(e) => {
                    let error_msg = format!("{SYMLINK_FAILURE}: {e}");
                    if args.continue_on_error {
                        failures.push((entry.source.clone(), error_msg));
                        continue;
                    }
                    early_exit_error = Some(format!("{error_msg} ('{}')", dest.display()));
                    stopped_early = true;
                    break;
                }
            }
            continue;
        }
        if entry.kind != EntryKind::File {
            continue;
        }
        let source = &entry.source;
        let dest_path = entry.destination.clone();

        // Get file metadata
        let metadata = match fs::metadata(source) {
            Ok(m) => m,
            Err(e) => {
                let error_msg = format!("Failed to read metadata: {}", e);
                if args.continue_on_error {
                    failures.push((source.clone(), error_msg));
                    // Note: We can't reduce batch total here since we don't know the file size
                    // The total was calculated from source files that could be read, so if
                    // metadata fails now, it may not have been included in the first place
                    continue;
                } else {
                    anyhow::bail!("Failed to read metadata for '{}': {}", source.display(), e);
                }
            }
        };
        let file_size = metadata.len();
        let source_stamp = FileStamp::from_metadata(&metadata);

        // Calculate bytes this file contributes to batch work (copy + optional verify)
        let file_batch_bytes = batch_bytes_of(file_size, verify_enabled);

        // Check if destination exists
        if dest_path.exists() {
            let should_overwrite =
                confirm_overwrite(&dest_path, &args, &mut raw_mode_guard, &input_active)?;

            if !should_overwrite {
                // When --skip-existing is used, track as skipped (not a failure)
                // Otherwise, track as a failure or cancel the operation
                if args.skip_existing {
                    skipped_existing.push(source.clone());
                    ledger.record_existing_kept(index);
                    // Reduce batch total for skipped file
                    if let Some(ref pb) = batch_pb {
                        current_total_batch_bytes =
                            current_total_batch_bytes.saturating_sub(file_batch_bytes);
                        pb.set_length(current_total_batch_bytes);
                    }
                    continue;
                } else if args.continue_on_error || total_files > 1 {
                    let error_msg = SKIPPED_DESTINATION_EXISTS.to_string();
                    failures.push((source.clone(), error_msg));
                    // Reduce batch total for skipped file
                    if let Some(ref pb) = batch_pb {
                        current_total_batch_bytes =
                            current_total_batch_bytes.saturating_sub(file_batch_bytes);
                        pb.set_length(current_total_batch_bytes);
                    }
                    continue;
                } else {
                    out_line!("Copy cancelled");
                    stopped_early = true;
                    break;
                }
            }
        }

        // Create parent directories if needed
        if let Some(parent) = dest_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                let error_msg = format!("Failed to create directory: {}", e);
                if args.continue_on_error {
                    failures.push((source.clone(), error_msg));
                    // Reduce batch total for skipped file
                    if let Some(ref pb) = batch_pb {
                        current_total_batch_bytes =
                            current_total_batch_bytes.saturating_sub(file_batch_bytes);
                        pb.set_length(current_total_batch_bytes);
                    }
                    continue;
                } else {
                    anyhow::bail!(
                        "Failed to create destination directory for '{}': {}",
                        dest_path.display(),
                        e
                    );
                }
            }
        }

        // Create per-file progress bar
        let filename = source
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| source.display().to_string());

        // Configure progress bar fully before adding to MultiProgress to minimize redraws
        let current_width = *term_width_rx.borrow();
        let file_pb = multi.add(
            ProgressBar::new(file_size).with_style(
                ProgressStyleBuilder::copy(&filename)
                    .build(current_width)
                    .map_err(|e| anyhow::anyhow!("{}", e))?,
            ),
        );

        // Perform the copy. A final stop removes the destination file until its check has a
        // result, because a file that no check proved looks like a complete one.
        let destination_watch = final_stop.watch_destination();
        let result = copy_with_progress(
            source,
            &dest_path,
            &file_pb,
            &filename,
            paused.clone(),
            shutdown.clone(),
            &control,
            &mut rx,
            &term_width_rx,
            args.buffer_size,
            args.sequential,
            !args.no_buffer_pool,
        )
        .await;

        file_pb.finish_and_clear();
        multi.remove(&file_pb);

        match result {
            Ok(copy_result) => {
                successful_copies += 1;
                total_bytes_copied += copy_result.bytes_copied;
                total_copy_duration += copy_result.copy_duration;

                // Update batch progress for completed copy
                batch_bytes_processed =
                    batch_bytes_processed.saturating_add(copy_result.bytes_copied);
                if let Some(ref pb) = batch_pb {
                    pb.set_position(batch_bytes_processed);
                }

                // Build stats for this file
                let copy_speed = format_speed(copy_result.bytes_copied, copy_result.copy_duration);
                let copy_time = format_duration(copy_result.copy_duration);

                // Verify by default (unless --no-verify)
                // Cancellation prompt and resume happen inside verify_destination now
                let verify_outcome = if !args.no_verify {
                    match verify_destination(
                        &dest_path,
                        &copy_result.source_hash,
                        &multi,
                        &shutdown,
                        &control,
                        &term_width_rx,
                        args.buffer_size,
                    ) {
                        Ok(verify_result) => {
                            total_verify_duration += verify_result.verify_duration;
                            let verify_speed = format_speed(
                                copy_result.bytes_copied,
                                verify_result.verify_duration,
                            );
                            let verify_time = format_duration(verify_result.verify_duration);

                            // Update batch progress for completed verification
                            batch_bytes_processed =
                                batch_bytes_processed.saturating_add(copy_result.bytes_copied);
                            if let Some(ref pb) = batch_pb {
                                pb.set_position(batch_bytes_processed);
                            }

                            VerifyOutcome::Passed {
                                speed: verify_speed,
                                time: verify_time,
                            }
                        }
                        Err(VerifyError::Cancelled) => {
                            // User already confirmed cancellation via prompt inside verify_destination
                            if let Err(e) = fs::remove_file(&dest_path) {
                                err_line!("Warning: Failed to remove destination file: {}", e);
                            } else {
                                err_line!("Destination file deleted.");
                            }
                            // Reduce batch total since verify won't complete
                            if let Some(ref pb) = batch_pb {
                                current_total_batch_bytes =
                                    current_total_batch_bytes.saturating_sub(file_size);
                                pb.set_length(current_total_batch_bytes);
                            }
                            if args.continue_on_error {
                                failures.push((
                                    source.clone(),
                                    "Verification cancelled by user".to_string(),
                                ));
                                VerifyOutcome::Failed
                            } else {
                                early_exit_error =
                                    Some("Verification cancelled by user".to_string());
                                VerifyOutcome::Failed
                            }
                        }
                        Err(VerifyError::Failed(error_msg)) => {
                            err_line!("\n{}", error_msg);
                            // Reduce batch total since verify failed
                            if let Some(ref pb) = batch_pb {
                                current_total_batch_bytes =
                                    current_total_batch_bytes.saturating_sub(file_size);
                                pb.set_length(current_total_batch_bytes);
                            }
                            if args.continue_on_error {
                                failures.push((source.clone(), error_msg));
                            } else {
                                early_exit_error = Some(error_msg);
                            }
                            VerifyOutcome::Failed
                        }
                    }
                } else {
                    VerifyOutcome::Skipped
                };

                // Exit early if verification was cancelled (cleanup will happen at end of main)
                if early_exit_error.is_some() {
                    stopped_early = true;
                    break;
                }

                // Update completed file count and batch progress message
                if matches!(
                    verify_outcome,
                    VerifyOutcome::Passed { .. } | VerifyOutcome::Skipped
                ) {
                    completed_files += 1;
                    if let Some(ref pb) = batch_pb {
                        pb.set_message(format!("({}/{})", completed_files, total_files));
                    }
                }

                // Record the copy and how the loop proved it. The final check compares the
                // record with the tree, and a move removes a source only after a Blake3 check.
                match verify_outcome {
                    VerifyOutcome::Passed { .. } => {
                        ledger.record_file(index, source_stamp, Verification::Passed);
                    }
                    VerifyOutcome::Skipped => {
                        ledger.record_file(index, source_stamp, Verification::Skipped);
                    }
                    VerifyOutcome::Failed => {}
                }
                drop(destination_watch);

                // Print per-file stats (unless quiet mode, but always show problems)
                let is_problem = matches!(verify_outcome, VerifyOutcome::Failed);

                if !args.quiet || is_problem {
                    let status = match &verify_outcome {
                        VerifyOutcome::Failed => "fail".red(),
                        _ => "ok".green(),
                    };

                    let line = match &verify_outcome {
                        VerifyOutcome::Passed { speed, time, .. } => {
                            format!(
                                "{} {} -> '{}' ({}, copy: {} @ {}, verify: {} @ {})",
                                status,
                                filename,
                                dest_path.display(),
                                HumanBytes(copy_result.bytes_copied),
                                copy_time,
                                copy_speed,
                                time,
                                speed
                            )
                        }
                        VerifyOutcome::Skipped | VerifyOutcome::Failed => {
                            // --no-verify was used, or verification failed (error already printed)
                            format!(
                                "{} {} -> '{}' ({}, {} @ {})",
                                status,
                                filename,
                                dest_path.display(),
                                HumanBytes(copy_result.bytes_copied),
                                copy_time,
                                copy_speed
                            )
                        }
                    };
                    let _ = multi.println(line);
                }
            }
            Err(e) => {
                let error_msg = format!("{}", e);
                if args.continue_on_error {
                    failures.push((source.clone(), error_msg));
                    // Reduce batch total for failed copy (both copy and verify bytes if applicable)
                    if let Some(ref pb) = batch_pb {
                        current_total_batch_bytes =
                            current_total_batch_bytes.saturating_sub(file_batch_bytes);
                        pb.set_length(current_total_batch_bytes);
                    }
                } else {
                    // Clean up and bail (raw mode cleaned up by RawModeGuard on drop)
                    key_listener_done.store(true, Ordering::SeqCst);
                    drop(resize_shutdown_tx.take()); // Signal resize task to exit
                    drop(raw_mode_guard); // Explicitly drop to restore terminal before cleanup
                    if let Some(ref pb) = batch_pb {
                        pb.finish_and_clear();
                    }
                    wait_for_key_listener(key_listener_ended).await;
                    let _ = resize_task.await;
                    anyhow::bail!("Failed to copy '{}': {}", source.display(), e);
                }
            }
        }
    }

    // Set the directory permissions last, so a read-only source directory does not
    // stop the copy of its contents. A run that stopped early leaves them as they are.
    if !stopped_early {
        for (path, error) in plan.apply_directory_permissions() {
            err_line!(
                "Warning: Cannot set the permissions of '{}': {}",
                path.display(),
                error
            );
        }
    }

    // Signal key listener to exit (operation complete)
    key_listener_done.store(true, Ordering::SeqCst);
    drop(resize_shutdown_tx.take()); // Signal resize task to exit

    // Restore terminal state (drop the guard to disable raw mode)
    drop(raw_mode_guard);

    // Finish progress bar
    if let Some(pb) = batch_pb {
        pb.finish_and_clear();
    }

    // Wait for background tasks to finish
    wait_for_key_listener(key_listener_ended).await;
    let _ = resize_task.await;

    // Final check: walk the source and the destination again, and report each change
    // that prcp did not make. With --rm, the gate then removes the originals of each
    // source that passed. A run that stopped early checks nothing and removes nothing.
    // A SIGHUP or a SIGTERM during the check ends the process with no source removed. One
    // during the removal waits for its end, so no source is left in two parts.
    let mut run_report = None;
    if stopped_early {
        if args.rm {
            err_line!("{NO_SOURCE_REMOVED_AFTER_STOP}");
        }
    } else {
        let checked = ledger.check();
        let removal = final_stop.start_removal();
        let report = checked.finish(&removal);
        let errors = report.error_lines();
        let moved = (!args.quiet && !report.removed.is_empty()).then(|| {
            format!(
                "Moved {} source(s): removed the originals after verification.",
                report.removed.len()
            )
        });
        removal.end(&[errors.as_slice(), moved.as_slice()].concat());
        for line in &errors {
            err_line!("{line}");
        }
        if let Some(line) = moved {
            out_line!("{line}");
        }
        run_report = Some(report);
    }

    // Check for early exit error (set during verification cancellation)
    if let Some(error_msg) = early_exit_error {
        anyhow::bail!("{}", error_msg);
    }

    // Print summary for multiple files
    if total_files > 1 {
        if successful_copies > 0 {
            let copy_speed = format_speed(total_bytes_copied, total_copy_duration);
            let copy_time = format_duration(total_copy_duration);

            // Show verify stats only if verification was enabled AND at least one
            // verification succeeded. If verification was enabled but all failed,
            // total_verify_duration remains ZERO and we skip verify stats (the per-file
            // output already showed the failures).
            if !args.no_verify && total_verify_duration > Duration::ZERO {
                let verify_speed = format_speed(total_bytes_copied, total_verify_duration);
                let verify_time = format_duration(total_verify_duration);
                out_line!(
                    "\n{} Copied {} of {} files ({}, copy: {} @ {}, verify: {} @ {})",
                    "Summary:".bold(),
                    successful_copies,
                    total_files,
                    HumanBytes(total_bytes_copied),
                    copy_time,
                    copy_speed,
                    verify_time,
                    verify_speed
                );
            } else {
                // Either --no-verify was used, or all verifications failed
                out_line!(
                    "\n{} Copied {} of {} files ({}, {} @ {})",
                    "Summary:".bold(),
                    successful_copies,
                    total_files,
                    HumanBytes(total_bytes_copied),
                    copy_time,
                    copy_speed
                );
            }
        } else {
            // All copies failed - show summary without timing stats
            out_line!("\n{} Copied 0 of {} files", "Summary:".bold(), total_files);
        }
    }

    // Report skipped files (when using --skip-existing)
    if !skipped_existing.is_empty() {
        out_line!(
            "\nSkipped {} file(s) (already exist):",
            skipped_existing.len()
        );
        for path in &skipped_existing {
            let filename = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            out_line!("  {}", filename);
        }
    }

    // Report failures
    if !failures.is_empty() {
        err_line!("\nFailures ({}):", failures.len());
        for (path, error) in &failures {
            err_line!("  {}: {}", path.display(), error);
        }
        anyhow::bail!("{} file(s) failed to copy", failures.len());
    }

    // A run whose final check found a problem never ends in success.
    if let Some(report) = run_report.filter(|report| !report.is_complete()) {
        anyhow::bail!("{}", report.summary());
    }

    Ok(())
}

/// A Blake3 hash value.
///
/// This newtype wrapper provides type safety to ensure we don't accidentally
/// confuse hash values with other byte arrays, and provides convenient methods
/// for hash operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Blake3Hash(blake3::Hash);

impl Blake3Hash {
    /// Convert the hash to a hexadecimal string representation.
    fn to_hex(self) -> String {
        self.0.to_hex().to_string()
    }
}

impl From<blake3::Hash> for Blake3Hash {
    fn from(hash: blake3::Hash) -> Self {
        Self(hash)
    }
}

/// Result of a copy operation, including bytes copied, source hash, and timing
struct CopyResult {
    bytes_copied: u64,
    source_hash: Blake3Hash,
    copy_duration: Duration,
}

/// Result of a verification operation, including timing information
struct VerifyResult {
    verify_duration: Duration,
}

/// Error type for verification operations.
///
/// Distinguishes between user cancellation (Ctrl+C) and actual verification
/// failures, allowing different handling for each case.
enum VerifyError {
    /// User cancelled verification with Ctrl+C
    Cancelled,
    /// Verification failed (hash mismatch, I/O error, etc.)
    Failed(String),
}

/// Outcome of the verification step for a file copy.
///
/// This enum makes the verification semantics explicit rather than using
/// a confusing tuple of `(Option<stats>, bool)` where `true` could mean
/// either "verification passed" or "verification was skipped".
enum VerifyOutcome {
    /// Verification was performed and succeeded, includes timing stats for display
    Passed { speed: String, time: String },
    /// Verification was skipped (--no-verify flag)
    Skipped,
    /// Verification was performed but failed
    Failed,
}

/// Message sent from reader thread to writer task in parallel copy mode.
///
/// This enum is used for communication over a bounded channel between
/// the dedicated reader thread and the async writer task.
enum CopyMessage {
    /// Data chunk with buffer and bytes_read
    Data(Vec<u8>, usize),
    /// End of file reached
    Eof,
    /// Read error occurred
    Error(String),
}

/// Calculate Blake3 hash of a file with optional progress indicator, cancellation, and resize support.
///
/// If `shutdown` is provided and becomes true during calculation, the behavior depends
/// on whether `control` is also provided:
/// - With `control`: Prompts user to confirm cancellation. If declined, resets
///   shutdown flag and resumes hashing from current position (state preserved).
/// - Without `control`: Returns error immediately for caller to handle.
///
/// If `term_width_rx` and `filename` are provided, the progress bar style will be
/// updated when the terminal is resized.
fn calculate_file_hash(
    path: &Path,
    pb: Option<&ProgressBar>,
    shutdown: Option<&Arc<AtomicBool>>,
    control: Option<&RunControl>,
    term_width_rx: Option<&watch::Receiver<u16>>,
    filename: Option<&str>,
    buffer_size: usize,
) -> Result<Blake3Hash> {
    let mut file = File::open(path).context("Failed to open file for hash verification")?;

    // Hint sequential read pattern for better kernel read-ahead
    hint_sequential_io(&file);

    let mut hasher = blake3::Hasher::new();
    let mut buffer = create_uninit_buffer(buffer_size);
    let mut bytes_hashed = 0_u64;

    // Track last terminal width for resize detection
    let mut last_width = term_width_rx.map(|rx| *rx.borrow());

    // Throttle UI updates to 5 per second max (every 200ms)
    const UPDATE_INTERVAL: Duration = Duration::from_millis(200);
    // Check time every 8 iterations to reduce Instant::now() overhead.
    // With the default 16MB buffer, this checks every ~128MB. With smaller buffers
    // (e.g., 4KB), checks are more frequent (~32KB) but overhead remains acceptable.
    const TIME_CHECK_INTERVAL: u32 = 8;
    let mut last_update = Instant::now();
    let mut iteration_count: u32 = 0;

    loop {
        // Check for cancellation before each read (keep responsive)
        if let Some(shutdown_flag) = shutdown {
            if shutdown_flag.load(Ordering::SeqCst) {
                // If we have control, prompt user (verification case with resume support)
                if let Some(control) = control {
                    if prompt_cancel_verification(path, control) {
                        // User confirmed cancellation
                        anyhow::bail!("Verification cancelled by user");
                    }
                    // User declined - reset flag and resume
                    shutdown_flag.store(false, Ordering::SeqCst);
                    if let Some(progress) = pb {
                        progress.set_message("Resuming...");
                    }
                } else {
                    // No control = just bail (copy hashing case)
                    anyhow::bail!("Verification cancelled by user");
                }
            }
        }

        let bytes_read = file.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }

        hasher.update(&buffer[..bytes_read]);
        bytes_hashed += bytes_read as u64;
        iteration_count = iteration_count.wrapping_add(1);

        // Throttle UI updates - only check time every N iterations to reduce overhead
        if iteration_count.is_multiple_of(TIME_CHECK_INTERVAL) {
            let now = Instant::now();
            if now.duration_since(last_update) >= UPDATE_INTERVAL {
                last_update = now;

                // Check for terminal resize and update progress bar style
                if let (Some(rx), Some(progress), Some(fname), Some(prev_width)) =
                    (term_width_rx, pb, filename, last_width.as_mut())
                {
                    let current_width = *rx.borrow();
                    if current_width != *prev_width {
                        *prev_width = current_width;
                        if let Ok(style) = ProgressStyleBuilder::verify(fname).build(current_width)
                        {
                            progress.set_style(style);
                        }
                    }
                }

                if let Some(progress) = pb {
                    progress.set_position(bytes_hashed);
                }
            }
        }
    }

    // Final progress update to ensure we show 100%
    if let Some(progress) = pb {
        progress.set_position(bytes_hashed);
    }

    Ok(Blake3Hash::from(hasher.finalize()))
}

/// Return the bytes that one file adds to the batch work: one read to copy it, and one
/// more to verify it when verification is on.
fn batch_bytes_of(file_size: u64, verify_enabled: bool) -> u64 {
    if verify_enabled {
        file_size.saturating_mul(2)
    } else {
        file_size
    }
}

/// Calculate total bytes to process from all source files.
///
/// Returns the sum of all file sizes. If verification is enabled, the total work
/// is doubled since each byte needs to be read twice (once for copy, once for verify).
///
/// Returns an error if any source file's metadata cannot be read.
fn calculate_total_batch_bytes(sources: &[PathBuf], verify_enabled: bool) -> Result<u64> {
    let mut total_bytes = 0_u64;
    for source in sources {
        let metadata = fs::metadata(source)
            .with_context(|| format!("Failed to read metadata for '{}'", source.display()))?;
        total_bytes = total_bytes.saturating_add(metadata.len());
    }
    // If verification is enabled, we read each byte twice
    if verify_enabled {
        total_bytes = total_bytes.saturating_mul(2);
    }
    Ok(total_bytes)
}

/// Format a duration in a human-readable way (e.g., "1.23s", "45.6ms")
fn format_duration(duration: Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs >= 1.0 {
        format!("{:.2}s", secs)
    } else {
        format!("{:.1}ms", secs * 1000.0)
    }
}

/// Calculate and format transfer speed as bytes per second.
///
/// Handles edge cases including zero duration and potential overflow
/// when converting from f64 to u64.
#[expect(
    clippy::cast_precision_loss,
    reason = "precision loss is acceptable for human-readable display"
)]
fn format_speed(bytes: u64, duration: Duration) -> String {
    // Use Duration's is_zero() instead of floating-point equality comparison
    if duration.is_zero() {
        return "instant".to_string();
    }
    let bytes_per_sec = bytes as f64 / duration.as_secs_f64();
    // Clamp to u64::MAX to prevent overflow when casting from f64.
    // We also handle negative values (which shouldn't occur) by treating them as 0.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the surrounding branches clamp the value to 0..=u64::MAX before this cast"
    )]
    let bytes_per_sec_u64 = if bytes_per_sec <= 0.0 {
        0
    } else if bytes_per_sec >= u64::MAX as f64 {
        u64::MAX
    } else {
        bytes_per_sec as u64
    };
    format!("{}/s", HumanBytes(bytes_per_sec_u64))
}

/// Verify destination matches the expected hash.
///
/// This function performs Blake3 hash verification to ensure the copy was
/// successful. Returns `Ok(VerifyResult)` on success, or `Err(VerifyError)`
/// if verification fails or is cancelled.
///
/// Shows a progress bar for the hash verification process.
/// Supports cancellation via Ctrl+C through the shutdown flag. If cancelled,
/// prompts user to confirm deletion - if declined, verification resumes from
/// the current position without restarting.
/// Supports dynamic resize through the terminal width watch channel.
fn verify_destination(
    destination: &Path,
    expected_hash: &Blake3Hash,
    multi: &MultiProgress,
    shutdown: &Arc<AtomicBool>,
    control: &RunControl,
    term_width_rx: &watch::Receiver<u16>,
    buffer_size: usize,
) -> Result<VerifyResult, VerifyError> {
    let start_time = Instant::now();

    // Get file size for progress bar
    let file_size = fs::metadata(destination)
        .map_err(|e| VerifyError::Failed(format!("Failed to get destination metadata: {}", e)))?
        .len();

    // Create progress bar for hash verification
    let filename = destination
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| destination.display().to_string());

    // Configure progress bar fully before adding to MultiProgress to minimize redraws
    let current_width = *term_width_rx.borrow();
    let style = ProgressStyleBuilder::verify(&filename)
        .build(current_width)
        .map_err(|e| VerifyError::Failed(format!("Failed to create progress bar: {}", e)))?;
    let pb = multi.add(ProgressBar::new(file_size).with_style(style));

    // Calculate destination hash with progress (supports cancellation with resume and resize)
    let dest_hash = calculate_file_hash(
        destination,
        Some(&pb),
        Some(shutdown),
        Some(control),
        Some(term_width_rx),
        Some(&filename),
        buffer_size,
    )
    .map_err(|e| {
        pb.finish_and_clear();
        let error_msg = e.to_string();
        if error_msg.contains("cancelled") {
            VerifyError::Cancelled
        } else {
            VerifyError::Failed(format!("Failed to verify destination: {}", e))
        }
    })?;

    pb.finish_and_clear();
    multi.remove(&pb);

    // Verify hashes match
    if *expected_hash != dest_hash {
        return Err(VerifyError::Failed(format!(
            "Hash mismatch!\n  Expected: {}\n  Got:      {}",
            expected_hash.to_hex(),
            dest_hash.to_hex()
        )));
    }

    let verify_duration = start_time.elapsed();
    Ok(VerifyResult { verify_duration })
}

/// Prompt user to confirm copy cancellation.
///
/// Returns true if user confirms cancellation, false to continue.
/// Uses crossterm event reading to capture Ctrl+C as a key event (not SIGINT).
/// Pressing Ctrl+C at this prompt is treated as confirmation to cancel.
fn prompt_cancel_copy(destination: &Path, control: &RunControl) -> bool {
    control.final_stop.wait_if_stopping();

    // Pause key listener while we handle input ourselves
    control.input_active.store(true, Ordering::SeqCst);

    // Disable raw mode temporarily to print prompt with proper line handling
    let _ = crossterm::terminal::disable_raw_mode();
    err_text!(
        "\nCancel copy? Partial file '{}' will be deleted. (y/N): ",
        destination.display()
    );
    let _ = io::stderr().flush();

    // Re-enable raw mode to capture Ctrl+C as key event (not SIGINT)
    control.final_stop.enable_raw_mode();

    // Read user response using crossterm events
    let confirmed = read_yes_no_with_ctrlc(&control.final_stop);

    // Resume key listener
    control.input_active.store(false, Ordering::SeqCst);

    confirmed
}

/// Prompt user to confirm verification cancellation.
///
/// Returns true if user confirms cancellation, false to continue/resume.
/// Uses crossterm event reading to capture Ctrl+C as a key event (not SIGINT).
/// Pressing Ctrl+C at this prompt is treated as confirmation to cancel.
fn prompt_cancel_verification(destination: &Path, control: &RunControl) -> bool {
    control.final_stop.wait_if_stopping();

    // Pause key listener while we handle input ourselves
    control.input_active.store(true, Ordering::SeqCst);

    // Disable raw mode temporarily to print prompt with proper line handling
    let _ = crossterm::terminal::disable_raw_mode();
    err_text!(
        "\nCancel verification? File '{}' will be deleted. (y/N): ",
        destination.display()
    );
    let _ = io::stderr().flush();

    // Re-enable raw mode to capture Ctrl+C as key event (not SIGINT)
    control.final_stop.enable_raw_mode();

    // Read user response using crossterm events
    let confirmed = read_yes_no_with_ctrlc(&control.final_stop);

    // Resume key listener
    control.input_active.store(false, Ordering::SeqCst);

    confirmed
}

/// Read a yes/no response using crossterm events.
/// Returns true for 'y'/'Y' or Ctrl+C, false for any other input followed by Enter.
fn read_yes_no_with_ctrlc(final_stop: &FinalStop) -> bool {
    let mut input = String::new();

    loop {
        if event::poll(Duration::from_millis(100)).unwrap_or(false) {
            if let Ok(Event::Key(key_event)) = event::read() {
                // Only process key press events, not release events
                if key_event.kind != crossterm::event::KeyEventKind::Press {
                    continue;
                }

                match key_event.code {
                    KeyCode::Char('c') if key_event.modifiers.contains(KeyModifiers::CONTROL) => {
                        // Ctrl+C means "yes, cancel"
                        // Print newline for clean output
                        let _ = crossterm::terminal::disable_raw_mode();
                        err_line!();
                        final_stop.enable_raw_mode();
                        return true;
                    }
                    KeyCode::Enter => {
                        // Print newline for clean output
                        let _ = crossterm::terminal::disable_raw_mode();
                        err_line!();
                        final_stop.enable_raw_mode();
                        // Check if input was "y" or "Y"
                        return input.trim().eq_ignore_ascii_case("y");
                    }
                    KeyCode::Char(c) => {
                        input.push(c);
                        // Echo the character
                        let _ = crossterm::terminal::disable_raw_mode();
                        err_text!("{}", c);
                        let _ = io::stderr().flush();
                        final_stop.enable_raw_mode();
                    }
                    KeyCode::Backspace if input.pop().is_some() => {
                        // Erase character from display
                        let _ = crossterm::terminal::disable_raw_mode();
                        err_text!("\x08 \x08"); // backspace, space, backspace
                        let _ = io::stderr().flush();
                        final_stop.enable_raw_mode();
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Attempt to preallocate space for the destination file.
///
/// This helps the filesystem allocate contiguous blocks, reducing fragmentation
/// and potentially improving write performance. Errors are silently ignored
/// since preallocation is an optimization, not a requirement.
#[cfg(target_os = "linux")]
fn try_preallocate(file: &File, size: u64) {
    use std::os::unix::io::AsRawFd;
    // posix_fallocate returns 0 on success, error code on failure
    // We ignore the result since this is just an optimization
    // A size that does not fit in off_t skips the preallocation.
    let Ok(length) = libc::off_t::try_from(size) else {
        return;
    };
    // SAFETY: posix_fallocate is a standard POSIX function. We pass a valid file descriptor
    // obtained from AsRawFd, offset 0, and the file size. A size that does not fit in off_t
    // skips the preallocation. Errors are ignored as this is an optimization.
    unsafe {
        libc::posix_fallocate(file.as_raw_fd(), 0, length);
    }
}

/// Attempt to preallocate space on macOS using F_PREALLOCATE.
#[cfg(target_os = "macos")]
fn try_preallocate(file: &File, size: u64) {
    use std::os::unix::io::AsRawFd;

    // macOS uses fcntl with F_PREALLOCATE.
    // The fstore_t struct layout matches macOS <sys/fcntl.h>.
    // Using u32 for fst_flags to match the C typedef (u_int32_t).
    #[repr(C)]
    struct FStore {
        fst_flags: u32,
        fst_posmode: libc::c_int,
        fst_offset: libc::off_t,
        fst_length: libc::off_t,
        fst_bytesalloc: libc::off_t,
    }

    #[expect(
        clippy::cast_possible_wrap,
        reason = "a preallocation size never approaches off_t's signed range"
    )]
    let mut fstore = FStore {
        fst_flags: libc::F_ALLOCATECONTIG | libc::F_ALLOCATEALL,
        fst_posmode: libc::F_PEOFPOSMODE,
        fst_offset: 0,
        fst_length: size as libc::off_t,
        fst_bytesalloc: 0,
    };

    // SAFETY: fcntl with F_PREALLOCATE is a macOS-specific system call for file preallocation.
    // We pass a valid file descriptor from AsRawFd and a pointer to our properly initialized
    // FStore struct that matches the C fstore_t layout. The fallback to non-contiguous
    // allocation is safe as we only modify fst_flags before the second call.
    unsafe {
        // Try contiguous allocation first, fall back to any allocation
        if libc::fcntl(file.as_raw_fd(), libc::F_PREALLOCATE, &mut fstore) == -1 {
            // If contiguous allocation fails, try non-contiguous
            fstore.fst_flags = libc::F_ALLOCATEALL;
            let _ = libc::fcntl(file.as_raw_fd(), libc::F_PREALLOCATE, &mut fstore);
        }
    }
}

/// No-op on platforms without preallocation support.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn try_preallocate(_file: &File, _size: u64) {}

/// Hint to the OS that we're doing sequential reads.
///
/// This allows the kernel to optimize read-ahead and caching strategies
/// for sequential access patterns. This hint is specifically for read
/// operations - write files do not benefit from this hint.
/// Errors are silently ignored since this is just a performance hint.
#[cfg(target_os = "linux")]
fn hint_sequential_io(file: &File) {
    use std::os::unix::io::AsRawFd;
    // SAFETY: posix_fadvise is a standard POSIX function for advising the kernel about
    // file access patterns. We pass a valid file descriptor from AsRawFd, offset 0,
    // length 0 (meaning the entire file), and POSIX_FADV_SEQUENTIAL to enable read-ahead.
    // Errors are ignored as this is just a performance hint.
    unsafe {
        libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL);
    }
}

/// Hint for sequential I/O on macOS using F_RDAHEAD.
#[cfg(target_os = "macos")]
fn hint_sequential_io(file: &File) {
    use std::os::unix::io::AsRawFd;
    // SAFETY: fcntl with F_RDAHEAD is a macOS-specific system call to control read-ahead.
    // We pass a valid file descriptor from AsRawFd and 1 to enable read-ahead.
    // Errors are ignored as this is just a performance hint.
    unsafe {
        // Enable read-ahead (1 = on)
        // F_RDAHEAD (45) from <sys/fcntl.h> - not exposed by libc crate
        let _ = libc::fcntl(file.as_raw_fd(), libc::F_RDAHEAD, 1);
    }
}

/// No-op on platforms without sequential I/O hints.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn hint_sequential_io(_file: &File) {}

/// Check if source and destination are on the same physical device.
///
/// Used to decide between sequential and parallel copy strategies:
/// - Same device (e.g., spinning HDD): use sequential I/O to avoid head thrashing
/// - Different devices (e.g., SSD to SSD): use parallel I/O for better throughput
///
/// Returns true (assume same device) if metadata cannot be read, as a safe default.
#[cfg(unix)]
fn same_device(source: &Path, destination: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    let src_dev = match fs::metadata(source) {
        Ok(m) => m.dev(),
        Err(_) => return true, // Can't determine, assume same device (safe default)
    };

    // For destination, check the parent directory since the file may not exist yet
    let dst_dir = destination.parent().unwrap_or(destination);
    let dst_dev = match fs::metadata(dst_dir) {
        Ok(m) => m.dev(),
        Err(_) => return true, // Can't determine, assume same device (safe default)
    };

    src_dev == dst_dev
}

/// On non-Unix platforms, assume same device (safer default, uses sequential I/O).
#[cfg(not(unix))]
fn same_device(_source: &Path, _destination: &Path) -> bool {
    true
}

/// Copy a file with progress display, automatically choosing between sequential and parallel strategies.
///
/// Strategy selection:
/// - If `force_sequential` is true: always use sequential copy
/// - If source and destination are on the same device: use sequential copy (avoids HDD head thrashing)
/// - Otherwise: use parallel copy for better throughput on cross-device transfers
#[expect(
    clippy::too_many_arguments,
    reason = "all parameters serve distinct purposes for progress/cancellation/resize"
)]
async fn copy_with_progress(
    source: &Path,
    destination: &Path,
    pb: &ProgressBar,
    filename: &str,
    paused: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    control: &RunControl,
    rx: &mut mpsc::UnboundedReceiver<()>,
    term_width_rx: &watch::Receiver<u16>,
    buffer_size: usize,
    force_sequential: bool,
    use_buffer_pool: bool,
) -> Result<CopyResult> {
    if force_sequential || same_device(source, destination) {
        copy_sequential(
            source,
            destination,
            pb,
            filename,
            paused,
            shutdown,
            control,
            rx,
            term_width_rx,
            buffer_size,
        )
        .await
    } else {
        copy_parallel(
            source,
            destination,
            pb,
            filename,
            paused,
            shutdown,
            control,
            rx,
            term_width_rx,
            buffer_size,
            use_buffer_pool,
        )
        .await
    }
}

/// Sequential copy implementation for same-device scenarios.
///
/// Performs read→hash→write in sequence. This is optimal for spinning HDDs
/// to avoid head thrashing, and is the fallback for non-Unix platforms.
#[expect(
    clippy::too_many_arguments,
    reason = "all parameters serve distinct purposes for progress/cancellation/resize"
)]
async fn copy_sequential(
    source: &Path,
    destination: &Path,
    pb: &ProgressBar,
    filename: &str,
    paused: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    control: &RunControl,
    rx: &mut mpsc::UnboundedReceiver<()>,
    term_width_rx: &watch::Receiver<u16>,
    buffer_size: usize,
) -> Result<CopyResult> {
    let start_time = Instant::now();
    let mut src_file = File::open(source).context("Failed to open source file")?;

    // Get source file size for preallocation
    let file_size = src_file
        .metadata()
        .context("Failed to get source file metadata")?
        .len();

    // Hint sequential read pattern for source file
    hint_sequential_io(&src_file);

    // Use RAII guard to ensure partial file cleanup on any error path
    // (Ctrl+C, I/O errors, etc.). The guard is defused on successful completion.
    let mut guard = PartialFileGuard::create(destination, &control.final_stop)?;

    // Preallocate space to reduce fragmentation and improve write performance
    try_preallocate(guard.file_mut(), file_size);

    let mut buffer = create_uninit_buffer(buffer_size);
    let mut total_bytes = 0_u64;
    let mut hasher = blake3::Hasher::new();

    // Track last terminal width for resize detection
    let mut last_width = *term_width_rx.borrow();

    // Throttle UI updates to 5 per second max (every 200ms)
    const UPDATE_INTERVAL: Duration = Duration::from_millis(200);
    // Check time every 8 iterations to reduce Instant::now() overhead.
    // With the default 16MB buffer, this checks every ~128MB. With smaller buffers
    // (e.g., 4KB), checks are more frequent (~32KB) but overhead remains acceptable.
    const TIME_CHECK_INTERVAL: u32 = 8;
    let mut last_update = Instant::now();
    let mut iteration_count: u32 = 0;

    loop {
        // Check for shutdown - prompt user for confirmation (keep responsive)
        if shutdown.load(Ordering::SeqCst) {
            if prompt_cancel_copy(destination, control) {
                return Err(anyhow::anyhow!(
                    "Copy cancelled by user (partial destination file deleted)"
                ));
            }
            // User declined cancellation - reset flag and continue
            shutdown.store(false, Ordering::SeqCst);
        }

        // Check for pause toggle (keep responsive)
        if rx.try_recv().is_ok() {
            let was_paused = paused.fetch_xor(true, Ordering::SeqCst);
            if !was_paused {
                pb.set_message("PAUSED - Press space to resume");
            } else {
                pb.set_message("");
            }
        }

        // Wait while paused
        while paused.load(Ordering::SeqCst) {
            // Check for terminal resize while paused
            let current_width = *term_width_rx.borrow();
            if current_width != last_width {
                last_width = current_width;
                if let Ok(style) = ProgressStyleBuilder::copy(filename).build(current_width) {
                    pb.set_style(style);
                }
            }

            // Check for shutdown while paused - prompt user for confirmation
            if shutdown.load(Ordering::SeqCst) {
                if prompt_cancel_copy(destination, control) {
                    return Err(anyhow::anyhow!(
                        "Copy cancelled by user (partial destination file deleted)"
                    ));
                }
                // User declined cancellation - reset flag and continue
                shutdown.store(false, Ordering::SeqCst);
            }

            tokio::time::sleep(Duration::from_millis(100)).await;

            // Check for unpause
            if rx.try_recv().is_ok() {
                paused.store(false, Ordering::SeqCst);
                pb.set_message("");
            }
        }

        // Read from source
        let bytes_read = match src_file.read(&mut buffer) {
            Ok(0) => break, // EOF
            Ok(n) => n,
            Err(e) => return Err(e.into()),
        };

        // Update hash with the data we just read
        hasher.update(&buffer[..bytes_read]);

        // Write to destination
        guard
            .file_mut()
            .write_all(&buffer[..bytes_read])
            .context("Failed to write to destination file")?;

        total_bytes += bytes_read as u64;
        iteration_count = iteration_count.wrapping_add(1);

        // Throttle UI updates - only check time every N iterations to reduce overhead
        if iteration_count.is_multiple_of(TIME_CHECK_INTERVAL) {
            let now = Instant::now();
            if now.duration_since(last_update) >= UPDATE_INTERVAL {
                last_update = now;

                // Check for terminal resize and update progress bar style
                let current_width = *term_width_rx.borrow();
                if current_width != last_width {
                    last_width = current_width;
                    if let Ok(style) = ProgressStyleBuilder::copy(filename).build(current_width) {
                        pb.set_style(style);
                    }
                }

                pb.set_position(total_bytes);
            }
        }
    }

    // Final progress update to ensure we show 100%
    pb.set_position(total_bytes);

    // Defuse the guard and get the file back for final operations
    // From this point on, the file will NOT be cleaned up on error
    let mut dst_file = guard.defuse();

    // Ensure all data is written and synced to disk
    dst_file
        .flush()
        .context("Failed to flush destination file")?;
    dst_file
        .sync_all()
        .context("Failed to sync destination file to disk")?;

    // Copy file permissions
    let metadata = fs::metadata(source)?;
    fs::set_permissions(destination, metadata.permissions())?;

    // Explicitly close the destination file before verification can occur
    drop(dst_file);

    // Finalize the hash
    let source_hash = Blake3Hash::from(hasher.finalize());
    let copy_duration = start_time.elapsed();

    Ok(CopyResult {
        bytes_copied: total_bytes,
        source_hash,
        copy_duration,
    })
}

/// Channel depth for parallel copy operations.
/// Higher values allow more read-ahead but use more memory.
const PARALLEL_CHANNEL_DEPTH: usize = 4;

/// Parallel copy implementation for cross-device scenarios.
///
/// Uses a dedicated reader thread with a bounded channel to overlap read and write
/// operations. This is optimal for cross-device transfers (e.g., SSD to SSD) where
/// both devices can operate simultaneously.
///
/// Architecture:
/// - Reader thread: reads chunks from source, sends via bounded channel
/// - Writer (async): receives from channel, hashes with Blake3, writes to destination
///
/// Cancellation handling (per issue #86 guidance):
/// - Reader does NOT check shutdown flag (avoids race conditions)
/// - Reader respects pause flag
/// - When cancelling: set paused=false, drop receiver to disconnect channel
/// - Reader exits naturally when its send() fails
#[expect(
    clippy::too_many_arguments,
    reason = "all parameters serve distinct purposes for progress/cancellation/resize"
)]
async fn copy_parallel(
    source: &Path,
    destination: &Path,
    pb: &ProgressBar,
    filename: &str,
    paused: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    control: &RunControl,
    rx: &mut mpsc::UnboundedReceiver<()>,
    term_width_rx: &watch::Receiver<u16>,
    buffer_size: usize,
    use_buffer_pool: bool,
) -> Result<CopyResult> {
    let start_time = Instant::now();

    // Open source file
    let src_file = File::open(source).context("Failed to open source file")?;

    // Get source file size for preallocation
    let file_size = src_file
        .metadata()
        .context("Failed to get source file metadata")?
        .len();

    // Hint sequential read pattern for source file
    hint_sequential_io(&src_file);

    // Create destination file. The RAII guard ensures partial file cleanup on any error path
    let mut guard = PartialFileGuard::create(destination, &control.final_stop)?;

    // Preallocate space to reduce fragmentation and improve write performance
    try_preallocate(guard.file_mut(), file_size);

    // Bounded channel for reader → writer communication
    let (data_tx, data_rx) = std::sync::mpsc::sync_channel::<CopyMessage>(PARALLEL_CHANNEL_DEPTH);

    // Buffer pool: writer returns used buffers to reader for reuse (reduces allocation overhead)
    let (buffer_return_tx, buffer_return_rx) = if use_buffer_pool {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(PARALLEL_CHANNEL_DEPTH);
        // Pre-allocate buffer pool
        for _ in 0..PARALLEL_CHANNEL_DEPTH {
            let _ = tx.send(create_uninit_buffer(buffer_size));
        }
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };

    // Shared pause flag for reader thread
    let reader_paused = Arc::clone(&paused);

    // Spawn reader thread
    // Note: Reader does NOT check shutdown flag per issue #86 guidance.
    // It exits when channel send() fails (receiver dropped during cancellation).
    let reader_buffer_size = buffer_size;
    let reader_handle = std::thread::spawn(move || {
        let mut file = src_file;

        loop {
            // Respect pause flag (but NOT shutdown - that's handled via channel disconnect)
            while reader_paused.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(50));
            }

            // Get buffer from pool or allocate new one
            let mut buffer = if let Some(ref rx) = buffer_return_rx {
                // Try to get a recycled buffer from the pool (short timeout to avoid stalling)
                rx.recv_timeout(Duration::from_millis(10))
                    .unwrap_or_else(|_| create_uninit_buffer(reader_buffer_size))
            } else {
                create_uninit_buffer(reader_buffer_size)
            };

            // Read chunk from source
            match file.read(&mut buffer) {
                Ok(0) => {
                    // EOF reached
                    let _ = data_tx.send(CopyMessage::Eof);
                    return;
                }
                Ok(n) => {
                    // Send data to writer
                    // If send fails, receiver was dropped (cancellation) - exit silently
                    if data_tx.send(CopyMessage::Data(buffer, n)).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    // Send error to writer
                    let _ = data_tx.send(CopyMessage::Error(e.to_string()));
                    return;
                }
            }
        }
    });

    // Writer runs in the main async task
    let mut hasher = blake3::Hasher::new();
    let mut total_bytes = 0_u64;

    // Track last terminal width for resize detection
    let mut last_width = *term_width_rx.borrow();

    // Throttle UI updates to 5 per second max (every 200ms)
    const UPDATE_INTERVAL: Duration = Duration::from_millis(200);
    const TIME_CHECK_INTERVAL: u32 = 8;
    let mut last_update = Instant::now();
    let mut iteration_count: u32 = 0;

    loop {
        // Check for pause toggle
        if rx.try_recv().is_ok() {
            let was_paused = paused.fetch_xor(true, Ordering::SeqCst);
            if !was_paused {
                pb.set_message("PAUSED - Press space to resume");
            } else {
                pb.set_message("");
            }
        }

        // Check for shutdown - prompt user for confirmation
        if shutdown.load(Ordering::SeqCst) {
            if prompt_cancel_copy(destination, control) {
                // User confirmed cancellation
                // Per issue #86: unpause reader so it can exit, then drop receiver
                paused.store(false, Ordering::SeqCst);
                drop(data_rx);
                // Don't block waiting for reader - it will exit on its own
                return Err(anyhow::anyhow!(
                    "Copy cancelled by user (partial destination file deleted)"
                ));
            }
            // User declined cancellation - reset flag and continue
            shutdown.store(false, Ordering::SeqCst);
        }

        // Wait while paused (but keep checking for shutdown/unpause)
        while paused.load(Ordering::SeqCst) {
            // Check for terminal resize while paused
            let current_width = *term_width_rx.borrow();
            if current_width != last_width {
                last_width = current_width;
                if let Ok(style) = ProgressStyleBuilder::copy(filename).build(current_width) {
                    pb.set_style(style);
                }
            }

            // Check for shutdown while paused
            if shutdown.load(Ordering::SeqCst) {
                if prompt_cancel_copy(destination, control) {
                    paused.store(false, Ordering::SeqCst);
                    drop(data_rx);
                    return Err(anyhow::anyhow!(
                        "Copy cancelled by user (partial destination file deleted)"
                    ));
                }
                shutdown.store(false, Ordering::SeqCst);
            }

            tokio::time::sleep(Duration::from_millis(100)).await;

            // Check for unpause
            if rx.try_recv().is_ok() {
                paused.store(false, Ordering::SeqCst);
                pb.set_message("");
            }
        }

        // Try to receive data from reader with timeout (allows checking pause/shutdown)
        match data_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(CopyMessage::Data(buffer, bytes_read)) => {
                // Hash the data
                hasher.update(&buffer[..bytes_read]);

                // Write to destination
                guard
                    .file_mut()
                    .write_all(&buffer[..bytes_read])
                    .context("Failed to write to destination file")?;

                total_bytes += bytes_read as u64;
                iteration_count = iteration_count.wrapping_add(1);

                // Throttle UI updates
                if iteration_count.is_multiple_of(TIME_CHECK_INTERVAL) {
                    let now = Instant::now();
                    if now.duration_since(last_update) >= UPDATE_INTERVAL {
                        last_update = now;

                        // Check for terminal resize
                        let current_width = *term_width_rx.borrow();
                        if current_width != last_width {
                            last_width = current_width;
                            if let Ok(style) =
                                ProgressStyleBuilder::copy(filename).build(current_width)
                            {
                                pb.set_style(style);
                            }
                        }

                        pb.set_position(total_bytes);
                    }
                }

                // Return buffer to pool for reuse (if buffer pool is enabled)
                if let Some(ref tx) = buffer_return_tx {
                    // try_send to avoid blocking if pool is full (buffer will be dropped instead)
                    let _ = tx.try_send(buffer);
                }
            }
            Ok(CopyMessage::Eof) => {
                // Reader finished successfully
                break;
            }
            Ok(CopyMessage::Error(e)) => {
                // Reader encountered an error
                return Err(anyhow::anyhow!("Read error: {}", e));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // No data yet, continue loop to check pause/shutdown
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // Reader thread exited unexpectedly (shouldn't happen in normal operation)
                return Err(anyhow::anyhow!("Reader thread disconnected unexpectedly"));
            }
        }
    }

    // Final progress update
    pb.set_position(total_bytes);

    // Wait for reader thread to complete (it should already be done after sending Eof)
    // Use a timeout to avoid blocking indefinitely
    let join_result = reader_handle.join();
    if join_result.is_err() {
        return Err(anyhow::anyhow!("Reader thread panicked"));
    }

    // Defuse the guard and get the file back for final operations
    let mut dst_file = guard.defuse();

    // Ensure all data is written and synced to disk
    dst_file
        .flush()
        .context("Failed to flush destination file")?;
    dst_file
        .sync_all()
        .context("Failed to sync destination file to disk")?;

    // Copy file permissions
    let metadata = fs::metadata(source)?;
    fs::set_permissions(destination, metadata.permissions())?;

    // Explicitly close the destination file
    drop(dst_file);

    // Finalize the hash
    let source_hash = Blake3Hash::from(hasher.finalize());
    let copy_duration = start_time.elapsed();

    Ok(CopyResult {
        bytes_copied: total_bytes,
        source_hash,
        copy_duration,
    })
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "tests use unwrap for brevity and clear failure messages"
)]
mod tests {
    use super::*;

    mod format_duration_tests {
        use super::*;

        #[test]
        fn zero_duration() {
            assert_eq!(format_duration(Duration::ZERO), "0.0ms");
        }

        #[test]
        fn sub_millisecond() {
            assert_eq!(format_duration(Duration::from_micros(500)), "0.5ms");
        }

        #[test]
        fn milliseconds() {
            assert_eq!(format_duration(Duration::from_millis(500)), "500.0ms");
        }

        #[test]
        fn one_second() {
            assert_eq!(format_duration(Duration::from_secs(1)), "1.00s");
        }

        #[test]
        fn seconds_with_decimal() {
            assert_eq!(format_duration(Duration::from_millis(1500)), "1.50s");
        }

        #[test]
        fn large_duration() {
            assert_eq!(format_duration(Duration::from_secs(3600)), "3600.00s");
        }
    }

    mod format_speed_tests {
        use super::*;

        #[test]
        fn zero_duration_returns_instant() {
            assert_eq!(format_speed(1000, Duration::ZERO), "instant");
        }

        #[test]
        fn zero_bytes() {
            // 0 bytes over any time is 0 B/s
            assert_eq!(format_speed(0, Duration::from_secs(1)), "0 B/s");
        }

        #[test]
        fn one_byte_per_second() {
            assert_eq!(format_speed(1, Duration::from_secs(1)), "1 B/s");
        }

        #[test]
        fn kilobytes_per_second() {
            // 1024 bytes in 1 second = 1 KiB/s
            assert_eq!(format_speed(1024, Duration::from_secs(1)), "1.00 KiB/s");
        }

        #[test]
        fn megabytes_per_second() {
            // 1 MiB in 1 second = 1 MiB/s
            let mib = 1024 * 1024;
            assert_eq!(format_speed(mib, Duration::from_secs(1)), "1.00 MiB/s");
        }

        #[test]
        fn gigabytes_per_second() {
            // 1 GiB in 1 second = 1 GiB/s
            let gib = 1024 * 1024 * 1024;
            assert_eq!(format_speed(gib, Duration::from_secs(1)), "1.00 GiB/s");
        }

        #[test]
        fn fractional_time() {
            // 1 MiB in 0.5 seconds = 2 MiB/s
            let mib = 1024 * 1024;
            assert_eq!(format_speed(mib, Duration::from_millis(500)), "2.00 MiB/s");
        }

        #[test]
        fn very_small_duration() {
            // Tests the overflow protection for very fast copies
            let result = format_speed(1024 * 1024 * 1024, Duration::from_nanos(1));
            // Should not panic, and should return something reasonable
            assert!(result.ends_with("/s") || result == "instant");
        }

        #[test]
        fn very_large_bytes() {
            // Test with u64::MAX bytes
            let result = format_speed(u64::MAX, Duration::from_secs(1));
            assert!(result.ends_with("/s"));
        }
    }

    mod parse_buffer_size_tests {
        use super::*;

        #[test]
        fn parse_bytes_no_suffix() {
            assert_eq!(parse_buffer_size("65536").unwrap(), 65536);
        }

        #[test]
        fn parse_kilobytes() {
            assert_eq!(parse_buffer_size("4K").unwrap(), 4 * 1024);
            assert_eq!(parse_buffer_size("4KB").unwrap(), 4 * 1024);
            assert_eq!(parse_buffer_size("4k").unwrap(), 4 * 1024);
        }

        #[test]
        fn parse_megabytes() {
            assert_eq!(parse_buffer_size("16M").unwrap(), 16 * 1024 * 1024);
            assert_eq!(parse_buffer_size("16MB").unwrap(), 16 * 1024 * 1024);
            assert_eq!(parse_buffer_size("16m").unwrap(), 16 * 1024 * 1024);
        }

        #[test]
        fn parse_gigabytes() {
            assert_eq!(parse_buffer_size("1G").unwrap(), 1024 * 1024 * 1024);
            assert_eq!(parse_buffer_size("1GB").unwrap(), 1024 * 1024 * 1024);
        }

        #[test]
        fn parse_with_whitespace() {
            assert_eq!(parse_buffer_size("  16M  ").unwrap(), 16 * 1024 * 1024);
        }

        #[test]
        fn reject_below_minimum() {
            let result = parse_buffer_size("1K");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("below minimum"));
        }

        #[test]
        fn reject_above_maximum() {
            let result = parse_buffer_size("2G");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("exceeds maximum"));
        }

        #[test]
        fn reject_invalid_suffix() {
            let result = parse_buffer_size("16X");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("Unknown suffix"));
        }

        #[test]
        fn reject_invalid_number() {
            let result = parse_buffer_size("abc");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("must start with a number"));
        }

        #[test]
        fn reject_empty_input() {
            let result = parse_buffer_size("");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("must start with a number"));

            // Whitespace-only should also fail
            let result = parse_buffer_size("   ");
            assert!(result.is_err());
            assert!(result.unwrap_err().contains("must start with a number"));
        }

        #[test]
        fn accept_boundary_minimum() {
            // Exactly 4KB should be accepted
            assert_eq!(parse_buffer_size("4K").unwrap(), 4 * 1024);
        }

        #[test]
        fn accept_boundary_maximum() {
            // Exactly 1GB should be accepted
            assert_eq!(parse_buffer_size("1G").unwrap(), 1024 * 1024 * 1024);
        }
    }

    #[cfg(unix)]
    mod same_device_tests {
        use super::*;
        use std::fs;
        use tempfile::TempDir;

        #[test]
        fn files_in_same_directory_are_same_device() {
            let temp_dir = TempDir::new().unwrap();
            let file1 = temp_dir.path().join("file1.txt");
            let file2 = temp_dir.path().join("file2.txt");

            // Create the source file
            fs::write(&file1, "test content").unwrap();

            // file2 doesn't exist yet, but same_device checks parent directory
            assert!(same_device(&file1, &file2));
        }

        #[test]
        fn source_and_dest_in_same_temp_dir() {
            let temp_dir = TempDir::new().unwrap();
            let source = temp_dir.path().join("source.txt");
            let dest = temp_dir.path().join("subdir/dest.txt");

            // Create source file and destination directory
            fs::write(&source, "test content").unwrap();
            fs::create_dir_all(dest.parent().unwrap()).unwrap();

            // Both are in the same temp filesystem
            assert!(same_device(&source, &dest));
        }

        #[test]
        fn nonexistent_source_returns_true_as_safe_default() {
            let temp_dir = TempDir::new().unwrap();
            let nonexistent = temp_dir.path().join("does_not_exist.txt");
            let dest = temp_dir.path().join("dest.txt");

            // When source doesn't exist, returns true (safe default for sequential I/O)
            assert!(same_device(&nonexistent, &dest));
        }

        #[test]
        fn nonexistent_dest_parent_returns_true_as_safe_default() {
            let temp_dir = TempDir::new().unwrap();
            let source = temp_dir.path().join("source.txt");
            let dest_with_nonexistent_parent = temp_dir.path().join("no/such/dir/dest.txt");

            fs::write(&source, "test content").unwrap();

            // When destination parent doesn't exist, returns true (safe default)
            assert!(same_device(&source, &dest_with_nonexistent_parent));
        }
    }

    mod ask_to_continue_tests {
        use super::*;

        /// Type `typed` at the question. Return the answer and what the question wrote.
        fn answer(typed: &str) -> (bool, String) {
            let mut output = Vec::new();
            let yes = ask_to_continue(&mut typed.as_bytes(), &mut output).unwrap();
            (yes, String::from_utf8(output).unwrap())
        }

        #[test]
        fn y_continues_after_the_question() {
            assert_eq!(answer("y\n"), (true, "Continue? (y/N): ".to_string()));
        }

        #[test]
        fn capital_y_continues() {
            assert!(answer("Y\n").0);
        }

        #[test]
        fn n_stops() {
            assert!(!answer("n\n").0);
        }

        #[test]
        fn enter_alone_stops() {
            assert!(!answer("\n").0);
        }

        #[test]
        fn end_of_input_stops() {
            assert!(!answer("").0);
        }
    }

    mod args_tests {
        use super::*;
        use clap::CommandFactory;

        #[test]
        fn recursive_flag_has_short_capital_r_and_small_r_stays_rm() {
            let command = Args::command();
            let recursive = command
                .get_arguments()
                .find(|arg| arg.get_long() == Some("recursive"))
                .unwrap();
            assert_eq!(recursive.get_short(), Some('R'));

            let small_r = command
                .get_arguments()
                .find(|arg| arg.get_short() == Some('r'))
                .unwrap();
            assert_eq!(small_r.get_long(), Some("rm"));
        }

        #[test]
        fn small_r_parses_as_rm_and_capital_r_as_recursive() {
            let small = Args::try_parse_from(["prcp", "-r", "a", "b"]).unwrap();
            assert!(small.rm);
            assert!(!small.recursive);

            let capital = Args::try_parse_from(["prcp", "-R", "a", "b"]).unwrap();
            assert!(capital.recursive);
            assert!(!capital.rm);
        }
    }

    mod resolve_sources_tests {
        use super::*;
        use std::fs;
        use tempfile::TempDir;

        #[test]
        fn literal_file_is_resolved() {
            let temp_dir = TempDir::new().unwrap();
            let file = temp_dir.path().join("test.txt");
            fs::write(&file, "content").unwrap();

            let result = resolve_sources(std::slice::from_ref(&file), false, false).unwrap();
            assert_eq!(result, vec![file]);
        }

        #[test]
        fn file_with_brackets_is_treated_literally() {
            let temp_dir = TempDir::new().unwrap();
            // Create a file with brackets in the name (glob character)
            let file = temp_dir.path().join("[brackets].txt");
            fs::write(&file, "content").unwrap();

            // Without --literal flag, but file exists literally
            let result = resolve_sources(std::slice::from_ref(&file), false, false).unwrap();
            assert_eq!(result, vec![file]);
        }

        #[test]
        fn glob_pattern_expands_when_no_literal_match() {
            let temp_dir = TempDir::new().unwrap();
            let file1 = temp_dir.path().join("test1.txt");
            let file2 = temp_dir.path().join("test2.txt");
            fs::write(&file1, "content1").unwrap();
            fs::write(&file2, "content2").unwrap();

            let pattern = temp_dir.path().join("*.txt");
            let result = resolve_sources(&[pattern], false, false).unwrap();

            assert_eq!(result.len(), 2);
            assert!(result.contains(&file1));
            assert!(result.contains(&file2));
        }

        #[test]
        fn literal_flag_disables_glob_expansion() {
            let temp_dir = TempDir::new().unwrap();
            let file = temp_dir.path().join("test.txt");
            fs::write(&file, "content").unwrap();

            // Pattern that would match, but --literal is set
            let pattern = temp_dir.path().join("*.txt");
            let result = resolve_sources(&[pattern], true, false);

            // Should fail because "*.txt" doesn't exist as a literal file
            assert!(result.is_err());
            let err = result.unwrap_err().to_string();
            assert!(err.contains("does not exist"));
        }

        #[test]
        fn nonexistent_literal_path_returns_error() {
            let temp_dir = TempDir::new().unwrap();
            let nonexistent = temp_dir.path().join("does_not_exist.txt");

            let result = resolve_sources(&[nonexistent], false, false);
            assert!(result.is_err());
            let err = result.unwrap_err().to_string();
            assert!(err.contains("does not exist"));
        }

        #[test]
        fn directory_path_returns_error() {
            let temp_dir = TempDir::new().unwrap();
            let dir = temp_dir.path().join("subdir");
            fs::create_dir(&dir).unwrap();

            let result = resolve_sources(&[dir], false, false);
            assert!(result.is_err());
            let err = result.unwrap_err().to_string();
            assert!(err.contains("is a directory"));
        }

        #[test]
        fn directory_path_error_names_the_recursive_flag() {
            let temp_dir = TempDir::new().unwrap();
            let dir = temp_dir.path().join("subdir");
            fs::create_dir(&dir).unwrap();

            let err = resolve_sources(&[dir], false, false)
                .unwrap_err()
                .to_string();
            assert!(err.contains("--recursive"), "got: {err}");
        }

        #[test]
        fn recursive_accepts_a_literal_directory() {
            let temp_dir = TempDir::new().unwrap();
            let dir = temp_dir.path().join("subdir");
            fs::create_dir(&dir).unwrap();

            let result = resolve_sources(std::slice::from_ref(&dir), false, true).unwrap();
            assert_eq!(result, vec![dir]);
        }

        #[test]
        fn recursive_glob_keeps_directory_matches() {
            let temp_dir = TempDir::new().unwrap();
            let file = temp_dir.path().join("a.txt");
            let dir = temp_dir.path().join("sub");
            fs::write(&file, "content").unwrap();
            fs::create_dir(&dir).unwrap();

            let pattern = temp_dir.path().join("*");
            let mut result = resolve_sources(&[pattern], false, true).unwrap();
            result.sort();
            assert_eq!(result, vec![file, dir]);
        }

        #[test]
        fn glob_pattern_with_no_matches_returns_error() {
            let temp_dir = TempDir::new().unwrap();
            // Create a .txt file but search for .xyz
            let file = temp_dir.path().join("test.txt");
            fs::write(&file, "content").unwrap();

            let pattern = temp_dir.path().join("*.xyz");
            let result = resolve_sources(&[pattern], false, false);

            assert!(result.is_err());
            let err = result.unwrap_err().to_string();
            assert!(err.contains("No files match pattern"));
        }

        #[test]
        fn multiple_sources_are_resolved() {
            let temp_dir = TempDir::new().unwrap();
            let file1 = temp_dir.path().join("file1.txt");
            let file2 = temp_dir.path().join("file2.txt");
            fs::write(&file1, "content1").unwrap();
            fs::write(&file2, "content2").unwrap();

            let result = resolve_sources(&[file1.clone(), file2.clone()], false, false).unwrap();
            assert_eq!(result, vec![file1, file2]);
        }

        #[test]
        fn literal_file_takes_priority_over_glob_interpretation() {
            let temp_dir = TempDir::new().unwrap();
            // Create files that would match [abc].txt as a glob
            let a_file = temp_dir.path().join("a.txt");
            let b_file = temp_dir.path().join("b.txt");
            // Also create the literal [abc].txt file
            let bracket_file = temp_dir.path().join("[abc].txt");

            fs::write(&a_file, "a").unwrap();
            fs::write(&b_file, "b").unwrap();
            fs::write(&bracket_file, "brackets").unwrap();

            // When [abc].txt exists, it should be used literally, NOT expanded to a.txt, b.txt
            let result =
                resolve_sources(std::slice::from_ref(&bracket_file), false, false).unwrap();
            assert_eq!(result, vec![bracket_file]);
        }
    }
}
