//! The one entrance of the tests to the `subito` binary.
//!
//! Every child process starts from an environment this file scrubbed. A
//! leaked `AWS_PROFILE`, `AWS_ACCESS_KEY_ID` or `AWS_REGION` points a run at a
//! live account, and a leaked `GIT_DIR` or `GIT_INDEX_FILE` points a child at
//! a repository that is not this one. A leaked `SSL_CERT_DIR` changes the
//! certificates that a run trusts. [`subito`] is the one function that builds
//! the command, and every test goes through it, so no test can forget the scrub.

use std::ffi::OsString;
use std::process::Command;

/// The prefixes of every environment variable that a child of the tests loses.
///
/// The rule is a shape and not a list of names. A list goes stale, and a stale
/// list reports a clean environment for the one variable it never learned
/// about. `AWS_` covers the region, the profile, the keys, the session token
/// and the paths of the configuration files of the AWS SDK. `GIT_` covers the
/// variables that a git hook exports, which point git at the repository the
/// hook runs in, whatever directory a child starts from. `SSL_` covers the
/// variables that name the root certificates of a TLS connection.
const SCRUBBED_PREFIXES: [&str; 3] = ["AWS_", "GIT_", "SSL_"];

/// Builds a command that runs the binary with a scrubbed environment.
///
/// This is the one entrance of the tests to the binary. Every test goes
/// through it, so no call site can forget to take the AWS, git and SSL
/// variables out of the environment of the child.
pub fn subito() -> Command {
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_subito"));

    for name in scrubbed_names(std::env::vars_os().map(|(name, _value)| name)) {
        command.env_remove(name);
    }

    command
}

/// Gives the name of every variable of `names` that a child must lose.
///
/// The names are a parameter, and not a call to [`std::env::vars_os`], so a
/// test reads the rule against a list it writes itself. A scrub that matched
/// nothing would otherwise report a clean environment for the same reason a
/// working scrub does, and the two answers would look the same.
///
/// The name of a variable is not always UTF-8, so the filter reads a lossy
/// copy and the answer keeps the name as the operating system holds it. A
/// lossy copy replaces each bad byte with a character that is not ASCII, so no
/// name gains a prefix of [`SCRUBBED_PREFIXES`] that it did not have.
fn scrubbed_names<I, N>(names: I) -> Vec<OsString>
where
    I: IntoIterator<Item = N>,
    N: Into<OsString>,
{
    names
        .into_iter()
        .map(Into::into)
        .filter(|name| {
            let text = name.to_string_lossy().to_ascii_uppercase();
            SCRUBBED_PREFIXES
                .iter()
                .any(|prefix| text.starts_with(prefix))
        })
        .collect()
}

#[test]
fn the_scrub_takes_every_name_of_its_prefixes_and_leaves_every_other_one() {
    // The last three names of the second list are the ones a prefix match
    // without the underscore would get wrong. Each of them starts with the
    // letters and not with the prefix, and a scrub that took them would take
    // variables a child needs.
    let goes = [
        "AWS_REGION",
        "AWS_PROFILE",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "AWS_SESSION_TOKEN",
        "AWS_ENDPOINT_URL",
        "AWS_CONFIG_FILE",
        "AWS_SHARED_CREDENTIALS_FILE",
        "aws_region",
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_WORK_TREE",
        "GIT_AUTHOR_NAME",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "git_dir",
    ];
    let stays = [
        "PATH",
        "HOME",
        "TMPDIR",
        "LOGNAME",
        "CARGO_MANIFEST_DIR",
        "MY_AWS_REGION",
        "AWSOME",
        "GITHUB_TOKEN",
        "SSLKEYLOGFILE",
    ];

    let kept: Vec<&str> = goes
        .iter()
        .copied()
        .filter(|name| scrubbed_names([*name]).is_empty())
        .collect();
    assert_eq!(
        kept,
        Vec::<&str>::new(),
        "the scrub takes every AWS, git and SSL variable, and it kept these"
    );
    assert_eq!(
        scrubbed_names(stays),
        Vec::<OsString>::new(),
        "the scrub leaves every name that is not an AWS, a git or an SSL variable"
    );
}

#[test]
fn the_command_removes_the_variables_the_scrub_names() {
    let mut expected = scrubbed_names(std::env::vars_os().map(|(name, _value)| name));
    expected.sort();

    let command = subito();
    let mut removed: Vec<OsString> = command
        .get_envs()
        .filter(|(_name, value)| value.is_none())
        .map(|(name, _value)| name.to_owned())
        .collect();
    removed.sort();

    assert_eq!(
        removed, expected,
        "the command takes out the names the scrub gives and no other one"
    );
}
