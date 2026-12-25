//! `## Invariants` → `ClauseRef[]` + verbatim `clauseText`, and
//! `## Operations` → `OperationDecl[]` (FR-071). Fence bodies are copied,
//! never parsed; spans come from the shared line-level scanner.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use jsonschema::Validator;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::context::SemanticContext;
use super::contract::SemanticSeverity;
use super::decl::{is_identifier, FieldDecl, TypeRef};
use super::model::{
    line_span, not_extractable, row_outside_table, text_span, ModelFeature, OperationFrameDecl,
    Section,
};
use super::properties::{
    is_param_header, map_multiplicity, map_row, map_type, table_rows, RowInput,
};
use super::resolver::compile_module_schema;
use super::scan::{
    blocks_in, comma_list, level2_sections, lines, lines_outside_fences, rows_outside, Block, Fence,
};
use super::{KindAvailability, SemanticDiagnostic};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceLocus {
    pub source_identity: String,
    pub path: String,
    pub start_line: usize,
    pub start_column: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseRef {
    pub language: String,
    pub clause_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_span: Option<SourceLocus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationDecl {
    pub name: String,
    pub params: Vec<FieldDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub returns: Option<TypeRef>,
    pub pre: Vec<ClauseRef>,
    pub post: Vec<ClauseRef>,
    /// The authored failure type and locus, when the operation has a `Fails:` line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fails: Option<OperationFailure>,
}

/// A `Fails:` type name and its authored byte span. The lowering frontend resolves the name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationFailure {
    /// The type identifier as written by the author.
    pub type_name: String,
    /// The bytes of the identifier in the source document.
    pub source_span: SourceLocus,
}

/// The closed semantic-core operation schema used by module data schemas.
#[derive(Serialize)]
pub(super) struct CoreOperationDecl<'a> {
    name: &'a str,
    params: &'a [FieldDecl],
    #[serde(skip_serializing_if = "Option::is_none")]
    returns: Option<&'a TypeRef>,
    pre: &'a [ClauseRef],
    post: &'a [ClauseRef],
}

impl OperationDecl {
    #[implements("FR-071-AC-5", "FR-071-AC-15")]
    pub(super) fn core_declaration(&self) -> CoreOperationDecl<'_> {
        CoreOperationDecl {
            name: &self.name,
            params: &self.params,
            returns: self.returns.as_ref(),
            pre: &self.pre,
            post: &self.post,
        }
    }
}

/// The constant `kind` of an [`Expression`]: what tells an inline expression
/// from a clause-id reference (FR-071 "Inline expressions").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExpressionKind {
    Expression,
}

/// An inline Quire expression carried opaquely: its text and where it was
/// read. quire-rs never parses it (FR-071-CON-3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expression {
    pub kind: ExpressionKind,
    pub text: String,
    pub source_span: SourceLocus,
}

impl Expression {
    pub(crate) fn new(text: &str, source_span: SourceLocus) -> Self {
        Self {
            kind: ExpressionKind::Expression,
            text: text.to_string(),
            source_span,
        }
    }
}

/// The `Pre:` or `Post:` line an operation expression came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExpressionSlot {
    Pre,
    Post,
}

/// One inline `Pre:`/`Post:` expression of an operation, beside
/// `OperationDecl` whose `pre`/`post` stay closed `ClauseRef[]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationExpression {
    pub operation: String,
    pub slot: ExpressionSlot,
    pub expression: Expression,
}

/// How a `Pre:`/`Post:` line reads, by its text alone (FR-071 "Inline
/// expressions"): empty pieces are dropped before the test.
enum Condition<'a> {
    /// Nothing but whitespace and commas.
    Empty,
    /// Each remaining comma piece is an `Identifier`.
    References(Vec<&'a str>),
    /// Anything else: the whole trimmed text, never split.
    Expression(&'a str),
}

fn classify_condition(text: &str) -> Condition<'_> {
    let ids: Vec<&str> = comma_list(text).collect();
    if ids.is_empty() {
        Condition::Empty
    } else if ids.iter().all(|id| is_identifier(id)) {
        Condition::References(ids)
    } else {
        Condition::Expression(text.trim())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClausesOutcome {
    pub availability: KindAvailability,
    pub clauses: Option<Vec<ClauseRef>>,
    pub clause_text: BTreeMap<String, String>,
    pub diagnostics: Vec<SemanticDiagnostic>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OperationsOutcome {
    pub availability: KindAvailability,
    pub operations: Option<Vec<OperationDecl>>,
    /// FR-075 `operationFrames` entries; empty unless `operations` is
    /// available.
    pub frames: Vec<OperationFrameDecl>,
    /// Inline `Pre:`/`Post:` expressions in authored order; empty unless
    /// `operations` is available.
    pub expressions: Vec<OperationExpression>,
    /// Whether any operation carries an FR-075 contract or frame line.
    pub model_declared: bool,
    /// Source loci of each operation's parameters and `Returns:` line, at the
    /// index of the matching `operations` element (PLAT-175); empty unless
    /// `operations` is available.
    pub sources: Vec<OperationSource>,
    pub diagnostics: Vec<SemanticDiagnostic>,
}

/// Where one operation's parameters and `Returns:` line were read, kept beside
/// `OperationDecl` to preserve their semantic-core representation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationSource {
    pub name: String,
    /// One locus per `params` element, in order.
    pub params: Vec<SourceLocus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns: Option<SourceLocus>,
}

fn err(code: &str, line: usize, message: impl Into<String>) -> SemanticDiagnostic {
    SemanticDiagnostic::new(code, SemanticSeverity::Error, line, message)
}

fn advisory(code: &str, line: usize, message: impl Into<String>) -> SemanticDiagnostic {
    SemanticDiagnostic::new(code, SemanticSeverity::Advisory, line, message)
}

/// Is `tag` a `ClauseLanguage` of the embedded semantic-core, and is it
/// the checked language or a carried one?
///
/// `filament` is the only checked language; `ocl`, `sysml`, `fretish`, and
/// namespaced languages are always carried.
#[implements("FR-071-AC-2", "FR-071-AC-8")]
pub fn clause_language_class(tag: &str) -> ClauseLanguageClass {
    if tag.is_empty() {
        return ClauseLanguageClass::Missing;
    }
    if tag == "filament" {
        return ClauseLanguageClass::Checked;
    }
    if matches!(tag, "ocl" | "sysml" | "fretish") {
        return ClauseLanguageClass::Unchecked;
    }
    // `<ns>:<name>` with ns `[a-z0-9][a-z0-9.-]*`, name `[A-Za-z0-9][A-Za-z0-9._-]*`
    if let Some((ns, name)) = tag.split_once(':') {
        let ns_ok = ns
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && ns
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
        let name_ok = name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-');
        if ns_ok && name_ok {
            return ClauseLanguageClass::Unchecked;
        }
    }
    ClauseLanguageClass::Invalid
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClauseLanguageClass {
    Missing,
    Invalid,
    Checked,
    Unchecked,
}

/// One `### <id>` clause heading and what it owns.
struct ClauseSection {
    heading_line: usize,
    id: String,
    end: usize,
}

fn level3_headings(lines: &[&str], from: usize, to: usize) -> Vec<ClauseSection> {
    let fences = super::scan::fences_in(lines, from, to);
    let inside_fence = |l: usize| {
        fences
            .iter()
            .any(|f| l > f.open_line && f.close_line.is_none_or(|c| l < c))
    };
    let mut out: Vec<ClauseSection> = Vec::new();
    for i in from..to.min(lines.len() + 1) {
        let text = lines[i - 1].trim_end_matches('\r');
        if inside_fence(i) {
            continue;
        }
        if let Some(rest) = text.strip_prefix("### ") {
            if let Some(prev) = out.last_mut() {
                prev.end = i;
            }
            out.push(ClauseSection {
                heading_line: i,
                id: rest.trim().to_string(),
                end: to,
            });
        }
    }
    out
}

fn span(ctx: &SemanticContext, identity: &str, fence: &Fence) -> SourceLocus {
    SourceLocus {
        source_identity: identity.to_string(),
        path: ctx.path.clone(),
        start_line: fence.open_line,
        start_column: 1,
        end_line: fence.close_line,
        end_column: fence.close_line.map(|_| fence.close_len + 1),
    }
}

/// FR-071 Invariants.
#[implements("FR-071-AC-2", "FR-071-AC-5", "FR-071-AC-8")]
pub fn extract_clauses(raw: &str, ctx: &SemanticContext) -> ClausesOutcome {
    let lines = lines(raw);
    let sections = level2_sections(&lines, "Invariants");
    let Some(&(start, end)) = sections.first() else {
        return ClausesOutcome {
            availability: KindAvailability::not_applicable(),
            clauses: None,
            clause_text: BTreeMap::new(),
            diagnostics: Vec::new(),
        };
    };
    let mut diagnostics = Vec::new();
    if sections.len() > 1 {
        diagnostics.push(err(
            "semantic.duplicate-section",
            sections[1].0,
            "a second `## Invariants` heading",
        ));
        return ClausesOutcome {
            availability: KindAvailability::unavailable("duplicate-section"),
            clauses: None,
            clause_text: BTreeMap::new(),
            diagnostics,
        };
    }
    let (identity, defaulted) = ctx.resolved_source_identity();
    let headings = level3_headings(&lines, start + 1, end);
    // Fences before the first heading own no clause.
    let first_heading = headings.first().map(|h| h.heading_line).unwrap_or(end);
    for fence in super::scan::fences_in(&lines, start + 1, first_heading) {
        diagnostics.push(err(
            "semantic.clause-without-id",
            fence.open_line,
            "a fence under `## Invariants` outside any `### <clauseId>` heading",
        ));
    }
    let mut clauses: Vec<ClauseRef> = Vec::new();
    let mut clause_text: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: Vec<String> = Vec::new();
    let mut lossy = false;
    let mut any_span = false;
    for section in &headings {
        let id = &section.id;
        if !is_identifier(id) {
            diagnostics.push(err(
                "semantic.clause-id-not-identifier",
                section.heading_line,
                format!("clause heading {id:?} is not an Identifier"),
            ));
            continue;
        }
        let fences = super::scan::fences_in(&lines, section.heading_line + 1, section.end);
        let external: Vec<usize> =
            lines_outside_fences(&lines, section.heading_line + 1, section.end)
                .into_iter()
                .filter(|&l| {
                    lines[l - 1]
                        .trim_end_matches('\r')
                        .trim_start()
                        .starts_with("Clause:")
                })
                .collect();
        if seen.contains(id) {
            diagnostics.push(err(
                "semantic.duplicate-clause-id",
                section.heading_line,
                format!("clause {id} is declared twice"),
            ));
            continue;
        }
        seen.push(id.clone());
        if let (Some(fence), Some(&ext)) = (fences.first(), external.first()) {
            let second = fence.open_line.max(ext);
            diagnostics.push(err(
                "semantic.duplicate-clause-authority",
                second,
                format!("clause {id} is declared by a fence and by a `Clause:` reference"),
            ));
            continue;
        }
        if fences.is_empty() {
            match external.first() {
                Some(&line) => {
                    diagnostics.push(advisory("semantic.clause-external-unsupported", line, format!("clause {id} is declared by an external `Clause:` reference; the file is not read")));
                }
                None => diagnostics.push(err(
                    "semantic.clause-missing-body",
                    section.heading_line,
                    format!("clause {id} has no fence"),
                )),
            }
            continue;
        }
        if fences.len() > 1 {
            diagnostics.push(err(
                "semantic.clause-multiple-bodies",
                fences[1].open_line,
                format!("clause {id} owns more than one fence"),
            ));
            continue;
        }
        let fence = &fences[0];
        if fence.close_line.is_none() {
            diagnostics.push(err(
                "semantic.clause-fence-unterminated",
                fence.open_line,
                format!("clause {id}: fence is never closed"),
            ));
            continue;
        }
        match clause_language_class(&fence.language) {
            ClauseLanguageClass::Missing => {
                diagnostics.push(err(
                    "semantic.clause-language-missing",
                    fence.open_line,
                    format!("clause {id}: fence has no language tag"),
                ));
                continue;
            }
            ClauseLanguageClass::Invalid => {
                diagnostics.push(err(
                    "semantic.clause-language-invalid",
                    fence.open_line,
                    format!(
                        "clause {id}: language {:?} is outside the ClauseLanguage pattern",
                        fence.language
                    ),
                ));
                continue;
            }
            ClauseLanguageClass::Unchecked => {
                diagnostics.push(advisory(
                    "semantic.clause-language-unchecked",
                    fence.open_line,
                    format!(
                        "clause {id}: language {} is carried unchecked",
                        fence.language
                    ),
                ));
                lossy = true;
            }
            ClauseLanguageClass::Checked => {}
        }
        any_span = true;
        clauses.push(ClauseRef {
            language: fence.language.clone(),
            clause_id: id.clone(),
            source_span: Some(span(ctx, &identity, fence)),
        });
        clause_text.insert(id.clone(), fence.body.clone());
    }
    if defaulted && any_span {
        diagnostics.push(advisory(
            "semantic.source-identity-defaulted",
            start,
            format!("no source identity supplied; spans carry {identity}"),
        ));
    }
    validate_decls(&clauses, "ClauseRef", &mut diagnostics);
    if diagnostics.iter().any(SemanticDiagnostic::is_error) {
        let loci: Vec<String> = diagnostics
            .iter()
            .filter(|d| d.is_error())
            .filter_map(|d| d.line.map(|l| l.to_string()))
            .collect();
        return ClausesOutcome {
            availability: KindAvailability::unavailable(format!(
                "entry-errors: lines {}",
                loci.join(", ")
            )),
            clauses: None,
            clause_text: BTreeMap::new(),
            diagnostics,
        };
    }
    ClausesOutcome {
        availability: KindAvailability::available(lossy),
        clauses: Some(clauses),
        clause_text,
        diagnostics,
    }
}

/// The document's single `## Operations` section, shared by
/// `declared_operation_names` and `extract_operations` so the two can never
/// independently drift on which section the headings are read from: `None`
/// when there is no `## Operations` section; `Some(Err(second_heading_line))`
/// when there is more than one (the ambiguous case each caller reports its
/// own way); `Some(Ok((start, end)))` — heading-search bounds — otherwise.
fn operations_section(lines: &[&str]) -> Option<Result<(usize, usize), usize>> {
    let sections = level2_sections(lines, "Operations");
    match sections.len() {
        0 => None,
        1 => Some(Ok(sections[0])),
        _ => Some(Err(sections[1].0)),
    }
}

/// Why a `### <name>` heading under a document's `## Operations` section is
/// not one of its declared operation names: the heading text is not an
/// `Identifier`, or it repeats a name an earlier heading in the same section
/// already claimed.
enum RejectedHeading {
    NotIdentifier,
    Duplicate,
}

/// One `### <name>` heading under `operations_section`'s bounds: `heading_line`
/// and `end` are its own line and body-end bounds, and `status` is `Ok(())`
/// when it counts as a declared operation name — an `Identifier` not already
/// seen earlier in the section — or `Err` with why not otherwise.
struct OperationHeading {
    name: String,
    heading_line: usize,
    end: usize,
    status: Result<(), RejectedHeading>,
}

/// The `### <name>` headings under `operations_section`'s bounds, in heading
/// order, each classified exactly once against every heading before it. ONE
/// loop, shared by `declared_operation_names` (keeps only the `Ok` names) and
/// `extract_operations` (turns every `Err` into its own diagnostic, in the
/// same heading order, then parses each `Ok` heading's body) — a heading
/// either function sees is a heading the other sees too, and the rule for
/// keeping one lives in exactly one place.
fn operation_headings(lines: &[&str], start: usize, end: usize) -> Vec<OperationHeading> {
    let mut seen: Vec<String> = Vec::new();
    level3_headings(lines, start, end)
        .into_iter()
        .map(|section| {
            let status = if !is_identifier(&section.id) {
                Err(RejectedHeading::NotIdentifier)
            } else if seen.contains(&section.id) {
                Err(RejectedHeading::Duplicate)
            } else {
                seen.push(section.id.clone());
                Ok(())
            };
            OperationHeading {
                name: section.id,
                heading_line: section.heading_line,
                end: section.end,
                status,
            }
        })
        .collect()
}

/// The `### <name>` headings directly under a document's `## Operations`
/// section (FR-071 Operations), in heading order: every `Identifier` heading
/// once, duplicates dropped, and empty when there is no `## Operations`
/// section or more than one. A heading counts once it exists and is an
/// `Identifier`, whether or not that operation's own body parses cleanly.
/// `extract_operations`'s `operations` (and the `operation_names`
/// `surface.rs` derives from it) is a different list: the whole document's
/// operations parsed as full declarations, carrying no names at all once any
/// one operation's body has an error. A caller checking "did this document
/// declare an operation named X" needs the heading, not the parsed body.
/// Two callers: `BundleIndex::from_documents` (corpus mode, FR-075 Inputs)
/// and `extract_model`'s own self-reference operations feed (`model.rs`),
/// both because an allocation `Source`'s `<id>/<member>` check must not
/// refuse `<member>` just because some *other* operation in the document has
/// an error.
pub(crate) fn declared_operation_names(raw: &str) -> Vec<String> {
    let lines = lines(raw);
    match operations_section(&lines) {
        Some(Ok((start, end))) => operation_headings(&lines, start + 1, end)
            .into_iter()
            .filter_map(|h| h.status.is_ok().then_some(h.name))
            .collect(),
        None | Some(Err(_)) => Vec::new(),
    }
}

/// FR-071 Operations. `clauses` are the artifact's extracted invariants.
#[implements("FR-071-AC-15", "FR-071-AC-16", "FR-071-AC-17")]
pub fn extract_operations(
    raw: &str,
    ctx: &SemanticContext,
    clauses: &[ClauseRef],
) -> OperationsOutcome {
    let lines = lines(raw);
    let (start, end) = match operations_section(&lines) {
        None => {
            return OperationsOutcome {
                availability: KindAvailability::not_applicable(),
                operations: None,
                frames: Vec::new(),
                expressions: Vec::new(),
                model_declared: false,
                sources: Vec::new(),
                diagnostics: Vec::new(),
            }
        }
        Some(Err(second_heading_line)) => {
            return OperationsOutcome {
                availability: KindAvailability::unavailable("duplicate-section"),
                operations: None,
                frames: Vec::new(),
                expressions: Vec::new(),
                model_declared: false,
                sources: Vec::new(),
                diagnostics: vec![err(
                    "semantic.duplicate-section",
                    second_heading_line,
                    "a second `## Operations` heading",
                )],
            }
        }
        Some(Ok(bounds)) => bounds,
    };
    let mut diagnostics = Vec::new();
    let mut operations: Vec<OperationDecl> = Vec::new();
    let mut sources: Vec<OperationSource> = Vec::new();
    let mut frames: Vec<OperationFrameDecl> = Vec::new();
    let mut expressions: Vec<OperationExpression> = Vec::new();
    let mut model_declared = false;
    let mut lossy = false;
    for heading in operation_headings(&lines, start + 1, end) {
        let name = heading.name;
        match heading.status {
            Err(RejectedHeading::NotIdentifier) => {
                diagnostics.push(err(
                    "semantic.operation-name-not-identifier",
                    heading.heading_line,
                    format!("operation heading {name:?} is not an Identifier"),
                ));
                continue;
            }
            Err(RejectedHeading::Duplicate) => {
                diagnostics.push(err(
                    "semantic.duplicate-operation",
                    heading.heading_line,
                    format!("operation {name} is declared twice"),
                ));
                continue;
            }
            Ok(()) => {}
        }
        let before = diagnostics.len();
        // Parameter table (one at most).
        let mut params: Vec<FieldDecl> = Vec::new();
        let mut param_loci: Vec<SourceLocus> = Vec::new();
        let mut returns_locus = None;
        let mut tables = 0;
        let blocks = blocks_in(&lines, heading.heading_line + 1, heading.end);
        diagnostics.extend(
            rows_outside(&lines, heading.heading_line + 1, heading.end, &blocks)
                .into_iter()
                // An operation line is read below, whatever text it holds.
                .filter(|line| {
                    let text = lines[line - 1].trim();
                    !OP_LINES.iter().any(|(key, _, _)| text.starts_with(key))
                })
                .map(|line| {
                    row_outside_table(ctx, &lines, Section::Operation(&name), "operations", line)
                }),
        );
        for block in blocks {
            if let Block::Table(table) = block {
                tables += 1;
                if tables > 1 {
                    diagnostics.push(err(
                        "semantic.duplicate-operation-line",
                        table.line,
                        format!("operation {name}: a second parameter table"),
                    ));
                    continue;
                }
                if !is_param_header(&table.headers) {
                    diagnostics.push(err("semantic.invalid-operation-table", table.line, format!("operation {name}: a table under an operation carries the header `Param | Type | Multiplicity | Constraints`")));
                    continue;
                }
                for row in table_rows(&table) {
                    if let Some((field, row_lossy)) = map_row(&row, ctx, &mut diagnostics) {
                        lossy |= row_lossy;
                        params.push(field);
                        param_loci.push(line_span(ctx, &lines, row.line));
                    }
                }
            }
        }
        // Returns / Fails / Pre / Post and the FR-075 frame lines.
        let mut returns = None;
        let mut fails = None;
        let mut pre = Vec::new();
        let mut post = Vec::new();
        let mut frame = FrameLines::default();
        let mut op_expressions: Vec<OperationExpression> = Vec::new();
        let mut seen_slots: Vec<OpSlot> = Vec::new();
        for l in lines_outside_fences(&lines, heading.heading_line + 1, heading.end) {
            let line_text = lines[l - 1].trim_end_matches('\r');
            let text = line_text.trim();
            let Some((key, slot, feature, rest)) = OP_LINES
                .iter()
                .find_map(|(k, slot, f)| text.strip_prefix(k).map(|r| (*k, *slot, *f, r)))
            else {
                continue;
            };
            model_declared |= feature.is_some();
            if let Some(feature) = feature.filter(|f| !f.declared_by_mappings(ctx)) {
                diagnostics.push(not_extractable(
                    ctx,
                    &lines,
                    feature,
                    Section::Operation(&name),
                    l,
                ));
                continue;
            }
            if seen_slots.contains(&slot) {
                diagnostics.push(err(
                    "semantic.duplicate-operation-line",
                    l,
                    format!("operation {name}: a second `{key}` line"),
                ));
                continue;
            }
            seen_slots.push(slot);
            let value_span = |value: &str| {
                let start = line_text.len() - line_text.trim_start().len()
                    + key.len()
                    + (rest.len() - rest.trim_start().len());
                text_span(ctx, l, start..start + value.len())
            };
            match (slot, feature) {
                (OpSlot::Returns, _) => {
                    returns = parse_returns(rest.trim(), l, &name, ctx, &mut diagnostics);
                    returns_locus = Some(line_span(ctx, &lines, l));
                }
                (OpSlot::Fails, _) => {
                    let type_name = rest.trim();
                    if is_identifier(type_name) {
                        fails = Some(OperationFailure {
                            type_name: type_name.to_string(),
                            source_span: value_span(type_name),
                        });
                    } else {
                        diagnostics.push(err(
                            "semantic.invalid-fails",
                            l,
                            format!("operation {name}: `Fails:` needs one type Identifier"),
                        ));
                    }
                }
                (OpSlot::Pre | OpSlot::Post, _) => {
                    let (refs, ids) = match classify_condition(rest) {
                        Condition::Empty => {
                            diagnostics.push(err(
                                "semantic.empty-expression",
                                l,
                                format!(
                                    "operation {name}: `{key}` holds no clause id or expression"
                                ),
                            ));
                            (Vec::new(), Vec::new())
                        }
                        Condition::References(ids) => (
                            resolve_refs(&ids, l, clauses, &mut diagnostics),
                            ids.into_iter().map(str::to_string).collect(),
                        ),
                        Condition::Expression(expr) => {
                            diagnostics.push(advisory(
                                "semantic.expression-unchecked",
                                l,
                                format!(
                                    "operation {name}: the `{key}` expression is carried unchecked"
                                ),
                            ));
                            lossy = true;
                            op_expressions.push(OperationExpression {
                                operation: name.clone(),
                                slot: if slot == OpSlot::Pre {
                                    ExpressionSlot::Pre
                                } else {
                                    ExpressionSlot::Post
                                },
                                expression: Expression::new(expr, value_span(expr)),
                            });
                            (Vec::new(), Vec::new())
                        }
                    };
                    if slot == OpSlot::Pre {
                        pre = refs;
                        frame.pre = ids;
                    } else {
                        post = refs;
                        frame.post = ids;
                    }
                }
                (OpSlot::Modifies | OpSlot::Creates | OpSlot::Deletes, _) => {
                    let names = frame_names(rest, l, &name, key, &mut diagnostics);
                    match slot {
                        OpSlot::Modifies => frame.modifies = names,
                        OpSlot::Creates => frame.creates = names,
                        _ => frame.deletes = names,
                    }
                }
            }
            frame.declared = frame.declared || feature.is_some();
        }
        if diagnostics[before..]
            .iter()
            .any(SemanticDiagnostic::is_error)
        {
            continue;
        }
        if frame.declared {
            frames.push(OperationFrameDecl {
                operation: name.clone(),
                pre: frame.pre,
                post: frame.post,
                modifies: frame.modifies,
                creates: frame.creates,
                deletes: frame.deletes,
                source_span: line_span(ctx, &lines, heading.heading_line),
            });
        }
        expressions.extend(op_expressions);
        sources.push(OperationSource {
            name: name.clone(),
            params: param_loci,
            returns: returns.is_some().then_some(returns_locus).flatten(),
        });
        operations.push(OperationDecl {
            name,
            params,
            returns,
            pre,
            post,
            fails,
        });
    }
    validate_decls(
        operations.iter().map(OperationDecl::core_declaration),
        "OperationDecl",
        &mut diagnostics,
    );
    if diagnostics.iter().any(SemanticDiagnostic::is_error) {
        let loci: Vec<String> = diagnostics
            .iter()
            .filter(|d| d.is_error())
            .filter_map(|d| d.line.map(|l| l.to_string()))
            .collect();
        return OperationsOutcome {
            availability: KindAvailability::unavailable(format!(
                "entry-errors: lines {}",
                loci.join(", ")
            )),
            operations: None,
            frames: Vec::new(),
            expressions: Vec::new(),
            model_declared,
            sources: Vec::new(),
            diagnostics,
        };
    }
    OperationsOutcome {
        availability: KindAvailability::available(lossy),
        operations: Some(operations),
        frames,
        expressions,
        model_declared,
        sources,
        diagnostics,
    }
}

/// The slot an operation line fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpSlot {
    Returns,
    Fails,
    Pre,
    Post,
    Modifies,
    Creates,
    Deletes,
}

/// Every operation line key, its slot, and the FR-075 feature that gates it.
const OP_LINES: [(&str, OpSlot, Option<ModelFeature>); 7] = [
    ("Returns:", OpSlot::Returns, None),
    ("Fails:", OpSlot::Fails, None),
    ("Pre:", OpSlot::Pre, None),
    ("Post:", OpSlot::Post, None),
    (
        "Modifies:",
        OpSlot::Modifies,
        Some(ModelFeature::EffectFrames),
    ),
    (
        "Creates:",
        OpSlot::Creates,
        Some(ModelFeature::EffectFrames),
    ),
    (
        "Deletes:",
        OpSlot::Deletes,
        Some(ModelFeature::EffectFrames),
    ),
];

#[derive(Default)]
struct FrameLines {
    declared: bool,
    pre: Vec<String>,
    post: Vec<String>,
    modifies: Vec<String>,
    creates: Vec<String>,
    deletes: Vec<String>,
}

/// A frame line's names: each an `Identifier` or a dotted path of them.
fn frame_names(
    text: &str,
    line: usize,
    op: &str,
    key: &str,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Vec<String> {
    let mut out = Vec::new();
    for name in comma_list(text) {
        if name.split('.').all(is_identifier) {
            out.push(name.to_string());
        } else {
            diagnostics.push(err(
                "semantic.invalid-model-cell",
                line,
                format!("operation {op}: `{key}` name {name:?} is not an Identifier path"),
            ));
        }
    }
    out
}

fn parse_returns(
    text: &str,
    line: usize,
    op: &str,
    ctx: &SemanticContext,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<TypeRef> {
    let Some(open) = text.rfind('[') else {
        diagnostics.push(err(
            "semantic.invalid-returns",
            line,
            format!("operation {op}: Returns needs `<Type>[<multiplicity>]`"),
        ));
        return None;
    };
    let Some(close) = text[open..].find(']') else {
        diagnostics.push(err(
            "semantic.invalid-returns",
            line,
            format!("operation {op}: Returns lacks `]`"),
        ));
        return None;
    };
    let type_cell = text[..open].trim();
    let mult_cell = text[open + 1..open + close].trim();
    if type_cell.contains('[') {
        diagnostics.push(err(
            "agent-ix.semantic-core.UNIT_ON_RETURNS",
            line,
            format!("operation {op}: a unit is not allowed on Returns"),
        ));
        return None;
    }
    let row = RowInput {
        line,
        name: "returns".into(),
        type_cell: type_cell.into(),
        mult_cell: mult_cell.into(),
        constraints_cell: String::new(),
        reference_only: false,
    };
    let (type_ref, _) = map_type(type_cell, &row, ctx, diagnostics);
    let mult = map_multiplicity(mult_cell, line, diagnostics)?;
    let mut t = type_ref?;
    t.multiplicity = Some(mult);
    Some(t)
}

fn resolve_refs(
    ids: &[&str],
    line: usize,
    clauses: &[ClauseRef],
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Vec<ClauseRef> {
    let mut out = Vec::new();
    for &id in ids {
        match clauses.iter().find(|c| c.clause_id == id) {
            Some(c) => out.push(ClauseRef {
                language: c.language.clone(),
                clause_id: c.clause_id.clone(),
                source_span: None,
            }),
            None => diagnostics.push(err(
                "semantic.dangling-clause-ref",
                line,
                format!("clause {id} is declared by no invariant of this artifact"),
            )),
        }
    }
    out
}

fn validate_decls<T: Serialize>(
    items: impl IntoIterator<Item = T>,
    model: &str,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) {
    let mut items = items.into_iter().peekable();
    if items.peek().is_none() {
        return;
    }
    let validator = model_validator(model);
    for item in items {
        let value = serde_json::to_value(item).unwrap_or(Value::Null);
        if !validator.is_valid(&value) {
            diagnostics.push(err(
                "semantic.internal-invalid-decl",
                0,
                format!("produced {model} does not validate against {model}.json (engine defect)"),
            ));
        }
    }
}

fn model_validator(model: &str) -> Validator {
    let semantic_core = super::embedded::embedded_semantic_core_version();
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("https://schemas.agent-ix.org/agent-ix/quire-rs/{semantic_core}/{model}Gate.json"),
        "$ref": format!("https://schemas.agent-ix.org/semantic-core/{semantic_core}/{model}.json")
    });
    compile_module_schema(
        &schema,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/quire-rs/",
    )
    .expect("the embedded semantic-core model schemas compile")
}
