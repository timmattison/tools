//! Tests for the rules of the edit project.

use crate::error::NleError;
use crate::preview::PreviewTheme;
use crate::types::{AppliedAnalyzer, AppliedRenderer, Fade, FadeTarget, Seconds, Transition};

#[test]
fn seconds_refuses_a_time_that_is_not_finite_or_is_below_zero() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.5] {
        assert!(
            matches!(Seconds::new(bad), Err(NleError::InvalidTime(_))),
            "{bad} was accepted"
        );
    }
}

#[test]
fn seconds_accepts_zero_and_a_positive_time() {
    assert_eq!(Seconds::new(0.0).unwrap().get(), 0.0);
    assert_eq!(Seconds::new(1.5).unwrap().get(), 1.5);
}

#[test]
fn seconds_from_whole_seconds_gives_that_many_seconds() {
    const TWO: Seconds = Seconds::from_whole_seconds(2);
    assert_eq!(TWO.get(), 2.0);
    assert_eq!(Seconds::from_whole_seconds(0), Seconds::ZERO);
    assert_eq!(Seconds::from_whole_seconds(u32::MAX).get(), 4_294_967_295.0);
}

#[test]
fn seconds_is_a_plain_json_number_and_refuses_a_negative_one() {
    assert_eq!(
        serde_json::to_string(&Seconds::new(1.5).unwrap()).unwrap(),
        "1.5"
    );
    assert_eq!(serde_json::from_str::<Seconds>("2.5").unwrap().get(), 2.5);
    assert!(serde_json::from_str::<Seconds>("-1.0").is_err());
}

use crate::types::{
    AppliedFilter, Clip, ClipId, EditProject, Event, EventType, FilterKind, FilterOptions,
    FilterRegion, Recording, TimelineTrack, TrackId,
};
use crate::types::{Chapter, ChapterId, ChapterMarker};
use std::sync::Arc;

#[test]
fn from_recording_makes_one_track_with_one_whole_clip() {
    let source = Arc::new(Recording::test_fixture());

    let project = EditProject::from_recording(Arc::clone(&source)).unwrap();

    assert_eq!(
        project.timeline,
        vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1)]
        }]
    );
    assert_eq!(project.clips.len(), 1);
    let clip: &Clip = &project.clips[0];
    assert_eq!(clip.id, ClipId(1));
    assert_eq!(clip.in_point.get(), 0.0);
    assert_eq!(clip.out_point.get(), source.duration);
    assert_eq!(clip.timeline_offset.get(), 0.0);
    assert!(Arc::ptr_eq(&clip.source, &source));
    assert!(project.filters.is_empty());
}

#[test]
fn from_recording_refuses_a_negative_duration() {
    let mut source = Recording::test_fixture();
    source.duration = -1.0;

    let result = EditProject::from_recording(Arc::new(source));

    assert!(matches!(result, Err(NleError::InvalidTime(_))));
}

#[test]
fn from_recording_makes_one_marker_for_each_chapter_of_the_source() {
    let mut source = Recording::test_fixture();
    source.chapters = vec![
        Chapter {
            time: 2.5,
            label: "日本語テスト".to_string(),
        },
        Chapter {
            time: 1.0,
            label: "café 🎉".to_string(),
        },
    ];

    let project = EditProject::from_recording(Arc::new(source)).unwrap();

    assert_eq!(
        project.chapters,
        vec![
            ChapterMarker {
                id: ChapterId(1),
                time: Seconds::new(2.5).unwrap(),
                label: "日本語テスト".to_string(),
            },
            ChapterMarker {
                id: ChapterId(2),
                time: Seconds::new(1.0).unwrap(),
                label: "café 🎉".to_string(),
            },
        ]
    );
}

#[test]
fn from_recording_refuses_a_chapter_time_below_zero() {
    let mut source = Recording::test_fixture();
    source.chapters = vec![Chapter {
        time: -1.0,
        label: "early".to_string(),
    }];

    let result = EditProject::from_recording(Arc::new(source));

    assert!(
        matches!(result, Err(NleError::InvalidTime(_))),
        "{result:?}"
    );
}

#[test]
fn from_recording_refuses_a_chapter_with_a_blank_label() {
    for label in ["", "  \t"] {
        let mut source = Recording::test_fixture();
        source.chapters = vec![
            Chapter {
                time: 1.0,
                label: "Setup".to_string(),
            },
            Chapter {
                time: 2.0,
                label: label.to_string(),
            },
        ];

        let result = EditProject::from_recording(Arc::new(source));

        match result {
            Err(NleError::InvalidProject(message)) => {
                assert_eq!(message, "chapter 2 has an empty label", "{label:?}");
            }
            other => panic!("the label {label:?} gave {other:?}"),
        }
    }
}

fn clip(id: u64, in_point: f64, out_point: f64, offset: f64) -> Clip {
    Clip {
        id: ClipId(id),
        source: Arc::new(Recording::test_fixture()),
        in_point: Seconds::new(in_point).unwrap(),
        out_point: Seconds::new(out_point).unwrap(),
        timeline_offset: Seconds::new(offset).unwrap(),
        transition: Transition::Cut,
    }
}

fn track(id: u64, clips: &[u64]) -> TimelineTrack {
    TimelineTrack {
        id: TrackId(id),
        clips: clips.iter().copied().map(ClipId).collect(),
    }
}

/// Two tracks: clips 1 and 2 on track 1, clip 3 on track 2. The source lasts 5 s.
fn valid_project() -> EditProject {
    EditProject {
        clips: vec![
            clip(1, 0.0, 2.0, 0.0),
            clip(2, 1.0, 5.0, 2.0),
            clip(3, 0.0, 5.0, 0.0),
        ],
        timeline: vec![track(1, &[1, 2]), track(2, &[3])],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

fn assert_invalid(project: &EditProject, rule: &str) {
    assert!(
        matches!(project.validate(), Err(NleError::InvalidProject(_))),
        "{rule} was accepted"
    );
}

#[test]
fn validate_accepts_a_valid_two_track_project() {
    valid_project().validate().unwrap();
}

#[test]
fn validate_refuses_a_duplicate_clip_id() {
    let mut project = valid_project();
    project.clips[2].id = ClipId(1);
    assert_invalid(&project, "a duplicate clip id");
}

#[test]
fn validate_refuses_a_duplicate_track_id() {
    let mut project = valid_project();
    project.timeline[1].id = TrackId(1);
    assert_invalid(&project, "a duplicate track id");
}

#[test]
fn validate_refuses_an_in_point_after_the_out_point() {
    let mut project = valid_project();
    project.clips[0] = clip(1, 3.0, 2.0, 0.0);
    assert_invalid(&project, "in_point > out_point");
}

#[test]
fn validate_refuses_an_out_point_after_the_source_duration() {
    let mut project = valid_project();
    project.clips[0] = clip(1, 0.0, 5.5, 0.0);
    assert_invalid(&project, "out_point > source duration");
}

#[test]
fn validate_refuses_a_track_that_names_a_missing_clip() {
    let mut project = valid_project();
    project.timeline[1].clips.push(ClipId(99));
    assert_invalid(&project, "a track that names a missing clip");
}

#[test]
fn validate_refuses_a_clip_on_no_track() {
    let mut project = valid_project();
    project.timeline[1].clips.clear();
    assert_invalid(&project, "a clip on no track");
}

#[test]
fn validate_refuses_a_clip_on_two_tracks() {
    let mut project = valid_project();
    project.timeline[1].clips.push(ClipId(1));
    assert_invalid(&project, "a clip on two tracks");
}

#[test]
fn validate_refuses_a_clip_twice_on_one_track() {
    let mut project = valid_project();
    project.timeline[0].clips.push(ClipId(1));
    assert_invalid(&project, "a clip twice on one track");
}

#[test]
fn validate_refuses_a_filter_range_with_start_after_end() {
    let mut project = valid_project();
    project.filters.push(AppliedFilter {
        kind: FilterKind::new("speed"),
        region: FilterRegion::Range {
            start: Seconds::new(2.0).unwrap(),
            end: Seconds::new(1.0).unwrap(),
        },
        options: FilterOptions::new(),
    });
    assert_invalid(&project, "a range with start > end");
}

#[test]
fn next_ids_are_one_for_an_empty_project() {
    let project = EditProject::default();
    assert_eq!(project.next_clip_id(), ClipId(1));
    assert_eq!(project.next_track_id(), TrackId(1));
}

#[test]
fn next_ids_are_one_more_than_the_largest_id_in_use() {
    let mut project = valid_project();
    project.clips[0].id = ClipId(7);
    project.timeline[0].clips[0] = ClipId(7);
    project.timeline[1].id = TrackId(4);
    assert_eq!(project.next_clip_id(), ClipId(8));
    assert_eq!(project.next_track_id(), TrackId(5));
}

#[test]
fn next_ids_saturate_instead_of_overflowing() {
    let mut project = valid_project();
    project.clips[0].id = ClipId(u64::MAX);
    project.timeline[1].id = TrackId(u64::MAX);
    assert_eq!(project.next_clip_id(), ClipId(u64::MAX));
    assert_eq!(project.next_track_id(), TrackId(u64::MAX));
}

fn event(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    }
}

/// A source of 5 s with one event at each whole second from 0 to 5.
fn source_with_events() -> Arc<Recording> {
    let mut source = Recording::test_fixture();
    source.duration = 5.0;
    source.events = (0..=5)
        .map(|t| event(f64::from(t), &format!("e{t}")))
        .collect();
    Arc::new(source)
}

fn clip_of(source: &Arc<Recording>, in_point: f64, out_point: f64, offset: f64) -> Clip {
    Clip {
        source: Arc::clone(source),
        ..clip(1, in_point, out_point, offset)
    }
}

fn times_and_data(clip: &Clip) -> Vec<(f64, String)> {
    clip.timeline_events().map(|e| (e.time, e.data)).collect()
}

#[test]
fn a_clip_holds_the_event_at_its_in_point_and_not_the_event_at_its_out_point() {
    let source = source_with_events();
    let clip = clip_of(&source, 1.0, 3.0, 0.0);
    let held: Vec<String> = clip.timeline_events().map(|e| e.data).collect();
    assert_eq!(held, ["e1", "e2"]);
}

#[test]
fn a_clip_that_ends_at_the_end_of_its_source_holds_the_event_at_that_time() {
    let source = source_with_events();
    let clip = clip_of(&source, 3.0, 5.0, 0.0);
    let held: Vec<String> = clip.timeline_events().map(|e| e.data).collect();
    assert_eq!(held, ["e3", "e4", "e5"]);
}

#[test]
fn two_clips_cut_at_one_time_hold_the_event_at_that_time_once() {
    let source = source_with_events();
    let first = clip_of(&source, 0.0, 2.0, 0.0);
    let second = clip_of(&source, 2.0, 5.0, 2.0);
    let count = |data: &str| {
        first
            .timeline_events()
            .chain(second.timeline_events())
            .filter(|e| e.data == data)
            .count()
    };
    assert_eq!(count("e2"), 1);
    assert_eq!(count("e5"), 1);
}

#[test]
fn a_clip_moves_event_times_onto_the_timeline() {
    let source = source_with_events();
    let clip = clip_of(&source, 1.0, 3.0, 10.0);
    assert_eq!(
        times_and_data(&clip),
        [(10.0, "e1".to_string()), (11.0, "e2".to_string())]
    );
}

#[test]
fn a_clip_passes_multi_byte_event_data_through_unchanged() {
    let mut source = Recording::test_fixture();
    source.duration = 2.0;
    source.events = vec![event(1.0, "日本語🎉")];
    let source = Arc::new(source);
    let clip = clip_of(&source, 0.0, 2.0, 0.5);
    assert_eq!(times_and_data(&clip), [(1.5, "日本語🎉".to_string())]);
}

/// Track 1 holds a clip of e1..e2 at 0 s (ends at 2 s). Track 2 holds a clip
/// of e3..e5 at 4 s (ends at 6 s).
fn two_clip_project() -> EditProject {
    let source = source_with_events();
    let mut first = clip_of(&source, 1.0, 3.0, 0.0);
    first.id = ClipId(1);
    let mut second = clip_of(&source, 3.0, 5.0, 4.0);
    second.id = ClipId(2);
    EditProject {
        clips: vec![first, second],
        timeline: vec![track(1, &[1]), track(2, &[2])],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

#[test]
fn duration_is_the_end_of_the_last_clip_on_the_timeline() {
    assert_eq!(two_clip_project().duration(), 6.0);
}

#[test]
fn event_count_adds_the_events_of_each_clip() {
    // The first clip holds e1 and e2. The second holds e3, e4 and e5.
    assert_eq!(two_clip_project().event_count(), 5);
}

#[test]
fn an_empty_project_has_no_duration_and_no_events() {
    let project = EditProject::default();
    assert_eq!(project.duration(), 0.0);
    assert_eq!(project.event_count(), 0);
}

#[test]
fn a_project_survives_a_save_and_a_load_plain_and_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = two_clip_project();
    project.filters.push(AppliedFilter {
        kind: FilterKind::new("speed"),
        region: FilterRegion::Range {
            start: Seconds::new(1.0).unwrap(),
            end: Seconds::new(2.0).unwrap(),
        },
        options: FilterOptions::new().with("factor", 2.0),
    });
    for compress in [false, true] {
        let path = dir.path().join(format!("project-{compress}.json"));

        project.save(&path, compress).unwrap();

        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.starts_with(&[0x1f, 0x8b]), compress);
        assert_eq!(EditProject::load(&path).unwrap(), project);
    }
}

#[test]
fn clips_that_share_a_source_still_share_it_after_a_save_and_a_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.json");
    two_clip_project().save(&path, false).unwrap();

    let loaded = EditProject::load(&path).unwrap();

    assert!(std::sync::Arc::ptr_eq(
        &loaded.clips[0].source,
        &loaded.clips[1].source
    ));
}

#[test]
fn a_save_writes_a_shared_source_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("once.json");
    two_clip_project().save(&path, false).unwrap();

    let text = std::fs::read_to_string(&path).unwrap();

    assert_eq!(text.matches("\"e3\"").count(), 1);
}

#[test]
fn load_refuses_a_clip_that_names_a_missing_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing-source.json");
    let mut value = serde_json::to_value(two_clip_project()).unwrap();
    value["clips"][1]["source"] = serde_json::json!(7);
    std::fs::write(&path, value.to_string()).unwrap();

    assert!(matches!(
        EditProject::load(&path),
        Err(NleError::InvalidFormat(_))
    ));
}

#[test]
fn load_refuses_a_file_that_parses_but_breaks_a_rule() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.json");
    let mut project = valid_project();
    project.timeline[1].clips.clear();
    project.save(&path, false).unwrap();

    assert!(matches!(
        EditProject::load(&path),
        Err(NleError::InvalidProject(_))
    ));
}

#[test]
fn load_refuses_a_file_with_a_negative_in_point() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("negative.json");
    let mut value = serde_json::to_value(valid_project()).unwrap();
    value["clips"][0]["in_point"] = serde_json::json!(-1.0);
    std::fs::write(&path, value.to_string()).unwrap();

    assert!(matches!(
        EditProject::load(&path),
        Err(NleError::InvalidFormat(_))
    ));
}

// Tests of the chapter markers.

fn chapter(id: u64, time: f64, label: &str) -> ChapterMarker {
    ChapterMarker {
        id: ChapterId(id),
        time: Seconds::new(time).unwrap(),
        label: label.to_string(),
    }
}

#[test]
fn validate_refuses_two_chapters_with_one_id() {
    let mut project = valid_project();
    project.chapters = vec![chapter(7, 1.0, "one"), chapter(7, 2.0, "two")];

    let result = project.validate();

    match result {
        Err(NleError::InvalidProject(message)) => {
            assert!(message.contains('7'), "{message}");
            assert!(message.contains("chapter"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn validate_refuses_a_chapter_with_a_blank_label() {
    for label in ["", "  \t"] {
        let mut project = valid_project();
        project.chapters = vec![chapter(1, 1.0, label)];
        assert_invalid(&project, &format!("the label {label:?}"));
    }
}

#[test]
fn validate_accepts_a_chapter_after_the_end_of_the_timeline() {
    let mut project = valid_project();
    project.chapters = vec![chapter(1, project.duration() + 100.0, "late")];

    project.validate().unwrap();
}

#[test]
fn next_chapter_id_is_one_with_no_chapter_and_one_more_than_the_largest_otherwise() {
    let mut project = valid_project();
    assert_eq!(project.next_chapter_id(), ChapterId(1));

    project.chapters = vec![
        chapter(3, 0.0, "a"),
        chapter(9, 1.0, "b"),
        chapter(4, 2.0, "c"),
    ];
    assert_eq!(project.next_chapter_id(), ChapterId(10));
}

#[test]
fn next_chapter_id_saturates_at_the_largest_id() {
    let mut project = valid_project();
    project.chapters = vec![chapter(u64::MAX, 0.0, "a")];

    assert_eq!(project.next_chapter_id(), ChapterId(u64::MAX));
}

#[test]
fn chapters_in_order_sorts_by_time_and_then_by_id() {
    let mut project = valid_project();
    project.chapters = vec![
        chapter(5, 3.0, "late"),
        chapter(4, 1.0, "tie b"),
        chapter(2, 1.0, "tie a"),
        chapter(9, 0.5, "first"),
    ];

    let ids: Vec<u64> = project.chapters_in_order().iter().map(|c| c.id.0).collect();

    assert_eq!(ids, [9, 2, 4, 5]);
}

#[test]
fn chapters_survive_a_save_and_a_load_with_multibyte_labels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chapters.json");
    let mut project = two_clip_project();
    project.chapters = vec![
        chapter(1, 0.5, "日本語テスト"),
        chapter(2, 1.5, "café 🎉"),
        chapter(3, 9.0, "plain"),
    ];

    project.save(&path, false).unwrap();

    assert_eq!(EditProject::load(&path).unwrap(), project);
}

#[test]
fn a_project_with_no_chapter_saves_no_chapters_key_and_loads_with_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.json");
    let project = two_clip_project();

    project.save(&path, false).unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"chapters\""), "{text}");
    assert!(EditProject::load(&path).unwrap().chapters.is_empty());
}

#[test]
fn load_refuses_a_chapter_with_a_negative_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("negative-chapter.json");
    let mut project = two_clip_project();
    project.chapters = vec![chapter(1, 123.25, "x")];
    project.save(&path, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("123.25"), "{text}");
    std::fs::write(&path, text.replace("123.25", "-123.25")).unwrap();

    assert!(matches!(
        EditProject::load(&path),
        Err(NleError::InvalidFormat(_))
    ));
}

// Tests of the annotation markers.

use crate::annotation::{
    Annotation, AnnotationId, AnnotationMarker, AnnotationPreset, AnnotationTransition,
};

fn annotation(id: u64, start: f64, duration: f64, text: &str) -> AnnotationMarker {
    AnnotationMarker {
        id: AnnotationId(id),
        start: Seconds::new(start).unwrap(),
        duration: Seconds::new(duration).unwrap(),
        content: AnnotationPreset::CalloutBox.content(text.to_string()),
    }
}

fn invalid_message(project: &EditProject) -> String {
    match project.validate() {
        Err(NleError::InvalidProject(message)) => message,
        other => panic!("{other:?}"),
    }
}

#[test]
fn annotations_survive_a_save_and_a_load_and_a_missing_key_gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("annotations.json");
    let mut project = two_clip_project();

    project.save(&path, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"annotations\""), "{text}");
    assert!(EditProject::load(&path).unwrap().annotations.is_empty());

    project.annotations = vec![
        annotation(1, 0.5, 2.0, "日本語テスト"),
        annotation(2, 1.5, 0.25, "café 🎉"),
    ];
    project.save(&path, false).unwrap();
    assert_eq!(EditProject::load(&path).unwrap(), project);
}

#[test]
fn from_recording_makes_one_marker_for_each_annotation_of_the_source() {
    let mut source = Recording::test_fixture();
    source.annotations = vec![
        Annotation {
            start: 2.5,
            duration: 1.0,
            content: AnnotationPreset::CalloutBox.content("日本語".to_string()),
        },
        Annotation {
            start: 1.0,
            duration: 0.5,
            content: AnnotationPreset::SubtitleBar.content("café".to_string()),
        },
    ];

    let project = EditProject::from_recording(Arc::new(source)).unwrap();

    assert_eq!(
        project.annotations,
        vec![
            annotation(1, 2.5, 1.0, "日本語"),
            AnnotationMarker {
                content: AnnotationPreset::SubtitleBar.content("café".to_string()),
                ..annotation(2, 1.0, 0.5, "")
            },
        ]
    );
}

#[test]
fn from_recording_refuses_a_negative_start_and_an_empty_text() {
    let mut source = Recording::test_fixture();
    source.annotations = vec![Annotation {
        start: -1.0,
        duration: 1.0,
        content: AnnotationPreset::CalloutBox.content("x".to_string()),
    }];
    let result = EditProject::from_recording(Arc::new(source));
    assert!(
        matches!(result, Err(NleError::InvalidTime(_))),
        "{result:?}"
    );

    let mut source = Recording::test_fixture();
    source.annotations = vec![Annotation {
        start: 1.0,
        duration: 1.0,
        content: AnnotationPreset::CalloutBox.content(" ".to_string()),
    }];
    let result = EditProject::from_recording(Arc::new(source));
    assert!(
        matches!(&result, Err(NleError::InvalidProject(message))
            if message == "annotation 1: the text is empty"),
        "{result:?}"
    );
}

#[test]
fn validate_refuses_a_duplicate_id_a_zero_duration_and_a_bad_content() {
    let mut project = valid_project();
    project.annotations = vec![annotation(7, 1.0, 1.0, "a"), annotation(7, 2.0, 1.0, "b")];
    assert_eq!(invalid_message(&project), "annotation id 7 is used twice");

    project.annotations = vec![annotation(3, 1.0, 0.0, "a")];
    assert_eq!(invalid_message(&project), "annotation 3 has no duration");

    project.annotations = vec![annotation(4, f64::MAX, f64::MAX, "a")];
    assert_eq!(
        invalid_message(&project),
        "annotation 4 ends after the largest time"
    );

    let mut bad = annotation(5, 1.0, 1.0, "a");
    bad.content.text_mut().style.font_scale = 9.0;
    project.annotations = vec![bad];
    assert_eq!(
        invalid_message(&project),
        "annotation 5: the font scale 9 is not from 0.25 to 4"
    );

    project.annotations = vec![annotation(1, project.duration() + 100.0, 1.0, "late")];
    project.validate().unwrap();
}

/// An annotation marker that shows `highlight`, from its JSON form.
fn highlight(id: u64, highlight: &serde_json::Value) -> AnnotationMarker {
    serde_json::from_value(serde_json::json!({
        "id": id, "start": 1.0, "duration": 1.0,
        "highlight": highlight, "transition": {"kind": "instant"},
    }))
    .expect("a highlight parses")
}

#[test]
fn validate_checks_the_region_of_each_kind_of_highlight() {
    use serde_json::json;
    let boxed = |first_row, last_row, first_column, last_column| {
        json!({
            "kind": "box", "first_row": first_row, "last_row": last_row,
            "first_column": first_column, "last_column": last_column, "color": "#ffd75f",
        })
    };
    let mut project = valid_project();
    for (bad, message) in [
        (
            json!({"kind": "rows", "first_row": 10, "last_row": 5}),
            "annotation 3: the first row 10 is after the last row 5",
        ),
        (
            boxed(4, 3, 1, 2),
            "annotation 3: the first row 4 is after the last row 3",
        ),
        (
            boxed(1, 2, 9, 8),
            "annotation 3: the first column 9 is after the last column 8",
        ),
    ] {
        project.annotations = vec![highlight(3, &bad)];
        let result = project.validate();
        assert!(
            matches!(&result, Err(NleError::InvalidProject(text)) if text == message),
            "{message}: {result:?}"
        );
    }

    // A region of one row or of one cell is good, and each cell can have an arrow.
    project.annotations = vec![
        highlight(1, &json!({"kind": "rows", "first_row": 5, "last_row": 5})),
        highlight(2, &boxed(3, 3, 7, 7)),
        highlight(
            3,
            &json!({
                "kind": "arrow", "row": 0, "column": 65535, "direction": "left",
                "color": "#ffd75f",
            }),
        ),
    ];
    project.validate().unwrap();

    project.annotations[0].content.transition = AnnotationTransition::Fade { seconds: 0.0 };
    assert_eq!(
        invalid_message(&project),
        "annotation 1: the fade time 0 s is not above 0"
    );
}

/// The file of a project from before the analyzers has no key for them.
#[test]
fn analyzers_survive_a_save_and_a_load_and_a_missing_key_gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("analyzers.json");
    let mut project = valid_project();

    project.save(&path, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"analyzers\""), "{text}");
    assert_eq!(EditProject::load(&path).unwrap(), project);

    let analyzer = |name: &str, options| AppliedAnalyzer {
        kind: FilterKind::new(name),
        options,
    };
    project.analyzers = vec![
        analyzer(
            "plugin:pauses",
            FilterOptions::new()
                .with("seconds", 2.5)
                .with("label", "日本語 🎉"),
        ),
        analyzer("plugin:not-installed", FilterOptions::new()),
    ];
    project.save(&path, false).unwrap();
    assert_eq!(EditProject::load(&path).unwrap(), project);
}

/// The file of a project from before the renderers has no key for them.
#[test]
fn renderers_survive_a_save_and_a_load_in_their_order_and_a_missing_key_gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("renderers.json");
    let mut project = valid_project();

    project.save(&path, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"renderers\""), "{text}");
    assert_eq!(EditProject::load(&path).unwrap(), project);

    let renderer = |name: &str, options| AppliedRenderer {
        kind: FilterKind::new(name),
        options,
    };
    project.renderers = vec![
        renderer(
            "plugin:caption-bar",
            FilterOptions::new()
                .with("opacity", 0.5)
                .with("text", "日本語 🎉"),
        ),
        renderer("plugin:a-second-one", FilterOptions::new()),
    ];
    project.save(&path, false).unwrap();
    assert_eq!(EditProject::load(&path).unwrap(), project);
}

#[test]
fn next_annotation_id_and_annotations_in_order() {
    let mut project = valid_project();
    assert_eq!(project.next_annotation_id(), AnnotationId(1));

    project.annotations = vec![
        annotation(9, 3.0, 1.0, "late"),
        annotation(4, 1.0, 1.0, "tie b"),
        annotation(2, 1.0, 1.0, "tie a"),
        annotation(3, 0.5, 1.0, "first"),
    ];
    assert_eq!(project.next_annotation_id(), AnnotationId(10));
    let ids: Vec<u64> = project
        .annotations_in_order()
        .iter()
        .map(|a| a.id.0)
        .collect();
    assert_eq!(ids, [3, 2, 4, 9]);

    project.annotations = vec![annotation(u64::MAX, 0.0, 1.0, "a")];
    assert_eq!(project.next_annotation_id(), AnnotationId(u64::MAX));
}

// Tests of the zoom markers.

use crate::zoom::{Zoom, ZoomContent, ZoomId, ZoomMarker, ZoomRegion};

/// A zoom of level 2 into the rows 5 to 10 of the left half of the screen.
fn zoom_content() -> ZoomContent {
    ZoomContent {
        level: 2.0,
        region: ZoomRegion {
            first_row: 5,
            last_row: 10,
            first_column: 0,
            last_column: 39,
        },
        transition_duration: Seconds::new(0.5).unwrap(),
    }
}

fn zoom(id: u64, start: f64, duration: f64) -> ZoomMarker {
    ZoomMarker {
        id: ZoomId(id),
        start: Seconds::new(start).unwrap(),
        duration: Seconds::new(duration).unwrap(),
        content: zoom_content(),
    }
}

/// The file of a project from before the zooms has no key for them.
#[test]
fn zooms_survive_a_save_and_a_load_and_a_missing_key_gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("zooms.json");
    let mut project = two_clip_project();

    project.save(&path, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"zooms\""), "{text}");
    assert!(EditProject::load(&path).unwrap().zooms.is_empty());

    project.zooms = vec![zoom(1, 0.5, 2.0), zoom(2, 1.5, 0.25)];
    project.save(&path, false).unwrap();
    assert_eq!(EditProject::load(&path).unwrap(), project);
}

#[test]
fn from_recording_makes_one_marker_for_each_zoom_of_the_source() {
    let of_source = |start, duration| Zoom {
        start,
        duration,
        content: zoom_content(),
    };
    let mut source = Recording::test_fixture();
    source.zooms = vec![of_source(2.5, 1.0), of_source(1.0, 0.5)];

    let project = EditProject::from_recording(Arc::new(source)).unwrap();

    assert_eq!(project.zooms, [zoom(1, 2.5, 1.0), zoom(2, 1.0, 0.5)]);

    let mut source = Recording::test_fixture();
    source.zooms = vec![of_source(-1.0, 1.0)];
    let result = EditProject::from_recording(Arc::new(source));
    assert!(
        matches!(result, Err(NleError::InvalidTime(_))),
        "{result:?}"
    );

    let mut source = Recording::test_fixture();
    source.zooms = vec![of_source(1.0, 0.0)];
    let result = EditProject::from_recording(Arc::new(source));
    assert!(
        matches!(&result, Err(NleError::InvalidProject(message))
            if message == "zoom 1 has no duration"),
        "{result:?}"
    );
}

#[test]
fn validate_refuses_each_bad_zoom() {
    let mut project = valid_project();
    let mut level = zoom(5, 1.0, 1.0);
    level.content.level = 9.0;
    let mut region = zoom(6, 1.0, 1.0);
    region.content.region.first_row = 11;
    for (zooms, message) in [
        (
            vec![zoom(7, 1.0, 1.0), zoom(7, 2.0, 1.0)],
            "zoom id 7 is used twice",
        ),
        (vec![zoom(3, 1.0, 0.0)], "zoom 3 has no duration"),
        (
            vec![zoom(4, f64::MAX, f64::MAX)],
            "zoom 4 ends after the largest time",
        ),
        (vec![level], "zoom 5: the zoom level 9 is not from 1 to 8"),
        (
            vec![region],
            "zoom 6: the first row 11 is after the last row 10",
        ),
    ] {
        project.zooms = zooms;
        let result = project.validate();
        assert!(
            matches!(&result, Err(NleError::InvalidProject(text)) if text == message),
            "{message}: {result:?}"
        );
    }
}

#[test]
fn validate_permits_two_zooms_at_one_time_and_a_zoom_after_the_end() {
    let mut project = valid_project();
    project.zooms = vec![
        zoom(1, 1.0, 2.0),
        zoom(2, 1.5, 2.0),
        zoom(3, project.duration() + 100.0, 1.0),
    ];
    project.validate().unwrap();
}

#[test]
fn next_zoom_id_and_zooms_in_order() {
    let mut project = valid_project();
    assert_eq!(project.next_zoom_id(), ZoomId(1));

    project.zooms = vec![
        zoom(9, 3.0, 1.0),
        zoom(4, 1.0, 1.0),
        zoom(2, 1.0, 1.0),
        zoom(3, 0.5, 1.0),
    ];
    assert_eq!(project.next_zoom_id(), ZoomId(10));
    let ids: Vec<u64> = project.zooms_in_order().iter().map(|z| z.id.0).collect();
    assert_eq!(ids, [3, 2, 4, 9]);

    project.zooms = vec![zoom(u64::MAX, 0.0, 1.0)];
    assert_eq!(project.next_zoom_id(), ZoomId(u64::MAX));
}

fn a_fade() -> Fade {
    Fade {
        duration: Seconds::new(1.5).unwrap(),
        target: FadeTarget::Background,
        theme: PreviewTheme::SolarizedDark,
    }
}

#[test]
fn a_fade_survives_a_save_and_a_load_plain_and_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = two_clip_project();
    project.clips[1].transition = Transition::Fade(a_fade());
    for compress in [false, true] {
        let path = dir.path().join(format!("fade-{compress}.json"));

        project.save(&path, compress).unwrap();

        let loaded = EditProject::load(&path).unwrap();
        assert_eq!(loaded.clips[0].transition, Transition::Cut);
        assert_eq!(loaded.clips[1].transition, Transition::Fade(a_fade()));
    }
}

#[test]
fn a_fade_is_written_with_its_kind_target_and_theme_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fade-form.json");
    let mut project = two_clip_project();
    project.clips[1].transition = Transition::Fade(a_fade());

    project.save(&path, false).unwrap();

    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        value["clips"][1]["transition"],
        serde_json::json!({
            "kind": "fade",
            "duration": 1.5,
            "target": "background",
            "theme": "solarized-dark",
        })
    );
}

#[test]
fn a_project_with_only_cuts_saves_no_transition_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cuts.json");

    two_clip_project().save(&path, false).unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"transition\""), "{text}");
}

#[test]
fn a_file_with_no_transition_key_loads_each_clip_with_a_cut() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    let mut value = serde_json::to_value(two_clip_project()).unwrap();
    for clip in value["clips"].as_array_mut().unwrap() {
        assert!(clip.get("transition").is_none());
    }
    std::fs::write(&path, value.to_string()).unwrap();

    let loaded = EditProject::load(&path).unwrap();

    assert!(loaded.clips.iter().all(|clip| clip.transition.is_cut()));
}

#[test]
fn validate_refuses_a_fade_of_no_duration() {
    let mut project = two_clip_project();
    project.clips[1].transition = Transition::Fade(Fade {
        duration: Seconds::ZERO,
        ..a_fade()
    });

    match project.validate() {
        Err(NleError::InvalidProject(message)) => {
            assert_eq!(message, "clip 2 has a fade of no duration");
        }
        other => panic!("a fade of 0 s gave {other:?}"),
    }
}

#[test]
fn validate_accepts_a_fade_longer_than_its_clip() {
    let mut project = two_clip_project();
    project.clips[0].transition = Transition::Fade(Fade {
        duration: Seconds::new(60.0).unwrap(),
        ..a_fade()
    });

    project.validate().unwrap();
}

/// Track 1 holds clip 1 (0 s to 4 s) and clip 2 (6 s to 10 s). Track 2 holds
/// clip 3 (2 s to 7 s). The clips are listed in an order that is not the order
/// of the timeline.
fn under_project() -> EditProject {
    EditProject {
        clips: vec![
            clip(3, 0.0, 5.0, 2.0),
            clip(2, 0.0, 4.0, 6.0),
            clip(1, 0.0, 4.0, 0.0),
        ],
        timeline: vec![track(1, &[1, 2]), track(2, &[3])],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

fn ids_under(project: &EditProject, time: f64) -> Vec<u64> {
    project
        .clips_under(time)
        .iter()
        .map(|clip| clip.id.0)
        .collect()
}

#[test]
fn clips_under_gives_each_clip_that_holds_the_time_in_the_order_of_the_timeline() {
    let project = under_project();

    assert_eq!(ids_under(&project, 3.0), vec![1, 3]);
    assert_eq!(ids_under(&project, 6.5), vec![2, 3]);
}

#[test]
fn clips_under_gives_no_clip_that_starts_or_ends_at_the_time() {
    let project = under_project();

    assert_eq!(ids_under(&project, 2.0), vec![1]);
    assert_eq!(ids_under(&project, 4.0), vec![3]);
    assert_eq!(ids_under(&project, 0.0), Vec::<u64>::new());
    assert_eq!(ids_under(&project, 10.0), Vec::<u64>::new());
}

/// A project with one track that holds `clip`.
fn one_clip_project(clip: Clip) -> EditProject {
    EditProject {
        timeline: vec![track(1, &[clip.id.0])],
        clips: vec![clip],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

#[test]
fn clips_under_gives_no_clip_that_a_cut_at_the_time_leaves_with_no_length() {
    // In doubles, this clip ends at 0.0 + (0.4 - 0.1) = 0.30000000000000004,
    // but a cut at 0.3 s has the source time 0.1 + 0.3 = 0.4, the out point.
    let ends_late = one_clip_project(clip(1, 0.1, 0.4, 0.0));
    // In doubles, 16.0 + 1e-16 is 16.0, the in point of this clip.
    let starts_late = one_clip_project(clip(1, 16.0, 30.0, 0.0));

    assert_eq!(ids_under(&ends_late, 0.3), Vec::<u64>::new());
    assert_eq!(ids_under(&starts_late, 1e-16), Vec::<u64>::new());
    assert_eq!(ids_under(&ends_late, 0.2), vec![1]);
    assert_eq!(ids_under(&starts_late, 1.0), vec![1]);
}

#[test]
fn clips_under_gives_no_clip_that_ends_at_the_time_when_the_source_time_rounds_down() {
    // In doubles, this clip ends at 4.2 + (5.0 - 0.0) = 9.2, but a cut at
    // 9.2 s has the source time 0.0 + (9.2 - 4.2) = 4.999999999999999, before
    // the out point.
    let project = one_clip_project(clip(1, 0.0, 5.0, 4.2));

    assert_eq!(ids_under(&project, 9.2), Vec::<u64>::new());
    assert_eq!(ids_under(&project, 9.0), vec![1]);
}

/// The last value, in milliseconds, of the in point, of the length, and of the
/// start of `no_clip_is_under_the_time_of_its_start_or_its_end_on_a_grid`.
const UNDER_GRID_END_MS: u32 = 40;

#[test]
fn no_clip_is_under_the_time_of_its_start_or_its_end_on_a_grid() {
    let mut project = one_clip_project(clip(1, 0.0, 1.0, 0.0));
    let mut under = Vec::new();
    for in_ms in 0..=UNDER_GRID_END_MS {
        for length_ms in 1..=UNDER_GRID_END_MS {
            for start_ms in 0..=UNDER_GRID_END_MS {
                let clip = &mut project.clips[0];
                clip.in_point = Seconds::new(f64::from(in_ms) / 1000.0).unwrap();
                clip.out_point = Seconds::new(f64::from(in_ms + length_ms) / 1000.0).unwrap();
                clip.timeline_offset = Seconds::new(f64::from(start_ms) / 1000.0).unwrap();
                let start = clip.timeline_offset.get();
                // The key e and the end of playback put the playhead here.
                let end = project.duration();
                for time in [start, end] {
                    if !project.clips_under(time).is_empty() {
                        under.push((in_ms, in_ms + length_ms, start_ms, time));
                    }
                }
            }
        }
    }

    assert!(
        under.is_empty(),
        "{} times (in point ms, out point ms, start ms, time) at the start or the end of a clip have the clip under them, for example {:?}",
        under.len(),
        under.iter().take(5).collect::<Vec<_>>()
    );
}

#[test]
fn clips_under_gives_no_clip_in_a_gap_after_the_end_or_for_a_time_that_is_not_finite() {
    let mut project = under_project();
    project.clips.retain(|clip| clip.id != ClipId(3));
    project.timeline[1].clips.clear();

    assert_eq!(ids_under(&project, 5.0), Vec::<u64>::new());
    assert_eq!(ids_under(&project, 11.0), Vec::<u64>::new());
    assert_eq!(ids_under(&project, f64::NAN), Vec::<u64>::new());
    assert_eq!(ids_under(&project, f64::INFINITY), Vec::<u64>::new());
}

#[test]
fn clips_under_follows_the_play_order_of_a_track_and_skips_an_unknown_id() {
    let mut project = under_project();
    // Clip 4 overlaps clip 1 on track 1, and track 1 lists it before clip 1.
    project.clips.push(clip(4, 0.0, 4.0, 1.0));
    project.timeline[0].clips = vec![ClipId(99), ClipId(1), ClipId(4)];
    project.timeline[0].clips.swap(1, 2);

    // The play order of the track is by start: clip 1 (0 s), then clip 4 (1 s).
    assert_eq!(ids_under(&project, 3.0), vec![1, 4, 3]);
}
