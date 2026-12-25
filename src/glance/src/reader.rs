//! The reader of the kernel: the CPU tick counters, the memory pressure, and the
//! load average with the number of cores.
//!
//! Each platform has its own [`Reader`], with the same interface.
//!
//! - On macOS, the reader calls the kernel through libc.
//! - On Linux, the reader reads five files of `/proc`, and
//!   [`crate::procfs`] parses their text. It needs no unsafe code and no
//!   child process.

use std::fmt;

use crate::host::HostName;
use crate::live::Kernel;
use crate::procfs::ParseError;
use crate::sample::Reading;

#[cfg(target_os = "linux")]
pub use linux::Reader;
#[cfg(target_os = "macos")]
pub use macos::Reader;

/// The reason that a read of the kernel failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    /// The name of the kernel call or the path of the file that failed.
    call: &'static str,
    /// What went wrong, in words.
    reason: String,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot read {}: {}", self.call, self.reason)
    }
}

impl std::error::Error for ReadError {}

impl From<ParseError> for ReadError {
    fn from(error: ParseError) -> ReadError {
        ReadError {
            call: error.file(),
            reason: error.reason().to_owned(),
        }
    }
}

impl Kernel for Reader {
    type Error = ReadError;

    fn read(&self) -> Result<Reading, ReadError> {
        Reader::read(self)
    }

    fn host_name(&self) -> &HostName {
        Reader::host_name(self)
    }
}

impl Default for Reader {
    fn default() -> Reader {
        Reader::new()
    }
}

/// The reader of macOS, through libc.
#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::CStr;
    use std::io;
    use std::mem::{size_of, MaybeUninit};
    use std::num::NonZeroU32;
    use std::ptr;

    use super::ReadError;
    use crate::cpu::Ticks;
    use crate::host::HostName;
    use crate::load::Load;
    use crate::sample::Reading;

    /// The name of the call that reads the CPU tick counters.
    const CPU_CALL: &str = "host_statistics";

    /// The `sysctl` that holds the pressure level of the memory.
    const PRESSURE_LEVEL: &CStr = c"kern.memorystatus_vm_pressure_level";

    /// The `sysctl` that holds the percentage of the memory that is free.
    const FREE_PERCENT: &CStr = c"kern.memorystatus_level";

    /// The name of the call that reads the load averages.
    const LOAD_CALL: &str = "getloadavg";

    /// The `sysctl` that holds the number of logical CPUs that are online.
    const CORES: &CStr = c"hw.logicalcpu";

    /// The index of the user ticks in `cpu_ticks`.
    const USER_INDEX: usize = libc::CPU_STATE_USER as usize;

    /// The index of the system ticks in `cpu_ticks`.
    const SYSTEM_INDEX: usize = libc::CPU_STATE_SYSTEM as usize;

    /// The index of the idle ticks in `cpu_ticks`.
    const IDLE_INDEX: usize = libc::CPU_STATE_IDLE as usize;

    /// The index of the nice ticks in `cpu_ticks`.
    const NICE_INDEX: usize = libc::CPU_STATE_NICE as usize;

    /// A reader of the kernel values that `glance` shows.
    #[derive(Debug)]
    pub struct Reader {
        /// The port of this host. `new` asks for it once.
        host: libc::mach_port_t,
        /// The short name of this host. `new` reads it once.
        host_name: HostName,
    }

    impl Reader {
        /// Makes a reader.
        ///
        /// The reader calls `mach_host_self` once and keeps the port. Each call
        /// adds a user reference to the host port right. At one sample each
        /// second, a call on each read can reach the limit of the reference count
        /// within a day.
        #[must_use]
        pub fn new() -> Reader {
            #[expect(
                deprecated,
                reason = "libc asks for the mach2 crate, which this workspace does not take. The call is the one entrance to the port of the host"
            )]
            // SAFETY: `mach_host_self` takes no argument and gives the port of
            // this host.
            let host = unsafe { libc::mach_host_self() };
            Reader {
                host,
                host_name: read_host_name(),
            }
        }

        /// The short name of this host, as `hostname -s` gives it.
        ///
        /// `new` reads the name once, so this call reads nothing.
        #[must_use]
        pub fn host_name(&self) -> &HostName {
            &self.host_name
        }

        /// Reads the CPU tick counters, the memory pressure, and the load.
        ///
        /// # Errors
        ///
        /// Returns an error if a kernel call fails or gives a value of the wrong size.
        pub fn read(&self) -> Result<Reading, ReadError> {
            let ticks = self.read_ticks()?;
            Ok(Reading {
                ticks,
                pressure_level: read_i32_sysctl(PRESSURE_LEVEL)?,
                free_percent: read_i32_sysctl(FREE_PERCENT)?,
                load: read_load()?,
            })
        }

        /// Reads the CPU tick counters of the host.
        fn read_ticks(&self) -> Result<Ticks, ReadError> {
            let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
            // A structure of zeros is a valid value of every field.
            let mut info = MaybeUninit::<libc::host_cpu_load_info>::zeroed();
            // SAFETY: `self.host` is the port of this host. The pointer names one
            // whole `host_cpu_load_info` of this function, and `count` states its
            // size in the units that the call reads. The call writes no more.
            let answer = unsafe {
                libc::host_statistics(
                    self.host,
                    libc::HOST_CPU_LOAD_INFO,
                    info.as_mut_ptr().cast::<libc::integer_t>(),
                    &mut count,
                )
            };
            if answer != libc::KERN_SUCCESS {
                return Err(ReadError {
                    call: CPU_CALL,
                    reason: format!("the call ended with {answer}"),
                });
            }
            // SAFETY: the call answered with success, and every field that it did
            // not write holds the zero that this function wrote first.
            let info = unsafe { info.assume_init() };
            Ok(Ticks {
                user: info.cpu_ticks[USER_INDEX],
                system: info.cpu_ticks[SYSTEM_INDEX],
                idle: info.cpu_ticks[IDLE_INDEX],
                nice: info.cpu_ticks[NICE_INDEX],
            })
        }
    }

    /// Reads the 1-minute load average and the number of logical CPUs that are
    /// online.
    fn read_load() -> Result<Load, ReadError> {
        let mut average = 0.0;
        // SAFETY: the pointer names one `f64` of this function, and the call writes
        // no more than the one value that the second argument states.
        let count = unsafe { libc::getloadavg(&mut average, 1) };
        if count != 1 {
            return Err(ReadError {
                call: LOAD_CALL,
                reason: format!("the call ended with {count}"),
            });
        }
        let raw = read_i32_sysctl(CORES)?;
        let cores = u32::try_from(raw)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(|| ReadError {
                call: sysctl_name(CORES),
                reason: format!("the kernel gave {raw} cores"),
            })?;
        Load::new(average, cores).ok_or_else(|| ReadError {
            call: LOAD_CALL,
            reason: format!("the call gave {average}, which is not a load average"),
        })
    }

    /// The size of the buffer that receives the name of the host.
    const HOST_NAME_BUFFER: usize = 256;

    /// Reads the short name of this host through `gethostname`.
    ///
    /// If the call fails, the name is empty, and the result is `unknown`.
    fn read_host_name() -> HostName {
        let mut buffer = [0_u8; HOST_NAME_BUFFER];
        // SAFETY: the pointer names a buffer of this function, and the length
        // states its size in bytes. The call writes no more than that.
        let answer =
            unsafe { libc::gethostname(buffer.as_mut_ptr().cast::<libc::c_char>(), buffer.len()) };
        if answer != 0 {
            return HostName::from_raw(b"");
        }
        let end = buffer
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(buffer.len());
        HostName::from_raw(buffer.get(..end).unwrap_or_default())
    }

    /// The name of a `sysctl` for the text of an error.
    fn sysctl_name(name: &'static CStr) -> &'static str {
        name.to_str().unwrap_or("sysctl")
    }

    /// Reads the `i32` value of the `sysctl` `name`.
    fn read_i32_sysctl(name: &'static CStr) -> Result<i32, ReadError> {
        let call = sysctl_name(name);
        let mut value: i32 = 0;
        let mut size = size_of::<i32>();
        // SAFETY: `name` is a C string. The pointer names one `i32` of this
        // function, and `size` states how many bytes the call can write. The last
        // two arguments are the value to write, and this call writes nothing.
        let answer = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                ptr::from_mut(&mut value).cast::<libc::c_void>(),
                &mut size,
                ptr::null_mut(),
                0,
            )
        };
        if answer != 0 {
            return Err(ReadError {
                call,
                reason: io::Error::last_os_error().to_string(),
            });
        }
        if size != size_of::<i32>() {
            return Err(ReadError {
                call,
                reason: format!(
                    "the kernel wrote {size} bytes, and the value holds {}",
                    size_of::<i32>()
                ),
            });
        }
        Ok(value)
    }
}

/// The reader of Linux, through five files of `/proc`.
#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io;

    use super::ReadError;
    use crate::host::HostName;
    use crate::procfs::{
        self, HOSTNAME_PATH, LOADAVG_PATH, MEMINFO_PATH, PRESSURE_PATH, STAT_PATH,
    };
    use crate::sample::Reading;

    /// A reader of the kernel values that `glance` shows.
    #[derive(Debug)]
    pub struct Reader {
        /// The short name of this host. `new` reads it once.
        host_name: HostName,
    }

    impl Reader {
        /// Makes a reader.
        ///
        /// The reader reads `/proc/sys/kernel/hostname` once. If that read
        /// fails, the name is `unknown`.
        #[must_use]
        pub fn new() -> Reader {
            let hostname = fs::read(HOSTNAME_PATH).unwrap_or_default();
            Reader {
                host_name: procfs::host_name(&hostname),
            }
        }

        /// The short name of this host, as `hostname -s` gives it.
        ///
        /// `new` reads the name once, so this call reads nothing.
        #[must_use]
        pub fn host_name(&self) -> &HostName {
            &self.host_name
        }

        /// Reads the CPU tick counters, the memory pressure, and the load.
        ///
        /// A kernel that gives no pressure value gives the unknown level, and
        /// the read does not fail. Such a kernel has no `/proc/pressure/memory`,
        /// or it refuses the read of that file with `EOPNOTSUPP`.
        ///
        /// # Errors
        ///
        /// Returns an error if a file cannot be read, or if its text does not
        /// parse.
        pub fn read(&self) -> Result<Reading, ReadError> {
            let stat = read_text(STAT_PATH)?;
            let meminfo = read_text(MEMINFO_PATH)?;
            let loadavg = read_text(LOADAVG_PATH)?;
            let pressure = pressure_text(fs::read_to_string(PRESSURE_PATH))?;
            Ok(procfs::reading(
                &stat,
                &meminfo,
                &loadavg,
                pressure.as_deref(),
            )?)
        }
    }

    /// The pressure text, from the result of the read of `PRESSURE_PATH`.
    ///
    /// `Ok(None)` is a kernel that gives no pressure value. A kernel without
    /// pressure stall information has no file. A kernel that starts with it
    /// off can keep the file, and refuse its read with `EOPNOTSUPP`.
    ///
    /// # Errors
    ///
    /// Returns an error for each other failed read.
    fn pressure_text(read: io::Result<String>) -> Result<Option<String>, ReadError> {
        match read {
            Ok(text) => Ok(Some(text)),
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    || error.raw_os_error() == Some(libc::EOPNOTSUPP) =>
            {
                Ok(None)
            }
            Err(error) => Err(io_error(PRESSURE_PATH, &error)),
        }
    }

    /// The text of the file at `path`.
    fn read_text(path: &'static str) -> Result<String, ReadError> {
        fs::read_to_string(path).map_err(|error| io_error(path, &error))
    }

    /// The error of a failed read of the file at `path`.
    fn io_error(path: &'static str, error: &io::Error) -> ReadError {
        ReadError {
            call: path,
            reason: error.to_string(),
        }
    }

    #[cfg(test)]
    mod tests {
        use std::io;

        use super::pressure_text;
        use crate::procfs::PRESSURE_PATH;

        #[test]
        fn the_text_of_the_pressure_file_is_the_pressure_value() {
            let text = "some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n".to_owned();
            assert_eq!(pressure_text(Ok(text.clone())), Ok(Some(text)));
        }

        #[test]
        fn a_kernel_with_no_pressure_file_gives_no_pressure_value() {
            let missing = io::Error::from_raw_os_error(libc::ENOENT);
            assert_eq!(pressure_text(Err(missing)), Ok(None));
        }

        /// A kernel that starts with pressure stall information off can keep
        /// the file, and refuse its read.
        #[test]
        fn a_kernel_that_refuses_the_read_gives_no_pressure_value() {
            let refused = io::Error::from_raw_os_error(libc::EOPNOTSUPP);
            assert_eq!(pressure_text(Err(refused)), Ok(None));
        }

        #[test]
        fn each_other_failed_read_of_the_pressure_file_is_an_error() {
            let denied = io::Error::from_raw_os_error(libc::EACCES);
            let error = pressure_text(Err(denied)).expect_err("a denied read fails");
            let start = format!("cannot read {PRESSURE_PATH}: ");
            assert!(error.to_string().starts_with(&start), "{error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The raw pressure levels that a read of this host can give.
    ///
    /// A Linux kernel that gives no pressure text gives the unknown level.
    fn levels() -> Vec<i32> {
        let known = [1, 2, 4];
        let no_pressure_text = cfg!(target_os = "linux")
            && std::fs::read_to_string(crate::procfs::PRESSURE_PATH).is_err();
        known
            .into_iter()
            .chain(no_pressure_text.then_some(crate::procfs::RAW_UNKNOWN))
            .collect()
    }

    #[test]
    fn the_host_name_is_the_answer_of_hostname_s() {
        let output = childenv::fixture_command("hostname")
            .arg("-s")
            .output()
            .expect("hostname runs");
        let expected = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        assert_eq!(Reader::new().host_name().as_str(), expected);
    }

    #[test]
    fn two_reads_of_this_host_give_levels_and_percentages_in_range() {
        let reader = Reader::new();
        let levels = levels();
        for _ in 0..2 {
            let reading = reader.read().expect("the kernel answers");
            assert!(
                levels.contains(&reading.pressure_level),
                "level {}",
                reading.pressure_level
            );
            assert!(
                (0..=100).contains(&reading.free_percent),
                "free {}",
                reading.free_percent
            );
        }
    }

    /// The threads that this process can run at the same time are never more than
    /// the logical CPUs that are online.
    #[test]
    fn a_read_of_this_host_gives_a_load_and_the_cores() {
        let load = Reader::new().read().expect("the kernel answers").load;
        assert!(load.average() >= 0.0, "{load:?}");
        assert!(load.cores().get() >= 1, "{load:?}");
        let parallel = std::thread::available_parallelism().expect("a number of threads");
        let cores = usize::try_from(load.cores().get()).expect("a small number");
        assert!(cores >= parallel.get(), "{cores} cores, {parallel} threads");
    }

    #[test]
    fn a_parse_error_keeps_the_file_and_the_reason() {
        let error = crate::procfs::ticks("").expect_err("no cpu line");
        let read = ReadError::from(error.clone());
        assert_eq!(
            read.to_string(),
            format!("cannot read {}: {}", error.file(), error.reason())
        );
    }
}
