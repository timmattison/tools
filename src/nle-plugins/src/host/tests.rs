use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Map;
use tempfile::TempDir;
use wit_component::{ComponentEncoder, StringEncoding};
use wit_parser::{LiftLowerAbi, ManglingAndAbi, Resolve, WorldId};

use super::*;
use crate::abi::{Analysis, Event, EventKind, Mark, Metric};
use crate::{AnalyzerPlugin, CallError, CallFailure};

mod renderer;

/// The WIT package. The file with the `package` line is first.
const WIT: [&str; 8] = [
    include_str!("../../wit/types.wit"),
    include_str!("../../wit/log.wit"),
    include_str!("../../wit/filter.wit"),
    include_str!("../../wit/in-place-filter.wit"),
    include_str!("../../wit/span-filter.wit"),
    include_str!("../../wit/analyzer.wit"),
    include_str!("../../wit/canvas.wit"),
    include_str!("../../wit/renderer.wit"),
];

/// The WIT package of the first version of the plugin API.
const FIRST_WIT: &str = include_str!("nle-plugin-0.1.0.wit");

/// The WIT package of each older version of the plugin API, with the types of
/// the plugins that the version has.
const OLDER_WIT: [(&str, &[&str]); 2] = [
    (FIRST_WIT, &["filter", "in-place-filter", "span-filter"]),
    (
        include_str!("nle-plugin-0.1.1.wit"),
        &["filter", "in-place-filter", "span-filter", "analyzer"],
    ),
];

/// The version of `FIRST_WIT`.
const FIRST_VERSION: Version = Version::new(0, 1, 0);

/// The limits of the tests: 1 MiB of memory.
const LIMITS: Limits = Limits {
    memory_bytes: 1 << 20,
    fuel: 1_000_000,
    deadline: Duration::from_secs(60),
};

/// A plugin folder with a component that a test makes.
struct Fixture {
    folder: TempDir,
}

impl Fixture {
    /// A plugin of `plugin_type` with the file `component`.
    fn new(plugin_type: &str, component: &[u8]) -> Self {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let manifest = serde_json::json!({
            "name": "fixture",
            "version": "1.2.3",
            "type": plugin_type,
            "description": "A plugin of a test",
            "entry": "plugin.wasm",
        });
        fs::write(folder.path().join("plugin.json"), manifest.to_string()).expect("the manifest");
        fs::write(folder.path().join("plugin.wasm"), component).expect("the component");
        Self { folder }
    }

    fn load(&self, limits: Limits) -> Result<Plugin, LoadError> {
        Host::new(None)
            .expect("the host starts")
            .load(self.folder.path(), limits)
    }

    /// The text of the load error.
    fn load_error(&self) -> String {
        match self.load(LIMITS) {
            Ok(_) => panic!("the plugin loaded"),
            Err(error) => error.to_string(),
        }
    }
}

/// The text of a core module that exports `apply` of the interface `filter`.
/// `items` is more items of the module, and `body` is the body of `apply`. The
/// body `i32.const 0` answers no event, because the memory holds only zeros.
fn filter_module(items: &str, body: &str) -> String {
    module_of("filter", "apply", &API_VERSION, items, body)
}

/// The text of a core module that exports `function` of the interface
/// `interface` in `version`. The function takes a list of events and a list of
/// options, and it answers the address of a result.
fn module_of(
    interface: &str,
    function: &str,
    version: &Version,
    items: &str,
    body: &str,
) -> String {
    format!(
        r#"(module
            (memory (export "memory") 1)
            (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 1024)
            {items}
            (func (export "nle:plugin/{interface}@{version}#{function}")
                (param $events i32) (param $event_count i32) (param i32 i32) (result i32)
                {body}))"#
    )
}

/// The WIT package of the world `world` in `wit`.
fn world_of(wit: &str, world: &str) -> (Resolve, WorldId) {
    let mut resolve = Resolve::default();
    let package = resolve
        .push_str("nle-plugin.wit", wit)
        .expect("the WIT package is valid");
    let world = resolve
        .select_world(&[package], Some(world))
        .expect("the package has the world");
    (resolve, world)
}

/// The component of `world` in the WIT package `wit`, from a core module.
fn component(wit: &str, world: &str, module: &str) -> Vec<u8> {
    let (resolve, world) = world_of(wit, world);
    let module = wat::parse_str(module).expect("the core module is valid");
    encoded(&resolve, world, module)
}

/// The component of `world` from the bytes of the core module `module`.
fn encoded(resolve: &Resolve, world: WorldId, mut module: Vec<u8>) -> Vec<u8> {
    wit_component::embed_component_metadata(&mut module, resolve, world, StringEncoding::UTF8)
        .expect("the module takes the metadata");
    ComponentEncoder::default()
        .module(&module)
        .and_then(|mut encoder| encoder.encode())
        .expect("the module agrees with the world")
}

/// A filter plugin from the text of a core module.
fn filter(module: &str) -> Fixture {
    Fixture::new("filter", &component(&WIT.concat(), "filter-plugin", module))
}

/// The failure of a call of the filter in `fixture`.
fn call_failure(fixture: &Fixture, limits: Limits) -> CallFailure {
    let plugin = fixture.load(limits).expect("the plugin loads");
    let Plugin::Filter(filter) = plugin else {
        panic!("the plugin has another form");
    };
    match filter.apply(&[], &Map::new()) {
        Err(CallError::Call { failure, .. }) => failure,
        other => panic!("the call did not fail: {other:?}"),
    }
}

#[test]
fn a_filter_plugin_loads_and_answers() {
    let plugin = filter(&filter_module("", "i32.const 0"))
        .load(LIMITS)
        .expect("the plugin loads");
    assert_eq!(plugin.manifest().name().as_str(), "fixture");
    let Plugin::Filter(filter) = plugin else {
        panic!("the plugin has another form");
    };
    let answer = filter
        .apply(&[], &Map::new())
        .expect("the plugin gives an answer");
    assert_eq!(answer, []);
}

#[test]
fn a_component_of_another_form_does_not_load() {
    let component = component(
        &WIT.concat(),
        "filter-plugin",
        &filter_module("", "i32.const 0"),
    );
    let error = Fixture::new("span-filter", &component).load_error();
    assert!(error.contains("`fixture` 1.2.3"), "{error}");
    assert!(error.contains("`nle:plugin/span-filter`"), "{error}");
}

/// A user does not build an old plugin again. Its export and its import name the
/// first version, and the host of a newer patch gives both.
#[test]
fn a_filter_of_the_first_api_version_loads_and_answers() {
    // It writes "old" to the log, and it answers no event.
    let module = module_of(
        "filter",
        "apply",
        &FIRST_VERSION,
        r#"(data (i32.const 4096) "old")"#,
        "(call $write (i32.const 1) (i32.const 4096) (i32.const 3)) i32.const 0",
    )
    .replace(
        "(module",
        r#"(module (import "nle:plugin/log@0.1.0" "write" (func $write (param i32 i32 i32)))"#,
    );
    let plugin = Fixture::new("filter", &component(FIRST_WIT, "filter-plugin", &module))
        .load(LIMITS)
        .expect("the plugin loads");
    let log = plugin.log().clone();
    let Plugin::Filter(filter) = plugin else {
        panic!("the plugin has another form");
    };

    let answer = filter
        .apply(&[], &Map::new())
        .expect("the plugin gives an answer");

    assert_eq!(answer, []);
    let lines: Vec<String> = log.lines().into_iter().map(|line| line.text).collect();
    assert_eq!(lines, ["old"]);
}

/// The component of a plugin of `plugin_type` for the WIT package `wit`. Its
/// functions trap.
fn dummy(wit: &str, plugin_type: &str) -> Vec<u8> {
    let (resolve, world) = world_of(wit, &format!("{plugin_type}-plugin"));
    let abi = ManglingAndAbi::Legacy(LiftLowerAbi::Sync);
    let module = wit_component::dummy_module(&resolve, world, abi);
    encoded(&resolve, world, module)
}

#[test]
fn a_plugin_of_each_older_api_version_loads_in_each_form() {
    for (patch, (wit, plugin_types)) in OLDER_WIT.into_iter().enumerate() {
        let version = format!("0.1.{patch}");
        assert!(wit.contains(&format!("package nle:plugin@{version};")));
        for plugin_type in plugin_types {
            let component = dummy(wit, plugin_type);
            if let Err(error) = Fixture::new(plugin_type, &component).load(LIMITS) {
                panic!("{plugin_type} {version}: {error}");
            }
        }
    }
    // Each patch version before the version of the host has its package here.
    assert_eq!(API_VERSION.patch, OLDER_WIT.len() as u64);
}

/// The host knows 0.1.2 and the earlier versions with the same minor number. A
/// newer patch can have functions that this host does not give. By the rule of
/// cargo, 0.0.9 is not compatible with 0.1.2.
#[test]
fn a_component_of_an_unknown_api_version_does_not_load() {
    assert_eq!(API_VERSION, Version::new(0, 1, 2));
    let known = format!("@{API_VERSION}");
    for version in ["0.0.9", "0.2.0", "0.1.3", "1.0.0"] {
        let edit = |text: &str| text.replace(&known, &format!("@{version}"));
        let component = component(
            &edit(&WIT.concat()),
            "filter-plugin",
            &edit(&filter_module("", "i32.const 0")),
        );
        let error = Fixture::new("filter", &component).load_error();
        assert!(error.contains(version), "{error}");
        assert!(error.contains("knows version 0.1.2"), "{error}");
    }
}

/// The version constant and the WIT files name one version.
#[test]
fn the_api_version_is_the_version_of_the_wit_package() {
    assert!(WIT[0].contains(&format!("package nle:plugin@{API_VERSION};")));
}

/// The name of the interface is correct, and the type of its function is not.
/// This plugin must not load and then fail at its first call.
#[test]
fn a_function_with_other_types_does_not_load() {
    let wit = WIT.concat().replace(
        "apply: func(events: list<event>, options: list<option-entry>)",
        "apply: func(events: list<event>, options: list<string>)",
    );
    let component = component(&wit, "filter-plugin", &filter_module("", "i32.const 0"));
    let error = Fixture::new("filter", &component).load_error();
    assert!(error.contains("does not agree with the WIT"), "{error}");
}

#[test]
fn a_file_that_is_no_component_does_not_load() {
    let module = wat::parse_str("(module)").expect("the module is valid");
    for bytes in [&b"no wasm"[..], &module] {
        let error = Fixture::new("filter", bytes).load_error();
        assert!(error.contains("is not a usable WASM component"), "{error}");
        assert!(error.contains("plugin.wasm"), "{error}");
    }
}

#[test]
fn a_component_with_an_unknown_import_does_not_load() {
    let wit = WIT.concat().replace(
        "world filter-plugin {",
        "world filter-plugin {\n    import launch: func();",
    );
    let module = filter_module("", "i32.const 0").replace(
        "(module",
        r#"(module (import "$root" "launch" (func $launch))"#,
    );
    let error = Fixture::new("filter", &component(&wit, "filter-plugin", &module)).load_error();
    assert!(error.contains("launch"), "{error}");
}

/// A plugin can import the log, thus the error must name the function whose type
/// differs.
#[test]
fn a_component_with_another_type_of_the_log_does_not_load() {
    let wit = WIT.concat().replace(
        "write: func(level: level, message: string)",
        "write: func(message: string)",
    );
    let module = filter_module("", "i32.const 0").replace(
        "(module",
        &format!(
            r#"(module (import "nle:plugin/log@{API_VERSION}" "write" (func $write (param i32 i32)))"#
        ),
    );
    let error = Fixture::new("filter", &component(&wit, "filter-plugin", &module)).load_error();
    assert!(error.contains("`write` has the wrong type"), "{error}");
    assert!(
        error.contains(&format!("the WIT files of version {API_VERSION}")),
        "{error}"
    );
}

/// An analyzer plugin whose function has the body `body`. `items` is more items
/// of its module.
fn analyzer(items: &str, body: &str) -> Fixture {
    let module = module_of("analyzer", "analyze", &API_VERSION, items, body);
    Fixture::new(
        "analyzer",
        &component(&WIT.concat(), "analyzer-plugin", &module),
    )
}

/// The analyzer in `fixture`.
fn loaded_analyzer(fixture: &Fixture) -> AnalyzerPlugin {
    match fixture.load(LIMITS) {
        Ok(Plugin::Analyzer(analyzer)) => analyzer,
        Ok(_) => panic!("the plugin has another type"),
        Err(error) => panic!("the plugin does not load: {error}"),
    }
}

/// The module keeps its answer in its memory: the result at 64, one mark at
/// 128, two metrics at 256, and the texts at 512. The value of the first metric
/// is the count of the events that the call got.
#[test]
fn an_analyzer_plugin_loads_and_answers() {
    let fixture = analyzer(
        r#"(data (i32.const 64) (i32 0 128 1 256 2))
        (data (i32.const 128) (f64 1.5) (i32 512 9))
        (data (i32.const 256) (i32 528 6) (f64 0) (i32 0 0 0 0))
        (data (i32.const 288) (i32 536 5) (f64 2.25) (i32 1 544 1 0))
        (data (i32.const 512) "日本語")
        (data (i32.const 528) "Events")
        (data (i32.const 536) "Pause")
        (data (i32.const 544) "s")"#,
        "(f64.store (i32.const 264) (f64.convert_i32_u (local.get $event_count)))
        i32.const 64",
    );
    let event = Event {
        time: 0.5,
        kind: EventKind::Output,
        data: "🎉".to_owned(),
    };

    let analysis = loaded_analyzer(&fixture)
        .analyze(&[event.clone(), event], &Map::new())
        .expect("the plugin gives an answer");

    assert_eq!(
        analysis,
        Analysis {
            marks: vec![Mark {
                time: 1.5,
                label: "日本語".to_owned(),
            }],
            metrics: vec![
                Metric {
                    name: "Events".to_owned(),
                    value: 2.0,
                    unit: None,
                },
                Metric {
                    name: "Pause".to_owned(),
                    value: 2.25,
                    unit: Some("s".to_owned()),
                },
            ],
        }
    );
}

/// The call names the type of the plugin, thus the error of an analyzer gives no
/// range as its step.
#[test]
fn a_failed_call_of_an_analyzer_names_the_plugin_and_no_range() {
    let error = loaded_analyzer(&analyzer("", "(loop $loop (br $loop)) unreachable"))
        .analyze(&[], &Map::new())
        .expect_err("the call fails")
        .to_string();

    assert!(
        error.starts_with("the plugin `fixture` 1.2.3 used all of the"),
        "{error}"
    );
    assert!(error.contains("Increase this limit"), "{error}");
}

/// Two runs of these instructions can give different results.
#[test]
fn the_threads_and_the_relaxed_simd_proposals_are_off() {
    for items in [
        "(memory $shared 1 1 shared)",
        "(func (param v128 v128) (result v128)
            (i8x16.relaxed_swizzle (local.get 0) (local.get 1)))",
    ] {
        let error = filter(&filter_module(items, "i32.const 0")).load_error();
        assert!(error.contains("is not a usable WASM component"), "{error}");
    }
}

#[test]
fn a_component_that_traps_at_its_start_does_not_load() {
    let error = filter(&filter_module(
        "(func $start unreachable) (start $start)",
        "i32.const 0",
    ))
    .load_error();
    assert!(error.contains("does not start"), "{error}");
    assert!(error.contains("trapped"), "{error}");
}

/// A filter plugin whose start code writes `message` to the `log` import with
/// the level `error`, and then traps.
fn filter_that_logs_and_traps_at_its_start(message: &str) -> Fixture {
    // Each byte is an escape, thus no byte of the message ends the WAT string.
    let data: String = message
        .bytes()
        .map(|byte| format!("\\{byte:02x}"))
        .collect();
    let length = message.len();
    // `_initialize`, and not `start`: an import is not ready in a start
    // function.
    let items = format!(
        r#"(data (i32.const 4096) "{data}")
        (func (export "_initialize")
            (call $write (i32.const 3) (i32.const 4096) (i32.const {length}))
            unreachable)"#
    );
    filter(&filter_module(&items, "i32.const 0").replace(
        "(module",
        &format!(
            r#"(module
            (import "nle:plugin/log@{API_VERSION}" "write" (func $write (param i32 i32 i32)))"#
        ),
    ))
}

#[test]
fn the_load_error_holds_each_line_of_the_start_code() {
    let fixture = filter_that_logs_and_traps_at_its_start("1\n2\n3\n4\n5\n6\n7");
    let Err(LoadError::Plugin { problem, .. }) = fixture.load(LIMITS) else {
        panic!("the load did not fail at the component");
    };
    let LoadProblem::Start { log, .. } = *problem else {
        panic!("the component failed for another cause: {problem}");
    };
    let lines: Vec<&str> = log.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(lines, ["1", "2", "3", "4", "5", "6", "7"]);
}

/// The log is the only place that has the message of a panic.
#[test]
fn the_load_error_shows_what_the_start_code_wrote() {
    let message = "line 1\nline 2\nline 3\nline 4\nline 5\nline 6\nline 7 \u{1b}[31m";
    let error = filter_that_logs_and_traps_at_its_start(message).load_error();
    assert!(error.contains("trapped"), "{error}");
    assert!(error.contains("line 3"), "{error}");
    assert!(error.contains("line 7"), "{error}");
    assert!(!error.contains("line 2"), "{error}");
    assert!(!error.contains('\u{1b}'), "{error:?}");
    assert!(
        error.ends_with(" Tell the author of the plugin."),
        "{error}"
    );
}

#[test]
fn the_load_error_cuts_a_long_log_line_between_characters() {
    let error = filter_that_logs_and_traps_at_its_start(&"日".repeat(201)).load_error();
    let shown = format!(
        " The last lines of its log are: `{}…`. Tell the author of the plugin.",
        "日".repeat(200)
    );
    assert!(error.ends_with(&shown), "{error}");
}

/// No range exists at the load, thus a shorter range is not a step for the user.
#[test]
fn a_load_error_gives_a_step_that_applies_at_the_load() {
    for module in [
        filter_module("(memory $a 8) (memory $b 8)", "i32.const 0"),
        filter_module(
            "(func $start (loop $loop (br $loop))) (start $start)",
            "i32.const 0",
        ),
    ] {
        let error = filter(&module).load_error();
        assert!(!error.contains("range"), "{error}");
        assert!(
            error.ends_with(" Tell the author of the plugin."),
            "{error}"
        );
    }
}

#[test]
fn a_call_error_gives_a_step_that_applies_to_a_call() {
    let plugin = filter(&filter_module("", "(loop $loop (br $loop)) unreachable"))
        .load(LIMITS)
        .expect("the plugin loads");
    let Plugin::Filter(filter) = plugin else {
        panic!("the plugin has another form");
    };
    let error = filter
        .apply(&[], &Map::new())
        .expect_err("the call fails")
        .to_string();
    assert!(
        error.starts_with("the plugin `fixture` 1.2.3 used all of the"),
        "{error}"
    );
    assert!(error.contains("Apply it to a shorter range"), "{error}");
}

/// Each memory is below the limit, and their sum is not.
#[test]
fn the_memory_limit_is_over_all_memories() {
    let module = filter_module("(memory $a 8) (memory $b 8)", "i32.const 0");
    let error = filter(&module).load_error();
    assert!(error.contains("bytes of memory"), "{error}");
    let limits = Limits {
        memory_bytes: 2 << 20,
        ..LIMITS
    };
    assert!(filter(&module).load(limits).is_ok());
}

#[test]
fn the_memory_limit_is_over_the_tables() {
    let fixture = filter(&filter_module(
        "(table $table 0 funcref)",
        "(drop (table.grow $table (ref.null func) (i32.const 200000))) i32.const 0",
    ));
    let failure = call_failure(&fixture, LIMITS);
    assert!(
        matches!(failure, CallFailure::Memory { limit, .. } if limit == LIMITS.memory_bytes),
        "{failure}"
    );
}

/// The runtime refuses a growth past the maximum that the component declares,
/// and the plugin continues. That growth takes nothing from the memory limit.
#[test]
fn a_growth_past_a_declared_maximum_takes_no_memory() {
    for (items, grow) in [
        ("(memory $small 1 1)", "(memory.grow $small (i32.const 10))"),
        (
            "(table $small 1 1 funcref)",
            "(table.grow $small (ref.null func) (i32.const 80000))",
        ),
    ] {
        let fixture = filter(&filter_module(
            items,
            &format!(
                "(local $count i32)
                (loop $again
                    (if (i32.ne {grow} (i32.const -1)) (then unreachable))
                    (local.set $count (i32.add (local.get $count) (i32.const 1)))
                    (br_if $again (i32.lt_u (local.get $count) (i32.const 3))))
                i32.const 0"
            ),
        ));
        let Ok(Plugin::Filter(filter)) = fixture.load(LIMITS) else {
            panic!("the plugin does not load");
        };
        let answer = filter.apply(&[], &Map::new());
        assert!(
            matches!(&answer, Ok(events) if events.is_empty()),
            "{answer:?}"
        );
    }
}

/// 100 events share one text of 50,000 bytes in the memory of the plugin. The
/// host makes a copy for each event, thus the limit also bounds the answer.
#[test]
fn the_memory_limit_is_over_the_answer() {
    let fixture = filter(&filter_module(
        "",
        "(local $event i32)
        (local.set $event (i32.const 2048))
        (loop $events
            (i32.store offset=12 (local.get $event) (i32.const 8192))
            (i32.store offset=16 (local.get $event) (i32.const 50000))
            (local.set $event (i32.add (local.get $event) (i32.const 24)))
            (br_if $events (i32.lt_u (local.get $event) (i32.const 4448))))
        (i32.store offset=4 (i32.const 0) (i32.const 2048))
        (i32.store offset=8 (i32.const 0) (i32.const 100))
        i32.const 0",
    ));
    let failure = call_failure(&fixture, LIMITS);
    let error = failure.to_string();
    assert!(error.contains("in one step"), "{error}");
    assert!(error.contains(&LIMITS.memory_bytes.to_string()), "{error}");
}

/// The deadline of one call stops that call, and not a call of another plugin
/// that runs at the same time in the same engine.
#[test]
fn a_deadline_stops_only_its_own_call() {
    let fixture = filter(&filter_module("", "(loop $loop (br $loop)) unreachable"));
    let host = Host::new(None).expect("the host starts");
    let failure_of = |limits: Limits| {
        let Ok(Plugin::Filter(filter)) = host.load(fixture.folder.path(), limits) else {
            panic!("the plugin does not load");
        };
        move || match filter.apply(&[], &Map::new()) {
            Err(CallError::Call { failure, .. }) => failure,
            other => panic!("the call did not fail: {other:?}"),
        }
    };
    let short = failure_of(Limits {
        fuel: u64::MAX,
        deadline: Duration::from_millis(50),
        ..LIMITS
    });
    let long = failure_of(Limits {
        fuel: 1_000_000_000,
        ..LIMITS
    });
    std::thread::scope(|scope| {
        let long = scope.spawn(long);
        let start = Instant::now();
        // The long call runs during at least one deadline of a short call.
        while !long.is_finished() {
            let failure = short();
            assert!(matches!(failure, CallFailure::Deadline { .. }), "{failure}");
        }
        assert!(start.elapsed() < LIMITS.deadline);
        let failure = long.join().expect("the long call ends");
        assert!(matches!(failure, CallFailure::Fuel { .. }), "{failure}");
    });
}

/// The number of files below `directory`.
fn files_below(directory: &Path) -> usize {
    let entries = fs::read_dir(directory).expect("the directory is readable");
    entries
        .map(|entry| entry.expect("the entry is readable").path())
        .map(|path| if path.is_dir() { files_below(&path) } else { 1 })
        .sum()
}

#[test]
fn the_host_keeps_the_compiled_code_in_its_cache_directory() {
    let cache = tempfile::tempdir().expect("a temporary folder");
    let directory = cache.path().join("compiled");
    let fixture = filter(&filter_module("", "i32.const 0"));
    let host = Host::new(Some(&directory)).expect("the host starts");
    assert!(host.load(fixture.folder.path(), LIMITS).is_ok());
    assert!(files_below(&directory) > 0);
}

#[test]
fn a_cache_directory_that_is_not_usable_is_an_error() {
    let file = tempfile::NamedTempFile::new().expect("a temporary file");
    let Err(error) = Host::new(Some(file.path())) else {
        panic!("the host started");
    };
    let error = error.to_string();
    assert!(
        error.contains(&file.path().display().to_string()),
        "{error}"
    );
}
