//! The model of an output terminal, and the escape sequences that bring that
//! terminal to the screen and the state of a `termstate` emulator.
//!
//! The `Writer` is the model of the output terminal. It paints a target screen
//! with the fewest bytes. The function `restore` brings the output terminal to
//! the full screen and to each state of the emulator that the screen does not
//! show. The viewport filter uses this module, and the splice of the clips
//! uses it too.

mod writer;

use termstate::{Cell, TerminalState};

use self::writer::{cup, sgr, HIDE_CURSOR, SHOW_CURSOR};
pub(crate) use self::writer::{Glyph, Look, Writer};
use crate::ansi::SAVE_CURSOR;

/// The sequence that selects the ASCII character set.
pub(crate) const ASCII_SET: &str = "\x1b(B";
/// The sequence that selects the line-drawing character set.
const LINE_DRAWING_SET: &str = "\x1b(0";
/// The sequence that turns autowrap on (mode 7, DECAWM).
const AUTOWRAP_ON: &str = "\x1b[?7h";
/// The sequence that turns autowrap off (mode 7, DECAWM).
const AUTOWRAP_OFF: &str = "\x1b[?7l";

/// The bytes that bring the output terminal that `writer` models to the
/// screen and the state of `terminal`, and update `writer`.
///
/// The bytes have this order: the cells that differ, the scrolling region
/// (DECSTBM), the autowrap mode (mode 7), the pen (one SGR), the saved cursor
/// position (a CUP, then `ESC 7`), the pending wrap (the cell at the cursor
/// again, when the emulator has a wrap pending), the line-drawing character set
/// (`ESC ( 0`, when the emulator uses it), the cursor (a CUP, then mode 25),
/// and last `open`. The cursor gets a CUP only when no wrap is pending, because
/// a CUP ends a pending wrap.
///
/// `open` is the text of an escape sequence that the input left open. The
/// output terminal reads it last, so the events after it finish the sequence.
/// The output terminal must be in the ASCII character set before these bytes.
pub(crate) fn restore(terminal: &TerminalState, writer: &mut Writer, open: &str) -> String {
    let mut data = String::new();
    writer.paint_cells(&full_target(terminal), &mut data);
    let (top, bottom) = terminal.scroll_region();
    data.push_str(&format!(
        "\x1b[{};{}r",
        top.saturating_add(1),
        bottom.saturating_add(1)
    ));
    data.push_str(if terminal.uses_autowrap() {
        AUTOWRAP_ON
    } else {
        AUTOWRAP_OFF
    });
    let pen = pen_of(terminal);
    data.push_str(&sgr(&pen));
    writer.set_pen(pen);
    let (saved_x, saved_y) = terminal.saved_cursor_position();
    data.push_str(&cup(saved_x, saved_y));
    data.push_str(SAVE_CURSOR);
    let (cursor_x, cursor_y) = terminal.get_cursor_position();
    // The real terminal holds a pending wrap only after it writes the
    // character in the last column again. This step comes before the
    // line-drawing set, because the real terminal is in the ASCII set.
    let wrap_pending = terminal.is_wrap_pending();
    if wrap_pending {
        // A wide character in the last two columns holds the pending wrap
        // in the last column, thus the write starts at its first cell.
        if let Some((column, cell)) = terminal.character_at(cursor_x, cursor_y) {
            writer.rewrite(column, cursor_y, glyph_of(cell), &mut data);
        }
    }
    if terminal.uses_line_drawing() {
        data.push_str(LINE_DRAWING_SET);
    }
    // A CUP ends a pending wrap, so a pending wrap gets none.
    if !wrap_pending {
        data.push_str(&cup(cursor_x, cursor_y));
    }
    data.push_str(if terminal.is_cursor_visible() {
        SHOW_CURSOR
    } else {
        HIDE_CURSOR
    });
    // The real terminal reads the start of the open sequence again, so the
    // events after the restore finish it.
    data.push_str(open);
    data
}

/// The glyphs of the whole grid of `terminal`, in row order.
pub(crate) fn full_target(terminal: &TerminalState) -> Vec<Glyph> {
    terminal
        .get_grid()
        .iter()
        .flat_map(|cells| cells.iter().map(glyph_of))
        .collect()
}

/// The look that the pen of `terminal` gives the next printed character.
pub(crate) fn pen_of(terminal: &TerminalState) -> Look {
    Look {
        fg: terminal.current_fg_source,
        bg: terminal.current_bg_source,
        bold: terminal.bold,
        italic: terminal.italic,
        underline: terminal.underline,
        dim: terminal.dim,
        blink: terminal.blink,
        reverse: terminal.reverse,
        hidden: terminal.hidden,
        strikethrough: terminal.strikethrough,
    }
}

/// The glyph that an emulator cell shows.
pub(crate) fn glyph_of(cell: &Cell) -> Glyph {
    Glyph {
        ch: cell.ch,
        look: Look {
            fg: cell.fg_source,
            bg: cell.bg_source,
            bold: cell.bold,
            italic: cell.italic,
            underline: cell.underline,
            dim: cell.dim,
            blink: cell.blink,
            reverse: cell.reverse,
            hidden: cell.hidden,
            strikethrough: cell.strikethrough,
        },
    }
}

#[cfg(test)]
mod tests;
