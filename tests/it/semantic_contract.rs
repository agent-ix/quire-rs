//! FR-069 semantic module contract at load (TC-1599..TC-1608, TC-1633,
//! TC-1645, TC-1646, TC-1848, TC-1849, TC-1864, TC-1866). Plan-003 Task-016.
//!
//! Every case starts from the `module-ok` fixture in the `quire-fixtures`
//! crate (PLAT-901), copied into a temp dir and mutated in place; the
//! fixture itself is never edited.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::semantic::{compile_module_schema, embedded, SemanticModule};
use quire_rs::{extract_filament_core, FilamentExtractionInput, Registry};
use serde_json::{json, Value};
use tempfile::TempDir;

type Mutate = Box<dyn Fn(&mut serde_yaml::Value, &Path)>;

fn fixture() -> PathBuf {
    quire_fixtures::module_ok_dir()
}

fn golden() -> Value {
    quire_fixtures::mapping_json("config-version.expected.json")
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

/// A mutable copy of module-ok. `mutate` edits the manifest (as YAML value)
/// and may touch files under `root`.
fn module(
    tmp: &TempDir,
    name: &str,
    mutate: impl FnOnce(&mut serde_yaml::Value, &Path),
) -> PathBuf {
    let root = tmp.path().join(name);
    copy_dir(&fixture(), &root);
    let manifest_path = root.join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["name"] = serde_yaml::Value::String(name.to_string());
    mutate(&mut manifest, &root);
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    root
}

fn semantic(m: &mut serde_yaml::Value) -> &mut serde_yaml::Mapping {
    m["semantic"].as_mapping_mut().unwrap()
}

fn entity_schema_ref(m: &mut serde_yaml::Value) -> &mut serde_yaml::Mapping {
    m["object_types"][0]["data_schema"]
        .as_mapping_mut()
        .unwrap()
}

/// Rewrite Entity.json, editing it.
fn edit_entity(root: &Path, edit: impl FnOnce(&mut Value)) {
    let file = root.join("schemas/Entity.json");
    let mut schema: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    edit(&mut schema);
    fs::write(&file, serde_json::to_vec(&schema).unwrap()).unwrap();
}

/// Point the fixture at another package.
fn retarget(m: &mut serde_yaml::Value, package: &str) {
    semantic(m).insert("package".into(), package.into());
}

fn load(root: &Path) -> Registry {
    Registry::load_module(root).unwrap()
}

#[trace("FR-069-AC-52")]
// opt-in nested field references are checked against the extracted Properties rows.
#[test]
fn schema_marked_nested_field_references_name_existing_properties_rows() {
    let case: Value = serde_json::from_slice(include_bytes!(
        "../fixtures/corpus_cases/plat-1445-property-field-reference.json"
    ))
    .expect("PLAT-1445 declarative corpus case");
    assert_eq!(case["issue_ref"], "PLAT-1445");
    assert_eq!(case["requirement"], "FR-069-AC-52");

    let tmp = TempDir::new().unwrap();
    let root = module(&tmp, "field-reference", |manifest, root| {
        let locator: serde_yaml::Value = serde_yaml::from_str(
            "from: frontmatter_field\npath: [records_access]\nrequired: false\n",
        )
        .unwrap();
        manifest["object_types"][0]["body_extraction"]["yield_pattern"]["match"]
            .as_mapping_mut()
            .unwrap()
            .insert("records_access".into(), locator);
        edit_entity(root, |schema| {
            schema["properties"]["records_access"] = json!({
                "$ref": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/RecordsAccess.json"
            });
        });
        let records_access = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/RecordsAccess.json",
            "type": "object",
            "$defs": {
                "propertyName": {"type": ["string", "integer"], "x-quire-property-field-reference": true}
            },
            "properties": {
                "actor_field": {"$ref": "#/$defs/propertyName"},
                "item_field": {"$ref": "#/$defs/propertyName"},
                "action_field": {"$ref": "#/$defs/propertyName"},
                "referenced_fields": {"type": "array", "items": {"$ref": "#/$defs/propertyName"}},
                "unmarked_field": {"oneOf": [
                    {"type": "integer", "x-quire-property-field-reference": true},
                    {"type": "string"}
                ]},
                "conditional_field": {"oneOf": [
                    {"type": "string", "x-quire-property-field-reference": true},
                    {"type": "integer"}
                ]},
                "conditional_values": {"type": "array", "items": {"oneOf": [
                    {"type": "string", "x-quire-property-field-reference": true},
                    {"type": "integer"}
                ]}}
            },
            "required": ["actor_field", "item_field", "action_field", "referenced_fields"],
            "additionalProperties": false
        });
        fs::write(
            root.join("schemas/RecordsAccess.json"),
            serde_json::to_vec_pretty(&records_access).unwrap(),
        )
        .unwrap();
    });
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let entity = registry.archetype("entity").unwrap();
    assert!(entity.property_field_references.iter().any(|plan| plan.path
        == [
            "records_access".to_string(),
            "referenced_fields".to_string(),
            "*".to_string()
        ]));
    assert!(entity.property_field_references.iter().any(|plan| {
        plan.path == ["records_access".to_string(), "unmarked_field".to_string()]
            && !plan.conditions.is_empty()
    }));

    let valid = case["document"].as_str().unwrap();
    let result = quire_rs::validate_document_in_registry(&registry, entity, valid);
    assert!(result.is_valid, "{:?}", result.errors);

    let mixed_array = valid.replace(
        "conditional_values: [action, 7]",
        "conditional_values: [action, 7, missing]",
    );
    let result = quire_rs::validate_document_in_registry(&registry, entity, &mixed_array);
    let finding = result
        .errors
        .iter()
        .find(|finding| finding.message.starts_with("semantic.record-invalid"))
        .expect("active string alternative in mixed array is enforced");
    assert!(
        finding.message.contains("conditional_values[2]"),
        "{}",
        finding.message
    );
    assert!(finding.message.contains("missing"), "{}", finding.message);

    let absent = case["valid_absent_optional_document"].as_str().unwrap();
    let result = quire_rs::validate_document_in_registry(&registry, entity, absent);
    assert!(result.is_valid, "{:?}", result.errors);

    for (member, value) in case["invalid_values"].as_object().unwrap() {
        let needle = match member.as_str() {
            "actor_field" => "actor_field: actor_reference",
            "item_field" => "item_field: item_reference",
            "action_field" => "action_field: action",
            _ => panic!("unrecognized corpus member {member}"),
        };
        let document = valid.replace(needle, &format!("{member}: {}", value.as_str().unwrap()));
        let result = quire_rs::validate_document_in_registry(&registry, entity, &document);
        let finding = result
            .errors
            .iter()
            .find(|finding| finding.message.starts_with("semantic.record-invalid"))
            .unwrap_or_else(|| panic!("{member}: {:?}", result.errors));
        assert!(finding.message.contains(member), "{}", finding.message);
        assert!(
            finding.message.contains(value.as_str().unwrap()),
            "{}",
            finding.message
        );
        let member_line = document
            .lines()
            .position(|line| line.trim_start().starts_with(&format!("{member}:")))
            .map(|line| line + 1);
        assert_eq!(finding.line, member_line, "{}", finding.message);
    }

    let non_string = valid.replace(
        "actor_field: actor_reference",
        &format!("actor_field: {}", case["non_string_value"]),
    );
    let result = quire_rs::validate_document_in_registry(&registry, entity, &non_string);
    let finding = result
        .errors
        .iter()
        .find(|finding| finding.message.starts_with("semantic.record-invalid"))
        .expect("non-string marked values are refused");
    assert!(
        finding.message.contains("actor_field"),
        "{}",
        finding.message
    );
    assert!(finding.message.contains("17"), "{}", finding.message);
    assert_eq!(finding.line, Some(7), "{}", finding.message);

    let array_invalid = valid.replace(
        "    - item_reference",
        &format!("    - {}", case["array_invalid_value"].as_str().unwrap()),
    );
    let result = quire_rs::validate_document_in_registry(&registry, entity, &array_invalid);
    let finding = result
        .errors
        .iter()
        .find(|finding| finding.message.starts_with("semantic.record-invalid"))
        .expect("invalid array member is refused");
    assert!(
        finding.message.contains("referenced_fields[1]"),
        "{}",
        finding.message
    );
    assert_eq!(finding.line, Some(12), "{}", finding.message);

    let selected_branch = valid.replace(
        "  conditional_field: action",
        "  conditional_field: missing_branch",
    );
    let result = quire_rs::validate_document_in_registry(&registry, entity, &selected_branch);
    let finding = result
        .errors
        .iter()
        .find(|finding| finding.message.starts_with("semantic.record-invalid"))
        .expect("active alternative marker is enforced");
    assert!(
        finding.message.contains("conditional_field"),
        "{}",
        finding.message
    );
}

/// The PLAT-1562 case: list-valued references and unknown marker values.
fn list_reference_case() -> Value {
    serde_json::from_slice(include_bytes!(
        "../fixtures/corpus_cases/plat-1562-property-field-list-reference.json"
    ))
    .expect("PLAT-1562 declarative corpus case")
}

/// module-ok with a `records_sink` block whose two members are marked `true`
/// and `categories`. The second marker also sits beside a `$ref` to a shape
/// marked `true`, so both apply to one member.
fn records_sink_module(tmp: &TempDir, name: &str, categories: &Value) -> PathBuf {
    module(tmp, name, |manifest, root| {
        let locator: serde_yaml::Value = serde_yaml::from_str(
            "from: frontmatter_field\npath: [records_sink]\nrequired: false\n",
        )
        .unwrap();
        manifest["object_types"][0]["body_extraction"]["yield_pattern"]["match"]
            .as_mapping_mut()
            .unwrap()
            .insert("records_sink".into(), locator);
        edit_entity(root, |schema| {
            schema["$defs"]["rowName"] =
                json!({"type": "string", "x-quire-property-field-reference": true});
            schema["properties"]["records_sink"] = json!({
                "type": "object",
                "properties": {
                    "sink_field": {"$ref": "#/$defs/rowName"},
                    "categories_field": {
                        "$ref": "#/$defs/rowName",
                        "x-quire-property-field-reference": categories
                    }
                },
                "additionalProperties": false
            });
        });
    })
}

/// The one finding on `document`, asserted to sit at `categories_field`.
fn only_categories_finding(registry: &Registry, document: &str) -> String {
    let entity = registry.archetype("entity").unwrap();
    let result = quire_rs::validate_document_in_registry(registry, entity, document);
    assert_eq!(result.errors.len(), 1, "{document}\n{:?}", result.errors);
    let finding = &result.errors[0];
    let line = document
        .lines()
        .position(|line| line.trim_start().starts_with("categories_field:"))
        .map(|line| line + 1);
    assert_eq!(finding.line, line, "{}", finding.message);
    assert!(
        finding
            .message
            .starts_with("semantic.record-invalid: declaration record property records_sink.categories_field value"),
        "{}",
        finding.message
    );
    finding.message.clone()
}

#[trace("FR-069-AC-53")]
// a "list" marker accepts a list row and refuses a scalar row, in both
// Properties forms; `true` on the same row is the control.
#[test]
fn list_marked_field_reference_names_a_list_valued_properties_row() {
    let case = list_reference_case();
    assert_eq!(case["issue_ref"], "PLAT-1562");
    for list in ["list_multiplicities", "scalar_multiplicities"] {
        assert!(!case[list].as_array().unwrap().is_empty(), "{list}");
    }
    let tmp = TempDir::new().unwrap();
    let registry = load(&records_sink_module(&tmp, "list-reference", &json!("list")));
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let entity = registry.archetype("entity").unwrap();

    for form in ["document", "fence_document"] {
        let template = case[form].as_str().unwrap();
        for multiplicity in case["list_multiplicities"].as_array().unwrap() {
            let document = template.replace("{multiplicity}", multiplicity.as_str().unwrap());
            let result = quire_rs::validate_document_in_registry(&registry, entity, &document);
            assert!(
                result.is_valid,
                "{form} {multiplicity}: {:?}",
                result.errors
            );
        }
        for multiplicity in case["scalar_multiplicities"].as_array().unwrap() {
            let document = template.replace("{multiplicity}", multiplicity.as_str().unwrap());
            let message = only_categories_finding(&registry, &document);
            assert!(
                message.contains("value \"data_categories\" names"),
                "{message}"
            );
            assert!(message.contains("is not a list"), "{message}");
        }
        let missing = case["missing_row"].as_str().unwrap();
        let document = template.replace("{multiplicity}", "0..*").replace(
            "categories_field: data_categories",
            &format!("categories_field: {missing}"),
        );
        let message = only_categories_finding(&registry, &document);
        assert!(
            message.contains(&format!("value \"{missing}\" does")),
            "{message}"
        );
        assert!(
            message.contains("does not name a Properties row"),
            "{message}"
        );
        assert!(!message.contains("is not a list"), "{message}");
    }

    // The control: with both members marked `true`, a scalar row is enough.
    let registry = load(&records_sink_module(&tmp, "row-reference", &json!(true)));
    let entity = registry.archetype("entity").unwrap();
    let document = case["document"]
        .as_str()
        .unwrap()
        .replace("{multiplicity}", "1..1");
    let result = quire_rs::validate_document_in_registry(&registry, entity, &document);
    assert!(result.is_valid, "{:?}", result.errors);
}

#[trace("FR-069-AC-54")]
// an unknown marker value refuses the archetype at load instead of turning the
// check off, on a property and in an alternative nothing else marks.
#[test]
fn unknown_field_reference_marker_value_is_refused_at_load() {
    let case = list_reference_case();
    let tmp = TempDir::new().unwrap();
    let alternative = |name: &str, marker: &Value| {
        let root = records_sink_module(&tmp, name, &json!("list"));
        edit_entity(&root, |schema| {
            schema["properties"]["records_sink"]["properties"]["region_field"] = json!({
                "anyOf": [
                    {"type": "integer"},
                    {"type": "string", "x-quire-property-field-reference": marker}
                ]
            });
        });
        root
    };
    for (index, marker) in [json!(true), json!("list")].iter().enumerate() {
        for root in [
            records_sink_module(&tmp, &format!("known-{index}"), marker),
            alternative(&format!("known-alternative-{index}"), marker),
        ] {
            let registry = load(&root);
            assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
        }
    }

    let unknown = case["unknown_marker_values"].as_array().unwrap();
    assert!(!unknown.is_empty());
    for (index, marker) in unknown.iter().enumerate() {
        for (root, member) in [
            (
                records_sink_module(&tmp, &format!("unknown-{index}"), marker),
                "records_sink.categories_field",
            ),
            (
                alternative(&format!("unknown-alternative-{index}"), marker),
                "records_sink.region_field",
            ),
        ] {
            let registry = load(&root);
            let reasons = reasons(&registry);
            assert_eq!(reasons.len(), 1, "{marker}: {reasons:?}");
            assert!(
                reasons[0]
                    .starts_with("semantic.invalid-value: object_types[entity].data_schema: "),
                "{marker}: {reasons:?}"
            );
            assert!(reasons[0].contains(member), "{marker}: {reasons:?}");
            assert!(
                reasons[0].contains(&marker.to_string()),
                "{marker}: {reasons:?}"
            );
            assert!(registry.archetype("entity").is_none());
        }
    }
}

/// `template` with every `"{marked}"` replaced by `schema`.
fn with_schema(template: &Value, schema: &Value) -> Value {
    match template {
        Value::String(text) if text == "{marked}" => schema.clone(),
        Value::Array(items) => items.iter().map(|v| with_schema(v, schema)).collect(),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), with_schema(value, schema)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// module-ok whose `records_sink` schema is `position` filled with `schema`,
/// beside the definitions the positions refer to.
fn position_module(tmp: &TempDir, name: &str, position: &Value, schema: &Value) -> PathBuf {
    let root = records_sink_module(tmp, name, &json!("list"));
    edit_entity(&root, |entity| {
        let mut anchored = schema.clone();
        anchored["$anchor"] = json!("rowAnchor");
        let mut listed = schema.clone();
        listed["$anchor"] = json!("listedAnchor");
        entity["$defs"] = json!({
            "outer": {"properties": {"inner": {"$ref": "#/$defs/marked"}}},
            "marked": schema,
            "anchored": anchored,
            "list": {"allOf": [listed]},
            "node": {"properties": {"name": schema, "parent": {"$ref": "#/$defs/node"}}}
        });
        entity["properties"]["records_sink"] = with_schema(position, schema);
    });
    root
}

#[trace("FR-069-AC-55")]
// a marker the check does not read refuses the archetype, whatever its value;
// the same position without the marker is the control.
#[test]
fn field_reference_marker_in_an_unread_position_is_refused_at_load() {
    let case = list_reference_case();
    let positions = case["unread_positions"].as_object().unwrap();
    assert!(!positions.is_empty());
    let tmp = TempDir::new().unwrap();
    for (index, (label, position)) in positions.iter().enumerate() {
        // A label may add a remark in parentheses to the keyword.
        let keyword = label.split(" (").next().unwrap();
        let plain = json!({"type": "string"});
        let registry = load(&position_module(
            &tmp,
            &format!("plain-{index}"),
            position,
            &plain,
        ));
        assert!(
            registry.failures().is_empty(),
            "{keyword}: {:?}",
            reasons(&registry)
        );
        for (value, marker) in [json!(true), json!("list"), json!("lst")]
            .iter()
            .enumerate()
        {
            let marked = json!({"type": "string", "x-quire-property-field-reference": marker});
            let name = format!("marked-{index}-{value}");
            let registry = load(&position_module(&tmp, &name, position, &marked));
            let reasons = reasons(&registry);
            assert_eq!(reasons.len(), 1, "{keyword} {marker}: {reasons:?}");
            // A recursive schema is read once, so its unknown value is found first.
            let expected = if keyword == "recursive $ref" && marker == "lst" {
                "\" is \"lst\"".to_string()
            } else {
                format!("is not read under {keyword} ")
            };
            assert!(
                reasons[0]
                    .starts_with("semantic.invalid-value: object_types[entity].data_schema: ")
                    && reasons[0].contains("of schema member \"records_sink")
                    && reasons[0].contains(&expected),
                "{keyword} {marker}: {reasons:?}"
            );
            assert!(registry.archetype("entity").is_none());
        }
    }

    // A list of `items` schemas exists before 2020-12: the inline form admits it.
    let inline = |name: &str, item: &str| {
        module(&tmp, name, |manifest, _| {
            manifest["object_types"][0]["data_schema"] = serde_yaml::from_str(&format!(
                "type: object\nproperties: {{rows: {{items: [{{{item}}}]}}}}\n"
            ))
            .unwrap();
        })
    };
    let registry = load(&inline("items-plain", "type: string"));
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let marked = "x-quire-property-field-reference: true";
    let refused = reasons(&load(&inline("items-marked", marked)));
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].contains("is not read under items of schema member \"rows\""),
        "{refused:?}"
    );

    for (index, marker) in [json!(true), json!("list"), json!("lst")]
        .iter()
        .enumerate()
    {
        let root = records_sink_module(&tmp, &format!("root-{index}"), &json!("list"));
        edit_entity(&root, |entity| {
            entity["x-quire-property-field-reference"] = marker.clone();
        });
        let reasons = reasons(&load(&root));
        assert_eq!(reasons.len(), 1, "{marker}: {reasons:?}");
        assert!(
            reasons[0].contains("is not read at the schema root"),
            "{reasons:?}"
        );
    }
}

#[trace("FR-069-AC-55")]
// a member that has the name of the extension, the name inside data, and a
// marked definition that nothing references are not misplaced markers.
#[test]
fn field_reference_name_that_is_not_a_marker_loads() {
    let tmp = TempDir::new().unwrap();
    let root = records_sink_module(&tmp, "not-a-marker", &json!("list"));
    let data = json!({"x-quire-property-field-reference": "data"});
    edit_entity(&root, |entity| {
        entity["$defs"]["unused"] =
            json!({"additionalProperties": {"x-quire-property-field-reference": "lst"}});
        entity["properties"]["records_sink"]["properties"]["region_field"] = json!({
            "properties": {"x-quire-property-field-reference": {"type": "string"}},
            "additionalProperties": {
                "properties": {"x-quire-property-field-reference": {"type": "string"}}
            },
            "default": data, "const": data, "enum": [data], "examples": [data]
        });
    });
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
}

#[trace("FR-069-AC-52")]
// a marker below an alternative applies to the members of that alternative.
#[test]
fn field_reference_marker_nested_below_an_alternative_is_enforced() {
    let case = list_reference_case();
    let tmp = TempDir::new().unwrap();
    let root = records_sink_module(&tmp, "nested-alternative", &json!("list"));
    edit_entity(&root, |entity| {
        let row = json!({"$ref": "#/$defs/rowName"});
        entity["properties"]["records_sink"]["properties"]["binding"] = json!({
            "oneOf": [
                {"type": "integer"},
                {"type": "object", "properties": {"role_field": row}},
                {"type": "array", "items": row}
            ]
        });
    });
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let entity = registry.archetype("entity").unwrap();
    let findings = |binding: &str| {
        let document = case["document"]
            .as_str()
            .unwrap()
            .replace("{multiplicity}", "0..*")
            .replace(
                "  sink_field:",
                &format!("  binding: {binding}\n  sink_field:"),
            );
        quire_rs::validate_document_in_registry(&registry, entity, &document)
            .errors
            .into_iter()
            .map(|error| error.message)
            .collect::<Vec<_>>()
    };
    for binding in ["7", "{role_field: occurred_at}", "[occurred_at]"] {
        assert_eq!(findings(binding), Vec::<String>::new(), "{binding}");
    }
    for (binding, member) in [
        ("{role_field: gone}", "records_sink.binding.role_field"),
        ("[occurred_at, gone]", "records_sink.binding[1]"),
    ] {
        let messages = findings(binding);
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(
            messages[0].contains(&format!("{member} value \"gone\" does not name")),
            "{messages:?}"
        );
    }
}

/// Assert that `records_sink.sink_field` is checked: a row loads and
/// validates, a missing row is the one finding.
fn assert_sink_field_is_checked(root: &Path) {
    let case = list_reference_case();
    let registry = load(root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let entity = registry.archetype("entity").unwrap();
    let valid = case["document"]
        .as_str()
        .unwrap()
        .replace("{multiplicity}", "0..*");
    let result = quire_rs::validate_document_in_registry(&registry, entity, &valid);
    assert!(result.is_valid, "{:?}", result.errors);
    let missing = valid.replace("sink_field: data_categories", "sink_field: gone");
    let result = quire_rs::validate_document_in_registry(&registry, entity, &missing);
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    let message = &result.errors[0].message;
    assert!(
        message.contains("records_sink.sink_field value") && message.contains("does not name"),
        "{message}"
    );
}

#[trace("FR-069-AC-52")]
// `%24` is `$`: the pointer names the same definition.
#[test]
fn field_reference_marker_behind_a_percent_encoded_pointer_is_enforced() {
    let tmp = TempDir::new().unwrap();
    let root = records_sink_module(&tmp, "encoded-pointer", &json!("list"));
    edit_entity(&root, |entity| {
        entity["properties"]["records_sink"]["properties"]["sink_field"] =
            json!({"$ref": "#/%24defs/rowName"});
    });
    assert_sink_field_is_checked(&root);
}

#[trace("FR-069-AC-52")]
// one `$ref` text names a different schema in each of two files.
#[test]
fn field_reference_marker_behind_equal_ref_texts_in_two_files_is_enforced() {
    let sink = "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Sink.json";
    let tmp = TempDir::new().unwrap();
    let root = records_sink_module(&tmp, "equal-ref-texts", &json!("list"));
    edit_entity(&root, |entity| {
        entity["$defs"]["block"] = json!({"$ref": sink});
        entity["properties"]["records_sink"] = json!({"$ref": "#/$defs/block"});
    });
    let marked = json!({"type": "string", "x-quire-property-field-reference": true});
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": sink,
        "$ref": "#/$defs/block",
        "$defs": {"block": {"type": "object", "properties": {"sink_field": marked}}}
    });
    fs::write(root.join("schemas/Sink.json"), schema.to_string()).unwrap();
    assert_sink_field_is_checked(&root);
}

/// The problem with `root`, which must be refused for its marker with
/// `expected` in the one reason.
fn marker_problem(root: &Path, expected: &str) -> Option<String> {
    let registry = load(root);
    let reasons = reasons(&registry);
    let is_refused = reasons.len() == 1
        && registry.archetype("entity").is_none()
        && reasons[0].starts_with(
            "semantic.invalid-value: object_types[entity].data_schema: \
             x-quire-property-field-reference ",
        )
        && reasons[0].contains(expected);
    (!is_refused).then(|| format!("{reasons:?}"))
}

/// Assert that `build` loads for an unmarked member schema and that it is
/// refused, with `expected` in the reason, for each value of the marker.
fn assert_only_marked_is_refused(
    label: &str,
    expected: &str,
    build: impl Fn(&str, &Value) -> PathBuf,
) {
    assert_each_marked_is_refused(label, &[expected; 3], build);
}

/// [`assert_only_marked_is_refused`] with a reason for each value.
fn assert_each_marked_is_refused(
    label: &str,
    expected: &[&str; 3],
    build: impl Fn(&str, &Value) -> PathBuf,
) {
    let plain = json!({"type": "string"});
    let registry = load(&build(&format!("{label}-plain"), &plain));
    assert!(
        registry.failures().is_empty(),
        "{label}: {:?}",
        reasons(&registry)
    );
    let mut problems = Vec::new();
    for (index, marker) in [json!(true), json!("list"), json!("lst")]
        .iter()
        .enumerate()
    {
        let marked = json!({"type": "string", "x-quire-property-field-reference": marker});
        let root = build(&format!("{label}-{index}"), &marked);
        let problem = marker_problem(&root, expected[index]);
        problems.extend(problem.map(|problem| format!("{label} {marker}: {problem}")));
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[trace("FR-069-AC-57")]
// a reference that the marker search does not follow, or a keyword that changes
// what references mean, refuses the archetype; without the marker it loads.
#[test]
fn reference_the_marker_search_does_not_follow_is_refused_at_load() {
    let tmp = TempDir::new().unwrap();
    let nested = format!("{BASE}/agent-ix/spec-objects-fixture/0.1.0/Nested.json");
    let string = json!({"type": "string"});
    let row = json!({"sink_field": {"$ref": "#/$defs/row"}});
    let own_id = format!("under $id \"{nested}\" of schema member \"records_sink\"");
    let cases = [
        // The pointer resolves in the schema that has its own `$id`.
        (
            "inner-pointer",
            json!({"$id": nested, "$defs": {"row": "{marked}"}, "properties": row}),
            string.clone(),
            own_id.as_str(),
        ),
        // The document root has another definition of the same name.
        (
            "wrong-definition",
            json!({"$id": nested, "$defs": {"row": string}, "properties": row}),
            json!("{marked}"),
            own_id.as_str(),
        ),
        (
            "pointer-through-id",
            json!({"properties": {"sink_field": {"$ref": "#/$defs/nested/$defs/row"}}}),
            string.clone(),
            "under $ref \"#/$defs/nested/$defs/row\" of schema member \"records_sink.sink_field\"",
        ),
        (
            "unread-id",
            json!({"additionalProperties": {
                "$id": nested, "$defs": {"row": string}, "properties": row
            }}),
            json!("{marked}"),
            own_id.as_str(),
        ),
        // The member with the anchor is not the marked one.
        (
            "anchor",
            json!({"properties": {"sink_field": {"$ref": "#plain"}, "zone_field": "{marked}"}}),
            json!({"$anchor": "plain", "type": "string"}),
            "under $ref \"#plain\" of schema member \"records_sink.sink_field\"",
        ),
        (
            "dynamic-ref",
            json!({"properties": {"sink_field": {"$dynamicRef": "#plain"}, "zone_field": "{marked}"}}),
            json!({"$dynamicAnchor": "plain", "type": "string"}),
            "under $dynamicRef \"#plain\" of schema member \"records_sink.sink_field\"",
        ),
        (
            "dynamic-anchor",
            json!({"properties": row, "$dynamicAnchor": "sink"}),
            json!("{marked}"),
            "under $dynamicAnchor \"sink\" of schema member \"records_sink\"",
        ),
        (
            "recursive-ref",
            json!({"properties": {"sink_field": {"$recursiveRef": "#"}, "zone_field": "{marked}"}}),
            string.clone(),
            "under $recursiveRef \"#\" of schema member \"records_sink.sink_field\"",
        ),
    ];
    for (label, sink, row, expected) in &cases {
        assert_only_marked_is_refused(label, expected, |name, schema| {
            let root = records_sink_module(&tmp, name, &json!("list"));
            edit_entity(&root, |entity| {
                entity["$defs"] = json!({
                    "row": with_schema(row, schema),
                    "nested": {"$id": "https://example.org/s/Inner.json", "$defs": {"row": schema}}
                });
                entity["properties"]["records_sink"] = with_schema(sink, schema);
            });
            root
        });
    }

    // A file whose `$id` is not the URL that names it.
    let file = format!("{BASE}/agent-ix/spec-objects-fixture/0.1.0/Sink.json");
    let expected = format!("in \"{file}\" with $id \"{nested}\"");
    assert_only_marked_is_refused("misnamed-file", &expected, |name, schema| {
        let root = records_sink_module(&tmp, name, &json!("list"));
        edit_entity(&root, |entity| {
            entity.as_object_mut().unwrap().remove("$defs");
            entity["properties"]["records_sink"] = json!({"$ref": file});
        });
        let sink = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": nested,
            "properties": {"sink_field": schema}
        });
        fs::write(root.join("schemas/Sink.json"), sink.to_string()).unwrap();
        root
    });
}

#[trace("FR-069-AC-57")]
// the name of the extension puts a document under the reference rule wherever
// it is a key; without the name the same schema loads.
#[test]
fn extension_name_that_marks_nothing_still_refuses_an_anchor_reference() {
    let tmp = TempDir::new().unwrap();
    let string = json!({"type": "string"});
    let plain = json!({"name": string});
    let named = json!({"x-quire-property-field-reference": string});
    let marked = json!({"x-quire-property-field-reference": true});
    for (label, properties, unused, is_refused) in [
        ("no-name", &plain, &string, false),
        ("property-name", &named, &string, true),
        ("unused-definition", &plain, &marked, true),
    ] {
        let root = records_sink_module(&tmp, label, &json!("list"));
        edit_entity(&root, |entity| {
            entity["$defs"] = json!({
                "plain": {"$anchor": "plain", "type": "string"},
                "unused": unused
            });
            entity["properties"]["records_sink"] = json!({"properties": {
                "sink_field": {"$ref": "#plain"},
                "zone_field": {"properties": properties}
            }});
        });
        let reasons = reasons(&load(&root));
        if !is_refused {
            assert!(reasons.is_empty(), "{label}: {reasons:?}");
            continue;
        }
        assert_eq!(reasons.len(), 1, "{label}: {reasons:?}");
        assert!(
            reasons[0].starts_with("semantic.invalid-value: object_types[entity].data_schema: ")
                && reasons[0].contains(
                    "is not read under $ref \"#plain\" of schema member \"records_sink.sink_field\""
                ),
            "{label}: {reasons:?}"
        );
    }
}

#[trace("FR-069-AC-57")]
// the inline form can hold a relative `$ref`, an absolute one to an `$id`
// inside the document, and the draft-04 `id`.
#[test]
fn inline_reference_the_marker_search_does_not_follow_is_refused_at_load() {
    let tmp = TempDir::new().unwrap();
    let inline = |name: &str, schema: Value| {
        module(&tmp, name, |manifest, _| {
            manifest["object_types"][0]["data_schema"] = serde_yaml::to_value(schema).unwrap();
        })
    };
    let id = "https://example.org/s/Row.json";
    for (label, reference) in [("relative", "Row.json"), ("inner-id", id)] {
        let expected = format!("under $ref \"{reference}\" of schema member \"sink_field\"");
        assert_only_marked_is_refused(label, &expected, |name, schema| {
            let mut row = schema.clone();
            row["$id"] = json!(id);
            inline(
                name,
                json!({
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "$id": "https://example.org/s/Root.json",
                    "$defs": {"row": row},
                    "properties": {"sink_field": {"$ref": reference}}
                }),
            )
        });
    }
    let expected = format!("under id \"{id}\" of schema member \"sink_field\"");
    assert_only_marked_is_refused("draft-04", &expected, |name, schema| {
        let row = json!({"id": id, "properties": {"name": schema}});
        inline(
            name,
            json!({
                "$schema": "http://json-schema.org/draft-04/schema#",
                "properties": {"sink_field": row}
            }),
        )
    });
    let unused = json!({
        "$schema": "http://json-schema.org/draft-04/schema#",
        "definitions": {"unused": {"id": id}},
        "properties": {"sink_field": {"x-quire-property-field-reference": true}}
    });
    let expected = format!("under id \"{id}\" below the schema root");
    assert_marker_is_refused("draft-04", &inline("draft-04", unused), &expected);
    // `id` has no meaning after draft-04.
    let mut row = json!({"type": "string", "x-quire-property-field-reference": true});
    row["id"] = json!(id);
    let registry = load(&inline(
        "id-draft-07",
        json!({"properties": {"sink_field": row}}),
    ));
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
}

/// Assert that `root` is refused for its marker, with `expected` in the reason.
fn assert_marker_is_refused(label: &str, root: &Path, expected: &str) {
    assert_eq!(marker_problem(root, expected), None, "{label}");
}

/// module-ok whose `sink_field` refers to the shipped file Sink.json, holding
/// `file`, beside a definition with the `$id` `id`, holding `definition`.
fn shadowed_file_module(
    tmp: &TempDir,
    name: &str,
    id: &str,
    definition: &Value,
    file: &Value,
) -> PathBuf {
    let url = format!("{BASE}/agent-ix/spec-objects-fixture/0.1.0/Sink.json");
    let root = records_sink_module(tmp, name, &json!("list"));
    let mut definition = definition.clone();
    definition["$id"] = json!(id);
    edit_entity(&root, |entity| {
        entity["$defs"] = json!({"Sink": definition});
        entity["properties"]["records_sink"] = json!({"properties": {"sink_field": {"$ref": url}}});
    });
    let mut file = file.clone();
    file["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    file["$id"] = json!(url);
    fs::write(root.join("schemas/Sink.json"), file.to_string()).unwrap();
    root
}

/// The two ways to give a definition the URL of the shipped file Sink.json.
fn sink_ids() -> [(&'static str, String); 2] {
    [
        (
            "absolute",
            format!("{BASE}/agent-ix/spec-objects-fixture/0.1.0/Sink.json"),
        ),
        ("relative", "Sink.json".to_string()),
    ]
}

#[trace("FR-069-AC-57")]
// the validator reads the definition and the search would read the file.
#[test]
fn marker_in_a_definition_with_the_url_of_a_shipped_file_is_refused() {
    let tmp = TempDir::new().unwrap();
    let string = json!({"type": "string"});
    for (kind, id) in &sink_ids() {
        let expected = format!("is not read under $id \"{id}\" below the schema root");
        assert_only_marked_is_refused(kind, &expected, |name, schema| {
            shadowed_file_module(&tmp, name, id, schema, &string)
        });
    }
}

#[trace("FR-069-AC-57")]
// the search would read the marker in the file, which the validator does not use.
#[test]
fn marker_in_a_shipped_file_behind_a_definition_with_its_url_is_refused() {
    let tmp = TempDir::new().unwrap();
    let string = json!({"type": "string"});
    for (kind, id) in &sink_ids() {
        let expected = format!("is not read under $id \"{id}\" below the schema root");
        let expected = [expected.as_str(), &expected, "is \"lst\""];
        assert_each_marked_is_refused(kind, &expected, |name, schema| {
            shadowed_file_module(&tmp, name, id, &string, schema)
        });
    }
}

#[trace("FR-069-AC-57")]
// a `$schema` below the root changes which keywords count: here the draft-04
// `id` gives the definition the URL of the shipped file.
#[test]
fn schema_dialect_below_the_root_is_refused_beside_a_marker() {
    let draft_04 = "http://json-schema.org/draft-04/schema#";
    let url = format!("{BASE}/agent-ix/spec-objects-fixture/0.1.0/Sink.json");
    let tmp = TempDir::new().unwrap();
    let expected = format!("is not read under $schema \"{draft_04}\" below the schema root");
    assert_only_marked_is_refused("dialect", &expected, |name, schema| {
        let root = records_sink_module(&tmp, name, &json!("list"));
        let mut definition = schema.clone();
        definition["$schema"] = json!(draft_04);
        definition["id"] = json!(url);
        edit_entity(&root, |entity| {
            entity["$defs"] = json!({"Sink": definition});
            entity["properties"]["records_sink"] =
                json!({"properties": {"sink_field": {"$ref": url}}});
        });
        let file = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": url,
            "type": "string"
        });
        fs::write(root.join("schemas/Sink.json"), file.to_string()).unwrap();
        root
    });
}

#[trace("FR-069-AC-57")]
// every `$id` of a schema below the root is refused beside a marker, used or
// not; a name or data that looks like one is not.
#[test]
fn id_below_the_root_is_refused_wherever_it_is_a_schema() {
    let tmp = TempDir::new().unwrap();
    let id = "https://example.org/s/Inner.json";
    let inner = json!({"$id": id, "type": "string"});
    let build = |name: &str, definitions: &Value| {
        let root = records_sink_module(&tmp, name, &json!("list"));
        edit_entity(&root, |entity| {
            entity["$defs"]["more"] = definitions.clone();
        });
        root
    };
    for (name, definitions) in [
        ("definition", json!({"$defs": {"default": inner}})),
        ("old-definition", json!({"definitions": {"enum": inner}})),
        ("property", json!({"properties": {"const": inner}})),
        ("list", json!({"allOf": [{"type": "string"}, inner]})),
        ("unread", json!({"not": inner})),
    ] {
        let expected = format!("is not read under $id \"{id}\" below the schema root");
        assert_marker_is_refused(name, &build(name, &definitions), &expected);
    }
    let root = build(
        "not-an-id",
        &json!({
            "properties": {
                "$id": {"type": "string"}, "id": {"type": "string"}, "$schema": {"type": "string"}
            },
            "id": id, "const": inner, "default": inner, "enum": [inner], "examples": [inner]
        }),
    );
    assert_sink_field_is_checked(&root);

    // In another file of the module.
    let url = format!("{BASE}/agent-ix/spec-objects-fixture/0.1.0/Sink.json");
    let root = build("other-file", &json!({"$ref": url}));
    let file = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": url,
        "$defs": {"inner": inner}
    });
    fs::write(root.join("schemas/Sink.json"), file.to_string()).unwrap();
    assert_marker_is_refused("other-file", &root, &format!("under $id \"{id}\""));
}

/// module-ok with `schema` as the inline `data_schema` of its entity.
#[cfg(feature = "resolve-file")]
fn inline_module(tmp: &TempDir, name: &str, schema: &Value) -> PathBuf {
    module(tmp, name, |manifest, _| {
        manifest["object_types"][0]["data_schema"] = serde_yaml::to_value(schema).unwrap();
    })
}

/// Write `schema` to a file below `root`, the module that will name it, and
/// return its `file:` URL.
#[cfg(feature = "resolve-file")]
fn write_file_url(root: &Path, name: &str, schema: &Value) -> String {
    fs::create_dir_all(root).unwrap();
    let path = root.join(name);
    fs::write(&path, schema.to_string()).unwrap();
    format!("file://{}", path.display())
}

#[cfg(feature = "resolve-file")]
#[trace("FR-069-AC-57")]
// the validator reads a `file:` URL and the search does not, so the marker may
// be neither in that file nor beside it.
#[test]
fn marker_in_or_beside_a_file_that_only_the_validator_reads_is_refused() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("files");
    let row = format!("file://{}", root.join("row.json").display());
    let member = json!({"properties": {"sink_field": {"$ref": row}}});
    let expected = format!("under $ref \"{row}\" of schema member \"sink_field\"");
    assert_only_marked_is_refused("in-file", &expected, |_, schema| {
        write_file_url(&root, "row.json", schema);
        inline_module(&tmp, "files", &member)
    });
    write_file_url(&root, "row.json", &json!({"type": "integer"}));
    assert_only_marked_is_refused("beside-file", &expected, |_, schema| {
        let mut member = member.clone();
        member["properties"]["zone_field"] = schema.clone();
        inline_module(&tmp, "files", &member)
    });
}

#[cfg(feature = "resolve-file")]
#[trace("FR-069-AC-57")]
// the marker is in a file that another file names, behind a definition that
// nothing references: the search does not come near it.
#[test]
fn marker_in_a_file_behind_another_file_is_refused() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("files");
    let first = format!("file://{}", root.join("first.json").display());
    let expected = format!("is not read in \"{first}\", referenced below the schema root");
    assert_only_marked_is_refused("behind-file", &expected, |_, schema| {
        let second = write_file_url(&root, "second.json", schema);
        write_file_url(&root, "first.json", &json!({"$ref": second}));
        let unused = json!({"definitions": {"row": {"$ref": first}}});
        inline_module(&tmp, "files", &unused)
    });
}

#[cfg(feature = "resolve-file")]
#[trace("FR-069-AC-57")]
// without the name of the extension, what the loader accepts does not change.
#[test]
fn inline_schema_without_a_marker_keeps_its_files_and_ids() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("files");
    let integer = write_file_url(&root, "integer.json", &json!({"type": "integer"}));
    let meta = write_file_url(
        &root,
        "meta.json",
        &json!({"$id": "https://example.org/meta"}),
    );
    let member = json!({"sink_field": {"$ref": integer}});
    let inner = json!({"$id": "https://example.org/s/Inner.json", "type": "integer"});
    for schema in &[
        json!({"properties": member}),
        json!({"$schema": meta, "properties": member}),
        json!({"$id": "Root.json", "properties": member}),
        json!({"$id": "https://example.org/s/Root.json", "definitions": {"row": inner},
            "properties": {"sink_field": {"$ref": "Inner.json"}}}),
    ] {
        let registry = load(&inline_module(&tmp, "files", schema));
        assert!(
            registry.failures().is_empty(),
            "{schema}: {:?}",
            reasons(&registry)
        );
        let entity = registry.archetype("entity").unwrap();
        let validator = entity.data_validator().unwrap();
        assert!(validator.is_valid(&json!({"sink_field": 7})), "{schema}");
        assert!(!validator.is_valid(&json!({"sink_field": "x"})), "{schema}");
    }
}

const IMPORTED: &str = "https://schemas.agent-ix.org/agent-ix/other/1.0.0/RowName.json";

/// [`records_sink_module`] with `IMPORTED` in a package it declares.
fn importing_sink_module(tmp: &TempDir, name: &str, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let root = records_sink_module(tmp, name, &json!("list"));
    let path = root.join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&path).unwrap()).unwrap();
    let imports = serde_yaml::from_str("agent-ix/other: 1.0.0").unwrap();
    semantic(&mut manifest).insert("imports".into(), imports);
    fs::write(&path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    edit_entity(&root, edit);
    root
}

#[trace("FR-069-AC-57")]
// references the search does follow, or may skip, beside a marked member.
#[test]
fn followed_and_imported_references_load_beside_a_marker() {
    let tmp = TempDir::new().unwrap();
    let root = importing_sink_module(&tmp, "followed", |entity| {
        let own = entity["$id"].as_str().unwrap().to_string();
        let properties = &mut entity["properties"]["records_sink"]["properties"];
        properties["sink_field"] = json!({"$ref": format!("{own}#/$defs/rowName")});
        properties["imported_field"] = json!({"$ref": IMPORTED});
        properties["core"] = json!({"$ref": format!("{BASE}/semantic-core/0.0.1/FieldDecl.json")});
    });
    assert_sink_field_is_checked(&root);
}

#[trace("FR-069-AC-52")]
// a member beside the marked one refers to a declared import or to a schema
// outside `$defs`; the alternative keeps both meanings.
#[test]
fn alternative_with_a_marker_keeps_its_references() {
    let case = list_reference_case();
    let tmp = TempDir::new().unwrap();
    let pointer = "#/properties/records_sink/properties/plain~1name";
    let marked = json!({"type": "string", "x-quire-property-field-reference": true});
    for (index, (keyword, reference, has_id)) in [
        ("anyOf", IMPORTED, true),
        ("oneOf", IMPORTED, true),
        ("anyOf", pointer, true),
        ("oneOf", pointer, true),
        ("anyOf", pointer, false),
    ]
    .into_iter()
    .enumerate()
    {
        for (kind, role) in [("plain", &json!({"type": "string"})), ("marked", &marked)] {
            let label = format!("{keyword} {reference} {kind}");
            let root = importing_sink_module(&tmp, &format!("{kind}-{index}"), |entity| {
                entity["$defs"]["rowName"] = json!({"type": "string"});
                let properties = &mut entity["properties"]["records_sink"]["properties"];
                properties["categories_field"] = json!({"type": "string"});
                properties["plain/name"] = json!({"type": "string"});
                properties["binding"] = json!({keyword: [
                    {"type": "object", "properties": {"size": {"type": "integer"}}, "required": ["size"]},
                    {"type": "object", "properties": {"role": role, "other": {"$ref": reference}}, "required": ["other"]}
                ]});
                if !has_id {
                    entity.as_object_mut().unwrap().remove("$id");
                }
            });
            let registry = load(&root);
            assert!(
                registry.failures().is_empty(),
                "{label}: {:?}",
                reasons(&registry)
            );
            let entity = registry.archetype("entity").unwrap();
            let findings = |binding: &str| {
                let document = case["document"]
                    .as_str()
                    .unwrap()
                    .replace("{multiplicity}", "0..*")
                    .replace(
                        "  sink_field:",
                        &format!("  binding: {binding}\n  sink_field:"),
                    );
                quire_rs::validate_document_in_registry(&registry, entity, &document)
                    .errors
                    .into_iter()
                    .map(|error| error.message)
                    .collect::<Vec<_>>()
            };
            let none = Vec::<String>::new();
            assert_eq!(findings("{role: occurred_at, other: x}"), none, "{label}");
            // The alternative does not apply: `other` is absent.
            assert_eq!(findings("{role: gone, size: 1}"), none, "{label}");
            let missing = findings("{role: gone, other: x}");
            if kind == "plain" {
                assert_eq!(missing, none, "{label}");
            } else {
                assert_eq!(missing.len(), 1, "{label}: {missing:?}");
                assert!(
                    missing[0].contains("records_sink.binding.role value \"gone\" does not name"),
                    "{label}: {missing:?}"
                );
            }
            // `plain/name` is a string, so 7 makes the alternative not apply.
            if reference == pointer {
                let messages = findings("{role: gone, other: 7}");
                assert!(
                    !messages.is_empty() && messages.iter().all(|m| !m.contains("does not name")),
                    "{label}: {messages:?}"
                );
            }
        }
    }
}

#[trace("FR-069-AC-56")]
// Filament extraction applies the same check and the same refusals.
#[test]
fn filament_extraction_checks_marked_field_references() {
    let case = list_reference_case();
    let extract = |marker: &Value, member: &Value, value: &str, multiplicity: &str| {
        let mut schema: Value =
            serde_json::from_slice(&fs::read(fixture().join("schemas/Entity.json")).unwrap())
                .unwrap();
        schema["properties"]["records_sink"] = with_schema(
            member,
            &json!({"type": "string", "x-quire-property-field-reference": marker}),
        );
        let context = json!({ "contractVersion": "1.0.0", "package": "agent-ix/spec-objects-fixture", "exports": ["entity"], "imports": {} });
        let mut snapshot = entity_snapshot(schema, Some(context));
        snapshot["bodyExtraction"] = json!({"yield_pattern": {"match": {"records_sink": {
            "from": "frontmatter_field", "path": ["records_sink"], "required": false
        }}}});
        let mut input = snapshot_input(vec![snapshot]);
        input.markdown = case["document"]
            .as_str()
            .unwrap()
            .replace("{multiplicity}", multiplicity)
            .replace(
                "categories_field: data_categories",
                &format!("categories_field: {value}"),
            );
        let line = input
            .markdown
            .lines()
            .position(|line| line.contains("categories_field:"))
            .map(|line| line + 1);
        let result = extract_filament_core(input);
        let errors: Vec<_> = result
            .diagnostics
            .iter()
            .filter(|d| d.severity == "error")
            .cloned()
            .collect();
        let extracted = result.nodes.iter().any(|n| n.object_type == "entity");
        (errors, extracted, line)
    };
    let member = json!({"properties": {"categories_field": "{marked}"}});

    for (marker, multiplicity) in [(json!(true), "1..1"), (json!("list"), "0..*")] {
        let (errors, extracted, _) = extract(&marker, &member, "data_categories", multiplicity);
        assert!(errors.is_empty(), "{marker}: {errors:?}");
        assert!(extracted);
    }
    for (marker, value, problem) in [
        (
            json!(true),
            "gone",
            "value \"gone\" does not name a Properties row",
        ),
        (
            json!("list"),
            "data_categories",
            "value \"data_categories\" names a Properties row that is not a list",
        ),
    ] {
        let (errors, _, line) = extract(&marker, &member, value, "1..1");
        assert_eq!(errors.len(), 1, "{marker}: {errors:?}");
        assert_eq!(errors[0].code, "semantic.record-invalid");
        assert!(
            errors[0]
                .message
                .contains(&format!("records_sink.categories_field {problem}")),
            "{errors:?}"
        );
        assert_eq!(errors[0].locus.as_ref().map(|locus| locus.line), line);
    }
    // An unreadable row is one diagnostic at the row, not a missing reference.
    let (errors, _, _) = extract(&json!(true), &member, "data_categories", "many");
    assert!(
        errors.iter().all(|d| !d.message.contains("Properties row")),
        "{errors:?}"
    );

    let unread = json!({"additionalProperties": "{marked}"});
    for (marker, member) in [(json!("lst"), &member), (json!(true), &unread)] {
        let (errors, extracted, _) = extract(&marker, member, "data_categories", "0..*");
        assert_eq!(errors.len(), 1, "{marker}: {errors:?}");
        assert_eq!(errors[0].code, "semantic.invalid-value");
        assert!(!extracted, "{marker}");
    }
}

fn reasons(registry: &Registry) -> Vec<String> {
    registry
        .failures()
        .iter()
        .map(|f| f.reason.clone())
        .collect()
}

fn codes(registry: &Registry) -> Vec<String> {
    reasons(registry)
        .iter()
        .map(|r| r.split(':').next().unwrap().to_string())
        .collect()
}

fn semantic_diagnostics(registry: &Registry) -> Vec<(String, String)> {
    registry
        .diagnostics()
        .iter()
        .filter_map(|d| match d {
            quire_rs::Diagnostic::Semantic { code, message, .. } => {
                Some((code.clone(), message.clone()))
            }
            _ => None,
        })
        .collect()
}

#[trace("FR-069-AC-1")]
// a valid block and a reference schema load; the resolved
// validator accepts the golden declaration set. (`validate_document` over an
// entity artifact joins this row in Task-018, when `fields[]` is extracted.)
#[test]
fn valid_block_and_reference_schema_load() {
    let tmp = tempfile::tempdir().unwrap();
    let module_name = "spec-objects-fixture";
    let root = module(&tmp, module_name, |_, _| {});
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let sem: &SemanticModule = registry.semantic_module(module_name).expect("block");
    assert_eq!(sem.package, "agent-ix/spec-objects-fixture");
    assert_eq!(sem.exports, vec!["entity".to_string()]);
    assert_eq!(sem.legacy_forms, "warning");
    let entity = registry.archetype("entity").unwrap();
    let golden = golden();
    let validator = entity.data_validator().expect("resolved data schema");
    let record = json!({ "fields": golden["fields"], "clauses": golden["clauses"] });
    assert!(
        validator.is_valid(&record),
        "golden declaration set validates"
    );
    assert!(!validator.is_valid(&json!({ "fields": [{ "name": "x" }] })));
}

#[trace("FR-069-AC-2")]
// version refusals come first and alone.
#[test]
fn unsupported_versions_are_refused_first() {
    let tmp = tempfile::tempdir().unwrap();
    let root = module(&tmp, "v2", |m, _| {
        semantic(m).insert("contract_version".into(), "2.0.0".into());
        semantic(m).insert("bogus".into(), 1.into()); // would be unknown-key, never reached
    });
    let registry = load(&root);
    let codes = codes(&registry);
    assert!(!codes.is_empty());
    assert!(
        codes
            .iter()
            .all(|c| c == "semantic.unsupported-contract-version"),
        "{codes:?}"
    );
    assert!(registry.semantic_module("v2").is_none());
    assert!(
        registry.archetype("entity").is_none(),
        "no archetype loads as an empty model"
    );
}

/// Move the fixture's `entity` into `artifact_types` and add a second
/// archetype `entity2` under `archetypes`.
fn spread_across_sections(m: &mut serde_yaml::Value) {
    let entity = m["object_types"][0].clone();
    let mut second = entity.clone();
    second["name"] = "entity2".into();
    m["artifact_types"] = serde_yaml::Value::Sequence(vec![entity]);
    m["archetypes"] = serde_yaml::Value::Sequence(vec![second]);
    m["object_types"] = serde_yaml::Value::Sequence(Vec::new());
}

#[trace("FR-069-AC-2")]
#[test]
fn refused_block_fails_every_archetype_in_every_section() {
    let tmp = tempfile::tempdir().unwrap();
    let root = module(&tmp, "spread", |m, _| {
        spread_across_sections(m);
        semantic(m).insert("contract_version".into(), "2.0.0".into());
    });
    let registry = load(&root);
    assert_eq!(codes(&registry).len(), 2, "{:?}", reasons(&registry));
    assert!(codes(&registry)
        .iter()
        .all(|c| c == "semantic.unsupported-contract-version"));
    assert!(registry.archetype("entity").is_none());
    assert!(registry.archetype("entity2").is_none());
}

#[trace("FR-069-AC-6")]
#[test]
fn inline_schema_warning_names_the_declaring_section() {
    let tmp = tempfile::tempdir().unwrap();
    let root = module(&tmp, "inline-section", |m, _| {
        let mut inline = m["object_types"][0].clone();
        inline["data_schema"] = serde_yaml::from_str("type: object").unwrap();
        m["artifact_types"] = serde_yaml::Value::Sequence(vec![inline]);
        m["object_types"] = serde_yaml::Value::Sequence(Vec::new());
    });
    let registry = load(&root);
    let paths: Vec<&str> = registry
        .diagnostics()
        .iter()
        .filter_map(|d| match d {
            quire_rs::Diagnostic::Semantic { code, path, .. }
                if code == "semantic.inline-data-schema" =>
            {
                Some(path.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(paths, ["artifact_types[entity].data_schema"]);
}

#[trace("FR-069-AC-3")]
#[test]
fn exported_artifact_type_is_a_declared_module_type() {
    let tmp = tempfile::tempdir().unwrap();
    let root = module(&tmp, "spec-artifact-fixture", |m, _| {
        m["artifact_types"] = m["object_types"].clone();
        m["object_types"] = serde_yaml::Value::Sequence(Vec::new());
    });
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(registry.archetype("entity").is_some());
}

#[trace("FR-069-AC-3")]
// block-shape refusals name the key or value.
#[test]
fn block_shape_refusals_name_the_offender() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: Vec<(&str, Mutate, &str, &str)> = vec![
        (
            "unknown-key",
            Box::new(|m, _| {
                semantic(m).insert("extra".into(), 1.into());
            }),
            "semantic.unknown-key",
            "extra",
        ),
        (
            "export-undeclared",
            Box::new(|m, _| {
                semantic(m).insert(
                    "exports".into(),
                    serde_yaml::Value::Sequence(vec!["entity".into(), "ghost".into()]),
                );
            }),
            "semantic.export-undeclared",
            "ghost",
        ),
        (
            "bad-package",
            Box::new(|m, _| {
                semantic(m).insert("package".into(), "ix://agent-ix/x".into());
            }),
            "semantic.invalid-package",
            "ix://agent-ix/x",
        ),
        (
            "bad-target",
            Box::new(|m, _| {
                semantic(m).insert(
                    "targets".into(),
                    serde_yaml::Value::Sequence(vec!["go".into()]),
                );
            }),
            "semantic.unknown-target",
            "go",
        ),
    ];
    for (name, mutate, code, value) in cases {
        let root = module(&tmp, name, mutate);
        let registry = load(&root);
        let r = reasons(&registry);
        assert!(
            r.iter().any(|x| x.starts_with(code) && x.contains(value)),
            "{name}: {r:?}"
        );
        assert!(
            registry.archetype("entity").is_none(),
            "{name}: refused module loads no type"
        );
    }
}

#[trace("FR-069-AC-4")]
// reference-form refusals name path and reason; the mixed form is ambiguous.
#[test]
fn reference_form_refusals() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside.json");
    fs::write(&outside, "{}").unwrap();
    let cases: Vec<(&str, Mutate, &str)> = vec![
        (
            "missing",
            Box::new(|_, root| fs::remove_file(root.join("schemas/Entity.json")).unwrap()),
            "semantic.data-schema-missing",
        ),
        (
            "not-json",
            Box::new(|_, root| {
                fs::write(root.join("schemas/Entity.json"), "{ nope").unwrap();
            }),
            "semantic.data-schema-not-json",
        ),
        (
            "no-schema-keyword",
            Box::new(|_, root| {
                edit_entity(root, |s| {
                    s.as_object_mut().unwrap().remove("$schema");
                })
            }),
            "semantic.data-schema-not-schema",
        ),
        (
            "dotdot",
            Box::new(|m, _| {
                entity_schema_ref(m).insert("schema".into(), "../outside.json".into());
            }),
            "semantic.data-schema-escape",
        ),
        (
            "symlink",
            Box::new({
                let outside = outside.clone();
                move |_, root| {
                    let f = root.join("schemas/Entity.json");
                    fs::remove_file(&f).unwrap();
                    std::os::unix::fs::symlink(&outside, &f).unwrap();
                }
            }),
            "semantic.data-schema-escape",
        ),
        // Refused for what they are written as, though each stays inside.
        (
            "absolute",
            Box::new(|m, root| {
                let file = root.join("schemas/Entity.json").display().to_string();
                entity_schema_ref(m).insert("schema".into(), file.into());
            }),
            "semantic.data-schema-escape",
        ),
        (
            "url",
            Box::new(|m, _| {
                entity_schema_ref(m).insert("schema".into(), "file:schemas/Entity.json".into());
            }),
            "semantic.data-schema-escape",
        ),
        (
            "backslash",
            Box::new(|m, _| {
                entity_schema_ref(m).insert("schema".into(), "\\schemas\\Entity.json".into());
            }),
            "semantic.data-schema-escape",
        ),
        (
            "mixed",
            Box::new(|m, _| {
                entity_schema_ref(m).insert("type".into(), "object".into());
            }),
            "semantic.data-schema-ambiguous",
        ),
    ];
    for (name, mutate, code) in cases {
        let root = module(&tmp, name, mutate);
        let registry = load(&root);
        let r = reasons(&registry);
        assert!(r.iter().any(|x| x.starts_with(code)), "{name}: {r:?}");
        if code != "semantic.data-schema-ambiguous" {
            assert!(
                r.iter()
                    .any(|x| x.contains("Entity.json") || x.contains("outside.json")),
                "{name} names the path: {r:?}"
            );
        }
        assert!(registry.archetype("entity").is_none(), "{name}");
    }
}

fn fields_items(schema: &mut Value) -> &mut Value {
    &mut schema["properties"]["fields"]["items"]
}

#[trace("FR-069-AC-5")]
// `$ref` rules: any-version core ref resolves, unshipped, outside, cycle; self fragment ok.
#[test]
fn ref_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = module(&tmp, "core-version", |_, root| {
        edit_entity(root, |s| {
            *fields_items(s) = json!({ "$ref": "https://schemas.agent-ix.org/semantic-core/0.2.0/FieldDecl.json" });
        })
    });
    // The version segment of a semantic-core `$ref` is not consulted: it
    // resolves to the embedded bundle's file of that name.
    let r = reasons(&load(&root));
    assert!(r.is_empty(), "{r:?}");

    let root = module(&tmp, "unshipped", |_, root| {
        edit_entity(root, |s| {
            *fields_items(s) = json!({ "$ref": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Missing.json" });
        })
    });
    let r = reasons(&load(&root));
    assert!(
        r.iter()
            .any(|x| x.starts_with("semantic.schema-ref-unshipped") && x.contains("Missing.json")),
        "{r:?}"
    );

    let root = module(&tmp, "outside", |_, root| {
        edit_entity(root, |s| {
            *fields_items(s) = json!({ "$ref": "https://example.org/x.json" });
        })
    });
    let r = reasons(&load(&root));
    assert!(
        r.iter()
            .any(|x| x.starts_with("semantic.schema-ref-unshipped") && x.contains("example.org")),
        "{r:?}"
    );

    let root = module(&tmp, "cycle", |_, root| {
        fs::write(
            root.join("schemas/Other.json"),
            serde_json::to_vec(&json!({
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "$id": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Other.json",
                "type": "object",
                "properties": { "back": { "$ref": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Entity.json" } }
            }))
            .unwrap(),
        )
        .unwrap();
        edit_entity(root, |s| {
            s["properties"]["other"] = json!({ "$ref": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Other.json" });
        });
    });
    let r = reasons(&load(&root));
    assert!(
        r.iter()
            .any(|x| x.starts_with("semantic.schema-ref-cycle") && x.contains("Other.json")),
        "{r:?}"
    );

    let root = module(&tmp, "self-fragment", |_, root| {
        edit_entity(root, |s| {
            s["$defs"] = json!({ "marker": { "type": "string" } });
            s["properties"]["marker"] = json!({ "$ref": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Entity.json#/$defs/marker" });
        })
    });
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(registry
        .archetype("entity")
        .unwrap()
        .data_validator()
        .unwrap()
        .is_valid(&json!({ "fields": [], "marker": "x" })));
}

#[trace("FR-069-CON-1")]
// the resolver has no fetch path and reads only the module and the bundle.
#[test]
fn resolver_reads_no_network_and_nothing_outside_the_module() {
    let source = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/semantic/resolver.rs"),
    )
    .unwrap();
    assert!(
        !source.contains("reqwest") && !source.contains("ureq") && !source.contains("std::net")
    );
    assert!(
        !source.contains("std::fs"),
        "a module file is read through the one module reader"
    );
    assert!(
        !source.contains("with_resolver"),
        "no schema-library resolver callback"
    );
    // The pure in-memory path (what the `wasm` feature runs): an `https://`
    // `$ref` outside both bundles is refused, never fetched.
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/agent-ix/x/0.1.0/T.json",
        "properties": { "f": { "$ref": "https://example.org/remote.json" } }
    });
    let err = compile_module_schema(
        &schema,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/x/0.1.0/",
    )
    .err()
    .unwrap();
    assert_eq!(err.code, "semantic.schema-ref-unshipped");
    // Bundle-only references compile from memory.
    let ok = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/agent-ix/x/0.1.0/T.json",
        "properties": { "f": { "$ref": format!("https://schemas.agent-ix.org/semantic-core/{}/FieldDecl.json", embedded::embedded_semantic_core_version()) } }
    });
    let validator = compile_module_schema(
        &ok,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/x/0.1.0/",
    )
    .unwrap();
    assert!(validator.is_valid(&json!({ "f": { "name": "id", "type": { "target": { "kind": "KernelScalar", "value": "UUID" } } } })));
    assert!(!validator.is_valid(&json!({ "f": { "name": "id" } })));
}

#[trace("FR-069-AC-6")]
// inline data_schema under a block warns; without a block it is silent.
#[test]
fn inline_schema_warns_only_under_a_block() {
    let tmp = tempfile::tempdir().unwrap();
    let root = module(&tmp, "inline-warn", |_, _| {});
    let registry = load(&root);
    let diags = semantic_diagnostics(&registry);
    assert!(
        diags
            .iter()
            .any(|(c, m)| c == "semantic.inline-data-schema" && m.contains("enumeration")),
        "{diags:?}"
    );

    let root = module(&tmp, "no-block", |m, _| {
        m.as_mapping_mut().unwrap().remove("semantic");
        m["object_types"][0]["data_schema"] = serde_yaml::from_str("type: object").unwrap();
    });
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(semantic_diagnostics(&registry).is_empty());
    assert!(registry.semantic_module("no-block").is_none());
    // The reference form without a block is refused, never compiled as a schema.
    let root = module(&tmp, "ref-no-block", |m, _| {
        m.as_mapping_mut().unwrap().remove("semantic");
    });
    let r = reasons(&load(&root));
    assert!(
        r.iter()
            .any(|x| x.starts_with("semantic.data-schema-reference-without-block")),
        "{r:?}"
    );
}

fn snapshot_input(object_types: Vec<Value>) -> FilamentExtractionInput {
    serde_json::from_value(json!({
        "projectId": "p", "documentId": "d", "artifactId": "a", "relPath": "spec/FR-006.md",
        "repoName": "config-service", "org": "agent-ix",
        "markdown": "---\nid: FR-006\ntitle: ConfigVersion\nobject: entity\n---\n# FR-006\n",
        "objectTypes": object_types
    }))
    .unwrap()
}

fn entity_snapshot(data_schema: Value, semantic: Option<Value>) -> Value {
    let mut v = json!({ "name": "entity", "dataSchema": data_schema, "allowedLinks": {}, "bodyExtraction": null, "hasPlugin": false, "moduleId": "m" });
    if let Some(s) = semantic {
        v["semantic"] = s;
    }
    v
}

#[trace("FR-069-AC-7")]
// a Filament snapshot with the reference form is refused; inline + context extracts.
#[test]
fn filament_snapshot_reference_form_is_refused() {
    let reference = json!({ "schema": "schemas/Entity.json" });
    let result = extract_filament_core(snapshot_input(vec![entity_snapshot(reference, None)]));
    assert!(result.diagnostics.iter().any(|d| d.code == "semantic.data-schema-unresolved-reference" && d.severity == "error"), "{:?}", result.diagnostics);
    // The document-level artifact node (FR-045 fallback) may remain; no node
    // of the refused object type is produced.
    assert!(
        result.nodes.iter().all(|n| n.object_type != "entity"),
        "{:?}",
        result.nodes
    );
    assert!(!result
        .diagnostics
        .iter()
        .any(|d| d.code == "unknown_object_type"));

    let inline: Value =
        serde_json::from_slice(&fs::read(fixture().join("schemas/Entity.json")).unwrap()).unwrap();
    let context = json!({ "contractVersion": "1.0.0", "package": "agent-ix/spec-objects-fixture", "exports": ["entity"], "imports": {} });
    let result = extract_filament_core(snapshot_input(vec![entity_snapshot(
        json!({ "type": "object" }),
        Some(context.clone()),
    )]));
    assert!(
        result.nodes.iter().any(|n| n.object_type == "entity"),
        "{:?}",
        result.diagnostics
    );
    // A bundle-referencing schema compiles through the vendored bundle and
    // validates the declaration record: the golden table passes, a bare
    // document fails it with `semantic.record-invalid`.
    let mut input = snapshot_input(vec![entity_snapshot(inline.clone(), Some(context.clone()))]);
    input.markdown = quire_fixtures::mapping_fixture("config-version.table.md");
    let result = extract_filament_core(input);
    assert!(
        !result.diagnostics.iter().any(|d| d.severity == "error"),
        "{:?}",
        result.diagnostics
    );
    let result =
        extract_filament_core(snapshot_input(vec![entity_snapshot(inline, Some(context))]));
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "semantic.record-invalid"),
        "{:?}",
        result.diagnostics
    );
}

#[trace("FR-072-AC-4")]
// unsupported snapshot versions are refused before any node is produced.
#[test]
fn filament_snapshot_unsupported_versions_are_refused() {
    let code = "semantic.unsupported-contract-version";
    let context = json!({ "contractVersion": "2.0.0", "package": "agent-ix/x" });
    let result = extract_filament_core(snapshot_input(vec![entity_snapshot(
        json!({ "type": "object" }),
        Some(context),
    )]));
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == code && d.severity == "error"),
        "{code}: {:?}",
        result.diagnostics
    );
    assert!(
        result.nodes.iter().all(|n| n.object_type != "entity"),
        "{code}: {:?}",
        result.nodes
    );
}

#[trace("FR-069-AC-15")]
// two packages exporting one type: the later sorted root is refused, with no
// archetype collision after it; a refused module claims none of its exports;
// disjoint exports load all; the outcome does not depend on search-root order.
#[test]
fn duplicate_export_refuses_the_later_module() {
    fn exports(m: &mut serde_yaml::Value, names: &[&str]) {
        let list = names.iter().map(|n| serde_yaml::Value::from(*n)).collect();
        semantic(m).insert("exports".into(), serde_yaml::Value::Sequence(list));
    }
    fn pkg(m: &mut serde_yaml::Value, name: &str, names: &[&str]) {
        retarget(m, &format!("agent-ix/{name}"));
        exports(m, names);
    }

    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "a-first", |m, _| pkg(m, "a-first", &["entity"]));
    module(&tmp, "b-second", |m, _| pkg(m, "b-second", &["entity"]));
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    let r = reasons(&registry);
    assert!(
        r.iter().any(|x| x.starts_with("semantic.duplicate-export")
            && x.contains("entity")
            && x.contains("a-first")),
        "{r:?}"
    );
    assert!(registry.semantic_module("a-first").is_some());
    assert!(registry.semantic_module("b-second").is_none());
    assert!(registry.archetype_in_module("b-second", "entity").is_none());
    assert!(
        !registry
            .diagnostics()
            .iter()
            .any(|d| matches!(d, quire_rs::Diagnostic::DuplicateArchetype { .. })),
        "{:?}",
        registry.diagnostics()
    );

    // b-second is refused for `entity`, so it claims no `enumeration`.
    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "a-first", |m, _| pkg(m, "a-first", &["entity"]));
    module(&tmp, "b-second", |m, _| {
        pkg(m, "b-second", &["entity", "enumeration"])
    });
    module(&tmp, "c-third", |m, _| pkg(m, "c-third", &["enumeration"]));
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.semantic_module("a-first").is_some());
    assert!(registry.semantic_module("b-second").is_none());
    assert!(registry.semantic_module("c-third").is_some());
    assert_eq!(reasons(&registry).len(), 2, "{:?}", reasons(&registry));

    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "a-first", |m, _| pkg(m, "a-first", &["entity"]));
    module(&tmp, "b-second", |m, _| {
        pkg(m, "b-second", &["enumeration"])
    });
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.semantic_module("a-first").is_some());
    assert!(registry.semantic_module("b-second").is_some());
    assert!(reasons(&registry).is_empty(), "{:?}", reasons(&registry));

    // Two search roots, each holding one module, in both orders.
    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "a-first", |m, _| pkg(m, "a-first", &["entity"]));
    module(&tmp, "b-second", |m, _| pkg(m, "b-second", &["entity"]));
    let (r1, r2) = (tmp.path().join("r1"), tmp.path().join("r2"));
    fs::create_dir_all(&r1).unwrap();
    fs::create_dir_all(&r2).unwrap();
    fs::rename(tmp.path().join("a-first"), r1.join("a-first")).unwrap();
    fs::rename(tmp.path().join("b-second"), r2.join("b-second")).unwrap();
    for roots in [[r1.as_path(), r2.as_path()], [r2.as_path(), r1.as_path()]] {
        let registry = Registry::load_from(&roots).unwrap();
        assert!(registry.semantic_module("a-first").is_some(), "{roots:?}");
        assert!(registry.semantic_module("b-second").is_none(), "{roots:?}");
    }
}

#[trace("FR-069-AC-10")]
// cross-module: duplicate package, unresolved import, import cycle.
#[test]
fn cross_module_checks() {
    // `load_from` takes search roots holding module directories.
    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "a-first", |_, _| {});
    module(&tmp, "b-second", |_, _| {});
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    let r = reasons(&registry);
    assert!(
        r.iter()
            .any(|x| x.starts_with("semantic.duplicate-package") && x.contains("a-first")),
        "{r:?}"
    );
    assert!(registry.semantic_module("a-first").is_some());
    assert!(
        registry.semantic_module("b-second").is_none(),
        "later sorted root refused"
    );
    assert!(registry.archetype_in_module("b-second", "entity").is_none());

    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "needy", |m, _| {
        retarget(m, "agent-ix/needy");
        semantic(m).insert(
            "imports".into(),
            serde_yaml::from_str("{ 'agent-ix/other': '0.2.0' }").unwrap(),
        );
    });
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let diags = semantic_diagnostics(&registry);
    assert!(
        diags.iter().any(|(c, m)| c == "semantic.import-unresolved"
            && m.contains("agent-ix/other@0.2.0")
            && m.contains("none")),
        "{diags:?}"
    );

    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "x-cycle", |m, _| {
        retarget(m, "agent-ix/x");
        semantic(m).insert(
            "imports".into(),
            serde_yaml::from_str("{ 'agent-ix/y': '0.1.0' }").unwrap(),
        );
    });
    module(&tmp, "y-cycle", |m, _| {
        retarget(m, "agent-ix/y");
        semantic(m).insert("exports".into(), serde_yaml::Value::Sequence(vec![]));
        semantic(m).insert(
            "imports".into(),
            serde_yaml::from_str("{ 'agent-ix/x': '0.1.0' }").unwrap(),
        );
    });
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    let r = reasons(&registry);
    assert!(
        r.iter().any(|x| x.starts_with("semantic.import-cycle")
            && x.contains("agent-ix/x")
            && x.contains("agent-ix/y")),
        "{r:?}"
    );
    assert!(
        registry.semantic_module("x-cycle").is_none()
            && registry.semantic_module("y-cycle").is_none()
    );
}

#[trace("FR-069-AC-11")]
// inline parts serve the reference form from the `schemas` map.
#[test]
fn inline_parts_resolve_the_reference_form() {
    let manifest = fs::read(fixture().join("manifest.yaml")).unwrap();
    let entity = fs::read_to_string(fixture().join("schemas/Entity.json")).unwrap();
    let mut schemas = BTreeMap::new();
    schemas.insert("schemas/Entity.json".to_string(), entity.clone());
    let registry = Registry::from_inline_parts(&manifest, &schemas).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));

    // Missing from the map: refused as missing, never read from disk.
    let registry = Registry::from_inline_parts(&manifest, &BTreeMap::new()).unwrap();
    assert!(
        codes(&registry).contains(&"semantic.data-schema-missing".to_string()),
        "{:?}",
        reasons(&registry)
    );

    // A key that is not a plain relative path is an escape, even when the map
    // holds it.
    for key in ["../Entity.json", "/Entity.json", "file:Entity.json"] {
        let text = String::from_utf8(manifest.clone())
            .unwrap()
            .replace("schemas/Entity.json", key);
        let mut escaped = BTreeMap::new();
        escaped.insert(key.to_string(), entity.clone());
        let registry = Registry::from_inline_parts(text.as_bytes(), &escaped).unwrap();
        assert!(
            codes(&registry).contains(&"semantic.data-schema-escape".to_string()),
            "{key}: {:?}",
            reasons(&registry)
        );
    }
}

/// The golden table with an `abstract` flag and a `## Values` table.
fn featured_document() -> String {
    quire_fixtures::mapping_fixture("config-version.table.md")
        .replace("type: FR\n", "type: FR\nabstract: true\n")
        + "\n## Values\n\n| Value | Description |\n|---|---|\n| draft | |\n"
}

fn values_locator() -> Value {
    json!({ "from": "table_row", "under_section": "Values", "assert": { "columns": ["Value", "Description"] } })
}

#[trace("FR-069-AC-12")]
// `semantic.mappings` is recorded on the loaded module.
#[test]
fn mappings_are_recorded() {
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp, "mapped", |m, _| {
        semantic(m).insert("mappings".into(), vec!["abstract-types", "presence"].into());
    });
    let registry = load(&root);
    let module = registry.semantic_module("mapped").unwrap();
    assert_eq!(module.mappings, ["abstract-types", "presence"]);
    let registry = load(&fixture());
    assert!(registry
        .semantic_module("spec-objects-fixture")
        .unwrap()
        .mappings
        .is_empty());
}

#[trace("FR-075-AC-9")]
// validate_document and Filament extraction read a declared feature and
// refuse an undeclared one, from the manifest alone.
#[test]
fn surfaces_gate_model_features_on_the_manifest() {
    let doc = featured_document();
    let tmp = TempDir::new().unwrap();
    let refusals = |registry: &Registry| {
        let entity = registry.archetype("entity").unwrap();
        let result = quire_rs::validate_document_in_registry(registry, entity, &doc);
        result
            .errors
            .into_iter()
            .filter(|e| e.message.starts_with("semantic.feature-not-extractable"))
            .map(|e| e.message)
            .collect::<Vec<_>>()
    };
    let declared = module(&tmp, "declared", |m, _| {
        semantic(m).insert("mappings".into(), vec!["abstract-types"].into());
        let locator = serde_yaml::to_value(values_locator()).unwrap();
        m["object_types"][0]["body_extraction"]["yield_pattern"]["match"]
            .as_mapping_mut()
            .unwrap()
            .insert("values".into(), locator);
    });
    assert_eq!(refusals(&load(&declared)), Vec::<String>::new());
    let bare = refusals(&load(&fixture()));
    assert_eq!(bare.len(), 2, "{bare:?}");
    assert!(bare.iter().all(|m| m.contains("<document>")), "{bare:?}");
    assert!(
        bare.iter().any(|m| m.contains("abstract-types")),
        "{bare:?}"
    );
    assert!(bare.iter().any(|m| m.contains("values")), "{bare:?}");

    let context = |mappings: &[&str]| json!({ "contractVersion": "1.0.0", "package": "agent-ix/spec-objects-fixture", "exports": ["entity"], "imports": {}, "mappings": mappings });
    let run = |mappings: &[&str], body_extraction: Value| {
        let mut object_type = entity_snapshot(json!({ "type": "object" }), Some(context(mappings)));
        object_type["bodyExtraction"] = body_extraction;
        let mut input = snapshot_input(vec![object_type]);
        input.markdown = doc.clone();
        let result = extract_filament_core(input);
        let node = result
            .nodes
            .iter()
            .find(|n| n.object_type == "entity")
            .cloned();
        (result, node)
    };
    let dsl = json!({ "yield_pattern": { "match": { "values": values_locator() } } });
    let (result, node) = run(&["abstract-types"], dsl.clone());
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| d.code == "semantic.feature-not-extractable"),
        "{:?}",
        result.diagnostics
    );
    let data: Value = serde_json::from_str(&node.unwrap().data_json).unwrap();
    let model = &data["semantic"]["model"];
    assert_eq!(model["abstract"]["value"], true, "{data:#}");
    assert_eq!(model["values"][0]["value"], "draft");

    let (result, node) = run(&[], dsl);
    let refused: Vec<&str> = result
        .diagnostics
        .iter()
        .filter(|d| d.code == "semantic.feature-not-extractable")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].contains("abstract-types") && refused[0].contains("spec/FR-006.md"));
    let data: Value = serde_json::from_str(&node.unwrap().data_json).unwrap();
    assert!(data["semantic"].get("model").is_none(), "{data:#}");
    assert_eq!(
        data["semantic"]["availability"]["model"]["state"],
        "unavailable"
    );
}

/// A Rust caller gates model tables through the public context builder and
/// gets the record the JSON adapter returns for the same request.
#[trace("FR-075-AC-10")]
#[test]
fn rust_callers_gate_model_tables_through_the_public_context() {
    use quire_rs::extract::dsl::ExtractionDsl;
    use quire_rs::semantic::python_entry::extract_semantic_json;
    use quire_rs::semantic::{extract_semantic, BundleIndex, RequiredSections, SemanticContext};

    let doc = featured_document().replace("abstract: true\n", "");
    let dsl = json!({ "yield_pattern": { "match": { "values": values_locator() } } });
    let typed: ExtractionDsl = serde_json::from_value(dsl.clone()).unwrap();
    let module = SemanticModule {
        contract_version: "1.0.0".into(),
        package: "agent-ix/spec-objects-fixture".into(),
        exports: vec!["entity".into()],
        imports: BTreeMap::new(),
        import_types: BTreeMap::new(),
        targets: Vec::new(),
        compatibility_posture: "additive".into(),
        legacy_forms: "warning".into(),
        mappings: Vec::new(),
    };
    let bare = SemanticContext::new(module, "spec/FR-006.md", BundleIndex::default())
        .with_source_identity("ix://agent-ix/fixture/spec");
    let gated = bare.clone().with_body_extraction(&typed);
    let required = RequiredSections::default();

    let record = extract_semantic(&doc, &gated, &required);
    let model = record
        .model
        .as_ref()
        .expect("the declared Values table extracts");
    let values: Vec<&str> = model
        .values
        .iter()
        .flatten()
        .map(|v| v.value.as_str())
        .collect();
    assert_eq!(values, ["draft"]);
    assert!(
        !record
            .diagnostics
            .iter()
            .any(|d| d.code == "semantic.feature-not-extractable"),
        "{:?}",
        record.diagnostics
    );

    let adapter = extract_semantic_json(&json!({
        "markdown": doc,
        "module": { "contractVersion": "1.0.0", "package": "agent-ix/spec-objects-fixture", "exports": ["entity"] },
        "path": "spec/FR-006.md",
        "sourceIdentity": "ix://agent-ix/fixture/spec",
        "bodyExtraction": dsl,
    }))
    .unwrap();
    assert_eq!(record, adapter, "the typed path and the adapter agree");

    // The control: no `body_extraction`, so the table is refused.
    let refused = extract_semantic(&doc, &bare, &required);
    assert!(refused.model.is_none());
    assert!(
        refused
            .diagnostics
            .iter()
            .any(|d| d.code == "semantic.feature-not-extractable"),
        "{:?}",
        refused.diagnostics
    );
}

/// `RequiredSections::from_extraction` marks exactly the headings a required
/// locator sits under, wherever the locator is declared: `match`,
/// `per_match`, an `emit_edges` target, or a fallback-chain member. Each DSL
/// is authored JSON with the module key names, so a serde rename fails here.
#[trace("FR-075-AC-11")]
#[test]
fn required_sections_read_every_locator_of_the_typed_dsl() {
    use quire_rs::extract::dsl::ExtractionDsl;
    use quire_rs::semantic::RequiredSections;

    let sections = |properties, invariants, operations| RequiredSections {
        properties,
        invariants,
        operations,
    };
    let cases = [
        (
            "match: defaulted and explicit `required`, a fallback chain",
            json!({ "yield_pattern": { "match": {
                "fields": { "from": "table_row", "under_section": "Properties" },
                "rules": [
                    { "from": "list_item", "after_heading": "Invariants", "required": false },
                    { "from": "section_body", "after_heading": "Invariants" }
                ],
                "ops": { "from": "code_block", "under_section": "Operations", "required": false },
                "id": { "from": "frontmatter_field", "path": ["id"] }
            } } }),
            sections(true, true, false),
        ),
        (
            "per_match: a required Operations locator",
            json!({ "yield_pattern": {
                "iterate_over": { "section_path": ["Operations"], "kind": "heading" },
                "per_match": {
                    "body": { "from": "code_block", "under_section": "Operations", "required": true },
                    "fields": { "from": "table_row", "under_section": "Properties", "required": false }
                }
            } }),
            sections(false, false, true),
        ),
        (
            "emit_edges: a locator target, beside a static one",
            json!({
                "yield_pattern": { "match": {
                    "id": { "from": "frontmatter_field", "path": ["id"] }
                } },
                "emit_edges": [
                    { "type": "references", "target": { "from": "table_row", "under_section": "Properties" } },
                    { "type": "references", "target": [
                        { "from": "heading", "level": 1 },
                        { "from": "list_item", "under_section": "Invariants" }
                    ] },
                    { "type": "references", "target": "FR-001" }
                ]
            }),
            sections(true, true, false),
        ),
    ];
    for (case, authored, expected) in cases {
        let typed: ExtractionDsl = serde_json::from_value(authored)
            .unwrap_or_else(|e| panic!("{case}: the authored DSL deserializes: {e}"));
        assert_eq!(
            RequiredSections::from_extraction(&typed),
            expected,
            "{case}"
        );
    }
}

/// The golden table with its prose `## Relationships` replaced by a table of
/// `rows`.
fn related_document(rows: &str) -> String {
    quire_fixtures::mapping_fixture("config-version.table.md").replace(
        "- `overlay`: belongs_to → ConfigOverlay (FR-005)\n",
        &format!("| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n{rows}"),
    )
}

/// The fixture module with the `relationships` token, `references` and
/// `contains` edge types, and an entity whose role satisfies `references`.
fn related_registry(tmp: &TempDir) -> Registry {
    let root = module(tmp, "related", |m, _| {
        semantic(m).insert("mappings".into(), vec!["relationships"].into());
        m["edge_types"] = serde_yaml::from_str(
            "references: { description: r, category: traceability }\n\
             contains: { description: c, category: structural, inverse: part_of }\n",
        )
        .unwrap();
        m["roles"] = serde_yaml::from_str("domain-object: { description: d }\n").unwrap();
        let entity = m["object_types"][0].as_mapping_mut().unwrap();
        entity.insert(
            "roles".into(),
            serde_yaml::from_str("[domain-object]").unwrap(),
        );
        entity.insert(
            "allowed_links".into(),
            serde_yaml::from_str("{ references: [domain-object], contains: [enumeration] }")
                .unwrap(),
        );
    });
    load(&root)
}

/// The bundle the related documents belong to.
const BUNDLE_PACKAGE: &str = "agent-ix/config-service";

/// The `relationships` errors and warnings of `result`.
fn relationship_findings(result: quire_rs::ValidationResult) -> (Vec<String>, Vec<String>) {
    let messages = |m: Vec<String>| {
        m.into_iter()
            .filter(|m| m.contains("relationships"))
            .collect::<Vec<_>>()
    };
    (
        messages(result.errors.into_iter().map(|e| e.message).collect()),
        messages(result.warnings.into_iter().map(|w| w.message).collect()),
    )
}

#[trace("FR-076-AC-13")]
// validate_document checks relationship rows against the loaded registry's
// edge_types, roles, and allowed_links; Filament and the Python entry, which
// carry no vocabulary, report `no-relation-vocabulary`.
#[test]
fn surfaces_supply_the_relation_vocabulary() {
    let tmp = TempDir::new().unwrap();
    let registry = related_registry(&tmp);
    let entity = registry.archetype("entity").unwrap();
    let findings = |doc: &str| {
        relationship_findings(quire_rs::validate_document_in_bundle(
            &registry,
            entity,
            doc,
            BUNDLE_PACKAGE,
            None,
        ))
    };

    // The own id satisfies `references` through the entity's role, so the
    // row lowers with no finding; a bare id this surface cannot check lowers
    // with the `no-bundle-index` advisory.
    let (errors, warnings) = findings(&related_document(
        "| predecessor | references | FR-006 | 0..1 |\n| overlay | references | FR-005 | 1..1 |\n",
    ));
    assert_eq!(errors, Vec::<String>::new());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("semantic.unresolved-target") && warnings[0].contains("FR-005"),
        "{warnings:?}"
    );

    // The registry's vocabulary refuses: an unregistered verb, an inverse
    // label, and an own-id target outside `contains`'s allowed_links.
    let (errors, _) = findings(&related_document(
        "| a | holds | FR-006 | 1 |\n| b | part_of | FR-006 | 1 |\n| c | contains | FR-006 | 1 |\n",
    ));
    assert_eq!(errors.len(), 3, "{errors:?}");
    for (message, verb) in errors.iter().zip(["holds", "part_of", "contains"]) {
        assert!(message.contains(verb), "{message}");
    }
    assert!(errors[1].contains("`contains`"), "{errors:?}");

    // Filament: the snapshot carries no edge_types or roles.
    let doc = related_document("| overlay | references | FR-005 | 1..1 |\n");
    let context = json!({ "contractVersion": "1.0.0", "package": "agent-ix/spec-objects-fixture", "exports": ["entity"], "imports": {}, "mappings": ["relationships"] });
    let mut input = snapshot_input(vec![entity_snapshot(
        json!({ "type": "object" }),
        Some(context.clone()),
    )]);
    input.markdown = doc.clone();
    let result = extract_filament_core(input);
    let advisory: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|d| d.code == "semantic.relationships-no-vocabulary")
        .collect();
    assert_eq!(advisory.len(), 1, "{:?}", result.diagnostics);
    let node = result
        .nodes
        .iter()
        .find(|n| n.object_type == "entity")
        .unwrap();
    let data: Value = serde_json::from_str(&node.data_json).unwrap();
    assert_eq!(
        data["semantic"]["availability"]["relations"],
        json!({ "state": "unavailable", "reason": "no-relation-vocabulary", "lossy": false })
    );
    assert!(data["semantic"].get("relations").is_none(), "{data:#}");

    // Python entry without `relationVocabulary`.
    let record = quire_rs::semantic::python_entry::extract_semantic_json(&json!({
        "markdown": doc,
        "module": context,
        "path": "spec/FR-006.md",
    }))
    .unwrap();
    let record = serde_json::to_value(record).unwrap();
    assert_eq!(
        record["availability"]["relations"]["reason"],
        "no-relation-vocabulary"
    );
    assert!(record.get("relations").is_none());
}

#[trace("FR-076-AC-24")]
#[test]
fn imported_relationship_targets_resolve_and_refuse_wrong_kinds() {
    use quire_rs::semantic::python_entry::extract_semantic_json;

    let target = "ix://agent-ix/role-fixture/role-1";
    let markdown = format!(
        "---\nid: assignment-1\nobject: role_assignment\n---\n\n# Assignment\n\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n| assigned_role | assigned_role | {target} | 1 |\n"
    );
    let mut request = json!({
        "markdown": markdown,
        "path": "spec/assignment.md",
        "sourceIdentity": "ix://agent-ix/assignment-fixture/spec",
        "module": {
            "contractVersion": "1.0.0",
            "package": "agent-ix/assignment-fixture",
            "imports": { "agent-ix/role-fixture": "*" },
            "mappings": ["relationships"]
        },
        "bundle": {
            "package": "agent-ix/assignment-fixture",
            "importedArtifacts": [{
                "package": "agent-ix/role-fixture",
                "id": "role-1",
                "object": "role_spec",
                "sourceSpan": {
                    "sourceIdentity": "ix://agent-ix/role-fixture/spec",
                    "path": "spec/role.md",
                    "startLine": 7,
                    "startColumn": 1,
                    "endLine": 7,
                    "endColumn": 22
                }
            }]
        },
        "relationVocabulary": {
            "objectType": "role_assignment",
            "edgeTypes": { "assigned_role": { "category": "governance" } },
            "roles": { "role_spec": [] },
            "allowedLinks": { "role_assignment": { "assigned_role": ["role_spec"] } }
        }
    });

    let valid = serde_json::to_value(extract_semantic_json(&request).unwrap()).unwrap();
    assert_eq!(valid["resolvedReferences"].as_array().unwrap().len(), 1);
    let resolved = &valid["resolvedReferences"][0];
    assert_eq!(resolved["identity"], target);
    assert_eq!(resolved["referenceSpan"]["path"], "spec/assignment.md");
    assert_eq!(resolved["referenceSpan"]["startLine"], 12);
    assert_eq!(resolved["targetSpan"]["path"], "spec/role.md");
    assert_eq!(resolved["targetSpan"]["startLine"], 7);

    request["bundle"]["importedArtifacts"][0]["object"] = json!("capability");
    let wrong_kind = serde_json::to_value(extract_semantic_json(&request).unwrap()).unwrap();
    let refusal = wrong_kind["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|diagnostic| diagnostic["code"] == "semantic.reference-kind-mismatch")
        .unwrap();
    assert_eq!(refusal["reason"], "wrong-kind");
    assert_eq!(refusal["sourceSpan"]["path"], "spec/assignment.md");
    assert_eq!(refusal["sourceSpan"]["startLine"], 12);
    assert_eq!(refusal["targetSpan"]["path"], "spec/role.md");
    assert_eq!(refusal["targetSpan"]["startLine"], 7);
    assert!(wrong_kind["resolvedReferences"].is_null());

    request["bundle"]["importedArtifacts"][0]["id"] = json!("another-role");
    request["bundle"]["importedArtifacts"][0]["object"] = json!("role_spec");
    let missing = serde_json::to_value(extract_semantic_json(&request).unwrap()).unwrap();
    let refusal = missing["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|diagnostic| diagnostic["code"] == "semantic.invalid-model-cell")
        .unwrap();
    assert_eq!(refusal["reason"], "target-not-id");
    assert_eq!(refusal["sourceSpan"]["path"], "spec/assignment.md");
    assert_eq!(refusal["sourceSpan"]["startLine"], 12);
    assert!(refusal.get("targetSpan").is_none());

    request["bundle"]["importedArtifacts"] = json!([]);
    let unindexed = serde_json::to_value(extract_semantic_json(&request).unwrap()).unwrap();
    assert!(unindexed["diagnostics"].as_array().unwrap().is_empty());
    assert!(unindexed.get("resolvedReferences").is_none());
    assert_eq!(
        unindexed["relations"][0]["target"],
        "ix://agent-ix/role-fixture/role-1"
    );
    assert_eq!(unindexed["availability"]["relations"]["state"], "available");
}

#[trace("FR-076-AC-15")]
// validate_document qualifies targets under the caller's bundle package,
// never the module's; with no bundle package the feature is unavailable
// with `no-bundle-package`.
#[test]
fn validate_document_qualifies_under_the_bundle_package() {
    let tmp = TempDir::new().unwrap();
    let registry = related_registry(&tmp);
    let entity = registry.archetype("entity").unwrap();
    let in_bundle = |doc: &str| {
        relationship_findings(quire_rs::validate_document_in_bundle(
            &registry,
            entity,
            doc,
            BUNDLE_PACKAGE,
            None,
        ))
    };
    let with_frontmatter = |target: &str, row_target: &str| {
        related_document(&format!("| overlay | references | {row_target} | 1..1 |\n")).replacen(
            "type: FR\n",
            &format!("type: FR\nrelationships:\n  - target: \"{target}\"\n    type: references\n"),
            1,
        )
    };

    // An own-package identity lowers with the no-bundle-index advisory.
    let (errors, warnings) = in_bundle(&related_document(
        "| overlay | references | ix://agent-ix/config-service/FR-005 | 1..1 |\n",
    ));
    assert_eq!(errors, Vec::<String>::new());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("semantic.unresolved-target"),
        "{warnings:?}"
    );

    // A bare id qualifies under the bundle package: the frontmatter
    // duplicate is caught across the bare and `ix://` forms, both ways.
    for (frontmatter, row) in [
        (
            "ix://agent-ix/config-service/spec/functional/FR-005",
            "FR-005",
        ),
        ("FR-005", "ix://agent-ix/config-service/FR-005"),
    ] {
        let (errors, _) = in_bundle(&with_frontmatter(frontmatter, row));
        assert_eq!(errors.len(), 1, "{frontmatter} / {row}: {errors:?}");
        assert!(
            errors[0].starts_with("semantic.duplicate-model-entry"),
            "{errors:?}"
        );
    }
    // Under the module's package the bare row would not match the
    // frontmatter identity; the bundle package is what makes it match.
    let (errors, _) = in_bundle(&with_frontmatter(
        "ix://agent-ix/spec-objects-fixture/FR-005",
        "FR-005",
    ));
    assert_eq!(errors, Vec::<String>::new());

    // No bundle package: one heading advisory, no row checked.
    let result = quire_rs::validate_document_in_registry(
        &registry,
        entity,
        &related_document("| overlay | holds | FR-005 | 1..1 |\n"),
    );
    let (errors, warnings) = relationship_findings(result);
    assert_eq!(errors, Vec::<String>::new());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("semantic.relationships-no-bundle-package"),
        "{warnings:?}"
    );
}

#[trace("FR-076-AC-23")]
// The own-package check folds ASCII case on both sides and lowers the target
// in the declared package's spelling: a frontmatter relationship written in
// that spelling is a duplicate of the row. A foreign package without an
// import is refused as `target-not-id`.
#[test]
fn relationship_own_package_check_folds_ascii_case() {
    let tmp = TempDir::new().unwrap();
    let registry = related_registry(&tmp);
    let entity = registry.archetype("entity").unwrap();
    let check = |package: &str, frontmatter: &str, row_target: &str| {
        let document =
            related_document(&format!("| overlay | references | {row_target} | 1..1 |\n"))
                .replacen(
                    "type: FR\n",
                    &format!(
                "type: FR\nrelationships:\n  - target: \"{frontmatter}\"\n    type: references\n"
            ),
                    1,
                );
        relationship_findings(quire_rs::validate_document_in_bundle(
            &registry, entity, &document, package, None,
        ))
        .0
    };

    // (declared package, frontmatter identity in that spelling, row cell)
    for (package, frontmatter, cell) in [
        ("acme/widgets", "ix://acme/widgets/FR-005", "FR-005"),
        (
            "acme/widgets",
            "ix://acme/widgets/FR-005",
            "ix://Acme/Widgets/FR-005",
        ),
        (
            "Acme/Widgets",
            "ix://Acme/Widgets/FR-005",
            "ix://acme/widgets/FR-005",
        ),
        // A frontmatter identity in a different case than the declared
        // package is normalised to the declared spelling (FR-076-AC-23).
        ("acme/widgets", "ix://Acme/Widgets/FR-005", "FR-005"),
        (
            "acme/widgets",
            "ix://Acme/Widgets/FR-005",
            "ix://acme/widgets/FR-005",
        ),
        ("Acme/Widgets", "ix://acme/widgets/FR-005", "FR-005"),
    ] {
        let errors = check(package, frontmatter, cell);
        assert_eq!(errors.len(), 1, "{package} / {cell}: {errors:?}");
        assert!(
            errors[0].starts_with("semantic.duplicate-model-entry"),
            "{package} / {cell}: {errors:?}"
        );
    }

    // A foreign package without an import is not an own-package target.
    let errors = check(
        "acme/widgets",
        "ix://acme/widgets/FR-006",
        "ix://other/repo/FR-005",
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("semantic.invalid-model-cell")
            && errors[0].contains("is not a bundle artifact id"),
        "{errors:?}"
    );
}

#[trace("FR-076-AC-15")]
// validate_bundle qualifies relationships under the repository identity the
// Spec declares (PLAT-48); without one the table is unavailable with
// `no-bundle-package`.
#[test]
fn validate_bundle_passes_the_declared_bundle_package() {
    use quire_rs::corpus::{validate_bundle, BundlePosture, Spec};

    let tmp = TempDir::new().unwrap();
    let registry = related_registry(&tmp);
    let root = tmp.path().join("bundle");
    fs::create_dir_all(root.join("spec")).unwrap();
    fs::write(
        root.join("spec/FR-006.md"),
        related_document("| overlay | holds | FR-005 | 1..1 |\n")
            .replace("type: FR\n", "type: entity\n"),
    )
    .unwrap();
    let messages = |spec: &Spec| -> Vec<String> {
        let report = validate_bundle(spec, &registry, BundlePosture::Strict, &root, &root);
        report
            .errors
            .iter()
            .chain(report.warnings.iter())
            .map(|f| f.message.clone())
            .collect()
    };

    // Control: no declared identity -> one `no-bundle-package` advisory.
    let spec = Spec::from_path(&root);
    assert_eq!(spec.bundle_package(), None);
    let without = messages(&spec);
    assert!(
        without
            .iter()
            .any(|m| m.contains("relationships-no-bundle-package")),
        "{without:?}"
    );

    // Declared identity: the row is checked (`holds` is not a registered verb).
    let spec = spec
        .with_bundle_package(BUNDLE_PACKAGE)
        .expect("one member");
    assert_eq!(spec.bundle_package(), Some(BUNDLE_PACKAGE));
    let with = messages(&spec);
    assert!(
        !with.iter().any(|m| m.contains("no-bundle-package")),
        "{with:?}"
    );
    assert!(with.iter().any(|m| m.contains("holds")), "{with:?}");
}

/// The fixture module plus a `process` type whose `data_schema` declares the
/// typed relation key `emits` when `typed` is set, whose `allowed_links`
/// name `emits`, and whose `body_extraction` keys a `table_row` locator
/// `emits` when `locator` is set; the module names `relationships` when
/// `relationships` is set.
fn process_module(
    tmp: &TempDir,
    name: &str,
    relationships: bool,
    typed: bool,
    locator: bool,
) -> PathBuf {
    module(tmp, name, |m, root| {
        let core = format!(
            "https://schemas.agent-ix.org/semantic-core/{}/",
            embedded::embedded_semantic_core_version()
        );
        let mut properties = json!({
            "fields": { "type": "array", "items": { "$ref": format!("{core}FieldDecl.json") } }
        });
        if typed {
            properties["emits"] =
                json!({ "type": "array", "items": { "$ref": format!("{core}SemanticId.json") } });
        }
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0/Process.json",
            "type": "object",
            "properties": properties,
        });
        fs::write(
            root.join("schemas/Process.json"),
            serde_json::to_vec(&schema).unwrap(),
        )
        .unwrap();
        if relationships {
            semantic(m).insert("mappings".into(), vec!["relationships"].into());
        }
        let mut matches = serde_yaml::Mapping::new();
        matches.insert(
            "id".into(),
            serde_yaml::from_str("{ from: frontmatter_field, path: [id], required: true }")
                .unwrap(),
        );
        if locator {
            matches.insert(
                "emits".into(),
                serde_yaml::from_str(
                    "{ from: table_row, under_section: Emits, assert: { columns: [Event] } }",
                )
                .unwrap(),
            );
        }
        let mut process = serde_yaml::Mapping::new();
        process.insert("name".into(), "process".into());
        process.insert(
            "data_schema".into(),
            serde_yaml::from_str("{ schema: schemas/Process.json }").unwrap(),
        );
        process.insert(
            "allowed_links".into(),
            serde_yaml::from_str("{ emits: [event] }").unwrap(),
        );
        let mut pattern = serde_yaml::Mapping::new();
        pattern.insert("match".into(), serde_yaml::Value::Mapping(matches));
        let mut body = serde_yaml::Mapping::new();
        body.insert("yield_pattern".into(), serde_yaml::Value::Mapping(pattern));
        process.insert("body_extraction".into(), serde_yaml::Value::Mapping(body));
        m["object_types"]
            .as_sequence_mut()
            .unwrap()
            .push(serde_yaml::Value::Mapping(process));
    })
}

#[trace("FR-069-AC-13")]
// A `table_row` locator keyed on a typed relation key under the
// `relationships` mapping refuses every archetype of the module.
#[test]
fn locator_on_a_typed_relation_key_is_duplicate_authority() {
    let tmp = TempDir::new().unwrap();
    let registry = load(&process_module(&tmp, "dup", true, true, true));
    let failures = registry.failures();
    let archetypes: Vec<&str> = failures.iter().map(|f| f.archetype.as_str()).collect();
    assert_eq!(
        archetypes,
        ["entity", "enumeration", "process"],
        "{failures:?}"
    );
    for f in failures {
        assert!(
            f.reason.starts_with("semantic.duplicate-authority"),
            "{}",
            f.reason
        );
        assert!(
            f.reason.starts_with(
                "semantic.duplicate-authority: object_types[process].body_extraction: "
            ),
            "{}",
            f.reason
        );
        for needle in ["dup", "process", "emits"] {
            assert!(f.reason.contains(needle), "{needle}: {}", f.reason);
        }
    }
    assert!(registry.archetype("process").is_none());
    assert!(registry.archetype("entity").is_none());

    // The same locator under `yield_pattern.per_match` is refused too.
    let root = process_module(&tmp, "dup-per-match", true, true, false);
    let manifest_path = root.join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["object_types"][2]["body_extraction"]["yield_pattern"] = serde_yaml::from_str(
        "{ iterate_over: { section_path: [Steps], kind: heading }, per_match: { emits: { from: table_row, under_section: Emits, assert: { columns: [Event] } } } }",
    )
    .unwrap();
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    let registry = load(&root);
    assert_eq!(registry.failures().len(), 3, "{:?}", reasons(&registry));
    assert!(codes(&registry)
        .iter()
        .all(|c| c == "semantic.duplicate-authority"));

    for (name, relationships, typed, locator) in [
        ("no-locator", true, true, false),
        ("untyped", true, false, true),
        ("no-mapping", false, true, true),
    ] {
        let registry = load(&process_module(&tmp, name, relationships, typed, locator));
        assert!(
            registry.failures().is_empty(),
            "{name}: {:?}",
            reasons(&registry)
        );
        assert!(registry.archetype("process").is_some(), "{name}");
    }
}

#[trace("FR-069-AC-14")]
// PLAT-1299: a semantic refusal's reason names its manifest location.
#[test]
fn refusals_carry_their_manifest_path() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: Vec<(&str, Mutate, &str, &str)> = vec![
        (
            "unknown-key",
            Box::new(|m, _| {
                semantic(m).insert("extra".into(), 1.into());
            }),
            "semantic.unknown-key",
            "semantic.unknown-key: semantic: ",
        ),
        (
            "export-undeclared",
            Box::new(|m, _| {
                semantic(m).insert(
                    "exports".into(),
                    serde_yaml::Value::Sequence(vec!["entity".into(), "ghost".into()]),
                );
            }),
            "semantic.export-undeclared",
            "semantic.export-undeclared: semantic.exports.ghost: ",
        ),
        (
            "ambiguous",
            Box::new(|m, _| {
                entity_schema_ref(m).insert("type".into(), "object".into());
            }),
            "semantic.data-schema-ambiguous",
            "semantic.data-schema-ambiguous: object_types[entity].data_schema: ",
        ),
        (
            "no-block",
            Box::new(|m, _| {
                m.as_mapping_mut().unwrap().remove("semantic");
            }),
            "semantic.data-schema-reference-without-block",
            "semantic.data-schema-reference-without-block: object_types[entity].data_schema: ",
        ),
        (
            "missing-file",
            Box::new(|_, root| fs::remove_file(root.join("schemas/Entity.json")).unwrap()),
            "semantic.data-schema-missing",
            "semantic.data-schema-missing: object_types[entity].data_schema.schema: ",
        ),
    ];
    for (name, mutate, code, prefix) in cases {
        let root = module(&tmp, name, mutate);
        let r = reasons(&load(&root));
        assert!(
            r.iter().any(|x| x.starts_with(prefix)),
            "{name} ({code}) carries its path: {r:?}"
        );
        let path = prefix.trim_start_matches(code).trim_matches([':', ' ']);
        let tail = &r.iter().find(|x| x.starts_with(prefix)).unwrap()[prefix.len()..];
        assert!(
            !tail.contains(path) || path == "semantic",
            "{name}: path appears once: {r:?}"
        );
    }
    assert_eq!(
        quire_rs::semantic::SemanticFailure::error("semantic.x", "", "msg").reason(),
        "semantic.x: msg"
    );
}

#[trace("FR-069-AC-14")]
// The duplicate-authority path names the section the type is declared in.
#[test]
fn duplicate_authority_path_names_its_section() {
    let tmp = tempfile::tempdir().unwrap();
    let root = process_module(&tmp, "dup-artifact-types", true, true, true);
    let manifest_path = root.join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["artifact_types"] = manifest["object_types"].clone();
    manifest["object_types"] = serde_yaml::Value::Sequence(Vec::new());
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    let r = reasons(&load(&root));
    assert!(
        r.iter().all(|x| x.starts_with(
            "semantic.duplicate-authority: artifact_types[process].body_extraction: "
        )),
        "{r:?}"
    );
    assert!(!r.is_empty());
}

const BASE: &str = "https://schemas.agent-ix.org";

/// A module `name` of `package` at the fixture version 0.1.0 with no exports.
/// `imports` is a YAML flow map of package to version; `import_types` an
/// optional YAML flow map written to `semantic.import_types`.
fn importer(
    tmp: &TempDir,
    name: &str,
    package: &str,
    imports: &str,
    import_types: Option<&str>,
) -> PathBuf {
    module(tmp, name, |m, _| {
        retarget(m, package);
        let block = semantic(m);
        block.insert("exports".into(), serde_yaml::Value::Sequence(vec![]));
        block.insert("imports".into(), serde_yaml::from_str(imports).unwrap());
        if let Some(types) = import_types {
            block.insert("import_types".into(), serde_yaml::from_str(types).unwrap());
        }
    })
}

/// Give the module's Entity schema a property whose `$ref` is `url`.
fn ref_from_entity(root: &Path, url: &str) {
    edit_entity(root, |s| {
        s["properties"]["link"] = json!({ "$ref": url });
    });
}

/// Name the Entity schema file `<stem>.json`, so its type-level node is
/// `<package>#<stem>`.
fn name_entity_file(root: &Path, package: &str, stem: &str) {
    edit_entity(root, |s| {
        s["$id"] = json!(format!("{BASE}/{package}/0.1.0/{stem}.json"));
    });
}

fn provider(tmp: &TempDir, name: &str, package: &str) -> PathBuf {
    module(tmp, name, |m, _| retarget(m, package))
}

fn has_reason(registry: &Registry, prefix: &str, needles: &[&str]) -> bool {
    reasons(registry)
        .iter()
        .any(|r| r.starts_with(prefix) && needles.iter().all(|n| r.contains(n)))
}

fn has_diagnostic(registry: &Registry, code: &str, needle: &str) -> bool {
    semantic_diagnostics(registry)
        .iter()
        .any(|(c, m)| c == code && m.contains(needle))
}

#[trace("FR-069-AC-16")]
// import_types is optional and recorded; each malformed shape is refused at
// the unescaped package locus.
#[test]
fn import_types_shape() {
    let tmp = tempfile::tempdir().unwrap();
    importer(
        &tmp,
        "plain",
        "agent-ix/plain",
        "{ 'agent-ix/prov': '0.1.0' }",
        None,
    );
    let registry = load(&tmp.path().join("plain"));
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(registry
        .semantic_module("plain")
        .unwrap()
        .import_types
        .is_empty());

    let tmp = tempfile::tempdir().unwrap();
    importer(
        &tmp,
        "typed",
        "agent-ix/typed",
        "{ 'agent-ix/prov': '0.1.0' }",
        Some("{ 'agent-ix/prov': [entity, other] }"),
    );
    let registry = load(&tmp.path().join("typed"));
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert_eq!(
        registry.semantic_module("typed").unwrap().import_types["agent-ix/prov"],
        ["entity", "other"]
    );

    let at = "semantic.invalid-value: semantic.import_types.agent-ix/prov:";
    let cases: [(&str, &str); 6] = [
        (
            "{ 'agent-ix/absent': [entity] }",
            "semantic.invalid-value: semantic.import_types.agent-ix/absent:",
        ),
        ("{ 'agent-ix/prov': [] }", at),
        ("{ 'agent-ix/prov': [entity, entity] }", at),
        ("{ 'agent-ix/prov': [''] }", at),
        ("{ 'agent-ix/prov': entity }", at),
        ("{ 'agent-ix/prov': [1] }", at),
    ];
    for (types, locus) in cases {
        let tmp = tempfile::tempdir().unwrap();
        importer(
            &tmp,
            "bad",
            "agent-ix/bad",
            "{ 'agent-ix/prov': '0.1.0' }",
            Some(types),
        );
        let registry = load(&tmp.path().join("bad"));
        assert!(
            reasons(&registry).iter().any(|r| r.starts_with(locus)),
            "{types}: {:?}",
            reasons(&registry)
        );
        assert!(registry.semantic_module("bad").is_none(), "{types}");
    }

    let tmp = tempfile::tempdir().unwrap();
    importer(
        &tmp,
        "bad",
        "agent-ix/bad",
        "{ 'agent-ix/prov': '0.1.0' }",
        Some("[entity]"),
    );
    let registry = load(&tmp.path().join("bad"));
    assert!(
        has_reason(
            &registry,
            "semantic.invalid-value: semantic.import_types:",
            &[]
        ),
        "{:?}",
        reasons(&registry)
    );
}

#[trace("FR-069-AC-60")]
#[test]
fn an_import_key_is_a_package_identity() {
    let load_with = |key: &str| {
        let tmp = tempfile::tempdir().unwrap();
        let imports = format!("{{ '{key}': '1.0.0' }}");
        importer(&tmp, "importer", "agent-ix/importer", &imports, None);
        reasons(&load(&tmp.path().join("importer")))
    };
    for key in ["acme/units", "acme/units/length"] {
        assert!(load_with(key).is_empty(), "{key}: {:?}", load_with(key));
    }
    for key in ["units", "Acme/Units"] {
        let found = load_with(key);
        assert!(
            found
                .iter()
                .any(|r| r.starts_with("semantic.invalid-value: semantic.imports")),
            "{key}: {found:?}"
        );
    }
}

#[trace("FR-069-AC-17")]
// import_types are checked only against a loaded provider at the declared
// version.
#[test]
fn import_types_checked_against_the_loaded_provider() {
    let imports = "{ 'agent-ix/prov': '0.1.0' }";
    let tmp = tempfile::tempdir().unwrap();
    provider(&tmp, "a-prov", "agent-ix/prov");
    importer(
        &tmp,
        "b-use",
        "agent-ix/use",
        imports,
        Some("{ 'agent-ix/prov': [entity] }"),
    );
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));

    let tmp = tempfile::tempdir().unwrap();
    provider(&tmp, "a-prov", "agent-ix/prov");
    importer(
        &tmp,
        "b-use",
        "agent-ix/use",
        imports,
        Some("{ 'agent-ix/prov': [entity, Ghost] }"),
    );
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(
        has_reason(
            &registry,
            "semantic.unknown-import-type: semantic.import_types.agent-ix/prov:",
            &["agent-ix/prov", "Ghost"]
        ),
        "{:?}",
        reasons(&registry)
    );
    assert!(registry.semantic_module("b-use").is_none());
    assert!(registry.semantic_module("a-prov").is_some());

    // Provider absent, at another version, or refused: unchecked.
    let ghost = Some("{ 'agent-ix/prov': [Ghost] }");
    let tmp = tempfile::tempdir().unwrap();
    importer(&tmp, "b-use", "agent-ix/use", imports, ghost);
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(has_diagnostic(
        &registry,
        "semantic.import-unresolved",
        "agent-ix/prov"
    ));

    let tmp = tempfile::tempdir().unwrap();
    provider(&tmp, "a-prov", "agent-ix/prov");
    importer(
        &tmp,
        "b-use",
        "agent-ix/use",
        "{ 'agent-ix/prov': '0.2.0' }",
        ghost,
    );
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(has_diagnostic(
        &registry,
        "semantic.import-unresolved",
        "agent-ix/prov"
    ));

    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "a-prov", |m, _| {
        retarget(m, "agent-ix/prov");
        semantic(m).insert(
            "targets".into(),
            serde_yaml::from_str("[nonsense]").unwrap(),
        );
    });
    importer(&tmp, "b-use", "agent-ix/use", imports, ghost);
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.semantic_module("a-prov").is_none());
    assert!(
        registry.semantic_module("b-use").is_some(),
        "{:?}",
        reasons(&registry)
    );
    assert!(has_diagnostic(
        &registry,
        "semantic.import-unresolved",
        "agent-ix/prov"
    ));
}

#[trace("FR-069-AC-18")]
// a declared import with no schema or typed allowed_links use warns; either
// kind of actual use silences it.
#[test]
fn unused_import_warns() {
    let imports = "{ 'agent-ix/prov': '0.1.0' }";
    let tmp = tempfile::tempdir().unwrap();
    importer(&tmp, "use", "agent-ix/use", imports, None);
    let registry = load(&tmp.path().join("use"));
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(has_diagnostic(
        &registry,
        "semantic.unused-import",
        "agent-ix/prov"
    ));

    let tmp = tempfile::tempdir().unwrap();
    let root = importer(&tmp, "use", "agent-ix/use", imports, None);
    ref_from_entity(
        &root,
        &format!("{BASE}/agent-ix/prov/0.1.0/entity.schema.json"),
    );
    let registry = load(&root);
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(!has_diagnostic(&registry, "semantic.unused-import", ""));

    // A target that matches a declared imported type is a real use even when
    // there is no schema `$ref` to the provider.
    let tmp = tempfile::tempdir().unwrap();
    module(&tmp, "provider", |m, _| {
        retarget(m, "agent-ix/prov");
        semantic(m).insert(
            "exports".into(),
            serde_yaml::from_str("[capability]").unwrap(),
        );
        m["object_types"][0]["name"] = "capability".into();
    });
    let root = importer(
        &tmp,
        "use",
        "agent-ix/use",
        imports,
        Some("{ 'agent-ix/prov': [capability] }"),
    );
    let manifest_path = root.join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["object_types"][0]["allowed_links"] =
        serde_yaml::from_str("{ supports: [capability] }").unwrap();
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(!has_diagnostic(
        &registry,
        "semantic.unused-import",
        "agent-ix/prov"
    ));

    // A wildcard does not identify an imported type and remains unused.
    let tmp = tempfile::tempdir().unwrap();
    provider(&tmp, "provider", "agent-ix/prov");
    let root = importer(
        &tmp,
        "use",
        "agent-ix/use",
        imports,
        Some("{ 'agent-ix/prov': [entity] }"),
    );
    let manifest_path = root.join("manifest.yaml");
    let mut manifest: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["object_types"][0]["allowed_links"] =
        serde_yaml::from_str("{ supports: ['*'] }").unwrap();
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(has_diagnostic(
        &registry,
        "semantic.unused-import",
        "agent-ix/prov"
    ));
}

#[trace("FR-069-AC-19")]
// a declared-import `$ref` is admitted, never followed, and accepts any
// value; an unexported type fails at the data_schema locus; an undeclared
// package's `$ref` stays unshipped.
#[test]
fn declared_import_ref_is_opaque() {
    use quire_rs::semantic::{resolver::resolve_reference, DataSchemaRef, SchemaSource};
    let schema = |url: &str| {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": format!("{BASE}/agent-ix/use/0.1.0/Thing.json"),
            "type": "object",
            "properties": { "p": { "$ref": url } }
        })
        .to_string()
    };
    let resolve = |url: &str, imports: &[String]| {
        let files = BTreeMap::from([("Thing.json".to_string(), schema(url))]);
        resolve_reference(
            &SchemaSource::Inline { files: &files },
            &DataSchemaRef {
                schema: "Thing.json".into(),
            },
            "object_types",
            "thing",
            imports,
        )
    };
    let url = format!("{BASE}/agent-ix/prov/0.1.0/Foo.schema.json#/$defs/x");
    let resolved =
        resolve(&url, &["agent-ix/prov".to_string()]).unwrap_or_else(|f| panic!("{f:?}"));
    for value in [
        json!({ "p": 5 }),
        json!({ "p": null }),
        json!({ "p": { "a": [] } }),
    ] {
        assert!(resolved.validator.is_valid(&value), "{value}");
    }
    assert!(!resolved.validator.is_valid(&json!("not an object")));
    assert_eq!(resolved.import_refs.len(), 1);
    assert_eq!(resolved.import_refs[0].package, "agent-ix/prov");
    assert_eq!(resolved.import_refs[0].type_name, "Foo");
    assert_eq!(resolved.import_refs[0].from_type, "Thing");

    let err = resolve(&url, &[])
        .err()
        .expect("undeclared package is refused");
    assert_eq!(err.code, "semantic.schema-ref-unshipped");
    assert!(
        err.message.contains(url.split('#').next().unwrap()),
        "{err:?}"
    );

    // Loader: the provider does not export the type.
    let tmp = tempfile::tempdir().unwrap();
    provider(&tmp, "a-prov", "agent-ix/prov");
    let root = importer(
        &tmp,
        "b-use",
        "agent-ix/use",
        "{ 'agent-ix/prov': '0.1.0' }",
        None,
    );
    ref_from_entity(
        &root,
        &format!("{BASE}/agent-ix/prov/0.1.0/Ghost.schema.json"),
    );
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(
        has_reason(
            &registry,
            "semantic.unknown-import-type: object_types[entity].data_schema.schema:",
            &["agent-ix/prov", "Ghost"]
        ),
        "{:?}",
        reasons(&registry)
    );
    assert!(registry.semantic_module("b-use").is_none());

    // The exported type loads.
    let tmp = tempfile::tempdir().unwrap();
    provider(&tmp, "a-prov", "agent-ix/prov");
    let root = importer(
        &tmp,
        "b-use",
        "agent-ix/use",
        "{ 'agent-ix/prov': '0.1.0' }",
        None,
    );
    ref_from_entity(
        &root,
        &format!("{BASE}/agent-ix/prov/0.1.0/entity.schema.json"),
    );
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
}

/// Modules x (exports `entity`) and y (exports `enumeration`), each
/// importing the other. Each module's schema file is named by `x_file` /
/// `y_file`; when `x_refs` / `y_refs`, that file holds a `$ref` to the other
/// module's exported type.
fn cycle_pair(x_refs: bool, y_refs: bool, x_file: &str, y_file: &str) -> (TempDir, Registry) {
    let tmp = tempfile::tempdir().unwrap();
    for (name, package, other, export, refs, file, target) in [
        (
            "x-mod",
            "agent-ix/x",
            "agent-ix/y",
            "entity",
            x_refs,
            x_file,
            "enumeration",
        ),
        (
            "y-mod",
            "agent-ix/y",
            "agent-ix/x",
            "enumeration",
            y_refs,
            y_file,
            "entity",
        ),
    ] {
        let root = module(&tmp, name, |m, _| {
            retarget(m, package);
            let block = semantic(m);
            block.insert(
                "exports".into(),
                serde_yaml::from_str(&format!("[{export}]")).unwrap(),
            );
            block.insert(
                "imports".into(),
                serde_yaml::from_str(&format!("{{ '{other}': '0.1.0' }}")).unwrap(),
            );
        });
        name_entity_file(&root, package, file);
        if refs {
            ref_from_entity(&root, &format!("{BASE}/{other}/0.1.0/{target}.json"));
        }
    }
    let registry = Registry::load_from(&[tmp.path()]).unwrap();
    (tmp, registry)
}

#[trace("FR-069-AC-20")]
// every package cycle is refused; types name it only when the `$ref` edges
// themselves cycle.
#[test]
fn import_cycles_are_named_over_types_only_when_type_edges_cycle() {
    let cycle = |registry: &Registry| {
        let text = reasons(registry)
            .into_iter()
            .find(|r| r.starts_with("semantic.import-cycle"))
            .unwrap_or_else(|| panic!("no cycle: {:?}", reasons(registry)));
        assert!(
            registry.semantic_module("x-mod").is_none()
                && registry.semantic_module("y-mod").is_none()
        );
        text
    };
    // x#entity -> y#enumeration -> x#entity: a type-level cycle.
    let (_tmp, registry) = cycle_pair(true, true, "entity", "enumeration");
    let text = cycle(&registry);
    assert!(
        text.contains("agent-ix/x#entity") && text.contains("agent-ix/y#enumeration"),
        "{text}"
    );

    // No `$ref`s: packages.
    let (_tmp, registry) = cycle_pair(false, false, "entity", "enumeration");
    let text = cycle(&registry);
    assert!(
        text.contains("agent-ix/x") && text.contains("agent-ix/y") && !text.contains('#'),
        "{text}"
    );

    // One module has no `$ref`s into the cycle: still refused, over packages.
    let (_tmp, registry) = cycle_pair(true, false, "entity", "enumeration");
    assert!(!cycle(&registry).contains('#'));

    // `$ref` edges exist (x#entity -> y#enumeration, y#Entity -> x#entity)
    // but form no type-level cycle: named over packages.
    let (_tmp, registry) = cycle_pair(true, true, "entity", "Entity");
    assert!(!cycle(&registry).contains('#'));
}

#[trace("FR-069-AC-19")]
// A module whose imports name its OWN package (at another version) still
// reads and validates its sibling `$ref`s.
#[test]
fn self_import_does_not_opaque_sibling_ref() {
    use quire_rs::semantic::{resolver::resolve_reference, DataSchemaRef, SchemaSource};
    let draft = "https://json-schema.org/draft/2020-12/schema";
    let files = BTreeMap::from([
        (
            "Thing.json".to_string(),
            json!({
                "$schema": draft,
                "$id": format!("{BASE}/agent-ix/use/0.1.0/Thing.json"),
                "type": "object",
                "properties": { "p": { "$ref": format!("{BASE}/agent-ix/use/0.1.0/Other.json") } }
            })
            .to_string(),
        ),
        (
            "Other.json".to_string(),
            json!({
                "$schema": draft,
                "$id": format!("{BASE}/agent-ix/use/0.1.0/Other.json"),
                "type": "string"
            })
            .to_string(),
        ),
    ]);
    let resolved = resolve_reference(
        &SchemaSource::Inline { files: &files },
        &DataSchemaRef {
            schema: "Thing.json".into(),
        },
        "object_types",
        "thing",
        &["agent-ix/use".to_string()],
    )
    .unwrap_or_else(|f| panic!("{f:?}"));
    assert!(resolved.import_refs.is_empty());
    assert!(resolved.validator.is_valid(&json!({ "p": "ok" })));
    assert!(!resolved.validator.is_valid(&json!({ "p": 5 })));
}
