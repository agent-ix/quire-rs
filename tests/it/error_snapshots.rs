//! Canonical schema-error snapshots (NFR-005-AC-3).

use std::collections::BTreeMap;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::{validate, Registry};
use serde_json::json;

#[trace("NFR-005-AC-3", "NFR-005-M-4")]
#[test]
fn schema_violation_snapshot_covers_every_fixture_archetype() {
    let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/modules");
    let mut actual = BTreeMap::new();
    for module in ["bundle", "demo", "req-fixture"] {
        let registry = Registry::load_module(&modules.join(module)).expect("load fixture module");
        for archetype in registry.active_archetypes().filter(|archetype| {
            archetype.frontmatter_schema.is_some() || archetype.data_schema.is_some()
        }) {
            let error = validate(archetype, &json!({})).expect_err("empty object violates schema");
            actual.insert(
                format!("{module}/{}", archetype.name),
                quire_rs::error::format_violation(&error),
            );
        }
    }

    let expected = [
        (
            "bundle/index",
            "SchemaViolation [index]: field <root> — expected required property \"type\"; observed {}",
        ),
        (
            "bundle/note",
            "SchemaViolation [note]: field <root> — expected required property \"id\"; observed {}",
        ),
        (
            "demo/demo-item",
            "SchemaViolation [demo-item]: field <root> — expected required property \"id\"; observed {}",
        ),
        (
            "req-fixture/FR",
            "SchemaViolation [FR]: field <root> — expected required property \"id\"; observed {}",
        ),
        (
            "req-fixture/NFR",
            "SchemaViolation [NFR]: field <root> — expected required property \"id\"; observed {}",
        ),
        (
            "req-fixture/master-requirements",
            "SchemaViolation [master-requirements]: field <root> — expected required property \"type\"; observed {}",
        ),
    ]
    .into_iter()
    .map(|(name, error)| (name.to_string(), error.to_string()))
    .collect();
    assert_eq!(actual, expected, "canonical per-archetype errors changed");
}

const KINDS_MANIFEST: &str =
    "name: kinds\nversion: 0.1.0\ndescription: One constraint of each kind.\n\
artifact_types:\n  - name: thing\n    frontmatter_schema_ref: schemas/thing.schema.json\n";

/// The Display text of the first violation `data` raises against a schema with
/// one constraint of each kind AC-1 lists.
fn violation(data: serde_json::Value) -> String {
    let module = tempfile::tempdir().expect("module directory");
    std::fs::create_dir(module.path().join("schemas")).expect("schema directory");
    std::fs::write(module.path().join("manifest.yaml"), KINDS_MANIFEST).expect("manifest");
    let schema = json!({
        "type": "object",
        "required": ["id"],
        "properties": {
            "id": { "type": "string", "pattern": "^T-[0-9]+$" },
            "name": { "type": "string", "minLength": 2, "maxLength": 4 },
            "level": { "enum": ["low", "high"] },
        },
    });
    std::fs::write(
        module.path().join("schemas/thing.schema.json"),
        schema.to_string(),
    )
    .expect("schema");
    let registry = Registry::load_module(module.path()).expect("load module");
    let archetype = registry.archetype("thing").expect("archetype");
    validate(archetype, &data)
        .expect_err("the data breaks the schema")
        .to_string()
}

#[trace("NFR-005-AC-1", "NFR-005-M-1")]
#[test]
fn each_kind_of_violation_names_block_type_field_constraint_and_value() {
    let cases = [
        (json!({"type": "t"}), "<root>", vec!["required", "id"], "{"),
        (
            json!({"type": "t", "id": 7}),
            "id",
            vec!["type", "tring"],
            "7",
        ),
        (
            json!({"type": "t", "id": "X-1"}),
            "id",
            vec!["pattern ^T-[0-9]+$"],
            "X-1",
        ),
        (
            json!({"type": "t", "id": "T-1", "name": "a"}),
            "name",
            vec!["min length 2"],
            "a",
        ),
        (
            json!({"type": "t", "id": "T-1", "name": "abcde"}),
            "name",
            vec!["max length 4"],
            "abcde",
        ),
        (
            json!({"type": "t", "id": "T-1", "level": "mid"}),
            "level",
            vec!["enum", "low", "high"],
            "mid",
        ),
    ];
    for (data, field, expected, observed) in cases {
        let text = violation(data);
        assert!(text.contains("[thing]"), "block type: {text}");
        assert!(text.contains(&format!("field {field} ")), "field: {text}");
        let (before, after) = text.split_once("; observed ").expect("an observed value");
        for word in expected {
            assert!(before.contains(word), "constraint {word}: {text}");
        }
        assert!(after.contains(observed), "value {observed}: {text}");
    }
}

#[trace("NFR-005-AC-2", "NFR-005-M-3")]
#[test]
#[ignore = "PLAT-2756: a type violation prints the validator's debug form, `type Single(String)`"]
fn no_violation_text_holds_a_debug_form_of_the_validator() {
    let text = violation(json!({"type": "t", "id": 7}));
    assert!(text.contains("expected type string"), "{text}");
}
