//! The keystroke HUD panel of the properties panel. Issue #842.
//!
//! The panel holds two fields for a region, one field for each option of
//! `HudOptions`, the button that adds the filter, and one row for each
//! keystroke HUD filter of the project. It is the same kind of panel as the
//! color scheme panel. Each option field starts at the value of
//! `HudOptions::default()`.
//!
//! A new HUD goes to the end of the list of filters, after each redaction.
//! `add_filter` of the parent module puts a new redaction before the first
//! HUD. Thus each HUD stays after each redaction, and a redaction of the input
//! events also hides the keys in the box.

use dioxus::prelude::*;

use super::{
    add_filter, filter_rows, keep_keys_in_field, region_from_fields, region_text, Document,
    END_LABEL, REGION_HINT, START_LABEL,
};
use crate::filters::keystroke_hud::{
    self, HudOptions, Position, Rgb, ACCENT_OPTION, BACKGROUND_OPTION, BORDER_OPTION,
    DURATION_OPTION, FADE_OPTION, POSITION_OPTION, TEXT_OPTION, THEMES, THEME_OPTION,
};
use crate::types::{AppliedFilter, FilterOptions, FilterRegion};

/// The heading of the keystroke HUD panel.
const KEYSTROKE_HUD_HEADING: &str = "Keystroke HUD";
/// The hint about the order of the redactions and the HUDs.
const KEYSTROKE_HUD_HINT: &str = "A redaction always runs before each keystroke HUD. Thus a redaction of the input events also hides the keys in the box.";
/// The hint about the order of the color schemes and the HUDs. A new color
/// scheme goes to the end of the list of filters (`new_filter_index`), and a
/// color scheme after a HUD writes its OSC 11 after the HUD ran.
const COLOR_SCHEME_ORDER_HINT: &str = "A new color scheme goes after each keystroke HUD. Add a color scheme before you add a HUD, so that a fade starts from the background of the color scheme.";
/// The label of the menu for the position of the box.
const POSITION_LABEL: &str = "Position";
/// The label of the field for the time that a box stays.
const DURATION_LABEL: &str = "Duration (s)";
/// The label of the field for the time of a fade.
const FADE_LABEL: &str = "Fade (s)";
/// The label of the menu for the theme where a fade starts.
const THEME_LABEL: &str = "Theme";
/// The label of the color well for typed text.
const TEXT_LABEL: &str = "Text color";
/// The label of the color well for the labels of special keys.
const ACCENT_LABEL: &str = "Accent color";
/// The label of the color well for the inside of the box.
const BACKGROUND_LABEL: &str = "Background";
/// The label of the color well for the border of the box.
const BORDER_LABEL: &str = "Border";
/// The text of the button that adds a keystroke HUD.
const ADD_KEYSTROKE_HUD_LABEL: &str = "Add Keystroke HUD";
/// The start of the message for a keystroke HUD that the panel does not add.
const KEYSTROKE_HUD_FAILED_PREFIX: &str = "Failed to add the keystroke HUD";
/// The start of the message for a keystroke HUD that a Remove does not remove.
const KEYSTROKE_HUD_REMOVE_FAILED_PREFIX: &str = "Failed to remove the keystroke HUD";
/// The reason for a duration that is not a number.
const DURATION_NOT_A_NUMBER: &str = "the duration is not a number";
/// The reason for a fade that is not a number.
const FADE_NOT_A_NUMBER: &str = "the fade is not a number";
/// The text of a row for a HUD with no fade.
const NO_FADE_TEXT: &str = "no fade";

/// The text of a position in its menu and in a row.
fn position_label(position: Position) -> &'static str {
    match position {
        Position::TopLeft => "Top left",
        Position::TopCenter => "Top center",
        Position::TopRight => "Top right",
        Position::BottomLeft => "Bottom left",
        Position::BottomCenter => "Bottom center",
        Position::BottomRight => "Bottom right",
    }
}

/// The text of the theme `name` in its menu and in a row: each word of the
/// name with a capital first letter, for example "Solarized Dark".
fn theme_label(name: &str) -> String {
    name.split('-')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text of the ten fields of the panel.
#[derive(Debug, Clone, PartialEq)]
struct HudFields {
    /// The start of the region. Empty with an empty end for the whole timeline.
    start: String,
    /// The end of the region.
    end: String,
    /// The name of the position, for example "top-right".
    position: String,
    /// The seconds that a box stays after its last key.
    duration: String,
    /// The seconds of each fade.
    fade: String,
    /// The name of the theme, for example "auto".
    theme: String,
    /// The color of typed text, in the form `#rrggbb`.
    text: String,
    /// The color of the labels of special keys.
    accent: String,
    /// The color of the inside of the box.
    background: String,
    /// The color of the border of the box.
    border: String,
}

impl Default for HudFields {
    /// Empty times, for the whole timeline, and the text of each option of
    /// `HudOptions::default()`.
    fn default() -> Self {
        let options = HudOptions::default();
        Self {
            start: String::new(),
            end: String::new(),
            position: options.position.as_str().to_owned(),
            duration: options.duration.to_string(),
            fade: options.fade.to_string(),
            theme: options.theme,
            text: options.text.to_hex(),
            accent: options.accent.to_hex(),
            background: options.background.to_hex(),
            border: options.border.to_hex(),
        }
    }
}

impl HudFields {
    /// Reads the fields. The answer is the filter to add, or the reason why
    /// the fields do not make one. `HudOptions::from_options` holds the rules
    /// of each option, thus the panel and a project file refuse the same
    /// values.
    fn filter(&self) -> Result<AppliedFilter, String> {
        let region = region_from_fields(&self.start, &self.end)?;
        let duration: f64 = self
            .duration
            .trim()
            .parse()
            .map_err(|_| DURATION_NOT_A_NUMBER)?;
        let fade: f64 = self.fade.trim().parse().map_err(|_| FADE_NOT_A_NUMBER)?;
        let options = FilterOptions::new()
            .with(POSITION_OPTION, self.position.as_str())
            .with(DURATION_OPTION, duration)
            .with(FADE_OPTION, fade)
            .with(THEME_OPTION, self.theme.as_str())
            .with(TEXT_OPTION, self.text.trim())
            .with(ACCENT_OPTION, self.accent.trim())
            .with(BACKGROUND_OPTION, self.background.trim())
            .with(BORDER_OPTION, self.border.trim());
        let options = HudOptions::from_options(&options)?;
        Ok(keystroke_hud::applied(region, &options))
    }
}

/// The text of a row for a keystroke HUD filter: the region, the position,
/// the duration, the fade, and one phrase for the theme and for each color
/// that is not the default.
fn hud_text(region: &FilterRegion, options: &HudOptions) -> String {
    let defaults = HudOptions::default();
    let fade = if options.fade > 0.0 {
        format!("fade {} s", options.fade)
    } else {
        NO_FADE_TEXT.to_owned()
    };
    let mut text = format!(
        "{}: {}, {} s, {fade}",
        region_text(region),
        position_label(options.position),
        options.duration
    );
    if options.theme != defaults.theme {
        text.push_str(&format!(", theme {}", theme_label(&options.theme)));
    }
    let colors: [(&str, Rgb, Rgb); 4] = [
        (TEXT_OPTION, options.text, defaults.text),
        (ACCENT_OPTION, options.accent, defaults.accent),
        (BACKGROUND_OPTION, options.background, defaults.background),
        (BORDER_OPTION, options.border, defaults.border),
    ];
    for (name, color, default) in colors {
        if color != default {
            text.push_str(&format!(", {name} {}", color.to_hex()));
        }
    }
    text
}

/// One row for each keystroke HUD filter of the project: the index of the
/// filter in the project, and the text of its row. Filters of other kinds have
/// no row, but they keep their place in the index.
fn hud_rows(document: &Option<Document>) -> Vec<(usize, String)> {
    let Some(open) = document else {
        return Vec::new();
    };
    open.editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let options = keystroke_hud::options_of(filter)?;
            Some((index, hud_text(&filter.region, &options)))
        })
        .collect()
}

/// The keystroke HUD panel: two fields for a region, the fields of the
/// options, the button that adds the filter, and the keystroke HUD filters of
/// the project. `on_result` gets the outcome of each Add Keystroke HUD and
/// each Remove.
#[component]
pub(super) fn KeystrokeHudPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut fields = use_signal(HudFields::default);
    let rows = hud_rows(&loaded.read());
    let shown = fields();
    rsx! {
        div { class: "edit-panel",
            h3 { {KEYSTROKE_HUD_HEADING} }
            p { class: "edit-hint", {REGION_HINT} }
            p { class: "edit-hint", {KEYSTROKE_HUD_HINT} }
            p { class: "edit-hint", {COLOR_SCHEME_ORDER_HINT} }
            label { class: "edit-field",
                {START_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{shown.start}",
                    oninput: move |event| fields.write().start = event.value(),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {END_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{shown.end}",
                    oninput: move |event| fields.write().end = event.value(),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {POSITION_LABEL}
                select { oninput: move |event| fields.write().position = event.value(),
                    for position in Position::ALL {
                        option {
                            key: "{position.as_str()}",
                            value: position.as_str(),
                            selected: position.as_str() == shown.position,
                            {position_label(position)}
                        }
                    }
                }
            }
            label { class: "edit-field",
                {DURATION_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{shown.duration}",
                    oninput: move |event| fields.write().duration = event.value(),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {FADE_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{shown.fade}",
                    oninput: move |event| fields.write().fade = event.value(),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {THEME_LABEL}
                select { oninput: move |event| fields.write().theme = event.value(),
                    for theme in THEMES {
                        option {
                            key: "{theme}",
                            value: theme,
                            selected: theme == shown.theme,
                            {theme_label(theme)}
                        }
                    }
                }
            }
            label { class: "edit-field",
                {TEXT_LABEL}
                input {
                    r#type: "color",
                    value: "{shown.text}",
                    oninput: move |event| fields.write().text = event.value(),
                }
            }
            label { class: "edit-field",
                {ACCENT_LABEL}
                input {
                    r#type: "color",
                    value: "{shown.accent}",
                    oninput: move |event| fields.write().accent = event.value(),
                }
            }
            label { class: "edit-field",
                {BACKGROUND_LABEL}
                input {
                    r#type: "color",
                    value: "{shown.background}",
                    oninput: move |event| fields.write().background = event.value(),
                }
            }
            label { class: "edit-field",
                {BORDER_LABEL}
                input {
                    r#type: "color",
                    value: "{shown.border}",
                    oninput: move |event| fields.write().border = event.value(),
                }
            }
            button {
                onclick: move |_| {
                    let change = fields.read().filter();
                    add_filter(loaded, on_result, KEYSTROKE_HUD_FAILED_PREFIX, change);
                },
                {ADD_KEYSTROKE_HUD_LABEL}
            }
            {filter_rows(loaded, on_result, KEYSTROKE_HUD_REMOVE_FAILED_PREFIX, rows)}
        }
    }
}
