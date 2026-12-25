//! FR-105 — per-endpoint tests on linked records (`to_require` on a required
//! relation, `require` on a flow step) and the evaluation date. Archetypes,
//! verbs and fields come from the manifests written here (FR-105-CON-1).

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::assurance::RelationAvailability;
use quire_rs::corpus::walk::load_repo;
use quire_rs::corpus::{relation_report, RelationReportMember, RowState};
use quire_rs::symbols::extract_tree;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::traceability::EvaluationDate;
use quire_rs::{
    build_assurance_export, validate_bundle_at, AssuranceInput, BundlePosture, BundleReport,
    Registry, Spec,
};

const TO_REQUIRE: &str = "    to_require:\n    - {field: status, none_of: [rejected]}\n    - {field: validity_interval, in_effect: true}\n";
const REQUIRE: &str = "        require:\n        - {field: status, none_of: [rejected]}\n        - {field: validity_interval, in_effect: true}\n";
const CTL_SCHEMA: &str = r#"{"type":"object","properties":{"status":{},"validity_interval":{}}}"#;

fn tmpdir(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("quire_linked_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("mkdir");
    p
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(path, body).expect("write");
}

/// A module with `risk-has-treatment` (narrowed by `to_require`) and the flow
/// rule `threat-has-treatment` (its step narrowed by `require`).
fn module(tag: &str, to_require: &str, require: &str, ctl_schema: &str) -> PathBuf {
    let dir = tmpdir(&format!("mod_{tag}"));
    for (kind, schema) in [
        ("Risk", r#"{"type":"object"}"#),
        ("Threat", r#"{"type":"object"}"#),
        ("Ctl", ctl_schema),
    ] {
        write(&dir, &format!("schemas/{kind}.schema.json"), schema);
    }
    write(
        &dir,
        "manifest.yaml",
        &format!(
            "name: linked-{tag}\nversion: 0.1.0\ndescription: d\narchetypes:\n\
             - kind: Risk\n  name: Risk\n  frontmatter_schema_ref: schemas/Risk.schema.json\n\
             - kind: Threat\n  name: Threat\n  frontmatter_schema_ref: schemas/Threat.schema.json\n\
             - kind: Ctl\n  name: Ctl\n  frontmatter_schema_ref: schemas/Ctl.schema.json\n\
             edge_types:\n  mitigates: {{description: a control mitigates a risk or a threat, category: traceability}}\n\
             traceability:\n  required_relations:\n  - name: risk-has-treatment\n    from: Risk\n\
             {to_require}    edges: [mitigates]\n    to: []\n    direction: incoming\n    check: untreated-risk\n\
             \x20 flow_rules:\n  - name: threat-has-treatment\n    subject: [Threat]\n    match:\n\
             \x20   - path: []\n      field: id\n      present: true\n    unless_any:\n    - path:\n\
             \x20     - edge: mitigates\n        direction: incoming\n        to: [Ctl]\n{require}\
             \x20     field: id\n      present: true\n    check: untreated-threat\n\
             \x20   rationale: A threat needs a control in force.\n"
        ),
    );
    dir
}

fn registry_on(dir: &Path, date: &str) -> Registry {
    Registry::load_module(dir)
        .expect("load")
        .with_evaluation_date(date.parse::<EvaluationDate>().expect("date"))
}

/// A control `id` with frontmatter lines `fm` that mitigates `target`.
fn ctl(root: &Path, id: &str, fm: &str, target: &str) {
    write(
        root,
        &format!("{id}.md"),
        &format!(
            "---\nid: {id}\ntype: Ctl\ntitle: T\n{fm}relationships:\n  - target: \"{target}\"\n    type: \"mitigates\"\n---\n\n## Description\n\nText.\n"
        ),
    );
}

fn record(root: &Path, id: &str, kind: &str) {
    write(
        root,
        &format!("{id}.md"),
        &format!("---\nid: {id}\ntype: {kind}\ntitle: T\n---\n\n## Description\n\nText.\n"),
    );
}

fn messages(report: &BundleReport, reason: &str) -> Vec<String> {
    let mut v: Vec<String> = report
        .errors
        .iter()
        .chain(report.warnings.iter())
        .filter(|f| f.reason == reason)
        .map(|f| f.message.clone())
        .collect();
    v.sort();
    v
}

/// The quoted id at `index` of each finding of `reason`.
fn reported(report: &BundleReport, reason: &str, index: usize) -> Vec<String> {
    messages(report, reason)
        .iter()
        .map(|m| m.split('\'').nth(index).unwrap_or("").to_string())
        .collect()
}

fn untreated(root: &Path, registry: &Registry) -> (Vec<String>, Vec<String>) {
    let report = validate_bundle_at(root, registry, BundlePosture::Okf);
    (
        reported(&report, "untreated-risk", 1),
        messages(&report, "untreated-risk"),
    )
}

fn cleanup(paths: &[&Path]) {
    for path in paths {
        fs::remove_dir_all(path).ok();
    }
}

#[trace("FR-105-AC-1")]
#[test]
fn tc_a_rejected_control_leaves_its_risk_untreated_and_no_status_still_counts() {
    let dir = module("rej", TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir("rej");
    for (risk, control, fm) in [
        ("R-1", "C-1", "status: \" Rejected \"\n"),
        ("R-2", "C-2", ""),
        ("R-3", "C-3", "status: approved\n"),
    ] {
        record(&root, risk, "Risk");
        ctl(&root, control, fm, risk);
    }
    let (ids, texts) = untreated(&root, &registry);
    assert_eq!(ids, vec!["R-1"]);
    assert!(
        texts[0].contains("`to_require` excluded: 'C-1' (status holds ' Rejected ')"),
        "{texts:?}"
    );
    cleanup(&[&root, &dir]);
}

#[trace("FR-105-AC-2")]
#[test]
fn tc_an_unreadable_status_never_counts() {
    let dir = module("unread", TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir("unread");
    let cases = [
        ("R-null", "status: ~\n", Some("unreadable")),
        ("R-blank", "status: \"\"\n", Some("unreadable")),
        ("R-number", "status: 3\n", Some("unreadable")),
        ("R-map", "status: {a: 1}\n", Some("unreadable")),
        ("R-empty", "status: []\n", Some("unreadable")),
        ("R-mixed", "status: [draft, 1]\n", Some("unreadable")),
        (
            "R-listed",
            "status: [draft, rejected]\n",
            Some("holds 'rejected'"),
        ),
        ("R-other", "status: [draft, approved]\n", None),
    ];
    for (risk, fm, _) in &cases {
        record(&root, risk, "Risk");
        ctl(&root, &format!("C{risk}"), fm, risk);
    }
    let (ids, texts) = untreated(&root, &registry);
    let mut expected: Vec<String> = cases
        .iter()
        .filter(|(_, _, why)| why.is_some())
        .map(|(risk, _, _)| (*risk).to_string())
        .collect();
    expected.sort();
    assert_eq!(ids, expected);
    for (risk, _, why) in &cases {
        if let Some(why) = why {
            let text = texts
                .iter()
                .find(|t| t.contains(&format!("'{risk}'")))
                .expect("finding");
            assert!(text.contains(&format!("'C{risk}' (status {why}")), "{text}");
        }
    }
    cleanup(&[&root, &dir]);
}

#[trace("FR-105-AC-3", "FR-105-AC-4")]
#[test]
fn tc_a_control_counts_only_while_its_interval_covers_the_evaluation_date() {
    let dir = module("interval", TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir("interval");
    let cases = [
        ("R-open", "", None),
        (
            "R-starts-today",
            "validity_interval: {start: \"2026-12-24\"}\n",
            None,
        ),
        (
            "R-ends-tomorrow",
            "validity_interval: {start: \"2026-01-01\", end: \"2026-12-25\"}\n",
            None,
        ),
        (
            "R-ends-today",
            "validity_interval: {start: \"2026-01-01\", end: \"2026-12-24\"}\n",
            Some("expired: ended 2026-12-24"),
        ),
        (
            "R-starts-tomorrow",
            "validity_interval: {start: \"2026-12-25\"}\n",
            Some("not yet valid: starts 2026-12-25"),
        ),
        (
            "R-starts-later-today",
            "validity_interval: {start: \"2026-12-24T09:00:00Z\"}\n",
            Some("not yet valid"),
        ),
        (
            "R-inverted",
            "validity_interval: {start: \"2026-06-01\", end: \"2026-01-01\"}\n",
            Some("unreadable: the interval ends at or before it starts"),
        ),
        (
            "R-no-start",
            "validity_interval: {end: \"2027-01-01\"}\n",
            Some("unreadable: the interval states no `start`"),
        ),
        (
            "R-no-offset",
            "validity_interval: {start: \"2026-01-01T00:00:00\"}\n",
            Some("unreadable"),
        ),
    ];
    for (risk, fm, _) in &cases {
        record(&root, risk, "Risk");
        ctl(&root, &format!("C{risk}"), fm, risk);
    }
    let (ids, texts) = untreated(&root, &registry);
    let mut expected: Vec<String> = cases
        .iter()
        .filter(|(_, _, why)| why.is_some())
        .map(|(risk, _, _)| (*risk).to_string())
        .collect();
    expected.sort();
    assert_eq!(ids, expected);
    for (risk, _, why) in &cases {
        if let Some(why) = why {
            let text = texts
                .iter()
                .find(|t| t.contains(&format!("'{risk}'")))
                .expect("finding");
            assert!(
                text.contains(&format!("'C{risk}' (validity_interval {why}")),
                "{text}"
            );
        }
    }
    cleanup(&[&root, &dir]);
}

/// R-1: one rejected, one expired and one good control. R-2: only the
/// rejected and the expired one.
fn mixed_corpus(tag: &str) -> (PathBuf, PathBuf, Registry) {
    let dir = module(tag, TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir(tag);
    let expired = "validity_interval: {start: \"2025-01-01\", end: \"2026-01-01\"}\n";
    record(&root, "R-1", "Risk");
    ctl(&root, "C-1a", "status: rejected\n", "R-1");
    ctl(&root, "C-1b", expired, "R-1");
    ctl(&root, "C-1c", "status: approved\n", "R-1");
    record(&root, "R-2", "Risk");
    ctl(&root, "C-2a", "status: rejected\n", "R-2");
    ctl(&root, "C-2b", expired, "R-2");
    (dir, root, registry)
}

#[trace("FR-105-AC-5")]
#[test]
fn tc_one_good_control_among_excluded_ones_treats_the_risk() {
    let (dir, root, registry) = mixed_corpus("mixed");
    let (ids, texts) = untreated(&root, &registry);
    assert_eq!(ids, vec!["R-2"]);
    assert!(
        texts[0].contains(
            "`to_require` excluded: 'C-2a' (status holds 'rejected'), 'C-2b' \
             (validity_interval expired: ended 2026-01-01)"
        ),
        "{texts:?}"
    );
    cleanup(&[&root, &dir]);
}

#[trace("FR-105-AC-6")]
#[test]
fn tc_the_supplied_evaluation_date_decides_and_defaults_to_today() {
    let dir = module("date", TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let root = tmpdir("date");
    record(&root, "R-1", "Risk");
    ctl(
        &root,
        "C-1",
        "validity_interval: {start: \"2026-01-01\", end: \"2027-01-01\"}\n",
        "R-1",
    );
    let during = registry_on(&dir, "2026-06-01");
    let after = registry_on(&dir, "2027-06-01");
    let before = registry_on(&dir, "2025-06-01");
    assert!(untreated(&root, &during).0.is_empty());
    assert_eq!(untreated(&root, &after).0, vec!["R-1"]);
    assert_eq!(untreated(&root, &before).0, vec!["R-1"]);
    assert_eq!(untreated(&root, &after), untreated(&root, &after));

    let unset = Registry::load_module(&dir).expect("load");
    assert_eq!(unset.evaluation_date(), EvaluationDate::today_utc());
    assert!(unset.evaluation_date().is_some());
    cleanup(&[&root, &dir]);
}

#[trace("FR-105-AC-7")]
#[test]
fn tc_a_flow_step_require_leaves_a_threat_with_only_excluded_controls_denied() {
    let dir = module("flow", TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir("flow");
    record(&root, "T-1", "Threat");
    ctl(&root, "C-1", "status: rejected\n", "T-1");
    record(&root, "T-2", "Threat");
    ctl(
        &root,
        "C-2",
        "validity_interval: {start: \"2025-01-01\", end: \"2026-01-01\"}\n",
        "T-2",
    );
    record(&root, "T-3", "Threat");
    ctl(&root, "C-3", "status: approved\n", "T-3");

    let report = validate_bundle_at(&root, &registry, BundlePosture::Okf);
    assert_eq!(reported(&report, "untreated-threat", 3), vec!["T-1", "T-2"]);
    let texts = messages(&report, "untreated-threat");
    assert!(
        texts[0].contains("[excluded: Ctl: C-1 (status holds 'rejected')]"),
        "{texts:?}"
    );
    assert!(
        texts[1].contains("[excluded: Ctl: C-2 (validity_interval expired: ended 2026-01-01)]"),
        "{texts:?}"
    );

    let spec = Spec::from_path(&root);
    let relations = relation_report(
        &spec,
        &registry,
        &[RelationReportMember {
            root: &root,
            matrix: &[],
            unread_sources: &[],
        }],
        &[],
    )
    .expect("report");
    let json = serde_json::to_value(&relations).expect("serialize");
    let denials = json["flow"]["denials"].as_array().expect("denials");
    assert_eq!(denials.len(), 2);
    assert_eq!(
        denials[0]["excluded"],
        serde_json::json!([{
            "id": "C-1", "archetype": "Ctl", "field": "status", "reason": "holds 'rejected'"
        }])
    );
    // The fields `require` reads are facts of the step's archetype.
    let facts = json["flow"]["facts"]["Ctl"].as_array().expect("facts");
    let c1 = facts.iter().find(|f| f["id"] == "C-1").expect("C-1");
    assert_eq!(c1["fields"]["status"], "rejected");
    cleanup(&[&root, &dir]);
}

fn dropped(dir: &Path, root: &Path) -> Vec<String> {
    let registry = registry_on(dir, "2026-12-24");
    let report = validate_bundle_at(root, &registry, BundlePosture::Okf);
    messages(&report, "declared-model-dropped")
}

#[trace("FR-105-AC-8")]
#[test]
fn tc_a_malformed_endpoint_test_drops_only_its_declaration() {
    let root = tmpdir("drop");
    record(&root, "R-1", "Risk");
    for (index, bad) in [
        "{field: status, none_of: [rejected]}",
        "[]",
        "[status]",
        "[{field: status}]",
        "[{field: ' ', in_effect: true}]",
        "[{field: status, none_of: []}]",
        "[{field: status, none_of: [x, ' X ']}]",
        "[{field: status, none_of: [rejected], in_effect: true}]",
        "[{field: status, in_effect: false}]",
        "[{field: status, in_effect: true, when: 1}]",
        "~",
    ]
    .into_iter()
    .enumerate()
    {
        let relation = format!("    to_require: {bad}\n");
        let step = format!("        require: {bad}\n");
        let dir = module(&format!("drop{index}"), &relation, &step, CTL_SCHEMA);
        let texts = dropped(&dir, &root);
        assert_eq!(texts.len(), 2, "{bad}: {texts:?}");
        assert!(
            texts
                .iter()
                .any(|t| t.contains("required_relation 'risk-has-treatment'")
                    && t.contains("`to_require`")),
            "{bad}: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t.contains("flow_rule 'threat-has-treatment'") && t.contains("`require`")),
            "{bad}: {texts:?}"
        );
        cleanup(&[&dir]);
    }

    // A misspelt step field, and a value outside the field's enum.
    let enum_schema = r#"{"type":"object","properties":{"status":{"enum":["draft","approved","rejected"]},"validity_interval":{}}}"#;
    for (tag, step) in [
        (
            "field",
            "        require:\n        - {field: statu, none_of: [rejected]}\n",
        ),
        (
            "enum",
            "        require:\n        - {field: status, none_of: [refused]}\n",
        ),
    ] {
        let dir = module(&format!("drop-{tag}"), "", step, enum_schema);
        let texts = dropped(&dir, &root);
        assert_eq!(texts.len(), 1, "{texts:?}");
        assert!(
            texts[0].contains("flow_rule 'threat-has-treatment'"),
            "{texts:?}"
        );
        assert!(texts[0].contains("`require`"), "{texts:?}");
        cleanup(&[&dir]);
    }
    // A relation value outside the enum would let every rejected control count.
    let typo = "    to_require:\n    - {field: status, none_of: [rejectd]}\n";
    let dir = module("drop-to-enum", typo, "", enum_schema);
    let texts = dropped(&dir, &root);
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(
        texts[0].contains("required_relation 'risk-has-treatment'"),
        "{texts:?}"
    );
    assert!(
        texts[0].contains("`to_require` value 'rejectd'"),
        "{texts:?}"
    );
    cleanup(&[&dir]);

    let dir = module("drop-ok", TO_REQUIRE, REQUIRE, enum_schema);
    assert!(dropped(&dir, &root).is_empty());
    cleanup(&[&root, &dir]);
}

/// A status enum without `rejected`, for an archetype that is not a control.
const RISK_ENUM: &str = r#"{"type":"object","properties":{"status":{"enum":["open","closed"]}}}"#;

#[trace("FR-105-AC-8")]
#[test]
fn tc_free_text_on_a_counterpart_leaves_a_none_of_value_unchecked() {
    let root = tmpdir("free_text");
    record(&root, "R-1", "Risk");
    ctl(&root, "C-1", "status: rejected\n", "R-1");
    let dir = module("free-text", TO_REQUIRE, "", CTL_SCHEMA);
    write(&dir, "schemas/Risk.schema.json", RISK_ENUM);

    assert!(dropped(&dir, &root).is_empty());
    let (ids, _) = untreated(&root, &registry_on(&dir, "2026-12-24"));
    assert_eq!(ids, ["R-1"]);
    cleanup(&[&root, &dir]);
}

#[trace("FR-105-AC-8")]
#[test]
fn tc_an_archetype_without_the_field_does_not_admit_a_none_of_typo() {
    let root = tmpdir("all_enum");
    record(&root, "R-1", "Risk");
    let typo = "    to_require:\n    - {field: status, none_of: [rejectd]}\n";
    let ctl_enum = r#"{"type":"object","properties":{"status":{"enum":["approved","rejected"]}}}"#;
    let dir = module("all-enum", typo, "", ctl_enum);
    write(&dir, "schemas/Risk.schema.json", RISK_ENUM);

    let texts = dropped(&dir, &root);
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(
        texts[0].contains("`to_require` value 'rejectd'"),
        "{texts:?}"
    );
    cleanup(&[&root, &dir]);
}

#[trace("FR-084-AC-32", "FR-105-AC-10")]
#[test]
fn tc_to_rejected_orders_both_causes_together_by_id() {
    let both = "    to_where: {field: kind, values: [technical]}\n    to_require:\n    - {field: status, none_of: [rejected]}\n";
    let dir = module("order", both, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir("order");
    record(&root, "R-1", "Risk");
    ctl(&root, "C-1", "kind: technical\nstatus: rejected\n", "R-1");
    ctl(&root, "C-2", "kind: process\n", "R-1");
    let spec = Spec::from_path(&root);
    let report = relation_report(
        &spec,
        &registry,
        &[RelationReportMember {
            root: &root,
            matrix: &[],
            unread_sources: &[],
        }],
        &[],
    )
    .expect("report");
    let entries: Vec<(&str, &str, bool)> = report.relations[0].rows[0]
        .to_rejected
        .iter()
        .map(|e| (e.id.as_str(), e.field.as_str(), e.reason.is_some()))
        .collect();
    assert_eq!(
        entries,
        vec![("C-1", "status", true), ("C-2", "kind", false)]
    );
    cleanup(&[&root, &dir]);
}

#[trace("FR-105-AC-9")]
#[test]
fn tc_a_to_require_field_nothing_declares_is_reported() {
    let misspelt = "    to_require:\n    - {field: statu, none_of: [rejected]}\n";
    let dir = module("dead", misspelt, REQUIRE, CTL_SCHEMA);
    let registry = registry_on(&dir, "2026-12-24");
    let root = tmpdir("dead");
    record(&root, "R-1", "Risk");
    ctl(&root, "C-1", "status: rejected\n", "R-1");
    let report = validate_bundle_at(&root, &registry, BundlePosture::Okf);
    let texts = messages(&report, "undeclared-relation-vocabulary");
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(texts[0].contains("'risk-has-treatment'"), "{texts:?}");
    assert!(texts[0].contains("`to_require` field 'statu'"), "{texts:?}");

    let dir_ok = module("live", TO_REQUIRE, REQUIRE, CTL_SCHEMA);
    let report = validate_bundle_at(
        &root,
        &registry_on(&dir_ok, "2026-12-24"),
        BundlePosture::Okf,
    );
    assert!(messages(&report, "undeclared-relation-vocabulary").is_empty());
    cleanup(&[&root, &dir, &dir_ok]);
}

#[trace("FR-105-AC-10")]
#[test]
fn tc_the_report_row_and_the_assurance_projection_agree_with_the_finding() {
    let (dir, root, registry) = mixed_corpus("rep");
    let spec = Spec::from_path(&root);
    let report = relation_report(
        &spec,
        &registry,
        &[RelationReportMember {
            root: &root,
            matrix: &[],
            unread_sources: &[],
        }],
        &[],
    )
    .expect("report");
    let rows = &report.relations[0].rows;
    let row = |id: &str| rows.iter().find(|r| r.document.id == id).expect("row");
    assert_eq!(row("R-1").state, RowState::Covered);
    let r2 = row("R-2");
    assert_eq!(r2.state, RowState::Uncovered);
    assert!(r2.linked.is_empty());
    let excluded: Vec<(&str, &str, Option<&str>)> = r2
        .to_rejected
        .iter()
        .map(|e| (e.id.as_str(), e.field.as_str(), e.reason.as_deref()))
        .collect();
    assert_eq!(
        excluded,
        vec![
            ("C-2a", "status", Some("holds 'rejected'")),
            (
                "C-2b",
                "validity_interval",
                Some("expired: ended 2026-01-01")
            ),
        ]
    );

    let spec = Spec::from_repo(load_repo(&root));
    let symbols = extract_tree(&root);
    let export = build_assurance_export(AssuranceInput {
        spec: &spec,
        registry: &registry,
        corpus_root: root.as_path(),
        symbols: &symbols,
        symbol_graph: &SymbolGraph::default(),
    })
    .expect("export");
    let rows: Vec<_> = export
        .relation_observations
        .iter()
        .map(|o| (o.subject.as_deref(), o.availability))
        .collect();
    assert_eq!(
        rows,
        vec![
            (Some("R-1"), RelationAvailability::Available),
            (Some("R-2"), RelationAvailability::Missing),
        ]
    );
    cleanup(&[&root, &dir]);

    // A dangling edge never satisfies a relation with `to_require`, even with
    // `to: []`.
    let outgoing = "    to_require:\n    - {field: status, none_of: [rejected]}\n";
    let dir = tmpdir("mod_dangle");
    write(&dir, "schemas/Ctl.schema.json", CTL_SCHEMA);
    let manifest = |extra: &str| {
        format!(
            "name: dangle\nversion: 0.1.0\ndescription: d\narchetypes:\n\
             - kind: Ctl\n  name: Ctl\n  frontmatter_schema_ref: schemas/Ctl.schema.json\n\
             traceability:\n  required_relations:\n  - name: ctl-names-target\n    from: Ctl\n\
             {extra}    edges: [mitigates]\n    to: []\n    direction: outgoing\n    check: ctl-without-target\n"
        )
    };
    let root = tmpdir("dangle");
    ctl(&root, "C-1", "", "R-404");
    write(&dir, "manifest.yaml", &manifest(""));
    let report = validate_bundle_at(&root, &registry_on(&dir, "2026-12-24"), BundlePosture::Okf);
    assert!(messages(&report, "ctl-without-target").is_empty());
    write(&dir, "manifest.yaml", &manifest(outgoing));
    let report = validate_bundle_at(&root, &registry_on(&dir, "2026-12-24"), BundlePosture::Okf);
    assert_eq!(reported(&report, "ctl-without-target", 1), vec!["C-1"]);
    cleanup(&[&root, &dir]);
}
