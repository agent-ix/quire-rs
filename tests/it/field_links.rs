//! FR-075 CR-002: the link columns of the typed `## Properties` table, and the
//! edges a declaration reads from them (FR-058-AC-56, FR-096-AC-30).

use ix_trace_rs::trace;
use jsonschema::Validator;
use quire_rs::semantic::python_entry::extract_semantic_json;
use quire_rs::semantic::{compile_module_schema, SEMANTIC_V1_SCHEMA};
use quire_rs::{extract_filament_core, FilamentExtractionInput, Registry};
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, write};
use crate::link_agreement::validate_members;

const TOKENS: [&str; 2] = ["presence", "field-links"];

fn schema() -> Validator {
    compile_module_schema(
        &serde_json::from_str::<Value>(SEMANTIC_V1_SCHEMA).unwrap(),
        &|_| None,
        "https://agent-ix.github.io/quire-rs/schemas/output/",
    )
    .unwrap()
}

/// A document with a typed table under `header`, one row for each of `rows`.
fn table(header: &str, rows: &[&str]) -> String {
    let width = header.matches('|').count() + 1;
    let mut text = format!(
        "---\nid: E-1\ntitle: Order\nobject: entity\n---\n# E-1: Order\n\n## Properties\n\n\
         | Field | Type | Multiplicity | Constraints | {header} |\n|{}\n",
        "---|".repeat(4 + width)
    );
    for (index, cells) in rows.iter().enumerate() {
        text.push_str(&format!("| f{index} | String | 1 | | {cells} |\n"));
    }
    text
}

/// The line of row `index` of a [`table`] document.
fn row_line(index: u64) -> u64 {
    12 + index
}

fn request(markdown: &str, mappings: &[&str]) -> Value {
    json!({
        "markdown": markdown,
        "module": {
            "contractVersion": "1.0.0",
            "package": "acme/module",
            "exports": ["entity"],
            "imports": { "acme/shared": "1.0.0" },
            "mappings": mappings,
        },
        "path": "spec/E-1.md",
        "sourceIdentity": "ix://acme/shop/spec",
        "bundle": {
            "package": "acme/shop",
            "corpusMembers": ["acme/shared"],
            "objects": [{ "id": "L-1", "names": ["First label"] }],
            "artifacts": [
                { "id": "L-1", "object": "label", "operations": [] },
                { "id": "L-2", "object": "label", "operations": [] },
                { "id": "U-1", "object": "unit", "operations": [] },
            ],
            "importedArtifacts": [{
                "package": "acme/shared",
                "id": "L-9",
                "names": [],
                "object": "label",
                "sourceSpan": {
                    "sourceIdentity": "ix://acme/shared/spec",
                    "path": "L-9.md",
                    "startLine": 2,
                    "startColumn": 1,
                    "endLine": 2,
                    "endColumn": 8,
                },
            }],
        },
        "relationVocabulary": {
            "objectType": "entity",
            "edgeTypes": {
                "carries": { "category": "traceability" },
                "owned_by": { "category": "structural" },
                "observes": { "category": "structural" },
                "specializes": { "category": "structural" },
            },
            "allowedLinks": {
                "entity": {
                    "carries": ["label"],
                    "owned_by": ["unit"],
                    "specializes": ["entity"],
                },
            },
        },
    })
}

fn extract(request: &Value) -> Value {
    let record = serde_json::to_value(extract_semantic_json(request).unwrap()).unwrap();
    let errors: Vec<String> = schema()
        .iter_errors(&record)
        .map(|error| format!("{error} at {}", error.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{record:#}");
    record
}

fn states(record: &Value) -> [&str; 2] {
    ["fields", "model"].map(|kind| {
        record["availability"][kind]["state"]
            .as_str()
            .unwrap_or("absent")
    })
}

/// Every diagnostic as its code, reason and line.
fn found(record: &Value) -> Vec<(&str, &str, u64)> {
    let diagnostics = record["diagnostics"].as_array().unwrap();
    diagnostics
        .iter()
        .map(|d| {
            (
                d["code"].as_str().unwrap(),
                d["reason"].as_str().unwrap_or(""),
                d["line"].as_u64().unwrap(),
            )
        })
        .collect()
}

#[trace("FR-075-AC-33")]
#[test]
fn a_field_carries_the_links_of_its_cells() {
    let md = table(
        "Carries | Presence | Owned By",
        &[
            "L-1, `ix://acme/shop/L-2` | | `U-1`",
            " | | ",
            " | required | ",
            "ix://ACME/shared/L-9 | | ",
        ],
    );
    let record = extract(&request(&md, &TOKENS));
    assert_eq!(found(&record), [], "{record:#}");
    assert_eq!(states(&record), ["available"; 2]);

    let features = record["model"]["fieldFeatures"].as_array().unwrap();
    assert_eq!(features.len(), 3, "{features:#?}");
    assert_eq!(features[0]["field"], "f0");
    assert_eq!(features[0]["sourceSpan"]["startLine"], row_line(0));
    assert_eq!(
        features[0]["links"],
        json!([
            { "verb": "carries", "targets": ["ix://acme/shop/L-1", "ix://acme/shop/L-2"] },
            { "verb": "owned_by", "targets": ["ix://acme/shop/U-1"] },
        ])
    );
    assert_eq!(features[1]["field"], "f2");
    assert!(features[1].get("links").is_none(), "{features:#?}");
    assert_eq!(
        features[2]["links"],
        json!([{ "verb": "carries", "targets": ["ix://acme/shared/L-9"] }])
    );
    let resolved = &record["resolvedReferences"][0];
    assert_eq!(resolved["identity"], "ix://acme/shared/L-9");
    assert_eq!(resolved["referenceSpan"]["startLine"], row_line(3));
    assert_eq!(resolved["targetSpan"]["path"], "L-9.md");

    // The declared fields are those of the table without the column.
    let plain = table("Presence", &["", "", "required", ""]);
    let plain = extract(&request(&plain, &TOKENS));
    assert_eq!(record["fields"], plain["fields"]);
}

#[trace("FR-075-AC-34")]
#[test]
fn a_column_that_states_no_allowed_verb_is_refused() {
    let refused = |header: &str, mappings: &[&str]| {
        let cells = vec![""; header.matches('|').count() + 1].join(" | ");
        let record = extract(&request(&table(header, &[&cells]), mappings));
        assert_eq!(
            found(&record),
            [("semantic.invalid-model-cell", "", 10)],
            "{header}"
        );
        assert_eq!(states(&record), ["unavailable"; 2], "{header}");
        assert!(record.get("model").is_none(), "{header}");
    };
    refused("Carries", &["presence"]);
    // A verb the type does not allow, one that is not registered, the
    // generalization verb, and a verb stated twice.
    for header in ["Observes", "Colour", "Specializes", "Carries | carries"] {
        refused(header, &TOKENS);
    }

    let preamble = table("Carries", &["L-1"]).replace("## Properties\n\n", "");
    let record = extract(&request(&preamble, &TOKENS));
    assert_eq!(
        found(&record),
        [("semantic.feature-not-extractable", "field-links", 8)]
    );
    assert_eq!(record["diagnostics"][0]["section"], "preamble");

    // A field table under any other heading reaches no field. Without a link
    // column it is no business of this feature.
    for (heading, section, line) in [
        ("## 3. Properties", "3. Properties", 10),
        ("## Fields", "Fields", 10),
        ("## Migration\n\n### Properties", "Migration", 12),
    ] {
        let elsewhere = |header: &str, cell: &str| {
            let md = table(header, &[cell]).replace("## Properties", heading);
            extract(&request(&md, &TOKENS))
        };
        let record = elsewhere("Carries", "L-1");
        let refusal = ("semantic.feature-not-extractable", "field-links", line);
        assert_eq!(found(&record), [refusal], "{heading}");
        assert_eq!(record["diagnostics"][0]["section"], section);
        assert_eq!(found(&elsewhere("Notes", "")), [], "{heading}");
    }
}

#[trace("FR-075-AC-35")]
#[test]
fn an_item_that_reaches_no_admitted_artifact_fails_the_row() {
    let unknown = ("semantic.unknown-reference", "target-not-id");
    let kind = ("semantic.reference-kind-mismatch", "target-not-allowed");
    let empty = ("semantic.invalid-model-cell", "empty-item");
    let twice = ("semantic.duplicate-model-entry", "repeated-reference");
    for (cell, (code, reason)) in [
        ("First label", unknown),
        ("L-7", unknown),
        ("ix://acme/other/L-1", unknown),
        ("ix://acme/shared/L-1", unknown),
        ("U-1", kind),
        ("L-1,,L-2", empty),
        ("L-1,", empty),
        ("L-1, ix://acme/shop/L-1", twice),
        ("L-1, ix://ACME/Shop/L-1", twice),
        ("ix://acme/shared/L-9, ix://ACME/Shared/L-9", twice),
    ] {
        let record = extract(&request(&table("Carries", &["L-2", cell]), &TOKENS));
        assert_eq!(found(&record), [(code, reason, row_line(1))], "{cell}");
        assert_eq!(states(&record), ["unavailable"; 2], "{cell}");
        assert!(record.get("fields").is_none(), "{cell}");
    }
    // One diagnostic for each failing item.
    let record = extract(&request(&table("Carries", &["L-7, U-1"]), &TOKENS));
    assert_eq!(found(&record).len(), 2, "{record:#}");
}

#[trace("FR-075-AC-36")]
#[test]
fn links_that_cannot_be_checked_leave_the_fields_available() {
    let md = table("Carries", &["L-1, L-2", "L-1", ""]);
    let empty = table("Carries", &["", ""]);
    let advisory = "semantic.unresolved-target";

    let mut unindexed = request(&md, &TOKENS);
    unindexed["bundle"] = json!({ "package": "acme/shop", "objects": [] });
    let record = extract(&unindexed);
    let reason = "no-bundle-index";
    assert_eq!(
        found(&record),
        [
            (advisory, reason, row_line(0)),
            (advisory, reason, row_line(1))
        ]
    );
    assert_eq!(states(&record), ["available"; 2]);
    assert_eq!(
        record["model"]["fieldFeatures"][0]["links"][0]["targets"],
        json!(["ix://acme/shop/L-1", "ix://acme/shop/L-2"])
    );

    // The advisories say nothing beside a row that errs.
    unindexed["markdown"] = json!(table("Carries", &["L-1", "L-1,,L-2"]));
    let record = extract(&unindexed);
    let refusal = ("semantic.invalid-model-cell", "empty-item", row_line(1));
    assert_eq!(found(&record), [refusal]);

    let without = |markdown: &str, reason: &str| {
        let mut request = request(markdown, &TOKENS);
        let members = request.as_object_mut().unwrap();
        if reason == "no-relation-vocabulary" {
            members.remove("relationVocabulary");
        } else {
            members.remove("sourceIdentity");
            members.insert("bundle".into(), json!({ "package": "", "objects": [] }));
        }
        extract(&request)
    };
    for reason in ["no-relation-vocabulary", "no-bundle-package"] {
        let record = without(&md, reason);
        assert_eq!(found(&record), [(advisory, reason, 10)], "{reason}");
        assert_eq!(states(&record), ["available", "unavailable"], "{reason}");
        assert_eq!(record["availability"]["model"]["reason"], reason);
        assert_eq!(record["fields"].as_array().unwrap().len(), 3);

        let record = without(&empty, reason);
        assert_eq!(found(&record), [], "{reason}");
        assert_eq!(states(&record), ["available"; 2], "{reason}");
    }
}

#[trace("FR-075-AC-33")]
#[test]
fn the_filament_surface_reads_link_columns() {
    let snapshot = |name: &str| {
        json!({
            "name": name,
            "dataSchema": { "type": "object" },
            "allowedLinks": { "carries": ["label"] },
            "bodyExtraction": null,
            "hasPlugin": false,
            "moduleId": "m",
            "semantic": {
                "contractVersion": "1.0.0",
                "package": "acme/module",
                "exports": ["entity", "label"],
                "imports": {},
                "mappings": ["field-links"],
            },
        })
    };
    let input: FilamentExtractionInput = serde_json::from_value(json!({
        "projectId": "p", "documentId": "d", "artifactId": "a", "relPath": "spec/E-1.md",
        "repoName": "shop", "org": "acme",
        "markdown": table("Carries", &["L-1"]),
        "objectTypes": [snapshot("entity"), snapshot("label")],
        "edgeTypes": { "carries": { "category": "traceability" } },
        "semanticBundle": {
            "package": "acme/shop",
            "objects": [],
            "artifacts": [{ "id": "L-1", "object": "label", "operations": [] }],
        },
    }))
    .unwrap();
    let result = extract_filament_core(input);
    let node = result
        .nodes
        .iter()
        .find(|node| node.object_type == "entity")
        .unwrap_or_else(|| panic!("no entity: {:?}", result.diagnostics));
    let data: Value = serde_json::from_str(&node.data_json).unwrap();
    assert_eq!(
        data["semantic"]["model"]["fieldFeatures"][0]["links"],
        json!([{ "verb": "carries", "targets": ["ix://acme/shop/L-1"] }]),
        "{data:#}"
    );
}

const DECLARATIONS: &str = "  required_relations:\n  \
    - {name: labelled, from: entity, edges: [carries, marks], to: [label], direction: outgoing, check: no-label}\n  \
    - {name: used, from: label, edges: [carries, marks], to: [entity], direction: incoming, check: label-unused}\n  \
    flow_rules:\n  \
    - {name: no-high, subject: [entity], match: [{path: [{edge: carries, direction: outgoing, to: [label]}], \
    field: level, any_of: [high]}], check: high-label, rationale: x}\n";

fn registry(mappings: &str) -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "schemas/Label.json",
        r#"{"type": "object", "properties": {"level": {"enum": ["low", "high"]}}}"#,
    );
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: links\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/links\n  \
             exports: [entity, label]\n  targets: [json-schema, markdown]\n  \
             mappings: [{mappings}]\nedge_types:\n  \
             carries: {{description: x, category: traceability}}\n  \
             reads: {{description: x, category: traceability}}\nartifact_types:\n\
             - {{name: entity, allowed_links: {{carries: [label], marks: [label]}}}}\n\
             - {{name: label, frontmatter_schema_ref: schemas/Label.json}}\n\
             traceability:\n{DECLARATIONS}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (dir, registry)
}

fn entity(header: &str, cell: &str) -> (&'static str, String) {
    let text = table(header, &[cell]).replace("object: entity\n", "object: entity\ntype: entity\n");
    ("E-1", text)
}

fn label(id: &'static str, level: &str) -> (&'static str, String) {
    let text = format!(
        "---\nid: {id}\ntype: label\nobject: label\ntitle: {id}\nlevel: {level}\n---\n\n# {id}\n"
    );
    (id, text)
}

fn checked(registry: &Registry, check: &str, docs: &[(&str, String)]) -> Vec<String> {
    let dir = corpus(docs);
    messages(&validate_members(&[("o/a", &dir)], registry), check)
}

#[trace("FR-058-AC-56")]
#[test]
fn a_link_column_satisfies_a_required_relation_from_either_end() {
    let (_m, linked) = registry("field-links");
    let (_n, unlinked) = registry("presence");
    let check = |registry: &Registry, header: &str, cell: &str| {
        let docs = [entity(header, cell), label("L-1", "low")];
        ["no-label", "label-unused"].map(|name| checked(registry, name, &docs).len())
    };
    for cell in ["L-1", "`ix://o/a/L-1`", "L-9, L-1"] {
        assert_eq!(check(&linked, "Carries", cell), [0, 0], "{cell}");
    }
    for cell in ["", "L-9"] {
        assert_eq!(check(&linked, "Carries", cell), [1, 1], "{cell}");
    }
    // A verb the type does not allow, one no registry declares, and a module
    // without the mapping.
    assert_eq!(check(&linked, "Reads", "L-1"), [1, 1]);
    assert_eq!(check(&linked, "Marks", "L-1"), [1, 1]);
    assert_eq!(check(&unlinked, "Carries", "L-1"), [1, 1]);

    // An id is read as it is written.
    let docs = [entity("Carries", "L-1_"), label("L-1_", "low")];
    assert_eq!(checked(&linked, "no-label", &docs), [""; 0]);

    // Only the table that extraction reads states edges.
    let moved = |from: &str, to: &str| {
        let (id, text) = entity("Carries", "L-1");
        assert!(text.contains(from));
        let docs = [(id, text.replace(from, to)), label("L-1", "low")];
        checked(&linked, "no-label", &docs).len()
    };
    assert_eq!(moved("## Properties", "## Properties"), 0);
    for (from, to) in [
        ("## Properties", "## 3. Properties"),
        ("## Properties", "## Migration\n\n### Properties"),
        ("## Properties", "## Properties\n\nNone.\n\n## Properties"),
        ("| Field |", "| Name |"),
    ] {
        assert_eq!(moved(from, to), 1, "{to}");
    }

    // Through two repositories.
    let (a, b) = (
        corpus(&[entity("Carries", "ix://o/b/L-1")]),
        corpus(&[label("L-1", "low")]),
    );
    let report = validate_members(&[("o/a", &a), ("o/b", &b)], &linked);
    assert_eq!(messages(&report, "no-label"), [""; 0]);
    assert_eq!(messages(&report, "label-unused"), [""; 0]);
}

#[trace("FR-096-AC-30")]
#[test]
fn a_flow_rule_follows_a_link_column() {
    let (_m, linked) = registry("field-links");
    let labels = || [label("L-1", "high"), label("L-2", "low")];
    let denied = |cell: &str| {
        let docs = [vec![entity("Carries", cell)], labels().to_vec()].concat();
        checked(&linked, "high-label", &docs)
    };
    let denials = denied("L-2, L-1");
    assert_eq!(denials.len(), 1, "{denials:?}");
    assert!(denials[0].contains("L-1"), "{denials:?}");
    assert_eq!(denied("L-2"), [""; 0]);
    assert_eq!(denied(""), [""; 0]);
}
