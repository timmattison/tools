//! The one place that names the cargo that a guard starts, and that reads the
//! workspace members from `cargo metadata`.
//!
//! Each guard that runs cargo asks this module for the program. Thus all
//! guards use the same rule and the rules cannot drift apart.

use std::env;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;

/// The variable cargo sets to its own path for the processes it starts.
const CARGO_ENV: &str = "CARGO";

/// What to start when nothing names a cargo.
const CARGO_FALLBACK: &str = "cargo";

/// The cargo to start: the one that started this process, when there is one.
///
/// Read it before a caller scrubs the child environment. Then a run under
/// `cargo test` uses the same toolchain as the test run itself.
pub(crate) fn program() -> OsString {
    env::var_os(CARGO_ENV).unwrap_or_else(|| OsString::from(CARGO_FALLBACK))
}

/// Arguments of the metadata query. `--no-deps` and `--offline` need no network.
const METADATA_ARGS: [&str; 5] = [
    "metadata",
    "--no-deps",
    "--offline",
    "--format-version",
    "1",
];

/// Everything that can stop a guard from reading the workspace members.
///
/// Each variant is a refusal. None of them gives an empty list of members.
#[derive(Debug, Error)]
pub enum MetadataError {
    /// Cargo could not start.
    #[error("cannot start `{program}` in {}: {source}", dir.display())]
    Spawn {
        /// The program that failed to start.
        program: String,
        /// The directory of the run.
        dir: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// Cargo exited with an error.
    #[error("`cargo metadata` failed in {} ({status}): {stderr}", dir.display())]
    Failed {
        /// The directory of the run.
        dir: PathBuf,
        /// The exit status of cargo.
        status: String,
        /// What cargo wrote to its error stream.
        stderr: String,
    },
    /// The output of cargo is not JSON.
    #[error("the output of `cargo metadata` is not JSON: {0}")]
    NotJson(#[from] serde_json::Error),
    /// The JSON lacks a field that the guard reads.
    #[error("the output of `cargo metadata` has no usable `{field}`")]
    MissingField {
        /// The path of the field.
        field: String,
    },
}

/// A string field of `value`, or a refusal that names `path`.
pub(crate) fn str_field<'a>(
    value: &'a Value,
    key: &str,
    path: &str,
) -> Result<&'a str, MetadataError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| MetadataError::MissingField {
            field: format!("{path}.{key}"),
        })
}

/// An array field of `value`, or a refusal that names `path`.
pub(crate) fn array_field<'a>(
    value: &'a Value,
    key: &str,
    path: &str,
) -> Result<&'a Vec<Value>, MetadataError> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| MetadataError::MissingField {
            field: format!("{path}.{key}"),
        })
}

/// An optional string field: absent or `null` is `None`, another type is a refusal.
pub(crate) fn optional_str(
    value: &Value,
    key: &str,
    path: &str,
) -> Result<Option<String>, MetadataError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(MetadataError::MissingField {
            field: format!("{path}.{key}"),
        }),
    }
}

/// The entry of each workspace member in the `packages` list of `cargo
/// metadata`, run in `repo_root`.
///
/// The environment keeps its build settings. `cargo metadata --no-deps` reads
/// no build flag and writes no target directory, so the variables that
/// `doc_links` removes do not change its answer.
pub(crate) fn workspace_members(repo_root: &Path) -> Result<Vec<Value>, MetadataError> {
    let program = program();
    let output = childenv::command(&program)
        .current_dir(repo_root)
        .args(METADATA_ARGS)
        .output()
        .map_err(|source| MetadataError::Spawn {
            program: program.to_string_lossy().into_owned(),
            dir: repo_root.to_path_buf(),
            source,
        })?;
    if !output.status.success() {
        return Err(MetadataError::Failed {
            dir: repo_root.to_path_buf(),
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }

    let root: Value = serde_json::from_slice(&output.stdout)?;
    let ids: Vec<&str> = array_field(&root, "workspace_members", "metadata")?
        .iter()
        .map(|id| {
            id.as_str().ok_or_else(|| MetadataError::MissingField {
                field: "metadata.workspace_members[]".to_owned(),
            })
        })
        .collect::<Result<_, _>>()?;
    let mut members = Vec::new();
    for package in array_field(&root, "packages", "metadata")? {
        if ids.contains(&str_field(package, "id", "packages[]")?) {
            members.push(package.clone());
        }
    }
    Ok(members)
}
