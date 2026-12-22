//! The tests of `beta play` on a pseudo-terminal.
//!
//! No test depends on how fast the machine is. A test starts a playback that is
//! paused, or it waits for a text or for the end of the run. Each wait has a
//! deadline.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use childenv::InheritedGitEnvironment;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use tempfile::TempDir;
use termstate::{ColorSource, TerminalState, TerminalTheme};

/// The longest time that a wait takes. It is much longer than a run takes, also
/// on a busy machine.
const DEADLINE: Duration = Duration::from_secs(30);

/// The time between two reads of the state that a wait waits for.
const POLL: Duration = Duration::from_millis(10);

/// The time that a player that a resize starts gets to start, thus the test
/// finds that defect. A correct player does nothing in this time, thus the test
/// does not depend on the speed of the machine.
const START_BY_RESIZE: Duration = Duration::from_millis(200);

/// The last line that `beta play` prints before it waits for a key.
const START_PROMPT: &str = "Press any key to start...";

/// The sequence that enters the alternate screen, up to its last character.
/// The guard `repo_guards::alternate_screen` refuses the whole sequence in a
/// source file.
const ENTER_WITHOUT_FINAL: &str = "\u{1b}[?1049";

/// The sequence that leaves the alternate screen.
const LEAVE: &str = "\u{1b}[?1049l";

/// The key that moves the playback 5 s forward.
const RIGHT: &str = "\u{1b}[C";

/// The size of a pseudo-terminal of `columns` and `rows`.
fn pty_size((columns, rows): (u16, u16)) -> PtySize {
    PtySize {
        rows,
        cols: columns,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// One run of `beta play` on a pseudo-terminal.
struct Run {
    child: Box<dyn Child + Send + Sync>,
    keys: Box<dyn Write + Send>,
    /// The columns and the rows of the terminal.
    size: (u16, u16),
    /// Each byte that the terminal got.
    shown: Arc<Mutex<Vec<u8>>>,
    /// The master end of the terminal, which a resize uses. The terminal closes
    /// when it drops.
    terminal: Box<dyn MasterPty + Send>,
    /// The directory of the recording.
    _dir: TempDir,
}

impl Run {
    /// Starts `beta play` with `flags` for the recording `json`, on a terminal
    /// of `columns` and `rows`, and presses the key that starts the playback.
    fn start(json: &str, flags: &[&str], size: (u16, u16)) -> Self {
        let mut run = Self::open(json, flags, size);
        run.wait_for("the start prompt", |text| text.contains(START_PROMPT));
        run.press(" ");
        run
    }

    /// Starts `beta play` as [`start`](Self::start) does, and presses no key.
    fn open(json: &str, flags: &[&str], size: (u16, u16)) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path: PathBuf = dir.path().join("recording.json");
        std::fs::write(&path, json).expect("the recording is written");

        let pair = native_pty_system()
            .openpty(pty_size(size))
            .expect("a pseudo-terminal");
        #[expect(
            clippy::disallowed_methods,
            reason = "portable-pty has no entrance in childenv, so the loop below applies its rule by name"
        )]
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_beta"));
        for name in childenv::inherited_git_variables(InheritedGitEnvironment::ShedEverything) {
            command.env_remove(name);
        }
        command.env("TERM", "xterm-256color");
        command.arg("play");
        command.args(flags);
        command.arg(&path);
        let child = pair.slave.spawn_command(command).expect("beta starts");
        // The read below ends only when no slave end is open.
        drop(pair.slave);

        let mut output = pair.master.try_clone_reader().expect("a reader");
        let keys = pair.master.take_writer().expect("a writer");
        let shown = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&shown);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = output.read(&mut buffer) {
                let bytes = buffer.get(..count).unwrap_or_default();
                sink.lock().expect("no panic").extend_from_slice(bytes);
            }
        });

        Self {
            child,
            keys,
            size,
            shown,
            terminal: pair.master,
            _dir: dir,
        }
    }

    /// Gives the terminal a new size of `columns` and `rows`.
    fn resize(&mut self, size: (u16, u16)) {
        self.terminal.resize(pty_size(size)).expect("a resize");
        self.size = size;
    }

    /// Types `keys` into the terminal.
    fn press(&mut self, keys: &str) {
        self.keys.write_all(keys.as_bytes()).expect("a key press");
        self.keys.flush().expect("a key press");
    }

    /// The text that the terminal got up to now.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.shown.lock().expect("no panic")).into_owned()
    }

    /// The text that the playback wrote to the alternate screen up to now.
    fn playback(&self) -> String {
        let text = self.text();
        let after_entry = text
            .split_once(ENTER_WITHOUT_FINAL)
            .map_or("", |(_, rest)| rest.strip_prefix('h').unwrap_or(rest));
        after_entry
            .split_once(LEAVE)
            .map_or(after_entry, |(playback, _)| playback)
            .to_owned()
    }

    /// The rows that the alternate screen shows now, with no blank at the end
    /// of a row and no blank row at the end.
    fn rows(&self) -> Vec<String> {
        let (columns, rows) = self.size;
        let mut screen = TerminalState::new(columns.into(), rows.into(), TerminalTheme::auto());
        screen.process_output(&self.playback()).expect("a feed");
        let mut rows: Vec<String> = screen
            .get_grid()
            .iter()
            .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
            .map(|row| row.trim_end().to_owned())
            .collect();
        while rows.last().is_some_and(String::is_empty) {
            rows.pop();
        }
        rows
    }

    /// Waits until the alternate screen shows `expected`.
    fn wait_for_rows(&mut self, expected: &[&str]) {
        let start = Instant::now();
        while self.rows() != expected {
            assert!(
                start.elapsed() < DEADLINE,
                "the rows {expected:?} did not come. The screen shows {:?}",
                self.rows()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits until `is_there` accepts the text of the terminal.
    fn wait_for(&mut self, what: &str, is_there: impl Fn(&str) -> bool) {
        let start = Instant::now();
        while !is_there(&self.text()) {
            assert!(
                start.elapsed() < DEADLINE,
                "{what} did not come. The terminal got {:?}",
                self.text()
            );
            std::thread::sleep(POLL);
        }
    }
}

impl Drop for Run {
    /// Stops a run that a failed test left behind.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The JSON of a recording of 20 by 4 cells that lasts 10 s.
fn recording(events: &str, annotations: &str) -> String {
    format!(
        r#"{{"version":2,"width":20,"height":4,"timestamp":0.0,"duration":10.0,"command":"sh","title":"t","env":{{}},"events":{events},"annotations":{annotations}}}"#
    )
}

#[test]
fn a_recording_with_no_annotation_plays_its_raw_bytes() {
    // The emulator drops the title and the hyperlink, thus only a copy of the
    // bytes gives them.
    let json = recording(
        r#"[{"time":0.0,"type":"o","data":"\u001b]0;title\u0007a"},{"time":0.0,"type":"i","data":"typed"},{"time":0.01,"type":"o","data":"\u001b]8;;http://b.example\u0007b"}]"#,
        "[]",
    );
    let mut run = Run::start(&json, &[], (40, 10));

    run.wait_for("the end", |text| text.contains("Playback complete!"));

    let playback = run.playback();
    assert!(
        playback.contains("\u{1b}]0;title\u{7}a\u{1b}]8;;http://b.example\u{7}b"),
        "the bytes are not there: {playback:?}"
    );
}

#[test]
fn a_playback_that_moves_forward_past_its_last_event_ends() {
    let json = recording(
        r#"[{"time":0.0,"type":"o","data":"a"},{"time":9.9,"type":"o","data":"LAST"}]"#,
        "[]",
    );
    let mut run = Run::start(&json, &[], (40, 10));

    run.press(RIGHT);
    run.press(RIGHT);

    run.wait_for("the end", |text| text.contains("Playback complete!"));
    assert!(run.playback().contains("LAST"));
}

#[test]
fn a_paused_playback_shows_an_overlay_and_a_seek_puts_the_cells_back() {
    let json = recording(
        r#"[{"time":0.0,"type":"o","data":"a terminal\r\nwith text"},{"time":9.0,"type":"o","data":"!"}]"#,
        r##"[{"start":0.0,"duration":4.0,"text":"NOTE","position":{"kind":"overlay","row":1,"column":5},"style":{"background":"#ffd75f","foreground":"#1e1e1e","font_scale":1.0,"corner_radius":0.5},"transition":{"kind":"instant"}}]"##,
    );
    let mut run = Run::start(&json, &["--paused"], (40, 10));

    run.wait_for_rows(&["a terminal", "with NOTE"]);
    run.press(RIGHT);
    run.wait_for_rows(&["a terminal", "with text"]);

    run.press("q");
    run.wait_for("the status", |text| {
        text.contains("Playback stopped at 5.0s")
    });
}

#[test]
fn an_annotation_of_each_position_shows_at_its_time() {
    let note = |start: u8, text: &str, position: &str| {
        format!(
            r##"{{"start":{start}.0,"duration":4.0,"text":"{text}","position":{position},"style":{{"background":"#ffd75f","foreground":"#1e1e1e","font_scale":1.0,"corner_radius":0.5}},"transition":{{"kind":"instant"}}}}"##
        )
    };
    let annotations = [
        note(0, "ABOVE", r#"{"kind":"above"}"#),
        note(4, "NOTE", r#"{"kind":"overlay","row":1,"column":5}"#),
        note(8, "BELOW", r#"{"kind":"below"}"#),
    ];
    let json = recording(
        r#"[{"time":0.0,"type":"o","data":"a terminal\r\nwith text"},{"time":10.0,"type":"o","data":""}]"#,
        &format!("[{}]", annotations.join(",")),
    );
    let mut run = Run::start(&json, &["--paused"], (40, 10));

    // The blank row above the recording stays after the annotation in it ends,
    // thus the recording does not move.
    run.wait_for_rows(&["       ABOVE", "a terminal", "with text"]);
    run.press(RIGHT);
    run.wait_for_rows(&["", "a terminal", "with NOTE"]);
    run.press(RIGHT);
    run.wait_for_rows(&["", "a terminal", "with text", "", "", "       BELOW"]);
}

/// The JSON of an annotation above the terminal from 0 s to 1 s.
const NOTE_ABOVE: &str = r##"[{"start":0.0,"duration":1.0,"text":"NOTE","position":{"kind":"above"},"style":{"background":"#ffd75f","foreground":"#1e1e1e","font_scale":1.0,"corner_radius":0.5},"transition":{"kind":"instant"}}]"##;

#[test]
fn a_terminal_smaller_than_an_annotated_recording_gets_a_notice() {
    let notice = "The terminal is smaller than the recording";
    let events = r#"[{"time":0.0,"type":"o","data":"text"}]"#;
    for (annotations, size, expected) in [
        (NOTE_ABOVE, (19, 10), true),
        (NOTE_ABOVE, (40, 3), true),
        (NOTE_ABOVE, (20, 4), false),
        // Raw bytes do not go through the emulator, thus nothing cuts them.
        ("[]", (19, 3), false),
    ] {
        let mut run = Run::open(&recording(events, annotations), &[], size);

        run.wait_for("the start prompt", |text| text.contains(START_PROMPT));

        let text = run.text().replace("\r\n", " ");
        assert_eq!(text.contains(notice), expected, "{size:?}: {text}");
        assert_eq!(text.contains("at least 20x4"), expected, "{size:?}");
    }
}

#[test]
fn a_resize_at_the_start_prompt_does_not_start_the_playback() {
    let json = recording(
        r#"[{"time":0.0,"type":"o","data":"a terminal\r\nwith text"}]"#,
        NOTE_ABOVE,
    );
    let mut run = Run::open(&json, &["--paused"], (20, 4));
    run.wait_for("the start prompt", |text| text.contains(START_PROMPT));

    run.resize((40, 10));
    std::thread::sleep(START_BY_RESIZE);
    // This key starts the playback. A playback that the resize started ends
    // here, thus it does not answer the next key.
    run.press("q");

    run.wait_for_rows(&["        NOTE", "a terminal", "with text"]);
    run.press(RIGHT);
    run.wait_for_rows(&["", "a terminal", "with text"]);
}

#[test]
fn a_resize_during_the_playback_moves_the_annotations() {
    let json = recording(
        r#"[{"time":0.0,"type":"o","data":"a terminal\r\nwith text"}]"#,
        NOTE_ABOVE,
    );
    let mut run = Run::start(&json, &["--paused"], (40, 10));
    run.wait_for_rows(&["        NOTE", "a terminal", "with text"]);

    run.resize((20, 4));

    run.wait_for_rows(&["a terminNOTE", "with text"]);
}

#[test]
fn a_text_after_the_playback_has_the_default_colors() {
    let events = r#"[{"time":0.0,"type":"o","data":"\u001b[7;31mred"}]"#;
    for annotations in ["[]", NOTE_ABOVE] {
        let mut run = Run::start(&recording(events, annotations), &["--paused"], (40, 10));
        run.wait_for("the output", |text| text.contains("red"));
        run.press("q");
        run.wait_for("the status", |text| text.contains("Playback "));

        // A terminal can ignore the alternate screen, as the mosh server does.
        let mut screen = TerminalState::new(40, 10, TerminalTheme::auto());
        let bytes = run.playback() + "\r\nx";
        screen.process_output(&bytes).expect("a feed");
        let (_, row) = screen.get_cursor_position();
        let cell = &screen.get_grid()[row][0];
        let look = (cell.ch, cell.fg_source, cell.reverse);
        assert_eq!(look, ('x', ColorSource::Default, false), "{bytes:?}");
    }
}

#[test]
fn an_annotated_recording_with_too_many_cells_gives_an_error_before_the_start() {
    let json = recording("[]", NOTE_ABOVE)
        .replace(r#""width":20,"height":4"#, r#""width":2000,"height":1000"#);
    let mut run = Run::open(&json, &[], (40, 10));

    // The program can write the error in parts, thus the wait is for its end.
    run.wait_for("the error", |text| {
        text.contains("to play it without them") || text.contains(START_PROMPT)
    });

    let text = run.text();
    assert!(!text.contains(START_PROMPT), "the playback starts: {text}");
    // The lines before the error also show the size.
    let (_, error) = text.split_once("Error:").expect("an error");
    assert!(error.contains("2000x1000"), "{text}");
    assert!(error.contains("`width` and `height`"), "{text}");
}
