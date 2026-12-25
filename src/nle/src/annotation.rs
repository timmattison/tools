//! An annotation is a text or a highlight that a player shows over or beside
//! the terminal for a time.

use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::types::Seconds;

/// The smallest text size, as a multiple of the terminal text size.
pub const MIN_FONT_SCALE: f64 = 0.25;
/// The largest text size, as a multiple of the terminal text size.
pub const MAX_FONT_SCALE: f64 = 4.0;
/// The largest corner radius, in units of the annotation text size.
pub const MAX_CORNER_RADIUS: f64 = 2.0;

/// The identifier of an annotation marker. It is unique within one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AnnotationId(pub u64);

/// A color of three 8-bit channels. Its text form is `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HexColor([u8; 3]);

impl HexColor {
    /// Make a color from its red, green, and blue channels.
    #[must_use]
    pub const fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        Self([red, green, blue])
    }

    /// Read a color from `#` and six hexadecimal digits, in either case.
    ///
    /// # Errors
    /// Returns a message that names `text` when it has another form.
    pub fn parse(text: &str) -> Result<Self, String> {
        let error = || format!("the color \"{text}\" is not #rrggbb");
        let digits = text.strip_prefix('#').ok_or_else(error)?;
        // Count characters, never bytes: the text can hold multi-byte characters.
        if digits.chars().count() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(error());
        }
        let channel = |index: usize| {
            digits
                .get(index * 2..index * 2 + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(error)
        };
        Ok(Self([channel(0)?, channel(1)?, channel(2)?]))
    }

    /// The color as `#rrggbb`, in lower case.
    #[must_use]
    pub fn to_css(self) -> String {
        let [red, green, blue] = self.0;
        format!("#{red:02x}{green:02x}{blue:02x}")
    }
}

impl TryFrom<String> for HexColor {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<HexColor> for String {
    fn from(color: HexColor) -> Self {
        color.to_css()
    }
}

/// Where the text of an annotation goes. `Above` and `Below` are a band outside the
/// terminal. `Overlay` puts the top-left corner of the text box on a cell. Row
/// 0 is the top row, and column 0 is the left column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnnotationPosition {
    /// A band above the terminal.
    Above,
    /// A band below the terminal.
    Below,
    /// A box over the terminal.
    Overlay {
        /// The row of the top-left corner.
        row: u16,
        /// The column of the top-left corner.
        column: u16,
    },
}

/// How the text of an annotation looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationStyle {
    /// The color of the box.
    pub background: HexColor,
    /// The color of the text.
    pub foreground: HexColor,
    /// The text size as a multiple of the terminal text size. 1.0 is the same
    /// size.
    pub font_scale: f64,
    /// The radius of the box corners in units of the annotation text size (CSS
    /// `em`). 0 is square corners.
    pub corner_radius: f64,
}

/// How an annotation appears and goes away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnnotationTransition {
    /// The annotation appears and goes away at once.
    Instant,
    /// The annotation fades in over `seconds` after its start, and fades out
    /// over `seconds` before its end. Each fade lasts at most half the
    /// duration of the annotation, thus each annotation reaches full opacity.
    /// A fade of 5 s on an annotation of 1 s lasts 0.5 s. Each draw of an
    /// annotation uses this rule.
    Fade {
        /// The length of each fade.
        seconds: f64,
    },
}

/// The text of a text annotation, with its place and its look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationText {
    /// The text of the annotation.
    pub text: String,
    /// Where the text goes.
    pub position: AnnotationPosition,
    /// How the text looks.
    pub style: AnnotationStyle,
}

/// The way that an arrow points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

/// A mark over a region of the terminal. It holds no text. Row 0 is the top
/// row, and column 0 is the left column. The last row and the last column are
/// in the region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
        color: HexColor,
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
        color: HexColor,
    },
}

/// Check that a region does not end before it starts. `what` is `row` or
/// `column`, and the region holds the rows or the columns from `first` to `last`.
///
/// # Errors
/// Returns a message that names the two numbers when `first` is after `last`.
pub(crate) fn check_order(what: &str, first: u16, last: u16) -> Result<(), String> {
    if first > last {
        return Err(format!(
            "the first {what} {first} is after the last {what} {last}"
        ));
    }
    Ok(())
}

impl Highlight {
    /// Check that the region does not end before it starts: its rows first,
    /// then its columns.
    fn check(&self) -> Result<(), String> {
        match *self {
            Self::Rows {
                first_row,
                last_row,
            } => check_order("row", first_row, last_row),
            Self::Box {
                first_row,
                last_row,
                first_column,
                last_column,
                ..
            } => {
                check_order("row", first_row, last_row)?;
                check_order("column", first_column, last_column)
            }
            Self::Arrow { .. } => Ok(()),
        }
    }
}

/// The key that holds a highlight in the file form of an annotation.
const HIGHLIGHT_KEY: &str = "highlight";
/// The key that holds the text in the file form of an annotation.
const TEXT_KEY: &str = "text";

/// What an annotation shows. In a file, a text has the keys of
/// `AnnotationText`, and a highlight has the one key `highlight`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AnnotationShape {
    /// A text over or beside the terminal.
    Text(AnnotationText),
    /// A mark over a region of the terminal.
    Highlight {
        /// The mark and its region.
        highlight: Highlight,
    },
}

impl<'de> Deserialize<'de> for AnnotationShape {
    /// The key `highlight` selects the form. Thus the error of a bad key names
    /// that key, and an untagged enum of serde gives no such error. A highlight
    /// with a text is an error, because a save would lose the text.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut keys = Value::deserialize(deserializer)?;
        if keys.get(HIGHLIGHT_KEY).is_some() && keys.get(TEXT_KEY).is_some() {
            return Err(de::Error::custom(format!(
                "an annotation cannot hold a `{TEXT_KEY}` and a `{HIGHLIGHT_KEY}`: make two \
                 annotations"
            )));
        }
        match keys.get_mut(HIGHLIGHT_KEY).map(Value::take) {
            Some(highlight) => {
                Highlight::deserialize(highlight).map(|highlight| Self::Highlight { highlight })
            }
            None => AnnotationText::deserialize(keys).map(Self::Text),
        }
        .map_err(de::Error::custom)
    }
}

/// What an annotation shows, and how it appears and goes away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationContent {
    /// What the annotation shows.
    #[serde(flatten)]
    pub shape: AnnotationShape,
    /// How the annotation appears and goes away.
    pub transition: AnnotationTransition,
}

/// An annotation marker: the project form of an annotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationMarker {
    /// The identifier of the marker.
    pub id: AnnotationId,
    /// The start on the timeline, before the filters, like the time of a
    /// chapter marker.
    pub start: Seconds,
    /// How long the annotation shows. It is above 0.
    pub duration: Seconds,
    /// What the annotation shows and how.
    #[serde(flatten)]
    pub content: AnnotationContent,
}

/// An annotation in a rendered recording. Its times are in seconds from the
/// start of the recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// When the annotation starts.
    pub start: f64,
    /// How long the annotation shows.
    pub duration: f64,
    /// What the annotation shows and how.
    #[serde(flatten)]
    pub content: AnnotationContent,
}

impl AnnotationText {
    /// Check the rules of a text, in order: it holds a character that is not
    /// white space; the font scale is from `MIN_FONT_SCALE` to
    /// `MAX_FONT_SCALE`; the corner radius is from 0 to `MAX_CORNER_RADIUS`.
    fn check(&self) -> Result<(), String> {
        if self.text.trim().is_empty() {
            return Err("the text is empty".to_string());
        }
        let scale = self.style.font_scale;
        if !(MIN_FONT_SCALE..=MAX_FONT_SCALE).contains(&scale) {
            return Err(format!("the font scale {scale} is not from 0.25 to 4"));
        }
        let radius = self.style.corner_radius;
        if !(0.0..=MAX_CORNER_RADIUS).contains(&radius) {
            return Err(format!("the corner radius {radius} is not from 0 to 2"));
        }
        Ok(())
    }
}

impl AnnotationContent {
    /// Check the rules of an annotation, in order: the rules of its text, or
    /// of the region of its highlight; a fade lasts more than 0 s.
    ///
    /// # Errors
    /// Returns a message for the first broken rule.
    pub fn check(&self) -> Result<(), String> {
        match &self.shape {
            AnnotationShape::Text(text) => text.check()?,
            AnnotationShape::Highlight { highlight } => highlight.check()?,
        }
        if let AnnotationTransition::Fade { seconds } = self.transition {
            // A NaN fails the comparison too.
            if !(seconds.is_finite() && seconds > 0.0) {
                return Err(format!("the fade time {seconds} s is not above 0"));
            }
        }
        Ok(())
    }
}

/// The yellow of the callout box.
const CALLOUT_BACKGROUND: HexColor = HexColor::from_rgb(0xff, 0xd7, 0x5f);
/// The dark text of the callout box.
const CALLOUT_FOREGROUND: HexColor = HexColor::from_rgb(0x1e, 0x1e, 0x1e);
/// The black of the subtitle bar.
const SUBTITLE_BACKGROUND: HexColor = HexColor::from_rgb(0, 0, 0);
/// The white text of the subtitle bar.
const SUBTITLE_FOREGROUND: HexColor = HexColor::from_rgb(0xff, 0xff, 0xff);
/// The color of the arrow pointer: the yellow of the callout box.
const ARROW_COLOR: HexColor = CALLOUT_BACKGROUND;
/// The length of the fade of each preset.
const PRESET_FADE_SECONDS: f64 = 0.25;

/// A starting point for an annotation: the look of a text with its position, or
/// a highlight, and a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationPreset {
    /// A yellow box over the terminal.
    CalloutBox,
    /// A black band below the terminal.
    SubtitleBar,
    /// A yellow arrow that points at a cell from the right.
    ArrowPointer,
}

impl AnnotationPreset {
    /// Each preset, in the order that a list shows them.
    pub const ALL: [Self; 3] = [Self::CalloutBox, Self::SubtitleBar, Self::ArrowPointer];

    /// The name of the preset for a person.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::CalloutBox => "Callout box",
            Self::SubtitleBar => "Subtitle bar",
            Self::ArrowPointer => "Arrow pointer",
        }
    }

    /// The content of an annotation with this preset and `text`. The arrow
    /// pointer is a highlight, which holds no text, thus it drops `text`.
    #[must_use]
    pub fn content(self, text: String) -> AnnotationContent {
        let transition = AnnotationTransition::Fade {
            seconds: PRESET_FADE_SECONDS,
        };
        let shape = match self {
            Self::CalloutBox => AnnotationShape::Text(AnnotationText {
                text,
                position: AnnotationPosition::Overlay { row: 1, column: 2 },
                style: AnnotationStyle {
                    background: CALLOUT_BACKGROUND,
                    foreground: CALLOUT_FOREGROUND,
                    font_scale: 1.0,
                    corner_radius: 0.5,
                },
            }),
            Self::SubtitleBar => AnnotationShape::Text(AnnotationText {
                text,
                position: AnnotationPosition::Below,
                style: AnnotationStyle {
                    background: SUBTITLE_BACKGROUND,
                    foreground: SUBTITLE_FOREGROUND,
                    font_scale: 1.25,
                    corner_radius: 0.0,
                },
            }),
            Self::ArrowPointer => AnnotationShape::Highlight {
                highlight: Highlight::Arrow {
                    row: 1,
                    column: 2,
                    direction: ArrowDirection::Left,
                    color: ARROW_COLOR,
                },
            },
        };
        AnnotationContent { shape, transition }
    }
}

#[cfg(test)]
impl AnnotationContent {
    /// The text of an annotation that a test made with a text.
    pub(crate) fn text(&self) -> &AnnotationText {
        match &self.shape {
            AnnotationShape::Text(text) => text,
            AnnotationShape::Highlight { highlight } => panic!("not a text: {highlight:?}"),
        }
    }

    /// The text of an annotation that a test made with a text, to change it.
    pub(crate) fn text_mut(&mut self) -> &mut AnnotationText {
        match &mut self.shape {
            AnnotationShape::Text(text) => text,
            AnnotationShape::Highlight { highlight } => panic!("not a text: {highlight:?}"),
        }
    }
}

#[cfg(test)]
mod tests;
