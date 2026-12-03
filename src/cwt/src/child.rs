//! Runs a child program for a time limit and reads its answer.
//!
//! `cwt` asks two programs for data: `gh` for the pull requests, and `git` for
//! the state of the files. Both queries share one set of rules. The program
//! can be missing, can not start, can not finish in time, or can exit with an
//! error. This module holds those rules once, and gives each failure one line
//! of text that a warning can carry.

use std::process::Command;
use std::time::Duration;

use runlimit::{run_with_limit, RunFailure};

/// Why a child program gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAnswer {
    /// The program is not on this machine.
    NotInstalled,
    /// One line that says what went wrong.
    Failed(String),
}

/// Runs `command` for at most `limit`, and returns its standard output.
///
/// `name` is the name of the program in the cause of a failure.
///
/// # Errors
///
/// Returns [`NoAnswer::NotInstalled`] when the program does not exist. Returns
/// [`NoAnswer::Failed`] with one line of cause when the program cannot start,
/// does not finish in `limit`, or exits with an error. The cause of an error
/// exit is the standard error of the program as one line, or its exit status
/// when the standard error is empty.
pub fn answer(name: &str, command: &mut Command, limit: Duration) -> Result<String, NoAnswer> {
    let output = match run_with_limit(command, limit) {
        Ok(output) => output,
        Err(RunFailure::NotInstalled) => return Err(NoAnswer::NotInstalled),
        Err(RunFailure::Spawn(error) | RunFailure::Wait(error)) => {
            return Err(NoAnswer::Failed(format!("could not run {name}: {error}")));
        }
        Err(RunFailure::TimedOut(waited)) => {
            return Err(NoAnswer::Failed(format!(
                "{name} did not answer in {waited:?}"
            )));
        }
    };
    if !output.status.success() {
        let stderr = one_line(&String::from_utf8_lossy(&output.stderr));
        let cause = if stderr.is_empty() {
            exit_cause(name, output.status)
        } else {
            stderr
        };
        return Err(NoAnswer::Failed(cause));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Says why the program `name` failed when it wrote nothing to stderr.
///
/// The `Display` of `ExitStatus` already starts with "exit status", so this
/// function reads the code, or the signal when there is no code.
fn exit_cause(name: &str, status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("{name} exited with code {code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("{name} was stopped by signal {signal}");
        }
    }
    format!("{name} ended with {status}")
}

/// Collapses `text` to one line.
///
/// Trims each line, drops the empty lines, and joins the rest with one space.
fn one_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_joins_trimmed_non_empty_lines() {
        assert_eq!(one_line("  a \n\n b\r\n   \n"), "a b");
        assert_eq!(one_line(""), "");
    }
}
