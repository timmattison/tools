//! Tests for the time map.

use super::*;

/// The largest difference that two times can have and still be the same time.
/// It is far below a microsecond, and far above the rounding of an `f64` time
/// of a recording.
const CLOSE: f64 = 1e-9;

fn map(knots: &[(f64, f64)]) -> TimeMap {
    TimeMap::from_knots(
        knots
            .iter()
            .map(|&(before, after)| Knot::new(before, after))
            .collect(),
    )
    .unwrap()
}

fn assert_near(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= CLOSE,
        "{what}: expected {expected}, got {actual}"
    );
}

/// Assert each pair: `map.project_to_rendered(before)` is `after`.
fn assert_forward(map: &TimeMap, pairs: &[(f64, f64)]) {
    for &(before, after) in pairs {
        assert_near(
            map.project_to_rendered(before),
            after,
            &format!("project_to_rendered({before})"),
        );
    }
}

/// Assert each pair: `map.rendered_to_project(after)` is `before`.
fn assert_backward(map: &TimeMap, pairs: &[(f64, f64)]) {
    for &(after, before) in pairs {
        assert_near(
            map.rendered_to_project(after),
            before,
            &format!("rendered_to_project({after})"),
        );
    }
}

// The rules of one map.

#[test]
fn a_map_with_no_knot_gives_each_time_as_it_gets_it() {
    let identity = TimeMap::identity();
    for time in [0.0, 0.1, 1.5, 1e6] {
        assert_eq!(identity.project_to_rendered(time).to_bits(), time.to_bits());
        assert_eq!(identity.rendered_to_project(time).to_bits(), time.to_bits());
    }
    assert!(identity.knots().is_empty());
}

#[test]
fn a_time_between_two_knots_moves_linearly() {
    let half = map(&[(0.0, 0.0), (10.0, 5.0)]);

    assert_forward(&half, &[(4.0, 2.0), (10.0, 5.0), (2.5, 1.25)]);
    assert_backward(&half, &[(2.0, 4.0), (5.0, 10.0), (1.25, 2.5)]);
}

#[test]
fn a_time_outside_the_knots_keeps_its_distance_from_the_nearest_knot() {
    let squeeze = map(&[(2.0, 2.0), (4.0, 3.0)]);

    assert_forward(&squeeze, &[(1.0, 1.0), (6.0, 5.0), (3.0, 2.5)]);
    assert_backward(&squeeze, &[(1.0, 1.0), (5.0, 6.0), (2.5, 3.0)]);
}

#[test]
fn a_time_at_a_knot_gives_the_time_of_the_knot_exactly() {
    let odd = map(&[(0.0, 0.0), (0.3, 0.1), (0.7, 0.9)]);

    assert_eq!(odd.project_to_rendered(0.3).to_bits(), 0.1_f64.to_bits());
    assert_eq!(odd.project_to_rendered(0.7).to_bits(), 0.9_f64.to_bits());
    assert_eq!(odd.rendered_to_project(0.1).to_bits(), 0.3_f64.to_bits());
    assert_eq!(odd.rendered_to_project(0.9).to_bits(), 0.7_f64.to_bits());
}

#[test]
fn a_time_inside_a_cut_maps_to_the_start_of_the_cut() {
    // The stretch from 2 s to 5 s is removed: each time in it goes to 2 s.
    let cut = map(&[(0.0, 0.0), (2.0, 2.0), (5.0, 2.0)]);

    assert_forward(
        &cut,
        &[(1.0, 1.0), (2.0, 2.0), (3.0, 2.0), (5.0, 2.0), (6.0, 3.0)],
    );
}

#[test]
fn the_time_of_a_cut_maps_back_to_the_start_of_the_removed_stretch() {
    let cut = map(&[(0.0, 0.0), (2.0, 2.0), (5.0, 2.0)]);

    assert_backward(&cut, &[(1.0, 1.0), (2.0, 2.0), (3.0, 6.0)]);
}

#[test]
fn a_cut_at_the_first_knot_maps_back_to_the_start_of_the_removed_stretch() {
    let cut = map(&[(0.0, 0.0), (4.0, 0.0)]);

    assert_backward(&cut, &[(0.0, 0.0), (1.0, 5.0)]);
    assert_forward(&cut, &[(0.0, 0.0), (2.0, 0.0), (5.0, 1.0)]);
}

#[test]
fn a_time_at_a_jump_goes_after_the_inserted_stretch() {
    // A pause of 3 s at 2 s: a time at 2 s plays after the pause.
    let jump = map(&[(0.0, 0.0), (2.0, 2.0), (2.0, 5.0)]);

    assert_forward(&jump, &[(1.5, 1.5), (2.0, 5.0), (3.0, 6.0)]);
}

#[test]
fn a_time_inside_an_inserted_stretch_maps_back_to_the_time_of_the_jump() {
    let jump = map(&[(0.0, 0.0), (2.0, 2.0), (2.0, 5.0)]);

    assert_backward(
        &jump,
        &[(1.5, 1.5), (2.0, 2.0), (3.5, 2.0), (5.0, 2.0), (6.0, 3.0)],
    );
}

#[test]
fn where_the_map_is_one_to_one_the_two_functions_undo_each_other() {
    let speeds = map(&[(0.0, 0.0), (1.0, 0.5), (4.0, 0.75), (4.5, 3.0), (9.0, 7.5)]);

    for step in 0..200 {
        let time = f64::from(step) * 0.061;
        let rendered = speeds.project_to_rendered(time);
        assert_near(
            speeds.rendered_to_project(rendered),
            time,
            "round trip from before",
        );
        let project = speeds.rendered_to_project(time);
        assert_near(
            speeds.project_to_rendered(project),
            time,
            "round trip from after",
        );
    }
}

#[test]
fn from_knots_gives_the_knots_back_in_order() {
    let knots = vec![
        Knot::new(0.0, 0.0),
        Knot::new(1.0, 2.0),
        Knot::new(3.0, 2.0),
    ];

    assert_eq!(
        TimeMap::from_knots(knots.clone()).unwrap().knots(),
        &knots[..]
    );
}

#[test]
fn from_knots_refuses_a_knot_that_is_not_finite() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for knot in [Knot::new(bad, 1.0), Knot::new(1.0, bad)] {
            let error = TimeMap::from_knots(vec![Knot::new(0.0, 0.0), knot]).unwrap_err();
            assert!(error.contains("not finite"), "{error}");
        }
    }
}

#[test]
fn from_knots_refuses_a_knot_whose_time_before_comes_before_the_knot_before_it() {
    let error = TimeMap::from_knots(vec![Knot::new(2.0, 2.0), Knot::new(1.0, 3.0)]).unwrap_err();

    assert!(error.contains("comes before"), "{error}");
    assert!(error.contains("1 s"), "{error}");
}

#[test]
fn from_knots_refuses_a_knot_whose_time_after_comes_before_the_knot_before_it() {
    let error = TimeMap::from_knots(vec![Knot::new(1.0, 3.0), Knot::new(2.0, 2.0)]).unwrap_err();

    assert!(error.contains("comes before"), "{error}");
}

// The composition of two maps.

#[test]
fn then_with_the_identity_gives_the_same_times() {
    let speeds = map(&[(0.0, 0.0), (2.0, 1.0), (6.0, 5.0)]);

    for composed in [
        speeds.then(&TimeMap::identity()),
        TimeMap::identity().then(&speeds),
    ] {
        assert_forward(&composed, &[(1.0, 0.5), (4.0, 3.0), (8.0, 7.0)]);
    }
}

#[test]
fn then_applies_the_first_map_and_then_the_second() {
    // Half speed until 10 s, and then a cut from 1 s to 3 s of that result.
    let half = map(&[(0.0, 0.0), (10.0, 5.0)]);
    let cut = map(&[(0.0, 0.0), (1.0, 1.0), (3.0, 1.0)]);

    let composed = half.then(&cut);

    assert_forward(
        &composed,
        &[(1.0, 0.5), (2.0, 1.0), (4.0, 1.0), (6.0, 1.0), (8.0, 2.0)],
    );
    assert_backward(&composed, &[(0.5, 1.0), (1.0, 2.0), (2.0, 8.0)]);
}

#[test]
fn then_keeps_a_jump_of_the_second_map_inside_a_cut_of_the_first() {
    // The first map removes the stretch from 2 s to 4 s. The second puts a
    // pause of 5 s at 2 s, where the removed stretch went.
    let cut = map(&[(0.0, 0.0), (2.0, 2.0), (4.0, 2.0)]);
    let pause = map(&[(0.0, 0.0), (2.0, 2.0), (2.0, 7.0)]);

    let composed = cut.then(&pause);

    assert_forward(
        &composed,
        &[(1.5, 1.5), (2.0, 7.0), (3.0, 7.0), (4.0, 7.0), (5.0, 8.0)],
    );
    assert_backward(&composed, &[(1.5, 1.5), (4.0, 2.0), (7.0, 2.0), (8.0, 5.0)]);
}

#[test]
fn then_keeps_a_knot_of_the_second_map_inside_a_jump_of_the_first() {
    // A pause of 4 s at 1 s, and then double speed from 2 s of that result.
    let pause = map(&[(0.0, 0.0), (1.0, 1.0), (1.0, 5.0)]);
    let double = map(&[(0.0, 0.0), (2.0, 2.0), (10.0, 6.0)]);

    let composed = pause.then(&double);

    assert_forward(&composed, &[(0.5, 0.5), (1.0, 3.5), (3.0, 4.5), (6.0, 6.0)]);
    assert_backward(&composed, &[(2.0, 1.0), (3.5, 1.0), (4.5, 3.0)]);
}

#[test]
fn then_agrees_with_the_second_map_applied_to_the_first() {
    let first = map(&[
        (0.0, 0.0),
        (1.0, 0.25),
        (3.0, 0.25),
        (3.0, 2.0),
        (7.0, 4.0),
        (7.5, 9.0),
    ]);
    let second = map(&[
        (0.5, 0.5),
        (1.5, 3.0),
        (2.0, 3.0),
        (4.0, 3.5),
        (4.0, 6.0),
        (8.0, 7.0),
    ]);

    let composed = first.then(&second);

    for step in 0..400 {
        let time = f64::from(step) * 0.031;
        assert_near(
            composed.project_to_rendered(time),
            second.project_to_rendered(first.project_to_rendered(time)),
            &format!("composed at {time}"),
        );
    }
}

#[test]
fn then_gives_knots_in_order() {
    let first = map(&[(0.0, 0.0), (1.0, 2.0), (1.0, 3.0), (4.0, 3.0)]);
    let second = map(&[(0.0, 0.0), (2.5, 1.0), (2.5, 4.0), (6.0, 4.5)]);

    let composed = first.then(&second);

    for pair in composed.knots().windows(2) {
        let [a, b] = pair else { unreachable!() };
        assert!(
            a.before <= b.before && a.after <= b.after,
            "{a:?} then {b:?}"
        );
    }
    assert!(TimeMap::from_knots(composed.knots().to_vec()).is_ok());
}
