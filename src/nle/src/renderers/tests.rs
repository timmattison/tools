use std::sync::Mutex;

use termvideo::{Area, Color};

use super::*;
use crate::types::EventType;

fn input(time: f64) -> Event {
    Event {
        time,
        event_type: EventType::Input,
        data: format!("日{time}"),
    }
}

fn applied(kind: &str) -> AppliedRenderer {
    AppliedRenderer {
        kind: FilterKind::new(kind),
        options: FilterOptions::new(),
    }
}

/// The text of the render error of `result`.
fn render_error<T>(result: Result<T, NleError>) -> String {
    match result {
        Err(NleError::RenderError(text)) => text,
        Err(error) => panic!("expected a RenderError, got {error:?}"),
        Ok(_) => panic!("expected a RenderError"),
    }
}

/// The start of the lookback is outside it, and the time of the frame is inside.
#[test]
fn the_recent_input_ends_at_the_time_of_the_frame() {
    let events = [0.0, 0.5, 1.0, 1.0, 2.0].map(input);
    let times = |time, seconds| {
        let recent = recent_input(&events, time, seconds).iter();
        recent.map(|event| event.time).collect::<Vec<_>>()
    };
    assert_eq!(times(1.0, 0.5), [1.0, 1.0]);
    assert_eq!(times(1.0, 0.6), [0.5, 1.0, 1.0]);
    assert_eq!(times(1.5, 10.0), [0.0, 0.5, 1.0, 1.0]);
    assert_eq!(times(9.0, 1.0), [0.0; 0]);
    assert_eq!(times(1.0, 0.0), [0.0; 0]);
    assert_eq!(recent_input(&[], 1.0, 1.0), []);
}

#[test]
fn a_renderer_whose_plugin_is_not_loaded_gives_the_name_and_the_next_step() {
    let mut registry = RendererRegistry::new();
    registry.register(
        FilterKind::new("plugin:a"),
        Arc::new(|_: &FilterOptions| Ok(Box::new(|canvas, _: &FrameView<'_>| Ok(canvas)))),
    );
    for (kind, reason) in [
        (
            "plugin:caption-bar",
            "no renderer plugin `caption-bar` is loaded. Put its folder into the plugins \
             directory and start the editor again, or remove the renderer.",
        ),
        (
            "caption-bar",
            "the kind `caption-bar` names no plugin, because it has no prefix `plugin:`. Remove \
             the renderer. If its plugin is loaded, add it again.",
        ),
    ] {
        let prepared = registry.prepare(&[applied("plugin:a"), applied(kind)]);
        assert_eq!(render_error(prepared), reason);
    }
}

#[test]
fn a_renderer_that_refuses_its_options_gives_its_kind_and_its_reason() {
    let mut registry = RendererRegistry::new();
    registry.register(
        FilterKind::new("plugin:a"),
        Arc::new(|options: &FilterOptions| Err(format!("it refused {options:?}. Do this."))),
    );
    let options = FilterOptions::new().with("text", "日本語");
    let reason = format!("renderer \"plugin:a\" failed: it refused {options:?}. Do this.");

    let prepared = registry.prepare(&[AppliedRenderer {
        kind: FilterKind::new("plugin:a"),
        options,
    }]);

    assert_eq!(render_error(prepared), reason);
}

/// The tests of the draw. They take the frames of a video export, because only
/// the export makes a canvas.
#[cfg(unix)]
mod draw {
    use super::*;
    use crate::export::video::tests::{frames_with, pixel};

    /// The place that each renderer of [`painter`] fills.
    const PLACE: Area = Area {
        x: 0,
        y: 0,
        width: 2,
        height: 2,
    };

    /// A renderer that fills [`PLACE`] with the gray of the option `level`.
    fn painter() -> Arc<RendererFn> {
        Arc::new(|options: &FilterOptions| {
            let level = options.get("level").and_then(serde_json::Value::as_u64);
            let level = level.and_then(|level| u8::try_from(level).ok());
            let level = level.expect("the test sets a level from 0 to 255");
            Ok(Box::new(move |mut canvas: Canvas, _: &FrameView<'_>| {
                let color = Color {
                    red: level,
                    green: level,
                    blue: level,
                    alpha: u8::MAX,
                };
                canvas.fill(PLACE, color);
                Ok(canvas)
            }))
        })
    }

    fn painted(level: u8) -> AppliedRenderer {
        AppliedRenderer {
            kind: FilterKind::new("painter"),
            options: FilterOptions::new().with("level", level),
        }
    }

    #[test]
    fn a_later_renderer_draws_over_an_earlier_one() {
        let mut registry = RendererRegistry::new();
        registry.register(FilterKind::new("painter"), painter());
        for (levels, top) in [([10, 20], 20), ([20, 10], 10)] {
            let renderers = registry.prepare(&levels.map(painted)).unwrap();
            let frames = frames_with(renderers).unwrap();
            assert_eq!(frames.len(), 4);
            for frame in &frames {
                assert_eq!(pixel(frame, 1, 1), [top; 3], "{levels:?}");
            }
        }
    }

    /// What a renderer got for one frame: the time, the characters of the screen,
    /// the left edge of the grid, and the count of the input events.
    type Seen = (f64, String, f64, usize);

    #[test]
    fn a_renderer_gets_its_options_one_time_and_then_each_frame() {
        let prepared = Arc::new(Mutex::new(0));
        let seen = Arc::new(Mutex::new(Vec::<Seen>::new()));
        let (count, views) = (Arc::clone(&prepared), Arc::clone(&seen));
        let mut registry = RendererRegistry::new();
        registry.register(
            FilterKind::new("a"),
            Arc::new(move |_: &FilterOptions| {
                *count.lock().unwrap() += 1;
                let views = Arc::clone(&views);
                Ok(Box::new(move |canvas, view: &FrameView<'_>| {
                    views.lock().unwrap().push((
                        view.time,
                        view.screen.cells.iter().map(|cell| cell.ch).collect(),
                        view.grid.left,
                        view.input.len(),
                    ));
                    Ok(canvas)
                }))
            }),
        );

        let frames = frames_with(registry.prepare(&[applied("a")]).unwrap()).unwrap();

        assert_eq!(*prepared.lock().unwrap(), 1);
        let view = |time, screen: &str| (time, screen.to_owned(), 80.0, 1);
        assert_eq!(
            *seen.lock().unwrap(),
            [
                view(0.0, "a "),
                view(0.25, "a "),
                view(0.5, "ab"),
                view(0.75, "ab"),
            ]
        );
        let plain = frames_with(PreparedRenderers::default()).unwrap();
        assert!(
            frames == plain,
            "a renderer that draws nothing changes nothing"
        );
    }

    #[test]
    fn a_failed_renderer_stops_the_export_with_its_kind_and_the_time() {
        let mut registry = RendererRegistry::new();
        registry.register(
            FilterKind::new("plugin:a"),
            Arc::new(|_: &FilterOptions| {
                Ok(Box::new(|canvas, view: &FrameView<'_>| {
                    if view.time < 0.5 {
                        Ok(canvas)
                    } else {
                        Err("it failed. Do this.".to_owned())
                    }
                }))
            }),
        );

        let result = frames_with(registry.prepare(&[applied("plugin:a")]).unwrap());

        assert_eq!(
            render_error(result),
            "renderer \"plugin:a\" failed on the frame at 0.50 s: it failed. Do this."
        );
    }
}
