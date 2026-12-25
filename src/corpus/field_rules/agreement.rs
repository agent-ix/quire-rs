//! Link agreement (FR-109): the records a record links to concern the record it
//! concerns itself.
//!
//! A selected document is either compared with every record it links to, or
//! reported: a subject that is missing or ambiguous, and a linked record that
//! names none, are findings and never a pass.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::row_order::{reference_of, unread_message};
use super::{Found, Linked, Run};
use crate::corpus::declared_tables::{plain_tables, trim_marks, ScannedTable};
use crate::corpus::relation_edges::AgreementLinks;
use crate::corpus::spec::artifact_key;
use crate::traceability::{Concerns, ItemTable, LinkAgreement};

impl Run<'_> {
    pub(super) fn check_agreement_is_live(&mut self, rule: &LinkAgreement) {
        let reached = match &rule.concerns {
            Concerns::Reaches(link) => link.to.as_slice(),
            Concerns::Lists(_) => &[],
        };
        let kinds = rule.from.iter().chain(&rule.subject.to);
        let mut problems = self.undeclared(kinds.chain(&rule.link.to).chain(reached));
        if let Some(selector) = &rule.selector {
            problems.extend(self.dead_selector(&rule.from, selector));
        }
        self.report_problems("link_agreement", &rule.name, problems);
    }

    #[implements(
        "FR-109-AC-1",
        "FR-109-AC-2",
        "FR-109-AC-3",
        "FR-109-AC-4",
        "FR-109-AC-7"
    )]
    pub(super) fn link_agreement(&mut self, rule: &LinkAgreement) {
        let context = self.context;
        let Some(links) = context.agreement_links(&rule.name) else {
            return;
        };
        // Many documents can link to one record; what it concerns is read once.
        let mut read: BTreeMap<usize, Linked> = BTreeMap::new();
        for slot in self.documents_of(&rule.from) {
            let doc = self.spec.doc(slot);
            if !Self::selects(rule.selector.as_ref(), doc) {
                continue;
            }
            let id = artifact_key(doc);
            for (target, message) in self.disagreements(rule, links, slot, &mut read) {
                self.found.push(Found {
                    check: rule.check.clone(),
                    path: doc.path.clone(),
                    via: String::new(),
                    target,
                    line: None,
                    message: format!("'{id}' {message} — declared by '{}'", rule.name),
                });
            }
        }
    }

    /// Every reason the document at `slot` does not agree, each with the
    /// record it is about.
    fn disagreements(
        &self,
        rule: &LinkAgreement,
        links: &AgreementLinks,
        slot: usize,
        read: &mut BTreeMap<usize, Linked>,
    ) -> Vec<(String, String)> {
        let kinds = rule.subject.to.join("/");
        let subjects = self.linked(&rule.subject, &links.subject, slot);
        let linked = self.linked(&rule.link, &links.link, slot);
        let mut out = Vec::new();
        for (link, found) in [(&rule.subject, &subjects), (&rule.link, &linked)] {
            let verbs = link.edges.join("/");
            if found.slots.is_empty() && found.dangling.is_empty() {
                let message = format!("has no {verbs} link to a {}", link.to.join("/"));
                out.push((String::new(), message));
            }
            for target in &found.dangling {
                let message = format!("has a {verbs} link to '{target}', which is not loaded");
                out.push((target.clone(), message));
            }
        }

        let mut candidates = subjects.slots.iter();
        let subject = match (candidates.next(), candidates.next()) {
            (Some(&only), None) => Some(only),
            (Some(_), Some(_)) => {
                out.push((
                    String::new(),
                    format!(
                        "links to more than one {kinds} ({}), so which one its linked records must \
                         concern is ambiguous",
                        self.names(&subjects.slots, slot)
                    ),
                ));
                None
            }
            (None, _) => None,
        };

        for &other in &linked.slots {
            let name = self.named(other, slot);
            let concerned = read
                .entry(other)
                .or_insert_with(|| self.concerned(rule, links, other));
            for target in &concerned.dangling {
                out.push((
                    name.clone(),
                    format!("links to '{name}', which names '{target}', which is not loaded"),
                ));
            }
            for unread in &concerned.unread {
                out.push((name.clone(), format!("links to '{name}', which {unread}")));
            }
            if concerned.slots.is_empty() {
                if concerned.dangling.is_empty() {
                    let message = format!("links to '{name}', which names no {kinds}");
                    out.push((name, message));
                }
            } else if let Some(subject) = subject.filter(|s| !concerned.slots.contains(s)) {
                let message = format!(
                    "is about '{}' but links to '{name}', which is about {}",
                    self.named(subject, slot),
                    self.names(&concerned.slots, slot)
                );
                out.push((name, message));
            }
        }
        out
    }

    /// The names of `slots`, quoted, in name order.
    fn names(&self, slots: &BTreeSet<usize>, relative_to: usize) -> String {
        slots
            .iter()
            .map(|&slot| format!("'{}'", self.named(slot, relative_to)))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The subjects the linked record at `slot` names.
    fn concerned(&self, rule: &LinkAgreement, links: &AgreementLinks, slot: usize) -> Linked {
        match (&rule.concerns, &links.reaches) {
            (Concerns::Reaches(link), Some(edges)) => self.linked(link, edges, slot),
            (Concerns::Lists(table), _) => self.listed_items(table, &rule.subject.to, slot),
            (Concerns::Reaches(_), None) => Linked::default(),
        }
    }

    /// The records of `kinds` that `table` of the document at `slot` lists,
    /// with the cells that name no loaded document kept apart.
    #[implements("FR-109-AC-5")]
    fn listed_items(&self, table: &ItemTable, kinds: &[String], slot: usize) -> Linked {
        let doc = self.spec.doc(slot);
        let column = table.item_column.trim();
        let mut out = Linked::default();
        let found = plain_tables(doc.body(), &doc.path, &table.section);
        out.unread.extend(found.unread.iter().map(unread_message));
        for (_, heading, scanned) in found.tables {
            let ScannedTable::Table { headers, rows, .. } = scanned else {
                continue;
            };
            let matching = headers.iter().filter(|h| h.eq_ignore_ascii_case(column));
            match matching.count() {
                0 => continue,
                1 => {}
                _ => {
                    out.unread.insert(format!(
                        "has a table under '{heading}' with more than one `{column}` column, \
                         which is not read"
                    ));
                    continue;
                }
            }
            for row in &rows {
                let cell = row.cell_raw(column).unwrap_or_default();
                if trim_marks(cell).is_empty() {
                    continue;
                }
                let reference = reference_of(cell);
                match reference.and_then(|reference| self.resolve_cell(slot, reference)) {
                    Some(item) if self.is_kind(item, kinds) => {
                        out.slots.insert(item);
                    }
                    Some(_) => {}
                    None => {
                        out.dangling.insert(reference.unwrap_or(cell).to_string());
                    }
                }
            }
        }
        out
    }
}
