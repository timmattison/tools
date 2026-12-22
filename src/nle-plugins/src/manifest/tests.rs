//! Tests for the manifest of a plugin.

use serde_json::{json, Value};

use super::*;

/// A manifest that obeys each rule.
fn valid() -> Value {
    json!({
        "name": "my-filter",
        "version": "1.0.0",
        "type": "filter",
        "description": "Does something cool to your recording",
        "entry": "./plugin.wasm",
    })
}

/// The text of the valid manifest with one field set to `value`.
fn with(field: &str, value: impl Into<Value>) -> String {
    let mut manifest = valid();
    manifest
        .as_object_mut()
        .unwrap()
        .insert(field.to_owned(), value.into());
    manifest.to_string()
}

/// Makes sure that `text` is refused, that the error names `field`, and that
/// the message holds `next_step`.
fn assert_refused(text: &str, field: &str, next_step: &str) {
    let error = Manifest::parse(text).expect_err(text);
    assert_eq!(error.field(), Some(field), "{text}: {error}");
    let message = error.to_string();
    assert!(message.contains(next_step), "{text}: {message}");
}

#[test]
fn a_valid_manifest_gives_its_fields() {
    let manifest = Manifest::parse(&valid().to_string()).unwrap();
    assert_eq!(manifest.name().as_str(), "my-filter");
    assert_eq!(manifest.name().to_string(), "my-filter");
    assert_eq!(manifest.version(), &semver::Version::new(1, 0, 0));
    assert_eq!(manifest.plugin_type(), PluginType::Filter);
    assert_eq!(
        manifest.description(),
        "Does something cool to your recording"
    );
}

#[test]
fn a_name_of_the_permitted_characters_is_valid() {
    let longest = "a".repeat(64);
    for name in ["a", "a1", "a-", "my-filter-2", longest.as_str()] {
        let manifest = Manifest::parse(&with("name", name)).expect(name);
        assert_eq!(manifest.name().as_str(), name);
    }
}

#[test]
fn a_name_that_breaks_the_rule_is_refused() {
    let too_long = "a".repeat(65);
    for name in [
        "",
        "1filter",
        "-filter",
        "My-filter",
        "myFilter",
        "my_filter",
        "my filter",
        "café",
        too_long.as_str(),
    ] {
        assert_refused(
            &with("name", name),
            "name",
            "Use 1 to 64 characters of `a-z`, `0-9`, and `-`, and start with a letter.",
        );
    }
}

#[test]
fn a_semver_version_is_valid() {
    for version in ["0.0.1", "12.3.4", "1.0.0-rc.1", "1.0.0+build.5"] {
        let manifest = Manifest::parse(&with("version", version)).expect(version);
        assert_eq!(manifest.version().to_string(), version);
    }
}

#[test]
fn a_version_that_is_not_semver_is_refused() {
    for version in ["", "1", "1.0", "v1.0.0", "1.0.0.0", "01.0.0"] {
        assert_refused(
            &with("version", version),
            "version",
            "Write a semver version, for example \"1.0.0\".",
        );
    }
}

#[test]
fn each_of_the_five_types_is_valid() {
    let cases = [
        ("filter", PluginType::Filter),
        ("in-place-filter", PluginType::InPlaceFilter),
        ("span-filter", PluginType::SpanFilter),
        ("analyzer", PluginType::Analyzer),
        ("renderer", PluginType::Renderer),
    ];
    for (name, expected) in cases {
        let manifest = Manifest::parse(&with("type", name)).expect(name);
        assert_eq!(manifest.plugin_type(), expected, "{name}");
        assert_eq!(expected.as_str(), name);
        assert_eq!(expected.to_string(), name);
    }
}

#[test]
fn a_type_that_is_not_known_is_refused_with_the_list_of_types() {
    for name in ["", "Filter", "span_filter", "exporter"] {
        assert_refused(
            &with("type", name),
            "type",
            "Use one of `filter`, `in-place-filter`, `span-filter`, `analyzer`, `renderer`.",
        );
    }
}

#[test]
fn a_description_of_one_line_comes_back_unchanged() {
    for description in ["x", "  padded  ", "日本語 🎉 café", "a\ttab"] {
        let manifest = Manifest::parse(&with("description", description)).expect(description);
        assert_eq!(manifest.description(), description);
    }
}

#[test]
fn a_description_with_no_visible_character_is_refused() {
    for description in ["", " ", "\t \u{3000}"] {
        assert_refused(
            &with("description", description),
            "description",
            "Write one line that tells what the plugin does.",
        );
    }
}

#[test]
fn a_description_with_a_line_break_is_refused() {
    for line_break in [
        '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
    ] {
        for description in [
            format!("one{line_break}two"),
            format!("one{line_break}"),
            format!("{line_break}two"),
        ] {
            assert_refused(
                &with("description", description),
                "description",
                "Write the description on one line.",
            );
        }
    }
}

/// The text of the valid manifest with one field written as the raw JSON
/// `raw`. A `raw` text can hold a value that [`Value`] cannot hold.
fn with_raw(field: &str, raw: &str) -> String {
    let mut manifest = valid();
    manifest.as_object_mut().unwrap().remove(field);
    let rest = manifest.to_string();
    let rest = rest.strip_prefix('{').unwrap();
    format!("{{{}:{raw},{rest}", Value::from(field))
}

#[test]
fn a_field_that_is_not_known_is_refused_with_the_list_of_fields() {
    assert_refused(
        &with("homepage", "https://example.com"),
        "homepage",
        "The permitted fields are `name`, `version`, `type`, `description`, `entry`, `lookback`.",
    );
}

#[test]
fn a_typo_in_a_field_name_reports_the_typo_and_not_the_absent_field() {
    let text = valid().to_string().replace("\"version\"", "\"verison\"");
    assert_refused(&text, "verison", "Remove it, or correct its name.");
}

#[test]
fn an_absent_field_is_refused() {
    for field in ["name", "version", "type", "description", "entry"] {
        let mut manifest = valid();
        manifest.as_object_mut().unwrap().remove(field);
        assert_refused(&manifest.to_string(), field, "is absent. Add it: write ");
    }
}

#[test]
fn a_duplicate_field_is_refused() {
    for field in ["name", "version", "type", "description", "entry"] {
        let mut manifest = valid();
        let text = manifest.to_string();
        let value = manifest.as_object_mut().unwrap().remove(field).unwrap();
        let text = format!(
            "{{{}:{value},{}",
            Value::from(field),
            text.strip_prefix('{').unwrap()
        );
        assert_refused(
            &text,
            field,
            "occurs two times. Remove all but one of them.",
        );
    }
}

#[test]
fn a_field_of_the_wrong_json_type_is_refused() {
    let cases = [
        (json!(null), "is null. Write a string."),
        (json!(true), "is a boolean. Write a string."),
        (json!(3), "is a number. Write a string."),
        (json!(["a"]), "is an array. Write a string."),
        (json!({"a": "b"}), "is an object. Write a string."),
    ];
    for field in ["name", "version", "type", "description", "entry"] {
        for (value, next_step) in &cases {
            assert_refused(&with(field, value.clone()), field, next_step);
        }
    }
}

#[test]
fn a_value_that_json_cannot_hold_names_its_field() {
    for field in ["name", "description", "entry", "lookback"] {
        for raw in ["1e999", "[1e999]", "\"\\ud800\""] {
            assert_refused(
                &with_raw(field, raw),
                field,
                "Use numbers in the range of a 64-bit float, and valid Unicode text.",
            );
        }
    }
}

#[test]
fn a_text_that_is_not_one_json_object_is_refused() {
    let trailing = format!("{} x", valid());
    for text in [
        "",
        "{",
        "not json",
        "[]",
        "3",
        "\"a\"",
        "null",
        "{\"name\": tru}",
        trailing.as_str(),
    ] {
        let error = Manifest::parse(text).expect_err(text);
        assert!(matches!(error, ManifestError::Json(_)), "{text:?}: {error}");
        assert_eq!(error.field(), None, "{text:?}");
        let message = error.to_string();
        assert!(
            message.contains("Write one valid JSON object in the file."),
            "{text:?}: {message}"
        );
    }
}
