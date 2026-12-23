//! Tests for the options of a plugin.
//!
//! Each test writes the `options` object as text, because a `serde_json::Map`
//! does not always keep the order of the keys.

use serde_json::{json, Value};

use crate::{Manifest, OptionError};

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
fn a_typo_in_the_type_field_reports_the_typo_and_not_the_absent_type() {
    assert_refused(
        r#"{"k":{"tpye":"number","default":1,"label":"a","min":0}}"#,
        "options.k.tpye",
        "The permitted fields are `type`, `default`, `label`, `help`, `min`, `max`, `step`, `max_length`, `values`.",
    );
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
            "Use one of `number`, `integer`, `boolean`, `string`, `enum`.",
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

/// An option of the type `type_name` with the default `default`.
fn typed(type_name: &str, default: impl Into<Value>) -> Value {
    json!({"type": type_name, "default": default.into(), "label": "Label"})
}

/// The one option `k`, with its default written as the raw JSON `raw`.
fn raw_default(type_name: &str, raw: &str) -> String {
    format!(r#"{{"k":{{"type":"{type_name}","default":{raw},"label":"a"}}}}"#)
}

#[test]
fn a_number_gives_its_default_and_its_limits() {
    let option = parsed(&typed("number", 3));
    assert_eq!(
        option.option_type(),
        &OptionType::Number {
            min: None,
            max: None,
            step: None
        }
    );
    assert_eq!(option.default_value(), &OptionValue::Number(3.0));
    let option = parsed(&set(
        set(set(typed("number", 0.5), "min", -1), "max", 2.5),
        "step",
        0.25,
    ));
    assert_eq!(
        option.option_type(),
        &OptionType::Number {
            min: Some(-1.0),
            max: Some(2.5),
            step: Some(0.25)
        }
    );
    assert_eq!(option.default_value(), &OptionValue::Number(0.5));
}

#[test]
fn an_integer_gives_its_default_and_its_limits() {
    let option = parsed(&typed("integer", 3));
    assert_eq!(
        option.option_type(),
        &OptionType::Integer {
            min: None,
            max: None
        }
    );
    assert_eq!(option.default_value(), &OptionValue::Integer(3));
    let option = parsed(&set(
        set(typed("integer", 0), "min", i64::MIN),
        "max",
        i64::MAX,
    ));
    assert_eq!(
        option.option_type(),
        &OptionType::Integer {
            min: Some(i64::MIN),
            max: Some(i64::MAX)
        }
    );
    for default in [i64::MIN, -1, i64::MAX] {
        let option = parsed(&typed("integer", default));
        assert_eq!(option.default_value(), &OptionValue::Integer(default));
    }
}

#[test]
fn a_default_at_a_bound_is_valid_and_the_next_value_outside_is_refused() {
    for type_name in ["number", "integer"] {
        let bounded = |default: i64| set(set(typed(type_name, default), "min", -2), "max", 5);
        for default in [-2, 5] {
            parsed(&bounded(default));
        }
        for (default, next_step) in [
            (
                -3,
                "which is below the minimum -2. Write -2 or a larger number.",
            ),
            (
                6,
                "which is above the maximum 5. Write 5 or a smaller number.",
            ),
        ] {
            let case = format!("{type_name} {default}");
            let text = manifest(&one(&bounded(default)));
            let error = Manifest::parse(&text).expect_err(&case);
            assert_eq!(error.field(), Some("options.k.default"), "{case}");
            let message = error.to_string();
            assert!(message.contains(next_step), "{case}: {message}");
        }
    }
}

#[test]
fn equal_bounds_are_valid_and_a_maximum_below_the_minimum_is_refused() {
    for type_name in ["number", "integer"] {
        parsed(&set(set(typed(type_name, 4), "min", 4), "max", 4));
        assert_refused(
            &one(&set(set(typed(type_name, 4), "min", 5), "max", 4)),
            "options.k.max",
            "Write a maximum that is not below the minimum.",
        );
    }
}

#[test]
fn a_step_is_only_a_hint() {
    let option = parsed(&set(typed("number", 0.3), "step", 0.25));
    assert_eq!(option.default_value(), &OptionValue::Number(0.3));
}

#[test]
fn a_step_that_is_not_above_zero_is_refused() {
    for step in [json!(0), json!(-1), json!(-0.0)] {
        assert_refused(
            &one(&set(typed("number", 1), "step", step)),
            "options.k.step",
            "Write a number above 0.",
        );
    }
}

#[test]
fn a_limit_of_a_number_that_is_not_a_number_is_refused() {
    for field in ["min", "max", "step"] {
        for value in [json!(null), json!("1"), json!(true), json!([1])] {
            assert_refused(
                &one(&set(typed("number", 1), field, value)),
                &format!("options.k.{field}"),
                "Write a number.",
            );
        }
        assert_refused(
            &format!(r#"{{"k":{{"type":"number","default":1,"label":"a","{field}":1e999}}}}"#),
            &format!("options.k.{field}"),
            "Use numbers in the range of a 64-bit float",
        );
    }
}

#[test]
fn a_default_that_is_not_a_number_is_refused() {
    for default in [json!(null), json!("1"), json!(true), json!({})] {
        assert_refused(
            &one(&typed("number", default)),
            "options.k.default",
            "Write a number.",
        );
    }
    assert_refused(
        &raw_default("number", "1e999"),
        "options.k.default",
        "Use numbers in the range of a 64-bit float",
    );
}

#[test]
fn a_value_that_is_not_an_integer_is_refused() {
    let next_step = "but not a plain integer in the range. Write an integer from \
        -9223372036854775808 to 9223372036854775807, with no decimal point and no exponent. \
        Write 0, not -0.";
    for raw in [
        "3.0",
        "3.5",
        "-0",
        "1e2",
        "9223372036854775808",
        "-9223372036854775809",
        "null",
        "\"3\"",
        "true",
    ] {
        assert_refused(&raw_default("integer", raw), "options.k.default", next_step);
        for field in ["min", "max"] {
            assert_refused(
                &format!(r#"{{"k":{{"type":"integer","default":1,"label":"a","{field}":{raw}}}}}"#),
                &format!("options.k.{field}"),
                next_step,
            );
        }
    }
}

#[test]
fn a_field_that_a_number_or_an_integer_does_not_have_is_refused() {
    for field in ["max_length", "values"] {
        assert_refused(
            &one(&set(typed("number", 1), field, 1)),
            &format!("options.k.{field}"),
            "The permitted fields are `type`, `default`, `label`, `help`, `min`, `max`, `step`.",
        );
    }
    for field in ["step", "max_length", "values"] {
        assert_refused(
            &one(&set(typed("integer", 1), field, 1)),
            &format!("options.k.{field}"),
            "The permitted fields are `type`, `default`, `label`, `help`, `min`, `max`.",
        );
    }
}

/// The multi-byte texts of the acceptance criteria.
const MULTI_BYTE: [&str; 3] = ["日本語", "🎉", "café"];

/// An `enum` option with the values `values` and the default `default`.
fn choice(values: impl Into<Value>, default: impl Into<Value>) -> Value {
    set(typed("enum", default), "values", values)
}

#[test]
fn a_string_gives_its_default_and_its_limit() {
    let option = parsed(&typed("string", "text"));
    assert_eq!(
        option.option_type(),
        &OptionType::String { max_length: None }
    );
    assert_eq!(
        option.default_value(),
        &OptionValue::Text("text".to_owned())
    );
    let option = parsed(&set(typed("string", ""), "max_length", u64::MAX));
    assert_eq!(
        option.option_type(),
        &OptionType::String {
            max_length: Some(u64::MAX)
        }
    );
    for text in MULTI_BYTE {
        let option = parsed(&typed("string", text));
        assert_eq!(option.default_value(), &OptionValue::Text(text.to_owned()));
    }
}

#[test]
fn a_maximum_length_counts_characters() {
    let limited = |default: &str, max: u64| set(typed("string", default), "max_length", max);
    for (default, max) in [("", 0), ("abc", 3), ("日本語", 3), ("🎉", 1), ("café", 4)] {
        parsed(&limited(default, max));
    }
    for (default, max, next_step) in [
        ("a", 0, "has a length of 1. Write at most 0 characters."),
        ("abcd", 3, "has a length of 4. Write at most 3 characters."),
        (
            "日本語🎉",
            3,
            "has a length of 4. Write at most 3 characters.",
        ),
        ("café", 3, "has a length of 4. Write at most 3 characters."),
    ] {
        assert_refused(&one(&limited(default, max)), "options.k.default", next_step);
    }
}

#[test]
fn a_maximum_length_that_is_not_a_count_is_refused() {
    let next_step = "but not a plain integer in the range. Write an integer from 0 to \
        18446744073709551615, with no decimal point and no exponent. Write 0, not -0.";
    for raw in [
        "-1",
        "3.0",
        "-0",
        "1e2",
        "18446744073709551616",
        "null",
        "\"3\"",
    ] {
        assert_refused(
            &format!(r#"{{"k":{{"type":"string","default":"","label":"a","max_length":{raw}}}}}"#),
            "options.k.max_length",
            next_step,
        );
    }
}

#[test]
fn a_default_that_is_not_a_string_is_refused() {
    for default in [json!(null), json!(3), json!(true), json!([])] {
        assert_refused(
            &one(&typed("string", default)),
            "options.k.default",
            "Write a string.",
        );
    }
}

#[test]
fn an_enum_gives_its_values_and_its_default() {
    let values = ["b", "a", "", "日本語", "🎉", "café"];
    for default in values {
        let option = parsed(&choice(json!(values), default));
        assert_eq!(
            option.option_type(),
            &OptionType::Enum {
                values: values.map(str::to_owned).to_vec()
            }
        );
        assert_eq!(
            option.default_value(),
            &OptionValue::Choice(default.to_owned())
        );
    }
}

#[test]
fn an_enum_without_values_is_refused() {
    assert_refused(
        &one(&typed("enum", "a")),
        "options.k.values",
        "is absent. Add it: write ",
    );
    for (values, next_step) in [
        (json!([]), "is empty. Write at least one string."),
        (json!(null), "is null. Write an array of strings."),
        (json!("a"), "is a string. Write an array of strings."),
        (json!(["a", 1]), "holds a number. Write only strings."),
        (
            json!(["a", "日本語", "a"]),
            "holds \"a\" two times. Remove one of them.",
        ),
    ] {
        assert_refused(&one(&choice(values, "a")), "options.k.values", next_step);
    }
}

#[test]
fn a_default_that_is_not_a_value_of_the_enum_is_refused() {
    for default in [json!("c"), json!("A"), json!(""), json!(null), json!(1)] {
        assert_refused(
            &one(&choice(json!(["a", "b"]), default)),
            "options.k.default",
            "Write one of \"a\", \"b\".",
        );
    }
}

#[test]
fn a_field_that_a_string_or_an_enum_does_not_have_is_refused() {
    for field in ["min", "max", "step", "values"] {
        assert_refused(
            &one(&set(typed("string", ""), field, 1)),
            &format!("options.k.{field}"),
            "The permitted fields are `type`, `default`, `label`, `help`, `max_length`.",
        );
    }
    for field in ["min", "max", "step", "max_length"] {
        assert_refused(
            &one(&set(choice(json!(["a"]), "a"), field, 1)),
            &format!("options.k.{field}"),
            "The permitted fields are `type`, `default`, `label`, `help`, `values`.",
        );
    }
}

/// One option of one type, with values that a project can set.
struct Case {
    option: Value,
    default: OptionValue,
    /// A value of the project, and the typed value of it.
    set: (Value, OptionValue),
    /// A value of a different type, and the next step.
    wrong_type: (Value, &'static str),
    /// Each value outside the limits, and the next step.
    outside: Vec<(Value, &'static str)>,
}

/// One case for each of the five types.
fn cases() -> Vec<Case> {
    let bounded = |option: Value| set(set(option, "min", 0), "max", 10);
    vec![
        Case {
            option: bounded(typed("number", 1.5)),
            default: OptionValue::Number(1.5),
            set: (json!(10), OptionValue::Number(10.0)),
            wrong_type: (json!("2"), "Write a number."),
            outside: vec![
                (json!(-0.5), "Write 0 or a larger number."),
                (json!(10.5), "Write 10 or a smaller number."),
            ],
        },
        Case {
            option: bounded(typed("integer", 1)),
            default: OptionValue::Integer(1),
            set: (json!(0), OptionValue::Integer(0)),
            wrong_type: (json!(2.0), "with no decimal point and no exponent."),
            outside: vec![
                (json!(-1), "Write 0 or a larger number."),
                (json!(11), "Write 10 or a smaller number."),
            ],
        },
        Case {
            option: typed("boolean", true),
            default: OptionValue::Boolean(true),
            set: (json!(false), OptionValue::Boolean(false)),
            wrong_type: (json!("false"), "Write `true` or `false`."),
            outside: vec![],
        },
        Case {
            option: set(typed("string", "a"), "max_length", 3),
            default: OptionValue::Text("a".to_owned()),
            set: (json!("日本語"), OptionValue::Text("日本語".to_owned())),
            wrong_type: (json!(1), "Write a string."),
            outside: vec![(json!("日本語🎉"), "Write at most 3 characters.")],
        },
        Case {
            option: choice(json!(["a", "café"]), "a"),
            default: OptionValue::Choice("a".to_owned()),
            set: (json!("café"), OptionValue::Choice("café".to_owned())),
            wrong_type: (json!(1), "Write one of \"a\", \"café\"."),
            outside: vec![(json!("b"), "Write one of \"a\", \"café\".")],
        },
    ]
}

/// The typed options of the manifest with `options` for the project that has
/// the options `project`.
fn typed_options(options: &str, project: Value) -> Result<Vec<OptionEntry>, OptionError> {
    let manifest = Manifest::parse(&manifest(options)).expect(options);
    manifest.typed_options(project.as_object().unwrap())
}

/// Makes sure that the project is refused for `key`, with `next_step`.
fn assert_project_refused(options: &str, project: Value, key: &str, next_step: &str) {
    let case = format!("{options} {project}");
    let error = typed_options(options, project).expect_err(&case);
    assert_eq!(error.key(), key, "{case}: {error}");
    assert_eq!(error.plugin().as_str(), "my-filter", "{case}");
    let message = error.to_string();
    let start = format!("the option `{key}` of the plugin `my-filter` 1.0.0 ");
    assert!(message.starts_with(&start), "{case}: {message}");
    assert!(message.contains(next_step), "{case}: {message}");
}

/// The values of the entries.
fn values(entries: Vec<OptionEntry>) -> Vec<OptionValue> {
    entries.into_iter().map(|entry| entry.value).collect()
}

#[test]
fn an_absent_key_gets_the_default() {
    for case in cases() {
        let entries = typed_options(&one(&case.option), json!({})).unwrap();
        assert_eq!(values(entries), [case.default], "{}", case.option);
    }
}

#[test]
fn a_value_of_the_project_replaces_the_default() {
    for case in cases() {
        let (value, expected) = case.set;
        let entries = typed_options(&one(&case.option), json!({ "k": value })).unwrap();
        assert_eq!(values(entries), [expected], "{}", case.option);
    }
}

#[test]
fn a_value_that_breaks_the_rule_of_its_option_is_refused() {
    for case in cases() {
        let options = one(&case.option);
        let (value, next_step) = case.wrong_type;
        assert_project_refused(&options, json!({ "k": value }), "k", next_step);
        assert_project_refused(&options, json!({ "k": null }), "k", next_step);
        for (value, next_step) in case.outside {
            assert_project_refused(&options, json!({ "k": value }), "k", next_step);
        }
    }
}

#[test]
fn a_check_of_one_value_agrees_with_the_typed_options() {
    for case in cases() {
        let option = parsed(&case.option);
        let (value, expected) = case.set;
        assert_eq!(option.check(&value), Ok(expected), "{option:?}");

        let (wrong_type, next_step) = case.wrong_type;
        let mut bad = case.outside;
        bad.extend([(wrong_type, next_step), (Value::Null, next_step)]);
        for (value, next_step) in bad {
            let problem = option.check(&value).expect_err(&value.to_string());
            assert!(problem.contains(next_step), "{value}: {problem}");
            // The two callers write a different subject before the same text.
            let refused = typed_options(&one(&case.option), json!({ "k": value })).unwrap_err();
            assert_eq!(refused.problem, problem);
        }
    }
}

#[test]
fn a_typed_value_as_json_gives_the_typed_value_back() {
    for case in cases() {
        let option = parsed(&case.option);
        for value in [case.default, case.set.1] {
            let json = Value::from(value.clone());
            assert_eq!(option.check(&json), Ok(value), "{json}");
        }
    }
}

#[test]
fn a_multi_byte_value_of_the_project_comes_back_unchanged() {
    for text in MULTI_BYTE {
        let entries = typed_options(&one(&typed("string", "")), json!({ "k": text })).unwrap();
        assert_eq!(values(entries), [OptionValue::Text(text.to_owned())]);
    }
}

#[test]
fn a_key_that_the_manifest_does_not_declare_is_refused() {
    let next_step = "Remove the key from the project, \
                     or install a version of the plugin that declares it.";
    for key in ["other", "K", "日本語 🎉 café", ""] {
        for case in cases() {
            assert_project_refused(&one(&case.option), json!({ key: 1 }), key, next_step);
        }
        assert_project_refused("{}", json!({ key: null }), key, next_step);
    }
}

#[test]
fn an_unknown_key_is_reported_before_a_bad_value() {
    assert_project_refused(
        &one(&boolean()),
        json!({"k": 1, "z": 1}),
        "z",
        "Remove the key from the project",
    );
}

#[test]
fn the_entries_are_in_the_declared_order() {
    let option = typed("integer", 0);
    let options = format!(r#"{{"zoom":{option},"alpha":{option},"m":{option}}}"#);
    let entries = typed_options(&options, json!({"m": 3, "alpha": 2})).unwrap();
    let answer: Vec<(&str, &OptionValue)> = entries
        .iter()
        .map(|entry| (entry.key.as_str(), &entry.value))
        .collect();
    assert_eq!(
        answer,
        [
            ("zoom", &OptionValue::Integer(0)),
            ("alpha", &OptionValue::Integer(2)),
            ("m", &OptionValue::Integer(3)),
        ]
    );
}

#[test]
fn a_message_escapes_the_control_characters_of_a_key() {
    let key = "日本語\u{1b}[2J\n";
    let refused = Manifest::parse(&manifest(&json!({ key: 1 }).to_string())).unwrap_err();
    let undeclared = typed_options("{}", json!({ key: 1 })).unwrap_err();
    assert_eq!(refused.field(), Some(format!("options.{key}").as_str()));
    assert_eq!(undeclared.key(), key);
    for message in [refused.to_string(), undeclared.to_string()] {
        assert!(message.contains(r"日本語\u{1b}[2J\n`"), "{message:?}");
    }
}

#[test]
fn an_object_that_json_cannot_hold_names_its_field() {
    let next_step = "Use numbers in the range of a 64-bit float, and valid Unicode text.";
    for (options, field) in [
        (r#"{"\ud800":{}}"#, "options"),
        (r#"{"k":{"\ud800":1}}"#, "options.k"),
        (r#"{"k":1e999}"#, "options.k"),
    ] {
        assert_refused(options, field, next_step);
    }
}
