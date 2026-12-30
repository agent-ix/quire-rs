//! FR-070 typed Properties extraction (TC-1610..TC-1618, TC-1621, TC-1647).
//! Plan-003 Task-018. Oracles: the golden fixtures in the `quire-fixtures`
//! crate (PLAT-901) and the `semantic_bundle` index.

use std::path::PathBuf;

use ix_trace_rs::trace;
use proptest::prelude::*;
use quire_rs::semantic::{
    compile_module_schema, extract_fields, AvailabilityState, BundleEntry, BundleIndex, FieldsForm,
    SemanticContext, SemanticSeverity,
};
use quire_rs::Registry;
use serde_json::{json, Value};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn mapping(name: &str) -> String {
    quire_fixtures::mapping_fixture(name)
}

fn mapping_json(name: &str) -> Value {
    serde_json::from_str(&mapping(name)).unwrap()
}

fn bundle() -> BundleIndex {
    serde_json::from_value(crate::semantic_bundle::config_bundle()).unwrap()
}

fn context(path: &str, bundle: BundleIndex) -> SemanticContext {
    let registry = Registry::load_module(&quire_fixtures::module_ok_dir()).unwrap();
    let module = registry
        .semantic_module("spec-objects-fixture")
        .unwrap()
        .clone();
    SemanticContext::new(module, path, bundle)
}

fn field_decl_gate() -> jsonschema::Validator {
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/agent-ix/quire-rs/0.3.0/Gate.json",
        "$ref": format!("https://schemas.agent-ix.org/semantic-core/{}/FieldDecl.json", quire_rs::semantic::embedded::embedded_semantic_core_version())
    });
    compile_module_schema(
        &schema,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/quire-rs/",
    )
    .unwrap()
}

fn fields_json(outcome: &quire_rs::semantic::FieldsOutcome) -> Value {
    serde_json::to_value(outcome.fields.as_ref().expect("fields available")).unwrap()
}

#[trace("FR-070-AC-1")]
// the golden table extracts to the normalized FieldDecl[] and validates.
#[test]
fn golden_table_extracts_to_expected_fields() {
    let outcome = extract_fields(
        &mapping("config-version.table.md"),
        &context("config-version.table.md", bundle()),
    );
    assert_eq!(
        outcome.availability.state,
        AvailabilityState::Available,
        "{:?}",
        outcome.diagnostics
    );
    assert_eq!(outcome.form, Some(FieldsForm::Table));
    assert_eq!(
        fields_json(&outcome),
        mapping_json("config-version.expected.json")["fields"]
    );
    let gate = field_decl_gate();
    for field in outcome.fields.as_ref().unwrap() {
        assert!(
            gate.is_valid(&serde_json::to_value(field).unwrap()),
            "{field:?}"
        );
    }
    assert!(!outcome.availability.lossy);
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
}

#[trace("FR-070-AC-2")]
// the fence form yields the identical normalized array.
#[test]
fn golden_fence_extracts_to_identical_fields() {
    let table = extract_fields(
        &mapping("config-version.table.md"),
        &context("config-version.table.md", bundle()),
    );
    let fence = extract_fields(
        &mapping("config-version.fence.md"),
        &context("config-version.fence.md", bundle()),
    );
    assert_eq!(
        fence.availability.state,
        AvailabilityState::Available,
        "{:?}",
        fence.diagnostics
    );
    assert_eq!(fence.form, Some(FieldsForm::Fence));
    assert_eq!(fields_json(&fence), fields_json(&table));
    assert_eq!(
        serde_json::to_string(&fence.fields).unwrap(),
        serde_json::to_string(&table.fields).unwrap(),
        "byte-identical normalized form"
    );
}

fn artifact(properties_body: &str) -> String {
    format!(
        "---\nid: FR-900\ntitle: Thing\nobject: entity\n---\n# FR-900: Thing\n\n## Properties\n\n{properties_body}\n\n## Notes\n\nprose\n"
    )
}

#[trace("FR-070-AC-3")]
// both forms, typed-then-legacy, and duplicate headings.
#[test]
fn both_forms_and_duplicate_sections_are_refused() {
    let both = extract_fields(
        &mapping("both-forms.md"),
        &context("both-forms.md", bundle()),
    );
    assert_eq!(both.availability.state, AvailabilityState::Unavailable);
    assert_eq!(both.availability.reason.as_deref(), Some("both-forms"));
    assert!(both.fields.is_none());
    let expected = mapping_json("both-forms.expected.json");
    let d = &both.diagnostics[0];
    assert_eq!(d.code, "semantic.properties-both-forms");
    assert_eq!(
        d.line,
        expected["expectedDiagnostic"]["line"]
            .as_u64()
            .map(|l| l as usize)
    );

    let mixed = artifact(
        "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| id | UUID | 1 | identity |\n\n- name: str — display name\n",
    );
    let out = extract_fields(&mixed, &context("mixed.md", bundle()));
    assert_eq!(out.availability.reason.as_deref(), Some("both-forms"));
    assert_eq!(out.diagnostics[0].code, "semantic.properties-both-forms");
    assert_eq!(out.diagnostics[0].line, Some(14), "the list's line");

    let twice = format!(
        "{}\n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n",
        artifact("| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n")
    );
    let out = extract_fields(&twice, &context("twice.md", bundle()));
    assert_eq!(
        out.availability.reason.as_deref(),
        Some("duplicate-section")
    );
    assert_eq!(out.diagnostics[0].code, "semantic.duplicate-section");
}

/// Run one `cell-cases.json` case through a one-row table.
fn run_cell_case(case: &Value) -> (quire_rs::semantic::FieldsOutcome, usize) {
    let cell = &case["cell"];
    let type_cell = cell["Type"].as_str().unwrap_or("String");
    let mult = cell["Multiplicity"].as_str().unwrap_or("1");
    let cons = cell["Constraints"].as_str().unwrap_or("");
    let markdown = artifact(&format!(
        "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| f | {type_cell} | {mult} | {} |",
        cons.replace('|', "\\|")
    ));
    let mut index = bundle();
    if let Some(b) = case.get("bundle") {
        index = BundleIndex {
            package: "agent-ix/config-service".into(),
            ..BundleIndex::default()
        };
        for o in b["objects"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            index.objects.push(BundleEntry {
                id: o["id"].as_str().unwrap().into(),
                names: vec![o["title"].as_str().unwrap().into()],
            });
        }
        for e in b["enumerations"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            index.enumerations.push(BundleEntry {
                id: e["id"].as_str().unwrap().into(),
                names: vec![e["title"].as_str().unwrap().into()],
            });
        }
    }
    if let Some(imports) = case.get("imports").and_then(Value::as_object) {
        for (package, spec) in imports {
            let exports = spec["exports"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            index.imports.insert(package.clone(), exports);
        }
    }
    let row_line = 12;
    (
        extract_fields(&markdown, &context("cell.md", index)),
        row_line,
    )
}

fn assert_case_diagnostics(
    id: &str,
    outcome: &quire_rs::semantic::FieldsOutcome,
    expected: &[Value],
    row_line: usize,
) {
    for d in expected {
        let code = d["code"].as_str().unwrap();
        let severity = match d["severity"].as_str().unwrap() {
            "advisory" => SemanticSeverity::Advisory,
            "warning" => SemanticSeverity::Warning,
            _ => SemanticSeverity::Error,
        };
        let line = match d["locus"].as_str().unwrap() {
            "row" => row_line,
            "fence-line" => row_line,
            other => panic!("{id}: locus {other}"),
        };
        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|x| x.code == code && x.severity == severity && x.line == Some(line)),
            "{id}: expected {code} {severity:?} at {line}, got {:?}",
            outcome.diagnostics
        );
    }
}

fn cell_cases(prefix: &str) -> Vec<Value> {
    mapping_json("cell-cases.json")["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["id"].as_str().unwrap().starts_with(prefix))
        .cloned()
        .collect()
}

#[trace("FR-070-AC-4")]
// every Type case, plus ambiguity, empty index, and non-identifier tokens.
#[test]
fn type_cells() {
    let cases = cell_cases("type-");
    assert!(cases.len() >= 7);
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let (outcome, row) = run_cell_case(case);
        if let Some(expected) = case.get("expected") {
            let fields = outcome
                .fields
                .as_ref()
                .unwrap_or_else(|| panic!("{id}: {:?}", outcome.diagnostics));
            let t = serde_json::to_value(&fields[0].type_ref).unwrap();
            for (k, v) in expected.as_object().unwrap() {
                assert_eq!(&t[k], v, "{id}: {k}");
            }
        }
        if let Some(diags) = case.get("diagnostics") {
            assert_case_diagnostics(id, &outcome, diags.as_array().unwrap(), row);
            if diags
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["severity"] == "error")
            {
                assert!(
                    outcome.fields.is_none(),
                    "{id}: an error yields no partial array"
                );
            }
        }
    }
    // The unresolved placeholder is lossy and carries its reason.
    let (outcome, _) = run_cell_case(&json!({ "id": "x", "cell": { "Type": "Mystery" } }));
    assert!(outcome.availability.lossy);
    assert_eq!(
        outcome.diagnostics[0].reason.as_deref(),
        Some("unknown-token")
    );
    // Empty index: explicit reason.
    let out = extract_fields(
        &artifact(
            "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| f | ConfigVersion | 1 | |",
        ),
        &context("e.md", BundleIndex::default()),
    );
    assert_eq!(
        out.diagnostics[0].reason.as_deref(),
        Some("no-bundle-index")
    );
    assert_eq!(
        out.fields.as_ref().unwrap()[0].type_ref.target.as_str(),
        "ix://agent-ix/spec-objects-fixture/unresolved/ConfigVersion"
    );
    // Two names: ambiguous.
    let mut index = bundle();
    index.objects.push(BundleEntry {
        id: "FR-099".into(),
        names: vec!["ConfigVersion".into()],
    });
    let out = extract_fields(
        &artifact(
            "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| f | ConfigVersion | 1 | |",
        ),
        &context("a.md", index),
    );
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.ambiguous-type"
                && d.message.contains("FR-006")
                && d.message.contains("FR-099")),
        "{:?}",
        out.diagnostics
    );
    // Not an identifier.
    let out = extract_fields(
        &artifact(
            "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| f | Config-Version | 1 | |",
        ),
        &context("i.md", bundle()),
    );
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.invalid-type-token"),
        "{:?}",
        out.diagnostics
    );
    assert!(out.fields.is_none());
}

#[trace("FR-070-AC-5")]
// every Multiplicity case plus the boundary set.
#[test]
fn multiplicity_cells() {
    for case in cell_cases("mult-") {
        let id = case["id"].as_str().unwrap();
        let (outcome, row) = run_cell_case(&case);
        if let Some(expected) = case.get("expected") {
            let fields = outcome
                .fields
                .as_ref()
                .unwrap_or_else(|| panic!("{id}: {:?}", outcome.diagnostics));
            assert_eq!(
                serde_json::to_value(&fields[0].type_ref).unwrap()["multiplicity"],
                expected["multiplicity"],
                "{id}"
            );
        }
        if let Some(diags) = case.get("diagnostics") {
            assert_case_diagnostics(id, &outcome, diags.as_array().unwrap(), row);
        }
    }
    let extra = [
        (
            "*",
            Some(json!({ "lower": 0, "ordered": false, "unique": false })),
        ),
        (
            "0..*",
            Some(json!({ "lower": 0, "ordered": false, "unique": false })),
        ),
        (
            "0..0",
            Some(json!({ "lower": 0, "upper": 0, "ordered": false, "unique": false })),
        ),
        (
            "2..2 unique",
            Some(json!({ "lower": 2, "upper": 2, "ordered": false, "unique": true })),
        ),
        ("a..b", None),
        (
            "3..* ordered",
            Some(json!({ "lower": 3, "ordered": true, "unique": false })),
        ),
    ];
    for (cell, expected) in extra {
        let (outcome, row) =
            run_cell_case(&json!({ "id": cell, "cell": { "Multiplicity": cell } }));
        match expected {
            Some(m) => assert_eq!(
                serde_json::to_value(&outcome.fields.unwrap()[0].type_ref).unwrap()["multiplicity"],
                m,
                "{cell}"
            ),
            None => assert!(
                outcome
                    .diagnostics
                    .iter()
                    .any(|d| d.code == "semantic.invalid-multiplicity" && d.line == Some(row)),
                "{cell}: {:?}",
                outcome.diagnostics
            ),
        }
    }
}

#[trace("FR-070-AC-6")]
// every Constraints case plus nullable, pattern with commas, duplicate names.
#[test]
fn constraints_cells() {
    for case in cell_cases("con-") {
        let id = case["id"].as_str().unwrap();
        let (outcome, row) = run_cell_case(&case);
        if let Some(expected) = case.get("expected") {
            let fields = outcome
                .fields
                .as_ref()
                .unwrap_or_else(|| panic!("{id}: {:?}", outcome.diagnostics));
            let f = serde_json::to_value(&fields[0]).unwrap();
            for (k, v) in expected.as_object().unwrap() {
                assert_eq!(&f[k], v, "{id}: {k}");
            }
        }
        if let Some(diags) = case.get("diagnostics") {
            assert_case_diagnostics(id, &outcome, diags.as_array().unwrap(), row);
        }
    }
    let (outcome, _) =
        run_cell_case(&json!({ "id": "nullable", "cell": { "Constraints": "nullable, min: 2" } }));
    let f = serde_json::to_value(&outcome.fields.unwrap()[0]).unwrap();
    assert_eq!(f["nullable"], json!(true));
    assert_eq!(
        f["constraints"],
        json!([{ "kind": "MinConstraint", "value": { "keyword": "min", "value": { "kind": "number", "value": 2 } } }])
    );
    let (outcome, _) = run_cell_case(
        &json!({ "id": "pattern", "cell": { "Constraints": "pattern: /a,b|c/, nonEmpty" } }),
    );
    let f = serde_json::to_value(&outcome.fields.unwrap()[0]).unwrap();
    assert_eq!(
        f["constraints"],
        json!([{ "kind": "PatternConstraint", "value": { "keyword": "pattern", "regex": "a,b|c", "dialect": "ecma-262" } }, { "kind": "NonEmptyConstraint", "value": { "keyword": "nonEmpty" } }])
    );
    let dup = artifact(
        "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| id | UUID | 1 | identity |\n| id | String | 1 | |",
    );
    let out = extract_fields(&dup, &context("dup.md", bundle()));
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "agent-ix.semantic-core.DUPLICATE_NAME" && d.line == Some(13)),
        "{:?}",
        out.diagnostics
    );
    assert!(out.fields.is_none());
}

#[trace("FR-070-AC-7")]
// fence-line cases and opaque brace content.
#[test]
fn fence_lines() {
    for case in cell_cases("fence-") {
        let id = case["id"].as_str().unwrap();
        let line = case["fenceLine"].as_str().unwrap();
        let markdown = artifact(&format!("```sysml\n{line}\n```"));
        let outcome = extract_fields(&markdown, &context("f.md", bundle()));
        // fence opens at line 10, the line under test is 11
        assert_case_diagnostics(id, &outcome, case["diagnostics"].as_array().unwrap(), 11);
        assert!(outcome.fields.is_none(), "{id}");
    }
    let ok = artifact(
        "```sysml\nattribute n : Integer[1] { min: 1, maxLength: 64 }\nref item p : ConfigOverlay[0..1]\n```",
    );
    let out = extract_fields(&ok, &context("f.md", bundle()));
    let f = serde_json::to_value(
        out.fields
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", out.diagnostics)),
    )
    .unwrap();
    assert_eq!(
        f[0]["constraints"],
        json!([{ "kind": "MinConstraint", "value": { "keyword": "min", "value": { "kind": "number", "value": 1 } } }, { "kind": "MaxLengthConstraint", "value": { "keyword": "maxLength", "value": 64 } }])
    );
    assert_eq!(
        f[1]["type"]["target"],
        json!({ "kind": "SemanticId", "value": "ix://agent-ix/config-service/type/FR-005" })
    );
    // Arbitrary UTF-8 brace text is the Constraints cell: the cell grammar
    // judges it, never a brace parser.
    let odd = artifact("```sysml\nattribute n : Integer[1] { ✓ weird: {nested}, min: 1 }\n```");
    let out = extract_fields(&odd, &context("f.md", bundle()));
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.unknown-constraint-keyword" && d.line == Some(11)),
        "{:?}",
        out.diagnostics
    );
    assert!(!out
        .diagnostics
        .iter()
        .any(|d| d.code == "semantic.sysml-outside-subset"));
    // `ref item` to a kernel scalar is outside the subset.
    let bad = artifact("```sysml\nref item p : String[1]\n```");
    let out = extract_fields(&bad, &context("f.md", bundle()));
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == "semantic.sysml-outside-subset"));
}

#[trace("FR-070-AC-8")]
// legacy forms per legacy.expected.json; `legacy_forms: error` promotes.
#[test]
fn legacy_forms() {
    let expected = mapping_json("legacy.expected.json");
    for case in expected["cases"].as_array().unwrap() {
        let file = case["file"].as_str().unwrap();
        let markdown = quire_fixtures::mapping_fixture(file);
        let outcome = extract_fields(&markdown, &context(file, bundle()));
        let form = case["form"].as_str().unwrap();
        let line = case["line"].as_u64().map(|l| l as usize);
        match form {
            "typed-table" => {
                assert_eq!(outcome.form, Some(FieldsForm::Table), "{file}");
                assert_eq!(outcome.block_line, line, "{file}");
                assert!(outcome
                    .diagnostics
                    .iter()
                    .all(|d| d.code != "semantic.legacy-properties-form"));
            }
            "sysml-fence" => {
                assert_eq!(outcome.form, Some(FieldsForm::Fence), "{file}");
                assert_eq!(outcome.block_line, line, "{file}");
            }
            legacy => {
                assert_eq!(
                    outcome.availability.state,
                    AvailabilityState::Unavailable,
                    "{file}"
                );
                assert_eq!(
                    outcome.availability.reason.as_deref(),
                    Some("legacy-form"),
                    "{file}"
                );
                assert_eq!(outcome.block_line, line, "{file}");
                let d = outcome
                    .diagnostics
                    .iter()
                    .find(|d| d.code == "semantic.legacy-properties-form")
                    .unwrap_or_else(|| panic!("{file}: {:?}", outcome.diagnostics));
                assert_eq!(d.severity, SemanticSeverity::Warning, "{file}");
                assert_eq!(d.line, line, "{file}");
                assert_eq!(d.reason.as_deref(), Some(legacy), "{file}");
                assert_eq!(case["diagnostic"]["form"], legacy);
                assert_eq!(case["diagnostic"]["migration"], "typed-table");
                assert!(d.message.contains("typed-table"));
            }
        }
    }
    // The `properties` string yielded by section_body stays untouched: the
    // module-ok DSL extracts it exactly as before (FR-070-CON-3).
    let registry = Registry::load_module(&quire_fixtures::module_ok_dir()).unwrap();
    let dsl = registry
        .archetype("entity")
        .unwrap()
        .body_extraction()
        .unwrap();
    let doc = quire_rs::parse_document(&mapping("legacy-bullets.md"));
    let record = &quire_rs::extract(&doc, dsl).unwrap().records[0];
    assert!(record["properties"]
        .as_str()
        .unwrap()
        .contains("- id: UUID"));
    assert!(!record.contains_key("fields"));
    // legacy_forms: error promotes the finding.
    let mut ctx = context("legacy-bullets.md", bundle());
    ctx.module.legacy_forms = "error".into();
    let out = extract_fields(&mapping("legacy-bullets.md"), &ctx);
    assert_eq!(out.diagnostics[0].severity, SemanticSeverity::Error);
}

#[trace("FR-070-AC-9", "FR-070-CON-3")]
// a module without a block yields the pre-change record: no fields key, no
// semantic diagnostic (the Filament byte-identity half is TC-1632).
#[test]
fn no_block_record_is_unchanged() {
    let registry = Registry::load_module(&root().join("tests/fixtures/modules/bundle")).unwrap();
    assert!(registry.semantic_modules().next().is_none());
    assert!(!registry
        .diagnostics()
        .iter()
        .any(|d| matches!(d, quire_rs::Diagnostic::Semantic { .. })));
}

#[trace("FR-070-AC-10")]
// one row error → unavailable naming the loci, no partial array; an empty
// typed table is available and empty.
#[test]
fn row_errors_and_empty_tables() {
    let md = artifact(
        "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| id | UUID | 1 | identity |\n| bad | Integer | 5..2 | |\n| worse | Integer | 1 | mnimum: 1 |",
    );
    let out = extract_fields(&md, &context("r.md", bundle()));
    assert_eq!(out.availability.state, AvailabilityState::Unavailable);
    let reason = out.availability.reason.clone().unwrap();
    assert!(
        reason.starts_with("row-errors") && reason.contains("13") && reason.contains("14"),
        "{reason}"
    );
    assert!(out.fields.is_none());
    let empty = artifact("| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|");
    let out = extract_fields(&empty, &context("e.md", bundle()));
    assert_eq!(out.availability.state, AvailabilityState::Available);
    assert_eq!(out.fields.as_ref().map(Vec::len), Some(0));
    assert_eq!(out.form, Some(FieldsForm::Table));
}

fn cell_strategy() -> impl Strategy<Value = (String, String, String)> {
    let ty = prop_oneof![
        Just("UUID".to_string()),
        Just("Integer".to_string()),
        Just("Decimal(10,2)".to_string()),
        Just("Decimal".to_string()),
        Just("Duration [ms]".to_string()),
        Just("String [kg]".to_string()),
        Just("ConfigVersion".to_string()),
        Just("Mystery".to_string()),
        "[A-Za-z_][A-Za-z0-9_]{0,6}",
        "[^|\\n]{0,8}",
    ];
    let mult = prop_oneof![
        Just(String::new()),
        Just("1".to_string()),
        Just("0..1".to_string()),
        Just("1..*".to_string()),
        Just("*".to_string()),
        Just("2..5 ordered unique".to_string()),
        Just("5..2".to_string()),
        Just("1 ordered".to_string()),
        "[0-9*.a-z ]{0,8}",
    ];
    let cons = prop_oneof![
        Just(String::new()),
        Just("identity".to_string()),
        Just("min: 1, maxLength: 64".to_string()),
        Just("pattern: /^[a-z]+$/".to_string()),
        Just("enumValues: a|b".to_string()),
        Just("format: agent-ix:email".to_string()),
        Just("nullable, nonEmpty, unique".to_string()),
        Just("mnimum: 1".to_string()),
        "[^|\\n]{0,12}",
    ];
    (ty, mult, cons)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[trace("FR-070-AC-4", "FR-070-AC-5", "FR-070-AC-6", "FR-070-AC-10")]
    // generated cells: every produced FieldDecl validates, or the row is
    // diagnosed and no partial array is emitted.
    #[test]
    fn generated_cells_validate_or_diagnose((ty, mult, cons) in cell_strategy()) {
        let md = artifact(&format!(
            "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| f | {} | {} | {} |",
            ty.replace('|', "\\|"), mult.replace('|', "\\|"), cons.replace('|', "\\|")
        ));
        let out = extract_fields(&md, &context("p.md", bundle()));
        let gate = field_decl_gate();
        match out.availability.state {
            AvailabilityState::Available => {
                for field in out.fields.as_ref().unwrap() {
                    prop_assert!(gate.is_valid(&serde_json::to_value(field).unwrap()), "{field:?}");
                }
                prop_assert!(!out.diagnostics.iter().any(|d| d.is_error()));
            }
            AvailabilityState::Unavailable => {
                prop_assert!(out.fields.is_none());
                prop_assert!(out.diagnostics.iter().any(|d| d.is_error() && d.line == Some(12)), "{:?}", out.diagnostics);
            }
            other => prop_assert!(false, "unexpected state {other:?}"),
        }
    }
}

// PLAT-175: each field carries the source locus of the row it was read from.
#[test]
fn each_field_carries_its_row_locus() {
    let raw = mapping("config-version.table.md");
    let outcome = extract_fields(&raw, &context("config-version.table.md", bundle()));
    let fields = outcome.fields.as_ref().expect("fields available");
    assert_eq!(outcome.field_sources.len(), fields.len());
    let lines: Vec<&str> = raw.split('\n').collect();
    for (field, locus) in fields.iter().zip(&outcome.field_sources) {
        let text = lines[locus.start_line - 1];
        assert!(
            text.starts_with('|') && text.contains(&field.name),
            "{text}"
        );
        assert_eq!(locus.path, "config-version.table.md");
    }
}

/// The `fields` of one `## Properties` table or fence body under `bundle`.
fn extract_body(body: &str, bundle: BundleIndex) -> quire_rs::semantic::FieldsOutcome {
    extract_fields(&artifact(body), &context("FR-900.md", bundle))
}

/// As [`extract_body`], for a module that imports `acme/time-units`,
/// `acme/other-units` and `acme/missing`.
fn extract_importing(body: &str, bundle: BundleIndex) -> quire_rs::semantic::FieldsOutcome {
    let mut ctx = context("FR-900.md", bundle);
    for package in ["acme/time-units", "acme/other-units", "acme/missing"] {
        ctx.module
            .imports
            .insert(package.to_string(), "1".to_string());
    }
    extract_fields(&artifact(body), &ctx)
}

fn table_of(type_cell: &str) -> String {
    format!(
        "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| c | {type_cell} | 1 | |"
    )
}

fn fence_of(type_cell: &str, keyword: &str) -> String {
    format!("```sysml\n{keyword} c : {type_cell}[1]\n```")
}

fn error_codes(outcome: &quire_rs::semantic::FieldsOutcome) -> Vec<&str> {
    outcome
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.code.as_str())
        .collect()
}

fn unit_bundle(value: Value) -> BundleIndex {
    serde_json::from_value(value).unwrap()
}

/// FR-070-AC-11: `Clock` is a native target beside the kernel scalars.
#[trace("FR-070-AC-11")]
#[test]
fn clock_is_a_native_type_with_no_unit_or_decimal() {
    let hostile = unit_bundle(json!({
        "package": "agent-ix/shop",
        "objects": [{ "id": "Clock", "names": ["Clock"] }],
        "artifacts": [{ "id": "Clock", "object": "entity", "operations": [] }]
    }));
    let table = extract_body(&table_of("Clock"), hostile.clone());
    let fence = extract_body(&fence_of("Clock", "attribute"), hostile);
    assert_eq!(
        error_codes(&table),
        Vec::<&str>::new(),
        "{:?}",
        table.diagnostics
    );
    let fields = fields_json(&table);
    assert_eq!(
        fields[0]["type"],
        json!({
            "target": { "kind": "SemanticId", "value": "ix://quire/native/Clock" },
            "multiplicity": { "lower": 1, "upper": 1, "ordered": false, "unique": false }
        })
    );
    assert_eq!(fields, fields_json(&fence));

    let unit = extract_body(&table_of("Clock [ms]"), bundle());
    assert_eq!(
        error_codes(&unit),
        ["agent-ix.semantic-core.UNIT_NOT_ALLOWED"]
    );
    let params = extract_body(&table_of("Clock(1,2)"), bundle());
    assert_eq!(error_codes(&params), ["semantic.invalid-type-token"]);
    let reference = extract_body(&fence_of("Clock", "ref item"), bundle());
    assert_eq!(error_codes(&reference), ["semantic.sysml-outside-subset"]);
}

fn quantity_bundle() -> BundleIndex {
    unit_bundle(json!({
        "package": "agent-ix/shop",
        "objects": [
            { "id": "ms", "names": ["ms", "Millisecond"] },
            { "id": "Span", "names": ["Span"] }
        ],
        "artifacts": [
            { "id": "ms", "object": "unit", "operations": [] },
            { "id": "Span", "object": "entity", "operations": [] }
        ]
    }))
}

fn target_of(outcome: &quire_rs::semantic::FieldsOutcome) -> String {
    fields_json(outcome)[0]["type"]["target"]["value"]
        .as_str()
        .unwrap()
        .to_string()
}

fn reasons(outcome: &quire_rs::semantic::FieldsOutcome) -> Vec<&str> {
    outcome
        .diagnostics
        .iter()
        .filter(|d| d.code == "semantic.unresolved-type")
        .filter_map(|d| d.reason.as_deref())
        .collect()
}

/// FR-070-AC-12: a quantity resolves to the unit artifact's identity.
#[trace("FR-070-AC-12")]
#[test]
fn quantity_resolves_to_the_unit_artifact_by_id_and_title() {
    for cell in ["Quantity<ms>", "Quantity<Millisecond>"] {
        let outcome = extract_body(&table_of(cell), quantity_bundle());
        assert_eq!(target_of(&outcome), "ix://agent-ix/shop/type/ms", "{cell}");
        assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
        let fence = extract_body(&fence_of(cell, "attribute"), quantity_bundle());
        assert_eq!(fields_json(&fence), fields_json(&outcome));
    }
    let fixture = "agent-ix/spec-objects-fixture";
    for (cell, package, bundle, reason) in [
        (
            "Quantity<hour>",
            "agent-ix/shop",
            quantity_bundle(),
            "unknown-token",
        ),
        (
            "Quantity<Span>",
            "agent-ix/shop",
            quantity_bundle(),
            "unknown-token",
        ),
        (
            "Quantity<ms>",
            fixture,
            BundleIndex::default(),
            "no-bundle-index",
        ),
    ] {
        let outcome = extract_body(&table_of(cell), bundle);
        let token = cell.trim_start_matches("Quantity<").trim_end_matches('>');
        assert_eq!(
            target_of(&outcome),
            format!("ix://{package}/unresolved/{token}"),
            "{cell}"
        );
        assert_eq!(reasons(&outcome), [reason], "{cell}");
    }

    let twin = unit_bundle(json!({
        "package": "agent-ix/shop",
        "objects": [
            { "id": "ms", "names": ["Millisecond"] },
            { "id": "msec", "names": ["Millisecond"] }
        ],
        "artifacts": [
            { "id": "ms", "object": "unit", "operations": [] },
            { "id": "msec", "object": "unit", "operations": [] }
        ]
    }));
    let outcome = extract_body(&table_of("Quantity<Millisecond>"), twin);
    assert_eq!(error_codes(&outcome), ["semantic.ambiguous-type"]);
    let message = &outcome.diagnostics[0].message;
    assert!(
        message.contains("ms") && message.contains("msec"),
        "{message}"
    );

    let bare = extract_body(&table_of("Quantity"), quantity_bundle());
    assert_eq!(reasons(&bare), ["unknown-token"]);
}

/// FR-070-AC-13: malformed quantity tokens and the cells that refuse them.
#[trace("FR-070-AC-13")]
#[test]
fn malformed_quantity_tokens_are_refused_at_the_row() {
    for cell in [
        "Quantity<>",
        "Quantity< ms >",
        "Quantity<m-s>",
        "Quantity<Quantity<ms>>",
        "Quantity<ms>x",
        "Quantity<ms>(1,2)",
        "Quantity<a::b::c>",
        "Quantity<::ms>",
        "Quantity<acme::ms>",
        "Quantity<acme/rpc::>",
    ] {
        let outcome = extract_body(&table_of(cell), quantity_bundle());
        assert_eq!(
            error_codes(&outcome),
            ["semantic.invalid-type-token"],
            "{cell}"
        );
        assert_eq!(
            outcome.availability.state,
            AvailabilityState::Unavailable,
            "{cell}"
        );
        assert!(
            outcome
                .availability
                .reason
                .as_deref()
                .is_some_and(|r| r.starts_with("row-errors")),
            "{cell}"
        );
    }
    let unit = extract_body(&table_of("Quantity<ms> [s]"), quantity_bundle());
    assert_eq!(
        error_codes(&unit),
        ["agent-ix.semantic-core.UNIT_NOT_ALLOWED"]
    );
    for type_cell in ["Quantity<ms>", "Clock"] {
        let body = fence_of(type_cell, "ref item");
        let reference = extract_body(&body, quantity_bundle());
        assert_eq!(error_codes(&reference), ["semantic.sysml-outside-subset"]);
        let fence_line = artifact(&body)
            .lines()
            .position(|l| l.starts_with("ref item"))
            .unwrap()
            + 1;
        assert_eq!(reference.diagnostics[0].line, Some(fence_line));
    }
}

/// FR-070-AC-14 end to end: qualified, bare and imported unit cells resolve
/// to owner-qualified identities in one record.
#[trace("FR-070-AC-14")]
#[test]
fn qualified_quantity_cells_resolve_through_imported_artifacts() {
    let bundle = || {
        unit_bundle(json!({
            "package": "agent-ix/shop",
            "artifacts": [{ "id": "s", "object": "unit", "operations": [] }],
            "importedArtifacts": [
                { "package": "acme/time-units", "id": "ms", "names": ["Millisecond"], "object": "unit" },
                { "package": "acme/other-units", "id": "ms", "names": [], "object": "unit" }
            ]
        }))
    };
    let body = "| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n\
| a | Quantity<s> | 1 | |\n\
| b | Quantity<Millisecond> | 1 | |\n\
| c | Quantity<acme/time-units::ms> | 1 | |\n\
| d | Quantity<acme/other-units::ms> | 1 | |";
    let outcome = extract_importing(body, bundle());
    let targets: Vec<String> = fields_json(&outcome)
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["type"]["target"]["value"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        targets,
        [
            "ix://agent-ix/shop/type/s",
            "ix://acme/time-units/type/ms",
            "ix://acme/time-units/type/ms",
            "ix://acme/other-units/type/ms"
        ]
    );

    let bare = extract_importing(&table_of("Quantity<ms>"), bundle());
    assert_eq!(error_codes(&bare), ["semantic.ambiguous-type"]);
    let message = &bare.diagnostics[0].message;
    assert!(message.contains("acme/time-units") && message.contains("acme/other-units"));

    let placeholders = |cell: &str, bundle: BundleIndex| {
        let outcome = extract_importing(&table_of(cell), bundle);
        (target_of(&outcome), reasons(&outcome).join(","))
    };
    assert_eq!(
        placeholders("Quantity<acme/none::ms>", bundle()),
        (
            "ix://agent-ix/shop/unresolved/ms".to_string(),
            "unknown-token".to_string()
        )
    );
    assert_eq!(
        placeholders("Quantity<acme/time-units::Time>", bundle()),
        (
            "ix://agent-ix/shop/unresolved/Time".to_string(),
            "unknown-token".to_string()
        )
    );
    let without_imports = unit_bundle(json!({
        "package": "agent-ix/shop",
        "artifacts": [{ "id": "s", "object": "unit", "operations": [] }]
    }));
    assert_eq!(
        placeholders("Quantity<acme/time-units::ms>", without_imports),
        (
            "ix://agent-ix/shop/unresolved/ms".to_string(),
            "import-unresolved".to_string()
        )
    );
    for cell in [
        "Quantity<acme/time-units::ms>",
        "Quantity<acme/none::ms>",
        "Quantity<ms>",
    ] {
        let (target, reason) = placeholders(cell, BundleIndex::default());
        assert!(target.ends_with("/unresolved/ms"), "{cell}: {target}");
        assert_eq!(reason, "no-bundle-index", "{cell}");
    }
}

// The names are compared with the schema embedded from the pinned
// filament-core-data crate, so a pin that changes the set fails here.
#[trace("FR-070-AC-15")]
#[test]
fn kernel_scalars_match_the_embedded_semantic_core_enum() {
    let (_, text) = quire_rs::semantic::embedded::semantic_core_bundle()
        .iter()
        .find(|(file, _)| file.ends_with("KernelScalar.json"))
        .expect("semantic-core ships KernelScalar.json");
    let schema: Value = serde_json::from_str(text).expect("schema is JSON");
    let mut published: Vec<&str> = schema["enum"]
        .as_array()
        .expect("KernelScalar is an enum")
        .iter()
        .map(|member| member.as_str().expect("member is a string"))
        .collect();
    let mut engine = quire_rs::semantic::decl::KERNEL_SCALARS.to_vec();
    published.sort_unstable();
    engine.sort_unstable();
    assert_eq!(engine, published);
}

#[trace("FR-070-AC-15")]
#[test]
fn float_scalars_resolve_in_fields_parameters_and_returns() {
    for cell in ["Float32", "Float64", "Float64 [m/s]", "Float32 [K]"] {
        let out = extract_body(&table_of(cell), bundle());
        assert_eq!(out.diagnostics, [], "{cell}");
        assert!(out.fields.is_some(), "{cell}");
    }
    let unknown = extract_body(&table_of("Float65"), bundle());
    assert!(
        unknown
            .diagnostics
            .iter()
            .any(|d| d.code == "semantic.unresolved-type"),
        "{:?}",
        unknown.diagnostics
    );
    let operations = quire_rs::semantic::extract_operations(
        &artifact_with_operations(
            "### read\n\n| Param | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| at | Float32 | 1 | |\n\nReturns: Float64[0..*]\n",
        ),
        &context("o.md", bundle()),
        &[],
    );
    assert_eq!(operations.diagnostics, []);
    let declared = serde_json::to_value(&operations.operations).expect("operations serialize");
    let text = declared.to_string();
    assert!(
        text.contains("Float32") && text.contains("Float64"),
        "{text}"
    );
}

#[trace("FR-070-AC-15")]
#[test]
fn a_date_resolves_in_fields_fences_parameters_and_returns() {
    let date = json!({ "kind": "KernelScalar", "value": "Date" });
    for body in [table_of("Date"), fence_of("Date", "attribute")] {
        let out = extract_body(&body, bundle());
        assert_eq!(out.diagnostics, [], "{body}");
        let fields = fields_json(&out);
        let fields = fields.as_array().expect("fields are an array");
        assert!(
            fields.iter().any(|field| field["type"]["target"] == date),
            "{fields:?}"
        );
    }
    let lower_case = extract_body(&table_of("date"), bundle());
    assert!(
        lower_case
            .diagnostics
            .iter()
            .any(|d| d.code == "semantic.unresolved-type"),
        "{:?}",
        lower_case.diagnostics
    );
    let operations = quire_rs::semantic::extract_operations(
        &artifact_with_operations(
            "### due\n\n| Param | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| from | Date | 1 | |\n\nReturns: Date[0..*]\n",
        ),
        &context("o.md", bundle()),
        &[],
    );
    assert_eq!(operations.diagnostics, []);
    let declared = serde_json::to_value(&operations.operations).expect("operations serialize");
    assert_eq!(
        declared[0]["params"][0]["type"]["target"], date,
        "{declared}"
    );
    assert_eq!(declared[0]["returns"]["target"], date, "{declared}");
}

// agent-ix/filament-core-data FR-032 marks these kernel scalars `unitAllowed`.
// The pinned schema crate does not export that table, so the list is stated here.
#[trace("FR-070-AC-16")]
#[test]
fn a_unit_is_accepted_on_exactly_the_fr_032_scalars() {
    let allowed = [
        "Integer",
        "Decimal",
        "Float32",
        "Float64",
        "Timestamp",
        "Duration",
    ];
    assert_eq!(quire_rs::semantic::decl::UNIT_TARGETS, allowed);
    for name in quire_rs::semantic::decl::KERNEL_SCALARS {
        let cell = match *name {
            "Decimal" => "Decimal(10,2) [s]".to_string(),
            other => format!("{other} [s]"),
        };
        let out = extract_body(&table_of(&cell), bundle());
        let codes: Vec<&str> = out.diagnostics.iter().map(|d| d.code.as_str()).collect();
        if allowed.contains(name) {
            assert!(codes.is_empty(), "{cell}: {codes:?}");
            assert_eq!(fields_json(&out)[0]["type"]["unit"], "s", "{cell}");
        } else {
            assert_eq!(codes, ["agent-ix.semantic-core.UNIT_NOT_ALLOWED"], "{cell}");
        }
    }
}

fn artifact_with_operations(body: &str) -> String {
    format!(
        "---\nid: FR-001\ntitle: T\nobject: entity\n---\n# FR-001: T\n\n## Operations\n\n{body}"
    )
}
