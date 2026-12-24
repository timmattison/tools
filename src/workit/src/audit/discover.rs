//! Finds each Cargo workspace below the directories of a run.
//!
//! The walk finds the manifests, and cargo says which workspace holds each one.
//! Thus the audit has no rule of its own for `members` and `exclude`.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde::Deserialize;
use shellquote::shell_quote;

use super::Problem;
use crate::Checkout;

/// The file name of a manifest.
const MANIFEST: &str = "Cargo.toml";

/// The directories that hold no source of the repository.
const SKIPPED_DIRECTORIES: [&str; 2] = ["target", "node_modules"];

/// One directory that the run names.
pub struct Directory {
    /// The path as the person wrote it, for the messages.
    named: PathBuf,
    /// The canonical path.
    path: PathBuf,
}

impl Directory {
    /// Whether `path`, which is canonical, is this directory or below it.
    pub fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.path)
    }
}

/// One Cargo workspace. A package with no workspace around it is one too.
pub struct Workspace {
    /// The directory of the root manifest.
    pub root: PathBuf,
    /// The members, sorted by name.
    pub packages: Vec<Package>,
}

impl Workspace {
    /// The path of the root manifest.
    pub fn manifest(&self) -> PathBuf {
        self.root.join(MANIFEST)
    }
}

/// The part of the output of `cargo metadata` that the audit reads.
#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_root: PathBuf,
}

/// One member of a workspace.
#[derive(Deserialize)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub manifest_path: PathBuf,
    pub targets: Vec<Target>,
}

/// The kind of a build script.
pub const BUILD_SCRIPT: &str = "custom-build";

/// The kind of a library that the compiler loads.
const PROC_MACRO: &str = "proc-macro";

impl Package {
    /// Whether cargo builds a target of the package for the host, and thus with
    /// the `build-override` of the profile.
    pub fn has_host_target(&self) -> bool {
        self.targets
            .iter()
            .flat_map(|target| &target.kind)
            .any(|kind| kind == BUILD_SCRIPT || kind == PROC_MACRO)
    }
}

/// One target of a package, as cargo names it.
#[derive(Deserialize)]
pub struct Target {
    pub name: String,
    pub kind: Vec<String>,
    pub crate_types: Vec<String>,
    pub src_path: PathBuf,
    /// True when cargo builds a test harness for the target.
    pub test: bool,
}

/// Resolves each directory of the command line. A directory that the run cannot
/// use is a problem.
pub fn directories(named: &[PathBuf], problems: &mut Vec<Problem>) -> Vec<Directory> {
    let mut directories = Vec::new();
    for named in named {
        let fault = match named.canonicalize() {
            Ok(path) if path.is_dir() => {
                directories.push(Directory {
                    named: named.clone(),
                    path,
                });
                continue;
            }
            Ok(_) => "it is not a directory".to_owned(),
            Err(error) => error.to_string(),
        };
        problems.push(Problem {
            paths: vec![named.clone()],
            message: format!(
                "cannot audit {}: {fault}. Give the path of a directory that exists.",
                named.display()
            ),
        });
    }
    directories
}

/// Each workspace whose root manifest is below one of `directories`, sorted by
/// path. A directory with no workspace is a problem, unless it is below a
/// different one of `directories`. A workspace with members below a directory,
/// and with its root above it, is a problem of each such directory, also when
/// the directory holds a different workspace.
pub fn workspaces(directories: &[Directory], problems: &mut Vec<Problem>) -> Vec<Workspace> {
    let mut packages = BTreeSet::new();
    for directory in directories {
        walk(&directory.path, &mut packages, problems);
    }

    let mut found: BTreeMap<PathBuf, Workspace> = BTreeMap::new();
    // The directories of the members of each workspace that cargo gave.
    let mut members: BTreeSet<PathBuf> = BTreeSet::new();
    // The directories of the manifests that cargo refused.
    let mut refused: Vec<PathBuf> = Vec::new();
    // The root of each workspace that has a member below a directory, and whose
    // root is not below one, with the directory of each of its members.
    let mut outside: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();

    // A directory sorts before the directories in it, thus the root of a
    // workspace comes before its members, and cargo runs one time for them.
    for package in packages {
        if members.contains(&package) {
            continue;
        }
        // A manifest below one that cargo refuses can be a member of it. Cargo
        // then refuses it with the same message.
        if refused.iter().any(|refused| package.starts_with(refused))
            && !declares_a_workspace(&package.join(MANIFEST))
        {
            continue;
        }
        match metadata(&package) {
            Ok(metadata) => {
                let of_workspace: Vec<PathBuf> = metadata
                    .packages
                    .iter()
                    .filter_map(|member| member.manifest_path.parent())
                    .map(Path::to_path_buf)
                    .collect();
                members.extend(of_workspace.iter().cloned());
                let root = metadata.workspace_root;
                if !directories.iter().any(|directory| directory.holds(&root)) {
                    outside.insert(root, of_workspace);
                    continue;
                }
                let mut packages = metadata.packages;
                packages.sort_by(|a, b| a.name.cmp(&b.name));
                found.insert(root.clone(), Workspace { root, packages });
            }
            Err(message) => {
                refused.push(package.clone());
                problems.push(Problem {
                    paths: vec![package.join(MANIFEST)],
                    message,
                });
            }
        }
    }

    let directories = outermost(directories);
    for directory in &directories {
        for (root, members) in &outside {
            // The paths are the members, thus the problem touches the repository
            // of each member, and no other repository below the root.
            let paths: Vec<PathBuf> = members
                .iter()
                .filter(|member| directory.holds(member))
                .cloned()
                .collect();
            if !paths.is_empty() {
                problems.push(Problem {
                    paths,
                    message: root_above(directory, root),
                });
            }
        }
    }

    for directory in directories {
        if found.keys().any(|root| directory.holds(root))
            || problems
                .iter()
                .flat_map(|problem| &problem.paths)
                .any(|path| directory.holds(path))
        {
            continue;
        }
        problems.push(Problem {
            paths: vec![directory.path.clone()],
            message: no_workspace(directory),
        });
    }
    found.into_values().collect()
}

/// Each of `directories` that no other one holds. An argument answers for the
/// arguments below it. Of two equal directories, only the first one counts.
fn outermost(directories: &[Directory]) -> Vec<&Directory> {
    let mut outermost: Vec<&Directory> = Vec::new();
    for directory in directories {
        let is_in_another = directories
            .iter()
            .any(|other| other.path != directory.path && other.holds(&directory.path));
        if !is_in_another && outermost.iter().all(|known| known.path != directory.path) {
            outermost.push(directory);
        }
    }
    outermost
}

/// The message for a directory that holds members of the workspace at `root`,
/// which is above it.
fn root_above(directory: &Directory, root: &Path) -> String {
    format!(
        "{} holds members of a workspace, but not its root manifest. Audit the full \
         workspace: workit audit {}",
        directory.named.display(),
        shell_quote(&root.to_string_lossy())
    )
}

/// The message for a directory with no workspace.
fn no_workspace(directory: &Directory) -> String {
    format!(
        "{} holds no Cargo workspace. Give a directory that holds a {MANIFEST}. The audit does \
         not read a hidden directory, a linked worktree, a symbolic link, a `target` or \
         `node_modules` directory, or a directory that a .gitignore of a git repository excludes.",
        directory.named.display()
    )
}

/// Adds each directory with a manifest at or below `root` to `packages`.
///
/// Only the `.gitignore` files decide which directory is excluded. The global
/// ignore file and `.git/info/exclude` are settings of one machine, and the
/// audit gives the same result on each machine.
fn walk(root: &Path, packages: &mut BTreeSet<PathBuf>, problems: &mut Vec<Problem>) {
    let entries = WalkBuilder::new(root)
        .ignore(false)
        .git_global(false)
        .git_exclude(false)
        .filter_entry(|entry| {
            let is_directory = entry.file_type().is_some_and(|kind| kind.is_dir());
            entry.depth() == 0
                || !is_directory
                || !(SKIPPED_DIRECTORIES
                    .iter()
                    .any(|skipped| entry.file_name() == *skipped)
                    || matches!(Checkout::at(entry.path()), Some(Checkout::Worktree)))
        })
        .build();
    for entry in entries {
        match entry {
            Ok(entry) if entry.file_name() == MANIFEST => {
                packages.extend(entry.path().parent().map(Path::to_path_buf));
            }
            Ok(_) => {}
            Err(error) => problems.push(Problem {
                paths: vec![failed_path(&error).unwrap_or(root).to_path_buf()],
                message: format!(
                    "cannot read a part of {}: {error}. Correct the permissions, or audit the \
                     other directories by name.",
                    root.display()
                ),
            }),
        }
    }
}

/// The path that the walk could not read, if `error` names one.
fn failed_path(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
            failed_path(err)
        }
        _ => None,
    }
}

/// Whether the manifest at `path` is the root of a workspace. A manifest that
/// does not parse is not.
fn declares_a_workspace(path: &Path) -> bool {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .is_some_and(|manifest| manifest.contains_key("workspace"))
}

/// Asks cargo for the workspace of the package in `directory`.
///
/// # Errors
///
/// Gives the message of the problem when cargo does not start, when it refuses
/// the manifest, and when its output is not the JSON that the audit reads.
fn metadata(directory: &Path) -> Result<Metadata, String> {
    const ARGUMENTS: [&str; 7] = [
        "metadata",
        "--no-deps",
        "--offline",
        "--format-version",
        "1",
        // The flag beats `CARGO_TERM_COLOR`, which paints the message of an error.
        "--color",
        "never",
    ];
    // Cargo sets `CARGO` for its children, thus a run under `cargo run` or
    // `cargo test` uses the same cargo.
    let program = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let output = childenv::command(&program)
        .args(ARGUMENTS)
        .current_dir(directory)
        // An audit reads. It must not download the toolchain that a repository
        // pins. rustup then says which command installs it.
        .env("RUSTUP_AUTO_INSTALL", "0")
        .output()
        .map_err(|error| {
            format!(
                "cannot start `{}`: {error}. Install Rust from https://rustup.rs, or put cargo \
                 on the PATH.",
                program.to_string_lossy()
            )
        })?;

    let manifest = directory.join(MANIFEST);
    if !output.status.success() {
        return Err(format!(
            "cargo cannot load {}. Correct the cause that cargo gives, and then run the audit \
             again. Cargo says:\n    {}",
            manifest.display(),
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .replace('\n', "\n    ")
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| {
        format!(
            "cannot use the output of `cargo metadata` for {}: {error}. This is a defect of \
             workit or a change in cargo. No fix is known. Report it with the output of `cargo \
             --version`.",
            manifest.display()
        )
    })
}
