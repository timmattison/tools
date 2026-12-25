//! The rules of the edit project: its constructor, its validation, its ids, its
//! length, and its file format.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::annotation::{AnnotationId, AnnotationMarker};
use crate::error::NleError;
use crate::json_file;
use crate::types::{
    AppliedAnalyzer, AppliedFilter, AppliedRenderer, ChapterId, ChapterMarker, Clip, ClipId,
    EditProject, Event, FilterRegion, Recording, Seconds, TimelineTrack, TrackId, Transition,
};
use crate::zoom::{ZoomId, ZoomMarker};

/// The form of a project in its file. Each source is written once, and each
/// clip names its source by its index in `sources`.
#[derive(Serialize, Deserialize)]
pub(crate) struct ProjectFile {
    sources: Vec<Arc<Recording>>,
    clips: Vec<ClipFile>,
    timeline: Vec<TimelineTrack>,
    filters: Vec<AppliedFilter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chapters: Vec<ChapterMarker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<AnnotationMarker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    zooms: Vec<ZoomMarker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    analyzers: Vec<AppliedAnalyzer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    renderers: Vec<AppliedRenderer>,
}

/// A clip in the file of a project: `source` is an index in `ProjectFile::sources`.
#[derive(Serialize, Deserialize)]
struct ClipFile {
    id: ClipId,
    source: usize,
    in_point: Seconds,
    out_point: Seconds,
    timeline_offset: Seconds,
    /// A clip with a hard cut writes no key, and a file with no key reads as a cut.
    #[serde(default, skip_serializing_if = "Transition::is_cut")]
    transition: Transition,
}

impl From<EditProject> for ProjectFile {
    /// Share sources by `Arc::ptr_eq` only. Two different `Arc`s with equal
    /// content stay two entries, because a compare of the events is costly.
    fn from(project: EditProject) -> Self {
        let mut sources: Vec<Arc<Recording>> = Vec::new();
        let mut clips = Vec::with_capacity(project.clips.len());
        for clip in project.clips {
            let index = sources
                .iter()
                .position(|known| Arc::ptr_eq(known, &clip.source))
                .unwrap_or_else(|| {
                    sources.push(Arc::clone(&clip.source));
                    sources.len() - 1
                });
            clips.push(ClipFile {
                id: clip.id,
                source: index,
                in_point: clip.in_point,
                out_point: clip.out_point,
                timeline_offset: clip.timeline_offset,
                transition: clip.transition,
            });
        }
        Self {
            sources,
            clips,
            timeline: project.timeline,
            filters: project.filters,
            chapters: project.chapters,
            annotations: project.annotations,
            zooms: project.zooms,
            analyzers: project.analyzers,
            renderers: project.renderers,
        }
    }
}

impl TryFrom<ProjectFile> for EditProject {
    type Error = String;

    /// A clip that names a source the table does not hold is an error. A source
    /// that no clip names is dropped.
    fn try_from(file: ProjectFile) -> Result<Self, Self::Error> {
        let mut clips = Vec::with_capacity(file.clips.len());
        for clip in file.clips {
            let source = file.sources.get(clip.source).ok_or_else(|| {
                format!(
                    "clip {} names source {}, but the file holds {} sources",
                    clip.id.0,
                    clip.source,
                    file.sources.len()
                )
            })?;
            clips.push(Clip {
                id: clip.id,
                source: Arc::clone(source),
                in_point: clip.in_point,
                out_point: clip.out_point,
                timeline_offset: clip.timeline_offset,
                transition: clip.transition,
            });
        }
        Ok(Self {
            clips,
            timeline: file.timeline,
            filters: file.filters,
            chapters: file.chapters,
            annotations: file.annotations,
            zooms: file.zooms,
            analyzers: file.analyzers,
            renderers: file.renderers,
        })
    }
}

/// The id for a new item: one more than the largest of `ids`, or 1 when there is
/// none. The id saturates at `u64::MAX`.
fn next_id(ids: impl Iterator<Item = u64>) -> u64 {
    ids.max().map_or(1, |largest| largest.saturating_add(1))
}

impl EditProject {
    /// Make a project of one clip that holds the whole `source`, on one track.
    /// The project has one chapter marker for each chapter of `source`, in the
    /// order of `source`, with the ids 1, 2, 3, and so on. It has one
    /// annotation marker for each annotation of `source`, and one zoom marker for
    /// each zoom of `source`, the same way.
    ///
    /// # Errors
    /// Returns `NleError::InvalidTime` when the duration of `source` or the
    /// time of one of its chapters or the start or the duration of one of its
    /// annotations or zooms is not a valid time, and
    /// `NleError::InvalidProject` when the project breaks a rule of
    /// `EditProject::validate`, for example a chapter label that holds only
    /// white space or an annotation with an empty text.
    pub fn from_recording(source: Arc<Recording>) -> Result<Self, NleError> {
        let out_point = Seconds::new(source.duration)?;
        let chapters = (1..)
            .zip(&source.chapters)
            .map(|(id, chapter)| {
                Ok(ChapterMarker {
                    id: ChapterId(id),
                    time: Seconds::new(chapter.time)?,
                    label: chapter.label.clone(),
                })
            })
            .collect::<Result<Vec<_>, NleError>>()?;
        let annotations = (1..)
            .zip(&source.annotations)
            .map(|(id, annotation)| {
                Ok(AnnotationMarker {
                    id: AnnotationId(id),
                    start: Seconds::new(annotation.start)?,
                    duration: Seconds::new(annotation.duration)?,
                    content: annotation.content.clone(),
                })
            })
            .collect::<Result<Vec<_>, NleError>>()?;
        let zooms = (1..)
            .zip(&source.zooms)
            .map(|(id, zoom)| {
                Ok(ZoomMarker {
                    id: ZoomId(id),
                    start: Seconds::new(zoom.start)?,
                    duration: Seconds::new(zoom.duration)?,
                    content: zoom.content.clone(),
                })
            })
            .collect::<Result<Vec<_>, NleError>>()?;
        let clip = Clip {
            id: ClipId(1),
            source,
            in_point: Seconds::ZERO,
            out_point,
            timeline_offset: Seconds::ZERO,
            transition: Transition::Cut,
        };
        let project = Self {
            clips: vec![clip],
            timeline: vec![TimelineTrack {
                id: TrackId(1),
                clips: vec![ClipId(1)],
            }],
            filters: Vec::new(),
            chapters,
            annotations,
            zooms,
            analyzers: Vec::new(),
            renderers: Vec::new(),
        };
        project.validate()?;
        Ok(project)
    }

    /// The id for a new clip: one more than the largest id in use, or 1 when
    /// there is no clip. The id saturates at `u64::MAX`.
    #[must_use]
    pub fn next_clip_id(&self) -> ClipId {
        ClipId(next_id(self.clips.iter().map(|c| c.id.0)))
    }

    /// The id for a new chapter marker: one more than the largest id in use, or
    /// 1 when there is no marker. The id saturates at `u64::MAX`.
    #[must_use]
    pub fn next_chapter_id(&self) -> ChapterId {
        ChapterId(next_id(self.chapters.iter().map(|c| c.id.0)))
    }

    /// The id for a new annotation marker: one more than the largest id in
    /// use, or 1 when there is no marker. The id saturates at `u64::MAX`.
    #[must_use]
    pub fn next_annotation_id(&self) -> AnnotationId {
        AnnotationId(next_id(self.annotations.iter().map(|a| a.id.0)))
    }

    /// The annotation markers sorted by start, then by id.
    #[must_use]
    pub fn annotations_in_order(&self) -> Vec<&AnnotationMarker> {
        let mut ordered: Vec<&AnnotationMarker> = self.annotations.iter().collect();
        ordered.sort_by(|a, b| {
            a.start
                .get()
                .total_cmp(&b.start.get())
                .then_with(|| a.id.cmp(&b.id))
        });
        ordered
    }

    /// The id for a new zoom marker: one more than the largest id in use, or 1
    /// when there is no marker. The id saturates at `u64::MAX`.
    #[must_use]
    pub fn next_zoom_id(&self) -> ZoomId {
        ZoomId(next_id(self.zooms.iter().map(|z| z.id.0)))
    }

    /// The zoom markers sorted by start, then by id.
    #[must_use]
    pub fn zooms_in_order(&self) -> Vec<&ZoomMarker> {
        let mut ordered: Vec<&ZoomMarker> = self.zooms.iter().collect();
        ordered.sort_by(|a, b| {
            a.start
                .get()
                .total_cmp(&b.start.get())
                .then_with(|| a.id.cmp(&b.id))
        });
        ordered
    }

    /// The chapter markers sorted by time, then by id.
    #[must_use]
    pub fn chapters_in_order(&self) -> Vec<&ChapterMarker> {
        let mut ordered: Vec<&ChapterMarker> = self.chapters.iter().collect();
        ordered.sort_by(|a, b| {
            a.time
                .get()
                .total_cmp(&b.time.get())
                .then_with(|| a.id.cmp(&b.id))
        });
        ordered
    }

    /// The id for a new track: one more than the largest id in use, or 1 when
    /// there is no track. The id saturates at `u64::MAX`.
    #[must_use]
    pub fn next_track_id(&self) -> TrackId {
        TrackId(next_id(self.timeline.iter().map(|t| t.id.0)))
    }

    /// The clips of `track` in their play order: by their start on the
    /// timeline. A tie keeps the order on the track. An id that names no clip
    /// of the project is skipped.
    #[must_use]
    pub fn track_order<'a>(&'a self, track: &TimelineTrack) -> Vec<&'a Clip> {
        let mut clips: Vec<&Clip> = track
            .clips
            .iter()
            .filter_map(|id| self.clips.iter().find(|clip| clip.id == *id))
            .collect();
        // A stable sort keeps the order on the track on a tie.
        clips.sort_by(|a, b| a.timeline_offset.get().total_cmp(&b.timeline_offset.get()));
        clips
    }

    /// The clips under `time` on the timeline: each clip on a track that
    /// `Clip::cut_point` can cut at `time`. Thus a clip that starts or ends at
    /// `time` is not under it, and a time that is not finite has no clip under
    /// it. The answer is in the order of the timeline: track order, then the
    /// play order of the track (`EditProject::track_order`).
    #[must_use]
    pub fn clips_under(&self, time: f64) -> Vec<&Clip> {
        self.timeline
            .iter()
            .flat_map(|track| self.track_order(track))
            .filter(|clip| clip.cut_point(time).is_some())
            .collect()
    }

    /// The end of the timeline in seconds: the largest `Clip::timeline_end`
    /// over all clips, or 0.0 when the project has no clip.
    #[must_use]
    pub fn duration(&self) -> f64 {
        self.clips
            .iter()
            .map(Clip::timeline_end)
            .fold(0.0, f64::max)
    }

    /// The number of events that the clips of the project hold.
    #[must_use]
    pub fn event_count(&self) -> usize {
        self.clips
            .iter()
            .map(|clip| clip.timeline_events().count())
            .sum()
    }

    /// Load a project from a JSON file, plain or gzip (found by its magic
    /// bytes), and check its rules. The clips that name one source of the file
    /// share one `Arc` of it.
    ///
    /// # Errors
    /// Returns `NleError::LoadError` when the file cannot be read,
    /// `NleError::InvalidFormat` when it is empty or does not parse as a project
    /// (a negative time is a parse failure, and so is a clip that names a source
    /// that the file does not hold), and `NleError::InvalidProject`
    /// when it parses but breaks a rule of `validate`.
    pub fn load(path: &Path) -> Result<Self, NleError> {
        let project: Self = json_file::load(path, "project")?;
        project.validate()?;
        Ok(project)
    }

    /// Save the project to a JSON file, optionally gzip compressed. The save is
    /// atomic, as the save of a recording is. The file holds each source once:
    /// the clips that share one `Arc` name one entry.
    ///
    /// # Errors
    /// Returns `NleError::SaveError` when the project cannot be serialized,
    /// compressed, or written.
    pub fn save(&self, path: &Path, compress: bool) -> Result<(), NleError> {
        json_file::save(self, path, compress, "project")
    }

    /// Check the rules of a project.
    ///
    /// The rules, in order: each clip id and each track id is unique; each clip
    /// has `in_point <= out_point <= source duration`; each fade lasts more than
    /// 0 s; each clip id on a track names a clip, and each clip is on exactly
    /// one track, exactly once; each filter range has `start <= end`; each
    /// chapter id is unique; each chapter label holds a character that is not
    /// white space; each annotation id is unique; each annotation lasts more
    /// than 0 s, ends at a finite time, and passes `AnnotationContent::check`;
    /// each zoom id is unique; each zoom lasts more than 0 s, ends at a finite
    /// time, and passes `ZoomContent::check`. Two zooms can overlap, because the
    /// view goes from one to the other with no jump.
    ///
    /// # Errors
    /// Returns `NleError::InvalidProject` for the first broken rule.
    pub fn validate(&self) -> Result<(), NleError> {
        let invalid = |message: String| Err(NleError::InvalidProject(message));

        let mut clip_ids = HashSet::new();
        for clip in &self.clips {
            if !clip_ids.insert(clip.id) {
                return invalid(format!("clip id {} is used twice", clip.id.0));
            }
        }
        let mut track_ids = HashSet::new();
        for track in &self.timeline {
            if !track_ids.insert(track.id) {
                return invalid(format!("track id {} is used twice", track.id.0));
            }
        }

        for clip in &self.clips {
            let (in_point, out_point) = (clip.in_point.get(), clip.out_point.get());
            let duration = clip.source.duration;
            if in_point > out_point {
                return invalid(format!(
                    "clip {} starts at {in_point} s, after its end at {out_point} s",
                    clip.id.0
                ));
            }
            // A NaN or a negative duration fails the comparison too.
            if !matches!(
                out_point.partial_cmp(&duration),
                Some(Ordering::Less | Ordering::Equal)
            ) {
                return invalid(format!(
                    "clip {} ends at {out_point} s, after the end of its source at {duration} s",
                    clip.id.0
                ));
            }
        }

        for clip in &self.clips {
            if let Transition::Fade(fade) = clip.transition {
                if fade.duration.get() <= 0.0 {
                    return invalid(format!("clip {} has a fade of no duration", clip.id.0));
                }
            }
        }

        let mut uses: HashMap<ClipId, usize> = HashMap::new();
        for track in &self.timeline {
            for id in &track.clips {
                if !clip_ids.contains(id) {
                    return invalid(format!(
                        "track {} names clip {}, which does not exist",
                        track.id.0, id.0
                    ));
                }
                *uses.entry(*id).or_insert(0) += 1;
            }
        }
        for clip in &self.clips {
            match uses.get(&clip.id).copied().unwrap_or(0) {
                1 => {}
                0 => return invalid(format!("clip {} is on no track", clip.id.0)),
                n => return invalid(format!("clip {} is on a track {n} times", clip.id.0)),
            }
        }

        for filter in &self.filters {
            if let FilterRegion::Range { start, end } = &filter.region {
                if start > end {
                    return invalid(format!(
                        "filter {} has a range that starts at {} s, after its end at {} s",
                        filter.kind.as_str(),
                        start.get(),
                        end.get()
                    ));
                }
            }
        }

        let mut chapter_ids = HashSet::new();
        for chapter in &self.chapters {
            if !chapter_ids.insert(chapter.id) {
                return invalid(format!("chapter id {} is used twice", chapter.id.0));
            }
        }
        for chapter in &self.chapters {
            if chapter.label.trim().is_empty() {
                return invalid(format!("chapter {} has an empty label", chapter.id.0));
            }
        }

        let mut annotation_ids = HashSet::new();
        for annotation in &self.annotations {
            if !annotation_ids.insert(annotation.id) {
                return invalid(format!("annotation id {} is used twice", annotation.id.0));
            }
        }
        for annotation in &self.annotations {
            let id = annotation.id.0;
            if annotation.duration.get() <= 0.0 {
                return invalid(format!("annotation {id} has no duration"));
            }
            if !(annotation.start.get() + annotation.duration.get()).is_finite() {
                return invalid(format!("annotation {id} ends after the largest time"));
            }
            if let Err(reason) = annotation.content.check() {
                return invalid(format!("annotation {id}: {reason}"));
            }
        }

        let mut zoom_ids = HashSet::new();
        for zoom in &self.zooms {
            if !zoom_ids.insert(zoom.id) {
                return invalid(format!("zoom id {} is used twice", zoom.id.0));
            }
        }
        for zoom in &self.zooms {
            let id = zoom.id.0;
            if zoom.duration.get() <= 0.0 {
                return invalid(format!("zoom {id} has no duration"));
            }
            if !(zoom.start.get() + zoom.duration.get()).is_finite() {
                return invalid(format!("zoom {id} ends after the largest time"));
            }
            if let Err(reason) = zoom.content.check() {
                return invalid(format!("zoom {id}: {reason}"));
            }
        }

        Ok(())
    }
}

impl Clip {
    /// The events that this clip holds, with their times moved onto the timeline.
    ///
    /// A clip holds each event of its source with `in_point <= time < out_point`.
    /// A clip whose `out_point` is the end of its source
    /// (`out_point >= source.duration`) also holds an event at exactly
    /// `out_point`. A recording sets its duration to the time of the last
    /// event, so a clip of the whole recording keeps the last event, and two
    /// clips that a cut splits at one time do not both hold an event at that
    /// time. An event at time `t` goes to `t - in_point + timeline_offset`.
    pub fn timeline_events(&self) -> impl Iterator<Item = Event> + '_ {
        let in_point = self.in_point.get();
        self.source
            .events
            .iter()
            .filter(move |event| self.holds(event.time))
            .map(move |event| Event {
                time: event.time - in_point + self.timeline_offset.get(),
                ..event.clone()
            })
    }

    /// The end of this clip on the timeline in seconds:
    /// `timeline_offset + (out_point - in_point)`.
    #[must_use]
    pub fn timeline_end(&self) -> f64 {
        self.timeline_offset.get() + (self.out_point.get() - self.in_point.get())
    }

    /// The source time of a cut of this clip at `time` on the timeline, or
    /// `None` when the cut does not give two pieces that each have a length.
    ///
    /// The cut needs `time` after the start and before the end
    /// (`Clip::timeline_end`) on the timeline, and the source time
    /// `in_point + (time - timeline_offset)` after the in point and before the
    /// out point. Both sums are in doubles, and they can disagree in the last
    /// place in each direction, thus the cut needs both tests. A clip with in
    /// point 0.1 s and out point 0.4 s at 0 s ends at 0.30000000000000004 s,
    /// but a cut at 0.3 s gives the out point. A clip with in point 0 s and
    /// out point 5 s at 4.2 s ends at 9.2 s, but a cut at 9.2 s gives
    /// 4.999999999999999 s. Neither clip has a cut there. A time that is not
    /// finite gives `None`.
    #[must_use]
    pub fn cut_point(&self, time: f64) -> Option<Seconds> {
        if !time.is_finite() {
            return None;
        }
        let (in_point, out_point) = (self.in_point.get(), self.out_point.get());
        let start = self.timeline_offset.get();
        let cut = in_point + (time - start);
        if start < time && time < self.timeline_end() && in_point < cut && cut < out_point {
            Seconds::new(cut).ok()
        } else {
            None
        }
    }

    /// True when this clip holds an event of its source at `time`, by the
    /// rule of `timeline_events`.
    #[must_use]
    pub fn holds(&self, time: f64) -> bool {
        let (in_point, out_point) = (self.in_point.get(), self.out_point.get());
        let to_the_end = out_point >= self.source.duration;
        time >= in_point && (time < out_point || (to_the_end && time == out_point))
    }
}

#[cfg(test)]
mod tests;
