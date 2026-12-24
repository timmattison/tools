//! Tests of `repo_guards::build_scripts`, and of the stamp that the build script
//! of `buildinfo` writes.
//!
//! Each guard fixture is a real cargo workspace, and the real `audit_with` reads
//! it through `cargo metadata`.
//!
//! Each stamp test copies the real `buildinfo` into a small workspace in a
//! fixture repository, builds a program that prints its version string, and
//! reads the output of the build script. A build script cannot be tested in
//! any other way, because cargo is the only caller that gives it a profile.
//!
//! Parallel safety: each fixture repository and each target directory is in a
//! temporary directory of its own.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use gitscratch::testing::TestRepo;
use repo_guards::build_scripts::{
    audit, audit_with, AllowedScript, BuildScriptsError, Report, RECORD_FILE,
};
use serde_json::Value;
use support::{isolated_cargo, repository_root, write};
use tempfile::TempDir;
use toml::Table;
use walkdir::WalkDir;

/// The package whose build script writes the stamp.
const STAMP_PACKAGE: &str = "buildinfo";

/// The packages of this workspace that the fixture copies: the stamp, and the
/// build-dependency of its build script.
const COPIED_PACKAGES: [&str; 2] = [STAMP_PACKAGE, "childenv"];

/// The package of the fixture that prints its version string.
const PROBE_PACKAGE: &str = "probe";

/// The source of the probe.
const PROBE_SOURCE: &str = "fn main() {\n    println!(\"{}\", buildinfo::version_string!());\n}\n";

/// The manifest of the probe.
const PROBE_MANIFEST: &str = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbuildinfo.workspace = true\n";

/// A file of the fixture that no build reads. A commit changes only this file.
const UNRELATED_FILE: &str = "notes.txt";

/// The count of the characters of the commit in a version string.
const SHORT_HASH_LENGTH: usize = 7;

/// A profile of a fixture build.
#[derive(Clone, Copy)]
enum Profile {
    Dev,
    Release,
}

/// What one build of the fixture gave.
struct Build {
    /// The raw text that the build script of `buildinfo` wrote for cargo.
    script_output: String,
    /// The version string that the probe prints.
    version: String,
    /// The packages of the fixture that cargo compiled in this build.
    compiled: Vec<String>,
}

/// The manifest of the fixture workspace: the root manifest of this workspace,
/// with only the members that the fixture holds. Thus the profiles, the
/// inherited keys and the versions of the dependencies are the real ones.
fn fixture_manifest() -> String {
    let path = repository_root().join("Cargo.toml");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut manifest: Table = text.parse().expect("the root manifest is TOML");
    let members = COPIED_PACKAGES
        .iter()
        .chain([&PROBE_PACKAGE])
        .map(|name| toml::Value::String(format!("src/{name}")))
        .collect();
    manifest
        .get_mut("workspace")
        .and_then(toml::Value::as_table_mut)
        .expect("the root manifest has a workspace table")
        .insert("members".to_owned(), toml::Value::Array(members));
    manifest.to_string()
}

/// Copies each file below `src/<package>` of this repository into `root`.
fn copy_package(root: &Path, package: &str) {
    let relative = Path::new("src").join(package);
    let source = repository_root().join(&relative);
    for entry in WalkDir::new(&source) {
        let entry = entry.expect("walk the package");
        if !entry.file_type().is_file() {
            continue;
        }
        let file = entry.path().strip_prefix(&source).expect("a path below");
        let target = root.join(&relative).join(file);
        fs::create_dir_all(target.parent().expect("a file has a parent"))
            .expect("create the package directory");
        fs::copy(entry.path(), &target).expect("copy the file of the package");
    }
}

/// A clean fixture repository with one commit.
fn fixture() -> TestRepo {
    let repo = TestRepo::init();
    let root = repo.path();
    write(root, "Cargo.toml", &fixture_manifest());
    fs::copy(
        repository_root().join("Cargo.lock"),
        root.join("Cargo.lock"),
    )
    .expect("copy the lock file");
    for package in COPIED_PACKAGES {
        copy_package(root, package);
    }
    write(root, "src/probe/Cargo.toml", PROBE_MANIFEST);
    write(root, "src/probe/src/main.rs", PROBE_SOURCE);
    write(root, UNRELATED_FILE, "one\n");

    // Cargo removes the packages that the fixture does not use from the lock
    // file. Do this before the commit, or the first build makes the tree dirty.
    let unused_target = TempDir::new().expect("create the temporary directory");
    let output = isolated_cargo(root, unused_target.path())
        .args(["metadata", "--offline", "--format-version", "1"])
        .output()
        .expect("start cargo metadata");
    assert!(
        output.status.success(),
        "cargo cannot resolve the fixture:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    repo.git(&["add", "--all"]);
    repo.git(&["commit", "-q", "-m", "one"]);
    repo
}

/// Commits a change that no build reads.
fn commit_unrelated_change(repo: &TestRepo) {
    repo.commit_file(UNRELATED_FILE, "two\n", "two");
}

/// The short form of the commit that `repo` has checked out.
fn head(repo: &TestRepo) -> String {
    repo.rev_parse("HEAD")
        .chars()
        .take(SHORT_HASH_LENGTH)
        .collect()
}

/// The file that holds what a build script wrote to its standard output. Cargo
/// puts it next to the `OUT_DIR` of the script.
fn script_output_file(out_dir: &Path) -> PathBuf {
    let directory = out_dir.parent().expect("OUT_DIR has a parent");
    ["output", "stdout"]
        .iter()
        .map(|name| directory.join(name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("no output of a build script in {}", directory.display()))
}

/// Builds the fixture in `checkout` into `target`, and runs the probe.
fn build(checkout: &Path, target: &Path, profile: Profile) -> Build {
    let mut command = isolated_cargo(checkout, target);
    command.args([
        "build",
        "--offline",
        "--quiet",
        "--message-format=json",
        "--package",
        PROBE_PACKAGE,
    ]);
    if matches!(profile, Profile::Release) {
        command.arg("--release");
    }
    let output = command.output().expect("start cargo build");
    assert!(
        output.status.success(),
        "the fixture does not build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut script_output = None;
    let mut probe = None;
    let mut compiled = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let message: Value = serde_json::from_str(line).expect("cargo writes JSON");
        let package = COPIED_PACKAGES.iter().chain([&PROBE_PACKAGE]).find(|name| {
            message["package_id"]
                .as_str()
                .is_some_and(|id| id.contains(&format!("/src/{name}#")))
        });
        let Some(package) = package else { continue };
        match message["reason"].as_str() {
            Some("build-script-executed") if *package == STAMP_PACKAGE => {
                let out_dir = message["out_dir"].as_str().expect("a script has OUT_DIR");
                let file = script_output_file(Path::new(out_dir));
                script_output = Some(fs::read_to_string(file).expect("read the script output"));
            }
            Some("compiler-artifact") => {
                if message["fresh"] == false {
                    compiled.push((*package).to_owned());
                }
                if *package == PROBE_PACKAGE {
                    probe = message["executable"].as_str().map(PathBuf::from);
                }
            }
            _ => {}
        }
    }

    let probe = probe.expect("cargo names the executable of the probe");
    let printed = childenv::fixture_command(probe)
        .output()
        .expect("start the probe");
    assert!(printed.status.success(), "the probe failed: {printed:?}");
    Build {
        script_output: script_output.expect("cargo names the build script of buildinfo"),
        version: String::from_utf8(printed.stdout)
            .expect("the version is UTF-8")
            .trim_end()
            .to_owned(),
        compiled,
    }
}

/// The output of a build script is an input of each compilation above it. Thus
/// one output for all commits and all checkouts is what lets cargo, and a build
/// cache, use the compiled crates again.
#[test]
fn a_dev_build_has_the_same_stamp_at_each_commit_and_in_each_checkout() {
    let repo = fixture();
    let target = TempDir::new().expect("create the temporary directory");
    let first = build(repo.path(), target.path(), Profile::Dev);

    commit_unrelated_change(&repo);
    let second = build(repo.path(), target.path(), Profile::Dev);
    assert_eq!(first.script_output, second.script_output);
    assert_eq!(second.compiled, [""; 0], "a commit compiled crates again");

    repo.git(&["branch", "other", "HEAD~1"]);
    let other = build(&repo.add_worktree("other"), target.path(), Profile::Dev);
    assert_eq!(first.script_output, other.script_output);

    // Decision D-968-1 of issue #968.
    assert_eq!(first.version, "0.1.0 (dev, unknown)");
}

/// `cargo install` makes a release build, thus `--version` of an installed tool
/// names its commit.
#[test]
fn a_release_build_names_the_commit_of_the_checkout() {
    let repo = fixture();
    let target = TempDir::new().expect("create the temporary directory");
    let first = build(repo.path(), target.path(), Profile::Release);
    assert_eq!(first.version, format!("0.1.0 ({}, clean)", head(&repo)));

    commit_unrelated_change(&repo);
    let second = build(repo.path(), target.path(), Profile::Release);
    assert_eq!(second.version, format!("0.1.0 ({}, clean)", head(&repo)));
}

/// The allow list of the guard fixtures.
const ALLOWED: [AllowedScript; 1] = [AllowedScript {
    package: "stamp",
    pattern: "a build script names the commit",
}];

/// A record file that holds the record of [`ALLOWED`].
const RECORDS: &str = "# Cache\n\n## Recorded exceptions\n\n### `stamp`: a build script names the commit\n\n- **Reason:** a test.\n";

/// A workspace with one member for each `(name, extra)` pair. `extra` goes into
/// the `[package]` table. Each member has a file `build.rs` when `scripts` names
/// the member. The record file holds `records`.
fn workspace(members: &[(&str, &str)], scripts: &[&str], records: &str) -> TempDir {
    let temp = TempDir::new().expect("create the temporary directory");
    let root = temp.path();
    write(
        root,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"src/*\"]\n",
    );
    write(root, RECORD_FILE, records);
    for (name, extra) in members {
        write(
            root,
            &format!("src/{name}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{extra}"
            ),
        );
        write(root, &format!("src/{name}/src/lib.rs"), "");
        if scripts.contains(name) {
            write(root, &format!("src/{name}/build.rs"), "fn main() {}\n");
        }
    }
    temp
}

/// The verdict about `temp` with the allow list [`ALLOWED`].
fn verdict(temp: &TempDir) -> Report {
    audit_with(temp.path(), &ALLOWED).expect("the audit reaches a verdict")
}

/// The names of the packages that `report` refuses.
fn offenders(report: &Report) -> Vec<&str> {
    report
        .offenders()
        .iter()
        .map(|offender| offender.package.as_str())
        .collect()
}

#[test]
fn an_allowed_script_with_a_record_is_compliant() {
    let temp = workspace(&[("stamp", ""), ("plain", "")], &["stamp"], RECORDS);
    let report = verdict(&temp);
    assert!(report.is_compliant(), "{report}");
    assert_eq!(report.members_examined(), 2);
}

#[test]
fn a_build_script_that_the_list_does_not_name_is_refused() {
    let temp = workspace(
        &[("stamp", ""), ("other", "")],
        &["stamp", "other"],
        RECORDS,
    );
    let report = verdict(&temp);
    assert_eq!(offenders(&report), ["other"]);
    assert!(!report.is_compliant());
}

/// Cargo finds the script through the manifest, thus a different file name does
/// not hide it.
#[test]
fn a_build_script_with_a_different_file_name_is_refused() {
    let temp = workspace(
        &[("stamp", ""), ("other", "build = \"tools/stamp.rs\"\n")],
        &["stamp"],
        RECORDS,
    );
    write(temp.path(), "src/other/tools/stamp.rs", "fn main() {}\n");
    assert_eq!(offenders(&verdict(&temp)), ["other"]);
}

#[test]
fn a_file_build_rs_that_cargo_does_not_run_is_compliant() {
    let temp = workspace(
        &[("stamp", ""), ("other", "build = false\n")],
        &["stamp", "other"],
        RECORDS,
    );
    let report = verdict(&temp);
    assert!(report.is_compliant(), "{report}");
}

#[test]
fn an_entry_whose_package_has_no_build_script_is_stale() {
    for members in [&[("stamp", "")], &[("plain", "")]] {
        let report = verdict(&workspace(members, &[], RECORDS));
        assert_eq!(report.stale(), ALLOWED, "{members:?}");
        assert!(!report.is_compliant());
    }
}

#[test]
fn an_entry_with_no_record_is_refused() {
    let heading = "### `stamp`: a build script names the commit\n";
    for records in [
        "## Recorded exceptions\n".to_owned(),
        // The record of a different package, and a different pattern.
        "## Recorded exceptions\n\n### `other`: a build script names the commit\n".to_owned(),
        "## Recorded exceptions\n\n### `stamp`: a different pattern\n".to_owned(),
        // A record outside the section, before it and after it.
        format!("## Rules\n\n{heading}\n## Recorded exceptions\n"),
        format!("## Recorded exceptions\n\n## Rules\n\n{heading}"),
        // An example of a record is not a record.
        format!("## Recorded exceptions\n\n```markdown\n{heading}```\n"),
        "## Recorded exceptions\n\nstamp: a build script names the commit\n".to_owned(),
    ] {
        let report = verdict(&workspace(&[("stamp", "")], &["stamp"], &records));
        assert_eq!(report.unrecorded(), ALLOWED, "{records}");
        assert!(!report.is_compliant());
    }
}

#[test]
fn the_message_names_each_fault_and_gives_the_correction() {
    let temp = workspace(&[("other", "")], &["other"], "## Recorded exceptions\n");
    let message = verdict(&temp).to_string();
    for part in [
        "src/other/build.rs",
        // The stale entry, and the entry with no record.
        "stamp",
        "### `stamp`: a build script names the commit",
        "ALLOWED_BUILD_SCRIPTS",
        RECORD_FILE,
    ] {
        assert!(message.contains(part), "no {part:?} in:\n{message}");
    }
}

#[test]
fn a_record_file_that_the_guard_cannot_use_is_a_refusal() {
    let temp = workspace(&[("stamp", "")], &["stamp"], "# Cache\n\n## Rules\n");
    let error = audit_with(temp.path(), &ALLOWED).expect_err("no section is a refusal");
    assert!(
        matches!(error, BuildScriptsError::NoRecordSection),
        "{error}"
    );

    fs::remove_file(temp.path().join(RECORD_FILE)).expect("remove the record file");
    let error = audit_with(temp.path(), &ALLOWED).expect_err("no file is a refusal");
    assert!(
        matches!(error, BuildScriptsError::RecordFile { .. }),
        "{error}"
    );
}

#[test]
fn a_workspace_with_no_member_is_a_refusal() {
    let temp = workspace(&[], &[], RECORDS);
    // Cargo refuses a pattern that matches nothing, but it accepts an empty list.
    write(temp.path(), "Cargo.toml", "[workspace]\nmembers = []\n");
    let error = audit_with(temp.path(), &[]).expect_err("no member is a refusal");
    assert!(matches!(error, BuildScriptsError::NoMembers), "{error}");
}

#[test]
fn each_build_script_of_this_workspace_has_a_recorded_exception() {
    let report = audit(&repository_root()).expect("the audit reaches a verdict");
    assert!(report.is_compliant(), "{report}");
    assert!(
        report.members_examined() > 50,
        "the audit read only {} members",
        report.members_examined()
    );
}
