//! Tests of the conversion of a selection, and of the frame of a region panel.
//! The tests of the window (`crate::ui::tests`) select a region on the timeline
//! and read the fields.

use super::*;
use crate::types::Seconds;

#[test]
fn a_project_that_does_not_render_gives_a_selection_no_times() {
    let region = Selection::between(Seconds::ZERO, Seconds::from_whole_seconds(1));
    let failed: RenderedState = Some(Err("a filter fails".to_owned()));
    assert_eq!(rendered_texts(region, &failed), None);
    assert_eq!(rendered_texts(region, &None), None);
}

/// A panel with no selection, whose part after the two fields is one paragraph.
fn panel_of_an_empty_selection() -> Element {
    let selection = use_signal(|| None);
    let rendered = use_signal(|| None);
    let region = use_region_fields(selection, rendered.into());
    region.panel(
        "A heading",
        rsx! {
            p { "the rest" }
        },
    )
}

#[test]
fn a_region_panel_shows_its_heading_hints_and_fields_before_the_rest() {
    let mut dom = VirtualDom::new(panel_of_an_empty_selection);
    dom.rebuild_in_place();
    let page = dioxus_ssr::render(&dom);

    let mut after = page.as_str();
    for part in [
        "A heading",
        "A region that you select on the timeline fills the start and the end.",
        "Times are in seconds, on the timeline after the speed changes, idle compressions, fast-forwards, and pauses that you applied before.",
        "Start (s)",
        "<input",
        "End (s)",
        "<input",
        "the rest",
    ] {
        let Some((_, tail)) = after.split_once(part) else {
            panic!("{part:?} is not at its place in the page: {page}");
        };
        after = tail;
    }
    assert_eq!(page.matches("<input").count(), 2, "{page}");
}
