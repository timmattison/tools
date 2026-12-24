//! The geometry of a stream graph, from "Stacked Graphs - Geometry &
//! Aesthetics" by Lee Byron and Martin Wattenberg (2008).
//!
//! [`layout`] is a pure function. It has no clock and it reads no file. Its
//! unit is the unit of the table, and the page puts it on the scale of the
//! screen.

use crate::table::Table;

/// The place of each layer of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    bands: Vec<Band>,
    lowest: f64,
    highest: f64,
}

/// The place of one layer. The lower edge of a band is the upper edge of the
/// band before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    /// The index of the layer in the table.
    pub layer: usize,
    /// The lower edge at each bucket.
    pub lower: Vec<f64>,
    /// The upper edge at each bucket.
    pub upper: Vec<f64>,
}

impl Layout {
    /// The bands, from the lowest to the highest.
    #[must_use]
    pub fn bands(&self) -> &[Band] {
        &self.bands
    }

    /// The lowest point of the graph.
    #[must_use]
    pub fn lowest(&self) -> f64 {
        self.lowest
    }

    /// The highest point of the graph. It is always above
    /// [`Layout::lowest`].
    #[must_use]
    pub fn highest(&self) -> f64 {
        self.highest
    }
}

/// The table holds no value above 0, thus the graph has no height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("each value of the table is 0")]
pub struct FlatTable;

/// Gives the lower and the upper edge of each layer at each bucket.
///
/// The baseline is the "wiggle" baseline: at each bucket, it makes the sum of
/// the squared slopes of all of the edges smallest. The layers with the
/// earliest peak are in the middle.
///
/// # Errors
///
/// Returns [`FlatTable`] when no value of the table is above 0.
pub fn layout(_table: &Table) -> Result<Layout, FlatTable> {
    Ok(Layout {
        bands: Vec::new(),
        lowest: 0.0,
        highest: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Layer;
    use chrono::{Days, NaiveDate};

    /// A table with one layer for each row of `values`.
    fn table(values: &[&[u64]]) -> Table {
        let first = NaiveDate::from_ymd_opt(2026, 12, 1).expect("a date");
        let buckets = values.first().map_or(0, |row| row.len());
        Table::new(
            (0..)
                .map(|day| first + Days::new(day))
                .take(buckets)
                .collect(),
            values
                .iter()
                .enumerate()
                .map(|(index, row)| Layer {
                    name: format!("layer {index}"),
                    is_rest: false,
                    values: row.to_vec(),
                })
                .collect(),
        )
        .expect("each row has the same length")
    }

    /// Five layers that rise and fall at different times.
    fn five_layers() -> Table {
        table(&[
            &[0, 0, 3, 9, 2, 0],
            &[7, 1, 0, 0, 0, 5],
            &[2, 8, 2, 2, 2, 2],
            &[0, 0, 0, 0, 1, 0],
            &[40, 30, 20, 30, 40, 50],
        ])
    }

    /// The indexes of the layers, from the lowest to the highest.
    fn order(layout: &Layout) -> Vec<usize> {
        layout.bands().iter().map(|band| band.layer).collect()
    }

    /// Each edge of the graph, from the lowest to the highest.
    fn edges(layout: &Layout) -> Vec<Vec<f64>> {
        let baseline = layout.bands().first().map(|band| band.lower.clone());
        baseline
            .into_iter()
            .chain(layout.bands().iter().map(|band| band.upper.clone()))
            .collect()
    }

    /// The sum of the squared slopes of `edges` between two buckets, when the
    /// whole graph moves up by `shift` at the second bucket.
    fn wiggle(edges: &[Vec<f64>], second: usize, shift: f64) -> f64 {
        edges
            .iter()
            .map(|edge| (edge[second] + shift - edge[second - 1]).powi(2))
            .sum()
    }

    fn assert_close(left: f64, right: f64) {
        assert!((left - right).abs() < 1e-9, "{left} is not {right}");
    }

    #[test]
    fn the_baseline_of_a_small_table_is_the_one_computed_by_hand() {
        // The baseline of n layers is -1/(n+1) * sum((n-i+1) * f_i), with i = 1
        // for the lowest layer. Here n is 2:
        //
        //     bucket 0: -(2 * 4 + 1 * 1) / 3 = -3
        //     bucket 1: -(2 * 1 + 1 * 4) / 3 = -2
        let result = layout(&table(&[&[4, 1], &[1, 4]])).expect("a layout");

        assert_eq!(
            result.bands(),
            [
                Band {
                    layer: 0,
                    lower: vec![-3.0, -2.0],
                    upper: vec![1.0, -1.0],
                },
                Band {
                    layer: 1,
                    lower: vec![1.0, -1.0],
                    upper: vec![2.0, 3.0],
                },
            ]
        );
        assert_close(result.lowest(), -3.0);
        assert_close(result.highest(), 3.0);
    }

    #[test]
    fn no_other_baseline_has_a_smaller_sum_of_squared_slopes() {
        let layout = layout(&five_layers()).expect("a layout");
        let edges = edges(&layout);

        assert_eq!(edges.len(), 6);
        for second in 1..6 {
            let smallest = wiggle(&edges, second, 0.0);
            for shift in [-1.0, -0.01, 0.01, 1.0] {
                assert!(
                    wiggle(&edges, second, shift) > smallest,
                    "a shift of {shift} at bucket {second}"
                );
            }
        }
    }

    #[test]
    #[expect(
        clippy::cast_precision_loss,
        reason = "each value of the table is a small number"
    )]
    fn the_thickness_of_each_layer_is_its_value_at_each_bucket() {
        let table = five_layers();
        let layout = layout(&table).expect("a layout");

        assert_eq!(layout.bands().len(), 5);
        for band in layout.bands() {
            for (bucket, value) in table.layers()[band.layer].values.iter().enumerate() {
                assert_close(band.upper[bucket] - band.lower[bucket], *value as f64);
            }
        }
    }

    #[test]
    fn the_layers_have_no_gap_and_do_not_overlap() {
        let layout = layout(&five_layers()).expect("a layout");

        let mut layers = order(&layout);
        layers.sort_unstable();
        assert_eq!(layers, [0, 1, 2, 3, 4]);
        for pair in layout.bands().windows(2) {
            assert_eq!(pair[0].upper, pair[1].lower);
        }
        for band in layout.bands() {
            for (lower, upper) in band.lower.iter().zip(&band.upper) {
                assert!(lower <= upper);
                assert!((layout.lowest()..=layout.highest()).contains(lower));
                assert!((layout.lowest()..=layout.highest()).contains(upper));
            }
        }
    }

    #[test]
    fn the_layers_with_the_earliest_peak_are_in_the_middle() {
        // The peaks are at the buckets 3, 0, 2, and 1.
        let result = layout(&table(&[
            &[1, 1, 1, 9],
            &[9, 1, 1, 1],
            &[1, 1, 9, 1],
            &[1, 9, 1, 1],
        ]))
        .expect("a layout");

        assert_eq!(order(&result), [2, 1, 3, 0]);
    }

    #[test]
    fn a_large_layer_does_not_push_the_others_to_its_own_side() {
        // The peaks are at the buckets 0, 1, 2, and 3. The first layer is as
        // large as the other three together, thus they go on its other side.
        let result = layout(&table(&[
            &[90, 1, 1, 1],
            &[0, 9, 0, 0],
            &[0, 0, 9, 0],
            &[0, 0, 0, 9],
        ]))
        .expect("a layout");

        assert_eq!(order(&result), [0, 1, 2, 3]);
    }

    #[test]
    fn one_layer_and_one_bucket_each_give_a_layout() {
        let one_layer = layout(&table(&[&[2, 4]])).expect("a layout");
        let one_bucket = layout(&table(&[&[2], &[4]])).expect("a layout");

        assert_eq!(edges(&one_layer), [[-1.0, -2.0], [1.0, 2.0]]);
        assert_eq!(edges(&one_bucket).len(), 3);
        assert_close(one_bucket.highest() - one_bucket.lowest(), 6.0);
    }

    #[test]
    fn a_table_with_no_value_above_zero_is_an_error() {
        for values in [
            [[0, 0].as_slice(), &[0, 0]].as_slice(),
            &[[].as_slice()],
            &[],
        ] {
            assert_eq!(layout(&table(values)), Err(FlatTable), "{values:?}");
        }
    }

    #[test]
    fn the_largest_values_give_a_finite_layout() {
        let result = layout(&table(&[&[u64::MAX, 0], &[u64::MAX, u64::MAX]])).expect("a layout");

        assert!(result.highest().is_finite() && result.lowest().is_finite());
        assert!(result.highest() > result.lowest());
    }

    #[test]
    fn the_same_table_always_gives_the_same_layout() {
        let first = layout(&five_layers()).expect("a layout");

        for _ in 0..20 {
            assert_eq!(layout(&five_layers()), Ok(first.clone()));
        }
    }
}
