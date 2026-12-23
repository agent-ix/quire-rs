//! Selected record keys on the relation report (FR-058-AC-36/37,
//! FR-084-AC-20..28).
//!
//! Every kind, verb and key is authored in the fixture module
//! (`tests/fixtures/traceability/record-keys`); the engine knows none.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::corpus::{relation_report, RelationReportMember, Spec};
use quire_rs::traceability::RequiredRelationDropCause;
use quire_rs::{validate_bundle_at, BundlePosture, Registry};
use serde_json::{json, Value};
use tempfile::TempDir;

fn fixture() -> Registry {
    let registry = Registry::load_module(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/record-keys"),
    )
    .expect("fixture module loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn fixture_with_marked_field() -> (TempDir, Registry) {
    let root = TempDir::new().expect("temp module");
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/record-keys");
    copy_dir(&source, root.path());

    let manifest_path = root.path().join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["artifact_types"][1]["body_extraction"]["yield_pattern"]["match"]["bound_field"] =
        serde_yaml::from_str("from: frontmatter_field\npath: [bound_field]\nrequired: false\n")
            .unwrap();
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();

    let schema_path = root.path().join("schemas/Classification.json");
    let mut schema: Value = serde_json::from_slice(&fs::read(&schema_path).unwrap()).unwrap();
    schema["properties"]["bound_field"] = json!({
        "type": "string",
        "x-quire-property-field-reference": true
    });
    fs::write(&schema_path, serde_json::to_vec_pretty(&schema).unwrap()).unwrap();

    let registry = Registry::load_module(root.path()).expect("marked fixture module loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (root, registry)
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, body).expect("write");
}

fn pointing(id: &str, ty: &str, record: &str, targets: &[&str]) -> String {
    let mut rels = String::from("relationships:\n");
    for target in targets {
        rels.push_str(&format!(
            "  - target: \"{target}\"\n    type: \"classified-as\"\n"
        ));
    }
    format!("---\nid: {id}\ntype: {ty}\ntitle: {id}\n{record}{rels}---\n\n# {id}\n")
}

fn connection(id: &str, targets: &[&str]) -> String {
    pointing(id, "Connection", "", targets)
}

fn classification(id: &str, record: &str) -> String {
    format!("---\nid: {id}\ntype: Classification\ntitle: {id}\n{record}---\n\n# {id}\n")
}

/// The corpus: CLS-001 states `cats` and `lvl`, CLS-002 only `lvl`, CLS-003 an
/// out-of-enum `cats`, CLS-004 is pointed at by nothing, CLS-005 authors the
/// mapped key and the literal one, CLS-006 only the mapped key, CLS-007 two
/// keys stated out of lexical order, CLS-008 states no key at all. CONN-000
/// and CONN-004 also point at CLS-001 and CONN-004 at CLS-008, so CLS-001 has
/// three connections; CONN-009 points at nothing.
fn corpus() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let docs = [
        (
            "CONN-001",
            connection("CONN-001", &["CLS-001", "CLS-002", "CLS-003"]),
        ),
        ("CONN-002", connection("CONN-002", &["CLS-005", "CLS-006"])),
        ("CONN-003", connection("CONN-003", &["CLS-007"])),
        ("CONN-000", connection("CONN-000", &["CLS-001"])),
        ("CONN-004", connection("CONN-004", &["CLS-001", "CLS-008"])),
        ("CONN-009", connection("CONN-009", &[])),
        (
            "LINK-001",
            pointing("LINK-001", "Link", "cats: [b]\n", &["CLS-001", "CLS-404"]),
        ),
        (
            "CLS-001",
            classification("CLS-001", "cats: [a, b]\nlvl: hi\n"),
        ),
        ("CLS-002", classification("CLS-002", "lvl: lo\n")),
        ("CLS-003", classification("CLS-003", "cats: [x]\n")),
        ("CLS-004", classification("CLS-004", "cats: [c]\n")),
        ("CLS-005", classification("CLS-005", "raw_tag: t\ntag: t\n")),
        ("CLS-006", classification("CLS-006", "raw_tag: q\n")),
        (
            "CLS-007",
            classification("CLS-007", "zeta: z\nalpha: a\nlvl: hi\n"),
        ),
        ("CLS-008", classification("CLS-008", "")),
    ];
    for (id, text) in docs {
        write(dir.path(), &format!("spec/{id}.md"), &text);
    }
    dir
}

fn report(dir: &TempDir, registry: &Registry) -> Value {
    let spec = Spec::from_path(&dir.path().join("spec"));
    let report = relation_report(
        &spec,
        registry,
        &[RelationReportMember {
            root: dir.path(),
            matrix: &[],
            unread_sources: &[],
        }],
        &[],
    )
    .expect("report");
    serde_json::to_value(report).expect("serializes")
}

fn section<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["relations"]
        .as_array()
        .expect("relations")
        .iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("no section {name}"))
}

fn row<'a>(section: &'a Value, id: &str) -> &'a Value {
    section["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["document"]["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn linked<'a>(row: &'a Value, id: &str) -> &'a Value {
    row["linked"]
        .as_array()
        .expect("linked")
        .iter()
        .find(|l| l["id"] == id)
        .unwrap_or_else(|| panic!("no linked {id}"))
}

#[trace("FR-084-AC-20", "FR-084-AC-21")]
#[test]
fn tc_record_is_carried_in_authored_order_and_absent_when_unstated() {
    let report = report(&corpus(), &fixture());
    let outgoing = row(section(&report, "conn-classified"), "CONN-001");

    assert_eq!(
        linked(outgoing, "CLS-001")["record"],
        json!({"cats": ["a", "b"]})
    );
    // The control: a classification stating no selected key has no `record`
    // key at all, neither `{}` nor `"cats": []`.
    let unstated = linked(outgoing, "CLS-002");
    assert!(unstated.get("record").is_none(), "{unstated}");

    // A classification with an empty record is likewise absent, as a linked
    // entry and as the obliged document of the converse relation.
    let empty = row(section(&report, "conn-classified"), "CONN-004");
    assert!(linked(empty, "CLS-008").get("record").is_none());
    let converse = row(section(&report, "cls-used"), "CLS-008");
    assert!(converse["document"].get("record").is_none(), "{converse}");
    assert_eq!(
        linked(empty, "CLS-001")["record"],
        json!({"cats": ["a", "b"]})
    );
}

#[trace("FR-084-AC-22")]
#[test]
fn tc_unselected_keys_appear_nowhere() {
    let report = report(&corpus(), &fixture());
    let text = serde_json::to_string(section(&report, "conn-classified")).unwrap();
    assert!(text.contains("\"cats\""), "{text}");
    assert!(!text.contains("lvl"), "{text}");
    assert!(!text.contains("\"hi\""), "{text}");
    let text = serde_json::to_string(section(&report, "cls-used")).unwrap();
    assert!(!text.contains("lvl"), "{text}");
}

#[trace("FR-084-AC-24")]
#[test]
fn tc_record_is_omitted_without_schema_when_invalid_or_dangling() {
    let report = report(&corpus(), &fixture());
    let outgoing = row(section(&report, "conn-classified"), "CONN-001");
    // No resolved data_schema: the obliged connection carries no record.
    assert!(outgoing["document"].get("record").is_none());
    // Enum violation.
    assert!(linked(outgoing, "CLS-003").get("record").is_none());
    // Duplicate record key: `tag` is filled by `raw_tag` and authored literally.
    let tag = row(section(&report, "conn-classified-tag"), "CONN-002");
    assert!(linked(tag, "CLS-005").get("record").is_none());
    // The control: a valid document of the same relation keeps its keys.
    assert_eq!(linked(tag, "CLS-006")["record"], json!({"tag": "q"}));
    // A dangling entry has no document and carries no record.
    let any = row(section(&report, "link-classified-any"), "LINK-001");
    // The control: the resolved entry of the same row keeps its keys.
    assert_eq!(
        linked(any, "CLS-001")["record"],
        json!({"cats": ["a", "b"]})
    );
    assert_eq!(any["document"]["record"], json!({"cats": ["b"]}));
    let dangling = any["linked"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["resolution"] == "dangling")
        .expect("dangling entry");
    assert!(dangling.get("record").is_none(), "{dangling}");
}

#[trace("FR-084-AC-24", "FR-069-AC-52")]
#[test]
fn tc_relation_report_omits_rejected_composed_record() {
    let (_module, registry) = fixture_with_marked_field();
    let dir = corpus();
    write(
        dir.path(),
        "spec/CONN-010.md",
        &connection("CONN-010", &["CLS-010"]),
    );
    write(
        dir.path(),
        "spec/CLS-010.md",
        &classification("CLS-010", "cats: [a]\nbound_field: missing_field\n"),
    );

    let report = report(&dir, &registry);
    let outgoing = row(section(&report, "conn-classified"), "CONN-010");
    assert!(
        linked(outgoing, "CLS-010").get("record").is_none(),
        "a rejected composed record must not appear in the relation report: {outgoing}"
    );
}

#[trace("FR-084-AC-25")]
#[test]
fn tc_record_keys_are_ordered_by_name_and_reports_are_byte_identical() {
    let dir = corpus();
    let registry = fixture();
    let first = serde_json::to_string(&report(&dir, &registry)).unwrap();
    let second = serde_json::to_string(&report(&dir, &registry)).unwrap();
    assert_eq!(first, second);
    assert!(
        first.contains("\"record\":{\"alpha\":\"a\",\"zeta\":\"z\"}"),
        "{first}"
    );
}

#[trace("FR-084-AC-26")]
#[test]
fn tc_relation_without_record_keys_serializes_no_record() {
    let report = report(&corpus(), &fixture());
    let text = serde_json::to_string(section(&report, "conn-classified-plain")).unwrap();
    assert!(!text.contains("record"), "{text}");
}

#[trace("FR-084-AC-27")]
#[test]
fn tc_record_follows_criteria() {
    let report = report(&corpus(), &fixture());
    let outgoing = row(section(&report, "conn-classified"), "CONN-001");
    let text = serde_json::to_string(linked(outgoing, "CLS-001")).unwrap();
    let criteria = text.find("\"criteria\"").expect("criteria");
    let record = text.find("\"record\"").expect("record");
    assert!(criteria < record, "{text}");
}

#[trace("FR-084-AC-28")]
#[test]
fn tc_incoming_relation_is_the_converse_view() {
    let report = report(&corpus(), &fixture());
    let used = section(&report, "cls-used");
    let first = row(used, "CLS-001");
    assert_eq!(first["document"]["record"], json!({"cats": ["a", "b"]}));
    let ids: Vec<&str> = first["linked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["CONN-000", "CONN-001", "CONN-004"]);
    // A classification no connection points at is an uncovered row.
    assert_eq!(row(used, "CLS-004")["state"], "uncovered");
    assert_eq!(row(used, "CLS-004")["linked"], json!([]));
    // Every pairing of the outgoing view appears as its converse here.
    let outgoing = section(&report, "conn-classified");
    for connection in outgoing["rows"].as_array().unwrap() {
        for entry in connection["linked"].as_array().unwrap() {
            let back = row(used, entry["id"].as_str().unwrap());
            assert!(
                back["linked"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|l| l["id"] == connection["document"]["id"]),
                "{entry}"
            );
        }
    }
}

#[trace("FR-058-AC-37")]
#[test]
fn tc_record_keys_do_not_change_which_documents_are_obliged_or_satisfied() {
    let report = report(&corpus(), &fixture());
    let states = |name: &str| -> Vec<(String, String)> {
        section(&report, name)["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["document"]["id"].as_str().unwrap().to_string(),
                    r["state"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    assert_eq!(states("conn-classified"), states("conn-classified-plain"));
    assert!(!states("conn-classified").is_empty());
}

/// The `trace:` findings of the corpus under `registry`, in report order.
fn trace_findings(dir: &TempDir, registry: &Registry) -> Vec<String> {
    let report = validate_bundle_at(dir.path(), registry, BundlePosture::Okf);
    report
        .errors
        .iter()
        .chain(report.warnings.iter())
        .map(|finding| format!("{finding:?}"))
        .collect()
}

#[trace("FR-058-AC-37")]
#[test]
fn tc_record_keys_leave_trace_findings_byte_identical() {
    let dir = corpus();
    let with = inline_registry(&manifest(Some("[cats]"), "Connection", "[Classification]"));
    let without = inline_registry(&manifest(None, "Connection", "[Classification]"));
    let (with, without) = (
        with.expect("loads with record_keys"),
        without.expect("loads without"),
    );
    let findings = trace_findings(&dir, &with);
    // The control: the unconnected CONN-009 does fire, so identity is not vacuous.
    assert!(
        findings.iter().any(|f| f.contains("CONN-009")),
        "{findings:?}"
    );
    assert_eq!(findings, trace_findings(&dir, &without));
}

fn manifest(record_keys: Option<&str>, from: &str, to: &str) -> String {
    let record_keys =
        record_keys.map_or_else(String::new, |keys| format!("    record_keys: {keys}\n"));
    format!(
        "name: rk\nversion: 0.1.0\nartifact_types:\n- name: Connection\n- name: Classification\n  data_schema:\n    schema: schemas/Classification.json\nsemantic:\n  contract_version: 1.0.0\n  package: agent-ix/rk\n  exports: [Classification]\n  targets: [json-schema, markdown]\ntraceability:\n  required_relations:\n  - name: r1\n    from: {from}\n    edges: [classified-as]\n    to: {to}\n    direction: outgoing\n    check: c1\n{record_keys}"
    )
}

fn inline_registry(manifest: &str) -> Result<Registry, String> {
    let schema = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/record-keys/schemas/Classification.json"),
    )
    .expect("schema");
    let schemas = BTreeMap::from([("schemas/Classification.json".to_string(), schema)]);
    match Registry::from_inline_parts(manifest.as_bytes(), &schemas) {
        Err(error) => Err(error.to_string()),
        Ok(registry) if registry.failures().is_empty() => Ok(registry),
        Ok(registry) => Err(format!("{:?}", registry.failures())),
    }
}

/// The archetype is the concept `type` alone: a `Connection` (no `data_schema`)
/// naming a schema-bearing `object` carries no record, while its `type`-keyed
/// control does.
#[trace("FR-084-AC-30")]
#[test]
fn tc_record_is_resolved_by_type_never_by_object() {
    let dir = corpus();
    write(
        dir.path(),
        "spec/CONN-010.md",
        &pointing(
            "CONN-010",
            "Connection",
            "object: Classification\ncats: [a]\n",
            &["CLS-001"],
        ),
    );
    let report = report(&dir, &fixture());
    let outgoing = row(section(&report, "conn-classified"), "CONN-010");
    assert!(outgoing["document"].get("record").is_none(), "{outgoing}");
    assert_eq!(
        linked(outgoing, "CLS-001")["record"],
        json!({"cats": ["a", "b"]})
    );
}

/// ... and the converse: a `Classification` naming another `object` still
/// resolves its record from `Classification`, the `type`.
#[trace("FR-084-AC-30")]
#[test]
fn tc_record_follows_type_when_object_differs() {
    let dir = corpus();
    write(
        dir.path(),
        "spec/CLS-009.md",
        &classification("CLS-009", "object: Connection\ncats: [a]\n"),
    );
    write(
        dir.path(),
        "spec/CONN-010.md",
        &connection("CONN-010", &["CLS-009"]),
    );
    let report = report(&dir, &fixture());
    let outgoing = row(section(&report, "conn-classified"), "CONN-010");
    assert_eq!(
        linked(outgoing, "CLS-009")["record"],
        json!({"cats": ["a"]})
    );
}

fn refusal(record_keys: &str, from: &str, to: &str) -> String {
    inline_registry(&manifest(Some(record_keys), from, to))
        .err()
        .unwrap_or_default()
}

#[trace("FR-058-AC-36")]
#[test]
fn tc_record_keys_are_refused_at_load_unless_an_endpoint_declares_them() {
    for (record_keys, why) in [
        ("[]", "empty"),
        ("cats", "not a list"),
        ("null", "null"),
        ("[\" \"]", "blank"),
        ("[cats, cats]", "repeated"),
    ] {
        let message = refusal(record_keys, "Connection", "[Classification]");
        assert!(message.contains("r1"), "{why}: {message}");
        assert!(message.contains("record_keys"), "{why}: {message}");
    }
    let message = refusal("[nope]", "Connection", "[Classification]");
    assert!(
        message.contains("r1") && message.contains("nope"),
        "{message}"
    );

    // Declared by only one endpoint archetype: accepted.
    assert_eq!(refusal("[cats]", "Connection", "[Classification]"), "");
    // `to: []` leaves `from` the only endpoint, so a key only the counterpart
    // declares is refused ...
    let message = refusal("[cats]", "Connection", "[]");
    assert!(
        message.contains("r1") && message.contains("cats"),
        "{message}"
    );
    // ... and the same key is accepted once `from` declares it.
    assert_eq!(refusal("[cats]", "Classification", "[]"), "");
}

#[trace("FR-058-AC-36", "FR-058-AC-48")]
#[test]
fn tc_dropped_relation_cause_distinguishes_invalid_keys_from_unavailable_keys() {
    let schema = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/record-keys/schemas/Classification.json"),
    )
    .expect("schema");
    let schemas = BTreeMap::from([("schemas/Classification.json".to_string(), schema)]);

    let cause = |record_keys: &str| {
        let registry = Registry::from_inline_parts(
            manifest(Some(record_keys), "Connection", "[Classification]").as_bytes(),
            &schemas,
        )
        .expect("a bad relation is reported without dropping the whole module");
        let (failure, declaration) = registry
            .dropped_declarations()
            .find(|(_, declaration)| declaration.kind.as_str() == "required_relation")
            .expect("required relation drop is retained");
        assert_eq!(declaration.item, "r1");
        assert!(failure.reason.contains("r1"), "{}", failure.reason);
        declaration.required_relation_cause
    };

    assert_eq!(
        cause("null"),
        Some(RequiredRelationDropCause::InvalidDeclaration)
    );
    assert_eq!(
        cause("[notDeclared]"),
        Some(RequiredRelationDropCause::UndeclaredRecordKey)
    );
}

/// A data-classification record under names the engine does not know
/// (FR-084-AC-23, backing spec-objects-architecture FR-013).
#[trace("FR-084-AC-23")]
#[test]
fn tc_regulated_categories_are_carried_without_the_level() {
    let schema = r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"level":{"enum":["restricted","open"]},"regulatedCategories":{"type":"array","items":{"enum":["health","personal","financial"]},"uniqueItems":true}},"additionalProperties":false}"#;
    let manifest = "name: dc\nversion: 0.1.0\nartifact_types:\n- name: Connection\n- name: DataClass\n  data_schema:\n    schema: schemas/DataClass.json\nsemantic:\n  contract_version: 1.0.0\n  package: agent-ix/dc\n  exports: [DataClass]\n  targets: [json-schema, markdown]\ntraceability:\n  required_relations:\n  - name: uses\n    from: Connection\n    edges: [classified-as]\n    to: [DataClass]\n    direction: outgoing\n    check: c1\n    record_keys: [regulatedCategories]\n";
    let schemas = BTreeMap::from([("schemas/DataClass.json".to_string(), schema.to_string())]);
    let registry = Registry::from_inline_parts(manifest.as_bytes(), &schemas).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());

    let dir = TempDir::new().expect("tempdir");
    let class = |id: &str, record: &str| {
        format!("---\nid: {id}\ntype: DataClass\ntitle: {id}\n{record}---\n\n# {id}\n")
    };
    write(
        dir.path(),
        "spec/CONN-001.md",
        &connection("CONN-001", &["DC-001", "DC-002"]),
    );
    write(
        dir.path(),
        "spec/DC-001.md",
        &class(
            "DC-001",
            "level: restricted\nregulatedCategories: [health]\n",
        ),
    );
    write(
        dir.path(),
        "spec/DC-002.md",
        &class("DC-002", "level: restricted\n"),
    );

    let report = report(&dir, &registry);
    let text = serde_json::to_string(section(&report, "uses")).unwrap();
    let outgoing = row(section(&report, "uses"), "CONN-001");
    assert_eq!(
        linked(outgoing, "DC-001")["record"],
        json!({"regulatedCategories": ["health"]})
    );
    assert!(
        !text.contains("level") && !text.contains("restricted"),
        "{text}"
    );
    assert!(linked(outgoing, "DC-002").get("record").is_none());
}

/// A kind whose relationships cannot be read withholds the typed relation keys
/// it would have flattened into the record, such as `emits`, and only those:
/// the same document still carries a selection of unrelated keys.
#[test]
fn tc_unreadable_relationships_withhold_typed_relation_keys() {
    let core = format!(
        "https://schemas.agent-ix.org/semantic-core/{}/SemanticId.json",
        quire_rs::semantic::embedded::embedded_semantic_core_version()
    );
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "cats": {"type": "array", "items": {"enum": ["a", "b"]}},
            "emits": {"type": "array", "items": {"$ref": core}}
        },
        "additionalProperties": false
    });
    let manifest = "name: tr\nversion: 0.1.0\nedge_types:\n  emits: {description: x, category: dataflow}\n  classified-as: {description: x, category: traceability}\nartifact_types:\n- name: Connection\n- name: Svc\n  data_schema:\n    schema: schemas/Svc.json\n  allowed_links:\n    emits: [Svc]\nsemantic:\n  contract_version: 1.0.0\n  package: agent-ix/tr\n  exports: [Svc]\n  targets: [json-schema, markdown]\n  mappings: [relationships]\ntraceability:\n  required_relations:\n  - name: typed\n    from: Connection\n    edges: [classified-as]\n    to: [Svc]\n    direction: outgoing\n    check: c1\n    record_keys: [cats, emits]\n  - name: plain\n    from: Connection\n    edges: [classified-as]\n    to: [Svc]\n    direction: outgoing\n    check: c2\n    record_keys: [cats]\n";
    let schemas = BTreeMap::from([("schemas/Svc.json".to_string(), schema.to_string())]);
    let registry = Registry::from_inline_parts(manifest.as_bytes(), &schemas).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());

    let svc = |id: &str, rows: &str| {
        format!(
            "---\nid: {id}\ntype: Svc\ntitle: {id}\ncats: [a]\n---\n\n# {id}\n\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n{rows}"
        )
    };
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "spec/CONN-001.md",
        &connection("CONN-001", &["SVC-001"]),
    );
    // The corpus has no bundle package, so the relationships kind cannot be read.
    write(dir.path(), "spec/SVC-001.md", &svc("SVC-001", ""));

    let report = report(&dir, &registry);
    let carried = |name: &str| linked(row(section(&report, name), "CONN-001"), "SVC-001");
    assert!(carried("typed").get("record").is_none(), "{report}");
    assert_eq!(
        carried("plain")["record"],
        json!({"cats": ["a"]}),
        "{report}"
    );
}
