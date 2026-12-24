//! The findings about the targets of one package.

use std::collections::BTreeSet;

use super::discover::{Package, Target};
use super::{Finding, Problem, Rule};

/// The crate types that make cargo write a file with each dependency in it.
const ARCHIVE_TYPES: [&str; 2] = ["staticlib", "cdylib"];

/// The kinds of a target that is not the library of its package.
const EXAMPLE: &str = "example";
const TEST: &str = "test";
const BIN: &str = "bin";
const BUILD_SCRIPT: &str = "custom-build";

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
    found.push((Rule::BinHarness, names(&without_a_test(&bins, problems))));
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

/// The binaries that get a test harness, and that have no test in their whole
/// module tree. A source file that the audit cannot read is a problem.
fn without_a_test<'a>(bins: &[&'a Target], problems: &mut Vec<Problem>) -> Vec<&'a Target> {
    let mut without = Vec::new();
    for bin in bins.iter().filter(|bin| bin.test) {
        match modtree::holds_test(&bin.src_path) {
            Ok(true) => {}
            Ok(false) => without.push(*bin),
            Err(error) => problems.push(Problem {
                path: bin.src_path.clone(),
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
