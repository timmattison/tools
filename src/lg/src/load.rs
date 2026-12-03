//! The busy threads of the daemon.
//!
//! Each busy thread keeps one core at 100%. The daemon changes the count with
//! [`BusyThreads::resize`].

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

/// The name of each busy thread.
const THREAD_NAME: &str = "lg-busy";

/// One busy thread and the flag that stops it.
struct Busy {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl Busy {
    /// Starts a thread that spins until its flag is set.
    fn start() -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            })?;
        Ok(Self { stop, handle })
    }

    /// Sets the flag and waits until the thread ends.
    fn finish(self) {
        self.stop.store(true, Ordering::Relaxed);
        // A busy thread cannot panic, so the join has no error to report.
        let _ = self.handle.join();
    }
}

/// A set of busy threads that the daemon resizes.
///
/// The daemon holds its load behind this trait, so a test of the daemon can
/// give a load that fails to start a thread.
pub trait Load {
    /// Starts or stops threads until `count` threads run.
    ///
    /// # Errors
    ///
    /// Gives the error of the system when it cannot start a thread. The
    /// threads that started before the error keep running.
    fn resize(&mut self, count: u32) -> io::Result<()>;

    /// Stops threads until at most `count` threads run. It never starts a
    /// thread, thus it cannot fail.
    fn shrink_to(&mut self, count: u32);

    /// Gives the count of threads that run now.
    fn running(&self) -> u32;
}

/// The set of busy threads that run now.
#[derive(Default)]
pub struct BusyThreads {
    threads: Vec<Busy>,
}

impl BusyThreads {
    /// Makes a set with no thread.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts or stops threads until `count` threads run.
    ///
    /// A stop waits for each extra thread to end, so [`Self::running`] is the
    /// real count when the call returns.
    ///
    /// # Errors
    ///
    /// Gives the error of the system when it cannot start a thread. The
    /// threads that started before the error keep running.
    pub fn resize(&mut self, count: u32) -> io::Result<()> {
        self.shrink_to(count);
        let wanted = usize::try_from(count).unwrap_or(usize::MAX);
        while self.threads.len() < wanted {
            self.threads.push(Busy::start()?);
        }
        Ok(())
    }

    /// Stops threads until at most `count` threads run. It never starts a
    /// thread. It waits for each extra thread to end.
    pub fn shrink_to(&mut self, count: u32) {
        let wanted = usize::try_from(count).unwrap_or(usize::MAX);
        while self.threads.len() > wanted {
            if let Some(busy) = self.threads.pop() {
                busy.finish();
            }
        }
    }

    /// Gives the count of threads that run now.
    #[must_use]
    pub fn running(&self) -> u32 {
        u32::try_from(self.threads.len()).unwrap_or(u32::MAX)
    }
}

impl Load for BusyThreads {
    fn resize(&mut self, count: u32) -> io::Result<()> {
        Self::resize(self, count)
    }

    fn shrink_to(&mut self, count: u32) {
        Self::shrink_to(self, count);
    }

    fn running(&self) -> u32 {
        Self::running(self)
    }
}

impl Drop for BusyThreads {
    fn drop(&mut self) {
        for busy in self.threads.drain(..) {
            busy.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BusyThreads;

    #[test]
    fn a_resize_gives_the_count_that_the_call_asks_for() {
        let mut threads = BusyThreads::new();
        assert_eq!(threads.running(), 0);
        threads.resize(2).unwrap();
        assert_eq!(threads.running(), 2);
        threads.resize(1).unwrap();
        assert_eq!(threads.running(), 1);
        threads.resize(0).unwrap();
        assert_eq!(threads.running(), 0);
    }

    #[test]
    fn a_resize_to_the_same_count_changes_nothing() {
        let mut threads = BusyThreads::new();
        threads.resize(2).unwrap();
        threads.resize(2).unwrap();
        assert_eq!(threads.running(), 2);
        threads.resize(0).unwrap();
        threads.resize(0).unwrap();
        assert_eq!(threads.running(), 0);
    }

    #[test]
    fn a_shrink_stops_extra_threads_and_never_starts_one() {
        let mut threads = BusyThreads::new();
        threads.resize(2).unwrap();
        threads.shrink_to(3);
        assert_eq!(threads.running(), 2);
        threads.shrink_to(1);
        assert_eq!(threads.running(), 1);
    }
}
