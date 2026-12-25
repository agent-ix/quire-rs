//! Sections of a record that hold data no declaration reads (FR-104).
//!
//! Under the `record-sections` mapping a `##` heading that names no record key
//! is prose, without a diagnostic (FR-081). That is right for a note and wrong
//! for a table: its rows are in the document and in no record, so no report
//! has them and nothing says so. This check names such a section.

use std::borrow::Cow;
use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::spec::Spec;
use super::validate::{pack, BundleFinding, BundleReport};
use crate::ast::QuireSection;
use crate::extract::dsl::ExtractionDsl;
use crate::extract::locator::{Locator, LocatorPrimitive};
use crate::grammar::GrammarSeverity;
use crate::query::normalize_heading;
use crate::registry::Registry;
use crate::semantic::SemanticContext;
use crate::traceability::{SectionNames, TraceabilityModel};

/// The sections that the semantic mappings read under a fixed heading.
const MAPPED_SECTIONS: [&str; 4] = ["Properties", "Relationships", "Invariants", "Operations"];

/// The data a section can hold for a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Table,
    Value,
}

impl Held {
    /// A table with rows, or one inline-code value as the only text. These are
    /// two of the forms of a record key. A bullet list is the third and also an
    /// ordinary form of prose, so a list is not data here.
    fn of(section: &QuireSection) -> Option<Self> {
        let content = without_comments(&section.content);
        if crate::query::has_table_rows(&content)
            || section
                .children
                .iter()
                .any(|child| Self::of(child) == Some(Self::Table))
        {
            return Some(Self::Table);
        }
        let value = content.trim().strip_prefix('`')?.strip_suffix('`')?;
        let single = !value.trim().is_empty() && !value.contains(['`', '\n']);
        (single && section.children.is_empty()).then_some(Self::Value)
    }

    fn noun(self) -> &'static str {
        match self {
            Self::Table => "a table",
            Self::Value => "a value",
        }
    }
}

/// `content` without its HTML comments; one that is not closed runs to the end.
fn without_comments(content: &str) -> Cow<'_, str> {
    if !content.contains("<!--") {
        return Cow::Borrowed(content);
    }
    let mut kept = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(open) = rest.find("<!--") {
        kept.push_str(&rest[..open]);
        rest = rest[open..]
            .find("-->")
            .map_or("", |close| &rest[open + close + 3..]);
    }
    kept.push_str(rest);
    Cow::Owned(kept)
}

/// Everything that reads a section of one type's documents.
struct Readers<'a> {
    record: &'a SemanticContext,
    /// Headings that the type's `body_extraction` locators name.
    located: Vec<&'a str>,
    /// Sections that the traceability model scans in documents of the type.
    traced: Vec<&'a SectionNames>,
}

impl<'a> Readers<'a> {
    /// `None` when unread sections of `ty` cannot be told apart: its module
    /// does not read sections into record keys, the type has no record schema,
    /// or one of its locators reads tables under any heading.
    fn of(registry: &'a Registry, ty: &str) -> Option<Self> {
        let archetype = registry.archetype(ty)?;
        let record = registry
            .semantic_validation_context(&archetype.name)?
            .context();
        if !record.reads_record_sections() {
            return None;
        }
        Some(Self {
            record,
            located: match archetype.body_extraction() {
                Some(dsl) => located_headings(dsl)?,
                None => Vec::new(),
            },
            traced: registry
                .traceability()
                .map(|model| traced_sections(model, ty))
                .unwrap_or_default(),
        })
    }

    /// Whether anything reads `section`, or a section below it.
    fn read(&self, section: &QuireSection) -> bool {
        let heading = section.heading.as_str();
        self.record.names_record_section(heading)
            || MAPPED_SECTIONS
                .iter()
                .chain(&self.located)
                .any(|name| same_heading(name, heading))
            || self.traced.iter().any(|names| names.matches(heading))
            || section.children.iter().any(|child| self.read(child))
    }
}

/// How a locator compares headings (FR-010).
fn same_heading(left: &str, right: &str) -> bool {
    normalize_heading(left).to_lowercase() == normalize_heading(right).to_lowercase()
}

/// The headings that `dsl` names, or `None` when a table locator names none and
/// so reads every table.
fn located_headings(dsl: &ExtractionDsl) -> Option<Vec<&str>> {
    let pattern = &dsl.yield_pattern;
    let mut headings: Vec<&str> = pattern
        .iterate_over
        .iter()
        .flat_map(|units| units.section_path.iter().map(String::as_str))
        .collect();
    let locators = pattern.r#match.iter().chain(&pattern.per_match);
    for locator in locators.flat_map(|keys| keys.values()) {
        let primitives = match locator {
            Locator::Primitive(primitive) => std::slice::from_ref(primitive),
            Locator::Fallback(chain) => chain.as_slice(),
        };
        for primitive in primitives {
            match primitive {
                LocatorPrimitive::SectionBody { after_heading, .. } => headings.push(after_heading),
                LocatorPrimitive::TableRow { under_section, .. } => {
                    headings.push(under_section.as_deref()?)
                }
                LocatorPrimitive::CodeBlock { under_section, .. }
                | LocatorPrimitive::ListItem { under_section, .. } => {
                    headings.extend(under_section.as_deref())
                }
                LocatorPrimitive::Heading { path, .. } => {
                    headings.extend(path.iter().flatten().map(String::as_str))
                }
                LocatorPrimitive::FrontmatterField { .. } => {}
            }
        }
    }
    Some(headings)
}

/// The sections that a trace target, a document reference or an obligation
/// source scans in documents of `ty`.
fn traced_sections<'a>(model: &'a TraceabilityModel, ty: &str) -> Vec<&'a SectionNames> {
    let targets = model
        .trace_targets
        .iter()
        .filter(|target| target.archetype == ty)
        .filter_map(|target| target.section.as_ref());
    let references = model
        .document_references
        .iter()
        .filter(|reference| reference.archetype == ty)
        .map(|reference| &reference.section);
    let obligations = model
        .obligations
        .iter()
        .filter(|source| source.archetype.as_deref() == Some(ty))
        .filter_map(|source| source.section.as_ref());
    targets.chain(references).chain(obligations).collect()
}

/// Report each `##` section of a record that holds data nothing reads.
#[implements(
    "FR-104-AC-1",
    "FR-104-AC-2",
    "FR-104-AC-3",
    "FR-104-AC-4",
    "FR-104-AC-5"
)]
pub(crate) fn validate_unread_sections(
    spec: &Spec,
    registry: &Registry,
    report: &mut BundleReport,
) {
    let severity = registry.grammar_severity();
    let mut readers: BTreeMap<&str, Option<Readers<'_>>> = BTreeMap::new();
    for doc in spec.documents() {
        let Some(ty) = doc.concept_type().filter(|ty| !ty.is_empty()) else {
            continue;
        };
        let Some(readers) = readers
            .entry(ty)
            .or_insert_with(|| Readers::of(registry, ty))
        else {
            continue;
        };
        let line_offset = crate::validate_document::body_line_offset(doc.raw());
        for section in crate::query::sections(doc.body(), Some(2)) {
            if readers.read(section) {
                continue;
            }
            let Some(held) = Held::of(section) else {
                continue;
            };
            report.route(
                severity,
                GrammarSeverity::Warning,
                BundleFinding::in_pack(
                    pack::SECTIONS,
                    "unread-section",
                    doc.path.clone(),
                    format!(
                        "section '{}' holds {} that type '{ty}' does not read, so it is in no \
                         record",
                        section.heading,
                        held.noun()
                    ),
                )
                .at_line(Some(line_offset + section.start_line + 1)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{without_comments, Held};
    use crate::parse_document;

    fn held(body: &str) -> Option<Held> {
        Held::of(&parse_document(&format!("## A\n{body}")).sections[0])
    }

    #[test]
    fn a_comment_holds_nothing() {
        assert_eq!(without_comments("a <!-- b --> c <!-- d"), "a  c ");
        assert_eq!(held("<!-- | a |\n|---|\n| 1 | -->\n"), None);
        assert_eq!(held("<!-- unit --> `ms`\n"), Some(Held::Value));
    }

    #[test]
    fn only_rows_and_a_lone_value_are_data() {
        assert_eq!(held("| a |\n|---|\n| 1 |\n"), Some(Held::Table));
        assert_eq!(held("### B\n| a |\n|---|\n| 1 |\n"), Some(Held::Table));
        for prose in [
            "",
            "text\n",
            "- one\n- `two`\n",
            "| a |\n|---|\n",
            "```\n| a |\n|---|\n| 1 |\n```\n",
            "`one` and `two`\n",
            "`one`\n`two`\n",
            "`one`, since May\n",
        ] {
            assert_eq!(held(prose), None, "{prose:?}");
        }
    }
}
