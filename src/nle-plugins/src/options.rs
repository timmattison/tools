//! The options of a plugin: the declarations of the manifest.

use std::fmt;

use serde_json::Value;

use crate::error::ManifestError;
use crate::fields::{json_type, Fields};

#[cfg(test)]
mod tests;

/// Each field that an option of each type has.
const COMMON_FIELDS: [&str; 4] = ["type", "default", "label", "help"];

/// The key of one option: `a-z`, `0-9`, and `_`, with a letter first.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OptionKey(String);

impl OptionKey {
    /// Reads the key of one option of `table`.
    fn parse(text: &str, table: &Fields<'_>) -> Result<Self, ManifestError> {
        let permitted = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        if text.starts_with(|c: char| c.is_ascii_lowercase()) && text.chars().all(permitted) {
            Ok(Self(text.to_owned()))
        } else {
            Err(table.error(
                text,
                "is not a valid key. Use the characters `a-z`, `0-9`, and `_`, \
                 and start with a letter."
                    .to_owned(),
            ))
        }
    }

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

/// The name of a type, before its limits are read.
#[derive(Debug, Clone, Copy)]
enum TypeName {
    Boolean,
}

impl TypeName {
    /// Each type, in the order of the design.
    const ALL: [Self; 1] = [Self::Boolean];

    /// Reads the field `type` of an option.
    fn parse(fields: &Fields<'_>) -> Result<Self, ManifestError> {
        let text = fields.string("type", "the type of the option")?;
        Self::ALL
            .into_iter()
            .find(|name| name.as_str() == text)
            .ok_or_else(|| {
                let names = Self::ALL.map(|name| format!("`{}`", name.as_str()));
                fields.error(
                    "type",
                    format!("is {text:?}. Use one of {}.", names.join(", ")),
                )
            })
    }

    /// The name, as the manifest writes it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
        }
    }

    /// The fields that only an option of this type has.
    fn limit_fields(self) -> &'static [&'static str] {
        match self {
            Self::Boolean => &[],
        }
    }

    /// Reads the limits of an option of this type.
    fn read_limits(self, _fields: &Fields<'_>) -> Result<OptionType, ManifestError> {
        match self {
            Self::Boolean => Ok(OptionType::Boolean),
        }
    }
}

/// Makes sure that `value` obeys `option_type`. The default of a manifest and
/// the value of a project both go through this function.
///
/// The error is the fact and then the next step, without the name of the
/// field or of the option.
fn check_value(option_type: &OptionType, value: &Value) -> Result<OptionValue, String> {
    match option_type {
        OptionType::Number { .. } | OptionType::Integer { .. } => Err(String::new()),
        OptionType::Boolean => value
            .as_bool()
            .map(OptionValue::Boolean)
            .ok_or_else(|| format!("is {}. Write `true` or `false`.", json_type(value))),
    }
}

/// Reads the field `options` of a manifest. An absent field is no options.
///
/// # Errors
///
/// Gives a [`ManifestError`] when an option breaks a rule.
pub(crate) fn parse_options(manifest: &Fields<'_>) -> Result<Vec<DeclaredOption>, ManifestError> {
    let Some(raw) = manifest.raw("options") else {
        return Ok(Vec::new());
    };
    let table = manifest.object("options", raw)?;
    table
        .entries()
        .iter()
        .map(|(key, raw)| {
            let key = OptionKey::parse(key, &table)?;
            let fields = table.object(key.as_str(), raw)?;
            parse_option(key, &fields)
        })
        .collect()
}

/// Reads one option.
fn parse_option(key: OptionKey, fields: &Fields<'_>) -> Result<DeclaredOption, ManifestError> {
    // The type is first, because it gives the permitted fields.
    let type_name = TypeName::parse(fields)?;
    fields.refuse_unknown(&[&COMMON_FIELDS, type_name.limit_fields()].concat())?;
    let label = fields.string("label", "the text beside the widget")?;
    let help = fields.optional_string("help")?;
    let option_type = type_name.read_limits(fields)?;
    let default = fields.required(
        "default",
        "the value of an option that a project does not set",
    )?;
    let default_value =
        check_value(&option_type, &default).map_err(|problem| fields.error("default", problem))?;
    Ok(DeclaredOption {
        key,
        label,
        help,
        option_type,
        default_value,
    })
}

/// The type of one option, with the limits that the manifest gives.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionType {
    /// A finite number.
    Number {
        /// The smallest permitted value.
        min: Option<f64>,
        /// The largest permitted value.
        max: Option<f64>,
        /// The distance between two positions of the widget. It is only a hint,
        /// thus a value that is not a multiple of `step` is valid.
        step: Option<f64>,
    },
    /// An integer in the range of `i64`.
    Integer {
        /// The smallest permitted value.
        min: Option<i64>,
        /// The largest permitted value.
        max: Option<i64>,
    },
    /// `true` or `false`.
    Boolean,
}

/// The value of one option. The variants agree with `option-value` of the WIT
/// of the design.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionValue {
    /// The value of a `number` option.
    Number(f64),
    /// The value of an `integer` option.
    Integer(i64),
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
