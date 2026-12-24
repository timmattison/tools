//! The table of values of a stream graph: the layers by the buckets.
//!
//! [`aggregate`] is a pure function. It has no clock, it reads no file, and it
//! takes the time zone as a parameter.

use std::num::NonZeroUsize;

use chrono::{NaiveDate, TimeZone};

use crate::reader::Entry;

/// The name of the layer that holds each layer after the largest ones.
pub const REST_NAME: &str = "other";
/// The name of the layer of the entries that do not name their project, their
/// model, or their tool.
pub const UNKNOWN_NAME: &str = "(unknown)";
/// The most buckets of one table. It is 27 years of days.
///
/// An entry with a wrong timestamp, for example in the year 9999, can make the
/// range very large, and a page of that size does not open.
pub const MAX_BUCKETS: usize = 10_000;

/// What the thickness of a layer counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The count of the entries.
    Messages,
    /// The sum of the input tokens and the output tokens. Each answer counts one
    /// time, although a transcript holds it on more than one line.
    Tokens,
}

/// What one layer is, with its measure.
///
/// A tool call has no tokens of its own, thus [`Layers::Tools`] has no measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layers {
    /// One layer for each project.
    Projects(Measure),
    /// One layer for each tool. The thickness is the count of the tool calls.
    Tools,
    /// One layer for each model. Only an answer has a model.
    Models(Measure),
}

/// The width of a bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    /// A calendar day.
    Day,
    /// An ISO week, which starts on a Monday.
    Week,
}

/// What a table holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Query {
    /// What one layer is.
    pub layers: Layers,
    /// The width of a bucket.
    pub bucket: Bucket,
    /// The first day of the range. `None` is the day of the first entry.
    pub since: Option<NaiveDate>,
    /// The last day of the range. `None` is the day of the last entry.
    pub until: Option<NaiveDate>,
    /// The count of the layers that keep their own name.
    pub top: NonZeroUsize,
}

/// One layer of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    /// The name of the project, the tool, or the model.
    pub name: String,
    /// Whether this layer is the sum of the layers after the largest ones.
    pub is_rest: bool,
    /// One value for each bucket.
    pub values: Vec<u64>,
}

impl Layer {
    /// The sum of the values. It stops at [`u64::MAX`].
    #[must_use]
    pub fn total(&self) -> u64 {
        self.values
            .iter()
            .fold(0, |sum, value| sum.saturating_add(*value))
    }
}

/// The values of a stream graph.
///
/// Each layer has one value for each bucket. Only [`Table::new`] makes a table,
/// thus each table obeys this rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    buckets: Vec<NaiveDate>,
    layers: Vec<Layer>,
}

impl Table {
    /// Makes a table of the first day of each bucket and the layers.
    ///
    /// `None` when a layer does not have one value for each bucket.
    #[must_use]
    pub fn new(buckets: Vec<NaiveDate>, layers: Vec<Layer>) -> Option<Self> {
        layers
            .iter()
            .all(|layer| layer.values.len() == buckets.len())
            .then_some(Self { buckets, layers })
    }

    /// The first day of each bucket, in the order of time.
    #[must_use]
    pub fn buckets(&self) -> &[NaiveDate] {
        &self.buckets
    }

    /// The layers, the largest first. The layer of the rest is the last one.
    #[must_use]
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }
}

/// There is no table to draw.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AggregateError {
    /// The range holds no value.
    #[error("the range holds no entry")]
    Empty,
    /// The range has more than [`MAX_BUCKETS`] buckets.
    #[error(
        "the range from {first} to {last} has {count} buckets, and a page holds at most {MAX_BUCKETS}"
    )]
    TooManyBuckets {
        /// The first day of the range.
        first: NaiveDate,
        /// The last day of the range.
        last: NaiveDate,
        /// The count of the buckets.
        count: usize,
    },
}

/// Puts the entries into the table that `query` asks for.
///
/// `zone` gives the calendar day of each entry. A bucket inside the range with
/// no entry has the value 0. A layer with no value in the range is not in the
/// table.
///
/// # Errors
///
/// Returns [`AggregateError::Empty`] when the range holds no value, and
/// [`AggregateError::TooManyBuckets`] when the range is too large for a page.
pub fn aggregate<Tz: TimeZone>(
    _entries: &[Entry],
    _query: &Query,
    _zone: &Tz,
) -> Result<Table, AggregateError> {
    Ok(Table {
        buckets: Vec::new(),
        layers: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{Answer, Role};
    use chrono::{FixedOffset, Utc};

    const BY_PROJECT: Query = Query {
        layers: Layers::Projects(Measure::Messages),
        bucket: Bucket::Day,
        since: None,
        until: None,
        top: NonZeroUsize::new(12).expect("12 is not 0"),
    };
    const BY_PROJECT_TOKENS: Query = Query {
        layers: Layers::Projects(Measure::Tokens),
        ..BY_PROJECT
    };

    fn user(time: &str, project: &str) -> Entry {
        Entry {
            time: time.parse().expect("a time"),
            project: Some(project.into()),
            role: Role::User,
        }
    }

    fn assistant(time: &str, project: &str, answer: Answer) -> Entry {
        Entry {
            role: Role::Assistant(answer),
            ..user(time, project)
        }
    }

    fn answer(id: &str, input_tokens: u64, output_tokens: u64) -> Answer {
        Answer {
            message_id: Some(id.into()),
            input_tokens,
            output_tokens,
            ..Answer::default()
        }
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().expect("a date")
    }

    /// The first day of each bucket, as text.
    fn buckets(table: &Table) -> Vec<String> {
        table.buckets().iter().map(ToString::to_string).collect()
    }

    /// The name and the values of each layer.
    fn layers(table: &Table) -> Vec<(&str, &[u64])> {
        table
            .layers()
            .iter()
            .map(|layer| (layer.name.as_str(), layer.values.as_slice()))
            .collect()
    }

    #[test]
    fn an_entry_goes_into_the_day_of_the_time_zone() {
        let entries = [user("2026-12-24T03:28:45Z", "a")];
        let new_york = FixedOffset::west_opt(5 * 3600).expect("an offset");

        let local = aggregate(&entries, &BY_PROJECT, &new_york).expect("a table");
        let utc = aggregate(&entries, &BY_PROJECT, &Utc).expect("a table");

        assert_eq!(buckets(&local), ["2026-12-23"]);
        assert_eq!(buckets(&utc), ["2026-12-24"]);
    }

    #[test]
    fn the_offset_of_each_entry_is_the_offset_of_its_own_date() {
        // New York is 4 hours after UTC in July, and 5 hours in December.
        let entries = [
            user("2026-07-02T04:30:00Z", "a"),
            user("2026-12-02T04:30:00Z", "a"),
        ];

        let table =
            aggregate(&entries, &BY_PROJECT, &chrono_tz::America::New_York).expect("a table");

        assert_eq!(table.buckets().first(), Some(&day("2026-07-02")));
        assert_eq!(table.buckets().last(), Some(&day("2026-12-01")));
    }

    #[test]
    fn a_monday_at_midnight_local_starts_a_new_iso_week() {
        let new_york = FixedOffset::west_opt(5 * 3600).expect("an offset");
        let entries = [
            // Sunday 2026-12-20 at 23:59:59 local, and Monday at 00:00:00.
            user("2026-12-21T04:59:59Z", "a"),
            user("2026-12-21T05:00:00Z", "a"),
            user("2026-12-22T05:00:00Z", "a"),
        ];
        let query = Query {
            bucket: Bucket::Week,
            ..BY_PROJECT
        };

        let table = aggregate(&entries, &query, &new_york).expect("a table");

        assert_eq!(buckets(&table), ["2026-12-14", "2026-12-21"]);
        assert_eq!(layers(&table), [("a", [1, 2].as_slice())]);
    }

    #[test]
    fn since_and_until_are_inclusive_and_an_empty_bucket_is_zero() {
        let entries = [
            user("2026-12-01T23:59:59Z", "a"),
            user("2026-12-02T00:00:00Z", "a"),
            user("2026-12-04T23:59:59Z", "b"),
            user("2026-12-05T00:00:00Z", "a"),
        ];
        let query = Query {
            since: Some(day("2026-12-02")),
            until: Some(day("2026-12-04")),
            ..BY_PROJECT
        };

        let table = aggregate(&entries, &query, &Utc).expect("a table");

        assert_eq!(buckets(&table), ["2026-12-02", "2026-12-03", "2026-12-04"]);
        assert_eq!(
            layers(&table),
            [("a", [1, 0, 0].as_slice()), ("b", [0, 0, 1].as_slice())]
        );
    }

    #[test]
    fn the_range_goes_from_since_to_until_when_the_entries_do_not_fill_it() {
        let query = Query {
            since: Some(day("2026-12-01")),
            until: Some(day("2026-12-04")),
            ..BY_PROJECT
        };

        let table = aggregate(&[user("2026-12-02T12:00:00Z", "a")], &query, &Utc).expect("a table");

        assert_eq!(layers(&table), [("a", [0, 1, 0, 0].as_slice())]);
    }

    #[test]
    fn a_week_holds_only_the_days_of_the_range() {
        let entries = [
            user("2026-12-22T12:00:00Z", "a"),
            user("2026-12-23T12:00:00Z", "a"),
        ];
        let query = Query {
            bucket: Bucket::Week,
            since: Some(day("2026-12-23")),
            ..BY_PROJECT
        };

        let table = aggregate(&entries, &query, &Utc).expect("a table");

        assert_eq!(buckets(&table), ["2026-12-21"]);
        assert_eq!(layers(&table), [("a", [1].as_slice())]);
    }

    #[test]
    fn the_layers_after_the_largest_ones_go_into_one_layer() {
        let mut entries = Vec::new();
        for (project, count) in [("small", 1), ("largest", 9), ("medium", 3), ("large", 5)] {
            for _ in 0..count {
                entries.push(user("2026-12-01T12:00:00Z", project));
            }
        }
        entries.push(user("2026-12-02T12:00:00Z", "small"));
        let query = Query {
            top: NonZeroUsize::new(2).expect("2 is not 0"),
            ..BY_PROJECT
        };

        let table = aggregate(&entries, &query, &Utc).expect("a table");

        assert_eq!(
            layers(&table),
            [
                ("largest", [9, 0].as_slice()),
                ("large", [5, 0].as_slice()),
                (REST_NAME, [4, 1].as_slice()),
            ]
        );
        let rest: Vec<bool> = table.layers().iter().map(|layer| layer.is_rest).collect();
        assert_eq!(rest, [false, false, true]);
    }

    #[test]
    fn there_is_no_rest_when_each_layer_keeps_its_name() {
        let entries = [
            user("2026-12-01T12:00:00Z", "b"),
            user("2026-12-01T12:00:00Z", "a"),
        ];
        let query = Query {
            top: NonZeroUsize::new(2).expect("2 is not 0"),
            ..BY_PROJECT
        };

        let table = aggregate(&entries, &query, &Utc).expect("a table");

        // Two layers with the same total are in the order of their names.
        assert_eq!(
            layers(&table),
            [("a", [1].as_slice()), ("b", [1].as_slice())]
        );
    }

    #[test]
    fn tokens_are_the_sum_of_the_input_and_the_output() {
        let entries = [
            assistant("2026-12-01T12:00:00Z", "a", answer("msg_1", 3, 40)),
            assistant("2026-12-01T12:00:00Z", "a", answer("msg_2", 500, 6_000)),
            // A prompt has no tokens, and an answer with no usage has none.
            user("2026-12-01T12:00:00Z", "prompts only"),
            assistant("2026-12-01T12:00:00Z", "no usage", Answer::default()),
        ];

        let table = aggregate(&entries, &BY_PROJECT_TOKENS, &Utc).expect("a table");

        assert_eq!(layers(&table), [("a", [6_543].as_slice())]);
    }

    #[test]
    fn the_tokens_of_one_answer_on_more_than_one_line_count_one_time() {
        let entries = [
            // A copy of the session in a different project, with a later time.
            assistant("2026-12-03T12:00:00Z", "copy", answer("msg_1", 3, 40)),
            assistant("2026-12-01T12:00:00Z", "a", answer("msg_1", 3, 1)),
            assistant("2026-12-02T12:00:00Z", "a", answer("msg_1", 3, 40)),
            // An answer with no ID is always its own answer.
            assistant(
                "2026-12-01T12:00:00Z",
                "a",
                Answer {
                    message_id: None,
                    ..answer("", 100, 0)
                },
            ),
            assistant(
                "2026-12-01T12:00:00Z",
                "a",
                Answer {
                    message_id: None,
                    ..answer("", 100, 0)
                },
            ),
        ];

        let tokens = aggregate(&entries, &BY_PROJECT_TOKENS, &Utc).expect("a table");
        let messages = aggregate(&entries, &BY_PROJECT, &Utc).expect("a table");

        // The first line gives the day and the project. The largest usage is the
        // complete one.
        assert_eq!(layers(&tokens), [("a", [243].as_slice())]);
        assert_eq!(
            layers(&messages),
            [("a", [3, 1, 0].as_slice()), ("copy", [0, 0, 1].as_slice())]
        );
    }

    #[test]
    fn a_very_large_usage_does_not_cause_a_panic() {
        let entries = [
            assistant("2026-12-01T12:00:00Z", "a", answer("1", u64::MAX, u64::MAX)),
            assistant("2026-12-01T12:00:00Z", "a", answer("2", u64::MAX, 1)),
            assistant("2026-12-02T12:00:00Z", "a", answer("3", u64::MAX, 0)),
            assistant("2026-12-02T12:00:00Z", "b", answer("4", u64::MAX, 0)),
            assistant("2026-12-02T12:00:00Z", "c", answer("5", u64::MAX, 0)),
        ];
        let query = Query {
            top: NonZeroUsize::MIN,
            ..BY_PROJECT_TOKENS
        };

        let table = aggregate(&entries, &query, &Utc).expect("a table");

        assert_eq!(
            layers(&table),
            [
                ("a", [u64::MAX, u64::MAX].as_slice()),
                (REST_NAME, [0, u64::MAX].as_slice()),
            ]
        );
    }

    #[test]
    fn a_tool_layer_counts_each_tool_call() {
        let answer = Answer {
            tools: vec!["Read".into(), "Bash".into(), "Read".into()],
            ..answer("msg_1", 3, 40)
        };
        let entries = [
            assistant("2026-12-01T12:00:00Z", "a", answer),
            user("2026-12-01T12:00:00Z", "a"),
        ];
        let query = Query {
            layers: Layers::Tools,
            ..BY_PROJECT
        };

        let table = aggregate(&entries, &query, &Utc).expect("a table");

        assert_eq!(
            layers(&table),
            [("Read", [2].as_slice()), ("Bash", [1].as_slice())]
        );
    }

    #[test]
    fn a_model_layer_counts_the_answers_and_no_prompt() {
        let opus = Answer {
            model: Some("claude-opus-5-5".into()),
            ..answer("msg_1", 3, 40)
        };
        let entries = [
            assistant("2026-12-01T12:00:00Z", "a", opus.clone()),
            assistant("2026-12-01T12:00:00Z", "a", opus),
            assistant("2026-12-01T12:00:00Z", "a", answer("msg_2", 1, 1)),
            user("2026-12-01T12:00:00Z", "a"),
        ];
        let query = |measure| Query {
            layers: Layers::Models(measure),
            ..BY_PROJECT
        };

        let messages = aggregate(&entries, &query(Measure::Messages), &Utc).expect("a table");
        let tokens = aggregate(&entries, &query(Measure::Tokens), &Utc).expect("a table");

        assert_eq!(
            layers(&messages),
            [
                ("claude-opus-5-5", [2].as_slice()),
                (UNKNOWN_NAME, [1].as_slice())
            ]
        );
        assert_eq!(
            layers(&tokens),
            [
                ("claude-opus-5-5", [43].as_slice()),
                (UNKNOWN_NAME, [2].as_slice())
            ]
        );
    }

    #[test]
    fn an_entry_with_no_project_goes_into_the_layer_of_the_unknown() {
        let entry = Entry {
            project: None,
            ..user("2026-12-01T12:00:00Z", "")
        };

        let table = aggregate(&[entry], &BY_PROJECT, &Utc).expect("a table");

        assert_eq!(layers(&table), [(UNKNOWN_NAME, [1].as_slice())]);
    }

    #[test]
    fn a_range_with_no_entry_is_an_error() {
        let query = Query {
            since: Some(day("2027-01-01")),
            ..BY_PROJECT
        };

        for entries in [vec![], vec![user("2026-12-01T12:00:00Z", "a")]] {
            assert_eq!(
                aggregate(&entries, &query, &Utc),
                Err(AggregateError::Empty)
            );
        }
    }

    #[test]
    fn a_range_that_is_too_large_for_a_page_is_an_error() {
        let entries = [
            user("0001-01-01T00:00:00Z", "a"),
            user("2026-12-01T12:00:00Z", "a"),
            user("9999-12-31T23:59:59Z", "a"),
        ];

        let error = aggregate(&entries, &BY_PROJECT, &Utc).expect_err("the range is too large");

        assert_eq!(
            error,
            AggregateError::TooManyBuckets {
                first: day("0001-01-01"),
                last: day("9999-12-31"),
                count: 3_652_059,
            }
        );
    }

    #[test]
    fn the_first_and_the_last_date_of_the_calendar_do_not_cause_a_panic() {
        let query = Query {
            bucket: Bucket::Week,
            since: Some(NaiveDate::MIN),
            until: Some(NaiveDate::MAX),
            ..BY_PROJECT
        };

        let result = aggregate(&[user("2026-12-01T12:00:00Z", "a")], &query, &Utc);

        assert!(
            matches!(result, Err(AggregateError::TooManyBuckets { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn a_table_with_a_layer_of_a_wrong_length_does_not_exist() {
        let layer = |values| Layer {
            name: "a".to_owned(),
            is_rest: false,
            values,
        };
        let days = vec![day("2026-12-01"), day("2026-12-02")];

        assert!(Table::new(days.clone(), vec![layer(vec![1, 2])]).is_some());
        assert_eq!(Table::new(days, vec![layer(vec![1])]), None);
    }
}
