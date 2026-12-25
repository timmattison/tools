//! The findings about the targets of one package.

use std::collections::BTreeSet;

use toml::{Table, Value};

use super::debug_info::read_manifest;
use super::discover::{Package, Target, BUILD_SCRIPT};
use super::{Finding, Problem, Rule};

/// The crate types that make cargo write a file with each dependency in it.
const ARCHIVE_TYPES: [&str; 2] = ["staticlib", "cdylib"];

/// The kinds of a target that is not the library of its package.
const EXAMPLE: &str = "example";
const TEST: &str = "test";
const BIN: &str = "bin";

/// Each finding about the targets of `package`. `manifest` is the path of the
/// root manifest of its workspace, relative to the repository. `recorded` holds
/// each package whose build script has a recorded exception.
pub fn findings(
    package: &Package,
    manifest: &str,
    recorded: &BTreeSet<String>,
    problems: &mut Vec<Problem>,
) -> Vec<Finding> {
    let of_kind = |kind: &str| -> Vec<&Target> {
        package
            .targets
            .iter()
            .filter(|target| target.kind.iter().any(|name| name == kind))
            .collect()
    };
    let tests = of_kind(TEST);
    let bins = of_kind(BIN);

    let mut found = Vec::new();
    if tests.len() > 1 {
        found.push((Rule::TestTargets, names(&tests)));
    }
    if bins.len() > 1 {
        found.push((Rule::ManyBins, names(&bins)));
    }
    found.push((
        Rule::BinHarness,
        names(&without_a_test(package, &bins, problems)),
    ));
    found.push((Rule::UnusedCrateType, archive_types(package)));
    if !recorded.contains(&package.name) {
        // Cargo gives each build script the same name, thus the finding names
        // the file.
        let files = of_kind(BUILD_SCRIPT)
            .iter()
            .filter_map(|script| script.src_path.file_name())
            .map(|file| file.to_string_lossy().into_owned())
            .collect();
        found.push((Rule::BuildScript, files));
    }

    found
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(rule, items)| Finding {
            manifest: Some(manifest.to_owned()),
            package: package.name.clone(),
            rule,
            count: items.len(),
            detail: items.join(", "),
        })
        .collect()
}

/// The name of each target.
fn names(targets: &[&Target]) -> Vec<String> {
    targets.iter().map(|target| target.name.clone()).collect()
}

/// The binaries of `package` that get a test harness, and that have no test in
/// their whole module tree. A source file that the audit cannot read is a
/// problem.
fn without_a_test<'a>(
    package: &Package,
    bins: &[&'a Target],
    problems: &mut Vec<Problem>,
) -> Vec<&'a Target> {
    // `cargo test` runs the main function of a binary with its own harness.
    let own_harness = own_harness(package, problems);
    let mut without = Vec::new();
    for bin in bins
        .iter()
        .filter(|bin| bin.test && !own_harness.contains(&bin.name))
    {
        match modtree::holds_test(&bin.src_path) {
            Ok(true) => {}
            Ok(false) => without.push(*bin),
            Err(error) => problems.push(Problem {
                paths: vec![bin.src_path.clone()],
                message: format!(
                    "cannot look for the tests of the binary `{}`: {error}. Make the binary \
                     compile, and then run the audit again.",
                    bin.name
                ),
            }),
        }
    }
    without
}

/// The name of each binary of `package` with `harness = false`, which
/// `cargo metadata` does not give.
fn own_harness(package: &Package, problems: &mut Vec<Problem>) -> BTreeSet<String> {
    let path = &package.manifest_path;
    let manifest = read_manifest(path).unwrap_or_else(|fault| {
        problems.push(Problem {
            paths: vec![path.clone()],
            message: format!(
                "cannot read the binaries of {}: {fault}. Correct the manifest, and then run the \
                 audit again.",
                path.display()
            ),
        });
        Table::new()
    });
    let bins = manifest.get("bin").and_then(Value::as_array);
    bins.into_iter()
        .flatten()
        .filter(|bin| bin.get("harness").and_then(Value::as_bool) == Some(false))
        .filter_map(|bin| bin.get("name")?.as_str().map(str::to_owned))
        .collect()
}

/// Each crate type of the library of `package` that writes an archive or a
/// shared library.
fn archive_types(package: &Package) -> Vec<String> {
    package
        .targets
        .iter()
        .filter(|target| !target.kind.iter().any(|kind| kind == EXAMPLE))
        .flat_map(|target| &target.crate_types)
        .filter(|crate_type| ARCHIVE_TYPES.contains(&crate_type.as_str()))
        .cloned()
        .collect()
}
