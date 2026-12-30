//! The files that a module may name (FR-013 "Files that a module names").
//!
//! Every case starts from the `module-ok` fixture, copied beside a file that
//! belongs to someone else. No form of reference may reach that file.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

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
    module_in(tmp.path())
}

/// The module of [`module`] at `<folder>/mod`.
fn module_in(folder: &Path) -> PathBuf {
    let root = folder.join("mod");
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
            _ => manifest[key] = serde_yaml::to_value([reference]).unwrap(),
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
            "crosswalk_sets",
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
                    "crosswalk_sets" => registry.crosswalk_sets().count() == 0,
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

#[trace("FR-013-AC-25")]
#[test]
fn a_refused_ref_is_quoted_as_the_module_wrote_it() {
    let mut problems = Vec::new();
    for key in ["frontmatter_schema_ref", "data_schema"] {
        let tmp = TempDir::new().unwrap();
        let root = module(&tmp);
        symlink(
            tmp.path().join("secret.json"),
            root.join("schemas/link.json"),
        )
        .unwrap();
        for written in [
            format!("{BASE}/link.json"),
            format!("{BASE}/link.json#/title"),
            format!("{BASE}/../secret.json"),
        ] {
            let schema = json!({
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "$id": format!("{BASE}/Named.json"),
                "$ref": written,
            });
            fs::write(root.join("schemas/Named.json"), schema.to_string()).unwrap();
            name_file(&root, key, "schemas/Named.json");
            let reasons = reasons(&Registry::load_module(&root).unwrap());
            let expected = format!("path '{written}' leaves the module root");
            if reasons.len() != 1 || !reasons[0].contains(&expected) {
                problems.push(format!("{key}: {written}: {reasons:?}"));
            }
        }
    }
    // The validator hands over a `file:` URL as it resolved it, and that is
    // what is quoted.
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp);
    let directory = format!("file://{}/", tmp.path().display());
    edit_manifest(&root, |manifest| {
        manifest["object_types"][0]["data_schema"] = serde_yaml::to_value(json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$defs": {"a": {"$id": directory, "$ref": "secret.json"}}
        }))
        .unwrap();
    });
    let reasons = reasons(&Registry::load_module(&root).unwrap());
    let expected = format!("path '{directory}secret.json' leaves the module root");
    if reasons.len() != 1 || !reasons[0].contains(&expected) {
        problems.push(format!("inline: {reasons:?}"));
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Load on a thread of its own, so that a load which waits on a pipe fails the
/// test instead of hanging it.
fn load_without_waiting(
    load: impl FnOnce() -> Result<Registry, QuireError> + Send + 'static,
) -> Result<Registry, QuireError> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(load()));
    receive
        .recv_timeout(Duration::from_secs(30))
        .expect("the load waits on a file of the module")
}

/// What a named load and a search-root load of `<tmp>/mod` say when its
/// manifest cannot be read.
fn manifest_errors(tmp: &TempDir, root: &Path) -> Vec<Result<String, String>> {
    let (named, search) = (root.to_path_buf(), tmp.path().to_path_buf());
    [
        load_without_waiting(move || Registry::load_module(&named)),
        load_without_waiting(move || Registry::load_from(&[&search])),
    ]
    .into_iter()
    .map(|loaded| match loaded {
        Err(error @ QuireError::ManifestError { .. }) => Ok(format!("{error}")),
        Err(error) => Err(format!("another error: {error}")),
        Ok(registry) => Err(format!("loads: {}", report(&registry))),
    })
    .collect()
}

fn make_pipe(path: &Path) {
    let status = Command::new("mkfifo").arg(path).status().unwrap();
    assert!(status.success(), "mkfifo {}", path.display());
}

/// Put what `make` creates where the manifest was, and expect each load to
/// fail with `expected`.
fn assert_manifest_refused(make: impl Fn(&Path, &Path), expected: &str) {
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp);
    fs::create_dir(tmp.path().join("outside")).unwrap();
    let manifest = root.join("manifest.yaml");
    fs::remove_file(&manifest).unwrap();
    make(tmp.path(), &manifest);
    for error in manifest_errors(&tmp, &root) {
        let error = error.unwrap_or_else(|problem| panic!("{expected}: {problem}"));
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[trace("FR-013-AC-26")]
#[test]
fn a_manifest_link_to_nothing_or_a_directory_is_not_passed_over() {
    for target in ["../absent.yaml", "../outside"] {
        assert_manifest_refused(
            |_, manifest| symlink(target, manifest).unwrap(),
            "path 'manifest.yaml' leaves the module root",
        );
    }
    for target in ["absent.yaml", "schemas"] {
        assert_manifest_refused(
            |_, manifest| symlink(target, manifest).unwrap(),
            "could not read",
        );
    }
}

#[trace("FR-013-AC-31")]
#[test]
fn a_manifest_that_is_not_a_regular_file_fails_the_load() {
    assert_manifest_refused(|_, manifest| make_pipe(manifest), "not a regular file");
    assert_manifest_refused(
        |_, manifest| fs::create_dir(manifest).unwrap(),
        "not a regular file",
    );
    assert_manifest_refused(
        |_, manifest| {
            make_pipe(&manifest.with_file_name("pipe"));
            symlink("pipe", manifest).unwrap();
        },
        "not a regular file",
    );
}

#[trace("FR-013-AC-31")]
#[test]
fn a_named_file_that_is_not_a_regular_file_fails_what_names_it() {
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp);
    make_pipe(&root.join("schemas/pipe.json"));
    symlink("pipe.json", root.join("schemas/pipe-link.json")).unwrap();
    // A socket path has a short limit, so it is bound outside and moved in.
    let socket = tmp.path().join("s");
    let _listener = UnixListener::bind(&socket).unwrap();
    fs::rename(&socket, root.join("schemas/socket.json")).unwrap();
    fs::create_dir(root.join("schemas/dir.json")).unwrap();
    let manifest = fs::read(root.join("manifest.yaml")).unwrap();

    let mut problems = Vec::new();
    let mut check = |key: &str, reference: &str, written: &str| {
        name_file(&root, key, reference);
        let named = root.clone();
        let registry = load_without_waiting(move || Registry::load_module(&named)).unwrap();
        let reasons = reasons(&registry);
        let left = match key {
            "clause_sets" => registry.clause_sets().count() == 0,
            "crosswalk_sets" => registry.crosswalk_sets().count() == 0,
            _ => registry.archetype("entity").is_none(),
        };
        if reasons.len() != 1
            || !reasons[0].contains(written)
            || !left
            || registry.archetype("enumeration").is_none()
        {
            problems.push(format!("{key}: {written}: {reasons:?}"));
        }
        fs::write(root.join("manifest.yaml"), &manifest).unwrap();
    };
    for key in [
        "frontmatter_schema_ref",
        "data_schema",
        "record_validation",
        "clause_sets",
        "crosswalk_sets",
    ] {
        for reference in ["pipe.json", "pipe-link.json", "socket.json", "dir.json"] {
            let reference = format!("schemas/{reference}");
            check(key, &reference, &reference);
        }
    }
    // A sibling that a `$ref` names.
    let written = format!("{BASE}/pipe.json");
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("{BASE}/Named.json"),
        "$ref": written,
    });
    fs::write(root.join("schemas/Named.json"), schema.to_string()).unwrap();
    for key in ["frontmatter_schema_ref", "data_schema"] {
        check(key, "schemas/Named.json", &written);
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[trace("FR-013-AC-30")]
#[test]
fn a_directory_that_becomes_a_link_while_it_is_read_shows_nothing() {
    let tmp = TempDir::new().unwrap();
    let root = module(&tmp);
    let [secret, _] = outside_contents();
    let schemas = root.join("schemas");
    let outside = tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    for entry in fs::read_dir(&schemas).unwrap() {
        fs::write(outside.join(entry.unwrap().file_name()), &secret).unwrap();
    }
    let moved = root.join("moved");
    let stop = AtomicBool::new(false);
    let shown = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                fs::rename(&schemas, &moved).unwrap();
                symlink("../outside", &schemas).unwrap();
                fs::remove_file(&schemas).unwrap();
                fs::rename(&moved, &schemas).unwrap();
            }
        });
        let shown = (0..500).any(|_| {
            let registry = Registry::load_module(&root).unwrap();
            let entity = registry.archetype("entity");
            let schema = entity.and_then(|entity| entity.frontmatter_schema.as_deref());
            report(&registry).contains(SECRET)
                || schema.is_some_and(|schema| schema.to_string().contains(SECRET))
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

/// A module at `<folder>/<name>` that declares no archetype.
fn neighbour(folder: &Path, name: &str) -> PathBuf {
    let root = folder.join(name);
    fs::create_dir_all(root.join("schemas")).unwrap();
    fs::write(
        root.join("manifest.yaml"),
        format!("name: {name}\nversion: 0.1.0\n"),
    )
    .unwrap();
    root
}

/// Every load that has both modules in it, in both orders for a closed set.
fn loads_of_both(folder: &Path, root: &Path, other: &Path) -> Vec<(&'static str, Registry)> {
    vec![
        ("search root", Registry::load_from(&[folder]).unwrap()),
        (
            "closed set",
            Registry::load_module_set(&[root, other]).unwrap(),
        ),
        (
            "closed set, other first",
            Registry::load_module_set(&[other, root]).unwrap(),
        ),
    ]
}

#[trace("FR-013-AC-32")]
#[test]
fn a_frontmatter_schema_of_another_module_of_the_load_is_used() {
    // The search reads the modules by name: one is before `mod` and one after.
    for name in ["base", "widgets"] {
        let tmp = TempDir::new().unwrap();
        let folder = tmp.path().join("modules");
        let root = module_in(&folder);
        let other = neighbour(&folder, name);
        let row = |root: &Path, kind: &str| {
            let schema = json!({ "type": kind }).to_string();
            fs::write(root.join("schemas/Row.json"), schema).unwrap();
        };
        // The schema means the file beside it and not the one of `mod`.
        row(&other, "string");
        row(&root, "integer");
        let shared = json!({
            "$id": format!("{BASE}/shared.json"), "type": "object", "required": ["row"],
            "properties": {"row": {"$ref": format!("{BASE}/Row.json")}}
        });
        fs::write(other.join("schemas/shared.json"), shared.to_string()).unwrap();
        symlink("shared.json", other.join("schemas/link.json")).unwrap();
        // The two modules name each other's files.
        fs::write(
            other.join("manifest.yaml"),
            format!(
                "name: {name}\nversion: 0.1.0\nartifact_types:\n- name: back\n  \
                 frontmatter_schema_ref: ../mod/schemas/front.json\n"
            ),
        )
        .unwrap();

        let check = |file: &str| {
            let reference = format!("../{name}/schemas/{file}");
            name_file(&root, "frontmatter_schema_ref", &reference);
            for (load, registry) in loads_of_both(&folder, &root, &other) {
                let at = format!("{load}: {reference}: {:?}", reasons(&registry));
                assert!(registry.failures().is_empty(), "{at}");
                let entity = registry.archetype("entity").expect(&at);
                let validator = entity.frontmatter_validator.as_ref().expect(&at);
                assert!(validator.is_valid(&json!({"row": "text"})), "{at}");
                assert!(!validator.is_valid(&json!({"row": 1})), "{at}");
                assert!(!validator.is_valid(&json!({})), "{at}");
                assert!(registry.archetype("back").is_some(), "{at}");
            }
        };
        check("shared.json");
        check("link.json");

        // The folder of the other module is a link to where it is.
        let elsewhere = tmp.path().join("elsewhere");
        fs::rename(&other, &elsewhere).unwrap();
        symlink(&elsewhere, &other).unwrap();
        // Its own reference is followed from there, where no `mod` is.
        fs::write(
            other.join("manifest.yaml"),
            format!(
                "name: {name}\nversion: 0.1.0\nartifact_types:\n- name: back\n  \
                 frontmatter_schema_ref: schemas/Row.json\n"
            ),
        )
        .unwrap();
        check("shared.json");
        check("link.json");

        let absent = format!("../{name}/schemas/absent.json");
        name_file(&root, "frontmatter_schema_ref", &absent);
        for (load, registry) in loads_of_both(&folder, &root, &other) {
            let reasons = reasons(&registry);
            assert_eq!(reasons.len(), 1, "{load}: {reasons:?}");
            assert!(reasons[0].contains(&absent), "{load}: {reasons:?}");
            assert!(!reasons[0].contains("leaves"), "{load}: {reasons:?}");
            assert!(registry.archetype("entity").is_none(), "{load}");
        }
    }
}

#[trace("FR-013-AC-33")]
#[test]
fn a_reference_that_leads_up_reaches_only_a_named_file_of_a_module_of_the_load() {
    const SHARED: &str = "../other/schemas/shared.json";
    const OWN_LINK: &str = "schemas/to-other.json";
    let mut problems = Vec::new();
    for content in outside_contents() {
        let tmp = TempDir::new().unwrap();
        let folder = tmp.path().join("modules");
        let root = module_in(&folder);
        let other = neighbour(&folder, "other");
        let third = neighbour(&folder, "third");
        // In no load, although it looks like a module.
        let outside = neighbour(tmp.path(), "outside");
        fs::create_dir(folder.join("plain")).unwrap();
        for file in [
            other.join("schemas/shared.json"),
            third.join("secret.json"),
            outside.join("secret.json"),
            folder.join("plain/secret.json"),
            folder.join("secret.json"),
        ] {
            fs::write(file, &content).unwrap();
        }
        symlink(
            outside.join("secret.json"),
            other.join("schemas/outside.json"),
        )
        .unwrap();
        symlink("../../third/secret.json", other.join("schemas/third.json")).unwrap();
        symlink(
            "../../mod/schemas/front.json",
            other.join("schemas/back.json"),
        )
        .unwrap();
        symlink("../third", other.join("linked")).unwrap();
        symlink("../../other/schemas/shared.json", root.join(OWN_LINK)).unwrap();

        let mut judge = |key: &str, reference: &str, load: &str, registry: &Registry| {
            let reasons = reasons(registry);
            let expected = format!("path '{reference}' leaves the module root");
            if reasons.len() != 1 || !reasons[0].contains(&expected) {
                problems.push(format!("{load}: {key}: {reference}: {reasons:?}"));
            }
            if report(registry).contains(SECRET) {
                problems.push(format!("{load}: {key}: {reference}: shows the content"));
            }
        };
        let all = [root.as_path(), &other, &third];
        for reference in [
            "../secret.json",
            "../../outside/secret.json",
            "../plain/secret.json",
            "../absent/secret.json",
            "../mod/schemas/front.json",
            "../other",
            "../other/../third/secret.json",
            "../other/../../outside/secret.json",
            "../other/schemas/outside.json",
            "../other/schemas/third.json",
            "../other/schemas/back.json",
            "../other/linked/secret.json",
            "schemas/../../other/schemas/shared.json",
            "./../other/schemas/shared.json",
            "..//other/schemas/shared.json",
            "../other/./schemas/shared.json",
            "..\\other\\schemas\\shared.json",
            OWN_LINK,
        ] {
            let key = "frontmatter_schema_ref";
            name_file(&root, key, reference);
            let registry = Registry::load_from(&[&folder]).unwrap();
            judge(key, reference, "search root", &registry);
            let registry = Registry::load_module_set(&all).unwrap();
            judge(key, reference, "closed set", &registry);
        }

        // A module beside this one that the load does not have.
        name_file(&root, "frontmatter_schema_ref", SHARED);
        let registry = Registry::load_module(&root).unwrap();
        judge("frontmatter_schema_ref", SHARED, "one module", &registry);
        let registry = Registry::load_module_set(&[&root, &third]).unwrap();
        judge(
            "frontmatter_schema_ref",
            SHARED,
            "set without it",
            &registry,
        );
        name_file(&root, "frontmatter_schema_ref", "schemas/front.json");

        for key in [
            "data_schema",
            "record_validation",
            "clause_sets",
            "crosswalk_sets",
        ] {
            let manifest = fs::read(root.join("manifest.yaml")).unwrap();
            for reference in [SHARED, OWN_LINK] {
                name_file(&root, key, reference);
                let registry = Registry::load_module_set(&all).unwrap();
                judge(key, reference, "closed set", &registry);
            }
            fs::write(root.join("manifest.yaml"), manifest).unwrap();
        }

        // What a schema of the other module names is confined to that module.
        name_file(
            &root,
            "frontmatter_schema_ref",
            "../other/schemas/refs.json",
        );
        for named in [
            "outside.json",
            "third.json",
            "../../outside/secret.json",
            "../../third/secret.json",
            "../../mod/schemas/front.json",
        ] {
            let written = format!("{BASE}/{named}");
            let schema = json!({"$id": format!("{BASE}/refs.json"), "$ref": written});
            fs::write(other.join("schemas/refs.json"), schema.to_string()).unwrap();
            let registry = Registry::load_module_set(&all).unwrap();
            judge("$ref", &written, "closed set", &registry);
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
