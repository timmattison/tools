//! The log of a plugin: what the plugin writes through the `log` import, to its
//! standard output, and to its standard error.
//!
//! Two bounds hold the size. One call keeps its first [`CALL_LOG_BYTES`], and
//! the log of a plugin keeps its newest [`PLUGIN_LOG_BYTES`]. A write past a
//! bound never fails and never waits, thus it does not change the answer of the
//! plugin.

use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};

use bytes::Bytes;
use tokio::io::AsyncWrite;
use tokio::sync::watch;
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};
use wasmtime_wasi::p2::{OutputStream, Pollable, StreamResult};

#[cfg(test)]
mod tests;

/// The bytes that the host keeps of one call, over the `log` import, standard
/// output, and standard error together. Each line of the `log` import counts one
/// more byte, for its end.
pub const CALL_LOG_BYTES: usize = 64 * 1024;

/// The bytes that the log of one plugin keeps across its calls.
pub const PLUGIN_LOG_BYTES: usize = 1024 * 1024;

/// Where a line of the log comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogSource {
    /// The `log` import, with the level `debug`.
    Debug,
    /// The `log` import, with the level `info`.
    Info,
    /// The `log` import, with the level `warn`.
    Warn,
    /// The `log` import, with the level `error`.
    Error,
    /// The standard output of the plugin.
    Stdout,
    /// The standard error of the plugin. Rust writes the message of a panic
    /// there.
    Stderr,
    /// The host, for example a note about the bytes that a bound dropped.
    Host,
}

/// One line of the log of a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// Where the line comes from.
    pub source: LogSource,
    /// The text of the line, with no end of line. A byte that is not UTF-8 is
    /// U+FFFD, and each control character other than a tab is also U+FFFD.
    pub text: String,
}

/// The log of one plugin. It lives in memory, as long as a clone of it lives. A
/// clone reads and writes the same log.
#[derive(Debug, Clone, Default)]
pub struct PluginLog {
    lines: Arc<Mutex<Lines>>,
    /// Tells each receiver of [`PluginLog::changes`] about new lines.
    changes: watch::Sender<()>,
}

impl PartialEq for PluginLog {
    /// Two values are equal when they are the same log. The lines do not count.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.lines, &other.lines)
    }
}

/// The lines of a plugin log, with the oldest line first.
#[derive(Debug, Default)]
struct Lines {
    lines: VecDeque<LogLine>,
    /// The sum of [`cost`] over `lines`.
    cost: usize,
}

/// What a line adds to the size of a plugin log. The size of the line itself
/// counts too, thus empty lines do not fill the memory.
fn cost(line: &LogLine) -> usize {
    line.text.len() + size_of::<LogLine>()
}

impl PluginLog {
    /// The lines of the log, with the oldest line first.
    #[must_use]
    pub fn lines(&self) -> Vec<LogLine> {
        lock(&self.lines).lines.iter().cloned().collect()
    }

    /// A receiver that gets a notice after each call that added a line. A
    /// window that shows the log waits on it, and it reads
    /// [`PluginLog::lines`] again after each notice. The wait ends with an
    /// error when the last clone of the log goes away.
    #[must_use]
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    /// Moves the lines of one call to the end of the log. The lines of two
    /// calls that run at the same time do not mix.
    pub(crate) fn append(&self, call: &CallLogHandle) {
        let new_lines = std::mem::take(&mut *lock(&call.0)).into_lines();
        if new_lines.is_empty() {
            return;
        }
        self.keep(new_lines);
        // The lock is free again, thus a reader that wakes does not wait.
        self.changes.send_replace(());
    }

    /// Adds `new_lines`, and drops the oldest lines past the bound.
    fn keep(&self, new_lines: Vec<LogLine>) {
        let log = &mut *lock(&self.lines);
        for line in new_lines {
            log.cost += cost(&line);
            log.lines.push_back(line);
        }
        while log.cost > PLUGIN_LOG_BYTES {
            let Some(oldest) = log.lines.pop_front() else {
                break;
            };
            log.cost -= cost(&oldest);
        }
    }
}

/// Locks `mutex`, also after a panic of another thread. Each change of a log is
/// complete before its lock ends, thus the value is usable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `character`, or U+FFFD when it is a control character other than `kept`.
/// The plugin wrote the text, thus no control character reaches a terminal or a
/// window. A caller keeps the one control character that its text needs.
pub(crate) fn visible(character: char, kept: char) -> char {
    if character.is_control() && character != kept {
        char::REPLACEMENT_CHARACTER
    } else {
        character
    }
}

/// What one call wrote.
#[derive(Debug, Default)]
struct CallLog {
    /// The complete lines, in the order of their ends.
    lines: Vec<(LogSource, Vec<u8>)>,
    /// The open line of each stream.
    open: Vec<(LogSource, Vec<u8>)>,
    /// The bytes that count for the bound.
    kept: usize,
    /// The bytes that came after the bound.
    dropped: usize,
}

impl CallLog {
    /// Takes the part of `bytes` that is inside the bound, and counts the rest.
    fn admit<'a>(&mut self, bytes: &'a [u8]) -> &'a [u8] {
        // After the first dropped byte, the log keeps no later byte.
        let room = if self.dropped == 0 {
            CALL_LOG_BYTES - self.kept
        } else {
            0
        };
        let (inside, outside) = bytes.split_at(room.min(bytes.len()));
        self.kept += inside.len();
        self.dropped = self.dropped.saturating_add(outside.len());
        inside
    }

    /// Adds `bytes` to the open line of `source`, and completes each line that
    /// ends in them.
    fn write(&mut self, source: LogSource, bytes: &[u8]) {
        let inside = self.admit(bytes);
        let mut rows = inside.split(|&byte| byte == b'\n');
        let Some(mut row) = rows.next() else {
            return;
        };
        let index = match self.open.iter().position(|(open, _)| *open == source) {
            Some(index) => index,
            None => {
                self.open.push((source, Vec::new()));
                self.open.len() - 1
            }
        };
        let Some((_, open)) = self.open.get_mut(index) else {
            return;
        };
        for next in rows {
            open.extend_from_slice(row);
            self.lines.push((source, std::mem::take(open)));
            row = next;
        }
        open.extend_from_slice(row);
    }

    /// The lines of the call, and a note when the bound dropped a byte.
    fn into_lines(mut self) -> Vec<LogLine> {
        let mut dropped = self.dropped;
        for (source, mut text) in self.open {
            if self.dropped > 0 {
                let cut = cut_character(&text);
                text.truncate(text.len() - cut);
                dropped = dropped.saturating_add(cut);
            }
            if !text.is_empty() {
                self.lines.push((source, text));
            }
        }
        let mut lines: Vec<LogLine> = self
            .lines
            .into_iter()
            .map(|(source, text)| LogLine {
                source,
                text: String::from_utf8_lossy(&text)
                    .chars()
                    .map(|character| visible(character, '\t'))
                    .collect(),
            })
            .collect();
        if dropped > 0 {
            lines.push(LogLine {
                source: LogSource::Host,
                text: format!(
                    "The host dropped {dropped} bytes. It keeps the first {CALL_LOG_BYTES} bytes \
                     that one call writes."
                ),
            });
        }
        lines
    }
}

/// The number of bytes at the end of `text` that start a character and do not
/// complete it.
fn cut_character(text: &[u8]) -> usize {
    // A character has at most 4 bytes, thus only the last 3 can start one that
    // is not complete.
    let tail = text.len().min(3);
    (1..=tail)
        .find(|&count| {
            std::str::from_utf8(&text[text.len() - count..])
                .is_err_and(|error| error.valid_up_to() == 0 && error.error_len().is_none())
        })
        .unwrap_or(0)
}

/// The log of one call. A clone writes to the same log.
#[derive(Debug, Clone, Default)]
pub(crate) struct CallLogHandle(Arc<Mutex<CallLog>>);

impl CallLogHandle {
    /// Writes `message` as one line. A message with an end of line in it gives
    /// more than one line.
    pub(crate) fn write_line(&self, source: LogSource, message: &str) {
        let mut call = lock(&self.0);
        call.write(source, message.as_bytes());
        call.write(source, b"\n");
    }

    /// Writes `bytes` to the stream `source`.
    fn write_bytes(&self, source: LogSource, bytes: &[u8]) {
        lock(&self.0).write(source, bytes);
    }

    /// A standard output or a standard error that writes to this log.
    pub(crate) fn stream(&self, source: LogSource) -> LogStream {
        LogStream {
            call: self.clone(),
            source,
        }
    }
}

/// A standard output or a standard error of a call. It takes each write at
/// once, also past the bound of the log.
#[derive(Clone)]
pub(crate) struct LogStream {
    call: CallLogHandle,
    source: LogSource,
}

impl IsTerminal for LogStream {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for LogStream {
    fn p2_stream(&self) -> Box<dyn OutputStream> {
        Box::new(self.clone())
    }

    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

#[wasmtime_wasi::async_trait]
impl Pollable for LogStream {
    async fn ready(&mut self) {}
}

impl OutputStream for LogStream {
    fn write(&mut self, bytes: Bytes) -> StreamResult<()> {
        self.call.write_bytes(self.source, &bytes);
        Ok(())
    }

    fn flush(&mut self) -> StreamResult<()> {
        Ok(())
    }

    fn check_write(&mut self) -> StreamResult<usize> {
        Ok(CALL_LOG_BYTES)
    }
}

impl AsyncWrite for LogStream {
    fn poll_write(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.call.write_bytes(self.source, bytes);
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
