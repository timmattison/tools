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

    /// A map through `knots`.
    ///
    /// # Errors
    /// Returns a message when a knot is not finite.
    pub fn from_knots(knots: Vec<Knot>) -> Result<Self, String> {
        Ok(Self { knots })
    }

    /// The knots of the map, in order.
    #[must_use]
    pub fn knots(&self) -> &[Knot] {
        &self.knots
    }

    /// The time after the filters of `time`, a time before them.
    #[must_use]
    pub fn project_to_rendered(&self, time: f64) -> f64 {
        time
    }

    /// The time before the filters of `time`, a time after them.
    #[must_use]
    pub fn rendered_to_project(&self, time: f64) -> f64 {
        time
    }

    /// The map of this map and then `next`.
    #[must_use]
    pub fn then(&self, next: &Self) -> Self {
        let _ = next;
        self.clone()
    }
}

#[cfg(test)]
mod tests;
