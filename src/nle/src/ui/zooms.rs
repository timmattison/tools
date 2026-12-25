//! The zoom panel of the properties sidebar: a form to add, edit, and remove
//! zooms, and the list of the zooms of the project.
//!
//! The start of a zoom is a time on the timeline before the filters, from a text
//! field, like the start of an annotation. The preview shows no zoom, thus the
//! panel names the cells of the region with numbers.

use dioxus::prelude::*;

use super::Document;
use crate::types::Seconds;
use crate::zoom::{ZoomContent, ZoomMarker};

/// The text of the zoom form, and the marker that the form edits.
#[derive(Clone, Debug, Default, PartialEq)]
struct Form {
    start: String,
    duration: String,
    level: String,
    first_row: String,
    last_row: String,
    first_column: String,
    last_column: String,
    transition: String,
    /// The marker that the form edits, as the project held it when Edit put it
    /// in the form. `None` when the form adds a marker.
    target: Option<ZoomMarker>,
}

impl Form {
    fn from_marker(_marker: &ZoomMarker) -> Self {
        Self::default()
    }

    fn read(&self) -> Result<(Seconds, Seconds, ZoomContent), String> {
        Err(String::new())
    }

    fn for_zooms(&self, _zooms: &[ZoomMarker]) -> Self {
        self.clone()
    }
}

/// The zoom panel.
#[component]
pub(super) fn ZoomsPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let _ = (loaded, on_result);
    rsx! {}
}

#[cfg(test)]
mod tests;
