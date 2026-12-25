use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::fixtures::{edit_manifest, host, install, install_in, EVENT_FORM, SPAN_FORM};
use super::*;

/// A store for a system that names no directory.
fn nowhere() -> PluginStore {
    PluginStore::new(None, None, || panic!("no plugin needs the host"))
}

#[tokio::test]
async fn a_system_with_no_directories_loads_no_plugin_and_saves_no_settings() {
    let store = nowhere();
    let plugins = store.load(PluginLimits::default(), Vec::new()).await;
    let problem = plugins.problem.expect("a problem");
    assert!(problem.contains("Set the variable HOME"), "{problem}");
    assert_eq!(store.settings().expect("the defaults"), Settings::default());
    let error = store
        .save_settings(&Settings::default())
        .expect_err("no file");
    assert!(
        error.to_string().contains("Set the variable HOME"),
        "{error}"
    );
}

#[tokio::test]
async fn a_panic_during_the_load_is_a_problem_and_not_the_end_of_the_editor() {
    let directory = tempfile::tempdir().expect("a temporary folder");
    install_in(EVENT_FORM, &directory.path().join("grid"));
    let store = PluginStore::new(Some(directory.path().to_path_buf()), None, || {
        panic!("the host panics")
    });
    let plugins = store.load(PluginLimits::default(), Vec::new()).await;
    let problem = plugins.problem.expect("a problem");
    assert!(problem.contains("a bug in the editor"), "{problem}");
}

/// The folder of the author is not below the data directory.
#[tokio::test]
async fn a_development_folder_loads_when_the_system_names_no_data_directory() {
    let folder = install(EVENT_FORM);
    let store = PluginStore::new(None, None, || Ok(host()))
        .with_development(vec![folder.path().to_path_buf()]);
    let plugins = store.load(PluginLimits::default(), Vec::new()).await;
    assert!(plugins.problem.is_some());
    let active: Vec<&str> = plugins
        .active()
        .map(|plugin| plugin.manifest.name().as_str())
        .collect();
    assert_eq!(active, ["snap-to-grid"]);
}

#[tokio::test]
async fn a_panic_during_a_hot_reload_keeps_the_old_plugin() {
    let folder = install(EVENT_FORM);
    let folders = vec![folder.path().to_path_buf()];
    let limits = PluginLimits::default();
    let store = PluginStore::new(None, None, || Ok(host())).with_development(folders);
    let old = store.load(limits, Vec::new()).await.development;
    assert!(store
        .reload_development(limits, old.clone())
        .await
        .is_none());

    edit_manifest(folder.path(), |manifest| {
        manifest["version"] = "0.2.0".into()
    });
    let store = PluginStore::new(None, None, || panic!("the host panics"));
    let new = store.reload_development(limits, old).await;
    let [folder] = &new.expect("a change")[..] else {
        panic!("one folder");
    };
    let plugin = folder.plugin.as_ref().expect("the old plugin");
    assert_eq!(plugin.manifest.version().to_string(), "0.1.0");
    let failure = folder.failure.as_deref().expect("a failure");
    assert!(failure.contains("a bug in the editor"), "{failure}");
}

#[tokio::test]
async fn a_panic_during_the_load_of_a_development_plugin_keeps_each_other_plugin() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let directory = tempfile::tempdir().expect("a temporary folder");
    install_in(EVENT_FORM, &directory.path().join("grid"));
    let folder = install(SPAN_FORM);
    let folders = vec![folder.path().to_path_buf()];
    let limits = PluginLimits::default();
    // The first call is for the installed plugin, and the next one is for the
    // development plugin.
    let store = PluginStore::new(Some(directory.path().to_path_buf()), None, || {
        assert!(CALLS.fetch_add(1, Ordering::SeqCst) == 0, "the host panics");
        Ok(host())
    })
    .with_development(folders.clone());

    let plugins = store.load(limits, Vec::new()).await;
    assert_eq!(plugins.problem, None);
    let active: Vec<&str> = plugins
        .active()
        .map(|plugin| plugin.manifest.name().as_str())
        .collect();
    assert_eq!(active, ["snap-to-grid"]);
    let [failed] = &plugins.development[..] else {
        panic!("one folder, not {}", plugins.development.len());
    };
    assert_eq!(failed.folder, folder.path());
    assert!(failed.plugin.is_none());
    let failure = failed.failure.as_deref().expect("a failure");
    assert!(failure.contains("a bug in the editor"), "{failure}");

    // The next look loads the files again, although no file changed.
    let store = PluginStore::new(None, None, || Ok(host())).with_development(folders);
    let new = store
        .reload_development(limits, plugins.development.clone())
        .await;
    let [loaded] = &new.expect("a second load")[..] else {
        panic!("one folder");
    };
    let plugin = loaded.plugin.as_ref().expect("the plugin");
    assert_eq!(plugin.manifest.name().as_str(), "time-dilation");
    assert_eq!(loaded.failure, None);
}

#[tokio::test]
async fn a_panic_during_a_load_keeps_the_old_development_plugin() {
    let folder = install(EVENT_FORM);
    let folders = vec![folder.path().to_path_buf()];
    let limits = PluginLimits::default();
    let store = PluginStore::new(None, None, || Ok(host())).with_development(folders.clone());
    let old = store.load(limits, Vec::new()).await.development;

    edit_manifest(folder.path(), |manifest| {
        manifest["version"] = "0.2.0".into()
    });
    let store =
        PluginStore::new(None, None, || panic!("the host panics")).with_development(folders);
    let new = store.load(limits, old).await.development;
    let [folder] = &new[..] else {
        panic!("one folder, not {}", new.len());
    };
    let plugin = folder.plugin.as_ref().expect("the old plugin");
    assert_eq!(plugin.manifest.version().to_string(), "0.1.0");
    let failure = folder.failure.as_deref().expect("a failure");
    assert!(failure.contains("a bug in the editor"), "{failure}");
}
