//! The reader of the JSON objects of a manifest.
//!
//! The reader keeps each value as raw text, in the order of the file. A
//! `serde_json::Map` keeps the last of two equal keys with no error, and it
//! does not always keep the order of the file. Each value parses on its own,
//! thus each error names its field.

use std::collections::HashSet;
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::Value;

use crate::error::ManifestError;

/// The entries of one JSON object, in the order of the text.
struct Entries<'a>(Vec<(String, &'a RawValue)>);

impl<'de: 'a, 'a> Deserialize<'de> for Entries<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EntriesVisitor)
    }
}

/// Collects the entries of one JSON object.
struct EntriesVisitor;

impl<'de> Visitor<'de> for EntriesVisitor {
    type Value = Entries<'de>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry::<String, &'de RawValue>()? {
            entries.push(entry);
        }
        Ok(Entries(entries))
    }
}

/// The fields of one JSON object of a manifest.
pub(crate) struct Fields<'a> {
    /// The dotted path of the object. It is empty for the top level.
    prefix: String,
    /// The entries. No two entries have the same key.
    entries: Vec<(String, &'a RawValue)>,
}

impl<'a> Fields<'a> {
    /// Reads the object at the top level of `text`.
    ///
    /// # Errors
    ///
    /// Gives an error when `text` is not one JSON object, or when a key occurs
    /// two times.
    pub(crate) fn parse(text: &'a str) -> Result<Self, ManifestError> {
        let Entries(entries) = serde_json::from_str(text).map_err(ManifestError::Json)?;
        Self::unique(String::new(), entries)
    }

    /// Reads the object `raw`, which is the value of the field `name` of this
    /// object.
    ///
    /// # Errors
    ///
    /// Gives an error when `raw` is not a JSON object that can be read, or when
    /// a key occurs two times.
    pub(crate) fn object(&self, name: &str, raw: &'a RawValue) -> Result<Self, ManifestError> {
        let text = raw.get();
        // A raw value has no space around it. This test comes before each
        // parse, thus a bad value inside the object names its own field.
        if !text.starts_with('{') {
            let value = serde_json::from_str(text).map_err(|_| self.unreadable(name))?;
            return Err(self.error(
                name,
                format!("is {}. Write a JSON object.", json_type(&value)),
            ));
        }
        let Entries(entries) = serde_json::from_str(text).map_err(|_| self.unreadable(name))?;
        Self::unique(self.path(name), entries)
    }

    /// The fields of one object, when no two entries have the same key.
    fn unique(prefix: String, entries: Vec<(String, &'a RawValue)>) -> Result<Self, ManifestError> {
        let fields = Self { prefix, entries };
        let mut seen = HashSet::new();
        if let Some((key, _)) = fields.entries.iter().find(|(key, _)| !seen.insert(key)) {
            return Err(fields.error(
                key,
                "occurs two times. Remove all but one of them.".to_owned(),
            ));
        }
        Ok(fields)
    }

    /// The entries, in the order of the text.
    pub(crate) fn entries(&self) -> &[(String, &'a RawValue)] {
        &self.entries
    }

    /// The dotted path of the field `name` of this object.
    fn path(&self, name: &str) -> String {
        if self.prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.prefix)
        }
    }

    /// The error of the field `name` of this object.
    pub(crate) fn error(&self, name: &str, problem: String) -> ManifestError {
        ManifestError::Field {
            field: self.path(name),
            problem,
        }
    }

    /// The error of a field whose value cannot be read.
    fn unreadable(&self, name: &str) -> ManifestError {
        self.error(
            name,
            "holds a value that cannot be read. Use numbers in the range of \
             a 64-bit float, and valid Unicode text."
                .to_owned(),
        )
    }

    /// Refuses each key that is not in `permitted`.
    ///
    /// # Errors
    ///
    /// Gives an error for the first key that is not permitted.
    pub(crate) fn refuse_unknown(&self, permitted: &[&str]) -> Result<(), ManifestError> {
        let Some((key, _)) = self
            .entries
            .iter()
            .find(|(key, _)| !permitted.contains(&key.as_str()))
        else {
            return Ok(());
        };
        let names: Vec<String> = permitted.iter().map(|name| format!("`{name}`")).collect();
        Err(self.error(
            key,
            format!(
                "is not a known field. Remove it, or correct its name. \
                 The permitted fields are {}.",
                names.join(", ")
            ),
        ))
    }

    /// The raw text of the field `name`, or `None` when the field is absent.
    pub(crate) fn raw(&self, name: &str) -> Option<&'a RawValue> {
        self.entries
            .iter()
            .find(|(key, _)| key == name)
            .map(|&(_, raw)| raw)
    }

    /// The value of the field `name`, or `None` when the field is absent. A
    /// JSON `null` is a value.
    ///
    /// # Errors
    ///
    /// Gives an error when the value cannot be read, for example a number
    /// that is too large.
    pub(crate) fn optional(&self, name: &str) -> Result<Option<Value>, ManifestError> {
        self.raw(name)
            .map(|raw| serde_json::from_str(raw.get()).map_err(|_| self.unreadable(name)))
            .transpose()
    }

    /// The value of the necessary field `name`. `next_step` tells the author
    /// what to write when the field is absent, for example `the name`.
    ///
    /// # Errors
    ///
    /// Gives an error when the field is absent or cannot be read.
    pub(crate) fn required(&self, name: &str, next_step: &str) -> Result<Value, ManifestError> {
        self.optional(name)?
            .ok_or_else(|| self.error(name, format!("is absent. Add it: write {next_step}.")))
    }

    /// The text of the field `name`, or `None` when the field is absent.
    ///
    /// # Errors
    ///
    /// Gives an error when the value cannot be read or is not a string.
    pub(crate) fn optional_string(&self, name: &str) -> Result<Option<String>, ManifestError> {
        self.optional(name)?
            .map(|value| self.text(name, value))
            .transpose()
    }

    /// The text of the necessary field `name`. See [`Fields::required`].
    ///
    /// # Errors
    ///
    /// Gives an error when the field is absent, cannot be read, or is not a
    /// string.
    pub(crate) fn string(&self, name: &str, next_step: &str) -> Result<String, ManifestError> {
        let value = self.required(name, next_step)?;
        self.text(name, value)
    }

    /// The text of `value`, which is the value of the field `name`.
    fn text(&self, name: &str, value: Value) -> Result<String, ManifestError> {
        match value {
            Value::String(text) => Ok(text),
            other => Err(self.error(name, format!("is {}. Write a string.", json_type(&other)))),
        }
    }
}

/// The name of the JSON type of `value`, with its article.
pub(crate) fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}
