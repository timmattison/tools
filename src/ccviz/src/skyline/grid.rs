//! The grid of a skyline: the place and the height of the column of each day.
//!
//! [`Grid::new`] is a pure function. It has no clock, and it reads no file.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use clap::ValueEnum;

use crate::layout::float;

/// The height of the column of the largest value, in millimeters.
pub const FULL_HEIGHT: f64 = 30.0;
/// The smallest height of a column, in millimeters. It is one layer of a
/// usual 3D print.
///
/// A height that rounds to 0 gives no column, and each day with a value must
/// have one.
pub const LEAST_HEIGHT: f64 = 0.2;
/// The count of the rows of the grid.
const DAYS_OF_A_WEEK: u32 = 7;

/// How a value becomes a height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Scale {
    /// In proportion to the square root of the value. A small day stays visible beside a large one
    Sqrt,
    /// In proportion to the value
    Linear,
}

impl Scale {
    /// The height of the column of `value`, when `largest` is the largest value.
    fn height(self, value: u64, largest: u64) -> f64 {
        let part = float(value) / float(largest);
        let part = match self {
            Self::Sqrt => part.sqrt(),
            Self::Linear => part,
        };
        (part * FULL_HEIGHT).clamp(LEAST_HEIGHT, FULL_HEIGHT)
    }
}

/// A year of four digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Year {
    number: i32,
    first: NaiveDate,
    last: NaiveDate,
}

impl Year {
    /// The year `number`. `None` when the number does not have four digits.
    #[must_use]
    pub fn new(number: i32) -> Option<Self> {
        if !(1000..=9999).contains(&number) {
            return None;
        }
        Some(Self {
            number,
            first: NaiveDate::from_ymd_opt(number, 1, 1)?,
            last: NaiveDate::from_ymd_opt(number, 12, 31)?,
        })
    }

    /// The number of the year.
    #[must_use]
    pub fn number(self) -> i32 {
        self.number
    }

    /// Each day of the year with its place in the grid, which is
    /// 7 * week + day of the week.
    fn places(self) -> impl Iterator<Item = (NaiveDate, u32)> {
        let days = self
            .first
            .iter_days()
            .take_while(move |day| *day <= self.last);
        days.zip(self.first.weekday().num_days_from_monday()..)
    }
}

/// The column of one day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Day {
    /// The week of the year, from 0. A week starts on a Monday, and the first
    /// week holds 1 January.
    pub week: u32,
    /// The day of the week, from 0 for a Monday.
    pub weekday: u32,
    /// The height in millimeters, from [`LEAST_HEIGHT`] to [`FULL_HEIGHT`].
    pub height: f64,
}

/// No day of the year has a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("no day of the year has a value")]
pub struct EmptyYear;

/// The columns of one year.
///
/// Only [`Grid::new`] makes a grid, thus each grid has a column, and each
/// height is in the limits of [`Day::height`].
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    year: Year,
    weeks: u32,
    days: Vec<Day>,
}

impl Grid {
    /// Puts the total of each day of `year` into the grid. A day with no total,
    /// or with the total 0, gets no column. The other years in `totals` have no
    /// effect.
    ///
    /// # Errors
    ///
    /// Returns [`EmptyYear`] when each day of the year has the value 0.
    pub fn new(
        year: Year,
        totals: &HashMap<NaiveDate, u64>,
        scale: Scale,
    ) -> Result<Self, EmptyYear> {
        let total = |day: &NaiveDate| totals.get(day).copied().filter(|total| *total > 0);
        let largest = year.places().filter_map(|(day, _)| total(&day)).max();
        let largest = largest.ok_or(EmptyYear)?;
        let days = year.places().filter_map(|(day, place)| {
            Some(Day {
                week: place / DAYS_OF_A_WEEK,
                weekday: place % DAYS_OF_A_WEEK,
                height: scale.height(total(&day)?, largest),
            })
        });
        let last_place = year.places().last().map_or(0, |(_, place)| place);
        Ok(Self {
            year,
            weeks: last_place / DAYS_OF_A_WEEK + 1,
            days: days.collect(),
        })
    }

    /// The year.
    #[must_use]
    pub fn year(&self) -> Year {
        self.year
    }

    /// The count of the weeks that hold a day of the year: 53 or 54.
    #[must_use]
    pub fn weeks(&self) -> u32 {
        self.weeks
    }

    /// The column of each day with a value, in the order of time.
    #[must_use]
    pub fn days(&self) -> &[Day] {
        &self.days
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const SCALES: [Scale; 2] = [Scale::Sqrt, Scale::Linear];

    fn year(number: i32) -> Year {
        Year::new(number).expect("a year of four digits")
    }

    fn date(text: &str) -> NaiveDate {
        text.parse().expect("a date")
    }

    fn grid(number: i32, totals: &[(&str, u64)], scale: Scale) -> Grid {
        let totals = totals.iter().map(|(day, total)| (date(day), *total));
        Grid::new(year(number), &totals.collect(), scale).expect("a day with a value")
    }

    /// The week and the day of the week of each column.
    fn places(grid: &Grid) -> Vec<(u32, u32)> {
        let days = grid.days().iter();
        days.map(|day| (day.week, day.weekday)).collect()
    }

    fn heights(grid: &Grid) -> Vec<f64> {
        grid.days().iter().map(|day| day.height).collect()
    }

    fn assert_heights(grid: &Grid, expected: &[f64]) {
        let heights = heights(grid);
        assert_eq!(heights.len(), expected.len(), "{heights:?}");
        for (height, expected) in heights.iter().zip(expected) {
            assert!((height - expected).abs() < 1e-9, "{heights:?}");
        }
    }

    /// A year with the value 1 on each day.
    fn full(number: i32) -> Grid {
        let first = date(&format!("{number}-01-01"));
        let totals = first
            .iter_days()
            .take(400)
            .map(|day| (day, 1))
            .collect::<HashMap<_, _>>();
        Grid::new(year(number), &totals, Scale::Sqrt).expect("a day with a value")
    }

    #[test]
    fn the_first_and_the_last_day_are_in_the_first_and_the_last_week() {
        // 1 January 2026 and 31 December 2026 are Thursdays.
        let grid = grid(2026, &[("2026-01-01", 1), ("2026-12-31", 1)], Scale::Sqrt);

        assert_eq!(grid.weeks(), 53);
        assert_eq!(places(&grid), [(0, 3), (52, 3)]);
    }

    #[test]
    fn a_monday_starts_a_new_week() {
        // 4 January 2026 is a Sunday.
        let grid = grid(2026, &[("2026-01-04", 1), ("2026-01-05", 1)], Scale::Sqrt);

        assert_eq!(places(&grid), [(0, 6), (1, 0)]);
    }

    #[test]
    fn a_leap_year_holds_each_of_its_366_days_one_time() {
        let grid = full(2028);

        let places = places(&grid);
        assert_eq!(places.len(), 366);
        assert_eq!(places.iter().collect::<HashSet<_>>().len(), 366);
        // 1 January 2028 is a Saturday, and 31 December 2028 is a Sunday.
        assert_eq!(places.first(), Some(&(0, 5)));
        assert_eq!(places.last(), Some(&(52, 6)));
        assert_eq!(grid.weeks(), 53);
    }

    #[test]
    fn a_year_has_365_days_and_a_leap_year_that_starts_on_a_sunday_has_54_weeks() {
        assert_eq!(full(2026).days().len(), 365);

        let grid = full(2012);

        assert_eq!(grid.weeks(), 54);
        assert_eq!(places(&grid).last(), Some(&(53, 0)));
    }

    #[test]
    fn a_day_with_no_value_and_a_day_of_a_different_year_have_no_column() {
        let totals = [
            ("2025-12-31", 900),
            ("2026-01-01", 0),
            ("2026-01-02", 4),
            ("2027-01-01", 900),
        ];

        for scale in SCALES {
            let grid = grid(2026, &totals, scale);

            assert_eq!(places(&grid), [(0, 4)]);
            // The largest value of a different year has no effect.
            assert_heights(&grid, &[FULL_HEIGHT]);
        }
    }

    #[test]
    fn a_scale_gives_the_height_and_the_largest_value_gets_the_full_height() {
        let totals = [("2026-01-01", 25), ("2026-01-02", 100), ("2026-01-03", 1)];

        assert_heights(&grid(2026, &totals, Scale::Sqrt), &[15.0, 30.0, 3.0]);
        assert_heights(&grid(2026, &totals, Scale::Linear), &[7.5, 30.0, 0.3]);
    }

    #[test]
    fn the_scales_give_the_same_order_of_heights() {
        let days = date("2026-01-01").iter_days().take(100);
        // 37 and 101 have no common factor, thus each value occurs one time.
        let values = (1_u64..).map(|index| index * 37 % 101 + 10);
        let totals: HashMap<_, _> = days.zip(values).collect();
        let order = |scale| {
            let grid = Grid::new(year(2026), &totals, scale).expect("a day with a value");
            let heights = heights(&grid);
            let mut order: Vec<usize> = (0..heights.len()).collect();
            order.sort_by(|left, right| {
                let height = |index: &usize| heights.get(*index).copied().unwrap_or(f64::NAN);
                height(left).total_cmp(&height(right))
            });
            order
        };

        let sqrt = order(Scale::Sqrt);

        assert_eq!(sqrt.len(), 100);
        assert_eq!(sqrt, order(Scale::Linear));
    }

    #[test]
    fn a_very_small_day_gets_the_smallest_height() {
        let totals = [("2026-01-01", 1), ("2026-01-02", 1_000_000_000)];

        for scale in SCALES {
            assert_heights(&grid(2026, &totals, scale), &[LEAST_HEIGHT, FULL_HEIGHT]);
        }
    }

    #[test]
    fn a_year_with_no_value_is_an_error() {
        for totals in [
            HashMap::new(),
            HashMap::from([(date("2026-06-01"), 0)]),
            HashMap::from([(date("2025-06-01"), 7)]),
        ] {
            for scale in SCALES {
                assert_eq!(Grid::new(year(2026), &totals, scale), Err(EmptyYear));
            }
        }
    }

    #[test]
    fn the_largest_number_does_not_cause_a_panic() {
        let totals = [("2026-01-01", u64::MAX), ("2026-01-02", u64::MAX - 1)];

        for scale in SCALES {
            assert_heights(&grid(2026, &totals, scale), &[FULL_HEIGHT, FULL_HEIGHT]);
        }
    }

    #[test]
    fn a_year_has_four_digits() {
        for number in [1000, 9999] {
            assert_eq!(Year::new(number).map(Year::number), Some(number));
        }
        for number in [i32::MIN, -2026, 0, 26, 999, 10_000, i32::MAX] {
            assert_eq!(Year::new(number), None);
        }
    }
}
