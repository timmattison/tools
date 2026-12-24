//! The renderers of the window: the Renderers panel, and the two notices that a
//! renderer applies to a video export only. Issue #812.
//!
//! The preview draws in the webview and has no frame, thus it runs no renderer.
//! The panel asks the renderers for the check that an export makes before its
//! first frame, thus a person sees a refusal before the export.

use dioxus::prelude::*;

use super::plugin_form::{use_panel, PluginList};
use super::plugins::Plugins;
use super::Document;

/// The text of the notice of the preview.
const PREVIEW_NOTICE: &str =
    "The preview does not show the renderers of the project. They draw on \
                              an MP4 or GIF export only.";
/// The text of the notice of the export bar.
const EXPORT_NOTICE: &str = "The renderers of the project apply to MP4 and GIF only.";

/// Whether the project of `document` has a renderer.
fn has_renderer(document: Option<&Document>) -> bool {
    document.is_some_and(|open| !open.editor.project().renderers.is_empty())
}

/// The notice of the preview. It shows nothing for a project with no renderer.
#[component]
pub(super) fn PreviewNotice(loaded: Signal<Option<Document>>) -> Element {
    rsx! {
        if has_renderer(loaded.read().as_ref()) {
            p { class: "preview-notice", role: "status", {PREVIEW_NOTICE} }
        }
    }
}

/// The notice of the export bar, for a kind of file that takes no renderer. It
/// shows nothing for a project with no renderer.
#[component]
pub(super) fn ExportNotice(loaded: Signal<Option<Document>>) -> Element {
    rsx! {
        if has_renderer(loaded.read().as_ref()) {
            span { class: "export-notice", role: "status", {EXPORT_NOTICE} }
        }
    }
}

/// The Renderers panel: the form of the renderer plugins, and one row for each
/// renderer of the project, in the order in which they draw. A row also shows the
/// reason why an export refuses its renderer. `on_result` gets the outcome of each
/// edit of the project, and such a refusal is no outcome.
#[component]
pub(super) fn RenderersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    use_panel(PluginList::Renderers, loaded, plugins).view(on_result, |index| {
        let refusal = loaded.read().as_ref().and_then(|open| {
            let renderer = open.editor.project().renderers.get(index)?;
            plugins.refusal(renderer)
        });
        rsx! {
            if let Some(reason) = refusal {
                p { class: "plugin-failure plugin-text", role: "status", "{reason}" }
            }
        }
    })
}
