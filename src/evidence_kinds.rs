//! Evidence kinds and the facts a record shows (FR-105).
//!
//! A clause can ask for a **kind** of evidence instead of naming record types.
//! Three declarations take part, and each has its own owner:
//!
//! - `evidence_kinds:` in a manifest names a kind and the facts it can show;
//! - `provides:` on a type says which kinds its records are, and where a record
//!   holds each fact;
//! - `needs` on a clause ([`crate::clauses::Clause::needs`]) names, for one
//!   expected output, the kinds that count and the facts each has to show.
//!
//! A role (FR-040) is only a claim about a type. A fact is checked twice: when a
//! module loads, the place it names has to exist in the type, and
//! [`shown_facts`] reads whether one record fills it. Whether the value is
//! adequate stays with a person.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ast::QuireDocument;
use crate::clauses::ClauseSet;
use crate::diagnostic::Diagnostic;
use crate::extract::dsl::ExtractionDsl;
use crate::extract::locator::{eval_locator, is_whole_value_mustache};
use crate::loader::compile::CompiledArchetype;
use crate::semantic::properties::strip_ticks;
use crate::vocab::AllowedLinks;

/// One `evidence_kinds` registry entry: what a kind of evidence can show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceKindDef {
    pub description: String,
    /// Fact name → what the fact says, for the person who words a clause.
    pub facts: BTreeMap<String, String>,
}

impl EvidenceKindDef {
    /// The part of the entry that says nothing, if any.
    pub(crate) fn empty_part(&self) -> Option<String> {
        if self.description.trim().is_empty() {
            return Some("an empty `description`".to_string());
        }
        if self.facts.is_empty() {
            return Some("no `facts`".to_string());
        }
        self.facts
            .iter()
            .find(|(name, says)| name.trim().is_empty() || says.trim().is_empty())
            .map(|(name, _)| format!("the fact {name:?} without a name or a description"))
    }
}

/// Where a record of a type holds one fact.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FactPlace {
    /// A key of the type's `body_extraction.yield_pattern.match`.
    Field {
        name: String,
        /// The values that show the fact; empty when any value does. A record
        /// can hold a value that says the opposite, such as a failed training.
        is: Vec<String>,
    },
    /// A verb of the type's `allowed_links`: the record has a link by it.
    Link { verb: String },
}

/// `provides` of a type: evidence kind → fact → where a record holds it.
pub type Provides = BTreeMap<String, BTreeMap<String, FactPlace>>;

/// What names an evidence kind.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EvidenceUser {
    /// The `provides` of a type.
    Type { name: String },
    /// The `needs` of a clause.
    Clause {
        set: String,
        version: String,
        clause: String,
    },
}

impl std::fmt::Display for EvidenceUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Type { name } => write!(f, "type '{name}'"),
            Self::Clause {
                set,
                version,
                clause,
            } => write!(f, "clause '{set}/{version}/{clause}'"),
        }
    }
}

/// Read the `provides` value of the type `name`, and check every place against
/// what the type declares.
///
/// # Errors
/// What is wrong, naming the kind and the fact.
#[implements("FR-105-AC-3", "FR-105-AC-4")]
pub(crate) fn read_provides(
    value: &Value,
    dsl: Option<&ExtractionDsl>,
    links: &AllowedLinks,
) -> Result<Provides, String> {
    let kinds = value
        .as_object()
        .ok_or("provides must be a mapping of evidence kinds")?;
    let mut provides = Provides::new();
    for (kind, facts) in kinds {
        let facts = facts
            .as_object()
            .filter(|facts| !facts.is_empty())
            .ok_or_else(|| format!("provides.{kind} must map each fact to its place"))?;
        let mut places = BTreeMap::new();
        for (fact, place) in facts {
            let at = format!("provides.{kind}.{fact}");
            let place = read_place(place)
                .ok_or_else(|| format!("{at} must be a field name, {{field, is}} or {{link}}"))?;
            check_place(&place, dsl, links).map_err(|why| format!("{at} {why}"))?;
            places.insert(fact.clone(), place);
        }
        provides.insert(kind.clone(), places);
    }
    Ok(provides)
}

fn read_place(value: &Value) -> Option<FactPlace> {
    let word = |value: &Value| {
        let text = value.as_str()?;
        (!text.is_empty() && text.trim() == text).then(|| text.to_string())
    };
    if let Some(name) = word(value) {
        return Some(FactPlace::Field {
            name,
            is: Vec::new(),
        });
    }
    let map: &Map<String, Value> = value.as_object()?;
    match (map.get("field"), map.get("is"), map.get("link"), map.len()) {
        (Some(name), Some(Value::Array(is)), None, 2) if !is.is_empty() => Some(FactPlace::Field {
            name: word(name)?,
            is: is.iter().map(word).collect::<Option<_>>()?,
        }),
        (None, None, Some(verb), 1) => Some(FactPlace::Link { verb: word(verb)? }),
        _ => None,
    }
}

fn check_place(
    place: &FactPlace,
    dsl: Option<&ExtractionDsl>,
    links: &AllowedLinks,
) -> Result<(), String> {
    match place {
        FactPlace::Field { name, .. } => dsl
            .and_then(|dsl| dsl.yield_pattern.r#match.as_ref())
            .is_some_and(|keys| keys.contains_key(name))
            .then_some(())
            .ok_or_else(|| {
                format!("names {name:?}, which is no key of body_extraction.yield_pattern.match")
            }),
        FactPlace::Link { verb } => links
            .contains_key(verb)
            .then_some(())
            .ok_or_else(|| format!("names the link {verb:?}, which is no key of allowed_links")),
    }
}

/// Every use of an evidence kind, or of a fact of one, that `kinds` does not
/// declare: in the `provides` of `types`, then in the `needs` of `sets`, each
/// with the name of its module.
#[implements("FR-105-AC-5")]
pub(crate) fn unknown_evidence<'a>(
    kinds: &BTreeMap<String, EvidenceKindDef>,
    types: impl Iterator<Item = &'a CompiledArchetype>,
    sets: impl Iterator<Item = (&'a str, &'a ClauseSet)>,
) -> Vec<Diagnostic> {
    let mut unknown = Vec::new();
    let mut check = |module: &str, used_by: EvidenceUser, kind: &str, facts: Vec<&String>| {
        let mut report = |fact: Option<&String>| {
            unknown.push(Diagnostic::UnknownEvidence {
                module: module.to_string(),
                used_by: Box::new(used_by.clone()),
                kind: kind.to_string(),
                fact: fact.cloned(),
            });
        };
        let Some(def) = kinds.get(kind) else {
            return report(None);
        };
        for fact in facts {
            if !def.facts.contains_key(fact) {
                report(Some(fact));
            }
        }
    };
    for one in types {
        for (kind, facts) in one.provides() {
            let used_by = EvidenceUser::Type {
                name: one.name.clone(),
            };
            check(&one.module, used_by, kind, facts.keys().collect());
        }
    }
    for (module, set) in sets {
        for clause in &set.clauses {
            for (kind, facts) in clause.needs.values().flatten() {
                let used_by = EvidenceUser::Clause {
                    set: set.id.clone(),
                    version: set.version.clone(),
                    clause: clause.id.clone(),
                };
                check(module, used_by, kind, facts.iter().collect());
            }
        }
    }
    unknown
}

/// The facts that the record `doc` of the type `archetype` shows, by the kinds
/// that the type provides. A kind without a shown fact has an empty set.
///
/// This says that the record holds a value where the type keeps the fact. It
/// does not say that the record is valid ([`crate::validate_document`]) or that
/// the value is adequate.
#[implements("FR-105-AC-6", "FR-105-AC-7", "FR-105-AC-8")]
pub fn shown_facts(
    archetype: &CompiledArchetype,
    doc: &QuireDocument,
) -> BTreeMap<String, BTreeSet<String>> {
    let provides = archetype.provides();
    if provides.is_empty() {
        return BTreeMap::new();
    }
    let verbs = stated_verbs(doc);
    let keys = archetype
        .body_extraction()
        .and_then(|dsl| dsl.yield_pattern.r#match.as_ref());
    let shows = |place: &FactPlace| match place {
        FactPlace::Link { verb } => verbs.contains(verb),
        FactPlace::Field { name, is } => {
            keys.and_then(|keys| keys.get(name)).is_some_and(|locator| {
                let (values, _) = eval_locator(doc, locator);
                values.iter().any(|value| {
                    holds_value(value) && (is.is_empty() || is.iter().any(|one| says(value, one)))
                })
            })
        }
    };
    provides
        .iter()
        .map(|(kind, facts)| {
            let shown = facts
                .iter()
                .filter(|(_, place)| shows(place))
                .map(|(fact, _)| fact.clone())
                .collect();
            (kind.clone(), shown)
        })
        .collect()
}

/// Whether `value` holds anything: text that is not blank or an unfilled
/// `{{…}}` marker, a number, a boolean, or a list or mapping with such a value.
fn holds_value(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(_) | Value::Number(_) => true,
        Value::String(text) => !strip_ticks(text).is_empty() && !is_whole_value_mustache(text),
        Value::Array(items) => items.iter().any(holds_value),
        Value::Object(map) => map.values().any(holds_value),
    }
}

fn says(value: &Value, expected: &str) -> bool {
    match value {
        Value::String(text) => strip_ticks(text) == expected,
        Value::Array(items) => items.iter().any(|item| says(item, expected)),
        _ => false,
    }
}

/// The verbs of the links that a record states: its frontmatter
/// `relationships` and the rows of its `## Relationships` table.
fn stated_verbs(doc: &QuireDocument) -> BTreeSet<String> {
    let mut verbs: BTreeSet<String> = doc
        .frontmatter
        .as_ref()
        .and_then(|fields| fields.get("relationships"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(crate::concept::relationship)
        .map(|(_, verb)| verb.to_string())
        .collect();
    if let Some(table) = crate::query::table_from_section(doc, "Relationships") {
        let column = |name| {
            table
                .headers
                .iter()
                .position(|header| header.trim() == name)
        };
        if let (Some(verb), Some(target)) = (column("Verb"), column("Target")) {
            let cell = |row: &Vec<String>, at: usize| {
                row.get(at)
                    .map(|cell| strip_ticks(cell).to_string())
                    .filter(|cell| !cell.is_empty())
            };
            verbs.extend(
                table
                    .rows
                    .iter()
                    .filter(|row| cell(row, target).is_some())
                    .filter_map(|row| cell(row, verb)),
            );
        }
    }
    verbs
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[ix_trace_rs::trace("FR-105-AC-7")]
    #[test]
    fn a_blank_value_or_an_unfilled_marker_holds_nothing() {
        for blank in [
            json!(null),
            json!(""),
            json!("  "),
            json!("``"),
            json!("{{ risks }}"),
            json!([]),
            json!([" "]),
            json!({"start": null}),
        ] {
            assert!(!holds_value(&blank), "{blank}");
        }
        for value in [
            json!("a"),
            json!("`a`"),
            json!(false),
            json!(0),
            json!(["", "a"]),
        ] {
            assert!(holds_value(&value), "{value}");
        }
    }

    #[ix_trace_rs::trace("FR-105-AC-3")]
    #[test]
    fn a_place_is_a_field_a_field_with_values_or_a_link() {
        let field = |name: &str, is: &[&str]| FactPlace::Field {
            name: name.into(),
            is: is.iter().map(|one| (*one).to_string()).collect(),
        };
        assert_eq!(read_place(&json!("risks")), Some(field("risks", &[])));
        assert_eq!(
            read_place(&json!({"field": "outcome", "is": ["passed"]})),
            Some(field("outcome", &["passed"]))
        );
        assert_eq!(
            read_place(&json!({"link": "assesses"})),
            Some(FactPlace::Link {
                verb: "assesses".into()
            })
        );
        for wrong in [
            json!(null),
            json!(""),
            json!(" risks"),
            json!(["risks"]),
            json!({}),
            json!({"field": "outcome"}),
            json!({"field": "outcome", "is": []}),
            json!({"field": "outcome", "is": [1]}),
            json!({"field": "outcome", "is": ["passed"], "link": "assesses"}),
            json!({"link": "assesses", "is": ["x"]}),
            json!({"section": "Risks"}),
        ] {
            assert_eq!(read_place(&wrong), None, "{wrong}");
        }
    }
}
