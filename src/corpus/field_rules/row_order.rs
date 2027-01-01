//! Row order (FR-108): the order a table states, held to the links between the
//! records it lists.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ix_trace_rs::implements;

use super::names::is_balanced;
use super::{Found, Linked, Run};
use crate::corpus::declared_tables::{
    plain_tables, trim_marks, undecorated, ScannedRow, ScannedTable, UnreadRow,
};
use crate::corpus::relation_edges::RelationEdges;
use crate::corpus::resolve::{is_single_reference, normalize_lexical};
use crate::corpus::spec::artifact_key;
use crate::corpus::walk::LoadedDocument;
use crate::parser::outside_rows::OUTSIDE_TABLE;
use crate::traceability::RowOrder;

/// One record a table lists.
struct Listed {
    /// The order its row states; `None` when unreadable, which is reported at
    /// the row.
    order: Option<u64>,
    line: usize,
}

/// The one reference an item cell holds, without code and emphasis marks: an id
/// or an `ix://` address, or a Markdown link to one of these or to a relative
/// `.md` path. `None` for anything else, two references included.
pub(super) fn reference_of(cell: &str) -> Option<&str> {
    let bare = trim_marks(cell);
    let Some((text, target)) = link_of(bare) else {
        return (is_single_reference(bare) && !bare.ends_with(".md")).then_some(bare);
    };
    if target.starts_with('#') {
        // A place in this document: the text names the record.
        let text = trim_marks(text);
        return is_single_reference(text).then_some(text);
    }
    let path = target.split_once('#').map_or(target, |(path, _)| path);
    let relative =
        !path.contains("://") && path.ends_with(".md") && !path.contains(['(', ')', '[', ']']);
    (relative || is_single_reference(path) || is_single_reference(target)).then_some(target)
}

/// The text and target of a cell that is one Markdown link and nothing else.
fn link_of(cell: &str) -> Option<(&str, &str)> {
    let (text, inside) = cell
        .strip_prefix('[')?
        .strip_suffix(')')?
        .split_once("](")?;
    if text.contains(['[', ']']) {
        return None;
    }
    let inside = inside.trim();
    let (target, title) = inside
        .split_once(char::is_whitespace)
        .unwrap_or((inside, ""));
    let title = title.trim();
    let quoted = ['"', '\''].iter().any(|&quote| {
        title
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
            .is_some_and(|inner| !inner.contains(quote))
    });
    (is_balanced(target) && (title.is_empty() || quoted)).then_some((text, target))
}

/// What a finding says of a line a table reader does not read.
pub(super) fn unread_message(unread: &UnreadRow) -> String {
    let text = &unread.text;
    if unread.overfull {
        format!("has a row with more cells than its header, which are not read: '{text}'")
    } else {
        format!("has a line {OUTSIDE_TABLE}: '{text}'")
    }
}

/// An order cell: digits only, so a sign, a point and a word are unreadable.
fn order_of(cell: &str) -> Option<u64> {
    let bare = undecorated(cell);
    (!bare.is_empty() && bare.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| bare.parse().ok())
        .flatten()
}

/// The links between listed records, each record's read once.
struct Links<'a, 'r> {
    run: &'a Run<'r>,
    rule: &'a RowOrder,
    edges: &'a RelationEdges,
    read: BTreeMap<usize, Linked>,
}

impl Links<'_, '_> {
    fn of(&mut self, slot: usize) -> &Linked {
        let (run, rule, edges) = (self.run, self.rule, self.edges);
        self.read
            .entry(slot)
            .or_insert_with(|| run.linked(&rule.after, edges, slot))
    }

    /// Every record reached from `starts`, with the record it was first reached
    /// from. A start is included only when something reaches it.
    fn reached(&mut self, starts: impl IntoIterator<Item = usize>) -> BTreeMap<usize, usize> {
        let mut reached = BTreeMap::new();
        let mut queue: VecDeque<usize> = starts.into_iter().collect();
        let mut visited: BTreeSet<usize> = queue.iter().copied().collect();
        while let Some(slot) = queue.pop_front() {
            for &next in &self.of(slot).slots {
                reached.entry(next).or_insert(slot);
                if visited.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        reached
    }
}

impl Run<'_> {
    #[implements(
        "FR-108-AC-1",
        "FR-108-AC-2",
        "FR-108-AC-3",
        "FR-108-AC-4",
        "FR-108-AC-5",
        "FR-108-AC-7"
    )]
    pub(super) fn row_order(&mut self, rule: &RowOrder) {
        let Some(edges) = self.context.order_link(&rule.name) else {
            return;
        };
        for slot in self.documents_of(&rule.from) {
            let doc = self.spec.doc(slot);
            let mut problems: Vec<(Option<usize>, String, String)> = Vec::new();
            let rows = self.order_rows(rule, doc, &mut problems);
            let listed = self.listed(rule, slot, &rows, &mut problems);
            let mut links = Links {
                run: self,
                rule,
                edges,
                read: BTreeMap::new(),
            };
            links.compare(slot, &listed, &mut problems);
            let id = artifact_key(doc);
            for (line, target, message) in problems {
                self.found.push(Found {
                    check: rule.check.clone(),
                    path: doc.path.clone(),
                    via: String::new(),
                    target,
                    line,
                    message: format!("'{id}' {message} — declared by '{}'", rule.name),
                });
            }
        }
    }

    /// The rows of every table under the declared section that has both
    /// columns. A document without the section states no order.
    fn order_rows(
        &self,
        rule: &RowOrder,
        doc: &LoadedDocument,
        problems: &mut Vec<(Option<usize>, String, String)>,
    ) -> Vec<ScannedRow> {
        let found = plain_tables(doc.body(), &doc.path, &rule.section);
        let (tables, unread) = (found.tables, found.unread);
        let Some((_, heading, _)) = tables.first() else {
            return Vec::new();
        };
        let heading = heading.clone();
        let (order, item) = (rule.order_column.trim(), rule.item_column.trim());
        let mut rows = Vec::new();
        let mut read = false;
        for (_, _, table) in tables {
            let ScannedTable::Table {
                headers,
                rows: found,
                line,
            } = table
            else {
                continue;
            };
            let count = |column: &str| {
                headers
                    .iter()
                    .filter(|header| header.eq_ignore_ascii_case(column))
                    .count()
            };
            match (count(order), count(item)) {
                (1, 1) => {
                    read = true;
                    rows.extend(found);
                }
                (0, 0) => {}
                _ => problems.push((
                    Some(line),
                    String::new(),
                    format!(
                        "has a table under '{heading}' without exactly one `{order}` and one \
                         `{item}` column, so its order is not read"
                    ),
                )),
            }
        }
        if !read && problems.is_empty() {
            problems.push((
                None,
                String::new(),
                format!("has a section '{heading}' with no `{order}` and `{item}` table"),
            ));
        } else if read && rows.is_empty() {
            problems.push((
                None,
                String::new(),
                format!("has a section '{heading}' whose table lists nothing"),
            ));
        }
        problems.extend(
            unread
                .iter()
                .map(|line| (Some(line.line), String::new(), unread_message(line))),
        );
        rows
    }

    /// The records the rows list, by slot; each row that names none, or states
    /// no order, is a problem.
    fn listed(
        &self,
        rule: &RowOrder,
        from: usize,
        rows: &[ScannedRow],
        problems: &mut Vec<(Option<usize>, String, String)>,
    ) -> BTreeMap<usize, Listed> {
        let (order_column, item_column) = (rule.order_column.trim(), rule.item_column.trim());
        let mut listed: BTreeMap<usize, Listed> = BTreeMap::new();
        for row in rows {
            let line = Some(row.line);
            let cell = row.cell_raw(item_column).unwrap_or_default();
            let stated = row.cell_raw(order_column).unwrap_or_default();
            let order = order_of(stated);
            if order.is_none() {
                problems.push((
                    line,
                    cell.to_string(),
                    format!(
                        "gives '{cell}' the {order_column} '{stated}', which is not a whole number"
                    ),
                ));
            }
            if trim_marks(cell).is_empty() {
                problems.push((
                    line,
                    String::new(),
                    format!("has a row that names no {item_column}"),
                ));
                continue;
            }
            let reference = reference_of(cell);
            let Some(slot) = reference.and_then(|reference| self.resolve_cell(from, reference))
            else {
                let named = reference.unwrap_or(cell);
                problems.push((
                    line,
                    named.to_string(),
                    format!("lists '{named}', which names no loaded document"),
                ));
                continue;
            };
            let id = self.named(slot, from);
            if !self.is_kind(slot, &rule.after.to) {
                problems.push((
                    line,
                    id.clone(),
                    format!("lists '{id}', which is not a {}", rule.after.to.join("/")),
                ));
                continue;
            }
            if let Some(first) = listed.get(&slot) {
                problems.push((
                    line,
                    id.clone(),
                    format!("lists '{id}' more than once (first at line {})", first.line),
                ));
                continue;
            }
            listed.insert(
                slot,
                Listed {
                    order,
                    line: row.line,
                },
            );
        }
        listed
    }

    /// The document a cell of the document at `from` names, looked up as an
    /// authored edge target is (FR-026, FR-085).
    #[implements("FR-108-AC-6")]
    pub(super) fn resolve_cell(&self, from: usize, reference: &str) -> Option<usize> {
        let spec = self.spec;
        let source_member = spec.member_of(from);
        let target = reference.split('#').next().unwrap_or(reference);
        if target.ends_with(".md") && !target.contains("://") {
            let base = spec.doc(from).path.parent()?;
            let path = normalize_lexical(&base.join(target));
            return spec
                .member_slots(source_member)
                .find(|&slot| normalize_lexical(&spec.doc(slot).path) == path);
        }
        spec.reference_slot(source_member, target)
    }
}

impl Links<'_, '_> {
    /// Hold the stated order of `listed` to the links between its records.
    #[implements("FR-108-AC-9")]
    fn compare(
        &mut self,
        from: usize,
        listed: &BTreeMap<usize, Listed>,
        problems: &mut Vec<(Option<usize>, String, String)>,
    ) {
        let run = self.run;
        let name = |slot: usize| run.named(slot, from);
        for (&slot, row) in listed {
            for earlier in self.of(slot).slots.clone() {
                let Some(other) = listed.get(&earlier) else {
                    continue;
                };
                let placed = row.order.zip(other.order);
                if placed.is_some_and(|(own, needed)| own > needed) {
                    continue;
                }
                // Some edge of every cycle among listed records gets here, so
                // the search runs only where the order already fails.
                if earlier == slot || self.reached([earlier]).contains_key(&slot) {
                    problems.push((
                        Some(row.line),
                        name(earlier),
                        format!(
                            "lists '{}' and '{}', which depend on each other, so no order \
                             satisfies both",
                            name(slot),
                            name(earlier)
                        ),
                    ));
                    continue;
                }
                if let Some((own, needed)) = placed {
                    problems.push((
                        Some(row.line),
                        name(earlier),
                        format!(
                            "places '{}' at {own}, not after '{}' at {needed}, which it depends on",
                            name(slot),
                            name(earlier)
                        ),
                    ));
                }
            }
        }

        let reached = self.reached(listed.keys().copied());
        for (&slot, &via) in &reached {
            if !listed.contains_key(&slot) {
                problems.push((
                    listed.get(&via).map(|row| row.line),
                    name(slot),
                    format!("omits '{}', which '{}' depends on", name(slot), name(via)),
                ));
            }
        }
        let every: BTreeSet<usize> = listed.keys().chain(reached.keys()).copied().collect();
        for slot in every {
            let row = listed.get(&slot);
            let verb = if row.is_some() { "lists" } else { "needs" };
            for target in &self.of(slot).dangling {
                problems.push((
                    row.map(|row| row.line),
                    target.clone(),
                    format!(
                        "{verb} '{}', which depends on '{target}', which is not loaded",
                        name(slot)
                    ),
                ));
            }
        }
    }
}
