//! Tests of the analyzers of the window: their run after each render, the
//! Analyzers panel, and their markers on the strip of the timeline.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use super::*;
use crate::analysis::{Analysis, AnalyzerRegistry, Metric};
use crate::filters::idle_compression::{self, IdleCompression};
use crate::plugins::fixtures::{install_conformance_analyzer_in, ANALYZER};
use crate::types::AppliedAnalyzer;

/// The name of the example analyzer.
const PAUSES: &str = "find-pauses";
/// The heading of the panel.
const HEADING: &str = "<h3>Analyzers</h3>";
/// The text below an analyzer while no run is possible.
const WAITING: &str = "The analyzers run when the plugins are loaded and the project renders";
/// The start tag of a row of the panel.
const ROW: &str = "<div class=\"edit-row\">";

/// A recording of 20 s. With the default of the example, 2 s, it has a pause of
/// 3 s at 1 s, and a pause of 5 s at 5 s.
fn recording_with_pauses() -> LoadedRecording {
    let mut loaded = fixture();
    loaded.recording.duration = 20.0;
    loaded.recording.events = [0.0, 1.0, 4.0, 5.0, 10.0]
        .map(|time| Event {
            time,
            event_type: EventType::Output,
            data: "x".into(),
        })
        .to_vec();
    loaded
}

/// What `analyzers_root` takes from the test, and gives back to it.
#[derive(Clone)]
struct AnalyzersInput {
    store: PluginStore,
    limits: PluginLimits,
    /// The analyzers in the place of those of the plugins.
    registry: Option<Arc<AnalyzerRegistry>>,
    /// The document signal of the root.
    loaded: Rc<Cell<Option<Signal<Option<Document>>>>>,
}

/// A test root that shows the preview, the timeline, and the Analyzers panel of
/// a document, the banner, and `LOADING` while the plugins load.
fn analyzers_root() -> Element {
    let input = use_context::<AnalyzersInput>();
    let loaded = use_signal(|| {
        let filters = Arc::new(crate::filters::registry());
        Some(Document::open(recording_with_pauses(), filters).expect("a document"))
    });
    input.loaded.set(Some(loaded));
    let plugins = use_plugins(input.store, input.limits, loaded);
    let registry = input.registry;
    let analyses = use_analyses(loaded, move || {
        registry.clone().or_else(|| plugins.analyzers())
    });
    let theme = use_signal(PreviewTheme::default);
    let rendered = preview::use_rendered(loaded, theme);
    let transport = preview::use_transport();
    let pause_tool = use_pause_tool();
    let view = use_signal(View::default);
    let selection = use_signal(|| None::<Selected>);
    let mut banner = use_signal(|| None::<String>);
    rsx! {
        if let Some(message) = banner() {
            div { role: "alert", {message} }
        }
        if plugins.is_loading() {
            p { {LOADING} }
        }
        PreviewPane { loaded, rendered, transport, theme }
        Timeline { loaded, rendered, analyses, transport, view, selection, pause_tool, banner }
        AnalyzersPanel {
            loaded,
            plugins,
            analyses,
            on_result: move |outcome: Result<(), String>| banner.set(outcome.err()),
        }
    }
}

/// An open document with its analyzers.
struct Analyzers {
    window: Window,
    loaded: Signal<Option<Document>>,
    /// The Add Analyzer button, when an analyzer plugin loaded. The Save Analyzer
    /// button is the same element.
    submit: Option<ElementId>,
}

impl Analyzers {
    /// A document with no analyzer, after the load of the plugins of `home`.
    async fn open(home: &Home) -> Self {
        Self::open_with(home.store(), PluginLimits::default(), None).await
    }

    async fn open_with(
        store: PluginStore,
        limits: PluginLimits,
        registry: Option<Arc<AnalyzerRegistry>>,
    ) -> Self {
        let input = AnalyzersInput {
            store,
            limits,
            registry,
            loaded: Rc::default(),
        };
        let dom = VirtualDom::new(analyzers_root).with_root_context(input.clone());
        let mut window = Window::of(dom);
        let before = window.clicks.len();
        window.plugins_loaded().await;
        Self {
            submit: window.clicks.get(before).copied(),
            window,
            loaded: input.loaded.take().expect("the root stored its signal"),
        }
    }

    /// Clicks Add Analyzer or Save Analyzer.
    fn submit(&mut self) {
        self.window
            .click(self.submit.expect("an analyzer plugin loaded"));
    }

    /// Applies `edits` to the project, as a different panel does.
    fn apply(&mut self, edits: impl IntoIterator<Item = Edit>) {
        self.window.apply_edits(self.loaded, edits);
    }

    /// Adds the analyzers `applied` to the project, and waits for the end of
    /// their run.
    async fn analyze(&mut self, applied: impl IntoIterator<Item = AppliedAnalyzer>) {
        self.apply(
            applied
                .into_iter()
                .map(|analyzer| Edit::AddAnalyzer { analyzer }),
        );
        self.run_ends().await;
    }

    /// Runs the tasks of the app until the run of the analyzers ends.
    async fn run_ends(&mut self) {
        self.window.analyzers_done().await;
    }

    /// The analyzers of the project.
    fn applied(&self) -> Vec<AppliedAnalyzer> {
        self.read(|open| open.editor.project().analyzers.clone())
    }

    /// The render of the project.
    fn render(&self) -> Arc<Recording> {
        self.read(|open| open.editor.render().expect("the project renders"))
    }

    fn read<T>(&self, read: impl FnOnce(&Document) -> T) -> T {
        self.window.dom.in_runtime(|| {
            let document = self.loaded.peek();
            read(document.as_ref().expect("a document"))
        })
    }

    /// The text of each row of the panel, and the markup below that row.
    fn rows(&self) -> Vec<(String, String)> {
        rows_of(&self.window.html())
    }

    /// The Edit button and the Remove button of the one row that the newest
    /// render made. A row makes its Remove button first, because Edit is
    /// conditional.
    fn row_buttons(&self) -> [ElementId; 2] {
        let [remove, edit] = self.window.newest[..] else {
            panic!("the render made {:?}", self.window.newest);
        };
        [edit, remove]
    }

    fn page(&self) -> String {
        self.window.html()
    }
}

/// The text of each row of the Analyzers panel in `page`, and the markup below
/// that row.
fn rows_of(page: &str) -> Vec<(String, String)> {
    let (_, panel) = page.split_once(HEADING).unwrap_or_else(|| {
        panic!("no {HEADING} in {page}");
    });
    let rows = inside(panel).split(ROW).skip(1);
    rows.map(|row| {
        let (_, below) = row.split_once("</div></div>").expect("the end of the row");
        (
            text_between(row, "<span class=\"plugin-text\">", "</span>"),
            below.to_owned(),
        )
    })
    .collect()
}

/// The part of `markup` before the end tag of the `div` that holds it.
fn inside(markup: &str) -> &str {
    let mut depth = 0_usize;
    for (place, _) in markup.match_indices('<') {
        let (before, tag) = markup.split_at(place);
        if tag.starts_with("<div") {
            depth += 1;
        } else if tag.starts_with("</div>") {
            match depth.checked_sub(1) {
                Some(outer) => depth = outer,
                None => return before,
            }
        }
    }
    panic!("no end tag of the outer div in {markup}");
}

/// The markup of the metric `name` with the text `value`.
fn metric(name: &str, value: &str) -> String {
    format!(
        "<div class=\"metadata-item\"><span class=\"metadata-label plugin-text\">{name}</span>\
         <span class=\"metadata-value plugin-text\">{value}</span></div>"
    )
}

/// The markup of the lines of the markers with the texts `markers`.
fn markers(markers: &[&str]) -> String {
    let lines: String = markers
        .iter()
        .map(|marker| format!("<li class=\"plugin-text\">{marker}</li>"))
        .collect();
    format!("<ul class=\"analyzer-markers\">{lines}</ul>")
}

/// The markup below the row of the example analyzer.
fn pauses(count: &str, longest: &str, texts: &[&str]) -> String {
    let markers = if texts.is_empty() {
        String::new()
    } else {
        markers(texts)
    };
    metric("Pauses", count) + &metric("Longest pause", longest) + &markers
}

/// The markup of each analyzer marker of the strip in `page`: its place and its
/// text.
fn strip_of(page: &str) -> Vec<(String, String)> {
    page.split("<span class=\"timeline-mark analyzer-mark\" ")
        .skip(1)
        .map(|marker| {
            (
                text_between(marker, "style=\"", "\""),
                text_between(marker, "title=\"", "\""),
            )
        })
        .collect()
}

/// The place and the text of a marker of the example analyzer on the strip.
fn on_strip(place: &str, text: &str) -> (String, String) {
    (format!("left: {place}%"), format!("{PAUSES}: {text}"))
}

/// The analyzer of the plugin `name` with `options`.
fn analyzer(name: &str, options: FilterOptions) -> AppliedAnalyzer {
    AppliedAnalyzer {
        kind: FilterKind::new(format!("plugin:{name}")),
        options,
    }
}

/// The example analyzer with its default.
fn find_pauses() -> AppliedAnalyzer {
    analyzer(PAUSES, FilterOptions::new())
}

/// The conformance plugin as an analyzer, with its probe `name`.
fn probe(name: &str, argument: &str) -> AppliedAnalyzer {
    let options = FilterOptions::new()
        .with("probe", name)
        .with("argument", argument);
    analyzer("conformance", options)
}

/// A home with the example analyzer, a filter, and the conformance plugin as an
/// analyzer.
fn home() -> Home {
    let home = Home::new(&[("pauses", ANALYZER), ("dilation", SPAN_FORM)]);
    install_conformance_analyzer_in(&home.plugins().join("probe"));
    home
}

/// The window of the app with `loaded`, after a load of the plugins of `home`
/// with `limits`. The first load can end before or after the open of the
/// recording. This load ends after it, thus the newest render made the buttons of
/// the plugins and of their forms, and no other button.
async fn window_after_a_load(
    home: &Home,
    loaded: LoadedRecording,
    limits: [&str; LIMIT_INPUTS],
) -> Window {
    let fakes = Fakes::new()
        .pick(picked())
        .load(Answer::Ready(Ok(loaded)))
        .plugins(home.store());
    let mut window = window_with_recording(&fakes).await;
    window.plugins_loaded().await;
    window.apply_limits(limits);
    window.plugins_loaded().await;
    window
}

#[tokio::test]
async fn the_window_shows_the_metrics_and_the_markers_of_an_analyzer() {
    let home = Home::new(&[("pauses", ANALYZER), ("dilation", SPAN_FORM)]);
    let limits = ["1024", "10", "300"];
    let mut window = window_after_a_load(&home, recording_with_pauses(), limits).await;
    let page = window.html();
    // Each panel has only the plugins of its list.
    for (heading, plugin) in [
        ("<h3>Plugin Filters</h3>", "time-dilation"),
        (HEADING, PAUSES),
    ] {
        let menu = text_between(&page, heading, "</select>");
        let (_, menu) = menu
            .split_once("<select>")
            .expect("the menu of the plugins");
        assert_eq!(menu, menu_option(plugin, plugin, true), "{heading}");
    }
    assert!(!page.contains(MARK_STRIP), "{page}");

    // The load made the Show Log button of each plugin, then the buttons of the
    // two forms, in the order of the page.
    let [_, _, _, add] = window.newest[..] else {
        panic!("the load made {:?}", window.newest);
    };
    window.click(add);
    window.analyzers_done().await;

    let page = window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
    let found = ["pause of 3.0 s at 0m 1.0s", "pause of 5.0 s at 0m 5.0s"];
    assert_eq!(
        rows_of(&page),
        [(PAUSES.to_owned(), pauses("2", "5 s", &found))]
    );
    assert_eq!(
        strip_of(&page),
        [on_strip("5.00", found[0]), on_strip("25.00", found[1])]
    );
    assert!(
        page.contains("2 analyzer markers on the edited recording"),
        "{page}"
    );
    // Tim decided on issue #811 (D-811-2): the chapter panel does not show the
    // markers. The ruler shows only the chapters of the project.
    let (_, chapters) = page
        .split_once("<div class=\"chapters-panel\">")
        .expect("the chapter panel");
    let chapters = inside(chapters);
    assert!(chapters.contains("No chapters yet"), "{chapters}");
    assert!(!chapters.contains("pause of"), "{chapters}");
    assert!(!page.contains("class=\"chapter-mark\""), "{page}");
}

/// The times of an analysis are those of the edited recording, thus each change
/// of the render needs a new run.
#[tokio::test]
async fn each_render_runs_the_analyzers_again() {
    let mut document = Analyzers::open(&home()).await;
    document.analyze([find_pauses()]).await;
    assert_eq!(strip_of(&document.page()).len(), 2);

    // The pauses of 5 s and of 10 s become 1 s. The last one ends the recording,
    // thus no event comes after it.
    let idle = IdleCompression::new(4.0, 1.0).expect("the settings are valid");
    document.apply([Edit::AddFilter {
        index: 0,
        filter: idle_compression::applied(FilterRegion::All, idle),
    }]);
    document.run_ends().await;

    let page = document.page();
    let found = "pause of 3.0 s at 0m 1.0s";
    assert_eq!(
        rows_of(&page),
        [(PAUSES.to_owned(), pauses("1", "3 s", &[found]))]
    );
    // 1 s of 7 s.
    assert_eq!(strip_of(&page), [on_strip("14.29", found)]);
    // The strip shows the marks of the filter too, with a count of their own. The
    // marker comes after them, thus no mark covers it.
    let strip = "<span class=\"timeline-mark";
    let ticks: Vec<bool> = page
        .split(strip)
        .skip(1)
        .map(|tick| tick.starts_with(" analyzer-mark"))
        .collect();
    assert_eq!(ticks, [false, false, true], "{page}");
    assert!(page.contains("2 marks on the edited recording"), "{page}");
    assert!(
        page.contains("1 analyzer marker on the edited recording"),
        "{page}"
    );

    document
        .window
        .make_step(document.loaded, HistoryStep::Undo);
    document.run_ends().await;
    assert_eq!(strip_of(&document.page()).len(), 2);
}

/// New limits load the plugins again, and the analyzers then run again. Thus an
/// analyzer that failed at the old limits gives its analysis.
#[tokio::test]
async fn new_limits_run_the_analyzers_again() {
    let home = Home::new(&[("pauses", ANALYZER)]);
    // One call gets all the events, thus this data passes the memory limit. The
    // preview does not replay an input event.
    let mut loaded = recording_with_pauses();
    loaded.recording.events[0].event_type = EventType::Input;
    loaded.recording.events[0].data = "x".repeat(4 << 20);
    let mut window = window_after_a_load(&home, loaded, ["4", "10", "300"]).await;
    // The Show Log button of the plugin, then the button of the form.
    let [_, add] = window.newest[..] else {
        panic!("the load made {:?}", window.newest);
    };
    window.click(add);
    window.analyzers_done().await;

    let page = window.html();
    let rows = rows_of(&page);
    let (_, below) = &rows[0];
    assert!(below.contains("class=\"plugin-failure"), "{below}");
    let limit = "the limit of one call is 4194304 bytes";
    assert!(below.contains(limit), "{below}");
    assert_eq!(strip_of(&page), []);

    window.apply_limits(["1024", "10", "300"]);
    window.plugins_loaded().await;
    window.analyzers_done().await;

    let found = ["pause of 3.0 s at 0m 1.0s", "pause of 5.0 s at 0m 5.0s"];
    assert_eq!(
        rows_of(&window.html()),
        [(PAUSES.to_owned(), pauses("2", "5 s", &found))]
    );
}

/// A trap, an `err` answer, a limit, and an absent plugin. Each failure shows in
/// the row of its analyzer. The render, the preview, and the other analyzers are
/// as with no failed analyzer, and there is no banner.
#[tokio::test]
async fn a_failed_analyzer_shows_its_failure_and_the_render_completes() {
    let limits = PluginLimits::from_text("256", "1", "300").expect("the limits are valid");
    let mut document = Analyzers::open_with(home().store(), limits, None).await;
    let before = document.render();
    let analyzers = [
        probe("trap", ""),
        find_pauses(),
        probe("error", "no 日本語 🎉"),
        probe("loop", ""),
        analyzer("gone", FilterOptions::new()),
    ];

    document.analyze(analyzers.clone()).await;

    let page = document.page();
    let rows = document.rows();
    assert_eq!(rows.len(), analyzers.len(), "{rows:?}");
    for (index, reason) in [
        (0, "the plugin `conformance` 0.1.0 trapped"),
        (2, "answered an error: no 日本語 🎉"),
        (3, "used all of the 1000000000 units of fuel"),
        (4, "no analyzer plugin `gone` is loaded"),
    ] {
        let (_, below) = &rows[index];
        assert!(below.contains("class=\"plugin-failure"), "{below}");
        assert!(below.contains(reason), "{reason} missing in {below}");
        assert!(!below.contains("metadata-item"), "{below}");
    }
    let found = ["pause of 3.0 s at 0m 1.0s", "pause of 5.0 s at 0m 5.0s"];
    assert_eq!(rows[1].1, pauses("2", "5 s", &found));
    assert_eq!(strip_of(&page).len(), found.len(), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(
        !page.contains(preview::PREVIEW_FAILED_PREFIX),
        "the preview shows the render: {page}"
    );
    assert_eq!(document.render(), before);
    assert_eq!(document.applied(), analyzers);

    // The failure stops no later render, and each analyzer runs again after it.
    let speed = Speed::new(2.0).expect("the speed is valid");
    document.apply([Edit::AddFilter {
        index: 0,
        filter: time_dilation::applied(FilterRegion::All, speed),
    }]);
    document.run_ends().await;
    assert!((document.render().duration - 10.0).abs() < f64::EPSILON);
    let rows = document.rows();
    assert!(rows[0].1.contains("trapped"), "{rows:?}");
    let found = "pause of 2.5 s at 0m 2.5s";
    assert_eq!(rows[1].1, pauses("1", "2.5 s", &[found]));
}

/// What a run of the gate analyzer reports. Each value is the time of the last
/// event that the run got, thus it identifies the run.
#[derive(Debug, PartialEq)]
enum RunEvent {
    Started(f64),
    Ended(f64),
}

/// The first run gets the render of 20 s, and the edit replaces it before it
/// ends. Each run reports its start and its end, and waits for the test before
/// its end. The test waits for each report before it reads the page.
#[tokio::test]
async fn a_replaced_run_never_shows_and_two_runs_never_go_together() {
    let (release, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let (report, mut reports) = tokio::sync::mpsc::unbounded_channel();
    let running = AtomicUsize::new(0);
    let most = Arc::new(AtomicUsize::new(0));
    let most_seen = Arc::clone(&most);
    let mut registry = AnalyzerRegistry::new();
    registry.register(
        FilterKind::new("plugin:gate"),
        Arc::new(move |events, _| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            let last = events.last().map_or(0.0, |event| event.time);
            // A send fails only after the end of the test.
            let _ = report.send(RunEvent::Started(last));
            // The channel closes when the test ends, thus no run waits forever.
            let _ = gate.lock().expect("the gate").recv();
            running.fetch_sub(1, Ordering::SeqCst);
            let _ = report.send(RunEvent::Ended(last));
            Ok(Analysis {
                marks: vec![Mark {
                    time: last,
                    label: "the end".to_owned(),
                }],
                metrics: vec![Metric {
                    name: "Last event".to_owned(),
                    value: last,
                    unit: Some("s".to_owned()),
                }],
            })
        }),
    );
    let limits = PluginLimits::default();
    let mut document = Analyzers::open_with(no_plugins(), limits, Some(Arc::new(registry))).await;
    let gate = analyzer("gate", FilterOptions::new());
    document.apply([Edit::AddAnalyzer { analyzer: gate }]);
    let started = document.window.until(reports.recv(), PLUGIN_WORK_LIMIT);
    assert_eq!(started.await, Some(Some(RunEvent::Started(10.0))));
    let page = document.page();
    assert!(page.contains(ANALYZERS_RUN), "{page}");

    let speed = Speed::new(2.0).expect("the speed is valid");
    document.apply([Edit::AddFilter {
        index: 0,
        filter: time_dilation::applied(FilterRegion::All, speed),
    }]);
    // The second run must not start during the first one.
    let early = document.window.until(reports.recv(), SETTLE_ROUND_TIMEOUT);
    assert_eq!(early.await, None);
    release.send(()).expect("the first run waits");
    for report in [RunEvent::Ended(10.0), RunEvent::Started(5.0)] {
        let next = document.window.until(reports.recv(), PLUGIN_WORK_LIMIT);
        assert_eq!(next.await, Some(Some(report)));
    }
    // The app gets time to show a result of the first run, which is wrong.
    let none = document.window.until(reports.recv(), SETTLE_ROUND_TIMEOUT);
    assert_eq!(none.await, None);
    let page = document.page();
    assert!(page.contains(ANALYZERS_RUN), "{page}");
    assert!(!page.contains("Last event"), "{page}");

    release.send(()).expect("the second run waits");
    document.run_ends().await;
    let rows = document.rows();
    let marker = "the end at 0m 5.0s";
    assert_eq!(rows[0].1, metric("Last event", "5 s") + &markers(&[marker]));
    assert_eq!(strip_of(&document.page()).len(), 1);

    // The third run waits for the test, thus the page is that of a run.
    document
        .window
        .make_step(document.loaded, HistoryStep::Undo);
    let page = document.page();
    assert!(page.contains(ANALYZERS_RUN), "{page}");
    assert_eq!(strip_of(&page), [], "an old marker has an old time");
    assert_eq!(most_seen.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_analyzer_waits_while_the_project_does_not_render() {
    let mut document = Analyzers::open(&home()).await;
    document.analyze([find_pauses()]).await;
    let absent = plugin_filter("gone", FilterOptions::new());
    document.apply([Edit::AddFilter {
        index: 0,
        filter: absent,
    }]);
    let rows = document.rows();
    assert!(rows[0].1.contains(WAITING), "{rows:?}");
    assert!(!document.page().contains(ANALYZERS_RUN));

    document.apply([Edit::RemoveFilter { index: 0 }]);
    document.run_ends().await;
    let rows = document.rows();
    assert!(rows[0].1.contains("Longest pause"), "{rows:?}");
}

#[tokio::test]
async fn an_analyzer_that_gives_nothing_says_so() {
    let mut registry = AnalyzerRegistry::new();
    registry.register(
        FilterKind::new("plugin:quiet"),
        Arc::new(|_, _| Ok(Analysis::default())),
    );
    let limits = PluginLimits::default();
    let mut document = Analyzers::open_with(no_plugins(), limits, Some(Arc::new(registry))).await;
    document
        .analyze([analyzer("quiet", FilterOptions::new())])
        .await;
    let rows = document.rows();
    assert!(
        rows[0].1.contains("The analyzer found nothing."),
        "{rows:?}"
    );
    assert!(!document.page().contains(MARK_STRIP));
}

/// The panel is the form of the Plugin Filters panel, with no region. Each edit
/// is one undo step.
#[tokio::test]
async fn the_form_adds_changes_and_removes_an_analyzer() {
    let home = Home::new(&[("pauses", ANALYZER)]);
    let mut document = Analyzers::open(&home).await;
    let page = document.page();
    let panel = text_between(&page, HEADING, "<button");
    for region in ["Start (s)", "End (s)"] {
        assert!(!panel.contains(region), "{panel}");
    }
    assert!(panel.contains("An analyzer reads the whole edited recording"));
    let [_, seconds] = document.window.newest_listeners_of("input")[..] else {
        panic!("the form has the menu and one option: {panel}");
    };
    let with = |seconds: f64| analyzer(PAUSES, FilterOptions::new().with("seconds", seconds));

    document.window.type_into(seconds, "0");
    document.submit();
    let banner = text_between(&document.page(), "role=\"alert\">", "</div>");
    let start = "Failed to add the analyzer: the value of `Shortest pause (seconds)` is 0, which \
                 is below the minimum 0.1.";
    assert!(banner.starts_with(start), "{banner}");
    assert_eq!(document.applied(), []);

    document.window.type_into(seconds, "4");
    document.submit();
    let [edit, remove] = document.row_buttons();
    document.run_ends().await;
    let page = document.page();
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert_eq!(document.applied(), [with(4.0)]);
    let (text, below) = &document.rows()[0];
    assert_eq!(text, "find-pauses, Shortest pause (seconds) 4");
    assert_eq!(*below, pauses("1", "5 s", &["pause of 5.0 s at 0m 5.0s"]));

    document.window.click(edit);
    let page = document.page();
    assert!(page.contains(">Save Analyzer</button>"), "{page}");
    assert!(!page.contains(">Add Analyzer</button>"), "{page}");
    document.window.type_into(seconds, "3");
    document.submit();
    document.run_ends().await;
    assert_eq!(document.applied(), [with(3.0)]);
    assert_eq!(strip_of(&document.page()).len(), 2);
    assert!(document.page().contains(">Add Analyzer</button>"));

    document.window.click(remove);
    assert_eq!(document.applied(), []);
    let page = document.page();
    assert_eq!(rows_of(&page), []);
    assert!(!page.contains(MARK_STRIP), "{page}");

    for analyzers in [&[with(3.0)][..], &[with(4.0)], &[]] {
        document
            .window
            .make_step(document.loaded, HistoryStep::Undo);
        assert_eq!(document.applied(), analyzers);
    }
}

#[tokio::test]
async fn an_analyzer_with_no_loaded_plugin_has_a_row_with_only_remove() {
    let mut document = Analyzers::open(&Home::new(&[])).await;
    let page = document.page();
    assert!(!page.contains(HEADING), "no plugin and no analyzer: {page}");

    document
        .analyze([analyzer("空", FilterOptions::new())])
        .await;
    let (text, below) = &document.rows()[0];
    assert_eq!(text, "空, the plugin is not loaded");
    assert!(below.contains("or remove the analyzer."), "{below}");
    let [remove] = document.window.newest[..] else {
        panic!("the row has one button: {}", document.page());
    };
    document.window.click(remove);
    let page = document.page();
    assert!(!page.contains(HEADING), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

/// No built-in analyzer exists, thus an analyzer with a kind that has no prefix
/// `plugin:` always fails. A person who edited the project file can make one.
#[tokio::test]
async fn an_analyzer_of_a_kind_with_no_prefix_has_a_row_with_its_reason_and_remove() {
    let mut document = Analyzers::open(&home()).await;
    document
        .analyze([AppliedAnalyzer {
            kind: FilterKind::new(PAUSES),
            options: FilterOptions::new(),
        }])
        .await;

    let rows = document.rows();
    let [(text, below)] = rows.as_slice() else {
        panic!("not one row for the analyzer: {}", document.page());
    };
    assert_eq!(text, PAUSES);
    assert!(below.contains("class=\"plugin-failure"), "{below}");
    assert!(
        below.contains("the kind `find-pauses` names no plugin"),
        "{below}"
    );

    let [_, remove] = document.row_buttons();
    document.window.click(remove);
    assert_eq!(document.applied(), []);
    let page = document.page();
    assert_eq!(rows_of(&page), []);
    assert!(!page.contains("role=\"alert\""), "{page}");
}

/// Tim decided on issue #811: the markers are on the strip under the tracks, with
/// a color of their own, and with no click.
#[tokio::test]
async fn an_analyzer_marker_has_a_color_of_its_own_and_no_click() {
    let color = |selector: &str| {
        let rule = rule_body(selector);
        text_between(&rule, "background: ", ";")
    };
    assert_ne!(color("\n.analyzer-mark"), color("\n.timeline-mark"));
    // The rule of the color comes after the rule that it changes.
    // An idle period and a pause can start at one time. The marker takes the
    // bottom half of the strip, thus the mark of the filter shows above it.
    let top = |selector: &str| text_between(&rule_body(selector), "top: ", ";");
    assert_eq!(top("\n.timeline-mark"), "0");
    assert_eq!(top("\n.analyzer-mark"), "50%");
    let selectors = style_selectors();
    let place = |selector: &str| {
        let ends_with = |rule: &&str| rule.ends_with(selector);
        selectors.iter().position(ends_with).expect(selector)
    };
    assert!(place(".timeline-mark") < place(".analyzer-mark"));

    let mut document = Analyzers::open(&home()).await;
    document.apply([Edit::AddAnalyzer {
        analyzer: find_pauses(),
    }]);
    let listeners =
        |document: &Analyzers| -> usize { document.window.listeners.values().map(Vec::len).sum() };
    let before = listeners(&document);
    document.run_ends().await;
    assert_eq!(strip_of(&document.page()).len(), 2);
    assert_eq!(listeners(&document), before, "a marker has no listener");
}
