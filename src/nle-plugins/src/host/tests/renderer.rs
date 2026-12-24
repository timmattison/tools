//! The tests of a renderer plugin. Each one draws on the frame of a real export
//! with a fake `ffmpeg`.

use std::path::PathBuf;

use gitscratch::testing::executable::write_executable;
use termvideo::{Area, Canvas, Event as Output, EventType, Settings, Source};

use super::*;
use crate::abi::{CellStyle, Grid, RenderContext, TerminalState};
use crate::{PreparedRenderer, RendererPlugin};

/// The text that the terminal of the frame shows: two columns and one row.
const SCREEN: &str = "\x1b[1;4ma\x1b[0;38;2;7;8;9m日";

/// A renderer plugin whose function has the body `body`, and then answers no
/// error. The parameter `$parameters` is the address of the parameters of
/// `render`:
///
/// | Offset | Value |
/// | --- | --- |
/// | 0 | `columns` and `rows` |
/// | 8 | the address and the number of the cells |
/// | 16 | the cursor |
/// | 28 | the handle of the frame |
/// | 32 | the time |
/// | 40 | `left`, `top`, `cell-width`, `cell-height`, and `text-size` |
/// | 80 | the address and the number of the input events |
/// | 88 | the address and the number of the options |
fn renderer(body: &str) -> Fixture {
    let module = format!(
        r#"(module
            (import "nle:plugin/canvas@{API_VERSION}" "[method]frame.fill-rect"
                (func $fill (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
            (import "nle:plugin/canvas@{API_VERSION}" "[method]frame.read-pixels"
                (func $read (param i32 i32 i32 i32 i32 i32)))
            (import "nle:plugin/canvas@{API_VERSION}" "[resource-drop]frame"
                (func $drop (param i32)))
            (memory (export "memory") 1)
            (global $next (mut i32) (i32.const 1024))
            (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
                (local $place i32)
                (local.set $place
                    (i32.and (i32.add (global.get $next) (i32.const 7)) (i32.const -8)))
                (global.set $next (i32.add (local.get $place) (local.get 3)))
                (local.get $place))
            (func $number (param $address i32) (result i32)
                (i32.trunc_f64_s (f64.load (local.get $address))))
            (func (export "nle:plugin/renderer@{API_VERSION}#render")
                (param $parameters i32) (result i32)
                {body}
                (call $drop (i32.load offset=28 (local.get $parameters)))
                i32.const 0))"#
    );
    let component = component(&WIT.concat(), "renderer-plugin", &module);
    Fixture::new("renderer", &component)
}

/// The renderer in `fixture`.
fn loaded_renderer(fixture: &Fixture, limits: Limits) -> RendererPlugin {
    match fixture.load(limits) {
        Ok(Plugin::Renderer(renderer)) => renderer,
        Ok(_) => panic!("the plugin has another type"),
        Err(error) => panic!("the plugin does not load: {error}"),
    }
}

/// Gives `draw` the one frame of an export of [`SCREEN`], and gives the result.
fn on_a_frame<T>(
    draw: impl FnOnce(Canvas, TerminalState, Grid) -> Result<(Canvas, T), CallError>,
) -> Result<T, CallError> {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let ffmpeg = folder.path().join("ffmpeg");
    write_executable(&ffmpeg, "#!/bin/sh\nexec cat > /dev/null\n").expect("the fake ffmpeg");
    let package = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs the tests");
    let fonts = PathBuf::from(package).join("../termvideo/tests/fixtures/fonts");
    let events = [Output {
        time: 0.0,
        event_type: EventType::Output,
        data: SCREEN.to_owned(),
    }];
    let source = Source {
        columns: 3,
        rows: 1,
        duration: 1.0,
        events: &events,
        chapters: &[],
        annotations: &[],
    };
    let settings = Settings {
        output: &folder.path().join("out.mp4"),
        fps: 1,
        resolution: None,
        theme: termstate::TerminalTheme::dracula(),
        optimize_web: false,
        font: Some(&fonts.join("SourceCodePro-Regular.ttf")),
        ffmpeg: &ffmpeg,
    };
    let mut draw = Some(draw);
    let mut result = None;
    let export = termvideo::export_video(
        &source,
        &settings,
        &mut |_| {},
        Some(&mut |frame| {
            let draw = draw.take().expect("the export has one frame");
            let drawn = draw(frame.canvas, frame.terminal.into(), frame.grid.into());
            let (canvas, value) = drawn.map_err(anyhow::Error::new)?;
            result = Some(value);
            Ok(canvas)
        }),
    );
    match export {
        Ok(_) => Ok(result.expect("the hook gave a result")),
        Err(error) => Err(error.downcast().expect("the error is of the plugin")),
    }
}

/// The renderer with no options.
fn prepared(plugin: &RendererPlugin) -> PreparedRenderer {
    plugin
        .prepare(&Map::new())
        .expect("the manifest has no options")
}

/// The context of the frame at 2.5 s with one input event.
fn context(grid: Grid) -> RenderContext {
    RenderContext {
        time: 2.5,
        grid,
        recent_input: vec![Event {
            time: 2.0,
            kind: EventKind::Input,
            data: "🎉".to_owned(),
        }],
    }
}

/// The error of a renderer with the body `body` on one frame.
fn render_error(body: &str, limits: Limits) -> CallError {
    let plugin = loaded_renderer(&renderer(body), limits);
    on_a_frame(|canvas, state, grid| {
        let canvas = prepared(&plugin).render(canvas, &state, &context(grid))?;
        Ok((canvas, ()))
    })
    .expect_err("the call fails")
}

#[test]
fn the_state_of_a_frame_is_the_screen_of_its_terminal() {
    let state = on_a_frame(|canvas, state, _| Ok((canvas, state))).expect("no call fails");
    assert_eq!((state.columns, state.rows), (3, 1));
    let characters: String = state.cells.iter().map(|cell| cell.ch).collect();
    assert_eq!(characters, "a日\0");
    let styles: Vec<CellStyle> = state.cells.iter().map(|cell| cell.style).collect();
    let none = CellStyle::empty();
    assert_eq!(styles, [CellStyle::BOLD | CellStyle::UNDERLINE, none, none]);
    let color = &state.cells.get(1).expect("three cells").fg;
    assert_eq!((color.r, color.g, color.b), (7, 8, 9));
    // The text ends at the last column, and the cursor waits there.
    assert_eq!(state.cursor, Some((2, 0)));
}

#[test]
fn a_state_has_no_cursor_when_the_program_hides_it() {
    let mut terminal = termstate::TerminalState::new(2, 2, termstate::TerminalTheme::dracula());
    let cursor = |terminal: &termstate::TerminalState| TerminalState::from(terminal).cursor;
    terminal.process_output("a\r\n").expect("the output");
    assert_eq!(cursor(&terminal), Some((0, 1)));
    terminal.process_output("\x1b[?25l").expect("the output");
    assert_eq!(cursor(&terminal), None);
}

/// The renderer fills the area of the first cell. Each channel of its color comes
/// from a different parameter.
#[test]
fn a_renderer_gets_the_frame_and_its_context_and_draws() {
    let plugin = loaded_renderer(
        &renderer(
            "(local $cells i32)
            (local.set $cells (i32.load offset=8 (local.get $parameters)))
            (call $fill
                (i32.load offset=28 (local.get $parameters))
                (call $number (i32.add (local.get $parameters) (i32.const 40)))
                (call $number (i32.add (local.get $parameters) (i32.const 48)))
                (call $number (i32.add (local.get $parameters) (i32.const 56)))
                (call $number (i32.add (local.get $parameters) (i32.const 64)))
                (i32.load (local.get $cells))
                (i32.load offset=84 (local.get $parameters))
                (i32.trunc_f64_s
                    (f64.mul (f64.load offset=32 (local.get $parameters)) (f64.const 10)))
                (i32.const 255))",
        ),
        LIMITS,
    );
    let area = |x, width| Area {
        x,
        y: 80,
        width,
        height: 53,
    };

    let (cell, rest) = on_a_frame(|canvas, state, grid| {
        let next = canvas.read_pixels(area(103, 200), usize::MAX);
        let canvas = prepared(&plugin).render(canvas, &state, &context(grid))?;
        let cell = canvas.read_pixels(area(80, 23), usize::MAX);
        let rest = canvas.read_pixels(area(103, 200), usize::MAX) == next;
        Ok((canvas, (cell.expect("the limit is large"), rest)))
    })
    .expect("the plugin draws");

    assert!(cell
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [b'a', 1, 25, 255]));
    assert!(rest, "a different pixel changed");
}

/// The host makes the bytes of the answer, thus it must make sure of the limit
/// before it takes the memory.
#[test]
fn a_read_of_an_area_past_the_memory_limit_fails_the_call() {
    for (size, asked) in [(1000, 4_000_000), (-1, usize::MAX)] {
        let error = render_error(
            &format!(
                "(call $read (i32.load offset=28 (local.get $parameters))
                    (i32.const 0) (i32.const 0) (i32.const {size}) (i32.const {size})
                    (i32.const 512))"
            ),
            LIMITS,
        );
        let CallError::Call { failure, .. } = error else {
            panic!("the error has another form: {error}");
        };
        assert!(
            matches!(failure, CallFailure::Memory { asked: bytes, limit }
                if bytes == asked && limit == LIMITS.memory_bytes),
            "{failure}"
        );
    }
}

/// The step of a renderer names no range, because a renderer has none.
#[test]
fn a_failed_call_of_a_renderer_names_the_plugin_and_no_range() {
    let error = render_error("(loop $loop (br $loop)) unreachable", LIMITS).to_string();
    assert!(
        error.starts_with("the plugin `fixture` 1.2.3 used all of the"),
        "{error}"
    );
    assert!(
        error.contains("or the frame is too large for it. Increase this limit"),
        "{error}"
    );
}

#[test]
fn a_renderer_with_options_that_break_a_rule_does_not_get_a_frame() {
    let plugin = loaded_renderer(&renderer(""), LIMITS);
    let options = serde_json::json!({"日本": 1});
    let error = plugin
        .prepare(options.as_object().expect("an object"))
        .err()
        .expect("the manifest declares no option")
        .to_string();
    assert!(
        error.contains("the option `日本` of the plugin `fixture`"),
        "{error}"
    );
}
