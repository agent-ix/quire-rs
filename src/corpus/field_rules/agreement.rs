//! Link agreement (FR-109): the records a record links to concern the record it
//! concerns itself, or must not.
//!
//! Under `same` a selected document is either compared with every record it
//! links to, or reported: a subject that is missing or ambiguous, and a linked
//! record that names none, are findings and never a pass. Under `different`
//! only a shared subject, and what cannot be read, is a finding.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::names::column_cells;
use super::row_order::reference_of;
use super::{Found, Linked, Run};
use crate::corpus::relation_edges::{AgreementLinks, RelationEdges};
use crate::corpus::spec::artifact_key;
use crate::traceability::{AgreementRule, Concerns, ItemTable, LinkAgreement, RecordLink};

/// Where the steps of a link lead.
#[derive(Default)]
struct Followed {
    /// The records at the end, each with the records it was reached through;
    /// none for a link of one step.
    slots: BTreeMap<usize, BTreeSet<usize>>,
    /// The dangling edges on the way: the record each starts at when it is not
    /// the first, its verbs and its target as authored.
    dangling: BTreeSet<(Option<usize>, String, String)>,
}

/// What the records behind a link state. Many documents can link to one record,
/// so each is read once for a rule.
#[derive(Default)]
struct Read {
    /// What a later step of `link` reaches from a record, by step and record.
    steps: BTreeMap<(usize, usize), Linked>,
    /// The subjects a linked record names.
    concerned: BTreeMap<usize, Linked>,
}

impl Run<'_> {
    pub(super) fn check_agreement_is_live(&mut self, rule: &LinkAgreement) {
        let reached = match &rule.concerns {
            Concerns::Reaches(link) => link.to.as_slice(),
            Concerns::Lists(_) => &[],
        };
        let kinds = rule.from.iter().chain(&rule.subject.to);
        let steps = rule.link.iter().flat_map(|step| &step.to);
        let mut problems = self.undeclared(kinds.chain(steps).chain(reached));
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
        "FR-109-AC-7",
        "FR-109-AC-8",
        "FR-109-AC-9",
        "FR-109-AC-10",
        "FR-109-AC-12"
    )]
    pub(super) fn link_agreement(&mut self, rule: &LinkAgreement) {
        let context = self.context;
        let Some(links) = context.agreement_links(&rule.name) else {
            return;
        };
        let mut read = Read::default();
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

    /// Every reason the document at `slot` breaks `rule`, each with the record
    /// it is about.
    fn disagreements(
        &self,
        rule: &LinkAgreement,
        links: &AgreementLinks,
        slot: usize,
        read: &mut Read,
    ) -> Vec<(String, String)> {
        let kinds = rule.subject.to.join("/");
        let subject_step = std::slice::from_ref(&rule.subject);
        let subject_edges = std::slice::from_ref(&links.subject);
        let subjects = self.follow(subject_step, subject_edges, slot, &mut read.steps);
        let linked = self.follow(&rule.link, &links.link, slot, &mut read.steps);
        let mut out = Vec::new();
        for (steps, found) in [(subject_step, &subjects), (&rule.link, &linked)] {
            // Under `different` only what is stated can break the rule.
            if rule.rule == AgreementRule::Same
                && found.slots.is_empty()
                && found.dangling.is_empty()
            {
                let verbs: Vec<String> = steps.iter().map(|step| step.edges.join("/")).collect();
                let to = steps
                    .last()
                    .map(|step| step.to.join("/"))
                    .unwrap_or_default();
                let message = format!("has no {} link to a {to}", verbs.join(", then "));
                out.push((String::new(), message));
            }
            for (via, verbs, target) in &found.dangling {
                let link = format!("has a {verbs} link to '{target}', which is not loaded");
                let message = match via {
                    Some(via) => format!("links to '{}', which {link}", self.named(*via, slot)),
                    None => link,
                };
                out.push((target.clone(), message));
            }
        }

        let own: BTreeSet<usize> = subjects.slots.keys().copied().collect();
        if rule.rule == AgreementRule::Same && own.len() > 1 {
            out.push((
                String::new(),
                format!(
                    "links to more than one {kinds} ({}), so which one its linked records must \
                     concern is ambiguous",
                    self.names(&own, slot)
                ),
            ));
        }

        for (&other, vias) in &linked.slots {
            // Two steps can lead back to the record itself, which always names
            // what it names.
            if rule.rule == AgreementRule::Different && other == slot {
                continue;
            }
            // Written for a finding only: most linked records have none.
            let name = || self.named(other, slot);
            let through = || {
                if vias.is_empty() {
                    String::new()
                } else {
                    format!(" through {}", self.names(vias, slot))
                }
            };
            let concerned = read
                .concerned
                .entry(other)
                .or_insert_with(|| self.concerned(rule, links, other));
            for target in &concerned.dangling {
                let (name, through) = (name(), through());
                let message = format!(
                    "links to '{name}'{through}, which names '{target}', which is not loaded"
                );
                out.push((name, message));
            }
            for unread in &concerned.unread {
                let (name, through) = (name(), through());
                let message = format!("links to '{name}'{through}, which {unread}");
                out.push((name, message));
            }
            match rule.rule {
                AgreementRule::Same if concerned.slots.is_empty() => {
                    if concerned.dangling.is_empty() {
                        let (name, through) = (name(), through());
                        let message = format!("links to '{name}'{through}, which names no {kinds}");
                        out.push((name, message));
                    }
                }
                AgreementRule::Same => {
                    let Some(subject) = own.first().filter(|_| own.len() == 1) else {
                        continue;
                    };
                    if !concerned.slots.contains(subject) {
                        let (name, through) = (name(), through());
                        let message = format!(
                            "is about '{}' but links to '{name}'{through}, which is about {}",
                            self.named(*subject, slot),
                            self.names(&concerned.slots, slot)
                        );
                        out.push((name, message));
                    }
                }
                AgreementRule::Different => {
                    let shared: BTreeSet<usize> =
                        own.intersection(&concerned.slots).copied().collect();
                    if !shared.is_empty() {
                        let (name, through) = (name(), through());
                        let message = format!(
                            "names {}, and so does '{name}', which it links to{through}",
                            self.names(&shared, slot)
                        );
                        out.push((name, message));
                    }
                }
            }
        }
        out
    }

    /// Follow `steps`, whose edges are `edges`, from the document at `slot`.
    /// `read` keeps what the later steps reach, for the next document that
    /// comes through the same record.
    fn follow(
        &self,
        steps: &[RecordLink],
        edges: &[RelationEdges],
        slot: usize,
        read: &mut BTreeMap<(usize, usize), Linked>,
    ) -> Followed {
        let mut out = Followed::default();
        let mut starts = BTreeMap::from([(slot, None)]);
        for (index, (step, edges)) in steps.iter().zip(edges).enumerate() {
            out.slots.clear();
            for (start, via) in std::mem::take(&mut starts) {
                let own;
                let found = if index == 0 {
                    own = self.linked(step, edges, start);
                    &own
                } else {
                    read.entry((index, start))
                        .or_insert_with(|| self.linked(step, edges, start))
                };
                for &target in &found.slots {
                    out.slots.entry(target).or_default().extend(via);
                }
                out.dangling.extend(
                    found
                        .dangling
                        .iter()
                        .map(|target| (via, step.edges.join("/"), target.clone())),
                );
            }
            starts = out.slots.keys().map(|&slot| (slot, Some(slot))).collect();
        }
        out
    }

    /// The names of `slots`, quoted, in name order.
    pub(super) fn names(&self, slots: &BTreeSet<usize>, relative_to: usize) -> String {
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
        let found = column_cells(self.spec.doc(slot), &table.section, &table.item_column);
        let mut out = Linked::default();
        out.unread
            .extend(found.unread.into_iter().map(|(_, unread)| unread));
        for (_, cell) in &found.names {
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
        out
    }
}
