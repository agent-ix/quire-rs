//! Odd input for coverage counting and marker reading.

use std::fs;

use ix_trace_rs::trace;
use quire_rs::coverage::{compute, CoverageMatrixStatus, CoverageReport};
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
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let manifest = json!({
        "name": "stress-coverage", "version": "0.1.0",
        "artifact_types": [{ "name": "FR" }],
        "traceability": {
            "trace_targets": [{
                "name": "acceptance-criterion", "archetype": "FR",
                "section": "Acceptance Criteria", "id_column": "ID",
            }],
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

fn statuses(report: &CoverageReport) -> Vec<(String, CoverageMatrixStatus)> {
    let mut out: Vec<_> = report
        .coverage_matrix
        .iter()
        .flat_map(|r| &r.criteria)
        .map(|c| (c.id.clone(), c.status))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[trace("FR-050-AC-1")]
#[test]
fn an_empty_specification_counts_nothing() {
    for documents in [vec![], vec![("FR-001.md", fr("FR-001", &[]))]] {
        let report = report(&documents, "");
        assert_eq!(counts(&report), (0, 0));
        assert!(report.unbacked_rows.is_empty());
        assert!(statuses(&report).is_empty());
    }
}

#[trace("FR-050-AC-1")]
#[test]
fn a_repeated_criterion_row_is_counted_once() {
    let documents = [("FR-001.md", fr("FR-001", &["FR-001-AC-1", "FR-001-AC-1"]))];
    let backed = report(&documents, &marked("FR-001-AC-1", "t"));
    assert_eq!(counts(&backed), (1, 1), "{:?}", backed.groups);
    let unbacked = report(&documents, "");
    assert_eq!(counts(&unbacked), (0, 1), "{:?}", unbacked.groups);
    assert_eq!(
        unbacked.unbacked_rows.len(),
        1,
        "{:?}",
        unbacked.unbacked_rows
    );
}

#[trace("FR-050-AC-1")]
#[test]
fn a_repeated_document_id_is_counted_once() {
    let text = fr("FR-001", &["FR-001-AC-1"]);
    let documents = [("a.md", text.clone()), ("b.md", text)];
    let report = report(&documents, &marked("FR-001-AC-1", "t"));
    assert_eq!(counts(&report), (1, 1), "{:?}", report.groups);
    assert_eq!(statuses(&report).len(), 1, "{:?}", report.coverage_matrix);
}

#[trace("FR-050-AC-1")]
#[test]
fn line_endings_row_order_and_repeated_marks_change_no_count() {
    let ids = ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"];
    let source = marked(ids[1], "t") + &marked(ids[1], "u");
    let lf = report(&[("FR-001.md", fr("FR-001", &ids))], &source);
    let reversed = fr("FR-001", &[ids[2], ids[1], ids[0]]).replace('\n', "\r\n");
    let crlf = report(&[("FR-001.md", reversed)], &source.replace('\n', "\r\n"));
    assert_eq!(counts(&lf), (1, 3));
    assert_eq!(counts(&crlf), (1, 3));
    assert_eq!(statuses(&lf), statuses(&crlf));
}

#[trace("FR-050-AC-1")]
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
    assert_eq!(report.unbacked_rows.len(), 2_500);
}

#[trace("FR-051-AC-27", "FR-050-AC-1")]
#[test]
fn an_ignored_test_is_told_apart_from_a_running_one() {
    let documents = [("FR-001.md", fr("FR-001", &["FR-001-AC-1"]))];
    let ignored = format!("#[ignore]\n{}", marked("FR-001-AC-1", "t"));
    assert_eq!(
        statuses(&report(&documents, &ignored))[0].1,
        CoverageMatrixStatus::TaggedByIgnoredTest
    );
}

#[trace("FR-050-AC-1")]
#[test]
fn a_half_written_source_file_is_reported() {
    let documents = [("FR-001.md", fr("FR-001", &["FR-001-AC-1"]))];
    let cut = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn t() {\n    let s = \"\n";
    let report = report(&documents, cut);
    let (backed, total) = counts(&report);
    assert_eq!(total, 1);
    assert!(
        backed == 0 || !report.diagnostics.is_empty(),
        "a cut file backs a criterion and says nothing: {report:?}"
    );
}
