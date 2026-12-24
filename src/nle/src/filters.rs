//! The filters that ship with the app.
//!
//! The filters of issue #154 are span filters with typed options: each one is
//! registered with `register_with_options`, so the render refuses options that
//! break a rule of its type. The keys of the options are the field names
//! below, and they are a part of the project file format.

pub mod backspace;
pub mod color_scheme;
pub mod cursor;
pub mod fast_forward;
pub mod idle_compression;
pub mod keystroke_hud;
pub mod redaction;
pub mod time_dilation;
pub mod typing_speed;
pub mod viewport;

mod splice;

use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::format::format_positive_duration;
use crate::pipeline::{FilterRegistry, Knot, Mark, Span, SpanContext};
use crate::types::{
    AppliedFilter, Event, EventType, FilterKind, FilterOptions, FilterRegion, Seconds,
};

/// The kind of the filter that shortens the long pauses between events.
///
/// Options: `threshold` and `max_pause`, in seconds. Each gap between two
/// events that is longer than `threshold` becomes `max_pause` long.
/// `max_pause` must not be greater than `threshold`. A gap that crosses the
/// start or the end of the region stays, and so does the time after the last
/// event. A mark of an earlier filter keeps its place in its gap in
/// proportion, so a mark in a shortened gap shrinks with it. The filter puts a
/// mark at the start of each gap that it shortens, and the label of the mark
/// gives the time that the gap lost.
pub const PAUSE_REMOVAL: &str = "pause-removal";

/// The kind of the filter that puts a pause into the timeline.
///
/// Options: `at` and `duration`, in seconds. `at` is relative to the start of
/// the region. Each event and each mark at or after `at` moves later by
/// `duration`, so a pause at the time of a key comes before that key. The region gets longer
/// by `duration`, so the events after a range and the end of the timeline move
/// later by `duration` too, also when no event of the region moves. The normal
/// region is `All`.
///
/// `at` must not be past the end of the region: the end of a range, or the end
/// of the timeline when it comes first. The events after the region and the
/// end of the timeline are before such a point, but they move, so the render
/// refuses the point. A point past the end by `END_TOLERANCE` or less is the
/// end of the region, because the length of a range is the difference of its
/// bounds: 1.3 - 1.1 is 0.19999999999999996, not 0.2.
pub const PAUSE_INSERTION: &str = "pause-insertion";

/// The option of a pause insertion that holds its point. It is the name of the
/// field `PauseInsertion::at`.
const AT_OPTION: &str = "at";
/// The option of a pause insertion that holds its length. It is the name of the
/// field `PauseInsertion::duration`.
const DURATION_OPTION: &str = "duration";

/// How far past the end of its region, in seconds, the point of a pause
/// insertion can be before the render refuses it.
///
/// A microsecond is much larger than the rounding error of a time in a
/// recording, and much smaller than a pause that a person can see.
pub(crate) const END_TOLERANCE: f64 = 1e-6;

/// The kind of the filter that cuts the silence at the start and at the end.
///
/// Options: `leading` and `trailing`, each `true` when the options do not name
/// it. The leading silence is the time before the first input event: the
/// first input event moves to the start of the region, each later event moves
/// back by the same time, and each output event before it moves to the start,
/// in its order. Thus the screen that the user saw before the first key is
/// still there. The trailing silence is the time after the last output event:
/// each event after it moves back to it, and the end of the region comes back
/// to it. The end of the region is the end of a range, or the end of the
/// timeline when it comes first. A region with no input event keeps its
/// start, and a region with no output event keeps its end. The region gets
/// shorter by the silence, so on `All` the end of the timeline comes back, and
/// on a range the events after the range keep their gap from its end. A mark
/// of an earlier filter moves as an event at its time does.
pub const AUTO_TRIM: &str = "auto-trim";

/// A registry that holds every filter that ships with the app, under its
/// kind.
#[must_use]
pub fn registry() -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    backspace::register(&mut registry);
    cursor::register(&mut registry);
    idle_compression::register(&mut registry);
    color_scheme::register(&mut registry);
    time_dilation::register(&mut registry);
    fast_forward::register(&mut registry);
    keystroke_hud::register(&mut registry);
    redaction::register(&mut registry);
    typing_speed::register(&mut registry);
    viewport::register(&mut registry);
    register_with_options(&mut registry, PAUSE_REMOVAL, |span, options| {
        Ok(remove_pauses(span, options))
    });
    register_with_options(&mut registry, PAUSE_INSERTION, insert_pause);
    register_with_options(&mut registry, AUTO_TRIM, |span, options| {
        Ok(trim_silence(span, options))
    });
    registry
}

/// Register `filter` under `kind` as a span filter whose options have the
/// type `O`.
///
/// Before each call, the `FilterOptions` of the `AppliedFilter` are parsed as
/// `O`. Thus `O` holds the rules of the options: a missing key, a value of the
/// wrong type, and, with `#[serde(deny_unknown_fields)]`, a key that `O` does
/// not know. The filter answers `Ok` with a span, or `Err` with a reason when
/// its options do not fit its region. Options that do not parse, and an
/// `Err`, each fail the render with a render error that names the kind, says
/// that the options are invalid, and holds the reason.
///
/// The filter does not get the `SpanContext` of its region, because no filter
/// of this form reads the events outside its region or the size of the
/// terminal.
fn register_with_options<O, F>(registry: &mut FilterRegistry, kind: &str, filter: F)
where
    O: DeserializeOwned + 'static,
    F: Fn(Span, &O) -> Result<Span, String> + Send + Sync + 'static,
{
    registry.register_span(
        FilterKind::new(kind),
        move |span, _context: SpanContext<'_>, options: &FilterOptions| {
            options
                .parse::<O>()
                .map_err(|error| error.to_string())
                .and_then(|options| filter(span, &options))
                .map_err(|reason| format!("invalid options: {reason}"))
        },
    );
}

/// The options of pause removal, as the project file holds them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PauseRemovalFile {
    threshold: Seconds,
    max_pause: Seconds,
}

/// The options of pause removal, after the check that no pause gets longer.
#[derive(Deserialize)]
#[serde(try_from = "PauseRemovalFile")]
struct PauseRemoval {
    threshold: f64,
    max_pause: f64,
}

impl TryFrom<PauseRemovalFile> for PauseRemoval {
    type Error = String;

    fn try_from(file: PauseRemovalFile) -> Result<Self, String> {
        let (threshold, max_pause) = (file.threshold.get(), file.max_pause.get());
        if max_pause > threshold {
            return Err(format!(
                "max_pause {max_pause} s is greater than threshold {threshold} s, so it makes a pause longer"
            ));
        }
        Ok(Self {
            threshold,
            max_pause,
        })
    }
}

/// A gap between two events that pause removal shortens.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShortenedGap {
    /// The time of the event before the gap, before the filter.
    start: f64,
    /// The time of the event after the gap, before the filter.
    end: f64,
    /// The time of the start of the gap after the filter.
    position: f64,
    /// The time that the gap loses.
    lost: f64,
    /// The time that this gap and the shortened gaps before it lose.
    removed: f64,
}

impl ShortenedGap {
    /// The mark at the start of the gap after the filter. Its label gives the
    /// time that the gap lost.
    fn mark(&self) -> Mark {
        Mark {
            time: self.position,
            label: format!("Pause shortened by {}", format_positive_duration(self.lost)),
        }
    }
}

/// The time after pause removal of an event at `time`. `last` is the last
/// shortened gap that ends at or before the event, or `None` when there is
/// no such gap.
///
/// `shortened_gaps` places each gap with this function, and `remove_pauses`
/// moves each event with it, so the marks and the events agree.
fn time_after(last: Option<&ShortenedGap>, time: f64) -> f64 {
    // A rounding error must not put an event before the start of the gap
    // that was ahead of it.
    last.map_or(time, |gap| (time - gap.removed).max(gap.position))
}

/// The gaps that pause removal with `options` shortens in `events`, in time
/// order: each gap between two events that is longer than the threshold. Such
/// a gap becomes `max_pause` long. `events` are in time order.
///
/// This function is the one place that holds the rule that selects a gap.
/// `remove_pauses` moves the events and makes its marks from its answer, so
/// the marks and the render agree.
fn shortened_gaps(events: &[Event], options: &PauseRemoval) -> Vec<ShortenedGap> {
    let mut last: Option<ShortenedGap> = None;
    events
        .windows(2)
        .filter_map(|pair| {
            let [before, after] = pair else {
                return None;
            };
            let gap = after.time - before.time;
            (gap > options.threshold).then(|| {
                let lost = gap - options.max_pause;
                let shortened = ShortenedGap {
                    start: before.time,
                    end: after.time,
                    position: time_after(last.as_ref(), before.time),
                    lost,
                    removed: last.map_or(0.0, |ahead| ahead.removed) + lost,
                };
                last = Some(shortened);
                shortened
            })
        })
        .collect()
}

/// Shorten each gap of `span` that `shortened_gaps` finds to the max pause.
///
/// The gaps are measured in time order. The first event keeps its time, and
/// each later event moves earlier by the time that the gaps before it lost.
/// The answer keeps the time from the last event to the end of the region, so
/// the region gets shorter by the time that the gaps lost. Each mark of an
/// earlier filter moves by `moved_time`, and each shortened gap adds its own
/// mark (see `ShortenedGap::mark`). The two events of each shortened gap are
/// the knots of the time map, so a time in that gap shrinks with it, and a time
/// in a gap that stays keeps its distance from the events around it.
fn remove_pauses(span: Span, options: &PauseRemoval) -> Span {
    let Span {
        mut events,
        length,
        marks,
        knots: _,
    } = span;
    // A stable sort: events at one time keep their order.
    events.sort_by(|a, b| a.time.total_cmp(&b.time));
    let gaps = shortened_gaps(&events, options);
    // The old and the new time of each event, in time order.
    let mut moves = Vec::with_capacity(events.len());
    let mut knots = Vec::with_capacity(gaps.len() * 2);
    // The last gap that the events so far passed.
    let mut last: Option<&ShortenedGap> = None;
    let mut ahead = gaps.iter().peekable();
    for event in &mut events {
        let old = event.time;
        // The first event at the end of a gap passes that gap. Two gaps never
        // end at one time, because each one is longer than zero.
        let passed = ahead.next_if(|gap| gap.end <= old);
        last = passed.or(last);
        let new = time_after(last, old);
        if let Some(gap) = passed {
            knots.push(Knot::new(gap.start, gap.position));
            knots.push(Knot::new(old, new));
        }
        event.time = new;
        moves.push((old, new));
    }
    // The time after the last event, added to its new time. It is never
    // below zero, so the new length is never below the new last time.
    let length = moves
        .last()
        .map_or(length, |&(old, new)| (length - old) + new);
    let marks = marks
        .into_iter()
        .map(|mark| Mark {
            time: moved_time(mark.time, &moves),
            ..mark
        })
        .chain(gaps.iter().map(ShortenedGap::mark))
        .collect();
    Span {
        knots,
        events,
        length,
        marks,
    }
}

/// The new time of a mark at `time` after pause removal. `moves` holds the
/// old and the new time of each event, in time order.
///
/// A mark before the first event keeps its time, as that event does. A mark
/// in a gap keeps its place in the gap in proportion, so a mark in a
/// shortened gap shrinks with it, and a mark at the time of an event moves
/// with that event. A mark after the last event keeps its distance from that
/// event, as the end of the region does, so it never comes after the new
/// length.
fn moved_time(time: f64, moves: &[(f64, f64)]) -> f64 {
    let next = moves.partition_point(|&(old, _)| old <= time);
    let Some(&(before_old, before_new)) = next.checked_sub(1).and_then(|index| moves.get(index))
    else {
        return time;
    };
    let delay = time - before_old;
    let Some(&(after_old, after_new)) = moves.get(next) else {
        return delay + before_new;
    };
    // The event after the mark is later than the event before it, so the old
    // gap is above zero.
    let ratio = (after_new - before_new) / (after_old - before_old);
    // `max` and `min`, not `clamp`: `clamp` panics when its bounds cross.
    (before_new + delay * ratio).max(before_new).min(after_new)
}

/// The options of pause insertion: a pause at a point of a region.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseInsertion {
    /// The point of the pause, from the start of the region.
    pub at: Seconds,
    /// The length of the pause.
    pub duration: Seconds,
}

impl PauseInsertion {
    /// The filter that puts this pause into `region`.
    #[must_use]
    pub fn applied(self, region: FilterRegion) -> AppliedFilter {
        AppliedFilter {
            kind: FilterKind::new(PAUSE_INSERTION),
            region,
            options: FilterOptions::new()
                .with(AT_OPTION, self.at.get())
                .with(DURATION_OPTION, self.duration.get()),
        }
    }

    /// The pause of `filter`. It is `None` when the filter is of another kind,
    /// or when its options are not the options of a pause insertion.
    #[must_use]
    pub fn of(filter: &AppliedFilter) -> Option<Self> {
        if filter.kind.as_str() != PAUSE_INSERTION {
            return None;
        }
        filter.options.parse().ok()
    }
}

/// Put a pause of the duration at the point `at` of `span`.
///
/// Each event at or after the point moves later by the duration, and the
/// length of the region gets longer by the duration. Thus the pipeline moves
/// each event after the region and the end of the timeline later by the
/// duration, also when no event of the region moves. A point past the length
/// of the region by more than `END_TOLERANCE` is an error, because that shift
/// also moves the events after the region and the end of the timeline, which
/// are before the point. A point past the length by `END_TOLERANCE` or less
/// is the length, so an event at the end of the region moves. Each mark at or
/// after the point moves later by the duration too. The time map jumps over
/// the pause at the point, so a time at the point plays after the pause.
fn insert_pause(span: Span, options: &PauseInsertion) -> Result<Span, String> {
    let (at, duration) = (options.at.get(), options.duration.get());
    if at > span.length + END_TOLERANCE {
        return Err(format!(
            "at {at} s is past the end of the region, which is {} s long",
            span.length
        ));
    }
    let at = at.min(span.length);
    let later = |time: f64| if time >= at { time + duration } else { time };
    Ok(Span {
        knots: vec![Knot::new(at, at), Knot::new(at, at + duration)],
        events: span
            .events
            .into_iter()
            .map(|event| Event {
                time: later(event.time),
                ..event
            })
            .collect(),
        length: span.length + duration,
        marks: span
            .marks
            .into_iter()
            .map(|mark| Mark {
                time: later(mark.time),
                ..mark
            })
            .collect(),
    })
}

/// The options of auto-trim.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AutoTrim {
    #[serde(default = "on")]
    leading: bool,
    #[serde(default = "on")]
    trailing: bool,
}

/// The value of an auto-trim option that the options do not name.
fn on() -> bool {
    true
}

/// The times of the events of `events` that have the type `event_type`.
fn times_of<'a>(events: &'a [Event], event_type: &'a EventType) -> impl Iterator<Item = f64> + 'a {
    events
        .iter()
        .filter(move |event| event.event_type == *event_type)
        .map(|event| event.time)
}

/// Cut the silence at the two ends of `span`, by the rules on `AUTO_TRIM`.
///
/// The leading cut makes the length shorter by the time of the first input
/// event. The trailing cut makes the length the time of the last output
/// event. Each mark moves as an event at its time does.
///
/// Each cut is one knot of the time map, in the times before the filter. The
/// leading cut ends at the first input, which goes to 0. The trailing cut
/// starts at the last output, or at the first input when the last output
/// comes before it, and the time after the cut stays at the new length.
fn trim_silence(span: Span, options: &AutoTrim) -> Span {
    let Span {
        mut events,
        mut length,
        mut marks,
        knots: _,
    } = span;
    let mut knots = Vec::new();
    // The time that the leading cut removes, and the last output before
    // either cut.
    let mut removed = 0.0_f64;
    let last_output_before = times_of(&events, &EventType::Output).max_by(f64::total_cmp);
    if options.leading {
        if let Some(first_input) = times_of(&events, &EventType::Input).min_by(f64::total_cmp) {
            let earlier = |time: f64| (time - first_input).max(0.0);
            for event in &mut events {
                event.time = earlier(event.time);
            }
            for mark in &mut marks {
                mark.time = earlier(mark.time);
            }
            length = earlier(length);
            removed = first_input;
            knots.push(Knot::new(first_input, 0.0));
        }
    }
    if options.trailing {
        if let (Some(last_output), Some(before)) = (
            times_of(&events, &EventType::Output).max_by(f64::total_cmp),
            last_output_before,
        ) {
            for event in &mut events {
                event.time = event.time.min(last_output);
            }
            for mark in &mut marks {
                mark.time = mark.time.min(last_output);
            }
            length = last_output;
            knots.push(Knot::new(before.max(removed), last_output));
        }
    }
    Span {
        knots,
        events,
        length,
        marks,
    }
}

#[cfg(test)]
mod tests;
