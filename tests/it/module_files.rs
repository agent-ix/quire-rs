//! The files that a module may name (FR-013 "Files that a module names").
//!
//! Every case starts from the `module-ok` fixture, copied beside a file that
//! belongs to someone else. No form of reference may reach that file.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ix_trace_rs::trace;
use quire_rs::filament::extract_filament_core;
use quire_rs::{QuireError, Registry};
use serde_json::json;
use tempfile::TempDir;

/// In every file outside the module, and in no reference to one.
const SECRET: &str = "do-not-show";

/// What a file outside the module holds: a schema, and text that no parser of
/// the loader reads, so that a parse error would show it.
fn outside_contents() -> [String; 2] {
    [
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": SECRET, "enum": [SECRET]
        })
        .to_string(),
        format!("{SECRET}: [{SECRET}"),
    ]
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

/// A module at `<tmp>/mod` that loads without a failure: `module-ok` with a
/// frontmatter schema, a clause set and a second archetype that names no file.
fn module(tmp: &TempDir) -> PathBuf {
    let root = tmp.path().join("mod");
    copy_dir(&quire_fixtures::module_ok_dir(), &root);
    fs::write(
        root.join("schemas/front.json"),
        json!({"type": "object"}).to_string(),
    )
    .unwrap();
    fs::create_dir(root.join("clauses")).unwrap();
    fs::write(root.join("clauses/set.yaml"), CLAUSE_SET).unwrap();
    edit_manifest(&root, |manifest| {
        manifest["object_types"][0]["frontmatter_schema_ref"] = "schemas/front.json".into();
        manifest["clause_sets"] = serde_yaml::to_value(["clauses/set.yaml"]).unwrap();
    });
    root
}

const CLAUSE_SET: &str = "schemaVersion: clause-set-v1\nauthority: example.test\nid: widget\n\
title: Widget\nversion: 1.0.0\nrights:\n  structure: original\n  text: none\nclauses: []\n";

fn edit_manifest(root: &Path, edit: impl FnOnce(&mut serde_yaml::Value)) {
    let path = root.join("manifest.yaml");
    let mut manifest = serde_yaml::from_slice(&fs::read(&path).unwrap()).unwrap();
    edit(&mut manifest);
    fs::write(&path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
}

/// Write `reference` where `key` puts it.
fn name_file(root: &Path, key: &str, reference: &str) {
    edit_manifest(root, |manifest| {
        let entity = &mut manifest["object_types"][0];
        match key {
            "frontmatter_schema_ref" => entity[key] = reference.into(),
            "data_schema" => entity[key]["schema"] = reference.into(),
            "record_validation" => {
                entity[key] =
                    serde_yaml::to_value(json!({"schema": reference, "locate_absence_at": "id"}))
                        .unwrap();
            }
            _ => manifest["clause_sets"][0] = reference.into(),
        }
    });
}

fn reasons(registry: &Registry) -> Vec<String> {
    let failures = registry.failures().iter();
    failures.map(|failure| failure.reason.clone()).collect()
}

/// Everything that a load reports.
fn report(registry: &Registry) -> String {
    format!("{:?} {:?}", registry.failures(), registry.diagnostics())
}

fn assert_loads(root: &Path) {
    let registry = Registry::load_module(root).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    let entity = registry.archetype("entity").expect("entity");
    assert!(entity.frontmatter_validator.is_some());
    assert!(entity.data_validator().is_some());
    assert_eq!(registry.clause_sets().count(), 1);
}

/// Every form of reference that ends at `<tmp>/secret.json`.
fn references_outside(tmp: &TempDir, root: &Path) -> Vec<String> {
    let secret = tmp.path().join("secret.json");
    symlink(&secret, root.join("schemas/link.json")).unwrap();
    symlink("link.json", root.join("schemas/chain.json")).unwrap();
    symlink("../..", root.join("schemas/linked")).unwrap();
    let mut references = vec![
        secret.display().to_string(),
        format!("file://{}", secret.display()),
        format!("file:{}", secret.display()),
    ];
    references.extend(
        [
            "../secret.json",
            "schemas/../../secret.json",
            "https://example.invalid/secret.json",
            "file:secret.json",
            "http:secret.json",
            "C:\\secret.json",
            "C:secret.json",
            "\\\\host\\share\\secret.json",
            "\\secret.json",
            "..\\secret.json",
            "schemas/link.json",
            "schemas/chain.json",
            "schemas/linked/secret.json",
        ]
        .map(String::from),
    );
    references
}

#[trace("FR-013-AC-24")]
#[test]
fn no_manifest_key_reaches_a_file_outside_the_module() {
    let mut problems = Vec::new();
    for content in outside_contents() {
        for key in [
            "frontmatter_schema_ref",
            "data_schema",
            "record_validation",
            "clause_sets",
        ] {
            let tmp = TempDir::new().unwrap();
            let root = module(&tmp);
            assert_loads(&root);
            fs::write(tmp.path().join("secret.json"), &content).unwrap();
            for reference in references_outside(&tmp, &root) {
                name_file(&root, key, &reference);
                let registry = Registry::load_module(&root).unwrap();
                let reasons = reasons(&registry);
                let expected = format!("path '{reference}' leaves the module root");
                if reasons.len() != 1 || !reasons[0].contains(&expected) {
                    problems.push(format!("{key}: {reference}: {reasons:?}"));
                }
                if report(&registry).contains(SECRET) {
                    problems.push(format!("{key}: {reference}: shows the content"));
                }
                let left = match key {
                    "clause_sets" => registry.clause_sets().count() == 0,
                    _ => registry.archetype("entity").is_none(),
                };
                if !left || registry.archetype("enumeration").is_none() {
                    problems.push(format!("{key}: {reference}: wrong archetypes"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

const BASE: &str = "https://schemas.agent-ix.org/agent-ix/spec-objects-fixture/0.1.0";

#[trace("FR-013-AC-25")]
#[test]
fn no_reference_in_a_schema_reaches_a_file_outside_the_module() {
    let mut problems = Vec::new();
    for key in ["frontmatter_schema_ref", "data_schema", "inline"] {
        let tmp = TempDir::new().unwrap();
        let root = module(&tmp);
        let secret = tmp.path().join("secret.json");
        symlink(&secret, root.join("schemas/link.json")).unwrap();
        let url = format!("file://{}", secret.display());
        let directory = format!("file://{}/", tmp.path().display());
        let mut schemas = vec![
            (json!({"$ref": url}), url.clone()),
            (json!({"$dynamicRef": url}), url.clone()),
            (
                json!({"$defs": {"a": {"$id": directory, "$ref": "secret.json"}}}),
                "secret.json".to_string(),
            ),
        ];
        if key != "inline" {
            let link = format!("{BASE}/link.json");
            schemas.push((json!({"$ref": link}), link));
        }
        for (mut schema, name) in schemas {
            schema["$schema"] = "https://json-schema.org/draft/2020-12/schema".into();
            schema["$id"] = format!("{BASE}/Named.json").into();
            if key == "inline" {
                edit_manifest(&root, |manifest| {
                    manifest["object_types"][0]["data_schema"] =
                        serde_yaml::to_value(&schema).unwrap();
                });
            } else {
                fs::write(root.join("schemas/Named.json"), schema.to_string()).unwrap();
                name_file(&root, key, "schemas/Named.json");
            }
            let mut seen = Vec::new();
            for content in outside_contents() {
                fs::write(&secret, content).unwrap();
                let registry = Registry::load_module(&root).unwrap();
                assert!(!report(&registry).contains(SECRET), "{key}: {schema}");
                if registry.archetype("entity").is_some() {
                    problems.push(format!("{key}: {schema}: loads"));
                }
                seen.push(reasons(&registry));
            }
            // A link to nothing is a missing file, so it is compared for URLs only.
            if !name.ends_with("link.json") {
                fs::remove_file(&secret).unwrap();
                seen.push(reasons(&Registry::load_module(&root).unwrap()));
            }
            if !seen[0].iter().any(|reason| reason.contains(&name)) {
                problems.push(format!("{key}: {name} is not named: {:?}", seen[0]));
            }
            if seen.iter().any(|reasons| *reasons != seen[0]) {
                problems.push(format!("{key}: {schema}: depends on the target: {seen:?}"));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[trace("FR-013-AC-26")]
#[test]
fn a_manifest_outside_the_module_is_refused() {
    for content in [
        format!("name: {SECRET}\nversion: {SECRET}\n"),
        format!("{SECRET}: [{SECRET}"),
    ] {
        let tmp = TempDir::new().unwrap();
        let root = module(&tmp);
        let outside = tmp.path().join("outside.yaml");
        fs::write(&outside, content).unwrap();
        fs::remove_file(root.join("manifest.yaml")).unwrap();
        symlink(&outside, root.join("manifest.yaml")).unwrap();

        let error = Registry::load_module(&root).expect_err("a manifest outside the root");

        assert!(matches!(error, QuireError::ManifestError { .. }));
        let text = format!("{error} {error:?}");
        assert!(text.contains("path 'manifest.yaml' leaves the module root"));
        assert!(!text.contains(SECRET), "{text}");
    }
}

#[trace("FR-013-AC-27")]
#[test]
fn links_that_stay_inside_and_a_linked_root_load() {
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp);
    fs::rename(root.join("schemas"), root.join("real-schemas")).unwrap();
    symlink("real-schemas", root.join("schemas")).unwrap();
    for file in ["manifest.yaml", "clauses/set.yaml", "schemas/front.json"] {
        let name = root.join(file);
        let real = name.with_extension("real");
        fs::rename(&name, &real).unwrap();
        // An absolute target stays inside too.
        symlink(&real, &name).unwrap();
    }
    // A file that a `$ref` names.
    fs::write(root.join("schemas/row.real"), r#"{"type": "string"}"#).unwrap();
    symlink("row.real", root.join("schemas/Row.json")).unwrap();
    fs::write(
        root.join("schemas/front.real"),
        json!({"$id": format!("{BASE}/front.json"),
            "properties": {"row": {"$ref": format!("{BASE}/Row.json")}}})
        .to_string(),
    )
    .unwrap();
    assert_loads(&root);

    // The link's target, not its name, says how a clause set is read.
    fs::write(root.join("clauses/real.yaml"), CLAUSE_SET).unwrap();
    symlink("real.yaml", root.join("clauses/set.json")).unwrap();
    name_file(&root, "clause_sets", "clauses/set.json");
    assert_loads(&root);

    let search = tmp.path().join("search");
    fs::create_dir(&search).unwrap();
    let link = search.join("installed");
    symlink(&root, &link).unwrap();
    assert_loads(&link);
    let registry = Registry::load_from(&[&search]).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", reasons(&registry));
    assert!(registry.archetype("entity").is_some());
}

#[trace("FR-013-AC-28")]
#[test]
fn a_file_that_becomes_a_link_while_it_is_read_shows_nothing() {
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp);
    let [secret, _] = outside_contents();
    fs::write(tmp.path().join("secret.json"), secret).unwrap();
    let schema = root.join("schemas/front.json");
    let inside = fs::read(&schema).unwrap();
    let staged = root.join("schemas/staged");
    let stop = AtomicBool::new(false);
    let shown = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                symlink("../../secret.json", &staged).unwrap();
                fs::rename(&staged, &schema).unwrap();
                fs::write(&staged, &inside).unwrap();
                fs::rename(&staged, &schema).unwrap();
            }
        });
        let shown = (0..500).any(|_| {
            let registry = Registry::load_module(&root).unwrap();
            let entity = registry.archetype("entity");
            let schema = entity.and_then(|entity| entity.frontmatter_schema.as_deref());
            schema.is_some_and(|schema| schema.to_string().contains(SECRET))
        });
        stop.store(true, Ordering::Relaxed);
        shown
    });
    assert!(!shown, "a load returned the content of a file outside");
}

#[trace("FR-013-AC-29")]
#[test]
fn a_schema_with_no_module_root_reads_no_file() {
    let tmp = TempDir::new().unwrap();
    let secret = tmp.path().join("secret.json");
    fs::write(&secret, json!({"required": [SECRET]}).to_string()).unwrap();
    let url = format!("file://{}", secret.display());
    let schema = json!({"$ref": url});

    let manifest = serde_yaml::to_string(&json!({
        "name": "inline",
        "object_types": [{"name": "row", "data_schema": schema}],
    }))
    .unwrap();
    let registry = Registry::from_inline_parts(manifest.as_bytes(), &Default::default()).unwrap();
    assert!(registry.archetype("row").is_none());
    let text = report(&registry);
    assert!(text.contains(&url) && !text.contains(SECRET), "{text}");

    let input = serde_json::from_value(json!({
        "project_id": "p",
        "document_id": "d",
        "rel_path": "spec/row.md",
        "markdown": "---\nid: R-1\nobject: row\n---\n# Row\n",
        "repo_name": "r",
        "org": "o",
        "object_types": [{"name": "row", "data_schema": schema}],
    }))
    .unwrap();
    let text = format!("{:?}", extract_filament_core(input));
    assert!(text.contains(&url) && !text.contains(SECRET), "{text}");
}
