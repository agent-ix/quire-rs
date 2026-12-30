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
use crate::corpus::declared_tables::{plain_tables, trim_marks, ScannedTable};
use crate::corpus::relation_edges::{OwnerFindings, RelationEdges};
use crate::corpus::spec::artifact_key;
use crate::corpus::walk::LoadedDocument;
use crate::parser::outside_rows::without_comments;
use crate::parser::walk::is_thematic_break;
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

/// The name that `text`, a cell or the text of a section, holds: its text
/// without comments, the code and emphasis marks around it and the link around
/// it. `None` when nothing is left. Text that is more than one link is one name
/// as it stands, so that a list of names is never read as its first.
#[implements("FR-110-AC-8", "FR-110-AC-9", "FR-111-AC-9")]
fn name_of(text: &str) -> Option<String> {
    let (text, _) = without_comments(text, false);
    let bare = trim_marks(&text);
    let name = trim_marks(link_text(bare).unwrap_or(bare));
    (!name.is_empty()).then(|| name.to_string())
}

/// The text of `cell` when all of it is one Markdown link.
fn link_text(cell: &str) -> Option<&str> {
    let (text, rest) = cell.strip_prefix('[')?.split_once(']')?;
    let is_whole = match rest.strip_prefix('[') {
        Some(label) => label
            .strip_suffix(']')
            .is_some_and(|label| !label.contains(['[', ']'])),
        None => is_destination(rest.strip_prefix('(')?.strip_suffix(')')?),
    };
    (is_whole && !text.contains('[')).then_some(text)
}

/// Whether `inside` is what the round brackets of one link hold: a target, and
/// a title or none.
fn is_destination(inside: &str) -> bool {
    let inside = inside.trim();
    let (target, title) = match inside.strip_prefix('<') {
        Some(rest) => match rest.split_once('>') {
            Some((_, title)) => ("", title),
            None => return false,
        },
        None => inside
            .split_once(char::is_whitespace)
            .unwrap_or((inside, "")),
    };
    let title = title.trim();
    let is_title = [('"', '"'), ('\'', '\''), ('(', ')')]
        .iter()
        .any(|&(open, close)| {
            title
                .strip_prefix(open)
                .and_then(|rest| rest.strip_suffix(close))
                .is_some_and(|inner| !inner.contains([open, close]))
        });
    is_balanced(target) && (title.is_empty() || is_title)
}

/// Whether every round bracket of a link target is closed inside it. One that
/// closes the link itself is not, and more than one link follows from there.
pub(super) fn is_balanced(target: &str) -> bool {
    let mut open = 0_usize;
    for c in target.chars() {
        match c {
            '(' => open += 1,
            ')' if open == 0 => return false,
            ')' => open -= 1,
            _ => {}
        }
    }
    open == 0
}

/// The lines of text of `section`, each with its index below the heading.
/// Comments and thematic breaks are no text.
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
        if !text.trim().is_empty() && !is_thematic_break(&text) {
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
            [(index, text)] => out.names.push((line_of(*index), text.to_string())),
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
            let known: BTreeSet<String> = rows
                .names
                .iter()
                .filter_map(|(_, cell)| name_of(cell))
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
                    let name = name_of(used)?;
                    (!known.contains(&name)).then(|| {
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
        "FR-111-AC-5",
        "FR-111-AC-10"
    )]
    pub(super) fn single_owner(&mut self, rule: &SingleOwner) {
        let context = self.context;
        let findings = context.owner_findings.get(&rule.name);
        for (&owner, found) in findings.into_iter().flatten() {
            if !self.spec.in_view(owner) {
                continue;
            }
            for (target, message) in found {
                self.found.push(Found {
                    check: rule.check.clone(),
                    path: self.spec.doc(owner).path.clone(),
                    via: String::new(),
                    target: target.clone(),
                    line: None,
                    message: format!("{message} — declared by '{}'", rule.name),
                });
            }
        }
    }

    /// Every finding of `rule` over the whole corpus, whatever the view: an
    /// owner in another member can share a value with one of this view.
    pub(super) fn owner_findings(
        &self,
        rule: &SingleOwner,
        edges: &RelationEdges,
    ) -> OwnerFindings {
        let spec = self.spec;
        let column = rule.lists.item_column.trim();
        let verbs = rule.link.edges.join("/");
        let mut out = OwnerFindings::new();
        let mut read: BTreeMap<usize, Stated> = BTreeMap::new();
        // Value -> owner -> the records of the owner that list it.
        let mut listed: BTreeMap<String, BTreeMap<usize, BTreeSet<usize>>> = BTreeMap::new();
        for owner in self.corpus_documents_of(&rule.from) {
            let linked = self.linked(&rule.link, edges, owner);
            let id = artifact_key(spec.doc(owner));
            let mut problems: Vec<(String, String)> = linked
                .dangling
                .into_iter()
                .map(|target| {
                    let message =
                        format!("'{id}' has a {verbs} link to '{target}', which is not loaded");
                    (target, message)
                })
                .collect();
            for &record in &linked.slots {
                let cells = read
                    .entry(record)
                    .or_insert_with(|| column_cells(spec.doc(record), &rule.lists.section, column));
                for value in cells.names.iter().filter_map(|(_, cell)| name_of(cell)) {
                    let owners = listed.entry(value).or_default();
                    owners.entry(owner).or_default().insert(record);
                }
                problems.extend(cells.unread.iter().map(|(_, unread)| {
                    let name = self.named(record, owner);
                    let message = format!("'{id}' links to '{name}', which {unread}");
                    (name, message)
                }));
            }
            if !problems.is_empty() {
                out.insert(owner, problems);
            }
        }

        for (value, owners) in listed {
            if owners.len() < 2 {
                continue;
            }
            let mut order: Vec<usize> = owners.keys().copied().collect();
            order.sort_by_cached_key(|&slot| {
                let doc = spec.doc(slot);
                let repo = spec.member_identity(spec.member_of(slot));
                (repo, artifact_key(doc), &doc.path)
            });
            let first = order[0];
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
            out.entry(first).or_default().push((value, message));
        }
        out
    }
}
