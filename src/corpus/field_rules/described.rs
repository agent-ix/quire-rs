//! Described fields (FR-112): a record that describes a field of another record
//! links to what the field links to.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::{stated, Found, Run};
use crate::corpus::relation_edges::DescriptionLinks;
use crate::corpus::spec::artifact_key;
use crate::traceability::{DescribedField, RelationDirection};

/// The records that hold a field, by the name of the field, for each record
/// where the last step of a `link` starts. Many records can describe the fields
/// of one, so what it reaches is read once.
type Holders<'a> = BTreeMap<usize, BTreeMap<&'a str, BTreeSet<usize>>>;

impl<'r> Run<'r> {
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
        let mut known = Holders::new();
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
            for holder in self.holders(rule, links, &mut known, slot, field) {
                let of_holder = context.field_links(holder);
                let stated = of_holder.and_then(|fields| fields.get(field));
                let targets = stated
                    .into_iter()
                    .flatten()
                    .filter(|(verb, _)| rule.edges.contains(verb));
                let Some(there) = self.compared(rule, targets.map(|(_, target)| *target)) else {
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

    /// The records at the end of the `link` of `rule` whose table links the
    /// field `field` to something.
    fn holders(
        &self,
        rule: &DescribedField,
        links: &DescriptionLinks,
        known: &mut Holders<'r>,
        slot: usize,
        field: &str,
    ) -> BTreeSet<usize> {
        let context = self.context;
        let mut steps: Vec<_> = rule.link.iter().zip(&links.link).collect();
        let Some((last, last_edges)) = steps.pop() else {
            return BTreeSet::new();
        };
        let mut starts = BTreeSet::from([slot]);
        for (step, edges) in steps {
            starts = starts
                .into_iter()
                .flat_map(|from| self.linked(step, edges, from).slots)
                .collect();
        }
        let mut holders = BTreeSet::new();
        for start in starts {
            let by_field = known.entry(start).or_insert_with(|| {
                let mut by_field: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
                for holder in self.linked(last, last_edges, start).slots {
                    for name in context.field_links(holder).into_iter().flatten() {
                        by_field.entry(name.0).or_default().insert(holder);
                    }
                }
                by_field
            });
            holders.extend(by_field.get(field).into_iter().flatten());
        }
        holders
    }
}
