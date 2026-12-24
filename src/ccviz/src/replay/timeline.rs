//! The time of a replay: when each event plays, and where each actor is.
//!
//! The play time comes from the real time in two steps. First, each real gap
//! is cut to a limit. Then the sum of the gaps gets smaller, if it does not fit
//! between the start and the end of the replay. Thus no gap of play time is
//! longer than the limit, and a short gap stays shorter than a long gap.

use std::collections::HashMap;
use std::num::{NonZeroU32, NonZeroUsize};

use chrono::{DateTime, Utc};

use crate::reader::FileEventKind;
use crate::replay::project::{Activity, Actor};
use crate::replay::tree::Tree;

/// The count of milliseconds in one second.
const MILLIS_PER_SECOND: u64 = 1_000;
/// The longest time before the first event.
const LEAD_LIMIT: Millis = 1_000;
/// A short replay gives this part of its duration to the time before the first
/// event: one in this count.
const LEAD_SHARE: u64 = 10;
/// The longest time after the last event.
const TAIL_LIMIT: Millis = 2_000;
/// A short replay gives this part of its duration to the time after the last
/// event: one in this count.
const TAIL_SHARE: u64 = 5;

/// How long the replay is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// The longest play time, in seconds.
    pub duration: NonZeroU32,
    /// The longest gap between two events, in seconds of real time.
    pub max_gap: NonZeroU32,
}

/// Each time is a play time in milliseconds from the start of the replay.
pub type Millis = u64;

/// The parts of the longest replay of a [`Pace`]. Their sum is its duration.
struct Parts {
    /// The time before the first event.
    lead: Millis,
    /// The time between the first event and the last one.
    space: Millis,
    /// The time after the last event.
    tail: Millis,
}

impl Pace {
    fn parts(self) -> Parts {
        let duration = u64::from(self.duration.get()) * MILLIS_PER_SECOND;
        let lead = LEAD_LIMIT.min(duration / LEAD_SHARE);
        let tail = TAIL_LIMIT.min(duration / TAIL_SHARE);
        Parts {
            lead,
            space: duration - lead - tail,
            tail,
        }
    }
}

/// The place of an actor at one time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyframe {
    /// The play time.
    pub time: Millis,
    /// The index of the node in the tree.
    pub node: usize,
}

/// The way of one actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The actor.
    pub actor: Actor,
    /// The first keyframe is the time when the actor appears, at the root. The
    /// last one is the time when it goes away. Each keyframe between them is a
    /// move to the file of one event.
    pub keyframes: Vec<Keyframe>,
}

/// One event, as the replay shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayEvent {
    /// The play time.
    pub time: Millis,
    /// The real time.
    pub at: DateTime<Utc>,
    /// The index of the track of the actor.
    pub track: usize,
    /// The index of the node of the file in the tree.
    pub node: usize,
    /// What the call does with the file.
    pub kind: FileEventKind,
}

/// The full replay in play time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    /// The play time of the full replay.
    pub length: Millis,
    /// One track for each actor, in the order of its first event.
    pub tracks: Vec<Track>,
    /// The events, in the order of time.
    pub events: Vec<PlayEvent>,
}

/// Keeps at most `limit` activities, in their order.
///
/// Each change stays first, and the space that is left goes to an even sample
/// of the reads. If the changes alone are above the limit, the result is an
/// even sample of the changes, with no read.
#[must_use]
pub fn sample(activities: Vec<Activity>, limit: NonZeroUsize) -> Vec<Activity> {
    let limit = limit.get();
    if activities.len() <= limit {
        return activities;
    }
    let is_change = |activity: &Activity| activity.kind == FileEventKind::Change;
    let changes = activities.iter().filter(|one| is_change(one)).count();
    let reads = activities.len() - changes;
    let mut change_sample = EvenSample::new(limit.min(changes), changes);
    let mut read_sample = EvenSample::new(limit.saturating_sub(changes), reads);
    let mut activities = activities;
    activities.retain(|activity| {
        if is_change(activity) {
            change_sample.keeps_next()
        } else {
            read_sample.keeps_next()
        }
    });
    activities
}

/// Picks `keep` items of `of` items, with equal space between them.
struct EvenSample {
    keep: usize,
    of: usize,
    sum: usize,
}

impl EvenSample {
    /// `keep` is at most `of`.
    fn new(keep: usize, of: usize) -> Self {
        Self { keep, of, sum: 0 }
    }

    /// Whether the sample holds the next item.
    fn keeps_next(&mut self) -> bool {
        self.sum = self.sum.saturating_add(self.keep);
        let keeps = self.keep > 0 && self.sum >= self.of;
        if keeps {
            self.sum -= self.of;
        }
        keeps
    }
}

/// The play time of each event. `times` are the real times, in their order.
fn play_times(times: &[DateTime<Utc>], pace: Pace) -> Vec<Millis> {
    let Parts { lead, space, .. } = pace.parts();
    let max_gap = u64::from(pace.max_gap.get()) * MILLIS_PER_SECOND;

    let mut before = times.first();
    let offsets: Vec<Millis> = times
        .iter()
        .scan(0_u64, |offset, time| {
            let gap = before.map_or(0, |before| {
                let gap = time.signed_duration_since(*before).num_milliseconds();
                u64::try_from(gap).unwrap_or(0)
            });
            before = Some(time);
            *offset = offset.saturating_add(gap.min(max_gap));
            Some(*offset)
        })
        .collect();
    let total = offsets.last().copied().unwrap_or(0);

    offsets
        .into_iter()
        .map(|offset| {
            // The replay never goes slower than the real time.
            if total <= space {
                return lead + offset;
            }
            let scaled = u128::from(offset) * u128::from(space) / u128::from(total);
            // `offset` is at most `total`, thus `scaled` is at most `space`.
            lead + u64::try_from(scaled).unwrap_or(space)
        })
        .collect()
}

impl Timeline {
    /// `activities` are in the order of time, and `tree` holds the path of each
    /// one. An activity whose path is not in the tree goes to the root.
    #[must_use]
    pub fn new(activities: &[Activity], tree: &Tree<'_>, pace: Pace) -> Self {
        let times: Vec<_> = activities.iter().map(|activity| activity.time).collect();
        let Parts { lead, tail, .. } = pace.parts();

        let mut tracks: Vec<Track> = Vec::new();
        let mut track_of: HashMap<&Actor, usize> = HashMap::new();
        let mut events = Vec::with_capacity(activities.len());
        for (activity, time) in activities.iter().zip(play_times(&times, pace)) {
            let node = tree.node_of(&activity.path).unwrap_or(Tree::ROOT);
            let track = *track_of.entry(&activity.actor).or_insert_with(|| {
                tracks.push(Track {
                    actor: activity.actor.clone(),
                    keyframes: vec![Keyframe {
                        time: time.saturating_sub(lead),
                        node: Tree::ROOT,
                    }],
                });
                tracks.len() - 1
            });
            if let Some(track) = tracks.get_mut(track) {
                track.keyframes.push(Keyframe { time, node });
            }
            events.push(PlayEvent {
                time,
                at: activity.time,
                track,
                node,
                kind: activity.kind,
            });
        }
        for track in &mut tracks {
            if let Some(&last) = track.keyframes.last() {
                track.keyframes.push(Keyframe {
                    time: last.time + tail,
                    node: last.node,
                });
            }
        }
        Self {
            length: events.last().map_or(0, |event| event.time + tail),
            tracks,
            events,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::project::Subagent;
    use chrono::TimeDelta;

    fn number(value: u32) -> NonZeroU32 {
        NonZeroU32::new(value).expect("not zero")
    }

    fn pace(duration: u32, max_gap: u32) -> Pace {
        Pace {
            duration: number(duration),
            max_gap: number(max_gap),
        }
    }

    fn time(text: &str) -> DateTime<Utc> {
        text.parse().expect("a time")
    }

    fn after(seconds: i64) -> DateTime<Utc> {
        time("2026-12-24T03:28:00Z") + TimeDelta::seconds(seconds)
    }

    /// The real times, each one the given count of seconds after one start.
    fn times(seconds: &[i64]) -> Vec<DateTime<Utc>> {
        seconds.iter().copied().map(after).collect()
    }

    fn gaps(played: &[Millis]) -> Vec<Millis> {
        played
            .iter()
            .zip(played.iter().skip(1))
            .map(|(before, next)| next.checked_sub(*before).expect("the order stays"))
            .collect()
    }

    fn actor(session: &str, subagent: Option<&str>) -> Actor {
        Actor {
            session: session.into(),
            subagent: subagent.map(|id| Subagent(Some(id.into()))),
        }
    }

    fn activity(second: i64, actor: Actor, path: &str, kind: FileEventKind) -> Activity {
        Activity {
            time: after(second),
            actor,
            path: path.into(),
            kind,
        }
    }

    fn read(second: i64, path: &str) -> Activity {
        activity(second, actor("s1", None), path, FileEventKind::Read)
    }

    /// One activity for each letter: `r` is a read and `c` is a change. The
    /// path is the index of the activity.
    fn kinds(letters: &str) -> Vec<Activity> {
        (0..)
            .zip(letters.chars())
            .map(|(index, letter)| {
                let kind = if letter == 'c' {
                    FileEventKind::Change
                } else {
                    FileEventKind::Read
                };
                activity(index, actor("s1", None), &index.to_string(), kind)
            })
            .collect()
    }

    fn kept(letters: &str, limit: usize) -> Vec<usize> {
        let limit = NonZeroUsize::new(limit).expect("not zero");
        sample(kinds(letters), limit)
            .iter()
            .map(|activity| activity.path.parse().expect("an index"))
            .collect()
    }

    fn timeline(activities: &[Activity], pace: Pace) -> Timeline {
        let tree = Tree::new(activities.iter().map(|activity| &*activity.path));
        Timeline::new(activities, &tree, pace)
    }

    #[test]
    fn a_count_at_the_limit_stays_as_it_is() {
        for limit in [4, 5] {
            assert_eq!(kept("rcrc", limit), [0, 1, 2, 3], "{limit}");
        }
    }

    #[test]
    fn each_change_stays_when_the_changes_alone_fit() {
        assert_eq!(kept("crrrrcrrrrc", 5), [0, 4, 5, 9, 10]);
        assert_eq!(kept("rcrcr", 2), [1, 3]);
    }

    #[test]
    fn the_sample_of_the_reads_is_even() {
        let expected: Vec<usize> = (0..10).map(|group| group * 10 + 9).collect();

        assert_eq!(kept(&"r".repeat(100), 10), expected);
    }

    #[test]
    fn changes_above_the_limit_give_an_even_sample_of_the_changes_only() {
        assert_eq!(kept("crccrccrc", 3), [2, 5, 8]);
    }

    #[test]
    fn a_sample_has_exactly_the_limit() {
        let letters = "rrcrrrcrcrrrrr";

        for limit in 1..letters.len() {
            let kept = kept(letters, limit);

            assert_eq!(kept.len(), limit);
            assert!(kept.is_sorted(), "{kept:?}");
        }
    }

    #[test]
    fn a_short_history_plays_at_its_real_speed() {
        let played = play_times(&times(&[0, 3, 10]), pace(60, 30));

        assert_eq!(played, [1_000, 4_000, 11_000]);
    }

    #[test]
    fn a_gap_above_the_limit_is_cut_to_the_limit() {
        let played = play_times(&times(&[0, 3_600, 3_602]), pace(60, 5));

        assert_eq!(played, [1_000, 6_000, 8_000]);
    }

    #[test]
    fn no_gap_of_play_time_is_longer_than_the_limit() {
        let real = times(&[0, 1, 100, 101, 5_000, 5_002, 90_000]);
        for pace in [pace(60, 1), pace(2, 1), pace(1_000_000, 7)] {
            let played = play_times(&real, pace);

            let limit = u64::from(pace.max_gap.get()) * 1_000;
            assert!(gaps(&played).iter().all(|gap| *gap <= limit), "{played:?}");
        }
    }

    #[test]
    fn a_long_history_gets_smaller_and_keeps_the_proportion_of_its_gaps() {
        let played = play_times(&times(&[0, 30, 80, 200, 500]), pace(10, 100));

        let gaps = gaps(&played);
        let [short, long, first_cut, second_cut] = gaps[..] else {
            panic!("four gaps: {gaps:?}");
        };
        assert!(short < long && long < first_cut, "{gaps:?}");
        assert!(first_cut.abs_diff(second_cut) <= 1, "{gaps:?}");
        // The duration minus the time at the end.
        assert_eq!(played.last(), Some(&8_000));
    }

    #[test]
    fn a_time_before_the_one_before_it_gives_no_gap() {
        let played = play_times(&times(&[10, 0, 5]), pace(60, 30));

        assert_eq!(played, [1_000, 1_000, 6_000]);
    }

    #[test]
    fn two_events_at_one_time_play_at_one_time() {
        let played = play_times(&times(&[0, 7, 7]), pace(60, 30));

        assert_eq!(played, [1_000, 8_000, 8_000]);
    }

    #[test]
    fn a_duration_of_one_second_has_a_lead_above_zero() {
        let timeline = timeline(&[read(0, "a"), read(100, "b")], pace(1, 30));

        let played: Vec<Millis> = timeline.events.iter().map(|event| event.time).collect();
        assert_eq!(played, [100, 800]);
        assert_eq!(timeline.length, 1_000);
    }

    #[test]
    fn the_events_keep_their_order_and_end_before_the_duration() {
        let activities: Vec<Activity> = (0..50)
            .map(|index| read(index * index, &format!("f{index}")))
            .collect();

        let timeline = timeline(&activities, pace(10, 30));

        let real: Vec<_> = timeline.events.iter().map(|event| event.at).collect();
        let expected: Vec<_> = activities.iter().map(|activity| activity.time).collect();
        assert_eq!(real, expected);
        assert!(timeline.events.is_sorted_by_key(|event| event.time));
        assert!(timeline.events.iter().all(|event| event.time <= 10_000));
        assert!(timeline.length <= 10_000);
    }

    #[test]
    fn one_event_gives_an_actor_that_appears_moves_and_goes_away() {
        let activities = [activity(
            0,
            actor("s1", None),
            "src/a.rs",
            FileEventKind::Change,
        )];
        let tree = Tree::new(["src/a.rs"]);
        let node = tree.node_of("src/a.rs").expect("the node");

        let timeline = Timeline::new(&activities, &tree, pace(60, 30));

        assert_eq!(timeline.length, 3_000);
        assert_eq!(
            timeline.events,
            [PlayEvent {
                time: 1_000,
                at: after(0),
                track: 0,
                node,
                kind: FileEventKind::Change,
            }]
        );
        assert_eq!(
            timeline.tracks,
            [Track {
                actor: actor("s1", None),
                keyframes: vec![
                    Keyframe {
                        time: 0,
                        node: Tree::ROOT,
                    },
                    Keyframe { time: 1_000, node },
                    Keyframe { time: 3_000, node },
                ],
            }]
        );
    }

    #[test]
    fn no_event_gives_an_empty_timeline() {
        assert_eq!(
            timeline(&[], pace(60, 30)),
            Timeline {
                length: 0,
                tracks: Vec::new(),
                events: Vec::new(),
            }
        );
    }

    #[test]
    fn a_session_and_its_two_subagents_have_their_own_tracks() {
        let main = actor("s1", None);
        let first = actor("s1", Some("a1"));
        let second = actor("s1", Some("a2"));
        let activities: Vec<Activity> = [
            (0, &main, "a"),
            (2, &first, "b"),
            (4, &main, "c"),
            (6, &second, "a"),
            (8, &first, "c"),
        ]
        .into_iter()
        .map(|(second, actor, path)| activity(second, actor.clone(), path, FileEventKind::Read))
        .collect();

        let timeline = timeline(&activities, pace(60, 30));

        let actors: Vec<_> = timeline.tracks.iter().map(|track| &track.actor).collect();
        assert_eq!(actors, [&main, &first, &second]);
        for (index, track) in timeline.tracks.iter().enumerate() {
            let moves: Vec<Keyframe> = timeline
                .events
                .iter()
                .filter(|event| event.track == index)
                .map(|event| Keyframe {
                    time: event.time,
                    node: event.node,
                })
                .collect();
            let [appear, between @ .., gone] = &*track.keyframes else {
                panic!("two keyframes or more: {track:?}");
            };
            assert_eq!(between, moves);
            assert_eq!(appear.node, Tree::ROOT);
            assert!(between.first().is_some_and(|one| appear.time < one.time));
            assert!(between
                .last()
                .is_some_and(|one| gone.time > one.time && gone.node == one.node));
            assert!(track.keyframes.is_sorted_by_key(|frame| frame.time));
        }
    }

    #[test]
    fn a_path_that_the_tree_does_not_hold_goes_to_the_root() {
        let timeline = Timeline::new(&[read(0, "gone")], &Tree::new([]), pace(60, 30));

        let nodes: Vec<_> = timeline.events.iter().map(|event| event.node).collect();
        assert_eq!(nodes, [Tree::ROOT]);
    }

    #[test]
    fn the_largest_values_cause_no_panic() {
        let mut activities = [read(0, "a"), read(0, "b"), read(0, "c")];
        let real = [
            "0001-01-01T00:00:00Z",
            "9999-12-31T23:59:59Z",
            "0001-01-01T00:00:00Z",
        ];
        for (activity, real) in activities.iter_mut().zip(real) {
            activity.time = time(real);
        }

        for pace in [
            pace(u32::MAX, u32::MAX),
            pace(1, u32::MAX),
            pace(u32::MAX, 1),
        ] {
            let timeline = timeline(&activities, pace);

            assert_eq!(timeline.events.len(), 3);
            assert!(timeline.events.is_sorted_by_key(|event| event.time));
            assert!(timeline.length <= u64::from(pace.duration.get()) * 1_000);
        }
    }
}
