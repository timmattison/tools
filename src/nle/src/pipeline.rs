//! The filter pipeline: it runs filters over the events of a timeline, and it
//! flattens an edit project into one recording.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::annotation::{Annotation, AnnotationMarker};
use crate::error::NleError;
use crate::filters::redaction;
use crate::splice::Spliced;
use crate::types::{
    AppliedFilter, Chapter, EditProject, Event, FilterKind, FilterOptions, FilterRegion, Recording,
    Seconds,
};
use crate::zoom::{Zoom, ZoomMarker};

mod time_map;

pub use time_map::{Knot, TimeMap};

/// A filter: a pure function from the events of a region to new events, or an
/// error message.
///
/// This is the event form. `InPlaceFilterFn` is the in-place form, for a
/// filter that rewrites its region and moves nothing. `SpanFilterFn` is the
/// span form, for a filter that changes the length of its region.
/// `CutFilterFn` is the cut form, for a filter that removes events and the time
/// that they take. `ScreenFilterFn` is the screen form, for a filter that
/// rewrites its region and can change the size of the screen.
///
/// The pipeline calls a filter once for each `AppliedFilter` that names it.
/// What a filter sees, and what the pipeline does with its answer:
///
/// 1. The filter is looked up by its kind. An unknown kind is a render error.
/// 2. The events are split, in order, into those before the region, those
///    inside it, and those after it. The region `All` starts at 0 and has no
///    end. A range holds its start and not its end.
/// 3. The filter sees only the events inside the region. Their times are
///    relative to the start of the region, so a filter works the same on
///    `All` and on a range. A region with no event still calls the filter,
///    with an empty slice.
/// 4. The filter answers `Ok` with new events, also relative to the region
///    start, or `Err` with a message. An `Err` fails the pipeline with a
///    render error. Its text names the kind and holds the message.
/// 5. Each answered time must be finite, and it must not be below zero on the
///    timeline (relative time plus region start). Else the pipeline fails
///    with a render error that names the kind.
/// 6. The shift is the last time of the answer minus the last time of the
///    events that the filter saw (0 for an empty list). The events after the
///    region move by the shift, so the gap between the last event of the
///    region and the next event stays the same.
/// 7. The result is the events before the region, then the answer moved back
///    onto the timeline, then the events after the region. It is then put in
///    time order with a stable sort: events at one time keep the order that
///    they had. Thus a filter need not return its events in order.
/// 8. The end of the timeline moves by the shift when it is at or after the
///    region start. It is never less than the time of the last event.
/// 9. The marks of the earlier filters split like the events. An event filter
///    does not see them. A mark inside the region keeps its time, and a mark
///    after the region moves by the shift. A mark never comes after the end
///    of the timeline, and the marks are in a stable time order.
/// 10. A chapter time moves with the events, by `move_chapter`. A chapter
///     before the region stays. A chapter at or after the region end moves by
///     the shift. A chapter inside the region keeps its place between the
///     events around it. If the filter adds or removes events, it keeps its
///     place in proportion to the last time of the region instead.
/// 11. The time map of the render moves as a chapter time does in step 10:
///     its knots are the pairs of times that `move_chapter` uses, and the end
///     of the region. A time after a knot is never below the time after of
///     the knot before it, so the map never decreases.
///
/// The region of a later filter is in the time that the earlier filters leave.
/// After the last filter, `FilterRegistry::run` fails when an event time or
/// the end of the timeline is not finite, because a shift can overflow.
pub type FilterFn = dyn Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync;

/// A place on the timeline that a filter or an analyzer marks, for example the
/// start of an idle period that a filter compressed. The timeline shows each mark
/// of the render and each mark of an analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The time of the mark in seconds.
    pub time: f64,
    /// The text of the mark.
    pub label: String,
}

/// What an in-place filter knows about its region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegionView {
    /// The length of the region in seconds: from its start to its end, or to
    /// the end of the timeline when that comes first. It is never below zero.
    pub length: f64,
    /// True when nothing of the timeline comes after the region: no event
    /// comes after it, and it reaches the end of the timeline. The region
    /// `All` is always open.
    pub open: bool,
}

/// An in-place filter: a pure function that rewrites the events of a region
/// and keeps the region in its place on the timeline.
///
/// Use an in-place filter when the filter changes what the events say and
/// not when they occur, for example a filter that rewrites escape sequences.
/// The pipeline calls it once for each `AppliedFilter` that names it. Steps 1
/// to 3 and step 7 of `FilterFn` are the same. The other steps are:
///
/// 1. The filter gets the events inside the region, relative to its start,
///    and a `RegionView`. The view tells the length of the region, and
///    whether anything of the timeline comes after it. Thus a filter that
///    sets a state of the terminal can set it back at the end of a range, and
///    leave it at the end of the recording.
/// 2. The filter answers `Ok` with new events, or `Err` with a message. An
///    `Err` fails the pipeline with a render error. Its text names the kind
///    and holds the message.
/// 3. Each answered time is checked as in step 5 of `FilterFn`, with the same
///    error. It must also be inside the region: from 0 to the length of the
///    region, both included. Else the pipeline fails with a render error that
///    names the kind.
/// 4. Nothing moves: the events after the region keep their times, the end
///    of the timeline stays, and no chapter moves. An answered time goes back
///    onto the timeline as the relative time plus the region start, but never
///    after the end of the region, because that sum can round up. Thus an
///    answered event at the length lands on the end of the region, and it
///    comes before an event after the region at the same time.
/// 5. The marks of the earlier filters split as in step 9 of `FilterFn`. An
///    in-place filter does not see them, and each mark keeps its time.
pub type InPlaceFilterFn =
    dyn Fn(&[Event], RegionView, &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync;

/// The size of a terminal, in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    /// The number of columns.
    pub width: u16,
    /// The number of rows.
    pub height: u16,
}

impl TerminalSize {
    /// The size of a VT100: 80 columns and 24 rows.
    pub const VT100: Self = Self {
        width: 80,
        height: 24,
    };
}

/// What a span filter or a cut filter knows about the timeline outside its
/// region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpanContext<'a> {
    /// The events before the region, at their times on the timeline, in the
    /// order that they play. A filter that keeps a model of the screen replays
    /// them to get the screen at the start of the region.
    pub before: &'a [Event],
    /// The events after the region, at their times on the timeline before
    /// the pipeline moves them, in the order that they play. A filter that
    /// reads the output of each input event finds from them if the end of the
    /// region cuts the output of its last input event.
    pub after: &'a [Event],
    /// The size of the terminal that the events draw on.
    pub size: TerminalSize,
    /// True when a screen filter at an earlier step rewrote an event that is
    /// in the region at this step. A screen filter writes cells of the screen,
    /// so the output that it rewrote holds no line feed. A step that changes
    /// times and overlaps such a part moves the part with its events when
    /// each event of its answer pairs with the event of the region at the
    /// same index. Else, for example after a backspace removal or a step that
    /// answers its events in a different order, the part covers the whole
    /// answer of that step, so the value can be true for an event that no
    /// screen filter wrote.
    pub screen_rewritten: bool,
}

/// The parts of the timeline that screen filters rewrote. Each part is a
/// closed interval `[a, b]` of times on the timeline.
#[derive(Debug, Default)]
struct RewrittenParts(Vec<(f64, f64)>);

impl RewrittenParts {
    /// Record that a screen filter rewrote the events from `start` to `top`.
    fn add(&mut self, start: f64, top: f64) {
        self.0.push((start, top));
    }

    /// Whether a part overlaps the region that holds the events with
    /// `start <= time < region_end`. A screen filter answers events in the
    /// closed range up to `top`, so its restore event sits at `top`. Thus a
    /// region that starts at `top` overlaps, and a region that ends at `a`
    /// does not.
    fn overlaps(&self, start: f64, region_end: f64) -> bool {
        self.0.iter().any(|&(a, b)| a < region_end && b >= start)
    }

    /// Move each part through one step that changes times. A part before the
    /// region stays. A part after the region moves by `shift`. A part that
    /// overlaps the region goes to the new times of its own events when the
    /// step is paired. Else the part grows to cover `start` to
    /// `answered_end`. A part with no event left in it drops.
    ///
    /// A filter need not answer its events in their order, so an index alone
    /// does not pair two events. The step is paired when it answers as many
    /// events as its region held, and event `i` of the answer has the type of
    /// event `i` of the region and keeps its data or its time. A change of
    /// speed keeps the data, and a redaction keeps the time.
    fn move_through(&mut self, step: &TimeStep<'_>) {
        let paired = step.answer.len() == step.old.len()
            && step.old.iter().zip(step.answer).all(|(old, new)| {
                old.event_type == new.event_type && (old.data == new.data || old.time == new.time)
            });
        self.0 = self
            .0
            .iter()
            .filter_map(|&(a, b)| {
                let mut low = f64::INFINITY;
                let mut high = f64::NEG_INFINITY;
                let mut cover = |time: f64| {
                    low = low.min(time);
                    high = high.max(time);
                };
                // The piece before the region stays.
                if a < step.start {
                    cover(a);
                    cover(b.min(step.start));
                }
                // The piece after the region moves by the shift.
                if b >= step.region_end {
                    cover(a.max(step.region_end) + step.shift);
                    cover(b + step.shift);
                }
                // The piece inside the region goes where the step put its events.
                if a < step.region_end && b >= step.start {
                    if paired {
                        for (&old, event) in step.old_times.iter().zip(step.answer) {
                            if (a..=b).contains(&old) {
                                cover(step.start + event.time);
                            }
                        }
                    } else {
                        cover(step.start);
                        cover(step.answered_end);
                    }
                }
                // A part with no event left in it drops.
                (low <= high).then_some((low, high))
            })
            .collect();
    }
}

/// One step that changes times, as the rewritten parts see it.
struct TimeStep<'a> {
    /// The start of the region of the step on the timeline.
    start: f64,
    /// The end of the region. The region holds the events with
    /// `start <= time < region_end`.
    region_end: f64,
    /// How far the step moves the events after its region.
    shift: f64,
    /// The time on the timeline of each event of the region before the step,
    /// in the order of the region.
    old_times: &'a [f64],
    /// The events of the region before the step, with times relative to
    /// `start`, in the order of the region. Only a part that overlaps the
    /// region reads them, so a step that no part overlaps can give none.
    old: &'a [Event],
    /// The answer of the step, with times relative to `start`.
    answer: &'a [Event],
    /// The end of the answer on the timeline.
    answered_end: f64,
}

/// A region of the timeline as a span filter sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    /// The events of the region, with times relative to its start.
    pub events: Vec<Event>,
    /// The length of the region in seconds.
    pub length: f64,
    /// The marks of the region, with times relative to its start.
    pub marks: Vec<Mark>,
    /// The knots of the time map of the filter, with times relative to the
    /// start of the region. Each one pairs a time of the region before the
    /// filter with the time that the filter moves it to, by the rules of
    /// `TimeMap`. The pipeline gives the filter no knot. The filter answers
    /// the knots of its result, so that each time maps where the filter moves
    /// an event or a mark at that time. Step 9 of `SpanFilterFn` gives what
    /// the pipeline does with them.
    pub knots: Vec<Knot>,
}

/// The render of a project: one recording, the marks of the filters, and the
/// time map.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    /// The recording that the project flattens into.
    pub recording: Recording,
    /// The marks of the filters, in time order, on the timeline of the
    /// recording.
    pub marks: Vec<Mark>,
    /// The map from a time of the project timeline, before the filters, to
    /// the time of the recording, after them, and back. Each step that
    /// changes time adds its part: a span filter by its knots, a cut filter
    /// by its cuts, and an event filter by the rule of `move_chapter`. An
    /// in-place filter and a screen filter add nothing. Thus a project with
    /// no filter that changes time has a map with no knot, which gives each
    /// time as it gets it.
    pub time_map: TimeMap,
    /// The stages of the timeline: entry `i` is the timeline after the first
    /// `i` filters of the project, which is the timeline that filter `i`
    /// gets. The first entry is the timeline before the filters, and the last
    /// one is the timeline of the recording. Thus a project with `n` filters
    /// has `n + 1` stages.
    pub stages: Vec<Stage>,
    /// The times of the project timeline where a redaction
    /// (`crate::filters::redaction`) changed the data of an event, in time
    /// order. Each redaction adds one time for each event that it changed, so
    /// an event that two redactions changed gives its time two times. An event
    /// at a time that an earlier filter cut has the time that
    /// `TimeMap::rendered_to_project` gives: the start of the removed stretch.
    /// Thus the playhead is at the time when the event plays.
    pub redactions: Vec<f64>,
}

/// The times of the timeline between two filters of a project.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    /// The map from a time of the project timeline to a time of this timeline,
    /// and back. Two stages share one map when the filter between them changes
    /// no time.
    pub time_map: Arc<TimeMap>,
    /// The end of this timeline, in seconds. It is the length of the region
    /// `All` of the next filter.
    pub end: f64,
}

/// A span filter: a pure function from a region and its length to new events
/// and a new length, or an error message.
///
/// Use a span filter when the filter changes the length of its region, for
/// example a change of speed. The pipeline calls it once for each
/// `AppliedFilter` that names it. Steps 1 to 3 and 7 to 8 of `FilterFn` are the
/// same. The other steps are:
///
/// 1. The length of the region is from its start to its end, or to the end of
///    the timeline when the end of the timeline comes first. It is never below
///    zero, so a region that starts after the end of the timeline has the
///    length 0. For the region `All`, the length is the end of the timeline.
/// 2. The filter gets a `Span` with the events inside the region, relative to
///    its start, and the length. It also gets a `SpanContext`: the events
///    before the region, the events after it, the size of the terminal, and
///    whether a screen filter at an earlier step rewrote part of the region.
///    It answers `Ok` with a new `Span`, or `Err` with a message.
/// 3. An `Err` fails the pipeline with a render error. Its text names the kind
///    and holds the message.
/// 4. Each answered time is checked as in step 5 of `FilterFn`, with the same
///    error.
/// 5. The answered length must be finite. It must not be below zero, and it
///    must not be below the largest answered time. Else the pipeline fails
///    with a render error that names the kind and the length.
/// 6. The shift is the answered length minus the length. The events after the
///    region move by the shift, also when the region holds no event. The end
///    of the timeline moves by the shift as in step 8 of `FilterFn`.
/// 7. The `Span` also holds the marks inside the region, relative to its
///    start. The filter answers the marks of its result: it moves each mark
///    that it keeps as it moves time, and it can add marks. Each answered mark
///    time must be finite, not below zero, and not after the answered length.
///    Else the pipeline fails with a render error that names the kind. The
///    marks after the region move by the shift, as in step 9 of `FilterFn`.
/// 8. A chapter time moves through the time map of the step, which step 9
///    gives, by `TimeMap::project_to_rendered`. Thus a chapter gets the time
///    that the time map of the render gives it, and a filter that moves its
///    marks by its knots puts a mark and a chapter at one time at the same
///    place. A chapter before the region stays, and a chapter after the region
///    moves by the shift. Inside the region, a chapter moves linearly between
///    two knots, thus with no knot it scales from the start of the region. A
///    chapter inside a stretch that the filter removes moves to the start of
///    the cut, and a chapter at an inserted pause plays after the pause. The
///    events around a chapter do not move it.
/// 9. The `Span` also holds the knots of the time map of the filter. The
///    pipeline gives the filter no knot, and the filter answers the knots of
///    its result, relative to the region start, by the rules of `TimeMap`.
///    A time of a knot that is not finite, or that is below the same time of
///    the knot before it, fails the pipeline with a render error that names
///    the kind. The pipeline holds each knot inside the region: its time
///    before from 0 to the length, and its time after from 0 to the answered
///    length. It then adds a knot at the start of the region, from 0 to 0,
///    and a knot at the end, from the length to the answered length. Thus a
///    filter that answers no knot scales its region from its start, and a
///    filter that changes no time answers none. A time before the region
///    does not move, and a time after it moves by the shift.
pub type SpanFilterFn =
    dyn Fn(Span, SpanContext<'_>, &FilterOptions) -> Result<Span, String> + Send + Sync;

/// A cut filter: a pure function that marks the events of a region to remove.
/// The pipeline removes them and the time that they take.
///
/// Use a cut filter when the filter removes events and their time, for example
/// the backspace removal filter. The pipeline calls it once for each
/// `AppliedFilter` that names it. Steps 1 to 3 and 7 to 8 of `FilterFn` are the
/// same. The other steps are:
///
/// 1. The length of the region is as in step 1 of `SpanFilterFn`.
/// 2. The filter gets the events inside the region, relative to its start, and
///    a `SpanContext`. It answers `Ok` with one mark for each event, in the
///    order of the events, true for an event to remove. Or it answers `Err`
///    with a message.
/// 3. An `Err` fails the pipeline with a render error. Its text names the kind
///    and holds the message. A count of marks that is not the count of events
///    also fails it, with a render error that names the kind and both counts.
/// 4. The cut of a run of removed events is the time from its first event to
///    the next kept event, or to the end of the region. Each kept event moves
///    earlier by the cuts before it. The length of the region becomes the old
///    length less all cuts, but never below the last kept event.
/// 5. The shift is the new length minus the length. The events after the region
///    and the end of the timeline move as in step 6 of `SpanFilterFn`.
/// 6. A chapter time moves by `move_chapter`, as in step 10 of `FilterFn`.
///    Inside the region, a chapter moves earlier by the cuts before it, and a
///    chapter inside a cut moves to the place of the cut.
/// 7. The marks of the earlier filters split as in step 9 of `FilterFn`. A cut
///    filter does not see them. A mark inside the region moves as a chapter
///    does in step 6. Thus it moves earlier by the cuts before it, and a mark
///    inside a cut moves to the place of the cut, where the next kept event
///    goes.
/// 8. The time map of the render takes the cuts. The filter answers no knot,
///    because the pipeline knows each cut. A time inside a cut maps to the
///    place of the cut, and the place of the cut maps back to the start of
///    the removed stretch.
pub type CutFilterFn =
    dyn Fn(&[Event], SpanContext<'_>, &FilterOptions) -> Result<Vec<bool>, String> + Send + Sync;

/// What a screen filter knows about its region and its screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenView<'a> {
    /// The same value that an in-place filter gets for this region.
    pub region: RegionView,
    /// The size of the screen at this step.
    pub size: TerminalSize,
    /// The events before the region, with their times on the timeline.
    pub before: &'a [Event],
    /// True when the region is `All`, the whole timeline. Only a filter on
    /// such a region can change the size of the screen.
    pub whole_timeline: bool,
}

/// The answer of a screen filter: new events and the size of the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// The events of the region, with times relative to its start.
    pub events: Vec<Event>,
    /// The size of the screen for the later steps.
    pub size: TerminalSize,
}

/// A screen filter: a pure function that rewrites the events of a region,
/// keeps the region in its place on the timeline, and can change the size of
/// the screen.
///
/// Use a screen filter when the filter must know what is on the screen, for
/// example a box that shows the keys that the user presses, or when it changes
/// how big the screen is, for example a crop. The pipeline calls it once for
/// each `AppliedFilter` that names it. Steps 1 to 3 and step 7 of `FilterFn`
/// are the same. The other steps are:
///
/// 1. The filter gets the events inside the region, relative to its start,
///    and a `ScreenView`. The view holds the `RegionView` that an in-place
///    filter gets, the size of the screen at this step, the events before
///    the region with their times on the timeline, and `whole_timeline`, which
///    is true only for the region `All`. A range that holds each event is not
///    `All`, thus a filter reads `whole_timeline` and not `RegionView::open`
///    to know if it can change the size. The size of the first step
///    is the padded size that `FilterRegistry::render` gives: the largest
///    width and the largest height of the clips that play. Or it is the size
///    that `FilterRegistry::run_on` takes. A later step gets the size that
///    the step before it gave.
/// 2. The filter answers `Ok` with a `Screen`, or `Err` with a message. An
///    `Err` fails the pipeline with a render error. Its text names the kind
///    and holds the message, as for an in-place filter.
/// 3. The answered width and the answered height must each be at least 1.
///    Else the pipeline fails with a render error that names the kind and the
///    size.
/// 4. When the region is not `All`, the answered size must be the size of the
///    view. Only a filter on the region `All` can change the size of the
///    screen. Else the pipeline fails with a render error that names the kind
///    and both sizes.
/// 5. The answered size is the size of the later steps, and at the end it is
///    the size of the rendered recording.
/// 6. Each answered time is checked as in steps 3 and 4 of `InPlaceFilterFn`,
///    with the same errors. Nothing moves: the events after the region keep
///    their times, the end of the timeline stays, and no chapter moves.
/// 7. The marks of the earlier filters split as in step 9 of `FilterFn`. A
///    screen filter does not see them, and each mark keeps its time.
///
/// `FilterRegistry::run` has no header, so it has no size to give. It fails
/// when it meets a screen filter. `FilterRegistry::run_on` takes a size.
pub type ScreenFilterFn =
    dyn Fn(&[Event], ScreenView<'_>, &FilterOptions) -> Result<Screen, String> + Send + Sync;

/// A filter in one of its five forms.
#[derive(Clone)]
enum Registered {
    Screen(Arc<ScreenFilterFn>),
    Events(Arc<FilterFn>),
    InPlace(Arc<InPlaceFilterFn>),
    Span(Arc<SpanFilterFn>),
    Cut(Arc<CutFilterFn>),
}

/// The filters that a project can use, by kind.
#[derive(Clone, Default)]
pub struct FilterRegistry {
    filters: BTreeMap<FilterKind, Registered>,
}

impl fmt::Debug for FilterRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterRegistry")
            .field("kinds", &self.filters.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// The timeline between two filter steps: the events, the marks, the chapter
/// times, the end, the size of the screen, the time map from the timeline
/// before the first step, and the times where a redaction changed an event.
/// The size is `None` when the run has no header. The chapter times are in the
/// order of the chapters that the caller gave, not in time order. The times of
/// the redactions are in the order of the steps, on the timeline before the
/// first step. Thus no later step moves them.
struct Timeline {
    events: Vec<Event>,
    marks: Vec<Mark>,
    chapters: Vec<f64>,
    end: f64,
    size: Option<TerminalSize>,
    time_map: Arc<TimeMap>,
    redactions: Vec<f64>,
}

impl Timeline {
    /// The timeline before the first filter step.
    fn new(events: Vec<Event>, end: f64, chapters: Vec<f64>, size: Option<TerminalSize>) -> Self {
        Self {
            events,
            marks: Vec::new(),
            chapters,
            end,
            size,
            time_map: Arc::new(TimeMap::identity()),
            redactions: Vec::new(),
        }
    }

    /// The times of this timeline.
    fn stage(&self) -> Stage {
        Stage {
            time_map: Arc::clone(&self.time_map),
            end: self.end,
        }
    }
}

/// The clips of `project`, spliced into one stream of events.
///
/// # Errors
/// Returns `NleError::InvalidProject` when the project breaks a rule of
/// `EditProject::validate`, `NleError::RenderError` when the project has no
/// clip to render, and the errors of the splice.
fn spliced_clips(project: &EditProject) -> Result<Spliced<'_>, NleError> {
    project.validate()?;
    crate::splice::splice(project)?
        .ok_or_else(|| NleError::RenderError("the project has no clip to render".to_string()))
}

/// The largest time of `events`, or 0.0 when there is none.
fn last_time(events: &[Event]) -> f64 {
    events.iter().map(|event| event.time).fold(0.0, f64::max)
}

/// What a cut filter step did to its region: the kept events, the new length,
/// and the pairs of times that `move_chapter` maps a chapter between.
struct Cut {
    /// The kept events, with their new times relative to the region start.
    events: Vec<Event>,
    /// The new length of the region.
    length: f64,
    /// The old time of each kept event and of the first event of each removed
    /// run, in the order of the events.
    seen: Vec<f64>,
    /// The new time of each entry of `seen`. The first event of a removed run
    /// gets the new time of the next kept event, or the new length.
    answered: Vec<f64>,
}

/// Drop the events that `marks` marks, and take their time from the rest, by
/// step 4 of `CutFilterFn`. `length` is the length of the region. `marks` has
/// one entry for each event.
fn cut_events(events: Vec<Event>, marks: &[bool], length: f64) -> Cut {
    let mut kept = Vec::new();
    let mut seen = Vec::new();
    let mut answered = Vec::new();
    let mut cut = 0.0;
    let mut run_start: Option<f64> = None;
    for (event, gone) in events.into_iter().zip(marks.iter().copied()) {
        if gone {
            run_start.get_or_insert(event.time);
            continue;
        }
        if let Some(start) = run_start.take() {
            cut += (event.time - start).max(0.0);
            seen.push(start);
            answered.push((event.time - cut).max(0.0));
        }
        let time = (event.time - cut).max(0.0);
        seen.push(event.time);
        answered.push(time);
        kept.push(Event { time, ..event });
    }
    if let Some(start) = run_start {
        cut += (length - start).max(0.0);
    }
    let new_length = (length - cut).max(last_time(&kept)).max(0.0);
    if let Some(start) = run_start {
        seen.push(start);
        answered.push(new_length);
    }
    Cut {
        events: kept,
        length: new_length,
        seen,
        answered,
    }
}

/// The start and the end of a marker that has a `start` and a `duration`, as the
/// filters move them.
fn span_ends(start: Seconds, duration: Seconds) -> [f64; 2] {
    let start = start.get();
    [start, start + duration.get()]
}

/// The start and the duration, in the rendered recording, of a marker that has a
/// `start` and a `duration`. `moved` holds its moved start and its moved end, and
/// `end` is the final end of the timeline.
///
/// `None` drops the marker: its start is not finite or is not before `end`, or
/// it has no time left after its end is clamped to `end`. The duration is the
/// duration of the marker when neither time moved, compared bit for bit, so a
/// render with no filter gives back the source exactly. Otherwise it is the end
/// minus the start.
fn moved_span(start: Seconds, duration: Seconds, moved: [f64; 2], end: f64) -> Option<(f64, f64)> {
    let [moved_start, moved_end] = moved;
    if !moved_start.is_finite() || moved_start >= end {
        return None;
    }
    let stop = if moved_end.is_finite() {
        moved_end.min(end)
    } else {
        end
    };
    if stop <= moved_start {
        return None;
    }
    let unmoved =
        [moved_start, stop].map(f64::to_bits) == span_ends(start, duration).map(f64::to_bits);
    let length = if unmoved {
        duration.get()
    } else {
        stop - moved_start
    };
    Some((moved_start, length))
}

/// The annotations of a render. `notes` are the markers in the order of
/// `EditProject::annotations_in_order`, and `times` holds the moved start and
/// the moved end of each one, two numbers for each marker. `end` is the final
/// end of the timeline. `moved_span` gives the rules of the times. The result is
/// in the order of the start, and a tie keeps the order of `notes`.
fn moved_annotations(notes: &[&AnnotationMarker], times: &[f64], end: f64) -> Vec<Annotation> {
    let mut annotations: Vec<Annotation> = notes
        .iter()
        .zip(times.as_chunks::<2>().0)
        .filter_map(|(note, moved)| {
            let (start, duration) = moved_span(note.start, note.duration, *moved, end)?;
            Some(Annotation {
                start,
                duration,
                content: note.content.clone(),
            })
        })
        .collect();
    // A stable sort: two annotations at one start keep their order.
    annotations.sort_by(|a, b| a.start.total_cmp(&b.start));
    annotations
}

/// The zooms of a render, by the rules of `moved_annotations`. `markers` are in
/// the order of `EditProject::zooms_in_order`.
fn moved_zooms(markers: &[&ZoomMarker], times: &[f64], end: f64) -> Vec<Zoom> {
    let mut zooms: Vec<Zoom> = markers
        .iter()
        .zip(times.as_chunks::<2>().0)
        .filter_map(|(marker, moved)| {
            let (start, duration) = moved_span(marker.start, marker.duration, *moved, end)?;
            Some(Zoom {
                start,
                duration,
                content: marker.content.clone(),
            })
        })
        .collect();
    // A stable sort: two zooms at one start keep their order.
    zooms.sort_by(|a, b| a.start.total_cmp(&b.start));
    zooms
}

/// What one event step or cut step did to the times of its region, as
/// `move_chapter` needs it. A span step moves its chapters by its time map.
struct StepTimes {
    /// The start of the region.
    start: f64,
    /// The end of the region, or infinity for `FilterRegion::All`.
    region_end: f64,
    /// The times of the events that the filter saw, relative to `start`, in time
    /// order. For a cut filter, they are the pairs of `Cut`, and the last entry
    /// is the length of the region.
    seen: Vec<f64>,
    /// The times of the answer, relative to `start`, in ascending order. For a
    /// cut filter, they are the pairs of `Cut`, and the last entry is the
    /// answered length.
    answered: Vec<f64>,
    /// How far the events after the region move.
    shift: f64,
}

impl StepTimes {
    /// The knots of the rule of `move_chapter`, relative to `start`. When the
    /// step has one answered time for each seen time, each pair is a knot.
    /// Else the one knot is the last seen time and the last answered time, so
    /// the times up to it scale from the start of the region.
    fn knots(&self) -> Vec<Knot> {
        if self.seen.len() == self.answered.len() {
            return self
                .seen
                .iter()
                .zip(&self.answered)
                .map(|(&before, &after)| Knot::new(before, after))
                .collect();
        }
        let last = |list: &[f64]| list.last().copied().unwrap_or(0.0);
        vec![Knot::new(last(&self.seen), last(&self.answered))]
    }
}

/// Move the chapter time `time` through one event step or cut step. The result
/// is never below 0. A cut step moves the time of each mark inside its region
/// by this rule too.
///
/// A span step does not use this rule. It moves each chapter through the time
/// map of the step, by `TimeMap::project_to_rendered`, as step 8 of
/// `SpanFilterFn` says. Thus inside the region of a span step, the chapters,
/// the marks of the filter, and the time map of the render agree.
///
/// A time before the region start does not move. A time at or after the region
/// end moves by the shift, like the events after the region.
///
/// Inside the region, the answer matters. If the step has one answered time
/// for each seen time, the chapter keeps its place between the events around
/// it. It keeps its fraction of the gap between the event before and the event
/// after. Before the first event, it scales from the region start. After the
/// last event, it keeps its gap to that event. For a cut filter, the pairs are
/// the kept events, the first event of each removed run, and the end of the
/// region, thus a chapter moves earlier by the cuts before it, and a chapter
/// inside a cut moves to the place of the cut.
///
/// If the counts of seen and answered times differ, or the step has no seen
/// time, a chapter up to the last seen time moves in proportion to the last
/// answered time over the last seen time. A chapter after that moves by the
/// shift. An event filter that adds or removes events gets this rule. A cut
/// filter never gets it.
fn move_chapter(time: f64, step: &StepTimes) -> f64 {
    if time < step.start {
        return time.max(0.0);
    }
    if time >= step.region_end {
        return (time + step.shift).max(0.0);
    }
    let rel = time - step.start;
    let seen = &step.seen;
    let answered = &step.answered;
    let mapped = if seen.len() == answered.len() && !seen.is_empty() {
        let k = seen.partition_point(|x| *x < rel);
        let at = |list: &[f64], index: usize| list.get(index).copied().unwrap_or(0.0);
        if k >= seen.len() {
            let last = seen.len() - 1;
            at(answered, last) + (rel - at(seen, last))
        } else if k == 0 {
            let first = at(seen, 0);
            if first > 0.0 {
                at(answered, 0) * rel / first
            } else {
                at(answered, 0)
            }
        } else {
            let (i0, i1) = (at(seen, k - 1), at(seen, k));
            let (a0, a1) = (at(answered, k - 1), at(answered, k));
            a0 + (rel - i0) / (i1 - i0) * (a1 - a0)
        }
    } else {
        let seen_last = seen.last().copied().unwrap_or(0.0);
        let answered_last = answered.last().copied().unwrap_or(0.0);
        if rel <= seen_last {
            if seen_last > 0.0 {
                rel * answered_last / seen_last
            } else {
                0.0
            }
        } else {
            rel + step.shift
        }
    };
    (step.start + mapped).max(0.0)
}

impl FilterRegistry {
    /// Make a registry with no filter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `filter` under `kind`. A filter that is already under `kind`
    /// is replaced.
    pub fn register(
        &mut self,
        kind: FilterKind,
        filter: impl Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync + 'static,
    ) {
        self.filters
            .insert(kind, Registered::Events(Arc::new(filter)));
    }

    /// Register `filter` as an in-place filter under `kind`. A filter of any
    /// form that is already under `kind` is replaced.
    pub fn register_in_place(
        &mut self,
        kind: FilterKind,
        filter: impl Fn(&[Event], RegionView, &FilterOptions) -> Result<Vec<Event>, String>
            + Send
            + Sync
            + 'static,
    ) {
        self.filters
            .insert(kind, Registered::InPlace(Arc::new(filter)));
    }

    /// Register `filter` as a screen filter under `kind`. A filter of any form
    /// that is already under `kind` is replaced.
    pub fn register_screen(
        &mut self,
        kind: FilterKind,
        filter: impl Fn(&[Event], ScreenView<'_>, &FilterOptions) -> Result<Screen, String>
            + Send
            + Sync
            + 'static,
    ) {
        self.filters
            .insert(kind, Registered::Screen(Arc::new(filter)));
    }

    /// Register `filter` as a span filter under `kind`. A filter of any form
    /// that is already under `kind` is replaced.
    pub fn register_span(
        &mut self,
        kind: FilterKind,
        filter: impl Fn(Span, SpanContext<'_>, &FilterOptions) -> Result<Span, String>
            + Send
            + Sync
            + 'static,
    ) {
        self.filters
            .insert(kind, Registered::Span(Arc::new(filter)));
    }

    /// Register `filter` as a cut filter under `kind`. A filter of any form
    /// that is already under `kind` is replaced.
    pub fn register_cut(
        &mut self,
        kind: FilterKind,
        filter: impl Fn(&[Event], SpanContext<'_>, &FilterOptions) -> Result<Vec<bool>, String>
            + Send
            + Sync
            + 'static,
    ) {
        self.filters.insert(kind, Registered::Cut(Arc::new(filter)));
    }

    /// The kind of each filter, in the order of the kinds.
    pub fn kinds(&self) -> impl Iterator<Item = &FilterKind> {
        self.filters.keys()
    }

    /// Whether a filter is registered under `kind`.
    #[must_use]
    pub fn contains(&self, kind: &FilterKind) -> bool {
        self.filters.contains_key(kind)
    }

    /// The filter under `kind`, or a render error that names the kind.
    fn lookup(&self, kind: &FilterKind) -> Result<&Registered, NleError> {
        self.filters.get(kind).ok_or_else(|| {
            NleError::RenderError(format!(
                "no filter is registered for kind \"{}\"",
                kind.as_str()
            ))
        })
    }

    /// One filter step: the steps on `FilterFn`, on `InPlaceFilterFn`, on
    /// `SpanFilterFn`, on `CutFilterFn`, or on `ScreenFilterFn`. The chapter
    /// times of `timeline` each move through the step: by the map of the step
    /// for a span filter, and by `move_chapter` for an event filter and a cut
    /// filter. An in-place filter and a screen filter move none. The time map
    /// of `timeline` takes the map
    /// of the step after it: the knots of a span filter, the pairs of a cut,
    /// or the knots of the rule of `move_chapter` for an event filter. An
    /// in-place filter and a screen filter change no time. The events draw on
    /// a terminal of the size of `timeline`, and only a screen filter changes
    /// it. When that size is `None`, a span filter and a cut filter get the
    /// size of a VT100 and a screen filter fails. A redaction adds the time of
    /// each event that it changed to the redactions of `timeline`. `rewritten`
    /// holds the parts of the timeline that the screen filters of earlier steps
    /// rewrote. A screen filter adds its part, and a step that changes times
    /// moves each part to the new times of its own events, or over its whole
    /// answer when the step does not pair its answer with the events of its
    /// region.
    fn apply(
        &self,
        timeline: Timeline,
        applied: &AppliedFilter,
        rewritten: &mut RewrittenParts,
    ) -> Result<Timeline, NleError> {
        let filter = self.lookup(&applied.kind)?;
        let (start, region_end) = match &applied.region {
            FilterRegion::All => (0.0, f64::INFINITY),
            FilterRegion::Range { start, end } => (start.get(), end.get()),
        };
        let Timeline {
            events,
            marks,
            mut chapters,
            mut end,
            mut size,
            mut time_map,
            mut redactions,
        } = timeline;

        let mut before = Vec::new();
        let mut inside = Vec::new();
        // The time on the timeline of each event that goes into `inside`.
        let mut old_times = Vec::new();
        let mut after = Vec::new();
        for event in events {
            if event.time < start {
                before.push(event);
            } else if event.time < region_end {
                old_times.push(event.time);
                inside.push(Event {
                    time: event.time - start,
                    ..event
                });
            } else {
                after.push(event);
            }
        }
        let mut marks_before = Vec::new();
        let mut marks_inside = Vec::new();
        let mut marks_after = Vec::new();
        for mark in marks {
            if mark.time < start {
                marks_before.push(mark);
            } else if mark.time < region_end {
                marks_inside.push(mark);
            } else {
                marks_after.push(mark);
            }
        }

        // A span filter and a cut filter take `inside`, so the chapter step of
        // an event filter keeps its times first. A cut replaces them with its
        // pairs, and a span step moves its chapters by its map.
        let mut seen: Vec<f64> = inside.iter().map(|event| event.time).collect();
        let kind = applied.kind.as_str();
        // The error of the pipeline for a filter of any form that answers `Err`.
        let failed =
            |message: String| NleError::RenderError(format!("filter \"{kind}\" failed: {message}"));
        // The answered times of a cut filter. The cut gives them in pairs with
        // `seen`, thus the chapter step does not sort them.
        let mut known_answered: Option<Vec<f64>> = None;
        // The end of the region on the timeline, and the view of the region
        // that an in-place, a screen, a span, and a cut filter get.
        let top = region_end.min(end).max(start);
        let view = RegionView {
            length: top - start,
            open: after.is_empty() && region_end >= end,
        };
        let view_length = view.length;
        // A cut filter does not see the marks. The marks inside its region move
        // by the step of the chapters, after the match.
        let cut_form = matches!(filter, Registered::Cut(_));
        // The knots that a span filter answers, as a map relative to the
        // start of its region.
        let mut span_knots: Option<TimeMap> = None;
        // The answer, its marks on the timeline, the view of an in-place or a
        // screen filter, the latest time on the timeline that the answer can
        // get, how far the events after the region move, and, for a span or
        // cut filter, the length of the region and the answered length. Only a
        // span filter sees the marks, so only its marks go to the relative time
        // and back. A round trip can move a time by one step of an f64.
        let (answer, mut answer_marks, view, ceiling, shift, span_end) = match filter {
            Registered::Events(filter) => {
                let answer = filter(&inside, &applied.options).map_err(failed)?;
                let shift = last_time(&answer) - last_time(&inside);
                rewritten.move_through(&TimeStep {
                    start,
                    region_end,
                    shift,
                    old_times: &old_times,
                    old: &inside,
                    answer: &answer,
                    answered_end: start + last_time(&answer),
                });
                (answer, marks_inside, None, f64::INFINITY, shift, None)
            }
            Registered::InPlace(filter) => {
                let answer = filter(&inside, view, &applied.options).map_err(failed)?;
                // An in-place filter moves nothing, its marks included.
                (answer, marks_inside, Some(view), top, 0.0, None)
            }
            Registered::Screen(filter) => {
                let Some(current) = size else {
                    return Err(NleError::RenderError(format!(
                        "filter \"{kind}\" needs the size of the screen, and only FilterRegistry::render and FilterRegistry::run_on give it"
                    )));
                };
                let screen = ScreenView {
                    region: view,
                    size: current,
                    before: &before,
                    whole_timeline: applied.region == FilterRegion::All,
                };
                let answer = filter(&inside, screen, &applied.options).map_err(failed)?;
                let TerminalSize {
                    width: w,
                    height: h,
                } = answer.size;
                if w == 0 || h == 0 {
                    return Err(NleError::RenderError(format!(
                        "filter \"{kind}\" answered the size {w}x{h}, which has no cells"
                    )));
                }
                if answer.size != current && applied.region != FilterRegion::All {
                    return Err(NleError::RenderError(format!(
                        "filter \"{kind}\" answered the size {w}x{h} on a range, and only a filter on the region All can change the size of the screen ({}x{})",
                        current.width, current.height
                    )));
                }
                if answer.events != inside {
                    rewritten.add(start, top);
                }
                size = Some(answer.size);
                // A screen filter moves nothing, its marks included.
                (answer.events, marks_inside, Some(view), top, 0.0, None)
            }
            Registered::Span(filter) => {
                let length = view.length;
                let screen_rewritten = rewritten.overlaps(start, region_end);
                let redacts = applied.kind.as_str() == redaction::KIND;
                // The filter takes the events of the region. A part that
                // overlaps the region pairs them with the answer, and so do the
                // times of a redaction, so they are kept only for these two.
                let old = if screen_rewritten || redacts {
                    inside.clone()
                } else {
                    Vec::new()
                };
                let span = Span {
                    knots: Vec::new(),
                    events: inside,
                    length,
                    marks: marks_inside
                        .into_iter()
                        .map(|mark| Mark {
                            time: mark.time - start,
                            ..mark
                        })
                        .collect(),
                };
                let context = SpanContext {
                    before: &before,
                    after: &after,
                    size: size.unwrap_or(TerminalSize::VT100),
                    screen_rewritten,
                };
                let answer = filter(span, context, &applied.options).map_err(failed)?;
                if redacts {
                    redactions.extend(
                        redaction::changed_times(&old_times, &old, &answer.events)
                            .map(|time| time_map.rendered_to_project(time)),
                    );
                }
                let largest = last_time(&answer.events);
                if !(answer.length.is_finite() && answer.length >= 0.0 && answer.length >= largest)
                {
                    return Err(NleError::RenderError(format!(
                        "filter \"{kind}\" answered the length {} s, which is not finite, is below zero, or is below its last time {largest} s",
                        answer.length
                    )));
                }
                for mark in &answer.marks {
                    if !(mark.time.is_finite() && mark.time >= 0.0 && mark.time <= answer.length) {
                        return Err(NleError::RenderError(format!(
                            "filter \"{kind}\" answered the mark time {} s, which is not finite, is below zero, or is after its length {} s",
                            mark.time,
                            answer.length
                        )));
                    }
                }
                span_knots = Some(TimeMap::from_knots(answer.knots).map_err(|message| {
                    NleError::RenderError(format!(
                        "filter \"{kind}\" answered knots that make no time map: {message}"
                    ))
                })?);
                let shift = answer.length - length;
                rewritten.move_through(&TimeStep {
                    start,
                    region_end,
                    shift,
                    old_times: &old_times,
                    old: &old,
                    answer: &answer.events,
                    answered_end: start + answer.length,
                });
                let marks = answer
                    .marks
                    .into_iter()
                    .map(|mark| Mark {
                        time: mark.time + start,
                        ..mark
                    })
                    .collect();
                let span_end = Some((length, answer.length));
                (answer.events, marks, None, f64::INFINITY, shift, span_end)
            }
            Registered::Cut(filter) => {
                let length = view.length;
                let screen_rewritten = rewritten.overlaps(start, region_end);
                let context = SpanContext {
                    before: &before,
                    after: &after,
                    size: size.unwrap_or(TerminalSize::VT100),
                    screen_rewritten,
                };
                let removed = filter(&inside, context, &applied.options).map_err(failed)?;
                if removed.len() != inside.len() {
                    return Err(NleError::RenderError(format!(
                        "filter \"{kind}\" answered {} marks for the {} events of its region",
                        removed.len(),
                        inside.len()
                    )));
                }
                // The cut takes the events of the region. A part that
                // overlaps the region pairs them with the kept events, so they
                // are kept only for such a part.
                let old = if screen_rewritten {
                    inside.clone()
                } else {
                    Vec::new()
                };
                let cut = cut_events(inside, &removed, length);
                let shift = cut.length - length;
                rewritten.move_through(&TimeStep {
                    start,
                    region_end,
                    shift,
                    old_times: &old_times,
                    old: &old,
                    answer: &cut.events,
                    answered_end: start + cut.length,
                });
                seen = cut.seen;
                known_answered = Some(cut.answered);
                (
                    cut.events,
                    marks_inside,
                    None,
                    f64::INFINITY,
                    shift,
                    Some((length, cut.length)),
                )
            }
        };
        for event in &answer {
            let time = event.time + start;
            if !(time.is_finite() && time >= 0.0) {
                return Err(NleError::RenderError(format!(
                    "filter \"{kind}\" answered the time {time} s, which is not finite or is below zero"
                )));
            }
        }
        if let Some(view) = view {
            let inside_region = 0.0..=view.length;
            if let Some(outside) = answer
                .iter()
                .find(|event| !inside_region.contains(&event.time))
            {
                return Err(NleError::RenderError(format!(
                    "filter \"{kind}\" answered the time {} s, which is outside its region from {start} s to {} s",
                    outside.time + start,
                    ceiling
                )));
            }
        }

        // An in-place filter and a screen filter move nothing, thus they move
        // no chapter.
        if view.is_none() {
            // A span step and a cut step know their answered length. An event
            // step moves the end of its region by the shift.
            let answered_length = span_end.map_or(view_length + shift, |(_, answered)| answered);
            let step_map = if let Some(knots) = &span_knots {
                // A span step moves each chapter through the map of its knots,
                // by step 8 of `SpanFilterFn`.
                let step_map = TimeMap::of_step(start, view_length, answered_length, knots.knots());
                for chapter in &mut chapters {
                    *chapter = step_map.project_to_rendered(*chapter).max(0.0);
                }
                step_map
            } else {
                let mut answered = known_answered.unwrap_or_else(|| {
                    let mut times: Vec<f64> = answer.iter().map(|event| event.time).collect();
                    times.sort_by(f64::total_cmp);
                    times
                });
                // The end of a cut region is one more pair of times. No seen
                // time is after the length, and no answered time is after the
                // answered length, so both lists stay in order.
                if let Some((length, answered_length)) = span_end {
                    seen.push(length);
                    answered.push(answered_length);
                }
                let step = StepTimes {
                    start,
                    region_end,
                    seen,
                    answered,
                    shift,
                };
                for chapter in &mut chapters {
                    *chapter = move_chapter(*chapter, &step);
                }
                if cut_form {
                    for mark in &mut answer_marks {
                        mark.time = move_chapter(mark.time, &step);
                    }
                }
                TimeMap::of_step(start, view_length, answered_length, &step.knots())
            };
            // A step map with no knot changes no time, so the stages before and
            // after the filter share one map.
            if !step_map.knots().is_empty() {
                time_map = Arc::new(time_map.then(&step_map));
            }
        }

        let mut result = before;
        // The length plus the start can round up by one step, so a time is
        // held at the ceiling.
        result.extend(answer.into_iter().map(|event| Event {
            time: (event.time + start).min(ceiling),
            ..event
        }));
        result.extend(after.into_iter().map(|event| Event {
            time: event.time + shift,
            ..event
        }));
        // A stable sort: events at one time keep the order that they had.
        result.sort_by(|a, b| a.time.total_cmp(&b.time));

        if end >= start {
            end += shift;
        }
        end = end.max(last_time(&result)).max(0.0);

        let mut marks = marks_before;
        marks.extend(answer_marks);
        marks.extend(marks_after.into_iter().map(|mark| Mark {
            time: mark.time + shift,
            ..mark
        }));
        for mark in &mut marks {
            mark.time = mark.time.min(end);
        }
        marks.sort_by(|a, b| a.time.total_cmp(&b.time));

        Ok(Timeline {
            events: result,
            marks,
            chapters,
            end,
            size,
            time_map,
            redactions,
        })
    }

    /// Run `filters` in order over `events`, by the steps of their form. The
    /// end of the timeline starts at the time of the last event.
    ///
    /// The events have no recording, so a span filter and a cut filter get the
    /// size of a VT100 (`TerminalSize::VT100`), and a screen filter fails.
    /// `render` gives the size of the recording, and `FilterRegistry::run_on`
    /// takes a size.
    ///
    /// # Errors
    /// Returns `NleError::RenderError` when a filter kind is not registered,
    /// when a filter of any form answers an error, when a filter answers a
    /// time that is not finite or is below zero on the timeline, when an
    /// in-place filter answers a time after its region, when a span filter
    /// answers a bad length or knots that make no time map, when a cut filter
    /// marks a count of events that is not the count of its region, when a
    /// filter of the screen form is in `filters` (this method has no header,
    /// so it has no size to give), or when an event time or the end of the
    /// timeline that the filters give is not finite.
    pub fn run(
        &self,
        events: Vec<Event>,
        filters: &[AppliedFilter],
    ) -> Result<Vec<Event>, NleError> {
        let end = last_time(&events);
        self.run_with_end(events, filters, end, Vec::new(), None)
            .map(|(timeline, _)| timeline.events)
    }

    /// Run `filters` in order over `events`, as `FilterRegistry::run` does,
    /// on a terminal of `size`. A span filter, a cut filter, and the first
    /// screen filter get that size, and a later filter gets the size that a
    /// screen filter before it gave.
    ///
    /// # Errors
    /// Returns `NleError::RenderError` when a filter kind is not registered,
    /// when a filter of any form answers an error, when a filter answers a
    /// time that is not finite or is below zero on the timeline, when an
    /// in-place filter or a screen filter answers a time outside its region,
    /// when a span filter answers a bad length or knots that make no time map,
    /// when a cut filter marks a count of events that is not the count of its
    /// region, when a screen filter answers a bad size, or when an event time
    /// or the end of the timeline that the filters give is not finite.
    pub fn run_on(
        &self,
        events: Vec<Event>,
        filters: &[AppliedFilter],
        size: TerminalSize,
    ) -> Result<Vec<Event>, NleError> {
        let end = last_time(&events);
        self.run_with_end(events, filters, end, Vec::new(), Some(size))
            .map(|(timeline, _)| timeline.events)
    }

    /// Run `filters` in order on a terminal of `size`, and follow the marks,
    /// the chapter times, the end of the timeline, which starts at `end` with
    /// no mark, and the size, which only a screen filter changes. When `size`
    /// is `None`, a span filter and a cut filter get the size of a VT100 and a
    /// screen filter fails. The chapter times in `chapters` move through the
    /// filters, in the order that the caller gave them. A chapter time can
    /// become infinite, and the caller drops it with the chapters after the
    /// end. Returns the timeline after the last filter, with the final size, and
    /// the stages, as `Rendered::stages` gives them.
    ///
    /// # Errors
    /// Returns `NleError::RenderError` when a filter of any form fails, when a
    /// span filter answers a bad length, bad knots, or a bad mark, when a cut
    /// filter answers another count of marks than of events, or when an event
    /// time, a mark time, or the final end is not finite.
    fn run_with_end(
        &self,
        events: Vec<Event>,
        filters: &[AppliedFilter],
        end: f64,
        chapters: Vec<f64>,
        size: Option<TerminalSize>,
    ) -> Result<(Timeline, Vec<Stage>), NleError> {
        let mut timeline = Timeline::new(events, end, chapters, size);
        let mut rewritten = RewrittenParts::default();
        let mut stages = vec![timeline.stage()];
        for applied in filters {
            timeline = self.apply(timeline, applied, &mut rewritten)?;
            stages.push(timeline.stage());
        }
        // A shift or the arithmetic of a clip can still overflow to infinity.
        let times = timeline.events.iter().map(|event| event.time);
        for time in times.chain(timeline.marks.iter().map(|mark| mark.time)) {
            if !time.is_finite() {
                return Err(NleError::RenderError(format!(
                    "the render gives the time {time} s, which is not finite"
                )));
            }
        }
        if !timeline.end.is_finite() {
            return Err(NleError::RenderError(format!(
                "the render gives the end {} s, which is not finite",
                timeline.end
            )));
        }
        Ok((timeline, stages))
    }

    /// Run the filters of `project` one time, in their order, and let `fit`
    /// change each one before it runs. `fit` gets the index of the filter, the
    /// filter, and the stage that the filter gets (see `Rendered::stages`).
    /// The filter that `fit` answers runs in place of the filter. Thus a later
    /// stage holds the effect of each answer. The answer of this function is
    /// the filters that `fit` answered. The chapters, the annotations, and the
    /// zooms of the project have no effect.
    ///
    /// # Errors
    /// Returns `NleError::InvalidProject` when the project breaks a rule of
    /// `EditProject::validate`, `NleError::RenderError` for a project with no
    /// clip, and the errors of `FilterRegistry::run_on` for the answered
    /// filters.
    pub(crate) fn fit_filters(
        &self,
        project: &EditProject,
        mut fit: impl FnMut(usize, &AppliedFilter, &Stage) -> AppliedFilter,
    ) -> Result<Vec<AppliedFilter>, NleError> {
        let spliced = spliced_clips(project)?;
        let mut timeline =
            Timeline::new(spliced.events, spliced.end, Vec::new(), Some(spliced.size));
        let mut rewritten = RewrittenParts::default();
        let mut fitted = Vec::with_capacity(project.filters.len());
        for (index, applied) in project.filters.iter().enumerate() {
            let answer = fit(index, applied, &timeline.stage());
            timeline = self.apply(timeline, &answer, &mut rewritten)?;
            fitted.push(answer);
        }
        Ok(fitted)
    }

    /// Flatten `project` into one recording.
    ///
    /// The rules:
    /// 0. A project that breaks a rule of `EditProject::validate` is refused.
    /// 1. A project with no clip fails with `NleError::RenderError`.
    /// 2. The events are the clips spliced by the rules of the private
    ///    `splice` module. First, the pieces of a cut that stay together join
    ///    into one clip: they are on one track, they have one source, each
    ///    piece comes after the piece before it in time and in the source, and
    ///    each piece after the first has a hard cut as its transition. Thus a
    ///    cut changes no part of the render. The rest of this rule applies to
    ///    the clips after the join. The clips play in the order of their start
    ///    (a tie keeps track order, then clip order). The start of a clip with
    ///    a length cuts each clip that still plays at that time, and each clip
    ///    that plays after the first starts with a hard cut that clears the
    ///    screen. A clip whose in point is above 0 starts with the whole
    ///    screen of its source at the in point. A clip with a fade as its
    ///    transition starts after a fade of the last seconds of the clip
    ///    before it, which goes to black or to the background of a theme.
    /// 3. The filters of the project run on them by the steps of their form,
    ///    with the end of the timeline starting at the end of the splice: the
    ///    latest end of the part of a clip that plays. With no overlap, it is
    ///    `EditProject::duration`. The size of the screen starts at the padded
    ///    size: the largest width and the largest height of the clips that
    ///    play, or the size of the header clip when no clip plays. A span
    ///    filter and a cut filter get the size at their step, which a screen
    ///    filter before them can change.
    /// 4. `width` and `height` are the size of the screen after the filters,
    ///    which is the padded size when no screen filter changes it. The rest
    ///    of the header (`version`, `timestamp`, `command`, `title`, `env`) is
    ///    the header of the source of the first clip that plays, or of the
    ///    first clip in the play order when no clip plays.
    /// 5. `duration` is the end of the timeline after the filters.
    /// 6. Each event time and the duration must be finite. Else the render
    ///    fails with `NleError::RenderError`.
    /// 7. The chapters are the chapters of the project, moved through the
    ///    filters. A chapter after the duration is dropped. A chapter time that
    ///    overflows to infinity is after the duration too. The others are in
    ///    time order, and two at one time keep the order of
    ///    `EditProject::chapters_in_order`.
    /// 8. The annotations are the annotations of the project. The start and
    ///    the end of each one move through the filters as a chapter time
    ///    does. An annotation whose start is not finite or is not before the
    ///    duration is dropped. The end is clamped to the duration, and an
    ///    annotation with no time left after that is dropped, for example one
    ///    that a cut removed. The duration is the duration of the marker when
    ///    the start and the end did not move, else the end minus the start.
    ///    The others are in the order of their start, and two at one start
    ///    keep the order of `EditProject::annotations_in_order`.
    /// 9. The zooms are the zooms of the project. Their times obey the rules of
    ///    the annotations, with the order of `EditProject::zooms_in_order` for
    ///    two at one start. The level, the region, and the transition duration
    ///    do not change. Thus a region names cells of the rendered recording.
    /// 10. `render_with_marks` also gives the time map: from a time of the
    ///     project timeline to the time of the recording, and back. Each
    ///     filter step that changes time adds its part, in the order of the
    ///     filters, and an in-place filter and a screen filter add nothing.
    ///     `Rendered::stages` gives the same map, and the end of the timeline, for
    ///     the timeline that each filter gets.
    ///
    /// A project from `EditProject::from_recording` with no filter renders a
    /// recording equal to its source, when the chapters, the annotations, and the
    /// zooms of the source are in time order, no chapter is after its duration, and
    /// each annotation and each zoom starts before it and ends at or before it.
    ///
    /// # Errors
    /// Returns `NleError::InvalidProject` when the project breaks a rule of
    /// `EditProject::validate`, `NleError::RenderError` for an empty project,
    /// and the errors of `FilterRegistry::run_on`.
    pub fn render(&self, project: &EditProject) -> Result<Recording, NleError> {
        self.render_with_marks(project)
            .map(|rendered| rendered.recording)
    }

    /// Flatten `project` into one recording, by the rules of `render`, and
    /// give the marks of its filters and the time map too.
    ///
    /// # Errors
    /// Returns the errors of `render`.
    pub fn render_with_marks(&self, project: &EditProject) -> Result<Rendered, NleError> {
        let spliced = spliced_clips(project)?;
        let header = &spliced.header.source;
        let markers = project.chapters_in_order();
        let mut chapter_times: Vec<f64> = markers.iter().map(|marker| marker.time.get()).collect();
        let notes = project.annotations_in_order();
        let zoom_markers = project.zooms_in_order();
        // Each annotation adds its start and its end, after the chapter times.
        // Then each zoom adds its start and its end.
        let chapter_count = chapter_times.len();
        chapter_times.extend(
            notes
                .iter()
                .flat_map(|note| span_ends(note.start, note.duration)),
        );
        let note_time_count = chapter_times.len() - chapter_count;
        chapter_times.extend(
            zoom_markers
                .iter()
                .flat_map(|zoom| span_ends(zoom.start, zoom.duration)),
        );
        let (timeline, stages) = self.run_with_end(
            spliced.events,
            &project.filters,
            spliced.end,
            chapter_times,
            Some(spliced.size),
        )?;
        let size = timeline.size.unwrap_or(spliced.size);
        let end = timeline.end;
        let (chapter_times, span_times) = timeline.chapters.split_at(chapter_count);
        let (note_times, zoom_times) = span_times.split_at(note_time_count);
        let mut chapters: Vec<Chapter> = markers
            .iter()
            .zip(chapter_times)
            .filter(|(_, time)| **time <= end)
            .map(|(marker, time)| Chapter {
                time: *time,
                label: marker.label.clone(),
            })
            .collect();
        // A stable sort: two chapters at one time keep their order.
        chapters.sort_by(|a, b| a.time.total_cmp(&b.time));
        let annotations = moved_annotations(&notes, note_times, end);
        let zooms = moved_zooms(&zoom_markers, zoom_times, end);
        let mut redactions = timeline.redactions;
        redactions.sort_by(f64::total_cmp);

        Ok(Rendered {
            recording: Recording {
                version: header.version,
                width: size.width,
                height: size.height,
                timestamp: header.timestamp,
                duration: end,
                command: header.command.clone(),
                title: header.title.clone(),
                env: header.env.clone(),
                events: timeline.events,
                chapters,
                annotations,
                zooms,
            },
            marks: timeline.marks,
            time_map: TimeMap::clone(&timeline.time_map),
            stages,
            redactions,
        })
    }
}

#[cfg(test)]
mod tests;
