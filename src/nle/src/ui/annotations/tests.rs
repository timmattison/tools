//! Tests of the annotation form and of the annotation panel.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Once};

use dioxus::prelude::*;
use dioxus_core::{ElementId, Mutation};

use super::{
    rows_of, AnnotationsPanel, Document, Form, KindChoice, PositionChoice, TransitionChoice,
};
use crate::annotation::{
    AnnotationContent, AnnotationId, AnnotationMarker, AnnotationPosition, AnnotationPreset,
    AnnotationShape, AnnotationTransition, ArrowDirection, HexColor, Highlight,
};
use crate::editor::Edit;
use crate::pipeline::FilterRegistry;
use crate::types::{Clip, Seconds, Transition};
use crate::ui::tests::fixture;

/// The start of the message of an annotation action that failed.
const FAILED: &str = "Failed to change the annotations";

fn seconds(value: f64) -> Seconds {
    Seconds::new(value).expect("a time")
}

/// A form with good fields: the default look, a start, and a text.
fn filled() -> Form {
    Form {
        start: "1:05".into(),
        text: "  Hello\nthere  ".into(),
        ..Form::default()
    }
}

/// The message that `read` gives for `form`.
fn error_of(form: &Form) -> String {
    form.read().expect_err("a form that is refused")
}

#[test]
fn the_default_form_has_the_callout_look_a_duration_of_3_and_no_text() {
    let form = Form::default();
    assert_eq!(form.start, "");
    assert_eq!(form.duration, "3");
    assert_eq!(form.text, "");
    assert_eq!(form.position, PositionChoice::Overlay);
    assert_eq!((form.row.as_str(), form.column.as_str()), ("1", "2"));
    assert_eq!(form.background, "#ffd75f");
    assert_eq!(form.foreground, "#1e1e1e");
    assert_eq!(form.font_scale, "1");
    assert_eq!(form.corner_radius, "0.5");
    assert_eq!(form.transition, TransitionChoice::Fade);
    assert_eq!(form.fade, "0.25");
    assert_eq!(form.target, None);
}

#[test]
fn read_gives_the_start_the_duration_and_the_content() {
    let (start, duration, content) = filled().read().expect("good fields");
    assert_eq!(start.get(), 65.0);
    assert_eq!(duration.get(), 3.0);
    assert_eq!(
        content,
        AnnotationPreset::CalloutBox.content("Hello\nthere".into())
    );
}

#[test]
fn read_gives_the_message_of_each_bad_field() {
    let bad = |change: fn(&mut Form)| {
        let mut form = filled();
        change(&mut form);
        error_of(&form)
    };
    assert_eq!(
        bad(|f| f.duration = "0".into()),
        "the duration is not above 0"
    );
    assert_eq!(
        bad(|f| f.row = "x".into()),
        "the row \"x\" is not a whole number from 0 to 65535"
    );
    assert_eq!(
        bad(|f| f.column = "70000".into()),
        "the column \"70000\" is not a whole number from 0 to 65535"
    );
    assert_eq!(
        bad(|f| f.background = "red".into()),
        "the color \"red\" is not #rrggbb"
    );
    assert_eq!(
        bad(|f| f.font_scale = "big".into()),
        "the font scale \"big\" is not a number"
    );
    assert_eq!(
        bad(|f| f.corner_radius = "".into()),
        "the corner radius \"\" is not a number"
    );
    assert_eq!(
        bad(|f| f.fade = "soon".into()),
        "the fade time \"soon\" is not a number"
    );
    assert_eq!(
        bad(|f| f.font_scale = "9".into()),
        "the font scale 9 is not from 0.25 to 4"
    );
    assert_eq!(bad(|f| f.text = "  \n ".into()), "the text is empty");
}

#[test]
fn read_ignores_the_row_of_a_band_and_the_fade_of_an_instant_annotation() {
    let mut form = filled();
    form.position = PositionChoice::Below;
    form.row = "x".into();
    form.transition = TransitionChoice::Instant;
    form.fade = "soon".into();
    let (_, _, content) = form.read().expect("good fields");
    assert_eq!(content.text().position, AnnotationPosition::Below);
    assert_eq!(content.transition, AnnotationTransition::Instant);
}

#[test]
fn a_preset_sets_its_look_and_keeps_the_start_the_duration_and_the_text() {
    let mut form = filled();
    form.duration = "7".into();
    let marker = AnnotationMarker {
        id: AnnotationId(4),
        start: seconds(1.0),
        duration: seconds(1.0),
        content: AnnotationPreset::CalloutBox.content("x".into()),
    };
    form.target = Some(marker.clone());
    form.apply_preset(AnnotationPreset::SubtitleBar);
    assert_eq!(form.position, PositionChoice::Below);
    assert_eq!(form.background, "#000000");
    assert_eq!(form.foreground, "#ffffff");
    assert_eq!(form.font_scale, "1.25");
    assert_eq!(form.corner_radius, "0");
    assert_eq!(form.transition, TransitionChoice::Fade);
    assert_eq!(form.fade, "0.25");
    // A band has no row and no column, so those fields keep their text.
    assert_eq!((form.row.as_str(), form.column.as_str()), ("1", "2"));
    assert_eq!(form.kind, KindChoice::Text);
    let kept = |form: &Form| {
        assert_eq!(form.start, "1:05");
        assert_eq!(form.duration, "7");
        assert_eq!(form.text, "  Hello\nthere  ");
        assert_eq!(form.target, Some(marker.clone()));
    };
    kept(&form);
    // An arrow has no text, but the form keeps it for a change back to a text.
    form.apply_preset(AnnotationPreset::ArrowPointer);
    assert_eq!(form.kind, KindChoice::Arrow);
    kept(&form);
}

#[test]
fn a_marker_goes_into_the_form_and_comes_back_out() {
    let mut content = AnnotationPreset::SubtitleBar.content("Line\nTwo".into());
    content.text_mut().style.background = HexColor::from_rgb(1, 2, 3);
    content.transition = AnnotationTransition::Instant;
    let marker = AnnotationMarker {
        id: AnnotationId(2),
        start: seconds(83.5),
        duration: seconds(2.5),
        content,
    };
    let form = Form::from_marker(&marker);
    assert_eq!(form.target, Some(marker.clone()));
    let (start, duration, content) = form.read().expect("a form of a marker");
    assert_eq!(start, marker.start);
    assert_eq!(duration, marker.duration);
    assert_eq!(content, marker.content);
}

#[test]
fn a_form_whose_target_the_project_does_not_hold_exactly_is_the_default_form() {
    let marker = AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(1.0),
        duration: seconds(2.0),
        content: AnnotationPreset::CalloutBox.content("A".into()),
    };
    let form = Form::from_marker(&marker);
    assert_eq!(form.for_annotations(std::slice::from_ref(&marker)), form);
    assert_eq!(form.for_annotations(&[]), Form::default());
    let mut changed = marker;
    changed.content.text_mut().text = "B".into();
    assert_eq!(form.for_annotations(&[changed]), Form::default());
    // A form with no target stays as it is.
    assert_eq!(filled().for_annotations(&[]), filled());
}

#[test]
fn a_form_takes_the_new_times_of_its_target_and_keeps_the_fields_that_a_person_typed() {
    let marker = AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(10.0),
        duration: seconds(5.0),
        content: AnnotationPreset::CalloutBox.content("A".into()),
    };
    let mut form = Form::from_marker(&marker);
    form.start = "1".into();
    form.duration = "2".into();
    form.text = "Typed".into();
    form.row = "7".into();
    form.background = "#010203".into();
    // The drag of the bar changes only the times of the marker.
    let dragged = AnnotationMarker {
        start: seconds(17.5),
        duration: seconds(2.25),
        ..marker.clone()
    };
    let other = AnnotationMarker {
        id: AnnotationId(2),
        ..marker
    };

    let shown = form.for_annotations(&[other, dragged.clone()]);

    let expected = Form {
        start: "17.5".into(),
        duration: "2.25".into(),
        target: Some(dragged),
        ..form
    };
    assert_eq!(shown, expected);
}

#[test]
fn a_form_whose_target_got_new_times_and_a_new_look_is_the_default_form() {
    // A drag never changes the content, so a different change made this marker.
    let marker = AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(10.0),
        duration: seconds(5.0),
        content: AnnotationPreset::CalloutBox.content("A".into()),
    };
    let form = Form::from_marker(&marker);
    let changed = AnnotationMarker {
        start: seconds(17.5),
        content: AnnotationPreset::SubtitleBar.content("A".into()),
        ..marker
    };
    assert_eq!(form.for_annotations(&[changed]), Form::default());
}

type Outcomes = Rc<RefCell<Vec<Result<(), String>>>>;
type Markers = Rc<RefCell<Vec<AnnotationMarker>>>;
type Loaded = Rc<RefCell<Option<Signal<Option<Document>>>>>;

/// Where the test root reports to.
#[derive(Clone)]
struct Setup {
    /// The results that the panel sent to `on_result`.
    outcomes: Outcomes,
    /// The annotations of the project in the editor, as of the newest render.
    annotations: Markers,
    /// The document signal of the root, which a test changes from outside.
    loaded: Loaded,
}

/// A root that holds a document with no annotation and shows the panel.
fn root() -> Element {
    let setup = use_context::<Setup>();
    let loaded = use_signal(|| {
        Some(Document::open(fixture(), Arc::new(FilterRegistry::new())).expect("a document"))
    });
    *setup.loaded.borrow_mut() = Some(loaded);
    *setup.annotations.borrow_mut() = loaded
        .read()
        .as_ref()
        .map(|open| open.editor.project().annotations.clone())
        .unwrap_or_default();
    let outcomes = setup.outcomes;
    rsx! {
        AnnotationsPanel {
            loaded,
            on_result: move |result| outcomes.borrow_mut().push(result),
        }
    }
}

/// The input listeners of the open panel in creation order: Start, Duration,
/// Kind, Transition, Fade time, Text, Position, Row, Column, Background, Text
/// color, Font scale, and Corner radius. The fields that a condition shows come
/// last, so this order is not the page order.
const START: usize = 0;
const DURATION: usize = 1;
const KIND: usize = 2;
const TEXT: usize = 5;
const INPUT_COUNT: usize = 13;

/// A rendered panel that a test drives.
struct Panel {
    dom: VirtualDom,
    /// The id of each click listener, in creation order.
    clicks: Vec<ElementId>,
    /// The id of each input listener of the open panel, in creation order.
    inputs: Vec<ElementId>,
    /// The click listeners that the newest render created.
    newest_clicks: Vec<ElementId>,
    /// The input listeners that the newest render created.
    newest_inputs: Vec<ElementId>,
    outcomes: Outcomes,
    annotations: Markers,
    loaded: Loaded,
}

impl Panel {
    fn open() -> Self {
        static CONVERTER: Once = Once::new();
        CONVERTER.call_once(|| {
            dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        });
        let outcomes = Outcomes::default();
        let annotations = Markers::default();
        let loaded = Loaded::default();
        let setup = Setup {
            outcomes: Rc::clone(&outcomes),
            annotations: Rc::clone(&annotations),
            loaded: Rc::clone(&loaded),
        };
        let mut dom = VirtualDom::new(root).with_root_context(setup);
        let edits = dom.rebuild_to_vec().edits;
        let mut panel = Self {
            dom,
            clicks: Vec::new(),
            inputs: Vec::new(),
            newest_clicks: Vec::new(),
            newest_inputs: Vec::new(),
            outcomes,
            annotations,
            loaded,
        };
        panel.note_listeners(&edits);
        panel.inputs.clone_from(&panel.newest_inputs);
        panel
    }

    /// Keeps the id of each new listener in `edits`.
    fn note_listeners(&mut self, edits: &[Mutation]) {
        let mut created_clicks = Vec::new();
        let mut created_inputs = Vec::new();
        for edit in edits {
            if let Mutation::NewEventListener { name, id } = edit {
                match name.as_str() {
                    "click" => created_clicks.push(*id),
                    "input" => created_inputs.push(*id),
                    _ => {}
                }
            }
        }
        self.clicks.extend(&created_clicks);
        self.newest_clicks = created_clicks;
        self.newest_inputs = created_inputs;
    }

    fn render(&mut self) {
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note_listeners(&edits);
    }

    /// Runs the effects of the newest render. The event loop of the app runs
    /// the effects of a render before the next event.
    fn run_effects(&mut self) {
        self.render();
    }

    fn click(&mut self, id: ElementId) {
        let data = Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default()));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event("click", event, id);
        self.render();
    }

    fn type_into(&mut self, id: ElementId, text: &str) {
        let form = dioxus::html::SerializedFormData::new(text.to_owned(), Vec::new());
        let data = Rc::new(PlatformEventData::new(Box::new(form)));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event("input", event, id);
        self.render();
    }

    /// The input at `index` of the creation order of the open panel.
    fn field(&self, index: usize) -> ElementId {
        assert_eq!(self.inputs.len(), INPUT_COUNT, "{:?}", self.inputs);
        self.inputs[index]
    }

    /// Selects the kind with the value `kind` in a panel that shows the fields
    /// of a text. Gives the inputs of the fields of that kind, in the order of
    /// their creation.
    fn select_kind(&mut self, kind: &str) -> Vec<ElementId> {
        self.type_into(self.field(KIND), kind);
        self.newest_inputs.clone()
    }

    /// The Add Annotation button, which is also the Save Annotation button.
    /// Its listener is a static part of the panel, thus it is the first click
    /// listener. The preset buttons come from a loop, thus they come after it.
    fn add_button(&self) -> ElementId {
        self.clicks[0]
    }

    /// The button of the preset at `index` of `AnnotationPreset::ALL`.
    fn preset_button(&self, index: usize) -> ElementId {
        self.clicks[1 + index]
    }

    /// Types a start, a duration, and a text, and clicks Add Annotation.
    fn add(&mut self, start: &str, duration: &str, text: &str) {
        self.type_into(self.field(START), start);
        self.type_into(self.field(DURATION), duration);
        self.type_into(self.field(TEXT), text);
        self.click(self.add_button());
    }

    /// Undoes the newest edit of the editor, as the Undo button of the menu
    /// bar does, and renders the panel again.
    fn undo(&mut self) {
        let mut loaded = self.loaded.borrow().expect("the root keeps its document");
        let undone = self.dom.in_runtime(|| {
            loaded
                .write()
                .as_mut()
                .is_some_and(|open| open.editor.undo())
        });
        assert!(undone, "the editor has an edit to undo");
        self.render();
    }

    /// Applies `edit` to the editor, as a project file or another panel can,
    /// and renders the panel again.
    fn apply(&mut self, edit: Edit) {
        let mut loaded = self.loaded.borrow().expect("the root keeps its document");
        let applied = self
            .dom
            .in_runtime(|| loaded.write().as_mut().map(|open| open.editor.apply(edit)));
        assert!(
            matches!(applied, Some(Ok(()))),
            "the editor applies the edit: {applied:?}"
        );
        self.render();
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.dom)
    }

    fn outcomes(&self) -> Vec<Result<(), String>> {
        self.outcomes.borrow().clone()
    }

    /// The id and the text of each annotation of the project in the editor.
    fn texts(&self) -> Vec<(AnnotationId, String)> {
        self.annotations
            .borrow()
            .iter()
            .map(|marker| (marker.id, marker.content.text().text.clone()))
            .collect()
    }
}

#[test]
fn the_panel_adds_edits_and_removes_an_annotation() {
    let mut panel = Panel::open();
    assert!(panel.html().contains("No annotations yet"));
    panel.add("1:05", "2.5", "Hello");
    assert_eq!(panel.texts(), vec![(AnnotationId(1), "Hello".into())]);
    {
        let marker = &panel.annotations.borrow()[0];
        assert_eq!(marker.start.get(), 65.0);
        assert_eq!(marker.duration.get(), 2.5);
    }
    let page = panel.html();
    assert!(!page.contains("No annotations yet"), "{page}");
    assert!(page.contains("1:05.0"), "{page}");
    assert!(page.contains("row 1, column 2"), "{page}");
    assert_eq!(panel.outcomes(), vec![Ok(())]);

    // The row has the buttons Edit and Remove, in this order.
    assert_eq!(panel.newest_clicks.len(), 2, "{:?}", panel.newest_clicks);
    let (edit, remove) = (panel.newest_clicks[0], panel.newest_clicks[1]);
    panel.click(edit);
    let page = panel.html();
    assert!(page.contains("Save Annotation"), "{page}");
    assert!(page.contains("Cancel"), "{page}");
    panel.type_into(panel.field(TEXT), "Changed");
    panel.click(panel.add_button());
    assert_eq!(panel.texts(), vec![(AnnotationId(1), "Changed".into())]);
    let page = panel.html();
    assert!(page.contains("Add Annotation"), "{page}");
    assert!(!page.contains("Cancel"), "{page}");
    assert_eq!(panel.outcomes(), vec![Ok(()), Ok(())]);

    panel.click(remove);
    assert_eq!(panel.texts(), vec![]);
    assert!(panel.html().contains("No annotations yet"));
    assert_eq!(panel.outcomes(), vec![Ok(()), Ok(()), Ok(())]);
}

#[test]
fn an_empty_text_adds_nothing_and_sends_the_message_of_the_model() {
    let mut panel = Panel::open();
    panel.type_into(panel.field(START), "1");
    panel.click(panel.add_button());
    assert_eq!(panel.texts(), vec![]);
    assert_eq!(
        panel.outcomes(),
        vec![Err(format!("{FAILED}: the text is empty"))]
    );
}

#[test]
fn a_preset_button_changes_the_form_and_no_project_and_sends_nothing() {
    let mut panel = Panel::open();
    let page = panel.html();
    assert!(page.contains("Callout box"), "{page}");
    assert!(page.contains("Subtitle bar"), "{page}");
    assert!(page.contains("value=\"#ffd75f\""), "{page}");
    // The subtitle bar is the second preset.
    panel.click(panel.preset_button(1));
    let page = panel.html();
    assert!(page.contains("value=\"#000000\""), "{page}");
    assert!(!page.contains("value=\"#ffd75f\""), "{page}");
    assert_eq!(panel.texts(), vec![]);
    assert_eq!(panel.outcomes(), vec![]);
}

#[test]
fn a_remove_of_the_annotation_in_edit_ends_the_edit_also_after_an_undo() {
    let mut panel = Panel::open();
    panel.add("1", "2", "Hello");
    let (edit, remove) = (panel.newest_clicks[0], panel.newest_clicks[1]);
    panel.click(edit);
    assert!(panel.html().contains("Save Annotation"));
    panel.click(remove);
    assert_eq!(panel.texts(), vec![]);

    // The undo gives back the exact marker, but not the edit of it.
    panel.undo();
    assert_eq!(panel.texts(), vec![(AnnotationId(1), "Hello".into())]);
    let page = panel.html();
    assert!(page.contains("Add Annotation"), "{page}");
    assert!(!page.contains("Save Annotation"), "{page}");
    assert!(!page.contains("Cancel"), "{page}");
    assert_eq!(panel.outcomes(), vec![Ok(()), Ok(())]);
}

#[test]
fn the_note_after_the_end_marks_each_annotation_that_starts_at_the_end_or_later() {
    let mut document =
        Document::open(fixture(), Arc::new(FilterRegistry::new())).expect("a document");
    let end = document.editor.project().duration();
    // The render drops an annotation whose start is at the end or later.
    for (id, start) in [(1, end - 1.0), (2, end), (3, end + 1.0)] {
        let annotation = AnnotationMarker {
            id: AnnotationId(id),
            start: seconds(start),
            duration: seconds(2.0),
            content: AnnotationPreset::CalloutBox.content("A".into()),
        };
        document
            .editor
            .apply(Edit::AddAnnotation { annotation })
            .expect("an annotation");
    }
    let late: Vec<bool> = rows_of(Some(&document))
        .iter()
        .map(|row| row.late)
        .collect();
    assert_eq!(late, vec![false, true, true]);
}

#[test]
fn the_note_after_the_end_uses_the_end_of_the_splice_that_the_render_uses() {
    // A clip on a second track from 2 s to 12 s cuts the clip of the fixture
    // at 2 s, thus the timeline ends at 12 s, before the end of the fixture.
    // The render drops an annotation that starts at 30 s.
    let mut document =
        Document::open(fixture(), Arc::new(FilterRegistry::new())).expect("a document");
    let project = document.editor.project();
    let track = project.next_track_id();
    let clip = Clip {
        id: project.next_clip_id(),
        source: Arc::clone(
            &project
                .clips
                .first()
                .expect("the clip of the fixture")
                .source,
        ),
        in_point: Seconds::ZERO,
        out_point: seconds(10.0),
        timeline_offset: seconds(2.0),
        transition: Transition::Cut,
    };
    document
        .editor
        .apply(Edit::AddTrack { id: track })
        .expect("a track that applies");
    document
        .editor
        .apply(Edit::AddClip { clip, track })
        .expect("a clip that applies");
    let annotation = AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(30.0),
        duration: seconds(2.0),
        content: AnnotationPreset::CalloutBox.content("A".into()),
    };
    document
        .editor
        .apply(Edit::AddAnnotation { annotation })
        .expect("an annotation");
    let rendered = document.editor.render().expect("a render");
    assert!(
        rendered.annotations.is_empty(),
        "{:?}",
        rendered.annotations
    );
    let late: Vec<bool> = rows_of(Some(&document))
        .iter()
        .map(|row| row.late)
        .collect();
    assert_eq!(late, vec![true]);
}

#[test]
fn the_list_shows_the_first_line_of_the_text_that_is_not_blank() {
    let mut panel = Panel::open();
    // The form trims the text, but a recording or a project file can hold a
    // text that starts with a blank line.
    let annotation = AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(1.0),
        duration: seconds(2.0),
        content: AnnotationPreset::CalloutBox.content("\n  \n  Build  \nmore".into()),
    };
    panel.apply(Edit::AddAnnotation { annotation });
    let page = panel.html();
    assert!(
        page.contains(r#"<span class="annotation-text">Build</span>"#),
        "{page}"
    );
}

#[test]
fn a_drag_of_the_annotation_in_edit_fills_the_times_and_a_save_keeps_the_typed_text() {
    let mut panel = Panel::open();
    panel.add("10", "5", "Hello");
    let edit = panel.newest_clicks[0];
    panel.click(edit);
    panel.type_into(panel.field(TEXT), "Typed");
    let marker = panel.annotations.borrow()[0].clone();

    // The edit of the drop of a drag of the bar.
    let annotation = AnnotationMarker {
        start: seconds(17.5),
        duration: seconds(2.25),
        ..marker
    };
    panel.apply(Edit::UpdateAnnotation { annotation });

    let page = panel.html();
    assert!(page.contains("Save Annotation"), "{page}");
    assert!(page.contains("value=\"17.5\""), "{page}");
    assert!(page.contains("value=\"2.25\""), "{page}");
    assert!(page.contains("value=\"Typed\""), "{page}");
    panel.click(panel.add_button());
    assert_eq!(panel.texts(), vec![(AnnotationId(1), "Typed".into())]);
    let saved = panel.annotations.borrow()[0].clone();
    assert_eq!((saved.start.get(), saved.duration.get()), (17.5, 2.25));
    assert_eq!(panel.outcomes(), vec![Ok(()), Ok(())]);
}

#[test]
fn an_undo_of_a_drag_of_the_annotation_in_edit_gives_back_its_times_and_keeps_the_typed_text() {
    let mut panel = Panel::open();
    panel.add("10", "5", "Hello");
    let edit = panel.newest_clicks[0];
    panel.click(edit);
    let marker = panel.annotations.borrow()[0].clone();
    let annotation = AnnotationMarker {
        start: seconds(17.5),
        ..marker
    };
    panel.apply(Edit::UpdateAnnotation { annotation });
    panel.type_into(panel.field(TEXT), "Typed");

    panel.undo();

    let page = panel.html();
    assert!(page.contains("Save Annotation"), "{page}");
    assert!(page.contains("value=\"10\""), "{page}");
    assert!(!page.contains("value=\"17.5\""), "{page}");
    assert!(page.contains("value=\"Typed\""), "{page}");
}

#[test]
fn an_undo_of_a_drag_does_not_give_back_a_time_that_a_person_typed_before_the_drag() {
    let mut panel = Panel::open();
    panel.add("10", "5", "Hello");
    let edit = panel.newest_clicks[0];
    panel.click(edit);
    panel.type_into(panel.field(START), "33");
    panel.type_into(panel.field(DURATION), "44");
    panel.type_into(panel.field(TEXT), "Typed");
    let marker = panel.annotations.borrow()[0].clone();
    let annotation = AnnotationMarker {
        start: seconds(17.5),
        ..marker
    };
    panel.apply(Edit::UpdateAnnotation { annotation });
    panel.run_effects();
    let page = panel.html();
    assert!(page.contains("value=\"17.5\""), "{page}");

    panel.undo();

    let page = panel.html();
    assert!(page.contains("Save Annotation"), "{page}");
    assert!(page.contains("value=\"10\""), "{page}");
    assert!(page.contains("value=\"5\""), "{page}");
    assert!(page.contains("value=\"Typed\""), "{page}");
    assert!(!page.contains("value=\"33\""), "{page}");
    assert!(!page.contains("value=\"44\""), "{page}");
    panel.click(panel.add_button());
    let saved = panel.annotations.borrow()[0].clone();
    assert_eq!(saved.start.get(), 10.0);
    assert_eq!(saved.duration.get(), 5.0);
    assert_eq!(saved.content.text().text, "Typed");
}

/// A color that no preset has.
const RED: HexColor = HexColor::from_rgb(0xff, 0x55, 0x55);

/// One highlight of each kind.
const HIGHLIGHTS: [Highlight; 3] = [
    Highlight::Rows {
        first_row: 5,
        last_row: 10,
    },
    Highlight::Box {
        first_row: 2,
        last_row: 6,
        first_column: 4,
        last_column: 30,
        color: RED,
    },
    Highlight::Arrow {
        row: 3,
        column: 12,
        direction: ArrowDirection::Up,
        color: RED,
    },
];

/// The marker of `highlight` from 1 s for 2 s, with a fade.
fn highlight_marker(highlight: Highlight) -> AnnotationMarker {
    AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(1.0),
        duration: seconds(2.0),
        content: AnnotationContent {
            shape: AnnotationShape::Highlight { highlight },
            transition: AnnotationTransition::Fade { seconds: 0.5 },
        },
    }
}

#[test]
fn the_list_shows_the_kind_and_the_place_of_each_highlight() {
    for (highlight, kind, place) in [
        (HIGHLIGHTS[0], "Row range", "rows 5 to 10"),
        (HIGHLIGHTS[1], "Box", "rows 2 to 6, columns 4 to 30"),
        (HIGHLIGHTS[2], "Arrow", "points up at row 3, column 12"),
    ] {
        let mut panel = Panel::open();
        panel.apply(Edit::AddAnnotation {
            annotation: highlight_marker(highlight),
        });
        let page = panel.html();
        for expected in [
            format!(r#"<span class="annotation-text">{kind}</span>"#),
            format!(r#"<span class="annotation-place">{place}</span>"#),
        ] {
            assert!(page.contains(&expected), "{expected}: {page}");
        }
    }
}

#[test]
fn a_highlight_goes_into_the_form_and_comes_back_out() {
    let arrows = [
        ArrowDirection::Down,
        ArrowDirection::Left,
        ArrowDirection::Right,
    ]
    .map(|direction| Highlight::Arrow {
        row: 7,
        column: 8,
        direction,
        color: RED,
    });
    for highlight in HIGHLIGHTS.into_iter().chain(arrows) {
        let marker = highlight_marker(highlight);
        let form = Form::from_marker(&marker);
        assert_eq!(form.target, Some(marker.clone()));
        assert_eq!(
            form.read(),
            Ok((marker.start, marker.duration, marker.content))
        );
    }
}

#[test]
fn the_arrow_pointer_preset_adds_its_arrow() {
    let mut panel = Panel::open();
    panel.click(panel.preset_button(2));
    panel.type_into(panel.field(START), "4");
    panel.click(panel.add_button());
    assert_eq!(panel.outcomes(), vec![Ok(())]);
    let added = panel.annotations.borrow()[0].clone();
    assert_eq!(
        added.content,
        AnnotationPreset::ArrowPointer.content(String::new())
    );
    assert_eq!((added.start.get(), added.duration.get()), (4.0, 3.0));
}

/// The label of each field of `page`, in the order of the page.
fn field_labels(page: &str) -> Vec<&str> {
    page.split(r#"<label class="annotation-field">"#)
        .skip(1)
        .filter_map(|field| field.split('<').next())
        .collect()
}

#[test]
fn the_form_shows_only_the_fields_of_its_kind() {
    let text: &[&str] = &[
        "Text",
        "Position",
        "Row",
        "Column",
        "Background",
        "Text color",
        "Font scale",
        "Corner radius",
    ];
    let boxed: &[&str] = &[
        "First row",
        "Last row",
        "First column",
        "Last column",
        "Color",
    ];
    let arrow: &[&str] = &["Row", "Column", "Direction", "Color"];
    for (kind, fields) in [
        ("text", text),
        ("rows", &["First row", "Last row"]),
        ("box", boxed),
        ("arrow", arrow),
    ] {
        let mut panel = Panel::open();
        panel.select_kind(kind);
        let expected = [
            &["Start", "Duration", "Kind"],
            fields,
            &["Transition", "Fade time"],
        ]
        .concat();
        assert_eq!(field_labels(&panel.html()), expected, "{kind}");
    }
}

#[test]
fn the_fields_of_each_kind_make_its_highlight() {
    let [rows, boxed, arrow] = HIGHLIGHTS;
    let red = RED.to_css();
    for (kind, values, highlight) in [
        ("rows", vec!["5", "10"], rows),
        ("box", vec!["2", "6", "4", "30", red.as_str()], boxed),
        ("arrow", vec!["3", "12", "up", red.as_str()], arrow),
    ] {
        let mut panel = Panel::open();
        let fields = panel.select_kind(kind);
        assert_eq!(fields.len(), values.len(), "{kind}");
        for (field, value) in fields.into_iter().zip(values) {
            panel.type_into(field, value);
        }
        panel.type_into(panel.field(START), "4");
        panel.click(panel.add_button());
        assert_eq!(panel.outcomes(), vec![Ok(())], "{kind}");
        let added = panel.annotations.borrow()[0].content.shape.clone();
        assert_eq!(added, AnnotationShape::Highlight { highlight });
    }
}

#[test]
fn a_bad_field_of_a_highlight_adds_nothing_and_sends_its_message() {
    for (kind, field, value, message) in [
        (
            "rows",
            0,
            "x",
            "the first row \"x\" is not a whole number from 0 to 65535",
        ),
        (
            "rows",
            1,
            "-1",
            "the last row \"-1\" is not a whole number from 0 to 65535",
        ),
        (
            "box",
            2,
            "",
            "the first column \"\" is not a whole number from 0 to 65535",
        ),
        (
            "box",
            3,
            "1",
            "the first column 2 is after the last column 1",
        ),
        ("arrow", 3, "red", "the color \"red\" is not #rrggbb"),
    ] {
        let mut panel = Panel::open();
        let fields = panel.select_kind(kind);
        panel.type_into(fields[field], value);
        panel.type_into(panel.field(START), "4");
        panel.click(panel.add_button());
        assert_eq!(panel.outcomes(), vec![Err(format!("{FAILED}: {message}"))]);
        assert!(panel.annotations.borrow().is_empty(), "{message}");
    }
}

#[test]
fn an_edit_of_a_highlight_changes_it_and_a_remove_deletes_it() {
    let mut panel = Panel::open();
    panel.apply(Edit::AddAnnotation {
        annotation: highlight_marker(HIGHLIGHTS[0]),
    });
    let [edit, remove] = panel.newest_clicks[..] else {
        panic!("the buttons Edit and Remove: {:?}", panel.newest_clicks)
    };
    panel.click(edit);
    // The form of a text goes away, and the two fields of a row range come.
    let [_, last_row] = panel.newest_inputs[..] else {
        panic!("the fields of a row range: {:?}", panel.newest_inputs)
    };
    panel.type_into(last_row, "8");
    panel.click(panel.add_button());
    let changed = Highlight::Rows {
        first_row: 5,
        last_row: 8,
    };
    assert_eq!(
        *panel.annotations.borrow(),
        [highlight_marker(changed)],
        "the save keeps the times and the fade"
    );

    panel.click(remove);
    assert!(panel.annotations.borrow().is_empty());
    assert_eq!(panel.outcomes(), vec![Ok(()), Ok(())]);
}
