//! Tests of the conversion of a selection. The tests of the window
//! (`crate::ui::tests`) select a region on the timeline and read the fields.

use super::*;
use crate::types::Seconds;

#[test]
fn a_project_that_does_not_render_gives_a_selection_no_times() {
    let region = Selection::between(Seconds::ZERO, Seconds::from_whole_seconds(1));
    let failed: RenderedState = Some(Err("a filter fails".to_owned()));
    assert_eq!(rendered_texts(region, &failed), None);
    assert_eq!(rendered_texts(region, &None), None);
}
