//! The install of a plugin from a URL, in the Plugins section.
//!
//! The form has one step after the other: the field for the URL, the download,
//! the facts of the plugin with the question, and the install. Only a click on
//! Install Plugin writes a file.

use dioxus::core::Task;
use dioxus::prelude::*;

use super::super::history::keep_keys_in_field;
use super::super::plugin_form::default_text;
use super::super::report;
use super::Plugins;
use crate::plugins::install::Download;

/// The hint of the form.
const INSTALL_HINT: &str = "Installs a plugin from the https URL of its plugin.json, or updates \
     the plugin that came from that URL. The editor shows the plugin before it installs it.";
/// The label of the field for the URL.
const URL_LABEL: &str = "Plugin URL";
/// The text of the button that downloads the plugin.
const DOWNLOAD_LABEL: &str = "Download Plugin";
/// The text of the button that stops a download or refuses the plugin.
const CANCEL_LABEL: &str = "Cancel";
/// The text of the button that accepts the plugin.
const INSTALL_LABEL: &str = "Install Plugin";
/// The text during the download.
const DOWNLOADING: &str = "The editor downloads the plugin now.";
/// The text during the install.
const INSTALLING: &str = "The editor installs the plugin now.";
/// The text for a plugin with no option.
const NO_OPTIONS: &str = "The plugin has no options.";
/// The text before the list of the options.
const OPTIONS_HEADING: &str = "The options and their defaults:";
/// The start of the message for a plugin that does not install.
const INSTALL_FAILED_PREFIX: &str = "Failed to install the plugin";

/// The step of an install.
#[derive(Default)]
pub(super) enum Step {
    /// The form waits for a URL.
    #[default]
    Idle,
    /// The download runs in this task.
    Downloading(Task),
    /// The person reads the facts of the plugin.
    Offered(Box<Download>),
    /// The person accepted the plugin.
    Installing,
}

impl Plugins {
    /// Downloads the plugin of the manifest at `url`, and shows its facts.
    /// `on_result` gets the outcome.
    fn download(mut self, url: String, on_result: EventHandler<Result<(), String>>) {
        let store = self.store.peek().clone();
        let task = spawn(async move {
            let outcome = store.download(&url).await.map(|download| {
                self.step.set(Step::Offered(Box::new(download)));
            });
            if outcome.is_err() {
                self.step.set(Step::Idle);
            }
            let outcome = outcome.map_err(|error| error.to_string());
            report(on_result, INSTALL_FAILED_PREFIX, outcome);
        });
        self.step.set(Step::Downloading(task));
    }

    /// Installs the plugin that the form shows, and loads the plugins again.
    /// `on_result` gets the outcome.
    fn install(mut self, on_result: EventHandler<Result<(), String>>) {
        let offered = matches!(*self.step.peek(), Step::Offered(_));
        if !offered || self.installed.peek().is_none() {
            return;
        }
        let Step::Offered(download) = self.step.replace(Step::Installing) else {
            return;
        };
        let store = self.store.peek().clone();
        let limits = *self.limits.peek();
        spawn(async move {
            let outcome = store.install(*download, limits).await;
            let installed = outcome.is_ok();
            let outcome = outcome.map_err(|error| error.to_string());
            report(on_result, INSTALL_FAILED_PREFIX, outcome);
            if !installed {
                self.step.set(Step::Idle);
                return;
            }
            // A reload that runs gives its plugins first, thus none of them gets
            // lost. The step stays until then, thus no other load starts.
            let turn = self.take_turn().await;
            self.step.set(Step::Idle);
            let old = self.clear();
            self.load_in(turn, old).await;
        });
    }

    /// Stops a download, or refuses the plugin that the form shows. Nothing is on
    /// the disk.
    fn cancel_install(mut self) {
        if let Step::Downloading(task) = *self.step.peek() {
            task.cancel();
        }
        self.step.set(Step::Idle);
    }
}

/// The form of an install. `on_result` gets the outcome of each download and of
/// each install.
#[component]
pub(super) fn InstallForm(
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut url = use_signal(String::new);
    let step = plugins.step.read();
    let idle = matches!(*step, Step::Idle);
    rsx! {
        p { class: "edit-hint", {INSTALL_HINT} }
        label { class: "edit-field",
            {URL_LABEL}
            input {
                r#type: "text",
                disabled: !idle,
                value: "{url}",
                oninput: move |event| url.set(event.value()),
                onkeydown: keep_keys_in_field,
            }
        }
        button {
            disabled: !idle,
            onclick: move |_| {
                // The webview sends no click to a disabled button, but a second
                // download must not take the place of the first one.
                if matches!(*plugins.step.peek(), Step::Idle) {
                    plugins.download(url.peek().clone(), on_result);
                }
            },
            {DOWNLOAD_LABEL}
        }
        match &*step {
            Step::Idle => rsx! {},
            Step::Downloading(_) => rsx! {
                p { class: "edit-hint", role: "status", {DOWNLOADING} }
                button { onclick: move |_| plugins.cancel_install(), {CANCEL_LABEL} }
            },
            Step::Offered(download) => rsx! {
                {offer(download)}
                div { class: "edit-buttons",
                    button {
                        disabled: plugins.is_loading(),
                        onclick: move |_| plugins.install(on_result),
                        {INSTALL_LABEL}
                    }
                    button { onclick: move |_| plugins.cancel_install(), {CANCEL_LABEL} }
                }
            },
            Step::Installing => rsx! {
                p { class: "edit-hint", role: "status", {INSTALLING} }
            },
        }
    }
}

/// The facts of a plugin that waits for the consent of the person. The person
/// does not trust the author yet, thus the facts that the editor finds come
/// before each text of the author, and [`one_line`] shows each of those texts.
fn offer(download: &Download) -> Element {
    let manifest = download.manifest();
    let options = manifest.options();
    let facts = [
        ("Size", format!("{} bytes", download.component().len())),
        ("SHA-256", download.sha256().to_owned()),
        ("Source", download.source().as_str().to_owned()),
    ];
    rsx! {
        div { class: "plugin", role: "status",
            span { class: "plugin-name", "{manifest.name()}" }
            span { class: "plugin-facts", "{manifest.version()}, {manifest.plugin_type()}" }
            for (label , value) in facts {
                p { key: "{label}", class: "plugin-text", "{label}: {value}" }
            }
            p { class: "plugin-author-text", {one_line(manifest.description())} }
            if options.is_empty() {
                p { {NO_OPTIONS} }
            } else {
                p { {OPTIONS_HEADING} }
                ul { class: "plugin-offer-options plugin-author-text",
                    for option in options {
                        li { key: "{option.key()}",
                            {one_line(&format!("{}: {}", option.label(), default_text(option)))}
                        }
                    }
                }
            }
        }
    }
}

/// The `text` of an author with no line break, in the order of its characters.
/// Each control character, each line or paragraph separator (U+2028, U+2029),
/// and each bidirectional control (U+202A thru U+202E, U+2066 thru U+2069) shows
/// as its escape, for example `\n` or `\u{202e}`. Each other character stays.
fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control()
            || matches!(character, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            line.extend(character.escape_default());
        } else {
            line.push(character);
        }
    }
    line
}
