//! Tests of the texts of a metric. The tests of the run and of the panel are in
//! `ui/tests/plugins/analyzers.rs`.

use super::*;

#[test]
fn a_metric_shows_its_value_with_at_most_three_decimals_and_its_unit() {
    for (value, unit, text) in [
        (3.0, None, "3"),
        (4.6, Some("s"), "4.6 s"),
        // The difference of two times has an error of rounding.
        (0.1 + 0.2, Some("s"), "0.3 s"),
        (1234.56789, Some("文字/s"), "1234.568 文字/s"),
        (-2.0006, None, "-2.001"),
        (0.0, Some("%"), "0 %"),
        (-0.0, None, "0"),
        // Three decimals show zero for this value, and it is not zero.
        (0.00012, None, "1.2e-4"),
        (-3e300, Some("B"), "-3e300 B"),
        (f64::MAX, None, "1.7976931348623157e308"),
    ] {
        let metric = Metric {
            name: "name".to_owned(),
            value,
            unit: unit.map(str::to_owned),
        };
        assert_eq!(metric_text(&metric), text, "{value}");
    }
}
