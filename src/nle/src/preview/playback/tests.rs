use super::*;
use crate::pipeline::Knot;

/// A time that the test states as a number.
fn secs(value: f64) -> Seconds {
    Seconds::new(value).expect("a valid time")
}

/// The time of one frame of the preview, in seconds.
fn frame() -> f64 {
    1.0 / f64::from(FRAMES_PER_SECOND)
}

#[test]
fn advance_inside_the_timeline_adds_the_elapsed_time() {
    let (next, ended) = advance(
        secs(1.0),
        Duration::from_millis(500),
        Rate::FORWARD,
        secs(10.0),
    );
    assert_eq!(next, secs(1.5));
    assert!(!ended);
}

#[test]
fn advance_exactly_to_the_end_ends_playback() {
    let (next, ended) = advance(
        secs(9.5),
        Duration::from_millis(500),
        Rate::FORWARD,
        secs(10.0),
    );
    assert_eq!(next, secs(10.0));
    assert!(ended);
}

#[test]
fn advance_past_the_end_holds_the_playhead_at_the_end() {
    let (next, ended) = advance(secs(9.0), Duration::from_secs(5), Rate::FORWARD, secs(10.0));
    assert_eq!(next, secs(10.0));
    assert!(ended);
}

#[test]
fn advance_on_an_empty_timeline_ends_at_zero() {
    let (next, ended) = advance(
        Seconds::ZERO,
        Duration::from_millis(33),
        Rate::FORWARD,
        Seconds::ZERO,
    );
    assert_eq!(next, Seconds::ZERO);
    assert!(ended);
}

#[test]
fn advance_with_an_enormous_elapsed_time_does_not_panic() {
    let fastest = Rate::FORWARD.forward().forward().forward();
    let (next, ended) = advance(secs(1.0), Duration::MAX, fastest, secs(10.0));
    assert_eq!(next, secs(10.0));
    assert!(ended);
    let fastest_back = Rate::REVERSE.reverse().reverse().reverse();
    let (next, ended) = advance(secs(1.0), Duration::MAX, fastest_back, secs(10.0));
    assert_eq!(next, Seconds::ZERO);
    assert!(ended);
}

#[test]
fn advance_at_twice_the_speed_moves_two_times_the_elapsed_time() {
    let (next, ended) = advance(
        secs(1.0),
        Duration::from_millis(500),
        Rate::FORWARD.forward(),
        secs(10.0),
    );
    assert_eq!(next, secs(2.0));
    assert!(!ended);
}

#[test]
fn advance_back_takes_the_elapsed_time_away() {
    let (next, ended) = advance(
        secs(3.0),
        Duration::from_millis(500),
        Rate::REVERSE,
        secs(10.0),
    );
    assert_eq!(next, secs(2.5));
    assert!(!ended);
}

#[test]
fn advance_back_past_the_start_stops_at_zero() {
    let (next, ended) = advance(
        secs(0.25),
        Duration::from_millis(500),
        Rate::REVERSE,
        secs(10.0),
    );
    assert_eq!(next, Seconds::ZERO);
    assert!(ended);
}

#[test]
fn advance_back_from_past_the_end_starts_at_the_end() {
    let (next, ended) = advance(
        secs(12.0),
        Duration::from_millis(500),
        Rate::REVERSE,
        secs(10.0),
    );
    assert_eq!(next, secs(9.5));
    assert!(!ended);
}

#[test]
fn advance_at_a_pause_keeps_the_playhead_and_stops() {
    let (next, ended) = advance(
        secs(3.0),
        Duration::from_millis(500),
        Rate::PAUSED,
        secs(10.0),
    );
    assert_eq!(next, secs(3.0));
    assert!(ended);
}

#[test]
fn a_press_of_l_plays_forward_at_the_normal_speed() {
    assert_eq!(Rate::PAUSED.forward(), Rate::FORWARD);
    assert!((Rate::FORWARD.factor() - 1.0).abs() < f64::EPSILON);
}

#[test]
fn each_more_press_of_l_doubles_the_speed_up_to_8_times() {
    let mut rate = Rate::PAUSED;
    let mut factors = Vec::new();
    for _ in 0..5 {
        rate = rate.forward();
        factors.push(rate.factor());
    }
    assert_eq!(factors, [1.0, 2.0, 4.0, 8.0, 8.0]);
}

#[test]
fn each_more_press_of_j_doubles_the_speed_back_up_to_8_times() {
    let mut rate = Rate::PAUSED;
    let mut factors = Vec::new();
    for _ in 0..5 {
        rate = rate.reverse();
        factors.push(rate.factor());
    }
    assert_eq!(factors, [-1.0, -2.0, -4.0, -8.0, -8.0]);
}

#[test]
fn l_during_playback_back_plays_forward_at_the_normal_speed() {
    let fast_back = Rate::REVERSE.reverse();
    assert_eq!(fast_back.forward(), Rate::FORWARD);
}

#[test]
fn j_during_forward_playback_plays_back_at_the_normal_speed() {
    let fast = Rate::FORWARD.forward();
    assert_eq!(fast.reverse(), Rate::REVERSE);
}

#[test]
fn only_a_pause_is_not_playing() {
    assert!(!Rate::PAUSED.is_playing());
    assert!(Rate::default() == Rate::PAUSED);
    assert!(Rate::FORWARD.is_playing());
    assert!(Rate::REVERSE.is_playing());
    assert!(Rate::PAUSED.factor().abs() < f64::EPSILON);
}

#[test]
fn the_frame_interval_is_one_frame_of_the_preview() {
    let interval = FRAME_INTERVAL.as_secs_f64();
    assert!((interval - frame()).abs() < 1e-8, "{interval}");
}

#[test]
fn a_step_forward_adds_one_frame() {
    let next = step_frame(secs(1.0), true, secs(10.0));
    assert!((next.get() - (1.0 + frame())).abs() < 1e-12, "{next:?}");
}

#[test]
fn a_step_back_takes_one_frame_away() {
    let next = step_frame(secs(1.0), false, secs(10.0));
    assert!((next.get() - (1.0 - frame())).abs() < 1e-12, "{next:?}");
}

#[test]
fn a_step_stays_from_zero_to_the_end() {
    assert_eq!(step_frame(secs(0.01), false, secs(10.0)), Seconds::ZERO);
    assert_eq!(step_frame(secs(9.99), true, secs(10.0)), secs(10.0));
    assert_eq!(step_frame(secs(12.0), true, secs(10.0)), secs(10.0));
}

#[test]
fn play_from_the_middle_keeps_the_playhead() {
    assert_eq!(play_from(secs(3.0), secs(10.0)), secs(3.0));
}

#[test]
fn play_from_the_end_starts_at_the_beginning() {
    assert_eq!(play_from(secs(10.0), secs(10.0)), Seconds::ZERO);
}

#[test]
fn play_from_past_the_end_starts_at_the_beginning() {
    assert_eq!(play_from(secs(12.0), secs(10.0)), Seconds::ZERO);
}

/// A time map through the knots `(before, after)`.
fn map(knots: &[(f64, f64)]) -> Arc<TimeMap> {
    let knots = knots
        .iter()
        .map(|&(before, after)| Knot::new(before, after))
        .collect();
    Arc::new(TimeMap::from_knots(knots).expect("valid knots"))
}

/// The map of a speed of 2 on the first ten seconds.
fn twice_as_fast() -> Arc<TimeMap> {
    map(&[(0.0, 0.0), (10.0, 5.0)])
}

/// The map of a pause of 3 s that the render inserts at 2 s.
fn pause_at_two() -> Arc<TimeMap> {
    map(&[(2.0, 2.0), (2.0, 5.0)])
}

/// The map of a cut of the project time from 5 s to 10 s.
fn cut_five_to_ten() -> Arc<TimeMap> {
    map(&[(5.0, 5.0), (10.0, 5.0)])
}

/// Asserts that two times are the same within the rounding of the maps.
fn assert_time(got: Seconds, expected: f64) {
    assert!(
        (got.get() - expected).abs() < 1e-9,
        "expected {expected}, got {got:?}"
    );
}

#[test]
fn a_playhead_at_a_rendered_time_shows_the_project_time_of_its_map() {
    let playhead = Playhead::at_rendered(secs(2.0), twice_as_fast());
    assert_time(playhead.project(), 4.0);
    assert_time(playhead.rendered_on(&twice_as_fast()), 2.0);
}

#[test]
fn a_playhead_at_a_project_time_seeks_the_rendered_time_of_its_map() {
    let playhead = Playhead::at_project(secs(4.0), twice_as_fast(), secs(55.0));
    assert_time(playhead.project(), 4.0);
    assert_time(playhead.rendered_on(&twice_as_fast()), 2.0);
}

#[test]
fn a_playhead_at_a_project_time_past_the_end_seeks_the_end() {
    let playhead = Playhead::at_project(secs(70.0), Arc::new(TimeMap::identity()), secs(60.0));
    assert_time(playhead.project(), 70.0);
    assert_time(playhead.rendered_on(&Arc::new(TimeMap::identity())), 60.0);
}

#[test]
fn a_new_map_keeps_the_project_time_of_the_playhead() {
    let playhead = Playhead::at_rendered(secs(1.0), Arc::new(TimeMap::identity()));
    assert_time(playhead.rendered_on(&twice_as_fast()), 0.5);
    let back = Playhead::at_rendered(secs(0.5), twice_as_fast());
    assert_time(back.rendered_on(&Arc::new(TimeMap::identity())), 1.0);
}

#[test]
fn the_same_map_and_an_equal_map_keep_the_rendered_time() {
    // A time inside an inserted pause maps back to the time of the jump, and
    // forward again to the end of the pause. The same map must not move it.
    let pause = pause_at_two();
    let playhead = Playhead::at_rendered(secs(3.0), Arc::clone(&pause));
    assert_time(playhead.rendered_on(&pause), 3.0);
    assert_time(playhead.rendered_on(&pause_at_two()), 3.0);
}

#[test]
fn a_project_time_inside_a_cut_keeps_its_place_on_the_timeline() {
    let playhead = Playhead::at_project(secs(7.0), cut_five_to_ten(), secs(55.0));
    assert_time(playhead.rendered_on(&cut_five_to_ten()), 5.0);
    assert_time(playhead.project(), 7.0);
    assert_time(playhead.rendered_on(&Arc::new(TimeMap::identity())), 7.0);
}

#[test]
fn the_default_playhead_is_at_zero_of_a_map_with_no_knot() {
    let playhead = Playhead::default();
    assert_eq!(playhead.project(), Seconds::ZERO);
    assert_eq!(
        playhead.rendered_on(&Arc::new(TimeMap::identity())),
        Seconds::ZERO
    );
}
