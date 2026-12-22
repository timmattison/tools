//! The Start and End fields of a panel that applies a filter to a region. A
//! region that a person selects on the timeline fills them, and a person can
//! also type them.

use dioxus::prelude::*;

use crate::timeline::Selection;

/// The Start and End fields of one panel, in seconds. The panel shows `texts`
/// in its two inputs, and sends the text that a person types to `type_start`
/// and `type_end`.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct RegionFields {
    /// The region that a person selected on the timeline, or `None`.
    selection: Signal<Option<Selection>>,
    /// The start and the end that a person typed.
    typed: Signal<[String; 2]>,
}

/// The Start and End fields of a panel, both empty until a person types in
/// them or `selection` holds a region.
pub(super) fn use_region_fields(selection: Signal<Option<Selection>>) -> RegionFields {
    RegionFields {
        selection,
        typed: use_signal(Default::default),
    }
}

impl RegionFields {
    /// The texts that the Start field and the End field show, in this order:
    /// the times of the selection, or the typed texts when there is no
    /// selection. A component that calls this function renders again when a
    /// text changes.
    pub(super) fn texts(self) -> [String; 2] {
        match *self.selection.read() {
            Some(region) => [region.start(), region.end()].map(|time| time.get().to_string()),
            None => self.typed.read().clone(),
        }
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
