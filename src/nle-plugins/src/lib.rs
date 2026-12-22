//! The plugins of the NLE editor.
//!
//! A plugin is a folder with a component and a manifest, `plugin.json`. This
//! crate reads the manifest and makes sure that it obeys the rules of the
//! section "The manifest" of the plugin architecture design. The editor
//! refuses a plugin that breaks a rule, and each error gives the next step to
//! the author of the plugin.
//!
//! The crate has no WASM runtime, and it does not run a plugin.

mod error;
mod fields;
mod manifest;
mod options;

pub use error::{ManifestError, OptionError};
pub use manifest::{Manifest, PluginFolder, PluginName, PluginType};
pub use options::{DeclaredOption, OptionEntry, OptionKey, OptionType, OptionValue};
