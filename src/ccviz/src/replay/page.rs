//! The HTML page of a replay.
//!
//! [`render`] gives one self-contained page. Its script does no layout. It moves
//! each actor between two keyframes, and it draws.
//!
//! The page gets the name of the project and the types with `Serialize` in this
//! module. They hold the names below the project, the names of the files outside
//! it, times, and [`LABEL_LENGTH`] characters of each session ID. Thus the page
//! holds no text of a session.

use minijinja::{context, Environment};
use serde::Serialize;

use crate::reader::FileEventKind;
use crate::replay::timeline::{Millis, Timeline};
use crate::replay::tree::Tree;

/// The template of the page.
const TEMPLATE: &str = include_str!("page.html");
/// The name of the template. minijinja turns on its HTML escape only for a name
/// that ends in `.html`, `.htm`, or `.xml`.
const TEMPLATE_NAME: &str = "replay.html";
/// The count of the characters of a session ID that the page shows.
pub const LABEL_LENGTH: usize = 8;

/// The data of the page. Each time but [`Event::at`] is a play time in
/// milliseconds.
#[derive(Serialize)]
struct Data<'a> {
    length: Millis,
    nodes: Vec<Node<'a>>,
    actors: Vec<Actor>,
    events: Vec<Event>,
}

/// A file or a directory. The first node is the root, and a parent is always
/// before its children.
#[derive(Serialize)]
struct Node<'a> {
    name: &'a str,
    parent: Option<usize>,
    x: f64,
    y: f64,
    /// The time of the first event at or below the node.
    born: Millis,
}

/// A session, or one subagent of it.
#[derive(Serialize)]
struct Actor {
    label: String,
    subagent: bool,
    keyframes: Vec<Keyframe>,
}

/// The place of an actor at one time.
#[derive(Serialize)]
struct Keyframe {
    time: Millis,
    node: usize,
}

/// One call on a file.
#[derive(Serialize)]
struct Event {
    time: Millis,
    /// The real time, in milliseconds from 1970-01-01 UTC.
    at: i64,
    actor: usize,
    node: usize,
    kind: &'static str,
}

impl<'a> Data<'a> {
    fn new(tree: &Tree<'a>, timeline: &Timeline) -> Self {
        Self {
            length: timeline.length,
            nodes: tree
                .nodes()
                .iter()
                .zip(births(tree, timeline))
                .map(|(node, born)| Node {
                    name: node.name,
                    parent: node.parent,
                    x: rounded(node.x),
                    y: rounded(node.y),
                    born,
                })
                .collect(),
            actors: timeline
                .tracks
                .iter()
                .map(|track| Actor {
                    label: track.actor.session.chars().take(LABEL_LENGTH).collect(),
                    subagent: track.actor.subagent.is_some(),
                    keyframes: track
                        .keyframes
                        .iter()
                        .map(|keyframe| Keyframe {
                            time: keyframe.time,
                            node: keyframe.node,
                        })
                        .collect(),
                })
                .collect(),
            events: timeline
                .events
                .iter()
                .map(|event| Event {
                    time: event.time,
                    at: event.at.timestamp_millis(),
                    actor: event.track,
                    node: event.node,
                    kind: match event.kind {
                        FileEventKind::Read => "read",
                        FileEventKind::Change => "change",
                    },
                })
                .collect(),
        }
    }
}

/// The time of the first event at or below each node of `tree`.
fn births(tree: &Tree<'_>, timeline: &Timeline) -> Vec<Millis> {
    let mut births = vec![Millis::MAX; tree.nodes().len()];
    for event in &timeline.events {
        if let Some(born) = births.get_mut(event.node) {
            *born = event.time.min(*born);
        }
    }
    // A child is after its parent, thus its time is complete when the loop gets
    // to it.
    for (index, node) in tree.nodes().iter().enumerate().rev() {
        let child = births.get(index).copied();
        let parent = node.parent.and_then(|parent| births.get_mut(parent));
        if let (Some(child), Some(parent)) = (child, parent) {
            *parent = child.min(*parent);
        }
    }
    births
}

/// `value` with 3 decimals, because each more digit only makes the page larger.
fn rounded(value: f64) -> f64 {
    (value * 1_000.0).round() / 1_000.0
}

/// Makes the page of `timeline`, whose nodes are the nodes of `tree`. `project`
/// is the name in the title.
///
/// # Errors
///
/// Returns an error when the template of the page has a defect.
pub fn render(
    project: &str,
    tree: &Tree<'_>,
    timeline: &Timeline,
) -> Result<String, minijinja::Error> {
    let mut environment = Environment::new();
    environment.add_template(TEMPLATE_NAME, TEMPLATE)?;
    environment.get_template(TEMPLATE_NAME)?.render(context! {
        title => format!("Claude Code in {project}"),
        length => timeline.length,
        data => Data::new(tree, timeline),
    })
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "an index that is not in the page fails the test"
)]
mod tests {
    use super::*;
    use crate::replay::project::{Activity, Actor, Subagent};
    use crate::replay::timeline::Pace;
    use chrono::{DateTime, TimeDelta, Utc};
    use serde_json::{json, Value};
    use std::io::Write as _;
    use std::num::NonZeroU32;

    const SESSION: &str = "0a1b2c3d-1111-2222-3333-444455556666";
    const OTHER_SESSION: &str = "日本語のセッション番号";
    const AGENT: &str = "agent-of-the-test";
    /// The defaults of the command line.
    const PACE: Pace = Pace {
        duration: NonZeroU32::new(120).expect("a duration"),
        max_gap: NonZeroU32::new(60).expect("a gap"),
    };

    fn start() -> DateTime<Utc> {
        "2026-12-24T12:00:00Z".parse().expect("a time")
    }

    fn activity(second: i64, session: &str, path: &str, kind: FileEventKind) -> Activity {
        Activity {
            time: start() + TimeDelta::seconds(second),
            actor: Actor {
                session: session.into(),
                subagent: None,
            },
            path: path.to_owned(),
            kind,
        }
    }

    /// Two sessions and one subagent. The replay has a length of 23 s: 1 s before
    /// the first event, 20 s, and 2 s after the last one.
    fn activities() -> Vec<Activity> {
        let mut subagent = activity(12, SESSION, "docs/a.md", FileEventKind::Read);
        subagent.actor.subagent = Some(Subagent(Some(AGENT.into())));
        vec![
            activity(0, SESSION, "src/main.rs", FileEventKind::Read),
            activity(10, SESSION, "src/main.rs", FileEventKind::Change),
            activity(11, OTHER_SESSION, "src/café.rs", FileEventKind::Read),
            subagent,
            activity(20, SESSION, "docs/a.md", FileEventKind::Change),
        ]
    }

    fn page(activities: &[Activity]) -> String {
        let tree = Tree::new(activities.iter().map(|activity| &*activity.path));
        let timeline = Timeline::new(activities, &tree, PACE);
        render("tools", &tree, &timeline).expect("a page")
    }

    /// The text of the element that starts with `tag`, up to `</script>`.
    fn script<'a>(page: &'a str, tag: &str) -> &'a str {
        page.split_once(tag)
            .and_then(|(_, rest)| rest.split_once("</script>"))
            .map_or_else(|| panic!("no {tag} in {page}"), |(script, _)| script)
    }

    fn data(page: &str) -> Value {
        serde_json::from_str(script(
            page,
            "<script id=\"data\" type=\"application/json\">",
        ))
        .expect("the inline JSON parses")
    }

    /// Runs `program` under `node`, and gives what it prints. The program goes
    /// through a file, because it can be longer than an argument can be.
    fn run(program: &str) -> String {
        let mut file = tempfile::NamedTempFile::new().expect("a temporary file");
        file.write_all(program.as_bytes()).expect("the program");
        let output = childenv::fixture_command("node")
            .args(["--input-type=commonjs", "-"])
            .stdin(file.reopen().expect("the program"))
            .output()
            .expect("node runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("text")
    }

    /// Runs the functions of the page that compute a motion, and gives the JSON
    /// value of `expression`. `replay` is the data of the page.
    fn motion(page: &str, expression: &str) -> Value {
        let output = run(&format!(
            "{}\nconst replay = {};\nconsole.log(JSON.stringify({expression}));",
            script(page, "<script id=\"motion\">"),
            data(page),
        ));
        serde_json::from_str(&output).expect("JSON")
    }

    #[test]
    fn the_inline_json_holds_the_nodes_the_events_and_the_keyframes() {
        let data = data(&page(&activities()));

        assert_eq!(data["length"], 23_000);
        let nodes = data["nodes"].as_array().expect("the nodes");
        let names: Vec<_> = nodes.iter().map(|node| &node["name"]).collect();
        assert_eq!(names, ["", "docs", "a.md", "src", "café.rs", "main.rs"]);
        let parents: Vec<_> = nodes.iter().map(|node| &node["parent"]).collect();
        assert_eq!(
            parents,
            [
                &json!(null),
                &json!(0),
                &json!(1),
                &json!(0),
                &json!(3),
                &json!(3)
            ]
        );
        assert_eq!((&nodes[0]["x"], &nodes[0]["y"]), (&json!(0.0), &json!(0.0)));
        // `docs` has one file of three, thus its angle is a sixth of the circle.
        assert_eq!(
            (&nodes[1]["x"], &nodes[1]["y"]),
            (&json!(50.0), &json!(86.603))
        );
        assert_eq!(
            data["events"],
            json!([
                {"time": 1_000, "at": 1_798_113_600_000_u64, "actor": 0, "node": 5, "kind": "read"},
                {"time": 11_000, "at": 1_798_113_610_000_u64, "actor": 0, "node": 5, "kind": "change"},
                {"time": 12_000, "at": 1_798_113_611_000_u64, "actor": 1, "node": 4, "kind": "read"},
                {"time": 13_000, "at": 1_798_113_612_000_u64, "actor": 2, "node": 2, "kind": "read"},
                {"time": 21_000, "at": 1_798_113_620_000_u64, "actor": 0, "node": 2, "kind": "change"},
            ])
        );
        assert_eq!(
            data["actors"],
            json!([
                {"label": "0a1b2c3d", "subagent": false, "keyframes": [
                    {"time": 0, "node": 0}, {"time": 1_000, "node": 5}, {"time": 11_000, "node": 5},
                    {"time": 21_000, "node": 2}, {"time": 23_000, "node": 2},
                ]},
                {"label": "日本語のセッショ", "subagent": false, "keyframes": [
                    {"time": 11_000, "node": 0}, {"time": 12_000, "node": 4}, {"time": 14_000, "node": 4},
                ]},
                {"label": "0a1b2c3d", "subagent": true, "keyframes": [
                    {"time": 12_000, "node": 0}, {"time": 13_000, "node": 2}, {"time": 15_000, "node": 2},
                ]},
            ])
        );
    }

    #[test]
    fn a_node_is_born_at_the_first_event_at_or_below_it() {
        let data = data(&page(&activities()));

        let born: Vec<_> = data["nodes"]
            .as_array()
            .expect("the nodes")
            .iter()
            .map(|node| node["born"].as_u64().expect("a time"))
            .collect();
        // The order is the root, docs, docs/a.md, src, src/café.rs, src/main.rs.
        assert_eq!(born, [1_000, 13_000, 13_000, 1_000, 12_000, 1_000]);
    }

    #[test]
    fn a_page_holds_only_the_first_characters_of_a_session_and_no_agent() {
        let page = page(&activities());

        assert!(page.contains("0a1b2c3d"));
        for text in ["0a1b2c3d-", OTHER_SESSION, AGENT] {
            assert!(!page.contains(text), "{text} is in {page}");
        }
    }

    #[test]
    fn a_file_name_with_markup_is_in_the_page_only_in_an_escaped_form() {
        // A `/` divides two components, thus the closing tags are more nodes.
        let name = "</script><script>alert(1)</script>";
        let page = page(&[activity(0, SESSION, name, FileEventKind::Read)]);

        assert!(!page.contains("alert(1)<"), "{page}");
        assert!(!page.contains("<script>alert"), "{page}");
        let data = data(&page);
        let names: Vec<_> = data["nodes"]
            .as_array()
            .expect("the nodes")
            .iter()
            .filter_map(|node| node["name"].as_str())
            .collect();
        assert_eq!(names, ["", "<", "script><script>alert(1)<", "script>"]);
    }

    #[test]
    fn the_name_of_the_project_cannot_add_markup() {
        let tree = Tree::new(["a"]);
        let activities = [activity(0, SESSION, "a", FileEventKind::Read)];
        let timeline = Timeline::new(&activities, &tree, PACE);

        let page = render("<script>alert(1)</script>", &tree, &timeline).expect("a page");

        assert!(page.contains("alert(1)"));
        assert!(!page.contains("<script>alert"), "{page}");
    }

    #[test]
    fn a_page_asks_the_network_for_nothing() {
        let page = page(&activities());

        assert!(page.starts_with("<!DOCTYPE html>"), "{page}");
        for text in ["http://", "https://", "src=", "href=", "@import", "url("] {
            assert!(!page.contains(text), "{text} is in the page");
        }
        assert!(page.contains("default-src 'none'"), "{page}");
    }

    #[test]
    fn each_actor_on_the_screen_has_a_position_at_the_start_the_middle_and_the_end() {
        let page = page(&activities());

        let positions = motion(
            &page,
            "[0, 13500, replay.length].map((time) => replay.actors.map(
                (actor) => positionOf(replay.nodes, actor.keyframes, time)))",
        );

        let on_screen: Vec<Vec<bool>> = positions
            .as_array()
            .expect("the times")
            .iter()
            .map(|actors| {
                let actors = actors.as_array().expect("the actors");
                actors
                    .iter()
                    .filter(|position| !position.is_null())
                    .for_each(|position| {
                        assert!(
                            position["x"].is_f64() || position["x"].is_i64(),
                            "{position}"
                        );
                        assert!(
                            position["y"].is_f64() || position["y"].is_i64(),
                            "{position}"
                        );
                    });
                actors.iter().map(|position| !position.is_null()).collect()
            })
            .collect();
        assert_eq!(
            on_screen,
            [
                [true, false, false],
                [true, true, true],
                [true, false, false]
            ]
        );
    }

    #[test]
    fn an_actor_is_at_the_node_of_each_keyframe_at_its_time() {
        let page = page(&activities());

        let distances = motion(
            &page,
            "replay.actors.flatMap(({ keyframes }) => keyframes.map(({ time, node }) => {
                const position = positionOf(replay.nodes, keyframes, time);
                return Math.hypot(position.x - replay.nodes[node].x, position.y - replay.nodes[node].y);
            }))",
        );

        assert_eq!(distances, json!([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn an_actor_stays_at_its_file_until_its_next_move_starts() {
        let page = page(&activities());

        // The first session goes from src/main.rs to docs/a.md between 11 s and
        // 21 s. The values are the parts of the way.
        let ways = motion(
            &page,
            "[11000, 20000, 20650, 20999, 21000].map((time) => {
                const [from, to] = [replay.nodes[5], replay.nodes[2]];
                const position = positionOf(replay.nodes, replay.actors[0].keyframes, time);
                return (position.y - from.y) / (to.y - from.y);
            })",
        );

        let ways: Vec<f64> = serde_json::from_value(ways).expect("numbers");
        assert!(ways[0].abs() < 1e-9 && ways[1].abs() < 1e-9, "{ways:?}");
        assert!((ways[2] - 0.5).abs() < 1e-9, "{ways:?}");
        assert!(ways[3] > 0.9 && ways[3] < 1.0, "{ways:?}");
        assert!((ways[4] - 1.0).abs() < 1e-9, "{ways:?}");
    }

    #[test]
    fn the_real_time_goes_with_the_play_time() {
        let page = page(&activities());

        let times = motion(
            &page,
            "[0, 1000, 6000, 11000, 21000, 23000].map((time) => realTimeAt(replay.events, time) - replay.events[0].at)",
        );

        assert_eq!(times, json!([0, 0, 5_000, 10_000, 20_000, 20_000]));
    }

    /// Runs all scripts of the page under `node` with a document that records the
    /// texts, the arcs, the path points, and the strokes of the canvas, and gives
    /// what `actions` prints. Each character has a width of 7 px. An arc and a
    /// stroke keep their style and alpha value. The canvas of the map and the canvas of the screen share one
    /// record. Each color of the page is the name of its CSS property.
    fn run_page(page: &str, actions: &str) -> String {
        const DOCUMENT: &str = r#"
            const texts = [], written = [], arcs = [], points = [], strokes = [];
            let path = [];
            const context = new Proxy({}, {
                get: (own, name) => own[name] ?? ((...values) => {
                    if (name === "fillText") {
                        const [text, left] = values;
                        texts.push(text);
                        written.push({ text, left, right: left + 7 * text.length });
                    }
                    if (name === "arc") {
                        const [x, y, radius] = values;
                        arcs.push({ x, y, radius, style: own.fillStyle, alpha: own.globalAlpha });
                    }
                    if (name === "beginPath") path = [];
                    if (name === "moveTo" || name === "lineTo") {
                        points.push(values);
                        path.push(values);
                    }
                    if (name === "stroke") {
                        strokes.push({ points: [...path], style: own.strokeStyle, alpha: own.globalAlpha });
                    }
                    if (name === "measureText") return { width: 7 * values[0].length };
                    if (values.some(Number.isNaN)) throw new Error(`${name} gets ${values}`);
                }),
                set: (own, name, value) => { own[name] = value; return true; },
            });
            const element = () => ({
                handlers: {}, textContent: "", value: "0", style: {},
                addEventListener(type, handler) { this.handlers[type] = handler; },
                setAttribute(name, value) { this[name] = value; },
                getContext: () => context,
            });
            const ids = {};
            for (const [, id] of page.matchAll(/ id="([^"]*)"/g)) ids[id] = element();
            ids.data.textContent = data;
            ids.speed.value = "1";
            let next = null;
            const handlers = {};
            Object.assign(globalThis, {
                innerWidth: 1000, innerHeight: 800, devicePixelRatio: 2,
                document: { getElementById: (id) => ids[id] ?? null, createElement: element, documentElement: {} },
                getComputedStyle: () => ({ getPropertyValue: (name) => name }),
                addEventListener: (type, handler) => { handlers[type] = handler; },
                requestAnimationFrame: (frame) => { next = frame; return 1; },
                cancelAnimationFrame: () => { next = null; },
            });
            let now = 0;
            // Plays `count` frames of 50 ms.
            const play = (count) => {
                for (let index = 0; index < count && next; index += 1) {
                    const frame = next;
                    next = null;
                    now += 50;
                    frame(now);
                }
            };
            const click = () => ids.play.handlers.click();
            const scrub = (time) => { ids.scrub.value = String(time); ids.scrub.handlers.input(); };
            const seconds = () => Number(ids.scrub.value) / 1000;
            // Whether a handler of the scrub bar took the key.
            const press = (key, more) => {
                let isTaken = false;
                ids.scrub.handlers.keydown?.({ key, preventDefault: () => { isTaken = true; }, ...more });
                return isTaken;
            };
        "#;
        let main = page
            .split_once("<script>")
            .and_then(|(_, rest)| rest.split_once("</script>"))
            .map(|(script, _)| script)
            .expect("the main script");
        run(&format!(
            "const page = {};\nconst data = {};\n{DOCUMENT}\n{}\n{main}\n{actions}",
            Value::from(page),
            Value::from(script(
                page,
                "<script id=\"data\" type=\"application/json\">"
            )),
            script(page, "<script id=\"motion\">"),
        ))
    }

    #[test]
    fn the_page_plays_to_its_end_and_starts_again() {
        let output = run_page(
            &page(&activities()),
            r#"
            play(1);
            play(20);
            console.log(ids.play.textContent, seconds());
            click();
            play(20);
            console.log(ids.play.textContent, seconds());
            ids.speed.value = "4";
            click();
            play(1);
            play(10);
            console.log(ids.play.textContent, seconds());
            play(1000);
            console.log(ids.play.textContent, seconds(), next);
            click();
            play(1);
            console.log(ids.play.textContent, seconds());
            "#,
        );

        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            ["Pause 1", "Play 1", "Pause 3", "Play 23 null", "Pause 0"]
        );
    }

    #[test]
    fn the_scrub_bar_draws_the_replay_at_its_time() {
        let output = run_page(
            &page(&activities()),
            r#"
            click();
            const shown = (time) => {
                texts.length = arcs.length = 0;
                scrub(time);
                return [...new Set(texts)].join(" ");
            };
            console.log(shown(11500));
            const clock = ids.clock.textContent;
            console.log(shown(22000));
            console.log(shown(500));
            console.log(shown(11500));
            console.log(clock === new Date(Date.UTC(2026, 11, 24, 12, 0, 10, 500)).toLocaleString());
            handlers.resize();
            console.log(arcs.length > 0);
            "#,
        );

        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            [
                "src 0a1b2c3d 日本語のセッショ main.rs",
                // The map holds `src` already, thus only `docs` is new.
                "docs 0a1b2c3d a.md",
                "0a1b2c3d",
                // The map was clear at 500, thus it gets the name `src` again.
                "src 0a1b2c3d 日本語のセッショ main.rs",
                "true",
                "true",
            ]
        );
    }

    #[test]
    fn the_replay_waits_while_a_person_holds_the_scrub_bar() {
        let output = run_page(
            &page(&activities()),
            r#"
            const point = (button) => ids.scrub.handlers.pointerdown?.({ button });
            // The first frame only starts the clock of the replay.
            play(1);
            for (const release of ["pointerup", "pointercancel"]) {
                point(0);
                scrub(5000);
                play(20);
                console.log(seconds());
                // A person can go to the end and come back.
                scrub(23000);
                play(20);
                scrub(5000);
                handlers[release]?.();
                play(20);
                console.log(seconds(), ids.play.textContent);
            }
            // The menu of the right button can take the release.
            point(2);
            play(20);
            console.log(seconds());
            "#,
        );

        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            ["5", "6 Pause", "5", "6 Pause", "7"]
        );
    }

    #[test]
    fn an_arrow_key_moves_the_scrub_bar_by_one_second() {
        let output = run_page(
            &page(&activities()),
            r#"
            click();
            scrub(1500);
            const keys = ["ArrowRight", "ArrowUp", "ArrowLeft", "ArrowDown", "ArrowLeft", "ArrowLeft"];
            console.log(keys.map((key) => press(key) && seconds()).join(" "));
            scrub(22500);
            console.log(press("ArrowRight"), seconds());
            // The browser keeps its own keys.
            console.log(press("ArrowLeft", { altKey: true }), press("Tab"), seconds());
            "#,
        );

        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            ["2.5 3.5 2.5 1.5 0.5 0", "true 23", "false false 23"]
        );
    }

    #[test]
    fn the_scrub_bar_gives_the_text_of_the_clock_to_a_screen_reader() {
        let output = run_page(
            &page(&activities()),
            r#"
            click();
            scrub(11500);
            console.log(ids.clock.textContent !== "" && ids.scrub["aria-valuetext"] === ids.clock.textContent);
            "#,
        );

        assert_eq!(output.trim(), "true");
    }

    #[test]
    fn the_tree_fills_the_window_and_is_in_its_middle() {
        let output = run_page(
            &page(&activities()),
            r#"
            click();
            for (const [width, height] of [[1000, 800], [400, 800]]) {
                Object.assign(globalThis, { innerWidth: width, innerHeight: height });
                points.length = 0;
                // No file glows at the end, thus each point is on an edge of the tree.
                scrub(23000);
                handlers.resize();
                const range = (values) => [Math.min(...values), Math.max(...values)].map(Math.round);
                console.log(range(points.map(([x]) => x)).join(" "), "|", range(points.map(([, y]) => y)).join(" "));
            }
            "#,
        );

        let ranges: Vec<Vec<f64>> = output
            .lines()
            .map(|line| {
                line.split([' ', '|'])
                    .filter_map(|number| number.parse().ok())
                    .collect()
            })
            .collect();
        assert_eq!(ranges.len(), 2, "{output}");
        // The space around the tree is 80 px. The height limits the wide window,
        // and the width limits the narrow one.
        assert_eq!(ranges[0][2..], [80.0, 720.0], "{output}");
        assert_eq!(ranges[1][..2], [80.0, 320.0], "{output}");
        // The other direction has the tree in the middle.
        assert!(
            (ranges[0][0] + ranges[0][1] - 1000.0).abs() <= 1.0,
            "{output}"
        );
        assert!(
            (ranges[1][2] + ranges[1][3] - 800.0).abs() <= 1.0,
            "{output}"
        );
    }

    #[test]
    fn a_file_name_shows_only_where_it_covers_no_other_text() {
        // The files are so near to each other that their names overlap.
        let mut activities: Vec<_> = (0..500)
            .map(|index| activity(0, SESSION, &format!("a/{index:03}"), FileEventKind::Read))
            .collect();
        activities.push(activity(10, SESSION, "a/250", FileEventKind::Read));
        activities.push(activity(10, OTHER_SESSION, "a/251", FileEventKind::Read));
        activities.push(activity(10, "third", "a/000", FileEventKind::Read));

        let output = run_page(
            &page(&activities),
            r#"
            click();
            texts.length = 0;
            scrub(11000);
            console.log(texts.filter((text) => /^[0-9]{3}$/.test(text)).sort().join(" "));
            console.log(["0a1b2c3d", "日本語のセッショ", "third"].every((label) => texts.includes(label)));
            "#,
        );

        assert_eq!(output.lines().collect::<Vec<_>>(), ["000 250", "true"]);
    }

    #[test]
    fn a_file_name_does_not_cover_the_name_of_a_directory() {
        // The file `z100` is just above the directory `m`, and the file `a000` is
        // on the other side of the ring.
        let mut activities: Vec<_> = (0..200)
            .map(|index| {
                if index < 100 {
                    format!("a{index:03}")
                } else {
                    format!("z{index:03}")
                }
            })
            .chain(["m/x".to_owned()])
            .map(|path| activity(0, SESSION, &path, FileEventKind::Read))
            .collect();
        activities.push(activity(10, SESSION, "z100", FileEventKind::Read));
        activities.push(activity(10, OTHER_SESSION, "a000", FileEventKind::Read));

        let output = run_page(
            &page(&activities),
            r#"
            click();
            texts.length = 0;
            scrub(11000);
            console.log(texts.filter((text) => /^(m|[az][0-9]{3})$/.test(text)).sort().join(" "));
            "#,
        );

        assert_eq!(output.trim(), "a000 m");
    }

    #[test]
    fn each_name_is_inside_a_narrow_window() {
        // One file in each direction, and each one has the session of its number.
        let activities: Vec<_> = (0..8)
            .map(|index| {
                let path = format!("a-long-directory-{index}/a-long-file-name-{index}");
                activity(0, &format!("session{index}"), &path, FileEventKind::Read)
            })
            .collect();

        let output = run_page(
            &page(&activities),
            r#"
            click();
            scrub(1500);
            innerWidth = 400;
            texts.length = written.length = 0;
            handlers.resize();
            console.log(written.filter(({ left, right }) => left < 0 || right > 400).map(({ text }) => text).join(" "));
            console.log(["a-long-directory-0", "a-long-file-name-0"].every((name) => texts.includes(name)));
            "#,
        );

        assert_eq!(output.lines().collect::<Vec<_>>(), ["", "true"]);
    }

    /// A session changes one file, and its subagent reads a different file at the
    /// same time. The play time of the two events is 1000 ms.
    fn change_and_read() -> Vec<Activity> {
        let mut read = activity(0, SESSION, "docs/a.md", FileEventKind::Read);
        read.actor.subagent = Some(Subagent(Some(AGENT.into())));
        vec![
            activity(0, SESSION, "src/main.rs", FileEventKind::Change),
            read,
        ]
    }

    /// The arcs and the strokes of the page at each play time of `times`.
    fn frames(page: &str, times: &[u64]) -> Vec<Value> {
        let output = run_page(
            page,
            &format!(
                "click();
                console.log(JSON.stringify({}.map((time) => {{
                    arcs.length = strokes.length = 0;
                    scrub(time);
                    return {{ arcs: [...arcs], strokes: [...strokes] }};
                }})));",
                json!(times)
            ),
        );
        serde_json::from_str(&output).expect("JSON")
    }

    /// The dots of `frame` that have the color `style`.
    fn dots<'a>(frame: &'a Value, style: &str) -> Vec<&'a Value> {
        let arcs = frame["arcs"].as_array().expect("the arcs");
        arcs.iter().filter(|arc| arc["style"] == style).collect()
    }

    /// The one dot of `frame` that has the color `style`.
    fn dot<'a>(frame: &'a Value, style: &str) -> &'a Value {
        match dots(frame, style)[..] {
            [dot] => dot,
            _ => panic!("not one {style} dot in {frame}"),
        }
    }

    /// The dots of the session and of its subagent. The page draws the actors in
    /// the order of the data.
    fn actor_dots<'a>(page: &str, frame: &'a Value) -> (&'a Value, &'a Value) {
        let data = data(page);
        let subagents: Vec<_> = (0..2)
            .map(|actor| data["actors"][actor]["subagent"] == true)
            .collect();
        match (&subagents[..], &dots(frame, "--text")[..]) {
            ([false, true], &[session, subagent]) | ([true, false], &[subagent, session]) => {
                (session, subagent)
            }
            _ => panic!("not one session and one subagent in {frame}"),
        }
    }

    fn number(value: &Value) -> f64 {
        value.as_f64().expect("a number")
    }

    #[test]
    fn the_dot_of_a_file_has_the_color_of_its_event_and_is_at_the_place_of_the_file() {
        let page = page(&change_and_read());
        let frame = &frames(&page, &[1_300])[0];
        let data = data(&page);
        let node = |name: &str| {
            let nodes = data["nodes"].as_array().expect("the nodes");
            nodes
                .iter()
                .find(|node| node["name"] == name)
                .expect("a node")
        };

        let (changed, read) = (dot(frame, "--change"), dot(frame, "--read"));

        // The screen only moves the tree and makes it larger, thus the way from
        // one dot to the other has the direction of the way between the files.
        let way = |from: &Value, to: &Value, axis: &str| number(&to[axis]) - number(&from[axis]);
        let [across, down] = ["x", "y"].map(|axis| {
            (
                way(read, changed, axis),
                way(node("a.md"), node("main.rs"), axis),
            )
        });
        let along = across.0 * across.1 + down.0 * down.1;
        let aside = across.0 * down.1 - down.0 * across.1;
        assert!(along > 0.0 && aside.abs() < along * 1e-3, "{frame}");
    }

    #[test]
    fn the_dot_of_a_subagent_is_smaller_than_the_dot_of_a_session() {
        let page = page(&change_and_read());
        let frame = &frames(&page, &[1_300])[0];

        let (session, subagent) = actor_dots(&page, frame);

        assert!(
            number(&subagent["radius"]) < number(&session["radius"]),
            "{frame}"
        );
    }

    #[test]
    fn the_sessions_at_one_file_do_not_cover_each_other() {
        let read =
            |second, session: i64| activity(second, &session.to_string(), "a", FileEventKind::Read);
        let six_at_one_time: Vec<_> = (0..6).map(|session| read(0, session)).collect();
        // The session 0 stays, and the others come and go one after the other.
        let one_stays: Vec<_> = (1..30)
            .flat_map(|turn| [read(turn * 10, 0), read(turn * 10, turn)])
            .collect();

        for activities in [six_at_one_time, one_stays] {
            let page = page(&activities);
            let events = data(&page)["events"].take();
            let times: Vec<_> = events
                .as_array()
                .expect("the events")
                .iter()
                .map(|event| event["time"].as_u64().expect("a time") + 100)
                .collect();

            for frame in frames(&page, &times) {
                let dots = dots(&frame, "--text");
                assert!(dots.len() > 1, "{frame}");
                for (index, one) in dots.iter().enumerate() {
                    for other in &dots[index + 1..] {
                        let [x, y] =
                            ["x", "y"].map(|axis| number(&one[axis]) - number(&other[axis]));
                        assert!(x.hypot(y) > number(&one["radius"]), "{one} and {other}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_line_in_the_color_of_the_event_goes_from_each_actor_to_its_file() {
        let page = page(&change_and_read());
        let frame = &frames(&page, &[1_300])[0];
        let (session, subagent) = actor_dots(&page, frame);
        let strokes = frame["strokes"].as_array().expect("the strokes");

        for (actor, style) in [(session, "--change"), (subagent, "--read")] {
            let file = dot(frame, style);
            let line = json!([[actor["x"], actor["y"]], [file["x"], file["y"]]]);
            assert!(
                strokes
                    .iter()
                    .any(|stroke| stroke["style"] == style && stroke["points"] == line),
                "no {style} line {line} in {frame}"
            );
        }
    }

    #[test]
    fn the_dot_of_a_file_fades_and_then_leaves_the_screen() {
        let frames = frames(&page(&change_and_read()), &[1_300, 1_900, 2_600]);

        for style in ["--change", "--read"] {
            let [early, late] = [0, 1].map(|index| number(&dot(&frames[index], style)["alpha"]));
            assert!(late < early, "{style}: {early} and then {late}");
            assert!(dots(&frames[2], style).is_empty(), "{}", frames[2]);
        }
    }
}
