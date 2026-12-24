//! The table of values of a stream graph: the layers by the buckets.
//!
//! [`aggregate`] is a pure function. It has no clock, it reads no file, and it
//! takes the time zone as a parameter.

use std::cmp::Reverse;
use std::collections::hash_map::{Entry as Slot, HashMap};
use std::num::NonZeroUsize;
use std::ops::RangeInclusive;

use chrono::{Datelike, Days, NaiveDate, TimeZone};
use clap::ValueEnum;

use crate::reader::{Answer, Entry, Role};
use crate::source::DateRange;

/// The name of the layer that holds each layer after the largest ones.
pub const REST_NAME: &str = "other";
/// The name of that layer when a project, a tool, or a model that keeps its
/// name has the name [`REST_NAME`].
pub const REST_NAME_BESIDE_OTHER: &str = "(other)";
/// The name of the layer of the entries that do not name their project, their
/// model, or their tool.
pub const UNKNOWN_NAME: &str = "(unknown)";
/// The most buckets of one table. It is 27 years of days.
///
/// An entry with a wrong timestamp, for example in the year 9999, can make the
/// range very large, and a page of that size does not open.
pub const MAX_BUCKETS: usize = 10_000;

/// What the thickness of a layer counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Measure {
    /// The count of the entries
    Messages,
    /// The sum of the input tokens and the output tokens. Each answer counts one time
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
    /// Each ID of a call counts one time.
    Tools,
    /// One layer for each model. Only an answer has a model.
    Models(Measure),
}

impl Layers {
    /// The name of what the thickness of a layer counts.
    #[must_use]
    pub const fn unit(self) -> &'static str {
        match self {
            Self::Projects(Measure::Messages) | Self::Models(Measure::Messages) => "messages",
            Self::Projects(Measure::Tokens) | Self::Models(Measure::Tokens) => "tokens",
            Self::Tools => "tool calls",
        }
    }
}

/// The width of a bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Bucket {
    /// A calendar day
    Day,
    /// An ISO week, which starts on a Monday
    Week,
}

impl Bucket {
    /// The count of the days of one bucket.
    const fn days(self) -> u64 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
        }
    }

    /// The first day of the bucket that holds `date`.
    fn first_day(self, date: NaiveDate) -> NaiveDate {
        let days_after_start = match self {
            Self::Day => 0,
            Self::Week => date.weekday().num_days_from_monday(),
        };
        // The first week of the calendar has no Monday, thus it starts on its
        // first date.
        date.checked_sub_days(Days::new(days_after_start.into()))
            .unwrap_or(NaiveDate::MIN)
    }

    /// The count of the buckets from the bucket that starts on `start` to the
    /// bucket that holds `date`. `None` when `date` is before `start`.
    fn index_of(self, date: NaiveDate, start: NaiveDate) -> Option<usize> {
        let days = u64::try_from(date.signed_duration_since(start).num_days()).ok()?;
        usize::try_from(days / self.days()).ok()
    }
}

/// What a table holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Query {
    /// What one layer is.
    pub layers: Layers,
    /// The width of a bucket.
    pub bucket: Bucket,
    /// The first day of the range. `None` is the day of the first entry with a
    /// value above 0.
    pub since: Option<NaiveDate>,
    /// The last day of the range. `None` is the day of the last entry with a
    /// value above 0.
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
    days: RangeInclusive<NaiveDate>,
    buckets: Vec<NaiveDate>,
    layers: Vec<Layer>,
}

impl Table {
    /// Makes a table of the days of the range, the first day of each bucket, and
    /// the layers.
    ///
    /// `None` when a layer does not have one value for each bucket.
    #[must_use]
    pub fn new(
        days: RangeInclusive<NaiveDate>,
        buckets: Vec<NaiveDate>,
        layers: Vec<Layer>,
    ) -> Option<Self> {
        layers
            .iter()
            .all(|layer| layer.values.len() == buckets.len())
            .then_some(Self {
                days,
                buckets,
                layers,
            })
    }

    /// The first and the last day of the range. The first bucket can start
    /// before the first day, because a week starts on a Monday.
    #[must_use]
    pub fn days(&self) -> &RangeInclusive<NaiveDate> {
        &self.days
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
    entries: &[Entry],
    query: &Query,
    zone: &Tz,
) -> Result<Table, AggregateError> {
    let range = DateRange {
        since: query.since,
        until: query.until,
    };
    let mut sums: HashMap<&str, HashMap<NaiveDate, u64>> = HashMap::new();
    for (entry, name, value) in values(entries, query.layers) {
        let date = day_of(entry, zone);
        if value > 0 && range.contains(date) {
            let sum = sums.entry(name).or_default().entry(date).or_default();
            *sum = sum.saturating_add(value);
        }
    }

    let dates = || sums.values().flat_map(HashMap::keys).copied();
    let (Some(earliest), Some(latest)) = (dates().min(), dates().max()) else {
        return Err(AggregateError::Empty);
    };
    let first = query.since.unwrap_or(earliest);
    let last = query.until.unwrap_or(latest);
    let start = query.bucket.first_day(first);
    let count = query
        .bucket
        .index_of(last, start)
        .map_or(0, |index| index.saturating_add(1));
    if count > MAX_BUCKETS {
        return Err(AggregateError::TooManyBuckets { first, last, count });
    }

    let layers = sums
        .into_iter()
        .map(|(name, days)| {
            let mut values = vec![0_u64; count];
            for (date, value) in days {
                let bucket = query
                    .bucket
                    .index_of(date, start)
                    .and_then(|index| values.get_mut(index));
                if let Some(sum) = bucket {
                    *sum = sum.saturating_add(value);
                }
            }
            Layer {
                name: name.to_owned(),
                is_rest: false,
                values,
            }
        })
        .collect();
    Ok(Table {
        days: first..=last,
        buckets: (0..)
            .step_by(usize::try_from(query.bucket.days()).unwrap_or(1))
            .map_while(|days| start.checked_add_days(Days::new(days)))
            .take(count)
            .collect(),
        layers: largest(layers, query.top),
    })
}

/// The total of all projects for each day that has an entry.
///
/// `zone` gives the calendar day of each entry, and `measure` counts as it does
/// in [`aggregate`]. A total stops at [`u64::MAX`].
#[must_use]
pub fn daily_totals<Tz: TimeZone>(
    entries: &[Entry],
    measure: Measure,
    zone: &Tz,
) -> HashMap<NaiveDate, u64> {
    let mut totals = HashMap::new();
    for (entry, _, value) in values(entries, Layers::Projects(measure)) {
        let total: &mut u64 = totals.entry(day_of(entry, zone)).or_default();
        *total = total.saturating_add(value);
    }
    totals
}

/// The calendar day of an entry.
fn day_of<Tz: TimeZone>(entry: &Entry, zone: &Tz) -> NaiveDate {
    entry.time.with_timezone(zone).date_naive()
}

/// The value of each entry, with the name of the layer that it belongs to.
fn values(entries: &[Entry], layers: Layers) -> Vec<(&Entry, &str, u64)> {
    let measured = |measure: Measure| match measure {
        Measure::Messages => vec![1; entries.len()],
        Measure::Tokens => token_values(entries),
    };
    match layers {
        Layers::Projects(measure) => entries
            .iter()
            .zip(measured(measure))
            .map(|(entry, value)| {
                let project = entry.project.as_deref().unwrap_or(UNKNOWN_NAME);
                (entry, project, value)
            })
            .collect(),
        Layers::Models(measure) => entries
            .iter()
            .zip(measured(measure))
            .filter_map(|(entry, value)| {
                let answer = answer_of(entry)?;
                let model = answer.model.as_deref().unwrap_or(UNKNOWN_NAME);
                Some((entry, model, value))
            })
            .collect(),
        Layers::Tools => tool_calls(entries),
    }
}

/// The value of each tool call, with the entry and the name of its tool.
///
/// A copy of a session repeats the ID of a call, and a copy is not a second
/// call. Thus only the earliest entry of an ID counts it.
fn tool_calls(entries: &[Entry]) -> Vec<(&Entry, &str, u64)> {
    let mut values = Vec::new();
    // The earliest entry of each ID, and the name of the tool.
    let mut calls: HashMap<&str, (&Entry, &str)> = HashMap::new();
    for entry in entries {
        let Some(answer) = answer_of(entry) else {
            continue;
        };
        for call in &answer.tools {
            let Some(id) = call.id.as_deref() else {
                values.push((entry, &*call.name, 1));
                continue;
            };
            match calls.entry(id) {
                Slot::Vacant(slot) => {
                    slot.insert((entry, &call.name));
                }
                Slot::Occupied(mut slot) => {
                    if entry.time < slot.get().0.time {
                        slot.insert((entry, &call.name));
                    }
                }
            }
        }
    }
    values.extend(calls.into_values().map(|(entry, name)| (entry, name, 1)));
    values
}

/// The answer of an entry of the model.
fn answer_of(entry: &Entry) -> Option<&Answer> {
    match &entry.role {
        Role::User => None,
        Role::Assistant(answer) => Some(answer),
    }
}

/// The tokens of each entry, in the order of `entries`.
///
/// A transcript holds one answer on more than one line, and a copy of a session
/// holds it in more than one file. Each line repeats the ID. Thus only the
/// earliest line of an ID gets the tokens, and each other line gets 0.
/// Some lines hold the usage of an answer that was not complete, thus the
/// largest usage counts.
fn token_values(entries: &[Entry]) -> Vec<u64> {
    let mut values = vec![0; entries.len()];
    // The index of the earliest line of each ID, and the largest usage.
    let mut answers: HashMap<&str, (usize, &Entry, u64)> = HashMap::new();
    for (index, (entry, value)) in entries.iter().zip(&mut values).enumerate() {
        let Some(answer) = answer_of(entry) else {
            continue;
        };
        let tokens = answer.input_tokens.saturating_add(answer.output_tokens);
        let Some(id) = answer.message_id.as_deref() else {
            *value = tokens;
            continue;
        };
        match answers.entry(id) {
            Slot::Vacant(slot) => {
                slot.insert((index, entry, tokens));
            }
            Slot::Occupied(mut slot) => {
                let (first_index, first, largest) = slot.get_mut();
                *largest = tokens.max(*largest);
                if entry.time < first.time {
                    (*first_index, *first) = (index, entry);
                }
            }
        }
    }
    for (index, _, tokens) in answers.into_values() {
        if let Some(value) = values.get_mut(index) {
            *value = tokens;
        }
    }
    values
}

/// Keeps the `top` largest layers, the largest first, and adds the others into
/// one last layer. Two layers with the same total are in the order of their
/// names. The last layer is [`REST_NAME_BESIDE_OTHER`] when a kept layer is
/// [`REST_NAME`].
fn largest(mut layers: Vec<Layer>, top: NonZeroUsize) -> Vec<Layer> {
    layers.sort_by_cached_key(|layer| (Reverse(layer.total()), layer.name.clone()));
    let others = layers.split_off(top.get().min(layers.len()));
    let rest = others.into_iter().reduce(|mut rest, layer| {
        for (sum, value) in rest.values.iter_mut().zip(layer.values) {
            *sum = sum.saturating_add(value);
        }
        rest
    });
    let rest_name = if layers.iter().any(|layer| layer.name == REST_NAME) {
        REST_NAME_BESIDE_OTHER
    } else {
        REST_NAME
    };
    layers.extend(rest.map(|rest| Layer {
        name: rest_name.to_owned(),
        is_rest: true,
        ..rest
    }));
    layers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{Answer, Role, ToolCall};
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
    fn the_rest_has_its_own_name_beside_a_layer_with_the_name_other() {
        let entries_of = |counts: [(&str, usize); 3]| -> Vec<Entry> {
            counts
                .into_iter()
                .flat_map(|(project, count)| {
                    std::iter::repeat_n(project, count)
                        .map(|project| user("2026-12-01T12:00:00Z", project))
                })
                .collect()
        };
        let query = Query {
            top: NonZeroUsize::MIN,
            ..BY_PROJECT
        };

        let kept = entries_of([("other", 2), ("a", 1), ("b", 1)]);
        let table = aggregate(&kept, &query, &Utc).expect("a table");

        assert_eq!(
            layers(&table),
            [
                ("other", [2].as_slice()),
                (REST_NAME_BESIDE_OTHER, [2].as_slice())
            ]
        );
        let rest: Vec<bool> = table.layers().iter().map(|layer| layer.is_rest).collect();
        assert_eq!(rest, [false, true]);

        // A small layer with the name `other` goes into the rest.
        let small = entries_of([("a", 3), ("b", 1), ("other", 1)]);
        let table = aggregate(&small, &query, &Utc).expect("a table");

        assert_eq!(
            layers(&table),
            [("a", [3].as_slice()), ("other", [2].as_slice())]
        );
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
            assistant("2026-12-03T12:00:00Z", "copy", answer("msg_1", 3, 20)),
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
            tools: ["Read", "Bash", "Read"]
                .map(|name| ToolCall {
                    id: None,
                    name: name.into(),
                })
                .into(),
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
    fn a_daily_total_is_the_sum_of_all_projects_on_the_day_of_the_time_zone() {
        let new_york = FixedOffset::west_opt(5 * 3600).expect("an offset");
        let entries = [
            // This entry is on 1 December in New York.
            user("2026-12-02T03:00:00Z", "a"),
            user("2026-12-02T12:00:00Z", "a"),
            assistant("2026-12-02T12:00:00Z", "b", answer("msg_1", 3, 40)),
            // A second line of the same answer, and an answer of a third project.
            assistant("2026-12-02T12:00:01Z", "b", answer("msg_1", 3, 1)),
            assistant("2026-12-02T13:00:00Z", "c", answer("msg_2", 500, 6_000)),
        ];

        let messages = daily_totals(&entries, Measure::Messages, &new_york);
        let tokens = daily_totals(&entries, Measure::Tokens, &new_york);

        assert_eq!(
            messages,
            HashMap::from([(day("2026-12-01"), 1), (day("2026-12-02"), 4)])
        );
        assert_eq!(tokens.get(&day("2026-12-02")), Some(&6_543));
        // A prompt has no tokens.
        assert_eq!(tokens.get(&day("2026-12-01")).copied().unwrap_or(0), 0);
    }

    #[test]
    fn a_very_large_daily_total_does_not_cause_a_panic() {
        let entries = [
            assistant("2026-12-01T12:00:00Z", "a", answer("1", u64::MAX, 0)),
            assistant("2026-12-01T12:00:00Z", "b", answer("2", u64::MAX, 0)),
        ];

        let totals = daily_totals(&entries, Measure::Tokens, &Utc);

        assert_eq!(totals, HashMap::from([(day("2026-12-01"), u64::MAX)]));
    }

    #[test]
    fn a_table_with_a_layer_of_a_wrong_length_does_not_exist() {
        let layer = |values| Layer {
            name: "a".to_owned(),
            is_rest: false,
            values,
        };
        let range = day("2026-12-01")..=day("2026-12-02");
        let buckets = vec![day("2026-12-01"), day("2026-12-02")];

        assert!(Table::new(range.clone(), buckets.clone(), vec![layer(vec![1, 2])]).is_some());
        assert_eq!(Table::new(range, buckets, vec![layer(vec![1])]), None);
    }
}
