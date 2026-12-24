use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use export::progress::ProgressFormat;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Parser)]
#[command(name = "beta")]
#[command(about = "Beta - the superior terminal recorder. Because Betamax was always better than VHS.", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Record {
        #[arg(short, long, help = "Output file for the recording")]
        output: Option<PathBuf>,

        #[arg(short, long, help = "Command to record (default: shell)")]
        command: Option<String>,

        #[arg(long, help = "Compress the recording with gzip")]
        compress: bool,
    },
    Play {
        #[arg(help = "Recording file to play")]
        file: PathBuf,

        #[arg(short, long, default_value = "1.0", help = "Playback speed multiplier")]
        speed: f64,

        #[arg(long, help = "Start playback paused")]
        paused: bool,
    },
    Export {
        #[command(subcommand)]
        format: ExportFormat,
    },
}

#[derive(Subcommand)]
pub enum ExportFormat {
    Web {
        #[arg(help = "Recording file to export")]
        input: PathBuf,

        #[arg(short, long, help = "Output HTML file")]
        output: Option<PathBuf>,

        #[arg(
            long,
            default_value = "auto",
            help = "Theme (auto, dracula, monokai, solarized-dark, solarized-light)"
        )]
        theme: String,

        #[arg(long, help = "Embed compressed data")]
        compress: bool,
    },
    Video {
        #[arg(help = "Recording file to export")]
        input: PathBuf,

        #[arg(short, long, help = "Output video file (MP4/GIF)")]
        output: Option<PathBuf>,

        #[arg(long, default_value = "60", help = "Frame rate (FPS)")]
        fps: u32,

        #[arg(
            long,
            help = "Resolution (WIDTHxHEIGHT). A recording with an annotation above or below the terminal scales down to fit"
        )]
        resolution: Option<String>,

        #[arg(long, default_value = "auto", help = "Theme for terminal rendering")]
        theme: String,

        #[arg(long, help = "Optimize for web delivery")]
        optimize_web: bool,

        #[arg(
            long,
            help = "Font file (TTF or OTF) to render with, in place of the system fonts"
        )]
        font: Option<PathBuf>,

        #[arg(
            long,
            value_enum,
            default_value_t = ProgressFormat::Text,
            help = "Form of the report on stdout"
        )]
        progress: ProgressFormat,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recording {
    pub version: u32,
    pub width: u16,
    pub height: u16,
    pub timestamp: f64,
    pub duration: f64,
    pub command: String,
    pub title: String,
    pub env: std::collections::HashMap<String, String>,
    pub events: Vec<Event>,
    /// The chapters in time order. `beta record` writes none; the `nle` editor writes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    /// The annotations, in the order of their start. `beta record` writes none; the `nle` editor writes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<Annotation>,
}

/// A chapter of a recording: a labeled time where a part of the recording starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chapter {
    /// The time in seconds from the start of the recording.
    pub time: f64,
    /// The name of the chapter.
    pub label: String,
}

/// Text that a player shows over or beside the terminal from `start` for
/// `duration` seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Annotation {
    /// The time in seconds from the start of the recording.
    pub start: f64,
    /// How long the annotation shows, in seconds.
    pub duration: f64,
    /// The text of the annotation.
    pub text: String,
    /// Where the annotation shows.
    pub position: AnnotationPosition,
    /// How the annotation looks.
    pub style: AnnotationStyle,
    /// How the annotation appears and goes away.
    pub transition: AnnotationTransition,
}

/// Where an annotation shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnnotationPosition {
    /// Above the terminal: in a band of a web page or a video. `beta play` uses
    /// the free rows of the viewer, or else the top rows of the recording.
    Above,
    /// Below the terminal: in a band of a web page or a video. `beta play` uses
    /// the free rows of the viewer, or else the bottom rows of the recording.
    Below,
    /// Over the terminal. Row 0 is the top row, and column 0 is the left column.
    Overlay {
        /// The row of the top edge of the annotation.
        row: u16,
        /// The column of the left edge of the annotation.
        column: u16,
    },
}

/// How an annotation looks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotationStyle {
    /// The background color, a CSS `#rrggbb` string. `beta` does not check it:
    /// the browser ignores a value that is not a color. A video and `beta play`
    /// show no box for a value that is not `#rrggbb`.
    pub background: String,
    /// The text color, a CSS `#rrggbb` string. `beta` does not check it: the
    /// browser ignores a value that is not a color. For a value that is not
    /// `#rrggbb`, a video uses the text color of its theme, and `beta play` uses
    /// the default text color.
    pub foreground: String,
    /// The text size, as a multiple of the terminal text size. `beta play`
    /// ignores it.
    pub font_scale: f64,
    /// The corner radius, in units of the annotation text size (CSS `em`).
    /// `beta play` ignores it.
    pub corner_radius: f64,
}

/// How an annotation appears and goes away.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnnotationTransition {
    /// The annotation appears and goes away at once.
    Instant,
    /// The annotation fades in and out over `seconds` at each end. Each fade
    /// lasts at most half the duration of the annotation, thus each annotation
    /// reaches full opacity. This rule is the rule of the `nle` type.
    Fade {
        /// The length of each fade, in seconds.
        seconds: f64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub time: f64,
    #[serde(rename = "type")]
    pub event_type: EventType,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventType {
    #[serde(rename = "o")]
    Output,
    #[serde(rename = "i")]
    Input,
}

pub fn get_timestamp() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

impl Recording {
    /// Load a recording from a file, auto-detecting gzip compression via magic bytes.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be opened, if its metadata cannot be
    /// read, if it is empty, if seeking back to the start of the file fails, or
    /// if its contents do not parse as a recording — either as gzip-compressed
    /// JSON when the gzip magic bytes are present, or as plain JSON otherwise.
    pub fn load(path: &Path) -> Result<Self> {
        let mut file = std::fs::File::open(path)
            .with_context(|| format!("Failed to open recording file: {}", path.display()))?;

        if file.metadata()?.len() == 0 {
            anyhow::bail!("Recording file is empty");
        }

        // Check for gzip magic bytes (0x1f 0x8b) instead of relying on extension
        let mut magic = [0_u8; 2];
        let is_gzip = file.read_exact(&mut magic).is_ok() && magic == [0x1f, 0x8b];

        // Seek back to the beginning for the actual read
        file.seek(SeekFrom::Start(0))?;
        let reader = std::io::BufReader::new(file);

        if is_gzip {
            let decoder = flate2::read::GzDecoder::new(reader);
            serde_json::from_reader(decoder).context("Failed to parse compressed recording")
        } else {
            serde_json::from_reader(reader).context("Failed to parse recording")
        }
    }
}

mod annotation;
mod export;
mod player;
mod recorder;
mod screen;

#[cfg(test)]
mod test;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Record {
            output,
            command,
            compress,
        } => {
            if let Some(signal) = recorder::record(output, command, compress).await? {
                std::process::exit(stopsignals::exit_status(signal));
            }
            Ok(())
        }
        Commands::Play {
            file,
            speed,
            paused,
        } => player::play(file, speed, paused).await,
        Commands::Export { format } => export::handle_export(format).await,
    }
}
