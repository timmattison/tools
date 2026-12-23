use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Map;
use tempfile::TempDir;
use wit_component::{ComponentEncoder, StringEncoding};
use wit_parser::Resolve;

use super::*;
use crate::{CallError, CallFailure};

/// The WIT package. The file with the `package` line is first.
const WIT: [&str; 5] = [
    include_str!("../../wit/types.wit"),
    include_str!("../../wit/log.wit"),
    include_str!("../../wit/filter.wit"),
    include_str!("../../wit/in-place-filter.wit"),
    include_str!("../../wit/span-filter.wit"),
];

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
    format!(
        r#"(module
            (memory (export "memory") 1)
            (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 1024)
            {items}
            (func (export "nle:plugin/filter@0.1.0#apply") (param i32 i32 i32 i32) (result i32)
                {body}))"#
    )
}

/// The component of `world` in the WIT package `wit`, from a core module.
fn component(wit: &str, world: &str, module: &str) -> Vec<u8> {
    let mut resolve = Resolve::default();
    let package = resolve
        .push_str("nle-plugin.wit", wit)
        .expect("the WIT package is valid");
    let world = resolve
        .select_world(&[package], Some(world))
        .expect("the package has the world");
    let mut module = wat::parse_str(module).expect("the core module is valid");
    wit_component::embed_component_metadata(&mut module, &resolve, world, StringEncoding::UTF8)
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

/// The host knows only 0.1.0. A newer patch can have functions that this host
/// does not give.
#[test]
fn a_component_of_an_unknown_api_version_does_not_load() {
    for version in ["0.2.0", "0.1.1", "1.0.0"] {
        let edit = |text: &str| text.replace("@0.1.0", &format!("@{version}"));
        let component = component(
            &edit(&WIT.concat()),
            "filter-plugin",
            &edit(&filter_module("", "i32.const 0")),
        );
        let error = Fixture::new("filter", &component).load_error();
        assert!(error.contains(version), "{error}");
        assert!(error.contains("knows version 0.1.0"), "{error}");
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
        r#"(module (import "nle:plugin/log@0.1.0" "write" (func $write (param i32 i32)))"#,
    );
    let error = Fixture::new("filter", &component(&wit, "filter-plugin", &module)).load_error();
    assert!(error.contains("`write` has the wrong type"), "{error}");
    assert!(error.contains("the WIT files of version 0.1.0"), "{error}");
}

#[test]
fn a_plugin_that_is_no_filter_does_not_load() {
    let error = Fixture::new("analyzer", b"").load_error();
    assert!(error.contains("the type `analyzer`"), "{error}");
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
        r#"(module (import "nle:plugin/log@0.1.0" "write" (func $write (param i32 i32 i32)))"#,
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
