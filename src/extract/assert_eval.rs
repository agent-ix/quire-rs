//! Assert-facet evaluation (FR-033 + FR-034) in the *asserting posture*.
//!
//! `validate_document` (FR-032) runs a locator's optional `assert:`
//! facet against a parsed document. Each check that fails produces an
//! [`AssertFailure`] carrying a `reason` (`assert` for structural
//! mismatches, or a missing-`{field}` interpolation failure) plus a
//! human message and the 0-based body line of the located section (when
//! known) so the caller can build a line-numbered diagnostic.
//!
//! This module is pure over a [`QuireDocument`] and the document's
//! frontmatter; it does no IO and never panics. The extractor
//! (`crate::extract::extract`) never calls it — `assert` is ignored on
//! the extract path (FR-033-AC-6).

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use regex::Regex;
use serde_json::{Map, Value};

use crate::ast::QuireDocument;
use crate::extract::interpolate::interpolate;
use crate::extract::key_product;
use crate::extract::locator::{
    select_tables, ColumnRef, LocatorAssert, LocatorKind, LocatorPrimitive,
};
use crate::query::{
    parse_bullet_list, section as q_section, sections as q_sections, sections_named, tables_under,
    LocatedTable,
};

/// Why an assert check failed. Maps onto `validate_document`'s reason
/// vocabulary: `assert` for a structural mismatch, `unresolved-field`
/// for a missing `{field}` interpolation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssertReason {
    /// A structural assertion (`level`, `columns`, `min_rows`, `max_rows`,
    /// `min_items`, `id_pattern`, `matches`) did not hold.
    Assert,
    /// A `{field}` token referenced a frontmatter key that is absent
    /// (FR-034-AC-2).
    UnresolvedField,
    /// A `table_row` data row has more or fewer cells than the header
    /// (FR-033-AC-17).
    RowWidth,
}

/// One failed assert check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssertFailure {
    pub reason: AssertReason,
    pub message: String,
    /// 0-based body line. For a **row-scoped** failure this is the offending
    /// row's own line (FR-033-AC-16, CR-097); for a table-scoped one it is the
    /// located section's start line, as before.
    pub line: Option<usize>,
    /// The offending row's id, when the assert declares an `id_column` and the
    /// failure is about one row (FR-033-AC-16, CR-097).
    ///
    /// Without it, a per-cell failure named neither the row it came from nor a
    /// line that distinguished it: measured on `agent-ix/filament-ide-rs`, 496
    /// `[assert]` findings shared **one distinct line per document** and 15
    /// carried a row id anywhere, so two byte-identical strings at one locus
    /// were the whole report for two different rows.
    pub row_id: Option<String>,
    /// 1-based **document** line (frontmatter counted) of the located value a
    /// value-scoped assert (`choices`, `matches`, scalar `id_pattern`) failed
    /// on: the same number [`crate::extract::locator::eval_located`] exposes
    /// for that value (FR-033-AC-18). When set it takes precedence over
    /// [`line`](Self::line), which is body-relative and cannot name a
    /// frontmatter line.
    pub doc_line: Option<usize>,
}

impl AssertFailure {
    /// A structural mismatch at a body line.
    fn of(message: String, line: Option<usize>) -> Self {
        Self {
            reason: AssertReason::Assert,
            message,
            line,
            row_id: None,
            doc_line: None,
        }
    }
}

/// Evaluate `assert` for `primitive` against `doc`. Returns every failed
/// check (empty = all asserts hold). `frontmatter` supplies `{field}`
/// interpolation values (FR-034).
pub fn evaluate_assert(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    assert: &LocatorAssert,
    frontmatter: Option<&Map<String, Value>>,
) -> Vec<AssertFailure> {
    if assert.is_empty() {
        return Vec::new();
    }
    let mut failures = Vec::new();

    // `level` — required heading level of the located section.
    if let Some(level) = assert.level {
        check_level(doc, primitive, level, &mut failures);
    }

    // Table asserts — `columns`, `min_rows`, `id_column` + `id_pattern`.
    if matches!(primitive.kind(), LocatorKind::TableRow) {
        check_table(doc, primitive, assert, frontmatter, &mut failures);
    }

    // `min_items` — list length.
    if let Some(min_items) = assert.min_items {
        check_min_items(doc, primitive, min_items, &mut failures);
    }

    // `id_pattern` without `id_column` — apply to located scalar values
    // (heading text / section / frontmatter / list items).
    if assert.id_pattern.is_some()
        && assert.id_column.is_none()
        && !matches!(primitive.kind(), LocatorKind::TableRow)
    {
        check_value_pattern(doc, primitive, assert, frontmatter, &mut failures);
    }

    // `matches` — the located content must match a regex. Unlike the
    // required/content_status checks, a locator that resolves to NO values
    // (missing/empty section) does NOT fire here — absence is caught
    // elsewhere (FR-033).
    if assert.matches.is_some() {
        check_content_matches(doc, primitive, assert, frontmatter, &mut failures);
    }

    // `choices` — the located scalar value must be one of a fixed set
    // (CR-010). Like `matches`, a locator that resolves to no values does
    // NOT fire. Table columns use `column_choices` (handled in `check_table`).
    if assert.choices.is_some() && !matches!(primitive.kind(), LocatorKind::TableRow) {
        check_value_choices(doc, primitive, assert, &mut failures);
    }

    failures
}

fn located_section_name(primitive: &LocatorPrimitive) -> Option<String> {
    match primitive {
        LocatorPrimitive::SectionBody { after_heading, .. } => Some(after_heading.clone()),
        LocatorPrimitive::TableRow { under_section, .. }
        | LocatorPrimitive::ListItem { under_section, .. } => under_section.clone(),
        _ => None,
    }
}

fn check_level(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    level: u8,
    failures: &mut Vec<AssertFailure>,
) {
    // The section the locator addresses by name. For `heading` with a
    // `level` already set, this is a no-op (the locator selects by level
    // and the assert just confirms it).
    let target = match primitive {
        LocatorPrimitive::SectionBody { after_heading, .. } => q_section(doc, after_heading),
        LocatorPrimitive::Heading { path: Some(p), .. } => {
            p.last().and_then(|name| q_section(doc, name))
        }
        LocatorPrimitive::Heading { level: Some(_), .. } => {
            // Heading-by-level: confirm at least one section exists at
            // the asserted level.
            let any = q_sections(doc, Some(level)).into_iter().next();
            if any.is_none() {
                failures.push(AssertFailure {
                    reason: AssertReason::Assert,
                    message: format!("no heading found at asserted level {level}"),
                    line: None,
                    row_id: None,
                    doc_line: None,
                });
            }
            return;
        }
        _ => None,
    };
    match target {
        Some(s) if s.level == level => {}
        Some(s) => failures.push(AssertFailure {
            reason: AssertReason::Assert,
            message: format!(
                "section '{}' is level {} but assert requires level {level}",
                s.heading, s.level
            ),
            line: Some(s.start_line),
            row_id: None,
            doc_line: None,
        }),
        None => failures.push(AssertFailure {
            reason: AssertReason::Assert,
            message: format!("section not found for level assert (required level {level})"),
            line: None,
            row_id: None,
            doc_line: None,
        }),
    }
}

/// The line a finding about a whole table names: the heading of its section
/// while the locator has one table there, the header of the table otherwise.
fn table_line(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    table: &LocatedTable,
    is_only_table: bool,
) -> usize {
    if !is_only_table {
        return table.header_line;
    }
    let sections = match located_section_name(primitive) {
        Some(name) => sections_named(doc, &name),
        None => doc.sections.iter().collect(),
    };
    sections
        .iter()
        .rev()
        .map(|section| section.start_line)
        .find(|start| *start < table.header_line)
        .unwrap_or(table.header_line)
}

/// The offending row's identity, as the declared `id_column` cell.
///
/// `None` when the assert declares no `id_column` or the table has no such
/// header — the engine names the row by what the contract said identifies it,
/// and guesses nothing when the contract said nothing.
fn row_identity(table: &LocatedTable, assert: &LocatorAssert, row: &[String]) -> Option<String> {
    let col = assert.id_column.as_deref()?;
    let idx = table.column(col)?;
    let cell = row.get(idx)?.trim();
    (!cell.is_empty()).then(|| cell.to_string())
}

fn check_table(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    assert: &LocatorAssert,
    frontmatter: Option<&Map<String, Value>>,
    failures: &mut Vec<AssertFailure>,
) {
    let LocatorPrimitive::TableRow {
        under_section,
        column,
        ..
    } = primitive
    else {
        return;
    };
    let selected = select_tables(doc, under_section.as_deref(), column.as_ref(), Some(assert));
    // Each table with the line of a finding about the whole table.
    let tables: Vec<(&LocatedTable, usize)> = selected
        .iter()
        .map(|table| {
            (
                table,
                table_line(doc, primitive, table, selected.len() == 1),
            )
        })
        .collect();
    let Some(&(_, line)) = tables.first() else {
        // Surface a single failure per declared table assert so the
        // missing table is reported (not silently passing).
        if assert.columns.is_some()
            || assert.min_rows.is_some()
            || assert.max_rows.is_some()
            || assert.id_pattern.is_some()
            || assert.column_choices.is_some()
            || assert.column_patterns.is_some()
            || assert.key_product.is_some()
        {
            failures.push(AssertFailure::of(
                "table not found for table_row assert".to_string(),
                None,
            ));
        }
        return;
    };

    if let Some(columns) = &assert.columns {
        for (table, line) in &tables {
            check_columns(table, assert, columns, *line, failures);
        }
    }

    let row_count: usize = selected.iter().map(|table| table.table.rows.len()).sum();
    if let Some(min_rows) = assert.min_rows.filter(|min| row_count < *min) {
        failures.push(AssertFailure::of(
            format!("table has {row_count} data row(s) but assert requires at least {min_rows}"),
            Some(line),
        ));
    }
    if let Some(max_rows) = assert.max_rows.filter(|max| row_count > *max) {
        failures.push(AssertFailure::of(
            format!("table has {row_count} data row(s) but assert allows at most {max_rows}"),
            Some(line),
        ));
    }

    if let Some(id_pattern) = &assert.id_pattern {
        let re = match resolve_regex(id_pattern, frontmatter) {
            Ok(re) => re,
            Err(failure) => {
                failures.push(failure);
                return;
            }
        };
        let mut is_readable = true;
        for (table, line) in &tables {
            is_readable &= check_ids(table, assert, column.as_ref(), &re, *line, failures);
        }
        if !is_readable {
            return;
        }
    }

    // A column declared optional (CR-023) and genuinely absent is not a
    // per-value failure: `column_choices`/`column_patterns` describe what the
    // cells must look like *if authored*, and reporting "column not found" for
    // one the contract just said may be omitted would make `optional_columns`
    // useless on exactly the contracts that need it. An optional column that
    // IS present is checked like any other.
    let declared_optional = assert.optional_columns.as_deref().unwrap_or(&[]);
    let omitted_optional = |table: &LocatedTable, col: &str| {
        declared_optional.iter().any(|o| o == col) && table.column(col).is_none()
    };

    // Per-column enum constraints (CR-010): every data cell in the named
    // column must be one of the listed values (trimmed, exact match).
    for (col, allowed) in assert.column_choices.iter().flatten() {
        for (table, line) in &tables {
            if !omitted_optional(table, col) {
                check_table_column_choices(table, assert, col, allowed, *line, failures);
            }
        }
    }

    // Per-column regex constraints (CR-010): every data cell in the named
    // column must match the (interpolated) pattern.
    for (col, pattern) in assert.column_patterns.iter().flatten() {
        if tables.iter().all(|(table, _)| omitted_optional(table, col)) {
            continue;
        }
        let re = match resolve_regex(pattern, frontmatter) {
            Ok(re) => re,
            Err(failure) => {
                failures.push(failure);
                continue;
            }
        };
        for (table, line) in &tables {
            if !omitted_optional(table, col) {
                check_table_column_pattern(table, assert, col, &re, *line, failures);
            }
        }
    }

    if let Some(product) = &assert.key_product {
        for finding in key_product::evaluate(doc, &selected, product) {
            let place = finding
                .row
                .and_then(|(table, row)| Some((selected.get(table)?, row)));
            failures.push(AssertFailure {
                row_id: place.and_then(|(table, row)| {
                    row_identity(table, assert, table.table.rows.get(row)?)
                }),
                ..AssertFailure::of(
                    finding.message,
                    place
                        .and_then(|(table, row)| table.row_lines.get(row).copied())
                        .or(Some(line)),
                )
            });
        }
    }
}

/// The tables of a section that no locator of `locators` reads although they
/// have a row that no read table has (FR-033-AC-24), one failure for each.
///
/// A row is known by its cell in the `id_column` of the locator or, without
/// one, in the first asserted column. A table without that column, and one
/// that only names rows that are read, is a legend and is passed over.
#[implements("FR-033-AC-24")]
pub(crate) fn unread_tables<'l>(
    doc: &QuireDocument,
    locators: impl Iterator<Item = &'l LocatorPrimitive>,
) -> Vec<AssertFailure> {
    let mut by_section: BTreeMap<&str, Vec<&LocatorAssert>> = BTreeMap::new();
    for locator in locators {
        let LocatorPrimitive::TableRow {
            under_section: Some(section),
            assert: Some(assert),
            ..
        } = locator
        else {
            continue;
        };
        if assert.columns.is_some() {
            by_section.entry(section).or_default().push(assert);
        }
    }
    let mut failures = Vec::new();
    for (section, asserts) in by_section {
        let tables = tables_under(doc, section);
        let conforms = |table: &LocatedTable, assert: &LocatorAssert| {
            let columns = assert.columns.as_deref().unwrap_or(&[]);
            let optional = assert.optional_columns.as_deref().unwrap_or(&[]);
            headers_conform(&table.table.headers, columns, optional)
        };
        for (at, table) in tables.iter().enumerate() {
            if asserts.iter().any(|assert| conforms(table, assert)) {
                continue;
            }
            // The first table is asserted itself when no table conforms.
            let unread = asserts
                .iter()
                .filter(|assert| at > 0 || tables.iter().any(|table| conforms(table, assert)))
                .find_map(|assert| {
                    let read = tables.iter().filter(|table| conforms(table, assert));
                    unread_row(table, read, assert, doc.frontmatter.as_ref())
                        .map(|row| (*assert, row))
                });
            let Some((assert, (row, line))) = unread else {
                continue;
            };
            failures.push(AssertFailure::of(
                format!(
                    "table columns {:?} do not match asserted columns {:?}, so the row '{row}' is \
                     not read",
                    table.table.headers,
                    assert.columns.as_deref().unwrap_or(&[]),
                ),
                Some(line),
            ));
        }
    }
    failures
}

/// The first row of `table` that no table of `read` has, with its line.
fn unread_row<'t>(
    table: &'t LocatedTable,
    read: impl Iterator<Item = &'t LocatedTable>,
    assert: &LocatorAssert,
    frontmatter: Option<&Map<String, Value>>,
) -> Option<(&'t str, usize)> {
    fn keys<'a>(table: &'a LocatedTable, column: &str) -> Vec<(&'a str, usize)> {
        table.column(column).map_or_else(Vec::new, |index| {
            table
                .rows()
                .map(|(row, line)| (row[index].trim(), line))
                .collect()
        })
    }
    let column = match &assert.id_column {
        Some(column) => column,
        None => assert.columns.as_ref()?.first()?,
    };
    // A pattern that does not resolve is reported by the id check itself.
    let pattern = match &assert.id_pattern {
        Some(pattern) => Some(resolve_regex(pattern, frontmatter).ok()?),
        None => None,
    };
    let known: Vec<&str> = read
        .flat_map(|table| keys(table, column))
        .map(|(key, _)| key)
        .collect();
    keys(table, column).into_iter().find(|(key, _)| {
        !key.is_empty()
            && !known.contains(key)
            && pattern.as_ref().is_none_or(|pattern| pattern.is_match(key))
    })
}

/// The header against the asserted columns and, when it conforms, the width of
/// each row against the header.
fn check_columns(
    table: &LocatedTable,
    assert: &LocatorAssert,
    columns: &[String],
    line: usize,
    failures: &mut Vec<AssertFailure>,
) {
    let headers = &table.table.headers;
    let optional = assert.optional_columns.as_deref().unwrap_or(&[]);
    if !headers_conform(headers, columns, optional) {
        let message = if optional.is_empty() {
            format!("table columns {headers:?} do not match asserted columns {columns:?}")
        } else {
            format!(
                "table columns {headers:?} do not match asserted columns {columns:?} \
                 (optional: {optional:?})"
            )
        };
        failures.push(AssertFailure::of(message, Some(line)));
        return;
    }
    for ((row, row_line), width) in table.rows().zip(&table.row_widths) {
        if *width != headers.len() {
            failures.push(AssertFailure {
                reason: AssertReason::RowWidth,
                row_id: row_identity(table, assert, row),
                ..AssertFailure::of(
                    format!(
                        "table row has {width} cell(s) but the header declares {}",
                        headers.len()
                    ),
                    Some(row_line),
                )
            });
        }
    }
}

/// The id cells of one table against the pattern. `false` when the table does
/// not have the id column.
fn check_ids(
    table: &LocatedTable,
    assert: &LocatorAssert,
    column: Option<&ColumnRef>,
    re: &Regex,
    line: usize,
    failures: &mut Vec<AssertFailure>,
) -> bool {
    let index = match (&assert.id_column, column) {
        (Some(name), _) => table.column(name),
        // Fall back to a `column` projection on the locator, else column 0.
        (None, Some(ColumnRef::Name(name))) => table.column(name),
        (None, Some(ColumnRef::Index(n))) => n.checked_sub(1),
        (None, None) => Some(0),
    };
    let Some(index) = index else {
        failures.push(AssertFailure::of(
            format!(
                "id_column {:?} not found in table headers {:?}",
                assert.id_column, table.table.headers
            ),
            Some(line),
        ));
        return false;
    };
    for (row, row_line) in table.rows() {
        let cell = row.get(index).map_or("", String::as_str);
        if !re.is_match(cell) {
            // The id itself is the offending cell, so a row id beside it would
            // read as two facts.
            failures.push(AssertFailure::of(
                format!("id cell '{cell}' does not match pattern /{}/", re.as_str()),
                Some(row_line),
            ));
        }
    }
    true
}

/// Resolve a named table column to its index, pushing a "column not found"
/// failure when absent (CR-010).
fn table_column_index(
    table: &LocatedTable,
    col: &str,
    line: usize,
    failures: &mut Vec<AssertFailure>,
) -> Option<usize> {
    let index = table.column(col);
    if index.is_none() {
        failures.push(AssertFailure::of(
            format!(
                "column '{col}' not found in table headers {:?}",
                table.table.headers
            ),
            Some(line),
        ));
    }
    index
}

fn check_table_column_choices(
    table: &LocatedTable,
    assert: &LocatorAssert,
    col: &str,
    allowed: &[String],
    line: usize,
    failures: &mut Vec<AssertFailure>,
) {
    let Some(idx) = table_column_index(table, col, line, failures) else {
        return;
    };
    for (row, row_line) in table.rows() {
        let cell = row.get(idx).map(|s| s.trim()).unwrap_or("");
        if !allowed.iter().any(|a| a == cell) {
            failures.push(AssertFailure {
                reason: AssertReason::Assert,
                message: format!("column '{col}' cell '{cell}' is not one of {allowed:?}"),
                line: Some(row_line),
                row_id: row_identity(table, assert, row),
                doc_line: None,
            });
        }
    }
}

fn check_table_column_pattern(
    table: &LocatedTable,
    assert: &LocatorAssert,
    col: &str,
    re: &Regex,
    line: usize,
    failures: &mut Vec<AssertFailure>,
) {
    let Some(idx) = table_column_index(table, col, line, failures) else {
        return;
    };
    for (row, row_line) in table.rows() {
        let cell = row.get(idx).map(String::as_str).unwrap_or("");
        if !re.is_match(cell) {
            failures.push(AssertFailure {
                reason: AssertReason::Assert,
                message: format!(
                    "column '{col}' cell '{cell}' does not match pattern /{}/",
                    re.as_str()
                ),
                line: Some(row_line),
                row_id: row_identity(table, assert, row),
                doc_line: None,
            });
        }
    }
}

/// `choices` — the located scalar value(s) must each be one of a fixed set
/// (CR-010). A locator that resolves to no values does not fire.
fn check_value_choices(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    assert: &LocatorAssert,
    failures: &mut Vec<AssertFailure>,
) {
    let Some(choices) = &assert.choices else {
        return;
    };
    let line = located_section_name(primitive)
        .and_then(|name| q_section(doc, &name).map(|s| s.start_line));
    for located in &crate::extract::locator::eval_located(doc, primitive) {
        if let Some(s) = located.value.as_str() {
            let value = s.trim();
            if !choices.iter().any(|c| c == value) {
                failures.push(AssertFailure {
                    reason: AssertReason::Assert,
                    message: format!("value '{value}' is not one of {choices:?}"),
                    line,
                    row_id: None,
                    doc_line: located.line,
                });
            }
        }
    }
}

fn check_min_items(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    min_items: usize,
    failures: &mut Vec<AssertFailure>,
) {
    let (content, line) = match located_section_name(primitive) {
        Some(name) => match q_section(doc, &name) {
            Some(s) => (s.content.clone(), Some(s.start_line)),
            None => {
                failures.push(AssertFailure {
                    reason: AssertReason::Assert,
                    message: format!("section '{name}' not found for min_items assert"),
                    line: None,
                    row_id: None,
                    doc_line: None,
                });
                return;
            }
        },
        None => (
            doc.sections
                .iter()
                .map(|s| s.content.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            None,
        ),
    };
    let count = parse_bullet_list(&content, None).len();
    if count < min_items {
        failures.push(AssertFailure {
            reason: AssertReason::Assert,
            message: format!("list has {count} item(s) but assert requires at least {min_items}"),
            line,
            row_id: None,
            doc_line: None,
        });
    }
}

fn check_value_pattern(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    assert: &LocatorAssert,
    frontmatter: Option<&Map<String, Value>>,
    failures: &mut Vec<AssertFailure>,
) {
    let Some(pattern) = &assert.id_pattern else {
        return;
    };
    let re = match resolve_regex(pattern, frontmatter) {
        Ok(re) => re,
        Err(failure) => {
            failures.push(failure);
            return;
        }
    };
    for located in &crate::extract::locator::eval_located(doc, primitive) {
        if let Some(s) = located.value.as_str() {
            if !re.is_match(s) {
                failures.push(AssertFailure {
                    reason: AssertReason::Assert,
                    message: format!("value '{s}' does not match pattern /{}/", re.as_str()),
                    line: None,
                    row_id: None,
                    doc_line: located.line,
                });
            }
        }
    }
}

fn check_content_matches(
    doc: &QuireDocument,
    primitive: &LocatorPrimitive,
    assert: &LocatorAssert,
    frontmatter: Option<&Map<String, Value>>,
    failures: &mut Vec<AssertFailure>,
) {
    let Some(pattern) = &assert.matches else {
        return;
    };
    let re = match resolve_regex(pattern, frontmatter) {
        Ok(re) => re,
        Err(failure) => {
            failures.push(failure);
            return;
        }
    };
    // A locator that resolves to no values (missing/empty section) does not
    // fire `matches` — that absence is the required/content_status path's
    // job, not this one (FR-033).
    let line = located_section_name(primitive)
        .and_then(|name| q_section(doc, &name).map(|s| s.start_line));
    for located in &crate::extract::locator::eval_located(doc, primitive) {
        if let Some(s) = located.value.as_str() {
            if !re.is_match(s) {
                failures.push(AssertFailure {
                    reason: AssertReason::Assert,
                    message: format!(
                        "section content does not match required pattern /{}/",
                        re.as_str()
                    ),
                    line,
                    row_id: None,
                    doc_line: located.line,
                });
            }
        }
    }
}

/// Interpolate `{field}` tokens (FR-034), then compile the regex. An
/// unresolved field returns an `UnresolvedField` failure; an invalid
/// regex returns an `Assert` failure.
fn resolve_regex(
    pattern: &str,
    frontmatter: Option<&Map<String, Value>>,
) -> Result<Regex, AssertFailure> {
    let resolved = interpolate(pattern, frontmatter).map_err(|e| AssertFailure {
        reason: AssertReason::UnresolvedField,
        message: format!(
            "assert pattern references absent frontmatter field '{}'",
            e.field
        ),
        line: None,
        row_id: None,
        doc_line: None,
    })?;
    Regex::new(&resolved).map_err(|e| AssertFailure {
        reason: AssertReason::Assert,
        message: format!("assert pattern is not a valid regex: {e}"),
        line: None,
        row_id: None,
        doc_line: None,
    })
}

/// Whether table `headers` satisfy a `table_row` assert's `columns` and
/// `optional_columns` (CR-023): the headers are an ordered subsequence of
/// `columns` containing every column not declared optional. With no optional
/// columns this is exact equality.
pub(crate) fn headers_conform<H: AsRef<str>>(
    headers: &[H],
    columns: &[String],
    optional: &[String],
) -> bool {
    let mut remaining = headers.iter().map(AsRef::as_ref).peekable();
    for want in columns {
        if remaining.peek() == Some(&want.as_str()) {
            remaining.next();
        } else if !optional.iter().any(|o| o == want) {
            return false;
        }
    }
    remaining.next().is_none()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::parser::parse_document;
    use ix_trace_rs::trace;

    fn prim(yaml: &str) -> LocatorPrimitive {
        serde_yaml::from_str(yaml).expect("parse locator")
    }

    #[trace("FR-033-AC-17")]
    // a conforming header does not excuse a short or long row.
    #[test]
    fn tc1991_row_width_must_match_the_header() {
        let ragged = parse_document(concat!(
            "## T\n",
            "| ID | Type |\n",
            "| - | - |\n",
            "| A-1 | Unit |\n",
            "| A-2 |\n",
            "| A-3 | Unit | extra |\n",
        ));
        let p = prim(concat!(
            "from: table_row\n",
            "under_section: T\n",
            "assert:\n",
            "  id_column: ID\n",
            "  columns: [ID, Type]\n",
        ));
        let a = p.assert().unwrap().clone();
        let fails = evaluate_assert(&ragged, &p, &a, None);
        assert_eq!(fails.len(), 2, "{fails:?}");
        assert!(fails.iter().all(|f| f.reason == AssertReason::RowWidth));
        let ids: Vec<Option<&str>> = fails.iter().map(|f| f.row_id.as_deref()).collect();
        assert_eq!(ids, vec![Some("A-2"), Some("A-3")]);
        let lines: Vec<Option<usize>> = fails.iter().map(|f| f.line).collect();
        assert_eq!(lines, vec![Some(4), Some(5)]);

        // Control: a uniform table fires nothing.
        let ok = parse_document("## T\n| ID | Type |\n| - | - |\n| A-1 | Unit |\n");
        assert!(evaluate_assert(&ok, &p, &a, None).is_empty());

        // An escaped pipe is cell text, and an empty trailing cell still
        // counts: neither row is the wrong width.
        let edge = parse_document(concat!(
            "## T\n| ID | Type |\n| - | - |\n",
            "| A-1 | Unit \\| Int |\n",
            "| A-2 | |\n",
        ));
        assert!(evaluate_assert(&edge, &p, &a, None).is_empty());
    }

    #[trace("FR-033-AC-16")]
    // a row-scoped failure names the row and its (CR-097)
    // own line; a table-scoped one keeps the section line and names no row.
    #[test]
    fn tc991_row_scoped_failures_carry_the_row_and_its_line() {
        // Two rows failing the same check. Before CR-097 these were two
        // byte-identical findings at one line — the whole report for two
        // different rows.
        let doc = parse_document(concat!(
            "## T\n",
            "| Test ID | Type |\n",
            "| - | - |\n",
            "| TC-001 | Unit |\n",
            "| TC-002 | Inspection |\n",
            "| TC-003 | Analysis |\n",
        ));
        let choices = prim(concat!(
            "from: table_row\n",
            "under_section: T\n",
            "assert:\n",
            "  id_column: Test ID\n",
            "  column_choices:\n",
            "    Type: [Unit]\n",
        ));
        let a = choices.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &choices, &a, None);
        assert_eq!(fails.len(), 2, "{fails:?}");

        let ids: Vec<Option<&str>> = fails.iter().map(|f| f.row_id.as_deref()).collect();
        assert_eq!(ids, vec![Some("TC-002"), Some("TC-003")]);

        // The ABSOLUTE body line of each offending row, not merely distinct
        // ones in order (#254). The original assertion here was `lines[0] <
        // lines[1]`, which every off-by-N satisfies — and one shipped: these
        // pointed at the row above, which on a markdown table is the
        // `|---|---|` separator. A relative assertion cannot catch a
        // translation, and FR-033-AC-16 asks for the row's OWN line.
        //
        // Body lines, 0-based: 0 `## T`, 1 header, 2 separator, 3 TC-001,
        // 4 TC-002, 5 TC-003. The two failing rows are TC-002 and TC-003.
        let lines: Vec<Option<usize>> = fails.iter().map(|f| f.line).collect();
        assert_eq!(
            lines,
            vec![Some(4), Some(5)],
            "each row reports its own body line, not the one above it"
        );
        // …and the two findings are no longer equal field for field.
        assert_ne!(fails[0], fails[1]);

        // `column_patterns` is the same shape.
        let patterns = prim(concat!(
            "from: table_row\n",
            "under_section: T\n",
            "assert:\n",
            "  id_column: Test ID\n",
            "  column_patterns:\n",
            "    Type: '^Unit$'\n",
        ));
        let a = patterns.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &patterns, &a, None);
        assert_eq!(
            fails
                .iter()
                .map(|f| f.row_id.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("TC-002"), Some("TC-003")]
        );

        // A table-scoped failure keeps the section line and names no row:
        // `min_rows` is about the table, not about any row in it.
        let empty = parse_document(concat!("## T\n", "| Test ID | Type |\n", "| - | - |\n",));
        let rows = prim(concat!(
            "from: table_row\n",
            "under_section: T\n",
            "assert:\n",
            "  id_column: Test ID\n",
            "  min_rows: 1\n",
        ));
        let a = rows.assert().unwrap().clone();
        let fails = evaluate_assert(&empty, &rows, &a, None);
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].row_id, None);

        // No `id_column` declared: the row line still lands, and no id is
        // guessed from the first cell.
        let undeclared = prim(concat!(
            "from: table_row\n",
            "under_section: T\n",
            "assert:\n",
            "  column_choices:\n",
            "    Type: [Unit]\n",
        ));
        let a = undeclared.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &undeclared, &a, None);
        assert_eq!(fails.len(), 2);
        assert!(fails.iter().all(|f| f.row_id.is_none()));
        assert_eq!(
            fails.iter().map(|f| f.line).collect::<Vec<_>>(),
            vec![Some(4), Some(5)]
        );
    }

    #[trace("FR-033-AC-16")]
    // #254: the whole-document line a row-scoped assert reports, through the
    // real `validate_document` path with frontmatter present, and it agrees
    // with what the coverage path reports for the same row.
    #[test]
    fn tc1005_row_assert_line_is_the_offending_row_in_the_whole_document() {
        // The shape that exposed the defect: a TestMatrix with frontmatter, so
        // the finding's line is the sum of the frontmatter offset, the section
        // start, the heading line and the 1-based conversion. Every one of
        // those has to be right, and only a whole-document assertion checks
        // them together — the in-crate `evaluate_assert` tests above see body
        // lines and cannot see the frontmatter term at all.
        //
        //  1  ---
        //  2  id: TM-001
        //  3  type: TestMatrix
        //  4  ---
        //  5
        //  6  ## Test Cases
        //  7
        //  8  | ID | Traces To | Type | Status |
        //  9  |----|-----------|------|--------|
        // 10  | TC-001 | FR-001-AC-1 | Demonstration | ✅ |
        //
        // Line 9 is the separator and carries no data; line 10 is the cell the
        // check is about. Reporting 9 is what shipped.
        const MANIFEST: &str = concat!(
            "name: row-line-mod\n",
            "artifact_types:\n",
            "- name: TestMatrix\n",
            "  body_extraction:\n",
            "    yield_pattern:\n",
            "      match:\n",
            "        test_cases:\n",
            "          from: table_row\n",
            "          under_section: Test Cases\n",
            "          required: true\n",
            "          multiple: true\n",
            "          assert:\n",
            "            id_column: ID\n",
            "            column_choices:\n",
            "              Type: [Unit, Integration, Inspection]\n",
        );
        let registry = crate::Registry::from_inline_parts(MANIFEST.as_bytes(), &BTreeMap::new())
            .expect("inline module loads");
        let archetype = registry.archetype("TestMatrix").expect("TestMatrix");

        let doc = concat!(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n",
            "## Test Cases\n\n",
            "| ID | Traces To | Type | Status |\n",
            "|----|-----------|------|--------|\n",
            "| TC-001 | FR-001-AC-1 | Demonstration | ✅ |\n",
        )
        .to_string();

        let result = crate::validate_document(archetype, &doc);
        let asserts: Vec<_> = result
            .errors
            .iter()
            .filter(|e| e.reason == crate::ValidationReason::Assert)
            .collect();
        assert_eq!(asserts.len(), 1, "{:?}", result.errors);
        assert_eq!(
            asserts[0].line,
            Some(10),
            "the finding must name the row carrying `Demonstration`, not the \
             separator above it: {:?}",
            asserts[0]
        );

        // The control: the same tree with a declared value fires nothing, so
        // the assertion above is about the defect and not about the check
        // being loud.
        let clean = doc.replace("Demonstration", "Inspection");
        assert!(
            crate::validate_document(archetype, &clean)
                .errors
                .iter()
                .all(|e| e.reason != crate::ValidationReason::Assert),
            "a declared Type value must fire no assert"
        );
    }

    #[trace("FR-033-AC-1")]
    // section_body assert level.
    #[test]
    fn tc534_level_assert() {
        let doc = parse_document("## Purpose\nbody\n### Deep\nx\n");
        let p = prim("from: section_body\nafter_heading: Purpose\nassert: { level: 2 }");
        let a = p.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &p, &a, doc.frontmatter.as_ref()).is_empty());

        let p3 = prim("from: section_body\nafter_heading: Deep\nassert: { level: 2 }");
        let a3 = p3.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &p3, &a3, None);
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].reason, AssertReason::Assert);
        assert_eq!(fails[0].line, Some(2));
    }

    #[trace("FR-033-AC-2")]
    // table_row columns exact text + order.
    #[test]
    fn tc535_columns_assert() {
        let doc = parse_document(
            "## AC\n| ID | Criteria | Verification |\n| - | - | - |\n| AC-1 | x | y |\n",
        );
        let ok = prim(
            "from: table_row\nunder_section: AC\nassert: { columns: [ID, Criteria, Verification] }",
        );
        let a = ok.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &ok, &a, None).is_empty());

        // Wrong order.
        let bad = prim(
            "from: table_row\nunder_section: AC\nassert: { columns: [Criteria, ID, Verification] }",
        );
        let ab = bad.assert().unwrap().clone();
        assert_eq!(evaluate_assert(&doc, &bad, &ab, None).len(), 1);
    }

    #[trace("FR-033-AC-3")]
    // min_rows / min_items.
    #[test]
    fn tc536_min_rows_and_min_items() {
        let header_only = parse_document("## T\n| ID |\n| - |\n");
        let p = prim("from: table_row\nunder_section: T\nassert: { min_rows: 1 }");
        let a = p.assert().unwrap().clone();
        assert_eq!(evaluate_assert(&header_only, &p, &a, None).len(), 1);

        let empty_list = parse_document("## L\nno items here\n");
        let li = prim("from: list_item\nunder_section: L\nassert: { min_items: 1 }");
        let al = li.assert().unwrap().clone();
        assert_eq!(evaluate_assert(&empty_list, &li, &al, None).len(), 1);

        let with_item = parse_document("## L\n- one\n");
        assert!(evaluate_assert(&with_item, &li, &al, None).is_empty());
    }

    #[trace("FR-033-AC-4")]
    // id_column + id_pattern.
    #[test]
    fn tc537_id_pattern_assert() {
        let doc = parse_document(
            "## AC\n| ID | Criteria |\n| - | - |\n| FR-9-AC-1 | a |\n| FR-9-AC-2 | b |\n",
        );
        let ok = prim(
            "from: table_row\nunder_section: AC\nassert:\n  id_column: ID\n  id_pattern: '^[A-Z]{2,4}-\\d+-AC-\\d+$'",
        );
        let a = ok.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &ok, &a, None).is_empty());

        let bad = parse_document("## AC\n| ID | Criteria |\n| - | - |\n| nope | a |\n");
        assert_eq!(evaluate_assert(&bad, &ok, &a, None).len(), 1);
    }

    #[trace("FR-034-AC-1")]
    // id_pattern interpolation with this doc's id.
    #[test]
    fn tc540_id_pattern_interpolation() {
        let doc = parse_document(
            "---\nid: FR-900\n---\n## AC\n| ID |\n| - |\n| FR-900-AC-1 |\n| FR-900-AC-2 |\n",
        );
        let p = prim(
            "from: table_row\nunder_section: AC\nassert:\n  id_column: ID\n  id_pattern: '^{id}-AC-\\d+$'",
        );
        let a = p.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &p, &a, doc.frontmatter.as_ref()).is_empty());

        // A different doc's id is rejected.
        let other = parse_document("---\nid: FR-900\n---\n## AC\n| ID |\n| - |\n| FR-901-AC-1 |\n");
        let fails = evaluate_assert(&other, &p, &a, other.frontmatter.as_ref());
        assert_eq!(fails.len(), 1);
    }

    #[trace("FR-034-AC-2")]
    // unresolved field → reason unresolved-field.
    #[test]
    fn tc541_unresolved_field() {
        let doc = parse_document("## AC\n| ID |\n| - |\n| X-1 |\n");
        let p = prim(
            "from: table_row\nunder_section: AC\nassert:\n  id_column: ID\n  id_pattern: '^{missing}-\\d+$'",
        );
        let a = p.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &p, &a, doc.frontmatter.as_ref());
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].reason, AssertReason::UnresolvedField);
        assert!(fails[0].message.contains("missing"));
    }

    #[trace("FR-034-AC-3")]
    // regex metacharacters in value are escaped.
    #[test]
    fn tc542_regex_escape() {
        let doc = parse_document("---\nid: A.B+\n---\n## AC\n| ID |\n| - |\n| A.B+ |\n");
        let p = prim(
            "from: table_row\nunder_section: AC\nassert:\n  id_column: ID\n  id_pattern: '^{id}$'",
        );
        let a = p.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &p, &a, doc.frontmatter.as_ref()).is_empty());
    }

    #[trace("FR-034-AC-4")]
    // static pattern with no token.
    #[test]
    fn tc543_static_pattern() {
        let doc = parse_document("## AC\n| ID |\n| - |\n| AC-1 |\n");
        let p = prim(
            "from: table_row\nunder_section: AC\nassert:\n  id_column: ID\n  id_pattern: '^AC-\\d+$'",
        );
        let a = p.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &p, &a, None).is_empty());
    }

    #[trace("FR-033-AC-8")]
    // `id_column` resolution precedence on a
    // table_row locator is `assert.id_column` → locator `column` → col 0.
    #[test]
    fn tc571_id_column_resolution_precedence() {
        // Table: col0 = Name (no match), col1 = Key (matches ^K-).
        let doc =
            parse_document("## T\n| Name | Key |\n| - | - |\n| alpha | K-1 |\n| beta | K-2 |\n");

        // (1) all three present: explicit assert.id_column wins (→ Key).
        // `column: Name` + col-0 would both point elsewhere; only Key matches.
        let p1 = prim(
            "from: table_row\nunder_section: T\ncolumn: Name\nassert:\n  id_column: Key\n  id_pattern: '^K-\\d+$'",
        );
        let a1 = p1.assert().unwrap().clone();
        assert!(
            evaluate_assert(&doc, &p1, &a1, None).is_empty(),
            "assert.id_column should win and resolve to Key"
        );

        // (2) id_column absent → falls back to the locator `column` (Key).
        let p2 = prim(
            "from: table_row\nunder_section: T\ncolumn: Key\nassert:\n  id_pattern: '^K-\\d+$'",
        );
        let a2 = p2.assert().unwrap().clone();
        assert!(
            evaluate_assert(&doc, &p2, &a2, None).is_empty(),
            "locator column should resolve to Key"
        );
        // Sanity: pointing `column` at Name (col 0) fails the ^K- pattern.
        let p2b = prim(
            "from: table_row\nunder_section: T\ncolumn: Name\nassert:\n  id_pattern: '^K-\\d+$'",
        );
        let a2b = p2b.assert().unwrap().clone();
        assert_eq!(evaluate_assert(&doc, &p2b, &a2b, None).len(), 2);

        // (3) both absent → column index 0 (Name) is used.
        let p3 = prim("from: table_row\nunder_section: T\nassert:\n  id_pattern: '^(alpha|beta)$'");
        let a3 = p3.assert().unwrap().clone();
        assert!(
            evaluate_assert(&doc, &p3, &a3, None).is_empty(),
            "no id_column/column → column 0 (Name)"
        );
    }

    #[trace("FR-033-AC-9")]
    // `id_pattern` on non-table locators applies to
    // the located scalar value — heading text, section first-line/id
    // token, each list item, and the frontmatter scalar. A mismatch fails
    // with reason `assert`; a match passes.
    #[test]
    fn tc572_id_pattern_on_non_table_locators() {
        // heading: matches the heading text.
        let doc = parse_document("## Algo-1: first\n### sub\nx\n");
        let h_ok = prim("from: heading\nlevel: 2\nassert:\n  id_pattern: '^Algo-\\d+:'");
        let ah = h_ok.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &h_ok, &ah, None).is_empty());
        let h_bad = prim("from: heading\nlevel: 2\nassert:\n  id_pattern: '^ZZZ-'");
        let ahb = h_bad.assert().unwrap().clone();
        assert_eq!(evaluate_assert(&doc, &h_bad, &ahb, None).len(), 1);

        // section_body: matches the section's first line / id token.
        let sdoc = parse_document("## Body\nFR-1 is the lead token\n");
        let s_ok =
            prim("from: section_body\nafter_heading: Body\nassert:\n  id_pattern: 'FR-\\d+'");
        let asok = s_ok.assert().unwrap().clone();
        assert!(evaluate_assert(&sdoc, &s_ok, &asok, None).is_empty());
        let s_bad =
            prim("from: section_body\nafter_heading: Body\nassert:\n  id_pattern: '^NOPE-'");
        let asbad = s_bad.assert().unwrap().clone();
        assert_eq!(evaluate_assert(&sdoc, &s_bad, &asbad, None).len(), 1);

        // list_item: matches each item.
        let ldoc = parse_document("## L\n- LI-1\n- LI-2\n");
        let l_ok = prim("from: list_item\nunder_section: L\nassert:\n  id_pattern: '^LI-\\d+$'");
        let alok = l_ok.assert().unwrap().clone();
        assert!(evaluate_assert(&ldoc, &l_ok, &alok, None).is_empty());
        let lbad = parse_document("## L\n- LI-1\n- bogus\n");
        assert_eq!(evaluate_assert(&lbad, &l_ok, &alok, None).len(), 1);

        // frontmatter_field: matches the scalar value.
        let fdoc = parse_document("---\nid: FR-7\n---\n# H\n");
        let f_ok = prim("from: frontmatter_field\npath: [id]\nassert:\n  id_pattern: '^FR-\\d+$'");
        let afok = f_ok.assert().unwrap().clone();
        assert!(evaluate_assert(&fdoc, &f_ok, &afok, fdoc.frontmatter.as_ref()).is_empty());
        let f_bad = prim("from: frontmatter_field\npath: [id]\nassert:\n  id_pattern: '^XX-'");
        let afbad = f_bad.assert().unwrap().clone();
        assert_eq!(
            evaluate_assert(&fdoc, &f_bad, &afbad, fdoc.frontmatter.as_ref()).len(),
            1
        );
    }

    #[trace("FR-033-AC-10")]
    // a `section_body` `matches` regex asserts the
    // located content shape. A body carrying the `As a … / I want … / So
    // that …` shape passes; one lacking it fails with reason `assert`; a
    // missing section does NOT fire `matches` (absence is validation's job).
    #[test]
    fn tc608_section_body_matches_pattern() {
        let story = parse_document(
            "## Story\n**As a** developer\n**I want** a feature\n**So that** I ship it\n",
        );
        let ok = prim(
            "from: section_body\nafter_heading: Story\nassert:\n  matches: '(?is)as an?\\b.+i want\\b.+so that\\b'",
        );
        let a = ok.assert().unwrap().clone();
        assert!(evaluate_assert(&story, &ok, &a, None).is_empty());

        // A body lacking the shape fails with reason `assert`, line-numbered
        // at the section heading.
        let no_shape = parse_document("## Story\njust some prose, no story keywords\n");
        let fails = evaluate_assert(&no_shape, &ok, &a, None);
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].reason, AssertReason::Assert);
        assert_eq!(fails[0].line, Some(0));
        assert!(fails[0].message.contains("does not match"));

        // A missing section resolves to no values → `matches` does NOT fire.
        let missing = parse_document("## Other\nunrelated\n");
        assert!(
            evaluate_assert(&missing, &ok, &a, None).is_empty(),
            "missing section must not produce a `matches` failure"
        );
    }

    #[trace("FR-033-AC-11")]
    // `choices` scalar enum on a `section_body`
    // locator passes on a member value, fails reason `assert` on a
    // non-member, and does NOT fire when the section is absent.
    #[test]
    fn tc633_choices_scalar_enum() {
        let p = prim(
            "from: section_body\nafter_heading: Severity\nassert:\n  choices: [low, medium, high]",
        );
        let a = p.assert().unwrap().clone();

        let ok = parse_document("## Severity\nmedium\n");
        assert!(evaluate_assert(&ok, &p, &a, None).is_empty());

        let bad = parse_document("## Severity\nhuge\n");
        let fails = evaluate_assert(&bad, &p, &a, None);
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].reason, AssertReason::Assert);
        assert!(fails[0].message.contains("is not one of"));

        // Absent section → no values → `choices` does not fire.
        let missing = parse_document("## Other\nx\n");
        assert!(evaluate_assert(&missing, &p, &a, None).is_empty());

        // A `frontmatter_field` value (not pre-trimmed by `eval`) proves the
        // "exact match after trim" semantic actually lives in the choices check.
        let fp = prim(
            "from: frontmatter_field\npath: [severity]\nassert:\n  choices: [low, medium, high]",
        );
        let fa = fp.assert().unwrap().clone();
        let fdoc = parse_document("---\nseverity: '  high  '\n---\n# H\n");
        assert!(
            evaluate_assert(&fdoc, &fp, &fa, fdoc.frontmatter.as_ref()).is_empty(),
            "surrounding whitespace must be trimmed before membership"
        );
        let fbad = parse_document("---\nseverity: critical\n---\n# H\n");
        assert_eq!(
            evaluate_assert(&fbad, &fp, &fa, fbad.frontmatter.as_ref()).len(),
            1
        );
    }

    #[trace("FR-033-AC-12")]
    // `column_choices` constrains every cell in a
    // named table column; an absent column fails "column not found".
    #[test]
    fn tc634_column_choices() {
        let doc = parse_document(
            "## Findings\n| ID | Severity |\n| - | - |\n| FND-1 | medium |\n| FND-2 | low |\n",
        );
        let ok = prim(
            "from: table_row\nunder_section: Findings\nassert:\n  column_choices:\n    Severity: [low, medium, high]",
        );
        let aok = ok.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &ok, &aok, None).is_empty());

        let bad = parse_document(
            "## Findings\n| ID | Severity |\n| - | - |\n| FND-1 | medium |\n| FND-2 | huge |\n",
        );
        assert_eq!(evaluate_assert(&bad, &ok, &aok, None).len(), 1);

        // Named column absent → "column not found".
        let absent = prim(
            "from: table_row\nunder_section: Findings\nassert:\n  column_choices:\n    Nope: [a]",
        );
        let aabsent = absent.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &absent, &aabsent, None);
        assert_eq!(fails.len(), 1);
        assert!(fails[0].message.contains("not found"));
    }

    #[trace("FR-033-AC-13")]
    // `column_patterns` regex-validates every cell in
    // a named table column; supports `{field}` interpolation; absent column
    // fails "column not found".
    #[test]
    fn tc635_column_patterns() {
        let doc = parse_document(
            "## Findings\n| ID | Severity |\n| - | - |\n| FND-1 | medium |\n| FND-2 | low |\n",
        );
        let ok = prim(
            "from: table_row\nunder_section: Findings\nassert:\n  column_patterns:\n    ID: '^FND-\\d+$'",
        );
        let aok = ok.assert().unwrap().clone();
        assert!(evaluate_assert(&doc, &ok, &aok, None).is_empty());

        let bad = parse_document(
            "## Findings\n| ID | Severity |\n| - | - |\n| FND-1 | medium |\n| nope | low |\n",
        );
        assert_eq!(evaluate_assert(&bad, &ok, &aok, None).len(), 1);

        // Named column absent → "column not found".
        let absent = prim(
            "from: table_row\nunder_section: Findings\nassert:\n  column_patterns:\n    Missing: '^.'",
        );
        let aabsent = absent.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &absent, &aabsent, None);
        assert_eq!(fails.len(), 1);
        assert!(fails[0].message.contains("not found"));

        // `{field}` interpolation in a column pattern (FR-034 parity).
        let interp = prim(
            "from: table_row\nunder_section: Findings\nassert:\n  column_patterns:\n    ID: '^{prefix}-\\d+$'",
        );
        let ainterp = interp.assert().unwrap().clone();
        let idoc = parse_document(
            "---\nprefix: FND\n---\n## Findings\n| ID | Severity |\n| - | - |\n| FND-1 | low |\n",
        );
        assert!(evaluate_assert(&idoc, &interp, &ainterp, idoc.frontmatter.as_ref()).is_empty());
        // A missing `{field}` surfaces reason `unresolved-field`, not `assert`.
        let nofield =
            parse_document("## Findings\n| ID | Severity |\n| - | - |\n| FND-1 | low |\n");
        let ufails = evaluate_assert(&nofield, &interp, &ainterp, nofield.frontmatter.as_ref());
        assert_eq!(ufails.len(), 1);
        assert_eq!(ufails[0].reason, AssertReason::UnresolvedField);
    }

    // PLAT-56: two table_row locators sharing one section each assert the
    // table whose header matches their own `columns`.
    #[test]
    fn plat56_table_assert_selects_the_table_matching_its_columns() {
        let doc = parse_document(concat!(
            "## Lifecycle\n\n",
            "| State | Doc |\n| - | - |\n| Open | o |\n\n",
            "| From | To | Guard |\n| - | - | - |\n| Open | Closed | g |\n| Closed | Open | h |\n",
        ));
        let states = prim("from: table_row\nunder_section: Lifecycle\nassert:\n  columns: [State, Doc]\n  max_rows: 1\n");
        let transitions = prim("from: table_row\nunder_section: Lifecycle\nassert:\n  columns: [From, To, Guard]\n  min_rows: 2\n");
        for p in [&states, &transitions] {
            let a = p.assert().unwrap().clone();
            let fails = evaluate_assert(&doc, p, &a, None);
            assert!(fails.is_empty(), "{fails:?}");
        }
    }

    #[test]
    fn plat56_no_table_matching_the_columns_still_refuses() {
        let doc = parse_document(concat!(
            "## Lifecycle\n\n",
            "| State | Doc |\n| - | - |\n| Open | o |\n",
        ));
        let p = prim("from: table_row\nunder_section: Lifecycle\nassert:\n  columns: [From, To]\n");
        let a = p.assert().unwrap().clone();
        let fails = evaluate_assert(&doc, &p, &a, None);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].message.contains("do not match asserted columns"));
    }

    /// A grid table whose rows must cover `Row` x `Column`, each row also
    /// naming a listed group. `rows` are the grid's data rows.
    fn key_product_failures(rows: &[&str]) -> Vec<AssertFailure> {
        let doc = parse_document(&format!(
            concat!(
                "## Row names\n| Name |\n| - |\n| a |\n| b |\n\n",
                "## Column names\n| Name |\n| - |\n| x |\n| y |\n\n",
                "## Groups\n| Group |\n| - |\n| g |\n\n",
                "## Grid\n| Row | Column | Group |\n| - | - | - |\n{}\n",
            ),
            rows.join("\n")
        ));
        let p = prim(concat!(
            "from: table_row\n",
            "under_section: Grid\n",
            "assert:\n",
            "  id_column: Row\n",
            "  key_product:\n",
            "    keys:\n",
            "      Row: { section: Row names, column: Name }\n",
            "      Column: { section: Column names, column: Name }\n",
            "    references:\n",
            "      Group: { section: Groups, column: Group }\n",
        ));
        let a = p.assert().unwrap().clone();
        evaluate_assert(&doc, &p, &a, None)
    }

    fn messages(failures: &[AssertFailure]) -> Vec<&str> {
        failures.iter().map(|f| f.message.as_str()).collect()
    }

    const FULL_GRID: [&str; 4] = [
        "| a | x | g |",
        "| a | y | g |",
        "| b | x | g |",
        "| b | y | g |",
    ];

    #[trace("FR-033-AC-19")]
    #[test]
    fn key_product_requires_every_combination() {
        assert_eq!(key_product_failures(&FULL_GRID), vec![]);

        let failures = key_product_failures(&FULL_GRID[..3]);
        assert_eq!(
            messages(&failures),
            vec!["no row for the combination Row 'b', Column 'y'"]
        );
        assert_eq!(failures[0].reason, AssertReason::Assert);
        assert_eq!(failures[0].row_id, None);
        // The grid's heading line, 0-based in the body.
        assert_eq!(failures[0].line, Some(17));
    }

    #[trace("FR-033-AC-19")]
    #[test]
    fn key_product_names_at_most_twenty_missing_combinations() {
        let levels: String = (0..5).map(|n| format!("| v{n} |\n")).collect();
        let doc = parse_document(&format!(
            "## Names\n| Name |\n| - |\n{levels}\n## Grid\n| Row | Column |\n| - | - |\n| v0 | v0 |\n"
        ));
        let p = prim(concat!(
            "from: table_row\n",
            "under_section: Grid\n",
            "assert:\n",
            "  key_product:\n",
            "    keys:\n",
            "      Row: { section: Names, column: Name }\n",
            "      Column: { section: Names, column: Name }\n",
        ));
        let a = p.assert().unwrap().clone();
        let failures = evaluate_assert(&doc, &p, &a, None);
        assert_eq!(failures.len(), 21, "{failures:?}");
        assert_eq!(failures[20].message, "4 further combination(s) have no row");
    }

    #[trace("FR-033-AC-20")]
    #[test]
    fn key_product_refuses_a_repeated_combination_at_its_row() {
        let mut rows = FULL_GRID.to_vec();
        rows.push("| a | y | g |");
        let failures = key_product_failures(&rows);
        assert_eq!(
            messages(&failures),
            vec!["more than one row for the combination Row 'a', Column 'y'"]
        );
        assert_eq!(failures[0].row_id.as_deref(), Some("a"));
        assert_eq!(failures[0].line, Some(24));
    }

    #[trace("FR-033-AC-21")]
    #[test]
    fn key_product_refuses_unlisted_values_naming_the_row_combination() {
        let mut rows = FULL_GRID.to_vec();
        rows[1] = "| a | y | other |";
        let failures = key_product_failures(&rows);
        assert_eq!(
            messages(&failures),
            vec![
                "column 'Group' value 'other' is not listed in section 'Groups' column 'Group' \
                 (row has Row 'a', Column 'y')"
            ]
        );
        assert_eq!(failures[0].row_id.as_deref(), Some("a"));
        assert_eq!(failures[0].line, Some(21));

        // An unlisted key value covers no combination.
        let mut rows = FULL_GRID.to_vec();
        rows[3] = "| b | z | g |";
        assert_eq!(
            messages(&key_product_failures(&rows)),
            vec![
                "column 'Column' value 'z' is not listed in section 'Column names' column 'Name' \
                 (row has Row 'b', Column 'z')",
                "no row for the combination Row 'b', Column 'y'",
            ]
        );
    }

    #[trace("FR-033-AC-22")]
    #[test]
    fn key_product_fails_when_it_cannot_read_a_source_or_column() {
        let doc = parse_document(concat!(
            "## Names\n| Name |\n| - |\n| a |\n\n",
            "## Grid\n| Row |\n| - |\n| a |\n",
        ));
        for (keys, expected) in [
            (
                "      Row: { section: Absent, column: Name }\n",
                "key_product source section 'Absent' column 'Name' not found",
            ),
            (
                "      Row: { section: Names, column: Absent }\n",
                "key_product source section 'Names' column 'Absent' not found",
            ),
            (
                "      Other: { section: Names, column: Name }\n",
                "column 'Other' not found in table headers [\"Row\"]",
            ),
        ] {
            let p = prim(&format!(
                "from: table_row\nunder_section: Grid\nassert:\n  key_product:\n    keys:\n{keys}"
            ));
            let a = p.assert().unwrap().clone();
            assert_eq!(
                messages(&evaluate_assert(&doc, &p, &a, None)),
                vec![expected]
            );
        }

        // The same holds for a `references` column and its source.
        let keys = "    keys:\n      Row: { section: Names, column: Name }\n";
        for (reference, expected) in [
            (
                "      Row2: { section: Names, column: Name }\n",
                "column 'Row2' not found in table headers [\"Row\"]",
            ),
            (
                "      Row: { section: Absent, column: Name }\n",
                "key_product source section 'Absent' column 'Name' not found",
            ),
        ] {
            let p = prim(&format!(
                "from: table_row\nunder_section: Grid\nassert:\n  key_product:\n{keys}    references:\n{reference}"
            ));
            let a = p.assert().unwrap().clone();
            assert_eq!(
                messages(&evaluate_assert(&doc, &p, &a, None)),
                vec![expected]
            );
        }
    }

    #[trace("FR-033-AC-22")]
    #[test]
    fn key_product_refuses_a_source_that_lists_no_value() {
        // With no listed value there is no combination to miss, so a table
        // with no rows would otherwise pass.
        let doc = parse_document(concat!(
            "## Names\n| Name |\n| - |\n|  |\n\n",
            "## Grid\n| Row |\n| - |\n",
        ));
        let p = prim(concat!(
            "from: table_row\nunder_section: Grid\nassert:\n  key_product:\n    keys:\n",
            "      Row: { section: Names, column: Name }\n",
        ));
        let a = p.assert().unwrap().clone();
        assert_eq!(
            messages(&evaluate_assert(&doc, &p, &a, None)),
            vec!["key_product source section 'Names' column 'Name' lists no value"]
        );
    }
}
