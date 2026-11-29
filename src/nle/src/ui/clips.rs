//! The clip list of the properties panel: the clips of each track in their
//! play order, with a Move Earlier button and a Move Later button for each.
//!
//! A move applies `Edit::ReorderClip`, so it puts the clips of the track back
//! to back in the new order, as one undo step.
//!
//! The list also sets the transition of each cut. A clip that starts with a
//! cut has the transition controls in its row: a clip that plays and is not
//! the first clip that plays in the project. A change applies
//! `Edit::SetTransition`, so it is one undo step.

use dioxus::prelude::*;

use super::history::keep_keys_in_field;
use super::timeline::TRACK_PREFIX;
use super::{edit_document, report, Document, UNTITLED};
use crate::editor::Edit;
use crate::format::format_duration;
use crate::preview::PreviewTheme;
use crate::splice::played_clips;
use crate::types::{ClipId, Fade, FadeTarget, Seconds, Transition};

/// The heading of the clip list.
const CLIPS_HEADING: &str = "Clips";
/// The hint of the clip list.
const CLIPS_HINT: &str = "The clips of a track play in this order. A move puts them back to back.";
/// The text of the button that moves a clip one place earlier.
const MOVE_EARLIER_LABEL: &str = "Move Earlier";
/// The text of the button that moves a clip one place later.
const MOVE_LATER_LABEL: &str = "Move Later";
/// The start of the message for a move that does not apply: a move of the
/// clip list, or a drop of a clip on the timeline.
pub(super) const MOVE_FAILED_PREFIX: &str = "Failed to move the clip";
/// The label of the select of the transition of a cut.
const TRANSITION_LABEL: &str = "Transition";
/// The text of the option for a hard cut.
const HARD_CUT_LABEL: &str = "Hard cut";
/// The text of the option for a fade.
const FADE_OPTION_LABEL: &str = "Fade";
/// The start of the message for a transition that does not apply.
const TRANSITION_FAILED_PREFIX: &str = "Failed to set the transition";
/// The label of the number field of the length of a fade.
const FADE_LENGTH_LABEL: &str = "Fade length (s)";
/// The label of the select of the target of a fade.
const FADE_TARGET_LABEL: &str = "Fade to";
/// The label of the select of the theme of a fade.
const FADE_THEME_LABEL: &str = "Theme";
/// The text of the option for the target black.
const BLACK_LABEL: &str = "Black";
/// The text of the option for the target background.
const BACKGROUND_LABEL: &str = "Background";
/// The value of the option for the target black.
const VALUE_BLACK: &str = "black";
/// The value of the option for the target background.
const VALUE_BACKGROUND: &str = "background";
/// The value of the option for a hard cut.
const VALUE_CUT: &str = "cut";
/// The value of the option for a fade.
const VALUE_FADE: &str = "fade";

/// The clips of one track as the list shows them.
struct TrackClips {
    /// The id of the track, as the key of its group.
    key: u64,
    /// The name of the track: `Track` and its number from 1.
    label: String,
    /// The rows of the clips, in their play order.
    rows: Vec<ClipRow>,
}

/// A clip as the list shows it.
struct ClipRow {
    /// The clip.
    id: ClipId,
    /// The text of the row: the place from 1, the title, and the length.
    text: String,
    /// The place of a Move Earlier, or `None` for the first clip.
    earlier: Option<usize>,
    /// The place of a Move Later, or `None` for the last clip.
    later: Option<usize>,
    /// The transition at the cut that starts the clip, or `None` when the
    /// clip does not start with a cut: it does not play, or it is the first
    /// clip that plays in the project.
    transition: Option<Transition>,
}

/// The clip list of the open document. `on_result` gets the outcome of each
/// move: `Ok`, or the message of the banner.
#[component]
pub(super) fn ClipsPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let tracks = track_clips(&loaded.read());
    rsx! {
        div { class: "edit-panel",
            h3 { {CLIPS_HEADING} }
            p { class: "edit-hint", {CLIPS_HINT} }
            for track in tracks {
                div { class: "clip-track", key: "{track.key}",
                    span { class: "clip-track-label", "{track.label}" }
                    for row in track.rows {
                        div { class: "clip-row", key: "{row.id.0}",
                            span { class: "clip-row-text", "{row.text}" }
                            button {
                                disabled: row.earlier.is_none(),
                                onclick: move |_| move_clip(loaded, on_result, row.id, row.earlier),
                                {MOVE_EARLIER_LABEL}
                            }
                            button {
                                disabled: row.later.is_none(),
                                onclick: move |_| move_clip(loaded, on_result, row.id, row.later),
                                {MOVE_LATER_LABEL}
                            }
                            if let Some(transition) = row.transition {
                                div { class: "clip-transition",
                                    label {
                                        {TRANSITION_LABEL}
                                        select {
                                            onchange: move |event| {
                                                let value = event.value();
                                                change_transition(
                                                    loaded,
                                                    on_result,
                                                    row.id,
                                                    |_| Ok(choose_kind(&value)),
                                                );
                                            },
                                            option {
                                                value: VALUE_CUT,
                                                selected: transition == Transition::Cut,
                                                {HARD_CUT_LABEL}
                                            }
                                            option {
                                                value: VALUE_FADE,
                                                selected: matches!(transition, Transition::Fade(_)),
                                                {FADE_OPTION_LABEL}
                                            }
                                        }
                                    }
                                    if let Transition::Fade(fade) = transition {
                                        label {
                                            {FADE_LENGTH_LABEL}
                                            input {
                                                r#type: "number",
                                                min: "0",
                                                step: "0.1",
                                                value: "{fade.duration.get()}",
                                                onchange: move |event| {
                                                    let text = event.value();
                                                    change_transition(
                                                        loaded,
                                                        on_result,
                                                        row.id,
                                                        |present| with_length(present, &text),
                                                    );
                                                },
                                                onkeydown: keep_keys_in_field,
                                            }
                                        }
                                        label {
                                            {FADE_TARGET_LABEL}
                                            select {
                                                onchange: move |event| {
                                                    let value = event.value();
                                                    change_transition(
                                                        loaded,
                                                        on_result,
                                                        row.id,
                                                        |present| Ok(with_target(present, &value)),
                                                    );
                                                },
                                                option {
                                                    value: VALUE_BLACK,
                                                    selected: fade.target == FadeTarget::Black,
                                                    {BLACK_LABEL}
                                                }
                                                option {
                                                    value: VALUE_BACKGROUND,
                                                    selected: fade.target == FadeTarget::Background,
                                                    {BACKGROUND_LABEL}
                                                }
                                            }
                                        }
                                        label {
                                            {FADE_THEME_LABEL}
                                            select {
                                                onchange: move |event| {
                                                    let value = event.value();
                                                    change_transition(
                                                        loaded,
                                                        on_result,
                                                        row.id,
                                                        |present| Ok(with_theme(present, &value)),
                                                    );
                                                },
                                                for theme in PreviewTheme::ALL {
                                                    option {
                                                        key: "{theme.name()}",
                                                        value: theme.name(),
                                                        selected: fade.theme == theme,
                                                        {theme.label()}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Puts clip `id` at `index` in the play order of its track, and sends the
/// outcome to `on_result`. With no `index`, nothing changes.
fn move_clip(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
    id: ClipId,
    index: Option<usize>,
) {
    let Some(index) = index else {
        return;
    };
    let outcome = edit_document(loaded, |_| Ok(Edit::ReorderClip { id, index }));
    report(on_result, MOVE_FAILED_PREFIX, outcome);
}

/// The transition that the choice `value` of the Transition select means: a
/// new fade for `fade`, and a hard cut for each other value.
fn choose_kind(value: &str) -> Transition {
    if value == VALUE_FADE {
        Transition::Fade(Fade::default())
    } else {
        Transition::Cut
    }
}

/// The fade `present` with the length `text`, in seconds. A `present` that is
/// a hard cut stays a hard cut, because the length field shows only for a fade.
///
/// # Errors
/// Returns the message for a `text` that is not a number, or that is not a
/// time.
fn with_length(present: Transition, text: &str) -> Result<Transition, String> {
    let Transition::Fade(fade) = present else {
        return Ok(present);
    };
    let number: f64 = text
        .trim()
        .parse()
        .map_err(|_| format!("The length {text} is not a number"))?;
    let duration = Seconds::new(number).map_err(|failure| failure.to_string())?;
    Ok(Transition::Fade(Fade { duration, ..fade }))
}

/// The fade `present` with the target that `value` names. A `present` that is
/// a hard cut, and a `value` that names no target, change nothing.
fn with_target(present: Transition, value: &str) -> Transition {
    let target = match value {
        VALUE_BLACK => FadeTarget::Black,
        VALUE_BACKGROUND => FadeTarget::Background,
        _ => return present,
    };
    match present {
        Transition::Fade(fade) => Transition::Fade(Fade { target, ..fade }),
        Transition::Cut => present,
    }
}

/// The fade `present` with the theme that `value` names. A `present` that is
/// a hard cut, and a `value` that names no theme, change nothing.
fn with_theme(present: Transition, value: &str) -> Transition {
    match (present, PreviewTheme::from_name(value)) {
        (Transition::Fade(fade), Some(theme)) => Transition::Fade(Fade { theme, ..fade }),
        _ => present,
    }
}

/// Sets the transition of clip `id` to what `change` makes of its present
/// transition, and sends the outcome to `on_result`. A `change` that fails
/// sends its message and changes nothing. A transition that equals the present
/// one applies no edit, so no empty undo step appears.
fn change_transition(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
    id: ClipId,
    change: impl FnOnce(Transition) -> Result<Transition, String>,
) {
    let present = loaded.read().as_ref().and_then(|open| {
        open.editor
            .project()
            .clips
            .iter()
            .find(|clip| clip.id == id)
            .map(|clip| clip.transition)
    });
    let Some(present) = present else {
        return;
    };
    let outcome = change(present).and_then(|transition| {
        if transition == present {
            Ok(())
        } else {
            edit_document(loaded, |_| Ok(Edit::SetTransition { id, transition }))
        }
    });
    report(on_result, TRANSITION_FAILED_PREFIX, outcome);
}

/// The groups of the list: one for each track of the project that holds a
/// clip, in track order. A track keeps the number of its place in the
/// timeline, also when a track before it holds no clip.
fn track_clips(document: &Option<Document>) -> Vec<TrackClips> {
    let Some(open) = document else {
        return Vec::new();
    };
    let project = open.editor.project();
    // The clips that start with a cut: each clip that plays after the first.
    let cut: Vec<ClipId> = played_clips(project)
        .iter()
        .skip(1)
        .map(|clip| clip.id)
        .collect();
    project
        .timeline
        .iter()
        .zip(1_u32..)
        .filter(|(track, _)| !track.clips.is_empty())
        .map(|(track, number)| {
            let order = project.track_order(track);
            let last = order.len().saturating_sub(1);
            let rows = order
                .iter()
                .enumerate()
                .map(|(index, clip)| {
                    let title = if clip.source.title.is_empty() {
                        UNTITLED
                    } else {
                        clip.source.title.as_str()
                    };
                    let length = clip.out_point.get() - clip.in_point.get();
                    ClipRow {
                        id: clip.id,
                        text: format!("{}. {title}, {}", index + 1, format_duration(length)),
                        earlier: index.checked_sub(1),
                        later: (index < last).then_some(index + 1),
                        transition: cut.contains(&clip.id).then_some(clip.transition),
                    }
                })
                .collect();
            TrackClips {
                key: track.id.0,
                label: format!("{TRACK_PREFIX} {number}"),
                rows,
            }
        })
        .collect()
}
