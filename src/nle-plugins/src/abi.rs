//! The types of the WIT package `nle:plugin` on the side of the host.
//!
//! `wasmtime` generates them from the files in `wit/`. The worlds share one set
//! of the types of the interfaces `types` and `log`. The resource `frame` of the
//! interface `canvas` is the canvas of the video export.

pub(crate) mod filter {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "filter-plugin",
        additional_derives: [PartialEq],
    });
}

pub(crate) mod in_place_filter {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "in-place-filter-plugin",
        additional_derives: [PartialEq],
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
        },
    });
}

pub(crate) mod span_filter {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "span-filter-plugin",
        additional_derives: [PartialEq],
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
        },
    });
}

pub(crate) mod analyzer {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "analyzer-plugin",
        additional_derives: [PartialEq],
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
        },
    });
}

pub(crate) mod renderer {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "renderer-plugin",
        additional_derives: [PartialEq],
        // A function of the canvas can fail the call, for example when it passes
        // the memory limit.
        imports: { default: trappable },
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
            "nle:plugin/canvas.frame": termvideo::Canvas,
        },
    });
}

pub(crate) use filter::nle::plugin::{log, types};
pub(crate) use renderer::nle::plugin::canvas;

pub use analyzer::exports::nle::plugin::analyzer::{Analysis, Metric};
pub use in_place_filter::exports::nle::plugin::in_place_filter::RegionView;
pub use renderer::exports::nle::plugin::renderer::{
    Cell, CellStyle, Grid, RenderContext, Rgb, TerminalState,
};
pub use span_filter::exports::nle::plugin::span_filter::{Span, SpanContext, TerminalSize};
pub use types::{Event, EventKind, Knot, Mark};

impl From<crate::OptionEntry> for types::OptionEntry {
    fn from(entry: crate::OptionEntry) -> Self {
        Self {
            key: entry.key.as_str().to_owned(),
            value: match entry.value {
                crate::OptionValue::Number(value) => types::OptionValue::Number(value),
                crate::OptionValue::Integer(value) => types::OptionValue::Integer(value),
                crate::OptionValue::Boolean(value) => types::OptionValue::Boolean(value),
                crate::OptionValue::Text(value) => types::OptionValue::Text(value),
                crate::OptionValue::Choice(value) => types::OptionValue::Choice(value),
            },
        }
    }
}

impl From<&termstate::TerminalState> for TerminalState {
    fn from(terminal: &termstate::TerminalState) -> Self {
        let rgb = |(r, g, b)| Rgb { r, g, b };
        let grid = terminal.get_grid();
        let cells = grid.iter().flatten().map(|cell| {
            let (fg, bg) = terminal.resolve_cell_colors(cell);
            let styles = [
                (cell.bold, CellStyle::BOLD),
                (cell.italic, CellStyle::ITALIC),
                (cell.underline, CellStyle::UNDERLINE),
            ];
            Cell {
                ch: cell.ch,
                fg: rgb(fg),
                bg: rgb(bg),
                style: styles
                    .into_iter()
                    .filter(|(is_on, _)| *is_on)
                    .fold(CellStyle::empty(), |all, (_, style)| all | style),
            }
        });
        let (column, row) = terminal.get_cursor_position();
        Self {
            columns: count(grid.first().map_or(0, Vec::len)),
            rows: count(grid.len()),
            cells: cells.collect(),
            cursor: terminal
                .is_cursor_visible()
                .then(|| (count(column), count(row))),
        }
    }
}

/// A number of columns or of rows for a plugin. A recording holds each one in 16
/// bits, thus the number always fits.
fn count(cells: usize) -> u32 {
    u32::try_from(cells).unwrap_or(u32::MAX)
}

impl From<termvideo::Grid> for Grid {
    fn from(grid: termvideo::Grid) -> Self {
        Self {
            left: grid.left,
            top: grid.top,
            cell_width: grid.cell_width,
            cell_height: grid.cell_height,
            text_size: grid.text_size,
        }
    }
}
