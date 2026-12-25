//! The screen of a recording that shows a text annotation. In this module, an
//! annotation is a text annotation, because the player does not draw a highlight.
//!
//! The player does not write the recorded bytes of such a recording. It feeds
//! them to the emulator of `termstate`, puts the annotations over the cells of
//! the emulator, and writes the cells that changed. Thus it knows the cells
//! under an annotation, and it puts them back when the annotation ends.

use anyhow::Result;
use termstate::paint::{glyph_of, Glyph, Look, Writer};
use termstate::{Cell, ColorSource, TerminalState, TerminalTheme, WIDE_CONTINUATION};
use termvideo::annotation::{
    columns_of, in_draw_order, opacity, parse_color, to_channel, wrapped_lines, AnnotationPosition,
    TextAnnotation,
};
use unicode_width::UnicodeWidthChar;

use crate::Recording;

/// The sequences that give an empty screen with the default colors and a hidden
/// cursor.
const EMPTY_SCREEN: &str = "\x1b[0m\x1b[2J\x1b[?25l";

/// A 24-bit color: red, green, and blue.
type Color = (u8, u8, u8);

/// The color that a fade starts from when the recording sets no background.
const BLACK: Color = (0, 0, 0);

/// The most cells of a recording that has annotations. A damaged size in the
/// file then does not take all the memory. The keystroke HUD of `nle` has the
/// same limit.
const MAX_CELLS: usize = 1_000_000;

/// The columns and the rows of a terminal.
#[derive(Debug, Clone, Copy)]
struct Size {
    columns: usize,
    rows: usize,
}

impl From<(u16, u16)> for Size {
    fn from((columns, rows): (u16, u16)) -> Self {
        Self {
            columns: columns.into(),
            rows: rows.into(),
        }
    }
}

/// The screen of a recording that has annotations, on the terminal of the
/// viewer.
pub struct AnnotatedScreen {
    /// The terminal of the recording, at the time of the last output that it
    /// got.
    emulator: TerminalState,
    recording: Size,
    viewer: Size,
    /// The annotations that show, in the order of their draw.
    notes: Vec<TextAnnotation>,
    layout: Layout,
    /// The model of the terminal of the viewer, or `None` before the first
    /// paint and after a resize.
    writer: Option<Writer>,
    /// The time of the last paint.
    painted: Option<f64>,
}

impl AnnotatedScreen {
    /// The screen of `recording` on a terminal of `viewer` columns and rows, or
    /// `None` when the recording has no annotation that shows.
    ///
    /// # Errors
    ///
    /// Returns an error when the recording has more than [`MAX_CELLS`] cells.
    pub fn new(recording: &Recording, viewer: (u16, u16)) -> Result<Option<Self>> {
        let notes = in_draw_order(&recording.annotations);
        if notes.is_empty() {
            return Ok(None);
        }
        let (width, height) = (recording.width, recording.height);
        anyhow::ensure!(
            usize::from(width) * usize::from(height) <= MAX_CELLS,
            "The recording is {width}x{height} cells, and beta play draws a recording that has \
             annotations only up to {MAX_CELLS} cells. Correct `width` and `height` in the file, \
             or remove `annotations` from the file to play it without them."
        );
        let size = Size::from((width, height));
        let viewer = Size::from(viewer);
        Ok(Some(Self {
            emulator: emulator(size),
            recording: size,
            viewer,
            layout: Layout::new(&notes, size, viewer),
            notes,
            writer: None,
            painted: None,
        }))
    }

    /// Tells if the terminal of the viewer is too small for the recording.
    pub fn is_cut_off(&self) -> bool {
        self.viewer.columns < self.recording.columns || self.viewer.rows < self.recording.rows
    }

    /// The time when the last annotation ends.
    pub fn annotations_end(&self) -> f64 {
        self.notes
            .iter()
            .map(|note| note.start + note.duration)
            .fold(0.0, f64::max)
    }

    /// Goes back to the empty screen before the first output.
    pub fn restart(&mut self) {
        self.emulator = emulator(self.recording);
    }

    /// Lays the screen out again for a terminal of `viewer` columns and rows.
    /// The next paint clears the terminal and writes each cell.
    pub fn resize(&mut self, viewer: (u16, u16)) {
        self.viewer = Size::from(viewer);
        self.layout = Layout::new(&self.notes, self.recording, self.viewer);
        self.writer = None;
        self.painted = None;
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
        let lines = target.chunks_mut(columns.max(1)).skip(self.layout.top);
        for (line, cells) in lines.zip(self.emulator.get_grid()) {
            for (glyph, cell) in line.iter_mut().zip(cells) {
                *glyph = self.glyph(cell);
            }
        }

        let (column, row) = self.emulator.get_cursor_position();
        let row = row + self.layout.top;
        let mut cursor = (self.emulator.is_cursor_visible() && column < columns && row < rows)
            .then_some((column, row));
        let default_text = self.color(ColorSource::Default, self.emulator.foreground_override());
        let screen_color = self.emulator.background_override().unwrap_or(BLACK);
        for (note, place) in self.notes.iter().zip(&self.layout.boxes) {
            let opacity = opacity(note, time);
            if opacity <= 0.0 {
                continue;
            }
            let color = |text| Some(rgb(mix(screen_color, parse_color(text)?, opacity)));
            let look = NoteLook {
                foreground: color(&note.style.foreground).unwrap_or(default_text),
                background: color(&note.style.background),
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

    /// The glyph of `cell` for the terminal of the viewer.
    ///
    /// The recording can set its default colors (OSC 10 and OSC 11) and the
    /// colors of its palette (OSC 4). The player does not send these sequences,
    /// because their colors would stay in the terminal of the viewer after the
    /// playback. Thus each cell that uses such a color gets it as a 24-bit
    /// color.
    fn glyph(&self, cell: &Cell) -> Glyph {
        let mut glyph = glyph_of(cell);
        glyph.look.fg = self.color(cell.fg_source, self.emulator.foreground_override());
        glyph.look.bg = self.color(cell.bg_source, self.emulator.background_override());
        glyph
    }

    /// The color `source` with the change that the recording made to it.
    /// `default` is the default color that the recording set.
    fn color(&self, source: ColorSource, default: Option<Color>) -> ColorSource {
        let set = match source {
            ColorSource::Default => default,
            ColorSource::Base(index) | ColorSource::Indexed(index) => {
                self.emulator.palette_override(index)
            }
            ColorSource::Rgb(..) => None,
        };
        set.map_or(source, rgb)
    }
}

/// An empty terminal of `size`.
fn emulator(size: Size) -> TerminalState {
    TerminalState::new(size.columns, size.rows, TerminalTheme::auto())
}

/// The source of a 24-bit color.
fn rgb((red, green, blue): Color) -> ColorSource {
    ColorSource::Rgb(red, green, blue)
}

/// The color that is `part` of the way from `from` to `to`.
///
/// A cell has no opacity, thus a fade moves the colors of an annotation from
/// the default background of the screen. The keystroke HUD of `nle` does the
/// same.
fn mix(from: Color, to: Color, part: f64) -> Color {
    let channel =
        |from: u8, to: u8| to_channel(f64::from(from) + (f64::from(to) - f64::from(from)) * part);
    (
        channel(from.0, to.0),
        channel(from.1, to.1),
        channel(from.2, to.2),
    )
}

/// The colors of an annotation at one time.
struct NoteLook {
    foreground: ColorSource,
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
        let under = glyph.look;
        // A reverse cell shows its text color as its background. Thus a text
        // with no box stays reverse there.
        let reverse = self.background.is_none() && under.reverse;
        let (fg, bg) = if reverse {
            (under.fg, self.foreground)
        } else {
            (self.foreground, self.background.unwrap_or(under.bg))
        };
        let look = Look {
            fg,
            bg,
            reverse,
            ..Look::default()
        };
        *glyph = Glyph { ch, look };
        true
    }
}

/// Where the recording and its annotations go on the terminal of the viewer.
///
/// The recording starts at the left edge. It has blank rows above it only when
/// an annotation above it fits there. The layout counts each annotation at each
/// time, thus the recording never moves during a playback.
struct Layout {
    /// The row of the top edge of the recording.
    top: usize,
    /// The box of each annotation, in the order of the annotations.
    boxes: Vec<NoteBox>,
}

impl Layout {
    /// The layout of `notes` for a `recording` on the terminal of the `viewer`.
    ///
    /// An annotation above or below goes outside the recording when the viewer
    /// has rows for all of its lines there. The annotations above get their
    /// rows first. Each other annotation goes over the top rows or over the
    /// bottom rows of the recording.
    fn new(notes: &[TextAnnotation], recording: Size, viewer: Size) -> Self {
        let mut boxes: Vec<NoteBox> = notes
            .iter()
            .map(|note| NoteBox::new(note, recording, viewer))
            .collect();
        let room = viewer.rows.saturating_sub(recording.rows);
        let top = notes
            .iter()
            .zip(&boxes)
            .filter(|(note, _)| matches!(note.position, AnnotationPosition::Above))
            .map(|(_, place)| place.lines.len())
            .filter(|lines| *lines <= room)
            .max()
            .unwrap_or(0);
        let bottom = (top + recording.rows).min(viewer.rows);
        for (note, place) in notes.iter().zip(&mut boxes) {
            let lines = place.lines.len();
            place.top = match note.position {
                AnnotationPosition::Above => top.checked_sub(lines).unwrap_or(top),
                AnnotationPosition::Below if lines <= viewer.rows - bottom => bottom,
                AnnotationPosition::Below => bottom.saturating_sub(lines).max(top),
                AnnotationPosition::Overlay { .. } => top + place.top,
            };
        }
        Self { top, boxes }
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
    /// The row of an overlay counts from the top edge of the recording, and the
    /// row of each other annotation is 0. [`Layout::new`] sets the row on the
    /// terminal of the viewer.
    ///
    /// An overlay at a cell outside the recording goes to the last column or to
    /// the last row. Each other annotation goes to the middle of the recording.
    fn new(note: &TextAnnotation, recording: Size, viewer: Size) -> Self {
        let visible_columns = recording.columns.min(viewer.columns);
        let lines_from = |left: usize| {
            lines_of(
                &note.text,
                visible_columns.saturating_sub(left),
                viewer.columns.saturating_sub(left),
            )
        };
        if let AnnotationPosition::Overlay { row, column } = note.position {
            let left = usize::from(column).min(recording.columns.saturating_sub(1));
            Self {
                left,
                top: usize::from(row).min(recording.rows.saturating_sub(1)),
                lines: lines_from(left),
            }
        } else {
            let lines = lines_from(0);
            let width = lines.first().map_or(0, Vec::len);
            Self {
                left: visible_columns.saturating_sub(width) / 2,
                top: 0,
                lines,
            }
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
