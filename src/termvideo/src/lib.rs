//! The video export that `beta` and `nle` share: it draws the frames of a
//! terminal recording and encodes them into an MP4 or a GIF with FFmpeg.
//!
//! [`export_video`] is the one entrance. It takes a [`Source`], which is what
//! the video shows, and the [`Settings`], which say how it looks. The crate
//! holds the fonts, the layout and the draw of a frame, the annotations, the
//! chapters of an MP4, and the pipe to FFmpeg.
//!
//! The module [`annotation`] holds the types of an annotation. It also holds
//! the rules that the video shares with `beta play`, which draws the
//! annotations into the cells of a terminal. The module [`zoom`] holds the type
//! of a zoom, which only the web export of `beta` shows.
//!
//! The crate does not read a recording file, and it writes nothing to stdout. It
//! gives each step of the export to a callback as a [`Progress`], and the caller
//! writes the text of its report. When the environment holds `BETA_DEBUG`, an
//! export writes the status bar of `tmux` that it found to stderr.

#![deny(clippy::print_stdout)]

pub mod annotation;
mod annotation_layer;
mod canvas;
mod layout;
mod source;
mod text;
mod tmux;
mod video;
pub mod zoom;

pub use canvas::{Area, Canvas, Color, TextStyle, MAX_TEXT_CHARS, MAX_TEXT_SIZE};
pub use source::{Chapter, Event, EventType, Source};
pub use video::{export_video, Frame, FrameHook, Grid, Progress, Resolution, Settings};
