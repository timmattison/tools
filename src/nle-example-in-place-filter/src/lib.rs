//! An example filter of the in-place form. It resets the colors at the end of
//! its region, thus a color of the region does not change the output after it.

use nle_plugin_guest::{Event, EventKind, InPlaceFilter, OptionEntry, RegionView};

/// The escape sequence that resets the colors and the style of the text.
const RESET: &str = "\x1b[0m";

struct ResetColors;

impl InPlaceFilter for ResetColors {
    fn apply(
        mut events: Vec<Event>,
        region: RegionView,
        _options: Vec<OptionEntry>,
    ) -> Result<Vec<Event>, String> {
        // Nothing comes after an open region, thus the last screen of the
        // recording keeps its colors.
        if !region.open {
            events.push(Event {
                time: region.length,
                kind: EventKind::Output,
                data: RESET.to_owned(),
            });
        }
        Ok(events)
    }
}

nle_plugin_guest::export_in_place_filter!(ResetColors);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_that_is_not_open_gets_one_event_at_its_length() {
        let apply = |open| {
            let region = RegionView { length: 2.5, open };
            ResetColors::apply(Vec::new(), region, Vec::new()).expect("the filter answers")
        };
        assert_eq!(apply(true), []);
        let reset = Event {
            time: 2.5,
            kind: EventKind::Output,
            data: RESET.to_owned(),
        };
        assert_eq!(apply(false), [reset]);
    }
}
