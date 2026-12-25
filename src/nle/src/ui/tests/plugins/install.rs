//! Tests of the install of a plugin from a URL, from the field to the plugins
//! directory. Each test has a local `https` server of its own.

use super::*;
use crate::plugins::fixtures::https::{HttpsServer, Reply};
use crate::plugins::fixtures::{component_of, edit_manifest, manifest_of, EVENT_FORM};

/// The path of the manifest on the server.
const MANIFEST: &str = "/grid/plugin.json";
/// The path of the component on the server.
const COMPONENT: &str = "/grid/plugin.wasm";
/// The name of the plugin of the server.
const GRID: &str = "snap-to-grid";
/// The text during the download.
const DOWNLOAD_RUNS: &str = "The editor downloads the plugin now.";
/// The text during the trial load and the renames.
const INSTALL_RUNS: &str = "The editor installs the plugin now.";
/// The text of the button that starts the download.
const DOWNLOAD_PLUGIN: &str = "Download Plugin";
/// The text of the button that accepts the plugin.
const INSTALL_PLUGIN: &str = "Install Plugin";
/// The start of the banner for a plugin that does not install.
const INSTALL_FAILED: &str = "Failed to install the plugin: ";

/// A server with the example plugin of the event form at `version`.
async fn grid_server(version: &str) -> HttpsServer {
    let server = HttpsServer::start().await;
    serve_grid(&server, version);
    server
}

fn serve_grid(server: &HttpsServer, version: &str) {
    let mut manifest = manifest_of(EVENT_FORM);
    manifest["version"] = version.into();
    server.serve(MANIFEST, Reply::File(manifest.to_string().into_bytes()));
    server.serve(COMPONENT, Reply::File(component_of(EVENT_FORM)));
}

impl Home {
    /// The window of the app, which trusts the certificate of `server`.
    fn open_with(&self, server: &HttpsServer) -> Window {
        let store = self.store().with_downloader(server.downloader());
        Window::open(&Fakes::new().plugins(store))
    }

    /// The name of each file and folder in the plugins directory.
    fn plugin_names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.plugins())
            .expect("the plugins directory")
            .map(|entry| entry.expect("an entry").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Window {
    /// Writes `url` into the field, and clicks Download Plugin.
    fn start_download(&mut self, url: &str) {
        let field = self.listeners["input"][LIMIT_INPUTS];
        self.type_into(field, url);
        self.click(self.download_plugin_button());
        let page = self.html();
        assert!(page.contains(DOWNLOAD_RUNS), "{page}");
        assert!(self.button_is_disabled(DOWNLOAD_PLUGIN), "{page}");
    }

    /// Downloads the plugin at `url`, and waits for the end of the download.
    async fn download_plugin(&mut self, url: &str) {
        self.start_download(url);
        self.gone(DOWNLOAD_RUNS).await;
    }

    /// Makes sure that the form waits for the next URL.
    fn assert_no_offer(&self) {
        let page = self.html();
        for text in [DOWNLOAD_RUNS, INSTALL_PLUGIN, INSTALL_RUNS] {
            assert!(!page.contains(text), "{text}: {page}");
        }
        assert!(!self.button_is_disabled(DOWNLOAD_PLUGIN), "{page}");
    }

    /// The Install Plugin button and the Cancel button of the newest render.
    fn offer_buttons(&self) -> [ElementId; 2] {
        let page = self.html();
        assert!(page.contains(INSTALL_PLUGIN), "{page}");
        self.newest[..].try_into().expect("two buttons")
    }

    /// Accepts the plugin, and waits for the end of the install and of the load
    /// after it.
    async fn accept_plugin(&mut self) {
        let [install, _] = self.offer_buttons();
        self.click(install);
        let page = self.html();
        assert!(page.contains(INSTALL_RUNS), "{page}");
        assert!(self.button_is_disabled(APPLY_LIMITS), "{page}");
        self.gone(INSTALL_RUNS).await;
        self.plugins_loaded().await;
    }
}

#[tokio::test]
async fn a_person_sees_the_facts_of_a_plugin_and_installs_it() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;

    let component = component_of(EVENT_FORM);
    let page = window.html();
    for text in [
        name(GRID),
        facts("1.0.0, filter"),
        "Moves each event to the nearest step of a time grid".to_owned(),
        "Grid step (seconds): 0.1".to_owned(),
        format!("{} bytes", component.len()),
        sha256_of(&component),
        server.url(MANIFEST),
    ] {
        assert!(page.contains(&text), "no {text} in {page}");
    }
    assert_eq!(home.plugin_names(), ["dilation"], "no consent, no file");

    window.accept_plugin().await;
    assert_eq!(home.plugin_names(), [".nle-lock", "dilation", GRID]);
    window.assert_no_offer();
    let page = window.html();
    assert!(page.contains(&name(GRID)), "{page}");
    assert!(page.contains(&name("time-dilation")), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
}

/// The SHA-256 of `bytes`, as a person compares it with the one of the author.
fn sha256_of(bytes: &[u8]) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(bytes))
}

/// The person does not trust the author of the plugin yet. Thus no text of the
/// author can draw a line with the form of a fact that the editor found, change
/// the order of its characters, or come before those facts. A long text wraps,
/// and the border at the left of each of its lines shows whose text it is.
#[tokio::test]
async fn no_text_of_the_author_looks_like_a_fact_of_the_editor() {
    // Each character that the confirmation shows as an escape, and its escape.
    let escapes = [
        ('\n', r"\n"),
        ('\r', r"\r"),
        ('\t', r"\t"),
        ('\0', r"\u{0}"),
        ('\u{1b}', r"\u{1b}"),
        ('\u{85}', r"\u{85}"),
        ('\u{2028}', r"\u{2028}"),
        ('\u{2029}', r"\u{2029}"),
        ('\u{202a}', r"\u{202a}"),
        ('\u{202e}', r"\u{202e}"),
        ('\u{2066}', r"\u{2066}"),
        ('\u{2069}', r"\u{2069}"),
    ];
    let mut label = "日本語 👩‍💻 café".to_owned();
    let mut shown_label = label.clone();
    for (character, escape) in escapes {
        label = format!("{label}{character}SHA-256: 00");
        shown_label = format!("{shown_label}{escape}SHA-256: 00");
    }
    let mut manifest = manifest_of(EVENT_FORM);
    manifest["description"] = "safe \u{202e}txt.exe 🎉".into();
    manifest["options"]["text"] = serde_json::json!({
        "type": "string",
        "label": label,
        "default": "a\nSource: https://trusted.example/plugin.json",
    });
    let server = HttpsServer::start().await;
    server.serve(MANIFEST, Reply::File(manifest.to_string().into_bytes()));
    server.serve(COMPONENT, Reply::File(component_of(EVENT_FORM)));
    let home = Home::new(&[]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;

    let page = window.html();
    let option = format!(r"{shown_label}: a\nSource: https://trusted.example/plugin.json");
    let description = r"safe \u{202e}txt.exe 🎉";
    for text in [option.as_str(), description] {
        assert!(page.contains(text), "no {text} in {page}");
    }
    // The style sheet of the page has line breaks of its own, thus this check
    // reads only the confirmation.
    let confirmation = page
        .split_once(r#"<div class="plugin" role="status">"#)
        .and_then(|(_, rest)| rest.split_once(r#"<div class="edit-buttons">"#))
        .map(|(confirmation, _)| confirmation)
        .unwrap_or_else(|| panic!("no confirmation in {page}"));
    for (character, escape) in escapes {
        assert!(
            !confirmation.contains(character),
            "a raw {escape} in {confirmation}"
        );
    }

    for element in [
        format!(r#"<p class="plugin-author-text">{description}</p>"#),
        r#"<ul class="plugin-offer-options plugin-author-text">"#.to_owned(),
    ] {
        assert!(
            confirmation.contains(&element),
            "no {element} in {confirmation}"
        );
    }
    for label in ["Size", "SHA-256", "Source"] {
        let fact = format!(r#"<p class="plugin-text">{label}: "#);
        assert!(confirmation.contains(&fact), "no {fact} in {confirmation}");
    }
    let of_author = rule_body(".plugin-author-text");
    for declaration in ["border-left: 2px solid", "padding-left:"] {
        assert!(
            of_author.contains(declaration),
            "no {declaration} in .plugin-author-text: {of_author}"
        );
    }
    let of_editor = rule_body(".plugin-text");
    for property in ["border", "padding"] {
        assert!(
            !of_editor.contains(property),
            "{property} in .plugin-text: {of_editor}"
        );
    }
    // This rule comes later in the sheet and is on the same list, thus a border
    // in it replaces the border of the text of the author.
    let of_options = rule_body(".plugin-offer-options");
    assert!(
        !of_options.contains("border"),
        "border in .plugin-offer-options: {of_options}"
    );

    let position = |text: &str| {
        page.find(text)
            .unwrap_or_else(|| panic!("no {text} in {page}"))
    };
    let component = component_of(EVENT_FORM);
    // The field for the URL holds the URL too, thus the label of the fact is a
    // part of the text of the source.
    for fact in [
        format!("{} bytes", component.len()),
        sha256_of(&component),
        format!("Source: {}", server.url(MANIFEST)),
    ] {
        for of_author in [description, shown_label.as_str()] {
            assert!(
                position(&fact) < position(of_author),
                "{fact} comes after {of_author} in {page}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_shows_the_same_facts_and_replaces_the_plugin() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    window.accept_plugin().await;

    serve_grid(&server, "2.0.0");
    window.download_plugin(&server.url(MANIFEST)).await;
    let page = window.html();
    assert!(page.contains(&facts("1.0.0, filter")), "{page}");
    assert!(page.contains(&facts("2.0.0, filter")), "{page}");
    window.accept_plugin().await;
    let page = window.html();
    assert!(!page.contains(&facts("1.0.0, filter")), "{page}");
    assert!(page.contains(&facts("2.0.0, filter")), "{page}");
    assert_eq!(home.plugin_names(), [".nle-lock", GRID]);
}

#[tokio::test]
async fn a_refusal_of_the_person_writes_nothing() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[]);
    fs::remove_dir(home.plugins()).expect("an empty directory");
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    let [_, cancel] = window.offer_buttons();
    window.click(cancel);
    window.settle().await;

    window.assert_no_offer();
    let page = window.html();
    assert!(!page.contains(&name(GRID)), "{page}");
    assert!(!page.contains("role=\"alert\""), "{page}");
    assert!(!home.plugins().exists(), "the refusal makes no directory");
}

#[tokio::test]
async fn a_failed_download_shows_the_reason_and_writes_nothing() {
    let server = grid_server("1.0.0").await;
    let limit = 64 * 1024 * 1024;
    let cases = [
        ("/absent/plugin.json", Reply::Silence, "404 Not Found"),
        (MANIFEST, Reply::NoEnd, "has more than 67108864 bytes"),
        (
            MANIFEST,
            Reply::File(vec![0; limit + 1]),
            "has more than 67108864 bytes",
        ),
    ];
    for (path, component, reason) in cases {
        server.serve(COMPONENT, component);
        let home = Home::new(&[]);
        let mut window = home.open_with(&server);
        window.plugins_loaded().await;
        window.download_plugin(&server.url(path)).await;
        let banner = window.banner();
        assert!(banner.starts_with(INSTALL_FAILED), "{banner}");
        assert!(banner.contains(reason), "{banner}");
        window.assert_no_offer();
        assert_eq!(home.plugin_names(), [""; 0]);

        // The next download that ends well removes the banner.
        serve_grid(&server, "1.0.0");
        window.download_plugin(&server.url(MANIFEST)).await;
        let page = window.html();
        assert!(!page.contains("role=\"alert\""), "{page}");
        assert!(page.contains(INSTALL_PLUGIN), "{page}");
    }
}

/// The server never answers, thus only the button ends the download. The end of
/// the connection proves that no download continues behind the window.
#[tokio::test]
async fn a_person_can_cancel_a_download() {
    let server = HttpsServer::start().await;
    server.serve(MANIFEST, Reply::Silence);
    let home = Home::new(&[]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.start_download(&server.url(MANIFEST));
    let asked = window.until(server.silent(), PLUGIN_WORK_LIMIT).await;
    asked.expect("the request of the manifest");
    let [cancel] = window.newest[..] else {
        panic!("the download made the buttons {:?}", window.newest)
    };
    window.click(cancel);
    let closed = window
        .until(server.silence_ended(), PLUGIN_WORK_LIMIT)
        .await;
    closed.expect("the end of the connection");
    window.assert_no_offer();
    assert!(!window.html().contains("role=\"alert\""));
    assert_eq!(home.plugin_names(), [""; 0]);
}

/// Decision D-813-1. The editor asks for no component, because the manifest is
/// sufficient for the refusal.
#[tokio::test]
async fn a_plugin_of_a_different_source_is_refused_before_its_download() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[("by-hand", EVENT_FORM)]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    let banner = window.banner();
    assert!(banner.starts_with(INSTALL_FAILED), "{banner}");
    let folder = home.plugins().join("by-hand").display().to_string();
    assert!(banner.contains(&folder), "{banner}");
    assert!(banner.contains("a person put it there"), "{banner}");
    assert_eq!(server.requests(), [MANIFEST]);
    assert_eq!(home.plugin_names(), ["by-hand"]);
}

/// Decision D-813-2.
#[tokio::test]
async fn a_plugin_that_does_not_load_keeps_the_old_copy() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    window.accept_plugin().await;

    serve_grid(&server, "2.0.0");
    server.serve(COMPONENT, Reply::File(b"not a component".to_vec()));
    window.download_plugin(&server.url(MANIFEST)).await;
    window.accept_plugin().await;
    let banner = window.banner();
    assert!(banner.starts_with(INSTALL_FAILED), "{banner}");
    assert!(
        banner.contains("is not a usable WASM component"),
        "{banner}"
    );
    let page = window.html();
    assert!(page.contains(&facts("1.0.0, filter")), "{page}");
    assert!(!page.contains(&facts("2.0.0, filter")), "{page}");
    assert_eq!(home.plugin_names(), [".nle-lock", GRID]);
}

/// A load and an install must not run together, because the load reads the
/// folders that the install renames.
#[tokio::test]
async fn an_install_waits_for_the_end_of_a_load() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[("dilation", SPAN_FORM)]);
    let mut window = home.open_with(&server);
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    let [install, _] = window.offer_buttons();
    window.apply_limits(["1024", "20", "300"]);
    assert!(window.html().contains(LOADING), "{}", window.html());
    assert!(window.button_is_disabled(INSTALL_PLUGIN));
    window.click(install);
    assert!(!window.html().contains(INSTALL_RUNS), "during a load");
    window.plugins_loaded().await;
    assert!(!window.button_is_disabled(INSTALL_PLUGIN));
    window.click(install);
    window.gone(INSTALL_RUNS).await;
    window.plugins_loaded().await;
    assert!(window.html().contains(&name(GRID)), "{}", window.html());
}

/// The load after an install has the same limits, thus an old version of a
/// development plugin still obeys them.
#[tokio::test]
async fn an_install_keeps_the_old_version_of_a_development_plugin() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[]);
    let folder = home.0.path().join("development");
    install_in(SPAN_FORM, &folder);
    let store = home
        .store()
        .with_downloader(server.downloader())
        .with_development(vec![folder.clone()]);
    let mut window = Window::open(&Fakes::new().plugins(store));
    window.plugins_loaded().await;
    fs::write(folder.join("plugin.json"), "not JSON").expect("the manifest");
    let kept = "not a JSON object";
    window.page_until(kept, |page| page.contains(kept)).await;

    window.download_plugin(&server.url(MANIFEST)).await;
    window.accept_plugin().await;
    let page = window.html();
    for text in [&name(GRID), &name("time-dilation"), kept] {
        assert!(page.contains(text), "no {text} in {page}");
    }
}

/// A reload can run at the end of an install. Its version is then the last one that
/// loaded, thus the load after the install keeps it when the newest files are broken.
#[tokio::test]
async fn an_install_keeps_the_version_of_a_reload_that_runs_at_its_end() {
    static GATE: Gate = Gate::new();
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[]);
    let folder = home.0.path().join("development");
    install_in(SPAN_FORM, &folder);
    let store = PluginStore::new(Some(home.plugins()), None, || GATE.host())
        .with_downloader(server.downloader())
        .with_development(vec![folder.clone()]);
    let mut window = Window::open(&Fakes::new().plugins(store));
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    let [install, _] = window.offer_buttons();
    // The end of the install removes this banner, thus it shows that end.
    window.apply_limits(["1024", "0", "300"]);
    assert!(window.banner().starts_with(LIMITS_FAILED));

    let held = GATE.hold_next();
    edit_manifest(&folder, |manifest| manifest["version"] = "0.2.0".into());
    window.holds_a_load(&GATE).await;
    fs::write(folder.join("plugin.json"), "not JSON").expect("the manifest");
    window.click(install);
    window.gone("role=\"alert\"").await;
    drop(held);

    window.gone(INSTALL_RUNS).await;
    window.plugins_loaded().await;
    let page = window.html();
    let kept = facts("0.2.0, span-filter");
    for text in [&name(GRID), &kept, "not a JSON object"] {
        assert!(page.contains(text), "no {text} in {page}");
    }
}

/// The editor finds the problem before it asks the server.
#[tokio::test]
async fn a_system_with_no_data_directory_downloads_nothing() {
    let server = grid_server("1.0.0").await;
    let store = PluginStore::new(None, None, || panic!("no plugin needs the host"))
        .with_downloader(server.downloader());
    let mut window = Window::open(&Fakes::new().plugins(store));
    window.plugins_loaded().await;
    window.type_into(
        window.listeners["input"][LIMIT_INPUTS],
        &server.url(MANIFEST),
    );
    window.click(window.download_plugin_button());
    window.gone(DOWNLOAD_RUNS).await;
    window.settle().await;
    let banner = window.banner();
    assert!(banner.starts_with(INSTALL_FAILED), "{banner}");
    assert!(banner.contains("Set the variable HOME"), "{banner}");
    assert_eq!(server.requests(), [""; 0]);
    window.assert_no_offer();
}

#[tokio::test]
async fn a_panic_during_an_install_leaves_no_folder_and_the_form_works_again() {
    let server = grid_server("1.0.0").await;
    let home = Home::new(&[]);
    let store = PluginStore::new(Some(home.plugins()), None, || panic!("the host panics"))
        .with_downloader(server.downloader());
    let mut window = Window::open(&Fakes::new().plugins(store));
    window.plugins_loaded().await;
    window.download_plugin(&server.url(MANIFEST)).await;
    window.accept_plugin().await;
    let banner = window.banner();
    assert!(banner.starts_with(INSTALL_FAILED), "{banner}");
    assert!(banner.contains("a bug in the editor"), "{banner}");
    window.assert_no_offer();
    assert_eq!(home.plugin_names(), [".nle-lock"]);
}
