//! Tests for the filter pipeline and the render.

use super::*;
use crate::types::{
    Clip, ClipId, EventType, FilterRegion, Seconds, TimelineTrack, TrackId, Transition,
};

fn ev(time: f64) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: format!("e{time}"),
    }
}

fn events(times: &[f64]) -> Vec<Event> {
    times.iter().copied().map(ev).collect()
}

fn times(events: &[Event]) -> Vec<f64> {
    events.iter().map(|e| e.time).collect()
}

fn kind(name: &str) -> FilterKind {
    FilterKind::new(name)
}

fn applied(name: &str, region: FilterRegion) -> AppliedFilter {
    AppliedFilter {
        kind: kind(name),
        region,
        options: FilterOptions::new(),
    }
}

fn all(name: &str) -> AppliedFilter {
    applied(name, FilterRegion::All)
}

fn range(name: &str, start: f64, end: f64) -> AppliedFilter {
    applied(
        name,
        FilterRegion::Range {
            start: Seconds::new(start).unwrap(),
            end: Seconds::new(end).unwrap(),
        },
    )
}

/// Moves each event to `map(time)`.
fn mapper(
    map: fn(f64) -> f64,
) -> impl Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync {
    move |events, _| {
        Ok(events
            .iter()
            .map(|e| Event {
                time: map(e.time),
                ..e.clone()
            })
            .collect())
    }
}

fn double() -> impl Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync {
    mapper(|t| t * 2.0)
}

fn add_one() -> impl Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync {
    mapper(|t| t + 1.0)
}

// Tests of the registry.

#[test]
fn contains_is_false_before_and_true_after_register() {
    let mut registry = FilterRegistry::new();
    assert!(!registry.contains(&kind("double")));

    registry.register(kind("double"), double());

    assert!(registry.contains(&kind("double")));
    assert!(!registry.contains(&kind("other")));
}

#[test]
fn a_second_register_under_one_kind_replaces_the_first() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("f"), double());
    registry.register(kind("f"), add_one());

    let out = registry.run(events(&[1.0, 2.0]), &[all("f")]).unwrap();

    assert_eq!(times(&out), vec![2.0, 3.0]);
}

#[test]
fn run_with_an_unregistered_kind_fails_and_names_the_kind() {
    let registry = FilterRegistry::new();

    let result = registry.run(events(&[1.0]), &[all("wobble")]);

    match result {
        Err(NleError::RenderError(message)) => assert!(message.contains("wobble"), "{message}"),
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

// Tests of the region All.

#[test]
fn one_filter_on_all_changes_every_event() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("double"), double());

    let out = registry
        .run(events(&[0.5, 1.0, 2.0]), &[all("double")])
        .unwrap();

    assert_eq!(times(&out), vec![1.0, 2.0, 4.0]);
}

#[test]
fn two_filters_chain_in_order() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("double"), double());
    registry.register(kind("add"), add_one());

    let add_then_double = registry
        .run(events(&[1.0, 2.0]), &[all("add"), all("double")])
        .unwrap();
    let double_then_add = registry
        .run(events(&[1.0, 2.0]), &[all("double"), all("add")])
        .unwrap();

    assert_eq!(times(&add_then_double), vec![4.0, 6.0]);
    assert_eq!(times(&double_then_add), vec![3.0, 5.0]);
}

// Tests of a range.

use std::sync::{Arc as TestArc, Mutex};

/// Registers `double` and a spy that records the events it gets and then
/// answers with `answer(events)`.
fn spy_registry(
    answer: fn(&[Event]) -> Vec<Event>,
) -> (FilterRegistry, TestArc<Mutex<Vec<Vec<Event>>>>) {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register(kind("spy"), move |events, _| {
        captured.lock().unwrap().push(events.to_vec());
        Ok(answer(events))
    });
    (registry, seen)
}

#[test]
fn a_range_filter_sees_the_events_inside_relative_to_the_region_start() {
    let (registry, seen) = spy_registry(|events| {
        events
            .iter()
            .map(|e| Event {
                time: e.time * 2.0,
                ..e.clone()
            })
            .collect()
    });
    let input = events(&[0.5, 1.0, 1.5, 2.5, 3.5]);

    let out = registry
        .run(input.clone(), &[range("spy", 1.0, 2.0)])
        .unwrap();

    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(times(&calls[0]), vec![0.0, 0.5]);
    assert_eq!(times(&out), vec![0.5, 1.0, 2.0, 3.0, 4.0]);
    // The data and the type pass through.
    assert_eq!(out[0], input[0]);
    assert_eq!(out[1].data, input[1].data);
    assert_eq!(out[1].event_type, input[1].event_type);
    assert_eq!(out[4].data, input[4].data);
}

#[test]
fn a_filter_that_returns_nothing_moves_the_later_events_left() {
    let (registry, _seen) = spy_registry(|_| Vec::new());

    let out = registry
        .run(
            events(&[0.5, 1.0, 1.5, 2.5, 3.5]),
            &[range("spy", 1.0, 2.0)],
        )
        .unwrap();

    assert_eq!(times(&out), vec![0.5, 2.0, 3.0]);
}

#[test]
fn an_empty_region_still_calls_the_filter_with_an_empty_slice() {
    let (registry, seen) = spy_registry(|events| events.to_vec());

    let out = registry
        .run(events(&[0.5, 3.5]), &[range("spy", 1.0, 2.0)])
        .unwrap();

    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].is_empty());
    assert_eq!(times(&out), vec![0.5, 3.5]);
}

#[test]
fn an_event_at_the_end_of_a_range_is_after_the_range_and_moves_by_the_shift() {
    let (registry, seen) = spy_registry(|events| {
        events
            .iter()
            .map(|e| Event {
                time: e.time * 2.0,
                ..e.clone()
            })
            .collect()
    });

    let out = registry
        .run(
            events(&[0.5, 1.0, 1.5, 2.0, 3.0]),
            &[range("spy", 1.0, 2.0)],
        )
        .unwrap();

    // The filter sees 1.0 and 1.5, and not the event at the end 2.0.
    let calls = seen.lock().unwrap();
    assert_eq!(times(&calls[0]), vec![0.0, 0.5]);
    // The shift is 1.0 - 0.5, so 2.0 and 3.0 both move to 2.5 and 3.5.
    assert_eq!(times(&out), vec![0.5, 1.0, 2.0, 2.5, 3.5]);
}

// Tests of the checks on the answer of a filter.

fn registry_answering(time: f64) -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    registry.register(kind("bad"), move |events, _| {
        Ok(events.iter().map(|e| Event { time, ..e.clone() }).collect())
    });
    registry
}

fn assert_render_error_names(result: Result<Vec<Event>, NleError>, name: &str) {
    match result {
        Err(NleError::RenderError(message)) => assert!(message.contains(name), "{message}"),
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn a_filter_that_answers_nan_or_infinity_fails_and_names_the_kind() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let registry = registry_answering(bad);

        let result = registry.run(events(&[1.0, 2.0]), &[all("bad")]);

        assert_render_error_names(result, "bad");
    }
}

#[test]
fn a_filter_that_answers_a_time_below_zero_on_the_timeline_fails() {
    let registry = registry_answering(-0.5);
    assert_render_error_names(registry.run(events(&[1.0]), &[all("bad")]), "bad");

    // Relative -1.5 on a range that starts at 1.0 is -0.5 on the timeline.
    let registry = registry_answering(-1.5);
    assert_render_error_names(
        registry.run(events(&[1.0]), &[range("bad", 1.0, 2.0)]),
        "bad",
    );
}

/// A registry with an event filter that answers an error.
fn grumpy_event_registry() -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    registry.register(kind("grumpy"), |_, _| Err("bad options".to_string()));
    registry
}

#[test]
fn an_event_filter_that_fails_fails_the_run_with_its_kind_and_message() {
    let result = grumpy_event_registry().run(events(&[1.0]), &[all("grumpy")]);

    assert_render_error_names(result, "filter \"grumpy\" failed: bad options");
}

#[test]
fn an_event_filter_that_fails_fails_the_render_with_its_kind_and_message() {
    let result = grumpy_event_registry().render(&one_clip_project(vec![all("grumpy")]));

    assert_error_has(result, &["filter \"grumpy\" failed: bad options"]);
}

#[test]
fn two_shifts_that_add_up_to_infinity_fail_the_run() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("far"), |_, _| Ok(vec![ev(f64::MAX)]));

    // The first filter moves 1.0 to about f64::MAX. The second sees nothing
    // in its range, answers f64::MAX again, and its shift moves the later
    // events to infinity.
    let result = registry.run(
        events(&[0.0, 1.0]),
        &[range("far", 0.0, 0.5), range("far", 0.0, 0.5)],
    );

    assert!(
        matches!(result, Err(NleError::RenderError(_))),
        "{result:?}"
    );
}

#[test]
fn an_event_time_that_is_not_finite_fails_the_run_when_the_end_is_finite() {
    // The end starts at the largest time, and `f64::max` skips NaN and is
    // never -inf here. So the end stays 0.5, and only the check of each event
    // time can refuse the run.
    for bad in [f64::NAN, f64::NEG_INFINITY] {
        let result = FilterRegistry::new().run(events(&[0.5, bad]), &[]);

        assert!(
            matches!(result, Err(NleError::RenderError(_))),
            "{bad}: {result:?}"
        );
    }
}

#[test]
fn a_relative_time_below_zero_is_fine_when_the_timeline_time_is_not() {
    // Relative -0.5 on a range that starts at 1.0 is 0.5 on the timeline.
    let registry = registry_answering(-0.5);

    let out = registry
        .run(events(&[1.0]), &[range("bad", 1.0, 2.0)])
        .unwrap();

    assert_eq!(times(&out), vec![0.5]);
}

// Tests of the order of the result.

fn data_event(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    }
}

#[test]
fn a_filter_that_answers_out_of_order_gives_a_result_in_time_order() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("reverse"), |events, _| {
        Ok(events.iter().rev().cloned().collect())
    });

    let out = registry
        .run(events(&[0.5, 1.0, 1.5, 2.0]), &[all("reverse")])
        .unwrap();

    assert_eq!(times(&out), vec![0.5, 1.0, 1.5, 2.0]);
}

#[test]
fn events_at_one_time_keep_the_order_the_filter_gave() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("tie"), |_, _| {
        Ok(vec![
            data_event(2.0, "late"),
            data_event(1.0, "first"),
            data_event(1.0, "second"),
            data_event(1.0, "third"),
        ])
    });

    let out = registry.run(events(&[0.0]), &[all("tie")]).unwrap();

    let data: Vec<&str> = out.iter().map(|e| e.data.as_str()).collect();
    assert_eq!(data, vec!["first", "second", "third", "late"]);
}

// Tests of the render of one clip.

use std::collections::BTreeMap;

fn source(title: &str, event_times: &[f64], duration: f64) -> Recording {
    let mut env = BTreeMap::new();
    env.insert("SHELL".to_string(), format!("/bin/{title}"));
    Recording {
        version: 2,
        width: 100,
        height: 30,
        timestamp: 1_700_000_000.0,
        duration,
        command: format!("run-{title}"),
        title: title.to_string(),
        env,
        events: event_times.iter().copied().map(ev).collect(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    }
}

#[test]
fn render_of_an_empty_project_fails() {
    let registry = FilterRegistry::new();

    let result = registry.render(&EditProject::default());

    assert!(
        matches!(result, Err(NleError::RenderError(_))),
        "{result:?}"
    );
}

#[test]
fn render_of_a_whole_recording_with_no_filter_equals_its_source() {
    let mut recording = source("whole", &[0.0, 0.5, 1.25, 3.0], 3.0);
    recording.events[1] = data_event(0.5, "日本語🎉");
    let project = EditProject::from_recording(Arc::new(recording.clone())).unwrap();

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered, recording);
}

#[test]
fn render_of_a_whole_recording_with_chapters_and_no_filter_equals_its_source() {
    let mut recording = source("chaptered", &[0.0, 1.0, 2.0], 3.0);
    recording.chapters = vec![
        Chapter {
            time: 0.5,
            label: "日本語テスト".to_string(),
        },
        Chapter {
            time: 2.0,
            label: "café 🎉".to_string(),
        },
    ];
    let project = EditProject::from_recording(Arc::new(recording.clone())).unwrap();

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered, recording);
}

// Tests of the render of two clips on two tracks.

fn clip_of(id: u64, source: Recording, offset: f64) -> Clip {
    let duration = source.duration;
    Clip {
        id: ClipId(id),
        source: Arc::new(source),
        in_point: Seconds::ZERO,
        out_point: Seconds::new(duration).unwrap(),
        timeline_offset: Seconds::new(offset).unwrap(),
        transition: Transition::Cut,
    }
}

fn track_of(id: u64, clip: u64) -> TimelineTrack {
    TimelineTrack {
        id: TrackId(id),
        clips: vec![ClipId(clip)],
    }
}

/// Clip 1 is on track 1 and starts at 2.0. Clip 2 is on track 2 and starts at
/// 0.0, so it starts first, although it is second in `clips`.
fn two_clip_project() -> EditProject {
    let mut late = source("late", &[], 1.0);
    late.events = vec![data_event(0.0, "late0"), data_event(1.0, "late1")];
    let mut early = source("early", &[], 2.0);
    early.events = vec![
        data_event(0.0, "early0"),
        data_event(1.0, "early1"),
        data_event(2.0, "early2"),
    ];
    EditProject {
        clips: vec![clip_of(1, late, 2.0), clip_of(2, early, 0.0)],
        timeline: vec![track_of(1, 1), track_of(2, 2)],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

/// The output event of a hard cut into a clip of the full size: leave the
/// alternate screen, reset origin mode, select the ASCII character set, show
/// the cursor, give the cursor its default shape, blink, and color, reset the
/// attributes, reset the scroll region, clear the screen, and move the cursor
/// home.
const CUT: &str = "\x1b[?1049l\x1b[?6l\x1b(B\x1b)B\x0f\x1b[?25h\x1b[0 q\x1b[?12l\x1b]112\x1b\\\
    \x1b[0m\x1b[r\x1b[2J\x1b[H";

#[test]
fn render_merges_two_clips_in_time_order_and_cuts_after_the_last_event_of_the_first() {
    let rendered = FilterRegistry::new().render(&two_clip_project()).unwrap();

    let got: Vec<(f64, &str)> = rendered
        .events
        .iter()
        .map(|e| (e.time, e.data.as_str()))
        .collect();
    // The last event of "early" is at its end, which is the start of "late".
    // It plays before the cut, so the cut clears it.
    assert_eq!(
        got,
        vec![
            (0.0, "early0"),
            (1.0, "early1"),
            (2.0, "early2"),
            (2.0, CUT),
            (2.0, "late0"),
            (3.0, "late1"),
        ]
    );
}

/// The events of `rendered` as their times and their texts.
fn timed_data(rendered: &Recording) -> Vec<(f64, &str)> {
    rendered
        .events
        .iter()
        .map(|e| (e.time, e.data.as_str()))
        .collect()
}

/// A recording named `title` with one output event for each of `times`. The
/// text of each event is the title and the index of the event.
fn texts(title: &str, times: &[f64], duration: f64) -> Recording {
    let mut recording = source(title, &[], duration);
    recording.events = times
        .iter()
        .enumerate()
        .map(|(index, &time)| data_event(time, &format!("{title}{index}")))
        .collect();
    recording
}

#[test]
fn render_puts_a_hard_cut_at_the_start_of_each_clip_after_the_first() {
    let project = EditProject {
        clips: vec![
            clip_of(1, texts("a", &[0.0, 1.0], 2.0), 0.0),
            clip_of(2, texts("b", &[0.0, 1.0], 3.0), 2.0),
            clip_of(3, texts("c", &[0.5], 1.0), 6.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2), ClipId(3)],
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // Clip "b" starts at the end of "a". Clip "c" starts after a gap, and the
    // screen of "b" stays until its cut.
    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "a0"),
            (1.0, "a1"),
            (2.0, CUT),
            (2.0, "b0"),
            (3.0, "b1"),
            (6.0, CUT),
            (6.5, "c0"),
        ]
    );
    assert!(rendered
        .events
        .iter()
        .all(|event| event.event_type == EventType::Output));
    assert_eq!(rendered.duration, 7.0);
}

/// The last setting of the DEC private mode `mode` in `stream`: `'h'` when the
/// last DECSET or DECRST that names the mode sets it, `'l'` when that sequence
/// resets it, or `None` when no such sequence names the mode. A terminal keeps
/// the last setting of a mode, thus the answer is the mode after the stream.
fn last_private_mode(stream: &str, mode: u16) -> Option<char> {
    let mut scanner = crate::ansi::Scanner::new();
    let mut last = None;
    for c in stream.chars() {
        if let crate::ansi::Step::Done(crate::ansi::Sequence::Csi {
            params,
            intermediates,
            final_char: final_char @ ('h' | 'l'),
            ..
        }) = scanner.feed(c)
        {
            let names_mode = params
                .strip_prefix('?')
                .is_some_and(|list| list.split(';').any(|number| number.parse() == Ok(mode)));
            if intermediates.is_empty() && names_mode {
                last = Some(final_char);
            }
        }
    }
    last
}

#[test]
fn the_hard_cut_gives_the_next_clip_none_of_the_modes_of_the_earlier_clip() {
    // Clip "a" writes text, then hides the cursor, enters the alternate
    // screen, which saves the cursor after the text, sets origin mode, and
    // selects the line-drawing set.
    let mut earlier = source("a", &[], 1.0);
    earlier.events = vec![data_event(0.0, "abc\x1b[?25l\x1b[?1049h\x1b[?6h\x1b(0")];
    let project = EditProject {
        clips: vec![
            clip_of(1, earlier, 0.0),
            clip_of(2, texts("b", &[0.0], 1.0), 1.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2)],
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };

    let rendered = FilterRegistry::new().render(&project).unwrap();
    let stream: String = rendered.events.iter().map(|e| e.data.as_str()).collect();
    let mut terminal = termstate::TerminalState::new(
        usize::from(rendered.width),
        usize::from(rendered.height),
        termstate::TerminalTheme::auto(),
    );
    terminal.process_output(&stream).unwrap();

    assert!(terminal.is_cursor_visible(), "the cursor stays hidden");
    assert_eq!(
        last_private_mode(&stream, 1049),
        Some('l'),
        "the alternate screen stays"
    );
    assert_eq!(
        last_private_mode(&stream, 6),
        Some('l'),
        "origin mode stays"
    );
    assert!(!terminal.uses_line_drawing(), "the line-drawing set stays");
    // The exit from the alternate screen restores the cursor that its entry
    // saved. The next clip still starts at home, on a clear screen.
    let first_row: String = terminal
        .get_grid()
        .first()
        .map(|row| row.iter().map(|cell| cell.ch).collect())
        .unwrap_or_default();
    assert_eq!(first_row.trim_end(), "b0");
}

#[test]
fn the_hard_cut_undoes_the_selection_of_g1_of_the_earlier_clip() {
    // Clip "a" puts the line drawing set into G1 and selects it with SO. Then
    // it enters the alternate screen, which saves both, thus the exit of the
    // cut gives them back.
    let mut earlier = source("a", &[], 1.0);
    earlier.events = vec![data_event(0.0, "\x1b)0\x0e\x1b[?1049h")];
    let project = EditProject {
        clips: vec![
            clip_of(1, earlier, 0.0),
            clip_of(2, texts("b", &[0.0], 1.0), 1.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2)],
        }],
        filters: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };

    let rendered = FilterRegistry::new().render(&project).unwrap();
    let stream: String = rendered.events.iter().map(|e| e.data.as_str()).collect();
    let mut terminal = termstate::TerminalState::new(
        usize::from(rendered.width),
        usize::from(rendered.height),
        termstate::TerminalTheme::auto(),
    );
    terminal.process_output(&stream).unwrap();

    let first_row: String = terminal
        .get_grid()
        .first()
        .map(|row| row.iter().map(|cell| cell.ch).collect())
        .unwrap_or_default();
    assert_eq!(first_row.trim_end(), "b0");
}

/// A project with one clip on each track, in the order of `clips`.
fn one_clip_per_track(clips: Vec<Clip>) -> EditProject {
    let timeline = clips
        .iter()
        .map(|clip| track_of(clip.id.0, clip.id.0))
        .collect();
    EditProject {
        clips,
        timeline,
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

#[test]
fn render_cuts_an_earlier_clip_at_the_start_of_a_later_clip_on_another_track() {
    let times: Vec<f64> = (0..10).map(f64::from).collect();
    let project = one_clip_per_track(vec![
        clip_of(1, texts("a", &times, 10.0), 0.0),
        clip_of(2, texts("b", &[0.0, 1.0], 2.0), 4.0),
    ]);

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // The start of "b" at 4 cuts "a", with its event at 4. After "b" ends at
    // 6, the rest of "a" does not play, so the recording ends at 6.
    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "a0"),
            (1.0, "a1"),
            (2.0, "a2"),
            (3.0, "a3"),
            (4.0, CUT),
            (4.0, "b0"),
            (5.0, "b1"),
        ]
    );
    assert_eq!(rendered.duration, 6.0);
}

#[test]
fn render_gives_a_tie_of_two_starts_to_the_clip_later_in_track_order() {
    let project = one_clip_per_track(vec![
        clip_of(1, texts("a", &[0.0, 1.0], 3.0), 0.0),
        clip_of(2, texts("b", &[0.0, 1.0], 2.0), 0.0),
    ]);

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // The start of "b" cuts "a" at its start, so "a" plays nothing. Thus "b"
    // plays first, with no cut, and it gives the header.
    assert_eq!(timed_data(&rendered), vec![(0.0, "b0"), (1.0, "b1")]);
    assert_eq!(rendered.title, "b");
    assert_eq!(rendered.duration, 2.0);
}

/// `recording` with a terminal of `width` columns and `height` rows.
fn sized(mut recording: Recording, width: u16, height: u16) -> Recording {
    recording.width = width;
    recording.height = height;
    recording
}

/// Three clips on one track, back to back: 80x24, then 120x40, then 100x40.
fn three_sizes_project() -> EditProject {
    EditProject {
        clips: vec![
            clip_of(1, sized(texts("a", &[0.0], 1.0), 80, 24), 0.0),
            clip_of(2, sized(texts("b", &[0.0], 1.0), 120, 40), 1.0),
            clip_of(3, sized(texts("c", &[0.0], 1.0), 100, 40), 2.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2), ClipId(3)],
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

#[test]
fn render_pads_the_terminal_to_the_largest_width_and_the_largest_height() {
    let mut project = three_sizes_project();
    project.clips[1].source = Arc::new(sized(texts("b", &[0.0], 1.0), 120, 30));

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // The header names "a", and the size holds every clip.
    assert_eq!(rendered.title, "a");
    assert_eq!((rendered.width, rendered.height), (120, 40));
}

#[test]
fn render_gives_a_clip_that_is_shorter_than_the_terminal_a_scroll_region_of_its_rows() {
    let rendered = FilterRegistry::new()
        .render(&three_sizes_project())
        .unwrap();

    // "a" has 24 of the 40 rows, so it starts with a scroll region of its rows.
    // "b" and "c" have all 40 rows, so their cuts reset the scroll region. A
    // narrower clip keeps the whole width.
    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "\x1b[1;24r"),
            (0.0, "a0"),
            (1.0, CUT),
            (1.0, "b0"),
            (2.0, CUT),
            (2.0, "c0"),
        ]
    );
}

#[test]
fn render_sets_the_scroll_region_at_a_cut_into_a_shorter_clip() {
    let mut project = three_sizes_project();
    project.clips.swap(0, 1);
    project.clips[0].timeline_offset = Seconds::ZERO;
    project.clips[1].timeline_offset = Seconds::new(1.0).unwrap();

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "b0"),
            (
                1.0,
                "\x1b[?1049l\x1b[?6l\x1b(B\x1b)B\x0f\x1b[?25h\x1b[0 q\x1b[?12l\x1b]112\x1b\\\
                 \x1b[0m\x1b[1;24r\x1b[2J\x1b[H",
            ),
            (1.0, "a0"),
            (2.0, CUT),
            (2.0, "c0"),
        ]
    );
}

#[test]
fn render_resets_the_scroll_region_at_a_cut_into_a_clip_of_one_row() {
    let mut project = three_sizes_project();
    project.clips[1].source = Arc::new(sized(texts("b", &[0.0], 1.0), 80, 1));

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // A terminal ignores a scroll region of 1 row, so a clip of 1 row scrolls
    // in the whole terminal. The cut from the 24 rows of "a" into "b" thus
    // resets the scroll region, and does not write "\x1b[1;1r".
    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "\x1b[1;24r"),
            (0.0, "a0"),
            (1.0, CUT),
            (1.0, "b0"),
            (2.0, CUT),
            (2.0, "c0"),
        ]
    );
}

#[test]
fn render_gives_a_first_clip_of_one_row_no_scroll_region() {
    let mut project = three_sizes_project();
    project.clips[0].source = Arc::new(sized(texts("a", &[0.0], 1.0), 80, 1));

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // A clip of 1 row scrolls in the whole terminal, which is the scroll region
    // at the start, so the first clip gets no scroll region.
    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "a0"),
            (1.0, CUT),
            (1.0, "b0"),
            (2.0, CUT),
            (2.0, "c0"),
        ]
    );
}

#[test]
fn render_puts_no_cut_at_a_clip_that_plays_nothing() {
    let mut empty = clip_of(2, texts("e", &[0.0], 1.0), 5.0);
    empty.out_point = Seconds::ZERO;
    let project = EditProject {
        clips: vec![
            clip_of(1, texts("a", &[0.0], 2.0), 0.0),
            empty,
            clip_of(3, texts("c", &[0.0], 1.0), 8.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2), ClipId(3)],
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(
        timed_data(&rendered),
        vec![(0.0, "a0"), (8.0, CUT), (8.0, "c0")]
    );
}

/// A clip of `source` at `offset` with no length: its out point is its in
/// point.
fn no_length_clip_of(id: u64, source: Recording, offset: f64) -> Clip {
    let mut clip = clip_of(id, source, offset);
    clip.out_point = clip.in_point;
    clip
}

#[test]
fn render_lets_a_clip_with_no_length_cut_no_clip() {
    let times: Vec<f64> = (0..10).map(f64::from).collect();
    let project = one_clip_per_track(vec![
        clip_of(1, texts("a", &times, 10.0), 0.0),
        no_length_clip_of(2, texts("z", &[0.0], 1.0), 5.0),
        clip_of(3, texts("b", &[0.0, 1.0], 3.0), 8.0),
    ]);

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // "z" plays nothing, so "a" plays until the start of "b" at 8.
    assert_eq!(
        timed_data(&rendered),
        vec![
            (0.0, "a0"),
            (1.0, "a1"),
            (2.0, "a2"),
            (3.0, "a3"),
            (4.0, "a4"),
            (5.0, "a5"),
            (6.0, "a6"),
            (7.0, "a7"),
            (8.0, CUT),
            (8.0, "b0"),
            (9.0, "b1"),
        ]
    );
    assert_eq!(rendered.duration, 11.0);
}

#[test]
fn render_ends_at_the_duration_when_a_clip_with_no_length_starts_inside_a_clip() {
    let seconds: Vec<f64> = (0..10).map(f64::from).collect();
    let project = one_clip_per_track(vec![
        clip_of(1, texts("a", &seconds, 10.0), 0.0),
        no_length_clip_of(2, texts("z", &[0.0], 1.0), 5.0),
    ]);

    let rendered = FilterRegistry::new().render(&project).unwrap();

    // With no overlap, the end is the duration of the project.
    assert_eq!(times(&rendered.events), seconds);
    assert_eq!(rendered.duration, project.duration());
    assert_eq!(rendered.duration, 10.0);
}

#[test]
fn render_takes_the_header_from_the_clip_that_starts_first() {
    let project = two_clip_project();
    let early = Arc::clone(&project.clips[1].source);

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered.version, early.version);
    assert_eq!(rendered.width, early.width);
    assert_eq!(rendered.height, early.height);
    assert_eq!(rendered.timestamp, early.timestamp);
    assert_eq!(rendered.command, "run-early");
    assert_eq!(rendered.title, "early");
    assert_eq!(rendered.env, early.env);
    assert_eq!(rendered.duration, project.duration());
    assert_eq!(rendered.duration, 3.0);
}

// Tests of the duration through filters.

fn one_clip_project(filters: Vec<AppliedFilter>) -> EditProject {
    let mut project =
        EditProject::from_recording(Arc::new(source("one", &[0.0, 8.0], 10.0))).unwrap();
    project.filters = filters;
    project
}

#[test]
fn render_moves_the_duration_by_the_shift_of_a_filter() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("halve"), mapper(|t| t / 2.0));

    let rendered = registry
        .render(&one_clip_project(vec![all("halve")]))
        .unwrap();

    assert_eq!(times(&rendered.events), vec![0.0, 4.0]);
    // The end 10 moves by the shift 4 - 8.
    assert_eq!(rendered.duration, 6.0);
}

#[test]
fn render_keeps_the_duration_for_a_range_that_starts_after_the_end() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("double"), double());

    let rendered = registry
        .render(&one_clip_project(vec![range("double", 20.0, 30.0)]))
        .unwrap();

    assert_eq!(times(&rendered.events), vec![0.0, 8.0]);
    assert_eq!(rendered.duration, 10.0);
}

#[test]
fn render_never_ends_before_the_last_event() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("double"), double());

    let rendered = registry
        .render(&one_clip_project(vec![all("double")]))
        .unwrap();

    // The end 10 moves by 16 - 8 to 18, and the last event is at 16.
    assert_eq!(rendered.duration, 18.0);

    let mut registry = FilterRegistry::new();
    registry.register(kind("far"), |_, _| Ok(vec![ev(50.0)]));
    let rendered = registry
        .render(&one_clip_project(vec![range("far", 20.0, 30.0)]))
        .unwrap();
    // The range starts after the end 10, so the end stays, and then it grows
    // to the new last event at 20 + 50.
    assert_eq!(rendered.duration, 70.0);
}

#[test]
fn render_with_an_unknown_filter_kind_fails() {
    let result = FilterRegistry::new().render(&one_clip_project(vec![all("missing")]));

    match result {
        Err(NleError::RenderError(message)) => assert!(message.contains("missing"), "{message}"),
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn render_refuses_a_project_that_breaks_a_rule() {
    let mut project = one_clip_project(vec![]);
    if let Some(track) = project.timeline.first_mut() {
        track.clips.push(ClipId(99));
    }

    let result = FilterRegistry::new().render(&project);

    assert!(
        matches!(result, Err(NleError::InvalidProject(_))),
        "{result:?}"
    );
}

#[test]
fn render_of_a_clip_whose_events_overflow_the_timeline_fails() {
    // The event at 1e308 goes to 2e308, which is infinity.
    let project = EditProject {
        clips: vec![clip_of(1, source("big", &[0.0, 1e308], 1e308), 1e308)],
        timeline: vec![track_of(1, 1)],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };

    let result = FilterRegistry::new().render(&project);

    assert!(
        matches!(result, Err(NleError::RenderError(_))),
        "{result:?}"
    );
}

#[test]
fn render_of_a_clip_whose_end_overflows_the_timeline_fails() {
    // The one event goes to 1e308, which is finite, but the duration of the
    // project is infinity.
    let project = EditProject {
        clips: vec![clip_of(1, source("end", &[0.0], 1e308), 1e308)],
        timeline: vec![track_of(1, 1)],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };

    let result = FilterRegistry::new().render(&project);

    assert!(
        matches!(result, Err(NleError::RenderError(_))),
        "{result:?}"
    );
}

// Tests of the chapters in the render.

use crate::types::{Chapter, ChapterId, ChapterMarker};

fn marker(id: u64, time: f64, label: &str) -> ChapterMarker {
    ChapterMarker {
        id: ChapterId(id),
        time: Seconds::new(time).unwrap(),
        label: label.to_string(),
    }
}

/// One clip with events at `event_times`, a duration of `duration`, the
/// `markers`, and the `filters`.
fn chapter_project(
    event_times: &[f64],
    duration: f64,
    markers: Vec<ChapterMarker>,
    filters: Vec<AppliedFilter>,
) -> EditProject {
    EditProject {
        clips: vec![clip_of(1, source("chap", event_times, duration), 0.0)],
        timeline: vec![track_of(1, 1)],
        filters,
        chapters: markers,
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

fn chapter_times(recording: &Recording) -> Vec<f64> {
    recording.chapters.iter().map(|c| c.time).collect()
}

fn assert_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 1e-9, "{actual:?} vs {expected:?}");
    }
}

fn doubling_registry() -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    registry.register(kind("double"), mapper(|t| t * 2.0));
    registry
}

#[test]
fn with_no_filter_the_chapters_come_out_in_time_order_with_their_labels() {
    let project = chapter_project(
        &[0.0, 1.0],
        5.0,
        vec![
            marker(1, 4.0, "café 🎉"),
            marker(2, 1.0, "first"),
            marker(3, 2.5, "日本語テスト"),
        ],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(
        rendered.chapters,
        vec![
            Chapter {
                time: 1.0,
                label: "first".to_string()
            },
            Chapter {
                time: 2.5,
                label: "日本語テスト".to_string()
            },
            Chapter {
                time: 4.0,
                label: "café 🎉".to_string()
            },
        ]
    );
}

#[test]
fn with_no_marker_the_recording_has_no_chapter() {
    let project = chapter_project(&[0.0, 1.0], 5.0, Vec::new(), vec![all("double")]);

    let rendered = doubling_registry().render(&project).unwrap();

    assert!(rendered.chapters.is_empty());
}

#[test]
fn a_marker_after_the_end_is_dropped_and_a_marker_at_the_end_is_kept() {
    let project = chapter_project(
        &[0.0, 1.0],
        5.0,
        vec![marker(1, 5.0, "at end"), marker(2, 5.5, "after end")],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![5.0]);
    assert_eq!(
        rendered.chapters.first().map(|c| c.label.as_str()),
        Some("at end")
    );
}

#[test]
fn a_marker_whose_time_overflows_is_dropped_and_the_render_works() {
    // The range 0..0.5 holds the event 0. It goes to 1e308, so the shift is
    // 1e308. The event 1 and the end go to about 1e308, which is finite. The
    // marker at f64::MAX is after the range and moves to infinity, which is
    // after the end.
    let mut registry = FilterRegistry::new();
    registry.register(kind("far"), |_, _| Ok(vec![ev(1e308)]));
    let project = chapter_project(
        &[0.0, 1.0],
        1.0,
        vec![marker(1, 0.0, "start"), marker(2, f64::MAX, "far")],
        vec![range("far", 0.0, 0.5)],
    );

    let rendered = registry.render(&project).unwrap();

    let labels: Vec<&str> = rendered.chapters.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["start"]);
}

#[test]
fn a_marker_on_an_event_goes_to_the_new_time_of_that_event() {
    // The events 1, 2, 4 go to 2, 4, 8.
    let project = chapter_project(
        &[1.0, 2.0, 4.0],
        8.0,
        vec![marker(1, 2.0, "on event")],
        vec![all("double")],
    );

    let rendered = doubling_registry().render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![4.0]);
}

#[test]
fn a_marker_between_two_events_keeps_its_fraction_of_the_gap() {
    // 3 is halfway between the events 2 and 4, thus it is halfway between 4 and 8.
    let project = chapter_project(
        &[1.0, 2.0, 4.0],
        8.0,
        vec![marker(1, 3.0, "between")],
        vec![all("double")],
    );

    let rendered = doubling_registry().render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![6.0]);
}

#[test]
fn a_marker_before_the_first_event_scales_from_the_region_start() {
    let project = chapter_project(
        &[1.0, 2.0, 4.0],
        8.0,
        vec![marker(1, 0.5, "before first")],
        vec![all("double")],
    );

    let rendered = doubling_registry().render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![1.0]);
}

#[test]
fn a_marker_after_the_last_event_keeps_its_gap_to_that_event() {
    // The last event goes from 4 to 8. The marker is 2 s after it.
    let project = chapter_project(
        &[1.0, 2.0, 4.0],
        8.0,
        vec![marker(1, 6.0, "after last")],
        vec![all("double")],
    );

    let rendered = doubling_registry().render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![10.0]);
}

#[test]
fn a_range_filter_moves_the_markers_after_it_and_not_those_before_it() {
    // The range 2..5 holds the events 2 and 4. They go to 2 and 6, so the shift is 2.
    let project = chapter_project(
        &[1.0, 2.0, 4.0, 6.0],
        8.0,
        vec![
            marker(1, 1.0, "before"),
            marker(2, 5.0, "at range end"),
            marker(3, 7.0, "after"),
        ],
        vec![range("double", 2.0, 5.0)],
    );

    let rendered = doubling_registry().render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![1.0, 7.0, 9.0]);
}

fn dropping_registry() -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    registry.register(kind("drop-last"), |events, _| {
        Ok(events
            .split_last()
            .map(|(_, rest)| rest.to_vec())
            .unwrap_or_default())
    });
    registry
}

#[test]
fn when_a_filter_drops_an_event_a_marker_inside_the_span_moves_in_proportion() {
    // The events 2, 4, 6 become 2, 4. The span 6 becomes 4, so 3 goes to 2 and 6 goes to 4.
    let project = chapter_project(
        &[2.0, 4.0, 6.0],
        10.0,
        vec![marker(1, 3.0, "inside"), marker(2, 6.0, "at last")],
        vec![all("drop-last")],
    );

    let rendered = dropping_registry().render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[2.0, 4.0]);
}

#[test]
fn when_a_filter_drops_an_event_a_marker_after_the_span_moves_by_the_shift() {
    // The shift is 4 - 6 = -2, and the end goes from 10 to 8.
    let project = chapter_project(
        &[2.0, 4.0, 6.0],
        10.0,
        vec![marker(1, 8.0, "after")],
        vec![all("drop-last")],
    );

    let rendered = dropping_registry().render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[6.0]);
    assert_close(&[rendered.duration], &[8.0]);
}

#[test]
fn a_marker_moves_through_two_filters_in_a_row() {
    // The first filter takes the events 1, 2, 4 to 2, 4, 8 and the marker 3 to 6.
    // The second adds 1 to each time: 3, 5, 9. The marker 6 is halfway
    // between 4 and 8, thus it goes to halfway between 5 and 9, which is 7.
    let mut registry = doubling_registry();
    registry.register(kind("plus-one"), mapper(|t| t + 1.0));
    let project = chapter_project(
        &[1.0, 2.0, 4.0],
        8.0,
        vec![marker(1, 3.0, "both")],
        vec![all("double"), all("plus-one")],
    );

    let rendered = registry.render(&project).unwrap();

    assert_eq!(chapter_times(&rendered), vec![7.0]);
}

#[test]
fn two_markers_at_one_time_keep_the_order_of_their_ids() {
    let project = chapter_project(
        &[0.0, 1.0],
        5.0,
        vec![marker(9, 2.0, "nine"), marker(3, 2.0, "three")],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    let labels: Vec<&str> = rendered.chapters.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["three", "nine"]);
}

#[test]
fn when_a_filter_returns_no_event_a_marker_up_to_the_last_seen_event_goes_to_the_region_start() {
    // The range 2..7 holds the events 3 and 5, at 1 and 3 from its start. The
    // filter returns no event, thus the shift is 0 - 3 = -3. The markers 4 and
    // 5 go to the region start. The marker 6 is after the last seen event and
    // moves by the shift, as do the marker 7 at the range end and the marker 9.
    let mut registry = FilterRegistry::new();
    registry.register(kind("drop-all"), |_, _| Ok(Vec::new()));
    let project = chapter_project(
        &[1.0, 3.0, 5.0, 8.0],
        10.0,
        vec![
            marker(1, 1.5, "before"),
            marker(2, 4.0, "inside"),
            marker(3, 5.0, "at last seen"),
            marker(4, 6.0, "after last seen"),
            marker(5, 7.0, "at range end"),
            marker(6, 9.0, "after"),
        ],
        vec![range("drop-all", 2.0, 7.0)],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[1.5, 2.0, 2.0, 3.0, 4.0, 6.0]);
    assert_close(&[rendered.duration], &[7.0]);
}

#[test]
fn in_a_range_that_holds_no_event_a_marker_after_the_region_start_moves_by_the_shift() {
    // The range 2..6 holds no event. The filter adds one event 1 s after the
    // region start, thus the shift is 1 - 0 = 1. A marker at the region start
    // stays. The marker 4 is after it and moves by the shift, as does the
    // marker 7 after the range.
    let mut registry = FilterRegistry::new();
    registry.register(kind("insert"), |_, _| Ok(vec![ev(1.0)]));
    let project = chapter_project(
        &[1.0, 7.0],
        10.0,
        vec![
            marker(1, 1.5, "before"),
            marker(2, 2.0, "at range start"),
            marker(3, 4.0, "inside"),
            marker(4, 7.0, "after"),
        ],
        vec![range("insert", 2.0, 6.0)],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[1.5, 2.0, 5.0, 8.0]);
    assert_close(&[rendered.duration], &[11.0]);
}

// Tests of the in-place form.

/// Registers an in-place spy under "spot". The spy records the region view
/// that it gets, and answers its events with one more event, "mark", at
/// `at(view)`.
fn in_place_spy(at: fn(RegionView) -> f64) -> (FilterRegistry, TestArc<Mutex<Vec<RegionView>>>) {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_in_place(kind("spot"), move |events, view, _| {
        captured.lock().unwrap().push(view);
        let mut answer = events.to_vec();
        answer.push(Event {
            time: at(view),
            event_type: EventType::Output,
            data: "mark".to_string(),
        });
        Ok(answer)
    });
    (registry, seen)
}

fn with_data(events: &[Event]) -> Vec<(f64, &str)> {
    events.iter().map(|e| (e.time, e.data.as_str())).collect()
}

#[test]
fn an_in_place_filter_keeps_the_later_events_where_they_are() {
    let (registry, _seen) = in_place_spy(|view| view.length);

    let out = registry
        .run(
            events(&[0.5, 1.0, 1.5, 2.5, 3.5]),
            &[range("spot", 1.0, 2.0)],
        )
        .unwrap();

    // The mark is at the end of the region, before the events after it, and
    // nothing moves.
    assert_eq!(
        with_data(&out),
        vec![
            (0.5, "e0.5"),
            (1.0, "e1"),
            (1.5, "e1.5"),
            (2.0, "mark"),
            (2.5, "e2.5"),
            (3.5, "e3.5"),
        ]
    );
}

#[test]
fn an_in_place_mark_at_the_region_end_comes_before_an_event_at_that_time() {
    let (registry, _seen) = in_place_spy(|view| view.length);

    let out = registry
        .run(events(&[0.0, 1.0, 2.0]), &[range("spot", 1.0, 2.0)])
        .unwrap();

    assert_eq!(
        with_data(&out),
        vec![(0.0, "e0"), (1.0, "e1"), (2.0, "mark"), (2.0, "e2")]
    );
}

#[test]
fn an_in_place_mark_at_the_region_end_lands_on_the_end_when_the_sum_rounds_up() {
    // The length is 5.79 - 1.73, and that length plus 1.73 is
    // 5.790000000000001 in f64, one step after the end of the region.
    let (start, end) = std::hint::black_box((1.73, 5.79));
    assert!((end - start) + start > end);
    let (registry, _seen) = in_place_spy(|view| view.length);

    let out = registry
        .run(events(&[0.0, start, end]), &[range("spot", start, end)])
        .unwrap();

    assert_eq!(
        with_data(&out),
        vec![
            (0.0, "e0"),
            (1.73, "e1.73"),
            (5.79, "mark"),
            (5.79, "e5.79")
        ]
    );
}

#[test]
fn an_in_place_filter_gets_the_length_and_the_openness_of_its_region() {
    let cases = [
        // The region All reaches the end of the timeline at 4.
        (all("spot"), 4.0, true),
        // The event at 4 comes after the range.
        (range("spot", 1.0, 2.0), 1.0, false),
        (range("spot", 1.0, 4.0), 3.0, false),
        // The range holds the last event and reaches past the end.
        (range("spot", 3.0, 10.0), 1.0, true),
        // The range starts after the end of the timeline.
        (range("spot", 5.0, 6.0), 0.0, true),
    ];
    for (filter, length, open) in cases {
        let (registry, seen) = in_place_spy(|_| 0.0);

        registry
            .run(events(&[0.0, 1.0, 4.0]), std::slice::from_ref(&filter))
            .unwrap();

        assert_eq!(
            *seen.lock().unwrap(),
            vec![RegionView { length, open }],
            "{:?}",
            filter.region
        );
    }
}

#[test]
fn render_gives_an_in_place_filter_the_end_of_the_project_and_keeps_the_duration() {
    // The project ends at 10, after its last event at 8.
    let (registry, seen) = in_place_spy(|view| view.length);

    let rendered = registry
        .render(&one_clip_project(vec![range("spot", 2.0, 9.0)]))
        .unwrap();

    // The silence from 9 to 10 comes after the range, so the range is not
    // open, and the mark is at its end.
    assert_eq!(
        *seen.lock().unwrap(),
        vec![RegionView {
            length: 7.0,
            open: false
        }]
    );
    assert_eq!(times(&rendered.events), vec![0.0, 8.0, 9.0]);
    assert_eq!(rendered.duration, 10.0);

    let (registry, seen) = in_place_spy(|view| view.length);
    let rendered = registry
        .render(&one_clip_project(vec![all("spot")]))
        .unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![RegionView {
            length: 10.0,
            open: true
        }]
    );
    assert_eq!(times(&rendered.events), vec![0.0, 8.0, 10.0]);
    assert_eq!(rendered.duration, 10.0);
}

#[test]
fn an_in_place_filter_that_fails_fails_the_run_with_its_kind_and_message() {
    let mut registry = FilterRegistry::new();
    registry.register_in_place(kind("grumpy"), |_, _, _| Err("bad options".to_string()));

    let result = registry.run(events(&[1.0]), &[all("grumpy")]);

    match result {
        Err(NleError::RenderError(message)) => {
            assert!(message.contains("grumpy"), "{message}");
            assert!(message.contains("bad options"), "{message}");
        }
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn an_in_place_filter_cannot_answer_a_time_outside_its_region() {
    let answers: [fn(RegionView) -> f64; 3] = [|view| view.length + 0.5, |_| -0.5, |_| f64::NAN];
    for at in answers {
        let (registry, _seen) = in_place_spy(at);

        let result = registry.run(events(&[0.0, 1.0, 1.5, 4.0]), &[range("spot", 1.0, 2.0)]);

        match result {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains("\"spot\" answered the time"), "{message}");
            }
            other => panic!("expected a RenderError, got {other:?}"),
        }
    }
}

// Tests of the span filter: the length and the shift.

/// A span filter that multiplies each time and the length by `factor`.
fn scale_span(
    factor: f64,
) -> impl Fn(Span, SpanContext<'_>, &FilterOptions) -> Result<Span, String> + Send + Sync {
    move |span, _, _| {
        Ok(Span {
            knots: Vec::new(),
            events: span
                .events
                .into_iter()
                .map(|e| Event {
                    time: e.time * factor,
                    ..e
                })
                .collect(),
            length: span.length * factor,
            marks: span.marks,
        })
    }
}

/// Registers a span filter under "spy" that records the length that it gets
/// and answers with the span that it got.
fn span_spy_registry() -> (FilterRegistry, TestArc<Mutex<Vec<f64>>>) {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("spy"), move |span, _, _| {
        captured.lock().unwrap().push(span.length);
        Ok(span)
    });
    (registry, seen)
}

#[test]
fn a_span_filter_on_a_range_sees_the_length_of_the_range() {
    let (registry, seen) = span_spy_registry();

    registry
        .run(events(&[0.5, 1.5, 5.0]), &[range("spy", 1.0, 3.0)])
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![2.0]);
}

#[test]
fn a_span_filter_on_all_sees_the_last_event_time_as_the_length_in_run() {
    let (registry, seen) = span_spy_registry();

    registry.run(events(&[1.0, 4.0]), &[all("spy")]).unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![4.0]);
}

#[test]
fn a_span_filter_on_all_sees_the_duration_of_the_project_in_render() {
    let (registry, seen) = span_spy_registry();

    registry
        .render(&one_clip_project(vec![all("spy")]))
        .unwrap();

    // The events end at 8 s, and the project lasts 10 s.
    assert_eq!(*seen.lock().unwrap(), vec![10.0]);
}

#[test]
fn a_span_filter_length_stops_at_the_end_of_the_timeline() {
    let (registry, seen) = span_spy_registry();

    registry
        .run(events(&[1.0, 4.0]), &[range("spy", 2.0, 100.0)])
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![2.0]);
}

#[test]
fn a_span_filter_length_is_zero_for_a_range_after_the_end_of_the_timeline() {
    let (registry, seen) = span_spy_registry();

    registry
        .run(events(&[1.0, 4.0]), &[range("spy", 10.0, 20.0)])
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![0.0]);
}

#[test]
fn a_span_filter_moves_the_later_events_by_the_change_of_the_length() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), scale_span(0.5));

    let out = registry
        .run(events(&[0.5, 1.5, 5.0]), &[range("halve", 1.0, 3.0)])
        .unwrap();

    // The length 2 becomes 1, so the event at 5 moves by -1.
    assert_eq!(times(&out), vec![0.5, 1.25, 4.0]);
}

#[test]
fn a_span_filter_on_a_region_with_no_event_still_moves_the_later_events() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), scale_span(0.5));

    let out = registry
        .run(events(&[0.5, 5.0]), &[range("halve", 1.0, 3.0)])
        .unwrap();

    assert_eq!(times(&out), vec![0.5, 4.0]);
}

#[test]
fn render_moves_the_duration_by_the_change_of_the_length_of_a_span_filter() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), scale_span(0.5));

    let whole = registry
        .render(&one_clip_project(vec![all("halve")]))
        .unwrap();
    // The project lasts 10 s, and the length 10 becomes 5.
    assert_eq!(whole.duration, 5.0);

    let part = registry
        .render(&one_clip_project(vec![range("halve", 1.0, 3.0)]))
        .unwrap();
    assert_eq!(part.duration, 9.0);
}

// Tests of the span filter: errors and registration.

#[test]
fn a_span_filter_that_answers_an_error_fails_the_run_with_the_kind_and_the_message() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("speed"), |_, _, _| Err("bad speed".to_string()));

    let result = registry.run(events(&[1.0]), &[all("speed")]);

    match result {
        Err(NleError::RenderError(message)) => {
            assert!(message.contains("speed"), "{message}");
            assert!(message.contains("bad speed"), "{message}");
        }
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn a_span_filter_that_answers_a_bad_length_fails_and_names_the_kind() {
    // The events end at 3 s, so a length below 3 is below the largest time.
    let bad_lengths = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 2.5];
    for length in bad_lengths {
        let mut registry = FilterRegistry::new();
        registry.register_span(kind("len"), move |span, _, _| {
            Ok(Span {
                knots: Vec::new(),
                events: span.events,
                length,
                marks: span.marks,
            })
        });

        let result = registry.run(events(&[1.0, 3.0]), &[all("len")]);

        match result {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains("len"), "length {length}: {message}");
            }
            other => panic!("length {length}: expected a RenderError, got {other:?}"),
        }
    }
}

#[test]
fn a_span_filter_may_answer_a_length_equal_to_its_largest_time() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("len"), |span, _, _| {
        Ok(Span {
            knots: Vec::new(),
            events: span.events,
            length: 3.0,
            marks: span.marks,
        })
    });

    let out = registry.run(events(&[1.0, 3.0]), &[all("len")]).unwrap();

    assert_eq!(times(&out), vec![1.0, 3.0]);
}

#[test]
fn register_span_and_register_replace_each_other_under_one_kind() {
    let mut registry = FilterRegistry::new();
    assert!(!registry.contains(&kind("f")));

    registry.register_span(kind("f"), scale_span(0.5));
    assert!(registry.contains(&kind("f")));
    registry.register(kind("f"), add_one());
    let out = registry.run(events(&[1.0, 2.0]), &[all("f")]).unwrap();
    assert_eq!(times(&out), vec![2.0, 3.0]);

    registry.register_span(kind("f"), scale_span(2.0));
    let out = registry.run(events(&[1.0, 2.0]), &[all("f")]).unwrap();
    assert_eq!(times(&out), vec![2.0, 4.0]);
}

// Tests of the marks.

/// A span filter that keeps its span and adds a mark at `at`, relative to
/// the start of its region.
fn mark_span(
    at: f64,
    label: &'static str,
) -> impl Fn(Span, SpanContext<'_>, &FilterOptions) -> Result<Span, String> + Send + Sync {
    move |mut span, _, _| {
        span.marks.push(Mark {
            time: at,
            label: label.to_string(),
        });
        Ok(span)
    }
}

fn mark_times(marks: &[Mark]) -> Vec<f64> {
    marks.iter().map(|mark| mark.time).collect()
}

/// The marks of the render of `one_clip_project(filters)` through `registry`.
fn rendered_marks(registry: &FilterRegistry, filters: Vec<AppliedFilter>) -> Vec<Mark> {
    registry
        .render_with_marks(&one_clip_project(filters))
        .unwrap()
        .marks
}

#[test]
fn a_mark_of_a_span_filter_goes_onto_the_timeline_from_the_start_of_its_region() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(1.5, "here"));

    let marks = rendered_marks(&registry, vec![range("mark", 2.0, 6.0)]);

    assert_eq!(
        marks,
        vec![Mark {
            time: 3.5,
            label: "here".to_string()
        }]
    );
}

#[test]
fn a_later_span_filter_gets_the_marks_inside_its_region_relative_to_its_start() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(1.5, "inside"));
    registry.register_span(kind("early"), mark_span(0.5, "before"));
    registry.register_span(kind("spy"), move |span, _, _| {
        captured.lock().unwrap().push(mark_times(&span.marks));
        Ok(span)
    });

    // The marks go to 3.5 and 0.5. The spy starts at 3, so it sees 0.5 only.
    rendered_marks(
        &registry,
        vec![
            all("early"),
            range("mark", 2.0, 6.0),
            range("spy", 3.0, 8.0),
        ],
    );

    assert_eq!(*seen.lock().unwrap(), vec![vec![0.5]]);
}

#[test]
fn a_later_span_filter_moves_the_marks_that_it_answers() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(4.0, "m"));
    registry.register_span(kind("halve"), |span: Span, _, _: &FilterOptions| {
        Ok(Span {
            knots: Vec::new(),
            marks: span
                .marks
                .into_iter()
                .map(|mark| Mark {
                    time: mark.time / 2.0,
                    ..mark
                })
                .collect(),
            ..span
        })
    });

    let marks = rendered_marks(&registry, vec![all("mark"), range("halve", 2.0, 6.0)]);

    // The mark is 2 s into the region, and the filter halves that.
    assert_eq!(mark_times(&marks), vec![3.0]);
}

#[test]
fn a_mark_after_a_later_region_moves_by_its_shift_and_a_mark_before_it_stays() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("early"), mark_span(1.0, "early"));
    registry.register_span(kind("late"), mark_span(8.0, "late"));
    registry.register_span(kind("halve"), scale_span(0.5));

    let marks = rendered_marks(
        &registry,
        vec![all("early"), all("late"), range("halve", 2.0, 6.0)],
    );

    // The length 4 becomes 2, so the mark at 8 moves by -2.
    assert_eq!(mark_times(&marks), vec![1.0, 6.0]);
}

#[test]
fn a_mark_inside_the_region_of_an_event_filter_keeps_its_time() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(4.0, "m"));
    registry.register(kind("double"), double());

    let marks = rendered_marks(&registry, vec![all("mark"), range("double", 2.0, 9.0)]);

    assert_eq!(mark_times(&marks), vec![4.0]);
}

#[test]
fn a_mark_after_the_region_of_an_event_filter_moves_by_its_shift() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(9.0, "m"));
    registry.register(kind("add"), add_one());

    // The event at 0 moves to 1, so the shift is 1.
    let marks = rendered_marks(&registry, vec![all("mark"), range("add", 0.0, 5.0)]);

    assert_eq!(mark_times(&marks), vec![10.0]);
}

#[test]
fn a_mark_never_comes_after_the_end_of_the_timeline() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(9.0, "m"));
    registry.register(kind("halve"), mapper(|t| t / 2.0));

    // The halve moves the event at 8 to 4, so the end 10 moves to 6, and the
    // mark inside the region keeps its time 9.
    let rendered = registry
        .render_with_marks(&one_clip_project(vec![all("mark"), all("halve")]))
        .unwrap();

    assert_eq!(rendered.recording.duration, 6.0);
    assert_eq!(mark_times(&rendered.marks), vec![6.0]);
}

#[test]
fn the_marks_of_a_render_are_in_time_order() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("late"), mark_span(5.0, "late"));
    registry.register_span(kind("early"), mark_span(2.0, "early"));
    registry.register_span(kind("tie"), mark_span(5.0, "tie"));

    let marks = rendered_marks(&registry, vec![all("late"), all("early"), all("tie")]);

    let labels: Vec<&str> = marks.iter().map(|mark| mark.label.as_str()).collect();
    assert_eq!(labels, vec!["early", "late", "tie"]);
}

#[test]
fn a_span_filter_that_answers_a_bad_mark_fails_and_names_the_kind() {
    // The project lasts 10 s, so a mark above 10 is after the answered length.
    for time in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 10.5] {
        let mut registry = FilterRegistry::new();
        registry.register_span(kind("badmark"), move |mut span, _, _| {
            span.marks.push(Mark {
                time,
                label: String::new(),
            });
            Ok(span)
        });

        let result = registry.render_with_marks(&one_clip_project(vec![all("badmark")]));

        match result {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains("badmark"), "mark {time}: {message}");
            }
            other => panic!("mark {time}: expected a RenderError, got {other:?}"),
        }
    }
}

#[test]
fn a_span_filter_may_answer_a_mark_at_its_length() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(10.0, "end"));

    let marks = rendered_marks(&registry, vec![all("mark")]);

    assert_eq!(mark_times(&marks), vec![10.0]);
}

#[test]
fn a_mark_inside_or_after_the_region_of_an_in_place_filter_keeps_its_time() {
    let (mut registry, _seen) = in_place_spy(|view| view.length);
    registry.register_span(kind("inside"), mark_span(3.0, "inside"));
    registry.register_span(kind("after"), mark_span(8.0, "after"));

    let marks = rendered_marks(
        &registry,
        vec![all("inside"), all("after"), range("spot", 2.0, 6.0)],
    );

    assert_eq!(mark_times(&marks), vec![3.0, 8.0]);
}

#[test]
fn a_mark_inside_the_region_of_an_event_or_in_place_filter_keeps_its_exact_time() {
    // In f64, (0.407 - 0.1) + 0.1 is 0.4069999999999999, so a mark that goes
    // to the relative time and back moves by one step.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(0.407, "m"));
    registry.register(kind("same"), mapper(|time| time));
    registry.register_in_place(kind("same in place"), |events, _, _| Ok(events.to_vec()));

    for name in ["same", "same in place"] {
        let marks = rendered_marks(&registry, vec![all("mark"), range(name, 0.1, 5.0)]);

        assert_eq!(mark_times(&marks), vec![0.407], "{name}");
    }
}

/// Registers a span filter under "halve" that records the mark times that it
/// gets, and halves its length and its event times. It answers its marks as
/// it got them.
fn halving_mark_spy(registry: &mut FilterRegistry) -> TestArc<Mutex<Vec<Vec<f64>>>> {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let halve = scale_span(0.5);
    registry.register_span(
        kind("halve"),
        move |span: Span, context: SpanContext<'_>, options: &FilterOptions| {
            captured.lock().unwrap().push(mark_times(&span.marks));
            halve(span, context, options)
        },
    );
    seen
}

#[test]
fn a_mark_at_the_start_of_a_region_is_inside_it_at_the_relative_time_zero() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(2.0, "start"));
    let seen = halving_mark_spy(&mut registry);

    let marks = rendered_marks(&registry, vec![all("mark"), range("halve", 2.0, 6.0)]);

    assert_eq!(*seen.lock().unwrap(), vec![vec![0.0]]);
    assert_eq!(mark_times(&marks), vec![2.0]);
}

#[test]
fn a_mark_at_the_end_of_a_region_is_after_it_and_moves_by_the_shift() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("mark"), mark_span(6.0, "end"));
    let seen = halving_mark_spy(&mut registry);

    // The length 4 becomes 2, so the mark at 6 moves by -2.
    let marks = rendered_marks(&registry, vec![all("mark"), range("halve", 2.0, 6.0)]);

    assert_eq!(*seen.lock().unwrap(), vec![Vec::<f64>::new()]);
    assert_eq!(mark_times(&marks), vec![4.0]);
}

// Tests of the chapters through the in-place form and the span form.

#[test]
fn an_in_place_filter_that_adds_events_moves_no_chapter() {
    // The spy adds a mark at the end of its region, as the cursor filter does
    // when it sets the state of the recording back.
    let (registry, _seen) = in_place_spy(|view| view.length);
    let project = chapter_project(
        &[1.0, 2.0, 5.0, 8.0, 12.0],
        15.0,
        vec![marker(1, 4.0, "inside"), marker(2, 9.0, "late")],
        vec![range("spot", 0.0, 10.0)],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[4.0, 9.0]);
}

#[test]
fn a_span_filter_scales_a_chapter_in_a_region_with_no_event() {
    // A silent build step from 10 s to 20 s, at twice the speed.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), scale_span(0.5));
    let project = chapter_project(
        &[1.0, 25.0],
        30.0,
        vec![
            marker(1, 12.0, "build"),
            marker(2, 15.0, "link"),
            marker(3, 22.0, "deploy"),
        ],
        vec![range("halve", 10.0, 20.0)],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[11.0, 12.5, 17.0]);
}

#[test]
fn a_span_filter_scales_a_chapter_after_the_last_event_of_its_region() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), scale_span(0.5));
    let project = chapter_project(
        &[1.0, 11.0, 25.0],
        30.0,
        vec![marker(1, 10.5, "start"), marker(2, 16.0, "middle")],
        vec![range("halve", 10.0, 20.0)],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[10.25, 13.0]);
}

#[test]
fn a_span_filter_that_drops_an_event_scales_a_chapter_by_the_length_of_its_region() {
    // The filter halves its region and drops the last event of it. It answers
    // no knot, thus the map of its step scales the region from its start, and
    // the dropped event does not change the place of the chapter.
    let mut registry = FilterRegistry::new();
    let halve = scale_span(0.5);
    registry.register_span(kind("halve-and-drop"), move |span, context, options| {
        let mut answer = halve(span, context, options)?;
        answer.events.pop();
        Ok(answer)
    });
    let project = chapter_project(
        &[1.0, 11.0, 13.0, 25.0],
        30.0,
        vec![marker(1, 16.0, "middle")],
        vec![range("halve-and-drop", 10.0, 20.0)],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[13.0]);
}

#[test]
fn a_span_filter_moves_a_chapter_through_the_knots_that_it_answers() {
    // The filter inserts a pause of 2 s at 3 s into its region, as pause
    // insertion does, and answers the knots of the pause. The range 2..8
    // holds the events 4 and 6, and the event 6 moves to 8. The chapter 4.5
    // is before the pause, thus it keeps its time, and not its fraction of
    // the gap from 4 to 8. The chapter 5 is at the pause, thus it plays
    // after the pause. The chapter 6 is on the event 6.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("pause"), |span, _, _| {
        let (at, pause) = (3.0, 2.0);
        Ok(Span {
            knots: vec![Knot::new(at, at), Knot::new(at, at + pause)],
            events: span
                .events
                .into_iter()
                .map(|e| Event {
                    time: if e.time >= at { e.time + pause } else { e.time },
                    ..e
                })
                .collect(),
            length: span.length + pause,
            marks: span.marks,
        })
    });
    let project = chapter_project(
        &[1.0, 4.0, 6.0, 10.0],
        12.0,
        vec![
            marker(1, 4.5, "before the pause"),
            marker(2, 5.0, "at the pause"),
            marker(3, 6.0, "on the event"),
        ],
        vec![range("pause", 2.0, 8.0)],
    );

    let rendered = registry.render_with_marks(&project).unwrap();

    assert_close(&chapter_times(&rendered.recording), &[4.5, 7.0, 8.0]);
    rendered
        .time_map
        .assert_to_rendered(&[(4.5, 4.5), (5.0, 7.0), (6.0, 8.0)]);
}

// Tests of the screen form.

/// What a screen spy saw: the region view, the size, and the events before the
/// region.
type Seen = (RegionView, TerminalSize, Vec<Event>);

fn size(width: u16, height: u16) -> TerminalSize {
    TerminalSize { width, height }
}

/// Registers a screen filter under `name`. It records what it sees, and it
/// answers its events with one more event, "mark", at the length of its
/// region, and with the size `answer`.
fn register_screen_spy(
    registry: &mut FilterRegistry,
    name: &str,
    answer: TerminalSize,
    seen: &TestArc<Mutex<Vec<Seen>>>,
) {
    let captured = TestArc::clone(seen);
    registry.register_screen(kind(name), move |events, view, _| {
        captured
            .lock()
            .unwrap()
            .push((view.region, view.size, view.before.to_vec()));
        let mut out = events.to_vec();
        out.push(Event {
            time: view.region.length,
            event_type: EventType::Output,
            data: "mark".to_string(),
        });
        Ok(Screen {
            events: out,
            size: answer,
        })
    });
}

fn screen_spy(answer: TerminalSize) -> (FilterRegistry, TestArc<Mutex<Vec<Seen>>>) {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let mut registry = FilterRegistry::new();
    register_screen_spy(&mut registry, "crop", answer, &seen);
    (registry, seen)
}

fn assert_error_has(result: Result<impl fmt::Debug, NleError>, parts: &[&str]) {
    match result {
        Err(NleError::RenderError(message)) => {
            for part in parts {
                assert!(message.contains(part), "{message}");
            }
        }
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn a_screen_filter_on_all_sets_the_size_of_the_rendered_recording() {
    let (registry, _seen) = screen_spy(size(40, 10));

    let rendered = registry
        .render(&one_clip_project(vec![all("crop")]))
        .unwrap();

    assert_eq!((rendered.width, rendered.height), (40, 10));
}

#[test]
fn the_first_screen_filter_sees_the_header_size_of_the_first_clip() {
    let (registry, seen) = screen_spy(size(40, 10));

    registry
        .render(&one_clip_project(vec![all("crop")]))
        .unwrap();

    assert_eq!(seen.lock().unwrap()[0].1, size(100, 30));
}

#[test]
fn a_second_screen_filter_sees_the_size_that_the_first_answered() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let mut registry = FilterRegistry::new();
    register_screen_spy(&mut registry, "first", size(40, 10), &seen);
    register_screen_spy(&mut registry, "second", size(20, 5), &seen);

    let rendered = registry
        .render(&one_clip_project(vec![all("first"), all("second")]))
        .unwrap();

    let sizes: Vec<TerminalSize> = seen.lock().unwrap().iter().map(|s| s.1).collect();
    assert_eq!(sizes, vec![size(100, 30), size(40, 10)]);
    assert_eq!((rendered.width, rendered.height), (20, 5));
}

#[test]
fn a_screen_filter_on_a_range_sees_the_events_before_and_the_region_view() {
    let (registry, seen) = screen_spy(size(100, 30));

    registry
        .render(&one_clip_project(vec![range("crop", 2.0, 9.0)]))
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(
        seen[0].0,
        RegionView {
            length: 7.0,
            open: false
        }
    );
    assert_eq!(times(&seen[0].2), vec![0.0]);
}

#[test]
fn a_screen_filter_on_a_range_cannot_change_the_size() {
    let (registry, _seen) = screen_spy(size(40, 10));

    let result = registry.render(&one_clip_project(vec![range("crop", 2.0, 9.0)]));

    assert_error_has(
        result,
        &[
            "\"crop\"",
            "40x10",
            "only a filter on the region All",
            "100x30",
        ],
    );
}

#[test]
fn a_screen_filter_that_answers_no_cells_fails() {
    for answer in [size(0, 10), size(40, 0)] {
        let (registry, _seen) = screen_spy(answer);

        let result = registry.render(&one_clip_project(vec![all("crop")]));

        assert_error_has(result, &["\"crop\"", "which has no cells"]);
    }
}

#[test]
fn a_screen_filter_that_fails_fails_the_render_with_its_kind_and_message() {
    let mut registry = FilterRegistry::new();
    registry.register_screen(kind("grumpy"), |_, _, _| Err("bad options".to_string()));

    let result = registry.render(&one_clip_project(vec![all("grumpy")]));

    assert_error_has(result, &["filter \"grumpy\" failed: bad options"]);
}

#[test]
fn a_screen_filter_cannot_answer_a_time_outside_its_region() {
    let answers: [f64; 3] = [7.5, -0.5, f64::NAN];
    for at in answers {
        let mut registry = FilterRegistry::new();
        registry.register_screen(kind("crop"), move |_, _, _| {
            Ok(Screen {
                events: vec![ev(at)],
                size: size(100, 30),
            })
        });

        let result = registry.render(&one_clip_project(vec![range("crop", 2.0, 9.0)]));

        assert_error_has(result, &["\"crop\" answered the time"]);
    }
}

#[test]
fn a_screen_filter_moves_nothing() {
    let (registry, _seen) = screen_spy(size(40, 10));

    let rendered = registry
        .render(&one_clip_project(vec![all("crop")]))
        .unwrap();

    assert_eq!(times(&rendered.events), vec![0.0, 8.0, 10.0]);
    assert_eq!(rendered.duration, 10.0);
}

#[test]
fn a_mark_inside_or_after_the_region_of_a_screen_filter_keeps_its_time() {
    // On the range, the spy keeps the header size 100x30. On All, it changes
    // the size, and both marks are inside the region.
    let cases = [
        (range("crop", 2.0, 6.0), size(100, 30)),
        (all("crop"), size(40, 10)),
    ];
    for (crop, answer) in cases {
        let (mut registry, _seen) = screen_spy(answer);
        registry.register_span(kind("inside"), mark_span(3.0, "inside"));
        registry.register_span(kind("after"), mark_span(8.0, "after"));

        let marks = rendered_marks(&registry, vec![all("inside"), all("after"), crop]);

        assert_eq!(mark_times(&marks), vec![3.0, 8.0], "{answer:?}");
    }
}

#[test]
fn run_with_a_screen_filter_fails_and_names_the_kind() {
    let (registry, _seen) = screen_spy(size(40, 10));

    let result = registry.run(events(&[1.0]), &[all("crop")]);

    assert_error_has(
        result,
        &[
            "\"crop\"",
            "needs the size of the screen",
            "FilterRegistry::render",
        ],
    );
}

#[test]
fn a_project_with_only_the_old_forms_renders_the_header_size() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("double"), double());
    registry.register_in_place(kind("spot"), |events, _, _| Ok(events.to_vec()));

    let rendered = registry
        .render(&one_clip_project(vec![all("double"), all("spot")]))
        .unwrap();

    assert_eq!((rendered.width, rendered.height), (100, 30));
}

#[test]
fn a_screen_view_says_whether_the_region_is_all() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_screen(kind("spy"), move |events, view, _| {
        captured.lock().unwrap().push(view.whole_timeline);
        Ok(Screen {
            events: events.to_vec(),
            size: view.size,
        })
    });

    // The source has events at 0 and 8, and it lasts 10 seconds. The second
    // range starts at 0 and holds each event, thus it is open.
    registry
        .render(&one_clip_project(vec![all("spy")]))
        .unwrap();
    registry
        .render(&one_clip_project(vec![range("spy", 0.0, 50.0)]))
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![true, false]);
}

#[test]
fn register_screen_and_each_other_form_replace_each_other_under_one_kind() {
    // Each row registers one filter of another form under the kind "f".
    type Register = fn(&mut FilterRegistry);
    let forms: [(&str, Register); 4] = [
        ("event", |registry| {
            registry.register(kind("f"), add_one());
        }),
        ("in-place", |registry| {
            registry.register_in_place(kind("f"), |events, _, _| Ok(events.to_vec()));
        }),
        ("span", |registry| {
            registry.register_span(kind("f"), scale_span(2.0));
        }),
        ("cut", |registry| {
            registry.register_cut(kind("f"), |events, _, _| Ok(vec![false; events.len()]));
        }),
    ];

    for (name, register_other) in forms {
        // The screen filter comes first. The other form replaces it, thus the
        // screen filter does not run and the header size stays.
        let seen = TestArc::new(Mutex::new(Vec::new()));
        let mut registry = FilterRegistry::new();
        register_screen_spy(&mut registry, "f", size(40, 10), &seen);
        register_other(&mut registry);
        let rendered = registry.render(&one_clip_project(vec![all("f")])).unwrap();
        assert!(
            seen.lock().unwrap().is_empty(),
            "the {name} form did not replace the screen filter"
        );
        assert_eq!(
            (rendered.width, rendered.height),
            (100, 30),
            "the {name} form did not replace the screen filter"
        );

        // The screen filter comes last. It replaces the other form, thus it
        // runs once and its size is in the header.
        let seen = TestArc::new(Mutex::new(Vec::new()));
        let mut registry = FilterRegistry::new();
        register_other(&mut registry);
        register_screen_spy(&mut registry, "f", size(40, 10), &seen);
        let rendered = registry.render(&one_clip_project(vec![all("f")])).unwrap();
        assert_eq!(
            seen.lock().unwrap().len(),
            1,
            "the screen filter did not replace the {name} form"
        );
        assert_eq!(
            (rendered.width, rendered.height),
            (40, 10),
            "the screen filter did not replace the {name} form"
        );
    }
}

#[test]
fn a_screen_filter_that_adds_events_moves_no_chapter() {
    // The spy adds a mark at the end of its region, thus the count of times
    // before the filter is not the count after it.
    let (registry, _seen) = screen_spy(size(40, 10));
    let project = chapter_project(
        &[1.0, 2.0, 5.0, 8.0, 12.0],
        15.0,
        vec![marker(1, 4.0, "inside"), marker(2, 9.0, "late")],
        vec![all("crop")],
    );

    let rendered = registry.render(&project).unwrap();

    assert_close(&chapter_times(&rendered), &[4.0, 9.0]);
}

// Tests of the context of a span filter.

/// The contexts that a spy got: the events before its region and the size.
type SeenContexts = TestArc<Mutex<Vec<(Vec<Event>, TerminalSize, bool)>>>;

/// Registers a span filter under "look" that records each context that it
/// gets, as the events before its region, the size, and whether a screen
/// filter rewrote part of the region, and answers with the span that it got.
fn context_spy_registry() -> (FilterRegistry, SeenContexts) {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("look"), move |span, context, _| {
        captured.lock().unwrap().push((
            context.before.to_vec(),
            context.size,
            context.screen_rewritten,
        ));
        Ok(span)
    });
    (registry, seen)
}

#[test]
fn a_span_filter_on_a_range_gets_the_events_before_the_range_at_their_times() {
    let (registry, seen) = context_spy_registry();

    registry
        .run(events(&[0.5, 1.5, 2.5, 5.0]), &[range("look", 2.0, 3.0)])
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, events(&[0.5, 1.5]));
}

#[test]
fn a_span_filter_on_a_range_gets_the_events_after_the_range_at_their_times() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("look"), move |span, context, _| {
        captured.lock().unwrap().push(context.after.to_vec());
        Ok(span)
    });

    // The event at the end of the region is after the region.
    registry
        .run(events(&[0.5, 1.5, 2.0, 5.0]), &[range("look", 1.0, 2.0)])
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![events(&[2.0, 5.0])]);
}

#[test]
fn run_gives_a_span_filter_the_size_of_a_vt100() {
    let (registry, seen) = context_spy_registry();

    registry.run(events(&[1.0]), &[all("look")]).unwrap();

    assert_eq!(seen.lock().unwrap()[0].1, TerminalSize::VT100);
}

#[test]
fn render_gives_a_span_filter_the_padded_size_of_the_clips() {
    let (registry, seen) = context_spy_registry();
    let mut project = two_clip_project();
    // The clip "early" starts first, and "late" is wider. The terminal holds
    // the largest width and the largest height of the clips.
    let mut late = (*project.clips[0].source).clone();
    late.width = 132;
    late.height = 30;
    project.clips[0].source = Arc::new(late);
    let mut early = (*project.clips[1].source).clone();
    early.width = 120;
    early.height = 43;
    project.clips[1].source = Arc::new(early);
    project.filters.push(all("look"));

    registry.render(&project).unwrap();

    assert_eq!(
        seen.lock().unwrap()[0].1,
        TerminalSize {
            width: 132,
            height: 43
        }
    );
}

#[test]
fn the_size_warning_reads_the_clips_that_the_render_reads() {
    // The clips on the tracks have one size. The clip "wide" is on no track,
    // so the render does not pad the terminal to its size, and the warning
    // must not either. `EditProject::validate` refuses such a project.
    let mut project = two_clip_project();
    let mut wide = source("wide", &[], 1.0);
    wide.width = 200;
    wide.height = 60;
    project.clips.push(clip_of(3, wide, 0.0));

    assert_eq!(crate::splice::mixed_padded_size(&project), None);
}

/// One track: clip "a" of 80x24 plays from 0 s to 10 s, then clip "z" of
/// 200x60 starts at 10 s with no length. "z" is a recording whose duration is
/// 0, as Add Recording makes it. It plays nothing (rule 3 of `splice`).
fn a_clip_then_a_wider_clip_that_plays_nothing() -> EditProject {
    EditProject {
        clips: vec![
            clip_of(1, sized(texts("a", &[0.0], 10.0), 80, 24), 0.0),
            no_length_clip_of(2, sized(texts("z", &[], 0.0), 200, 60), 10.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2)],
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

#[test]
fn render_does_not_pad_the_terminal_to_a_clip_that_plays_nothing() {
    let rendered = FilterRegistry::new()
        .render(&a_clip_then_a_wider_clip_that_plays_nothing())
        .unwrap();

    // No part of "z" plays, so the terminal has the size of "a", and "a"
    // scrolls in the whole terminal, with no scroll region of 24 rows.
    assert_eq!((rendered.width, rendered.height), (80, 24));
    assert_eq!(timed_data(&rendered), vec![(0.0, "a0")]);
}

#[test]
fn the_size_warning_skips_a_clip_that_plays_nothing() {
    // The timeline gives "z" no size mark, and the render does not pad the
    // terminal to it, so the warning names no padded size.
    let project = a_clip_then_a_wider_clip_that_plays_nothing();

    assert_eq!(crate::splice::mixed_padded_size(&project), None);
}

#[test]
fn render_does_not_pad_the_terminal_to_a_clip_with_a_length_that_a_tie_cuts() {
    // Both clips have a length and start at 0 s. The tie goes to "b", the
    // clip later in track order, so "b" cuts "a" at its start and "a" plays
    // nothing (rules 2 and 3 of `splice`). Thus the size of "a" does not pad
    // the terminal, and "b" has all the rows, with no scroll region.
    let project = one_clip_per_track(vec![
        clip_of(1, sized(texts("a", &[0.0, 1.0], 3.0), 200, 60), 0.0),
        clip_of(2, sized(texts("b", &[0.0, 1.0], 2.0), 80, 24), 0.0),
    ]);

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!((rendered.width, rendered.height), (80, 24));
    assert_eq!(timed_data(&rendered), vec![(0.0, "b0"), (1.0, "b1")]);
    assert_eq!(crate::splice::mixed_padded_size(&project), None);
}

#[test]
fn render_takes_the_size_from_the_header_clip_when_no_clip_plays() {
    // No clip has a length. The header is the first clip in the play order
    // (rule 10 of `splice`), and the size comes from the same clip.
    let project = EditProject {
        clips: vec![
            no_length_clip_of(1, sized(texts("a", &[], 0.0), 80, 24), 0.0),
            no_length_clip_of(2, sized(texts("z", &[], 0.0), 200, 60), 0.0),
        ],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1), ClipId(2)],
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered.title, "a");
    assert_eq!((rendered.width, rendered.height), (80, 24));
    assert_eq!(crate::splice::mixed_padded_size(&project), None);
}

#[test]
fn a_span_filter_after_a_screen_filter_gets_the_size_that_the_screen_filter_gave() {
    let (mut registry, seen) = context_spy_registry();
    let screens = TestArc::new(Mutex::new(Vec::new()));
    register_screen_spy(&mut registry, "crop", size(40, 10), &screens);

    registry
        .render(&one_clip_project(vec![all("crop"), all("look")]))
        .unwrap();

    assert_eq!(seen.lock().unwrap()[0].1, size(40, 10));
}

// Tests of a screen filter under `FilterRegistry::run_on`.

/// Registers a screen filter `draw` that answers its events and one more
/// event at `relative`, and keeps the size.
fn screen_drawer(relative: f64) -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    registry.register_screen(kind("draw"), move |events, view, _| {
        let mut out = events.to_vec();
        out.push(ev(relative));
        Ok(Screen {
            events: out,
            size: view.size,
        })
    });
    registry
}

#[test]
fn run_on_gives_a_screen_filter_its_size_the_events_before_and_its_region() {
    let (registry, seen) = screen_spy(size(90, 20));

    let out = registry
        .run_on(
            events(&[0.5, 0.8, 1.5, 5.0]),
            &[range("crop", 1.0, 3.0)],
            size(90, 20),
        )
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        seen[0].0,
        RegionView {
            length: 2.0,
            open: false
        }
    );
    assert_eq!(seen[0].1, size(90, 20));
    assert_eq!(times(&seen[0].2), vec![0.5, 0.8]);
    // The event inside the region stays, and the mark of the spy lands on the
    // end of the region.
    assert_eq!(
        with_data(&out),
        vec![
            (0.5, "e0.5"),
            (0.8, "e0.8"),
            (1.5, "e1.5"),
            (3.0, "mark"),
            (5.0, "e5")
        ]
    );
}

#[test]
fn a_screen_filter_on_a_range_keeps_the_later_events_and_the_end_in_place() {
    let registry = screen_drawer(0.5);

    let out = registry
        .run_on(
            events(&[0.5, 1.5, 5.0]),
            &[range("draw", 1.0, 3.0)],
            size(100, 30),
        )
        .unwrap();

    assert_eq!(times(&out), vec![0.5, 1.5, 1.5, 5.0]);

    let rendered = registry
        .render(&one_clip_project(vec![range("draw", 1.0, 3.0)]))
        .unwrap();
    assert_eq!(rendered.duration, 10.0);
    assert_eq!(times(&rendered.events), vec![0.0, 1.5, 8.0]);
}

#[test]
fn a_screen_filter_may_answer_exactly_the_length_of_its_region() {
    let registry = screen_drawer(2.0);

    let out = registry
        .run_on(
            events(&[0.5, 5.0]),
            &[range("draw", 1.0, 3.0)],
            size(100, 30),
        )
        .unwrap();

    assert_eq!(times(&out), vec![0.5, 3.0, 5.0]);
}

#[test]
fn a_screen_mark_at_the_region_end_lands_on_the_end_when_the_sum_rounds_up() {
    // The length is 5.79 - 1.73, and that length plus 1.73 is
    // 5.790000000000001 in f64, one step after the end of the region.
    let (start, end) = std::hint::black_box((1.73, 5.79));
    let length = end - start;
    assert!(length + start > end);
    let registry = screen_drawer(length);
    let mark = format!("e{length}");

    let out = registry
        .run_on(
            events(&[0.0, start, end]),
            &[range("draw", start, end)],
            size(100, 30),
        )
        .unwrap();

    assert_eq!(
        with_data(&out),
        vec![
            (0.0, "e0"),
            (1.73, "e1.73"),
            (5.79, mark.as_str()),
            (5.79, "e5.79")
        ]
    );
}

#[test]
fn a_span_filter_after_a_screen_filter_that_rewrote_its_region_is_told_so() {
    let (mut registry, seen) = context_spy_registry();
    let screens = TestArc::new(Mutex::new(Vec::new()));
    register_screen_spy(&mut registry, "crop", size(80, 24), &screens);

    registry
        .render(&one_clip_project(vec![all("crop"), all("look")]))
        .unwrap();

    assert!(seen.lock().unwrap()[0].2);
}

#[test]
fn a_span_filter_after_a_screen_filter_that_changed_nothing_is_not_told_so() {
    let (mut registry, seen) = context_spy_registry();
    registry.register_screen(kind("same"), |events, view, _| {
        Ok(Screen {
            events: events.to_vec(),
            size: view.size,
        })
    });

    registry
        .render(&one_clip_project(vec![all("same"), all("look")]))
        .unwrap();

    assert!(!seen.lock().unwrap()[0].2);
}

#[test]
fn a_span_filter_with_no_screen_filter_before_it_is_not_told_so() {
    let (registry, seen) = context_spy_registry();

    registry
        .render(&one_clip_project(vec![all("look")]))
        .unwrap();

    assert!(!seen.lock().unwrap()[0].2);
}

/// A project of one clip that holds the events `items`, each a time, a type,
/// and data, with the filters `filters`.
fn typed_project(items: &[(f64, EventType, &str)], filters: Vec<AppliedFilter>) -> EditProject {
    let mut recording = source("typed", &[], 10.0);
    recording.events = items
        .iter()
        .map(|(time, event_type, data)| Event {
            time: *time,
            event_type: event_type.clone(),
            data: (*data).to_string(),
        })
        .collect();
    let mut project = EditProject::from_recording(Arc::new(recording)).unwrap();
    project.filters = filters;
    project
}

/// Registers a screen filter under "crop" that writes "c" in place of the data
/// of each output event of its region. It keeps the input events, the times,
/// and the size.
fn register_output_rewriter(registry: &mut FilterRegistry) {
    registry.register_screen(kind("crop"), |events, view, _| {
        let events = events
            .iter()
            .map(|event| match event.event_type {
                EventType::Output => Event {
                    data: "c".to_string(),
                    ..event.clone()
                },
                EventType::Input => event.clone(),
            })
            .collect();
        Ok(Screen {
            events,
            size: view.size,
        })
    });
}

/// The input events of `events` and then the output events, each in the order
/// that it had.
fn inputs_first(events: Vec<Event>) -> Vec<Event> {
    let (mut inputs, outputs): (Vec<Event>, Vec<Event>) = events
        .into_iter()
        .partition(|event| event.event_type == EventType::Input);
    inputs.extend(outputs);
    inputs
}

/// The events of the timeline after "crop" rewrote the output event at 1 s.
/// The input at 2 s holds "c" too, as an echo does.
const ECHOED: [(f64, EventType, &str); 3] = [
    (1.0, EventType::Output, "a"),
    (2.0, EventType::Input, "c"),
    (3.0, EventType::Output, "b"),
];

#[test]
fn a_span_filter_after_a_span_step_that_answered_its_inputs_first_is_told_so() {
    let (mut registry, seen) = context_spy_registry();
    register_output_rewriter(&mut registry);
    // The step keeps each event and its time, and lists the inputs first.
    registry.register_span(kind("inputs-first"), |span, _, _| {
        Ok(Span {
            knots: Vec::new(),
            events: inputs_first(span.events),
            length: span.length,
            marks: span.marks,
        })
    });

    registry
        .render(&typed_project(
            &ECHOED,
            vec![
                range("crop", 0.5, 1.5),
                all("inputs-first"),
                range("look", 0.0, 1.5),
            ],
        ))
        .unwrap();

    assert!(seen.lock().unwrap()[0].2);
}

#[test]
fn a_span_filter_after_an_event_step_that_answered_its_inputs_first_is_told_so() {
    let (mut registry, seen) = context_spy_registry();
    register_output_rewriter(&mut registry);
    registry.register(kind("inputs-first"), |events, _| {
        Ok(inputs_first(events.to_vec()))
    });

    registry
        .render(&typed_project(
            &ECHOED,
            vec![
                range("crop", 0.5, 1.5),
                all("inputs-first"),
                range("look", 0.0, 1.5),
            ],
        ))
        .unwrap();

    assert!(seen.lock().unwrap()[0].2);
}

#[test]
fn a_span_filter_after_a_step_that_reversed_its_outputs_is_told_so() {
    let (mut registry, seen) = context_spy_registry();
    register_output_rewriter(&mut registry);
    // The step keeps each event and its time, and lists them last to first.
    registry.register_span(kind("reverse"), |span, _, _| {
        let mut events = span.events;
        events.reverse();
        Ok(Span {
            knots: Vec::new(),
            events,
            length: span.length,
            marks: span.marks,
        })
    });

    registry
        .render(&typed_project(
            &[(1.0, EventType::Output, "a"), (3.0, EventType::Output, "b")],
            vec![
                range("crop", 0.5, 1.5),
                all("reverse"),
                range("look", 0.0, 1.5),
            ],
        ))
        .unwrap();

    assert!(seen.lock().unwrap()[0].2);
}

#[test]
fn a_span_filter_after_a_step_that_changed_only_data_is_told_only_of_the_rewritten_part() {
    let (mut registry, seen) = context_spy_registry();
    register_output_rewriter(&mut registry);
    // As a redaction does, the step changes the data of each event and keeps
    // its time, its type, and its index.
    registry.register_span(kind("mask"), |span, _, _| {
        let events = span
            .events
            .into_iter()
            .map(|event| Event {
                data: "*".to_string(),
                ..event
            })
            .collect();
        Ok(Span {
            knots: Vec::new(),
            events,
            length: span.length,
            marks: span.marks,
        })
    });

    registry
        .render(&typed_project(
            &[(1.0, EventType::Output, "a"), (3.0, EventType::Output, "b")],
            vec![
                range("crop", 0.5, 1.5),
                all("mask"),
                range("look", 0.0, 1.5),
                range("look", 2.5, 3.5),
            ],
        ))
        .unwrap();

    let seen = seen.lock().unwrap();
    assert!(seen[0].2, "the part of the crop stays at 1 s");
    assert!(!seen[1].2, "the part of the crop does not cover 3 s");
}

// Tests of the moves of the rewritten parts.

fn moved_parts(parts: &[(f64, f64)], step: &TimeStep<'_>) -> Vec<(f64, f64)> {
    let mut rewritten = RewrittenParts(parts.to_vec());
    rewritten.move_through(step);
    rewritten.0
}

/// The events that a step got when it changes only their times: each event of
/// `answer` at its time before the step, `old_times` relative to `start`.
fn retimed(answer: &[Event], start: f64, old_times: &[f64]) -> Vec<Event> {
    answer
        .iter()
        .zip(old_times)
        .map(|(event, &old)| Event {
            time: old - start,
            ..event.clone()
        })
        .collect()
}

#[test]
fn a_part_before_a_step_stays() {
    let answer = [ev(1.0), ev(3.0)];
    let old_times = [6.0, 8.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: 3.0,
        old_times: &old_times,
        old: &retimed(&answer, 5.0, &old_times),
        answer: &answer,
        answered_end: 8.0,
    };
    assert_eq!(moved_parts(&[(1.0, 2.0)], &step), vec![(1.0, 2.0)]);
}

#[test]
fn a_part_that_ends_at_the_start_of_a_step_goes_through_the_step() {
    let answer = [ev(1.0), ev(3.0)];
    let old_times = [5.0, 7.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: 1.0,
        old_times: &old_times,
        old: &retimed(&answer, 5.0, &old_times),
        answer: &answer,
        answered_end: 11.0,
    };
    assert_eq!(moved_parts(&[(1.0, 5.0)], &step), vec![(1.0, 6.0)]);
}

#[test]
fn a_part_after_a_step_moves_by_the_shift() {
    let answer = [ev(1.0)];
    let old_times = [6.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: 3.0,
        old_times: &old_times,
        old: &retimed(&answer, 5.0, &old_times),
        answer: &answer,
        answered_end: 9.0,
    };
    assert_eq!(moved_parts(&[(12.0, 14.0)], &step), vec![(15.0, 17.0)]);
    assert_eq!(moved_parts(&[(10.0, 14.0)], &step), vec![(13.0, 17.0)]);
}

#[test]
fn a_part_inside_a_paired_step_goes_to_the_new_times_of_its_events() {
    let answer = [ev(2.5), ev(5.0), ev(7.5), ev(10.0), ev(15.0)];
    let old_times = [5.0, 10.0, 15.0, 20.0, 30.0];
    let step = TimeStep {
        start: 0.0,
        region_end: f64::INFINITY,
        shift: -20.0,
        old_times: &old_times,
        old: &retimed(&answer, 0.0, &old_times),
        answer: &answer,
        answered_end: 20.0,
    };
    assert_eq!(moved_parts(&[(10.0, 20.0)], &step), vec![(5.0, 10.0)]);
}

#[test]
fn a_part_over_the_start_of_a_step_keeps_its_piece_before_the_step() {
    let answer = [ev(0.5), ev(1.5), ev(2.0)];
    let old_times = [6.0, 8.0, 9.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: -2.5,
        old_times: &old_times,
        old: &retimed(&answer, 5.0, &old_times),
        answer: &answer,
        answered_end: 7.5,
    };
    assert_eq!(moved_parts(&[(2.0, 8.0)], &step), vec![(2.0, 6.5)]);
}

#[test]
fn a_part_over_the_end_of_a_step_keeps_its_piece_after_the_step() {
    let answer = [ev(0.5), ev(1.5), ev(2.0)];
    let old_times = [6.0, 8.0, 9.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: -2.5,
        old_times: &old_times,
        old: &retimed(&answer, 5.0, &old_times),
        answer: &answer,
        answered_end: 7.5,
    };
    assert_eq!(moved_parts(&[(8.0, 14.0)], &step), vec![(6.5, 11.5)]);
}

#[test]
fn a_part_inside_a_step_that_changes_the_count_covers_the_whole_answer() {
    let answer = [ev(0.5)];
    let old_times = [6.0, 7.0, 8.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: -2.0,
        old_times: &old_times,
        old: &events(&old_times.map(|time| time - 5.0)),
        answer: &answer,
        answered_end: 8.0,
    };
    assert_eq!(moved_parts(&[(6.0, 8.0)], &step), vec![(5.0, 8.0)]);
}

#[test]
fn a_part_over_the_end_of_a_step_that_changes_the_count_covers_the_answer_and_the_rest() {
    let answer = [ev(0.5)];
    let old_times = [6.0, 7.0, 8.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: -2.0,
        old_times: &old_times,
        old: &events(&old_times.map(|time| time - 5.0)),
        answer: &answer,
        answered_end: 8.0,
    };
    assert_eq!(moved_parts(&[(8.0, 14.0)], &step), vec![(5.0, 12.0)]);
}

#[test]
fn a_part_inside_a_step_that_keeps_the_count_in_a_new_order_covers_the_whole_answer() {
    let old_times = [6.0, 8.0];
    let old = events(&old_times.map(|time| time - 5.0));
    // The step answers the two events of its region in reverse order, at twice the speed.
    let answer = [
        Event {
            time: 0.5,
            ..old[1].clone()
        },
        Event {
            time: 1.5,
            ..old[0].clone()
        },
    ];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: -2.5,
        old_times: &old_times,
        old: &old,
        answer: &answer,
        answered_end: 7.5,
    };
    assert_eq!(moved_parts(&[(6.0, 7.0)], &step), vec![(5.0, 7.5)]);
}

#[test]
fn a_part_with_no_event_left_in_a_paired_step_drops() {
    let answer = [ev(0.1), ev(1.0)];
    let old_times = [5.5, 8.0];
    let step = TimeStep {
        start: 5.0,
        region_end: 10.0,
        shift: 0.0,
        old_times: &old_times,
        old: &retimed(&answer, 5.0, &old_times),
        answer: &answer,
        answered_end: 10.0,
    };
    assert_eq!(moved_parts(&[(6.0, 7.0)], &step), Vec::<(f64, f64)>::new());
}

// Tests of the cut form.

#[test]
fn a_cut_filter_that_marks_another_count_of_events_fails_the_render() {
    for count in [2_usize, 4] {
        let mut registry = FilterRegistry::new();
        registry.register_cut(kind("short"), move |_, _, _| Ok(vec![false; count]));

        let result = registry.run(events(&[1.0, 2.0, 3.0]), &[all("short")]);

        match result {
            Err(NleError::RenderError(message)) => {
                let expected = format!(
                    "filter \"short\" answered {count} marks for the 3 events of its region"
                );
                assert!(message.contains(&expected), "count {count}: {message}");
            }
            other => panic!("count {count}: expected a RenderError, got {other:?}"),
        }
    }
}

#[test]
fn a_cut_filter_that_answers_an_error_fails_the_render_with_its_message() {
    let mut registry = FilterRegistry::new();
    registry.register_cut(kind("cut"), |_, _, _| Err("no screen".to_string()));

    let result = registry.run(events(&[1.0]), &[all("cut")]);

    match result {
        Err(NleError::RenderError(message)) => {
            assert!(
                message.contains("filter \"cut\" failed: no screen"),
                "{message}"
            );
        }
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn a_cut_filter_gets_the_size_of_a_vt100_from_run_and_the_size_of_a_screen_filter_from_render() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_cut(kind("cut"), move |events, context, _| {
        captured.lock().unwrap().push(context.size);
        Ok(vec![false; events.len()])
    });
    let screens = TestArc::new(Mutex::new(Vec::new()));
    register_screen_spy(&mut registry, "crop", size(40, 10), &screens);

    registry.run(events(&[1.0]), &[all("cut")]).unwrap();
    registry
        .render(&one_clip_project(vec![all("crop"), all("cut")]))
        .unwrap();

    assert_eq!(
        *seen.lock().unwrap(),
        vec![TerminalSize::VT100, size(40, 10)]
    );
}

// Tests of the annotations in the render.

use crate::annotation::{
    Annotation, AnnotationContent, AnnotationId, AnnotationMarker, AnnotationPreset,
    AnnotationShape, AnnotationTransition, Highlight,
};

fn note(id: u64, start: f64, duration: f64, text: &str) -> AnnotationMarker {
    AnnotationMarker {
        id: AnnotationId(id),
        start: Seconds::new(start).unwrap(),
        duration: Seconds::new(duration).unwrap(),
        content: AnnotationPreset::CalloutBox.content(text.to_string()),
    }
}

/// The project of `one_clip_project`: events at 0 and 8, and 10 s long.
fn annotated_project(
    annotations: Vec<AnnotationMarker>,
    filters: Vec<AppliedFilter>,
) -> EditProject {
    let mut project = one_clip_project(filters);
    project.annotations = annotations;
    project
}

fn annotation_spans(recording: &Recording) -> Vec<(String, f64, f64)> {
    recording
        .annotations
        .iter()
        .map(|a| (a.content.text().text.clone(), a.start, a.duration))
        .collect()
}

#[test]
fn with_no_filter_the_rendered_annotations_equal_the_source_annotations() {
    // 0.1 + 0.2 - 0.1 is not 0.2 in floats, so the duration must come back
    // from the marker, not from a subtraction.
    let mut recording = source("noted", &[0.0, 1.0, 2.0], 3.0);
    recording.annotations = vec![Annotation {
        start: 0.1,
        duration: 0.2,
        content: AnnotationPreset::SubtitleBar.content("日本語 🎉".to_string()),
    }];
    let project = EditProject::from_recording(Arc::new(recording.clone())).unwrap();

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered, recording);
}

#[test]
fn a_time_dilation_at_speed_two_halves_the_start_and_the_duration() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("fast"), scale_span(0.5));
    let project = annotated_project(vec![note(1, 2.0, 4.0, "a")], vec![all("fast")]);

    let rendered = registry.render(&project).unwrap();

    assert_eq!(annotation_spans(&rendered), [("a".to_string(), 1.0, 2.0)]);
}

#[test]
fn a_time_dilation_moves_a_highlight_and_keeps_its_region() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("fast"), scale_span(0.5));
    let content = AnnotationContent {
        shape: AnnotationShape::Highlight {
            highlight: Highlight::Rows {
                first_row: 5,
                last_row: 10,
            },
        },
        transition: AnnotationTransition::Instant,
    };
    let marker = AnnotationMarker {
        content: content.clone(),
        ..note(1, 2.0, 4.0, "")
    };
    let project = annotated_project(vec![marker], vec![all("fast")]);

    let rendered = registry.render(&project).unwrap();

    let expected = Annotation {
        start: 1.0,
        duration: 2.0,
        content,
    };
    assert_eq!(rendered.annotations, [expected]);
}

#[test]
fn an_annotation_after_the_end_is_dropped_and_one_that_crosses_the_end_stops_at_it() {
    let project = annotated_project(
        vec![
            note(1, 11.0, 1.0, "after"),
            note(2, 8.0, 5.0, "crosses"),
            note(3, 10.0, 1.0, "at the end"),
        ],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(
        annotation_spans(&rendered),
        [("crosses".to_string(), 8.0, 2.0)]
    );
}

#[test]
fn an_annotation_inside_a_cut_is_dropped() {
    // The cut removes the events 1, 2, and 3 and the time that they take, so
    // the annotation between the events 1 and 2 has no time left.
    let mut registry = FilterRegistry::new();
    registry.register_cut(kind("cut"), |events, _, _| Ok(vec![true; events.len()]));
    let mut project =
        EditProject::from_recording(Arc::new(source("cut", &[0.0, 1.0, 2.0, 3.0, 8.0], 10.0)))
            .unwrap();
    project.filters = vec![range("cut", 1.0, 4.0)];
    project.annotations = vec![note(1, 1.2, 0.6, "gone"), note(2, 6.0, 1.0, "stays")];

    let rendered = registry.render(&project).unwrap();

    let texts: Vec<&str> = rendered
        .annotations
        .iter()
        .map(|a| a.content.text().text.as_str())
        .collect();
    assert_eq!(texts, ["stays"]);
}

#[test]
fn two_annotations_with_one_start_keep_their_id_order() {
    let project = annotated_project(
        vec![
            note(5, 1.0, 1.0, "five"),
            note(2, 1.0, 1.0, "two"),
            note(3, 0.5, 1.0, "first"),
        ],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    let texts: Vec<&str> = rendered
        .annotations
        .iter()
        .map(|a| a.content.text().text.as_str())
        .collect();
    assert_eq!(texts, ["first", "two", "five"]);
}

#[test]
fn a_chapter_and_an_annotation_in_one_render_each_get_their_own_moved_time() {
    // The render moves the chapter times and the annotation times in one list,
    // the chapters first. Each kind must read its own part of that list.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("fast"), scale_span(0.5));
    let mut project = annotated_project(vec![note(1, 6.0, 2.0, "note")], vec![all("fast")]);
    project.chapters = vec![marker(1, 4.0, "chapter")];

    let rendered = registry.render(&project).unwrap();

    assert_eq!(
        rendered.chapters,
        vec![Chapter {
            time: 2.0,
            label: "chapter".to_string()
        }]
    );
    assert_eq!(
        annotation_spans(&rendered),
        [("note".to_string(), 3.0, 1.0)]
    );
}

// Tests of the zooms in the render.

use crate::zoom::{Zoom, ZoomContent, ZoomId, ZoomMarker, ZoomRegion};

/// What a zoom of the tests shows. The level tells the zooms apart.
fn zoom_content(level: f64) -> ZoomContent {
    ZoomContent {
        level,
        region: ZoomRegion {
            first_row: 5,
            last_row: 10,
            first_column: 0,
            last_column: 39,
        },
        transition_duration: Seconds::new(0.5).unwrap(),
    }
}

fn zoom_marker(id: u64, start: f64, duration: f64, level: f64) -> ZoomMarker {
    ZoomMarker {
        id: ZoomId(id),
        start: Seconds::new(start).unwrap(),
        duration: Seconds::new(duration).unwrap(),
        content: zoom_content(level),
    }
}

fn rendered_zoom(start: f64, duration: f64, level: f64) -> Zoom {
    Zoom {
        start,
        duration,
        content: zoom_content(level),
    }
}

/// The project of `one_clip_project`: events at 0 and 8, and 10 s long.
fn zoomed_project(zooms: Vec<ZoomMarker>, filters: Vec<AppliedFilter>) -> EditProject {
    let mut project = one_clip_project(filters);
    project.zooms = zooms;
    project
}

#[test]
fn with_no_filter_the_rendered_zooms_equal_the_source_zooms() {
    // The duration must come back from the marker, as for an annotation:
    // 0.1 + 0.2 - 0.1 is not 0.2 in floats.
    let mut recording = source("zoomed", &[0.0, 1.0, 2.0], 3.0);
    recording.zooms = vec![rendered_zoom(0.1, 0.2, 2.0)];
    let project = EditProject::from_recording(Arc::new(recording.clone())).unwrap();

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered, recording);
}

#[test]
fn a_time_dilation_moves_a_zoom_and_keeps_its_region_and_its_transition() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("fast"), scale_span(0.5));
    let project = zoomed_project(vec![zoom_marker(1, 2.0, 4.0, 2.0)], vec![all("fast")]);

    let rendered = registry.render(&project).unwrap();

    assert_eq!(rendered.zooms, [rendered_zoom(1.0, 2.0, 2.0)]);
}

#[test]
fn a_zoom_after_the_end_is_dropped_and_one_that_crosses_the_end_stops_at_it() {
    let project = zoomed_project(
        vec![
            zoom_marker(1, 11.0, 1.0, 2.0),
            zoom_marker(2, 8.0, 5.0, 3.0),
            zoom_marker(3, 10.0, 1.0, 4.0),
        ],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    assert_eq!(rendered.zooms, [rendered_zoom(8.0, 2.0, 3.0)]);
}

#[test]
fn a_zoom_inside_a_cut_is_dropped() {
    let mut registry = FilterRegistry::new();
    registry.register_cut(kind("cut"), |events, _, _| Ok(vec![true; events.len()]));
    let mut project =
        EditProject::from_recording(Arc::new(source("cut", &[0.0, 1.0, 2.0, 3.0, 8.0], 10.0)))
            .unwrap();
    project.filters = vec![range("cut", 1.0, 4.0)];
    project.zooms = vec![zoom_marker(1, 1.2, 0.6, 2.0), zoom_marker(2, 6.0, 1.0, 3.0)];

    let rendered = registry.render(&project).unwrap();

    let levels: Vec<f64> = rendered.zooms.iter().map(|z| z.content.level).collect();
    assert_eq!(levels, [3.0]);
}

#[test]
fn two_zooms_with_one_start_keep_their_id_order() {
    let project = zoomed_project(
        vec![
            zoom_marker(5, 1.0, 1.0, 5.0),
            zoom_marker(2, 1.0, 1.0, 2.0),
            zoom_marker(3, 0.5, 1.0, 3.0),
        ],
        Vec::new(),
    );

    let rendered = FilterRegistry::new().render(&project).unwrap();

    let levels: Vec<f64> = rendered.zooms.iter().map(|z| z.content.level).collect();
    assert_eq!(levels, [3.0, 2.0, 5.0]);
}

#[test]
fn a_chapter_an_annotation_and_a_zoom_in_one_render_each_get_their_own_moved_time() {
    // The render moves all of the times in one list: the chapters, then the
    // annotations, then the zooms. Each kind must read its own part of it.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("fast"), scale_span(0.5));
    let mut project = zoomed_project(
        vec![zoom_marker(1, 1.0, 5.0, 2.0), zoom_marker(2, 7.0, 1.0, 3.0)],
        vec![all("fast")],
    );
    project.chapters = vec![marker(1, 4.0, "chapter")];
    project.annotations = vec![note(1, 6.0, 2.0, "note")];

    let rendered = registry.render(&project).unwrap();

    let chapter_times: Vec<f64> = rendered.chapters.iter().map(|c| c.time).collect();
    assert_eq!(chapter_times, [2.0]);
    assert_eq!(
        annotation_spans(&rendered),
        [("note".to_string(), 3.0, 1.0)]
    );
    assert_eq!(
        rendered.zooms,
        [rendered_zoom(0.5, 2.5, 2.0), rendered_zoom(3.5, 0.5, 3.0)]
    );
}

/// Registers a cut filter under "drop-inputs" that removes each input event of
/// its region.
fn register_input_cut(registry: &mut FilterRegistry) {
    registry.register_cut(kind("drop-inputs"), |events, _, _| {
        Ok(events
            .iter()
            .map(|event| event.event_type == EventType::Input)
            .collect())
    });
}

/// The events of a timeline where "crop" rewrites the output at 5 s and
/// "drop-inputs" removes the input at 1 s.
const TYPED_THEN_OUTPUT: [(f64, EventType, &str); 3] = [
    (1.0, EventType::Input, "x"),
    (5.0, EventType::Output, "a"),
    (8.0, EventType::Output, "b"),
];

#[test]
fn a_span_filter_after_a_cut_before_a_rewritten_part_finds_the_part_at_its_new_time() {
    let (mut registry, seen) = context_spy_registry();
    register_output_rewriter(&mut registry);
    register_input_cut(&mut registry);

    // The cut of the input at 1 s takes 2 s, so the output at 5 s moves to 3 s.
    registry
        .render(&typed_project(
            &TYPED_THEN_OUTPUT,
            vec![
                range("crop", 4.5, 5.5),
                range("drop-inputs", 0.0, 3.0),
                range("look", 2.8, 3.2),
                range("look", 4.8, 5.2),
            ],
        ))
        .unwrap();

    let seen = seen.lock().unwrap();
    assert!(seen[0].2, "the rewritten output is at 3 s after the cut");
    assert!(!seen[1].2, "no rewritten output stays at 5 s after the cut");
}

#[test]
fn a_span_filter_after_a_cut_over_a_rewritten_part_is_told_so() {
    let (mut registry, seen) = context_spy_registry();
    register_output_rewriter(&mut registry);
    register_input_cut(&mut registry);

    // The cut of the input at 1 s takes 4 s, so the output at 5 s moves to 1 s.
    registry
        .render(&typed_project(
            &TYPED_THEN_OUTPUT,
            vec![
                range("crop", 4.5, 5.5),
                all("drop-inputs"),
                range("look", 0.5, 1.5),
            ],
        ))
        .unwrap();

    assert!(seen.lock().unwrap()[0].2);
}

#[test]
fn a_cut_filter_is_told_only_of_a_region_that_a_screen_filter_rewrote() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    register_output_rewriter(&mut registry);
    // The cut records what it is told and removes nothing.
    registry.register_cut(kind("cut"), move |events, context, _| {
        captured.lock().unwrap().push(context.screen_rewritten);
        Ok(vec![false; events.len()])
    });

    registry
        .render(&typed_project(
            &TYPED_THEN_OUTPUT,
            vec![
                range("crop", 4.5, 5.5),
                range("cut", 4.8, 5.2),
                range("cut", 7.5, 8.5),
            ],
        ))
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![true, false]);
}

// Tests of the time map of a render.

/// A span filter that keeps its events, makes its region `change` seconds
/// longer, and answers `knots`.
fn knotted(
    knots: &'static [(f64, f64)],
    change: f64,
) -> impl Fn(Span, SpanContext<'_>, &FilterOptions) -> Result<Span, String> + Send + Sync {
    move |span, _, _| {
        Ok(Span {
            length: span.length + change,
            knots: knots
                .iter()
                .map(|&(before, after)| Knot::new(before, after))
                .collect(),
            ..span
        })
    }
}

/// The time map of the render of `project` through `registry`.
fn time_map_of(registry: &FilterRegistry, project: &EditProject) -> TimeMap {
    registry.render_with_marks(project).unwrap().time_map
}

/// Assert that the render of `project` fails with a render error that holds
/// each of `parts`.
fn assert_render_fails_with(registry: &FilterRegistry, project: &EditProject, parts: &[&str]) {
    match registry.render_with_marks(project) {
        Err(NleError::RenderError(message)) => {
            for part in parts {
                assert!(message.contains(part), "{message:?} lacks {part:?}");
            }
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

#[test]
fn a_render_with_no_filter_has_a_time_map_that_gives_each_time_as_it_gets_it() {
    let map = time_map_of(&FilterRegistry::new(), &one_clip_project(Vec::new()));

    assert!(map.knots().is_empty(), "{map:?}");
    for time in [0.0, 0.3, 8.0, 10.0] {
        assert_eq!(map.project_to_rendered(time).to_bits(), time.to_bits());
        assert_eq!(map.rendered_to_project(time).to_bits(), time.to_bits());
    }
}

#[test]
fn filters_that_change_no_time_give_a_time_map_with_no_knot() {
    let mut registry = FilterRegistry::new();
    registry.register_in_place(kind("same in place"), |events, _, _| Ok(events.to_vec()));
    registry.register_span(kind("same span"), |span, _, _| Ok(span));

    let map = time_map_of(
        &registry,
        &one_clip_project(vec![
            range("same in place", 1.0, 3.0),
            range("same span", 2.5, 7.25),
            all("same span"),
        ]),
    );

    assert!(map.knots().is_empty(), "{map:?}");
}

/// The end of each of the stages of `rendered`, in order.
fn stage_ends(rendered: &Rendered) -> Vec<f64> {
    rendered.stages.iter().map(|stage| stage.end).collect()
}

#[test]
fn a_render_gives_the_timeline_that_each_filter_gets_and_the_one_after_the_last() {
    // The first filter makes 2 s to 6 s two times faster. The second one
    // cuts the stretch from 1 s to 3 s of its own timeline.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), knotted(&[], -2.0));
    registry.register_span(kind("cut"), knotted(&[(1.0, 1.0), (3.0, 1.0)], -2.0));
    let project = one_clip_project(vec![range("halve", 2.0, 6.0), all("cut")]);

    let rendered = registry.render_with_marks(&project).unwrap();

    assert_eq!(stage_ends(&rendered), vec![10.0, 8.0, 6.0]);
    let [first, second, last] = &rendered.stages[..] else {
        panic!("three stages expected: {:?}", rendered.stages);
    };
    // The first filter gets the timeline of the project.
    first.time_map.assert_to_rendered(&[(4.0, 4.0), (8.0, 8.0)]);
    // The second filter gets the timeline after the first one.
    second
        .time_map
        .assert_to_rendered(&[(1.0, 1.0), (4.0, 3.0), (8.0, 6.0)]);
    second
        .time_map
        .assert_to_project(&[(1.0, 1.0), (3.0, 4.0), (6.0, 8.0)]);
    // The last stage is the timeline of the recording.
    assert_eq!(*last.time_map, rendered.time_map);
    assert_eq!(last.end, rendered.recording.duration);
}

#[test]
fn a_render_with_no_filter_has_one_stage() {
    let rendered = FilterRegistry::new()
        .render_with_marks(&one_clip_project(Vec::new()))
        .unwrap();

    assert_eq!(stage_ends(&rendered), vec![10.0]);
}

#[test]
fn two_stages_share_one_time_map_when_the_filter_between_them_changes_no_time() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), knotted(&[], -2.0));
    registry.register_in_place(kind("same in place"), |events, _, _| Ok(events.to_vec()));
    // A redaction is a span filter that changes no time.
    registry.register_span(kind("same span"), knotted(&[], 0.0));

    let rendered = registry
        .render_with_marks(&one_clip_project(vec![
            range("halve", 2.0, 6.0),
            all("same in place"),
            all("same span"),
        ]))
        .unwrap();

    let [_, halved, after_in_place, after_span] = &rendered.stages[..] else {
        panic!("four stages expected: {:?}", rendered.stages);
    };
    assert!(Arc::ptr_eq(&halved.time_map, &after_in_place.time_map));
    assert!(Arc::ptr_eq(&halved.time_map, &after_span.time_map));
}

#[test]
fn a_span_filter_gets_no_knot() {
    let seen = TestArc::new(Mutex::new(Vec::new()));
    let captured = TestArc::clone(&seen);
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("cut"), knotted(&[(1.0, 1.0), (3.0, 1.0)], -2.0));
    registry.register_span(kind("spy"), move |span, _, _| {
        captured.lock().unwrap().push(span.knots.len());
        Ok(span)
    });

    registry
        .render(&one_clip_project(vec![range("cut", 2.0, 6.0), all("spy")]))
        .unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![0]);
}

#[test]
fn the_knots_of_a_span_filter_go_onto_the_timeline_from_the_start_of_its_region() {
    // The filter cuts the stretch from 1 s to 3 s of its region, which starts
    // at 2 s: the stretch from 3 s to 5 s of the timeline.
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("cut"), knotted(&[(1.0, 1.0), (3.0, 1.0)], -2.0));
    let project = one_clip_project(vec![range("cut", 2.0, 6.0)]);

    let rendered = registry.render_with_marks(&project).unwrap();
    let map = rendered.time_map;

    // Before the region, inside it, in the cut, and after the region. The
    // event at 8 s moves to 6 s.
    map.assert_to_rendered(&[
        (1.0, 1.0),
        (2.5, 2.5),
        (3.0, 3.0),
        (4.0, 3.0),
        (5.5, 3.5),
        (8.0, 6.0),
    ]);
    assert_eq!(times(&rendered.recording.events), vec![0.0, 6.0]);
    map.assert_to_project(&[(1.0, 1.0), (3.0, 3.0), (3.5, 5.5), (6.0, 8.0)]);
    // The end of the timeline moves as a time after the region does.
    map.assert_to_rendered(&[(10.0, rendered.recording.duration)]);
}

#[test]
fn a_span_filter_that_answers_no_knot_scales_its_region_from_its_start() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), knotted(&[], -2.0));

    let map = time_map_of(&registry, &one_clip_project(vec![range("halve", 2.0, 6.0)]));

    map.assert_to_rendered(&[(1.0, 1.0), (2.0, 2.0), (4.0, 3.0), (6.0, 4.0), (8.0, 6.0)]);
    map.assert_to_project(&[(3.0, 4.0), (6.0, 8.0)]);
}

#[test]
fn a_knot_outside_its_region_is_held_at_the_edge_of_the_region() {
    // The region is 4 s long and keeps its length. The first knot goes to 0
    // and the last one goes to the end of the region, from 4 s to 4 s.
    let mut registry = FilterRegistry::new();
    registry.register_span(
        kind("wide"),
        knotted(&[(-1.0, -1.0), (2.0, 1.0), (9.0, 9.0)], 0.0),
    );

    let map = time_map_of(&registry, &one_clip_project(vec![range("wide", 2.0, 6.0)]));

    map.assert_to_rendered(&[(1.0, 1.0), (3.0, 2.5), (4.0, 3.0), (5.0, 4.5), (8.0, 8.0)]);
}

#[test]
fn a_knot_that_is_not_finite_fails_the_render_and_names_the_kind() {
    for bad in [f64::NAN, f64::INFINITY] {
        let mut registry = FilterRegistry::new();
        let knots: &'static [(f64, f64)] = if bad.is_nan() {
            &[(1.0, f64::NAN)]
        } else {
            &[(f64::INFINITY, 1.0)]
        };
        registry.register_span(kind("wild"), knotted(knots, 0.0));

        assert_render_fails_with(
            &registry,
            &one_clip_project(vec![range("wild", 2.0, 6.0)]),
            &["\"wild\"", "not finite"],
        );
    }
}

#[test]
fn knots_out_of_order_fail_the_render_and_name_the_kind() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("back"), knotted(&[(2.0, 2.0), (1.0, 3.0)], 0.0));

    assert_render_fails_with(
        &registry,
        &one_clip_project(vec![range("back", 2.0, 6.0)]),
        &["\"back\"", "comes before"],
    );
}

/// A project of one clip with an event at each whole second from 0 s to 9 s,
/// and a duration of 10 s. The data of each event names its time.
fn ten_event_project(filters: Vec<AppliedFilter>) -> EditProject {
    let times: Vec<f64> = (0..10).map(f64::from).collect();
    let mut project = EditProject::from_recording(Arc::new(source("ten", &times, 10.0))).unwrap();
    project.filters = filters;
    project
}

#[test]
fn a_cut_filter_maps_a_time_inside_a_removed_stretch_to_the_start_of_the_cut() {
    // The cut on 0.5 s to 3.5 s removes the events at 1 s and 2 s. The removed
    // stretch is from 1 s to the next kept event, at 3 s.
    let mut registry = FilterRegistry::new();
    registry.register_cut(kind("cut"), |events, _, _| {
        Ok(events
            .iter()
            .map(|e| e.data == "e1" || e.data == "e2")
            .collect())
    });

    let rendered = registry
        .render_with_marks(&ten_event_project(vec![range("cut", 0.5, 3.5)]))
        .unwrap();
    let map = rendered.time_map;

    map.assert_to_rendered(&[
        (0.25, 0.25),
        (0.75, 0.75),
        (1.0, 1.0),
        (2.0, 1.0),
        (3.0, 1.0),
        (3.25, 1.25),
        (4.0, 2.0),
    ]);
    assert_eq!(times(&rendered.recording.events)[..3], [0.0, 1.0, 2.0]);
    map.assert_to_project(&[(0.75, 0.75), (1.0, 1.0), (1.25, 3.25), (2.0, 4.0)]);
}

#[test]
fn an_event_filter_maps_time_as_it_moves_a_chapter() {
    let mut registry = FilterRegistry::new();
    registry.register(kind("halve"), mapper(|t| t / 2.0));

    let rendered = registry
        .render_with_marks(&one_clip_project(vec![all("halve")]))
        .unwrap();

    // The events at 0 s and 8 s go to 0 s and 4 s, and a time after the last
    // event keeps its gap to it.
    rendered
        .time_map
        .assert_to_rendered(&[(2.0, 1.0), (8.0, 4.0), (9.0, 5.0)]);
    rendered
        .time_map
        .assert_to_rendered(&[(10.0, rendered.recording.duration)]);
}

#[test]
fn an_in_place_filter_between_two_steps_that_change_time_adds_nothing() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), knotted(&[], -2.0));
    registry.register_in_place(kind("same"), |events, _, _| Ok(events.to_vec()));

    let alone = time_map_of(&registry, &one_clip_project(vec![range("halve", 2.0, 6.0)]));
    let with = time_map_of(
        &registry,
        &one_clip_project(vec![range("halve", 2.0, 6.0), all("same")]),
    );

    assert_eq!(alone, with);
}

/// A span filter that halves the times of its events and its length. It gives
/// no knot, so the pipeline scales its region from its start.
fn halve_span(
) -> impl Fn(Span, SpanContext<'_>, &FilterOptions) -> Result<Span, String> + Send + Sync {
    |span, _, _| {
        Ok(Span {
            events: span
                .events
                .into_iter()
                .map(|e| Event {
                    time: e.time / 2.0,
                    ..e
                })
                .collect(),
            length: span.length / 2.0,
            ..span
        })
    }
}

#[test]
fn the_steps_of_a_render_compose_and_the_map_agrees_with_the_rendered_events() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), halve_span());
    registry.register_cut(kind("cut"), |events, _, _| {
        Ok(events
            .iter()
            .map(|e| e.data == "e7" || e.data == "e8")
            .collect())
    });
    registry.register(kind("later"), mapper(|t| t + 0.5));
    let project = ten_event_project(vec![
        range("halve", 2.0, 6.0),
        all("cut"),
        range("later", 3.0, 4.5),
    ]);

    let rendered = registry.render_with_marks(&project).unwrap();

    // Each kept event goes where the map puts its time in the project.
    let kept: Vec<&Event> = rendered.recording.events.iter().collect();
    assert_eq!(kept.len(), 8);
    for event in kept {
        let project_time: f64 = event.data.trim_start_matches('e').parse().unwrap();
        let mapped = rendered.time_map.project_to_rendered(project_time);
        assert!(
            (mapped - event.time).abs() <= time_map::SAME_TIME,
            "{}: the map gives {mapped}, the render gives {}",
            event.data,
            event.time
        );
        // The cut removes the stretch from 7 s to 9 s, so the time of `e9`
        // gives back the start of that stretch. Each other time is where the
        // map is one to one.
        let back = rendered.time_map.rendered_to_project(event.time);
        let expected = if event.data == "e9" {
            7.0
        } else {
            project_time
        };
        assert!(
            (back - expected).abs() <= time_map::SAME_TIME,
            "{}: the map gives back {back}, not {expected}",
            event.data
        );
    }
    rendered
        .time_map
        .assert_to_rendered(&[(10.0, rendered.recording.duration)]);
}

#[test]
fn each_filter_is_fitted_on_the_stage_that_the_fitted_filters_before_it_give() {
    let mut registry = FilterRegistry::new();
    registry.register_span(kind("halve"), knotted(&[], -2.0));
    registry.register_span(kind("same"), knotted(&[], 0.0));
    let project = one_clip_project(vec![all("same"), all("same")]);
    let mut ends = Vec::new();

    let fitted = registry
        .fit_filters(&project, |index, applied, stage| {
            ends.push(stage.end);
            if index == 0 {
                all("halve")
            } else {
                applied.clone()
            }
        })
        .unwrap();

    assert_eq!(fitted, vec![all("halve"), all("same")]);
    assert_eq!(ends, vec![10.0, 8.0]);
}
