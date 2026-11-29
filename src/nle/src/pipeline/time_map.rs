//! The time map: it turns a time before some filters into the time after
//! them, and back.

/// One point of a time map: a time before some filters, and the time that
/// they move it to. Both are in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knot {
    /// The time before the filters.
    pub before: f64,
    /// The time after the filters.
    pub after: f64,
}

impl Knot {
    /// A knot that moves `before` to `after`.
    #[must_use]
    pub const fn new(before: f64, after: f64) -> Self {
        Self { before, after }
    }
}

/// A map from the times before some filters to the times after them, and back.
///
/// For the map of a render, a time before is a time of the project timeline,
/// and a time after is a time of the rendered recording. A span filter answers
/// the same knots for its own step, with times relative to its region.
///
/// The map is a list of knots in order: from one knot to the next, neither
/// time decreases. The rules:
///
/// 1. A map with no knot gives each time as it gets it.
/// 2. Between two knots, a time moves linearly.
/// 3. Before the first knot and after the last knot, a time keeps its
///    distance from that knot.
/// 4. Two knots with one time before make a jump: the map inserts the time
///    between their two times after. `project_to_rendered` gives the time of
///    the jump the time after of the last of those knots. Thus an event at
///    the time of an inserted pause plays after the pause.
/// 5. Two knots with one time after make a cut: each time from the first
///    time before to the last one maps to that time after, the start of the
///    cut.
/// 6. `rendered_to_project` gives the earliest time before whose time after
///    is at or after the time that it gets. Thus the time of a cut gives the
///    start of the removed stretch, and a time inside an inserted stretch
///    gives the time of the jump. Where the map is one to one, the two
///    functions undo each other, within the rounding of the times.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimeMap {
    knots: Vec<Knot>,
}

impl TimeMap {
    /// The map that gives each time as it gets it. It has no knot.
    #[must_use]
    pub fn identity() -> Self {
        Self::default()
    }

    /// A map through `knots`, by the rules on `TimeMap`.
    ///
    /// # Errors
    /// Returns a message when a time of a knot is not finite, or when a time of
    /// a knot is below the same time of the knot before it.
    pub fn from_knots(knots: Vec<Knot>) -> Result<Self, String> {
        if let Some(knot) = knots
            .iter()
            .find(|knot| !(knot.before.is_finite() && knot.after.is_finite()))
        {
            return Err(format!(
                "the knot from {} s to {} s is not finite",
                knot.before, knot.after
            ));
        }
        for pair in knots.windows(2) {
            if let [earlier, later] = pair {
                if later.before < earlier.before || later.after < earlier.after {
                    return Err(format!(
                        "the knot from {} s to {} s comes before the knot before it, from {} s to {} s",
                        later.before, later.after, earlier.before, earlier.after
                    ));
                }
            }
        }
        Ok(Self { knots })
    }

    /// The map of one filter step on the timeline: a region that starts at
    /// `start` and is `length` seconds long, and that the step makes
    /// `answered` seconds long. `knots` are in order, with times relative to
    /// the start of the region.
    ///
    /// Each knot is held inside the region: its time before from 0 to
    /// `length`, and its time after from 0 to `answered`. The map adds a knot
    /// at the start of the region, from 0 to 0, and a knot at its end, from
    /// `length` to `answered`. A time after a knot is never below the time
    /// after of the knot before it, so the map never decreases, also for an
    /// event filter that moves an event before the start of its region. Thus
    /// a time before the region does not move, and a time after the region
    /// moves by `answered - length`. When each of these knots keeps its time,
    /// the map has no knot.
    pub(super) fn of_step(start: f64, length: f64, answered: f64, knots: &[Knot]) -> Self {
        let length = length.max(0.0);
        let answered = answered.max(0.0);
        let inside = knots.iter().map(|knot| {
            Knot::new(
                knot.before.max(0.0).min(length),
                knot.after.max(0.0).min(answered),
            )
        });
        let relative: Vec<Knot> = std::iter::once(Knot::new(0.0, 0.0))
            .chain(inside)
            .chain(std::iter::once(Knot::new(length, answered)))
            .collect();
        if relative
            .iter()
            .all(|knot| knot.before.to_bits() == knot.after.to_bits())
        {
            return Self::identity();
        }
        let mut highest = 0.0_f64;
        let mut knots: Vec<Knot> = relative
            .into_iter()
            .map(|knot| {
                highest = highest.max(knot.after);
                Knot::new(start + knot.before, start + highest)
            })
            .collect();
        knots.dedup();
        Self { knots }
    }

    /// The knots of the map, in order.
    #[must_use]
    pub fn knots(&self) -> &[Knot] {
        &self.knots
    }

    /// The time after the filters of `time`, a time before them, by the rules
    /// on `TimeMap`.
    #[must_use]
    pub fn project_to_rendered(&self, time: f64) -> f64 {
        // The last knot at or before `time`. At a jump, that is the last knot
        // of the jump.
        let next = self.knots.partition_point(|knot| knot.before <= time);
        let Some(knot) = next.checked_sub(1).and_then(|index| self.knots.get(index)) else {
            return self
                .knots
                .first()
                .map_or(time, |first| first.after - (first.before - time));
        };
        let Some(later) = self.knots.get(next) else {
            return knot.after + (time - knot.before);
        };
        // `later.before` is after `time`, and `time` is at or after
        // `knot.before`, so the gap is above zero.
        let fraction = (time - knot.before) / (later.before - knot.before);
        // `max` and `min`, not `clamp`: `clamp` panics when its bounds cross.
        fraction
            .mul_add(later.after - knot.after, knot.after)
            .max(knot.after)
            .min(later.after)
    }

    /// The time before the filters of `time`, a time after them, by the rules
    /// on `TimeMap`: the earliest time before whose time after is at or after
    /// `time`.
    #[must_use]
    pub fn rendered_to_project(&self, time: f64) -> f64 {
        // The first knot whose time after is at or after `time`.
        let index = self.knots.partition_point(|knot| knot.after < time);
        let Some(knot) = self.knots.get(index) else {
            return self
                .knots
                .last()
                .map_or(time, |last| last.before + (time - last.after));
        };
        if time >= knot.after {
            return knot.before;
        }
        let Some(earlier) = index.checked_sub(1).and_then(|at| self.knots.get(at)) else {
            return knot.before - (knot.after - time);
        };
        // `earlier.after` is below `time`, and `time` is below `knot.after`,
        // so the gap is above zero.
        let fraction = (time - earlier.after) / (knot.after - earlier.after);
        fraction
            .mul_add(knot.before - earlier.before, earlier.before)
            .max(earlier.before)
            .min(knot.before)
    }

    /// The map of this map and then `next`: `project_to_rendered` of the
    /// result is `project_to_rendered` of `next` after `project_to_rendered`
    /// of this map.
    ///
    /// The knots of the result are the knots of this map, each with the time
    /// after that `next` gives it, and the knots of `next`, each with the time
    /// before that this map gives back for it. Thus the result changes slope
    /// wherever one of the two maps does, and a jump or a cut of either map
    /// stays.
    #[must_use]
    pub fn then(&self, next: &Self) -> Self {
        let mut knots: Vec<Knot> = self
            .knots
            .iter()
            .map(|knot| Knot::new(knot.before, next.project_to_rendered(knot.after)))
            .chain(
                next.knots
                    .iter()
                    .map(|knot| Knot::new(self.rendered_to_project(knot.before), knot.after)),
            )
            .collect();
        knots.sort_by(|a, b| {
            a.before
                .total_cmp(&b.before)
                .then(a.after.total_cmp(&b.after))
        });
        // The two maps never decrease, so neither does the result. The rounding
        // of two times must not make a time after come below the one before it.
        let mut highest = f64::NEG_INFINITY;
        for knot in &mut knots {
            highest = highest.max(knot.after);
            knot.after = highest;
        }
        knots.dedup();
        Self { knots }
    }
}

/// The largest difference, in seconds, that two times can have and still be
/// the same time in a test. It is far below a microsecond, and far above the
/// rounding of an `f64` time of a recording.
#[cfg(test)]
pub(crate) const SAME_TIME: f64 = 1e-9;

#[cfg(test)]
impl TimeMap {
    /// Assert each pair `(project, rendered)`: `project_to_rendered(project)`
    /// is `rendered`, within `SAME_TIME`.
    pub(crate) fn assert_to_rendered(&self, pairs: &[(f64, f64)]) {
        for &(project, rendered) in pairs {
            let got = self.project_to_rendered(project);
            assert!(
                (got - rendered).abs() <= SAME_TIME,
                "project_to_rendered({project}): expected {rendered}, got {got}"
            );
        }
    }

    /// Assert each pair `(rendered, project)`: `rendered_to_project(rendered)`
    /// is `project`, within `SAME_TIME`.
    pub(crate) fn assert_to_project(&self, pairs: &[(f64, f64)]) {
        for &(rendered, project) in pairs {
            let got = self.rendered_to_project(rendered);
            assert!(
                (got - project).abs() <= SAME_TIME,
                "rendered_to_project({rendered}): expected {project}, got {got}"
            );
        }
    }
}

#[cfg(test)]
mod tests;
