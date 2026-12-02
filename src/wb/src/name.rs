//! The name of the processes that `wb` limits.
//!
//! macOS keeps two names for each process. The short name (`pbsi_comm`) holds
//! at most [`COMM_BYTES`] bytes. The long name (`pbi_name`) holds at most
//! [`NAME_MAX_BYTES`] bytes. `wb` compares bytes, not characters, because the
//! kernel cuts a name at a byte count, and the cut can split a multi-byte
//! character.

use std::fmt;

/// The most bytes that macOS keeps of the long name of a process.
///
/// `pbi_name` has 32 bytes, and the last one is a NUL. An exact match on a
/// longer name can never succeed, thus `wb` refuses such a name.
pub const NAME_MAX_BYTES: usize = 31;

/// The most bytes that macOS keeps of the short name of a process.
///
/// `pbsi_comm` has 16 bytes, and the kernel writes a NUL into the last one.
/// A short name of this length can thus be the cut of a longer name.
pub const COMM_BYTES: usize = 15;

/// What the short name of a process says about a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommMatch {
    /// The process does not have the name.
    No,
    /// The process has the name.
    Yes,
    /// The short name has [`COMM_BYTES`] bytes, and they are the first bytes
    /// of the name. The kernel can have cut the short name, thus only the long
    /// name can tell.
    NeedsLongName,
}

/// The name of the processes that `wb` limits: 1 to [`NAME_MAX_BYTES`] bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessName(Vec<u8>);

/// Why a name is not the name of a process.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// The name has no bytes. No process has an empty name.
    #[error("the name is empty")]
    Empty,
    /// The name has more bytes than macOS keeps.
    #[error(
        "macOS keeps at most {NAME_MAX_BYTES} bytes of the name of a process, and this name has \
         {0} bytes"
    )]
    TooLong(usize),
}

impl ProcessName {
    /// Makes the name from its bytes.
    ///
    /// # Errors
    ///
    /// Returns [`NameError::Empty`] for no bytes, and [`NameError::TooLong`]
    /// for more than [`NAME_MAX_BYTES`] bytes.
    pub fn new(bytes: &[u8]) -> Result<Self, NameError> {
        if bytes.is_empty() {
            return Err(NameError::Empty);
        }
        if bytes.len() > NAME_MAX_BYTES {
            return Err(NameError::TooLong(bytes.len()));
        }
        Ok(Self(bytes.to_vec()))
    }

    /// Gives the bytes of the name.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Compares the short name `comm` of a process with this name.
    ///
    /// A short name of fewer than [`COMM_BYTES`] bytes is the whole name of
    /// the process. A short name of [`COMM_BYTES`] bytes can be the cut of a
    /// longer name, also of a name of exactly [`COMM_BYTES`] bytes.
    #[must_use]
    pub fn compare_comm(&self, comm: &[u8]) -> CommMatch {
        if comm.len() < COMM_BYTES {
            if comm == self.as_bytes() {
                CommMatch::Yes
            } else {
                CommMatch::No
            }
        } else if self.0.starts_with(comm) {
            CommMatch::NeedsLongName
        } else {
            CommMatch::No
        }
    }

    /// Tells whether the long name `long_name` of a process is this name.
    #[must_use]
    pub fn is_long_name(&self, long_name: &[u8]) -> bool {
        long_name == self.as_bytes()
    }
}

/// Gives the long name of a process from the two names that the kernel gives.
///
/// `pbi_name` is empty for a process that the kernel gave no long name. The
/// short name is then the whole name, as in `proc_name` of `libproc`.
#[must_use]
pub fn long_name<'name>(pbi_name: &'name [u8], comm: &'name [u8]) -> &'name [u8] {
    if pbi_name.is_empty() {
        comm
    } else {
        pbi_name
    }
}

/// Gives the long name of a process from the path of its executable file.
///
/// The kernel refuses the long name of a process of another user, but it
/// gives the path. The long name is the last part of the path, cut at
/// [`NAME_MAX_BYTES`] bytes as the kernel cuts it.
#[must_use]
pub fn long_name_from_path(path: &[u8]) -> &[u8] {
    let last = path.rsplit(|&byte| byte == b'/').next().unwrap_or(path);
    last.get(..NAME_MAX_BYTES).unwrap_or(last)
}

/// Shows the name. A byte sequence that is not UTF-8 shows as U+FFFD.
impl fmt::Display for ProcessName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&String::from_utf8_lossy(&self.0))
    }
}

/// Reads the `<NAME>` argument of the command line.
///
/// # Errors
///
/// Returns the errors of [`ProcessName::new`].
pub fn parse_name(text: &str) -> Result<ProcessName, NameError> {
    ProcessName::new(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::{
        long_name, long_name_from_path, CommMatch, NameError, ProcessName, COMM_BYTES,
        NAME_MAX_BYTES,
    };

    /// Makes a name that the test knows is valid.
    fn name(text: &str) -> ProcessName {
        ProcessName::new(text.as_bytes()).expect("a valid name")
    }

    /// Gives the first [`COMM_BYTES`] bytes of `text`, as the kernel cuts it.
    fn cut(text: &str) -> &[u8] {
        text.as_bytes()
            .get(..COMM_BYTES)
            .expect("the text is long enough")
    }

    #[test]
    fn a_short_name_matches_only_the_same_bytes() {
        let node = name("node");
        assert_eq!(node.compare_comm(b"node"), CommMatch::Yes);
        assert_eq!(node.compare_comm(b"nodejs"), CommMatch::No);
        assert_eq!(node.compare_comm(b"nod"), CommMatch::No);
        assert_eq!(node.compare_comm(b"Node"), CommMatch::No);
    }

    #[test]
    fn a_name_over_15_bytes_needs_the_long_name_when_its_first_15_bytes_match() {
        let long = name("abcdefghijklmnopqrst");
        assert_eq!(
            long.compare_comm(cut("abcdefghijklmnopqrst")),
            CommMatch::NeedsLongName
        );
        assert_eq!(
            long.compare_comm(cut("abcdefghijklmnoXXXXX")),
            CommMatch::NeedsLongName,
            "the short names of the two are the same"
        );
        assert_eq!(
            long.compare_comm(cut("Xbcdefghijklmnopqrst")),
            CommMatch::No
        );
        assert_eq!(long.compare_comm(b"abcdefghij"), CommMatch::No);
    }

    #[test]
    fn a_name_of_exactly_15_bytes_needs_the_long_name() {
        // A process with the name `abcdefghijklmnopq` has the same short name.
        let fifteen = name("abcdefghijklmno");
        assert_eq!(
            fifteen.compare_comm(b"abcdefghijklmno"),
            CommMatch::NeedsLongName
        );
    }

    #[test]
    fn a_short_name_does_not_match_a_cut_short_name_that_starts_with_it() {
        assert_eq!(
            name("node").compare_comm(cut("node-something-else")),
            CommMatch::No
        );
    }

    #[test]
    fn the_cut_can_split_a_multi_byte_character() {
        // 14 bytes, then a character of two bytes: the cut keeps one of them.
        let accented = name("abcdefghijklmné");
        let comm = cut("abcdefghijklmné");
        assert_eq!(comm.last(), Some(&0xC3));
        assert_eq!(accented.compare_comm(comm), CommMatch::NeedsLongName);
        assert!(accented.is_long_name("abcdefghijklmné".as_bytes()));
    }

    #[test]
    fn the_long_name_must_be_the_same_bytes() {
        let long = name("abcdefghijklmnopqrst");
        assert!(long.is_long_name(b"abcdefghijklmnopqrst"));
        assert!(!long.is_long_name(b"abcdefghijklmnoXXXXX"));
        assert!(!long.is_long_name(b"abcdefghijklmnopqrstu"));
        assert!(!long.is_long_name(b"abcdefghijklmno"));
    }

    #[test]
    fn an_empty_long_name_gives_the_short_name() {
        assert_eq!(long_name(b"", b"kernel_task"), b"kernel_task");
        assert_eq!(long_name(b"launchd", b"launchd"), b"launchd");
        assert_eq!(
            long_name(b"abcdefghijklmnopqrst", cut("abcdefghijklmnopqrst")),
            b"abcdefghijklmnopqrst"
        );
    }

    #[test]
    fn the_long_name_from_a_path_is_its_last_part_cut_at_31_bytes() {
        assert_eq!(long_name_from_path(b"/sbin/launchd"), b"launchd");
        assert_eq!(long_name_from_path(b"node"), b"node");
        let path = format!("/opt/bin/{}", "n".repeat(40));
        assert_eq!(
            long_name_from_path(path.as_bytes()),
            "n".repeat(NAME_MAX_BYTES).as_bytes()
        );
    }

    #[test]
    fn a_name_of_one_to_31_bytes_is_a_name() {
        assert_eq!(
            ProcessName::new(b"node").map(|name| name.as_bytes().to_vec()),
            Ok(b"node".to_vec())
        );
        let longest = vec![b'n'; NAME_MAX_BYTES];
        assert!(ProcessName::new(&longest).is_ok());
    }

    #[test]
    fn an_empty_name_is_refused() {
        assert_eq!(ProcessName::new(b""), Err(NameError::Empty));
    }

    #[test]
    fn a_name_of_32_bytes_is_refused_and_the_error_gives_the_limit() {
        let error = ProcessName::new(&[b'n'; 32]).expect_err("32 bytes is too long");
        assert_eq!(error, NameError::TooLong(32));
        assert!(
            error.to_string().contains("at most 31 bytes"),
            "the error gives the limit: {error}"
        );
    }

    #[test]
    fn the_limit_counts_bytes_not_characters() {
        // Eleven characters of three bytes each: 33 bytes.
        let japanese = "日本語日本語日本語日本";
        assert_eq!(japanese.chars().count(), 11);
        assert_eq!(
            ProcessName::new(japanese.as_bytes()),
            Err(NameError::TooLong(33))
        );
        // Ten of them: 30 bytes.
        assert!(ProcessName::new("日本語日本語日本語日".as_bytes()).is_ok());
    }

    #[test]
    fn the_display_shows_the_name() {
        let name = ProcessName::new("café".as_bytes()).expect("a name");
        assert_eq!(name.to_string(), "café");
    }
}
