//! The command line of lg, and the action that it asks for.
//!
//! clap checks each rule that it can state. One rule needs a second step:
//! under `--stop`, `--name` and `--pid` conflict, but clap cannot state a
//! conflict that depends on another flag. [`Cli::action`] checks it.

use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser, Subcommand};

use crate::exit_code;
use crate::ids::{Cores, Pid, RequestName, Timeout};

/// The command line of `lg`.
#[derive(Parser, Debug)]
#[command(
    name = "lg",
    version = buildinfo::version_string!(),
    about = "Runs the max of all CPU load requests on the machine, not their sum",
    after_help = exit_code::help_section(),
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    /// The number of busy threads that the request asks for
    #[arg(short = 'c', long, value_name = "N")]
    cores: Option<Cores>,
    /// The name of the request. Without it, the name is the watched PID.
    #[arg(long, value_name = "NAME")]
    name: Option<RequestName>,
    /// The PID to watch. When that process ends, lg removes the request.
    #[arg(long, value_name = "PID")]
    pid: Option<Pid>,
    /// The seconds before the request ends. The default is 300.
    #[arg(long, value_name = "SECONDS")]
    timeout: Option<Timeout>,
    /// Remove a request. With no other option, remove the request of the
    /// parent PID.
    #[arg(long, conflicts_with_all = ["cores", "timeout", "json"])]
    stop: bool,
    /// With --stop: remove all requests of all users
    #[arg(long, requires = "stop", conflicts_with_all = ["name", "pid"])]
    all: bool,
    /// Print the list of requests as JSON
    #[arg(long, conflicts_with_all = ["cores", "name", "pid", "timeout", "stop", "all"])]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

/// The hidden subcommands. A user never types them.
#[derive(Subcommand, Debug)]
enum Command {
    /// Run the daemon. The first `lg` that finds no daemon starts it.
    #[command(hide = true)]
    Daemon {
        /// The directory of the lock file and the sockets
        #[arg(long, value_name = "DIR")]
        dir: PathBuf,
    },
}

/// The arguments of a call that sets a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetArgs {
    /// The name that the caller gave.
    pub name: Option<RequestName>,
    /// The count of busy threads that the caller gave.
    pub cores: Option<Cores>,
    /// The PID that the caller gave.
    pub pid: Option<Pid>,
    /// The timeout that the caller gave.
    pub timeout: Option<Timeout>,
}

/// A set call after the default name and the default watch are known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSet {
    /// The name of the request.
    pub name: RequestName,
    /// The count of busy threads, when the caller gave it.
    pub cores: Option<Cores>,
    /// The PID to watch, or none.
    pub pid: Option<Pid>,
    /// The timeout, when the caller gave it.
    pub timeout: Option<Timeout>,
}

impl SetArgs {
    /// Fills in the name and the watched PID.
    ///
    /// With no name, the name is the PID that the caller gave, or `parent`,
    /// and lg watches that same PID. With a name, lg watches the PID that the
    /// caller gave, or no process.
    #[must_use]
    pub fn resolve(self, parent: Pid) -> ResolvedSet {
        let (name, pid) = match self.name {
            Some(name) => (name, self.pid),
            None => {
                let watched = self.pid.unwrap_or(parent);
                (RequestName::of_pid(watched), Some(watched))
            }
        };
        ResolvedSet {
            name,
            cores: self.cores,
            pid,
            timeout: self.timeout,
        }
    }
}

/// The request that a `--stop` call removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopTarget {
    /// The request with this name.
    Name(RequestName),
    /// The request that is named after this PID.
    Pid(Pid),
    /// The request that is named after the parent PID.
    Parent,
}

impl StopTarget {
    /// Gives the name of the request to remove.
    #[must_use]
    pub fn resolve(self, parent: Pid) -> RequestName {
        match self {
            Self::Name(name) => name,
            Self::Pid(pid) => RequestName::of_pid(pid),
            Self::Parent => RequestName::of_pid(parent),
        }
    }
}

/// What the caller asks lg to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Print the list of requests.
    List {
        /// Print JSON, not text.
        json: bool,
    },
    /// Set or update a request.
    Set(SetArgs),
    /// Remove one request.
    Stop(StopTarget),
    /// Remove all requests of all users.
    StopAll,
    /// Run the daemon.
    Daemon {
        /// The directory of the lock file and the sockets.
        dir: PathBuf,
    },
}

impl Cli {
    /// Gives the action that the command line asks for.
    ///
    /// # Errors
    ///
    /// Returns a clap usage error (exit code 2 after [`clap::Error::exit`])
    /// when `--stop` has both `--name` and `--pid`.
    pub fn action(&self) -> Result<Action, clap::Error> {
        if let Some(Command::Daemon { dir }) = &self.command {
            return Ok(Action::Daemon { dir: dir.clone() });
        }
        if self.stop {
            return self.stop_action();
        }
        if self.json {
            return Ok(Action::List { json: true });
        }
        if self.cores.is_none()
            && self.name.is_none()
            && self.pid.is_none()
            && self.timeout.is_none()
        {
            return Ok(Action::List { json: false });
        }
        Ok(Action::Set(SetArgs {
            name: self.name.clone(),
            cores: self.cores,
            pid: self.pid,
            timeout: self.timeout,
        }))
    }

    /// Gives the action of a call that has `--stop`.
    fn stop_action(&self) -> Result<Action, clap::Error> {
        if self.all {
            return Ok(Action::StopAll);
        }
        match (&self.name, self.pid) {
            (Some(_), Some(_)) => Err(Self::command().error(
                ErrorKind::ArgumentConflict,
                "the argument '--name <NAME>' cannot be used with '--pid <PID>' when '--stop' is given",
            )),
            (Some(name), None) => Ok(Action::Stop(StopTarget::Name(name.clone()))),
            (None, Some(pid)) => Ok(Action::Stop(StopTarget::Pid(pid))),
            (None, None) => Ok(Action::Stop(StopTarget::Parent)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("lg").chain(args.iter().copied()))
    }

    fn action(args: &[&str]) -> Action {
        parse(args).unwrap().action().unwrap()
    }

    fn name(text: &str) -> RequestName {
        text.parse().unwrap()
    }

    fn pid(raw: i32) -> Pid {
        Pid::new(raw).unwrap()
    }

    fn usage_error(args: &[&str]) -> ErrorKind {
        match parse(args) {
            Err(error) => error.kind(),
            Ok(cli) => cli.action().unwrap_err().kind(),
        }
    }

    #[test]
    fn no_argument_lists_the_requests() {
        assert_eq!(action(&[]), Action::List { json: false });
    }

    #[test]
    fn json_lists_the_requests_as_json() {
        assert_eq!(action(&["--json"]), Action::List { json: true });
    }

    #[test]
    fn cores_set_a_request_with_the_default_name() {
        assert_eq!(
            action(&["-c", "4"]),
            Action::Set(SetArgs {
                name: None,
                cores: Cores::new(4),
                pid: None,
                timeout: None,
            })
        );
    }

    #[test]
    fn each_option_of_a_set_call_reaches_the_arguments() {
        assert_eq!(
            action(&[
                "--cores",
                "2",
                "--name",
                "bench",
                "--pid",
                "77",
                "--timeout",
                "30"
            ]),
            Action::Set(SetArgs {
                name: Some(name("bench")),
                cores: Cores::new(2),
                pid: Some(pid(77)),
                timeout: Timeout::new(30),
            })
        );
    }

    #[test]
    fn a_name_alone_updates_a_request() {
        assert_eq!(
            action(&["--name", "bench"]),
            Action::Set(SetArgs {
                name: Some(name("bench")),
                cores: None,
                pid: None,
                timeout: None,
            })
        );
    }

    #[test]
    fn a_pid_alone_and_a_timeout_alone_are_set_calls() {
        assert!(matches!(action(&["--pid", "5"]), Action::Set(_)));
        assert!(matches!(action(&["--timeout", "5"]), Action::Set(_)));
    }

    #[test]
    fn stop_alone_stops_the_request_of_the_parent() {
        assert_eq!(action(&["--stop"]), Action::Stop(StopTarget::Parent));
    }

    #[test]
    fn stop_with_a_name_or_a_pid_has_that_target() {
        assert_eq!(
            action(&["--stop", "--name", "bench"]),
            Action::Stop(StopTarget::Name(name("bench")))
        );
        assert_eq!(
            action(&["--stop", "--pid", "9"]),
            Action::Stop(StopTarget::Pid(pid(9)))
        );
    }

    #[test]
    fn stop_all_stops_every_request() {
        assert_eq!(action(&["--stop", "--all"]), Action::StopAll);
    }

    #[test]
    fn the_hidden_daemon_command_takes_a_directory() {
        assert_eq!(
            action(&["daemon", "--dir", "/tmp/x"]),
            Action::Daemon {
                dir: PathBuf::from("/tmp/x")
            }
        );
        assert!(parse(&["daemon"]).is_err());
    }

    #[test]
    fn the_daemon_command_is_hidden_from_the_help() {
        let help = Cli::command().render_help().to_string();
        assert!(!help.contains("daemon"), "{help}");
    }

    #[test]
    fn a_value_that_is_not_valid_is_a_usage_error() {
        for args in [
            &["-c", "0"][..],
            &["--timeout", "0"],
            &["--pid", "0"],
            &["--pid", "-1"],
            &["--name", ""],
            &["--name", "a b"],
            &["-c", "x"],
        ] {
            assert!(parse(args).is_err(), "{args:?} must fail");
        }
    }

    #[test]
    fn a_name_of_many_characters_parses() {
        let long = "é".repeat(64);
        assert!(parse(&["--name", &long]).is_ok());
        let too_long = "é".repeat(65);
        assert!(parse(&["--name", &too_long]).is_err());
    }

    #[test]
    fn each_conflict_is_a_usage_error() {
        for args in [
            &["--all"][..],
            &["--json", "-c", "1"],
            &["--json", "--stop"],
            &["--json", "--name", "x"],
            &["--stop", "-c", "1"],
            &["--stop", "--timeout", "5"],
            &["--stop", "--all", "--name", "x"],
            &["--stop", "--all", "--pid", "1"],
        ] {
            assert!(parse(args).is_err(), "{args:?} must fail");
        }
    }

    #[test]
    fn stop_with_a_name_and_a_pid_is_a_conflict_that_action_finds() {
        assert_eq!(
            usage_error(&["--stop", "--name", "x", "--pid", "1"]),
            ErrorKind::ArgumentConflict
        );
    }

    #[test]
    fn a_set_call_without_a_name_uses_the_parent_as_name_and_watch() {
        let args = SetArgs {
            name: None,
            cores: Cores::new(1),
            pid: None,
            timeout: None,
        };
        let resolved = args.resolve(pid(100));
        assert_eq!(resolved.name, name("100"));
        assert_eq!(resolved.pid, Some(pid(100)));
        assert_eq!(resolved.cores, Cores::new(1));
    }

    #[test]
    fn a_set_call_with_only_a_pid_uses_that_pid_as_name_and_watch() {
        let args = SetArgs {
            name: None,
            cores: Cores::new(1),
            pid: Some(pid(55)),
            timeout: Timeout::new(9),
        };
        let resolved = args.resolve(pid(100));
        assert_eq!(resolved.name, name("55"));
        assert_eq!(resolved.pid, Some(pid(55)));
        assert_eq!(resolved.timeout, Timeout::new(9));
    }

    #[test]
    fn a_set_call_with_a_name_watches_no_process_unless_given_one() {
        let named = SetArgs {
            name: Some(name("bench")),
            cores: Cores::new(1),
            pid: None,
            timeout: None,
        };
        let resolved = named.resolve(pid(100));
        assert_eq!(resolved.name, name("bench"));
        assert_eq!(resolved.pid, None);

        let watched = SetArgs {
            name: Some(name("bench")),
            cores: None,
            pid: Some(pid(8)),
            timeout: None,
        };
        let resolved = watched.resolve(pid(100));
        assert_eq!(resolved.name, name("bench"));
        assert_eq!(resolved.pid, Some(pid(8)));
        assert_eq!(resolved.cores, None);
    }

    #[test]
    fn a_stop_target_resolves_to_a_name() {
        assert_eq!(StopTarget::Name(name("x")).resolve(pid(100)), name("x"));
        assert_eq!(StopTarget::Pid(pid(7)).resolve(pid(100)), name("7"));
        assert_eq!(StopTarget::Parent.resolve(pid(100)), name("100"));
    }
}
