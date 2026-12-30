//! Evidence kinds and the facts a record shows (FR-106).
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

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ast::QuireDocument;
use crate::clauses::ClauseSet;
use crate::corpus::declared_tables::{trim_marks, ScannedRow};
use crate::corpus::relation_edges::relationship_rows;
use crate::diagnostic::Diagnostic;
use crate::extract::dsl::ExtractionDsl;
use crate::extract::locator::{eval_locator, Locator, LocatorPrimitive};
use crate::loader::compile::CompiledArchetype;
use crate::parser::parse_document;
use crate::parser::walk::{parse_heading, FenceTracker, LineKind};
use crate::plain_language::{strip_html_comments, strip_list_marker};
use crate::query::{fenced_lines, located_tables};
use crate::semantic::properties::strip_ticks;
use crate::validate_document::is_placeholder;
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
    #[implements("FR-106-AC-1")]
    pub(crate) fn empty_part(&self) -> Option<String> {
        if self.description.trim().is_empty() {
            return Some("an empty `description`".to_string());
        }
        if self.facts.is_empty() {
            return Some("no `facts`".to_string());
        }
        self.facts.iter().find_map(|(name, says)| {
            if says.trim().is_empty() {
                return Some(format!("the fact {name:?} without a description"));
            }
            (!is_name(name)).then(|| format!("the fact {name:?}: a fact is {A_NAME}"))
        })
    }
}

/// What a kind or a fact is called, for a message.
pub(crate) const A_NAME: &str = "a name without spaces around it";

/// Whether `text` can name a kind or a fact.
pub(crate) fn is_name(text: &str) -> bool {
    !text.is_empty() && text.trim() == text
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
#[implements("FR-106-AC-3", "FR-106-AC-4")]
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
        is_name(text).then(|| text.to_string())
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
        FactPlace::Field { name, is } => {
            let locator = dsl
                .and_then(|dsl| dsl.yield_pattern.r#match.as_ref())
                .and_then(|keys| keys.get(name))
                .ok_or_else(|| {
                    format!(
                        "names {name:?}, which is no key of body_extraction.yield_pattern.match"
                    )
                })?;
            if !is.is_empty() && reads_whole_rows(locator) {
                return Err(format!(
                    "has `is` on {name:?}, whose table_row names no `column`: a whole row is none of the values"
                ));
            }
            Ok(())
        }
        FactPlace::Link { verb } => links
            .contains_key(verb)
            .then_some(())
            .ok_or_else(|| format!("names the link {verb:?}, which is no key of allowed_links")),
    }
}

/// Whether `locator` can only give table rows, and never the cells of one
/// column.
fn reads_whole_rows(locator: &Locator) -> bool {
    chain(locator)
        .iter()
        .all(|one| matches!(one, LocatorPrimitive::TableRow { column: None, .. }))
}

/// The primitives of `locator`, in the order in which they are tried.
fn chain(locator: &Locator) -> &[LocatorPrimitive] {
    match locator {
        Locator::Primitive(one) => std::slice::from_ref(one),
        Locator::Fallback(chain) => chain.as_slice(),
    }
}

/// Every use of an evidence kind, or of a fact of one, that `kinds` does not
/// declare: in the `provides` of `types`, then in the `needs` of `sets`, each
/// with the name of its module.
#[implements("FR-106-AC-5")]
pub(crate) fn unknown_evidence<'a>(
    kinds: &BTreeMap<String, EvidenceKindDef>,
    types: impl Iterator<Item = &'a CompiledArchetype>,
    sets: impl Iterator<Item = (&'a str, &'a ClauseSet)>,
) -> Vec<Diagnostic> {
    let mut unknown = Vec::new();
    let mut check = |module: &str, used_by: EvidenceUser, kind: &str, facts: Vec<&String>| {
        let mut report = |fact: Option<&String>| {
            let one = Diagnostic::UnknownEvidence {
                module: module.to_string(),
                used_by: Box::new(used_by.clone()),
                kind: kind.to_string(),
                fact: fact.cloned(),
            };
            // A clause can name one kind for two of its outputs.
            if !unknown.contains(&one) {
                unknown.push(one);
            }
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
#[implements("FR-106-AC-6", "FR-106-AC-7", "FR-106-AC-8", "FR-106-AC-11")]
pub fn shown_facts(
    archetype: &CompiledArchetype,
    doc: &QuireDocument,
) -> BTreeMap<String, BTreeSet<String>> {
    let provides = archetype.provides();
    if provides.is_empty() {
        return BTreeMap::new();
    }
    let doc = &*without_comments(doc);
    let verbs = stated_verbs(doc);
    let keys = archetype
        .body_extraction()
        .and_then(|dsl| dsl.yield_pattern.r#match.as_ref());
    let shows = |place: &FactPlace| match place {
        FactPlace::Link { verb } => verbs.contains(verb),
        FactPlace::Field { name, is } => {
            keys.and_then(|keys| keys.get(name)).is_some_and(|locator| {
                located(doc, locator).iter().any(|value| {
                    if is.is_empty() {
                        holds_value(value, reads_code(locator))
                    } else {
                        is.iter().any(|one| says(value, one))
                    }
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

/// The values of the field `locator` in `doc`, as extraction takes them: the
/// first one, or all of them when the field declares `multiple: true`.
fn located(doc: &QuireDocument, locator: &Locator) -> Vec<Value> {
    let (values, used) = eval_locator(doc, locator);
    let mut values = crate::extract::drop_whole_value_placeholders(values);
    if !locator.multiple_at(used) {
        values.truncate(1);
    }
    values
}

/// `doc` as a reader sees it, without its HTML comments. Text in a fenced code
/// block stays, and so does the frontmatter.
fn without_comments(doc: &QuireDocument) -> Cow<'_, QuireDocument> {
    if !doc.raw.contains("<!--") {
        return Cow::Borrowed(doc);
    }
    let lines: Vec<&str> = doc.raw.split('\n').collect();
    let head = crate::validate_document::body_line_offset(&doc.raw).min(lines.len());
    let (head, body) = lines.split_at(head);
    let last_close = body.iter().rposition(|line| line.contains("-->"));
    let mut fences = FenceTracker::default();
    let mut in_comment = false;
    let mut kept: Vec<Cow<'_, str>> = head.iter().map(|line| Cow::Borrowed(*line)).collect();
    for (at, &line) in body.iter().enumerate() {
        if !in_comment && fences.feed(line).kind != LineKind::Outside {
            kept.push(Cow::Borrowed(line));
            continue;
        }
        let closed_later = last_close.is_some_and(|close| close > at);
        kept.push(Cow::Owned(strip_html_comments(
            line,
            &mut in_comment,
            closed_later,
        )));
    }
    Cow::Owned(parse_document(&kept.join("\n")))
}

/// Whether `value` holds anything: text that [`holds_text`], a number, a
/// boolean, or a list or mapping with such a value. Of `code`, any text is
/// something.
fn holds_value(value: &Value, code: bool) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(_) | Value::Number(_) => true,
        Value::String(text) if code => !text.trim().is_empty(),
        Value::String(text) => holds_text(text),
        Value::Array(items) => items.iter().any(|item| holds_value(item, code)),
        Value::Object(map) => map.values().any(|item| holds_value(item, code)),
    }
}

/// Whether `locator` gives the source of a code block, where a `#` line is a
/// comment or output and no heading.
fn reads_code(locator: &Locator) -> bool {
    chain(locator)
        .iter()
        .all(|one| matches!(one, LocatorPrimitive::CodeBlock { .. }))
}

/// Whether a line of `text` says something: not a heading, the header of a
/// table, a rule, a fence, the bare marker of a list item or a placeholder,
/// each read without list, quote, code and emphasis marks.
fn holds_text(text: &str) -> bool {
    let fenced = fenced_lines(text);
    let heads: BTreeSet<usize> = located_tables(text)
        .iter()
        .map(|table| table.header_line)
        .filter(|&line| !fenced[line])
        .collect();
    let one_line = !text.trim().contains('\n');
    text.split('\n').enumerate().any(|(at, line)| {
        let line = line.trim();
        let is_mark = heads.contains(&at)
            || (!fenced[at] && parse_heading(line).is_some())
            || (!one_line && is_bare_number(line))
            || line.starts_with("```")
            || line.starts_with("~~~");
        !is_mark && line.split('|').any(says_something)
    })
}

/// Whether `line` is the number of an ordered list item without its text.
fn is_bare_number(line: &str) -> bool {
    line.strip_suffix(['.', ')'])
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether one cell or line of text holds more than marks and a placeholder.
fn says_something(text: &str) -> bool {
    let text = text.trim().trim_start_matches(['>', ' ']);
    let text = strip_list_marker(text).1.trim_start();
    let text = ["[ ]", "[x]", "[X]"]
        .iter()
        .find_map(|check| text.strip_prefix(check))
        .unwrap_or(text);
    let text = trim_marks(text);
    !is_unfilled(text)
        && text
            .chars()
            .any(|c| !c.is_whitespace() && !"`*_-\u{2013}\u{2014}=:#>~.\u{2026}".contains(c))
}

/// Whether `text` is a placeholder of a required field (FR-032-AC-7), but for
/// `todo` and `tbd` at the start of another word or sentence: `Todorova` is a
/// name, and `Todo conforme` says in Spanish that all is well.
fn is_unfilled(text: &str) -> bool {
    let word: String = text.chars().take_while(|c| c.is_alphanumeric()).collect();
    if !["todo", "tbd"].contains(&word.to_lowercase().as_str()) {
        return is_placeholder(text) && !starts_with_a_sentinel(text);
    }
    let rest = text[word.len()..].trim_start();
    rest.is_empty() || rest.starts_with(':') || word.chars().all(char::is_uppercase)
}

/// Whether `text` starts with the letters `todo` or `tbd`.
fn starts_with_a_sentinel(text: &str) -> bool {
    let text = text.to_lowercase();
    text.starts_with("todo") || text.starts_with("tbd")
}

fn says(value: &Value, expected: &str) -> bool {
    match value {
        Value::String(text) => strip_ticks(text) == expected,
        Value::Bool(flag) => expected == if *flag { "true" } else { "false" },
        Value::Number(number) => {
            let text = number.to_string();
            text == expected
        }
        Value::Array(items) => items.iter().any(|item| says(item, expected)),
        _ => false,
    }
}

/// Whether `target` names something. Whether that exists is a question about
/// the whole corpus, which one record cannot answer.
fn names_a_target(target: &str) -> bool {
    // Of a Markdown link, the address names the target.
    let address = target
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|rest| rest.split_once("]("))
        .map_or(target, |(_, address)| address);
    let address = address.trim().trim_matches(['<', '>']);
    !address.contains("{{") && holds_text(address)
}

/// The verbs of the links that a record states: its frontmatter
/// `relationships` and the rows of its `## Relationships` tables.
fn stated_verbs(doc: &QuireDocument) -> BTreeSet<String> {
    let stated = doc
        .frontmatter
        .as_ref()
        .and_then(|fields| fields.get("relationships"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(crate::concept::relationship)
        .map(|(target, verb)| (target.to_string(), verb.to_string()));
    let rows = relationship_rows(doc, Path::new(""));
    let cell =
        |row: &ScannedRow, column| trim_marks(row.cell_raw(column).unwrap_or_default()).to_string();
    let in_rows = rows
        .iter()
        .map(|row| (cell(row, "Target"), cell(row, "Verb")));
    stated
        .chain(in_rows)
        .filter(|(target, verb)| !verb.is_empty() && names_a_target(target))
        .map(|(_, verb)| verb)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[ix_trace_rs::trace("FR-106-AC-7")]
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
            json!("### Timeline\n\n### Impact"),
            json!("- {{ risk }}\n- `{{ risk }}`\n* TBD\n1. TODO: say it"),
            json!("| Time | Event |\n|---|---|"),
            json!("| Time | Event |\n|---|---|\n| {{ time }} | |"),
            json!("```\n```"),
            json!("> placeholder"),
            json!("---"),
            json!("- [ ] {{ risk }}\n- [ ] TBD\n- [ ]"),
            json!("1.\n2)"),
            json!("todo: ask Ada"),
            json!("TODO ask Ada"),
            json!("\u{2014}"),
        ] {
            assert!(!holds_value(&blank, false), "{blank}");
        }
        for value in [
            json!("a"),
            json!("`a`"),
            json!(false),
            json!(0),
            json!(["", "a"]),
            json!("### Timeline\n\nThe pump stopped."),
            json!("| Time | Event |\n|---|---|\n| 09:10 | {{ event }} |"),
            json!("- {{ risk }}\n- Overheating"),
            json!("none"),
            json!("Ada {{ surname }}"),
            json!("Todor Petrov"),
            json!("Todo conforme."),
            json!("Todos los puntos pasaron"),
            json!("- [x] Overheating"),
            json!("12."),
            json!("+"),
            json!("2026-01-12"),
        ] {
            assert!(holds_value(&value, false), "{value}");
        }
    }

    #[ix_trace_rs::trace("FR-106-AC-3")]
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
