//! `workit audit` reports each Cargo workspace that breaks a Rust build rule.
//!
//! The rules keep a Rust build small and keep it in the build cache. They are
//! in `~/.claude/RUST-BUILD-WRITES.md`, `~/.claude/RUST-BUILD-CACHE.md` and
//! `~/.claude/CHECK-STAGES.md`. The audit reads `cargo metadata`, the
//! manifests, the source of each binary, and the pre-commit hook. It builds
//! nothing and changes nothing.
//!
//! # Fail closed
//!
//! A file or a directory that the audit cannot read, or a file that it cannot
//! parse, is a [`Problem`]. A run with a problem exits with [`EXIT_ERROR`]. The
//! repository of a problem is never "clean", and a repository below the path of
//! a problem is not "clean" too. The same is true for the repository of a
//! workspace with a member that has a problem. A directory with no workspace is
//! a problem, because an audit that read nothing proves nothing.

mod allow;
mod debug_info;
mod discover;
mod pre_commit;
mod records;
mod report;
mod repository;
mod targets;

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use report::Report;
use repository::Repository;

/// The exit code of a run with a finding and no problem.
const EXIT_FINDING: u8 = 1;

/// The exit code of a run with a problem. Clap exits with it for a usage error.
const EXIT_ERROR: u8 = 2;

/// The options of `workit audit`.
#[derive(clap::Args, Debug)]
pub struct Options {
    /// Directory to search for Cargo workspaces
    #[arg(required = true, value_name = "DIRECTORY")]
    directories: Vec<PathBuf>,

    /// Print one JSON document and nothing else
    #[arg(long)]
    json: bool,

    /// TOML file with the accepted findings
    ///
    /// Each entry is a table [[allow]] with the keys repository, package,
    /// finding and reason. An entry that matches no finding is a finding.
    #[arg(long, value_name = "FILE")]
    allow: Option<PathBuf>,
}

/// One rule that a repository can break. Its ID is a stable name, which the
/// output gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rule {
    DebugInfoDependencies,
    DebugInfoWorkspace,
    TestTargets,
    BinHarness,
    UnusedCrateType,
    ManyBins,
    BuildScript,
    SlowPreCommit,
    PreCommitNotRead,
    StaleAllow,
}

impl Rule {
    /// Each rule that an entry of `--allow` can name.
    const ACCEPTABLE: [Self; 9] = [
        Self::DebugInfoDependencies,
        Self::DebugInfoWorkspace,
        Self::TestTargets,
        Self::BinHarness,
        Self::UnusedCrateType,
        Self::ManyBins,
        Self::BuildScript,
        Self::SlowPreCommit,
        Self::PreCommitNotRead,
    ];

    /// The name of the rule in the output.
    const fn id(self) -> &'static str {
        match self {
            Self::DebugInfoDependencies => "debug-info-dependencies",
            Self::DebugInfoWorkspace => "debug-info-workspace",
            Self::TestTargets => "test-targets",
            Self::BinHarness => "bin-harness",
            Self::UnusedCrateType => "unused-crate-type",
            Self::ManyBins => "many-bins",
            Self::BuildScript => "build-script",
            Self::SlowPreCommit => "slow-pre-commit",
            Self::PreCommitNotRead => "pre-commit-not-read",
            Self::StaleAllow => "stale-allow",
        }
    }

    /// What to do about a finding, and the document that gives the reason.
    const fn fix(self) -> &'static str {
        match self {
            Self::DebugInfoDependencies => {
                "Set `debug = \"line-tables-only\"` in `[profile.dev.package.\"*\"]` of the root \
                 manifest (RUST-BUILD-WRITES.md, rule 1)."
            }
            Self::DebugInfoWorkspace => {
                "Set `debug = \"line-tables-only\"` in `[profile.dev]` of the root manifest, and \
                 in each other section that the detail names. A debugger then shows no variables \
                 of the workspace crates."
            }
            Self::TestTargets => {
                "Move the test files into one directory with a `main.rs`, for example \
                 `tests/integration/` (RUST-BUILD-WRITES.md, rule 2)."
            }
            Self::BinHarness => {
                "Set `test = false` in the `[[bin]]` section (RUST-BUILD-WRITES.md, rule 3)."
            }
            Self::UnusedCrateType => {
                "Remove the crate type, if no program loads the file \
                 (RUST-BUILD-WRITES.md, rule 4)."
            }
            Self::ManyBins => "Make one binary with subcommands (RUST-BUILD-WRITES.md, rule 5).",
            Self::BuildScript => {
                "Remove the build script. If the package cannot work without it, get a decision. \
                 Then add the heading \"### `<package>`: <reason>\" below \
                 \"## Recorded exceptions\" in docs/build-cache.md (RUST-BUILD-CACHE.md, \
                 pattern 1)."
            }
            Self::SlowPreCommit => {
                "Move the command to the pre-push hook and to CI (CHECK-STAGES.md)."
            }
            Self::PreCommitNotRead => {
                "Read the script. If it starts no slow command, accept the finding with a reason."
            }
            Self::StaleAllow => "Remove the entry from the file of --allow.",
        }
    }
}

/// One rule that one package, or one file of the repository, breaks.
#[derive(Debug)]
struct Finding {
    /// The root manifest of the workspace, relative to the repository.
    manifest: Option<String>,
    /// The name of the package. For a finding about a file, its path relative
    /// to the repository.
    package: String,
    rule: Rule,
    count: usize,
    /// What the count counts, for a person.
    detail: String,
}

/// Something that the audit could not read.
#[derive(Debug)]
struct Problem {
    /// Each file or directory of the problem. When the walk cannot name one, the
    /// directory that the walk started at.
    paths: Vec<PathBuf>,
    /// The fact, and then the next step.
    message: String,
}

/// Runs the audit, prints its report, and gives the exit code of the program.
pub fn run(options: &Options) -> ExitCode {
    let entries = match options.allow.as_deref().map(allow::read).transpose() {
        Ok(entries) => entries.unwrap_or_default(),
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    let report = audit(&options.directories, &entries);

    let written = if options.json {
        report.write_json(&mut io::stdout().lock())
    } else {
        report.write_text(&mut io::stdout().lock(), &mut io::stderr().lock())
    };
    match written {
        // A reader that closes the pipe early, for example `head`, has what it
        // wants.
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            eprintln!("error: cannot write the report: {error}. Make space, or write to a different file.");
            ExitCode::from(EXIT_ERROR)
        }
        _ => ExitCode::from(report.exit_code()),
    }
}

/// Reads each workspace below the directories `named`, and removes the accepted
/// findings `entries` from the report.
fn audit(named: &[PathBuf], entries: &[allow::Entry]) -> Report {
    let mut problems = Vec::new();
    let directories = discover::directories(named, &mut problems);
    let workspaces = discover::workspaces(&directories, &mut problems);
    let mut repositories = repository::group(workspaces, &mut problems);

    for repository in &mut repositories {
        let known = problems.len();
        repository.findings = findings(repository, &mut problems);
        // A member can be in a different repository, for example a submodule.
        // Its problem then has a path that this repository does not hold.
        repository.complete = problems.len() == known;
    }
    for repository in &mut repositories {
        repository.complete &= !problems
            .iter()
            .flat_map(|problem| &problem.paths)
            .any(|path| repository.is_touched_by(path));
        repository.whole = directories
            .iter()
            .any(|directory| directory.holds(&repository.path));
    }
    let notes = allow::apply(entries, &mut repositories);
    for repository in &mut repositories {
        repository.findings.sort_by(|a, b| {
            (&a.package, a.rule, &a.manifest).cmp(&(&b.package, b.rule, &b.manifest))
        });
    }
    Report {
        repositories,
        problems,
        notes,
    }
}

/// Each finding of one repository.
fn findings(repository: &Repository, problems: &mut Vec<Problem>) -> Vec<Finding> {
    let mut findings = pre_commit::findings(&repository.path);
    let recorded = records::packages(&repository.path).unwrap_or_else(|error| {
        let path = repository.path.join(records::RECORD_FILE);
        problems.push(Problem {
            message: format!(
                "cannot read {}: {error}. Make it a UTF-8 text file that you can read, and then \
                 run the audit again.",
                path.display()
            ),
            paths: vec![path],
        });
        BTreeSet::new()
    });
    for workspace in &repository.workspaces {
        let manifest = repository.relative(&workspace.manifest());
        match debug_info::findings(workspace, &manifest) {
            Ok(found) => findings.extend(found),
            Err(fault) => problems.push(Problem {
                paths: vec![workspace.manifest()],
                message: format!(
                    "cannot read the profiles of {}: {fault}. Correct the manifest, and then run \
                     the audit again.",
                    workspace.manifest().display()
                ),
            }),
        }
        for package in &workspace.packages {
            findings.extend(targets::findings(package, &manifest, &recorded, problems));
        }
    }
    findings
}
