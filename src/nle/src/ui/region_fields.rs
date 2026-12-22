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
use crate::timeline::{whole_millisecond, Selected, Selection};

/// The Start and End fields of one panel, in seconds. The panel shows `texts`
/// in its two inputs, and sends the text that a person types to `type_start`
/// and `type_end`.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct RegionFields {
    /// The region that a person selected on the timeline, or `None`.
    selection: Signal<Option<Selected>>,
    /// The render of the project, whose time map converts the selection.
    rendered: ReadSignal<RenderedState>,
    /// The start and the end that a person typed.
    typed: Signal<[String; 2]>,
    /// The selection that a person typed over, or `None`. While `selection`
    /// holds it, the fields show `typed`.
    typed_over: Signal<Option<Selected>>,
}

/// The Start and End fields of a panel, both empty until a person types in
/// them or `selection` holds a region. `rendered` is the render of the project
/// that gets the filter.
///
/// A new selection takes the place of the typed texts, also one of the region
/// that was selected already, for example after a second press of the key
/// `i`. When the cancel of a drag puts back a selection, the texts that a
/// person typed over it come back with it (see `Selected`).
pub(super) fn use_region_fields(
    selection: Signal<Option<Selected>>,
    rendered: ReadSignal<RenderedState>,
) -> RegionFields {
    let typed = use_signal(Default::default);
    let typed_over = use_signal(|| None);
    RegionFields {
        selection,
        rendered,
        typed,
        typed_over,
    }
}

impl RegionFields {
    /// The frame of a panel that applies a filter to a region. `rest` comes
    /// after the two fields.
    pub(super) fn panel(self, heading: &'static str, rest: Element) -> Element {
        rest
    }

    /// The texts that the Start field and the End field show, in this order:
    /// the times of the selection after each filter of the project, or the
    /// typed texts when there is no selection or a person typed over it. The
    /// times of the selection follow each edit that changes the time map, so
    /// they stay on the selected content. A component that calls this function
    /// renders again when a text changes.
    pub(super) fn texts(self) -> [String; 2] {
        let typed_over = (self.typed_over)();
        let selected = (*self.selection.read())
            .filter(|&current| typed_over != Some(current))
            .and_then(|current| rendered_texts(current.region(), &self.rendered.read()));
        selected.unwrap_or_else(|| self.typed.read().clone())
    }

    /// A person typed `text` in the Start field. The End field keeps its text.
    pub(super) fn type_start(self, text: String) {
        let [_, end] = self.texts();
        self.type_over([text, end]);
    }

    /// A person typed `text` in the End field. The Start field keeps its text.
    pub(super) fn type_end(self, text: String) {
        let [start, _] = self.texts();
        self.type_over([start, text]);
    }

    /// Both fields show `texts`, and not the times of the selection.
    fn type_over(mut self, texts: [String; 2]) {
        self.typed.set(texts);
        self.typed_over.set(*self.selection.peek());
    }
}

/// The start and the end of `region`, a region of the project timeline, as
/// times of `rendered` in seconds. Each one is on a whole millisecond, as each
/// time that a pointer chooses on the timeline, so a person can read it and
/// edit it. The answer is `None` for a project that does not render, because it
/// has no time after its filters.
fn rendered_texts(region: Selection, rendered: &RenderedState) -> Option<[String; 2]> {
    let Some(Ok(rendered)) = rendered else {
        return None;
    };
    Some([region.start(), region.end()].map(|time| {
        let after = rendered.time_map.project_to_rendered(time.get());
        whole_millisecond(after).to_string()
    }))
}

#[cfg(test)]
mod tests;
