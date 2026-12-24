//! A plugin that tries to leave the sandbox. The option `probe` tells what it
//! does. `src/nle/src/plugins/tests.rs` runs each probe.
//!
//! The component is a span filter, an analyzer, and a renderer. Its manifest gives
//! the type `span-filter`, and a test of a different type installs it with that
//! type.
//!
//! This crate is not an example. The crates `nle-example-*` are.

use std::fmt::Display;
use std::fs::File;
use std::hint::black_box;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use guest::{
    log, Analysis, Analyzer, Event, EventKind, Frame, Mark, Metric, OptionEntry, OptionValue, Rect,
    RenderContext, Renderer, Rgba, Span, SpanContext, SpanFilter, TerminalState, TextStyle,
};
use wasip2::clocks::monotonic_clock;
use wasip2::random::{insecure, insecure_seed, random};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MIB: usize = 1024 * 1024;

struct Conformance;

impl SpanFilter for Conformance {
    fn apply(
        region: Span,
        context: SpanContext,
        options: Vec<OptionEntry>,
    ) -> Result<Span, String> {
        let argument = text(&options, "argument")?;
        let probe = text(&options, "probe")?;
        failing_probe(probe, argument)?;
        let lines = match probe {
            "echo" => return Ok(region),
            "write" => {
                write_past_the_bound();
                return Ok(region);
            }
            "before" => {
                return Ok(Span {
                    events: context.before,
                    ..region
                })
            }
            "after" => {
                return Ok(Span {
                    events: context.after,
                    ..region
                })
            }
            "context" => vec![
                format!("width {}", context.size.width),
                format!("height {}", context.size.height),
                format!("screen rewritten {}", context.screen_rewritten),
            ],
            "surroundings" => surroundings(),
            "file" => vec![
                outcome(File::open(argument)),
                outcome(File::create(argument)),
            ],
            "network" => vec![
                outcome(TcpStream::connect(argument)),
                outcome(UdpSocket::bind("127.0.0.1:0")),
                outcome("localhost:80".to_socket_addrs()),
            ],
            "sleep" => {
                std::thread::sleep(HOUR);
                vec!["slept".to_owned()]
            }
            "wait" => {
                let hour = u64::try_from(HOUR.as_nanos()).map_err(|error| error.to_string())?;
                monotonic_clock::subscribe_instant(monotonic_clock::now() + hour).block();
                vec!["waited".to_owned()]
            }
            "nan" => vec![format!(
                "{:x}",
                (black_box(0.0) / black_box(0.0_f64)).to_bits()
            )],
            probe => return Err(format!("no probe has the name `{probe}`")),
        };
        let events = lines
            .into_iter()
            .map(|data| Event {
                time: 0.0,
                kind: EventKind::Output,
                data,
            })
            .collect();
        Ok(Span { events, ..region })
    }
}

guest::export_span_filter!(Conformance);

impl Analyzer for Conformance {
    /// The probe `echo` gives one mark for each event, with its time and its
    /// text, and one metric with the argument as its unit.
    fn analyze(events: Vec<Event>, options: Vec<OptionEntry>) -> Result<Analysis, String> {
        let argument = text(&options, "argument")?;
        let probe = text(&options, "probe")?;
        failing_probe(probe, argument)?;
        if probe != "echo" {
            return Err(format!("no probe of an analyzer has the name `{probe}`"));
        }
        let marks: Vec<Mark> = events
            .into_iter()
            .map(|Event { time, data, .. }| Mark { time, label: data })
            .collect();
        let count = u32::try_from(marks.len()).map_err(|error| error.to_string())?;
        Ok(Analysis {
            marks,
            metrics: vec![Metric {
                name: "events".to_owned(),
                value: f64::from(count),
                unit: Some(argument.to_owned()),
            }],
        })
    }
}

guest::export_analyzer!(Conformance);

/// The color of each draw of a renderer probe.
const RED: Rgba = Rgba {
    r: 255,
    g: 0,
    b: 0,
    a: 255,
};

impl Renderer for Conformance {
    /// - `echo` draws nothing, and it writes the screen, the time, and the recent
    ///   input to the log.
    /// - `outside` draws at each side of the frame and far from it, and no place
    ///   is in the frame.
    /// - `edges` fills a box of 10 by 10 pixels around each corner of the frame.
    /// - `refused` makes each draw that the host refuses, and it answers the errors
    ///   of the host.
    fn render(
        state: TerminalState,
        frame: &Frame,
        context: RenderContext,
        options: Vec<OptionEntry>,
    ) -> Result<(), String> {
        let argument = text(&options, "argument")?;
        let probe = text(&options, "probe")?;
        failing_probe(probe, argument)?;
        match probe {
            "echo" => {
                log_frame(&state, &context);
                Ok(())
            }
            "outside" => draw_outside(frame),
            "edges" => {
                let (right, bottom) = far_corner(frame)?;
                for (x, y) in [(0, 0), (right, 0), (0, bottom), (right, bottom)] {
                    frame.fill_rect(square(x - 5, y - 5, 10), RED);
                }
                Ok(())
            }
            "refused" => {
                let style = |size| TextStyle {
                    size,
                    color: RED,
                    bold: false,
                };
                let answers = [
                    frame.write_pixels(square(0, 0, 2), &[255; 15]),
                    frame.draw_text(0, 0, "x", style(f64::NAN)),
                    frame.draw_text(0, 0, &"x".repeat(1_001), style(12.0)),
                ];
                Err(answers.map(outcome).join("\n"))
            }
            probe => Err(format!("no probe of a renderer has the name `{probe}`")),
        }
    }
}

guest::export_renderer!(Conformance);

/// A box with sides of `side` pixels.
fn square(x: i32, y: i32, side: u32) -> Rect {
    Rect {
        x,
        y,
        width: side,
        height: side,
    }
}

/// The first column to the right of the frame and the first row below it.
fn far_corner(frame: &Frame) -> Result<(i32, i32), String> {
    let place = |length: u32| i32::try_from(length).map_err(|error| error.to_string());
    Ok((place(frame.width())?, place(frame.height())?))
}

/// Draws with each function at each side of the frame and far from it. Then it
/// reads each place again. A pixel outside the frame does not exist, thus each
/// byte is 0.
fn draw_outside(frame: &Frame) -> Result<(), String> {
    const SIDE: u32 = 60;
    let (right, bottom) = far_corner(frame)?;
    let before = -60;
    let far = [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (i32::MAX, 0),
        (0, i32::MIN),
    ];
    let near = [(before, 0), (0, before), (right, 0), (0, bottom)];
    let style = TextStyle {
        size: f64::from(SIDE),
        color: RED,
        bold: true,
    };
    let pixels = [255, 0, 0, 255].repeat(60 * 60);
    for (x, y) in near.into_iter().chain(far) {
        let area = square(x, y, SIDE);
        frame.fill_rect(area, RED);
        frame.write_pixels(area, &pixels)?;
        if frame.read_pixels(area).iter().any(|byte| *byte != 0) {
            return Err(format!(
                "({x}, {y}) is outside the frame, and it has a pixel"
            ));
        }
    }
    // A line of text starts at its left edge, thus it is outside the frame when
    // it ends before the frame, or when it starts after the frame.
    for (x, y) in [(-600, 0), (0, -600), (right, 0), (0, bottom)]
        .into_iter()
        .chain(far)
    {
        frame.draw_text(x, y, "日本M", style)?;
    }
    Ok(())
}

/// Writes one line for each part of what the renderer gets.
fn log_frame(state: &TerminalState, context: &RenderContext) {
    let characters: String = state.cells.iter().map(|cell| cell.ch).collect();
    let input: Vec<String> = context
        .recent_input
        .iter()
        .map(|Event { time, kind, data }| format!("{time} {kind:?} {data}"))
        .collect();
    let line = format!(
        "{} s, {} x {}, {characters:?}, cursor {:?}, left {}, input {input:?}",
        context.time, state.columns, state.rows, state.cursor, context.grid.left
    );
    log::write(log::Level::Info, &line);
}

/// Runs the probe `name` when it is one of those that give no answer, for each
/// type of plugin. It returns for each other name.
fn failing_probe(name: &str, argument: &str) -> Result<(), String> {
    match name {
        "error" => Err(argument.to_owned()),
        "trap" => panic!("the probe panics"),
        "exit" => std::process::exit(3),
        "loop" => loop {
            black_box(());
        },
        "memory" => {
            let mut blocks = Vec::new();
            loop {
                blocks.push(vec![1_u8; MIB]);
                black_box(&blocks);
            }
        }
        // The time goes into the function of the host, which uses no fuel.
        "host-time" => loop {
            black_box(random::get_random_bytes(64 * 1024 * 1024));
        },
        _ => Ok(()),
    }
}

/// The value of the text option `key`.
fn text<'a>(options: &'a [OptionEntry], key: &str) -> Result<&'a str, String> {
    match options.iter().find(|option| option.key == key) {
        Some(OptionEntry {
            value: OptionValue::Text(value),
            ..
        }) => Ok(value),
        _ => Err(format!("the option `{key}` is not a text")),
    }
}

/// `done`, or the error.
fn outcome<T, E: Display>(result: Result<T, E>) -> String {
    match result {
        Ok(_) => "done".to_owned(),
        Err(error) => format!("error: {error}"),
    }
}

/// What the plugin sees of the machine: the arguments, the environment, the
/// standard input, the clocks, and the random numbers.
fn surroundings() -> Vec<String> {
    let mut input = Vec::new();
    let read = std::io::stdin().read_to_end(&mut input);
    let wall = SystemTime::now().duration_since(UNIX_EPOCH);
    let start = Instant::now();
    vec![
        format!("arguments {}", std::env::args().count()),
        format!("variables {}", std::env::vars().count()),
        format!("input {} {}", outcome(read), input.len()),
        format!("wall {wall:?}"),
        format!("monotonic {}", monotonic_clock::now()),
        format!("elapsed {:?}", start.elapsed()),
        format!("random {:x}", random::get_random_u64()),
        format!("insecure random {:x}", insecure::get_insecure_random_u64()),
        format!("insecure seed {:x?}", insecure_seed::insecure_seed()),
    ]
}

/// Writes 1 MiB to each of the three places that the log of the plugin holds.
fn write_past_the_bound() {
    let row = "x".repeat(1023);
    for _ in 0..1024 {
        println!("{row}");
        eprintln!("{row}");
        log::write(log::Level::Info, &row);
    }
    // The buffer of the standard output is empty before the answer.
    std::io::stdout().flush().expect("the flush has no error");
}
