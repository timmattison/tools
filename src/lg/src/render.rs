//! The text that lg prints. Each function is pure: it takes values and gives
//! a string, so a test needs no process and no terminal.

use chrono::{DateTime, SecondsFormat, TimeZone};
use serde::Serialize;
use unicode_width::UnicodeWidthStr;

use crate::ids::Uid;
use crate::protocol::{ListReply, ListedRequest};

/// Gives `1 busy thread`, `2 busy threads`, or `0 busy threads`.
#[must_use]
pub fn busy_threads(count: u32) -> String {
    let noun = if count == 1 { "thread" } else { "threads" };
    format!("{count} busy {noun}")
}

/// Gives the line for a `set` that worked. `cores` is the count of the
/// request. `load` is the count of busy threads that run. The text differs
/// when the load is above the count.
#[must_use]
pub fn set_line(name: &str, cores: u32, load: u32) -> String {
    if load > cores {
        format!(
            "lg: the load stays at {}, because a different request asks for more. \
             Request {name} asks for {cores}.",
            busy_threads(load)
        )
    } else {
        format!(
            "lg: the load is {}. Request {name} asks for {cores}.",
            busy_threads(load)
        )
    }
}

/// Gives the text that tells the load after a change.
fn load_sentence(load: u32, now: bool) -> String {
    match (load, now) {
        (0, _) => "No load runs.".to_owned(),
        (_, true) => format!("The load is now {}.", busy_threads(load)),
        (_, false) => format!("The load is {}.", busy_threads(load)),
    }
}

/// Gives the line for a `stop`. `outcome` is `None` when no daemon runs.
/// Else it holds whether the request existed and the load now.
#[must_use]
pub fn stop_line(name: &str, outcome: Option<(bool, u32)>) -> String {
    match outcome {
        None => format!("lg: no request {name}. No load runs."),
        Some((true, load)) => {
            format!("lg: removed request {name}. {}", load_sentence(load, true))
        }
        Some((false, load)) => {
            format!("lg: no request {name}. {}", load_sentence(load, false))
        }
    }
}

/// Gives the line for a `stop --all`. `removed` is `None` when no daemon
/// runs.
#[must_use]
pub fn stop_all_line(removed: Option<usize>) -> String {
    match removed {
        None => "lg: no load runs.".to_owned(),
        Some(1) => "lg: removed 1 request. No load runs.".to_owned(),
        Some(count) => format!("lg: removed {count} requests. No load runs."),
    }
}

/// Gives the line for an error on standard error.
#[must_use]
pub fn error_line(message: &str) -> String {
    format!("lg: {message}")
}

/// The JSON document of `lg --json`. The order of the fields is the order of
/// the output.
#[derive(Serialize)]
struct Document {
    load: u32,
    daemon_pid: Option<i32>,
    requests: Vec<Row>,
}

/// One request in the JSON document.
#[derive(Serialize)]
struct Row {
    user: String,
    uid: u32,
    name: String,
    cores: u32,
    pid: Option<i32>,
    started_at: Option<String>,
    expires_at: Option<String>,
    seconds_left: u64,
}

/// Gives a time in `zone` as RFC 3339 with milliseconds, or `None` when the
/// milliseconds are out of range.
fn rfc3339<Tz: TimeZone>(unix_ms: i64, zone: &Tz) -> Option<String>
where
    Tz::Offset: std::fmt::Display,
{
    zone.timestamp_millis_opt(unix_ms)
        .single()
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, false))
}

/// Gives the JSON document of `lg --json`. `list` is `None` when no daemon
/// runs. Times are RFC 3339 with milliseconds in `zone`. `user_name` gives
/// the name of a user.
#[must_use]
pub fn list_json<Tz: TimeZone>(
    list: Option<&ListReply>,
    zone: &Tz,
    user_name: &mut dyn FnMut(Uid) -> String,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let document = match list {
        None => Document {
            load: 0,
            daemon_pid: None,
            requests: Vec::new(),
        },
        Some(list) => Document {
            load: list.load,
            daemon_pid: Some(list.daemon_pid),
            requests: list
                .requests
                .iter()
                .map(|request: &ListedRequest| Row {
                    user: user_name(Uid::new(request.uid)),
                    uid: request.uid,
                    name: request.name.clone(),
                    cores: request.cores,
                    pid: request.pid,
                    started_at: rfc3339(request.started_at_unix_ms, zone),
                    expires_at: rfc3339(request.expires_at_unix_ms, zone),
                    seconds_left: request.seconds_left,
                })
                .collect(),
        },
    };
    // A document of numbers and strings always encodes.
    serde_json::to_string_pretty(&document).unwrap_or_default()
}

/// The headers of the columns of the text list.
const HEADERS: [&str; 6] = ["USER", "NAME", "CORES", "PID", "STARTED", "LEFT"];

/// The index of the column that is right-aligned: CORES.
const RIGHT_ALIGNED: usize = 2;

/// The text between two columns.
const COLUMN_GAP: &str = "  ";

/// Gives the time of day of `started_ms` in `zone`, with the date in front
/// when its date is not the date of `now`. Gives `?` when the time is out of
/// range.
fn started_cell<Tz: TimeZone>(started_ms: i64, zone: &Tz, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let Some(started) = zone.timestamp_millis_opt(started_ms).single() else {
        return "?".to_owned();
    };
    let clock = started.format("%-I:%M:%S %p");
    if started.date_naive() == now.with_timezone(zone).date_naive() {
        clock.to_string()
    } else {
        format!("{} {clock}", started.format("%Y-%m-%d"))
    }
}

/// Gives the time left as `59s`, `4m 48s`, or `1h 2m 3s`.
fn left_cell(seconds: u64) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}h {minutes}m {rest}s")
    } else if minutes > 0 {
        format!("{minutes}m {rest}s")
    } else {
        format!("{rest}s")
    }
}

/// Gives the text list of `lg` with no option. `list` is `None` when no
/// daemon runs. `now` tells which times show a date. `user_name` gives the
/// name of a user.
///
/// A column is as wide as the widest of its header and its cells, measured
/// in display width. Two spaces divide the columns, and no line ends with a
/// space.
#[must_use]
pub fn list_text<Tz: TimeZone>(
    list: Option<&ListReply>,
    zone: &Tz,
    now: DateTime<Tz>,
    user_name: &mut dyn FnMut(Uid) -> String,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let Some(list) = list.filter(|list| !list.requests.is_empty()) else {
        return "lg: no load runs.\n".to_owned();
    };
    let mut table: Vec<[String; 6]> = vec![HEADERS.map(str::to_owned)];
    for request in &list.requests {
        table.push([
            user_name(Uid::new(request.uid)),
            request.name.clone(),
            request.cores.to_string(),
            request
                .pid
                .map_or_else(|| "-".to_owned(), |pid| pid.to_string()),
            started_cell(request.started_at_unix_ms, zone, &now),
            left_cell(request.seconds_left),
        ]);
    }
    let widths: [usize; 6] = std::array::from_fn(|column| {
        table
            .iter()
            .filter_map(|row| row.get(column))
            .map(|cell| UnicodeWidthStr::width(cell.as_str()))
            .max()
            .unwrap_or(0)
    });
    let mut text = format!(
        "Load: {} (daemon PID {})\n\n",
        busy_threads(list.load),
        list.daemon_pid
    );
    for row in &table {
        let mut line = String::new();
        for (column, (cell, width)) in row.iter().zip(widths).enumerate() {
            let pad = " ".repeat(width.saturating_sub(UnicodeWidthStr::width(cell.as_str())));
            if column > 0 {
                line.push_str(COLUMN_GAP);
            }
            if column == RIGHT_ALIGNED {
                line.push_str(&pad);
                line.push_str(cell);
            } else {
                line.push_str(cell);
                line.push_str(&pad);
            }
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, FixedOffset};
    use serde_json::{json, Value};

    use super::{
        busy_threads, error_line, list_json, list_text, set_line, stop_all_line, stop_line,
    };
    use crate::ids::Uid;
    use crate::protocol::{ListReply, ListedRequest};

    #[test]
    fn the_noun_is_singular_for_one_and_plural_for_the_rest() {
        assert_eq!(busy_threads(0), "0 busy threads");
        assert_eq!(busy_threads(1), "1 busy thread");
        assert_eq!(busy_threads(2), "2 busy threads");
    }

    #[test]
    fn a_set_line_tells_the_load_and_the_request() {
        assert_eq!(
            set_line("bench", 2, 2),
            "lg: the load is 2 busy threads. Request bench asks for 2."
        );
        assert_eq!(
            set_line("bench", 2, 1),
            "lg: the load is 1 busy thread. Request bench asks for 2."
        );
    }

    #[test]
    fn a_set_line_tells_when_a_different_request_holds_the_load_up() {
        assert_eq!(
            set_line("bench", 2, 14),
            "lg: the load stays at 14 busy threads, because a different request asks for more. \
             Request bench asks for 2."
        );
    }

    #[test]
    fn a_stop_line_tells_what_happened() {
        assert_eq!(
            stop_line("bench", Some((true, 1))),
            "lg: removed request bench. The load is now 1 busy thread."
        );
        assert_eq!(
            stop_line("bench", Some((true, 0))),
            "lg: removed request bench. No load runs."
        );
        assert_eq!(
            stop_line("bench", Some((false, 2))),
            "lg: no request bench. The load is 2 busy threads."
        );
        assert_eq!(
            stop_line("bench", Some((false, 0))),
            "lg: no request bench. No load runs."
        );
        assert_eq!(
            stop_line("bench", None),
            "lg: no request bench. No load runs."
        );
    }

    #[test]
    fn a_stop_all_line_counts_the_requests() {
        assert_eq!(
            stop_all_line(Some(3)),
            "lg: removed 3 requests. No load runs."
        );
        assert_eq!(
            stop_all_line(Some(1)),
            "lg: removed 1 request. No load runs."
        );
        assert_eq!(
            stop_all_line(Some(0)),
            "lg: removed 0 requests. No load runs."
        );
        assert_eq!(stop_all_line(None), "lg: no load runs.");
    }

    #[test]
    fn an_error_line_starts_with_the_tool_name() {
        assert_eq!(error_line("it broke"), "lg: it broke");
    }

    fn zone() -> FixedOffset {
        FixedOffset::west_opt(5 * 3600).unwrap()
    }

    fn names(uid: Uid) -> String {
        match uid.get() {
            501 => "tim".to_owned(),
            other => other.to_string(),
        }
    }

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn no_daemon_gives_an_empty_document() {
        let text = list_json(None, &zone(), &mut names);
        assert_eq!(
            parsed(&text),
            json!({"load": 0, "daemon_pid": null, "requests": []})
        );
    }

    #[test]
    fn the_document_holds_each_request_with_a_name_and_local_times() {
        let list = ListReply {
            load: 2,
            daemon_pid: 4321,
            requests: vec![
                ListedRequest {
                    uid: 501,
                    name: "bench".to_owned(),
                    cores: 2,
                    pid: None,
                    // 2026-12-02T20:45:12.123Z
                    started_at_unix_ms: 1_796_244_312_123,
                    expires_at_unix_ms: 1_796_244_600_123,
                    seconds_left: 288,
                },
                ListedRequest {
                    uid: 777,
                    name: "48213".to_owned(),
                    cores: 1,
                    pid: Some(48213),
                    started_at_unix_ms: 1_796_244_320_000,
                    expires_at_unix_ms: i64::MAX,
                    seconds_left: 296,
                },
            ],
        };
        let text = list_json(Some(&list), &zone(), &mut names);
        assert_eq!(
            parsed(&text),
            json!({
                "load": 2,
                "daemon_pid": 4321,
                "requests": [
                    {
                        "user": "tim",
                        "uid": 501,
                        "name": "bench",
                        "cores": 2,
                        "pid": null,
                        "started_at": "2026-12-02T15:45:12.123-05:00",
                        "expires_at": "2026-12-02T15:50:00.123-05:00",
                        "seconds_left": 288
                    },
                    {
                        "user": "777",
                        "uid": 777,
                        "name": "48213",
                        "cores": 1,
                        "pid": 48213,
                        "started_at": "2026-12-02T15:45:20.000-05:00",
                        "expires_at": null,
                        "seconds_left": 296
                    }
                ]
            })
        );
    }

    #[test]
    fn the_document_is_pretty_and_keeps_the_order_of_the_fields() {
        let text = list_json(None, &zone(), &mut names);
        assert!(text.contains('\n'));
        let load = text.find("\"load\"").unwrap();
        let pid = text.find("\"daemon_pid\"").unwrap();
        let requests = text.find("\"requests\"").unwrap();
        assert!(load < pid && pid < requests);
    }

    /// 2026-12-02 3:45:12 PM in the test zone.
    const STARTED: i64 = 1_796_244_312_123;

    /// 2026-12-02 3:50:00 PM in the test zone.
    fn now() -> DateTime<FixedOffset> {
        DateTime::from_timestamp_millis(1_796_244_600_000)
            .unwrap()
            .with_timezone(&zone())
    }

    fn row(name: &str, cores: u32, pid: Option<i32>, started: i64, left: u64) -> ListedRequest {
        ListedRequest {
            uid: 501,
            name: name.to_owned(),
            cores,
            pid,
            started_at_unix_ms: started,
            expires_at_unix_ms: 0,
            seconds_left: left,
        }
    }

    fn text(load: u32, requests: Vec<ListedRequest>) -> String {
        let list = ListReply {
            load,
            daemon_pid: 4321,
            requests,
        };
        list_text(Some(&list), &zone(), now(), &mut names)
    }

    #[test]
    fn the_list_has_a_load_line_and_a_table_with_padded_columns() {
        let output = text(
            2,
            vec![
                row("bench", 2, None, STARTED, 288),
                row("48213", 1, Some(48213), STARTED + 8000, 296),
            ],
        );
        let expected = "\
Load: 2 busy threads (daemon PID 4321)

USER  NAME   CORES  PID    STARTED     LEFT
tim   bench      2  -      3:45:12 PM  4m 48s
tim   48213      1  48213  3:45:20 PM  4m 56s
";
        assert_eq!(output, expected);
    }

    #[test]
    fn no_daemon_and_no_request_give_the_same_line() {
        assert_eq!(
            list_text(None, &zone(), now(), &mut names),
            "lg: no load runs.\n"
        );
        assert_eq!(text(0, Vec::new()), "lg: no load runs.\n");
    }

    #[test]
    fn the_load_line_uses_the_singular_for_one_thread() {
        let output = text(1, vec![row("a", 1, None, STARTED, 5)]);
        assert_eq!(
            output.lines().next(),
            Some("Load: 1 busy thread (daemon PID 4321)")
        );
    }

    #[test]
    fn no_line_ends_with_a_space_and_the_text_ends_with_a_newline() {
        let output = text(2, vec![row("a", 2, None, STARTED, 5)]);
        assert!(output.ends_with('\n'));
        assert!(
            output.lines().all(|line| !line.ends_with(' ')),
            "{output:?}"
        );
    }

    fn started_cell(started: i64) -> String {
        let output = text(1, vec![row("a", 1, None, started, 5)]);
        let line = output.lines().nth(3).unwrap().to_owned();
        // USER NAME CORES PID columns: "tim", "a", "1", "-".
        line.strip_prefix("tim   a         1  -    ")
            .unwrap_or_else(|| panic!("unexpected row {line:?}"))
            .strip_suffix("  5s")
            .unwrap_or_else(|| panic!("unexpected row {line:?}"))
            .trim_end()
            .to_owned()
    }

    #[test]
    fn the_started_time_has_no_leading_zero_and_tells_am_or_pm() {
        assert_eq!(started_cell(STARTED - 24_005_000), "9:05:07 AM");
        assert_eq!(started_cell(1_796_230_800_000), "12:00:00 PM");
        assert_eq!(started_cell(1_796_187_600_000), "12:00:00 AM");
    }

    #[test]
    fn the_started_time_of_another_day_has_its_date_in_front() {
        assert_eq!(started_cell(STARTED - 86_400_000), "2026-12-01 3:45:12 PM");
    }

    #[test]
    fn a_started_time_out_of_range_shows_a_question_mark() {
        assert_eq!(started_cell(i64::MAX), "?");
    }

    #[test]
    fn the_time_left_has_the_form_of_its_size() {
        let cases = [
            (0, "0s"),
            (59, "59s"),
            (60, "1m 0s"),
            (288, "4m 48s"),
            (3599, "59m 59s"),
            (3605, "1h 0m 5s"),
            (3723, "1h 2m 3s"),
        ];
        for (left, expected) in cases {
            let output = text(1, vec![row("a", 1, None, STARTED, left)]);
            let line = output.lines().nth(3).unwrap();
            assert!(line.ends_with(&format!("  {expected}")), "{left}: {line:?}");
        }
    }

    #[test]
    fn a_wide_name_widens_its_column_by_display_width() {
        let output = text(
            2,
            vec![
                row("日本語", 1, None, STARTED, 5),
                row("ab", 1, None, STARTED, 5),
            ],
        );
        let expected = "\
Load: 2 busy threads (daemon PID 4321)

USER  NAME    CORES  PID  STARTED     LEFT
tim   日本語      1  -    3:45:12 PM  5s
tim   ab          1  -    3:45:12 PM  5s
";
        assert_eq!(output, expected);
    }
}
