//! Tests of the playback, with no terminal and no real clock.

use std::time::Duration;

use crossterm::event::KeyCode;
use termstate::{Cell, ColorSource, TerminalState, TerminalTheme};
use termvideo::annotation::{
    Annotation, AnnotationPosition, AnnotationStyle, AnnotationTransition, Highlight,
    HighlightAnnotation, TextAnnotation,
};
use termvideo::{Event, EventType};

use super::Player;
use crate::Recording;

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
        zooms: Vec::new(),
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

/// Decision D-863-1: `beta play` does not draw a highlight. Thus a recording
/// that has only highlights needs no emulator, and the player writes its bytes.
#[test]
fn a_recording_with_only_highlights_plays_its_raw_bytes() {
    let mut recording = recording(vec![output(0.0, "\u{1b}[31ma")]);
    recording.annotations = vec![Annotation::Highlight(HighlightAnnotation {
        start: 0.0,
        duration: 5.0,
        highlight: Highlight::Rows {
            first_row: 0,
            last_row: 1,
        },
        transition: AnnotationTransition::Instant,
    })];
    let mut player = Player::new(recording, 1.0, false, EXACT_VIEWER).expect("a player");
    assert_eq!(drawn(&mut player), "\u{1b}[31ma");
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
fn note(text: &str, position: AnnotationPosition) -> TextAnnotation {
    TextAnnotation {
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

/// `notes` as the annotations of a recording.
fn texts(notes: Vec<TextAnnotation>) -> Vec<Annotation> {
    notes.into_iter().map(Annotation::Text).collect()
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
    fn new(size: (u16, u16), screen: &str, notes: Vec<TextAnnotation>) -> Self {
        let mut recording = recording(vec![output(0.0, screen), output(10.0, "")]);
        recording.annotations = texts(notes);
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
    recording.annotations = texts(vec![note("HI", over(0, 0))]);
    let mut viewer = Viewer::of(EXACT_VIEWER, recording);

    viewer.play_to(2.0);
    assert_eq!(viewer.rows()[0], "HIw!");

    viewer.play_to(3.0);
    assert_eq!(viewer.rows()[0], "new!");
    assert_eq!(viewer.cell(0, 0).fg_source, ColorSource::Base(1));
}

/// `note` with a fade of `seconds`.
fn faded(note: TextAnnotation, seconds: f64) -> TextAnnotation {
    TextAnnotation {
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
fn rows_before_and_during(size: (u16, u16), notes: Vec<TextAnnotation>) -> [Vec<String>; 2] {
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
    let mut short = note("X", over(3, 0));
    short.duration = 1.0;
    recording.annotations = texts(vec![note("HI", over(0, 0)), short]);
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
    recording.annotations = texts(vec![note("HI", over(0, 0))]);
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

    // A terminal with no room puts the annotation back over the recording.
    viewer.terminal = TerminalState::new(COLUMNS.into(), ROWS.into(), TerminalTheme::auto());
    viewer.player.resize(EXACT_VIEWER);
    viewer.draw();

    assert_eq!(
        viewer.rows(),
        owned(&["aaaaaaaaaupaaaaaaaaa", B_ROW, C_ROW, D_ROW])
    );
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
    recording.annotations = texts(vec![
        note("up", AnnotationPosition::Above),
        note("HI", over(7, 7)),
        note("below", AnnotationPosition::Below),
    ]);
    let mut viewer = Viewer::of((10, 4), recording);

    viewer.play_to(2.0);

    // The recording has no row, thus the overlay goes over the text below.
    assert_eq!(viewer.rows(), owned(&["up", "HIlow", "", ""]));
}

// The tests below hold rules that the draw from the emulator already gives.

/// A viewer of [`FULL_SCREEN`] with the annotation `HI` over the first cell.
fn viewer_of_hi() -> Viewer {
    Viewer::new(EXACT_VIEWER, FULL_SCREEN, vec![note("HI", over(0, 0))])
}

const HI_ROW: &str = "HIaaaaaaaaaaaaaaaaaa";

#[test]
fn a_pause_keeps_the_annotation_on_the_screen() {
    let mut viewer = viewer_of_hi();
    viewer.play_to(2.0);
    viewer.press(KeyCode::Char(' '));

    viewer.player.advance(Duration::from_secs(60));
    viewer.draw();
    assert_eq!(viewer.rows()[0], HI_ROW);

    viewer.press(KeyCode::Char(' '));
    viewer.play_to(3.0);
    assert_eq!(viewer.rows()[0], A_ROW);
}

#[test]
fn a_seek_shows_the_annotations_of_its_time() {
    let mut viewer = viewer_of_hi();
    viewer.play_to(2.0);

    viewer.press(KeyCode::Right);
    assert_eq!(viewer.rows(), full_rows(), "at 7 s");
    viewer.press(KeyCode::Left);
    assert_eq!(viewer.rows()[0], HI_ROW, "at 2 s");
    assert_eq!(viewer.rows()[1..], full_rows()[1..], "at 2 s");
    viewer.press(KeyCode::Left);
    assert_eq!(viewer.rows(), full_rows(), "at 0 s");
}

#[test]
fn a_seek_back_shows_the_screen_before_a_later_output() {
    let mut recording = recording(vec![
        output(0.0, "first"),
        output(4.0, "\u{1b}[2J\u{1b}[Hsecond"),
        output(10.0, ""),
    ]);
    recording.annotations = texts(vec![note("HI", over(1, 0))]);
    let mut viewer = Viewer::of(EXACT_VIEWER, recording);
    viewer.play_to(7.0);
    assert_eq!(viewer.rows()[..2], owned(&["second", ""]));

    viewer.press(KeyCode::Left);

    assert_eq!(viewer.rows()[..2], owned(&["first", "HI"]));
}

#[test]
fn a_change_of_speed_moves_the_annotations_too() {
    let mut viewer = viewer_of_hi();
    viewer.press(KeyCode::Up);

    // One real second is now 1.5 s of the recording.
    for (seconds, expected) in [(1, HI_ROW), (1, A_ROW)] {
        viewer.player.advance(Duration::from_secs(seconds));
        viewer.draw();
        assert_eq!(viewer.rows()[0], expected, "at {} s", viewer.player.time);
    }
}

#[test]
fn the_cursor_is_at_its_place_in_the_recording_and_hides_under_an_annotation() {
    let notes = vec![
        note("up", AnnotationPosition::Above),
        note("HI", over(0, 3)),
    ];
    let mut viewer = Viewer::new((30, 6), "text", notes);
    assert!(viewer.terminal.is_cursor_visible());
    assert_eq!(viewer.terminal.get_cursor_position(), (4, 1));

    viewer.play_to(2.0);
    assert!(!viewer.terminal.is_cursor_visible());

    viewer.play_to(3.0);
    assert!(viewer.terminal.is_cursor_visible());
    assert_eq!(viewer.terminal.get_cursor_position(), (4, 1));
}

#[test]
fn a_cursor_that_the_recording_hides_stays_hidden() {
    let viewer = Viewer::new(
        EXACT_VIEWER,
        "text\u{1b}[?25l",
        vec![note("HI", over(3, 0))],
    );

    assert!(!viewer.terminal.is_cursor_visible());
}

#[test]
fn a_color_that_is_not_rrggbb_gives_the_default_text_color_or_no_box() {
    let mut no_box = note("H I", over(0, 0));
    no_box.style.background = String::from("yellow");
    let mut no_text_color = note("H I", over(1, 0));
    no_text_color.style.foreground = String::from("#fff");
    let screen = "\u{1b}[44mabcdef\r\nabcdef";
    let mut viewer = Viewer::new(EXACT_VIEWER, screen, vec![no_box, no_text_color]);

    viewer.play_to(2.0);

    // The space of a text with no box shows the cell under it.
    assert_eq!(viewer.rows()[..2], owned(&["HbIdef", "H Idef"]));
    assert_eq!(viewer.colors(0, 0), (NOTE_FOREGROUND, ColorSource::Base(4)));
    assert_eq!(viewer.colors(1, 0), (ColorSource::Default, NOTE_BACKGROUND));
}

#[test]
fn a_text_with_no_color_gets_the_text_color_that_the_recording_sets() {
    let mut no_text_color = note("HI", over(0, 0));
    no_text_color.style.foreground = String::from("#fff");
    let screen = "\u{1b}]10;#010203\u{7}abc";
    let mut viewer = Viewer::new(EXACT_VIEWER, screen, vec![no_text_color]);

    viewer.play_to(2.0);

    let text = ColorSource::Rgb(1, 2, 3);
    assert_eq!(viewer.colors(0, 0), (text, NOTE_BACKGROUND));
}

#[test]
fn a_text_with_no_box_keeps_the_background_that_a_reverse_cell_shows() {
    let mut no_box = note("HI", over(0, 0));
    no_box.style.background = String::from("none");
    let mut viewer = Viewer::new(EXACT_VIEWER, "\u{1b}[7;32;44mabc", vec![no_box]);

    viewer.play_to(2.0);

    // A reverse cell shows its text color as its background.
    assert_eq!(viewer.rows()[0], "HIc");
    assert_eq!(viewer.colors(0, 0), (ColorSource::Base(2), NOTE_FOREGROUND));
    assert!(viewer.cell(0, 0).reverse);
}

#[test]
fn the_font_scale_and_the_corner_radius_do_not_change_the_cells() {
    let mut large = note("Hi you", over(1, 5));
    large.style.font_scale = 4.0;
    large.style.corner_radius = 2.0;
    let rows = |note| {
        let [_, during] = rows_before_and_during(EXACT_VIEWER, vec![note]);
        during
    };

    assert_eq!(rows(large), rows(note("Hi you", over(1, 5))));
}

#[test]
fn a_long_text_wraps_at_the_right_edge_of_the_recording() {
    let notes = vec![note("one two three", over(0, 12))];

    let [_, during] = rows_before_and_during((40, ROWS), notes);

    assert_eq!(
        during,
        owned(&["aaaaaaaaaaaaone twoa", "bbbbbbbbbbbbthree  b", C_ROW, D_ROW])
    );
}

#[test]
fn an_overlay_outside_the_recording_goes_to_its_last_cell() {
    let [_, during] = rows_before_and_during((30, 6), vec![note("X", over(90, 90))]);

    assert_eq!(during[3], "dddddddddddddddddddX");
}

#[test]
fn a_wide_character_keeps_its_two_cells() {
    let screen = "日本語日本語";
    let notes = vec![note("é日", over(0, 1)), note("X", over(0, 6))];
    let mut viewer = Viewer::new(EXACT_VIEWER, screen, notes);

    viewer.player.advance(Duration::from_secs(2));
    let bytes = drawn(&mut viewer.player);
    viewer.terminal.process_output(&bytes).expect("a feed");

    // The player writes the blank after the X itself. The emulator also blanks
    // the half that a write cuts off, thus its rows do not show who did it.
    assert!(bytes.contains("X\u{1b}[0m "), "{bytes:?}");
    // The annotations cover columns 1 to 3 and column 6: one half of each 日
    // and all of the first 本. A terminal cannot show the other halves.
    assert_eq!(viewer.rows()[0], " é日語X 本語");
    assert!(viewer.cell(0, 3).is_wide_continuation());

    viewer.play_to(3.0);
    assert_eq!(viewer.rows()[0], screen);
}

#[test]
fn an_overlay_goes_over_an_annotation_above() {
    let notes = vec![
        note("OVER", over(0, 8)),
        note("under", AnnotationPosition::Above),
    ];

    let [_, during] = rows_before_and_during(EXACT_VIEWER, notes);

    assert_eq!(during[0], "aaaaaaauOVERaaaaaaaa");
}

#[test]
fn a_small_viewer_shows_the_top_left_part_of_the_recording() {
    let notes = vec![
        note("up", AnnotationPosition::Above),
        note("down", AnnotationPosition::Below),
        note("far", over(3, 0)),
    ];

    let [before, during] = rows_before_and_during((8, 3), notes);

    assert_eq!(before, owned(&["aaaaaaaa", "bbbbbbbb", "cccccccc"]));
    assert_eq!(during, owned(&["aaaupaaa", "bbbbbbbb", "ccdowncc"]));
}

#[test]
fn a_text_with_more_lines_than_the_viewer_shows_its_first_lines() {
    let text = "1\n2\n3\n4\n5\n6";
    for position in [AnnotationPosition::Above, AnnotationPosition::Below] {
        let notes = vec![note(text, position.clone())];
        let [_, during] = rows_before_and_during(EXACT_VIEWER, notes);
        let digits: Vec<Option<char>> = during.iter().map(|row| row.chars().nth(9)).collect();
        assert_eq!(digits, ['1', '2', '3', '4'].map(Some), "{position:?}");
    }
}

#[test]
fn a_high_annotation_below_does_not_cover_an_annotation_above() {
    let notes = vec![
        note("1\n2\n3\n4\n5\n6", AnnotationPosition::Below),
        note("up", AnnotationPosition::Above),
    ];

    let [_, during] = rows_before_and_during((20, 5), notes);

    assert_eq!(during[..2], owned(&["         up", "aaaaaaaaa1aaaaaaaaaa"]));
}

#[test]
fn a_recording_whose_annotations_do_not_show_plays_its_raw_bytes() {
    let mut recording = recording(vec![output(0.0, "\u{1b}]0;title\u{7}a")]);
    let mut before_the_start = note("x", over(0, 0));
    before_the_start.start = -1.0;
    let mut no_time = note("x", over(0, 0));
    no_time.duration = 0.0;
    recording.annotations = texts(vec![before_the_start, no_time]);
    let mut player = Player::new(recording, 1.0, false, EXACT_VIEWER).expect("a player");

    assert_eq!(drawn(&mut player), "\u{1b}]0;title\u{7}a");
}

#[test]
fn a_draw_of_the_same_time_writes_nothing() {
    let mut viewer = viewer_of_hi();
    viewer.play_to(2.0);

    assert_eq!(drawn(&mut viewer.player), "");
}
