//! Tests of the hot reload of the development folders. Each test changes the files
//! of a plugin, and the watch of the editor finds the change.

use std::sync::{Condvar, LazyLock};

use tokio::sync::Notify;

use super::*;
use crate::plugins::development::FolderWatch;
use crate::plugins::fixtures::{component_of, edit_manifest, manifest_of, EVENT_FORM};

/// The name of the plugin of most tests.
const NAME: &str = "under-test";
/// The text before the path of a development folder.
const FOLDER: &str = "Development folder: ";
/// The start of the text for a plugin in the place of an installed one.
const REPLACES: &str = "It takes the place of the installed plugin with the same name, version ";
/// The start of the reason of a change that does not load.
const KEEPS: &str = "The files in the folder do not load, thus the editor keeps the last version \
                     that loaded. ";

impl Home {
    /// The path of the development folder `name`. It is not in the plugins
    /// directory.
    fn development(&self, name: &str) -> PathBuf {
        self.0.path().join("development").join(name)
    }

    /// A store with the development `folders`.
    fn store_with(&self, folders: &[&str]) -> PluginStore {
        let folders = folders.iter().map(|name| self.development(name)).collect();
        self.store().with_development(folders)
    }

    /// A home with the plugin [`NAME`] in the development folder `plugin`. Its
    /// filter plays the recording two times as fast.
    ///
    /// The manifest also declares the options of the conformance plugin, thus it
    /// agrees with the component of each of the two plugins.
    fn with_plugin() -> Self {
        let home = Self::new(&[]);
        let folder = home.development("plugin");
        install_in(SPAN_FORM, &folder);
        edit_manifest(&folder, |manifest| {
            manifest["name"] = NAME.into();
            manifest["options"]["speed"]["default"] = 2.0.into();
            let more = manifest_of(CONFORMANCE);
            for option in ["probe", "argument"] {
                manifest["options"][option] = more["options"][option].clone();
            }
        });
        home
    }

    /// Makes the manifest of the folder `plugin` unusable.
    fn break_plugin(&self) {
        let file = self.development("plugin").join("plugin.json");
        fs::write(file, r#"{"nam": "日本語"}"#).expect("the manifest");
    }
}

/// The markup of the row of a plugin that loaded.
fn row(plugin: &str, version: &str) -> String {
    format!(
        "{}{}",
        name(plugin),
        facts(&format!("{version}, span-filter"))
    )
}

/// The time of the playhead and the duration of the preview, for a render of
/// `seconds`.
fn readout(seconds: f64) -> String {
    let [start, end] = [0.0, seconds].map(format_duration);
    format!("{READOUT_START}{start} / {end}")
}

/// A test root that shows the preview and the Plugins section.
fn development_root() -> Element {
    let input = use_context::<PluginsInput>();
    let loaded = use_signal(|| input.document.borrow_mut().take());
    let theme = use_signal(PreviewTheme::default);
    let rendered = preview::use_rendered(loaded, theme);
    let plugins = use_plugins(input.store, PluginLimits::default(), loaded);
    input.loaded.set(Some(loaded));
    rsx! {
        PreviewPane { loaded, rendered, transport: preview::use_transport(), theme }
        PluginsPanel { plugins, on_result: |_| {} }
    }
}

/// A window with the plugins of `store`, and with a document whose one filter is
/// the plugin [`NAME`] with its defaults.
async fn window_with_filter(store: PluginStore) -> (Window, Signal<Option<Document>>) {
    let mut document =
        Document::open(fixture(), Arc::new(crate::filters::registry())).expect("a document");
    document
        .editor
        .apply(Edit::AddFilter {
            index: 0,
            filter: plugin_filter(NAME, FilterOptions::new()),
        })
        .expect("an edit that applies");
    let input = PluginsInput::new(store, Some(document));
    let dom = VirtualDom::new(development_root).with_root_context(input.clone());
    let mut window = Window::of(dom);
    window.plugins_loaded().await;
    let loaded = input.loaded.take().expect("the root stored its signal");
    (window, loaded)
}

/// The render of the document of `loaded`.
fn render_of(window: &Window, loaded: Signal<Option<Document>>) -> Arc<Recording> {
    window.dom.in_runtime(|| {
        let document = loaded.peek();
        let editor = &document.as_ref().expect("a document").editor;
        editor.render().expect("the project renders")
    })
}

impl Window {
    /// Waits until the page holds `text`. The old plugin stays during a hot reload,
    /// thus the page never says that the plugins load.
    async fn reloads_until(&mut self, text: &str) {
        self.page_until(&format!("{text:?}"), |page| {
            assert!(!page.contains(LOADING), "{page}");
            page.contains(text)
        })
        .await;
    }
}

#[tokio::test]
async fn a_change_of_the_manifest_or_of_the_component_renders_the_project_again() {
    let home = Home::with_plugin();
    let folder = home.development("plugin");
    let (mut window, _) = window_with_filter(home.store_with(&["plugin"])).await;
    let page = window.html();
    assert!(page.contains(&readout(FIXTURE_DURATION / 2.0)), "{page}");
    assert!(page.contains(&row(NAME, "0.1.0")), "{page}");
    let path = format!("{FOLDER}{}", folder.display());
    assert!(page.contains(&path), "{page}");

    edit_manifest(&folder, |manifest| {
        manifest["version"] = "0.2.0".into();
        manifest["options"]["speed"]["default"] = 4.0.into();
    });
    window.reloads_until(&readout(FIXTURE_DURATION / 4.0)).await;
    window.reloads_until(&row(NAME, "0.2.0")).await;

    // This component answers the region with no change.
    fs::write(folder.join("plugin.wasm"), component_of(CONFORMANCE)).expect("the component");
    window.reloads_until(&readout(FIXTURE_DURATION)).await;
}

#[tokio::test]
async fn a_broken_change_keeps_the_old_plugin_and_shows_the_reason() {
    let home = Home::with_plugin();
    let folder = home.development("plugin");
    let (mut window, loaded) = window_with_filter(home.store_with(&["plugin"])).await;
    assert!(window.html().contains(&row(NAME, "0.1.0")));
    let before = render_of(&window, loaded);
    home.break_plugin();
    window.reloads_until(KEEPS).await;
    let page = window.html();
    assert!(page.contains("`nam`"), "{page}");
    assert!(page.contains(&row(NAME, "0.1.0")), "{page}");
    assert!(page.contains(&readout(FIXTURE_DURATION / 2.0)), "{page}");
    assert!(
        Arc::ptr_eq(&before, &render_of(&window, loaded)),
        "the same plugin gives the same render, thus no new render is necessary"
    );

    install_in(SPAN_FORM, &folder);
    edit_manifest(&folder, |manifest| manifest["name"] = NAME.into());
    window.reloads_until(&readout(FIXTURE_DURATION)).await;
    assert!(!window.html().contains(KEEPS), "{}", window.html());
}

#[tokio::test]
async fn the_list_shows_the_installed_plugin_whose_place_a_development_folder_takes() {
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let folder = home.development("plugin");
    install_in(SPAN_FORM, &folder);
    edit_manifest(&folder, |manifest| manifest["version"] = "9.0.0".into());
    let (mut window, _) = window_with_filter(home.store_with(&["plugin"])).await;
    let page = window.html();
    assert!(page.contains(&row("time-dilation", "9.0.0")), "{page}");
    assert!(page.contains(&format!("{REPLACES}0.1.0.")), "{page}");
    assert!(!page.contains(&row("time-dilation", "0.1.0")), "{page}");

    // The installed plugin gets its place back when the names are different.
    edit_manifest(&folder, |manifest| manifest["name"] = NAME.into());
    window.reloads_until(&row(NAME, "9.0.0")).await;
    let page = window.html();
    assert!(page.contains(&row("time-dilation", "0.1.0")), "{page}");
    assert!(!page.contains(REPLACES), "{page}");
}

#[tokio::test]
async fn two_development_folders_with_one_name_show_a_reason_that_names_both() {
    let home = Home::new(&[]);
    for folder in ["first", "second"] {
        install_in(SPAN_FORM, &home.development(folder));
    }
    let (mut window, _) = window_with_filter(home.store_with(&["first", "second"])).await;
    let page = window.html();
    for folder in ["first", "second"] {
        let failed = format!("{}{}", name(folder), facts("did not load"));
        assert!(page.contains(&failed), "{page}");
        // The two rows and the two reasons hold each path.
        let path = home.development(folder).display().to_string();
        assert!(page.matches(&format!("`{path}`")).count() == 2, "{page}");
        // Two folders can have the same last name, thus the row shows the path.
        assert!(page.contains(&format!("{FOLDER}{path}</p>")), "{page}");
    }
    edit_manifest(&home.development("second"), |manifest| {
        manifest["name"] = NAME.into();
    });
    window.reloads_until(&row(NAME, "0.1.0")).await;
    let page = window.html();
    assert!(page.contains(&row("time-dilation", "0.1.0")), "{page}");
    assert!(!page.contains("did not load"), "{page}");
}

/// Many builds delete their folder first. The watch of the old folder ends with it,
/// thus only a new watch finds the last change of this test.
#[tokio::test]
async fn a_folder_that_a_build_makes_again_still_reloads() {
    let home = Home::with_plugin();
    let folder = home.development("plugin");
    let (mut window, _) = window_with_filter(home.store_with(&["plugin"])).await;
    fs::remove_dir_all(&folder).expect("no folder");
    window.reloads_until(KEEPS).await;
    for version in ["0.2.0", "0.3.0"] {
        install_in(SPAN_FORM, &folder);
        edit_manifest(&folder, |manifest| {
            manifest["name"] = NAME.into();
            manifest["version"] = version.into();
        });
        window.reloads_until(&row(NAME, version)).await;
    }
    assert!(!window.html().contains(KEEPS), "{}", window.html());
}

/// An old version has the old limits, and the new limits are for each call.
#[tokio::test]
async fn new_limits_end_an_old_version_and_not_the_watch() {
    let home = Home::with_plugin();
    let mut window = Window::open(&Fakes::new().plugins(home.store_with(&["plugin"])));
    window.plugins_loaded().await;
    assert!(window.html().contains(&row(NAME, "0.1.0")));
    home.break_plugin();
    window.reloads_until(KEEPS).await;

    window.apply_limits(["1024", "20", "300"]);
    window.plugins_loaded().await;
    let page = window.html();
    assert!(!page.contains(&row(NAME, "0.1.0")), "{page}");
    assert!(page.contains(&facts("did not load")), "{page}");
    assert!(page.contains("`nam`"), "{page}");

    install_in(SPAN_FORM, &home.development("plugin"));
    window.reloads_until(&row("time-dilation", "0.1.0")).await;
}

/// The gate of `gated_host`: true when it is open.
static GATE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
/// The notice that a load waits at the gate.
static AT_THE_GATE: LazyLock<Notify> = LazyLock::new(Notify::new);

/// The host of the tests, after the open of the gate. Only one test uses the gate.
fn gated_host() -> Result<&'static nle_plugins::Host, &'static nle_plugins::HostError> {
    AT_THE_GATE.notify_one();
    let (open, opened) = &GATE;
    let mut open = open.lock().expect("the gate");
    while !*open {
        open = opened.wait(open).expect("the gate");
    }
    Ok(host())
}

/// The load read the files before the change, thus only a look after the load finds
/// the change.
#[tokio::test]
async fn a_change_during_a_load_applies_after_the_load() {
    let home = Home::with_plugin();
    let folder = home.development("plugin");
    let store = PluginStore::new(Some(home.plugins()), None, gated_host)
        .with_development(vec![folder.clone()]);
    let mut window = Window::open(&Fakes::new().plugins(store));
    window
        .until(AT_THE_GATE.notified(), PLUGIN_WORK_LIMIT)
        .await
        .expect("a load that asks for the host");

    // This watch is like the one of the editor, thus the editor knows the change
    // too before the gate opens.
    let mut watch = FolderWatch::new(vec![folder.clone()]);
    assert_eq!(watch.start().await, [""; 0]);
    edit_manifest(&folder, |manifest| manifest["version"] = "0.2.0".into());
    window
        .until(watch.changed(), PLUGIN_WORK_LIMIT)
        .await
        .expect("a change");
    let (open, opened) = &GATE;
    *open.lock().expect("the gate") = true;
    opened.notify_all();

    window.plugins_loaded().await;
    window.reloads_until(&row(NAME, "0.2.0")).await;
}

/// The watch of a folder needs the right to read each directory in it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_folder_that_has_no_watch_shows_the_problem() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::with_plugin();
    let locked = home.development("plugin").join("locked");
    fs::create_dir(&locked).expect("a directory");
    let set_mode = |mode| {
        fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).expect("the rights");
    };
    set_mode(0o000);
    if fs::read_dir(&locked).is_ok() {
        // The user root reads each directory, thus this problem cannot occur.
        return;
    }
    let mut window = Window::open(&Fakes::new().plugins(home.store_with(&["plugin"])));
    window.plugins_loaded().await;
    let start = format!(
        "cannot watch the development folder {}",
        home.development("plugin").display()
    );
    window.reloads_until(&start).await;
    let page = window.html();
    set_mode(0o700);
    assert!(page.contains(&row(NAME, "0.1.0")), "{page}");
    assert!(page.contains("start the editor again"), "{page}");
}

#[test]
fn the_editor_of_the_user_gets_the_development_folders() {
    let folders = vec![PathBuf::from("/build/日本語"), PathBuf::from("/build/b")];
    let services = Services::desktop(folders.clone());
    assert_eq!(services.plugins.development(), folders);
}

/// The form reads the manifest again after a hot reload.
#[tokio::test]
async fn the_filter_form_takes_the_new_options_and_the_new_limits_of_a_plugin() {
    let home = Home::new(&[]);
    let folder = home.development("plugin");
    install_in(EVENT_FORM, &folder);
    let fakes = fakes_with_recording().plugins(home.store_with(&["plugin"]));
    let mut window = window_with_recording(&fakes).await;
    window.plugins_loaded().await;
    let page = window.html();
    assert!(page.contains("Grid step (seconds)"), "{page}");
    assert!(page.contains("min=\"0.01\""), "{page}");
    let widgets = window.listeners["input"].len();

    edit_manifest(&folder, |manifest| {
        manifest["options"]["seconds"]["label"] = "Step".into();
        manifest["options"]["seconds"]["min"] = 0.05.into();
    });
    window.reloads_until("min=\"0.05\"").await;
    assert!(!window.html().contains("Grid step (seconds)"));
    // A widget that stays keeps a value that the webview changed for its old
    // limits, thus the option has a new widget.
    assert_eq!(window.listeners["input"].len(), widgets + 1);
}
