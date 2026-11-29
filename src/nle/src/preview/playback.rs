//! The clock of the preview: how the playhead moves while a recording plays.
//! The functions are pure, so a test needs no timer.

use std::sync::Arc;
use std::time::Duration;

use crate::pipeline::TimeMap;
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
        let level = self.0.unsigned_abs();
        if level == 0 {
            return 0.0;
        }
        // The level is at most `MAX_SHUTTLE_LEVEL`, so the shift cannot
        // overflow.
        let speed = f64::from(1_u8 << (level - 1));
        if self.0 < 0 {
            -speed
        } else {
            speed
        }
    }

    /// The rate after a press of `l`: forward at the normal speed from a
    /// pause or from playback back, and two times faster during forward
    /// playback, up to 8 times the normal speed.
    #[must_use]
    pub fn forward(self) -> Self {
        if self.0 > 0 {
            Self((self.0 + 1).min(MAX_SHUTTLE_LEVEL))
        } else {
            Self::FORWARD
        }
    }

    /// The rate after a press of `j`: back at the normal speed from a pause
    /// or from forward playback, and two times faster during playback back,
    /// up to 8 times the normal speed.
    #[must_use]
    pub fn reverse(self) -> Self {
        if self.0 < 0 {
            Self((self.0 - 1).max(-MAX_SHUTTLE_LEVEL))
        } else {
            Self::REVERSE
        }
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
    let at = if at > end { end } else { at };
    if !rate.is_playing() {
        return (at, true);
    }
    let next = elapsed.as_secs_f64().mul_add(rate.factor(), at.get());
    if next >= end.get() {
        (end, true)
    } else if next <= 0.0 {
        (Seconds::ZERO, true)
    } else {
        // A time that is not a valid time cannot happen with finite inputs.
        // It gives the end, so the playback stops.
        Seconds::new(next).map_or((end, true), |next| (next, false))
    }
}

/// The playhead one frame of `FRAMES_PER_SECOND` after `at` when `forward` is
/// true, else one frame before it, held from zero to `end`.
#[must_use]
pub fn step_frame(at: Seconds, forward: bool, end: Seconds) -> Seconds {
    let frame = 1.0 / f64::from(FRAMES_PER_SECOND);
    let next = if forward {
        at.get() + frame
    } else {
        at.get() - frame
    };
    if next >= end.get() {
        end
    } else {
        Seconds::new(next).unwrap_or(Seconds::ZERO)
    }
}

/// The playhead: a time of the rendered recording, the time of the project
/// timeline that it shows, and the time map of the render that the first time
/// is a time of.
///
/// The preview seeks the rendered recording, and the timeline draws project
/// time, before the filters. An edit that changes the render keeps the project
/// time of the playhead (decision D-820-2): the playhead stays at its place on
/// the timeline, and the preview shows the same part of the recording. Thus
/// the playhead keeps the map of its render, and `rendered_on` maps its project
/// time through the map of a new render.
#[derive(Debug, Clone, PartialEq)]
pub struct Playhead {
    /// The time of the render whose map is `map`.
    rendered: Seconds,
    /// The time of the project timeline that the playhead shows.
    project: Seconds,
    /// The time map of the render that `rendered` is a time of.
    map: Arc<TimeMap>,
}

impl Default for Playhead {
    /// The playhead at time zero of a render with no filter that changes time.
    fn default() -> Self {
        Self::start(Arc::new(TimeMap::identity()))
    }
}

impl Playhead {
    /// The playhead at the start of the render whose time map is `map`.
    #[must_use]
    pub fn start(map: Arc<TimeMap>) -> Self {
        Self::at_rendered(Seconds::ZERO, map)
    }

    /// The playhead at `rendered`, a time of the render whose time map is
    /// `map`. Its project time is the time that `map` gives back for it.
    #[must_use]
    pub fn at_rendered(rendered: Seconds, map: Arc<TimeMap>) -> Self {
        let project = time_or_zero(map.rendered_to_project(rendered.get()));
        Self {
            rendered,
            project,
            map,
        }
    }

    /// The playhead at `project`, a time of the project timeline, on the
    /// render whose time map is `map` and that ends at `end`. Its time of the
    /// render is the time that `map` gives for `project`, held from zero to
    /// `end`. It keeps `project` as its project time, also inside a stretch
    /// that a filter cuts, so the playhead stays where the pointer put it.
    #[must_use]
    pub fn at_project(project: Seconds, map: Arc<TimeMap>, end: Seconds) -> Self {
        let rendered = time_or_zero(map.project_to_rendered(project.get()));
        Self {
            rendered: if rendered > end { end } else { rendered },
            project,
            map,
        }
    }

    /// The time of the render whose time map is `map` that this playhead
    /// shows. On the render of the playhead, and on a render with an equal
    /// map, it is the time of the playhead. On a different map, it is the time
    /// that `map` gives for the project time of the playhead.
    #[must_use]
    pub fn rendered_on(&self, map: &Arc<TimeMap>) -> Seconds {
        // A map through the project time and back is not the identity: a
        // time inside an inserted pause comes back at the end of the pause.
        // Thus the same map keeps the time as it is.
        if Arc::ptr_eq(&self.map, map) || self.map == *map {
            return self.rendered;
        }
        time_or_zero(map.project_to_rendered(self.project.get()))
    }

    /// The time of the project timeline that the playhead shows.
    #[must_use]
    pub fn project(&self) -> Seconds {
        self.project
    }
}

/// `time` as a time, or zero when it is below zero or not finite. A time map
/// keeps the distance of a time before its first knot, so it can give a time
/// below zero.
fn time_or_zero(time: f64) -> Seconds {
    Seconds::new(time).unwrap_or(Seconds::ZERO)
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
