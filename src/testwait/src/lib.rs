//! Test-only support for the time limit of a wait for an event.
//!
//! The crate holds two constants. A test that waits for an event takes
//! [`EVENT_BOUND`] as the time limit of the wait. [`PARTNER_LIFE`] is the life of
//! a child that must still run at the end of that wait.
//!
//! # Why the limit is long
//!
//! A time limit of a wait only catches a hang. The wait ends when the event
//! occurs, thus a long limit costs nothing in a run that passes. A short limit
//! is a guess about the speed of the machine. A loaded machine makes the guess
//! wrong, and the test then fails while the code under test is correct.
//!
//! # A wait for an event, and a wait for nothing
//!
//! Two other waits look the same in the source, and they are different:
//!
//! - A **quiet time** is a wait in which nothing must occur. It always runs to
//!   its end, thus it is short. Its constant has the word `QUIET` in its name.
//! - A **settle time** gives a child a moment that no event reports. Its
//!   constant has the word `SETTLE` in its name.
//!
//! A **poll interval** is the pause between two looks at a state. Its constant
//! has the word `POLL` in its name. It is not the limit of the wait: the loop
//! around it takes [`EVENT_BOUND`].
//!
//! `repo_guards::wait_bounds` reads these names. It refuses each limit of a
//! wait below 60 s that has no such name.
//!
//! # A limit has a partner
//!
//! Some tests prove that a tool does not wait for a slow child. The child then
//! sleeps for a time, and the limit of the test must be shorter than that time.
//! Other tests wait until a tool shows a child, and the child must run until
//! then. Make the child live longer than all of the waits of the test together,
//! for example for [`PARTNER_LIFE`]. Do not make the limit shorter.

use std::time::Duration;

/// The time limit of a wait for an event.
///
/// The limit only catches a hang. Use this value, or a larger one, for each
/// wait of a test for an event. If one step of a test contains a different
/// wait, use a multiple of this value for the step.
pub const EVENT_BOUND: Duration = Duration::from_secs(60);

/// The life of a child that must outlive the waits of a test.
///
/// It is ten times [`EVENT_BOUND`], because one test can hold some waits. The
/// test ends the child, thus a long life costs nothing in a run that passes.
pub const PARTNER_LIFE: Duration = EVENT_BOUND.saturating_mul(10);
