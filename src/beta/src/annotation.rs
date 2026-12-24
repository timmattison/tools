//! The rules of an annotation that `beta play` and the video export share:
//! which annotations show, their order, their opacity, their colors, and the
//! wrap of their text.
//!
//! The web export has the same rules in the JavaScript of its page
//! (`AnnotationLayer` and `annotationOpacity` in `export/web.rs`).

use unicode_width::UnicodeWidthChar;

use crate::{Annotation, AnnotationPosition, AnnotationTransition};

/// The number of columns from one tab stop to the next.
const TAB_STOP: usize = 8;

/// The annotations that show, in the order of their draw.
///
/// An annotation whose start is below 0 or whose duration is not above 0 does
/// not show. An overlay annotation comes after the annotations above and below
/// the terminal, thus it goes over them.
pub fn in_draw_order(annotations: &[Annotation]) -> Vec<Annotation> {
    let mut shown: Vec<Annotation> = annotations
        .iter()
        .filter(|note| note.start >= 0.0 && note.duration > 0.0)
        .cloned()
        .collect();
    // The sort is stable, thus a later annotation stays over an earlier one.
    shown.sort_by_key(|note| matches!(note.position, AnnotationPosition::Overlay { .. }));
    shown
}

/// The opacity of `annotation` at `time`, from 0 to 1.
///
/// The rule is the rule of `annotationOpacity` in the web export: 0 outside
/// the time of the annotation, 1 for an instant transition, and a ramp at each
/// end for a fade. Each ramp lasts at most half the duration, thus each
/// annotation reaches full opacity.
pub fn opacity(annotation: &Annotation, time: f64) -> f64 {
    let end = annotation.start + annotation.duration;
    if !(annotation.start..end).contains(&time) {
        return 0.0;
    }
    let AnnotationTransition::Fade { seconds } = annotation.transition else {
        return 1.0;
    };
    let ramp = seconds.min(annotation.duration / 2.0);
    if ramp <= 0.0 {
        return 1.0;
    }
    ((time - annotation.start) / ramp)
        .min((end - time) / ramp)
        .min(1.0)
}

/// The lines of `text` for a box that has `to_terminal_edge` columns up to the
/// right edge of the terminal, and `to_frame_edge` columns up to the right edge
/// of the picture around it: the frame of a video, or the terminal of the viewer.
///
/// A line end in the text starts a new line. The text wraps at the right edge
/// of the terminal. When the longest word does not fit there, the text wraps at
/// the width of that word, but at most at the right edge of the picture.
pub fn wrapped_lines(text: &str, to_terminal_edge: usize, to_frame_edge: usize) -> Vec<String> {
    let lines: Vec<Vec<String>> = text.lines().map(units).collect();
    let longest_word = lines.iter().flatten().map(|unit| columns_of(unit)).max();
    let limit = longest_word
        .unwrap_or(0)
        .min(to_frame_edge)
        .max(to_terminal_edge);
    lines.iter().flat_map(|line| wrap(line, limit)).collect()
}

/// Splits one line of text into the units that a wrap keeps together: a space,
/// a wide character, or a word of other characters. As in a browser, a word
/// also ends after a hyphen, by the rule of [`breaks_after_hyphen`].
///
/// A tab becomes the spaces up to the next tab stop. Each other control
/// character and each character with no width, for example a combining accent,
/// is not in a unit, because the terminal emulator gives it no cell either.
fn units(line: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    let mut columns = 0;
    let mut in_word = false;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = TAB_STOP - columns % TAB_STOP;
            units.extend(std::iter::repeat_n(String::from(' '), spaces));
            columns += spaces;
            in_word = false;
            continue;
        }
        let width = ch.width().unwrap_or(0);
        if width == 0 {
            continue;
        }
        let is_word = width == 1 && ch != ' ';
        match units.last_mut() {
            Some(word) if in_word && is_word && !breaks_after_hyphen(word, ch) => word.push(ch),
            _ => units.push(String::from(ch)),
        }
        in_word = is_word;
        columns += width;
    }
    units
}

/// Tells if a line can end between `word` and `next`, the character directly
/// after it: after one hyphen between a letter or a digit and a letter. Thus
/// `--release`, `-5`, and `2026-12-22` stay whole.
fn breaks_after_hyphen(word: &str, next: char) -> bool {
    let before = word.strip_suffix('-');
    next.is_alphabetic() && before.is_some_and(|text| text.ends_with(char::is_alphanumeric))
}

/// Puts the `units` of one line of text into lines of at most `limit` columns.
///
/// A line ends between two units. A unit that is wider than `limit` breaks
/// between its characters, and each line holds at least one character. As in
/// CSS, the spaces at a line end that the wrap makes are not in the line.
fn wrap(units: &[String], limit: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for unit in units {
        if unit == " " {
            if used < limit {
                line.push(' ');
                used += 1;
            }
            continue;
        }
        let pieces: Vec<String> = if columns_of(unit) > limit {
            unit.chars().map(String::from).collect()
        } else {
            vec![unit.clone()]
        };
        for piece in pieces {
            let width = columns_of(&piece);
            if used > 0 && used + width > limit {
                let full = std::mem::take(&mut line);
                lines.push(full.trim_end_matches(' ').to_string());
                used = 0;
            }
            line.push_str(&piece);
            used += width;
        }
    }
    lines.push(line);
    lines
}

/// The number of terminal columns of `text`.
pub fn columns_of(text: &str) -> usize {
    text.chars().filter_map(UnicodeWidthChar::width).sum()
}

/// Reads a color in the form `#rrggbb`. Another form gives `None`.
pub fn parse_color(text: &str) -> Option<(u8, u8, u8)> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some((red, green, blue))
}

/// Rounds a color value to a channel.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, and a blend of two channels is from 0 to 255"
)]
pub fn to_channel(value: f64) -> u8 {
    value.round() as u8
}
