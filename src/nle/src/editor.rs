//! The editing state of the app: the edit operations, the project with its
//! undo and redo history, and the export of the rendered recording.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;

use crate::annotation::{AnnotationId, AnnotationMarker};
use crate::commands::Machine;
use crate::error::NleError;
use crate::export::{ExportProgress, ExportRequest, ExportTarget};
use crate::pipeline::{FilterRegistry, Mark, Rendered, Stage, TimeMap};
use crate::renderers::{PreparedRenderers, RendererRegistry};
use crate::types::{
    AppliedAnalyzer, AppliedFilter, AppliedRenderer, ChapterId, ChapterMarker, Clip, ClipId,
    EditProject, Recording, Seconds, TimelineTrack, TrackId, Transition,
};
use crate::zoom::{ZoomId, ZoomMarker};

/// One edit of a project.
///
/// An edit that names a clip, a track, or an index of a filter or of an
/// analyzer that does not exist is refused with `NleError::EditError`. So is
/// an edit that adds an id that is already in use. An edit that leaves the
/// project in a state that breaks a rule of `EditProject::validate` is refused
/// with `NleError::InvalidProject`.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// Append an empty track.
    AddTrack {
        /// The id of the new track.
        id: TrackId,
    },
    /// Remove a track. It is refused when the track holds a clip.
    RemoveTrack {
        /// The track to remove.
        id: TrackId,
    },
    /// Append a clip to the clips of the project and put it on a track, at the
    /// place of its start. The clips of the track stay in the order of their
    /// starts. A tie puts the new clip after the clips that start at the same
    /// time.
    AddClip {
        /// The new clip.
        clip: Clip,
        /// The track that gets the clip.
        track: TrackId,
    },
    /// Remove a clip from the clips of the project and from its track.
    RemoveClip {
        /// The clip to remove.
        id: ClipId,
    },
    /// Set the range of the source that a clip uses.
    TrimClip {
        /// The clip to trim.
        id: ClipId,
        /// The new start within the source.
        in_point: Seconds,
        /// The new end within the source.
        out_point: Seconds,
    },
    /// Set the start of the range of the source that a clip uses and the
    /// start of the clip on the timeline, as one edit. A trim of the left edge
    /// of a clip on the timeline uses it: a change of both by the same time
    /// keeps each part of the clip after the new edge at its time on the
    /// timeline. The out point and the track do not change. The clip goes to
    /// the place of its new start on its track, so the clips of the track stay
    /// in the order of their starts, as with `Edit::MoveClip`. An in point
    /// after the out point is refused with `NleError::InvalidProject`.
    TrimClipStart {
        /// The clip to trim.
        id: ClipId,
        /// The new start within the source.
        in_point: Seconds,
        /// The new start of the clip on the timeline.
        timeline_offset: Seconds,
    },
    /// Cut each clip under a time into two clips at that time, as one edit
    /// (`EditProject::clips_under`). The cut goes through each track, thus one
    /// undo puts all the clips back.
    ///
    /// For each clip under `at`, in the order of `EditProject::clips_under`:
    /// - The source time of the cut is `Clip::cut_point`: the in point plus the
    ///   distance of `at` from the start of the clip. It is after the in point
    ///   and before the out point, thus each piece has a length.
    /// - The first clip keeps the id, the source, the in point, the start, and
    ///   the transition of the clip. Its out point is the source time of the
    ///   cut.
    /// - The second clip gets a new id and the same source. Its in point is the
    ///   source time of the cut, and its out point is the old out point. Its
    ///   transition is a hard cut. It starts at `at`. The end of the first clip
    ///   on the timeline is a sum of doubles, which can differ from `at` in the
    ///   last place.
    /// - The second clip comes right after the first clip in the clips of the
    ///   project. On its track, it goes to the place of its start, so the
    ///   clips of the track stay in the order of their starts, as with
    ///   `Edit::MoveClip`. A clip of the track that starts at `at` and came
    ///   after the first clip goes after the second clip.
    ///
    /// The first new clip gets `EditProject::next_clip_id`, and each next new
    /// clip gets the id after the one before it. The edit is refused with
    /// `NleError::EditError` when no clip is under `at`, and when no id is
    /// free.
    SplitClip {
        /// The time on the timeline of the cut.
        at: Seconds,
    },
    /// Place a clip on a track, at a time on the timeline. The track may be
    /// the one that holds the clip now. The clip goes to the place of its
    /// start, so the clips of the track stay in the order of their starts. A
    /// tie puts the moved clip after the clips that start at the same time.
    MoveClip {
        /// The clip to move.
        id: ClipId,
        /// The track that gets the clip.
        track: TrackId,
        /// The new start of the clip on the timeline.
        timeline_offset: Seconds,
    },
    /// Put a clip at a new place in the play order of its track, and put the
    /// clips of that track back to back. The play order of a track is the
    /// order of the starts of its clips, and a tie keeps the order on the
    /// track. The first clip in the new order starts at the earliest start on
    /// the track, and each next clip starts at the end of the clip before it.
    /// After the edit, the order on the track is the new play order. A place
    /// at or past the number of clips of the track is refused with
    /// `NleError::EditError`, and a start that is not a valid time with
    /// `NleError::InvalidTime`.
    ReorderClip {
        /// The clip to move.
        id: ClipId,
        /// The new place of the clip in the play order of its track, from 0.
        index: usize,
    },
    /// Set the transition at the cut that starts a clip.
    SetTransition {
        /// The clip whose transition changes.
        id: ClipId,
        /// The new transition. A fade of 0 s is refused with
        /// `NleError::InvalidProject`.
        transition: Transition,
    },
    /// Insert a filter at an index. The index may be the length of the list.
    AddFilter {
        /// Where the filter goes in the list.
        index: usize,
        /// The filter to insert.
        filter: AppliedFilter,
    },
    /// Remove the filter at an index.
    RemoveFilter {
        /// The index of the filter.
        index: usize,
    },
    /// Replace the filter at an index.
    ReplaceFilter {
        /// The index of the filter.
        index: usize,
        /// The new filter.
        filter: AppliedFilter,
    },
    /// Replace the whole filter list, for an edit that changes more than one
    /// filter.
    SetFilters {
        /// The new filters, in their order.
        filters: Vec<AppliedFilter>,
    },
    /// Append a chapter marker. It is refused when its id is in use.
    AddChapter {
        /// The new marker.
        chapter: ChapterMarker,
    },
    /// Remove a chapter marker.
    RemoveChapter {
        /// The marker to remove.
        id: ChapterId,
    },
    /// Set the time and the label of a chapter marker.
    UpdateChapter {
        /// The marker to change.
        id: ChapterId,
        /// The new time on the timeline.
        time: Seconds,
        /// The new label. A blank label is refused.
        label: String,
    },
    /// Append an annotation marker. It is refused when its id is in use.
    AddAnnotation {
        /// The new marker.
        annotation: AnnotationMarker,
    },
    /// Remove an annotation marker.
    RemoveAnnotation {
        /// The marker to remove.
        id: AnnotationId,
    },
    /// Replace the annotation marker that has the same id. It is refused when
    /// no marker has that id.
    UpdateAnnotation {
        /// The new marker.
        annotation: AnnotationMarker,
    },
    /// Append a zoom marker. It is refused when its id is in use.
    AddZoom {
        /// The new marker.
        zoom: ZoomMarker,
    },
    /// Remove a zoom marker.
    RemoveZoom {
        /// The marker to remove.
        id: ZoomId,
    },
    /// Replace the zoom marker that has the same id. It is refused when no
    /// marker has that id.
    UpdateZoom {
        /// The new marker.
        zoom: ZoomMarker,
    },
    /// Append an analyzer. No edit of an analyzer changes the render.
    AddAnalyzer {
        /// The analyzer to append.
        analyzer: AppliedAnalyzer,
    },
    /// Remove the analyzer at an index.
    RemoveAnalyzer {
        /// The index of the analyzer.
        index: usize,
    },
    /// Replace the analyzer at an index.
    ReplaceAnalyzer {
        /// The index of the analyzer.
        index: usize,
        /// The new analyzer.
        analyzer: AppliedAnalyzer,
    },
    /// Append a renderer. It draws over the renderers before it. No edit of a
    /// renderer changes the render.
    AddRenderer {
        /// The renderer to append.
        renderer: AppliedRenderer,
    },
    /// Remove the renderer at an index.
    RemoveRenderer {
        /// The index of the renderer.
        index: usize,
    },
    /// Replace the renderer at an index.
    ReplaceRenderer {
        /// The index of the renderer.
        index: usize,
        /// The new renderer.
        renderer: AppliedRenderer,
    },
    /// Move a renderer to a different place in the list. The renderers between
    /// the two places move by one place.
    MoveRenderer {
        /// The index of the renderer.
        from: usize,
        /// The index of the renderer after the move.
        to: usize,
    },
}

impl Edit {
    /// The edit that adds the whole of `source` as a new clip of `project`:
    /// an `Edit::AddClip` on the first track, with the id of
    /// `EditProject::next_clip_id`, that starts at the end of the timeline
    /// (`EditProject::duration`). Thus the new clip plays after every clip.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project has no track, and
    /// `NleError::InvalidTime` when the duration of `source`, or the end of
    /// the timeline, is not a valid time.
    pub fn append_recording(
        project: &EditProject,
        source: Arc<Recording>,
    ) -> Result<Self, NleError> {
        let track = project
            .timeline
            .first()
            .ok_or_else(|| NleError::EditError("the project has no track".to_owned()))?
            .id;
        let out_point = Seconds::new(source.duration)?;
        let timeline_offset = Seconds::new(project.duration())?;
        Ok(Self::AddClip {
            clip: Clip {
                id: project.next_clip_id(),
                source,
                in_point: Seconds::ZERO,
                out_point,
                timeline_offset,
                transition: Transition::Cut,
            },
            track,
        })
    }

    /// Whether the render of the project can differ after this edit. An analyzer
    /// reads the render, and a renderer draws on the frames of a video of it, thus
    /// no edit of one of them changes it.
    fn changes_render(&self) -> bool {
        !matches!(
            self,
            Self::AddAnalyzer { .. }
                | Self::RemoveAnalyzer { .. }
                | Self::ReplaceAnalyzer { .. }
                | Self::AddRenderer { .. }
                | Self::RemoveRenderer { .. }
                | Self::ReplaceRenderer { .. }
                | Self::MoveRenderer { .. }
        )
    }

    /// Apply this edit to `project`. It may leave `project` half changed when
    /// it fails, so the caller gives it a copy. It does not validate the
    /// result.
    fn apply_to(&self, project: &mut EditProject) -> Result<(), NleError> {
        match self {
            Self::AddTrack { id } => {
                if project.timeline.iter().any(|track| track.id == *id) {
                    return Err(NleError::EditError(format!(
                        "track {} is already in use",
                        id.0
                    )));
                }
                project.timeline.push(TimelineTrack {
                    id: *id,
                    clips: Vec::new(),
                });
                Ok(())
            }
            Self::RemoveTrack { id } => {
                let position = track_position(project, *id)?;
                if project
                    .timeline
                    .get(position)
                    .is_some_and(|track| !track.clips.is_empty())
                {
                    return Err(NleError::EditError(format!("track {} holds a clip", id.0)));
                }
                project.timeline.remove(position);
                Ok(())
            }
            Self::AddClip { clip, track } => {
                if project.clips.iter().any(|existing| existing.id == clip.id) {
                    return Err(NleError::EditError(format!(
                        "clip {} is already in use",
                        clip.id.0
                    )));
                }
                let position = track_position(project, *track)?;
                let track_id = *track;
                let track = project
                    .timeline
                    .get_mut(position)
                    .ok_or_else(|| missing_track(track_id))?;
                track.clips.push(clip.id);
                project.clips.push(clip.clone());
                order_by_start(project, position);
                Ok(())
            }
            Self::RemoveClip { id } => {
                let position = clip_position(project, *id)?;
                project.clips.remove(position);
                for track in &mut project.timeline {
                    track.clips.retain(|clip| clip != id);
                }
                Ok(())
            }
            Self::TrimClip {
                id,
                in_point,
                out_point,
            } => {
                let position = clip_position(project, *id)?;
                let clip = project
                    .clips
                    .get_mut(position)
                    .ok_or_else(|| missing_clip(*id))?;
                clip.in_point = *in_point;
                clip.out_point = *out_point;
                Ok(())
            }
            Self::TrimClipStart {
                id,
                in_point,
                timeline_offset,
            } => {
                let position = clip_position(project, *id)?;
                let clip = project
                    .clips
                    .get_mut(position)
                    .ok_or_else(|| missing_clip(*id))?;
                clip.in_point = *in_point;
                clip.timeline_offset = *timeline_offset;
                if let Some(track_index) = project
                    .timeline
                    .iter()
                    .position(|track| track.clips.contains(id))
                {
                    order_by_start(project, track_index);
                }
                Ok(())
            }
            Self::MoveClip {
                id,
                track,
                timeline_offset,
            } => {
                let clip_index = clip_position(project, *id)?;
                let track_index = track_position(project, *track)?;
                for other in &mut project.timeline {
                    other.clips.retain(|clip| clip != id);
                }
                project
                    .timeline
                    .get_mut(track_index)
                    .ok_or_else(|| missing_track(*track))?
                    .clips
                    .push(*id);
                project
                    .clips
                    .get_mut(clip_index)
                    .ok_or_else(|| missing_clip(*id))?
                    .timeline_offset = *timeline_offset;
                order_by_start(project, track_index);
                Ok(())
            }
            Self::SplitClip { at } => split_clips(project, *at),
            Self::ReorderClip { id, index } => reorder_clip(project, *id, *index),
            Self::SetTransition { id, transition } => {
                let position = clip_position(project, *id)?;
                project
                    .clips
                    .get_mut(position)
                    .ok_or_else(|| missing_clip(*id))?
                    .transition = *transition;
                Ok(())
            }
            Self::AddFilter { index, filter } => {
                if *index > project.filters.len() {
                    return Err(missing_filter(*index));
                }
                project.filters.insert(*index, filter.clone());
                Ok(())
            }
            Self::RemoveFilter { index } => {
                if *index >= project.filters.len() {
                    return Err(missing_filter(*index));
                }
                project.filters.remove(*index);
                Ok(())
            }
            Self::ReplaceFilter { index, filter } => {
                let slot = project
                    .filters
                    .get_mut(*index)
                    .ok_or_else(|| missing_filter(*index))?;
                *slot = filter.clone();
                Ok(())
            }
            Self::SetFilters { filters } => {
                project.filters.clone_from(filters);
                Ok(())
            }
            Self::AddChapter { chapter } => {
                if project.chapters.iter().any(|known| known.id == chapter.id) {
                    return Err(NleError::EditError(format!(
                        "chapter {} is already in use",
                        chapter.id.0
                    )));
                }
                project.chapters.push(chapter.clone());
                Ok(())
            }
            Self::RemoveChapter { id } => {
                let position = chapter_position(project, *id)?;
                project.chapters.remove(position);
                Ok(())
            }
            Self::UpdateChapter { id, time, label } => {
                let position = chapter_position(project, *id)?;
                let chapter = project
                    .chapters
                    .get_mut(position)
                    .ok_or_else(|| missing_chapter(*id))?;
                chapter.time = *time;
                chapter.label.clone_from(label);
                Ok(())
            }
            Self::AddAnnotation { annotation } => {
                if project
                    .annotations
                    .iter()
                    .any(|known| known.id == annotation.id)
                {
                    return Err(NleError::EditError(format!(
                        "annotation {} is already in use",
                        annotation.id.0
                    )));
                }
                project.annotations.push(annotation.clone());
                Ok(())
            }
            Self::RemoveAnnotation { id } => {
                let position = annotation_position(project, *id)?;
                project.annotations.remove(position);
                Ok(())
            }
            Self::UpdateAnnotation { annotation } => {
                let position = annotation_position(project, annotation.id)?;
                let slot = project
                    .annotations
                    .get_mut(position)
                    .ok_or_else(|| missing_annotation(annotation.id))?;
                *slot = annotation.clone();
                Ok(())
            }
            Self::AddZoom { zoom } => {
                if project.zooms.iter().any(|known| known.id == zoom.id) {
                    return Err(NleError::EditError(format!(
                        "zoom {} is already in use",
                        zoom.id.0
                    )));
                }
                project.zooms.push(zoom.clone());
                Ok(())
            }
            Self::RemoveZoom { id } => {
                let position = zoom_position(project, *id)?;
                project.zooms.remove(position);
                Ok(())
            }
            Self::UpdateZoom { zoom } => {
                let position = zoom_position(project, zoom.id)?;
                let slot = project
                    .zooms
                    .get_mut(position)
                    .ok_or_else(|| missing_zoom(zoom.id))?;
                *slot = zoom.clone();
                Ok(())
            }
            Self::AddAnalyzer { analyzer } => {
                project.analyzers.push(analyzer.clone());
                Ok(())
            }
            Self::RemoveAnalyzer { index } => {
                if *index >= project.analyzers.len() {
                    return Err(missing_analyzer(*index));
                }
                project.analyzers.remove(*index);
                Ok(())
            }
            Self::ReplaceAnalyzer { index, analyzer } => {
                let slot = project
                    .analyzers
                    .get_mut(*index)
                    .ok_or_else(|| missing_analyzer(*index))?;
                *slot = analyzer.clone();
                Ok(())
            }
            Self::AddRenderer { renderer } => {
                project.renderers.push(renderer.clone());
                Ok(())
            }
            Self::RemoveRenderer { index } => {
                if *index >= project.renderers.len() {
                    return Err(missing_renderer(*index));
                }
                project.renderers.remove(*index);
                Ok(())
            }
            Self::ReplaceRenderer { index, renderer } => {
                let slot = project
                    .renderers
                    .get_mut(*index)
                    .ok_or_else(|| missing_renderer(*index))?;
                *slot = renderer.clone();
                Ok(())
            }
            Self::MoveRenderer { from, to } => {
                let count = project.renderers.len();
                if let Some(index) = [*from, *to].into_iter().find(|index| *index >= count) {
                    return Err(missing_renderer(index));
                }
                let renderer = project.renderers.remove(*from);
                project.renderers.insert(*to, renderer);
                Ok(())
            }
        }
    }
}

/// The edit `Edit::SplitClip`: cut each clip under `at` into two clips.
///
/// The rules are in the doc comment of `Edit::SplitClip`.
fn split_clips(project: &mut EditProject, at: Seconds) -> Result<(), NleError> {
    let targets: Vec<ClipId> = project
        .clips_under(at.get())
        .iter()
        .map(|clip| clip.id)
        .collect();
    if targets.is_empty() {
        return Err(NleError::EditError(format!(
            "no clip is under {} s",
            at.get()
        )));
    }
    let no_free_id = || NleError::EditError("no clip id is free".to_string());
    // `next_clip_id` saturates, so the first id can be in use.
    let mut next = project.next_clip_id();
    if project.clips.iter().any(|clip| clip.id == next) {
        return Err(no_free_id());
    }
    // The index of each track that gets a second clip.
    let mut cut_tracks: Vec<usize> = Vec::new();
    for (index, id) in targets.into_iter().enumerate() {
        if index > 0 {
            next = ClipId(next.0.checked_add(1).ok_or_else(no_free_id)?);
        }
        let position = clip_position(project, id)?;
        let first = project
            .clips
            .get_mut(position)
            .ok_or_else(|| missing_clip(id))?;
        let cut = first.cut_point(at.get()).ok_or_else(|| {
            NleError::EditError(format!("clip {} is not under {} s", id.0, at.get()))
        })?;
        let second = Clip {
            id: next,
            source: Arc::clone(&first.source),
            in_point: cut,
            out_point: first.out_point,
            timeline_offset: at,
            transition: Transition::Cut,
        };
        first.out_point = cut;
        project.clips.insert(position + 1, second);
        for (track_index, track) in project.timeline.iter_mut().enumerate() {
            if let Some(place) = track.clips.iter().position(|clip| *clip == id) {
                track.clips.insert(place + 1, next);
                if !cut_tracks.contains(&track_index) {
                    cut_tracks.push(track_index);
                }
            }
        }
    }
    for track_index in cut_tracks {
        order_by_start(project, track_index);
    }
    Ok(())
}

/// Put the clips of a track in their play order, `EditProject::track_order`.
/// Thus one function holds the rule of the play order, and the order on the
/// track is the order that a drag counts. A tie keeps the order on the track,
/// so a clip that the caller pushed last goes after the clips that start at
/// the same time. A track index with no track changes nothing.
fn order_by_start(project: &mut EditProject, track_index: usize) {
    let Some(track) = project.timeline.get(track_index) else {
        return;
    };
    let order: Vec<ClipId> = project
        .track_order(track)
        .iter()
        .map(|clip| clip.id)
        .collect();
    if let Some(track) = project.timeline.get_mut(track_index) {
        track.clips = order;
    }
}

/// The edit `Edit::ReorderClip`: put clip `id` at `index` in the play order
/// of its track, then start each clip of the track at the end of the clip
/// before it, from the earliest start on the track.
///
/// The play order of a track is `EditProject::track_order`. After the edit,
/// the order on the track is the new play order.
fn reorder_clip(project: &mut EditProject, id: ClipId, index: usize) -> Result<(), NleError> {
    clip_position(project, id)?;
    let position = project
        .timeline
        .iter()
        .position(|track| track.clips.contains(&id))
        .ok_or_else(|| NleError::EditError(format!("clip {} is on no track", id.0)))?;
    let track = project
        .timeline
        .get(position)
        .ok_or_else(|| missing_clip(id))?;
    let played = project.track_order(track);
    if index >= played.len() {
        return Err(NleError::EditError(format!(
            "place {index} is past the end of track {}, which holds {} clips",
            track.id.0,
            played.len()
        )));
    }
    // The first clip of the play order starts earliest.
    let mut at = played
        .first()
        .map_or(0.0, |clip| clip.timeline_offset.get());
    let mut order: Vec<ClipId> = played.iter().map(|clip| clip.id).collect();
    let from = order
        .iter()
        .position(|clip_id| *clip_id == id)
        .ok_or_else(|| missing_clip(id))?;
    let moved = order.remove(from);
    order.insert(index, moved);
    for clip_id in &order {
        let clip = project
            .clips
            .iter_mut()
            .find(|clip| clip.id == *clip_id)
            .ok_or_else(|| missing_clip(*clip_id))?;
        clip.timeline_offset = Seconds::new(at)?;
        at += clip.out_point.get() - clip.in_point.get();
    }
    if let Some(track) = project.timeline.get_mut(position) {
        track.clips = order;
    }
    Ok(())
}

/// The edit error for a filter index that is out of range.
fn missing_filter(index: usize) -> NleError {
    NleError::EditError(format!("filter index {index} is out of range"))
}

/// The edit error for an analyzer index that is out of range.
fn missing_analyzer(index: usize) -> NleError {
    NleError::EditError(format!("analyzer index {index} is out of range"))
}

/// The edit error for a renderer index that is out of range.
fn missing_renderer(index: usize) -> NleError {
    NleError::EditError(format!("renderer index {index} is out of range"))
}

/// The edit error for a clip that does not exist.
pub(crate) fn missing_clip(id: ClipId) -> NleError {
    NleError::EditError(format!("clip {} does not exist", id.0))
}

/// The edit error for a track that does not exist.
fn missing_track(id: TrackId) -> NleError {
    NleError::EditError(format!("track {} does not exist", id.0))
}

/// The edit error for a chapter marker that does not exist.
fn missing_chapter(id: ChapterId) -> NleError {
    NleError::EditError(format!("chapter {} does not exist", id.0))
}

/// The index of chapter `id` in the chapters of the project, or an edit error.
fn chapter_position(project: &EditProject, id: ChapterId) -> Result<usize, NleError> {
    project
        .chapters
        .iter()
        .position(|chapter| chapter.id == id)
        .ok_or_else(|| missing_chapter(id))
}

/// The edit error for an annotation marker that does not exist.
pub(crate) fn missing_annotation(id: AnnotationId) -> NleError {
    NleError::EditError(format!("annotation {} does not exist", id.0))
}

/// The index of annotation `id` in the annotations of the project, or an edit
/// error.
fn annotation_position(project: &EditProject, id: AnnotationId) -> Result<usize, NleError> {
    project
        .annotations
        .iter()
        .position(|annotation| annotation.id == id)
        .ok_or_else(|| missing_annotation(id))
}

/// The edit error for a zoom marker that does not exist.
fn missing_zoom(id: ZoomId) -> NleError {
    NleError::EditError(format!("zoom {} does not exist", id.0))
}

/// The index of zoom `id` in the zooms of the project, or an edit error.
fn zoom_position(project: &EditProject, id: ZoomId) -> Result<usize, NleError> {
    project
        .zooms
        .iter()
        .position(|zoom| zoom.id == id)
        .ok_or_else(|| missing_zoom(id))
}

/// The index of clip `id` in the clips of the project, or an edit error.
fn clip_position(project: &EditProject, id: ClipId) -> Result<usize, NleError> {
    project
        .clips
        .iter()
        .position(|clip| clip.id == id)
        .ok_or_else(|| missing_clip(id))
}

/// The index of track `id` in the timeline, or an edit error.
fn track_position(project: &EditProject, id: TrackId) -> Result<usize, NleError> {
    project
        .timeline
        .iter()
        .position(|track| track.id == id)
        .ok_or_else(|| missing_track(id))
}

/// What the editor keeps of the render of its project: the recording, the
/// marks, the time map, the stages, and the times of the redactions. The
/// recording and the time map are shared, so the preview holds them with no
/// copy.
#[derive(Debug, Clone, PartialEq)]
struct Kept {
    recording: Arc<Recording>,
    marks: Vec<Mark>,
    time_map: Arc<TimeMap>,
    stages: Vec<Stage>,
    redactions: Vec<f64>,
}

impl From<Rendered> for Kept {
    fn from(rendered: Rendered) -> Self {
        Self {
            recording: Arc::new(rendered.recording),
            marks: rendered.marks,
            time_map: Arc::new(rendered.time_map),
            stages: rendered.stages,
            redactions: rendered.redactions,
        }
    }
}

/// The renders that the editor keeps of its project in its present state. One
/// value holds them all, so a change of the state empties them together.
#[derive(Debug, Default)]
struct Renders {
    /// The render of the project, after the check of the last edit or a read
    /// of the render made it.
    own: OnceCell<Kept>,
    /// The recording of the last `render_in` that rendered a copy of the
    /// project, and its theme. One window has one preview theme, thus one
    /// theme is sufficient.
    in_theme: RefCell<Option<(crate::export::Theme, Arc<Recording>)>>,
}

impl From<Kept> for Renders {
    fn from(kept: Kept) -> Self {
        Self {
            own: kept.into(),
            ..Self::default()
        }
    }
}

/// The check of `Editor::apply` and `Editor::redo`: the rules of
/// `EditProject::validate`, with no render, so nothing to keep.
fn validate_without_render(next: &EditProject) -> Result<Option<Kept>, NleError> {
    next.validate().map(|()| None)
}

/// An edit that was applied, and the project as it was before.
#[derive(Debug)]
struct Applied {
    edit: Edit,
    before: EditProject,
}

/// The editing state of the app: the project, its undo and redo history, and
/// the filters that render it.
#[derive(Debug)]
pub struct Editor {
    project: EditProject,
    /// The renders of `project`. Each change of `filters`, and each edit that
    /// changes the render, empties them, so they never hold the render of an
    /// earlier state.
    renders: Renders,
    undo: Vec<Applied>,
    redo: Vec<Edit>,
    filters: Arc<FilterRegistry>,
    /// The renderers that a video export can use.
    renderers: Arc<RendererRegistry>,
}

impl Editor {
    /// Make an editor for `project`, with an empty history. It has no renderer
    /// until a call of `set_renderers`.
    ///
    /// # Errors
    /// Returns the `NleError::InvalidProject` of `EditProject::validate`.
    pub fn new(project: EditProject, filters: Arc<FilterRegistry>) -> Result<Self, NleError> {
        project.validate()?;
        Ok(Self {
            project,
            renders: Renders::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            filters,
            renderers: Arc::default(),
        })
    }

    /// The project in its present state.
    #[must_use]
    pub fn project(&self) -> &EditProject {
        &self.project
    }

    /// Take `filters` for each render from now on. The project and the history
    /// stay. The next read of the render makes it again, thus a filter that is
    /// new in `filters` applies, and a filter that is gone fails the render.
    pub fn set_filters(&mut self, filters: Arc<FilterRegistry>) {
        self.filters = filters;
        self.renders = Renders::default();
    }

    /// Take `renderers` for each video export from now on. The project, the
    /// history, and the render stay, because a renderer changes no event.
    pub fn set_renderers(&mut self, renderers: Arc<RendererRegistry>) {
        self.renderers = renderers;
    }

    /// Apply `edit`. On success the edit goes on the undo history and the
    /// redo history is cleared.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the edit names something that does
    /// not exist or an id that is in use, and `NleError::InvalidProject` when
    /// the result breaks a rule of `EditProject::validate`. A refused edit
    /// changes nothing.
    pub fn apply(&mut self, edit: Edit) -> Result<(), NleError> {
        self.commit(edit, validate_without_render)?;
        self.redo.clear();
        Ok(())
    }

    /// Apply `edit` like `apply`, and also refuse it when the project after
    /// the edit does not render. A project with no clip does not render, so
    /// use `apply` for an edit that can leave the project empty.
    ///
    /// A refused edit changes nothing: the project, the undo history, and the
    /// redo history stay as they were.
    ///
    /// # Errors
    /// Returns the errors of `apply`, and the errors of
    /// `FilterRegistry::render` for the project after the edit, for example
    /// `NleError::RenderError` when a filter answers a length that is not
    /// finite.
    pub fn apply_renderable(&mut self, edit: Edit) -> Result<(), NleError> {
        let filters = Arc::clone(&self.filters);
        self.commit(edit, move |next| {
            filters
                .render_with_marks(next)
                .map(|rendered| Some(Kept::from(rendered)))
        })?;
        self.redo.clear();
        Ok(())
    }

    /// Apply `edit` to a copy of the project, run `check` on the copy, and
    /// only then make it the project and put the edit on the undo history.
    /// `check` answers what to keep of the render of the copy when it
    /// rendered the copy. A failure of the edit or of `check` changes
    /// nothing. It leaves the redo history alone.
    fn commit(
        &mut self,
        edit: Edit,
        check: impl FnOnce(&EditProject) -> Result<Option<Kept>, NleError>,
    ) -> Result<(), NleError> {
        let mut next = self.project.clone();
        edit.apply_to(&mut next)?;
        let kept = check(&next)?;
        let before = std::mem::replace(&mut self.project, next);
        if let Some(kept) = kept {
            self.renders = kept.into();
        } else if edit.changes_render() {
            self.renders = Renders::default();
        }
        self.undo.push(Applied { edit, before });
        Ok(())
    }

    /// Undo the last edit. Returns `false` when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(applied) = self.undo.pop() else {
            return false;
        };
        self.project = applied.before;
        if applied.edit.changes_render() {
            self.renders = Renders::default();
        }
        self.redo.push(applied.edit);
        true
    }

    /// Redo the last undone edit. Returns `Ok(false)` when there is nothing
    /// to redo.
    ///
    /// # Errors
    /// Returns the error of the edit, if it is refused now.
    pub fn redo(&mut self) -> Result<bool, NleError> {
        let Some(edit) = self.redo.last().cloned() else {
            return Ok(false);
        };
        // A refused edit stays on the redo history, and nothing changes.
        self.commit(edit, validate_without_render)?;
        self.redo.pop();
        Ok(true)
    }

    /// Whether `undo` has an edit to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether `redo` has an edit to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The recording of the render of the project in its present state. One
    /// render of a state gives its recording, its duration, and its marks.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn render(&self) -> Result<Arc<Recording>, NleError> {
        self.kept().map(|kept| Arc::clone(&kept.recording))
    }

    /// What the editor keeps of the render of the project in its present
    /// state. It renders the project only when no check and no earlier read
    /// rendered this state. A render that fails is not kept, so the next read
    /// renders again.
    fn kept(&self) -> Result<&Kept, NleError> {
        if let Some(kept) = self.renders.own.get() {
            return Ok(kept);
        }
        let rendered = self.filters.render_with_marks(&self.project)?;
        Ok(self.renders.own.get_or_init(|| Kept::from(rendered)))
    }

    /// The recording of the render of the project as a web page or a video
    /// export in `theme` renders it. The preview uses it. When `theme`
    /// changes no keystroke HUD filter, it is the recording of `render`, so
    /// a kept render gives it with no second render. Else it renders a copy
    /// of the project. The editor keeps that render with its theme until the
    /// state changes or a call for a different theme replaces it. A render
    /// that fails is not kept.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn render_in(&self, theme: crate::export::Theme) -> Result<Arc<Recording>, NleError> {
        let Some(project) = self.project_in(Some(theme)) else {
            return self.render();
        };
        if let Some((kept_theme, recording)) = &*self.renders.in_theme.borrow() {
            if *kept_theme == theme {
                return Ok(Arc::clone(recording));
            }
        }
        let recording = Arc::new(self.filters.render(&project)?);
        self.renders
            .in_theme
            .replace(Some((theme, Arc::clone(&recording))));
        Ok(recording)
    }

    /// A copy of the project in which each keystroke HUD filter takes
    /// `theme`. The answer is `None` when `theme` is `None`, or when the copy
    /// has the same filters as the project. Then the render of the project is
    /// also its render in `theme`.
    fn project_in(&self, theme: Option<crate::export::Theme>) -> Option<EditProject> {
        let theme = theme?;
        let mut project = self.project.clone();
        crate::filters::keystroke_hud::follow_export_theme(&mut project, theme);
        (project.filters != self.project.filters).then_some(project)
    }

    /// Export the render of the project in its present state as `request`
    /// asks. An export to a web page or a video renders each keystroke HUD
    /// filter with the theme of the export, and `render_in` does the same for
    /// the preview. When that theme changes no keystroke HUD filter and the
    /// editor keeps the render of the state, the export writes the kept render
    /// with no copy. Else the export renders a copy of the state on a blocking
    /// thread. The renderers of the project draw on each frame of a video, and no
    /// other export takes them. The future borrows nothing from the editor. It
    /// reports `ExportProgress::Rendering` first, then the stages of
    /// `export::export_recording`.
    ///
    /// # Errors
    /// The future gives the errors of `RendererRegistry::prepare` before the first
    /// stage, thus the file at the output path stays. It also gives the errors of
    /// `FilterRegistry::render` and of `export::export_recording`, and
    /// `NleError::TaskError` when the render panics.
    pub fn export(
        &self,
        request: ExportRequest,
        progress: impl FnMut(ExportProgress) + Send + 'static,
    ) -> impl std::future::Future<Output = Result<PathBuf, NleError>> + Send + 'static {
        self.export_with(request, progress, Machine::of_the_user())
    }

    /// `export` on `machine`, so that a test finds a `beta` and an FFmpeg of its
    /// own.
    pub(crate) fn export_with(
        &self,
        request: ExportRequest,
        mut progress: impl FnMut(ExportProgress) + Send + 'static,
        machine: Machine,
    ) -> impl std::future::Future<Output = Result<PathBuf, NleError>> + Send + 'static {
        let (kept, project) = match self.project_in(request.target.theme()) {
            Some(themed) => (None, themed),
            None => (
                self.renders
                    .own
                    .get()
                    .map(|kept| Arc::clone(&kept.recording)),
                self.project.clone(),
            ),
        };
        let filters = Arc::clone(&self.filters);
        let renderers = if request.target.takes_renderers() {
            self.renderers.prepare(&self.project.renderers)
        } else {
            Ok(PreparedRenderers::default())
        };
        async move {
            let renderers = renderers?;
            progress(ExportProgress::Rendering);
            let recording = match kept {
                Some(kept) => kept,
                None => {
                    crate::commands::run_blocking(move || filters.render(&project).map(Arc::new))
                        .await?
                }
            };
            crate::export::export_recording_with(recording, renderers, request, progress, machine)
                .await
        }
    }

    /// The duration of the render of the project in its present state. One
    /// render of a state gives its recording, its duration, and its marks.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn rendered_duration(&self) -> Result<f64, NleError> {
        self.kept().map(|kept| kept.recording.duration)
    }

    /// The marks of the render of the project in its present state, in time
    /// order. One render of a state gives its recording, its duration, and its
    /// marks.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn rendered_marks(&self) -> Result<Vec<Mark>, NleError> {
        self.kept().map(|kept| kept.marks.clone())
    }

    /// The time map of the render of the project in its present state: the
    /// map from a time of the project timeline to the time of the rendered
    /// recording, and back. One render of a state gives its recording, its
    /// duration, its marks, and its time map.
    ///
    /// The recording of `render_in` has the same map. A theme changes only
    /// the keystroke HUD filters, and a screen filter moves no time.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn rendered_time_map(&self) -> Result<Arc<TimeMap>, NleError> {
        self.kept().map(|kept| Arc::clone(&kept.time_map))
    }

    /// The stages of the render of the project in its present state: entry `i`
    /// is the timeline that filter `i` of the project gets, and the last entry
    /// is the timeline of the rendered recording (see
    /// `crate::pipeline::Rendered::stages`).
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn rendered_stages(&self) -> Result<&[Stage], NleError> {
        self.kept().map(|kept| kept.stages.as_slice())
    }

    /// The times of the project timeline where a redaction of the project
    /// changed the data of an event, in time order (see
    /// `crate::pipeline::Rendered::redactions`). They come from the render that
    /// the editor keeps, so a read runs no filter again.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::render`.
    pub fn rendered_redactions(&self) -> Result<&[f64], NleError> {
        self.kept().map(|kept| kept.redactions.as_slice())
    }

    /// Run `filters` in place of the filters of the project, and let `fit`
    /// change each one before it runs (see `FilterRegistry::fit_filters`). The
    /// project does not change.
    ///
    /// # Errors
    /// Returns the errors of `FilterRegistry::fit_filters`.
    pub(crate) fn fit_filters(
        &self,
        filters: Vec<AppliedFilter>,
        fit: impl FnMut(usize, &AppliedFilter, &Stage) -> AppliedFilter,
    ) -> Result<Vec<AppliedFilter>, NleError> {
        let project = EditProject {
            filters,
            ..self.project.clone()
        };
        self.filters.fit_filters(&project, fit)
    }

    /// Write the rendered recording of this state to `path`.
    ///
    /// The future holds a copy of the state, so it borrows nothing from the
    /// editor. `compress` is as for the save of a recording: `None` follows
    /// the `.gz` ending of the file name.
    ///
    /// # Errors
    /// The future gives `NleError::SaveError` when the path is refused or the
    /// file cannot be written, the errors of `FilterRegistry::render`, and
    /// `NleError::TaskError` when the work panics.
    pub fn save_recording(
        &self,
        path: String,
        compress: Option<bool>,
    ) -> impl std::future::Future<Output = Result<(), NleError>> + Send + 'static {
        let export = self.export(
            ExportRequest {
                output_path: PathBuf::from(path),
                target: ExportTarget::Recording { compress },
            },
            |_| {},
        );
        async move { export.await.map(|_| ()) }
    }
}

#[cfg(test)]
mod tests;
