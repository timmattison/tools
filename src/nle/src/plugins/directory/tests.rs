//! The tests of the load of a plugins directory. Each test has a directory of
//! its own, with copies of the example plugins.

use std::fs;

use tempfile::TempDir;

use super::super::fixtures::{
    host, install_conformance_analyzer_in, install_conformance_as, install_in, ANALYZER,
    CONFORMANCE, EVENT_FORM, IN_PLACE_FORM, RENDERER, SPAN_FORM,
};
use super::*;
use crate::error::NleError;
use crate::types::{
    AppliedAnalyzer, AppliedFilter, AppliedRenderer, Event, EventType, FilterOptions, FilterRegion,
    Seconds,
};

/// A plugins directory, with one folder for each pair of a folder name and an
/// example plugin.
fn directory(folders: &[(&str, &str)]) -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary folder");
    for (folder, package) in folders {
        install_in(package, &directory.path().join(folder));
    }
    directory
}

fn load_all(directory: &TempDir) -> InstalledPlugins {
    load(directory.path(), Limits::default(), || Ok(host()))
}

/// The name of each loaded plugin.
fn names(plugins: &InstalledPlugins) -> Vec<&str> {
    plugins
        .loaded
        .iter()
        .map(|plugin| plugin.manifest.name().as_str())
        .collect()
}

/// The folder name and the reason of each folder that failed.
fn failures(plugins: &InstalledPlugins) -> Vec<(String, &str)> {
    plugins
        .failed
        .iter()
        .map(|failed| {
            let name = failed.folder.file_name().expect("a folder name");
            (name.to_string_lossy().into_owned(), failed.reason.as_str())
        })
        .collect()
}

#[test]
fn each_folder_loads_except_a_folder_with_a_dot_first() {
    let directory = directory(&[
        ("dilation", SPAN_FORM),
        ("grid", EVENT_FORM),
        ("日本語", IN_PLACE_FORM),
        (".conformance", CONFORMANCE),
    ]);
    fs::write(directory.path().join("notes.txt"), "not a plugin").expect("a file");
    let plugins = load_all(&directory);
    assert_eq!(
        names(&plugins),
        ["time-dilation", "snap-to-grid", "reset-colors"]
    );
    assert_eq!(plugins.failed, []);
    assert_eq!(plugins.problem, None);
}

/// Each form gives an answer that only its own function of the registry can
/// give. The grid keeps the end of the range at 2 s. The colors come back at the
/// end of the range, which only the in-place form knows. The dilation moves the
/// event after the range.
#[test]
fn each_plugin_registers_under_its_kind_with_the_function_of_its_form() {
    let directory = directory(&[("a", SPAN_FORM), ("b", EVENT_FORM), ("c", IN_PLACE_FORM)]);
    let registry = load_all(&directory).registry();
    let run = |kind: &str, options: FilterOptions| -> Vec<(f64, String)> {
        let events = [0.26, 1.0, 4.0].map(|time| Event {
            time,
            event_type: EventType::Output,
            data: "x".to_owned(),
        });
        let filter = AppliedFilter {
            kind: FilterKind::new(kind),
            region: FilterRegion::Range {
                start: Seconds::ZERO,
                end: Seconds::new(2.0).expect("a time"),
            },
            options,
        };
        registry
            .run(events.to_vec(), &[filter])
            .unwrap_or_else(|error| panic!("{error}"))
            .into_iter()
            .map(|event| (event.time, event.data))
            .collect()
    };
    let x = |time: f64| (time, "x".to_owned());
    assert_eq!(
        run(
            "plugin:snap-to-grid",
            FilterOptions::new().with("seconds", 0.5)
        ),
        [x(0.5), x(1.0), x(4.0)]
    );
    let reset = run("plugin:reset-colors", FilterOptions::new());
    assert_eq!(reset.len(), 4, "{reset:?}");
    assert_eq!(reset.get(2).map(|event| event.0), Some(2.0), "{reset:?}");
    assert_eq!(
        run(
            "plugin:time-dilation",
            FilterOptions::new().with("speed", 2.0)
        ),
        [x(0.13), x(0.5), x(3.0)]
    );
}

/// The component of the conformance plugin is a filter too, but the type in its
/// manifest decides.
#[test]
fn an_analyzer_registers_under_its_kind_and_is_no_filter() {
    let directory = directory(&[("grid", EVENT_FORM), ("pauses", ANALYZER)]);
    install_conformance_analyzer_in(&directory.path().join("probe"));
    let plugins = load_all(&directory);
    assert_eq!(
        names(&plugins),
        ["snap-to-grid", "find-pauses", "conformance"]
    );

    let filters: Vec<String> = plugins
        .registry()
        .kinds()
        .map(|kind| kind.as_str().to_owned())
        .filter(|kind| kind.contains(':'))
        .collect();
    assert_eq!(filters, ["plugin:snap-to-grid"]);

    let applied = ["find-pauses", "snap-to-grid", "conformance"].map(|name| AppliedAnalyzer {
        kind: FilterKind::new(format!("plugin:{name}")),
        options: FilterOptions::new(),
    });
    let events = [1.0, 4.0].map(|time| Event {
        time,
        event_type: EventType::Output,
        data: "x".to_owned(),
    });
    let [pauses, grid, conformance] = &plugins.analyzers().run(&events, &applied)[..] else {
        panic!("each analyzer has one outcome");
    };
    let pauses = pauses.as_ref().expect("the example answers");
    assert_eq!(pauses.marks.len(), 1, "{pauses:?}");
    let reason = grid.as_ref().expect_err("a filter is no analyzer");
    assert!(
        reason.contains("no analyzer plugin `snap-to-grid`"),
        "{reason}"
    );
    let echo = conformance
        .as_ref()
        .expect("the conformance plugin answers");
    assert_eq!(echo.marks.len(), 2, "{echo:?}");
}

#[test]
fn a_renderer_registers_under_its_kind_and_is_no_filter_and_no_analyzer() {
    let directory = directory(&[("bar", RENDERER), ("pauses", ANALYZER)]);
    install_conformance_as("renderer", &directory.path().join("probe"));
    let plugins = load_all(&directory);
    assert_eq!(
        names(&plugins),
        ["caption-bar", "find-pauses", "conformance"]
    );

    assert!(!plugins
        .registry()
        .kinds()
        .any(|kind| kind.as_str().contains(':')));
    let applied = |name: &str| AppliedAnalyzer {
        kind: FilterKind::new(format!("plugin:{name}")),
        options: FilterOptions::new(),
    };
    let outcomes = plugins
        .analyzers()
        .run(&[], &[applied("caption-bar"), applied("find-pauses")]);
    assert!(outcomes[0].is_err(), "{outcomes:?}");
    assert!(outcomes[1].is_ok(), "{outcomes:?}");

    let renderers = plugins.renderers();
    let prepare = |name: &str| {
        renderers.prepare(&[AppliedRenderer {
            kind: FilterKind::new(format!("plugin:{name}")),
            options: FilterOptions::new(),
        }])
    };
    assert!(prepare("caption-bar").is_ok());
    assert!(prepare("conformance").is_ok());
    let Err(NleError::RenderError(reason)) = prepare("find-pauses") else {
        panic!("an analyzer is no renderer");
    };
    assert!(
        reason.contains("no renderer plugin `find-pauses`"),
        "{reason}"
    );
}

#[test]
fn a_plugin_never_takes_the_place_of_a_built_in_filter() {
    let built_in = crate::filters::registry();
    for kind in built_in.kinds() {
        assert!(!kind.as_str().contains(':'), "{kind:?}");
    }
    let directory = directory(&[("a", SPAN_FORM)]);
    let registry = load_all(&directory).registry();
    let added: Vec<&str> = registry
        .kinds()
        .filter(|kind| !built_in.contains(kind))
        .map(FilterKind::as_str)
        .collect();
    assert_eq!(added, ["plugin:time-dilation"]);
    assert_eq!(registry.kinds().count(), built_in.kinds().count() + 1);
}

/// Writes a manifest of the plugin `name` with the type `plugin_type` into
/// `folder`, and a component that is not WASM.
fn write_broken(folder: &Path, name: &str, plugin_type: &str) {
    fs::create_dir_all(folder).expect("the plugin folder");
    let manifest = serde_json::json!({
        "name": name,
        "version": "1.2.3",
        "type": plugin_type,
        "description": "A plugin of a test",
        "entry": "plugin.wasm",
    });
    fs::write(folder.join("plugin.json"), manifest.to_string()).expect("the manifest");
    fs::write(folder.join("plugin.wasm"), "not a component").expect("the component");
}

#[test]
fn a_folder_that_fails_keeps_its_reason_and_does_not_stop_the_others() {
    let directory = directory(&[("a-good", EVENT_FORM), ("z-good", SPAN_FORM)]);
    let folder = |name: &str| directory.path().join(name);
    write_broken(&folder("renderer"), "key-overlay", "renderer");
    write_broken(&folder("component"), "broken", "filter");
    fs::create_dir(folder("empty")).expect("an empty folder");
    write_broken(&folder("no-component"), "lost", "filter");
    fs::remove_file(folder("no-component").join("plugin.wasm")).expect("no component");
    fs::create_dir(folder("typo")).expect("a folder");
    fs::write(folder("typo").join("plugin.json"), r#"{"nam": "x"}"#).expect("a manifest");

    let plugins = load_all(&directory);
    assert_eq!(names(&plugins), ["snap-to-grid", "time-dilation"]);
    let failures = failures(&plugins);
    let expected = [
        ("component", "is not a usable WASM component"),
        ("empty", "Make sure that the plugin folder holds"),
        ("no-component", "Put the component at that path"),
        ("renderer", "is not a usable WASM component"),
        ("typo", "`nam`"),
    ];
    assert_eq!(failures.len(), expected.len(), "{failures:?}");
    for ((folder, reason), (name, text)) in failures.iter().zip(expected) {
        assert_eq!(folder, name);
        assert!(reason.contains(text), "{folder}: {reason}");
    }
}

#[test]
fn folders_with_one_plugin_name_all_fail_and_each_error_names_them() {
    let directory = directory(&[
        ("first", SPAN_FORM),
        ("second", SPAN_FORM),
        ("other", EVENT_FORM),
        ("x", IN_PLACE_FORM),
        ("z", IN_PLACE_FORM),
    ]);
    // A folder that has the name also counts when its component is broken.
    write_broken(&directory.path().join("y"), "reset-colors", "filter");

    let plugins = load_all(&directory);
    assert_eq!(names(&plugins), ["snap-to-grid"]);
    let failures = failures(&plugins);
    let folders: Vec<&str> = failures.iter().map(|(folder, _)| folder.as_str()).collect();
    assert_eq!(folders, ["first", "second", "x", "y", "z"]);
    for (folder, reason) in &failures {
        let (name, together) = if matches!(folder.as_str(), "first" | "second") {
            ("`time-dilation`", "`first` and `second`")
        } else {
            ("`reset-colors`", "`x`, `y` and `z`")
        };
        assert!(reason.contains(name), "{folder}: {reason}");
        assert!(reason.contains(together), "{folder}: {reason}");
    }
}

/// A folder with a valid manifest counts for the rule of the same name, also
/// when its entry does not give a usable component.
#[test]
fn a_folder_with_an_unusable_entry_counts_for_the_rule_of_the_same_name() {
    let outside = tempfile::tempdir().expect("a temporary folder");
    let target = outside.path().join("outside.wasm");
    fs::write(&target, "not a component").expect("a file outside the plugins");
    type Spoil<'a> = (&'a str, Box<dyn Fn(&Path) + 'a>);
    let ways: Vec<Spoil<'_>> = vec![
        (
            "an absent component",
            Box::new(|component| fs::remove_file(component).expect("no component")),
        ),
        (
            "a component that is a directory",
            Box::new(|component| {
                fs::remove_file(component).expect("no component");
                fs::create_dir(component).expect("a directory");
            }),
        ),
        #[cfg(unix)]
        (
            "a link that leaves the plugin folder",
            Box::new(|component| {
                fs::remove_file(component).expect("no component");
                std::os::unix::fs::symlink(&target, component).expect("a link");
            }),
        ),
    ];
    for (way, spoil) in &ways {
        let directory = directory(&[("old", SPAN_FORM), ("other", EVENT_FORM)]);
        let new = directory.path().join("new");
        write_broken(&new, "time-dilation", "filter");
        spoil(&new.join("plugin.wasm"));

        let plugins = load_all(&directory);
        assert_eq!(names(&plugins), ["snap-to-grid"], "{way}");
        let failures = failures(&plugins);
        let folders: Vec<&str> = failures.iter().map(|(folder, _)| folder.as_str()).collect();
        assert_eq!(folders, ["new", "old"], "{way}");
        for (folder, reason) in &failures {
            assert!(
                reason.contains("`time-dilation`"),
                "{way}: {folder}: {reason}"
            );
            assert!(
                reason.contains("`new` and `old`"),
                "{way}: {folder}: {reason}"
            );
        }
    }
}

#[test]
fn a_directory_that_does_not_exist_holds_no_plugin_and_starts_no_host() {
    let directory = directory(&[]);
    let absent = directory.path().join("absent");
    for path in [directory.path(), &absent] {
        let plugins = load(path, Limits::default(), || {
            panic!("no folder needs the host")
        });
        assert_eq!(names(&plugins), [""; 0]);
        assert_eq!(plugins.failed, []);
        assert_eq!(plugins.problem, None);
    }
}

#[test]
fn a_directory_that_cannot_be_read_gives_its_problem() {
    let directory = directory(&[]);
    let file = directory.path().join("plugins");
    fs::write(&file, "a file").expect("a file");
    let plugins = load(&file, Limits::default(), || Ok(host()));
    let problem = plugins.problem.expect("a problem");
    assert!(problem.contains(&file.display().to_string()), "{problem}");
    assert!(problem.contains("Make sure that"), "{problem}");
}

#[test]
fn a_host_that_does_not_start_fails_each_folder_with_its_reason() {
    let directory = directory(&[("a", EVENT_FORM), ("b", SPAN_FORM)]);
    let error = HostError::Runtime("no 日本語".to_owned());
    let plugins = load(directory.path(), Limits::default(), || Err(&error));
    assert_eq!(names(&plugins), [""; 0]);
    let reason = error.to_string();
    assert_eq!(
        failures(&plugins),
        [("a".to_owned(), reason.as_str()), ("b".to_owned(), &reason)]
    );
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_loads_and_a_broken_link_fails() {
    use std::os::unix::fs::symlink;

    let outside = tempfile::tempdir().expect("a temporary folder");
    install_in(EVENT_FORM, &outside.path().join("build"));
    let directory = directory(&[]);
    symlink(
        outside.path().join("build"),
        directory.path().join("linked"),
    )
    .expect("a link");
    symlink(outside.path().join("gone"), directory.path().join("broken")).expect("a link");
    let plugins = load_all(&directory);
    assert_eq!(names(&plugins), ["snap-to-grid"]);
    let failures = failures(&plugins);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].0, "broken");
}

#[test]
fn the_plugins_directory_is_below_the_data_directory_of_the_user() {
    let data = dirs::data_dir().expect("a data directory");
    assert_eq!(path(), Some(data.join("nle").join("plugins")));
}

#[test]
fn the_kind_of_a_plugin_filter_gives_the_name_of_its_plugin() {
    let plugins = load_all(&directory(&[("dilation", SPAN_FORM)]));
    let name = plugins.loaded[0].manifest.name();
    assert_eq!(plugin_of(&kind(name)), Some("time-dilation"));
    for built_in in ["time-dilation", "my-plugin:time-dilation", "plugin"] {
        assert_eq!(plugin_of(&FilterKind::new(built_in)), None, "{built_in}");
    }
}
