//! The HTML page of a stream graph.
//!
//! [`render`] gives one self-contained page. It holds the names of the layers,
//! the dates of the buckets, and numbers, and it asks the network for nothing.

use std::fmt::Write as _;

use chrono::{Datelike, Months, NaiveDate};
use minijinja::{context, Environment, Value};
use num_format::{Locale, ToFormattedString};

use crate::layout::{layout, Band, FlatTable};
use crate::table::{Bucket, Layer, Layers, Query, Table};

/// The template of the page.
const TEMPLATE: &str = include_str!("stream.html");
/// The name of the template. minijinja turns on its HTML escape only for a name
/// that ends in `.html`, `.htm`, or `.xml`. Thus the name of a layer cannot add
/// markup to the page.
const TEMPLATE_NAME: &str = "stream.html";

/// The size of the graph, in the units of its `viewBox`. The browser puts it on
/// the width of its window.
const WIDTH: f64 = 1600.0;
const HEIGHT: f64 = 640.0;
/// The space on the left and on the right. Half of a label of the time axis
/// goes into it.
const SIDE_MARGIN: f64 = 48.0;
const PLOT_LEFT: f64 = SIDE_MARGIN;
const PLOT_WIDTH: f64 = WIDTH - 2.0 * SIDE_MARGIN;
const PLOT_TOP: f64 = 8.0;
const PLOT_BOTTOM: f64 = HEIGHT - 32.0;
/// The baseline of the text of the time axis.
const LABEL_Y: f64 = HEIGHT - 10.0;

/// The colors of the layers, from the lowest layer to the highest.
///
/// The first 12 colors are the easiest to tell apart, thus a page with the
/// default `--top` has only these. The colors 13 to 24 and 25 to 36 have the
/// hues of the first 12 with a different lightness. After the last color, the
/// colors start again.
///
/// The colors were computed for the dark background. The smallest distance of
/// two neighbors in `OKLab` (times 100) is 19.8, and 11.4 with a color vision
/// deficiency (protanopia or deuteranopia). The last color and the first are
/// neighbors too. The smallest distance of any two colors is 8.1. In the first
/// 12 colors, these distances are 27.8, 14.5, and 15.1. The contrast of each
/// color with the background is 3:1 or more.
const PALETTE: [&str; 36] = [
    "#b775fe", "#11b3a4", "#f17119", "#0a7ca6", "#cc2631", "#6159e1", "#93690d", "#2aa1fe",
    "#ab37ab", "#aa9f18", "#f25ba8", "#0f9b23", "#852def", "#1c7269", "#fcd6b6", "#7ca4c0",
    "#fdae95", "#8f83b8", "#ffd403", "#b9dcfe", "#f82ef9", "#e3f799", "#a24e76", "#a7fb0f",
    "#686194", "#81ffe3", "#a24b38", "#5eddfe", "#bf7f7a", "#a0bcff", "#de9b52", "#1264fe",
    "#d59dbf", "#5e6b1f", "#fdb8e8", "#8cc376",
];
/// The color of the layer that holds the rest.
const REST_COLOR: &str = "#7d7d7d";

/// The most labels of the time axis. The label of the start is not in the count.
const MAX_MONTH_LABELS: usize = 14;
/// The steps between two labels of the time axis, in months.
const MONTH_STEPS: [usize; 9] = [1, 2, 3, 6, 12, 24, 60, 120, 240];
/// The smallest space between two labels of the time axis.
const MIN_LABEL_SPACE: f64 = 70.0;

/// The page cannot be made.
#[derive(Debug, thiserror::Error)]
pub enum PageError {
    /// The table has nothing to draw.
    #[error(transparent)]
    Flat(#[from] FlatTable),
    /// The template failed. This is a defect of `ccviz`.
    #[error("the template of the page failed: {0}")]
    Template(#[from] minijinja::Error),
}

/// Makes the page of `table`, which holds the answer to `query`.
///
/// # Errors
///
/// Returns [`PageError::Flat`] when no value of the table is above 0, and
/// [`PageError::Template`] when the template of the page has a defect.
pub fn render(table: &Table, query: &Query) -> Result<String, PageError> {
    let layout = layout(table)?;
    let (Some(first), Some(last)) = (table.buckets().first(), table.buckets().last()) else {
        return Err(FlatTable.into());
    };
    let height = layout.highest() - layout.lowest();
    // The y axis of SVG goes down.
    let y = |edge: f64| PLOT_TOP + (layout.highest() - edge) / height * (PLOT_BOTTOM - PLOT_TOP);

    let mut palette = PALETTE.iter().copied().cycle();
    let mut bands = Vec::new();
    let mut legend = Vec::new();
    for band in layout.bands() {
        let Some(layer) = table.layers().get(band.layer) else {
            continue;
        };
        let color = if layer.is_rest {
            REST_COLOR
        } else {
            palette.next().unwrap_or(REST_COLOR)
        };
        bands.push(context! {
            layer => band.layer,
            name => layer.name,
            color,
            values => spaced(&layer.values),
            path => band_path(band, y),
        });
        legend.push((band.layer, legend_entry(band.layer, layer, color)));
    }
    // The largest layer is the first entry of the legend, as in the table.
    legend.sort_by_key(|(index, _)| *index);
    let legend: Vec<Value> = legend.into_iter().map(|(_, entry)| entry).collect();

    let unit = query.layers.unit();
    let dimension = match query.layers {
        Layers::Projects(_) => "project",
        Layers::Models(_) => "model",
        Layers::Tools => "tool",
    };
    let (bucket, bucket_prefix) = match query.bucket {
        Bucket::Day => ("day", ""),
        Bucket::Week => ("week", "week of "),
    };
    let mut environment = Environment::new();
    environment.add_template(TEMPLATE_NAME, TEMPLATE)?;
    Ok(environment.get_template(TEMPLATE_NAME)?.render(context! {
        title => format!("Claude Code {unit} by {dimension}"),
        range => format!("one bucket for each {bucket}, {} to {}", table.days().start(), table.days().end()),
        width => WIDTH,
        height => HEIGHT,
        plot_left => PLOT_LEFT,
        plot_width => PLOT_WIDTH,
        plot_top => PLOT_TOP,
        plot_bottom => PLOT_BOTTOM,
        label_y => LABEL_Y,
        buckets => spaced(table.buckets()),
        bucket_prefix,
        unit,
        ticks => month_ticks(*table.days().start(), *first, *last),
        bands,
        legend,
    })?)
}

/// The entry of a layer in the legend.
fn legend_entry(index: usize, layer: &Layer, color: &str) -> Value {
    context! {
        layer => index,
        name => layer.name,
        color,
        total => layer.total().to_formatted_string(&Locale::en),
    }
}

/// The items with one space between them.
fn spaced<T: ToString>(items: &[T]) -> String {
    let items: Vec<String> = items.iter().map(ToString::to_string).collect();
    items.join(" ")
}

/// A number of the graph, in its units.
fn number(value: f64) -> String {
    format!("{value:.2}")
}

/// A count as a float.
fn count(value: usize) -> f64 {
    u32::try_from(value).map_or(f64::INFINITY, f64::from)
}

/// The labels of the time axis: one for the month of `start`, the first day of
/// the range, and one for the start of each month after it. A long range has a
/// label only for each second month, each third month, and so on.
///
/// `first` and `last` are the first and the last bucket. The label of `start` is
/// at `first`, which can be in the month before.
fn month_ticks(start: NaiveDate, first: NaiveDate, last: NaiveDate) -> Vec<Value> {
    let days = |date: NaiveDate| {
        let days = date.signed_duration_since(first).num_days();
        count(usize::try_from(days).unwrap_or(0))
    };
    // A range of one bucket has a width of 0 days.
    let x = |date| PLOT_LEFT + days(date) / days(last).max(1.0) * PLOT_WIDTH;

    let months: Vec<NaiveDate> = start
        .with_day(1)
        .into_iter()
        .flat_map(|month| (1..).map_while(move |step| month.checked_add_months(Months::new(step))))
        .take_while(|month| *month <= last)
        .collect();
    let step = MONTH_STEPS
        .into_iter()
        .find(|step| months.len() / step <= MAX_MONTH_LABELS)
        .unwrap_or(usize::MAX);
    let mut ticks: Vec<(f64, NaiveDate)> = months
        .into_iter()
        .filter(|month| {
            let years = usize::try_from(month.year()).unwrap_or(0);
            let month = usize::try_from(month.month0()).unwrap_or(0);
            (years * 12 + month) % step == 0
        })
        .map(|month| (x(month), month))
        .collect();
    let has_space = ticks
        .first()
        .is_none_or(|(next, _)| next - x(first) >= MIN_LABEL_SPACE);
    if has_space {
        ticks.insert(0, (x(first), start));
    }

    ticks
        .into_iter()
        .enumerate()
        .map(|(index, (x, date))| {
            let format = if index == 0 || date.month() == 1 {
                "%b %Y"
            } else {
                "%b"
            };
            context! {
                x => number(x),
                label => date.format(format).to_string(),
            }
        })
        .collect()
}

/// A point of the graph.
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

/// The closed path of a band: its upper edge from the left to the right, and
/// then its lower edge from the right to the left.
fn band_path(band: &Band, y: impl Fn(f64) -> f64) -> String {
    let edge = |values: &[f64]| -> Vec<Point> {
        match values {
            // One bucket has no width, thus its band is as wide as the graph.
            [value] => [PLOT_LEFT, PLOT_LEFT + PLOT_WIDTH]
                .map(|x| Point { x, y: y(*value) })
                .to_vec(),
            values => {
                let last = count(values.len().saturating_sub(1));
                values
                    .iter()
                    .enumerate()
                    .map(|(index, value)| Point {
                        x: PLOT_LEFT + count(index) / last * PLOT_WIDTH,
                        y: y(*value),
                    })
                    .collect()
            }
        }
    };
    let upper = edge(&band.upper);
    let mut lower = edge(&band.lower);
    lower.reverse();
    format!("M{}L{}Z", curve(&upper), curve(&lower))
}

/// A smooth curve through `points`, which have the same distance in x.
///
/// It is a monotone cubic curve with the slope 0 at each point, thus it is
/// always between the values of its two points. Each edge has the same shape
/// between two buckets, thus the thickness of a layer is also always between
/// its two values.
fn curve(points: &[Point]) -> String {
    let mut path = String::new();
    if let Some(start) = points.first() {
        path.push_str(&pair(start.x, start.y));
    }
    for ends in points.windows(2) {
        let [from, to] = ends else {
            continue;
        };
        let third = (to.x - from.x) / 3.0;
        // A write to a String does not fail.
        let _ = write!(
            path,
            "C{} {} {}",
            pair(from.x + third, from.y),
            pair(to.x - third, to.y),
            pair(to.x, to.y),
        );
    }
    path
}

/// The two numbers of a point in a path.
fn pair(x: f64, y: f64) -> String {
    format!("{},{}", number(x), number(y))
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "an index that is not in the page fails the test"
)]
mod tests {
    use super::*;
    use crate::table::{Measure, REST_NAME};
    use chrono::Days;
    use std::num::NonZeroUsize;

    const QUERY: Query = Query {
        layers: Layers::Projects(Measure::Messages),
        bucket: Bucket::Day,
        since: None,
        until: None,
        top: NonZeroUsize::MIN,
    };

    fn day(text: &str) -> NaiveDate {
        text.parse().expect("a date")
    }

    /// A table that starts on `first`, with one bucket for each `days` days.
    /// The layer with the name [`REST_NAME`] is the rest.
    fn table_from(first: &str, days: usize, layers: &[(&str, &[u64])]) -> Table {
        let buckets = layers.first().map_or(0, |(_, values)| values.len());
        // The range ends on the last day of the last bucket.
        let end = (buckets * days).saturating_sub(1);
        Table::new(
            day(first)..=day(first) + Days::new(end as u64),
            (0..)
                .step_by(days)
                .map(|offset| day(first) + Days::new(offset))
                .take(buckets)
                .collect(),
            layers
                .iter()
                .map(|(name, values)| Layer {
                    name: (*name).to_owned(),
                    is_rest: *name == REST_NAME,
                    values: values.to_vec(),
                })
                .collect(),
        )
        .expect("each layer has the same length")
    }

    fn table(layers: &[(&str, &[u64])]) -> Table {
        table_from("2026-11-28", 1, layers)
    }

    /// Three layers with steep changes, where a curve with no limit goes past
    /// its data.
    fn three_layers() -> Table {
        table(&[
            ("tools", &[0, 0, 900, 0, 0, 450, 900]),
            ("café 日本語", &[5, 5, 5, 700, 5, 5, 5]),
            (REST_NAME, &[1, 2, 4, 8, 16, 32, 64]),
        ])
    }

    fn page(table: &Table) -> String {
        render(table, &QUERY).expect("a page")
    }

    /// The value of `name` in each tag that starts with `tag`.
    fn attributes<'a>(page: &'a str, tag: &str, name: &str) -> Vec<&'a str> {
        let (tag, name) = (format!("<{tag}"), format!(" {name}=\""));
        page.split(tag.as_str())
            .skip(1)
            .filter_map(|rest| rest.split('>').next())
            .filter_map(|rest| rest.split(name.as_str()).nth(1))
            .filter_map(|rest| rest.split('"').next())
            .collect()
    }

    /// The path of each layer. A page with a different count of layers fails the
    /// test, thus no loop over the paths passes on an empty page.
    fn paths(page: &str, count: usize) -> Vec<&str> {
        let paths = attributes(page, "path", "d");
        assert_eq!(paths.len(), count, "{page}");
        paths
    }

    /// A point of a path.
    type Point = (f64, f64);

    /// One edge of a band: its first point, and then the two control points and
    /// the end of each curve.
    struct Edge {
        start: Point,
        curves: Vec<[Point; 3]>,
    }

    impl Edge {
        /// The points at the buckets.
        fn stops(&self) -> Vec<Point> {
            std::iter::once(self.start)
                .chain(self.curves.iter().map(|curve| curve[2]))
                .collect()
        }
    }

    /// The upper edge and the lower edge of a path of the form
    /// `M x,y C x,y x,y x,y ... L x,y C ... Z`.
    fn edges(path: &str) -> [Edge; 2] {
        let body = path
            .strip_prefix('M')
            .and_then(|path| path.strip_suffix('Z'))
            .unwrap_or_else(|| panic!("{path} is not closed"));
        let (upper, lower) = body.split_once('L').expect("a line to the lower edge");
        [upper, lower].map(|edge| {
            let mut parts = edge.split('C').map(|part| {
                part.split_whitespace()
                    .map(|point| {
                        let (x, y) = point.split_once(',').expect("a point");
                        (x.parse().expect("a number"), y.parse().expect("a number"))
                    })
                    .collect::<Vec<Point>>()
            });
            Edge {
                start: parts.next().expect("the first point")[0],
                curves: parts
                    .map(|part| part.try_into().expect("three points"))
                    .collect(),
            }
        })
    }

    #[test]
    fn the_page_holds_one_path_and_one_legend_entry_for_each_layer() {
        let page = page(&three_layers());

        assert!(page.starts_with("<!DOCTYPE html>"), "{page}");
        assert_eq!(page.matches("<path ").count(), 3);
        assert_eq!(page.matches("<li ").count(), 3);
        let mut names = attributes(&page, "path", "data-name");
        names.sort_unstable();
        assert_eq!(names, ["café 日本語", REST_NAME, "tools"]);
        for (name, total) in [
            ("tools", "2,250"),
            ("café 日本語", "730"),
            (REST_NAME, "127"),
        ] {
            let entry = page
                .split("<li ")
                .skip(1)
                .find(|entry| entry.contains(&format!(">{name}<")))
                .unwrap_or_else(|| panic!("no legend entry of {name}"));
            assert!(entry.contains(&format!(">{total}<")), "{entry}");
        }
    }

    #[test]
    fn the_legend_starts_with_the_largest_layer_and_not_with_the_lowest() {
        // The layer "small" has the earlier peak, thus it is the lowest layer.
        let page = page(&table(&[("large", &[0, 9]), ("small", &[5, 0])]));

        assert_eq!(attributes(&page, "path", "data-name"), ["small", "large"]);
        let (_, legend) = page.split_once("<ul>").expect("a legend");
        assert!(legend.find(">large<") < legend.find(">small<"), "{legend}");
    }

    #[test]
    fn each_layer_has_one_color_in_the_graph_and_in_the_legend() {
        let page = page(&three_layers());

        let colors = attributes(&page, "path", "fill");
        let layers = attributes(&page, "path", "data-layer");
        assert_eq!(colors.len(), 3);
        for (color, layer) in colors.iter().zip(layers) {
            let entry = format!("<li data-layer=\"{layer}\"><i style=\"background:{color}\"");
            assert!(page.contains(&entry), "{entry}");
        }
        assert_ne!(colors[0], colors[1]);
        assert_ne!(colors[1], colors[2]);
        assert_ne!(colors[0], colors[2]);
    }

    #[test]
    fn two_neighbors_in_the_order_never_have_the_same_color() {
        let page = page_of(40);
        let colors = attributes(&page, "path", "fill");

        assert_eq!(colors.len(), 41);
        for pair in colors.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    /// A page with `count` named layers and the rest.
    fn page_of(count: usize) -> String {
        let names: Vec<String> = (0..count).map(|index| format!("layer {index}")).collect();
        let mut layers: Vec<(&str, &[u64])> = names
            .iter()
            .map(|name| (name.as_str(), [3, 1, 2].as_slice()))
            .collect();
        layers.push((REST_NAME, &[1, 1, 1]));
        page(&table(&layers))
    }

    #[test]
    fn no_line_covers_a_layer_that_is_thinner_than_the_line() {
        for count in [1, 12, 13, 40] {
            let page = page_of(count);

            let (_, style) = page.split_once("<style>").expect("a style");
            let (style, _) = style.split_once("</style>").expect("the end of the style");
            // Only the lines of the time axis have a stroke. A band has none.
            let stroked: Vec<&str> = style
                .split('}')
                .filter_map(|rule| rule.split_once('{'))
                .filter(|(_, body)| body.contains("stroke"))
                .map(|(selector, _)| selector.trim())
                .collect();
            assert_eq!(stroked, ["line"], "{count} layers");
            assert!(attributes(&page, "path", "stroke").is_empty());
            assert!(attributes(&page, "path", "style").is_empty());
        }
    }

    /// The distance of two colors in `OKLab`, times 100.
    fn distance(left: &str, right: &str) -> f64 {
        // The L, a, and b of a color of the form `#rrggbb`.
        let lab = |color: &str| -> [f64; 3] {
            let [red, green, blue] = [1..3, 3..5, 5..7].map(|range| {
                let channel = color.get(range).expect("two digits");
                let c = f64::from(u8::from_str_radix(channel, 16).expect("a hex number")) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            });
            let long =
                (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
            let medium =
                (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
            let short =
                (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
            [
                0.210_454_255_3 * long + 0.793_617_785_0 * medium - 0.004_072_046_8 * short,
                1.977_998_495_1 * long - 2.428_592_205_0 * medium + 0.450_593_709_9 * short,
                0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766_0 * short,
            ]
        };
        let squares: f64 = lab(left)
            .into_iter()
            .zip(lab(right))
            .map(|(left, right)| (left - right).powi(2))
            .sum();
        100.0 * squares.sqrt()
    }

    #[test]
    fn thirty_six_layers_have_colors_that_a_person_can_tell_apart() {
        let page = page_of(36);
        let colors = attributes(&page, "path", "fill");
        assert_eq!(colors.len(), 37);

        for (index, left) in colors.iter().enumerate() {
            // The background of the page.
            assert!(distance(left, "#191919") >= 29.0, "{left}");
            for right in &colors[index + 1..] {
                assert!(distance(left, right) >= 8.0, "{left} and {right}");
            }
        }
        let named: Vec<&str> = colors
            .into_iter()
            .filter(|color| *color != REST_COLOR)
            .collect();
        assert_eq!(named.len(), 36);
        // The colors start again after the last one.
        for (left, right) in named.iter().zip(named.iter().cycle().skip(1)) {
            assert!(distance(left, right) >= 19.0, "{left} and {right}");
        }
    }

    #[test]
    fn a_layer_name_is_in_the_page_only_in_its_escaped_form() {
        let page = page(&table(&[
            (r#"<script>alert(1)</script>&""#, &[1, 2]),
            ("https://example.com/a", &[1, 2]),
        ]));

        assert!(!page.contains("<script>alert(1)"), "{page}");
        assert!(!page.contains(r#"</script>&""#), "{page}");
        // The name is in the graph and in the legend.
        let escaped = "&lt;script&gt;alert(1)&lt;&#x2f;script&gt;&amp;&quot;";
        assert_eq!(page.matches(escaped).count(), 2);
        assert_eq!(page.matches("<script").count(), 1);
        assert!(!page.contains("https://"), "{page}");
    }

    #[test]
    fn the_page_asks_the_network_for_nothing() {
        let page = page(&three_layers());

        for text in ["http://", "https://", "src=", "href=", "@import", "url("] {
            assert!(!page.contains(text), "the page holds {text}");
        }
        // The browser refuses each request, also one that a defect adds.
        assert!(page.contains(r#"content="default-src 'none';"#), "{page}");
    }

    #[test]
    fn an_edge_never_goes_above_or_below_the_two_points_that_it_is_between() {
        let page = page(&three_layers());

        for path in paths(&page, 3) {
            for edge in edges(path) {
                assert_eq!(edge.curves.len(), 6);
                let mut start = edge.start;
                for [first, second, end] in edge.curves {
                    // A curve is inside the hull of its four points.
                    for control in [first, second] {
                        let (low, high) = (start.1.min(end.1), start.1.max(end.1));
                        assert!(
                            (low..=high).contains(&control.1),
                            "{control:?} is not between {start:?} and {end:?}"
                        );
                        let (left, right) = (start.0.min(end.0), start.0.max(end.0));
                        assert!((left..=right).contains(&control.0));
                    }
                    start = end;
                }
            }
        }
    }

    #[test]
    fn the_thickness_between_two_buckets_is_between_its_two_values() {
        // The four points of each curve of an edge, from the left to the right.
        let segments = |edge: &Edge| -> Vec<[Point; 4]> {
            let mut start = edge.start;
            edge.curves
                .iter()
                .map(|&[first, second, end]| {
                    let segment = [start, first, second, end];
                    start = end;
                    segment
                })
                .collect()
        };
        // The y of a Bézier curve at the parameter `t`.
        let height = |segment: [Point; 4], t: f64| {
            let [start, first, second, end] = segment.map(|point| point.1);
            let u = 1.0 - t;
            u * u * u * start + 3.0 * u * u * t * first + 3.0 * u * t * t * second + t * t * t * end
        };
        let crossing = table(&[("a", &[5, 30, 60, 96]), ("b", &[5, 0, 0, 6])]);

        for (table, count) in [(crossing, 2), (three_layers(), 3)] {
            let page = page(&table);
            for path in paths(&page, count) {
                let [upper, lower] = edges(path);
                let upper = segments(&upper);
                // The lower edge goes from the right to the left.
                let mut lower = segments(&lower);
                lower.reverse();
                for segment in &mut lower {
                    segment.reverse();
                }
                assert_eq!(upper.len(), lower.len());
                for (upper, lower) in upper.into_iter().zip(lower) {
                    // The y axis of SVG goes down.
                    let thickness = |t| height(lower, t) - height(upper, t);
                    let (start, end) = (thickness(0.0), thickness(1.0));
                    let (low, high) = (start.min(end) - 0.03, start.max(end) + 0.03);
                    for step in 1..20 {
                        let between = thickness(f64::from(step) / 20.0);
                        assert!(
                            (low..=high).contains(&between),
                            "the thickness {between} is not between {start} and {end}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_edge_is_smooth_at_each_bucket() {
        let page = page(&table(&[("a", &[10, 20, 60, 70])]));

        for path in paths(&page, 1) {
            for edge in edges(path) {
                for pair in edge.curves.windows(2) {
                    let ([_, before, stop], [after, _, _]) = (pair[0], pair[1]);
                    let slope_before = (stop.1 - before.1) / (stop.0 - before.0);
                    let slope_after = (after.1 - stop.1) / (after.0 - stop.0);
                    assert!((slope_before - slope_after).abs() < 1e-3);
                }
            }
        }
    }

    #[test]
    fn the_thickness_in_the_page_is_the_value_on_one_scale() {
        let table = three_layers();
        let layout = layout(&table).expect("a layout");
        let page = page(&table);
        let paths = paths(&page, 3);

        // Bucket 2 of the layer "tools" has the value 900.
        let tools = attributes(&page, "path", "data-name")
            .iter()
            .position(|name| *name == "tools")
            .expect("the layer");
        let thickness = |path: &str| -> Vec<f64> {
            let [upper, lower] = edges(path);
            let lower = lower.stops();
            upper
                .stops()
                .iter()
                .zip(lower.iter().rev())
                .map(|(upper, lower)| {
                    assert!((upper.0 - lower.0).abs() < 1e-9);
                    lower.1 - upper.1
                })
                .collect()
        };
        let scale = thickness(paths[tools])[2] / 900.0;
        assert!(scale > 0.0);
        for (path, band) in paths.iter().zip(layout.bands()) {
            for (bucket, thickness) in thickness(path).into_iter().enumerate() {
                let value = band.upper[bucket] - band.lower[bucket];
                assert!(
                    (thickness - value * scale).abs() < 0.02,
                    "{thickness} is not {value} on the scale"
                );
            }
        }
    }

    #[test]
    fn the_layers_fill_the_page_and_stay_inside_it() {
        let page = page(&three_layers());
        let view = attributes(&page, "svg", "viewBox")[0];
        let size: Vec<f64> = view
            .split(' ')
            .map(|number| number.parse().expect("a number"))
            .collect();

        let stops: Vec<Point> = paths(&page, 3)
            .into_iter()
            .flat_map(edges)
            .flat_map(|edge| edge.stops())
            .collect();
        let (low, high) = stops
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), stop| {
                (low.min(stop.1), high.max(stop.1))
            });

        assert!(low >= 0.0 && high <= size[3]);
        assert!(high - low > 0.8 * size[3]);
        assert!(stops.iter().all(|stop| (0.0..=size[2]).contains(&stop.0)));
    }

    #[test]
    fn one_bucket_gives_a_band_with_a_width() {
        let page = page(&table(&[("a", &[4]), ("b", &[2])]));

        for path in paths(&page, 2) {
            let [upper, lower] = edges(path);
            let stops = upper.stops();
            assert!(stops[1].0 - stops[0].0 > 100.0, "{path}");
            assert!(lower.stops()[0].1 > stops[0].1, "{path}");
        }
    }

    #[test]
    fn a_table_with_only_zeros_is_an_error() {
        assert!(matches!(
            render(&table(&[("a", &[0, 0])]), &QUERY),
            Err(PageError::Flat(FlatTable))
        ));
    }

    #[test]
    fn the_heading_names_the_measure_the_layers_and_the_range() {
        for (layers, title) in [
            (
                Layers::Projects(Measure::Messages),
                "Claude Code messages by project",
            ),
            (
                Layers::Models(Measure::Tokens),
                "Claude Code tokens by model",
            ),
            (Layers::Tools, "Claude Code tool calls by tool"),
        ] {
            let page = render(&three_layers(), &Query { layers, ..QUERY }).expect("a page");
            assert!(page.contains(&format!("<title>{title}</title>")), "{page}");
            assert!(page.contains(&format!("<h1>{title}</h1>")), "{page}");
            assert!(
                page.contains("one bucket for each day, 2026-11-28 to 2026-12-04"),
                "{page}"
            );
        }
    }

    /// The labels of the time axis of a page.
    fn labels(page: &str) -> Vec<String> {
        page.split("<text ")
            .skip(1)
            .filter_map(|text| text.split('>').nth(1)?.split('<').next())
            .map(ToOwned::to_owned)
            .collect()
    }

    /// The labels of the time axis of a table with `buckets` buckets.
    fn axis(first: &str, days: usize, buckets: usize) -> Vec<String> {
        labels(&page(&table_from(first, days, &[("a", &vec![1; buckets])])))
    }

    #[test]
    fn the_time_axis_has_a_label_at_the_start_of_each_month() {
        assert_eq!(
            axis("2026-10-10", 1, 120),
            ["Oct 2026", "Nov", "Dec", "Jan 2027", "Feb"]
        );
        // A range inside one month still says which month it is.
        assert_eq!(axis("2026-12-03", 1, 20), ["Dec 2026"]);
        assert_eq!(axis("2026-12-03", 1, 1), ["Dec 2026"]);
        // The start of the range is too near to the first month.
        assert_eq!(axis("2026-10-31", 1, 90), ["Nov 2026", "Dec", "Jan 2027"]);
        assert_eq!(axis("2026-10-26", 7, 8), ["Oct 2026", "Nov", "Dec"]);
    }

    #[test]
    fn the_time_axis_does_not_name_a_month_before_the_range() {
        // The range starts on a Thursday, and its first week starts in 2025.
        for (last_day, weeks, expected) in [
            ("2026-02-15", 7, ["Jan 2026", "Feb"].as_slice()),
            ("2026-01-02", 1, &["Jan 2026"]),
        ] {
            let table = Table::new(
                day("2026-01-01")..=day(last_day),
                (0..weeks)
                    .map(|week| day("2025-12-29") + Days::new(week * 7))
                    .collect(),
                vec![Layer {
                    name: "a".to_owned(),
                    is_rest: false,
                    values: (0..weeks).map(|_| 1).collect(),
                }],
            )
            .expect("one value for each week");
            let page = page(&table);

            assert_eq!(labels(&page), expected);
            // The first label is at the first bucket.
            assert_eq!(attributes(&page, "text", "x")[0], number(PLOT_LEFT));
        }
    }

    #[test]
    fn the_labels_of_a_long_range_do_not_overlap() {
        for (days, buckets) in [(1, 365), (1, 800), (7, 300), (1, 10_000), (7, 10_000)] {
            let page = page(&table_from("2020-01-15", days, &[("a", &vec![1; buckets])]));
            let places: Vec<f64> = attributes(&page, "text", "x")
                .iter()
                .map(|x| x.parse().expect("a number"))
                .collect();
            assert!((3..=20).contains(&places.len()), "{places:?}");
            for pair in places.windows(2) {
                assert!(pair[1] - pair[0] >= 60.0, "{places:?}");
            }
        }
    }

    #[test]
    fn a_narrow_window_keeps_the_labels_large_and_scrolls_the_graph() {
        let page = page(&three_layers());
        let pixels = |selector: &str, property: &str| -> f64 {
            page.split_once(&format!("\n{selector} {{ "))
                .and_then(|(_, rule)| rule.split_once(" }")?.0.split_once(property))
                .and_then(|(_, value)| value.split_once("px")?.0.parse().ok())
                .unwrap_or(0.0)
        };

        // The size of the font is in the units of the `viewBox`.
        let label = pixels("text", "font-size: ") * pixels("svg", "min-width: ") / WIDTH;
        assert!(label >= 11.0, "a label can have a height of {label} px");
        assert!(page.contains("<div class=\"scroll\">\n<svg "), "{page}");
        assert!(page.contains(".scroll { overflow-x: auto; }"), "{page}");
    }

    /// Runs the script of the page under `node`, with a document that holds the
    /// attributes of the page, and gives what `actions` prints.
    fn run_script(page: &str, actions: &str) -> String {
        const DOCUMENT: &str = r#"
            const element = (dataset = {}) => {
                const classes = new Set();
                const handlers = {};
                return {
                    dataset, handlers, classes, style: {}, hidden: true, textContent: "",
                    offsetWidth: 100, offsetHeight: 50,
                    classList: { toggle: (name, on) => on ? classes.add(name) : classes.delete(name) },
                    addEventListener: (type, handler) => { handlers[type] = handler; },
                    // The browser shows the graph at half of its size.
                    getBoundingClientRect: () => ({ left: 10, top: 0, width: Number(dataset.width) / 2 }),
                };
            };
            const camel = (name) => name.replace(/-./g, (part) => part[1].toUpperCase());
            const elements = (tag) => [...page.matchAll(new RegExp(`<${tag} ([^>]*)>`, "g"))].map(
                ([, text]) => element(Object.fromEntries(
                    [...text.matchAll(/data-([a-z-]+)="([^"]*)"/g)].map(([, name, value]) => [camel(name), value]))));
            const svg = elements("svg")[0], paths = elements("path"), items = elements("li");
            const ids = Object.fromEntries([...page.matchAll(/ id="([^"]*)"/g)].map(([, id]) => [id, element()]));
            globalThis.innerWidth = 1000;
            globalThis.innerHeight = 800;
            globalThis.document = {
                querySelector: () => svg,
                querySelectorAll: (tag) => tag === "path" ? paths : items,
                getElementById: (id) => ids[id] ?? null,
            };
            const path = (name) => paths.find((path) => path.dataset.name === name);
            const tip = () => ["tip-name", "tip-bucket", "tip-value"].map((id) => ids[id].textContent).join(" | ");
            const on = (list) => list.filter((item) => item.classes.has("on")).map((item) => item.dataset.layer).join();
            // The place on the screen of a point of the graph.
            const screen = (x) => 10 + x / 2;
            const left = Number(svg.dataset.plotLeft), width = Number(svg.dataset.plotWidth);
        "#;
        let script = page
            .split_once("<script>")
            .and_then(|(_, rest)| rest.split_once("</script>"))
            .map(|(script, _)| script)
            .expect("a script");
        // A JSON string is also a string of JavaScript.
        let program = format!(
            "const page = {};\n{DOCUMENT}\n{script}\n{actions}",
            serde_json::Value::from(page)
        );
        let output = childenv::fixture_command("node")
            .args(["--eval", &program])
            .output()
            .expect("node runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("text")
    }

    #[test]
    fn the_pointer_shows_the_name_the_bucket_and_the_value_of_a_layer() {
        let page = page(&three_layers());

        let output = run_script(
            &page,
            r#"
            const tools = path("tools");
            for (const share of [0, 0.34, 1, 1.5, -1]) {
                tools.handlers.pointermove({ clientX: screen(left + share * width), clientY: 100 });
                console.log(tip(), ids.tip.hidden);
            }
            console.log(svg.classes.has("active"), on(paths) === tools.dataset.layer, on(items) === tools.dataset.layer);
            tools.handlers.pointerleave();
            console.log(svg.classes.has("active"), on(paths) + on(items), ids.tip.hidden);
            "#,
        );

        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            [
                "tools | 2026-11-28 | 0 messages false",
                "tools | 2026-11-30 | 900 messages false",
                "tools | 2026-12-04 | 900 messages false",
                "tools | 2026-12-04 | 900 messages false",
                "tools | 2026-11-28 | 0 messages false",
                "true true true",
                "false  true",
            ]
        );
    }

    #[test]
    fn the_highlight_dims_each_layer_but_its_own() {
        let page = page(&three_layers());

        assert!(page.contains(".active path { opacity: 0.25; }"), "{page}");
        assert!(page.contains(".active path.on { opacity: 1; }"), "{page}");
    }

    #[test]
    fn the_pointer_on_a_legend_entry_highlights_its_layer() {
        let page = page(&three_layers());

        let output = run_script(
            &page,
            r#"
            items[1].handlers.pointerenter();
            console.log(on(paths) === items[1].dataset.layer, on(items) === items[1].dataset.layer, svg.classes.has("active"));
            items[1].handlers.pointerleave();
            console.log(on(paths) + on(items), svg.classes.has("active"));
            "#,
        );

        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            ["true true true", " false"]
        );
    }

    #[test]
    fn the_bucket_of_a_week_says_that_it_is_a_week() {
        let query = Query {
            bucket: Bucket::Week,
            layers: Layers::Tools,
            ..QUERY
        };
        let table = table_from("2026-11-30", 7, &[("Bash", &[1, 1_234_567])]);
        let page = render(&table, &query).expect("a page");

        assert!(
            page.contains("one bucket for each week, 2026-11-30 to 2026-12-13"),
            "{page}"
        );
        let output = run_script(
            &page,
            r#"
            path("Bash").handlers.pointermove({ clientX: screen(left + width), clientY: 100 });
            console.log(tip());
            "#,
        );
        assert_eq!(
            output.trim(),
            "Bash | week of 2026-12-07 | 1,234,567 tool calls"
        );
    }
}
