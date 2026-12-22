//! Mutation test of the clippy ban on `arboard::Clipboard`.
//!
//! `clippy.toml` bans `arboard::Clipboard` in `disallowed-types` and
//! `arboard::Clipboard::new` in `disallowed-methods`. Only `sysclip` may name
//! them. This test builds a small workspace on disk, runs the real clippy on
//! it, and checks which lines of the fixture the ban reports. The module
//! [`support`] holds the code that builds the workspace and runs clippy.
//!
//! Each syntactic form lives in its own module file. A diagnostic then maps to
//! one form by the name of its file. A path with no import, an import, a type
//! annotation, an alias, and a renamed dependency are separate ways for a ban
//! to go quiet. Two files are the negative half: an exempt call and a clean
//! file.
//!
//! The fixture holds a stand-in crate that is named `arboard`. Clippy matches a
//! banned path by the name of the crate and the path of the item. The stand-in
//! is thus enough, and the fixture builds in seconds without a registry.

mod support;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use support::{expected_bans, quiet_files, Form, Package, METHODS_LINT, TYPES_LINT};

/// The source of the stand-in crate.
const STAND_IN: &str = "pub struct Clipboard;\n\nimpl Clipboard {\n    pub fn new() -> Result<Self, String> {\n        Ok(Self)\n    }\n}\n";

/// Each module file of the fixture, the lint that the ban must raise on it,
/// and its source. A `None` lint means that the file must raise nothing.
const FORMS: &[Form] = &[
    (
        "imported.rs",
        Some(TYPES_LINT),
        "use arboard::Clipboard;\n\npub fn f(_c: Option<Clipboard>) {}\n",
    ),
    (
        "called.rs",
        Some(METHODS_LINT),
        "pub fn g() {\n    let _ = arboard::Clipboard::new();\n}\n",
    ),
    (
        "annotated.rs",
        Some(TYPES_LINT),
        "pub fn h(_c: &arboard::Clipboard) {}\n",
    ),
    (
        "aliased.rs",
        Some(TYPES_LINT),
        "use arboard::Clipboard as Board;\n\npub fn i(_c: Option<Board>) {}\n",
    ),
    (
        "renamed_crate.rs",
        Some(METHODS_LINT),
        "pub fn k() {\n    let _ = clip::Clipboard::new();\n}\n",
    ),
    (
        "exempt.rs",
        None,
        "#[expect(\n    clippy::disallowed_methods,\n    clippy::disallowed_types,\n    reason = \"the fixture of an exemption\"\n)]\npub fn m() {\n    let _ = arboard::Clipboard::new();\n}\n",
    ),
    ("clean.rs", None, "pub fn n() -> u32 {\n    7\n}\n"),
];

/// The two stand-in crates. Cargo refuses two dependencies on one package under
/// two names. A second package of the same name, at another path, is a different
/// package.
const PACKAGES: &[Package] = &[
    Package {
        directory: "arboard",
        name: "arboard",
        dependency: "arboard",
        source: STAND_IN,
    },
    Package {
        directory: "arboard-copy",
        name: "arboard",
        dependency: "clip",
        source: STAND_IN,
    },
];

/// Runs clippy on the fixture one time for all of the tests.
fn ban_diagnostics() -> &'static BTreeSet<(String, String)> {
    static RESULT: OnceLock<BTreeSet<(String, String)>> = OnceLock::new();
    RESULT.get_or_init(|| support::run_clippy(PACKAGES, FORMS))
}

#[test]
fn clippy_bans_the_clipboard_of_arboard_in_each_syntactic_form() {
    let found = ban_diagnostics();
    let expected = expected_bans(FORMS);
    assert!(
        expected.is_subset(found),
        "the ban missed a form.\nexpected at least: {expected:#?}\nfound: {found:#?}"
    );
}

#[test]
fn clippy_leaves_the_exempt_and_the_clean_forms_alone() {
    let found = ban_diagnostics();
    let quiet = quiet_files(FORMS);
    let wrongly: Vec<_> = found
        .iter()
        .filter(|(file, _)| quiet.contains(file.as_str()))
        .collect();
    assert!(wrongly.is_empty(), "the ban flagged {wrongly:#?}");
}

#[test]
fn clippy_raises_no_other_ban_diagnostic_than_the_expected_ones() {
    let found = ban_diagnostics();
    let expected = expected_bans(FORMS);
    let flagged_files: BTreeSet<&str> = expected.iter().map(|(file, _)| file.as_str()).collect();
    let stray: Vec<_> = found
        .iter()
        .filter(|(file, _)| !flagged_files.contains(file.as_str()))
        .collect();
    assert!(
        stray.is_empty(),
        "the ban flagged an unexpected file: {stray:#?}"
    );
}
