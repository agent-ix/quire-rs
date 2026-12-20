//! FR-076 relationships extraction (TC-1852..TC-1863, TC-1865, TC-1867). Oracles:
//! `relationships.md`, `relationships.expected.json`, and
//! `relationships-cases.json` from the `quire-fixtures` crate (PLAT-901).
//! The extraction context is built from each fixture's recorded `context`,
//! never from `module-ok`.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use jsonschema::Validator;
use quire_rs::semantic::python_entry::extract_semantic_json;
use quire_rs::semantic::{compile_module_schema, SEMANTIC_V1_SCHEMA};
use serde_json::{json, Value};

fn mapping_json(name: &str) -> Value {
    quire_fixtures::mapping_json(name)
}

fn mapping_text(name: &str) -> String {
    quire_fixtures::mapping_fixture(name)
}

/// The semantic-core version the fixtures run under: the embedded bundle's own.
fn declared_core() -> &'static str {
    quire_rs::semantic::embedded::embedded_semantic_core_version()
}

fn semantic_v1() -> Validator {
    compile_module_schema(
        &serde_json::from_str::<Value>(SEMANTIC_V1_SCHEMA).unwrap(),
        &|_| None,
        "https://agent-ix.github.io/quire-rs/schemas/output/",
    )
    .unwrap()
}

fn relation_decl_gate(core: &str) -> Validator {
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/agent-ix/quire-rs/0.1.0/RelationDeclGate.json",
        "$ref": format!("https://schemas.agent-ix.org/semantic-core/{core}/RelationDecl.json")
    });
    compile_module_schema(
        &schema,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/quire-rs/",
    )
    .unwrap()
}

/// The FR-076 request for `markdown` under a fixture's recorded `context`,
/// with the case's `mappings`, `withoutRelationVocabulary`, and
/// `withoutBundleIndex`, and `withoutBundlePackage` applied when given.
fn request(fixture: &Value, markdown: &str, path: &str, case: Option<&Value>) -> Value {
    let context = &fixture["context"];
    let flag = |key: &str| case.is_some_and(|c| c[key] == json!(true));
    let mappings = case.and_then(|c| c.get("mappings"));
    let bundle = &context["bundle"];
    let imports: serde_json::Map<String, Value> = bundle["imports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p.as_str().unwrap().to_string(), json!("*")))
        .collect();
    // The fixture predates `BundleArtifact.operations` (FR-075 Inputs), so
    // this backfills the now-required field here; none of these fixture
    // cases exercise systems-model operations, so every artifact declares
    // none.
    let artifacts: Vec<Value> = bundle["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            let mut a = a.as_object().unwrap().clone();
            a.insert("operations".to_string(), json!([]));
            Value::Object(a)
        })
        .collect();
    let mut request = json!({
        "markdown": markdown,
        "module": {
            "contractVersion": "1.0.0",
            "package": "agent-ix/spec-objects-business",
            "exports": ["entity"],
            "imports": imports,
            "mappings": mappings.unwrap_or(&context["mappings"]),
        },
        "path": path,
        "sourceIdentity": context["sourceIdentity"],
        "bundle": { "package": bundle["package"], "artifacts": artifacts },
        "relationVocabulary": {
            "objectType": context["objectType"],
            "edgeTypes": context["edgeTypes"],
            "roles": context["roles"],
            "allowedLinks": context["allowedLinks"],
        },
    });
    let request_map = request.as_object_mut().unwrap();
    if flag("withoutBundlePackage") {
        request_map["bundle"]["package"] = json!("");
        request_map.remove("sourceIdentity");
    }
    if flag("withoutRelationVocabulary") {
        request_map.remove("relationVocabulary");
    }
    if flag("withoutBundleIndex") {
        request_map["bundle"]
            .as_object_mut()
            .unwrap()
            .remove("artifacts");
    }
    if let Some(package) = case.and_then(|c| c["importedPackage"].as_str()) {
        request_map["module"]["imports"][package] = json!("*");
    }
    if flag("withoutImportedArtifactIndex") {
        request_map["bundle"]["importedArtifacts"] = json!([]);
    }
    request
}

/// Extract; every record validates against semantic-v1 and every relation
/// against the fixture's semantic-core `RelationDecl.json`.
fn extract(request: &Value, core: &str) -> Value {
    let record = serde_json::to_value(extract_semantic_json(request).unwrap()).unwrap();
    let errors: Vec<String> = semantic_v1()
        .iter_errors(&record)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{record:#}");
    let gate = relation_decl_gate(core);
    for relation in record["relations"].as_array().into_iter().flatten() {
        assert!(gate.is_valid(relation), "{relation:#}");
    }
    record
}

fn cases() -> Value {
    mapping_json("relationships-cases.json")
}

fn case_markdown(file: &Value, case: &Value) -> String {
    match case["artifact"].as_str() {
        Some(artifact) => artifact.to_string(),
        None => format!(
            "{}{}",
            file["artifactHead"].as_str().unwrap(),
            case["relationships"].as_str().unwrap()
        ),
    }
}

/// Is `line` (1-based) of `md` the shape a fixture `locus` names?
fn locus_holds(md: &str, line: u64, locus: &str) -> bool {
    let lines: Vec<&str> = md.split('\n').collect();
    let at = |n: u64| lines.get(n as usize - 1).copied().unwrap_or("");
    let is_separator = |t: &str| t.starts_with('|') && t.contains("---");
    match locus {
        "header" | "second-header" => at(line).starts_with('|') && is_separator(at(line + 1)),
        "row" | "second-row" => at(line).starts_with('|') && !is_separator(at(line)),
        "list" => at(line).starts_with("- "),
        "heading" | "second-heading" => at(line) == "## Relationships",
        other => panic!("unknown locus {other:?}"),
    }
}

/// Run one `relationships-cases.json` case and assert every field it records.
fn assert_case(file: &Value, case: &Value) {
    let id = case["id"].as_str().unwrap();
    let md = case_markdown(file, case);
    let core = declared_core();
    let record = extract(&request(file, &md, "case.md", Some(case)), core);
    let actual = record["diagnostics"].as_array().unwrap();
    assert_eq!(
        actual.len() as u64,
        case["exactDiagnostics"].as_u64().unwrap(),
        "{id}: exactDiagnostics\n{actual:#?}"
    );
    let expected = case["diagnostics"].as_array().unwrap();
    assert_eq!(
        actual.len(),
        expected.len(),
        "{id}: diagnostics\n{actual:#?}"
    );
    let lines: Vec<&str> = md.split('\n').collect();
    for (got, want) in actual.iter().zip(expected) {
        for key in ["code", "severity", "line", "section", "reason"] {
            assert_eq!(got[key], want[key], "{id}: diagnostic {key}\n{got:#}");
        }
        let line = want["line"].as_u64().unwrap();
        let locus = want["locus"].as_str().unwrap();
        assert!(
            locus_holds(&md, line, locus),
            "{id}: line {line} is not a {locus}"
        );
        let span = &got["sourceSpan"];
        assert_eq!(span["startLine"], line, "{id}");
        assert_eq!(span["endLine"], line, "{id}");
        assert_eq!(span["startColumn"], 1, "{id}");
        assert_eq!(
            span["endColumn"].as_u64().unwrap(),
            lines[line as usize - 1].len() as u64 + 1,
            "{id}"
        );
        let message = got["message"].as_str().unwrap();
        for needle in ["case.md", "relationships"] {
            assert!(message.contains(needle), "{id}: {message}");
        }
        for needle in want["messageContains"].as_array().into_iter().flatten() {
            let needle = needle.as_str().unwrap();
            assert!(
                message.contains(needle),
                "{id}: {message:?} lacks {needle:?}"
            );
        }
    }
    if let Some(resolved) = case.get("resolvedReferences") {
        let actual = record
            .get("resolvedReferences")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            Value::Array(actual),
            resolved.clone(),
            "{id}: resolvedReferences"
        );
    }
    if case["relations"].is_null() {
        assert!(record.get("relations").is_none(), "{id}: relations emitted");
        assert!(
            record.get("relationSources").is_none(),
            "{id}: sources emitted"
        );
    } else {
        assert_eq!(record["relations"], case["relations"], "{id}: relations");
        assert_eq!(
            record["relationSources"], case["relationSources"],
            "{id}: relationSources"
        );
    }
    match case["availability"].get("relations") {
        None => assert!(
            record["availability"].get("relations").is_none(),
            "{id}: availability.relations present"
        ),
        Some(want) => assert_reason_loci(
            id,
            &record["availability"]["relations"],
            want,
            case["diagnostics"].as_array().unwrap(),
        ),
    }
}

/// The lines an `entry-errors: lines <lines>` reason lists.
fn reason_lines(reason: &str) -> Vec<u64> {
    reason
        .strip_prefix("entry-errors: lines ")
        .unwrap_or_else(|| panic!("not an entry-errors reason: {reason:?}"))
        .split(", ")
        .map(|n| n.parse().unwrap())
        .collect()
}

/// Compare an availability to the expectation. An expected `reasonLoci` is
/// resolved to lines through the case's own diagnostics (each `locus` names
/// the `line` it sits on) and compared with the lines of the actual reason;
/// every other field compares verbatim.
fn assert_reason_loci(id: &str, got: &Value, want: &Value, diagnostics: &[Value]) {
    let Some(loci) = want.get("reasonLoci") else {
        assert_eq!(got, want, "{id}: availability.relations");
        return;
    };
    assert!(
        want.get("reason").is_none(),
        "{id}: reason beside reasonLoci"
    );
    let resolved: Vec<u64> = loci
        .as_array()
        .unwrap()
        .iter()
        .map(|locus| {
            diagnostics
                .iter()
                .find(|d| d["locus"] == *locus)
                .unwrap_or_else(|| panic!("{id}: no diagnostic at locus {locus}"))["line"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert_eq!(
        reason_lines(got["reason"].as_str().unwrap_or_default()),
        resolved,
        "{id}: availability.relations reason lines"
    );
    for key in ["state", "lossy"] {
        assert_eq!(got[key], want[key], "{id}: availability.relations {key}");
    }
}

/// Run the named cases; each must exist in the fixture.
fn run(ids: &[&str]) {
    let file = cases();
    for id in ids {
        let case = file["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == *id)
            .unwrap_or_else(|| panic!("no case {id}"));
        assert_case(&file, case);
    }
}

const VERB_CASES: &[&str] = &[
    "verb-unknown",
    "verb-inverse-label",
    "verb-not-allowed",
    "verb-specializes",
];
const TARGET_CASES: &[&str] = &[
    "target-title",
    "target-undeclared-id",
    "target-own-package-undeclared-id",
    "target-qualified-not-imported",
    "target-not-allowed-object-type",
    "target-not-allowed-behavioral",
    "target-qualified-import",
];
const MULTIPLICITY_CASES: &[&str] = &[
    "multiplicity-malformed",
    "multiplicity-inverted",
    "multiplicity-empty",
];
const NAME_CASES: &[&str] = &[
    "name-not-identifier",
    "duplicate-name",
    "declared-in-frontmatter",
];
const SHAPE_CASES: &[&str] = &[
    "column-missing",
    "column-extra",
    "bullet-list",
    "second-table",
    "second-section",
    "list-after-table",
];
const GATING_CASES: &[&str] = &[
    "mapping-not-declared",
    "subset-header-unowned-section",
    "preamble-table",
    "prose-without-mapping",
    "token-table-other-section",
    "token-preamble-table",
];
const NO_VOCABULARY_CASES: &[&str] = &[
    "no-relation-vocabulary",
    "no-relation-vocabulary-second-table",
];
const MIXED_ROWS_CASES: &[&str] = &["no-bundle-index-mixed-rows"];
const NO_BUNDLE_PACKAGE_CASES: &[&str] = &["no-bundle-package", "no-bundle-package-second-table"];
const NO_BUNDLE_INDEX_CASES: &[&str] = &[
    "no-bundle-index",
    "no-bundle-index-title-target",
    "no-bundle-index-own-package-identity",
    "no-bundle-index-bad-multiplicity",
];
const NO_IMPORTED_ARTIFACT_INDEX_CASES: &[&str] = &["imported-target-without-artifact-index"];
const NO_BLOCK_CASES: &[&str] = &["prose-only-section"];
const AVAILABILITY_CASES: &[&str] = &[
    "good-and-bad-rows",
    "two-error-lines",
    "header-only",
    "section-absent",
    "first-failing-check-only",
];

#[trace("FR-076-AC-1")]
// the golden `relationships.md` extracts to `relationships.expected.json`.
#[test]
fn golden_relationships() {
    let expected = mapping_json("relationships.expected.json");
    let md = mapping_text("relationships.md");
    let core = declared_core();
    let record = extract(&request(&expected, &md, "relationships.md", None), core);
    assert_eq!(record["diagnostics"], expected["diagnostics"]);
    assert_eq!(record["relations"], expected["relations"]);
    assert_eq!(record["relationSources"], expected["relationSources"]);
    assert_eq!(
        record["availability"]["relations"],
        expected["availability"]["relations"]
    );
}

#[trace("FR-076-AC-2")]
#[test]
fn verb_cases() {
    run(VERB_CASES);
}

#[trace("FR-076-AC-3")]
#[test]
fn target_cases() {
    run(TARGET_CASES);
}

#[trace("FR-076-AC-4")]
#[test]
fn multiplicity_cases() {
    run(MULTIPLICITY_CASES);
}

#[trace("FR-076-AC-5")]
#[test]
fn name_and_frontmatter_cases() {
    run(NAME_CASES);
}

#[trace("FR-076-AC-6")]
#[test]
fn table_shape_cases() {
    run(SHAPE_CASES);
}

#[trace("FR-076-AC-7")]
#[test]
fn mapping_gating_cases() {
    run(GATING_CASES);
}

#[trace("FR-076-AC-8")]
// availability cases, and every fixture case is run by exactly one criterion.
#[test]
fn availability_cases_and_full_coverage() {
    run(AVAILABILITY_CASES);
    let groups = [
        VERB_CASES,
        TARGET_CASES,
        MULTIPLICITY_CASES,
        NAME_CASES,
        SHAPE_CASES,
        GATING_CASES,
        AVAILABILITY_CASES,
        NO_VOCABULARY_CASES,
        NO_BUNDLE_INDEX_CASES,
        NO_IMPORTED_ARTIFACT_INDEX_CASES,
        NO_BLOCK_CASES,
        MIXED_ROWS_CASES,
        NO_BUNDLE_PACKAGE_CASES,
    ];
    let assigned: Vec<&str> = groups.iter().flat_map(|g| g.iter().copied()).collect();
    let unique: BTreeSet<&str> = assigned.iter().copied().collect();
    assert_eq!(assigned.len(), unique.len(), "a case is assigned twice");
    let file = cases();
    let in_fixture: BTreeSet<&str> = file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(in_fixture.len(), 45);
    assert_eq!(unique, in_fixture);
}

#[trace("FR-076-AC-10")]
// no relation vocabulary: one heading advisory and `no-relation-vocabulary`,
// unless a shape error already makes the feature unavailable.
#[test]
fn no_relation_vocabulary_cases() {
    run(NO_VOCABULARY_CASES);
}

#[trace("FR-076-CON-1")]
#[test]
fn relationships_absent_from_module_and_document_leave_the_fr075_record_shape() {
    let fixture = mapping_json("relationships.expected.json");
    let fixture_markdown = mapping_text("relationships.md");
    let markdown = fixture_markdown
        .split("## Relationships")
        .next()
        .expect("frontmatter and FR-075 body");
    let mut request = request(&fixture, markdown, "plain.md", None);
    request["module"]["mappings"] = json!(["typed-table"]);

    let record =
        serde_json::to_value(extract_semantic_json(&request).expect("FR-075-only extraction"))
            .expect("serialize FR-075 record");
    assert!(record.get("relations").is_none(), "{record:#}");
    assert!(record.get("relationSources").is_none(), "{record:#}");
    assert!(
        record["availability"].get("relations").is_none(),
        "{record:#}"
    );
}

#[trace("FR-076-CON-2")]
#[test]
fn relationship_composition_and_target_roles_come_from_supplied_module_data() {
    let fixture = mapping_json("relationships.expected.json");
    let markdown = concat!(
        "---\nid: FR-006\ntitle: ConfigVersion\nobject: entity\ntype: FR\n---\n",
        "## Aggregate Members\n\n",
        "| Member | Multiplicity |\n|---|---|\n| entry | 1..* |\n\n",
        "## Relationships\n\n",
        "| Name | Verb | Target | Multiplicity |\n",
        "|---|---|---|---|\n",
        "| child | contains | FR-007 | 1..* |\n",
    );
    let mut request = request(&fixture, markdown, "custom.md", None);
    request["module"]["mappings"] = json!(["typed-table", "relationships", "members"]);
    request["bodyExtraction"] = json!({
        "yield_pattern": { "match": {
            "members": {
                "from": "table_row",
                "under_section": "Aggregate Members",
                "assert": { "columns": ["Member", "Multiplicity"] }
            }
        }}
    });
    request["relationVocabulary"]["edgeTypes"]["contains"] = json!({
        "category": "dependency",
        "composite": false
    });
    request["relationVocabulary"]["allowedLinks"]["entity"]["contains"] = json!(["domain-object"]);

    let accepted = extract(&request, declared_core());
    assert_eq!(
        accepted["relations"].as_array().unwrap().len(),
        1,
        "{accepted:#}"
    );
    assert!(
        accepted["diagnostics"].as_array().unwrap().is_empty(),
        "{accepted:#}"
    );
    assert_eq!(accepted["relations"][0]["category"], "dependency");
    assert_eq!(accepted["relations"][0]["composite"], false);

    // The word `contains` and the target's entity role suggest a composite
    // edge, but the explicit module declaration controls both properties.
}

#[trace("FR-076-AC-11")]
// no bundle index: a lowering row's unchecked target carries the
// `no-bundle-index` advisory; a title and a row error are still refused.
#[test]
fn no_bundle_index_cases() {
    run(NO_BUNDLE_INDEX_CASES);
}

#[trace("FR-076-AC-24")]
#[test]
fn imported_target_without_artifact_index_is_retained_unchecked() {
    run(NO_IMPORTED_ARTIFACT_INDEX_CASES);
}

#[trace("FR-076-AC-12")]
// a section with prose and no block warns at the heading, not_applicable.
#[test]
fn no_block_cases() {
    run(NO_BLOCK_CASES);
}

#[trace("FR-076-AC-14")]
// no bundle index and a row error: the lowering row's advisory is dropped;
// only the error remains.
#[test]
fn no_bundle_index_mixed_rows() {
    run(MIXED_ROWS_CASES);
}

#[trace("FR-076-AC-15")]
// with no bundle package, a source identity qualifies targets; with neither,
// relationships are unavailable with `no-bundle-package`.
#[test]
fn bundle_package_from_source_identity_or_unavailable() {
    let file = cases();
    let core = declared_core();
    let md = format!(
        "{}| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n| overlay | references | FR-005 | 1..1 |\n",
        file["artifactHead"].as_str().unwrap()
    );
    let mut req = request(&file, &md, "case.md", None);
    req["bundle"]
        .as_object_mut()
        .unwrap()
        .insert("package".to_string(), json!(""));
    req["sourceIdentity"] = json!("ix://agent-ix/other-bundle/spec");
    let record = extract(&req, core);
    assert_eq!(
        record["relations"][0]["target"], "ix://agent-ix/other-bundle/FR-005",
        "{record:#}"
    );

    req.as_object_mut().unwrap().remove("sourceIdentity");
    let record = extract(&req, core);
    assert!(record.get("relations").is_none(), "{record:#}");
    assert_eq!(
        record["availability"]["relations"],
        json!({ "state": "unavailable", "reason": "no-bundle-package", "lossy": false })
    );
    let diagnostics = record["diagnostics"].as_array().unwrap();
    let advisories: Vec<&Value> = diagnostics
        .iter()
        .filter(|d| d["code"] == "semantic.relationships-no-bundle-package")
        .collect();
    assert_eq!(advisories.len(), 1, "{diagnostics:#?}");
    assert_eq!(advisories[0]["severity"], "advisory");
    assert_eq!(advisories[0]["reason"], "no-bundle-package");
    assert_eq!(advisories[0]["line"], 16);

    run(NO_BUNDLE_PACKAGE_CASES);
}

#[trace("FR-076-AC-9")]
// no token and no relationship table: no relations keys; declaration_record
// carries relations; a renamed verb keeps its registry category and
// composition (CON-2).
#[test]
fn record_compatibility_and_registry_authority() {
    let file = cases();
    let core = declared_core();
    let prose = format!(
        "{}- `overlay`: references FR-005\n",
        file["artifactHead"].as_str().unwrap()
    );
    let record = extract(
        &request(
            &file,
            &prose,
            "case.md",
            Some(&json!({ "mappings": ["typed-table"] })),
        ),
        core,
    );
    assert!(record.get("relations").is_none());
    assert!(record.get("relationSources").is_none());
    assert!(record["availability"].get("relations").is_none());

    let expected = mapping_json("relationships.expected.json");
    let md = mapping_text("relationships.md");
    let typed = extract_semantic_json(&request(&expected, &md, "relationships.md", None)).unwrap();
    assert_eq!(
        typed.declaration_record().unwrap()["relations"],
        expected["relations"]
    );

    // `contains` renamed to `holds` with the same registry entry: only the
    // verb changes; category and composite still come from the entry.
    let mut renamed = request(
        &expected,
        &md.replace("| contains |", "| holds |"),
        "relationships.md",
        None,
    );
    let vocabulary = &mut renamed["relationVocabulary"];
    let rename = |map: &mut Value| {
        let map = map.as_object_mut().unwrap();
        let value = map.remove("contains").unwrap();
        map.insert("holds".to_string(), value);
    };
    rename(&mut vocabulary["edgeTypes"]);
    rename(&mut vocabulary["allowedLinks"]["entity"]);
    let record = extract(&renamed, core);
    let mut want = expected["relations"].clone();
    want[1]["verb"] = json!("holds");
    assert_eq!(record["relations"], want);
}

/// A data schema whose top-level `keys` are `SemanticId[]`, with `relations`
/// when `relations` is set.
fn typed_schema(keys: &[&str], relations: bool) -> Value {
    let core = format!(
        "https://schemas.agent-ix.org/semantic-core/{}/",
        declared_core()
    );
    let mut properties = serde_json::Map::new();
    for key in keys {
        properties.insert(
            key.to_string(),
            json!({ "type": "array", "items": { "$ref": format!("{core}SemanticId.json") } }),
        );
    }
    if relations {
        properties.insert(
            "relations".to_string(),
            json!({ "type": "array", "items": { "$ref": format!("{core}RelationDecl.json") } }),
        );
    }
    json!({ "type": "object", "properties": properties })
}

/// The schema of each typed object type: `process` and `repository` are
/// typed-only, `aggregate_root` declares `relations` and `emits`.
fn schema_of(object_type: &str) -> Value {
    match object_type {
        "process" => typed_schema(&["emits"], false),
        "repository" => typed_schema(&["persists"], false),
        "aggregate_root" => typed_schema(&["emits"], true),
        "value_object" => typed_schema(&[], false),
        other => panic!("no schema for {other}"),
    }
}

const TYPED_PACKAGE: &str = "agent-ix/shop";

/// The FR-076 request for an artifact of `object_type` with `rows` under
/// `## Relationships` (the first row is line 12) and `frontmatter` lines
/// appended to its frontmatter, against an indexed shop bundle.
fn typed_request(object_type: &str, frontmatter: &str, rows: &str) -> Value {
    let md = format!(
        "---\nid: X-001\ntitle: Example\nobject: {object_type}\n{frontmatter}---\n# X-001: Example\n\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n{rows}"
    );
    json!({
        "markdown": md,
        "module": {
            "contractVersion": "1.0.0",
            "package": "agent-ix/spec-objects-business",
            "exports": [object_type],
            "mappings": ["relationships"],
        },
        "path": "x.md",
        "sourceIdentity": "ix://agent-ix/shop/spec",
        "bundle": {
            "package": TYPED_PACKAGE,
            "objects": [{ "id": "event-001", "names": ["event-001", "OrderPlaced"] }],
            "artifacts": [
                { "id": "event-001", "object": "event", "operations": [] },
                { "id": "aggregate-root-001", "object": "aggregate_root", "operations": [] },
                { "id": "entity-001", "object": "entity", "operations": [] },
            ],
        },
        "relationVocabulary": {
            "objectType": object_type,
            "edgeTypes": {
                "emits": { "category": "dataflow", "inverse": "emitted_by" },
                "persists": { "category": "dependency" },
                "references": { "category": "traceability" },
                "triggers": { "category": "behavioral" },
            },
            "roles": {},
            "allowedLinks": {
                "aggregate_root": { "emits": ["event"], "references": ["aggregate_root"] },
                "process": { "emits": ["event"], "triggers": ["process"] },
                "repository": { "persists": ["aggregate_root", "entity"] },
            },
        },
        "dataSchema": schema_of(object_type),
    })
}

/// Extract an FR-076 request, schema-checked against semantic-v1.
fn typed_extract(request: &Value) -> Value {
    extract(request, declared_core())
}

fn located_request(object_type: &str, frontmatter: &str, rows: &str) -> Value {
    let mut request = typed_request(object_type, frontmatter, rows);
    request["module"]["mappings"] = json!(["relationships", "located-relationships"]);
    request
}

fn located_extract(request: &Value) -> Value {
    extract(request, "0.5.0")
}

#[test]
#[trace("FR-076-AC-28")]
fn located_relationship_tables_require_an_owner() {
    let case: Value = serde_json::from_slice(include_bytes!(
        "../fixtures/corpus_cases/quire-825-unowned-relationships-table.json"
    ))
    .expect("regression fixture");
    let input = &case["input"];
    let expected = &case["expect"];
    let document = input["document"].as_str().expect("document");
    let line = expected["line"].as_u64().expect("header line");
    assert!(locus_holds(document, line, "header"));

    let manifest = input["manifest"].as_str().expect("manifest");
    let schemas = BTreeMap::from([(
        "schemas/ValueObject.json".to_string(),
        input["schema"].to_string(),
    )]);
    let registry = quire_rs::Registry::from_inline_parts(manifest.as_bytes(), &schemas)
        .expect("fixtures load");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let archetype = registry.archetype("value_object").expect("value object");
    let mut request = located_request("value_object", "", "");
    request["dataSchema"] = input["schema"].clone();
    request["relationVocabulary"]["allowedLinks"]["value_object"] =
        json!({ "references": ["enumeration"] });
    request["bundle"]["artifacts"]
        .as_array_mut()
        .expect("indexed artifacts")
        .push(json!({ "id": "enumeration-001", "object": "enumeration", "operations": [] }));
    for row in ["", input["row"].as_str().expect("authored row")] {
        let authored = format!("{document}{row}");
        let validation = quire_rs::validate_document_in_bundle(
            &registry,
            archetype,
            &authored,
            TYPED_PACKAGE,
            None,
        );
        assert_eq!(validation.errors.len(), 1, "{validation:#?}");
        let error = &validation.errors[0];
        assert_eq!(error.line, Some(line as usize));
        assert!(error
            .message
            .starts_with(expected["diagnostic"].as_str().unwrap()));
        assert!(
            error.message.contains("unexpected `relations`"),
            "{error:#?}"
        );

        request["markdown"] = json!(authored);
        let refused = located_extract(&request);
        let diagnostics = refused["diagnostics"].as_array().expect("diagnostics");
        assert_eq!(diagnostics.len(), 1, "{refused:#}");
        assert_eq!(diagnostics[0]["code"], expected["diagnostic"]);
        assert_eq!(diagnostics[0]["reason"], expected["reason"]);
        assert_eq!(diagnostics[0]["sourceSpan"]["startLine"], line);
        assert_eq!(diagnostics[0]["sourceSpan"]["endLine"], line);
        assert_eq!(refused["availability"]["relations"]["state"], "unavailable");
        assert!(refused.get("relations").is_none(), "{refused:#}");
    }

    request["markdown"] = input["document"].clone();
    request["bodyExtraction"] = input["locator"].clone();
    let owned = located_extract(&request);
    assert!(findings(&owned).is_empty(), "{owned:#}");
    assert_eq!(owned["availability"]["relations"]["state"], "available");
    assert_eq!(owned["relations"], json!([]));

    for (object, projection) in [
        ("process", "emits"),
        ("repository", "persists"),
        ("aggregate_root", "relations"),
    ] {
        let owned = located_extract(&located_request(object, "", ""));
        assert!(findings(&owned).is_empty(), "{owned:#}");
        assert_eq!(owned["availability"]["relations"]["state"], "available");
        assert_eq!(owned["relations"], json!([]));
        assert_eq!(owned["record"][projection], json!([]));
    }
    let mut aggregate = located_request("aggregate_root", "", "");
    aggregate["dataSchema"] = json!({
        "type": "object",
        "properties": { "members": { "type": "array", "readOnly": true } }
    });
    let owned = located_extract(&aggregate);
    assert!(findings(&owned).is_empty(), "{owned:#}");
    assert_eq!(owned["record"]["members"], json!([]));

    let legacy = typed_extract(&typed_request("value_object", "", ""));
    assert!(findings(&legacy).is_empty(), "{legacy:#}");
    assert_eq!(legacy["availability"]["relations"]["state"], "available");
    assert_eq!(legacy["relations"], json!([]));
    assert_eq!(legacy["relationSources"], json!([]));
}

#[test]
#[trace("FR-076-AC-25", "FR-081-AC-24")]
fn located_projection_refuses_effective_frontmatter_keys_at_their_nested_loci() {
    for key in ["members", "relations", "emits"] {
        for (rows, state) in [(Some(""), "available"), (None, "not_applicable")] {
            let mut request = located_request(
                "aggregate_root",
                "authored:\n  replacement: []\n  note: retained\n",
                rows.unwrap_or_default(),
            );
            if rows.is_none() {
                let markdown = request["markdown"].as_str().unwrap();
                request["markdown"] = json!(markdown.split("## Relationships").next().unwrap());
            }
            request["dataSchema"]["properties"]["members"] =
                json!({"type": "array", "readOnly": true});
            request["dataSchema"]["properties"]["note"] = json!({"type": "string"});
            request["bodyExtraction"] = json!({"yield_pattern": {"match": {
                (key): {"from": "frontmatter_field", "path": ["authored", "replacement"]},
                "note": {"from": "frontmatter_field", "path": ["authored", "note"]}
            }}});
            let record = located_extract(&request);
            assert_eq!(
                findings(&record),
                [(
                    "semantic.duplicate-authority".into(),
                    "frontmatter-key".into()
                )]
            );
            assert_eq!(record["diagnostics"][0]["line"], 6, "{record:#}");
            assert_eq!(record["diagnostics"][0]["sourceSpan"]["startLine"], 6);
            assert_eq!(record["diagnostics"][0]["sourceSpan"]["path"], "x.md");
            assert_eq!(record["availability"]["relations"]["state"], state);
            assert_eq!(
                record["relations"].as_array().map(Vec::len),
                rows.map(|_| 0)
            );
            assert_eq!(
                record["availability"]["recordKeys"][key]["state"],
                "unavailable"
            );
            assert!(record["record"].get(key).is_none());
            assert_eq!(record["record"]["note"], "retained");
        }
    }
}

#[test]
#[trace("FR-076-AC-27")]
fn located_publication_uses_the_exact_provider_bound_schema() {
    let extracted = located_extract(&located_request(
        "process",
        "",
        "| notify | emits | event-001 | 1 |",
    ));
    let publication = semantic_v1();
    let provider = relation_decl_gate("0.5.0");
    assert!(publication.is_valid(&extracted));
    for key in ["sourceMultiplicity", "multiplicity"] {
        for invalid in [
            json!({"lower": 2147483648_u64, "ordered": false, "unique": false}),
            json!({"lower": 0, "upper": 2147483648_u64, "ordered": false, "unique": false}),
            json!({"lower": 0, "ordered": false}),
            json!({"lower": 0, "unique": false}),
        ] {
            let mut corrupted = extracted.clone();
            corrupted["relations"][0][key] = invalid;
            assert!(
                !provider.is_valid(&corrupted["relations"][0]),
                "{corrupted:#}"
            );
            assert!(!publication.is_valid(&corrupted), "{corrupted:#}");
        }
    }
    let mut legacy = extracted.clone();
    legacy["formatVersion"] = json!(1);
    let row = legacy["relations"][0].as_object_mut().unwrap();
    for key in ["name", "sourceMultiplicity", "sourceSpan"] {
        row.remove(key);
    }
    row.insert("multiplicity".into(), json!({"lower": 2147483648_u64}));
    assert!(publication.is_valid(&legacy), "{legacy:#}");
}

#[test]
#[trace("FR-076-AC-25", "FR-076-AC-27")]
fn located_rows_survive_all_record_projections_and_graph_coexistence() {
    let rows = "| emits_one | emits | event-001 | 1 |\n| emits_two | emits | event-001 | 0..* |";
    for (schema, projected_relations, typed) in [
        (typed_schema(&[], true), Some(2), false),
        (typed_schema(&["emits"], false), None, true),
        (typed_schema(&["emits"], true), Some(0), true),
    ] {
        let mut request = located_request(
            "aggregate_root",
            "relationships:\n  - target: event-001\n    type: emits\n",
            rows,
        );
        request["dataSchema"] = schema;
        let record = located_extract(&request);
        assert_eq!(record["formatVersion"], 2);
        assert!(findings(&record).is_empty(), "{record:#}");
        assert!(record.get("relationSources").is_none());
        assert!(record.get("emits").is_none());
        let [first, second] = record["relations"].as_array().unwrap().as_slice() else {
            panic!("expected two complete located rows: {record:#}");
        };
        assert_eq!(first["name"], "emits_one");
        assert_eq!(second["name"], "emits_two");
        assert_eq!(first["category"], "dataflow");
        assert_eq!(first["composite"], false);
        assert_eq!(first["target"], second["target"]);
        assert_eq!(
            first["sourceSpan"]["endColumn"],
            rows.lines().next().unwrap().len() + 1
        );
        assert_eq!(
            first["sourceSpan"]["startLine"],
            first["sourceSpan"]["endLine"]
        );
        assert_eq!(first["sourceSpan"]["startColumn"], 1);
        assert!(
            first["sourceSpan"]["startLine"].as_u64().unwrap()
                < second["sourceSpan"]["startLine"].as_u64().unwrap()
        );
        assert_eq!(first["sourceSpan"]["path"], "x.md");
        assert!(!relation_decl_gate(declared_core()).is_valid(first));
        assert_eq!(
            record["record"]["relations"].as_array().map(Vec::len),
            projected_relations
        );
        let round_trip: quire_rs::semantic::SemanticExtraction =
            serde_json::from_value(record.clone()).unwrap();
        assert_eq!(round_trip.declaration_record().unwrap(), record["record"]);
        assert_eq!(serde_json::to_value(round_trip).unwrap(), record);
        if projected_relations == Some(2) {
            assert_eq!(record["record"]["relations"], record["relations"]);
        }
        if typed {
            assert_eq!(
                record["record"]["emits"],
                json!([identity("event-001"), identity("event-001")])
            );
        }
    }
    let mut typed_only = located_request("process", "", "| notify | emits | event-001 | 1 |");
    typed_only["module"]["mappings"] = json!(["relationships"]);
    let old = typed_extract(&typed_only);
    assert_eq!(old["formatVersion"], 1);
    assert_eq!(old["relationSources"][0]["name"], "notify");
    let duplicate = located_extract(&located_request(
        "process",
        "emits: [event-001]\n",
        "| notify | emits | event-001 | 1 |",
    ));
    assert_eq!(
        findings(&duplicate),
        [(
            "semantic.duplicate-authority".into(),
            "frontmatter-key".into()
        )]
    );
    assert_eq!(duplicate["relations"][0]["name"], "notify");
    assert_eq!(duplicate["availability"]["relations"]["state"], "available");
    assert_eq!(
        duplicate["availability"]["recordKeys"]["emits"]["state"],
        "unavailable"
    );
    assert!(duplicate["record"].get("emits").is_none());
    let mut graph_only = located_request(
        "aggregate_root",
        "relationships:\n  - target: event-001\n    type: emits\n",
        "",
    );
    let markdown = graph_only["markdown"].as_str().unwrap();
    graph_only["markdown"] = json!(markdown.split("## Relationships").next().unwrap());
    let graph_only = located_extract(&graph_only);
    assert!(graph_only.get("relations").is_none());
    assert!(findings(&graph_only).is_empty());
    let repeated = located_extract(&located_request(
        "process",
        "",
        "| notify | emits | event-001 | 1 |\n| notify | emits | event-001 | 1 |",
    ));
    assert_eq!(
        findings(&repeated),
        [(
            "semantic.duplicate-model-entry".into(),
            "duplicate-name".into()
        )]
    );
    assert!(!relation_decl_gate("0.5.0").is_valid(&json!({
        "target": identity("event-001"),
        "verb": "emits",
        "category": "dataflow",
        "composite": false,
        "multiplicity": {"lower": 1, "upper": 1, "ordered": false, "unique": false}
    })));
}

#[test]
#[trace("FR-076-AC-26")]
fn located_bounds_are_independent_and_report_the_first_bad_cell() {
    let five_columns = |row: &str| {
        let mut request = located_request("process", "", row);
        let markdown = request["markdown"].as_str().unwrap().replace(
            "| Name | Verb | Target | Multiplicity |\n|---|---|---|---|",
            "| Name | Verb | Target | Multiplicity | Source Multiplicity |\n|---|---|---|---|---|",
        );
        request["markdown"] = json!(markdown);
        request
    };
    let unbounded = json!({"lower": 0, "ordered": false, "unique": false});
    let implicit = located_extract(&located_request(
        "process",
        "",
        "| notify | emits | event-001 | 1 |",
    ));
    let blank = located_extract(&five_columns("| notify | emits | event-001 | 1 | |"));
    assert_eq!(implicit["relations"][0]["sourceMultiplicity"], unbounded);
    assert_eq!(blank["relations"][0]["sourceMultiplicity"], unbounded);
    let explicit = located_extract(&five_columns(
        "| notify | emits | event-001 | 1..* | 2..4 |",
    ));
    assert_eq!(explicit["relations"][0]["sourceMultiplicity"]["lower"], 2);
    assert_eq!(explicit["relations"][0]["sourceMultiplicity"]["upper"], 4);
    assert_eq!(explicit["relations"][0]["multiplicity"]["lower"], 1);
    assert!(explicit["relations"][0]["multiplicity"]
        .get("upper")
        .is_none());
    let mut misordered = five_columns("| notify | emits | event-001 | 1 | 2..4 |");
    let markdown = misordered["markdown"].as_str().unwrap();
    misordered["markdown"] = json!(markdown.replace(
        "Multiplicity | Source Multiplicity",
        "Source Multiplicity | Multiplicity"
    ));
    let misordered = located_extract(&misordered);
    assert_eq!(
        findings(&misordered),
        [(
            "semantic.feature-not-extractable".into(),
            "relationships".into()
        )]
    );
    for (target, source, reason, column) in [
        ("5..2", "one", "multiplicity", "Multiplicity"),
        ("", "0..*", "multiplicity", "Multiplicity"),
        ("1", "5..2", "source-multiplicity", "Source Multiplicity"),
        ("1", "one", "source-multiplicity", "Source Multiplicity"),
        (
            "1",
            "2147483648",
            "source-multiplicity",
            "Source Multiplicity",
        ),
    ] {
        let request = five_columns(&format!(
            "| notify | emits | event-001 | {target} | {source} |"
        ));
        let record = located_extract(&request);
        let [diagnostic] = record["diagnostics"].as_array().unwrap().as_slice() else {
            panic!("expected one diagnostic: {record:#}");
        };
        assert_eq!(diagnostic["reason"], reason);
        assert_eq!(diagnostic["line"], 12);
        assert!(diagnostic["message"].as_str().unwrap().contains(column));
        assert!(record.get("relations").is_none());
    }
}

#[test]
#[trace("FR-081-AC-24")]
fn located_members_follow_composite_rows_and_separate_role_refusals() {
    let rows = "| contains | contains | entity-001 | 1..* |\n| see | references | aggregate-root-001 | 0..1 |";
    let mut request = located_request("aggregate_root", "", rows);
    request["dataSchema"]["properties"]["members"] = json!({
        "readOnly": true,
        "type": "array",
        "items": {"$ref":"https://schemas.agent-ix.org/semantic-core/0.5.0/RelationDecl.json"}
    });
    request["relationVocabulary"]["edgeTypes"]["contains"] =
        json!({"category":"structural", "composite":true});
    request["relationVocabulary"]["allowedLinks"]["aggregate_root"]["contains"] = json!(["entity"]);
    request["relationVocabulary"]["roles"]["entity"] = json!(["aggregate-member"]);
    request["constructReferences"] = json!({"members":["aggregate-member"]});

    let control = located_extract(&request);
    assert!(findings(&control).is_empty(), "{control:#}");
    assert_eq!(
        control["record"]["members"],
        json!([control["relations"][0]])
    );
    assert_eq!(control["relations"].as_array().unwrap().len(), 2);

    let mut obsolete = request.clone();
    let markdown = obsolete["markdown"].as_str().unwrap();
    obsolete["markdown"] = json!(format!(
        "{markdown}\n\n## Members\n\n| Member | Multiplicity |\n|---|---|\n| entity-001 | 1 |"
    ));
    let record = located_extract(&obsolete);
    assert_eq!(
        findings(&record),
        [(
            "semantic.feature-not-extractable".into(),
            "aggregate-members-table".into()
        )]
    );
    assert_eq!(record["diagnostics"][0]["line"], 17);
    assert_eq!(record["relations"], control["relations"]);
    assert_eq!(record["record"]["members"], control["record"]["members"]);

    let mut authored = request.clone();
    let markdown = authored["markdown"].as_str().unwrap();
    authored["markdown"] =
        json!(markdown.replace("title: Example\n", "title: Example\nmembers: []\n"));
    let record = located_extract(&authored);
    assert_eq!(
        findings(&record),
        [(
            "semantic.duplicate-authority".into(),
            "frontmatter-key".into()
        )]
    );
    assert_eq!(record["availability"]["relations"]["state"], "available");
    assert_eq!(
        record["availability"]["recordKeys"]["members"]["state"],
        "unavailable"
    );
    assert!(record["record"].get("members").is_none());

    request["relationVocabulary"]["roles"]["entity"] = json!([]);
    let record = located_extract(&request);
    assert_eq!(
        findings(&record),
        [(
            "semantic.invalid-model-cell".into(),
            "aggregate-member-role".into()
        )]
    );
    assert_eq!(
        record["diagnostics"][0]["sourceSpan"],
        control["relations"][0]["sourceSpan"]
    );
    assert!(record["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .contains("aggregate-member"));
    assert_eq!(
        record["availability"]["recordKeys"]["members"]["state"],
        "unavailable"
    );
    assert_eq!(record["availability"]["relations"]["state"], "available");
    assert_eq!(record["relations"], control["relations"]);
    assert!(record["record"].get("members").is_none());
}

fn identity(id: &str) -> String {
    format!("ix://{TYPED_PACKAGE}/{id}")
}

/// The `code`/`reason` of every diagnostic of `record`.
fn findings(record: &Value) -> Vec<(String, String)> {
    record["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["code"].as_str().unwrap().to_string(),
                d["reason"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

#[trace("FR-076-AC-16", "FR-076-CON-3")]
// Rows whose verb is a typed relation key of the data schema lower into that
// key as SemanticIds; a typed-only type carries no `relations`.
#[test]
fn typed_relation_keys_lower_from_rows() {
    let record = typed_extract(&typed_request(
        "process",
        "",
        "| done | emits | event-001 | 0..1 |\n",
    ));
    assert_eq!(
        record["emits"],
        json!([identity("event-001")]),
        "{record:#}"
    );
    assert!(record.get("relations").is_none(), "{record:#}");
    assert_eq!(record["availability"]["relations"]["state"], "available");
    let sources = record["relationSources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["name"], "done");
    assert_eq!(sources[0]["verb"], "emits");
    assert_eq!(sources[0]["target"], "event-001");
    assert_eq!(sources[0]["multiplicity"], "0..1");
    assert_eq!(sources[0]["sourceSpan"]["startLine"], 12);

    let record = typed_extract(&typed_request(
        "repository",
        "",
        "| orders | persists | aggregate-root-001 | 0..* |\n",
    ));
    assert_eq!(
        record["persists"],
        json!([identity("aggregate-root-001")]),
        "{record:#}"
    );
    assert!(record.get("relations").is_none());

    let mut two_events = typed_request(
        "aggregate_root",
        "",
        "| shipped | emits | event-002 | 0..* |\n| placed | emits | ix://agent-ix/shop/event-001 | 0..* |\n",
    );
    two_events["bundle"]["artifacts"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": "event-002", "object": "event", "operations": [] }));
    let record = typed_extract(&two_events);
    assert_eq!(
        record["emits"],
        json!([identity("event-002"), identity("event-001")]),
        "{record:#}"
    );
    for value in record["emits"].as_array().unwrap() {
        assert!(value.as_str().unwrap().starts_with("ix://"), "{value}");
    }
}

#[trace("FR-076-AC-17")]
// A typed row is refused for exactly the FR-076 reasons, plus a verb that is
// no typed key on a typed-only type; an error leaves no typed key.
#[test]
fn typed_rows_keep_the_relationship_refusals() {
    for (row, reason) in [
        ("| x | emits | nope | 1 |\n", "target-not-id"),
        ("| x | emits | OrderPlaced | 1 |\n", "target-not-id"),
        ("| x | emits | entity-001 | 1 |\n", "target-not-allowed"),
        ("| x | triggers | event-001 | 1 |\n", "verb-not-typed-key"),
        ("| x | emitted_by | event-001 | 1 |\n", "inverse-verb"),
    ] {
        let record = typed_extract(&typed_request("process", "", row));
        assert_eq!(
            findings(&record),
            [(
                "semantic.invalid-model-cell".to_string(),
                reason.to_string()
            )],
            "{row}"
        );
        assert_eq!(record["availability"]["relations"]["state"], "unavailable");
        for key in ["emits", "relations", "relationSources"] {
            assert!(record.get(key).is_none(), "{row}: {key}\n{record:#}");
        }
    }
    let record = typed_extract(&typed_request(
        "process",
        "",
        "| x | emits | event-001 | 1 |\n",
    ));
    assert!(findings(&record).is_empty(), "{record:#}");
}

#[trace("FR-076-AC-18")]
// A header-only table on a typed-only type yields the empty typed key; a type
// declaring `relations` and a typed key keeps `relationSources` aligned with
// `relations`.
#[test]
fn typed_keys_beside_relations() {
    let record = typed_extract(&typed_request("process", "", ""));
    assert_eq!(record["availability"]["relations"]["state"], "available");
    assert_eq!(record["emits"], json!([]), "{record:#}");
    assert!(record.get("relations").is_none());
    assert!(record.get("relationSources").is_none());

    let record = typed_extract(&typed_request(
        "aggregate_root",
        "",
        "| placed | emits | event-001 | 0..* |\n| parent | references | aggregate-root-001 | 0..1 |\n",
    ));
    assert_eq!(
        record["emits"],
        json!([identity("event-001")]),
        "{record:#}"
    );
    let relations = record["relations"].as_array().unwrap();
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0]["verb"], "references");
    let sources = record["relationSources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["name"], "parent");
    assert!(sources[0].get("verb").is_none(), "{record:#}");
}

#[trace("FR-076-AC-19", "FR-076-CON-4")]
// A typed key in frontmatter is a second declaration site: refused at line 1,
// and never read into the key.
#[test]
fn frontmatter_typed_key_is_duplicate_authority() {
    let record = typed_extract(&typed_request(
        "repository",
        "persists: [aggregate-root-001]\n",
        "| orders | persists | entity-001 | 0..* |\n",
    ));
    let duplicate: Vec<&Value> = record["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "semantic.duplicate-authority")
        .collect();
    assert_eq!(duplicate.len(), 1, "{record:#}");
    assert_eq!(duplicate[0]["reason"], "frontmatter-key");
    assert_eq!(duplicate[0]["line"], 1);
    assert_eq!(duplicate[0]["severity"], "error");
    assert!(record.get("persists").is_none(), "{record:#}");
    assert!(!record.to_string().contains(&identity("aggregate-root-001")));

    let record = typed_extract(&typed_request(
        "repository",
        "",
        "| orders | persists | entity-001 | 0..* |\n",
    ));
    assert!(findings(&record).is_empty(), "{record:#}");
    assert_eq!(record["persists"], json!([identity("entity-001")]));
}

#[trace("FR-076-AC-20")]
// No bundle index lowers a typed row unchecked with the advisory; one
// declaration has one identity across a model reference item and a typed
// row; a title stays `target-not-id`; a type without typed keys is unchanged.
#[test]
fn typed_rows_share_identity_and_index_states() {
    let mut unindexed = typed_request("process", "", "| done | emits | event-001 | 1 |\n");
    unindexed["bundle"]
        .as_object_mut()
        .unwrap()
        .remove("artifacts");
    let record = typed_extract(&unindexed);
    assert_eq!(
        record["emits"],
        json!([identity("event-001")]),
        "{record:#}"
    );
    assert_eq!(
        findings(&record),
        [(
            "semantic.unresolved-target".to_string(),
            "no-bundle-index".to_string()
        )]
    );
    assert_eq!(record["availability"]["relations"]["state"], "available");

    // One declaration, one identity: a step `Emits` item by title and a
    // typed row by id.
    let mut both = typed_request("process", "", "| done | emits | event-001 | 1 |\n");
    let md = both["markdown"].as_str().unwrap().to_string()
        + "\n## Steps\n\n| Step | Kind | Consumes | Emits | Description |\n|---|---|---|---|---|\n| place | command | | OrderPlaced | |\n";
    both["markdown"] = json!(md);
    both["bodyExtraction"] = json!({ "yield_pattern": { "match": { "steps": {
        "from": "table_row", "under_section": "Steps",
        "assert": { "columns": ["Step", "Kind", "Consumes", "Emits", "Description"] }
    } } } });
    let record = typed_extract(&both);
    assert_eq!(
        record["model"]["steps"][0]["emits"][0], record["emits"][0],
        "{record:#}"
    );
    assert_eq!(record["emits"][0], identity("event-001"));

    let record = typed_extract(&typed_request(
        "process",
        "",
        "| x | emits | OrderPlaced | 1 |\n",
    ));
    assert_eq!(
        findings(&record),
        [(
            "semantic.invalid-model-cell".to_string(),
            "target-not-id".to_string()
        )]
    );

    // A schema with no typed key reads every row as before.
    let mut untyped = typed_request(
        "aggregate_root",
        "",
        "| placed | emits | event-001 | 0..* |\n",
    );
    untyped["dataSchema"] = typed_schema(&[], true);
    let with_schema = serde_json::to_string(&extract_semantic_json(&untyped).unwrap()).unwrap();
    untyped.as_object_mut().unwrap().remove("dataSchema");
    let without = serde_json::to_string(&extract_semantic_json(&untyped).unwrap()).unwrap();
    assert_eq!(with_schema, without);
    assert!(with_schema.contains("\"relations\""), "{with_schema}");

    // A schema with neither a typed key nor `relations` reads every row as
    // before, too: the AC-1 fixture under `{ type: object }` is unchanged.
    let fixture = mapping_json("relationships.expected.json");
    let md = mapping_text("relationships.md");
    let mut plain = request(&fixture, &md, "relationships.md", None);
    let before = serde_json::to_string(&extract_semantic_json(&plain).unwrap()).unwrap();
    plain["dataSchema"] = json!({ "type": "object" });
    let after = serde_json::to_string(&extract_semantic_json(&plain).unwrap()).unwrap();
    assert_eq!(before, after);
    let record: Value = serde_json::from_str(&after).unwrap();
    assert_eq!(record["relations"], fixture["relations"]);
    assert_eq!(record["relationSources"], fixture["relationSources"]);
    assert_eq!(record["diagnostics"], fixture["diagnostics"]);
}

#[trace("FR-076-AC-22")]
#[test]
fn entry_error_reasons_are_stated_by_locus() {
    for name in ["relationships-cases.json", "operations-cases.json"] {
        for case in mapping_json(name)["cases"].as_array().unwrap() {
            for (kind, availability) in case["availability"].as_object().into_iter().flatten() {
                let reason = availability["reason"].as_str().unwrap_or_default();
                assert!(
                    !reason.starts_with("entry-errors"),
                    "{name} {}: {kind} states a string entry-errors reason",
                    case["id"]
                );
            }
        }
    }
    let two_rows = cases()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["availability"]["relations"]["reasonLoci"] == json!(["row", "second-row"]))
        .expect("a case with two erroring rows")
        .clone();
    run(&[two_rows["id"].as_str().unwrap()]);
}

#[trace("FR-076-AC-22")]
#[test]
#[should_panic(expected = "reason lines")]
fn reason_lines_differing_from_resolved_loci_fail() {
    let got = json!({ "state": "unavailable", "reason": "entry-errors: lines 20", "lossy": false });
    let want = json!({ "state": "unavailable", "reasonLoci": ["second-row"], "lossy": false });
    let diagnostics = [json!({ "locus": "second-row", "line": 21 })];
    assert_reason_loci("synthetic", &got, &want, &diagnostics);
}
fn filament_relationship_request() -> serde_json::Value {
    let markdown = concat!(
        "---\nid: FR-006\nobject: source_entity\n---\n",
        "## Relationships\n\n",
        "| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n",
        "| member | contains | FR-007 | 1..* |\n",
    );
    json!({
        "projectId": "p", "documentId": "d", "relPath": "spec/FR-006.md",
        "org": "agent-ix", "repoName": "widgets", "markdown": markdown,
        "edgeTypes": { "contains": {"category": "structural", "inverse": "part_of", "composite": true} },
        "objectTypes": [
            {"name": "source_entity", "schema": {"type": "object"},
             "allowed_links": {"contains": ["domain-object"]},
             "semantic": {"contractVersion": "1.0.0", "package": "agent-ix/objects", "mappings": ["relationships"]}},
            {"name": "target_entity", "roles": ["domain-object"]}
        ],
        "semanticBundle": {"artifacts": [{"id": "FR-007", "object": "target_entity", "operations": []}]}
    })
}

fn filament_relationship_record(request: serde_json::Value) -> serde_json::Value {
    let result = quire_rs::extract_filament_core(serde_json::from_value(request).unwrap());
    let node = result
        .nodes
        .iter()
        .find(|node| node.object_type == "source_entity")
        .unwrap_or_else(|| panic!("{result:?}"));
    let data: serde_json::Value = serde_json::from_str(&node.data_json).unwrap();
    let record = data["semantic"].clone();
    assert!(record.is_object(), "{data:#}");
    record
}

#[trace("FR-076-AC-29", "FR-045-AC-8")]
#[test]
fn filament_relationship_snapshot_lowers_with_vocab_and_preserves_absence() {
    let request = filament_relationship_request();
    let record = filament_relationship_record(request.clone());
    assert_eq!(
        record["availability"]["relations"]["state"], "available",
        "{record:#}"
    );
    assert_eq!(record["relations"].as_array().unwrap().len(), 1);
    let relation = &record["relations"][0];
    assert_eq!(relation["target"], "ix://agent-ix/widgets/FR-007");
    assert_eq!(relation["category"], "structural");
    assert_eq!(relation["composite"], true);
    assert!(
        record["diagnostics"].as_array().unwrap().is_empty(),
        "{record:#}"
    );

    let mut without = request.clone();
    without.as_object_mut().unwrap().remove("edgeTypes");
    let legacy = filament_relationship_record(without);
    assert_eq!(
        legacy["availability"]["relations"]["reason"],
        "no-relation-vocabulary"
    );
    assert_eq!(
        legacy["diagnostics"][0]["code"],
        "semantic.relationships-no-vocabulary"
    );
    assert!(legacy.get("relations").is_none());
    let mut null = request;
    null["edgeTypes"] = serde_json::Value::Null;
    assert_eq!(filament_relationship_record(null.clone()), legacy);

    null["markdown"] = json!(null["markdown"]
        .as_str()
        .unwrap()
        .replace("Multiplicity", "Wrong column"));
    let shape_error = filament_relationship_record(null);
    assert!(shape_error.get("relations").is_none(), "{shape_error:#}");
    assert_eq!(shape_error["diagnostics"][0]["reason"], "relationships");
}

#[trace("FR-076-AC-29")]
#[test]
fn filament_relationship_snapshot_uses_registered_verbs_and_winning_type_rules() {
    let request = filament_relationship_request();
    let mut cases = Vec::new();
    let mut empty = request.clone();
    empty["edgeTypes"] = json!({});
    cases.push((empty, "unknown-verb"));
    let mut inverse = request.clone();
    inverse["markdown"] = json!(inverse["markdown"]
        .as_str()
        .unwrap()
        .replace("contains", "part_of"));
    cases.push((inverse, "inverse-verb"));
    let mut absent_links = request.clone();
    absent_links["objectTypes"][0]
        .as_object_mut()
        .unwrap()
        .remove("allowed_links");
    cases.push((absent_links, "verb-not-allowed"));
    let mut malformed_links = request.clone();
    malformed_links["objectTypes"][0]["allowed_links"] = json!({"contains": "*"});
    cases.push((malformed_links, "verb-not-allowed"));
    let mut duplicate = request.clone();
    duplicate["objectTypes"][1]
        .as_object_mut()
        .unwrap()
        .remove("roles");
    duplicate["objectTypes"]
        .as_array_mut()
        .unwrap()
        .push(request["objectTypes"][1].clone());
    cases.push((duplicate, "target-not-allowed"));
    let mut refused = request.clone();
    refused["objectTypes"][1]["semantic"] =
        json!({"contractVersion": "2.0.0", "package": "agent-ix/objects"});
    cases.push((refused, "target-not-allowed"));

    for (request, reason) in cases {
        let record = filament_relationship_record(request);
        assert_eq!(record["diagnostics"][0]["reason"], reason, "{record:#}");
        assert_eq!(record["availability"]["relations"]["state"], "unavailable");
        assert!(record.get("relations").is_none());
    }

    for allowed in ["target_entity", "*"] {
        let mut no_roles = request.clone();
        no_roles["objectTypes"][1]
            .as_object_mut()
            .unwrap()
            .remove("roles");
        no_roles["objectTypes"][0]["allowed_links"]["contains"] = json!([allowed]);
        let record = filament_relationship_record(no_roles);
        assert_eq!(
            record["availability"]["relations"]["state"], "available",
            "{record:#}"
        );
        assert_eq!(record["relations"][0]["verb"], "contains");
    }
}

#[trace("FR-045-AC-8")]
#[test]
fn filament_relationship_snapshot_rejects_malformed_vocabulary_fields() {
    let request = filament_relationship_request();
    for entry in [
        json!({"category": 5}),
        json!({"category": "structural", "description": "invalid"}),
    ] {
        let mut invalid = request.clone();
        invalid["edgeTypes"]["contains"] = entry;
        assert!(serde_json::from_value::<quire_rs::FilamentExtractionInput>(invalid).is_err());
    }
    let mut invalid = request;
    invalid["objectTypes"][1]["roles"] = json!([7]);
    assert!(serde_json::from_value::<quire_rs::FilamentExtractionInput>(invalid).is_err());
}
