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
        // SAFETY: a null buffer of no bytes asks only for the count.
        let estimate = unsafe { libc::proc_listallpids(ptr::null_mut(), 0) };
        let estimate = usize::try_from(estimate).map_err(|_| io::Error::last_os_error())?;
        let mut capacity = estimate.saturating_add(LIST_SLACK);
        for _ in 0..LIST_TRIES {
            self.pids.resize(capacity, 0);
            let bytes = capacity
                .checked_mul(mem::size_of::<libc::pid_t>())
                .and_then(|bytes| c_int::try_from(bytes).ok())
                .ok_or_else(|| io::Error::other("the process list is too large"))?;
            // SAFETY: the buffer holds `capacity` process IDs, which is
            // `bytes` bytes, and the call writes at most that many.
            let count =
                unsafe { libc::proc_listallpids(self.pids.as_mut_ptr().cast::<c_void>(), bytes) };
            let count = usize::try_from(count).map_err(|_| io::Error::last_os_error())?;
            if count < capacity {
                self.pids.truncate(count);
                return Ok(&self.pids);
            }
            capacity = capacity.saturating_mul(2);
        }
        Err(io::Error::other(
            "the process list did not fit into its buffer",
        ))
    }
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

    use super::{effective_uid, me, real_uid, MacKernel, Timebase};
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
