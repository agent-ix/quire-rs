//! FR-096-AC-31, AC-32: a flow rule follows the rows of a `## Relationships`
//! table as it follows frontmatter edges.

use ix_trace_rs::trace;
use quire_rs::corpus::{relation_report, CorpusMember, RelationReportMember, Spec};
use quire_rs::Registry;
use serde_json::Value;
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, write};
use crate::link_agreement::validate_members;

/// One step out, one step back in, two steps, a `require` test, and the two
/// tests of whether a link exists.
const RULES: &str = "  \
    - {name: idle, subject: [trial], check: idle-device, rationale: x, \
    match: [{path: [{edge: tries, direction: outgoing, to: [device]}], field: state, any_of: [idle]}], \
    unless_any: [{path: [{edge: excuses, direction: incoming, to: [waiver]}], field: state, any_of: [granted]}]}\n  \
    - {name: closed, subject: [trial], check: closed-site, rationale: x, \
    match: [{path: [{edge: tries, direction: outgoing, to: [device]}, \
    {edge: stands_at, direction: outgoing, to: [site]}], field: state, any_of: [closed]}]}\n  \
    - {name: untried, subject: [device], check: untried, rationale: x, \
    match: [{path: [{edge: tries, direction: incoming, to: [trial]}], field: id, absent: true}]}\n  \
    - {name: tried, subject: [device], check: tried, rationale: x, \
    match: [{path: [{edge: tries, direction: incoming, to: [trial]}], field: id, present: true}]}\n  \
    - {name: live, subject: [trial], check: live-device, rationale: x, \
    match: [{path: [{edge: tries, direction: outgoing, to: [device], \
    require: [{field: state, none_of: [idle]}]}], field: id, present: true}]}\n";

const CHECKS: [&str; 5] = [
    "idle-device",
    "closed-site",
    "untried",
    "tried",
    "live-device",
];

/// A module whose only declarations that name verbs are flow rules.
fn module(mappings: &str) -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "schemas/State.json",
        r#"{"type": "object", "properties": {"state": {"type": "string"}}}"#,
    );
    let kinds: String = ["trial", "device", "site", "waiver"]
        .iter()
        .map(|kind| {
            format!(
                "- {{name: {kind}, frontmatter_schema_ref: schemas/State.json, allowed_links: \
                 {{tries: [device], tried_by: [trial], stands_at: [site], excuses: [trial]}}}}\n"
            )
        })
        .collect();
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: rows\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/rows\n  \
             exports: [trial, device, site, waiver]\n  targets: [json-schema, markdown]\n  \
             mappings: [{mappings}]\nedge_types:\n  \
             tries: {{description: x, category: structural, inverse: tried_by}}\n  \
             stands_at: {{description: x, category: structural}}\n  \
             excuses: {{description: x, category: structural}}\nartifact_types:\n{kinds}\
             traceability:\n  flow_rules:\n{RULES}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (dir, registry)
}

type Doc = (&'static str, String);
type Links<'a> = &'a [(&'a str, &'a str)];

/// Which forms a document states its links in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Form {
    Frontmatter,
    Rows,
    Both,
}

fn doc(form: Form, id: &'static str, kind: &str, state: &str, links: Links) -> Doc {
    let mut text =
        format!("---\nid: {id}\ntype: {kind}\nobject: {kind}\ntitle: {id}\nstate: {state}\n");
    if form != Form::Rows && !links.is_empty() {
        text.push_str("relationships:\n");
        for (verb, target) in links {
            text.push_str(&format!("  - {{type: {verb}, target: \"{target}\"}}\n"));
        }
    }
    text.push_str(&format!("---\n\n# {id}\n"));
    if form != Form::Frontmatter && !links.is_empty() {
        text.push_str(
            "\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n",
        );
        for (index, (verb, target)) in links.iter().enumerate() {
            text.push_str(&format!("| r{index} | {verb} | {target} | 0..1 |\n"));
        }
    }
    (id, text)
}

/// A trial of an idle device at a closed site and of a live device.
fn trials(form: Form) -> Vec<Doc> {
    let tries = [("tries", "D-1"), ("tries", "D-2")];
    vec![
        doc(form, "T-1", "trial", "open", &tries),
        doc(form, "D-1", "device", "idle", &[("stands_at", "S-1")]),
        doc(form, "D-2", "device", "live", &[]),
        doc(form, "D-3", "device", "live", &[]),
        doc(form, "S-1", "site", "closed", &[]),
    ]
}

fn found(registry: &Registry, check: &str, docs: &[Doc]) -> Vec<String> {
    let dir = corpus(docs);
    messages(&validate_members(&[("o/a", &dir)], registry), check)
}

/// How many denials each of [`CHECKS`] has.
fn counts(registry: &Registry, docs: &[Doc]) -> [usize; 5] {
    CHECKS.map(|check| found(registry, check, docs).len())
}

#[trace("FR-096-AC-31")]
#[test]
fn a_rule_reads_rows_as_it_reads_frontmatter() {
    let (_m, registry) = module("relationships");
    let stated = trials(Form::Frontmatter);
    assert_eq!(counts(&registry, &stated), [1, 1, 1, 2, 1]);
    for form in [Form::Rows, Form::Both] {
        let docs = trials(form);
        for check in CHECKS {
            assert_eq!(
                found(&registry, check, &docs),
                found(&registry, check, &stated),
                "{check} {form:?}"
            );
        }
    }

    // A row clears a denial as an edge does.
    let mut excused = trials(Form::Rows);
    let excuses = [("excuses", "T-1")];
    excused.push(doc(Form::Rows, "W-1", "waiver", "granted", &excuses));
    assert_eq!(found(&registry, "idle-device", &excused), [""; 0]);

    // The inverse label, stated from the device.
    let inverse = [
        doc(Form::Rows, "T-1", "trial", "open", &[]),
        doc(Form::Rows, "D-1", "device", "idle", &[("tried_by", "T-1")]),
    ];
    assert_eq!(counts(&registry, &inverse), [1, 0, 0, 1, 0]);
}

#[trace("FR-096-AC-31")]
#[test]
fn a_row_follows_to_another_member_and_nowhere_else() {
    let (_m, registry) = module("relationships");
    let trial = |target: &str| doc(Form::Rows, "T-1", "trial", "open", &[("tries", target)]);
    let device = || doc(Form::Rows, "D-1", "device", "idle", &[]);

    let (a, b) = (corpus(&[trial("ix://o/b/D-1")]), corpus(&[device()]));
    let report = validate_members(&[("o/a", &a), ("o/b", &b)], &registry);
    let idle = messages(&report, "idle-device");
    assert_eq!(idle.len(), 1, "{idle:?}");
    assert!(idle[0].contains("D-1") && idle[0].contains("o/b"));
    assert_eq!(messages(&report, "untried"), [""; 0]);

    // A target that is not loaded, one that is no single reference, and one of
    // an archetype outside `to`.
    let site = doc(Form::Rows, "S-1", "site", "idle", &[]);
    for target in ["D-9", "ix://o/b/D-1", "D-1, D-1", "S-1"] {
        let docs = [trial(target), device(), site.clone()];
        assert_eq!(counts(&registry, &docs), [0, 0, 1, 0, 0], "{target}");
    }

    // Without the mapping the table states no edge.
    let (_n, unmapped) = module("typed-table");
    assert_eq!(counts(&unmapped, &trials(Form::Rows)), [0, 0, 3, 0, 0]);
}

/// The flow report over `docs`, as JSON.
fn flow(registry: &Registry, docs: &[Doc]) -> Value {
    let dir = corpus(docs);
    let load = quire_rs::corpus::walk::load_repo(&dir.path().join("spec"));
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("o/a".to_string()),
        load,
    }])
    .expect("corpus");
    let member = RelationReportMember {
        root: dir.path(),
        matrix: &[],
        unread_sources: &[],
    };
    let report = relation_report(&spec, registry, &[member], &[]).expect("report");
    serde_json::to_value(report.flow.expect("flow section")).expect("serializes")
}

#[trace("FR-096-AC-32")]
#[test]
fn the_flow_report_holds_the_links_and_the_denials_of_the_rows() {
    let (_m, registry) = module("relationships");
    let stated = flow(&registry, &trials(Form::Frontmatter));
    for form in [Form::Rows, Form::Both] {
        assert_eq!(flow(&registry, &trials(form)), stated, "{form:?}");
    }
    let edges = stated["facts"]["trial"][0]["edges"].as_array().unwrap();
    let targets: Vec<_> = edges.iter().map(|e| &e["target"]["id"]).collect();
    assert_eq!(targets, ["D-1", "D-2"]);
    let denials = stated["denials"].as_array().unwrap();
    let found: usize = counts(&registry, &trials(Form::Rows)).iter().sum();
    assert_eq!(denials.len(), found);
}
