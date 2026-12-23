use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use wasmtime_wasi::cli::StdoutStream;

use super::*;

/// The lines of one call that ran `write`.
fn lines_of(write: impl FnOnce(&CallLogHandle)) -> Vec<LogLine> {
    let call = CallLogHandle::default();
    write(&call);
    let log = PluginLog::default();
    log.append(&call);
    log.lines()
}

fn line(source: LogSource, text: &str) -> LogLine {
    LogLine {
        source,
        text: text.to_owned(),
    }
}

/// The number of bytes in the lines that the plugin wrote, each with its end.
fn kept_bytes(lines: &[LogLine]) -> usize {
    lines
        .iter()
        .filter(|line| line.source != LogSource::Host)
        .map(|line| line.text.len() + 1)
        .sum()
}

#[test]
fn a_line_of_the_log_keeps_its_level_and_each_of_its_rows() {
    let lines = lines_of(|call| {
        call.write_line(LogSource::Debug, "one");
        call.write_line(LogSource::Warn, "two\nthree 日本語");
        call.write_line(LogSource::Error, "");
    });
    assert_eq!(
        lines,
        [
            line(LogSource::Debug, "one"),
            line(LogSource::Warn, "two"),
            line(LogSource::Warn, "three 日本語"),
            line(LogSource::Error, ""),
        ]
    );
}

#[test]
fn a_stream_makes_whole_lines_when_the_other_stream_writes_between_them() {
    let lines = lines_of(|call| {
        // The two bytes of "é" come in two writes.
        call.write_bytes(LogSource::Stdout, b"caf\xc3");
        call.write_bytes(LogSource::Stderr, b"error\n");
        call.write_bytes(LogSource::Stdout, b"\xa9\nlast");
    });
    assert_eq!(
        lines,
        [
            line(LogSource::Stderr, "error"),
            line(LogSource::Stdout, "café"),
            line(LogSource::Stdout, "last"),
        ]
    );
}

/// A tab is normal in a log line. Each other control character becomes U+FFFD.
#[test]
fn a_line_of_the_log_holds_no_control_character_other_than_a_tab() {
    let lines = lines_of(|call| {
        call.write_bytes(
            LogSource::Stderr,
            "\u{1b}[31mred\u{1b}[0m\tcafé\r\n".as_bytes(),
        );
        call.write_line(LogSource::Info, "a\0b\u{7f}\u{85}日本語\tc");
    });
    assert_eq!(
        lines,
        [
            line(
                LogSource::Stderr,
                "\u{fffd}[31mred\u{fffd}[0m\tcafé\u{fffd}"
            ),
            line(LogSource::Info, "a\u{fffd}b\u{fffd}\u{fffd}日本語\tc"),
        ]
    );
}

#[test]
fn the_three_sources_of_one_call_share_one_bound() {
    let row = "x".repeat(1023);
    let lines = lines_of(|call| {
        for _ in 0..1024 {
            call.write_bytes(LogSource::Stdout, format!("{row}\n").as_bytes());
            call.write_bytes(LogSource::Stderr, format!("{row}\n").as_bytes());
            call.write_line(LogSource::Info, &row);
        }
    });
    assert_eq!(kept_bytes(&lines), CALL_LOG_BYTES);
    let dropped = 3 * 1024 * 1024 - CALL_LOG_BYTES;
    let note = lines.last().expect("the log has lines");
    assert_eq!(note.source, LogSource::Host);
    assert!(note.text.contains(&dropped.to_string()), "{}", note.text);
}

/// The bound falls inside the last character. The host drops the character
/// whole, and it keeps no byte that comes later.
#[test]
fn the_bound_cuts_no_character() {
    let fill = "x".repeat(CALL_LOG_BYTES - 1);
    for source in [LogSource::Stdout, LogSource::Info] {
        let lines = lines_of(|call| {
            let text = format!("{fill}é");
            if source == LogSource::Info {
                call.write_line(source, &text);
            } else {
                call.write_bytes(source, text.as_bytes());
            }
            call.write_line(LogSource::Info, "");
        });
        assert_eq!(lines.len(), 2, "{source:?}");
        assert_eq!(lines[0], line(source, &fill));
        assert_eq!(lines[1].source, LogSource::Host);
    }
}

/// A line with no text also uses the bounds, thus a loop of empty lines does
/// not fill the memory.
#[test]
fn an_empty_line_uses_the_bounds() {
    let call = CallLogHandle::default();
    for _ in 0..CALL_LOG_BYTES * 2 {
        call.write_line(LogSource::Info, "");
    }
    let of_the_call = std::mem::take(&mut *lock(&call.0)).into_lines();
    // The last line is the note of the host.
    assert_eq!(of_the_call.len(), CALL_LOG_BYTES + 1);

    let log = PluginLog::default();
    for _ in 0..4 {
        for _ in 0..CALL_LOG_BYTES {
            call.write_line(LogSource::Info, "");
        }
        log.append(&call);
    }
    assert_eq!(log.lines().len(), PLUGIN_LOG_BYTES / size_of::<LogLine>());
}

#[test]
fn the_plugin_log_keeps_the_newest_lines_of_many_calls() {
    let log = PluginLog::default();
    let row = "x".repeat(1000);
    let calls = 3 * PLUGIN_LOG_BYTES / 1000;
    for number in 0..calls {
        let call = CallLogHandle::default();
        call.write_line(LogSource::Info, &format!("{number} {row}"));
        log.append(&call);
    }
    let lines = log.lines();
    let bytes: usize = lines.iter().map(|line| line.text.len()).sum();
    assert!(bytes <= PLUGIN_LOG_BYTES, "{bytes}");
    assert!(bytes > PLUGIN_LOG_BYTES / 2, "{bytes}");
    let last = lines.last().expect("the log has lines");
    assert_eq!(last.text, format!("{} {row}", calls - 1));
}

/// A stream that refuses a write or that waits makes the plugin fail or stop.
#[test]
fn a_stream_takes_each_write_past_the_bound() {
    let call = CallLogHandle::default();
    let stream = call.stream(LogSource::Stdout);
    let full = vec![b'x'; CALL_LOG_BYTES];
    let mut context = Context::from_waker(Waker::noop());
    let mut p2 = stream.p2_stream();
    let mut writer = Pin::from(stream.async_stream());
    for _ in 0..3 {
        assert!(p2.check_write().expect("the stream gives a permit") > 0);
        p2.write(full.clone().into())
            .expect("the stream takes the write");
        p2.flush().expect("the stream takes the flush");
        let Poll::Ready(Ok(count)) = writer.as_mut().poll_write(&mut context, &full) else {
            panic!("the writer did not take the write at once");
        };
        assert_eq!(count, full.len());
    }
    let log = PluginLog::default();
    log.append(&call);
    assert_eq!(log.lines()[0].text.len(), CALL_LOG_BYTES);
}

#[test]
fn a_call_that_writes_a_line_tells_each_reader_of_the_log() {
    let log = PluginLog::default();
    let mut changes = log.changes();
    let call = CallLogHandle::default();
    log.append(&call);
    assert!(
        !changes.has_changed().unwrap(),
        "a call that writes nothing changes no log"
    );
    for text in ["one", "two"] {
        call.write_line(LogSource::Info, text);
        // The clone is the same log, as in the filter of a plugin.
        log.clone().append(&call);
        assert!(changes.has_changed().unwrap(), "after the line {text}");
        changes.mark_unchanged();
        assert_eq!(log.lines().last(), Some(&line(LogSource::Info, text)));
    }
}

#[test]
fn a_log_is_equal_only_to_a_clone_of_itself() {
    let log = PluginLog::default();
    assert_eq!(log, log.clone());
    assert_ne!(log, PluginLog::default());
}
