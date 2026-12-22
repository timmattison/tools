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
    /// U+FFFD.
    pub text: String,
}

/// The log of one plugin. A clone reads and writes the same log.
#[derive(Debug, Clone, Default)]
pub struct PluginLog(Arc<Mutex<VecDeque<LogLine>>>);

impl PluginLog {
    /// The lines of the log, with the oldest line first.
    #[must_use]
    pub fn lines(&self) -> Vec<LogLine> {
        lock(&self.0).iter().cloned().collect()
    }

    /// Moves the lines of one call to the end of the log. The lines of two
    /// calls that run at the same time do not mix.
    pub(crate) fn append(&self, _call: &CallLogHandle) {}
}

/// Locks `mutex`, also after a panic of another thread. Each change of a log is
/// complete before its lock ends, thus the value is usable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What one call wrote.
#[derive(Debug, Default)]
struct CallLog {}

/// The log of one call. A clone writes to the same log.
#[derive(Debug, Clone, Default)]
pub(crate) struct CallLogHandle(Arc<Mutex<CallLog>>);

impl CallLogHandle {
    /// Writes `message` as one line. A message with an end of line in it gives
    /// more than one line.
    pub(crate) fn write_line(&self, _source: LogSource, _message: &str) {}

    /// Writes `bytes` to the stream `source`.
    fn write_bytes(&self, _source: LogSource, _bytes: &[u8]) {}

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
