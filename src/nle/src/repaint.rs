//! The escape sequences that bring an output terminal to the screen and the
//! state of a `termstate` emulator.
//!
//! The `Writer` of `termstate::paint` is the model of the output terminal. It
//! paints a target screen with the fewest bytes. The function `restore` brings
//! the output terminal to the full screen and to the modes of the emulator that
//! the screen does not show. The viewport filter uses this module, and the
//! splice of the clips uses it too.

use termstate::paint::{cup, cursor_style, sgr, HIDE_CURSOR};
pub(crate) use termstate::paint::{full_target, glyph_of, Glyph, Look, Writer, SHOW_CURSOR};
use termstate::{CharacterSets, CursorLook, TerminalState};

use crate::ansi::SAVE_CURSOR;

/// The sequences that put the ASCII character set into G0 and into G1, and
/// select G0 (SI). They start with ESC, thus they also stop an open sequence.
pub(crate) const ASCII_SET: &str = "\x1b(B\x1b)B\x0f";
/// The sequence that turns autowrap on (mode 7, DECAWM).
const AUTOWRAP_ON: &str = "\x1b[?7h";
/// The sequence that turns autowrap off (mode 7, DECAWM).
const AUTOWRAP_OFF: &str = "\x1b[?7l";
/// The sequences that give the cursor the shape and the blink of a terminal
/// after a reset: DECSCUSR 0, then a reset of mode 12. DECSCUSR 0 blinks,
/// thus the second sequence is necessary.
pub(crate) const DEFAULT_CURSOR_STYLE: &str = "\x1b[0 q\x1b[?12l";

/// The bytes that bring the output terminal that `writer` models to the
/// screen and the state of `terminal`, and update `writer`.
///
/// The bytes have this order: the cells that differ, the scrolling region
/// (DECSTBM), the autowrap mode (mode 7), the look of the cursor (DECSCUSR,
/// then OSC 12, each part that is not the default), the pen (one SGR), the
/// saved cursor position (a CUP, then `ESC 7`), the pending wrap (the cell at
/// the cursor again, when the emulator has a wrap pending), the character sets
/// of G0 and G1 and the selected one (each part that is not the default), the
/// cursor (a CUP, then mode 25), and last the unfinished sequence of
/// `terminal`. The cursor gets a CUP only when no wrap is pending, because a
/// CUP ends a pending wrap.
///
/// The bytes do not set the colors of OSC 4, OSC 10, and OSC 11.
///
/// The output terminal reads the unfinished sequence last, so the events after
/// it finish the sequence. Before these bytes, the output terminal must have
/// the default character sets. Its cursor must have the default look or the
/// look of `terminal`.
pub(crate) fn restore(terminal: &TerminalState, writer: &mut Writer) -> String {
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
    data.push_str(&look_sequences(terminal.cursor_look()));
    let pen = pen_of(terminal);
    data.push_str(&sgr(&pen));
    writer.set_pen(pen);
    let (saved_x, saved_y) = terminal.saved_cursor_position();
    data.push_str(&cup(saved_x, saved_y));
    data.push_str(SAVE_CURSOR);
    let (cursor_x, cursor_y) = terminal.get_cursor_position();
    // The real terminal holds a pending wrap only after it writes the
    // character in the last column again. This step comes before the
    // character sets, because the real terminal has the default ones.
    let wrap_pending = terminal.is_wrap_pending();
    if wrap_pending {
        // A wide character in the last two columns holds the pending wrap
        // in the last column, thus the write starts at its first cell.
        if let Some((column, cell)) = terminal.character_at(cursor_x, cursor_y) {
            writer.rewrite(column, cursor_y, glyph_of(cell), &mut data);
        }
    }
    data.push_str(&CharacterSets::default().change_to(terminal.character_sets()));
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
    data.push_str(&terminal.unfinished_sequence());
    data
}

/// The sequences that give a cursor of the default look the look `look`: a
/// DECSCUSR for the shape and the blink, and an OSC 12 for the color. A part
/// that is the default gets no bytes. The emulator does not know if the program
/// set a steady block, and a forced block replaces the shape that the user of a
/// real terminal chose.
fn look_sequences(look: CursorLook) -> String {
    let default = CursorLook::default();
    let mut data = String::new();
    if (look.shape, look.blink) != (default.shape, default.blink) {
        data.push_str(&format!("\x1b[{} q", cursor_style(look.shape, look.blink)));
    }
    if let Some((r, g, b)) = look.color {
        data.push_str(&format!("\x1b]12;#{r:02x}{g:02x}{b:02x}\x1b\\"));
    }
    data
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
