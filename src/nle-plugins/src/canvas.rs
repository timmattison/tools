//! The functions of the interface `canvas`, on the canvas of the video export.
//!
//! No function waits, and each one has a bound: the frame bounds the pixels of a
//! draw, the memory limit bounds the bytes, and the limits of
//! [`Canvas::draw_text`] bound a text.

use termvideo::{Area, Canvas, Color, TextStyle};
use wasmtime::component::Resource;
use wasmtime::Result;

use crate::abi::canvas::{Host, HostFrame, Rect, Rgba, TextStyle as PluginTextStyle};
use crate::sandbox::{CallState, MemoryRefused};

impl Host for CallState {}

impl HostFrame for CallState {
    fn width(&mut self, frame: Resource<Canvas>) -> Result<u32> {
        Ok(self.frame(&frame)?.width())
    }

    fn height(&mut self, frame: Resource<Canvas>) -> Result<u32> {
        Ok(self.frame(&frame)?.height())
    }

    fn read_pixels(&mut self, frame: Resource<Canvas>, area: Rect) -> Result<Vec<u8>> {
        let (area, limit) = (Area::from(area), self.memory_limit());
        let pixels = self.frame(&frame)?.read_pixels(area, limit);
        pixels.ok_or_else(|| {
            let asked = area.byte_count();
            MemoryRefused { asked }.into()
        })
    }

    fn write_pixels(
        &mut self,
        frame: Resource<Canvas>,
        area: Rect,
        pixels: Vec<u8>,
    ) -> Result<Result<(), String>> {
        let written = self.frame(&frame)?.write_pixels(area.into(), &pixels);
        Ok(written.map_err(|error| error.to_string()))
    }

    fn fill_rect(&mut self, frame: Resource<Canvas>, area: Rect, color: Rgba) -> Result<()> {
        self.frame(&frame)?.fill(area.into(), color.into());
        Ok(())
    }

    fn draw_text(
        &mut self,
        frame: Resource<Canvas>,
        x: i32,
        y: i32,
        text: String,
        style: PluginTextStyle,
    ) -> Result<Result<(), String>> {
        let drawn = self.frame(&frame)?.draw_text(x, y, &text, style.into());
        Ok(drawn.map_err(|error| error.to_string()))
    }

    fn drop(&mut self, frame: Resource<Canvas>) -> Result<()> {
        self.take_frame(frame).map(drop)
    }
}

impl From<Rect> for Area {
    fn from(area: Rect) -> Self {
        let Rect {
            x,
            y,
            width,
            height,
        } = area;
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

impl From<Rgba> for Color {
    fn from(color: Rgba) -> Self {
        Self {
            red: color.r,
            green: color.g,
            blue: color.b,
            alpha: color.a,
        }
    }
}

impl From<PluginTextStyle> for TextStyle {
    fn from(style: PluginTextStyle) -> Self {
        Self {
            size: style.size,
            color: style.color.into(),
            bold: style.bold,
        }
    }
}
