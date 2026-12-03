// Stricter than the inherited `[workspace.lints]` set; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    reason = "WorktreeMatch keeps the Worktree prefix so a signature says which of the match outcomes it carries; the shorter name would save characters and cost clarity"
)]
#![allow(
    clippy::must_use_candidate,
    reason = "cwt is a binary with no external callers, so a dropped return value cannot surprise anyone outside this file; blanket #[must_use] would be attribute noise rather than a guard"
)]

use std::process::exit;
use std::time::Duration;

use buildinfo::version_string;
use clap::Parser;
use repowalker::find_repo_context;
use shellsetup::ShellIntegration;

mod ascent;
mod child;
mod family;
mod files;
mod pulls;
mod worktree;

use ascent::MAIN_BRANCH_NAMES;
use family::{Family, MainTarget, WorktreeMatch};

/// Exit codes for different error conditions.
mod exit_codes {
    /// Not in a git repository.
    pub const NOT_IN_REPO: i32 = 1;
    /// Git command failed to execute or returned an error.
    pub const GIT_COMMAND_ERROR: i32 = 2;
    /// The specified worktree was not found.
    pub const WORKTREE_NOT_FOUND: i32 = 3;
    /// Could not determine current worktree.
    pub const CURRENT_UNKNOWN: i32 = 4;
    /// Shell setup failed.
    pub const SHELL_SETUP_ERROR: i32 = 5;
    /// Multiple worktrees matched the search term.
    pub const MULTIPLE_MATCHES: i32 = 6;
}

/// Macro for printing error messages that respects quiet mode.
macro_rules! error {
    ($quiet:expr, $($arg:tt)*) => {
        if !$quiet {
            eprintln!($($arg)*);
        }
    };
}

/// Change to a different git worktree.
///
/// Lists every worktree of the repository and of the repositories inside it,
/// or navigates to a specific one. `--no-family` lists only the repository you
/// are standing in.
///
/// # Families of repositories
///
/// A repository that holds other repositories one level below it — a workspace
/// that tracks the map, with the real repositories checked out inside it — is a
/// family. `cwt` lists every worktree of every repository in the family, and
/// navigates to any of them by name.
///
/// # Pull requests
///
/// The list shows the number of each open pull request after its branch, for
/// example `[feature] #512`. `cwt` asks GitHub through `gh`. It sends one query
/// for each repository, up to 32 at a time, about the repository that `origin`
/// names. A repository with no GitHub `origin` shows no numbers. A machine
/// with no `gh` shows no numbers either. A query that fails or is slow shows
/// no numbers and gives one warning, and `--quiet` removes the warning.
/// `CWT_PR_TIMEOUT` sets the time limit in seconds, and the default is 3.
/// Moving to a worktree never asks GitHub.
///
/// # Changed files
///
/// The list shows the state of the files of each worktree at the end of its
/// row, for example `[feature] #512 !1 ●2 ○1 ?3`:
///
/// - `!N`: N files with a merge conflict
/// - `●N`: N files with staged changes that are not committed
/// - `○N`: N files with unstaged changes
/// - `?N`: N untracked files or directories
///
/// A mark with a count of 0 does not show. A row shows `status unknown` when
/// `cwt` cannot read the state of its worktree, and one warning gives the
/// cause. `--quiet` removes the warning. `CWT_STATUS_TIMEOUT` sets the time
/// limit in seconds, and the default is 5. Moving to a worktree never runs
/// `git status`.
///
/// # Usage
///
/// ```sh
/// cwt           # Show list of worktrees with current highlighted
/// cwt -f        # Go to next worktree (wraps around)
/// cwt -p        # Go to previous worktree (wraps around)
/// cwt -m        # Go to the main worktree, or up a level when you are at its root
/// cwt NAME      # Go to worktree by directory name or branch name
/// cwt TEXT      # Go to worktree by case-insensitive substring match on branch
/// cwt REPO:NAME # Go to a worktree of one repository in the family
/// ```
///
/// # Shell Integration
///
/// Add this to your ~/.bashrc or ~/.zshrc:
///
/// ```sh
/// function wt() {
///     if [ $# -eq 0 ]; then
///         cwt
///     else
///         local target=$(cwt "$@")
///         if [ $? -eq 0 ] && [ -n "$target" ]; then
///             cd "$target"
///         fi
///     fi
/// }
///
/// alias wtf='wt -f'  # Next worktree
/// alias wtb='wt -p'  # Previous worktree (back)
/// alias wtm='wt --main'  # Main worktree, or a level up when you are at its root
/// ```
///
/// # Exit Codes
///
/// - 0: Success
/// - 1: Not in a git repository
/// - 2: Git command error
/// - 3: Worktree not found
/// - 4: Could not determine current worktree (for -f/-p)
/// - 5: Shell setup failed
/// - 6: Multiple worktrees matched (need more specific search term)
#[derive(Parser)]
#[command(name = "cwt")]
#[command(about = "Change to a different git worktree")]
#[command(version = version_string!())]
// Without this, clap folds the long help into one paragraph and the code blocks
// below come out as a single run-on line.
#[command(verbatim_doc_comment)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a distinct CLI flag clap fills in; grouping them into an enum would hide the flags from the derive"
)]
struct Cli {
    /// Go to the next worktree (wraps around).
    #[arg(short = 'f', long, conflicts_with_all = ["prev", "main", "target", "shell_setup"])]
    forward: bool,

    /// Go to the previous worktree (wraps around).
    #[arg(short = 'p', long, conflicts_with_all = ["forward", "main", "target", "shell_setup"])]
    prev: bool,

    /// Go to the main worktree.
    ///
    /// The main worktree is the one on branch `main`, or the one on branch `master` when
    /// no worktree is on `main`. The branch name must match exactly.
    ///
    /// From anywhere below a worktree — a subdirectory of the main worktree included —
    /// this takes you to the top of that repository's main worktree.
    ///
    /// When the directory you are in is the main worktree itself, this goes up a level
    /// instead. It goes to the main worktree of the repository that holds yours, and it
    /// repeats that climb for each level above. A repository on the way with no main
    /// worktree is stepped over.
    ///
    /// In a repository whose git directory is detached from its work tree — a `yadm`
    /// repository of dotfiles — git names the git directory itself as the main worktree.
    /// That path ends in `.git`, and it is the path this flag takes you to and the path
    /// the listing shows. Every `cwt` command works there.
    #[arg(short = 'm', long, verbatim_doc_comment, conflicts_with_all = ["forward", "prev", "target", "shell_setup"])]
    main: bool,

    /// Worktree to switch to (directory name, branch name, or branch substring).
    ///
    /// Matches in order: exact directory name, exact branch name, then case-insensitive
    /// substring on branch names. If multiple branches match, lists them and exits.
    ///
    /// Prefix a repository name to search one repository of the family, for
    /// example `REPO:feature-x`. Part of the name is enough, and a bare `REPO:`
    /// selects that repository's main worktree.
    ///
    /// A repository whose directory name belongs to another repository of the
    /// family — a parent that holds a child named after itself — is named by
    /// the path that leads to it instead, the way the listing heads it:
    /// `PARENT/REPO:feature-x`.
    #[arg(conflicts_with_all = ["forward", "prev", "main", "shell_setup"], verbatim_doc_comment)]
    target: Option<String>,

    /// Add shell integration to your shell config. Adds these commands:
    ///
    ///     wt [target]  - List worktrees or change to one
    ///     wtf          - Next worktree (forward)
    ///     wtb          - Previous worktree (back)
    ///     wtm          - Main worktree, or a level up when you are at its root
    #[arg(long, verbatim_doc_comment, conflicts_with_all = ["forward", "prev", "main", "target"])]
    shell_setup: bool,

    /// List only the repository you are standing in, not the whole family.
    ///
    /// Set `CWT_NO_FAMILY` to any value other than 0 to make this the default.
    #[arg(long, verbatim_doc_comment, conflicts_with = "shell_setup")]
    no_family: bool,

    /// Suppress error messages.
    #[arg(short, long)]
    quiet: bool,
}

/// Lists every worktree of the family to stderr, one `  name [branch]` a line.
///
/// Both the "not found" and the "no main worktree" errors end with this list,
/// so the format lives here and not at either call site.
///
/// The list follows an error, so it obeys quiet mode.
fn print_available(family: &Family, quiet: bool) {
    error!(quiet, "Available worktrees:");
    for label in family.labels() {
        error!(quiet, "  {}", label);
    }
}

/// Formats `names` as a quoted alternation: `'main' or 'master'`.
///
/// The missing-main-worktree error is built from [`MAIN_BRANCH_NAMES`] through
/// this function, so a name added to the constant cannot leave the message
/// naming a shorter list than the search actually tried.
fn quoted_branch_alternatives(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// Prints the list of worktrees, with the pull request numbers and the file
/// state of each one.
///
/// This is the only function that asks GitHub and runs `git status`. The `wt`
/// function waits for the path that the other modes print, so they do neither.
fn print_listing(family: &Family, quiet: bool) {
    let (pull_limit, pull_warning) = PR_TIME_LIMIT.read();
    if let Some(warning) = pull_warning {
        error!(quiet, "Warning: {}", warning);
    }
    let (status_limit, status_warning) = STATUS_TIME_LIMIT.read();
    if let Some(warning) = status_warning {
        error!(quiet, "Warning: {}", warning);
    }
    // The two kinds of work wait on child programs, so they run at the same
    // time. The listing then costs the slower one and not the sum.
    let (pulls, files) = std::thread::scope(|scope| {
        let files = scope.spawn(|| family.file_states(status_limit));
        let pulls = family.open_pull_requests(pull_limit);
        let files = files
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (pulls, files)
    });
    for warning in pulls.warnings().chain(files.warnings()) {
        error!(quiet, "Warning: {}", warning);
    }
    print!("{}", family.render(&pulls, &files));
}

/// The environment variable that makes `--no-family` the default.
const NO_FAMILY_ENV: &str = "CWT_NO_FAMILY";

/// True when the environment asks `cwt` to stay inside one repository.
///
/// An unset or empty variable is not a choice, and `0` is the choice not to.
fn no_family_in_env() -> bool {
    match std::env::var(NO_FAMILY_ENV) {
        Ok(value) => !value.is_empty() && value != "0",
        Err(_) => false,
    }
}

/// A time limit in seconds that an environment variable can change.
struct TimeLimit {
    /// The environment variable.
    variable: &'static str,
    /// The limit when the variable is not set, is empty, or holds a bad value.
    default: Duration,
}

/// The time limit of the pull request queries.
///
/// The queries of one wave run in parallel, so the limit bounds the whole wave
/// and not each repository.
const PR_TIME_LIMIT: TimeLimit = TimeLimit {
    variable: "CWT_PR_TIMEOUT",
    default: Duration::from_secs(3),
};

/// The time limit of the reads of the file state.
///
/// The reads of one wave run in parallel, so the limit bounds the whole wave
/// and not each worktree.
const STATUS_TIME_LIMIT: TimeLimit = TimeLimit {
    variable: "CWT_STATUS_TIMEOUT",
    default: Duration::from_secs(5),
};

impl TimeLimit {
    /// Reads the time limit from the environment.
    ///
    /// Returns the limit and, when the variable holds a bad value, one warning
    /// line without the `Warning: ` prefix. An unset or empty variable is not a
    /// choice, so it gives the default and no warning.
    fn read(&self) -> (Duration, Option<String>) {
        let value = std::env::var_os(self.variable);
        let value = value.as_ref().map(|value| value.to_string_lossy());
        self.read_from(value.as_deref())
    }

    /// The rules of [`TimeLimit::read`], with the value as a parameter so a
    /// test does not touch the environment of the process.
    fn read_from(&self, value: Option<&str>) -> (Duration, Option<String>) {
        let variable = self.variable;
        let default = self.default;
        match value {
            None | Some("") => (default, None),
            Some(value) => match parse_seconds(value) {
                Some(limit) => (limit, None),
                None => (
                    default,
                    Some(format!(
                        "{variable}={value:?} is not a number of seconds greater than 0. The limit stays at {default:?}"
                    )),
                ),
            },
        }
    }
}

/// Reads a time limit in seconds. Decimals are allowed.
///
/// Returns `None` for text that is not a number, for a number that a `Duration`
/// cannot hold, and for a number that gives a `Duration` of zero.
fn parse_seconds(value: &str) -> Option<Duration> {
    let seconds = value.trim().parse().ok()?;
    let limit = Duration::try_from_secs_f64(seconds).ok()?;
    (!limit.is_zero()).then_some(limit)
}

/// The shell code to add to shell config files.
const SHELL_CODE: &str = r#"
function wt() {
    if [ $# -eq 0 ]; then
        # No args: show list interactively
        cwt
    else
        local target
        target=$(cwt "$@")
        local exit_code=$?
        if [ $exit_code -eq 0 ] && [ -n "$target" ] && [ -d "$target" ]; then
            cd "$target"
        else
            [ -n "$target" ] && echo "$target"
            return $exit_code
        fi
    fi
}

# Quick navigation aliases
alias wtf='wt -f'  # Next worktree
alias wtb='wt -p'  # Previous worktree (back)
alias wtm='wt --main'  # Main worktree, or a level up when you are at its root
"#;

/// Sets up shell integration by adding the wt function to the user's shell config.
fn setup_shell_integration() -> Result<(), shellsetup::ShellSetupError> {
    let integration = ShellIntegration::new("cwt", "Change Worktree", SHELL_CODE)
        .with_command("wt", "List worktrees or change to one")
        .with_command("wtf", "Next worktree")
        .with_command("wtb", "Previous worktree (back)")
        .with_command(
            "wtm",
            "Main worktree, or a level up when you are at its root",
        )
        // Old installations ended with this alias (before end marker was added)
        .with_old_end_marker("alias wtb='wt -p'");

    integration.setup()
}

fn main() {
    let cli = Cli::parse();

    // Handle shell setup (doesn't require being in a git repo)
    if cli.shell_setup {
        match setup_shell_integration() {
            Ok(()) => exit(0),
            Err(e) => {
                eprintln!("Error: {e}");
                exit(exit_codes::SHELL_SETUP_ERROR);
            }
        }
    }

    // Find the checkout the user stands in. Git answers this, rather than a
    // walk up the file system for a `.git` entry, because a repository whose
    // git directory is detached from its work tree has no such entry anywhere.
    // `cwt` navigates and never deletes, so git's answer is the right one here.
    let Some(context) = find_repo_context() else {
        error!(cli.quiet, "Error: Not in a git repository");
        exit(exit_codes::NOT_IN_REPO);
    };
    let repo_root = context.checkout();

    // Collect the family: this repository, and any repository beside it
    let scan_children = !cli.no_family && !no_family_in_env();
    let family = match Family::discover(repo_root, scan_children) {
        Ok(family) => family,
        Err(e) => {
            error!(cli.quiet, "Error getting worktrees: {}", e);
            exit(exit_codes::GIT_COMMAND_ERROR);
        }
    };

    for warning in family.warnings() {
        error!(cli.quiet, "Warning: skipped {}", warning);
    }

    if family.is_empty() {
        error!(cli.quiet, "No worktrees found");
        exit(exit_codes::GIT_COMMAND_ERROR);
    }

    // Handle different modes
    if cli.forward {
        let Some(index) = family.next() else {
            error!(cli.quiet, "Error: Could not determine current worktree");
            exit(exit_codes::CURRENT_UNKNOWN);
        };
        println!("{}", family.path(index).display());
    } else if cli.prev {
        let Some(index) = family.previous() else {
            error!(cli.quiet, "Error: Could not determine current worktree");
            exit(exit_codes::CURRENT_UNKNOWN);
        };
        println!("{}", family.path(index).display());
    } else if cli.main {
        // Main worktree: branch main, or branch master when there is no main.
        // Standing at it — in its top directory, not merely somewhere inside
        // it — is a request to go up a level instead, so the directory the user
        // is in decides, not the worktree that holds them. A current directory
        // that cannot be read falls back to the empty path, which is at no
        // worktree, so `--main` goes to the main worktree rather than climbing
        // out of one by accident.
        let here = std::env::current_dir().unwrap_or_default();
        match family.main_worktree(&here) {
            MainTarget::Worktree(path) => println!("{}", path.display()),
            MainTarget::NoMainBranch => {
                error!(
                    cli.quiet,
                    "Error: No worktree is on branch {}",
                    quoted_branch_alternatives(&MAIN_BRANCH_NAMES)
                );
                print_available(&family, cli.quiet);
                exit(exit_codes::WORKTREE_NOT_FOUND);
            }
            MainTarget::AtTheTop(home) => {
                // No worktree listing follows this one. The worktrees of this
                // repository are not candidates: the user is standing in the
                // main one, and asked for what is above it.
                error!(
                    cli.quiet,
                    "Error: No repository above {} has a main worktree",
                    home.display()
                );
                exit(exit_codes::WORKTREE_NOT_FOUND);
            }
        }
    } else if let Some(name) = &cli.target {
        match family.find(name) {
            WorktreeMatch::Single(index) => {
                println!("{}", family.path(index).display());
            }
            WorktreeMatch::Multiple(indices) => {
                error!(
                    cli.quiet,
                    "Error: Multiple worktrees match '{}'. Be more specific:", name
                );
                for index in indices {
                    error!(cli.quiet, "  {}", family.label(index));
                }
                exit(exit_codes::MULTIPLE_MATCHES);
            }
            WorktreeMatch::None => {
                error!(cli.quiet, "Error: Worktree '{}' not found", name);
                print_available(&family, cli.quiet);
                exit(exit_codes::WORKTREE_NOT_FOUND);
            }
        }
    } else {
        print_listing(&family, cli.quiet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The tests of the main-worktree search live beside the search itself: the
    // branch-name ranking, the pick of a main worktree out of a list, and the
    // climb out of one are tested in the ascent module; the choice of which
    // worktree of a family answers `--main` is tested in the family module.

    #[test]
    fn test_quoted_branch_alternatives_quotes_a_single_name() {
        assert_eq!(quoted_branch_alternatives(&["main"]), "'main'");
    }

    #[test]
    fn test_quoted_branch_alternatives_joins_two_names() {
        assert_eq!(
            quoted_branch_alternatives(&["main", "master"]),
            "'main' or 'master'"
        );
    }

    #[test]
    fn test_quoted_branch_alternatives_joins_three_names() {
        // This is the assertion that proves the arity coupling is gone. The old
        // message read MAIN_BRANCH_NAMES[0] and [1] by index, so a third name
        // would be searched for and never named. The formatter must render
        // every name it is given, whatever the length of the slice.
        assert_eq!(
            quoted_branch_alternatives(&["main", "master", "trunk"]),
            "'main' or 'master' or 'trunk'"
        );
    }

    #[test]
    fn test_quoted_branch_alternatives_renders_the_branch_constant() {
        // Ties the formatter to the constant the not-found message is built
        // from, so the user-facing text stays what it has always been.
        assert_eq!(
            quoted_branch_alternatives(&MAIN_BRANCH_NAMES),
            "'main' or 'master'"
        );
    }

    #[test]
    fn test_main_flag_parses() {
        let long = Cli::try_parse_from(["cwt", "--main"]).expect("--main must parse");
        assert!(long.main);

        let short = Cli::try_parse_from(["cwt", "-m"]).expect("-m must parse");
        assert!(short.main);

        let absent = Cli::try_parse_from(["cwt"]).expect("no arguments must parse");
        assert!(!absent.main);
    }

    #[test]
    fn test_main_flag_conflicts_with_other_modes() {
        // --main selects a worktree, so it cannot combine with the other selectors.
        for args in [
            vec!["cwt", "--main", "feature"],
            vec!["cwt", "--main", "-f"],
            vec!["cwt", "--main", "-p"],
            vec!["cwt", "--main", "--shell-setup"],
        ] {
            assert!(
                Cli::try_parse_from(&args).is_err(),
                "{args:?} must be rejected"
            );
        }
    }

    #[test]
    fn test_parse_seconds_accepts_whole_and_decimal_seconds() {
        assert_eq!(parse_seconds("3"), Some(Duration::from_secs(3)));
        assert_eq!(parse_seconds("10"), Some(Duration::from_secs(10)));
        assert_eq!(parse_seconds("0.5"), Some(Duration::from_millis(500)));
        assert_eq!(parse_seconds(" 2 \n"), Some(Duration::from_secs(2)));
    }

    #[test]
    fn test_parse_seconds_refuses_what_is_not_a_positive_finite_number() {
        for value in ["0", "-1", "1e-12", "abc", "", "inf", "NaN", "1e30"] {
            assert_eq!(parse_seconds(value), None, "{value:?} must be refused");
        }
    }

    #[test]
    fn test_pr_time_limit_uses_the_default_for_an_unset_or_empty_variable() {
        assert_eq!(PR_TIME_LIMIT.read_from(None), (PR_TIME_LIMIT.default, None));
        assert_eq!(
            PR_TIME_LIMIT.read_from(Some("")),
            (PR_TIME_LIMIT.default, None)
        );
    }

    #[test]
    fn test_pr_time_limit_uses_a_valid_value_without_a_warning() {
        assert_eq!(
            PR_TIME_LIMIT.read_from(Some("0.5")),
            (Duration::from_millis(500), None)
        );
    }

    #[test]
    fn test_pr_time_limit_warns_in_one_line_for_a_bad_value() {
        let (limit, warning) = PR_TIME_LIMIT.read_from(Some("abc"));
        assert_eq!(limit, PR_TIME_LIMIT.default);
        let warning = warning.expect("a bad value must give a warning");
        assert!(warning.contains(PR_TIME_LIMIT.variable) && warning.contains("\"abc\""));
        assert_eq!(warning.lines().count(), 1);
    }

    #[test]
    fn test_shell_code_contains_wtm() {
        // wtm goes through --main so that it finds master in a repository
        // that has no main branch.
        assert!(SHELL_CODE.contains("alias wtm='wt --main'"));
    }
}
