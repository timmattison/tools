//! The reads of the macOS kernel.
//!
//! [`MacKernel`] is the one real [`Kernel`]. Each read is one call of
//! `libproc`:
//!
//! - `proc_listallpids` lists the process IDs.
//! - `proc_pidinfo(PROC_PIDT_SHORTBSDINFO)` reads the short information of a
//!   process. A normal user can read it for each process. Measured on
//!   2026-12-01: one scan of 1,765 processes takes 0.37 ms.
//! - `proc_pidinfo(PROC_PIDTASKALLINFO)` reads the long name, the start
//!   time, and the CPU time. The kernel refuses it for a process of another
//!   user.
//! - `proc_pidpath` reads the path of the executable file, also for a process
//!   of another user.
//! - `csops(CS_OPS_STATUS)` reads the code-signing flags. A normal user can
//!   read them for each process. The flag `CS_PLATFORM_BINARY` marks a program
//!   that Apple made.
//!
//! [`MacKernel`] also sends the signals of the limit with `kill`, and
//! [`set_interactive_qos`] keeps the control loop on time on a busy machine.

use std::ffi::{c_char, c_int, c_void};
use std::io;
use std::mem::{self, MaybeUninit};
use std::process;
use std::ptr;
use std::time::Duration;

use crate::limiter::{Control, Signal, SignalError};
use crate::meter::StartTime;
use crate::name::long_name;
use crate::rules::{Me, Signature};
use crate::scan::{Kernel, Task};
use crate::snapshot::{ProcessRow, Snapshot, Uids};

/// The number of microseconds in one second.
const MICROS_PER_SECOND: u64 = 1_000_000;

/// The count of process IDs that the buffer of the list holds more than the
/// count that the kernel gave, for the processes that start between the two
/// calls.
const LIST_SLACK: usize = 256;

/// The most times that the list makes its buffer larger before it stops.
const LIST_TRIES: usize = 4;

/// The ratio that converts Mach ticks to nanoseconds, from
/// `mach_timebase_info`.
///
/// The CPU times of `PROC_PIDTASKINFO` are Mach ticks. On Apple silicon one
/// tick is 125/3 ns. On an Intel Mac one tick is 1 ns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timebase {
    /// The numerator of the ratio.
    numer: u32,
    /// The denominator of the ratio. It is never zero.
    denom: u32,
}

impl Timebase {
    /// Reads the ratio of this Mac.
    ///
    /// # Errors
    ///
    /// Returns an error when the call fails, or when it gives a denominator
    /// of zero.
    #[expect(
        deprecated,
        reason = "libc points to the mach2 crate for the Mach calls, and this workspace does \
                  not depend on it. The call itself is a stable part of macOS."
    )]
    pub fn read() -> io::Result<Self> {
        let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: the call writes the two fields of `info`, and nothing else.
        let status = unsafe { libc::mach_timebase_info(&raw mut info) };
        if status != 0 || info.denom == 0 {
            return Err(io::Error::other(format!(
                "mach_timebase_info gave the status {status} and the denominator {}",
                info.denom
            )));
        }
        Ok(Self {
            numer: info.numer,
            denom: info.denom,
        })
    }

    /// Converts `ticks` Mach ticks to a duration. A duration too long for
    /// `u64` nanoseconds gives the longest such duration.
    #[must_use]
    pub fn duration(self, ticks: u64) -> Duration {
        let nanos = (u128::from(ticks) * u128::from(self.numer))
            .checked_div(u128::from(self.denom))
            .unwrap_or(u128::MAX);
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }
}

/// The macOS kernel.
#[derive(Debug)]
pub struct MacKernel {
    /// The ratio of the Mach ticks of this Mac.
    timebase: Timebase,
    /// The buffer of the process list. Each scan uses it again.
    pids: Vec<libc::pid_t>,
}

impl MacKernel {
    /// Makes the reader of the kernel of this Mac.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Timebase::read`].
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            timebase: Timebase::read()?,
            pids: Vec::new(),
        })
    }

    /// Lists the process IDs of all processes.
    fn list_pids(&mut self) -> io::Result<&[libc::pid_t]> {
        fill_pid_list(&mut self.pids, list_all_pids)?;
        Ok(&self.pids)
    }
}

/// Calls `proc_listallpids` with `buffer`. An empty buffer becomes a null
/// pointer, which asks only for the count.
fn list_all_pids(buffer: &mut [libc::pid_t]) -> io::Result<c_int> {
    let bytes = c_int::try_from(mem::size_of_val(buffer))
        .map_err(|_| io::Error::other("the process list is too large"))?;
    if buffer.is_empty() {
        // SAFETY: a null buffer of no bytes asks only for the count.
        return Ok(unsafe { libc::proc_listallpids(ptr::null_mut(), 0) });
    }
    // SAFETY: the buffer holds `bytes` bytes, and the call writes at most
    // that many.
    Ok(unsafe { libc::proc_listallpids(buffer.as_mut_ptr().cast::<c_void>(), bytes) })
}

/// Reads the count that `proc_listallpids` gave. A negative count is an error
/// of the call. A count of 0 is an error too, because `libproc` gives 0 when
/// the kernel call fails.
fn pid_count(count: c_int) -> io::Result<usize> {
    match usize::try_from(count) {
        Err(_) => Err(io::Error::last_os_error()),
        Ok(0) => Err(io::Error::other(format!(
            "proc_listallpids gave no process ID, thus the kernel call failed: {}",
            io::Error::last_os_error()
        ))),
        Ok(count) => Ok(count),
    }
}

/// Fills `pids` with the process IDs that `list` gives. `list` has the
/// contract of `proc_listallpids`: an empty buffer asks for an estimate of
/// the count, and a buffer gets the process IDs, and the call gives their
/// count.
///
/// `libproc` gives 0, not -1, when the kernel call fails. Each list holds at
/// least process 0 and process 1, thus a count of 0 is an error, and the
/// caller must not read it as an empty list.
fn fill_pid_list(
    pids: &mut Vec<libc::pid_t>,
    mut list: impl FnMut(&mut [libc::pid_t]) -> io::Result<c_int>,
) -> io::Result<()> {
    let estimate = pid_count(list(&mut [])?)?;
    let mut capacity = estimate.saturating_add(LIST_SLACK);
    for _ in 0..LIST_TRIES {
        pids.resize(capacity, 0);
        let count = pid_count(list(pids)?)?;
        if count < capacity {
            pids.truncate(count);
            return Ok(());
        }
        capacity = capacity.saturating_mul(2);
    }
    Err(io::Error::other(
        "the process list did not fit into its buffer",
    ))
}

impl Kernel for MacKernel {
    fn snapshot(&mut self) -> io::Result<Snapshot> {
        Ok(self
            .list_pids()?
            .iter()
            .filter_map(|&pid| short_info(pid))
            .collect())
    }

    fn task(&mut self, pid: u32) -> Option<Task> {
        let info: libc::proc_taskallinfo =
            pid_info(c_int::try_from(pid).ok()?, libc::PROC_PIDTASKALLINFO)?;
        let comm = c_bytes(&info.pbsd.pbi_comm);
        let name = c_bytes(&info.pbsd.pbi_name);
        Some(Task {
            long_name: long_name(&name, &comm).to_vec(),
            started: StartTime::from_unix_micros(
                info.pbsd
                    .pbi_start_tvsec
                    .saturating_mul(MICROS_PER_SECOND)
                    .saturating_add(info.pbsd.pbi_start_tvusec),
            ),
            cpu: self.timebase.duration(
                info.ptinfo
                    .pti_total_user
                    .saturating_add(info.ptinfo.pti_total_system),
            ),
        })
    }

    fn path(&mut self, pid: u32) -> Option<Vec<u8>> {
        let pid = c_int::try_from(pid).ok()?;
        let size = u32::try_from(libc::PROC_PIDPATHINFO_MAXSIZE).ok()?;
        let mut buffer = vec![0_u8; usize::try_from(size).ok()?];
        // SAFETY: the buffer holds `size` bytes, and the call writes at most
        // that many.
        let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast::<c_void>(), size) };
        let length = usize::try_from(length).ok().filter(|&length| length > 0)?;
        buffer.truncate(length);
        Some(buffer)
    }

    fn signature(&mut self, pid: u32) -> Signature {
        signature_of(pid)
    }
}

extern "C" {
    /// The code-signing call of the kernel, from `<libc/sys/codesign.h>`. The
    /// `libc` crate does not declare it.
    fn csops(
        pid: libc::pid_t,
        ops: libc::c_uint,
        useraddr: *mut c_void,
        usersize: libc::size_t,
    ) -> c_int;
}

/// The operation of `csops` that reads the code-signing flags.
const CS_OPS_STATUS: libc::c_uint = 0;

/// The flag that says the program is a platform binary: Apple made it.
const CS_PLATFORM_BINARY: u32 = 0x0400_0000;

/// Reads the code-signing status of the process `pid` with
/// `csops(CS_OPS_STATUS)`. A normal user can read it for each process.
///
/// Gives [`Signature::Unreadable`] when the read fails, or when `pid` does not
/// fit a `pid_t`.
#[must_use]
pub fn signature_of(pid: u32) -> Signature {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return Signature::Unreadable;
    };
    let mut flags: u32 = 0;
    // SAFETY: `flags` is valid for writes of 4 bytes, and the size that the
    // call gets is the size of `flags`.
    let status = unsafe {
        csops(
            pid,
            CS_OPS_STATUS,
            ptr::from_mut(&mut flags).cast::<c_void>(),
            mem::size_of::<u32>(),
        )
    };
    if status != 0 {
        Signature::Unreadable
    } else if flags & CS_PLATFORM_BINARY != 0 {
        Signature::Platform
    } else {
        Signature::NotPlatform
    }
}

impl Control for MacKernel {
    fn signal(&mut self, pid: u32, signal: Signal) -> Result<(), SignalError> {
        let target = signal_target(pid).ok_or_else(|| {
            SignalError::Refused(io::Error::other(format!(
                "wb never sends a signal to pid {pid}, because kill reads it as launchd, a \
                 process group, or all processes"
            )))
        })?;
        let number = match signal {
            Signal::Stop => libc::SIGSTOP,
            Signal::Continue => libc::SIGCONT,
            Signal::Terminate => libc::SIGTERM,
        };
        // SAFETY: kill takes two integers by value, and `target` names one
        // process above pid 1, never a group.
        if unsafe { libc::kill(target, number) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            Err(SignalError::Gone)
        } else {
            Err(SignalError::Refused(error))
        }
    }
}

/// Gives the process ID that `kill` gets for the process `pid`, or `None`
/// when `wb` must never send a signal to it.
///
/// `kill` reads 0 as the process group of `wb`, and a negative value as a
/// process group or as all processes. A pid above `i32::MAX` is negative as a
/// `pid_t`. Pid 1 is `launchd`.
fn signal_target(pid: u32) -> Option<libc::pid_t> {
    libc::pid_t::try_from(pid).ok().filter(|&pid| pid > 1)
}

/// Puts the calling thread into the user-interactive class of quality of
/// service.
///
/// The control loop must keep its rhythm of 10 ms on a busy machine. The
/// scheduler gives this class the processor before the classes of normal
/// work.
///
/// # Errors
///
/// Returns the error of the system when the class cannot be set.
pub fn set_interactive_qos() -> io::Result<()> {
    // SAFETY: the call takes its class and its relative priority by value,
    // and it changes only the thread that calls it.
    let status = unsafe {
        libc::pthread_set_qos_class_self_np(
            libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE,
            RELATIVE_PRIORITY,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

/// Makes the process ignore each signal of `signals`.
///
/// The disposition stays after `exec`, and a signal that the process ignores
/// does not stop it, end it, or change its state.
///
/// # Errors
///
/// Returns the error of the system when a disposition cannot be set. A
/// signal that cannot be ignored, for example `SIGKILL`, gives this error.
pub fn ignore_signals(signals: &[c_int]) -> io::Result<()> {
    for &signal in signals {
        // SAFETY: the call takes the signal and a disposition by value, and
        // `SIG_IGN` runs no handler.
        let previous = unsafe { libc::signal(signal, libc::SIG_IGN) };
        if previous == libc::SIG_ERR {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// The priority of the control loop inside its class: the top of the class.
const RELATIVE_PRIORITY: c_int = 0;

/// Stops `wb` itself with `SIGSTOP`, and returns when something continues
/// it, for example `fg` in the shell.
///
/// `SIGSTOP` stops `wb` also in an orphaned process group, where the kernel
/// discards a `SIGTSTP`.
///
/// # Errors
///
/// Returns the error of the system when the signal cannot be sent.
pub fn stop_self() -> io::Result<()> {
    signal_hook::low_level::raise(libc::SIGSTOP)
}

/// Gives the process of `wb` itself.
#[must_use]
pub fn me() -> Me {
    Me {
        pid: process::id(),
        ppid: std::os::unix::process::parent_id(),
        uid: real_uid(),
    }
}

/// Gives the real user ID of `wb`.
#[must_use]
pub fn real_uid() -> u32 {
    // SAFETY: getuid has no preconditions, and it cannot fail.
    unsafe { libc::getuid() }
}

/// Gives the effective user ID of `wb`.
#[must_use]
pub fn effective_uid() -> u32 {
    // SAFETY: geteuid has no preconditions, and it cannot fail.
    unsafe { libc::geteuid() }
}

/// Reads the short information of the process `pid`, or `None` when the
/// process exited after the list.
fn short_info(pid: libc::pid_t) -> Option<ProcessRow> {
    let info: libc::proc_bsdshortinfo = pid_info(pid, libc::PROC_PIDT_SHORTBSDINFO)?;
    Some(ProcessRow {
        pid: info.pbsi_pid,
        ppid: info.pbsi_ppid,
        pgid: info.pbsi_pgid,
        stopped: info.pbsi_status == libc::SSTOP,
        comm: c_bytes(&info.pbsi_comm),
        uids: Uids {
            effective: info.pbsi_uid,
            real: info.pbsi_ruid,
            saved: info.pbsi_svuid,
        },
    })
}

/// A structure that `proc_pidinfo` fills.
///
/// # Safety
///
/// Each bit pattern must be a valid value of the type, because the kernel
/// writes its bytes.
unsafe trait PidInfo {}

// SAFETY: the structure holds only integers and arrays of `c_char`.
unsafe impl PidInfo for libc::proc_bsdshortinfo {}

// SAFETY: the structure holds only integers and arrays of `c_char`.
unsafe impl PidInfo for libc::proc_taskallinfo {}

/// Reads the structure `Info` of the flavor `flavor` for the process `pid`.
/// Gives `None` when the kernel refuses the read, or gives less than the whole
/// structure.
fn pid_info<Info: PidInfo>(pid: c_int, flavor: c_int) -> Option<Info> {
    let size = c_int::try_from(mem::size_of::<Info>()).ok()?;
    let mut info = MaybeUninit::<Info>::uninit();
    // SAFETY: the call writes at most `size` bytes, which is the size of the
    // buffer, and it only reads information of the process.
    let filled =
        unsafe { libc::proc_pidinfo(pid, flavor, 0, info.as_mut_ptr().cast::<c_void>(), size) };
    if filled != size {
        return None;
    }
    // SAFETY: the call filled the whole structure, and `PidInfo` makes each
    // bit pattern valid.
    Some(unsafe { info.assume_init() })
}

/// Gives the bytes of a C string in a fixed array, up to the first NUL.
fn c_bytes(raw: &[c_char]) -> Vec<u8> {
    raw.iter()
        .map(|&character| u8::from_ne_bytes(character.to_ne_bytes()))
        .take_while(|&byte| byte != 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use super::{
        effective_uid, fill_pid_list, me, real_uid, set_interactive_qos, signal_target,
        signature_of, MacKernel, Timebase, LIST_SLACK, LIST_TRIES,
    };
    use crate::limiter::{Control, Signal, SignalError};
    use crate::name::COMM_BYTES;
    use crate::rules::Signature;
    use crate::scan::Kernel;
    use crate::snapshot::Uids;

    #[test]
    fn the_ticks_of_apple_silicon_are_125_thirds_of_a_nanosecond() {
        let timebase = Timebase {
            numer: 125,
            denom: 3,
        };
        assert_eq!(timebase.duration(3), Duration::from_nanos(125));
        assert_eq!(timebase.duration(24_000_000), Duration::from_secs(1));
    }

    #[test]
    fn the_conversion_does_not_overflow() {
        let timebase = Timebase {
            numer: 125,
            denom: 3,
        };
        assert_eq!(timebase.duration(u64::MAX), Duration::from_nanos(u64::MAX));
    }

    #[test]
    fn the_snapshot_has_this_process_with_its_parent_and_its_user() {
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        let snapshot = kernel.snapshot().expect("the process list");
        let me = me();
        let row = snapshot.get(me.pid).expect("the row of this process");

        assert_eq!(row.ppid, me.ppid);
        assert_eq!(row.uids, Uids::all(real_uid()));
        assert_eq!(real_uid(), effective_uid());
        assert!(!row.stopped);
        let file_name = std::env::current_exe()
            .expect("the path of this test")
            .file_name()
            .expect("a file name")
            .as_encoded_bytes()
            .to_vec();
        let short = file_name.get(..COMM_BYTES).unwrap_or(&file_name);
        assert_eq!(row.comm, short);
        assert!(snapshot.get(me.ppid).is_some(), "the row of the parent");
        assert!(snapshot.get(1).is_some(), "the row of launchd");
    }

    #[test]
    fn the_cpu_time_of_this_process_agrees_with_getrusage() {
        /// The time for which the test uses the CPU before it reads a counter.
        const SETTLE_ON_THE_CPU: Duration = Duration::from_millis(50);

        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        let busy_until = Instant::now() + SETTLE_ON_THE_CPU;
        while Instant::now() < busy_until {
            std::hint::black_box(());
        }

        let before = own_rusage();
        let task = kernel
            .task(std::process::id())
            .expect("the task of this process");
        let after = own_rusage();

        // The two counters tick at different times, thus they can differ by
        // a few ticks of the scheduler.
        let slack = Duration::from_millis(20);
        assert!(
            task.cpu + slack >= before && task.cpu <= after + slack,
            "{before:?} <= {:?} <= {after:?}",
            task.cpu
        );
    }

    #[test]
    fn the_start_time_of_this_process_is_in_the_past() {
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        let task = kernel
            .task(std::process::id())
            .expect("the task of this process");
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a time after 1970");
        let now = u64::try_from(now.as_micros()).expect("a time that fits");
        assert!(task.started.unix_micros() <= now);
        assert!(task.started.unix_micros() > now - 3_600_000_000);
    }

    #[test]
    fn launchd_gives_its_path_and_refuses_its_task() {
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        assert_eq!(kernel.path(1), Some(b"/sbin/launchd".to_vec()));
        if real_uid() != 0 {
            assert_eq!(kernel.task(1), None, "launchd belongs to root");
        }
    }

    /// Runs `fill_pid_list` with the answers of `answers`, one for each call.
    /// An answer writes `pids` into the start of the buffer and gives `count`.
    /// Gives the result, the list, and the buffer length of each call.
    fn run_fill(
        answers: &[(Vec<libc::pid_t>, std::ffi::c_int)],
    ) -> (std::io::Result<()>, Vec<libc::pid_t>, Vec<usize>) {
        let mut lengths = Vec::new();
        let mut calls = answers.iter();
        let mut pids = Vec::new();
        let result = fill_pid_list(&mut pids, |buffer| {
            lengths.push(buffer.len());
            let (written, count) = calls.next().expect("no more calls than answers");
            for (slot, pid) in buffer.iter_mut().zip(written) {
                *slot = *pid;
            }
            Ok(*count)
        });
        (result, pids, lengths)
    }

    #[test]
    fn an_estimate_of_zero_is_an_error() {
        let (result, _, _) = run_fill(&[(vec![], 0)]);
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn a_fill_of_zero_is_an_error() {
        let (result, _, _) = run_fill(&[(vec![], 3), (vec![], 0), (vec![], 0)]);
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn a_negative_count_is_an_error() {
        let (result, _, _) = run_fill(&[(vec![], -1)]);
        assert!(result.is_err(), "{result:?}");
        let (result, _, _) = run_fill(&[(vec![], 3), (vec![], -1)]);
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn a_count_equal_to_the_capacity_grows_the_buffer() {
        let first = 1 + LIST_SLACK;
        let pids: Vec<libc::pid_t> = (1000..1300).collect();
        let full = std::ffi::c_int::try_from(first).expect("a small count");
        let (result, list, lengths) =
            run_fill(&[(vec![], 1), (vec![7; first], full), (pids.clone(), 300)]);
        result.expect("the list fits at the second try");
        assert_eq!(list.len(), 300);
        assert_eq!(list, pids);
        assert_eq!(lengths, [0, first, 2 * first]);
    }

    #[test]
    fn the_list_holds_the_pids_that_the_kernel_wrote() {
        let (result, list, _) = run_fill(&[(vec![], 3), (vec![0, 1, 42], 3)]);
        result.expect("a list that fits");
        assert_eq!(list, [0, 1, 42]);
    }

    #[test]
    fn a_list_that_never_fits_is_an_error() {
        let mut capacity = 1 + LIST_SLACK;
        let mut answers = vec![(vec![], 1)];
        for _ in 0..LIST_TRIES {
            let count = std::ffi::c_int::try_from(capacity).expect("a small count");
            answers.push((vec![], count));
            capacity *= 2;
        }
        let (result, _, lengths) = run_fill(&answers);
        assert!(result.is_err(), "{result:?}");
        assert_eq!(lengths.len(), 1 + LIST_TRIES);
    }

    /// A child process that a drop kills and reaps.
    struct Sleeper(std::process::Child);

    impl Sleeper {
        /// Starts `sleep`.
        fn start() -> Self {
            Self::start_program("sleep")
        }

        /// Starts `program` with [`testwait::PARTNER_LIFE`] in seconds as its
        /// argument. The program sleeps for that time, thus it outlives the
        /// waits of a test.
        fn start_program(program: &str) -> Self {
            let child = childenv::fixture_command(program)
                .arg(testwait::PARTNER_LIFE.as_secs().to_string())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("start sleep");
            Self(child)
        }

        /// Gives the process ID.
        fn pid(&self) -> u32 {
            self.0.id()
        }

        /// Waits up to [`testwait::EVENT_BOUND`] for a state change of the child
        /// that `wanted` accepts. `flags` tells `waitpid` which changes to report.
        fn reports(&self, flags: libc::c_int, wanted: impl Fn(libc::c_int) -> bool) -> bool {
            let pid = libc::pid_t::try_from(self.pid()).expect("a pid fits");
            let deadline = Instant::now() + testwait::EVENT_BOUND;
            while Instant::now() < deadline {
                let mut status = 0;
                // SAFETY: `status` is valid for writes, and the child is not
                // reaped, so its process ID is its own.
                let waited = unsafe { libc::waitpid(pid, &raw mut status, flags | libc::WNOHANG) };
                if waited == pid && wanted(status) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        }
    }

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn sigstop_and_sigcont_reach_a_child() {
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        let sleeper = Sleeper::start();

        kernel
            .signal(sleeper.pid(), Signal::Stop)
            .expect("the kernel accepts the stop");
        assert!(
            sleeper.reports(libc::WUNTRACED, |status| libc::WIFSTOPPED(status)),
            "the child stopped"
        );
        kernel
            .signal(sleeper.pid(), Signal::Continue)
            .expect("the kernel accepts the continue");
        assert!(
            sleeper.reports(libc::WCONTINUED, |status| libc::WIFCONTINUED(status)),
            "the child continued"
        );
    }

    #[test]
    fn a_pid_that_cannot_exist_is_gone() {
        // macOS gives each process a pid below 100000.
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        assert!(
            matches!(
                kernel.signal(100_000, Signal::Continue),
                Err(SignalError::Gone)
            ),
            "the kernel has no such process"
        );
    }

    #[test]
    fn a_platform_binary_reads_as_platform() {
        let sleeper = Sleeper::start_program("/bin/sleep");
        assert_eq!(signature_of(sleeper.pid()), Signature::Platform);
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        assert_eq!(kernel.signature(sleeper.pid()), Signature::Platform);
    }

    #[test]
    fn this_test_binary_reads_as_not_platform() {
        assert_eq!(signature_of(std::process::id()), Signature::NotPlatform);
    }

    #[test]
    fn a_pid_that_cannot_exist_has_an_unreadable_signature() {
        // macOS gives each process a pid below 100000.
        assert_eq!(signature_of(100_000), Signature::Unreadable);
        assert_eq!(signature_of(u32::MAX), Signature::Unreadable);
    }

    #[test]
    fn wb_never_signals_pid_0_pid_1_or_a_process_group() {
        assert_eq!(signal_target(0), None, "0 is the group of wb");
        assert_eq!(signal_target(1), None, "1 is launchd");
        assert_eq!(signal_target(u32::MAX), None, "-1 is all processes");
        assert_eq!(
            signal_target(0x8000_0000),
            None,
            "a negative pid is a group"
        );
        assert_eq!(signal_target(2), Some(2));
        assert_eq!(signal_target(99_999), Some(99_999));

        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        for pid in [0, 1] {
            match kernel.signal(pid, Signal::Continue) {
                Err(SignalError::Refused(error)) => assert!(
                    error.to_string().contains("never sends a signal"),
                    "pid {pid}: {error}"
                ),
                other => panic!("pid {pid}: {other:?}"),
            }
        }
    }

    /// The number of the user-interactive class, as `sys/qos.h` gives it.
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;

    /// Gives the quality of service class of the calling thread, as a number.
    ///
    /// It reads the class into a `u32`, not into `libc::qos_class_t`. The
    /// system writes any number there, and a number that names no variant of
    /// that enum is not a valid value of it.
    fn qos_class_of_this_thread() -> u32 {
        let mut class = u32::MAX;
        let mut relative_priority = 0;
        // SAFETY: `pthread_get_qos_class_np` writes one `qos_class_t`, which
        // is a `u32`, into `class`, and one `c_int` into
        // `relative_priority`. Both live for the whole call.
        let status = unsafe {
            libc::pthread_get_qos_class_np(
                libc::pthread_self(),
                std::ptr::from_mut(&mut class).cast::<libc::qos_class_t>(),
                std::ptr::from_mut(&mut relative_priority),
            )
        };
        assert_eq!(status, 0, "the class of this thread cannot be read");
        class
    }

    #[test]
    fn the_interactive_class_holds_the_thread_that_asked_for_it() {
        // A thread of its own: the class of a thread of the test harness is
        // not this test to change.
        let class = std::thread::spawn(|| {
            set_interactive_qos().expect("the user-interactive class");
            qos_class_of_this_thread()
        })
        .join()
        .expect("the thread ends");
        assert_eq!(
            class, QOS_CLASS_USER_INTERACTIVE,
            "the class is {class:#04x}"
        );
    }

    /// Gives the CPU time of this process from `getrusage`.
    fn own_rusage() -> Duration {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        // SAFETY: `usage` is valid for writes.
        let status = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        assert_eq!(status, 0);
        // SAFETY: the call succeeded, thus it filled `usage`.
        let usage = unsafe { usage.assume_init() };
        let time = |value: libc::timeval| {
            Duration::from_secs(u64::try_from(value.tv_sec).expect("not negative"))
                + Duration::from_micros(u64::try_from(value.tv_usec).expect("not negative"))
        };
        time(usage.ru_utime) + time(usage.ru_stime)
    }
}
