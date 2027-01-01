//! Odd input for coverage counting and marker reading.

use std::fs;

use ix_trace_rs::trace;
use quire_rs::coverage::{compute, CoverageReport};
use quire_rs::evidence::{strict_decision, StrictCause, WaiverPolicy};
use quire_rs::symbols::{extract_tree, trace as sym_trace};
use quire_rs::{Registry, Spec};
use serde_json::json;

const HEAD: &str = "## Acceptance Criteria\n\n| ID | Criteria |\n|----|----------|\n";

fn fr(id: &str, rows: &[&str]) -> String {
    let rows: String = rows
        .iter()
        .map(|r| format!("| {r} | does it |\n"))
        .collect();
    format!("---\nid: {id}\ntitle: {id}\ntype: FR\n---\n{HEAD}{rows}")
}

fn report(documents: &[(&str, String)], source: &str) -> CoverageReport {
    report_with(&[("acceptance-criterion", CRITERIA)], documents, source)
}

const CRITERIA: &str = "Acceptance Criteria";

/// [`report`] with one trace target for each `(name, section)`.
fn report_with(
    targets: &[(&str, &str)],
    documents: &[(&str, String)],
    source: &str,
) -> CoverageReport {
    let targets: Vec<_> = targets
        .iter()
        .map(|(name, section)| {
            json!({ "name": name, "archetype": "FR", "section": section, "id_column": "ID" })
        })
        .collect();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let manifest = json!({
        "name": "stress-coverage", "version": "0.1.0",
        "artifact_types": [{ "name": "FR" }],
        "traceability": {
            "trace_targets": targets,
            "trace_tags": { "markers": [{
                "name": "rust", "language": "rust",
                "pattern": r"#\[trace\(([^)]*)\)\]", "template": "MARK({ids})",
            }] },
        }
    });
    for dir in ["module", "spec", "src"] {
        fs::create_dir(root.join(dir)).expect("mkdir");
    }
    fs::write(root.join("module/manifest.yaml"), manifest.to_string()).expect("write");
    for (name, text) in documents {
        fs::write(root.join("spec").join(name), text).expect("write");
    }
    fs::write(root.join("src/lib.rs"), source).expect("write");
    let registry = Registry::load_module(&root.join("module")).expect("module");
    let spec = Spec::from_path(&root.join("spec"));
    let model = registry.traceability().expect("model");
    let graph = sym_trace::bind(&extract_tree(&root.join("src")), model);
    compute(&spec, &registry, &graph, root).expect("coverage")
}

fn marked(id: &str, name: &str) -> String {
    format!("#[trace(\"{id}\")]\n#[test]\nfn {name}() {{}}\n")
}

/// `(backed, total)` over every group.
fn counts(report: &CoverageReport) -> (usize, usize) {
    report
        .groups
        .iter()
        .fold((0, 0), |(b, t), g| (b + g.backed, t + g.total))
}

/// `(id, backed)` of every minted row, ordered.
fn minted(report: &CoverageReport) -> Vec<(String, bool)> {
    let mut out: Vec<_> = report
        .minted_targets
        .iter()
        .map(|t| (t.id.clone(), t.backed))
        .collect();
    out.sort();
    out
}

#[trace("FR-050-AC-6")]
#[test]
fn an_empty_specification_counts_nothing() {
    for documents in [vec![], vec![("FR-001.md", fr("FR-001", &[]))]] {
        let report = report(&documents, "");
        assert_eq!(counts(&report), (0, 0));
        assert!(minted(&report).is_empty());
    }
}

fn repeated_ids(report: &CoverageReport) -> Vec<(&str, usize)> {
    report
        .diagnostics
        .iter()
        .filter(|d| d.reason == "repeated-row-id")
        .map(|d| (d.value.as_deref().unwrap_or(""), d.line.unwrap_or(0)))
        .collect()
}

fn refused_for_repeats(report: &CoverageReport) -> bool {
    strict_decision(report, &[], WaiverPolicy::Reject)
        .is_err_and(|r| r.inherited == [StrictCause::RepeatedRowIds])
}

#[trace("FR-050-AC-87", "FR-050-AC-84")]
#[test]
fn a_repeated_row_is_counted_reported_and_fails_strict() {
    let row = fr("FR-001", &["FR-001-AC-1"; 3]);
    let report = report(&[("FR-001.md", row)], &marked("FR-001-AC-1", "t"));
    assert_eq!(counts(&report), (3, 3), "{:?}", report.groups);
    assert_eq!(repeated_ids(&report), [("FR-001-AC-1", 11)]);
    assert!(refused_for_repeats(&report));
}

#[trace("FR-050-AC-87", "FR-050-AC-92")]
#[test]
fn one_id_in_two_documents_is_no_repeat() {
    let of = |id: &str| fr(id, &["FR-001-AC-1"]);
    let report = report(
        &[("a.md", of("FR-001")), ("b.md", of("FR-002"))],
        &marked("FR-001-AC-1", "t"),
    );
    assert_eq!(counts(&report), (2, 2), "{:?}", report.groups);
    assert!(repeated_ids(&report).is_empty());
    assert!(strict_decision(&report, &[], WaiverPolicy::Reject).is_ok());
}

#[trace("FR-050-AC-87")]
#[test]
fn one_id_minted_by_two_targets_is_no_repeat() {
    let text = fr("FR-001", &["FR-001-AC-1"])
        + "\n## Other Criteria\n\n| ID | Criteria |\n|----|----------|\n| FR-001-AC-1 | x |\n";
    let targets = [("first", CRITERIA), ("second", "Other Criteria")];
    let report = report_with(
        &targets,
        &[("FR-001.md", text)],
        &marked("FR-001-AC-1", "t"),
    );
    assert_eq!(minted(&report).len(), 2, "{report:?}");
    assert!(repeated_ids(&report).is_empty());
}

#[trace("FR-050-AC-6")]
#[test]
fn line_endings_row_order_and_repeated_marks_change_no_count() {
    let ids = ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"];
    let source = marked(ids[1], "t") + &marked(ids[1], "u");
    let lf = report(&[("FR-001.md", fr("FR-001", &ids))], &source);
    let reversed = fr("FR-001", &[ids[2], ids[1], ids[0]]).replace('\n', "\r\n");
    let crlf = report(&[("FR-001.md", reversed)], &source.replace('\n', "\r\n"));
    assert_eq!(counts(&lf), (1, 3));
    assert_eq!(counts(&crlf), (1, 3));
    assert_eq!(minted(&lf), minted(&crlf));
}

#[trace("FR-050-AC-6")]
#[test]
fn a_huge_table_is_counted_in_full() {
    let ids: Vec<String> = (1..=5_000).map(|n| format!("FR-001-AC-{n}")).collect();
    let rows: Vec<&str> = ids.iter().map(String::as_str).collect();
    let source: String = ids
        .iter()
        .step_by(2)
        .enumerate()
        .map(|(n, id)| marked(id, &format!("t{n}")))
        .collect();
    let report = report(&[("FR-001.md", fr("FR-001", &rows))], &source);
    assert_eq!(counts(&report), (2_500, 5_000));
    assert_eq!(minted(&report).len(), 5_000);
}

#[trace("FR-051-AC-81")]
#[test]
fn a_half_written_source_file_is_reported() {
    let documents = [("FR-001.md", fr("FR-001", &["FR-001-AC-1"]))];
    let cut = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn t() {\n    let s = \"\n";
    let report = report(&documents, cut);
    let (backed, total) = counts(&report);
    assert_eq!(total, 1);
    assert_eq!(backed, 0);
    let unread: Vec<_> = report
        .unread_sources
        .iter()
        .map(|u| u.path.as_str())
        .collect();
    assert_eq!(unread, ["lib.rs"]);
}

#[trace("FR-007-AC-10")]
#[test]
fn a_quoted_comment_opener_hides_no_stray_row() {
    let found = |note: &str| {
        let text = fr("FR-001", &["FR-001-AC-1"]) + &format!("\n{note}\n\n| FR-001-AC-2 | x |\n");
        report(&[("FR-001.md", text)], "").diagnostics.len()
    };
    assert!(found("a note") > 0);
    assert_eq!(found("write `<!--` to open"), found("a note"));
    assert_eq!(found("the marker <!-- is never closed"), found("a note"));
    // The same words hide the row when a later line closes the comment.
    let closed = fr("FR-001", &["FR-001-AC-1"]) + "\nthe marker <!--\n\n| FR-001-AC-2 | x |\n-->\n";
    assert!(report(&[("FR-001.md", closed)], "").diagnostics.is_empty());
}
