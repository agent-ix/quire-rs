//! Diagnostics derived after coverage reconciliation.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;

use crate::corpus::declared_tables::{relative_path, CriteriaSources, ExcludeSet};
use crate::corpus::Spec;
use crate::metric::Metric;
use crate::registry::Registry;
use crate::traceability::TraceabilityModel;

use super::{CoverageDiagnostic, CriteriaCounts, MintedTargetRecord};

/// Structured action contract for every registered coverage diagnostic.
///
/// The producer already owns the typed reason/value/locus facts. Keeping the
/// mapping here prevents downstream consumers from reverse-engineering them
/// from `message`, while the fallback makes an unknown future reason explicit
/// and uncertainty-shaped instead of inventing a repair.
pub(super) fn guidance_for(diagnostic: &CoverageDiagnostic) -> crate::finding::FindingGuidance {
    use crate::finding::FindingGuidance;

    let declaration = format!("declaration `{}`", diagnostic.declaration);
    let locus = match (&diagnostic.path, diagnostic.line) {
        (Some(path), Some(line)) => format!("{path}:{line}"),
        (Some(path), None) => path.clone(),
        (None, _) => declaration.clone(),
    };
    let value = diagnostic
        .value
        .as_deref()
        .unwrap_or(&diagnostic.declaration);

    match diagnostic.reason.as_str() {
        "archetype-matches-nothing" => FindingGuidance::diagnostic(
            declaration,
            "the trace-target archetype in the module manifest",
            "confirm whether the missing document is intentional; otherwise add the document or correct the declared archetype",
        ),
        "catch-all-universal" => FindingGuidance::diagnostic(
            format!("criterion represented by `{value}` at {locus}"),
            locus,
            "review whether the criterion is intentionally universal; otherwise name a concrete supported property shape",
        ),
        "duplicate-formalizes-claim" => FindingGuidance::remedy(
            format!("id `{value}`"),
            locus,
            "name the id once per declaration; the duplicate mints no second relation",
        ),
        "formalizes-unbound" => FindingGuidance::remedy(
            "a formalizes marker",
            locus,
            "put the marker directly above the declaration it formalizes, with only blank or `//` lines between, or remove it",
        ),
        "formalizes-unknown-id" => FindingGuidance::remedy(
            format!("id `{value}`"),
            locus,
            "name a requirement or criterion id that exists in the loaded corpus; a renamed or retired id needs the marker updated",
        ),
        "function-not-evidence" => FindingGuidance::remedy(
            format!("trace marker `{value}`"),
            locus,
            "move the marker to the evidence: the header comment block of a shell script, or the body of a Go test function; any other function binds no verifies",
        ),
        "not-in-tag-channel" => FindingGuidance::remedy(
            format!("trace id `{value}`"),
            locus,
            "move the marker into the script's header comment block, before its first command; a comment elsewhere is not a tag channel",
        ),
        "outside-entry-paths" => FindingGuidance::remedy(
            format!("trace id `{value}`"),
            locus,
            "add the script's path to an `entry_paths` glob of the declared shell marker form, or remove the marker",
        ),
        "hollow-denominator" => FindingGuidance::diagnostic(
            format!("metric `{value}`"),
            "the source binding census or declared trace-tag forms",
            "inspect the binding census, its unbound example, and the declared trace-tag forms before trusting or repairing the ratio",
        ),
        "id-column-matches-nothing" => FindingGuidance::remedy(
            declaration,
            locus,
            "align the declared id_column with the table's actual identifier header",
        ),
        "id-outside-id-column" => FindingGuidance::remedy(
            format!("id `{value}`"),
            locus,
            "give the table the declared id column so that its rows are read, or correct the id if it is a reference",
        ),
        "repeated-frontmatter-key" => FindingGuidance::remedy(
            format!("frontmatter key `{value}`"),
            locus,
            "keep one of the entries, and join their values when both are meant",
        ),
        "repeated-document-id" => FindingGuidance::remedy(
            format!("id `{value}`"),
            locus,
            "give each requirement its own id, or remove the copy",
        ),
        "repeated-row-id" => FindingGuidance::remedy(
            format!("id `{value}`"),
            locus,
            "give each row its own id, or remove the copy",
        ),
        "low-symbol-binding" => FindingGuidance::diagnostic(
            format!("{value} evidence-symbol binding"),
            locus,
            "inspect the unbound example and declared trace-tag forms to distinguish sparse tagging from a marker-form mismatch",
        ),
        "marker-id-not-literal" => FindingGuidance::remedy(
            format!("argument `{value}`"),
            locus,
            "write each id as a string literal in the call itself, after the `t` of the test, in a statement of its own; the call binds none of its ids until then",
        ),
        "model-mints-nothing" => FindingGuidance::remedy(
            "the traceability model",
            "traceability.trace_targets in the module manifest",
            "declare at least one trace target, or remove the misleading traceability model if no ids should be minted",
        ),
        "no-symbol-bound" => FindingGuidance::diagnostic(
            format!("{value} evidence-symbol binding"),
            locus,
            "compare the example annotation with the declared trace-tag forms; correct the annotation or the declaration according to authored intent",
        ),
        "obligation-row-states-nothing" => FindingGuidance::remedy(
            declaration,
            locus,
            "put the id and the statement in the columns the source declares, or remove the row if it states no obligation",
        ),
        "legacy-implements-form" => FindingGuidance::remedy(
            declaration,
            locus,
            "replace the textual implements line with the attribute named in the finding value; the textual form keeps binding until then",
        ),
        "partial-implements-attribute-match" => FindingGuidance::remedy(
            declaration, locus, "make the declared implements pattern match the complete outer attribute; a substring never creates a relation",
        ),
        "partial-implements-syntax-match" => FindingGuidance::remedy(
            declaration, locus, "make the declared implements pattern match the complete decorator or wrapper callee call; a substring never creates a relation",
        ),
        "implements-syntax-unattached" => FindingGuidance::remedy(
            declaration, locus, "bind the wrapper to a const, let or var declarator as `const name = wrapper(\"ID\")(fn)`; a wrapper on a bare statement, an argument, a default export or a non-function never binds",
        ),
        "range-in-trace-tag" => FindingGuidance::remedy(
            format!("range `{value}`"),
            locus,
            "write one trace tag naming each id in the range explicitly; a range never binds, including its own endpoints",
        ),
        "unresolved-qualified-trace-id" => FindingGuidance::remedy(
            format!("trace id `{value}`"),
            locus,
            "add the repository to the corpus, correct the id to one that repository mints, or declare the prefix in `trace_id_qualifiers`",
        ),
        "section-holds-no-table" => FindingGuidance::remedy(
            declaration,
            locus,
            "add the expected table under the matched section or correct the declaration's section selector",
        ),
        "section-matches-nothing" => FindingGuidance::remedy(
            declaration,
            locus,
            "align the document heading with the declared section selector",
        ),
        "status-column-matches-nothing" => FindingGuidance::diagnostic(
            declaration,
            locus,
            "compare the configured status column with the observed table headers; rename the document column or change the configuration, and do not guess when both are plausible",
        ),
        "trace-id-outside-marker" => FindingGuidance::remedy(
            "a trace id written in a comment or docstring",
            locus,
            // The text to write is itself a comment under a comment form.
            if value.starts_with("//") || value.starts_with("/*") || value.starts_with("# ") {
                "write the id in the comment marker named in the finding, in place of this occurrence; the finding goes quiet once every occurrence is retagged"
            } else {
                "write the id in the marker named in the finding and remove it from the comment; a comment never binds, and the finding goes quiet once every occurrence is retagged"
            },
        ),
        "untracked-id-near-miss" => FindingGuidance::remedy(
            format!("trace id `{value}`"),
            locus,
            "change the annotation to the exact minted row id",
        ),
        "untracked-id-has-minted-children" => FindingGuidance::diagnostic(
            format!("trace id `{value}`"),
            locus,
            "choose the exact minted child that this evidence verifies, or correct the authored id/declaration; do not substitute a sibling merely to clear coverage",
        ),
        "uncatalogued-verification-method" => FindingGuidance::remedy(
            format!("verification method `{value}`"),
            locus,
            "add the method to the verification catalog or write an already declared method in the cell",
        ),
        "undeclared-coverage-vocabulary" => FindingGuidance::remedy(
            declaration,
            "the vocabulary_coverage field/archetype declaration in the module manifest",
            "correct the declared field/archetype or declare the referenced schema enum",
        ),
        _ => FindingGuidance::diagnostic(
            declaration,
            locus,
            "inspect the causal evidence and producer declaration before changing the source",
        ),
    }
}

/// One diagnostic for each frontmatter key that a document gives more than
/// once in one mapping: the report is computed from the last value only.
#[implements("FR-050-AC-83")]
pub(super) fn repeated_key_diagnostics(
    spec: &Spec,
    model: &TraceabilityModel,
    root: &Path,
) -> Vec<CoverageDiagnostic> {
    let exclude = ExcludeSet::compile_validated(&model.exclude);
    spec.documents()
        .iter()
        .filter(|document| !document.repeated_keys().is_empty())
        .filter(|document| !exclude.excludes(root, &document.path))
        .flat_map(|document| {
            let path = relative_path(root, &document.path);
            document
                .repeated_keys()
                .iter()
                .map(move |key| CoverageDiagnostic {
                    declaration: "frontmatter".to_string(),
                    reason: "repeated-frontmatter-key".to_string(),
                    message: format!("{path}: {key}"),
                    path: Some(path.clone()),
                    line: Some(key.line),
                    value: Some(key.path.clone()),
                    guidance: None,
                })
        })
        .collect()
}

/// One diagnostic for each requirement document whose id an earlier one has. A
/// mark names one id, so one test backs the criteria of both.
#[implements("FR-050-AC-91")]
pub(super) fn repeated_document_diagnostics(
    spec: &Spec,
    model: &TraceabilityModel,
    root: &Path,
) -> Vec<CoverageDiagnostic> {
    let sources = CriteriaSources::of(model);
    let mut holders: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for doc in spec.documents() {
        if !doc.id.is_empty() && !sources.sections_of(root, doc).is_empty() {
            let paths = holders.entry(&doc.id).or_default();
            paths.push(relative_path(root, &doc.path));
        }
    }
    let mut out = Vec::new();
    for (id, mut paths) in holders {
        paths.sort();
        let mut paths = paths.into_iter();
        let Some(first) = paths.next() else {
            continue;
        };
        out.extend(paths.map(|path| CoverageDiagnostic {
            declaration: "frontmatter".to_string(),
            reason: "repeated-document-id".to_string(),
            message: format!("{path}: {id} is the id of {first} too"),
            path: Some(path),
            line: None,
            value: Some(id.to_string()),
            guidance: None,
        }));
    }
    out
}

/// One diagnostic for each id that a trace target mints on more than one line
/// of one document: each line is counted, and one mark backs them all.
#[implements("FR-050-AC-87")]
pub(super) fn repeated_row_diagnostics(minted: &[MintedTargetRecord]) -> Vec<CoverageDiagnostic> {
    let mut lines: BTreeMap<(&str, &str, &str), BTreeSet<usize>> = BTreeMap::new();
    for record in minted {
        lines
            .entry((&record.document, &record.id, &record.target))
            .or_default()
            .insert(record.line);
    }
    lines
        .into_iter()
        .filter_map(|((path, id, target), lines)| {
            let line = *lines.iter().nth(1)?;
            Some(CoverageDiagnostic {
                declaration: target.to_string(),
                reason: "repeated-row-id".to_string(),
                message: format!("{path}: {id} is on {} lines", lines.len()),
                path: Some(path.to_string()),
                line: Some(line),
                value: Some(id.to_string()),
                guidance: None,
            })
        })
        .collect()
}

/// One diagnostic for each criterion id that a row of an earlier requirement
/// gives too: one mark backs both rows, whatever their words are. Documents
/// with one id are `repeated-document-id`, and that names their rows as well.
#[implements("FR-050-AC-92")]
pub(super) fn shared_criterion_diagnostics(
    spec: &Spec,
    model: &TraceabilityModel,
    root: &Path,
    minted: &[MintedTargetRecord],
) -> Vec<CoverageDiagnostic> {
    let criteria: BTreeSet<&str> = (model.obligations.iter())
        .filter_map(|source| source.target.as_deref())
        .collect();
    let documents: BTreeMap<String, &str> = (spec.documents().iter())
        .map(|doc| (relative_path(root, &doc.path), doc.id.as_str()))
        .collect();
    // Each row of an id by path and line, with its target.
    let mut rows: BTreeMap<&str, BTreeMap<(&str, usize), &str>> = BTreeMap::new();
    for record in minted {
        if criteria.contains(record.target.as_str()) {
            (rows.entry(&record.id).or_default())
                .insert((&record.document, record.line), &record.target);
        }
    }
    let mut out = Vec::new();
    for (id, rows) in rows {
        let mut rows = rows.into_iter();
        let Some(((first, first_line), of_first)) = rows.next() else {
            continue;
        };
        let holder = documents.get(first);
        // One place for each other document, and for each other kind of table in
        // the first one. A second row of one table has its own diagnostic.
        let mut said = BTreeSet::new();
        for ((path, line), target) in rows {
            let is_other = documents.get(path) != holder;
            let is_other_kind = path == first && target != of_first;
            if !(is_other || is_other_kind) || !said.insert((path, is_other_kind.then_some(target)))
            {
                continue;
            }
            out.push(CoverageDiagnostic {
                declaration: target.to_string(),
                reason: "repeated-row-id".to_string(),
                message: format!("{path}: {id} is a row of {first}:{first_line} too"),
                path: Some(path.to_string()),
                line: Some(line),
                value: Some(id.to_string()),
                guidance: None,
            });
        }
    }
    out
}

/// Documents whose every extractable criterion is the `universal` catch-all
/// (FR-050-AC-28, #261).
///
/// Emit one corpus-level diagnostic with a count and the first deterministic
/// locus. This keeps the result actionable without turning a descriptive shape
/// into a per-document verdict (FR-050-CON-1; rationale in CR-095).
pub(super) fn catch_all_documents(criteria: &[CriteriaCounts]) -> Vec<CoverageDiagnostic> {
    let binding: Vec<&CriteriaCounts> = criteria.iter().filter(|c| c.property_shaped > 0).collect();
    let all_universal: Vec<&CriteriaCounts> = binding
        .iter()
        .copied()
        .filter(|c| c.specific_shaped == 0)
        .collect();
    let Some(first) = all_universal.first() else {
        return Vec::new();
    };
    // `criteria` is sorted by document, so `first` is deterministic (NFR-006).
    let at = match &first.catch_all_example {
        Some(example) => {
            let id = example.row_id.as_deref().unwrap_or("its first criterion");
            match example.line {
                Some(line) => format!(" — for example `{id}` at {}:{line}", first.document),
                None => format!(" — for example `{id}` in {}", first.document),
            }
        }
        None => String::new(),
    };
    vec![CoverageDiagnostic {
        declaration: "criteria".to_string(),
        reason: "catch-all-universal".to_string(),
        message: format!(
            "{} of {} documents binding extractable criteria named a specific property \
             shape for none of them{at}; the extractable headline counts what a generator \
             could quantify over, and this is the part it could not tell you what to write",
            all_universal.len(),
            binding.len()
        ),
        path: Some(first.document.clone()),
        line: first
            .catch_all_example
            .as_ref()
            .and_then(|example| example.line),
        value: Some("coverage.specific_shaped".to_string()),
        guidance: None,
    }]
}

/// A ratio computed over a population the measurement could not read
/// (FR-063-AC-5).
///
/// The generalization of `no-symbol-bound`: that diagnostic knows it is about
/// the trace binder and can name the declared forms to check, and it stays,
/// because a finding that says what to look at beats one that says a number is
/// wrong. This one fires for any metric, including ones added later that have
/// no bespoke check of their own — which is the point of a schema invariant.
pub(super) fn hollow_denominators(metrics: &[Metric]) -> Vec<CoverageDiagnostic> {
    metrics
        .iter()
        .filter(|metric| metric.is_hollow())
        .filter_map(|metric| {
            // `is_hollow` is false for every `NotComputed`, so this destructure
            // always succeeds — `filter_map` states that rather than rendering
            // a half-sentence for a branch that cannot happen (CR-102).
            let crate::metric::Measurement::Measured {
                population,
                examined,
                ..
            } = metric.measurement
            else {
                return None;
            };
            Some(CoverageDiagnostic {
                declaration: "metrics".to_string(),
                reason: "hollow-denominator".to_string(),
                message: format!(
                    "`{}` published a ratio over {} {}{} but read none of the {} \
                     it walked, so the number is arithmetic over nothing; {}",
                    metric.name,
                    population,
                    metric.unit,
                    if population == 1 { "" } else { "s" },
                    examined,
                    metric.method
                ),
                path: None,
                line: None,
                value: Some(metric.name.clone()),
                guidance: None,
            })
        })
        .collect()
}

/// Declared methods that are in no catalog (FR-054-AC-11).
///
/// With no catalog the question is not computed. Otherwise emit one diagnostic
/// per distinct `(source, method)` decision, preserving byte identity for
/// modules that have not adopted the catalog (FR-050-AC-7; history in #179).
pub(super) fn uncatalogued_methods(
    obligations: &[crate::obligation::Obligation],
    registry: &Registry,
    retired: &[bool],
) -> Vec<CoverageDiagnostic> {
    if registry.verification_catalog().is_none() {
        return Vec::new();
    }
    let methods = registry.column_vocabulary("verification_method");
    let classes = registry.column_vocabulary("verification_class");
    let known = |declared: &str| {
        let declared = declared.trim();
        methods.iter().any(|m| m.eq_ignore_ascii_case(declared))
            || classes.iter().any(|c| c.eq_ignore_ascii_case(declared))
    };

    // (source, method) -> (row count, first document). BTreeMap so the order is
    // a property of the data rather than of the walk (NFR-006).
    let mut unknown: BTreeMap<(&str, &str), (usize, &str)> = BTreeMap::new();
    for (obligation, retired) in obligations.iter().zip(retired) {
        if *retired {
            continue;
        }
        let Some(method) = obligation.method.as_deref() else {
            continue;
        };
        if known(method) {
            continue;
        }
        let entry = unknown
            .entry((&obligation.source, method))
            .or_insert((0, &obligation.document));
        entry.0 += 1;
    }

    unknown
        .into_iter()
        .map(|((source, method), (rows, document))| CoverageDiagnostic {
            declaration: source.to_string(),
            reason: "uncatalogued-verification-method".to_string(),
            message: format!(
                "'{method}' is neither a declared verification_catalog method id nor a \
                 declared class, so nothing can say what discharging it means ({rows} \
                 row(s), first in '{document}'). Add a catalog entry, or write a \
                 declared method in the cell"
            ),
            path: Some(document.to_string()),
            line: None,
            // Verbatim — the same string the obligation records carry in
            // `method` — so the join is equality, not prose parsing
            // (FR-054-AC-12).
            value: Some(method.to_string()),
            guidance: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coverage::COVERAGE_DIAGNOSTIC_REASONS;

    #[test]
    fn every_registered_reason_has_complete_exclusive_guidance() {
        for reason in COVERAGE_DIAGNOSTIC_REASONS {
            let diagnostic = CoverageDiagnostic {
                declaration: "acceptance-criterion".to_string(),
                reason: (*reason).to_string(),
                message: "causal evidence".to_string(),
                path: Some("spec/requirements.md".to_string()),
                line: Some(12),
                value: Some("authored-value".to_string()),
                guidance: None,
            };
            let guidance = guidance_for(&diagnostic);
            assert!(!guidance.subject.trim().is_empty(), "{reason}: subject");
            assert!(
                !guidance.change_target.trim().is_empty(),
                "{reason}: change target"
            );

            let wire = serde_json::to_value(guidance).expect("guidance serializes");
            let actions = ["remedy", "next_diagnostic_step"]
                .iter()
                .filter(|key| wire.get(**key).is_some())
                .count();
            assert_eq!(actions, 1, "{reason}: exactly one action: {wire}");
        }
    }
}
