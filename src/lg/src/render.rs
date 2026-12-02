//! The text that lg prints. Each function is pure: it takes values and gives
//! a string, so a test needs no process and no terminal.

use chrono::TimeZone;

use crate::ids::Uid;
use crate::protocol::ListReply;

/// Gives `1 busy thread`, `2 busy threads`, or `0 busy threads`.
#[must_use]
pub fn busy_threads(count: u32) -> String {
    let _ = count;
    String::new()
}

/// Gives the line for a `set` that worked. `cores` is the count of the
/// request. `load` is the count of busy threads that run. The text differs
/// when the load is above the count.
#[must_use]
pub fn set_line(name: &str, cores: u32, load: u32) -> String {
    let _ = (name, cores, load);
    String::new()
}

/// Gives the line for a `stop`. `outcome` is `None` when no daemon runs.
/// Else it holds whether the request existed and the load now.
#[must_use]
pub fn stop_line(name: &str, outcome: Option<(bool, u32)>) -> String {
    let _ = (name, outcome);
    String::new()
}

/// Gives the line for a `stop --all`. `removed` is `None` when no daemon
/// runs.
#[must_use]
pub fn stop_all_line(removed: Option<usize>) -> String {
    let _ = removed;
    String::new()
}

/// Gives the line for an error on standard error.
#[must_use]
pub fn error_line(message: &str) -> String {
    let _ = message;
    String::new()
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
    let _ = (list, zone, user_name);
    String::new()
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;
    use serde_json::{json, Value};

    use super::{busy_threads, error_line, list_json, set_line, stop_all_line, stop_line};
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
}
