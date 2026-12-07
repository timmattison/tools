//! The decisions that `wb` makes before its first scan.
//!
//! Each decision is a function of plain values, thus a test can drive it with
//! no root account and no particular count of cores. `main` reads the real
//! values and calls these functions.

use std::path::PathBuf;

use crate::ledger::Owner;
use crate::limit::Cores;
use crate::rules::ROOT_UID;

/// The text that `wb` gives on a platform other than macOS.
pub const UNSUPPORTED_PLATFORM: &str = "wb supports only macOS.";

/// The exit code on a platform other than macOS.
pub const EXIT_UNSUPPORTED: u8 = 1;

/// The text that `wb` gives when it needs its state directory and the user has
/// no home directory.
pub const NO_HOME_DIRECTORY: &str = "wb: wb cannot find the home directory of the user, thus it \
                                     cannot find its state directory.";

/// The exit code when another live run limits the same name. It is the code of a usage error.
pub const EXIT_SECOND_RUN: u8 = 2;

/// The exit code when the name is on the protected list. It is the code of a
/// usage error.
pub const EXIT_PROTECTED: u8 = 2;

/// Gives the directory of the run files of a limit run.
///
/// A root run keeps its run file in `system_dir`, where each user can read it
/// (decision D-883-1). Another run keeps it in `user_dir`, which is `None`
/// when the user has no home directory.
#[must_use]
pub fn limit_state_dir(
    effective_uid: u32,
    user_dir: Option<PathBuf>,
    system_dir: PathBuf,
) -> Option<PathBuf> {
    if effective_uid == ROOT_UID {
        Some(system_dir)
    } else {
        user_dir
    }
}

/// Gives the warning for a limit that has no effect, or `None`.
///
/// A limit at or above `cores_of_this_mac` cores has no effect, because the
/// processes cannot use more than all of the cores.
#[must_use]
pub fn limit_warning(limit: Cores, cores_of_this_mac: usize) -> Option<String> {
    let cores = f64::from(u32::try_from(cores_of_this_mac).unwrap_or(u32::MAX));
    (limit.get() >= cores).then(|| {
        format!(
            "wb: warning: the limit of {limit} is at or above the {cores_of_this_mac} cores of \
             this Mac, thus it has no effect."
        )
    })
}

/// Gives the text of the refusal of `name`, which is on the protected list.
///
/// `wb` gives it before it touches anything. It names `--allow-system`, which
/// lifts the refusal.
#[must_use]
pub fn protected_name_refusal(name: &str) -> String {
    format!(
        "wb: {name} is a protected system process, thus wb does not limit it. To limit it \
         anyway, give --allow-system. wb --help shows the protected list."
    )
}

/// Gives the text of the refusal of a second live run of `name`, whose `wb`
/// has the pid `live_pid`. `owner` is the owner of the run that refuses. A
/// root run names the command with `sudo`.
#[must_use]
pub fn second_run_refusal(name: &str, live_pid: u32, owner: Owner) -> String {
    format!(
        "wb: wb pid {live_pid} already limits {name}. To stop that limit: {}",
        crate::release::release_command(name, owner)
    )
}

/// Gives the text of the end of a run of `name` that left `count` processes
/// stopped, because the kernel refused to resume them. `owner` is the owner of
/// the run. A root run names the command with `sudo`.
#[must_use]
pub fn unresumed_message(name: &str, count: usize, owner: Owner) -> String {
    let (noun, pronoun) = if count == 1 {
        ("process", "it")
    } else {
        ("processes", "them")
    };
    format!(
        "{count} {noun} that wb stopped can still be stopped. `{}` resumes {pronoun}. \
         `wb --status` shows {pronoun}.",
        crate::release::release_command(name, owner)
    )
}

/// Gives the text of the refusal to run without a guardian. `error` is the
/// reason that the start of the guardian failed.
///
/// `run` prints it with the prefix `wb: `. `wb` fails closed: it stops no
/// process, because a `SIGKILL` of `wb` would then leave each stopped
/// process stopped.
#[must_use]
pub fn guardian_start_failure(error: &std::io::Error) -> String {
    format!(
        "cannot start the guardian, thus wb stopped no process: {error}. Without the guardian, \
         a SIGKILL of wb leaves the processes that it stopped stopped. Start wb again when a new \
         process can start."
    )
}

#[cfg(test)]
mod tests {
    use super::{
        guardian_start_failure, limit_state_dir, limit_warning, protected_name_refusal,
        second_run_refusal, unresumed_message,
    };
    use crate::ledger::Owner;
    use crate::limit::Cores;
    use std::path::PathBuf;

    /// The user ID of a normal user on macOS.
    const USER: u32 = 501;

    #[test]
    fn root_keeps_its_run_file_in_the_system_directory_also_with_no_user_directory() {
        let system = PathBuf::from("/system/runs");
        assert_eq!(
            limit_state_dir(0, Some(PathBuf::from("/home/runs")), system.clone()),
            Some(system.clone())
        );
        assert_eq!(limit_state_dir(0, None, system.clone()), Some(system));
    }

    #[test]
    fn a_normal_user_keeps_its_run_file_in_the_user_directory() {
        let user = PathBuf::from("/home/runs");
        assert_eq!(
            limit_state_dir(USER, Some(user.clone()), PathBuf::from("/system/runs")),
            Some(user)
        );
    }

    #[test]
    fn a_normal_user_with_no_user_directory_has_no_state_directory() {
        assert_eq!(
            limit_state_dir(USER, None, PathBuf::from("/system/runs")),
            None
        );
    }

    #[test]
    fn a_limit_at_or_above_the_count_of_cores_gets_a_warning() {
        let at = Cores::new(14.0).expect("a limit");
        let warning = limit_warning(at, 14).expect("14 cores of 14 has no effect");
        assert_eq!(
            warning,
            "wb: warning: the limit of 14.00 cores (1400%) is at or above the 14 cores of this \
             Mac, thus it has no effect."
        );
        let above = Cores::from_percent(2000.0).expect("a limit");
        assert!(limit_warning(above, 14).is_some());
    }

    #[test]
    fn a_limit_below_the_count_of_cores_gets_no_warning() {
        let below = Cores::new(13.5).expect("a limit");
        assert_eq!(limit_warning(below, 14), None);
    }

    #[test]
    fn the_refusal_of_a_second_run_names_the_live_run_and_the_release_command() {
        assert_eq!(
            second_run_refusal("node", 4242, Owner::User),
            "wb: wb pid 4242 already limits node. To stop that limit: wb --release node"
        );
    }

    #[test]
    fn the_refusal_of_a_second_run_quotes_a_name_that_needs_quotes() {
        assert_eq!(
            second_run_refusal("my app", 7, Owner::User),
            "wb: wb pid 7 already limits my app. To stop that limit: wb --release 'my app'"
        );
    }

    #[test]
    fn the_end_of_a_run_that_left_processes_stopped_names_the_release_command() {
        assert_eq!(
            unresumed_message("node", 1, Owner::User),
            "1 process that wb stopped can still be stopped. `wb --release node` resumes it. \
             `wb --status` shows it."
        );
        assert_eq!(
            unresumed_message("my app", 2, Owner::User),
            "2 processes that wb stopped can still be stopped. `wb --release 'my app'` resumes \
             them. `wb --status` shows them."
        );
    }

    #[test]
    fn the_refusal_of_a_second_run_of_root_names_the_release_command_with_sudo() {
        assert_eq!(
            second_run_refusal("node", 4242, Owner::Root),
            "wb: wb pid 4242 already limits node. To stop that limit: sudo wb --release node"
        );
        assert_eq!(
            second_run_refusal("my app", 7, Owner::Root),
            "wb: wb pid 7 already limits my app. To stop that limit: sudo wb --release 'my app'"
        );
    }

    #[test]
    fn the_end_of_a_root_run_that_left_processes_stopped_names_the_release_command_with_sudo() {
        assert_eq!(
            unresumed_message("node", 1, Owner::Root),
            "1 process that wb stopped can still be stopped. `sudo wb --release node` resumes \
             it. `wb --status` shows it."
        );
        assert_eq!(
            unresumed_message("node", 2, Owner::Root),
            "2 processes that wb stopped can still be stopped. `sudo wb --release node` resumes \
             them. `wb --status` shows them."
        );
    }

    #[test]
    fn the_refusal_of_a_protected_name_says_why_and_names_the_flag() {
        assert_eq!(
            protected_name_refusal("WindowServer"),
            "wb: WindowServer is a protected system process, thus wb does not limit it. To limit \
             it anyway, give --allow-system. wb --help shows the protected list."
        );
    }

    #[test]
    fn the_failure_to_start_the_guardian_says_why_wb_stopped_no_process_and_what_to_do() {
        let error = std::io::Error::other("Resource temporarily unavailable (os error 35)");
        assert_eq!(
            guardian_start_failure(&error),
            "cannot start the guardian, thus wb stopped no process: Resource temporarily \
             unavailable (os error 35). Without the guardian, a SIGKILL of wb leaves the \
             processes that it stopped stopped. Start wb again when a new process can start."
        );
    }
}
