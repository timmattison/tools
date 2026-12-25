//! The output of the recorded program that waits for the terminal of the user.
//!
//! A thread of its own writes to that terminal, so a write that blocks does not
//! stop the read of the program.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The number of parts that wait for the terminal before [`Screen::show`]
/// waits. One part is one read of the program. A small number keeps the output
/// that stays after the end of the program small, so a slow terminal can take
/// it in a short time.
const WAITING_PARTS: usize = 4;

#[derive(Default)]
struct Waiting {
    parts: VecDeque<Vec<u8>>,
    /// Whether [`Screen::show`] adds a part to a full queue.
    no_wait: bool,
    /// Whether the queue takes no more parts.
    closed: bool,
}

/// The queue of the parts that the terminal did not take yet.
#[derive(Default)]
pub struct Screen {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

impl Screen {
    /// Starts the thread that writes each part to `terminal`, in the order of
    /// [`Screen::show`]. It ignores a write that fails. The thread ends after
    /// [`Screen::close`], when it wrote the parts that waited.
    pub fn start(terminal: impl Write + Send + 'static) -> (Arc<Self>, JoinHandle<()>) {
        let screen = Arc::new(Self::default());
        let writer = Arc::clone(&screen);
        let thread = thread::spawn(move || writer.write_to(terminal));
        (screen, thread)
    }

    /// Adds `part` for the terminal, and waits while the queue is full. A
    /// closed queue drops the part.
    ///
    /// After [`Screen::stop_waiting`], a full queue takes the part after
    /// `pause`. The pause limits how fast a process that stays behind can fill
    /// the memory.
    pub fn show(&self, part: Vec<u8>, pause: Duration) {
        let mut waiting = self
            .changed
            .wait_while(self.lock(), |waiting| {
                waiting.parts.len() >= WAITING_PARTS && !waiting.no_wait && !waiting.closed
            })
            .unwrap_or_else(|e| e.into_inner());
        if waiting.parts.len() >= WAITING_PARTS && !waiting.closed {
            drop(waiting);
            thread::sleep(pause);
            waiting = self.lock();
        }
        if !waiting.closed {
            waiting.parts.push_back(part);
            self.changed.notify_all();
        }
    }

    /// Makes [`Screen::show`] add each part, also to a full queue.
    pub fn stop_waiting(&self) {
        self.lock().no_wait = true;
        self.changed.notify_all();
    }

    /// Takes no more parts.
    pub fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Gives the next part. Waits for one, and gives `None` when the queue is
    /// closed and empty.
    fn next(&self) -> Option<Vec<u8>> {
        let mut waiting = self
            .changed
            .wait_while(self.lock(), |waiting| {
                waiting.parts.is_empty() && !waiting.closed
            })
            .unwrap_or_else(|e| e.into_inner());
        let part = waiting.parts.pop_front();
        self.changed.notify_all();
        part
    }

    fn write_to(&self, mut terminal: impl Write) {
        while let Some(part) = self.next() {
            let _ = terminal.write_all(&part).and_then(|()| terminal.flush());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, WAITING_PARTS};
    use std::io::{self, Write};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    /// The longest time of a wait. It bounds a hang, and no test measures it.
    const PATIENCE: Duration = testwait::EVENT_BOUND;

    /// The time in which a `show` that waits must not return.
    const QUIET_WHILE_FULL: Duration = Duration::from_millis(100);

    const PAUSE: Duration = Duration::from_millis(1);

    /// A terminal that takes one write for each message that the test sends,
    /// and all writes when the test drops the sender.
    struct Gated {
        gate: Receiver<()>,
        taken: Sender<Vec<u8>>,
    }

    impl Write for Gated {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let _ = self.gate.recv();
            let _ = self.taken.send(data.to_vec());
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Fixture {
        screen: Arc<Screen>,
        writer: JoinHandle<()>,
        gate: Sender<()>,
        taken: Receiver<Vec<u8>>,
    }

    impl Fixture {
        fn new() -> Self {
            let (gate, gate_of_terminal) = mpsc::channel();
            let (taken_by_terminal, taken) = mpsc::channel();
            let (screen, writer) = Screen::start(Gated {
                gate: gate_of_terminal,
                taken: taken_by_terminal,
            });
            Self {
                screen,
                writer,
                gate,
                taken,
            }
        }

        /// Gives the screen more parts than it holds: one in the write, and a
        /// full queue. The last part waits. The receiver gets a message when
        /// that `show` returns.
        fn show_one_part_too_many(&self) -> (Vec<Vec<u8>>, Receiver<()>) {
            let parts: Vec<Vec<u8>> = (0..WAITING_PARTS + 2)
                .map(|number| number.to_string().into_bytes())
                .collect();
            let (returned, last_returned) = mpsc::channel();
            let screen = Arc::clone(&self.screen);
            let shown = parts.clone();
            thread::spawn(move || {
                for part in shown {
                    screen.show(part, PAUSE);
                }
                let _ = returned.send(());
            });
            (parts, last_returned)
        }

        /// Lets the terminal take everything, and gives it after the end of the
        /// thread of the screen.
        fn finish(self) -> Vec<Vec<u8>> {
            self.screen.close();
            drop(self.gate);
            let taken = std::iter::from_fn(|| self.taken.recv_timeout(PATIENCE).ok()).collect();
            self.writer.join().expect("the thread of the screen ends");
            taken
        }
    }

    #[test]
    fn a_full_queue_waits_until_the_terminal_takes_a_part() {
        let fixture = Fixture::new();
        let (parts, returned) = fixture.show_one_part_too_many();
        assert!(returned.recv_timeout(QUIET_WHILE_FULL).is_err());
        fixture.gate.send(()).expect("the terminal takes a part");
        returned.recv_timeout(PATIENCE).expect("the part has room");
        assert_eq!(fixture.finish(), parts);
    }

    #[test]
    fn a_stop_of_the_wait_loses_no_part() {
        let fixture = Fixture::new();
        let (parts, returned) = fixture.show_one_part_too_many();
        assert!(returned.recv_timeout(QUIET_WHILE_FULL).is_err());
        fixture.screen.stop_waiting();
        returned
            .recv_timeout(PATIENCE)
            .expect("the show does not wait");
        assert_eq!(fixture.finish(), parts);
    }

    #[test]
    fn a_close_ends_the_thread_after_the_parts_that_wait() {
        let fixture = Fixture::new();
        fixture.screen.show(b"first".to_vec(), PAUSE);
        fixture.screen.show(b"second".to_vec(), PAUSE);
        // A producer that stays behind still holds the screen.
        let producer = Arc::clone(&fixture.screen);
        fixture.screen.close();
        producer.show(b"late".to_vec(), PAUSE);
        assert_eq!(fixture.finish(), [b"first".to_vec(), b"second".to_vec()]);
    }
}
