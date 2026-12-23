//! A plugin that tries to leave the sandbox. The option `probe` tells what it
//! does. `src/nle/src/plugins/tests.rs` runs each probe.
//!
//! The component is a span filter and an analyzer. Its manifest gives the type
//! `span-filter`, and a test of an analyzer installs it with the type `analyzer`.
//!
//! This crate is not an example. The crates `nle-example-*` are.

use std::fmt::Display;
use std::fs::File;
use std::hint::black_box;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use guest::{
    log, Analysis, Analyzer, Event, EventKind, Mark, Metric, OptionEntry, OptionValue, Span,
    SpanContext, SpanFilter,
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
    /// The probe `echo` gives one marker for each event, with its time and its
    /// text, and one metric with the argument as its unit.
    fn analyze(events: Vec<Event>, options: Vec<OptionEntry>) -> Result<Analysis, String> {
        let argument = text(&options, "argument")?;
        let probe = text(&options, "probe")?;
        failing_probe(probe, argument)?;
        if probe != "echo" {
            return Err(format!("no probe of an analyzer has the name `{probe}`"));
        }
        let markers: Vec<Mark> = events
            .into_iter()
            .map(|Event { time, data, .. }| Mark { time, label: data })
            .collect();
        let count = u32::try_from(markers.len()).map_err(|error| error.to_string())?;
        Ok(Analysis {
            markers,
            metrics: vec![Metric {
                name: "events".to_owned(),
                value: f64::from(count),
                unit: Some(argument.to_owned()),
            }],
        })
    }
}

guest::export_analyzer!(Conformance);

/// Runs the probe `name` when it is one of those that give no answer, for the
/// filter and for the analyzer. It returns for each other name.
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
