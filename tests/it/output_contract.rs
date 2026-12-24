//! FR-055 — the published JSON output contract (TC-854..TC-860).
//!
//! The schemas are hand-authored artifacts under `schemas/output/`. These tests
//! are what make them a contract rather than documentation: a payload change
//! that the schema does not describe fails here.

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use jsonschema::Validator;
use quire_rs::coverage::{compute, CoverageReport};
use quire_rs::symbols::{extract_tree_excluding, trace as symbol_trace};
use quire_rs::{Registry, Spec};
use serde_json::{json, Value};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn schema_value(name: &str) -> Value {
    let path = repo().join("schemas").join("output").join(name);
    serde_json::from_str(&fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("reading published schema {}: {e}", path.display());
    }))
    .expect("schema is valid JSON")
}

fn compile(name: &str) -> Validator {
    let value = schema_value(name);
    jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .build(&value)
        .unwrap_or_else(|e| panic!("compiling {name}: {e}"))
}

fn errors(schema: &Validator, instance: &Value) -> Vec<String> {
    schema
        .iter_errors(instance)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect()
}

/// Keys that would let a payload assert its own contract revision
/// (FR-055-CON-2). Banned in the payload AND in the schemas that declare it.
const BANNED_CONTRACT_REVISION_KEYS: [&str; 5] = [
    "version",
    "$schema",
    "schema_version",
    "schema_ref",
    "schemaRef",
];

/// Every property name a schema declares, at every depth.
///
/// Walks only `properties` maps — the names a payload may carry — and not
/// arbitrary object keys, so the schema's own `$schema` keyword at the root
/// (which is required, and is a statement about the schema rather than about
/// any payload) is correctly not collected.
fn collect_declared_properties(node: &Value, out: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            if let Some(Value::Object(properties)) = map.get("properties") {
                out.extend(properties.keys().cloned());
            }
            for (key, child) in map {
                // `properties` is descended into as well: a property whose own
                // value declares `properties` is a nested object, and its
                // member names are equally payload keys.
                let _ = key;
                collect_declared_properties(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_declared_properties(item, out);
            }
        }
        _ => {}
    }
}

/// The coverage report the engine computes over the coverage fixture corpus,
/// with the code walk excluding the document root.
fn baseline() -> Value {
    let fixture = repo().join("tests/fixtures/coverage_baseline");
    let scope = fixture.join("scope");
    let registry = Registry::load_module(&fixture.join("module")).expect("load fixture module");
    let spec = Spec::from_path(&scope.join("spec"));
    let extraction = extract_tree_excluding(&scope, &[Path::new("spec")]);
    let model = registry.traceability().cloned().unwrap_or_default();
    let graph = symbol_trace::bind(&extraction, &model);
    let report = compute(&spec, &registry, &graph, &scope).expect("model declared");
    serde_json::from_str(&report.to_json()).expect("report is valid JSON")
}

#[trace("FR-055-AC-1")]
// the artifacts are themselves valid, and self-identify.
#[test]
fn tc854_published_schemas_are_valid_and_versioned() {
    for name in [
        "coverage-v1.schema.json",
        "properties-v1.schema.json",
        "clause-binding-v1.schema.json",
        "clause-diff-v1.schema.json",
    ] {
        let value = schema_value(name);
        // Compiling under the 2020-12 draft is the meta-validation: a schema
        // with a malformed keyword fails here rather than silently accepting
        // every payload.
        let _ = compile(name);
        let id = value["$id"].as_str().unwrap_or_default();
        assert!(
            id.ends_with(name),
            "{name} must self-identify by its versioned filename, got `{id}`",
        );
        assert_eq!(
            value["$schema"].as_str(),
            Some("https://json-schema.org/draft/2020-12/schema"),
            "{name} must declare the 2020-12 draft",
        );
    }
}

#[trace("FR-055-AC-2")]
// the report computed over the coverage fixture corpus
// conforms to the published schema.
#[test]
fn tc855_coverage_baseline_conforms() {
    let schema = compile("coverage-v1.schema.json");
    let errs = errors(&schema, &baseline());
    assert!(
        errs.is_empty(),
        "the fixture corpus report violates the published contract:\n{errs:#?}"
    );
}

#[trace("FR-051-AC-65")]
#[test]
fn c_family_languages_are_admitted_by_published_output_schemas() {
    let assurance = schema_value("assurance-v1.schema.json");
    let assurance_languages = assurance["$defs"]["symbol"]["properties"]["language"]["enum"]
        .as_array()
        .expect("assurance symbol language enum");
    for language in ["c", "cpp", "csharp", "java", "go"] {
        assert!(
            assurance_languages.iter().any(|value| value == language),
            "assurance schema rejects the {language} language"
        );
    }

    assert!(
        assurance_languages.iter().any(|value| value == "ada"),
        "assurance schema rejects the ada language"
    );

    let schema = compile("coverage-v1.schema.json");
    for language in ["c", "cpp", "ada", "csharp", "java", "go"] {
        let mut payload = baseline();
        let census = payload["binding_census"]
            .as_array_mut()
            .expect("baseline binding census")
            .first_mut()
            .expect("baseline has a census row");
        census["language"] = json!(language);
        if let Some(unmatched) = payload["unmatched_tags"].as_array_mut() {
            if let Some(first) = unmatched.first_mut() {
                first["language"] = json!(language);
            }
        }
        let errs = errors(&schema, &payload);
        assert!(
            errs.is_empty(),
            "coverage schema rejects {language}: {errs:#?}"
        );
    }
}

#[trace("FR-055-AC-3")]
#[test]
fn tc1082_guidance_is_complete_exclusive_and_additive() {
    let schema = compile("coverage-v1.schema.json");

    // The baseline's `diagnostics` order is a property of the reconciliation
    // (CR-187 inserted `range-in-trace-tag`, a `remedy`-only guidance shape,
    // ahead of the pre-existing `catch-all-universal` entry), so this test
    // finds a `next_diagnostic_step`-carrying entry by its shape rather than
    // assuming index 0 — the intent is "some diagnostic guidance is
    // next-diagnostic-step-shaped", not "the first one is".
    let with_step = |payload: &Value| -> usize {
        payload["diagnostics"]
            .as_array()
            .expect("diagnostics array")
            .iter()
            .position(|d| d.get("next_diagnostic_step").is_some())
            .expect("baseline carries a next_diagnostic_step-shaped diagnostic")
    };

    let base = baseline();
    let idx = with_step(&base);

    let mut both = base.clone();
    both["diagnostics"][idx]["remedy"] = json!("change the criterion");
    assert!(
        !errors(&schema, &both).is_empty(),
        "a producer must not prescribe a remedy and a diagnostic step together",
    );

    let mut partial = base.clone();
    partial["diagnostics"][idx]
        .as_object_mut()
        .expect("diagnostic object")
        .remove("next_diagnostic_step");
    assert!(
        !errors(&schema, &partial).is_empty(),
        "a structured guidance group without an action must be rejected",
    );

    let mut legacy = base;
    let legacy_diagnostic = legacy["diagnostics"][idx]
        .as_object_mut()
        .expect("diagnostic object");
    for key in ["subject", "change_target", "remedy", "next_diagnostic_step"] {
        legacy_diagnostic.remove(key);
    }
    assert!(
        errors(&schema, &legacy).is_empty(),
        "a complete pre-guidance v1 payload must remain readable",
    );
}

#[trace("FR-055-AC-3", "FR-055-AC-10")]
// the optional keys are covered by a payload that
// actually carries them, not only by one that omits them — the way an optional
// field quietly stops being described.
#[test]
fn tc856_payload_carrying_every_optional_key_conforms() {
    let schema = compile("coverage-v1.schema.json");
    let full = json!({
        "unbacked_rows": [{
            "reference": "verification",
            "document": "FR-001.md",
            "row_id": "FR-001-AC-1",
            "target_ids": ["TC-001"],
            "line": 9,
            "strict_exempt": true,
            "waived": true
        }],
        "retired_rows": [{
            "reference": "traces-to",
            "document": "tests.md",
            "row_id": "TC-099",
            "target_ids": ["TC-099"],
            "line": 99,
            "column": "Status",
            "value": "⛔",
            "cells": {"ID": "TC-099", "Status": "⛔", "Purpose": "Withdrawn; identity retained."}
        }],
        "status_lies": [{
            "reference": "traces-to",
            "document": "tests.md",
            "row_id": "TC-001",
            "status": "✅",
            "target_ids": ["TC-001"],
            "line": 11
        }],
        "no_symbol_rows": [{
            "reference": "traces-to",
            "document": "tests.md",
            "row_id": "TC-002",
            "test_type": "Eval",
            "target_ids": ["TC-002"],
            "line": 12
        }],
        "undeclared_statuses": [{
            "reference": "traces-to",
            "document": "tests.md",
            "row_id": "TC-003",
            "status": "⚠️ scale evidence deferred",
            "line": 13
        }],
        "untracked_symbols": [{
            "path": "src/lib.rs",
            "symbol": "tests::covers_nothing",
            "trace_id": "TC-999",
            "line": 7
        }],
        "shared_trace_ids": [{
            "trace_id": "TC-004",
            "symbols": [
                {"path": "src/lib.rs", "symbol": "tests::covers_it"},
                {"path": "src/lib.rs", "symbol": "tests::also_covers_it"}
            ]
        }],
        "groups": [{"document": "tests.md", "target": "test-case", "backed": 1, "total": 2, "retired": 1}],
        "minted_targets": [{
            "id": "TC-001",
            "target": "test-case",
            "document": "tests.md",
            "line": 11,
            "backed": true
        }, {
            "id": "TC-002",
            "target": "test-case",
            "document": "tests.md",
            "line": 12,
            "backed": false
        }, {
            "id": "TC-099",
            "target": "test-case",
            "document": "tests.md",
            "line": 99,
            "backed": false,
            "retired": true
        }],
        "criteria": [{
            "document": "FR-001.md",
            "archetype": "FR",
            "criteria": 2,
            "property_shaped": 1,
            "by_property": {"universal": 1, "example": 1}
        }],
        "diagnostics": [{
            "declaration": "test-case",
            "reason": "archetype-matches-nothing",
            "message": "no document of archetype TestMatrix",
            "path": "tests.md",
            "value": "CI Gate",
            "subject": "declaration `test-case`",
            "change_target": "traceability.trace_targets",
            "remedy": "correct the declared archetype"
        }],
        "diagnostic_reason_registry": [
            "archetype-matches-nothing",
            "no-symbol-bound"
        ],
        "skipped_status_assessments": [{
            "reference": "traces-to",
            "document": "tests.md",
            "section": "Test Cases",
            "line": 15,
            "status_column": "Status",
            "configuration_path": "traceability.status.column",
            "columns": ["ID", "Traces To", "Coverage Status"]
        }],
        "vocabulary_coverage": [{
            "vocabulary": "quality-characteristics",
            "archetype": "NFR",
            "field": "quality_attribute",
            "check": "unowned-quality-characteristic",
            "value": "safety",
            "state": "excused",
            "documents": ["spec.md"]
        }],
        "parented_target_groups": [{
            "parent_target": "suite", "parent_id": "SUITE-001", "parent_document": "tests.md",
            "child_target": "test-case", "child_ids": ["TC-001"]
        }],
        // FR-090: additive, like the rest.
        "carried_vocabulary": {"tier": ["dim", "soft", "bright"]},
        "obligations": [{
            "source": "acceptance-criterion",
            "id": "FR-001-AC-1",
            "document": "FR-001.md",
            "statement": "The system shall do it.",
            "method": "Test",
            "parameters": {"threshold": "< 8ms"},
            "criticality": "P1"
        }],
        "evidence_results": [{
            "requested_target": "FR-001-AC-2", "cause": "absent", "detail": "requested act absent"
        }],
        "inventory_causes": [{
            "code": "limit-reached", "source": null, "document": null,
            "row": null, "line": null, "detail": "owner emitted-entry limit reached"
        }],
        "record_binders": [{
            "target": {"source": "acceptance-criterion", "document": "FR-001.md", "id": "FR-001-AC-1", "origin": "authored-row", "line": 9},
            "locator": {"record": "owner/record", "run": "owner/run", "entry": "owner/entry"},
            "method": "Test", "actor": "owner-attester", "provenance": ["owner/qualification"]
        }],
        // CR-187: coverage_matrix arrived additively too.
        "coverage_matrix": [{
            "document": "FR-001.md",
            "criticality": "high",
            "carried": {"tier": "soft"},
            "criteria": [{
                "id": "FR-001-AC-1",
                "statement": "The system shall do it.",
                "method": "Test",
                "binders": [{
                    "path": "src/lib.rs",
                    "line": 9,
                    "column": 5,
                    "qualified_name": "tests::covers_it",
                    "kind": "test_function",
                    "ignored": true
                }],
                "record_binders": [],
                "identity": {"source": "acceptance-criterion", "document": "FR-001.md", "id": "FR-001-AC-1", "origin": "authored-row"},
                "status": "tagged"
            }]
        }],
        "excluded_source_files": 3,
        "ignored_source_files": 2,
        // CR-104 review: five optional keys had drifted out of this payload —
        // `implements` (CR-080), `binding_census` (CR-093), `metrics` (CR-094),
        // `suspicions` (CR-100) and `engine` (CR-104) — so the test whose whole
        // purpose is "the optional keys are covered by a payload that CARRIES
        // them, not only by one that omits them" (AC-3) was guarding 8 of 13.
        // Each arrived additively, each landed green, and none was added here.
        "implements": [{
            "path": "src/lib.rs",
            "symbol": "resolve_scope",
            "trace_id": "FR-001",
            "form": "rust-implements-attribute"
        }],
        "binding_census": [{
            "language": "rust",
            "candidates": 2,
            "tagged": 1,
            "bound": 1,
            "forms": ["rust-trace-attribute"],
            "unbound_example": {
                "path": "src/lib.rs",
                "line": 41,
                "symbol": "tests::untagged"
            },
            "unmatched_example": {
                "path": "src/lib.rs",
                "line": 42,
                "symbol": "tests::misspelled_tag"
            }
        }],
        "unmatched_tags": [{
            "trace_id": "TC-404",
            "language": "rust",
            "path": "src/lib.rs",
            "line": 42,
            "symbol": "tests::misspelled_tag"
        }],
        "metrics": [
            {
                "name": "coverage.backed",
                "unit": "matrix row",
                "method": "m",
                "shape": "ratio",
                "state": "measured",
                "value": 1,
                "population": 2,
                "examined": 2,
                "matched": 1
            },
            // Both arms of the `oneOf`, so the discriminator is exercised
            // rather than only its measured branch.
            {
                "name": "coverage.implements",
                "unit": "production symbol",
                "method": "m",
                "shape": "count",
                "state": "not_computed",
                "because": "the module declares no implements forms"
            }
        ],
        "unread_documents": [{
            "path": "FR-002.md",
            "repo": "acme/turbine",
            "reason": "malformed-frontmatter",
            "message": "the frontmatter block has no closing line"
        }],
        "unread_sources": [{
            "path": "src/lib.rs",
            "reason": "unparseable",
            "message": "unparseable: src/lib.rs:3"
        }],
        "suspicions": [{
            "kind": "vacuous-under-guard",
            "path": "src/lib.rs",
            "symbol": "tests::guarded",
            "line": 12,
            "message": "every assertion sits behind a narrowing guard",
            "evidence": "1 of 44 samples reached an assertion",
            "subject": "test symbol `tests::guarded`",
            "change_target": "src/lib.rs:12",
            "next_diagnostic_step": "inspect inputs that bypass the guard"
        }],
        // Assembled by quire-cli, never by this crate — but declared here, so
        // the payload that exercises every optional key must carry it.
        "engine": {
            "cli": "0.30.2",
            "engine": "0.45.0",
            "capabilities": ["binding_census", "metrics_envelope"]
        },
        "totals": {"backed": 1, "total": 2, "retired": 1, "strict_exempt_unbacked": 1, "criteria": 2, "property_shaped": 1}
    });
    let errs = errors(&schema, &full);
    assert!(errs.is_empty(), "{errs:#?}");

    // Non-vacuous, and the guard against this test drifting again: every
    // optional root key the schema declares must appear above. Five had gone
    // missing before anybody counted, because nothing counted.
    let schema_doc = schema_value("coverage-v1.schema.json");
    let required: Vec<&str> = schema_doc["required"]
        .as_array()
        .expect("required")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let carried = full.as_object().expect("object");
    let missing: Vec<&String> = schema_doc["properties"]
        .as_object()
        .expect("properties")
        .keys()
        .filter(|k| !required.contains(&k.as_str()) && !carried.contains_key(*k))
        .collect();
    assert!(
        missing.is_empty(),
        "FR-055-AC-3: optional keys declared by the schema but absent from the \
         payload that exists to carry every optional key: {missing:?}",
    );

    // `engine` is the host's key, not part of the engine's own type.
    let mut own = full;
    own.as_object_mut().expect("object").remove("engine");
    let read: CoverageReport = serde_json::from_value(own.clone()).expect("reads");
    assert_eq!(serde_json::to_value(read).expect("writes"), own);
}

/// Payloads that `quire coverage` and `quire properties` printed for the
/// fixtures of this repository, by engine version.
#[trace("FR-055-AC-9")]
#[test]
fn payloads_of_released_engines_stay_readable() {
    let saved = repo().join("tests/fixtures/released_outputs");
    for engine in ["0.62.2", "0.64.1"] {
        for kind in ["coverage", "properties"] {
            let path = saved.join(format!("{kind}-engine-{engine}.json"));
            let text = std::fs::read_to_string(&path).expect("saved payload");
            let payload: Value = serde_json::from_str(&text).expect("JSON");
            let errs = errors(&compile(&format!("{kind}-v1.schema.json")), &payload);
            assert!(errs.is_empty(), "{kind} of engine {engine}: {errs:#?}");

            if kind == "properties" {
                let documents = payload["documents"].as_array().expect("documents");
                assert!(!documents.is_empty(), "{engine} saved no document");
                continue;
            }
            assert_eq!(payload["engine"]["engine"], engine);
            let mut own = payload;
            own.as_object_mut().expect("object").remove("engine");
            let read: CoverageReport = serde_json::from_value(own.clone()).expect("reads");
            assert!(read.totals.total > 0, "{engine} saved no target");
            assert_eq!(serde_json::to_value(read).expect("writes"), own, "{engine}");
        }
    }
}

#[trace("FR-055-AC-4")]
// every criterion the engine actually emits conforms.
#[test]
fn tc857_emitted_criteria_conform() {
    let schema_doc = schema_value("properties-v1.schema.json");
    // Validate against the `Criterion` definition directly: this crate emits
    // records, while the envelope around them is assembled by `quire-cli`.
    let mut criterion_schema = schema_doc["$defs"]["Criterion"].clone();
    criterion_schema["$defs"] = schema_doc["$defs"].clone();
    let compiled = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .build(&criterion_schema)
        .expect("criterion definition compiles");

    let module = repo()
        .join("tests")
        .join("fixtures")
        .join("traceability")
        .join("obligations");
    let registry = quire_rs::Registry::load_module(&module).expect("load module");
    let archetype = registry.archetype("FR").expect("FR archetype");
    let doc = "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
               ## Acceptance Criteria\n\n\
               | ID | Criteria | Verification | Priority |\n\
               |----|----------|--------------|----------|\n\
               | FR-001-AC-1 | Every finding absent from the merged map defaults to warning. | Test (TC-001) | P1 |\n\
               | FR-001-AC-2 | Logging in with a magic link lands on the dashboard. | Demonstration | P3 |\n";
    let records = quire_rs::classify_document_criteria(&registry, archetype, doc, None);
    assert!(!records.is_empty(), "the fixture must produce records");

    for record in &records {
        let value = record.to_record();
        let errs = errors(&compiled, &value);
        assert!(
            errs.is_empty(),
            "an emitted criterion violates the published contract:\n{errs:#?}\n{value:#?}",
        );
    }

    // The obligation's one optional key: no row of this fixture declares a
    // parameter, so one is added to an emitted record.
    let mut carrying = records[0].clone();
    let obligation = carrying.obligation.as_mut().expect("an obligation");
    obligation
        .parameters
        .insert("threshold".into(), "< 8ms".into());
    let value = carrying.to_record();
    assert_eq!(value["obligation"]["parameters"]["threshold"], "< 8ms");
    let errs = errors(&compiled, &value);
    assert!(errs.is_empty(), "{errs:#?}\n{value:#?}");
}

/// The statement quantifies over findings and says what none of them does, so
/// the two spans differ and each must arrive under its own key.
#[trace("FR-055-AC-4", "FR-052-AC-19")]
#[test]
fn a_record_carries_each_span_under_its_own_key() {
    let statement = "Every finding whose key is absent from the merged map \
                     never defaults to warning";
    let registry = Registry::load_module(&repo().join("tests/fixtures/traceability/obligations"))
        .expect("fixture module");
    let archetype = registry.archetype("FR").expect("FR archetype");
    let doc = format!(
        "---\nid: FR-001\ntype: FR\ntitle: T\n---\n## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | {statement} | Test |\n"
    );
    let records = quire_rs::classify_document_criteria(&registry, archetype, &doc, None);
    let record = records.first().expect("one criterion").to_record();

    assert_eq!(record["domain"]["text"], "finding");
    let oracle = record["oracle"]["text"].as_str().expect("an oracle");
    assert!(oracle.ends_with("warning"), "{oracle}");
    for key in ["domain", "oracle"] {
        let at = |end: &str| record[key][end].as_u64().expect("an offset") as usize;
        assert_eq!(
            record[key]["text"],
            statement[at("start")..at("end")],
            "{key} does not point at its own text"
        );
    }
}

#[trace("FR-072-AC-9")]
// the criterion record values and order the engine produces equal the
// checked-in golden byte for byte.
#[test]
fn emitted_criterion_records_match_the_checked_in_golden() {
    let module = repo().join("tests/fixtures/traceability/obligations");
    let registry = quire_rs::Registry::load_module(&module).expect("load module");
    let archetype = registry.archetype("FR").expect("FR archetype");
    let doc = "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
               ## Acceptance Criteria\n\n\
               | ID | Criteria | Verification | Priority |\n\
               |----|----------|--------------|----------|\n\
               | FR-001-AC-1 | Every finding absent from the merged map defaults to warning. | Test (TC-001) | P1 |\n\
               | FR-001-AC-2 | Logging in with a magic link lands on the dashboard. | Demonstration | P3 |\n";
    let records: Vec<Value> = quire_rs::classify_document_criteria(&registry, archetype, doc, None)
        .iter()
        .map(quire_rs::AcClassification::to_record)
        .collect();
    assert!(!records.is_empty(), "the fixture must produce records");
    let actual = format!("{}\n", serde_json::to_string_pretty(&records).unwrap());
    let path = repo().join("tests/fixtures/properties/criterion-records.json");
    if std::env::var_os("QUIRE_UPDATE_PROPERTIES_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path).expect("read checked-in records");
    assert_eq!(
        actual, expected,
        "regenerate with QUIRE_UPDATE_PROPERTIES_GOLDEN=1 if the change is intended"
    );
}

#[trace("FR-055-AC-5")]
// `additionalProperties: false` holds at depth, not only
// at the root — the usual place a hand-authored schema is accidentally open.
#[test]
fn tc858_added_fields_are_rejected_at_every_level() {
    let schema = compile("coverage-v1.schema.json");

    let mut root = baseline();
    root["surprise"] = json!("added at the root");
    assert!(!errors(&schema, &root).is_empty(), "root is open");

    let mut nested = baseline();
    nested["totals"]["surprise"] = json!(1);
    assert!(
        !errors(&schema, &nested).is_empty(),
        "a nested object accepted an unknown key, so the contract is open where it matters",
    );

    let mut in_array = baseline();
    if let Some(first) = in_array["groups"]
        .as_array_mut()
        .and_then(|a| a.first_mut())
    {
        first["surprise"] = json!(true);
        assert!(
            !errors(&schema, &in_array).is_empty(),
            "an array item accepted an unknown key",
        );
    }
}

#[trace("FR-050-AC-39", "FR-055-AC-6")]
// the optional/required split matches the engine's
// skip-when-empty behaviour, in both directions.
#[test]
fn tc859_optional_and_required_split_matches_the_engine() {
    let schema = compile("coverage-v1.schema.json");

    // Optional: the engine omits these entirely when empty.
    // `implements` was absent from this list until CR-083 — it has carried
    // `skip_serializing_if` since CR-080, so the list disagreed with the engine
    // in the one direction this test exists to catch.
    for optional in [
        "no_symbol_rows",
        "undeclared_statuses",
        "shared_trace_ids",
        "criteria",
        "diagnostics",
        "diagnostic_reason_registry",
        "obligations",
        "implements",
        "excluded_source_files",
        "ignored_source_files",
        "vocabulary_coverage",
        "carried_vocabulary",
        // CR-093: present whenever the walk found an evidence symbol, so a
        // corpus with no source tree at all omits it.
        "binding_census",
        // absent when every annotation id bound or no generic
        // annotation id was authored.
        "unmatched_tags",
        // CR-094: the engine always emits it, but the contract stays additive
        // so a payload from an engine predating the field still conforms
        // (FR-055-CON-3).
        "metrics",
        // CR-100: absent for a corpus whose suites all check every sample.
        "suspicions",
    ] {
        let mut payload = baseline();
        payload.as_object_mut().unwrap().remove(optional);
        assert!(
            errors(&schema, &payload).is_empty(),
            "`{optional}` must be optional — the engine omits it when empty",
        );
    }

    // Required: the engine always emits these, so their absence is a defect.
    for required in [
        "unbacked_rows",
        "status_lies",
        "untracked_symbols",
        "groups",
        "totals",
    ] {
        let mut payload = baseline();
        payload.as_object_mut().unwrap().remove(required);
        assert!(
            !errors(&schema, &payload).is_empty(),
            "`{required}` must be required — the engine always emits it",
        );
    }
}

#[trace("FR-055-AC-6")]
// the `implements` optional-key acceptance, pinned in both
// directions against the ENGINE, not only the schema. #203 (CR-083) silently
// widened tc859's optional list with `implements` — a real correction
// (`skip_serializing_if` since CR-080) with no matrix presence (#213,
// SR-010 FND-003). This is the discrete record: an empty `implements`
// serializes with no key at all (FR-050-AC-7 byte-identity for modules that
// have not adopted the marker forms), a populated one carries the key, and
// the published contract accepts both payloads.
#[test]
fn tc947_implements_key_is_omitted_when_empty_and_carried_when_populated() {
    use quire_rs::coverage::ImplementsRecord;

    let schema = compile("coverage-v1.schema.json");

    // Engine direction, empty: no `implements` key anywhere in the payload.
    let empty = CoverageReport::default();
    let empty_json: Value = serde_json::from_str(&empty.to_json()).expect("valid JSON");
    assert!(
        !empty_json.as_object().unwrap().contains_key("implements"),
        "an empty `implements` must be omitted, not serialized as `[]`",
    );

    // Engine direction, populated: the key is present and shaped as declared.
    let mut populated = CoverageReport::default();
    populated.implements.push(ImplementsRecord {
        path: "src/lib.rs".to_string(),
        symbol: "compute".to_string(),
        trace_id: "FR-001".to_string(),
        form: "implements-comment".to_string(),
    });
    let populated_json: Value = serde_json::from_str(&populated.to_json()).expect("valid JSON");
    assert_eq!(
        populated_json["implements"][0]["trace_id"],
        json!("FR-001"),
        "a populated `implements` must carry its records",
    );

    // Contract direction: the published schema accepts both engine outputs.
    assert!(
        errors(&schema, &empty_json).is_empty(),
        "the contract must accept a payload omitting `implements`",
    );
    assert!(
        errors(&schema, &populated_json).is_empty(),
        "the contract must accept a payload carrying `implements`",
    );
}

#[trace("FR-050-AC-26")]
// the `line` keys are optional in BOTH directions
// (#210, the CR-083 additive pattern): a record whose line was not recovered
// serializes with no key at all — never `null` — a recovered one carries it,
// and the published contract accepts both payloads, so a consumer written
// against the pre-line schema reads an unchanged shape and a payload from a
// pre-line engine still conforms.
#[test]
fn tc957_line_keys_are_optional_in_both_directions() {
    use quire_rs::coverage::{UnbackedRow, UntrackedSymbol};

    let schema = compile("coverage-v1.schema.json");

    let mut report = CoverageReport::default();
    report.unbacked_rows.push(UnbackedRow {
        reference: "verification".to_string(),
        document: "FR-001.md".to_string(),
        row_id: Some("FR-001-AC-1".to_string()),
        target_ids: vec!["TC-001".to_string()],
        line: None,
        strict_exempt: false,
        waived: false,
    });
    report.untracked_symbols.push(UntrackedSymbol {
        path: "src/lib.rs".to_string(),
        symbol: "tests::covers_nothing".to_string(),
        trace_id: "TC-999".to_string(),
        line: None,
    });
    let without: Value = serde_json::from_str(&report.to_json()).expect("valid JSON");
    assert!(
        without["unbacked_rows"][0].get("line").is_none()
            && without["untracked_symbols"][0].get("line").is_none(),
        "an unrecovered line must be omitted, not serialized as null",
    );

    report.unbacked_rows[0].line = Some(13);
    report.untracked_symbols[0].line = Some(7);
    let with: Value = serde_json::from_str(&report.to_json()).expect("valid JSON");
    assert_eq!(with["unbacked_rows"][0]["line"], json!(13));
    assert_eq!(with["untracked_symbols"][0]["line"], json!(7));

    assert!(
        errors(&schema, &without).is_empty(),
        "the contract must accept a payload omitting the line keys",
    );
    assert!(
        errors(&schema, &with).is_empty(),
        "the contract must accept a payload carrying them",
    );
}

#[trace("FR-055-AC-7", "FR-055-CON-2")]
// the contract is carried by the artifact alone.
#[test]
fn tc860_no_version_key_in_the_payload_and_no_schemars() {
    let payload = baseline();
    let object = payload.as_object().expect("object");
    for banned in BANNED_CONTRACT_REVISION_KEYS {
        assert!(
            !object.contains_key(banned),
            "FR-008-AC-5: the payload must carry no `{banned}` key; versioning lives in the schema artifact",
        );
    }

    // CON-2 is a claim about the CONTRACT, and until CR-104 this test only
    // checked one payload INSTANCE for root-level keys. That is a weaker gate
    // than the constraint: a nested `engine.schema_version` could be declared
    // in both schemas and every assertion above would still pass, because the
    // baseline corpus simply never produces one. CR-104 is the change that
    // created nesting to hide in, so the gate moves to where the constraint
    // actually lives — the declared property names, at every depth.
    for name in ["coverage-v1.schema.json", "properties-v1.schema.json"] {
        let mut declared = Vec::new();
        collect_declared_properties(&schema_value(name), &mut declared);
        assert!(
            !declared.is_empty(),
            "{name}: the walk found no declared properties, so this gate is vacuous",
        );
        for banned in BANNED_CONTRACT_REVISION_KEYS {
            assert!(
                !declared.iter().any(|k| k == banned),
                "{name} declares a `{banned}` property: a payload must never name the \
                 contract revision it claims to conform to (FR-055-CON-2). Contract \
                 versioning lives in the `$id` and the filename.",
            );
        }
    }

    // CON-1: the schemas are authored, so the generator must stay out of the
    // dependency graph. Asserted here as well as in the audit script, because a
    // test that runs on every `cargo test` is harder to skip than a shell gate.
    let lock = fs::read_to_string(repo().join("Cargo.lock")).expect("Cargo.lock");
    assert!(
        !lock.lines().any(|l| l.trim() == "name = \"schemars\""),
        "`schemars` entered the dependency graph; the output contract is authored, not derived",
    );
    assert!(Path::new(&repo().join("schemas/output")).is_dir());
}

#[trace("FR-055-AC-8")]
// CR-104 / agent-ix/quire-cli#68: instrument provenance is
// admitted, and its shape is closed. Both payloads, both directions, because a
// definition that only one schema carries is the drift this FR exists to stop.
#[test]
fn tc1010_engine_provenance_is_optional_and_its_shape_is_closed() {
    // A minimal conforming instance of each payload, so the assertions below
    // are about `engine` and nothing else.
    let cases: [(&str, Value); 2] = [
        (
            "coverage-v1.schema.json",
            json!({
                "unbacked_rows": [],
                "status_lies": [],
                "untracked_symbols": [],
                "groups": [],
                "totals": {"backed": 0, "total": 0},
            }),
        ),
        ("properties-v1.schema.json", json!({ "documents": [] })),
    ];

    for (name, base) in cases {
        let schema = compile(name);

        // Optional: the in-process `to_json` caller cannot know a CLI version,
        // and a payload from a CLI predating the field must still read.
        assert!(
            errors(&schema, &base).is_empty(),
            "{name}: omitting `engine` must conform — {:#?}",
            errors(&schema, &base),
        );

        let with_engine = |engine: Value| {
            let mut v = base.clone();
            v.as_object_mut()
                .expect("object")
                .insert("engine".into(), engine);
            v
        };

        let full = with_engine(json!({
            "cli": "0.30.2",
            "engine": "0.45.0",
            "capabilities": ["binding_census", "metrics_envelope", "suspicions"],
        }));
        assert!(
            errors(&schema, &full).is_empty(),
            "{name}: a payload carrying provenance must conform — {:#?}",
            errors(&schema, &full),
        );

        // The `-<n>-g<sha>` form is carried verbatim, never rounded to the
        // nearest tag. A schema that only ever saw `0.45.0` would happily
        // acquire a `pattern` that rejects the one string this field exists to
        // preserve — the CLI built off a tag it does not sit on.
        let described = with_engine(json!({
            "cli": "0.30.2",
            "engine": "0.45.0-3-g99e97f0",
            "capabilities": [],
        }));
        assert!(
            errors(&schema, &described).is_empty(),
            "{name}: a git-describe suffix must survive verbatim — {:#?}",
            errors(&schema, &described),
        );

        // Each member is required. Dropping one is the shape a half-wired
        // emitter produces, and it must not pass as provenance.
        for missing in ["cli", "engine", "capabilities"] {
            let mut engine = json!({
                "cli": "0.30.2",
                "engine": "0.45.0",
                "capabilities": [],
            });
            engine.as_object_mut().expect("object").remove(missing);
            let payload = with_engine(engine);
            assert!(
                !errors(&schema, &payload).is_empty(),
                "{name}: `engine` missing `{missing}` must be rejected",
            );
        }

        // Closed, like every other definition here (AC-5). `capabilities` is
        // the open vocabulary; the envelope around it is not.
        let extra = with_engine(json!({
            "cli": "0.30.2",
            "engine": "0.45.0",
            "capabilities": [],
            "build": "release",
        }));
        assert!(
            !errors(&schema, &extra).is_empty(),
            "{name}: an undeclared member of `engine` must be rejected",
        );

        // ...but the token vocabulary itself is NOT enumerated: a newer CLI
        // adding a token must not break a consumer pinned to this schema.
        let unknown_token = with_engine(json!({
            "cli": "0.30.2",
            "engine": "0.45.0",
            "capabilities": ["a_capability_this_schema_has_never_heard_of"],
        }));
        assert!(
            errors(&schema, &unknown_token).is_empty(),
            "{name}: the capability vocabulary must stay open — {:#?}",
            errors(&schema, &unknown_token),
        );

        // Open is not the same as unconstrained. A duplicated token is a
        // half-wired emitter, not a second capability, and `uniqueItems` is
        // what says so — un-gated, it can be dropped in a refactor and the
        // contract silently stops rejecting it.
        let duplicated = with_engine(json!({
            "cli": "0.30.2",
            "engine": "0.45.0",
            "capabilities": ["binding_census", "binding_census"],
        }));
        assert!(
            !errors(&schema, &duplicated).is_empty(),
            "{name}: a duplicated capability token must be rejected",
        );
    }

    // The definition is hand-authored twice (FR-055-CON-1 bans deriving it), so
    // the two copies can drift on any keyword the assertions above do not
    // probe — `maxItems` added to one schema only would reject a payload the
    // other accepts, and every test here would stay green. Compared with
    // descriptions stripped: the prose is deliberately per-schema, the
    // structure is not.
    let mut coverage = schema_value("coverage-v1.schema.json")["$defs"]["EngineProvenance"].clone();
    let mut properties =
        schema_value("properties-v1.schema.json")["$defs"]["EngineProvenance"].clone();
    strip_descriptions(&mut coverage);
    strip_descriptions(&mut properties);
    assert_eq!(
        coverage, properties,
        "the two hand-authored `EngineProvenance` definitions have drifted; one \
         contract, stated twice, must stay structurally identical",
    );
}

/// Remove every `description` so two hand-authored definitions can be compared
/// on structure alone.
fn strip_descriptions(node: &mut Value) {
    match node {
        Value::Object(map) => {
            map.remove("description");
            for (_, child) in map.iter_mut() {
                strip_descriptions(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_descriptions(item);
            }
        }
        _ => {}
    }
}
