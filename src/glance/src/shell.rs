//! The AppKit shell: one status item in the menu bar that shows the two
//! charts.
//!
//! The shell is thin. Each rule of layout, color, text, arithmetic,
//! connection, and update lives in a module that has no AppKit. This module
//! only gets the samples on a timer, gives the values to those modules, and
//! hands the answers to AppKit.
//!
//! One repeating timer on the main run loop does all of the work, and the
//! system merges its wakeups with the wakeups of other programs. In local mode,
//! each tick reads the kernel, and the shell starts no thread, no child
//! process, and no async runtime. In remote mode, each tick reads the events of
//! one `ssh` child and its two reader threads. A [`LiveHost`] holds the source of
//! each mode.

use std::cell::RefCell;
use std::process::ExitCode;
use std::time::Instant;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, Sel};
use objc2::{
    define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSApplicationActivationPolicy, NSApplicationDidChangeScreenParametersNotification,
    NSApplicationWillTerminateNotification, NSBitmapFormat, NSBitmapImageRep, NSColor,
    NSColorSpace, NSDeviceRGBColorSpace, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSGraphicsContext, NSImage, NSLineBreakMode, NSMenu,
    NSMenuItem, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSScreen, NSStatusBar,
    NSStatusItem, NSStringDrawing, NSTextAlignment, NSVariableStatusItemLength,
};
use objc2_foundation::{
    ns_string, NSArray, NSDictionary, NSDistributedNotificationCenter, NSNotification,
    NSNotificationCenter, NSNotificationName, NSObject, NSPoint, NSRect, NSRunLoop,
    NSRunLoopCommonModes, NSSize, NSString, NSTimer,
};

use crate::chart::{
    render, Alignment, Appearance, Coverage, Geometry, Glyphs, Pixmap, Rgba, TextArea,
};
use crate::connection::Remote;
use crate::interval::Interval;
use crate::live::LiveHost;
use crate::load::Load;
use crate::reader::Reader;
use crate::text::{menu_titles, Origin, MENU_LINES, QUIT_TITLE};
use crate::view::View;

/// The exit status of a start off the main thread.
const EXIT_NOT_MAIN_THREAD: u8 = 1;

/// The text that `glance` prints when it starts off the main thread.
const NOT_MAIN_THREAD: &str = "glance: the status item must start on the main thread";

/// The share of the interval that the timer may drift. The slack lets macOS
/// merge the wakeups of the timer with other wakeups.
const TIMER_TOLERANCE: f64 = 0.1;

/// Starts a repeating timer on a run loop in the common modes.
///
/// The function makes the timer, adds it to the run loop, gives it its share
/// of tolerance, and returns it. The run loop keeps the timer, and the timer
/// keeps its target alive.
///
/// An open menu runs the main run loop in the event tracking mode, which
/// AppKit lists among the common modes. A timer in the default mode only
/// would stop while the menu is open.
///
/// # Safety
///
/// The `target` must answer `selector` with one `NSTimer` argument.
unsafe fn start_repeating_timer(
    run_loop: &NSRunLoop,
    seconds: f64,
    target: &AnyObject,
    selector: Sel,
) -> Retained<NSTimer> {
    // SAFETY: The caller promises that the target answers the selector with
    // one timer argument. No user info is given.
    let timer = unsafe {
        NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
            seconds, target, selector, None, true,
        )
    };
    // SAFETY: The mode is a constant of Foundation that exists at run time.
    unsafe { run_loop.addTimer_forMode(&timer, NSRunLoopCommonModes) };
    timer.setTolerance(seconds * TIMER_TOLERANCE);
    timer
}

/// The name of the notification that the system posts when the appearance
/// changes between light and dark.
const THEME_CHANGED_NOTIFICATION: &str = "AppleInterfaceThemeChangedNotification";

/// The key of the quit item. A lower case letter means command plus the letter.
const QUIT_KEY: &str = "q";

/// The scale that the chart takes when the system lists no screen.
const FALLBACK_SCALE: u32 = 2;

/// The bits in one sample of one color channel.
const BITS_PER_SAMPLE: isize = 8;

/// The number of channels in one pixel: red, green, blue, and alpha.
const SAMPLES_PER_PIXEL: isize = 4;

/// The bytes in one pixel.
const BYTES_PER_PIXEL: usize = 4;

/// The bits in one pixel.
const BITS_PER_PIXEL: isize = 32;

/// The size of the system font of the load text and of the label at the top of the
/// charts, in points.
const LABEL_FONT_POINTS: f64 = 7.0;

/// The values that a `Monitor` holds.
#[derive(Debug)]
struct Ivars {
    /// The time between two samples.
    interval: Interval,
    /// The status item in the menu bar.
    status_item: Retained<NSStatusItem>,
    /// The five disabled info items of the menu.
    info_items: [Retained<NSMenuItem>; MENU_LINES],
    /// The host that the status item shows. Its samples and its last error
    /// change.
    host: RefCell<LiveHost<Reader>>,
}

define_class!(
    /// The object that owns the timer target and the notification target.
    // SAFETY:
    // - `NSObject` has no subclassing requirement.
    // - `Monitor` does not implement `Drop`.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Monitor;

    impl Monitor {
        /// Gets the new samples, updates the history, and redraws.
        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            autoreleasepool(|_| self.sample_and_redraw());
        }

        /// Redraws after a change of the appearance or of the displays.
        #[unsafe(method(redraw:))]
        fn redraw_on_notification(&self, _notification: &NSNotification) {
            autoreleasepool(|_| self.redraw());
        }

        /// Stops the `ssh` child before the application stops.
        #[unsafe(method(stop:))]
        fn stop_on_notification(&self, _notification: &NSNotification) {
            self.ivars().host.borrow_mut().stop();
        }
    }
);

impl Monitor {
    /// Makes a monitor that shows `host`.
    fn new(
        mtm: MainThreadMarker,
        interval: Interval,
        host: LiveHost<Reader>,
        status_item: Retained<NSStatusItem>,
        info_items: [Retained<NSMenuItem>; MENU_LINES],
    ) -> Retained<Monitor> {
        let this = Monitor::alloc(mtm).set_ivars(Ivars {
            interval,
            status_item,
            info_items,
            host: RefCell::new(host),
        });
        // SAFETY: The signature of the `init` method of `NSObject` is correct.
        unsafe { msg_send![super(this), init] }
    }

    /// Gets the new samples once, keeps them, and redraws.
    fn sample_and_redraw(&self) {
        self.ivars().host.borrow_mut().update(Instant::now());
        self.redraw();
    }

    /// Starts the repeating timer on the main run loop, in the common modes,
    /// so that it keeps firing while the menu is open.
    ///
    /// The timer keeps its target alive, and the caller keeps the monitor
    /// alive for the whole run.
    fn start_timer(&self) {
        // SAFETY: The target is this monitor, which answers `tick:` with one
        // timer argument.
        unsafe {
            start_repeating_timer(
                &NSRunLoop::mainRunLoop(),
                self.ivars().interval.seconds(),
                self,
                sel!(tick:),
            )
        };
    }

    /// Draws the charts into the status item and writes the menu lines.
    fn redraw(&self) {
        self.draw_charts();
        self.update_menu();
    }

    /// Draws the charts. The old image stays when AppKit refuses a step.
    fn draw_charts(&self) {
        let mtm = self.mtm();
        let Some(button) = self.ivars().status_item.button(mtm) else {
            return;
        };
        let appearance = {
            let names = NSArray::from_slice(&[
                // SAFETY: These are constants of AppKit that exist at run time.
                unsafe { NSAppearanceNameAqua },
                // SAFETY: As above.
                unsafe { NSAppearanceNameDarkAqua },
            ]);
            let best = button
                .effectiveAppearance()
                .bestMatchFromAppearancesWithNames(&names);
            // SAFETY: The constant of AppKit exists at run time.
            if best.is_some_and(|name| &*name == unsafe { NSAppearanceNameDarkAqua }) {
                Appearance::Dark
            } else {
                Appearance::Light
            }
        };
        let thickness = NSStatusBar::systemStatusBar().thickness();
        let mut scales: Vec<u32> = NSScreen::screens(mtm)
            .iter()
            .map(|screen| {
                Geometry::from_status_bar(thickness, screen.backingScaleFactor(), None).scale()
            })
            .collect();
        if scales.is_empty() {
            scales.push(FALLBACK_SCALE);
        }
        scales.sort_unstable();
        scales.dedup();

        let line_height = label_line_height();
        let host = self.ivars().host.borrow();
        let pixmaps: Vec<Pixmap> = scales
            .iter()
            .map(|&scale| {
                let geometry =
                    Geometry::from_status_bar(thickness, f64::from(scale), Some(line_height));
                host_image(host.view(), host.origin().host, geometry, appearance)
            })
            .collect();
        let Some(first) = pixmaps.first() else {
            return;
        };
        let points = points_of(first);
        let image = NSImage::initWithSize(NSImage::alloc(), points);
        for pixmap in &pixmaps {
            let Some(representation) = bitmap_representation(
                pixmap.width(),
                pixmap.height(),
                &pixmap.premultiplied_bytes(),
                points,
            ) else {
                return;
            };
            image.addRepresentation(&representation);
        }
        image.setTemplate(false);
        button.setImage(Some(&image));
    }

    /// Sets the five info lines of the menu to the titles of `menu_titles`.
    fn update_menu(&self) {
        let host = self.ivars().host.borrow();
        let items = &self.ivars().info_items;
        let titles = menu_titles(
            &host.origin(),
            host.view().error(),
            host.view().history().newest().as_ref(),
        );
        for (item, title) in items.iter().zip(titles) {
            item.setTitle(&NSString::from_str(&title));
        }
    }
}

/// Makes one bitmap representation of `width` by `height` pixels, tagged as
/// sRGB, that holds the bytes `premultiplied`.
///
/// The bytes are RGBA with the alpha premultiplied, row by row from the top
/// left, with no padding. AppKit makes a graphics context for text only for
/// such a bitmap. Returns `None` when AppKit refuses to make or to retag the
/// image.
fn bitmap_representation(
    width_pixels: u32,
    height_pixels: u32,
    premultiplied: &[u8],
    points: NSSize,
) -> Option<Retained<NSBitmapImageRep>> {
    let width = isize::try_from(width_pixels).ok()?;
    let height = isize::try_from(height_pixels).ok()?;
    let source_stride = usize::try_from(width_pixels).ok()? * BYTES_PER_PIXEL;
    let rows = usize::try_from(height_pixels).ok()?;
    // SAFETY: The planes pointer is null, so AppKit allocates the buffer. The
    // color space name is a constant of AppKit. The sizes describe one
    // non-planar buffer of 8-bit RGBA pixels.
    let representation = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width,
            height,
            BITS_PER_SAMPLE,
            SAMPLES_PER_PIXEL,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::empty(),
            isize::try_from(source_stride).ok()?,
            BITS_PER_PIXEL,
        )
    }?;
    let destination_stride = usize::try_from(representation.bytesPerRow()).ok()?;
    let data = representation.bitmapData();
    if data.is_null() || destination_stride < source_stride {
        return None;
    }
    for (row, source) in premultiplied
        .chunks_exact(source_stride)
        .take(rows)
        .enumerate()
    {
        // SAFETY: AppKit allocated `destination_stride * rows` bytes at
        // `data`. The row index is below `rows`, and the source row is not
        // longer than the destination stride. The two buffers do not overlap
        // because AppKit allocated the destination.
        unsafe {
            std::ptr::copy_nonoverlapping(
                source.as_ptr(),
                data.add(row * destination_stride),
                source_stride,
            );
        }
    }
    let tagged =
        representation.bitmapImageRepByRetaggingWithColorSpace(&NSColorSpace::sRGBColorSpace())?;
    tagged.setSize(points);
    Some(tagged)
}

/// The alpha of each pixel of `representation`, row by row from the top left.
///
/// Returns `None` when the representation has no buffer, or when its layout
/// is not the layout that [`bitmap_representation`] makes: one plane of four
/// 8-bit samples for each pixel, with the alpha last.
fn alpha_channel(representation: &NSBitmapImageRep) -> Option<Vec<u8>> {
    if representation.isPlanar()
        || representation.samplesPerPixel() != SAMPLES_PER_PIXEL
        || representation.bitsPerPixel() != BITS_PER_PIXEL
        || representation
            .bitmapFormat()
            .contains(NSBitmapFormat::AlphaFirst)
    {
        return None;
    }
    let stride = usize::try_from(representation.bytesPerRow()).ok()?;
    let width = usize::try_from(representation.pixelsWide()).ok()?;
    let height = usize::try_from(representation.pixelsHigh()).ok()?;
    let row_bytes = width.checked_mul(BYTES_PER_PIXEL)?;
    let data = representation.bitmapData();
    if data.is_null() || row_bytes > stride {
        return None;
    }
    let mut alpha = Vec::with_capacity(width.checked_mul(height)?);
    for row in 0..height {
        // SAFETY: AppKit holds `stride * height` bytes at `data`. The row
        // index is below `height`, and the row reads `row_bytes` bytes, which
        // is not more than `stride`.
        let bytes = unsafe { std::slice::from_raw_parts(data.add(row * stride), row_bytes) };
        alpha.extend(
            bytes
                .as_chunks::<BYTES_PER_PIXEL>()
                .0
                .iter()
                .map(|&[_, _, _, value]| value),
        );
    }
    Some(alpha)
}

/// The size of `pixmap` in points.
fn points_of(pixmap: &Pixmap) -> NSSize {
    NSSize::new(
        f64::from(pixmap.width_points()),
        f64::from(pixmap.height_points()),
    )
}

/// `color` with its alpha at the maximum.
fn opaque([red, green, blue, _]: Rgba) -> Rgba {
    [red, green, blue, u8::MAX]
}

/// The image of one host: the charts of `view`, the load of `view`, and the `name` of
/// the host.
///
/// The image has no load when the view has no load, and when the bar is too thin for
/// two rows of text. If AppKit refuses a step for a text, the image does not have that
/// text.
fn host_image(view: &View, name: &str, geometry: Geometry, appearance: Appearance) -> Pixmap {
    let mut pixmap = render(view.history(), geometry, appearance);
    if let Some(areas) = geometry.text_areas() {
        draw_label(&mut pixmap, name, areas.name, appearance);
        if let (Some(load), Some(area)) = (view.load(), areas.load) {
            draw_load(&mut pixmap, load, area, appearance);
        }
    }
    pixmap
}

/// The share of each pixel of `pixmap` that the glyphs of `text` cover when
/// AppKit draws them into `area` in `ink`.
///
/// AppKit draws the glyphs alone into a transparent bitmap of the size of
/// `pixmap`. The ink must be opaque, so the alpha of each pixel is the
/// coverage. Returns `None` when AppKit refuses a step.
fn coverage_in(pixmap: &Pixmap, text: &str, area: TextArea, ink: Rgba) -> Option<Coverage> {
    let transparent = vec![0; pixmap.bytes().len()];
    let representation = bitmap_representation(
        pixmap.width(),
        pixmap.height(),
        &transparent,
        points_of(pixmap),
    )?;
    let rect = rect_of(pixmap, area);
    if !draw_text(&representation, text, rect, area.alignment, ink) {
        return None;
    }
    Coverage::new(
        pixmap.width(),
        pixmap.height(),
        alpha_channel(&representation)?,
    )
}

/// The glyphs of `text` in `area` of `pixmap`, in the label color of each
/// appearance. Returns `None` when AppKit refuses a step.
fn glyphs_in(pixmap: &Pixmap, text: &str, area: TextArea) -> Option<Glyphs> {
    let ink = |appearance: Appearance| opaque(appearance.label());
    Glyphs::new(
        coverage_in(pixmap, text, area, ink(Appearance::Light))?,
        coverage_in(pixmap, text, area, ink(Appearance::Dark))?,
    )
}

/// Paints the label `text` into `area` of `pixmap`, in the colors of
/// `appearance`.
///
/// The glyphs come from AppKit, and [`Pixmap::paint_label`] paints them. Returns
/// `false` when AppKit refuses a step. The pixmap then stays as it was.
fn draw_label(pixmap: &mut Pixmap, text: &str, area: TextArea, appearance: Appearance) -> bool {
    glyphs_in(pixmap, text, area)
        .is_some_and(|glyphs| pixmap.paint_label(&glyphs, appearance).is_ok())
}

/// Paints the text of `load` into `area` of `pixmap`, in the color of its level on the
/// bar of `appearance`.
///
/// The glyphs come from AppKit, and [`Pixmap::paint_load`] paints them. Returns
/// `false` when AppKit refuses a step. The pixmap then stays as it was.
fn draw_load(pixmap: &mut Pixmap, load: Load, area: TextArea, appearance: Appearance) -> bool {
    glyphs_in(pixmap, &load.to_string(), area).is_some_and(|glyphs| {
        pixmap
            .paint_load(&glyphs, load.level(), appearance, area)
            .is_ok()
    })
}

/// The line height of the font of the two texts, in points.
///
/// The chart module rounds it up to whole points for each row of text.
fn label_line_height() -> f64 {
    let font = NSFont::systemFontOfSize(LABEL_FONT_POINTS);
    font.ascender() - font.descender() + font.leading()
}

/// Converts one channel of a color from 0 to 255 into the range 0 to 1.
fn unit_channel(value: u8) -> f64 {
    f64::from(value) / f64::from(u8::MAX)
}

/// The rectangle of `area` in `pixmap`, in points. An area starts at the top left of
/// the image, and the rectangle has its origin at the bottom left, as AppKit has it.
fn rect_of(pixmap: &Pixmap, area: TextArea) -> NSRect {
    let height = f64::from(area.height);
    NSRect::new(
        NSPoint::new(
            f64::from(area.left),
            f64::from(pixmap.height_points()) - f64::from(area.top) - height,
        ),
        NSSize::new(f64::from(area.width), height),
    )
}

/// Draws `text` into `rect` of `representation`, in `color`.
///
/// `rect` is in points, with its origin at the bottom left of the image. The
/// text is in the system font at [`LABEL_FONT_POINTS`]. The `alignment` gives its place
/// in the rectangle. A text that is too long ends in an ellipsis, so it never makes
/// the image wider. Returns `false` when AppKit refuses to make a graphics context.
fn draw_text(
    representation: &NSBitmapImageRep,
    text: &str,
    rect: NSRect,
    alignment: Alignment,
    color: Rgba,
) -> bool {
    let Some(context) = NSGraphicsContext::graphicsContextWithBitmapImageRep(representation) else {
        return false;
    };
    let font = NSFont::systemFontOfSize(LABEL_FONT_POINTS);
    let [red, green, blue, alpha] = color;
    let text_color = NSColor::colorWithSRGBRed_green_blue_alpha(
        unit_channel(red),
        unit_channel(green),
        unit_channel(blue),
        unit_channel(alpha),
    );
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setAlignment(match alignment {
        Alignment::Left => NSTextAlignment::Left,
        Alignment::Center => NSTextAlignment::Center,
    });
    paragraph.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    // SAFETY: These are constants of AppKit that exist at run time.
    let keys = unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
        ]
    };
    let values: [&AnyObject; 3] = [&font, &text_color, &paragraph];
    let attributes = NSDictionary::from_slices(&keys, &values);
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    // SAFETY: Each key of `attributes` holds an object of the class that
    // AppKit expects for it: a font, a color, and a paragraph style.
    unsafe { NSString::from_str(text).drawInRect_withAttributes(rect, Some(&attributes)) };
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    true
}

/// Makes the menu and gives it to the status item. Returns the info items.
///
/// The first info line shows the host of `origin`.
fn build_menu(
    mtm: MainThreadMarker,
    status_item: &NSStatusItem,
    origin: &Origin<'_>,
) -> [Retained<NSMenuItem>; MENU_LINES] {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let titles = menu_titles(origin, None, None);
    let info_items: [Retained<NSMenuItem>; MENU_LINES] = titles.map(|title| {
        // SAFETY: The selector is absent, which AppKit allows for an item
        // that does nothing.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&title),
                None,
                ns_string!(""),
            )
        };
        item.setEnabled(false);
        menu.addItem(&item);
        item
    });
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `terminate:` is a method of `NSApplication`. The item has no
    // target, so the action goes up the responder chain to the application.
    let quit = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(QUIT_TITLE),
            Some(sel!(terminate:)),
            &NSString::from_str(QUIT_KEY),
        )
    };
    menu.addItem(&quit);
    status_item.setMenu(Some(&menu));
    info_items
}

/// Asks for a redraw when the appearance or the displays change, and for a
/// stop of the connection when the application stops.
///
/// **Quit glance** sends `terminate:`, which posts the notification of the
/// stop and then ends the process. No destructor runs after that.
fn register_observers(monitor: &Monitor) {
    let observer: &AnyObject = monitor;
    let theme = NSNotificationName::from_str(THEME_CHANGED_NOTIFICATION);
    // SAFETY: `redraw:` and `stop:` each take one notification, and the
    // observer is alive for the whole run. No object filter is given.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            observer,
            sel!(stop:),
            Some(NSApplicationWillTerminateNotification),
            None,
        );
        NSDistributedNotificationCenter::defaultCenter().addObserver_selector_name_object(
            observer,
            sel!(redraw:),
            Some(&theme),
            None,
        );
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            observer,
            sel!(redraw:),
            Some(NSApplicationDidChangeScreenParametersNotification),
            None,
        );
    }
}

/// Starts the status item and runs until the user quits.
///
/// With no `remote`, the status item shows the kernel of this Mac. With a
/// `remote`, it shows the second host through `ssh`.
///
/// The function does the first update before the run loop starts, so the
/// status item has its frames and its width from the start. In remote mode,
/// that update starts the first connection.
///
/// The function calls `on_ready` once, when the status item is up and just
/// before the run loop starts.
#[must_use]
pub fn run(interval: Interval, remote: Option<Remote>, on_ready: impl FnOnce()) -> ExitCode {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("{NOT_MAIN_THREAD}");
        return ExitCode::from(EXIT_NOT_MAIN_THREAD);
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let status_item =
        NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    // The history holds one sample for each column of a chart.
    let capacity =
        Geometry::from_status_bar(NSStatusBar::systemStatusBar().thickness(), 1.0, None).columns();
    let host = LiveHost::open(remote, interval, capacity);
    let info_items = build_menu(mtm, &status_item, &host.origin());
    let monitor = Monitor::new(mtm, interval, host, status_item, info_items);
    monitor.sample_and_redraw();
    monitor.start_timer();
    register_observers(&monitor);
    on_ready();
    app.run();
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::num::NonZeroU32;
    use std::ops::Range;
    use std::time::Duration;

    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
    use objc2_app_kit::{NSEventTrackingRunLoopMode, NSFont, NSFontAttributeName, NSStringDrawing};
    use objc2_core_foundation::{CFRunLoop, CFString};
    use objc2_foundation::{NSDate, NSDictionary, NSObject, NSRunLoop, NSString, NSTimer};

    use super::{
        draw_label, host_image, label_line_height, start_repeating_timer, LABEL_FONT_POINTS,
        TIMER_TOLERANCE,
    };
    use crate::chart::{
        render, Appearance, Geometry, Pixmap, Rgba, TextArea, CRITICAL, FRAME_POINTS, LOAD_NEAR,
        NORMAL, SYSTEM, USER,
    };
    use crate::connection::{Event, HostNaming};
    use crate::cpu::{CpuShare, Ticks};
    use crate::history::History;
    use crate::host::HostName;
    use crate::load::Load;
    use crate::pressure::Pressure;
    use crate::sample::Sample;
    use crate::view::{RemoteInput, View};

    /// The thickness of the status bar in the label test, in points.
    const THICKNESS: f64 = 22.0;

    /// The scale of the label test. Each point is 2 pixels high.
    const LABEL_SCALE: u32 = 2;

    /// A host name for the label test. It is the longest name of the Macs of
    /// the author, and it must fit the label with no ellipsis.
    const LABEL: &str = "M4-Pro-Mac-Mini";

    /// The place of the label.
    fn name_area(geometry: Geometry) -> TextArea {
        let areas = geometry.text_areas().expect("the status bar holds a label");
        areas.name
    }

    /// The rows of the label, in points from the top of the image.
    fn name_rows(geometry: Geometry) -> Range<u32> {
        let area = name_area(geometry);
        area.top..area.top + area.height
    }

    /// Tells if any pixel of row `y` differs between the two images.
    fn row_changed(before: &Pixmap, after: &Pixmap, y: u32) -> bool {
        (0..after.width()).any(|x| before.pixel(x, y) != after.pixel(x, y))
    }

    #[test]
    fn the_label_paints_its_own_row_and_nothing_outside_of_it() {
        let geometry =
            Geometry::from_status_bar(THICKNESS, f64::from(LABEL_SCALE), Some(label_line_height()));
        let rows = name_rows(geometry);
        let mut pixmap = render(
            &History::new(geometry.columns()),
            geometry,
            Appearance::Light,
        );
        let before = pixmap.clone();
        assert!(draw_label(
            &mut pixmap,
            LABEL,
            name_area(geometry),
            Appearance::Light
        ));

        let top = rows.start * LABEL_SCALE;
        let bottom = rows.end * LABEL_SCALE;
        let middle = (top + bottom) / 2;
        for y in (0..top).chain(bottom..pixmap.height()) {
            assert!(
                !row_changed(&before, &pixmap, y),
                "the label changed row {y}, outside of its row"
            );
        }
        // A drawing in pixels, not in points, fills only one half of the rows.
        assert!(
            (top..middle).any(|y| row_changed(&before, &pixmap, y)),
            "the upper half of the label rows did not change"
        );
        assert!(
            (middle..bottom).any(|y| row_changed(&before, &pixmap, y)),
            "the lower half of the label rows did not change"
        );
    }

    /// Over a red column, black contrasts more than white, so the label is
    /// black in both appearances. Each pixel that it paints over the column
    /// thus gets darker in each channel.
    #[test]
    fn the_label_only_darkens_full_columns_in_each_appearance() {
        let geometry =
            Geometry::from_status_bar(THICKNESS, f64::from(LABEL_SCALE), Some(label_line_height()));
        let rows = name_rows(geometry);
        let mut history = History::new(geometry.columns());
        for _ in 0..geometry.columns().get() {
            history.push(Sample {
                cpu: CpuShare::between(
                    Ticks::default(),
                    Ticks {
                        user: 0,
                        system: 100,
                        idle: 0,
                        nice: 0,
                    },
                ),
                pressure: Pressure::from_raw(1, 0),
                load: None,
            });
        }
        let columns = u32::try_from(geometry.columns().get()).unwrap();
        let columns = FRAME_POINTS * LABEL_SCALE..(FRAME_POINTS + columns) * LABEL_SCALE;
        let lines = rows.start * LABEL_SCALE..rows.end * LABEL_SCALE;
        let rgb = |[red, green, blue, _]: Rgba| [red, green, blue];

        for appearance in [Appearance::Light, Appearance::Dark] {
            let mut pixmap = render(&history, geometry, appearance);
            let before = pixmap.clone();
            assert!(draw_label(
                &mut pixmap,
                LABEL,
                name_area(geometry),
                appearance
            ));

            let mut painted = 0;
            for y in lines.clone() {
                for x in columns.clone() {
                    let old = before.pixel(x, y);
                    let new = pixmap.pixel(x, y);
                    assert_eq!(rgb(old), rgb(SYSTEM), "({x}, {y}) is not on a column");
                    if new != old {
                        painted += 1;
                        assert!(
                            rgb(new).iter().zip(rgb(old)).all(|(new, old)| *new <= old),
                            "{appearance:?}: the label made ({x}, {y}) lighter: {old:?} to {new:?}"
                        );
                    }
                }
            }
            assert!(
                painted > 0,
                "{appearance:?}: the label painted no pixel of the columns"
            );
        }
    }

    #[test]
    fn a_thin_bar_has_no_text() {
        let geometry = Geometry::from_status_bar(10.0, 2.0, Some(label_line_height()));
        assert!(geometry.text_areas().is_none());
    }

    #[test]
    fn the_name_of_a_mac_fits_the_label_with_no_ellipsis() {
        let geometry =
            Geometry::from_status_bar(THICKNESS, f64::from(LABEL_SCALE), Some(label_line_height()));
        let label_width = f64::from(name_area(geometry).width);
        let font = NSFont::systemFontOfSize(LABEL_FONT_POINTS);
        // SAFETY: This is a constant of AppKit that exists at run time.
        let key = unsafe { NSFontAttributeName };
        let value: &AnyObject = &font;
        let attributes = NSDictionary::from_slices(&[key], &[value]);
        // SAFETY: The font key holds a font, which is the class that AppKit
        // expects for it.
        let size = unsafe { NSString::from_str(LABEL).sizeWithAttributes(Some(&attributes)) };
        assert!(
            size.width <= label_width,
            "{LABEL} is {} points wide, and the label is {label_width} points wide",
            size.width
        );
    }

    /// The thickness of a status bar with room for one row of text, in points.
    const THIN: f64 = 14.0;

    /// The cores of the host in the tests of the load.
    const CORES: NonZeroU32 = NonZeroU32::new(4).unwrap();

    /// A load near [`CORES`].
    const NEAR: f64 = 3.9;

    /// A load whose text is wider than its place.
    const LONG: f64 = 12_345.67;

    /// The appearances of the menu bar.
    const APPEARANCES: [Appearance; 2] = [Appearance::Light, Appearance::Dark];

    /// The geometry of a status bar that is `thickness` points high.
    fn bar(thickness: f64) -> Geometry {
        Geometry::from_status_bar(thickness, f64::from(LABEL_SCALE), Some(label_line_height()))
    }

    /// What is behind the load text.
    #[derive(Debug, Clone, Copy)]
    enum Behind {
        /// No CPU column.
        Nothing,
        /// A full CPU column in each column of the chart, in the color [`USER`].
        Columns,
    }

    /// The input and the view of a host that sent a full history of samples. Each
    /// sample has the 1-minute load `average`, or no load.
    fn host(behind: Behind, average: Option<f64>) -> (RemoteInput, View) {
        let (user, idle) = match behind {
            Behind::Nothing => (0, 100),
            Behind::Columns => (100, 0),
        };
        let later = Ticks {
            user,
            idle,
            ..Ticks::default()
        };
        let sample = Sample {
            cpu: CpuShare::between(Ticks::default(), later),
            pressure: Pressure::from_raw(1, 0),
            load: average.map(|average| Load::new(average, CORES).expect("the load is good")),
        };
        let columns = bar(THICKNESS).columns();
        let mut input = RemoteInput::new(LABEL.to_owned(), HostNaming::Destination);
        let mut view = View::new(columns);
        for _ in 0..columns.get() {
            let host = HostName::from_raw(LABEL.as_bytes());
            input.apply(Event::Sample { host, sample }, &mut view);
        }
        (input, view)
    }

    /// The image of a host that sent the load `average`, or no load.
    fn image(
        behind: Behind,
        average: Option<f64>,
        geometry: Geometry,
        appearance: Appearance,
    ) -> Pixmap {
        let (_, view) = host(behind, average);
        host_image(&view, LABEL, geometry, appearance)
    }

    /// The pixels of `after` that are different in `before`, each with its place.
    fn changes(before: &Pixmap, after: &Pixmap) -> Vec<(u32, u32)> {
        (0..after.height())
            .flat_map(|y| (0..after.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| before.pixel(x, y) != after.pixel(x, y))
            .collect()
    }

    /// The pixels from the point `start` to the point `start + length`.
    fn pixels(start: u32, length: u32) -> Range<u32> {
        start * LABEL_SCALE..(start + length) * LABEL_SCALE
    }

    /// The image with a load and the image with no load are equal outside of the row
    /// of the load. Thus the load covers no frame and no pixel of the name, and the
    /// name is on the same row with and without a load.
    #[test]
    fn the_load_paints_only_the_top_row_of_the_cpu_chart() {
        let geometry = bar(THICKNESS);
        let areas = geometry.text_areas().expect("the bar holds the texts");
        let load = areas.load.expect("the bar holds the load");
        assert_eq!(load.top, FRAME_POINTS);
        assert_eq!(areas.name.top, load.top + load.height);
        let rows = pixels(load.top, load.height);
        let columns = u32::try_from(geometry.columns().get()).unwrap();
        let interior = pixels(FRAME_POINTS, columns);

        for appearance in APPEARANCES {
            for behind in [Behind::Nothing, Behind::Columns] {
                let without = image(behind, None, geometry, appearance);
                for average in [NEAR, LONG] {
                    let with = image(behind, Some(average), geometry, appearance);
                    let changes = changes(&without, &with);
                    let case = format!("{average} over {behind:?}, {appearance:?}");
                    assert!(!changes.is_empty(), "{case}: no load text");
                    for (x, y) in changes {
                        assert!(
                            interior.contains(&x) && rows.contains(&y),
                            "{case}: the load changed ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    /// A text in the center of the CPU chart starts more than one point to the right
    /// of the left edge of its place.
    #[test]
    fn the_load_starts_at_the_left_edge_with_one_empty_point() {
        let geometry = bar(THICKNESS);
        for appearance in APPEARANCES {
            let without = image(Behind::Nothing, None, geometry, appearance);
            let with = image(Behind::Nothing, Some(NEAR), geometry, appearance);
            let first = changes(&without, &with).into_iter().map(|(x, _)| x).min();
            let expected = pixels(FRAME_POINTS + 1, 1);
            assert!(
                first.is_some_and(|first| expected.contains(&first)),
                "{appearance:?}: the first column of the load is {first:?}, not in {expected:?}"
            );
        }
    }

    #[test]
    fn the_load_over_cpu_columns_has_a_box_in_the_color_of_its_level() {
        let geometry = bar(THICKNESS);
        for appearance in APPEARANCES {
            for (average, color) in [(1.0, NORMAL), (NEAR, LOAD_NEAR), (9.0, CRITICAL)] {
                let without = image(Behind::Columns, None, geometry, appearance);
                let with = image(Behind::Columns, Some(average), geometry, appearance);
                let changes = changes(&without, &with);
                let case = format!("{average} on {CORES} cores, {appearance:?}");
                assert!(
                    changes.iter().any(|&(x, y)| with.pixel(x, y) == color),
                    "{case}: no box in the color {color:?}"
                );
                // The glyphs are black on the box. The blue channel of yellow is 0
                // already.
                let [red, green, blue, _] = color;
                assert!(
                    changes.iter().any(|&(x, y)| {
                        let [r, g, b, _] = with.pixel(x, y);
                        r < red && g < green && b <= blue
                    }),
                    "{case}: no black text on the box"
                );
                for (x, y) in changes {
                    assert_eq!(without.pixel(x, y), USER, "{case}: ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_bar_with_room_for_one_row_shows_only_the_name() {
        let geometry = bar(THIN);
        assert_eq!(name_area(geometry).top, FRAME_POINTS);
        let rows = pixels(FRAME_POINTS, name_area(geometry).height);
        for appearance in APPEARANCES {
            let (_, view) = host(Behind::Nothing, Some(NEAR));
            let charts = render(view.history(), geometry, appearance);
            let with = host_image(&view, LABEL, geometry, appearance);
            let name = changes(&charts, &with);
            assert!(!name.is_empty(), "{appearance:?}: no name");
            assert!(
                name.iter().all(|(_, y)| rows.contains(y)),
                "{appearance:?}: the name is not in the top row"
            );
            let without = image(Behind::Nothing, None, geometry, appearance);
            assert!(
                changes(&without, &with).is_empty(),
                "{appearance:?}: the thin bar shows a load"
            );
        }
    }

    /// The load of the last good sample is an old value after the connection ends.
    #[test]
    fn a_host_that_failed_shows_its_name_and_no_load() {
        let geometry = bar(THICKNESS);
        for appearance in APPEARANCES {
            let (mut input, mut view) = host(Behind::Columns, Some(NEAR));
            let without = image(Behind::Columns, None, geometry, appearance);
            let before = host_image(&view, LABEL, geometry, appearance);
            assert!(
                !changes(&without, &before).is_empty(),
                "{appearance:?}: no load before the end"
            );
            let reason = "ssh exited with status 255".to_owned();
            input.apply(Event::Ended { reason }, &mut view);
            let after = host_image(&view, LABEL, geometry, appearance);
            assert!(
                changes(&without, &after).is_empty(),
                "{appearance:?}: the failed host shows a load"
            );
        }
    }

    /// The paint of the label has no clip, so this test sees what AppKit draws. The
    /// paint of the load has a clip, which hides a text that goes past its place.
    #[test]
    fn a_text_that_is_too_long_ends_in_an_ellipsis_inside_its_place() {
        let text = "1234567890123.45";
        let geometry = bar(THICKNESS);
        let areas = geometry.text_areas().expect("the bar holds the texts");
        let load = areas.load.expect("the bar holds the load");
        let columns = pixels(load.left, load.width);
        let rows = pixels(load.top, load.height);
        let view = View::new(geometry.columns());
        let before = render(view.history(), geometry, Appearance::Light);
        let mut after = before.clone();
        assert!(draw_label(&mut after, text, load, Appearance::Light));
        let changes = changes(&before, &after);
        assert!(!changes.is_empty(), "no text");
        // A wider place moves the ellipsis to the right. A text that wraps, or that has
        // a cut end, is only the start of the text in the wider place.
        let width = areas.name.width;
        let mut wider = before;
        let place = TextArea { width, ..load };
        assert!(draw_label(&mut wider, text, place, Appearance::Light));
        let is_different = |&(x, y): &(u32, u32)| after.pixel(x, y) != wider.pixel(x, y);
        assert!(changes.iter().any(is_different), "no ellipsis");
        for (x, y) in changes {
            assert!(
                columns.contains(&x) && rows.contains(&y),
                "the text changed ({x}, {y})"
            );
        }
    }

    /// The interval of the probe timer, in seconds.
    const PROBE_INTERVAL: f64 = 0.02;

    /// How long one run of the loop lasts, in seconds. A timer fire does not
    /// end a run, so the test runs the loop in short slices and checks the
    /// count between them.
    const LOOP_SLICE: f64 = 0.1;

    /// How long the test waits for one fire, in seconds. The bound is wide
    /// because a full workspace run is often heavily loaded.
    const FIRE_DEADLINE: f64 = 5.0;

    define_class!(
        /// A timer target that counts its fires.
        // SAFETY:
        // - `NSObject` has no subclassing requirement.
        // - `Probe` does not implement `Drop`.
        #[unsafe(super = NSObject)]
        #[name = "GlanceTimerProbe"]
        #[ivars = Cell<u32>]
        struct Probe;

        impl Probe {
            #[unsafe(method(fire:))]
            fn fire(&self, _timer: &NSTimer) {
                let ivars = self.ivars();
                ivars.set(ivars.get() + 1);
            }
        }
    );

    impl Probe {
        /// Makes a probe with a count of zero.
        fn new() -> objc2::rc::Retained<Self> {
            let this = Self::alloc().set_ivars(Cell::new(0));
            // SAFETY: `NSObject` answers `init`.
            unsafe { msg_send![super(this), init] }
        }
    }

    #[test]
    fn a_repeating_timer_fires_while_a_menu_tracks_events() {
        // SAFETY: This is a constant of AppKit that exists at run time.
        let mode = unsafe { NSEventTrackingRunLoopMode };
        // The main run loop of an application lists the tracking mode among
        // its common modes, and the run loop of a test thread does not.
        CFRunLoop::current()
            .expect("the test thread has a run loop")
            .add_common_mode(Some(&CFString::from_str(&mode.to_string())));
        let probe = Probe::new();
        let run_loop = NSRunLoop::currentRunLoop();
        // SAFETY: The target answers `fire:` with one timer argument.
        let timer =
            unsafe { start_repeating_timer(&run_loop, PROBE_INTERVAL, &probe, sel!(fire:)) };
        let deadline = NSDate::dateWithTimeIntervalSinceNow(FIRE_DEADLINE);
        while probe.ivars().get() == 0 && deadline.timeIntervalSinceNow() > 0.0 {
            let slice = NSDate::dateWithTimeIntervalSinceNow(LOOP_SLICE);
            if !run_loop.runMode_beforeDate(mode, &slice) {
                std::thread::sleep(Duration::from_secs_f64(PROBE_INTERVAL));
            }
        }
        timer.invalidate();
        assert!(
            probe.ivars().get() > 0,
            "the timer did not fire in the mode {mode}"
        );
    }

    #[test]
    fn a_repeating_timer_takes_its_share_of_tolerance() {
        let probe = Probe::new();
        // SAFETY: The target answers `fire:` with one timer argument.
        let timer = unsafe {
            start_repeating_timer(
                &NSRunLoop::currentRunLoop(),
                PROBE_INTERVAL,
                &probe,
                sel!(fire:),
            )
        };
        let tolerance = timer.tolerance();
        timer.invalidate();
        assert!(
            (tolerance - PROBE_INTERVAL * TIMER_TOLERANCE).abs() < f64::EPSILON,
            "the tolerance of the timer is {tolerance}"
        );
    }
}
