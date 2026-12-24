//! The install of a plugin from a URL, in the Plugins section.

use dioxus::prelude::*;

use super::super::history::keep_keys_in_field;
use super::Plugins;

/// The label of the field for the URL.
const URL_LABEL: &str = "Plugin URL";
/// The text of the button that downloads the plugin.
const DOWNLOAD_LABEL: &str = "Download Plugin";

/// The form of an install.
#[component]
pub(super) fn InstallForm(
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let _ = (plugins, on_result);
    let mut url = use_signal(String::new);
    rsx! {
        label { class: "edit-field",
            {URL_LABEL}
            input {
                r#type: "text",
                value: "{url}",
                oninput: move |event| url.set(event.value()),
                onkeydown: keep_keys_in_field,
            }
        }
        button { onclick: |_| {}, {DOWNLOAD_LABEL} }
    }
}
