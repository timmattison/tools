//! The preview pane: the terminal of the edited recording at the playhead.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use dioxus::prelude::*;

use super::renderers::PreviewNotice;
use super::Document;
use crate::format::format_duration;
use crate::pipeline::TimeMap;
use crate::preview::playback::{advance, play_from, step_frame, Playhead, Rate, FRAME_INTERVAL};
use crate::preview::screen::{hex, Screen};
use crate::preview::{Preview, PreviewTheme};
use crate::types::{Recording, Seconds};

/// The text of the pane when no recording is open.
const EMPTY_PREVIEW: &str = "Open a recording to preview it here";
/// The label of the transport button while the recording is paused or stopped.
const PLAY_LABEL: &str = "Play";
/// The label of the transport button while the recording plays.
const PAUSE_LABEL: &str = "Pause";
/// The label of the button that stops playback and returns to the start.
const STOP_LABEL: &str = "Stop";
/// The label of the menu that picks the theme of the preview.
const THEME_LABEL: &str = "Theme";
/// The start of the message for a project that does not render.
pub(super) const PREVIEW_FAILED_PREFIX: &str = "The project does not render";

/// The render of the open document for the preview: the rendered recording,
/// and the time map from project time to its times. Two values are equal only
/// when they hold the same `Arc`s, so a memo of it compares in O(1) and never
/// compares the events.
#[derive(Clone)]
pub(super) struct Rendered {
    /// The rendered recording, in the theme of the preview.
    pub(super) recording: Arc<Recording>,
    /// The map from a time of the project timeline to a time of `recording`,
    /// and back.
    pub(super) time_map: Arc<TimeMap>,
}

impl PartialEq for Rendered {
    /// Two values are equal when they share one recording and one map.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.recording, &other.recording)
            && Arc::ptr_eq(&self.time_map, &other.time_map)
    }
}

impl Rendered {
    /// The end of the rendered recording: its duration.
    fn end(&self) -> Seconds {
        Seconds::new(self.recording.duration).unwrap_or(Seconds::ZERO)
    }
}

/// What the preview shows: nothing (no document), the recording, or the text
/// of the error of the render.
pub(super) type RenderedState = Option<Result<Rendered, String>>;

/// The render of the project of `document`. The answer is `None` for no
/// document, and the text of the error for a project that does not render.
pub(super) fn render_of(document: &Option<Document>, theme: PreviewTheme) -> RenderedState {
    document.as_ref().map(|open| {
        let editor = &open.editor;
        editor
            .render_in(theme.export_theme())
            .and_then(|recording| {
                editor.rendered_time_map().map(|time_map| Rendered {
                    recording,
                    time_map,
                })
            })
            .map_err(|error| error.to_string())
    })
}

/// The render of the document in the theme of the preview. It reads
/// `Editor::render_in` again when the document or the theme changes. The editor
/// renders again only when it keeps no render for that state and theme.
pub(super) fn use_rendered(
    loaded: Signal<Option<Document>>,
    theme: Signal<PreviewTheme>,
) -> Memo<RenderedState> {
    use_memo(move || render_of(&loaded.read(), theme()))
}

/// The time map of the render and its end. A missing or a failed render has
/// a map with no knot and an end of zero.
fn map_and_end(rendered: &RenderedState) -> (Arc<TimeMap>, Seconds) {
    match rendered {
        Some(Ok(rendered)) => (Arc::clone(&rendered.time_map), rendered.end()),
        _ => (Arc::new(TimeMap::identity()), Seconds::ZERO),
    }
}

/// The state of playback that the preview pane and the timeline share: the
/// playhead and the rate. The buttons of the preview toolbar and the keys of
/// the timeline change it through the methods below, so both do the same.
///
/// Each method reads the signals with `peek`, so a call from a render or an
/// effect does not subscribe to them.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Transport {
    /// The playhead.
    pub(super) playhead: Signal<Playhead>,
    /// The speed and the direction of playback.
    pub(super) rate: Signal<Rate>,
}

/// The transport of a window: the playhead at time zero, and no playback.
pub(super) fn use_transport() -> Transport {
    Transport {
        playhead: use_signal(Playhead::default),
        rate: use_signal(Rate::default),
    }
}

impl Transport {
    /// The time of `rendered` that the playhead shows.
    pub(super) fn rendered_at(self, rendered: &RenderedState) -> Seconds {
        let (map, _) = map_and_end(rendered);
        self.playhead.peek().rendered_on(&map)
    }

    /// Stops playback and puts the playhead at time zero of a render with no
    /// filter that changes time. A new document starts here.
    pub(super) fn reset(mut self) {
        self.rate.set(Rate::PAUSED);
        self.playhead.set(Playhead::default());
    }

    /// Stops playback and puts the playhead at the start of `rendered`.
    pub(super) fn stop(mut self, rendered: &RenderedState) {
        let (map, _) = map_and_end(rendered);
        self.rate.set(Rate::PAUSED);
        self.playhead.set(Playhead::start(map));
    }

    /// Pauses playback. The playhead stays.
    pub(super) fn pause(mut self) {
        if self.rate.peek().is_playing() {
            self.rate.set(Rate::PAUSED);
        }
    }

    /// Puts the playhead at `project`, a time of the project timeline, on
    /// `rendered`. The preview seeks the time that the map of `rendered` gives
    /// for it, held at or below the end.
    pub(super) fn seek_project(mut self, project: Seconds, rendered: &RenderedState) {
        let (map, end) = map_and_end(rendered);
        self.playhead.set(Playhead::at_project(project, map, end));
    }

    /// A press on the label of the chapter at `project`, a time of the
    /// project timeline: pauses, and puts the playhead at the chapter on
    /// `rendered`. The render drops a chapter that its map puts after its
    /// end, so a press on such a chapter changes nothing. A missing or a
    /// failed render drops no chapter, so a press seeks as a press on the
    /// ruler does.
    pub(super) fn seek_chapter(self, project: Seconds, rendered: &RenderedState) {
        let dropped = matches!(
            rendered,
            Some(Ok(current))
                if current.time_map.project_to_rendered(project.get()) > current.end().get()
        );
        if dropped {
            return;
        }
        self.pause();
        self.seek_project(project, rendered);
    }

    /// The key `l`: plays forward at the normal speed from a pause or from
    /// playback back, and two times faster during forward playback. A
    /// playback that starts at the end starts at the start, as Play does.
    pub(super) fn shuttle_forward(self, rendered: &RenderedState) {
        let rate = self.rate.peek().forward();
        self.play_forward(rendered, rate);
    }

    /// The key `j`: plays back at the normal speed from a pause or from
    /// forward playback, and two times faster during playback back.
    pub(super) fn shuttle_back(mut self) {
        let rate = self.rate.peek().reverse();
        self.rate.set(rate);
    }

    /// The arrow keys: pauses, and moves the playhead one frame of the
    /// preview later when `forward` is true, else one frame earlier, held
    /// from zero to the end of `rendered`.
    pub(super) fn step(self, forward: bool, rendered: &RenderedState) {
        self.pause();
        let (_, end) = map_and_end(rendered);
        let at = self.rendered_at(rendered);
        self.seek_rendered(step_frame(at, forward, end), rendered);
    }

    /// The key `a`: puts the playhead at the start of `rendered`. The rate
    /// stays.
    pub(super) fn to_start(self, rendered: &RenderedState) {
        self.seek_rendered(Seconds::ZERO, rendered);
    }

    /// The key `e`: puts the playhead at the end of `rendered`. The rate
    /// stays, so forward playback stops there.
    pub(super) fn to_end(self, rendered: &RenderedState) {
        let (_, end) = map_and_end(rendered);
        self.seek_rendered(end, rendered);
    }

    /// Puts the playhead at `at`, a time of `rendered`.
    pub(super) fn seek_rendered(mut self, at: Seconds, rendered: &RenderedState) {
        let (map, _) = map_and_end(rendered);
        self.playhead.set(Playhead::at_rendered(at, map));
    }

    /// Pauses during playback. Else plays forward at the normal speed from
    /// the playhead, or from the start when the playhead is at the end.
    pub(super) fn toggle(mut self, rendered: &RenderedState) {
        if self.rate.peek().is_playing() {
            self.rate.set(Rate::PAUSED);
        } else {
            self.play_forward(rendered, Rate::FORWARD);
        }
    }

    /// Plays forward at `rate`. A playback that starts from a pause or from
    /// playback back at the end of `rendered` starts at the start.
    fn play_forward(mut self, rendered: &RenderedState, rate: Rate) {
        let (map, end) = map_and_end(rendered);
        // A pause has the factor zero, and playback back a factor below zero.
        if self.rate.peek().factor() <= 0.0 {
            let at = self.playhead.peek().rendered_on(&map);
            let from = play_from(at, end);
            if from != at {
                self.playhead.set(Playhead::at_rendered(from, map));
            }
        }
        self.rate.set(rate);
    }
}

/// The ticker of the playback. It moves the playhead while the rate of
/// `transport` plays.
///
/// The ticker reads the rate first, so the resource subscribes to it. Each
/// change of the rate cancels the old task and starts a new one. Thus two
/// tickers never run together. The loop reads the playhead and the render
/// with `peek`. A read that subscribes would restart the resource at each
/// write of the playhead, and the ticker would never reach its next step.
/// When the playhead reaches an end, or the render fails, the ticker pauses.
fn use_ticker(rendered: ReadSignal<RenderedState>, transport: Transport) {
    let Transport {
        mut playhead,
        mut rate,
    } = transport;
    use_resource(move || async move {
        let playing = rate();
        if !playing.is_playing() {
            return;
        }
        let mut last = tokio::time::Instant::now();
        loop {
            tokio::time::sleep(FRAME_INTERVAL).await;
            // A Pause or a Stop cancels this task, but the cancel runs in a
            // later step of the scheduler. A frame that woke before the cancel
            // must not move the playhead after Stop set it to zero.
            if *rate.peek() != playing {
                return;
            }
            let now = tokio::time::Instant::now();
            let elapsed = now.saturating_duration_since(last);
            last = now;
            let Some(Ok(current)) = rendered.peek().clone() else {
                rate.set(Rate::PAUSED);
                return;
            };
            let at = playhead.peek().rendered_on(&current.time_map);
            let (next, stops) = advance(at, elapsed, playing, current.end());
            playhead.set(Playhead::at_rendered(next, current.time_map));
            if stops {
                rate.set(Rate::PAUSED);
                return;
            }
        }
    });
}

/// The preview of the open recording: the terminal at the playhead, and the
/// transport toolbar with its theme menu. The pane keeps one `Preview` engine
/// between renders. It replaces the engine when the rendered recording or the
/// theme changes. The caller holds the theme, so the render and the pane read
/// one theme, and the theme stays when a new recording opens. `loaded` is only
/// for the notice between the toolbar and the terminal.
#[component]
pub(super) fn PreviewPane(
    loaded: Signal<Option<Document>>,
    rendered: ReadSignal<RenderedState>,
    transport: Transport,
    mut theme: Signal<PreviewTheme>,
) -> Element {
    use_ticker(rendered, transport);
    let (map, end) = map_and_end(&rendered.read());
    // A read that subscribes, so each move of the playhead renders the pane.
    let at = transport.playhead.read().rendered_on(&map);
    let playing = transport.rate.read().is_playing();
    // The engine is not reactive. A write to it never starts a render.
    let engine = use_hook(|| Rc::new(RefCell::new(None::<Preview>)));
    let screen = match &*rendered.read() {
        Some(Ok(rendered)) => {
            let theme = theme();
            let mut slot = engine.borrow_mut();
            let current = slot.take().filter(|preview| {
                Arc::ptr_eq(preview.recording(), &rendered.recording) && preview.theme() == theme
            });
            let preview = slot.insert(
                current.unwrap_or_else(|| Preview::new(Arc::clone(&rendered.recording), theme)),
            );
            Some(Ok(Screen::of(preview.seek(at))))
        }
        Some(Err(error)) => {
            // The pane cannot show the old engine, so drop it and its snapshots.
            engine.borrow_mut().take();
            Some(Err(error.clone()))
        }
        None => {
            engine.borrow_mut().take();
            None
        }
    };
    // The playhead held at or below the end, as the readout shows it.
    let shown = {
        let held = if at > end { end } else { at };
        format!(
            "{} / {}",
            format_duration(held.get()),
            format_duration(end.get())
        )
    };
    rsx! {
        div { class: "preview-pane",
            match screen {
                None => rsx! {
                    div { class: "placeholder", {EMPTY_PREVIEW} }
                },
                Some(Err(error)) => rsx! {
                    div { class: "placeholder", "{PREVIEW_FAILED_PREFIX}: {error}" }
                },
                Some(Ok(screen)) => rsx! {
                    div { class: "preview-toolbar",
                        button {
                            class: "transport",
                            onclick: move |_| transport.toggle(&rendered.peek()),
                            if playing {
                                {PAUSE_LABEL}
                            } else {
                                {PLAY_LABEL}
                            }
                        }
                        button {
                            class: "transport",
                            onclick: move |_| transport.stop(&rendered.peek()),
                            {STOP_LABEL}
                        }
                        span { class: "preview-time", "{shown}" }
                        label { class: "preview-theme",
                            {THEME_LABEL}
                            select {
                                onchange: move |event| {
                                    if let Some(chosen) = PreviewTheme::from_name(&event.value()) {
                                        theme.set(chosen);
                                    }
                                },
                                for choice in PreviewTheme::ALL {
                                    option {
                                        key: "{choice.name()}",
                                        value: choice.name(),
                                        selected: choice == theme(),
                                        {choice.label()}
                                    }
                                }
                            }
                        }
                    }
                    PreviewNotice { loaded }
                    div {
                        class: "preview-screen",
                        style: "background-color:{hex(screen.background)}",
                        div {
                            class: "terminal",
                            style: "--columns:{screen.columns};--rows:{screen.rows.len()}",
                            for (index, row) in screen.rows.iter().enumerate() {
                                div { class: "terminal-row", key: "{index}",
                                    for (column, run) in row.runs.iter().enumerate() {
                                        span {
                                            key: "{column}",
                                            class: if run.wide {
                                                "cell wide"
                                            } else if run.single_cell {
                                                "cell"
                                            } else {
                                                ""
                                            },
                                            style: "{run.style.css()}",
                                            "{run.text}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}
