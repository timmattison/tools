//! The Plugins section of the properties panel, and the plugins of the window.
//!
//! The section shows each plugin that loaded with its log, each folder that did
//! not load with its reason, the form of the `install` module, and the limits of
//! one call. The window shows it with no open recording too.
//!
//! The plugins load in the background, thus the window opens at once, also when
//! the start code of a plugin runs to its limit. A change of the limits and an
//! install load the plugins again. After each load, the editor of the open
//! document gets the new filters and the new renderers.
//!
//! A change of the files of a development folder loads the plugin of that folder,
//! and each development plugin whose last load failed for a cause that is not in
//! its files. The old plugins stay during that load, and also after it when the
//! new files do not load.

use std::path::Path;
use std::slice;
use std::sync::Arc;

use dioxus::prelude::*;
use nle_plugins::{LogSource, Manifest, PluginLog};
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::history::keep_keys_in_field;
use super::plugin_form::PluginList;
use super::{report, Document};
use crate::analysis::AnalyzerRegistry;
use crate::error::NleError;
use crate::pipeline::FilterRegistry;
use crate::plugins::development::{DevelopmentFolder, FolderWatch};
use crate::plugins::directory::{folder_name, InstalledPlugins};
use crate::plugins::store::PluginStore;
use crate::plugins::LoadedPlugin;
use crate::renderers::RendererRegistry;
use crate::settings::{PluginLimits, Settings};
use crate::types::{AppliedRenderer, LoadedRecording};

mod install;
use install::{InstallForm, Step};

/// The heading of the section.
const PLUGINS_HEADING: &str = "Plugins";
/// The text of the section while the plugins load.
const LOADING_PLUGINS: &str = "The plugins load now.";
/// The text of the section when the plugins directory holds no plugin.
const NO_PLUGIN: &str = "The directory holds no plugin.";
/// The hint about the development folders.
const DEVELOPMENT_HINT: &str = "The editor watches each development folder. After a change of the \
     manifest or the component, it loads the plugin again.";
/// The text before the path of a development folder.
const DEVELOPMENT_FOLDER: &str = "Development folder:";
/// The start of the text for a plugin in the place of an installed one. The
/// version comes after it.
const REPLACES: &str = "It takes the place of the installed plugin with the same name, version";
/// The fact before the reason of a change that does not load.
const KEEPS_OLD: &str = "The files in the folder do not load, thus the editor keeps the last \
     version that loaded.";
/// The fact after the name of a folder that did not load.
const DID_NOT_LOAD: &str = "did not load";
/// The text of the button that shows the log of a plugin.
const SHOW_LOG_LABEL: &str = "Show Log";
/// The text of the button that hides the log of a plugin.
const HIDE_LOG_LABEL: &str = "Hide Log";
/// The text of a log with no line.
const EMPTY_LOG: &str = "The plugin wrote nothing.";
/// The label of the field for the memory of one call.
const MEMORY_LABEL: &str = "Memory (MiB)";
/// The label of the field for the work of one call.
const FUEL_LABEL: &str = "Work (billion units of fuel)";
/// The label of the field for the time of one call.
const DEADLINE_LABEL: &str = "Time (s)";
/// The text of the button that applies the limits.
const APPLY_LIMITS_LABEL: &str = "Apply Limits";
/// The start of the message for limits that do not apply.
const LIMITS_FAILED_PREFIX: &str = "Failed to change the limits of the plugins";

/// The plugins of the window. A copy is the same state.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Plugins {
    store: Signal<PluginStore>,
    /// The open document, whose editor gets the filters and the renderers of each
    /// load.
    document: Signal<Option<Document>>,
    /// The result of the last load, or `None` while a load runs.
    installed: Signal<Option<Installed>>,
    /// The limits of one call.
    limits: Signal<PluginLimits>,
    /// The step of the install from a URL.
    step: Signal<Step>,
    /// The turn of a load. A load of all plugins and a load of the development
    /// folders do not run together, thus an old result never replaces a new one.
    turn: Signal<Arc<Mutex<()>>>,
    /// The reason for each development folder whose watch failed.
    unwatched: Signal<Vec<String>>,
}

/// The result of one load.
struct Installed {
    plugins: InstalledPlugins,
    /// The analyzers of `plugins`. Each load makes one new registry, thus the
    /// analyzers run again after a load.
    analyzers: Arc<AnalyzerRegistry>,
    /// The renderers of `plugins`.
    renderers: Arc<RendererRegistry>,
}

/// The plugins of `store`. The first render starts their load and the watch of the
/// development folders. Each call of a plugin gets `limits`.
pub(super) fn use_plugins(
    store: PluginStore,
    limits: PluginLimits,
    document: Signal<Option<Document>>,
) -> Plugins {
    let plugins = Plugins {
        store: use_signal(|| store),
        document,
        installed: use_signal(|| None),
        limits: use_signal(|| limits),
        step: use_signal(Step::default),
        turn: use_signal(Arc::default),
        unwatched: use_signal(Vec::new),
    };
    use_hook(|| {
        spawn(plugins.load(Vec::new()));
        if !plugins.store.peek().development().is_empty() {
            spawn(plugins.follow_development());
        }
    });
    plugins
}

impl Plugins {
    /// Opens a document of `recording` with the filters and the renderers of the
    /// last load. A document that opens while a load runs gets the plugins at the
    /// end of that load.
    ///
    /// # Errors
    /// Returns the errors of `Document::open`.
    pub(super) fn open(self, recording: LoadedRecording) -> Result<Document, NleError> {
        let mut document = Document::open(recording, self.registry())?;
        if let Some(installed) = &*self.installed.peek() {
            let renderers = Arc::clone(&installed.renderers);
            document.editor.set_renderers(renderers);
        }
        Ok(document)
    }

    /// Each built-in filter, and each filter plugin of the last load.
    pub(super) fn registry(self) -> Arc<FilterRegistry> {
        let installed = self.installed.peek();
        Arc::new(
            installed
                .as_ref()
                .map_or_else(crate::filters::registry, |installed| {
                    installed.plugins.registry()
                }),
        )
    }

    /// The manifest of each plugin of the last load that belongs to `list`: those of
    /// the development folders, and then the others in the order of the folder names.
    /// There is none while a load runs. A component that calls this function renders
    /// again at the end of a load.
    pub(super) fn manifests(self, list: PluginList) -> Vec<Manifest> {
        self.installed
            .read()
            .iter()
            .flat_map(|installed| installed.plugins.active())
            .map(|plugin| &plugin.manifest)
            .filter(|manifest| list.takes(manifest.plugin_type()))
            .cloned()
            .collect()
    }

    /// The analyzers of the last load. The answer is `None` while a load runs. A
    /// component that calls this function renders again at the end of a load.
    pub(super) fn analyzers(self) -> Option<Arc<AnalyzerRegistry>> {
        let installed = self.installed.read();
        Some(Arc::clone(&installed.as_ref()?.analyzers))
    }

    /// The reason why a video export refuses `renderer`, or `None` when the export
    /// takes it and while a load runs. A component that calls this function renders
    /// again at the end of a load.
    pub(super) fn refusal(self, renderer: &AppliedRenderer) -> Option<String> {
        let installed = self.installed.read();
        let renderers = &installed.as_ref()?.renderers;
        let refused = renderers.prepare(slice::from_ref(renderer)).err()?;
        Some(refused.to_string())
    }

    /// Whether a load runs. A component that calls this function renders again at
    /// the start and at the end of a load.
    pub(super) fn is_loading(self) -> bool {
        self.installed.read().is_none()
    }

    /// Whether a load runs, or an install that the person accepted. Two of them
    /// must not run together, because each one reads or renames the folders of the
    /// plugins. A component that calls this function renders again at the start and
    /// at the end of each of them.
    fn is_busy(self) -> bool {
        self.is_loading() || matches!(*self.step.read(), Step::Installing)
    }

    /// Loads all plugins. A development folder whose files do not load keeps its
    /// plugin of `old`, thus `old` must have the limits of now.
    async fn load(self, old: Vec<DevelopmentFolder>) {
        let turn = self.take_turn().await;
        self.load_in(turn, old).await;
    }

    /// Does [`Self::load`] in a `turn` that the caller took.
    async fn load_in(self, _turn: OwnedMutexGuard<()>, old: Vec<DevelopmentFolder>) {
        let store = self.store.peek().clone();
        let limits = *self.limits.peek();
        self.give(store.load(limits, old).await);
    }

    /// Waits for the end of each load that runs. The next load waits until the
    /// answer goes away.
    async fn take_turn(self) -> OwnedMutexGuard<()> {
        let turn = Arc::clone(&self.turn.peek());
        turn.lock_owned().await
    }

    /// Shows `plugins`, and gives their filters and their renderers to the editor of
    /// the open document.
    fn give(mut self, plugins: InstalledPlugins) {
        let renderers = Arc::new(plugins.renderers());
        // A write starts a render of each reader, thus it needs a document.
        if self.document.peek().is_some() {
            let filters = Arc::new(plugins.registry());
            self.document.with_mut(|document| {
                if let Some(open) = document {
                    open.editor.set_filters(filters);
                    open.editor.set_renderers(Arc::clone(&renderers));
                }
            });
        }
        self.installed.set(Some(Installed {
            analyzers: Arc::new(plugins.analyzers()),
            renderers,
            plugins,
        }));
    }

    /// Takes the result of the last load away, thus the window shows that a load
    /// runs. The answer is the development folders of that result.
    fn clear(mut self) -> Vec<DevelopmentFolder> {
        let last = self.installed.write().take();
        last.map(|last| last.plugins.development)
            .unwrap_or_default()
    }

    /// Loads the plugin of a development folder again after each change of its
    /// files, until the window closes.
    async fn follow_development(mut self) {
        let mut watch = FolderWatch::new(self.store.peek().development().to_vec());
        loop {
            // The start of the watch comes before the look at the files, thus no
            // change falls between the two.
            let unwatched = watch.start().await;
            if *self.unwatched.peek() != unwatched {
                self.unwatched.set(unwatched);
            }
            self.reload_development().await;
            watch.changed().await;
        }
    }

    /// Loads the plugin of each development folder whose files changed since the
    /// last load, or whose last load failed for a cause that is not in its files.
    /// The plugins of now stay until the end of that load.
    async fn reload_development(mut self) {
        let _turn = self.take_turn().await;
        let Some(old) = self.last_plugins() else {
            // A load of all plugins waits for this turn, and it reads the files.
            return;
        };
        let store = self.store.peek().clone();
        let limits = *self.limits.peek();
        let reload = store.reload_development(limits, old.development).await;
        let (Some(development), Some(last)) = (reload, self.last_plugins()) else {
            return;
        };
        let new = InstalledPlugins {
            development,
            ..last.clone()
        };
        if new.active().map(log_of).eq(last.active().map(log_of)) {
            // Each plugin is the same one, thus no new render is necessary. Only
            // the reasons are new.
            if let Some(installed) = &mut *self.installed.write() {
                installed.plugins = new;
            }
        } else {
            self.give(new);
        }
    }

    /// The plugins of the last load, or `None` while a load of all plugins runs or
    /// waits.
    fn last_plugins(self) -> Option<InstalledPlugins> {
        let installed = self.installed.peek();
        Some(installed.as_ref()?.plugins.clone())
    }

    /// Saves `limits`, and loads the plugins again with them. When the save
    /// fails, the old limits stay.
    fn apply_limits(mut self, limits: PluginLimits) -> Result<(), String> {
        let settings = Settings {
            plugin_limits: limits,
        };
        self.store
            .peek()
            .save_settings(&settings)
            .map_err(|error| error.to_string())?;
        self.limits.set(limits);
        // An old version of a development plugin has the old limits, thus the load
        // gets none.
        self.clear();
        spawn(self.load(Vec::new()));
        Ok(())
    }
}

/// The log of `plugin`. Each load makes a new log, thus two equal logs are of one
/// load.
fn log_of(plugin: &LoadedPlugin) -> &PluginLog {
    &plugin.log
}

/// The Plugins section. `on_result` gets the outcome of each Apply Limits, of
/// each download, and of each install.
#[component]
pub(super) fn PluginsPanel(
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let store = plugins.store.read();
    let directory = store.directory().map(|path| path.display().to_string());
    rsx! {
        div { class: "edit-panel",
            h3 { {PLUGINS_HEADING} }
            if let Some(directory) = directory {
                p { class: "edit-hint plugin-text",
                    "The editor loads each plugin folder of {directory} when it starts."
                }
            }
            if !store.development().is_empty() {
                p { class: "edit-hint", {DEVELOPMENT_HINT} }
            }
            for problem in plugins.unwatched.read().iter() {
                p { class: "plugin-failure plugin-text", role: "status", "{problem}" }
            }
            match plugins.installed.read().as_ref() {
                None => rsx! {
                    p { class: "edit-hint", role: "status", {LOADING_PLUGINS} }
                },
                Some(installed) => installed_rows(&installed.plugins),
            }
            InstallForm { plugins, on_result }
            LimitsForm { plugins, on_result }
        }
    }
}

/// One row for each development folder, one row for each other plugin that the
/// editor runs, and then one row for each folder that did not load.
fn installed_rows(installed: &InstalledPlugins) -> Element {
    let empty = installed.loaded.is_empty() && installed.failed.is_empty();
    rsx! {
        if let Some(problem) = &installed.problem {
            p { class: "plugin-failure plugin-text", "{problem}" }
        } else if empty {
            p { class: "edit-hint", {NO_PLUGIN} }
        }
        div {
            for folder in &installed.development {
                // The path is the key, thus an open log stays open after a reload.
                div { key: "{folder.folder.display()}", {development_row(installed, folder)} }
            }
        }
        div {
            for plugin in installed.not_replaced() {
                div { key: "{plugin.manifest.name()}", {plugin_row(plugin, rsx! {})} }
            }
        }
        div {
            for failed in &installed.failed {
                div { key: "{failed.folder.display()}", {failed_row(&failed.folder, &failed.reason, rsx! {})} }
            }
        }
    }
}

/// The row of a development `folder`: its plugin with the path, the installed
/// plugin whose place it takes, and the reason of a change that did not load. A
/// folder with no plugin has the row of a folder that did not load, with the path.
fn development_row(installed: &InstalledPlugins, folder: &DevelopmentFolder) -> Element {
    let failure = folder.failure.as_deref();
    let path = rsx! {
        p { class: "edit-hint plugin-text", "{DEVELOPMENT_FOLDER} {folder.folder.display()}" }
    };
    let Some(plugin) = &folder.plugin else {
        return failed_row(&folder.folder, failure.unwrap_or_default(), path);
    };
    let replaced = installed.replaced_by(plugin);
    let replaced = replaced.map(|replaced| replaced.manifest.version().to_string());
    let notes = rsx! {
        {path}
        if let Some(version) = replaced {
            p { class: "edit-hint", "{REPLACES} {version}." }
        }
        if let Some(failure) = failure {
            p { class: "plugin-failure plugin-text", role: "status", "{KEEPS_OLD} {failure}" }
        }
    };
    plugin_row(plugin, notes)
}

/// The row of `plugin`, with `notes` below its description.
fn plugin_row(plugin: &LoadedPlugin, notes: Element) -> Element {
    let manifest = &plugin.manifest;
    rsx! {
        PluginRow {
            name: manifest.name().to_string(),
            facts: format!("{}, {}", manifest.version(), manifest.plugin_type()),
            description: manifest.description().to_owned(),
            log: plugin.log.clone(),
            {notes}
        }
    }
}

/// The row of a `folder` that did not load, with `notes` above the `reason`.
fn failed_row(folder: &Path, reason: &str, notes: Element) -> Element {
    rsx! {
        div { class: "plugin", title: "{folder.display()}",
            span { class: "plugin-name", "{folder_name(folder)}" }
            span { class: "plugin-facts", {DID_NOT_LOAD} }
            {notes}
            p { class: "plugin-failure plugin-text", "{reason}" }
        }
    }
}

/// The row of one plugin: its name, its version and its type (`facts`), its
/// description, `children`, and the button that shows its log.
#[component]
fn PluginRow(
    name: String,
    facts: String,
    description: String,
    log: PluginLog,
    children: Element,
) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "plugin",
            span { class: "plugin-name", "{name}" }
            span { class: "plugin-facts", "{facts}" }
            p { class: "plugin-text", "{description}" }
            {children}
            button {
                aria_expanded: "{open}",
                onclick: move |_| open.toggle(),
                if open() {
                    {HIDE_LOG_LABEL}
                } else {
                    {SHOW_LOG_LABEL}
                }
            }
            if open() {
                LogView { log }
            }
        }
    }
}

/// The lines of `log`, each with its source. A line that a render adds shows at
/// once.
#[component]
fn LogView(log: PluginLog) -> Element {
    let mut changes_seen = use_signal(|| 0_u64);
    // A load gives a plugin a new log, thus the task starts again for it.
    use_resource(use_reactive((&log,), move |(log,)| async move {
        let mut changes = log.changes();
        drop(log);
        loop {
            // The first pass reads a line that came before the receiver.
            changes_seen += 1;
            if changes.changed().await.is_err() {
                return;
            }
        }
    }));
    // This read subscribes, thus each change renders the log again.
    changes_seen();
    let lines: Vec<String> = log
        .lines()
        .into_iter()
        .map(|line| format!("{}: {}", source_label(line.source), line.text))
        .collect();
    rsx! {
        if lines.is_empty() {
            p { class: "edit-hint", {EMPTY_LOG} }
        } else {
            pre { class: "plugin-log", {lines.join("\n")} }
        }
    }
}

/// The name of the source of a log line.
fn source_label(source: LogSource) -> &'static str {
    match source {
        LogSource::Debug => "debug",
        LogSource::Info => "info",
        LogSource::Warn => "warn",
        LogSource::Error => "error",
        LogSource::Stdout => "stdout",
        LogSource::Stderr => "stderr",
        LogSource::Host => "host",
    }
}

/// The three limits of one call, and the button that applies them. The button
/// is disabled while the plugins load and while an install runs. `on_result`
/// gets the outcome of each Apply Limits.
#[component]
fn LimitsForm(plugins: Plugins, on_result: EventHandler<Result<(), String>>) -> Element {
    let limits = *plugins.limits.peek();
    let memory = use_signal(|| limits.memory_mib().to_string());
    let fuel = use_signal(|| limits.fuel_billions().to_string());
    let deadline = use_signal(|| limits.deadline_seconds().to_string());
    let defaults = PluginLimits::default();
    let hint = format!(
        "One call of a plugin stops at each of these limits. The defaults are {} MiB, {} billion \
         units of fuel, and {} s. More work also needs more time. {APPLY_LIMITS_LABEL} saves the \
         limits and loads the plugins again.",
        defaults.memory_mib(),
        defaults.fuel_billions(),
        defaults.deadline_seconds(),
    );
    let busy = plugins.is_busy();
    rsx! {
        p { class: "edit-hint", "{hint}" }
        for (label , range , mut text) in [
            (MEMORY_LABEL, PluginLimits::MEMORY_MIB, memory),
            (FUEL_LABEL, PluginLimits::FUEL_BILLIONS, fuel),
            (DEADLINE_LABEL, PluginLimits::DEADLINE_SECONDS, deadline),
        ] {
            label { class: "edit-field", key: "{label}",
                {label}
                input {
                    r#type: "number",
                    step: "1",
                    min: "{range.start()}",
                    max: "{range.end()}",
                    value: "{text}",
                    oninput: move |event| text.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
        }
        button {
            disabled: busy,
            onclick: move |_| {
                // The webview sends no click to a disabled button, but two loads
                // must not run together.
                if plugins.is_busy() {
                    return;
                }
                let outcome = PluginLimits::from_text(&memory.read(), &fuel.read(), &deadline.read())
                    .and_then(|limits| plugins.apply_limits(limits));
                report(on_result, LIMITS_FAILED_PREFIX, outcome);
            },
            {APPLY_LIMITS_LABEL}
        }
    }
}
