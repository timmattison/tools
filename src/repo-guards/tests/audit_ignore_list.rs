//! Each advisory that `.cargo/audit.toml` ignores must have a comment that
//! names the issue that removes it. `cargo audit` reads the list and not the
//! comments, so an entry with no issue hides its advisory with no end.

use std::fs;
use std::path::Path;

use toml_edit::DocumentMut;

/// The text that names an issue, before its number.
const ISSUE_MARKER: &str = "issue #";

/// The entries of `advisories.ignore` in `text` whose own comment names no
/// issue. The comment of an entry is the one directly above it.
///
/// # Panics
///
/// Panics when `text` is not TOML, or when it holds no `advisories.ignore`
/// array of strings, because a list that the test cannot find looks clean.
fn entries_without_issue(text: &str) -> Vec<String> {
    let document: DocumentMut = text.parse().expect("the ignore list must be TOML");
    document["advisories"]["ignore"]
        .as_array()
        .expect("advisories.ignore must be an array")
        .iter()
        .filter(|entry| {
            let comment = entry
                .decor()
                .prefix()
                .and_then(|prefix| prefix.as_str())
                .unwrap_or_default()
                .to_lowercase();
            !comment
                .split(ISSUE_MARKER)
                .skip(1)
                .any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
        .map(|entry| {
            entry
                .as_str()
                .expect("an entry must be a string")
                .to_owned()
        })
        .collect()
}

#[test]
fn each_ignored_advisory_names_its_issue() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cargo/audit.toml");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));

    assert_eq!(
        entries_without_issue(&text),
        [] as [&str; 0],
        "give each entry of {} a comment with its reason and `Issue #N`",
        path.display()
    );
}

/// The check must report an entry with no comment, and an entry whose comment
/// names no issue. The comment of one entry does not cover the next one.
#[test]
fn an_entry_that_names_no_issue_is_reported() {
    let text = r#"
[advisories]
ignore = [
    # A reason. Issue #739 removes it.
    "RUSTSEC-0000-0001",
    "RUSTSEC-0000-0002",
    # A reason with no issue.
    "RUSTSEC-0000-0003",
    # A reason, and issue #N.
    "RUSTSEC-0000-0004",
]
"#;

    assert_eq!(
        entries_without_issue(text),
        [
            "RUSTSEC-0000-0002",
            "RUSTSEC-0000-0003",
            "RUSTSEC-0000-0004"
        ]
    );
}
