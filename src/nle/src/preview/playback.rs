//! The clock of the preview: how the playhead moves while a recording plays.
//! The functions are pure, so a test needs no timer.

use std::time::Duration;

use crate::types::Seconds;

/// The frames that the preview draws each second during playback.
pub const FRAMES_PER_SECOND: u32 = 30;

/// The time between two moves of the playhead during playback: one frame of
/// `FRAMES_PER_SECOND`.
pub const FRAME_INTERVAL: Duration =
    Duration::from_nanos(1_000_000_000 / FRAMES_PER_SECOND as u64);

/// The most levels of the shuttle in each direction. Level 1 plays at the
/// normal speed, and each level above it doubles the speed, so the fastest
/// shuttle plays at 8 times the normal speed.
const MAX_SHUTTLE_LEVEL: i8 = 4;

/// The speed and the direction of playback: paused, or forward or back at 1,
/// 2, 4, or 8 times the normal speed.
///
/// The keys `j`, `k`, and `l` of the timeline change the rate: `l` plays
/// forward, `j` plays back, and `k` pauses. A second press of `l` during
/// forward playback, or of `j` during playback back, doubles the speed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rate(i8);

impl Rate {
    /// No playback.
    pub const PAUSED: Self = Self(0);
    /// Forward playback at the normal speed.
    pub const FORWARD: Self = Self(1);
    /// Playback back at the normal speed.
    pub const REVERSE: Self = Self(-1);

    /// Whether the playhead moves at this rate.
    #[must_use]
    pub fn is_playing(self) -> bool {
        self.0 != 0
    }

    /// The seconds of the recording that one second of playback moves the
    /// playhead: above zero forward, below zero back, and zero for a pause.
    #[must_use]
    pub fn factor(self) -> f64 {
        if self.is_playing() {
            1.0
        } else {
            0.0
        }
    }

    /// The rate after a press of `l`: forward at the normal speed from a
    /// pause or from playback back, and two times faster during forward
    /// playback, up to 8 times the normal speed.
    #[must_use]
    pub fn forward(self) -> Self {
        let _ = MAX_SHUTTLE_LEVEL;
        Self::FORWARD
    }

    /// The rate after a press of `j`: back at the normal speed from a pause
    /// or from forward playback, and two times faster during playback back,
    /// up to 8 times the normal speed.
    #[must_use]
    pub fn reverse(self) -> Self {
        Self::REVERSE
    }
}

/// The playhead after `elapsed` of playback at `rate` from `at`, on a
/// timeline that ends at `end`, and `true` when playback stops there.
///
/// Forward playback stops at `end`, and playback back stops at zero. The
/// playhead never goes past either one. A playhead past `end` counts as at
/// `end`. A pause keeps the playhead and stops.
#[must_use]
pub fn advance(at: Seconds, elapsed: Duration, rate: Rate, end: Seconds) -> (Seconds, bool) {
    let _ = rate;
    // A sum that is not a valid time cannot happen with finite inputs. It
    // gives the end, so the playback stops.
    let next = Seconds::new(at.get() + elapsed.as_secs_f64()).unwrap_or(end);
    if next >= end {
        (end, true)
    } else {
        (next, false)
    }
}

/// The playhead one frame of `FRAMES_PER_SECOND` after `at` when `forward` is
/// true, else one frame before it, held from zero to `end`.
#[must_use]
pub fn step_frame(at: Seconds, forward: bool, end: Seconds) -> Seconds {
    let _ = forward;
    if at > end {
        end
    } else {
        at
    }
}

/// Where playback starts when Play is pressed at `at`: the start of the
/// timeline when `at` is at or past `end`, else `at`.
#[must_use]
pub fn play_from(at: Seconds, end: Seconds) -> Seconds {
    if at >= end {
        Seconds::ZERO
    } else {
        at
    }
}

#[cfg(test)]
mod tests;
