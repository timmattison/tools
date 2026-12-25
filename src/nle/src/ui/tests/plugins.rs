//! Tests of the Plugins section and of the plugins of the window. Each test has
//! a plugins directory and a settings file of its own.

use std::fs;
use std::sync::{Condvar, PoisonError};

use nle_plugins::{Host, HostError};
use tempfile::TempDir;
use tokio::sync::Notify;

use super::*;
use crate::plugins::fixtures::{host, install_in, CONFORMANCE, IN_PLACE_FORM, SPAN_FORM};
use crate::types::{FilterKind, FilterOptions};

mod analyzers;
mod development;
mod filters;
mod install;
mod renderers;

/// The text of the section while the plugins load.
const LOADING: &str = "The plugins load now.";
/// The longest time that a load of the plugins, or a run of the analyzers, can
/// take.
const PLUGIN_WORK_LIMIT: Duration = Duration::from_secs(120);
/// The text of the button that applies the limits.
const APPLY_LIMITS: &str = "Apply Limits";
/// The start of the banner for limits that do not apply.
const LIMITS_FAILED: &str = "Failed to change the limits of the plugins: ";

/// The plugins directory and the settings file of one test.
struct Home(TempDir);

impl Home {
    /// A home with one plugin folder for each pair of a folder name and an
    /// example plugin.
    fn new(folders: &[(&str, &str)]) -> Self {
        let home = Self(tempfile::tempdir().expect("a temporary folder"));
        fs::create_dir(home.plugins()).expect("the plugins directory");
        for (folder, package) in folders {
            install_in(package, &home.plugins().join(folder));
        }
        home
    }

    fn plugins(&self) -> PathBuf {
        self.0.path().join("plugins")
    }

    fn settings(&self) -> PathBuf {
        self.0.path().join("config").join("settings.json")
    }

    /// Writes the settings file.
    fn write_settings(&self, text: &str) {
        let file = self.settings();
        fs::create_dir_all(file.parent().expect("a directory")).expect("the directory");
        fs::write(file, text).expect("the settings");
    }

    fn store(&self) -> PluginStore {
        PluginStore::new(Some(self.plugins()), Some(self.settings()), || Ok(host()))
    }

    /// The window of the app with the plugins of this home.
    fn open(&self) -> Window {
        Window::open(&Fakes::new().plugins(self.store()))
    }
}

/// A gate before the host of one test. After [`Gate::hold_next`], it holds the
/// next load that asks for the host. Such a load read its files already. Each other
/// load passes.
struct Gate {
    state: Mutex<GateState>,
    opened: Condvar,
    /// The notice that the gate holds a load.
    arrived: Notify,
}

#[derive(PartialEq)]
enum GateState {
    Open,
    HoldsNext,
    Holds,
}

impl Gate {
    const fn new() -> Self {
        Self {
            state: Mutex::new(GateState::Open),
            opened: Condvar::new(),
            arrived: Notify::const_new(),
        }
    }

    /// Holds the next load until the answer goes away.
    fn hold_next(&'static self) -> HeldGate {
        self.set(GateState::HoldsNext);
        HeldGate(self)
    }

    fn set(&self, state: GateState) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = state;
        self.opened.notify_all();
    }

    /// The host of the tests, after the gate.
    fn host(&self) -> Result<&'static Host, &'static HostError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if *state == GateState::HoldsNext {
            *state = GateState::Holds;
            self.arrived.notify_one();
            drop(
                self.opened
                    .wait_while(state, |state| *state == GateState::Holds),
            );
        }
        Ok(host())
    }
}

/// Opens its gate when it goes away, also when the test fails. Else the end of the
/// tokio runtime waits for the thread of the held load, and the failed test never
/// ends.
struct HeldGate(&'static Gate);

impl Drop for HeldGate {
    fn drop(&mut self) {
        self.0.set(GateState::Open);
    }
}

impl Window {
    /// Runs the tasks of the app until `gate` holds a load.
    async fn holds_a_load(&mut self, gate: &Gate) {
        self.until(gate.arrived.notified(), PLUGIN_WORK_LIMIT)
            .await
            .expect("a load that asks for the host");
    }

    /// Runs the tasks of the app until the load of the plugins ends.
    pub(super) async fn plugins_loaded(&mut self) {
        self.gone(LOADING).await;
    }

    /// Runs the tasks of the app until the run of the analyzers ends.
    async fn analyzers_done(&mut self) {
        self.gone(ANALYZERS_RUN).await;
    }

    /// Runs the tasks of the app until `event` completes, and gives its output.
    /// It gives `None` when `limit` passes first.
    async fn until<T>(&mut self, event: impl Future<Output = T>, limit: Duration) -> Option<T> {
        let mut event = std::pin::pin!(event);
        tokio::time::timeout(limit, async {
            loop {
                tokio::select! {
                    output = &mut event => return output,
                    () = self.dom.wait_for_work() => self.render(),
                }
            }
        })
        .await
        .ok()
    }

    /// Runs the tasks of the app until the page does not hold `text`, which it
    /// shows during work of the plugins.
    async fn gone(&mut self, text: &str) {
        self.page_until(&format!("no {text:?}"), |page| !page.contains(text))
            .await;
    }

    /// Runs the tasks of the app until the page obeys `done`. `what` tells a person
    /// what the page must show.
    async fn page_until(&mut self, what: &str, done: impl Fn(&str) -> bool) {
        let end = tokio::time::timeout(PLUGIN_WORK_LIMIT, async {
            while !done(&self.html()) {
                self.dom.wait_for_work().await;
                self.render();
            }
        });
        if end.await.is_err() {
            panic!("not {what} after {PLUGIN_WORK_LIMIT:?}: {}", self.html());
        }
    }

    /// Applies `edits` to the project of `loaded`, as a panel does.
    fn apply_edits(
        &mut self,
        mut loaded: Signal<Option<Document>>,
        edits: impl IntoIterator<Item = Edit>,
    ) {
        self.dom.in_runtime(|| {
            loaded.with_mut(|document| {
                let open = document.as_mut().expect("a document");
                for edit in edits {
                    open.editor.apply(edit).expect("an edit that applies");
                }
            });
        });
        self.render();
    }

    /// Makes one step of the undo history of `loaded`, as the Undo button and the
    /// Redo button do.
    fn make_step(&mut self, loaded: Signal<Option<Document>>, step: HistoryStep) {
        let changed = self.dom.in_runtime(|| step_history(loaded, step));
        assert_eq!(changed, Ok(true), "{step:?}");
        self.render();
    }

    /// The Memory, Work, and Time fields. The first render creates them before
    /// each other field.
    fn limit_fields(&self) -> [ElementId; LIMIT_INPUTS] {
        self.listeners["input"][..LIMIT_INPUTS]
            .try_into()
            .expect("three fields")
    }

    /// The text of the Memory, Work, and Time fields, read from the page.
    fn limit_texts(&self) -> [String; LIMIT_INPUTS] {
        self.field_texts(">Download Plugin</button>", ">Apply Limits</button>")
    }

    /// Fills the three fields and clicks Apply Limits.
    fn apply_limits(&mut self, texts: [&str; LIMIT_INPUTS]) {
        for (field, text) in self.limit_fields().into_iter().zip(texts) {
            self.type_into(field, text);
        }
        self.click(self.apply_limits_button());
    }

    /// The message of the error banner.
    fn banner(&self) -> String {
        banner_text(&self.html()).expect("a banner")
    }
}

/// The markup of the name of a plugin or of a folder.
fn name(text: &str) -> String {
    format!("<span class=\"plugin-name\">{text}</span>")
}

/// The markup of the version and the type of a plugin.
fn facts(text: &str) -> String {
    format!("<span class=\"plugin-facts\">{text}</span>")
}

#[tokio::test]
async fn the_window_loads_each_plugin_at_its_start_and_shows_each_failure() {
    let home = Home::new(&[
        ("dilation", SPAN_FORM),
        ("colors", IN_PLACE_FORM),
        (".install", CONFORMANCE),
    ]);
    fs::create_dir(home.plugins().join("空")).expect("a folder with no manifest");
    let mut window = home.open();
    assert!(window.html().contains(LOADING), "{}", window.html());
    window.plugins_loaded().await;

    let page = window.html();
    for text in [
        name("time-dilation"),
        facts("0.1.0, span-filter"),
        "Plays a region faster or slower".to_owned(),
        name("reset-colors"),
        facts("0.1.0, in-place-filter"),
        "Resets the colors of the terminal at the end of a range".to_owned(),
        name("空"),
        facts("did not load"),
        "Make sure that the plugin folder holds a readable".to_owned(),
        home.plugins().display().to_string(),
    ] {
        assert!(page.contains(&text), "no {text} in {page}");
    }
    assert!(!page.contains("conformance"), "{page}");
    // No recording is open, and a failed folder is not an error of the window.
    assert_eq!(page.matches("No recording loaded").count(), 2, "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(!window.open_is_disabled(), "{page}");
}

#[tokio::test]
async fn a_directory_with_no_plugin_and_a_directory_with_a_problem_say_so() {
    let home = Home::new(&[]);
    let mut window = home.open();
    window.plugins_loaded().await;
    let page = window.html();
    assert!(page.contains("The directory holds no plugin."), "{page}");

    fs::remove_dir(home.plugins()).expect("an empty directory");
    fs::write(home.plugins(), "a file").expect("a file");
    let mut window = home.open();
    window.plugins_loaded().await;
    let page = window.html();
    assert!(page.contains("cannot read the plugins directory"), "{page}");
    assert!(!page.contains("The directory holds no plugin."), "{page}");
}

/// The load of the plugins ends before a person opens the recording, thus the
/// editor gets the plugins at the open and not at the end of the load.
#[tokio::test]
async fn a_recording_that_opens_after_the_load_gets_the_plugins() {
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let fakes = fakes_with_recording()
        .dialog(Answer::Ready(Some(PathBuf::from(EXPORT_PICKED))))
        .export(Vec::new(), Answer::Ready(Ok(PathBuf::from(EXPORT_WRITTEN))))
        .plugins(home.store());
    let mut window = Window::open(&fakes);
    window.plugins_loaded().await;
    // The row of the plugin made a button too, thus `export_button` does not
    // give the Export button here. It is the first button of the open.
    let before_open = window.clicks.len();
    window.click(window.open_button());
    window.settle().await;
    window.click(window.clicks[before_open]);
    window.settle().await;
    let script = fakes.script();
    let export = script.exports.first().expect("an export");
    assert!(
        export.editor.contains("plugin:time-dilation"),
        "{}",
        export.editor
    );
}

/// What `plugins_root` takes from the test, and gives back to it.
#[derive(Clone)]
struct PluginsInput {
    store: PluginStore,
    /// The document of the first render. The root takes it out.
    document: Rc<RefCell<Option<Document>>>,
    /// The plugins of the root.
    plugins: Rc<Cell<Option<Plugins>>>,
    /// The document signal of the root.
    loaded: Rc<Cell<Option<Signal<Option<Document>>>>>,
}

/// A test root that shows only the Plugins section.
fn plugins_root() -> Element {
    let input = use_context::<PluginsInput>();
    let loaded = use_signal(|| input.document.borrow_mut().take());
    let plugins = use_plugins(input.store, PluginLimits::default(), loaded);
    input.plugins.set(Some(plugins));
    input.loaded.set(Some(loaded));
    rsx! {
        PluginsPanel { plugins, on_result: |_| {} }
    }
}

impl PluginsInput {
    /// The input of a root with the plugins of `store` and with `document`.
    fn new(store: PluginStore, document: Option<Document>) -> Self {
        Self {
            store,
            document: Rc::new(RefCell::new(document)),
            plugins: Rc::default(),
            loaded: Rc::default(),
        }
    }
}

/// A window of `plugins_root` with the plugins of `home` and with `document`.
fn plugins_window(home: &Home, document: Option<Document>) -> (Window, PluginsInput) {
    let input = PluginsInput::new(home.store(), document);
    let dom = VirtualDom::new(plugins_root).with_root_context(input.clone());
    (Window::of(dom), input)
}

/// The filter of the plugin `name` on the whole timeline.
fn plugin_filter(name: &str, options: FilterOptions) -> AppliedFilter {
    AppliedFilter {
        kind: FilterKind::new(format!("plugin:{name}")),
        region: FilterRegion::All,
        options,
    }
}

#[tokio::test]
async fn a_document_that_is_open_before_the_load_ends_gets_the_plugins() {
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let mut document =
        Document::open(fixture(), Arc::new(crate::filters::registry())).expect("a document");
    document
        .editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: plugin_filter("time-dilation", FilterOptions::new().with("speed", 2.0)),
        })
        .expect("an edit that applies");
    let (mut window, input) = plugins_window(&home, Some(document));
    let loaded = input.loaded.take().expect("the root stored its signal");
    let duration = |window: &Window| {
        window.dom.in_runtime(|| {
            let document = loaded.peek();
            document
                .as_ref()
                .expect("a document")
                .editor
                .rendered_duration()
        })
    };
    let error = duration(&window).expect_err("no plugin has the kind");
    assert!(
        error.to_string().contains("plugin:time-dilation"),
        "{error}"
    );
    window.plugins_loaded().await;
    assert_eq!(
        duration(&window).expect("the plugin renders"),
        FIXTURE_DURATION / 2.0
    );
}

#[tokio::test]
async fn the_log_of_a_plugin_shows_each_new_line_until_a_click_hides_it() {
    let home = Home::new(&[("probe", CONFORMANCE)]);
    let (mut window, input) = plugins_window(&home, None);
    window.plugins_loaded().await;
    let plugins = input.plugins.take().expect("the root stored its plugins");
    let registry = window.dom.in_runtime(|| plugins.registry());
    let toggle = window.newest[0];
    assert!(window.html().contains(">Show Log</button>"));

    window.click(toggle);
    window.settle().await;
    let page = window.html();
    assert!(page.contains("The plugin wrote nothing."), "{page}");
    assert!(page.contains(">Hide Log</button>"), "{page}");

    let trap = plugin_filter("conformance", FilterOptions::new().with("probe", "trap"));
    registry
        .run(fixture().recording.events, &[trap])
        .expect_err("the probe traps");
    window.settle().await;
    let log = text_between(&window.html(), "class=\"plugin-log\">", "</pre>");
    assert!(log.contains("stderr: the probe panics"), "{log}");

    window.click(toggle);
    let page = window.html();
    assert!(!page.contains("the probe panics"), "{page}");
    assert!(page.contains(">Show Log</button>"), "{page}");
}

/// The scroll of a box with `column-reverse` starts at the end of its text. It
/// stays there when a line comes, until a person scrolls up.
#[test]
fn a_long_log_shows_its_newest_line() {
    let log = rule_body(".plugin-log");
    for declaration in [
        "display: flex;",
        "flex-direction: column-reverse;",
        "overflow: auto;",
    ] {
        assert!(log.contains(declaration), "no {declaration} in {log}");
    }
}

#[tokio::test]
async fn new_limits_go_into_the_settings_file_and_load_the_plugins_again() {
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let mut window = home.open();
    assert!(window.button_is_disabled(APPLY_LIMITS), "during a load");
    window.click(window.apply_limits_button());
    assert!(
        !home.settings().exists(),
        "a click during a load does nothing"
    );
    window.plugins_loaded().await;
    assert_eq!(window.limit_texts(), ["1024", "10", "300"]);
    assert!(!window.button_is_disabled(APPLY_LIMITS));

    // The component of a Rust plugin starts with more than 1 MiB of memory.
    window.apply_limits(["1", "20", "600"]);
    assert!(window.html().contains(LOADING), "{}", window.html());
    window.plugins_loaded().await;
    let page = window.html();
    assert!(
        page.contains("the limit of one call is 1048576 bytes"),
        "{page}"
    );
    assert!(!page.contains(&name("time-dilation")), "{page}");

    // The next start of the editor reads the new limits.
    let mut next = home.open();
    assert_eq!(next.limit_texts(), ["1", "20", "600"]);
    next.plugins_loaded().await;
    assert!(next
        .html()
        .contains("the limit of one call is 1048576 bytes"));

    next.apply_limits(["1024", "20", "600"]);
    next.plugins_loaded().await;
    let page = next.html();
    assert!(page.contains(&name("time-dilation")), "{page}");
    assert!(!page.contains(&facts("did not load")), "{page}");
}

#[tokio::test]
async fn a_limit_outside_its_range_changes_nothing_and_shows_the_banner() {
    let home = Home::new(&[]);
    let mut window = home.open();
    window.plugins_loaded().await;
    window.apply_limits(["1024", "0", "300"]);
    let banner = window.banner();
    assert!(banner.starts_with(LIMITS_FAILED), "{banner}");
    assert!(banner.contains("the work of one call must be"), "{banner}");
    assert!(!window.html().contains(LOADING), "no load starts");
    assert!(!home.settings().exists(), "no file is written");

    // Good limits remove the banner, as each edit does.
    window.apply_limits(["1024", "10", "300"]);
    window.plugins_loaded().await;
    assert!(!window.html().contains("role=\"alert\""));
}

#[tokio::test]
async fn a_settings_file_that_breaks_a_rule_shows_the_banner_and_the_defaults() {
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    home.write_settings(r#"{"plugin_limits": {"memory_mib": 0}}"#);
    let mut window = home.open();
    let banner = window.banner();
    assert!(
        banner.contains("Correct the file, or delete it"),
        "{banner}"
    );
    assert_eq!(window.limit_texts(), ["1024", "10", "300"]);
    window.plugins_loaded().await;
    assert!(window.html().contains(&name("time-dilation")));
}

#[tokio::test]
async fn limits_that_cannot_be_saved_do_not_apply() {
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let mut window = home.open();
    window.plugins_loaded().await;
    // A file takes the place of the directory of the settings.
    fs::write(home.settings().parent().expect("a directory"), "a file").expect("a file");
    window.apply_limits(["1", "10", "300"]);
    let banner = window.banner();
    assert!(banner.starts_with(LIMITS_FAILED), "{banner}");
    assert!(banner.contains("Make sure that you can write"), "{banner}");
    let page = window.html();
    assert!(!page.contains(LOADING), "no load starts: {page}");
    assert!(page.contains(&name("time-dilation")), "{page}");
}

/// The Remove of a plugin filter applies also when the project does not render
/// after it. Two pauses past the new end must not hold each other in the
/// project.
#[tokio::test]
async fn each_pause_past_the_end_goes_away_after_the_remove_of_a_plugin_filter() {
    let home = Home::new(&[]);
    let mut window = window_with_recording(&fakes_with_recording().plugins(home.store())).await;
    window.note_open_buttons();
    window.plugins_loaded().await;
    // The plugin loads after the open of the recording, thus the newest render
    // made only the controls of the plugin.
    install_in(SPAN_FORM, &home.plugins().join("dilation"));
    window.apply_limits(["1024", "10", "300"]);
    window.plugins_loaded().await;
    // The inputs of the form: the plugin menu, Start, End, and Speed.
    let inputs = window.newest_listeners_of("input");
    let [_, _, _, speed] = inputs[..] else {
        panic!("the form made the inputs {inputs:?}")
    };
    // The Show Log button, then Add Filter.
    let [_, add] = window.newest[..] else {
        panic!("the plugin made the buttons {:?}", window.newest)
    };
    window.type_into(speed, "0.5");
    window.click(add);
    // A row makes its Remove button first, then Edit.
    let [remove_filter, _] = window.newest[..] else {
        panic!("the row made the buttons {:?}", window.newest)
    };
    window.add_pause(55.0).await;
    window.add_pause(50.0).await;
    assert_eq!(
        pause_fields(&window),
        expected_pause_fields("1", &[("0:50.0", "1"), ("0:55.0", "1")])
    );

    window.click(remove_filter);
    window.settle().await;
    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(page.contains(preview::PREVIEW_FAILED_PREFIX), "{page}");

    // The render refuses the pause of the first row. Only that row is new, thus
    // the newest render made only its Remove button.
    let refused = (
        "Pause past the end, duration (s)".to_owned(),
        "1".to_owned(),
    );
    let other = ("Pause, duration (s)".to_owned(), "1".to_owned());
    assert_eq!(pause_fields(&window)[1..], [refused.clone(), other]);

    // The next row takes the place of a removed row, and its button too.
    let remove = window.remove_button();
    for rows in [vec![refused], vec![]] {
        window.click(remove);
        let page = window.html();
        assert!(!page.contains("role=\"alert\""), "{page}");
        // The first field is the field for the next pause.
        assert_eq!(pause_fields(&window)[1..], rows, "{page}");
    }
    window.settle().await;
    let page = window.html();
    assert!(!page.contains(preview::PREVIEW_FAILED_PREFIX), "{page}");
    assert!(page.contains(&edited_row("1m 5.3s")), "{page}");

    window.click(window.undo_button());
    assert_eq!(pause_fields(&window).len(), 2, "{}", window.html());
}
