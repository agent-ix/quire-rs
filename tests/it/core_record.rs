//! Shared record and profile checks across the artifact validation routes.

use std::collections::BTreeMap;
use std::fs;

use ix_trace_rs::trace;
use quire_rs::{
    apply_patch, extract_filament_core, harvest_edges, parse_document, validate, validate_all,
    validate_block, validate_bundle_at, validate_document, validate_document_in_registry,
    BundlePosture, LoadedDocument, Registry,
};
use quire_rs::{validate_base_concept, validate_concept_shape};
use serde_json::json;
use serde_json::Value;

#[trace("FR-037-AC-7", "FR-037-AC-8")]
#[test]
fn core_record_requires_valid_shared_values() {
    let valid = json!({
        "type": "note", "id": "N", "classification": "internal", "status": "draft",
        "uuid": "67d76121-0b41-4520-9980-86f61a447928", "updated": "2024-02-29",
        "relationships": [{"target":"X"}]
    });
    assert!(validate_base_concept(valid.as_object().unwrap()).is_empty());
    for (key, value) in [
        ("id", json!(2)),
        ("title", json!([])),
        ("status", json!(false)),
        ("classification", json!(null)),
        ("uuid", json!("bad")),
        ("updated", json!("2025-02-29")),
        ("relationships", json!({})),
        ("relationships", json!([{}])),
        ("relationships", json!([{"target":""}])),
        ("relationships", json!([{"target":"N", "type":null}])),
        ("relationships", json!([{"target":"N", "type":""}])),
    ] {
        let mut invalid = valid.clone();
        invalid[key] = value;
        for check in [validate_base_concept, validate_concept_shape] {
            let errors = check(invalid.as_object().unwrap());
            assert_eq!(errors.len(), 1, "{invalid} => {errors:?}");
            assert!(errors[0].message.contains(key), "{errors:?}");
        }
    }
}

const PIN: &str = "core_record: {version: 1.0.0, profile: {owner: agent-ix/spec-objects-enterprise, id: enterprise, version: 1.0.0}}";

fn note_registry(pin: &str) -> Registry {
    let manifest = format!("name: example\n{pin}\nartifact_types:\n- name: note\n  frontmatter_schema_ref: note.json\n");
    let schema = json!({
        "type": "object",
        "properties": {
            "status":{"enum":["draft"]},
            "description":{"type":"object"},
            "payload":{"type":"object","additionalProperties":false}
        },
        "additionalProperties":false
    });
    let registry = Registry::from_inline_parts(
        manifest.as_bytes(),
        &BTreeMap::from([("note.json".into(), schema.to_string())]),
    )
    .unwrap();
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

#[trace("FR-069-AC-48", "FR-069-AC-49")]
#[test]
fn enterprise_profile_two_admits_the_generic_classification_levels() {
    let registry = note_registry(&PIN.replace("version: 1.0.0}}", "version: 2.0.0}}"));
    let note = registry.archetype("note").unwrap();
    for level in ["public", "internal", "confidential", "restricted"] {
        let text = format!("---\nid: A\nclassification: {level}\nstatus: draft\n---\n");
        assert!(validate_document(note, &text).is_valid, "{level}");
    }
    for old in ["staff", "leadership"] {
        let text = format!("---\nid: A\nclassification: {old}\nstatus: draft\n---\n");
        assert!(!validate_document(note, &text).is_valid, "{old}");
    }
    let old = note_registry(PIN);
    let note = old.archetype("note").unwrap();
    assert!(validate_document(note, "---\nid: A\nclassification: leadership\n---\n").is_valid);
    assert!(!validate_document(note, "---\nid: A\nclassification: confidential\n---\n").is_valid);
}

#[trace("FR-069-AC-48")]
#[test]
fn exact_pins_are_required_in_both_loaders() {
    let root = tempfile::tempdir().unwrap();
    for invalid in [
        "core_record: null".to_string(),
        "core_record: {version: 1.0.0}".to_string(),
        PIN.replacen("1.0.0", "2.0.0", 1),
        PIN.replace("owner: agent-ix/", "owner: other/"),
        PIN.replace("id: enterprise", "id: engineering"),
        PIN.replace("1.0.0}}", "1.0.1}}"),
        PIN.replace("id:", "extra: true, id:"),
    ] {
        let manifest = format!(
            "name: example\n{invalid}\nartifact_types:\n- name: note\n  grammar_ref: note\n"
        );
        fs::write(root.path().join("manifest.yaml"), &manifest).unwrap();
        for result in [
            Registry::from_inline_parts(manifest.as_bytes(), &BTreeMap::new()),
            Registry::load_module(root.path()),
        ] {
            assert!(
                result.unwrap_err().to_string().contains("core_record"),
                "{invalid}"
            );
        }
    }
}

#[trace("FR-037-AC-7", "FR-037-AC-9", "FR-069-AC-49", "FR-069-AC-50")]
#[test]
fn closed_document_and_artifact_json_intersect_local_rules() {
    let registry = note_registry(PIN);
    let note = registry.archetype("note").unwrap();
    let data = json!({"id":"A", "status":"draft","classification":"staff","updated":"2024-02-29"});
    let text = "---\nid: A\nclassification: staff\nstatus: draft\nupdated: '2024-02-29'\n---\n";
    assert!(validate_document(note, text).is_valid);
    assert!(validate_document_in_registry(&registry, note, text).is_valid);
    assert!(!validate_document(note, &text.replace("2024", "2025")).is_valid);
    assert!(validate(note, &data).is_ok());
    assert!(validate(note, &json!({"description":{}})).is_ok());
    assert_eq!(apply_patch(note, &json!({}), &data).unwrap(), data);
    assert!(validate_block(note, &data).is_err());
    let rename = validate(note, &json!({"audience":"staff"}))
        .unwrap_err()
        .to_string();
    assert!(
        rename.contains("rename") && rename.contains("classification"),
        "{rename}"
    );
    assert!(registry.schema_for("note").unwrap()["properties"]
        .get("id")
        .is_none());
    for patch in [
        json!({"id":1}),
        json!({"classification":"internal"}),
        json!({"updated":"2023-02-29"}),
        json!({"audience":"staff"}),
        json!({"status":"closed"}),
        json!({"payload":{"id":"A"}}),
        json!({"unknown":true}),
    ] {
        assert!(validate_all(note, &patch).is_err(), "{patch}");
        assert!(validate(note, &patch).is_err(), "{patch}");
        assert!(apply_patch(note, &data, &patch).is_err(), "{patch}");
    }
    assert_eq!(
        validate_all(note, &json!({"updated":"bad","uuid":"bad"}))
            .unwrap_err()
            .len(),
        2
    );
}

#[trace("FR-038-AC-14", "FR-037-AC-8", "FR-069-AC-49")]
#[test]
fn both_postures_enforce_shared_values_once_and_preserve_unknown_type_policy() {
    let registry = note_registry(PIN);
    let root = tempfile::tempdir().unwrap();
    for posture in [BundlePosture::Strict, BundlePosture::Okf] {
        for (name, field, needle) in [
            ("note", "updated: '2025-02-29'", "updated"),
            ("foreign", "uuid: bad", "uuid"),
            ("note", "classification: public", "classification"),
            (
                "note",
                "relationships: [{target: A, type: 4}]",
                "relationships",
            ),
        ] {
            fs::write(
                root.path().join("note.md"),
                format!("---\nid: A\ntype: {name}\n{field}\n---\n"),
            )
            .unwrap();
            let report = validate_bundle_at(root.path(), &registry, posture);
            assert_eq!(
                report
                    .errors
                    .iter()
                    .filter(|e| e.reason == "frontmatter" && e.message.contains(needle))
                    .count(),
                1,
                "{report:?}"
            );
        }
    }
}

#[trace("FR-037-AC-8", "FR-045-AC-7")]
#[test]
fn supplied_invalid_verbs_never_become_references() {
    for (suffix, expected) in [
        ("", Some("references")),
        (", type: depends_on", Some("depends_on")),
        (", type: null", None),
        (", type: 3", None),
        (", type: ''", None),
    ] {
        let raw = format!(
            "---\nid: N\ntype: note\nrelationships: [{{target: ix://a/b/T{suffix}}}]\n---\n"
        );
        let loaded =
            LoadedDocument::from_parsed("note.md".into(), "N".into(), None, parse_document(&raw));
        assert_eq!(
            harvest_edges(&loaded),
            expected
                .map(|verb| ("T".to_string(), verb.to_string()))
                .into_iter()
                .collect::<Vec<_>>()
        );
        let registry = note_registry("");
        let result =
            validate_document_in_registry(&registry, registry.archetype("note").unwrap(), &raw);
        assert_eq!(result.is_valid, expected.is_some(), "{result:?}");
        let result = filament(&raw, json!([]));
        assert_eq!(
            result.errors.is_empty(),
            suffix == ", type: depends_on",
            "{result:?}"
        );
        assert_eq!(
            result.edges.len(),
            usize::from(suffix == ", type: depends_on")
        );
    }
}

fn filament(raw: &str, snapshots: Value) -> quire_rs::CoreExtractionResult {
    extract_filament_core(
        serde_json::from_value(json!({
            "projectId":"P","documentId":"N","relPath":"N.md","repoName":"b","org":"a",
            "markdown":raw,"objectTypes":snapshots
        }))
        .unwrap(),
    )
}

#[trace("FR-045-AC-7", "FR-069-AC-49", "FR-069-AC-51")]
#[test]
fn filament_validates_the_intact_record_before_tier_projection() {
    let bad = filament("---\nuuid: bad\n---\n", json!([]));
    assert!(bad.errors.iter().any(|e| e.contains("uuid")));
    let pin: Value = serde_yaml::from_str(PIN).unwrap();
    let snapshot = json!([{"name":"Asset","core_record":pin["core_record"]}]);
    let valid = "---\nobject: Asset\nclassification: staff\n---\n";
    assert!(filament(valid, snapshot.clone()).errors.is_empty());
    assert!(
        filament(&valid.replace("staff", "public"), snapshot.clone())
            .errors
            .iter()
            .any(|e| e.contains("classification"))
    );
    assert!(filament(
        &valid.replace("classification", "audience"),
        snapshot.clone()
    )
    .errors
    .iter()
    .any(|e| e.contains("rename")));
    let conflict = filament(
        "---\nobject: Asset\nclassification: staff\ndata:\n  classification: public\n---\n",
        snapshot,
    );
    assert!(
        conflict
            .errors
            .iter()
            .any(|e| e.contains("line 3") && e.contains("line 5")),
        "{conflict:?}"
    );
}

#[trace("FR-069-AC-48", "FR-069-AC-49")]
#[test]
fn unpinned_modules_keep_local_audience_and_classification() {
    let registry = Registry::from_inline_parts(
        b"name: legacy\nartifact_types:\n- name: Doc\n  frontmatter_schema_ref: doc.json",
        &BTreeMap::from([(
            "doc.json".to_string(),
            json!({"type":"object","properties":{
                "audience":{"const":"customers"},"classification":{"const":"restricted"}
            }})
            .to_string(),
        )]),
    )
    .unwrap();
    let arch = registry.archetype("Doc").unwrap();
    let raw = "---\ntype: Doc\naudience: customers\nclassification: restricted\n---\n";
    assert!(validate_document(arch, raw).is_valid);
    assert!(!validate_document(arch, &raw.replace("restricted", "staff")).is_valid);
    assert!(!validate_document(arch, &raw.replace("customers", "staff")).is_valid);
}

#[trace("FR-069-AC-50", "FR-045-AC-7")]
#[test]
fn filament_declaration_checks_metadata_without_changing_output() {
    let snapshot = json!([{
        "name":"Thing",
        "data_schema":{"type":"object","additionalProperties":false,"properties":{"id":{"const":"N"}},"required":["id"]},
        "semantic":{"contractVersion":"1.0.0","package":"a/b","exports":["Thing"]}
    }]);
    let raw = "---\nid: N\nobject: Thing\nstatus: draft\n---\n";
    let good = filament(raw, snapshot.clone());
    assert!(
        !good.diagnostics.iter().any(|d| d.severity == "error"),
        "{good:?}"
    );
    let data: Value = serde_json::from_str(&good.nodes[0].data_json).unwrap();
    assert_eq!(data["semantic"]["record"], json!({"status":"draft"}));
    let bad = filament(&raw.replace("id: N", "id: X"), snapshot);
    assert!(
        bad.diagnostics
            .iter()
            .any(|d| d.code == "semantic.record-invalid" && d.message.contains("id")),
        "{bad:?}"
    );
}

#[trace("FR-037-AC-8", "FR-069-AC-50")]
#[test]
fn local_rules_can_require_edge_types_and_a_stricter_target() {
    let schema = json!({
        "type":"object", "additionalProperties":false,
        "properties":{"relationships":{"type":"array","items":{
            "required":["type"],"properties":{"target":{"pattern":"^N-"}}
        }}}
    });
    let registry = Registry::from_inline_parts(
        b"name: local\nartifact_types:\n- name: Doc\n  frontmatter_schema_ref: doc.json",
        &BTreeMap::from([("doc.json".into(), schema.to_string())]),
    )
    .unwrap();
    let arch = registry.archetype("Doc").unwrap();
    let text = "---\nid: N-1\nrelationships: [{target: N-2, type: cites}]\n---\n";
    assert!(validate_document(arch, text).is_valid);
    for invalid in [
        text.replace(", type: cites", ""),
        text.replace("N-2", "bad"),
    ] {
        assert!(!validate_document(arch, &invalid).is_valid);
    }
}

#[trace("FR-037-AC-9", "FR-069-AC-50")]
#[test]
fn artifact_json_with_only_a_closed_data_schema_reserves_the_core_keys() {
    let registry = Registry::from_inline_parts(
        b"name: local\nartifact_types:\n- name: Doc\n  data_schema: {type: object, additionalProperties: false}\n",
        &BTreeMap::new(),
    ).unwrap();
    let arch = registry.archetype("Doc").unwrap();
    let data = json!({"classification":"staff"});
    assert!(validate(arch, &data).is_ok());
    assert!(validate_block(arch, &data).is_err());
    assert!(validate(arch, &json!({"classification":12})).is_err());
    assert!(validate(arch, &json!({"typo":"staff"})).is_err());
}

fn document_registry(schema: &Value) -> Registry {
    let registry = Registry::from_inline_parts(
        b"name: local\nartifact_types:\n- name: Doc\n  frontmatter_schema_ref: doc.json\n",
        &BTreeMap::from([("doc.json".into(), schema.to_string())]),
    )
    .unwrap();
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

#[trace("FR-037-AC-9", "FR-069-AC-50")]
#[test]
fn schema_valued_closure_still_constrains_metadata() {
    for keyword in ["additionalProperties", "unevaluatedProperties"] {
        let schema = json!({
            "$schema":"https://json-schema.org/draft/2020-12/schema",
            "type":"object", (keyword): {"enum":["draft"]}
        });
        let registry = document_registry(&schema);
        let arch = registry.archetype("Doc").unwrap();
        assert!(validate(arch, &json!({"status":"draft"})).is_ok());
        assert!(
            validate(arch, &json!({"status":"closed"})).is_err(),
            "{keyword}"
        );
        assert!(!validate_document(arch, "---\nstatus: closed\n---\n").is_valid);
    }
}

#[trace("FR-037-AC-9", "FR-069-AC-50")]
#[test]
fn root_reference_admits_metadata_only_at_the_root_instance() {
    for (seal, reference) in [
        (json!(false), "#/$defs/Record"),
        (
            json!({"not":{}}),
            "https://example.test/Doc.json#/$defs/Alias",
        ),
    ] {
        let schema = json!({
            "$schema":"https://json-schema.org/draft/2020-12/schema",
            "$id":"https://example.test/Doc.json",
            "$ref":reference,
            "$defs":{"Alias":{"$ref":"#/$defs/Record"},"Record":{
                "type":"object",
                "additionalProperties":seal,
                "properties":{"child":{"$ref":"#/$defs/Record"},"status":{"const":"draft"}}
            }}
        });
        let registry = document_registry(&schema);
        let arch = registry.archetype("Doc").unwrap();
        let good = json!({"id":"N","child":{"status":"draft"}});
        validate(arch, &good).unwrap();
        assert!(validate_document(arch, "---\nid: N\n---\n").is_valid);
        assert!(validate_block(arch, &good).is_err());
        assert_eq!(registry.schema_for("Doc").unwrap(), &schema);
        for invalid in [
            json!({"id":"N","child":{"id":"N"}}),
            json!({"status":"closed"}),
            json!({"extra":7}),
        ] {
            assert!(validate(arch, &invalid).is_err(), "{invalid}");
        }
    }
}

#[trace("FR-045-AC-7", "FR-069-AC-50")]
#[test]
fn tier_one_metadata_cannot_authorize_explicit_payload_keys() {
    let snapshot = json!([{"name":"Thing","data_schema":{
        "type":"object","additionalProperties":false,
        "properties":{"classification":{"const":"restricted"}}
    }}]);
    let root = "---\nobject: Thing\nupdated: '2024-02-29'\n";
    let valid = filament(
        &format!("{root}data: {{classification: restricted}}\n---\n"),
        snapshot.clone(),
    );
    assert!(valid.errors.is_empty(), "{valid:?}");
    for (prefix, payload) in [
        ("---\nobject: Thing\n", "updated: 7"),
        (root, "updated: 7"),
        (root, "updated: '2024-02-29'"),
        (root, "status: draft"),
        (root, "classification: public"),
    ] {
        let invalid = filament(
            &format!("{prefix}data: {{{payload}}}\n---\n"),
            snapshot.clone(),
        );
        assert!(
            invalid
                .errors
                .iter()
                .any(|err| err.contains("schema validation failed")),
            "{payload}: {invalid:?}"
        );
    }
}
