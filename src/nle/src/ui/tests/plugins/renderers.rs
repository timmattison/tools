//! Tests of the renderers of the window: the Renderers panel, the renderers that
//! an export gets, and the notices that they apply to a video only. Each test
//! drives the complete app, and it reads the project from a fake export.

use super::*;
use crate::plugins::fixtures::{install_conformance_as, RENDERER};
use crate::ui::export::{ExportKind, ExportSettings};

/// The name of the example renderer.
const CAPTION: &str = "caption-bar";
/// The heading of the panel.
const HEADING: &str = "<h3>Renderers</h3>";
/// The start of a row of the panel.
const ROW: &str = "<div class=\"edit-row movable-row\">";
/// The text of the notice below the toolbar of the preview.
const PREVIEW_NOTICE: &str =
    "The preview does not show the renderers of the project. They draw on \
                              an MP4 or GIF export only.";
/// The text of the notice in the export bar.
const EXPORT_NOTICE: &str = "The renderers of the project apply to MP4 and GIF only.";
/// The default limits of one call. A click on Apply Limits loads the plugins
/// again.
const LIMITS: [&str; LIMIT_INPUTS] = ["1024", "10", "300"];

/// The window of the app with an open recording.
struct App {
    window: Window,
    fakes: Fakes,
    export: ElementId,
}

/// One row of the Renderers panel.
#[derive(Debug, PartialEq)]
struct Row {
    text: String,
    /// The label of each button, and whether it is disabled.
    buttons: Vec<(String, bool)>,
    /// The reason why an export refuses the renderer.
    problem: Option<String>,
}

impl App {
    /// A window that opens the fixture recording after the load of the plugins of
    /// `home`.
    async fn open(home: &Home) -> Self {
        let fakes = fakes_with_recording().plugins(home.store());
        let mut window = Window::open(&fakes);
        window.plugins_loaded().await;
        // The Export button is the first button that the open makes.
        let before_open = window.clicks.len();
        window.click(window.open_button());
        window.settle().await;
        Self {
            export: window.clicks[before_open],
            window,
            fakes,
        }
    }

    /// Loads the plugins again. The newest render then made the Show Log button of
    /// each plugin, and the button of each form, in the order of the page.
    async fn load_again(&mut self) {
        self.window.apply_limits(LIMITS);
        self.window.plugins_loaded().await;
    }

    /// Exports the project with the settings of the export bar. The answer is the
    /// renderers of the project, and the debug text of the editor.
    async fn export(&mut self) -> (Vec<AppliedRenderer>, String) {
        {
            let mut script = self.fakes.script();
            let picked = Answer::Ready(Some(PathBuf::from(EXPORT_PICKED)));
            script.dialog_answers.push_back(picked);
            script.export_answers.push_back(FakeExport {
                progress: Vec::new(),
                outcome: Answer::Ready(Ok(PathBuf::from(EXPORT_WRITTEN))),
            });
        }
        self.window.click(self.export);
        self.window.settle().await;
        let script = self.fakes.script();
        let call = script.exports.last().expect("an export");
        (call.renderers.clone(), call.editor.clone())
    }

    /// The renderers of the project.
    async fn applied(&mut self) -> Vec<AppliedRenderer> {
        self.export().await.0
    }

    /// The part of the page from the heading of the panel. It is empty with no
    /// panel.
    fn panel(&self) -> String {
        let page = self.window.html();
        let panel = page.split_once(HEADING).map(|(_, panel)| panel);
        panel.unwrap_or_default().to_owned()
    }

    /// The rows of the panel.
    fn rows(&self) -> Vec<Row> {
        let panel = self.panel();
        let rows = panel.split(ROW).skip(1);
        rows.map(|row| {
            let (row, below) = row.split_once("</div></div>").expect("the end of the row");
            let problem = below
                .strip_prefix("<p class=\"plugin-failure plugin-text\" role=\"status\">")
                .map(|problem| text_between(problem, "", "</p>"));
            let buttons = row.split("<button").skip(1).map(|button| {
                let (tag, text) = button.split_once('>').expect("a button start tag");
                let disabled = tag.split([' ', '=']).any(|word| word == "disabled");
                (text_between(text, "", "</button>"), disabled)
            });
            Row {
                text: text_between(row, "<span class=\"plugin-text\">", "</span>"),
                buttons: buttons.collect(),
                problem,
            }
        })
        .collect()
    }
}

/// The row of a renderer whose plugin is there, at the start or at the end of the
/// list.
fn row(text: &str, [first, last]: [bool; 2]) -> Row {
    let buttons = [
        ("Edit", false),
        ("Move Up", first),
        ("Move Down", last),
        ("Remove", false),
    ];
    Row {
        text: text.to_owned(),
        buttons: buttons
            .map(|(label, disabled)| (label.to_owned(), disabled))
            .into(),
        problem: None,
    }
}

/// The example renderer with `caption`.
fn caption(caption: &str) -> AppliedRenderer {
    AppliedRenderer {
        kind: FilterKind::new(format!("plugin:{CAPTION}")),
        options: FilterOptions::new()
            .with("text", caption)
            .with("opacity", 0.6),
    }
}

/// The panel is the form of the Plugin Filters panel, with no region. Its rows
/// also have the two moves, because a later renderer draws over an earlier one.
/// Tim asked for the four actions in decision D-812-3 on issue #812.
#[tokio::test]
async fn the_panel_adds_moves_changes_and_removes_a_renderer() {
    let home = Home::new(&[("caption", RENDERER), ("dilation", SPAN_FORM)]);
    install_conformance_as("renderer", &home.plugins().join("probe"));
    let mut app = App::open(&home).await;
    app.load_again().await;

    let panel = app.panel();
    let menu = text_between(&panel, "<select>", "</select>");
    let [first, second] = [(CAPTION, true), ("conformance", false)]
        .map(|(plugin, selected)| menu_option(plugin, plugin, selected));
    assert_eq!(menu, first + &second, "only the renderers are in the menu");
    let form = text_between(&panel, "", "<button");
    assert!(form.contains("MP4 or GIF export"), "{form}");
    assert!(!form.contains("Start (s)"), "{form}");
    // Three Show Log buttons, Add Filter, and Add Renderer.
    let [_, _, _, _, submit] = app.window.newest[..] else {
        panic!("the load made {:?}", app.window.newest);
    };
    let inputs = app.window.newest_listeners_of("input");
    let [.., _menu, text, _opacity] = inputs[..] else {
        panic!("the form has the menu and two options: {inputs:?}");
    };

    app.window.type_into(text, "one");
    app.window.click(submit);
    assert_eq!(
        app.rows(),
        [row(
            "caption-bar, Caption \u{201c}one\u{201d}",
            [true, true]
        )]
    );
    app.window.type_into(text, "日本語");
    app.window.click(submit);
    let [one, two] =
        ["one", "日本語"].map(|text| format!("caption-bar, Caption \u{201c}{text}\u{201d}"));
    assert_eq!(
        app.rows(),
        [row(&one, [true, false]), row(&two, [false, true])]
    );
    assert_eq!(app.applied().await, [caption("one"), caption("日本語")]);

    // A row makes its Remove button first, because the other buttons are
    // conditional. The last conditional part comes next, thus Edit is the last.
    let [remove, up, _down, edit] = app.window.newest[..] else {
        panic!("the row made {:?}", app.window.newest);
    };
    app.window.click(up);
    assert_eq!(
        app.rows(),
        [row(&two, [true, false]), row(&one, [false, true])]
    );
    assert_eq!(app.applied().await, [caption("日本語"), caption("one")]);
    app.window.click(app.window.undo_button());
    assert_eq!(app.applied().await, [caption("one"), caption("日本語")]);

    // The second row keeps its buttons through the moves.
    app.window.click(edit);
    assert!(app.panel().contains(">Save Renderer</button>"));
    app.window.type_into(text, "two");
    app.window.click(submit);
    assert!(app.panel().contains(">Add Renderer</button>"));
    assert_eq!(app.applied().await, [caption("one"), caption("two")]);

    app.window.click(remove);
    assert_eq!(app.applied().await, [caption("one")]);
    let page = app.window.html();
    assert!(!page.contains("role=\"alert\""), "{page}");
}

/// A document gets the renderers when it opens after a load, and when a load ends
/// after its open.
#[tokio::test]
async fn the_export_gets_the_renderers_of_the_last_load() {
    let home = Home::new(&[("caption", RENDERER)]);
    let mut app = App::open(&home).await;
    let kinds = |editor: &str| text_between(editor, "RendererRegistry { kinds: [", "]");
    let (_, editor) = app.export().await;
    assert_eq!(kinds(&editor), "FilterKind(\"plugin:caption-bar\")");

    install_conformance_as("renderer", &home.plugins().join("probe"));
    app.load_again().await;
    let (_, editor) = app.export().await;
    assert_eq!(
        kinds(&editor),
        "FilterKind(\"plugin:caption-bar\"), FilterKind(\"plugin:conformance\")"
    );
}

/// The preview runs no renderer, thus the row is the one place that shows the
/// problem before an export.
#[tokio::test]
async fn a_row_shows_the_reason_why_an_export_refuses_its_renderer() {
    let home = Home::new(&[("caption", RENDERER)]);
    let folder = home.plugins().join("caption");
    let mut app = App::open(&home).await;
    app.load_again().await;
    let [_, submit] = app.window.newest[..] else {
        panic!("the load made {:?}", app.window.newest);
    };
    app.window.click(submit);
    let good = [row("caption-bar", [true, true])];
    assert_eq!(app.rows(), good);

    // A new version of the plugin has a lower maximum.
    let manifest = fs::read_to_string(folder.join("plugin.json")).expect("the manifest");
    let lower = manifest
        .replace("\"default\": 0.6", "\"default\": 0.2")
        .replace("\"max\": 1", "\"max\": 0.5");
    fs::write(folder.join("plugin.json"), &lower).expect("the manifest");
    app.load_again().await;
    let [refused] = &app.rows()[..] else {
        panic!("not one row: {}", app.panel());
    };
    let problem = refused.problem.as_deref().expect("a problem");
    assert!(problem.contains("caption-bar"), "{problem}");
    assert!(problem.contains("above the maximum 0.5"), "{problem}");

    fs::remove_dir_all(&folder).expect("the folder goes");
    app.load_again().await;
    let [absent] = &app.rows()[..] else {
        panic!("not one row: {}", app.panel());
    };
    assert_eq!(absent.text, "caption-bar, the plugin is not loaded");
    let labels: Vec<&str> = absent.buttons.iter().map(|(label, _)| &**label).collect();
    assert_eq!(labels, ["Move Up", "Move Down", "Remove"]);
    let problem = absent.problem.as_deref().expect("a problem");
    assert!(
        problem.contains("no renderer plugin `caption-bar` is loaded"),
        "{problem}"
    );

    app.window.click(app.window.undo_button());
    assert_eq!(app.panel(), "", "no plugin and no renderer");
}

/// The preview draws in the webview, and it has no frame for a renderer. Decision
/// D-812-2 on issue #812: an export that is no video ignores the renderers, and
/// the export bar says so.
#[tokio::test]
async fn the_preview_and_the_export_bar_say_that_the_renderers_apply_to_a_video_only() {
    let home = Home::new(&[("caption", RENDERER)]);
    let mut app = App::open(&home).await;
    app.load_again().await;
    let [_, submit] = app.window.newest[..] else {
        panic!("the load made {:?}", app.window.newest);
    };
    let page = app.window.html();
    assert!(!page.contains(PREVIEW_NOTICE), "no renderer: {page}");
    assert!(!page.contains(EXPORT_NOTICE), "no renderer: {page}");

    app.window.click(submit);
    let [remove, ..] = app.window.newest[..] else {
        panic!("the row made {:?}", app.window.newest);
    };
    let page = app.window.html();
    let preview = text_between(&page, "<div class=\"preview-pane\">", "preview-screen");
    let notice = format!("<p class=\"preview-notice\" role=\"status\">{PREVIEW_NOTICE}</p>");
    assert!(preview.contains(&notice), "{preview}");

    let notice = format!("<span class=\"export-notice\" role=\"status\">{EXPORT_NOTICE}</span>");
    for kind in ExportKind::ALL {
        app.window.choose(app.window.kind_select(), kind.key());
        let settings = ExportSettings {
            kind,
            ..ExportSettings::default()
        };
        let draws = settings.target().expect("a target").takes_renderers();
        let page = app.window.html();
        assert_eq!(page.contains(&notice), !draws, "{kind:?}: {page}");
    }

    app.window
        .choose(app.window.kind_select(), ExportKind::Recording.key());
    app.window.click(remove);
    let page = app.window.html();
    assert!(!page.contains(PREVIEW_NOTICE), "{page}");
    assert!(!page.contains(EXPORT_NOTICE), "{page}");
}

/// The place of each button in the buttons that a row makes.
const UP: usize = 1;
const DOWN: usize = 2;
const EDIT: usize = 3;

/// The app with a list of renderers that the panel added.
struct List {
    app: App,
    /// The field of the caption in the form.
    text: ElementId,
    /// The button that adds a renderer. It also saves the renderer in edit.
    submit: ElementId,
    /// The buttons of each row. They stay with the index of the row, and not with
    /// its renderer.
    rows: Vec<[ElementId; 4]>,
}

impl List {
    /// Adds a renderer for each of the `captions`, in their order.
    async fn of(captions: &[&str]) -> Self {
        let home = Home::new(&[("caption", RENDERER)]);
        let mut app = App::open(&home).await;
        app.load_again().await;
        let [_, submit] = app.window.newest[..] else {
            panic!("the load made {:?}", app.window.newest);
        };
        let inputs = app.window.newest_listeners_of("input");
        let [.., text, _opacity] = inputs[..] else {
            panic!("the form has two options: {inputs:?}");
        };
        let rows = captions.iter().map(|caption| {
            app.window.type_into(text, caption);
            app.window.click(submit);
            let buttons = app.window.newest[..].try_into();
            buttons.expect("the four buttons of the new row")
        });
        let rows = rows.collect();
        Self {
            app,
            text,
            submit,
            rows,
        }
    }

    /// Clicks the button at the place `button` of the row at `index`.
    fn click(&mut self, index: usize, button: usize) {
        self.app.window.click(self.rows[index][button]);
    }

    /// Types `caption` in the form, and clicks its button.
    fn save(&mut self, caption: &str) {
        self.app.window.type_into(self.text, caption);
        self.app.window.click(self.submit);
    }

    /// Asserts that the project holds a renderer for each of the `captions`, and
    /// that no banner shows.
    async fn assert_captions(&mut self, captions: &[&str]) {
        let expected: Vec<AppliedRenderer> = captions.iter().map(|text| caption(text)).collect();
        assert_eq!(self.app.applied().await, expected);
        let page = self.app.window.html();
        assert!(!page.contains("role=\"alert\""), "{page}");
    }
}

/// Two renderers of each list are equal. Save Renderer changes the one in edit,
/// also after a move.
#[tokio::test]
async fn a_renderer_in_edit_keeps_the_edit_when_it_moves_up() {
    let mut list = List::of(&["a", "x", "b", "x"]).await;
    list.click(3, EDIT);
    list.click(3, UP);
    list.save("new");
    list.assert_captions(&["a", "x", "new", "b"]).await;
}

#[tokio::test]
async fn a_renderer_in_edit_keeps_the_edit_when_it_moves_down() {
    let mut list = List::of(&["x", "a", "x", "b"]).await;
    list.click(2, EDIT);
    list.click(2, DOWN);
    list.save("new");
    list.assert_captions(&["x", "a", "b", "new"]).await;
}

#[tokio::test]
async fn a_renderer_in_edit_keeps_the_edit_when_a_different_one_moves_down_over_it() {
    let mut list = List::of(&["x", "a", "x"]).await;
    list.click(2, EDIT);
    list.click(1, DOWN);
    list.save("new");
    list.assert_captions(&["x", "new", "a"]).await;
}

#[tokio::test]
async fn a_renderer_in_edit_keeps_the_edit_when_a_different_one_moves_up_over_it() {
    let mut list = List::of(&["a", "x", "b", "x"]).await;
    list.click(1, EDIT);
    list.click(2, UP);
    list.save("new");
    list.assert_captions(&["a", "b", "new", "x"]).await;
}

/// The undo puts an equal renderer at a lower index than the renderer in edit,
/// and a different renderer at the index of the edit. The panel cannot tell which
/// equal renderer is in edit, thus the edit ends until the redo.
#[tokio::test]
async fn an_edit_ends_when_more_than_one_equal_renderer_can_be_its_target() {
    let mut list = List::of(&["a", "x", "b", "x"]).await;
    list.click(3, EDIT);
    list.click(3, UP);
    let undo = list.app.window.undo_button();
    list.app.window.click(undo);
    list.assert_captions(&["a", "x", "b", "x"]).await;
    let panel = list.app.panel();
    assert!(panel.contains(">Add Renderer</button>"), "{panel}");
    assert!(!panel.contains(">Save Renderer</button>"), "{panel}");

    let redo = list.app.window.redo_button();
    list.app.window.click(redo);
    let panel = list.app.panel();
    assert!(panel.contains(">Save Renderer</button>"), "{panel}");
    list.save("new");
    list.assert_captions(&["a", "x", "new", "b"]).await;
}
