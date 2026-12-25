//! The view of the timeline: the Add Track button, the Cut button, the Pause
//! Tool button, and the zoom buttons, the ruler, the tracks with a block for
//! each clip, the event density of each clip, the marks where the terminal size
//! changes, the chapter markers, a bar for each annotation, a bar for each zoom, a
//! mark for each pause, a mark at each place where a redaction changed an event,
//! the band of the selection, and the playhead.
//!
//! The view shows project time, before the filters. `App` holds the zoom, the
//! scroll, and the selection, so a new recording opens with the whole project
//! in the window and with no selection. The playhead shows at its project
//! time, and a press or a drag on the ruler seeks the time under the pointer
//! through the time map of the render. A drag on an empty area of a track
//! selects the region between the press and the pointer. A drag of the block
//! of a clip moves the clip, with one edit at the release. A drag with Alt
//! held (Option on macOS) reorders the clips of the track instead: an
//! insertion mark shows the new place, and the release gives one edit. A drag
//! of a trim handle at an edge of the block trims the clip, also with one edit
//! at the release. A drag of the bar of an annotation moves the annotation, and
//! a drag of the right edge of the bar changes its duration, each with one edit
//! at the release. Cut cuts each clip under the playhead, with one edit. While
//! the pause tool is on, a click adds a pause at its time, with one edit. The
//! layout math and the rules of the drag are in
//! `crate::timeline`, and this module only draws them and turns the events of
//! the webview into changes of the view, of the transport, and of the project.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use dioxus::html::geometry::{ClientPoint, WheelDelta};
use dioxus::html::input_data::MouseButton;
use dioxus::html::{Key, Modifiers};
use dioxus::prelude::*;

use super::annotations::{bar_label_of, FAILED_PREFIX as ANNOTATION_FAILED_PREFIX};
use super::chapters::edit_document as edit_document_unrendered;
use super::clips::MOVE_FAILED_PREFIX;
use super::pauses::{PauseTool, ADD_PAUSE_FAILED_PREFIX};
use super::preview::{RenderedState, Transport};
use super::zooms::{level_text, place_text};
use super::{edit_document, Document, UNTITLED};
use crate::annotation::{AnnotationId, AnnotationMarker};
use crate::editor::Edit;
use crate::format::{format_clock, format_duration};
use crate::timeline::{
    clip_at, density_path, has_handles, key_action, pause_marks, redaction_marks, ruler_ticks,
    size_marks, tile_width, visible_tiles, wheel_action, AnnotationDrag, BarEnds, ClipDrag,
    ClipEvents, Drag, DragKind, EventCache, Extent, Frame, Grip, KeyAction, PauseMark, Point,
    RedactionMark, RegionDrag, Selected, Selection, SizeMark, Span, Target, TimelineKey, View,
    Wheel, WheelAction, WheelUnit, HANDLE_WIDTH, TILE_WIDTH, TRACK_HEIGHT, ZOOM_STEP,
};
use crate::types::{ChapterMarker, Clip, ClipId, EditProject, Seconds};
use crate::zoom::ZoomMarker;

/// The width of the view in pixels until the first resize event gives the
/// real width. The window opens a little wider than this width.
pub(super) const START_WIDTH: f64 = 1200.0;
/// The height of the event density of a clip, in the units of its path. The
/// style sheet sets the height on the screen, and the path scales to it.
const DENSITY_HEIGHT: f64 = 32.0;
/// The text of the button that adds a track.
const ADD_TRACK_LABEL: &str = "Add Track";
/// The start of the message for a track that the engine does not add.
const ADD_TRACK_FAILED_PREFIX: &str = "Failed to add a track";
/// The text of the button that cuts the clips under the playhead.
const CUT_LABEL: &str = "Cut";
/// The text that shows when the pointer is on the Cut button.
const CUT_TITLE: &str = "Cut each clip under the playhead into two clips at the playhead";
/// The start of the message for a cut that the engine does not apply.
pub(super) const CUT_FAILED_PREFIX: &str = "Failed to cut the clip";
/// The text of the button that turns the pause tool on and off.
const PAUSE_TOOL_LABEL: &str = "Pause Tool";
/// The text that shows when the pointer is on the Pause Tool button.
const PAUSE_TOOL_TITLE: &str =
    "While the tool is on, a click on the timeline adds a pause. Escape turns the tool off";
/// The accessible label of the button that zooms out.
const ZOOM_OUT_LABEL: &str = "Zoom out";
/// The accessible label of the button that zooms in.
const ZOOM_IN_LABEL: &str = "Zoom in";
/// The accessible label of the button that shows the whole project.
const FIT_LABEL: &str = "Show the whole timeline";
/// The accessible label of the area of the ruler and the tracks.
const VIEW_LABEL: &str = "Tracks of the timeline";
/// The class of a tick of the ruler with no label.
const TICK_CLASS: &str = "timeline-tick";
/// The class of a tick of the ruler with a label.
const MAJOR_TICK_CLASS: &str = "timeline-tick timeline-tick-major";
/// The text before the number of a track.
pub(super) const TRACK_PREFIX: &str = "Track";
/// The accessible label of the playhead.
const PLAYHEAD_LABEL: &str = "Playhead";
/// The class of the area of the ruler and the tracks.
const VIEW_CLASS: &str = "timeline-view";
/// The class of the area of the ruler and the tracks while the pause tool is
/// on. The style sheet gives each part of the area a crosshair.
const PAUSING_VIEW_CLASS: &str = "timeline-view timeline-view-pausing";
/// The id of the area of the ruler and the tracks. A scrub, a drag of a clip,
/// and a region drag capture the pointer on it.
const VIEW_ID: &str = "nle-timeline-view";
/// The accessible label of the band of the selection.
const SELECTION_LABEL: &str = "Selection";
/// The class of the band of the selection.
const SELECTION_CLASS: &str = "timeline-selection";
/// The label of the mark of a redaction. It is U+2588 FULL BLOCK, a piece of
/// text that nobody can read.
const REDACTION_ICON: &str = "\u{2588}";
/// The width of the line of the mark of a redaction in pixels, the
/// `border-left` of `.redaction-mark` in the style sheet.
pub(super) const REDACTION_LINE_WIDTH: u32 = 1;
/// The class of the block of a clip.
const CLIP_CLASS: &str = "timeline-clip";
/// The start of the message for a trim of a clip edge that does not apply.
pub(super) const TRIM_FAILED_PREFIX: &str = "Failed to trim the clip";
/// The class of the trim handle at the start of a block.
const START_HANDLE_CLASS: &str = "timeline-trim-handle timeline-trim-handle-start";
/// The class of the trim handle at the end of a block.
const END_HANDLE_CLASS: &str = "timeline-trim-handle timeline-trim-handle-end";
/// The text that shows when the pointer is on the start handle.
const START_HANDLE_TITLE: &str = "Drag to trim the start of the clip";
/// The text that shows when the pointer is on the end handle.
const END_HANDLE_TITLE: &str = "Drag to trim the end of the clip";
/// The class of the block of a clip during its drag.
const DRAGGED_CLIP_CLASS: &str = "timeline-clip timeline-clip-dragged";
/// The class of the block of a clip during its trim.
const TRIMMED_CLIP_CLASS: &str = "timeline-clip timeline-clip-trimmed";
/// The class of the bar of an annotation.
const BAR_CLASS: &str = "annotation-mark";
/// The class of the bar of an annotation during its move.
const DRAGGED_BAR_CLASS: &str = "annotation-mark annotation-mark-dragged";
/// The class of the bar of an annotation during a drag of its right edge.
const RESIZED_BAR_CLASS: &str = "annotation-mark annotation-mark-resized";
/// The class of the handle at the right edge of the bar of an annotation.
const BAR_HANDLE_CLASS: &str = "annotation-mark-handle";
/// The text that shows when the pointer is on the handle of a bar.
const BAR_HANDLE_TITLE: &str = "Drag to change the duration of the annotation";
/// The class of the insertion mark of a reorder drag.
const INSERTION_CLASS: &str = "timeline-insertion-mark";

/// The view of the timeline of the open document. `view` holds the zoom and
/// the scroll, and `transport` holds the playhead and the rate of playback.
/// `banner` holds the message of the error banner: an edit of the view that
/// applies clears it, and a refused edit writes its reason.
///
/// The area of the ruler and the tracks takes the focus, so its keys work on
/// it (see `crate::timeline::key_action`): `+`, `-`, and `0` zoom, and the
/// keys of playback move the playhead. A key that moves the playhead to a new
/// place also moves the window to it. A text field of a panel is outside the
/// area, so its keys never reach these handlers. Cmd or Ctrl with the wheel
/// zooms at the pointer, and a horizontal wheel scrolls (see
/// `crate::timeline::wheel_action`).
///
/// A press of the primary button on the ruler pauses playback and seeks the
/// time under the pointer, and a drag scrubs until the release. The scrub
/// holds the playhead in the window. A press on the label of a chapter seeks
/// the chapter, but a press on a chapter after the end of the render changes
/// nothing (see `Transport::seek_chapter`). During playback, the window moves
/// one width when the playhead leaves it.
///
/// A press of the primary button on an empty area of a track, but not on a
/// clip, pauses playback and seeks the time under the pointer, like a press
/// on the ruler. A drag from there selects the region between the time of the
/// press and the time under the pointer (see `crate::timeline::RegionDrag`),
/// and the playhead stays at the time of the press. A press and a release
/// with no move of `crate::timeline::DRAG_THRESHOLD` pixels is a click that
/// changes no selection. The release ends the drag and keeps the selection.
/// Escape and a cancel of the pointer put back the selection of before the
/// press. A move with no held button ends the drag and keeps the selection
/// that shows. `selection` holds the region (see `crate::timeline::Selection`),
/// and `SelectionBand` draws it. The key `i` sets its start at the playhead,
/// `o` sets its end, and `x` removes it. A press on the scrollbar of the
/// tracks only scrolls them.
///
/// A press of the primary button on the body of the block of a clip
/// (`crate::timeline::Grip::Body`) starts a drag after
/// `crate::timeline::DRAG_THRESHOLD` pixels of move, and a shorter press is a
/// click that moves nothing (see `crate::timeline::ClipDrag`). During the
/// drag, only the style of the block changes, and the release gives one
/// `Edit::MoveClip` to the engine. A press with Alt held (Option on macOS)
/// anywhere on the block, also on a trim handle, starts a reorder drag
/// instead, and a change of Alt during the drag changes nothing. Past the
/// middle of a neighbor clip on its own track, an insertion mark shows the new
/// place of the clip, and the release gives one `Edit::ReorderClip`. On
/// another track, and at the old place, the release applies nothing. During a
/// drag of either kind, only the style of the block and the insertion mark
/// change. Escape, a cancel of the pointer, and a move with no held button
/// stop the drag with no edit. Add Track gives one `Edit::AddTrack` to the
/// engine.
///
/// A press of the primary button on the bar of an annotation starts the drag of
/// the annotation (`crate::timeline::AnnotationDrag`). It is the drag of a clip
/// with a different target (`crate::timeline::Drag`), so it has the same
/// threshold, the same snap, and the same ways to stop. A drag of the body moves
/// the start of the annotation, and a drag of the handle at the right edge
/// changes its duration. During the drag, only the bar changes, and the release
/// gives one `Edit::UpdateAnnotation`, so one undo puts the annotation back. Alt
/// changes nothing. The edit applies in the same way as an edit of the
/// annotation panel, also when the project does not render. A refusal of the
/// engine shows `ANNOTATION_FAILED_PREFIX` in the banner.
///
/// Cut gives one `Edit::SplitClip` at the playhead to the engine, thus each
/// clip under the playhead, on each track, becomes two clips, and one undo
/// puts them back. With no clip under the playhead
/// (`EditProject::clips_under`), Cut changes nothing and the banner does not
/// change. A refusal of the engine shows `CUT_FAILED_PREFIX` in the banner.
///
/// Pause Tool turns `pause_tool` on and off. While the tool is on, a press of
/// the primary button on the area of the ruler and the tracks adds a pause at
/// the time under the pointer, with one edit (see `PauseTool::place`), and the
/// tool stays on. The press moves no playhead, selects nothing, and starts no
/// drag. The press handlers of the block of a clip, of the bar of an
/// annotation, of the label of a redaction over a clip, and of the label of a
/// chapter do no work, so their press goes on. The rows of the tracks take a
/// press on an empty area of a track, on a clip, and on the label of a
/// redaction. The view takes a press on the ruler, on a chapter label, and on
/// the bar of an annotation. A press on the scrollbar of the tracks
/// adds no pause. No element covers the tracks, so the wheel scrolls them. The
/// keys work as before. A pause that does not apply shows
/// `ADD_PAUSE_FAILED_PREFIX` in the banner. `App` turns the tool off at Escape
/// and at a new recording.
///
/// A block that is `crate::timeline::MIN_TRIM_WIDTH` wide or wider has a trim
/// handle of `crate::timeline::HANDLE_WIDTH` pixels at each edge. A handle has
/// no listener of its own: the press bubbles to the block, and
/// `crate::timeline::ClipDrag::press_at` picks the grip from the place of the
/// pointer. With no Alt held, a drag of the end handle gives `Edit::TrimClip`
/// at the release, and a drag of the start handle gives `Edit::TrimClipStart`,
/// so one undo puts the clip back. During a trim, only the style of the block
/// changes: it takes its trimmed place and width, and `--trim-shift` keeps the
/// tiles at their time. The trim ends in the same ways as a move, and a
/// refusal of the engine shows `TRIM_FAILED_PREFIX` in the banner.
///
/// A mark over the tracks shows where the redactions of the project changed
/// events, at the project time of each event (see
/// `crate::editor::Editor::rendered_redactions`). Events that are near each
/// other at the present zoom share one mark, and its text gives their count
/// (see `crate::timeline::redaction_marks`). A project that does not render
/// shows no such mark. The marks are in the rows of the tracks, thus they
/// scroll with the tracks, and each label lies over the first track. A press
/// on a label does what a press on the first track at that place does: with a
/// clip there (see `crate::timeline::clip_at`), it is a press on that clip,
/// and with no clip, it is a press on the empty area.
#[component]
pub(super) fn TimelineView(
    loaded: Signal<Option<Document>>,
    view: Signal<View>,
    selection: Signal<Option<Selected>>,
    rendered: ReadSignal<RenderedState>,
    transport: Transport,
    pause_tool: PauseTool,
    banner: Signal<Option<String>>,
) -> Element {
    let mut width = use_signal(|| START_WIDTH);
    // The left edge of the area in the coordinates of the window. A wheel
    // event gives the place of the pointer in the same coordinates.
    let left = use_signal(|| 0.0);
    let mut area = use_signal(|| None::<Rc<MountedData>>);
    let cache = use_hook(|| Rc::new(RefCell::new(EventCache::default())));
    // True from a press that starts a scrub until its release. Only the
    // handlers read it, so a change renders nothing.
    let mut scrubbing = use_signal(|| false);
    // The press on a clip or on the bar of an annotation, and the drag that it
    // starts, from the press until the release. The blocks of the clips and
    // the bars read it for their style.
    let mut drag = use_signal(|| None::<Drag>);
    // The press on an empty area of a track, and the region that its drag
    // selects, from the press until the release.
    let mut region = use_signal(|| None::<RegionDrag>);
    // During playback, the window follows the playhead. The effect reads the
    // rate and the playhead before it returns, so it runs again at each
    // change of either one.
    use_effect(move || {
        let playing = transport.rate.read().is_playing();
        let _ = transport.playhead.read();
        if !playing {
            return;
        }
        let Some(duration) = loaded
            .peek()
            .as_ref()
            .map(|open| open.editor.project().duration())
        else {
            return;
        };
        follow_playhead(view, transport, duration, *width.peek());
    });
    // A zoom and a scroll render the view again. The memo reads the times of
    // the redactions only when the project changes, because a read of a project
    // that does not render runs its filters again.
    let redacted = use_memo(move || redaction_times(&loaded.read()));

    let document = loaded.read();
    let Some(open) = document.as_ref() else {
        return rsx! {};
    };
    let project = open.editor.project();
    let duration = project.duration();
    let frame = view().frame(Extent::new(duration, width()));
    let shift = frame.x_of(0.0);
    let pixels_per_second = frame.pixels_per_second();
    let ticks: Vec<(f64, &str, Option<String>)> = ruler_ticks(frame)
        .into_iter()
        .map(|tick| {
            let class = if tick.label.is_some() {
                MAJOR_TICK_CLASS
            } else {
                TICK_CLASS
            };
            (tick.x, class, tick.label)
        })
        .collect();
    let events = cache.borrow_mut().events(&project.clips);
    let rows = track_rows(project, &events, frame, drag().and_then(Drag::clip));
    let marks: Vec<MarkRow> = size_marks(project)
        .iter()
        .filter_map(|mark| MarkRow::of(mark, frame))
        .collect();
    let chapters: Vec<ChapterRow> = project
        .chapters
        .iter()
        .filter_map(|chapter| ChapterRow::of(chapter, frame))
        .collect();
    let bar_ends = BarEnds::of(project);
    // The drag of a bar, and the time span that it gives its annotation.
    let bar_drag = drag()
        .and_then(Drag::annotation)
        .and_then(|drag| Some((drag, drag.span(project)?)));
    let annotations: Vec<AnnotationRow> = project
        .annotations
        .iter()
        .filter_map(|marker| AnnotationRow::of(marker, bar_ends, frame, bar_drag))
        .collect();
    let zooms: Vec<ZoomRow> = project
        .zooms
        .iter()
        .filter_map(|marker| ZoomRow::of(marker, frame))
        .collect();
    let pauses: Vec<PauseRow> = pause_marks(&open.editor)
        .iter()
        .filter_map(|mark| PauseRow::of(mark, frame))
        .collect();
    let redactions: Vec<RedactionRow> = redaction_marks(&redacted.read(), frame)
        .iter()
        .map(|mark| RedactionRow::of(mark, frame))
        .collect();

    // Each handler reads the width when the event comes, so a resize that
    // has not rendered yet still counts.
    let current_frame = move || view.peek().frame(Extent::new(duration, *width.peek()));
    // The project time under the pointer at `client_x`.
    let time_at = move |client_x: f64| {
        let frame = current_frame();
        let x = (client_x - *left.peek()).clamp(0.0, frame.width());
        Seconds::new(frame.seek_time(x, duration)).unwrap_or(Seconds::ZERO)
    };
    let seek_at = move |client_x: f64| transport.seek_project(time_at(client_x), &rendered.peek());
    // Adds the pause of the pause tool at the time under `client_x`.
    let place_pause = move |client_x: f64| {
        let outcome = pause_tool.place(loaded, time_at(client_x));
        show_outcome(banner, ADD_PAUSE_FAILED_PREFIX, outcome);
    };
    // The place of the pointer at `client` for a drag: from the left edge of
    // the area, and from the top of the window.
    let pointer_at = move |client: ClientPoint| Point {
        x: client.x - *left.peek(),
        y: client.y,
    };
    // The drag `press` after a move of the pointer to `client`.
    let follow_drag = move |press: Drag, client: ClientPoint| {
        let playhead = transport.playhead.peek().project().get();
        loaded.peek().as_ref().map_or(press, |open| {
            press.follow(
                pointer_at(client),
                current_frame(),
                open.editor.project(),
                playhead,
            )
        })
    };
    // The region drag `press` after a move of the pointer to `client`. Each
    // change of the drag makes a new selection, also when the drag gives the
    // region that was selected before the press.
    let follow_region = move |press: RegionDrag, client: ClientPoint| {
        let next = press.follow(pointer_at(client).x, current_frame(), duration);
        if next != press {
            let (mut region, mut selection) = (region, selection);
            region.set(Some(next));
            selection.set(next.selection().map(Selected::new));
        }
    };
    // A cancel of the region drag: the selection of before the press comes
    // back, and the drag ends. A click selected nothing, so its cancel writes
    // no selection.
    let cancel_region = move || {
        let held = *region.peek();
        if let Some(press) = held {
            let (mut region, mut selection) = (region, selection);
            if press.selection().is_some() {
                selection.set(press.before());
            }
            region.set(None);
        }
    };
    // The drop of `done`: its one edit goes to the engine, and the banner
    // shows the reason of a refusal. A click and a drop that changes nothing
    // apply nothing.
    let drop_drag = move |done: Drag| {
        let outcome = loaded
            .peek()
            .as_ref()
            .map_or(Ok(None), |open| done.drop_edit(open.editor.project()));
        let Some(edit) = outcome.transpose() else {
            return;
        };
        let (prefix, outcome) = match done {
            Drag::Clip(clip) => {
                let prefix = match clip.grip() {
                    Grip::Body => MOVE_FAILED_PREFIX,
                    Grip::Start | Grip::End => TRIM_FAILED_PREFIX,
                };
                (prefix, edit_document(loaded, |_| edit))
            }
            // As the annotation panel does, also for a project that does not
            // render.
            Drag::Annotation(_) => {
                let outcome = edit
                    .map_err(|failure| failure.to_string())
                    .and_then(|edit| edit_document_unrendered(loaded, |_| edit));
                (ANNOTATION_FAILED_PREFIX, outcome)
            }
        };
        show_outcome(banner, prefix, outcome);
    };
    // The press on `target`: on the block of a clip, on a label over it, or on
    // the bar of an annotation. The press is for the target, not for the
    // playhead. A press of the primary button can start a drag. With the pause
    // tool on, the press does no work here and goes on.
    let press_target = move |event: &Event<PointerData>, target: Target| {
        if pause_tool.is_on() {
            return;
        }
        event.stop_propagation();
        if event.trigger_button() != Some(MouseButton::Primary) {
            return;
        }
        let pointer = pointer_at(event.client_coordinates());
        // Alt, or Option on macOS, picks the kind of the drag for its whole
        // length.
        let kind = if event.modifiers().contains(Modifiers::ALT) {
            DragKind::Reorder
        } else {
            DragKind::Move
        };
        let press = loaded.peek().as_ref().and_then(|open| {
            Drag::press_at(
                open.editor.project(),
                target,
                pointer,
                current_frame(),
                kind,
            )
        });
        if press.is_some() {
            let mut drag = drag;
            drag.set(press);
            capture_pointer(event.pointer_id());
        }
    };
    // A key that moves the playhead also moves the window to it.
    let reveal_playhead = move || follow_playhead(view, transport, duration, *width.peek());
    let zoom_at_center = move |factor: f64| {
        let mut view = view;
        let extent = Extent::new(duration, width());
        view.set(view().zoom(extent, factor, width() / 2.0));
    };

    rsx! {
        div { class: "timeline-tools",
            button {
                // One edit adds the track after the last track, with the next
                // free id.
                onclick: move |_| {
                    let outcome = edit_document(loaded, |project| {
                        Ok(Edit::AddTrack {
                            id: project.next_track_id(),
                        })
                    });
                    show_outcome(banner, ADD_TRACK_FAILED_PREFIX, outcome);
                },
                {ADD_TRACK_LABEL}
            }
            button {
                title: CUT_TITLE,
                // One edit cuts each clip under the playhead, on each track.
                // With no clip under the playhead, the click changes nothing
                // and shows no error.
                onclick: move |_| {
                    let at = transport.playhead.peek().project();
                    let under = loaded.peek().as_ref().is_some_and(|open| {
                        !open.editor.project().clips_under(at.get()).is_empty()
                    });
                    if !under {
                        return;
                    }
                    let outcome = edit_document(loaded, |_| Ok(Edit::SplitClip { at }));
                    show_outcome(banner, CUT_FAILED_PREFIX, outcome);
                },
                {CUT_LABEL}
            }
            button {
                title: PAUSE_TOOL_TITLE,
                aria_pressed: pause_tool.is_on(),
                onclick: move |_| pause_tool.toggle(),
                {PAUSE_TOOL_LABEL}
            }
            button {
                aria_label: ZOOM_OUT_LABEL,
                title: "{ZOOM_OUT_LABEL} (-)",
                onclick: move |_| zoom_at_center(1.0 / ZOOM_STEP),
                "\u{2212}"
            }
            button {
                aria_label: ZOOM_IN_LABEL,
                title: "{ZOOM_IN_LABEL} (+)",
                onclick: move |_| zoom_at_center(ZOOM_STEP),
                "+"
            }
            button {
                aria_label: FIT_LABEL,
                title: "{FIT_LABEL} (0)",
                onclick: move |_| {
                    let mut view = view;
                    view.set(View::default());
                },
                "Fit"
            }
        }
        div {
            id: VIEW_ID,
            class: if pause_tool.is_on() { PAUSING_VIEW_CLASS } else { VIEW_CLASS },
            tabindex: "0",
            role: "group",
            aria_label: VIEW_LABEL,
            onpointerdown: move |event| {
                if event.trigger_button() != Some(MouseButton::Primary) {
                    return;
                }
                // With the pause tool on, a press adds a pause and does no
                // other work.
                if pause_tool.is_on() {
                    place_pause(event.client_coordinates().x);
                    return;
                }
                transport.pause();
                scrubbing.set(true);
                capture_pointer(event.pointer_id());
                seek_at(event.client_coordinates().x);
            },
            onpointermove: move |event| {
                let current = *drag.peek();
                if let Some(press) = current {
                    // A release outside the window can reach no handler, so
                    // a move with no held button cancels the drag: the place
                    // of the release is not known.
                    if event.held_buttons().is_empty() {
                        drag.set(None);
                        return;
                    }
                    let next = follow_drag(press, event.client_coordinates());
                    if next != press {
                        drag.set(Some(next));
                    }
                    return;
                }
                let held = *region.peek();
                if let Some(press) = held {
                    // A release outside the window can reach no handler, so
                    // a move with no held button ends the drag. The
                    // selection that shows stays.
                    if event.held_buttons().is_empty() {
                        region.set(None);
                        return;
                    }
                    follow_region(press, event.client_coordinates());
                    return;
                }
                if !*scrubbing.peek() {
                    return;
                }
                // A release outside the window can reach no handler, so a
                // move with no held button ends the scrub too.
                if event.held_buttons().is_empty() {
                    scrubbing.set(false);
                    return;
                }
                seek_at(event.client_coordinates().x);
            },
            onpointerup: move |event| {
                let current = *drag.peek();
                if let Some(press) = current {
                    // The release of another button leaves the drag.
                    if event.trigger_button() == Some(MouseButton::Primary) {
                        drag.set(None);
                        drop_drag(follow_drag(press, event.client_coordinates()));
                    }
                    return;
                }
                let held = *region.peek();
                if let Some(press) = held {
                    // The release of another button leaves the drag.
                    if event.trigger_button() == Some(MouseButton::Primary) {
                        follow_region(press, event.client_coordinates());
                        region.set(None);
                    }
                    return;
                }
                if *scrubbing.peek() {
                    scrubbing.set(false);
                    seek_at(event.client_coordinates().x);
                }
            },
            onpointercancel: move |_| {
                scrubbing.set(false);
                cancel_region();
                if drag.peek().is_some() {
                    drag.set(None);
                }
            },
            onmounted: move |event| {
                let data = event.data();
                area.set(Some(Rc::clone(&data)));
                spawn(read_left(data, left));
            },
            onresize: move |event| {
                if let Ok(size) = event.get_content_box_size() {
                    width.set(size.width);
                }
                // A change of the layout can also move the left edge.
                if let Some(data) = area.peek().clone() {
                    spawn(read_left(data, left));
                }
            },
            onwheel: move |event| {
                let modifiers = event.modifiers();
                let (x, y, unit) = match event.delta() {
                    WheelDelta::Pixels(delta) => (delta.x, delta.y, WheelUnit::Pixels),
                    WheelDelta::Lines(delta) => (delta.x, delta.y, WheelUnit::Lines),
                    WheelDelta::Pages(delta) => (delta.x, delta.y, WheelUnit::Pages),
                };
                let wheel = Wheel {
                    x,
                    y,
                    unit,
                    command: modifiers.contains(Modifiers::CONTROL)
                        || modifiers.contains(Modifiers::META),
                    shift: modifiers.contains(Modifiers::SHIFT),
                };
                match wheel_action(wheel, width()) {
                    WheelAction::Zoom(factor) => {
                        event.prevent_default();
                        let anchor = event.client_coordinates().x - left();
                        let mut view = view;
                        let extent = Extent::new(duration, width());
                        view.set(view().zoom(extent, factor, anchor));
                    }
                    WheelAction::Pan(pixels) => {
                        event.prevent_default();
                        let mut view = view;
                        let extent = Extent::new(duration, width());
                        view.set(view().pan(extent, pixels));
                    }
                    WheelAction::Nothing => {}
                }
            },
            onkeydown: move |event| {
                let key = event.key();
                if key == Key::Escape {
                    // Escape cancels a drag, and the project does not
                    // change. A region drag puts back the selection of before
                    // the press.
                    if drag.peek().is_some() {
                        drag.set(None);
                        event.prevent_default();
                    }
                    if region.peek().is_some() {
                        cancel_region();
                        event.prevent_default();
                    }
                    return;
                }
                let key = match &key {
                    Key::Character(text) => TimelineKey::Text(text),
                    Key::ArrowLeft => TimelineKey::ArrowLeft,
                    Key::ArrowRight => TimelineKey::ArrowRight,
                    _ => return,
                };
                let modifiers = event.modifiers();
                let command = modifiers.contains(Modifiers::CONTROL)
                    || modifiers.contains(Modifiers::META)
                    || modifiers.contains(Modifiers::ALT);
                let Some(action) = key_action(key, command) else {
                    return;
                };
                // Space and the arrows also scroll the page, so a repeat that
                // does nothing still takes the default action away.
                event.prevent_default();
                if event.is_auto_repeating() && !action.repeats() {
                    return;
                }
                let state = rendered.peek().clone();
                match action {
                    KeyAction::ZoomIn => zoom_at_center(ZOOM_STEP),
                    KeyAction::ZoomOut => zoom_at_center(1.0 / ZOOM_STEP),
                    KeyAction::Fit => {
                        let mut view = view;
                        view.set(View::default());
                    }
                    KeyAction::PlayPause => transport.toggle(&state),
                    KeyAction::ShuttleBack => transport.shuttle_back(),
                    KeyAction::ShuttleStop => transport.pause(),
                    KeyAction::ShuttleForward => transport.shuttle_forward(&state),
                    KeyAction::StepBack | KeyAction::StepForward => {
                        transport.step(action == KeyAction::StepForward, &state);
                        reveal_playhead();
                    }
                    KeyAction::ToStart => {
                        transport.to_start(&state);
                        reveal_playhead();
                    }
                    KeyAction::ToEnd => {
                        transport.to_end(&state);
                        reveal_playhead();
                    }
                    KeyAction::SelectFrom => {
                        let playhead = transport.playhead.peek().project();
                        let end = Seconds::new(duration).unwrap_or(playhead);
                        let current = (*selection.peek()).map(Selected::region);
                        let chosen = Selection::with_start(current, playhead, end);
                        let mut selection = selection;
                        selection.set(Some(Selected::new(chosen)));
                    }
                    KeyAction::SelectTo => {
                        let playhead = transport.playhead.peek().project();
                        let current = (*selection.peek()).map(Selected::region);
                        let chosen = Selection::with_end(current, playhead);
                        let mut selection = selection;
                        selection.set(Some(Selected::new(chosen)));
                    }
                    KeyAction::ClearSelection => {
                        let mut selection = selection;
                        selection.set(None);
                    }
                }
            },
            div { class: "timeline-ruler",
                // Two ticks of a very long project can share one place, so
                // the key is the position in the list.
                for (index, (x, class, label)) in ticks.into_iter().enumerate() {
                    div { key: "{index}", class, style: "left: {x}px;",
                        if let Some(label) = label {
                            span { class: "timeline-tick-label", "{label}" }
                        }
                    }
                }
            }
            div {
                class: "timeline-tracks",
                // The rows stop each of their presses, so only a press on the
                // scrollbar starts here. It only scrolls.
                onpointerdown: move |event| event.stop_propagation(),
                div {
                    class: "timeline-rows",
                    // A press on an empty area of a track starts a region. A
                    // press on a clip stops before it gets here.
                    onpointerdown: move |event| {
                        event.stop_propagation();
                        if event.trigger_button() != Some(MouseButton::Primary) {
                            return;
                        }
                        // A clip does no work with the pause tool on, so its
                        // press also gets here.
                        if pause_tool.is_on() {
                            place_pause(event.client_coordinates().x);
                            return;
                        }
                        transport.pause();
                        seek_at(event.client_coordinates().x);
                        let x = pointer_at(event.client_coordinates()).x;
                        region.set(Some(RegionDrag::press(
                            x,
                            current_frame(),
                            duration,
                            *selection.peek(),
                        )));
                        capture_pointer(event.pointer_id());
                    },
                    for row in rows {
                        div {
                            key: "{row.key}",
                            class: "timeline-track",
                            style: "height: {TRACK_HEIGHT}px;",
                            span { class: "timeline-track-label", "{row.label}" }
                            div {
                                class: "timeline-content",
                                style: "transform: translateX({shift}px);",
                                for block in row.clips {
                                    div {
                                        key: "{block.key}",
                                        class: block.class,
                                        style: "{block.style}",
                                        title: "{block.title}",
                                        onpointerdown: move |event| {
                                            press_target(&event, Target::Clip(block.id));
                                        },
                                        if block.handles {
                                            div {
                                                class: START_HANDLE_CLASS,
                                                style: "width: {HANDLE_WIDTH}px;",
                                                title: START_HANDLE_TITLE,
                                            }
                                            div {
                                                class: END_HANDLE_CLASS,
                                                style: "width: {HANDLE_WIDTH}px;",
                                                title: END_HANDLE_TITLE,
                                            }
                                        }
                                        span {
                                            class: "timeline-clip-label",
                                            style: "left: {block.label_left}px;",
                                            "{block.label}"
                                        }
                                        for index in block.tiles {
                                            Tile {
                                                key: "{index}",
                                                events: block.events.clone(),
                                                index,
                                                pixels_per_second,
                                            }
                                        }
                                    }
                                }
                                if let Some(left) = row.insertion {
                                    div { class: INSERTION_CLASS, style: "left: {left}px;" }
                                }
                            }
                        }
                    }
                    // The marks are in the rows, thus they scroll with the
                    // tracks, and each label stays over the first track. A
                    // scroll moves the first mark of the window, so the key is
                    // the position in the list.
                    for (index, row) in redactions.into_iter().enumerate() {
                        div {
                            key: "{index}",
                            class: "redaction-mark",
                            style: "left: min({row.x}px, 100% - {REDACTION_LINE_WIDTH}px);",
                            span {
                                class: "redaction-mark-label",
                                title: "{row.description}",
                                aria_label: "{row.description}",
                                // The label lies over the first track, so its
                                // press is for the clip at that place. With no
                                // clip there, the press goes on to the rows.
                                onpointerdown: move |event| {
                                    let x = pointer_at(event.client_coordinates()).x;
                                    let under = loaded.peek().as_ref().and_then(|open| {
                                        clip_at(open.editor.project(), 0, x, current_frame())
                                    });
                                    if let Some(clip) = under {
                                        press_target(&event, Target::Clip(clip));
                                    }
                                },
                                "{row.label}"
                            }
                        }
                    }
                }
            }
            SelectionBand { selection, frame }
            // Two marks can share one place, so the key is the position in
            // the list.
            for (index, mark) in marks.into_iter().enumerate() {
                div {
                    key: "{index}",
                    class: "size-mark",
                    style: "left: {mark.x}px;",
                    span {
                        class: "size-mark-label",
                        title: "{mark.description}",
                        aria_label: "{mark.description}",
                        "{mark.text}"
                    }
                }
            }
            for chapter in chapters {
                div {
                    key: "{chapter.key}",
                    class: "chapter-mark",
                    style: "left: {chapter.x}px;",
                    span {
                        class: "chapter-mark-label",
                        title: "{chapter.description}",
                        aria_label: "{chapter.description}",
                        onpointerdown: move |event| {
                            if pause_tool.is_on() {
                                return;
                            }
                            event.stop_propagation();
                            if event.trigger_button() == Some(MouseButton::Primary) {
                                transport.seek_chapter(chapter.time, &rendered.peek());
                            }
                        },
                        "{chapter.label}"
                    }
                }
            }
            PlayheadLine { transport, frame }
            for row in annotations {
                div {
                    key: "{row.id.0}",
                    class: row.class,
                    style: "left: {row.x}px; width: {row.width}px;",
                    onpointerdown: move |event| {
                        press_target(&event, Target::Annotation(row.id));
                    },
                    span {
                        class: "annotation-mark-label",
                        title: "{row.description}",
                        aria_label: "{row.description}",
                        "{row.label}"
                    }
                    if let Some(right) = row.handle {
                        div {
                            class: BAR_HANDLE_CLASS,
                            style: "right: {right}px; width: {HANDLE_WIDTH}px;",
                            title: BAR_HANDLE_TITLE,
                        }
                    }
                }
            }
            for row in zooms {
                div {
                    key: "{row.key}",
                    class: "zoom-mark",
                    style: "left: {row.x}px; width: {row.width}px;",
                    span {
                        class: "zoom-mark-label",
                        title: "{row.description}",
                        aria_label: "{row.description}",
                        "{row.label}"
                    }
                }
            }
            for row in pauses {
                div {
                    key: "{row.key}",
                    class: "pause-mark",
                    style: "left: {row.x}px;",
                    span {
                        class: "pause-mark-label",
                        title: "{row.description}",
                        aria_label: "{row.description}",
                        "{row.label}"
                    }
                }
            }
        }
    }
}

/// The playhead of the view: a line at its project time in `frame`, or
/// nothing when that time is outside the window.
///
/// The line reads the playhead, so a move of the playhead renders only this
/// component, and its `transform` changes no layout.
#[component]
fn PlayheadLine(transport: Transport, frame: Frame) -> Element {
    let project = transport.playhead.read().project().get();
    let x = frame.x_of(project);
    if !(0.0..=frame.width()).contains(&x) {
        return rsx! {};
    }
    let title = format!(
        "{PLAYHEAD_LABEL}: {} of the timeline",
        format_clock(project, true)
    );
    rsx! {
        div {
            class: "timeline-playhead",
            style: "transform: translateX({x}px);",
            aria_label: PLAYHEAD_LABEL,
            title,
        }
    }
}

/// The band of the selection: a box over the tracks from its start to its
/// end in `frame`, or nothing when there is no selection or it is outside the
/// window.
///
/// The band reads the selection, so a change of the selection renders only
/// this component, and no tile renders again.
#[component]
fn SelectionBand(selection: Signal<Option<Selected>>, frame: Frame) -> Element {
    let Some(row) = (*selection.read()).and_then(|chosen| SelectionRow::of(chosen.region(), frame))
    else {
        return rsx! {};
    };
    rsx! {
        div {
            class: SELECTION_CLASS,
            style: "left: {row.x}px; width: {row.width}px;",
            aria_label: SELECTION_LABEL,
            title: "{row.description}",
        }
    }
}

/// Moves the window of `view` to the playhead of `transport` when the
/// playhead is outside it, on a project of `duration` seconds in a window of
/// `width` pixels (see `View::follow`). A view that does not change gets no
/// write, so nothing renders again.
fn follow_playhead(mut view: Signal<View>, transport: Transport, duration: f64, width: f64) {
    let project = transport.playhead.peek().project().get();
    let current = *view.peek();
    let next = current.follow(Extent::new(duration, width), project);
    if next != current {
        view.set(next);
    }
}

/// Sends each later event of the pointer `pointer_id` to the area of the
/// ruler and the tracks until its release, also when the pointer leaves the
/// area. Dioxus 0.7 gives no method for pointer capture, so a script asks for
/// it. A capture that fails changes nothing: at the next move with no held
/// button, the scrub ends, the drag of a clip stops with no edit, and the
/// region drag ends and keeps the selection that shows.
fn capture_pointer(pointer_id: i32) {
    let script = format!(
        "try {{ document.getElementById(\"{VIEW_ID}\").setPointerCapture({pointer_id}); }} catch (error) {{}}"
    );
    // The script gives back no value, so nothing waits for it.
    let _ = document::eval(&script);
}

/// Writes the outcome of an edit of the view to `banner`: an edit that applied
/// clears the banner, and a refused edit shows `prefix`, a colon, and the
/// reason.
fn show_outcome(mut banner: Signal<Option<String>>, prefix: &str, outcome: Result<(), String>) {
    banner.set(outcome.err().map(|reason| format!("{prefix}: {reason}")));
}

/// The project times of the events that the redactions of the document changed,
/// in order. There is no time when no document is open, and when the project
/// does not render.
fn redaction_times(document: &Option<Document>) -> Vec<f64> {
    document
        .as_ref()
        .and_then(|open| open.editor.rendered_redactions().ok())
        .map(<[f64]>::to_vec)
        .unwrap_or_default()
}

/// Reads the left edge of the area of `data` into `left`. A read that fails
/// keeps the old value.
async fn read_left(data: Rc<MountedData>, mut left: Signal<f64>) {
    if let Ok(rect) = data.get_client_rect().await {
        left.set(rect.origin.x);
    }
}

#[cfg(test)]
thread_local! {
    /// The number of renders of `Tile` on this thread, for the tests. Each test
    /// runs on its own thread and renders its own `VirtualDom` there.
    static TILE_RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One tile of a clip: the event density of `TILE_WIDTH` pixels of the clip
/// as one SVG path. The props change only with a zoom or with new events, so
/// a scroll renders no tile again.
#[component]
fn Tile(events: ClipEvents, index: usize, pixels_per_second: f64) -> Element {
    #[cfg(test)]
    TILE_RENDERS.with(|renders| renders.set(renders.get() + 1));
    let width = tile_width(events.length() * pixels_per_second, index);
    let left = index as f64 * TILE_WIDTH;
    let path = density_path(&events, index, pixels_per_second, DENSITY_HEIGHT);
    rsx! {
        svg {
            class: "timeline-tile",
            style: "left: {left}px; width: {width}px;",
            view_box: "0 0 {width} {DENSITY_HEIGHT}",
            preserve_aspect_ratio: "none",
            path { d: "{path}" }
        }
    }
}

/// A track as the view draws it.
struct TrackRow {
    /// The id of the track, as the key of its row.
    key: u64,
    /// The name of the track: `Track` and its number from 1.
    label: String,
    /// The blocks of the clips of the track.
    clips: Vec<ClipBlock>,
    /// The left of the insertion mark of a reorder drag on this track, in the
    /// coordinates of the content of the track, or `None` for no mark.
    insertion: Option<f64>,
}

/// A clip as the view draws it.
struct ClipBlock {
    /// The id of the clip, as the key of its block.
    key: u64,
    /// The clip.
    id: ClipId,
    /// The class of the block: `DRAGGED_CLIP_CLASS` during its move,
    /// `TRIMMED_CLIP_CLASS` during its trim, else `CLIP_CLASS`.
    class: &'static str,
    /// The place and the width of the block, and during its move the move
    /// from that place. During a trim, the style gives the trimmed place and
    /// width, and the shift of the content (`--trim-shift`).
    style: String,
    /// The title of the source recording.
    label: String,
    /// The text that shows when the pointer is on the block.
    title: String,
    /// The place of the label in the block. It keeps the label in the window
    /// when the start of the block is to the left of the window.
    label_left: f64,
    /// Whether the block shows a trim handle at each edge. It follows the width
    /// of the block before a trim, so the handles stay during the trim.
    handles: bool,
    /// The tiles of the block that render.
    tiles: Range<usize>,
    /// The events of the clip.
    events: ClipEvents,
}

/// The rows of the tracks of `project` in `frame`. `events` holds the events
/// of each clip of the project, in the order of its clips. The block of the
/// clip of `drag` moves to the place of the drag, or takes its trimmed shape,
/// and the track of its insertion gets the place of the mark.
fn track_rows(
    project: &EditProject,
    events: &[ClipEvents],
    frame: Frame,
    drag: Option<ClipDrag>,
) -> Vec<TrackRow> {
    let clips = &project.clips;
    let insertion = drag.and_then(|drag| drag.insertion());
    let pixels_per_second = frame.pixels_per_second();
    project
        .timeline
        .iter()
        .enumerate()
        .zip(1_u32..)
        .map(|((index, track), number)| TrackRow {
            key: track.id.0,
            label: format!("{TRACK_PREFIX} {number}"),
            clips: track
                .clips
                .iter()
                .filter_map(|id| clips.iter().zip(events).find(|(clip, _)| clip.id == *id))
                .map(|(clip, events)| ClipBlock::of(project, clip, events.clone(), frame, drag))
                .collect(),
            insertion: insertion
                .filter(|place| place.track == index)
                .map(|place| place.time * pixels_per_second),
        })
        .collect()
}

impl ClipBlock {
    /// The block of `clip` of `project` with `events` in `frame`. When
    /// `drag` moves the clip, the block moves by a transform, and when `drag`
    /// trims it, the block takes its trimmed place and width. Both change only
    /// the style of the block, and no tile renders again.
    fn of(
        project: &EditProject,
        clip: &Clip,
        events: ClipEvents,
        frame: Frame,
        drag: Option<ClipDrag>,
    ) -> Self {
        let pixels_per_second = frame.pixels_per_second();
        let start = clip.timeline_offset.get();
        let width = events.length() * pixels_per_second;
        let x = frame.x_of(start);
        let place = format!("left: {}px; width: {width}px;", start * pixels_per_second);
        let dragging = drag.filter(|drag| drag.clip() == clip.id);
        let trimmed = dragging.and_then(|drag| drag.trimmed_block(project, pixels_per_second));
        let moved = dragging.and_then(|drag| drag.offset(project, pixels_per_second));
        let (class, style, label_x) = match (trimmed, moved) {
            (Some(block), _) => (
                TRIMMED_CLIP_CLASS,
                format!(
                    "left: {}px; width: {}px; --trim-shift: {}px;",
                    block.left, block.width, block.shift
                ),
                block.left + frame.x_of(0.0),
            ),
            (None, Some((right, down))) => (
                DRAGGED_CLIP_CLASS,
                format!("{place} transform: translate({right}px, {down}px);"),
                x,
            ),
            (None, None) => (CLIP_CLASS, place, x),
        };
        let label = if clip.source.title.is_empty() {
            UNTITLED.to_owned()
        } else {
            clip.source.title.clone()
        };
        let title = format!(
            "{label}: {} to {} of the recording",
            format_duration(clip.in_point.get()),
            format_duration(clip.out_point.get())
        );
        Self {
            key: clip.id.0,
            id: clip.id,
            class,
            style,
            title,
            label,
            label_left: (-label_x).max(0.0),
            handles: has_handles(width),
            tiles: visible_tiles(x, width, frame.width()),
            events,
        }
    }
}

/// A mark of a size change as the view draws it.
struct MarkRow {
    /// The place of the mark in the window, in pixels.
    x: f64,
    /// The new size, as the label of the mark.
    text: String,
    /// The change in one sentence, for the pointer and for a screen reader.
    description: String,
}

impl MarkRow {
    /// The row of `mark` in `frame`, or `None` for a mark outside the window.
    fn of(mark: &SizeMark, frame: Frame) -> Option<Self> {
        let x = frame.x_of(mark.time);
        if !(0.0..=frame.width()).contains(&x) {
            return None;
        }
        let (from, to) = (mark.from, mark.to);
        Some(Self {
            x,
            text: format!("{}x{}", to.0, to.1),
            description: format!(
                "The terminal size changes from {}x{} to {}x{} at {}",
                from.0,
                from.1,
                to.0,
                to.1,
                format_clock(mark.time, true)
            ),
        })
    }
}

/// A chapter marker as the view draws it.
struct ChapterRow {
    /// The identifier of the chapter, as the key of the element.
    key: u64,
    /// The time of the chapter. A press on its label seeks it.
    time: Seconds,
    /// The place of the marker in the window, in pixels.
    x: f64,
    /// The label of the chapter.
    label: String,
    /// The chapter in one sentence, for the pointer and for a screen reader.
    description: String,
}

impl ChapterRow {
    /// The row of `chapter` in `frame`, or `None` for a chapter outside the
    /// window.
    fn of(chapter: &ChapterMarker, frame: Frame) -> Option<Self> {
        let time = chapter.time.get();
        let x = frame.x_of(time);
        if !(0.0..=frame.width()).contains(&x) {
            return None;
        }
        Some(Self {
            key: chapter.id.0,
            time: chapter.time,
            x,
            label: chapter.label.clone(),
            description: format!("Chapter {} at {}", chapter.label, format_clock(time, true)),
        })
    }
}

/// The least width of a bar of a time span, in pixels: an annotation bar, a zoom
/// bar, or the band of the selection. A shorter span gets this width, so it stays
/// visible.
const MIN_SPAN_WIDTH: f64 = 2.0;

/// The left edge and the width in pixels of the bar of the time span from
/// `start` to `end` in `frame`, or `None` for a span outside the window. The
/// bar is clamped to the window, and it is at least `MIN_SPAN_WIDTH` pixels
/// wide.
fn span_in_window(start: f64, end: f64, frame: Frame) -> Option<(f64, f64)> {
    let (left, right) = (frame.x_of(start), frame.x_of(end));
    if right < 0.0 || left > frame.width() {
        return None;
    }
    let x = left.max(0.0);
    Some((x, (right.min(frame.width()) - x).max(MIN_SPAN_WIDTH)))
}

/// An annotation marker as the view draws it.
struct AnnotationRow {
    /// The identifier of the annotation, also as the key of the element.
    id: AnnotationId,
    /// The class of the bar: `DRAGGED_BAR_CLASS` during its move,
    /// `RESIZED_BAR_CLASS` during a drag of its right edge, else `BAR_CLASS`.
    class: &'static str,
    /// The left edge of the bar in the window, in pixels.
    x: f64,
    /// The width of the bar in pixels.
    width: f64,
    /// The distance in pixels from the right edge of the bar in the window to
    /// the right edge of its handle, or `None` for a bar that shows no handle.
    /// The distance is below zero when the window cuts the handle.
    handle: Option<f64>,
    /// The label of the annotation, as `bar_label_of` gives it: the first line
    /// of its text that is not blank, trimmed, or the kind and the place of its
    /// highlight.
    label: String,
    /// The annotation in one sentence, for the pointer and for a screen
    /// reader.
    description: String,
}

impl AnnotationRow {
    /// The row of `marker` in `frame`, or `None` for an annotation outside the
    /// window. The bar is clamped to the window, and it is at least
    /// `MIN_SPAN_WIDTH` pixels wide, so a short annotation stays visible (see
    /// `span_in_window`). `drag` holds the drag of a bar and the time span that
    /// it gives its annotation. When that annotation is `marker`, the row has
    /// the times of the drag.
    ///
    /// `ends` holds the ends of the timeline of the project. A bar that is wide
    /// enough shows a handle at its right edge (see `BarEnds::has_handle`),
    /// unless that edge is outside the window. The width before the drag
    /// counts, so the handle stays during the drag.
    fn of(
        marker: &AnnotationMarker,
        ends: BarEnds,
        frame: Frame,
        drag: Option<(AnnotationDrag, Span)>,
    ) -> Option<Self> {
        let held = Span::of(marker);
        let dragged = drag
            .filter(|(drag, _)| drag.annotation() == marker.id)
            .map(|(drag, span)| (span, drag.grip()));
        let (span, class) = match dragged {
            None => (held, BAR_CLASS),
            Some((span, Grip::End)) => (span, RESIZED_BAR_CLASS),
            Some((span, Grip::Body | Grip::Start)) => (span, DRAGGED_BAR_CLASS),
        };
        let (start, end) = (span.start, span.end());
        let (x, width) = span_in_window(start, end, frame)?;
        let handle = ends
            .has_handle(held, frame)
            .then(|| x + width - frame.x_of(ends.right_edge(span)))
            .filter(|right| *right > -HANDLE_WIDTH);
        let label = bar_label_of(&marker.content.shape);
        Some(Self {
            id: marker.id,
            class,
            x,
            width,
            handle,
            description: format!(
                "Annotation {label} from {} to {}",
                format_clock(start, true),
                format_clock(end, true)
            ),
            label,
        })
    }
}

/// A zoom marker as the view draws it.
struct ZoomRow {
    /// The identifier of the zoom, as the key of the element.
    key: u64,
    /// The left edge of the bar in the window, in pixels.
    x: f64,
    /// The width of the bar in pixels.
    width: f64,
    /// The label of the zoom: its level.
    label: String,
    /// The zoom in one sentence, for the pointer and for a screen reader.
    description: String,
}

impl ZoomRow {
    /// The row of `marker` in `frame`, or `None` for a zoom outside the window.
    /// The bar is clamped to the window, and it is at least `MIN_SPAN_WIDTH`
    /// pixels wide (see `span_in_window`). It has no drag.
    fn of(marker: &ZoomMarker, frame: Frame) -> Option<Self> {
        let start = marker.start.get();
        let end = start + marker.duration.get();
        let (x, width) = span_in_window(start, end, frame)?;
        let label = format!("Zoom {}", level_text(&marker.content));
        Some(Self {
            key: marker.id.0,
            x,
            width,
            description: format!(
                "{label} into {} from {} to {}",
                place_text(&marker.content),
                format_clock(start, true),
                format_clock(end, true)
            ),
            label,
        })
    }
}

/// A pause as the view draws it.
struct PauseRow {
    /// The index of the filter of the pause, as the key of the element.
    key: usize,
    /// The place of the mark in the window, in pixels.
    x: f64,
    /// The length of the pause, as the label of the mark.
    label: String,
    /// The pause in one sentence, for the pointer and for a screen reader.
    description: String,
}

impl PauseRow {
    /// The row of `mark` in `frame`, or `None` for a pause outside the window
    /// and for a pause with no place on the timeline.
    fn of(mark: &PauseMark, frame: Frame) -> Option<Self> {
        let time = mark.time?;
        let x = frame.x_of(time);
        if !(0.0..=frame.width()).contains(&x) {
            return None;
        }
        let label = format!("{} s", mark.duration.get());
        Some(Self {
            key: mark.index,
            x,
            description: format!("Pause of {label} at {}", format_clock(time, true)),
            label,
        })
    }
}

/// A mark of redactions as the view draws it.
struct RedactionRow {
    /// The place of the mark in the window, in pixels. The view holds the line
    /// at the right edge of the rows, because the last event of a recording is
    /// at the end of the project.
    x: f64,
    /// The label of the mark: `REDACTION_ICON`, and the count of the redactions
    /// when there is more than one.
    label: String,
    /// The count and the times of the redactions, for the pointer and for a
    /// screen reader.
    description: String,
}

impl RedactionRow {
    /// The row of `mark`, a mark that `redaction_marks` gives for `frame`. A
    /// mark that starts before the window shows at the left edge, because its
    /// last event is in the window. The view holds the line at the right edge of
    /// the rows, because the last event of a recording is at the end of the
    /// project.
    fn of(mark: &RedactionMark, frame: Frame) -> Self {
        let (start, end) = (format_clock(mark.start, true), format_clock(mark.end, true));
        let place = if start == end {
            format!("at {start}")
        } else {
            format!("from {start} to {end}")
        };
        let (label, description) = match mark.count {
            1 => (REDACTION_ICON.to_owned(), format!("Redaction {place}")),
            count => (
                format!("{REDACTION_ICON} {count}"),
                format!("{count} redactions {place}"),
            ),
        };
        Self {
            x: frame.x_of(mark.start).max(0.0),
            label,
            description,
        }
    }
}

/// The selection as the view draws it.
struct SelectionRow {
    /// The left edge of the band in the window, in pixels.
    x: f64,
    /// The width of the band in pixels.
    width: f64,
    /// The selection in one sentence, for the pointer and for a screen
    /// reader.
    description: String,
}

impl SelectionRow {
    /// The row of `selection` in `frame`, or `None` for a selection outside
    /// the window. The band is clamped to the window, and it is at least
    /// `MIN_SPAN_WIDTH` pixels wide, so a region with no length stays visible
    /// (see `span_in_window`).
    fn of(selection: Selection, frame: Frame) -> Option<Self> {
        let (start, end) = (selection.start().get(), selection.end().get());
        let (x, width) = span_in_window(start, end, frame)?;
        Some(Self {
            x,
            width,
            description: format!(
                "{SELECTION_LABEL} from {} to {} of the timeline",
                format_clock(start, true),
                format_clock(end, true)
            ),
        })
    }
}

#[cfg(test)]
mod tests;
