//! The conformance test of the plugins. It builds the example plugins and one
//! plugin that tries to leave the sandbox, and it runs them.

use std::fs;
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use nle_plugins::{LogSource, CALL_LOG_BYTES, FIXED_TIME};

use super::fixtures::{
    build, components, host, install, install_conformance_analyzer_in, install_conformance_as,
    ANALYZER, CONFORMANCE, EVENT_FORM, IN_PLACE_FORM, RENDERER, SPAN_FORM,
};
use super::*;
use crate::error::NleError;
#[cfg(unix)]
use crate::export::video::tests::{frames_with, pixel, FRAME_HEIGHT, FRAME_WIDTH};
use crate::filters::time_dilation;
use crate::pipeline::{FilterRegistry, TerminalSize};
#[cfg(unix)]
use crate::renderers::PreparedRenderers;
use crate::renderers::RendererRegistry;
use crate::types::{
    AppliedFilter, AppliedRenderer, ChapterId, ChapterMarker, EditProject, FilterKind,
    FilterOptions, FilterRegion, Recording, Seconds,
};

/// The kind of the plugin under test in a registry.
const PLUGIN_KIND: &str = "plugin:under-test";

/// The time that a call with a wait of one hour can take.
const WAIT_LIMIT: Duration = Duration::from_secs(60);

fn load_with(package: &str, limits: Limits) -> LoadedPlugin {
    let folder = install(package);
    load(host(), folder.path(), limits).unwrap_or_else(|error| panic!("{error}"))
}

/// The filter of `plugin`.
fn filter_of(plugin: &LoadedPlugin) -> &PluginFilter {
    match &plugin.work {
        PluginWork::Filter(filter) => filter,
        _ => panic!("the plugin is no filter"),
    }
}

/// The filter of an example, in a registry.
fn registry(package: &str) -> FilterRegistry {
    let mut registry = FilterRegistry::new();
    let plugin = load_with(package, Limits::default());
    filter_of(&plugin).register(&mut registry, FilterKind::new(PLUGIN_KIND));
    registry
}

fn event(time: f64, event_type: EventType, data: &str) -> Event {
    Event {
        time,
        event_type,
        data: data.to_owned(),
    }
}

/// Five events over 10 seconds, with text that is not ASCII.
fn events() -> Vec<Event> {
    vec![
        event(0.0, EventType::Output, "$ "),
        event(1.25, EventType::Input, "日本語\r"),
        event(3.1, EventType::Output, "caf\u{e9} \u{1f389}\r\n"),
        event(7.7, EventType::Output, ""),
        event(10.0, EventType::Input, "\u{1b}[A"),
    ]
}

fn range(start: f64, end: f64) -> FilterRegion {
    FilterRegion::Range {
        start: Seconds::new(start).expect("the start is valid"),
        end: Seconds::new(end).expect("the end is valid"),
    }
}

fn applied(kind: &str, region: FilterRegion, options: FilterOptions) -> AppliedFilter {
    AppliedFilter {
        kind: FilterKind::new(kind),
        region,
        options,
    }
}

fn plugin_on(region: FilterRegion) -> AppliedFilter {
    applied(PLUGIN_KIND, region, FilterOptions::new())
}

/// The region of the probes: two of the [`events`]. The pipeline gives no knots
/// to a filter, but this region has them, thus the probe `echo` answers knots
/// inside its region.
fn region() -> Span {
    let knots = [(0.0, 0.0), (1.0, 1.0), (1.0, 3.0), (5.0, 7.0)];
    Span {
        events: events()[1..3].to_vec(),
        length: 5.0,
        marks: vec![Mark {
            time: 2.0,
            label: "a mark \u{1f389}".to_owned(),
        }],
        knots: knots
            .into_iter()
            .map(|(before, after)| Knot { before, after })
            .collect(),
    }
}

/// Runs a probe of the conformance plugin over [`region`]. The answer is the
/// span or the error, and the plugin with its log.
fn probe_with(name: &str, argument: &str, limits: Limits) -> (Result<Span, String>, LoadedPlugin) {
    let plugin = load_with(CONFORMANCE, limits);
    let PluginFilter::Span(filter) = filter_of(&plugin) else {
        panic!("the conformance plugin has the span form");
    };
    let events = events();
    let context = SpanContext {
        before: &events[..1],
        after: &events[3..],
        size: TerminalSize {
            width: 132,
            height: 43,
        },
        screen_rewritten: true,
    };
    let options = FilterOptions::new()
        .with("probe", name)
        .with("argument", argument);
    let answer = filter(region(), context, &options);
    (answer, plugin)
}

fn probe(name: &str, argument: &str) -> Result<Span, String> {
    probe_with(name, argument, Limits::default()).0
}

/// The lines that a probe answers.
fn probe_lines(name: &str, argument: &str) -> Vec<String> {
    let span = probe(name, argument).unwrap_or_else(|error| panic!("{error}"));
    span.events.into_iter().map(|event| event.data).collect()
}

/// The error of a probe that must fail.
fn probe_error(name: &str, limits: Limits) -> String {
    let error = probe_with(name, "", limits).0.expect_err("the probe fails");
    assert!(
        error.starts_with("the plugin `conformance` 0.1.0 "),
        "{error}"
    );
    error
}

/// Runs `work` on a thread, and fails when it takes [`WAIT_LIMIT`]. A wait on
/// the real clock thus fails the test, and does not stop it for an hour. The
/// build of the plugins comes first, because the limit is not for the build.
fn without_a_wait<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    components();
    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(work()));
    receive
        .recv_timeout(WAIT_LIMIT)
        .expect("the call answers before the limit")
}

/// `cargo build --workspace` builds the example plugins for this machine too. A
/// linker on Linux refuses the names of the exports of a component.
#[test]
fn the_plugins_link_for_this_machine() {
    build(&[]);
}

/// The plugin and the native filter render one project to the same recording,
/// marks, and time map. A mark of an earlier filter is inside the region.
#[test]
fn the_example_span_filter_agrees_with_the_native_time_dilation() {
    let mut registry = registry(SPAN_FORM);
    time_dilation::register(&mut registry);
    registry.register_span(FilterKind::new("mark"), |mut span, _, _| {
        span.marks.push(Mark {
            time: 4.3,
            label: "a mark".to_owned(),
        });
        Ok(span)
    });
    let recording = Recording {
        duration: 10.0,
        events: events(),
        ..Recording::test_fixture()
    };
    let project = EditProject::from_recording(Arc::new(recording)).expect("a valid recording");
    for (region, speed) in [
        (FilterRegion::All, 3.0),
        (range(1.0, 8.0), 0.7),
        (range(8.0, 9.0), 1.7),
    ] {
        let render = |kind: &str| {
            let mut project = project.clone();
            let options = FilterOptions::new().with("speed", speed);
            project.filters = vec![
                applied("mark", FilterRegion::All, FilterOptions::new()),
                applied(kind, region.clone(), options),
            ];
            registry
                .render_with_marks(&project)
                .unwrap_or_else(|error| panic!("{error}"))
        };
        let native = render(time_dilation::KIND);
        assert_eq!(native.marks.len(), 1);
        assert_eq!(render(PLUGIN_KIND), native);
    }
}

#[test]
fn the_example_in_place_filter_gets_the_region_from_the_pipeline() {
    let registry = registry(IN_PLACE_FORM);
    let run = |region| {
        registry
            .run(events(), &[plugin_on(region)])
            .unwrap_or_else(|error| panic!("{error}"))
    };
    let mut expected = events();
    expected.insert(3, event(5.0, EventType::Output, "\u{1b}[0m"));
    assert_eq!(run(range(1.0, 5.0)), expected);
    // Nothing comes after the region `All`, thus it is open.
    assert_eq!(run(FilterRegion::All), events());
}

#[test]
fn the_example_event_filter_moves_each_event_to_the_grid() {
    let registry = registry(EVENT_FORM);
    let filter = applied(
        PLUGIN_KIND,
        FilterRegion::All,
        FilterOptions::new().with("seconds", 0.5),
    );
    let run = registry
        .run(events(), &[filter])
        .unwrap_or_else(|error| panic!("{error}"));
    let times: Vec<f64> = run.iter().map(|event| event.time).collect();
    assert_eq!(times, [0.0, 1.5, 3.0, 7.5, 10.0]);
}

/// The filter keeps the number of the events. Thus the pipeline moves a chapter
/// with its event, also when the last event of the region is an Enter key.
#[test]
fn the_example_event_filter_keeps_a_chapter_at_its_event() {
    let registry = registry(EVENT_FORM);
    let recording = Recording {
        duration: 10.0,
        events: vec![
            event(0.0, EventType::Output, "$ "),
            event(1.2, EventType::Input, "ls"),
            event(3.1, EventType::Output, "ls"),
            event(6.0, EventType::Input, "\r"),
            event(10.0, EventType::Output, "\r\n"),
        ],
        ..Recording::test_fixture()
    };
    let mut project = EditProject::from_recording(Arc::new(recording)).expect("a valid recording");
    project.chapters.push(ChapterMarker {
        id: ChapterId(1),
        time: Seconds::new(3.1).expect("the time is valid"),
        label: "the listing".to_owned(),
    });
    project.filters = vec![applied(
        PLUGIN_KIND,
        range(0.0, 8.0),
        FilterOptions::new().with("seconds", 0.5),
    )];
    let rendered = registry
        .render(&project)
        .unwrap_or_else(|error| panic!("{error}"));
    let chapters: Vec<f64> = rendered
        .chapters
        .iter()
        .map(|chapter| chapter.time)
        .collect();
    assert_eq!(chapters, [3.0]);
    let times: Vec<f64> = rendered.events.iter().map(|event| event.time).collect();
    assert_eq!(times, [0.0, 1.0, 3.0, 6.0, 10.0]);
}

/// The analyzer of `plugin`.
fn analyzer_of(plugin: &LoadedPlugin) -> &AnalyzerFn {
    match &plugin.work {
        PluginWork::Analyzer(analyzer) => analyzer.as_ref(),
        _ => panic!("the plugin is no analyzer"),
    }
}

/// The events have the times 0, 1.25, 3.1, 7.7, and 10, thus three of the four
/// gaps are 1.9 s or more.
#[test]
fn the_example_analyzer_marks_each_pause() {
    let plugin = load_with(ANALYZER, Limits::default());
    let analyze = |options| {
        analyzer_of(&plugin)(&events(), &options).unwrap_or_else(|error| panic!("{error}"))
    };
    let marker = |time, label: &str| Mark {
        time,
        label: label.to_owned(),
    };
    let expected = |marks, count, longest| Analysis {
        marks,
        metrics: vec![
            Metric {
                name: "Pauses".to_owned(),
                value: count,
                unit: None,
            },
            Metric {
                name: "Longest pause".to_owned(),
                value: longest,
                unit: Some("s".to_owned()),
            },
        ],
    };
    let long = marker(3.1, "pause of 4.6 s");
    let short = marker(7.7, "pause of 2.3 s");

    // The default is 2 s.
    assert_eq!(
        analyze(FilterOptions::new()),
        expected(vec![long.clone(), short], 2.0, 7.7 - 3.1)
    );
    assert_eq!(
        analyze(FilterOptions::new().with("seconds", 4)),
        expected(vec![long], 1.0, 7.7 - 3.1)
    );
}

/// The answer of the conformance plugin as an analyzer of [`events`].
fn analyzer_probe(name: &str, argument: &str, limits: Limits) -> Result<Analysis, String> {
    let folder = tempfile::tempdir().expect("a temporary folder");
    install_conformance_analyzer_in(folder.path());
    let plugin = load(host(), folder.path(), limits).unwrap_or_else(|error| panic!("{error}"));
    let options = FilterOptions::new()
        .with("probe", name)
        .with("argument", argument);
    analyzer_of(&plugin)(&events(), &options)
}

/// The analyzer gets each event, and the editor gets each marker and each metric.
#[test]
fn the_events_and_the_analysis_cross_the_boundary() {
    let marks = events()
        .into_iter()
        .map(|event| Mark {
            time: event.time,
            label: event.data,
        })
        .collect();
    let metrics = vec![Metric {
        name: "events".to_owned(),
        value: 5.0,
        unit: Some("日本語 🎉".to_owned()),
    }];
    assert_eq!(
        analyzer_probe("echo", "日本語 🎉", Limits::default()),
        Ok(Analysis { marks, metrics })
    );
}

/// A trap, an `err` answer, and each limit give one text with the plugin, the
/// cause, and a next step that applies to an analyzer.
#[test]
fn each_failure_of_an_analyzer_names_the_plugin_and_its_cause() {
    let limits = Limits {
        memory_bytes: 64 << 20,
        deadline: Duration::from_secs(60),
        ..Limits::default()
    };
    let short = Limits {
        deadline: Duration::from_millis(200),
        ..Limits::default()
    };
    components();
    for (probe, limits, cause) in [
        ("error", limits, "answered an error: no 日本語"),
        ("trap", limits, "trapped"),
        ("exit", limits, "called `exit`"),
        ("loop", limits, "units of fuel"),
        ("memory", limits, "bytes of memory"),
        ("host-time", short, "did not end in 0.2 s"),
    ] {
        let error = without_a_wait(move || analyzer_probe(probe, "no 日本語", limits))
            .expect_err("the analyzer fails");
        assert!(
            error.starts_with("the plugin `conformance` 0.1.0 "),
            "{probe}: {error}"
        );
        assert!(error.contains(cause), "{probe}: {error}");
        assert!(!error.contains("range"), "{probe}: {error}");
    }
}

/// The registry of the renderer in `folder`, under [`PLUGIN_KIND`], and the
/// plugin with its log.
fn renderers_in(folder: &Path, limits: Limits) -> (RendererRegistry, LoadedPlugin) {
    let plugin = load(host(), folder, limits).unwrap_or_else(|error| panic!("{error}"));
    let PluginWork::Renderer(renderer) = &plugin.work else {
        panic!("the plugin is no renderer");
    };
    let mut registry = RendererRegistry::new();
    registry.register(FilterKind::new(PLUGIN_KIND), Arc::clone(renderer));
    (registry, plugin)
}

/// The frames of an export that the plugin drew on with `options`.
#[cfg(unix)]
fn drawn(registry: &RendererRegistry, options: FilterOptions) -> Result<Vec<Vec<u8>>, NleError> {
    let renderers = registry.prepare(&[AppliedRenderer {
        kind: FilterKind::new(PLUGIN_KIND),
        options,
    }])?;
    frames_with(renderers)
}

/// The frames of an export with a probe of the conformance plugin as a renderer,
/// and the plugin with its log.
#[cfg(unix)]
fn renderer_probe(
    name: &str,
    argument: &str,
    limits: Limits,
) -> (Result<Vec<Vec<u8>>, NleError>, LoadedPlugin) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    install_conformance_as("renderer", folder.path());
    let (registry, plugin) = renderers_in(folder.path(), limits);
    let options = FilterOptions::new()
        .with("probe", name)
        .with("argument", argument);
    (drawn(&registry, options), plugin)
}

/// The frames of the same export with no renderer.
#[cfg(unix)]
fn plain_frames() -> Vec<Vec<u8>> {
    frames_with(PreparedRenderers::default()).expect("the export completes")
}

/// The bar has the height of 1.5 cells of 53 px, thus it starts at row 293 of the
/// 373 rows. With the opacity 1 and no caption, each pixel of it is black.
#[cfg(unix)]
#[test]
fn the_example_renderer_draws_its_bar_on_each_frame() {
    let folder = install(RENDERER);
    let (registry, _) = renderers_in(folder.path(), Limits::default());
    let black = FilterOptions::new().with("text", "").with("opacity", 1.0);
    let plain = plain_frames();

    let frames = drawn(&registry, black).expect("the export completes");

    let row_bytes = FRAME_WIDTH * 3;
    assert_eq!(frames.len(), plain.len());
    for (frame, plain) in frames.iter().zip(&plain) {
        let (above, bar) = frame.split_at(293 * row_bytes);
        assert!(above == &plain[..above.len()], "the bar starts too high");
        assert!(bar.iter().all(|byte| *byte == 0), "the bar has a gap");
    }

    let caption = drawn(&registry, FilterOptions::new().with("text", "é M"));
    let caption = caption.expect("the export completes");
    let has_white = |frame: &Vec<u8>| frame[293 * row_bytes..].contains(&255);
    assert!(caption.iter().all(has_white), "the caption is not there");
}

/// The frame is the only target of a renderer. A draw at each side of it, and far
/// from it, changes no byte of the video.
#[cfg(unix)]
#[test]
fn a_renderer_cannot_write_outside_the_frame() {
    let (frames, _) = renderer_probe("outside", "", Limits::default());
    let plain = plain_frames();
    assert!(
        frames.expect("the draws give no error") == plain,
        "a draw outside the frame changed a pixel"
    );

    // A box of 10 by 10 px around each corner gives the 5 by 5 px in the frame.
    let (frames, _) = renderer_probe("edges", "", Limits::default());
    for (frame, plain) in frames.expect("the export completes").iter().zip(&plain) {
        for y in 0..FRAME_HEIGHT {
            for x in 0..FRAME_WIDTH {
                let is_corner =
                    !(5..FRAME_WIDTH - 5).contains(&x) && !(5..FRAME_HEIGHT - 5).contains(&y);
                let expected = if is_corner {
                    [255, 0, 0]
                } else {
                    pixel(plain, x, y)
                };
                assert_eq!(pixel(frame, x, y), expected, "({x}, {y})");
            }
        }
    }
}

/// The plugin asks for the input of the last 0.3 s, and the recording has one
/// input event at 0.25 s.
#[cfg(unix)]
#[test]
fn the_screen_and_the_context_of_a_frame_cross_the_boundary() {
    let (frames, plugin) = renderer_probe("echo", "", Limits::default());
    assert!(
        frames.expect("the export completes") == plain_frames(),
        "a renderer that draws nothing changed the frame"
    );
    let lines: Vec<String> = plugin
        .log
        .lines()
        .into_iter()
        .filter(|line| line.source == LogSource::Info)
        .map(|line| line.text)
        .collect();
    assert_eq!(
        lines,
        [
            r#"0 s, 2 x 1, "a ", cursor Some((1, 0)), left 80, input []"#,
            r#"0.25 s, 2 x 1, "a ", cursor Some((1, 0)), left 80, input ["0.25 EventKind::Input é"]"#,
            r#"0.5 s, 2 x 1, "ab", cursor Some((1, 0)), left 80, input ["0.25 EventKind::Input é"]"#,
            r#"0.75 s, 2 x 1, "ab", cursor Some((1, 0)), left 80, input []"#,
        ]
    );
}

/// A draw that the host refuses, a trap, an `err` answer, and each limit stop the
/// export. The text names the renderer, the time, the plugin, and the cause.
#[cfg(unix)]
#[test]
fn each_failure_of_a_renderer_names_the_plugin_and_its_cause() {
    let limits = Limits {
        memory_bytes: 64 << 20,
        deadline: Duration::from_secs(60),
        ..Limits::default()
    };
    let short = Limits {
        deadline: Duration::from_millis(200),
        ..Limits::default()
    };
    components();
    for (probe, limits, cause) in [
        ("error", limits, "answered an error: no 日本語"),
        ("refused", limits, "answered an error: error: "),
        ("trap", limits, "trapped"),
        ("exit", limits, "called `exit`"),
        ("loop", limits, "units of fuel"),
        ("memory", limits, "bytes of memory"),
        ("host-time", short, "did not end in 0.2 s"),
    ] {
        let result = without_a_wait(move || renderer_probe(probe, "no 日本語", limits).0);
        let Err(NleError::RenderError(error)) = result else {
            panic!("{probe}: the export does not fail with a render error");
        };
        let start = format!(
            "renderer \"{PLUGIN_KIND}\" failed on the frame at 0.00 s: the plugin \
             `conformance` 0.1.0 "
        );
        assert!(error.starts_with(&start), "{probe}: {error}");
        assert!(error.contains(cause), "{probe}: {error}");
        assert!(!error.contains("range"), "{probe}: {error}");
    }
}

/// The host reads the options before the first frame, thus FFmpeg does not start.
#[test]
fn a_wrong_option_of_a_renderer_fails_before_the_first_frame() {
    let folder = install(RENDERER);
    let (registry, _) = renderers_in(folder.path(), Limits::default());

    let prepared = registry.prepare(&[AppliedRenderer {
        kind: FilterKind::new(PLUGIN_KIND),
        options: FilterOptions::new().with("opacity", 2),
    }]);

    let Err(NleError::RenderError(error)) = prepared else {
        panic!("the opacity 2 is above the largest value");
    };
    assert!(error.contains("`caption-bar` 0.1.0"), "{error}");
    assert!(error.contains("`opacity`"), "{error}");
}

#[test]
fn two_calls_with_the_same_input_give_the_same_answer() {
    for name in ["surroundings", "echo", "nan"] {
        let first = probe(name, "");
        assert!(first.is_ok(), "{first:?}");
        assert_eq!(first, probe(name, ""), "{name}");
    }
}

/// The plugin gets each field of the span, and the pipeline gets it back.
#[test]
fn a_span_crosses_the_boundary() {
    assert_eq!(probe("echo", ""), Ok(region()));
}

/// The plugin gets each field of the context in the place of that field.
#[test]
fn the_context_of_a_span_crosses_the_boundary() {
    let events_of = |name| probe(name, "").expect("the probe answers").events;
    assert_eq!(events_of("before"), events()[..1]);
    assert_eq!(events_of("after"), events()[3..]);
    assert_eq!(
        probe_lines("context", ""),
        ["width 132", "height 43", "screen rewritten true"]
    );
}

/// The file exists and the port has a listener, thus only the sandbox makes the
/// probes fail.
#[test]
fn a_plugin_reaches_no_file_and_no_network() {
    let file = tempfile::NamedTempFile::new().expect("a temporary file");
    fs::write(file.path(), "text").expect("the file takes the text");
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("the address of the port");
    let mut lines = probe_lines("file", &file.path().display().to_string());
    lines.extend(probe_lines("network", &address.to_string()));
    assert_eq!(lines.len(), 5);
    for line in lines {
        assert!(line.starts_with("error: "), "{line}");
    }
    let text = fs::read_to_string(file.path()).expect("the file is readable");
    assert_eq!(text, "text");
}

#[test]
fn a_plugin_sees_fixed_surroundings() {
    assert_eq!(
        probe_lines("surroundings", ""),
        [
            "arguments 0".to_owned(),
            "variables 0".to_owned(),
            "input done 0".to_owned(),
            format!("wall Ok({FIXED_TIME:?})"),
            format!("monotonic {}", FIXED_TIME.as_nanos()),
            "elapsed 0ns".to_owned(),
            "random 1020304050607".to_owned(),
            "insecure random 1020304050607".to_owned(),
            // The seed of the hash maps of the plugin.
            "insecure seed (696e5f7365656421, 6e6c655f706c7567)".to_owned(),
        ]
    );
}

#[test]
fn a_wait_of_one_hour_ends_at_once() {
    assert_eq!(without_a_wait(|| probe_lines("sleep", "")), ["slept"]);
    assert_eq!(without_a_wait(|| probe_lines("wait", "")), ["waited"]);
}

/// The editor runs the filters on a thread of a tokio runtime. The functions of
/// WASI that block panic on such a thread.
#[test]
fn a_plugin_runs_inside_a_tokio_runtime() {
    let lines = without_a_wait(|| {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        runtime.block_on(async { probe_lines("sleep", "") })
    });
    assert_eq!(lines, ["slept"]);
}

/// x86-64 and aarch64 give different bits for this NaN without the
/// canonicalization.
#[test]
fn a_nan_has_the_same_bits_on_each_machine() {
    assert_eq!(probe_lines("nan", ""), ["7ff8000000000000"]);
}

#[test]
fn an_error_of_the_plugin_fails_the_render() {
    let folder = install(CONFORMANCE);
    let plugin = load(host(), folder.path(), Limits::default()).expect("the plugin loads");
    let mut registry = FilterRegistry::new();
    filter_of(&plugin).register(&mut registry, FilterKind::new(PLUGIN_KIND));
    let run = |options| {
        let filter = applied(PLUGIN_KIND, FilterRegion::All, options);
        registry
            .run(events(), &[filter])
            .expect_err("the render fails")
            .to_string()
    };
    let error = run(FilterOptions::new()
        .with("probe", "error")
        .with("argument", "no 日本語"));
    assert!(error.contains(PLUGIN_KIND), "{error}");
    assert!(
        error.contains("the plugin `conformance` 0.1.0 answered an error: no 日本語"),
        "{error}"
    );
    let error = run(FilterOptions::new().with("prob", "echo"));
    assert!(error.contains("`prob`"), "{error}");
}

#[test]
fn a_trap_and_an_exit_name_their_cause() {
    let (answer, plugin) = probe_with("trap", "", Limits::default());
    let error = answer.expect_err("the probe fails");
    assert!(error.contains("trapped"), "{error}");
    // The message of the panic is in the log.
    let lines = plugin.log.lines();
    assert!(
        lines
            .iter()
            .any(|line| line.source == LogSource::Stderr && line.text == "the probe panics"),
        "{lines:?}"
    );
    let error = probe_error("exit", Limits::default());
    assert!(error.contains("called `exit`"), "{error}");
}

/// With the default limits, an endless loop uses its fuel long before the
/// deadline.
#[test]
fn an_endless_loop_fails_at_the_fuel_limit() {
    let limits = Limits::default();
    components();
    let start = Instant::now();
    let error = probe_error("loop", limits);
    assert!(error.contains("units of fuel"), "{error}");
    assert!(error.contains(&limits.fuel.to_string()), "{error}");
    assert!(
        start.elapsed() < limits.deadline / 4,
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_memory_bomb_fails_at_the_memory_limit() {
    let limits = Limits {
        memory_bytes: 64 << 20,
        ..Limits::default()
    };
    let error = probe_error("memory", limits);
    assert!(error.contains("bytes of memory"), "{error}");
    assert!(error.contains(&limits.memory_bytes.to_string()), "{error}");
}

/// The time goes into a function of the host, which uses no fuel.
#[test]
fn the_deadline_stops_a_call_that_uses_little_fuel() {
    let limits = Limits {
        deadline: Duration::from_millis(200),
        ..Limits::default()
    };
    let error = without_a_wait(move || probe_error("host-time", limits));
    assert!(error.contains("did not end in 0.2 s"), "{error}");
}

#[test]
fn a_write_past_the_bound_does_not_change_the_answer() {
    let (answer, plugin) = probe_with("write", "", Limits::default());
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(answer, probe("echo", ""));
    let lines = plugin.log.lines();
    let kept: usize = lines
        .iter()
        .filter(|line| line.source != LogSource::Host)
        .map(|line| line.text.len() + 1)
        .sum();
    assert_eq!(kept, CALL_LOG_BYTES);
    for source in [LogSource::Stdout, LogSource::Stderr, LogSource::Info] {
        assert!(lines.iter().any(|line| line.source == source), "{source:?}");
    }
    let note = lines.last().expect("the log has a note");
    assert_eq!(note.source, LogSource::Host);
    let dropped = 3 * 1024 * 1024 - CALL_LOG_BYTES;
    assert!(note.text.contains(&dropped.to_string()), "{}", note.text);
}

/// The median time of 11 runs of `work`.
fn median_time(work: impl Fn()) -> Duration {
    let mut times: Vec<Duration> = (0..11)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[times.len() / 2]
}

/// It prints the numbers of the section "The measurements of slice 2" of
/// `specs/2026-11-26-nle-plugin-architecture-design.md`. Run it with
/// `cargo test --release -p nle --lib measure_a_render -- --ignored --nocapture`.
#[test]
#[ignore = "it measures time and checks nothing"]
fn measure_a_render_of_100_000_events() {
    let mut registry = registry(CONFORMANCE);
    registry.register_span(FilterKind::new("native"), |span, _, _| Ok(span));
    let events: Vec<Event> = (0..100_000_u32)
        .map(|number| {
            let text = format!("line {number} of the output\r\n");
            event(f64::from(number) / 100.0, EventType::Output, &text)
        })
        .collect();
    let recording = Recording {
        duration: 1000.0,
        events,
        ..Recording::test_fixture()
    };
    let project = EditProject::from_recording(Arc::new(recording)).expect("a valid recording");
    let empty = EditProject::from_recording(Arc::new(Recording {
        events: Vec::new(),
        ..Recording::test_fixture()
    }))
    .expect("a valid recording");
    let render = |project: &EditProject, kind: &str| {
        let mut project = project.clone();
        project.filters = vec![applied(kind, FilterRegion::All, FilterOptions::new())];
        median_time(|| {
            registry
                .render(&project)
                .unwrap_or_else(|error| panic!("{error}"));
        })
    };
    println!("native, 100000 events: {:?}", render(&project, "native"));
    println!("plugin, 100000 events: {:?}", render(&project, PLUGIN_KIND));
    println!("plugin, no event: {:?}", render(&empty, PLUGIN_KIND));
}
