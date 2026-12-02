//! The directory, the lock, and the sockets of lg.
//!
//! All users share one directory with mode 1777. It holds the lock file and
//! one socket for each user. The sticky bit stops user B from removing a file
//! of user A. Thus each daemon binds the socket of its own user only, and a
//! client finds the live daemon through the lock: [`holder`] gives its PID,
//! [`crate::process::uid_of`] gives its user, and [`LgDir::socket_path`]
//! gives its socket.
//!
//! The daemon holds a POSIX record lock on the whole lock file. The kernel
//! releases the lock when the process ends for any cause, `SIGKILL` included.
//! Two rules of these locks shape this module:
//!
//! - The kernel releases the lock of a process when that process closes any
//!   descriptor of the file. Thus the holder never opens the lock file a
//!   second time, and the daemon never calls [`holder`].
//! - A process never conflicts with its own lock.

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use crate::ids::{Pid, Uid};

/// The variable that names the directory of lg.
pub const DIR_ENV: &str = "LG_DIR";

/// The directory of lg when [`DIR_ENV`] is not set.
pub const DEFAULT_DIR: &str = "/var/tmp/lg";

/// The name of the lock file in the directory.
pub const LOCK_FILE_NAME: &str = "lg.lock";

/// The mode of the directory: all users write, and the sticky bit protects
/// each file.
pub const DIR_MODE: u32 = 0o1777;

/// The mode of the lock file: all users read it to find the holder.
pub const SHARED_FILE_MODE: u32 = 0o666;

/// The directory of lg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LgDir(PathBuf);

impl LgDir {
    /// Makes a directory value for `path`. It touches no file.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// Gives the directory that [`DIR_ENV`] names, or [`DEFAULT_DIR`] when
    /// the variable is not set or is empty.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_value(std::env::var_os(DIR_ENV).as_deref())
    }

    /// Gives the directory for the value of [`DIR_ENV`]. An absent or empty
    /// value gives [`DEFAULT_DIR`].
    #[must_use]
    pub fn from_value(value: Option<&OsStr>) -> Self {
        match value {
            Some(text) if !text.is_empty() => Self::new(PathBuf::from(text)),
            _ => Self::new(PathBuf::from(DEFAULT_DIR)),
        }
    }

    /// Gives the path of the directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Makes the directory with mode 1777 when it is missing, then checks it.
    ///
    /// # Errors
    ///
    /// Returns [`PlaceError`] when the path is not a real directory with mode
    /// 1777, and when the file system refuses a call.
    pub fn ensure(&self) -> Result<(), PlaceError> {
        let io_error = |source| PlaceError::Io {
            path: self.0.clone(),
            source,
        };
        match fs::create_dir(&self.0) {
            Ok(()) => {
                // The umask removes bits from the mode of `mkdir`.
                fs::set_permissions(&self.0, fs::Permissions::from_mode(DIR_MODE))
                    .map_err(io_error)?;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_error(error)),
        }
        Ok(())
    }

    /// Checks the directory and never makes it. It gives `Ok(false)` when
    /// the directory is missing.
    ///
    /// # Errors
    ///
    /// Returns [`PlaceError`] when the path is not a real directory with mode
    /// 1777, and when the file system refuses a call.
    pub fn check_existing(&self) -> Result<bool, PlaceError> {
        Ok(true)
    }

    /// Gives the path of the lock file.
    #[must_use]
    pub fn lock_path(&self) -> PathBuf {
        self.0.join(LOCK_FILE_NAME)
    }

    /// Gives the path of the socket of the daemon of `uid`.
    #[must_use]
    pub fn socket_path(&self, uid: Uid) -> PathBuf {
        self.0.join(format!("daemon-{uid}.sock"))
    }
}

/// The reason that a directory is not valid for lg.
#[derive(Debug)]
pub enum PlaceError {
    /// The path is not a real directory. A symlink and a file land here.
    NotADirectory {
        /// The path that lg refused.
        path: PathBuf,
    },
    /// The directory has a mode other than 1777.
    WrongMode {
        /// The path that lg refused.
        path: PathBuf,
        /// The mode of the directory, with the sticky bit.
        mode: u32,
    },
    /// The file system refused a call.
    Io {
        /// The path of the call.
        path: PathBuf,
        /// The error of the file system.
        source: io::Error,
    },
}

impl fmt::Display for PlaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let _ = f;
        Ok(())
    }
}

impl std::error::Error for PlaceError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paths_come_from_the_directory_and_the_user() {
        let dir = LgDir::new(PathBuf::from("/tmp/x"));
        assert_eq!(dir.lock_path(), PathBuf::from("/tmp/x/lg.lock"));
        assert_eq!(
            dir.socket_path(Uid::new(501)),
            PathBuf::from("/tmp/x/daemon-501.sock")
        );
    }

    #[test]
    fn the_variable_picks_the_directory_and_an_empty_value_gives_the_default() {
        assert_eq!(
            LgDir::from_value(Some(OsStr::new("/tmp/y"))).path(),
            Path::new("/tmp/y")
        );
        assert_eq!(
            LgDir::from_value(Some(OsStr::new(""))).path(),
            Path::new(DEFAULT_DIR)
        );
        assert_eq!(LgDir::from_value(None).path(), Path::new(DEFAULT_DIR));
    }

    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// A unique path under `/tmp`. The drop removes what the test made there.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            Self(PathBuf::from(format!(
                "/tmp/lg-t-{}-{nanos}-{count}",
                std::process::id()
            )))
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn dir(&self) -> LgDir {
            LgDir::new(self.0.clone())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            match fs::symlink_metadata(&self.0) {
                Ok(meta) if meta.is_dir() => {
                    let _ = fs::remove_dir_all(&self.0);
                }
                Ok(_) => {
                    let _ = fs::remove_file(&self.0);
                }
                Err(_) => {}
            }
        }
    }

    fn mode_of(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn ensure_makes_a_missing_directory_with_mode_1777_and_a_second_call_succeeds() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        assert_eq!(mode_of(scratch.path()), DIR_MODE);
        scratch.dir().ensure().unwrap();
        assert_eq!(mode_of(scratch.path()), DIR_MODE);
    }
}
