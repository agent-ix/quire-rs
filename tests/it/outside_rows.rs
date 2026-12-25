//! A row cut off from its table is reported by every reader that takes the
//! rows of a section into a record (FR-010-AC-13), so a record never passes
//! without it.

use std::collections::BTreeMap;

use ix_trace_rs::trace;
use quire_rs::semantic::python_entry::extract_semantic_json;
use quire_rs::{validate_document, validate_document_in_registry, Registry, ValidationResult};
use serde_json::{json, Value};

const CODE: &str = "semantic.row-outside-table";

fn drill_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "steps": {"type": "array", "items": {"type": "object", "properties": {
                "step": {"type": "string"},
                "task": {"type": "string"},
                "result": {"enum": ["passed", "failed"]}
            }}},
            "checks": {"type": "array", "items": {"type": "string"}}
        }
    })
}

/// What a semantic extraction of `body` yields under every mapping.
fn extraction(body: &str, body_extraction: &Value) -> Value {
    let out = extract_semantic_json(&json!({
        "markdown": format!("---\nid: D-1\ntitle: t\ntype: Doc\nobject: Drill\n---\n\n{body}"),
        "module": {
            "contractVersion": "1.0.0",
            "package": "acme/drills",
            "exports": ["Drill"],
            "targets": ["json-schema", "markdown"],
            "mappings": ["typed-table", "sysml-fence", "record-sections", "relationships"]
        },
        "objectType": "Drill",
        "dataSchema": drill_schema(),
        "bodyExtraction": body_extraction
    }))
    .expect("extraction");
    serde_json::to_value(out).expect("serializes")
}

fn no_locators() -> Value {
    json!({"yield_pattern": {"match": {"id": {"from": "frontmatter_field", "path": ["id"]}}}})
}

/// `(code, reason, text of the line)` of each error of `out`.
fn errors(body: &str, out: &Value) -> Vec<(String, String, String)> {
    // Six frontmatter lines and a blank one.
    let lines: Vec<&str> = body.lines().collect();
    out["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["severity"] == "error")
        .map(|d| {
            let line = d["line"].as_u64().expect("line") as usize;
            (
                d["code"].as_str().unwrap().to_string(),
                d["reason"].as_str().unwrap_or_default().to_string(),
                lines[line - 8].to_string(),
            )
        })
        .collect()
}

fn outside(reason: &str, row: &str) -> (String, String, String) {
    (CODE.to_string(), reason.to_string(), row.to_string())
}

fn codes(out: &Value) -> Vec<&str> {
    let found = out["diagnostics"].as_array();
    let found = found.into_iter().flatten();
    found.map(|d| d["code"].as_str().unwrap()).collect()
}

/// Headers that name the columns of [`STEPS`].
const SAME_HEADERS: [&str; 3] = [
    "| Step | Task | Result |",
    "| step | task | result |",
    "| _Step_ | _Task_ | _Result_ |",
];

/// A whole table in a block quote, with a failed step.
fn quoted(header: &str) -> String {
    format!("> {header}\n> |---|---|---|\n> {FAILED}\n")
}

const STEPS: &str = "## Steps\n\n| Step | Task | Result |\n|---|---|---|\n| s1 | copy | passed |\n";
const FAILED: &str = "| s2 | restore | failed |";

#[trace("FR-081-AC-26")]
#[test]
fn a_record_row_outside_its_table_refuses_the_key() {
    for between in [
        "\n",
        "\nThe restore came next.\n\n",
        "Next:\n",
        "\n### Restore\n\n",
    ] {
        let body = format!("{STEPS}{between}{FAILED}\n");
        let out = extraction(&body, &no_locators());
        assert_eq!(errors(&body, &out), [outside("steps", FAILED)], "{between}");
        assert_eq!(
            out["availability"]["recordKeys"]["steps"]["state"],
            "unavailable"
        );
        assert!(out["record"].get("steps").is_none(), "{out}");
    }

    for header in SAME_HEADERS {
        let body = format!("{STEPS}\n{}", quoted(header));
        let out = extraction(&body, &no_locators());
        let rows = [format!("> {header}"), format!("> {FAILED}")];
        let rows = rows.map(|row| outside("steps", &row));
        assert_eq!(errors(&body, &out), rows, "{header}");
    }
    let other = format!("{STEPS}\n{}", quoted("| Kind | Before | After |"));
    assert_eq!(
        codes(&extraction(&other, &no_locators())),
        Vec::<&str>::new()
    );

    let lost = "## Steps\n\n| Step | Result |\n| s1 | passed |\n";
    let out = extraction(lost, &no_locators());
    assert_eq!(
        errors(lost, &out),
        [
            outside("steps", "| Step | Result |"),
            outside("steps", "| s1 | passed |")
        ]
    );
    assert_eq!(codes(&out), [CODE, CODE]);

    let list = "## Checks\n\n- `a|b`\n- |x|\n\n| s2 | failed |\n";
    let out = extraction(list, &no_locators());
    assert_eq!(errors(list, &out), [outside("checks", "| s2 | failed |")]);
}

#[trace("FR-081-AC-26")]
#[test]
fn other_blocks_of_a_record_section_stay_refused() {
    let table = "| Step | Task | Result |\n|---|---|---|\n| s2 | restore | failed |\n";
    for (after, code) in [
        (format!("\n{table}"), "semantic.feature-not-extractable"),
        (
            format!("\n### Steps\n\n{table}"),
            "semantic.feature-not-extractable",
        ),
        (
            format!("\n## Steps\n\n{table}"),
            "semantic.duplicate-section",
        ),
        (
            format!("\n## steps\n\n{table}"),
            "semantic.duplicate-section",
        ),
        (
            "\n- s2 failed\n".to_string(),
            "semantic.feature-not-extractable",
        ),
        (
            format!("\n```\n{FAILED}\n```\n"),
            "semantic.feature-not-extractable",
        ),
        (
            format!("\n{FAILED}\n---\n"),
            "semantic.feature-not-extractable",
        ),
    ] {
        let out = extraction(&format!("{STEPS}{after}"), &no_locators());
        assert_eq!(codes(&out), [code], "{after}");
    }
}

#[trace("FR-081-AC-26")]
#[test]
fn text_beside_a_record_table_is_no_row() {
    for after in [
        "\nThe `| s2 | restore | failed |` row of the last drill is settled.\n",
        "\nEither a | b was used.\n",
        "\n<!--\n| s2 | restore | failed |\n-->\n",
        "\n## Notes\n\n| s2 | restore | failed |\n",
    ] {
        let out = extraction(&format!("{STEPS}{after}"), &no_locators());
        assert_eq!(codes(&out), Vec::<&str>::new(), "{after}");
        assert_eq!(out["record"]["steps"].as_array().map(Vec::len), Some(1));
    }
}

#[trace("FR-070-AC-17")]
#[test]
fn a_field_row_outside_the_typed_table_is_a_row_error() {
    let table = "## Properties\n\n| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| a | String | 1..1 | |\n";
    let row = "| b | String | 1..1 | |";
    let fence = "## Properties\n\n```sysml\nattribute a : String[1]\n```\n";
    for body in [
        format!("{table}\n{row}\n"),
        format!("{fence}\n{row}\n"),
        format!("## Properties\n\n{row}\n"),
    ] {
        let out = extraction(&body, &no_locators());
        assert_eq!(
            errors(&body, &out),
            [outside("row-outside-table", row)],
            "{body}"
        );
        assert_eq!(codes(&out), [CODE], "{body}");
        assert_eq!(out["availability"]["fields"]["state"], "unavailable");
    }
    let legacy = "## Properties\n\n| Name | Note |\n|---|---|\n| a | x |\n\n| b | y |\n";
    let out = extraction(legacy, &no_locators());
    assert_eq!(codes(&out), ["semantic.legacy-properties-form"]);
}

#[trace("FR-071-AC-17")]
#[test]
fn a_parameter_row_outside_its_table_is_refused() {
    let table = "## Operations\n\n### run\n\n| Param | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| a | String | 1..1 | |\n";
    let row = "| b | String | 1..1 | |";
    let body = format!("{table}\n{row}\n");
    let out = extraction(&body, &no_locators());
    assert_eq!(errors(&body, &out), [outside("operations", row)]);
    assert_eq!(out["availability"]["operations"]["state"], "unavailable");

    let out = extraction(&format!("{table}Pre: a | b\n"), &no_locators());
    assert!(!codes(&out).contains(&CODE), "{out}");
    assert_eq!(out["availability"]["operations"]["state"], "available");
}

#[trace("FR-075-AC-32")]
#[test]
fn a_row_outside_a_declared_model_table_fails_the_feature() {
    let locators = json!({"yield_pattern": {"match": {"steps": {
        "from": "table_row",
        "under_section": "Steps",
        "assert": {
            "columns": ["Step", "Kind", "Description"],
            "optional_columns": ["Description"]
        }
    }}}});
    let table = "## Steps\n\n| Step | Kind |\n|---|---|\n| s1 | command |\n";
    let clean = extraction(table, &locators);
    assert_eq!(codes(&clean), Vec::<&str>::new(), "{clean}");

    let body = format!("{table}\n| s2 | command |\n");
    let out = extraction(&body, &locators);
    assert_eq!(errors(&body, &out), [outside("steps", "| s2 | command |")]);
    assert_eq!(out["availability"]["model"]["state"], "unavailable");
    assert!(out["record"].get("steps").is_none(), "{out}");

    let elsewhere = format!("{table}\n## Notes\n\n| s2 | command |\n");
    assert_eq!(
        codes(&extraction(&elsewhere, &locators)),
        Vec::<&str>::new()
    );
}

#[trace("FR-076-AC-30")]
#[test]
fn a_relationship_row_outside_its_table_is_refused() {
    let row = "| next | follows | D-3 | 0..1 |";
    let table = "| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n";
    for body in [
        format!("## Relationships\n\n{table}\n{row}\n"),
        format!("## Relationships\n\n{row}\n"),
    ] {
        let out = extraction(&body, &no_locators());
        assert_eq!(
            errors(&body, &out),
            [outside("relationships", row)],
            "{body}"
        );
        assert_eq!(out["availability"]["relations"]["state"], "unavailable");
        assert!(!codes(&out).contains(&"semantic.relationships-no-block"));
    }
}

const LOCATORS: &str = "    yield_pattern:
      match:
        steps:
          from: table_row
          under_section: Steps
          required: false
          assert:
            columns: [Step, Result]
            key_product:
              keys: {Step: {section: Names, column: Label}}
";

const UNITS: &str = "    yield_pattern:
      iterate_over: {section_path: [Steps], kind: table_row}
      per_match:
        title: {from: frontmatter_field, path: [title], required: false}
";

/// `Plan` reads its tables by `type`, `Drill` by `object`.
fn registry(plan: &str, object: &str) -> Registry {
    let manifest = format!(
        "name: drills\nversion: 0.1.0\nartifact_types:\n- name: Plan\n  body_extraction:\n{plan}\
         - name: Doc\nobject_types:\n- name: Drill\n  data_schema:\n    \
         schema: schemas/Drill.json\n  body_extraction:\n{object}semantic:\n  \
         contract_version: 1.0.0\n  package: acme/drills\n  exports: [Drill]\n  \
         targets: [json-schema, markdown]\n  mappings: [record-sections]\n"
    );
    let schemas = BTreeMap::from([("schemas/Drill.json".to_string(), drill_schema().to_string())]);
    let registry = Registry::from_inline_parts(manifest.as_bytes(), &schemas).expect("registry");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn found(result: &ValidationResult) -> Vec<(usize, &str)> {
    let errors = result.errors.iter();
    errors
        .map(|error| (error.line.expect("line"), error.message.as_str()))
        .collect()
}

#[trace("FR-032-AC-16")]
#[test]
fn a_row_outside_the_table_of_a_locator_is_an_error_once() {
    let registry = registry(LOCATORS, LOCATORS);
    let names = "## Names\n\n| Label |\n|---|\n| s1 |\n";
    let steps = "## Steps\n\n| Step | Result |\n|---|---|\n| s1 | passed |\n";
    for kind in [
        "type: Plan\n",
        "type: Doc\nobject: Drill\n",
        "type: Plan\nobject: Drill\n",
    ] {
        let text = |body: &str| format!("---\nid: D-1\ntitle: t\n{kind}---\n\n{body}");
        let check = |text: &str| {
            let name = if kind.contains("Plan") { "Plan" } else { "Doc" };
            let archetype = registry.archetype(name).unwrap();
            let result = validate_document_in_registry(&registry, archetype, text);
            if kind == "type: Plan\n" {
                let alone = validate_document(archetype, text);
                assert_eq!(found(&alone), found(&result));
            }
            result
        };
        let clean = check(&text(&format!(
            "{names}\n{steps}\n## Notes\n\n| s2 | failed |\n"
        )));
        assert!(clean.is_valid, "{kind}: {:?}", clean.errors);
        for body in [
            format!("{names}\n{steps}\n| s2 | failed |\n"),
            format!("{names}\n| s2 |\n\n{steps}"),
        ] {
            let text = text(&body);
            let result = check(&text);
            let line = 1 + text.lines().position(|line| line.contains("s2")).unwrap();
            let found = found(&result);
            let [(at, message)] = found[..] else {
                panic!("{kind}: {found:?}")
            };
            assert_eq!(at, line);
            assert!(message.contains("looks like a table row"), "{message}");
            assert!(message.contains("s2"), "{message}");
        }
        for header in [
            "| Step | Result |",
            "| step | result |",
            "| _Step_ | _Result_ |",
        ] {
            let table = format!("> {header}\n> |---|---|\n> | s2 | failed |\n");
            let result = check(&text(&format!("{names}\n{steps}\n{table}")));
            let found = found(&result);
            assert_eq!(found.len(), 2, "{kind}: {header}: {found:?}");
            assert!(found[0].1.contains(header), "{found:?}");
            assert!(found[1].1.contains("s2"), "{found:?}");
        }
    }
}

#[trace("FR-032-AC-16")]
#[test]
fn a_row_outside_an_iterated_table_is_an_error() {
    let registry = registry(UNITS, LOCATORS);
    let text = format!("---\nid: D-1\ntitle: t\ntype: Plan\n---\n\n{STEPS}\n{FAILED}\n");
    let result = validate_document(registry.archetype("Plan").unwrap(), &text);
    assert_eq!(found(&result).len(), 1, "{:?}", result.errors);
    assert!(found(&result)[0].1.contains(FAILED));

    for header in SAME_HEADERS {
        let text = format!(
            "---\nid: D-1\ntitle: t\ntype: Plan\n---\n\n{STEPS}\n{}",
            quoted(header)
        );
        let result = validate_document(registry.archetype("Plan").unwrap(), &text);
        assert_eq!(found(&result).len(), 2, "{header}: {:?}", result.errors);
        assert!(found(&result)[1].1.contains(FAILED), "{header}");
    }
}

#[trace("FR-032-AC-16", "FR-081-AC-26")]
#[test]
fn a_drill_with_its_failed_step_cut_off_does_not_validate() {
    let registry = registry(UNITS, "    yield_pattern:\n      match:\n        title: {from: frontmatter_field, path: [title], required: false}\n");
    let text = |after: &str| {
        format!("---\nid: D-1\ntitle: t\ntype: Doc\nobject: Drill\n---\n\n{STEPS}{after}")
    };
    let archetype = registry.archetype("Doc").unwrap();
    let check = |text: &str| validate_document_in_registry(&registry, archetype, text);
    assert!(check(&text("")).is_valid);
    for text in [
        text(&format!("\n{FAILED}\n")),
        text(&format!("\n{FAILED}\n")).replace('\n', "\r\n"),
    ] {
        let result = check(&text);
        assert_eq!(found(&result).len(), 1, "{:?}", result.errors);
        assert!(found(&result)[0].1.starts_with(CODE));
    }
}
