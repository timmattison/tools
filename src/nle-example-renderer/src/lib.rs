//! An example renderer. It draws a bar with a caption at the bottom of each
//! frame. A renderer draws on the frame of an exported video, over the terminal.

use nle_plugin_guest::{
    Frame, Grid, OptionEntry, OptionValue, Rect, RenderContext, Renderer, Rgba, TerminalState,
    TextStyle,
};

/// The height of the bar, as a multiple of the height of a cell.
const BAR_CELLS: f64 = 1.5;

struct CaptionBar;

impl Renderer for CaptionBar {
    fn render(
        _state: TerminalState,
        frame: &Frame,
        context: RenderContext,
        options: Vec<OptionEntry>,
    ) -> Result<(), String> {
        let (text, opacity) = settings(&options)?;
        let bar = Bar::new(frame.width(), frame.height(), &context.grid);
        frame.fill_rect(
            bar.area,
            Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: alpha(opacity),
            },
        );
        let style = TextStyle {
            size: context.grid.text_size,
            color: Rgba {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
            bold: true,
        };
        let (x, y) = bar.text;
        frame.draw_text(x, y, text, style)
    }
}

nle_plugin_guest::export_renderer!(CaptionBar);

/// The options `text` and `opacity`.
fn settings(options: &[OptionEntry]) -> Result<(&str, f64), String> {
    let value = |key| {
        let option = options.iter().find(|option| option.key == key);
        option.map(|option| &option.value)
    };
    match (value("text"), value("opacity")) {
        (Some(OptionValue::Text(text)), Some(OptionValue::Number(opacity))) => Ok((text, *opacity)),
        _ => Err("the options `text` and `opacity` are not a text and a number".to_owned()),
    }
}

/// Where the bar and its caption go in a frame.
#[derive(Debug, PartialEq)]
struct Bar {
    area: Rect,
    /// The top-left corner of the caption.
    text: (i32, i32),
}

impl Bar {
    /// A bar of the full width at the bottom of a frame of `width` and `height`
    /// pixels. The caption starts below the first column of the terminal, and it
    /// is in the middle of the height of the bar.
    fn new(width: u32, height: u32, grid: &Grid) -> Self {
        let bar_height = (grid.cell_height * BAR_CELLS).round();
        let top = f64::from(height) - bar_height;
        Self {
            area: Rect {
                x: 0,
                y: pixel(top),
                width,
                height: pixel(bar_height).unsigned_abs(),
            },
            text: (
                pixel(grid.left),
                pixel(top + (bar_height - grid.text_size) / 2.0),
            ),
        }
    }
}

/// The alpha of a color with `opacity` from 0 to 1.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the manifest keeps the opacity from 0 to 1, and the float cast saturates"
)]
fn alpha(opacity: f64) -> u8 {
    (opacity * f64::from(u8::MAX)).round() as u8
}

/// Rounds a place to a whole pixel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the float cast saturates, and a place that is too far is outside the frame"
)]
fn pixel(place: f64) -> i32 {
    place.round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid of a frame with the natural size.
    const GRID: Grid = Grid {
        left: 80.0,
        top: 80.0,
        cell_width: 23.0,
        cell_height: 53.0,
        text_size: 48.0,
    };

    #[test]
    fn the_bar_ends_at_the_bottom_of_the_frame() {
        let bar = Bar::new(2160, 1592, &GRID);
        let area = Rect {
            x: 0,
            y: 1512,
            width: 2160,
            height: 80,
        };
        assert_eq!(
            bar,
            Bar {
                area,
                text: (80, 1528)
            }
        );
    }

    /// The bar is higher than the frame, thus a part of it is outside. The editor
    /// does not draw that part.
    #[test]
    fn a_frame_that_is_lower_than_the_bar_moves_the_top_out_of_the_frame() {
        let bar = Bar::new(10, 50, &GRID);
        assert_eq!((bar.area.y, bar.area.height), (-30, 80));
    }

    #[test]
    fn the_opacity_gives_the_alpha_of_the_bar() {
        assert_eq!([0.0, 0.6, 1.0].map(alpha), [0, 153, 255]);
    }

    #[test]
    fn an_option_of_a_different_type_is_an_error() {
        let option = |key: &str, value| OptionEntry {
            key: key.to_owned(),
            value,
        };
        let text = option("text", OptionValue::Text("日本語".to_owned()));
        let opacity = option("opacity", OptionValue::Number(0.5));
        let options = [text.clone(), opacity.clone()];
        assert_eq!(settings(&options), Ok(("日本語", 0.5)));
        for options in [vec![], vec![text], vec![opacity]] {
            assert!(settings(&options).is_err(), "{options:?}");
        }
    }
}
