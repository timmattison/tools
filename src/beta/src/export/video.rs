use super::annotations::AnnotationLayer;
use super::layout::{pixel_coord, FrameLayout, PixelBox};
use super::progress::ProgressFormat;
use super::tmux::{
    adjust_coordinates_for_tmux, debug_status_bar, detect_tmux_layout, is_status_bar_row,
    is_valid_cursor_position, protect_status_bar_area,
};
use crate::{Chapter, EventType, Recording};
use ab_glyph::{Font, FontVec};
use anyhow::{Context, Result};
use image::{ImageBuffer, Rgb, RgbImage};
use imageproc::drawing::{draw_filled_rect_mut, draw_text_mut};
use imageproc::rect::Rect;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use termstate::{CursorShape, TerminalState, TerminalTheme};

/// How long a blinking cursor is on, and then how long it is off, in seconds.
/// It is the time of xterm.js, which the web export uses. No escape sequence
/// sets it.
const BLINK_PHASE: f64 = 0.5;

// Helper functions for color analysis
fn color_similarity(color1: (u8, u8, u8), color2: (u8, u8, u8)) -> u32 {
    // Calculate Manhattan distance between colors
    let dr = (color1.0 as i32 - color2.0 as i32).unsigned_abs();
    let dg = (color1.1 as i32 - color2.1 as i32).unsigned_abs();
    let db = (color1.2 as i32 - color2.2 as i32).unsigned_abs();
    dr + dg + db
}

fn is_light_color(color: (u8, u8, u8)) -> bool {
    let luminance = 0.299 * color.0 as f32 + 0.587 * color.1 as f32 + 0.114 * color.2 as f32;
    luminance > 127.0
}

pub(super) struct FontManager {
    fonts: Vec<FontVec>,
    glyph_cache: HashMap<char, usize>, // Character -> font index
}

impl FontManager {
    /// Loads the fonts for the frames. With `Some(path)`, it loads only that
    /// file and no system font. With `None`, it loads the system fonts.
    pub(super) fn new(font: Option<&Path>) -> Result<Self> {
        let mut fonts = Vec::new();

        if let Some(path) = font {
            let font_data = std::fs::read(path)
                .with_context(|| format!("Failed to load font {}", path.display()))?;
            fonts.push(FontVec::try_from_vec(font_data).map_err(|_| {
                anyhow::anyhow!(
                    "Failed to load font {}: not a TTF or OTF file",
                    path.display()
                )
            })?);
        } else {
            let font_paths = get_font_paths();

            for font_path in &font_paths {
                if let Ok(font) = load_font_from_path(font_path) {
                    fonts.push(font);
                    if fonts.len() >= 5 {
                        break;
                    }
                }
            }
        }

        if fonts.is_empty() {
            return Err(anyhow::anyhow!("No fonts could be loaded"));
        }

        Ok(FontManager {
            fonts,
            glyph_cache: HashMap::new(),
        })
    }

    pub(super) fn get_best_font_for_char(&mut self, ch: char) -> &FontVec {
        // Check cache first
        if let Some(&font_index) = self.glyph_cache.get(&ch) {
            return &self.fonts[font_index];
        }

        // Find font that contains this character
        for (i, font) in self.fonts.iter().enumerate() {
            if font.glyph_id(ch).0 != 0 {
                self.glyph_cache.insert(ch, i);
                return &self.fonts[i];
            }
        }

        // Fallback to first font
        &self.fonts[0]
    }
}

fn get_font_paths() -> Vec<&'static str> {
    vec![
        // User's preferred font - JetBrains Mono Nerd Font Medium
        "~/Library/Fonts/JetBrainsMonoNerdFontMono-Medium.ttf",
        "~/Library/Fonts/JetBrains Mono Nerd Font Mono Medium.ttf", // Space variant
        "/Library/Fonts/JetBrainsMonoNerdFontMono-Medium.ttf",
        "/Library/Fonts/JetBrains Mono Nerd Font Mono Medium.ttf",
        // User's fallback - Monaco
        "/System/Library/Fonts/Monaco.ttf",
        // Unicode-rich fonts for better coverage
        "/System/Library/Fonts/Apple Braille Outline 6 Dot.ttf", // macOS Braille
        "/System/Library/Fonts/Apple Braille Outline 8 Dot.ttf", // macOS Braille
        "/System/Library/Fonts/Apple Braille Pinpoint 6 Dot.ttf", // macOS Braille
        "/System/Library/Fonts/Apple Braille Pinpoint 8 Dot.ttf", // macOS Braille
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",   // Linux - good Unicode
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",               // Linux (alternative)
        "/usr/share/fonts/truetype/unifont/unifont.ttf",         // Linux - comprehensive Unicode
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf", // Linux
        // Other JetBrains Mono Nerd Font variants - macOS user fonts
        "~/Library/Fonts/JetBrainsMono Nerd Font Mono.ttf",
        "~/Library/Fonts/JetBrainsMonoNL Nerd Font Mono.ttf", // No Ligatures
        "~/Library/Fonts/JetBrains Mono Nerd Font Regular.ttf",
        // JetBrains Mono Nerd Font - macOS system fonts
        "/Library/Fonts/JetBrainsMono Nerd Font Mono.ttf",
        "/Library/Fonts/JetBrainsMonoNL Nerd Font Mono.ttf",
        // JetBrains Mono Nerd Font - Linux user fonts
        "~/.local/share/fonts/JetBrainsMonoNerdFont-Medium.ttf",
        "~/.local/share/fonts/JetBrainsMonoNerdFont-Regular.ttf",
        "~/.local/share/fonts/JetBrainsMonoNLNerdFont-Regular.ttf",
        // JetBrains Mono Nerd Font - Linux system fonts
        "/usr/share/fonts/truetype/nerd-fonts/JetBrainsMonoNerdFont-Medium.ttf",
        "/usr/share/fonts/truetype/nerd-fonts/JetBrainsMonoNerdFont-Regular.ttf",
        "/usr/local/share/fonts/JetBrainsMonoNerdFont-Regular.ttf",
        // Regular JetBrains Mono (fallback)
        "~/Library/Fonts/JetBrains Mono Regular.ttf",
        "/Library/Fonts/JetBrains Mono Regular.ttf",
        "~/.local/share/fonts/JetBrains Mono Regular.ttf",
        // System default monospace fonts
        "/System/Library/Fonts/Menlo.ttf",   // macOS
        "/System/Library/Fonts/Courier.ttf", // macOS fallback
    ]
}

fn load_font_from_path(font_path: &str) -> Result<FontVec> {
    let expanded_path = if font_path.starts_with("~/") {
        if let Some(home_dir) = std::env::var_os("HOME") {
            let home_str = home_dir.to_string_lossy();
            font_path.replacen("~", &home_str, 1)
        } else {
            return Err(anyhow::anyhow!("HOME not set"));
        }
    } else {
        font_path.to_string()
    };

    let font_data = std::fs::read(&expanded_path)?;
    FontVec::try_from_vec(font_data).map_err(|_| anyhow::anyhow!("Failed to parse font"))
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one option of the command line, and a settings struct would only move the list"
)]
pub async fn export_video(
    input: PathBuf,
    output: Option<PathBuf>,
    fps: u32,
    resolution: Option<String>,
    theme: String,
    optimize_web: bool,
    font: Option<PathBuf>,
    progress: ProgressFormat,
) -> Result<()> {
    let recording = Recording::load(&input)?;

    let output_path = output.unwrap_or_else(|| {
        let mut path = input.clone();
        path.set_extension("mp4");
        path
    });

    let resolution = resolution.as_deref().map(parse_resolution).transpose()?;
    let annotations =
        AnnotationLayer::new(&recording.annotations, recording.width, recording.height);
    let layout = FrameLayout::new(
        recording.width,
        recording.height,
        annotations.bands(),
        resolution,
    );
    // With a resolution, the user sets the size of the frame.
    if resolution.is_none() {
        annotations.check_frame_height(&layout)?;
    }
    let (width, height) = layout.size();
    let terminal_theme = TerminalTheme::from_name(&theme);

    let chapters = if is_gif(&output_path) {
        if !recording.chapters.is_empty() {
            progress.message(&format!(
                "GIF has no chapters: the {} chapter(s) are not in the GIF.",
                recording.chapters.len()
            ));
        }
        None
    } else {
        chapter_metadata(&recording.chapters, recording.duration)
    };
    // The file must stay alive until FFmpeg exits.
    let chapters_file = match &chapters {
        Some(ChapterMetadata { text, .. }) => {
            let mut file = tempfile::Builder::new()
                .prefix("beta-chapters-")
                .suffix(".txt")
                .tempfile()
                .context("Failed to create the chapters file")?;
            file.write_all(text.as_bytes())
                .context("Failed to write the chapters file")?;
            file.flush().context("Failed to write the chapters file")?;
            Some(file)
        }
        None => None,
    };

    progress.message("Generating and encoding video...");
    progress.message(&format!("Resolution: {width}x{height}"));
    progress.message(&format!("FPS: {fps}"));
    progress.message(&format!("Theme: {theme}"));
    if !is_gif(&output_path) {
        let kept = chapters.as_ref().map_or(0, |metadata| metadata.count);
        for line in chapter_report(recording.chapters.len(), kept) {
            progress.message(&line);
        }
    }

    let total_frames = generate_and_encode_video(
        &recording,
        &output_path,
        &layout,
        annotations,
        fps,
        terminal_theme,
        optimize_web,
        font.as_deref(),
        chapters_file.as_ref().map(|file| file.path()),
        progress,
    )?;

    progress.message(&format!("Video export saved to: {}", output_path.display()));
    progress.message(&format!("Duration: {:.1}s", recording.duration));
    progress.message(&format!("Frames: {total_frames}"));

    Ok(())
}

/// Reads the value of `--resolution`, in the form `WIDTHxHEIGHT`.
fn parse_resolution(resolution: &str) -> Result<(u32, u32)> {
    let parts: Vec<&str> = resolution.split('x').collect();
    let &[width, height] = parts.as_slice() else {
        anyhow::bail!("Invalid resolution format. Use WIDTHxHEIGHT (e.g., 1920x1080)");
    };
    Ok((
        width
            .parse::<u32>()
            .context("Invalid width in resolution")?,
        height
            .parse::<u32>()
            .context("Invalid height in resolution")?,
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate export setting, and a settings struct would only move the list"
)]
fn generate_and_encode_video(
    recording: &Recording,
    output_path: &Path,
    layout: &FrameLayout,
    mut annotations: AnnotationLayer,
    fps: u32,
    theme: TerminalTheme,
    optimize_web: bool,
    font: Option<&Path>,
    chapters_file: Option<&Path>,
    progress: ProgressFormat,
) -> Result<usize> {
    let (width, height) = layout.size();
    let frame_duration = 1.0 / f64::from(fps);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the saturating float cast is the clamp we want: a negative or NaN duration yields no frames, and a recording long enough to exceed usize would exhaust the disk long before the cast mattered"
    )]
    let total_frames = (recording.duration * f64::from(fps)).ceil() as usize;

    // Load the fonts before FFmpeg starts: a font error then leaves no FFmpeg
    // child, and `-y` does not truncate the file at the output path.
    let mut font_manager = FontManager::new(font)?;
    progress.message(&format!(
        "Loaded {} fonts for better Unicode coverage",
        font_manager.fonts.len()
    ));

    let mut ffmpeg_process =
        spawn_ffmpeg(output_path, width, height, fps, optimize_web, chapters_file)?;
    let mut stdin = ffmpeg_process
        .stdin
        .take()
        .context("Failed to get FFmpeg stdin")?;

    let text_color = theme.foreground;
    let mut terminal_state =
        TerminalState::new(recording.width as usize, recording.height as usize, theme);

    let mut event_index = 0;
    let mut last_output = 0.0;

    // Generate and stream frames one at a time
    for frame_num in 0..total_frames {
        let current_time = frame_num as f64 * frame_duration;

        // Process events up to current time
        while event_index < recording.events.len()
            && recording.events[event_index].time <= current_time
        {
            let event = &recording.events[event_index];
            if matches!(event.event_type, EventType::Output) {
                terminal_state
                    .process_output(&event.data)
                    .context("Failed to process terminal output")?;
                last_output = event.time;
            }
            event_index += 1;
        }

        // Protect status bar from overlap before rendering
        protect_status_bar_area(&mut terminal_state);

        // Debug status bar content (only for first frame)
        if frame_num == 0 && std::env::var("BETA_DEBUG").is_ok() {
            debug_status_bar(&terminal_state);
        }

        // Render frame
        let with_cursor = shows_cursor(&terminal_state, current_time - last_output);
        let mut frame =
            render_terminal_to_image(&terminal_state, layout, &mut font_manager, with_cursor)?;
        annotations.draw(
            &mut frame,
            current_time,
            layout,
            &mut font_manager,
            text_color,
        );

        // Write frame data directly to FFmpeg
        stdin
            .write_all(frame.as_raw())
            .context("Failed to write frame data to FFmpeg")?;

        progress.frame(frame_num + 1, total_frames);

        // Frame is dropped here, freeing memory immediately
    }

    // Close stdin to signal end of input
    drop(stdin);

    // Wait for FFmpeg to complete
    let output = ffmpeg_process
        .wait_with_output()
        .context("Failed to wait for FFmpeg")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("FFmpeg failed: {}", stderr);
    }

    Ok(total_frames)
}

/// Fills `area` with one color. The part outside the image is not drawn, and
/// an empty area draws nothing.
fn fill_box(image: &mut RgbImage, area: PixelBox, (red, green, blue): (u8, u8, u8)) {
    let (width, height) = area.size();
    // `of_size` panics on a side of 0, which a very small resolution can give.
    if width == 0 || height == 0 {
        return;
    }
    let rect = Rect::at(pixel_coord(area.left), pixel_coord(area.top)).of_size(width, height);
    draw_filled_rect_mut(image, rect, Rgb([red, green, blue]));
}

/// Tells if a frame shows the cursor, `since_output` seconds after the last
/// output event. Each output event starts the blink again, thus the cursor
/// stays on while a program writes, as in a terminal.
fn shows_cursor(terminal_state: &TerminalState, since_output: f64) -> bool {
    let is_on = since_output.rem_euclid(2.0 * BLINK_PHASE) < BLINK_PHASE;
    terminal_state.is_cursor_visible() && (is_on || !terminal_state.cursor_look().blink)
}

/// Draws one frame: the cells of `terminal_state`, and its cursor when
/// `with_cursor` is true.
fn render_terminal_to_image(
    terminal_state: &TerminalState,
    layout: &FrameLayout,
    font_manager: &mut FontManager,
    with_cursor: bool,
) -> Result<RgbImage> {
    let (width, height) = layout.size();
    let mut image = ImageBuffer::new(width, height);
    let theme = terminal_state.get_theme();

    // Fill background
    let bg_color = Rgb([theme.background.0, theme.background.1, theme.background.2]);
    for pixel in image.pixels_mut() {
        *pixel = bg_color;
    }

    let text_size = layout.text_size();
    let grid = terminal_state.get_grid();

    // Pass 1: Render all cell backgrounds first (including status bar)
    for (y, row) in grid.iter().enumerate() {
        for (x, cell) in row.iter().enumerate() {
            // Get resolved colors from terminal state (handles dynamic palette, overrides, etc.)
            let (_, bg_color) = terminal_state.resolve_cell_colors(cell);
            fill_box(&mut image, layout.cell(x, y), bg_color);
        }
    }

    // Pass 2: Render all text on top of backgrounds (including status bar)
    for (y, row) in grid.iter().enumerate() {
        for (x, cell) in row.iter().enumerate() {
            // Draw the character if it's not empty
            if cell.ch != ' ' && cell.ch != '\x00' {
                // Get resolved colors from terminal state (handles dynamic palette, overrides, etc.)
                let (mut fg_color, bg_color) = terminal_state.resolve_cell_colors(cell);

                // Special handling for status bar rows to ensure text visibility
                if is_status_bar_row(terminal_state, y) {
                    // Force visible text color if fg and bg are too similar
                    if fg_color == bg_color || color_similarity(fg_color, bg_color) < 100 {
                        fg_color = if is_light_color(bg_color) {
                            (0, 0, 0) // Black text on light background
                        } else {
                            (255, 255, 255) // White text on dark background
                        };
                    }
                }

                let text = cell.ch.to_string();
                // Get the best font for this character
                let font = font_manager.get_best_font_for_char(cell.ch);

                // The text line starts at the top of the cell. `draw_text_mut`
                // adds the font ascent itself, so this code must not add it.
                let cell_box = layout.cell(x, y);

                draw_text_mut(
                    &mut image,
                    Rgb([fg_color.0, fg_color.1, fg_color.2]),
                    pixel_coord(cell_box.left),
                    pixel_coord(cell_box.top),
                    text_size,
                    font,
                    &text,
                );

                // Add underline if needed
                if cell.underline {
                    fill_box(&mut image, layout.underline(x, y), fg_color);
                }
            }
        }
    }

    // Pass 3: Render the cursor
    if with_cursor {
        draw_cursor(&mut image, terminal_state, layout, font_manager);
    }

    Ok(image)
}

/// Draws the cursor of `terminal_state` onto `image`, with the shape and the
/// color that the terminal gives it. A cursor with no color of its own has the
/// text color of its cell.
///
/// A block covers the character of its cell, thus the character shows in the
/// background color of the cell. The line of an underline or of a bar goes over
/// the character, which keeps its color.
fn draw_cursor(
    image: &mut RgbImage,
    terminal_state: &TerminalState,
    layout: &FrameLayout,
    font_manager: &mut FontManager,
) {
    let tmux_layout = detect_tmux_layout(terminal_state);
    if !is_valid_cursor_position(terminal_state, tmux_layout.as_ref()) {
        return;
    }
    let (cursor_x, cursor_y) = terminal_state.get_cursor_position();
    let (column, row) = adjust_coordinates_for_tmux(cursor_x, cursor_y, tmux_layout.as_ref());
    let Some(cell) = terminal_state
        .get_grid()
        .get(row)
        .and_then(|cells| cells.get(column))
    else {
        return;
    };

    let look = terminal_state.cursor_look();
    let (fg_color, bg_color) = terminal_state.resolve_cell_colors(cell);
    let cursor_box = layout.cursor(column, row, look.shape);
    fill_box(image, cursor_box, look.color.unwrap_or(fg_color));

    if look.shape == CursorShape::Block && cell.ch != ' ' && cell.ch != '\x00' {
        draw_text_mut(
            image,
            Rgb([bg_color.0, bg_color.1, bg_color.2]),
            pixel_coord(cursor_box.left),
            pixel_coord(cursor_box.top),
            layout.text_size(),
            font_manager.get_best_font_for_char(cell.ch),
            &cell.ch.to_string(),
        );
    }
}

/// Tells whether the output path names a GIF (case-insensitive `gif` extension).
fn is_gif(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_lowercase() == "gif")
        .unwrap_or(false)
}

/// The FFmpeg metadata text of the chapters of a recording, and the number of
/// chapters that it holds.
#[derive(Debug, PartialEq)]
struct ChapterMetadata {
    /// The text of the FFMETADATA file.
    text: String,
    /// The number of `[CHAPTER]` blocks in `text`.
    count: usize,
}

/// Builds the FFmpeg metadata text that holds the chapters of a recording.
///
/// Returns `None` when no chapter is usable.
///
/// Keeps the chapters whose time is finite and within `0..=duration`, in time order.
/// Times are whole milliseconds. A chapter ends where the next one starts, and the last
/// one ends at `duration`. A chapter that would end at or before its start is dropped.
fn chapter_metadata(chapters: &[Chapter], duration: f64) -> Option<ChapterMetadata> {
    let mut usable: Vec<&Chapter> = chapters
        .iter()
        .filter(|c| c.time.is_finite() && c.time >= 0.0 && c.time <= duration)
        .collect();
    usable.sort_by(|a, b| a.time.total_cmp(&b.time));
    let kept: Vec<(u64, &str)> = usable
        .iter()
        .map(|c| (to_millis(c.time), c.label.as_str()))
        .collect();
    let duration_ms = to_millis(duration);

    let mut text = String::new();
    let mut count = 0;
    for (index, &(start, label)) in kept.iter().enumerate() {
        let end = kept.get(index + 1).map_or(duration_ms, |&(next, _)| next);
        if end <= start {
            continue;
        }
        if text.is_empty() {
            text.push_str(";FFMETADATA1\n");
        }
        text.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle={}\n",
            escape_metadata(label)
        ));
        count += 1;
    }
    (count > 0).then_some(ChapterMetadata { text, count })
}

/// Why an MP4 export drops a chapter: the rules of `chapter_metadata`.
const DROPPED_CHAPTER_RULE: &str = "a chapter must start at 0 s or later, and at least 1 ms before the next chapter and before the end";

/// The lines that an MP4 export prints about the chapters of a recording that
/// has `total` chapters, of which the MP4 holds `kept`.
///
/// A recording with no chapter gives no line. Else the first line gives the
/// count in the MP4, and a second line says how many chapters the export
/// dropped, when it dropped any.
fn chapter_report(total: usize, kept: usize) -> Vec<String> {
    if total == 0 {
        return Vec::new();
    }
    let mut lines = vec![format!("Chapters: {kept}")];
    let dropped = total.saturating_sub(kept);
    if dropped > 0 {
        lines.push(format!(
            "{dropped} of {total} chapter(s) are not in the MP4: {DROPPED_CHAPTER_RULE}."
        ));
    }
    lines
}

/// Converts a finite, non-negative number of seconds to whole milliseconds.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is finite and not below zero here, and the saturating cast clamps a huge one"
)]
fn to_millis(seconds: f64) -> u64 {
    (seconds * 1000.0).round() as u64
}

/// Escapes a text for the FFmpeg metadata format.
///
/// A backslash goes before `=`, `;`, `#`, `\`, a newline, and a carriage
/// return. FFmpeg ends a line at each of the two, but it reads the character
/// after a backslash as text.
fn escape_metadata(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '=' | ';' | '#' | '\\' | '\n' | '\r') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

/// Builds the FFmpeg arguments for one export.
///
/// `chapters_file` names an FFMETADATA file; it is used only when the output is not a GIF.
fn ffmpeg_args(
    output_path: &Path,
    width: u32,
    height: u32,
    fps: u32,
    optimize_web: bool,
    chapters_file: Option<&Path>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let mut push = |value: &str| args.push(OsString::from(value));

    // Input format specification for raw RGB data
    push("-y");
    push("-f");
    push("rawvideo");
    push("-pix_fmt");
    push("rgb24");
    push("-s");
    push(&format!("{}x{}", width, height));
    push("-framerate");
    push(&fps.to_string());
    push("-i");
    push("pipe:0");
    let chapters_file = chapters_file.filter(|_| !is_gif(output_path));
    if let Some(file) = chapters_file {
        args.push(OsString::from("-f"));
        args.push(OsString::from("ffmetadata"));
        args.push(OsString::from("-i"));
        args.push(file.as_os_str().to_os_string());
    }
    let mut push = |value: &str| args.push(OsString::from(value));
    push("-r");
    push(&fps.to_string());
    push("-sws_flags");
    push("neighbor"); // Use nearest-neighbor scaling for crisp pixels

    if is_gif(output_path) {
        push("-vf");
        push("fps=15,scale=-1:-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=256:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle");
    } else {
        push("-c:v");
        push("libx265");
        push("-pix_fmt");
        push("yuv444p"); // Full color resolution without chroma subsampling

        if optimize_web {
            // Use lossy H.265 with good quality for web
            push("-crf");
            push("18"); // Lower CRF for better quality with H.265
            push("-preset");
            push("medium");
            push("-movflags");
            push("faststart");
        } else {
            // Use lossless H.265 by default
            push("-x265-params");
            push("lossless=1");
        }

        // Add hvc1 tag for better Apple device compatibility
        push("-tag:v");
        push("hvc1");
    }

    if chapters_file.is_some() {
        for value in ["-map", "0:v", "-map_chapters", "1"] {
            args.push(OsString::from(value));
        }
    }
    args.push(output_path.as_os_str().to_os_string());
    args
}

fn spawn_ffmpeg(
    output_path: &Path,
    width: u32,
    height: u32,
    fps: u32,
    optimize_web: bool,
    chapters_file: Option<&Path>,
) -> Result<std::process::Child> {
    let mut cmd = childenv::command("ffmpeg");
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .args(ffmpeg_args(
            output_path,
            width,
            height,
            fps,
            optimize_web,
            chapters_file,
        ));

    // Spawn and return the FFmpeg process
    cmd.spawn().context("Failed to spawn FFmpeg")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(time: f64, label: &str) -> Chapter {
        Chapter {
            time,
            label: label.to_string(),
        }
    }

    fn strings(args: Vec<OsString>) -> Vec<String> {
        args.into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    const GIF_FILTER: &str = "fps=15,scale=-1:-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=256:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle";

    #[test]
    fn two_chapters_give_the_metadata_text() {
        let text = chapter_metadata(&[chapter(2.5, "Setup"), chapter(5.0, "Build")], 10.0);
        assert_eq!(
            text.as_ref().map(|metadata| metadata.text.as_str()),
            Some(
                ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=2500\nEND=5000\ntitle=Setup\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=5000\nEND=10000\ntitle=Build\n"
            )
        );
    }

    #[test]
    fn the_count_is_the_number_of_chapters() {
        let two = chapter_metadata(&[chapter(2.5, "Setup"), chapter(5.0, "Build")], 10.0);
        assert_eq!(two.map(|metadata| metadata.count), Some(2));

        // A label can hold the text of a block header, also after a newline.
        let one = chapter_metadata(&[chapter(1.0, "[CHAPTER]\n[CHAPTER] x")], 10.0);
        assert_eq!(one.map(|metadata| metadata.count), Some(1));
    }

    /// The lines of an FFMETADATA text, as FFmpeg reads them.
    ///
    /// A line ends at a `\n` or at a `\r`. A backslash makes the next character
    /// part of the line, also a `\n` or a `\r`. Each line keeps its backslashes.
    fn ffmetadata_lines(text: &str) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        let mut chars = text.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    line.push(ch);
                    if let Some(next) = chars.next() {
                        line.push(next);
                    }
                }
                '\n' | '\r' => lines.push(std::mem::take(&mut line)),
                _ => line.push(ch),
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }

    #[test]
    fn a_line_break_in_a_label_cannot_start_a_chapter_block() {
        for label in ["a\r[CHAPTER]", "b\n[CHAPTER]", "c\r\n[CHAPTER]"] {
            let metadata = chapter_metadata(&[chapter(1.0, label)], 10.0).expect("one chapter");
            let lines = ffmetadata_lines(&metadata.text);
            let blocks = lines
                .iter()
                .filter(|line| line.starts_with("[CHAPTER]"))
                .count();
            assert_eq!(blocks, 1, "label {label:?} gives the lines {lines:?}");
        }
    }

    #[test]
    fn no_chapter_gives_none() {
        assert_eq!(chapter_metadata(&[], 10.0), None);
    }

    #[test]
    fn unusable_times_give_none() {
        let chapters = [
            chapter(f64::NAN, "nan"),
            chapter(f64::INFINITY, "inf"),
            chapter(f64::NEG_INFINITY, "neg inf"),
            chapter(-1.0, "negative"),
            chapter(10.5, "late"),
        ];
        assert_eq!(chapter_metadata(&chapters, 10.0), None);
    }

    #[test]
    fn chapters_out_of_order_come_out_in_time_order() {
        let text = chapter_metadata(&[chapter(5.0, "B"), chapter(1.0, "A")], 10.0);
        assert_eq!(
            text.as_ref().map(|metadata| metadata.text.as_str()),
            Some(
                ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=5000\ntitle=A\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=5000\nEND=10000\ntitle=B\n"
            )
        );
    }

    #[test]
    fn two_chapters_at_one_millisecond_keep_the_later_one() {
        let text = chapter_metadata(&[chapter(3.0, "first"), chapter(3.0004, "second")], 10.0);
        assert_eq!(
            text.as_ref().map(|metadata| metadata.text.as_str()),
            Some(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=3000\nEND=10000\ntitle=second\n")
        );
    }

    #[test]
    fn a_chapter_at_the_duration_is_dropped() {
        let text = chapter_metadata(&[chapter(1.0, "A"), chapter(10.0, "end")], 10.0);
        assert_eq!(
            text.as_ref().map(|metadata| metadata.text.as_str()),
            Some(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=10000\ntitle=A\n")
        );
    }

    #[test]
    fn the_report_of_a_recording_with_no_chapter_is_empty() {
        assert!(chapter_report(0, 0).is_empty());
    }

    #[test]
    fn the_report_gives_the_count_when_the_export_keeps_each_chapter() {
        assert_eq!(chapter_report(2, 2), list(&["Chapters: 2"]));
    }

    #[test]
    fn the_report_says_how_many_chapters_the_export_drops() {
        assert_eq!(
            chapter_report(3, 1),
            list(&[
                "Chapters: 1",
                "2 of 3 chapter(s) are not in the MP4: a chapter must start at 0 s or later, and at least 1 ms before the next chapter and before the end.",
            ])
        );
    }

    #[test]
    fn the_report_says_so_when_the_export_drops_each_chapter() {
        assert_eq!(
            chapter_report(2, 0),
            list(&[
                "Chapters: 0",
                "2 of 2 chapter(s) are not in the MP4: a chapter must start at 0 s or later, and at least 1 ms before the next chapter and before the end.",
            ])
        );
    }

    #[test]
    fn the_escape_puts_a_backslash_before_each_special_character() {
        assert_eq!(
            escape_metadata("a=b;c#d\\e\nf\rg"),
            "a\\=b\\;c\\#d\\\\e\\\nf\\\rg"
        );
    }

    #[test]
    fn the_escape_keeps_multi_byte_text() {
        assert_eq!(escape_metadata("日本語テスト"), "日本語テスト");
        assert_eq!(escape_metadata("café 🎉"), "café 🎉");
    }

    #[test]
    fn args_without_a_chapter_file_for_lossless_mp4() {
        let args = ffmpeg_args(Path::new("out.mp4"), 640, 480, 30, false, None);
        assert_eq!(
            strings(args),
            list(&[
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                "640x480",
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-r",
                "30",
                "-sws_flags",
                "neighbor",
                "-c:v",
                "libx265",
                "-pix_fmt",
                "yuv444p",
                "-x265-params",
                "lossless=1",
                "-tag:v",
                "hvc1",
                "out.mp4",
            ])
        );
    }

    #[test]
    fn args_without_a_chapter_file_for_web_mp4() {
        let args = ffmpeg_args(Path::new("out.mp4"), 640, 480, 30, true, None);
        assert_eq!(
            strings(args),
            list(&[
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                "640x480",
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-r",
                "30",
                "-sws_flags",
                "neighbor",
                "-c:v",
                "libx265",
                "-pix_fmt",
                "yuv444p",
                "-crf",
                "18",
                "-preset",
                "medium",
                "-movflags",
                "faststart",
                "-tag:v",
                "hvc1",
                "out.mp4",
            ])
        );
    }

    #[test]
    fn args_without_a_chapter_file_for_gif() {
        let args = ffmpeg_args(Path::new("out.gif"), 640, 480, 30, false, None);
        assert_eq!(
            strings(args),
            list(&[
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                "640x480",
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-r",
                "30",
                "-sws_flags",
                "neighbor",
                "-vf",
                GIF_FILTER,
                "out.gif",
            ])
        );
    }

    #[test]
    fn args_for_mp4_with_a_chapter_file_read_it_as_second_input() {
        let args = strings(ffmpeg_args(
            Path::new("out.mp4"),
            640,
            480,
            30,
            false,
            Some(Path::new("/tmp/ch.txt")),
        ));
        let pipe = args.iter().position(|a| a == "pipe:0").unwrap();
        assert_eq!(
            args[pipe + 1..pipe + 5],
            list(&["-f", "ffmetadata", "-i", "/tmp/ch.txt"])
        );
        let n = args.len();
        assert_eq!(
            args[n - 5..],
            list(&["-map", "0:v", "-map_chapters", "1", "out.mp4"])
        );
    }

    #[test]
    fn args_for_gif_ignore_the_chapter_file() {
        let with = ffmpeg_args(
            Path::new("out.gif"),
            640,
            480,
            30,
            false,
            Some(Path::new("/tmp/ch.txt")),
        );
        let without = ffmpeg_args(Path::new("out.gif"), 640, 480, 30, false, None);
        assert_eq!(with, without);
    }

    #[test]
    fn is_gif_matches_the_extension_without_case() {
        assert!(is_gif(Path::new("x.gif")));
        assert!(is_gif(Path::new("x.GIF")));
        assert!(!is_gif(Path::new("x.mp4")));
        assert!(!is_gif(Path::new("x")));
    }
}
