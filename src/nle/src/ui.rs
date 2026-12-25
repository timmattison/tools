//! The Dioxus user interface of the NLE application.
//!
//! This module holds the window settings, the root component, and the four
//! regions of the window: the menu bar, the preview pane, the timeline, and
//! the properties panel. The menu bar holds the Open Recording button, the
//! Add Recording button, the Undo button and the Redo button of the `history`
//! module, and the export bar of the `export` module. The properties panel
//! holds the metadata of the recording, the clip list, the speed panel, the
//! fast-forward panel, the idle panel, the pause panel, the redaction panel,
//! the color scheme panel, the keystroke HUD panel, the Plugin Filters panel of
//! the `plugin_form` module, the Analyzers panel of the `analyzers` module, the
//! chapter panel, the annotation panel, and the zoom panel. Below them, also with
//! no recording, it holds the Plugins section of the `plugins` module. The speed panel and
//! the fast-forward panel take their region from the selection of the timeline,
//! through the `region_fields` module, which also renders the top of those two
//! panels: the heading, the hints, and the Start and End fields. The open
//! document lives in the state of `App`: the `Editor` of its project, and the
//! metadata of the recording file that it came from.
//!
//! `App` also owns one `busy` signal. It is true from a click on Open
//! Recording, Add Recording or Export until its dialog and its work end, and
//! it disables the three buttons.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::html::Key;
use dioxus::prelude::*;

use crate::editor::{Edit, Editor};
use crate::error::NleError;
use crate::export::{ExportProgress, ExportRequest};
use crate::filters::fast_forward::{self, Acceleration, Mode};
use crate::filters::idle_compression::{self, IdleCompression};
use crate::filters::redaction::{self, Find, Preset, Redaction, Replacement};
use crate::filters::time_dilation::{self, Speed};
use crate::pipeline::{FilterRegistry, Mark};
use crate::timeline::{Selected, View};
use crate::types::{AppliedFilter, EditProject, FilterRegion, Seconds};

use analyzers::{use_analyses, Analyses, AnalyzersPanel};
use annotations::AnnotationsPanel;
use chapters::ChaptersPanel;
use zooms::ZoomsPanel;

use crate::format::{file_name, format_duration, format_recorded};
use crate::types::{LoadedRecording, RecordingMetadata};
use export::SaveDialog;
use region_fields::use_region_fields;

mod analyzers;
mod color_scheme;
mod history;
mod keystroke_hud;
use history::{
    keep_keys_in_field, key_forwarder, step_history, window_shortcut, HistoryButtons, HistoryStep,
};

mod clips;
use clips::ClipsPanel;
mod plugin_form;
mod plugins;
mod preview;
mod renderers;
use crate::plugins::store::PluginStore;
use crate::preview::PreviewTheme;
use color_scheme::ColorSchemePanel;
use keystroke_hud::KeystrokeHudPanel;
use plugin_form::PluginFiltersPanel;
use plugins::{use_plugins, Plugins, PluginsPanel};
use preview::{use_rendered, use_transport, PreviewPane, RenderedState, Transport};
use renderers::RenderersPanel;
mod pauses;
use pauses::{use_pause_tool, PauseTool, PausesPanel};
mod timeline;
use timeline::TimelineView;

/// The style sheet of the window. The `style` element at the top of `App` holds
/// it, so the webview needs no extra file.
const STYLE: &str = include_str!("../assets/main.css");
/// The text for a recording with no title.
const UNTITLED: &str = "(untitled)";

/// The name of the file filter for recordings in the file dialog.
const RECORDINGS_FILTER_NAME: &str = "Recordings";
/// The extensions that the recordings filter accepts.
const RECORDINGS_FILTER_EXTENSIONS: &[&str] = &["json", "gz"];
/// The name of the file filter that accepts every file.
const ALL_FILES_FILTER_NAME: &str = "All Files";
/// The extension list that accepts every file.
const ALL_FILES_FILTER_EXTENSIONS: &[&str] = &["*"];
/// The start of the message for a recording that does not open.
const OPEN_FAILED_PREFIX: &str = "Failed to open recording";
/// The text of the button that opens a recording as a new project.
const OPEN_RECORDING_LABEL: &str = "Open Recording";
/// The text of the button that adds a recording to the open project.
const ADD_RECORDING_LABEL: &str = "Add Recording";
/// The start of the message for a recording that does not join the project.
const ADD_FAILED_PREFIX: &str = "Failed to add recording";

/// The heading of the speed panel.
const SPEED_HEADING: &str = "Speed";
/// The hint of a panel whose region can be the whole timeline: the color
/// scheme panel, the keystroke HUD panel, and the Plugin Filters panel.
const REGION_HINT: &str = "Times are in seconds, on the timeline after the filters above. Leave both times empty for the whole timeline.";
/// The label of the field for the start of a region.
const START_LABEL: &str = "Start (s)";
/// The label of the field for the end of a region.
const END_LABEL: &str = "End (s)";
/// The heading of the fast-forward panel.
const FAST_FORWARD_HEADING: &str = "Fast-Forward";
/// The label of the field for the acceleration of Accelerate.
const ACCELERATION_LABEL: &str = "Speed (Accelerate)";
/// The label of the field for the first lines of Summarize.
const FIRST_LINES_LABEL: &str = "First lines (Summarize)";
/// The label of the field for the last lines of Summarize.
const LAST_LINES_LABEL: &str = "Last lines (Summarize)";
/// The text of the button that skips to the end of a region.
const SKIP_TO_END_LABEL: &str = "Skip to End";
/// The text of the button that accelerates a region.
const ACCELERATE_LABEL: &str = "Accelerate";
/// The text of the button that summarizes a region.
const SUMMARIZE_LABEL: &str = "Summarize";
/// The first text of the field for the acceleration.
const DEFAULT_ACCELERATION: &str = "20";
/// The first text of each field for a line count.
const DEFAULT_SUMMARY_LINES: &str = "3";
/// The label of the field for the speed.
const SPEED_LABEL: &str = "Speed";
/// The text of the button that applies the speed.
const APPLY_SPEED_LABEL: &str = "Apply Speed";
/// The label of the row for the duration after the edits.
const EDITED_DURATION_LABEL: &str = "Edited duration";

/// The start of the message for a fast-forward that does not apply.
const FAST_FORWARD_FAILED_PREFIX: &str = "Failed to fast-forward";
/// The text of the button that removes a speed change or a fast-forward.
const REMOVE_LABEL: &str = "Remove";
/// The region text of a row whose filter covers the whole timeline.
const WHOLE_TIMELINE: &str = "the whole timeline";
/// The start of the message for a speed change that does not apply.
const SPEED_FAILED_PREFIX: &str = "Failed to change the speed";
/// The reason for a start that is not a number.
const START_NOT_A_NUMBER: &str = "the start is not a number";
/// The reason for an end that is not a number.
const END_NOT_A_NUMBER: &str = "the end is not a number";
/// The reason for a speed that is not a number.
const SPEED_NOT_A_NUMBER: &str = "the speed is not a number";
/// The reason for an end that is not above the start.
const END_BEFORE_START: &str = "the end must come after the start";

/// The reason for a first line count that is not a whole number.
const FIRST_LINES_NOT_A_COUNT: &str = "the first lines are not a whole number of 0 or more";
/// The reason for a last line count that is not a whole number.
const LAST_LINES_NOT_A_COUNT: &str = "the last lines are not a whole number of 0 or more";
/// The row text of a fast-forward that skips to the end of its region.
const SKIP_TO_END_TEXT: &str = "skip to end";

/// The heading of the idle panel.
const IDLE_HEADING: &str = "Idle Time";
/// The hint of the idle panel.
const IDLE_HINT: &str = "Compresses each stretch of the whole timeline with no key and no change on the screen. A length of 0 removes it. Ignore the rows of a status bar that shows a clock.";
/// The label of the field for the shortest idle stretch to compress.
const THRESHOLD_LABEL: &str = "Idle after (s)";
/// The label of the field for the length of a compressed stretch.
const COMPRESS_TO_LABEL: &str = "Compress to (s)";
/// The label of the field for the rows to ignore at the top of the screen.
const IGNORE_TOP_LABEL: &str = "Ignore top rows";
/// The label of the field for the rows to ignore at the bottom of the screen.
const IGNORE_BOTTOM_LABEL: &str = "Ignore bottom rows";
/// The text of the button that compresses the idle time.
const APPLY_IDLE_LABEL: &str = "Compress Idle Time";
/// The first value of the field for the shortest idle stretch.
const DEFAULT_THRESHOLD: &str = "3";
/// The first value of the field for the length of a compressed stretch.
const DEFAULT_COMPRESS_TO: &str = "1";
/// The first value of the two fields for the rows to ignore.
const DEFAULT_IGNORED_ROWS: &str = "0";
/// The start of the message for an idle compression that does not apply.
const IDLE_FAILED_PREFIX: &str = "Failed to compress idle time";
/// The reason for a threshold that is not a number.
const THRESHOLD_NOT_A_NUMBER: &str = "the idle threshold is not a number";
/// The reason for a compressed length that is not a number.
const COMPRESS_TO_NOT_A_NUMBER: &str = "the compressed length is not a number";
/// The reason for a count of top rows that is not a count.
const TOP_ROWS_NOT_A_COUNT: &str = "the top rows are not a whole number from 0 to 65535";
/// The reason for a count of bottom rows that is not a count.
const BOTTOM_ROWS_NOT_A_COUNT: &str = "the bottom rows are not a whole number from 0 to 65535";

/// The name of the strip of the marks, for a screen reader.
const MARK_STRIP_LABEL: &str = "Marks on the edited recording";
/// The count of the marks when there is one mark.
const ONE_MARK: &str = "1 mark on the edited recording";
/// The text after the count of the marks when there is more than one mark.
const MARKS_SUFFIX: &str = "marks on the edited recording";
/// The count of the markers of the analyzers when there is one marker.
const ONE_ANALYZER_MARKER: &str = "1 analyzer marker on the edited recording";
/// The text after the count of the markers of the analyzers when there is more
/// than one marker.
const ANALYZER_MARKERS_SUFFIX: &str = "analyzer markers on the edited recording";
/// The class of a mark of a filter on the strip.
const MARK_CLASS: &str = "timeline-mark";
/// The classes of a marker of an analyzer on the strip.
const ANALYZER_MARK_CLASS: &str = "timeline-mark analyzer-mark";

/// The heading of the redaction panel.
const REDACTION_HEADING: &str = "Redaction";
/// The hint of the redaction panel.
const REDACTION_HINT: &str =
    "Each redaction covers the whole timeline. Escape sequences do not change.";
/// The label of the menu for what to find.
const FIND_LABEL: &str = "Find";
/// The value of the menu entry that finds an exact text.
const FIND_TEXT: &str = "text";
/// The text of the menu entry that finds an exact text.
const FIND_TEXT_LABEL: &str = "Text";
/// The value of the menu entry that finds a regular expression.
const FIND_REGEX: &str = "regex";
/// The text of the menu entry that finds a regular expression.
const FIND_REGEX_LABEL: &str = "Regular expression";
/// The label of the field for the text or the regular expression.
const PATTERN_LABEL: &str = "Pattern";
/// The label of the menu for what to put in place of a match.
const REPLACE_LABEL: &str = "Replace with";
/// The value of the menu entry for asterisks.
const REPLACE_ASTERISKS: &str = "asterisks";
/// The text of the menu entry for asterisks.
const REPLACE_ASTERISKS_LABEL: &str = "Asterisks";
/// The value of the menu entry for blocks.
const REPLACE_BLOCKS: &str = "blocks";
/// The text of the menu entry for blocks.
const REPLACE_BLOCKS_LABEL: &str = "Blocks";
/// The value of the menu entry for a replacement text.
const REPLACE_TEXT: &str = "text";
/// The text of the menu entry for a replacement text.
const REPLACE_TEXT_LABEL: &str = "Text";
/// The label of the field for the replacement text.
const REPLACEMENT_LABEL: &str = "Replacement text";
/// The label of the menu for the events that a redaction changes.
const EVENTS_LABEL: &str = "Events";
/// The value of the menu entry for the output events.
const EVENTS_OUTPUT: &str = "output";
/// The text of the menu entry for the output events.
const EVENTS_OUTPUT_LABEL: &str = "Output";
/// The value of the menu entry for the output and the input events.
const EVENTS_OUTPUT_AND_INPUT: &str = "output-and-input";
/// The text of the menu entry for the output and the input events.
const EVENTS_OUTPUT_AND_INPUT_LABEL: &str = "Output and input";
/// The text of a redaction row for the output and the input events.
const ROW_EVENTS_OUTPUT_AND_INPUT: &str = "output and input";
/// The start of the reason for a value of the Find menu that no entry has.
const UNKNOWN_FIND: &str = "unknown find";
/// The start of the reason for a value of the Replace with menu that no entry has.
const UNKNOWN_REPLACEMENT: &str = "unknown replacement";
/// The text of the button that applies the redaction.
const APPLY_REDACTION_LABEL: &str = "Apply Redaction";
/// The start of the message for a redaction that does not apply.
const REDACTION_FAILED_PREFIX: &str = "Failed to redact";

/// The start of the warning for clips of different terminal sizes.
const SIZE_WARNING_PREFIX: &str =
    "The clips have different terminal sizes. The render pads each clip to";
/// The end of the warning for clips of different terminal sizes.
const SIZE_WARNING_SUFFIX: &str = "at the top left.";

/// The id of the root element of the app. The script of `key_forwarder` sends
/// to it each key press that lands outside the app.
const APP_ROOT_ID: &str = "nle-app";

/// The title of the application window.
const WINDOW_TITLE: &str = "NLE - Terminal Recording Editor";
/// The width of the application window, in logical pixels.
const WINDOW_WIDTH: f64 = 1280.0;
/// The height of the application window, in logical pixels.
const WINDOW_HEIGHT: f64 = 800.0;

/// The window settings of the application: a resizable window with the title
/// and the size above. The head of the page holds the script of
/// `key_forwarder`, so the keys of the window work when no element has the
/// focus.
pub(crate) fn window_config() -> Config {
    Config::new()
        .with_window(
            WindowBuilder::new()
                .with_title(WINDOW_TITLE)
                .with_resizable(true)
                .with_inner_size(LogicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT)),
        )
        .with_custom_head(key_forwarder(APP_ROOT_ID))
}

/// A future that the interface runs on its own thread. It needs no `Send`.
type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// The way that an export reports each stage to the export bar.
type ProgressSender = tokio::sync::mpsc::UnboundedSender<ExportProgress>;

/// The function that starts an export. It takes the editor, the request, and
/// the sender of the progress.
type ExportFn =
    dyn Fn(&Editor, ExportRequest, ProgressSender) -> LocalFuture<ExportResult> + Send + Sync;

/// The end of an export: the file that it wrote, or the reason that it failed.
type ExportResult = Result<PathBuf, NleError>;

/// The things that the interface asks of the outside world: the dialog that
/// picks a recording, the load of a recording, the dialog that picks an export
/// file, the export itself, and the plugins of the user.
///
/// The application gets the real dialogs and the real commands from
/// `Services::desktop`. A test gives fakes to `Services::new`, so it needs
/// no window and no file. The value is `Send + Sync` because the launcher
/// asks for it. The futures that it returns are not `Send`.
#[derive(Clone)]
pub(crate) struct Services {
    pick_recording: Arc<dyn Fn() -> LocalFuture<Option<PathBuf>> + Send + Sync>,
    load_recording:
        Arc<dyn Fn(PathBuf) -> LocalFuture<Result<LoadedRecording, NleError>> + Send + Sync>,
    pick_export_path: Arc<dyn Fn(SaveDialog) -> LocalFuture<Option<PathBuf>> + Send + Sync>,
    export: Arc<ExportFn>,
    plugins: PluginStore,
}

impl Services {
    /// Builds the services from the two dialogs, the load function, the export
    /// function, and the store of the plugins.
    pub(crate) fn new(
        pick_recording: impl Fn() -> LocalFuture<Option<PathBuf>> + Send + Sync + 'static,
        load_recording: impl Fn(PathBuf) -> LocalFuture<Result<LoadedRecording, NleError>>
            + Send
            + Sync
            + 'static,
        pick_export_path: impl Fn(SaveDialog) -> LocalFuture<Option<PathBuf>> + Send + Sync + 'static,
        export: impl Fn(&Editor, ExportRequest, ProgressSender) -> LocalFuture<ExportResult>
            + Send
            + Sync
            + 'static,
        plugins: PluginStore,
    ) -> Self {
        Self {
            pick_recording: Arc::new(pick_recording),
            load_recording: Arc::new(load_recording),
            pick_export_path: Arc::new(pick_export_path),
            export: Arc::new(export),
            plugins,
        }
    }

    /// Builds the services of the application: the native file dialogs, the
    /// `load_recording` command, the export of the editor, the plugins of the
    /// user, and the plugins of the `development` folders.
    ///
    /// The command takes a `String`, so a path that is not valid UTF-8 loses
    /// its invalid bytes.
    pub(crate) fn desktop(development: Vec<PathBuf>) -> Self {
        Self::new(
            || {
                Box::pin(async {
                    rfd::AsyncFileDialog::new()
                        .add_filter(RECORDINGS_FILTER_NAME, RECORDINGS_FILTER_EXTENSIONS)
                        .add_filter(ALL_FILES_FILTER_NAME, ALL_FILES_FILTER_EXTENSIONS)
                        .pick_file()
                        .await
                        .map(|file| file.path().to_path_buf())
                })
            },
            |path| {
                Box::pin(async move {
                    crate::commands::load_recording(path.to_string_lossy().into_owned()).await
                })
            },
            |dialog| {
                Box::pin(async move {
                    let mut native = rfd::AsyncFileDialog::new()
                        .set_file_name(dialog.file_name)
                        .add_filter(dialog.filter_name, dialog.extensions);
                    if let Some(directory) = dialog.directory {
                        native = native.set_directory(directory);
                    }
                    native
                        .save_file()
                        .await
                        .map(|file| file.path().to_path_buf())
                })
            },
            |editor, request, sender| {
                // A send fails only when the export bar no longer listens.
                // The export continues, so that failure is not an error.
                Box::pin(editor.export(request, move |progress| {
                    sender.send(progress).ok();
                }))
            },
            PluginStore::desktop().with_development(development),
        )
    }

    /// Shows the file dialog. The answer is `None` when the user cancels.
    fn pick_recording(&self) -> LocalFuture<Option<PathBuf>> {
        (self.pick_recording)()
    }

    /// Loads the recording at `path`.
    fn load_recording(&self, path: PathBuf) -> LocalFuture<Result<LoadedRecording, NleError>> {
        (self.load_recording)(path)
    }

    /// Shows the save dialog of `dialog`. The answer is `None` when the user
    /// cancels.
    fn pick_export_path(&self, dialog: SaveDialog) -> LocalFuture<Option<PathBuf>> {
        (self.pick_export_path)(dialog)
    }

    /// Starts the export of the project of `editor`. The future reports each
    /// stage through `progress` and ends with the written file.
    fn export(
        &self,
        editor: &Editor,
        request: ExportRequest,
        progress: ProgressSender,
    ) -> LocalFuture<ExportResult> {
        (self.export)(editor, request, progress)
    }
}

/// The serial of the next document that `Document::open` builds.
static NEXT_DOCUMENT_SERIAL: AtomicU64 = AtomicU64::new(1);

/// The open document of the window: the editor of its project, and the
/// metadata of the recording file that it came from.
///
/// Each component takes the open document as `Signal<Option<Document>>`,
/// never as a `ReadSignal`. The memoize of a `ReadSignal` prop compares the
/// values, and `Document` has no `PartialEq`. Thus each re-diff of such a prop
/// marks each reader of the document dirty. A reader above that prop then
/// renders again forever.
struct Document {
    editor: Editor,
    metadata: RecordingMetadata,
    /// A number that no other document of this process has. A component that
    /// keeps state about one document takes it as its key, thus each new
    /// document gets a new component.
    serial: u64,
}

impl Document {
    /// Builds the document of a loaded recording: a project of one clip that
    /// holds the whole recording, and an editor for it.
    fn open(loaded: LoadedRecording, filters: Arc<FilterRegistry>) -> Result<Self, NleError> {
        let project = EditProject::from_recording(Arc::new(loaded.recording))?;
        Ok(Self {
            editor: Editor::new(project, filters)?,
            metadata: loaded.metadata,
            serial: NEXT_DOCUMENT_SERIAL.fetch_add(1, Ordering::Relaxed),
        })
    }
}

/// The root component of the application.
#[component]
pub(crate) fn App() -> Element {
    let store = use_context::<Services>().plugins;
    // Settings that do not load show in the banner, and the defaults apply.
    let settings = use_hook(|| store.settings().map_err(|failure| failure.to_string()));
    let mut loaded = use_signal(|| None::<Document>);
    let mut error = use_signal(|| settings.as_ref().err().cloned());
    let plugins = use_plugins(store, settings.unwrap_or_default().plugin_limits, loaded);
    // True from a click on Open Recording, Add Recording or Export until its
    // dialog and its work end.
    let busy = use_signal(|| false);
    let transport = use_transport();
    let mut view = use_signal(View::default);
    // The region that a person selected on the timeline, or `None`.
    let mut selection = use_signal(|| None::<Selected>);
    // The timeline and the pause panel share the tool.
    let pause_tool = use_pause_tool();
    let theme = use_signal(PreviewTheme::default);
    let rendered = use_rendered(loaded, theme);
    let analyses = use_analyses(loaded, move || plugins.analyzers());
    // A step that changed the project clears the banner, as an edit does.
    let take_step = use_callback(move |step: HistoryStep| match step_history(loaded, step) {
        Ok(true) => error.set(None),
        Ok(false) => {}
        Err(message) => error.set(Some(message)),
    });

    rsx! {
        style { {STYLE} }
        div {
            id: APP_ROOT_ID,
            class: "app-layout",
            // Each key press of the window comes here, except the keys of a
            // text field, which stay in the field. Escape turns the pause tool
            // off.
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    pause_tool.turn_off();
                }
                if let Some(step) = window_shortcut(&event) {
                    take_step.call(step);
                }
            },
            MenuBar {
                busy,
                loaded,
                on_step: take_step,
                on_loaded: move |recording| match plugins.open(recording) {
                    Ok(document) => {
                        loaded.set(Some(document));
                        // A new recording starts at time zero, with the
                        // whole project in the timeline.
                        transport.reset();
                        view.set(View::default());
                        selection.set(None);
                        pause_tool.turn_off();
                        error.set(None);
                    }
                    Err(failure) => error.set(Some(format!("{OPEN_FAILED_PREFIX}: {failure}"))),
                },
                // An added recording plays after the end of the timeline,
                // as one undo step.
                on_added: move |recording: LoadedRecording| {
                    let outcome = edit_document(loaded, |project| {
                        Edit::append_recording(project, Arc::new(recording.recording))
                    });
                    error.set(outcome.err().map(|reason| format!("{ADD_FAILED_PREFIX}: {reason}")));
                },
                on_error: move |message| error.set(Some(message)),
                export::ExportBar {
                    loaded,
                    busy,
                    on_result: move |result: Result<(), String>| error.set(result.err()),
                }
            }
            if let Some(message) = error() {
                div { class: "error-banner", role: "alert",
                    div { class: "error-text", "{message}" }
                    button { class: "error-dismiss", onclick: move |_| error.set(None), "Dismiss" }
                }
            }
            PreviewPane { loaded, rendered, transport, theme }
            Timeline { loaded, rendered, analyses, transport, view, selection, pause_tool, banner: error }
            PropertiesPanel {
                loaded,
                selection,
                rendered,
                pause_tool,
                plugins,
                analyses,
                on_result: move |result: Result<(), String>| error.set(result.err()),
            }
        }
    }
}

/// The menu bar: the Open Recording button, the Add Recording button, then
/// the Undo button and the Redo button of the editor of `loaded`, then
/// `children`.
///
/// Open Recording sends the loaded recording to `on_loaded`, which starts a
/// new project. Add Recording sends it to `on_added`, which puts it on the
/// timeline of the open project. Add Recording is disabled when no project is
/// open. A failed load sends the message of the banner to `on_error`. Each
/// click of Undo or Redo sends its step to `on_step`.
///
/// Both buttons are disabled while `busy` is true. Thus no load starts during
/// a dialog, a load, or an export.
#[component]
fn MenuBar(
    /// True from a click on Open Recording, Add Recording or Export until its
    /// dialog and its work end. Each of the three buttons is disabled while it
    /// is true.
    busy: Signal<bool>,
    loaded: Signal<Option<Document>>,
    on_step: EventHandler<HistoryStep>,
    on_loaded: EventHandler<LoadedRecording>,
    on_added: EventHandler<LoadedRecording>,
    on_error: EventHandler<String>,
    children: Element,
) -> Element {
    let services = use_context::<Services>();
    let open = loaded.read().is_some();
    let add_services = services.clone();
    rsx! {
        div { class: "menu-bar",
            button {
                disabled: busy(),
                onclick: move |_| {
                    pick_and_load(services.clone(), busy, on_loaded, on_error, OPEN_FAILED_PREFIX);
                },
                {OPEN_RECORDING_LABEL}
            }
            button {
                disabled: busy() || !open,
                onclick: move |_| {
                    // The webview sends no click to a disabled button, but a
                    // click must not add to a project that is not there.
                    if loaded.peek().is_some() {
                        pick_and_load(add_services.clone(), busy, on_added, on_error, ADD_FAILED_PREFIX);
                    }
                },
                {ADD_RECORDING_LABEL}
            }
            HistoryButtons { loaded, on_step }
            {children}
        }
    }
}

/// Shows the file dialog, loads the picked recording, and sends it to
/// `on_done`. A failed load sends its message, after `prefix`, to
/// `on_error`. A cancelled dialog sends nothing.
///
/// `busy` is true from the call until the dialog and the load end. A call
/// that arrives while it is true starts nothing. Thus no load starts during a
/// dialog, a load, or an export.
fn pick_and_load(
    services: Services,
    mut busy: Signal<bool>,
    on_done: EventHandler<LoadedRecording>,
    on_error: EventHandler<String>,
    prefix: &'static str,
) {
    if *busy.peek() {
        return;
    }
    busy.set(true);
    spawn(async move {
        if let Some(path) = services.pick_recording().await {
            match services.load_recording(path).await {
                Ok(recording) => on_done.call(recording),
                Err(error) => on_error.call(format!("{prefix}: {error}")),
            }
        }
        busy.set(false);
    });
}

/// The timeline of the open recording: its heading and summary, a warning
/// when the clips have different terminal sizes, the view of the tracks with
/// the playhead, and the strip of the marks of the filters and of the markers of
/// the `analyses`. `view` holds the zoom and the scroll of the view, and
/// `transport` holds the playhead and the rate of playback. `selection` holds
/// the region that a person selected on the tracks, `pause_tool` holds the
/// state of the pause tool, and `banner` holds the message of the error banner:
/// an edit of the view that applies clears it, and a refused edit writes its
/// reason. `banner` is a signal and not an `EventHandler`, so a render of `App`
/// does not render the timeline again.
///
/// The view of the tracks shows project time, before the filters. The strip
/// of the marks is in the time of the render, after the filters. The playhead
/// moves through the time map of the render (`Rendered::time_map`) between the
/// two times.
#[component]
fn Timeline(
    loaded: Signal<Option<Document>>,
    rendered: ReadSignal<RenderedState>,
    analyses: Analyses,
    transport: Transport,
    view: Signal<View>,
    selection: Signal<Option<Selected>>,
    pause_tool: PauseTool,
    banner: Signal<Option<String>>,
) -> Element {
    let document = loaded.read();
    rsx! {
        div { class: "timeline",
            if let Some(open) = document.as_ref() {
                div { class: "timeline-header",
                    h3 { "Timeline" }
                    span { class: "timeline-summary", "{summary(open)}" }
                }
                if let Some(size) = crate::splice::mixed_padded_size(open.editor.project()) {
                    div { class: "size-warning", role: "status",
                        "{SIZE_WARNING_PREFIX} {size.width}x{size.height}, {SIZE_WARNING_SUFFIX}"
                    }
                }
                TimelineView { loaded, view, selection, rendered, transport, pause_tool, banner }
                {mark_strip(open, analyses)}
            } else {
                div { class: "placeholder", "No recording loaded" }
            }
        }
    }
}

/// The event count and the duration of the project of the document.
fn summary(open: &Document) -> String {
    let project = open.editor.project();
    format!(
        "{} events | {}",
        project.event_count(),
        format_duration(project.duration())
    )
}

/// The strip of the marks of the render of the document: a bar for the edited
/// recording, with a mark at the place of each mark of the filters and of each
/// marker of the `analyses`, and the count of each of the two. A marker of an
/// analyzer has a color of its own. The text of a mark shows when the pointer is
/// on it. There is no strip when there is no mark and no marker, or when the
/// render fails. The properties panel shows the error of a render that fails.
fn mark_strip(open: &Document, analyses: Analyses) -> Element {
    let (Ok(duration), Ok(marks)) = (
        open.editor.rendered_duration(),
        open.editor.rendered_marks(),
    ) else {
        return rsx! {};
    };
    let markers = analyses.markers();
    if marks.is_empty() && markers.is_empty() {
        return rsx! {};
    }
    let counts = [
        count_text(marks.len(), ONE_MARK, MARKS_SUFFIX),
        count_text(markers.len(), ONE_ANALYZER_MARKER, ANALYZER_MARKERS_SUFFIX),
    ];
    let ticks = marks.iter().map(|mark| (MARK_CLASS, mark_text(mark), mark));
    let ticks = ticks.chain(markers.iter().map(|(plugin, marker)| {
        let text = format!("{plugin}: {}", mark_text(marker));
        (ANALYZER_MARK_CLASS, text, marker)
    }));
    let rows: Vec<(&str, String, String)> = ticks
        .map(|(class, text, mark)| (class, mark_place(mark, duration), text))
        .collect();
    rsx! {
        div { class: "mark-strip", aria_label: MARK_STRIP_LABEL,
            for (index, (class, place, text)) in rows.into_iter().enumerate() {
                span {
                    key: "{index}",
                    class,
                    style: "{place}",
                    title: "{text}",
                    aria_label: "{text}",
                }
            }
        }
        for count in counts.into_iter().flatten() {
            p { class: "mark-count", "{count}" }
        }
    }
}

/// The text for `count` marks: `one` for one mark, and the count with `suffix`
/// for more. There is no text for no mark.
fn count_text(count: usize, one: &str, suffix: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(one.to_owned()),
        count => Some(format!("{count} {suffix}")),
    }
}

/// The style that puts `mark` on a strip for a recording of `duration`
/// seconds: its time as a percentage of the duration, from 0 to 100.
fn mark_place(mark: &Mark, duration: f64) -> String {
    let percent = if duration > 0.0 {
        (mark.time / duration * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    format!("left: {percent:.2}%")
}

/// The text of `mark`: its label and its time.
fn mark_text(mark: &Mark) -> String {
    format!("{} at {}", mark.label, format_duration(mark.time))
}

/// The metadata of the open recording, the clip list, the speed panel, the
/// fast-forward panel, the idle panel, the pause panel, the duration after all
/// edits, the redaction panel, the color scheme panel, the keystroke HUD panel,
/// the Plugin Filters panel, the Analyzers panel, the chapter panel, the
/// annotation panel, and the zoom panel. `selection` holds the region that a person selected on the
/// timeline. The speed panel and the fast-forward panel take their region from
/// it, through the time map of `rendered`. The pause panel sets the duration of
/// the next pause of `pause_tool`. The Plugin Filters panel and the Analyzers
/// panel take their plugins from `plugins`, and the Analyzers panel shows the
/// `analyses`. The Plugins section of `plugins` comes last, and it needs no
/// recording. `on_result` gets the outcome of each edit: `Ok`, or the message
/// of the banner.
#[component]
fn PropertiesPanel(
    loaded: Signal<Option<Document>>,
    selection: Signal<Option<Selected>>,
    rendered: ReadSignal<RenderedState>,
    pause_tool: PauseTool,
    plugins: Plugins,
    analyses: Analyses,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let open = loaded
        .read()
        .as_ref()
        .map(|open| (open.metadata.clone(), open.serial));
    // A hook runs on each render, before any condition.
    let edited = use_memo(move || edited_duration(&loaded.read()));
    rsx! {
        div { class: "properties-panel",
            h3 { "Properties" }
            if let Some((metadata, serial)) = open {
                {metadata_rows(&metadata)}
                ClipsPanel { loaded, on_result }
                SpeedPanel { loaded, selection, rendered, on_result }
                FastForwardPanel { loaded, selection, rendered, on_result }
                IdlePanel { loaded, on_result }
                PausesPanel { loaded, pause_tool, on_result }
                div { class: "metadata-item",
                    span { class: "metadata-label", {EDITED_DURATION_LABEL} }
                    span { class: "metadata-value", "{edited}" }
                }
                RedactionPanel { loaded, on_result }
                ColorSchemePanel { loaded, on_result }
                KeystrokeHudPanel { loaded, on_result }
                // A key counts only on the first node of a block. A keyed node
                // in its own block gets the keyed diff, thus each new document
                // gets a new panel, with no edit and no search.
                {rsx! { PluginFiltersPanel { key: "{serial}", loaded, plugins, on_result } }}
                {rsx! { AnalyzersPanel { key: "{serial}", loaded, plugins, analyses, on_result } }}
                {rsx! { RenderersPanel { key: "{serial}", loaded, plugins, on_result } }}
                {rsx! { ChaptersPanel { key: "{serial}", loaded, on_result } }}
                {rsx! { AnnotationsPanel { key: "{serial}", loaded, on_result } }}
                {rsx! { ZoomsPanel { key: "{serial}", loaded, on_result } }}
            } else {
                div { class: "placeholder", "No recording loaded" }
            }
            PluginsPanel { plugins, on_result }
        }
    }
}

/// The speed panel: three fields for a region and a speed, the button that
/// applies them, and the time dilation filters of the project. `RegionFields`
/// renders the Start and End fields. A region that a person selects on the
/// timeline (`selection`) fills them with its times on `rendered`. `on_result`
/// gets the outcome of each Apply Speed and each Remove.
#[component]
fn SpeedPanel(
    loaded: Signal<Option<Document>>,
    selection: Signal<Option<Selected>>,
    rendered: ReadSignal<RenderedState>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let region = use_region_fields(selection, rendered);
    let [start, end] = region.texts();
    let mut speed = use_signal(String::new);
    let rows = speed_rows(&loaded.read());
    region.panel(
        SPEED_HEADING,
        rsx! {
            label { class: "edit-field",
                {SPEED_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{speed}",
                    oninput: move |event| speed.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            button {
                onclick: move |_| {
                    let change = speed_change(&start, &end, &speed.read());
                    add_filter(loaded, on_result, SPEED_FAILED_PREFIX, change);
                },
                {APPLY_SPEED_LABEL}
            }
            {filter_rows(loaded, on_result, SPEED_FAILED_PREFIX, rows)}
        },
    )
}

/// The fast-forward panel: five fields for a region and the settings of the
/// three modes, one button for each mode, and the fast-forward filters of the
/// project. A button reads only the fields that its mode uses. `RegionFields`
/// renders the Start and End fields. A region that a person selects on the
/// timeline (`selection`) fills them with its times on `rendered`. `on_result`
/// gets the outcome of each button and each Remove.
#[component]
fn FastForwardPanel(
    loaded: Signal<Option<Document>>,
    selection: Signal<Option<Selected>>,
    rendered: ReadSignal<RenderedState>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let region = use_region_fields(selection, rendered);
    let mut acceleration = use_signal(|| DEFAULT_ACCELERATION.to_owned());
    let mut first = use_signal(|| DEFAULT_SUMMARY_LINES.to_owned());
    let mut last = use_signal(|| DEFAULT_SUMMARY_LINES.to_owned());
    let rows = fast_forward_rows(&loaded.read());
    // Reads the fields and adds the filter of `button` at the end of the list.
    let add = move |button: FastForwardButton| {
        let [start, end] = region.texts();
        let change = fast_forward_change(
            button,
            &FastForwardFields {
                start: &start,
                end: &end,
                speed: &acceleration.read(),
                first: &first.read(),
                last: &last.read(),
            },
        );
        add_filter(loaded, on_result, FAST_FORWARD_FAILED_PREFIX, change);
    };
    region.panel(
        FAST_FORWARD_HEADING,
        rsx! {
            label { class: "edit-field",
                {ACCELERATION_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{acceleration}",
                    oninput: move |event| acceleration.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {FIRST_LINES_LABEL}
                input {
                    r#type: "number",
                    step: "1",
                    min: "0",
                    value: "{first}",
                    oninput: move |event| first.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {LAST_LINES_LABEL}
                input {
                    r#type: "number",
                    step: "1",
                    min: "0",
                    value: "{last}",
                    oninput: move |event| last.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            div { class: "edit-buttons",
                button { onclick: move |_| add(FastForwardButton::SkipToEnd), {SKIP_TO_END_LABEL} }
                button { onclick: move |_| add(FastForwardButton::Accelerate), {ACCELERATE_LABEL} }
                button { onclick: move |_| add(FastForwardButton::Summarize), {SUMMARIZE_LABEL} }
            }
            {filter_rows(loaded, on_result, FAST_FORWARD_FAILED_PREFIX, rows)}
        },
    )
}

/// The idle panel: four fields for the settings of an idle compression of the
/// whole timeline, the button that applies them, and the idle compressions of
/// the project. The filter replays on the size of the screen after the
/// filters before it.
/// `on_result` gets the outcome of each Compress Idle Time and each Remove.
#[component]
fn IdlePanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut threshold = use_signal(|| DEFAULT_THRESHOLD.to_owned());
    let mut compress_to = use_signal(|| DEFAULT_COMPRESS_TO.to_owned());
    let mut top = use_signal(|| DEFAULT_IGNORED_ROWS.to_owned());
    let mut bottom = use_signal(|| DEFAULT_IGNORED_ROWS.to_owned());
    let rows = idle_rows(&loaded.read());
    rsx! {
        div { class: "edit-panel",
            h3 { {IDLE_HEADING} }
            p { class: "edit-hint", {IDLE_HINT} }
            label { class: "edit-field",
                {THRESHOLD_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{threshold}",
                    oninput: move |event| threshold.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {COMPRESS_TO_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{compress_to}",
                    oninput: move |event| compress_to.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {IGNORE_TOP_LABEL}
                input {
                    r#type: "number",
                    step: "1",
                    min: "0",
                    value: "{top}",
                    oninput: move |event| top.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {IGNORE_BOTTOM_LABEL}
                input {
                    r#type: "number",
                    step: "1",
                    min: "0",
                    value: "{bottom}",
                    oninput: move |event| bottom.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            button {
                onclick: move |_| {
                    let change = idle_change([
                        &threshold.read(),
                        &compress_to.read(),
                        &top.read(),
                        &bottom.read(),
                    ]);
                    add_filter(loaded, on_result, IDLE_FAILED_PREFIX, change);
                },
                {APPLY_IDLE_LABEL}
            }
            {filter_rows(loaded, on_result, IDLE_FAILED_PREFIX, rows)}
        }
    }
}

/// The redaction panel: the fields for what to find and what to put in its
/// place, and the button that applies them. `on_result` gets the outcome of
/// each Apply Redaction and each Remove.
#[component]
fn RedactionPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut find = use_signal(|| FIND_TEXT.to_owned());
    let mut pattern = use_signal(String::new);
    let mut replace = use_signal(|| REPLACE_ASTERISKS.to_owned());
    let mut replacement = use_signal(String::new);
    let mut events = use_signal(|| EVENTS_OUTPUT.to_owned());
    // A keystroke in a field renders the panel again. The memo builds the rows,
    // and compiles the pattern of each one, only when the project changes.
    let rows = use_memo(move || redaction_rows(&loaded.read()));
    rsx! {
        div { class: "edit-panel",
            h3 { {REDACTION_HEADING} }
            p { class: "edit-hint", {REDACTION_HINT} }
            label { class: "edit-field",
                {FIND_LABEL}
                select { value: "{find}", oninput: move |event| find.set(event.value()),
                    option { value: FIND_TEXT, {FIND_TEXT_LABEL} }
                    option { value: FIND_REGEX, {FIND_REGEX_LABEL} }
                    for preset in Preset::ALL {
                        option { key: "{preset.key()}", value: preset.key(), {preset.label()} }
                    }
                }
            }
            label { class: "edit-field",
                {PATTERN_LABEL}
                input {
                    r#type: "text",
                    value: "{pattern}",
                    disabled: find() != FIND_TEXT && find() != FIND_REGEX,
                    oninput: move |event| pattern.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {REPLACE_LABEL}
                select {
                    value: "{replace}",
                    oninput: move |event| replace.set(event.value()),
                    option { value: REPLACE_ASTERISKS, {REPLACE_ASTERISKS_LABEL} }
                    option { value: REPLACE_BLOCKS, {REPLACE_BLOCKS_LABEL} }
                    option { value: REPLACE_TEXT, {REPLACE_TEXT_LABEL} }
                }
            }
            label { class: "edit-field",
                {REPLACEMENT_LABEL}
                input {
                    r#type: "text",
                    value: "{replacement}",
                    disabled: replace() != REPLACE_TEXT,
                    oninput: move |event| replacement.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {EVENTS_LABEL}
                select {
                    value: "{events}",
                    oninput: move |event| events.set(event.value()),
                    option { value: EVENTS_OUTPUT, {EVENTS_OUTPUT_LABEL} }
                    option { value: EVENTS_OUTPUT_AND_INPUT, {EVENTS_OUTPUT_AND_INPUT_LABEL} }
                }
            }
            button {
                onclick: move |_| {
                    let change = redaction_change(
                        &find.read(),
                        &pattern.read(),
                        &replace.read(),
                        &replacement.read(),
                        &events.read(),
                    );
                    add_filter(loaded, on_result, REDACTION_FAILED_PREFIX, change);
                },
                {APPLY_REDACTION_LABEL}
            }
            {filter_rows(loaded, on_result, REDACTION_FAILED_PREFIX, rows())}
        }
    }
}

/// Applies the edit that `make` builds from the project to the editor of the
/// open document. The answer is the text of the error of a refused edit, or
/// of an error of `make`. An edit after which the project does not render is
/// refused too. With no open document, nothing changes and the answer is
/// `Ok`.
fn edit_document(
    mut loaded: Signal<Option<Document>>,
    make: impl FnOnce(&EditProject) -> Result<Edit, NleError>,
) -> Result<(), String> {
    // One write borrow holds the whole edit. No read borrow lives across it.
    loaded.with_mut(|document| {
        document.as_mut().map_or(Ok(()), |open| {
            make(open.editor.project())
                .and_then(|edit| open.editor.apply_renderable(edit))
                .map_err(|failure| failure.to_string())
        })
    })
}

/// Sends the outcome of an edit to `on_result`: `Ok` for an edit that applied,
/// or the message of the banner for an edit that did not. The message is
/// `prefix`, a colon, and the reason.
fn report(on_result: EventHandler<Result<(), String>>, prefix: &str, outcome: Result<(), String>) {
    on_result.call(outcome.map_err(|reason| format!("{prefix}: {reason}")));
}

/// The text of the region of a filter in its row.
fn region_text(region: &FilterRegion) -> String {
    match region {
        FilterRegion::All => WHOLE_TIMELINE.to_owned(),
        // The seconds as the fields take them, so no two regions share a row text.
        FilterRegion::Range { start, end } => format!("{} s to {} s", start.get(), end.get()),
    }
}

/// Adds the filter of `change` to the filter list of the open document, at
/// the index of `new_filter_index`, and sends the outcome to `on_result` with
/// `prefix`. A `change` that is an error adds nothing, and its text goes to
/// the banner.
fn add_filter(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
    prefix: &str,
    change: Result<AppliedFilter, String>,
) {
    let outcome = change.and_then(|filter| insert_filter(loaded, filter));
    report(on_result, prefix, outcome);
}

/// Adds `filter` to the filter list of the open document, at the index of
/// `new_filter_index`. The answer is that of `edit_document`.
fn insert_filter(loaded: Signal<Option<Document>>, filter: AppliedFilter) -> Result<(), String> {
    edit_document(loaded, |project| {
        Ok(Edit::AddFilter {
            index: new_filter_index(&project.filters, &filter),
            filter,
        })
    })
}

/// The index in `filters` where the panels put a new `filter`. A redaction
/// goes before the first keystroke HUD, because a box shows each key that a
/// redaction after it does not hide. Each other filter goes to the end of the
/// list, after each redaction. Thus each keystroke HUD stays after each
/// redaction.
fn new_filter_index(filters: &[AppliedFilter], filter: &AppliedFilter) -> usize {
    let first_hud = filters
        .iter()
        .position(|other| other.kind == crate::filters::keystroke_hud::kind());
    match first_hud {
        Some(index) if filter.kind == redaction::kind() => index,
        _ => filters.len(),
    }
}

/// The rows of the filters of one panel. Each row shows its text and a
/// Remove button that removes the filter at its index in the project.
/// `prefix` starts the banner text of a remove that fails.
fn filter_rows(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
    prefix: &'static str,
    rows: Vec<(usize, String)>,
) -> Element {
    rsx! {
        for (index, text) in rows {
            div { class: "edit-row", key: "{index}",
                span { "{text}" }
                button {
                    onclick: move |_| {
                        let outcome = edit_document(loaded, |_| Ok(Edit::RemoveFilter { index }));
                        report(on_result, prefix, outcome);
                    },
                    {REMOVE_LABEL}
                }
            }
        }
    }
}

/// One row for each time dilation filter of the project: the index of the
/// filter in the project, and the text of its row. Filters of other kinds
/// have no row, but they keep their place in the index.
fn speed_rows(document: &Option<Document>) -> Vec<(usize, String)> {
    let Some(open) = document else {
        return Vec::new();
    };
    open.editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let speed = time_dilation::speed_of(filter)?;
            let region = region_text(&filter.region);
            Some((index, format!("{region} at {}\u{d7}", speed.get())))
        })
        .collect()
}

/// One row for each idle compression of the project: the index of the filter
/// in the project, and the text of its row. Filters of other kinds have no
/// row, but they keep their place in the index.
fn idle_rows(document: &Option<Document>) -> Vec<(usize, String)> {
    let Some(open) = document else {
        return Vec::new();
    };
    open.editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let settings = idle_compression::settings_of(filter)?;
            let mut text = format!(
                "{}, idle of {} s or more to {} s",
                region_text(&filter.region),
                settings.threshold(),
                settings.compress_to()
            );
            let (top, bottom) = (settings.ignore_top_rows(), settings.ignore_bottom_rows());
            if top > 0 || bottom > 0 {
                text.push_str(&format!(", ignores {top} top and {bottom} bottom rows"));
            }
            Some((index, text))
        })
        .collect()
}

/// Reads the four fields of the idle panel: the threshold and the compressed
/// length in seconds, and the rows to ignore at the top and at the bottom.
/// The answer is the idle compression of the whole timeline to add, or the
/// reason why the fields do not make one. The render of the project refuses
/// more rows to ignore than the screen has after the filters before it.
fn idle_change(fields: [&str; 4]) -> Result<AppliedFilter, String> {
    let [threshold, compress_to, top, bottom] = fields;
    let threshold: f64 = threshold
        .trim()
        .parse()
        .map_err(|_| THRESHOLD_NOT_A_NUMBER)?;
    let compress_to: f64 = compress_to
        .trim()
        .parse()
        .map_err(|_| COMPRESS_TO_NOT_A_NUMBER)?;
    let top: u16 = top.trim().parse().map_err(|_| TOP_ROWS_NOT_A_COUNT)?;
    let bottom: u16 = bottom.trim().parse().map_err(|_| BOTTOM_ROWS_NOT_A_COUNT)?;
    let settings = IdleCompression::new(threshold, compress_to)
        .map_err(|error| error.to_string())?
        .ignoring_rows(top, bottom);
    Ok(idle_compression::applied(FilterRegion::All, settings))
}

/// Reads the start and the end fields of a panel as a range of the timeline in
/// seconds. The answer is the region, or the reason why the fields do not make
/// one.
fn range_from(start: &str, end: &str) -> Result<FilterRegion, String> {
    let start: f64 = start.trim().parse().map_err(|_| START_NOT_A_NUMBER)?;
    let end: f64 = end.trim().parse().map_err(|_| END_NOT_A_NUMBER)?;
    let start = Seconds::new(start).map_err(|error| error.to_string())?;
    let end = Seconds::new(end).map_err(|error| error.to_string())?;
    if f64::from(end) <= f64::from(start) {
        return Err(END_BEFORE_START.to_owned());
    }
    Ok(FilterRegion::Range { start, end })
}

/// Reads the start and the end fields of a panel as a region: the whole
/// timeline when both are empty, else the range that the fields state. The
/// answer is the region, or the reason why the fields do not make one.
fn region_from_fields(start: &str, end: &str) -> Result<FilterRegion, String> {
    if start.trim().is_empty() && end.trim().is_empty() {
        Ok(FilterRegion::All)
    } else {
        range_from(start, end)
    }
}

/// Reads the three fields of the speed panel: the start and the end of a
/// region in seconds, and a speed. The answer is the filter to add, or the
/// reason why the fields do not make one.
fn speed_change(start: &str, end: &str, speed: &str) -> Result<AppliedFilter, String> {
    let region = range_from(start, end)?;
    let speed: f64 = speed.trim().parse().map_err(|_| SPEED_NOT_A_NUMBER)?;
    let speed = Speed::new(speed).map_err(|error| error.to_string())?;
    Ok(time_dilation::applied(region, speed))
}

/// The button of the fast-forward panel that a click pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FastForwardButton {
    /// Skip to End.
    SkipToEnd,
    /// Accelerate.
    Accelerate,
    /// Summarize.
    Summarize,
}

/// The text of the five fields of the fast-forward panel.
#[derive(Debug, Clone, Copy)]
struct FastForwardFields<'a> {
    /// The start of the region.
    start: &'a str,
    /// The end of the region.
    end: &'a str,
    /// The speed of Accelerate.
    speed: &'a str,
    /// The number of first lines of Summarize.
    first: &'a str,
    /// The number of last lines of Summarize.
    last: &'a str,
}

/// Reads the fields that `button` uses. The answer is the filter to add, or
/// the reason why those fields do not make one.
fn fast_forward_change(
    button: FastForwardButton,
    fields: &FastForwardFields,
) -> Result<AppliedFilter, String> {
    let region = range_from(fields.start, fields.end)?;
    let mode = match button {
        FastForwardButton::SkipToEnd => Mode::SkipToEnd,
        FastForwardButton::Accelerate => {
            let speed: f64 = fields
                .speed
                .trim()
                .parse()
                .map_err(|_| SPEED_NOT_A_NUMBER)?;
            Mode::Accelerate(Acceleration::new(speed).map_err(|error| error.to_string())?)
        }
        FastForwardButton::Summarize => Mode::Summary {
            head: fields
                .first
                .trim()
                .parse()
                .map_err(|_| FIRST_LINES_NOT_A_COUNT)?,
            tail: fields
                .last
                .trim()
                .parse()
                .map_err(|_| LAST_LINES_NOT_A_COUNT)?,
        },
    };
    Ok(fast_forward::applied(region, mode))
}

/// The text of a fast-forward mode for a row.
fn mode_text(mode: Mode) -> String {
    match mode {
        Mode::SkipToEnd => SKIP_TO_END_TEXT.to_owned(),
        Mode::Accelerate(acceleration) => format!("accelerate at {}\u{d7}", acceleration.get()),
        Mode::Summary { head, tail } => {
            format!("summary of the first {head} and the last {tail} lines")
        }
    }
}

/// One row for each fast-forward filter of the project: the index of the
/// filter in the project, and the text of its row. Filters of other kinds
/// have no row, but they keep their place in the index.
fn fast_forward_rows(document: &Option<Document>) -> Vec<(usize, String)> {
    let Some(open) = document else {
        return Vec::new();
    };
    open.editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let mode = fast_forward::mode_of(filter)?;
            let region = region_text(&filter.region);
            Some((index, format!("{region}: {}", mode_text(mode))))
        })
        .collect()
}

/// One row for each redaction filter of the project: the index of the filter
/// in the project, and the text of its row. Filters of other kinds have no
/// row, but they keep their place in the index.
fn redaction_rows(document: &Option<Document>) -> Vec<(usize, String)> {
    let Some(open) = document else {
        return Vec::new();
    };
    open.editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let found = redaction::redaction_of(filter)?;
            let find = match found.find() {
                Find::Text(text) => format!("text \u{201c}{text}\u{201d}"),
                Find::Regex(pattern) => format!("regex /{pattern}/"),
                Find::Preset(preset) => preset.label().to_owned(),
            };
            let replacement = match found.replacement() {
                Replacement::Asterisks => REPLACE_ASTERISKS.to_owned(),
                Replacement::Blocks => REPLACE_BLOCKS.to_owned(),
                Replacement::Text(text) => format!("\u{201c}{text}\u{201d}"),
            };
            let events = if found.includes_input() {
                ROW_EVENTS_OUTPUT_AND_INPUT
            } else {
                EVENTS_OUTPUT
            };
            let region = match filter.region {
                FilterRegion::All => String::new(),
                FilterRegion::Range { start, end } => {
                    format!(", {} s to {} s", start.get(), end.get())
                }
            };
            Some((
                index,
                format!("{find} \u{2192} {replacement} ({events}){region}"),
            ))
        })
        .collect()
}

/// Reads the five fields of the redaction panel. `find` is the value of the
/// Find menu, `replace` is the value of the Replace with menu, and `events`
/// is the value of the Events menu. The pattern and the replacement text keep
/// their spaces, because a space can matter. The answer is the filter to add,
/// or the reason why the fields do not make one.
fn redaction_change(
    find: &str,
    pattern: &str,
    replace: &str,
    replacement: &str,
    events: &str,
) -> Result<AppliedFilter, String> {
    let find = match find {
        FIND_TEXT => Find::Text(pattern.to_owned()),
        FIND_REGEX => Find::Regex(pattern.to_owned()),
        key => Find::Preset(Preset::from_key(key).ok_or_else(|| format!("{UNKNOWN_FIND}: {key}"))?),
    };
    let replacement = match replace {
        REPLACE_ASTERISKS => Replacement::Asterisks,
        REPLACE_BLOCKS => Replacement::Blocks,
        REPLACE_TEXT => Replacement::Text(replacement.to_owned()),
        other => return Err(format!("{UNKNOWN_REPLACEMENT}: {other}")),
    };
    let redaction = Redaction::new(find, replacement, events == EVENTS_OUTPUT_AND_INPUT)
        .map_err(|error| error.to_string())?;
    Ok(redaction::applied(FilterRegion::All, &redaction))
}

/// The duration of the rendered project of the document as text, or the text
/// of the error that the render gives.
fn edited_duration(document: &Option<Document>) -> String {
    match document {
        None => String::new(),
        Some(open) => match open.editor.rendered_duration() {
            Ok(duration) => format_duration(duration),
            Err(error) => error.to_string(),
        },
    }
}

/// The seven rows of the properties panel for one recording.
fn metadata_rows(metadata: &RecordingMetadata) -> Element {
    let title = if metadata.title.is_empty() {
        UNTITLED
    } else {
        metadata.title.as_str()
    };
    let rows = [
        ("Title", title.to_owned(), None),
        ("Command", metadata.command.clone(), None),
        ("Duration", format_duration(metadata.duration), None),
        ("Events", metadata.event_count.to_string(), None),
        (
            "Size",
            format!("{}x{}", metadata.width, metadata.height),
            None,
        ),
        ("Recorded", format_recorded(metadata.timestamp), None),
        (
            "File",
            file_name(&metadata.file_path).to_owned(),
            Some(metadata.file_path.clone()),
        ),
    ];
    rsx! {
        for (label, value, hover) in rows {
            div { class: "metadata-item", key: "{label}",
                span { class: "metadata-label", "{label}" }
                span { class: "metadata-value", title: hover, "{value}" }
            }
        }
    }
}

mod annotations;
mod chapters;
mod export;
mod region_fields;
mod zooms;

#[cfg(test)]
mod tests;
