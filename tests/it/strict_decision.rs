//! The strict decision over every combination of the facts it reads.

use ix_trace_rs::trace;
use quire_rs::coverage::{CoverageReport, StatusLie, UnbackedRow};
use quire_rs::evidence::{
    strict_decision, CauseCode, DeclaredInputError, EvidenceResult, StrictCause, WaiverPolicy,
};

fn row(strict_exempt: bool, waived: bool) -> UnbackedRow {
    UnbackedRow {
        reference: "test-matrix".into(),
        document: "spec/tests.md".into(),
        row_id: Some("TC-001".into()),
        target_ids: vec!["TC-001".into()],
        line: Some(1),
        strict_exempt,
        waived,
    }
}

fn result(cause: CauseCode) -> EvidenceResult {
    EvidenceResult {
        target: None,
        requested_target: "TC-001".into(),
        locator: None,
        cause,
        detail: String::new(),
    }
}

/// Live and retired target counts, each kind of unbacked row present or not, a
/// contradicted status or not, no evidence mode, an empty result, each cause
/// alone and each beside a waiver, an unread input or not, both policies.
///
/// Expected, from the requirements: a run is refused for an empty population,
/// for a row that is neither exempt nor covered by an accepted waiver, for a
/// contradicted status, for a result that is not an accepted waiver, and for an
/// input that could not be read. It is accepted when none of them holds.
#[trace("FR-050-AC-66", "FR-078-AC-6", "FR-078-AC-8")]
#[test]
fn a_strict_run_is_accepted_only_when_nothing_refuses_it() {
    let mut results = vec![None, Some(Vec::new())];
    for &cause in CauseCode::all() {
        results.push(Some(vec![cause]));
        results.push(Some(vec![CauseCode::Waived, cause]));
    }
    let unread = [DeclaredInputError {
        locator: "evidence.json".into(),
        detail: "not JSON".into(),
    }];

    let (mut accepted, mut refused) = (0, 0);
    for (live, retired) in [(0, 0), (1, 0), (0, 1)] {
        for rows in 0..16u8 {
            let has = |kind: u8| rows & (1 << kind) != 0;
            let (plain, exempt, waived, both) = (has(0), has(1), has(2), has(3));
            for lie in [false, true] {
                for causes in &results {
                    for inputs in [&unread[..0], &unread[..]] {
                        let mut report = CoverageReport::default();
                        report.totals.total = live;
                        report.totals.retired = retired;
                        let kinds = [
                            (plain, row(false, false)),
                            (exempt, row(true, false)),
                            (waived, row(false, true)),
                            (both, row(true, true)),
                        ];
                        report.unbacked_rows = kinds
                            .into_iter()
                            .filter_map(|(present, row)| present.then_some(row))
                            .collect();
                        if lie {
                            report.status_lies.push(StatusLie {
                                reference: "test-matrix".into(),
                                document: "spec/tests.md".into(),
                                row_id: None,
                                status: "Complete".into(),
                                target_ids: vec!["TC-001".into()],
                                line: None,
                            });
                        }
                        report.evidence_results = causes
                            .as_ref()
                            .map(|causes| causes.iter().copied().map(result).collect());

                        for policy in [WaiverPolicy::Reject, WaiverPolicy::Accept] {
                            let accept = policy == WaiverPolicy::Accept;
                            let mut inherited = Vec::new();
                            if live + retired == 0 {
                                inherited.push(StrictCause::ZeroTargets);
                            }
                            if plain || (waived && !accept) {
                                inherited.push(StrictCause::UnbackedRows);
                            }
                            if lie {
                                inherited.push(StrictCause::ContradictedStatus);
                            }
                            let mut kept = causes.clone().unwrap_or_default();
                            if accept {
                                kept.retain(|cause| *cause != CauseCode::Waived);
                            }

                            let case = format!("{report:?} {inputs:?} {policy:?}");
                            match strict_decision(&report, inputs, policy) {
                                Ok(()) => {
                                    accepted += 1;
                                    assert!(inherited.is_empty(), "{case}");
                                    assert!(kept.is_empty(), "{case}");
                                    assert!(inputs.is_empty(), "{case}");
                                }
                                Err(refusal) => {
                                    refused += 1;
                                    let named: Vec<_> =
                                        refusal.evidence.iter().map(|r| r.cause).collect();
                                    assert_eq!(refusal.inherited, inherited, "{case}");
                                    assert_eq!(named, kept, "{case}");
                                    assert_eq!(refusal.declared_inputs, inputs, "{case}");
                                    assert!(
                                        !inherited.is_empty()
                                            || !kept.is_empty()
                                            || !inputs.is_empty(),
                                        "refused without a reason: {case}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(accepted > 0 && refused > 0, "{accepted} {refused}");
}
