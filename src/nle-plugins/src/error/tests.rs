use std::time::Duration;

use super::*;
use crate::{LogSource, Manifest};

const TELL_THE_AUTHOR: &str = " Tell the author of the plugin.";
const SHORTER_RANGE: &str = " Apply it to a shorter range, or tell the author of the plugin.";
const TRY_AGAIN: &str = " Try again.";
const EDITOR_BUG: &str =
    " This is a bug in the editor, and its cause needs a debug session. No fix is known.";
const LARGER_LIMIT: &str = " Increase this limit of the plugins, or tell the author of the plugin.";

/// Each comparison is of the whole text, because each text ends with the empty
/// step.
#[test]
fn each_failure_gives_its_next_step_after_a_call_and_after_a_load() {
    let manifest = Manifest::parse(
        r#"{"name": "fixture", "version": "1.2.3", "type": "filter",
            "description": "A fixture.", "entry": "./plugin.wasm"}"#,
    )
    .expect("the manifest is valid");
    // The failure, its step after a call, and its step after a load.
    let rows = [
        (
            CallFailure::Answer("no input".to_owned()),
            "",
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Trap("unreachable".to_owned()),
            " The cause is a defect in the plugin. Read the log of the plugin for the message of \
             a panic, and tell the author of the plugin.",
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Fuel { limit: 1000 },
            " It has a loop that does not end, or its region is too large. Apply it to a shorter \
             range, or tell the author of the plugin.",
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Memory {
                asked: 2048,
                limit: 1024,
            },
            SHORTER_RANGE,
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Data { limit: 1024 },
            SHORTER_RANGE,
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Deadline {
                limit: Duration::from_secs(5),
            },
            SHORTER_RANGE,
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Exit,
            " The cause is a defect in the plugin. Tell the author of the plugin.",
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Runtime("bad answer".to_owned()),
            TELL_THE_AUTHOR,
            TELL_THE_AUTHOR,
        ),
        (
            CallFailure::Thread(std::io::Error::other("no more threads")),
            TRY_AGAIN,
            TRY_AGAIN,
        ),
        (CallFailure::HostPanic, EDITOR_BUG, EDITOR_BUG),
    ];

    for (failure, after_call, after_load) in rows {
        let fact = failure.to_string();
        let call = CallError::Call {
            plugin: manifest.name().clone(),
            version: semver::Version::new(1, 2, 3),
            plugin_type: PluginType::Filter,
            failure,
        };
        assert_eq!(
            call.to_string(),
            format!("the plugin `fixture` 1.2.3 {fact}{after_call}")
        );
        let CallError::Call { failure, .. } = call else {
            panic!("the error has another form");
        };
        let load = LoadProblem::Start {
            failure,
            log: Vec::new(),
        };
        assert_eq!(
            load.to_string(),
            format!("its component does not start: it {fact}{after_load}")
        );
    }
}

/// An analyzer reads the whole timeline, thus a shorter range is not a step for
/// the user. A failure that a range does not change keeps its step.
#[test]
fn a_failed_call_of_an_analyzer_gives_a_step_with_no_range() {
    let rows = [
        (
            CallFailure::Fuel { limit: 1000 },
            " It has a loop that does not end, or the recording is too long for it. Increase \
             this limit of the plugins, or tell the author of the plugin.",
        ),
        (
            CallFailure::Memory {
                asked: 2048,
                limit: 1024,
            },
            LARGER_LIMIT,
        ),
        (CallFailure::Data { limit: 1024 }, LARGER_LIMIT),
        (
            CallFailure::Deadline {
                limit: Duration::from_secs(5),
            },
            LARGER_LIMIT,
        ),
        (CallFailure::Answer("no input".to_owned()), ""),
        (
            CallFailure::Exit,
            " The cause is a defect in the plugin. Tell the author of the plugin.",
        ),
    ];
    let manifest = Manifest::parse(
        r#"{"name": "fixture", "version": "1.2.3", "type": "analyzer",
            "description": "A fixture.", "entry": "./plugin.wasm"}"#,
    )
    .expect("the manifest is valid");

    for (failure, step) in rows {
        let fact = failure.to_string();
        let call = CallError::Call {
            plugin: manifest.name().clone(),
            version: manifest.version().clone(),
            plugin_type: manifest.plugin_type(),
            failure,
        };
        assert_eq!(
            call.to_string(),
            format!("the plugin `fixture` 1.2.3 {fact}{step}")
        );
    }
}

/// The text of the error for the answer `answer` of a plugin.
fn answer_text(answer: &str) -> String {
    CallFailure::Answer(answer.to_owned()).to_string()
}

#[test]
fn an_answered_error_shows_its_lines_and_no_other_control_character() {
    assert_eq!(
        answer_text("no \u{1b}[31minput\u{7}\nWrite 日本語.\u{85}"),
        "answered an error: no \u{fffd}[31minput\u{fffd}\nWrite 日本語.\u{fffd}"
    );
}

#[test]
fn a_long_answered_error_is_cut_between_characters() {
    let limit = "é".repeat(SHOWN_ANSWER_CHARS);
    assert_eq!(answer_text(&limit), format!("answered an error: {limit}"));
    assert_eq!(
        answer_text(&format!("{limit}é")),
        format!("answered an error: {limit}…")
    );
}

/// A log line keeps its tabs, thus the text of a load error keeps them too.
#[test]
fn a_load_error_shows_the_tabs_of_its_log_and_no_other_control_character() {
    let load = LoadProblem::Start {
        failure: CallFailure::Exit,
        log: vec![LogLine {
            source: LogSource::Stderr,
            text: "a\tb \u{1b}[31m日本語\n".to_owned(),
        }],
    };
    let fact = CallFailure::Exit.to_string();
    assert_eq!(
        load.to_string(),
        format!(
            "its component does not start: it {fact} The last lines of its log are: \
             `a\tb \u{fffd}[31m日本語\u{fffd}`.{TELL_THE_AUTHOR}"
        )
    );
}

#[test]
fn a_load_error_tells_if_the_same_files_can_load_later() {
    let manifest = Manifest::parse(
        r#"{"name": "fixture", "version": "1.2.3", "type": "filter",
            "description": "A fixture.", "entry": "./plugin.wasm"}"#,
    )
    .expect("the manifest is valid");
    let start = |failure| LoadProblem::Start {
        failure,
        log: Vec::new(),
    };
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let plugin = |problem| LoadError::Plugin {
        plugin: manifest.name().clone(),
        version: manifest.version().clone(),
        problem: Box::new(problem),
    };
    let rows = [
        (
            plugin(start(CallFailure::Deadline {
                limit: Duration::from_secs(5),
            })),
            true,
        ),
        (plugin(start(CallFailure::Thread(denied()))), true),
        (plugin(start(CallFailure::HostPanic)), true),
        (
            plugin(LoadProblem::Read {
                path: PathBuf::from("plugin.wasm"),
                source: denied(),
            }),
            true,
        ),
        (
            plugin(start(CallFailure::Trap("unreachable".to_owned()))),
            false,
        ),
        (plugin(start(CallFailure::Fuel { limit: 1000 })), false),
        (
            plugin(LoadProblem::NoExport {
                plugin_type: PluginType::Filter,
            }),
            false,
        ),
        (
            LoadError::Manifest(ManifestError::Size {
                path: PathBuf::from("plugin.json"),
                limit: 1,
            }),
            false,
        ),
    ];
    for (error, expected) in rows {
        assert_eq!(error.can_go_away(), expected, "{error}");
    }
}
