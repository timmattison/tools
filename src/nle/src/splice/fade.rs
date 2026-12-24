//! The fade of the last seconds of a clip into a hard cut (rule 12 of
//! `splice`).
//!
//! The clip keeps playing under the fade. Each output event of the fade window
//! goes to an emulator that runs in the theme of the fade, and each frame
//! paints the live screen of that emulator with its colors moved toward the
//! target color. Thus the fade writes 24-bit colors, and the default colors of
//! a cell (SGR 39 and 49) come from the theme of the fade.

use termstate::{Cell, ColorSource, TerminalState};
use unicode_width::UnicodeWidthChar;

use super::{emulator_at_in_point, RESET_ORIGIN_MODE};
use crate::error::NleError;
use crate::repaint::{self, Glyph, Look, Writer, ASCII_SET};
use crate::types::{Clip, Event, EventType, Fade, FadeTarget};

/// The frames of a fade for each second of its length.
const FADE_FRAME_RATE: f64 = 30.0;
/// The most frames that a fade has. A long fade has fewer frames each second.
const MAX_FADE_FRAMES: u16 = 300;
/// The fewest frames that a fade has: the first frame and the last frame.
const MIN_FADE_FRAMES: u16 = 2;
/// The sequence that resets insert mode (RM 4). The emulator does not model
/// this mode, and the paint writes the characters of the cells as they are.
const RESET_INSERT_MODE: &str = "\x1b[4l";
/// The color of a fade to black.
const BLACK: (u8, u8, u8) = (0, 0, 0);

/// The events of `clip` with the fade at the end of its part, which ends at
/// `part_end`. `held` holds the events of the part, in time order.
///
/// The fade takes the last `fade.duration` of the part, or the whole part when
/// it is shorter. These rules give the events:
/// - An event before the window goes into the answer as it is. An output event
///   also goes to the emulator.
/// - An input event in the window goes into the answer as it is.
/// - An output event in the window does not go into the answer. It goes to the
///   emulator before the first frame at or after its time.
/// - The window has between 2 and `MAX_FADE_FRAMES` frames, 30 for each second.
///   Frame `k` of `n` is at `window_start + length * k / n`. Its progress is
///   `k / (n - 1)`. Each frame is one output event. A frame with no change
///   against the screen before it has no bytes, and it is not an event.
/// - The target of a frame is the live screen of the emulator. Each color of a
///   cell is the resolved color of the emulator, moved toward the target of the
///   fade by the progress. The target is black, or the background of the theme
///   of the fade.
/// - A cell whose foreground equals its background is a space with those
///   colors and no attribute. Without this rule, `apply_tmux_color_corrections`
///   of `termstate`, which `beta` and the preview use to draw a cell, forces a
///   contrasting text color on the foreground that equals a background that is
///   not black, and the text shows again at the end of a fade to the
///   background of a theme. A wide character and its continuation cell both
///   become spaces, or neither.
/// - The colors of the screen are resolved before the first frame, and again
///   only for a frame that feeds an event, because only a feed changes them.
///   The other frames mix the colors that they have.
/// - The first frame starts with a reset of origin mode and of insert mode,
///   because the emulator models neither one and the paint uses absolute
///   positions. It also selects the ASCII set, because the paint writes the
///   characters of the cells as they are. The cursor is hidden.
///
/// # Errors
/// Returns `NleError::RenderError` with the id of `clip` when the emulator
/// fails on an event.
pub(super) fn faded(
    clip: &Clip,
    part_end: f64,
    fade: Fade,
    held: impl IntoIterator<Item = Event>,
) -> Result<Vec<Event>, NleError> {
    faded_with(clip, part_end, fade, held, resolve)
}

/// `faded` with the resolver of the screen as a parameter. `faded` passes
/// `resolve`, and a test passes a resolver that counts its calls.
///
/// # Errors
/// Returns `NleError::RenderError` with the id of `clip` when the emulator
/// fails on an event.
pub(super) fn faded_with(
    clip: &Clip,
    part_end: f64,
    fade: Fade,
    held: impl IntoIterator<Item = Event>,
    mut resolve: impl FnMut(&TerminalState) -> Vec<Resolved>,
) -> Result<Vec<Event>, NleError> {
    let theme = fade.theme.palette();
    let target = match fade.target {
        FadeTarget::Black => BLACK,
        FadeTarget::Background => theme.background,
    };
    let mut terminal = emulator_at_in_point(clip, theme)?;
    let window_start = (part_end - fade.duration.get()).max(clip.timeline_offset.get());
    let length = part_end - window_start;
    let mut answer = Vec::new();
    let mut waiting = Vec::new();
    for event in held {
        match event.event_type {
            EventType::Output if event.time >= window_start => waiting.push(event),
            EventType::Output => {
                feed(&mut terminal, clip, &event)?;
                answer.push(event);
            }
            _ => answer.push(event),
        }
    }
    let width = usize::from(clip.source.width).max(1);
    let mut writer = Writer::from_screen(
        width,
        repaint::full_target(&terminal),
        terminal.is_cursor_visible(),
    );
    let frames = frame_count(length);
    let mut waiting = waiting.into_iter().peekable();
    let mut screen = resolve(&terminal);
    for k in 0..frames {
        let time = window_start + length * f64::from(k) / f64::from(frames);
        let mut fed = false;
        while let Some(event) = waiting.next_if(|event| event.time <= time) {
            feed(&mut terminal, clip, &event)?;
            fed = true;
        }
        if fed {
            screen = resolve(&terminal);
        }
        let progress = f64::from(k) / f64::from(frames - 1);
        let glyphs = target_of(&screen, target, progress);
        let mut data = String::new();
        if k == 0 {
            data.push_str(RESET_ORIGIN_MODE);
            data.push_str(RESET_INSERT_MODE);
            data.push_str(ASCII_SET);
        }
        data.push_str(&writer.paint(&glyphs, None));
        if !data.is_empty() {
            answer.push(Event {
                time,
                event_type: EventType::Output,
                data,
            });
        }
    }
    Ok(answer)
}

/// Send the data of the output `event` to `terminal`.
///
/// # Errors
/// Returns `NleError::RenderError` with the id of `clip` when the emulator
/// fails.
fn feed(terminal: &mut TerminalState, clip: &Clip, event: &Event) -> Result<(), NleError> {
    terminal.process_output(&event.data).map_err(|error| {
        NleError::RenderError(format!(
            "the fade of clip {} failed on an event: {error}",
            clip.id.0
        ))
    })
}

/// The number of frames of a fade of `length` seconds: 30 for each second,
/// rounded up, and between `MIN_FADE_FRAMES` and `MAX_FADE_FRAMES`.
fn frame_count(length: f64) -> u16 {
    let wanted = length * FADE_FRAME_RATE;
    (MIN_FADE_FRAMES..=MAX_FADE_FRAMES)
        .find(|&frames| f64::from(frames) >= wanted)
        .unwrap_or(MAX_FADE_FRAMES)
}

/// A cell of the screen of the emulator of a fade, with the colors that the
/// emulator draws it with.
#[derive(Debug, Clone, Copy)]
pub(super) struct Resolved {
    /// The glyph of the cell, with its color sources.
    glyph: Glyph,
    /// The foreground color that the emulator draws the cell with.
    fg: (u8, u8, u8),
    /// The background color that the emulator draws the cell with.
    bg: (u8, u8, u8),
    /// True for the continuation cell of a wide character.
    continuation: bool,
    /// True for a wide character whose continuation cell comes next.
    starts_pair: bool,
}

/// The cells of the screen of `terminal`, in row order, each with the colors
/// that the emulator draws it with.
pub(super) fn resolve(terminal: &TerminalState) -> Vec<Resolved> {
    let mut screen = Vec::new();
    for row in terminal.get_grid() {
        for (index, cell) in row.iter().enumerate() {
            let (fg, bg) = terminal.resolve_cell_colors(cell);
            screen.push(Resolved {
                glyph: repaint::glyph_of(cell),
                fg,
                bg,
                continuation: cell.ch == termstate::WIDE_CONTINUATION,
                starts_pair: starts_pair(cell, row.get(index + 1)),
            });
        }
    }
    screen
}

/// The glyphs of `screen`, in row order, with the colors moved toward `target`
/// by `progress` (0 keeps the colors, 1 gives `target`).
fn target_of(screen: &[Resolved], target: (u8, u8, u8), progress: f64) -> Vec<Glyph> {
    let mut glyphs = Vec::new();
    let mut blanked_pair = None;
    for cell in screen {
        if let Some(glyph) = blanked_pair.take() {
            glyphs.push(glyph);
            continue;
        }
        let (fg, bg) = (
            mix(cell.fg, target, progress),
            mix(cell.bg, target, progress),
        );
        let mut glyph = cell.glyph;
        glyph.look.fg = ColorSource::Rgb(fg.0, fg.1, fg.2);
        glyph.look.bg = ColorSource::Rgb(bg.0, bg.1, bg.2);
        if fg == bg && !cell.continuation {
            glyph = Glyph {
                ch: ' ',
                look: Look {
                    fg: glyph.look.fg,
                    bg: glyph.look.bg,
                    ..Look::default()
                },
            };
            if cell.starts_pair {
                blanked_pair = Some(glyph);
            }
        }
        glyphs.push(glyph);
    }
    glyphs
}

/// True when `cell` is a wide character and `next` is its continuation cell.
fn starts_pair(cell: &Cell, next: Option<&Cell>) -> bool {
    UnicodeWidthChar::width(cell.ch) == Some(2)
        && next.is_some_and(|next| next.ch == termstate::WIDE_CONTINUATION)
}

/// The color that is `progress` of the way from `from` to `to`, for each
/// channel.
fn mix(from: (u8, u8, u8), to: (u8, u8, u8), progress: f64) -> (u8, u8, u8) {
    (
        mix_channel(from.0, to.0, progress),
        mix_channel(from.1, to.1, progress),
        mix_channel(from.2, to.2, progress),
    )
}

/// The value that is `progress` of the way from `from` to `to`, rounded and
/// limited to 0 to 255.
fn mix_channel(from: u8, to: u8, progress: f64) -> u8 {
    let value = f64::from(from) + (f64::from(to) - f64::from(from)) * progress;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is rounded and limited to 0 to 255 first, and `as` saturates"
    )]
    let channel = value.round().clamp(0.0, 255.0) as u8;
    channel
}
