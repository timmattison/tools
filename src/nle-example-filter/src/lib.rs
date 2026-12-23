//! An example filter of the event form. It moves each event to the nearest step
//! of a time grid.

use nle_plugin_guest::{log, Event, Filter, OptionEntry, OptionValue};

struct SnapToGrid;

impl Filter for SnapToGrid {
    fn apply(mut events: Vec<Event>, options: Vec<OptionEntry>) -> Result<Vec<Event>, String> {
        let seconds = options
            .iter()
            .find(|option| option.key == "seconds")
            .map(|option| &option.value);
        let Some(OptionValue::Number(seconds)) = seconds else {
            return Err("the option `seconds` is not a number".to_owned());
        };
        snap_to_grid(&mut events, *seconds);
        log::write(
            log::Level::Info,
            &format!("moved {} events to the grid", events.len()),
        );
        Ok(events)
    }
}

nle_plugin_guest::export_filter!(SnapToGrid);

/// Moves each event to the nearest step of a time grid. The grid starts at the
/// start of the region, and one step is `seconds` long. The number of the events
/// stays the same, thus the editor moves a chapter with its event.
fn snap_to_grid(events: &mut [Event], seconds: f64) {
    for event in events {
        event.time = (event.time / seconds).round() * seconds;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nle_plugin_guest::EventKind;

    fn event(time: f64, kind: EventKind, data: &str) -> Event {
        Event {
            time,
            kind,
            data: data.to_owned(),
        }
    }

    #[test]
    fn each_event_moves_to_the_nearest_step() {
        let mut events = vec![
            event(0.125, EventKind::Output, "$ "),
            event(1.125, EventKind::Input, "日本語"),
            event(1.375, EventKind::Input, "\r"),
            event(2.5, EventKind::Output, "\r\n"),
        ];
        snap_to_grid(&mut events, 0.5);
        assert_eq!(
            events,
            [
                event(0.0, EventKind::Output, "$ "),
                event(1.0, EventKind::Input, "日本語"),
                event(1.5, EventKind::Input, "\r"),
                event(2.5, EventKind::Output, "\r\n"),
            ]
        );
    }
}
