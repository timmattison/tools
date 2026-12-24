//! The report of one run, as tables for a person or as one JSON document.

use std::collections::BTreeSet;
use std::io::{self, Write};

use comfy_table::{presets, CellAlignment, Table};
use serde_json::{json, Value};

use super::repository::Repository;
use super::{Finding, Problem, EXIT_ERROR, EXIT_FINDING};

/// The version of the JSON document. A change that breaks a reader increases it.
const JSON_VERSION: u8 = 1;

/// Everything that one run found.
pub struct Report {
    pub repositories: Vec<Repository>,
    pub problems: Vec<Problem>,
    /// The entries of `--allow` that the run did not judge.
    pub notes: Vec<String>,
}

impl Report {
    /// The exit code of the program. A problem outranks a finding, because the
    /// report is then not complete.
    pub fn exit_code(&self) -> u8 {
        if !self.problems.is_empty() {
            EXIT_ERROR
        } else if self.findings().next().is_some() {
            EXIT_FINDING
        } else {
            0
        }
    }

    /// Each finding of each repository.
    fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.repositories
            .iter()
            .flat_map(|repository| &repository.findings)
    }

    /// Writes the tables to `out`, and then the messages to `err`. A reader that
    /// closed `out` still gets the messages.
    ///
    /// # Errors
    ///
    /// Gives the first fault of the two writes.
    pub fn write_text(&self, out: &mut impl Write, err: &mut impl Write) -> io::Result<()> {
        let tables = self.write_tables(out);
        let messages = self.write_messages(err);
        tables.and(messages)
    }

    /// Writes one table for each repository and the fix of each rule.
    fn write_tables(&self, out: &mut impl Write) -> io::Result<()> {
        for repository in &self.repositories {
            writeln!(out, "{} ({})", repository.name, repository.path.display())?;
            if !repository.findings.is_empty() {
                writeln!(out, "{}", table(&repository.findings).trim_fmt())?;
            }
            if repository.accepted > 0 {
                let accepted = counted(repository.accepted, "finding");
                writeln!(out, " accepted: {accepted}")?;
            }
            if !repository.complete {
                writeln!(out, " not complete: see the errors")?;
            } else if repository.findings.is_empty() {
                writeln!(out, " clean: {}", size(repository))?;
            }
            writeln!(out)?;
        }

        let rules: BTreeSet<_> = self.findings().map(|finding| finding.rule).collect();
        if !rules.is_empty() {
            writeln!(out, "Fixes:")?;
        }
        for rule in rules {
            writeln!(out, " {}: {}", rule.id(), rule.fix())?;
        }
        out.flush()
    }

    /// Writes each note and each problem.
    fn write_messages(&self, err: &mut impl Write) -> io::Result<()> {
        for note in &self.notes {
            writeln!(err, "note: {note}")?;
        }
        for problem in &self.problems {
            writeln!(err, "error: {}", problem.message)?;
        }
        Ok(())
    }

    /// Writes the report to `out` as one JSON document.
    pub fn write_json(&self, out: &mut impl Write) -> io::Result<()> {
        let messages: Vec<&str> = self
            .problems
            .iter()
            .map(|problem| problem.message.as_str())
            .collect();
        let document = json!({
            "version": JSON_VERSION,
            "repositories": self.repositories.iter().map(repository_json).collect::<Vec<_>>(),
            "notes": self.notes,
            "errors": messages,
        });
        serde_json::to_writer_pretty(&mut *out, &document)?;
        writeln!(out)?;
        out.flush()
    }
}

/// The table of the findings of one repository. It has no color and no lines.
fn table(findings: &[Finding]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(presets::NOTHING)
        .set_header(["PACKAGE", "FINDING", "COUNT", "DETAIL"]);
    if let Some(count) = table.column_mut(2) {
        count.set_cell_alignment(CellAlignment::Right);
    }
    for finding in findings {
        table.add_row([
            finding.package.as_str(),
            finding.rule.id(),
            &finding.count.to_string(),
            &finding.detail,
        ]);
    }
    table
}

/// How much of the repository the audit read.
fn size(repository: &Repository) -> String {
    let packages: usize = repository
        .workspaces
        .iter()
        .map(|workspace| workspace.packages.len())
        .sum();
    format!(
        "{}, {}",
        counted(repository.workspaces.len(), "workspace"),
        counted(packages, "package")
    )
}

/// The number and the noun, with an `s` for each number but one.
fn counted(number: usize, noun: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

/// The JSON object of one repository.
fn repository_json(repository: &Repository) -> Value {
    let findings: Vec<Value> = repository
        .findings
        .iter()
        .map(|finding| {
            json!({
                "manifest": finding.manifest,
                "package": finding.package,
                "finding": finding.rule.id(),
                "count": finding.count,
                "detail": finding.detail,
            })
        })
        .collect();
    let workspaces: Vec<String> = repository
        .workspaces
        .iter()
        .map(|workspace| repository.relative(&workspace.manifest()))
        .collect();
    json!({
        "repository": repository.name,
        "path": repository.path.to_string_lossy(),
        "workspaces": workspaces,
        "complete": repository.complete,
        "accepted": repository.accepted,
        "findings": findings,
    })
}
