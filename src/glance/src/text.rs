//! The words of the menu and the line of the `--sample` flag.
//!
//! These functions are pure. They turn a sample into text, so a test can read
//! each line without AppKit.

use crate::cpu::CpuShare;
use crate::host::HostName;
use crate::load::Load;
use crate::pressure::{Level, Pressure};
use crate::sample::Sample;
use serde_json::{json, Map, Value};
use std::fmt;
use std::num::NonZeroU32;

/// The start of the first menu line after a failed read in local mode.
const READ_ERROR_LOCAL_PREFIX: &str = "Cannot read the kernel: ";
/// The start of the first menu line after a failed read in remote mode.
const READ_ERROR_REMOTE_PREFIX: &str = "Cannot read ";
/// The start of the host line.
const HOST_LINE_PREFIX: &str = "Host: ";
/// The word that names the SSH connection in the host line.
const SSH_WORD: &str = "ssh";
/// The key of the short host name in the JSON line.
const KEY_HOST: &str = "host";
/// The key of the reason in the JSON line of a failed read.
const KEY_ERROR: &str = "error";
/// The key of the user share in the JSON line.
const KEY_USER: &str = "user";
/// The key of the system share in the JSON line.
const KEY_SYSTEM: &str = "system";
/// The key of the idle share in the JSON line.
const KEY_IDLE: &str = "idle";
/// The key of the level name in the JSON line.
const KEY_LEVEL: &str = "pressure_level";
/// The key of the raw level in the JSON line.
const KEY_LEVEL_RAW: &str = "pressure_level_raw";
/// The key of the percentage in use in the JSON line.
const KEY_PERCENT: &str = "pressure_percent";
/// The key of the 1-minute load average in the JSON line.
const KEY_LOAD: &str = "load_1m";
/// The key of the number of cores in the JSON line.
const KEY_CORES: &str = "cores";

/// The largest percentage.
const PERCENT_MAX: f64 = 100.0;

/// The title of the menu item that quits the tool.
pub const QUIT_TITLE: &str = "Quit glance";

/// The first menu line before the first sample arrives.
pub const WAITING_LINE: &str = "Waiting for the first sample";

/// The number of lines that a sample fills in the menu.
const SAMPLE_LINES: usize = 4;

/// The number of info lines in the menu.
pub const MENU_LINES: usize = SAMPLE_LINES + 1;

/// The four info lines of the menu that a sample fills.
#[must_use]
pub fn menu_lines(sample: &Sample) -> [String; SAMPLE_LINES] {
    let cpu = sample.cpu;
    let pressure = sample.pressure;
    let level = pressure.level();
    let level_text = match level {
        Level::Unknown(raw) => format!("{} (raw {raw})", level.name()),
        _ => level.name().to_owned(),
    };
    [
        format!("User: {}%", percent(cpu.user())),
        format!("System: {}%", percent(cpu.system())),
        format!("Idle: {}%", percent(cpu.idle())),
        format!(
            "Memory pressure: {level_text}, {}% in use",
            pressure.percent_in_use()
        ),
    ]
}

/// The five info lines of the menu, from the origin, the last read error, and the newest sample.
///
/// The first line is always the host line. An error wins over a sample. After
/// an error, the three lower lines are empty, so the values of an older sample
/// do not look current. With no error and no sample, the second line is
/// [`WAITING_LINE`].
#[must_use]
pub fn menu_titles(
    origin: &Origin<'_>,
    error: Option<&str>,
    newest: Option<&Sample>,
) -> [String; MENU_LINES] {
    let [first, second, third, fourth] = match (error, newest) {
        (Some(reason), _) => lines_under(read_error_line(origin, reason)),
        (None, Some(sample)) => menu_lines(sample),
        (None, None) => lines_under(WAITING_LINE.to_owned()),
    };
    [host_line(origin), first, second, third, fourth]
}

/// The first sample line, with three empty lines under it.
fn lines_under(first: String) -> [String; SAMPLE_LINES] {
    [first, String::new(), String::new(), String::new()]
}

/// Rounds a share from 0 to 1 to a whole percentage.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to 0 to 100 and rounded, so it fits in a u8"
)]
fn percent(share: f64) -> u8 {
    (share * PERCENT_MAX).clamp(0.0, PERCENT_MAX).round() as u8
}

/// The sample as one JSON object on one line, with no trailing newline.
///
/// The keys are `host`, `user`, `system`, `idle`, `pressure_level`,
/// `pressure_level_raw`, `pressure_percent`, `load_1m`, and `cores`, in this
/// order. A sample with no load has no `load_1m` and no `cores`.
#[must_use]
pub fn sample_json(host: &HostName, sample: &Sample) -> String {
    let cpu: &CpuShare = &sample.cpu;
    let level = sample.pressure.level();
    // The `json!` macro sorts the keys, so each value goes through serde_json
    // alone and the line keeps the order of the design.
    let mut fields = vec![
        (KEY_HOST, json!(host.as_str())),
        (KEY_USER, json!(cpu.user())),
        (KEY_SYSTEM, json!(cpu.system())),
        (KEY_IDLE, json!(cpu.idle())),
        (KEY_LEVEL, json!(level.name())),
        (KEY_LEVEL_RAW, json!(level.raw())),
        (KEY_PERCENT, json!(sample.pressure.percent_in_use())),
    ];
    if let Some(load) = sample.load {
        fields.push((KEY_LOAD, json!(load.average())));
        fields.push((KEY_CORES, json!(load.cores())));
    }
    object_line(&fields)
}

/// A JSON object on one line, with the keys in the order of `fields`.
fn object_line(fields: &[(&str, Value)]) -> String {
    let body: Vec<String> = fields
        .iter()
        .map(|(key, value)| format!("{}:{value}", json!(key)))
        .collect();
    format!("{{{}}}", body.join(","))
}

/// The line of a failed read as one JSON object on one line, with no trailing newline.
///
/// The keys are `host` and `error`, in this order. The reason is escaped, so a
/// quote or a newline in it keeps the line on one line.
#[must_use]
pub fn error_json(host: &HostName, reason: &str) -> String {
    object_line(&[(KEY_HOST, json!(host.as_str())), (KEY_ERROR, json!(reason))])
}

/// One line of the stream, read back.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamLine {
    /// A sample that a host read.
    Sample {
        /// The short name of the host that read the kernel.
        host: HostName,
        /// The sample.
        sample: Sample,
    },
    /// A failed read on a host.
    Error {
        /// The short name of the host that failed to read.
        host: HostName,
        /// The reason of the failure.
        reason: String,
    },
}

/// The reason why a line is not a stream line.
#[derive(Debug, Clone, PartialEq)]
pub enum LineError {
    /// The line is not JSON.
    NotJson {
        /// The text of the JSON parser.
        reason: String,
    },
    /// The line is JSON, but not an object.
    NotAnObject,
    /// The object has no value for a key that it needs.
    MissingKey {
        /// The key that is absent.
        key: &'static str,
    },
    /// The value of a key has the wrong type.
    WrongType {
        /// The key with the wrong value.
        key: &'static str,
    },
    /// A CPU share is outside 0 to 1.
    ShareOutOfRange {
        /// The key of the share.
        key: &'static str,
        /// The value that the line gave.
        value: f64,
    },
    /// The level name is not the name of the raw level.
    LevelMismatch {
        /// The name that the line gave.
        name: String,
        /// The raw level that the line gave.
        raw: i32,
    },
    /// The percentage in use is above 100.
    PercentAboveMaximum {
        /// The value that the line gave.
        value: u64,
    },
    /// The load is negative.
    NegativeLoad {
        /// The value that the line gave.
        value: f64,
    },
    /// The number of cores is 0, or it is above the largest number that `glance`
    /// can hold.
    CoresOutOfRange {
        /// The value that the line gave.
        value: u64,
    },
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LineError::NotJson { reason } => write!(f, "the line is not JSON: {reason}"),
            LineError::NotAnObject => write!(f, "the line is not a JSON object"),
            LineError::MissingKey { key } => write!(f, "the line has no key \"{key}\""),
            LineError::WrongType { key } => {
                write!(f, "the key \"{key}\" holds a value of the wrong type")
            }
            LineError::ShareOutOfRange { key, value } => {
                write!(f, "the key \"{key}\" holds {value}, outside 0 to 1")
            }
            LineError::LevelMismatch { name, raw } => {
                write!(
                    f,
                    "the level name \"{name}\" does not fit the raw level {raw}"
                )
            }
            LineError::PercentAboveMaximum { value } => {
                write!(f, "the percentage {value} is above 100")
            }
            LineError::NegativeLoad { value } => {
                write!(f, "the key \"{KEY_LOAD}\" holds {value}, which is negative")
            }
            LineError::CoresOutOfRange { value } => {
                write!(
                    f,
                    "the key \"{KEY_CORES}\" holds {value}, outside 1 to {}",
                    u32::MAX
                )
            }
        }
    }
}

impl std::error::Error for LineError {}

/// Reads one line of the stream back into a sample or an error.
///
/// The parse of a line that [`sample_json`] or [`error_json`] printed gives
/// the value that was printed.
///
/// # Errors
///
/// Gives a [`LineError`] if the line is not a JSON object, if a key is absent
/// or has the wrong type, if a share is outside 0 to 1, if the level name does
/// not fit the raw level, if the percentage is above 100, if the load is
/// negative, or if the number of cores is 0 or above [`u32::MAX`]. A line with
/// neither `load_1m` nor `cores` comes from an older `glance`, and gives a sample
/// with no load.
pub fn parse_line(line: &str) -> Result<StreamLine, LineError> {
    let value: Value =
        serde_json::from_str(line.trim_end()).map_err(|error| LineError::NotJson {
            reason: error.to_string(),
        })?;
    let Value::Object(object) = value else {
        return Err(LineError::NotAnObject);
    };
    let host = HostName::from_raw(text_of(&object, KEY_HOST)?.as_bytes());
    if object.contains_key(KEY_ERROR) {
        let reason = text_of(&object, KEY_ERROR)?.to_owned();
        return Ok(StreamLine::Error { host, reason });
    }
    let sample = sample_of(&object)?;
    Ok(StreamLine::Sample { host, sample })
}

/// The value of a key that the object must hold.
fn required<'a>(object: &'a Map<String, Value>, key: &'static str) -> Result<&'a Value, LineError> {
    object.get(key).ok_or(LineError::MissingKey { key })
}

/// The text of a key that must hold a string.
fn text_of<'a>(object: &'a Map<String, Value>, key: &'static str) -> Result<&'a str, LineError> {
    required(object, key)?
        .as_str()
        .ok_or(LineError::WrongType { key })
}

/// A CPU share that the key holds, checked against 0 to 1.
fn share_of(object: &Map<String, Value>, key: &'static str) -> Result<f64, LineError> {
    let value = required(object, key)?
        .as_f64()
        .ok_or(LineError::WrongType { key })?;
    if CpuShare::is_share(value) {
        Ok(value)
    } else {
        Err(LineError::ShareOutOfRange { key, value })
    }
}

/// The load that the keys `load_1m` and `cores` of the object hold. It is `None`
/// when the object has neither key, as in a line of an older `glance`.
fn load_of(object: &Map<String, Value>) -> Result<Option<Load>, LineError> {
    if !object.contains_key(KEY_LOAD) && !object.contains_key(KEY_CORES) {
        return Ok(None);
    }
    let average = required(object, KEY_LOAD)?
        .as_f64()
        .ok_or(LineError::WrongType { key: KEY_LOAD })?;
    let value = required(object, KEY_CORES)?
        .as_u64()
        .ok_or(LineError::WrongType { key: KEY_CORES })?;
    let cores = u32::try_from(value)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or(LineError::CoresOutOfRange { value })?;
    // JSON has no infinity and no NaN, so only a negative number is refused here.
    let load = Load::new(average, cores).ok_or(LineError::NegativeLoad { value: average })?;
    Ok(Some(load))
}

/// The sample that the sample keys of the object hold.
fn sample_of(object: &Map<String, Value>) -> Result<Sample, LineError> {
    let user = share_of(object, KEY_USER)?;
    let system = share_of(object, KEY_SYSTEM)?;
    let idle = share_of(object, KEY_IDLE)?;
    let name = text_of(object, KEY_LEVEL)?;
    let raw = required(object, KEY_LEVEL_RAW)?
        .as_i64()
        .and_then(|number| i32::try_from(number).ok())
        .ok_or(LineError::WrongType { key: KEY_LEVEL_RAW })?;
    if name != Level::from_raw(raw).name() {
        return Err(LineError::LevelMismatch {
            name: name.to_owned(),
            raw,
        });
    }
    let value = required(object, KEY_PERCENT)?
        .as_u64()
        .ok_or(LineError::WrongType { key: KEY_PERCENT })?;
    let pressure = u8::try_from(value)
        .ok()
        .and_then(|percent| Pressure::from_level_and_percent(raw, percent))
        .ok_or(LineError::PercentAboveMaximum { value })?;
    let cpu = CpuShare::from_shares(user, system, idle).ok_or(LineError::ShareOutOfRange {
        key: KEY_USER,
        value: user,
    })?;
    Ok(Sample {
        cpu,
        pressure,
        load: load_of(object)?,
    })
}

/// Where the values of the menu come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin<'a> {
    /// The name that the charts show for the host whose kernel gave the values.
    /// In remote mode, it is the destination, or with `--resolve` the name that the
    /// second host reports.
    pub host: &'a str,
    /// The SSH destination in remote mode, as the user typed it. `None` in local mode.
    pub destination: Option<&'a str>,
}

/// The first info line of the menu. It has three forms:
///
/// - Local mode: `Host: <host>`.
/// - Remote mode, with a name that is the destination: `Host: <destination> (ssh)`.
/// - Remote mode, with a name that is not the destination: `Host: <host> (ssh <destination>)`.
///
/// The line is never truncated.
#[must_use]
pub fn host_line(origin: &Origin<'_>) -> String {
    match origin.destination {
        Some(destination) if destination == origin.host => {
            format!("{HOST_LINE_PREFIX}{destination} ({SSH_WORD})")
        }
        Some(destination) => format!(
            "{HOST_LINE_PREFIX}{} ({SSH_WORD} {destination})",
            origin.host
        ),
        None => format!("{HOST_LINE_PREFIX}{}", origin.host),
    }
}

/// The first menu line after a failed read.
///
/// In remote mode, the line names the SSH destination. In local mode, it names the kernel.
#[must_use]
pub fn read_error_line(origin: &Origin<'_>, reason: &str) -> String {
    match origin.destination {
        Some(destination) => format!("{READ_ERROR_REMOTE_PREFIX}{destination}: {reason}"),
        None => format!("{READ_ERROR_LOCAL_PREFIX}{reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{CpuShare, Ticks};
    use crate::load::LoadLevel;
    use crate::pressure::Pressure;

    const TOLERANCE: f64 = 1e-12;
    /// The key order of the JSON line, as the design file states it.
    const KEY_ORDER: [&str; 9] = [
        "\"host\"",
        "\"user\"",
        "\"system\"",
        "\"idle\"",
        "\"pressure_level\"",
        "\"pressure_level_raw\"",
        "\"pressure_percent\"",
        "\"load_1m\"",
        "\"cores\"",
    ];
    /// The two keys that an older `glance` does not send.
    const LOAD_KEYS: [&str; 2] = ["load_1m", "cores"];

    /// The host name that the tests print.
    const HOST: &str = "m1-ts";

    fn host() -> HostName {
        HostName::from_raw(HOST.as_bytes())
    }

    fn value_of(line: &str) -> serde_json::Value {
        serde_json::from_str(line).unwrap()
    }

    fn sample(user: u32, system: u32, idle: u32, level: i32, free: i32) -> Sample {
        Sample {
            cpu: CpuShare::between(
                Ticks::default(),
                Ticks {
                    user,
                    system,
                    idle,
                    nice: 0,
                },
            ),
            pressure: Pressure::from_raw(level, free),
            load: Some(load(3.42, 8)),
        }
    }

    fn load(average: f64, cores: u32) -> Load {
        let cores = NonZeroU32::new(cores).expect("at least one core");
        Load::new(average, cores).expect("a load average")
    }

    fn warn_sample() -> Sample {
        sample(50, 25, 25, 2, 47)
    }

    /// The five lines of the menu when no sample fills the lower lines.
    fn empty_lines(origin: &Origin<'_>, first: &str) -> [String; MENU_LINES] {
        [
            host_line(origin),
            first.to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ]
    }

    /// The five lines of the menu that a sample fills.
    fn sample_lines(origin: &Origin<'_>, sample: &Sample) -> [String; MENU_LINES] {
        let [first, second, third, fourth] = menu_lines(sample);
        [host_line(origin), first, second, third, fourth]
    }

    #[test]
    fn an_error_with_a_sample_clears_the_three_lower_lines() {
        for origin in [local("m"), remote(DESTINATION)] {
            assert_eq!(
                menu_titles(&origin, Some("cannot read x: y"), Some(&warn_sample())),
                empty_lines(&origin, &read_error_line(&origin, "cannot read x: y"))
            );
        }
    }

    #[test]
    fn an_error_with_no_sample_clears_the_three_lower_lines() {
        for origin in [local("m"), remote(DESTINATION)] {
            assert_eq!(
                menu_titles(&origin, Some("cannot read x: y"), None),
                empty_lines(&origin, &read_error_line(&origin, "cannot read x: y"))
            );
        }
    }

    #[test]
    fn a_sample_with_no_error_gives_the_host_line_and_the_menu_lines() {
        for origin in [local("m"), remote(DESTINATION)] {
            assert_eq!(
                menu_titles(&origin, None, Some(&warn_sample())),
                sample_lines(&origin, &warn_sample())
            );
        }
    }

    #[test]
    fn no_error_and_no_sample_gives_the_host_line_and_the_waiting_line() {
        for origin in [local("m"), remote(DESTINATION)] {
            assert_eq!(
                menu_titles(&origin, None, None),
                empty_lines(&origin, WAITING_LINE)
            );
        }
    }

    #[test]
    fn the_first_menu_line_is_the_host_line_in_each_state() {
        let origin = remote(DESTINATION);
        let expected = "Host: m1-ts (ssh tim@m1.local)";
        assert_eq!(menu_titles(&origin, Some("x"), None)[0], expected);
        assert_eq!(
            menu_titles(&origin, None, Some(&warn_sample()))[0],
            expected
        );
        assert_eq!(menu_titles(&origin, None, None)[0], expected);
    }

    #[test]
    fn the_menu_shows_the_shares_and_the_pressure() {
        assert_eq!(
            menu_lines(&warn_sample()),
            [
                "User: 50%",
                "System: 25%",
                "Idle: 25%",
                "Memory pressure: warn, 53% in use"
            ]
        );
    }

    #[test]
    fn the_percentages_round_to_the_nearest_integer() {
        let third = menu_lines(&sample(1, 1, 1, 1, 50));
        assert_eq!(third[0], "User: 33%");
        let two_thirds = menu_lines(&sample(2, 0, 1, 1, 50));
        assert_eq!(two_thirds[0], "User: 67%");
    }

    #[test]
    fn an_unknown_level_shows_its_raw_value() {
        let lines = menu_lines(&sample(1, 1, 1, 7, 40));
        assert_eq!(lines[3], "Memory pressure: unknown (raw 7), 60% in use");
    }

    #[test]
    fn the_json_holds_the_values_in_the_design_order_on_one_line() {
        let line = sample_json(&host(), &warn_sample());
        assert_eq!(value_of(&line)["host"], HOST);
        assert!(!line.contains('\n'), "{line}");
        let value = value_of(&line);
        assert!((value["user"].as_f64().unwrap() - 0.5).abs() < TOLERANCE);
        assert!((value["system"].as_f64().unwrap() - 0.25).abs() < TOLERANCE);
        assert!((value["idle"].as_f64().unwrap() - 0.25).abs() < TOLERANCE);
        assert_eq!(value["pressure_level"], "warn");
        assert_eq!(value["pressure_level_raw"], 2);
        assert_eq!(value["pressure_percent"], 53);
        assert!((value["load_1m"].as_f64().unwrap() - 3.42).abs() < TOLERANCE);
        assert_eq!(value["cores"], 8);
        assert_eq!(value.as_object().unwrap().len(), KEY_ORDER.len());
        let positions: Vec<usize> = KEY_ORDER
            .iter()
            .map(|key| line.find(key).unwrap_or(usize::MAX))
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{line}");
    }

    #[test]
    fn the_json_of_an_unknown_level_keeps_the_raw_value() {
        let value: serde_json::Value =
            serde_json::from_str(&sample_json(&host(), &sample(1, 1, 1, 7, 40))).unwrap();
        assert_eq!(value["pressure_level"], "unknown");
        assert_eq!(value["pressure_level_raw"], 7);
    }

    #[test]
    fn the_error_line_holds_the_host_and_the_reason_in_this_order() {
        let line = error_json(&host(), "cannot read x: y");
        assert_eq!(line, r#"{"host":"m1-ts","error":"cannot read x: y"}"#);
    }

    #[test]
    fn a_reason_with_a_quote_and_a_newline_stays_one_line_of_json() {
        let reason = "bad \"key\"\nnext line";
        let line = error_json(&host(), reason);
        assert!(!line.contains('\n'), "{line}");
        let value = value_of(&line);
        assert_eq!(value["error"], reason);
        assert_eq!(value["host"], HOST);
        assert_eq!(value.as_object().unwrap().len(), 2);
    }

    /// The sample lines that the round trip uses: shares of thirds, each level, and
    /// loads that are not a short decimal number, as macOS gives them.
    fn round_trip_samples() -> Vec<Sample> {
        let with_load = |sample: Sample, load: Option<Load>| Sample { load, ..sample };
        vec![
            sample(1, 1, 1, 1, 50),
            with_load(sample(2, 0, 1, 2, 47), Some(load(0.0, 1))),
            with_load(sample(1, 1, 1, 4, 0), Some(load(1.0 / 3.0, u32::MAX))),
            with_load(sample(2, 0, 1, 7, 100), Some(load(3.417_968_75, 14))),
            with_load(sample(2, 0, 1, 1, 100), None),
        ]
    }

    #[test]
    fn the_parse_of_a_printed_sample_gives_the_same_sample() {
        for printed in round_trip_samples() {
            let line = sample_json(&host(), &printed);
            assert_eq!(
                parse_line(&line),
                Ok(StreamLine::Sample {
                    host: host(),
                    sample: printed
                }),
                "{line}"
            );
        }
    }

    #[test]
    fn the_parse_of_a_printed_sample_ignores_a_trailing_newline() {
        let printed = warn_sample();
        let line = format!("{}\n", sample_json(&host(), &printed));
        assert_eq!(
            parse_line(&line),
            Ok(StreamLine::Sample {
                host: host(),
                sample: printed
            })
        );
    }

    #[test]
    fn the_parse_of_a_printed_error_gives_the_same_error() {
        let reason = "bad \"key\"\nnext 日本語 🎉";
        assert_eq!(
            parse_line(&error_json(&host(), reason)),
            Ok(StreamLine::Error {
                host: host(),
                reason: reason.to_owned()
            })
        );
    }

    /// The printed sample line without the keys `absent`.
    fn line_without(absent: &[&str]) -> String {
        let mut value = value_of(&sample_json(&host(), &warn_sample()));
        let object = value.as_object_mut().unwrap();
        object.retain(|key, _| !absent.contains(&key.as_str()));
        value.to_string()
    }

    /// A `glance` that is older than the two keys sends neither of them. Its line
    /// stays a good sample.
    #[test]
    fn a_line_with_neither_load_key_gives_a_sample_with_no_load() {
        let older = r#"{"host":"m1-ts","user":0.5,"system":0.25,"idle":0.25,"pressure_level":"warn","pressure_level_raw":2,"pressure_percent":53}"#;
        assert_eq!(value_of(older), value_of(&line_without(&LOAD_KEYS)));
        assert_eq!(
            parse_line(older),
            Ok(StreamLine::Sample {
                host: host(),
                sample: Sample {
                    load: None,
                    ..warn_sample()
                }
            })
        );
    }

    #[test]
    fn the_parse_refuses_a_negative_load_and_a_number_of_cores_that_no_host_has() {
        let error = parse_line(&line_with("load_1m", json!(-0.25))).unwrap_err();
        assert_eq!(error, LineError::NegativeLoad { value: -0.25 });
        assert_eq!(
            error.to_string(),
            "the key \"load_1m\" holds -0.25, which is negative"
        );

        for value in [0, u64::from(u32::MAX) + 1] {
            let error = parse_line(&line_with("cores", json!(value))).unwrap_err();
            assert_eq!(error, LineError::CoresOutOfRange { value });
        }
        assert_eq!(
            LineError::CoresOutOfRange { value: 0 }.to_string(),
            "the key \"cores\" holds 0, outside 1 to 4294967295"
        );
    }

    /// The level comes from the two values of the line. The number of cores of the
    /// host that parses the line has no effect.
    #[test]
    fn the_load_of_a_line_has_the_level_of_the_cores_of_that_line() {
        for (cores, level) in [
            (4, LoadLevel::Above),
            (8, LoadLevel::Near),
            (64, LoadLevel::Below),
        ] {
            let sent = Sample {
                load: Some(load(8.0, cores)),
                ..warn_sample()
            };
            match parse_line(&sample_json(&host(), &sent)) {
                Ok(StreamLine::Sample { sample, .. }) => {
                    assert_eq!(sample.load.map(Load::level), Some(level), "{cores} cores");
                }
                other => panic!("not a sample: {other:?}"),
            }
        }
    }

    /// The printed sample line with the value of `key` replaced.
    fn line_with(key: &str, replacement: Value) -> String {
        let mut value = value_of(&sample_json(&host(), &warn_sample()));
        value[key] = replacement;
        value.to_string()
    }

    #[test]
    fn the_parse_refuses_text_that_is_not_json() {
        assert!(matches!(
            parse_line("not json"),
            Err(LineError::NotJson { .. })
        ));
        assert!(matches!(parse_line(""), Err(LineError::NotJson { .. })));
    }

    #[test]
    fn the_parse_refuses_json_that_is_not_an_object() {
        assert_eq!(parse_line("[1,2]"), Err(LineError::NotAnObject));
        assert_eq!(parse_line("\"text\""), Err(LineError::NotAnObject));
    }

    #[test]
    fn the_parse_refuses_a_line_with_an_absent_key() {
        let printed = value_of(&sample_json(&host(), &warn_sample()));
        let keys: Vec<String> = printed.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys.len(), KEY_ORDER.len());
        for key in keys {
            let error = parse_line(&line_without(&[&key])).unwrap_err();
            assert!(
                matches!(&error, LineError::MissingKey { key: absent } if *absent == key),
                "{key}: {error:?}"
            );
        }
    }

    #[test]
    fn the_parse_refuses_a_share_outside_0_to_1() {
        for (key, bad) in [("user", 1.5), ("system", -0.5), ("idle", 2.0)] {
            let error = parse_line(&line_with(key, json!(bad))).unwrap_err();
            assert!(
                matches!(&error, LineError::ShareOutOfRange { key: named, value }
                    if *named == key && (*value - bad).abs() < TOLERANCE),
                "{key}: {error:?}"
            );
        }
    }

    #[test]
    fn the_parse_refuses_a_percentage_above_100() {
        assert_eq!(
            parse_line(&line_with("pressure_percent", json!(101))),
            Err(LineError::PercentAboveMaximum { value: 101 })
        );
    }

    #[test]
    fn the_parse_refuses_a_raw_level_that_does_not_fit_its_name() {
        assert_eq!(
            parse_line(&line_with("pressure_level_raw", json!(4))),
            Err(LineError::LevelMismatch {
                name: "warn".to_owned(),
                raw: 4
            })
        );
    }

    #[test]
    fn the_parse_refuses_a_value_of_the_wrong_type() {
        assert_eq!(
            parse_line(&line_with("host", json!(7))),
            Err(LineError::WrongType { key: "host" })
        );
        assert_eq!(
            parse_line(&line_with("user", json!("half"))),
            Err(LineError::WrongType { key: "user" })
        );
        assert_eq!(
            parse_line(&line_with("pressure_level_raw", json!(2_i64.pow(40)))),
            Err(LineError::WrongType {
                key: "pressure_level_raw"
            })
        );
        assert_eq!(
            parse_line(&line_with("pressure_percent", json!(-1))),
            Err(LineError::WrongType {
                key: "pressure_percent"
            })
        );
        assert_eq!(
            parse_line(&line_with("load_1m", json!("3.42"))),
            Err(LineError::WrongType { key: "load_1m" })
        );
        for cores in [json!(-8), json!(1.5), json!("8")] {
            assert_eq!(
                parse_line(&line_with("cores", cores)),
                Err(LineError::WrongType { key: "cores" })
            );
        }
    }

    #[test]
    fn an_error_line_needs_a_host_and_a_text_reason() {
        assert_eq!(
            parse_line(r#"{"error":"x"}"#),
            Err(LineError::MissingKey { key: "host" })
        );
        assert_eq!(
            parse_line(r#"{"host":"a","error":3}"#),
            Err(LineError::WrongType { key: "error" })
        );
    }

    #[test]
    fn the_messages_of_the_refusals_are_short_words() {
        assert_eq!(
            LineError::MissingKey { key: "user" }.to_string(),
            "the line has no key \"user\""
        );
        assert_eq!(
            LineError::ShareOutOfRange {
                key: "user",
                value: 1.5
            }
            .to_string(),
            "the key \"user\" holds 1.5, outside 0 to 1"
        );
    }

    #[test]
    fn a_failed_read_names_the_reason() {
        assert_eq!(
            read_error_line(&local("m"), "cannot read x: y"),
            "Cannot read the kernel: cannot read x: y"
        );
    }

    /// The name of the Mac in the host line tests.
    const REMOTE_HOST: &str = "m1-ts";
    /// The SSH destination in the remote tests.
    const DESTINATION: &str = "tim@m1.local";

    fn local(host: &str) -> Origin<'_> {
        Origin {
            host,
            destination: None,
        }
    }

    fn remote(destination: &str) -> Origin<'_> {
        Origin {
            host: REMOTE_HOST,
            destination: Some(destination),
        }
    }

    #[test]
    fn the_host_line_in_local_mode_names_the_mac() {
        assert_eq!(
            host_line(&local("M4-Pro-Mac-Mini")),
            "Host: M4-Pro-Mac-Mini"
        );
    }

    #[test]
    fn the_host_line_names_the_destination_once_when_it_is_the_name() {
        let origin = Origin {
            host: "m1-ts",
            destination: Some("m1-ts"),
        };
        assert_eq!(host_line(&origin), "Host: m1-ts (ssh)");
    }

    #[test]
    fn the_host_line_names_both_when_the_name_is_not_the_destination() {
        let origin = Origin {
            host: "studio",
            destination: Some("me@studio.example.com"),
        };
        assert_eq!(
            host_line(&origin),
            "Host: studio (ssh me@studio.example.com)"
        );
    }

    #[test]
    fn the_host_line_keeps_a_long_host_name_whole() {
        let name = "h".repeat(80);
        assert_eq!(host_line(&local(&name)), format!("Host: {name}"));
    }

    #[test]
    fn the_error_line_in_local_mode_names_the_kernel() {
        assert_eq!(
            read_error_line(&local("m"), "cannot read x: y"),
            "Cannot read the kernel: cannot read x: y"
        );
    }

    #[test]
    fn the_error_line_in_remote_mode_names_the_destination() {
        assert_eq!(
            read_error_line(&remote(DESTINATION), "Connection refused"),
            "Cannot read tim@m1.local: Connection refused"
        );
    }

    #[test]
    fn the_fixed_titles_are_the_words_of_the_design() {
        assert_eq!(QUIT_TITLE, "Quit glance");
        assert_eq!(WAITING_LINE, "Waiting for the first sample");
    }
}
