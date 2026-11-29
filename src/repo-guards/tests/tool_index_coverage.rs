//! Guard tests for `repo_guards::tool_index::audit`.
//!
//! Every test builds a real workspace on disk and feeds it to the real
//! `audit()` — member enumeration, binary discovery, markdown parsing, and
//! comparison together, rather than a string predicate in isolation.
//!
//! Each mutation test asserts the whole list of violations, not only that the
//! report is not compliant. A fixture can break the rule in two ways at once,
//! and a test that asserts "not compliant" still passes when the check it
//! exists for stops working, because the other fault remains.
//!
//! Parallel safety: this workspace's tests share `./target` with the pre-commit
//! hook's own `cargo test`, so two copies of any test here can run at the same
//! moment. Every fixture lives in its own `tempfile::TempDir`, whose name the
//! OS makes unique. Nothing is keyed on a fixed path under the temp dir, the
//! repo, or the home dir.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use repo_guards::tool_index::{self, Block, Violation, MAX_ENTRY_CHARS};
use tempfile::TempDir;

/// The binaries of each fixture workspace that does not say otherwise.
const TOOLS: [&str; 2] = ["aa", "bb"];

/// The entry of `aa`, in the form that the rule asks for.
const AA_ENTRY: &str = "- [aa](src/aa/README.md) — Prints the caller identity.";

/// The entry of `bb`, in the form that the rule asks for.
const BB_ENTRY: &str = "- [bb](src/bb/README.md) — Does the other thing.";

/// The text of each fixture `README.md` before its tools section.
///
/// It holds the parts of the real `README.md` that the rule must not refuse: a
/// title, a paragraph that names tools, and a `## Shared Libraries` section
/// whose level-3 heading starts with the name of a tool.
const PREFIX: &str = "\
# Tools

Some prose that names aa and bb.

## Shared Libraries

### aa-core

A library, not a binary.

## The tools

";

/// A `README.md` whose tools section holds `section`.
fn readme(section: &str) -> String {
    format!("{PREFIX}{section}\n")
}

/// The line of `README.md` that holds line `index` (0-based) of the section
/// that [`readme`] got.
fn line(index: usize) -> usize {
    PREFIX.matches('\n').count() + 1 + index
}

/// The lines of the section, joined into one text.
fn section(lines: &[&str]) -> String {
    lines.join("\n")
}

/// Build a workspace on disk: one member crate for each name in `bins`, each
/// with a `src/main.rs` and a `README.md`, plus `readme` as the index at the
/// root.
fn workspace(bins: &[&str], readme: &str) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    let root = dir.path();

    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");
    write(root, "README.md", readme);

    for name in bins {
        let member = root.join("src").join(name);
        write(
            &member,
            "Cargo.toml",
            &format!("[package]\nname = \"{name}\"\nedition = \"2021\"\n"),
        );
        write(&member, "src/main.rs", "fn main() {}\n");
        write(&member, "README.md", &format!("# {name}\n"));
    }

    dir
}

/// Write `contents` to `dir/relative`, creating the parent directories.
fn write(dir: &Path, relative: &str, contents: &str) {
    write_bytes(dir, relative, contents.as_bytes());
}

/// Write `contents` to `dir/relative`, creating the parent directories.
fn write_bytes(dir: &Path, relative: &str, contents: &[u8]) {
    let path = dir.join(relative);
    let parent = path.parent().expect("a path with a parent");
    fs::create_dir_all(parent)
        .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    fs::write(&path, contents).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

/// The violations of `ws`.
fn violations_of(ws: &TempDir) -> Vec<Violation> {
    tool_index::audit(ws.path())
        .expect("the audit reaches a verdict")
        .violations()
        .to_vec()
}

/// The violations of a workspace of [`TOOLS`] whose `README.md` holds `section`
/// as its tools section.
fn violations(section: &str) -> Vec<Violation> {
    violations_of(&workspace(&TOOLS, &readme(section)))
}

/// Absolute, canonical path to this repository's root, derived from the crate
/// being compiled rather than the working directory (which `cargo test` does
/// not pin).
fn repo_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::canonicalize(&root)
        .unwrap_or_else(|e| panic!("cannot canonicalize {}: {e}", root.display()))
}

#[test]
fn every_binary_of_this_repository_has_one_entry_in_the_index() {
    let report = tool_index::audit(&repo_root()).expect("the audit reaches a verdict");

    assert!(
        report.binaries_examined() > 50,
        "this workspace builds dozens of binaries, so a smaller count means the guard \
         enumerated the wrong thing and would report clean for the wrong reason: {report:?}"
    );
    assert!(report.is_compliant(), "{report}");
}

// ---------------------------------------------------------------------------
// The form that the rule asks for.
// ---------------------------------------------------------------------------

#[test]
fn an_index_in_the_ruled_form_is_compliant() {
    assert_eq!(violations(&section(&[AA_ENTRY, BB_ENTRY])), []);
}

/// A blank line between the entries makes the list loose. Each item of a loose
/// list holds one paragraph on one line, which is what the rule asks for, so
/// the guard must not read the blank line as a second line of the entry.
#[test]
fn a_loose_list_is_compliant() {
    assert_eq!(violations(&section(&[AA_ENTRY, "", BB_ENTRY])), []);
}

/// The limit counts characters, not bytes. Each `é` is two bytes in UTF-8, so a
/// guard that counts bytes refuses this line.
#[test]
fn an_entry_of_exactly_the_limit_in_multibyte_characters_is_compliant() {
    let entry = entry_of_chars(MAX_ENTRY_CHARS);
    assert!(
        entry.len() > MAX_ENTRY_CHARS,
        "the fixture must be longer than the limit in bytes"
    );

    assert_eq!(violations(&section(&[&entry, BB_ENTRY])), []);
}

/// A file with CRLF line endings ends each line with a carriage return before
/// the newline. The carriage return is not a character of the entry, so a guard
/// that counts it refuses this line.
#[test]
fn an_entry_of_exactly_the_limit_with_crlf_line_endings_is_compliant() {
    let entry = entry_of_chars(MAX_ENTRY_CHARS);
    let crlf = readme(&section(&[&entry, BB_ENTRY])).replace('\n', "\r\n");

    assert_eq!(violations_of(&workspace(&TOOLS, &crlf)), []);
}

/// The entry of `aa`, padded with `é` to exactly `chars` characters.
fn entry_of_chars(chars: usize) -> String {
    let head = "- [aa](src/aa/README.md) — ";
    let padding = chars
        .checked_sub(head.chars().count())
        .expect("the limit is longer than the head of an entry");
    format!("{head}{}", "é".repeat(padding))
}

// ---------------------------------------------------------------------------
// Mutation tests: one fixture for each form that the rule refuses.
//
// A guard that cannot fail is worse than no guard, because "clean" and "I never
// looked" print identically. The set is organised by *syntactic form*, not by
// the one spelling that prompted the guard. A fixture set with one shape per
// construct is what stops the guard from silently accepting the next shape
// somebody writes.
// ---------------------------------------------------------------------------

#[test]
fn a_missing_entry_is_refused() {
    assert_eq!(
        violations(&section(&[AA_ENTRY])),
        [Violation::Missing {
            binary: "bb".to_owned()
        }]
    );
}

#[test]
fn two_entries_for_one_tool_are_refused() {
    assert_eq!(
        violations(&section(&[AA_ENTRY, BB_ENTRY, AA_ENTRY])),
        [Violation::Duplicate {
            binary: "aa".to_owned(),
            lines: vec![line(0), line(2)],
        }]
    );
}

#[test]
fn a_nested_list_is_refused() {
    let nested = section(&[AA_ENTRY, "  - To install: `cargo install aa`", BB_ENTRY]);

    assert_eq!(
        violations(&nested),
        [
            Violation::MultiLine { line: line(0) },
            Violation::ExtraBlock {
                line: line(0),
                block: Block::List,
            },
        ]
    );
}

/// A second paragraph of an item needs a blank line and an indent, so the
/// item holds two blocks.
#[test]
fn a_second_paragraph_in_an_entry_is_refused() {
    let second = section(&[AA_ENTRY, "", "  More about aa.", "", BB_ENTRY]);

    assert_eq!(
        violations(&second),
        [
            Violation::MultiLine { line: line(0) },
            Violation::ExtraBlock {
                line: line(0),
                block: Block::Paragraph,
            },
        ]
    );
}

/// A line that starts at the left margin, with no marker, continues the
/// paragraph of the item above it. The item still holds one paragraph, so a
/// check that counts blocks passes it, and the source range of the item shows
/// the second line.
#[test]
fn a_lazy_continuation_line_is_refused() {
    let lazy = section(&[
        "- [aa](src/aa/README.md) — Prints the caller",
        "identity.",
        BB_ENTRY,
    ]);

    assert_eq!(violations(&lazy), [Violation::MultiLine { line: line(0) }]);
}

#[test]
fn a_hard_line_break_is_refused() {
    for hard_break in ["\\", "  "] {
        let broken = section(&[
            &format!("- [aa](src/aa/README.md) — Prints the caller{hard_break}"),
            "  identity.",
            BB_ENTRY,
        ]);

        assert_eq!(
            violations(&broken),
            [Violation::MultiLine { line: line(0) }],
            "a hard line break spelled {hard_break:?} must be refused"
        );
    }
}

#[test]
fn an_entry_longer_than_the_limit_is_refused() {
    let entry = entry_of_chars(MAX_ENTRY_CHARS + 1);

    assert_eq!(
        violations(&section(&[&entry, BB_ENTRY])),
        [Violation::TooLong {
            line: line(0),
            chars: MAX_ENTRY_CHARS + 1,
        }]
    );
}

#[test]
fn a_link_to_the_readme_of_another_crate_is_refused() {
    let wrong = section(&[
        "- [aa](src/bb/README.md) — Prints the caller identity.",
        BB_ENTRY,
    ]);

    assert_eq!(
        violations(&wrong),
        [Violation::WrongTarget {
            line: line(0),
            binary: "aa".to_owned(),
            target: "src/bb/README.md".to_owned(),
            expected: "src/aa/README.md".to_owned(),
        }]
    );
}

#[test]
fn a_link_to_a_missing_file_is_refused() {
    let ws = workspace(&TOOLS, &readme(&section(&[AA_ENTRY, BB_ENTRY])));
    fs::remove_file(ws.path().join("src/aa/README.md")).expect("remove the README of aa");

    assert_eq!(
        violations_of(&ws),
        [Violation::MissingReadme {
            line: line(0),
            binary: "aa".to_owned(),
            path: "src/aa/README.md".to_owned(),
        }]
    );
}

/// The link points to the README of `aa`, but its text is not the name of
/// `aa`, so the entry documents no tool and `aa` has no entry.
#[test]
fn link_text_that_is_not_the_name_of_the_tool_is_refused() {
    let wrong = section(&[
        "- [the aa tool](src/aa/README.md) — Prints the caller identity.",
        BB_ENTRY,
    ]);

    assert_eq!(
        violations(&wrong),
        [
            Violation::LinkTextNotTool {
                line: line(0),
                text: "the aa tool".to_owned(),
                binaries: vec!["aa".to_owned()],
            },
            Violation::Missing {
                binary: "aa".to_owned()
            },
        ]
    );
}

/// An entry stays after its tool leaves the workspace, as `tsm` and
/// `claude-usage` did.
#[test]
fn an_entry_for_a_binary_that_cargo_does_not_build_is_refused() {
    let stale = section(&[AA_ENTRY, BB_ENTRY, "- [tsm](src/tsm/README.md) — Gone."]);

    assert_eq!(
        violations(&stale),
        [Violation::UnknownTool {
            line: line(2),
            name: "tsm".to_owned(),
        }]
    );
}

/// The old form of an entry, from before the README split, starts with the
/// name of the tool and not with a link. So does an entry whose link is not
/// its first word.
#[test]
fn an_entry_that_does_not_start_with_a_link_is_refused() {
    for entry in [
        "- aa — Prints the caller identity.",
        "- The [aa](src/aa/README.md) tool prints the caller identity.",
    ] {
        assert_eq!(
            violations(&section(&[entry, BB_ENTRY])),
            [
                Violation::NoLink { line: line(0) },
                Violation::Missing {
                    binary: "aa".to_owned()
                },
            ],
            "the entry {entry:?} must be refused"
        );
    }
}

#[test]
fn a_heading_in_the_tools_section_is_refused() {
    let heading = section(&[AA_ENTRY, BB_ENTRY, "", "### Not moved yet"]);

    assert_eq!(
        violations(&heading),
        [Violation::StrayBlock {
            line: line(3),
            block: Block::Heading,
        }]
    );
}

#[test]
fn a_paragraph_in_the_tools_section_is_refused() {
    let prose = section(&[AA_ENTRY, BB_ENTRY, "", "Each tool has a README."]);

    assert_eq!(
        violations(&prose),
        [Violation::StrayBlock {
            line: line(3),
            block: Block::Paragraph,
        }]
    );
}

/// A thematic break comes from the parser as its own event, not as the start of
/// a block, so it needs a fixture of its own.
#[test]
fn a_thematic_break_in_the_tools_section_is_refused() {
    let rule = section(&[AA_ENTRY, BB_ENTRY, "", "---"]);

    assert_eq!(
        violations(&rule),
        [Violation::StrayBlock {
            line: line(3),
            block: Block::ThematicBreak,
        }]
    );
}

/// A new bullet character starts a second list. Its items are not entries, so
/// `bb` has no entry.
#[test]
fn a_second_list_in_the_tools_section_is_refused() {
    let second = section(&[AA_ENTRY, "* [bb](src/bb/README.md) — Does the other thing."]);

    assert_eq!(
        violations(&second),
        [
            Violation::StrayBlock {
                line: line(1),
                block: Block::List,
            },
            Violation::Missing {
                binary: "bb".to_owned()
            },
        ]
    );
}

#[test]
fn a_level_two_section_for_a_tool_is_refused() {
    let text = format!(
        "{}\n## bb (the other one)\n\nDoes the other thing.\n",
        readme(&section(&[AA_ENTRY, BB_ENTRY]))
    );
    let heading_line = text
        .lines()
        .position(|l| l.starts_with("## bb"))
        .expect("the fixture holds the heading")
        + 1;

    assert_eq!(
        violations_of(&workspace(&TOOLS, &text)),
        [Violation::ToolHeading {
            line: heading_line,
            binary: "bb".to_owned(),
        }]
    );
}

/// A heading that starts with a longer word than a tool name, for example
/// `aardvark` or `aa-core`, does not start with the name of the tool `aa`.
#[test]
fn a_level_two_heading_that_names_no_tool_is_compliant() {
    let text = format!(
        "{}\n## aardvark\n\n## aa-core\n\n## Notes about aa\n",
        readme(&section(&[AA_ENTRY, BB_ENTRY]))
    );

    assert_eq!(violations_of(&workspace(&TOOLS, &text)), []);
}

// ---------------------------------------------------------------------------
// A mention is not an entry.
// ---------------------------------------------------------------------------

#[test]
fn a_name_only_in_a_readme_code_block_is_not_an_entry() {
    let text = format!(
        "{}\n## Examples\n\n```bash\nbb --help\n```\n",
        readme(AA_ENTRY)
    );

    assert_eq!(
        violations_of(&workspace(&TOOLS, &text)),
        [Violation::Missing {
            binary: "bb".to_owned()
        }],
        "a command line in a code block documents nothing"
    );
}

#[test]
fn a_name_only_in_readme_prose_is_not_an_entry() {
    let text = format!(
        "{}\n## Notes\n\nRun bb when you need the other thing.\n",
        readme(AA_ENTRY)
    );

    assert_eq!(
        violations_of(&workspace(&TOOLS, &text)),
        [Violation::Missing {
            binary: "bb".to_owned()
        }]
    );
}

#[test]
fn a_link_in_a_nested_item_is_not_an_entry() {
    let nested = section(&[
        AA_ENTRY,
        "  - [bb](src/bb/README.md) — Does the other thing.",
    ]);

    assert_eq!(
        violations(&nested),
        [
            Violation::MultiLine { line: line(0) },
            Violation::ExtraBlock {
                line: line(0),
                block: Block::List,
            },
            Violation::Missing {
                binary: "bb".to_owned()
            },
        ],
        "a nested item describes its parent; it is not an entry of its own"
    );
}

// ---------------------------------------------------------------------------
// Binary discovery.
// ---------------------------------------------------------------------------

/// The package is named `renamed`, and the binary it builds is named `aa`.
/// The link names the binary and points to the README of the crate.
#[test]
fn a_binary_declared_by_an_explicit_bin_table_is_examined() {
    let dir = TempDir::new().expect("a temp dir");
    let root = dir.path();
    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");
    write(
        root,
        "README.md",
        &readme("- [aa](src/renamed/README.md) — Prints the caller identity."),
    );
    let member = root.join("src").join("renamed");
    write(
        &member,
        "Cargo.toml",
        "[package]\nname = \"renamed\"\nedition = \"2021\"\n\n[[bin]]\nname = \"aa\"\npath = \"src/main.rs\"\n",
    );
    write(&member, "src/main.rs", "fn main() {}\n");
    write(&member, "README.md", "# aa\n");

    let report = tool_index::audit(root).expect("the audit reaches a verdict");

    assert_eq!(report.binaries_examined(), 1);
    assert!(report.is_compliant(), "{report}");
}

#[test]
fn a_binary_under_src_bin_is_examined() {
    let dir = TempDir::new().expect("a temp dir");
    let root = dir.path();
    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");
    write(root, "README.md", &readme(""));
    let member = root.join("src").join("host");
    write(
        &member,
        "Cargo.toml",
        "[package]\nname = \"host\"\nedition = \"2021\"\n",
    );
    write(&member, "src/lib.rs", "");
    write(&member, "src/bin/bb.rs", "fn main() {}\n");

    assert_eq!(
        tool_index::audit(root)
            .expect("the audit reaches a verdict")
            .violations(),
        [Violation::Missing {
            binary: "bb".to_owned()
        }],
        "a binary cargo builds from src/bin is a tool like any other"
    );
}

// ---------------------------------------------------------------------------
// Fail-closed refusals. Each asks the guard to report on something it cannot
// see, and asserts it refuses rather than returning a clean verdict.
// ---------------------------------------------------------------------------

#[test]
fn a_readme_with_no_tools_section_refuses() {
    let ws = workspace(&["aa"], "# Tools\n\nNothing here.\n");

    let error = tool_index::audit(ws.path()).expect_err("a README with no tool list is a refusal");

    assert!(
        matches!(error, tool_index::ToolIndexError::NoToolsSection { .. }),
        "unexpected error: {error}"
    );
}

/// CommonMark gives each text a parse, so the one README that the guard
/// cannot parse is one it cannot read as text.
#[test]
fn a_readme_that_is_not_utf8_refuses() {
    let ws = workspace(&["aa"], "");
    let mut bytes = readme(AA_ENTRY).into_bytes();
    bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
    write_bytes(ws.path(), "README.md", &bytes);

    let error = tool_index::audit(ws.path()).expect_err("a README that is not UTF-8 is a refusal");

    assert!(
        matches!(error, tool_index::ToolIndexError::ReadIndex { .. }),
        "unexpected error: {error}"
    );
}

#[test]
fn a_workspace_with_no_binaries_refuses() {
    let dir = TempDir::new().expect("a temp dir");
    let root = dir.path();
    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");
    write(root, "README.md", &readme(AA_ENTRY));
    let member = root.join("src").join("libonly");
    write(
        &member,
        "Cargo.toml",
        "[package]\nname = \"libonly\"\nedition = \"2021\"\n",
    );
    write(&member, "src/lib.rs", "");

    let error = tool_index::audit(root).expect_err("a workspace with no tools is a refusal");

    assert!(
        matches!(error, tool_index::ToolIndexError::NoBinaries),
        "unexpected error: {error}"
    );
}

#[test]
fn a_missing_index_refuses() {
    let ws = workspace(&["aa"], "");
    fs::remove_file(ws.path().join("README.md")).expect("remove the index");

    let error = tool_index::audit(ws.path()).expect_err("an absent index is a refusal");

    assert!(
        matches!(error, tool_index::ToolIndexError::ReadIndex { .. }),
        "unexpected error: {error}"
    );
}

#[test]
fn a_manifest_that_moves_binary_discovery_refuses() {
    let dir = TempDir::new().expect("a temp dir");
    let root = dir.path();
    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");
    write(root, "README.md", &readme(AA_ENTRY));
    let member = root.join("src").join("aa");
    write(
        &member,
        "Cargo.toml",
        "[package]\nname = \"aa\"\nedition = \"2021\"\nautobins = false\n",
    );
    write(&member, "src/main.rs", "fn main() {}\n");

    let error = tool_index::audit(root).expect_err("a moved discovery rule is a refusal");

    assert!(
        matches!(
            error,
            tool_index::ToolIndexError::AutoDiscoveryOverride { .. }
        ),
        "unexpected error: {error}"
    );
}

// ---------------------------------------------------------------------------
// Parity with cargo.
// ---------------------------------------------------------------------------

#[test]
fn the_guard_enumerates_exactly_the_binaries_cargo_builds() {
    let root = repo_root();

    let guard: BTreeSet<String> = tool_index::binaries(&root).expect("the binaries are enumerable");
    let cargo = cargo_binary_names(&root);

    assert_eq!(
        guard, cargo,
        "the guard's model of cargo's binary discovery has drifted from cargo's own answer; \
         a binary the guard never enumerates is one it can never report as undocumented"
    );
}

/// Every binary target name `cargo metadata` reports for the workspace at
/// `repo_root`.
///
/// This is the *ground truth* the guard is measured against. Asking cargo is
/// what turns "the guard found nothing wrong" into a claim about the tools that
/// exist, rather than about the tools the guard happened to look for.
fn cargo_binary_names(repo_root: &Path) -> BTreeSet<String> {
    let output = childenv::fixture_command(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(repo_root)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "cannot run `cargo metadata` in {}: {e}",
                repo_root.display()
            )
        });

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "`cargo metadata` in {} exited with {}:\n{stderr}",
        repo_root.display(),
        output.status
    );

    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!("cannot parse the output of `cargo metadata` as JSON: {e}\nstderr:\n{stderr}")
    });

    let packages = metadata
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("`cargo metadata` reported no `packages` array"));

    let mut names = BTreeSet::new();
    for package in packages {
        let targets = package
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("a package in `cargo metadata` has no `targets` array"));
        for target in targets {
            let kinds = target
                .get("kind")
                .and_then(serde_json::Value::as_array)
                .unwrap_or_else(|| panic!("a target in `cargo metadata` has no `kind` array"));
            if kinds.iter().any(|kind| kind.as_str() == Some("bin")) {
                names.insert(
                    target
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_else(|| {
                            panic!("a binary target in `cargo metadata` has no name")
                        })
                        .to_owned(),
                );
            }
        }
    }

    assert!(
        !names.is_empty(),
        "`cargo metadata` reported no binaries at all, so the comparison would prove nothing"
    );
    names
}
