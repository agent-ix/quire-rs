//! Described fields (FR-112): a record that describes a field of another record
//! links to what the field links to.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::{stated, Found, Linked, Run};
use crate::corpus::relation_edges::DescriptionLinks;
use crate::corpus::spec::artifact_key;
use crate::traceability::{DescribedField, RelationDirection};

impl Run<'_> {
    pub(super) fn check_description_is_live(&mut self, rule: &DescribedField) {
        let reached = rule.link.iter().flat_map(|step| &step.to);
        let mut problems = self.undeclared(rule.from.iter().chain(reached).chain(&rule.to));
        problems.extend(self.dead_field(&rule.from, &rule.field, "field"));
        self.report_problems("described_fields", &rule.name, problems);
    }

    /// The records of the compared archetypes among `targets`, or `None` when
    /// one of them isn't loaded: then nothing can be compared, and the link
    /// itself is reported elsewhere.
    fn compared(
        &self,
        rule: &DescribedField,
        targets: impl Iterator<Item = Option<usize>>,
    ) -> Option<BTreeSet<usize>> {
        let all: BTreeSet<usize> = targets.collect::<Option<_>>()?;
        let of_kind = all.into_iter().filter(|&slot| self.is_kind(slot, &rule.to));
        Some(of_kind.collect())
    }

    /// Hold each describing record to the field that it names.
    #[implements(
        "FR-112-AC-1",
        "FR-112-AC-2",
        "FR-112-AC-3",
        "FR-112-AC-4",
        "FR-112-AC-6"
    )]
    pub(super) fn described_field(&mut self, rule: &DescribedField) {
        let context = self.context;
        let Some(links) = context.description_links(&rule.name) else {
            return;
        };
        for slot in self.documents_of(&rule.from) {
            let doc = self.spec.doc(slot);
            let Some(field) = stated(doc, &rule.field).and_then(|value| value.as_str()) else {
                continue;
            };
            let field = field.trim();
            let own = links.own.matches(RelationDirection::Outgoing, slot);
            let Some(own) = self.compared(rule, own.iter().map(|found| found.counterpart)) else {
                continue;
            };
            if own.is_empty() {
                continue;
            }
            for holder in self.holders(rule, links, slot) {
                let stated = context
                    .links_of_field(holder, field)
                    .filter(|edge| rule.edges.contains(&edge.edge_type));
                let Some(there) = self.compared(rule, stated.map(|edge| edge.target_slot)) else {
                    continue;
                };
                if there.is_empty() || there == own {
                    continue;
                }
                let verbs = rule.edges.join("/");
                let name = self.named(holder, slot);
                let message = format!(
                    "'{}' {verbs} {}, and the field '{field}' of '{name}', which it describes, \
                     {verbs} {} — declared by '{}'",
                    artifact_key(doc),
                    self.names(&own, slot),
                    self.names(&there, slot),
                    rule.name
                );
                self.found.push(Found {
                    check: rule.check.clone(),
                    path: doc.path.clone(),
                    via: String::new(),
                    target: name,
                    line: None,
                    message,
                });
            }
        }
    }

    /// The records at the end of the `link` of `rule`.
    fn holders(
        &self,
        rule: &DescribedField,
        links: &DescriptionLinks,
        slot: usize,
    ) -> BTreeSet<usize> {
        let mut reached = BTreeSet::from([slot]);
        for (step, edges) in rule.link.iter().zip(&links.link) {
            let next = |from: usize| -> Linked { self.linked(step, edges, from) };
            reached = reached
                .into_iter()
                .flat_map(|from| next(from).slots)
                .collect();
        }
        reached
    }
}
