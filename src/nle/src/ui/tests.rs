//! Tests of the regions of the window. Each test renders the components to
//! text with the Dioxus SSR renderer and reads that text.

use super::*;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use crate::format::format_recorded;
use crate::preview::playback::Rate;
use crate::preview::PreviewTheme;
use crate::types::{AppliedRenderer, Chapter, Event, EventType, Recording, RecordingMetadata};
use dioxus::html::SerializedFormData;
use dioxus_core::{AttributeValue, ElementId, Mutation};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use tokio::sync::oneshot;

use crate::editor::Edit;
use crate::error::NleError;
use crate::export::{ExportProgress, ExportRequest, ExportTarget, Theme};
use crate::filters::fast_forward::{self, Acceleration, Mode};
use crate::settings::PluginLimits;
use crate::types::{ClipId, Seconds};
use crate::ui::export::{ExportKind, SaveDialog};
use std::num::NonZeroU32;

mod plugins;

const FIXTURE_PATH: &str = "/home/user/recordings/demo.json";
/// The number of events in the fixture.
const EVENT_COUNT: u32 = 42;
const FIXTURE_TIMESTAMP: f64 = 1_700_000_000.0;
/// The recording time in the metadata of `properties_show_the_metadata`. It
/// differs from `FIXTURE_TIMESTAMP`, so the recording cannot stand in for it.
const METADATA_TIMESTAMP: f64 = 1_600_000_000.0;

/// The length of the recording of `fixture`, in seconds.
const FIXTURE_DURATION: f64 = 65.3;

/// A recording with the metadata of the React tests: 65.3 seconds, 42 events,
/// 120x40 cells.
pub(super) fn fixture() -> LoadedRecording {
    LoadedRecording {
        recording: Recording {
            version: 2,
            width: 120,
            height: 40,
            timestamp: FIXTURE_TIMESTAMP,
            duration: FIXTURE_DURATION,
            command: "echo hello".into(),
            title: "Demo Recording".into(),
            env: BTreeMap::new(),
            events: (0..EVENT_COUNT)
                .map(|index| Event {
                    time: f64::from(index) / 10.0,
                    event_type: EventType::Output,
                    data: "x".into(),
                })
                .collect(),
            chapters: Vec::new(),
            annotations: Vec::new(),
            zooms: Vec::new(),
        },
        metadata: RecordingMetadata {
            file_path: FIXTURE_PATH.into(),
            title: "Demo Recording".into(),
            command: "echo hello".into(),
            duration: FIXTURE_DURATION,
            event_count: EVENT_COUNT as usize,
            width: 120,
            height: 40,
            timestamp: FIXTURE_TIMESTAMP,
        },
    }
}

/// The HTML of one row of the properties panel: the label span and the value
/// span, side by side. `hover` is the `title` attribute of the value span.
fn metadata_row(label: &str, value: &str, hover: Option<&str>) -> String {
    let title = hover.map_or_else(String::new, |text| format!(" title=\"{text}\""));
    format!(
        "<span class=\"metadata-label\">{label}</span>\
         <span class=\"metadata-value\"{title}>{value}</span>"
    )
}

/// What `panels_root` builds its document from: a recording, and the edits
/// that the editor of the document applied.
#[derive(Clone)]
struct PanelsInput {
    recording: LoadedRecording,
    edits: Vec<Edit>,
}

/// Renders `root` to text. The recording goes into the root context.
fn render_panels(recording: LoadedRecording) -> String {
    render_edited_panels(recording, Vec::new())
}

/// Renders the panels of a document whose editor applied `edits`.
fn render_edited_panels(recording: LoadedRecording, edits: Vec<Edit>) -> String {
    let mut dom = VirtualDom::new(panels_root).with_root_context(PanelsInput { recording, edits });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

/// A test root that shows the three panels of a document from the context.
fn panels_root() -> Element {
    let input = use_context::<PanelsInput>();
    let loaded = use_signal(|| {
        let mut document = Document::open(input.recording, Arc::new(crate::filters::registry()))
            .expect("a document");
        for edit in input.edits {
            document.editor.apply(edit).expect("an edit that applies");
        }
        Some(document)
    });
    let transport = preview::use_transport();
    let theme = use_signal(PreviewTheme::default);
    let rendered = preview::use_rendered(loaded, theme);
    let pause_tool = use_pause_tool();
    let view = use_signal(View::default);
    let selection = use_signal(|| None::<Selected>);
    let banner = use_signal(|| None::<String>);
    let plugins = use_plugins(no_plugins(), PluginLimits::default(), loaded);
    let analyses = use_analyses(loaded, move || plugins.analyzers());
    rsx! {
        PreviewPane { loaded, rendered, transport, theme }
        Timeline { loaded, rendered, analyses, transport, view, selection, pause_tool, banner }
        PropertiesPanel { loaded, selection, rendered, pause_tool, plugins, analyses, on_result: |_| {} }
    }
}

/// What `preview_root` takes from the test, and gives back to it.
#[derive(Clone)]
struct PreviewInput {
    /// The recording for the first render. The root takes it out, so the
    /// context holds no strong count.
    recording: Rc<RefCell<Option<Arc<Recording>>>>,
    /// The signal of the root. The root puts it here, so the test can write it.
    signal: Rc<Cell<Option<Signal<RenderedState>>>>,
    /// The transport of the root. The root puts it here, so the test can play.
    transport: Rc<Cell<Option<preview::Transport>>>,
}

impl PreviewInput {
    /// The input of a root whose first render is `recording`.
    fn of(recording: Arc<Recording>) -> Self {
        Self {
            recording: Rc::new(RefCell::new(Some(recording))),
            signal: Rc::new(Cell::new(None)),
            transport: Rc::new(Cell::new(None)),
        }
    }
}

/// A test root that shows the preview pane of the recording in the context.
fn preview_root() -> Element {
    let input = use_context::<PreviewInput>();
    let rendered = use_signal(|| {
        input.recording.borrow_mut().take().map(|recording| {
            Ok(preview::Rendered {
                recording,
                time_map: Arc::new(crate::pipeline::TimeMap::identity()),
            })
        })
    });
    input.signal.set(Some(rendered));
    let transport = preview::use_transport();
    input.transport.set(Some(transport));
    let theme = use_signal(PreviewTheme::default);
    rsx! {
        PreviewPane { loaded: use_signal(|| None), rendered, transport, theme }
    }
}

/// What `theme_root` gives back to the test.
#[derive(Clone)]
struct ThemeInput {
    /// The document for the first render. The root takes it out.
    document: Rc<RefCell<Option<Document>>>,
    /// The theme signal of the root.
    theme: Rc<Cell<Option<Signal<PreviewTheme>>>>,
    /// The memo of the render of the document in the theme.
    rendered: Rc<Cell<Option<Memo<RenderedState>>>>,
}

/// A test root that renders the document in the context in the theme of a
/// signal, as `App` does.
fn theme_root() -> Element {
    let input = use_context::<ThemeInput>();
    let loaded = use_signal(|| input.document.borrow_mut().take());
    let theme = use_signal(PreviewTheme::default);
    let rendered = preview::use_rendered(loaded, theme);
    input.theme.set(Some(theme));
    input.rendered.set(Some(rendered));
    rsx! {
        PreviewPane { loaded, rendered, transport: preview::use_transport(), theme }
    }
}

#[test]
fn the_preview_renders_the_hud_in_the_theme_of_its_menu() {
    use crate::filters::keystroke_hud::{applied, HudOptions};
    use crate::types::FilterRegion;

    let document_with = |options: &HudOptions| {
        let mut loaded = fixture();
        loaded.recording.events[10] = Event {
            time: 1.0,
            event_type: EventType::Input,
            data: "l".into(),
        };
        let mut document =
            Document::open(loaded, Arc::new(crate::filters::registry())).expect("a document");
        document
            .editor
            .apply(Edit::AddFilter {
                index: 0,
                filter: applied(FilterRegion::All, options),
            })
            .expect("an edit that applies");
        document
    };
    let default_render = document_with(&HudOptions::default())
        .editor
        .render()
        .unwrap();
    let expected = document_with(&HudOptions {
        theme: "dracula".to_string(),
        ..HudOptions::default()
    })
    .editor
    .render()
    .unwrap();
    assert_ne!(
        expected, default_render,
        "the theme must change the render, or the test proves nothing"
    );

    let input = ThemeInput {
        document: Rc::new(RefCell::new(Some(document_with(&HudOptions::default())))),
        theme: Rc::new(Cell::new(None)),
        rendered: Rc::new(Cell::new(None)),
    };
    let mut dom = VirtualDom::new(theme_root).with_root_context(input.clone());
    dom.rebuild_in_place();
    let mut theme = input.theme.take().expect("the root stored its signal");
    let rendered = input.rendered.take().expect("the root stored its memo");
    dom.in_runtime(|| theme.set(PreviewTheme::Dracula));
    dom.render_immediate_to_vec();
    let state = dom.in_runtime(|| rendered.peek().clone());
    let Some(Ok(preview::Rendered { recording, .. })) = state else {
        panic!("the render must succeed");
    };
    assert_eq!(recording, expected);
}

#[test]
fn a_failed_render_frees_the_old_preview() {
    let recording = Arc::new(fixture().recording);
    let weak = Arc::downgrade(&recording);
    let input = PreviewInput::of(recording);
    let mut dom = VirtualDom::new(preview_root).with_root_context(input.clone());
    dom.rebuild_in_place();
    assert!(weak.upgrade().is_some(), "the engine holds the recording");
    let mut signal = input.signal.take().expect("the root stored its signal");
    dom.in_runtime(|| signal.set(Some(Err("boom".to_owned()))));
    dom.render_immediate_to_vec();
    assert_eq!(
        weak.strong_count(),
        0,
        "the pane cannot show the old preview, so it must drop it"
    );
    assert!(dioxus_ssr::render(&dom).contains(preview::PREVIEW_FAILED_PREFIX));
}

/// The rounds that the ticker gets to move the playhead before the render
/// goes away. Each round waits for one frame.
const FRAMES_BEFORE_THE_RENDER_GOES: usize = 3;

/// Runs the tasks of `dom` for at most `rounds` rounds, and renders after
/// each round. It stops at the first round that gets no work.
async fn run_rounds(dom: &mut VirtualDom, rounds: usize) {
    for _ in 0..rounds {
        if tokio::time::timeout(SETTLE_ROUND_TIMEOUT, dom.wait_for_work())
            .await
            .is_err()
        {
            return;
        }
        dom.render_immediate_to_vec();
    }
}

#[tokio::test]
async fn a_render_that_goes_away_during_playback_pauses_the_ticker() {
    for (name, gone) in [("missing", None), ("failed", Some(Err("boom".to_owned())))] {
        let input = PreviewInput::of(Arc::new(fixture().recording));
        let mut dom = VirtualDom::new(preview_root).with_root_context(input.clone());
        dom.rebuild_in_place();
        let mut signal = input.signal.take().expect("the root stored its signal");
        let mut transport = input
            .transport
            .take()
            .expect("the root stored its transport");
        dom.in_runtime(|| transport.rate.set(Rate::FORWARD));
        dom.render_immediate_to_vec();
        run_rounds(&mut dom, FRAMES_BEFORE_THE_RENDER_GOES).await;
        let moved = dom.in_runtime(|| transport.playhead.peek().project());
        assert!(
            moved > Seconds::ZERO,
            "the ticker must move the playhead, or the test proves nothing"
        );

        dom.in_runtime(|| signal.set(gone));
        dom.render_immediate_to_vec();
        run_rounds(&mut dom, MAX_SETTLE_ROUNDS).await;

        let (rate, held) =
            dom.in_runtime(|| (*transport.rate.peek(), transport.playhead.peek().project()));
        assert_eq!(rate, Rate::PAUSED, "a {name} render");
        assert_eq!(held, moved, "a {name} render");
    }
}

/// Renders the `App` with no recording. The fakes are never called.
fn render_empty_app() -> String {
    Window::open(&Fakes::new()).html()
}

/// The most rounds that `settle` waits for.
const MAX_SETTLE_ROUNDS: usize = 50;
/// The longest that one round of `settle` waits for work.
const SETTLE_ROUND_TIMEOUT: Duration = Duration::from_millis(100);
/// The text below an analyzer during a run.
const ANALYZERS_RUN: &str = "The analyzers run now.";
/// The text of the Open Recording button.
const OPEN_LABEL: &str = "Open Recording";
/// The text of the Add Recording button.
const ADD_LABEL: &str = "Add Recording";
/// The text of the Undo button.
const UNDO_TEXT: &str = "Undo";
/// The text of the Redo button.
const REDO_TEXT: &str = "Redo";
/// The markup before the label of the first transport button.
const TRANSPORT_START: &str = "class=\"transport\">";
/// The markup before the text of the time readout.
const READOUT_START: &str = "class=\"preview-time\">";
/// The path that the fake dialog picks.
const PICKED_PATH: &str = "/tmp/demo.json";

type LoadResult = Result<LoadedRecording, NleError>;

/// The answer of a fake: ready now, or later when the test sends it.
enum Answer<T> {
    Ready(T),
    Later(oneshot::Receiver<T>),
}

impl<T> Answer<T> {
    /// Makes an answer that waits for the test, and the sender that ends the wait.
    fn later() -> (oneshot::Sender<T>, Self) {
        let (sender, receiver) = oneshot::channel();
        (sender, Self::Later(receiver))
    }

    /// Waits for the answer.
    async fn resolve(self) -> T {
        match self {
            Self::Ready(value) => value,
            Self::Later(receiver) => receiver.await.expect("the test dropped the sender"),
        }
    }
}

type ExportOutcome = Result<PathBuf, NleError>;

/// What a fake export does: it sends each stage of `progress` at once, then it
/// waits for `outcome`.
struct FakeExport {
    progress: Vec<ExportProgress>,
    outcome: Answer<ExportOutcome>,
}

/// What a fake export got: the request, and the render of the editor.
struct ExportCall {
    request: ExportRequest,
    render: Recording,
    /// The renderers of the project of the editor.
    renderers: Vec<AppliedRenderer>,
    /// The debug text of the editor. It names the kind of each filter that the
    /// editor can render, and of each renderer that it can run.
    editor: String,
}

/// What the fakes saw and what they will answer.
#[derive(Default)]
struct Script {
    picks: usize,
    loads: Vec<PathBuf>,
    pick_answers: VecDeque<Answer<Option<PathBuf>>>,
    load_answers: VecDeque<Answer<LoadResult>>,
    /// Each save dialog that the fake showed.
    dialogs: Vec<SaveDialog>,
    dialog_answers: VecDeque<Answer<Option<PathBuf>>>,
    exports: Vec<ExportCall>,
    export_answers: VecDeque<FakeExport>,
}

/// A fake dialog and a fake load. Each takes its answer from a queue.
struct Fakes {
    script: Arc<Mutex<Script>>,
    /// The plugins of the window.
    plugins: PluginStore,
}

/// A store with no plugin, with no settings file, and with no host.
fn no_plugins() -> PluginStore {
    let absent = PathBuf::from("/nle-test-no-such-directory");
    PluginStore::new(
        Some(absent.join("plugins")),
        Some(absent.join("settings.json")),
        || panic!("no plugin needs the host"),
    )
}

impl Fakes {
    fn new() -> Self {
        Self {
            script: Arc::default(),
            plugins: no_plugins(),
        }
    }

    /// Gives the window the plugins and the settings of `plugins`.
    fn plugins(mut self, plugins: PluginStore) -> Self {
        self.plugins = plugins;
        self
    }

    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().expect("the script lock")
    }

    /// Queues the answer of the next dialog.
    fn pick(self, answer: Answer<Option<PathBuf>>) -> Self {
        self.script().pick_answers.push_back(answer);
        self
    }

    /// Queues the answer of the next load.
    fn load(self, answer: Answer<LoadResult>) -> Self {
        self.script().load_answers.push_back(answer);
        self
    }

    /// Queues the answer of the next save dialog.
    fn dialog(self, answer: Answer<Option<PathBuf>>) -> Self {
        self.script().dialog_answers.push_back(answer);
        self
    }

    /// Queues the next export: the stages that it reports at once, and its end.
    fn export(self, progress: Vec<ExportProgress>, outcome: Answer<ExportOutcome>) -> Self {
        self.script()
            .export_answers
            .push_back(FakeExport { progress, outcome });
        self
    }

    /// The save dialogs that the fake showed, oldest first.
    fn dialogs(&self) -> Vec<SaveDialog> {
        self.script().dialogs.clone()
    }

    /// The requests of the exports that the fake got, oldest first.
    fn export_requests(&self) -> Vec<ExportRequest> {
        let script = self.script();
        script
            .exports
            .iter()
            .map(|call| call.request.clone())
            .collect()
    }

    /// The renders of the editors that the exports got, oldest first.
    fn export_renders(&self) -> Vec<Recording> {
        let script = self.script();
        script
            .exports
            .iter()
            .map(|call| call.render.clone())
            .collect()
    }

    fn picks(&self) -> usize {
        self.script().picks
    }

    fn loads(&self) -> Vec<PathBuf> {
        self.script().loads.clone()
    }

    /// The services that read and write this script.
    fn services(&self) -> Services {
        let pick_script = Arc::clone(&self.script);
        let load_script = Arc::clone(&self.script);
        let dialog_script = Arc::clone(&self.script);
        let export_script = Arc::clone(&self.script);
        Services::new(
            move || {
                let mut script = pick_script.lock().expect("the script lock");
                script.picks += 1;
                let answer = script
                    .pick_answers
                    .pop_front()
                    .expect("an unexpected dialog");
                drop(script);
                Box::pin(answer.resolve())
            },
            move |path| {
                let mut script = load_script.lock().expect("the script lock");
                script.loads.push(path);
                let answer = script.load_answers.pop_front().expect("an unexpected load");
                drop(script);
                Box::pin(answer.resolve())
            },
            move |dialog| {
                let mut script = dialog_script.lock().expect("the script lock");
                script.dialogs.push(dialog);
                let answer = script
                    .dialog_answers
                    .pop_front()
                    .expect("an unexpected save dialog");
                drop(script);
                Box::pin(answer.resolve())
            },
            move |editor, request, sender| {
                let render = Recording::clone(&editor.render().expect("a render"));
                let mut script = export_script.lock().expect("the script lock");
                script.exports.push(ExportCall {
                    request,
                    render,
                    renderers: editor.project().renderers.clone(),
                    editor: format!("{editor:?}"),
                });
                let fake = script
                    .export_answers
                    .pop_front()
                    .expect("an unexpected export");
                drop(script);
                for stage in fake.progress {
                    sender.send(stage).expect("the export bar listens");
                }
                Box::pin(fake.outcome.resolve())
            },
            self.plugins.clone(),
        )
    }
}

/// The text of `page` after the first `start` and before the next `end`.
fn text_between(page: &str, start: &str, end: &str) -> String {
    let (_, after) = page
        .split_once(start)
        .unwrap_or_else(|| panic!("no {start} in {page}"));
    let (text, _) = after
        .split_once(end)
        .unwrap_or_else(|| panic!("no {end} after {start} in {page}"));
    text.to_owned()
}

/// The number of the fields for the limits of the plugins. The first render
/// creates them, before each other field.
const LIMIT_INPUTS: usize = 3;
/// The number of the fields of the Plugins section: the fields for the limits,
/// then the field for the URL of a plugin.
const PLUGIN_INPUTS: usize = LIMIT_INPUTS + 1;
/// The number of the buttons of the Plugins section in the first render: Apply
/// Limits, then Download Plugin.
const PLUGIN_BUTTONS: usize = 2;
/// The place of the first field of the speed panel in `Window::open_inputs`.
const SPEED_INPUTS: usize = 0;
/// The place of the first field of the fast-forward panel.
const FAST_FORWARD_INPUTS: usize = 3;
/// The place of the first field of the idle panel.
const IDLE_INPUTS: usize = 8;
/// The place of the field of the pause panel for the next pause.
const PAUSE_INPUTS: usize = 12;
/// The place of the first field of the redaction panel.
const REDACTION_INPUTS: usize = 13;
/// The place of the first field of the color scheme panel.
const COLOR_SCHEME_INPUTS: usize = 18;
/// The place of the first field of the keystroke HUD panel.
const HUD_INPUTS: usize = 20;
/// The place of the first field of the chapter panel.
const CHAPTER_INPUTS: usize = 30;
/// The place of the first field of the annotation panel.
const ANNOTATION_INPUTS: usize = 33;
/// The place of the first field of the zoom panel.
const ZOOM_INPUTS: usize = 46;

/// A window of the app that a test drives: it renders, it clicks, and it
/// reads the page as text.
struct Window {
    dom: VirtualDom,
    /// The id of each element that got a click listener, in creation order.
    clicks: Vec<ElementId>,
    /// The ids that the newest render created, when it created any.
    newest: Vec<ElementId>,
    /// The click listeners of the first render.
    first_render: Vec<ElementId>,
    /// The id of each element that got a listener, by event name, in creation
    /// order.
    listeners: BTreeMap<String, Vec<ElementId>>,
    /// For each event name, the ids that the newest render created for it.
    newest_listeners: BTreeMap<String, Vec<ElementId>>,
    /// The Apply Speed button, when a test noted it.
    apply: Option<ElementId>,
    /// The Skip to End, Accelerate, and Summarize buttons, when a test noted them.
    fast_forward_buttons: Option<[ElementId; 3]>,
    /// The Compress Idle Time button, when a test noted it.
    compress: Option<ElementId>,
    /// The Apply Redaction button, when a test noted it.
    redact: Option<ElementId>,
    /// The Apply Color Scheme button, when a test noted it.
    apply_color: Option<ElementId>,
    /// The Add Keystroke HUD button, when a test noted it.
    add_hud: Option<ElementId>,
    /// The Play and Pause button, when a test noted it.
    play: Option<ElementId>,
    /// The Stop button, when a test noted it.
    stop: Option<ElementId>,
    /// The Pause Tool button of the timeline, when a test noted it.
    pause_tool: Option<ElementId>,
    /// The Zoom in button of the timeline, when a test noted it.
    zoom_in: Option<ElementId>,
    /// The changes that the newest render sent to the webview.
    sent: Vec<Mutation>,
}

impl Window {
    /// Builds the app with the services of `fakes` and renders it once.
    fn open(fakes: &Fakes) -> Self {
        Self::of(VirtualDom::new(App).with_root_context(fakes.services()))
    }

    /// Renders `dom` for the first time.
    fn of(mut dom: VirtualDom) -> Self {
        static CONVERTER: Once = Once::new();
        CONVERTER.call_once(|| {
            dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        });
        let edits = dom.rebuild_to_vec().edits;
        let mut window = Self {
            dom,
            clicks: Vec::new(),
            newest: Vec::new(),
            first_render: Vec::new(),
            listeners: BTreeMap::new(),
            newest_listeners: BTreeMap::new(),
            apply: None,
            fast_forward_buttons: None,
            compress: None,
            redact: None,
            apply_color: None,
            add_hud: None,
            play: None,
            stop: None,
            pause_tool: None,
            zoom_in: None,
            sent: Vec::new(),
        };
        window.note_listeners(&edits);
        window.first_render = window.clicks.clone();
        window
    }

    /// Keeps the id of each new listener in `edits`, by event name, and the id
    /// of each new click listener in `clicks`.
    fn note_listeners(&mut self, edits: &[Mutation]) {
        let mut created_by_name: BTreeMap<String, Vec<ElementId>> = BTreeMap::new();
        for edit in edits {
            if let Mutation::NewEventListener { name, id } = edit {
                created_by_name.entry(name.clone()).or_default().push(*id);
            }
        }
        for (name, ids) in created_by_name {
            self.listeners.entry(name.clone()).or_default().extend(&ids);
            self.newest_listeners.insert(name, ids);
        }
        let created: Vec<ElementId> = edits
            .iter()
            .filter_map(|edit| match edit {
                Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
                _ => None,
            })
            .collect();
        if !created.is_empty() {
            self.clicks.extend(&created);
            self.newest = created;
        }
    }

    /// Renders what is dirty.
    fn render(&mut self) {
        let edits = self.dom.render_immediate_to_vec().edits;
        self.note_listeners(&edits);
        self.sent = edits;
    }

    /// The Apply Limits button of the Plugins section. It is the first click
    /// listener of the first render, because the properties panel mounts before
    /// the menu bar.
    fn apply_limits_button(&self) -> ElementId {
        self.first_render[0]
    }

    /// The Download Plugin button of the first render. It comes after the Apply
    /// Limits button.
    fn download_plugin_button(&self) -> ElementId {
        self.first_render[1]
    }

    /// The button of the menu bar at `position`. The first render creates the
    /// click listeners of the menu bar after the buttons of the Plugins section,
    /// in this order: Open Recording, Add Recording, Undo, Redo.
    fn menu_button(&self, position: usize, name: &str) -> ElementId {
        self.first_render
            .get(position + PLUGIN_BUTTONS)
            .copied()
            .unwrap_or_else(|| panic!("no {name} button in {:?}", self.first_render))
    }

    /// The Open Recording button, the first button of the menu bar.
    fn open_button(&self) -> ElementId {
        self.menu_button(0, OPEN_LABEL)
    }

    /// The Add Recording button, the second button of the menu bar.
    fn add_button(&self) -> ElementId {
        self.menu_button(1, ADD_LABEL)
    }

    /// The Undo button, the third button of the menu bar.
    fn undo_button(&self) -> ElementId {
        self.menu_button(2, UNDO_TEXT)
    }

    /// The Redo button, the fourth button of the menu bar.
    fn redo_button(&self) -> ElementId {
        self.menu_button(3, REDO_TEXT)
    }

    /// The Dismiss button. It is the one click listener of the render that showed the banner.
    fn dismiss_button(&self) -> ElementId {
        assert!(self.html().contains("role=\"alert\""), "no banner");
        assert_eq!(
            self.newest.len(),
            1,
            "the banner render made {:?}",
            self.newest
        );
        self.newest[0]
    }

    /// The Export button. It is the first click listener after the listeners of
    /// the first render, because the export bar appears with the first document,
    /// before any banner.
    fn export_button(&self) -> ElementId {
        assert!(self.html().contains(EXPORT_BAR_TAG), "no export bar");
        let clicks = &self.listeners["click"];
        assert!(clicks.len() > self.first_render.len(), "{clicks:?}");
        clicks[self.first_render.len()]
    }

    /// The select of the kind of file. It is the first `change` listener that
    /// the app ever made, because the export bar starts with it, and the other
    /// controls of the bar come after it.
    fn kind_select(&self) -> ElementId {
        assert!(self.html().contains(EXPORT_BAR_TAG), "no export bar");
        self.listeners
            .get("change")
            .and_then(|ids| ids.first().copied())
            .unwrap_or_else(|| panic!("no kind select in {}", self.html()))
    }

    /// The FPS field. It is the first of the `input` listeners that the newest
    /// render of such listeners made, because the FPS field comes before the
    /// resolution field in a bar that shows both.
    fn fps_input(&self) -> ElementId {
        self.newest_listeners
            .get("input")
            .and_then(|ids| ids.first().copied())
            .unwrap_or_else(|| panic!("no FPS field in {}", self.html()))
    }

    /// The ids of the listeners of the event `name` that the newest render of
    /// such listeners created, in creation order.
    fn newest_listeners_of(&self, name: &str) -> Vec<ElementId> {
        self.newest_listeners
            .get(name)
            .cloned()
            .unwrap_or_else(|| panic!("no `{name}` listeners in {}", self.html()))
    }

    /// The FPS field and the Resolution field of the export bar, in this
    /// order. They are the newest `input` listeners after the choice of a
    /// video kind, because only a video kind shows them.
    fn video_fields(&self) -> [ElementId; 2] {
        let inputs = self.newest_listeners_of("input");
        inputs.try_into().unwrap_or_else(|ids: Vec<ElementId>| {
            panic!("expected the FPS and Resolution fields: {ids:?}")
        })
    }

    /// Sends the text to the input element, as if the user typed it, and renders.
    fn type_into(&mut self, id: ElementId, text: &str) {
        self.send_form_event("input", id, text);
    }

    /// Sends the value to the select element, as if the user chose it, and renders.
    fn choose(&mut self, id: ElementId, value: &str) {
        self.send_form_event("change", id, value);
    }

    /// Sends a form event with `value` under the event `name`, and renders.
    fn send_form_event(&mut self, name: &str, id: ElementId, value: &str) {
        let form = SerializedFormData::new(value.to_owned(), vec![]);
        let data = Rc::new(PlatformEventData::new(Box::new(form)));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event(name, event, id);
        self.render();
    }

    /// Whether the start tag of the Export button holds `disabled`.
    fn export_is_disabled(&self) -> bool {
        let page = self.html();
        let (before, _) = page
            .split_once(">Export</button>")
            .unwrap_or_else(|| panic!("no Export button in {page}"));
        let (_, tag) = before.rsplit_once("<button").expect("a button start tag");
        tag.split([' ', '>', '=']).any(|word| word == "disabled")
    }

    /// Sends a click to the element and renders.
    fn click(&mut self, id: ElementId) {
        let data = Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default()));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event("click", event, id);
        self.render();
    }

    /// Sends a key down of `press` to the element, as if the user pressed the
    /// key while the element had the focus, and renders. The answer is true
    /// when a handler prevented the default action of the key.
    fn press(&mut self, id: ElementId, press: &Press) -> bool {
        let data = SerializedKeyboardData::new(
            Key::Character(press.text.to_owned()),
            press.code,
            Location::Standard,
            false,
            press.modifiers,
            false,
        );
        let data = Rc::new(PlatformEventData::new(Box::new(data)));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom
            .runtime()
            .handle_event("keydown", event.clone(), id);
        self.render();
        !event.default_action_enabled()
    }

    /// Sends a key down of `key` to the element with no modifier, as if the
    /// user pressed the key while the element had the focus, and renders. The
    /// answer is true when a handler prevented the default action of the key.
    fn press_named(&mut self, id: ElementId, key: Key) -> bool {
        let data = SerializedKeyboardData::new(
            key,
            Code::Unidentified,
            Location::Standard,
            false,
            Modifiers::empty(),
            false,
        );
        let data = Rc::new(PlatformEventData::new(Box::new(data)));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom
            .runtime()
            .handle_event("keydown", event.clone(), id);
        self.render();
        !event.default_action_enabled()
    }

    /// Sends the pointer event `name` of the primary button at `client_x`, with
    /// `buttons` held, to the area of the ruler and the tracks, and renders.
    fn pointer_on_timeline(&mut self, name: &str, client_x: f64, buttons: u16) {
        self.pointer_on(self.timeline_view(), name, client_x, buttons);
    }

    /// Sends the pointer event `name` of the primary button at `client_x`, with
    /// `buttons` held, to the element, and renders.
    fn pointer_on(&mut self, id: ElementId, name: &str, client_x: f64, buttons: u16) {
        let data = Rc::new(PlatformEventData::new(Box::new(pointer_data(
            client_x, buttons, 0,
        ))));
        let event = dioxus::prelude::Event::new(data as Rc<dyn Any>, true);
        self.dom.runtime().handle_event(name, event, id);
        self.render();
    }

    /// The area of the tracks of the timeline: the element of the rows. It has
    /// the second pointer down listener after the view, because Dioxus creates
    /// the listeners of the template in document order: the view, the scroll
    /// container, and the rows. A press on it that no clip takes starts a
    /// selection.
    fn timeline_tracks(&self) -> ElementId {
        let view = self.timeline_view();
        self.listeners["pointerdown"]
            .iter()
            .copied()
            .filter(|id| *id != view)
            .nth(1)
            .expect("an area of the tracks")
    }

    /// Selects the region from `start` to `end`, in seconds of a project of
    /// `FIXTURE_DURATION` seconds, with a drag on an empty area of a track, and
    /// runs the tasks of the app. The view must show the whole project.
    async fn select_region(&mut self, start: f64, end: f64) {
        let tracks = self.timeline_tracks();
        self.pointer_on(tracks, "pointerdown", timeline_x(start), 1);
        self.pointer_on_timeline("pointermove", timeline_x(end), 1);
        self.pointer_on_timeline("pointerup", timeline_x(end), 0);
        self.settle().await;
    }

    /// The text that the Start, End, and Speed fields of the speed panel show,
    /// read from the page.
    fn speed_field_texts(&self) -> [String; 3] {
        self.field_texts("<h3>Speed</h3>", ">Apply Speed</button>")
    }

    /// The text that the Start, End, Speed, First lines, and Last lines fields
    /// of the fast-forward panel show, read from the page.
    fn fast_forward_field_texts(&self) -> [String; 5] {
        self.field_texts("<h3>Fast-Forward</h3>", ">Skip to End</button>")
    }

    /// The text that each field between `start` and `end` of the page shows.
    fn field_texts<const N: usize>(&self, start: &str, end: &str) -> [String; N] {
        let texts: Vec<String> = text_between(&self.html(), start, end)
            .split("<input")
            .skip(1)
            .map(|input| text_between(input, " value=\"", "\""))
            .collect();
        texts.try_into().unwrap_or_else(|texts: Vec<String>| {
            panic!("the page shows the fields {texts:?} after {start}")
        })
    }

    /// Presses and releases the primary button at `client_x` on the timeline,
    /// as a click on the ruler or on an empty area of a track, and renders.
    fn click_timeline_at(&mut self, client_x: f64) {
        self.pointer_on_timeline("pointerdown", client_x, 1);
        self.pointer_on_timeline("pointerup", client_x, 0);
    }

    /// Seeks `seconds` of the timeline of a project of `FIXTURE_DURATION`
    /// seconds with a click, in the view of the whole project before its
    /// first resize.
    fn seek(&mut self, seconds: f64) {
        self.click_timeline_at(timeline_x(seconds));
    }

    /// The style of the content of the first track: its scroll.
    fn content_style(&self) -> String {
        text_between(&self.html(), "class=\"timeline-content\" style=\"", "\"")
    }

    /// The area of the ruler and the tracks of the timeline: the one element
    /// with a wheel listener.
    fn timeline_view(&self) -> ElementId {
        let wheels = &self.listeners["wheel"];
        let [view] = wheels[..] else {
            panic!("the page has the wheel listeners {wheels:?}")
        };
        view
    }

    /// The change listeners that the open render created beside the kind
    /// select of the export bar, in creation order: the five menus of the
    /// color scheme panel, then the theme menu of the preview toolbar. The
    /// properties panel mounts before the preview toolbar. The menus of the
    /// redaction panel take input listeners, so `open_inputs` holds them.
    fn open_changes(&self) -> [ElementId; 6] {
        let kind = self.kind_select();
        let others: Vec<ElementId> = self.listeners["change"]
            .iter()
            .copied()
            .filter(|id| *id != kind)
            .collect();
        others.try_into().unwrap_or_else(|ids: Vec<ElementId>| {
            panic!("the page has the menus {ids:?} beside the kind select")
        })
    }

    /// The theme menu of the preview toolbar.
    fn theme_menu(&self) -> ElementId {
        self.open_changes()[5]
    }

    /// The five menus of the color scheme panel, in page order: the target
    /// theme, the default colors, the cube, the grayscale, and the truecolor.
    fn color_menus(&self) -> [ElementId; 5] {
        let [theme, colors, cube, grayscale, truecolor, _] = self.open_changes();
        [theme, colors, cube, grayscale, truecolor]
    }

    /// The input listeners that the open render of one recording created, in
    /// creation order: the Start, End, and Speed fields of the speed panel,
    /// then the five fields of the fast-forward panel, then the four fields of
    /// the idle panel, then the field of the pause panel for the next pause,
    /// then the Find, Pattern, Replace with, Replacement text,
    /// and Events fields of the redaction panel, then the Start and End fields
    /// of the color scheme panel, then the ten fields of the keystroke HUD
    /// panel, then the time, the label, and the search fields of the chapter
    /// panel, then the Start, Duration, Kind, and Transition fields of the
    /// annotation panel, and its Fade time, Text, Position, Row, Column,
    /// Background, Text color, Font scale, and Corner radius fields, then the
    /// eight fields of the zoom panel, from the last one to the first one. An
    /// export bar that shows no video settings has no `input` listener.
    ///
    /// The fields of the Plugins section come from the first render, thus they
    /// are not in this list.
    fn open_inputs(&self) -> [ElementId; 54] {
        self.listeners
            .get("input")
            .map(|inputs| inputs[PLUGIN_INPUTS..].to_vec())
            .unwrap_or_default()
            .try_into()
            .unwrap_or_else(|ids: Vec<ElementId>| panic!("the page has the inputs {ids:?}"))
    }

    /// The `N` input listeners of `open_inputs` from the place `first` on.
    fn open_inputs_at<const N: usize>(&self, first: usize) -> [ElementId; N] {
        let inputs = self.open_inputs();
        inputs
            .get(first..first + N)
            .and_then(|group| group.try_into().ok())
            .unwrap_or_else(|| panic!("no {N} inputs from {first} in {inputs:?}"))
    }

    /// The Start, End, and Speed fields of the speed panel, in this order.
    fn speed_fields(&self) -> [ElementId; 3] {
        self.open_inputs_at(SPEED_INPUTS)
    }

    /// The Start, End, Speed, First lines, and Last lines fields of the
    /// fast-forward panel, in this order.
    fn fast_forward_fields(&self) -> [ElementId; 5] {
        self.open_inputs_at(FAST_FORWARD_INPUTS)
    }

    /// The four fields of the idle panel, in the order of the page. They come
    /// after the five fields of the fast-forward panel.
    fn idle_fields(&self) -> [ElementId; 4] {
        self.open_inputs_at(IDLE_INPUTS)
    }

    /// The field of the pause panel for the duration of the next pause. It
    /// comes after the four fields of the idle panel.
    fn next_pause_field(&self) -> ElementId {
        let [field] = self.open_inputs_at(PAUSE_INPUTS);
        field
    }

    /// The Find, Pattern, Replace with, Replacement text, and Events fields,
    /// in this order. They come after the field of the pause panel.
    fn redaction_fields(&self) -> [ElementId; 5] {
        self.open_inputs_at(REDACTION_INPUTS)
    }

    /// The Start and End fields of the color scheme panel, in this order. They
    /// come after the five fields of the redaction panel.
    fn color_fields(&self) -> [ElementId; 2] {
        self.open_inputs_at(COLOR_SCHEME_INPUTS)
    }

    /// The fields of the keystroke HUD panel, in page order: Start, End,
    /// Position, Duration, Fade, Theme, and the Text, Accent, Background, and
    /// Border color wells.
    fn hud_fields(&self) -> [ElementId; 10] {
        self.open_inputs_at(HUD_INPUTS)
    }

    /// The time, the label, and the search fields of the chapter panel, in
    /// this order.
    fn chapter_fields(&self) -> [ElementId; 3] {
        self.open_inputs_at(CHAPTER_INPUTS)
    }

    /// The text fields and the text area of the annotation panel: the Start,
    /// Duration, Text, Font scale, Corner radius, Fade time, Row, and Column
    /// fields. The color wells and the Kind, Position, and Transition menus are
    /// not in this list.
    fn annotation_fields(&self) -> [ElementId; 8] {
        let [start, duration, _, _, fade, text, _, row, column, _, _, font_scale, corner_radius] =
            self.open_inputs_at(ANNOTATION_INPUTS);
        [
            start,
            duration,
            text,
            font_scale,
            corner_radius,
            fade,
            row,
            column,
        ]
    }

    /// The Background and the Text color wells of the annotation panel.
    fn annotation_color_wells(&self) -> [ElementId; 2] {
        let [_, _, _, _, _, _, _, _, _, background, foreground, ..]: [ElementId; 13] =
            self.open_inputs_at(ANNOTATION_INPUTS);
        [background, foreground]
    }

    /// The fields of the zoom panel: Transition time, Last column, First column,
    /// Last row, First row, Level, Duration, and Start, in this order.
    fn zoom_fields(&self) -> [ElementId; 8] {
        self.open_inputs_at(ZOOM_INPUTS)
    }

    /// The Compress Idle Time button. `open_recording` noted it.
    fn compress_button(&self) -> ElementId {
        self.compress.expect("a window with an idle panel")
    }

    /// Fills the four fields of the idle panel and clicks Compress Idle Time.
    fn compress_idle(&mut self, threshold: &str, compress_to: &str, top: &str, bottom: &str) {
        let fields = self.idle_fields();
        for (field, text) in fields
            .into_iter()
            .zip([threshold, compress_to, top, bottom])
        {
            self.type_into(field, text);
        }
        self.click(self.compress_button());
    }

    /// The click listeners that the render of a load creates beside the Export
    /// button of the export bar, in creation order: Move Earlier and Move Later
    /// of the one clip of the clip list, Apply Speed of the speed panel, Skip to
    /// End, Accelerate, and Summarize of the fast-forward panel, Compress Idle
    /// Time of the idle panel, Apply Redaction of the redaction panel, Apply
    /// Color Scheme of the color scheme panel, Add Keystroke HUD of the
    /// keystroke HUD panel, Add Chapter of the chapter panel, Add Annotation and
    /// the three presets of the annotation panel, Add Zoom of the zoom panel, the
    /// Add Track, Cut, Pause Tool, Zoom out, Zoom in, and Fit buttons of the timeline, then Play and Stop of
    /// the preview toolbar. The properties panel mounts before the timeline, and
    /// the timeline before the preview toolbar, as for the input listeners. Each more clip adds the two
    /// buttons of its row, and a recording with chapters adds the buttons of its
    /// rows, thus this list is for a recording with one clip and no chapter.
    fn load_buttons(&self) -> [ElementId; 24] {
        let export = self.export_button();
        let buttons: Vec<ElementId> = self
            .newest
            .iter()
            .copied()
            .filter(|id| *id != export)
            .collect();
        buttons
            .try_into()
            .unwrap_or_else(|ids: Vec<ElementId>| panic!("the load made the buttons {ids:?}"))
    }

    /// The Apply Redaction button. `open_recording` noted it.
    fn redact_button(&self) -> ElementId {
        self.redact.expect("a window with an open recording")
    }

    /// Fills the five fields of the redaction panel and clicks Apply Redaction.
    fn apply_redaction(
        &mut self,
        find: &str,
        pattern: &str,
        replace: &str,
        replacement: &str,
        events: &str,
    ) {
        let fields = self.redaction_fields();
        for (field, text) in fields
            .into_iter()
            .zip([find, pattern, replace, replacement, events])
        {
            self.type_into(field, text);
        }
        self.click(self.redact_button());
    }

    /// Notes the Apply Speed, Skip to End, Accelerate, Summarize, Compress
    /// Idle Time, Apply Redaction, Apply Color Scheme, Add Keystroke HUD, Pause
    /// Tool, Zoom in, Play, and Stop buttons of the render of an open recording.
    /// `Window::load_buttons` gives their order, thus the recording must hold
    /// one clip and no chapter. The speed panel, the fast-forward panel, the
    /// idle panel, and the redaction panel come in the order of the page.
    fn note_open_buttons(&mut self) {
        let page = self.html();
        let labels = [
            APPLY_SPEED_LABEL,
            SKIP_TO_END_LABEL,
            APPLY_IDLE_LABEL,
            APPLY_REDACTION_LABEL,
        ]
        .map(|label| page.find(label));
        assert!(
            matches!(
                labels,
                [Some(speed), Some(skip), Some(idle), Some(redact)]
                    if speed < skip && skip < idle && idle < redact
            ),
            "the page does not hold {APPLY_SPEED_LABEL}, then {SKIP_TO_END_LABEL}, then {APPLY_IDLE_LABEL}, then {APPLY_REDACTION_LABEL}: {page}"
        );
        let [_, _, apply, skip, accelerate, summarize, compress, redact, apply_color, add_hud, _, _, _, _, _, _, _, _, pause_tool, _, zoom_in, _, play, stop] =
            self.load_buttons();
        self.apply = Some(apply);
        self.fast_forward_buttons = Some([skip, accelerate, summarize]);
        self.compress = Some(compress);
        self.redact = Some(redact);
        self.apply_color = Some(apply_color);
        self.add_hud = Some(add_hud);
        self.pause_tool = Some(pause_tool);
        self.zoom_in = Some(zoom_in);
        self.play = Some(play);
        self.stop = Some(stop);
    }

    /// The Apply Speed button. `open_recording` noted it.
    fn apply_button(&self) -> ElementId {
        self.apply.expect("a window with an open recording")
    }

    /// The button of the fast-forward panel. `open_recording` noted it.
    fn fast_forward_button(&self, button: FastForwardButton) -> ElementId {
        let [skip, accelerate, summarize] = self
            .fast_forward_buttons
            .expect("a window with an open recording");
        match button {
            FastForwardButton::SkipToEnd => skip,
            FastForwardButton::Accelerate => accelerate,
            FastForwardButton::Summarize => summarize,
        }
    }

    /// The Apply Color Scheme button. `open_recording` noted it.
    fn apply_color_button(&self) -> ElementId {
        self.apply_color.expect("a window with an open recording")
    }

    /// The Add Keystroke HUD button. `open_recording` noted it.
    fn add_hud_button(&self) -> ElementId {
        self.add_hud.expect("a window with an open recording")
    }

    /// The Add Chapter button of the render of a recording with no chapter.
    fn add_chapter_button(&self) -> ElementId {
        let [_, _, _, _, _, _, _, _, _, _, add, ..] = self.load_buttons();
        add
    }

    /// The Add Annotation button of the render of a recording with no chapter.
    fn add_annotation_button(&self) -> ElementId {
        let [_, _, _, _, _, _, _, _, _, _, _, add, ..] = self.load_buttons();
        add
    }

    /// Fills the ten fields of the keystroke HUD panel with `text`, and clicks
    /// Add Keystroke HUD.
    fn add_keystroke_hud(&mut self, text: &HudText) {
        for (field, value) in self.hud_fields().into_iter().zip(text.values()) {
            self.type_into(field, value);
        }
        self.click(self.add_hud_button());
    }

    /// The Play and Pause button. `open_recording` noted it.
    fn play_button(&self) -> ElementId {
        self.play.expect("a window with an open recording")
    }

    /// The Stop button. `open_recording` noted it.
    fn stop_button(&self) -> ElementId {
        self.stop.expect("a window with an open recording")
    }

    /// The Pause Tool button of the timeline. `open_recording` noted it.
    fn pause_tool_button(&self) -> ElementId {
        self.pause_tool.expect("a window with an open recording")
    }

    /// The Zoom in button of the timeline. `open_recording` noted it.
    fn zoom_in_button(&self) -> ElementId {
        self.zoom_in.expect("a window with an open recording")
    }

    /// The style of the first clip block of the timeline: its place and its
    /// width, which show the zoom and the scroll.
    fn clip_style(&self) -> String {
        text_between(&self.html(), "class=\"timeline-clip\" style=\"", "\"")
    }

    /// The label of the Play and Pause button, read from the page.
    fn play_label(&self) -> String {
        text_between(&self.html(), TRANSPORT_START, "</button>")
    }

    /// The time readout of the preview toolbar, read from the page.
    fn readout(&self) -> String {
        text_between(&self.html(), READOUT_START, "</span>")
    }

    /// The Remove button of the row that the newest render added.
    fn remove_button(&self) -> ElementId {
        assert_eq!(self.newest.len(), 1, "the render made {:?}", self.newest);
        self.newest[0]
    }

    /// Fills the three fields and clicks Apply Speed.
    fn apply_speed(&mut self, start: &str, end: &str, speed: &str) {
        let [start_field, end_field, speed_field] = self.speed_fields();
        self.type_into(start_field, start);
        self.type_into(end_field, end);
        self.type_into(speed_field, speed);
        self.click(self.apply_button());
    }

    /// Fills the Start and End fields of the fast-forward panel and clicks
    /// `button`. The other fields keep their text.
    fn fast_forward(&mut self, button: FastForwardButton, start: &str, end: &str) {
        let [start_field, end_field, ..] = self.fast_forward_fields();
        self.type_into(start_field, start);
        self.type_into(end_field, end);
        self.click(self.fast_forward_button(button));
    }

    /// Fills the two fields, chooses the five menus, and clicks Apply Color
    /// Scheme. `menus` holds the values of the theme, the default colors, the
    /// cube, the grayscale, and the truecolor menus, in this order.
    fn apply_color_scheme(&mut self, start: &str, end: &str, menus: [&str; 5]) {
        let [start_field, end_field] = self.color_fields();
        self.type_into(start_field, start);
        self.type_into(end_field, end);
        for (menu, value) in self.color_menus().into_iter().zip(menus) {
            self.choose(menu, value);
        }
        self.click(self.apply_color_button());
    }

    /// Runs the tasks of the app until they have no more work, and renders
    /// after each round. Each wait has a bound. A run of the analyzers on its
    /// thread gives no work until it ends, thus this wait can end before it.
    ///
    /// # Panics
    /// When the analyzers run.
    async fn settle(&mut self) {
        assert!(
            !self.html().contains(ANALYZERS_RUN),
            "`settle` does not wait for the end of a run of the analyzers"
        );
        for _ in 0..MAX_SETTLE_ROUNDS {
            if tokio::time::timeout(SETTLE_ROUND_TIMEOUT, self.dom.wait_for_work())
                .await
                .is_err()
            {
                return;
            }
            self.render();
        }
    }

    /// The page as text.
    fn html(&self) -> String {
        dioxus_ssr::render(&self.dom)
    }

    /// Whether the start tag of the Open Recording button holds `disabled`.
    fn open_is_disabled(&self) -> bool {
        self.button_is_disabled(OPEN_LABEL)
    }

    /// Whether the start tag of the button with the text `label` holds `disabled`.
    fn button_is_disabled(&self, label: &str) -> bool {
        let page = self.html();
        let (before, _) = page
            .split_once(&format!(">{label}</button>"))
            .unwrap_or_else(|| panic!("no {label} button in {page}"));
        let (_, tag) = before.rsplit_once("<button").expect("a button start tag");
        tag.split([' ', '>', '=']).any(|word| word == "disabled")
    }

    /// Whether the Undo button and the Redo button are disabled, in this order.
    fn history_disabled(&self) -> [bool; 2] {
        [UNDO_TEXT, REDO_TEXT].map(|label| self.button_is_disabled(label))
    }

    /// Whether the start tag of the input after the text `label` holds `disabled`.
    fn field_is_disabled(&self, label: &str) -> bool {
        let page = self.html();
        let (_, after) = page
            .split_once(&format!(">{label}<input"))
            .unwrap_or_else(|| panic!("no field {label} in {page}"));
        let (tag, _) = after.split_once('>').expect("an input start tag");
        tag.split([' ', '/', '=']).any(|word| word == "disabled")
    }
}

#[test]
fn app_with_no_recording_shows_the_empty_regions() {
    let page = render_empty_app();
    assert!(page.contains(OPEN_LABEL), "{page}");
    assert!(
        page.contains("Open a recording to preview it here"),
        "{page}"
    );
    assert!(page.contains("Properties"), "{page}");
    assert_eq!(page.matches("No recording loaded").count(), 2, "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[test]
fn app_renders_the_style_sheet_first() {
    let page = render_empty_app();
    assert!(page.contains(".app-layout"), "{page}");
    assert!(
        page.find("<style")
            .is_some_and(|at| at < page.find("menu-bar\"").unwrap_or(0)),
        "{page}"
    );
}

/// Each selector of each rule of the style sheet, with its spaces made single.
/// The text of a comment is not a selector.
fn each_style_selector() -> BTreeSet<String> {
    let uncommented: String = STYLE
        .split("/*")
        .enumerate()
        .map(|(at, part)| match at {
            0 => part,
            _ => part.split_once("*/").map_or("", |(_, after)| after),
        })
        .collect();
    uncommented
        .split('}')
        .filter_map(|rule| rule.split_once('{').map(|(selectors, _)| selectors))
        .flat_map(|selectors| selectors.split(','))
        .map(|selector| selector.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|selector| !selector.is_empty())
        .collect()
}

/// A field of a panel that holds an input or a menu gets a rule of the style
/// sheet for that control. Else the control shows the default white style of
/// the webview.
#[tokio::test]
async fn each_control_of_a_field_has_a_rule_of_the_style_sheet() {
    let page = open_recording().await.html();
    let selectors = each_style_selector();
    let mut controls = 0;
    let mut unstyled = Vec::new();
    for label in page.split("<label class=\"").skip(1) {
        let (class, rest) = label.split_once('"').expect("a closed class attribute");
        let body = rest.split_once("</label>").map_or(rest, |(body, _)| body);
        for control in ["input", "select"] {
            if body.contains(&format!("<{control}")) {
                controls += 1;
                let styled = class
                    .split_whitespace()
                    .any(|one| selectors.contains(&format!(".{one} {control}")));
                if !styled {
                    unstyled.push(format!(".{class} {control}"));
                }
            }
        }
    }
    assert!(controls > 0, "no field holds a control in {page}");
    assert!(unstyled.is_empty(), "no rule for {unstyled:?}");
}

#[test]
fn properties_show_the_metadata() {
    let loaded = fixture();
    let loaded = LoadedRecording {
        metadata: RecordingMetadata {
            file_path: FIXTURE_PATH.into(),
            title: "Metadata Title".into(),
            command: "ls -la".into(),
            duration: 125.5,
            event_count: 7,
            width: 80,
            height: 24,
            timestamp: METADATA_TIMESTAMP,
        },
        ..loaded
    };
    let page = render_panels(loaded);
    let recorded = format_recorded(METADATA_TIMESTAMP);
    let rows = [
        metadata_row("Title", "Metadata Title", None),
        metadata_row("Command", "ls -la", None),
        metadata_row("Duration", "2m 5.5s", None),
        metadata_row("Events", "7", None),
        metadata_row("Size", "80x24", None),
        metadata_row("Recorded", &recorded, None),
        metadata_row("File", "demo.json", Some(FIXTURE_PATH)),
    ];
    for row in rows {
        assert!(page.contains(&row), "{row} missing in {page}");
    }
}

#[test]
fn properties_show_untitled_for_an_empty_title() {
    let mut recording = fixture();
    recording.metadata.title = String::new();
    let page = render_panels(recording);
    assert!(page.contains("(untitled)"), "{page}");
}

#[test]
fn properties_show_the_file_name_of_a_windows_path() {
    let mut recording = fixture();
    recording.metadata.file_path = r"C:\Users\test\recordings\demo.json".into();
    let page = render_panels(recording);
    assert!(page.contains(">demo.json<"), "{page}");
}

#[test]
fn timeline_shows_the_event_count_and_the_duration() {
    let page = render_panels(fixture());
    assert!(page.contains("42 events"), "{page}");
    assert!(page.contains("class=\"timeline-clip\""), "{page}");
    assert!(!page.contains("coming in #150"), "{page}");
}

#[test]
fn timeline_rounds_the_duration_to_tenths() {
    for (seconds, expected) in [(125.5, "2m 5.5s"), (59.96, "1m 0.0s")] {
        let mut recording = fixture();
        recording.recording.duration = seconds;
        let page = render_panels(recording);
        assert!(
            page.contains(&format!("| {expected}")),
            "{expected} missing in {page}"
        );
    }
}

#[test]
fn timeline_reads_the_project_of_the_editor() {
    let trim = Edit::TrimClip {
        id: ClipId(1),
        in_point: Seconds::new(1.0).expect("a time"),
        out_point: Seconds::new(2.0).expect("a time"),
    };
    let page = render_edited_panels(fixture(), vec![trim]);
    assert!(page.contains("10 events | 0m 1.0s"), "{page}");
}

#[test]
fn preview_draws_the_terminal_at_time_zero() {
    let page = render_panels(fixture());
    assert!(page.contains("--columns:120;--rows:40"), "{page}");
    assert!(page.contains(">x</span>"), "{page}");
    assert!(page.contains("terminal-row"), "{page}");
    assert!(!page.contains("coming in #151"), "{page}");
}

fn picked() -> Answer<Option<PathBuf>> {
    Answer::Ready(Some(PathBuf::from(PICKED_PATH)))
}

/// The message of the banner for a file that does not exist.
const NOT_FOUND_BANNER: &str = "Failed to open recording: File not found: /tmp/demo.json";

fn not_found() -> Answer<LoadResult> {
    Answer::Ready(Err(NleError::FileNotFound(PICKED_PATH.into())))
}

#[tokio::test]
async fn app_with_no_recording_has_an_enabled_open_button_and_no_dialog() {
    let fakes = Fakes::new();
    let window = Window::open(&fakes);
    assert!(!window.open_is_disabled(), "{}", window.html());
    // Apply Limits, Download Plugin, Open Recording, Add Recording, Undo, and
    // Redo.
    assert_eq!(window.first_render.len(), PLUGIN_BUTTONS + 4);
    assert_eq!((fakes.picks(), fakes.loads().len()), (0, 0));
}

#[tokio::test]
async fn a_picked_recording_loads_and_fills_the_panels() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    let page = window.html();
    assert_eq!(fakes.loads(), vec![PathBuf::from(PICKED_PATH)]);
    assert!(page.contains("Demo Recording"), "{page}");
    assert!(page.contains("42 events | 1m 5.3s"), "{page}");
    assert!(!window.open_is_disabled(), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_cancelled_dialog_loads_nothing() {
    let fakes = Fakes::new().pick(Answer::Ready(None));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    let page = window.html();
    assert_eq!((fakes.picks(), fakes.loads().len()), (1, 0));
    assert!(!window.open_is_disabled(), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert_eq!(page.matches("No recording loaded").count(), 2, "{page}");
}

#[tokio::test]
async fn a_failed_load_shows_the_banner_until_it_is_dismissed() {
    let fakes = Fakes::new().pick(picked()).load(not_found());
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    let page = window.html();
    assert!(page.contains("role=\"alert\""), "{page}");
    assert!(page.contains(NOT_FOUND_BANNER), "{page}");
    assert!(!window.open_is_disabled(), "{page}");
    window.click(window.dismiss_button());
    window.settle().await;
    assert!(
        !window.html().contains("role=\"alert\""),
        "{}",
        window.html()
    );
}

#[tokio::test]
async fn the_button_stays_disabled_while_the_dialog_is_open() {
    let (answer, pending) = Answer::later();
    let fakes = Fakes::new().pick(pending);
    let mut window = Window::open(&fakes);
    let button = window.open_button();
    window.click(button);
    window.settle().await;
    assert!(window.open_is_disabled(), "{}", window.html());
    window.click(button);
    window.settle().await;
    assert_eq!(fakes.picks(), 1);
    answer.send(None).expect("the dialog future waits");
    window.settle().await;
    assert!(!window.open_is_disabled(), "{}", window.html());
    assert_eq!((fakes.picks(), fakes.loads().len()), (1, 0));
}

#[tokio::test]
async fn the_button_stays_disabled_while_the_recording_loads() {
    let (answer, pending) = Answer::later();
    let fakes = Fakes::new().pick(picked()).load(pending);
    let mut window = Window::open(&fakes);
    let button = window.open_button();
    window.click(button);
    window.settle().await;
    assert!(window.open_is_disabled(), "{}", window.html());
    assert_eq!((fakes.picks(), fakes.loads().len()), (1, 1));
    window.click(button);
    window.settle().await;
    assert_eq!((fakes.picks(), fakes.loads().len()), (1, 1));
    answer.send(Ok(fixture())).expect("the load future waits");
    window.settle().await;
    let page = window.html();
    assert!(!window.open_is_disabled(), "{page}");
    assert!(page.contains("Demo Recording"), "{page}");
}

#[tokio::test]
async fn a_failed_load_keeps_the_open_recording() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(not_found());
    let mut window = Window::open(&fakes);
    for _ in 0..2 {
        window.click(window.open_button());
        window.settle().await;
    }
    let page = window.html();
    assert!(page.contains(NOT_FOUND_BANNER), "{page}");
    assert!(page.contains("Demo Recording"), "{page}");
    assert!(page.contains("42 events | 1m 5.3s"), "{page}");
}

#[tokio::test]
async fn a_recording_that_cannot_become_a_project_shows_the_banner() {
    let mut loaded = fixture();
    loaded.recording.duration = -1.0;
    let fakes = Fakes::new().pick(picked()).load(Answer::Ready(Ok(loaded)));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    let page = window.html();
    assert!(
        page.contains(
            "Failed to open recording: Invalid time: -1 (a time must be finite and not below zero)"
        ),
        "{page}"
    );
    assert_eq!(page.matches("No recording loaded").count(), 2, "{page}");
}

#[tokio::test]
async fn a_load_after_an_error_removes_the_banner() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(not_found())
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    assert!(
        window.html().contains("role=\"alert\""),
        "{}",
        window.html()
    );
    window.click(window.open_button());
    window.settle().await;
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(page.contains("Demo Recording"), "{page}");
}

#[test]
fn properties_of_an_open_document_show_the_chapter_panel() {
    let page = render_panels(fixture());
    assert!(page.contains("class=\"chapters-panel\""), "{page}");
    assert!(page.contains(">Chapters<"), "{page}");
    assert!(page.contains("No chapters yet"), "{page}");
}

#[test]
fn properties_of_an_open_document_show_the_annotation_panel() {
    let page = render_panels(fixture());
    assert!(page.contains("class=\"annotations-panel\""), "{page}");
    assert!(page.contains(">Annotations<"), "{page}");
    assert!(page.contains("No annotations yet"), "{page}");
}

#[test]
fn properties_of_an_open_document_show_the_zoom_panel() {
    let page = render_panels(fixture());
    assert!(page.contains("class=\"zooms-panel\""), "{page}");
    assert!(page.contains(">Zooms<"), "{page}");
    assert!(page.contains("No zooms yet"), "{page}");
}

#[test]
fn properties_with_no_recording_show_no_chapter_panel() {
    let page = render_empty_app();
    assert!(!page.contains("class=\"chapters-panel\""), "{page}");
}

#[tokio::test]
async fn a_failed_chapter_action_shows_the_banner_and_a_good_one_removes_it() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    assert!(
        !window.html().contains("role=\"alert\""),
        "{}",
        window.html()
    );
    let add = window.add_chapter_button();
    let [time, label, _] = window.chapter_fields();
    window.click(add);
    let page = window.html();
    assert!(page.contains("role=\"alert\""), "{page}");
    assert!(
        page.contains("Failed to change the chapters: the time is empty"),
        "{page}"
    );
    window.type_into(time, "5");
    window.type_into(label, "Intro");
    window.click(add);
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(
        page.contains("<span class=\"chapter-label\">Intro</span>"),
        "{page}"
    );
}

#[tokio::test]
async fn a_second_recording_starts_the_chapter_panel_with_no_edit_and_no_search() {
    let mut second = fixture();
    second.recording.title = "Second Recording".into();
    second.metadata.title = "Second Recording".into();
    second.recording.chapters = vec![Chapter {
        time: 1.0,
        label: "Setup".into(),
    }];
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(second)));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    let add = window.add_chapter_button();
    let [time, label, search] = window.chapter_fields();
    window.type_into(time, "5");
    window.type_into(label, "Intro");
    window.click(add);
    // The render of the new row created its Edit button first.
    let edit = window.newest[0];
    window.click(edit);
    window.type_into(search, "intro");
    assert!(
        window.html().contains(">Save Chapter<"),
        "{}",
        window.html()
    );

    window.click(window.open_button());
    window.settle().await;

    let page = window.html();
    assert!(page.contains("Second Recording"), "{page}");
    assert!(page.contains(">Add Chapter<"), "{page}");
    assert!(!page.contains(">Save Chapter<"), "{page}");
    assert!(
        page.contains("<span class=\"chapter-label\">Setup</span>"),
        "{page}"
    );
}

#[tokio::test]
async fn a_second_recording_starts_the_zoom_panel_with_an_empty_form() {
    let mut second = fixture();
    second.recording.title = "Second Recording".into();
    second.metadata.title = "Second Recording".into();
    let fakes = fakes_with_recording()
        .pick(picked())
        .load(Answer::Ready(Ok(second)));
    let mut window = window_with_recording(&fakes).await;
    let start_text = |window: &Window| {
        let [start, ..] = window.field_texts::<8>("<h3>Zooms</h3>", ">Add Zoom</button>");
        start
    };
    let [.., start] = window.zoom_fields();
    window.type_into(start, "5");
    assert_eq!(start_text(&window), "5", "{}", window.html());

    window.click(window.open_button());
    window.settle().await;

    let page = window.html();
    assert!(page.contains("Second Recording"), "{page}");
    assert_eq!(start_text(&window), "", "{page}");
}

/// The `class` attribute of the export bar. The style sheet in the page names
/// the class too, so the bare class name proves nothing.
const EXPORT_BAR_TAG: &str = "class=\"export-bar\"";
/// The path that the fake save dialog picks.
const EXPORT_PICKED: &str = "/tmp/out";
/// The file that the fake export writes.
const EXPORT_WRITTEN: &str = "/tmp/out.json";

/// A fake script that opens the fixture recording.
fn fakes_with_recording() -> Fakes {
    Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
}

/// Opens a window and loads the fixture recording through `fakes`, whose first
/// dialog and first load open it. The other answers of `fakes` stay for the
/// test.
async fn window_with_recording(fakes: &Fakes) -> Window {
    let mut window = Window::open(fakes);
    window.click(window.open_button());
    window.settle().await;
    window
}

/// The longest that the open of the fixture recording can take before
/// `opening_a_recording_ends_its_render` calls its render endless. The open
/// takes about 0.1 s.
const OPEN_BOUND: Duration = Duration::from_secs(60);

#[test]
fn opening_a_recording_ends_its_render() {
    let (sender, receiver) = std::sync::mpsc::channel();
    // An endless render holds its thread forever. Thus the open runs on a
    // thread of its own, and this thread waits for its page with a bound.
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the open");
        let page = runtime.block_on(async { open_recording().await.html() });
        // The receiver is gone only after a failure of the bound.
        let _ = sender.send(page);
    });
    let page = receiver.recv_timeout(OPEN_BOUND).unwrap_or_else(|error| {
        panic!("the open of a recording did not end its render in {OPEN_BOUND:?}: {error}")
    });
    assert!(page.contains("Demo Recording"), "{page}");
}

#[tokio::test]
async fn an_export_with_the_default_settings_writes_a_recording() {
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), Answer::Ready(Ok(PathBuf::from(EXPORT_WRITTEN))));
    let mut window = window_with_recording(&fakes).await;
    window.click(window.export_button());
    window.settle().await;
    assert_eq!(
        fakes.dialogs(),
        vec![SaveDialog {
            file_name: "demo-edited.json".into(),
            directory: Some(PathBuf::from("/home/user/recordings")),
            filter_name: "Beta recording",
            extensions: &["json"],
        }]
    );
    assert_eq!(
        fakes.export_requests(),
        vec![ExportRequest {
            output_path: PathBuf::from(EXPORT_WRITTEN),
            target: ExportTarget::Recording {
                compress: Some(false)
            },
        }]
    );
    assert_eq!(fakes.export_renders(), vec![fixture().recording]);
    let page = window.html();
    assert!(
        page.contains(
            "<span class=\"export-status\" role=\"status\">Exported to /tmp/out.json</span>"
        ),
        "{page}"
    );
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[test]
fn app_with_no_recording_has_no_export_bar() {
    let page = render_empty_app();
    assert!(!page.contains(EXPORT_BAR_TAG), "{page}");
}

#[tokio::test]
async fn a_video_export_shows_its_progress_and_blocks_a_second_click() {
    let (finish, pending) = Answer::later();
    let stages = vec![
        ExportProgress::Rendering,
        ExportProgress::Writing,
        ExportProgress::Frames {
            done: 30,
            total: 300,
            percent: 10,
        },
    ];
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(stages, pending);
    let mut window = window_with_recording(&fakes).await;
    window.choose(window.kind_select(), "mp4");
    window.type_into(window.fps_input(), "30");
    let button = window.export_button();
    window.click(button);
    window.settle().await;
    assert_eq!(fakes.dialogs()[0].file_name, "demo-edited.mp4");
    let page = window.html();
    assert!(page.contains("<progress"), "{page}");
    assert!(page.contains("value=\"30\""), "{page}");
    assert!(page.contains("max=\"300\""), "{page}");
    assert!(
        page.contains("Step 2 of 2: frame 30 of 300 (10%)"),
        "{page}"
    );
    assert!(window.export_is_disabled(), "{page}");
    window.click(button);
    window.settle().await;
    assert_eq!(
        (fakes.dialogs().len(), fakes.export_requests().len()),
        (1, 1)
    );
    finish
        .send(Ok(PathBuf::from("/tmp/out.mp4")))
        .expect("the export future waits");
    window.settle().await;
    let page = window.html();
    assert!(!page.contains("<progress"), "{page}");
    assert!(page.contains("Exported to /tmp/out.mp4"), "{page}");
    assert!(!window.export_is_disabled(), "{page}");
    assert_eq!(
        fakes.export_requests()[0],
        ExportRequest {
            output_path: PathBuf::from("/tmp/out.mp4"),
            target: ExportTarget::Video {
                theme: Theme::Auto,
                fps: NonZeroU32::new(30),
                resolution: None,
                optimize_web: false,
            },
        }
    );
}

/// The first export outcome that fails.
fn boom() -> Answer<ExportOutcome> {
    Answer::Ready(Err(NleError::ExportError(
        "beta export failed: boom".into(),
    )))
}

#[tokio::test]
async fn a_failed_export_shows_the_banner_until_an_export_works() {
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), boom())
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), Answer::Ready(Ok(PathBuf::from(EXPORT_WRITTEN))));
    let mut window = window_with_recording(&fakes).await;
    let button = window.export_button();
    window.click(button);
    window.settle().await;
    let page = window.html();
    assert!(page.contains("role=\"alert\""), "{page}");
    assert_eq!(
        banner_text(&page).as_deref(),
        Some("Export failed: beta export failed: boom")
    );
    assert!(!page.contains("role=\"status\""), "{page}");
    assert!(!window.export_is_disabled(), "{page}");
    assert!(!page.contains("<progress"), "{page}");
    window.click(button);
    window.settle().await;
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(page.contains("Exported to /tmp/out.json"), "{page}");
}

#[tokio::test]
async fn a_bad_frame_rate_shows_the_banner_and_asks_no_dialog() {
    let fakes = fakes_with_recording();
    let mut window = window_with_recording(&fakes).await;
    window.choose(window.kind_select(), "mp4");
    window.type_into(window.fps_input(), "0");
    window.click(window.export_button());
    window.settle().await;
    let page = window.html();
    assert!(page.contains("role=\"alert\""), "{page}");
    assert!(
        page.contains("Export failed: the frame rate &#34;0&#34; is not a whole number above zero"),
        "{page}"
    );
    assert!(fakes.dialogs().is_empty());
    assert!(!window.export_is_disabled(), "{page}");
}

#[tokio::test]
async fn a_bad_setting_after_a_success_removes_the_status() {
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), Answer::Ready(Ok(PathBuf::from(EXPORT_WRITTEN))));
    let mut window = window_with_recording(&fakes).await;
    window.click(window.export_button());
    window.settle().await;
    assert!(
        window.html().contains("Exported to /tmp/out.json"),
        "{}",
        window.html()
    );
    window.choose(window.kind_select(), "mp4");
    window.type_into(window.fps_input(), "0");
    window.click(window.export_button());
    window.settle().await;
    let page = window.html();
    assert_eq!(page.matches("role=\"alert\"").count(), 1, "{page}");
    assert!(!page.contains("role=\"status\""), "{page}");
    assert_eq!(fakes.dialogs().len(), 1);
}

#[tokio::test]
async fn a_cancelled_save_dialog_exports_nothing() {
    let fakes = fakes_with_recording().dialog(Answer::Ready(None));
    let mut window = window_with_recording(&fakes).await;
    window.click(window.export_button());
    window.settle().await;
    let page = window.html();
    assert_eq!(fakes.dialogs().len(), 1);
    assert!(fakes.export_requests().is_empty());
    assert!(!window.export_is_disabled(), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(!page.contains("role=\"status\""), "{page}");
}

/// The markup of the Theme menu with its label.
const THEME_MARKUP: &str = "<label>Theme<select>";
/// The markup of the FPS field with its label.
const FPS_MARKUP: &str = "<label>FPS<input";
/// The markup of the Resolution field with its label.
const RESOLUTION_MARKUP: &str = "<label>Resolution<input";
/// The markup of the end of the Optimize for web box with its label.
const OPTIMIZE_MARKUP: &str = "/>Optimize for web</label>";
/// The markup of the end of the Compress box with its label.
const COMPRESS_MARKUP: &str = "/>Compress</label>";

/// Whether each of the five controls of the export bar is on the page, in the
/// order Theme, FPS, Resolution, Optimize for web, Compress.
fn shown_controls(page: &str) -> [bool; 5] {
    [
        THEME_MARKUP,
        FPS_MARKUP,
        RESOLUTION_MARKUP,
        OPTIMIZE_MARKUP,
        COMPRESS_MARKUP,
    ]
    .map(|markup| page.contains(markup))
}

#[tokio::test]
async fn each_kind_shows_its_own_controls() {
    let cases: [(&str, [bool; 5]); 5] = [
        ("json", [false, false, false, false, false]),
        ("json-gz", [false, false, false, false, false]),
        ("html", [true, false, false, false, true]),
        ("mp4", [true, true, true, true, false]),
        ("gif", [true, true, true, true, false]),
    ];
    for (key, expected) in cases {
        let fakes = fakes_with_recording();
        let mut window = window_with_recording(&fakes).await;
        window.choose(window.kind_select(), key);
        let page = window.html();
        assert_eq!(
            shown_controls(&page),
            expected,
            "controls of {key} (Theme, FPS, Resolution, Optimize, Compress): {page}"
        );
    }
}

/// Decision D-863-1: only a web page draws the highlights. A video leaves them
/// out, and the export bar says so.
#[tokio::test]
async fn the_export_bar_says_that_a_video_does_not_show_the_highlights() {
    let notice = "<span class=\"export-notice\" role=\"status\">\
                  A video does not show the highlights. Export a web page to show them.</span>";
    let mut window = open_recording().await;
    let add = window.add_annotation_button();
    // The presets come after the Add Annotation button, and the arrow is the last.
    let [_, _, _, _, _, _, _, _, _, _, _, _, _, _, arrow, ..] = window.load_buttons();
    let [start, _, text, ..] = window.annotation_fields();
    let shown = |window: &mut Window| {
        ExportKind::ALL.map(|kind| {
            window.choose(window.kind_select(), kind.key());
            (kind, window.html().contains(notice))
        })
    };

    window.type_into(start, "1");
    window.type_into(text, "Build");
    window.click(add);
    assert!(!window.html().contains("No annotations yet"));
    assert_eq!(
        shown(&mut window),
        ExportKind::ALL.map(|kind| (kind, false))
    );

    window.type_into(start, "1");
    window.click(arrow);
    window.click(add);
    assert_eq!(
        shown(&mut window),
        ExportKind::ALL.map(|kind| (kind, matches!(kind, ExportKind::Mp4 | ExportKind::Gif)))
    );
}

#[tokio::test]
async fn a_web_export_carries_the_theme_and_the_compress_box() {
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(
            Vec::new(),
            Answer::Ready(Ok(PathBuf::from("/tmp/out.html"))),
        );
    let mut window = window_with_recording(&fakes).await;
    window.choose(window.kind_select(), "html");
    // The newest `change` listeners are the Theme menu and the Compress box.
    let listeners = window.newest_listeners_of("change");
    let [theme, compress] = listeners[..] else {
        panic!("expected the Theme menu and the Compress box: {listeners:?}");
    };
    window.choose(theme, "dracula");
    window.choose(compress, "true");
    window.click(window.export_button());
    window.settle().await;
    assert_eq!(
        fakes.export_requests(),
        vec![ExportRequest {
            output_path: PathBuf::from("/tmp/out.html"),
            target: ExportTarget::Web {
                theme: Theme::Dracula,
                compress: true,
            },
        }]
    );
}

#[tokio::test]
async fn a_video_export_carries_the_theme_the_resolution_and_the_optimize_box() {
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), Answer::Ready(Ok(PathBuf::from("/tmp/out.gif"))));
    let mut window = window_with_recording(&fakes).await;
    window.choose(window.kind_select(), "gif");
    // The newest `change` listeners are the Theme menu and the Optimize box,
    // and the newest `input` listeners are the FPS field and the Resolution field.
    let changes = window.newest_listeners_of("change");
    let [theme, optimize] = changes[..] else {
        panic!("expected the Theme menu and the Optimize box: {changes:?}");
    };
    let [_fps, resolution] = window.video_fields();
    window.choose(theme, "monokai");
    window.type_into(resolution, "1280x720");
    window.choose(optimize, "true");
    window.click(window.export_button());
    window.settle().await;
    assert_eq!(
        fakes.export_requests(),
        vec![ExportRequest {
            output_path: PathBuf::from("/tmp/out.gif"),
            target: ExportTarget::Video {
                theme: Theme::Monokai,
                fps: None,
                resolution: Some("1280x720".parse().expect("a valid resolution")),
                optimize_web: true,
            },
        }]
    );
}

#[tokio::test]
async fn open_recording_is_disabled_while_the_save_dialog_shows() {
    let (answer, pending) = Answer::later();
    let fakes = fakes_with_recording().dialog(pending);
    let mut window = window_with_recording(&fakes).await;
    window.click(window.export_button());
    window.settle().await;
    assert!(window.open_is_disabled(), "{}", window.html());
    window.click(window.open_button());
    window.settle().await;
    assert_eq!(fakes.picks(), 1);
    answer.send(None).expect("the dialog future waits");
    window.settle().await;
    assert!(!window.open_is_disabled(), "{}", window.html());
}

#[tokio::test]
async fn open_recording_is_disabled_while_an_export_runs() {
    let (finish, pending) = Answer::later();
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), pending);
    let mut window = window_with_recording(&fakes).await;
    window.click(window.export_button());
    window.settle().await;
    assert!(window.open_is_disabled(), "{}", window.html());
    window.click(window.open_button());
    window.settle().await;
    assert_eq!(fakes.picks(), 1);
    finish
        .send(Ok(PathBuf::from(EXPORT_WRITTEN)))
        .expect("the export future waits");
    window.settle().await;
    assert!(!window.open_is_disabled(), "{}", window.html());
}

#[tokio::test]
async fn export_is_disabled_while_a_second_recording_opens() {
    let (answer, pending) = Answer::later();
    let fakes = fakes_with_recording().pick(pending);
    let mut window = window_with_recording(&fakes).await;
    window.click(window.open_button());
    window.settle().await;
    assert!(window.export_is_disabled(), "{}", window.html());
    window.click(window.export_button());
    window.settle().await;
    assert!(fakes.dialogs().is_empty());
    answer.send(None).expect("the pick future waits");
    window.settle().await;
    assert!(!window.export_is_disabled(), "{}", window.html());
}

// Tests of the Add Recording button.

/// The banner for an added recording whose file does not exist.
const ADD_NOT_FOUND_BANNER: &str = "Failed to add recording: File not found: /tmp/demo.json";

/// A second take of the fixture: 10 events in 5 seconds, with its own title.
fn second_take() -> LoadedRecording {
    let mut loaded = fixture();
    loaded.recording.title = "Second Take".into();
    loaded.recording.duration = 5.0;
    loaded.recording.events.truncate(10);
    loaded.metadata.title = "Second Take".into();
    loaded.metadata.duration = 5.0;
    loaded.metadata.event_count = 10;
    loaded
}

/// The fakes that open the fixture, and then answer one Add Recording with
/// `added`.
fn open_then_add(added: Answer<LoadResult>) -> Fakes {
    fakes_with_recording().pick(picked()).load(added)
}

/// The titles of the clip blocks of the timeline, in the order of the page.
fn clip_titles(page: &str) -> Vec<String> {
    page.split("class=\"timeline-clip\"")
        .skip(1)
        .map(|block| text_between(block, "title=\"", "\""))
        .collect()
}

#[tokio::test]
async fn add_recording_is_disabled_until_a_recording_is_open() {
    let fakes = open_then_add(Answer::Ready(Ok(second_take())));
    let window = Window::open(&fakes);
    assert!(window.button_is_disabled(ADD_LABEL), "{}", window.html());

    let window = window_with_recording(&fakes).await;

    assert!(!window.button_is_disabled(ADD_LABEL), "{}", window.html());
}

#[tokio::test]
async fn an_added_recording_plays_after_the_end_of_the_timeline() {
    let fakes = open_then_add(Answer::Ready(Ok(second_take())));
    let mut window = window_with_recording(&fakes).await;

    window.click(window.add_button());
    window.settle().await;

    let page = window.html();
    assert_eq!(fakes.picks(), 2);
    assert_eq!(fakes.loads(), vec![PathBuf::from(PICKED_PATH); 2]);
    assert!(!page.contains("role=\"alert\""), "{page}");
    // The timeline holds both clips, one after the other.
    assert_eq!(
        clip_titles(&page),
        vec![
            "Demo Recording: 0m 0.0s to 1m 5.3s of the recording",
            "Second Take: 0m 0.0s to 0m 5.0s of the recording",
        ]
    );
    assert!(page.contains("52 events | 1m 10.3s"), "{page}");
    // The rendered recording ends at the end of the second clip.
    assert!(page.contains(&edited_row("1m 10.3s")), "{page}");
    // The properties still show the file that the project came from.
    assert!(
        page.contains(&metadata_row("Title", "Demo Recording", None)),
        "{page}"
    );
}

#[tokio::test]
async fn one_undo_removes_an_added_recording() {
    let fakes = open_then_add(Answer::Ready(Ok(second_take())));
    let mut window = window_with_recording(&fakes).await;
    window.click(window.add_button());
    window.settle().await;

    window.click(window.undo_button());
    window.settle().await;

    let page = window.html();
    assert_eq!(clip_titles(&page).len(), 1, "{page}");
    assert!(page.contains("42 events | 1m 5.3s"), "{page}");
}

#[tokio::test]
async fn a_failed_add_shows_the_banner_and_keeps_the_project() {
    let fakes = open_then_add(not_found());
    let mut window = window_with_recording(&fakes).await;

    window.click(window.add_button());
    window.settle().await;

    let page = window.html();
    assert!(page.contains(ADD_NOT_FOUND_BANNER), "{page}");
    assert_eq!(clip_titles(&page).len(), 1, "{page}");
    assert!(page.contains("42 events | 1m 5.3s"), "{page}");
    assert!(!window.button_is_disabled(ADD_LABEL), "{page}");
}

#[tokio::test]
async fn a_recording_that_cannot_become_a_clip_shows_the_banner() {
    let mut broken = second_take();
    broken.recording.duration = -1.0;
    let fakes = open_then_add(Answer::Ready(Ok(broken)));
    let mut window = window_with_recording(&fakes).await;

    window.click(window.add_button());
    window.settle().await;

    let page = window.html();
    assert!(
        page.contains(
            "Failed to add recording: Invalid time: -1 (a time must be finite and not below zero)"
        ),
        "{page}"
    );
    assert_eq!(clip_titles(&page).len(), 1, "{page}");
}

#[tokio::test]
async fn both_buttons_stay_disabled_while_the_add_dialog_is_open() {
    let (answer, pending) = Answer::later();
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(pending);
    let mut window = window_with_recording(&fakes).await;
    window.click(window.add_button());
    window.settle().await;
    assert!(window.open_is_disabled(), "{}", window.html());
    assert!(window.button_is_disabled(ADD_LABEL), "{}", window.html());
    window.click(window.add_button());
    window.click(window.open_button());
    window.settle().await;
    assert_eq!(fakes.picks(), 2);

    answer.send(None).expect("the dialog future waits");
    window.settle().await;

    assert!(!window.open_is_disabled(), "{}", window.html());
    assert!(!window.button_is_disabled(ADD_LABEL), "{}", window.html());
    assert_eq!(clip_titles(&window.html()).len(), 1);
}

// Tests of the clip list.

/// The rows of the clip list of `page`: the text of each row, and whether its
/// Move Earlier button and its Move Later button are disabled.
fn clip_list(page: &str) -> Vec<(String, bool, bool)> {
    page.split("class=\"clip-row\"")
        .skip(1)
        .map(|row| {
            let text = text_between(row, "class=\"clip-row-text\">", "</span>");
            let disabled: Vec<bool> = row
                .split("<button")
                .skip(1)
                .take(2)
                .map(|tag| {
                    let (start, _) = tag.split_once('>').expect("a button start tag");
                    start.split([' ', '=']).any(|word| word == "disabled")
                })
                .collect();
            let [earlier, later] = disabled[..] else {
                panic!("a row with the buttons {disabled:?}: {row}")
            };
            (text, earlier, later)
        })
        .collect()
}

/// The row of the clip list with `text` and the disabled states of its
/// Move Earlier and Move Later buttons.
fn clip_row(text: &str, earlier_disabled: bool, later_disabled: bool) -> (String, bool, bool) {
    (text.to_owned(), earlier_disabled, later_disabled)
}

/// Opens the fixture, adds the second take, and gives back the window and
/// the Move Earlier and Move Later buttons of the row of the second take.
async fn two_clip_window() -> (Window, ElementId, ElementId) {
    let fakes = open_then_add(Answer::Ready(Ok(second_take())));
    let mut window = window_with_recording(&fakes).await;
    window.click(window.add_button());
    window.settle().await;
    let [earlier, later] = window.newest[..] else {
        panic!("the add render made {:?}", window.newest)
    };
    (window, earlier, later)
}

#[tokio::test]
async fn the_clip_list_shows_the_one_clip_with_both_moves_disabled() {
    let window = open_recording().await;

    let page = window.html();
    assert!(page.contains("<h3>Clips</h3>"), "{page}");
    assert!(page.contains("Track 1"), "{page}");
    assert_eq!(
        clip_list(&page),
        vec![clip_row("1. Demo Recording, 1m 5.3s", true, true)]
    );
}

#[tokio::test]
async fn the_clip_list_shows_an_added_recording_after_the_first() {
    let (window, _, _) = two_clip_window().await;

    assert_eq!(
        clip_list(&window.html()),
        vec![
            clip_row("1. Demo Recording, 1m 5.3s", true, false),
            clip_row("2. Second Take, 0m 5.0s", false, true),
        ]
    );
}

#[tokio::test]
async fn move_earlier_puts_a_clip_first_and_the_clips_back_to_back() {
    let (mut window, earlier, _) = two_clip_window().await;

    window.click(earlier);
    window.settle().await;

    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert_eq!(
        clip_list(&page),
        vec![
            clip_row("1. Second Take, 0m 5.0s", true, false),
            clip_row("2. Demo Recording, 1m 5.3s", false, true),
        ]
    );
    // The second take now plays first, from 0, and the first take after it.
    assert_eq!(
        clip_titles(&page),
        vec![
            "Second Take: 0m 0.0s to 0m 5.0s of the recording",
            "Demo Recording: 0m 0.0s to 1m 5.3s of the recording",
        ]
    );
    assert!(page.contains(&edited_row("1m 10.3s")), "{page}");
}

#[tokio::test]
async fn move_later_and_one_undo_put_the_order_back() {
    let (mut window, earlier, later) = two_clip_window().await;
    window.click(earlier);
    window.settle().await;

    // The row of the second take is now first, and its Move Later moves it back.
    window.click(later);
    window.settle().await;
    let order = vec![
        clip_row("1. Demo Recording, 1m 5.3s", true, false),
        clip_row("2. Second Take, 0m 5.0s", false, true),
    ];
    assert_eq!(clip_list(&window.html()), order);

    window.click(window.undo_button());
    window.settle().await;
    assert_eq!(
        clip_list(&window.html()),
        vec![
            clip_row("1. Second Take, 0m 5.0s", true, false),
            clip_row("2. Demo Recording, 1m 5.3s", false, true),
        ]
    );
    window.click(window.undo_button());
    window.settle().await;
    assert_eq!(clip_list(&window.html()), order);
}

#[test]
fn the_clip_list_shows_untitled_for_a_clip_with_no_title() {
    let mut recording = fixture();
    recording.recording.title = String::new();

    let page = render_panels(recording);

    assert_eq!(
        clip_list(&page),
        vec![clip_row("1. (untitled), 1m 5.3s", true, true)]
    );
}

// Tests of the transition controls of the clip list.

/// The markup of the transition controls of a row.
const TRANSITION_CLASS: &str = "class=\"clip-transition\"";

/// The markup of the row of the clip list at `index`, from 0. It ends at the
/// next row, or at the first panel after the list.
fn clip_row_html(page: &str, index: usize) -> String {
    let from_row = page
        .split("class=\"clip-row\"")
        .nth(index + 1)
        .unwrap_or_else(|| panic!("no clip row {index} in {page}"));
    let end = ["class=\"clip-row\"", "class=\"edit-panel\""]
        .iter()
        .filter_map(|marker| from_row.find(marker))
        .min()
        .unwrap_or(from_row.len());
    from_row.get(..end).unwrap_or(from_row).to_owned()
}

/// The value of each option that shows as selected in `row`, in page order.
fn selected_values(row: &str) -> Vec<String> {
    row.split("<option value=\"")
        .skip(1)
        .filter(|option| {
            let (start, _) = option.split_once('>').expect("an option start tag");
            start.contains(" selected=true")
        })
        .map(|option| text_between(option, "", "\""))
        .collect()
}

/// The value of the number field of `row`, or `None` when it has none.
fn length_value(row: &str) -> Option<String> {
    let (_, after) = row.split_once("<input")?;
    let (tag, _) = after.split_once('>')?;
    let (_, value) = tag.split_once(" value=\"")?;
    Some(text_between(value, "", "\""))
}

/// The window with two clips, and the Transition select of the second row.
/// The add render makes this select as its one `change` listener.
async fn transition_window() -> (Window, ElementId) {
    let (window, _, _) = two_clip_window().await;
    let changes = window
        .newest_listeners
        .get("change")
        .cloned()
        .unwrap_or_default();
    let [select] = changes[..] else {
        panic!("the add render made the change listeners {changes:?}")
    };
    (window, select)
}

#[tokio::test]
async fn the_second_row_shows_a_hard_cut_and_the_first_row_shows_no_transition() {
    let (window, _, _) = two_clip_window().await;

    let page = window.html();
    let first = clip_row_html(&page, 0);
    let second = clip_row_html(&page, 1);
    assert!(!first.contains(TRANSITION_CLASS), "{first}");
    assert!(second.contains(TRANSITION_CLASS), "{second}");
    assert!(second.contains("Transition"), "{second}");
    assert!(second.contains(">Hard cut</option>"), "{second}");
    assert!(second.contains(">Fade</option>"), "{second}");
    assert_eq!(selected_values(&second), vec!["cut"], "{second}");
    assert_eq!(length_value(&second), None, "{second}");
}

#[tokio::test]
async fn a_project_with_one_clip_shows_no_transition_control() {
    let window = open_recording().await;

    assert!(
        !window.html().contains(TRANSITION_CLASS),
        "{}",
        window.html()
    );
}

/// The edit that puts the second take on the timeline at `offset`, on `track`.
fn second_take_at(offset: Seconds, track: crate::types::TrackId) -> Edit {
    let project = EditProject::from_recording(Arc::new(fixture().recording)).unwrap();
    let Edit::AddClip { mut clip, .. } =
        Edit::append_recording(&project, Arc::new(second_take().recording)).unwrap()
    else {
        panic!("append_recording gives an AddClip");
    };
    clip.timeline_offset = offset;
    Edit::AddClip { clip, track }
}

#[test]
fn a_clip_that_is_first_on_its_own_track_and_starts_with_a_cut_shows_the_transition() {
    // The second take is the only clip of track 2, and it starts after the end
    // of the first clip. Thus it is second in the play order of the project,
    // and it starts with a cut.
    let after_the_first = Seconds::new(fixture().recording.duration).unwrap();
    let page = render_edited_panels(
        fixture(),
        vec![
            Edit::AddTrack {
                id: crate::types::TrackId(2),
            },
            second_take_at(after_the_first, crate::types::TrackId(2)),
        ],
    );

    let first = clip_row_html(&page, 0);
    let second = clip_row_html(&page, 1);
    assert!(!first.contains(TRANSITION_CLASS), "{first}");
    assert!(second.contains(TRANSITION_CLASS), "{second}");
}

#[test]
fn the_first_clip_that_plays_shows_no_transition_after_a_clip_that_plays_nothing() {
    // The first clip has no length, thus it plays nothing. The second take
    // starts at the same time, and it is the first clip that plays. It starts
    // with no cut, although it is second on its track.
    let page = render_edited_panels(
        fixture(),
        vec![
            Edit::TrimClip {
                id: ClipId(1),
                in_point: Seconds::ZERO,
                out_point: Seconds::ZERO,
            },
            second_take_at(Seconds::ZERO, crate::types::TrackId(1)),
        ],
    );

    let second = clip_row_html(&page, 1);
    assert!(second.contains("Second Take"), "{second}");
    assert!(!second.contains(TRANSITION_CLASS), "{second}");
}

/// What the second row shows for a fade: the length, then the selected
/// options of its selects in page order.
fn fade_row(length: &str, target: &str, theme: &str) -> (Option<String>, Vec<String>) {
    (
        Some(length.to_owned()),
        vec!["fade".to_owned(), target.to_owned(), theme.to_owned()],
    )
}

/// The length field and the selected options of the second row of `window`.
fn second_row_state(window: &Window) -> (Option<String>, Vec<String>) {
    let row = clip_row_html(&window.html(), 1);
    (length_value(&row), selected_values(&row))
}

/// The window with a fade at the cut of the second clip, and the `change`
/// listeners that the fade made: the length, the target, and the theme
/// controls of its row, in this order.
async fn fade_window() -> (Window, Vec<ElementId>) {
    let (mut window, select) = transition_window().await;
    window.choose(select, "fade");
    let changes = window.newest_listeners_of("change");
    (window, changes)
}

#[tokio::test]
async fn choosing_a_fade_sets_the_default_fade_as_one_undo_step() {
    let (mut window, select) = transition_window().await;

    window.choose(select, "fade");

    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert_eq!(
        second_row_state(&window),
        fade_row("1", "black", "auto"),
        "{page}"
    );

    window.click(window.undo_button());
    window.settle().await;
    let row = clip_row_html(&window.html(), 1);
    assert_eq!(selected_values(&row), vec!["cut"], "{row}");
    assert_eq!(length_value(&row), None, "{row}");
}

#[tokio::test]
async fn choosing_a_fade_changes_the_render_and_choosing_a_cut_changes_it_back() {
    let fakes = open_then_add(Answer::Ready(Ok(second_take())));
    let fakes = (0..3).fold(fakes, |fakes, _| {
        fakes
            .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
            .export(
                Vec::new(),
                Answer::Ready(Ok(PathBuf::from("/tmp/out.html"))),
            )
    });
    let mut window = window_with_recording(&fakes).await;
    window.click(window.add_button());
    window.settle().await;
    let changes = window.newest_listeners_of("change");
    let [select] = changes[..] else {
        panic!("the add render made the change listeners {changes:?}")
    };

    window.click(window.export_button());
    window.settle().await;
    window.choose(select, "fade");
    window.click(window.export_button());
    window.settle().await;
    window.choose(select, "cut");
    window.click(window.export_button());
    window.settle().await;

    let renders: [Recording; 3] = fakes
        .export_renders()
        .try_into()
        .expect("three exports made three renders");
    let [cut, fade, cut_again] = renders;
    assert_ne!(cut.events, fade.events);
    assert_eq!(cut.events, cut_again.events);
}

/// The message of the banner of `page`, or `None` when no banner shows. The
/// message has an element of its own, and the Dismiss button is directly after
/// that element.
fn banner_text(page: &str) -> Option<String> {
    let (_, banner) = page.split_once("role=\"alert\"")?;
    Some(text_between(
        banner,
        "<div class=\"error-text\">",
        "</div><button",
    ))
}

#[tokio::test]
async fn a_new_fade_length_shows_and_one_undo_puts_the_old_length_back() {
    let (mut window, changes) = fade_window().await;
    let length = changes[0];

    window.choose(length, "2.5");

    let page = window.html();
    assert_eq!(banner_text(&page), None, "{page}");
    assert_eq!(second_row_state(&window), fade_row("2.5", "black", "auto"));

    window.click(window.undo_button());
    window.settle().await;
    assert_eq!(second_row_state(&window), fade_row("1", "black", "auto"));
}

#[tokio::test]
async fn a_fade_length_that_is_not_a_number_shows_the_banner_and_changes_nothing() {
    let (mut window, changes) = fade_window().await;
    let length = changes[0];

    window.choose(length, "abc");

    assert_eq!(
        banner_text(&window.html()).as_deref(),
        Some("Failed to set the transition: The length abc is not a number"),
    );
    assert_eq!(second_row_state(&window), fade_row("1", "black", "auto"));
}

#[tokio::test]
async fn a_fade_length_of_zero_shows_the_banner_and_changes_nothing() {
    let (mut window, changes) = fade_window().await;
    let length = changes[0];

    window.choose(length, "0");

    let banner = banner_text(&window.html()).expect("a banner");
    assert!(
        banner.starts_with("Failed to set the transition: "),
        "{banner}"
    );
    assert_eq!(second_row_state(&window), fade_row("1", "black", "auto"));
}

#[tokio::test]
async fn a_negative_fade_length_shows_the_banner_and_changes_nothing() {
    let (mut window, changes) = fade_window().await;
    let length = changes[0];

    window.choose(length, "-1");

    let banner = banner_text(&window.html()).expect("a banner");
    assert!(
        banner.starts_with("Failed to set the transition: "),
        "{banner}"
    );
    assert_eq!(second_row_state(&window), fade_row("1", "black", "auto"));
}

#[tokio::test]
async fn a_new_fade_target_shows_and_one_undo_puts_the_old_target_back() {
    let (mut window, changes) = fade_window().await;
    let [_, target, _] = changes[..] else {
        panic!("the fade made the change listeners {changes:?}")
    };

    window.choose(target, "background");

    let page = window.html();
    assert_eq!(banner_text(&page), None, "{page}");
    assert_eq!(
        second_row_state(&window),
        fade_row("1", "background", "auto")
    );

    window.click(window.undo_button());
    window.settle().await;
    assert_eq!(second_row_state(&window), fade_row("1", "black", "auto"));
}

#[tokio::test]
async fn a_new_fade_theme_shows_and_one_undo_puts_the_old_theme_back() {
    let (mut window, changes) = fade_window().await;
    let [_, _, theme] = changes[..] else {
        panic!("the fade made the change listeners {changes:?}")
    };

    window.choose(theme, "dracula");

    let page = window.html();
    assert_eq!(banner_text(&page), None, "{page}");
    assert_eq!(second_row_state(&window), fade_row("1", "black", "dracula"));

    window.click(window.undo_button());
    window.settle().await;
    assert_eq!(second_row_state(&window), fade_row("1", "black", "auto"));
}

#[tokio::test]
async fn a_change_of_the_target_keeps_the_length_and_the_theme() {
    let (mut window, changes) = fade_window().await;
    let [length, target, theme] = changes[..] else {
        panic!("the fade made the change listeners {changes:?}")
    };
    window.choose(length, "2.5");
    window.choose(theme, "monokai");

    window.choose(target, "background");

    assert_eq!(
        second_row_state(&window),
        fade_row("2.5", "background", "monokai")
    );
}

#[tokio::test]
async fn a_choice_that_gives_the_same_transition_adds_no_undo_step() {
    let (mut window, select) = transition_window().await;
    window.choose(select, "fade");
    let changes = window.newest_listeners_of("change");
    let [_, target, _] = changes[..] else {
        panic!("the fade made the change listeners {changes:?}")
    };

    window.choose(target, "black");
    window.choose(select, "fade");
    window.click(window.undo_button());
    window.settle().await;

    // The one undo takes the fade back. Each same choice added no step.
    let row = clip_row_html(&window.html(), 1);
    assert_eq!(selected_values(&row), vec!["cut"], "{row}");
}

// Tests of the size warning of the timeline.

/// The markup of the size warning of the timeline.
const SIZE_WARNING_CLASS: &str = "class=\"size-warning\"";

/// The edit that appends a recording of `width` by `height` cells to the
/// project of the fixture.
fn append_of_size(width: u16, height: u16) -> Edit {
    let project = EditProject::from_recording(Arc::new(fixture().recording)).unwrap();
    let mut other = second_take().recording;
    other.width = width;
    other.height = height;
    Edit::append_recording(&project, Arc::new(other)).unwrap()
}

#[test]
fn the_timeline_warns_that_clips_of_different_sizes_are_padded() {
    // The fixture has 120x40 cells, so the terminal takes 132 columns from
    // the second clip and 40 rows from the first.
    let page = render_edited_panels(fixture(), vec![append_of_size(132, 30)]);

    let warning = text_between(&page, SIZE_WARNING_CLASS, "</div>");
    assert!(warning.contains("role=\"status\""), "{warning}");
    assert!(
        warning.ends_with(
            ">The clips have different terminal sizes. The render pads each clip to 132x40, at the top left."
        ),
        "{warning}"
    );
}

#[test]
fn the_timeline_has_no_size_warning_when_the_clips_have_one_size() {
    for page in [
        render_panels(fixture()),
        render_edited_panels(fixture(), vec![append_of_size(120, 40)]),
    ] {
        assert!(!page.contains(SIZE_WARNING_CLASS), "{page}");
    }
}

/// The end of the text of a row of the speed panel and of the accelerate
/// row of the fast-forward panel: the times sign after the speed.
const FILTER_ROW_END: &str = "\u{d7}</span>";

/// The row text of a speed change as the page shows it.
fn speed_row(region: &str, speed: &str) -> String {
    format!("<span>{region} at {speed}\u{d7}</span>")
}

/// The row of the page that shows the duration after the edits.
fn edited_row(text: &str) -> String {
    metadata_row("Edited duration", text, None)
}

/// Opens the fixture recording through the fakes, and notes the buttons of the
/// open render beside the Export button that `Window::note_open_buttons`
/// names.
async fn open_recording() -> Window {
    open_loaded(fixture()).await
}

/// Opens `loaded` through the fakes, and notes the same buttons as
/// `open_recording` does. `loaded` must hold no chapter.
async fn open_loaded(loaded: LoadedRecording) -> Window {
    let fakes = Fakes::new().pick(picked()).load(Answer::Ready(Ok(loaded)));
    let mut window = window_with_recording(&fakes).await;
    window.note_open_buttons();
    window
}

/// The row text of a redaction as the page shows it.
fn redaction_row(text: &str) -> String {
    format!("<span>{text}</span>")
}

#[tokio::test]
async fn the_speed_panel_shows_its_fields_and_the_edited_duration() {
    let window = open_recording().await;
    let page = window.html();
    for text in [
        "Speed",
        "A region that you select on the timeline fills the start and the end.",
        "Times are in seconds, on the timeline after the speed changes, idle compressions, fast-forwards, and pauses that you applied before.",
        "Start (s)",
        "End (s)",
        "Apply Speed",
    ] {
        assert!(page.contains(text), "{text} missing in {page}");
    }
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    assert_eq!(window.speed_fields().len(), 3);
    assert_eq!(page.matches("Edited duration").count(), 1, "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn the_redaction_panel_shows_its_fields_and_its_button() {
    let window = open_recording().await;
    let page = window.html();
    for text in [
        "Redaction",
        "Each redaction covers the whole timeline. Escape sequences do not change.",
        "Find",
        "Pattern",
        "Replace with",
        "Replacement text",
        "Events",
        "Apply Redaction",
    ] {
        assert!(page.contains(text), "{text} missing in {page}");
    }
    assert_eq!(window.redaction_fields().len(), 5);
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn applying_a_speed_adds_a_row_and_shortens_the_recording() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    let page = window.html();
    assert!(page.contains(&speed_row("10 s to 20 s", "2")), "{page}");
    assert!(page.contains(&edited_row("1m 0.3s")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn removing_a_speed_row_restores_the_duration() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    assert!(window.html().contains(" at 2\u{d7}"), "{}", window.html());
    window.click(window.remove_button());
    let page = window.html();
    assert!(!page.contains(" at 2\u{d7}"), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
}

#[tokio::test]
async fn two_regions_keep_their_own_speeds() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    window.apply_speed("30", "40", "0.5");
    let page = window.html();
    let first = page
        .find(&speed_row("10 s to 20 s", "2"))
        .unwrap_or_else(|| panic!("no first row in {page}"));
    let second = page
        .find(&speed_row("30 s to 40 s", "0.5"))
        .unwrap_or_else(|| panic!("no second row in {page}"));
    assert!(first < second, "{page}");
    assert!(page.contains(&edited_row("1m 10.3s")), "{page}");
}

#[tokio::test]
async fn a_row_shows_the_times_of_its_region_as_typed() {
    let mut window = open_recording().await;
    window.apply_speed("0.01", "0.04", "2");
    window.apply_speed("1.04", "2.04", "2");
    let page = window.html();
    assert!(page.contains(&speed_row("0.01 s to 0.04 s", "2")), "{page}");
    assert!(page.contains(&speed_row("1.04 s to 2.04 s", "2")), "{page}");
}

#[tokio::test]
async fn a_bad_speed_change_shows_the_reason_and_adds_no_row() {
    let cases = [
        (("abc", "20", "2"), "the start is not a number"),
        (("10", "xyz", "2"), "the end is not a number"),
        (("10", "20", ""), "the speed is not a number"),
        (("10", "5", "2"), "the end must come after the start"),
        (("10", "10", "2"), "the end must come after the start"),
        (("10", "20", "0"), "Invalid speed: 0"),
        (("-1", "20", "2"), "Invalid time: -1"),
    ];
    for ((start, end, speed), reason) in cases {
        let mut window = open_recording().await;
        window.apply_speed(start, end, speed);
        let page = window.html();
        let banner = format!("Failed to change the speed: {reason}");
        assert!(page.contains(&banner), "{banner} missing in {page}");
        assert!(!page.contains(FILTER_ROW_END), "no filter row in {page}");
        assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    }
}

#[tokio::test]
async fn a_failed_speed_change_keeps_the_fields_and_a_later_one_works() {
    let mut window = open_recording().await;
    window.apply_speed("10", "5", "2");
    assert!(window.html().contains("role=\"alert\""));
    let [_, end_field, _] = window.speed_fields();
    window.type_into(end_field, "20");
    window.click(window.apply_button());
    let page = window.html();
    assert!(page.contains(&speed_row("10 s to 20 s", "2")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_remove_after_a_failed_speed_change_removes_the_banner() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    let remove = window.remove_button();
    window.apply_speed("10", "5", "2");
    assert!(
        window.html().contains("role=\"alert\""),
        "{}",
        window.html()
    );
    window.click(remove);
    let page = window.html();
    assert!(!page.contains(" at 2\u{d7}"), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_speed_change_after_which_the_render_fails_is_refused() {
    let mut window = open_recording().await;
    window.apply_speed("0", "10", "1e-320");
    let page = window.html();
    assert!(page.contains("Failed to change the speed: "), "{page}");
    assert!(page.contains("answered the length inf s"), "{page}");
    assert!(!page.contains(FILTER_ROW_END), "no filter row in {page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
}

#[tokio::test]
async fn a_remove_after_which_the_render_fails_is_refused() {
    let mut window = open_recording().await;
    window.apply_speed("0", "100", "1e300");
    let first_remove = window.remove_button();
    window.apply_speed("0", "10", "1e-308");
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    window.click(first_remove);
    let page = window.html();
    assert!(page.contains("role=\"alert\""), "{page}");
    assert!(page.contains("answered the length inf s"), "{page}");
    assert!(
        page.contains(&speed_row("0 s to 100 s", &1e300_f64.to_string())),
        "{page}"
    );
    assert!(
        page.contains(&speed_row("0 s to 10 s", &1e-308_f64.to_string())),
        "{page}"
    );
}

#[test]
fn a_whole_timeline_filter_shows_a_row_and_the_edited_duration() {
    use crate::filters::time_dilation::{self, Speed};
    use crate::types::FilterRegion;
    let filter = time_dilation::applied(FilterRegion::All, Speed::new(2.0).expect("a speed"));
    let page = render_edited_panels(fixture(), vec![Edit::AddFilter { index: 0, filter }]);
    assert!(
        page.contains(&speed_row("the whole timeline", "2")),
        "{page}"
    );
    let expected = crate::format::format_duration(65.3 / 2.0);
    assert!(page.contains(&edited_row(&expected)), "{page}");
}

// The renders that an edit and its edited duration cost.

/// The kind of the filter of `counting_filters`.
const COUNTED_KIND: &str = "counted";

/// A registry with one filter that keeps each event, and the count of the
/// renders that ran that filter.
fn counting_filters() -> (Arc<FilterRegistry>, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let renders = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&renders);
    let mut registry = FilterRegistry::new();
    registry.register(
        crate::types::FilterKind::new(COUNTED_KIND),
        move |events, _| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(events.to_vec())
        },
    );
    (Arc::new(registry), renders)
}

#[test]
fn an_edit_that_renders_and_its_edited_duration_cost_one_render() {
    let (filters, renders) = counting_filters();
    let mut document = Document::open(fixture(), filters).expect("a document");
    let filter = AppliedFilter {
        kind: crate::types::FilterKind::new(COUNTED_KIND),
        region: FilterRegion::All,
        options: crate::types::FilterOptions::new(),
    };

    document
        .editor
        .apply_renderable(Edit::AddFilter { index: 0, filter })
        .expect("an edit that renders");
    let edited = edited_duration(&Some(document));

    assert_eq!(edited, "1m 5.3s");
    assert_eq!(renders.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// The document of the fixture, with the filters of the app.
fn app_document() -> Document {
    Document::open(fixture(), Arc::new(crate::filters::registry())).expect("a document")
}

/// An edit that doubles the speed of the whole timeline.
fn double_speed() -> Edit {
    let filter = time_dilation::applied(FilterRegion::All, Speed::new(2.0).expect("a speed"));
    Edit::AddFilter { index: 0, filter }
}

#[test]
fn an_undo_after_a_speed_change_shows_the_duration_before_it() {
    let mut document = app_document();
    document
        .editor
        .apply_renderable(double_speed())
        .expect("an edit that renders");

    assert!(document.editor.undo());

    assert_eq!(edited_duration(&Some(document)), "1m 5.3s");
}

#[test]
fn an_edit_after_a_speed_change_shows_the_duration_after_it() {
    let mut document = app_document();
    document
        .editor
        .apply_renderable(double_speed())
        .expect("an edit that renders");

    document
        .editor
        .apply(double_speed())
        .expect("an edit that applies");

    assert_eq!(
        edited_duration(&Some(document)),
        format_duration(65.3 / 4.0)
    );
}

// The idle panel and the marks of the timeline.

/// The start tag of the strip of the marks. The style sheet of the page names
/// the class too, so a test looks for the attribute.
const MARK_STRIP: &str = "class=\"mark-strip\"";

/// The row text of an idle compression of the whole timeline.
fn idle_row(text: &str) -> String {
    format!("<span>the whole timeline, {text}</span>")
}

#[tokio::test]
async fn the_idle_panel_shows_its_fields_with_their_defaults() {
    let window = open_recording().await;
    let page = window.html();
    for text in [
        "Idle Time",
        "Compresses each stretch of the whole timeline with no key and no change on the screen.",
        "Idle after (s)",
        "Compress to (s)",
        "Ignore top rows",
        "Ignore bottom rows",
        "Compress Idle Time",
    ] {
        assert!(page.contains(text), "{text} missing in {page}");
    }
    // The fields of the idle panel end at its button. The redaction panel
    // after it has values of its own.
    let idle = text_between(&page, "Idle after (s)", APPLY_IDLE_LABEL);
    let values: Vec<&str> = idle
        .split("value=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert_eq!(values, vec!["3", "1", "0", "0"], "{page}");
    assert!(!page.contains(MARK_STRIP), "{page}");
}

#[tokio::test]
async fn compressing_idle_time_adds_a_row_shortens_the_recording_and_marks_the_timeline() {
    let mut window = open_recording().await;

    window.compress_idle("3", "1", "0", "0");

    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(
        page.contains(&idle_row("idle of 3 s or more to 1 s")),
        "{page}"
    );
    // The 42 events end at 4.1 s, and the idle time to 65.3 s becomes 1 s.
    assert!(page.contains(&edited_row("0m 5.1s")), "{page}");
    assert!(page.contains("1 mark on the edited recording"), "{page}");
    let mark = "title=\"Idle time: 1m 1.2s compressed to 0m 1.0s at 0m 4.1s\"";
    assert!(page.contains(mark), "{mark} missing in {page}");
    // 4.1 s of 5.1 s.
    assert!(page.contains("left: 80.39%"), "{page}");
}

#[tokio::test]
async fn removing_an_idle_row_restores_the_duration_and_removes_the_marks() {
    let mut window = open_recording().await;
    window.compress_idle("3", "1", "0", "0");
    assert!(window.html().contains(MARK_STRIP), "{}", window.html());

    window.click(window.remove_button());

    let page = window.html();
    assert!(!page.contains("idle of 3 s"), "{page}");
    assert!(!page.contains(MARK_STRIP), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
}

#[tokio::test]
async fn an_idle_row_shows_the_ignored_rows() {
    let mut window = open_recording().await;

    window.compress_idle("2.5", "0", "1", "2");

    let page = window.html();
    let row = idle_row("idle of 2.5 s or more to 0 s, ignores 1 top and 2 bottom rows");
    assert!(page.contains(&row), "{row} missing in {page}");
    // Each event of the fixture writes on the top row, which is ignored, so
    // the whole recording is one idle period.
    let mark = "title=\"Idle time: 1m 5.3s removed at 0m 0.0s\"";
    assert!(page.contains(mark), "{mark} missing in {page}");
    assert!(page.contains(&edited_row("0m 0.0s")), "{page}");
    assert!(page.contains("left: 0.00%"), "{page}");
}

#[tokio::test]
async fn a_bad_idle_change_shows_the_reason_and_adds_no_row() {
    let cases = [
        (("abc", "1", "0", "0"), "the idle threshold is not a number"),
        (("3", "", "0", "0"), "the compressed length is not a number"),
        (
            ("3", "1", "1.5", "0"),
            "the top rows are not a whole number from 0 to 65535",
        ),
        (
            ("3", "1", "0", "-1"),
            "the bottom rows are not a whole number from 0 to 65535",
        ),
        (
            ("0", "0", "0", "0"),
            "Invalid idle compression: the threshold 0 s must be finite and above zero",
        ),
        (
            ("3", "5", "0", "0"),
            "Invalid idle compression: the compressed length 5 s",
        ),
        // No filter before the idle filter changes the screen, so the screen
        // has the 40 rows of the recording, and the render refuses the rows
        // to ignore.
        (
            ("3", "1", "30", "20"),
            "Render failed: filter &#34;idle-compression&#34; failed: the 30 top and 20 bottom rows to ignore are more than the 40 rows of the screen",
        ),
    ];
    for ((threshold, compress_to, top, bottom), reason) in cases {
        let mut window = open_recording().await;
        window.compress_idle(threshold, compress_to, top, bottom);
        let page = window.html();
        let banner = format!("Failed to compress idle time: {reason}");
        assert!(page.contains(&banner), "{banner} missing in {page}");
        assert!(!page.contains("idle of "), "{page}");
        assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    }
}

#[tokio::test]
async fn a_speed_change_after_an_idle_compression_moves_the_mark() {
    let mut window = open_recording().await;
    window.compress_idle("3", "1", "0", "0");

    // The region from 0 s to 4 s plays twice as fast, so the edited recording
    // is 3.1 s, and the mark moves from 4.1 s to 2.1 s.
    window.apply_speed("0", "4", "2");

    let page = window.html();
    assert!(page.contains(&edited_row("0m 3.1s")), "{page}");
    assert!(page.contains("at 0m 2.1s\""), "{page}");
    assert!(page.contains("left: 67.74%"), "{page}");
}

/// The page of a recording with outputs at 0 s, 1 s, 3 s, and 9 s, to which a
/// pause removal with `threshold` and a max pause of 1 s applies.
fn page_with_pause_removal(threshold: f64) -> String {
    let mut loaded = fixture();
    let events = &mut loaded.recording.events;
    events.truncate(4);
    for (event, time) in events.iter_mut().zip([0.0, 1.0, 3.0, 9.0]) {
        event.time = time;
    }
    let filter = AppliedFilter {
        kind: crate::types::FilterKind::new(crate::filters::PAUSE_REMOVAL),
        region: FilterRegion::All,
        options: crate::types::FilterOptions::new()
            .with("threshold", threshold)
            .with("max_pause", 1.0),
    };
    render_edited_panels(loaded, vec![Edit::AddFilter { index: 0, filter }])
}

#[test]
fn the_timeline_marks_each_gap_that_pause_removal_shortened_with_the_time_that_it_lost() {
    let page = page_with_pause_removal(2.0);

    // The gap of 6 s from 3 s loses 5 s. The gap of 2 s is at the threshold,
    // so it has no mark.
    assert!(page.contains("1 mark on the edited recording"), "{page}");
    let mark = "title=\"Pause shortened by 0m 5.0s at 0m 3.0s\"";
    assert!(page.contains(mark), "{mark} missing in {page}");
    // 3 s of the 60.3 s that stay.
    assert!(page.contains("left: 4.98%"), "{page}");
}

#[test]
fn the_timeline_has_no_mark_when_pause_removal_shortens_no_gap() {
    let page = page_with_pause_removal(6.0);

    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    assert!(!page.contains(MARK_STRIP), "{page}");
}

// The pure parts of the fast-forward panel.

/// The text of the fields of a fresh fast-forward panel, with a region.
fn fields<'a>(start: &'a str, end: &'a str) -> FastForwardFields<'a> {
    FastForwardFields {
        start,
        end,
        speed: "20",
        first: "3",
        last: "3",
    }
}

/// The region from `start` to `end` seconds.
fn range(start: f64, end: f64) -> FilterRegion {
    FilterRegion::Range {
        start: Seconds::new(start).expect("a time"),
        end: Seconds::new(end).expect("a time"),
    }
}

#[test]
fn skip_to_end_reads_the_region_and_nothing_else() {
    let all_bad = FastForwardFields {
        speed: "abc",
        first: "x",
        last: "-1",
        ..fields(" 10 ", "20")
    };
    let filter = fast_forward_change(FastForwardButton::SkipToEnd, &all_bad).expect("a filter");
    assert_eq!(
        filter,
        fast_forward::applied(range(10.0, 20.0), Mode::SkipToEnd)
    );
}

#[test]
fn accelerate_reads_the_region_and_the_speed_only() {
    let bad_lines = FastForwardFields {
        first: "x",
        last: "y",
        speed: " 25.5 ",
        ..fields("10", "30")
    };
    let filter = fast_forward_change(FastForwardButton::Accelerate, &bad_lines).expect("a filter");
    let acceleration = Acceleration::new(25.5).expect("an acceleration");
    assert_eq!(
        filter,
        fast_forward::applied(range(10.0, 30.0), Mode::Accelerate(acceleration))
    );
}

#[test]
fn summarize_reads_the_region_and_the_lines_only() {
    let bad_speed = FastForwardFields {
        speed: "abc",
        first: " 2 ",
        last: "0",
        ..fields("1", "5")
    };
    let filter = fast_forward_change(FastForwardButton::Summarize, &bad_speed).expect("a filter");
    assert_eq!(
        filter,
        fast_forward::applied(range(1.0, 5.0), Mode::Summary { head: 2, tail: 0 })
    );
}

#[test]
fn each_button_gives_the_reason_of_its_bad_field() {
    use FastForwardButton::{Accelerate, SkipToEnd, Summarize};
    let cases = [
        (SkipToEnd, fields("abc", "20"), "the start is not a number"),
        (SkipToEnd, fields("10", "xyz"), "the end is not a number"),
        (
            SkipToEnd,
            fields("10", "5"),
            "the end must come after the start",
        ),
        (
            SkipToEnd,
            fields("-1", "20"),
            "Invalid time: -1 (a time must be finite and not below zero)",
        ),
        (
            Accelerate,
            FastForwardFields {
                speed: "abc",
                ..fields("10", "20")
            },
            "the speed is not a number",
        ),
        (
            Accelerate,
            FastForwardFields {
                speed: "1",
                ..fields("10", "20")
            },
            "Invalid acceleration: 1 (an acceleration must be finite and above 1)",
        ),
        (
            Summarize,
            FastForwardFields {
                first: "-1",
                ..fields("10", "20")
            },
            "the first lines are not a whole number of 0 or more",
        ),
        (
            Summarize,
            FastForwardFields {
                last: "1.5",
                ..fields("10", "20")
            },
            "the last lines are not a whole number of 0 or more",
        ),
    ];
    for (button, fields, reason) in cases {
        assert_eq!(
            fast_forward_change(button, &fields).expect_err("a reason"),
            reason,
            "{button:?}"
        );
    }
}

/// A document whose project holds a time dilation filter at index 0, and
/// two fast-forward filters at the indexes 1 and 2.
#[test]
fn fast_forward_rows_keep_the_place_of_each_filter_in_the_project() {
    let mut document = app_document();
    document
        .editor
        .apply(double_speed())
        .expect("an edit that applies");
    let skip = fast_forward::applied(range(10.0, 20.0), Mode::SkipToEnd);
    let accelerate = fast_forward::applied(
        FilterRegion::All,
        Mode::Accelerate(Acceleration::new(20.0).expect("an acceleration")),
    );
    let summary = fast_forward::applied(range(1.0, 2.5), Mode::Summary { head: 3, tail: 0 });
    for (index, filter) in [(1, skip), (2, accelerate), (3, summary)] {
        document
            .editor
            .apply(Edit::AddFilter { index, filter })
            .expect("an edit that applies");
    }
    assert_eq!(
        fast_forward_rows(&Some(document)),
        vec![
            (1, "10 s to 20 s: skip to end".to_owned()),
            (2, "the whole timeline: accelerate at 20\u{d7}".to_owned()),
            (
                3,
                "1 s to 2.5 s: summary of the first 3 and the last 0 lines".to_owned()
            ),
        ]
    );
    assert!(fast_forward_rows(&None).is_empty());
}

// The fast-forward panel.

/// The row text of a fast-forward as the page shows it.
fn fast_forward_row(text: &str) -> String {
    format!("<span>{text}</span>")
}

#[tokio::test]
async fn the_fast_forward_panel_shows_its_fields_buttons_and_hint() {
    let window = open_recording().await;
    let page = window.html();
    for text in [
        "Fast-Forward",
        "Speed (Accelerate)",
        "First lines (Summarize)",
        "Last lines (Summarize)",
        ">Skip to End</button>",
        ">Accelerate</button>",
        ">Summarize</button>",
        "value=\"20\"",
    ] {
        assert!(page.contains(text), "{text} missing in {page}");
    }
    // The two line counts of the fast-forward panel, the idle threshold of the
    // idle panel, and the Duration fields of the annotation panel and of the zoom
    // panel.
    assert_eq!(page.matches("value=\"3\"").count(), 5, "{page}");
    // The speed panel, the fast-forward panel, the color scheme panel, and the
    // keystroke HUD panel.
    assert_eq!(page.matches("Start (s)").count(), 4, "{page}");
    assert_eq!(page.matches("End (s)").count(), 4, "{page}");
    let hint = "Times are in seconds, on the timeline after the speed changes, idle compressions, fast-forwards, and pauses that you applied before.";
    assert_eq!(page.matches(hint).count(), 2, "{page}");
    let hint = "A region that you select on the timeline fills the start and the end.";
    assert_eq!(page.matches(hint).count(), 2, "{page}");
    assert_eq!(page.matches("Edited duration").count(), 1, "{page}");
    assert_eq!(window.fast_forward_fields().len(), 5);
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn the_edited_duration_follows_the_panels_that_change_times() {
    let page = open_recording().await.html();
    let edited = page.find("Edited duration").expect("the row");
    // The speed panel comes before the fast-forward panel, which
    // `note_open_buttons` holds.
    for heading in [FAST_FORWARD_HEADING, IDLE_HEADING] {
        assert!(
            edited > page.find(heading).expect("the panel"),
            "{heading} comes after the edited duration in {page}"
        );
    }
}

#[tokio::test]
async fn skip_to_end_adds_a_row_and_shortens_the_recording() {
    let mut window = open_recording().await;
    window.fast_forward(FastForwardButton::SkipToEnd, "10", "20");
    let page = window.html();
    assert!(
        page.contains(&fast_forward_row("10 s to 20 s: skip to end")),
        "{page}"
    );
    assert!(page.contains(&edited_row(&format_duration(55.3))), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn accelerate_adds_a_row_and_shortens_the_recording() {
    let mut window = open_recording().await;
    window.fast_forward(FastForwardButton::Accelerate, "10", "30");
    let page = window.html();
    assert!(
        page.contains(&fast_forward_row("10 s to 30 s: accelerate at 20\u{d7}")),
        "{page}"
    );
    // 20 s at 20 times the speed take 1 s, thus the recording is 19 s shorter.
    assert!(page.contains(&edited_row(&format_duration(46.3))), "{page}");
}

#[tokio::test]
async fn a_fast_forward_row_and_a_speed_row_stay_in_their_own_lists() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    window.fast_forward(FastForwardButton::SkipToEnd, "30", "40");
    let page = window.html();
    for row in [
        speed_row("10 s to 20 s", "2"),
        fast_forward_row("30 s to 40 s: skip to end"),
    ] {
        assert_eq!(page.matches(&row).count(), 1, "{row} in {page}");
    }
}

#[tokio::test]
async fn a_field_that_the_mode_does_not_read_does_not_block_it() {
    let mut window = open_recording().await;
    let [_, _, speed, first, last] = window.fast_forward_fields();
    window.type_into(speed, "abc");
    window.type_into(first, "x");
    window.type_into(last, "x");
    window.fast_forward(FastForwardButton::SkipToEnd, "10", "20");
    let page = window.html();
    assert!(
        page.contains(&fast_forward_row("10 s to 20 s: skip to end")),
        "{page}"
    );
    assert!(!page.contains("role=\"alert\""), "{page}");
}

/// A recording of 20 output lines, one for each second from 1 to 20, in a
/// recording of 30 seconds.
fn line_recording() -> LoadedRecording {
    let mut loaded = fixture();
    loaded.recording.duration = 30.0;
    loaded.metadata.duration = 30.0;
    loaded.recording.events = (1..=20)
        .map(|line| Event {
            time: f64::from(line),
            event_type: EventType::Output,
            data: format!("line{line}\r\n"),
        })
        .collect();
    loaded.metadata.event_count = 20;
    loaded
}

#[tokio::test]
async fn summarize_adds_a_row_and_removes_the_time_of_the_dropped_lines() {
    let mut window = open_loaded(line_recording()).await;
    window.fast_forward(FastForwardButton::Summarize, "0", "30");
    let page = window.html();
    assert!(
        page.contains(&fast_forward_row(
            "0 s to 30 s: summary of the first 3 and the last 3 lines"
        )),
        "{page}"
    );
    // The summary keeps lines 1 to 3 and lines 18 to 20. It drops lines 4 to
    // 17, which start at 4 s and end at 17 s. The 13 s between those two
    // times go away, thus the recording of 30 s becomes one of 17 s.
    assert!(page.contains(&edited_row(&format_duration(17.0))), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn removing_a_fast_forward_row_restores_the_duration() {
    let mut window = open_recording().await;
    window.fast_forward(FastForwardButton::SkipToEnd, "10", "20");
    assert!(window.html().contains(": skip to end"), "{}", window.html());
    window.click(window.remove_button());
    let page = window.html();
    assert!(!page.contains(": skip to end"), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn removing_a_fast_forward_row_keeps_the_speed_row_before_it() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    window.fast_forward(FastForwardButton::SkipToEnd, "30", "40");
    window.click(window.remove_button());
    let page = window.html();
    assert!(!page.contains(": skip to end"), "{page}");
    assert!(page.contains(&speed_row("10 s to 20 s", "2")), "{page}");
    assert!(page.contains(&edited_row("1m 0.3s")), "{page}");
}

/// Skip to End over the whole recording leaves no time for the slow speed
/// change after it, thus the project renders. A Remove of the fast-forward
/// gives that change 10 s of time, and the render then fails.
#[tokio::test]
async fn a_remove_of_a_fast_forward_after_which_the_render_fails_is_refused() {
    let mut window = open_recording().await;
    window.fast_forward(FastForwardButton::SkipToEnd, "0", "100");
    let remove = window.remove_button();
    window.apply_speed("0", "10", "1e-308");
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    window.click(remove);
    let page = window.html();
    assert!(page.contains("Failed to fast-forward: "), "{page}");
    assert!(page.contains("answered the length inf s"), "{page}");
    assert!(
        page.contains(&fast_forward_row("0 s to 100 s: skip to end")),
        "{page}"
    );
    assert!(
        page.contains(&speed_row("0 s to 10 s", &1e-308_f64.to_string())),
        "{page}"
    );
}

#[tokio::test]
async fn a_bad_fast_forward_shows_the_reason_and_adds_no_row() {
    use FastForwardButton::{Accelerate, SkipToEnd, Summarize};
    // Each case: the button, the fields to type (start, end, speed, first,
    // last), and the reason.
    let cases = [
        (
            SkipToEnd,
            ["abc", "20", "20", "3", "3"],
            "the start is not a number",
        ),
        (
            SkipToEnd,
            ["10", "xyz", "20", "3", "3"],
            "the end is not a number",
        ),
        (
            SkipToEnd,
            ["20", "10", "20", "3", "3"],
            "the end must come after the start",
        ),
        (
            Accelerate,
            ["10", "20", "abc", "3", "3"],
            "the speed is not a number",
        ),
        (
            Accelerate,
            ["10", "20", "1", "3", "3"],
            "Invalid acceleration: 1",
        ),
        (
            Summarize,
            ["10", "20", "20", "-1", "3"],
            "the first lines are not a whole number of 0 or more",
        ),
        (
            Summarize,
            ["10", "20", "20", "x", "3"],
            "the first lines are not a whole number of 0 or more",
        ),
        (
            Summarize,
            ["10", "20", "20", "3", "1.5"],
            "the last lines are not a whole number of 0 or more",
        ),
    ];
    for (button, texts, reason) in cases {
        let mut window = open_recording().await;
        for (field, text) in window.fast_forward_fields().into_iter().zip(texts) {
            window.type_into(field, text);
        }
        window.click(window.fast_forward_button(button));
        let page = window.html();
        let banner = format!("Failed to fast-forward: {reason}");
        assert!(page.contains(&banner), "{banner} missing in {page}");
        assert!(!page.contains(": skip to end"), "{page}");
        assert!(!page.contains(": accelerate at"), "{page}");
        assert!(!page.contains(": summary of"), "{page}");
        assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    }
}

// The redaction panel.

#[tokio::test]
async fn applying_a_text_redaction_adds_a_row_and_keeps_the_duration() {
    let mut window = open_recording().await;
    window.apply_redaction("text", "hunter2", "asterisks", "", "output");
    let page = window.html();
    let row = redaction_row("text \u{201c}hunter2\u{201d} \u{2192} asterisks (output)");
    assert!(page.contains(&row), "{row} missing in {page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_preset_redaction_shows_the_label_of_the_preset() {
    let mut window = open_recording().await;
    window.apply_redaction("email", "ignored", "asterisks", "", "output");
    let page = window.html();
    let row = redaction_row("Email addresses \u{2192} asterisks (output)");
    assert!(page.contains(&row), "{row} missing in {page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn every_preset_of_the_menu_applies() {
    for preset in crate::filters::redaction::Preset::ALL {
        let mut window = open_recording().await;
        window.apply_redaction(preset.key(), "", "blocks", "", "output");
        let page = window.html();
        let row = redaction_row(&format!("{} \u{2192} blocks (output)", preset.label()));
        assert!(page.contains(&row), "{row} missing in {page}");
    }
}

#[tokio::test]
async fn a_text_replacement_and_both_kinds_of_events_show_in_the_row() {
    let mut window = open_recording().await;
    window.apply_redaction("email", "", "text", "[REDACTED]", "output-and-input");
    let page = window.html();
    let row =
        redaction_row("Email addresses \u{2192} \u{201c}[REDACTED]\u{201d} (output and input)");
    assert!(page.contains(&row), "{row} missing in {page}");
}

#[tokio::test]
async fn a_regex_redaction_shows_its_pattern() {
    let mut window = open_recording().await;
    window.apply_redaction("regex", "a+b", "blocks", "", "output");
    let page = window.html();
    let row = redaction_row("regex /a+b/ \u{2192} blocks (output)");
    assert!(page.contains(&row), "{row} missing in {page}");
}

#[tokio::test]
async fn a_pattern_keeps_its_spaces() {
    let mut window = open_recording().await;
    window.apply_redaction("text", " a ", "text", " x ", "output");
    let page = window.html();
    let row = redaction_row("text \u{201c} a \u{201d} \u{2192} \u{201c} x \u{201d} (output)");
    assert!(page.contains(&row), "{row} missing in {page}");
}

#[tokio::test]
async fn a_bad_redaction_shows_the_reason_and_adds_no_row() {
    let cases = [
        (
            ("text", "", "asterisks", ""),
            "Invalid redaction: the text to find is empty",
        ),
        (
            ("regex", "(", "asterisks", ""),
            "Invalid redaction: the regular expression does not compile",
        ),
        (
            ("text", "a", "text", "a\tb"),
            "Invalid redaction: the replacement holds a control character",
        ),
    ];
    for ((find, pattern, replace, replacement), reason) in cases {
        let mut window = open_recording().await;
        window.apply_redaction(find, pattern, replace, replacement, "output");
        let page = window.html();
        let banner = format!("Failed to redact: {reason}");
        assert!(page.contains(&banner), "{banner} missing in {page}");
        assert!(!page.contains("class=\"edit-row\""), "{page}");
    }
}

#[tokio::test]
async fn a_good_redaction_after_a_bad_one_removes_the_banner() {
    let mut window = open_recording().await;
    window.apply_redaction("text", "", "asterisks", "", "output");
    assert!(window.html().contains("role=\"alert\""));
    let [_, pattern_field, ..] = window.redaction_fields();
    window.type_into(pattern_field, "hunter2");
    window.click(window.redact_button());
    let page = window.html();
    let row = redaction_row("text \u{201c}hunter2\u{201d} \u{2192} asterisks (output)");
    assert!(page.contains(&row), "{row} missing in {page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_field_that_the_menus_ignore_is_disabled() {
    let mut window = open_recording().await;
    let [find, _, replace, ..] = window.redaction_fields();
    let disabled = |window: &Window| {
        [PATTERN_LABEL, REPLACEMENT_LABEL].map(|label| window.field_is_disabled(label))
    };
    assert_eq!(disabled(&window), [false, true], "{}", window.html());
    window.type_into(find, "email");
    window.type_into(replace, REPLACE_TEXT);
    assert_eq!(disabled(&window), [true, false], "{}", window.html());
}

#[tokio::test]
async fn removing_a_redaction_row_removes_it() {
    let mut window = open_recording().await;
    window.apply_redaction("text", "hunter2", "asterisks", "", "output");
    window.click(window.remove_button());
    let page = window.html();
    assert!(!page.contains("class=\"edit-row\""), "{page}");
    assert!(!page.contains("\u{2192} asterisks"), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
}

/// The start tag of the mark of a redaction at `time` on the timeline, in the
/// view of the whole project.
fn redaction_mark_at(time: f64) -> String {
    let x = timeline_x(time);
    format!("class=\"redaction-mark\" style=\"left: min({x}px, 100% - 1px);\"")
}

/// The count of the marks of redactions in `page`. The page also holds the
/// style sheet, which names the class.
fn redaction_mark_count(page: &str) -> usize {
    page.matches("class=\"redaction-mark\"").count()
}

#[tokio::test]
async fn the_timeline_marks_the_events_that_a_redaction_changes_until_its_remove() {
    // The output shows the password two times: across the events at 1.0 s and
    // 1.1 s, and in the event at 4.0 s.
    let mut loaded = fixture();
    for (index, data) in [(10, "日本 hun"), (11, "ter2 🎉"), (40, "hunter2")] {
        loaded.recording.events[index].data = data.into();
    }
    let mut window = open_loaded(loaded).await;
    assert_eq!(redaction_mark_count(&window.html()), 0);

    window.apply_redaction("text", PASSWORD, "asterisks", "", "output");

    let page = window.html();
    for (time, title) in [
        (1.0, "2 redactions from 0:01.0 to 0:01.1"),
        (4.0, "Redaction at 0:04.0"),
    ] {
        let mark = redaction_mark_at(time);
        assert!(page.contains(&mark), "{mark} missing in {page}");
        assert!(page.contains(title), "{title} missing in {page}");
    }
    // No other event has a mark, for example the event at 2.0 s.
    assert_eq!(redaction_mark_count(&page), 2, "{page}");
    // The strip under the tracks shows only the marks that filters add.
    assert!(!page.contains("class=\"mark-strip\""), "{page}");

    window.click(window.remove_button());
    let page = window.html();
    assert_eq!(redaction_mark_count(&page), 0, "{page}");

    window.click(window.undo_button());
    let page = window.html();
    assert!(page.contains(&redaction_mark_at(4.0)), "{page}");
}

#[tokio::test]
async fn each_remove_button_keeps_the_rows_of_the_other_panel() {
    let speed = speed_row("10 s to 20 s", "2");
    let redaction = redaction_row("text \u{201c}hunter2\u{201d} \u{2192} asterisks (output)");

    // The speed filter comes first, and the redaction row is removed.
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    window.apply_redaction("text", "hunter2", "asterisks", "", "output");
    window.click(window.remove_button());
    let page = window.html();
    assert!(page.contains(&speed), "{page}");
    assert!(!page.contains(&redaction), "{page}");
    assert!(page.contains(&edited_row("1m 0.3s")), "{page}");

    // The redaction filter comes first, and the speed row is removed.
    let mut window = open_recording().await;
    window.apply_redaction("text", "hunter2", "asterisks", "", "output");
    window.apply_speed("10", "20", "2");
    window.click(window.remove_button());
    let page = window.html();
    assert!(!page.contains(&speed), "{page}");
    assert!(page.contains(&redaction), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
}

#[test]
fn a_redaction_of_a_range_shows_its_region() {
    use crate::filters::redaction::{self, Find, Redaction, Replacement};
    let redaction =
        Redaction::new(Find::Text("key".into()), Replacement::Blocks, false).expect("a redaction");
    let region = FilterRegion::Range {
        start: Seconds::new(10.0).expect("a time"),
        end: Seconds::new(20.0).expect("a time"),
    };
    let filter = redaction::applied(region, &redaction);
    let page = render_edited_panels(fixture(), vec![Edit::AddFilter { index: 0, filter }]);
    let row = redaction_row("text \u{201c}key\u{201d} \u{2192} blocks (output), 10 s to 20 s");
    assert!(page.contains(&row), "{row} missing in {page}");
}

/// The page markup of a run of `count` letters x: the run ends at the cursor.
fn x_run(count: usize) -> String {
    format!(">{}</span>", "x".repeat(count))
}

#[tokio::test]
async fn a_click_and_a_drag_on_the_timeline_move_the_preview() {
    let mut window = open_recording().await;
    let page = window.html();
    assert!(page.contains("aria-label=\"Playhead\""), "{page}");
    assert!(page.contains(&x_run(1)), "{page}");

    window.seek(1.0);
    let page = window.html();
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&x_run(12)), "{page}");
    assert_eq!(window.readout(), "0m 1.0s / 1m 5.3s");

    window.seek(0.5);
    let page = window.html();
    assert!(page.contains(&x_run(6)), "{page}");
    assert!(!page.contains(&x_run(7)), "{page}");

    window.pointer_on_timeline("pointerdown", timeline_x(0.5), 1);
    window.pointer_on_timeline("pointermove", timeline_x(1.0), 1);
    let page = window.html();
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&x_run(12)), "{page}");
    window.pointer_on_timeline("pointerup", timeline_x(1.0), 0);
}

#[tokio::test]
async fn the_timeline_has_no_range_input_for_the_playhead() {
    let window = open_recording().await;
    let page = window.html();
    // The stylesheet names the range inputs of the form that the Plugin Filters
    // panel and the Analyzers panel share.
    let (_, page) = page.split_once("</style>").expect("the stylesheet");
    assert!(!page.contains("type=\"range\""), "{page}");
    assert!(!page.contains("class=\"playhead\""), "{page}");
}

#[tokio::test]
async fn an_edit_that_changes_time_keeps_the_project_time_of_the_playhead() {
    let mut window = open_recording().await;
    window.seek(1.0);
    assert!(window.html().contains(&x_run(11)));
    window.apply_speed("0", "10", "2");
    // Decision D-820-2: the playhead stays at 1 s of the timeline, which the
    // speed of 2 renders at 0.5 s, so the preview shows the same events.
    let page = window.html();
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&x_run(12)), "{page}");
    assert_eq!(window.readout(), "0m 0.5s / 1m 0.3s");
}

#[tokio::test]
async fn a_new_recording_starts_at_time_zero() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    window.seek(1.0);
    assert!(window.html().contains(&x_run(11)));

    window.click(window.open_button());
    window.settle().await;
    let page = window.html();
    assert!(page.contains(&x_run(1)), "{page}");
    assert!(!page.contains(&x_run(2)), "{page}");
    assert_eq!(window.readout(), READOUT_AT_ZERO);
}

#[tokio::test]
async fn a_new_recording_opens_with_the_whole_timeline() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    window.note_open_buttons();
    let whole = window.clip_style();
    window.click(window.zoom_in_button());
    assert_ne!(window.clip_style(), whole);

    window.click(window.open_button());
    window.settle().await;
    assert_eq!(window.clip_style(), whole);
}

/// Decision D-864-2: a drag of the bar of the annotation that the form edits
/// keeps the edit open.
#[tokio::test]
async fn a_drag_of_the_bar_of_the_annotation_in_edit_keeps_the_edit_open() {
    let mut window = open_recording().await;
    let add = window.add_annotation_button();
    let [start, duration, text, ..] = window.annotation_fields();
    window.type_into(start, "10");
    window.type_into(duration, "5");
    window.type_into(text, "Build");
    window.click(add);
    // The row of the annotation has the buttons Edit and Remove, in this order.
    let edit = window.newest[0];
    let bars = window.newest_listeners_of("pointerdown");
    let [bar] = bars[..] else {
        panic!("one bar expected: {bars:?}")
    };
    window.click(edit);
    window.type_into(text, "Typed");

    window.pointer_on(bar, "pointerdown", timeline_x(12.0), 1);
    window.pointer_on_timeline("pointermove", timeline_x(19.0), 1);
    window.pointer_on_timeline("pointerup", timeline_x(19.0), 0);

    let form = text_between(&window.html(), "<h3>Annotations</h3>", "Cancel</button>");
    assert!(form.contains("Save Annotation"), "{form}");
    for value in ["17", "5", "Typed"] {
        assert!(
            form.contains(&format!("value=\"{value}\"")),
            "{value} in {form}"
        );
    }
}

/// The key `i` of the selection, with no modifier.
const SELECT_FROM_KEY: Press = Press {
    text: "i",
    code: Code::KeyI,
    modifiers: Modifiers::empty(),
};

#[tokio::test]
async fn a_new_recording_opens_with_no_selection() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    window.note_open_buttons();
    assert!(!window.html().contains(SELECTION_CLASS));
    window.press(window.timeline_view(), &SELECT_FROM_KEY);
    assert!(window.html().contains(SELECTION_CLASS), "{}", window.html());

    window.click(window.open_button());
    window.settle().await;
    assert!(!window.html().contains(SELECTION_CLASS));
}

/// The class of the band of the selection.
const SELECTION_CLASS: &str = "class=\"timeline-selection\"";

#[tokio::test]
async fn a_selected_region_gets_a_speed_with_no_typed_times() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    assert_eq!(window.speed_field_texts(), ["10", "20", ""]);

    let [_, _, speed_field] = window.speed_fields();
    window.type_into(speed_field, "2");
    window.click(window.apply_button());

    let page = window.html();
    assert!(page.contains(&speed_row("10 s to 20 s", "2")), "{page}");
    assert!(page.contains(&edited_row("1m 0.3s")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_selection_fills_the_times_after_the_edits_before_it() {
    let mut window = open_recording().await;
    window.apply_speed("0", "10", "2");
    let remove = window.remove_button();

    // The timeline shows the times before the filters. The speed of 2 on the
    // first 10 s moves the selected region 5 s to the left.
    window.select_region(20.0, 30.0).await;
    assert_eq!(window.speed_field_texts(), ["15", "25", "2"]);

    // The new speed makes the region 5 s long. The selection stays on the
    // same content, so its times follow each edit.
    window.click(window.apply_button());
    let page = window.html();
    assert!(page.contains(&speed_row("15 s to 25 s", "2")), "{page}");
    assert!(page.contains(&edited_row("0m 55.3s")), "{page}");
    assert_eq!(window.speed_field_texts(), ["15", "20", "2"]);

    // The Remove button of the first speed: the second one now covers 15 s to
    // 25 s of the timeline, which holds the first half of the selection.
    window.click(remove);
    assert_eq!(window.speed_field_texts(), ["17.5", "25", "2"]);
}

#[tokio::test]
async fn a_selection_fills_whole_milliseconds() {
    let mut window = open_recording().await;
    // The speed of 3 makes the first 10 s 3.333... s long.
    window.apply_speed("0", "10", "3");
    window.select_region(20.0, 30.0).await;
    assert_eq!(window.speed_field_texts(), ["13.333", "23.333", "3"]);
}

#[tokio::test]
async fn a_person_types_over_the_times_of_the_selection() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let [start_field, end_field, speed_field] = window.speed_fields();
    window.type_into(end_field, "16");
    assert_eq!(window.speed_field_texts(), ["10", "16", ""]);
    window.type_into(start_field, "12");
    assert_eq!(window.speed_field_texts(), ["12", "16", ""]);

    window.type_into(speed_field, "2");
    window.click(window.apply_button());

    let page = window.html();
    assert!(page.contains(&speed_row("12 s to 16 s", "2")), "{page}");
    assert!(page.contains(&edited_row("1m 3.3s")), "{page}");
    // The typed times are not the times of the selection, so no edit moves
    // them.
    assert_eq!(window.speed_field_texts(), ["12", "16", "2"]);
}

#[tokio::test]
async fn a_new_selection_fills_the_times_that_a_person_typed_over() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let [start_field, end_field, _] = window.speed_fields();
    window.type_into(end_field, "16");

    window.select_region(30.0, 40.0).await;
    assert_eq!(window.speed_field_texts(), ["30", "40", ""]);

    // The key `i` at the playhead, which is at the start of the selection,
    // selects the same region again.
    window.type_into(start_field, "35");
    assert_eq!(window.speed_field_texts(), ["35", "40", ""]);
    window.press(window.timeline_view(), &SELECT_FROM_KEY);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["30", "40", ""]);
}

#[tokio::test]
async fn a_drag_over_the_same_region_fills_the_times_that_a_person_typed_over() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let [_, end_field, _] = window.speed_fields();
    window.type_into(end_field, "16");
    assert_eq!(window.speed_field_texts(), ["10", "16", ""]);

    // The one move of this drag gives the region that is selected already. It
    // is a new selection, as after a drag with more moves.
    window.select_region(10.0, 20.0).await;
    assert_eq!(window.speed_field_texts(), ["10", "20", ""]);
}

#[tokio::test]
async fn escape_during_a_click_on_a_track_keeps_the_typed_times() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let [_, end_field, _] = window.speed_fields();
    window.type_into(end_field, "16");

    // The pointer does not move, so the press selects nothing, and the cancel
    // has no selection to put back.
    let tracks = window.timeline_tracks();
    window.pointer_on(tracks, "pointerdown", timeline_x(30.0), 1);
    window.press_named(window.timeline_view(), Key::Escape);
    window.settle().await;

    assert_eq!(window.speed_field_texts(), ["10", "16", ""]);
}

#[tokio::test]
async fn a_cancel_of_a_region_drag_puts_back_the_typed_times() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let [_, end_field, _] = window.speed_fields();
    window.type_into(end_field, "16");

    // Escape during a drag puts back the state of before the press: the
    // earlier selection, and the typed times over it.
    let tracks = window.timeline_tracks();
    window.pointer_on(tracks, "pointerdown", timeline_x(30.0), 1);
    window.pointer_on_timeline("pointermove", timeline_x(40.0), 1);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["30", "40", ""]);
    window.press_named(window.timeline_view(), Key::Escape);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["10", "16", ""]);

    // A cancel of the pointer does the same.
    let tracks = window.timeline_tracks();
    window.pointer_on(tracks, "pointerdown", timeline_x(30.0), 1);
    window.pointer_on_timeline("pointermove", timeline_x(40.0), 1);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["30", "40", ""]);
    window.pointer_on_timeline("pointercancel", timeline_x(40.0), 0);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["10", "16", ""]);
}

#[tokio::test]
async fn the_typed_times_come_back_when_the_selection_goes_away() {
    let mut window = open_recording().await;
    let [start_field, end_field, _] = window.speed_fields();
    window.type_into(start_field, "1");
    window.type_into(end_field, "2");

    // Escape during a drag puts back the state of before the press: no
    // selection, and the typed times.
    let tracks = window.timeline_tracks();
    window.pointer_on(tracks, "pointerdown", timeline_x(10.0), 1);
    window.pointer_on_timeline("pointermove", timeline_x(20.0), 1);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["10", "20", ""]);
    window.press_named(window.timeline_view(), Key::Escape);
    window.settle().await;
    assert_eq!(window.speed_field_texts(), ["1", "2", ""]);
}

#[tokio::test]
async fn a_selected_region_gets_each_fast_forward_with_no_typed_times() {
    // The region holds lines 6 to 15. Each case: the button, the mode in the
    // row, and the duration after the edit.
    let cases = [
        (FastForwardButton::SkipToEnd, "skip to end", 55.3),
        // 10 s at 20 times the speed take 0.5 s.
        (
            FastForwardButton::Accelerate,
            "accelerate at 20\u{d7}",
            55.8,
        ),
        // The summary drops lines 9 to 12, which hold 3 s.
        (
            FastForwardButton::Summarize,
            "summary of the first 3 and the last 3 lines",
            62.3,
        ),
    ];
    for (button, mode, duration) in cases {
        let mut loaded = line_recording();
        loaded.recording.duration = FIXTURE_DURATION;
        loaded.metadata.duration = FIXTURE_DURATION;
        let mut window = open_loaded(loaded).await;
        window.select_region(5.5, 15.5).await;
        assert_eq!(
            window.fast_forward_field_texts(),
            ["5.5", "15.5", "20", "3", "3"]
        );

        window.click(window.fast_forward_button(button));

        let page = window.html();
        let row = fast_forward_row(&format!("5.5 s to 15.5 s: {mode}"));
        assert!(page.contains(&row), "{row} missing in {page}");
        let edited = edited_row(&format_duration(duration));
        assert!(page.contains(&edited), "{edited} missing in {page}");
        assert!(!page.contains("role=\"alert\""), "{page}");
    }
}

#[tokio::test]
async fn a_selection_fills_the_fast_forward_times_after_the_edits_before_it() {
    let mut window = open_recording().await;
    window.apply_speed("0", "10", "2");

    // The timeline shows the times before the filters. The speed of 2 on the
    // first 10 s moves the selected region 5 s to the left.
    window.select_region(20.0, 30.0).await;
    assert_eq!(
        window.fast_forward_field_texts(),
        ["15", "25", "20", "3", "3"]
    );
    window.click(window.fast_forward_button(FastForwardButton::Accelerate));
    let page = window.html();
    let row = fast_forward_row("15 s to 25 s: accelerate at 20\u{d7}");
    assert!(page.contains(&row), "{row} missing in {page}");
    assert!(page.contains(&edited_row(&format_duration(50.8))), "{page}");

    // The region is 0.5 s long now, and its times stay on the same content.
    assert_eq!(
        window.fast_forward_field_texts(),
        ["15", "15.5", "20", "3", "3"]
    );
}

#[tokio::test]
async fn a_fast_forward_of_a_selection_with_no_length_left_shows_the_reason() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let skip = window.fast_forward_button(FastForwardButton::SkipToEnd);
    window.click(skip);
    assert_eq!(
        window.fast_forward_field_texts(),
        ["10", "10", "20", "3", "3"]
    );

    window.click(skip);
    let page = window.html();
    let banner = "Failed to fast-forward: the end must come after the start";
    assert!(page.contains(banner), "{banner} missing in {page}");
    assert_eq!(page.matches(": skip to end").count(), 1, "{page}");
    assert!(page.contains(&edited_row(&format_duration(55.3))), "{page}");
}

#[tokio::test]
async fn a_person_types_over_the_times_of_the_selection_in_one_panel_only() {
    let mut window = open_recording().await;
    window.select_region(10.0, 20.0).await;
    let [start_field, end_field, ..] = window.fast_forward_fields();
    window.type_into(end_field, "16");
    assert_eq!(
        window.fast_forward_field_texts(),
        ["10", "16", "20", "3", "3"]
    );
    window.type_into(start_field, "12");
    assert_eq!(
        window.fast_forward_field_texts(),
        ["12", "16", "20", "3", "3"]
    );
    assert_eq!(window.speed_field_texts(), ["10", "20", ""]);

    window.click(window.fast_forward_button(FastForwardButton::SkipToEnd));
    let page = window.html();
    let row = fast_forward_row("12 s to 16 s: skip to end");
    assert!(page.contains(&row), "{row} missing in {page}");
    assert!(page.contains(&edited_row(&format_duration(61.3))), "{page}");

    // A new selection takes the place of the typed times. It comes after the
    // 4 s that the fast-forward removed.
    window.select_region(30.0, 40.0).await;
    assert_eq!(
        window.fast_forward_field_texts(),
        ["26", "36", "20", "3", "3"]
    );
}

#[tokio::test]
async fn a_click_past_an_edge_of_the_timeline_seeks_that_end() {
    let mut window = open_recording().await;
    window.click_timeline_at(5000.0);
    let page = window.html();
    assert_eq!(window.readout(), "1m 5.3s / 1m 5.3s");
    assert!(page.contains(&x_run(42)), "{page}");
    window.click_timeline_at(-40.0);
    assert_eq!(window.readout(), READOUT_AT_ZERO);
}

/// The readout of the fixture at time zero.
const READOUT_AT_ZERO: &str = "0m 0.0s / 1m 5.3s";

#[tokio::test]
async fn the_toolbar_shows_the_time_and_stop_returns_to_the_start() {
    let mut window = open_recording().await;
    let page = window.html();
    assert!(page.contains(">Play</button>"), "{page}");
    assert!(page.contains(">Stop</button>"), "{page}");
    assert_eq!(window.readout(), READOUT_AT_ZERO);

    window.seek(1.0);
    assert_eq!(window.readout(), "0m 1.0s / 1m 5.3s");

    window.click(window.stop_button());
    assert_eq!(window.readout(), READOUT_AT_ZERO);
    let page = window.html();
    assert!(page.contains(&x_run(1)), "{page}");
    assert!(!page.contains(&x_run(2)), "{page}");
}

#[tokio::test]
async fn play_moves_the_playhead_and_pause_holds_it() {
    let mut window = open_recording().await;
    window.click(window.play_button());
    assert_eq!(window.play_label(), "Pause");

    window.settle().await;
    let readout = window.readout();
    assert!(!readout.starts_with("0m 0.0s"), "{readout}");
    let page = window.html();
    assert!(!page.contains(&x_run(1)), "{page}");

    window.click(window.play_button());
    assert_eq!(window.play_label(), "Play");
    let held = window.readout();
    window.settle().await;
    assert_eq!(window.readout(), held);
}

#[tokio::test]
async fn playback_stops_at_the_end() {
    let mut loaded = fixture();
    loaded.recording.duration = 0.2;
    let mut window = open_loaded(loaded).await;
    window.click(window.play_button());
    assert_eq!(window.play_label(), "Pause");

    window.settle().await;

    assert_eq!(window.play_label(), "Play");
    assert_eq!(window.readout(), "0m 0.2s / 0m 0.2s");
}

#[tokio::test]
async fn play_at_the_end_starts_again_from_the_beginning() {
    let mut window = open_recording().await;
    window.seek(FIXTURE_DURATION);
    assert_eq!(window.readout(), "1m 5.3s / 1m 5.3s");

    window.click(window.play_button());

    assert_eq!(window.readout(), READOUT_AT_ZERO);
    assert_eq!(window.play_label(), "Pause");
    window.click(window.play_button());
}

#[tokio::test]
async fn a_new_recording_opens_stopped() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    window.note_open_buttons();
    window.click(window.play_button());
    assert_eq!(window.play_label(), "Pause");

    window.click(window.open_button());
    window.settle().await;

    assert_eq!(window.play_label(), "Play");
    assert_eq!(window.readout(), READOUT_AT_ZERO);
}

/// The page markup of the option of `choice`, selected or not.
fn theme_option(choice: PreviewTheme, selected: bool) -> String {
    let flag = if selected { " selected=true" } else { "" };
    format!(
        "<option value=\"{}\"{flag}>{}</option>",
        choice.name(),
        choice.label()
    )
}

#[tokio::test]
async fn the_theme_menu_lists_the_five_themes() {
    let window = open_recording().await;
    let page = window.html();
    // The redaction panel and the color scheme panel have menus of their own,
    // so the test reads only the label of the theme menu.
    let theme = text_between(&page, "<label class=\"preview-theme\">", "</label>");
    assert!(theme.starts_with("Theme<select"), "{theme}");
    assert_eq!(theme.matches("<select").count(), 1, "{theme}");
    assert_eq!(theme.matches("<option").count(), 5, "{theme}");
    let menu = text_between(&theme, "<select", "</select>");
    let listed: String = PreviewTheme::ALL
        .into_iter()
        .map(|choice| theme_option(choice, choice == PreviewTheme::Auto))
        .collect();
    assert!(menu.ends_with(&listed), "{menu}");
}

#[tokio::test]
async fn a_chosen_theme_recolors_the_preview() {
    let mut window = open_recording().await;
    window.seek(1.0);

    window.choose(window.theme_menu(), "dracula");

    let page = window.html();
    assert!(
        page.contains("class=\"preview-screen\" style=\"background-color:#282a36\""),
        "{page}"
    );
    assert!(
        page.contains("style=\"color:#f8f8f2;background-color:#282a36\""),
        "{page}"
    );
    let terminal = text_between(&page, "class=\"terminal\"", "<div class=\"timeline\">");
    assert!(!terminal.contains("background-color:#000000"), "{terminal}");
    assert!(page.contains(&theme_option(PreviewTheme::Dracula, true)));
    assert!(page.contains(&theme_option(PreviewTheme::Auto, false)));
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&x_run(12)), "{page}");
}

#[tokio::test]
async fn an_unknown_theme_name_changes_nothing() {
    let mut window = open_recording().await;
    let menu = window.theme_menu();
    // Leave the default first, so a reset to Auto shows as a change.
    window.choose(menu, PreviewTheme::Dracula.name());

    for name in ["black", "Dracula", ""] {
        window.choose(menu, name);
        let page = window.html();
        assert!(
            page.contains("class=\"preview-screen\" style=\"background-color:#282a36\""),
            "{name}: {page}"
        );
        assert!(
            page.contains("style=\"color:#f8f8f2;background-color:#282a36\""),
            "{name}: {page}"
        );
        assert!(page.contains(&theme_option(PreviewTheme::Dracula, true)));
        assert!(page.contains(&theme_option(PreviewTheme::Auto, false)));
    }
}

#[tokio::test]
async fn the_theme_stays_when_a_new_recording_opens() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    window.choose(window.theme_menu(), "monokai");
    let page = window.html();
    assert!(
        page.contains("style=\"background-color:#272822\""),
        "{page}"
    );

    window.click(window.open_button());
    window.settle().await;

    let page = window.html();
    assert!(
        page.contains("style=\"background-color:#272822\""),
        "{page}"
    );
    assert!(page.contains(&theme_option(PreviewTheme::Monokai, true)));
}

/// The declarations of the rule that starts with `selector`, from the style sheet.
fn rule_body(selector: &str) -> String {
    text_between(STYLE, &format!("{selector} {{"), "}")
}

/// The marks of the redactions are children of the rows of the tracks. Thus
/// their labels stay over the first track when the tracks scroll.
#[test]
fn the_marks_of_the_redactions_start_at_the_top_of_the_rows() {
    let rows = rule_body(".timeline-rows");
    assert!(rows.contains("position: relative;"), "{rows}");
    let mark = rule_body(".redaction-mark");
    assert!(mark.contains("top: 0;"), "{mark}");
}

/// A mark goes from its line to the right edge of the rows. Thus its label
/// stays at the line when it fits, and moves to the left when it does not.
#[test]
fn the_label_of_a_mark_of_a_redaction_moves_left_at_the_right_edge() {
    let mark = rule_body(".redaction-mark");
    for declaration in ["right: 0;", "display: flex;", "justify-content: flex-end;"] {
        assert!(mark.contains(declaration), "{declaration} in {mark}");
    }
    let label = rule_body(".redaction-mark-label");
    for declaration in ["flex: none;", "margin-right: auto;"] {
        assert!(label.contains(declaration), "{declaration} in {label}");
    }
    assert!(!label.contains("position: absolute;"), "{label}");
    let line = format!(
        "border-left: {}px solid",
        crate::ui::timeline::REDACTION_LINE_WIDTH
    );
    assert!(mark.contains(&line), "{line} in {mark}");
}

/// The `z-index` of the rule that starts with `selector`, or `None` when the
/// rule sets none.
fn z_index(selector: &str) -> Option<i32> {
    rule_body(selector)
        .split(';')
        .find_map(|declaration| declaration.trim().strip_prefix("z-index:"))
        .map(|value| value.trim().parse().expect("a whole z-index"))
}

/// The label of a redaction scrolls with the tracks, and the label of a size
/// change does not. When the two meet, the label of the redaction is on top, so
/// its count shows and its press gets to the clip.
#[test]
fn the_label_of_a_redaction_is_above_the_label_of_a_size_change() {
    let size = z_index(".size-mark").expect("a z-index of the size mark");
    let label = z_index(".redaction-mark-label");
    assert!(label > Some(size), "{label:?} is not above {size}");
    // A z-index of the mark makes a stacking context, and the z-index of the
    // label then counts only in that mark.
    assert_eq!(z_index(".redaction-mark"), None);
}

/// The bar of an annotation takes the press that starts its drag. A drag that
/// starts on selected text starts a drag of the browser, which cancels the
/// pointer, thus nobody can select the text of a bar.
#[test]
fn the_bar_of_an_annotation_takes_the_pointer_and_its_text_is_not_selectable() {
    let bar = rule_body(".annotation-mark");
    assert!(!bar.contains("pointer-events: none;"), "{bar}");
    for declaration in [
        "cursor: grab;",
        "-webkit-user-select: none;",
        "user-select: none;",
    ] {
        assert!(bar.contains(declaration), "{declaration} in {bar}");
    }
    let handle = rule_body(".annotation-mark-handle");
    for declaration in ["position: absolute;", "cursor: ew-resize;"] {
        assert!(handle.contains(declaration), "{declaration} in {handle}");
    }
}

/// A drag can put a bar over a bar that the view draws later. The bar of the drag
/// stays above it, and under the playhead.
#[test]
fn the_bar_of_a_drag_is_above_the_other_bars_and_under_the_playhead() {
    let bar = z_index(".annotation-mark");
    let playhead = z_index(".timeline-playhead");
    for class in [".annotation-mark-dragged", ".annotation-mark-resized"] {
        let dragged = z_index(class);
        assert!(dragged > bar && dragged < playhead, "{class}: {dragged:?}");
    }
}

/// The number of pixels of the declaration `property` in the rule `selector`.
fn pixels(selector: &str, property: &str) -> u32 {
    rule_body(selector)
        .split(';')
        .find_map(|declaration| declaration.trim().strip_prefix(property))
        .and_then(|value| value.strip_prefix(':'))
        .and_then(|value| value.trim().trim_end_matches("px").parse().ok())
        .unwrap_or_else(|| panic!("{selector} has no {property} in pixels"))
}

/// The bars of the zooms, the bars of the annotations, and the labels of the
/// pauses are at the bottom of the view. None of them covers another kind. The
/// bar of a zoom has no drag, thus a press on it goes to the clip below it.
#[test]
fn the_bar_of_a_zoom_is_above_the_annotations_and_below_the_label_of_a_pause() {
    let annotations_end =
        pixels(".annotation-mark", "bottom") + pixels(".annotation-mark", "height");
    let zoom = pixels(".zoom-mark", "bottom");
    assert!(zoom >= annotations_end, "{zoom} < {annotations_end}");
    let zooms_end = zoom + pixels(".zoom-mark", "height");
    let pause = pixels(".pause-mark-label", "bottom");
    assert!(pause >= zooms_end, "{pause} < {zooms_end}");

    let bar = rule_body(".zoom-mark");
    assert!(bar.contains("pointer-events: none;"), "{bar}");
    let label = rule_body(".zoom-mark-label");
    assert!(label.contains("pointer-events: auto;"), "{label}");
}

/// The selectors of the rules of the style sheet, in source order.
fn style_selectors() -> Vec<&'static str> {
    STYLE
        .split('}')
        .filter_map(|rule| rule.split_once('{'))
        .map(|(selector, _)| selector.trim())
        .collect()
}

/// The specificity of a CSS selector (Selectors Level 4, section 17). The
/// fields are in the order of the comparison: a field counts only when each
/// field before it is equal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Specificity {
    /// The id selectors.
    ids: u32,
    /// The class selectors and the pseudo-classes.
    classes: u32,
    /// The type selectors.
    types: u32,
}

impl Specificity {
    /// The specificity of `selector`. `:where()` adds nothing, and `:not()`
    /// and `:is()` add the specificity of their argument. A form that this
    /// function does not know fails the test, so that no count is wrong in
    /// silence.
    fn of(selector: &str) -> Self {
        /// The name at the start of `text`, and the text after it.
        fn split_name(text: &str) -> (&str, &str) {
            let end = text
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(text.len());
            text.split_at(end)
        }

        /// The argument at the start of `text`, which starts after a `(`, and
        /// the text after the `)` that closes it.
        fn split_argument(text: &str) -> Option<(&str, &str)> {
            let mut depth = 0_u32;
            for (index, character) in text.char_indices() {
                match character {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        let (argument, closed) = text.split_at(index);
                        return Some((argument, closed.strip_prefix(')')?));
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
            }
            None
        }

        let mut counts = Self::default();
        let mut rest = selector.trim();
        while let Some(next) = rest.chars().next() {
            rest = if let Some(after) = rest.strip_prefix('#') {
                counts.ids += 1;
                split_name(after).1
            } else if let Some(after) = rest.strip_prefix('.') {
                counts.classes += 1;
                split_name(after).1
            } else if let Some(after) = rest.strip_prefix(':') {
                let (name, after) = split_name(after);
                match after.strip_prefix('(') {
                    None => {
                        counts.classes += 1;
                        after
                    }
                    Some(inner) => {
                        let (argument, after) = split_argument(inner)
                            .unwrap_or_else(|| panic!("no ) after :{name}( in {selector}"));
                        let added = match name {
                            "where" => Self::default(),
                            "not" | "is" => Self::of(argument),
                            _ => panic!("no rule for :{name}() in {selector}"),
                        };
                        counts.ids += added.ids;
                        counts.classes += added.classes;
                        counts.types += added.types;
                        after
                    }
                }
            } else if let Some(after) = rest.strip_prefix([' ', '>', '+', '~', '*']) {
                after
            } else if next.is_ascii_alphabetic() {
                counts.types += 1;
                split_name(rest).1
            } else {
                panic!("no rule for {rest:?} in {selector:?}")
            };
        }
        counts
    }
}

/// The hover rule of every button must lose to the hover rule of the Dismiss
/// button of the error banner. Else the dark text of that button stands on the
/// dark hover color of the other buttons, on a pink banner.
#[test]
fn the_dismiss_button_keeps_its_own_hover_color() {
    let selectors = style_selectors();
    // The cascade takes the rule of the higher specificity, and of two equal
    // specificities, the rule that comes later.
    let rank = |selector: &str| {
        let position = selectors
            .iter()
            .position(|candidate| *candidate == selector)
            .unwrap_or_else(|| panic!("no rule {selector} in {STYLE}"));
        (Specificity::of(selector), position)
    };
    let dismiss = rank(".error-dismiss:hover");
    let every_button: Vec<&str> = selectors
        .iter()
        .copied()
        .filter(|selector| selector.starts_with("button:hover"))
        .collect();
    assert!(!every_button.is_empty(), "no button:hover rule in {STYLE}");
    for selector in every_button {
        assert!(
            dismiss > rank(selector),
            "{selector} {:?} beats .error-dismiss:hover {dismiss:?}",
            rank(selector)
        );
    }
}

/// An error of `beta` holds line feeds, and its last line can be a command to
/// copy. The banner must not join its lines.
#[test]
fn the_error_banner_keeps_the_lines_of_a_message() {
    let banner = rule_body(".error-banner");
    assert!(banner.contains("white-space: pre-wrap;"), "{banner}");
    assert!(banner.contains("overflow-wrap: anywhere;"), "{banner}");
    // The button inherits both rules, thus a long message can make it narrow.
    let dismiss = rule_body(".error-dismiss");
    assert!(dismiss.contains("flex-shrink: 0;"), "{dismiss}");
}

/// A long output of FFmpeg goes below the window, which does not scroll. The
/// reason is near the end of the output.
#[test]
fn a_long_error_scrolls_in_the_banner() {
    let text = rule_body(".error-text");
    for declaration in [
        "flex: 1;",
        "display: flex;",
        "flex-direction: column-reverse;",
        "max-height: 200px;",
        "overflow: auto;",
    ] {
        assert!(text.contains(declaration), "no {declaration} in {text}");
    }
}

#[test]
fn the_style_sheet_fits_the_grid_to_the_pane() {
    let pane = rule_body(".preview-screen");
    assert!(pane.contains("container-type: size"), "{pane}");
    let terminal = rule_body(".terminal");
    let size = text_between(&terminal, "font-size:", ";");
    // A cell is 0.6 em wide and one line high, so the rows divide the height
    // by the line height of the same rule.
    let line_height = text_between(&terminal, "line-height:", ";");
    let line_height = line_height.trim();
    assert_eq!(
        size.trim(),
        format!(
            "min(calc(100cqw / (var(--columns) * 0.6)), \
             calc(100cqh / (var(--rows) * {line_height})))"
        )
    );
}

/// The transition controls of a clip row take a line of their own, under the
/// title and the move buttons. On one line with the two buttons, the controls
/// are wider than the properties panel, and the title, the one item that
/// shrinks, gets no width.
#[test]
fn the_transition_controls_of_a_clip_row_take_a_line_of_their_own() {
    let row = rule_body(".clip-row");
    assert!(row.contains("flex-wrap: wrap;"), "{row}");
    let transition = rule_body(".clip-transition");
    assert!(transition.contains("flex-basis: 100%;"), "{transition}");
}

#[tokio::test]
async fn the_color_scheme_panel_shows_its_fields_and_menus() {
    let window = open_recording().await;
    let page = window.html();
    for text in [
        "Color Scheme",
        "Times are in seconds, on the timeline after the filters above. Leave both times empty for the whole timeline.",
        "Start (s)",
        "End (s)",
        "Target theme",
        "Default colors",
        "Color cube (16-231)",
        "Grayscale (232-255)",
        "Truecolor",
        "Auto",
        "Dracula",
        "Monokai",
        "Solarized Dark",
        "Solarized Light",
        "As in the theme",
        "Swapped",
        "Keep",
        "Nearest theme color",
        "Invert",
        "Invert lightness",
        "Apply Color Scheme",
    ] {
        assert!(page.contains(text), "{text} missing in {page}");
    }
    assert!(!page.contains("role=\"alert\""), "{page}");
}

/// The page markup of the row of a color scheme filter.
fn color_row(text: &str) -> String {
    format!("<span>{text}</span>")
}

/// The menu values of a color scheme with every option at its default.
const DEFAULT_MENUS_WITH_LIGHT: [&str; 5] = ["solarized-light", "theme", "keep", "keep", "keep"];

#[tokio::test]
async fn applying_a_color_scheme_adds_a_row_and_recolors_the_preview() {
    let mut window = open_recording().await;
    window.seek(1.0);

    window.apply_color_scheme("", "", DEFAULT_MENUS_WITH_LIGHT);

    let page = window.html();
    assert!(
        page.contains(&color_row("the whole timeline: Solarized Light")),
        "{page}"
    );
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(
        page.contains("class=\"preview-screen\" style=\"background-color:#fdf6e3\""),
        "{page}"
    );
}

#[tokio::test]
async fn the_color_scheme_panel_starts_at_the_default_of_each_menu() {
    let mut window = open_recording().await;
    let [start, end] = window.color_fields();
    window.type_into(start, "1");
    window.type_into(end, "2");

    window.click(window.apply_color_button());

    let page = window.html();
    assert!(page.contains(&color_row("1 s to 2 s: Auto")), "{page}");
}

#[tokio::test]
async fn a_row_names_each_option_that_is_not_the_default() {
    let mut window = open_recording().await;

    window.apply_color_scheme(
        "10",
        "20",
        [
            "dracula",
            "swapped",
            "nearest",
            "invert",
            "invert-lightness",
        ],
    );

    let page = window.html();
    assert!(
        page.contains(&color_row(
            "10 s to 20 s: Dracula, swapped colors, nearest cube colors, \
             inverted grayscale, inverted truecolor lightness"
        )),
        "{page}"
    );
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn removing_a_color_scheme_row_restores_the_theme_background() {
    let mut window = open_recording().await;
    window.seek(1.0);
    window.apply_color_scheme("", "", DEFAULT_MENUS_WITH_LIGHT);
    assert!(window.html().contains("background-color:#fdf6e3"));

    window.click(window.remove_button());

    let page = window.html();
    assert!(!page.contains("Solarized Light</span>"), "{page}");
    assert!(!page.contains("background-color:#fdf6e3"), "{page}");
    assert!(
        page.contains("class=\"preview-screen\" style=\"background-color:#000000\""),
        "{page}"
    );
}

#[tokio::test]
async fn a_bad_color_scheme_range_shows_the_reason_and_adds_no_row() {
    let cases = [
        (("abc", "20"), "the start is not a number"),
        (("10", ""), "the end is not a number"),
        (("10", "5"), "the end must come after the start"),
        (("-1", "20"), "Invalid time: -1"),
    ];
    for ((start, end), reason) in cases {
        let mut window = open_recording().await;
        window.apply_color_scheme(start, end, DEFAULT_MENUS_WITH_LIGHT);
        let page = window.html();
        let banner = format!("Failed to change the color scheme: {reason}");
        assert!(page.contains(&banner), "{banner} missing in {page}");
        assert!(!page.contains("class=\"edit-row\""), "{page}");
    }
}

#[tokio::test]
async fn a_speed_row_and_a_color_scheme_row_keep_their_own_remove() {
    let mut window = open_recording().await;
    window.apply_speed("10", "20", "2");
    let remove_speed = window.remove_button();
    window.apply_color_scheme("", "", DEFAULT_MENUS_WITH_LIGHT);
    let remove_color = window.remove_button();

    window.click(remove_color);
    let page = window.html();
    assert!(page.contains(&speed_row("10 s to 20 s", "2")), "{page}");
    assert!(!page.contains("Solarized Light</span>"), "{page}");

    window.click(remove_speed);
    let page = window.html();
    assert!(!page.contains(" at 2\u{d7}"), "{page}");
}

// The keystroke HUD panel.

use crate::filters::keystroke_hud::{HudOptions, Position};

/// The text of the ten fields of the keystroke HUD panel.
#[derive(Clone, Debug)]
struct HudText {
    start: String,
    end: String,
    position: String,
    duration: String,
    fade: String,
    theme: String,
    text: String,
    accent: String,
    background: String,
    border: String,
}

impl Default for HudText {
    /// Empty times, for the whole timeline, and the text of each option of
    /// `HudOptions::default()`.
    fn default() -> Self {
        let options = HudOptions::default();
        Self {
            start: String::new(),
            end: String::new(),
            position: options.position.as_str().to_owned(),
            duration: options.duration.to_string(),
            fade: options.fade.to_string(),
            theme: options.theme,
            text: options.text.to_hex(),
            accent: options.accent.to_hex(),
            background: options.background.to_hex(),
            border: options.border.to_hex(),
        }
    }
}

impl HudText {
    /// The text of each field, in the order of `Window::hud_fields`.
    fn values(&self) -> [&str; 10] {
        [
            &self.start,
            &self.end,
            &self.position,
            &self.duration,
            &self.fade,
            &self.theme,
            &self.text,
            &self.accent,
            &self.background,
            &self.border,
        ]
    }
}

/// The heading of the keystroke HUD panel, as the page shows it.
const HUD_HEADING_MARKUP: &str = "<h3>Keystroke HUD</h3>";
/// The end of the Add Keystroke HUD button, as the page shows it.
const ADD_HUD_MARKUP: &str = ">Add Keystroke HUD</button>";
/// The start of the banner of a keystroke HUD that the panel does not add.
const HUD_FAILED: &str = "Failed to add the keystroke HUD";
/// The row of a keystroke HUD with the default options on the whole timeline.
const DEFAULT_HUD_ROW: &str = "the whole timeline: Top right, 1.5 s, fade 0.2 s";

/// The page markup of the row of a keystroke HUD filter.
fn hud_row(text: &str) -> String {
    format!("<span>{text}</span>")
}

/// The markup of the keystroke HUD panel from its heading to its button.
fn hud_panel(page: &str) -> String {
    text_between(page, HUD_HEADING_MARKUP, ADD_HUD_MARKUP)
}

/// The page markup of an option of a menu, selected or not.
fn menu_option(value: &str, label: &str, selected: bool) -> String {
    let flag = if selected { " selected=true" } else { "" };
    format!("<option value=\"{value}\"{flag}>{label}</option>")
}

/// The keys of the password of the tests of the keystroke HUD. No character
/// of it is an `x`, the output of the fixture.
const PASSWORD: &str = "hunter2";
/// A time of the playhead at which the box of the HUD shows the whole password.
const PASSWORD_SHOWN_AT: f64 = 2.0;

/// The fixture, with one input event for each key of `PASSWORD`, 0.1 s apart
/// from 1.0 s on. No output echoes a key, as at a password prompt. Thus only
/// the box of a keystroke HUD can show the keys.
fn password_recording() -> LoadedRecording {
    let mut loaded = fixture();
    for (index, key) in PASSWORD.chars().enumerate() {
        loaded.recording.events[10 + index] = Event {
            time: 1.0 + 0.1 * index as f64,
            event_type: EventType::Input,
            data: key.to_string(),
        };
    }
    loaded
}

/// The text of the terminal of the preview, with no markup.
fn screen_text(page: &str) -> String {
    let screen = text_between(page, "class=\"preview-screen\"", "<div class=\"timeline\">");
    let mut text = String::new();
    // The text starts inside the start tag of the screen.
    let mut in_tag = true;
    for ch in screen.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    text
}

#[tokio::test]
async fn the_keystroke_hud_panel_starts_at_the_default_options() {
    let window = open_recording().await;
    let page = window.html();
    let panel = hud_panel(&page);
    for text in [
        "Times are in seconds, on the timeline after the filters above. Leave both times empty for the whole timeline.",
        "A redaction always runs before each keystroke HUD. Thus a redaction of the input events also hides the keys in the box.",
        "A new color scheme goes after each keystroke HUD. Add a color scheme before you add a HUD, so that a fade starts from the background of the color scheme.",
        "Start (s)",
        "End (s)",
        "Position",
        "Duration (s)",
        "Fade (s)",
        "Theme",
        "Text color",
        "Accent color",
        "Background",
        "Border",
    ] {
        assert!(panel.contains(text), "{text} missing in {panel}");
    }
    let defaults = HudOptions::default();
    for value in [
        defaults.duration.to_string(),
        defaults.fade.to_string(),
        defaults.text.to_hex(),
        defaults.accent.to_hex(),
        defaults.background.to_hex(),
        defaults.border.to_hex(),
    ] {
        let markup = format!("value=\"{value}\"");
        assert!(panel.contains(&markup), "{markup} missing in {panel}");
    }
    let positions = [
        "Top left",
        "Top center",
        "Top right",
        "Bottom left",
        "Bottom center",
        "Bottom right",
    ];
    for (position, label) in Position::ALL.into_iter().zip(positions) {
        let option = menu_option(position.as_str(), label, position == defaults.position);
        assert!(panel.contains(&option), "{option} missing in {panel}");
    }
    let themes = [
        ("auto", "Auto"),
        ("black", "Black"),
        ("dracula", "Dracula"),
        ("monokai", "Monokai"),
        ("solarized-dark", "Solarized Dark"),
        ("solarized-light", "Solarized Light"),
    ];
    for (theme, label) in themes {
        let option = menu_option(theme, label, theme == defaults.theme);
        assert!(panel.contains(&option), "{option} missing in {panel}");
    }
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn adding_a_keystroke_hud_at_the_defaults_adds_a_row_and_keeps_the_duration() {
    let mut window = open_recording().await;

    window.click(window.add_hud_button());

    let page = window.html();
    assert!(page.contains(&hud_row(DEFAULT_HUD_ROW)), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_keystroke_hud_row_names_each_option_that_is_not_the_default() {
    let mut window = open_recording().await;

    window.add_keystroke_hud(&HudText {
        start: "10".into(),
        end: "20".into(),
        position: "bottom-left".into(),
        duration: "2".into(),
        fade: "0".into(),
        theme: "dracula".into(),
        text: "#000000".into(),
        accent: "#FF0000".into(),
        background: "#ffffff".into(),
        border: "#00ff00".into(),
    });

    let page = window.html();
    let row = hud_row(
        "10 s to 20 s: Bottom left, 2 s, no fade, theme Dracula, text #000000, \
         accent #ff0000, background #ffffff, border #00ff00",
    );
    assert!(page.contains(&row), "{row} missing in {page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_bad_keystroke_hud_shows_the_reason_and_adds_no_row() {
    let base = HudText::default;
    let cases = [
        (
            HudText {
                start: "abc".into(),
                end: "20".into(),
                ..base()
            },
            "the start is not a number",
        ),
        (
            HudText {
                start: "10".into(),
                end: "5".into(),
                ..base()
            },
            "the end must come after the start",
        ),
        (
            HudText {
                duration: "abc".into(),
                ..base()
            },
            "the duration is not a number",
        ),
        (
            HudText {
                duration: "0".into(),
                ..base()
            },
            "the option \"duration\" must be a number of seconds above zero",
        ),
        (
            HudText {
                fade: "".into(),
                ..base()
            },
            "the fade is not a number",
        ),
        (
            HudText {
                fade: "-0.5".into(),
                ..base()
            },
            "the option \"fade\" must be a number of seconds, zero or more",
        ),
        (
            HudText {
                position: "middle".into(),
                ..base()
            },
            "the option \"position\" must be one of top-left, top-center, \
             top-right, bottom-left, bottom-center, bottom-right",
        ),
        (
            HudText {
                theme: "nord".into(),
                ..base()
            },
            "the option \"theme\" must be one of auto, black, dracula, monokai, \
             solarized-dark, solarized-light",
        ),
        (
            HudText {
                text: "red".into(),
                ..base()
            },
            "the option \"text\" must be a color in the form \"#rrggbb\"",
        ),
        (
            HudText {
                accent: "#12345".into(),
                ..base()
            },
            "the option \"accent\" must be a color in the form \"#rrggbb\"",
        ),
        (
            HudText {
                background: "#gggggg".into(),
                ..base()
            },
            "the option \"background\" must be a color in the form \"#rrggbb\"",
        ),
        (
            HudText {
                border: "".into(),
                ..base()
            },
            "the option \"border\" must be a color in the form \"#rrggbb\"",
        ),
    ];
    for (text, reason) in cases {
        let mut window = open_recording().await;
        window.add_keystroke_hud(&text);
        let page = window.html();
        // The page writes each quote of the reason as a character reference.
        let banner = format!("{HUD_FAILED}: {}", reason.replace('"', "&#34;"));
        assert!(page.contains(&banner), "{banner} missing in {page}");
        assert!(!page.contains("class=\"edit-row\""), "{text:?}: {page}");
        assert_eq!(window.history_disabled(), [true, true], "{text:?}");
    }
}

#[tokio::test]
async fn a_good_keystroke_hud_after_a_bad_one_removes_the_banner() {
    let mut window = open_recording().await;
    window.add_keystroke_hud(&HudText {
        duration: "abc".into(),
        ..HudText::default()
    });
    assert!(window.html().contains(HUD_FAILED));

    window.add_keystroke_hud(&HudText::default());

    let page = window.html();
    assert!(page.contains(&hud_row(DEFAULT_HUD_ROW)), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn removing_a_keystroke_hud_row_removes_it() {
    let mut window = open_recording().await;
    window.click(window.add_hud_button());

    window.click(window.remove_button());

    let page = window.html();
    assert!(!page.contains("class=\"edit-row\""), "{page}");
    assert!(!page.contains(&hud_row(DEFAULT_HUD_ROW)), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn an_add_and_a_remove_of_a_keystroke_hud_are_each_one_undo_step() {
    let mut window = open_recording().await;
    let row = hud_row(DEFAULT_HUD_ROW);
    let shows_row = |window: &Window| window.html().contains(&row);

    window.click(window.add_hud_button());
    assert!(shows_row(&window), "{}", window.html());
    window.click(window.undo_button());
    assert!(!shows_row(&window), "{}", window.html());
    assert_eq!(window.history_disabled(), [true, false]);
    window.click(window.redo_button());
    assert!(shows_row(&window), "{}", window.html());

    window.click(window.remove_button());
    assert!(!shows_row(&window), "{}", window.html());
    window.click(window.undo_button());
    assert!(shows_row(&window), "{}", window.html());
    window.click(window.undo_button());
    assert!(!shows_row(&window), "{}", window.html());
    assert_eq!(window.history_disabled(), [true, false]);
}

#[tokio::test]
async fn a_keystroke_hud_shows_the_typed_keys_in_the_preview() {
    let mut window = open_loaded(password_recording()).await;
    window.seek(PASSWORD_SHOWN_AT);
    assert!(
        !screen_text(&window.html()).contains(PASSWORD),
        "the recording shows no key without a HUD"
    );

    window.click(window.add_hud_button());

    let shown = screen_text(&window.html());
    assert!(
        shown.contains(&format!("\u{2502} {PASSWORD} \u{2502}")),
        "{shown}"
    );
}

/// The times of the playhead at which the box of the HUD shows a key of
/// `PASSWORD`: after the first key, during the typing, after the last key,
/// and late in the time that the box stays.
const KEYS_SHOWN_AT: [f64; 4] = [1.05, 1.35, 1.65, 2.9];

/// Adds a redaction of `PASSWORD` in the output and the input events.
fn redact_password(window: &mut Window) {
    window.apply_redaction("text", PASSWORD, "asterisks", "", "output-and-input");
}

/// Asserts that the box of the HUD shows the masked password, and that the
/// preview shows no key of `PASSWORD` at each time of `KEYS_SHOWN_AT`. The
/// playhead stays at `PASSWORD_SHOWN_AT`.
fn assert_password_hidden(window: &mut Window) {
    let masked = format!("\u{2502} {} \u{2502}", "*".repeat(PASSWORD.len()));
    for at in KEYS_SHOWN_AT {
        window.seek(at);
        let shown = screen_text(&window.html());
        assert!(
            !shown.contains(|key| PASSWORD.contains(key)),
            "the preview at {at} s shows a key of the password: {shown}"
        );
    }
    window.seek(PASSWORD_SHOWN_AT);
    let shown = screen_text(&window.html());
    assert!(shown.contains(&masked), "{masked} missing in {shown}");
}

#[tokio::test]
async fn a_redaction_after_a_keystroke_hud_also_hides_the_keys_in_the_box() {
    let mut window = open_loaded(password_recording()).await;
    window.seek(PASSWORD_SHOWN_AT);
    window.click(window.add_hud_button());
    assert!(
        screen_text(&window.html()).contains(PASSWORD),
        "the box shows the password before the redaction"
    );

    redact_password(&mut window);

    assert_password_hidden(&mut window);
    let page = window.html();
    assert!(page.contains(&hud_row(DEFAULT_HUD_ROW)), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_keystroke_hud_after_a_redaction_also_hides_the_keys_in_the_box() {
    let mut window = open_loaded(password_recording()).await;
    redact_password(&mut window);

    window.click(window.add_hud_button());

    assert_password_hidden(&mut window);
}

#[tokio::test]
async fn a_redaction_after_a_keystroke_hud_is_one_undo_step() {
    let mut window = open_loaded(password_recording()).await;
    window.seek(PASSWORD_SHOWN_AT);
    window.click(window.add_hud_button());
    redact_password(&mut window);

    window.click(window.undo_button());

    let page = window.html();
    assert!(screen_text(&page).contains(PASSWORD), "{page}");
    assert!(page.contains(&hud_row(DEFAULT_HUD_ROW)), "{page}");
    assert!(!page.contains("\u{2192} asterisks"), "{page}");

    window.click(window.redo_button());

    assert_password_hidden(&mut window);
}

/// A filter of `kind` on the whole timeline. `new_filter_index` reads only the
/// kind of a filter.
fn filter_of(kind: crate::types::FilterKind) -> AppliedFilter {
    AppliedFilter {
        kind,
        region: FilterRegion::All,
        options: crate::types::FilterOptions::default(),
    }
}

#[test]
fn a_new_redaction_goes_before_the_first_keystroke_hud_and_each_other_filter_to_the_end() {
    let hud = || filter_of(crate::filters::keystroke_hud::kind());
    let speed = || filter_of(time_dilation::kind());
    let redaction = filter_of(redaction::kind());
    let others = [
        speed(),
        hud(),
        filter_of(crate::filters::color_scheme::kind()),
    ];
    for (filters, redaction_at) in [
        (vec![], 0),
        (vec![speed()], 1),
        (vec![hud(), hud()], 0),
        (vec![speed(), hud(), hud()], 1),
        (vec![hud(), speed(), hud()], 0),
    ] {
        assert_eq!(
            new_filter_index(&filters, &redaction),
            redaction_at,
            "{filters:?}"
        );
        for other in &others {
            assert_eq!(
                new_filter_index(&filters, other),
                filters.len(),
                "{other:?} in {filters:?}"
            );
        }
    }
}

// The Undo and Redo buttons of the menu bar.

/// The page markup of a run of `count` asterisks: the run ends at the cursor.
fn asterisk_run(count: usize) -> String {
    format!(">{}</span>", "*".repeat(count))
}

/// The row of the speed change from 0 s to 10 s at twice the speed.
fn first_ten_seconds_row() -> String {
    speed_row("0 s to 10 s", "2")
}

/// Opens the fixture with the playhead at one second, and doubles the speed of
/// the first ten seconds. The playhead keeps its project time (decision
/// D-820-2), thus the preview shows the same 11 events at 0.5 s of the render.
async fn open_with_a_speed_change() -> Window {
    let mut window = open_recording().await;
    window.seek(1.0);
    window.apply_speed("0", "10", "2");
    window
}

/// Asserts that the window shows the project with the speed change of
/// `open_with_a_speed_change`: its row, its preview, its edited duration, and
/// the end of its timeline.
fn assert_sped_up(window: &Window) {
    let page = window.html();
    assert!(page.contains(&first_ten_seconds_row()), "{page}");
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&x_run(12)), "{page}");
    assert!(page.contains(&edited_row("1m 0.3s")), "{page}");
    assert_eq!(window.readout(), "0m 0.5s / 1m 0.3s");
}

/// Asserts that the window shows the project with no speed change.
fn assert_original_speed(window: &Window) {
    let page = window.html();
    assert!(!page.contains(&first_ten_seconds_row()), "{page}");
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&x_run(12)), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    assert_eq!(window.readout(), "0m 1.0s / 1m 5.3s");
}

#[test]
fn undo_and_redo_are_disabled_with_no_recording() {
    let window = Window::open(&Fakes::new());
    assert_eq!(window.history_disabled(), [true, true], "{}", window.html());
}

#[tokio::test]
async fn undo_and_redo_are_enabled_only_when_the_editor_has_a_step() {
    let mut window = open_recording().await;
    assert_eq!(window.history_disabled(), [true, true], "{}", window.html());

    window.apply_speed("10", "20", "2");
    assert_eq!(
        window.history_disabled(),
        [false, true],
        "{}",
        window.html()
    );

    window.click(window.undo_button());
    assert_eq!(
        window.history_disabled(),
        [true, false],
        "{}",
        window.html()
    );

    window.click(window.redo_button());
    assert_eq!(
        window.history_disabled(),
        [false, true],
        "{}",
        window.html()
    );
}

#[tokio::test]
async fn undo_and_redo_of_a_speed_change_update_the_preview_the_timeline_and_the_row() {
    let mut window = open_with_a_speed_change().await;
    assert_sped_up(&window);

    window.click(window.undo_button());
    assert_original_speed(&window);

    window.click(window.redo_button());
    assert_sped_up(&window);
}

#[tokio::test]
async fn undo_and_redo_of_a_redaction_update_the_preview_and_the_row() {
    let mut window = open_recording().await;
    window.seek(1.0);
    window.apply_redaction("text", "x", "asterisks", "", "output");
    let row = redaction_row("text \u{201c}x\u{201d} \u{2192} asterisks (output)");
    let assert_redacted = |window: &Window| {
        let page = window.html();
        assert!(page.contains(&row), "{page}");
        assert!(page.contains(&asterisk_run(11)), "{page}");
        assert!(!page.contains(&x_run(11)), "{page}");
    };
    assert_redacted(&window);

    window.click(window.undo_button());
    let page = window.html();
    assert!(!page.contains(&row), "{page}");
    assert!(page.contains(&x_run(11)), "{page}");
    assert!(!page.contains(&asterisk_run(11)), "{page}");

    window.click(window.redo_button());
    assert_redacted(&window);
}

#[tokio::test]
async fn undo_and_redo_of_a_removed_row_put_it_back_and_take_it_away() {
    let mut window = open_with_a_speed_change().await;
    window.click(window.remove_button());
    assert_original_speed(&window);

    window.click(window.undo_button());
    assert_sped_up(&window);
    assert_eq!(
        window.history_disabled(),
        [false, false],
        "{}",
        window.html()
    );

    window.click(window.redo_button());
    assert_original_speed(&window);
}

#[tokio::test]
async fn an_undo_removes_the_banner_of_a_failed_edit() {
    let mut window = open_with_a_speed_change().await;
    window.apply_speed("10", "5", "2");
    assert!(
        window.html().contains("role=\"alert\""),
        "{}",
        window.html()
    );

    window.click(window.undo_button());

    assert!(
        !window.html().contains("role=\"alert\""),
        "{}",
        window.html()
    );
    assert_original_speed(&window);
}

#[tokio::test]
async fn an_undo_that_removes_the_chapter_in_edit_empties_the_chapter_form() {
    let mut window = open_recording().await;
    let add = window.add_chapter_button();
    let [time, label, _] = window.chapter_fields();
    window.type_into(time, "5");
    window.type_into(label, "Intro");
    window.click(add);
    // The render of the new row created its Edit button first.
    let edit = window.newest[0];
    window.click(edit);
    let page = window.html();
    assert!(page.contains(">Save Chapter<"), "{page}");

    window.click(window.undo_button());

    let page = window.html();
    assert!(
        !page.contains("<span class=\"chapter-label\">Intro</span>"),
        "{page}"
    );
    assert!(page.contains(">Add Chapter<"), "{page}");
    assert!(!page.contains(">Save Chapter<"), "{page}");
    assert!(!page.contains(">Cancel<"), "{page}");
    assert!(!page.contains("value=\"Intro\""), "{page}");
    assert!(!page.contains("value=\"5\""), "{page}");

    window.click(add);
    let page = window.html();
    assert!(!page.contains("does not exist"), "{page}");
}

#[tokio::test]
async fn an_undo_that_gives_the_id_in_edit_to_another_chapter_empties_the_chapter_form() {
    let mut window = open_recording().await;
    let add = window.add_chapter_button();
    let [time, label, _] = window.chapter_fields();
    window.type_into(time, "1");
    window.type_into(label, "One");
    window.click(add);
    window.type_into(time, "2");
    window.type_into(label, "Two");
    window.click(add);
    let remove_two = window.newest[1];
    window.click(remove_two);
    // X gets the id 2 of Two, because the next id is the highest id plus one.
    window.type_into(time, "3");
    window.type_into(label, "X");
    window.click(add);
    let edit_x = window.newest[0];
    window.click(edit_x);

    // The first undo removes X. The second puts Two back with the id 2.
    window.click(window.undo_button());
    window.click(window.undo_button());

    let page = window.html();
    assert!(
        page.contains("<span class=\"chapter-label\">Two</span>"),
        "{page}"
    );
    assert!(page.contains(">Add Chapter<"), "{page}");
    assert!(!page.contains(">Save Chapter<"), "{page}");
    assert!(!page.contains("value=\"X\""), "{page}");

    window.click(add);
    let page = window.html();
    assert!(
        page.contains("<span class=\"chapter-label\">Two</span>"),
        "{page}"
    );
    assert!(
        !page.contains("<span class=\"chapter-label\">X</span>"),
        "{page}"
    );
}

#[tokio::test]
async fn a_redo_that_gives_back_the_chapter_in_edit_gives_back_the_edit() {
    let mut window = open_recording().await;
    let add = window.add_chapter_button();
    let [time, label, _] = window.chapter_fields();
    window.type_into(time, "5");
    window.type_into(label, "Intro");
    window.click(add);
    let edit = window.newest[0];
    window.click(edit);
    window.click(window.undo_button());
    let page = window.html();
    assert!(page.contains(">Add Chapter<"), "{page}");

    window.click(window.redo_button());

    let page = window.html();
    assert!(page.contains(">Save Chapter<"), "{page}");
    assert!(page.contains(">Cancel<"), "{page}");
    assert!(page.contains("value=\"Intro\""), "{page}");
    assert!(page.contains("value=\"5\""), "{page}");

    // The edit is live: Save Chapter changes the chapter that came back.
    window.type_into(label, "Opening");
    window.click(add);
    let page = window.html();
    assert!(!page.contains("does not exist"), "{page}");
    assert!(
        page.contains("<span class=\"chapter-label\">Opening</span>"),
        "{page}"
    );
    assert!(
        !page.contains("<span class=\"chapter-label\">Intro</span>"),
        "{page}"
    );
    assert!(page.contains(">Add Chapter<"), "{page}");
}

#[tokio::test]
async fn a_redo_that_removes_the_chapter_in_edit_empties_the_chapter_form() {
    let mut window = open_recording().await;
    let add = window.add_chapter_button();
    let [time, label, _] = window.chapter_fields();
    window.type_into(time, "5");
    window.type_into(label, "Intro");
    window.click(add);
    let remove = window.newest[1];
    window.click(remove);
    window.click(window.undo_button());
    // The undo renders the row again, and creates its Edit button first.
    let edit = window.newest[0];
    window.click(edit);
    let page = window.html();
    assert!(page.contains(">Save Chapter<"), "{page}");

    window.click(window.redo_button());

    let page = window.html();
    assert!(
        !page.contains("<span class=\"chapter-label\">Intro</span>"),
        "{page}"
    );
    assert!(page.contains(">Add Chapter<"), "{page}");
    assert!(!page.contains(">Save Chapter<"), "{page}");
    assert!(!page.contains(">Cancel<"), "{page}");
    assert!(!page.contains("value=\"Intro\""), "{page}");
    assert!(!page.contains("value=\"5\""), "{page}");

    window.click(add);
    let page = window.html();
    assert!(!page.contains("does not exist"), "{page}");
}

// The keys of Undo and Redo, and the tooltips that name them.

/// One key press: the value of the key, its place on the keyboard, and the
/// modifiers that are down.
struct Press {
    text: &'static str,
    code: Code,
    modifiers: Modifiers,
}

/// The modifier of the shortcuts on the platform of the test.
const HOST_MODIFIER: Modifiers = if cfg!(target_os = "macos") {
    Modifiers::META
} else {
    Modifiers::CONTROL
};

/// The modifier of the shortcuts on the other platforms.
const OTHER_MODIFIER: Modifiers = if cfg!(target_os = "macos") {
    Modifiers::CONTROL
} else {
    Modifiers::META
};

/// The tooltip of the Undo button on the platform of the test.
const UNDO_TOOLTIP: &str = if cfg!(target_os = "macos") {
    "Undo (\u{2318}Z)"
} else {
    "Undo (Ctrl+Z)"
};

/// The tooltip of the Redo button on the platform of the test.
const REDO_TOOLTIP: &str = if cfg!(target_os = "macos") {
    "Redo (\u{21e7}\u{2318}Z)"
} else {
    "Redo (Ctrl+Shift+Z)"
};

/// Cmd+Z on macOS, and Ctrl+Z on the other platforms.
const UNDO_KEYS: Press = Press {
    text: "z",
    code: Code::KeyZ,
    modifiers: HOST_MODIFIER,
};

/// Cmd+Shift+Z on macOS, and Ctrl+Shift+Z on the other platforms.
const REDO_KEYS: Press = Press {
    text: "Z",
    code: Code::KeyZ,
    modifiers: HOST_MODIFIER.union(Modifiers::SHIFT),
};

impl Window {
    /// The Start, End, and Speed fields of the speed panel, the Start, End,
    /// Speed, First lines, and Last lines fields of the fast-forward panel, the
    /// four fields of the idle panel, the field of the pause panel for the next
    /// pause, the Pattern and Replacement text fields
    /// of the redaction panel, the Start and End fields of the color scheme
    /// panel, the Start, End, Duration, and Fade fields of the keystroke HUD
    /// panel, the time, the label, and the search fields of the chapter panel,
    /// the text fields and the text area of the annotation panel, and the fields
    /// of the zoom panel.
    /// The two text fields of the export bar show only for a video kind, thus
    /// `video_fields` gives them.
    fn text_fields(&self) -> [ElementId; 40] {
        let [start, end, speed] = self.speed_fields();
        let [ff_start, ff_end, ff_speed, first, last] = self.fast_forward_fields();
        let [threshold, compress_to, top, bottom] = self.idle_fields();
        let [_, pattern, _, replacement, _] = self.redaction_fields();
        let [color_start, color_end] = self.color_fields();
        let [hud_start, hud_end, _, hud_duration, hud_fade, ..] = self.hud_fields();
        let [chapter_time, chapter_label, chapter_search] = self.chapter_fields();
        let [a_start, a_duration, a_text, font_scale, corner_radius, fade, row, column] =
            self.annotation_fields();
        let [move_time, last_column, first_column, last_row, first_row, level, z_duration, z_start] =
            self.zoom_fields();
        [
            start,
            end,
            speed,
            ff_start,
            ff_end,
            ff_speed,
            first,
            last,
            threshold,
            compress_to,
            top,
            bottom,
            self.next_pause_field(),
            pattern,
            replacement,
            color_start,
            color_end,
            hud_start,
            hud_end,
            hud_duration,
            hud_fade,
            chapter_time,
            chapter_label,
            chapter_search,
            a_start,
            a_duration,
            a_text,
            font_scale,
            corner_radius,
            fade,
            row,
            column,
            z_start,
            z_duration,
            level,
            first_row,
            last_row,
            first_column,
            last_column,
            move_time,
        ]
    }

    /// Elements that have the focus in turn and are not text fields: the
    /// Apply Speed button, the Find menu, the area of the timeline, the theme
    /// menu, the Position and Theme menus and the four color wells of the
    /// keystroke HUD panel, and the Background and Text color wells of the
    /// annotation panel.
    fn other_controls(&self) -> [ElementId; 12] {
        let [find, ..] = self.redaction_fields();
        let [_, _, position, _, _, hud_theme, text, accent, hud_background, border] =
            self.hud_fields();
        let [background, foreground] = self.annotation_color_wells();
        [
            self.apply_button(),
            find,
            self.timeline_view(),
            self.theme_menu(),
            position,
            hud_theme,
            text,
            accent,
            hud_background,
            border,
            background,
            foreground,
        ]
    }
}

#[tokio::test]
async fn the_keys_undo_and_redo_when_a_control_that_is_no_text_field_has_the_focus() {
    let mut window = open_with_a_speed_change().await;
    for control in window.other_controls() {
        assert!(window.press(control, &UNDO_KEYS), "{control:?}");
        assert_original_speed(&window);
        assert_eq!(window.history_disabled(), [true, false]);

        assert!(window.press(control, &REDO_KEYS), "{control:?}");
        assert_sped_up(&window);
        assert_eq!(window.history_disabled(), [false, true]);
    }
}

#[tokio::test]
async fn the_keys_keep_their_text_field_behavior_in_each_text_field() {
    let mut window = open_with_a_speed_change().await;
    for field in window.text_fields() {
        assert!(!window.press(field, &UNDO_KEYS), "{field:?}");
        assert_sped_up(&window);
    }

    window.click(window.undo_button());
    for field in window.text_fields() {
        assert!(!window.press(field, &REDO_KEYS), "{field:?}");
        assert_original_speed(&window);
    }
}

#[tokio::test]
async fn the_keys_keep_their_text_field_behavior_in_each_text_field_of_the_export_bar() {
    for kind in ["mp4", "gif"] {
        let mut window = open_with_a_speed_change().await;
        window.choose(window.kind_select(), kind);
        let fields = window.video_fields();
        for field in fields {
            assert!(!window.press(field, &UNDO_KEYS), "{kind} {field:?}");
            assert_sped_up(&window);
        }

        window.click(window.undo_button());
        for field in fields {
            assert!(!window.press(field, &REDO_KEYS), "{kind} {field:?}");
            assert_original_speed(&window);
        }
    }
}

#[tokio::test]
async fn a_key_with_no_step_changes_nothing() {
    let mut window = open_with_a_speed_change().await;
    let control = window.apply_button();
    assert!(window.press(control, &REDO_KEYS));
    assert_sped_up(&window);

    assert!(window.press(control, &UNDO_KEYS));
    assert!(window.press(control, &UNDO_KEYS));
    assert_original_speed(&window);
    assert!(!window.html().contains("role=\"alert\""));

    let mut empty = Window::open(&Fakes::new());
    // The end of the load changes the Plugins section, thus it comes first.
    empty.plugins_loaded().await;
    let before = empty.html();
    for keys in [&UNDO_KEYS, &REDO_KEYS] {
        assert!(empty.press(empty.open_button(), keys));
    }
    assert_eq!(empty.html(), before);
}

#[tokio::test]
async fn other_keys_change_nothing_and_keep_their_default_action() {
    let mut window = open_with_a_speed_change().await;
    let control = window.apply_button();
    let presses = [
        Press {
            text: "z",
            code: Code::KeyZ,
            modifiers: Modifiers::empty(),
        },
        Press {
            text: "Z",
            code: Code::KeyZ,
            modifiers: Modifiers::SHIFT,
        },
        Press {
            text: "z",
            code: Code::KeyZ,
            modifiers: OTHER_MODIFIER,
        },
        Press {
            text: "z",
            code: Code::KeyZ,
            modifiers: HOST_MODIFIER.union(Modifiers::ALT),
        },
        Press {
            text: "y",
            code: Code::KeyY,
            modifiers: HOST_MODIFIER,
        },
    ];
    for press in &presses {
        assert!(!window.press(control, press), "{}", press.text);
        assert_sped_up(&window);
    }
}

#[test]
fn the_tooltip_of_each_button_names_its_keys() {
    let page = render_empty_app();
    for tooltip in [UNDO_TOOLTIP, REDO_TOOLTIP] {
        assert!(
            page.contains(&format!("title=\"{tooltip}\"")),
            "{tooltip} missing in {page}"
        );
    }
}

/// The class of the view of the timeline while the pause tool is on.
const PAUSING_VIEW: &str = "class=\"timeline-view timeline-view-pausing\"";

impl Window {
    /// Whether the pause tool is on, read from the page.
    fn pause_tool_is_on(&self) -> bool {
        self.html().contains(PAUSING_VIEW)
    }

    /// Clicks the Pause Tool button, and gives back the view of the timeline.
    fn turn_pause_tool_on(&mut self) -> ElementId {
        self.click(self.pause_tool_button());
        assert!(self.pause_tool_is_on(), "{}", self.html());
        self.timeline_view()
    }

    /// Adds a pause at `seconds` of a project of `FIXTURE_DURATION` seconds,
    /// with a click of the pause tool, and turns the tool off. The view must
    /// show the whole project.
    async fn add_pause(&mut self, seconds: f64) {
        let view = self.turn_pause_tool_on();
        self.pointer_on(view, "pointerdown", timeline_x(seconds), 1);
        self.click(self.pause_tool_button());
        self.settle().await;
    }
}

/// The part of the page from the heading of the pause panel to the duration
/// after the edits, which comes after the panel.
fn pause_panel(window: &Window) -> String {
    text_between(&window.html(), "<h3>Pauses</h3>", "Edited duration")
}

/// The label and the value of each field of the pause panel, read from the
/// page: the field for the next pause, then the field of each pause.
fn pause_fields(window: &Window) -> Vec<(String, String)> {
    pause_panel(window)
        .split("<label class=\"edit-field\">")
        .skip(1)
        .map(|field| {
            let (label, input) = field.split_once("<input").expect("a field with an input");
            (label.to_owned(), text_between(input, " value=\"", "\""))
        })
        .collect()
}

/// The field for the next pause with `next`, then one field for each pause of
/// `pauses`: its time as the timeline shows it, and its duration.
fn expected_pause_fields(next: &str, pauses: &[(&str, &str)]) -> Vec<(String, String)> {
    let next = ("Pause duration (s)".to_owned(), next.to_owned());
    let rows = pauses.iter().map(|(time, duration)| {
        (
            format!("Pause at {time}, duration (s)"),
            (*duration).to_owned(),
        )
    });
    std::iter::once(next).chain(rows).collect()
}

/// A window with a pause of 1 s at 30 s, then one of 1 s at 10 s, and the
/// field and the Remove button of the pause at 10 s.
async fn open_with_two_pauses() -> (Window, ElementId, ElementId) {
    let mut window = open_recording().await;
    window.add_pause(30.0).await;
    window.add_pause(10.0).await;
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:10.0", "1"), ("0:30.0", "1")])
    );
    let fields = window.newest_listeners_of("change");
    let [field] = fields[..] else {
        panic!("the new pause made the fields {fields:?}")
    };
    let remove = window.remove_button();
    (window, field, remove)
}

#[tokio::test]
async fn the_pause_panel_shows_its_field_before_the_first_pause() {
    let window = open_recording().await;
    assert_eq!(pause_fields(&window), expected_pause_fields("1", &[]));
    let panel = pause_panel(&window);
    assert!(
        panel.contains("Turn on the Pause Tool of the timeline, and click the time of the pause. The new pause gets this duration."),
        "{panel}"
    );
}

#[tokio::test]
async fn the_next_click_uses_the_duration_of_the_pause_panel() {
    let mut window = open_recording().await;
    window.type_into(window.next_pause_field(), "2.5");
    window.add_pause(20.0).await;

    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("2.5", &[("0:20.0", "2.5")])
    );
    let page = window.html();
    assert!(page.contains(&edited_row("1m 7.8s")), "{page}");

    window.click(window.undo_button());
    assert_eq!(pause_fields(&window), expected_pause_fields("2.5", &[]));
}

#[tokio::test]
async fn the_field_of_a_pause_changes_its_duration_as_one_edit() {
    let (mut window, field, _) = open_with_two_pauses().await;
    window.choose(field, "4");
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:10.0", "4"), ("0:30.0", "1")])
    );
    let page = window.html();
    assert!(page.contains(&edited_row("1m 10.3s")), "{page}");

    window.click(window.undo_button());
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:10.0", "1"), ("0:30.0", "1")])
    );
}

#[tokio::test]
async fn the_same_duration_of_a_pause_adds_no_undo_step() {
    let (mut window, field, _) = open_with_two_pauses().await;
    window.choose(field, "1.0");

    // The first undo removes the pause at 10 s, which is the last edit.
    window.click(window.undo_button());
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:30.0", "1")])
    );
}

#[tokio::test]
async fn a_duration_of_a_pause_that_is_no_time_changes_nothing_and_shows_the_reason() {
    let (mut window, field, _) = open_with_two_pauses().await;
    for (text, reason) in [
        ("", "the duration is not a number"),
        (
            "-1",
            "Invalid time: -1 (a time must be finite and not below zero)",
        ),
        (
            "inf",
            "Invalid time: inf (a time must be finite and not below zero)",
        ),
    ] {
        window.choose(field, text);
        let page = window.html();
        let banner = format!("Failed to change the pause: {reason}");
        assert!(page.contains(&banner), "{text}: {page}");
        assert_eq!(
            pause_fields(&window),
            expected_pause_fields("1", &[("0:10.0", "1"), ("0:30.0", "1")]),
            "{text}"
        );
    }

    window.choose(field, "2");
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
}

#[tokio::test]
async fn a_duration_of_a_pause_that_the_engine_refuses_keeps_each_pause() {
    let mut window = open_recording().await;
    // Each of the two durations is a time, but their sum is not finite.
    let longest = "1e308";
    window.type_into(window.next_pause_field(), longest);
    window.add_pause(30.0).await;
    window.type_into(window.next_pause_field(), "1");
    window.add_pause(10.0).await;
    let fields = window.newest_listeners_of("change");
    let [field] = fields[..] else {
        panic!("the new pause made the fields {fields:?}")
    };
    let before = pause_fields(&window);

    window.choose(field, longest);

    let page = window.html();
    assert!(
        page.contains("Failed to change the pause: Render failed: "),
        "{page}"
    );
    assert_eq!(pause_fields(&window), before);
}

#[tokio::test]
async fn a_removal_of_a_pause_that_the_engine_refuses_keeps_the_pause() {
    // The keystroke HUD draws the key at 42 s into 40 s to 50 s. The pause then
    // moves that part to 50 s to 60 s, after the region of the summary. With no
    // pause, the summary gets a part that a screen filter wrote, and it fails.
    let mut loaded = fixture();
    loaded.recording.events.push(Event {
        time: 42.0,
        event_type: EventType::Input,
        data: "k".into(),
    });
    let mut window = open_loaded(loaded).await;
    window.add_keystroke_hud(&HudText {
        start: "40".to_owned(),
        end: "50".to_owned(),
        ..HudText::default()
    });
    window.type_into(window.next_pause_field(), "10");
    window.add_pause(10.0).await;
    let remove = window.remove_button();
    window.fast_forward(FastForwardButton::Summarize, "30", "45");
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");

    window.click(remove);

    let page = window.html();
    let banner = "Failed to remove the pause: Render failed: ";
    assert!(page.contains(banner), "{page}");
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("10", &[("0:10.0", "10")])
    );
}

#[tokio::test]
async fn a_refused_text_gives_the_field_of_a_pause_its_duration_again() {
    let (mut window, field, _) = open_with_two_pauses().await;

    window.choose(field, "-1");

    // The webview keeps the text of the person until a render sends the value.
    let sends_value = window.sent.iter().any(|edit| {
        matches!(edit, Mutation::SetAttribute { name: "value", value, id, .. }
            if *id == field && *value == AttributeValue::Text("1".to_owned()))
    });
    assert!(sends_value, "{:?}", window.sent);
}

#[tokio::test]
async fn the_field_of_a_pause_keeps_its_pause_after_a_click_adds_a_later_one() {
    let mut window = open_recording().await;
    window.add_pause(10.0).await;
    let fields = window.newest_listeners_of("change");
    let [field] = fields[..] else {
        panic!("the new pause made the fields {fields:?}")
    };

    // The loss of focus sends the change event after the pointer down.
    let view = window.turn_pause_tool_on();
    window.pointer_on(view, "pointerdown", timeline_x(30.0), 1);
    window.choose(field, "5");

    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:10.0", "5"), ("0:30.0", "1")])
    );
}

#[tokio::test]
async fn remove_takes_away_only_its_pause_and_undo_puts_it_back() {
    let (mut window, _, remove) = open_with_two_pauses().await;
    window.click(remove);
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:30.0", "1")])
    );
    let page = window.html();
    assert!(page.contains(&edited_row("1m 6.3s")), "{page}");

    window.click(window.undo_button());
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:10.0", "1"), ("0:30.0", "1")])
    );
}

#[tokio::test]
async fn the_keys_of_the_window_do_nothing_in_the_field_of_a_pause() {
    let (mut window, field, _) = open_with_two_pauses().await;
    assert!(!window.press(field, &UNDO_KEYS));
    assert_eq!(pause_fields(&window).len(), 3);
}

#[tokio::test]
async fn escape_turns_the_pause_tool_off() {
    let mut window = open_recording().await;
    for control in [window.timeline_view(), window.pause_tool_button()] {
        window.turn_pause_tool_on();
        window.press_named(control, Key::Escape);
        assert!(!window.pause_tool_is_on(), "{control:?}");
        // With the tool off, Escape does not turn it on.
        window.press_named(control, Key::Escape);
        assert!(!window.pause_tool_is_on(), "{control:?}");
    }
}

#[tokio::test]
async fn escape_in_a_text_field_keeps_the_pause_tool_on() {
    let mut window = open_recording().await;
    window.turn_pause_tool_on();
    for field in window.text_fields() {
        window.press_named(field, Key::Escape);
        assert!(window.pause_tool_is_on(), "{field:?}");
    }
}

#[tokio::test]
async fn a_new_recording_turns_the_pause_tool_off() {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())))
        .pick(picked())
        .load(Answer::Ready(Ok(fixture())));
    let mut window = Window::open(&fakes);
    window.click(window.open_button());
    window.settle().await;
    window.note_open_buttons();
    window.turn_pause_tool_on();

    window.click(window.open_button());
    window.settle().await;

    assert!(!window.pause_tool_is_on(), "{}", window.html());
}

#[tokio::test]
async fn undo_and_redo_remove_and_restore_a_pause_of_the_pause_tool() {
    let mut window = open_recording().await;
    let page = window.html();
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");
    window.add_pause(20.0).await;
    let page = window.html();
    assert!(page.contains(&edited_row("1m 6.3s")), "{page}");

    window.click(window.undo_button());
    let page = window.html();
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");

    window.click(window.redo_button());
    let page = window.html();
    assert!(page.contains(&edited_row("1m 6.3s")), "{page}");
}

/// The data of a pointer event of a mouse at `client_x`, at the top of the
/// window, with `buttons` held and `button` as the button that changed.
pub(super) fn pointer_data(
    client_x: f64,
    buttons: u16,
    button: i16,
) -> dioxus::html::SerializedPointerData {
    pointer_data_at(client_x, 0.0, buttons, button)
}

/// The data of a pointer event of a mouse at `client_x` and `client_y`, with
/// `buttons` held and `button` as the button that changed, and no modifier
/// key held. See `pointer_data_with`.
pub(super) fn pointer_data_at(
    client_x: f64,
    client_y: f64,
    buttons: u16,
    button: i16,
) -> dioxus::html::SerializedPointerData {
    pointer_data_with(
        client_x,
        client_y,
        buttons,
        button,
        dioxus::html::Modifiers::empty(),
    )
}

/// The data of a pointer event of a mouse at `client_x` and `client_y`, with
/// `buttons` held, `button` as the button that changed, and the modifier keys
/// of `modifiers` held. Dioxus gives the serialized form no constructor, so
/// the data comes from its JSON form.
pub(super) fn pointer_data_with(
    client_x: f64,
    client_y: f64,
    buttons: u16,
    button: i16,
    modifiers: dioxus::html::Modifiers,
) -> dioxus::html::SerializedPointerData {
    let point = dioxus::html::point_interaction::SerializedPointInteraction {
        client_x,
        client_y,
        buttons,
        button,
        alt_key: modifiers.contains(dioxus::html::Modifiers::ALT),
        ctrl_key: modifiers.contains(dioxus::html::Modifiers::CONTROL),
        meta_key: modifiers.contains(dioxus::html::Modifiers::META),
        shift_key: modifiers.contains(dioxus::html::Modifiers::SHIFT),
        ..Default::default()
    };
    let mut fields = serde_json::to_value(point).expect("a point as JSON");
    let pointer = serde_json::json!({
        "pointer_id": 1,
        "width": 1.0,
        "height": 1.0,
        "pressure": 0.5,
        "tangential_pressure": 0.0,
        "tilt_x": 0,
        "tilt_y": 0,
        "twist": 0,
        "pointer_type": "mouse",
        "is_primary": true,
    });
    if let (Some(fields), Some(pointer)) = (fields.as_object_mut(), pointer.as_object()) {
        fields.extend(pointer.clone());
    }
    serde_json::from_value(fields).expect("pointer data from JSON")
}

/// The place on the timeline of `seconds` of a project of `FIXTURE_DURATION`
/// seconds, in pixels, in the view of the whole project before its first
/// resize.
fn timeline_x(seconds: f64) -> f64 {
    seconds * timeline::START_WIDTH / FIXTURE_DURATION
}

/// The keys of playback that a test presses: each key that types a text, and
/// each arrow key.
fn play_keys() -> Vec<Key> {
    [" ", "j", "k", "l", "a", "e"]
        .into_iter()
        .map(|text| Key::Character(text.to_owned()))
        .chain([Key::ArrowLeft, Key::ArrowRight])
        .collect()
}

#[tokio::test]
async fn the_play_keys_work_when_the_timeline_has_the_focus() {
    let mut window = open_recording().await;
    let view = window.timeline_view();

    assert!(window.press_named(view, Key::Character(" ".to_owned())));
    assert_eq!(window.play_label(), "Pause");
    assert!(window.press_named(view, Key::Character("k".to_owned())));
    assert_eq!(window.play_label(), "Play");
    assert!(window.press_named(view, Key::Character("e".to_owned())));
    assert_eq!(window.readout(), "1m 5.3s / 1m 5.3s");
}

#[tokio::test]
async fn the_play_keys_do_nothing_while_a_text_field_has_the_focus() {
    let mut window = open_recording().await;
    for field in window.text_fields() {
        for key in play_keys() {
            assert!(
                !window.press_named(field, key.clone()),
                "{key:?} in {field:?}"
            );
            assert_eq!(window.play_label(), "Play", "{key:?} in {field:?}");
            assert_eq!(window.readout(), READOUT_AT_ZERO, "{key:?} in {field:?}");
        }
    }
}

#[tokio::test]
async fn during_playback_the_timeline_scrolls_to_keep_the_playhead_in_view() {
    let mut window = open_recording().await;
    let view = window.timeline_view();
    // The largest zoom shows 1.2 s in the window of 1,200 px.
    for _ in 0..30 {
        window.press_named(view, Key::Character("+".to_owned()));
    }
    // The playhead starts 10 px before the right edge of the window.
    window.click_timeline_at(1190.0);
    let before = window.content_style();

    window.click(window.play_button());
    window.settle().await;

    let after = window.content_style();
    assert_ne!(after, before);
    let page = window.html();
    assert!(page.contains("class=\"timeline-playhead\""), "{page}");
}
