//! Plan-003 Task-015: embedded-schema completeness (FR-069-AC-8, FR-031-AC-8).

use ix_trace_rs::trace;
use serde_json::{json, Value};
use std::path::Path;

use quire_rs::{apply_patch, QuireError, Registry};

#[trace("FR-003-AC-3")]
#[test]
fn surfaced_schema_accepts_valid_tool_arguments_and_reports_retry_path() {
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/modules/demo");
    let registry = Registry::load_module(&module).expect("load the tool schema fixture");
    let schema = registry
        .schema_for("demo-item")
        .expect("schema is surfaced");
    let tool_arguments = json!({"id": "DEMO-2", "title": "Created by the agent"});
    let tool_schema = jsonschema::options()
        .build(schema)
        .expect("the surfaced schema is a valid tool argument schema");

    assert!(
        tool_schema.is_valid(&tool_arguments),
        "the tool-call argument must satisfy the exact schema surfaced by the registry"
    );
    let archetype = registry.archetype("demo-item").expect("loaded archetype");
    let applied = apply_patch(archetype, &json!({}), &tool_arguments)
        .expect("a schema-valid tool argument applies successfully");
    assert_eq!(applied, tool_arguments);

    let invalid = json!({"id": "DEMO-3", "title": ""});
    assert!(!tool_schema.is_valid(&invalid));
    let error =
        apply_patch(archetype, &json!({}), &invalid).expect_err("invalid arguments refused");
    assert!(
        matches!(error, QuireError::SchemaViolation { ref field_path, .. } if field_path == "title"),
        "the retryable violation must identify the field: {error}"
    );
}

#[trace("FR-069-AC-8")]
// The embedded semantic-core bundle is complete and made of valid schemas.
#[test]
fn embedded_semantic_core_bundle_is_complete() {
    let bundle = quire_rs::semantic::embedded::semantic_core_bundle();
    assert!(!bundle.is_empty(), "embedded semantic-core bundle is empty");
    for (name, text) in bundle {
        let schema: Value = serde_json::from_str(text)
            .unwrap_or_else(|e| panic!("semantic-core/{name}: not JSON: {e}"));
        assert_eq!(
            schema["$schema"],
            Value::String("https://json-schema.org/draft/2020-12/schema".to_string()),
            "semantic-core/{name}: not a draft 2020-12 JSON Schema"
        );
    }
}

#[trace("FR-069-AC-8")]
#[test]
fn embedded_semantic_core_versions_are_closed_and_legacy_bytes_remain_available() {
    use quire_rs::semantic::embedded;

    assert_eq!(embedded::embedded_semantic_core_version(), "0.4.6");
    assert!(std::ptr::eq(
        agent_ix_semantic_schema::SEMANTIC_CORE_SCHEMAS,
        agent_ix_semantic_schema::SEMANTIC_CORE_SCHEMAS_0_4_5
    ));

    let field_045 = embedded::semantic_core_schema_by_uri(
        "https://schemas.agent-ix.org/semantic-core/0.4.5/FieldDecl.json",
    )
    .expect("the exact legacy field schema remains embedded");
    let field_046 = embedded::semantic_core_schema_by_uri(
        "https://schemas.agent-ix.org/semantic-core/0.4.6/FieldDecl.json",
    )
    .expect("the selected field schema resolves by its exact versioned URI");
    let legacy: Value = serde_json::from_str(field_045).unwrap();
    let candidate: Value = serde_json::from_str(field_046).unwrap();
    assert_eq!(
        legacy["$id"],
        "https://schemas.agent-ix.org/semantic-core/0.4.5/FieldDecl.json"
    );
    assert_eq!(
        candidate["$id"],
        "https://schemas.agent-ix.org/semantic-core/0.4.6/FieldDecl.json"
    );
    assert_ne!(field_045, field_046, "versioned schema bytes must be isolated");

    assert!(embedded::semantic_core_schema_by_uri(
        "https://schemas.agent-ix.org/semantic-core/0.4.7/FieldDecl.json"
    )
    .is_none());
    assert!(embedded::semantic_core_schema_by_uri(
        "https://schemas.agent-ix.org/semantic-core/0.4.5/NotEnumValuesConstraint.json"
    )
    .is_none());
    assert!(embedded::semantic_core_schema_by_uri(
        "https://schemas.agent-ix.org/semantic-core/0.4.6/NotEnumValuesConstraint.json"
    )
    .is_some());

    for version in ["0.4.5", "0.4.6"] {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": format!("https://schemas.agent-ix.org/quire-rs/Test{version}.json"),
            "$ref": format!(
                "https://schemas.agent-ix.org/semantic-core/{version}/FieldDecl.json"
            )
        });
        let validator = quire_rs::semantic::compile_module_schema(
            &schema,
            &|_| None,
            "https://schemas.agent-ix.org/quire-rs/",
        )
        .unwrap_or_else(|error| panic!("version {version} did not resolve: {error:?}"));
        assert!(validator.is_valid(&json!({
            "name": "id",
            "type": {"target": {"kind": "KernelScalar", "value": "Integer"}},
            "constraints": []
        })), "version {version} refused a valid field declaration");
    }

    let unknown_version = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/quire-rs/UnknownVersion.json",
        "$ref": "https://schemas.agent-ix.org/semantic-core/0.4.7/FieldDecl.json"
    });
    let error = match quire_rs::semantic::compile_module_schema(
        &unknown_version,
        &|_| None,
        "https://schemas.agent-ix.org/quire-rs/",
    ) {
        Err(error) => error,
        Ok(_) => panic!("an unknown semantic-core version aliased a shipped version"),
    };
    assert_eq!(error.code, "semantic.schema-ref-unshipped");

    let unknown_document = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/quire-rs/UnknownDocument.json",
        "$ref": "https://schemas.agent-ix.org/semantic-core/0.4.5/NotEnumValuesConstraint.json"
    });
    let error = match quire_rs::semantic::compile_module_schema(
        &unknown_document,
        &|_| None,
        "https://schemas.agent-ix.org/quire-rs/",
    ) {
        Err(error) => error,
        Ok(_) => panic!("an unshipped document aliased a same-named 0.4.6 document"),
    };
    assert_eq!(error.code, "semantic.schema-ref-unshipped");
}

#[trace("FR-031-AC-8")]
// quire-rs's own loader never validates `object_types[].construct` against
// the embedded schema — only `properties.semantic` is compiled out of it
// (`contract::block_validator`) — so TC-1876's loader test cannot, on its
// own, prove the *schema* admits `immutable`. A manifest-validating consumer
// (e.g. the Python `validate_manifest` binding, called with this embedded
// schema's bytes) is what actually checks a `construct` value against
// `$defs/ConstructDeclaration`. Compile that $def directly out of the
// embedded `MODULE_MANIFEST_SCHEMA` bytes (fetched at build time from the
// published `@agent-ix/semantic-schema` package, CR-184) and assert it
// admits `immutable: true` and still refuses an unknown key, so a
// regression to the pre-#455 schema shape fails here even though nothing in
// quire-rs's own load path would notice.
#[test]
fn tc1877_construct_declaration_schema_admits_immutable() {
    let schema: Value = serde_json::from_str(quire_rs::semantic::embedded::MODULE_MANIFEST_SCHEMA)
        .expect("embedded module-manifest schema is JSON");
    let construct_decl = schema["$defs"]["ConstructDeclaration"].clone();
    assert!(
        construct_decl.is_object(),
        "embedded schema has no $defs/ConstructDeclaration"
    );
    let validator = jsonschema::options()
        .build(&construct_decl)
        .expect("$defs/ConstructDeclaration compiles standalone (no external $ref)");

    let mut construct = json!({
        "identity": "identified",
        "shape": "record",
        "members": { "fields": "required" },
        "meaning": "quire.meaning.event",
        "immutable": true
    });
    assert!(
        validator.is_valid(&construct),
        "a construct declaring immutable: true must validate against the \
         published $defs/ConstructDeclaration (filament-core-service \
         FR-035-AC-17, #455)"
    );

    // additionalProperties: false still holds — an unknown key is refused.
    construct["bogus"] = Value::Bool(true);
    assert!(
        !validator.is_valid(&construct),
        "$defs/ConstructDeclaration no longer refuses an unrecognized key"
    );
}

fn adjacent_fixture() -> Value {
    serde_json::from_str(include_str!(
        "../fixtures/semantic/ir994-adjacent-emission.json"
    ))
    .unwrap()
}

#[trace("FR-070-AC-1", "FR-070-AC-4", "FR-070-AC-6")]
#[test]
fn ir994_public_extraction_emits_every_adjacent_constraint_form() {
    use quire_rs::semantic::{extract_fields, AvailabilityState, BundleIndex, SemanticContext};
    let registry = quire_rs::Registry::load_module(&quire_fixtures::module_ok_dir()).unwrap();
    let module = registry
        .semantic_module("spec-objects-fixture")
        .unwrap()
        .clone();
    let bundle = serde_json::from_str::<BundleIndex>(
        r#"{"package":"agent-ix/fixture","objects":[],"enumerations":[],"imports":{}}"#,
    )
    .unwrap();
    let context = SemanticContext::new(module, "ir994.md", bundle);
    let fixture = adjacent_fixture();
    assert!(fixture["issue_ref"].as_str().unwrap().contains('#'));
    for case in fixture["cases"].as_array().unwrap() {
        let markdown = format!(
            "---\nid: FR-100\nobject: entity\ntype: FR\n---\n# Test\n\n## Properties\n\n```sysml\nattribute value : {}[1] {{ {} }}\n```\n",
            case["type"].as_str().unwrap(), case["source"].as_str().unwrap()
        );
        let outcome = extract_fields(&markdown, &context);
        assert_eq!(
            outcome.availability.state,
            AvailabilityState::Available,
            "{}: {:?}",
            case["name"],
            outcome.diagnostics
        );
        assert!(
            outcome.diagnostics.is_empty(),
            "{}: {:?}",
            case["name"],
            outcome.diagnostics
        );
        let fields = serde_json::to_value(outcome.fields.unwrap()).unwrap();
        assert_eq!(
            fields[0]["type"]["target"],
            json!({"kind":"KernelScalar","value":case["type"]}),
            "{}",
            case["name"]
        );
        assert_eq!(
            fields[0]["constraints"],
            json!([case["expected"]]),
            "{}",
            case["name"]
        );
    }
}

#[trace("FR-070-AC-10", "FR-072-AC-8")]
#[test]
fn ir994_adjacent_declarations_round_trip_and_old_wire_is_refused() {
    use quire_rs::semantic::{compile_module_schema, embedded, FieldDecl};
    let version = embedded::embedded_semantic_core_version();
    let gate = compile_module_schema(
        &json!({
            "$schema":"https://json-schema.org/draft/2020-12/schema",
            "$id":"https://schemas.agent-ix.org/quire-rs/IR994Gate.json",
            "$ref":format!("https://schemas.agent-ix.org/semantic-core/{version}/FieldDecl.json")
        }),
        &|_| None,
        "https://schemas.agent-ix.org/quire-rs/",
    )
    .unwrap();
    let fixture = adjacent_fixture();
    let mut constraints: Vec<Value> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| case["expected"].clone())
        .collect();
    constraints.push(json!({"kind":"EnumValuesConstraint","value":{
        "keyword":"enumValues","values":fixture["additional_decoded_enum_values"]}}));
    for target in [
        json!({"kind":"KernelScalar","value":"Integer"}),
        json!({"kind":"SemanticId","value":"ix://agent-ix/fixture/type/Order"}),
    ] {
        for constraint in &constraints {
            let value = json!({"name":"id","type":{"target":target},"constraints":[constraint]});
            assert!(
                gate.is_valid(&value),
                "owner schema refuses canonical control: {value:#}"
            );
            let decoded: FieldDecl =
                serde_json::from_value(value.clone()).expect("current adjacent declaration");
            assert_eq!(serde_json::to_value(decoded).unwrap(), value);
            let mut old_constraint = value.clone();
            old_constraint["constraints"] = json!([constraint["value"]]);
            assert!(!gate.is_valid(&old_constraint));
            assert!(serde_json::from_value::<FieldDecl>(old_constraint).is_err());
            match constraint["kind"].as_str().unwrap() {
                "MinConstraint"
                | "MaxConstraint"
                | "ExclusiveMinConstraint"
                | "ExclusiveMaxConstraint" => {
                    let mut raw_numeric = value.clone();
                    raw_numeric["constraints"][0]["value"]["value"] =
                        constraint["value"]["value"]["value"].clone();
                    assert!(!gate.is_valid(&raw_numeric));
                    assert!(serde_json::from_value::<FieldDecl>(raw_numeric).is_err());
                }
                "EnumValuesConstraint" => {
                    let mut raw_values = value.clone();
                    raw_values["constraints"][0]["value"]["values"] = Value::Array(
                        constraint["value"]["values"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|item| item["value"].clone())
                            .collect(),
                    );
                    assert!(!gate.is_valid(&raw_values));
                    assert!(serde_json::from_value::<FieldDecl>(raw_values).is_err());
                }
                _ => {}
            }
        }
    }
    let old = json!({"name":"id","type":{"target":"Integer"}});
    assert!(!gate.is_valid(&old));
    assert!(serde_json::from_value::<FieldDecl>(old).is_err());
}

#[trace("FR-069-AC-8")]
#[test]
fn ir994_every_constraint_kind_refuses_every_other_inner_keyword() {
    use quire_rs::semantic::{compile_module_schema, embedded, Constraint};
    use std::collections::{BTreeMap, BTreeSet};
    let version = embedded::embedded_semantic_core_version();
    let schema = compile_module_schema(&json!({
        "$schema":"https://json-schema.org/draft/2020-12/schema",
        "$id":"https://schemas.agent-ix.org/quire-rs/ConstraintMismatchGate.json",
        "$ref":format!("https://schemas.agent-ix.org/semantic-core/{version}/ConstraintDecl.json")
    }), &|_| None, "https://schemas.agent-ix.org/quire-rs/").unwrap();
    let fixture = adjacent_fixture();
    let mut variants: BTreeMap<String, Value> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            (
                case["expected"]["kind"].as_str().unwrap().to_owned(),
                case["expected"].clone(),
            )
        })
        .collect();
    variants.insert(
        "NotEnumValuesConstraint".to_owned(),
        json!({
            "kind": "NotEnumValuesConstraint",
            "value": {
                "keyword": "notEnumValues",
                "values": [{"kind": "string", "value": "retired"}]
            }
        }),
    );
    let owner: Value = serde_json::from_str(
        embedded::semantic_core_bundle()
            .iter()
            .find(|(name, _)| *name == "ConstraintDecl.json")
            .unwrap()
            .1,
    )
    .unwrap();
    let owner_kinds: BTreeSet<_> = owner["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|branch| {
            branch["properties"]["kind"]["const"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        variants.keys().cloned().collect::<BTreeSet<_>>(),
        owner_kinds,
        "mismatch controls must cover every published constraint kind"
    );
    for (kind, original) in &variants {
        assert!(schema.is_valid(original));
        assert!(serde_json::from_value::<Constraint>(original.clone()).is_ok());
        for (other, other_value) in &variants {
            if kind != other {
                let mut mismatched = original.clone();
                mismatched["value"]["keyword"] = other_value["value"]["keyword"].clone();
                assert!(!schema.is_valid(&mismatched), "owner schema {kind}/{other}");
                assert!(
                    serde_json::from_value::<Constraint>(mismatched).is_err(),
                    "serde must refuse outer {kind} with the inner keyword of {other}"
                );
            }
        }
    }
}
