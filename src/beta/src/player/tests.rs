//! Tests of the playback, with no terminal and no real clock.

use std::time::Duration;

use crossterm::event::KeyCode;

use super::Player;
use crate::{Event, EventType, Recording};

/// The size of the recording of each test.
const COLUMNS: u16 = 20;
const ROWS: u16 = 4;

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
    Player::new(recording(events), 1.0, is_paused)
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
    let mut player = Player::new(recording, 1.0, false);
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
