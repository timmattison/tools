//! `glance` — a light macOS menu bar monitor of the CPU share and the memory
//! pressure.
//!
//! One status item in the menu bar shows two small charts, each as high as the
//! menu bar. The left chart shows the share of the CPU time that the
//! system and the user processes use. The right chart shows the memory in use,
//! in the color of the pressure level of the kernel.
//!
//! Two rows of small text are at the top of the charts. The 1-minute load average
//! is in the upper left corner of the CPU chart. It is green, yellow, or red: below,
//! near, or above the number of cores of the same host. The name of the host is in
//! the row below. In local mode, it is the short name of this Mac, as `hostname -s`
//! gives it.
//!
//! The monitors that this tool replaces use much memory and much CPU time. The
//! kernel gives each value in one cheap call, and two charts of 32 columns
//! need very little drawing. So `glance` reads the kernel directly and draws its
//! charts into a pixel buffer itself. In local mode, the status item starts no
//! child process and no thread.
//!
//! In remote mode (`--host`), the values come from a second host, a Mac or a
//! Linux host. `glance` keeps one `ssh` child open, which runs
//! `glance --stream` on the second host, and two threads read the pipes of
//! that child. Each sample then costs one line of text, not one SSH handshake.
//! The name on the charts is the destination of `--host` as the
//! user typed it. With `--resolve`, it is the name that the second host
//! reports.
//!
//! In matrix mode (`--matrix`), `glance` runs in the foreground and sends the
//! charts of 1 to 3 hosts to a WLED LED matrix of 64x64 pixels, one band for each
//! host. With no `--host`, it shows this host. With `--host`, it shows only those
//! hosts, each one through its own `ssh` child, unless `--local` adds this host as
//! the top band. With `--wide`, it shows one host, and the CPU chart is above the
//! memory chart. Each chart is then as wide as the matrix, and it shows 62 samples
//! and not 30. The mode uses no AppKit, starts no status item, and holds no lock.
//!
//! On Linux, only `--sample`, `--stream`, and `--matrix` work. The first two
//! print the same JSON lines as on macOS, so a Mac shows a Linux host with no
//! change to the status item. `--matrix` sends the same frames as on macOS.
//!
//! # The modules
//!
//! The rules are pure functions over plain values, so a test can read each
//! pixel of a chart without AppKit.
//!
//! - [`cpu`] — the share of the CPU time between two readings of the tick
//!   counters. The counters wrap, so the difference wraps too.
//! - [`pressure`] — the memory pressure level, and the memory in use as a
//!   percentage.
//! - [`load`] — the 1-minute load average of one host, compared with the number of
//!   its cores.
//! - [`sample`] — one raw reading of the kernel, and the sample of two
//!   readings that one column of each chart shows.
//! - [`history`] — the ring buffer of the last samples. It allocates once.
//! - [`chart`] — the layout and the colors of the two charts and of their two rows
//!   of text, drawn into an RGBA pixel buffer, for the menu bar and for an LED
//!   matrix. The charts are side by side, or one above the other.
//! - [`font`] — the bitmap font of the load and of the name on an LED matrix.
//! - [`matrix`] — the frame of an LED matrix, with one band for each host, or
//!   with one wide band.
//! - [`ddp`] — the packets that carry one frame to an LED matrix.
//! - [`selection`] — the hosts that the flags select, in the order of the bands,
//!   and the refusal of flags that a matrix cannot show.
//! - [`sender`] — the run of `--matrix`: the address of the matrix, the plan of
//!   the sends, and the lines of a failure.
//! - [`connection`] — the `ssh` connection to a second host, which runs
//!   `glance --stream` there and sends one event for each line.
//! - [`host`] — the short name of this host, as `hostname -s` gives it.
//! - [`interval`] — the time between two samples, from the command line.
//! - [`flags`] — the names of the flags that a background start gives to its
//!   copy.
//! - [`text`] — the lines of the menu, and the JSON line of `--sample` and
//!   `--stream`, with its parse.
//! - [`view`] — the samples and the last error of one host, and the rules of
//!   each mode that change them.
//! - [`live`] — one host that a run shows: its source, the kernel or an `ssh`
//!   connection, and its view. The status item shows one, and a matrix shows up
//!   to 3.
//! - [`procfs`] — the parse of the five files of `/proc` that the reader of
//!   Linux reads. It reads no file, so its tests run on each platform.
//! - `reader` (macOS and Linux) — the one module that calls the kernel. On
//!   Linux, it reads the files that [`procfs`] parses.
//! - `shell` (macOS only) — the status item, its menu, and its timer, through
//!   AppKit.
//! - `instance` (macOS only) — the one status item of each target: the lock
//!   that marks it, and the calls to the kernel that detach it from the
//!   terminal and that stop it.
//! - `launch` (macOS only) — what one run does with the status item of its
//!   target: start it here, start it in the background, or stop it.
//!
//! # One status item for each target
//!
//! A target is this Mac, or one destination of `--host`. Without `--matrix`, a
//! run of `glance` first looks for the status item of its target. When one
//! runs, the run stops it and starts nothing. Thus a second run of the same command closes
//! the status item, and a run for a different target leaves it alone.
//! A run starts a new status item in a detached copy of `glance` and returns
//! to the shell. `--foreground` keeps the status item in the process of the
//! run, which holds the terminal.
//!
//! # Unsafe code
//!
//! The modules `shell`, `instance`, and `launch` are specific to macOS, and
//! `reader` compiles on macOS and Linux. Only `reader`, `shell`, and
//! `instance` can hold unsafe code, and in `reader`, only the reader of macOS
//! does. The crate denies `unsafe_code`, and only their three declarations
//! expect it on macOS, so a review of those three files covers all of the
//! unsafe code. On Linux, the crate holds no unsafe code.

#![deny(unsafe_code)]

pub mod chart;
pub mod connection;
pub mod cpu;
pub mod ddp;
pub mod flags;
pub mod font;
pub mod history;
pub mod host;
#[cfg(target_os = "macos")]
#[expect(
    unsafe_code,
    reason = "the instance module calls the kernel through libc for its lock, its signals, and its session. It is one of the three modules that can hold unsafe code"
)]
pub mod instance;
pub mod interval;
#[cfg(target_os = "macos")]
pub mod launch;
pub mod live;
pub mod load;
pub mod matrix;
pub mod pressure;
pub mod procfs;
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg_attr(
    target_os = "macos",
    expect(
        unsafe_code,
        reason = "the reader of macOS calls the kernel through libc. It is one of the three modules that can hold unsafe code"
    )
)]
pub mod reader;
pub mod sample;
pub mod selection;
pub mod sender;
#[cfg(target_os = "macos")]
#[expect(
    unsafe_code,
    reason = "the shell calls AppKit through objc2. It is one of the three modules that can hold unsafe code"
)]
pub mod shell;
pub mod text;
pub mod view;
