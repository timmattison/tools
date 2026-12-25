//! Tests for the edit operations and the editor.

use super::*;
use crate::export::{ExportProgress, ExportRequest, ExportTarget};
use crate::types::{
    ChapterId, ChapterMarker, EventType, Fade, FilterKind, FilterOptions, FilterRegion,
    TimelineTrack, Transition,
};

fn secs(value: f64) -> Seconds {
    Seconds::new(value).unwrap()
}

fn source() -> Arc<Recording> {
    Arc::new(Recording::test_fixture())
}

fn clip(id: u64, source: &Arc<Recording>, in_point: f64, out_point: f64, offset: f64) -> Clip {
    Clip {
        id: ClipId(id),
        source: Arc::clone(source),
        in_point: secs(in_point),
        out_point: secs(out_point),
        timeline_offset: secs(offset),
        transition: Transition::Cut,
    }
}

fn filter(name: &str) -> AppliedFilter {
    AppliedFilter {
        kind: FilterKind::new(name),
        region: FilterRegion::All,
        options: FilterOptions::new(),
    }
}

/// Clip 1 (0..5 of the fixture) on track 1, and an empty track 2.
fn project() -> EditProject {
    let source = source();
    EditProject {
        clips: vec![clip(1, &source, 0.0, 5.0, 0.0)],
        timeline: vec![
            TimelineTrack {
                id: TrackId(1),
                clips: vec![ClipId(1)],
            },
            TimelineTrack {
                id: TrackId(2),
                clips: vec![],
            },
        ],
        filters: vec![],
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

fn registry() -> Arc<FilterRegistry> {
    let mut registry = FilterRegistry::new();
    registry.register(FilterKind::new("double"), |events, _| {
        Ok(events
            .iter()
            .map(|e| crate::types::Event {
                time: e.time * 2.0,
                event_type: EventType::Output,
                data: e.data.clone(),
            })
            .collect())
    });
    Arc::new(registry)
}

fn editor() -> Editor {
    Editor::new(project(), registry()).unwrap()
}

// Tests of `Editor::new`.

#[test]
fn new_refuses_an_invalid_project() {
    let mut bad = project();
    bad.timeline[0].clips.push(ClipId(99));

    let result = Editor::new(bad, registry());

    assert!(
        matches!(result, Err(NleError::InvalidProject(_))),
        "{result:?}"
    );
}

#[test]
fn new_keeps_a_valid_project_with_no_history() {
    let editor = editor();

    assert_eq!(editor.project(), &project());
    assert!(!editor.can_undo());
    assert!(!editor.can_redo());
}

fn assert_edit_error(result: Result<(), NleError>) {
    assert!(matches!(result, Err(NleError::EditError(_))), "{result:?}");
}

fn assert_invalid_project(result: Result<(), NleError>) {
    assert!(
        matches!(result, Err(NleError::InvalidProject(_))),
        "{result:?}"
    );
}

// Tests of track edits.

#[test]
fn add_track_appends_an_empty_track() {
    let mut editor = editor();

    editor.apply(Edit::AddTrack { id: TrackId(7) }).unwrap();

    let last = editor.project().timeline.last().unwrap();
    assert_eq!(last.id, TrackId(7));
    assert!(last.clips.is_empty());
    assert_eq!(editor.project().timeline.len(), 3);
}

#[test]
fn add_track_with_an_id_in_use_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::AddTrack { id: TrackId(1) }));
}

#[test]
fn remove_track_removes_an_empty_track() {
    let mut editor = editor();

    editor.apply(Edit::RemoveTrack { id: TrackId(2) }).unwrap();

    let ids: Vec<TrackId> = editor.project().timeline.iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![TrackId(1)]);
}

#[test]
fn remove_track_that_holds_a_clip_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::RemoveTrack { id: TrackId(1) }));
}

#[test]
fn remove_track_with_a_missing_id_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::RemoveTrack { id: TrackId(50) }));
}

// Tests of clip edits.

fn clip_ids_of(project: &EditProject, track: u64) -> Vec<ClipId> {
    project
        .timeline
        .iter()
        .find(|t| t.id == TrackId(track))
        .unwrap()
        .clips
        .clone()
}

fn clip_in(project: &EditProject, id: u64) -> &Clip {
    project.clips.iter().find(|c| c.id == ClipId(id)).unwrap()
}

#[test]
fn add_clip_appends_to_the_clips_and_to_the_end_of_the_track() {
    let mut editor = editor();
    let new = clip(2, &source(), 1.0, 2.0, 3.0);

    editor
        .apply(Edit::AddClip {
            clip: new.clone(),
            track: TrackId(1),
        })
        .unwrap();

    assert_eq!(editor.project().clips.last().unwrap(), &new);
    assert_eq!(clip_ids_of(editor.project(), 1), vec![ClipId(1), ClipId(2)]);
}

#[test]
fn add_clip_puts_the_clip_at_the_place_of_its_start_on_its_track() {
    let mut editor = three_clip_editor();

    editor
        .apply(Edit::AddClip {
            clip: clip(5, &source(), 0.0, 1.0, 0.0),
            track: TrackId(1),
        })
        .unwrap();

    assert_eq!(
        clip_ids_of(editor.project(), 1),
        vec![ClipId(5), ClipId(1), ClipId(2), ClipId(3)]
    );
}

#[test]
fn add_clip_with_an_id_in_use_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::AddClip {
        clip: clip(1, &source(), 0.0, 1.0, 0.0),
        track: TrackId(2),
    }));
}

#[test]
fn add_clip_to_a_missing_track_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::AddClip {
        clip: clip(2, &source(), 0.0, 1.0, 0.0),
        track: TrackId(50),
    }));
}

#[test]
fn remove_clip_removes_it_from_the_clips_and_from_its_track() {
    let mut editor = editor();

    editor.apply(Edit::RemoveClip { id: ClipId(1) }).unwrap();

    assert!(editor.project().clips.is_empty());
    assert!(clip_ids_of(editor.project(), 1).is_empty());
}

#[test]
fn remove_clip_with_a_missing_id_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::RemoveClip { id: ClipId(50) }));
}

#[test]
fn trim_clip_sets_the_in_and_out_points() {
    let mut editor = editor();

    editor
        .apply(Edit::TrimClip {
            id: ClipId(1),
            in_point: secs(1.0),
            out_point: secs(3.0),
        })
        .unwrap();

    let trimmed = clip_in(editor.project(), 1);
    assert_eq!(trimmed.in_point, secs(1.0));
    assert_eq!(trimmed.out_point, secs(3.0));
}

#[test]
fn trim_clip_past_the_source_duration_fails_as_an_invalid_project() {
    let mut editor = editor();

    assert_invalid_project(editor.apply(Edit::TrimClip {
        id: ClipId(1),
        in_point: secs(0.0),
        out_point: secs(5.5),
    }));
}

#[test]
fn trim_clip_with_a_missing_id_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::TrimClip {
        id: ClipId(50),
        in_point: secs(0.0),
        out_point: secs(1.0),
    }));
}

#[test]
fn a_trim_of_the_start_sets_the_in_point_and_the_start_on_the_timeline_as_one_edit() {
    let mut editor = editor();
    let before = editor.project().clone();

    editor
        .apply(Edit::TrimClipStart {
            id: ClipId(1),
            in_point: secs(1.5),
            timeline_offset: secs(1.5),
        })
        .unwrap();

    let trimmed = clip_in(editor.project(), 1);
    assert_eq!(trimmed.in_point, secs(1.5));
    assert_eq!(trimmed.timeline_offset, secs(1.5));
    assert_eq!(trimmed.out_point, secs(5.0));

    assert!(editor.undo());
    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
}

#[test]
fn a_trim_of_the_start_after_the_out_point_fails_as_an_invalid_project() {
    let mut editor = editor();
    let before = editor.project().clone();

    assert_invalid_project(editor.apply(Edit::TrimClipStart {
        id: ClipId(1),
        in_point: secs(5.5),
        timeline_offset: secs(1.0),
    }));

    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
}

#[test]
fn a_trim_of_the_start_with_a_missing_id_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::TrimClipStart {
        id: ClipId(50),
        in_point: secs(1.0),
        timeline_offset: secs(1.0),
    }));
}

#[test]
fn a_trim_of_the_start_keeps_the_clips_of_the_track_in_the_order_of_their_starts() {
    let mut editor = editor();
    editor
        .apply(Edit::AddClip {
            clip: clip(2, &source(), 3.0, 5.0, 3.0),
            track: TrackId(1),
        })
        .unwrap();
    assert_eq!(clip_ids_of(editor.project(), 1), vec![ClipId(1), ClipId(2)]);

    // Clip 1 then starts at 4 s, after the start of clip 2 at 3 s.
    editor
        .apply(Edit::TrimClipStart {
            id: ClipId(1),
            in_point: secs(4.0),
            timeline_offset: secs(4.0),
        })
        .unwrap();

    assert_eq!(clip_ids_of(editor.project(), 1), vec![ClipId(2), ClipId(1)]);
}

#[test]
fn move_clip_sets_the_offset_and_moves_it_to_the_place_of_its_start() {
    let mut editor = editor();
    editor
        .apply(Edit::AddClip {
            clip: clip(2, &source(), 0.0, 1.0, 0.0),
            track: TrackId(2),
        })
        .unwrap();

    editor
        .apply(Edit::MoveClip {
            id: ClipId(1),
            track: TrackId(2),
            timeline_offset: secs(4.0),
        })
        .unwrap();

    assert_eq!(clip_in(editor.project(), 1).timeline_offset, secs(4.0));
    assert!(clip_ids_of(editor.project(), 1).is_empty());
    assert_eq!(clip_ids_of(editor.project(), 2), vec![ClipId(2), ClipId(1)]);
}

#[test]
fn move_clip_to_its_own_track_keeps_the_order_of_the_starts() {
    let mut editor = editor();
    editor
        .apply(Edit::AddClip {
            clip: clip(2, &source(), 0.0, 1.0, 0.0),
            track: TrackId(1),
        })
        .unwrap();

    editor
        .apply(Edit::MoveClip {
            id: ClipId(1),
            track: TrackId(1),
            timeline_offset: secs(2.0),
        })
        .unwrap();

    assert_eq!(clip_ids_of(editor.project(), 1), vec![ClipId(2), ClipId(1)]);
}

#[test]
fn move_clip_with_a_missing_clip_or_track_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::MoveClip {
        id: ClipId(50),
        track: TrackId(1),
        timeline_offset: secs(0.0),
    }));
    assert_edit_error(editor.apply(Edit::MoveClip {
        id: ClipId(1),
        track: TrackId(50),
        timeline_offset: secs(0.0),
    }));
}

/// Three clips of the fixture on track 1, with a gap at the start and a gap
/// before the last: clip 1 (2 s) at 1, clip 2 (3 s) at 3, and clip 3 (1 s) at
/// 7. Track 2 holds clip 4 (1 s) at 0.
fn three_clip_editor() -> Editor {
    let source = source();
    let project = EditProject {
        clips: vec![
            clip(1, &source, 0.0, 2.0, 1.0),
            clip(2, &source, 1.0, 4.0, 3.0),
            clip(3, &source, 4.0, 5.0, 7.0),
            clip(4, &source, 0.0, 1.0, 0.0),
        ],
        timeline: vec![
            TimelineTrack {
                id: TrackId(1),
                clips: vec![ClipId(1), ClipId(2), ClipId(3)],
            },
            TimelineTrack {
                id: TrackId(2),
                clips: vec![ClipId(4)],
            },
        ],
        filters: vec![],
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };
    Editor::new(project, registry()).unwrap()
}

/// The start of each clip of `ids`, in seconds.
fn offsets(project: &EditProject, ids: &[u64]) -> Vec<f64> {
    ids.iter()
        .map(|&id| clip_in(project, id).timeline_offset.get())
        .collect()
}

#[test]
fn reorder_clip_moves_a_clip_and_puts_its_track_back_to_back() {
    let mut editor = three_clip_editor();

    editor
        .apply(Edit::ReorderClip {
            id: ClipId(3),
            index: 0,
        })
        .unwrap();

    // The track starts where it started, at 1, and each clip starts at the
    // end of the clip before it. The order on the track is the new order.
    let project = editor.project();
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(3), ClipId(1), ClipId(2)]
    );
    assert_eq!(offsets(project, &[3, 1, 2]), vec![1.0, 2.0, 4.0]);
    // The other track, and the ranges of the sources, do not change.
    assert_eq!(clip_ids_of(project, 2), vec![ClipId(4)]);
    assert_eq!(offsets(project, &[4]), vec![0.0]);
    assert_eq!(clip_in(project, 2).in_point, secs(1.0));
    assert_eq!(clip_in(project, 2).out_point, secs(4.0));
}

#[test]
fn reorder_clip_moves_a_clip_later() {
    let mut editor = three_clip_editor();

    editor
        .apply(Edit::ReorderClip {
            id: ClipId(1),
            index: 1,
        })
        .unwrap();

    let project = editor.project();
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(2), ClipId(1), ClipId(3)]
    );
    assert_eq!(offsets(project, &[2, 1, 3]), vec![1.0, 4.0, 6.0]);
}

#[test]
fn move_clip_puts_the_clip_at_the_place_of_its_start_on_its_track() {
    let mut editor = three_clip_editor();

    // Clip 3 moves to the start of its own track and goes first.
    editor
        .apply(Edit::MoveClip {
            id: ClipId(3),
            track: TrackId(1),
            timeline_offset: secs(0.0),
        })
        .unwrap();
    assert_eq!(
        clip_ids_of(editor.project(), 1),
        vec![ClipId(3), ClipId(1), ClipId(2)]
    );

    // Clip 4 comes from track 2 and starts between clip 3 and clip 1.
    editor
        .apply(Edit::MoveClip {
            id: ClipId(4),
            track: TrackId(1),
            timeline_offset: secs(0.5),
        })
        .unwrap();
    assert_eq!(
        clip_ids_of(editor.project(), 1),
        vec![ClipId(3), ClipId(4), ClipId(1), ClipId(2)]
    );
    assert!(clip_ids_of(editor.project(), 2).is_empty());
}

#[test]
fn move_clip_to_the_start_of_another_clip_puts_it_after_that_clip() {
    let mut editor = three_clip_editor();

    // Clip 4 starts at 3, as clip 2 does. Overlap is legal.
    editor
        .apply(Edit::MoveClip {
            id: ClipId(4),
            track: TrackId(1),
            timeline_offset: secs(3.0),
        })
        .unwrap();

    assert_eq!(
        clip_ids_of(editor.project(), 1),
        vec![ClipId(1), ClipId(2), ClipId(4), ClipId(3)]
    );
}

#[test]
fn reorder_clip_counts_the_place_in_the_play_order_of_the_track() {
    // A project file can list the clips of a track in another order than the
    // order of their starts. Here the list of track 1 holds clip 1 at the end,
    // but it still starts first. The play order of the track is 1, 2, 3.
    let mut project = three_clip_editor().project().clone();
    project.timeline[0].clips = vec![ClipId(2), ClipId(3), ClipId(1)];
    let mut editor = Editor::new(project, registry()).unwrap();
    assert_eq!(
        clip_ids_of(editor.project(), 1),
        vec![ClipId(2), ClipId(3), ClipId(1)]
    );

    editor
        .apply(Edit::ReorderClip {
            id: ClipId(2),
            index: 0,
        })
        .unwrap();

    let project = editor.project();
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(2), ClipId(1), ClipId(3)]
    );
    assert_eq!(offsets(project, &[2, 1, 3]), vec![1.0, 4.0, 6.0]);
}

#[test]
fn reorder_clip_to_a_place_past_the_end_of_its_track_fails() {
    let mut editor = three_clip_editor();
    let before = editor.project().clone();

    assert_edit_error(editor.apply(Edit::ReorderClip {
        id: ClipId(1),
        index: 3,
    }));
    assert_edit_error(editor.apply(Edit::ReorderClip {
        id: ClipId(4),
        index: 1,
    }));
    assert_eq!(editor.project(), &before);
}

#[test]
fn reorder_clip_with_a_missing_id_fails() {
    let mut editor = three_clip_editor();

    assert_edit_error(editor.apply(Edit::ReorderClip {
        id: ClipId(50),
        index: 0,
    }));
}

#[test]
fn one_undo_puts_a_reordered_track_back() {
    let mut editor = three_clip_editor();
    let before = editor.project().clone();
    editor
        .apply(Edit::ReorderClip {
            id: ClipId(3),
            index: 0,
        })
        .unwrap();

    assert!(editor.undo());

    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
}

// Tests of `Edit::append_recording`.

#[test]
fn append_recording_adds_the_whole_recording_after_the_end_of_the_timeline_on_the_first_track() {
    let mut editor = three_clip_editor();
    let mut longer = Recording::test_fixture();
    longer.duration = 3.5;
    let longer = Arc::new(longer);

    let edit = Edit::append_recording(editor.project(), Arc::clone(&longer)).unwrap();
    editor.apply(edit).unwrap();

    // The timeline ends at 8, the end of clip 3. The largest id was 4.
    let project = editor.project();
    let added = clip_in(project, 5);
    assert!(Arc::ptr_eq(&added.source, &longer));
    assert_eq!(added.in_point, Seconds::ZERO);
    assert_eq!(added.out_point, secs(3.5));
    assert_eq!(added.timeline_offset, secs(8.0));
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(1), ClipId(2), ClipId(3), ClipId(5)]
    );
    assert_eq!(project.duration(), 11.5);
}

#[test]
fn append_recording_to_a_project_with_no_track_fails() {
    let result = Edit::append_recording(&EditProject::default(), source());

    assert!(matches!(result, Err(NleError::EditError(_))), "{result:?}");
}

#[test]
fn append_recording_with_a_duration_that_is_not_a_time_fails() {
    let mut broken = Recording::test_fixture();
    broken.duration = f64::NAN;

    let result = Edit::append_recording(&project(), Arc::new(broken));

    assert!(
        matches!(result, Err(NleError::InvalidTime(_))),
        "{result:?}"
    );
}

// Tests of filter edits.

fn filter_names(project: &EditProject) -> Vec<&str> {
    project.filters.iter().map(|f| f.kind.as_str()).collect()
}

fn editor_with_one_filter() -> Editor {
    let mut editor = editor();
    editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: filter("a"),
        })
        .unwrap();
    editor
}

#[test]
fn add_filter_inserts_at_the_front_and_at_the_end() {
    let mut editor = editor_with_one_filter();

    editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: filter("front"),
        })
        .unwrap();
    editor
        .apply(Edit::AddFilter {
            index: 2,
            filter: filter("back"),
        })
        .unwrap();

    assert_eq!(filter_names(editor.project()), vec!["front", "a", "back"]);
}

#[test]
fn add_filter_past_the_end_fails() {
    let mut editor = editor_with_one_filter();

    assert_edit_error(editor.apply(Edit::AddFilter {
        index: 2,
        filter: filter("b"),
    }));
}

#[test]
fn remove_filter_removes_at_a_valid_index_and_fails_past_the_end() {
    let mut editor = editor_with_one_filter();

    assert_edit_error(editor.apply(Edit::RemoveFilter { index: 1 }));
    editor.apply(Edit::RemoveFilter { index: 0 }).unwrap();

    assert!(editor.project().filters.is_empty());
}

#[test]
fn replace_filter_replaces_at_a_valid_index_and_fails_past_the_end() {
    let mut editor = editor_with_one_filter();

    assert_edit_error(editor.apply(Edit::ReplaceFilter {
        index: 1,
        filter: filter("b"),
    }));
    editor
        .apply(Edit::ReplaceFilter {
            index: 0,
            filter: filter("b"),
        })
        .unwrap();

    assert_eq!(filter_names(editor.project()), vec!["b"]);
}

fn analyzer(name: &str) -> AppliedAnalyzer {
    AppliedAnalyzer {
        kind: FilterKind::new(name),
        options: FilterOptions::new(),
    }
}

/// The names of the analyzers of the project of `editor`.
fn analyzer_names(editor: &Editor) -> Vec<&str> {
    let analyzers = editor.project().analyzers.iter();
    analyzers.map(|analyzer| analyzer.kind.as_str()).collect()
}

#[test]
fn the_edits_of_the_analyzers_change_their_list_and_each_one_is_one_undo_step() {
    let mut editor = Editor::new(project(), registry()).unwrap();
    for name in ["a", "b"] {
        let analyzer = analyzer(name);
        editor.apply(Edit::AddAnalyzer { analyzer }).unwrap();
    }
    assert_eq!(analyzer_names(&editor), ["a", "b"]);
    editor
        .apply(Edit::ReplaceAnalyzer {
            index: 1,
            analyzer: analyzer("c"),
        })
        .unwrap();
    assert_eq!(analyzer_names(&editor), ["a", "c"]);
    editor.apply(Edit::RemoveAnalyzer { index: 0 }).unwrap();
    assert_eq!(analyzer_names(&editor), ["c"]);

    for names in [&["a", "c"][..], &["a", "b"], &["a"], &[]] {
        assert!(editor.undo());
        assert_eq!(analyzer_names(&editor), names);
    }
    for names in [&["a"][..], &["a", "b"], &["a", "c"], &["c"]] {
        assert!(editor.redo().unwrap());
        assert_eq!(analyzer_names(&editor), names);
    }
}

fn renderer(name: &str) -> AppliedRenderer {
    AppliedRenderer {
        kind: FilterKind::new(name),
        options: FilterOptions::new(),
    }
}

/// The names of the renderers of the project of `editor`.
fn renderer_names(editor: &Editor) -> String {
    let renderers = editor.project().renderers.iter();
    renderers.map(|renderer| renderer.kind.as_str()).collect()
}

#[test]
fn the_edits_of_the_renderers_change_their_list_and_each_one_is_one_undo_step() {
    let mut editor = Editor::new(project(), registry()).unwrap();
    let edits = [
        (
            Edit::AddRenderer {
                renderer: renderer("a"),
            },
            "a",
        ),
        (
            Edit::AddRenderer {
                renderer: renderer("b"),
            },
            "ab",
        ),
        (
            Edit::AddRenderer {
                renderer: renderer("c"),
            },
            "abc",
        ),
        (Edit::MoveRenderer { from: 0, to: 2 }, "bca"),
        (Edit::MoveRenderer { from: 2, to: 1 }, "bac"),
        (
            Edit::ReplaceRenderer {
                index: 1,
                renderer: renderer("d"),
            },
            "bdc",
        ),
        (Edit::RemoveRenderer { index: 0 }, "dc"),
    ];
    let mut before = vec![""];
    for (edit, names) in &edits {
        editor.apply(edit.clone()).unwrap();
        assert_eq!(renderer_names(&editor), *names, "{edit:?}");
        before.push(names);
    }
    before.pop();
    while let Some(names) = before.pop() {
        assert!(editor.undo());
        assert_eq!(renderer_names(&editor), names);
    }
    for (edit, names) in &edits {
        assert!(editor.redo().unwrap());
        assert_eq!(renderer_names(&editor), *names, "{edit:?}");
    }
}

#[test]
fn an_edit_of_a_renderer_past_the_end_fails() {
    let mut editor = Editor::new(project(), registry()).unwrap();
    let renderer = renderer("a");
    editor
        .apply(Edit::AddRenderer {
            renderer: renderer.clone(),
        })
        .unwrap();
    for edit in [
        Edit::RemoveRenderer { index: 1 },
        Edit::ReplaceRenderer { index: 1, renderer },
        Edit::MoveRenderer { from: 1, to: 0 },
        Edit::MoveRenderer { from: 0, to: 1 },
    ] {
        assert_edit_error(editor.apply(edit));
        assert_eq!(renderer_names(&editor), "a");
    }
}

/// A render can take many seconds, and an analyzer or a renderer changes nothing
/// in it. Thus an edit of one of them, its undo, and its redo keep the render of
/// the project.
#[test]
fn an_edit_of_an_analyzer_or_of_a_renderer_keeps_the_render() {
    let mut editor = Editor::new(project(), registry()).unwrap();
    let render = editor.render().unwrap();
    let same = |editor: &Editor| Arc::ptr_eq(&editor.render().unwrap(), &render);

    for edit in [
        Edit::AddAnalyzer {
            analyzer: analyzer("a"),
        },
        Edit::ReplaceAnalyzer {
            index: 0,
            analyzer: analyzer("b"),
        },
        Edit::RemoveAnalyzer { index: 0 },
        Edit::AddRenderer {
            renderer: renderer("a"),
        },
        Edit::AddRenderer {
            renderer: renderer("b"),
        },
        Edit::MoveRenderer { from: 0, to: 1 },
        Edit::ReplaceRenderer {
            index: 0,
            renderer: renderer("c"),
        },
        Edit::RemoveRenderer { index: 0 },
    ] {
        editor.apply(edit.clone()).unwrap();
        assert!(same(&editor), "{edit:?}");
        assert!(editor.undo());
        assert!(same(&editor), "the undo of {edit:?}");
        assert!(editor.redo().unwrap());
        assert!(same(&editor), "the redo of {edit:?}");
    }

    let id = TrackId(99);
    editor.apply(Edit::AddTrack { id }).unwrap();
    assert!(!same(&editor), "a different edit makes the render again");
}

#[test]
fn an_edit_of_an_analyzer_past_the_end_fails() {
    let mut editor = Editor::new(project(), registry()).unwrap();
    assert_edit_error(editor.apply(Edit::RemoveAnalyzer { index: 0 }));
    assert_edit_error(editor.apply(Edit::ReplaceAnalyzer {
        index: 0,
        analyzer: analyzer("a"),
    }));
}

#[test]
fn set_filters_replaces_the_whole_list_and_one_undo_puts_it_back() {
    let mut editor = editor_with_one_filter();

    editor
        .apply(Edit::SetFilters {
            filters: vec![filter("b"), filter("c")],
        })
        .unwrap();
    assert_eq!(filter_names(editor.project()), vec!["b", "c"]);

    assert!(editor.undo());
    assert_eq!(filter_names(editor.project()), vec!["a"]);
}

#[test]
fn add_filter_with_a_backwards_range_fails_as_an_invalid_project() {
    let mut editor = editor();

    assert_invalid_project(editor.apply(Edit::AddFilter {
        index: 0,
        filter: AppliedFilter {
            kind: FilterKind::new("a"),
            region: FilterRegion::Range {
                start: secs(3.0),
                end: secs(1.0),
            },
            options: FilterOptions::new(),
        },
    }));
}

// Tests of undo and redo.

fn add_track(editor: &mut Editor, id: u64) {
    editor.apply(Edit::AddTrack { id: TrackId(id) }).unwrap();
}

#[test]
fn undo_restores_the_exact_project_before_the_edit() {
    let mut editor = editor();
    let before = editor.project().clone();
    editor
        .apply(Edit::TrimClip {
            id: ClipId(1),
            in_point: secs(1.0),
            out_point: secs(2.0),
        })
        .unwrap();

    assert!(editor.undo());

    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
    assert!(editor.can_redo());
}

#[test]
fn redo_replays_the_edit_to_the_exact_project_after_it() {
    let mut editor = editor();
    add_track(&mut editor, 7);
    let after = editor.project().clone();
    assert!(editor.undo());

    assert!(editor.redo().unwrap());

    assert_eq!(editor.project(), &after);
    assert!(editor.can_undo());
    assert!(!editor.can_redo());
}

#[test]
fn three_edits_undo_in_reverse_order_and_redo_in_order() {
    let mut editor = editor();
    let mut states = vec![editor.project().clone()];
    for id in [10, 11, 12] {
        add_track(&mut editor, id);
        states.push(editor.project().clone());
    }

    for expected in states.iter().rev().skip(1) {
        assert!(editor.undo());
        assert_eq!(editor.project(), expected);
    }
    assert!(!editor.undo());
    for expected in states.iter().skip(1) {
        assert!(editor.redo().unwrap());
        assert_eq!(editor.project(), expected);
    }
    assert!(!editor.redo().unwrap());
}

#[test]
fn undo_with_nothing_to_undo_is_false() {
    let mut editor = editor();

    assert!(!editor.undo());
    assert_eq!(editor.project(), &project());
}

#[test]
fn redo_with_nothing_to_redo_is_ok_false() {
    let mut editor = editor();

    assert!(!editor.redo().unwrap());
}

#[test]
fn a_new_edit_after_an_undo_clears_the_redo_history() {
    let mut editor = editor();
    add_track(&mut editor, 7);
    assert!(editor.undo());
    assert!(editor.can_redo());

    add_track(&mut editor, 8);

    assert!(!editor.can_redo());
    assert!(!editor.redo().unwrap());
}

// A refused edit changes nothing.

#[test]
fn a_refused_edit_changes_neither_the_project_nor_the_history() {
    let mut editor = editor();
    add_track(&mut editor, 7);
    add_track(&mut editor, 8);
    assert!(editor.undo());
    let project_before = editor.project().clone();

    // An EditError and an InvalidProject.
    assert_edit_error(editor.apply(Edit::RemoveClip { id: ClipId(50) }));
    assert_invalid_project(editor.apply(Edit::TrimClip {
        id: ClipId(1),
        in_point: secs(0.0),
        out_point: secs(9.0),
    }));

    assert_eq!(editor.project(), &project_before);
    assert!(editor.can_undo());
    assert!(editor.can_redo());
    assert!(editor.redo().unwrap());
    assert_eq!(
        editor.project().timeline.last().map(|t| t.id),
        Some(TrackId(8))
    );
}

// Tests of `Editor::render`.

#[test]
fn render_equals_the_registry_render_of_an_edited_project() {
    let mut editor = editor();
    editor
        .apply(Edit::TrimClip {
            id: ClipId(1),
            in_point: secs(0.0),
            out_point: secs(3.0),
        })
        .unwrap();
    editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: filter("double"),
        })
        .unwrap();

    let rendered = editor.render().unwrap();

    assert_eq!(*rendered, registry().render(editor.project()).unwrap());
    // The filter doubled the time of the event at 1.5.
    assert!(rendered.events.iter().any(|e| e.time == 3.0));
}

// An edit never changes a source.

#[test]
fn edits_renders_and_undo_never_change_the_source() {
    let held = source();
    let deep_copy: Recording = (*held).clone();
    let project = EditProject {
        clips: vec![clip(1, &held, 0.0, 5.0, 0.0)],
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: vec![ClipId(1)],
        }],
        filters: vec![],
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };
    let mut editor = Editor::new(project, registry()).unwrap();

    editor
        .apply(Edit::TrimClip {
            id: ClipId(1),
            in_point: secs(1.0),
            out_point: secs(4.0),
        })
        .unwrap();
    editor.apply(Edit::AddTrack { id: TrackId(2) }).unwrap();
    editor
        .apply(Edit::MoveClip {
            id: ClipId(1),
            track: TrackId(2),
            timeline_offset: secs(2.0),
        })
        .unwrap();
    editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: filter("double"),
        })
        .unwrap();
    editor.render().unwrap();
    while editor.undo() {}

    assert_eq!(*held, deep_copy);
    assert!(Arc::ptr_eq(&editor.project().clips[0].source, &held));
    assert_eq!(editor.project().clips[0].in_point, secs(0.0));
}

// Tests of `Editor::save_recording`.

fn trimmed_editor() -> Editor {
    let mut editor = editor();
    editor
        .apply(Edit::TrimClip {
            id: ClipId(1),
            in_point: secs(0.0),
            out_point: secs(1.0),
        })
        .unwrap();
    editor
}

#[tokio::test]
async fn save_recording_writes_the_rendered_recording() {
    let editor = trimmed_editor();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");

    editor
        .save_recording(file.to_string_lossy().to_string(), None)
        .await
        .unwrap();

    let loaded = Recording::load(&file).unwrap();
    assert_eq!(loaded, *editor.render().unwrap());
    assert_ne!(loaded, Recording::test_fixture());
}

#[tokio::test]
async fn the_save_future_does_not_borrow_the_editor() {
    let editor = trimmed_editor();
    let expected = editor.render().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");

    let future = editor.save_recording(file.to_string_lossy().to_string(), None);
    drop(editor);
    future.await.unwrap();

    assert_eq!(Recording::load(&file).unwrap(), *expected);
}

#[tokio::test]
async fn save_recording_gzips_a_gz_name_when_compress_is_absent() {
    let editor = trimmed_editor();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json.gz");

    editor
        .save_recording(file.to_string_lossy().to_string(), None)
        .await
        .unwrap();

    assert!(std::fs::read(&file).unwrap().starts_with(&[0x1f, 0x8b]));
}

#[tokio::test]
async fn save_recording_refuses_a_txt_name() {
    let editor = trimmed_editor();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.txt");

    let result = editor
        .save_recording(file.to_string_lossy().to_string(), None)
        .await;

    assert!(matches!(result, Err(NleError::SaveError(_))), "{result:?}");
    assert!(!file.exists());
}

// Tests of chapter edits.

fn chapter(id: u64, time: f64, label: &str) -> ChapterMarker {
    ChapterMarker {
        id: ChapterId(id),
        time: secs(time),
        label: label.to_string(),
    }
}

#[test]
fn add_chapter_appends_the_marker_and_undo_and_redo_move_it() {
    let mut editor = editor();
    let before = editor.project().clone();

    editor
        .apply(Edit::AddChapter {
            chapter: chapter(1, 2.5, "Intro"),
        })
        .unwrap();
    assert_eq!(editor.project().chapters, vec![chapter(1, 2.5, "Intro")]);

    assert!(editor.undo());
    assert_eq!(editor.project(), &before);

    assert!(editor.redo().unwrap());
    assert_eq!(editor.project().chapters, vec![chapter(1, 2.5, "Intro")]);
}

#[test]
fn add_chapter_with_an_id_in_use_is_refused_and_changes_nothing() {
    let mut editor = editor();
    editor
        .apply(Edit::AddChapter {
            chapter: chapter(1, 2.5, "Intro"),
        })
        .unwrap();
    let before = editor.project().clone();

    assert_edit_error(editor.apply(Edit::AddChapter {
        chapter: chapter(1, 4.0, "Other"),
    }));

    assert_eq!(editor.project(), &before);
}

#[test]
fn remove_chapter_of_a_missing_id_is_refused() {
    let mut editor = editor();
    let before = editor.project().clone();

    assert_edit_error(editor.apply(Edit::RemoveChapter { id: ChapterId(5) }));

    assert_eq!(editor.project(), &before);
}

#[test]
fn remove_chapter_removes_the_marker_and_undo_gives_it_back() {
    let mut editor = editor();
    editor
        .apply(Edit::AddChapter {
            chapter: chapter(1, 2.5, "Intro"),
        })
        .unwrap();

    editor
        .apply(Edit::RemoveChapter { id: ChapterId(1) })
        .unwrap();
    assert!(editor.project().chapters.is_empty());

    assert!(editor.undo());
    assert_eq!(editor.project().chapters, vec![chapter(1, 2.5, "Intro")]);
}

#[test]
fn update_chapter_changes_the_time_and_the_label_and_undo_restores_them() {
    let mut editor = editor();
    editor
        .apply(Edit::AddChapter {
            chapter: chapter(1, 2.5, "Intro"),
        })
        .unwrap();

    editor
        .apply(Edit::UpdateChapter {
            id: ChapterId(1),
            time: secs(3.0),
            label: "日本語".to_string(),
        })
        .unwrap();
    assert_eq!(editor.project().chapters, vec![chapter(1, 3.0, "日本語")]);

    assert!(editor.undo());
    assert_eq!(editor.project().chapters, vec![chapter(1, 2.5, "Intro")]);
}

#[test]
fn update_chapter_of_a_missing_id_is_refused() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::UpdateChapter {
        id: ChapterId(5),
        time: secs(1.0),
        label: "x".to_string(),
    }));
}

#[test]
fn update_chapter_with_a_blank_label_is_refused_and_changes_nothing() {
    let mut editor = editor();
    editor
        .apply(Edit::AddChapter {
            chapter: chapter(1, 2.5, "Intro"),
        })
        .unwrap();
    let before = editor.project().clone();

    assert_invalid_project(editor.apply(Edit::UpdateChapter {
        id: ChapterId(1),
        time: secs(3.0),
        label: " ".to_string(),
    }));

    assert_eq!(editor.project(), &before);
}

// Tests of `Editor::export`.

fn recording_request(file: &std::path::Path) -> ExportRequest {
    ExportRequest {
        output_path: file.to_path_buf(),
        target: ExportTarget::Recording {
            compress: Some(false),
        },
    }
}

#[tokio::test]
async fn export_reports_rendering_first_and_writes_the_rendered_recording() {
    let editor = trimmed_editor();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");
    let reported = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let collected = Arc::clone(&reported);

    let result = editor
        .export(recording_request(&file), move |progress| {
            collected.lock().unwrap().push(progress);
        })
        .await;

    assert_eq!(
        *reported.lock().unwrap(),
        [ExportProgress::Rendering, ExportProgress::Writing]
    );
    assert_eq!(result.unwrap(), file);
    assert_eq!(Recording::load(&file).unwrap(), *editor.render().unwrap());
}

#[tokio::test]
async fn the_export_future_does_not_borrow_the_editor() {
    let editor = trimmed_editor();
    let expected = editor.render().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");

    let future = editor.export(recording_request(&file), |_| {});
    drop(editor);
    future.await.unwrap();

    assert_eq!(Recording::load(&file).unwrap(), *expected);
}

#[tokio::test]
async fn export_writes_the_render_with_the_filters_of_the_project() {
    let mut editor = dilation_editor();
    editor.apply(dilation(10.0, 2.0)).unwrap();
    let unfiltered = dilation_editor().render().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");

    editor
        .export(recording_request(&file), |_| {})
        .await
        .unwrap();

    let written = Recording::load(&file).unwrap();
    assert_eq!(written, *editor.render().unwrap());
    assert_ne!(written.duration, unfiltered.duration);
}

/// The project with one keystroke HUD filter. `theme` is the value of the
/// theme option, or `None` for a filter with no theme option.
fn hud_editor(theme: Option<&str>) -> Editor {
    use crate::filters::keystroke_hud::{kind, THEME_OPTION};
    let mut options = FilterOptions::new();
    if let Some(name) = theme {
        options = options.with(THEME_OPTION, name);
    }
    let mut project = project();
    project.filters.push(AppliedFilter {
        kind: kind(),
        region: FilterRegion::All,
        options,
    });
    Editor::new(project, Arc::new(crate::filters::registry())).unwrap()
}

#[test]
fn render_in_fades_the_hud_from_the_background_of_its_theme() {
    assert_ne!(
        hud_editor(None).render().unwrap(),
        hud_editor(Some("dracula")).render().unwrap(),
        "the theme must change the render, or the test proves nothing"
    );
    for theme in crate::export::Theme::ALL {
        for option in [None, Some("monokai")] {
            assert_eq!(
                hud_editor(option).render_in(theme).unwrap(),
                hud_editor(Some(theme.as_str())).render().unwrap(),
                "{option:?} in {theme:?}"
            );
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_web_page_fades_the_hud_from_the_background_of_the_export_theme() {
    use crate::commands::tests::{finder_vars, home_with_beta_script};
    use crate::export::Theme;

    assert_ne!(
        hud_editor(None).render().unwrap(),
        hud_editor(Some("dracula")).render().unwrap(),
        "the theme must change the render, or the test proves nothing"
    );
    let home = home_with_beta_script(crate::export::tests::COPYING_BETA);
    for option in [None, Some("monokai")] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("page.html");
        let request = ExportRequest {
            output_path: file.clone(),
            target: ExportTarget::Web {
                theme: Theme::Dracula,
                compress: false,
            },
        };

        hud_editor(option)
            .export_with(request, |_| {}, Machine::with_vars(finder_vars(&home)))
            .await
            .unwrap();

        // The expected render takes the same round trip through a file, which
        // rounds the event times.
        let expected_file = dir.path().join("expected.json");
        hud_editor(Some("dracula"))
            .export(recording_request(&expected_file), |_| {})
            .await
            .unwrap();
        assert_eq!(
            Recording::load(&file).unwrap(),
            Recording::load(&expected_file).unwrap(),
            "{option:?}"
        );
    }
}

/// `hud_editor`, with a terminal that has room for one box of the HUD. Thus the
/// frames of its video are small.
#[cfg(unix)]
fn small_hud_editor(theme: Option<&str>) -> Editor {
    let mut project = hud_editor(theme).project().clone();
    for clip in &mut project.clips {
        clip.source = Arc::new(Recording {
            width: 12,
            height: 6,
            ..Recording::clone(&clip.source)
        });
    }
    Editor::new(project, Arc::new(crate::filters::registry())).unwrap()
}

/// The frames that `export` gives to FFmpeg.
#[cfg(unix)]
async fn frames<F>(
    theme: crate::export::Theme,
    export: impl FnOnce(ExportRequest, Machine) -> F,
) -> Vec<u8>
where
    F: std::future::Future<Output = Result<PathBuf, NleError>>,
{
    let machine = crate::export::video::tests::FakeMachine::that_keeps_frames();
    let dir = tempfile::tempdir().unwrap();
    let request = ExportRequest {
        output_path: dir.path().join("out.mp4"),
        // The frame at 1.6 s is in the middle of a fade of the HUD.
        target: ExportTarget::Video {
            theme,
            fps: std::num::NonZeroU32::new(5),
            resolution: None,
            optimize_web: false,
        },
    };
    let file = export(request, machine.machine()).await.unwrap();
    std::fs::read(file).unwrap()
}

#[cfg(unix)]
#[tokio::test]
async fn a_video_fades_the_hud_from_the_background_of_the_export_theme() {
    use crate::export::{export_recording_with, Theme};

    // The frames of a render whose HUD fades from the background of `hud`.
    let drawn = |hud: &'static str, theme| {
        let render = small_hud_editor(Some(hud)).render().unwrap();
        frames(theme, move |request, machine| {
            export_recording_with(
                render,
                PreparedRenderers::default(),
                request,
                |_| {},
                machine,
            )
        })
    };
    for (option, theme, other) in [
        (None, Theme::Dracula, "auto"),
        (Some("monokai"), Theme::Dracula, "monokai"),
        (Some("dracula"), Theme::Auto, "dracula"),
    ] {
        let expected = drawn(theme.as_str(), theme).await;
        assert!(
            drawn(other, theme).await != expected,
            "the theme of the HUD must change the frames, or the test proves nothing"
        );
        let editor = small_hud_editor(option);
        let exported = frames(theme, |request, machine| {
            editor.export_with(request, |_| {}, machine)
        });
        assert!(exported.await == expected, "{option:?} in {theme:?}");
    }
}

/// A project that names a plugin which is not there still exports to each file
/// with no frame. A video fails before FFmpeg starts, thus the old file stays.
#[cfg(unix)]
#[tokio::test]
async fn only_a_video_takes_the_renderers_of_the_project() {
    use crate::commands::tests::{finder_vars, home_with_beta_script};
    use crate::export::{video::tests::FakeMachine, Theme};

    let mut editor = small_hud_editor(None);
    let add = |name: &str| Edit::AddRenderer {
        renderer: renderer(name),
    };
    editor.apply(add("plugin:gone")).unwrap();
    let home = home_with_beta_script(crate::export::tests::COPYING_BETA);
    let dir = tempfile::tempdir().unwrap();
    for (name, target) in [
        ("out.json", ExportTarget::Recording { compress: None }),
        (
            "page.html",
            ExportTarget::Web {
                theme: Theme::Auto,
                compress: false,
            },
        ),
    ] {
        assert!(!target.takes_renderers(), "{name}");
        let output_path = dir.path().join(name);
        let request = ExportRequest {
            output_path: output_path.clone(),
            target,
        };
        let machine = Machine::with_vars(finder_vars(&home));
        let written = editor.export_with(request, |_| {}, machine).await;
        assert_eq!(written.unwrap(), output_path);
    }

    let video = dir.path().join("out.mp4");
    std::fs::write(&video, "the old video").unwrap();
    let target = crate::export::video::tests::four_frames(Theme::Auto);
    assert!(target.takes_renderers());
    let request = ExportRequest {
        output_path: video.clone(),
        target,
    };
    let reported = Arc::new(std::sync::Mutex::new(Vec::new()));
    let stages = Arc::clone(&reported);
    let fake = FakeMachine::that_keeps_frames();
    let result = editor
        .export_with(
            request.clone(),
            move |stage| stages.lock().unwrap().push(stage),
            fake.machine(),
        )
        .await;
    let Err(NleError::RenderError(text)) = result else {
        panic!("expected a RenderError, got {result:?}");
    };
    assert!(text.contains("no renderer plugin `gone`"), "{text}");
    assert_eq!(*reported.lock().unwrap(), []);
    assert_eq!(std::fs::read(&video).unwrap(), b"the old video");

    // The same export runs after a load of the plugin.
    let drawn = Arc::new(std::sync::Mutex::new(Vec::new()));
    let times = Arc::clone(&drawn);
    let mut registry = RendererRegistry::new();
    registry.register(
        FilterKind::new("plugin:gone"),
        Arc::new(move |_: &FilterOptions| {
            let times = Arc::clone(&times);
            Ok(Box::new(
                move |canvas, view: &crate::renderers::FrameView<'_>| {
                    times.lock().unwrap().push(view.time);
                    Ok(canvas)
                },
            ))
        }),
    );
    editor.set_renderers(Arc::new(registry));
    let result = editor.export_with(request, |_| {}, fake.machine()).await;
    assert_eq!(result.unwrap(), video);
    let drawn = drawn.lock().unwrap();
    assert_eq!(drawn.get(..3), Some(&[0.0, 0.25, 0.5][..]));
}

// Tests of `Editor::apply_renderable`.

fn dilation(end: f64, speed: f64) -> Edit {
    use crate::filters::time_dilation::{applied, Speed};
    Edit::AddFilter {
        index: 0,
        filter: applied(
            FilterRegion::Range {
                start: secs(0.0),
                end: secs(end),
            },
            Speed::new(speed).unwrap(),
        ),
    }
}

fn dilation_editor() -> Editor {
    Editor::new(project(), Arc::new(crate::filters::registry())).unwrap()
}

#[test]
fn apply_renderable_refuses_a_filter_that_does_not_render_and_keeps_the_history() {
    let mut editor = dilation_editor();
    editor.apply(Edit::AddTrack { id: TrackId(3) }).unwrap();
    assert!(editor.undo());
    let before = editor.project().clone();
    let could_undo = editor.can_undo();

    let result = editor.apply_renderable(dilation(10.0, 1e-320));

    assert!(
        matches!(result, Err(NleError::RenderError(_))),
        "{result:?}"
    );
    assert_eq!(editor.project(), &before);
    assert_eq!(editor.can_undo(), could_undo);
    assert!(editor.can_redo());
}

#[test]
fn apply_renderable_applies_a_filter_that_renders_and_clears_the_redo_history() {
    let mut editor = dilation_editor();
    editor.apply(Edit::AddTrack { id: TrackId(3) }).unwrap();
    assert!(editor.undo());
    assert!(editor.can_redo());

    editor.apply_renderable(dilation(10.0, 2.0)).unwrap();

    assert_eq!(editor.project().filters.len(), 1);
    assert!(editor.can_undo());
    assert!(!editor.can_redo());
}

// Tests of the marks of the render.

/// The kind of the filter of `marking_registry`.
const MARK_KIND: &str = "mark";

/// A registry with one span filter that keeps its span and adds a mark at
/// 1 s, and the count of the renders that ran that filter.
fn marking_registry() -> (Arc<FilterRegistry>, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let renders = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&renders);
    let mut registry = FilterRegistry::new();
    registry.register_span(FilterKind::new(MARK_KIND), move |mut span, _, _| {
        counter.fetch_add(1, Ordering::SeqCst);
        span.marks.push(Mark {
            time: 1.0,
            label: "m".to_string(),
        });
        Ok(span)
    });
    (Arc::new(registry), renders)
}

fn add_mark() -> Edit {
    Edit::AddFilter {
        index: 0,
        filter: filter(MARK_KIND),
    }
}

fn render_count(renders: &std::sync::atomic::AtomicUsize) -> usize {
    renders.load(std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn rendered_marks_gives_the_marks_of_the_render() {
    let (filters, _) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();

    editor.apply_renderable(add_mark()).unwrap();

    assert_eq!(
        editor.rendered_marks().unwrap(),
        vec![Mark {
            time: 1.0,
            label: "m".to_string()
        }]
    );
}

#[test]
fn rendered_time_map_gives_the_map_from_project_time_to_rendered_time() {
    let mut editor = dilation_editor();
    editor.apply_renderable(dilation(4.0, 2.0)).unwrap();

    let map = editor.rendered_time_map().unwrap();

    assert!((map.project_to_rendered(4.0) - 2.0).abs() < 1e-9, "{map:?}");
    assert!((map.project_to_rendered(5.0) - 3.0).abs() < 1e-9, "{map:?}");
    assert!((map.rendered_to_project(1.0) - 2.0).abs() < 1e-9, "{map:?}");
}

#[test]
fn the_time_map_is_kept_with_the_render_of_the_state() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();

    let first = editor.rendered_time_map().unwrap();
    editor.rendered_duration().unwrap();
    let second = editor.rendered_time_map().unwrap();

    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(render_count(&renders), 1);
}

#[test]
fn rendered_stages_gives_the_timeline_that_each_filter_gets() {
    let mut editor = dilation_editor();
    editor.apply_renderable(dilation(4.0, 2.0)).unwrap();

    let ends: Vec<f64> = editor
        .rendered_stages()
        .unwrap()
        .iter()
        .map(|stage| stage.end)
        .collect();

    // The clip is 5 s long, and the first 4 s play in 2 s.
    assert_eq!(ends, vec![5.0, 3.0]);
}

#[test]
fn rendered_redactions_gives_the_times_of_the_render_of_the_state() {
    use crate::filters::redaction::{self, Find, Redaction, Replacement};
    let mut editor = dilation_editor();
    let event = editor.render().unwrap().events.first().unwrap().clone();
    let find = Find::Text(event.data);
    let redaction = Redaction::new(find, Replacement::Text(String::new()), false).unwrap();
    editor
        .apply_renderable(Edit::AddFilter {
            index: 0,
            filter: redaction::applied(FilterRegion::All, &redaction),
        })
        .unwrap();
    assert_eq!(editor.rendered_redactions().unwrap(), [event.time]);

    assert!(editor.undo());
    assert_eq!(editor.rendered_redactions().unwrap(), [0.0; 0]);
}

#[test]
fn an_edit_that_renders_gives_its_duration_and_its_marks_in_one_render() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();

    editor.apply_renderable(add_mark()).unwrap();
    editor.rendered_duration().unwrap();
    editor.rendered_marks().unwrap();
    editor.rendered_redactions().unwrap();

    assert_eq!(render_count(&renders), 1);
}

#[test]
fn the_recording_for_the_preview_after_an_edit_that_renders_makes_no_second_render() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();

    editor.apply_renderable(add_mark()).unwrap();
    let recording = editor.render().unwrap();

    assert_eq!(render_count(&renders), 1);
    assert_eq!(recording.duration, editor.rendered_duration().unwrap());
}

#[test]
fn after_an_undo_one_render_gives_the_duration_and_the_recording_for_the_preview() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();
    editor.apply(Edit::AddTrack { id: TrackId(3) }).unwrap();
    assert!(editor.undo());

    editor.rendered_duration().unwrap();
    editor.render().unwrap();
    editor.render().unwrap();

    assert_eq!(render_count(&renders), 2);
}

#[test]
fn after_an_edit_with_no_render_one_render_gives_the_duration_and_the_marks() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();
    editor.apply(Edit::AddTrack { id: TrackId(3) }).unwrap();

    editor.rendered_marks().unwrap();
    editor.rendered_duration().unwrap();
    editor.rendered_marks().unwrap();

    assert_eq!(render_count(&renders), 2);
    assert_eq!(editor.rendered_marks().unwrap().len(), 1);
}

#[test]
fn an_undo_gives_the_marks_of_the_project_before_the_edit() {
    let (filters, _) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();
    assert_eq!(editor.rendered_marks().unwrap().len(), 1);

    assert!(editor.undo());

    assert!(editor.rendered_marks().unwrap().is_empty());
    assert!(editor.redo().unwrap());
    assert_eq!(editor.rendered_marks().unwrap().len(), 1);
}

#[test]
fn a_render_that_fails_is_not_kept_and_the_next_read_renders_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let renders = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&renders);
    let mut registry = FilterRegistry::new();
    registry.register_span(FilterKind::new("flaky"), move |mut span, _, _| {
        if counter.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err("the first render fails".to_string());
        }
        span.marks.push(Mark {
            time: 1.0,
            label: "m".to_string(),
        });
        Ok(span)
    });
    let mut editor = Editor::new(project(), Arc::new(registry)).unwrap();
    editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: filter("flaky"),
        })
        .unwrap();

    assert!(editor.rendered_marks().is_err());

    assert_eq!(
        editor.rendered_marks().unwrap(),
        vec![Mark {
            time: 1.0,
            label: "m".to_string()
        }]
    );
    assert_eq!(render_count(&renders), 2);
}

#[tokio::test]
async fn an_export_after_a_kept_render_writes_that_render_with_no_second_render() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();
    let kept = editor.render().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");

    editor
        .export(recording_request(&file), |_| {})
        .await
        .unwrap();

    assert_eq!(render_count(&renders), 1);
    assert_eq!(Recording::load(&file).unwrap(), *kept);
}

#[tokio::test]
async fn an_export_of_a_kept_render_writes_that_render_with_no_copy() {
    let (filters, _renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();
    let kept = Arc::downgrade(&editor.render().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.json");
    let holders = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&holders);

    editor
        .export(recording_request(&file), move |progress| {
            if matches!(progress, ExportProgress::Writing) {
                *seen.lock().unwrap() = Some(kept.strong_count());
            }
        })
        .await
        .unwrap();

    // The editor holds the kept render. A second holder at the write is the
    // export, which thus writes that render and not a copy of it.
    let holders = *holders.lock().unwrap();
    assert!(
        matches!(holders, Some(count) if count > 1),
        "holders of the kept render at the write: {holders:?}"
    );
}

// Tests of the kept render and the theme of a keystroke HUD filter.

#[test]
fn render_in_after_a_kept_render_fades_the_hud_from_the_background_of_its_theme() {
    let editor = hud_editor(None);
    let kept = editor.render().unwrap();
    let dracula = hud_editor(Some("dracula")).render().unwrap();
    assert_ne!(
        kept, dracula,
        "the theme must change the render, or the test proves nothing"
    );

    assert_eq!(
        editor.render_in(crate::export::Theme::Dracula).unwrap(),
        dracula
    );
    // The render in the theme does not take the place of the kept render.
    assert!(Arc::ptr_eq(&editor.render().unwrap(), &kept));
}

#[test]
fn render_in_with_no_hud_gives_the_kept_render_with_no_second_render() {
    let (filters, renders) = marking_registry();
    let mut editor = Editor::new(project(), filters).unwrap();
    editor.apply_renderable(add_mark()).unwrap();
    let kept = editor.render().unwrap();

    for theme in crate::export::Theme::ALL {
        assert!(
            Arc::ptr_eq(&editor.render_in(theme).unwrap(), &kept),
            "{theme:?}"
        );
    }
    assert_eq!(render_count(&renders), 1);
}

/// The preview uses `render_in`. A theme that is not the theme of a HUD filter
/// renders a copy of the project, and an analyzer changes nothing in that copy.
#[test]
fn an_edit_of_an_analyzer_keeps_the_render_in_a_theme() {
    let theme = crate::export::Theme::Dracula;
    let mut editor = hud_editor(None);
    let themed = editor.render_in(theme).unwrap();
    assert_ne!(
        themed,
        editor.render().unwrap(),
        "the theme must change the render, or the test proves nothing"
    );
    let same = |editor: &Editor| Arc::ptr_eq(&editor.render_in(theme).unwrap(), &themed);

    let analyzer = analyzer("a");
    editor.apply(Edit::AddAnalyzer { analyzer }).unwrap();
    assert!(same(&editor), "the edit");
    assert!(editor.undo());
    assert!(same(&editor), "the undo");
    assert!(editor.redo().unwrap());
    assert!(same(&editor), "the redo");
}

/// A kept render in a theme must be the render of the present state, of the
/// present filters, and of the theme of the call.
#[test]
fn the_render_in_a_theme_is_never_an_old_one() {
    use crate::export::Theme;

    let mut editor = hud_editor(None);
    for theme in [Theme::Dracula, Theme::Monokai, Theme::Dracula] {
        assert_eq!(
            editor.render_in(theme).unwrap(),
            hud_editor(Some(theme.as_str())).render().unwrap(),
            "{theme:?}"
        );
    }

    let themed = |editor: &Editor| editor.render_in(Theme::Dracula).unwrap();
    let fresh = |editor: &Editor| {
        let project = editor.project().clone();
        themed(&Editor::new(project, Arc::new(crate::filters::registry())).unwrap())
    };
    let assert_new = |editor: &Editor, old: &Arc<Recording>, step: &str| {
        let new = themed(editor);
        assert!(!Arc::ptr_eq(&new, old), "{step}");
        assert_eq!(new, fresh(editor), "{step}");
        new
    };

    let mut old = themed(&editor);
    editor.apply(dilation(2.0, 2.0)).unwrap();
    old = assert_new(&editor, &old, "the edit");
    assert!(editor.undo());
    old = assert_new(&editor, &old, "the undo");
    assert!(editor.redo().unwrap());
    old = assert_new(&editor, &old, "the redo");
    editor.apply_renderable(dilation(2.0, 4.0)).unwrap();
    old = assert_new(&editor, &old, "the edit with a render");
    editor.set_filters(Arc::new(crate::filters::registry()));
    assert_new(&editor, &old, "the new filters");
}

#[cfg(unix)]
#[tokio::test]
async fn a_web_page_after_a_kept_render_fades_the_hud_from_the_background_of_the_export_theme() {
    use crate::commands::tests::{finder_vars, home_with_beta_script};

    let editor = hud_editor(None);
    let kept = editor.render().unwrap();
    assert_ne!(
        kept,
        hud_editor(Some("dracula")).render().unwrap(),
        "the theme must change the render, or the test proves nothing"
    );
    let home = home_with_beta_script(crate::export::tests::COPYING_BETA);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("page.html");
    let request = ExportRequest {
        output_path: file.clone(),
        target: ExportTarget::Web {
            theme: crate::export::Theme::Dracula,
            compress: false,
        },
    };

    editor
        .export_with(request, |_| {}, Machine::with_vars(finder_vars(&home)))
        .await
        .unwrap();

    // The expected render takes the same round trip through a file, which
    // rounds the event times.
    let expected_file = dir.path().join("expected.json");
    hud_editor(Some("dracula"))
        .export(recording_request(&expected_file), |_| {})
        .await
        .unwrap();
    assert_eq!(
        Recording::load(&file).unwrap(),
        Recording::load(&expected_file).unwrap()
    );
}

// Tests of annotation edits.

use crate::annotation::{AnnotationId, AnnotationMarker, AnnotationPreset};

fn annotation(id: u64, start: f64, text: &str) -> AnnotationMarker {
    AnnotationMarker {
        id: AnnotationId(id),
        start: secs(start),
        duration: secs(2.0),
        content: AnnotationPreset::CalloutBox.content(text.to_string()),
    }
}

#[test]
fn annotation_edits_add_remove_and_update_and_undo_restores_them() {
    let mut editor = editor();
    let before = editor.project().clone();

    editor
        .apply(Edit::AddAnnotation {
            annotation: annotation(1, 1.0, "Intro"),
        })
        .unwrap();
    editor
        .apply(Edit::AddAnnotation {
            annotation: annotation(2, 2.0, "日本語"),
        })
        .unwrap();
    assert_eq!(
        editor.project().annotations,
        vec![annotation(1, 1.0, "Intro"), annotation(2, 2.0, "日本語")]
    );

    editor
        .apply(Edit::UpdateAnnotation {
            annotation: annotation(1, 3.0, "Changed"),
        })
        .unwrap();
    assert_eq!(
        editor.project().annotations,
        vec![annotation(1, 3.0, "Changed"), annotation(2, 2.0, "日本語")]
    );
    assert!(editor.undo());
    assert_eq!(
        editor.project().annotations,
        vec![annotation(1, 1.0, "Intro"), annotation(2, 2.0, "日本語")]
    );

    editor
        .apply(Edit::RemoveAnnotation {
            id: AnnotationId(1),
        })
        .unwrap();
    assert_eq!(
        editor.project().annotations,
        vec![annotation(2, 2.0, "日本語")]
    );
    assert!(editor.undo());
    assert_eq!(editor.project().annotations.len(), 2);

    assert!(editor.undo());
    assert!(editor.undo());
    assert_eq!(editor.project(), &before);
}

#[test]
fn annotation_edits_are_refused_in_their_error_cases_and_change_nothing() {
    let mut editor = editor();
    editor
        .apply(Edit::AddAnnotation {
            annotation: annotation(1, 1.0, "Intro"),
        })
        .unwrap();
    let before = editor.project().clone();

    let used = editor.apply(Edit::AddAnnotation {
        annotation: annotation(1, 4.0, "Other"),
    });
    assert!(
        matches!(&used, Err(NleError::EditError(m)) if m == "annotation 1 is already in use"),
        "{used:?}"
    );
    let missing_remove = editor.apply(Edit::RemoveAnnotation {
        id: AnnotationId(5),
    });
    assert!(
        matches!(&missing_remove, Err(NleError::EditError(m)) if m == "annotation 5 does not exist"),
        "{missing_remove:?}"
    );
    let missing_update = editor.apply(Edit::UpdateAnnotation {
        annotation: annotation(5, 1.0, "x"),
    });
    assert!(
        matches!(&missing_update, Err(NleError::EditError(m)) if m == "annotation 5 does not exist"),
        "{missing_update:?}"
    );
    assert_invalid_project(editor.apply(Edit::UpdateAnnotation {
        annotation: annotation(1, 1.0, " "),
    }));
    assert_invalid_project(editor.apply(Edit::AddAnnotation {
        annotation: annotation(2, 1.0, ""),
    }));

    assert_eq!(editor.project(), &before);
}

// Tests of zoom edits.

use crate::zoom::{ZoomContent, ZoomId, ZoomMarker, ZoomRegion};

fn zoom(id: u64, start: f64, level: f64) -> ZoomMarker {
    ZoomMarker {
        id: ZoomId(id),
        start: secs(start),
        duration: secs(2.0),
        content: ZoomContent {
            level,
            region: ZoomRegion {
                first_row: 0,
                last_row: 9,
                first_column: 0,
                last_column: 39,
            },
            transition_duration: secs(0.5),
        },
    }
}

#[test]
fn zoom_edits_add_remove_and_update_and_undo_restores_them() {
    let mut editor = editor();
    let before = editor.project().clone();

    for zoom in [zoom(1, 1.0, 2.0), zoom(2, 2.0, 3.0)] {
        editor.apply(Edit::AddZoom { zoom }).unwrap();
    }
    assert_eq!(
        editor.project().zooms,
        [zoom(1, 1.0, 2.0), zoom(2, 2.0, 3.0)]
    );

    editor
        .apply(Edit::UpdateZoom {
            zoom: zoom(1, 3.0, 4.0),
        })
        .unwrap();
    assert_eq!(
        editor.project().zooms,
        [zoom(1, 3.0, 4.0), zoom(2, 2.0, 3.0)]
    );
    assert!(editor.undo());
    assert_eq!(
        editor.project().zooms,
        [zoom(1, 1.0, 2.0), zoom(2, 2.0, 3.0)]
    );

    editor.apply(Edit::RemoveZoom { id: ZoomId(1) }).unwrap();
    assert_eq!(editor.project().zooms, [zoom(2, 2.0, 3.0)]);
    assert!(editor.undo());
    assert_eq!(editor.project().zooms.len(), 2);

    assert!(editor.undo());
    assert!(editor.undo());
    assert_eq!(editor.project(), &before);
}

#[test]
fn zoom_edits_are_refused_in_their_error_cases_and_change_nothing() {
    let mut editor = editor();
    editor
        .apply(Edit::AddZoom {
            zoom: zoom(1, 1.0, 2.0),
        })
        .unwrap();
    let before = editor.project().clone();

    for (edit, message) in [
        (
            Edit::AddZoom {
                zoom: zoom(1, 4.0, 2.0),
            },
            "zoom 1 is already in use",
        ),
        (Edit::RemoveZoom { id: ZoomId(5) }, "zoom 5 does not exist"),
        (
            Edit::UpdateZoom {
                zoom: zoom(5, 1.0, 2.0),
            },
            "zoom 5 does not exist",
        ),
    ] {
        let result = editor.apply(edit);
        assert!(
            matches!(&result, Err(NleError::EditError(text)) if text == message),
            "{message}: {result:?}"
        );
    }
    assert_invalid_project(editor.apply(Edit::UpdateZoom {
        zoom: zoom(1, 1.0, 9.0),
    }));
    assert_invalid_project(editor.apply(Edit::AddZoom {
        zoom: zoom(2, 1.0, 0.0),
    }));

    assert_eq!(editor.project(), &before);
}

#[test]
fn set_transition_sets_the_transition_of_the_named_clip_only() {
    let mut editor = editor();
    let fade = Transition::Fade(Fade::default());
    editor
        .apply(Edit::AddClip {
            clip: clip(2, &source(), 0.0, 1.0, 5.0),
            track: TrackId(1),
        })
        .unwrap();

    editor
        .apply(Edit::SetTransition {
            id: ClipId(1),
            transition: fade,
        })
        .unwrap();

    assert_eq!(clip_in(editor.project(), 1).transition, fade);
    assert!(clip_in(editor.project(), 2).transition.is_cut());
}

#[test]
fn undo_of_set_transition_puts_the_old_transition_back() {
    let mut editor = editor();
    let before = editor.project().clone();
    let fade = Transition::Fade(Fade::default());
    editor
        .apply(Edit::SetTransition {
            id: ClipId(1),
            transition: fade,
        })
        .unwrap();
    assert_eq!(clip_in(editor.project(), 1).transition, fade);

    assert!(editor.undo());

    assert_eq!(editor.project(), &before);
    assert!(clip_in(editor.project(), 1).transition.is_cut());
}

#[test]
fn set_transition_with_a_missing_id_fails() {
    let mut editor = editor();

    assert_edit_error(editor.apply(Edit::SetTransition {
        id: ClipId(50),
        transition: Transition::Fade(Fade::default()),
    }));
}

#[test]
fn set_transition_to_a_fade_of_no_duration_fails_as_an_invalid_project() {
    let mut editor = editor();
    let before = editor.project().clone();

    assert_invalid_project(editor.apply(Edit::SetTransition {
        id: ClipId(1),
        transition: Transition::Fade(Fade {
            duration: Seconds::ZERO,
            ..Fade::default()
        }),
    }));

    assert_eq!(editor.project(), &before);
}

// Tests of `Edit::SplitClip`.

/// A recording of 60 s, with the events of the fixture.
fn long_source() -> Arc<Recording> {
    let mut recording = Recording::test_fixture();
    recording.duration = 60.0;
    Arc::new(recording)
}

/// An editor with the given clips, each on its own track. The id of the track
/// is the id of the clip.
fn editor_with_clips(clips: Vec<Clip>) -> Editor {
    let timeline = clips
        .iter()
        .map(|clip| TimelineTrack {
            id: TrackId(clip.id.0),
            clips: vec![clip.id],
        })
        .collect();
    let project = EditProject {
        clips,
        timeline,
        filters: vec![],
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };
    Editor::new(project, registry()).unwrap()
}

/// An editor with the given clips, all on track 1, in the given order.
fn editor_on_one_track(clips: Vec<Clip>) -> Editor {
    let timeline = vec![TimelineTrack {
        id: TrackId(1),
        clips: clips.iter().map(|clip| clip.id).collect(),
    }];
    let project = EditProject {
        clips,
        timeline,
        filters: vec![],
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };
    Editor::new(project, registry()).unwrap()
}

fn range_and_start(project: &EditProject, id: u64) -> (f64, f64, f64) {
    let clip = project.clips.iter().find(|c| c.id == ClipId(id)).unwrap();
    (
        clip.in_point.get(),
        clip.out_point.get(),
        clip.timeline_offset.get(),
    )
}

#[test]
fn split_clip_cuts_a_clip_into_two_at_the_time() {
    let source = long_source();
    let mut editor = editor_with_clips(vec![clip(1, &source, 0.0, 60.0, 0.0)]);

    editor.apply(Edit::SplitClip { at: secs(20.0) }).unwrap();

    let project = editor.project();
    assert_eq!(
        project.clips.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![ClipId(1), ClipId(2)]
    );
    assert_eq!(range_and_start(project, 1), (0.0, 20.0, 0.0));
    assert_eq!(range_and_start(project, 2), (20.0, 60.0, 20.0));
    assert_eq!(clip_ids_of(project, 1), vec![ClipId(1), ClipId(2)]);
    assert!(Arc::ptr_eq(
        &project.clips[0].source,
        &project.clips[1].source
    ));
}

#[test]
fn split_clip_gives_the_second_clip_a_hard_cut_and_keeps_the_fade_of_the_first() {
    let source = long_source();
    let mut first = clip(1, &source, 0.0, 60.0, 0.0);
    let fade = Transition::Fade(Fade {
        duration: secs(2.0),
        ..Fade::default()
    });
    first.transition = fade;
    let mut editor = editor_with_clips(vec![first]);

    editor.apply(Edit::SplitClip { at: secs(20.0) }).unwrap();

    let project = editor.project();
    assert_eq!(project.clips[0].transition, fade);
    assert_eq!(project.clips[1].transition, Transition::Cut);
}

#[test]
fn split_clip_maps_the_time_through_the_in_point_and_the_start_of_the_clip() {
    let source = long_source();
    // The clip shows 10 s to 40 s of the source, from 5 s on the timeline.
    let mut editor = editor_with_clips(vec![clip(1, &source, 10.0, 40.0, 5.0)]);

    editor.apply(Edit::SplitClip { at: secs(12.0) }).unwrap();

    let project = editor.project();
    assert_eq!(range_and_start(project, 1), (10.0, 17.0, 5.0));
    assert_eq!(range_and_start(project, 2), (17.0, 40.0, 12.0));
}

#[test]
fn split_clip_cuts_each_clip_under_the_time_and_one_undo_puts_them_back() {
    let source = long_source();
    let mut editor = editor_with_clips(vec![
        clip(1, &source, 0.0, 30.0, 0.0),
        clip(2, &source, 10.0, 30.0, 5.0),
    ]);
    let before = editor.project().clone();

    editor.apply(Edit::SplitClip { at: secs(10.0) }).unwrap();

    let project = editor.project();
    assert_eq!(project.clips.len(), 4);
    // The new ids follow the order of the timeline: track 1, then track 2.
    assert_eq!(clip_ids_of(project, 1), vec![ClipId(1), ClipId(3)]);
    assert_eq!(clip_ids_of(project, 2), vec![ClipId(2), ClipId(4)]);
    assert_eq!(range_and_start(project, 3), (10.0, 30.0, 10.0));
    assert_eq!(range_and_start(project, 4), (15.0, 30.0, 10.0));
    assert!(editor.undo());
    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
}

#[test]
fn split_clip_keeps_the_clips_of_the_track_in_the_order_of_their_starts() {
    let source = long_source();
    // Clip 1 plays from 0 s to 30 s, and clip 2 plays from 5 s to 25 s on the
    // same track. Overlap is legal, so a cut at 10 s cuts both clips.
    let mut editor = editor_on_one_track(vec![
        clip(1, &source, 0.0, 30.0, 0.0),
        clip(2, &source, 0.0, 20.0, 5.0),
    ]);

    editor.apply(Edit::SplitClip { at: secs(10.0) }).unwrap();

    // Clip 3 is the later piece of clip 1, and clip 4 is the later piece of
    // clip 2. Both start at 10 s, after the start of clip 2 at 5 s.
    let project = editor.project();
    assert_eq!(range_and_start(project, 3), (10.0, 30.0, 10.0));
    assert_eq!(range_and_start(project, 4), (5.0, 20.0, 10.0));
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(1), ClipId(2), ClipId(3), ClipId(4)]
    );
}

#[test]
fn split_clip_puts_the_second_clip_before_a_clip_of_the_track_that_starts_at_the_cut() {
    let source = long_source();
    // Clip 2 starts at 10 s, inside clip 1, so only clip 1 is under 10 s.
    let mut editor = editor_on_one_track(vec![
        clip(1, &source, 0.0, 30.0, 0.0),
        clip(2, &source, 0.0, 5.0, 10.0),
    ]);

    editor.apply(Edit::SplitClip { at: secs(10.0) }).unwrap();

    let project = editor.project();
    assert_eq!(range_and_start(project, 3), (10.0, 30.0, 10.0));
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(1), ClipId(3), ClipId(2)]
    );
}

#[test]
fn split_clip_puts_the_second_clip_before_a_clip_that_starts_at_the_cut_when_the_sum_rounds() {
    let source = long_source();
    // In doubles, 0.0 + ((0.1 + 0.3) - 0.1) is 0.30000000000000004, not 0.3.
    // Clip 2 starts at 0.3 s, so only clip 1 is under 0.3 s.
    let mut editor = editor_on_one_track(vec![
        clip(1, &source, 0.1, 30.0, 0.0),
        clip(2, &source, 0.0, 5.0, 0.3),
    ]);

    editor.apply(Edit::SplitClip { at: secs(0.3) }).unwrap();

    let project = editor.project();
    assert_eq!(
        clip_ids_of(project, 1),
        vec![ClipId(1), ClipId(3), ClipId(2)]
    );
    assert_eq!(range_and_start(project, 3), (0.4, 30.0, 0.3));
}

#[test]
fn split_clip_a_second_time_at_the_same_time_fails_and_changes_nothing() {
    let source = long_source();
    let mut editor = editor_on_one_track(vec![clip(1, &source, 0.1, 30.0, 0.0)]);
    let original = editor.project().clone();
    editor.apply(Edit::SplitClip { at: secs(0.3) }).unwrap();
    let after_first_cut = editor.project().clone();

    // In doubles, the first piece ends at 0.0 + (0.4 - 0.1) =
    // 0.30000000000000004, after 0.3 s. But a cut at 0.3 s gives it no length.
    assert_edit_error(editor.apply(Edit::SplitClip { at: secs(0.3) }));

    assert_eq!(editor.project(), &after_first_cut);
    assert!(editor.undo());
    assert_eq!(editor.project(), &original);
    assert!(!editor.can_undo());
}

#[test]
fn split_clip_with_no_clip_under_the_time_fails_and_changes_nothing() {
    let source = long_source();
    let mut editor = editor_with_clips(vec![clip(1, &source, 0.0, 10.0, 5.0)]);
    let before = editor.project().clone();

    // A gap before the clip, each edge of the clip, and a time after its end.
    for at in [2.0, 5.0, 15.0, 99.0] {
        assert_edit_error(editor.apply(Edit::SplitClip { at: secs(at) }));
    }

    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
}

#[test]
fn split_clip_at_the_end_of_a_clip_fails_when_the_source_time_rounds_down() {
    let source = long_source();
    let mut editor = editor_with_clips(vec![clip(1, &source, 0.0, 5.0, 4.2)]);
    let before = editor.project().clone();

    // In doubles, the clip ends at 4.2 + 5.0 = 9.2, but a cut at 9.2 s has the
    // source time 9.2 - 4.2 = 4.999999999999999, before the out point.
    assert_edit_error(editor.apply(Edit::SplitClip { at: secs(9.2) }));

    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo());
}

#[test]
fn split_clip_refuses_when_no_clip_id_is_free() {
    let source = long_source();
    let mut editor = editor_with_clips(vec![clip(u64::MAX, &source, 0.0, 10.0, 0.0)]);
    let before = editor.project().clone();

    assert_edit_error(editor.apply(Edit::SplitClip { at: secs(5.0) }));

    assert_eq!(editor.project(), &before);
}

// Tests that a cut changes no part of the render (rule 13 of `splice`).

/// A recording of 20 columns by 5 rows and 30 s. Its output events change the
/// screen with text and new lines. They include an event just before 10 s and
/// an event at exactly 10 s.
fn busy_source() -> Arc<Recording> {
    let mut recording = Recording::test_fixture();
    recording.width = 20;
    recording.height = 5;
    recording.duration = 30.0;
    let output = |time: f64, data: &str| crate::types::Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    };
    recording.events = vec![
        output(0.0, "first\r\nsecond"),
        output(2.0, "\x1b[31mred\r\n"),
        output(4.0, "four\r\nfour b"),
        output(5.0, "five\r\n"),
        output(9.99, "\x1b[1mbold"),
        output(10.0, "ten\r\n"),
        output(12.0, "twelve\r\n"),
        output(20.0, "twenty\r\n"),
        output(29.5, "end"),
    ];
    Arc::new(recording)
}

/// An editor with the real filters, a chapter marker, and the given tracks. A
/// track is its id and its clips.
fn render_editor(tracks: Vec<(u64, Vec<Clip>)>) -> Editor {
    let timeline = tracks
        .iter()
        .map(|(id, clips)| TimelineTrack {
            id: TrackId(*id),
            clips: clips.iter().map(|clip| clip.id).collect(),
        })
        .collect();
    let project = EditProject {
        clips: tracks.into_iter().flat_map(|(_, clips)| clips).collect(),
        timeline,
        filters: vec![],
        chapters: vec![ChapterMarker {
            id: ChapterId(1),
            time: secs(10.0),
            label: "Ten".to_string(),
        }],
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    };
    Editor::new(project, Arc::new(crate::filters::registry())).unwrap()
}

/// What a render gives, by value: the recording, the marks, and the time map.
fn render_state(editor: &Editor) -> (Recording, Vec<Mark>, TimeMap) {
    (
        (*editor.render().unwrap()).clone(),
        editor.rendered_marks().unwrap(),
        (*editor.rendered_time_map().unwrap()).clone(),
    )
}

/// Apply one cut for each time of `times`, in order, and check that the
/// render is the same after each cut as before the first one.
fn assert_cuts_keep_the_render(editor: &mut Editor, times: &[f64]) {
    let before = render_state(editor);
    assert!(!before.0.events.is_empty(), "the fixture renders no event");
    for at in times {
        editor.apply(Edit::SplitClip { at: secs(*at) }).unwrap();
        let after = render_state(editor);
        assert_eq!(after.0, before.0, "the recording changed at {at} s");
        assert_eq!(after.1, before.1, "the marks changed at {at} s");
        assert_eq!(after.2, before.2, "the time map changed at {at} s");
    }
}

#[test]
fn a_cut_in_the_middle_of_a_trimmed_clip_keeps_the_render() {
    let source = busy_source();
    // The clip shows 3 s to 25 s of the source, from 2 s on the timeline.
    let mut editor = render_editor(vec![(1, vec![clip(1, &source, 3.0, 25.0, 2.0)])]);

    assert_cuts_keep_the_render(&mut editor, &[12.5]);
}

#[test]
fn a_cut_at_the_time_of_an_event_keeps_the_render() {
    let source = busy_source();
    let mut editor = render_editor(vec![(1, vec![clip(1, &source, 3.0, 25.0, 2.0)])]);

    // The event at 10 s of the source is at 9 s on the timeline.
    assert_cuts_keep_the_render(&mut editor, &[9.0]);
}

#[test]
fn a_chain_of_cuts_keeps_the_render() {
    let source = busy_source();
    let mut editor = render_editor(vec![(1, vec![clip(1, &source, 3.0, 25.0, 2.0)])]);

    assert_cuts_keep_the_render(&mut editor, &[10.0, 20.0]);
    assert_eq!(editor.project().clips.len(), 3);
}

#[test]
fn a_second_cut_inside_the_earlier_piece_keeps_the_render() {
    let source = busy_source();
    let mut editor = render_editor(vec![(1, vec![clip(1, &source, 0.0, 25.0, 0.0)])]);

    // In doubles, the middle piece ends at 2.9749999999999996, before the
    // start of the later piece at 2.975.
    assert_cuts_keep_the_render(&mut editor, &[2.975, 0.829]);
    assert_eq!(editor.project().clips.len(), 3);
}

#[test]
fn a_second_cut_inside_the_earlier_piece_of_a_trimmed_clip_keeps_the_render() {
    let source = busy_source();
    let mut editor = render_editor(vec![(1, vec![clip(1, &source, 1.0, 25.0, 1.0)])]);

    // In doubles, the middle piece ends at 3.2940000000000005, after the
    // start of the later piece at 3.294.
    assert_cuts_keep_the_render(&mut editor, &[3.294, 1.285]);
    assert_eq!(editor.project().clips.len(), 3);
}

/// The last time, in milliseconds after the start of the clip, of the grid of
/// `each_pair_of_cuts_on_a_grid_leaves_one_clip_that_plays`.
const GRID_END_MS: u32 = 200;

#[test]
fn each_pair_of_cuts_on_a_grid_leaves_one_clip_that_plays() {
    let source = busy_source();
    let mut broken = Vec::new();
    for start in [0.0, 1.0] {
        let whole = EditProject {
            clips: vec![clip(1, &source, start, 25.0, start)],
            timeline: vec![TimelineTrack {
                id: TrackId(1),
                clips: vec![ClipId(1)],
            }],
            filters: vec![],
            chapters: Vec::new(),
            annotations: Vec::new(),
            zooms: Vec::new(),
            analyzers: Vec::new(),
            renderers: Vec::new(),
        };
        let times: Vec<f64> = (1..=GRID_END_MS)
            .map(|ms| start + f64::from(ms) / 1000.0)
            .collect();
        // Each order of two different times: the second cut is in the earlier
        // piece or in the later piece.
        for &first in &times {
            for &second in times.iter().filter(|&&time| time != first) {
                let mut project = whole.clone();
                for at in [first, second] {
                    Edit::SplitClip { at: secs(at) }
                        .apply_to(&mut project)
                        .unwrap();
                }
                if crate::splice::play_order(&project).len() != 1 {
                    broken.push((start, first, second));
                }
            }
        }
    }

    assert!(
        broken.is_empty(),
        "{} pairs of cuts (start, first cut, second cut) leave more than one clip that plays, for example {:?}",
        broken.len(),
        broken.iter().take(5).collect::<Vec<_>>()
    );
}

#[test]
fn a_cut_inside_the_fade_window_of_a_clip_keeps_the_render() {
    let source = busy_source();
    let first = clip(1, &source, 3.0, 23.0, 0.0);
    let mut second = clip(2, &busy_source(), 5.0, 25.0, 20.0);
    second.transition = Transition::Fade(Fade {
        duration: secs(4.0),
        ..Fade::default()
    });
    let mut editor = render_editor(vec![(1, vec![first, second])]);

    // The first clip ends at 20 s, so its fade window is 16 s to 20 s.
    assert_cuts_keep_the_render(&mut editor, &[18.5]);
}

#[test]
fn a_cut_of_two_clips_on_two_tracks_keeps_the_render() {
    let source = busy_source();
    // Clip 2 on track 2 is cut at 5 s by the start of clip 1 on track 1.
    let covered = clip(2, &source, 0.0, 10.0, 0.0);
    let covering = clip(1, &source, 3.0, 13.0, 5.0);
    let mut editor = render_editor(vec![(1, vec![covering]), (2, vec![covered])]);

    assert_cuts_keep_the_render(&mut editor, &[7.0]);
    assert_eq!(editor.project().clips.len(), 4);
}

// Tests of `Editor::set_filters`.

/// A registry whose filter `shift` moves each event later by `seconds`.
fn shifting(seconds: f64) -> Arc<FilterRegistry> {
    let mut registry = FilterRegistry::new();
    registry.register(FilterKind::new("shift"), move |events, _| {
        Ok(events
            .iter()
            .map(|event| crate::types::Event {
                time: event.time + seconds,
                ..event.clone()
            })
            .collect())
    });
    Arc::new(registry)
}

#[test]
fn a_new_registry_renders_the_project_again_and_keeps_the_history() {
    let first_time = |editor: &Editor| editor.render().map(|recording| recording.events[0].time);
    let mut editor = Editor::new(project(), Arc::new(FilterRegistry::new())).unwrap();
    editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: filter("shift"),
        })
        .unwrap();
    let start = project().clips[0].source.events[0].time;
    assert!(first_time(&editor).is_err(), "no filter has the kind");

    editor.set_filters(shifting(1.0));
    assert_eq!(first_time(&editor).unwrap(), start + 1.0);
    // The editor keeps the render, and a new registry must not show the old one.
    editor.set_filters(shifting(2.0));
    assert_eq!(first_time(&editor).unwrap(), start + 2.0);

    assert!(editor.undo());
    assert_eq!(first_time(&editor).unwrap(), start);
}
