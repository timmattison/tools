//! The screen of a recording that has annotations.
//!
//! The player does not write the recorded bytes of such a recording. It feeds
//! them to the emulator of `termstate`, puts the annotations over the cells of
//! the emulator, and writes the cells that changed. Thus it knows the cells
//! under an annotation, and it puts them back when the annotation ends.

use anyhow::Result;
use termstate::paint::{glyph_of, Glyph, Look, Writer};
use termstate::{ColorSource, TerminalState, TerminalTheme, WIDE_CONTINUATION};
use unicode_width::UnicodeWidthChar;

use crate::annotation::{columns_of, in_draw_order, opacity, parse_color, wrapped_lines};
use crate::{Annotation, AnnotationPosition, Recording};

/// The sequences that give an empty screen with the default colors and a hidden
/// cursor.
const EMPTY_SCREEN: &str = "\x1b[0m\x1b[2J\x1b[?25l";

/// The columns and the rows of a terminal.
#[derive(Debug, Clone, Copy)]
struct Size {
    columns: usize,
    rows: usize,
}

/// The screen of a recording that has annotations, on the terminal of the
/// viewer.
pub struct AnnotatedScreen {
    /// The terminal of the recording, at the time of the last output that it
    /// got.
    emulator: TerminalState,
    recording: Size,
    viewer: Size,
    /// The annotations that show, in the order of their draw, each with its
    /// box.
    notes: Vec<(Annotation, NoteBox)>,
    /// The model of the terminal of the viewer, or `None` before the first
    /// paint.
    writer: Option<Writer>,
    /// The time of the last paint.
    painted: Option<f64>,
}

impl AnnotatedScreen {
    /// The screen of `recording` on a terminal of `viewer` columns and rows, or
    /// `None` when the recording has no annotation that shows.
    pub fn new(recording: &Recording, viewer: (u16, u16)) -> Option<Self> {
        let notes = in_draw_order(&recording.annotations);
        if notes.is_empty() {
            return None;
        }
        let size = Size {
            columns: recording.width.into(),
            rows: recording.height.into(),
        };
        let viewer = Size {
            columns: viewer.0.into(),
            rows: viewer.1.into(),
        };
        Some(Self {
            emulator: emulator(size),
            recording: size,
            viewer,
            notes: notes
                .into_iter()
                .map(|note| {
                    let place = NoteBox::new(&note, size, viewer);
                    (note, place)
                })
                .collect(),
            writer: None,
            painted: None,
        })
    }

    /// Goes back to the empty screen before the first output.
    pub fn restart(&mut self) {
        self.emulator = emulator(self.recording);
    }

    /// Runs `data`, an output of the recording.
    pub fn feed(&mut self, data: &str) -> Result<()> {
        self.emulator.process_output(data)
    }

    /// The bytes that bring the terminal of the viewer from the last paint to
    /// the screen at `time`. The caller must feed the outputs up to `time`
    /// first.
    pub fn paint(&mut self, time: f64) -> String {
        if self.painted == Some(time) {
            return String::new();
        }
        self.painted = Some(time);
        let (target, cursor) = self.target(time);
        let mut bytes = String::new();
        let columns = self.viewer.columns;
        let writer = self.writer.get_or_insert_with(|| {
            bytes.push_str(EMPTY_SCREEN);
            Writer::from_screen(columns, vec![Glyph::BLANK; target.len()], false)
        });
        bytes.push_str(&writer.paint(&target, cursor));
        bytes
    }

    /// The cells of the terminal of the viewer at `time`, in row order, and the
    /// place of the cursor. The cursor is hidden when the recording hides it or
    /// an annotation covers it.
    fn target(&self, time: f64) -> (Vec<Glyph>, Option<(usize, usize)>) {
        let Size { columns, rows } = self.viewer;
        let mut target = vec![Glyph::BLANK; columns * rows];
        for (line, cells) in target
            .chunks_mut(columns.max(1))
            .zip(self.emulator.get_grid())
        {
            for (glyph, cell) in line.iter_mut().zip(cells) {
                *glyph = glyph_of(cell);
            }
        }

        let (column, row) = self.emulator.get_cursor_position();
        let mut cursor = (self.emulator.is_cursor_visible() && column < columns && row < rows)
            .then_some((column, row));
        for (note, place) in &self.notes {
            if opacity(note, time) <= 0.0 {
                continue;
            }
            let look = NoteLook {
                foreground: parse_color(&note.style.foreground).map(rgb),
                background: parse_color(&note.style.background).map(rgb),
            };
            for (at, ch) in place.cells(self.viewer) {
                if let Some(glyph) = target.get_mut(at.1 * columns + at.0) {
                    if look.put(ch, glyph) && cursor == Some(at) {
                        cursor = None;
                    }
                }
            }
        }
        (target, cursor)
    }
}

/// An empty terminal of `size`.
fn emulator(size: Size) -> TerminalState {
    TerminalState::new(size.columns, size.rows, TerminalTheme::auto())
}

/// The source of a 24-bit color.
fn rgb((red, green, blue): (u8, u8, u8)) -> ColorSource {
    ColorSource::Rgb(red, green, blue)
}

/// The colors of an annotation at one time.
struct NoteLook {
    /// `None` gives the default text color of the viewer.
    foreground: Option<ColorSource>,
    /// `None` gives a text with no box.
    background: Option<ColorSource>,
}

impl NoteLook {
    /// Puts `ch` of the annotation over `glyph`, and tells if it covers the
    /// cell. A space of a text with no box covers nothing.
    fn put(&self, ch: char, glyph: &mut Glyph) -> bool {
        if self.background.is_none() && ch == ' ' {
            return false;
        }
        *glyph = Glyph {
            ch,
            look: Look {
                fg: self.foreground.unwrap_or_default(),
                bg: self.background.unwrap_or(glyph.look.bg),
                ..Look::default()
            },
        };
        true
    }
}

/// The box of an annotation on the terminal of the viewer.
struct NoteBox {
    /// The column of the left edge.
    left: usize,
    /// The row of the top edge.
    top: usize,
    /// The characters of each line, with the blanks up to the right edge.
    lines: Vec<Vec<char>>,
}

impl NoteBox {
    /// The box of `note` for a `recording` on the terminal of the `viewer`.
    ///
    /// A cell outside the recording gives its last column or its last row.
    fn new(note: &Annotation, recording: Size, viewer: Size) -> Self {
        let visible_columns = recording.columns.min(viewer.columns);
        let AnnotationPosition::Overlay { row, column } = note.position else {
            return Self {
                left: 0,
                top: 0,
                lines: Vec::new(),
            };
        };
        let left = usize::from(column).min(recording.columns.saturating_sub(1));
        let top = usize::from(row).min(recording.rows.saturating_sub(1));
        Self {
            left,
            top,
            lines: lines_of(
                &note.text,
                visible_columns.saturating_sub(left),
                viewer.columns.saturating_sub(left),
            ),
        }
    }

    /// Each cell of the box that is on the terminal of the `viewer`, as its
    /// `(column, row)` place and its character.
    fn cells(&self, viewer: Size) -> impl Iterator<Item = ((usize, usize), char)> + '_ {
        (self.top..viewer.rows)
            .zip(&self.lines)
            .flat_map(move |(row, line)| {
                (self.left..viewer.columns)
                    .zip(line)
                    .map(move |(column, ch)| ((column, row), *ch))
            })
    }
}

/// The characters of the lines of `text`, which [`wrapped_lines`] wraps. A wide
/// character has a continuation after it, and each line has the width of the
/// longest one.
fn lines_of(text: &str, to_terminal_edge: usize, to_viewer_edge: usize) -> Vec<Vec<char>> {
    let lines = wrapped_lines(text, to_terminal_edge, to_viewer_edge);
    let width = lines.iter().map(|line| columns_of(line)).max().unwrap_or(0);
    lines
        .iter()
        .map(|line| {
            let mut cells = Vec::with_capacity(width);
            for ch in line.chars() {
                cells.push(ch);
                if ch.width() == Some(2) {
                    cells.push(WIDE_CONTINUATION);
                }
            }
            cells.resize(width, ' ');
            cells
        })
        .collect()
}
