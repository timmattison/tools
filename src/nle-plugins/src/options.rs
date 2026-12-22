//! The options of a plugin: the declarations of the manifest.

use std::fmt;

#[cfg(test)]
mod tests;

/// The key of one option: `a-z`, `0-9`, and `_`, with a letter first.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OptionKey(String);

impl OptionKey {
    /// The key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OptionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The type of one option, with the limits that the manifest gives.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionType {
    /// `true` or `false`.
    Boolean,
}

/// The value of one option. The variants agree with `option-value` of the WIT
/// of the design.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionValue {
    /// The value of a `boolean` option.
    Boolean(bool),
}

/// One option that a manifest declares.
#[derive(Debug, Clone)]
pub struct DeclaredOption {
    key: OptionKey,
    label: String,
    help: Option<String>,
    option_type: OptionType,
    default_value: OptionValue,
}

impl DeclaredOption {
    /// The key of the option.
    #[must_use]
    pub fn key(&self) -> &OptionKey {
        &self.key
    }

    /// The text beside the widget.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The longer text that tells what the option does.
    #[must_use]
    pub fn help(&self) -> Option<&str> {
        self.help.as_deref()
    }

    /// The type of the option.
    #[must_use]
    pub fn option_type(&self) -> &OptionType {
        &self.option_type
    }

    /// The value that the option has when a project does not set it.
    #[must_use]
    pub fn default_value(&self) -> &OptionValue {
        &self.default_value
    }
}
