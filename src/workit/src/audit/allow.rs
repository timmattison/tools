//! The accepted findings, which `--allow` reads from a TOML file.
//!
//! ```toml
//! [[allow]]
//! repository = "owner/repo"
//! package = "a-package"
//! finding = "many-bins"
//! reason = "Two programs with different privileges."
//! ```
//!
//! An entry is for each count of its finding, and for each workspace of its
//! repository. An entry that matches no finding is a finding. The audit knows
//! that an entry is stale only when it read the full repository. For each other
//! entry it gives a note.

use std::fs;
use std::path::Path;

use serde::Deserialize;

use super::repository::Repository;
use super::{Finding, Rule};

/// The content of the file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    allow: Vec<RawEntry>,
}

/// One entry, before the check of its values.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    repository: String,
    package: String,
    finding: String,
    reason: String,
}

/// One accepted finding.
#[derive(PartialEq)]
pub struct Entry {
    /// The name of the repository, as the output gives it.
    repository: String,
    package: String,
    rule: Rule,
}

/// Reads the accepted findings of the file at `path`.
///
/// # Errors
///
/// Gives the fault and the next step when the file cannot be read, when it is
/// not TOML of the correct form, when an entry has an unknown finding or no
/// reason, and when two entries accept the same finding.
pub fn read(path: &Path) -> Result<Vec<Entry>, String> {
    let named = path.display();
    let text = fs::read_to_string(path).map_err(|error| {
        format!("cannot read {named}: {error}. Give --allow the path of a TOML file.")
    })?;
    let file: File = toml::from_str(&text).map_err(|error| {
        format!(
            "cannot use {named}. Each entry is a table [[allow]] with the keys repository, \
             package, finding and reason. The parser says:\n{error}"
        )
    })?;
    let mut entries = Vec::new();
    for raw in file.allow {
        let entry = check(raw).map_err(|fault| format!("cannot use {named}: {fault}"))?;
        if entries.contains(&entry) {
            return Err(format!(
                "cannot use {named}: it has two entries for `{}` of {} in {}. Remove one of them, \
                 and keep the other one.",
                entry.rule.id(),
                entry.package,
                entry.repository
            ));
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// Checks the values of one entry.
fn check(entry: RawEntry) -> Result<Entry, String> {
    let RawEntry {
        repository,
        package,
        finding,
        reason,
    } = entry;
    let Some(rule) = Rule::ACCEPTABLE
        .into_iter()
        .find(|rule| rule.id() == finding)
    else {
        let known: Vec<&str> = Rule::ACCEPTABLE.into_iter().map(Rule::id).collect();
        return Err(format!(
            "the entry of {package} in {repository} has the finding `{finding}`, which --allow \
             cannot accept. Use one of these: {}.",
            known.join(", ")
        ));
    };
    if reason.trim().is_empty() {
        return Err(format!(
            "the entry of {package} in {repository} has an empty reason. Write why the finding \
             is correct for this package."
        ));
    }
    Ok(Entry {
        repository,
        package,
        rule,
    })
}

/// Removes each accepted finding from `repositories`, and adds a finding for
/// each stale entry. Gives a note for each entry that the run cannot judge.
pub fn apply(entries: &[Entry], repositories: &mut [Repository]) -> Vec<String> {
    let mut notes = Vec::new();
    for entry in entries {
        let mut audited: Vec<&mut Repository> = repositories
            .iter_mut()
            .filter(|repository| repository.name == entry.repository)
            .collect();
        let mut is_used = false;
        for repository in &mut audited {
            let before = repository.findings.len();
            repository
                .findings
                .retain(|finding| finding.package != entry.package || finding.rule != entry.rule);
            let accepted = before - repository.findings.len();
            repository.accepted += accepted;
            is_used |= accepted > 0;
        }
        if is_used {
            continue;
        }

        let id = entry.rule.id();
        let is_judged = audited
            .iter()
            .all(|repository| repository.complete && repository.whole);
        match audited.first_mut() {
            Some(repository) if is_judged => repository.findings.push(Finding {
                manifest: None,
                package: entry.package.clone(),
                rule: Rule::StaleAllow,
                count: 1,
                detail: format!("the entry for `{id}` matches no finding"),
            }),
            _ => notes.push(format!(
                "the run did not audit all of {}, thus it did no check of the entry for `{id}` \
                 of {}. To do the check, audit the top directory of that repository.",
                entry.repository, entry.package
            )),
        }
    }
    notes
}
