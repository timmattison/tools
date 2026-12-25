//! Tests of the view of the timeline. Each test renders the view of a
//! document with the Dioxus SSR renderer, sends it events, and reads the page
//! as text.

use std::any::Any;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Once};

use dioxus::html::geometry::PixelsSize;
use dioxus::html::point_interaction::SerializedPointInteraction;
use dioxus::html::{
    Code, Key, Location, Modifiers, PlatformEventData, SerializedKeyboardData, SerializedMouseData,
    SerializedResizeData, SerializedWheelData,
};
use dioxus_core::{AttributeValue, ElementId, Mutation};

use super::*;
use crate::annotation::{AnnotationId, AnnotationPreset};
use crate::editor::Edit;
use crate::filters::PauseInsertion;
use crate::preview::playback::Rate;
use crate::preview::PreviewTheme;
use crate::timeline::{Extent, HANDLE_WIDTH, MIN_TRIM_WIDTH, TRACK_HEIGHT, ZOOM_STEP};
use crate::types::{
    AppliedFilter, ChapterId, ChapterMarker, ClipId, Event, EventType, FilterRegion,
    LoadedRecording, Recording, Seconds, TrackId, Transition,
};
use crate::ui::pauses::use_pause_tool;
use crate::ui::preview::{use_rendered, use_transport};
use crate::zoom::{ZoomContent, ZoomId, ZoomRegion};

/// The length of the fixture recording, in seconds.
const LENGTH: f64 = 60.0;
/// The title of the fixture recording.
const TITLE: &str = "Demo";

/// A recording of `LENGTH` seconds and `width` x `height` cells, with an
/// output event each half second.
fn recording(width: u16, height: u16) -> Recording {
    Recording {
        version: 2,
        width,
        height,
        timestamp: 0.0,
        duration: LENGTH,
        command: "echo".into(),
        title: TITLE.into(),
        env: BTreeMap::new(),
        events: (0..120)
            .map(|index| Event {
                time: f64::from(index) / 2.0,
                event_type: EventType::Output,
                data: "x".into(),
            })
            .collect(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    }
}

/// The loaded form of a recording of 80 x 24 cells.
fn loaded() -> LoadedRecording {
    let recording = recording(80, 24);
    LoadedRecording {
        metadata: recording.metadata("/tmp/demo.json"),
        recording,
    }
}

/// What the test root builds its document from: the edits that the editor of
/// the document applies to the project of `loaded()`.
#[derive(Clone)]
struct Edits(Vec<Edit>);

/// The transport and the render of the window of the test root.
type Window = (Transport, Memo<RenderedState>);

/// What the test root gives back to the test: the transport and the render
/// of its window.
#[derive(Clone, Default)]
struct Probe(Rc<Cell<Option<Window>>>);

/// What the test root gives back to the test: the signal of its document.
#[derive(Clone, Default)]
struct DocumentProbe(Rc<Cell<Option<Signal<Option<Document>>>>>);

/// What the test root gives back to the test: the signal of its banner.
#[derive(Clone, Default)]
struct BannerProbe(Rc<Cell<Option<Signal<Option<String>>>>>);

/// What the test root gives back to the test: the signal of its selection.
#[derive(Clone, Default)]
struct SelectionProbe(Rc<Cell<Option<Signal<Option<Selected>>>>>);

/// What the test root gives back to the test: its pause tool.
#[derive(Clone, Default)]
struct PauseToolProbe(Rc<Cell<Option<PauseTool>>>);

/// A test root that shows the view of the timeline of a document, with the
/// transport and the render of a window.
fn root() -> Element {
    let Edits(edits) = use_context::<Edits>();
    let Probe(probe) = use_context::<Probe>();
    let DocumentProbe(document_probe) = use_context::<DocumentProbe>();
    let BannerProbe(banner_probe) = use_context::<BannerProbe>();
    let SelectionProbe(selection_probe) = use_context::<SelectionProbe>();
    let PauseToolProbe(pause_tool_probe) = use_context::<PauseToolProbe>();
    let loaded = use_signal(|| {
        let mut document =
            Document::open(loaded(), Arc::new(crate::filters::registry())).expect("a document");
        for edit in edits {
            document.editor.apply(edit).expect("an edit that applies");
        }
        Some(document)
    });
    let view = use_signal(View::default);
    let theme = use_signal(PreviewTheme::default);
    let rendered = use_rendered(loaded, theme);
    let transport = use_transport();
    probe.set(Some((transport, rendered)));
    let banner = use_signal(|| None::<String>);
    document_probe.set(Some(loaded));
    banner_probe.set(Some(banner));
    let selection = use_signal(|| None::<Selected>);
    selection_probe.set(Some(selection));
    let pause_tool = use_pause_tool();
    pause_tool_probe.set(Some(pause_tool));
    rsx! {
        TimelineView { loaded, view, selection, rendered, transport, pause_tool, banner }
    }
}

/// A rendered view of the timeline that a test sends events to.
struct Page {
    dom: VirtualDom,
    /// The name and the element of each listener, in creation order.
    listeners: Vec<(String, ElementId)>,
    /// The element and the text of each `title` that a render set, in the
    /// order of the renders.
    titles: Vec<(ElementId, String)>,
    /// The transport and the render of the root.
    probe: Probe,
    /// The signal of the document of the root.
    document: DocumentProbe,
    /// The signal of the banner of the root.
    banner: BannerProbe,
    /// The signal of the selection of the root.
    selection: SelectionProbe,
    /// The pause tool of the root.
    pause_tool: PauseToolProbe,
    /// The mutations of the render after the last event.
    last: Vec<Mutation>,
}

impl Page {
    /// Renders the view of a document whose editor applied `edits`.
    fn open(edits: Vec<Edit>) -> Self {
        static CONVERTER: Once = Once::new();
        CONVERTER.call_once(|| {
            dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        });
        let probe = Probe::default();
        let document = DocumentProbe::default();
        let banner = BannerProbe::default();
        let selection = SelectionProbe::default();
        let pause_tool = PauseToolProbe::default();
        let mut dom = VirtualDom::new(root)
            .with_root_context(Edits(edits))
            .with_root_context(probe.clone())
            .with_root_context(document.clone())
            .with_root_context(banner.clone())
            .with_root_context(selection.clone())
            .with_root_context(pause_tool.clone());
        let edits = dom.rebuild_to_vec().edits;
        let mut page = Self {
            dom,
            listeners: Vec::new(),
            titles: Vec::new(),
            probe,
            document,
            banner,
            selection,
            pause_tool,
            last: Vec::new(),
        };
        page.note(&edits);
        page
    }

    /// Keeps each new listener and each `title` of `edits`.
    fn note(&mut self, edits: &[Mutation]) {
        for edit in edits {
            match edit {
                Mutation::NewEventListener { name, id } => {
                    self.listeners.push((name.clone(), *id));
                }
                Mutation::SetAttribute {
                    name: "title",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => self.titles.push((*id, text.clone())),
                _ => {}
            }
        }
    }

    /// The label of the one mark of a redaction: the element whose `title`
    /// starts with `REDACTION_TITLE_START`. It must have a `pointerdown`
    /// listener, because Dioxus drops an event for an element with no listener,
    /// and a test that expects no change then passes with no handler.
    fn redaction_label(&self) -> ElementId {
        let labels: Vec<ElementId> = self
            .titles
            .iter()
            .filter(|(_, title)| title.starts_with(REDACTION_TITLE_START))
            .map(|(id, _)| *id)
            .collect();
        let [label] = labels[..] else {
            panic!("one label of a redaction expected: {labels:?}")
        };
        let targets = self.with("pointerdown");
        assert!(targets.contains(&label), "the label takes no press");
        label
    }

    /// The elements with a listener of `name`, in creation order.
    fn with(&self, name: &str) -> Vec<ElementId> {
        self.listeners
            .iter()
            .filter(|(listener, _)| listener == name)
            .map(|(_, id)| *id)
            .collect()
    }

    /// The one element with a listener of `name`.
    fn one(&self, name: &str) -> ElementId {
        let ids = self.with(name);
        let [id] = ids[..] else {
            panic!("the page has the {name} listeners {ids:?}")
        };
        id
    }

    /// The Add Track, Cut, Pause Tool, Zoom out, Zoom in, and Fit buttons, in
    /// this order.
    fn tools(&self) -> [ElementId; 6] {
        self.with("click")
            .try_into()
            .unwrap_or_else(|ids: Vec<ElementId>| panic!("the page has the buttons {ids:?}"))
    }

    /// The Zoom out, Zoom in, and Fit buttons, in this order.
    fn buttons(&self) -> [ElementId; 3] {
        let [_, _, _, zoom_out, zoom_in, fit] = self.tools();
        [zoom_out, zoom_in, fit]
    }

    /// The Cut button.
    fn cut_button(&self) -> ElementId {
        let [_, cut, ..] = self.tools();
        cut
    }

    /// Clicks the Pause Tool button.
    fn click_pause_tool(&mut self) {
        let [_, _, pause_tool, ..] = self.tools();
        self.click(pause_tool);
    }

    /// Turns the pause tool on, and gives back the view.
    fn turn_pause_tool_on(&mut self) -> ElementId {
        self.click_pause_tool();
        let html = self.html();
        assert!(html.contains(PAUSING_VIEW), "{html}");
        self.view()
    }

    /// Gives the next pause the duration `text`, as the pause panel does.
    fn set_pause_duration(&mut self, text: &str) {
        let pause_tool = self.pause_tool.0.get().expect("a root that ran");
        self.dom
            .in_runtime(|| pause_tool.set_duration(text.to_owned()));
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
    }

    /// The Add Track button.
    fn add_track_button(&self) -> ElementId {
        let [add_track, ..] = self.tools();
        add_track
    }

    /// Sends the event `name` with `data` to `id`, renders, and gives back
    /// the event, so a test can read its default action.
    fn send(
        &mut self,
        name: &str,
        data: Box<dyn Any>,
        id: ElementId,
    ) -> dioxus::prelude::Event<dyn Any> {
        let data = Rc::new(PlatformEventData::new(data));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event(name, event.clone(), id);
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
        self.last = edits;
        event
    }

    /// Clicks the button `id`.
    fn click(&mut self, id: ElementId) {
        self.send("click", Box::<SerializedMouseData>::default(), id);
    }

    /// Sends a wheel event of `x` and `y` pixels at `client_x` in the view,
    /// with `modifiers`, and gives back the event.
    fn wheel(
        &mut self,
        x: f64,
        y: f64,
        client_x: f64,
        modifiers: Modifiers,
    ) -> dioxus::prelude::Event<dyn Any> {
        let data = SerializedWheelData {
            mouse: SerializedPointInteraction {
                client_x,
                ctrl_key: modifiers.contains(Modifiers::CONTROL),
                meta_key: modifiers.contains(Modifiers::META),
                shift_key: modifiers.contains(Modifiers::SHIFT),
                alt_key: modifiers.contains(Modifiers::ALT),
                ..SerializedPointInteraction::default()
            },
            delta_mode: 0,
            delta_x: x,
            delta_y: y,
            delta_z: 0.0,
        };
        let view = self.one("wheel");
        self.send("wheel", Box::new(data), view)
    }

    /// Sends a press of the key with the text `text`, with `modifiers`.
    fn key(&mut self, text: &str, modifiers: Modifiers) -> dioxus::prelude::Event<dyn Any> {
        self.press_key(Key::Character(text.into()), modifiers, false)
    }

    /// Sends a press of `key` with `modifiers`. A press with `repeat` is one
    /// that the system repeats while the key is held down.
    fn press_key(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        repeat: bool,
    ) -> dioxus::prelude::Event<dyn Any> {
        let data = SerializedKeyboardData::new(
            key,
            Code::Unidentified,
            Location::Standard,
            repeat,
            modifiers,
            false,
        );
        let view = self.one("keydown");
        self.send("keydown", Box::new(data), view)
    }

    /// The transport and the render of the root.
    fn transport(&self) -> Window {
        self.probe.0.get().expect("a root that ran")
    }

    /// The project time of the playhead.
    fn project_time(&self) -> f64 {
        let (transport, _) = self.transport();
        self.dom
            .in_runtime(|| transport.playhead.peek().project().get())
    }

    /// The time of the render that the playhead shows.
    fn rendered_time(&self) -> f64 {
        let (transport, rendered) = self.transport();
        self.dom
            .in_runtime(|| transport.rendered_at(&rendered.peek()).get())
    }

    /// The end of the render, or `None` for a render that failed.
    fn rendered_end(&self) -> Option<f64> {
        let (_, rendered) = self.transport();
        self.dom.in_runtime(|| match &*rendered.peek() {
            Some(Ok(current)) => Some(current.recording.duration),
            _ => None,
        })
    }

    /// The rate of playback.
    fn rate(&self) -> Rate {
        let (transport, _) = self.transport();
        self.dom.in_runtime(|| *transport.rate.peek())
    }

    /// Sets the rate of playback, as a key or a button would, and renders.
    fn set_rate(&mut self, rate: Rate) {
        let (mut transport, _) = self.transport();
        self.dom.in_runtime(|| transport.rate.set(rate));
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
    }

    /// Puts the playhead at `at`, a time of the render, and renders.
    fn seek_rendered(&mut self, at: f64) {
        let (transport, rendered) = self.transport();
        self.dom
            .in_runtime(|| transport.seek_rendered(seconds(at), &rendered.peek()));
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
    }

    /// The view: the element with the key listener.
    fn view(&self) -> ElementId {
        self.one("keydown")
    }

    /// The scroll container of the tracks, whose scrollbar sends its presses to
    /// it: the first element with a pointer down listener after the view.
    fn tracks_scroller(&self) -> ElementId {
        let view = self.view();
        self.with("pointerdown")
            .into_iter()
            .find(|id| *id != view)
            .expect("a scroll container of the tracks")
    }

    /// The area of the tracks: the element of the rows. It has the second
    /// pointer down listener after the view, because Dioxus creates the
    /// listeners of the template in document order: the view, the scroll
    /// container, and the rows. A press on it that no clip takes starts a
    /// selection.
    fn tracks_area(&self) -> ElementId {
        let view = self.view();
        self.with("pointerdown")
            .into_iter()
            .filter(|id| *id != view)
            .nth(1)
            .expect("an area of the tracks")
    }

    /// The elements other than the view, the scroll container, and the rows
    /// with a pointer down listener, in creation order: the labels of the
    /// chapters, then the blocks of the clips, and also the labels of the
    /// redactions on a page that has them. Dioxus creates the dynamic
    /// nodes of the view from the last to the first, and the chapters come
    /// after the tracks in the view.
    fn pointer_targets(&self) -> Vec<ElementId> {
        let taken = [self.view(), self.tracks_scroller(), self.tracks_area()];
        self.with("pointerdown")
            .into_iter()
            .filter(|id| !taken.contains(id))
            .collect()
    }

    /// Sends the pointer event `name` at `client_x` to `id`, with `buttons`
    /// held and `button` as the button that changed, and gives back the event.
    fn pointer_with(
        &mut self,
        name: &str,
        id: ElementId,
        client_x: f64,
        buttons: u16,
        button: i16,
    ) -> dioxus::prelude::Event<dyn Any> {
        let data = crate::ui::tests::pointer_data(client_x, buttons, button);
        self.send(name, Box::new(data), id)
    }

    /// Presses the primary button at `client_x` on `id`.
    fn press_at(&mut self, id: ElementId, client_x: f64) {
        self.pointer_with("pointerdown", id, client_x, 1, 0);
    }

    /// Moves the pointer to `client_x` on the view with the primary button held.
    fn drag_to(&mut self, client_x: f64) {
        let view = self.view();
        self.pointer_with("pointermove", view, client_x, 1, 0);
    }

    /// Moves the pointer to `client_x` on the view with no button held.
    fn hover_at(&mut self, client_x: f64) {
        let view = self.view();
        self.pointer_with("pointermove", view, client_x, 0, 0);
    }

    /// Releases the primary button at `client_x` on the view.
    fn release_at(&mut self, client_x: f64) {
        let view = self.view();
        self.pointer_with("pointerup", view, client_x, 0, 0);
    }

    /// Sends a resize of the view to `width` pixels.
    fn resize(&mut self, width: f64) {
        let size = PixelsSize::new(width, 160.0);
        let view = self.one("resize");
        self.send(
            "resize",
            Box::new(SerializedResizeData::new(size, size)),
            view,
        );
    }

    /// The project of the document of the root.
    fn project(&self) -> EditProject {
        let loaded = self.document.0.get().expect("a root that ran");
        self.dom.in_runtime(|| {
            loaded
                .peek()
                .as_ref()
                .expect("an open document")
                .editor
                .project()
                .clone()
        })
    }

    /// Whether the editor of the document has an edit to undo.
    fn can_undo(&self) -> bool {
        let loaded = self.document.0.get().expect("a root that ran");
        self.dom.in_runtime(|| {
            loaded
                .peek()
                .as_ref()
                .is_some_and(|open| open.editor.can_undo())
        })
    }

    /// Undoes the last edit of the document with `Editor::undo`, and renders.
    /// The answer is `false` when there was nothing to undo.
    fn undo(&mut self) -> bool {
        let mut loaded = self.document.0.get().expect("a root that ran");
        let undone = self.dom.in_runtime(|| {
            loaded
                .write()
                .as_mut()
                .is_some_and(|open| open.editor.undo())
        });
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
        undone
    }

    /// The selection of the root, or `None` for no selection.
    fn selection(&self) -> Option<Selection> {
        let selection = self.selection.0.get().expect("a root that ran");
        self.dom
            .in_runtime(|| (*selection.peek()).map(Selected::region))
    }

    /// Sets the selection of the root, as a key or an earlier drag would, and
    /// renders.
    fn select(&mut self, chosen: Option<Selection>) {
        let mut selection = self.selection.0.get().expect("a root that ran");
        self.dom
            .in_runtime(|| selection.set(chosen.map(Selected::new)));
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
    }

    /// Undoes each edit of the document and renders. The answer is the number
    /// of edits that it undid, thus a test that ends with it reads the whole
    /// history of the editor.
    fn undo_all(&mut self) -> usize {
        let mut undone = 0;
        while self.undo() {
            undone += 1;
        }
        undone
    }

    /// The message of the banner of the root, or `None` for no banner.
    fn banner(&self) -> Option<String> {
        let banner = self.banner.0.get().expect("a root that ran");
        self.dom.in_runtime(|| banner.peek().clone())
    }

    /// Shows `message` in the banner of the root, as a failed edit of another
    /// panel would, and renders.
    fn show_banner(&mut self, message: &str) {
        let mut banner = self.banner.0.get().expect("a root that ran");
        self.dom.in_runtime(|| banner.set(Some(message.to_owned())));
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note(&edits);
    }

    /// The block of the one clip of a page with no chapter.
    fn clip(&self) -> ElementId {
        let [clip] = self.pointer_targets()[..] else {
            panic!("one clip expected: {:?}", self.pointer_targets());
        };
        clip
    }

    /// Sends the pointer event `name` at `client_x` and `client_y` to `id`,
    /// with `buttons` held and `button` as the button that changed, and gives
    /// back the event.
    fn pointer_at(
        &mut self,
        name: &str,
        id: ElementId,
        (client_x, client_y): (f64, f64),
        buttons: u16,
        button: i16,
    ) -> dioxus::prelude::Event<dyn Any> {
        let data = crate::ui::tests::pointer_data_at(client_x, client_y, buttons, button);
        self.send(name, Box::new(data), id)
    }

    /// Presses the primary button on the block `clip` at `x` and `y`.
    fn press_clip(&mut self, clip: ElementId, x: f64, y: f64) {
        self.pointer_at("pointerdown", clip, (x, y), 1, 0);
    }

    /// Presses the primary button on the block `clip` at `x` and `y` with Alt
    /// held (Option on macOS), as the press of a reorder drag.
    fn alt_press_clip(&mut self, clip: ElementId, x: f64, y: f64) {
        let data = crate::ui::tests::pointer_data_with(x, y, 1, 0, Modifiers::ALT);
        self.send("pointerdown", Box::new(data), clip);
    }

    /// Moves the pointer to `x` and `y` on the view with the primary button
    /// held.
    fn drag_clip_to(&mut self, x: f64, y: f64) {
        let view = self.view();
        self.pointer_at("pointermove", view, (x, y), 1, 0);
    }

    /// Releases the primary button at `x` and `y` on the view.
    fn drop_at(&mut self, x: f64, y: f64) {
        let view = self.view();
        self.pointer_at("pointerup", view, (x, y), 0, 0);
    }

    /// The element and the name of each attribute that the render after the
    /// last event set. A mutation that is not a change of an attribute fails
    /// the test.
    fn changed_attributes(&self) -> Vec<(ElementId, &'static str)> {
        self.last
            .iter()
            .map(|mutation| match mutation {
                Mutation::SetAttribute { name, id, .. } => (*id, *name),
                other => panic!("the render changed more than attributes: {other:?}"),
            })
            .collect()
    }

    /// The page as text.
    fn html(&self) -> String {
        dioxus_ssr::render(&self.dom)
    }
}

/// The style of a clip block that starts at `start` seconds and lasts
/// `length` seconds in the frame of `view`.
fn clip_style(view: View, extent: Extent, start: f64, length: f64) -> String {
    let frame = view.frame(extent);
    let pixels_per_second = frame.pixels_per_second();
    format!(
        "left: {}px; width: {}px;",
        start * pixels_per_second,
        length * pixels_per_second
    )
}

/// The style of the content of a track in the frame of `view`.
fn content_style(view: View, extent: Extent) -> String {
    format!("transform: translateX({}px);", view.frame(extent).x_of(0.0))
}

/// The extent of the fixture in a view of `START_WIDTH` pixels.
fn start_extent() -> Extent {
    Extent::new(LENGTH, START_WIDTH)
}

/// A time in seconds.
fn seconds(value: f64) -> Seconds {
    Seconds::new(value).expect("a valid time")
}

#[test]
fn the_view_shows_a_ruler_a_track_and_a_block_for_the_clip() {
    let page = Page::open(Vec::new()).html();
    for label in ["0:00", "0:05", "0:30", "1:00"] {
        assert!(
            page.contains(&format!(">{label}</span>")),
            "{label} in {page}"
        );
    }
    assert!(page.contains(">Track 1<"), "{page}");
    assert!(page.contains("class=\"timeline-clip\""), "{page}");
    assert!(page.contains("left: 0px; width: 1200px;"), "{page}");
    assert!(page.contains(&format!(">{TITLE}<")), "{page}");
    assert!(page.contains("transform: translateX(0px);"), "{page}");
}

#[test]
fn each_tile_in_the_window_draws_its_density_as_one_path() {
    let page = Page::open(Vec::new()).html();
    // 1,200 pixels of clip are three tiles of up to 512 pixels.
    assert_eq!(page.matches("<svg").count(), 3, "{page}");
    assert_eq!(page.matches("<path").count(), 3, "{page}");
    // At 20 pixels per second, the event at 0.5 seconds is in column 10.
    assert!(page.contains("d=\"M0.5 32v-"), "{page}");
    assert!(page.contains("M10.5 32v-"), "{page}");
}

#[test]
fn only_the_tiles_near_the_window_render() {
    let mut page = Page::open(Vec::new());
    for _ in 0..40 {
        page.key("+", Modifiers::empty());
    }
    let html = page.html();
    // At 1,000 pixels per second the clip has 118 tiles, and the window and
    // its overscan hold four of them.
    assert!(html.contains("width: 60000px;"), "{html}");
    let tiles = html.matches("<svg").count();
    assert!((3..=5).contains(&tiles), "{tiles} tiles in {html}");
}

#[test]
fn the_zoom_buttons_zoom_at_the_center_and_fit_shows_the_whole_project() {
    let mut page = Page::open(Vec::new());
    let [zoom_out, zoom_in, fit] = page.buttons();
    let extent = start_extent();
    let center = START_WIDTH / 2.0;
    let zoomed = View::default().zoom(extent, ZOOM_STEP, center);

    page.click(zoom_in);
    let html = page.html();
    assert!(
        html.contains(&clip_style(zoomed, extent, 0.0, LENGTH)),
        "{html}"
    );
    assert!(html.contains(&content_style(zoomed, extent)), "{html}");

    page.click(zoom_in);
    page.click(zoom_out);
    let html = page.html();
    let back = zoomed
        .zoom(extent, ZOOM_STEP, center)
        .zoom(extent, 1.0 / ZOOM_STEP, center);
    assert!(
        html.contains(&clip_style(back, extent, 0.0, LENGTH)),
        "{html}"
    );

    page.click(fit);
    let html = page.html();
    assert!(html.contains("left: 0px; width: 1200px;"), "{html}");
    assert!(html.contains("transform: translateX(0px);"), "{html}");
}

#[test]
fn the_buttons_have_labels() {
    let page = Page::open(Vec::new()).html();
    for label in ["Zoom out", "Zoom in", "Show the whole timeline"] {
        assert!(
            page.contains(&format!("aria-label=\"{label}\"")),
            "{label} in {page}"
        );
    }
}

#[test]
fn a_wheel_with_command_zooms_at_the_pointer_and_stops_the_default_action() {
    let mut page = Page::open(Vec::new());
    let extent = start_extent();
    for modifier in [Modifiers::CONTROL, Modifiers::META] {
        let event = page.wheel(0.0, -5.0, 300.0, modifier);
        assert!(!event.default_action_enabled(), "{modifier:?}");
    }
    let expected =
        View::default()
            .zoom(extent, (0.3_f64).exp(), 300.0)
            .zoom(extent, (0.3_f64).exp(), 300.0);
    let html = page.html();
    assert!(
        html.contains(&clip_style(expected, extent, 0.0, LENGTH)),
        "{html}"
    );
    assert!(html.contains(&content_style(expected, extent)), "{html}");
}

#[test]
fn a_horizontal_wheel_scrolls_a_zoomed_view() {
    let mut page = Page::open(Vec::new());
    let extent = start_extent();
    page.key("+", Modifiers::empty());
    let event = page.wheel(100.0, 0.0, 300.0, Modifiers::empty());
    assert!(!event.default_action_enabled());
    let expected = View::default()
        .zoom(extent, ZOOM_STEP, START_WIDTH / 2.0)
        .pan(extent, 100.0);
    let html = page.html();
    assert!(html.contains(&content_style(expected, extent)), "{html}");
}

#[test]
fn a_vertical_wheel_with_no_modifier_keeps_its_default_action() {
    let mut page = Page::open(Vec::new());
    let before = page.html();
    let event = page.wheel(0.0, 40.0, 300.0, Modifiers::empty());
    assert!(event.default_action_enabled());
    assert_eq!(page.html(), before);
}

#[test]
fn the_keys_zoom_in_zoom_out_and_show_the_whole_project() {
    let mut page = Page::open(Vec::new());
    let extent = start_extent();
    let center = START_WIDTH / 2.0;
    let event = page.key("+", Modifiers::empty());
    assert!(!event.default_action_enabled());
    page.key("=", Modifiers::empty());
    page.key("-", Modifiers::empty());
    let expected = View::default()
        .zoom(extent, ZOOM_STEP, center)
        .zoom(extent, ZOOM_STEP, center)
        .zoom(extent, 1.0 / ZOOM_STEP, center);
    let html = page.html();
    assert!(
        html.contains(&clip_style(expected, extent, 0.0, LENGTH)),
        "{html}"
    );

    page.key("0", Modifiers::empty());
    assert!(page.html().contains("left: 0px; width: 1200px;"));
}

#[test]
fn a_key_with_command_keeps_the_view_and_its_default_action() {
    let mut page = Page::open(Vec::new());
    let before = page.html();
    for modifier in [Modifiers::CONTROL, Modifiers::META, Modifiers::ALT] {
        let event = page.key("+", modifier);
        assert!(event.default_action_enabled(), "{modifier:?}");
    }
    assert_eq!(page.html(), before);
}

#[test]
fn a_resize_fits_the_whole_project_into_the_new_width() {
    let mut page = Page::open(Vec::new());
    page.resize(600.0);
    let html = page.html();
    assert!(html.contains("left: 0px; width: 600px;"), "{html}");
    // At 10 pixels per second, a label each 5 seconds has no room.
    assert!(html.contains(">0:10</span>"), "{html}");
    assert!(!html.contains(">0:05</span>"), "{html}");
}

/// The edits that put a clip of a recording of `width` x `height` cells
/// after the first clip, on track 1.
fn second_clip(width: u16, height: u16) -> Edit {
    Edit::AddClip {
        clip: crate::types::Clip {
            id: ClipId(2),
            source: Arc::new(recording(width, height)),
            in_point: Seconds::ZERO,
            out_point: seconds(LENGTH),
            timeline_offset: seconds(LENGTH),
            transition: Transition::Cut,
        },
        track: TrackId(1),
    }
}

#[test]
fn a_change_of_the_terminal_size_shows_a_mark_at_the_clip() {
    let page = Page::open(vec![second_clip(120, 40)]).html();
    // Two minutes in 1,200 pixels put the second clip at 600 pixels.
    assert!(
        page.contains("class=\"size-mark\" style=\"left: 600px;\""),
        "{page}"
    );
    assert!(page.contains(">120x40</span>"), "{page}");
    assert!(
        page.contains("The terminal size changes from 80x24 to 120x40 at 1:00.0"),
        "{page}"
    );
    assert!(page.contains("left: 600px; width: 600px;"), "{page}");
}

/// The edit that adds the chapter `label` with the id `id` at `time` seconds.
fn chapter(id: u64, time: f64, label: &str) -> Edit {
    Edit::AddChapter {
        chapter: ChapterMarker {
            id: ChapterId(id),
            time: seconds(time),
            label: label.into(),
        },
    }
}

#[test]
fn a_chapter_shows_a_marker_with_its_label_at_its_time() {
    let page = Page::open(vec![chapter(1, 30.0, "Build")]).html();
    // 20 pixels each second put 30 seconds at 600 pixels.
    assert!(
        page.contains("class=\"chapter-mark\" style=\"left: 600px;\""),
        "{page}"
    );
    assert!(page.contains(">Build</span>"), "{page}");
    assert!(page.contains("Chapter Build at 0:30.0"), "{page}");
}

#[test]
fn a_chapter_after_the_end_of_the_timeline_shows_no_marker() {
    let page = Page::open(vec![chapter(1, 90.0, "Late")]).html();
    assert!(!page.contains("chapter-mark"), "{page}");
}

#[test]
fn a_zoom_moves_the_chapter_marker() {
    let mut page = Page::open(vec![chapter(1, 15.0, "Intro")]);
    page.key("+", Modifiers::empty());
    let x = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent())
        .x_of(15.0);
    let html = page.html();
    assert!(
        html.contains(&format!("class=\"chapter-mark\" style=\"left: {x}px;\"")),
        "{html}"
    );
}

/// The marker of the annotation `text` from `start` for `duration` seconds.
fn annotation_marker(start: f64, duration: f64, text: &str) -> AnnotationMarker {
    AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(start),
        duration: seconds(duration),
        content: AnnotationPreset::CalloutBox.content(text.into()),
    }
}

/// The frame that shows the whole project in `START_WIDTH` pixels: 20 pixels
/// each second.
fn fit_frame() -> Frame {
    View::default().frame(start_extent())
}

/// The row of `marker` in `frame`, on the timeline of the fixture, with no
/// drag.
fn bar_row(marker: &AnnotationMarker, frame: Frame) -> Option<AnnotationRow> {
    let document = Document::open(loaded(), Arc::new(crate::filters::registry()));
    let ends = BarEnds::of(document.expect("a document").editor.project());
    AnnotationRow::of(marker, ends, frame, None)
}

#[test]
fn an_annotation_row_has_the_place_and_the_width_of_its_time_span() {
    let row = bar_row(&annotation_marker(10.0, 5.0, "Build\nmore"), fit_frame())
        .expect("a marker in the window");
    assert_eq!((row.id, row.x, row.width), (AnnotationId(1), 200.0, 100.0));
    assert_eq!(row.label, "Build");
    assert_eq!(row.description, "Annotation Build from 0:10.0 to 0:15.0");
}

#[test]
fn the_label_of_an_annotation_row_is_its_first_line_that_is_not_blank() {
    let marker = annotation_marker(10.0, 5.0, "\n  \n  Build  \nmore");
    let row = bar_row(&marker, fit_frame()).expect("a marker in the window");
    assert_eq!(row.label, "Build");
    assert_eq!(row.description, "Annotation Build from 0:10.0 to 0:15.0");
}

#[test]
fn the_bar_of_a_highlight_shows_its_kind_and_its_place() {
    let arrow = AnnotationMarker {
        content: AnnotationPreset::ArrowPointer.content(String::new()),
        ..annotation_marker(10.0, 5.0, "")
    };
    let row = bar_row(&arrow, fit_frame()).expect("a marker in the window");
    assert_eq!((row.x, row.width), (200.0, 100.0));
    assert_eq!(row.label, "Arrow: points left at row 1, column 2");
    assert_eq!(
        row.description,
        "Annotation Arrow: points left at row 1, column 2 from 0:10.0 to 0:15.0"
    );
}

#[test]
fn an_annotation_row_is_clamped_to_the_window_and_is_at_least_2_pixels_wide() {
    let frame = fit_frame();
    // It ends after the right edge: 1,100 px to 1,200 px.
    let row = bar_row(&annotation_marker(55.0, 10.0, "A"), frame).expect("a row");
    assert_eq!((row.x, row.width), (1100.0, 100.0));
    // A very short annotation.
    let row = bar_row(&annotation_marker(10.0, 0.01, "A"), frame).expect("a row");
    assert_eq!((row.x, row.width), (200.0, 2.0));
    // A zoomed window that starts after 4 s crosses the left edge.
    let zoomed = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent());
    let left = zoomed.time_at(0.0);
    assert!(left > 4.0, "{left}");
    let marker = annotation_marker(left - 4.0, 5.0, "A");
    let row = bar_row(&marker, zoomed).expect("a row");
    assert_eq!(row.x, 0.0);
    assert!(
        (row.width - zoomed.x_of(left + 1.0)).abs() < 1e-6,
        "{}",
        row.width
    );
}

#[test]
fn an_annotation_row_is_none_for_a_marker_outside_the_window() {
    let zoomed = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent());
    let left = zoomed.time_at(0.0);
    let before = annotation_marker(0.0, left - 1.0, "A");
    assert!(bar_row(&before, zoomed).is_none());
    let after = annotation_marker(zoomed.time_at(zoomed.width()) + 1.0, 2.0, "A");
    assert!(bar_row(&after, zoomed).is_none());
}

#[test]
fn an_annotation_shows_a_bar_with_its_description_at_its_time_span() {
    let edit = Edit::AddAnnotation {
        annotation: annotation_marker(10.0, 5.0, "Build"),
    };
    let page = Page::open(vec![edit]).html();
    assert!(
        page.contains("class=\"annotation-mark\" style=\"left: 200px; width: 100px;\""),
        "{page}"
    );
    assert!(page.contains(">Build</span>"), "{page}");
    assert!(
        page.contains("Annotation Build from 0:10.0 to 0:15.0"),
        "{page}"
    );
}

/// The marker of a zoom of level 2 from `start` for `duration` seconds.
fn zoom_marker(start: f64, duration: f64) -> ZoomMarker {
    ZoomMarker {
        id: ZoomId(1),
        start: seconds(start),
        duration: seconds(duration),
        content: ZoomContent {
            level: 2.0,
            region: ZoomRegion {
                first_row: 5,
                last_row: 10,
                first_column: 0,
                last_column: 39,
            },
            transition_duration: seconds(0.5),
        },
    }
}

#[test]
fn a_zoom_row_has_the_place_and_the_width_of_its_time_span() {
    let row = ZoomRow::of(&zoom_marker(10.0, 5.0), fit_frame()).expect("a marker in the window");
    assert_eq!((row.key, row.x, row.width), (1, 200.0, 100.0));
    assert_eq!(row.label, "Zoom 2x");
    assert_eq!(
        row.description,
        "Zoom 2x into rows 5 to 10, columns 0 to 39 from 0:10.0 to 0:15.0"
    );
    // The window cuts the bar, and a short bar stays visible.
    let row = ZoomRow::of(&zoom_marker(55.0, 10.0), fit_frame()).expect("a row");
    assert_eq!((row.x, row.width), (1100.0, 100.0));
    let row = ZoomRow::of(&zoom_marker(10.0, 0.01), fit_frame()).expect("a row");
    assert_eq!((row.x, row.width), (200.0, 2.0));
    assert!(ZoomRow::of(&zoom_marker(61.0, 1.0), fit_frame()).is_none());
}

#[test]
fn a_zoom_shows_a_bar_with_its_description_at_its_time_span() {
    let edit = Edit::AddZoom {
        zoom: zoom_marker(10.0, 5.0),
    };
    let page = Page::open(vec![edit]).html();
    assert!(
        page.contains("class=\"zoom-mark\" style=\"left: 200px; width: 100px;\""),
        "{page}"
    );
    assert!(page.contains(">Zoom 2x</span>"), "{page}");
    assert!(
        page.contains("Zoom 2x into rows 5 to 10, columns 0 to 39 from 0:10.0 to 0:15.0"),
        "{page}"
    );
}

/// The edits that put a clip of `width` x `height` cells at `offset` seconds,
/// on a new track with the id `track`.
fn clip_on_new_track(track: u64, width: u16, height: u16, offset: f64) -> [Edit; 2] {
    [
        Edit::AddTrack { id: TrackId(track) },
        Edit::AddClip {
            clip: crate::types::Clip {
                id: ClipId(track),
                source: Arc::new(recording(width, height)),
                in_point: Seconds::ZERO,
                out_point: seconds(LENGTH),
                timeline_offset: seconds(offset),
                transition: Transition::Cut,
            },
            track: TrackId(track),
        },
    ]
}

#[test]
fn two_size_changes_show_two_marks_after_a_new_render() {
    // The clip of 100x30 plays from 1:00.0 until the clip of 120x40 starts at
    // 1:30.0. Two clips that start at one time do not both play, so they do
    // not both get a mark.
    let edits = [
        clip_on_new_track(2, 100, 30, LENGTH),
        clip_on_new_track(3, 120, 40, LENGTH * 1.5),
    ]
    .concat();
    let mut page = Page::open(edits);
    // The project ends at 2:30.0. The zoom keeps the window from 0:12.5 to
    // 2:17.5, which holds both marks, and the marks render again.
    page.key("+", Modifiers::empty());
    let html = page.html();
    assert_eq!(html.matches("class=\"size-mark\"").count(), 2, "{html}");
    assert!(html.contains(">100x30</span>"), "{html}");
    assert!(html.contains(">120x40</span>"), "{html}");
}

#[test]
fn the_ruler_of_a_very_long_project_renders_again_with_no_panic() {
    // Near 1.6e14 seconds, an `f64` holds a time only to 1/32 of a second,
    // so two ticks 1/50 of a second apart can get one place.
    let length = 1.6e14;
    let mut long = recording(80, 24);
    long.duration = length;
    let edits = vec![
        Edit::AddTrack { id: TrackId(2) },
        Edit::AddClip {
            clip: crate::types::Clip {
                id: ClipId(2),
                source: Arc::new(long),
                in_point: Seconds::ZERO,
                out_point: seconds(length),
                timeline_offset: Seconds::ZERO,
                transition: Transition::Cut,
            },
            track: TrackId(2),
        },
    ];
    let mut page = Page::open(edits);
    for _ in 0..200 {
        page.key("+", Modifiers::empty());
    }
    page.wheel(1e18, 0.0, 0.0, Modifiers::empty());
    page.key("-", Modifiers::empty());
    page.key("+", Modifiers::empty());
    assert!(page.html().contains("timeline-tick"));
}

#[test]
fn clips_of_one_size_show_no_mark() {
    let page = Page::open(vec![second_clip(80, 24)]).html();
    assert!(!page.contains("size-mark"), "{page}");
}

#[test]
fn a_second_track_shows_its_own_row_and_clip() {
    let clip = crate::types::Clip {
        id: ClipId(2),
        source: Arc::new(recording(80, 24)),
        in_point: seconds(10.0),
        out_point: seconds(40.0),
        timeline_offset: seconds(15.0),
        transition: Transition::Cut,
    };
    let page = Page::open(vec![
        Edit::AddTrack { id: TrackId(2) },
        Edit::AddClip {
            clip,
            track: TrackId(2),
        },
    ])
    .html();
    assert_eq!(
        page.matches("class=\"timeline-track\"").count(),
        2,
        "{page}"
    );
    assert!(page.contains(">Track 2<"), "{page}");
    assert!(page.contains("left: 300px; width: 600px;"), "{page}");
}

#[test]
fn the_clip_shows_its_range_when_the_pointer_is_on_it() {
    let trim = Edit::TrimClip {
        id: ClipId(1),
        in_point: seconds(5.0),
        out_point: seconds(LENGTH),
    };
    let page = Page::open(vec![trim]).html();
    assert!(
        page.contains("title=\"Demo: 0m 5.0s to 1m 0.0s of the recording\""),
        "{page}"
    );
}

/// The start of the tag of the label of a clip whose label is `left` pixels
/// from the start of the block.
fn label_tag(left: f64) -> String {
    format!("class=\"timeline-clip-label\" style=\"left: {left}px;\"")
}

#[test]
fn the_view_takes_the_focus_and_the_label_of_a_clip_stays_in_the_window() {
    let mut page = Page::open(Vec::new());
    let html = page.html();
    assert!(
        html.contains("class=\"timeline-view\" tabindex=\"0\""),
        "{html}"
    );
    assert!(html.contains(&label_tag(0.0)), "{html}");

    let extent = start_extent();
    page.key("+", Modifiers::empty());
    page.wheel(100.0, 0.0, 300.0, Modifiers::empty());
    let view = View::default().zoom(extent, ZOOM_STEP, START_WIDTH / 2.0);
    let start = view.pan(extent, 100.0).frame(extent).x_of(0.0);
    assert!(start < 0.0, "the clip starts left of the window: {start}");
    let html = page.html();
    assert!(html.contains(&label_tag(-start)), "{html}");
}

#[test]
fn a_scroll_renders_no_tile_again() {
    let extent = start_extent();
    let mut page = Page::open(Vec::new());
    page.key("+", Modifiers::empty());
    let before = TILE_RENDERS.with(std::cell::Cell::get);
    assert!(before > 0, "the tiles rendered");

    page.wheel(10.0, 0.0, 300.0, Modifiers::empty());

    let view = View::default()
        .zoom(extent, ZOOM_STEP, START_WIDTH / 2.0)
        .pan(extent, 10.0);
    let html = page.html();
    assert!(html.contains(&content_style(view, extent)), "{html}");
    assert_eq!(html.matches("<svg").count(), 3, "{html}");
    assert_eq!(TILE_RENDERS.with(std::cell::Cell::get), before);
}

/// The tag of the playhead at `x` pixels in the window.
fn playhead_tag(x: f64) -> String {
    format!("class=\"timeline-playhead\" style=\"transform: translateX({x}px);\"")
}

/// The edit that plays the first ten seconds at a speed of 2.
fn twice_as_fast() -> Edit {
    first_ten_seconds_at(2.0)
}

/// The edit that plays the first ten seconds at `speed`.
fn first_ten_seconds_at(speed: f64) -> Edit {
    use crate::filters::time_dilation::{applied, Speed};
    Edit::AddFilter {
        index: 0,
        filter: applied(
            FilterRegion::Range {
                start: seconds(0.0),
                end: seconds(10.0),
            },
            Speed::new(speed).expect("a valid speed"),
        ),
    }
}

/// Asserts that two times are the same within the rounding of the maps.
fn assert_time(got: f64, expected: f64) {
    assert!(
        (got - expected).abs() < 1e-9,
        "expected {expected}, got {got}"
    );
}

#[test]
fn the_playhead_shows_at_its_time_on_the_timeline() {
    let mut page = Page::open(Vec::new());
    assert!(page.html().contains(&playhead_tag(0.0)), "{}", page.html());

    page.seek_rendered(10.0);

    // The fixture of 60 s fills 1,200 px, 20 px for each second.
    let html = page.html();
    assert!(html.contains(&playhead_tag(200.0)), "{html}");
    assert!(html.contains("aria-label=\"Playhead\""), "{html}");
}

#[test]
fn the_playhead_shows_at_its_project_time_when_a_filter_changes_time() {
    let mut page = Page::open(vec![twice_as_fast()]);

    page.seek_rendered(2.5);

    // A speed of 2 renders 5 s of the timeline at 2.5 s.
    assert_time(page.project_time(), 5.0);
    let html = page.html();
    assert!(html.contains(&playhead_tag(100.0)), "{html}");
}

#[test]
fn a_pointer_down_on_the_timeline_seeks_the_time_under_it() {
    let mut page = Page::open(vec![twice_as_fast()]);
    let view = page.view();

    page.press_at(view, 300.0);

    assert_time(page.project_time(), 15.0);
    // The first ten seconds play in five, so 15 s of the timeline is 10 s
    // of the render.
    assert_time(page.rendered_time(), 10.0);
    assert!(
        page.html().contains(&playhead_tag(300.0)),
        "{}",
        page.html()
    );
}

#[test]
fn a_pointer_down_on_a_clip_leaves_the_playhead() {
    let mut page = Page::open(Vec::new());
    let [clip] = page.pointer_targets()[..] else {
        panic!("one clip expected: {:?}", page.pointer_targets());
    };

    page.press_at(clip, 300.0);

    assert_time(page.project_time(), 0.0);
}

#[test]
fn a_drag_scrubs_the_playhead_and_a_release_ends_the_scrub() {
    let mut page = Page::open(Vec::new());
    let view = page.view();

    page.press_at(view, 100.0);
    assert_time(page.project_time(), 5.0);
    page.drag_to(300.0);
    assert_time(page.project_time(), 15.0);
    page.release_at(300.0);
    page.drag_to(500.0);

    assert_time(page.project_time(), 15.0);
}

#[test]
fn a_move_with_no_held_button_ends_the_scrub() {
    let mut page = Page::open(Vec::new());
    let view = page.view();

    page.press_at(view, 100.0);
    page.hover_at(400.0);
    page.drag_to(500.0);

    assert_time(page.project_time(), 5.0);
}

#[test]
fn a_move_with_no_pointer_down_does_nothing() {
    let mut page = Page::open(Vec::new());

    page.drag_to(300.0);

    assert_time(page.project_time(), 0.0);
}

#[test]
fn a_scrub_past_an_edge_of_the_window_holds_the_playhead_at_the_edge() {
    let mut page = Page::open(Vec::new());
    let view = page.view();

    page.press_at(view, 100.0);
    page.drag_to(5000.0);
    assert_time(page.project_time(), 60.0);
    page.drag_to(-300.0);

    assert_time(page.project_time(), 0.0);
}

#[test]
fn a_pointer_down_pauses_playback() {
    let mut page = Page::open(Vec::new());
    page.set_rate(Rate::FORWARD);
    let view = page.view();

    page.press_at(view, 100.0);

    assert_eq!(page.rate(), Rate::PAUSED);
}

#[test]
fn a_press_of_another_button_does_not_seek() {
    let mut page = Page::open(Vec::new());
    let view = page.view();

    page.pointer_with("pointerdown", view, 300.0, 2, 2);
    page.drag_to(400.0);

    assert_time(page.project_time(), 0.0);
}

#[test]
fn a_press_on_the_label_of_a_chapter_seeks_the_chapter() {
    let mut page = Page::open(vec![chapter(1, 12.0, "Setup")]);
    let [label, _] = page.pointer_targets()[..] else {
        panic!(
            "a clip and a chapter label expected: {:?}",
            page.pointer_targets()
        );
    };

    page.press_at(label, 260.0);

    assert_time(page.project_time(), 12.0);
}

#[test]
fn a_press_on_the_label_of_a_chapter_pauses_playback() {
    let mut page = Page::open(vec![chapter(1, 12.0, "Setup")]);
    page.set_rate(Rate::FORWARD);
    let [label, _] = page.pointer_targets()[..] else {
        panic!(
            "a clip and a chapter label expected: {:?}",
            page.pointer_targets()
        );
    };

    page.press_at(label, 260.0);

    // The label stops the press before the view gets it, so the pause of the
    // view does not run.
    assert_eq!(page.rate(), Rate::PAUSED);
    assert_time(page.project_time(), 12.0);
}

#[test]
fn a_press_on_the_label_of_a_chapter_seeks_its_time_through_the_time_map() {
    let mut page = Page::open(vec![twice_as_fast(), chapter(1, 12.0, "Setup")]);
    let [label, _] = page.pointer_targets()[..] else {
        panic!(
            "a clip and a chapter label expected: {:?}",
            page.pointer_targets()
        );
    };

    page.press_at(label, 260.0);

    // A speed of 2 renders the first 10 s of the timeline in 5 s, so 12 s of
    // the timeline is at 7 s of the render.
    assert_time(page.project_time(), 12.0);
    assert_time(page.rendered_time(), 7.0);
}

/// The edits that put a clip of 20 s at 10 s on a second track. Its start
/// ends the clip of the first track, so the render ends at 30 s, but the
/// timeline still ends at `LENGTH`.
fn a_short_clip_at_10_s() -> [Edit; 2] {
    [
        Edit::AddTrack { id: TrackId(2) },
        Edit::AddClip {
            clip: crate::types::Clip {
                id: ClipId(2),
                source: Arc::new(recording(80, 24)),
                in_point: Seconds::ZERO,
                out_point: seconds(20.0),
                timeline_offset: seconds(10.0),
                transition: Transition::Cut,
            },
            track: TrackId(2),
        },
    ]
}

#[test]
fn a_press_on_the_label_of_a_chapter_after_the_end_of_the_render_leaves_the_playhead() {
    let edits = [
        a_short_clip_at_10_s().as_slice(),
        &[chapter(1, 45.0, "Late")],
    ]
    .concat();
    let mut page = Page::open(edits);
    assert_eq!(page.rendered_end(), Some(30.0));
    page.seek_rendered(5.0);
    page.set_rate(Rate::FORWARD);
    let [label, _, _] = page.pointer_targets()[..] else {
        panic!(
            "a chapter label and two clips expected: {:?}",
            page.pointer_targets()
        );
    };

    // The marker at 45 s shows on the timeline of 60 s, at 900 px.
    page.press_at(label, 910.0);

    assert_time(page.project_time(), 5.0);
    assert_time(page.rendered_time(), 5.0);
    assert_eq!(page.rate(), Rate::FORWARD);
}

#[test]
fn a_press_on_the_label_of_a_chapter_seeks_the_chapter_when_the_project_does_not_render() {
    // A speed this low gives a length that is not finite, thus the project
    // does not render, but the timeline still shows its chapters.
    let mut page = Page::open(vec![
        first_ten_seconds_at(1e-320),
        chapter(1, 12.0, "Setup"),
    ]);
    assert_eq!(page.rendered_end(), None);
    let [label, _] = page.pointer_targets()[..] else {
        panic!(
            "a chapter label and a clip expected: {:?}",
            page.pointer_targets()
        );
    };

    page.press_at(label, 250.0);

    // No render drops the chapter, so the press seeks it, as a press on the
    // ruler does.
    assert_time(page.project_time(), 12.0);
}

/// The time of one frame of the preview, in seconds.
fn frame_time() -> f64 {
    1.0 / f64::from(crate::preview::playback::FRAMES_PER_SECOND)
}

/// Asserts that a press of the key took its default action away.
fn assert_prevented(event: &dioxus::prelude::Event<dyn Any>) {
    assert!(
        !event.default_action_enabled(),
        "the key kept its default action"
    );
}

#[test]
fn space_plays_and_pauses() {
    let mut page = Page::open(Vec::new());

    assert_prevented(&page.key(" ", Modifiers::empty()));
    assert_eq!(page.rate(), Rate::FORWARD);
    assert_prevented(&page.key(" ", Modifiers::empty()));
    assert_eq!(page.rate(), Rate::PAUSED);
}

#[test]
fn space_at_the_end_plays_from_the_start() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(60.0);

    page.key(" ", Modifiers::empty());

    assert_time(page.rendered_time(), 0.0);
    assert_eq!(page.rate(), Rate::FORWARD);
}

#[test]
fn l_plays_forward_and_a_second_l_plays_faster() {
    let mut page = Page::open(Vec::new());

    assert_prevented(&page.key("l", Modifiers::empty()));
    assert_eq!(page.rate(), Rate::FORWARD);
    page.key("l", Modifiers::empty());

    assert_eq!(page.rate(), Rate::FORWARD.forward());
}

#[test]
fn j_plays_back_and_a_second_j_plays_back_faster() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(30.0);

    assert_prevented(&page.key("j", Modifiers::empty()));
    assert_eq!(page.rate(), Rate::REVERSE);
    page.key("j", Modifiers::empty());

    assert_eq!(page.rate(), Rate::REVERSE.reverse());
    assert_time(page.rendered_time(), 30.0);
}

#[test]
fn k_pauses() {
    let mut page = Page::open(Vec::new());
    page.key("l", Modifiers::empty());

    assert_prevented(&page.key("k", Modifiers::empty()));

    assert_eq!(page.rate(), Rate::PAUSED);
}

#[test]
fn a_held_l_does_not_play_faster_at_each_repeat() {
    let mut page = Page::open(Vec::new());
    page.key("l", Modifiers::empty());

    let repeat = page.press_key(Key::Character("l".into()), Modifiers::empty(), true);

    assert_prevented(&repeat);
    assert_eq!(page.rate(), Rate::FORWARD);
    // A held space does not pause and play in turn either.
    page.press_key(Key::Character(" ".into()), Modifiers::empty(), true);
    assert_eq!(page.rate(), Rate::FORWARD);
}

#[test]
fn the_arrows_pause_and_step_one_frame() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(1.0);
    page.set_rate(Rate::FORWARD);

    assert_prevented(&page.press_key(Key::ArrowRight, Modifiers::empty(), false));
    assert_eq!(page.rate(), Rate::PAUSED);
    assert_time(page.rendered_time(), 1.0 + frame_time());
    page.press_key(Key::ArrowLeft, Modifiers::empty(), false);
    assert_time(page.rendered_time(), 1.0);
    // A held arrow steps at each repeat.
    page.press_key(Key::ArrowLeft, Modifiers::empty(), true);
    assert_time(page.rendered_time(), 1.0 - frame_time());
}

#[test]
fn a_and_e_go_to_the_start_and_the_end_of_the_render() {
    let mut page = Page::open(vec![twice_as_fast()]);
    page.seek_rendered(20.0);

    assert_prevented(&page.key("e", Modifiers::empty()));
    // The speed of 2 makes the render of 60 s last 55 s.
    assert_time(page.rendered_time(), 55.0);
    assert_time(page.project_time(), 60.0);
    assert_prevented(&page.key("a", Modifiers::empty()));
    assert_time(page.rendered_time(), 0.0);
    assert_time(page.project_time(), 0.0);
}

/// The number of presses of `+` that make the window of `zoomed_page`.
const ZOOMS: usize = 10;

/// A page whose window shows the middle of the project after `ZOOMS` steps
/// of zoom, so a playhead at either end of the project is outside it.
fn zoomed_page() -> Page {
    let mut page = Page::open(Vec::new());
    for _ in 0..ZOOMS {
        page.key("+", Modifiers::empty());
    }
    page
}

/// The tag of the playhead at `project` seconds, after the window of
/// `zoomed_page` moves to show it.
fn revealed_playhead_tag(project: f64) -> String {
    let view = (0..ZOOMS).fold(View::default(), |view, _| {
        view.zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
    });
    let frame = view.follow(start_extent(), project).frame(start_extent());
    playhead_tag(frame.x_of(project))
}

/// Asserts that the page shows no playhead, thus that the playhead is outside
/// the window.
fn assert_no_playhead(page: &Page) {
    let html = page.html();
    assert!(!html.contains("class=\"timeline-playhead\""), "{html}");
}

#[test]
fn a_jump_in_a_zoomed_view_moves_the_window_to_the_playhead() {
    let mut page = zoomed_page();
    assert_no_playhead(&page);

    page.key("e", Modifiers::empty());

    // The window ends at the end of the project, so the playhead is at its
    // right edge.
    let html = page.html();
    assert!(html.contains(&playhead_tag(START_WIDTH)), "{html}");
}

#[test]
fn a_in_a_zoomed_view_moves_the_window_to_the_playhead() {
    let mut page = zoomed_page();
    page.seek_rendered(LENGTH);
    assert_no_playhead(&page);

    page.key("a", Modifiers::empty());

    // The window starts at the start of the project, so the playhead is at
    // its left edge.
    let html = page.html();
    assert!(html.contains(&playhead_tag(0.0)), "{html}");
}

#[test]
fn the_right_arrow_in_a_zoomed_view_moves_the_window_to_the_playhead() {
    let mut page = zoomed_page();
    assert_no_playhead(&page);

    page.press_key(Key::ArrowRight, Modifiers::empty(), false);

    let html = page.html();
    assert!(
        html.contains(&revealed_playhead_tag(page.project_time())),
        "{html}"
    );
}

#[test]
fn the_left_arrow_in_a_zoomed_view_moves_the_window_to_the_playhead() {
    let mut page = zoomed_page();
    page.seek_rendered(LENGTH);
    assert_no_playhead(&page);

    page.press_key(Key::ArrowLeft, Modifiers::empty(), false);

    let html = page.html();
    assert!(
        html.contains(&revealed_playhead_tag(page.project_time())),
        "{html}"
    );
}

#[test]
fn the_play_keys_with_command_do_nothing() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(10.0);
    for modifier in [Modifiers::META, Modifiers::CONTROL, Modifiers::ALT] {
        for text in [" ", "j", "k", "l", "a", "e"] {
            let event = page.key(text, modifier);
            assert!(event.default_action_enabled(), "{text} with {modifier:?}");
        }
        for key in [Key::ArrowLeft, Key::ArrowRight] {
            page.press_key(key, modifier, false);
        }
    }

    assert_eq!(page.rate(), Rate::PAUSED);
    assert_time(page.rendered_time(), 10.0);
}

/// The start of the first clip of `project` on the timeline, in seconds.
fn first_clip_start(project: &EditProject) -> f64 {
    project.clips.first().expect("a clip").timeline_offset.get()
}

/// The place of the press on the clip in the drag tests: 15 s into the clip,
/// on the first track.
const GRAB: (f64, f64) = (300.0, 20.0);

#[test]
fn a_press_on_a_clip_and_a_move_of_less_than_4_px_is_a_click_that_moves_nothing() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();

    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0 + 3.0, GRAB.1);
    page.drop_at(GRAB.0 + 3.0, GRAB.1);

    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

#[test]
fn a_drag_of_a_clip_changes_only_the_style_of_its_block() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    page.press_clip(clip, GRAB.0, GRAB.1);
    let tiles = TILE_RENDERS.with(Cell::get);

    page.drag_clip_to(GRAB.0 + 100.0, GRAB.1);

    let changed = page.changed_attributes();
    assert!(changed.contains(&(clip, "style")), "{changed:?}");
    assert!(changed.iter().all(|(id, _)| *id == clip), "{changed:?}");
    assert_eq!(TILE_RENDERS.with(Cell::get), tiles);
    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
    let html = page.html();
    assert!(html.contains("transform: translate(100px, 0px);"), "{html}");
}

#[test]
fn a_drop_moves_the_clip_with_one_edit_and_one_undo_puts_it_back() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    page.show_banner("An earlier edit failed");

    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0 + 100.0, GRAB.1);
    page.drop_at(GRAB.0 + 100.0, GRAB.1);

    // 100 px at 20 px each second.
    assert_time(first_clip_start(&page.project()), 5.0);
    assert_eq!(
        page.banner(),
        None,
        "an edit that applies clears the banner"
    );
    let html = page.html();
    assert!(!html.contains("translate("), "{html}");
    assert!(page.undo());
    assert_eq!(page.project(), before);
    assert!(!page.can_undo(), "the drop was more than one edit");
}

#[test]
fn escape_during_a_drag_cancels_it_and_the_project_does_not_change() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0 + 100.0, GRAB.1);

    let event = page.press_key(Key::Escape, Modifiers::empty(), false);

    assert_prevented(&event);
    let html = page.html();
    assert!(!html.contains("translate("), "{html}");
    page.drag_clip_to(GRAB.0 + 200.0, GRAB.1);
    page.drop_at(GRAB.0 + 200.0, GRAB.1);
    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

#[test]
fn a_drag_onto_another_track_moves_the_clip_to_that_track() {
    let mut page = Page::open(vec![Edit::AddTrack { id: TrackId(2) }]);
    let clip = page.clip();
    let below = GRAB.1 + TRACK_HEIGHT;

    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0, below);
    let html = page.html();
    assert!(
        html.contains(&format!("transform: translate(0px, {TRACK_HEIGHT}px);")),
        "{html}"
    );
    page.drop_at(GRAB.0, below);

    let project = page.project();
    let tracks: Vec<Vec<ClipId>> = project
        .timeline
        .iter()
        .map(|track| track.clips.clone())
        .collect();
    assert_eq!(tracks, vec![Vec::new(), vec![ClipId(1)]]);
    assert_time(first_clip_start(&project), 0.0);
}

#[test]
fn a_dropped_clip_snaps_to_the_playhead() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(20.0);
    let clip = page.clip();

    page.press_clip(clip, GRAB.0, GRAB.1);
    // A move of 395 px puts the start at 19.75 s, 5 px before the playhead.
    page.drag_clip_to(GRAB.0 + 395.0, GRAB.1);
    page.drop_at(GRAB.0 + 395.0, GRAB.1);

    assert_time(first_clip_start(&page.project()), 20.0);
}

#[test]
fn a_move_with_no_held_button_cancels_the_drag() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    let view = page.view();
    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0 + 100.0, GRAB.1);

    page.pointer_at("pointermove", view, (GRAB.0 + 150.0, GRAB.1), 0, 0);
    page.drop_at(GRAB.0 + 150.0, GRAB.1);

    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

#[test]
fn a_cancel_of_the_pointer_cancels_the_drag() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    let view = page.view();
    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0 + 100.0, GRAB.1);

    page.pointer_at("pointercancel", view, (GRAB.0 + 100.0, GRAB.1), 0, 0);
    page.drop_at(GRAB.0 + 100.0, GRAB.1);

    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

#[test]
fn a_press_of_another_button_on_a_clip_starts_no_drag() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    let view = page.view();

    page.pointer_at("pointerdown", clip, GRAB, 2, 2);
    page.pointer_at("pointermove", view, (GRAB.0 + 100.0, GRAB.1), 2, 0);
    page.pointer_at("pointerup", view, (GRAB.0 + 100.0, GRAB.1), 0, 2);

    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

#[test]
fn a_drop_that_the_engine_refuses_shows_why_and_changes_nothing() {
    // A speed this low gives a length that is not finite, thus the project
    // does not render, and the engine refuses each edit.
    let mut page = Page::open(vec![first_ten_seconds_at(1e-320)]);
    let before = page.project();
    let clip = page.clip();

    page.press_clip(clip, GRAB.0, GRAB.1);
    page.drag_clip_to(GRAB.0 + 100.0, GRAB.1);
    page.drop_at(GRAB.0 + 100.0, GRAB.1);

    assert_eq!(page.project(), before);
    let message = page.banner().expect("a banner");
    let prefix = format!("{}: ", crate::ui::clips::MOVE_FAILED_PREFIX);
    assert!(message.starts_with(&prefix), "{message}");
}

#[test]
fn the_add_track_button_adds_an_empty_track_as_one_edit() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    page.show_banner("An earlier edit failed");

    page.click(page.add_track_button());

    let project = page.project();
    let tracks: Vec<(TrackId, Vec<ClipId>)> = project
        .timeline
        .iter()
        .map(|track| (track.id, track.clips.clone()))
        .collect();
    assert_eq!(
        tracks,
        vec![(TrackId(1), vec![ClipId(1)]), (TrackId(2), Vec::new())]
    );
    let html = page.html();
    assert!(html.contains(">Track 2<"), "{html}");
    assert_eq!(
        page.banner(),
        None,
        "an edit that applies clears the banner"
    );
    assert!(page.undo());
    assert_eq!(page.project(), before);
}

#[test]
fn an_add_track_that_the_engine_refuses_shows_why() {
    // A speed this low gives a length that is not finite, thus the project
    // does not render, and the engine refuses each edit.
    let mut page = Page::open(vec![first_ten_seconds_at(1e-320)]);
    let before = page.project();

    page.click(page.add_track_button());

    assert_eq!(page.project(), before);
    let message = page.banner().expect("a banner");
    let prefix = format!("{ADD_TRACK_FAILED_PREFIX}: ");
    assert!(message.starts_with(&prefix), "{message}");
}

/// The message of an earlier failed edit, which a click that does nothing
/// leaves in the banner.
const EARLIER_FAILURE: &str = "An earlier edit failed";

/// The source range and the start on the timeline of each clip of `project`,
/// in the order of its clips.
fn clip_ranges(project: &EditProject) -> Vec<(ClipId, f64, f64, f64)> {
    project
        .clips
        .iter()
        .map(|clip| {
            (
                clip.id,
                clip.in_point.get(),
                clip.out_point.get(),
                clip.timeline_offset.get(),
            )
        })
        .collect()
}

/// The id and the clips of each track of `project`, in the order of the
/// timeline.
fn track_clips(project: &EditProject) -> Vec<(TrackId, Vec<ClipId>)> {
    project
        .timeline
        .iter()
        .map(|track| (track.id, track.clips.clone()))
        .collect()
}

#[test]
fn the_cut_button_cuts_the_clip_under_the_playhead_as_one_edit() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    page.seek_rendered(20.0);
    page.show_banner(EARLIER_FAILURE);

    page.click(page.cut_button());

    let project = page.project();
    assert_eq!(
        clip_ranges(&project),
        vec![(ClipId(1), 0.0, 20.0, 0.0), (ClipId(2), 20.0, LENGTH, 20.0)]
    );
    assert_eq!(
        track_clips(&project),
        vec![(TrackId(1), vec![ClipId(1), ClipId(2)])]
    );
    let html = page.html();
    assert_eq!(
        html.matches(&format!("class=\"{CLIP_CLASS}\"")).count(),
        2,
        "{html}"
    );
    assert_eq!(page.banner(), None, "a cut that applies clears the banner");
    assert!(page.undo());
    assert_eq!(page.project(), before, "one undo puts the clip back");
}

#[test]
fn the_cut_button_cuts_each_clip_under_the_playhead_on_each_track() {
    // Clip 2 on track 2 plays from 10 s to 70 s, so both clips are under 30 s.
    let mut page = Page::open(clip_on_new_track(2, 80, 24, 10.0).to_vec());
    let before = page.project();
    page.seek_rendered(30.0);

    page.click(page.cut_button());

    let project = page.project();
    assert_eq!(
        track_clips(&project),
        vec![
            (TrackId(1), vec![ClipId(1), ClipId(3)]),
            (TrackId(2), vec![ClipId(2), ClipId(4)]),
        ]
    );
    assert_eq!(
        clip_ranges(&project),
        vec![
            (ClipId(1), 0.0, 30.0, 0.0),
            (ClipId(3), 30.0, LENGTH, 30.0),
            (ClipId(2), 0.0, 20.0, 10.0),
            (ClipId(4), 20.0, LENGTH, 30.0),
        ]
    );
    assert!(page.undo());
    assert_eq!(page.project(), before, "one undo puts both clips back");
}

/// A page of the document whose editor applied `edits`, after a click of the
/// Cut button with the playhead at `at`, where no clip is under the playhead.
/// It asserts that the click changed no project, and that the banner still
/// shows the message of an earlier failed edit.
fn cut_with_no_clip_under(edits: Vec<Edit>, at: f64) -> Page {
    let mut page = Page::open(edits);
    let before = page.project();
    page.seek_rendered(at);
    assert_time(page.project_time(), at);
    page.show_banner(EARLIER_FAILURE);

    page.click(page.cut_button());

    assert_eq!(page.project(), before, "a cut at {at} s");
    assert_eq!(
        page.banner().as_deref(),
        Some(EARLIER_FAILURE),
        "a cut at {at} s shows no error"
    );
    page
}

#[test]
fn the_cut_button_at_an_edge_of_the_clip_does_nothing() {
    for at in [0.0, LENGTH] {
        let page = cut_with_no_clip_under(Vec::new(), at);
        assert!(!page.can_undo(), "a cut at {at} s adds no undo step");
    }
}

#[test]
fn the_cut_button_in_a_gap_between_clips_does_nothing() {
    // The clip of track 1 ends at 60 s, and the clip of track 2 starts at 70 s.
    let mut page = cut_with_no_clip_under(clip_on_new_track(2, 80, 24, 70.0).to_vec(), 65.0);

    // The last undo step is still the edit that added the clip of track 2.
    assert!(page.undo());
    assert_eq!(
        track_clips(&page.project()),
        vec![(TrackId(1), vec![ClipId(1)]), (TrackId(2), Vec::new())]
    );
}

/// The class of the insertion mark of a reorder drag, as the style sheet
/// names it.
const INSERTION_CLASS: &str = "timeline-insertion-mark";

/// The edits that add a clip of `length` seconds at `offset` seconds, with
/// the id 3, on track 1.
fn third_clip(offset: f64, length: f64) -> Edit {
    Edit::AddClip {
        clip: crate::types::Clip {
            id: ClipId(3),
            source: Arc::new(recording(80, 24)),
            in_point: Seconds::ZERO,
            out_point: seconds(length),
            timeline_offset: seconds(offset),
            transition: Transition::Cut,
        },
        track: TrackId(1),
    }
}

/// The edits of the reorder tests: three clips on track 1. Clip 1 is 0 s to
/// 60 s, clip 2 is 60 s to 120 s, and clip 3 is 120 s to 150 s. The project
/// lasts 150 s, thus the view shows 1200 / 150 = 8 px each second: clip 1 is
/// 0 px to 480 px, clip 2 is 480 px to 960 px, and clip 3 is 960 px to
/// 1200 px. The middles are at 30 s, 90 s, and 135 s.
fn three_clips() -> Vec<Edit> {
    vec![second_clip(80, 24), third_clip(120.0, 30.0)]
}

/// The number of edits that `three_clips` applies before a test starts.
const THREE_CLIPS_EDITS: usize = 2;

/// The pixels of each second of the view of `three_clips`.
const THREE_CLIPS_SCALE: f64 = 8.0;

/// The blocks of the three clips of `three_clips`, in the order of their ids.
fn three_blocks(page: &Page) -> [ElementId; 3] {
    let [first, second, third] = page.pointer_targets()[..] else {
        panic!("three clips expected: {:?}", page.pointer_targets());
    };
    [first, second, third]
}

/// The ids of the clips of the first track, in the play order.
fn track_order(project: &EditProject) -> Vec<ClipId> {
    project.timeline.first().expect("a track").clips.to_vec()
}

/// The start of the clip `id` of `project`, in seconds.
fn start_of(project: &EditProject, id: u64) -> f64 {
    project
        .clips
        .iter()
        .find(|clip| clip.id == ClipId(id))
        .expect("a clip")
        .timeline_offset
        .get()
}

/// The tag of the insertion mark at `left` pixels of the content of a track.
fn insertion_tag(left: f64) -> String {
    format!("class=\"{INSERTION_CLASS}\" style=\"left: {left}px;\"")
}

/// The place of the press on clip 1 in the reorder tests: 12.5 s into the
/// clip, on the first track.
const REORDER_GRAB: (f64, f64) = (100.0, 20.0);

#[test]
fn an_alt_drag_past_the_middle_of_a_neighbor_shows_an_insertion_mark_at_the_new_place() {
    let mut page = Page::open(three_clips());
    let before = page.project();
    let [clip, _, _] = three_blocks(&page);
    page.alt_press_clip(clip, REORDER_GRAB.0, REORDER_GRAB.1);
    let tiles = TILE_RENDERS.with(Cell::get);

    // A move of 300 px is 37.5 s, so clip 1 ends at 97.5 s. That is past the
    // middle of clip 2 (90 s) and before the middle of clip 3 (135 s). Clip 1
    // goes before clip 3, and the mark is at its start: 120 s, 960 px.
    page.drag_clip_to(REORDER_GRAB.0 + 300.0, REORDER_GRAB.1);
    let html = page.html();
    assert!(
        html.contains(&insertion_tag(120.0 * THREE_CLIPS_SCALE)),
        "{html}"
    );
    assert!(html.contains("transform: translate(300px, 0px);"), "{html}");
    assert_eq!(page.project(), before);

    // A move of 700 px is 87.5 s, so clip 1 ends at 147.5 s, past the middle
    // of clip 3. The mark is at the end of clip 3: 150 s, 1200 px. Only the
    // style of the block and the style of the mark change.
    page.drag_clip_to(REORDER_GRAB.0 + 700.0, REORDER_GRAB.1);
    let html = page.html();
    assert!(
        html.contains(&insertion_tag(150.0 * THREE_CLIPS_SCALE)),
        "{html}"
    );
    let changed = page.changed_attributes();
    assert!(changed.contains(&(clip, "style")), "{changed:?}");
    let others: Vec<_> = changed.iter().filter(|(id, _)| *id != clip).collect();
    assert!(
        matches!(others[..], [(_, "style")]),
        "only the mark changes besides the block: {changed:?}"
    );
    assert_eq!(TILE_RENDERS.with(Cell::get), tiles);
    assert_eq!(page.project(), before);
    assert_eq!(
        page.undo_all(),
        THREE_CLIPS_EDITS,
        "the drag applied an edit"
    );
}

#[test]
fn an_alt_drop_reorders_the_track_back_to_back_with_one_edit_and_one_undo_puts_it_back() {
    let mut page = Page::open(three_clips());
    let before = page.project();
    let [clip, _, _] = three_blocks(&page);
    page.show_banner("An earlier edit failed");

    page.alt_press_clip(clip, REORDER_GRAB.0, REORDER_GRAB.1);
    page.drag_clip_to(REORDER_GRAB.0 + 300.0, REORDER_GRAB.1);
    page.drop_at(REORDER_GRAB.0 + 300.0, REORDER_GRAB.1);

    // Clip 1 goes before clip 3: the order is 2, 1, 3, back to back from 0 s.
    let project = page.project();
    assert_eq!(track_order(&project), [ClipId(2), ClipId(1), ClipId(3)]);
    assert_time(start_of(&project, 2), 0.0);
    assert_time(start_of(&project, 1), 60.0);
    assert_time(start_of(&project, 3), 120.0);
    assert_eq!(
        page.banner(),
        None,
        "an edit that applies clears the banner"
    );
    let html = page.html();
    assert!(!html.contains("translate("), "{html}");
    assert!(!html.contains(INSERTION_CLASS), "{html}");
    assert!(page.undo());
    assert_eq!(page.project(), before);
    assert_eq!(
        page.undo_all(),
        THREE_CLIPS_EDITS,
        "the drop was more than one edit"
    );
}

#[test]
fn a_plain_drag_and_an_alt_drag_of_the_same_clip_move_it_and_reorder_it() {
    let mut page = Page::open(three_clips());
    let before = page.project();
    let [_, _, clip] = three_blocks(&page);

    // A plain drag of clip 3 by 100 px is 12.5 s. The start 132.5 s is near
    // no snap target, and it is not back to back: one `Edit::MoveClip`.
    let grab = (1000.0, 20.0);
    page.press_clip(clip, grab.0, grab.1);
    page.drag_clip_to(grab.0 + 100.0, grab.1);
    page.drop_at(grab.0 + 100.0, grab.1);
    let moved = page.project();
    assert_eq!(track_order(&moved), [ClipId(1), ClipId(2), ClipId(3)]);
    assert_time(start_of(&moved, 3), 132.5);

    // The project now lasts 162.5 s, thus the view shows 1200 / 162.5 px each
    // second. An Alt drag of clip 3 to the left by 60 s puts its start at
    // 72.5 s, past the middle of clip 1 (30 s) and before the middle of clip 2
    // (90 s): the order is 1, 3, 2, back to back.
    let scale = 1200.0 / 162.5;
    let start = 132.5 * scale + 20.0;
    let [_, _, clip] = three_blocks(&page);
    page.alt_press_clip(clip, start, 20.0);
    page.drag_clip_to(start - 60.0 * scale, 20.0);
    page.drop_at(start - 60.0 * scale, 20.0);
    let reordered = page.project();
    assert_eq!(track_order(&reordered), [ClipId(1), ClipId(3), ClipId(2)]);
    assert_time(start_of(&reordered, 1), 0.0);
    assert_time(start_of(&reordered, 3), 60.0);
    assert_time(start_of(&reordered, 2), 90.0);

    assert!(page.undo());
    assert_eq!(page.project(), moved);
    assert!(page.undo());
    assert_eq!(page.project(), before);
    assert_eq!(page.undo_all(), THREE_CLIPS_EDITS);
}

#[test]
fn an_alt_drag_onto_another_track_shows_no_mark_and_applies_no_edit() {
    let mut edits = three_clips();
    edits.push(Edit::AddTrack { id: TrackId(2) });
    let mut page = Page::open(edits);
    let before = page.project();
    let [clip, _, _] = three_blocks(&page);
    let below = REORDER_GRAB.1 + TRACK_HEIGHT;

    page.alt_press_clip(clip, REORDER_GRAB.0, REORDER_GRAB.1);
    page.drag_clip_to(REORDER_GRAB.0 + 300.0, below);
    let html = page.html();
    assert!(!html.contains(INSERTION_CLASS), "{html}");
    page.drop_at(REORDER_GRAB.0 + 300.0, below);

    assert_eq!(page.project(), before);
    assert_eq!(
        page.undo_all(),
        THREE_CLIPS_EDITS + 1,
        "the drag applied an edit"
    );
}

#[test]
fn escape_during_an_alt_drag_cancels_it_and_the_project_does_not_change() {
    let mut page = Page::open(three_clips());
    let before = page.project();
    let [clip, _, _] = three_blocks(&page);
    page.alt_press_clip(clip, REORDER_GRAB.0, REORDER_GRAB.1);
    page.drag_clip_to(REORDER_GRAB.0 + 300.0, REORDER_GRAB.1);
    let html = page.html();
    assert!(html.contains(INSERTION_CLASS), "{html}");

    // The user still holds Alt (Option on macOS) from the press.
    let event = page.press_key(Key::Escape, Modifiers::ALT, false);

    assert_prevented(&event);
    let html = page.html();
    assert!(!html.contains(INSERTION_CLASS), "{html}");
    assert!(!html.contains("translate("), "{html}");
    page.drag_clip_to(REORDER_GRAB.0 + 400.0, REORDER_GRAB.1);
    page.drop_at(REORDER_GRAB.0 + 400.0, REORDER_GRAB.1);
    assert_eq!(page.project(), before);
    assert_eq!(
        page.undo_all(),
        THREE_CLIPS_EDITS,
        "the drag applied an edit"
    );
}

#[test]
fn an_alt_drag_of_less_than_4_px_applies_no_edit() {
    let mut page = Page::open(three_clips());
    let before = page.project();
    let [clip, _, _] = three_blocks(&page);

    page.alt_press_clip(clip, REORDER_GRAB.0, REORDER_GRAB.1);
    page.drag_clip_to(REORDER_GRAB.0 + 3.0, REORDER_GRAB.1);
    let html = page.html();
    assert!(!html.contains(INSERTION_CLASS), "{html}");
    page.drop_at(REORDER_GRAB.0 + 3.0, REORDER_GRAB.1);

    assert_eq!(page.project(), before);
    assert_eq!(
        page.undo_all(),
        THREE_CLIPS_EDITS,
        "the drag applied an edit"
    );
}

#[test]
fn a_plain_drag_shows_no_insertion_mark() {
    let mut page = Page::open(three_clips());
    let [clip, _, _] = three_blocks(&page);

    page.press_clip(clip, REORDER_GRAB.0, REORDER_GRAB.1);
    page.drag_clip_to(REORDER_GRAB.0 + 300.0, REORDER_GRAB.1);

    let html = page.html();
    assert!(html.contains("translate(300px"), "{html}");
    assert!(!html.contains(INSERTION_CLASS), "{html}");
}

/// The class that marks the trim handle at the start of a block.
const START_HANDLE_CLASS: &str = "timeline-trim-handle-start";
/// The class that marks the trim handle at the end of a block.
const END_HANDLE_CLASS: &str = "timeline-trim-handle-end";

#[test]
fn each_clip_block_has_a_trim_handle_of_the_handle_width_at_each_edge() {
    let page = Page::open(Vec::new());

    let html = page.html();

    assert_eq!(html.matches(START_HANDLE_CLASS).count(), 1, "{html}");
    assert_eq!(html.matches(END_HANDLE_CLASS).count(), 1, "{html}");
    let width = format!("width: {HANDLE_WIDTH}px;");
    assert_eq!(html.matches(&width).count(), 2, "{html}");
}

#[test]
fn a_block_narrower_than_the_trim_width_has_no_trim_handle() {
    // Clip 1 is 1 s long, thus 20 px wide at 20 px each second, which is
    // under `MIN_TRIM_WIDTH`. Clip 2 fills the rest of the 60 s project, thus
    // the zoom stays the same.
    const NARROW_SECONDS: f64 = 1.0;
    const PIXELS_PER_SECOND: f64 = 20.0;
    const _: () = assert!(NARROW_SECONDS * PIXELS_PER_SECOND < MIN_TRIM_WIDTH);
    let narrow = Edit::TrimClip {
        id: ClipId(1),
        in_point: Seconds::ZERO,
        out_point: seconds(NARROW_SECONDS),
    };
    let wide = Edit::AddClip {
        clip: crate::types::Clip {
            id: ClipId(2),
            source: Arc::new(recording(80, 24)),
            in_point: Seconds::ZERO,
            out_point: seconds(59.0),
            timeline_offset: seconds(1.0),
            transition: Transition::Cut,
        },
        track: TrackId(1),
    };

    let html = Page::open(vec![narrow, wide]).html();

    assert_eq!(html.matches(START_HANDLE_CLASS).count(), 1, "{html}");
    assert_eq!(html.matches(END_HANDLE_CLASS).count(), 1, "{html}");
}

#[test]
fn a_press_on_the_end_of_a_block_and_a_move_of_less_than_4_px_is_a_click() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();

    page.press_clip(clip, 1196.0, 20.0);
    page.drag_clip_to(1193.0, 20.0);
    page.drop_at(1193.0, 20.0);

    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

/// The place of a press on the end handle of the block of the fixture clip,
/// which is 1,200 px wide.
const END_HANDLE: (f64, f64) = (1196.0, 20.0);
/// The place of a press on the start handle of the block of the fixture clip.
const START_HANDLE: (f64, f64) = (4.0, 20.0);

/// The in point, the out point, and the offset of the first clip of
/// `project`, in seconds.
fn first_clip_range(project: &EditProject) -> (f64, f64, f64) {
    let clip = project.clips.first().expect("a clip");
    (
        clip.in_point.get(),
        clip.out_point.get(),
        clip.timeline_offset.get(),
    )
}

#[test]
fn a_drag_of_the_end_handle_changes_only_the_style_of_its_block() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    page.press_clip(clip, END_HANDLE.0, END_HANDLE.1);
    let tiles = TILE_RENDERS.with(Cell::get);

    page.drag_clip_to(END_HANDLE.0 - 100.0, END_HANDLE.1);

    let changed = page.changed_attributes();
    assert!(changed.contains(&(clip, "style")), "{changed:?}");
    assert!(changed.iter().all(|(id, _)| *id == clip), "{changed:?}");
    assert_eq!(TILE_RENDERS.with(Cell::get), tiles);
    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
    let html = page.html();
    assert!(html.contains(TRIMMED_CLIP_CLASS), "{html}");
    assert!(html.contains("width: 1100px;"), "{html}");
}

#[test]
fn a_drop_of_the_end_handle_trims_the_out_point_and_one_undo_puts_it_back() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    page.show_banner("An earlier edit failed");

    page.press_clip(clip, END_HANDLE.0, END_HANDLE.1);
    page.drag_clip_to(END_HANDLE.0 - 100.0, END_HANDLE.1);
    page.drop_at(END_HANDLE.0 - 100.0, END_HANDLE.1);

    // 100 px at 20 px each second.
    let (in_point, out_point, offset) = first_clip_range(&page.project());
    assert_time(in_point, 0.0);
    assert_time(out_point, 55.0);
    assert_time(offset, 0.0);
    assert_eq!(page.banner(), None);
    let html = page.html();
    assert!(!html.contains(TRIMMED_CLIP_CLASS), "{html}");
    assert!(page.undo());
    assert_eq!(page.project(), before);
    assert!(!page.can_undo(), "the drop was more than one edit");
}

#[test]
fn a_drag_of_the_start_handle_shows_the_shift_of_the_content() {
    let mut page = Page::open(Vec::new());
    let clip = page.clip();
    page.press_clip(clip, START_HANDLE.0, START_HANDLE.1);

    page.drag_clip_to(START_HANDLE.0 + 100.0, START_HANDLE.1);

    let html = page.html();
    assert!(html.contains(TRIMMED_CLIP_CLASS), "{html}");
    assert!(html.contains("left: 100px; width: 1100px;"), "{html}");
    assert!(html.contains("--trim-shift: -100px;"), "{html}");
}

#[test]
fn a_drop_of_the_start_handle_trims_the_in_point_and_the_offset_as_one_edit() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let (in_before, out_before, offset_before) = first_clip_range(&before);
    let clip = page.clip();

    page.press_clip(clip, START_HANDLE.0, START_HANDLE.1);
    page.drag_clip_to(START_HANDLE.0 + 100.0, START_HANDLE.1);
    page.drop_at(START_HANDLE.0 + 100.0, START_HANDLE.1);

    let project = page.project();
    let (in_point, out_point, offset) = first_clip_range(&project);
    assert_time(in_point, 5.0);
    assert_time(offset, 5.0);
    assert_time(out_point, out_before);
    // The content after the edge stays at its project time.
    assert_time(offset - in_point, offset_before - in_before);
    assert!(page.undo());
    assert_eq!(page.project(), before);
    assert!(!page.can_undo(), "the drop was more than one edit");
}

#[test]
fn a_trim_snaps_to_the_playhead() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(20.0);
    let clip = page.clip();

    page.press_clip(clip, END_HANDLE.0, END_HANDLE.1);
    // The end of the block is 4 px right of the pointer. A move of 805 px puts
    // the end at 19.75 s, 5 px before the playhead.
    page.drag_clip_to(END_HANDLE.0 - 805.0, END_HANDLE.1);
    page.drop_at(END_HANDLE.0 - 805.0, END_HANDLE.1);

    let (_, out_point, _) = first_clip_range(&page.project());
    assert_time(out_point, 20.0);
}

#[test]
fn the_end_stops_at_the_end_of_the_source() {
    let shorter = Edit::TrimClip {
        id: ClipId(1),
        in_point: Seconds::ZERO,
        out_point: seconds(30.0),
    };
    let mut page = Page::open(vec![shorter]);
    let clip = page.clip();

    // The project is 30 s long, thus 40 px each second, and the block is
    // 1,200 px wide. A pointer at 4,000 px is at 100 s.
    page.press_clip(clip, END_HANDLE.0, END_HANDLE.1);
    page.drag_clip_to(4000.0, END_HANDLE.1);
    page.drop_at(4000.0, END_HANDLE.1);

    let (_, out_point, _) = first_clip_range(&page.project());
    assert_time(out_point, LENGTH);
}

#[test]
fn the_start_stops_at_the_start_of_the_source() {
    let later = Edit::TrimClipStart {
        id: ClipId(1),
        in_point: seconds(10.0),
        timeline_offset: seconds(20.0),
    };
    let mut page = Page::open(vec![later]);
    let clip = page.clip();
    // The clip is 50 s long and starts at 20 s, thus the project is 70 s long
    // in 1,200 px.
    let left = 20.0 * START_WIDTH / 70.0;

    page.press_clip(clip, left + START_HANDLE.0, START_HANDLE.1);
    page.drag_clip_to(0.0, START_HANDLE.1);
    page.drop_at(0.0, START_HANDLE.1);

    let (in_point, _, offset) = first_clip_range(&page.project());
    assert_time(in_point, 0.0);
    assert_time(offset, 10.0);
}

/// A page with clip 1 of the fixture and clip 2 on a second track, then
/// `edits`. Clip 2 lasts 60 s, thus the scale stays 20 px each second.
fn page_with_changes_of_clip_1(edits: Vec<Edit>) -> Page {
    Page::open(
        clip_on_new_track(2, 80, 24, 0.0)
            .into_iter()
            .chain(edits)
            .collect(),
    )
}

/// The edit that trims clip 1 to the source from `in_point` to `out_point`
/// seconds.
fn trim_of_clip_1(in_point: f64, out_point: f64) -> Edit {
    Edit::TrimClip {
        id: ClipId(1),
        in_point: seconds(in_point),
        out_point: seconds(out_point),
    }
}

/// The edit that moves clip 1 to the track `track` at `start` seconds.
fn move_of_clip_1(track: u64, start: f64) -> Edit {
    Edit::MoveClip {
        id: ClipId(1),
        track: TrackId(track),
        timeline_offset: seconds(start),
    }
}

#[test]
fn an_undo_of_the_start_during_a_trim_of_the_end_stays() {
    let mut page = page_with_changes_of_clip_1(vec![
        trim_of_clip_1(5.0, 15.0),
        move_of_clip_1(1, 20.0),
        Edit::TrimClipStart {
            id: ClipId(1),
            in_point: seconds(7.0),
            timeline_offset: seconds(22.0),
        },
    ]);
    let [clip, _] = page.pointer_targets()[..] else {
        panic!("two clips expected: {:?}", page.pointer_targets());
    };
    page.press_clip(clip, 596.0, 20.0);
    page.drag_clip_to(636.0, 20.0);

    assert!(page.undo());

    let html = page.html();
    assert!(
        html.contains("left: 400px; width: 240px; --trim-shift: 0px;"),
        "{html}"
    );
    page.drop_at(636.0, 20.0);
    assert_eq!(first_clip_range(&page.project()), (5.0, 17.0, 20.0));
}

#[test]
fn an_undo_of_a_move_during_a_trim_of_the_start_stays() {
    let mut page =
        page_with_changes_of_clip_1(vec![trim_of_clip_1(5.0, 15.0), move_of_clip_1(1, 10.0)]);
    let [clip, _] = page.pointer_targets()[..] else {
        panic!("two clips expected: {:?}", page.pointer_targets());
    };
    page.press_clip(clip, 204.0, 20.0);
    page.drag_clip_to(84.0, 20.0);

    assert!(page.undo());

    let html = page.html();
    assert!(
        html.contains("left: 80px; width: 120px; --trim-shift: -80px;"),
        "{html}"
    );
    page.drop_at(84.0, 20.0);
    assert_eq!(first_clip_range(&page.project()), (9.0, 15.0, 4.0));
}

#[test]
fn the_block_of_a_move_stays_under_the_pointer_after_an_undo() {
    let mut page = page_with_changes_of_clip_1(vec![
        Edit::AddTrack { id: TrackId(3) },
        trim_of_clip_1(0.0, 10.0),
        move_of_clip_1(3, 10.0),
    ]);
    let [_, clip] = page.pointer_targets()[..] else {
        panic!("two clips expected: {:?}", page.pointer_targets());
    };
    page.press_clip(clip, 300.0, 100.0);
    page.drag_clip_to(400.0, 100.0);

    assert!(page.undo());

    let html = page.html();
    assert!(
        html.contains("left: 0px; width: 200px; transform: translate(300px, 80px);"),
        "{html}"
    );
    page.drop_at(400.0, 100.0);
    let project = page.project();
    assert_eq!(first_clip_start(&project), 15.0);
    let track = project.timeline.get(2).expect("a third track");
    assert!(track.clips.contains(&ClipId(1)), "{project:?}");
}

#[test]
fn escape_during_a_trim_cancels_it_and_the_project_does_not_change() {
    let mut page = Page::open(Vec::new());
    let before = page.project();
    let clip = page.clip();
    page.press_clip(clip, END_HANDLE.0, END_HANDLE.1);
    page.drag_clip_to(END_HANDLE.0 - 100.0, END_HANDLE.1);

    let event = page.press_key(Key::Escape, Modifiers::empty(), false);

    assert_prevented(&event);
    let html = page.html();
    assert!(!html.contains(TRIMMED_CLIP_CLASS), "{html}");
    page.drag_clip_to(END_HANDLE.0 - 200.0, END_HANDLE.1);
    page.drop_at(END_HANDLE.0 - 200.0, END_HANDLE.1);
    assert_eq!(page.project(), before);
    assert!(!page.can_undo());
}

#[test]
fn a_trim_that_the_engine_refuses_shows_why_and_changes_nothing() {
    // A speed this low gives a length that is not finite, thus the project
    // does not render, and the engine refuses each edit.
    let mut page = Page::open(vec![first_ten_seconds_at(1e-320)]);
    let before = page.project();
    let clip = page.clip();

    page.press_clip(clip, END_HANDLE.0, END_HANDLE.1);
    page.drag_clip_to(END_HANDLE.0 - 100.0, END_HANDLE.1);
    page.drop_at(END_HANDLE.0 - 100.0, END_HANDLE.1);

    assert_eq!(page.project(), before);
    let message = page.banner().expect("a banner");
    let prefix = format!("{TRIM_FAILED_PREFIX}: ");
    assert!(message.starts_with(&prefix), "{message}");
}

/// The selection from `start` to `end` seconds.
fn region(start: f64, end: f64) -> Selection {
    Selection::between(seconds(start), seconds(end))
}

#[test]
fn a_drag_on_the_tracks_selects_the_region_and_leaves_the_playhead() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);
    assert_eq!(page.selection(), None);
    page.drag_to(300.0);

    assert_eq!(page.selection(), Some(region(5.0, 15.0)));
    assert_time(page.project_time(), 5.0);
}

#[test]
fn a_release_ends_the_region_drag_and_keeps_the_selection() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);
    page.release_at(300.0);
    page.drag_to(500.0);

    assert_eq!(page.selection(), Some(region(5.0, 15.0)));
}

#[test]
fn a_move_with_no_held_button_ends_the_region_drag() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);
    page.hover_at(400.0);
    page.drag_to(500.0);

    assert_eq!(page.selection(), Some(region(5.0, 15.0)));
}

#[test]
fn escape_during_a_region_drag_puts_back_the_selection_before_the_press() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();
    page.select(Some(region(40.0, 50.0)));

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);
    assert_eq!(page.selection(), Some(region(5.0, 15.0)));
    let event = page.press_key(Key::Escape, Modifiers::empty(), false);
    page.drag_to(500.0);

    assert_prevented(&event);
    assert_eq!(page.selection(), Some(region(40.0, 50.0)));
}

#[test]
fn escape_during_a_region_drag_with_no_selection_before_clears_it() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);
    page.press_key(Key::Escape, Modifiers::empty(), false);

    assert_eq!(page.selection(), None);
}

#[test]
fn a_cancel_of_the_pointer_during_a_region_drag_puts_back_the_selection() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();
    let view = page.view();
    page.select(Some(region(40.0, 50.0)));

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);
    page.pointer_with("pointercancel", view, 300.0, 0, 0);
    page.drag_to(500.0);

    assert_eq!(page.selection(), Some(region(40.0, 50.0)));
}

#[test]
fn a_drag_to_the_left_selects_from_the_pointer_to_the_press() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.press_at(tracks, 300.0);
    page.drag_to(100.0);

    assert_eq!(page.selection(), Some(region(5.0, 15.0)));
    assert_time(page.project_time(), 15.0);
}

#[test]
fn the_release_follows_the_pointer_to_the_place_of_the_release() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);
    page.drag_to(200.0);
    page.release_at(300.0);

    assert_eq!(page.selection(), Some(region(5.0, 15.0)));
}

#[test]
fn a_click_on_the_tracks_seeks_and_keeps_the_selection() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();
    page.select(Some(region(40.0, 50.0)));

    page.press_at(tracks, 100.0);
    page.drag_to(102.0);
    page.release_at(102.0);

    assert_time(page.project_time(), 5.0);
    assert_eq!(page.selection(), Some(region(40.0, 50.0)));
}

#[test]
fn a_press_on_the_tracks_pauses_playback() {
    let mut page = Page::open(Vec::new());
    page.set_rate(Rate::FORWARD);
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);

    assert_eq!(page.rate(), Rate::PAUSED);
}

#[test]
fn a_press_of_another_button_on_the_tracks_starts_no_region() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();

    page.pointer_with("pointerdown", tracks, 100.0, 2, 2);
    page.drag_to(300.0);

    assert_eq!(page.selection(), None);
    assert_time(page.project_time(), 0.0);
}

#[test]
fn a_drag_on_the_ruler_scrubs_and_selects_nothing() {
    let mut page = Page::open(Vec::new());
    let view = page.view();

    page.press_at(view, 100.0);
    page.drag_to(300.0);

    assert_time(page.project_time(), 15.0);
    assert_eq!(page.selection(), None);
}

#[test]
fn i_and_o_set_the_ends_of_the_selection_at_the_playhead_and_x_clears_it() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(10.0);

    assert_prevented(&page.key("i", Modifiers::empty()));
    assert_eq!(page.selection(), Some(region(10.0, 60.0)));
    page.seek_rendered(30.0);
    page.key("o", Modifiers::empty());
    assert_eq!(page.selection(), Some(region(10.0, 30.0)));
    page.key("x", Modifiers::empty());
    assert_eq!(page.selection(), None);
}

#[test]
fn the_capital_keys_of_the_selection_do_the_same() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(10.0);

    page.key("I", Modifiers::empty());
    assert_eq!(page.selection(), Some(region(10.0, 60.0)));
    page.seek_rendered(30.0);
    page.key("O", Modifiers::empty());
    assert_eq!(page.selection(), Some(region(10.0, 30.0)));
    page.key("X", Modifiers::empty());
    assert_eq!(page.selection(), None);
}

#[test]
fn a_key_of_the_selection_with_cmd_does_nothing() {
    let mut page = Page::open(Vec::new());
    page.seek_rendered(10.0);

    for key in ["i", "o"] {
        page.key(key, Modifiers::META);
    }

    assert_eq!(page.selection(), None);
}

#[test]
fn a_selection_row_has_the_place_and_the_width_of_its_time_span() {
    let row = SelectionRow::of(region(10.0, 15.0), fit_frame()).expect("a region in the window");
    assert_eq!((row.x, row.width), (200.0, 100.0));
    assert_eq!(
        row.description,
        "Selection from 0:10.0 to 0:15.0 of the timeline"
    );
}

#[test]
fn a_selection_row_is_clamped_to_the_window_and_is_at_least_2_pixels_wide() {
    let frame = fit_frame();
    // It ends after the right edge: 1,100 px to 1,200 px.
    let row = SelectionRow::of(region(55.0, 70.0), frame).expect("a row");
    assert_eq!((row.x, row.width), (1100.0, 100.0));
    // A region with no length.
    let row = SelectionRow::of(region(10.0, 10.0), frame).expect("a row");
    assert_eq!((row.x, row.width), (200.0, 2.0));
    // A zoomed window that starts after 4 s crosses the left edge.
    let zoomed = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent());
    let left = zoomed.time_at(0.0);
    assert!(left > 4.0, "{left}");
    let row = SelectionRow::of(region(left - 4.0, left + 1.0), zoomed).expect("a row");
    assert_eq!(row.x, 0.0);
    assert!(
        (row.width - zoomed.x_of(left + 1.0)).abs() < 1e-6,
        "{}",
        row.width
    );
}

#[test]
fn a_selection_row_is_none_for_a_region_outside_the_window() {
    let zoomed = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent());
    let (left, right) = (zoomed.time_at(0.0), zoomed.time_at(START_WIDTH));
    assert!(left > 4.0 && right < 56.0, "{left} {right}");
    assert!(SelectionRow::of(region(left - 4.0, left - 1.0), zoomed).is_none());
    assert!(SelectionRow::of(region(right + 1.0, right + 4.0), zoomed).is_none());
}

/// The tag of the band of a selection at `x` pixels in the window, `width`
/// pixels wide, with `title`.
fn band_tag(x: f64, width: f64, title: &str) -> String {
    format!(
        "class=\"timeline-selection\" style=\"left: {x}px; width: {width}px;\" aria-label=\"Selection\" title=\"{title}\""
    )
}

#[test]
fn the_page_shows_the_band_of_the_selection_until_x_clears_it() {
    let mut page = Page::open(Vec::new());
    assert!(!page.html().contains("timeline-selection"));
    let tracks = page.tracks_area();

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);

    let title = "Selection from 0:05.0 to 0:15.0 of the timeline";
    let html = page.html();
    assert!(html.contains(&band_tag(100.0, 200.0, title)), "{html}");
    page.key("x", Modifiers::empty());
    assert!(!page.html().contains("timeline-selection"));
}

#[test]
fn a_selection_drag_and_the_keys_of_the_selection_render_no_tile_again() {
    let mut page = Page::open(Vec::new());
    let tracks = page.tracks_area();
    let before = TILE_RENDERS.with(std::cell::Cell::get);
    assert!(before > 0, "the tiles rendered");

    page.press_at(tracks, 100.0);
    page.drag_to(300.0);
    page.drag_to(500.0);
    page.release_at(500.0);
    page.key("i", Modifiers::empty());
    page.key("o", Modifiers::empty());
    page.key("x", Modifiers::empty());

    assert_eq!(TILE_RENDERS.with(std::cell::Cell::get), before);
}

/// The class of the view while the pause tool is on.
const PAUSING_VIEW: &str = "class=\"timeline-view timeline-view-pausing\"";

/// The place of `time` of the fixture in the first view, in pixels.
fn x_at(time: f64) -> f64 {
    time * START_WIDTH / LENGTH
}

/// The filter of a pause of `duration` at the point `at` of the timeline.
fn pause_filter(at: f64, duration: f64) -> AppliedFilter {
    PauseInsertion {
        at: seconds(at),
        duration: seconds(duration),
    }
    .applied(FilterRegion::All)
}

#[test]
fn a_click_with_the_pause_tool_adds_a_pause_at_the_time_of_the_click() {
    let mut page = Page::open(Vec::new());
    page.set_pause_duration("3");
    let view = page.turn_pause_tool_on();

    page.press_at(view, x_at(20.0));

    assert_eq!(page.project().filters, vec![pause_filter(20.0, 3.0)]);
    assert_eq!(page.banner(), None);
    // The preview plays the pause at the time of the click: the part before
    // 20 s keeps its time, and the part from 20 s on waits 3 s.
    assert_eq!(page.rendered_end(), Some(LENGTH + 3.0));
    let (_, rendered) = page.transport();
    let times: Vec<f64> = page.dom.in_runtime(|| match &*rendered.peek() {
        Some(Ok(current)) => current.recording.events.iter().map(|e| e.time).collect(),
        other => panic!("a render expected: {:?}", other.is_some()),
    });
    assert_eq!(times.get(39..41), Some(&[19.5, 23.0][..]));
    // One undo removes the pause.
    assert_eq!(page.undo_all(), 1);
    assert_eq!(page.project().filters, Vec::new());
}

#[test]
fn a_click_with_the_pause_tool_after_a_speed_change_uses_the_time_after_it() {
    let mut page = Page::open(vec![first_ten_seconds_at(2.0)]);
    let view = page.turn_pause_tool_on();

    page.press_at(view, x_at(20.0));

    // The first 10 s play in 5 s, so 20 s of the timeline is 15 s after the
    // speed change. The first duration of the tool is 1 s.
    assert_eq!(
        page.project().filters.get(1),
        Some(&pause_filter(15.0, 1.0))
    );
}

#[test]
fn a_click_with_the_pause_tool_uses_the_zoom_and_the_scroll_of_the_view() {
    let mut page = zoomed_page();
    page.wheel(300.0, 0.0, 0.0, Modifiers::empty());
    let target = page.turn_pause_tool_on();
    page.press_at(target, 200.0);

    let extent = start_extent();
    let mut view = View::default();
    for _ in 0..ZOOMS {
        view = view.zoom(extent, ZOOM_STEP, START_WIDTH / 2.0);
    }
    let time = view
        .pan(extent, 300.0)
        .frame(extent)
        .seek_time(200.0, LENGTH);
    assert_eq!(page.project().filters, vec![pause_filter(time, 1.0)]);
}

#[test]
fn a_press_on_the_ruler_or_the_tracks_with_the_pause_tool_only_adds_a_pause() {
    // The part, and how to find its element.
    type Part = (&'static str, fn(&Page) -> ElementId);
    let parts: [Part; 4] = [
        ("the area of the ruler", Page::view),
        ("the area of the tracks", Page::tracks_area),
        ("the block of a clip", |page| page.pointer_targets()[1]),
        ("the label of a chapter", |page| page.pointer_targets()[0]),
    ];
    for (name, part) in parts {
        let mut page = Page::open(vec![chapter(1, 12.0, "Setup")]);
        page.set_rate(Rate::FORWARD);
        let target = part(&page);
        page.click_pause_tool();

        page.press_at(target, x_at(20.0));
        page.drag_to(x_at(30.0));
        page.release_at(x_at(30.0));

        assert_eq!(
            page.project().filters,
            vec![pause_filter(20.0, 1.0)],
            "{name}"
        );
        assert_eq!(page.project_time(), 0.0, "{name}");
        assert_eq!(page.rate(), Rate::FORWARD, "{name}");
        assert_eq!(page.selection(), None, "{name}");
        assert_eq!(first_clip_start(&page.project()), 0.0, "{name}");
        // The tool stays on.
        let html = page.html();
        assert!(
            html.contains("aria-pressed=true>Pause Tool</button>"),
            "{name}: {html}"
        );
    }
}

/// Presses on the scrollbar of the tracks, at the right edge, drags, and
/// releases. Then it asserts that the press did nothing.
fn a_press_on_the_scrollbar_changes_nothing(page: &mut Page) {
    page.set_rate(Rate::FORWARD);
    let scroller = page.tracks_scroller();

    page.press_at(scroller, x_at(59.0));
    page.drag_to(x_at(30.0));
    page.release_at(x_at(30.0));

    assert_eq!(page.project().filters, Vec::new());
    assert_eq!(page.project_time(), 0.0);
    assert_eq!(page.rate(), Rate::FORWARD);
    assert_eq!(page.selection(), None);
    assert_eq!(page.banner(), None);
}

#[test]
fn a_press_on_the_scrollbar_of_the_tracks_with_the_pause_tool_adds_no_pause() {
    let mut page = Page::open(Vec::new());
    page.click_pause_tool();

    a_press_on_the_scrollbar_changes_nothing(&mut page);
}

#[test]
fn a_press_on_the_scrollbar_of_the_tracks_seeks_and_selects_nothing() {
    let mut page = Page::open(Vec::new());

    a_press_on_the_scrollbar_changes_nothing(&mut page);
}

#[test]
fn the_pause_tool_puts_no_element_over_the_tracks_for_the_presses() {
    let mut page = Page::open(Vec::new());

    page.click_pause_tool();

    // An element over the tracks takes the wheel, so the tracks do not
    // scroll. Such an element needs a listener for its presses.
    let made: Vec<&Mutation> = page
        .last
        .iter()
        .filter(
            |edit| matches!(edit, Mutation::NewEventListener { name, .. } if name == "pointerdown"),
        )
        .collect();
    assert!(made.is_empty(), "{made:?}");
}

#[test]
fn the_pause_tool_button_turns_the_tool_on_and_off() {
    let mut page = Page::open(Vec::new());
    let button = |pressed: bool| format!("aria-pressed={pressed}>Pause Tool</button>");
    assert!(page.html().contains(&button(false)), "{}", page.html());
    assert!(!page.html().contains(PAUSING_VIEW));

    page.turn_pause_tool_on();
    assert!(page.html().contains(&button(true)), "{}", page.html());
    assert!(page.html().contains(PAUSING_VIEW));

    page.click_pause_tool();
    assert!(page.html().contains(&button(false)), "{}", page.html());
    assert!(!page.html().contains(PAUSING_VIEW));
    // With the tool off, a press seeks and adds no pause.
    let tracks = page.tracks_area();
    page.press_at(tracks, x_at(20.0));
    assert_eq!(page.project_time(), 20.0);
    assert_eq!(page.project().filters, Vec::new());
}

#[test]
fn a_press_of_another_button_with_the_pause_tool_adds_no_pause() {
    let mut page = Page::open(Vec::new());
    let view = page.turn_pause_tool_on();

    page.pointer_with("pointerdown", view, x_at(20.0), 2, 2);

    assert_eq!(page.project().filters, Vec::new());
}

#[test]
fn a_duration_that_is_no_time_adds_no_pause_and_shows_the_reason() {
    let mut page = Page::open(Vec::new());
    let view = page.turn_pause_tool_on();
    for (text, reason) in [
        ("", "the duration is not a number"),
        ("soon", "the duration is not a number"),
        (
            "-1",
            "Invalid time: -1 (a time must be finite and not below zero)",
        ),
        (
            "inf",
            "Invalid time: inf (a time must be finite and not below zero)",
        ),
        (
            "NaN",
            "Invalid time: NaN (a time must be finite and not below zero)",
        ),
    ] {
        page.set_pause_duration(text);
        page.press_at(view, x_at(20.0));

        assert_eq!(page.project().filters, Vec::new(), "{text}");
        assert_eq!(
            page.banner(),
            Some(format!("Failed to add a pause: {reason}")),
            "{text}"
        );
    }

    // A duration that is a time adds the pause and clears the banner. Zero is
    // a time.
    page.set_pause_duration(" 0 ");
    page.press_at(view, x_at(20.0));
    assert_eq!(page.project().filters, vec![pause_filter(20.0, 0.0)]);
    assert_eq!(page.banner(), None);
}

#[test]
fn a_click_with_the_pause_tool_after_the_end_of_the_edited_recording_shows_the_reason() {
    // The short clip ends the first clip, so the edited recording ends before
    // the end of the timeline.
    let mut page = Page::open(a_short_clip_at_10_s().to_vec());
    assert_eq!(page.rendered_end(), Some(30.0));
    let view = page.turn_pause_tool_on();

    page.press_at(view, x_at(40.0));

    assert_eq!(page.project().filters, Vec::new());
    let banner = page.banner().expect("a banner");
    assert!(
        banner.starts_with("Failed to add a pause: Edit refused: the edited recording ends at "),
        "{banner}"
    );
}

/// The edit that adds a pause of `duration` at the point `at` of the timeline,
/// as the first filter of the project.
fn pause_edit(at: f64, duration: f64) -> Edit {
    Edit::AddFilter {
        index: 0,
        filter: pause_filter(at, duration),
    }
}

/// The start tag of the mark of a pause at `x` in the window, in pixels.
fn pause_mark_at(x: f64) -> String {
    format!("class=\"pause-mark\" style=\"left: {x}px;\"")
}

#[test]
fn a_pause_shows_a_mark_with_its_duration_at_its_time() {
    let mut page = Page::open(vec![pause_edit(20.0, 2.5)]);
    let html = page.html();
    // 20 pixels each second put 20 seconds at 400 pixels.
    assert!(html.contains(&pause_mark_at(400.0)), "{html}");
    assert!(html.contains(">2.5 s</span>"), "{html}");
    assert!(html.contains("Pause of 2.5 s at 0:20.0"), "{html}");

    page.undo_all();
    let html = page.html();
    assert!(!html.contains("pause-mark"), "{html}");
}

#[test]
fn the_mark_of_a_pause_shows_at_the_place_of_the_click_that_added_it() {
    // The speed change and the earlier pause each move the time of the render,
    // but the timeline shows project time.
    let mut page = Page::open(vec![first_ten_seconds_at(2.0)]);
    let view = page.turn_pause_tool_on();
    for time in [20.0, 30.0] {
        page.press_at(view, x_at(time));
    }

    let html = page.html();
    for time in [20.0, 30.0] {
        assert!(
            html.contains(&pause_mark_at(x_at(time))),
            "{time} in {html}"
        );
    }
    assert_eq!(html.matches("class=\"pause-mark\"").count(), 2, "{html}");
}

#[test]
fn a_zoom_moves_the_mark_of_a_pause_and_hides_a_mark_outside_the_window() {
    let mut page = Page::open(vec![pause_edit(20.0, 1.0)]);
    page.key("+", Modifiers::empty());
    let x = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent())
        .x_of(20.0);
    let html = page.html();
    assert!(html.contains(&pause_mark_at(x)), "{html}");

    // Each more zoom at the center, 30 s, moves the mark to the left.
    for _ in 0..10 {
        page.key("+", Modifiers::empty());
    }
    let html = page.html();
    assert!(!html.contains("pause-mark"), "{html}");
}

#[test]
fn a_pause_of_a_project_that_does_not_render_shows_no_mark() {
    // The pause starts after the end of the recording, so the render fails and
    // the pause has no place on the timeline.
    let html = Page::open(vec![pause_edit(LENGTH + 10.0, 1.0)]).html();
    assert!(!html.contains("pause-mark"), "{html}");
}

/// The edit that adds a redaction as the filter at `index`. It puts `to` in
/// the place of `from` in the output events from `start` to `end`, in seconds
/// of the timeline that the filter gets.
fn redaction_edit(index: usize, from: &str, to: &str, start: f64, end: f64) -> Edit {
    use crate::filters::redaction::{self, Find, Redaction, Replacement};
    let (find, replacement) = (Find::Text(from.into()), Replacement::Text(to.into()));
    let redaction = Redaction::new(find, replacement, false).expect("a redaction");
    let region = FilterRegion::Range {
        start: seconds(start),
        end: seconds(end),
    };
    Edit::AddFilter {
        index,
        filter: redaction::applied(region, &redaction),
    }
}

/// The start tag of the mark of a redaction at `x` in the window, in pixels.
fn redaction_mark_at(x: f64) -> String {
    format!("class=\"redaction-mark\" style=\"left: min({x}px, 100% - 1px);\"")
}

/// The count of the marks of redactions in `html`.
fn redaction_mark_count(html: &str) -> usize {
    html.matches("class=\"redaction-mark\"").count()
}

#[test]
fn a_redaction_shows_a_mark_at_the_time_of_each_event_that_it_changes() {
    // The region holds the events at 20 s and at 20.5 s.
    let mut page = Page::open(vec![redaction_edit(0, "x", "y", 20.0, 21.0)]);
    let html = page.html();
    for (time, text) in [(20.0, "0:20.0"), (20.5, "0:20.5")] {
        assert!(
            html.contains(&redaction_mark_at(x_at(time))),
            "{time} in {html}"
        );
        let title = format!("title=\"Redaction at {text}\"");
        assert!(html.contains(&title), "{title} in {html}");
    }
    assert_eq!(redaction_mark_count(&html), 2, "{html}");

    page.undo_all();
    let html = page.html();
    assert_eq!(redaction_mark_count(&html), 0, "{html}");
}

#[test]
fn a_redaction_that_changes_no_event_shows_no_mark() {
    let html = Page::open(vec![redaction_edit(0, "secret", "y", 0.0, LENGTH)]).html();
    assert_eq!(redaction_mark_count(&html), 0, "{html}");
}

#[test]
fn the_marks_of_a_redaction_after_a_speed_change_show_in_project_time() {
    // The first 10 s play in 5 s, thus the redaction gets the event of 20 s at
    // 15 s.
    let edits = vec![
        first_ten_seconds_at(2.0),
        redaction_edit(1, "x", "y", 15.0, 15.5),
    ];
    let html = Page::open(edits).html();
    assert!(html.contains(&redaction_mark_at(x_at(20.0))), "{html}");
    assert_eq!(redaction_mark_count(&html), 1, "{html}");
}

#[test]
fn a_mark_of_more_than_one_redaction_shows_their_count() {
    // The second redaction changes the text that the first one wrote.
    let html = Page::open(vec![
        redaction_edit(0, "x", "y", 20.0, 20.5),
        redaction_edit(1, "y", "z", 20.0, 20.5),
    ])
    .html();
    assert!(html.contains(&redaction_mark_at(400.0)), "{html}");
    assert!(html.contains("title=\"2 redactions at 0:20.0\""), "{html}");
    assert!(html.contains(">\u{2588} 2</span>"), "{html}");
    assert_eq!(redaction_mark_count(&html), 1, "{html}");
}

#[test]
fn a_zoom_moves_the_mark_of_a_redaction_and_hides_a_mark_outside_the_window() {
    let mut page = Page::open(vec![redaction_edit(0, "x", "y", 20.0, 20.5)]);
    page.key("+", Modifiers::empty());
    let x = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent())
        .x_of(20.0);
    let html = page.html();
    assert!(html.contains(&redaction_mark_at(x)), "{html}");

    // Each more zoom at the center, 30 s, moves the mark to the left.
    for _ in 0..10 {
        page.key("+", Modifiers::empty());
    }
    let html = page.html();
    assert_eq!(redaction_mark_count(&html), 0, "{html}");
}

#[test]
fn a_redaction_of_a_project_that_does_not_render_shows_no_mark() {
    // The pause starts after the end of the recording, so the render fails.
    let redaction = redaction_edit(0, "x", "y", 20.0, 20.5);
    let late_pause = pause_edit(LENGTH + 10.0, 1.0);
    for (edits, count) in [
        (vec![redaction.clone()], 1),
        (vec![redaction, late_pause], 0),
    ] {
        let html = Page::open(edits).html();
        assert_eq!(redaction_mark_count(&html), count, "{html}");
    }
}

#[test]
fn a_mark_that_starts_before_the_window_shows_at_the_left_edge() {
    // The largest zoom puts the two redactions 6 pixels apart. The window
    // starts between them.
    let view = View::default()
        .zoom(start_extent(), f64::MAX, 0.0)
        .pan(start_extent(), 20_003.0);
    let frame = view.frame(start_extent());
    let marks = redaction_marks(&[20.0, 20.006], frame);
    let [mark] = marks[..] else {
        panic!("the window shows the marks {marks:?}")
    };
    assert_eq!(mark.count, 2);
    assert!(frame.x_of(mark.start) < 0.0, "{frame:?}");

    assert_eq!(RedactionRow::of(&mark, frame).x, 0.0);
}

#[test]
fn a_redaction_of_the_last_event_shows_its_line_in_the_rows() {
    // The duration of a recording is the time of its last event. The clip of
    // such a recording starts where the first clip ends, so the project ends
    // with an event.
    let last = LENGTH - 0.5;
    let end = LENGTH + last;
    let mut source = recording(80, 24);
    source.duration = last;
    let edits = vec![
        Edit::AddTrack { id: TrackId(2) },
        Edit::AddClip {
            clip: crate::types::Clip {
                id: ClipId(2),
                source: Arc::new(source),
                in_point: Seconds::ZERO,
                out_point: seconds(last),
                timeline_offset: seconds(LENGTH),
                transition: Transition::Cut,
            },
            track: TrackId(2),
        },
        redaction_edit(0, "x", "y", end, end + 1.0),
    ];
    let mut page = Page::open(edits);
    let extent = Extent::new(end, START_WIDTH);
    let line = |view: View| redaction_mark_at(view.frame(extent).x_of(end));

    let html = page.html();
    assert_eq!(redaction_mark_count(&html), 1, "{html}");
    let fit = line(View::default());
    assert!(html.contains(&fit), "{fit} in {html}");

    // A zoom, and then a scroll to the end of the project.
    let scroll = 1e9;
    page.key("+", Modifiers::empty());
    page.wheel(scroll, 0.0, 0.0, Modifiers::empty());
    let view = View::default()
        .zoom(extent, ZOOM_STEP, START_WIDTH / 2.0)
        .pan(extent, scroll);
    let html = page.html();
    assert_eq!(redaction_mark_count(&html), 1, "{html}");
    let zoomed = line(view);
    assert!(html.contains(&zoomed), "{zoomed} in {html}");
}

/// The start of the text of the label of one redaction.
const REDACTION_TITLE_START: &str = "Redaction at";

/// The height in the window of a press on the label of a redaction. The label
/// lies over the block of a clip of the first track.
const LABEL_Y: f64 = 45.0;

/// A page of a document whose editor applied `edits` and then a redaction of
/// the one event at 20 s, and the label of its mark.
fn page_with_a_redaction_label(mut edits: Vec<Edit>) -> (Page, ElementId) {
    edits.push(redaction_edit(0, "x", "y", 20.0, 20.5));
    let page = Page::open(edits);
    let html = page.html();
    assert_eq!(redaction_mark_count(&html), 1, "{html}");
    let label = page.redaction_label();
    (page, label)
}

#[test]
fn a_drag_from_the_label_of_a_redaction_moves_the_clip_under_it() {
    let (mut page, label) = page_with_a_redaction_label(Vec::new());
    let before = page.project();
    page.set_rate(Rate::FORWARD);

    page.press_clip(label, GRAB.0, LABEL_Y);
    page.drag_clip_to(GRAB.0 + 100.0, LABEL_Y);
    page.drop_at(GRAB.0 + 100.0, LABEL_Y);

    // 100 px at 20 px each second.
    assert_time(first_clip_start(&page.project()), 5.0);
    assert_eq!(page.project_time(), 0.0);
    assert_eq!(page.rate(), Rate::FORWARD);
    assert!(page.undo());
    assert_eq!(page.project(), before);
}

#[test]
fn a_click_on_the_label_of_a_redaction_over_a_clip_changes_nothing() {
    let (mut page, label) = page_with_a_redaction_label(Vec::new());
    let before = page.project();

    page.press_clip(label, GRAB.0, LABEL_Y);
    page.release_at(GRAB.0);

    assert_eq!(page.project_time(), 0.0);
    assert_eq!(page.selection(), None);
    assert_eq!(page.project(), before);
}

#[test]
fn a_drag_from_the_label_over_the_start_handle_trims_the_start_of_the_clip() {
    let (mut page, label) = page_with_a_redaction_label(Vec::new());

    // The first pixel of the block is a part of the start handle.
    page.press_clip(label, 0.0, LABEL_Y);
    page.drag_clip_to(100.0, LABEL_Y);
    page.drop_at(100.0, LABEL_Y);

    let (in_point, _, offset) = first_clip_range(&page.project());
    assert_time(in_point, 5.0);
    assert_time(offset, 5.0);
}

#[test]
fn an_alt_drag_from_the_label_of_a_redaction_reorders_the_clip_under_it() {
    let (mut page, label) = page_with_a_redaction_label(three_clips());

    page.alt_press_clip(label, REORDER_GRAB.0, LABEL_Y);
    page.drag_clip_to(REORDER_GRAB.0 + 300.0, LABEL_Y);

    let html = page.html();
    assert!(
        html.contains(&insertion_tag(120.0 * THREE_CLIPS_SCALE)),
        "{html}"
    );
}

#[test]
fn a_press_on_the_label_with_no_clip_under_it_selects_a_region() {
    // Each project lasts 120 s, thus the view shows 10 px each second. The
    // case, its edits, and the place of the press.
    let cases = [
        (
            "a gap from 60 s to 90 s",
            vec![third_clip(90.0, 30.0)],
            700.0,
        ),
        (
            "the end of clip 1, with a clip on a second track",
            clip_on_new_track(2, 80, 24, LENGTH).to_vec(),
            600.0,
        ),
    ];
    for (name, edits, x) in cases {
        let (mut page, label) = page_with_a_redaction_label(edits);
        let before = page.project();

        page.press_clip(label, x, LABEL_Y);
        page.drag_to(x + 100.0);
        page.release_at(x + 100.0);

        let region = page.selection().expect(name);
        assert_time(region.start().get(), x / 10.0);
        assert_time(region.end().get(), x / 10.0 + 10.0);
        assert_time(page.project_time(), x / 10.0);
        assert_eq!(page.project(), before, "{name}");
    }
}

#[test]
fn a_drag_from_the_label_over_two_clips_moves_the_clip_on_top() {
    // Clip 3 is from 30 s to 60 s over clip 1, and the view draws it last.
    let (mut page, label) = page_with_a_redaction_label(vec![third_clip(30.0, 30.0)]);

    // 800 px is 40 s, which both clips hold. 100 px is 5 s.
    page.press_clip(label, 800.0, LABEL_Y);
    page.drag_clip_to(900.0, LABEL_Y);
    page.drop_at(900.0, LABEL_Y);

    assert_time(start_of(&page.project(), 3), 35.0);
    assert_time(start_of(&page.project(), 1), 0.0);
}

#[test]
fn a_press_on_the_label_with_the_pause_tool_only_adds_a_pause() {
    let (mut page, label) = page_with_a_redaction_label(Vec::new());
    let filters = page.project().filters;
    page.click_pause_tool();

    page.press_at(label, x_at(20.0));
    page.drag_to(x_at(30.0));
    page.release_at(x_at(30.0));

    let mut expected = filters;
    expected.push(pause_filter(20.0, 1.0));
    assert_eq!(page.project().filters, expected);
    assert_eq!(page.project_time(), 0.0);
    assert_eq!(page.selection(), None);
    assert_eq!(first_clip_start(&page.project()), 0.0);
}

/// The height in the window of a press on the bar of an annotation.
const BAR_Y: f64 = 190.0;

/// The edit that adds the annotation "Build" from `start` for `duration`
/// seconds.
fn add_annotation(start: f64, duration: f64) -> Edit {
    Edit::AddAnnotation {
        annotation: annotation_marker(start, duration, "Build"),
    }
}

/// A page of a document whose editor applied `edits` and then added the
/// annotation "Build" from 10 s for 5 s, and the bar of that annotation: 200 px
/// to 300 px. The bar must have a `pointerdown` listener, because Dioxus drops
/// an event for an element with no listener.
fn page_with_a_bar(mut edits: Vec<Edit>) -> (Page, ElementId) {
    edits.push(add_annotation(10.0, 5.0));
    let page = Page::open(edits);
    // Dioxus creates the dynamic nodes of the view from the last to the first,
    // and the bars come after the tracks in the view.
    let [bar, _clip] = page.pointer_targets()[..] else {
        panic!(
            "the bar of the annotation takes no press: {:?}",
            page.pointer_targets()
        );
    };
    (page, bar)
}

/// The start and the duration of the first annotation of `project`.
fn first_span(project: &EditProject) -> (f64, f64) {
    let marker = project.annotations.first().expect("an annotation");
    (marker.start.get(), marker.duration.get())
}

/// The bar of an annotation on the page, with the class `class`, from `x` for
/// `width` pixels.
fn bar_tag(class: &str, x: f64, width: f64) -> String {
    format!("class=\"{class}\" style=\"left: {x}px; width: {width}px;\"")
}

#[test]
fn a_drop_of_a_bar_moves_the_annotation_with_one_edit_and_one_undo_puts_it_back() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    let before = page.project();
    page.show_banner("An earlier edit failed");

    page.press_clip(bar, 240.0, BAR_Y);
    page.drag_clip_to(380.0, BAR_Y);
    page.drop_at(380.0, BAR_Y);

    // 140 px at 20 px each second.
    assert_eq!(first_span(&page.project()), (17.0, 5.0));
    assert_eq!(
        page.banner(),
        None,
        "an edit that applies clears the banner"
    );
    let html = page.html();
    let tag = bar_tag("annotation-mark", 340.0, 100.0);
    assert!(html.contains(&tag), "{html}");
    assert!(page.undo());
    assert_eq!(page.project(), before);
    // The one edit that is left adds the annotation.
    assert_eq!(page.undo_all(), 1, "the drop was more than one edit");
}

#[test]
fn a_drag_of_a_bar_changes_only_the_bar() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    let before = page.project();
    let clip = page.pointer_targets()[1];
    page.press_clip(bar, 240.0, BAR_Y);
    let tiles = TILE_RENDERS.with(Cell::get);

    page.drag_clip_to(380.0, BAR_Y);

    let changed = page.changed_attributes();
    assert!(changed.contains(&(bar, "style")), "{changed:?}");
    assert!(changed.iter().all(|(id, _)| *id != clip), "{changed:?}");
    assert_eq!(TILE_RENDERS.with(Cell::get), tiles);
    assert_eq!(page.project(), before);
    let html = page.html();
    let tag = bar_tag("annotation-mark annotation-mark-dragged", 340.0, 100.0);
    assert!(html.contains(&tag), "{html}");
    // The tooltip of the bar gives the times of the drag.
    assert!(
        html.contains("Annotation Build from 0:17.0 to 0:22.0"),
        "{html}"
    );
}

#[test]
fn a_drop_of_the_right_edge_of_a_bar_changes_the_duration_and_one_undo_puts_it_back() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    let before = page.project();

    page.press_clip(bar, 296.0, BAR_Y);
    page.drag_clip_to(396.0, BAR_Y);
    let html = page.html();
    let tag = bar_tag("annotation-mark annotation-mark-resized", 200.0, 200.0);
    assert!(html.contains(&tag), "{html}");
    assert_eq!(page.project(), before);
    page.drop_at(396.0, BAR_Y);

    assert_eq!(first_span(&page.project()), (10.0, 10.0));
    assert!(page.undo());
    assert_eq!(page.project(), before);
    assert_eq!(page.undo_all(), 1, "the drop was more than one edit");
}

#[test]
fn a_click_on_a_bar_changes_nothing() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    let before = page.project();
    page.set_rate(Rate::FORWARD);

    page.press_clip(bar, 240.0, BAR_Y);
    page.drag_clip_to(243.0, BAR_Y);
    page.drop_at(243.0, BAR_Y);

    assert_eq!(page.project(), before);
    assert_eq!(page.project_time(), 0.0);
    assert_eq!(page.rate(), Rate::FORWARD);
    assert_eq!(page.selection(), None);
}

#[test]
fn a_drag_of_a_bar_that_does_not_end_with_a_release_changes_nothing() {
    /// Ends the drag in a way that is not a release.
    type Stop = fn(&mut Page);
    let stops: [(&str, Stop); 3] = [
        ("Escape", |page| {
            let event = page.press_key(Key::Escape, Modifiers::empty(), false);
            assert_prevented(&event);
        }),
        ("a cancel of the pointer", |page| {
            let view = page.view();
            page.pointer_at("pointercancel", view, (380.0, BAR_Y), 0, 0);
        }),
        ("a move with no held button", |page| {
            let view = page.view();
            page.pointer_at("pointermove", view, (390.0, BAR_Y), 0, 0);
        }),
    ];
    for (name, stop) in stops {
        let (mut page, bar) = page_with_a_bar(Vec::new());
        let before = page.project();
        page.press_clip(bar, 240.0, BAR_Y);
        page.drag_clip_to(380.0, BAR_Y);

        stop(&mut page);

        let html = page.html();
        let tag = bar_tag("annotation-mark", 200.0, 100.0);
        assert!(html.contains(&tag), "{name}: {html}");
        page.drag_clip_to(500.0, BAR_Y);
        page.drop_at(500.0, BAR_Y);
        assert_eq!(page.project(), before, "{name}");
    }
}

#[test]
fn a_press_of_another_button_on_a_bar_starts_no_drag() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    let before = page.project();
    let view = page.view();

    page.pointer_at("pointerdown", bar, (240.0, BAR_Y), 2, 2);
    page.pointer_at("pointermove", view, (380.0, BAR_Y), 2, 0);
    page.pointer_at("pointerup", view, (380.0, BAR_Y), 0, 2);

    assert_eq!(page.project(), before);
}

#[test]
fn a_press_on_a_bar_with_the_pause_tool_only_adds_a_pause() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    let before = page.project();
    page.click_pause_tool();

    page.press_at(bar, x_at(12.0));
    page.drag_to(x_at(30.0));
    page.release_at(x_at(30.0));

    let project = page.project();
    assert_eq!(project.filters, vec![pause_filter(12.0, 1.0)]);
    assert_eq!(project.annotations, before.annotations);
    assert_eq!(page.project_time(), 0.0);
    assert_eq!(page.selection(), None);
}

#[test]
fn a_drop_of_a_bar_applies_when_the_project_does_not_render() {
    // A speed this low gives a length that is not finite, thus the project
    // does not render. The annotation panel applies its edits then too.
    let (mut page, bar) = page_with_a_bar(vec![first_ten_seconds_at(1e-320)]);

    page.press_clip(bar, 240.0, BAR_Y);
    page.drag_clip_to(380.0, BAR_Y);
    page.drop_at(380.0, BAR_Y);

    assert_eq!(first_span(&page.project()), (17.0, 5.0));
    assert_eq!(page.banner(), None);
}

#[test]
fn a_drop_of_a_bar_whose_annotation_went_away_shows_why() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    page.press_clip(bar, 240.0, BAR_Y);
    page.drag_clip_to(380.0, BAR_Y);
    // The undo removes the annotation during the drag.
    assert!(page.undo());

    page.drop_at(380.0, BAR_Y);

    let message = page.banner().expect("a banner");
    assert!(
        message.starts_with("Failed to change the annotations: "),
        "{message}"
    );
    assert!(message.contains("annotation 1 does not exist"), "{message}");
}

/// A page of a document whose editor added the annotation "Build" from `start`
/// for `duration` seconds, and then changed it to `new_start` and
/// `new_duration`, so that one undo changes its times back. The second value is
/// the bar of the annotation.
fn page_with_a_changed_bar(
    (start, duration): (f64, f64),
    (new_start, new_duration): (f64, f64),
) -> (Page, ElementId) {
    let page = Page::open(vec![
        add_annotation(start, duration),
        Edit::UpdateAnnotation {
            annotation: annotation_marker(new_start, new_duration, "Build"),
        },
    ]);
    let [bar, _clip] = page.pointer_targets()[..] else {
        panic!(
            "the bar of the annotation takes no press: {:?}",
            page.pointer_targets()
        );
    };
    (page, bar)
}

#[test]
fn an_undo_of_the_duration_during_a_move_of_a_bar_stays() {
    let (mut page, bar) = page_with_a_changed_bar((10.0, 5.0), (10.0, 10.0));
    page.press_clip(bar, 240.0, BAR_Y);
    page.drag_clip_to(380.0, BAR_Y);

    assert!(page.undo());

    let html = page.html();
    let tag = bar_tag("annotation-mark annotation-mark-dragged", 340.0, 100.0);
    assert!(html.contains(&tag), "{html}");
    page.drop_at(380.0, BAR_Y);
    assert_eq!(first_span(&page.project()), (17.0, 5.0));
}

#[test]
fn an_undo_of_the_start_during_a_drag_of_the_right_edge_stays() {
    let (mut page, bar) = page_with_a_changed_bar((8.0, 5.0), (10.0, 5.0));
    page.press_clip(bar, 296.0, BAR_Y);
    page.drag_clip_to(396.0, BAR_Y);

    assert!(page.undo());

    page.drop_at(396.0, BAR_Y);
    // The edge stays under the pointer, at 20 s.
    assert_eq!(first_span(&page.project()), (8.0, 12.0));
}

/// The handle at the right edge of the bar of an annotation, `right` pixels
/// from the right edge of the part of the bar in the window.
fn bar_handle_tag(right: f64) -> String {
    format!("class=\"annotation-mark-handle\" style=\"right: {right}px; width: {HANDLE_WIDTH}px;\"")
}

#[test]
fn a_bar_shows_a_handle_at_its_right_edge() {
    let (page, _) = page_with_a_bar(Vec::new());
    let html = page.html();
    assert!(html.contains(&bar_handle_tag(0.0)), "{html}");
}

#[test]
fn a_narrow_bar_and_a_bar_with_its_right_edge_outside_the_window_show_no_handle() {
    let handle = "annotation-mark-handle";
    // 1 s is 20 px, less than `MIN_TRIM_WIDTH`.
    let html = Page::open(vec![add_annotation(10.0, 1.0)]).html();
    assert!(html.contains("annotation-mark"), "{html}");
    assert!(!html.contains(handle), "{html}");

    // The zoom shows 5 s to 55 s of the project.
    let mut page = Page::open(vec![add_annotation(10.0, 48.0)]);
    let html = page.html();
    assert!(html.contains(handle), "{html}");
    page.key("+", Modifiers::empty());
    let html = page.html();
    assert!(html.contains("annotation-mark"), "{html}");
    assert!(!html.contains(handle), "{html}");
}

#[test]
fn the_handle_of_a_bar_stays_while_the_drag_makes_the_bar_as_narrow_as_it_can_be() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    page.press_clip(bar, 296.0, BAR_Y);
    page.drag_clip_to(0.0, BAR_Y);
    let html = page.html();
    assert!(html.contains(&bar_handle_tag(0.0)), "{html}");
}

#[test]
fn a_drag_of_a_bar_uses_the_zoom_and_the_scroll_of_the_view() {
    let (mut page, bar) = page_with_a_bar(Vec::new());
    page.key("+", Modifiers::empty());
    let frame = View::default()
        .zoom(start_extent(), ZOOM_STEP, START_WIDTH / 2.0)
        .frame(start_extent());
    assert!(frame.start() > 0.0, "{frame:?}");

    page.press_clip(bar, frame.x_of(12.0), BAR_Y);
    page.drag_clip_to(frame.x_of(19.0), BAR_Y);
    page.drop_at(frame.x_of(19.0), BAR_Y);

    assert_eq!(first_span(&page.project()), (17.0, 5.0));
}

/// The start of each of two annotations, at 10 s and at 30 s, after a drag of
/// one of their bars by 7 s: the bar at the index `pressed` of the listeners.
/// During the drag, that bar must move, and the other bar must not change.
fn starts_after_a_drag_of(pressed: usize) -> Vec<f64> {
    let second = AnnotationMarker {
        id: AnnotationId(2),
        ..annotation_marker(30.0, 5.0, "Deploy")
    };
    let mut page = Page::open(vec![
        add_annotation(10.0, 5.0),
        Edit::AddAnnotation { annotation: second },
    ]);
    let targets = page.pointer_targets();
    assert_eq!(targets.len(), 3, "two bars and a clip expected");
    let (bar, other) = (targets[pressed], targets[1 - pressed]);

    page.press_clip(bar, 240.0, BAR_Y);
    page.drag_clip_to(380.0, BAR_Y);
    let changed = page.changed_attributes();
    assert!(changed.contains(&(bar, "style")), "{changed:?}");
    assert!(changed.iter().all(|(id, _)| *id != other), "{changed:?}");
    page.drop_at(380.0, BAR_Y);
    let project = page.project();
    let markers = project.annotations.iter();
    markers.map(|marker| marker.start.get()).collect()
}

#[test]
fn a_drag_of_one_bar_leaves_the_other_bar() {
    // The order of the listeners does not tell which bar is the first one.
    let mut moved = [0, 1].map(starts_after_a_drag_of);
    moved.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(moved, [[10.0, 37.0], [17.0, 30.0]]);
}
