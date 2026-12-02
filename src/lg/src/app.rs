//! The entry of lg: parse the command line and run the action.

use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Action, Cli, SetArgs, StopTarget};
use crate::client::{self, Delivery};
use crate::ids::{Cores, Pid, Timeout, Uid};
use crate::place::LgDir;
use crate::protocol::{ListReply, Message, Reply};
use crate::registry::SetError;
use crate::{daemon, exit_code, process, render, user};

/// Runs lg and gives its exit code.
#[must_use]
pub fn main() -> ExitCode {
    let cli = Cli::parse();
    let action = match cli.action() {
        Ok(action) => action,
        Err(error) => error.exit(),
    };
    ExitCode::from(dispatch(action))
}

/// Runs one action and gives the exit code.
fn dispatch(action: Action) -> u8 {
    match action {
        Action::Daemon { dir } => daemon::run(&dir),
        Action::Set(args) => set(args),
        Action::Stop(target) => stop(target),
        Action::StopAll => stop_all(),
        Action::List { json: true } => list(true),
        Action::List { json: false } => list(false),
    }
}

/// Writes one line to standard output. A write that fails has no other
/// place to report.
fn print_line(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// Writes one error message to standard error.
fn print_error(message: &str) {
    // A write that fails has no other place to report.
    let _ = writeln!(std::io::stderr(), "{}", render::error_line(message));
}

/// Sets or updates a request, and prints the result.
fn set(args: SetArgs) -> u8 {
    let cap = daemon::machine_cap();
    if let Some(cores) = args.cores.filter(|cores| cores.get() > cap) {
        print_error(
            &SetError::AboveCap {
                cores: cores.get(),
                cap,
            }
            .to_string(),
        );
        return exit_code::ERROR;
    }
    let needs_parent = args.name.is_none() && args.pid.is_none();
    let parent = match (process::parent(), needs_parent) {
        (Some(parent), _) => parent,
        (None, false) => process::this_process(),
        (None, true) => {
            print_error("lg cannot find its parent process");
            return exit_code::ERROR;
        }
    };
    let request = args.resolve(parent);
    let dir = LgDir::from_env();
    if let Err(error) = dir.ensure() {
        print_error(&error.to_string());
        return exit_code::ERROR;
    }
    let message = Message::Set {
        name: request.name.to_string(),
        cores: request.cores.map(Cores::get),
        pid: request.pid.map(Pid::get),
        timeout_secs: request
            .timeout
            .map(|timeout: Timeout| timeout.duration().as_secs()),
    };
    match client::send(&dir, &message, true) {
        Ok(Delivery::Reply(Reply::Set { name, cores, load })) => {
            print_line(&render::set_line(&name, cores, load));
            exit_code::for_request(load, cores)
        }
        Ok(Delivery::Reply(Reply::Error { message })) => {
            print_error(&message);
            exit_code::ERROR
        }
        Ok(_) => {
            print_error("the daemon gave a reply that lg does not know");
            exit_code::ERROR
        }
        Err(error) => {
            print_error(&error.to_string());
            exit_code::ERROR
        }
    }
}

/// Opens the directory of lg for a call that must not start a daemon, and
/// sends `message`. Gives `Ok(None)` when no daemon runs.
fn ask_running_daemon(message: &Message) -> Result<Option<Reply>, String> {
    let dir = LgDir::from_env();
    match dir.check_existing() {
        Ok(true) => {}
        Ok(false) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    }
    match client::send(&dir, message, false) {
        Ok(Delivery::Reply(Reply::Error { message })) => Err(message),
        Ok(Delivery::Reply(reply)) => Ok(Some(reply)),
        Ok(Delivery::NoDaemon) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Prints the reply of `ask_running_daemon` through `line`, and gives the
/// exit code. A reply of an unexpected kind is an error.
fn finish(
    answer: Result<Option<Reply>, String>,
    line: impl FnOnce(Option<Reply>) -> Option<String>,
) -> u8 {
    match answer {
        Ok(reply) => match line(reply) {
            Some(text) => {
                print_line(&text);
                exit_code::SUCCESS
            }
            None => {
                print_error("the daemon gave a reply that lg does not know");
                exit_code::ERROR
            }
        },
        Err(message) => {
            print_error(&message);
            exit_code::ERROR
        }
    }
}

/// Removes one request, and prints the result.
fn stop(target: StopTarget) -> u8 {
    let Some(parent) = process::parent().or_else(|| match target {
        StopTarget::Parent => None,
        _ => Some(process::this_process()),
    }) else {
        print_error("lg cannot find its parent process");
        return exit_code::ERROR;
    };
    let name = target.resolve(parent).to_string();
    let answer = ask_running_daemon(&Message::Stop { name: name.clone() });
    finish(answer, |reply| match reply {
        None => Some(render::stop_line(&name, None)),
        Some(Reply::Stop {
            name,
            removed,
            load,
        }) => Some(render::stop_line(&name, Some((removed, load)))),
        Some(_) => None,
    })
}

/// Removes all requests of all users, and prints the result.
fn stop_all() -> u8 {
    finish(ask_running_daemon(&Message::StopAll), |reply| match reply {
        None => Some(render::stop_all_line(None)),
        Some(Reply::StopAll { removed }) => Some(render::stop_all_line(Some(removed))),
        Some(_) => None,
    })
}

/// Prints the list of requests, as JSON or as text.
fn list(json: bool) -> u8 {
    finish(ask_running_daemon(&Message::List), |reply| {
        let list: Option<ListReply> = match reply {
            None => None,
            Some(Reply::List(list)) => Some(list),
            Some(_) => return None,
        };
        let mut name_of = |uid: Uid| user::user_name(uid).unwrap_or_else(|| uid.to_string());
        Some(if json {
            render::list_json(list.as_ref(), &chrono::Local, &mut name_of)
        } else {
            // The text ends with a newline, and the print adds none.
            let text = render::list_text(
                list.as_ref(),
                &chrono::Local,
                chrono::Local::now(),
                &mut name_of,
            );
            text.trim_end_matches('\n').to_owned()
        })
    })
}
