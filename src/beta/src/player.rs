//! `beta play`: it replays a recording on the terminal of the viewer.

use std::io::{stdout, Write};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use crossterm::{
    cursor::MoveTo,
    event::{self, Event as TermEvent, KeyCode},
    execute, queue,
    style::{Attribute, SetAttribute},
    terminal::{self, Clear, ClearType},
};
use termvideo::{Event, EventType};
use tokio::time::{interval, Instant};
use tokio_stream::StreamExt;

use self::annotated::AnnotatedScreen;
use crate::Recording;

mod annotated;

/// The time between two draws: about 60 draws each second.
const DRAW_PERIOD: Duration = Duration::from_millis(16);

/// How far one press of a left or right arrow moves the playback, in seconds.
const SEEK_SECONDS: f64 = 5.0;

/// The factor of one press of an up or down arrow, and the limits of the speed
/// that the arrows give.
const SPEED_STEP: f64 = 1.5;
const MIN_SPEED: f64 = 0.1;
const MAX_SPEED: f64 = 10.0;

pub async fn play(file_path: PathBuf, speed: f64, paused: bool) -> Result<()> {
    let recording = Recording::load(&file_path)?;
    let recorded_size = (recording.width, recording.height);
    let viewer_size = || termsize::controlling_size().unwrap_or(recorded_size);

    println!("Playing recording: {}", recording.title);
    println!("Duration: {:.1}s", recording.duration);
    println!("Dimensions: {}x{}", recording.width, recording.height);
    println!("Events: {}", recording.events.len());
    println!();
    println!("Controls:");
    println!("  Space: Pause/Resume");
    println!("  \u{2190}/\u{2192}: Rewind/Fast-forward 5s");
    println!("  \u{2191}/\u{2193}: Speed up/down");
    println!("  q: Quit");
    println!();

    let mut player = Player::new(recording, speed, paused, viewer_size())?;
    if player.is_cut_off() {
        let (width, height) = recorded_size;
        println!(
            "The terminal is smaller than the recording, thus it shows only the top-left part. \
             Make the terminal at least {width}x{height} to see all of it."
        );
        println!();
    }
    println!("Press any key to start...");

    terminal::enable_raw_mode()?;
    if let Err(error) = wait_for_key() {
        let _ = terminal::disable_raw_mode();
        return Err(error.into());
    }

    // The session restores the terminal on every exit, including `?` and panics.
    let session = altscreen::Session::enter(altscreen::Options::default())?;

    // The viewer can change the size of the terminal before the first key.
    player.resize(viewer_size());
    let mut last_tick = Instant::now();
    let mut event_stream = crossterm::event::EventStream::new().fuse();
    let mut ticker = interval(DRAW_PERIOD);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let now = Instant::now();
                player.advance(now.duration_since(last_tick));
                last_tick = now;
                player.draw(&mut stdout().lock())?;
                if player.is_complete() {
                    break;
                }
            }

            Some(Ok(event)) = event_stream.next() => match event {
                TermEvent::Key(key) if player.press(key.code).is_break() => break,
                TermEvent::Resize(columns, rows) => player.resize((columns, rows)),
                _ => {}
            }
        }
    }

    // A terminal that ignores the alternate screen keeps the last colors.
    execute!(stdout(), SetAttribute(Attribute::Reset))?;
    // The session restores the terminal on drop, and the status prints after it.
    drop(session);

    if player.is_at_end() {
        println!("\nPlayback complete!");
    } else {
        println!("\nPlayback stopped at {:.1}s", player.time);
    }

    Ok(())
}

/// Waits until the viewer presses a key. Another event, for example a new size
/// of the terminal, does not end the wait.
fn wait_for_key() -> std::io::Result<()> {
    loop {
        if matches!(event::read()?, TermEvent::Key(_)) {
            return Ok(());
        }
    }
}

/// The playback of one recording: its clock, its controls, and its screen.
///
/// The clock and the controls only change the time. [`draw`](Self::draw) then
/// brings the terminal to the screen of that time, thus a pause, a seek, and a
/// change of speed need no draw of their own.
struct Player {
    recording: Recording,
    /// The time of the playback, in seconds from the start of the recording.
    time: f64,
    /// The seconds of the recording that play in one real second.
    speed: f64,
    is_paused: bool,
    /// The time of the last draw.
    drawn_time: f64,
    /// The index of the first event that no draw read.
    next_event: usize,
    /// The screen of a recording that shows a text annotation. `None` gives a
    /// recording whose raw bytes go to the terminal.
    annotated: Option<AnnotatedScreen>,
    /// The time when the last text annotation ends, or the duration of the
    /// recording when that is earlier. It is 0 for a recording with no text
    /// annotation.
    annotations_end: f64,
}

impl Player {
    /// A playback of `recording` that starts at its first event, on a terminal
    /// of `viewer` columns and rows.
    ///
    /// # Errors
    ///
    /// Returns an error when the recording shows a text annotation and is too
    /// large.
    fn new(recording: Recording, speed: f64, is_paused: bool, viewer: (u16, u16)) -> Result<Self> {
        let annotated = AnnotatedScreen::new(&recording, viewer)?;
        let annotations_end = annotated
            .as_ref()
            .map_or(0.0, AnnotatedScreen::annotations_end)
            .min(recording.duration);
        Ok(Self {
            annotated,
            annotations_end,
            recording,
            time: 0.0,
            speed,
            is_paused,
            drawn_time: 0.0,
            next_event: 0,
        })
    }

    /// Lays the playback out again for a terminal of `viewer` columns and rows.
    /// A recording with no text annotation has no layout.
    fn resize(&mut self, viewer: (u16, u16)) {
        if let Some(screen) = &mut self.annotated {
            screen.resize(viewer);
        }
    }

    /// Moves the clock by `elapsed` of real time. A pause stops the clock.
    fn advance(&mut self, elapsed: Duration) {
        if !self.is_paused {
            // `max` also turns a time that is not a number into 0.
            self.time = (self.time + elapsed.as_secs_f64() * self.speed).max(0.0);
        }
    }

    /// Does what the key `code` controls. A break ends the playback.
    fn press(&mut self, code: KeyCode) -> ControlFlow<()> {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => return ControlFlow::Break(()),
            KeyCode::Char(' ') => self.is_paused = !self.is_paused,
            KeyCode::Left => self.time = (self.time - SEEK_SECONDS).max(0.0),
            KeyCode::Right => {
                let target = (self.time + SEEK_SECONDS).min(self.recording.duration);
                // An event can come after the duration of a damaged recording.
                self.time = target.max(self.time);
            }
            KeyCode::Up => self.speed = (self.speed * SPEED_STEP).min(MAX_SPEED),
            KeyCode::Down => self.speed = (self.speed / SPEED_STEP).max(MIN_SPEED),
            _ => {}
        }
        ControlFlow::Continue(())
    }

    /// Writes to `out` the bytes that bring the terminal from the last draw to
    /// the screen of the current time.
    fn draw(&mut self, out: &mut impl Write) -> Result<()> {
        let is_back = self.time < self.drawn_time;
        self.drawn_time = self.time;
        if is_back {
            self.next_event = 0;
        }
        let outputs = outputs_until(&self.recording.events, &mut self.next_event, self.time);
        if let Some(screen) = &mut self.annotated {
            if is_back {
                screen.restart();
            }
            for data in outputs {
                screen.feed(data)?;
            }
            out.write_all(screen.paint(self.time).as_bytes())?;
        } else {
            if is_back {
                queue!(out, Clear(ClearType::All), MoveTo(0, 0))?;
            }
            for data in outputs {
                out.write_all(data.as_bytes())?;
            }
        }
        out.flush()?;
        Ok(())
    }

    /// Tells if the last draw showed the end of the recording: no event comes
    /// after it, and no text annotation shows after it.
    fn is_at_end(&self) -> bool {
        self.next_event >= self.recording.events.len() && self.drawn_time >= self.annotations_end
    }

    /// Tells if the terminal of the viewer cuts off a part of the recording. The
    /// raw bytes of a recording with no text annotation go to each terminal.
    fn is_cut_off(&self) -> bool {
        self.annotated
            .as_ref()
            .is_some_and(AnnotatedScreen::is_cut_off)
    }

    /// Tells if the playback is over. A paused playback waits at its end, thus
    /// the viewer can still move it back.
    fn is_complete(&self) -> bool {
        !self.is_paused && self.is_at_end()
    }
}

/// The data of the output events from the index `next` up to `time`. It moves
/// `next` after each event that it reads.
fn outputs_until<'a>(
    events: &'a [Event],
    next: &'a mut usize,
    time: f64,
) -> impl Iterator<Item = &'a str> {
    std::iter::from_fn(move || {
        let event = events.get(*next).filter(|event| event.time <= time)?;
        *next += 1;
        Some(event)
    })
    .filter(|event| matches!(event.event_type, EventType::Output))
    .map(|event| event.data.as_str())
}

#[cfg(test)]
mod tests;
