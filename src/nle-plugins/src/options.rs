//! The options of a plugin: the declarations of the manifest.

use std::collections::HashSet;
use std::fmt;

use serde_json::{Map, Value};

use crate::error::{ManifestError, OptionError};
use crate::fields::{json_type, Fields};
use crate::manifest::PluginName;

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
    Number,
    Integer,
    Boolean,
    String,
    Enum,
}

impl TypeName {
    /// Each type, in the order of the design.
    const ALL: [Self; 5] = [
        Self::Number,
        Self::Integer,
        Self::Boolean,
        Self::String,
        Self::Enum,
    ];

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
            Self::Number => "number",
            Self::Integer => "integer",
            Self::Boolean => "boolean",
            Self::String => "string",
            Self::Enum => "enum",
        }
    }

    /// The fields that only an option of this type has.
    fn limit_fields(self) -> &'static [&'static str] {
        match self {
            Self::Number => &["min", "max", "step"],
            Self::Integer => &["min", "max"],
            Self::Boolean => &[],
            Self::String => &["max_length"],
            Self::Enum => &["values"],
        }
    }

    /// Reads the limits of an option of this type.
    fn read_limits(self, fields: &Fields<'_>) -> Result<OptionType, ManifestError> {
        match self {
            Self::Number => {
                let (min, max) = read_bounds(fields, to_number)?;
                let step = read_limit(fields, "step", to_number)?;
                if let Some(step) = step.filter(|&step| step <= 0.0) {
                    return Err(fields.error("step", format!("is {step}. Write a number above 0.")));
                }
                Ok(OptionType::Number { min, max, step })
            }
            Self::Integer => {
                let (min, max) = read_bounds(fields, to_integer)?;
                Ok(OptionType::Integer { min, max })
            }
            Self::Boolean => Ok(OptionType::Boolean),
            Self::String => Ok(OptionType::String {
                max_length: read_limit(fields, "max_length", to_length)?,
            }),
            Self::Enum => Ok(OptionType::Enum {
                values: read_values(fields)?,
            }),
        }
    }
}

/// The finite number in `value`.
fn to_number(value: &Value) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("is {}. Write a number.", json_type(value)))
}

/// The integer in `value`. A number with a decimal point or an exponent, and
/// `-0`, are not integers here.
fn to_integer(value: &Value) -> Result<i64, String> {
    value
        .as_i64()
        .ok_or_else(|| not_a_plain_integer(value, i64::MIN, i64::MAX))
}

/// The largest number of characters in `value`.
fn to_length(value: &Value) -> Result<u64, String> {
    value
        .as_u64()
        .ok_or_else(|| not_a_plain_integer(value, 0, u64::MAX))
}

/// The message for a `value` that is not a plain integer from `min` to `max`.
fn not_a_plain_integer(value: &Value, min: impl fmt::Display, max: impl fmt::Display) -> String {
    format!(
        "is {}, but not a plain integer in the range. Write an integer from {min} to {max}, \
         with no decimal point and no exponent. Write 0, not -0.",
        json_type(value)
    )
}

/// The text in `value`.
fn to_text(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .ok_or_else(|| format!("is {}. Write a string.", json_type(value)))
}

/// Reads the field `values` of an `enum` option.
fn read_values(fields: &Fields<'_>) -> Result<Vec<String>, ManifestError> {
    let refuse = |problem: String| fields.error("values", problem);
    let items = match fields.required("values", "the permitted strings")? {
        Value::Array(items) => items,
        other => {
            return Err(refuse(format!(
                "is {}. Write an array of strings.",
                json_type(&other)
            )));
        }
    };
    if items.is_empty() {
        return Err(refuse("is empty. Write at least one string.".to_owned()));
    }
    let mut seen = HashSet::new();
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(text) = item else {
            return Err(refuse(format!(
                "holds {}. Write only strings.",
                json_type(&item)
            )));
        };
        if !seen.insert(text.clone()) {
            return Err(refuse(format!(
                "holds {text:?} two times. Remove one of them."
            )));
        }
        values.push(text);
    }
    Ok(values)
}

/// Makes sure that `text` has at most `max_length` characters.
fn short_enough(text: &str, max_length: Option<u64>) -> Result<OptionValue, String> {
    let length = u64::try_from(text.chars().count()).unwrap_or(u64::MAX);
    match max_length.filter(|&max| length > max) {
        Some(max) => Err(format!(
            "has a length of {length}. Write at most {max} characters."
        )),
        None => Ok(OptionValue::Text(text.to_owned())),
    }
}

/// The value of an `enum` option that `value` names.
fn one_of(value: &Value, values: &[String]) -> Result<OptionValue, String> {
    match value.as_str() {
        Some(text) if values.iter().any(|permitted| permitted == text) => {
            Ok(OptionValue::Choice(text.to_owned()))
        }
        _ => {
            let names: Vec<String> = values.iter().map(|name| format!("{name:?}")).collect();
            Err(format!(
                "is not a permitted value. Write one of {}.",
                names.join(", ")
            ))
        }
    }
}

/// Reads the limit `name` of an option with `convert`. An absent field is no
/// limit.
fn read_limit<T>(
    fields: &Fields<'_>,
    name: &str,
    convert: fn(&Value) -> Result<T, String>,
) -> Result<Option<T>, ManifestError> {
    fields
        .optional(name)?
        .map(|value| convert(&value).map_err(|problem| fields.error(name, problem)))
        .transpose()
}

/// The fields `min` and `max` of an option.
type Bounds<T> = (Option<T>, Option<T>);

/// Reads the fields `min` and `max`. Equal bounds are valid.
fn read_bounds<T: PartialOrd + fmt::Display>(
    fields: &Fields<'_>,
    convert: fn(&Value) -> Result<T, String>,
) -> Result<Bounds<T>, ManifestError> {
    let min = read_limit(fields, "min", convert)?;
    let max = read_limit(fields, "max", convert)?;
    match (&min, &max) {
        (Some(low), Some(high)) if high < low => Err(fields.error(
            "max",
            format!(
                "is {high}, which is below the minimum {low}. \
                 Write a maximum that is not below the minimum."
            ),
        )),
        _ => Ok((min, max)),
    }
}

/// Makes sure that `number` is in the bounds. The bounds are inclusive.
fn within<T: PartialOrd + fmt::Display + Copy>(
    number: T,
    min: Option<T>,
    max: Option<T>,
) -> Result<T, String> {
    if let Some(min) = min.filter(|&min| number < min) {
        return Err(format!(
            "is {number}, which is below the minimum {min}. Write {min} or a larger number."
        ));
    }
    if let Some(max) = max.filter(|&max| number > max) {
        return Err(format!(
            "is {number}, which is above the maximum {max}. Write {max} or a smaller number."
        ));
    }
    Ok(number)
}

/// Makes sure that `value` obeys `option_type`. The default of a manifest and
/// the value of a project both go through this function.
///
/// The error is the fact and then the next step, without the name of the
/// field or of the option.
fn check_value(option_type: &OptionType, value: &Value) -> Result<OptionValue, String> {
    match option_type {
        &OptionType::String { max_length } => {
            to_text(value).and_then(|text| short_enough(text, max_length))
        }
        OptionType::Enum { values } => one_of(value, values),
        &OptionType::Number { min, max, .. } => to_number(value)
            .and_then(|number| within(number, min, max))
            .map(OptionValue::Number),
        &OptionType::Integer { min, max } => to_integer(value)
            .and_then(|number| within(number, min, max))
            .map(OptionValue::Integer),
        OptionType::Boolean => value
            .as_bool()
            .map(OptionValue::Boolean)
            .ok_or_else(|| format!("is {}. Write `true` or `false`.", json_type(value))),
    }
}

/// Makes the typed options of one project. See
/// [`Manifest::typed_options`](crate::Manifest::typed_options).
///
/// # Errors
///
/// Gives an [`OptionError`] for a key that `declared` does not have, and then
/// for a value that breaks the rule of its option.
pub(crate) fn typed_options(
    plugin: &PluginName,
    version: &semver::Version,
    declared: &[DeclaredOption],
    project: &Map<String, Value>,
) -> Result<Vec<OptionEntry>, OptionError> {
    let refuse = |key: &str, problem: String| OptionError {
        plugin: plugin.clone(),
        version: version.clone(),
        key: key.to_owned(),
        problem,
    };
    // This check is first, thus a typo is reported before each bad value.
    let keys: HashSet<&str> = declared.iter().map(|option| option.key.as_str()).collect();
    if let Some(key) = project.keys().find(|key| !keys.contains(key.as_str())) {
        return Err(refuse(
            key,
            "is not declared. Remove the key from the project, or install a \
             version of the plugin that declares it."
                .to_owned(),
        ));
    }
    declared
        .iter()
        .map(|option| {
            let key = option.key.as_str();
            let value = match project.get(key) {
                Some(value) => option
                    .check(value)
                    .map_err(|problem| refuse(key, problem))?,
                None => option.default_value.clone(),
            };
            Ok(OptionEntry {
                key: option.key.clone(),
                value,
            })
        })
        .collect()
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
    // With no type, each field of each type is permitted. This check is first,
    // thus a typo is not reported as an absent type.
    if fields.raw("type").is_none() {
        let mut permitted = COMMON_FIELDS.to_vec();
        for name in TypeName::ALL.into_iter().flat_map(TypeName::limit_fields) {
            if !permitted.contains(name) {
                permitted.push(name);
            }
        }
        fields.refuse_unknown(&permitted)?;
    }
    // The type is before the other fields, because it gives the permitted fields.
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
    /// A text.
    String {
        /// The largest number of characters, not of bytes.
        max_length: Option<u64>,
    },
    /// One of a list of strings.
    Enum {
        /// The permitted strings, in the order of the file.
        values: Vec<String>,
    },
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
    /// The value of a `string` option.
    Text(String),
    /// The value of an `enum` option.
    Choice(String),
}

/// The value as a project writes it, thus [`DeclaredOption::check`] gives the
/// typed value back.
impl From<OptionValue> for Value {
    fn from(value: OptionValue) -> Self {
        match value {
            OptionValue::Number(number) => number.into(),
            OptionValue::Integer(number) => number.into(),
            OptionValue::Boolean(value) => value.into(),
            OptionValue::Text(text) | OptionValue::Choice(text) => text.into(),
        }
    }
}

/// The typed value of one declared option. It agrees with `option-entry` of
/// the WIT of the design.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionEntry {
    /// The key of the option.
    pub key: OptionKey,
    /// The value of the option.
    pub value: OptionValue,
}

/// One option that a manifest declares.
#[derive(Debug, Clone, PartialEq)]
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

    /// The typed value of `value`, by the rule of
    /// [`Manifest::typed_options`](crate::Manifest::typed_options). A form thus
    /// refuses exactly the values that fail a call.
    ///
    /// # Errors
    ///
    /// Gives the fact and then the next step when `value` breaks the type or a
    /// limit of the option, for example "is 11, which is above the maximum 10.
    /// Write 10 or a smaller number." The text has no subject, thus the caller
    /// writes one before it.
    pub fn check(&self, value: &Value) -> Result<OptionValue, String> {
        check_value(&self.option_type, value)
    }
}
