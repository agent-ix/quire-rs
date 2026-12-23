//! Obligation records — the quire↔quoin contract (FR-053).
//!
//! ADR 0011 names the obligation record the thing quire *states* and quoin
//! *audits the discharge of*. Neither side had one: `quire properties --json`
//! carries property shapes, FR-050 coverage carries the AC→TC rollup, and
//! neither carries a verification method. Without the method nothing can see
//! a requirement whose declared verification is analysis discharged by a unit
//! test.
//!
//! An obligation is **derived, never authored**. There is no obligation
//! document and no `quire obligations` command: choosing an acceptance
//! criterion's verification method *is* minting the obligation, and this module
//! reads what the author already wrote.
//!
//! Everything about *which* rows state obligations is module data
//! ([`ObligationSource`]). The engine knows the shape — id, statement, method,
//! parameters, criticality — and never a column name, a method name or an
//! archetype (FR-053-CON-1).

use std::collections::BTreeMap;
use std::path::Path;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::corpus::declared_tables::{self, DeclaredScope, ExcludeSet, ScanContext, ScannedRow};
use crate::corpus::spec::Spec;
use crate::traceability::{ObligationSource, TraceabilityModel};

/// Owner-issued selected corpus inventories and typed incomplete outcomes.
pub mod inventory;
pub use inventory::inventory;

/// One derived obligation.
///
/// Deliberately carries no verdict, threshold comparison, evidence reference or
/// freshness judgement (FR-053-CON-2). The engine states obligations; reading
/// evidence and judging discharge is quoin's Auditor role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Obligation {
    /// The source declaration that minted this record.
    pub source: String,
    /// The obligation's id — the row's own id, or rendered from `id_format`.
    /// This is the id the coverage rollup and every trace tag already key on,
    /// so a binding joins without translation.
    pub id: String,
    /// Scope-relative path of the document stating it.
    pub document: String,
    /// The normative statement, verbatim and untruncated.
    pub statement: String,
    /// Declared verification method, annotation stripped. Absent when the
    /// source declares no method column or the cell is empty. Not validated
    /// against any vocabulary here — that is the catalog's job and the
    /// auditor's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Declared parameters, result key → cell value. Absent keys are omitted,
    /// never defaulted: a threshold nobody wrote is not a threshold of zero.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, String>,
    /// Declared criticality: the `criticality_column` cell, else the stating
    /// document's `criticality_field` value (FR-053 item 5). Absent when the
    /// source declares neither or neither states a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criticality: Option<String>,
    /// Test-case ids the method cell names, e.g. `Test (TC-707)` → `["TC-707"]`
    /// (FR-053-AC-32).
    ///
    /// The engine already parses these — `method_of` finds the same `(` to know
    /// where the method name ends, and the reconciliation resolves the row
    /// through them — and then dropped them on the way out. A consumer binding
    /// evidence keyed on a **test case** rather than on the criterion could not
    /// see the join its own spec states, and had no way to recover it short of
    /// re-parsing the criteria table (agent-ix/quire-rs#180).
    ///
    /// Empty when the cell names none. Parsed from the same split `method_of`
    /// uses, so the two cannot disagree about where the method ends and the
    /// targets begin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_ids: Vec<String>,
}

/// The obligation as it rides on one property-classification record (FR-053).
///
/// Carries no `id`, `statement` or `document`: `AcClassification` already has
/// `row_id` and `statement`, and `properties --json` nests the records under
/// their document. Repeating the three would put one fact in two places on a
/// single payload, which is the shape that eventually disagrees with itself.
///
/// It is also what keeps [`crate::validate_document::classify_document_criteria`]
/// text-only — a criterion's method and criticality are readable from the
/// parsed document (its own row, or the `criticality_field` frontmatter), where
/// a document path is not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriterionObligation {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criticality: Option<String>,
}

/// Derive the criterion-level obligations of **one parsed document**, keyed by
/// row id.
///
/// Used by the classification path, which holds a document and a registry but
/// no corpus. Only `target:`-bound sources whose archetype matches can apply:
/// an `archetype:`+`id_format:` source describes rows that mint no id, and the
/// `ac` grammar binds no such row, so none can ever appear here.
///
/// `path` is the document's location as the caller named it, and **is matched
/// against the same `exclude:` globs [`derive()`] applies** (FR-053-AC-14). Two
/// surfaces of one contract must not disagree about whether a row states an
/// obligation: a criterion in an excluded fixture that mints nothing in
/// `coverage --json` and *does* carry an obligation in `properties --json` is
/// a generator's licence to emit a trace tag for an id nothing will ever back —
/// the quire-rs#72 dead-tag failure arriving through a new door.
///
/// `None` means the caller has no path to match (stdin), in which case no
/// exclude can apply: a glob matches a location, and content piped in has none.
pub fn for_document(
    model: &TraceabilityModel,
    archetype: &str,
    doc: &crate::ast::QuireDocument,
    path: Option<&Path>,
) -> BTreeMap<String, CriterionObligation> {
    let mut out = BTreeMap::new();
    let model_exclude = ExcludeSet::compile_validated(&model.exclude);
    for source in &model.obligations {
        let Some(resolved) = resolve(source, model) else {
            continue;
        };
        if resolved.archetype != archetype {
            continue;
        }
        if let Some(path) = path {
            // `excludes` derives the relative form from a root; the caller's
            // path is already the string a glob is written against, so the root
            // is empty and the path is matched as given.
            let root = Path::new("");
            if model_exclude.excludes(root, path)
                || ExcludeSet::compile_validated(&source.exclude).excludes(root, path)
            {
                continue;
            }
        }
        let rating = document_rating(source, doc.frontmatter.as_ref());
        // FR-061: a combinatorial source states ONE obligation about the
        // interaction of every row, so it is minted from the whole table and
        // needs no id column — the id comes from `id_format` alone.
        if let Some(combinatorial) = &source.combinatorial {
            if let Some((id, obligation)) =
                combinatorial_obligation(source, combinatorial, &resolved, doc, rating.clone())
            {
                out.entry(id).or_insert(obligation);
            }
            continue;
        }
        let Some(id_column) = resolved.id_column else {
            continue;
        };
        // The path is only used to stamp `ScannedRow.path`, which this caller
        // does not read — the rows come from the one document it was handed.
        for row in declared_tables::rows_of(doc, Path::new(""), resolved.section) {
            let (Some(id), Some(_)) = (row.cell(id_column), row.cell(&source.statement_column))
            else {
                continue;
            };
            let mut parameters = BTreeMap::new();
            for (key, column) in &source.parameters {
                if let Some(value) = row.cell(column) {
                    parameters.insert(key.clone(), value.to_string());
                }
            }
            // First source wins for a given id, matching how every other
            // declaration merges (NFR-006: the answer cannot depend on which
            // module happened to load first).
            out.entry(id.to_string())
                .or_insert_with(|| CriterionObligation {
                    source: source.name.clone(),
                    method: source
                        .method_column
                        .as_deref()
                        .and_then(|c| row.cell(c))
                        .and_then(method_of),
                    parameters,
                    criticality: row_criticality(source, &row, rating.as_deref()),
                });
        }
    }
    out
}

/// Implements: FR-061
/// One obligation over a whole declared configuration space (FR-061).
///
/// Returns `None` when the document declares no such table, or declares one
/// with no usable dimension: an empty space demands coverage of nothing, and
/// minting an obligation for it would put a permanently-satisfied row in the
/// report that reads exactly like a real one.
fn combinatorial_obligation(
    source: &crate::traceability::ObligationSource,
    columns: &crate::traceability::CombinatorialColumns,
    resolved: &Resolved<'_>,
    doc: &crate::ast::QuireDocument,
    rating: Option<String>,
) -> Option<(String, CriterionObligation)> {
    use crate::combinatorial::{parse_exclusion, split_values, ConfigurationSpace, Dimension};

    let mut dimensions = Vec::new();
    let mut exclusions = Vec::new();
    for row in declared_tables::rows_of(doc, Path::new(""), resolved.section) {
        if let Some(cell) = columns.excludes_column.as_deref().and_then(|c| row.cell(c)) {
            if let Some(exclusion) = parse_exclusion(cell) {
                exclusions.push(exclusion);
            }
        }
        let (Some(name), Some(values)) = (
            row.cell(&columns.dimension_column),
            row.cell(&columns.values_column),
        ) else {
            continue;
        };
        let values = split_values(values);
        // A dimension with one value is not a dimension: it takes part in no
        // interaction, and counting it would inflate nothing while suggesting
        // the space is wider than it is.
        if values.len() < 2 {
            continue;
        }
        dimensions.push(Dimension {
            name: name.trim().to_string(),
            values,
        });
    }
    if dimensions.len() < 2 {
        return None;
    }

    let space = ConfigurationSpace {
        dimensions,
        exclusions,
    };
    let id_format = resolved.id_format?;
    let id = render_id(id_format, doc_id(doc).unwrap_or_default().as_str(), 1);
    let mut parameters = std::collections::BTreeMap::new();
    parameters.insert("strength".to_string(), columns.strength.to_string());
    parameters.insert("dimensions".to_string(), space.dimensions.len().to_string());
    // The number the obligation is FOR. Carried in `parameters` so quoin reads
    // it from the contract rather than recomputing a figure that must agree.
    parameters.insert(
        "tuples".to_string(),
        space.tuples(columns.strength).to_string(),
    );
    Some((
        id.clone(),
        CriterionObligation {
            source: source.name.clone(),
            method: None,
            parameters,
            criticality: rating,
        },
    ))
}

/// The document's own id, for rendering `{document}`.
fn doc_id(doc: &crate::ast::QuireDocument) -> Option<String> {
    doc.frontmatter
        .as_ref()?
        .get("id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// The criticality an obligation row carries (FR-053 item 5, FR-053-AC-24..25).
///
/// The row's own `criticality_column` cell wins: it rates this one criterion,
/// where the document rating covers every criterion of the requirement. The
/// document rating fills in only when the column is undeclared or the cell is
/// empty. Neither is ever defaulted — with neither, the obligation has none.
fn row_criticality(
    source: &ObligationSource,
    row: &ScannedRow,
    rating: Option<&str>,
) -> Option<String> {
    source
        .criticality_column
        .as_deref()
        .and_then(|column| row.cell(column))
        .or(rating)
        .map(str::to_string)
}

/// The rating the stating document carries under the source's declared
/// `criticality_field`, as written. Only a non-blank string counts: a null,
/// blank or non-string value is no rating, and nothing is inferred in its
/// place. The engine learns the key from the module, never holds it.
fn document_rating(
    source: &ObligationSource,
    frontmatter: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Option<String> {
    let key = source.criticality_field.as_deref()?;
    let value = frontmatter?.get(key)?.as_str()?;
    (!value.trim().is_empty()).then(|| value.to_string())
}

/// Strip a trailing parenthetical annotation from a method cell.
///
/// A `Verification` cell reads `Test (TC-707)`: the method is `Test` and
/// `TC-707` is the reference FR-049's integrity check reads from the same cell.
/// Both readings are correct and neither consumes the other.
pub(crate) fn method_of(cell: &str) -> Option<String> {
    let head = match cell.find('(') {
        Some(idx) => &cell[..idx],
        None => cell,
    };
    let trimmed = head.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Ids named in the method cell's trailing parenthetical.
///
/// `Test (TC-707)` → `["TC-707"]`; `Eval (TC-EV-054, TC-EV-055)` → both. The
/// split is the same `find('(')` [`method_of`] uses, deliberately: one function
/// takes the head and the other the tail, so they cannot disagree about where
/// the method name ends.
///
/// Comma-separated, trimmed, empties dropped. Nothing is validated against a
/// vocabulary here — whether `TC-707` exists is the reconciliation's question,
/// and answering it twice is how two answers start to differ.
fn target_ids_of(cell: &str) -> Vec<String> {
    let Some(open) = cell.find('(') else {
        return Vec::new();
    };
    let tail = &cell[open + 1..];
    let inner = match tail.rfind(')') {
        Some(close) => &tail[..close],
        // An unclosed parenthetical is malformed, and reading to end-of-cell
        // would turn a typo into a plausible-looking id. Read nothing.
        None => return Vec::new(),
    };
    inner
        .split(',')
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// Render an `id_format` template for a row that mints no id of its own.
fn render_id(template: &str, document: &str, row: usize) -> String {
    template
        .replace("{document}", document)
        .replace("{row}", &row.to_string())
}

/// A row that stated no obligation, and why. Reported rather than dropped: a
/// row whose statement cell is empty is an authoring error, and emitting it as
/// a record with an empty statement would put an obligation nothing can state
/// into the contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedRow {
    pub source: String,
    pub document: String,
    /// The number of the row among those the source reads in the document.
    pub row: usize,
    /// 1-based document line of the row.
    pub line: usize,
    /// What the row says that is then in no obligation: its id, or its
    /// statement when it gives no id. `None` for a row with neither.
    pub value: Option<String>,
}

/// The rows, by document and line, that would be passed over although they say
/// something (FR-049-AC-35): the table lacks the id or the statement column
/// that another table of its section has, and the row gives an id, or a
/// statement without an id, that no complete table of the section gives. Any
/// other row of such a table is a legend grid.
#[implements("FR-049-AC-35")]
fn unstated_rows<'r>(
    rows: impl Iterator<Item = &'r ScannedRow> + Clone,
    statement_column: &str,
    id_column: Option<&str>,
) -> std::collections::BTreeSet<(&'r Path, usize)> {
    use std::collections::BTreeSet;

    let place = |row: &'r ScannedRow| (row.path.as_path(), row.section);
    let mut complete: BTreeSet<(&Path, usize)> = BTreeSet::new();
    let mut said: BTreeSet<(&Path, usize, &str)> = BTreeSet::new();
    for row in rows
        .clone()
        .filter(|row| has_columns(row, statement_column, id_column))
    {
        let (path, section) = place(row);
        complete.insert((path, section));
        for column in id_column.into_iter().chain([statement_column]) {
            said.extend(row.cell(column).map(|cell| (path, section, cell)));
        }
    }
    rows.filter(|row| {
        let (path, section) = place(row);
        complete.contains(&(path, section))
            && !has_columns(row, statement_column, id_column)
            && unstated_value(row, statement_column, id_column)
                .is_some_and(|value| said.insert((path, section, value)))
    })
    .map(|row| (row.path.as_path(), row.line))
    .collect()
}

/// True when the table of `row` has the statement column and the id column.
fn has_columns(row: &ScannedRow, statement_column: &str, id_column: Option<&str>) -> bool {
    std::iter::once(statement_column)
        .chain(id_column)
        .all(|column| row.columns.iter().any(|h| h.eq_ignore_ascii_case(column)))
}

/// The id of a row, or its statement when the source reads ids and it has none.
fn unstated_value<'r>(
    row: &'r ScannedRow,
    statement_column: &str,
    id_column: Option<&str>,
) -> Option<&'r str> {
    let id_column = id_column?;
    row.cell(id_column).or_else(|| row.cell(statement_column))
}

/// Derive every obligation the model declares, in a deterministic order.
///
/// Order is (source **declaration order**, document path, row ordinal) and
/// every map is a `BTreeMap`, so two runs over identical inputs serialize
/// byte-identically (NFR-006, FR-053-AC-9).
///
/// Declaration order, not source name: the module author writes the sources in
/// the order the report should read, and sorting by name instead would silently
/// reorder every report the day somebody renamed a source (CR-063).
pub fn derive(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
) -> (Vec<Obligation>, Vec<SkippedRow>) {
    let mut out: Vec<(usize, Obligation)> = Vec::new();
    let mut skipped = Vec::new();
    let model_exclude = ExcludeSet::compile_validated(&model.exclude);
    let mut ctx = ScanContext::default();

    for (order, source) in model.obligations.iter().enumerate() {
        let Some(resolved) = resolve(source, model) else {
            // Unreachable for a validated model — `TraceabilityModel::validate`
            // rejects both-or-neither and an undeclared target at load. Skipped
            // rather than panicking, because a caller holding an unvalidated
            // model should get no obligations, not a crash.
            continue;
        };
        let exclude = ExcludeSet::compile_validated(&source.exclude);
        let scope = DeclaredScope {
            name: &source.name,
            archetype: resolved.archetype,
            exclude: &exclude,
            model_exclude: &model_exclude,
            // An obligation source READS a declared table that a trace target
            // already mints from; diagnosing its section here would double
            // every CR-117 finding the coverage scan already reports.
            mints: None,
            status_column: None,
            kind_column: None,
            target_required: false,
        };
        let rows = declared_tables::scan(spec, root, scope, resolved.section, &mut ctx);
        let ratings: BTreeMap<&Path, String> = match source.criticality_field {
            Some(_) => spec
                .documents()
                .iter()
                .filter_map(|doc| {
                    Some((
                        doc.path.as_path(),
                        document_rating(source, doc.frontmatter())?,
                    ))
                })
                .collect(),
            None => BTreeMap::new(),
        };
        // FR-061: a combinatorial source states ONE obligation per document
        // about the interaction of that document's rows, so it never reaches
        // the row-per-obligation path below.
        //
        // This branch existed only in `for_document` until CR-076. `quire
        // coverage` calls THIS function, so a declared configuration matrix
        // minted one obligation per dimension row — the exact shape the source
        // exists to replace — and quoin FR-035 could never see a combinatorial
        // obligation however the module was declared.
        if let Some(combinatorial) = &source.combinatorial {
            collect_combinatorial(
                source,
                order,
                &resolved,
                combinatorial,
                &rows,
                &ratings,
                root,
                &mut out,
            );
            continue;
        }
        // A table lacking a required column contributes no rows when another
        // table of the same section has it (a legend grid): it is neither a
        // skipped row nor an advance of the `{row}` ordinal (FR-049-AC-32).
        // Where no table of the section has the column its rows stay, so the
        // skipped-row signal is kept, as it is for a row that says something no
        // other row does (FR-049-AC-35).
        let complete =
            |row: &ScannedRow| has_columns(row, &source.statement_column, resolved.id_column);
        let unstated = unstated_rows(rows.iter(), &source.statement_column, resolved.id_column);
        let sections_with_columns: std::collections::BTreeSet<(&Path, usize)> = rows
            .iter()
            .filter(|row| complete(row))
            .map(|row| (row.path.as_path(), row.section))
            .collect();
        let rows: Vec<ScannedRow> = rows
            .iter()
            .filter(|row| {
                complete(row)
                    || !sections_with_columns.contains(&(row.path.as_path(), row.section))
                    || unstated.contains(&(row.path.as_path(), row.line))
            })
            .cloned()
            .collect();
        collect(
            source,
            order,
            &resolved,
            &rows,
            &ratings,
            root,
            &mut out,
            &mut skipped,
        );
    }

    // Sort is stable and the scan already yields documents in corpus order, so
    // this only enforces the by-declaration-then-document ordering the AC states
    // without disturbing row order within a document.
    out.sort_by(|a, b| (a.0, &a.1.document).cmp(&(b.0, &b.1.document)));
    (out.into_iter().map(|(_, o)| o).collect(), skipped)
}

/// What a source resolved to: where its rows live and how they are identified.
struct Resolved<'a> {
    archetype: &'a str,
    section: &'a crate::traceability::SectionNames,
    /// `Some` when rows carry their own id in this column; `None` when ids are
    /// rendered from the template instead.
    id_column: Option<&'a str>,
    id_format: Option<&'a str>,
}

fn resolve<'a>(source: &'a ObligationSource, model: &'a TraceabilityModel) -> Option<Resolved<'a>> {
    match (&source.target, &source.archetype) {
        (Some(target), None) => {
            let target = model.trace_targets.iter().find(|t| &t.name == target)?;
            Some(Resolved {
                archetype: &target.archetype,
                section: target.section.as_ref()?,
                // Load validation admits only table-row targets here.
                id_column: Some(target.id_column()?),
                id_format: None,
            })
        }
        (None, Some(archetype)) => Some(Resolved {
            archetype,
            section: source.section.as_ref()?,
            id_column: None,
            id_format: Some(source.id_format.as_deref()?),
        }),
        _ => None,
    }
}

/// One combinatorial obligation per document (FR-061), from scanned rows.
///
/// The corpus twin of [`combinatorial_obligation`], which works from a parsed
/// document. Both build the same [`ConfigurationSpace`] and state the same
/// statement, so an obligation derived here and one derived during
/// single-document validation are the same obligation — that identity is what
/// lets a binding made against one be read by the other.
///
/// Rows are grouped by document because a space is a property of one document's
/// table. Scanning the corpus yields every matching table at once, and folding
/// them together would invent a space no document declares.
fn collect_combinatorial<'a>(
    source: &ObligationSource,
    order: usize,
    resolved: &Resolved<'_>,
    columns: &crate::traceability::CombinatorialColumns,
    rows: impl IntoIterator<Item = &'a ScannedRow>,
    ratings: &BTreeMap<&Path, String>,
    root: &Path,
    out: &mut Vec<(usize, Obligation)>,
) {
    use crate::combinatorial::{parse_exclusion, split_values, ConfigurationSpace, Dimension};

    let Some(template) = resolved.id_format else {
        // A combinatorial source mints no id from a column — the table has one
        // id, not one per row — so without a template there is nothing to name
        // the obligation. Silent rather than skipped: `TraceabilityModel`
        // validation rejects this at load, so reaching here means an
        // unvalidated model, which yields no obligations by design.
        return;
    };

    let mut by_document: BTreeMap<&Path, (Vec<Dimension>, Vec<crate::combinatorial::Exclusion>)> =
        BTreeMap::new();
    for row in rows {
        let entry = by_document.entry(row.path.as_path()).or_default();
        if let Some(cell) = columns.excludes_column.as_deref().and_then(|c| row.cell(c)) {
            if let Some(exclusion) = parse_exclusion(cell) {
                entry.1.push(exclusion);
            }
        }
        let (Some(name), Some(values)) = (
            row.cell(&columns.dimension_column),
            row.cell(&columns.values_column),
        ) else {
            continue;
        };
        let values = split_values(values);
        // A dimension with one value takes part in no interaction. Counting it
        // would widen the reported space without widening the real one.
        if values.len() < 2 {
            continue;
        }
        entry.0.push(Dimension {
            name: name.trim().to_string(),
            values,
        });
    }

    for (path, (dimensions, exclusions)) in by_document {
        // Fewer than two dimensions is not a configuration space, and minting
        // an obligation for it would put a permanently-satisfied row in the
        // report that reads exactly like a real one.
        if dimensions.len() < 2 {
            continue;
        }
        let space = ConfigurationSpace {
            dimensions,
            exclusions,
        };
        let statement = space.statement(columns.strength);
        let document = declared_tables::relative_path(root, path);
        let stem = document_id(&document);
        // The SAME parameters `for_document` carries. An obligation minted by
        // one path and read by the other must be the same obligation, or a
        // binding made during validation would not match the one coverage
        // reports — and `tuples` in particular is the number quoin FR-035
        // measures against rather than recomputing.
        let mut parameters = BTreeMap::new();
        parameters.insert("strength".to_string(), columns.strength.to_string());
        parameters.insert("dimensions".to_string(), space.dimensions.len().to_string());
        parameters.insert(
            "tuples".to_string(),
            space.tuples(columns.strength).to_string(),
        );
        out.push((
            order,
            Obligation {
                source: source.name.clone(),
                id: render_id(template, &stem, 1),
                document,
                statement,
                method: None,
                parameters,
                criticality: ratings.get(path).cloned(),
                // A configuration table declares no method cell and so names
                // no test case; the obligation is over the space itself.
                target_ids: Vec::new(),
            },
        ));
    }
}

fn collect(
    source: &ObligationSource,
    order: usize,
    resolved: &Resolved<'_>,
    rows: &[ScannedRow],
    ratings: &BTreeMap<&Path, String>,
    root: &Path,
    out: &mut Vec<(usize, Obligation)>,
    skipped: &mut Vec<SkippedRow>,
) {
    // The row ordinal is per document, not per scan: `{row}` must mean "the
    // second row of this NFR's measurement table", or an id changes whenever an
    // unrelated document is added to the corpus.
    let mut ordinal: BTreeMap<&Path, usize> = BTreeMap::new();
    let stated: std::collections::BTreeSet<(&Path, &str)> = rows
        .iter()
        .filter(|row| has_columns(row, &source.statement_column, resolved.id_column))
        .filter_map(|row| Some((row.path.as_path(), row.cell(resolved.id_column?)?)))
        .collect();
    for row in rows {
        let n = ordinal.entry(row.path.as_path()).or_insert(0);
        *n += 1;
        let n = *n;
        let document = declared_tables::relative_path(root, &row.path);

        let rating = ratings.get(row.path.as_path()).map(String::as_str);
        match row_obligation(source, resolved, row, n, &document, rating) {
            Some(obligation) => out.push((order, obligation)),
            None => skipped.push(SkippedRow {
                source: source.name.clone(),
                document,
                row: n,
                line: row.line,
                value: unstated_value(row, &source.statement_column, resolved.id_column)
                    .filter(|value| {
                        has_columns(row, &source.statement_column, resolved.id_column)
                            || !stated.contains(&(row.path.as_path(), value))
                    })
                    .map(str::to_string),
            }),
        }
    }
}

/// Construct a row record once for both legacy and selected-inventory callers.
fn row_obligation(
    source: &ObligationSource,
    resolved: &Resolved<'_>,
    row: &ScannedRow,
    ordinal: usize,
    document: &str,
    rating: Option<&str>,
) -> Option<Obligation> {
    let statement = row.cell(&source.statement_column)?;
    let id = match (resolved.id_column, resolved.id_format) {
        (Some(column), _) => row.cell(column)?.to_string(),
        (None, Some(template)) => render_id(template, &document_id(document), ordinal),
        (None, None) => return None,
    };
    let mut parameters = BTreeMap::new();
    for (key, column) in &source.parameters {
        if let Some(value) = row.cell(column) {
            parameters.insert(key.clone(), value.to_string());
        }
    }
    Some(Obligation {
        source: source.name.clone(),
        id,
        document: document.to_string(),
        statement: statement.to_string(),
        method: source
            .method_column
            .as_deref()
            .and_then(|column| row.cell(column))
            .and_then(method_of),
        parameters,
        criticality: row_criticality(source, row, rating),
        target_ids: source
            .method_column
            .as_deref()
            .and_then(|column| row.cell(column))
            .map(target_ids_of)
            .unwrap_or_default(),
    })
}

/// The `{document}` substitution: the file stem, which is the artifact id for
/// every ISO-shaped document (`NFR-006-determinism.md` → `NFR-006`).
///
/// Taken from the path rather than frontmatter because the scan yields rows,
/// not documents, and because a template author writing `{document}-M-{row}`
/// means the id they can see in the filename.
fn document_id(document: &str) -> String {
    let stem = document
        .rsplit('/')
        .next()
        .unwrap_or(document)
        .trim_end_matches(".md");
    // `NFR-006-determinism` → `NFR-006`: the leading `<PREFIX>-<digits>` run.
    let mut parts = stem.split('-');
    match (parts.next(), parts.next()) {
        (Some(prefix), Some(number)) if number.chars().all(|c| c.is_ascii_digit()) => {
            format!("{prefix}-{number}")
        }
        _ => stem.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_drops_a_trailing_annotation() {
        assert_eq!(method_of("Test (TC-707)"), Some("Test".to_string()));
        assert_eq!(method_of("Analysis"), Some("Analysis".to_string()));
        assert_eq!(method_of("(TC-707)"), None);
        assert_eq!(method_of("   "), None);
    }

    #[test]
    fn id_template_renders_document_and_row() {
        assert_eq!(render_id("{document}-M-{row}", "NFR-006", 2), "NFR-006-M-2");
    }

    #[test]
    fn document_id_takes_the_prefix_and_number() {
        assert_eq!(
            document_id("spec/non-functional/NFR-006-determinism.md"),
            "NFR-006"
        );
        assert_eq!(
            document_id("spec/functional/FR-050-declarative.md"),
            "FR-050"
        );
        assert_eq!(document_id("notes.md"), "notes");
    }
}
