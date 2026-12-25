//! Opening the pull request or the issue of the branch, from watch mode.
//!
//! The `G` key of watch mode runs up to two commands in the user's own
//! interactive shell. The command of the pull request runs first. Where it
//! fails, the command of the issue runs, so a branch with no pull request
//! still opens its issue. Each command is usually a shell function, so only a
//! shell can find it and only a shell can run it. [`crate::shell`] asks the
//! shell both questions, and it starts each child — for this key and for every
//! other key that runs a command the user supplies.
//!
//! What is here is what belongs to `G` alone: the variables that name its
//! commands, the names they fall back on, the order of the steps, how long a
//! press gets, and the words a finished press leaves under the frame.

use std::ffi::OsStr;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::shell::{cannot_run_line, run_until, Ended, Ran, ShellCommand};

/// The variable that holds the command `G` runs second, where the first step fails.
///
/// The value is a whole command line, so it can carry arguments. See
/// [`ShellCommand`] for what gsw does with each part of it.
pub(crate) const ISSUE_COMMAND_ENV: &str = "GSW_ISSUE_COMMAND";

/// The command `G` runs second when the environment names none.
///
/// This repository ships no `ggs`. It is a shell function that the user
/// supplies, and it is the default here because it is the name that the plans
/// of this repository are written with. [`ISSUE_COMMAND_ENV`] names a
/// different one.
pub(crate) const DEFAULT_ISSUE_COMMAND: &str = "ggs";

/// The variable that holds the command `G` runs first.
///
/// The value is a whole command line, as the value of [`ISSUE_COMMAND_ENV`] is.
pub(crate) const PR_COMMAND_ENV: &str = "GSW_PR_COMMAND";

/// The command `G` runs first when the environment names none.
///
/// Like [`DEFAULT_ISSUE_COMMAND`], this repository ships no `ggsp`. It is a
/// shell function that the user supplies. [`PR_COMMAND_ENV`] names a different
/// one.
pub(crate) const DEFAULT_PR_COMMAND: &str = "ggsp";

/// One of the two pages that `G` can open, in the order a press tries them.
///
/// Each page has its own command, its own variable, and its own probe. The
/// type holds every difference between them, so code that works on both pages
/// loops over [`Page::ALL`] and names neither page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// The pull request of the branch. A press tries it first.
    PullRequest,
    /// The issue of the branch. A press tries it where the first step fails.
    Issue,
}

impl Page {
    /// Every page, in the order a press tries them.
    pub(crate) const ALL: [Self; 2] = [Self::PullRequest, Self::Issue];

    /// The variable that holds the command of this page.
    pub(crate) fn env(self) -> &'static str {
        match self {
            Self::PullRequest => PR_COMMAND_ENV,
            Self::Issue => ISSUE_COMMAND_ENV,
        }
    }

    /// The command of this page when the environment names none.
    pub(crate) fn default_command(self) -> &'static str {
        match self {
            Self::PullRequest => DEFAULT_PR_COMMAND,
            Self::Issue => DEFAULT_ISSUE_COMMAND,
        }
    }
}

/// The commands that one press of `G` runs, in the order it runs them.
///
/// The command of the pull request comes first, and the command of the issue
/// comes second. A press always has one command at least, because a key with
/// no command is unbound — so the first command is a field and not an
/// `Option`, and [`Steps::new`] is the one door in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Steps {
    /// The command that runs first.
    first: ShellCommand,
    /// The command that runs where the first one fails, if there is one.
    then: Option<ShellCommand>,
}

impl Steps {
    /// The steps of a press, from the command of the pull request and the
    /// command of the issue that the probes found.
    ///
    /// `None` where the probes found neither command, which is a key with
    /// nothing behind it.
    pub(crate) fn new(
        pull_request: Option<ShellCommand>,
        issue: Option<ShellCommand>,
    ) -> Option<Self> {
        match (pull_request, issue) {
            (Some(first), then) => Some(Self { first, then }),
            (None, Some(first)) => Some(Self { first, then: None }),
            (None, None) => None,
        }
    }

    /// The names of the commands, in the order a press runs them: `ggsp, then
    /// ggs`, or `ggs` alone.
    ///
    /// This is what the notice on a remote shell says, so the user reads each
    /// command that the second press can run before they press.
    pub(crate) fn describe(&self) -> String {
        match &self.then {
            Some(then) => format!("{}, then {}", self.first.name(), then.name()),
            None => self.first.name().to_string(),
        }
    }
}

/// What a finished press of `G` leaves under the frame.
///
/// `None` is a run that worked. The browser is the answer, and a monitor that
/// also posted a line would spend a row of the frame saying what the user is
/// already looking at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IssueOutcome {
    message: Option<String>,
}

impl IssueOutcome {
    /// The outcome of a press that opened a page.
    ///
    /// It says nothing, because the browser is the answer.
    pub(crate) const fn opened() -> Self {
        Self { message: None }
    }

    /// The outcome of a step of `name` that failed. The step wrote `lines`
    /// and ended the way `status` reads. [`crate::shell::failure_line`] holds
    /// the words.
    pub(crate) fn failed(name: &str, lines: &[String], status: &str) -> Self {
        Self {
            message: Some(crate::shell::failure_line(name, lines, status)),
        }
    }

    /// The outcome of a run of `name` that `lines` came from and that was
    /// still running at `deadline`. [`crate::shell::unfinished_line`] holds
    /// the words.
    pub(crate) fn unfinished(name: &str, lines: &[String], deadline: Duration) -> Self {
        Self {
            message: Some(crate::shell::unfinished_line(name, lines, deadline)),
        }
    }

    /// The message to put under the frame, or `None` where the run says
    /// nothing.
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

/// How long a run waits for the command to finish.
///
/// The probe asks a shell a question it answers out of memory, so
/// [`crate::shell::PROBE_DEADLINE`] is small. A run is the user's own work:
/// `gh` asks a server about the issue, and the browser that opens the page
/// takes a moment of its own. So this number is much larger.
///
/// Sixty seconds is the trade. A shorter deadline reports a slow fetch over a
/// slow network as a run that stopped, which is a lie about a run that goes on
/// to open the page. A longer one holds the key: one run at a time is the
/// rule, so the key means nothing while a run is open, and a user reads a key
/// that does nothing as a key with nothing behind it. Sixty seconds is longer
/// than a slow fetch and shorter than a session.
pub(crate) const RUN_DEADLINE: Duration = Duration::from_secs(60);

/// Run `steps` in `workdir` and report what to say about them.
///
/// Blocking: the caller runs it on a thread of its own.
pub(crate) fn run(shell: &OsStr, steps: &Steps, workdir: &Path) -> IssueOutcome {
    run_in(shell, steps, workdir, &std::env::temp_dir(), RUN_DEADLINE)
}

/// Run `steps` in `workdir`, with the two files of each run in `scratch`, and
/// stop waiting after `deadline`. [`press`] holds the rules of the steps.
fn run_in(
    shell: &OsStr,
    steps: &Steps,
    workdir: &Path,
    scratch: &Path,
    deadline: Duration,
) -> IssueOutcome {
    press(steps, deadline, Instant::now, |command, wait| {
        run_step(shell, command, workdir, scratch, wait, deadline)
    })
}

/// Run `steps` with `run_step`, which gets the command of a step and the
/// longest time to wait for it. `now` reads the clock.
///
/// The steps run in order, and these four rules decide what a step means:
///
/// 1. **One press keeps one deadline.** Each step gets what is left of
///    `deadline`. Where nothing is left, the next step still starts, with a
///    wait of zero, and it reports "still running" at once.
/// 2. A step that exits 0 completes the press. The outcome has no message,
///    and later steps do not run.
/// 3. A step that exits non-zero, or that cannot start, hands the press to
///    the next step. After the last step, the outcome is the outcome of the
///    last step that ran. The words of an earlier step never reach the
///    message.
/// 4. A step that is still running at the deadline ends the press. The next
///    step does not start, because two commands that open a page at the same
///    time are worse than one command that is slow. The message names that step and
///    the whole deadline of the press.
fn press(
    steps: &Steps,
    deadline: Duration,
    now: impl Fn() -> Instant,
    mut run_step: impl FnMut(&ShellCommand, Duration) -> StepEnd,
) -> IssueOutcome {
    let started = now();
    // `saturating_sub` stops at zero. A step that starts with nothing left
    // waits for zero, so it reports "still running" at once.
    let left = || deadline.saturating_sub(now().saturating_duration_since(started));
    let mut last = match run_step(&steps.first, left()) {
        StepEnd::Opened => return IssueOutcome::opened(),
        StepEnd::Failed(outcome) => outcome,
        StepEnd::StillRunning(outcome) => return outcome,
    };
    if let Some(then) = &steps.then {
        match run_step(then, left()) {
            StepEnd::Opened => return IssueOutcome::opened(),
            StepEnd::Failed(outcome) | StepEnd::StillRunning(outcome) => last = outcome,
        }
    }
    last
}

/// How one step of a press ended.
enum StepEnd {
    /// The command exited 0, so the page is open.
    Opened,
    /// The command exited non-zero, or it could not start. The outcome holds
    /// what to say if no later step opens the page.
    Failed(IssueOutcome),
    /// The command was still running at the deadline. The outcome holds the
    /// timeout, and the press ends here.
    StillRunning(IssueOutcome),
}

/// Run `command` in `workdir`, with the two files of the run in `scratch`, and
/// stop waiting after `wait`.
///
/// `deadline` is the deadline of the whole press. A step that is still running
/// names it in the message, and not the time that was left to it.
///
/// [`run_until`] holds the rules of the run, including why gsw kills nothing
/// at the deadline. [`step_end`] maps how the run ended to the end of a step.
fn run_step(
    shell: &OsStr,
    command: &ShellCommand,
    workdir: &Path,
    scratch: &Path,
    wait: Duration,
    deadline: Duration,
) -> StepEnd {
    step_end(
        command.name(),
        run_until(shell, command, workdir, scratch, wait),
        deadline,
    )
}

/// The end of a step of `name`, from how its run `ran`. This function maps how
/// the run ended to the end of a step.
///
/// `deadline` is the deadline of the whole press, which a step that is still
/// running names in its message.
fn step_end(name: &str, ran: std::io::Result<Ran>, deadline: Duration) -> StepEnd {
    match ran {
        Ok(Ran {
            ended: Ended::Exited(status),
            ..
        }) if status.success() => StepEnd::Opened,
        Ok(Ran {
            ended: Ended::Exited(status),
            lines,
        }) => StepEnd::Failed(IssueOutcome::failed(name, &lines, &status.to_string())),
        // A command that said why before it stopped answering is worth
        // showing, and the timeout is worth saying either way.
        Ok(Ran {
            ended: Ended::StillRunning,
            lines,
        }) => StepEnd::StillRunning(IssueOutcome::unfinished(name, &lines, deadline)),
        Err(error) => StepEnd::Failed(IssueOutcome {
            message: Some(cannot_run_line(name, &error)),
        }),
    }
}

#[cfg(test)]
mod outcome_tests {
    use super::*;

    /// The lines of `text`, the way the runner splits what a child wrote.
    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    #[test]
    fn a_run_that_worked_says_nothing() {
        // The browser is the answer.
        let outcome = IssueOutcome::opened();
        assert_eq!(outcome.message(), None);
    }

    #[test]
    fn a_run_that_failed_says_the_last_line_the_child_wrote() {
        // `ggs` refuses on a branch that names no issue, and that refusal is
        // the whole reason the key did nothing.
        let outcome = IssueOutcome::failed(
            "ggs",
            &lines("looking\nbranch main names no issue\n"),
            "exit status: 2",
        );
        assert_eq!(outcome.message(), Some("branch main names no issue"));
    }

    #[test]
    fn a_run_that_failed_ignores_the_empty_lines_after_its_last_word() {
        let outcome = IssueOutcome::failed("ggs", &lines("no issue\n\n   \n"), "exit: 2");
        assert_eq!(outcome.message(), Some("no issue"));
    }

    #[test]
    fn a_run_that_failed_in_silence_names_the_exit_status() {
        // A blank row under the frame reads as success.
        let outcome = IssueOutcome::failed("ggs", &[], "exit status: 2");
        assert_eq!(outcome.message(), Some("ggs failed (exit status: 2)"));
    }
}

#[cfg(all(test, unix))]
mod run_tests {
    use super::*;
    use crate::shell::stub_shell::{
        alive, entries_of, kill_now, StubShell, GAVE_UP_WITHIN, QUIET_HANG,
    };
    use crate::shell::{run_command, start_run};
    use std::sync::mpsc::channel;
    use std::time::Instant;

    /// The steps of a press that found the default issue command alone,
    /// which is what every test here runs.
    fn default_steps() -> Steps {
        let command =
            ShellCommand::new(None, DEFAULT_ISSUE_COMMAND).expect("the default names a command");
        Steps::new(None, Some(command)).expect("one command is a step")
    }

    /// The press of two steps: the pull request command, then the issue
    /// command.
    fn two_steps() -> Steps {
        let pull_request =
            ShellCommand::new(None, DEFAULT_PR_COMMAND).expect("the default names a command");
        let issue =
            ShellCommand::new(None, DEFAULT_ISSUE_COMMAND).expect("the default names a command");
        Steps::new(Some(pull_request), Some(issue)).expect("two commands are steps")
    }

    #[test]
    fn a_run_that_cannot_start_says_why() {
        // A shell that is gone must not look like an unbound key. A press that
        // does nothing and says nothing reads as a key that is not bound, so
        // the run says that it could not start.
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("no-such-shell");
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(missing.as_os_str(), &default_steps(), workdir.path());
        let message = outcome.message();
        let expected = format!("cannot run {DEFAULT_ISSUE_COMMAND}: ");
        assert!(
            message.is_some_and(|m| m.starts_with(&expected)),
            "got {message:?}"
        );
    }

    /// The steps that ran, in order, out of every argument the stub recorded.
    fn steps_run(runs: &str) -> Vec<&str> {
        runs.lines()
            .filter(|line| *line == DEFAULT_PR_COMMAND || *line == DEFAULT_ISSUE_COMMAND)
            .collect()
    }

    #[test]
    fn a_failed_pull_request_command_hands_the_press_to_the_issue_command() {
        let stub = StubShell::new(
            "case \"$2\" in\n  ggsp) echo 'no pull request for this branch' >&2; exit 1 ;;\n  *) exit 0 ;;\nesac",
        );
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(stub.as_shell(), &two_steps(), workdir.path());
        assert_eq!(
            outcome.message(),
            None,
            "the issue command opened the page, so the words of the first step must not show",
        );
        assert_eq!(
            steps_run(&stub.runs()),
            [DEFAULT_PR_COMMAND, DEFAULT_ISSUE_COMMAND],
            "the pull request command runs first and the issue command after it",
        );
        let cwds: Vec<_> = stub
            .cwds()
            .iter()
            .map(|dir| std::fs::canonicalize(dir).expect("resolve the path"))
            .collect();
        let expected = std::fs::canonicalize(workdir.path()).expect("resolve the path");
        assert_eq!(
            cwds,
            [expected.clone(), expected],
            "both steps run in the work tree",
        );
    }

    #[test]
    fn a_pull_request_command_still_running_at_the_deadline_starts_no_second_step() {
        let deadline = Duration::from_secs(4);
        let mut ran = Vec::new();
        let outcome = press(&two_steps(), deadline, Instant::now, |command, _| {
            ran.push(command.name().to_owned());
            StepEnd::StillRunning(IssueOutcome::unfinished(command.name(), &[], deadline))
        });
        assert_eq!(
            ran,
            [DEFAULT_PR_COMMAND],
            "a step that is still running must not hand the press to the next step",
        );
        assert_eq!(outcome.message(), Some("ggsp has not finished after 4s"));
    }

    /// The waits that [`press`] gives to the two steps of a press, when the
    /// first step takes `first_takes` and fails. The test owns the clock, so
    /// no step runs and no time passes.
    fn waits_of_two_steps(deadline: Duration, first_takes: Duration) -> Vec<Duration> {
        let clock = std::cell::Cell::new(Instant::now());
        let mut waits = Vec::new();
        let outcome = press(
            &two_steps(),
            deadline,
            || clock.get(),
            |command, wait| {
                waits.push(wait);
                clock.set(clock.get() + first_takes);
                StepEnd::Failed(IssueOutcome::failed(command.name(), &[], "exit status: 1"))
            },
        );
        assert_eq!(outcome.message(), Some("ggs failed (exit status: 1)"));
        waits
    }

    #[test]
    fn the_two_steps_share_one_deadline() {
        let deadline = Duration::from_secs(4);
        assert_eq!(
            waits_of_two_steps(deadline, Duration::from_secs(1)),
            [deadline, Duration::from_secs(3)],
            "the second step gets what the first step left of the deadline",
        );
    }

    #[test]
    fn a_step_that_starts_with_nothing_left_gets_a_wait_of_zero() {
        let deadline = Duration::from_secs(4);
        assert_eq!(
            waits_of_two_steps(deadline, Duration::from_secs(5)),
            [deadline, Duration::ZERO],
        );
    }

    #[test]
    fn a_second_step_that_hangs_names_the_deadline_of_the_press() {
        // The first step used the whole deadline, so the second step gets a wait
        // of zero. The message must name the deadline and not that wait.
        let stub = StubShell::hanging();
        let workdir = tempfile::tempdir().expect("tempdir");
        let scratch = tempfile::tempdir().expect("tempdir");
        let command =
            ShellCommand::new(None, DEFAULT_ISSUE_COMMAND).expect("the default names a command");
        let end = run_step(
            stub.as_shell(),
            &command,
            workdir.path(),
            scratch.path(),
            Duration::ZERO,
            Duration::from_secs(4),
        );
        kill_now(stub.wait_for_pid());
        let StepEnd::StillRunning(outcome) = end else {
            panic!("a step that hangs is still running at its deadline");
        };
        assert_eq!(outcome.message(), Some("ggs has not finished after 4s"));
    }

    #[test]
    fn a_pull_request_command_that_opens_the_page_runs_no_issue_command() {
        let stub = StubShell::answering(0);
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(stub.as_shell(), &two_steps(), workdir.path());
        assert_eq!(outcome.message(), None, "the browser is the answer");
        assert_eq!(
            steps_run(&stub.runs()),
            [DEFAULT_PR_COMMAND],
            "a step that exits 0 completes the press",
        );
    }

    #[test]
    fn when_both_steps_fail_the_row_shows_the_last_line_of_the_issue_command() {
        let stub = StubShell::new(
            "case \"$2\" in\n  ggsp) echo 'no pull request for this branch' >&2; exit 1 ;;\n  *) echo 'branch main names no issue' >&2; exit 2 ;;\nesac",
        );
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(stub.as_shell(), &two_steps(), workdir.path());
        assert_eq!(outcome.message(), Some("branch main names no issue"));
    }

    #[test]
    fn when_the_issue_command_fails_in_silence_the_row_names_it_and_not_the_first_step() {
        let stub = StubShell::new(
            "case \"$2\" in\n  ggsp) echo 'no pull request for this branch' >&2; exit 1 ;;\n  *) exit 2 ;;\nesac",
        );
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(stub.as_shell(), &two_steps(), workdir.path());
        assert_eq!(outcome.message(), Some("ggs failed (exit status: 2)"));
    }

    #[test]
    fn a_run_that_worked_leaves_no_message() {
        let stub = StubShell::answering(0);
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(stub.as_shell(), &default_steps(), workdir.path());
        assert_eq!(outcome.message(), None, "the browser is the answer");
        let runs = stub.runs();
        assert!(
            runs.contains("-ic"),
            "the run must be interactive, or the shell has no functions: {runs:?}",
        );
    }

    #[test]
    fn a_run_that_failed_puts_what_the_child_said_under_the_frame() {
        let stub = StubShell::new("echo 'branch main names no issue' >&2\nexit 2");
        let workdir = tempfile::tempdir().expect("tempdir");
        let outcome = run(stub.as_shell(), &default_steps(), workdir.path());
        assert_eq!(
            outcome.message(),
            Some("branch main names no issue"),
            "a refusal must reach the screen",
        );
    }

    #[test]
    fn a_run_that_never_finishes_reports_the_timeout() {
        // One run at a time is the rule, so a run that never ends holds the
        // key for the life of the session. Silence is the state the design
        // keeps for a command that does not exist, so a user cannot tell a
        // stuck run from an unbound key. The bound below only catches a hang.
        let stub = StubShell::hanging();
        let workdir = tempfile::tempdir().expect("tempdir");
        let scratch = tempfile::tempdir().expect("tempdir");
        let started = Instant::now();
        let outcome = run_in(
            stub.as_shell(),
            &default_steps(),
            workdir.path(),
            scratch.path(),
            QUIET_HANG,
        );
        assert!(
            started.elapsed() < GAVE_UP_WITHIN,
            "the run must give up at its deadline rather than wait for the command",
        );
        let message = outcome
            .message()
            .expect("a run that never finishes must say so");
        assert!(
            message.contains("ggs"),
            "the message must name the command: {message:?}",
        );
        assert!(
            message.contains("has not finished"),
            "the message must name the timeout: {message:?}",
        );
        kill_now(stub.wait_for_pid());
    }

    #[test]
    fn a_run_that_never_finishes_carries_what_the_command_said_first() {
        // A command that says why and then hangs is worth reading. The two
        // files hold those words, and the deadline reads them where they are.
        let stub = StubShell::hanging_after_saying("waiting for the server");
        let workdir = tempfile::tempdir().expect("tempdir");
        let scratch = tempfile::tempdir().expect("tempdir");
        let command =
            ShellCommand::new(None, DEFAULT_ISSUE_COMMAND).expect("the default names a command");
        let run = start_run(
            run_command(stub.as_shell(), &command, workdir.path()),
            scratch.path(),
        )
        .expect("start the run");
        // The stub writes its words before its process ID, thus the words are
        // in the file before the wait of zero starts.
        let pid = stub.wait_for_pid();
        let end = step_end(
            command.name(),
            run.collect(Duration::ZERO),
            Duration::from_secs(4),
        );
        kill_now(pid);
        let StepEnd::StillRunning(outcome) = end else {
            panic!("a step that hangs is still running at its deadline");
        };
        assert_eq!(
            outcome.message(),
            Some("ggs has not finished after 4s: waiting for the server"),
            "the words the command wrote before it hung must reach the screen, after the timeout",
        );
    }

    #[test]
    fn a_run_that_never_finishes_leaves_the_command_running() {
        // gsw stops waiting. It does not stop the command. The probe's child
        // is gsw's own question, so gsw kills that one, but this child is the
        // user's own command — a command that holds a browser in the
        // foreground is the usual shape, and killing it closes the page the
        // user asked for.
        let stub = StubShell::hanging();
        let workdir = tempfile::tempdir().expect("tempdir");
        let scratch = tempfile::tempdir().expect("tempdir");
        let _ = run_in(
            stub.as_shell(),
            &default_steps(),
            workdir.path(),
            scratch.path(),
            QUIET_HANG,
        );
        let pid = stub.wait_for_pid();
        assert!(
            alive(pid),
            "the run must leave the user's own command running, and {pid} is gone",
        );
        kill_now(pid);
    }

    #[test]
    fn no_file_of_a_run_keeps_a_name_while_the_run_is_in_flight_or_after_it() {
        // **A quit during a run kills the thread of that run where it stands,
        // and a thread that dies runs no destructor.** So a file that still
        // carries a name stays in the temporary directory for good. The base
        // update holds the same rule, and this holds it for `G`.
        //
        // The directory is this test's own, so what it reads is the two files
        // of this run and nothing else on the machine.
        let stub = StubShell::saying_then_waiting_for_a_gate("looking up the issue");
        let workdir = tempfile::tempdir().expect("tempdir");
        let scratch = tempfile::tempdir().expect("tempdir");
        let shell = stub.as_shell().to_os_string();
        let dir = workdir.path().to_path_buf();
        let scratch_path = scratch.path().to_path_buf();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let outcome = run_in(&shell, &default_steps(), &dir, &scratch_path, RUN_DEADLINE);
            let _ = tx.send(outcome);
        });

        // A record of the run says the child is running, so the two files of
        // this run exist by now.
        let started = stub.wait_for_a_run();
        let in_flight = entries_of(scratch.path());
        // The gate is opened before the assertions, so the stub ends whatever
        // this test does next.
        stub.open_gate();
        assert!(started, "the stub never started, so no run was in flight");
        assert!(
            in_flight.is_empty(),
            "a file of a run in flight keeps a name, so a quit leaves it behind for good: \
             {in_flight:?}",
        );

        let outcome = rx
            .recv_timeout(GAVE_UP_WITHIN)
            .expect("the run must end once the gate is open");
        assert_eq!(
            outcome.message(),
            None,
            "the stub exits 0 once the gate is open",
        );
        let afterwards = entries_of(scratch.path());
        assert!(
            afterwards.is_empty(),
            "no file may outlive the run: {afterwards:?}",
        );
    }
}
