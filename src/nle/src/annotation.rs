//! An annotation is text that a player shows over or beside the terminal for a
//! time.

use serde::{Deserialize, Serialize};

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
        Err(format!("the color \"{text}\" is not #rrggbb"))
    }

    /// The color as `#rrggbb`, in lower case.
    #[must_use]
    pub fn to_css(self) -> String {
        String::new()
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

/// Where an annotation goes. `Above` and `Below` are a band outside the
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

/// How an annotation looks.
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
    /// over `seconds` before its end.
    Fade {
        /// The length of each fade.
        seconds: f64,
    },
}

/// What an annotation shows and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationContent {
    /// The text of the annotation.
    pub text: String,
    /// Where the annotation goes.
    pub position: AnnotationPosition,
    /// How the annotation looks.
    pub style: AnnotationStyle,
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

impl AnnotationContent {
    /// Check the rules of an annotation, in order: the text holds a character
    /// that is not white space; the font scale is from `MIN_FONT_SCALE` to
    /// `MAX_FONT_SCALE`; the corner radius is from 0 to `MAX_CORNER_RADIUS`; a
    /// fade lasts more than 0 s.
    ///
    /// # Errors
    /// Returns a message for the first broken rule.
    pub fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

/// A starting point for an annotation: a position, a style, and a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationPreset {
    /// A yellow box over the terminal.
    CalloutBox,
    /// A black band below the terminal.
    SubtitleBar,
}

impl AnnotationPreset {
    /// Each preset, in the order that a list shows them.
    pub const ALL: [Self; 2] = [Self::CalloutBox, Self::SubtitleBar];

    /// The name of the preset for a person.
    #[must_use]
    pub fn label(self) -> &'static str {
        ""
    }

    /// The content of an annotation with this preset and `text`.
    #[must_use]
    pub fn content(self, text: String) -> AnnotationContent {
        AnnotationContent {
            text,
            position: AnnotationPosition::Above,
            style: AnnotationStyle {
                background: HexColor::from_rgb(0, 0, 0),
                foreground: HexColor::from_rgb(0, 0, 0),
                font_scale: 1.0,
                corner_radius: 0.0,
            },
            transition: AnnotationTransition::Instant,
        }
    }
}

#[cfg(test)]
mod tests;
