//! Typed `## Properties` extraction to `FieldDecl[]` (FR-070).
//!
//! Form recognition and the cell grammars follow the `agent-ix/quoin`
//! FR-071 mapping; a row error makes the whole kind `unavailable`
//! (`row-errors`) so a consumer never receives a partial type.

use ix_trace_rs::implements;
use jsonschema::Validator;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::clauses::SourceLocus;
use super::context::SemanticContext;
use super::contract::SemanticSeverity;
use super::decl::{
    is_identifier, Constraint, ConstraintKeyword, DecimalPolicy, FieldDecl, Multiplicity,
    NumericConstraintValue, TypeRef, TypeRefTarget, KERNEL_SCALARS, UNIT_TARGETS,
};
use super::field_links::{link_verb, LinkReader, LinksRead};
use super::model::{
    line_span, not_extractable, row_outside_table, FieldFeatureDecl, FieldLinkDecl, ModelFeature,
    Presence, Section,
};
use super::resolver::compile_module_schema;
use super::scan::{
    blocks_in, comma_list, level2_sections, lines, rows_outside, Block, Fence, Table,
};
use super::units::{resolve_token, Resolution, TokenKind, UnitToken};
use super::{KindAvailability, ResolvedReference, SemanticDiagnostic};

/// The one section the typed field table stands in, at level 2.
pub(crate) const PROPERTIES_SECTION: &str = "Properties";

/// The native name `Clock`, a `Type` cell beside the kernel scalar names.
const NATIVE_CLOCK: &str = "Clock";
/// The `SemanticId` a `Clock` cell lowers to: every native type is the
/// identity `ix://quire/native/<Name>`.
const NATIVE_CLOCK_ID: &str = "ix://quire/native/Clock";
/// A `Type` cell opening a quantity token, `Quantity<u>`.
const QUANTITY_PREFIX: &str = "Quantity<";

pub const TYPED_HEADER: [&str; 4] = ["Field", "Type", "Multiplicity", "Constraints"];
pub const PARAM_HEADER: [&str; 4] = ["Param", "Type", "Multiplicity", "Constraints"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldsForm {
    Table,
    Fence,
}

/// Result of FR-070 over one document.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldsOutcome {
    pub availability: KindAvailability,
    pub fields: Option<Vec<FieldDecl>>,
    pub form: Option<FieldsForm>,
    /// 1-based line of the first Properties block (table header, fence
    /// opening, or list start), for legacy-form reports.
    pub block_line: Option<usize>,
    /// FR-075 `Presence`/`Subsets`/`Redefines` and link entries, in row order; empty
    /// unless `fields` is available.
    pub field_features: Vec<FieldFeatureDecl>,
    /// Whether the typed table carries any FR-075 feature column.
    pub model_declared: bool,
    /// Why the link columns could not be read, when a link cell holds an item
    /// (FR-075 CR-002); the fields stay available.
    pub links_unavailable: Option<&'static str>,
    /// The imported declarations link cells name, with both source loci.
    pub resolved_references: Vec<ResolvedReference>,
    /// Source locus of each `fields` element (its table row or fence line), at
    /// the same index (PLAT-175); empty unless `fields` is available.
    pub field_sources: Vec<SourceLocus>,
    pub diagnostics: Vec<SemanticDiagnostic>,
}

impl FieldsOutcome {
    fn unavailable(reason: &str, diagnostics: Vec<SemanticDiagnostic>) -> Self {
        Self {
            availability: KindAvailability::unavailable(reason),
            fields: None,
            form: None,
            block_line: None,
            field_features: Vec::new(),
            model_declared: false,
            links_unavailable: None,
            resolved_references: Vec::new(),
            field_sources: Vec::new(),
            diagnostics,
        }
    }
}

fn err(code: &str, line: usize, message: impl Into<String>) -> SemanticDiagnostic {
    SemanticDiagnostic::new(code, SemanticSeverity::Error, line, message)
}

fn unit_not_allowed(line: usize, subject: &str) -> SemanticDiagnostic {
    err(
        "agent-ix.semantic-core.UNIT_NOT_ALLOWED",
        line,
        format!(
            "a unit applies to {}, not {subject}",
            UNIT_TARGETS.join(", ")
        ),
    )
}

pub(crate) fn strip_ticks(cell: &str) -> &str {
    let t = cell.trim();
    t.strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .unwrap_or(t)
        .trim()
}

/// The reason of a section whose rows carry the errors of `diagnostics`.
fn row_errors(diagnostics: &[SemanticDiagnostic]) -> String {
    let loci: Vec<String> = diagnostics
        .iter()
        .filter(|d| d.is_error())
        .filter_map(|d| d.line.map(|l| l.to_string()))
        .collect();
    format!("row-errors: lines {}", loci.join(", "))
}

/// Extract `## Properties` for a document under `ctx` (FR-070 Behavior).
#[implements("FR-070-AC-17")]
pub fn extract_fields(raw: &str, ctx: &SemanticContext) -> FieldsOutcome {
    let lines = lines(raw);
    let sections = level2_sections(&lines, PROPERTIES_SECTION);
    let Some(&(start, end)) = sections.first() else {
        return FieldsOutcome {
            availability: KindAvailability::not_applicable(),
            fields: None,
            form: None,
            block_line: None,
            field_features: Vec::new(),
            model_declared: false,
            links_unavailable: None,
            resolved_references: Vec::new(),
            field_sources: Vec::new(),
            diagnostics: Vec::new(),
        };
    };
    if sections.len() > 1 {
        let second = sections[1].0;
        return FieldsOutcome::unavailable(
            "duplicate-section",
            vec![err(
                "semantic.duplicate-section",
                second,
                "a second `## Properties` heading; one section per artifact",
            )],
        );
    }
    let blocks = blocks_in(&lines, start + 1, end);
    let mut diagnostics = Vec::new();
    // Form recognition: the first declaration block decides; a second
    // declaration block, or a legacy block after a typed form, is both-forms.
    let mut first: Option<(&Block, bool)> = None; // (block, is typed form)
    for block in &blocks {
        let (typed, relevant, line) = match block {
            Block::Table(t) => (is_typed_prefix(&t.headers), true, t.line),
            Block::Fence(f) if f.language == "sysml" => (true, true, f.open_line),
            Block::Fence(_) => (false, false, 0),
            Block::List { line } => (false, true, *line),
        };
        if !relevant {
            continue;
        }
        match first {
            None => first = Some((block, typed)),
            Some((_, first_typed)) if first_typed || typed => {
                diagnostics.push(err(
                    "semantic.properties-both-forms",
                    line,
                    "a second Properties form; an artifact carries one typed table or one `sysml` fence",
                ));
                return FieldsOutcome::unavailable("both-forms", diagnostics);
            }
            Some(_) => {} // legacy after legacy: still legacy (first block's form)
        }
    }
    if first.is_none_or(|(_, typed)| typed) {
        diagnostics.extend(
            rows_outside(&lines, start + 1, end, &blocks)
                .into_iter()
                .map(|line| {
                    let section = Section::Heading("Properties");
                    row_outside_table(ctx, &lines, section, "row-outside-table", line)
                }),
        );
    }
    let Some((block, typed)) = first else {
        if !diagnostics.is_empty() {
            return FieldsOutcome::unavailable(&row_errors(&diagnostics), diagnostics);
        }
        // A heading with prose only: no declaration block to read.
        diagnostics.push(SemanticDiagnostic::new(
            "semantic.properties-no-block",
            SemanticSeverity::Warning,
            start,
            "`## Properties` holds no typed table, `sysml` fence, or legacy block",
        ));
        return FieldsOutcome::unavailable("no-block", diagnostics);
    };
    let table_line = match block {
        Block::Table(t) => t.line,
        Block::Fence(f) => f.open_line,
        Block::List { line } => *line,
    };
    let block_line = Some(table_line);
    if !typed {
        let (form, line) = match block {
            Block::Table(t) => ("free-column-table", t.line),
            Block::List { line } => ("bullet-list", *line),
            Block::Fence(_) => unreachable!("non-sysml fences are not relevant"),
        };
        let severity = if ctx.module.legacy_forms == "error" {
            SemanticSeverity::Error
        } else {
            SemanticSeverity::Warning
        };
        let mut d = SemanticDiagnostic::new(
            "semantic.legacy-properties-form",
            severity,
            line,
            format!("Properties authored as {form}; migrate to the typed table (migration: typed-table)"),
        );
        d.reason = Some(form.to_string());
        diagnostics.push(d);
        let mut out = FieldsOutcome::unavailable("legacy-form", diagnostics);
        out.block_line = block_line;
        return out;
    }
    let mut row_features: Vec<(usize, FieldFeatureCells)> = Vec::new();
    let mut links = LinksRead::default();
    let mut model_declared = false;
    let (rows, form): (Vec<RowInput>, FieldsForm) = match block {
        Block::Table(t) => {
            let refuse = |diagnostics: Vec<SemanticDiagnostic>, reason: &str| {
                let mut out = FieldsOutcome::unavailable(reason, diagnostics);
                out.form = Some(FieldsForm::Table);
                out.block_line = block_line;
                out.model_declared = true;
                out
            };
            let columns = match feature_columns(&t.headers, ctx) {
                Ok(columns) => columns,
                Err(header) => {
                    let mut d = err(
                        "semantic.invalid-model-cell",
                        t.line,
                        format!(
                            "Properties column {header:?} after the typed header is not Presence, Subsets, Redefines, or a link column the module declares, or repeats one"
                        ),
                    );
                    d.section = Some("Properties".to_string());
                    d.source_span = Some(line_span(ctx, &lines, t.line));
                    diagnostics.push(d);
                    return refuse(diagnostics, "invalid-feature-column");
                }
            };
            model_declared = !columns.is_empty();
            let refused: Vec<SemanticDiagnostic> = columns
                .iter()
                .map(|c| c.feature())
                .filter(|f| !f.declared_by_mappings(ctx))
                .map(|f| not_extractable(ctx, &lines, f, Section::Heading("Properties"), t.line))
                .collect();
            if !refused.is_empty() {
                diagnostics.extend(refused);
                return refuse(diagnostics, "feature-not-extractable");
            }
            if model_declared {
                row_features = t
                    .rows
                    .iter()
                    .map(|(line, cells)| (*line, FieldFeatureCells::read(&columns, cells)))
                    .collect();
            }
            (table_rows(t), FieldsForm::Table)
        }
        Block::Fence(f) => (fence_rows(f, &mut diagnostics), FieldsForm::Fence),
        Block::List { .. } => unreachable!(),
    };
    let mut fields: Vec<FieldDecl> = Vec::new();
    let mut field_lines: Vec<usize> = Vec::new();
    let mut lossy = false;
    let lines_ref = &lines;
    let mut field_features: Vec<FieldFeatureDecl> = Vec::new();
    if model_declared {
        let header = line_span(ctx, lines_ref, table_line);
        let mut reader = LinkReader::new(raw, ctx, header);
        for (row, (line, cells)) in rows.iter().zip(&row_features) {
            let span = line_span(ctx, lines_ref, *line);
            let linked = reader.row(&row.name, &cells.links, &span);
            field_features.extend(cells.map(&row.name, linked, span, &mut diagnostics));
        }
        links = reader.read;
        diagnostics.append(&mut links.errors);
    }
    for row in rows {
        if let Some((field, row_lossy)) = map_row(&row, ctx, &mut diagnostics) {
            lossy |= row_lossy;
            fields.push(field);
            field_lines.push(row.line);
        }
    }
    reader_rules(&fields, &field_lines, &mut diagnostics);
    let field_sources: Vec<SourceLocus> = field_lines
        .iter()
        .map(|l| line_span(ctx, lines_ref, *l))
        .collect();
    validate_decls(&fields, &mut diagnostics);
    if diagnostics.iter().any(SemanticDiagnostic::is_error) {
        return FieldsOutcome {
            availability: KindAvailability::unavailable(row_errors(&diagnostics)),
            fields: None,
            form: Some(form),
            block_line,
            field_features: Vec::new(),
            model_declared,
            links_unavailable: None,
            resolved_references: Vec::new(),
            field_sources: Vec::new(),
            diagnostics,
        };
    }
    diagnostics.append(&mut links.advisories);
    FieldsOutcome {
        availability: KindAvailability::available(lossy),
        fields: Some(fields),
        form: Some(form),
        block_line,
        field_features,
        model_declared,
        links_unavailable: links.unavailable,
        resolved_references: links.resolved_references,
        field_sources,
        diagnostics,
    }
}

/// A column FR-075 appends to the typed header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FeatureColumn {
    Presence,
    Subsets,
    Redefines,
    /// A link column, with its verb (CR-002).
    Link(String),
}

impl FeatureColumn {
    fn parse(header: &str, ctx: &SemanticContext) -> Option<Self> {
        match header {
            "Presence" => Some(Self::Presence),
            "Subsets" => Some(Self::Subsets),
            "Redefines" => Some(Self::Redefines),
            _ => link_verb(header, ctx).map(Self::Link),
        }
    }

    pub(crate) fn feature(&self) -> ModelFeature {
        match self {
            Self::Presence => ModelFeature::Presence,
            Self::Subsets => ModelFeature::Subsetting,
            Self::Redefines => ModelFeature::Redefinition,
            Self::Link(_) => ModelFeature::FieldLinks,
        }
    }
}

/// Whether `headers` begin with `Field | Type | Multiplicity | Constraints`
/// (the FR-070 typed table, with or without FR-075 columns).
pub(crate) fn is_typed_prefix(headers: &[String]) -> bool {
    headers.len() >= TYPED_HEADER.len()
        && headers
            .iter()
            .zip(TYPED_HEADER.iter())
            .all(|(h, t)| strip_ticks(h) == *t)
}

/// The feature columns after the typed header; `Err` names the first
/// column that is not a feature column or repeats one (FR-075).
pub(crate) fn feature_columns(
    headers: &[String],
    ctx: &SemanticContext,
) -> Result<Vec<FeatureColumn>, String> {
    let mut columns: Vec<FeatureColumn> = Vec::new();
    for header in headers.iter().skip(TYPED_HEADER.len()) {
        let text = strip_ticks(header);
        match FeatureColumn::parse(text, ctx) {
            Some(column) if !columns.contains(&column) => columns.push(column),
            _ => return Err(text.to_string()),
        }
    }
    Ok(columns)
}

/// The raw feature cells of one row.
#[derive(Debug, Clone, Default)]
struct FieldFeatureCells {
    presence: String,
    subsets: String,
    redefines: String,
    /// The verb and the cell of each link column, in column order.
    links: Vec<(String, String)>,
}

impl FieldFeatureCells {
    fn read(columns: &[FeatureColumn], cells: &[String]) -> Self {
        let mut out = Self::default();
        for (i, column) in columns.iter().enumerate() {
            let cell = cells
                .get(TYPED_HEADER.len() + i)
                .map(String::as_str)
                .unwrap_or("");
            let text = strip_ticks(cell).to_string();
            match column {
                FeatureColumn::Presence => out.presence = text,
                FeatureColumn::Subsets => out.subsets = text,
                FeatureColumn::Redefines => out.redefines = text,
                // Backticks are stripped per item.
                FeatureColumn::Link(verb) => out.links.push((verb.clone(), cell.to_string())),
            }
        }
        out
    }

    /// The declaration for `field` at `span` with its `links`; `None` when
    /// the row declares no feature or a cell errs.
    fn map(
        &self,
        field: &str,
        links: Vec<FieldLinkDecl>,
        span: SourceLocus,
        diagnostics: &mut Vec<SemanticDiagnostic>,
    ) -> Option<FieldFeatureDecl> {
        let line = span.start_line;
        let before = diagnostics.len();
        let presence = match self.presence.as_str() {
            "" => None,
            "required" => Some(Presence::Required),
            "optional" => Some(Presence::Optional),
            other => {
                diagnostics.push(err(
                    "semantic.invalid-model-cell",
                    line,
                    format!("presence {other:?} is not required or optional"),
                ));
                None
            }
        };
        let subsets: Vec<String> = comma_list(&self.subsets).map(str::to_string).collect();
        for name in subsets.iter().filter(|n| !is_identifier(n)) {
            diagnostics.push(err(
                "semantic.invalid-model-cell",
                line,
                format!("subsetted field {name:?} is not an Identifier"),
            ));
        }
        let redefines = (!self.redefines.is_empty()).then(|| self.redefines.clone());
        if let Some(name) = redefines.as_ref().filter(|n| !is_identifier(n)) {
            diagnostics.push(err(
                "semantic.invalid-model-cell",
                line,
                format!("redefined field {name:?} is not an Identifier"),
            ));
        }
        if diagnostics.len() > before
            || (presence.is_none() && subsets.is_empty() && redefines.is_none() && links.is_empty())
        {
            return None;
        }
        Some(FieldFeatureDecl {
            field: field.to_string(),
            presence,
            subsets: (!subsets.is_empty()).then_some(subsets),
            redefines,
            links: (!links.is_empty()).then_some(links),
            source_span: span,
        })
    }
}

pub fn is_param_header(headers: &[String]) -> bool {
    headers.len() == 4
        && headers
            .iter()
            .zip(PARAM_HEADER.iter())
            .all(|(h, t)| strip_ticks(h) == *t)
}

/// One field row, from a table row or a fence line.
#[derive(Debug, Clone)]
pub struct RowInput {
    pub line: usize,
    pub name: String,
    pub type_cell: String,
    pub mult_cell: String,
    pub constraints_cell: String,
    /// `ref item` in the fence form: the target must be an object or import.
    pub reference_only: bool,
}

pub fn table_rows(table: &Table) -> Vec<RowInput> {
    table
        .rows
        .iter()
        .map(|(line, cells)| RowInput {
            line: *line,
            name: strip_ticks(cells.first().map(String::as_str).unwrap_or("")).to_string(),
            type_cell: strip_ticks(cells.get(1).map(String::as_str).unwrap_or("")).to_string(),
            mult_cell: strip_ticks(cells.get(2).map(String::as_str).unwrap_or("")).to_string(),
            constraints_cell: strip_ticks(cells.get(3).map(String::as_str).unwrap_or(""))
                .to_string(),
            reference_only: false,
        })
        .collect()
}

/// `attribute <name> : <Type>[<mult>] { … }` / `ref item <name> : <Type>[<mult>] { … }`.
pub fn fence_rows(fence: &Fence, diagnostics: &mut Vec<SemanticDiagnostic>) -> Vec<RowInput> {
    let mut rows = Vec::new();
    if fence.close_line.is_none() {
        diagnostics.push(err(
            "semantic.clause-fence-unterminated",
            fence.open_line,
            "the `sysml` fence is never closed",
        ));
        return rows;
    }
    for (offset, raw_line) in fence.body.split('\n').enumerate() {
        let line = fence.open_line + 1 + offset;
        let text = raw_line.trim_end_matches('\r').trim();
        if text.is_empty() {
            continue;
        }
        let (reference_only, rest) = if let Some(r) = text.strip_prefix("attribute ") {
            (false, r)
        } else if let Some(r) = text.strip_prefix("ref item ") {
            (true, r)
        } else {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("fence line outside the attribute / ref item subset: {text}"),
            ));
            continue;
        };
        let rest = rest.trim_end_matches(';').trim();
        // name : rest
        let Some((name, after)) = rest.split_once(':') else {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("fence line lacks `:`: {text}"),
            ));
            continue;
        };
        let after = after.trim();
        // <Type>( [unit])?[<mult>], then an optional `{ … }` whose content is
        // opaque constraint text (nested braces included).
        let Some(mult_open) = after.find('[').and_then(|first| {
            // the multiplicity bracket is the last `[` before any `{`
            let limit = after.find('{').unwrap_or(after.len());
            after[..limit].rfind('[').or(Some(first))
        }) else {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("fence line lacks `[multiplicity]`: {text}"),
            ));
            continue;
        };
        let Some(mult_close) = after[mult_open..].find(']') else {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("fence line lacks `]`: {text}"),
            ));
            continue;
        };
        let mult_cell = after[mult_open + 1..mult_open + mult_close]
            .trim()
            .to_string();
        let tail = after[mult_open + mult_close + 1..].trim();
        let braces = if tail.is_empty() {
            String::new()
        } else if let Some(inner) = tail.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
            inner.trim().to_string()
        } else {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("trailing text after the multiplicity: {text}"),
            ));
            continue;
        };
        let typed = after;
        let type_cell = typed[..mult_open].trim().to_string();
        rows.push(RowInput {
            line,
            name: name.trim().to_string(),
            type_cell,
            mult_cell,
            constraints_cell: braces,
            reference_only,
        });
    }
    rows
}

/// Map one row to a `FieldDecl`; `None` when the row carries an error.
/// The bool reports lossiness (an unresolved placeholder).
pub fn map_row(
    row: &RowInput,
    ctx: &SemanticContext,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<(FieldDecl, bool)> {
    let before = diagnostics.len();
    if !is_identifier(&row.name) {
        diagnostics.push(err(
            "semantic.invalid-field-name",
            row.line,
            format!("field name {:?} is not an Identifier", row.name),
        ));
    }
    let (type_ref, lossy) = map_type(&row.type_cell, row, ctx, diagnostics);
    let multiplicity = map_multiplicity(&row.mult_cell, row.line, diagnostics);
    let (constraints, identity, nullable) =
        map_constraints(&row.constraints_cell, row.line, diagnostics);
    if diagnostics.len() > before
        && diagnostics[before..]
            .iter()
            .any(SemanticDiagnostic::is_error)
    {
        return None;
    }
    let mut type_ref = type_ref?;
    type_ref.multiplicity = Some(multiplicity?);
    Some((
        FieldDecl {
            name: row.name.clone(),
            type_ref,
            identity: identity.then_some(true),
            nullable: nullable.then_some(true),
            doc: None,
            constraints: if constraints.is_empty() {
                None
            } else {
                Some(constraints)
            },
        },
        lossy,
    ))
}

/// Type cell → `TypeRef` (without multiplicity). Precedence per FR-070.
#[implements("FR-070-AC-4", "FR-070-AC-16")]
pub(crate) fn map_type(
    cell: &str,
    row: &RowInput,
    ctx: &SemanticContext,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> (Option<TypeRef>, bool) {
    let line = row.line;
    if let Some(rest) = cell.trim().strip_prefix(QUANTITY_PREFIX) {
        return map_quantity(cell, rest, row, ctx, diagnostics);
    }
    let mut text = cell.trim().to_string();
    // ` [unit]` suffix
    let mut unit = None;
    if text.ends_with(']') {
        if let Some(open) = text.rfind('[') {
            let candidate = text[open + 1..text.len() - 1].trim().to_string();
            let head = text[..open].trim().to_string();
            let head_ok = !head.is_empty() && (!head.contains('(') || head.ends_with(')'));
            if candidate.is_empty() {
                diagnostics.push(err(
                    "semantic.invalid-type-token",
                    line,
                    format!("type {cell:?}: empty unit brackets"),
                ));
                return (None, false);
            }
            if head_ok {
                unit = Some(candidate);
                text = head;
            }
        }
    }
    // Decimal(p,s)
    let mut decimal = None;
    let mut token = text.clone();
    if let Some(open) = text.find('(') {
        if text.ends_with(')') {
            let inner = &text[open + 1..text.len() - 1];
            token = text[..open].trim().to_string();
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            match (
                parts.first().and_then(|p| p.parse::<u64>().ok()),
                parts.get(1).and_then(|s| s.parse::<u64>().ok()),
            ) {
                (Some(precision), Some(scale))
                    if parts.len() == 2 && token == "Decimal" && precision >= 1 =>
                {
                    decimal = Some(DecimalPolicy { precision, scale });
                }
                _ => {
                    diagnostics.push(err(
                        "semantic.invalid-type-token",
                        line,
                        format!("type {cell:?}: only Decimal(precision,scale) takes parameters"),
                    ));
                    return (None, false);
                }
            }
        }
    }
    if !is_identifier(&token) {
        diagnostics.push(err(
            "semantic.invalid-type-token",
            line,
            format!("type token {token:?} is not an Identifier"),
        ));
        return (None, false);
    }
    if KERNEL_SCALARS.contains(&token.as_str()) {
        if token == "Decimal" && decimal.is_none() {
            diagnostics.push(err(
                "agent-ix.semantic-core.MISSING_DECIMAL_POLICY",
                line,
                "bare `Decimal` needs a policy: Decimal(precision,scale)",
            ));
            return (None, false);
        }
        if unit.is_some() && !UNIT_TARGETS.contains(&token.as_str()) {
            diagnostics.push(unit_not_allowed(line, &token));
            return (None, false);
        }
        if row.reference_only {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("`ref item` targets an object or import, not the kernel scalar {token}"),
            ));
            return (None, false);
        }
        return (
            Some(TypeRef {
                target: TypeRefTarget::KernelScalar(token),
                multiplicity: None,
                unit,
                decimal,
            }),
            false,
        );
    }
    if token == NATIVE_CLOCK {
        if unit.is_some() {
            diagnostics.push(unit_not_allowed(line, &token));
            return (None, false);
        }
        if row.reference_only {
            diagnostics.push(err(
                "semantic.sysml-outside-subset",
                line,
                format!("`ref item` targets an object or import, not the native name {token}"),
            ));
            return (None, false);
        }
        return (
            Some(plain_type_ref(TypeRefTarget::SemanticId(
                NATIVE_CLOCK_ID.to_string(),
            ))),
            false,
        );
    }
    if decimal.is_some() {
        diagnostics.push(err(
            "agent-ix.semantic-core.DECIMAL_ON_NON_DECIMAL",
            line,
            format!("Decimal(p,s) on the non-Decimal target {token}"),
        ));
        return (None, false);
    }
    if unit.is_some() {
        diagnostics.push(unit_not_allowed(line, &token));
        return (None, false);
    }
    let package = ctx.identity_package();
    let (org, repo) = package.split_once('/').unwrap_or((package, ""));
    let type_identity = |name: &str| format!("ix://{org}/{repo}/type/{name}");
    let bundle = &ctx.bundle;
    // 2. object by id
    if bundle.objects.iter().any(|o| o.id == token) {
        return (
            Some(TypeRef {
                target: TypeRefTarget::SemanticId(type_identity(&token)),
                multiplicity: None,
                unit: None,
                decimal: None,
            }),
            false,
        );
    }
    // 3. object by name; two matches are ambiguous
    // One declaration authored in two forms is listed twice under one id; it
    // is one object, not an ambiguity.
    let mut by_name: Vec<&str> = bundle
        .objects
        .iter()
        .filter(|o| o.names.iter().any(|n| n == &token))
        .map(|o| o.id.as_str())
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    by_name.retain(|id| seen.insert(*id));
    if by_name.len() > 1 {
        diagnostics.push(err(
            "semantic.ambiguous-type",
            line,
            format!("type {token:?} names {} and {}", by_name[0], by_name[1]),
        ));
        return (None, false);
    }
    if by_name.len() == 1 {
        return (
            Some(TypeRef {
                target: TypeRefTarget::SemanticId(type_identity(by_name[0])),
                multiplicity: None,
                unit: None,
                decimal: None,
            }),
            false,
        );
    }
    // 4. enumeration by id or name
    if let Some(enumeration) = bundle
        .enumerations
        .iter()
        .find(|e| e.id == token || e.names.iter().any(|n| n == &token))
    {
        return (
            Some(TypeRef {
                target: TypeRefTarget::SemanticId(type_identity(&enumeration.id)),
                multiplicity: None,
                unit: None,
                decimal: None,
            }),
            false,
        );
    }
    // 5. import
    for (package, exports) in &bundle.imports {
        if exports.iter().any(|e| e == &token) {
            let (o, r) = package.split_once('/').unwrap_or((package, ""));
            return (
                Some(TypeRef {
                    target: TypeRefTarget::SemanticId(format!("ix://{o}/{r}/type/{token}")),
                    multiplicity: None,
                    unit: None,
                    decimal: None,
                }),
                false,
            );
        }
    }
    // Unresolved: placeholder + advisory with the reason.
    let reason = if bundle.is_empty() {
        "no-bundle-index"
    } else if ctx
        .module
        .imports
        .keys()
        .any(|p| !bundle.imports.contains_key(p))
    {
        "import-unresolved"
    } else {
        "unknown-token"
    };
    diagnostics.push(
        SemanticDiagnostic::new(
            "semantic.unresolved-type",
            SemanticSeverity::Advisory,
            line,
            format!("type {token:?} resolves to no kernel scalar, bundle declaration, or import ({reason})"),
        )
        .with_reason(reason),
    );
    (
        Some(TypeRef {
            target: TypeRefTarget::SemanticId(format!("ix://{org}/{repo}/unresolved/{token}")),
            multiplicity: None,
            unit: None,
            decimal: None,
        }),
        true,
    )
}

fn plain_type_ref(target: TypeRefTarget) -> TypeRef {
    TypeRef {
        target,
        multiplicity: None,
        unit: None,
        decimal: None,
    }
}

/// `Quantity<u>`: `rest` is the cell after `Quantity<`. The unit token `u`
/// resolves from the `BundleIndex` to the identity of a unit artifact; the
/// quantity takes no `decimal` and no `unit`.
fn map_quantity(
    cell: &str,
    rest: &str,
    row: &RowInput,
    ctx: &SemanticContext,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> (Option<TypeRef>, bool) {
    let line = row.line;
    let invalid = |diagnostics: &mut Vec<SemanticDiagnostic>, why: &str| {
        diagnostics.push(err(
            "semantic.invalid-type-token",
            line,
            format!("type {cell:?}: {why}"),
        ));
        (None, false)
    };
    let Some((inner, tail)) = rest.split_once('>') else {
        return invalid(diagnostics, "the quantity bracket is never closed");
    };
    let Some(token) = UnitToken::parse(inner) else {
        return invalid(
            diagnostics,
            "the unit is not an Identifier or <org>/<repo>::Identifier",
        );
    };
    let tail = tail.trim();
    if let Some(unit) = tail.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        if unit.trim().is_empty() {
            return invalid(diagnostics, "empty unit brackets");
        }
        diagnostics.push(unit_not_allowed(line, "a quantity"));
        return (None, false);
    }
    if !tail.is_empty() {
        return invalid(diagnostics, "text after the closing bracket");
    }
    if row.reference_only {
        diagnostics.push(err(
            "semantic.sysml-outside-subset",
            line,
            format!("`ref item` targets an object or import, not the quantity {cell:?}"),
        ));
        return (None, false);
    }
    match resolve_token(ctx, TokenKind::Unit, token) {
        Resolution::Resolved(identity) => (
            Some(plain_type_ref(TypeRefTarget::SemanticId(identity))),
            false,
        ),
        Resolution::Ambiguous(message) => {
            diagnostics.push(err("semantic.ambiguous-type", line, message));
            (None, false)
        }
        Resolution::Unresolved { reason } => {
            let package = ctx.identity_package();
            let name = token.name();
            diagnostics.push(
                SemanticDiagnostic::new(
                    "semantic.unresolved-type",
                    SemanticSeverity::Advisory,
                    line,
                    format!(
                        "unit {inner:?} resolves to no unit artifact ({reason})",
                        reason = reason.as_str()
                    ),
                )
                .with_reason(reason.as_str()),
            );
            (
                Some(plain_type_ref(TypeRefTarget::SemanticId(format!(
                    "ix://{package}/unresolved/{name}"
                )))),
                true,
            )
        }
    }
}

pub(crate) fn map_multiplicity(
    cell: &str,
    line: usize,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> Option<Multiplicity> {
    let text = cell.trim();
    if text.is_empty() {
        return Some(Multiplicity::one());
    }
    let mut parts = text.split_whitespace();
    let bounds = parts.next().unwrap_or("");
    let flags: Vec<&str> = parts.collect();
    let invalid = |diagnostics: &mut Vec<SemanticDiagnostic>, why: &str| {
        diagnostics.push(err(
            "semantic.invalid-multiplicity",
            line,
            format!("multiplicity {text:?}: {why}"),
        ));
        None
    };
    let (lower, upper) = if bounds == "*" {
        (0, None)
    } else if let Some((lo, hi)) = bounds.split_once("..") {
        let Ok(lo) = lo.parse::<u64>() else {
            return invalid(diagnostics, "lower bound is not an integer");
        };
        if hi == "*" {
            (lo, None)
        } else {
            let Ok(hi) = hi.parse::<u64>() else {
                return invalid(diagnostics, "upper bound is not an integer or *");
            };
            if lo > hi {
                return invalid(diagnostics, "lower bound exceeds upper bound");
            }
            (lo, Some(hi))
        }
    } else {
        let Ok(n) = bounds.parse::<u64>() else {
            return invalid(diagnostics, "not an integer, n..m, n..*, or *");
        };
        (n, Some(n))
    };
    let mut m = Multiplicity {
        lower,
        upper,
        ordered: false,
        unique: false,
    };
    for flag in flags {
        match flag {
            "ordered" => m.ordered = true,
            "unique" => m.unique = true,
            other => return invalid(diagnostics, &format!("unknown flag {other:?}")),
        }
    }
    if (m.ordered || m.unique) && !m.is_collection() {
        return invalid(
            diagnostics,
            "ordered/unique apply only when the upper bound is absent or greater than 1",
        );
    }
    Some(m)
}

/// Split a constraints cell on commas outside a `/…/` pattern.
fn split_constraints(cell: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_pattern = false;
    let mut chars = cell.chars().peekable();
    while let Some(c) = chars.next() {
        if in_pattern {
            current.push(c);
            if c == '/' {
                // the pattern runs to the last `/` of the item: stay in pattern
                // while another `/` follows before a comma
                let rest: String = chars.clone().collect();
                let next_comma = rest.find(',').unwrap_or(rest.len());
                if !rest[..next_comma].contains('/') {
                    in_pattern = false;
                }
            }
            continue;
        }
        if c == ',' {
            items.push(current.trim().to_string());
            current.clear();
            continue;
        }
        current.push(c);
        if c == '/' && current.trim_start().starts_with("pattern") {
            in_pattern = true;
        }
    }
    if !current.trim().is_empty() {
        items.push(current.trim().to_string());
    }
    items
}

/// A numeric literal or a string; `NaN`/`inf` are neither (they cannot be
/// carried as JSON numbers) and empty text has no value.
fn number_or_string(text: &str) -> Option<NumericConstraintValue> {
    if let Ok(i) = text.parse::<i64>() {
        return Some(NumericConstraintValue::Number(i.into()));
    }
    if let Ok(f) = text.parse::<f64>() {
        return serde_json::Number::from_f64(f).map(NumericConstraintValue::Number);
    }
    if text.is_empty() {
        return None;
    }
    Some(NumericConstraintValue::String(text.to_owned()))
}

const CONSTRAINT_KEYWORDS: [&str; 13] = [
    "identity",
    "nullable",
    "nonEmpty",
    "unique",
    "min",
    "max",
    "exclusiveMin",
    "exclusiveMax",
    "minLength",
    "maxLength",
    "pattern",
    "enumValues",
    "format",
];

/// The keyword part of one constraint item (`min: 3` -> `min`).
fn constraint_keyword(item: &str) -> &str {
    item.split_once(':').map_or(item, |(k, _)| k).trim()
}

fn map_constraints(
    cell: &str,
    line: usize,
    diagnostics: &mut Vec<SemanticDiagnostic>,
) -> (Vec<Constraint>, bool, bool) {
    let mut out = Vec::new();
    let mut identity = false;
    let mut nullable = false;
    let mut items = split_constraints(cell).into_iter().peekable();
    while let Some(mut item) = items.next() {
        // `enumValues` members are separated by `|`. A comma (or a bracketed
        // list) would have split the cell into per-member "keywords"; fold
        // those fragments back so the cell is refused once, as the one
        // constraint it is, naming the supported spelling (PLAT-202).
        if item.trim_start().starts_with("enumValues") {
            let mut folded = false;
            while let Some(next) = items.peek() {
                if CONSTRAINT_KEYWORDS.contains(&constraint_keyword(next)) {
                    break;
                }
                item.push_str(", ");
                item.push_str(next);
                items.next();
                folded = true;
            }
            if folded || item.contains('[') || item.contains(']') {
                diagnostics.push(err(
                    "semantic.invalid-constraint-value",
                    line,
                    format!(
                        "constraint {item:?} has no usable value: separate `enumValues` \
                         members with `|`, as `enumValues: a|b|c`"
                    ),
                ));
                continue;
            }
        }
        let (keyword, value) = match item.split_once(':') {
            Some((k, v)) if !k.trim().is_empty() => (k.trim(), Some(v.trim())),
            _ => (item.trim(), None),
        };
        let unknown = |diagnostics: &mut Vec<SemanticDiagnostic>| {
            diagnostics.push(err(
                "semantic.unknown-constraint-keyword",
                line,
                format!("constraint {item:?} uses a keyword outside the closed set"),
            ));
        };
        let bad_value = |diagnostics: &mut Vec<SemanticDiagnostic>| {
            diagnostics.push(err(
                "semantic.invalid-constraint-value",
                line,
                format!("constraint {item:?} has no usable value"),
            ));
        };
        match (keyword, value) {
            ("identity", None) => identity = true,
            ("nullable", None) => nullable = true,
            ("nonEmpty", None) => out.push(Constraint::NonEmpty {
                keyword: ConstraintKeyword::NonEmpty,
            }),
            ("unique", None) => out.push(Constraint::Unique {
                keyword: ConstraintKeyword::Unique,
            }),
            ("min" | "max" | "exclusiveMin" | "exclusiveMax", Some(v)) => {
                match number_or_string(v) {
                    Some(value) => out.push(match keyword {
                        "min" => Constraint::Min {
                            keyword: ConstraintKeyword::Min,
                            value,
                        },
                        "max" => Constraint::Max {
                            keyword: ConstraintKeyword::Max,
                            value,
                        },
                        "exclusiveMin" => Constraint::ExclusiveMin {
                            keyword: ConstraintKeyword::ExclusiveMin,
                            value,
                        },
                        _ => Constraint::ExclusiveMax {
                            keyword: ConstraintKeyword::ExclusiveMax,
                            value,
                        },
                    }),
                    None => bad_value(diagnostics),
                }
            }
            ("minLength", Some(v)) => match v.parse::<u64>() {
                Ok(n) => out.push(Constraint::MinLength {
                    keyword: ConstraintKeyword::MinLength,
                    value: n,
                }),
                Err(_) => unknown(diagnostics),
            },
            ("maxLength", Some(v)) => match v.parse::<u64>() {
                Ok(n) => out.push(Constraint::MaxLength {
                    keyword: ConstraintKeyword::MaxLength,
                    value: n,
                }),
                Err(_) => unknown(diagnostics),
            },
            ("pattern", Some(v)) => {
                let v = v.trim();
                match (v.strip_prefix('/'), v.rfind('/')) {
                    (Some(_), Some(last)) if last > 0 => out.push(Constraint::Pattern {
                        keyword: ConstraintKeyword::Pattern,
                        regex: v[1..last].to_string(),
                        dialect: "ecma-262".to_string(),
                    }),
                    // `pattern` is in the closed set; it is the value that is not
                    // in the form the cell reads: the regex between slashes.
                    _ => diagnostics.push(err(
                        "semantic.invalid-constraint-value",
                        line,
                        format!(
                            "constraint {item:?} has no usable value: write the regex between \
                             slashes, as `pattern: /<regex>/`"
                        ),
                    )),
                }
            }
            ("enumValues", Some(v)) => {
                let values: Vec<Option<NumericConstraintValue>> =
                    v.split('|').map(|s| number_or_string(s.trim())).collect();
                if v.trim().is_empty() || v.contains(' ') || values.iter().any(Option::is_none) {
                    bad_value(diagnostics);
                } else {
                    out.push(Constraint::EnumValues {
                        keyword: ConstraintKeyword::EnumValues,
                        values: values.into_iter().flatten().map(Into::into).collect(),
                    });
                }
            }
            ("format", Some(v)) => {
                if v.contains(':') && !v.contains(' ') {
                    out.push(Constraint::Format {
                        keyword: ConstraintKeyword::Format,
                        name: v.to_string(),
                    });
                } else {
                    unknown(diagnostics);
                }
            }
            _ => unknown(diagnostics),
        }
    }
    (out, identity, nullable)
}

/// Semantic-core reader rules carried into extraction (FR-070 Behavior).
fn reader_rules(fields: &[FieldDecl], lines: &[usize], diagnostics: &mut Vec<SemanticDiagnostic>) {
    // `lines[i]` is the source line of `fields[i]`.
    let line_of = |i: usize| lines.get(i).copied().unwrap_or(0);
    let mut seen: Vec<&str> = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        if seen.contains(&field.name.as_str()) {
            diagnostics.push(err(
                "agent-ix.semantic-core.DUPLICATE_NAME",
                line_of(i),
                format!("field {} is declared twice", field.name),
            ));
        }
        seen.push(&field.name);
        let m = field.type_ref.multiplicity.clone().unwrap_or_default();
        if field.identity == Some(true) {
            if !m.is_single() {
                diagnostics.push(err(
                    "agent-ix.semantic-core.IDENTITY_NOT_SINGLE",
                    line_of(i),
                    format!("identity field {} must be 1..1", field.name),
                ));
            }
            if field.type_ref.target.as_str() == "JsonObject" {
                diagnostics.push(err(
                    "agent-ix.semantic-core.IDENTITY_ON_JSON_OBJECT",
                    line_of(i),
                    format!("identity field {} cannot be a JsonObject", field.name),
                ));
            }
        }
    }
}

/// Every produced entry validates against the vendored `FieldDecl.json`; a
/// failure is an engine defect, reported and never dropped.
fn validate_decls(fields: &[FieldDecl], diagnostics: &mut Vec<SemanticDiagnostic>) {
    if fields.is_empty() {
        return;
    }
    let validator = field_decl_validator();
    for field in fields {
        let value = serde_json::to_value(field).unwrap_or(Value::Null);
        if !validator.is_valid(&value) {
            diagnostics.push(err(
                "semantic.internal-invalid-decl",
                0,
                format!("produced FieldDecl for {} does not validate against FieldDecl.json (engine defect)", field.name),
            ));
        }
    }
}

pub(crate) fn field_decl_validator() -> Validator {
    let semantic_core = super::embedded::embedded_semantic_core_version();
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("https://schemas.agent-ix.org/agent-ix/quire-rs/{semantic_core}/FieldDeclGate.json"),
        "$ref": format!("https://schemas.agent-ix.org/semantic-core/{semantic_core}/FieldDecl.json")
    });
    compile_module_schema(
        &schema,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/quire-rs/",
    )
    .expect("the embedded FieldDecl.json compiles")
}

#[cfg(test)]
mod tests {
    use super::*;

    // PLAT-202: a multi-valued enumValues is never silently shortened or split
    // into per-member "keywords".
    #[test]
    fn plat202_pipe_form_keeps_every_member_in_order() {
        let mut d = Vec::new();
        let (c, _, _) = map_constraints("enumValues: low|medium|high|unknown, nonEmpty", 1, &mut d);
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(c.len(), 2);
        match &c[0] {
            Constraint::EnumValues { values, .. } => assert_eq!(values.len(), 4),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn plat202_comma_and_bracket_forms_are_refused_once() {
        for cell in [
            "enumValues: low, medium, high",
            "enumValues: [low, medium, high]",
            "enumValues: [low]",
        ] {
            let mut d = Vec::new();
            let (c, _, _) = map_constraints(cell, 7, &mut d);
            assert!(c.is_empty(), "{cell}: {c:?}");
            assert_eq!(d.len(), 1, "{cell}: {d:?}");
            assert_eq!(d[0].code, "semantic.invalid-constraint-value");
            assert!(d[0].message.contains("`|`"), "{}", d[0].message);
        }
    }

    #[test]
    fn plat202_following_constraint_after_a_refused_enum_still_reads() {
        let mut d = Vec::new();
        let (c, _, _) = map_constraints("enumValues: a, b, nonEmpty", 1, &mut d);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(c.len(), 1);
    }
}
