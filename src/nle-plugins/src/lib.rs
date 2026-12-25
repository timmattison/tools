//! The plugins of the NLE editor.
//!
//! A plugin is a folder with a component and a manifest, `plugin.json`. This
//! crate reads the manifest and makes sure that it obeys the rules of the
//! section "The manifest" of
//! `specs/2026-11-26-nle-plugin-architecture-design.md`. The editor refuses a
//! plugin that breaks a rule, and each error gives the next step to the author
//! of the plugin.
//!
//! [`PluginFolder::open`] reads the manifest of an installed plugin, and
//! [`PluginFolder::component`] checks the path of its component.
//! [`Manifest::parse`] reads only the text of a manifest.
//!
//! A manifest also declares the options of its plugin. Each option has a type
//! and a default, and the manifest is refused when a default breaks the rule of
//! its type. [`Manifest::typed_options`] makes the typed values that a plugin
//! gets from the options of a project.
//!
//! ```
//! use nle_plugins::{Manifest, OptionValue};
//!
//! let manifest = Manifest::parse(
//!     r#"{
//!         "name": "my-filter",
//!         "version": "1.0.0",
//!         "type": "filter",
//!         "description": "Does something cool to your recording",
//!         "entry": "./plugin.wasm",
//!         "options": {
//!             "threshold": {"type": "integer", "default": 3, "label": "Threshold"}
//!         }
//!     }"#,
//! )?;
//! let entries = manifest.typed_options(&serde_json::Map::new())?;
//! assert_eq!(entries[0].key.as_str(), "threshold");
//! assert_eq!(entries[0].value, OptionValue::Integer(3));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`Host::load`] loads a plugin folder, and it gives a [`Plugin`] that runs the
//! component in a sandbox. The plugin gets no file, no network, no environment,
//! and no real clock, and [`Limits`] bounds its memory, its work, and its time.
//! [`Plugin::log`] gives what the plugin wrote.

// `Component::deserialize` of wasmtime trusts the bytes that it reads, and it is
// `unsafe`. This lint thus also keeps that function out of the host.
#![forbid(unsafe_code)]

pub mod abi;
mod canvas;
mod error;
mod fields;
mod host;
mod log;
mod manifest;
mod options;
mod plugin;
mod sandbox;

pub use error::{
    CallError, CallFailure, HostError, LoadError, LoadProblem, ManifestError, OptionError,
};
pub use host::{Host, API_VERSION};
pub use log::{LogLine, LogSource, PluginLog, CALL_LOG_BYTES, PLUGIN_LOG_BYTES};
pub use manifest::{ComponentFile, Manifest, PluginFolder, PluginName, PluginType};
pub use options::{DeclaredOption, OptionEntry, OptionKey, OptionType, OptionValue};
pub use plugin::{
    AnalyzerPlugin, FilterPlugin, InPlaceFilterPlugin, Plugin, PreparedRenderer, RendererPlugin,
    SpanFilterPlugin,
};
pub use sandbox::{Limits, FIXED_TIME};
