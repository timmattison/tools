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
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

use crate::ids::{Pid, Uid};
use crate::process;
use crate::refusal::{Kind, LockHolder, Refusal, Unfit};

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

/// The permission bits of a mode, with the sticky bit and without the type.
const MODE_BITS: u32 = 0o7777;

/// The time that [`LgDir::ensure`] waits for the mode of a directory that
/// another process made a moment ago.
const MODE_GRACE: Duration = Duration::from_millis(500);

/// The pause between two looks at the mode of the directory.
const MODE_POLL_PAUSE: Duration = Duration::from_millis(5);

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
    /// A directory with a wrong mode gets a short grace first, because
    /// another process can be between its `mkdir` and its `chmod`.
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
        // Another process can have made the directory a moment ago and not
        // set its mode yet. Wait a short time for it before a refusal.
        let end = Instant::now() + MODE_GRACE;
        loop {
            match self.check_existing() {
                Err(PlaceError::WrongMode { .. }) if Instant::now() < end => {
                    thread::sleep(MODE_POLL_PAUSE);
                }
                result => return result.map(drop),
            }
        }
    }

    /// Checks the directory and never makes it. It gives `Ok(false)` when
    /// the directory is missing.
    ///
    /// # Errors
    ///
    /// Returns [`PlaceError`] when the path is not a real directory with mode
    /// 1777, and when the file system refuses a call.
    pub fn check_existing(&self) -> Result<bool, PlaceError> {
        let metadata = match fs::symlink_metadata(&self.0) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(source) => {
                return Err(PlaceError::Io {
                    path: self.0.clone(),
                    source,
                })
            }
        };
        if !metadata.file_type().is_dir() {
            return Err(PlaceError::NotADirectory {
                path: self.0.clone(),
            });
        }
        let mode = metadata.permissions().mode() & MODE_BITS;
        if mode != DIR_MODE {
            return Err(PlaceError::WrongMode {
                path: self.0.clone(),
                mode,
            });
        }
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
        match self {
            Self::NotADirectory { path } => write!(
                f,
                "lg refuses {}: it is not a directory with mode 1777",
                path.display()
            ),
            Self::WrongMode { path, mode } => write!(
                f,
                "lg refuses {}: it is not a directory with mode 1777 (its mode is {mode:04o})",
                path.display()
            ),
            Self::Io { path, source } => {
                write!(f, "lg cannot use {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for PlaceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The `l_whence` of a lock record that starts at the start of the file. This
/// is `SEEK_SET`, which `libc` gives as a wider integer than the field.
const FROM_THE_START: libc::c_short = 0;

/// How many times [`claim`] tries again when the holder ends between the
/// refusal of the lock and the look at the holder.
const CLAIM_ATTEMPTS: u32 = 10;

/// Gives a lock kind such as `F_WRLCK` as the `l_type` of a record. `libc`
/// gives the constant as a `c_short` on macOS and as a `c_int` on Linux.
fn kind(raw: impl TryInto<libc::c_short>) -> libc::c_short {
    // Each lock constant is a small number, so the conversion never fails.
    raw.try_into().unwrap_or(0)
}

/// Gives a lock record of the kind `l_type` that covers the whole file.
fn whole_file(l_type: libc::c_short) -> libc::flock {
    libc::flock {
        l_start: 0,
        l_len: 0,
        l_pid: 0,
        l_type,
        l_whence: FROM_THE_START,
    }
}

/// Gives the PID of the process that holds the lock of `file`, or `None` when
/// no other process holds it.
fn holder_of(file: &File) -> io::Result<Option<Pid>> {
    let mut record = whole_file(kind(libc::F_WRLCK));
    // SAFETY: The descriptor is open for the life of `file`. `F_GETLK` takes a
    // pointer to one `flock` record, and the kernel writes only into that
    // record.
    let result =
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, ptr::from_mut(&mut record)) };
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    if record.l_type == kind(libc::F_UNLCK) {
        return Ok(None);
    }
    Pid::new(record.l_pid).map(Some).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the kernel gave the PID {} as the holder", record.l_pid),
        )
    })
}

/// The lock that the daemon holds while it runs. A drop closes the file, and
/// the kernel then releases the lock.
#[derive(Debug)]
pub struct Claim {
    _file: File,
}

/// The reason that [`claim`] did not get the lock.
#[derive(Debug)]
pub enum ClaimError {
    /// Another process holds the lock.
    Held(Pid),
    /// The lock file cannot be opened, or the kernel refused the call.
    Io(io::Error),
}

impl fmt::Display for ClaimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Held(pid) => write!(f, "another daemon holds the lock as process {pid}"),
            Self::Io(error) => write!(f, "cannot take the lock: {error}"),
        }
    }
}

impl std::error::Error for ClaimError {}

/// Gives the PID of the process that holds the lock, or `None` when no other
/// process holds it or the lock file is missing.
///
/// The holder of the lock never calls this function, because the close of the
/// file releases its own lock.
///
/// The open does not wait and does not follow a symbolic link. Another local
/// user can put a FIFO at the lock path, and a plain open of a FIFO waits for
/// a writer with no bound. Thus a FIFO gives an error at once, as each other
/// file that is not a regular file does. A file with more than one link gives
/// an error too. [`claim`] refuses each such file, thus no daemon of lg takes
/// its lock.
///
/// # Errors
///
/// Returns the error of the file system or of the kernel when the lock file
/// cannot be opened or its lock cannot be read. Returns a refusal when the
/// lock path holds a thing that is not a regular file, a symbolic link
/// included, or a file with more than one link. A refusal has the kind
/// [`io::ErrorKind::InvalidData`], [`crate::refusal::is_refusal`] finds it, and its
/// text gives the steps that fix the state.
pub fn holder(lock: &Path) -> io::Result<Option<Pid>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(lock)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(refuse_failed_open(lock, error)),
    };
    refuse_unfit_lock(lock, &file, &file.metadata()?)?;
    holder_of(&file)
}

/// Refuses a lock file that is not a regular file or that has more than one
/// link. A FIFO is not a lock file of lg, and a second name can be the real
/// name of a file with a different use, so its lock is not for lg. [`claim`]
/// and [`holder`] both call this function, thus the two agree on which file
/// is the lock file, and give the same text.
///
/// For a file with more than one link, the function reads the holder of the
/// lock of `file` first, so the text can tell a person to stop a daemon of lg
/// before the removal of the file.
fn refuse_unfit_lock(lock: &Path, file: &File, metadata: &fs::Metadata) -> io::Result<()> {
    let unfit = match kind_of(lock, metadata.file_type()) {
        Some(kind) => Unfit::Kind(kind),
        None if metadata.nlink() == 1 => return Ok(()),
        None => Unfit::Links {
            count: metadata.nlink(),
            holder: lock_holder(file)?,
        },
    };
    Err(refusal(lock, unfit, metadata.uid())?)
}

/// Gives the error for an open of the lock path that failed with `error`.
/// When a thing that is not a regular file is at the path, the error is its
/// refusal, with the steps that fix the state. Each other cause gives `error`.
///
/// The open fails for a symbolic link, because of `O_NOFOLLOW`. It fails for a
/// socket, and the open of [`claim`] fails for a directory.
fn refuse_failed_open(lock: &Path, error: io::Error) -> io::Error {
    let Ok(metadata) = fs::symlink_metadata(lock) else {
        return error;
    };
    match kind_of(lock, metadata.file_type()) {
        Some(kind) => refusal(lock, Unfit::Kind(kind), metadata.uid()).unwrap_or(error),
        None => error,
    }
}

/// Gives the kind of the thing at `lock`, or `None` for a regular file.
fn kind_of(lock: &Path, file_type: fs::FileType) -> Option<Kind> {
    let kind = if file_type.is_file() {
        return None;
    } else if file_type.is_dir() {
        Kind::Directory {
            empty: directory_is_empty(lock),
        }
    } else if file_type.is_symlink() {
        Kind::SymbolicLink
    } else if file_type.is_fifo() {
        Kind::Fifo
    } else if file_type.is_socket() {
        Kind::Socket
    } else if file_type.is_block_device() {
        Kind::BlockDevice
    } else if file_type.is_char_device() {
        Kind::CharacterDevice
    } else {
        Kind::Other
    };
    Some(kind)
}

/// Tells if lg finds no entry in the directory at `path`. A directory that lg
/// cannot read counts as not empty, so the text gives `rm -r`, which removes
/// an empty directory too.
fn directory_is_empty(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

/// Gives the process that holds the lock of `file`, with its user and its
/// command name, or `None` when no other process holds it.
fn lock_holder(file: &File) -> io::Result<Option<LockHolder>> {
    let Some(pid) = holder_of(file)? else {
        return Ok(None);
    };
    // A holder that ends before a read gives `None`: no process holds the
    // lock now.
    let Some(uid) = process::uid_of(pid)? else {
        return Ok(None);
    };
    let command = match process::command_name(pid) {
        Ok(Some(name)) => Some(name),
        Ok(None) => return Ok(None),
        // A name that lg cannot read is not the name of lg, thus the text
        // never tells a person to stop the process.
        Err(_) => None,
    };
    Ok(Some(LockHolder { pid, uid, command }))
}

/// Makes the refusal of the thing at `lock`, which the user `owner` owns. The
/// directory of lg is the directory that holds `lock`.
///
/// # Errors
///
/// Returns the error of the file system when the owner of the directory
/// cannot be read.
fn refusal(lock: &Path, unfit: Unfit, owner: u32) -> io::Result<io::Error> {
    let dir = lock
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir_owner = fs::symlink_metadata(dir)?.uid();
    Ok(Refusal {
        lock: lock.to_path_buf(),
        dir: dir.to_path_buf(),
        unfit,
        owner: Uid::new(owner),
        dir_owner: Uid::new(dir_owner),
    }
    .into_error())
}

/// The number of tries of [`open_lock_with`]. The lock file can appear or go
/// between two opens.
const OPEN_ATTEMPTS: u32 = 10;

/// Opens the lock file for reading and writing, with the extra open flags in
/// `flags` (`O_CREAT`, `O_EXCL`, `O_NOFOLLOW`). A file that this call makes
/// gets [`SHARED_FILE_MODE`], less the bits of the umask. The umask of the
/// daemon removes none of those bits.
pub(crate) fn open_lock_file(path: &Path, flags: libc::c_int) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(flags)
        .mode(SHARED_FILE_MODE)
        .open(path)
}

/// Opens the lock file of [`claim`] through `open`.
///
/// `open` is the call to the kernel: it takes the path and the extra open
/// flags, as [`open_lock_file`] does. A test gives its own `open`, so a test
/// can give a kernel with a rule that this machine does not have.
fn open_lock_with(
    lock: &Path,
    open: &mut dyn FnMut(&Path, libc::c_int) -> io::Result<File>,
) -> io::Result<File> {
    for _ in 0..OPEN_ATTEMPTS {
        match open(lock, libc::O_NOFOLLOW) {
            Ok(file) => return Ok(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        match open(lock, libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW) {
            Ok(file) => return Ok(file),
            // Another process made the file between the two calls.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(
        "the lock file appeared and went away at each try",
    ))
}

/// Takes the lock for this process, and makes the lock file first when it is
/// missing. The lock stays until the [`Claim`] drops or the process ends.
///
/// An existing lock file opens without the create flag, because Linux under
/// `fs.protected_regular` refuses that flag on a file of another user in a
/// sticky directory. A missing file is made with `O_EXCL`. A symbolic link at
/// the lock path is refused. A file that is not a regular file is refused
/// before the kernel gets the request for the lock, and so is a file with more
/// than one link: on macOS, a user can make a hard link to a file of a
/// different user.
///
/// The claim changes the mode of no file. The open that makes the lock file
/// gives it [`SHARED_FILE_MODE`], under the umask of the daemon. A later call
/// cannot set the mode safely: the owner of the directory can remove a hard
/// link at the lock path between the open and the count of the links, and a
/// daemon that ends after the open never makes the later call.
///
/// # Errors
///
/// Returns [`ClaimError::Held`] with the PID of the holder when another
/// process holds the lock. Returns [`ClaimError::Io`] when the lock file
/// cannot be opened, when it is not a regular file, when it has more than one
/// link, and when the kernel refuses the call for a different cause. The
/// error of a thing that is not a regular file, and of a file with more than
/// one link, is a refusal with the same text that [`holder`] gives.
pub fn claim(lock: &Path) -> Result<Claim, ClaimError> {
    claim_with(lock, &mut open_lock_file)
}

/// Does the work of [`claim`], and opens the lock file through `open`, as
/// [`open_lock_with`] does. A test gives its own `open`, so a test can change
/// the directory between the open and the next call.
pub(crate) fn claim_with(
    lock: &Path,
    open: &mut dyn FnMut(&Path, libc::c_int) -> io::Result<File>,
) -> Result<Claim, ClaimError> {
    let file = open_lock_with(lock, open)
        .map_err(|error| ClaimError::Io(refuse_failed_open(lock, error)))?;
    let metadata = file.metadata().map_err(ClaimError::Io)?;
    refuse_unfit_lock(lock, &file, &metadata).map_err(ClaimError::Io)?;
    for _ in 0..CLAIM_ATTEMPTS {
        let record = whole_file(kind(libc::F_WRLCK));
        // SAFETY: The descriptor is open for the life of `file`. `F_SETLK`
        // takes a pointer to one `flock` record and only reads it.
        let result =
            unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, ptr::from_ref(&record)) };
        if result != -1 {
            return Ok(Claim { _file: file });
        }
        let error = io::Error::last_os_error();
        if !matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) {
            return Err(ClaimError::Io(error));
        }
        if let Some(pid) = holder_of(&file).map_err(ClaimError::Io)? {
            return Err(ClaimError::Held(pid));
        }
        // The holder ended between the refusal and the look. Try again.
    }
    Err(ClaimError::Io(io::Error::new(
        io::ErrorKind::WouldBlock,
        "the lock changed hands at each try",
    )))
}

/// Gives the user at the other end of a connected Unix socket.
///
/// # Errors
///
/// Returns the error of the kernel when it cannot give the peer.
pub fn peer_uid(stream: &UnixStream) -> io::Result<Uid> {
    peer_uid_of(stream.as_raw_fd())
}

/// Reads the user of the peer on macOS with `getpeereid`.
#[cfg(target_os = "macos")]
fn peer_uid_of(fd: RawFd) -> io::Result<Uid> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: `uid` and `gid` are valid for writes, and the call writes one
    // value into each. The descriptor stays open for the call, because the
    // caller borrows the stream.
    let result = unsafe { libc::getpeereid(fd, &raw mut uid, &raw mut gid) };
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(Uid::new(uid))
}

/// Reads the user of the peer on Linux with `SO_PEERCRED`.
#[cfg(target_os = "linux")]
fn peer_uid_of(fd: RawFd) -> io::Result<Uid> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = libc::socklen_t::try_from(std::mem::size_of::<libc::ucred>())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: `credentials` has `length` bytes and is valid for writes. The
    // kernel writes at most `length` bytes and sets `length` to the count it
    // wrote. The descriptor stays open for the call, because the caller
    // borrows the stream.
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &raw mut length,
        )
    };
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(Uid::new(credentials.uid))
}

/// Another unix platform has no known way to read the peer.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn peer_uid_of(_fd: RawFd) -> io::Result<Uid> {
    Err(io::ErrorKind::Unsupported.into())
}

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
    use std::time::Duration;

    use crate::refusal::is_refusal;
    use crate::test_support::{mode_of, Scratch};

    #[test]
    fn ensure_makes_a_missing_directory_with_mode_1777_and_a_second_call_succeeds() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        assert_eq!(mode_of(scratch.path()), DIR_MODE);
        scratch.dir().ensure().unwrap();
        assert_eq!(mode_of(scratch.path()), DIR_MODE);
    }

    /// A second process can see the directory in the short time between the
    /// `mkdir` and the `chmod` of the first process. It must wait for the
    /// mode and not refuse the directory.
    #[test]
    fn ensure_waits_for_the_process_that_makes_the_directory_to_set_its_mode() {
        let scratch = Scratch::new();
        fs::create_dir(scratch.path()).unwrap();
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let path = scratch.path().to_path_buf();
        let setter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            fs::set_permissions(&path, fs::Permissions::from_mode(DIR_MODE)).unwrap();
        });

        let result = scratch.dir().ensure();

        setter.join().unwrap();
        assert!(result.is_ok(), "{result:?}");
    }

    /// Runs `ensure` and `check_existing` and gives both errors.
    fn both_refuse(dir: &LgDir) -> (PlaceError, PlaceError) {
        (dir.ensure().unwrap_err(), dir.check_existing().unwrap_err())
    }

    #[test]
    fn a_directory_with_mode_0700_is_refused_with_its_mode() {
        let scratch = Scratch::new();
        fs::create_dir(scratch.path()).unwrap();
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let (ensure, check) = both_refuse(&scratch.dir());
        for error in [ensure, check] {
            assert!(
                matches!(&error, PlaceError::WrongMode { mode: 0o700, path } if path == scratch.path()),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_symlink_to_a_directory_with_mode_1777_is_refused() {
        let target = Scratch::new();
        target.dir().ensure().unwrap();
        let link = Scratch::new();
        symlink(target.path(), link.path()).unwrap();
        let (ensure, check) = both_refuse(&link.dir());
        for error in [ensure, check] {
            assert!(
                matches!(error, PlaceError::NotADirectory { .. }),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_regular_file_is_refused() {
        let scratch = Scratch::new();
        fs::write(scratch.path(), b"x").unwrap();
        let (ensure, check) = both_refuse(&scratch.dir());
        for error in [ensure, check] {
            assert!(
                matches!(error, PlaceError::NotADirectory { .. }),
                "{error:?}"
            );
        }
    }

    #[test]
    fn check_existing_gives_false_for_a_missing_path_and_makes_nothing() {
        let scratch = Scratch::new();
        assert!(!scratch.dir().check_existing().unwrap());
        assert!(!scratch.path().exists());
    }

    #[test]
    fn check_existing_gives_true_for_a_directory_with_mode_1777() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        assert!(scratch.dir().check_existing().unwrap());
    }

    #[test]
    fn a_refusal_says_what_it_found_in_plain_words() {
        let error = PlaceError::WrongMode {
            path: PathBuf::from("/tmp/x"),
            mode: 0o700,
        };
        assert_eq!(
            error.to_string(),
            "lg refuses /tmp/x: it is not a directory with mode 1777 (its mode is 0700)"
        );
        let error = PlaceError::NotADirectory {
            path: PathBuf::from("/tmp/x"),
        };
        assert_eq!(
            error.to_string(),
            "lg refuses /tmp/x: it is not a directory with mode 1777"
        );
        let error = PlaceError::Io {
            path: PathBuf::from("/tmp/x"),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };
        assert!(error.to_string().starts_with("lg cannot use /tmp/x: "));
    }

    #[test]
    fn the_holder_of_a_missing_lock_file_is_none() {
        let scratch = Scratch::new();
        assert_eq!(holder(&scratch.dir().lock_path()).unwrap(), None);
        assert!(!scratch.path().exists());
    }

    #[test]
    fn an_existing_lock_file_opens_where_the_kernel_refuses_to_create_it() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let lock = scratch.dir().lock_path();
        File::create(&lock).unwrap();
        // Linux under fs.protected_regular refuses O_CREAT without O_EXCL on
        // an existing file of another user in a sticky directory.
        let mut kernel = |path: &Path, flags: libc::c_int| {
            if flags & libc::O_CREAT != 0 && flags & libc::O_EXCL == 0 && path.exists() {
                Err(io::Error::from_raw_os_error(libc::EACCES))
            } else {
                open_lock_file(path, flags)
            }
        };
        let result = open_lock_with(&lock, &mut kernel);
        assert!(result.is_ok(), "the open failed: {:?}", result.err());
    }

    #[test]
    fn a_symbolic_link_at_the_lock_path_is_refused_and_its_target_keeps_its_mode() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let target = scratch.path().join("target");
        fs::write(&target, b"x").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let lock = scratch.dir().lock_path();
        symlink(&target, &lock).unwrap();
        assert!(claim(&lock).is_err());
        assert_eq!(mode_of(&target), 0o600);
    }

    /// A hard link passes `O_NOFOLLOW`. On macOS, a user can make a hard
    /// link to a file of a different user, thus the linked file must keep its
    /// mode and get no lock.
    #[test]
    fn a_hard_link_at_the_lock_path_is_refused_and_its_target_keeps_its_mode() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let target = scratch.path().join("target");
        fs::write(&target, b"x").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let lock = scratch.dir().lock_path();
        fs::hard_link(&target, &lock).unwrap();
        let result = claim(&lock);
        assert!(
            matches!(
                &result,
                Err(ClaimError::Io(error))
                    if is_refusal(error) && error.to_string().contains("the file has 2 names")
            ),
            "{result:?}"
        );
        assert_eq!(mode_of(&target), 0o600);
    }

    /// A user who owns the directory can remove a hard link at the lock
    /// path between the open and the look at the links. The count is then 1,
    /// thus only the open itself can tell that the file existed.
    #[test]
    fn a_hard_link_that_goes_away_after_the_open_keeps_the_mode_of_its_target() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let target = scratch.path().join("target");
        fs::write(&target, b"x").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let lock = scratch.dir().lock_path();
        let mut kernel = |path: &Path, flags: libc::c_int| {
            if flags & libc::O_CREAT != 0 {
                return open_lock_file(path, flags);
            }
            fs::hard_link(&target, path)?;
            let opened = open_lock_file(path, flags);
            fs::remove_file(path)?;
            opened
        };
        let _result = claim_with(&lock, &mut kernel);
        assert_eq!(mode_of(&target), 0o600);
    }

    #[test]
    fn a_dangling_symbolic_link_at_the_lock_path_makes_no_file() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let absent = scratch.path().join("absent");
        let lock = scratch.dir().lock_path();
        symlink(&absent, &lock).unwrap();
        assert!(claim(&lock).is_err());
        assert!(!absent.exists());
    }

    /// The time that a test of [`holder`] waits for its answer. A correct
    /// `holder` answers at once, so only a defect uses this time.
    const HOLDER_BOUND: Duration = Duration::from_secs(30);

    /// Makes a FIFO at `path`.
    fn make_fifo(path: &Path) {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: `name` is a C string that lives for the call, and `mkfifo`
        // only reads it.
        let result = unsafe { libc::mkfifo(name.as_ptr(), 0o666) };
        assert_eq!(result, 0, "mkfifo failed: {}", io::Error::last_os_error());
    }

    /// A plain open of a FIFO waits for a writer with no bound. Another local
    /// user can put a FIFO at the lock path, thus [`holder`] must refuse it
    /// at once, so that each call of lg ends with an error and does not hang.
    #[test]
    fn a_fifo_at_the_lock_path_gives_an_error_at_once() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let lock = scratch.dir().lock_path();
        make_fifo(&lock);
        let (sender, receiver) = std::sync::mpsc::channel();
        let path = lock.clone();
        let reader = std::thread::spawn(move || {
            let _sent = sender.send(holder(&path));
        });

        let answer = receiver.recv_timeout(HOLDER_BOUND);

        if answer.is_err() {
            // An open for reading and writing does not wait, and it counts as
            // a writer. Thus it releases the open that waits in `holder`.
            let _writer = OpenOptions::new().read(true).write(true).open(&lock);
        }
        reader.join().unwrap();
        let answer = answer.expect("holder waited for a writer of the FIFO");
        let error = answer.expect_err("holder accepted a FIFO as the lock file");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
        assert!(
            error.to_string().contains(&lock.display().to_string()),
            "the error does not name the lock path: {error}"
        );
        assert!(
            error
                .to_string()
                .contains("it is a FIFO, not a regular file."),
            "{error}"
        );
    }

    /// Gives the text of the refusal of the thing at `lock`. [`holder`] and
    /// [`claim`] must both refuse it, with the same text.
    fn refusal_text(lock: &Path) -> String {
        let from_holder = holder(lock).expect_err("holder accepted the lock path");
        let result = claim(lock);
        let Err(ClaimError::Io(from_claim)) = &result else {
            panic!("claim did not refuse the lock path: {result:?}");
        };
        for error in [&from_holder, from_claim] {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
            assert!(is_refusal(error), "not a refusal: {error}");
        }
        assert_eq!(from_holder.to_string(), from_claim.to_string());
        from_holder.to_string()
    }

    /// Gives the command lines of a refusal, without their indent.
    fn commands_of(text: &str) -> Vec<&str> {
        text.lines()
            .filter_map(|line| line.strip_prefix("  "))
            .collect()
    }

    /// The command that removes `path`, as a refusal gives it.
    fn removal_of(command: &str, path: &Path) -> String {
        format!(
            "{command} {}",
            shellquote::shell_quote(&path.to_string_lossy())
        )
    }

    /// [`holder`] refuses a FIFO at the lock path. [`claim`] must refuse it
    /// with the same words before it asks the kernel for the lock, so the two
    /// agree on which file is the lock file. On Linux, the kernel can lock a
    /// FIFO, and a daemon then holds a lock that no client accepts.
    #[test]
    fn a_fifo_at_the_lock_path_is_refused_by_claim_as_by_holder() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let lock = scratch.dir().lock_path();
        make_fifo(&lock);

        let text = refusal_text(&lock);

        assert!(text.contains("it is a FIFO, not a regular file."), "{text}");
        assert_eq!(commands_of(&text), [removal_of("rm", &lock)], "{text}");
    }

    /// The open of a socket fails, and the user must get the steps, not the
    /// raw error of the kernel.
    #[test]
    fn a_socket_at_the_lock_path_is_refused_with_its_kind() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let lock = scratch.dir().lock_path();
        let _listener = std::os::unix::net::UnixListener::bind(&lock).unwrap();

        let text = refusal_text(&lock);

        assert!(
            text.contains("it is a socket, not a regular file."),
            "{text}"
        );
        assert_eq!(commands_of(&text), [removal_of("rm", &lock)], "{text}");
    }

    #[test]
    fn an_empty_directory_at_the_lock_path_gets_rmdir_and_a_full_one_gets_rm_r() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let lock = scratch.dir().lock_path();
        fs::create_dir(&lock).unwrap();

        let empty = refusal_text(&lock);
        fs::write(lock.join("inside"), b"x").unwrap();
        let full = refusal_text(&lock);

        for text in [&empty, &full] {
            assert!(
                text.contains("it is a directory, not a regular file."),
                "{text}"
            );
        }
        assert_eq!(commands_of(&empty), [removal_of("rmdir", &lock)], "{empty}");
        assert_eq!(commands_of(&full), [removal_of("rm -r", &lock)], "{full}");
    }

    #[test]
    fn a_symbolic_link_at_the_lock_path_gives_an_error_from_holder() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let target = scratch.path().join("target");
        fs::write(&target, b"x").unwrap();
        let lock = scratch.dir().lock_path();
        symlink(&target, &lock).unwrap();

        let text = refusal_text(&lock);

        assert!(
            text.contains("it is a symbolic link, not a regular file."),
            "{text}"
        );
        assert_eq!(commands_of(&text), [removal_of("rm", &lock)], "{text}");
    }

    /// [`claim`] refuses a lock file with a second name, thus no daemon holds
    /// the lock of such a file. A process that locks the file through its
    /// other name is not a daemon of lg, and a client that asks for its
    /// socket waits for [`crate::client::START_BOUND`] for nothing.
    #[test]
    fn a_hard_link_at_the_lock_path_gives_an_error_from_holder() {
        let scratch = Scratch::new();
        scratch.dir().ensure().unwrap();
        let target = scratch.path().join("target");
        fs::write(&target, b"x").unwrap();
        let lock = scratch.dir().lock_path();
        fs::hard_link(&target, &lock).unwrap();

        let text = refusal_text(&lock);

        assert!(
            text.starts_with(&format!(
                "lg refuses {}: the file has 2 names",
                lock.display()
            )),
            "{text}"
        );
        assert!(text.contains("\nNo daemon holds the lock. "), "{text}");
        assert_eq!(commands_of(&text), [removal_of("rm", &lock)], "{text}");
    }

    #[test]
    fn the_peer_of_a_socket_pair_is_the_current_user() {
        let (left, right) = UnixStream::pair().unwrap();
        assert_eq!(peer_uid(&left).unwrap(), crate::process::current_uid());
        assert_eq!(peer_uid(&right).unwrap(), crate::process::current_uid());
    }
}
