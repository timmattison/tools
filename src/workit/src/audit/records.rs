//! Reads the recorded exceptions of `docs/build-cache.md`.
//!
//! The output of a build script is an input of each target of its package, thus
//! a package has one only with a recorded reason. The record is a level-3
//! heading in the section `## Recorded exceptions`, for example
//! ``### `buildinfo`: a build script stamps the commit``.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

/// The file with the records, relative to the top directory of the repository.
pub const RECORD_FILE: &str = "docs/build-cache.md";

/// The level-2 heading of the section with the records.
const SECTION: &str = "Recorded exceptions";

/// Each package that a record of the repository at `top` names. A repository
/// with no record file has no record.
///
/// # Errors
///
/// Gives the error of the operating system when the file is there and cannot be
/// read.
pub fn packages(top: &Path) -> io::Result<BTreeSet<String>> {
    match fs::read_to_string(top.join(RECORD_FILE)) {
        Ok(markdown) => Ok(named_in(&markdown)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

/// Each package that the heading of a record names: each code span of the
/// heading, and the text before its first colon.
fn named_in(markdown: &str) -> BTreeSet<String> {
    let mut packages = BTreeSet::new();
    let mut in_section = false;
    // The text of the open heading, and its code spans.
    let mut heading: Option<(String, Vec<String>)> = None;
    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some((String::new(), Vec::new())),
            Event::Text(text) => {
                if let Some((all, _)) = &mut heading {
                    all.push_str(&text);
                }
            }
            Event::Code(code) => {
                if let Some((all, spans)) = &mut heading {
                    all.push_str(&code);
                    spans.push(code.into_string());
                }
            }
            Event::End(TagEnd::Heading(level)) => {
                let (text, spans) = heading.take().unwrap_or_default();
                match level {
                    HeadingLevel::H1 | HeadingLevel::H2 => in_section = text.trim() == SECTION,
                    HeadingLevel::H3 if in_section => {
                        packages.extend(spans);
                        packages.extend(text.split_once(':').map(|(name, _)| name.to_owned()));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    packages
}
