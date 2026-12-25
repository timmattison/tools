//! The tests of the load of the development folders. Each test has folders of its
//! own, with copies of the example plugins.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use tempfile::TempDir;

use super::super::directory::{self, InstalledPlugins};
use super::super::fixtures::{
    component_of, edit_manifest, host, install_in, ANALYZER, EVENT_FORM, SPAN_FORM,
};
use super::*;

/// The folders of one test. The plugins directory is `plugins`, and each other
/// folder is a development folder.
struct Folders(TempDir);

impl Folders {
    /// One folder for each pair of a path and an example plugin.
    fn new(folders: &[(&str, &str)]) -> Self {
        let root = Self(tempfile::tempdir().expect("a temporary folder"));
        for (folder, package) in folders {
            install_in(package, &root.path(folder));
        }
        root
    }

    fn path(&self, folder: &str) -> PathBuf {
        self.0.path().join(folder)
    }

    /// Gives the plugin in `folder` the version `version`.
    fn set_version(&self, folder: &str, version: &str) {
        edit_manifest(&self.path(folder), |manifest| {
            manifest["version"] = version.into();
        });
    }

    /// Gives the plugin in `folder` the name `name`.
    fn set_name(&self, folder: &str, name: &str) {
        edit_manifest(&self.path(folder), |manifest| {
            manifest["name"] = name.into();
        });
    }

    fn load(&self, folders: &[&str]) -> Vec<DevelopmentFolder> {
        let folders: Vec<PathBuf> = folders.iter().map(|folder| self.path(folder)).collect();
        load(&folders, &[], Limits::default(), || Ok(host()))
    }

    /// The plugins of the directory, and the plugins of the `development` folders.
    fn plugins(&self, development: Vec<DevelopmentFolder>) -> InstalledPlugins {
        InstalledPlugins {
            development,
            ..directory::load(&self.path("plugins"), Limits::default(), || Ok(host()))
        }
    }
}

fn load_again(old: &[DevelopmentFolder]) -> Option<Vec<DevelopmentFolder>> {
    reload(old, Limits::default(), || Ok(host()))
}

/// The name and the version of the plugin of each folder.
fn versions(folders: &[DevelopmentFolder]) -> Vec<Option<String>> {
    folders
        .iter()
        .map(|folder| folder.plugin.as_ref().map(version))
        .collect()
}

/// The name and the version of `plugin`.
fn version(plugin: &LoadedPlugin) -> String {
    format!("{} {}", plugin.manifest.name(), plugin.manifest.version())
}

fn some(versions: &[&str]) -> Vec<Option<String>> {
    versions
        .iter()
        .map(|version| Some((*version).to_owned()))
        .collect()
}

/// The reason of `folder`, which did not load.
fn failure(folder: &DevelopmentFolder) -> &str {
    folder.failure.as_deref().expect("a failure")
}

#[test]
fn a_development_folder_takes_the_place_of_an_installed_plugin_with_its_name() {
    let folders = Folders::new(&[
        ("plugins/dilation", SPAN_FORM),
        ("plugins/grid", EVENT_FORM),
        ("日本語", SPAN_FORM),
        ("pauses", ANALYZER),
    ]);
    folders.set_version("日本語", "9.0.0");
    let development = folders.load(&["日本語", "pauses"]);
    assert!(development.iter().all(|folder| folder.failure.is_none()));

    let plugins = folders.plugins(development);
    let active: Vec<String> = plugins.active().map(version).collect();
    assert_eq!(
        active,
        [
            "time-dilation 9.0.0",
            "find-pauses 0.1.0",
            "snap-to-grid 0.1.0"
        ]
    );
    let replaced: Vec<Option<String>> = plugins
        .development
        .iter()
        .map(|folder| {
            let plugin = folder.plugin.as_ref().expect("a plugin");
            plugins.replaced_by(plugin).map(version)
        })
        .collect();
    assert_eq!(replaced, [Some("time-dilation 0.1.0".to_owned()), None]);

    let registry = plugins.registry();
    let mut kinds: Vec<&str> = registry.kinds().map(|kind| kind.as_str()).collect();
    kinds.retain(|kind| kind.contains(':'));
    kinds.sort_unstable();
    assert_eq!(kinds, ["plugin:snap-to-grid", "plugin:time-dilation"]);
}

/// The registries take the plugin of the development folder, and not the installed
/// one: only the grid of the development folder has steps of one second.
#[test]
fn the_filter_of_a_development_folder_runs_in_the_place_of_the_installed_one() {
    let folders = Folders::new(&[("plugins/grid", EVENT_FORM), ("grid", EVENT_FORM)]);
    edit_manifest(&folders.path("grid"), |manifest| {
        manifest["options"]["seconds"]["default"] = 1.0.into();
    });
    let plugins = folders.plugins(folders.load(&["grid"]));
    let event = crate::types::Event {
        time: 0.9,
        event_type: crate::types::EventType::Output,
        data: "x".to_owned(),
    };
    let filter = crate::types::AppliedFilter {
        kind: crate::types::FilterKind::new("plugin:snap-to-grid"),
        region: crate::types::FilterRegion::All,
        options: crate::types::FilterOptions::new(),
    };
    let events = plugins
        .registry()
        .run(vec![event], &[filter])
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(events[0].time, 1.0);
}

/// The two folders have the same last name, thus only their full paths tell them
/// apart. The rule does not touch the installed plugin.
#[test]
fn development_folders_with_one_plugin_name_all_fail_and_each_error_names_them() {
    let folders = Folders::new(&[
        ("plugins/dilation", SPAN_FORM),
        ("a/build", SPAN_FORM),
        ("b/build", SPAN_FORM),
        ("grid", EVENT_FORM),
    ]);
    // A folder that has the name also counts when its component is broken.
    fs::write(folders.path("b/build/plugin.wasm"), "not a component").expect("the component");

    let development = folders.load(&["a/build", "grid", "b/build"]);
    assert_eq!(
        versions(&development),
        [None, Some("snap-to-grid 0.1.0".to_owned()), None]
    );
    assert_eq!(development[1].failure, None);
    for folder in [&development[0], &development[2]] {
        let reason = failure(folder);
        for text in [
            "`time-dilation`".to_owned(),
            format!("`{}`", folders.path("a/build").display()),
            format!("`{}`", folders.path("b/build").display()),
        ] {
            assert!(reason.contains(&text), "no {text} in {reason}");
        }
        assert!(!reason.contains("start the editor again"), "{reason}");
    }
    let plugins = folders.plugins(development);
    let active: Vec<String> = plugins.active().map(version).collect();
    assert_eq!(active, ["snap-to-grid 0.1.0", "time-dilation 0.1.0"]);
}

#[test]
fn a_change_of_the_manifest_or_of_the_component_loads_the_new_version() {
    let folders = Folders::new(&[("plugin", SPAN_FORM)]);
    let first = folders.load(&["plugin"]);
    assert!(load_again(&first).is_none(), "nothing changed");

    folders.set_version("plugin", "0.2.0");
    let second = load_again(&first).expect("the manifest changed");
    assert_eq!(versions(&second), some(&["time-dilation 0.2.0"]));
    assert_eq!(second[0].failure, None);
    assert!(load_again(&second).is_none(), "nothing changed");

    // The component of the event form has no interface of the span form.
    let component = folders.path("plugin/plugin.wasm");
    fs::write(&component, component_of(EVENT_FORM)).expect("the component");
    let third = load_again(&second).expect("the component changed");
    let reason = failure(&third[0]);
    assert!(reason.contains("span-filter"), "{reason}");
}

#[test]
fn a_file_that_is_no_part_of_the_plugin_is_no_change() {
    let folders = Folders::new(&[("plugin", SPAN_FORM)]);
    let first = folders.load(&["plugin"]);
    assert_eq!(versions(&first), some(&["time-dilation 0.1.0"]));
    fs::create_dir(folders.path("plugin/src")).expect("a folder");
    fs::write(folders.path("plugin/src/lib.rs"), "fn main() {}").expect("a file");
    assert!(load_again(&first).is_none());
}

#[test]
fn a_broken_change_keeps_the_old_version_and_gives_the_reason() {
    type Spoil = fn(&Path);
    let ways: [(&str, Spoil, &str); 3] = [
        (
            "a manifest with a typo",
            |folder| fs::write(folder.join("plugin.json"), r#"{"nam": "x"}"#).expect("a file"),
            "`nam`",
        ),
        (
            "a component that is not WASM",
            |folder| fs::write(folder.join("plugin.wasm"), "日本語").expect("a file"),
            "is not a usable WASM component",
        ),
        (
            "no folder",
            |folder| fs::remove_dir_all(folder).expect("no folder"),
            "Make sure that the plugin folder holds",
        ),
    ];
    for (way, spoil, text) in ways {
        let folders = Folders::new(&[("plugin", SPAN_FORM)]);
        let first = folders.load(&["plugin"]);
        spoil(&folders.path("plugin"));
        let broken = load_again(&first).unwrap_or_else(|| panic!("{way}: a change"));
        assert_eq!(
            versions(&broken),
            some(&["time-dilation 0.1.0"]),
            "{way}: the old version stays"
        );
        assert_eq!(log(&broken[0]), log(&first[0]), "{way}: it is the same one");
        let reason = failure(&broken[0]);
        assert!(reason.contains(text), "{way}: {reason}");
        assert!(load_again(&broken).is_none(), "{way}: nothing changed");

        install_in(SPAN_FORM, &folders.path("plugin"));
        folders.set_version("plugin", "0.2.0");
        let corrected = load_again(&broken).unwrap_or_else(|| panic!("{way}: a change"));
        assert_eq!(versions(&corrected), some(&["time-dilation 0.2.0"]));
        assert_eq!(corrected[0].failure, None, "{way}");
    }
}

/// The log of the plugin of `folder`. Two logs are equal when they are the same
/// log, thus this value tells if the plugin loaded again.
fn log(folder: &DevelopmentFolder) -> &nle_plugins::PluginLog {
    &folder.plugin.as_ref().expect("a plugin").log
}

#[test]
fn a_change_of_one_folder_does_not_load_the_other_folders_again() {
    let folders = Folders::new(&[("a", SPAN_FORM), ("b", EVENT_FORM)]);
    let first = folders.load(&["a", "b"]);
    folders.set_version("a", "0.2.0");
    let second = load_again(&first).expect("a change");
    assert_eq!(
        versions(&second),
        some(&["time-dilation 0.2.0", "snap-to-grid 0.1.0"])
    );
    assert_ne!(log(&second[0]), log(&first[0]));
    assert_eq!(log(&second[1]), log(&first[1]));
}

/// The host function runs one time for each load of a component.
#[test]
fn a_change_of_one_folder_does_not_load_the_broken_files_of_a_different_folder_again() {
    static LOADS: AtomicUsize = AtomicUsize::new(0);
    let folders = Folders::new(&[("a", SPAN_FORM), ("b", EVENT_FORM)]);
    let first = folders.load(&["a", "b"]);
    fs::write(folders.path("a/plugin.wasm"), "not a component").expect("the component");
    let broken = load_again(&first).expect("a change");
    let reason = failure(&broken[0]);
    assert!(
        reason.contains("is not a usable WASM component"),
        "{reason}"
    );

    folders.set_version("b", "0.2.0");
    let second = reload(&broken, Limits::default(), || {
        LOADS.fetch_add(1, Ordering::SeqCst);
        Ok(host())
    })
    .expect("a change");
    assert_eq!(
        versions(&second),
        some(&["time-dilation 0.1.0", "snap-to-grid 0.2.0"])
    );
    assert_eq!(log(&second[0]), log(&first[0]), "the old version stays");
    assert_eq!(failure(&second[0]), reason, "the reason stays");
    assert_eq!(LOADS.load(Ordering::SeqCst), 1, "only `b` loads");
}

/// The files of `a` do not change, but the cause of its failure is not in them.
#[test]
fn a_shared_name_at_the_start_goes_away_when_one_folder_gets_a_new_name() {
    let folders = Folders::new(&[("a", SPAN_FORM), ("b", SPAN_FORM)]);
    let shared = folders.load(&["a", "b"]);
    assert_eq!(versions(&shared), [None, None]);

    folders.set_name("b", "my-dilation");
    let corrected = load_again(&shared).expect("a change");
    assert_eq!(
        versions(&corrected),
        some(&["time-dilation 0.1.0", "my-dilation 0.1.0"])
    );
    assert!(corrected.iter().all(|folder| folder.failure.is_none()));
}

#[test]
fn a_name_that_two_folders_get_after_the_start_fails_in_both_until_it_is_corrected() {
    let folders = Folders::new(&[("a", SPAN_FORM), ("b", EVENT_FORM)]);
    let first = folders.load(&["a", "b"]);
    folders.set_name("b", "time-dilation");
    let shared = load_again(&first).expect("a change");
    assert_eq!(versions(&shared), versions(&first), "the old versions stay");
    for folder in &shared {
        let reason = failure(folder);
        assert!(reason.contains("the same plugin name"), "{reason}");
    }
    folders.set_name("b", "my-grid");
    let corrected = load_again(&shared).expect("a change");
    assert_eq!(
        versions(&corrected),
        some(&["time-dilation 0.1.0", "my-grid 0.1.0"])
    );
    // The files of `a` never changed, thus its plugin did not load again.
    assert_eq!(log(&corrected[0]), log(&first[0]));
    assert_ne!(log(&corrected[1]), log(&first[1]));
    assert!(corrected.iter().all(|folder| folder.failure.is_none()));
}

/// Two plugins with one name never run together.
#[test]
fn an_old_version_gives_its_name_to_a_different_folder_that_loads() {
    let folders = Folders::new(&[("a", SPAN_FORM), ("b", EVENT_FORM)]);
    let first = folders.load(&["a", "b"]);
    fs::write(folders.path("a/plugin.json"), "not JSON").expect("a file");
    let broken = load_again(&first).expect("a change");
    assert_eq!(versions(&broken), versions(&first));

    folders.set_name("b", "time-dilation");
    let taken = load_again(&broken).expect("a change");
    assert_eq!(
        versions(&taken),
        [None, Some("time-dilation 0.1.0".to_owned())]
    );
    assert!(failure(&taken[0]).contains("not a JSON object"));
    assert_eq!(taken[1].failure, None);
}

#[test]
fn a_folder_that_does_not_exist_yet_loads_when_it_comes() {
    let folders = Folders::new(&[]);
    let absent = folders.load(&["plugin"]);
    assert_eq!(versions(&absent), [None]);
    assert!(failure(&absent[0]).contains("plugin.json"));
    install_in(SPAN_FORM, &folders.path("plugin"));
    let loaded = load_again(&absent).expect("a change");
    assert_eq!(versions(&loaded), some(&["time-dilation 0.1.0"]));
}

/// The host function runs after the look at the files and before the load, thus
/// it stands for a build that writes the component at that moment.
#[test]
fn a_component_that_a_build_writes_during_the_load_does_not_spoil_the_load() {
    static COMPONENT: OnceLock<PathBuf> = OnceLock::new();
    let folders = Folders::new(&[("plugin", SPAN_FORM)]);
    let component = COMPONENT.get_or_init(|| folders.path("plugin/plugin.wasm"));
    let first = load(&[folders.path("plugin")], &[], Limits::default(), || {
        let path = COMPONENT.get().expect("the path of the component");
        fs::write(path, "half of a component").expect("the component");
        Ok(host())
    });
    assert_eq!(first[0].failure, None);
    assert_eq!(versions(&first), some(&["time-dilation 0.1.0"]));
    assert_eq!(
        fs::read(component).expect("the component"),
        b"half of a component"
    );

    let second = load_again(&first).expect("the component on the disk is different now");
    let reason = failure(&second[0]);
    assert!(
        reason.contains("is not a usable WASM component"),
        "{reason}"
    );
    assert_eq!(log(&second[0]), log(&first[0]), "the old version stays");
}

/// A component of a span filter whose start code does not end.
fn a_component_that_does_not_start() -> Vec<u8> {
    let text = format!(
        r#"(component
             (core module $module (func $start (loop $loop (br $loop))) (start $start))
             (core instance (instantiate $module))
             (instance $interface)
             (export "nle:plugin/span-filter@{}" (instance $interface)))"#,
        nle_plugins::API_VERSION
    );
    wat::parse_str(text).expect("the component is valid")
}

#[test]
fn a_load_that_reached_its_time_limit_starts_again_at_the_next_look() {
    let folders = Folders::new(&[("plugin", SPAN_FORM)]);
    let component = folders.path("plugin/plugin.wasm");
    fs::write(&component, a_component_that_does_not_start()).expect("the component");
    // Only the deadline stops the start code.
    let limits = Limits {
        fuel: u64::MAX,
        deadline: Duration::from_millis(50),
        ..Limits::default()
    };
    let mut last = load(&[folders.path("plugin")], &[], limits, || Ok(host()));
    for look in ["the first load", "the next look", "the look after it"] {
        let reason = failure(&last[0]);
        assert!(
            reason.contains("the deadline of one call"),
            "{look}: {reason}"
        );
        last = reload(&last, limits, || Ok(host()))
            .unwrap_or_else(|| panic!("{look}: the same files load again"));
    }

    fs::write(&component, component_of(SPAN_FORM)).expect("the component");
    let loaded = load_again(&last).expect("a change");
    assert_eq!(loaded[0].failure, None);
    assert_eq!(versions(&loaded), some(&["time-dilation 0.1.0"]));
}
