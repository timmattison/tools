//! seescc — a self-refreshing terminal viewer for sccache statistics.
//!
//! Phases 1–5 are complete: a single poll → parse → aggregate → render → stdout
//! pass, a TOML config, a JSON one-shot format, a live watch loop that owns the
//! terminal and refreshes on a timer, and per-metric Unicode sparklines drawn
//! from an in-memory history ring that fills in over the configured window.

use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use buildinfo::version_string;
use clap::{Parser, ValueEnum};

mod aggregate;
mod config;
mod history;
mod render;
mod sparkline;
mod stats;
mod watch;

/// The one-shot output format selected by `--format`.
///
/// clap lowercases the variant names for its [`ValueEnum`] parsing, so the CLI
/// accepts `--format human` and `--format json`. The watch loop always renders
/// the human view regardless of this setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
enum OutputFormat {
    /// Human-readable table (the default).
    #[default]
    Human,
    /// Compact JSON object keyed by metric key, for scripting.
    Json,
}

/// Command-line arguments for `seescc`.
#[derive(Parser)]
#[command(name = "seescc", version = version_string!())]
#[command(about = "Self-refreshing terminal viewer for sccache statistics")]
struct Cli {
    /// Render once and exit instead of entering the live watch loop. On a
    /// non-TTY (piped) stdout this is implied, so `seescc | cat` and capture
    /// wrappers get a single frame without the flag.
    #[arg(long)]
    one_shot: bool,

    /// Path to an explicit config file. Overrides the per-user config file.
    /// When omitted, seescc reads `<config_dir>/seescc/config.toml` if present,
    /// otherwise the built-in defaults apply.
    #[arg(long)]
    config: Option<PathBuf>,

    /// Write the annotated built-in default config and exit. Targets `--config`
    /// when given, otherwise the per-user config path. Refuses to overwrite an
    /// existing file unless `--force` is also passed.
    #[arg(long)]
    write_default_config: bool,

    /// Overwrite an existing file when used with `--write-default-config`.
    #[arg(long)]
    force: bool,

    /// Override the config's poll interval (e.g. `2s`, `500ms`). Accepts a
    /// positive integer magnitude plus a `ms`/`s`/`m`/`h` unit suffix.
    #[arg(long)]
    poll_interval: Option<String>,

    /// Override the config's sparkline history window (e.g. `30m`, `1h`).
    /// Accepts a positive integer magnitude plus a `ms`/`s`/`m`/`h` unit suffix.
    #[arg(long)]
    window: Option<String>,

    /// One-shot output format: `human` (default) or `json`. Ignored in the live
    /// watch loop, which always renders the human view.
    #[arg(long, value_enum, default_value = "human")]
    format: OutputFormat,
}

/// The sccache binary we shell out to for stats.
const SCCACHE_BIN: &str = "sccache";

/// How long a single sccache stats poll may run before it is abandoned.
///
/// The watch loop polls → renders → paints on one thread (see
/// [`watch::run`]), so a sccache child that never returns — a wedged network
/// cache backend, a server mid-restart, socket exhaustion — would otherwise
/// block the *entire* UI indefinitely: no repaint, no quit key. Capping each
/// poll at this deadline turns a hung server into an ordinary failed poll,
/// which flows down the existing non-fatal banner path (design §6: error
/// banner + keep the last good frame) and keeps the loop responsive.
const POLL_TIMEOUT: Duration = Duration::from_secs(10);

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Writing the default config must work without sccache installed, so handle
    // it before the which() check and before any polling.
    if cli.write_default_config {
        let target = match cli.config {
            Some(path) => path,
            None => config::default_config_path().context(
                "no config path available: pass --config <path> (this platform exposes \
                 no default config directory)",
            )?,
        };
        config::write_default_config(&target, cli.force)?;
        println!("Wrote default config to {}", target.display());
        return Ok(());
    }

    // Detect sccache up front so a missing install fails with a clear message.
    which::which(SCCACHE_BIN).with_context(|| {
        format!(
            "`{SCCACHE_BIN}` not found on PATH — install sccache \
             (https://github.com/mozilla/sccache)"
        )
    })?;

    let config = config::load(cli.config.as_deref())?
        .with_overrides(cli.poll_interval.as_deref(), cli.window.as_deref())?;

    // Color and width policy, mirroring gsw: NO_COLOR is an explicit kill
    // switch, and a watch-like wrapper (no TTY but COLUMNS exported) gets colors
    // forced back on so they pass through to the wrapper's own TTY-backed UI
    // instead of being stripped as they would be for a plain pipe. COLUMNS is
    // parsed once here and shared by both decisions: an unparseable value is
    // treated as absent for colors *and* width alike, so the two never disagree
    // about whether a wrapper is present.
    let stdout_is_tty = std::io::stdout().is_terminal();
    let columns_env: Option<usize> = std::env::var("COLUMNS").ok().and_then(|s| s.parse().ok());
    let no_color_env = std::env::var_os("NO_COLOR").is_some();
    if no_color_env {
        #[expect(
            clippy::disallowed_methods,
            reason = "this process decides its own color output at startup; the ban covers the tests, which must go through testcolor::with_forced_ansi"
        )]
        colored::control::set_override(false);
    } else if watch::should_force_colors(stdout_is_tty, columns_env.is_some(), no_color_env) {
        #[expect(
            clippy::disallowed_methods,
            reason = "this process decides its own color output at startup; the ban covers the tests, which must go through testcolor::with_forced_ansi"
        )]
        colored::control::set_override(true);
    }

    // Watch mode is the default on a live terminal; `--one-shot` and any non-TTY
    // stdout fall back to a single render. `--format` is one-shot-only — the
    // watch loop always renders the human view.
    match watch::decide_mode(cli.one_shot, stdout_is_tty) {
        watch::Mode::OneShot => {
            let stats = poll_sccache()?;
            let output = match cli.format {
                OutputFormat::Human => {
                    // Lay the human frame out at the real width, mirroring gsw: a
                    // direct `--one-shot` TTY uses the queried terminal width, a
                    // watch-like wrapper uses its exported COLUMNS, and a plain
                    // pipe falls back to the shared default — all minus the
                    // one-cell safety margin baked into `effective_width`. The
                    // JSON path is width-independent, so it is resolved only here.
                    let tty_width = termsize::stdout_columns().map(usize::from);
                    let width = watch::effective_width(tty_width, columns_env, stdout_is_tty);
                    render_oneshot(&config, &stats, width)
                }
                OutputFormat::Json => render_oneshot_json(&config, &stats),
            };
            println!("{output}");
            Ok(())
        }
        watch::Mode::Watch => watch::run(&config, poll_sccache),
    }
}

/// Run `sccache --show-stats --stats-format=json` and return the parsed stats.
///
/// The poll is capped at [`POLL_TIMEOUT`] (see [`run_stats_process`]) so a hung
/// sccache server cannot freeze the single-threaded watch loop — a timed-out
/// poll surfaces as an ordinary non-fatal banner.
///
/// # Errors
/// Errors if sccache cannot be launched, does not finish within [`POLL_TIMEOUT`],
/// exits non-zero, or produces JSON that fails to parse. A non-zero exit names
/// the exit status plus the diagnostic from whichever of stderr/stdout carry it
/// (see [`run_stats_process`]). Non-UTF-8 bytes on stdout are decoded lossily
/// rather than erroring.
fn poll_sccache() -> Result<stats::Stats> {
    let json = run_stats_process(SCCACHE_BIN, POLL_TIMEOUT)?;
    stats::parse(&json)
}

/// Run `bin --show-stats --stats-format=json` under a `timeout` deadline and
/// return its stdout as a string, decoded lossily so a stray non-UTF-8 byte in
/// a server-start warning line can't abort the poll.
///
/// Split out of [`poll_sccache`] so the deadline behavior is unit-testable with
/// a stub executable (a real sccache server is not needed). `poll_sccache`
/// supplies [`SCCACHE_BIN`] and [`POLL_TIMEOUT`]; the parse step stays in the
/// caller.
///
/// The child is spawned with both pipes captured, drained by one reader thread
/// each so a chatty server can't deadlock by filling a pipe buffer while we
/// wait. We then [`wait_timeout`](wait_timeout::ChildExt::wait_timeout) on the
/// child rather than draining-then-waiting: reading to EOF before the wait would
/// defeat the deadline outright, because a hung child never closes its pipes.
/// If the deadline passes first the child is killed and reaped (which EOFs the
/// pipes so the reader threads finish), and we bail with a timeout error.
/// stdout is decoded lossily so non-UTF-8 bytes become U+FFFD instead of failing
/// the poll.
///
/// On a non-zero exit the error detail is assembled from whichever of stderr and
/// stdout carry text — labeled `stderr:`/`stdout:` and joined with `; ` when both
/// are present, or `no diagnostic output` when neither is. sccache normally
/// writes errors to stderr, but some versions print the diagnostic to stdout
/// (e.g. "server is shutting down"); reporting both keeps the failure
/// diagnosable regardless of the channel it chose.
///
/// # Errors
/// Errors if the process cannot be launched, does not finish within `timeout`,
/// or exits non-zero (the error names the exit status plus the stderr/stdout
/// diagnostic described above). Non-UTF-8 bytes on either stream are decoded
/// lossily, not treated as an error.
fn run_stats_process(bin: &str, timeout: Duration) -> Result<String> {
    use std::io::Read;
    use std::process::Stdio;

    use wait_timeout::ChildExt;

    let mut child = childenv::command(bin)
        .args(["--show-stats", "--stats-format=json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to run `{bin} --show-stats --stats-format=json`"))?;

    // Drain both pipes on dedicated threads so a verbose child can never block
    // by filling a pipe buffer while we wait for it. The handles are `take()`n
    // so `wait_timeout` below still owns the `Child`.
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let status = match child
        .wait_timeout(timeout)
        .with_context(|| format!("failed to wait for `{bin} --show-stats`"))?
    {
        Some(status) => status,
        None => {
            // Deadline passed: the child is wedged. Kill and reap it so we don't
            // leak a zombie, then bail without joining the readers. The reader
            // threads are deliberately left detached: a hung child may have
            // spawned its own children (e.g. a shell's `sleep`) that inherited
            // the pipe's write end, so a reader's `read_to_end` won't see EOF
            // until *those* exit too. Joining here would re-block us on exactly
            // the stall the deadline exists to escape. The threads drain and
            // exit on their own once the pipe finally closes, dropping their
            // (now-unwanted) buffers.
            let _ = child.kill();
            let _ = child.wait();
            drop(stdout_reader);
            drop(stderr_reader);
            anyhow::bail!(
                "`{bin} --show-stats` timed out after {}s",
                timeout.as_secs()
            );
        }
    };

    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();

    if !status.success() {
        // Some sccache versions print their failure diagnostic to stdout rather
        // than stderr (e.g. "sccache: error: server is shutting down"), so a
        // status-and-stderr-only message would leave the user with a bare exit
        // code and an empty detail. Build the detail from whichever streams have
        // content, labeled and joined, so the right diagnostic always surfaces:
        //   • both present → "stderr: <...>; stdout: <...>"
        //   • only one    → "stderr: <...>"  /  "stdout: <...>"
        //   • neither     → "no diagnostic output"
        // stderr is listed first because it is sccache's conventional channel.
        let stderr = String::from_utf8_lossy(&stderr);
        let stdout = String::from_utf8_lossy(&stdout);
        let detail = match (stderr.trim(), stdout.trim()) {
            ("", "") => "no diagnostic output".to_string(),
            (err, "") => format!("stderr: {err}"),
            ("", out) => format!("stdout: {out}"),
            (err, out) => format!("stderr: {err}; stdout: {out}"),
        };
        anyhow::bail!("`{bin} --show-stats` failed ({status}): {detail}");
    }

    // Decode stdout lossily rather than rejecting it: sccache can prepend a
    // locale-encoded warning line before the JSON during its server-start
    // window, and a single non-UTF-8 byte there would otherwise kill the whole
    // poll with a misleading "not valid UTF-8" error. Mapping the bad bytes to
    // U+FFFD keeps the intact trailing JSON parseable — `stats::parse` already
    // skips leading non-`{` noise lines, so the replacement-char warning line is
    // dropped and the JSON object after it parses cleanly.
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

/// Build the one-shot human frame from a resolved [`config::Config`], laid out
/// for `width` display columns.
///
/// The header label and the metric rows are built by the same shared helpers the
/// watch frame uses ([`watch::languages_label`] and [`watch::build_rows`]) so the
/// one-shot and watch tables can never drift apart. The resulting rows are handed
/// to [`render::build_human`] with the current wall-clock time. `width` is the
/// caller-resolved frame width from [`watch::effective_width`] — the queried TTY
/// width, a wrapper's `COLUMNS`, or the shared fallback, each less the one-cell
/// safety margin — so the clock right-justifies against the real terminal rather
/// than a hardcoded column count.
fn render_oneshot(config: &config::Config, stats: &stats::Stats, width: usize) -> String {
    let languages_label = watch::languages_label(config);
    let rows = watch::build_rows(config, stats);
    let clock = chrono::Local::now().format("%H:%M:%S").to_string();
    render::build_human(&languages_label, &clock, width, &rows)
}

/// Build the one-shot JSON frame from a resolved [`config::Config`].
///
/// Emits a compact, single-line JSON object keyed by each metric's canonical
/// config key, in the config's metric order. Counts and byte sizes serialize as
/// raw integers (sizes are the underlying byte count, not the human "771.7 MiB"
/// string — scripting wants the number); rates serialize as floats rounded to
/// two decimals. The `languages` filter is applied exactly as in the human view.
fn render_oneshot_json(config: &config::Config, stats: &stats::Stats) -> String {
    let fields: Vec<render::JsonField> = config
        .metrics
        .iter()
        .map(|spec| {
            let value = match aggregate::metric_value(spec.key, stats, &config.languages) {
                aggregate::MetricValue::Count(n) | aggregate::MetricValue::Size(n) => {
                    render::JsonValue::Int(n)
                }
                aggregate::MetricValue::Rate(r) => render::JsonValue::Float(round_rate(r)),
            };
            render::JsonField {
                key: spec.key.as_config_key(),
                value,
            }
        })
        .collect();
    render::build_json(&fields)
}

/// Round a percentage to two decimals for stable, script-friendly JSON output.
fn round_rate(rate: f64) -> f64 {
    (rate * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/sccache-0.15.0.json");

    /// Write an executable stub at `path` with the given shell `body`, marked
    /// `0o755` so it can be spawned directly. Unix-only (the crate's process
    /// path is Unix-shaped), keyed off a parallel-safe tempdir by the caller.
    #[cfg(unix)]
    fn write_executable_stub(path: &std::path::Path, body: &str) {
        gitscratch::testing::executable::write_executable(path, body).expect("write stub");
    }

    #[cfg(unix)]
    #[test]
    fn run_stats_process_times_out_on_a_hung_child() {
        // A wedged sccache (network backend stall, server restart, socket
        // exhaustion) must NOT block the single-threaded watch loop forever.
        // run_stats_process must enforce its deadline: a stub that waits far
        // past a short timeout has to return an Err naming the timeout, and the
        // call must return before the stub ends by itself — proving the
        // deadline ended the wait, not the child exiting.
        let dir = tempfile::tempdir().expect("tempdir");
        let stub = dir.path().join("sccache");
        // The stub waits for a child of its own, which holds the pipes open
        // after the deadline kills the stub. That child ends when the directory
        // of this test is gone, or after PARTNER_LIFE. If the stub ever printed
        // it would print valid-looking output, so an Ok result means the
        // deadline was ignored.
        let life = testwait::PARTNER_LIFE.as_secs();
        write_executable_stub(
            &stub,
            &format!(
                "#!/bin/sh\n\
                 dir=$(dirname \"$0\")\n\
                 (i=0; while [ -d \"$dir\" ] && [ $i -lt {life} ]; do sleep 1; i=$((i + 1)); done) &\n\
                 wait\n\
                 echo '{{}}'\n"
            ),
        );

        let timeout = Duration::from_millis(200);
        let start = std::time::Instant::now();
        let result = run_stats_process(&stub.display().to_string(), timeout);
        let elapsed = start.elapsed();

        assert!(
            result.is_err(),
            "a child that outruns the deadline must return Err, got Ok"
        );
        let message = result.unwrap_err().to_string();
        assert!(
            message.contains("timed out") || message.contains("timeout"),
            "the error must name the timeout, got: {message}"
        );
        assert!(
            elapsed < testwait::EVENT_BOUND,
            "the deadline (200ms) must cut the wait short, not the end of the \
             child — returned after {elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_stats_process_returns_stdout_for_a_fast_child() {
        // A child that finishes inside the deadline returns its stdout verbatim
        // for the caller to parse — the happy path through the helper.
        let dir = tempfile::tempdir().expect("tempdir");
        let stub = dir.path().join("sccache");
        write_executable_stub(&stub, "#!/bin/sh\nprintf '{\"ok\":true}'\n");

        let out = run_stats_process(&stub.display().to_string(), testwait::EVENT_BOUND)
            .expect("a fast child must succeed");
        assert_eq!(out, "{\"ok\":true}");
    }

    #[cfg(unix)]
    #[test]
    fn run_stats_process_decodes_non_utf8_stdout_lossily() {
        // sccache can prepend a locale-encoded warning line to stdout before the
        // JSON object (e.g. a server-start notice written in the system's native
        // encoding). A single non-UTF-8 byte in that prefix must NOT abort the
        // whole poll: stdout has to be decoded lossily so the noise line becomes
        // a U+FFFD-bearing string and the intact JSON that follows survives for
        // `stats::parse` (which already skips leading non-`{` lines) to consume.
        let dir = tempfile::tempdir().expect("tempdir");
        let stub = dir.path().join("sccache");
        // 0o377 (\377 = 0xFF) is never a valid UTF-8 byte. Emit it at the head of
        // a warning line, then a clean JSON object on the next line.
        write_executable_stub(
            &stub,
            "#!/bin/sh\nprintf '\\377Warning: locale noise\\n{\"ok\":true}\\n'\n",
        );

        let out = run_stats_process(&stub.display().to_string(), testwait::EVENT_BOUND)
            .expect("a non-UTF-8 byte on stdout must be decoded lossily, not rejected");
        assert!(
            out.contains('\u{FFFD}'),
            "the invalid byte must become the replacement character, got: {out:?}"
        );
        assert!(
            out.contains("Warning: locale noise"),
            "the rest of the noise line must survive decoding, got: {out:?}"
        );
        assert!(
            out.contains("{\"ok\":true}"),
            "the intact trailing JSON must survive decoding, got: {out:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_stats_process_nonzero_exit_error_includes_stdout_diagnostic() {
        // Some sccache versions print their failure diagnostic to STDOUT, not
        // stderr (e.g. "sccache: error: server is shutting down"), then exit
        // non-zero with an empty stderr. The non-zero-exit error must surface
        // that stdout text so the user sees *why* the poll failed rather than a
        // bare exit code with an empty message.
        let dir = tempfile::tempdir().expect("tempdir");
        let stub = dir.path().join("sccache");
        // Print the diagnostic to stdout (NOT stderr) and exit non-zero.
        write_executable_stub(
            &stub,
            "#!/bin/sh\necho 'sccache: error: server is shutting down'\nexit 1\n",
        );

        let result = run_stats_process(&stub.display().to_string(), testwait::EVENT_BOUND);
        assert!(result.is_err(), "a non-zero exit must return Err, got Ok");
        let message = result.unwrap_err().to_string();
        assert!(
            message.contains("server is shutting down"),
            "the error must include the stdout diagnostic, got: {message}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_stats_process_nonzero_exit_error_includes_stderr_diagnostic() {
        // The existing behavior: when sccache writes its diagnostic to stderr
        // and exits non-zero, that stderr text must still appear in the error.
        // This pins the stderr path so the stdout fix can't quietly drop it.
        let dir = tempfile::tempdir().expect("tempdir");
        let stub = dir.path().join("sccache");
        write_executable_stub(
            &stub,
            "#!/bin/sh\necho 'sccache: error: stderr diagnostic here' >&2\nexit 1\n",
        );

        let result = run_stats_process(&stub.display().to_string(), testwait::EVENT_BOUND);
        assert!(result.is_err(), "a non-zero exit must return Err, got Ok");
        let message = result.unwrap_err().to_string();
        assert!(
            message.contains("stderr diagnostic here"),
            "the error must include the stderr diagnostic, got: {message}"
        );
    }

    /// Parse the captured fixture into a [`stats::Stats`] for realistic data.
    fn fixture_stats() -> stats::Stats {
        stats::parse(FIXTURE).expect("fixture should parse")
    }

    /// Render the one-shot JSON and parse it back into a [`serde_json::Value`].
    fn json_value(config: &config::Config) -> serde_json::Value {
        let out = render_oneshot_json(config, &fixture_stats());
        serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("output must be valid JSON: {e}\n{out}"))
    }

    #[test]
    fn json_oneshot_default_config_is_rust_filtered() {
        let config = config::Config::default();
        let value = json_value(&config);
        let object = value.as_object().expect("JSON output must be an object");

        // Exactly the five default keys, no more, no less.
        assert_eq!(
            object.len(),
            5,
            "object should have exactly 5 keys: {object:?}"
        );
        for key in [
            "compile_requests",
            "requests_executed",
            "cache_hits",
            "cache_misses",
            "hit_rate",
        ] {
            assert!(
                object.contains_key(key),
                "missing expected key {key}: {object:?}"
            );
        }

        assert_eq!(value["compile_requests"], 4786);
        assert_eq!(value["requests_executed"], 3880);

        // Rust-only per-language values, NOT the all-language sums (2430 / 1373).
        assert_eq!(
            value["cache_hits"], 1718,
            "cache_hits must be Rust-only, not the all-language sum"
        );
        assert_eq!(
            value["cache_misses"], 963,
            "cache_misses must be Rust-only, not the all-language sum"
        );

        let hit_rate = value["hit_rate"]
            .as_f64()
            .expect("hit_rate must be a JSON number");
        assert!(
            (hit_rate - 64.08).abs() < 1e-9,
            "hit_rate should round to 64.08, got {hit_rate}"
        );
    }

    #[test]
    fn json_oneshot_languages_empty_sums_all() {
        let config = config::Config::from_toml(
            r#"
languages = []
metrics = [ { key = "cache_hits" } ]
"#,
        )
        .expect("config should parse");
        let value = json_value(&config);
        assert_eq!(
            value["cache_hits"],
            196 + 1718 + 516,
            "empty languages must sum cache_hits across all languages"
        );
    }

    #[test]
    fn json_oneshot_size_metric_is_raw_bytes() {
        let config = config::Config::from_toml(
            r#"
metrics = [ { key = "cache_size" } ]
"#,
        )
        .expect("config should parse");
        let value = json_value(&config);
        assert_eq!(
            value["cache_size"], 809_212_237,
            "cache_size must be the raw byte count as an integer, not a human string"
        );
        assert!(
            value["cache_size"].is_number(),
            "cache_size must be a JSON number, not a string: {:?}",
            value["cache_size"]
        );
    }

    #[test]
    fn json_oneshot_is_valid_parseable_json() {
        let config = config::Config::default();
        let out = render_oneshot_json(&config, &fixture_stats());
        assert!(
            serde_json::from_str::<serde_json::Value>(&out).is_ok(),
            "default-config JSON output must be valid (jq-pipeable): {out}"
        );
    }
}
