//! An example filter of the event form. It adds a pause after each Enter key,
//! so a viewer can read the command.

use nle_plugin_guest::{log, Event, EventKind, Filter, OptionEntry, OptionValue};

struct PauseAfterEnter;

impl Filter for PauseAfterEnter {
    fn apply(events: Vec<Event>, options: Vec<OptionEntry>) -> Result<Vec<Event>, String> {
        let seconds = options
            .iter()
            .find(|option| option.key == "seconds")
            .map(|option| &option.value);
        let Some(OptionValue::Number(seconds)) = seconds else {
            return Err("the option `seconds` is not a number".to_owned());
        };
        let (events, pauses) = pause_after_enter(events, *seconds);
        log::write(log::Level::Info, &format!("added {pauses} pauses"));
        Ok(events)
    }
}

nle_plugin_guest::export_filter!(PauseAfterEnter);

/// Moves each event by `seconds` for each Enter key before it, and gives the
/// number of Enter keys. One input can hold more than one Enter key, for example
/// after a paste.
fn pause_after_enter(events: Vec<Event>, seconds: f64) -> (Vec<Event>, u32) {
    let mut pauses = 0;
    let mut end = 0.0;
    let mut events: Vec<Event> = events
        .into_iter()
        .map(|event| {
            let time = event.time + f64::from(pauses) * seconds;
            if event.kind == EventKind::Input {
                event.data.matches('\r').for_each(|_| pauses += 1);
            }
            end = event.time + f64::from(pauses) * seconds;
            Event { time, ..event }
        })
        .collect();
    // The editor moves the events after the region as far as the last event of
    // the region moves. Thus an event with no text holds a pause at the end.
    if events.last().is_some_and(|last| last.time < end) {
        events.push(Event {
            time: end,
            kind: EventKind::Output,
            data: String::new(),
        });
    }
    (events, pauses)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(time: f64, kind: EventKind, data: &str) -> Event {
        Event {
            time,
            kind,
            data: data.to_owned(),
        }
    }

    #[test]
    fn each_enter_key_moves_the_later_events() {
        let (events, pauses) = pause_after_enter(
            vec![
                event(0.0, EventKind::Input, "ls"),
                event(1.0, EventKind::Input, "\r"),
                event(1.0, EventKind::Output, "\r\n"),
                event(2.0, EventKind::Input, "\r"),
                event(3.0, EventKind::Output, "$ "),
            ],
            0.5,
        );
        let times: Vec<f64> = events.iter().map(|event| event.time).collect();
        assert_eq!(times, [0.0, 1.0, 1.5, 2.5, 4.0]);
        assert_eq!(pauses, 2);
    }

    /// The editor moves the events after the region as far as the last event of
    /// the answer moves.
    #[test]
    fn an_enter_key_at_the_end_adds_an_empty_event_after_its_pause() {
        let enter = event(1.0, EventKind::Input, "\r");
        let (events, pauses) = pause_after_enter(vec![enter.clone()], 0.5);
        assert_eq!(events, [enter, event(1.5, EventKind::Output, "")]);
        assert_eq!(pauses, 1);
    }

    #[test]
    fn each_enter_key_of_one_input_adds_a_pause() {
        let pasted = event(1.0, EventKind::Input, "ls\rpwd\r");
        let output = event(2.0, EventKind::Output, "$ ");
        let (events, pauses) = pause_after_enter(vec![pasted, output], 0.5);
        assert_eq!(events[1].time, 3.0);
        assert_eq!(pauses, 2);
    }
}
