//! Tests of the paint module.

use super::{cursor_style, Glyph, Look, Writer};
use crate::{ColorSource, CursorShape, TerminalState, TerminalTheme};

/// A glyph with the default look.
fn glyph(ch: char) -> Glyph {
    Glyph {
        ch,
        look: Look::default(),
    }
}

/// A target of `width` by `height` that is blank except for `cells`, which
/// are `(column, row, glyph)`.
fn target(width: usize, height: usize, cells: &[(usize, usize, Glyph)]) -> Vec<Glyph> {
    let mut grid = vec![Glyph::BLANK; width * height];
    for (x, y, glyph) in cells {
        grid[y * width + x] = *glyph;
    }
    grid
}

#[test]
fn a_paint_of_the_model_writes_nothing() {
    let mut writer = Writer::blank(3, 2);

    assert_eq!(writer.paint(&target(3, 2, &[]), Some((0, 0))), "");
}

#[test]
fn a_paint_writes_a_cup_for_a_cell_that_the_cursor_is_not_on() {
    let mut writer = Writer::blank(3, 2);
    let cells = target(3, 2, &[(2, 1, glyph('A'))]);

    assert_eq!(writer.paint(&cells, Some((0, 0))), "\x1b[2;3HA\x1b[1;1H");
}

#[test]
fn a_paint_writes_the_cursor_visibility_when_it_changes() {
    let mut writer = Writer::blank(3, 2);
    let blank = target(3, 2, &[]);

    assert_eq!(writer.paint(&blank, None), "\x1b[?25l");
    assert_eq!(writer.paint(&blank, None), "");
    assert_eq!(writer.paint(&blank, Some((0, 0))), "\x1b[?25h");
    assert_eq!(writer.paint(&blank, Some((0, 0))), "");
}

#[test]
fn a_paint_writes_one_sgr_for_cells_with_the_same_look() {
    let mut writer = Writer::blank(4, 1);
    let look = Look {
        fg: ColorSource::Base(12),
        bg: ColorSource::Base(3),
        bold: true,
        italic: true,
        underline: true,
        ..Look::default()
    };
    let styled = |ch| Glyph { ch, look };
    let cells = target(4, 1, &[(0, 0, styled('a')), (1, 0, styled('b'))]);

    assert_eq!(writer.paint(&cells, Some((2, 0))), "\x1b[0;1;3;4;94;43mab");
}

#[test]
fn a_paint_writes_each_form_of_a_color() {
    let cases = [
        (
            ColorSource::Base(1),
            ColorSource::Base(9),
            "\x1b[0;31;101mx",
        ),
        (
            ColorSource::Base(20),
            ColorSource::Base(20),
            "\x1b[0;38;5;20;48;5;20mx",
        ),
        (
            ColorSource::Indexed(200),
            ColorSource::Indexed(7),
            "\x1b[0;38;5;200;48;5;7mx",
        ),
        (
            ColorSource::Rgb(1, 2, 3),
            ColorSource::Rgb(4, 5, 6),
            "\x1b[0;38;2;1;2;3;48;2;4;5;6mx",
        ),
        (
            ColorSource::Default,
            ColorSource::Rgb(4, 5, 6),
            "\x1b[0;48;2;4;5;6mx",
        ),
        (ColorSource::Base(7), ColorSource::Default, "\x1b[0;37mx"),
    ];
    for (fg, bg, expected) in cases {
        let mut writer = Writer::blank(2, 1);
        let look = Look {
            fg,
            bg,
            ..Look::default()
        };
        let cells = target(2, 1, &[(0, 0, Glyph { ch: 'x', look })]);

        assert_eq!(writer.paint(&cells, Some((1, 0))), expected);
    }
}

#[test]
fn a_paint_resets_the_pen_for_a_default_cell_after_a_styled_one() {
    let mut writer = Writer::blank(3, 1);
    let red = Glyph {
        ch: 'r',
        look: Look {
            fg: ColorSource::Base(1),
            ..Look::default()
        },
    };

    let first = writer.paint(&target(3, 1, &[(0, 0, red)]), Some((1, 0)));
    let second = writer.paint(
        &target(3, 1, &[(0, 0, red), (1, 0, glyph('d'))]),
        Some((2, 0)),
    );

    assert_eq!(first, "\x1b[0;31mr");
    assert_eq!(second, "\x1b[0md");
}

#[test]
fn the_cursor_of_the_model_is_unknown_after_the_last_column() {
    let mut writer = Writer::blank(2, 2);
    let cells = target(2, 2, &[(1, 0, glyph('a')), (0, 1, glyph('b'))]);

    assert_eq!(writer.paint(&cells, Some((1, 1))), "\x1b[1;2Ha\x1b[2;1Hb");
}

#[test]
fn an_emulator_reads_the_cursor_style_as_its_shape_and_blink() {
    for shape in [CursorShape::Block, CursorShape::Underline, CursorShape::Bar] {
        for blink in [false, true] {
            let mut terminal = TerminalState::new(2, 1, TerminalTheme::auto());

            terminal
                .process_output(&format!("\x1b[{} q", cursor_style(shape, blink)))
                .unwrap();

            let look = terminal.cursor_look();
            assert_eq!((look.shape, look.blink), (shape, blink));
        }
    }
}
