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
    #[expect(dead_code, reason = "the next change waits for the listener")]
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

    /// Give the keys to a question.
    pub(crate) fn take(&self) -> KeysTaken<'_> {
        self.state().question_open = true;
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
mod tests {
    use super::*;

    /// It only bounds a hang.
    const HANG_LIMIT: Duration = Duration::from_secs(60);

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
}
