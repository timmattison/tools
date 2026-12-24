//! The gzip-aware JSON load and the atomic JSON save of each kind of file that
//! the editor keeps.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::NleError;
use crate::output_file::{CompleteError, OutputFile};

/// Load a value from a JSON file, auto-detecting gzip compression via magic bytes.
///
/// `noun` names the kind of file in the messages, for example `"recording"`.
///
/// # Errors
/// Returns `NleError::LoadError` when the file cannot be opened or read,
/// and `NleError::InvalidFormat` when the file is empty or does not parse
/// as a `T`.
pub(crate) fn load<T: DeserializeOwned>(path: &Path, noun: &str) -> Result<T, NleError> {
    let mut file = std::fs::File::open(path).map_err(|e| {
        NleError::LoadError(format!(
            "Failed to open {noun} file {}: {e}",
            path.display()
        ))
    })?;

    if file
        .metadata()
        .map_err(|e| NleError::LoadError(e.to_string()))?
        .len()
        == 0
    {
        return Err(NleError::InvalidFormat(format!("The {noun} file is empty")));
    }

    // Check for gzip magic bytes (0x1f 0x8b) instead of relying on extension
    let mut magic = [0_u8; 2];
    let is_gzip = file.read_exact(&mut magic).is_ok() && magic == [0x1f, 0x8b];

    // Seek back to the beginning for the actual read
    file.seek(SeekFrom::Start(0))
        .map_err(|e| NleError::LoadError(e.to_string()))?;
    let reader = std::io::BufReader::new(file);

    if is_gzip {
        let decoder = flate2::read::GzDecoder::new(reader);
        serde_json::from_reader(decoder)
            .map_err(|e| NleError::InvalidFormat(format!("Failed to parse compressed {noun}: {e}")))
    } else {
        serde_json::from_reader(reader)
            .map_err(|e| NleError::InvalidFormat(format!("Failed to parse {noun}: {e}")))
    }
}

/// Save a value as JSON to a file, optionally using gzip compression.
///
/// `noun` names the kind of file in the messages, for example `"recording"`.
///
/// The data goes to a temp file in the directory of `path`. The temp file
/// is synced, given the mode of the old file, and renamed over `path`, so
/// a save that fails leaves the old file as it was. A save to a new path
/// gives the mode that `File::create` gives.
///
/// # Errors
/// Returns `NleError::SaveError` when the value cannot be serialized,
/// compressed, or written.
pub(crate) fn save<T: Serialize>(
    value: &T,
    path: &Path,
    compress: bool,
    noun: &str,
) -> Result<(), NleError> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| NleError::SaveError(format!("Failed to serialize {noun}: {e}")))?;

    let output = OutputFile::create(path, "").map_err(|e| {
        NleError::SaveError(format!(
            "Failed to create temp file for {}: {e}",
            path.display()
        ))
    })?;
    let mut file = output.file();

    if compress {
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        encoder.write_all(json.as_bytes()).map_err(|e| {
            NleError::SaveError(format!("Failed to write gzip file {}: {e}", path.display()))
        })?;
        encoder.finish().map_err(|e| {
            NleError::SaveError(format!(
                "Failed to finish gzip file {}: {e}",
                path.display()
            ))
        })?;
    } else {
        file.write_all(json.as_bytes()).map_err(|e| {
            NleError::SaveError(format!("Failed to write file {}: {e}", path.display()))
        })?;
    }

    file.sync_all()
        .map_err(|e| NleError::SaveError(format!("Failed to sync file {}: {e}", path.display())))?;

    output.complete().map_err(|error| {
        NleError::SaveError(match error {
            CompleteError::Permissions(e) => {
                format!("Failed to copy permissions to {}: {e}", path.display())
            }
            CompleteError::Replace(e) => {
                format!("Failed to replace file {}: {e}", path.display())
            }
        })
    })
}
