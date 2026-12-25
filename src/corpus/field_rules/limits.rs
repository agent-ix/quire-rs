//! Field limits (FR-107): a stated amount or time held to a limit on the same
//! or a linked record.
//!
//! A selected document is either compared with every record it links to, or
//! reported: a value nobody stated, or one the engine cannot read, is a
//! finding and never a pass.

use ix_trace_rs::implements;
use serde_json::Value;

use super::{stated, written, Found, Linked, Run};
use crate::corpus::spec::artifact_key;
use crate::corpus::walk::LoadedDocument;
use crate::traceability::{parse_instant, AddedAmount, FieldLimit, FieldPath, Instant, Limit};

/// The value at `path`, or why a comparison cannot read one.
fn value_at<'a>(doc: &'a LoadedDocument, path: &FieldPath) -> Result<&'a Value, String> {
    let unstated = || format!("states no `{path}`");
    let top = stated(doc, path.key()).ok_or_else(unstated)?;
    let Some(member) = path.member() else {
        return Ok(top);
    };
    let map = top.as_object().ok_or_else(|| {
        format!(
            "states {} '{}', which is not a mapping holding `{path}`",
            path.key(),
            written(top)
        )
    })?;
    match map.get(member) {
        None | Some(Value::Null) => Err(unstated()),
        Some(Value::String(text)) if text.trim().is_empty() => Err(unstated()),
        Some(value) => Ok(value),
    }
}

/// The amount at `path`: a whole number, zero or more.
fn amount_at(doc: &LoadedDocument, path: &FieldPath) -> Result<u64, String> {
    let value = value_at(doc, path)?;
    value.as_u64().ok_or_else(|| {
        // JSON form, so a quoted number shows its quotes.
        format!("states `{path}` as {value}, which is not a whole number, zero or more")
    })
}

/// A time a record states, as written and as an instant.
struct Stated {
    text: String,
    at: Instant,
}

/// The time at `path`: a date, or a date-time with an offset.
fn time_at(doc: &LoadedDocument, path: &FieldPath) -> Result<Stated, String> {
    let value = value_at(doc, path)?;
    value
        .as_str()
        .and_then(|text| {
            Some(Stated {
                text: text.to_string(),
                at: parse_instant(text)?,
            })
        })
        .ok_or_else(|| {
            format!("states `{path}` as {value}, which is not a date or a date-time with an offset")
        })
}

/// What the checked document states, read once for all its limits.
enum Subject<'r> {
    Amount {
        value: u64,
        limit: &'r FieldPath,
    },
    Time {
        value: Stated,
        base_field: &'r FieldPath,
        base: Stated,
        plus: Option<&'r AddedAmount>,
    },
}

/// The document's own side of the comparison, or every reason it has none.
fn subject<'r>(doc: &LoadedDocument, rule: &'r FieldLimit) -> Result<Subject<'r>, Vec<String>> {
    match &rule.at_most {
        Limit::Amount(limit) => amount_at(doc, &rule.field)
            .map(|value| Subject::Amount { value, limit })
            .map_err(|why| vec![why]),
        Limit::Time { base, plus } => match (time_at(doc, &rule.field), time_at(doc, base)) {
            (Ok(value), Ok(stated_base)) => Ok(Subject::Time {
                value,
                base_field: base,
                base: stated_base,
                plus: plus.as_ref(),
            }),
            (value, base) => Err([value.err(), base.err()].into_iter().flatten().collect()),
        },
    }
}

impl Subject<'_> {
    /// How the document exceeds the limit `limiting` states, `None` when it is
    /// within it, or why `limiting` states none.
    fn excess(
        &self,
        field: &FieldPath,
        limiting: &LoadedDocument,
    ) -> Result<Option<String>, String> {
        match self {
            Self::Amount { value, limit } => {
                let most = amount_at(limiting, limit)?;
                Ok((*value > most).then(|| format!("{field} {value}, above {limit} {most}")))
            }
            Self::Time {
                value,
                base_field,
                base,
                plus: None,
            } => Ok((value.at > base.at).then(|| {
                format!(
                    "{field} {}, later than {base_field} {}",
                    value.text, base.text
                )
            })),
            Self::Time {
                value,
                base_field,
                base,
                plus: Some(added),
            } => {
                let count = amount_at(limiting, &added.field)?;
                let latest = count
                    .checked_mul(added.unit.seconds())
                    .and_then(|seconds| base.at.later_by(seconds))
                    .ok_or_else(|| {
                        format!(
                            "states {} {count}, which is too many {} to add to a time",
                            added.field, added.unit
                        )
                    })?;
                Ok((value.at > latest).then(|| {
                    format!(
                        "{field} {}, later than {latest}, which is {base_field} {} plus {} \
                         {count} {}",
                        value.text, base.text, added.field, added.unit
                    )
                }))
            }
        }
    }
}

impl Run<'_> {
    pub(super) fn check_limit_is_live(&mut self, rule: &FieldLimit) {
        let limiting = rule.link.as_ref().map_or(&rule.from, |link| &link.to);
        let mut problems = self.undeclared(rule.from.iter().chain(limiting));
        problems.extend(self.dead_field(&rule.from, rule.field.key(), "field"));
        let (own, theirs) = match &rule.at_most {
            Limit::Amount(field) => (None, Some(field)),
            Limit::Time { base, plus } => (Some(base), plus.as_ref().map(|added| &added.field)),
        };
        if let Some(field) = own {
            problems.extend(self.dead_field(&rule.from, field.key(), "at_most field"));
        }
        if let Some(field) = theirs {
            problems.extend(self.dead_field(limiting, field.key(), "at_most field"));
        }
        if let Some(selector) = &rule.selector {
            problems.extend(self.dead_selector(&rule.from, selector));
        }
        self.report_problems("field_limits", &rule.name, problems);
    }

    #[implements(
        "FR-107-AC-1",
        "FR-107-AC-2",
        "FR-107-AC-3",
        "FR-107-AC-4",
        "FR-107-AC-5",
        "FR-107-AC-6",
        "FR-107-AC-7"
    )]
    pub(super) fn field_limit(&mut self, rule: &FieldLimit) {
        let spec = self.spec;
        for slot in self.documents_of(&rule.from) {
            let doc = spec.doc(slot);
            let selected = rule.selector.as_ref().is_none_or(|selector| {
                doc.frontmatter()
                    .and_then(|frontmatter| frontmatter.get(selector.field()))
                    .is_some_and(|value| selector.selects(value))
            });
            if !selected {
                continue;
            }
            let id = artifact_key(doc);
            let subject = subject(doc, rule);
            if let Err(reasons) = &subject {
                for why in reasons {
                    self.limit_finding(rule, doc, &id, format!("'{id}' {why}"));
                }
            }

            let limiting = match (&rule.link, self.context.limit_link(&rule.name)) {
                (Some(link), Some(edges)) => {
                    let linked = self.linked(link, edges, slot);
                    if linked.slots.is_empty() && linked.dangling.is_empty() {
                        self.limit_finding(
                            rule,
                            doc,
                            &id,
                            format!(
                                "'{id}' has no {} link to a {}, so nothing limits its `{}`",
                                link.edges.join("/"),
                                link.to.join("/"),
                                rule.field
                            ),
                        );
                    }
                    linked
                }
                _ => Linked {
                    slots: [slot].into(),
                    ..Linked::default()
                },
            };
            for target in limiting.dangling {
                self.limit_finding(
                    rule,
                    doc,
                    &target,
                    format!(
                        "'{id}' links to '{target}', which is not loaded, so its `{}` is not \
                         compared with a limit there",
                        rule.field
                    ),
                );
            }
            for target in limiting.slots {
                let target_id = self.named(target, slot);
                let limits = spec.doc(target);
                let message = match &subject {
                    Ok(subject) => match subject.excess(&rule.field, limits) {
                        Ok(None) => continue,
                        Ok(Some(excess)) if target == slot => format!("'{id}' states {excess}"),
                        Ok(Some(excess)) => {
                            format!("'{id}' states {excess} stated by '{target_id}'")
                        }
                        Err(why) => format!(
                            "'{target_id}' {why}, so the `{}` of '{id}' has no limit",
                            rule.field
                        ),
                    },
                    // The document's own side is reported; still name a limit
                    // that is missing, so both are fixed at once.
                    Err(_) => match self.missing_limit(rule, limits) {
                        Some(why) => format!(
                            "'{target_id}' {why}, so the `{}` of '{id}' has no limit",
                            rule.field
                        ),
                        None => continue,
                    },
                };
                self.limit_finding(rule, doc, &target_id, message);
            }
        }
    }

    /// Why `limits` states no limit amount for `rule`, if it does not.
    fn missing_limit(&self, rule: &FieldLimit, limits: &LoadedDocument) -> Option<String> {
        let field = match &rule.at_most {
            Limit::Amount(field) => field,
            Limit::Time { plus, .. } => &plus.as_ref()?.field,
        };
        amount_at(limits, field).err()
    }

    fn limit_finding(
        &mut self,
        rule: &FieldLimit,
        doc: &LoadedDocument,
        target: &str,
        message: String,
    ) {
        self.found.push(Found {
            check: rule.check.clone(),
            path: doc.path.clone(),
            via: String::new(),
            target: target.to_string(),
            line: None,
            message: format!("{message} — declared by '{}'", rule.name),
        });
    }
}
