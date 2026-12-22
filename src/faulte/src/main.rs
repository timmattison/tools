//! `faulte` — "fault rate": rank the processes of this Mac by page faults per
//! second, and stop the old idle Claude Code sessions.

use std::process::ExitCode;

use buildinfo::version_string;
use clap::error::ErrorKind;
use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
#[cfg(target_os = "macos")]
use faulte::check;
use faulte::duration::Span;
#[cfg(target_os = "macos")]
use faulte::machine::{macos::Mac, observe, MachineError};
#[cfg(target_os = "macos")]
use faulte::pid::Pid;
#[cfg(target_os = "macos")]
use faulte::plan::{self, Candidate, PlanInput, Rules};
#[cfg(target_os = "macos")]
use faulte::render;
#[cfg(target_os = "macos")]
use faulte::sampler::Sampler;
#[cfg(target_os = "macos")]
use faulte::stop::{self, Decision, Timing};
#[cfg(target_os = "macos")]
use faulte::stream::Stopper;
#[cfg(target_os = "macos")]
use faulte::tui::{self as view, TerminalEvents};
#[cfg(target_os = "macos")]
use std::io::{self, BufRead, IsTerminal, Write};
#[cfg(target_os = "macos")]
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "macos")]
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::time::{Duration, SystemTime};

/// The one-line description that `--help` shows.
const ABOUT: &str =
    "Fault rate: rank processes by page faults per second, and stop old idle Claude Code sessions";

/// The default time of the sample.
const DEFAULT_INTERVAL: &str = "5s";

/// The default number of processes that the ranking shows.
const DEFAULT_LIMIT: usize = 25;

/// The default age that a session must pass before `faulte kill` selects it.
const DEFAULT_OLDER_THAN: &str = "7d";

/// The default idle time that a session must pass before `faulte kill`
/// selects it.
const DEFAULT_IDLE_FOR: &str = "10m";

/// The name that `--help` gives to the value of a flag that takes a duration.
const DURATION_VALUE: &str = "DURATION";

/// The name that `--help` gives to the value of a flag that takes a count.
const COUNT_VALUE: &str = "N";

/// The text that `faulte` gives on a platform other than macOS.
#[cfg(not(target_os = "macos"))]
const UNSUPPORTED_PLATFORM: &str = "faulte supports macOS only.";

/// The exit code on a platform other than macOS.
#[cfg(not(target_os = "macos"))]
const EXIT_UNSUPPORTED: u8 = 1;

/// The exit code when `faulte` cannot do what the person asked for.
///
/// The issue gives this code to a source that failed and to output that the
/// parser refused. `faulte` prints the reason and never an empty ranking.
/// `faulte kill` gives the same code when it signalled a session and the
/// stop did not do what the report of the plan said that it would do.
#[cfg(target_os = "macos")]
const EXIT_ERROR: u8 = 2;

/// The exit code when `faulte kill` has candidates and no person to ask.
///
/// The issue states this code. A run through a pipe stops nothing, and it did
/// not do the work that the command line asked for, so it is not a success.
#[cfg(target_os = "macos")]
const EXIT_NOT_A_TERMINAL: u8 = 1;

/// What `faulte tui` says when the input or the output is not a terminal.
#[cfg(target_os = "macos")]
const TUI_NEEDS_A_TERMINAL: &str = "faulte tui draws a full-screen view, so it needs a terminal on its input and on its output. faulte tui did not start.";

/// The exit code when `faulte check` finds a problem.
#[cfg(target_os = "macos")]
const EXIT_PROBLEM: u8 = 1;

/// The format of the time at the start of each line of a watch.
#[cfg(target_os = "macos")]
const CLOCK_FORMAT: &str = "%H:%M:%S";

/// The name that each message on the error output starts with.
#[cfg(target_os = "macos")]
const TOOL: &str = "faulte";

/// The variable that states the width of the terminal, in columns.
///
/// POSIX says a value here overrides the width that the system selects, and
/// `ls`, `git` and `less` obey that rule.
#[cfg(target_os = "macos")]
const WIDTH_VARIABLE: &str = "COLUMNS";

/// What `faulte kill` says when the plan names no session.
#[cfg(target_os = "macos")]
const STOPS_NOTHING: &str = "faulte stops nothing.";

/// What `faulte kill` says when it has candidates and no person to ask.
#[cfg(target_os = "macos")]
const NOT_A_TERMINAL: &str =
    "faulte asks nothing, because the input is not a terminal. faulte stopped nothing.";

/// What `faulte kill` says when the answer to the question is not a
/// confirmation.
#[cfg(target_os = "macos")]
const STOPPED_NOTHING: &str = "faulte stopped nothing.";

/// What `faulte kill` says when it cannot write the question out.
#[cfg(target_os = "macos")]
const NO_QUESTION: &str = "the question did not reach the output, so faulte stopped nothing.";

/// What `faulte check` says when a write of its output fails.
#[cfg(target_os = "macos")]
const NO_OUTPUT: &str = "the check did not write its output";

/// The time that `faulte kill` gives a session between `SIGTERM` and
/// `SIGKILL`.
///
/// The issue states 30 seconds, and the Mac that this tool is for is the
/// reason. A Mac that is short of memory is slow to page a process in, and a
/// process handles no signal until it is in memory. A shorter grace period
/// sends `SIGKILL` to a session that was on its way to closing its transcript.
#[cfg(target_os = "macos")]
const GRACE: Duration = Duration::from_secs(30);

/// The longest time that `faulte kill` waits for a session to go after
/// `SIGKILL`.
///
/// A process cannot catch `SIGKILL`, and it runs no handler. The kernel ends
/// the process, but that exit is still work that must get the CPU and the
/// memory of the process. On a Mac that is short of memory, both arrive late,
/// and a session that stops two seconds after `SIGKILL` stopped all the same.
/// The limit keeps the person from a wait with no end on a process that does
/// not stop at all, and the report names such a session as one that did not
/// stop.
#[cfg(target_os = "macos")]
const AFTER_KILL: Duration = Duration::from_secs(10);

/// The time between two reads of the process table inside [`GRACE`] and inside
/// [`AFTER_KILL`].
///
/// One second is short against both waits, so a session that stops early ends
/// the wait early. It is long against a read of the table, so the waiting
/// costs almost nothing.
#[cfg(target_os = "macos")]
const POLL: Duration = Duration::from_secs(1);

/// The command line.
#[derive(Parser)]
#[command(name = "faulte", version = version_string!(), about = ABOUT)]
struct Cli {
    /// The length of the sample, for example 5s, 10m, or 2h. A bare number is a
    /// number of seconds. The ranking, `faulte kill`, and each sample of
    /// `faulte tui` count the page faults of each process over this time.
    /// `faulte check` reads the kernel counters at the start and at the end of
    /// this time.
    #[arg(long, global = true, value_name = DURATION_VALUE, default_value = DEFAULT_INTERVAL)]
    interval: Span,

    /// The number of processes that the ranking shows. One line gives the count
    /// of the other processes.
    ///
    /// The flag belongs to the ranking alone. `faulte kill` shows every
    /// candidate of its plan, and `--max` is what limits that plan.
    #[arg(long, value_name = COUNT_VALUE, default_value_t = DEFAULT_LIMIT)]
    limit: usize,

    /// With no command, `faulte` ranks the processes.
    #[command(subcommand)]
    command: Option<Command>,
}

/// The commands other than the ranking.
#[derive(Subcommand)]
enum Command {
    /// Stop the old idle Claude Code sessions. faulte shows the plan and asks
    /// before it stops a session.
    Kill {
        /// Select a session only when it is older than this time.
        #[arg(long, value_name = DURATION_VALUE, default_value = DEFAULT_OLDER_THAN)]
        older_than: Span,

        /// Select a session only when it became idle more than this time ago.
        #[arg(long, value_name = DURATION_VALUE, default_value = DEFAULT_IDLE_FOR)]
        idle_for: Span,

        /// Stop no more than N sessions. faulte keeps the N oldest.
        #[arg(long, value_name = COUNT_VALUE)]
        max: Option<usize>,
    },

    /// Show a full-screen view of the page faults of this Mac, with the
    /// history of the samples. Press q to leave.
    Tui,

    /// Say if the system time of this Mac is high now, and if memory churn or
    /// process churn occurs at the same time. The exit code is 0 for no problem,
    /// 1 for a problem, and 2 for an error. It runs no `top` and no `ps`, thus it
    /// works on a Mac that is too busy for them.
    Check {
        /// Print one line for each interval, until you stop the run.
        #[arg(long)]
        watch: bool,
    },
}

fn main() -> ExitCode {
    run(parse_cli())
}

/// What the usage error says when `faulte tui` gets `--limit`.
const TUI_REFUSES_LIMIT: &str = "--limit belongs to the ranking, and faulte tui has no ranking to limit. Run faulte tui with no --limit.";

/// Reads the command line and exits with a usage error when it is wrong.
///
/// `--limit` stands before the name of a command, so clap accepts it for
/// `faulte tui`. The flag belongs to the ranking alone. A flag that a command
/// takes and then ignores is worse than a flag that it refuses, so this
/// function refuses `--limit` that the person typed with `tui`. The value
/// source tells a typed flag from the default. `faulte --limit N kill` keeps
/// its exit code of 0, because `faulte tui` changes no exit code of
/// `faulte kill`.
fn parse_cli() -> Cli {
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let typed_limit = matches.value_source("limit") == Some(ValueSource::CommandLine);
    if matches!(cli.command, Some(Command::Tui)) && typed_limit {
        Cli::command()
            .error(ErrorKind::ArgumentConflict, TUI_REFUSES_LIMIT)
            .exit();
    }
    cli
}

/// Runs the command that the person gave.
#[cfg(target_os = "macos")]
fn run(cli: Cli) -> ExitCode {
    let Cli {
        interval,
        limit,
        command,
    } = cli;
    match command {
        None => rank(interval, limit),
        Some(Command::Tui) => tui(interval),
        Some(Command::Kill {
            older_than,
            idle_for,
            max,
        }) => kill(
            interval,
            Rules {
                older_than,
                idle_for,
                max,
            },
        ),
        Some(Command::Check { watch }) => check_now(interval, watch),
    }
}

/// What happened to the lines that a check wrote.
#[cfg(target_os = "macos")]
enum Delivery {
    /// Each line reached the output.
    Written,
    /// The reader of the pipe left, which is a normal end of a run that a
    /// person pipes into `head`.
    ReaderLeft,
    /// The write failed for a different reason, for example a full disk.
    /// [`deliver`] printed the reason on the error output.
    Failed,
}

/// Writes `lines` to `output`, one line each, and stops at the first error.
///
/// `println!` panics on a write error, thus each line of a check goes through
/// this function. It tells a reader that left from a write that failed.
#[cfg(target_os = "macos")]
fn deliver(output: &mut impl Write, lines: &[String]) -> Delivery {
    for line in lines {
        match writeln!(output, "{line}") {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Delivery::ReaderLeft,
            Err(error) => {
                eprintln!("{TOOL}: {NO_OUTPUT}: {error}");
                return Delivery::Failed;
            }
        }
    }
    Delivery::Written
}

/// Gives one verdict on this Mac, or one line for each interval with `watch`.
///
/// The exit code is 0 for no problem, 1 for a problem, and 2 when the kernel
/// refuses a read or when a write of the output fails. A reader that left does
/// not change the exit code.
#[cfg(target_os = "macos")]
fn check_now(interval: Span, watch: bool) -> ExitCode {
    let interval = Duration::from(interval);
    let mut sampler = match check::Sampler::start(Mac::new()) {
        Ok(sampler) => sampler,
        Err(error) => return failed(&error),
    };
    if watch {
        return check_watch(&mut sampler, interval);
    }
    match sampler.sample(interval) {
        Ok(result) => {
            let mut output = io::stdout().lock();
            if matches!(
                deliver(&mut output, &check::report(&result)),
                Delivery::Failed
            ) {
                return ExitCode::from(EXIT_ERROR);
            }
            if result.verdict.is_problem() {
                ExitCode::from(EXIT_PROBLEM)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => failed(&error),
    }
}

/// Prints one line for each interval.
///
/// The watch ends with the exit code 0 when the reader of its output left, and
/// with the exit code 2 when a read of the kernel or a write of the output
/// fails.
#[cfg(target_os = "macos")]
fn check_watch(sampler: &mut check::Sampler<Mac>, interval: Duration) -> ExitCode {
    let mut output = io::stdout().lock();
    loop {
        let result = match sampler.sample(interval) {
            Ok(result) => result,
            Err(error) => return failed(&error),
        };
        let clock = chrono::Local::now().format(CLOCK_FORMAT).to_string();
        match deliver(&mut output, &[check::watch_line(&result, &clock)]) {
            Delivery::Written => {}
            Delivery::ReaderLeft => return ExitCode::SUCCESS,
            Delivery::Failed => return ExitCode::from(EXIT_ERROR),
        }
    }
}

/// Shows the full-screen view until the person quits or a signal arrives.
///
/// The check for a terminal comes first, so a run with pipes starts no `top`.
/// The locals drop in the reverse order of their making: the session restores
/// the terminal first, then the sampler stops `top`.
#[cfg(target_os = "macos")]
fn tui(interval: Span) -> ExitCode {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!("{TUI_NEEDS_A_TERMINAL}");
        return ExitCode::from(EXIT_NOT_A_TERMINAL);
    }
    // A stop signal makes the view leave the same way that `q` does. The handler
    // only sets the flag. The loop reads the flag, and the session restores the
    // screen on the way out. A handler that restored the screen itself would
    // call functions that are not safe in a signal handler.
    let signalled = Arc::new(AtomicBool::new(false));
    if let Err(error) = stopsignals::register_flag(&signalled) {
        eprintln!("{TOOL}: {error}");
        return ExitCode::from(EXIT_ERROR);
    }
    let sampler = Sampler::spawn(Mac::new(), interval, Pid::new(std::process::id()));
    end_with_the_terminal(sampler.stopper());
    // The session erases the screen, restores the terminal on every exit, and
    // installs a panic hook that restores it too.
    let mut session = match altscreen::RatatuiSession::enter(altscreen::Options::default()) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("{TOOL}: cannot enter the alternate screen: {error}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    let result = view::run(
        session.terminal(),
        &mut TerminalEvents,
        sampler.updates(),
        &signalled,
        &SystemTime::now,
        &chrono::Local,
    );
    match result {
        // A draw fails when the terminal closes, and this loop can see that
        // before the thread of the terminal does. It is the same normal end.
        // A return drops the terminal of ratatui. That drop fails to show the
        // cursor, and its message to the closed terminal makes a panic. So the
        // process ends here, as it does in the thread.
        _ if terminal_is_gone() => {
            sampler.stopper().stop();
            std::process::exit(libc::EXIT_SUCCESS)
        }
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // The session has not dropped yet, so the screen is still the
            // alternate screen. Restore it before the message.
            drop(session);
            eprintln!("{TOOL}: {error}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

/// The time between two looks at the terminal of the view.
#[cfg(target_os = "macos")]
const TERMINAL_CHECK: Duration = Duration::from_secs(1);

/// Starts a thread that ends `faulte` when its terminal is gone. `sampler` stops
/// `top` first, so no `top` outlives the view.
///
/// The loop of the view cannot do this. A closed terminal wakes the read of
/// `crossterm`, and that read takes a read of no bytes as a reason to read
/// again. It never returns, so the loop never reads the flag of a hangup, and a
/// view whose parent set `SIGHUP` to ignore gets no hangup at all. The thread
/// ends the process with no restore, because no screen is left to restore.
///
/// The exit code is 0. A closed terminal is a normal end of the view, as a
/// hangup signal is.
#[cfg(target_os = "macos")]
fn end_with_the_terminal(sampler: Stopper) {
    std::thread::spawn(move || {
        while !terminal_is_gone() {
            std::thread::sleep(TERMINAL_CHECK);
        }
        sampler.stop();
        std::process::exit(libc::EXIT_SUCCESS);
    });
}

/// Tells whether the other end of the terminal on the standard input closed.
#[cfg(target_os = "macos")]
fn terminal_is_gone() -> bool {
    let mut input = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `input` is one valid, writable `pollfd` for the call, and a
    // timeout of zero does not wait. A call that fails leaves `revents` at zero.
    unsafe { libc::poll(&raw mut input, 1, 0) };
    input.revents & libc::POLLHUP != 0
}

/// Ranks the processes of this Mac and prints the ranking.
///
/// The header comes first, then a blank line, then the table. The table takes
/// the width that `COLUMNS` states, or the width of the window that it prints
/// into, or a default. A run through a pipe therefore stays bounded: a table
/// of no width is as wide as its widest cell, and one command line of this Mac
/// carries more than 3,000 characters.
#[cfg(target_os = "macos")]
fn rank(interval: Span, limit: usize) -> ExitCode {
    let observed = match observe(&Mac::new(), interval) {
        Ok(observed) => observed,
        Err(error) => return failed(&error),
    };
    for line in render::header(&observed.measurement()) {
        println!("{line}");
    }
    println!();
    println!(
        "{}",
        render::rows(
            &observed.ranking,
            &observed.ranking.rows,
            Some(limit),
            &observed.accounts,
            observed.now,
            Some(table_width()),
        )
    );
    ExitCode::SUCCESS
}

/// Stops the old idle Claude Code sessions of this Mac.
///
/// The order of the steps is the design, and every rule is in the library:
///
/// 1. One read of this Mac, the same read that the ranking makes. The plan
///    shows the same columns, and it judges the process table that the read
///    ranked.
/// 2. The plan, and the text of the plan on the standard output. A person
///    reads it before anything gets a signal.
/// 3. The decision, which the count of the candidates and the input make.
/// 4. The question, on the same line, and one line of the input as the answer.
/// 5. The stop sequence, and the report of what it did.
///
/// The exit code is 0 for a run that stopped every session that it signalled,
/// and for a run that stopped nothing because the person said so. It is 1 when
/// the plan names a session and no person can answer the question. It is 2
/// when a source of this Mac failed, and when the stop left a session that is
/// still the same process after `SIGKILL` or that `faulte` could not signal or
/// could not read again, because such a run did not do what the plan said that
/// it would do. [`stop::StopReport::did_what_the_plan_said`] holds that rule.
#[cfg(target_os = "macos")]
fn kill(interval: Span, rules: Rules) -> ExitCode {
    let machine = Mac::new();
    let observed = match observe(&machine, interval) {
        Ok(observed) => observed,
        Err(error) => return failed(&error),
    };
    let plan = plan::plan(&PlanInput {
        ranking: &observed.ranking,
        table: &observed.table,
        rules,
        faulte: Pid::new(std::process::id()),
        now: observed.now,
    });
    println!(
        "{}",
        render::plan(
            &plan,
            &observed.ranking,
            &observed.accounts,
            observed.now,
            Some(table_width()),
        )
    );
    match stop::decide(plan.candidates.len(), io::stdin().is_terminal()) {
        Decision::NothingToStop => {
            println!("{STOPS_NOTHING}");
            ExitCode::SUCCESS
        }
        Decision::NotATerminal => {
            eprintln!("{NOT_A_TERMINAL}");
            ExitCode::from(EXIT_NOT_A_TERMINAL)
        }
        Decision::Ask => ask_and_stop(&machine, &plan.candidates),
    }
}

/// Asks the question, reads one answer, and stops the sessions of
/// `candidates` when the answer confirms.
///
/// The question ends with a space and no line break, so the output must reach
/// the terminal before the read of the answer starts. A question that stays in
/// the buffer is a question that nobody read, and the answer to it would
/// confirm a stop that the person never saw.
#[cfg(target_os = "macos")]
fn ask_and_stop(machine: &Mac, candidates: &[Candidate]) -> ExitCode {
    print!("{}", render::question(candidates.len()));
    if io::stdout().flush().is_err() {
        eprintln!("{TOOL}: {NO_QUESTION}");
        return ExitCode::from(EXIT_ERROR);
    }
    let mut answer = String::new();
    // The end of the input and a read that failed are both no answer. A stop
    // is not reversible, so neither one confirms anything.
    let read = io::stdin().lock().read_line(&mut answer);
    let answer = match read {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(answer.as_str()),
    };
    if !stop::confirms(answer) {
        println!("{STOPPED_NOTHING}");
        return ExitCode::SUCCESS;
    }
    let report = stop::stop(
        machine,
        candidates,
        Timing {
            grace: GRACE,
            after_kill: AFTER_KILL,
            poll: POLL,
        },
    );
    println!("{}", render::stopped(&report));
    if report.did_what_the_plan_said() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(EXIT_ERROR)
    }
}

/// Prints `error` on the error output and gives the exit code of a source that
/// failed.
///
/// A ranking that is empty because a source failed looks the same as a Mac
/// that does nothing, and a plan that is empty for the same reason looks the
/// same as a Mac with no old session. Thus a failed source prints the reason
/// and ends the run.
#[cfg(target_os = "macos")]
fn failed(error: &MachineError) -> ExitCode {
    eprintln!("{TOOL}: {error}");
    ExitCode::from(EXIT_ERROR)
}

/// Gives the width that a table of this run takes.
///
/// `COLUMNS` wins, then the window that the output prints into, then a
/// default. The library holds that rule, and this function is the one place
/// that reads the two sources of it.
#[cfg(target_os = "macos")]
fn table_width() -> u16 {
    render::table_width(
        std::env::var(WIDTH_VARIABLE).ok().as_deref(),
        termsize::controlling_columns(),
    )
}

/// Says that `faulte` supports macOS only.
///
/// The fault sampler runs `/usr/bin/top` of macOS, and the counters of the
/// system come from `host_statistics64` of macOS. No other platform has them.
#[cfg(not(target_os = "macos"))]
fn run(_cli: Cli) -> ExitCode {
    eprintln!("{UNSUPPORTED_PLATFORM}");
    ExitCode::from(EXIT_UNSUPPORTED)
}
