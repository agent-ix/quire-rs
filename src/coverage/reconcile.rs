//! Reconcile declared targets and references with the bound symbol graph.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

use crate::corpus::declared_tables;
use crate::corpus::spec::{fold_identity, Spec};
use crate::evidence::RowLocus;
use crate::obligation::Obligation;
use crate::registry::Registry;
use crate::symbols::trace::{
    FormalizesRelation, IdKinds, LeanCriterionIdentity, LeanFormalizationIndex, OutsideMarkerId,
    SymbolGraph, VerifiesRelation,
};
use crate::traceability::{ObligationSource, StatusClass, TraceTargetEvidence, TraceabilityModel};

use super::binding_diagnostics::{
    binding_diagnostics, call_finding_diagnostics, formalizes_diagnostics,
    legacy_implements_diagnostics, minted_child_diagnostics, near_miss_diagnostics,
    outside_marker_diagnostics, shell_finding_diagnostics,
};
use super::{
    relative, CoverageDiagnostic, CoverageMatrixClaimReason, CoverageMatrixUnbackedClaim,
    CoverageReport, CoverageTotals, GroupCounts, ImplementsRecord, MintedTargetRecord, NoSymbolRow,
    RetiredRow, SharedTraceId, SharedTraceSymbol, SkippedStatusAssessment, StatusLie, UnbackedRow,
    UndeclaredStatus, UntrackedSymbol, COVERAGE_DIAGNOSTIC_REASONS,
};

/// Whether a status cell is `planned`, `blocked` or `parked` (FR-050-AC-64):
/// ASCII case-insensitive, leading non-ASCII-alphanumeric characters ignored,
/// whole word only. The words are fixed by the engine and never consult the
/// status vocabulary.
fn is_strict_exempt_status(status: &str) -> bool {
    const WORDS: [&str; 3] = ["planned", "blocked", "parked"];
    let bytes = status.trim().as_bytes();
    let start = bytes
        .iter()
        .position(u8::is_ascii_alphanumeric)
        .unwrap_or(bytes.len());
    let rest = &bytes[start..];
    WORDS.iter().any(|word| {
        let n = word.len();
        rest.len() >= n
            && rest[..n].eq_ignore_ascii_case(word.as_bytes())
            && rest.get(n).is_none_or(|b| !b.is_ascii_alphanumeric())
    })
}

/// Whether a `formalizes` id names something in the loaded corpus (FR-094-AC-5,
/// AC-12): a minted id or a document id, either bare or qualified as
/// `ix://<org>/<repo>/<id>` and resolved the way the corpus resolves it.
#[implements("FR-094-AC-12")]
fn formalizes_id_is_known(
    spec: &Spec,
    id: &str,
    minted: impl Fn(&str) -> bool,
    named_ids: &BTreeMap<String, BTreeSet<&str>>,
) -> bool {
    let known = |bare: &str| minted(bare) || spec.by_id(bare).is_some();
    let Some(authority) = crate::corpus::resolve::ix_authority(id) else {
        return known(id);
    };
    let bare = crate::corpus::resolve::extract_target_id(id);
    spec.by_qualified_id(&authority, bare).is_some()
        || named_ids
            .get(&fold_identity(&authority))
            .is_some_and(|ids| ids.contains(bare))
        || ((0..spec.member_count()).all(|member| spec.member_identity(member).is_none())
            && known(bare))
}

/// Index exact minted ids by the member that owns each source document.
#[implements("FR-094-AC-12")]
fn named_qsl_formalization_ids<'a>(
    graph: &SymbolGraph,
    spec: &Spec,
    root: &Path,
    minted: impl Iterator<Item = &'a declared_tables::MintedId>,
    obligations: &'a [Obligation],
) -> BTreeMap<String, BTreeSet<&'a str>> {
    if !graph.formalizes.iter().any(|claim| {
        !claim.is_lean() && crate::corpus::resolve::ix_authority(&claim.trace_id).is_some()
    }) || (0..spec.member_count()).all(|member| spec.member_identity(member).is_none())
    {
        return BTreeMap::new();
    }

    let mut by_document: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for record in minted {
        by_document
            .entry(relative(root, &record.path))
            .or_default()
            .insert(&record.id);
    }
    for row in obligations {
        by_document
            .entry(row.document.clone())
            .or_default()
            .insert(&row.id);
    }
    (0..spec.member_count())
        .filter_map(|member| {
            let authority = spec.member_identity(member)?;
            let ids = spec
                .member_slots(member)
                .filter_map(|slot| by_document.get(&relative(root, &spec.doc(slot).path)))
                .flatten()
                .copied()
                .collect();
            Some((fold_identity(authority), ids))
        })
        .collect()
}

/// The obligations a run reconciles against: the evidence inventory's native
/// entries when evidence is supplied, otherwise those the model derives. The
/// one source for [`reconcile`] and [`resolve_formalizes`], so both agree on
/// which ids the corpus carries.
fn corpus_obligations(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
    evidence: Option<&crate::evidence::ReconciledEvidence<'_>>,
) -> (
    Vec<crate::obligation::Obligation>,
    Vec<crate::obligation::SkippedRow>,
) {
    // Evidence mode consumes only the native selected entries and cause report.
    // Legacy derivation would scan unselected sources and leak their skipped rows.
    match evidence {
        Some(evidence) => (
            evidence
                .input
                .inventory
                .entries()
                .map(|entry| entry.obligation().clone())
                .collect(),
            Vec::new(),
        ),
        None => crate::obligation::derive(spec, root, model),
    }
}

#[implements("FR-094-AC-21")]
fn lean_formalization_index(
    spec: &Spec,
    root: &Path,
    obligations: &[crate::obligation::Obligation],
) -> LeanFormalizationIndex {
    let authorities: BTreeMap<_, _> = (0..spec.member_count())
        .filter_map(|member| Some((spec.member_identity(member)?, spec.member_slots(member))))
        .flat_map(|(authority, slots)| {
            slots.map(move |slot| (relative(root, &spec.doc(slot).path), authority))
        })
        .collect();
    let mut index = LeanFormalizationIndex::default();
    for row in obligations {
        index.insert(
            LeanCriterionIdentity {
                source: row.source.clone(),
                document: row.document.clone(),
                id: row.id.clone(),
            },
            authorities.get(&row.document).copied(),
        );
    }
    index
}

/// Resolve the graph's `formalizes` relations against the corpus (FR-094-AC-5):
/// an id that no minted target, obligation or document carries is moved to
/// [`SymbolGraph::formalizes_unknown`].
#[implements("FR-094-AC-5", "FR-094-AC-12", "FR-094-AC-21")]
pub(super) fn resolve_formalizes(
    graph: &mut SymbolGraph,
    spec: &Spec,
    model: &TraceabilityModel,
    root: &Path,
    evidence: Option<&crate::evidence::ReconciledEvidence<'_>>,
) {
    if graph.formalizes_resolved {
        return;
    }
    if graph.formalizes.is_empty() {
        graph.formalizes_resolved = true;
        return;
    }
    let model_exclude = declared_tables::ExcludeSet::compile_validated(&model.exclude);
    let mut minted = Vec::new();
    for target in &model.trace_targets {
        let mut ctx = declared_tables::ScanContext::default();
        minted.extend(declared_tables::mint(
            spec,
            root,
            target,
            &model_exclude,
            &mut ctx,
        ));
    }
    let (obligations, _) = corpus_obligations(spec, root, model, evidence);
    let lean = if graph.formalizes.iter().any(FormalizesRelation::is_lean) {
        lean_formalization_index(spec, root, &obligations)
    } else {
        LeanFormalizationIndex::default()
    };
    let named_ids = named_qsl_formalization_ids(graph, spec, root, minted.iter(), &obligations);
    let bare_ids: BTreeSet<_> = minted
        .iter()
        .map(|record| record.id.as_str())
        .chain(obligations.iter().map(|row| row.id.as_str()))
        .collect();
    graph.retain_resolved_formalizes(lean, |id| {
        formalizes_id_is_known(spec, id, |bare| bare_ids.contains(bare), &named_ids)
    });
}

#[implements(
    "FR-050-AC-3",
    "FR-050-AC-6",
    "FR-050-AC-7",
    "FR-050-AC-23",
    "FR-050-AC-39",
    "FR-050-AC-47",
    "FR-050-AC-48",
    "FR-050-AC-49",
    "FR-050-AC-50",
    "FR-050-AC-51",
    "FR-050-AC-64",
    "FR-050-AC-71",
    "FR-050-AC-72",
    "FR-050-AC-74",
    "FR-050-AC-76",
    "FR-050-AC-86",
    "FR-078-AC-8"
)]
pub(super) fn reconcile(
    spec: &Spec,
    model: &TraceabilityModel,
    graph: &SymbolGraph,
    root: &Path,
    registry: &Registry,
    evidence: Option<&crate::evidence::ReconciledEvidence<'_>>,
) -> (
    CoverageReport,
    declared_tables::MintingCensus,
    BTreeSet<String>,
) {
    // FR-053: derived here, ahead of the untracked-symbols reconciliation
    // below, because CR-187 R2 makes an obligation's own id count as
    // declared — a tag naming one must not land in `untracked_symbols`, and
    // that filter needs the id set before it runs.
    // Evidence mode consumes only the native selected entries and cause report.
    // Legacy derivation would scan unselected sources and leak their skipped rows.
    let (obligations, skipped) = corpus_obligations(spec, root, model, evidence);
    let obligation_ids: BTreeSet<&str> = obligations.iter().map(|o| o.id.as_str()).collect();
    // CR-060: compiled once for the whole reconciliation — every declaration
    // is scoped by it.
    let model_exclude = declared_tables::ExcludeSet::compile_validated(&model.exclude);

    // ── Minted targets, grouped by their minting document ──
    let mut ctx = declared_tables::ScanContext::default();
    let mut minted: Vec<MintedTargetRecord> = Vec::new();
    let mut minted_by_target: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut all_minted_by_target: BTreeMap<&str, Vec<declared_tables::MintedId>> = BTreeMap::new();
    // Reference integrity and source-evidence coverage deliberately have
    // different populations. Every declared target id resolves references,
    // while only source targets enter the coverage denominator (#363).
    let mut declared_ids: BTreeSet<String> = BTreeSet::new();
    for target in &model.trace_targets {
        let mut reference_only_ctx = declared_tables::ScanContext::default();
        let target_ctx = if target.evidence == TraceTargetEvidence::ReferenceOnly {
            &mut reference_only_ctx
        } else {
            &mut ctx
        };
        for minted_id in declared_tables::mint(spec, root, target, &model_exclude, target_ctx) {
            all_minted_by_target
                .entry(target.name.as_str())
                .or_default()
                .push(minted_id.clone());
            declared_ids.insert(minted_id.id.clone());
            minted_by_target
                .entry(target.name.as_str())
                .or_default()
                .insert(minted_id.id.clone());
            if target.evidence == TraceTargetEvidence::ReferenceOnly {
                continue;
            }
            minted.push(MintedTargetRecord {
                document: relative(root, &minted_id.path),
                id: minted_id.id,
                target: target.name.clone(),
                line: minted_id.line,
                parent_id: minted_id.parent_id,
                parent_target: target.parent_target.clone(),
                backed: false,
                retired: false,
            });
        }
    }
    let (parented_target_groups, parent_group_diagnostics) =
        parented_target_groups(root, model, &all_minted_by_target);
    // Cache reference rows once so criterion backing and row evidence share
    // the same parsed declarations without sharing their evidence rules.
    let reference_rows = scan_reference_rows(spec, root, model, &model_exclude, &mut ctx);
    let required_reference_diagnostics =
        required_reference_diagnostics(root, model, &all_minted_by_target, &reference_rows);
    let verifies: Vec<_> = graph.verifies.iter().collect();
    let row_bindings = super::row_binding::RowBindings::from_scanned_rows(
        model,
        &reference_rows,
        &minted_by_target,
    );
    let row_verifies = row_bindings.row_evidence_relations(graph);
    let mut unbacked_claims: Vec<CoverageMatrixUnbackedClaim> = Vec::new();
    // FR-050-AC-88: a test that never runs backs nothing.
    let backed: BTreeSet<&str> = verifies
        .iter()
        .filter(|relation| !relation.ignored)
        .map(|relation| relation.trace_id.as_str())
        .collect();
    let row_backed: BTreeSet<&str> = row_verifies
        .iter()
        .filter(|relation| !relation.ignored)
        .map(|relation| relation.trace_id.as_str())
        .collect();
    // NFR-140: qualified tags resolve against the member they name.
    let qualification =
        super::qualified::Qualification::build(spec, model, graph, root, &obligations, &minted);
    for record in &mut minted {
        record.backed = backed.contains(record.id.as_str())
            || qualification.backs(&record.document, &record.id)
            || evidence.is_some_and(|evidence| {
                evidence.backs_minted(&record.document, &record.id, record.line, &record.target)
            });
    }
    minted.sort_by(|a, b| {
        (&a.target, &a.document, &a.id, a.line).cmp(&(&b.target, &b.document, &b.id, b.line))
    });

    // ── Reference rows: unbacked rows and status lies ──
    let mut unbacked_rows: Vec<UnbackedRow> = Vec::new();
    let mut status_lies: Vec<StatusLie> = Vec::new();
    let mut retired_rows: Vec<RetiredRow> = Vec::new();
    let mut retired_loci: BTreeSet<(String, usize, Option<String>)> = BTreeSet::new();
    let mut no_symbol_rows: Vec<NoSymbolRow> = Vec::new();
    let mut undeclared_statuses: Vec<UndeclaredStatus> = Vec::new();
    let mut referenced_ids: BTreeSet<String> = BTreeSet::new();
    let mut row_ids: BTreeSet<String> = BTreeSet::new();
    // Row ids of rows that carry a status cell (FR-050-AC-23, CR-087). The
    // one-id-one-symbol policy is scoped to these: a status-classed row backed
    // by any one of N binders stays green while the other N−1 rot, which is
    // the defect. An id whose rows carry no status (an acceptance criterion
    // verified by several tests) is legitimately N:1 and never reported.
    let mut status_row_ids: BTreeSet<String> = BTreeSet::new();
    // Strict exemption (FR-050-AC-64): per referenced id, whether every row
    // with its own status cell (blank included) that references it is exempt.
    let mut status_refs: BTreeMap<String, bool> = BTreeMap::new();
    // Unbacked rows with no status cell of their own, resolved from
    // `status_refs` once every row has been read.
    let mut declared_status_pending: Vec<usize> = Vec::new();

    for (declaration, scanned_rows) in model.document_references.iter().zip(&reference_rows) {
        let Some(scanned_rows) = scanned_rows else {
            continue;
        };
        let selected_status = declaration.selected_status_column(model.status.as_ref());
        let Ok(pattern) = regex::Regex::new(&declaration.pattern) else {
            continue; // patterns are validated at module load
        };
        for row in scanned_rows {
            let Some(raw_cell) = row.cell(&declaration.column) else {
                continue;
            };
            // CR-015: same normalization as FR-049, from the shared helper.
            let cell = &declared_tables::normalize_reference_cell(
                raw_cell,
                declaration.strip_annotations,
                declaration.expand_ranges,
            );
            let row_id = declaration
                .row_id_column
                .as_deref()
                .and_then(|c| row.cell(c))
                .map(str::to_string);
            if let Some(id) = &row_id {
                row_ids.insert(id.clone());
            }
            let mut ids: Vec<String> = pattern
                .captures_iter(cell)
                .filter_map(|c| c.get(1))
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            referenced_ids.extend(ids.iter().cloned());

            // Keep all referenced ids in the diagnostic, even when an
            // obligation requires evidence for its own identity.
            let mut answerable = ids.clone();
            if let Some(id) = &row_id {
                answerable.push(id.clone());
            }
            answerable.sort();
            answerable.dedup();
            ids.sort();
            ids.dedup();
            let obligation_references: Vec<_> = answerable
                .iter()
                .filter(|id| obligation_ids.contains(id.as_str()))
                .collect();
            // NFR-140: a qualified tag backs through the same rule as a bare one,
            // so the qualified form is never weaker than the bare form.
            let document = relative(root, &row.path);
            let qualified = |id: &str| qualification.backs(&document, id);
            let source_backed = match row_id.as_deref() {
                Some(id) if obligation_ids.contains(id) => backed.contains(id) || qualified(id),
                _ if !obligation_references.is_empty() => obligation_references
                    .iter()
                    .all(|id| row_backed.contains(id.as_str()) || qualified(id)),
                _ => answerable
                    .iter()
                    .any(|id| row_backed.contains(id.as_str()) || qualified(id)),
            };
            // The row as a retained claim or waiver must name it.
            let locus = declaration
                .row_id_column
                .as_deref()
                .zip(row_id.as_deref())
                .map(|(id_column, id)| RowLocus {
                    document: &document,
                    id_column,
                    id,
                    line: row.line,
                });
            let is_backed = source_backed
                || evidence
                    .zip(locus)
                    .is_some_and(|(evidence, locus)| evidence.backs_row(locus));
            let waived = evidence
                .zip(locus)
                .is_some_and(|(evidence, locus)| evidence.waives_row(locus));

            // CR-083: an undeclared status is classified **above** the backed
            // early-continue, and that placement is the whole point. Vocabulary
            // drift is a property of the declaration, not of the row's evidence:
            // a backstop that only ever sees unbacked rows is a by-product, not
            // a backstop. `class_of` has always returned `Unknown` here; until
            // now nothing asked.
            if let (Some(status), Some(selected)) = (&model.status, selected_status) {
                if let Some(value) = row.cell(selected.column()) {
                    if let Some(id) = &row_id {
                        status_row_ids.insert(id.clone());
                    }
                    if status.class_of(value) == StatusClass::Unknown {
                        undeclared_statuses.push(UndeclaredStatus {
                            reference: declaration.name.clone(),
                            document: document.clone(),
                            row_id: row_id.clone(),
                            status: value.to_string(),
                            line: Some(row.line),
                        });
                    }
                }
            }

            let own_exempt = selected_status
                .and_then(|selected| row.cell_raw(selected.column()))
                .map(is_strict_exempt_status);
            if let Some(exempt) = own_exempt {
                for id in &answerable {
                    *status_refs.entry(id.clone()).or_insert(true) &= exempt;
                }
            }

            let retirement = row
                .cell(&declaration.column)
                .and_then(|value| {
                    model
                        .vocabularies
                        .is_retired(cell)
                        .then_some((declaration.column.as_str(), value))
                })
                .or_else(|| {
                    let status = model.status.as_ref()?;
                    let column = selected_status?.column();
                    let value = row.cell(column)?;
                    (status.class_of(value) == StatusClass::Retired).then_some((column, value))
                });
            if let Some((column, value)) = retirement {
                retired_loci.insert((document.clone(), row.line, row_id.clone()));
                retired_rows.push(RetiredRow {
                    reference: declaration.name.clone(),
                    document,
                    row_id,
                    target_ids: answerable,
                    line: row.line,
                    column: column.to_string(),
                    value: value.to_string(),
                    cells: row.cells.clone(),
                });
                continue;
            }

            if is_backed {
                continue;
            }

            if own_exempt.is_none() && row_id.is_some() {
                declared_status_pending.push(unbacked_rows.len());
            }
            unbacked_rows.push(UnbackedRow {
                reference: declaration.name.clone(),
                document: document.clone(),
                row_id: row_id.clone(),
                target_ids: answerable.clone(),
                line: Some(row.line),
                strict_exempt: own_exempt.unwrap_or(false),
                waived,
            });

            // A method that mints no symbol leaves a factually unbacked row but
            // cannot be a status lie. Check both the configured type column and
            // the declaration's own method column after stripping annotations
            // (FR-050-AC-16; CR-041 and #259).
            let mints_no_symbol = |value: &str| {
                let bare = declared_tables::normalize_reference_cell(value, true, false);
                model.vocabularies.mints_no_symbol(bare.trim())
            };
            let exempting_type = model
                .vocabularies
                .test_type_column
                .as_deref()
                .and_then(|column| row.cell(column))
                .filter(|value| mints_no_symbol(value))
                .or_else(|| {
                    row.cell(&declaration.column)
                        .filter(|value| mints_no_symbol(value))
                });
            if let Some(test_type) = exempting_type {
                no_symbol_rows.push(NoSymbolRow {
                    reference: declaration.name.clone(),
                    document,
                    row_id,
                    test_type: test_type.to_string(),
                    target_ids: answerable,
                    line: Some(row.line),
                });
                continue;
            }

            // A status that classes `complete` over an unbacked row is a lie.
            if let (Some(status), Some(selected)) = (&model.status, selected_status) {
                if let Some(value) = row.cell(selected.column()) {
                    if status.class_of(value) == StatusClass::Complete {
                        status_lies.push(StatusLie {
                            reference: declaration.name.clone(),
                            document,
                            row_id,
                            status: value.to_string(),
                            target_ids: answerable,
                            line: Some(row.line),
                        });
                    }
                }
            }
        }
    }

    for index in declared_status_pending {
        let exempt = unbacked_rows[index]
            .row_id
            .as_ref()
            .and_then(|id| status_refs.get(id))
            .copied()
            .unwrap_or(false);
        unbacked_rows[index].strict_exempt = exempt;
    }
    let strict_exempt_unbacked = unbacked_rows.iter().filter(|row| row.strict_exempt).count();

    // CR-187 R2: an obligation's own id — including one minted only as an
    // obligation (an NFR-metric id, a combinatorial source's rendered id) —
    // is declared exactly like a minted trace target's id.
    let mut stated_ids = declared_ids.clone();
    stated_ids.extend(row_ids);
    stated_ids.extend(obligation_ids.iter().map(|id| (*id).to_string()));

    // ── Untracked symbols: a trace tag pointing at nothing declared ──
    let mut untracked_symbols: Vec<UntrackedSymbol> = graph
        .verifies
        .iter()
        .filter(|relation| {
            !qualification.is_qualified(&relation.trace_id)
                && !stated_ids.contains(&relation.trace_id)
                && !referenced_ids.contains(&relation.trace_id)
        })
        .map(|relation| UntrackedSymbol {
            path: relation.path.clone(),
            symbol: relation.symbol.clone(),
            trace_id: relation.trace_id.clone(),
            line: Some(relation.line),
        })
        .collect();
    retire_by_method(spec, root, model, &mut retired_loci, &mut retired_rows);
    let mut counts: BTreeMap<(String, String), (usize, usize, usize)> = BTreeMap::new();
    for entry in &mut minted {
        entry.retired = retired_at(&retired_loci, &entry.document, entry.line, &entry.id);
        let count = counts
            .entry((entry.document.clone(), entry.target.clone()))
            .or_default();
        if entry.retired {
            count.2 += 1;
        } else {
            count.1 += 1;
            count.0 += usize::from(entry.backed);
        }
    }
    retired_rows.sort_by(|a, b| {
        (&a.reference, &a.document, &a.row_id, a.line).cmp(&(
            &b.reference,
            &b.document,
            &b.row_id,
            b.line,
        ))
    });
    retired_rows.dedup();

    let groups: Vec<GroupCounts> = counts
        .into_iter()
        .map(
            |((document, target), (backed, total, retired))| GroupCounts {
                document,
                target,
                backed,
                total,
                retired,
            },
        )
        .collect();
    let totals = CoverageTotals {
        strict_exempt_unbacked,
        backed: groups.iter().map(|g| g.backed).sum(),
        total: groups.iter().map(|g| g.total).sum(),
        retired: groups.iter().map(|g| g.retired).sum(),
        ..CoverageTotals::default()
    };

    unbacked_rows.sort_by(|a, b| {
        (&a.reference, &a.document, &a.row_id, &a.target_ids).cmp(&(
            &b.reference,
            &b.document,
            &b.row_id,
            &b.target_ids,
        ))
    });
    status_lies.sort_by(|a, b| {
        (&a.reference, &a.document, &a.row_id).cmp(&(&b.reference, &b.document, &b.row_id))
    });
    no_symbol_rows.sort_by(|a, b| {
        (&a.reference, &a.document, &a.row_id).cmp(&(&b.reference, &b.document, &b.row_id))
    });
    undeclared_statuses.sort_by(|a, b| {
        (&a.reference, &a.document, &a.row_id, &a.status).cmp(&(
            &b.reference,
            &b.document,
            &b.row_id,
            &b.status,
        ))
    });
    // Two identical matching rows in one document are one defect, not two
    // records — mirrors `untracked_symbols` below (#213). Compared without
    // `line` (#210): the duplicates sit on different lines by definition, and
    // letting the line distinguish them would quietly reopen CR-086. The
    // sort above is stable, so the surviving record is the first — lowest —
    // line.
    undeclared_statuses.dedup_by(|a, b| {
        a.reference == b.reference
            && a.document == b.document
            && a.row_id == b.row_id
            && a.status == b.status
    });
    untracked_symbols
        .sort_by(|a, b| (&a.path, &a.symbol, &a.trace_id).cmp(&(&b.path, &b.symbol, &b.trace_id)));
    untracked_symbols.dedup();

    // FR-063-AC-7: read before `into_diagnostics` consumes the context. The
    // metric is built in `compute`, where every other one is.
    let minting_census = ctx.census();
    let mut unread_criteria = ctx.unread_criteria(model);
    let misspelled = declared_tables::misspelled_criteria(spec, root, model);
    let empty = declared_tables::empty_criteria(spec, root, model);
    for found in misspelled.into_iter().chain(empty) {
        if !unread_criteria
            .iter()
            .any(|unread| unread.path == found.path)
        {
            unread_criteria.push(found);
        }
    }
    ctx.drop_missing_archetypes_without_requirements(spec, model, registry);

    // CR-054: declarations that selected nothing, rendered from the one
    // shared vocabulary `quire validate` also reports them under. Already
    // sorted by `into_diagnostics`, so the order is a property of the model.
    let mut skipped_status_assessments = Vec::new();
    let mut diagnostics: Vec<CoverageDiagnostic> = ctx
        .into_diagnostics()
        .into_iter()
        .map(|(declaration, diagnostic)| {
            let (_, message) = declared_tables::scan_finding(&declaration, &diagnostic, root);
            // CR-117 made good on the note this field carried since CR-062:
            // `archetype-matches-nothing` is declaration-level and still has no
            // document to point at, while the two minting faults name the one
            // file whose heading or header row is wrong.
            let origin = diagnostic
                .document()
                .is_none()
                .then(|| registry.trace_target_origin(&declaration))
                .flatten();
            let path = diagnostic
                .document()
                .map(str::to_string)
                .or_else(|| origin.map(|origin| origin.path.display().to_string()));
            let finding = CoverageDiagnostic {
                declaration,
                reason: declared_tables::scan_reason(&diagnostic).to_string(),
                message,
                path,
                line: diagnostic
                    .line()
                    .or_else(|| origin.map(|origin| origin.line)),
                value: diagnostic.value().map(str::to_string),
                guidance: None,
            };
            if let declared_tables::ScanDiagnostic::StatusColumnMatchesNothing {
                document,
                section,
                status_column,
                configuration_path,
                columns,
                line,
            } = diagnostic
            {
                skipped_status_assessments.push(SkippedStatusAssessment {
                    reference: finding.declaration.clone(),
                    document,
                    section,
                    line,
                    status_column,
                    configuration_path: configuration_path.to_owned(),
                    columns,
                });
            }
            finding
        })
        .collect();
    diagnostics.extend(parent_group_diagnostics);
    diagnostics.extend(required_reference_diagnostics);

    // A model declared without a single trace target mints nothing at all, so
    // every ratio it reports is over an empty denominator. `is_empty()` reads
    // it as *declared* (status or trace-tag entries alone are enough), which
    // is why `ModelUndeclared` never fires for it (CR-054).
    if model.trace_targets.is_empty() {
        let origin = registry.traceability_origin();
        diagnostics.insert(
            0,
            CoverageDiagnostic {
                declaration: "traceability".to_string(),
                reason: "model-mints-nothing".to_string(),
                message: "the declared traceability model has no trace_targets, so it \
                          mints no ids and every count is over an empty denominator"
                    .to_string(),
                path: origin.map(|origin| origin.path.display().to_string()),
                line: origin.map(|origin| origin.line),
                value: None,
                guidance: None,
            },
        );
    }

    // CR-093: the binder could not read a language it was pointed at. Ordered
    // ahead of the obligation diagnostics and after the declaration-scan ones
    // because it invalidates more than either: a language that bound nothing
    // makes every unbacked row in it unreadable, not just the rows one
    // declaration selects.
    diagnostics.extend(binding_diagnostics(&graph.binding_census));
    diagnostics.extend(qualification.diagnostics());

    // CR-215: an id written in a comment or docstring, which never binds.
    // Ordered immediately after the census diagnostics: they read a
    // denominator this is the explanation for, since a repository still on
    // textual tags reports its tests as unbound.
    // Only a kind the declared targets mint is a trace id (CR-215): `CR-`,
    // `PLAT-` and a bare `AC-` in a comment are not.
    let id_kinds = IdKinds::from_minted(&declared_ids);
    let outside_marker: Vec<OutsideMarkerId> = graph
        .outside_marker
        .iter()
        .filter(|found| id_kinds.admits(&found.trace_id))
        .cloned()
        .collect();
    diagnostics.extend(outside_marker_diagnostics(&outside_marker, model));
    unbacked_claims.extend(
        outside_marker
            .iter()
            .filter(|finding| {
                model
                    .trace_tags
                    .markers
                    .iter()
                    .any(|marker| marker.language == finding.language)
            })
            .map(|finding| CoverageMatrixUnbackedClaim {
                reason: CoverageMatrixClaimReason::UnmarkedTraceId,
                id: finding.trace_id.clone(),
                path: finding.path.clone(),
                line: finding.line,
                symbol: finding.symbol.clone(),
            }),
    );

    // FR-051-AC-39, AC-44: a shell marker that matched and bound nothing.
    diagnostics.extend(shell_finding_diagnostics(&graph.shell_findings));
    diagnostics.extend(call_finding_diagnostics(&graph.call_findings));

    // FR-094: a `formalizes` marker that bound nothing or names an absent id.
    // A graph `resolve_formalizes` already ran over holds only known ids; its
    // dropped ones are diagnosed from `formalizes_unknown`. Otherwise this
    // run's own id sets decide, the same ones a resolve would have used.
    let lean = (!graph.formalizes_resolved
        && graph.formalizes.iter().any(FormalizesRelation::is_lean))
    .then(|| lean_formalization_index(spec, root, &obligations));
    let named_ids = if graph.formalizes_resolved {
        BTreeMap::new()
    } else {
        named_qsl_formalization_ids(
            graph,
            spec,
            root,
            all_minted_by_target.values().flatten(),
            &obligations,
        )
    };
    diagnostics.extend(formalizes_diagnostics(graph, |relation| {
        if graph.formalizes_resolved {
            true
        } else if relation.is_lean() {
            lean.as_ref()
                .and_then(|index| index.resolve(&relation.trace_id))
                .is_some()
        } else {
            formalizes_id_is_known(
                spec,
                &relation.trace_id,
                |bare| declared_ids.contains(bare) || obligation_ids.contains(bare),
                &named_ids,
            )
        }
    }));

    // #307: the two halves of one mistake, already in the payload, joined at
    // last. Ordered after the census diagnostics for the same reason as #312 —
    // this is the case they cannot see, because from their vantage point the
    // binding worked.
    diagnostics.extend(near_miss_diagnostics(&untracked_symbols, &unbacked_rows));

    // #328: a bound coarse id and the exact child ids the model really mints
    // were already in this reconciliation. Join them into an actionable
    // finding without treating the parent as evidence for every child.
    let source_target_ids: BTreeSet<String> = minted.iter().map(|row| row.id.clone()).collect();
    diagnostics.extend(minted_child_diagnostics(
        &untracked_symbols,
        &source_target_ids,
    ));

    // FR-053-AC-8: a row whose statement cell is empty contributes no record,
    // and the AC says it is skipped **with a diagnostic**. It was not — the
    // second half of `derive`'s return was dropped here, so the only surface
    // that ever named a skipped row was a unit test calling `derive` directly
    // (CR-063). An authoring error nobody is told about is an authoring error
    // nobody fixes.
    diagnostics.extend(skipped.iter().map(|row| CoverageDiagnostic {
        declaration: row.source.clone(),
        reason: "obligation-row-states-nothing".to_string(),
        message: format!(
            "row {} of '{}'{} states no obligation: the source's statement column is empty, \
             or the table lacks that column or the id column, so the row mints no record",
            row.row,
            row.document,
            row.value
                .as_ref()
                .map(|value| format!(" ('{value}')"))
                .unwrap_or_default()
        ),
        path: Some(row.document.clone()),
        line: Some(row.line),
        value: row.value.clone(),
        guidance: None,
    }));

    // CR-187, FR-050-AC-50: a range written inside a source marker or a
    // textual `implements` use binds no id and is reported once per
    // occurrence, advisory (FR-057 `warning`), naming the file, the line, the
    // qualified symbol and the literal range text.
    diagnostics.extend(
        graph
            .range_diagnostics
            .iter()
            .map(|range| CoverageDiagnostic {
                declaration: range.symbol.clone(),
                reason: "range-in-trace-tag".to_string(),
                message: format!(
                    "`{}` in {}:{} names a range, which binds no id — including its own \
             endpoints; write one trace tag naming each id explicitly",
                    range.range_text, range.path, range.line
                ),
                path: Some(range.path.clone()),
                line: Some(range.line),
                value: Some(range.range_text.clone()),
                guidance: None,
            }),
    );

    diagnostics.extend(graph.partial_attribute_matches.iter().map(|finding| CoverageDiagnostic {
        declaration: finding.form.clone(),
        reason: "partial-implements-attribute-match".to_string(),
        message: format!("form '{}' matched only part of attribute {} on {} at {}:{}; match the complete attribute", finding.form, finding.attribute, finding.symbol, finding.path, finding.line),
        path: Some(finding.path.clone()), line: Some(finding.line),
        value: Some(finding.attribute.clone()), guidance: None,
    }));

    diagnostics.extend(graph.partial_syntax_matches.iter().map(|finding| CoverageDiagnostic {
        declaration: finding.form.clone(),
        reason: "partial-implements-syntax-match".to_string(),
        message: format!("form '{}' matched only part of {} on {} at {}:{}; match the complete candidate", finding.form, finding.attribute, finding.symbol, finding.path, finding.line),
        path: Some(finding.path.clone()), line: Some(finding.line),
        value: Some(finding.attribute.clone()), guidance: None,
    }));

    diagnostics.extend(graph.unattached_syntax.iter().map(|finding| CoverageDiagnostic {
        declaration: finding.form.clone(),
        reason: "implements-syntax-unattached".to_string(),
        message: format!("form '{}' names {} at {}:{}, but no wrapper chain attaches it to a const, let or var declarator, so it binds nothing", finding.form, finding.candidate, finding.path, finding.line),
        path: Some(finding.path.clone()), line: Some(finding.line),
        value: Some(finding.candidate.clone()), guidance: None,
    }));

    diagnostics.extend(legacy_implements_diagnostics(
        &graph.legacy_implements,
        model,
    ));

    // ── Shared trace ids: one id bound by several distinct symbols ──
    // (FR-050-AC-23, CR-087). Scoped to ids that are row ids of
    // status-carrying rows — the population where N binders let a green row
    // rot N−1 tests deep. Grouped through BTree collections so the record
    // order — and inside each record the symbol order — is a property of the
    // data, not of the walk (NFR-006). Distinctness is `(path, symbol)`: the
    // same symbol binding one id through two declared forms (or a duplicated
    // in-symbol id, FR-051's dedup) is one binder, not a shared id.
    let mut binders: BTreeMap<&str, BTreeSet<(&str, &str)>> = BTreeMap::new();
    for relation in &row_verifies {
        if !status_row_ids.contains(&relation.trace_id) {
            continue;
        }
        binders
            .entry(relation.trace_id.as_str())
            .or_default()
            .insert((relation.path.as_str(), relation.symbol.as_str()));
    }
    let shared_trace_ids: Vec<SharedTraceId> = binders
        .into_iter()
        .filter(|(_, symbols)| symbols.len() > 1)
        .map(|(trace_id, symbols)| SharedTraceId {
            trace_id: trace_id.to_string(),
            symbols: symbols
                .into_iter()
                .map(|(path, symbol)| SharedTraceSymbol {
                    path: path.to_string(),
                    symbol: symbol.to_string(),
                })
                .collect(),
        })
        .collect();

    // CR-187: the computed coverage_matrix, built from the obligation
    // population alone (FR-050-AC-47..49) — never the trace-target set.
    let retired_obligations =
        retired_obligation_flags(spec, root, model, &obligations, &retired_loci);
    let matrix = coverage_matrix(
        spec,
        root,
        &obligations,
        &verifies,
        &unbacked_claims,
        model,
        &retired_obligations,
        &inspected_ids(model, &reference_rows),
        evidence,
        &qualification,
    );
    diagnostics.extend(super::diagnostics::uncatalogued_methods(
        &obligations,
        registry,
        &retired_obligations,
    ));

    let report = CoverageReport {
        unbacked_rows,
        status_lies,
        skipped_status_assessments,
        retired_rows,
        no_symbol_rows,
        undeclared_statuses,
        untracked_symbols,
        shared_trace_ids,
        groups,
        minted_targets: minted,
        parented_target_groups,
        // CR-028: filled by `compute`, which holds the `Registry` this
        // reconciliation deliberately does not take.
        criteria: Vec::new(),
        // FR-059-AC-9 (CR-091): likewise filled by `compute` — the vocabulary
        // lives in an archetype's frontmatter schema, which only the
        // `Registry` can read.
        vocabulary_coverage: Vec::new(),
        // FR-090: likewise filled by `compute`.
        carried_vocabulary: BTreeMap::new(),
        diagnostics,
        diagnostic_reason_registry: COVERAGE_DIAGNOSTIC_REASONS
            .iter()
            .map(|reason| (*reason).to_string())
            .collect(),
        obligations,
        coverage_matrix: matrix,
        evidence_results: evidence.map(|evidence| evidence.results.clone()),
        record_binders: evidence.map(|evidence| evidence.all_binders()),
        inventory_causes: evidence.map(|evidence| {
            evidence
                .input
                .inventory
                .causes()
                .iter()
                .map(|cause| crate::evidence::InventoryCauseReport {
                    code: cause.code(),
                    source: cause.source_name().map(str::to_string),
                    document: cause
                        .document()
                        .map(|path| path.to_string_lossy().into_owned()),
                    row: cause.row(),
                    line: cause.line(),
                    detail: format!("{:?}", cause.detail()),
                })
                .collect()
        }),
        // FR-062. Carried through to the JSON so a consumer can scope work by
        // requirement; deliberately NOT folded into `totals`, `backed` or
        // `untracked_symbols` — scope is not evidence.
        implements: graph
            .implements
            .iter()
            .map(|relation| ImplementsRecord {
                path: relation.path.clone(),
                symbol: relation.symbol.clone(),
                trace_id: relation.trace_id.clone(),
                form: relation.form.clone(),
            })
            .collect(),
        // FR-050-AC-24 (#215): what the declared `source_exclude` subtracted,
        // carried by the graph because this reconciliation never sees the
        // extraction itself.
        excluded_source_files: graph.excluded_source_files,
        ignored_source_files: graph.ignored_source_files,
        // FR-050-AC-27 (CR-093): the premise, carried whether or not it holds.
        binding_census: graph.binding_census.clone(),
        // FR-050-AC-39 (#362): engine-owned annotation parsing, exposed so a
        // census can join an unread authored id to its matrix row without
        // reimplementing the language adapters.
        unmatched_tags: graph
            .unmatched_tags
            .iter()
            .filter(|tag| id_kinds.admits(&tag.trace_id))
            .cloned()
            .collect(),
        // FR-063: filled by `compute`, which is where the criteria totals one
        // of these metrics describes are set.
        metrics: Vec::new(),
        // FR-064: carried by the graph, because the binder is where the
        // extraction and the symbol kinds are both in hand.
        suspicions: graph.suspicions.clone(),
        // Filled by `compute`, which holds the `Registry`.
        unread_documents: unread_criteria,
        unread_sources: graph.unread_sources.clone(),
        totals,
    };
    (report, minting_census, stated_ids)
}

fn scan_reference_rows(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
    model_exclude: &declared_tables::ExcludeSet,
    ctx: &mut declared_tables::ScanContext,
) -> Vec<Option<Vec<declared_tables::ScannedRow>>> {
    model
        .document_references
        .iter()
        .map(|declaration| {
            regex::Regex::new(&declaration.pattern).ok()?;
            let exclude = declared_tables::ExcludeSet::compile_validated(&declaration.exclude);
            let selected_status = declaration.selected_status_column(model.status.as_ref());
            Some(declared_tables::scan(
                spec,
                root,
                declared_tables::DeclaredScope {
                    name: &declaration.name,
                    archetype: &declaration.archetype,
                    exclude: &exclude,
                    model_exclude,
                    mints: None,
                    status_column: selected_status,
                    kind_column: None,
                    target_required: false,
                },
                &declaration.section,
                ctx,
            ))
        })
        .collect()
}

#[implements("FR-050-AC-71", "FR-050-AC-74")]
fn parented_target_groups(
    root: &Path,
    model: &TraceabilityModel,
    minted: &BTreeMap<&str, Vec<declared_tables::MintedId>>,
) -> (Vec<super::ParentedTargetGroup>, Vec<CoverageDiagnostic>) {
    let mut groups = Vec::new();
    let mut diagnostics = Vec::new();
    for child_target in &model.trace_targets {
        let Some(parent_target_name) = child_target.parent_target.as_deref() else {
            continue;
        };
        let parents = minted
            .get(parent_target_name)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let children = minted
            .get(child_target.name.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        for parent in parents {
            let mut child_ids: Vec<String> = children
                .iter()
                .filter(|child| {
                    child.parent_id.as_deref() == Some(parent.id.as_str())
                        && child.path == parent.path
                })
                .map(|child| child.id.clone())
                .collect();
            child_ids.sort();
            groups.push(super::ParentedTargetGroup {
                parent_target: parent_target_name.to_string(),
                parent_id: parent.id.clone(),
                parent_document: declared_tables::relative_path(root, &parent.path),
                child_target: child_target.name.clone(),
                child_ids: child_ids.clone(),
            });
            if child_ids.is_empty() {
                diagnostics.push(CoverageDiagnostic {
                    declaration: child_target.name.clone(),
                    reason: "parent-target-has-no-children".to_string(),
                    message: format!(
                        "parent '{}' minted by target '{}' has no rows in child target '{}'",
                        parent.id, parent_target_name, child_target.name
                    ),
                    path: Some(declared_tables::relative_path(root, &parent.path)),
                    line: Some(parent.line),
                    value: Some(parent.id.clone()),
                    guidance: None,
                });
            } else if let Some(warning) = &child_target.all_children_value_warning {
                let values: Vec<Option<&str>> = children
                    .iter()
                    .filter(|child| {
                        child.parent_id.as_deref() == Some(parent.id.as_str())
                            && child.path == parent.path
                    })
                    .map(|child| child.child_group_value.as_deref())
                    .collect();
                if values
                    .iter()
                    .all(|value| value.is_some_and(|value| value.trim() == warning.value.trim()))
                {
                    diagnostics.push(CoverageDiagnostic {
                        declaration: child_target.name.clone(),
                        reason: "parent-children-all-match".to_string(),
                        message: format!(
                            "parent '{}' has only child rows whose '{}' is '{}'",
                            parent.id, warning.column, warning.value
                        ),
                        path: Some(declared_tables::relative_path(root, &parent.path)),
                        line: Some(parent.line),
                        value: Some(warning.value.clone()),
                        guidance: None,
                    });
                }
            }
        }
    }
    groups.sort_by(|left, right| {
        (
            &left.parent_target,
            &left.parent_document,
            &left.parent_id,
            &left.child_target,
        )
            .cmp(&(
                &right.parent_target,
                &right.parent_document,
                &right.parent_id,
                &right.child_target,
            ))
    });
    diagnostics.sort_by(|left, right| {
        (&left.path, &left.declaration, &left.value, &left.reason).cmp(&(
            &right.path,
            &right.declaration,
            &right.value,
            &right.reason,
        ))
    });
    (groups, diagnostics)
}

#[implements("FR-050-AC-72")]
fn required_reference_diagnostics(
    root: &Path,
    model: &TraceabilityModel,
    minted: &BTreeMap<&str, Vec<declared_tables::MintedId>>,
    reference_rows: &[Option<Vec<declared_tables::ScannedRow>>],
) -> Vec<CoverageDiagnostic> {
    let mut diagnostics = Vec::new();
    for target in &model.trace_targets {
        let Some(ids) = minted.get(target.name.as_str()) else {
            continue;
        };
        for reference_name in &target.required_references {
            let Some((index, reference)) = model
                .document_references
                .iter()
                .enumerate()
                .find(|(_, reference)| reference.name == *reference_name)
            else {
                continue;
            };
            if !reference.targets.iter().any(|name| name == &target.name) {
                continue;
            }
            let Some(rows) = reference_rows.get(index).and_then(Option::as_ref) else {
                continue;
            };
            let Ok(pattern) = regex::Regex::new(&reference.pattern) else {
                continue;
            };
            let mut referenced = BTreeSet::new();
            for row in rows {
                let Some(raw) = row.cell(&reference.column) else {
                    continue;
                };
                let normalized = declared_tables::normalize_reference_cell(
                    raw,
                    reference.strip_annotations,
                    reference.expand_ranges,
                );
                for captures in pattern.captures_iter(&normalized) {
                    if let Some(id) = captures.get(1).map(|value| value.as_str().trim()) {
                        if !id.is_empty() {
                            referenced.insert(id.to_string());
                        }
                    }
                }
            }
            for id in ids.iter().filter(|id| !referenced.contains(&id.id)) {
                diagnostics.push(CoverageDiagnostic {
                    declaration: target.name.clone(),
                    reason: "target-id-unreferenced".to_string(),
                    message: format!(
                        "id '{}' minted by target '{}' is not referenced by document reference '{}'",
                        id.id, target.name, reference.name
                    ),
                    path: Some(declared_tables::relative_path(root, &id.path)),
                    line: Some(id.line),
                    value: Some(id.id.clone()),
                    guidance: None,
                });
            }
        }
    }
    diagnostics.sort_by(|left, right| {
        (&left.path, &left.declaration, &left.value, &left.reason).cmp(&(
            &right.path,
            &right.declaration,
            &right.value,
            &right.reason,
        ))
    });
    diagnostics
}

/// The ids an inspection record is kept for: named by a row whose `Verdict` is
/// `Pass`, and by none whose `Verdict` is `Fail`, in any reference declared for
/// the archetype `Inspections`.
#[implements("FR-050-AC-85")]
fn inspected_ids(
    model: &TraceabilityModel,
    reference_rows: &[Option<Vec<declared_tables::ScannedRow>>],
) -> BTreeSet<String> {
    let mut passed = BTreeSet::new();
    let mut failed = BTreeSet::new();
    for (declaration, rows) in model.document_references.iter().zip(reference_rows) {
        if declaration.archetype != "Inspections" {
            continue;
        }
        let Ok(pattern) = regex::Regex::new(&declaration.pattern) else {
            continue;
        };
        for row in rows.iter().flatten() {
            let ids = match row.cell("Verdict").map(str::trim) {
                Some("Pass") => &mut passed,
                Some("Fail") => &mut failed,
                _ => continue,
            };
            let Some(cell) = row.cell(&declaration.column) else {
                continue;
            };
            let cell = declared_tables::normalize_reference_cell(
                cell,
                declaration.strip_annotations,
                declaration.expand_ranges,
            );
            ids.extend(
                pattern
                    .captures_iter(&cell)
                    .filter_map(|captures| captures.get(1))
                    // After a `/` the id is another bundle's.
                    .filter(|id| !cell[..id.start()].ends_with('/'))
                    .map(|id| id.as_str().trim().to_string()),
            );
        }
    }
    &passed - &failed
}

/// Build `coverage_matrix` (CR-187, FR-050-AC-47..49): the derived obligation
/// population, grouped by its own `document` field, each criterion carrying
/// its binding test symbols and a computed static status.
///
/// Population is the obligation set alone — never a minted trace target by
/// itself (FR-050-AC-47): `test-case`, `suite` and `inspection` targets never
/// become a criterion, only a module's declared `obligations:` sources decide
/// what counts.
#[implements("FR-050-AC-48")]
#[allow(clippy::too_many_arguments)] // one derived input per matrix source; a bundle would only rename them
fn coverage_matrix(
    spec: &Spec,
    root: &Path,
    obligations: &[crate::obligation::Obligation],
    verifies: &[&VerifiesRelation],
    unbacked_claims: &[CoverageMatrixUnbackedClaim],
    model: &TraceabilityModel,
    retired: &[bool],
    inspected: &BTreeSet<String>,
    evidence: Option<&crate::evidence::ReconciledEvidence<'_>>,
    qualification: &super::qualified::Qualification<'_>,
) -> Vec<super::CoverageMatrixRequirement> {
    use super::{
        CoverageMatrixBinder, CoverageMatrixCriterion, CoverageMatrixRequirement,
        CoverageMatrixStatus,
    };

    let mut claims_by_id: BTreeMap<&str, Vec<CoverageMatrixUnbackedClaim>> = BTreeMap::new();
    for claim in unbacked_claims {
        claims_by_id
            .entry(claim.id.as_str())
            .or_default()
            .push(claim.clone());
    }

    let project_roots: BTreeSet<PathBuf> = obligations
        .iter()
        .map(|obligation| project_root_of_document(&obligation.document))
        .collect();
    // For qualified ids (NFR-140): the projects of one member that state a
    // criterion with this id, and whether their `spec` folder does. A document
    // outside every `spec` folder counts to the project around it.
    let spec_roots: BTreeSet<PathBuf> = obligations
        .iter()
        .filter(|obligation| in_spec_folder(&obligation.document))
        .map(|obligation| project_root_of_document(&obligation.document))
        .collect();
    let owner = |document: &str| {
        if in_spec_folder(document) {
            return project_root_of_document(document);
        }
        project_root_of_source(document, &spec_roots)
            .cloned()
            .unwrap_or_default()
    };
    let mut holders: BTreeMap<(&str, &str), BTreeMap<PathBuf, bool>> = BTreeMap::new();
    for obligation in obligations {
        if let Some(member) = qualification.member_of(&obligation.document) {
            *holders
                .entry((member, obligation.id.as_str()))
                .or_default()
                .entry(owner(&obligation.document))
                .or_default() |= in_spec_folder(&obligation.document);
        }
    }

    // Binders per obligation id, deduped by (path, line, column) and scoped
    // to the project that owns the criterion document. A nested project's
    // source is not evidence for an outer project's same-id criterion.
    let mut binders_by_id: BTreeMap<&str, BTreeMap<(&str, usize, usize), CoverageMatrixBinder>> =
        BTreeMap::new();
    for relation in verifies {
        binders_by_id
            .entry(relation.trace_id.as_str())
            .or_default()
            .entry((relation.path.as_str(), relation.line, relation.column))
            .or_insert_with(|| CoverageMatrixBinder {
                path: relation.path.clone(),
                line: relation.line,
                column: relation.column,
                qualified_name: relation.symbol.clone(),
                kind: relation.kind.as_str().to_string(),
                ignored: relation.ignored,
                gated: relation.gated,
            });
    }

    // Grouped by document while preserving `obligations`' own order: that
    // order is already (declaration order, document path, row ordinal), so
    // extending each document's group in encounter order is exactly
    // "restricted to that document, in declaration order" (FR-050-AC-48). The
    // final `BTreeMap` sorts the groups themselves by `document`, without
    // disturbing the order criteria were pushed within each one.
    let mut by_document: BTreeMap<&str, Vec<CoverageMatrixCriterion>> = BTreeMap::new();
    for (index, (obligation, retired)) in obligations.iter().zip(retired).enumerate() {
        let record_binders = evidence.map(|evidence| {
            evidence
                .input
                .inventory
                .entries()
                .nth(index)
                .map(|entry| evidence.binders(entry.identity().into()))
                .unwrap_or_default()
        });
        let obligation_root = project_root_of_document(&obligation.document);
        let belongs_to_project =
            |path: &str| project_root_of_source(path, &project_roots) == Some(&obligation_root);
        let mut by_site: BTreeMap<(&str, usize, usize), CoverageMatrixBinder> = binders_by_id
            .get(obligation.id.as_str())
            .into_iter()
            .flat_map(|binders| binders.iter())
            .filter(|(_, binder)| belongs_to_project(&binder.path))
            .map(|(key, binder)| (*key, binder.clone()))
            .collect();
        let holders = qualification
            .member_of(&obligation.document)
            .and_then(|member| holders.get(&(member, obligation.id.as_str())));
        // A qualified id in a project that states it means the criterion of
        // that project. From anywhere else it means the one of the project
        // around all others of the member that state it, and with no such
        // project it binds nothing. Within a project the `spec` folder comes
        // first.
        let owner = owner(&obligation.document);
        let named = |path: &str| {
            belongs_to_project(path)
                || holders.is_some_and(|holders| {
                    let first = in_spec_folder(&obligation.document) || !holders[&owner];
                    first
                        && match project_root_of_source(path, &project_roots) {
                            Some(own) if holders.contains_key(own) => own == &owner,
                            _ => holders.keys().all(|root| root.starts_with(&owner)),
                        }
                })
        };
        for relation in qualification
            .binders(&obligation.document, &obligation.id)
            .iter()
            .filter(|relation| named(&relation.path))
        {
            by_site
                .entry((relation.path.as_str(), relation.line, relation.column))
                .or_insert_with(|| CoverageMatrixBinder {
                    path: relation.path.clone(),
                    line: relation.line,
                    column: relation.column,
                    qualified_name: relation.symbol.clone(),
                    kind: relation.kind.as_str().to_string(),
                    ignored: relation.ignored,
                    gated: relation.gated,
                });
        }
        let mut binders: Vec<CoverageMatrixBinder> = by_site.into_values().collect();
        binders.sort_by(|a, b| {
            (&a.path, a.line, a.column, &a.qualified_name, &a.kind).cmp(&(
                &b.path,
                b.line,
                b.column,
                &b.qualified_name,
                &b.kind,
            ))
        });

        // A live criterion's method exemption takes precedence over binder count.
        let status = if *retired {
            CoverageMatrixStatus::Retired
        } else if record_binders
            .as_ref()
            .is_some_and(|binders| !binders.is_empty())
        {
            CoverageMatrixStatus::QualifiedRecord
        } else if obligation
            .method
            .as_deref()
            .is_some_and(|m| model.vocabularies.mints_no_symbol(m))
        {
            CoverageMatrixStatus::MethodWithoutSymbol
        } else if binders.is_empty() && inspected.contains(&obligation.id) {
            CoverageMatrixStatus::InspectionRecord
        } else if binders.is_empty() {
            CoverageMatrixStatus::Untagged
        } else if binders.iter().all(|b| b.ignored) {
            CoverageMatrixStatus::TaggedByIgnoredTest
        } else if binders.iter().all(|b| b.ignored || b.gated) {
            CoverageMatrixStatus::Gated
        } else {
            CoverageMatrixStatus::Tagged
        };

        let mut criterion_claims = claims_by_id
            .get(obligation.id.as_str())
            .cloned()
            .unwrap_or_default();
        CoverageMatrixUnbackedClaim::sort_and_dedup(&mut criterion_claims);

        let criterion = CoverageMatrixCriterion {
            id: obligation.id.clone(),
            statement: obligation.statement.clone(),
            method: obligation.method.clone(),
            binders,
            unbacked_claims: criterion_claims,
            record_binders,
            identity: evidence.and_then(|evidence| {
                evidence.input.inventory.entries().nth(index).map(|entry| {
                    let mut locus = crate::evidence::TargetLocus::from(entry.identity());
                    locus.line = entry.line();
                    locus
                })
            }),
            status,
        };
        by_document
            .entry(obligation.document.as_str())
            .or_default()
            .push(criterion);
    }

    // FR-082: each document's frontmatter criticality, joined on the same
    // scope-relative path the obligations carry.
    let criticality_by_document: BTreeMap<String, _> = spec
        .documents()
        .iter()
        .filter_map(|doc| {
            Some((
                declared_tables::relative_path(root, &doc.path),
                super::document_criticality(doc)?,
            ))
        })
        .collect();
    // FR-090: the declared carried fields, joined on the same path.
    let carried_by_document = super::carried_values(spec, root, model);
    // FR-050-AC-48: requirements ordered by `document` — the same path every
    // other list on this report already sorts by. The `BTreeMap` sorts the
    // groups themselves; each group's own `Vec` keeps the push order above,
    // which is `obligations`' own (declaration order, row ordinal) restricted
    // to that document.
    by_document
        .into_iter()
        .map(|(document, criteria)| CoverageMatrixRequirement {
            criticality: criticality_by_document.get(document).cloned(),
            carried: carried_by_document.get(document).cloned(),
            document: document.to_string(),
            criteria,
        })
        .collect()
}

/// The project root is the path before the final `spec` directory in a
/// scope-relative obligation document path. Top-level documents belong to
/// the empty root; `examples/project/spec/FR.md` belongs to `examples/project`.
fn project_root_of_document(document: &str) -> PathBuf {
    let mut path = PathBuf::new();
    let mut project_root = PathBuf::new();
    for component in Path::new(document).components() {
        if component.as_os_str() == "spec" {
            project_root.clone_from(&path);
        }
        path.push(component);
    }
    project_root
}

/// The deepest known project root that contains a scope-relative source path.
fn project_root_of_source<'a>(
    source: &str,
    project_roots: &'a BTreeSet<PathBuf>,
) -> Option<&'a PathBuf> {
    let source = Path::new(source);
    project_roots
        .iter()
        .filter(|root| source.starts_with(root))
        .max_by_key(|root| root.components().count())
}

/// Whether a document stands in a `spec` folder.
fn in_spec_folder(document: &str) -> bool {
    Path::new(document)
        .parent()
        .is_some_and(|folder| folder.iter().any(|part| part == "spec"))
}

/// Whether the declaring row is retired, matching an own id when one is stated.
fn retired_at(
    retired: &BTreeSet<(String, usize, Option<String>)>,
    document: &str,
    line: usize,
    id: &str,
) -> bool {
    retired.contains(&(document.to_string(), line, Some(id.to_string())))
        || retired.contains(&(document.to_string(), line, None))
}

/// The declared rows one row-per-obligation source reads, with the id column a
/// target-bound source names. `None` for a source with no single declaring row.
fn obligation_source_rows<'a>(
    spec: &Spec,
    root: &Path,
    model: &'a TraceabilityModel,
    source: &'a ObligationSource,
    model_exclude: &declared_tables::ExcludeSet,
    ctx: &mut declared_tables::ScanContext,
) -> Option<(Vec<declared_tables::ScannedRow>, Option<&'a str>)> {
    // An aggregate obligation has no single declaring row to retire.
    if source.combinatorial.is_some() {
        return None;
    }
    let target = source.target.as_ref().and_then(|name| {
        model
            .trace_targets
            .iter()
            .find(|target| &target.name == name)
    });
    let (archetype, section, id_column) = match target {
        // Load validation admits only table-row targets here.
        Some(target) => (
            target.archetype.as_str(),
            target
                .section
                .as_ref()
                .expect("validated table target section"),
            Some(target.id_column()?),
        ),
        None => (source.archetype.as_deref()?, source.section.as_ref()?, None),
    };
    let exclude = declared_tables::ExcludeSet::compile_validated(&source.exclude);
    let rows = declared_tables::scan(
        spec,
        root,
        declared_tables::DeclaredScope {
            name: &source.name,
            archetype,
            exclude: &exclude,
            model_exclude,
            mints: None,
            status_column: None,
            kind_column: None,
            target_required: false,
        },
        section,
        ctx,
    );
    Some((rows, id_column))
}

/// Retire every row whose own declared verification method is a retirement
/// value, whether or not a reference declaration reads its table: constraint
/// and metric rows are obligation sources only. Rows a reference declaration
/// already retired are not recorded twice.
#[implements("FR-050-AC-75")]
fn retire_by_method(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
    retired: &mut BTreeSet<(String, usize, Option<String>)>,
    retired_rows: &mut Vec<RetiredRow>,
) {
    if model.vocabularies.retired.is_empty() {
        return;
    }
    let mut loci: BTreeSet<(String, usize)> = retired
        .iter()
        .map(|(document, line, _)| (document.clone(), *line))
        .collect();
    let model_exclude = declared_tables::ExcludeSet::compile_validated(&model.exclude);
    let mut ctx = declared_tables::ScanContext::default();
    for source in &model.obligations {
        let Some(method_column) = source.method_column.as_deref() else {
            continue;
        };
        let Some((rows, id_column)) =
            obligation_source_rows(spec, root, model, source, &model_exclude, &mut ctx)
        else {
            continue;
        };
        for row in rows {
            let Some(value) = row.cell(method_column).filter(|cell| {
                crate::obligation::method_of(cell)
                    .is_some_and(|method| model.vocabularies.is_retired(&method))
            }) else {
                continue;
            };
            let row_id = match id_column {
                Some(column) => match row.cell(column) {
                    Some(id) => Some(id.to_string()),
                    None => continue,
                },
                None => None,
            };
            let document = relative(root, &row.path);
            if !loci.insert((document.clone(), row.line)) {
                continue;
            }
            retired.insert((document.clone(), row.line, row_id.clone()));
            retired_rows.push(RetiredRow {
                reference: source.name.clone(),
                document,
                target_ids: row_id.iter().cloned().collect(),
                row_id,
                line: row.line,
                column: method_column.to_string(),
                value: value.to_string(),
                cells: row.cells.clone(),
            });
        }
    }
}

/// Join retirement to selected obligation rows without changing their population.
#[implements("FR-050-AC-56")]
fn retired_obligation_flags(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
    obligations: &[crate::obligation::Obligation],
    retired: &BTreeSet<(String, usize, Option<String>)>,
) -> Vec<bool> {
    if retired.is_empty() {
        return vec![false; obligations.len()];
    }
    type RowIdentity = (String, String, String);
    let mut rows: BTreeMap<RowIdentity, VecDeque<bool>> = BTreeMap::new();
    let retired_rows: BTreeSet<_> = retired
        .iter()
        .map(|(document, line, _)| (document.as_str(), *line))
        .collect();
    let model_exclude = declared_tables::ExcludeSet::compile_validated(&model.exclude);
    let mut ctx = declared_tables::ScanContext::default();
    for source in &model.obligations {
        let Some((scanned, id_column)) =
            obligation_source_rows(spec, root, model, source, &model_exclude, &mut ctx)
        else {
            continue;
        };
        for row in scanned {
            let Some(statement) = row.cell(&source.statement_column) else {
                continue;
            };
            if id_column.is_some_and(|column| row.cell(column).is_none()) {
                continue;
            }
            // Derivation preserves relative row order for each source/document.
            // Keep repeated statements queued rather than collapsing duplicate ids.
            let document = relative(root, &row.path);
            let is_retired = match id_column.and_then(|column| row.cell(column)) {
                Some(id) => retired_at(retired, &document, row.line, id),
                // A direct source renders its obligation id. The retirement
                // fact belongs to this declaring row, not that rendered id.
                None => retired_rows.contains(&(document.as_str(), row.line)),
            };
            rows.entry((source.name.clone(), document, statement.to_string()))
                .or_default()
                .push_back(is_retired);
        }
    }
    obligations
        .iter()
        .map(|obligation| {
            rows.get_mut(&(
                obligation.source.clone(),
                obligation.document.clone(),
                obligation.statement.clone(),
            ))
            .and_then(VecDeque::pop_front)
            .unwrap_or(false)
        })
        .collect()
}
