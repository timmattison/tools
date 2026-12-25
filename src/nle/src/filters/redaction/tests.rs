//! Tests for the redaction filter.

use std::sync::Arc;

use super::*;
use crate::filters;
use crate::filters::fast_forward::{self, Mode};
use crate::filters::time_dilation::{self, Speed};
use crate::types::{EditProject, Event, EventType, Recording, Seconds};

fn out(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    }
}

fn inp(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Input,
        data: data.to_string(),
    }
}

fn text(find: &str, replacement: &str) -> Redaction {
    Redaction::new(
        Find::Text(find.to_string()),
        Replacement::Text(replacement.to_string()),
        false,
    )
    .unwrap()
}

fn run(events: Vec<Event>, redaction: &Redaction) -> Vec<Event> {
    filters::registry()
        .run(events, &[applied(FilterRegion::All, redaction)])
        .unwrap()
}

fn datas(events: &[Event]) -> Vec<&str> {
    events.iter().map(|e| e.data.as_str()).collect()
}

#[test]
fn the_registry_holds_the_redaction_filter() {
    assert!(filters::registry().contains(&kind()));
}

#[test]
fn text_is_replaced_in_one_output_event() {
    let got = run(
        vec![out(1.0, "token=hunter2\r\n")],
        &text("hunter2", "[REDACTED]"),
    );
    assert_eq!(datas(&got), vec!["token=[REDACTED]\r\n"]);
}

#[test]
fn input_events_and_times_stay() {
    let got = run(
        vec![out(1.0, "a hunter2"), inp(2.5, "hunter2"), out(4.0, "b")],
        &text("hunter2", "x"),
    );
    assert_eq!(datas(&got), vec!["a x", "hunter2", "b"]);
    assert_eq!(
        got.iter().map(|e| e.time).collect::<Vec<_>>(),
        vec![1.0, 2.5, 4.0]
    );
    assert_eq!(got[1].event_type, EventType::Input);
}

#[test]
fn a_match_split_across_two_output_events_is_replaced() {
    let got = run(
        vec![out(1.0, "hun"), out(1.1, "ter2")],
        &text("hunter2", "[REDACTED]"),
    );
    assert_eq!(datas(&got), vec!["[REDACTED]", ""]);
}

#[test]
fn an_input_event_between_two_output_events_does_not_break_a_match() {
    let got = run(
        vec![out(1.0, "hun"), inp(1.05, "x"), out(1.1, "ter2")],
        &text("hunter2", "[R]"),
    );
    assert_eq!(datas(&got), vec!["[R]", "x", ""]);
}

#[test]
fn multi_byte_text_split_across_events_is_replaced() {
    let got = run(
        vec![out(1.0, "日本"), out(1.1, "語 🎉 café")],
        &text("日本語", "?"),
    );
    assert_eq!(datas(&got), vec!["?", " 🎉 café"]);
}

fn one(data: &str, find: &str, replacement: &str) -> String {
    let got = run(vec![out(1.0, data)], &text(find, replacement));
    got.into_iter().map(|e| e.data).collect()
}

#[test]
fn escape_codes_around_a_match_stay() {
    assert_eq!(
        one("\x1b[31mhunter2\x1b[0m", "hunter2", "[R]"),
        "\x1b[31m[R]\x1b[0m"
    );
}

#[test]
fn text_that_looks_like_the_parameters_of_an_escape_code_is_not_found() {
    assert_eq!(one("\x1b[31mred", "31", "X"), "\x1b[31mred");
    assert_eq!(one("\x1b[31mred", "[31m", "X"), "\x1b[31mred");
}

#[test]
fn a_match_across_an_escape_code_keeps_the_code() {
    assert_eq!(
        one("hun\x1b[1mter2", "hunter2", "[REDACTED]"),
        "[REDACTED]\x1b[1m"
    );
}

#[test]
fn an_escape_code_split_across_events_is_one_code() {
    let got = run(vec![out(1.0, "\x1b[3"), out(1.1, "1m x")], &text("1m", "Z"));
    assert_eq!(datas(&got), vec!["\x1b[3", "1m x"]);
}

#[test]
fn an_osc_title_is_searched() {
    assert_eq!(
        one("\x1b]0;user@prod-db\x07", "prod-db", "HOST"),
        "\x1b]0;user@HOST\x07"
    );
    assert_eq!(
        one("\x1b]0;user@prod-db\x1b\\x", "prod-db", "HOST"),
        "\x1b]0;user@HOST\x1b\\x"
    );
}

#[test]
fn a_match_does_not_span_visible_text_and_an_osc_payload() {
    assert_eq!(one("ab\x1b]0;cd\x07", "b0", "X"), "ab\x1b]0;cd\x07");
    assert_eq!(one("ab\x1b]0;cd\x07", "bcd", "X"), "ab\x1b]0;cd\x07");
}

#[test]
fn the_content_of_a_device_control_string_is_not_searched() {
    assert_eq!(
        one("\x1bPqhunter2\x1b\\ hunter2", "hunter2", "X"),
        "\x1bPqhunter2\x1b\\ X"
    );
    assert_eq!(
        one("\x1b_Gkitty-hunter2\x1b\\", "hunter2", "X"),
        "\x1b_Gkitty-hunter2\x1b\\"
    );
}

#[test]
fn a_charset_escape_is_not_text() {
    assert_eq!(one("\x1b(Bhello", "B", "X"), "\x1b(Bhello");
    assert_eq!(one("\x1b(BBello", "B", "X"), "\x1b(BXello");
}

#[test]
fn a_bare_escape_does_not_swallow_the_text_after_it() {
    assert_eq!(one("\x1b\x1b\rhunter2", "hunter2", "X"), "\x1b\x1b\rX");
    assert_eq!(one("a\x1b", "a", "X"), "X\x1b");
}

/// Mask each run of digits in the events with asterisks, and give the data of
/// each event.
fn digits_masked(events: Vec<Event>) -> Vec<String> {
    masked(
        Find::Regex(r"\d+".to_string()),
        Replacement::Asterisks,
        events,
    )
    .into_iter()
    .map(|event| event.data)
    .collect()
}

#[test]
fn an_unterminated_osc_ends_at_the_next_escape() {
    assert_eq!(
        digits_masked(vec![out(1.0, "\x1b]0;t1\x1b[31mred")]),
        vec!["\x1b]0;t*\x1b[31mred"]
    );
}

#[test]
fn the_number_of_an_osc_sequence_is_not_searched() {
    for (data, want) in [
        ("\x1b]0;t1\x07", "\x1b]0;t*\x07"),
        ("\x1b]8;;http://h/1\x1b\\", "\x1b]8;;http://h/*\x1b\\"),
        ("\x1b]133;A\x07", "\x1b]133;A\x07"),
        ("\x1b]104\x07", "\x1b]104\x07"),
    ] {
        assert_eq!(digits_masked(vec![out(1.0, data)]), vec![want], "{data:?}");
    }
    assert_eq!(one("\x1b]0;title\x07", "0", "X"), "\x1b]0;title\x07");
}

#[test]
fn an_osc_number_split_across_events_is_one_number() {
    assert_eq!(
        digits_masked(vec![out(1.0, "\x1b]"), out(1.1, "2;t1\x07")]),
        vec!["\x1b]", "2;t*\x07"]
    );
    assert_eq!(
        digits_masked(vec![out(1.0, "\x1b]13"), out(1.1, "37;File=1\x07")]),
        vec!["\x1b]13", "37;File=1\x07"]
    );
}

#[test]
fn the_base64_data_of_osc_52_and_osc_1337_is_not_searched() {
    for data in [
        "\x1b]52;c;aHVudGVyMg1=\x07",
        "\x1b]1337;File=inline=1:aGVsbG8x\x07",
        "\x1b]01337;File=inline=1:aGVsbG8x\x1b\\",
        "\x1b]1337;MultipartFile=name=aGVsbG8x;size=12\x07",
        "\x1b]1337;FilePart=aGVsbG8x\x07",
        "\x1b]1337;Copy=:aGVsbG8x\x07",
        "\x1b]1337;SetUserVar=k=aGVsbG8x\x07",
        "\x1b]1337;SetBadgeFormat=aGVsbG8x\x07",
        "\x1b]1337;SetBackgroundImageFile=aGVsbG8x\x07",
        "\x1b]1337;ReportVariable=aGVsbG8x\x07",
        "\x1b]1337;OpenURL=:aGVsbG8x\x07",
        "\x1b]1337;SetProfileProperty=Name=aGVsbG8x\x07",
    ] {
        assert_eq!(digits_masked(vec![out(1.0, data)]), vec![data], "{data:?}");
    }
}

#[test]
fn the_plain_values_of_osc_1337_are_searched() {
    for (data, want) in [
        (
            "\x1b]1337;RemoteHost=tim@host\x07",
            "\x1b]1337;RemoteHost=X@host\x07",
        ),
        (
            "\x1b]1337;CurrentDir=/Users/tim\x07",
            "\x1b]1337;CurrentDir=/Users/X\x07",
        ),
        (
            "\x1b]01337;CurrentDir=/Users/tim\x1b\\",
            "\x1b]01337;CurrentDir=/Users/X\x1b\\",
        ),
    ] {
        assert_eq!(one(data, "tim", "X"), want, "{data:?}");
    }
    assert_value_masked(
        Preset::Hostname,
        "\x1b]1337;RemoteHost=tim@",
        "db.prod.local",
        "\x07",
    );
}

#[test]
fn the_key_of_an_osc_1337_command_is_not_searched() {
    assert_eq!(
        one("\x1b]1337;CurrentDir=/srv\x07", "Dir", "X"),
        "\x1b]1337;CurrentDir=/srv\x07"
    );
    assert_eq!(
        one("\x1b]1337;SetMark\x07", "Mark", "X"),
        "\x1b]1337;SetMark\x07"
    );
}

#[test]
fn an_unterminated_string_ends_at_the_next_escape() {
    for intro in ['P', 'X', '^', '_'] {
        assert_eq!(
            one(
                &format!("\x1b{intro}q\x1b[0m$ echo hunter2"),
                "hunter2",
                "X"
            ),
            format!("\x1b{intro}q\x1b[0m$ echo X")
        );
    }
}

#[test]
fn can_and_sub_end_an_osc_sequence_and_a_string() {
    for c in ['\x18', '\x1a'] {
        assert_eq!(
            one(&format!("\x1bPq{c}hunter2"), "hunter2", "X"),
            format!("\x1bPq{c}X")
        );
        assert_eq!(
            one(&format!("ab\x1b]0;t{c}cd"), "abcd", "X"),
            format!("X\x1b]0;t{c}")
        );
    }
}

#[test]
fn multi_byte_text_beside_escape_codes_is_replaced() {
    assert_eq!(
        one("\x1b[1m日本語\x1b[0m café", "日本語", "?"),
        "\x1b[1m?\x1b[0m café"
    );
}

fn masked(find: Find, replacement: Replacement, events: Vec<Event>) -> Vec<Event> {
    run(events, &Redaction::new(find, replacement, false).unwrap())
}

fn find_text(text: &str) -> Find {
    Find::Text(text.to_string())
}

#[test]
fn asterisks_take_one_column_for_each_column_of_the_match() {
    let got = masked(
        find_text("hunter2"),
        Replacement::Asterisks,
        vec![out(1.0, "a hunter2 b")],
    );
    assert_eq!(datas(&got), vec!["a ******* b"]);
}

#[test]
fn blocks_take_one_column_for_each_column_of_the_match() {
    let got = masked(
        find_text("hunter2"),
        Replacement::Blocks,
        vec![out(1.0, "hunter2")],
    );
    assert_eq!(datas(&got), vec![BLOCK.to_string().repeat(7)]);
}

#[test]
fn a_wide_character_takes_two_columns() {
    let got = masked(
        find_text("パスワード"),
        Replacement::Asterisks,
        vec![out(1.0, "パスワード")],
    );
    assert_eq!(datas(&got), vec!["**********"]);
}

#[test]
fn accented_text_keeps_its_width() {
    let got = masked(
        find_text("café"),
        Replacement::Asterisks,
        vec![out(1.0, "un café!")],
    );
    assert_eq!(datas(&got), vec!["un ****!"]);
}

#[test]
fn a_combining_mark_adds_no_column() {
    let got = masked(
        find_text("cafe\u{301}"),
        Replacement::Asterisks,
        vec![out(1.0, "cafe\u{301}")],
    );
    assert_eq!(datas(&got), vec!["****"]);
}

#[test]
fn control_characters_inside_a_match_stay() {
    let got = masked(
        Find::Regex("a\r\nb".to_string()),
        Replacement::Asterisks,
        vec![out(1.0, "a\r\nb")],
    );
    assert_eq!(datas(&got), vec!["*\r\n*"]);
}

#[test]
fn a_match_across_events_is_masked_in_each_piece() {
    let got = masked(
        find_text("hunter2"),
        Replacement::Asterisks,
        vec![out(1.0, "hun"), out(1.1, "ter2")],
    );
    assert_eq!(datas(&got), vec!["***", "****"]);
}

#[test]
fn a_mask_skips_the_escape_codes_inside_a_match() {
    let got = masked(
        find_text("hunter2"),
        Replacement::Blocks,
        vec![out(1.0, "hun\x1b[1mter2")],
    );
    assert_eq!(
        datas(&got),
        vec![format!(
            "{}\x1b[1m{}",
            "\u{2588}".repeat(3),
            "\u{2588}".repeat(4)
        )]
    );
}

fn with_input(find: &str, replacement: &str, events: Vec<Event>) -> Vec<Event> {
    let redaction = Redaction::new(
        find_text(find),
        Replacement::Text(replacement.to_string()),
        true,
    )
    .unwrap();
    run(events, &redaction)
}

#[test]
fn input_events_are_redacted_when_the_option_says_so() {
    let got = with_input(
        "hunter2",
        "X",
        vec![out(1.0, "hunter2"), inp(2.0, "hunter2\r")],
    );
    assert_eq!(datas(&got), vec!["X", "X\r"]);
    assert_eq!(got[1].event_type, EventType::Input);
}

#[test]
fn input_events_stay_when_the_option_is_off() {
    let got = run(vec![inp(2.0, "hunter2\r")], &text("hunter2", "X"));
    assert_eq!(datas(&got), vec!["hunter2\r"]);
}

#[test]
fn output_and_input_are_separate_streams() {
    let got = with_input("hunter2", "X", vec![out(1.0, "hun"), inp(1.1, "ter2")]);
    assert_eq!(datas(&got), vec!["hun", "ter2"]);
}

#[test]
fn a_match_across_input_events_is_replaced() {
    let got = with_input(
        "hunter2",
        "X",
        vec![inp(1.0, "hun"), out(1.05, "echo"), inp(1.1, "ter2")],
    );
    assert_eq!(datas(&got), vec!["X", "echo", ""]);
}

#[test]
fn a_string_introducer_in_input_is_a_key() {
    for intro in ["P", "X", "^", "_", "]"] {
        let got = with_input(
            "hunter2",
            "X",
            vec![inp(1.0, "\x1b"), inp(1.1, intro), inp(2.0, "hunter2\r")],
        );
        assert_eq!(datas(&got), vec!["\x1b", intro, "X\r"]);
    }
}

fn refusal(find: Find, replacement: Replacement) -> String {
    match Redaction::new(find, replacement, false) {
        Err(NleError::InvalidRedaction(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn an_empty_pattern_is_refused() {
    let none = Replacement::Asterisks;
    assert_eq!(
        refusal(find_text(""), none.clone()),
        "the text to find is empty"
    );
    assert_eq!(
        refusal(Find::Regex(String::new()), none),
        "the text to find is empty"
    );
}

#[test]
fn a_regular_expression_that_does_not_compile_is_refused() {
    let message = refusal(Find::Regex("(unclosed".to_string()), Replacement::Asterisks);
    assert!(
        message.starts_with("the regular expression does not compile: "),
        "{message}"
    );
}

#[test]
fn a_replacement_with_a_control_character_is_refused() {
    for bad in ["a\u{1b}[2J", "a\nb", "\u{7}", "x\u{85}"] {
        assert_eq!(
            refusal(find_text("a"), Replacement::Text(bad.to_string())),
            "the replacement holds a control character",
            "{bad:?}"
        );
    }
}

#[test]
fn a_replacement_with_multi_byte_text_is_accepted() {
    let redaction = text("hunter2", "日本語 🎉");
    let got = run(vec![out(1.0, "hunter2")], &redaction);
    assert_eq!(datas(&got), vec!["日本語 🎉"]);
}

#[test]
fn a_regular_expression_finds_matches() {
    let redaction = Redaction::new(
        Find::Regex(r"\d{3}-\d{4}".to_string()),
        Replacement::Text("###".to_string()),
        false,
    )
    .unwrap();
    let got = run(vec![out(1.0, "call 555-1234 or 555-9876")], &redaction);
    assert_eq!(datas(&got), vec!["call ### or ###"]);
}

#[test]
fn only_the_redact_group_is_replaced() {
    let redaction = Redaction::new(
        Find::Regex(r"token=(?P<redact>\w+)".to_string()),
        Replacement::Asterisks,
        false,
    )
    .unwrap();
    let got = run(vec![out(1.0, "token=abc")], &redaction);
    assert_eq!(datas(&got), vec!["token=***"]);
}

#[test]
fn a_match_that_is_empty_changes_nothing() {
    let redaction = Redaction::new(
        Find::Regex("x*".to_string()),
        Replacement::Text("!".to_string()),
        false,
    )
    .unwrap();
    let got = run(vec![out(1.0, "abc")], &redaction);
    assert_eq!(datas(&got), vec!["abc"]);
}

#[test]
fn the_accessors_give_back_the_arguments() {
    let redaction = Redaction::new(find_text("a"), Replacement::Blocks, true).unwrap();
    assert_eq!(redaction.find(), &find_text("a"));
    assert_eq!(redaction.replacement(), &Replacement::Blocks);
    assert!(redaction.includes_input());
}

fn options_json(filter: &AppliedFilter) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for key in [FIND_OPTION, REPLACE_OPTION, INPUT_OPTION] {
        if let Some(value) = filter.options.get(key) {
            map.insert(key.to_string(), value.clone());
        }
    }
    serde_json::Value::Object(map)
}

fn filter_with(options: FilterOptions) -> AppliedFilter {
    AppliedFilter {
        kind: kind(),
        region: FilterRegion::All,
        options,
    }
}

#[test]
fn the_options_have_the_shape_that_project_files_store() {
    let cases = [
        (
            Redaction::new(find_text("hunter2"), Replacement::Asterisks, false).unwrap(),
            serde_json::json!({"find":{"kind":"text","value":"hunter2"},"replace":{"kind":"asterisks"},"input":false}),
        ),
        (
            Redaction::new(Find::Regex("a+".to_string()), Replacement::Blocks, true).unwrap(),
            serde_json::json!({"find":{"kind":"regex","value":"a+"},"replace":{"kind":"blocks"},"input":true}),
        ),
        (
            text("a", "[REDACTED]"),
            serde_json::json!({"find":{"kind":"text","value":"a"},"replace":{"kind":"text","value":"[REDACTED]"},"input":false}),
        ),
    ];
    for (redaction, expected) in cases {
        let filter = applied(FilterRegion::All, &redaction);
        assert_eq!(filter.kind, kind());
        assert_eq!(options_json(&filter), expected);
    }
}

#[test]
fn redaction_of_reads_back_an_applied_filter() {
    let redaction = Redaction::new(
        Find::Regex("日本+".to_string()),
        Replacement::Text("🎉".to_string()),
        true,
    )
    .unwrap();
    let filter = applied(FilterRegion::All, &redaction);
    assert_eq!(redaction_of(&filter), Some(redaction));
}

#[test]
fn redaction_of_is_none_for_another_kind_or_bad_options() {
    let other = AppliedFilter {
        kind: FilterKind::new("time-dilation"),
        ..applied(FilterRegion::All, &text("a", "b"))
    };
    assert_eq!(redaction_of(&other), None);
    assert_eq!(redaction_of(&filter_with(FilterOptions::new())), None);
}

#[test]
fn a_missing_input_option_means_false() {
    let options = FilterOptions::new()
        .with(FIND_OPTION, serde_json::json!({"kind":"text","value":"a"}))
        .with(REPLACE_OPTION, serde_json::json!({"kind":"asterisks"}));
    let redaction = redaction_of(&filter_with(options)).unwrap();
    assert!(!redaction.includes_input());
}

#[test]
fn a_render_with_a_missing_or_bad_option_fails() {
    let good_find = serde_json::json!({"kind":"text","value":"a"});
    let good_replace = serde_json::json!({"kind":"asterisks"});
    let cases = [
        FilterOptions::new().with(REPLACE_OPTION, good_replace.clone()),
        FilterOptions::new().with(FIND_OPTION, good_find.clone()),
        FilterOptions::new()
            .with(FIND_OPTION, "a")
            .with(REPLACE_OPTION, good_replace.clone()),
        FilterOptions::new()
            .with(FIND_OPTION, good_find)
            .with(REPLACE_OPTION, good_replace)
            .with(INPUT_OPTION, "yes"),
    ];
    for options in cases {
        let result = filters::registry().run(vec![out(1.0, "a")], &[filter_with(options)]);
        match result {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains("filter \"redaction\" failed"), "{message}");
                assert!(message.contains("is missing or is not valid"), "{message}");
            }
            other => panic!("expected a render error, got {other:?}"),
        }
    }
}

#[test]
fn an_invalid_redaction_in_the_options_fails_the_render() {
    let options = FilterOptions::new()
        .with(FIND_OPTION, serde_json::json!({"kind":"text","value":""}))
        .with(REPLACE_OPTION, serde_json::json!({"kind":"asterisks"}));
    let result = filters::registry().run(vec![out(1.0, "a")], &[filter_with(options)]);
    match result {
        Err(NleError::RenderError(message)) => {
            assert!(message.contains("the text to find is empty"), "{message}");
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

#[test]
fn a_range_redacts_only_inside_the_range() {
    use crate::types::Seconds;
    let region = FilterRegion::Range {
        start: Seconds::new(2.0).unwrap(),
        end: Seconds::new(4.0).unwrap(),
    };
    let events = vec![
        out(1.0, "hunter2"),
        out(3.0, "hunter2"),
        out(5.0, "hunter2"),
    ];
    let got = filters::registry()
        .run(events, &[applied(region, &text("hunter2", "X"))])
        .unwrap();
    assert_eq!(datas(&got), vec!["hunter2", "X", "hunter2"]);
    assert_eq!(
        got.iter().map(|e| e.time).collect::<Vec<_>>(),
        vec![1.0, 3.0, 5.0]
    );
}

fn mask_with(preset: Preset, data: &str) -> String {
    let redaction = Redaction::new(Find::Preset(preset), Replacement::Asterisks, false).unwrap();
    run(vec![out(1.0, data)], &redaction).remove(0).data
}

fn assert_masked(preset: Preset, data: &str) {
    let want = "*".repeat(data.chars().count());
    assert_eq!(mask_with(preset, data), want, "{data}");
}

fn assert_unchanged(preset: Preset, data: &str) {
    assert_eq!(mask_with(preset, data), data);
}

#[test]
fn the_email_preset_masks_an_email_address() {
    assert_masked(Preset::Email, "tim@example.com");
    assert_masked(Preset::Email, "first.last+tag@mail.example.co.uk");
    assert_eq!(
        mask_with(Preset::Email, "mail tim@example.com now"),
        "mail *************** now"
    );
}

#[test]
fn the_email_preset_keeps_text_that_is_not_an_email_address() {
    assert_unchanged(Preset::Email, "user@localhost");
    assert_unchanged(Preset::Email, "a @ b.com");
}

#[test]
fn the_email_preset_keeps_multi_byte_text_around_a_match() {
    assert_eq!(
        mask_with(Preset::Email, "メール: tim@example.com 🎉"),
        "メール: *************** 🎉"
    );
}

#[test]
fn the_presets_are_listed_in_menu_order_with_their_labels() {
    assert_eq!(
        Preset::ALL,
        [
            Preset::Email,
            Preset::IpAddress,
            Preset::AwsKey,
            Preset::Token,
            Preset::Hostname
        ]
    );
    let labels: Vec<&str> = Preset::ALL.iter().map(|p| p.label()).collect();
    assert_eq!(
        labels,
        vec![
            "Email addresses",
            "IP addresses",
            "AWS keys",
            "Tokens",
            "Hostnames"
        ]
    );
}

#[test]
fn each_preset_makes_a_redaction() {
    for preset in Preset::ALL {
        let made = Redaction::new(Find::Preset(preset), Replacement::Asterisks, false);
        assert!(made.is_ok(), "{preset:?}");
    }
}

#[test]
fn a_preset_find_is_written_as_kind_and_value() {
    let json = serde_json::to_value(Find::Preset(Preset::IpAddress)).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"kind": "preset", "value": "ip-address"})
    );
    let back: Find = serde_json::from_value(json).unwrap();
    assert_eq!(back, Find::Preset(Preset::IpAddress));
}

#[test]
fn the_ip_preset_masks_ipv4_and_ipv6_addresses() {
    for address in [
        "10.0.0.1",
        "192.168.1.254",
        "2001:db8::1",
        "fe80::1ff:fe23:4567:890a",
        "2001:0db8:85a3:0000:0000:8a2e:0370:7334",
    ] {
        assert_masked(Preset::IpAddress, address);
    }
}

#[test]
fn the_ip_preset_keeps_text_that_is_not_an_ip_address() {
    for text in [
        "10:42:07",
        "1.2.3",
        "999.1.1.1",
        "v1.2.3.4",
        "aa:bb:cc:dd:ee:ff",
        "std::fs::read",
        "Dec::new",
    ] {
        assert_unchanged(Preset::IpAddress, text);
    }
}

const AWS_SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";

/// Mask `value` inside `before` and `after`. Only `value` changes.
fn assert_value_masked(preset: Preset, before: &str, value: &str, after: &str) {
    let got = mask_with(preset, &format!("{before}{value}{after}"));
    let want = format!("{before}{}{after}", "*".repeat(value.chars().count()));
    assert_eq!(got, want);
}

#[test]
fn the_aws_preset_masks_an_access_key_id() {
    assert_masked(Preset::AwsKey, "AKIAIOSFODNN7EXAMPLE");
}

#[test]
fn the_aws_preset_masks_only_the_value_of_a_secret_key() {
    assert_value_masked(Preset::AwsKey, "aws_secret_access_key = ", AWS_SECRET, "");
    assert_value_masked(Preset::AwsKey, "\"SecretAccessKey\": \"", AWS_SECRET, "\"");
    assert_value_masked(
        Preset::AwsKey,
        "AWS_SESSION_TOKEN=",
        "IQoJb3JpZ2luX2VjEXAMPLETOKEN1234567890",
        "",
    );
}

#[test]
fn the_aws_preset_keeps_a_git_sha() {
    assert_unchanged(Preset::AwsKey, "9c12c0325a1b2c3d4e5f60718293a4b5c6d7e8f9");
}

#[test]
fn the_token_preset_masks_known_token_formats() {
    let alnum36 = "aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0dE3fGh";
    assert_eq!(alnum36.len(), 36);
    let tokens = [
        format!("ghp_{alnum36}"),
        "github_pat_11ABCDEFG0abcdefghij12".to_string(),
        "xoxb-1234567890-abcdefghij".to_string(),
        "sk-ant-api03-abcdefghij0123456789".to_string(),
        "sk_live_abcdefghij012345".to_string(),
        format!("AIza{}", "abcdefghij0123456789ABCDEFGHIJ-_012"),
        format!("npm_{alnum36}"),
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.abc123_-XYZ".to_string(),
    ];
    for token in &tokens {
        assert_masked(Preset::Token, token);
    }
}

#[test]
fn the_token_preset_masks_only_the_token_after_bearer() {
    assert_value_masked(
        Preset::Token,
        "Authorization: Bearer ",
        "abc.def-ghi.jkl-mno",
        "",
    );
}

#[test]
fn the_token_preset_keeps_prose_that_holds_the_word_bearer() {
    for text in [
        "the bearer of the key",
        "his forbearer Washington",
        "bearer\nREADME.markdown",
        "forbearer\nls",
    ] {
        assert_unchanged(Preset::Token, text);
    }
}

#[test]
fn the_token_preset_keeps_text_that_is_not_a_token() {
    for text in [
        "risk-assessment-for-the-new-project-x",
        "desk-top",
        "ghp_short",
    ] {
        assert_unchanged(Preset::Token, text);
    }
}

#[test]
fn the_hostname_preset_masks_hostnames() {
    for host in [
        "api.example.com",
        "ip-10-0-0-1.ec2.internal",
        "db.prod.local",
    ] {
        assert_masked(Preset::Hostname, host);
    }
    assert_value_masked(
        Preset::Hostname,
        "https://",
        "github.com",
        "/timmattison/tools",
    );
}

#[test]
fn the_hostname_preset_keeps_file_names_and_single_labels() {
    for text in [
        "main.rs",
        "notes.txt",
        "Cargo.toml",
        "index.html",
        "localhost",
        "v1.2.3",
    ] {
        assert_unchanged(Preset::Hostname, text);
    }
}

#[test]
fn the_key_of_a_preset_is_its_serde_name_and_finds_the_preset_again() {
    for preset in Preset::ALL {
        let name = serde_json::to_value(preset).unwrap();
        assert_eq!(name, preset.key());
        assert_eq!(Preset::from_key(preset.key()), Some(preset));
    }
    assert_eq!(Preset::from_key("nope"), None);
    assert_eq!(Preset::from_key(""), None);
}

#[test]
fn a_mark_of_an_earlier_filter_keeps_its_time_through_a_redaction() {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use crate::filters::idle_compression::{self, IdleCompression};
    use crate::types::{EditProject, Recording};

    // Each output writes a character, so each event is activity. Idle
    // compression shortens each gap of 3 s or more to 0.5 s, and marks its
    // start.
    let recording = Recording {
        version: 2,
        width: 80,
        height: 24,
        timestamp: 0.0,
        duration: 10.5,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events: vec![
            out(0.5, "$ "),
            out(3.5, "echo hunter2"),
            out(7.0, "\r\nhunter2\r\n"),
        ],
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };
    let mut project = EditProject::from_recording(Arc::new(recording)).unwrap();
    project.filters = vec![idle_compression::applied(
        FilterRegion::All,
        IdleCompression::new(1.0, 0.5).unwrap(),
    )];
    let compressed = filters::registry().render_with_marks(&project).unwrap();
    assert!(
        compressed.marks.len() > 1,
        "the idle compression must mark more than one stretch: {:?}",
        compressed.marks
    );
    project
        .filters
        .push(applied(FilterRegion::All, &text("hunter2", "[REDACTED]")));

    let redacted = filters::registry()
        .render_with_marks(&project)
        .expect("the render must not fail");

    // The redaction changes the text and no time, so each mark of the idle
    // compression keeps its time and its label.
    assert_eq!(
        datas(&redacted.recording.events),
        vec!["$ ", "echo [REDACTED]", "\r\n[REDACTED]\r\n"]
    );
    assert_eq!(redacted.marks, compressed.marks);
    assert_eq!(
        redacted
            .recording
            .events
            .iter()
            .map(|event| event.time)
            .collect::<Vec<_>>(),
        compressed
            .recording
            .events
            .iter()
            .map(|event| event.time)
            .collect::<Vec<_>>()
    );
    assert_eq!(redacted.recording.duration, compressed.recording.duration);
}

// Tests of the times where a redaction changed an event.

/// A range of the timeline, in seconds.
fn range(start: f64, end: f64) -> FilterRegion {
    FilterRegion::Range {
        start: Seconds::new(start).unwrap(),
        end: Seconds::new(end).unwrap(),
    }
}

/// A project of one clip of `events`, 10 s long, with the filters
/// `filters_list`.
fn project(events: Vec<Event>, filters_list: Vec<AppliedFilter>) -> EditProject {
    let recording = Recording {
        duration: 10.0,
        events,
        ..Recording::test_fixture()
    };
    let mut project = EditProject::from_recording(Arc::new(recording)).unwrap();
    project.filters = filters_list;
    project
}

/// The times that the render of `project(events, filters_list)` gives for its
/// redactions.
fn redaction_times(events: Vec<Event>, filters_list: Vec<AppliedFilter>) -> Vec<f64> {
    filters::registry()
        .render_with_marks(&project(events, filters_list))
        .unwrap()
        .redactions
}

#[test]
fn the_render_gives_the_time_of_each_event_that_a_redaction_changes() {
    let events = vec![
        out(1.0, "café 日本語 🎉"),
        out(2.0, "日本 only"),
        out(3.0, "plain"),
        out(4.0, "again 日本語"),
    ];
    let filter = applied(FilterRegion::All, &text("日本語", "[R]"));
    assert_eq!(redaction_times(events, vec![filter]), vec![1.0, 4.0]);
}

#[test]
fn a_match_that_crosses_two_events_gives_the_time_of_each_one() {
    // The second match is cut inside its text of 3-byte characters. The event
    // at 3 s becomes empty, and it stays in the list.
    let events = vec![
        out(0.5, "$ "),
        out(1.0, "hun"),
        out(1.25, "ter2"),
        out(2.0, "日本"),
        out(3.0, "語"),
        out(4.0, "end"),
    ];
    let secrets = Redaction::new(
        Find::Regex("hunter2|日本語".to_string()),
        Replacement::Text("[R]".to_string()),
        false,
    )
    .unwrap();
    assert_eq!(
        redaction_times(events, vec![applied(FilterRegion::All, &secrets)]),
        vec![1.0, 1.25, 2.0, 3.0]
    );
}

#[test]
fn a_match_that_the_replacement_does_not_change_gives_no_time() {
    let stars = Redaction::new(
        Find::Regex(r"\*+|key".to_string()),
        Replacement::Asterisks,
        false,
    )
    .unwrap();
    let events = vec![out(1.0, "***"), out(2.0, "key")];
    assert_eq!(
        redaction_times(events, vec![applied(FilterRegion::All, &stars)]),
        vec![2.0]
    );
}

#[test]
fn an_input_event_gives_its_time_only_when_the_redaction_includes_the_input() {
    let events = vec![inp(1.0, "key"), out(2.0, "key"), inp(3.0, "k")];
    for (include_input, expected) in [(false, vec![2.0]), (true, vec![1.0, 2.0])] {
        let redaction = Redaction::new(
            Find::Text("key".to_string()),
            Replacement::Blocks,
            include_input,
        )
        .unwrap();
        assert_eq!(
            redaction_times(events.clone(), vec![applied(FilterRegion::All, &redaction)]),
            expected,
            "include_input: {include_input}"
        );
    }
}

#[test]
fn a_redaction_of_a_range_gives_the_times_on_the_timeline_of_its_events() {
    let events = [1.0, 3.0, 4.0, 6.0].map(|time| out(time, "key")).to_vec();
    let filter = applied(range(3.0, 6.0), &text("key", "x"));
    assert_eq!(redaction_times(events, vec![filter]), vec![3.0, 4.0]);
}

#[test]
fn each_redaction_gives_the_events_that_it_changes_in_time_order() {
    // The second redaction finds the text that the first one wrote at 5 s, and
    // an event of its own at 1 s.
    let events = vec![out(1.0, "two"), out(5.0, "one"), out(7.0, "three")];
    let filters_list = vec![
        applied(FilterRegion::All, &text("one", "two")),
        applied(FilterRegion::All, &text("two", "x")),
    ];
    assert_eq!(redaction_times(events, filters_list), vec![1.0, 5.0, 5.0]);
}

#[test]
fn a_filter_of_another_kind_that_changes_an_event_gives_no_time() {
    let mut registry = filters::registry();
    let capitals = FilterKind::new("capitals");
    registry.register_span(capitals.clone(), |mut span, _, _| {
        for event in &mut span.events {
            event.data = event.data.to_uppercase();
        }
        Ok(span)
    });
    let filter = AppliedFilter {
        kind: capitals,
        region: FilterRegion::All,
        options: FilterOptions::new(),
    };
    let project = project(vec![out(1.0, "key")], vec![filter]);

    let rendered = registry.render_with_marks(&project).unwrap();

    assert_eq!(datas(&rendered.recording.events), vec!["KEY"]);
    assert_eq!(rendered.redactions, Vec::<f64>::new());
}

#[test]
fn a_redaction_after_a_filter_that_moves_time_gives_the_times_before_that_filter() {
    let key = applied(FilterRegion::All, &text("key", "x"));
    let events = [2.0, 4.0, 8.0].map(|time| out(time, "key")).to_vec();

    // The first 4 s play in 2 s, thus the redaction gets the events at 1 s,
    // 2 s, and 6 s.
    let faster = time_dilation::applied(range(0.0, 4.0), Speed::new(2.0).unwrap());
    assert_eq!(
        redaction_times(events.clone(), vec![faster, key.clone()]),
        vec![2.0, 4.0, 8.0]
    );

    // The events from 1 s to 5 s all play at 1 s, thus the playhead is at the
    // start of the removed stretch when they play.
    let skip = fast_forward::applied(range(1.0, 5.0), Mode::SkipToEnd);
    assert_eq!(
        redaction_times(events, vec![skip, key]),
        vec![1.0, 1.0, 8.0]
    );
}
