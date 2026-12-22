//! Tests for the options of a plugin.
//!
//! Each test writes the `options` object as text, because a `serde_json::Map`
//! does not always keep the order of the keys.

use serde_json::{json, Value};

use crate::Manifest;

use super::*;

/// The text of a valid manifest whose `options` field is the raw JSON
/// `options`.
fn manifest(options: &str) -> String {
    format!(
        r#"{{"name":"my-filter","version":"1.0.0","type":"filter",
            "description":"Does something","entry":"./plugin.wasm",
            "options":{options}}}"#
    )
}

/// The `options` object with the one option `k`.
fn one(option: &Value) -> String {
    json!({ "k": option }).to_string()
}

/// A `boolean` option that obeys each rule.
fn boolean() -> Value {
    json!({"type": "boolean", "default": true, "label": "Label"})
}

/// `option` with the field `field` set to `value`.
fn set(mut option: Value, field: &str, value: impl Into<Value>) -> Value {
    option
        .as_object_mut()
        .unwrap()
        .insert(field.to_owned(), value.into());
    option
}

/// The one option of the manifest whose option `k` is `option`.
fn parsed(option: &Value) -> DeclaredOption {
    let text = manifest(&one(option));
    let manifest = Manifest::parse(&text).expect(&text);
    assert_eq!(manifest.options().len(), 1, "{text}");
    manifest.options()[0].clone()
}

/// Makes sure that the manifest with `options` is refused, that the error
/// names `field`, and that the message holds `next_step`.
fn assert_refused(options: &str, field: &str, next_step: &str) {
    let error = Manifest::parse(&manifest(options)).expect_err(options);
    assert_eq!(error.field(), Some(field), "{options}: {error}");
    let message = error.to_string();
    assert!(message.contains(next_step), "{options}: {message}");
}

#[test]
fn an_absent_options_field_is_no_options() {
    let text = manifest("{}").replace(",\n            \"options\":{}", "");
    assert!(!text.contains("options"), "{text}");
    assert!(Manifest::parse(&text).unwrap().options().is_empty());
    assert!(Manifest::parse(&manifest("{}"))
        .unwrap()
        .options()
        .is_empty());
}

#[test]
fn the_options_keep_the_order_of_the_file() {
    let option = boolean();
    let text = manifest(&format!(
        r#"{{"zoom":{option},"alpha":{option},"m_2":{option},"b":{option}}}"#
    ));
    let manifest = Manifest::parse(&text).unwrap();
    let keys: Vec<&str> = manifest
        .options()
        .iter()
        .map(|option| option.key().as_str())
        .collect();
    assert_eq!(keys, ["zoom", "alpha", "m_2", "b"]);
    assert_eq!(manifest.options()[0].key().to_string(), "zoom");
}

#[test]
fn an_options_field_that_is_not_an_object_is_refused() {
    let cases = [
        ("null", "is null. Write a JSON object."),
        ("true", "is a boolean. Write a JSON object."),
        ("3", "is a number. Write a JSON object."),
        ("\"a\"", "is a string. Write a JSON object."),
        ("[]", "is an array. Write a JSON object."),
    ];
    for (options, next_step) in cases {
        assert_refused(options, "options", next_step);
    }
}

#[test]
fn an_option_that_is_not_an_object_is_refused() {
    let cases = [
        (r#"{"k":null}"#, "is null. Write a JSON object."),
        (r#"{"k":true}"#, "is a boolean. Write a JSON object."),
        (r#"{"k":[1]}"#, "is an array. Write a JSON object."),
    ];
    for (options, next_step) in cases {
        assert_refused(options, "options.k", next_step);
    }
}

#[test]
fn a_key_of_the_permitted_characters_is_valid() {
    let long = "a".repeat(200);
    for key in ["a", "a1", "a_", "max_gap_2", long.as_str()] {
        let text = manifest(&json!({ key: boolean() }).to_string());
        let manifest = Manifest::parse(&text).expect(key);
        assert_eq!(manifest.options()[0].key().as_str(), key);
    }
}

#[test]
fn a_key_that_breaks_the_rule_is_refused() {
    for key in [
        "",
        "1a",
        "_a",
        "A",
        "aB",
        "a-b",
        "a b",
        "a.b",
        "café",
        "日本語",
    ] {
        assert_refused(
            &json!({ key: boolean() }).to_string(),
            &format!("options.{key}"),
            "Use the characters `a-z`, `0-9`, and `_`, and start with a letter.",
        );
    }
}

#[test]
fn a_duplicate_key_or_field_is_refused() {
    let next_step = "occurs two times. Remove all but one of them.";
    let option = boolean();
    assert_refused(
        &format!(r#"{{"k":{option},"k":{option}}}"#),
        "options.k",
        next_step,
    );
    assert_refused(
        r#"{"k":{"type":"boolean","default":true,"label":"a","default":false}}"#,
        "options.k.default",
        next_step,
    );
}

#[test]
fn an_option_gives_its_fields() {
    let option = parsed(&boolean());
    assert_eq!(option.label(), "Label");
    assert_eq!(option.help(), None);
    let option = parsed(&set(boolean(), "help", "Help"));
    assert_eq!(option.help(), Some("Help"));
}

#[test]
fn a_label_and_a_help_text_come_back_unchanged() {
    for text in ["", "  padded  ", "two\nlines", "日本語", "🎉", "café"] {
        let option = parsed(&set(set(boolean(), "label", text), "help", text));
        assert_eq!(option.label(), text);
        assert_eq!(option.help(), Some(text));
    }
}

#[test]
fn an_absent_necessary_field_is_refused() {
    for field in ["type", "default", "label"] {
        let mut option = boolean();
        option.as_object_mut().unwrap().remove(field);
        assert_refused(
            &one(&option),
            &format!("options.k.{field}"),
            "is absent. Add it: write ",
        );
    }
}

#[test]
fn a_type_label_or_help_that_is_not_a_string_is_refused() {
    for field in ["type", "label", "help"] {
        for value in [json!(null), json!(3), json!({})] {
            assert_refused(
                &one(&set(boolean(), field, value)),
                &format!("options.k.{field}"),
                "Write a string.",
            );
        }
    }
}

#[test]
fn a_type_that_is_not_known_is_refused_with_the_list_of_types() {
    for name in ["", "Boolean", "bool", "float"] {
        assert_refused(
            &one(&set(boolean(), "type", name)),
            "options.k.type",
            "Use one of `boolean`.",
        );
    }
}

#[test]
fn a_field_that_a_boolean_does_not_have_is_refused() {
    for field in ["min", "max", "step", "max_length", "values", "lable"] {
        assert_refused(
            &one(&set(boolean(), field, 1)),
            &format!("options.k.{field}"),
            "The permitted fields are `type`, `default`, `label`, `help`.",
        );
    }
}

#[test]
fn a_boolean_gives_its_default() {
    for default in [true, false] {
        let option = parsed(&set(boolean(), "default", default));
        assert_eq!(option.option_type(), &OptionType::Boolean);
        assert_eq!(option.default_value(), &OptionValue::Boolean(default));
    }
}

#[test]
fn a_default_that_is_not_a_boolean_is_refused() {
    let cases = [
        (json!(null), "is null. Write `true` or `false`."),
        (json!(0), "is a number. Write `true` or `false`."),
        (json!("true"), "is a string. Write `true` or `false`."),
    ];
    for (default, next_step) in cases {
        assert_refused(
            &one(&set(boolean(), "default", default)),
            "options.k.default",
            next_step,
        );
    }
}

#[test]
fn a_default_that_json_cannot_hold_names_the_default() {
    for raw in ["1e999", "\"\\ud800\""] {
        assert_refused(
            &format!(r#"{{"k":{{"type":"boolean","default":{raw},"label":"a"}}}}"#),
            "options.k.default",
            "Use numbers in the range of a 64-bit float, and valid Unicode text.",
        );
    }
}
