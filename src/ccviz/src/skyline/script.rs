//! The Sculta script of a skyline.
//!
//! [`script`] is a pure function. It gets only a [`Grid`], thus a script cannot
//! hold the name of a project, a path, or the text of a session.
//!
//! The front of the model has the smallest `y`. A week goes along `x`, and
//! Monday is the row at the back.

use std::fmt::{self, Write as _};

use crate::skyline::grid::{Day, Grid, FULL_HEIGHT};

/// The version of Sculta that the script is written for. The root
/// `package.json` pins the same version for the tests.
pub const SCULTA_VERSION: &str = "0.5.0";
/// The fixed part of the text on the front of the base. The font of Sculta has
/// only capital letters, and Sculta draws the small letters as capitals.
pub const TITLE: &str = "Claude Code";
/// The length of the base, in millimeters.
pub const BASE_LENGTH: f64 = 160.0;
/// The depth of the base, in millimeters. The room around the columns is then
/// the same on each side in a year of 54 weeks.
const BASE_DEPTH: f64 = 28.4;
/// The height of the base, in millimeters.
const BASE_HEIGHT: f64 = 10.0;
/// The part of a column that is inside the base, in millimeters. A column that
/// only touches the base can lose its contact when a number is rounded.
const ROOT: f64 = 1.0;
/// The distance between the centers of two columns, in millimeters.
const PITCH: f64 = 2.8;
/// The length of each side of a column, in millimeters. It is smaller than
/// [`PITCH`], because two columns that share only an edge are not a solid.
const SIDE: f64 = 2.4;
/// The row in the middle of a week, which is a Thursday.
const MIDDLE_WEEKDAY: f64 = 3.0;
/// The height of the letters, in millimeters.
const TEXT_HEIGHT: f64 = 6.0;
/// The part of the text that is in front of the base, in millimeters. The same
/// part is inside the base.
const TEXT_RAISE: f64 = 0.8;

const BASE_COLOR: Color = Color([0.16, 0.17, 0.19]);
const TEXT_COLOR: Color = Color([0.95, 0.95, 0.95]);
/// The color of a column with no height. The two ends have one hue, and the
/// color between them is in proportion to the height.
const LOW_COLOR: Color = Color([0.8, 0.89, 0.992]);
/// The color of a column with the full height.
const HIGH_COLOR: Color = Color([0.106, 0.392, 0.745]);

/// The end of each script: the union of the parts, and the checks of the solid.
const CLOSING_LINES: &str = r#"]
skyline = _base | add(_text) | add(_days)
assert grounded(skyline), "the model does not stand on the ground plane"
assert connected(skyline), "the model is not one connected solid"
"#;

/// The red, the green, and the blue of an sRGB color, from 0 to 1.
#[derive(Clone, Copy)]
struct Color([f64; 3]);

impl Color {
    /// The color of a column of `height` millimeters.
    fn of_height(height: f64) -> Self {
        let part = height / FULL_HEIGHT;
        let mut color = LOW_COLOR;
        for (channel, high) in color.0.iter_mut().zip(HIGH_COLOR.0) {
            *channel += (high - *channel) * part;
        }
        color
    }
}

/// The color as a tuple of the script.
impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self([red, green, blue]) = self;
        write!(f, "({red:.3}, {green:.3}, {blue:.3})")
    }
}

/// Gives the script of the model of `grid`. The same grid always gives the same
/// script, byte for byte.
///
/// The model is one solid: the base, the raised text on its front, and one box
/// for each day. The last lines are checks. When the solid does not stand on the
/// ground plane, or when one part does not touch the others, `sculta eval`
/// stops with exit code 3 and writes no model.
#[must_use]
pub fn script(grid: &Grid) -> String {
    let year = grid.year().number();
    let mut script = format!(
        r#"# One year of Claude Code activity, from ccviz skyline, for Sculta {SCULTA_VERSION}.
units("mm")
base_top = {BASE_HEIGHT}
root = {ROOT}
_base = box({BASE_LENGTH}, {BASE_DEPTH}, base_top, z0=0) | mat("base", color={BASE_COLOR})
_text = text3d("{TITLE} {year}", height={TEXT_HEIGHT}, depth={text_depth}) | rot(90, 0, 0) | align(x, center, 0) | align(z, center, base_top / 2) | align(y, max, {text_back:.3}) | mat("text", color={TEXT_COLOR})
# One box for each day with a value. A week goes along x, and Monday is at the back.
_days = [
"#,
        text_depth = 2.0 * TEXT_RAISE,
        text_back = TEXT_RAISE - BASE_DEPTH / 2.0,
    );
    let middle_week = f64::from(grid.weeks().saturating_sub(1)) / 2.0;
    for Day {
        week,
        weekday,
        height,
    } in grid.days()
    {
        // A write to a string cannot fail.
        let _ = writeln!(
            script,
            "  box({SIDE}, {SIDE}, {height:.3} + root, at=({x:.3}, {y:.3}, 0), \
             z0=base_top - root) | mat(\"day\", color={color}),",
            x = (f64::from(*week) - middle_week) * PITCH,
            y = (MIDDLE_WEEKDAY - f64::from(*weekday)) * PITCH,
            color = Color::of_height(*height),
        );
    }
    script.push_str(CLOSING_LINES);
    script
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "a wrong index in a test is a failure of that test"
)]
mod tests {
    use std::collections::HashMap;

    use chrono::NaiveDate;

    use super::*;
    use crate::skyline::grid::{Scale, Year, FULL_HEIGHT};

    /// The depth of the base, in millimeters.
    const DEPTH: f64 = 28.4;

    /// One box of the script: the numbers of its size and place, and its color.
    #[derive(Debug, PartialEq)]
    struct Column {
        width: f64,
        depth: f64,
        height: f64,
        x: f64,
        y: f64,
        color: [f64; 3],
    }

    /// Reads a line of a day. `None` when the line has a different form.
    fn column(line: &str) -> Option<Column> {
        let numbers = line
            .strip_prefix("  box(")?
            .strip_suffix(")),")?
            .replace(" + root, at=(", ", ")
            .replace("), z0=base_top - root) | mat(\"day\", color=(", ", ");
        let numbers: Vec<f64> = numbers
            .split(", ")
            .map(|number| number.parse().ok())
            .collect::<Option<_>>()?;
        let [width, depth, height, x, y, z, red, green, blue] = numbers[..] else {
            return None;
        };
        (z == 0.0).then_some(Column {
            width,
            depth,
            height,
            x,
            y,
            color: [red, green, blue],
        })
    }

    /// The box of each day of a script.
    fn columns(script: &str) -> Vec<Column> {
        script
            .lines()
            .filter(|line| line.starts_with("  "))
            .map(|line| column(line).unwrap_or_else(|| panic!("the line of a day: {line}")))
            .collect()
    }

    /// The grid of a year whose day `n` has the value `value(n)`, from 0.
    fn grid(number: i32, value: impl Fn(u64) -> u64) -> Grid {
        let year = Year::new(number).expect("a year of four digits");
        let first = NaiveDate::from_ymd_opt(number, 1, 1).expect("a date");
        let totals: HashMap<_, _> = first
            .iter_days()
            .zip(0..366)
            .map(|(day, index)| (day, value(index)))
            .collect();
        Grid::new(year, &totals, Scale::Sqrt).expect("a day with a value")
    }

    #[test]
    fn a_script_has_one_box_for_each_day_with_a_value() {
        // Each third day has no value.
        let grid = grid(2026, |index| index % 3);

        let columns = columns(&script(&grid));

        assert_eq!(columns.len(), 243);
        for (column, day) in columns.iter().zip(grid.days()) {
            assert!((column.height - day.height).abs() < 0.001, "{column:?}");
        }
    }

    #[test]
    fn a_script_holds_the_unit_the_text_and_the_year() {
        let script = script(&grid(2028, |index| index));

        assert!(script.lines().any(|line| line == "units(\"mm\")"));
        assert!(script.contains("text3d(\"Claude Code 2028\", "), "{script}");
        let union = "skyline = _base | add(_text) | add(_days)";
        assert!(script.lines().any(|line| line == union), "{script}");
        assert!(script.contains(SCULTA_VERSION), "{script}");
    }

    #[test]
    fn the_base_is_160_mm_long_and_no_column_is_above_30_mm() {
        let script = script(&grid(2026, |index| index * index));

        assert!(script.contains("_base = box(160, 28.4, "), "{script}");
        let heights = columns(&script).into_iter().map(|column| column.height);
        assert_eq!(heights.reduce(f64::max), Some(FULL_HEIGHT));
    }

    #[test]
    fn each_column_is_on_the_base_and_touches_no_other_column() {
        // The second year has 54 weeks, which is the most.
        for number in [2026, 2012] {
            let columns = columns(&script(&grid(number, |index| index + 1)));

            assert!(columns.len() >= 365);
            let mut sides = [f64::INFINITY; 4];
            for (index, one) in columns.iter().enumerate() {
                let room = [
                    BASE_LENGTH / 2.0 + one.x - one.width / 2.0,
                    BASE_LENGTH / 2.0 - one.x - one.width / 2.0,
                    DEPTH / 2.0 + one.y - one.depth / 2.0,
                    DEPTH / 2.0 - one.y - one.depth / 2.0,
                ];
                for (side, room) in sides.iter_mut().zip(room) {
                    *side = side.min(room);
                }
                for other in columns.iter().skip(index + 1) {
                    let gap_x = (one.x - other.x).abs() - one.width;
                    let gap_y = (one.y - other.y).abs() - one.depth;
                    assert!(gap_x.max(gap_y) > 0.3, "{one:?} and {other:?}");
                }
            }
            // The columns are in the center of the base.
            let [left, right, front, back] = sides;
            assert!(left > 4.0 && (left - right).abs() < 0.01, "{sides:?}");
            assert!(front > 4.0 && (front - back).abs() < 0.01, "{sides:?}");
        }
    }

    #[test]
    fn a_week_goes_along_x_and_monday_is_at_the_back() {
        // 1 January 2026 is a Thursday, and 5 January is a Monday.
        let columns = columns(&script(&grid(2026, |index| u64::from(index < 5))));

        let [thursday, friday, _, sunday, monday] = &columns[..] else {
            panic!("5 days: {columns:?}");
        };
        assert!(friday.y < thursday.y && sunday.y < friday.y);
        assert!(thursday.x.total_cmp(&sunday.x).is_eq());
        assert!(monday.x > sunday.x && monday.y > thursday.y);
    }

    #[test]
    fn the_color_of_a_column_is_in_proportion_to_its_height() {
        let columns = columns(&script(&grid(2026, |index| index * index)));

        // The columns have the heights 1/364, 2/364 and so on, of the full height.
        let [first, .., last] = &columns[..] else {
            panic!("columns: {columns:?}");
        };
        for column in &columns {
            let part = (column.height - first.height) / (last.height - first.height);
            for ((color, low), high) in column.color.iter().zip(first.color).zip(last.color) {
                let expected = low + (high - low) * part;
                assert!((color - expected).abs() < 0.002, "{column:?}");
                assert!((0.0..=1.0).contains(color), "{column:?}");
            }
        }
        let change = |index: usize| last.color[index] - first.color[index];
        assert!(change(0).abs() > 0.3, "{first:?} and {last:?}");
    }

    #[test]
    fn a_script_ends_with_the_checks_of_the_solid() {
        let script = script(&grid(2026, |index| index));

        let mut lines = script.lines().rev();
        let connected = lines.next().unwrap_or_default();
        let grounded = lines.next().unwrap_or_default();
        assert!(connected.starts_with("assert connected(skyline), "));
        assert!(grounded.starts_with("assert grounded(skyline), "));
        assert!(script.ends_with('\n'));
    }

    #[test]
    fn the_same_grid_gives_the_same_bytes() {
        // Each call makes a map of its own, which has its own order.
        let make = || script(&grid(2026, |index| index * 7919 % 1000));

        let script = make();

        assert!(!script.is_empty());
        assert_eq!(script, make());
    }
}
