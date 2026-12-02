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
    use super::{NameError, ProcessName, NAME_MAX_BYTES};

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
