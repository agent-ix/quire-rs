//! The `key_product` table assert (FR-033-AC-19..22): the rows of one table
//! against the columns listed by other tables of the same document.

use indexmap::{IndexMap, IndexSet};
use ix_trace_rs::implements;

use crate::ast::QuireDocument;
use crate::extract::locator::{ColumnSource, KeyProduct};
use crate::query::{tables_under, LocatedTable};

/// Missing combinations named one by one before the rest are only counted, so
/// two long lists cannot turn one document into millions of findings.
const MISSING_NAMED: usize = 20;

/// A resolved rule column: where it sits in each asserted table and the values
/// its source lists.
struct Column<'a> {
    name: &'a str,
    indexes: Vec<usize>,
    source: &'a ColumnSource,
    listed: IndexSet<String>,
}

/// One failure found by the rule, located by the index of the table and of its
/// data row (`None` for a table-scoped one).
pub(super) struct Finding {
    pub(super) row: Option<(usize, usize)>,
    pub(super) message: String,
}

/// Evaluate `product` over the rows of `tables` together, reading each source
/// from `doc`.
#[implements("FR-033-AC-19")]
#[implements("FR-033-AC-20")]
#[implements("FR-033-AC-21")]
#[implements("FR-033-AC-22")]
pub(super) fn evaluate(
    doc: &QuireDocument,
    tables: &[LocatedTable],
    product: &KeyProduct,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let keys = resolve(doc, tables, &product.keys, &mut findings);
    let references = resolve(doc, tables, &product.references, &mut findings);
    // Without every key column there is no combination to judge.
    if keys.len() != product.keys.len() {
        return findings;
    }

    let mut seen: IndexSet<Vec<&str>> = IndexSet::new();
    let rows = tables.iter().enumerate().flat_map(|(at, table)| {
        let rows = table.table.rows.iter().enumerate();
        rows.map(move |(row, cells)| ((at, row), cells))
    });
    for (row, cells) in rows {
        let cell = |column: &Column| {
            let index = column.indexes[row.0];
            cells.get(index).map_or("", |c| c.trim())
        };
        let combination: Vec<&str> = keys.iter().map(cell).collect();
        for column in keys.iter().chain(&references) {
            let value = cell(column);
            if !column.listed.contains(value) {
                findings.push(Finding {
                    row: Some(row),
                    message: format!(
                        "column '{}' value '{value}' is not listed in section '{}' column '{}' (row has {})",
                        column.name,
                        column.source.section,
                        column.source.column,
                        describe(&keys, &combination),
                    ),
                });
            }
        }
        // A row with an unlisted key value covers no combination.
        let covers = keys.iter().all(|key| key.listed.contains(cell(key)));
        if covers && !seen.insert(combination.clone()) {
            findings.push(Finding {
                row: Some(row),
                message: format!(
                    "more than one row for the combination {}",
                    describe(&keys, &combination)
                ),
            });
        }
    }

    // Every member of `seen` is a combination of listed values, so the count of
    // the missing ones needs no enumeration, and the walk below stops after at
    // most `seen.len() + MISSING_NAMED` steps.
    let total = keys
        .iter()
        .fold(1_usize, |n, key| n.saturating_mul(key.listed.len()));
    let missing = total.saturating_sub(seen.len());
    findings.extend(
        (0..total)
            .map(|ordinal| nth_combination(&keys, ordinal))
            .filter(|combination| !seen.contains(combination))
            .take(missing.min(MISSING_NAMED))
            .map(|combination| Finding {
                row: None,
                message: format!(
                    "no row for the combination {}",
                    describe(&keys, &combination)
                ),
            }),
    );
    if missing > MISSING_NAMED {
        findings.push(Finding {
            row: None,
            message: format!(
                "{} further combination(s) have no row",
                missing - MISSING_NAMED
            ),
        });
    }
    findings
}

/// Resolve each rule column against the asserted tables and its source. A column
/// that cannot be read is reported and left out.
fn resolve<'a>(
    doc: &QuireDocument,
    tables: &[LocatedTable],
    columns: &'a IndexMap<String, ColumnSource>,
    findings: &mut Vec<Finding>,
) -> Vec<Column<'a>> {
    let mut resolved = Vec::new();
    for (name, source) in columns {
        if let Some(table) = tables.iter().find(|table| table.column(name).is_none()) {
            findings.push(Finding {
                row: None,
                message: format!(
                    "column '{name}' not found in table headers {:?}",
                    table.table.headers
                ),
            });
            continue;
        }
        let indexes = tables
            .iter()
            .filter_map(|table| table.column(name))
            .collect();
        let Some(listed) = listed_values(doc, source) else {
            findings.push(Finding {
                row: None,
                message: format!(
                    "key_product source section '{}' column '{}' not found",
                    source.section, source.column
                ),
            });
            continue;
        };
        // With nothing listed there is no combination to miss, so a table
        // with no rows would pass without having been judged.
        if listed.is_empty() {
            findings.push(Finding {
                row: None,
                message: format!(
                    "key_product source section '{}' column '{}' lists no value",
                    source.section, source.column
                ),
            });
            continue;
        }
        resolved.push(Column {
            name,
            indexes,
            source,
            listed,
        });
    }
    resolved
}

/// The distinct non-blank cells of the source column over every table of its
/// section that has it, in authored order. `None` when no table has it.
fn listed_values(doc: &QuireDocument, source: &ColumnSource) -> Option<IndexSet<String>> {
    let columns: Vec<(LocatedTable, usize)> = tables_under(doc, &source.section)
        .into_iter()
        .filter_map(|table| {
            let index = table.column(&source.column)?;
            Some((table, index))
        })
        .collect();
    (!columns.is_empty()).then(|| {
        columns
            .iter()
            .flat_map(|(table, index)| table.rows().map(|(row, _)| row[*index].trim()))
            .filter(|cell| !cell.is_empty())
            .map(str::to_string)
            .collect()
    })
}

/// The `ordinal`-th combination of the key values, the last key varying
/// fastest. Every key lists a value when the caller's total is non-zero.
fn nth_combination<'a>(keys: &'a [Column], mut ordinal: usize) -> Vec<&'a str> {
    let mut combination: Vec<&str> = keys
        .iter()
        .rev()
        .filter_map(|key| {
            let value = key
                .listed
                .get_index(ordinal.checked_rem(key.listed.len())?)?;
            ordinal /= key.listed.len();
            Some(value.as_str())
        })
        .collect();
    combination.reverse();
    combination
}

/// `Row 'a', Column 'x'`.
fn describe(keys: &[Column], combination: &[&str]) -> String {
    keys.iter()
        .zip(combination)
        .map(|(key, value)| format!("{} '{value}'", key.name))
        .collect::<Vec<_>>()
        .join(", ")
}
