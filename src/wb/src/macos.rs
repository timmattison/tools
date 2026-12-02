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

use std::ffi::{c_char, c_int, c_void};
use std::io;
use std::mem::{self, MaybeUninit};
use std::process;
use std::ptr;
use std::time::Duration;

use crate::meter::StartTime;
use crate::name::long_name;
use crate::rules::Me;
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
        effective_uid, fill_pid_list, me, real_uid, MacKernel, Timebase, LIST_SLACK, LIST_TRIES,
    };
    use crate::name::COMM_BYTES;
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
        let mut kernel = MacKernel::new().expect("the timebase of this Mac");
        let busy_until = Instant::now() + Duration::from_millis(50);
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
