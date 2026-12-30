//! Rules over the names a table lists: a name used in a document is a row of
//! its table (FR-110), and a listed value has one owner (FR-111).
//!
//! A name is compared as text, so it can be anything a cell holds; a cell that
//! names a record is the concern of FR-108 and FR-109.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::row_order::unread_message;
use super::{Found, Run};
use crate::ast::QuireSection;
use crate::corpus::declared_tables::{plain_tables, trim_marks, undecorated, ScannedTable};
use crate::corpus::spec::artifact_key;
use crate::corpus::walk::LoadedDocument;
use crate::parser::outside_rows::without_comments;
use crate::query::sections;
use crate::traceability::{RowNames, SectionNames, SingleOwner};

/// The names a declared place of a document holds.
#[derive(Default)]
pub(super) struct Stated {
    /// Each name as written, with its document line.
    pub(super) names: Vec<(usize, String)>,
    /// What the place holds that is not read, with its line.
    pub(super) unread: Vec<(usize, String)>,
}

/// The cells of `column` in every table under `section` that has it once.
pub(super) fn column_cells(doc: &LoadedDocument, section: &SectionNames, column: &str) -> Stated {
    let column = column.trim();
    let found = plain_tables(doc.body(), &doc.path, section);
    let mut out = Stated::default();
    out.unread.extend(
        found
            .unread
            .iter()
            .map(|row| (row.line, unread_message(row))),
    );
    for (_, heading, table) in found.tables {
        let ScannedTable::Table {
            headers,
            rows,
            line,
        } = table
        else {
            continue;
        };
        let matching = headers.iter().filter(|h| h.eq_ignore_ascii_case(column));
        match matching.count() {
            0 => {}
            1 => out.names.extend(rows.iter().filter_map(|row| {
                let cell = row.cell_raw(column)?;
                (!trim_marks(cell).is_empty()).then(|| (row.line, cell.to_string()))
            })),
            _ => out.unread.push((
                line,
                format!(
                    "has a table under '{heading}' with more than one `{column}` column, which is \
                     not read"
                ),
            )),
        }
    }
    out
}

/// The lines of text of `section`, comments left out, each with its index
/// below the heading.
fn text_lines(section: &QuireSection) -> Vec<(usize, Cow<'_, str>)> {
    let lines: Vec<&str> = section.content.split('\n').collect();
    let last_close = lines.iter().rposition(|line| line.contains("-->"));
    let mut in_comment = false;
    let mut out = Vec::new();
    for (index, line) in lines.into_iter().enumerate() {
        let mut text = line;
        if in_comment {
            let Some(close) = line.find("-->") else {
                continue;
            };
            text = &line[close + 3..];
        }
        let closed_later = last_close.is_some_and(|close| close > index);
        let (text, open) = without_comments(text, closed_later);
        in_comment = open;
        if !text.trim().is_empty() {
            out.push((index, text));
        }
    }
    out
}

/// The one name each section of `doc` that `names` selects states. A section
/// without text states none, and one with more than one line is not read.
fn section_names(doc: &LoadedDocument, names: &SectionNames) -> Stated {
    let offset = crate::validate_document::body_line_offset(&doc.body().raw);
    let mut out = Stated::default();
    for section in sections(doc.body(), None) {
        if !names.matches(&section.heading) {
            continue;
        }
        // The content begins on the line after the heading.
        let line_of = |index: usize| offset + section.start_line + 1 + index + 1;
        match text_lines(section).as_slice() {
            [] => {}
            [(_, text)] if trim_marks(text).is_empty() => {}
            [(index, text)] => {
                out.names.push((line_of(*index), text.trim().to_string()));
            }
            [(index, _), ..] => out.unread.push((
                line_of(*index),
                format!(
                    "has a section '{}' with more than one line of text, so no name is read from \
                     it",
                    section.heading.trim()
                ),
            )),
        }
    }
    out
}

impl Run<'_> {
    /// Hold every name a `from` document uses to the rows of its table.
    #[implements(
        "FR-110-AC-1",
        "FR-110-AC-2",
        "FR-110-AC-3",
        "FR-110-AC-4",
        "FR-110-AC-5"
    )]
    pub(super) fn row_names(&mut self, rule: &RowNames) {
        let column = rule.rows.item_column.trim();
        let table = rule.rows.section.names().join("' or '");
        for slot in self.documents_of(&rule.from) {
            let doc = self.spec.doc(slot);
            let rows = column_cells(doc, &rule.rows.section, column);
            let known: BTreeSet<&str> = rows
                .names
                .iter()
                .map(|(_, cell)| undecorated(cell))
                .collect();
            let mut problems = rows.unread;
            for place in &rule.named_in {
                let used = match &place.item_column {
                    Some(column) => column_cells(doc, &place.section, column),
                    None => section_names(doc, &place.section),
                };
                problems.extend(used.unread);
                let role = place
                    .item_column
                    .as_deref()
                    .or_else(|| place.section.names().first().map(String::as_str))
                    .unwrap_or_default()
                    .trim();
                problems.extend(used.names.iter().filter_map(|(line, used)| {
                    let name = undecorated(used);
                    (!known.contains(name)).then(|| {
                        let message = format!(
                            "names '{name}' as {role}, which is no {column} of a '{table}' table"
                        );
                        (*line, message)
                    })
                }));
            }
            let id = artifact_key(doc);
            for (line, message) in problems {
                self.found.push(Found {
                    check: rule.check.clone(),
                    path: doc.path.clone(),
                    via: String::new(),
                    target: String::new(),
                    line: Some(line),
                    message: format!("'{id}' {message} — declared by '{}'", rule.name),
                });
            }
        }
    }

    /// Report each value that the linked records of several `from` documents
    /// list, once, at the first of those documents.
    #[implements(
        "FR-111-AC-1",
        "FR-111-AC-2",
        "FR-111-AC-3",
        "FR-111-AC-4",
        "FR-111-AC-5"
    )]
    pub(super) fn single_owner(&mut self, rule: &SingleOwner) {
        let context = self.context;
        let Some(edges) = context.owner_link(&rule.name) else {
            return;
        };
        let spec = self.spec;
        let column = rule.lists.item_column.trim();
        let mut read: BTreeMap<usize, Stated> = BTreeMap::new();
        // Value -> owner -> the records of the owner that list it.
        let mut listed: BTreeMap<String, BTreeMap<usize, BTreeSet<usize>>> = BTreeMap::new();
        // Another member's owner can share a value with one of this view, so
        // every owner is read; each finding is reported by one view only.
        for owner in self.corpus_documents_of(&rule.from) {
            let linked = self.linked(&rule.link, edges, owner);
            let mut problems: Vec<(String, String)> = linked
                .dangling
                .into_iter()
                .map(|target| {
                    let verbs = rule.link.edges.join("/");
                    let message = format!("has a {verbs} link to '{target}', which is not loaded");
                    (target, message)
                })
                .collect();
            for &record in &linked.slots {
                let cells = read
                    .entry(record)
                    .or_insert_with(|| column_cells(spec.doc(record), &rule.lists.section, column));
                for (_, cell) in &cells.names {
                    listed
                        .entry(undecorated(cell).to_string())
                        .or_default()
                        .entry(owner)
                        .or_default()
                        .insert(record);
                }
                let name = self.named(record, owner);
                problems.extend(cells.unread.iter().map(|(_, unread)| {
                    (name.clone(), format!("links to '{name}', which {unread}"))
                }));
            }
            if !spec.in_view(owner) {
                continue;
            }
            let id = artifact_key(spec.doc(owner));
            for (target, message) in problems {
                self.owner_finding(rule, owner, target, format!("'{id}' {message}"));
            }
        }

        for (value, owners) in listed {
            if owners.len() < 2 {
                continue;
            }
            let mut order: Vec<usize> = owners.keys().copied().collect();
            order.sort_by_key(|&slot| {
                let doc = spec.doc(slot);
                let repo = spec.member_identity(spec.member_of(slot));
                (repo, artifact_key(doc), &doc.path)
            });
            let first = order[0];
            if !spec.in_view(first) {
                continue;
            }
            let named: Vec<String> = order
                .iter()
                .map(|owner| {
                    format!(
                        "'{}' (in {})",
                        self.named(*owner, first),
                        self.names(&owners[owner], first)
                    )
                })
                .collect();
            let message = format!(
                "{column} '{value}' is listed under more than one {}: {}",
                rule.from.join("/"),
                named.join(", ")
            );
            self.owner_finding(rule, first, value, message);
        }
    }

    fn owner_finding(&mut self, rule: &SingleOwner, owner: usize, target: String, message: String) {
        self.found.push(Found {
            check: rule.check.clone(),
            path: self.spec.doc(owner).path.clone(),
            via: String::new(),
            target,
            line: None,
            message: format!("{message} — declared by '{}'", rule.name),
        });
    }
}
