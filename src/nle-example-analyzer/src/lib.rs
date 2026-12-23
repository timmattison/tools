//! An example analyzer. It marks each pause of the recording, and it measures
//! the longest one. An analyzer changes no event.

use nle_plugin_guest::{Analysis, Analyzer, Event, Mark, Metric, OptionEntry, OptionValue};

struct FindPauses;

impl Analyzer for FindPauses {
    fn analyze(events: Vec<Event>, options: Vec<OptionEntry>) -> Result<Analysis, String> {
        let seconds = options
            .iter()
            .find(|option| option.key == "seconds")
            .map(|option| &option.value);
        let Some(OptionValue::Number(seconds)) = seconds else {
            return Err("the option `seconds` is not a number".to_owned());
        };
        Ok(find_pauses(&events, *seconds))
    }
}

nle_plugin_guest::export_analyzer!(FindPauses);

/// Marks the start of each pause. A pause is a time of `seconds` or more between
/// two events. The metrics are the count of the pauses and the length of the
/// longest one, which is 0 when there is no pause.
fn find_pauses(events: &[Event], seconds: f64) -> Analysis {
    let mut markers = Vec::new();
    let mut count = 0.0;
    let mut longest = 0.0_f64;
    for (event, next) in events.iter().zip(events.iter().skip(1)) {
        let length = next.time - event.time;
        if length >= seconds {
            count += 1.0;
            longest = longest.max(length);
            markers.push(Mark {
                time: event.time,
                label: format!("pause of {length:.1} s"),
            });
        }
    }
    Analysis {
        markers,
        metrics: vec![
            Metric {
                name: "Pauses".to_owned(),
                value: count,
                unit: None,
            },
            Metric {
                name: "Longest pause".to_owned(),
                value: longest,
                unit: Some("s".to_owned()),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nle_plugin_guest::EventKind;

    fn event(time: f64) -> Event {
        Event {
            time,
            kind: EventKind::Output,
            data: "日本語".to_owned(),
        }
    }

    /// The metrics for `count` pauses with a longest one of `longest` seconds.
    fn metrics(count: f64, longest: f64) -> [Metric; 2] {
        [
            Metric {
                name: "Pauses".to_owned(),
                value: count,
                unit: None,
            },
            Metric {
                name: "Longest pause".to_owned(),
                value: longest,
                unit: Some("s".to_owned()),
            },
        ]
    }

    #[test]
    fn each_pause_gets_a_marker_at_its_start() {
        let events = [0.0, 0.5, 2.5, 3.0, 7.25].map(event);

        let analysis = find_pauses(&events, 2.0);

        let marker = |time, label: &str| Mark {
            time,
            label: label.to_owned(),
        };
        assert_eq!(
            analysis.markers,
            [marker(0.5, "pause of 2.0 s"), marker(3.0, "pause of 4.2 s")]
        );
        assert_eq!(analysis.metrics, metrics(2.0, 4.25));
    }

    #[test]
    fn a_recording_with_no_pause_gets_no_marker_and_zeros() {
        for events in [&[][..], &[event(1.0)], &[event(1.0), event(1.5)]] {
            let analysis = find_pauses(events, 2.0);

            assert_eq!(analysis.markers, []);
            assert_eq!(analysis.metrics, metrics(0.0, 0.0));
        }
    }
}
