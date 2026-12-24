//! An example filter of the span form. It plays its region faster or slower, as
//! the native time dilation filter of the editor does.

use nle_plugin_guest::{
    Event, Knot, Mark, OptionEntry, OptionValue, Span, SpanContext, SpanFilter,
};

struct TimeDilation;

impl SpanFilter for TimeDilation {
    fn apply(
        region: Span,
        _context: SpanContext,
        options: Vec<OptionEntry>,
    ) -> Result<Span, String> {
        let speed = options
            .iter()
            .find(|option| option.key == "speed")
            .map(|option| &option.value);
        let Some(OptionValue::Number(speed)) = speed else {
            return Err("the option `speed` is not a number".to_owned());
        };
        Ok(dilate(region, *speed))
    }
}

nle_plugin_guest::export_span_filter!(TimeDilation);

/// Divides each time of `region` by `speed`.
fn dilate(region: Span, speed: f64) -> Span {
    let length = region.length / speed;
    Span {
        events: region
            .events
            .into_iter()
            .map(|event| Event {
                time: event.time / speed,
                ..event
            })
            .collect(),
        length,
        marks: region
            .marks
            .into_iter()
            .map(|mark| Mark {
                time: mark.time / speed,
                ..mark
            })
            .collect(),
        // The two ends of the region. Between them, a time moves linearly.
        knots: vec![
            Knot {
                before: 0.0,
                after: 0.0,
            },
            Knot {
                before: region.length,
                after: length,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_of_two_halves_each_time() {
        let region = Span {
            events: Vec::new(),
            length: 4.0,
            marks: vec![Mark {
                time: 3.0,
                label: "日本語".to_owned(),
            }],
            knots: Vec::new(),
        };
        let answer = dilate(region, 2.0);
        assert_eq!(answer.length, 2.0);
        assert_eq!(answer.marks[0].time, 1.5);
        assert_eq!(answer.knots[1].after, 2.0);
    }
}
