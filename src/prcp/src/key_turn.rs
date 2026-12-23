//! Who reads the keys of the terminal: the key listener or a question.
//!
//! Two readers at the same time are wrong. `crossterm` polls and then reads. A
//! question can take the key between the two, and the read then blocks without
//! end. The system then suspends the run when it goes to the background.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The turn to read the keys.
pub(crate) struct KeyTurn {
    state: Mutex<State>,
    /// Wakes a question when the listener ends its wait.
    listener_left: Condvar,
    /// The longest time that a question waits for the listener.
    limit: Duration,
}

#[derive(Default)]
struct State {
    question_open: bool,
    listener_waits: bool,
}

/// The keys belong to a question until the drop of this guard.
#[must_use = "the listener takes the keys back at the drop of this guard"]
pub(crate) struct KeysTaken<'a> {
    turn: &'a KeyTurn,
}

impl KeyTurn {
    /// Make a turn. A question waits for the listener for at most `limit`.
    pub(crate) fn new(limit: Duration) -> Self {
        Self {
            state: Mutex::default(),
            listener_left: Condvar::new(),
            limit,
        }
    }

    /// Run `wait`, the wait of the key listener for an event. Give `None`, and
    /// do not call `wait`, when a question has the keys.
    pub(crate) fn listen<T>(&self, wait: impl FnOnce() -> T) -> Option<T> {
        {
            let mut state = self.state();
            if state.question_open {
                return None;
            }
            state.listener_waits = true;
        }
        let event = wait();
        self.state().listener_waits = false;
        self.listener_left.notify_all();
        Some(event)
    }

    /// Give the keys to a question. Return when the listener is out of its wait,
    /// or after the limit of [`Self::new`]. No new wait of the listener starts
    /// from the start of this call to the drop of the guard.
    pub(crate) fn take(&self) -> KeysTaken<'_> {
        let mut state = self.state();
        state.question_open = true;
        drop(
            self.listener_left
                .wait_timeout_while(state, self.limit, |state| state.listener_waits),
        );
        KeysTaken { turn: self }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for KeysTaken<'_> {
    fn drop(&mut self) {
        self.turn.state().question_open = false;
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "each expect names a step of the test, and a failure of one is a broken test"
)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;

    /// It only bounds a hang.
    const HANG_LIMIT: Duration = Duration::from_secs(60);

    /// How long the listener stays in its wait after the question opens. A
    /// question that does not wait then finds the listener still there.
    const STILL_IN_THE_WAIT: Duration = Duration::from_millis(100);

    #[test]
    fn the_listener_does_not_wait_while_a_question_is_open() {
        let turn = KeyTurn::new(HANG_LIMIT);
        let _keys = turn.take();

        let event = turn.listen(|| unreachable!("the question has the keys"));

        assert_eq!(event, None::<()>);
    }

    #[test]
    fn the_listener_waits_again_after_the_question() {
        let turn = KeyTurn::new(HANG_LIMIT);

        drop(turn.take());

        assert_eq!(turn.listen(|| 1), Some(1));
    }

    #[test]
    fn a_question_waits_until_the_listener_ends_its_wait() {
        let turn = KeyTurn::new(HANG_LIMIT);
        let left = AtomicBool::new(false);
        let (inside, listener_is_inside) = mpsc::channel();

        thread::scope(|scope| {
            let listener = scope.spawn(|| {
                turn.listen(|| {
                    inside.send(()).expect("the test waits for the listener");
                    while !turn.state().question_open {
                        thread::sleep(Duration::from_millis(1));
                    }
                    thread::sleep(STILL_IN_THE_WAIT);
                    left.store(true, Ordering::SeqCst);
                })
            });
            listener_is_inside
                .recv()
                .expect("the listener must start its wait");

            let keys = turn.take();
            let listener_had_left = left.load(Ordering::SeqCst);

            // The listener looks for the open question, so the keys stay taken
            // until it ends. Else a failure of this test is a hang.
            listener.join().expect("the listener must end");
            drop(keys);
            assert!(
                listener_had_left,
                "the question got the keys while the listener was in its wait"
            );
        });
    }

    // A listener whose terminal closed never leaves `crossterm`.
    #[test]
    fn a_listener_that_never_leaves_does_not_hold_a_question() {
        let turn = KeyTurn::new(Duration::ZERO);
        let (inside, listener_is_inside) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();

        let listener = &turn;
        thread::scope(|scope| {
            scope.spawn(move || {
                listener.listen(move || {
                    inside.send(()).expect("the test waits for the listener");
                    // Ends when the test drops the other end.
                    let _ = ended.recv();
                })
            });
            listener_is_inside
                .recv()
                .expect("the listener must start its wait");

            drop(turn.take());

            drop(end);
        });
    }
}
