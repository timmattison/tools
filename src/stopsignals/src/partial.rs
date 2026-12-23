//! The output file of a run, and the one rule for its removal.

#[cfg(unix)]
use std::ffi::CString;
use std::fs::File;
use std::io;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The output file of a run. The file goes away only while its state says that
/// it is a partial file of the run.
///
/// A part of an output file looks like a complete one, thus a run that stops
/// must not leave it. But an output file that was already there belongs to the
/// person, and a complete file is the result of the run. This type holds that
/// rule for the two places that remove the file: the end of a run that failed,
/// and the second hangup of
/// [`register_flag_then_exit_with_partial_file`](crate::register_flag_then_exit_with_partial_file).
///
/// The tool makes the file with [`create`](Self::create), and calls
/// [`keep`](Self::keep) when the file is complete. A clone names the same file
/// and has the same state.
#[derive(Debug, Clone)]
pub struct PartialFile(Arc<Inner>);

/// What the clones of one [`PartialFile`] share.
#[derive(Debug)]
struct Inner {
    /// The path as the tool gave it.
    path: PathBuf,
    /// The same path in the form that the system call takes. It is made here,
    /// because a signal handler must not allocate.
    #[cfg(unix)]
    name: CString,
    /// Whether the file at the path counts as a partial file of the run.
    is_partial: AtomicBool,
}

impl PartialFile {
    /// Names the output file at `path`. The file is not a partial file until
    /// [`create`](Self::create).
    ///
    /// A relative `path` starts at the current directory at the time of the
    /// removal, thus a tool that changes its directory gives an absolute path.
    ///
    /// # Errors
    ///
    /// Returns an error when `path` holds a NUL byte, because no system call
    /// takes such a path.
    pub fn new(path: &Path) -> io::Result<Self> {
        Ok(Self(Arc::new(Inner {
            path: path.to_path_buf(),
            #[cfg(unix)]
            name: CString::new(path.as_os_str().as_bytes())?,
            is_partial: AtomicBool::new(false),
        })))
    }

    /// Gives the path of the file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0.path
    }

    /// Makes the file, and says that it is a partial file from now on.
    ///
    /// The path must hold nothing. Thus the run never takes a file or a link
    /// that it did not make, also not one that a different process made a
    /// moment before.
    ///
    /// The state changes before the call that makes the file. In the opposite
    /// order, a signal between the two leaves the file. As a result, a signal
    /// during a call that fails can still remove what is at the path.
    ///
    /// # Errors
    ///
    /// Returns an error of kind [`io::ErrorKind::AlreadyExists`] when the path
    /// holds a file or a link, also a link to a file that is not there. Returns
    /// a different error when the system cannot make the file. After an error,
    /// the file is not a partial file.
    pub fn create(&self) -> io::Result<File> {
        self.0.is_partial.store(true, Ordering::SeqCst);
        File::create_new(&self.0.path).inspect_err(|_| self.keep())
    }

    /// Says that the file is not a partial file of the run: it is complete, or
    /// the run could not make it. Nothing removes the file after this call.
    pub fn keep(&self) {
        self.0.is_partial.store(false, Ordering::SeqCst);
    }

    /// Removes the file when its state says that it is a partial file of the
    /// run. In each other state, this function does nothing.
    ///
    /// A removal that fails gives no error, because each caller already ends
    /// the run for a different reason. On Unix, a signal handler can call this
    /// function: it reads and writes one atomic, and it makes one system call.
    pub fn remove(&self) {
        if self.0.is_partial.load(Ordering::SeqCst) {
            self.0.unlink();
            // The state changes after the removal. In the opposite order, a
            // second hangup between the two finds nothing to remove, and it
            // ends the process while the file is still there.
            self.0.is_partial.store(false, Ordering::SeqCst);
        }
    }
}

impl Inner {
    /// Removes the file at the path.
    #[cfg(unix)]
    fn unlink(&self) {
        // SAFETY: `name` is a C string that lives as long as `self`, and
        // `unlink` only reads it.
        unsafe { libc::unlink(self.name.as_ptr()) };
    }

    /// Removes the file at the path.
    #[cfg(not(unix))]
    fn unlink(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::PartialFile;
    use std::fs;
    use std::io;
    use std::path::Path;

    /// Names that hold one, two, three and four bytes for each character.
    const NAMES: [&str; 4] = [
        "data.gz",
        "caf\u{e9}.gz",
        "\u{65e5}\u{672c}.gz",
        "\u{1f389}.gz",
    ];

    #[test]
    fn a_partial_file_of_the_run_is_removed() {
        for name in NAMES {
            let directory = tempfile::tempdir().expect("a temporary directory");
            let path = directory.path().join(name);
            let partial = PartialFile::new(&path).expect("a path with no NUL");
            drop(partial.create().expect("make the file"));

            partial.remove();

            assert!(!path.exists(), "{name} stays on the disk");
        }
    }

    #[test]
    fn a_file_that_the_run_did_not_begin_is_not_removed() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("data.gz");
        fs::write(&path, "the file of the person").expect("make the file");

        PartialFile::new(&path)
            .expect("a path with no NUL")
            .remove();

        assert!(path.exists(), "the file of the person is gone");
    }

    #[test]
    fn a_complete_file_is_not_removed() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("data.gz");
        let partial = PartialFile::new(&path).expect("a path with no NUL");
        drop(partial.create().expect("make the file"));
        partial.keep();

        partial.remove();

        assert!(path.exists(), "the complete file is gone");
    }

    /// A second file at the same path is not the file that the run made.
    #[test]
    fn a_second_removal_does_nothing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("data.gz");
        let partial = PartialFile::new(&path).expect("a path with no NUL");
        drop(partial.create().expect("make the file"));
        partial.remove();
        assert!(!path.exists(), "the partial file stays on the disk");
        fs::write(&path, "a later file").expect("make the later file");

        partial.remove();

        assert!(path.exists(), "the later file is gone");
    }

    /// A different process can make a file at the path just before the run.
    #[test]
    fn create_refuses_a_file_that_is_already_there() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("data.gz");
        fs::write(&path, "the file of the person").expect("make the file");
        let partial = PartialFile::new(&path).expect("a path with no NUL");

        let made = partial.create().map(drop).map_err(|error| error.kind());
        partial.remove();

        assert_eq!(made, Err(io::ErrorKind::AlreadyExists));
        assert_eq!(
            fs::read_to_string(&path).expect("read the file"),
            "the file of the person"
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_refuses_a_link_to_a_file_that_is_not_there() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("data.gz");
        let target = directory.path().join("target.gz");
        std::os::unix::fs::symlink(&target, &path).expect("make the link");
        let partial = PartialFile::new(&path).expect("a path with no NUL");

        let made = partial.create().map(drop);
        partial.remove();

        assert!(made.is_err(), "the run made the target of the link");
        assert!(
            fs::symlink_metadata(&path).is_ok(),
            "the link of the person is gone"
        );
        assert!(!target.exists(), "a file is at the target of the link");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_no_system_call_takes_is_refused() {
        assert!(PartialFile::new(Path::new("a\0b")).is_err());
    }
}
