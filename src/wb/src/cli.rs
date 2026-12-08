//! The command line of `wb`.

use buildinfo::version_string;
use clap::{Args, Parser};

use crate::limit::{parse_cores, parse_percent, Cores};
use crate::name::{parse_name, ProcessName};

/// The one-line description that `--help` shows.
const ABOUT: &str =
    "Whoa, Buddy! Holds the combined CPU use of all processes of one name to a limit (macOS only)";

/// The short help of `--allow-system`.
const ALLOW_SYSTEM_HELP: &str = "Let wb limit a system process: an Apple platform binary, a process of a system account (uid below 500), or a process on the protected list. --help shows the list.";

/// Builds the long help of `--allow-system`: the short text, the protected
/// list, and the rules that the flag does not lift. The list comes from
/// [`crate::rules::PROTECTED_NAMES`], thus the help and the rule cannot differ.
fn allow_system_long_help() -> String {
    format!(
        "{ALLOW_SYSTEM_HELP}\n\nThe protected list: {}.\n\nwb still never touches pid 0 and pid 1, \
         wb itself, its guardian, its ancestors, a process of another user when wb does not run \
         as root, a stopped process, and a job of an interactive shell.",
        crate::rules::PROTECTED_NAMES.join(", ")
    )
}

/// The usage lines: the limit, the status, and the release.
const USAGE: &str = "wb <NAME> <--cores <CORES>|--percent <PERCENT>> [--dry-run] [--allow-system]\n       wb --status\n       wb --release [NAME]";

/// The command line: `wb <NAME> (-c <CORES> | -p <PERCENT>) [--dry-run]`,
/// `wb --status`, or `wb --release [NAME]`.
#[derive(Debug, Parser)]
#[command(name = "wb", version = version_string!(), about = ABOUT, override_usage = USAGE)]
pub struct Cli {
    /// The exact name of the processes, as `top` shows it. At most 31
    /// bytes, because macOS keeps no more of the name of a process.
    #[arg(value_name = "NAME", value_parser = parse_name, required_unless_present_any = ["status", "release", "guardian"])]
    pub name: Option<ProcessName>,

    /// The limit, in cores or in percent.
    #[command(flatten)]
    limit: LimitArgs,

    /// Measure and show the CPU use, and send no signal.
    #[arg(long)]
    pub dry_run: bool,

    /// Stop after this number of seconds, as after Ctrl-C. The tests give
    /// each run a bound, so a test that fails leaves no wb that runs.
    #[arg(
        long,
        hide = true,
        value_name = "SECONDS",
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    exit_after: Option<u64>,

    /// Lifts the three rules that protect system processes.
    #[arg(
        long,
        conflicts_with_all = ["status", "release", "guardian"],
        help = ALLOW_SYSTEM_HELP,
        long_help = allow_system_long_help()
    )]
    pub allow_system: bool,

    /// Show each limit of wb: each run, the processes that it stopped, and
    /// the processes that it skipped.
    #[arg(
        long,
        conflicts_with_all = ["name", "dry_run", "cores", "percent", "exit_after", "guardian"]
    )]
    pub status: bool,

    /// Undo each limit of wb: stop each live run, and resume each process
    /// that a gone wb left stopped. With a NAME, only the runs of that name.
    #[arg(
        long,
        conflicts_with_all = ["dry_run", "cores", "percent", "exit_after", "status", "guardian"]
    )]
    pub release: bool,

    /// The directory of the run files, for the tests.
    #[arg(long, hide = true, value_name = "DIR")]
    state_dir: Option<std::path::PathBuf>,

    /// The directory of the run files of root, for the tests.
    #[arg(long, hide = true, value_name = "DIR")]
    system_state_dir: Option<std::path::PathBuf>,

    /// Run as the guardian of the run file `RUN_FILE`: wait for the end of
    /// standard input, then release that run file. `wb` starts the guardian
    /// with a pipe on its standard input, thus the end of input means that
    /// `wb` ended.
    #[arg(
        long,
        hide = true,
        value_name = "RUN_FILE",
        conflicts_with_all = ["name", "dry_run", "cores", "percent", "exit_after", "status", "release", "state_dir", "system_state_dir"]
    )]
    guardian: Option<std::path::PathBuf>,
}

/// The two ways to give the limit. Exactly one is necessary, except with
/// `--status` or `--release`.
#[derive(Debug, Args)]
#[group(multiple = false)]
struct LimitArgs {
    /// The limit in cores: 1 is one core, and 0.5 is half of one core.
    #[arg(
        short,
        long,
        value_name = "CORES",
        value_parser = parse_cores,
        allow_negative_numbers = true,
        required_unless_present_any = ["status", "release", "guardian", "percent"]
    )]
    cores: Option<Cores>,

    /// The limit in percent, as `top` counts it: 150 is 1.5 cores.
    #[arg(
        short,
        long,
        value_name = "PERCENT",
        value_parser = parse_percent,
        allow_negative_numbers = true,
        required_unless_present_any = ["status", "release", "guardian", "cores"]
    )]
    percent: Option<Cores>,
}

impl Cli {
    /// Gives the time after which `wb` stops by itself, from the hidden
    /// `--exit-after`.
    #[must_use]
    pub fn exit_after(&self) -> Option<std::time::Duration> {
        self.exit_after.map(std::time::Duration::from_secs)
    }

    /// Gives the directory of the run files: the value of the hidden
    /// `--state-dir`, else the default directory. Gives `None` when the
    /// command line gives none and the user has no home directory.
    #[must_use]
    pub fn state_dir(&self) -> Option<std::path::PathBuf> {
        self.state_dir
            .clone()
            .or_else(crate::ledger::default_state_dir)
    }

    /// Gives the directory of the run files of root: the value of the hidden
    /// `--system-state-dir`, else the system directory.
    #[must_use]
    pub fn system_state_dir(&self) -> std::path::PathBuf {
        self.system_state_dir
            .clone()
            .unwrap_or_else(crate::ledger::system_state_dir)
    }

    /// Gives the run file that the hidden `--guardian` names.
    #[must_use]
    pub fn guardian(&self) -> Option<&std::path::Path> {
        self.guardian.as_deref()
    }

    /// Gives the limit that the command line gave.
    ///
    /// The two flags make exactly one of them necessary, except with
    /// `--status` or `--release`. Thus a command line that clap accepted gives
    /// `Some` unless it is `--status` or `--release`.
    #[must_use]
    pub fn limit(&self) -> Option<Cores> {
        self.limit.cores.or(self.limit.percent)
    }
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use clap::Parser;

    use super::Cli;
    use crate::name::ProcessName;

    /// Parses `args` after the name of the program.
    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("wb").chain(args.iter().copied()))
    }

    /// Gives the kind of the error that `args` gives.
    fn error_kind(args: &[&str]) -> ErrorKind {
        parse(args)
            .map(|cli| format!("{cli:?}"))
            .expect_err("the command line is refused")
            .kind()
    }

    #[test]
    fn dash_c_gives_cores() {
        let cli = parse(&["node", "-c", "1", "--dry-run"]).expect("a valid command line");
        assert_eq!(
            cli.name.as_ref().map(ProcessName::as_bytes),
            Some(&b"node"[..])
        );
        assert_eq!(cli.limit().map(|limit| limit.get()), Some(1.0));
        assert!(cli.dry_run);
    }

    #[test]
    fn dash_p_gives_percent_as_top_counts_it() {
        let cli = parse(&["node", "-p", "150", "--dry-run"]).expect("a valid command line");
        assert_eq!(cli.limit().map(|limit| limit.get()), Some(1.5));
    }

    #[test]
    fn the_long_flags_work() {
        let cli = parse(&["node", "--cores", "2", "--dry-run"]).expect("--cores");
        assert_eq!(cli.limit().map(|limit| limit.get()), Some(2.0));
        let cli = parse(&["node", "--percent", "50", "--dry-run"]).expect("--percent");
        assert_eq!(cli.limit().map(|limit| limit.get()), Some(0.5));
    }

    #[test]
    fn each_invalid_value_is_a_usage_error() {
        for (flag, value) in [
            ("-c", "0"),
            ("-c", "-1"),
            ("-c", "nan"),
            ("-c", "inf"),
            ("-c", "one"),
            ("-p", "0"),
            ("-p", "-150"),
            ("-p", "NaN"),
            ("-p", "infinity"),
        ] {
            assert_eq!(
                error_kind(&["node", flag, value, "--dry-run"]),
                ErrorKind::ValueValidation,
                "{flag} {value}"
            );
        }
    }

    #[test]
    fn both_flags_are_a_usage_error() {
        assert_eq!(
            error_kind(&["node", "-c", "1", "-p", "100", "--dry-run"]),
            ErrorKind::ArgumentConflict
        );
    }

    #[test]
    fn no_limit_is_a_usage_error() {
        assert_eq!(
            error_kind(&["node", "--dry-run"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn with_no_dry_run_flag_wb_limits() {
        let cli = parse(&["node", "-c", "1"]).expect("a valid command line");
        assert!(!cli.dry_run);
        assert_eq!(cli.limit().map(|limit| limit.get()), Some(1.0));
        assert_eq!(cli.exit_after(), None);
    }

    #[test]
    fn exit_after_takes_whole_seconds_above_zero() {
        let cli = parse(&["node", "-c", "1", "--exit-after", "5"]).expect("a valid command line");
        assert_eq!(cli.exit_after(), Some(std::time::Duration::from_secs(5)));
        let cli = parse(&["node", "-p", "50", "--dry-run", "--exit-after", "1"])
            .expect("the dry run takes it too");
        assert_eq!(cli.exit_after(), Some(std::time::Duration::from_secs(1)));
        for value in ["0", "1.5", "soon"] {
            assert_eq!(
                error_kind(&["node", "-c", "1", "--exit-after", value]),
                ErrorKind::ValueValidation,
                "{value}"
            );
        }
    }

    #[test]
    fn the_help_does_not_show_exit_after() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("--dry-run"), "{help}");
        assert!(!help.contains("exit-after"), "{help}");
    }

    #[test]
    fn an_empty_name_and_a_name_over_31_bytes_are_usage_errors() {
        assert_eq!(
            error_kind(&["", "-c", "1", "--dry-run"]),
            ErrorKind::ValueValidation
        );
        let long = "n".repeat(32);
        assert_eq!(
            error_kind(&[&long, "-c", "1", "--dry-run"]),
            ErrorKind::ValueValidation
        );
    }

    #[test]
    fn status_alone_is_a_valid_command_line() {
        let cli = parse(&["--status"]).expect("--status");
        assert!(cli.status);
        assert!(cli.name.is_none());
        assert_eq!(cli.limit(), None);
        let cli = parse(&["--status", "--state-dir", "/x"]).expect("--status with a directory");
        assert!(cli.status);
        assert_eq!(cli.state_dir(), Some(std::path::PathBuf::from("/x")));
    }

    #[test]
    fn state_dir_gives_the_value_or_the_default() {
        let cli = parse(&["node", "-c", "1", "--state-dir", "/some/dir"]).expect("a valid line");
        assert_eq!(cli.state_dir(), Some(std::path::PathBuf::from("/some/dir")));
        let cli = parse(&["node", "-c", "1"]).expect("a valid line");
        assert_eq!(cli.state_dir(), crate::ledger::default_state_dir());
        assert!(!cli.status);
    }

    #[test]
    fn status_refuses_each_other_argument() {
        for args in [
            &["--status", "node"][..],
            &["--status", "-c", "1"],
            &["--status", "-p", "50"],
            &["--status", "--dry-run"],
            &["--status", "--exit-after", "5"],
        ] {
            assert_eq!(error_kind(args), ErrorKind::ArgumentConflict, "{args:?}");
        }
    }

    #[test]
    fn without_status_the_name_and_a_limit_stay_necessary() {
        for args in [&["node", "--dry-run"][..], &["-c", "1"], &[]] {
            assert_eq!(
                error_kind(args),
                ErrorKind::MissingRequiredArgument,
                "{args:?}"
            );
        }
        assert_eq!(
            error_kind(&["node", "-c", "1", "-p", "50"]),
            ErrorKind::ArgumentConflict
        );
    }

    #[test]
    fn the_help_shows_status_and_hides_state_dir_and_the_usage_keeps_the_name() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("--status"), "{help}");
        assert!(!help.contains("state-dir"), "{help}");
        assert!(help.contains("wb <NAME>"), "{help}");
        assert!(help.contains("wb --status"), "{help}");
    }

    #[test]
    fn release_alone_is_a_valid_command_line() {
        let cli = parse(&["--release"]).expect("--release");
        assert!(cli.release);
        assert!(cli.name.is_none());
        assert_eq!(cli.limit(), None);
        assert!(!cli.status);
    }

    #[test]
    fn release_takes_an_optional_name() {
        let cli = parse(&["--release", "node"]).expect("--release with a name");
        assert!(cli.release);
        assert_eq!(
            cli.name.as_ref().map(ProcessName::as_bytes),
            Some(&b"node"[..])
        );
        let cli = parse(&["--release", "--", "-x"]).expect("--release with a dash name");
        assert_eq!(
            cli.name.as_ref().map(ProcessName::as_bytes),
            Some(&b"-x"[..])
        );
    }

    #[test]
    fn release_takes_the_hidden_state_directory() {
        let cli = parse(&["--release", "--state-dir", "/x"]).expect("--release with a directory");
        assert!(cli.release);
        assert_eq!(cli.state_dir(), Some(std::path::PathBuf::from("/x")));
    }

    #[test]
    fn release_refuses_a_limit_and_each_other_mode() {
        for args in [
            &["--release", "-c", "1"][..],
            &["--release", "-p", "50"],
            &["--release", "--dry-run"],
            &["--release", "--exit-after", "5"],
            &["--release", "--status"],
            &["--status", "--release"],
            &["node", "-c", "1", "--release"],
        ] {
            assert_eq!(error_kind(args), ErrorKind::ArgumentConflict, "{args:?}");
        }
    }

    #[test]
    fn release_refuses_an_empty_name() {
        assert_eq!(error_kind(&["--release", ""]), ErrorKind::ValueValidation);
    }

    #[test]
    fn the_help_shows_release_and_its_usage_line() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("--release"), "{help}");
        assert!(help.contains("wb --release [NAME]"), "{help}");
    }

    #[test]
    fn the_guardian_flag_alone_is_a_valid_command_line() {
        let cli = parse(&["--guardian", "/x/y.jsonl"]).expect("--guardian with a run file");
        assert_eq!(cli.guardian(), Some(std::path::Path::new("/x/y.jsonl")));
        assert_eq!(cli.limit(), None);
        assert!(cli.name.is_none());
    }

    #[test]
    fn the_guardian_flag_refuses_each_other_argument() {
        for args in [
            &["--guardian", "/x", "name", "-c", "1"][..],
            &["--guardian", "/x", "--status"],
            &["--guardian", "/x", "--release"],
            &["--guardian", "/x", "--dry-run"],
            &["--guardian", "/x", "--state-dir", "/s"],
            &["--guardian", "/x", "--system-state-dir", "/s"],
        ] {
            assert_eq!(error_kind(args), ErrorKind::ArgumentConflict, "{args:?}");
        }
    }

    #[test]
    fn the_help_does_not_show_the_guardian() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("--release"), "{help}");
        assert!(!help.contains("--guardian"), "{help}");
    }

    #[test]
    fn allow_system_parses_with_a_name_and_a_limit() {
        for args in [
            &["node", "-c", "1", "--allow-system"][..],
            &["node", "-c", "1", "--dry-run", "--allow-system"],
        ] {
            let cli = parse(args).expect("a valid command line");
            assert!(cli.allow_system, "{args:?}");
        }
        let cli = parse(&["node", "-c", "1"]).expect("a valid command line");
        assert!(!cli.allow_system);
    }

    #[test]
    fn allow_system_refuses_status_release_and_guardian() {
        for args in [
            &["--allow-system", "--status"][..],
            &["--allow-system", "--release"],
            &["--allow-system", "--guardian", "/x"],
        ] {
            assert_eq!(error_kind(args), ErrorKind::ArgumentConflict, "{args:?}");
        }
    }

    #[test]
    fn the_long_help_shows_the_protected_list_and_the_short_help_the_flag() {
        use clap::CommandFactory;
        let long = Cli::command().render_long_help().to_string();
        assert!(long.contains("--allow-system"), "{long}");
        assert!(long.contains("[--allow-system]"), "{long}");
        for name in crate::rules::PROTECTED_NAMES {
            assert!(long.contains(name), "the long help gives {name}: {long}");
        }
        let short = Cli::command().render_help().to_string();
        assert!(short.contains("--allow-system"), "{short}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_cli_accepts_the_flag_that_the_guardian_module_gives() {
        let cli = parse(&[crate::guardian::GUARDIAN_FLAG, "/x/y.jsonl"])
            .expect("the guardian flag of the module");
        assert!(cli.guardian().is_some());
    }

    #[test]
    fn the_system_state_directory_goes_with_a_limit_status_and_release() {
        let path = Some(std::path::PathBuf::from("/sys"));
        for args in [
            &["n", "-c", "1", "--system-state-dir", "/sys"][..],
            &["--status", "--system-state-dir", "/sys"],
            &["--release", "--system-state-dir", "/sys"],
        ] {
            let cli = parse(args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
            assert_eq!(cli.system_state_dir, path, "{args:?}");
        }
    }

    #[test]
    fn the_system_state_directory_gives_the_value_or_the_default() {
        let cli = parse(&["n", "-c", "1", "--system-state-dir", "/sys"]).expect("a limit");
        assert_eq!(cli.system_state_dir(), std::path::PathBuf::from("/sys"));
        let cli = parse(&["n", "-c", "1"]).expect("a limit");
        assert_eq!(cli.system_state_dir(), crate::ledger::system_state_dir());
    }

    #[test]
    fn the_help_does_not_show_the_system_state_directory() {
        use clap::CommandFactory;
        let long = Cli::command().render_long_help().to_string();
        let short = Cli::command().render_help().to_string();
        assert!(!long.contains("system-state-dir"), "{long}");
        assert!(!short.contains("system-state-dir"), "{short}");
    }
}
