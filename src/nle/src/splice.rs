//! The splice of the clips of a project into one stream of events, before the
//! filters: the order in which the clips play, the part of each clip that
//! plays, the hard cut at the start of each clip after the first, and the
//! size of the terminal that holds every clip that plays.

use std::collections::HashSet;
use std::sync::Arc;

use termstate::{TerminalState, TerminalTheme};

use crate::error::NleError;
use crate::pipeline::TerminalSize;
use crate::repaint::{self, Writer, ASCII_SET, DEFAULT_CURSOR_STYLE, SHOW_CURSOR};
use crate::types::{Clip, EditProject, Event, EventType, Fade, TimelineTrack, Transition};

mod fade;

/// The sequence that resets the attributes of the text (SGR 0).
pub(crate) const RESET_ATTRIBUTES: &str = "\x1b[0m";
/// The sequence that resets the scroll region to the whole screen (DECSTBM
/// with no parameter).
pub(crate) const RESET_SCROLL_REGION: &str = "\x1b[r";
/// The sequence that clears the whole screen (ED 2).
pub(crate) const CLEAR_SCREEN: &str = "\x1b[2J";
/// The sequence that moves the cursor to the top-left cell (CUP).
const CURSOR_HOME: &str = "\x1b[H";
/// The sequence that leaves the alternate screen (DECRST 1049). A terminal
/// also restores the cursor that the entry saved, with its attributes, its
/// character sets, and origin mode. Thus a hard cut writes it first.
const LEAVE_ALTERNATE_SCREEN: &str = "\x1b[?1049l";
/// The sequence that resets origin mode (DECRST 6).
const RESET_ORIGIN_MODE: &str = "\x1b[?6l";
/// The sequence that sets the color of the cursor back to its default (OSC
/// 112).
const RESET_CURSOR_COLOR: &str = "\x1b]112\x1b\\";

/// A clip that plays, after the join of rule 13 of `splice`.
pub(crate) struct Joined<'a> {
    /// The first clip of the chain that the join made, in the project. It is
    /// the clip itself when no clip continues it.
    head: &'a Clip,
    /// The clip that plays: `head` with the out point of the last clip of the
    /// chain.
    clip: Clip,
}

/// The clips of `project` in the order that they play, after the join of rule
/// 13 of `splice`: by their start on the timeline. A tie keeps track order,
/// then the order on the track. A joined clip has the place of the first clip
/// of its chain.
pub(crate) fn play_order(project: &EditProject) -> Vec<Joined<'_>> {
    let mut ordered: Vec<Joined> = project
        .timeline
        .iter()
        .flat_map(|track| join_track(project, track))
        .collect();
    // A stable sort keeps track order, then clip order, on a tie.
    ordered.sort_by(|a, b| {
        a.clip
            .timeline_offset
            .get()
            .total_cmp(&b.clip.timeline_offset.get())
    });
    ordered
}

/// The clips of `track`, in the order on the track, with each chain of clips
/// that rule 13 of `splice` joins as one clip. An id that names no clip of the
/// project is skipped.
fn join_track<'a>(project: &'a EditProject, track: &TimelineTrack) -> Vec<Joined<'a>> {
    let clips: Vec<&Clip> = track
        .clips
        .iter()
        .filter_map(|id| project.clips.iter().find(|clip| clip.id == *id))
        .collect();
    // The index of the clip that continues each clip, if any. A clip continues
    // one clip at most, thus no clip is in two chains.
    let mut claimed: HashSet<usize> = HashSet::new();
    let mut successor: Vec<Option<usize>> = Vec::with_capacity(clips.len());
    for (index, &clip) in clips.iter().enumerate() {
        let next = clips
            .iter()
            .enumerate()
            .find(|&(other, &candidate)| {
                other != index && !claimed.contains(&other) && continues_clip(clip, candidate)
            })
            .map(|(other, _)| other);
        claimed.extend(next);
        successor.push(next);
    }
    clips
        .iter()
        .enumerate()
        .filter(|(index, _)| !claimed.contains(index))
        .map(|(index, &head)| {
            let mut last = head;
            let mut at = index;
            while let Some(next) = successor.get(at).copied().flatten() {
                let Some(&clip) = clips.get(next) else { break };
                last = clip;
                at = next;
            }
            Joined {
                head,
                clip: Clip {
                    out_point: last.out_point,
                    ..head.clone()
                },
            }
        })
        .collect()
}

/// The largest distance, in seconds, between the end of a clip on the timeline
/// and the start of a clip that continues it (rule 13 of `splice`).
///
/// `Edit::SplitClip` starts the later piece at the time of the cut, but the end
/// of the earlier piece is a sum of doubles. The two can differ by a few units
/// in the last place: 2.9749999999999996 and 2.975 for a middle piece that a
/// second cut makes, and 0.30000000000000004 and 0.3 for a cut at 0.3 s of a
/// clip with in point 0.1 s at 0 s. A microsecond is much larger than that
/// rounding, and much smaller than a step that a person can see.
const JOIN_TOLERANCE: f64 = 1e-6;

/// True when `clip` continues `earlier` by rule 13 of `splice`. The in point of
/// `clip` is exactly the out point of `earlier`, because `Edit::SplitClip`
/// gives both pieces the same source time. The start of `clip` and the end of
/// `earlier` differ by `JOIN_TOLERANCE` at most. Both clips need a length, and
/// `clip` must start after `earlier`, so no chain is a cycle.
fn continues_clip(earlier: &Clip, clip: &Clip) -> bool {
    Arc::ptr_eq(&earlier.source, &clip.source)
        && has_length(earlier)
        && has_length(clip)
        && clip.transition.is_cut()
        && clip.in_point.get() == earlier.out_point.get()
        && clip.timeline_offset.get() > earlier.timeline_offset.get()
        && (clip.timeline_offset.get() - end_on_timeline(earlier)).abs() <= JOIN_TOLERANCE
}

/// The end of the whole `clip` on the timeline: `timeline_offset + out_point -
/// in_point`.
fn end_on_timeline(clip: &Clip) -> f64 {
    clip.timeline_offset.get() + (clip.out_point.get() - clip.in_point.get())
}

/// The padded size of the terminal of `project`, when the clips that give the
/// size by rule 5 of `splice` do not all have one terminal size: the largest
/// width and the largest height of the sources of those clips. The answer is
/// `None` when every such clip has one size, or when no clip is on a track.
pub(crate) fn mixed_padded_size(project: &EditProject) -> Option<TerminalSize> {
    let clips = sizing_clips(&play_order(project));
    let size = largest_size(clips.iter().copied())?;
    clips
        .iter()
        .any(|clip| (clip.source.width, clip.source.height) != (size.width, size.height))
        .then_some(size)
}

/// The largest width and the largest height of the sources of `clips`, or
/// `None` when there is no clip.
fn largest_size<'a>(clips: impl IntoIterator<Item = &'a Clip>) -> Option<TerminalSize> {
    clips
        .into_iter()
        .map(|clip| TerminalSize {
            width: clip.source.width,
            height: clip.source.height,
        })
        .reduce(|a, b| TerminalSize {
            width: a.width.max(b.width),
            height: a.height.max(b.height),
        })
}

/// The clips of a project, spliced into one stream of events.
pub(crate) struct Spliced<'a> {
    /// The events on the timeline, in time order, with the cuts.
    pub(crate) events: Vec<Event>,
    /// The end of the timeline.
    pub(crate) end: f64,
    /// The size of the terminal that holds every clip that plays (rule 5).
    pub(crate) size: TerminalSize,
    /// The clip whose source gives the header of the recording.
    pub(crate) header: &'a Clip,
}

/// Splice the clips of `project` into one stream of events. The answer is
/// `None` for a project with no clip on a track.
///
/// The rules:
/// 1. The clips play in `play_order`, after the join of rule 13.
/// 2. The later start wins. A clip plays from its start to its end on the
///    timeline (`timeline_offset + out_point - in_point`), or to the start of
///    the next clip with a length in the play order when that comes first.
///    Thus the start of a clip with a length cuts each clip that still plays
///    at that time, and the rest of the earlier clip does not play. A tie of
///    two starts goes to the clip later in the play order.
/// 3. A clip whose part does not end after its start plays nothing. It gets
///    no cut, and its events do not play. A clip with no length
///    (`out_point == in_point`) cuts no clip.
/// 4. A clip that plays holds the events of `Clip::timeline_events`. A clip
///    that a later start cuts holds only the events before that start.
/// 5. The terminal has the largest width and the largest height of the
///    clips that play. A clip that plays nothing does not change the size.
///    When no clip plays, the terminal has the size of the header (rule 10).
/// 6. Each clip that plays, after the first one, starts with a hard cut: one
///    output event at its start that leaves the alternate screen, resets
///    origin mode, selects G0 and puts the ASCII set into G0 and G1, shows the
///    cursor, gives it the default shape, blink, and color, resets the
///    attributes, sets the scroll region, clears the screen, and moves the
///    cursor home. Thus the next clip gets none of these modes of the earlier
///    clip. The cut resets no other mode, for example autowrap (DECAWM).
/// 7. The scroll region of a clip with fewer rows than the terminal holds the
///    rows of the clip, so the clip scrolls in its own rows. The first clip
///    that plays gets that scroll region in one output event at its start.
///    The cut into a clip with all the rows resets the scroll region. A clip
///    of 1 row scrolls in the whole terminal, because a terminal ignores a
///    scroll region whose top is not above its bottom. Thus the cut into a
///    clip of 1 row resets the scroll region, and a first clip of 1 row gets
///    no scroll region. A narrower clip keeps the whole width, because the
///    terminal has no left and right margins.
/// 8. The events of each clip come after the events of the clips before it in
///    the play order. Then a stable sort puts them in time order. Thus an
///    event of a clip at the start of the next clip plays before the cut.
/// 9. The end of the timeline is the latest end of the part of a clip. The
///    part of a clip that plays nothing ends at its start. With no overlap,
///    the end is `EditProject::duration`.
/// 10. The header is the first clip that plays, or the first clip in the play
///     order when no clip plays.
/// 11. A clip that plays and whose in point is above 0 starts with the whole
///     screen of its source at the in point, the first clip too. The output
///     event at its start also holds the bytes that bring a blank terminal of
///     the size of the source to that screen and to the state that the source
///     shows after its output events before the in point
///     (`repaint::restore`). That state includes the shape, the blink, and the
///     color of the cursor. An event of the source at the in point is the
///     first event of the clip, thus it is not in the repaint.
/// 12. A clip that plays, and whose next clip that plays has a fade as its
///     transition, ends with that fade (the private `fade` module). The
///     events of the clip go through the fade, and no clip moves.
///     - The window starts `Fade::duration` before the end of the part of the
///       clip, or at the start of the clip when the part is shorter.
///     - An event before the window, and each input event, stay as they are.
///       An output event in the window goes to the emulator and not to the
///       stream.
///     - The window has 30 frames for each second, from 2 to 300. Each frame
///       is one output event. Its progress goes from 0 at the first frame to 1
///       at the last frame.
///     - A frame paints the live screen with 24-bit colors that go toward the
///       target color. The emulator runs in the theme of the fade, thus its
///       default colors and base colors come from that theme.
///     - A cell with equal colors is a space with no attribute, because the
///       draw of `termstate` forces a text color on such a cell.
///     - The first frame resets origin mode and insert mode, and it selects
///       the ASCII set. Each frame hides the cursor. The hard cut of the next
///       clip follows the last frame.
/// 13. A clip continues an earlier clip when both are on one track, they have
///     the same source (the same `Arc`), the in point of the clip is the out
///     point of the earlier clip, the clip starts on the timeline where the
///     earlier clip ends (`timeline_offset + out_point - in_point`), and the
///     clip has a hard cut as its transition. The start and the end can
///     differ by 1 µs at most (`JOIN_TOLERANCE`), because the sums of a cut
///     round. Each of the two clips has a length, and the clip starts after
///     the earlier clip. The splice joins each chain of such clips into one
///     clip before the other rules: the first clip of the chain, with the out
///     point of the last clip. Thus `Edit::SplitClip` changes no part of the
///     render, and the second clip gets no cut and no repaint. A move or a
///     trim that parts the two clips ends the join. A clip continues one clip
///     at most, and one clip continues it at most.
///
/// # Errors
/// Returns `NleError::RenderError` when the emulator of a source fails on an
/// event before the in point of a clip.
pub(crate) fn splice(project: &EditProject) -> Result<Option<Spliced<'_>>, NleError> {
    let order = play_order(project);
    let Some(first) = order.first().map(|joined| joined.head) else {
        return Ok(None);
    };
    let Some(size) = largest_size(sizing_clips(&order)) else {
        return Ok(None);
    };
    let mut header = None;
    let mut events = Vec::new();
    let mut end = 0.0_f64;
    let parts: Vec<_> = parts(&order).collect();
    for (index, &(joined, full_end, part_end)) in parts.iter().enumerate() {
        let clip = &joined.clip;
        let start = clip.timeline_offset.get();
        end = end.max(part_end);
        if !plays(clip, part_end) {
            continue;
        }
        let region = own_region(clip.source.height, size.height);
        let mut opening = if header.is_some() {
            Some(cut_text(region))
        } else {
            region.map(scroll_region)
        };
        if clip.in_point.get() > 0.0 {
            opening
                .get_or_insert_with(String::new)
                .push_str(&repaint(clip)?);
        }
        if let Some(data) = opening {
            events.push(Event {
                time: start,
                event_type: EventType::Output,
                data,
            });
        }
        header.get_or_insert(joined.head);
        let cut = part_end < full_end;
        let held = clip
            .timeline_events()
            .filter(|event| !cut || event.time < part_end);
        match fade_after(&parts[index + 1..]) {
            Some(fade) => events.extend(fade::faded(clip, part_end, fade, held)?),
            None => events.extend(held),
        }
    }
    // A stable sort keeps the play order on a tie.
    events.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(Some(Spliced {
        events,
        end,
        size,
        header: header.unwrap_or(first),
    }))
}

/// The fade at the cut that ends the part of the clip before `later`, which
/// holds the parts after it in the play order. It is the fade of the first
/// clip in `later` that plays, or `None` when that clip has a hard cut or no
/// clip plays (rule 12 of `splice`).
fn fade_after(later: &[(&Joined, f64, f64)]) -> Option<Fade> {
    let &(next, _, _) = later
        .iter()
        .find(|&&(joined, _, end)| plays(&joined.clip, end))?;
    match next.clip.transition {
        Transition::Fade(fade) => Some(fade),
        Transition::Cut => None,
    }
}

/// The bytes that bring a blank terminal of the size of the source of `clip`
/// to the whole screen of that source at the in point of `clip` (rule 11 of
/// `splice`). An output event at the in point is not in the screen.
fn repaint(clip: &Clip) -> Result<String, NleError> {
    let terminal = emulator_at_in_point(clip, TerminalTheme::auto())?;
    Ok(repaint::restore(
        &terminal,
        &mut Writer::blank(
            usize::from(clip.source.width),
            usize::from(clip.source.height),
        ),
    ))
}

/// An emulator of the size of the source of `clip`, in `theme`, that has read
/// each output event of the source before the in point of `clip`. It shows the
/// screen of the source at the in point.
///
/// # Errors
/// Returns `NleError::RenderError` with the id of `clip` when the emulator
/// fails on an event.
fn emulator_at_in_point(clip: &Clip, theme: TerminalTheme) -> Result<TerminalState, NleError> {
    let mut terminal = TerminalState::new(
        usize::from(clip.source.width),
        usize::from(clip.source.height),
        theme,
    );
    for event in
        clip.source.events.iter().filter(|event| {
            event.event_type == EventType::Output && event.time < clip.in_point.get()
        })
    {
        terminal.process_output(&event.data).map_err(|error| {
            NleError::RenderError(format!(
                "the emulator of clip {} failed before its in point: {error}",
                clip.id.0
            ))
        })?;
    }
    Ok(terminal)
}

/// The end of the timeline of `project` before the filters, by rule 9 of
/// `splice`: the latest end of the part of a clip, or 0.0 for a project with
/// no clip on a track. It is the `end` of `splice` with no work on the events.
/// With overlap, it is earlier than `EditProject::duration`.
pub(crate) fn timeline_end(project: &EditProject) -> f64 {
    parts(&play_order(project))
        .map(|(_, _, part_end)| part_end)
        .fold(0.0, f64::max)
}

/// Each clip of `order`, a play order, with the end of the whole clip on the
/// timeline and the end of the part of the clip that plays (rule 2 of
/// `splice`). The next clip with a length starts at or after the start of a
/// clip, so the part never ends before its start.
fn parts<'order, 'project>(
    order: &'order [Joined<'project>],
) -> impl Iterator<Item = (&'order Joined<'project>, f64, f64)> + 'order {
    order.iter().enumerate().map(|(index, joined)| {
        let full_end = end_on_timeline(&joined.clip);
        let part_end = order
            .iter()
            .skip(index + 1)
            .find(|next| has_length(&next.clip))
            .map_or(full_end, |next| {
                full_end.min(next.clip.timeline_offset.get())
            });
        (joined, full_end, part_end)
    })
}

/// The clips of `project` that play, in the play order: each clip that rule 3
/// of `splice` does not skip. A joined clip is its first clip in the project.
pub(crate) fn played_clips(project: &EditProject) -> Vec<&Clip> {
    played(&play_order(project))
}

/// The clips of `order`, a play order, that play: each clip that rule 3 of
/// `splice` does not skip. A joined clip is its first clip in the project.
fn played<'project>(order: &[Joined<'project>]) -> Vec<&'project Clip> {
    parts(order)
        .filter(|&(joined, _, part_end)| plays(&joined.clip, part_end))
        .map(|(joined, _, _)| joined.head)
        .collect()
}

/// The clips of `order`, a play order, whose sources give the size of the
/// terminal by rule 5 of `splice`: the clips that play, or the first clip of
/// `order` when no clip plays. That first clip gives the header by rule 10.
fn sizing_clips<'project>(order: &[Joined<'project>]) -> Vec<&'project Clip> {
    let clips = played(order);
    if clips.is_empty() {
        order
            .first()
            .map(|joined| joined.head)
            .into_iter()
            .collect()
    } else {
        clips
    }
}

/// True when the part of `clip` that plays, which ends at `part_end`, ends
/// after the start of the clip (rule 3 of `splice`).
fn plays(clip: &Clip, part_end: f64) -> bool {
    part_end > clip.timeline_offset.get()
}

/// True when `clip` has a length: its out point is after its in point. Only
/// the start of such a clip cuts the clips before it.
fn has_length(clip: &Clip) -> bool {
    clip.out_point.get() > clip.in_point.get()
}

/// The height of the scroll region of a clip of `rows` rows in a terminal of
/// `terminal_rows` rows, by rule 7 of `splice`, or `None` when the clip scrolls
/// in the whole terminal: a clip with all the rows, or a clip of 1 row.
fn own_region(rows: u16, terminal_rows: u16) -> Option<u16> {
    (rows > 1 && rows < terminal_rows).then_some(rows)
}

/// The text of the output event of a hard cut (rule 6 of `splice`). `rows` is
/// the height of the scroll region of the clip (`own_region`), or `None` for
/// the whole screen.
///
/// The exit from the alternate screen comes first, because it restores the
/// cursor that the entry saved. The resets after it undo what that restore
/// gives back, and the move home comes last. The cut also gives the cursor the
/// default shape, blink, and color, because the repaint of a clip writes only
/// the parts of the look that are not the default.
fn cut_text(rows: Option<u16>) -> String {
    let region = rows.map_or_else(|| RESET_SCROLL_REGION.to_owned(), scroll_region);
    format!(
        "{LEAVE_ALTERNATE_SCREEN}{RESET_ORIGIN_MODE}{ASCII_SET}{SHOW_CURSOR}\
         {DEFAULT_CURSOR_STYLE}{RESET_CURSOR_COLOR}{RESET_ATTRIBUTES}{region}\
         {CLEAR_SCREEN}{CURSOR_HOME}"
    )
}

/// The sequence that sets the scroll region to the rows from 1 to `rows`
/// (DECSTBM).
fn scroll_region(rows: u16) -> String {
    format!("\x1b[1;{rows}r")
}

#[cfg(test)]
mod tests;
