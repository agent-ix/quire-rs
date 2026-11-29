// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The retained-evidence path from a backing projection to a strict exit code
//! (FR-078).
//!
//! ```text
//! cargo run --example retained_evidence -- passed
//! cargo run --example retained_evidence -- failed                  # exits 1
//! cargo run --example retained_evidence -- waived                  # exits 1
//! cargo run --example retained_evidence -- waived --accept-waivers
//! ```
//!
//! The program is the host: it selects the native inventory, hands the engine a
//! [`BackingInput`], prints the whole report, then maps the strict decision to
//! exit 0 or 1. A real host takes the claims and non-qualified results from the
//! Quoin bridge, which audits and qualifies the retained records (Quoin
//! FR-116). The ones written out below are stand-ins: building a
//! [`RecordClaim`] qualifies nothing.

use std::error::Error;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use quire_rs::coverage::{compute_with_evidence, CoverageReport, EvidenceCoverageMode};
use quire_rs::evidence::{
    strict_decision, ActResult, BackingInput, CauseCode, RecordClaim, RecordLocator,
    StrictRejection, WaiverPolicy,
};
use quire_rs::obligation::inventory::{inventory, InventoryOptions};
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::{Registry, Spec};

const CRITERION: &str = "FR-001-AC-1";
const DOCUMENT: &str = "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n\
    | ID | Criteria | Verification |\n|---|---|---|\n\
    | FR-001-AC-1 | The decoder shall be inspected. | Inspection |\n";
const USAGE: &str = "usage: retained_evidence <passed|failed|waived> [--accept-waivers]";

/// What the bridge reports about the one requested act.
#[derive(Debug, Clone, Copy)]
enum Act {
    Passed,
    Failed,
    Waived,
}

fn run(
    act: Act,
    waivers: WaiverPolicy,
) -> Result<(CoverageReport, Result<(), StrictRejection>), Box<dyn Error>> {
    let scope = tempfile::tempdir()?;
    std::fs::create_dir_all(scope.path().join("spec"))?;
    std::fs::write(scope.path().join("spec/FR-001.md"), DOCUMENT)?;
    let registry = Registry::load_module(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/iso-obligations"),
    )?;
    let model = registry
        .traceability()
        .ok_or("the module declares no traceability model")?;
    let selected = inventory(
        scope.path(),
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    let target = selected
        .entries()
        .find(|entry| entry.obligation().id == CRITERION)
        .ok_or("the criterion is not selected")?
        .identity()
        .into();
    let locator = RecordLocator {
        record: "spec/evidence/runs/inspection.json",
        run: "inspection/2026-01-01T00:00:00Z",
        entry: "decoder-inspection",
    };
    let (claim, cause) = match act {
        Act::Passed => (
            Some(RecordClaim {
                target,
                locator,
                method: "Inspection",
                actor: "inspector",
                provenance: &["bridge-qualification-reference"],
            }),
            None,
        ),
        Act::Failed => (None, Some((CauseCode::Failed, "the inspection failed"))),
        Act::Waived => (None, Some((CauseCode::Waived, "approval reference"))),
    };
    let result = cause.map(|(cause, detail)| ActResult {
        target: Some(target),
        requested_target: CRITERION,
        locator: Some(locator),
        cause,
        detail,
    });
    let backing = BackingInput {
        inventory: &selected,
        claims: claim.as_slice(),
        results: result.as_slice(),
    };
    let report = compute_with_evidence(
        &Spec::from_path(&scope.path().join("spec")),
        &registry,
        &SymbolGraph::default(),
        scope.path(),
        &backing,
        EvidenceCoverageMode::Strict,
    )?;
    let verdict = strict_decision(&report, &[], waivers);
    Ok((report, verdict))
}

fn parse(args: &[String]) -> Option<(Act, WaiverPolicy)> {
    let (act, rest) = args.split_first()?;
    let act = match act.as_str() {
        "passed" => Act::Passed,
        "failed" => Act::Failed,
        "waived" => Act::Waived,
        _ => return None,
    };
    match rest {
        [] => Some((act, WaiverPolicy::Reject)),
        [flag] if flag == "--accept-waivers" => Some((act, WaiverPolicy::Accept)),
        _ => None,
    }
}

/// The whole host: parse, run, print, and return the process exit code (0 for a
/// passing strict decision, 1 for a rejection, 2 for a usage or setup error).
fn host(
    args: &[String],
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<u8, Box<dyn Error>> {
    let Some((act, waivers)) = parse(args) else {
        writeln!(stderr, "{USAGE}")?;
        return Ok(2);
    };
    let (report, verdict) = run(act, waivers)?;
    writeln!(stdout, "{}", report.to_json())?;
    let Err(rejection) = verdict else {
        return Ok(0);
    };
    for result in &rejection.evidence {
        let record = result.locator.as_ref().map_or_else(
            || "no record".to_string(),
            |at| format!("{} {} {}", at.record, at.run, at.entry),
        );
        writeln!(
            stderr,
            "{} {} {record}",
            result.cause.as_str(),
            result.requested_target
        )?;
    }
    for cause in &rejection.inherited {
        writeln!(stderr, "inherited {cause:?}")?;
    }
    Ok(1)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code =
        host(&args, &mut std::io::stdout(), &mut std::io::stderr()).unwrap_or_else(|error| {
            eprintln!("{error}");
            2
        });
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use quire_rs::coverage::CoverageMatrixStatus;
    use quire_rs::evidence::{CauseCode, StrictCause, WaiverPolicy};

    use super::{host, run, Act};

    /// Exit code, whether a report was printed, and stderr.
    fn invoke(args: &[&str]) -> (u8, bool, String) {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = host(&args, &mut stdout, &mut stderr).unwrap();
        let printed = serde_json::from_slice::<serde_json::Value>(&stdout)
            .is_ok_and(|report| report["evidence_results"].is_array());
        (code, printed, String::from_utf8(stderr).unwrap())
    }

    #[trace("FR-078-AC-17")]
    #[test]
    fn the_host_maps_the_decision_to_an_exit_code_and_prints_causes_on_stderr() {
        const RECORD: &str = "spec/evidence/runs/inspection.json \
            inspection/2026-01-01T00:00:00Z decoder-inspection";
        assert_eq!(invoke(&["passed"]), (0, true, String::new()));
        assert_eq!(
            invoke(&["failed"]),
            (
                1,
                true,
                format!("failed FR-001-AC-1 {RECORD}\ninherited UnbackedRows\n")
            )
        );
        assert_eq!(
            invoke(&["waived"]),
            (
                1,
                true,
                format!("waived FR-001-AC-1 {RECORD}\ninherited UnbackedRows\n")
            )
        );
        assert_eq!(
            invoke(&["waived", "--accept-waivers"]),
            (0, true, String::new())
        );
        let (code, printed, stderr) = invoke(&["unknown"]);
        assert_eq!((code, printed), (2, false));
        assert!(stderr.starts_with("usage:"), "{stderr}");
    }

    #[trace("FR-078-AC-17")]
    #[test]
    fn a_passing_claim_succeeds_and_the_failing_control_rejects() {
        let (report, verdict) = run(Act::Passed, WaiverPolicy::Reject).unwrap();
        assert_eq!(
            report.coverage_matrix[0].criteria[0].status,
            CoverageMatrixStatus::QualifiedRecord
        );
        assert_eq!(verdict, Ok(()));

        let (report, verdict) = run(Act::Failed, WaiverPolicy::Accept).unwrap();
        assert!(report.coverage_matrix[0].criteria[0].binders.is_empty());
        assert_eq!(report.unbacked_rows.len(), 1);
        let rejection = verdict.unwrap_err();
        assert_eq!(rejection.evidence[0].cause, CauseCode::Failed);
        assert_eq!(rejection.inherited, [StrictCause::UnbackedRows]);
    }

    #[trace("FR-078-AC-17")]
    #[test]
    fn a_waived_act_passes_only_when_the_host_accepts_waivers() {
        let (_, verdict) = run(Act::Waived, WaiverPolicy::Reject).unwrap();
        assert_eq!(verdict.unwrap_err().evidence[0].cause, CauseCode::Waived);
        let (report, verdict) = run(Act::Waived, WaiverPolicy::Accept).unwrap();
        assert_eq!(report.totals.backed, 0);
        assert_eq!(verdict, Ok(()));
    }
}
