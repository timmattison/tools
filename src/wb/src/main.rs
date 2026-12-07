//! `wb` ("Whoa, Buddy!") — holds the combined CPU use of all processes of one
//! name to a limit, on macOS.

use std::process::ExitCode;

use clap::Parser;
use wb::cli::Cli;

fn main() -> ExitCode {
    run(&Cli::parse())
}

/// Says that `wb` supports only macOS.
///
/// The process list, the CPU time of each process, and the job rule come
/// from calls of the macOS kernel. No other platform has them.
#[cfg(not(target_os = "macos"))]
fn run(_cli: &Cli) -> ExitCode {
    eprintln!("{}", wb::startup::UNSUPPORTED_PLATFORM);
    ExitCode::from(wb::startup::EXIT_UNSUPPORTED)
}

/// Runs the guardian, or shows the status, or releases the runs, or refuses
/// root, warns about a limit with no effect, runs the dry run or the limit,
/// and gives the exit code.
#[cfg(target_os = "macos")]
fn run(cli: &Cli) -> ExitCode {
    use clap::error::ErrorKind;
    use clap::CommandFactory;
    use wb::startup::{
        limit_state_dir, limit_warning, protected_name_refusal, refuses_root, EXIT_PROTECTED,
        EXIT_ROOT, NO_HOME_DIRECTORY, ROOT_REFUSAL,
    };

    // The guardian comes first. A `wb` that runs a limit starts it, and it
    // sends signals, thus root cannot run it, as for the release.
    if let Some(run_file) = cli.guardian() {
        if refuses_root(wb::macos::real_uid(), wb::macos::effective_uid()) {
            eprintln!("{ROOT_REFUSAL}");
            return ExitCode::from(EXIT_ROOT);
        }
        return wb::guardian::run(run_file);
    }
    // The status only reads. It sends no signal, thus root can run it, and it
    // needs no limit.
    if cli.status {
        let Some(state_dir) = cli.state_dir() else {
            eprintln!("{NO_HOME_DIRECTORY}");
            return ExitCode::FAILURE;
        };
        return wb::status::run(&state_dir);
    }
    // The release sends signals, thus root cannot run it, as for the limit.
    if cli.release {
        if refuses_root(wb::macos::real_uid(), wb::macos::effective_uid()) {
            eprintln!("{ROOT_REFUSAL}");
            return ExitCode::from(EXIT_ROOT);
        }
        let Some(state_dir) = cli.state_dir() else {
            eprintln!("{NO_HOME_DIRECTORY}");
            return ExitCode::FAILURE;
        };
        return wb::release::run(&state_dir, cli.name.as_ref());
    }
    let Some(limit) = cli.limit() else {
        Cli::command()
            .error(
                ErrorKind::MissingRequiredArgument,
                "a limit is necessary: give -c or -p",
            )
            .exit()
    };
    if refuses_root(wb::macos::real_uid(), wb::macos::effective_uid()) {
        eprintln!("{ROOT_REFUSAL}");
        return ExitCode::from(EXIT_ROOT);
    }
    let Some(name) = cli.name.clone() else {
        Cli::command()
            .error(ErrorKind::MissingRequiredArgument, "a name is necessary")
            .exit()
    };
    // The refusal comes before each other step, and it applies to the dry run
    // too. `--allow-system` lifts it.
    if !cli.allow_system && wb::rules::is_protected_name(name.as_bytes()) {
        eprintln!("{}", protected_name_refusal(&name.to_string()));
        return ExitCode::from(EXIT_PROTECTED);
    }
    let cores = std::thread::available_parallelism().map(std::num::NonZeroUsize::get);
    if let Some(warning) = cores.ok().and_then(|cores| limit_warning(limit, cores)) {
        eprintln!("{warning}");
    }
    let policy = wb::rules::Policy {
        effective_uid: wb::macos::effective_uid(),
        allow_system: cli.allow_system,
    };
    if cli.dry_run {
        // The dry run sends no signal and writes no run file.
        return wb::dry_run::run(name, limit, policy, cli.exit_after());
    }
    let Some(state_dir) = limit_state_dir(
        policy.effective_uid,
        cli.state_dir(),
        cli.system_state_dir(),
    ) else {
        eprintln!("{NO_HOME_DIRECTORY}");
        return ExitCode::FAILURE;
    };
    wb::limit_run::run(name, limit, policy, cli.exit_after(), &state_dir)
}
