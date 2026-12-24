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

/// One open heading.
#[derive(Default)]
struct Heading {
    text: String,
    /// Each code span, with its position in the text.
    spans: Vec<(usize, String)>,
    /// The position of the first colon that is not in a code span.
    colon: Option<usize>,
}

impl Heading {
    /// Each package that the heading names: the text and the code spans before
    /// the colon. The reason after it can hold code. With no colon, only a code
    /// span that starts the heading is a name.
    fn names(self) -> Vec<String> {
        let end = self.colon.unwrap_or(1);
        let before = self.colon.and_then(|colon| self.text.get(..colon));
        let mut names: Vec<String> = before.map(str::to_owned).into_iter().collect();
        let spans = self.spans.into_iter().filter(|(start, _)| *start < end);
        names.extend(spans.map(|(_, name)| name));
        names
    }
}

/// Each package that the heading of a record names.
fn named_in(markdown: &str) -> BTreeSet<String> {
    let mut packages = BTreeSet::new();
    let mut in_section = false;
    let mut open: Option<Heading> = None;
    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { .. }) => open = Some(Heading::default()),
            Event::Text(text) => {
                if let Some(heading) = &mut open {
                    let start = heading.text.len();
                    let colon = text.find(':').map(|position| start + position);
                    heading.colon = heading.colon.or(colon);
                    heading.text.push_str(&text);
                }
            }
            Event::Code(code) => {
                if let Some(heading) = &mut open {
                    heading.spans.push((heading.text.len(), code.to_string()));
                    heading.text.push_str(&code);
                }
            }
            Event::End(TagEnd::Heading(level)) => {
                let heading = open.take().unwrap_or_default();
                match level {
                    HeadingLevel::H1 => in_section = false,
                    HeadingLevel::H2 => in_section = heading.text.trim() == SECTION,
                    HeadingLevel::H3 if in_section => packages.extend(heading.names()),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    packages
}
