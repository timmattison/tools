use super::super::fixtures::{host, install, install_in, EVENT_FORM};
use super::*;

/// A store for a system that names no directory.
fn nowhere() -> PluginStore {
    PluginStore::new(None, None, || panic!("no plugin needs the host"))
}

#[tokio::test]
async fn a_system_with_no_directories_loads_no_plugin_and_saves_no_settings() {
    let store = nowhere();
    let plugins = store.load(PluginLimits::default()).await;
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
    let plugins = store.load(PluginLimits::default()).await;
    let problem = plugins.problem.expect("a problem");
    assert!(problem.contains("a bug in the editor"), "{problem}");
}

/// The folder of the author is not below the data directory.
#[tokio::test]
async fn a_development_folder_loads_when_the_system_names_no_data_directory() {
    let folder = install(EVENT_FORM);
    let store = PluginStore::new(None, None, || Ok(host()))
        .with_development(vec![folder.path().to_path_buf()]);
    let plugins = store.load(PluginLimits::default()).await;
    assert!(plugins.problem.is_some());
    let active: Vec<&str> = plugins
        .active()
        .map(|plugin| plugin.manifest.name().as_str())
        .collect();
    assert_eq!(active, ["snap-to-grid"]);
}
