use anyhow::{Context, Result};
use crossterm::{terminal, tty::IsTty};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use signal_hook::{consts::SIGINT, iterator::Signals};
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering::Acquire, Ordering::Release},
    Arc, Mutex,
};
use std::thread;
use std::time::Instant;

use crate::{get_timestamp, Event, EventType, Recording};

// Guard to ensure raw mode is disabled on drop
struct RawModeGuard;

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

struct RecordingSession {
    output_path: PathBuf,
    compress: bool,
    recording: Arc<Mutex<Recording>>,
    start_time: Instant,
    should_stop: Arc<AtomicBool>,
}

impl RecordingSession {
    fn new(output_path: PathBuf, compress: bool, width: u16, height: u16, command: String) -> Self {
        let recording = Recording {
            version: 2,
            width,
            height,
            timestamp: get_timestamp(),
            duration: 0.0,
            command,
            title: format!("Terminal recording at {}", chrono::Local::now()),
            env: std::collections::HashMap::new(),
            chapters: Vec::new(),
            annotations: Vec::new(),
            events: Vec::new(),
        };

        Self {
            output_path,
            compress,
            recording: Arc::new(Mutex::new(recording)),
            start_time: Instant::now(),
            should_stop: Arc::new(AtomicBool::new(false)),
        }
    }

    fn add_event(&self, event_type: EventType, data: String) {
        let elapsed = self.start_time.elapsed().as_secs_f64();
        let event = Event {
            time: elapsed,
            event_type,
            data,
        };

        let mut recording = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        recording.events.push(event);
        recording.duration = elapsed;
    }

    fn save(&self) -> Result<()> {
        let recording = self.recording.lock().unwrap_or_else(|e| e.into_inner());

        if self.compress {
            let file = File::create(&self.output_path)?;
            let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            serde_json::to_writer(encoder, &*recording)?;
        } else {
            let file = File::create(&self.output_path)?;
            let writer = BufWriter::new(file);
            serde_json::to_writer_pretty(writer, &*recording)?;
        }

        Ok(())
    }

    fn stop(&self) {
        self.should_stop.store(true, Release);
    }

    fn should_continue(&self) -> bool {
        !self.should_stop.load(Acquire)
    }
}

/// The size that the recording carries, from the answer that the terminal gave.
///
/// The read of the terminal stands apart from this decision, so a test names
/// the answer of a terminal without a terminal to name it with. [`record`]
/// reads the terminal and hands the answer here.
///
/// `None` stops the recording. Two terminals answer `None`: one that the probe
/// failed to read, and one that carries no window. A recording needs a real
/// window either way, so one arm covers both.
///
/// A size of zero stops the recording as well. A recording carries the columns
/// and the rows of the window it recorded, and every reader of the file lays
/// that window out again: the player prints the two numbers, the web export
/// hands them to the terminal in the page, and the video export multiplies them
/// by the size of a character to get the size of a frame. A recording of 0x0
/// therefore holds no cell to play back, and the file says nothing about why.
/// An error the user reads at the start of the run beats a file that is useless
/// at the end of it.
///
/// `termsize` already gives `None` for a size of zero, so no zero reaches this
/// function through [`record`]. The rule stays here because this function is
/// where `beta` states what it records, and the test of the rule is what keeps
/// it true if the probe of [`record`] ever changes.
///
/// # Errors
///
/// Returns an error when the terminal reported no size.
fn recorded_size(answer: Option<(u16, u16)>) -> Result<(u16, u16)> {
    match answer {
        Some((columns, rows)) if columns > 0 && rows > 0 => Ok((columns, rows)),
        _ => anyhow::bail!(
            "The terminal reported no size. A recording carries the number of columns and the number of rows of the window it recorded, and a terminal that carries no window gives neither number."
        ),
    }
}

pub async fn record(
    output: Option<PathBuf>,
    command: Option<String>,
    compress: bool,
) -> Result<()> {
    if !io::stdout().is_tty() {
        anyhow::bail!("beta record must be run in a terminal");
    }

    let output_path = output.unwrap_or_else(|| {
        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        PathBuf::from(format!("beta_{}.json", timestamp))
    });

    if output_path.exists() {
        anyhow::bail!("Output file already exists: {}", output_path.display());
    }

    let (term_width, term_height) = recorded_size(termsize::controlling_size())?;

    let shell =
        command.unwrap_or_else(|| std::env::var("SHELL").unwrap_or_else(|_| "sh".to_string()));

    println!("Recording session to: {}", output_path.display());
    println!("Press Ctrl-C to stop recording, or 'exit' to end the shell session");
    println!();

    // Enable raw mode for immediate character input
    terminal::enable_raw_mode().context("Failed to enable raw mode")?;

    // Ensure raw mode is disabled on exit
    let _raw_mode_guard = RawModeGuard;

    // Create recording session
    let session = Arc::new(RecordingSession::new(
        output_path.clone(),
        compress,
        term_width,
        term_height,
        shell.clone(),
    ));

    // Set up PTY
    let pty_system = native_pty_system();
    let pty_size = PtySize {
        rows: term_height,
        cols: term_width,
        pixel_width: 0,
        pixel_height: 0,
    };

    let pair = pty_system.openpty(pty_size).context("Failed to open PTY")?;

    #[expect(
        clippy::disallowed_methods,
        reason = "portable-pty has no entrance in childenv, so the loop below applies its rule by name"
    )]
    let mut cmd = CommandBuilder::new(&shell);
    for name in childenv::inherited_git_variables(childenv::InheritedGitEnvironment::KeepUserIntent)
    {
        cmd.env_remove(name);
    }
    cmd.cwd(std::env::current_dir()?);
    cmd.env(
        "TERM",
        std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".to_string()),
    );

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .context("Failed to spawn shell")?;

    // Drop the slave to close it
    drop(pair.slave);

    // Get readers and writers for the PTY master
    let reader = pair
        .master
        .try_clone_reader()
        .context("Failed to clone PTY reader")?;
    let writer = pair
        .master
        .take_writer()
        .context("Failed to take PTY writer")?;

    // Set up signal handling for graceful shutdown
    let session_for_signal = session.clone();
    let _signal_handle = thread::spawn(move || {
        #[expect(
            clippy::disallowed_methods,
            reason = "moves to stopsignals in issue #659"
        )]
        if let Ok(mut signals) = Signals::new([SIGINT]) {
            for sig in signals.forever() {
                if sig == SIGINT {
                    // Disable raw mode before printing to fix terminal output
                    let _ = terminal::disable_raw_mode();
                    eprintln!("\nReceived interrupt signal, stopping recording...");
                    session_for_signal.stop();
                    break;
                }
            }
        }
    });

    // Thread to read from PTY and write to stdout
    let session_reader = session.clone();
    let reader_handle = thread::spawn(move || {
        let mut reader = reader;
        let mut buffer = vec![0; 4096];

        while session_reader.should_continue() {
            match reader.read(&mut buffer) {
                Ok(0) => break, // EOF
                Ok(n) => {
                    let data = String::from_utf8_lossy(&buffer[..n]).to_string();

                    // Write to stdout
                    if let Err(e) = io::stdout().write_all(&buffer[..n]) {
                        eprintln!("Failed to write to stdout: {}", e);
                        break;
                    }
                    if let Err(e) = io::stdout().flush() {
                        eprintln!("Failed to flush stdout: {}", e);
                        break;
                    }

                    // Record the output
                    session_reader.add_event(EventType::Output, data);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                Err(e) => {
                    if !session_reader.should_continue() {
                        break; // Expected when stopping
                    }
                    eprintln!("Error reading from PTY: {}", e);
                    break;
                }
            }
        }
    });

    // Thread to read from stdin and write to PTY
    let session_writer = session.clone();
    let writer_handle = thread::spawn(move || {
        let mut writer = writer; // Make writer mutable in this scope
        let mut buffer = vec![0; 4096];

        while session_writer.should_continue() {
            match io::stdin().read(&mut buffer) {
                Ok(0) => break, // EOF
                Ok(n) => {
                    let data = &buffer[..n];

                    // Record the input
                    let input_str = String::from_utf8_lossy(data).to_string();
                    session_writer.add_event(EventType::Input, input_str);

                    // Forward to PTY
                    if let Err(e) = writer.write_all(data) {
                        eprintln!("Failed to write to PTY: {}", e);
                        break;
                    }
                    if let Err(e) = writer.flush() {
                        eprintln!("Failed to flush PTY: {}", e);
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                Err(e) => {
                    eprintln!("Error reading from stdin: {}", e);
                    break;
                }
            }
        }

        // Signal that input has ended
        session_writer.stop();
    });

    // Wait for child process to exit
    let exit_status = child.wait().context("Failed to wait for child process")?;

    // Stop recording
    session.stop();

    // Wait for threads to finish
    let _ = reader_handle.join();
    let _ = writer_handle.join();

    // Save the recording
    session.save().context("Failed to save recording")?;

    println!("\nRecording saved to: {}", output_path.display());
    println!("Exit status: {}", exit_status);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::recorded_size;

    /// The size of a window that a terminal really holds.
    const REAL: (u16, u16) = (120, 40);

    #[test]
    fn a_real_size_records_that_window() {
        assert_eq!(
            recorded_size(Some(REAL)).unwrap(),
            REAL,
            "a terminal that reports a window records the columns and the rows of it, in that order"
        );
    }

    #[test]
    fn a_run_that_measured_no_terminal_stops_the_recording() {
        assert!(
            recorded_size(None).is_err(),
            "a run that measured no terminal holds no geometry to open a pty with"
        );
    }

    #[test]
    fn a_terminal_that_reports_no_size_stops_the_recording() {
        assert!(
            recorded_size(Some((0, 0))).is_err(),
            "a terminal that carries no window answers the TIOCGWINSZ ioctl with zero columns and zero rows, and a 0x0 recording holds no cell to play back"
        );
        assert!(
            recorded_size(Some((0, 40))).is_err(),
            "a row of no columns holds no character"
        );
        assert!(
            recorded_size(Some((120, 0))).is_err(),
            "a window of no rows shows no line"
        );
    }

    #[test]
    fn the_smallest_window_is_still_a_window() {
        assert_eq!(
            recorded_size(Some((1, 1))).unwrap(),
            (1, 1),
            "one column and one row hold one character, so the rule stops at zero and no higher"
        );
    }
}
