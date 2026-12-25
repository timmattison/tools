//! Tests for annotations.

use serde_json::json;

use super::*;

fn callout() -> AnnotationContent {
    AnnotationContent {
        shape: AnnotationShape::Text(AnnotationText {
            text: "Watch the error on line 3".to_string(),
            position: AnnotationPosition::Overlay { row: 2, column: 10 },
            style: AnnotationStyle {
                background: HexColor::from_rgb(0xff, 0xd7, 0x5f),
                foreground: HexColor::from_rgb(0x1e, 0x1e, 0x1e),
                font_scale: 1.0,
                corner_radius: 0.5,
            },
        }),
        transition: AnnotationTransition::Fade { seconds: 0.25 },
    }
}

#[test]
fn an_annotation_serializes_to_the_json_contract_and_parses_back() {
    let annotation = Annotation {
        start: 1.5,
        duration: 3.0,
        content: callout(),
    };
    let expected = json!({
        "start": 1.5,
        "duration": 3.0,
        "text": "Watch the error on line 3",
        "position": {"kind": "overlay", "row": 2, "column": 10},
        "style": {
            "background": "#ffd75f",
            "foreground": "#1e1e1e",
            "font_scale": 1.0,
            "corner_radius": 0.5
        },
        "transition": {"kind": "fade", "seconds": 0.25}
    });

    let value = serde_json::to_value(&annotation).expect("an annotation serializes");
    assert_eq!(value, expected);

    let parsed: Annotation = serde_json::from_value(expected).expect("the contract parses");
    assert_eq!(parsed, annotation);
}

#[test]
fn the_plain_positions_and_transition_have_a_kind_only() {
    assert_eq!(
        serde_json::to_value(AnnotationPosition::Above).expect("serializes"),
        json!({"kind": "above"})
    );
    assert_eq!(
        serde_json::to_value(AnnotationPosition::Below).expect("serializes"),
        json!({"kind": "below"})
    );
    assert_eq!(
        serde_json::to_value(AnnotationTransition::Instant).expect("serializes"),
        json!({"kind": "instant"})
    );
}

#[test]
fn a_color_parses_in_either_case_and_prints_in_lower_case() {
    let color = HexColor::parse("#FFD75F").expect("a valid color");
    assert_eq!(color, HexColor::from_rgb(0xff, 0xd7, 0x5f));
    assert_eq!(color.to_css(), "#ffd75f");
}

#[test]
fn a_color_refuses_each_other_form_and_does_not_panic_on_multibyte_text() {
    for text in [
        "ffd75f",
        "#ffd75",
        "#ffd75fa",
        "#gggggg",
        "#日本語",
        "#ffd75é",
        "",
    ] {
        assert_eq!(
            HexColor::parse(text),
            Err(format!("the color \"{text}\" is not #rrggbb")),
            "{text}"
        );
    }
}

fn with(change: impl FnOnce(&mut AnnotationContent)) -> AnnotationContent {
    let mut content = callout();
    change(&mut content);
    content
}

#[test]
fn check_refuses_each_broken_rule_with_its_message() {
    let cases: Vec<(AnnotationContent, &str)> = vec![
        (
            with(|c| c.text_mut().text = String::new()),
            "the text is empty",
        ),
        (
            with(|c| c.text_mut().text = " \t\n".to_string()),
            "the text is empty",
        ),
        (
            with(|c| c.text_mut().style.font_scale = 0.2),
            "the font scale 0.2 is not from 0.25 to 4",
        ),
        (
            with(|c| c.text_mut().style.font_scale = 4.5),
            "the font scale 4.5 is not from 0.25 to 4",
        ),
        (
            with(|c| c.text_mut().style.font_scale = f64::NAN),
            "the font scale NaN is not from 0.25 to 4",
        ),
        (
            with(|c| c.text_mut().style.corner_radius = -0.1),
            "the corner radius -0.1 is not from 0 to 2",
        ),
        (
            with(|c| c.text_mut().style.corner_radius = 2.5),
            "the corner radius 2.5 is not from 0 to 2",
        ),
        (
            with(|c| c.text_mut().style.corner_radius = f64::NAN),
            "the corner radius NaN is not from 0 to 2",
        ),
        (
            with(|c| c.transition = AnnotationTransition::Fade { seconds: 0.0 }),
            "the fade time 0 s is not above 0",
        ),
        (
            with(|c| c.transition = AnnotationTransition::Fade { seconds: f64::NAN }),
            "the fade time NaN s is not above 0",
        ),
    ];
    for (content, message) in cases {
        assert_eq!(content.check(), Err(message.to_string()), "{message}");
    }
}

#[test]
fn check_accepts_a_good_annotation_and_each_preset() {
    assert_eq!(callout().check(), Ok(()));
    for preset in AnnotationPreset::ALL {
        assert_eq!(preset.content("text".to_string()).check(), Ok(()));
    }
}

#[test]
fn the_presets_give_their_values() {
    let callout_box = AnnotationPreset::CalloutBox.content("a".to_string());
    assert_eq!(AnnotationPreset::CalloutBox.label(), "Callout box");
    assert_eq!(
        callout_box,
        AnnotationContent {
            shape: AnnotationShape::Text(AnnotationText {
                text: "a".to_string(),
                position: AnnotationPosition::Overlay { row: 1, column: 2 },
                style: AnnotationStyle {
                    background: HexColor::from_rgb(0xff, 0xd7, 0x5f),
                    foreground: HexColor::from_rgb(0x1e, 0x1e, 0x1e),
                    font_scale: 1.0,
                    corner_radius: 0.5,
                }
            }),
            transition: AnnotationTransition::Fade { seconds: 0.25 },
        }
    );

    let bar = AnnotationPreset::SubtitleBar.content("b".to_string());
    assert_eq!(AnnotationPreset::SubtitleBar.label(), "Subtitle bar");
    assert_eq!(
        bar,
        AnnotationContent {
            shape: AnnotationShape::Text(AnnotationText {
                text: "b".to_string(),
                position: AnnotationPosition::Below,
                style: AnnotationStyle {
                    background: HexColor::from_rgb(0, 0, 0),
                    foreground: HexColor::from_rgb(0xff, 0xff, 0xff),
                    font_scale: 1.25,
                    corner_radius: 0.0,
                }
            }),
            transition: AnnotationTransition::Fade { seconds: 0.25 },
        }
    );
}

/// The JSON of a text annotation that parses.
fn text_json() -> serde_json::Value {
    json!({
        "start": 1.5,
        "duration": 3.0,
        "text": "a",
        "position": {"kind": "above"},
        "style": {
            "background": "#ffd75f",
            "foreground": "#1e1e1e",
            "font_scale": 1.0,
            "corner_radius": 0.5
        },
        "transition": {"kind": "instant"}
    })
}

/// The message of the parse of `value` as an annotation.
fn parse_error(value: serde_json::Value) -> String {
    serde_json::from_value::<Annotation>(value)
        .expect_err("a refused annotation")
        .to_string()
}

#[test]
fn a_text_annotation_that_does_not_parse_names_the_bad_key() {
    for key in ["text", "position", "style", "transition"] {
        let mut value = text_json();
        value.as_object_mut().expect("an object").remove(key);
        assert_eq!(parse_error(value), format!("missing field `{key}`"));
    }
    let mut value = text_json();
    value["style"]["background"] = json!("red");
    assert_eq!(parse_error(value), "the color \"red\" is not #rrggbb");
}

/// The JSON of an annotation that shows `highlight`.
fn highlight_json(highlight: &serde_json::Value) -> serde_json::Value {
    json!({
        "start": 1.5,
        "duration": 3.0,
        "highlight": highlight,
        "transition": {"kind": "fade", "seconds": 0.25}
    })
}

#[test]
fn each_highlight_parses_from_the_json_contract_and_serializes_back() {
    for highlight in [
        json!({"kind": "rows", "first_row": 5, "last_row": 10}),
        json!({
            "kind": "box", "first_row": 2, "last_row": 6, "first_column": 4, "last_column": 30,
            "color": "#ff5555"
        }),
        json!({"kind": "arrow", "row": 3, "column": 12, "direction": "up", "color": "#ffd75f"}),
        json!({"kind": "arrow", "row": 3, "column": 12, "direction": "down", "color": "#ffd75f"}),
        json!({"kind": "arrow", "row": 3, "column": 12, "direction": "left", "color": "#ffd75f"}),
        json!({"kind": "arrow", "row": 3, "column": 12, "direction": "right", "color": "#ffd75f"}),
    ] {
        let value = highlight_json(&highlight);
        let parsed = serde_json::from_value::<Annotation>(value.clone());
        let written =
            parsed.map(|annotation| serde_json::to_value(annotation).expect("serializes"));
        assert_eq!(written.map_err(|error| error.to_string()), Ok(value));
    }
}

#[test]
fn an_annotation_with_a_highlight_and_a_text_does_not_parse() {
    let mut value = highlight_json(&json!({"kind": "rows", "first_row": 5, "last_row": 10}));
    value["text"] = json!("Look here");
    let message = "an annotation cannot hold a `text` and a `highlight`: make two annotations";
    let parsed = serde_json::from_value::<Annotation>(value);
    assert_eq!(
        parsed.map_err(|error| error.to_string()),
        Err(message.to_string())
    );
}

#[test]
fn a_highlight_that_does_not_parse_names_the_bad_key() {
    for (highlight, message) in [
        (
            json!({"kind": "rows", "first_row": 5}),
            "missing field `last_row`",
        ),
        (
            json!({"kind": "arrow", "row": 1, "column": 2, "direction": "left", "color": "red"}),
            "the color \"red\" is not #rrggbb",
        ),
        (
            json!({"kind": "circle"}),
            "unknown variant `circle`, expected one of `rows`, `box`, `arrow`",
        ),
    ] {
        assert_eq!(parse_error(highlight_json(&highlight)), message);
    }
}

#[test]
fn the_arrow_pointer_is_the_third_preset_and_holds_no_text() {
    let labels = AnnotationPreset::ALL.map(AnnotationPreset::label);
    assert_eq!(
        labels.as_slice(),
        ["Callout box", "Subtitle bar", "Arrow pointer"]
    );
    let contents = AnnotationPreset::ALL.map(|preset| preset.content("text".to_string()));
    assert_eq!(
        serde_json::to_value(contents.last()).expect("serializes"),
        json!({
            "highlight": {
                "kind": "arrow", "row": 1, "column": 2, "direction": "left", "color": "#ffd75f"
            },
            "transition": {"kind": "fade", "seconds": 0.25}
        })
    );
}
