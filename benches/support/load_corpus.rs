//! The synthetic module corpus of the load bench (NFR-007), generated in code.
//! `benches/load.rs` times loading it and `tests/load_corpus.rs` checks that
//! every generated type loads.

use std::fs;
use std::path::Path;

/// Modules written under the search root. Module 0 declares the edge types and
/// the shared type the others import.
const MODULES: usize = 5;
/// Artifact types over all modules: frontmatter schema, data schema and body
/// extraction.
pub const ARTIFACT_TYPES: usize = 28;
/// Object types over all modules: data schema and body extraction.
pub const OBJECT_TYPES: usize = 87;
/// Value types in each module that its data schemas `$ref`.
const VALUE_TYPES: usize = 20;
/// `$ref` properties in each data schema.
const REFS_PER_SCHEMA: usize = 8;

const BASE: &str = "https://schemas.agent-ix.org/example";
const DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

/// Write the corpus under `root`, one directory per module.
pub fn generate(root: &Path) {
    for module in 0..MODULES {
        write_module(root, module);
    }
}

fn write(path: &Path, text: &str) {
    fs::write(path, text).expect("write a corpus file");
}

/// The indexes in `0..total` that module `module` owns.
fn owned(total: usize, module: usize) -> impl Iterator<Item = usize> {
    (module..total).step_by(MODULES)
}

fn write_module(root: &Path, module: usize) {
    let dir = root.join(format!("synthetic-{module}"));
    let schemas = dir.join("schemas");
    fs::create_dir_all(&schemas).expect("create a corpus module");
    let package = format!("example/synthetic-{module}");

    for value in 0..VALUE_TYPES {
        write(
            &schemas.join(format!("Value{value}.json")),
            &format!(
                r#"{{"$schema":"{DRAFT}","$id":"{BASE}/synthetic-{module}/Value{value}.json","type":"string","minLength":1,"maxLength":200}}"#
            ),
        );
    }

    let artifacts: Vec<String> = owned(ARTIFACT_TYPES, module)
        .map(|n| format!("Artifact{n}"))
        .collect();
    let objects: Vec<String> = owned(OBJECT_TYPES, module)
        .map(|n| format!("object-{n}"))
        .collect();

    let mut manifest = format!(
        "manifest_version: 1.0.0\nname: synthetic-{module}\nversion: 0.1.0\n\
         semantic:\n  contract_version: 1.0.0\n  package: {package}\n"
    );
    manifest.push_str("  exports:\n");
    for name in artifacts.iter().chain(&objects) {
        manifest.push_str(&format!("  - {name}\n"));
    }
    if module > 0 {
        manifest.push_str(
            "  imports:\n    example/synthetic-0: 0.1.0\n  \
             import_types:\n    example/synthetic-0:\n    - Artifact0\n",
        );
    }
    manifest.push_str(
        "  targets: [json-schema, markdown]\n  mappings: [frontmatter, section, typed-table]\n  \
         compatibility_posture: additive\n  legacy_forms: warning\n",
    );
    if module == 0 {
        manifest.push_str(
            "edge_types:\n  references: { description: mentions, category: traceability }\n",
        );
    }
    manifest.push_str(
        "grammars:\n- name: synthetic\n  version: 0.1.0\n  description: Synthetic records\n  \
         doc_kinds:\n  - spec\nartifact_types:\n",
    );
    for (slot, name) in artifacts.iter().enumerate() {
        write(
            &schemas.join(format!("{name}.frontmatter.schema.json")),
            &format!(
                r#"{{"$schema":"{DRAFT}","type":"object","required":["id","title"],"properties":{{"id":{{"type":"string","pattern":"^A{slot}-[0-9]+$"}},"title":{{"type":"string","minLength":1}},"status":{{"enum":["draft","active","retired"]}},"tags":{{"type":"array","items":{{"type":"string"}}}}}}}}"#
            ),
        );
        // The first data schema of each importing module reaches module 0.
        let import =
            (module > 0 && slot == 0).then(|| format!("{BASE}/synthetic-0/Artifact0.json"));
        write_data_schema(&schemas, module, name, import.as_deref());
        manifest.push_str(&format!(
            "- name: {name}\n  grammar_ref: synthetic\n  \
             frontmatter_schema_ref: schemas/{name}.frontmatter.schema.json\n  \
             data_schema:\n    schema: schemas/{name}.json\n  \
             defaults:\n    id_pattern: A{slot}-{{next:03d}}\n  \
             allowed_links:\n  - references\n  body_extraction:\n    yield_pattern:\n      match:\n        \
             title:\n          from: heading\n          level: 1\n          required: true\n          \
             assert:\n            level: 1\n        \
             summary:\n          from: section_body\n          after_heading: Summary\n          \
             required: true\n          assert:\n            level: 2\n        \
             rows:\n          from: table_row\n          under_section: Rows\n          required: false\n          \
             assert:\n            columns: [ID, Description]\n            min_rows: 1\n            \
             id_column: ID\n            id_pattern: ^{{id}}-R-\\d+$\n"
        ));
    }
    manifest.push_str("object_types:\n");
    for name in &objects {
        write_data_schema(&schemas, module, name, None);
        manifest.push_str(&format!(
            "- name: {name}\n  data_schema:\n    schema: schemas/{name}.json\n  \
             body_extraction:\n    yield_pattern:\n      match:\n        \
             items:\n          from: list_item\n          under_section: Items\n          \
             required: false\n"
        ));
    }
    write(&dir.join("manifest.yaml"), &manifest);
}

fn write_data_schema(schemas: &Path, module: usize, name: &str, import: Option<&str>) {
    let mut properties: Vec<String> = (0..REFS_PER_SCHEMA)
        .map(|field| {
            let value = (name.len() + field) % VALUE_TYPES;
            format!(r#""field{field}":{{"$ref":"{BASE}/synthetic-{module}/Value{value}.json"}}"#)
        })
        .collect();
    if let Some(url) = import {
        properties.push(format!(r#""imported":{{"$ref":"{url}"}}"#));
    }
    write(
        &schemas.join(format!("{name}.json")),
        &format!(
            r#"{{"$schema":"{DRAFT}","$id":"{BASE}/synthetic-{module}/{name}.json","type":"object","required":["field0"],"properties":{{{}}}}}"#,
            properties.join(",")
        ),
    );
}
