//! A frontmatter key that a mapping gives twice is named by every reader
//! (FR-006-AC-8); no reader drops the document because of it.

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::corpus::{relation_report, CorpusMember, RelationReportMember};
use quire_rs::coverage::{compute, CoverageReport};
use quire_rs::evidence::{strict_decision, WaiverPolicy};
use quire_rs::symbols::{extract_tree, trace};
use quire_rs::{
    load_repo, parse_body, parse_document, parse_header, validate_bundle_at, validate_document,
    BundlePosture, Registry, Spec,
};
use serde_json::{json, Value};

const MODULE: &str = "\
name: repeated-keys
version: 0.1.0
artifact_types:
- name: FR
  data_schema: {type: object}
traceability:
  trace_targets:
  - name: acceptance-criterion
    archetype: FR
    section: Acceptance Criteria
    id_column: ID
";

const BODY: &str = "\n# Stop\n\n## Acceptance Criteria\n\n\
                    | ID | Criteria |\n|----|----------|\n| FR-001-AC-1 | The rotor stops. |\n";

/// A repeated top-level key, a repeated nested key, and the same text with
/// every key once.
fn top_level() -> String {
    format!("---\nid: FR-001\ntype: FR\ntitle: Stop\nstatus: draft\nstatus: approved\n---\n{BODY}")
}

fn nested() -> String {
    format!(
        "---\nid: FR-001\ntype: FR\ntitle: Stop\nrelationships:\n  - type: refines\n    \
         target: ix://acme/turbine/US-001\n    target: ix://acme/turbine/US-002\n---\n{BODY}"
    )
}

fn control() -> String {
    format!(
        "---\nid: FR-001\ntype: FR\ntitle: Stop\nrelationships:\n  - type: refines\n    \
         target: ix://acme/turbine/US-001\n  - type: refines\n    \
         target: ix://acme/turbine/US-002\n---\n{BODY}"
    )
}

/// `(text, key, first line, line)` of the two documents with a repeated key.
fn repeating() -> [(String, &'static str, usize, usize); 2] {
    [
        (top_level(), "status", 5, 6),
        (nested(), "relationships[0].target", 7, 8),
    ]
}

fn registry(root: &Path) -> Registry {
    let module = root.join("module");
    fs::create_dir_all(&module).expect("mkdir");
    fs::write(module.join("manifest.yaml"), MODULE).expect("write");
    Registry::load_module(&module).expect("module loads")
}

fn bundle(text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(dir.path().join("spec")).expect("mkdir");
    fs::write(dir.path().join("spec/FR-001.md"), text).expect("write");
    dir
}

fn coverage(dir: &Path) -> CoverageReport {
    let registry = registry(dir);
    let scope = dir.join("spec");
    let source = dir.join("src");
    fs::create_dir_all(&source).expect("mkdir");
    let graph = trace::bind(
        &extract_tree(&source),
        registry.traceability().expect("model"),
    );
    compute(&Spec::from_path(&scope), &registry, &graph, &scope).expect("coverage")
}

#[trace("FR-005-AC-9", "FR-006-AC-8")]
#[test]
fn parse_names_a_repeated_key_and_keeps_the_last_value() {
    for (text, key, first_line, line) in repeating() {
        let expected = json!([{"path": key, "line": line, "first_line": first_line}]);
        let doc = parse_document(&text);
        let header = parse_header(&text).expect("frontmatter");
        assert!(doc.frontmatter.is_some(), "the document keeps its fields");
        for doc in [doc, parse_body(&text, &header)] {
            let json = serde_json::to_value(&doc).expect("json");
            assert_eq!(json["repeated_keys"], expected);
        }
    }
    let doc = parse_document(&top_level());
    assert_eq!(doc.frontmatter.expect("present")["status"], "approved");

    let json = serde_json::to_value(parse_document(&control())).expect("json");
    assert_eq!(json.get("repeated_keys"), None);
}

#[trace("FR-032-AC-14")]
#[test]
fn validation_of_a_file_reports_a_repeated_key_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let registry = registry(dir.path());
    let archetype = registry.archetype("FR").expect("FR");
    for (text, key, first_line, line) in repeating() {
        let errors = validate_document(archetype, &text).errors;
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].reason.as_str(), "frontmatter");
        assert_eq!(errors[0].line, Some(line));
        assert!(
            errors[0].message.contains(&format!("'{key}'")),
            "{errors:?}"
        );
        assert!(
            errors[0].message.contains(&format!("line {first_line}")),
            "{errors:?}"
        );
    }
    let errors = validate_document(archetype, &control()).errors;
    assert!(errors.is_empty(), "{errors:?}");
}

#[trace("FR-024-AC-22")]
#[test]
fn the_walk_and_both_bundle_postures_report_a_repeated_key_once() {
    for (text, key, first_line, line) in repeating() {
        for text in [text.clone(), text.replace("type: FR", "type: Unknown")] {
            let dir = bundle(&text);
            let load = load_repo(&dir.path().join("spec"));
            assert_eq!(load.documents.len(), 1, "the document stays");
            let found: Vec<Value> = load
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.to_json())
                .filter(|json| json["kind"] == "RepeatedFrontmatterKey")
                .map(|json| json!([json["key"], json["first_line"], json["line"]]))
                .collect();
            assert_eq!(found, [json!([key, first_line, line])]);

            for posture in [BundlePosture::Strict, BundlePosture::Okf] {
                let report =
                    validate_bundle_at(&dir.path().join("spec"), &registry(dir.path()), posture);
                let named: Vec<_> = report
                    .errors
                    .iter()
                    .filter(|e| e.message.contains(&format!("'{key}'")))
                    .map(|e| (e.reason.to_string(), e.line))
                    .collect();
                assert_eq!(
                    named,
                    [("frontmatter".to_string(), Some(line))],
                    "{posture:?}: {:#?}",
                    report.errors
                );
            }
        }
    }
    let dir = bundle(&control());
    let diagnostics = load_repo(&dir.path().join("spec")).diagnostics;
    assert!(
        !diagnostics
            .iter()
            .any(|d| d.to_json()["kind"] == "RepeatedFrontmatterKey"),
        "{diagnostics:?}"
    );
}

#[trace("FR-050-AC-83", "FR-050-AC-84")]
#[test]
fn coverage_names_a_repeated_key_and_strict_fails() {
    for (text, key, _, line) in repeating() {
        let dir = bundle(&text);
        let report = coverage(dir.path());
        assert_eq!(report.minted_targets.len(), 1, "the criterion stays");
        let found: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|found| found.reason == "repeated-frontmatter-key")
            .map(|found| (found.path.as_deref(), found.line, found.value.as_deref()))
            .collect();
        assert_eq!(found, [(Some("FR-001.md"), Some(line), Some(key))]);
        let rejected = format!(
            "{:?}",
            strict_decision(&report, &[], WaiverPolicy::Reject).expect_err("rejected")
        );
        assert!(rejected.contains("RepeatedFrontmatterKeys"), "{rejected}");
    }
    let dir = bundle(&control());
    let report = coverage(dir.path());
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let verdict = format!("{:?}", strict_decision(&report, &[], WaiverPolicy::Reject));
    assert!(!verdict.contains("RepeatedFrontmatterKeys"), "{verdict}");
}

#[trace("FR-050-AC-83")]
#[test]
fn an_excluded_document_raises_no_coverage_diagnostic() {
    let dir = bundle(&control());
    fs::create_dir_all(dir.path().join("spec/old")).expect("mkdir");
    fs::write(dir.path().join("spec/old/FR-002.md"), top_level()).expect("write");
    let reason = "repeated-frontmatter-key";
    assert!(coverage(dir.path())
        .diagnostics
        .iter()
        .any(|d| d.reason == reason));

    let module = format!("{MODULE}  exclude: ['old/**']\n");
    fs::write(dir.path().join("module/manifest.yaml"), module).expect("write");
    let registry = Registry::load_module(&dir.path().join("module")).expect("module");
    let scope = dir.path().join("spec");
    let graph = trace::bind(
        &extract_tree(&dir.path().join("src")),
        registry.traceability().expect("model"),
    );
    let report = compute(&Spec::from_path(&scope), &registry, &graph, &scope).expect("coverage");
    assert!(!report.diagnostics.iter().any(|d| d.reason == reason));
}

#[trace("FR-084-AC-35")]
#[test]
fn the_relation_report_names_the_key_of_a_lost_value() {
    let report = |text: &str| {
        let dir = bundle(text);
        let registry = registry(dir.path());
        let spec = Spec::from_members(vec![CorpusMember {
            identity: Some("acme/turbine".to_string()),
            load: load_repo(&dir.path().join("spec")),
        }])
        .expect("corpus");
        let matrix = coverage(dir.path()).coverage_matrix;
        let root = dir.path().join("spec");
        let members = [RelationReportMember {
            root: &root,
            matrix: &matrix,
            unread_sources: &[],
        }];
        let report = relation_report(&spec, &registry, &members, &[]).expect("report");
        serde_json::to_value(report).expect("json")
    };
    assert_eq!(
        report(&nested())["repeated_keys"],
        json!([{
            "repo": "acme/turbine",
            "document": "FR-001.md",
            "path": "relationships[0].target",
            "line": 8,
            "first_line": 7,
        }])
    );
    assert_eq!(report(&control()).get("repeated_keys"), None);
}

/// Why the module `manifest` does not load; `None` when it does.
fn refusal(manifest: &str) -> Option<String> {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("manifest.yaml"), manifest).expect("write");
    match Registry::load_module(dir.path()) {
        Ok(registry) => registry.failures().first().map(|f| f.reason.clone()),
        Err(error) => Some(error.to_string()),
    }
}

#[trace("FR-013-AC-23")]
#[test]
fn a_manifest_with_a_repeated_key_is_refused_with_the_key_and_both_lines() {
    let line = |manifest: &str, needle: &str| {
        1 + manifest
            .lines()
            .position(|l| l.contains(needle))
            .expect("line")
    };
    let map_entry = format!(
        "{MODULE}edge_types:\n  refines: {{description: a, category: traceability}}\n  \
         refines: {{description: b, category: traceability}}\n"
    );
    let field = MODULE.replace(
        "    id_column: ID\n",
        "    id_column: ID\n    id_column: Id\n",
    );
    for (manifest, key, first, again) in [
        (
            &map_entry,
            "edge_types.refines",
            "description: a",
            "description: b",
        ),
        (
            &field,
            "traceability.trace_targets[0].id_column",
            "id_column: ID",
            "id_column: Id",
        ),
    ] {
        let reason = refusal(manifest).expect("refused");
        for part in [
            format!("'{key}'"),
            format!("on line {}", line(manifest, first)),
            format!("again on line {}", line(manifest, again)),
        ] {
            assert!(reason.contains(&part), "no `{part}` in {reason}");
        }
    }
    assert_eq!(refusal(MODULE), None);
}

/// YAML that the reader accepts and the key scanner does not: a tab after a
/// colon, and a quoted text continued on a line that is indented less.
const HARD: [&str; 2] = ["title:\tStop\n", "meta:\n    note: \"a\n b\"\n"];

#[trace("FR-006-AC-8", "FR-013-AC-23")]
#[test]
fn a_block_the_key_scanner_rejects_still_names_its_repeated_keys() {
    for hard in HARD {
        let twice = format!(
            "---\nid: FR-001\ntype: FR\n{hard}relationships:\n  - type: a\n\
             relationships:\n  - type: b\n---\n{BODY}"
        );
        let line_of = |nth: usize| {
            1 + twice
                .lines()
                .enumerate()
                .filter(|(_, l)| *l == "relationships:")
                .nth(nth)
                .expect("line")
                .0
        };
        let doc = parse_document(&twice);
        assert!(doc.frontmatter.is_some(), "the reader accepts {hard:?}");
        assert_eq!(
            serde_json::to_value(&doc).expect("json")["repeated_keys"],
            json!([{"path": "relationships", "line": line_of(1), "first_line": line_of(0)}]),
            "{hard:?}"
        );

        let once = format!("---\nid: FR-001\ntype: FR\n{hard}---\n{BODY}");
        let json = serde_json::to_value(parse_document(&once)).expect("json");
        assert_eq!(json.get("repeated_keys"), None, "{hard:?}");

        let manifest = format!(
            "{MODULE}{}edge_types:\n  refines: {{description: a, category: traceability}}\n  \
             refines: {{description: b, category: traceability}}\n",
            hard.replace("title:", "description:")
        );
        let reason = refusal(&manifest).expect("refused");
        assert!(reason.contains("edge_types.refines"), "{hard:?}: {reason}");
    }
}
