//! Tests of the playback, with no terminal and no real clock.

use std::time::Duration;

use crossterm::event::KeyCode;
use termstate::{Cell, ColorSource, TerminalState, TerminalTheme};

use super::Player;
use crate::{
    Annotation, AnnotationPosition, AnnotationStyle, AnnotationTransition, Event, EventType,
    Recording,
};

/// The size of the recording of each test.
const COLUMNS: u16 = 20;
const ROWS: u16 = 4;

/// The size of a viewer that has no room outside the recording.
const EXACT_VIEWER: (u16, u16) = (COLUMNS, ROWS);

/// An output event.
fn output(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_owned(),
    }
}

/// A recording of `events` that lasts 10 s.
fn recording(events: Vec<Event>) -> Recording {
    Recording {
        version: 2,
        width: COLUMNS,
        height: ROWS,
        timestamp: 0.0,
        duration: 10.0,
        command: String::from("sh"),
        title: String::from("t"),
        env: std::collections::HashMap::new(),
        events,
        chapters: Vec::new(),
        annotations: Vec::new(),
    }
}

/// The bytes of the next draw of `player`.
fn drawn(player: &mut Player) -> String {
    let mut bytes = Vec::new();
    player.draw(&mut bytes).expect("a write to a vector");
    String::from_utf8(bytes).expect("the player writes UTF-8")
}

/// Presses the key `code`, which must not end the playback.
fn press(player: &mut Player, code: KeyCode) {
    assert!(player.press(code).is_continue(), "{code:?} ends the player");
}

/// A player of a raw recording with an output at each of 0 s, 2 s, and 9 s.
fn raw_player(is_paused: bool) -> Player {
    let events = vec![output(0.0, "a"), output(2.0, "b"), output(9.0, "c")];
    Player::new(recording(events), 1.0, is_paused, EXACT_VIEWER).expect("a player")
}

#[test]
fn a_draw_writes_each_output_one_time() {
    let mut player = raw_player(false);

    assert_eq!(drawn(&mut player), "a");
    player.advance(Duration::from_secs(1));
    assert_eq!(drawn(&mut player), "");
    player.advance(Duration::from_secs(1));
    assert_eq!(drawn(&mut player), "b");
}

#[test]
fn a_pause_stops_the_clock() {
    let mut player = raw_player(true);
    drawn(&mut player);

    player.advance(Duration::from_secs(60));
    assert_eq!(drawn(&mut player), "");

    press(&mut player, KeyCode::Char(' '));
    player.advance(Duration::from_secs(2));
    assert_eq!(drawn(&mut player), "b");
}

#[test]
fn a_seek_back_clears_the_screen_and_replays_the_outputs() {
    let mut player = raw_player(true);
    press(&mut player, KeyCode::Right);
    assert_eq!(drawn(&mut player), "ab");

    press(&mut player, KeyCode::Left);

    assert_eq!(drawn(&mut player), "\u{1b}[2J\u{1b}[1;1Ha");
}

#[test]
fn a_seek_forward_stops_at_the_duration() {
    let mut player = raw_player(true);

    for expected in [5.0, 10.0, 10.0] {
        press(&mut player, KeyCode::Right);
        assert!((player.time - expected).abs() < f64::EPSILON);
    }
}

#[test]
fn a_seek_forward_after_the_duration_does_not_move_back() {
    let mut recording = recording(vec![output(20.0, "late")]);
    recording.duration = 3.0;
    let mut player = Player::new(recording, 1.0, false, EXACT_VIEWER).expect("a player");
    player.advance(Duration::from_secs(8));

    press(&mut player, KeyCode::Right);

    assert!((player.time - 8.0).abs() < f64::EPSILON);
}

#[test]
fn the_speed_changes_the_clock_and_has_limits() {
    let mut player = raw_player(false);
    for (key, presses, expected) in [
        (KeyCode::Up, 1, 1.5),
        (KeyCode::Up, 20, 10.0),
        (KeyCode::Down, 40, 0.1),
    ] {
        for _ in 0..presses {
            press(&mut player, key);
        }
        player.time = 0.0;
        player.advance(Duration::from_secs(1));
        assert!((player.time - expected).abs() < 1e-9, "{key:?} x{presses}");
    }
}

#[test]
fn a_paused_playback_waits_at_its_end() {
    let mut player = raw_player(true);
    press(&mut player, KeyCode::Right);
    press(&mut player, KeyCode::Right);
    drawn(&mut player);

    assert!(player.is_at_end());
    assert!(!player.is_complete());

    press(&mut player, KeyCode::Char(' '));
    assert!(player.is_complete());
}

#[test]
fn q_and_escape_end_the_playback() {
    for code in [KeyCode::Char('q'), KeyCode::Esc] {
        assert!(raw_player(false).press(code).is_break(), "{code:?}");
    }
}

/// The colors of each annotation of these tests, as the cells show them.
const NOTE_BACKGROUND: ColorSource = ColorSource::Rgb(200, 100, 50);
const NOTE_FOREGROUND: ColorSource = ColorSource::Rgb(20, 40, 60);

/// An annotation at `position` that shows from 1 s to 3 s with no fade.
fn note(text: &str, position: AnnotationPosition) -> Annotation {
    Annotation {
        start: 1.0,
        duration: 2.0,
        text: text.to_owned(),
        position,
        style: AnnotationStyle {
            background: String::from("#c86432"),
            foreground: String::from("#14283c"),
            font_scale: 1.0,
            corner_radius: 0.5,
        },
        transition: AnnotationTransition::Instant,
    }
}

/// The position over the cell at `row` and `column`.
fn over(row: u16, column: u16) -> AnnotationPosition {
    AnnotationPosition::Overlay { row, column }
}

/// A player with the terminal of its viewer, which reads each draw.
struct Viewer {
    player: Player,
    terminal: TerminalState,
}

impl Viewer {
    /// A viewer with a terminal of `size`, who plays a recording with the
    /// output `screen` at 0 s, a last output of nothing at 10 s, and `notes`.
    fn new(size: (u16, u16), screen: &str, notes: Vec<Annotation>) -> Self {
        let mut recording = recording(vec![output(0.0, screen), output(10.0, "")]);
        recording.annotations = notes;
        Self::of(size, recording)
    }

    /// A viewer with a terminal of `size`, who plays `recording`.
    fn of(size: (u16, u16), recording: Recording) -> Self {
        let mut terminal = TerminalState::new(size.0.into(), size.1.into(), TerminalTheme::auto());
        // The session of the alternate screen hides the cursor.
        terminal.process_output("\u{1b}[?25l").expect("a feed");
        let mut viewer = Self {
            player: Player::new(recording, 1.0, false, size).expect("a player"),
            terminal,
        };
        viewer.draw();
        viewer
    }

    /// Draws the current time on the terminal of the viewer.
    fn draw(&mut self) {
        let bytes = drawn(&mut self.player);
        self.terminal.process_output(&bytes).expect("a feed");
    }

    /// Plays up to `time`, and draws.
    fn play_to(&mut self, time: f64) {
        self.player
            .advance(Duration::from_secs_f64(time - self.player.time));
        self.draw();
    }

    /// Presses `code`, and draws.
    fn press(&mut self, code: KeyCode) {
        press(&mut self.player, code);
        self.draw();
    }

    /// The rows of the terminal of the viewer, with no blank at their ends.
    fn rows(&self) -> Vec<String> {
        self.terminal
            .get_grid()
            .iter()
            .map(|row| {
                let text: String = row
                    .iter()
                    .filter(|cell| !cell.is_wide_continuation())
                    .map(|cell| cell.ch)
                    .collect();
                text.trim_end().to_owned()
            })
            .collect()
    }

    /// The cell of the terminal of the viewer at `row` and `column`.
    fn cell(&self, row: usize, column: usize) -> &Cell {
        &self.terminal.get_grid()[row][column]
    }

    /// The colors of the cell at `row` and `column`: the text and its box.
    fn colors(&self, row: usize, column: usize) -> (ColorSource, ColorSource) {
        let cell = self.cell(row, column);
        (cell.fg_source, cell.bg_source)
    }
}

/// A screen that fills the recording.
const FULL_SCREEN: &str =
    "aaaaaaaaaaaaaaaaaaaabbbbbbbbbbbbbbbbbbbbccccccccccccccccccccdddddddddddddddddddd";

/// The rows of [`FULL_SCREEN`].
fn full_rows() -> Vec<String> {
    ["a", "b", "c", "d"].map(|ch| ch.repeat(20)).to_vec()
}

#[test]
fn an_overlay_shows_at_its_row_and_column_in_its_colors_and_the_cells_come_back() {
    let mut viewer = Viewer::new(EXACT_VIEWER, FULL_SCREEN, vec![note("Hi\nyou", over(1, 5))]);
    assert_eq!(viewer.rows(), full_rows());

    viewer.play_to(1.0);

    let mut expected = full_rows();
    expected[1] = String::from("bbbbbHi bbbbbbbbbbbb");
    expected[2] = String::from("cccccyoucccccccccccc");
    assert_eq!(viewer.rows(), expected);
    let default = (ColorSource::Default, ColorSource::Default);
    let note_colors = (NOTE_FOREGROUND, NOTE_BACKGROUND);
    // The box is as wide as the longest line.
    assert_eq!(
        [4, 5, 7, 8].map(|column| viewer.colors(1, column)),
        [default, note_colors, note_colors, default]
    );

    viewer.play_to(3.0);

    assert_eq!(viewer.rows(), full_rows());
    assert_eq!(viewer.colors(1, 5), default);
}

#[test]
fn the_output_under_an_overlay_shows_when_the_overlay_ends() {
    let mut recording = recording(vec![
        output(0.0, "old"),
        output(2.0, "\r\u{1b}[31mnew\u{1b}[0m!"),
        output(10.0, ""),
    ]);
    recording.annotations = vec![note("HI", over(0, 0))];
    let mut viewer = Viewer::of(EXACT_VIEWER, recording);

    viewer.play_to(2.0);
    assert_eq!(viewer.rows()[0], "HIw!");

    viewer.play_to(3.0);
    assert_eq!(viewer.rows()[0], "new!");
    assert_eq!(viewer.cell(0, 0).fg_source, ColorSource::Base(1));
}

/// `note` with a fade of `seconds`.
fn faded(note: Annotation, seconds: f64) -> Annotation {
    Annotation {
        transition: AnnotationTransition::Fade { seconds },
        ..note
    }
}

#[test]
fn a_fade_moves_the_two_colors_from_black() {
    let notes = vec![faded(note("Hi", over(0, 0)), 0.5)];
    let mut viewer = Viewer::new(EXACT_VIEWER, FULL_SCREEN, notes);

    for (time, foreground, background) in [
        (1.125, (5, 10, 15), (50, 25, 13)),
        (1.25, (10, 20, 30), (100, 50, 25)),
        (1.5, (20, 40, 60), (200, 100, 50)),
        (2.5, (20, 40, 60), (200, 100, 50)),
        (2.75, (10, 20, 30), (100, 50, 25)),
    ] {
        viewer.play_to(time);
        let rgb = |(red, green, blue)| ColorSource::Rgb(red, green, blue);
        assert_eq!(
            viewer.colors(0, 0),
            (rgb(foreground), rgb(background)),
            "at {time} s"
        );
        assert_eq!(viewer.rows()[0], "Hiaaaaaaaaaaaaaaaaaa", "at {time} s");
    }
}

#[test]
fn a_fade_lasts_at_most_half_the_annotation() {
    let notes = vec![faded(note("Hi", over(0, 0)), 60.0)];
    let mut viewer = Viewer::new(EXACT_VIEWER, FULL_SCREEN, notes);

    viewer.play_to(1.5);
    assert_eq!(viewer.colors(0, 0).1, ColorSource::Rgb(100, 50, 25));
    viewer.play_to(2.0);
    assert_eq!(viewer.colors(0, 0), (NOTE_FOREGROUND, NOTE_BACKGROUND));
}

#[test]
fn a_fade_moves_the_two_colors_from_the_background_of_the_recording() {
    let screen = "\u{1b}]11;#0000ff\u{7}text";
    let notes = vec![faded(note("Hi", over(0, 0)), 0.5)];
    let mut viewer = Viewer::new(EXACT_VIEWER, screen, notes);

    viewer.play_to(1.25);

    assert_eq!(
        viewer.colors(0, 0),
        (
            ColorSource::Rgb(10, 20, 158),
            ColorSource::Rgb(100, 50, 153)
        )
    );
}

/// The rows of `viewer` at 0 s, before each annotation, and at 2 s.
fn rows_before_and_during(size: (u16, u16), notes: Vec<Annotation>) -> [Vec<String>; 2] {
    let mut viewer = Viewer::new(size, FULL_SCREEN, notes);
    let before = viewer.rows();
    viewer.play_to(2.0);
    [before, viewer.rows()]
}

/// `rows` as strings that own their text.
fn owned(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| String::from(*row)).collect()
}

const A_ROW: &str = "aaaaaaaaaaaaaaaaaaaa";
const B_ROW: &str = "bbbbbbbbbbbbbbbbbbbb";
const C_ROW: &str = "cccccccccccccccccccc";
const D_ROW: &str = "dddddddddddddddddddd";

#[test]
fn an_annotation_above_or_below_goes_outside_the_recording_when_the_viewer_has_room() {
    let notes = vec![
        note("up", AnnotationPosition::Above),
        note("down\nlow", AnnotationPosition::Below),
    ];

    let [before, during] = rows_before_and_during((30, 8), notes);

    // The recording keeps its place when an annotation appears, and each text
    // is in the middle of the recording.
    assert_eq!(before, owned(&["", A_ROW, B_ROW, C_ROW, D_ROW, "", "", ""]));
    assert_eq!(
        during,
        owned(&[
            "         up",
            A_ROW,
            B_ROW,
            C_ROW,
            D_ROW,
            "        down",
            "        low",
            ""
        ])
    );
}

#[test]
fn an_annotation_above_or_below_goes_over_the_recording_when_the_viewer_has_no_room() {
    let notes = vec![
        note("up", AnnotationPosition::Above),
        note("down", AnnotationPosition::Below),
    ];

    let [before, during] = rows_before_and_during(EXACT_VIEWER, notes);

    assert_eq!(before, full_rows());
    assert_eq!(
        during,
        owned(&["aaaaaaaaaupaaaaaaaaa", B_ROW, C_ROW, "dddddddddowndddddddd"])
    );
}

#[test]
fn an_annotation_above_gets_the_room_before_an_annotation_below() {
    let notes = vec![
        note("down", AnnotationPosition::Below),
        note("up", AnnotationPosition::Above),
    ];

    let [_, during] = rows_before_and_during((20, 5), notes);

    assert_eq!(
        during,
        owned(&["         up", A_ROW, B_ROW, C_ROW, "dddddddddowndddddddd"])
    );
}

#[test]
fn each_annotation_that_has_room_goes_outside_the_recording() {
    // The viewer has room for one row, and one text above needs two.
    let mut later = note("one", AnnotationPosition::Above);
    later.start = 4.0;
    let notes = vec![note("one\ntwo", AnnotationPosition::Above), later];
    let mut viewer = Viewer::new((20, 5), FULL_SCREEN, notes);

    viewer.play_to(2.0);
    assert_eq!(
        viewer.rows(),
        owned(&[
            "",
            "aaaaaaaaoneaaaaaaaaa",
            "bbbbbbbbtwobbbbbbbbb",
            C_ROW,
            D_ROW
        ])
    );

    viewer.play_to(5.0);
    assert_eq!(
        viewer.rows(),
        owned(&["        one", A_ROW, B_ROW, C_ROW, D_ROW])
    );
}

#[test]
fn an_overlay_keeps_its_cell_when_the_recording_moves_down() {
    let notes = vec![
        note("up", AnnotationPosition::Above),
        note("HERE", over(1, 5)),
    ];

    let [_, during] = rows_before_and_during((20, 6), notes);

    assert_eq!(during[2], "bbbbbHEREbbbbbbbbbbb");
}

#[test]
fn the_playback_goes_on_after_the_last_event_until_the_last_annotation_ends() {
    let mut recording = recording(vec![output(0.0, "text")]);
    recording.annotations = vec![note("HI", over(0, 0)), note("X", over(3, 0))];
    recording.annotations[1].duration = 1.0;
    let mut viewer = Viewer::of(EXACT_VIEWER, recording);
    assert!(!viewer.player.is_complete());

    viewer.play_to(2.5);
    assert!(!viewer.player.is_complete());
    assert_eq!(viewer.rows()[0], "HIxt");

    viewer.play_to(3.0);
    assert!(viewer.player.is_complete());
    assert_eq!(viewer.rows()[0], "text");
}

#[test]
fn an_annotation_does_not_make_the_playback_longer_than_the_duration() {
    let mut recording = recording(vec![output(0.0, "text")]);
    recording.duration = 2.0;
    recording.annotations = vec![note("HI", over(0, 0))];
    let mut viewer = Viewer::of(EXACT_VIEWER, recording);

    viewer.play_to(1.5);
    assert!(!viewer.player.is_complete());
    viewer.play_to(2.0);
    assert!(viewer.player.is_complete());
}

#[test]
fn the_cells_show_the_default_colors_and_the_palette_that_the_recording_sets() {
    // The text red is entry 1 of the palette, and the box 200 is entry 200.
    let screen = "\u{1b}]10;#010203\u{7}\u{1b}]11;#040506\u{7}\u{1b}]4;1;#070809\u{7}\u{1b}]4;200;#0a0b0c\u{7}a\u{1b}[31mb\u{1b}[38;5;200mc\u{1b}[32;44md";
    let mut viewer = Viewer::new((30, ROWS), screen, vec![note("X", over(3, 0))]);
    let rgb = |red, green, blue| ColorSource::Rgb(red, green, blue);

    let (text, background) = (rgb(1, 2, 3), rgb(4, 5, 6));
    let expected = [
        (text, background),
        (rgb(7, 8, 9), background),
        (rgb(10, 11, 12), background),
        (ColorSource::Base(2), ColorSource::Base(4)),
        (text, background),
    ];
    assert_eq!(
        [0, 1, 2, 3, 4].map(|column| viewer.colors(0, column)),
        expected
    );
    // The cells outside the recording keep the colors of the viewer.
    let default = (ColorSource::Default, ColorSource::Default);
    assert_eq!(viewer.colors(0, 20), default);

    viewer.play_to(2.0);
    assert_eq!(viewer.colors(3, 0), (NOTE_FOREGROUND, NOTE_BACKGROUND));
}

#[test]
fn a_new_size_of_the_terminal_gives_a_new_layout() {
    let notes = vec![note("up", AnnotationPosition::Above)];
    let mut viewer = Viewer::new(EXACT_VIEWER, FULL_SCREEN, notes);
    viewer.play_to(2.0);
    assert_eq!(viewer.rows()[0], "aaaaaaaaaupaaaaaaaaa");

    // A resize can leave each text on the screen, thus the player clears it.
    let mut larger = TerminalState::new(30, 6, TerminalTheme::auto());
    larger
        .process_output(&"\u{1b}[7mz".repeat(30 * 6))
        .expect("a feed");
    viewer.terminal = larger;
    viewer.player.resize((30, 6));
    viewer.draw();

    assert_eq!(
        viewer.rows(),
        owned(&["         up", A_ROW, B_ROW, C_ROW, D_ROW, ""])
    );
    assert!(!viewer.cell(1, 0).reverse);
}

#[test]
fn a_new_size_of_the_terminal_does_not_change_a_raw_playback() {
    let mut player = raw_player(false);
    drawn(&mut player);

    player.resize((30, 6));

    assert_eq!(drawn(&mut player), "");
}

#[test]
fn a_recording_with_no_cells_plays_its_annotations() {
    let mut recording = recording(vec![output(0.0, "a\tb\r\n\u{1b}[5;5Hc")]);
    (recording.width, recording.height) = (0, 0);
    recording.annotations = vec![
        note("up", AnnotationPosition::Above),
        note("over", over(7, 7)),
        note("down", AnnotationPosition::Below),
    ];
    let mut viewer = Viewer::of((10, 4), recording);

    viewer.play_to(2.0);

    assert!(viewer.rows()[0].contains("up"), "{:?}", viewer.rows());
}
