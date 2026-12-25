//! The rules of an annotation that `beta play` and the video export share:
//! which annotations show, their order, their opacity, their colors, and the
//! wrap of their text.
//!
//! The web export has the same rules in the JavaScript of its page
//! (`AnnotationLayer` and `annotationOpacity` in `src/beta/src/export/web.rs`).
//! Only the web export draws the highlights.

use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

/// The number of columns from one tab stop to the next.
const TAB_STOP: usize = 8;

/// The key of a recording file that holds the highlight of an annotation.
const HIGHLIGHT_KEY: &str = "highlight";
/// The key of a recording file that holds the text of an annotation.
const TEXT_KEY: &str = "text";

/// An annotation of a recording: a text or a highlight that a player shows for a
/// time.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Annotation {
    /// Text over or beside the terminal.
    Text(TextAnnotation),
    /// A mark over a region of the terminal.
    Highlight(HighlightAnnotation),
}

impl<'de> Deserialize<'de> for Annotation {
    /// The key `highlight` selects the form. Thus the error of a bad key names
    /// that key, and an untagged enum of serde gives no such error. The type of
    /// `nle` has the same rules.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let keys = Value::deserialize(deserializer)?;
        let has = |key: &str| keys.get(key).is_some();
        if has(HIGHLIGHT_KEY) && has(TEXT_KEY) {
            return Err(de::Error::custom(format!(
                "an annotation cannot hold a `{TEXT_KEY}` and a `{HIGHLIGHT_KEY}`: make two \
                 annotations"
            )));
        }
        if has(HIGHLIGHT_KEY) {
            HighlightAnnotation::deserialize(keys).map(Self::Highlight)
        } else {
            TextAnnotation::deserialize(keys).map(Self::Text)
        }
        .map_err(de::Error::custom)
    }
}

/// A mark over a region of the terminal from `start` for `duration` seconds. It
/// holds no text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HighlightAnnotation {
    /// The time in seconds from the start of the recording.
    pub start: f64,
    /// How long the highlight shows, in seconds.
    pub duration: f64,
    /// The mark and its region.
    pub highlight: Highlight,
    /// How the highlight appears and goes away.
    pub transition: AnnotationTransition,
}

/// The mark of a highlight and its region. Row 0 is the top row, and column 0
/// is the left column. The last row and the last column are in the region.
///
/// Each color is a CSS `#rrggbb` string. `beta` does not check it, and it does
/// not check that a region ends after its start.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Highlight {
    /// Each row outside the range is dim.
    Rows {
        /// The first row that is not dim.
        first_row: u16,
        /// The last row that is not dim.
        last_row: u16,
    },
    /// A border around the region.
    Box {
        /// The top row of the region.
        first_row: u16,
        /// The bottom row of the region.
        last_row: u16,
        /// The left column of the region.
        first_column: u16,
        /// The right column of the region.
        last_column: u16,
        /// The color of the border.
        color: String,
    },
    /// An arrow of a fixed length whose tip touches the edge of a cell.
    Arrow {
        /// The row of the cell.
        row: u16,
        /// The column of the cell.
        column: u16,
        /// The way that the arrow points.
        direction: ArrowDirection,
        /// The color of the arrow.
        color: String,
    },
}

/// The way that an arrow points.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArrowDirection {
    /// The arrow is below its cell.
    Up,
    /// The arrow is above its cell.
    Down,
    /// The arrow is to the right of its cell.
    Left,
    /// The arrow is to the left of its cell.
    Right,
}

/// Text that a player shows over or beside the terminal from `start` for
/// `duration` seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextAnnotation {
    /// The time in seconds from the start of the recording.
    pub start: f64,
    /// How long the annotation shows, in seconds.
    pub duration: f64,
    /// The text of the annotation.
    pub text: String,
    /// Where the annotation shows.
    pub position: AnnotationPosition,
    /// How the annotation looks.
    pub style: AnnotationStyle,
    /// How the annotation appears and goes away.
    pub transition: AnnotationTransition,
}

/// Where an annotation shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnnotationPosition {
    /// Above the terminal: in a band of a web page or a video. `beta play` uses
    /// the free rows of the viewer, or else the top rows of the recording.
    Above,
    /// Below the terminal: in a band of a web page or a video. `beta play` uses
    /// the free rows of the viewer, or else the bottom rows of the recording.
    Below,
    /// Over the terminal. Row 0 is the top row, and column 0 is the left column.
    Overlay {
        /// The row of the top edge of the annotation.
        row: u16,
        /// The column of the left edge of the annotation.
        column: u16,
    },
}

/// How an annotation looks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotationStyle {
    /// The background color, a CSS `#rrggbb` string. `beta` does not check it:
    /// the browser ignores a value that is not a color. A video and `beta play`
    /// show no box for a value that is not `#rrggbb`.
    pub background: String,
    /// The text color, a CSS `#rrggbb` string. `beta` does not check it: the
    /// browser ignores a value that is not a color. For a value that is not
    /// `#rrggbb`, a video uses the text color of its theme, and `beta play` uses
    /// the default text color.
    pub foreground: String,
    /// The text size, as a multiple of the terminal text size. `beta play`
    /// ignores it.
    pub font_scale: f64,
    /// The corner radius, in units of the annotation text size (CSS `em`).
    /// `beta play` ignores it.
    pub corner_radius: f64,
}

/// How an annotation appears and goes away.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnnotationTransition {
    /// The annotation appears and goes away at once.
    Instant,
    /// The annotation fades in and out over `seconds` at each end. Each fade
    /// lasts at most half the duration of the annotation, thus each annotation
    /// reaches full opacity. This rule is the rule of the `nle` type.
    Fade {
        /// The length of each fade, in seconds.
        seconds: f64,
    },
}

/// The text annotations that show, in the order of their draw. A highlight is not
/// in the list, because a video and `beta play` do not draw it.
///
/// An annotation whose start is below 0 or whose duration is not above 0 does
/// not show. An overlay annotation comes after the annotations above and below
/// the terminal, thus it goes over them.
pub fn in_draw_order(annotations: &[Annotation]) -> Vec<TextAnnotation> {
    let mut shown: Vec<TextAnnotation> = annotations
        .iter()
        .filter_map(|annotation| match annotation {
            Annotation::Text(note) => Some(note),
            Annotation::Highlight(_) => None,
        })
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
pub fn opacity(annotation: &TextAnnotation, time: f64) -> f64 {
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
