//! The HTML page of a stream graph.
//!
//! [`render`] gives one self-contained page. It holds the names of the layers,
//! the dates of the buckets, and numbers, and it asks the network for nothing.

use crate::layout::FlatTable;
use crate::table::{Query, Table};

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
pub fn render(_table: &Table, _query: &Query) -> Result<String, PageError> {
    Ok(String::new())
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "an index that is not in the page fails the test"
)]
mod tests {
    use super::*;
    use crate::layout::layout;
    use crate::table::{Bucket, Layer, Layers, Measure, REST_NAME};
    use chrono::{Days, NaiveDate};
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
        Table::new(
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
        let (tag, name) = (format!("<{tag} "), format!(" {name}=\""));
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
    fn two_layers_side_by_side_never_have_the_same_color() {
        let names: Vec<String> = (0..40).map(|index| format!("layer {index}")).collect();
        let mut layers: Vec<(&str, &[u64])> = names
            .iter()
            .map(|name| (name.as_str(), [3, 1, 2].as_slice()))
            .collect();
        layers.push((REST_NAME, &[1, 1, 1]));

        let page = page(&table(&layers));
        let colors = attributes(&page, "path", "fill");

        assert_eq!(colors.len(), 41);
        for pair in colors.windows(2) {
            assert_ne!(pair[0], pair[1]);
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
    fn an_edge_is_smooth_where_its_data_continue_in_one_direction() {
        let page = page(&table(&[("a", &[10, 20, 60, 70])]));

        for path in paths(&page, 1) {
            for edge in edges(path) {
                for pair in edge.curves.windows(2) {
                    let ([_, before, stop], [after, _, _]) = (pair[0], pair[1]);
                    let slope_before = (stop.1 - before.1) / (stop.0 - before.0);
                    let slope_after = (after.1 - stop.1) / (after.0 - stop.0);
                    assert!((slope_before - slope_after).abs() < 1e-3);
                    assert!(slope_after.abs() > 1e-3, "the edge has a flat step");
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

    /// The labels of the time axis of a table with `buckets` buckets.
    fn axis(first: &str, days: usize, buckets: usize) -> Vec<String> {
        let page = page(&table_from(first, days, &[("a", &vec![1; buckets])]));
        page.split("<text ")
            .skip(1)
            .filter_map(|text| text.split('>').nth(1)?.split('<').next())
            .map(ToOwned::to_owned)
            .collect()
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

    /// Runs the script of the page under `node`, with a document that holds the
    /// attributes of the page, and gives what `actions` prints.
    fn run_script(page: &str, actions: &str) -> String {
        const DOCUMENT: &str = r##"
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
            const ids = {};
            globalThis.innerWidth = 1000;
            globalThis.innerHeight = 800;
            globalThis.document = {
                querySelector: () => svg,
                querySelectorAll: (tag) => tag === "path" ? paths : items,
                getElementById: (id) => ids[id] ??= element(),
            };
            const path = (name) => paths.find((path) => path.dataset.name === name);
            const tip = () => ["tip-name", "tip-bucket", "tip-value"].map((id) => ids[id].textContent).join(" | ");
            const on = (list) => list.filter((item) => item.classes.has("on")).map((item) => item.dataset.layer).join();
            // The place on the screen of a point of the graph.
            const screen = (x) => 10 + x / 2;
            const left = Number(svg.dataset.plotLeft), width = Number(svg.dataset.plotWidth);
        "##;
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
            page.contains("one bucket for each week, 2026-11-30 to 2026-12-07"),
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
