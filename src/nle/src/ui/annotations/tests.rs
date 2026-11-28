//! Tests of the annotation form and of the annotation panel.

use super::{Form, PositionChoice, TransitionChoice};
use crate::annotation::{
    AnnotationId, AnnotationMarker, AnnotationPosition, AnnotationPreset, AnnotationTransition,
    HexColor,
};
use crate::types::Seconds;

fn seconds(value: f64) -> Seconds {
    Seconds::new(value).expect("a time")
}

/// A form with good fields: the default look, a start, and a text.
fn filled() -> Form {
    Form {
        start: "1:05".into(),
        text: "  Hello\nthere  ".into(),
        ..Form::default()
    }
}

/// The message that `read` gives for `form`.
fn error_of(form: &Form) -> String {
    form.read().expect_err("a form that is refused")
}

#[test]
fn the_default_form_has_the_callout_look_a_duration_of_3_and_no_text() {
    let form = Form::default();
    assert_eq!(form.start, "");
    assert_eq!(form.duration, "3");
    assert_eq!(form.text, "");
    assert_eq!(form.position, PositionChoice::Overlay);
    assert_eq!((form.row.as_str(), form.column.as_str()), ("1", "2"));
    assert_eq!(form.background, "#ffd75f");
    assert_eq!(form.foreground, "#1e1e1e");
    assert_eq!(form.font_scale, "1");
    assert_eq!(form.corner_radius, "0.5");
    assert_eq!(form.transition, TransitionChoice::Fade);
    assert_eq!(form.fade, "0.25");
    assert_eq!(form.target, None);
}

#[test]
fn read_gives_the_start_the_duration_and_the_content() {
    let (start, duration, content) = filled().read().expect("good fields");
    assert_eq!(start.get(), 65.0);
    assert_eq!(duration.get(), 3.0);
    assert_eq!(content, AnnotationPreset::CalloutBox.content("Hello\nthere".into()));
}

#[test]
fn read_gives_the_message_of_each_bad_field() {
    let bad = |change: fn(&mut Form)| {
        let mut form = filled();
        change(&mut form);
        error_of(&form)
    };
    assert_eq!(bad(|f| f.duration = "0".into()), "the duration is not above 0");
    assert_eq!(
        bad(|f| f.row = "x".into()),
        "the row \"x\" is not a whole number from 0 to 65535"
    );
    assert_eq!(
        bad(|f| f.column = "70000".into()),
        "the column \"70000\" is not a whole number from 0 to 65535"
    );
    assert_eq!(
        bad(|f| f.background = "red".into()),
        "the color \"red\" is not #rrggbb"
    );
    assert_eq!(
        bad(|f| f.font_scale = "big".into()),
        "the font scale \"big\" is not a number"
    );
    assert_eq!(
        bad(|f| f.corner_radius = "".into()),
        "the corner radius \"\" is not a number"
    );
    assert_eq!(
        bad(|f| f.fade = "soon".into()),
        "the fade time \"soon\" is not a number"
    );
    assert_eq!(
        bad(|f| f.font_scale = "9".into()),
        "the font scale 9 is not from 0.25 to 4"
    );
    assert_eq!(bad(|f| f.text = "  \n ".into()), "the text is empty");
}

#[test]
fn read_ignores_the_row_of_a_band_and_the_fade_of_an_instant_annotation() {
    let mut form = filled();
    form.position = PositionChoice::Below;
    form.row = "x".into();
    form.transition = TransitionChoice::Instant;
    form.fade = "soon".into();
    let (_, _, content) = form.read().expect("good fields");
    assert_eq!(content.position, AnnotationPosition::Below);
    assert_eq!(content.transition, AnnotationTransition::Instant);
}

#[test]
fn a_preset_sets_its_look_and_keeps_the_start_the_duration_and_the_text() {
    let mut form = filled();
    form.duration = "7".into();
    let marker = AnnotationMarker {
        id: AnnotationId(4),
        start: seconds(1.0),
        duration: seconds(1.0),
        content: AnnotationPreset::CalloutBox.content("x".into()),
    };
    form.target = Some(marker.clone());
    form.apply_preset(AnnotationPreset::SubtitleBar);
    assert_eq!(form.position, PositionChoice::Below);
    assert_eq!(form.background, "#000000");
    assert_eq!(form.foreground, "#ffffff");
    assert_eq!(form.font_scale, "1.25");
    assert_eq!(form.corner_radius, "0");
    assert_eq!(form.transition, TransitionChoice::Fade);
    assert_eq!(form.fade, "0.25");
    // A band has no row and no column, so those fields keep their text.
    assert_eq!((form.row.as_str(), form.column.as_str()), ("1", "2"));
    assert_eq!(form.start, "1:05");
    assert_eq!(form.duration, "7");
    assert_eq!(form.text, "  Hello\nthere  ");
    assert_eq!(form.target, Some(marker));
}

#[test]
fn a_marker_goes_into_the_form_and_comes_back_out() {
    let mut content = AnnotationPreset::SubtitleBar.content("Line\nTwo".into());
    content.style.background = HexColor::from_rgb(1, 2, 3);
    content.transition = AnnotationTransition::Instant;
    let marker = AnnotationMarker {
        id: AnnotationId(2),
        start: seconds(83.5),
        duration: seconds(2.5),
        content,
    };
    let form = Form::from_marker(&marker);
    assert_eq!(form.target, Some(marker.clone()));
    let (start, duration, content) = form.read().expect("a form of a marker");
    assert_eq!(start, marker.start);
    assert_eq!(duration, marker.duration);
    assert_eq!(content, marker.content);
}

#[test]
fn a_form_whose_target_the_project_does_not_hold_exactly_is_the_default_form() {
    let marker = AnnotationMarker {
        id: AnnotationId(1),
        start: seconds(1.0),
        duration: seconds(2.0),
        content: AnnotationPreset::CalloutBox.content("A".into()),
    };
    let form = Form::from_marker(&marker);
    assert_eq!(form.for_annotations(std::slice::from_ref(&marker)), form);
    assert_eq!(form.for_annotations(&[]), Form::default());
    let mut changed = marker;
    changed.content.text = "B".into();
    assert_eq!(form.for_annotations(&[changed]), Form::default());
    // A form with no target stays as it is.
    assert_eq!(filled().for_annotations(&[]), filled());
}
