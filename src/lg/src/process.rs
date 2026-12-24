//! Facts about processes: the start time, the owner, the parent, and the
//! user of this process.
//!
//! The daemon of one user watches the PIDs of other users. Thus each read
//! here works for a process of a different user.

use std::io;

use crate::ids::{Pid, StartTime, Uid};

/// The count of fields between the state (field 3) and the start time
/// (field 22) in `/proc/<pid>/stat`.
const START_TICKS_SKIP: usize = 18;

/// The size of the buffer for the path of an executable, in bytes. It is
/// `PROC_PIDPATHINFO_MAXSIZE` of `<libproc.h>`.
#[cfg(target_os = "macos")]
const PATH_BUFFER_BYTES: usize = 4096;

/// The fields of `/proc/<pid>/stat` that lg reads.
///
/// The parser is pure and compiles on each unix platform, so its tests run
/// on macOS too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcStat {
    /// The state letter, for example `R`, `S`, or `Z`.
    pub state: char,
    /// The start time of the process, in clock ticks since boot.
    pub start_ticks: u64,
}

/// Tells if a read of a file under `/proc/<pid>` failed because the process
/// does not run. The file is missing when the process ended before the open.
/// The kernel gives `ESRCH` when the process ended between the open and the
/// read, and the standard library maps `ESRCH` to no named kind.
///
/// The function is pure and compiles for the tests on each platform, so its
/// tests run on macOS too.
#[cfg(any(target_os = "linux", test))]
fn is_gone(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(libc::ESRCH)
}

/// The count of bytes of a command name that Linux keeps: `TASK_COMM_LEN`
/// less the closing NUL.
#[cfg(any(target_os = "linux", test))]
const COMM_BYTES: usize = 15;

/// Gives the part of a file name that Linux keeps as the command name of a
/// process: the first 15 bytes, or the whole name when it is shorter.
///
/// The function is pure and compiles for the tests on each platform, so its
/// tests run on macOS too.
#[cfg(any(target_os = "linux", test))]
fn comm_of(file_name: &[u8]) -> &[u8] {
    file_name.get(..COMM_BYTES).unwrap_or(file_name)
}

/// Reads the state and the start time from the text of `/proc/<pid>/stat`.
///
/// The command name is in parentheses and can hold spaces and parentheses.
/// Thus the parser splits the text after the last `)`. The first field after
/// it is the state (field 3). The start time is field 22. The function gives
/// `None` when the text is too short or a field is not valid.
#[must_use]
pub fn parse_proc_stat(text: &str) -> Option<ProcStat> {
    let after_name = text.get(text.rfind(')')?.checked_add(1)?..)?;
    let mut fields = after_name.split_whitespace();
    let state = fields.next()?.chars().next()?;
    // Field 3 is the state, so field 22 is the 19th field after it.
    // The call skips 18 fields and reads the next one.
    let start_ticks = fields.nth(START_TICKS_SKIP)?.parse().ok()?;
    Some(ProcStat { state, start_ticks })
}

/// Gives the start time of a process, or `None` when the process does not
/// run or is a zombie.
///
/// # Errors
///
/// Returns the error of the kernel when the read fails for a cause other
/// than a missing process.
pub fn start_time(pid: Pid) -> io::Result<Option<StartTime>> {
    platform::start_time(pid)
}

/// Gives the effective user of a process, or `None` when the process does
/// not run.
///
/// # Errors
///
/// Returns the error of the kernel when the read fails for a cause other
/// than a missing process.
pub fn uid_of(pid: Pid) -> io::Result<Option<Uid>> {
    platform::uid_of(pid)
}

/// Gives the command name of a process, or `None` when the process does not
/// run.
///
/// On macOS, the name is the file name of the executable, from
/// `proc_pidpath`. On Linux, it is `/proc/<pid>/comm`, which the kernel cuts
/// to 15 bytes. Both reads work for a process of a different user.
///
/// # Errors
///
/// Returns the error of the kernel when the read fails for a cause other
/// than a missing process.
pub fn command_name(pid: Pid) -> io::Result<Option<String>> {
    platform::command_name(pid)
}

#[cfg(target_os = "macos")]
mod platform {
    use std::io;
    use std::ptr;

    use crate::ids::{Pid, StartTime, Uid};

    /// The offset of the start time in `kinfo_proc`. It is the `struct timeval`
    /// `kp_proc.p_un.__p_starttime`, the first field of `struct extern_proc`
    /// in `<sys/proc.h>`. `kinfo_proc` is in `<sys/sysctl.h>`.
    const START_TIME_OFFSET: usize = 0;

    /// The offset of `p_stat` (a `c_char`) in `kinfo_proc`. In `struct
    /// extern_proc` of `<sys/proc.h>`, `p_un` takes 16 bytes, `p_vmspace` 8,
    /// `p_sigacts` 8, and `p_flag` 4, so `p_stat` is at 36.
    const STATE_OFFSET: usize = 36;

    /// The value of `p_stat` for a zombie: `SZOMB` in `<sys/proc.h>`.
    const SZOMB: u8 = 5;

    /// The count of microseconds in one second.
    const MICROS_PER_SECOND: u64 = 1_000_000;

    /// Reads a value of type `T` at `offset` of `buffer`. It gives `None`
    /// when the buffer is too short. `T` is a plain C struct, so each bit
    /// pattern is valid.
    fn read_at<T: Copy>(buffer: &[u8], offset: usize) -> Option<T> {
        let end = offset.checked_add(std::mem::size_of::<T>())?;
        let bytes = buffer.get(offset..end)?;
        // SAFETY: `bytes` holds `size_of::<T>()` bytes, so the read stays in
        // the buffer. `read_unaligned` needs no alignment. `T` is a plain C
        // struct of integers, and each bit pattern is a valid value.
        Some(unsafe { ptr::read_unaligned(bytes.as_ptr().cast::<T>()) })
    }

    /// Reads the `kinfo_proc` record of a process through `sysctl`. This read
    /// works for a process of any user. It gives an empty buffer when the
    /// process does not run.
    fn kinfo_proc(pid: Pid) -> io::Result<Vec<u8>> {
        let mut mib = [
            libc::CTL_KERN,
            libc::KERN_PROC,
            libc::KERN_PROC_PID,
            pid.get(),
        ];
        let mib_len = libc::c_uint::try_from(mib.len())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut size: libc::size_t = 0;
        // SAFETY: `mib` holds `mib_len` integers. A null buffer asks only for
        // the size, and the kernel writes only into `size`.
        let first = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                mib_len,
                ptr::null_mut(),
                &raw mut size,
                ptr::null_mut(),
                0,
            )
        };
        if first == -1 {
            return Err(io::Error::last_os_error());
        }
        let mut buffer = vec![0_u8; size];
        let mut written = buffer.len();
        // SAFETY: `buffer` has `written` bytes. The kernel writes at most
        // that many bytes and sets `written` to the count it wrote.
        let second = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                mib_len,
                buffer.as_mut_ptr().cast(),
                &raw mut written,
                ptr::null_mut(),
                0,
            )
        };
        if second == -1 {
            return Err(io::Error::last_os_error());
        }
        buffer.truncate(written);
        Ok(buffer)
    }

    /// Reads the effective user of a process with the short flavor of
    /// `proc_pidinfo`. This flavor needs no privilege for a process of
    /// another user.
    pub fn uid_of(pid: Pid) -> io::Result<Option<Uid>> {
        // SAFETY: `proc_bsdshortinfo` is a plain C struct of integers and a
        // character array, and the all-zero bit pattern is valid for it.
        let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
        let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdshortinfo>())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: `info` has `size` bytes. The kernel writes at most `size`
        // bytes into it and gives the count of bytes it wrote.
        let written = unsafe {
            libc::proc_pidinfo(
                pid.get(),
                libc::PROC_PIDT_SHORTBSDINFO,
                0,
                (&raw mut info).cast(),
                size,
            )
        };
        if written <= 0 {
            let error = io::Error::last_os_error();
            return if written == 0 || error.raw_os_error() == Some(libc::ESRCH) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        if written < size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the kernel gave a short process record",
            ));
        }
        Ok(Some(Uid::new(info.pbsi_uid)))
    }

    /// Reads the path of the executable of a process with `proc_pidpath`,
    /// and gives its file name. This flavor of `proc_pidinfo` needs no
    /// privilege for a process of another user.
    pub fn command_name(pid: Pid) -> io::Result<Option<String>> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::path::Path;

        let mut buffer = vec![0_u8; super::PATH_BUFFER_BYTES];
        let size = u32::try_from(buffer.len())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: `buffer` has `size` bytes. The kernel writes at most `size`
        // bytes into it and gives the count of bytes it wrote.
        let written = unsafe { libc::proc_pidpath(pid.get(), buffer.as_mut_ptr().cast(), size) };
        let Ok(length @ 1..) = usize::try_from(written) else {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(libc::ESRCH) {
                Ok(None)
            } else {
                Err(error)
            };
        };
        buffer.truncate(length);
        let name = Path::new(OsStr::from_bytes(&buffer))
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Some(name))
    }

    pub fn start_time(pid: Pid) -> io::Result<Option<StartTime>> {
        let record = kinfo_proc(pid)?;
        if record.is_empty() {
            return Ok(None);
        }
        let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
        let state = read_at::<u8>(&record, STATE_OFFSET)
            .ok_or_else(|| bad("the process record is too short for a state"))?;
        if state == SZOMB {
            return Ok(None);
        }
        let stamp = read_at::<libc::timeval>(&record, START_TIME_OFFSET)
            .ok_or_else(|| bad("the process record is too short for a start time"))?;
        let seconds = u64::try_from(stamp.tv_sec).map_err(|_| bad("the start time is negative"))?;
        let micros = u64::try_from(stamp.tv_usec).map_err(|_| bad("the start time is negative"))?;
        let total = seconds
            .checked_mul(MICROS_PER_SECOND)
            .and_then(|value| value.checked_add(micros))
            .ok_or_else(|| bad("the start time is too large"))?;
        Ok(Some(StartTime::from_raw(total)))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs;
    use std::io;
    use std::os::unix::fs::MetadataExt;

    use crate::ids::{Pid, StartTime, Uid};

    use super::{is_gone, parse_proc_stat};

    pub fn uid_of(pid: Pid) -> io::Result<Option<Uid>> {
        match fs::metadata(format!("/proc/{pid}")) {
            Ok(metadata) => Ok(Some(Uid::new(metadata.uid()))),
            Err(error) if is_gone(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn command_name(pid: Pid) -> io::Result<Option<String>> {
        match fs::read(format!("/proc/{pid}/comm")) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                Ok(Some(text.strip_suffix('\n').unwrap_or(&text).to_owned()))
            }
            Err(error) if is_gone(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn start_time(pid: Pid) -> io::Result<Option<StartTime>> {
        let text = match fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(text) => text,
            Err(error) if is_gone(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let stat = parse_proc_stat(&text).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "the stat file is not valid")
        })?;
        if matches!(stat.state, 'Z' | 'X') {
            return Ok(None);
        }
        Ok(Some(StartTime::from_raw(stat.start_ticks)))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod platform {
    use std::io;

    use crate::ids::{Pid, StartTime, Uid};

    pub fn start_time(_pid: Pid) -> io::Result<Option<StartTime>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn uid_of(_pid: Pid) -> io::Result<Option<Uid>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn command_name(_pid: Pid) -> io::Result<Option<String>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Gives the command name that the kernel gives to a daemon that this
/// process starts, or `None` when lg cannot read it.
///
/// The client starts the daemon from `std::env::current_exe`, thus the
/// daemon has the file name of that binary. A copy of lg with another file
/// name makes a daemon with that name. On Linux, the name is cut to 15 bytes,
/// as the kernel cuts it. The path is the resolved path, because the client
/// starts the daemon from the resolved path.
#[must_use]
pub fn daemon_command_name() -> Option<String> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let bytes = path.file_name()?.as_bytes();
    #[cfg(target_os = "linux")]
    let bytes = comm_of(bytes);
    let name = String::from_utf8_lossy(bytes).into_owned();
    (!name.is_empty()).then_some(name)
}

/// Gives the parent of this process, or `None` when the parent is not a
/// valid PID.
#[must_use]
pub fn parent() -> Option<Pid> {
    i32::try_from(std::os::unix::process::parent_id())
        .ok()
        .and_then(Pid::new)
}

/// Gives the PID of this process.
///
/// # Panics
///
/// Never in practice: the kernel gives each process a PID from 1 to
/// `i32::MAX`.
#[must_use]
pub fn this_process() -> Pid {
    i32::try_from(std::process::id())
        .ok()
        .and_then(Pid::new)
        .expect("the kernel gives each process a PID that is more than 0")
}

/// Gives the effective user of this process.
#[must_use]
pub fn current_uid() -> Uid {
    // SAFETY: `geteuid` takes nothing, always works, and changes nothing.
    Uid::new(unsafe { libc::geteuid() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parser_reads_a_plain_line() {
        let line = "1234 (bash) S 1 1234 1234 34816 1234 4194304 100 0 0 0 1 2 0 0 20 0 1 0 98765 1000 100 18446744073709551615";
        assert_eq!(
            parse_proc_stat(line),
            Some(ProcStat {
                state: 'S',
                start_ticks: 98765
            })
        );
    }

    /// Builds a stat line with the given command name.
    fn line_for(name: &str) -> String {
        format!("77 ({name}) Z 1 77 77 0 -1 4194560 0 0 0 0 0 0 0 0 20 0 1 0 424242 0 0 18446744073709551615")
    }

    #[test]
    fn the_parser_reads_a_name_with_a_space_a_parenthesis_or_multibyte_text() {
        for name in ["a b", "x) (y", "日本語"] {
            assert_eq!(
                parse_proc_stat(&line_for(name)),
                Some(ProcStat {
                    state: 'Z',
                    start_ticks: 424_242
                }),
                "name {name:?}"
            );
        }
    }

    #[test]
    fn the_parser_gives_none_for_a_text_that_is_cut_short() {
        assert_eq!(parse_proc_stat("77 (bash) S 1 77"), None);
        assert_eq!(parse_proc_stat("77 (bash"), None);
        assert_eq!(parse_proc_stat(""), None);
    }

    #[test]
    fn this_process_has_a_start_time() {
        assert!(matches!(start_time(this_process()), Ok(Some(_))));
    }

    #[test]
    fn a_process_of_another_user_has_a_start_time() {
        let init = Pid::new(1).unwrap();
        assert!(matches!(start_time(init), Ok(Some(_))));
    }

    /// The life of a [`Sleeper`]. It is longer than each wait of a test, so the
    /// child still runs at the end of the wait.
    const SLEEP_SECONDS: &str = "600";

    /// A child that sleeps. The drop kills and reaps it on every path.
    struct Sleeper(std::process::Child);

    impl Sleeper {
        fn start() -> Self {
            let child = childenv::fixture_command("sleep")
                .arg(SLEEP_SECONDS)
                .stdin(std::process::Stdio::null())
                .spawn()
                .unwrap();
            Self(child)
        }

        fn pid(&self) -> Pid {
            Pid::new(i32::try_from(self.0.id()).unwrap()).unwrap()
        }
    }

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_start_time_of_a_child_is_between_the_clock_before_and_after_its_spawn() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let micros = |at: SystemTime| {
            u64::try_from(at.duration_since(UNIX_EPOCH).unwrap().as_micros()).unwrap()
        };
        let before = micros(SystemTime::now());
        let child = Sleeper::start();
        let after = micros(SystemTime::now());
        let started = start_time(child.pid()).unwrap().unwrap().raw();
        assert!(
            (before..=after).contains(&started),
            "{started} is not in {before}..={after}"
        );
    }

    #[test]
    fn a_process_that_ended_has_no_start_time_also_before_its_parent_reaps_it() {
        use std::time::{Duration, Instant};

        let mut child = Sleeper::start();
        let pid = child.pid();
        assert!(matches!(start_time(pid), Ok(Some(_))));
        child.0.kill().unwrap();
        // The child is not reaped yet: it is a zombie until `wait`.
        let bound = Instant::now() + Duration::from_secs(10);
        while matches!(start_time(pid), Ok(Some(_))) {
            assert!(Instant::now() < bound, "the zombie still has a start time");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(start_time(pid), Ok(None)));
        child.0.wait().unwrap();
        assert!(matches!(start_time(pid), Ok(None)));
    }

    #[test]
    fn the_owner_of_this_process_is_the_current_user() {
        assert_eq!(uid_of(this_process()).unwrap(), Some(current_uid()));
    }

    #[test]
    fn the_owner_of_the_init_process_is_root() {
        let init = Pid::new(1).unwrap();
        assert_eq!(uid_of(init).unwrap(), Some(Uid::new(0)));
    }

    #[test]
    fn a_process_that_ended_has_no_owner() {
        let child = Sleeper::start();
        let pid = child.pid();
        drop(child);
        assert_eq!(uid_of(pid).unwrap(), None);
    }

    /// On Linux, `spawn` can return before the kernel writes the new command
    /// name of the child. Until then, the child has the name of the test thread.
    /// Thus the test reads the name until it is the name of the program. The
    /// bound only catches a hang.
    #[test]
    fn the_command_name_of_a_child_is_the_name_of_its_program() {
        use std::time::{Duration, Instant};

        let child = Sleeper::start();
        let bound = Instant::now() + Duration::from_secs(60);
        loop {
            let name = command_name(child.pid()).unwrap();
            if name.as_deref() == Some("sleep") {
                break;
            }
            assert!(Instant::now() < bound, "the last name was {name:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Linux cuts the name to 15 bytes, thus the name is the start of the
    /// file name, and on macOS it is the whole file name.
    #[test]
    fn the_command_name_of_this_process_starts_the_file_name_of_its_executable() {
        let exe = std::env::current_exe().unwrap();
        let file_name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let name = command_name(this_process())
            .unwrap()
            .expect("this process runs");
        assert!(!name.is_empty());
        assert!(
            file_name.starts_with(&name),
            "{name:?} does not start {file_name:?}"
        );
    }

    #[test]
    fn linux_keeps_15_bytes_of_a_file_name() {
        assert_eq!(comm_of(b"lg-0123456789abcdef"), b"lg-0123456789ab");
        assert_eq!(comm_of(b"lg-dev"), b"lg-dev");
        assert_eq!(comm_of(b"lg-0123456789ab"), b"lg-0123456789ab");
    }

    #[test]
    fn the_daemon_command_name_is_the_command_name_of_this_process() {
        assert_eq!(
            daemon_command_name(),
            Some(command_name(this_process()).unwrap().unwrap())
        );
    }

    #[test]
    fn a_process_of_another_user_has_a_command_name() {
        let init = Pid::new(1).unwrap();
        let name = command_name(init).unwrap();
        assert!(
            name.as_deref().is_some_and(|name| !name.is_empty()),
            "{name:?}"
        );
    }

    #[test]
    fn a_process_that_ended_has_no_command_name() {
        let child = Sleeper::start();
        let pid = child.pid();
        drop(child);
        assert_eq!(command_name(pid).unwrap(), None);
    }

    /// Linux gives `ESRCH` for a read of `/proc/<pid>/comm` or
    /// `/proc/<pid>/stat` when the process ends between the open and the
    /// read. That process does not run, as a missing file says.
    #[test]
    fn a_missing_file_and_esrch_both_mean_that_the_process_is_gone() {
        assert!(is_gone(&io::Error::from(io::ErrorKind::NotFound)));
        assert!(is_gone(&io::Error::from_raw_os_error(libc::ESRCH)));
        assert!(!is_gone(&io::Error::from_raw_os_error(libc::EACCES)));
    }
}
