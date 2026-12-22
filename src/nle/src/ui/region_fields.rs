//! The Start and End fields of a panel that applies a filter to a region. A
//! region that a person selects on the timeline fills them, and a person can
//! also type them.
//!
//! The timeline shows project time, before the filters. A new filter goes to
//! the end of the filter list, thus its region is on the timeline after each
//! filter that the project has. The time map of the render turns the one into
//! the other.

use dioxus::prelude::*;

use super::preview::RenderedState;
use crate::timeline::Selection;

/// The Start and End fields of one panel, in seconds. The panel shows `texts`
/// in its two inputs, and sends the text that a person types to `type_start`
/// and `type_end`.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct RegionFields {
    /// The region that a person selected on the timeline, or `None`.
    selection: Signal<Option<Selection>>,
    /// The render of the project, whose time map converts the selection.
    rendered: ReadSignal<RenderedState>,
    /// The start and the end that a person typed.
    typed: Signal<[String; 2]>,
}

/// The Start and End fields of a panel, both empty until a person types in
/// them or `selection` holds a region. `rendered` is the render of the project
/// that gets the filter.
pub(super) fn use_region_fields(
    selection: Signal<Option<Selection>>,
    rendered: ReadSignal<RenderedState>,
) -> RegionFields {
    RegionFields {
        selection,
        rendered,
        typed: use_signal(Default::default),
    }
}

impl RegionFields {
    /// The texts that the Start field and the End field show, in this order:
    /// the times of the selection after each filter of the project, or the
    /// typed texts when there is no selection. The times follow each edit that
    /// changes the time map, so they stay on the selected content. A component
    /// that calls this function renders again when a text changes.
    pub(super) fn texts(self) -> [String; 2] {
        let selected = (*self.selection.read())
            .and_then(|region| rendered_texts(region, &self.rendered.read()));
        selected.unwrap_or_else(|| self.typed.read().clone())
    }

    /// A person typed `text` in the Start field.
    pub(super) fn type_start(mut self, text: String) {
        let [_, end] = self.texts();
        self.typed.set([text, end]);
    }

    /// A person typed `text` in the End field.
    pub(super) fn type_end(mut self, text: String) {
        let [start, _] = self.texts();
        self.typed.set([start, text]);
    }
}

/// The start and the end of `region`, a region of the project timeline, as
/// times of `rendered` in seconds. The answer is `None` for a project that does
/// not render, because it has no time after its filters.
fn rendered_texts(region: Selection, rendered: &RenderedState) -> Option<[String; 2]> {
    let Some(Ok(rendered)) = rendered else {
        return None;
    };
    Some([region.start(), region.end()].map(|time| {
        rendered
            .time_map
            .project_to_rendered(time.get())
            .to_string()
    }))
}
