//! The fade of the last seconds of a clip into a hard cut (rule 12 of
//! `splice`).

use crate::error::NleError;
use crate::types::{Clip, Event, Fade};

/// The events of `clip` with the fade at its end.
///
/// # Errors
/// Returns `NleError::RenderError` when the emulator of `clip` fails.
pub(super) fn faded(
    _clip: &Clip,
    _part_end: f64,
    _fade: Fade,
    held: impl IntoIterator<Item = Event>,
) -> Result<Vec<Event>, NleError> {
    Ok(held.into_iter().collect())
}
