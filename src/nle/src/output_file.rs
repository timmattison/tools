//! The atomic write of a file: the data goes to a temp file in the folder of
//! the output, and the temp file gets the name of the output only when it is
//! complete. The save of each JSON file and the video export use it.

use std::path::{Path, PathBuf};

/// A file that gets its name only when it is complete.
///
/// The data goes to [`Self::file`] or to [`Self::path`]. A drop with no
/// [`Self::complete`] deletes the temp file, and the old file stays as it was.
pub(crate) struct OutputFile {
    temp: tempfile::NamedTempFile,
    target: PathBuf,
}

/// Why [`OutputFile::complete`] left the old file as it was.
#[derive(Debug)]
pub(crate) enum CompleteError {
    /// The temp file did not get the permissions of the old file.
    Permissions(std::io::Error),
    /// The temp file did not get the name of the output.
    Replace(std::io::Error),
}

impl OutputFile {
    /// Makes the temp file of `target` in the folder of `target`. The name of
    /// the temp file ends with `suffix`.
    ///
    /// On Unix the temp file asks open(2) for mode 0o666, and the umask reduces
    /// that mode, as it does for `File::create`. The default of `tempfile` is
    /// 0o600, which gives an owner-only file on the first write to a path.
    ///
    /// # Errors
    /// Returns the error of the system when the temp file cannot be made.
    pub(crate) fn create(target: &Path, suffix: &str) -> std::io::Result<Self> {
        let folder = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut builder = tempfile::Builder::new();
        builder.suffix(suffix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o666));
        }
        Ok(Self {
            temp: builder.tempfile_in(folder)?,
            target: target.to_path_buf(),
        })
    }

    /// The open temp file.
    pub(crate) fn file(&self) -> &std::fs::File {
        self.temp.as_file()
    }

    /// The path of the temp file, for a program that writes the data.
    pub(crate) fn path(&self) -> &Path {
        self.temp.path()
    }

    /// Gives the temp file the permissions of the old file, and renames it over
    /// the output.
    ///
    /// # Errors
    /// Returns a [`CompleteError`], and deletes the temp file.
    pub(crate) fn complete(self) -> Result<(), CompleteError> {
        if let Ok(old) = std::fs::metadata(&self.target) {
            self.temp
                .as_file()
                .set_permissions(old.permissions())
                .map_err(CompleteError::Permissions)?;
        }
        self.temp
            .persist(&self.target)
            .map(drop)
            .map_err(|e| CompleteError::Replace(e.error))
    }
}

#[cfg(test)]
mod tests;
