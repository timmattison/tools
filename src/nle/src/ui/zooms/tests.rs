//! Tests of the zoom form and of the zoom panel.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Once};

use dioxus::prelude::*;
use dioxus_core::{ElementId, Mutation};

use super::{Document, Form, ZoomsPanel};
use crate::pipeline::FilterRegistry;
use crate::types::Seconds;
use crate::ui::tests::fixture;
use crate::zoom::{ZoomContent, ZoomId, ZoomMarker, ZoomRegion};

/// The start of the message of a zoom action that failed.
const FAILED: &str = "Failed to change the zooms";

fn seconds(value: f64) -> Seconds {
    Seconds::new(value).expect("a time")
}

/// A zoom with a value of its own in each field.
fn marker() -> ZoomMarker {
    ZoomMarker {
        id: ZoomId(4),
        start: seconds(83.5),
        duration: seconds(2.5),
        content: ZoomContent {
            level: 1.75,
            region: ZoomRegion {
                first_row: 5,
                last_row: 10,
                first_column: 20,
                last_column: 60,
            },
            transition_duration: seconds(0.25),
        },
    }
}

/// The default form with a start.
fn filled() -> Form {
    Form {
        start: "1:05".into(),
        ..Form::default()
    }
}

#[test]
fn the_default_form_zooms_into_the_top_left_quarter_of_a_screen_of_80_by_24() {
    let form = Form::default();
    assert_eq!(form.start, "");
    assert_eq!(form.target, None);

    let (start, duration, content) = filled().read().expect("good fields");

    assert_eq!((start.get(), duration.get()), (65.0, 3.0));
    let expected = ZoomContent {
        level: 2.0,
        region: ZoomRegion {
            first_row: 0,
            last_row: 11,
            first_column: 0,
            last_column: 39,
        },
        transition_duration: seconds(0.5),
    };
    assert_eq!(content, expected);
}

/// A change of one field of the form.
type Change = fn(&mut Form);

#[test]
fn read_gives_the_message_of_each_bad_field() {
    let cases: [(Change, &str); 11] = [
        (|f| f.start = " ".into(), "the time is empty"),
        (|f| f.duration = "0".into(), "the duration is not above 0"),
        (
            |f| f.level = "big".into(),
            "the level \"big\" is not a number",
        ),
        (
            |f| f.level = "9".into(),
            "the zoom level 9 is not from 1 to 8",
        ),
        (
            |f| f.first_row = "x".into(),
            "the first row \"x\" is not a whole number from 0 to 65535",
        ),
        (
            |f| f.last_row = "-1".into(),
            "the last row \"-1\" is not a whole number from 0 to 65535",
        ),
        (
            |f| f.first_column = "1.5".into(),
            "the first column \"1.5\" is not a whole number from 0 to 65535",
        ),
        (
            |f| f.last_column = "70000".into(),
            "the last column \"70000\" is not a whole number from 0 to 65535",
        ),
        (
            |f| f.first_row = "12".into(),
            "the first row 12 is after the last row 11",
        ),
        (
            |f| f.transition = "soon".into(),
            "the transition time \"soon\" is not a number",
        ),
        (
            |f| f.transition = "-1".into(),
            "the transition time -1 s is not a time of 0 s or more",
        ),
    ];
    for (change, message) in cases {
        let mut form = filled();
        change(&mut form);
        assert_eq!(form.read(), Err(message.to_string()));
    }
}

#[test]
fn a_marker_goes_into_the_form_and_comes_back_out() {
    let marker = marker();
    let form = Form::from_marker(&marker);
    assert_eq!(form.target, Some(marker.clone()));
    let read = form.read().expect("a form of a marker");
    assert_eq!(read, (marker.start, marker.duration, marker.content));
}

#[test]
fn a_form_whose_target_the_project_does_not_hold_exactly_is_the_default_form() {
    let marker = marker();
    let form = Form::from_marker(&marker);
    assert_eq!(form.for_zooms(std::slice::from_ref(&marker)), form);
    assert_eq!(form.for_zooms(&[]), Form::default());
    let mut changed = marker;
    changed.content.level = 3.0;
    assert_eq!(form.for_zooms(&[changed]), Form::default());
    // A form with no target stays as it is.
    assert_eq!(filled().for_zooms(&[]), filled());
}

type Outcomes = Rc<RefCell<Vec<Result<(), String>>>>;
type Loaded = Rc<RefCell<Option<Signal<Option<Document>>>>>;

/// Where the test root reports to.
#[derive(Clone, Default)]
struct Setup {
    /// The results that the panel sent to `on_result`.
    outcomes: Outcomes,
    /// The document signal of the root, which a test reads and changes from
    /// outside.
    loaded: Loaded,
}

/// A root that holds a document with no zoom and shows the panel.
fn root() -> Element {
    let setup = use_context::<Setup>();
    let loaded = use_signal(|| {
        Some(Document::open(fixture(), Arc::new(FilterRegistry::new())).expect("a document"))
    });
    *setup.loaded.borrow_mut() = Some(loaded);
    let outcomes = setup.outcomes;
    rsx! {
        ZoomsPanel {
            loaded,
            on_result: move |result| outcomes.borrow_mut().push(result),
        }
    }
}

/// A rendered panel that a test drives.
struct Panel {
    dom: VirtualDom,
    /// The input listeners of the open panel, in the order of the page: Start,
    /// Duration, Level, First row, Last row, First column, Last column, and
    /// Transition time.
    inputs: Vec<ElementId>,
    /// The Add Zoom button, which is also the Save Zoom button.
    add: Option<ElementId>,
    /// The click listeners that the newest render created.
    newest_clicks: Vec<ElementId>,
    setup: Setup,
}

/// The ids in `edits` that got a listener for the event `event`.
fn listeners(edits: &[Mutation], event: &str) -> Vec<ElementId> {
    edits
        .iter()
        .filter_map(|edit| match edit {
            Mutation::NewEventListener { name, id } if name == event => Some(*id),
            _ => None,
        })
        .collect()
}

impl Panel {
    fn open() -> Self {
        static CONVERTER: Once = Once::new();
        CONVERTER.call_once(|| {
            dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        });
        let setup = Setup::default();
        let mut dom = VirtualDom::new(root).with_root_context(setup.clone());
        let edits = dom.rebuild_to_vec().edits;
        let newest_clicks = listeners(&edits, "click");
        // Each field is a dynamic part of the panel, and Dioxus creates those
        // parts from the last one to the first one.
        let mut inputs = listeners(&edits, "input");
        inputs.reverse();
        Self {
            dom,
            inputs,
            add: newest_clicks.first().copied(),
            newest_clicks,
            setup,
        }
    }

    fn send(&mut self, event: &str, data: Rc<PlatformEventData>, id: ElementId) {
        let data = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event(event, data, id);
        self.render();
    }

    fn render(&mut self) {
        let edits = self.dom.render_immediate_to_vec().edits;
        self.newest_clicks = listeners(&edits, "click");
    }

    fn click(&mut self, id: ElementId) {
        let data = Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default()));
        self.send("click", data, id);
    }

    fn click_add(&mut self) {
        let add = self.add.expect("a panel with an Add Zoom button");
        self.click(add);
    }

    /// Types each of `texts` into the fields, in the order of the page.
    fn fill(&mut self, texts: [&str; 8]) {
        let fields: [ElementId; 8] = self
            .inputs
            .clone()
            .try_into()
            .expect("a panel with 8 fields");
        for (field, text) in fields.into_iter().zip(texts) {
            let form = dioxus::html::SerializedFormData::new(text.to_owned(), Vec::new());
            let data = Rc::new(PlatformEventData::new(Box::new(form)));
            self.send("input", data, field);
        }
    }

    /// Undoes the newest edit, as the Undo button of the menu bar does.
    fn undo(&mut self) {
        let mut loaded = self.setup.loaded.borrow().expect("the root has a document");
        let undone = self.dom.in_runtime(|| {
            loaded
                .write()
                .as_mut()
                .is_some_and(|open| open.editor.undo())
        });
        assert!(undone, "the editor has an edit to undo");
        self.render();
    }

    /// The zooms of the project in the editor.
    fn zooms(&self) -> Vec<ZoomMarker> {
        let loaded = self.setup.loaded.borrow().expect("the root has a document");
        self.dom.in_runtime(|| {
            loaded
                .peek()
                .as_ref()
                .map(|open| open.editor.project().zooms.clone())
                .unwrap_or_default()
        })
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.dom)
    }

    /// The text that the Start field, the first field of the page, shows.
    fn start_text(&self) -> String {
        let page = self.html();
        page.split_once("<input")
            .and_then(|(_, input)| input.split_once(" value=\""))
            .and_then(|(_, value)| value.split_once('"'))
            .map(|(text, _)| text.to_owned())
            .unwrap_or_else(|| panic!("no Start field in {page}"))
    }

    fn outcomes(&self) -> Vec<Result<(), String>> {
        self.setup.outcomes.borrow().clone()
    }
}

/// The text of the fields for `marker`.
const MARKER_TEXTS: [&str; 8] = ["1:23.5", "2.5", "1.75", "5", "10", "20", "60", "0.25"];

#[test]
fn the_panel_adds_edits_and_removes_a_zoom() {
    let mut panel = Panel::open();
    let page = panel.html();
    assert!(page.contains("class=\"zooms-panel\""), "{page}");
    assert!(page.contains(">Zooms<"), "{page}");
    assert!(page.contains("No zooms yet"), "{page}");
    // Only the level has a largest value. The stepper stops at it.
    assert!(page.contains("min=\"1\" max=\"8\""), "{page}");
    assert_eq!(page.matches(" max=").count(), 1, "{page}");

    panel.fill(MARKER_TEXTS);
    panel.click_add();
    let first = ZoomMarker {
        id: ZoomId(1),
        ..marker()
    };
    assert_eq!(panel.zooms(), std::slice::from_ref(&first));
    let page = panel.html();
    assert!(!page.contains("No zooms yet"), "{page}");
    for text in ["1:23.5", "1.75x", "rows 5 to 10, columns 20 to 60"] {
        assert!(page.contains(text), "{text} in {page}");
    }

    // The row has the buttons Edit and Remove, in this order.
    let &[edit, remove] = panel.newest_clicks.as_slice() else {
        panic!("the row made the buttons {:?}", panel.newest_clicks);
    };
    panel.click(edit);
    let page = panel.html();
    assert!(page.contains("Save Zoom"), "{page}");
    assert!(page.contains("Cancel"), "{page}");
    panel.fill(["1:23.5", "2.5", "4", "5", "10", "20", "60", "0.25"]);
    panel.click_add();
    let mut changed = first;
    changed.content.level = 4.0;
    assert_eq!(panel.zooms(), [changed]);
    let page = panel.html();
    assert!(page.contains("Add Zoom"), "{page}");
    assert!(!page.contains("Cancel"), "{page}");

    panel.click(remove);
    assert_eq!(panel.zooms(), []);
    assert!(panel.html().contains("No zooms yet"));
    assert_eq!(panel.outcomes(), [Ok(()), Ok(()), Ok(())]);
}

#[test]
fn a_bad_field_adds_nothing_and_keeps_the_form_and_sends_its_message() {
    let mut panel = Panel::open();
    panel.fill(["1", "2", "9", "5", "10", "20", "61", "0.25"]);
    panel.click_add();
    assert_eq!(panel.zooms(), []);
    assert_eq!(
        panel.outcomes(),
        [Err(format!(
            "{FAILED}: the zoom level 9 is not from 1 to 8"
        ))]
    );
    let page = panel.html();
    assert!(page.contains("value=\"61\""), "{page}");
}

#[test]
fn cancel_ends_the_edit_and_changes_no_project() {
    let mut panel = Panel::open();
    panel.fill(MARKER_TEXTS);
    panel.click_add();
    let before = panel.zooms();
    let edit = *panel.newest_clicks.first().expect("the Edit button");
    panel.click(edit);
    let cancel = *panel.newest_clicks.first().expect("the Cancel button");
    panel.click(cancel);
    let page = panel.html();
    assert!(page.contains("Add Zoom"), "{page}");
    assert!(!page.contains("Cancel"), "{page}");
    assert_eq!(panel.zooms(), before);
    assert_eq!(panel.outcomes(), [Ok(())]);
}

#[test]
fn a_remove_of_the_zoom_in_edit_ends_the_edit_also_after_an_undo() {
    let mut panel = Panel::open();
    panel.fill(MARKER_TEXTS);
    panel.click_add();
    let &[edit, remove] = panel.newest_clicks.as_slice() else {
        panic!("the row made the buttons {:?}", panel.newest_clicks);
    };
    panel.click(edit);
    assert!(panel.html().contains("Save Zoom"));
    panel.click(remove);
    assert_eq!(panel.zooms(), []);

    // The undo gives back the exact marker, but not the edit of it.
    panel.undo();
    assert_eq!(panel.zooms().len(), 1);
    let page = panel.html();
    assert!(page.contains("Add Zoom"), "{page}");
    assert!(!page.contains("Save Zoom"), "{page}");
}

#[test]
fn a_zoom_that_the_render_drops_has_the_note_after_the_end() {
    let note = "after the end";
    // The fixture is shorter than 5 hours, and it is longer than 0.1 s.
    for (start, late) in [("0.1", false), ("5:00:00", true)] {
        let mut panel = Panel::open();
        let [_, others @ ..] = MARKER_TEXTS;
        let [duration, level, first_row, last_row, first_column, last_column, transition] = others;
        panel.fill([
            start,
            duration,
            level,
            first_row,
            last_row,
            first_column,
            last_column,
            transition,
        ]);
        panel.click_add();
        assert_eq!(panel.zooms().len(), 1);
        assert_eq!(panel.html().contains(note), late, "{start}");
    }
}

/// The buttons of one row of the list.
#[derive(Clone, Copy)]
struct RowButtons {
    edit: ElementId,
    remove: ElementId,
}

/// A panel with two zooms. The zoom with the later start was added first, thus
/// the order of the adds is not the order of the starts.
struct TwoZooms {
    panel: Panel,
    /// The zoom that starts at 20 s, with level 5. It was added first.
    later: RowButtons,
    /// The zoom that starts at 10 s, with level 3. It was added last.
    earlier: RowButtons,
}

/// Adds a zoom that starts at `start` with `level`, and gives the buttons of its
/// row.
fn add_zoom(panel: &mut Panel, start: &str, level: &str) -> RowButtons {
    let [_, duration, _, first_row, last_row, first_column, last_column, transition] = MARKER_TEXTS;
    panel.fill([
        start,
        duration,
        level,
        first_row,
        last_row,
        first_column,
        last_column,
        transition,
    ]);
    panel.click_add();
    let &[edit, remove] = panel.newest_clicks.as_slice() else {
        panic!("the row made the buttons {:?}", panel.newest_clicks);
    };
    RowButtons { edit, remove }
}

fn two_zooms() -> TwoZooms {
    let mut panel = Panel::open();
    let later = add_zoom(&mut panel, "20", "5");
    let earlier = add_zoom(&mut panel, "10", "3");
    TwoZooms {
        panel,
        later,
        earlier,
    }
}

#[test]
fn an_undo_that_removes_the_zoom_in_edit_empties_the_form() {
    let TwoZooms {
        mut panel, earlier, ..
    } = two_zooms();
    panel.click(earlier.edit);
    assert!(panel.html().contains("Save Zoom"));

    // The undo removes the zoom that was added last.
    panel.undo();

    assert_eq!(panel.zooms().len(), 1);
    let page = panel.html();
    assert!(page.contains("Add Zoom"), "{page}");
    assert!(!page.contains("Save Zoom"), "{page}");
    assert!(!page.contains("Cancel"), "{page}");
    assert_eq!(panel.start_text(), "", "{page}");
}

#[test]
fn a_remove_of_a_different_zoom_keeps_the_edit_and_the_typed_text() {
    let TwoZooms {
        mut panel,
        later,
        earlier,
    } = two_zooms();
    panel.click(later.edit);
    panel.fill(["31", "4", "6", "1", "2", "3", "4", "0.75"]);

    panel.click(earlier.remove);

    let page = panel.html();
    assert!(page.contains("Save Zoom"), "{page}");
    assert_eq!(panel.start_text(), "31", "{page}");
    panel.click_add();
    let saved = ZoomMarker {
        id: ZoomId(1),
        start: seconds(31.0),
        duration: seconds(4.0),
        content: ZoomContent {
            level: 6.0,
            region: ZoomRegion {
                first_row: 1,
                last_row: 2,
                first_column: 3,
                last_column: 4,
            },
            transition_duration: seconds(0.75),
        },
    };
    assert_eq!(panel.zooms(), [saved]);
}

#[test]
fn the_rows_are_in_the_order_of_the_start() {
    let TwoZooms { panel, .. } = two_zooms();

    let page = panel.html();

    let position = |level: &str| {
        page.find(level)
            .unwrap_or_else(|| panic!("no {level} in {page}"))
    };
    assert!(position(">3x<") < position(">5x<"), "{page}");
}
