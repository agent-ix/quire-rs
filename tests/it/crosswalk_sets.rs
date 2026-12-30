//! FR-101 crosswalk sets: files that map between two clause sets.
//!
//! Every set here is synthetic, with `example.invalid` authorities.

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::loader::{load_single_module, LoadOutcome};
use quire_rs::{
    check_publishable, crosswalk_index, resolve_crosswalk_set, ClauseRef, ClauseSet, ClauseSetKey,
    CrosswalkAvailability, CrosswalkEntryRelation, CrosswalkOrigin, CrosswalkRelation,
    CrosswalkRelationship, CrosswalkSet, CrosswalkSide, Registry, RestrictedSetKind,
};
use serde_json::{json, Value};

const SENTINEL: &str = "SENTINEL-sprocket-rationale-4417";

fn key(id: &str, version: &str) -> Value {
    json!({"authority": "example.invalid", "id": id, "version": version})
}

/// A set with every member the format has.
fn crosswalk() -> Value {
    json!({
        "schemaVersion": "crosswalk-set-v1",
        "authority": "example.invalid",
        "id": "widgets-to-gears",
        "title": "Synthetic widgets to gears",
        "version": "1",
        "rights": {
            "structure": "original", "text": "original", "clearance_ref": null,
            "licence": "l", "attribution": "a", "share_alike": "s"
        },
        "provenance": {"method": "Written for this test", "basis": "A public method"},
        "from": key("widgets", "1"),
        "to": key("gears", "2"),
        "rows": [
            {"fromClause": "W-2", "toClause": "G-1", "relationship": "intersects_with",
             "strength": 4, "sourceRelation": "partial", "rationale": "Both name a tooth."},
            {"fromClause": "W-1", "toClause": "G-1", "relationship": "subset_of",
             "rationale": "One tooth is some teeth."},
            {"fromClause": "W-1", "toClause": "G-2", "relationship": "no_relationship",
             "rationale": "They only share a word."}
        ]
    })
}

fn clause_set(id: &str, version: &str, clauses: &[&str]) -> Value {
    let clauses: Vec<Value> = clauses
        .iter()
        .map(|clause| json!({"id": clause, "force": "mandatory"}))
        .collect();
    json!({
        "schemaVersion": "clause-set-v1", "authority": "example.invalid", "id": id,
        "title": format!("Synthetic {id}"), "version": version,
        "rights": {"structure": "original", "text": "original"},
        "clauses": clauses
    })
}

fn typed(document: &Value) -> ClauseSet {
    serde_json::from_value(document.clone()).unwrap()
}

fn write(dir: &Path, name: &str, manifest: &str, files: &[(&str, String)]) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("manifest.yaml"),
        format!("name: {name}\nversion: 0.1.0\n{manifest}"),
    )
    .unwrap();
    for (file, body) in files {
        fs::write(dir.join(file), body).unwrap();
    }
}

fn load(file: &str, body: &str) -> LoadOutcome {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "crosswalk-fixture",
        &format!("crosswalk_sets:\n  - {file}\n"),
        &[(file, body.to_string())],
    );
    load_single_module(dir.path())
}

fn loaded(document: &Value) -> CrosswalkSet {
    let outcome = load("set.json", &document.to_string());
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    outcome.modules[0].crosswalk_sets[0].as_ref().clone()
}

/// The one reason for which a document is refused, which names the file.
fn refusal(document: &Value) -> String {
    let outcome = load("set.json", &document.to_string());
    assert_eq!(outcome.failures.len(), 1, "{document}");
    assert!(outcome.failures[0].path.ends_with("set.json"));
    assert!(outcome.modules.iter().all(|m| m.crosswalk_sets.is_empty()));
    outcome.failures[0].reason.clone()
}

#[test]
#[trace("FR-101-AC-1")]
fn a_crosswalk_set_loads_and_keeps_every_field_and_the_order_of_its_rows() {
    let mut document = crosswalk();
    let typed_set: CrosswalkSet = serde_json::from_value(document.clone()).unwrap();
    for (file, body) in [
        ("set.json", document.to_string()),
        ("set.yaml", serde_yaml::to_string(&typed_set).unwrap()),
    ] {
        let outcome = load(file, &body);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let set = outcome.modules[0].crosswalk_sets[0].as_ref();
        assert_eq!(
            set.key().to_string(),
            "example.invalid/widgets-to-gears@1",
            "{file}"
        );
        let rows: Vec<_> = set
            .rows
            .iter()
            .map(|row| (row.from_clause.as_str(), row.to_clause.as_str()))
            .collect();
        assert_eq!(rows, [("W-2", "G-1"), ("W-1", "G-1"), ("W-1", "G-2")]);
        let json: CrosswalkSet =
            serde_json::from_str(&serde_json::to_string(set).unwrap()).unwrap();
        let yaml: CrosswalkSet =
            serde_yaml::from_str(&serde_yaml::to_string(set).unwrap()).unwrap();
        assert_eq!((&json, &yaml), (set, set));
    }
    // The engine writes the file's own members back; it holds no licence notes.
    let written = serde_json::to_value(loaded(&document)).unwrap();
    for name in ["licence", "attribution", "share_alike"] {
        document["rights"].as_object_mut().unwrap().remove(name);
    }
    assert_eq!(written, document);
}

#[test]
#[trace("FR-101-AC-2")]
fn a_malformed_list_a_path_that_leaves_and_a_file_without_rights_fail_load() {
    for list in ["not-a-list", "[1, 2]"] {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "bad-list",
            &format!("crosswalk_sets: {list}\n"),
            &[],
        );
        let outcome = load_single_module(dir.path());
        let message = format!("{:?}{:?}", outcome.manifest_errors, outcome.failures);
        assert!(message.contains("crosswalk_sets"), "{message}");
    }

    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("outside.json"), crosswalk().to_string()).unwrap();
    let root = dir.path().join("module");
    write(&root, "leaves", "crosswalk_sets: [../outside.json]\n", &[]);
    let outcome = load_single_module(&root);
    assert_eq!(outcome.failures.len(), 1);
    assert!(
        outcome.failures[0]
            .reason
            .contains("leaves the module root"),
        "{}",
        outcome.failures[0].reason
    );

    let mut bare = crosswalk();
    bare.as_object_mut().unwrap().remove("rights");
    let reason = refusal(&bare);
    assert!(
        reason.contains("set.json") && reason.contains("rights"),
        "{reason}"
    );
}

#[test]
#[trace("FR-101-AC-3")]
fn a_row_or_set_that_breaks_a_rule_is_named() {
    let set = "example.invalid/widgets-to-gears@1";
    let row = "row \"W-2\" to \"G-1\"";
    let cases: [(&str, Value, &[&str]); 17] = [
        ("/rows/0/rationale", json!(" \n"), &[set, row, "rationale"]),
        ("/rows/0/strength", json!(0), &[set, row, "strength"]),
        ("/rows/0/strength", json!(11), &[set, row, "strength"]),
        // Values that the typed reader refuses.
        ("/rows/0/strength", json!(256), &[set, row, "256"]),
        ("/rows/0/strength", json!(-1), &[set, row, "-1"]),
        ("/rows/0/strength", json!(4.5), &[set, row, "4.5"]),
        (
            "/rows/0/relationship",
            json!("satisfies"),
            &[set, row, "satisfies"],
        ),
        (
            "/rows/0/sourceRelation",
            json!("satisfies"),
            &[set, row, "satisfies"],
        ),
        (
            "/rows/2/rationale",
            json!([7]),
            &[set, "row \"W-1\" to \"G-2\""],
        ),
        ("/rows/2/toClause", json!([7]), &[set, "row at index 2"]),
        (
            "/rows/0/fromClause",
            json!("W-1"),
            &[set, "row \"W-1\" to \"G-1\"", "twice"],
        ),
        ("/rows/0/toClause", json!(""), &[set, "row \"W-2\" to \"\""]),
        (
            "/to",
            key("widgets", "1"),
            &[set, "example.invalid/widgets@1"],
        ),
        ("/from/version", json!(" "), &[set, "from.version"]),
        ("/provenance/method", json!(""), &[set, "provenance.method"]),
        ("/rights/text", json!("none"), &[set, "rationale"]),
        (
            "/rights/text",
            json!("explicitly_cleared"),
            &[set, "clearance_ref"],
        ),
    ];
    for (pointer, value, needles) in cases {
        let mut document = crosswalk();
        *document.pointer_mut(pointer).unwrap() = value;
        // JSON is YAML, and this file goes through the YAML reader.
        let yaml = load("set.yaml", &document.to_string());
        assert_eq!(yaml.failures.len(), 1, "{pointer}");
        for reason in [&refusal(&document), &yaml.failures[0].reason] {
            for needle in needles {
                assert!(reason.contains(needle), "{pointer}: {reason}");
            }
        }
    }

    let mut other = crosswalk();
    other["schemaVersion"] = json!("clause-set-v1");
    assert!(refusal(&other).contains("schemaVersion"));
}

#[test]
#[trace("FR-101-AC-10")]
fn an_undeclared_or_repeated_member_is_refused() {
    let cases: [(&str, &str); 5] = [
        ("", "in the crosswalk set"),
        ("/rights", "in the crosswalk set"),
        ("/provenance", "in the crosswalk set"),
        ("/from", "in the crosswalk set"),
        ("/rows/1", "in row \"W-1\" to \"G-1\""),
    ];
    for (pointer, place) in cases {
        let mut document = crosswalk();
        let object = document.pointer_mut(pointer).unwrap();
        object["dischargedBy"] = json!("x");
        let reason = refusal(&document);
        assert!(
            reason.contains("unknown field \"dischargedBy\"") && reason.contains(place),
            "{pointer}: {reason}"
        );
    }

    let twice = crosswalk().to_string().replacen(
        "\"rationale\":\"Both name a tooth.\"",
        "\"rationale\":\"a\",\"rationale\":\"b\"",
        1,
    );
    let outcome = load("set.json", &twice);
    assert_eq!(outcome.failures.len(), 1);
    let reason = &outcome.failures[0].reason;
    assert!(
        reason.contains("twice") && reason.contains("row \"W-2\" to \"G-1\""),
        "{reason}"
    );
}

#[test]
#[trace("FR-101-AC-4")]
fn both_loaded_sides_are_available_and_an_unknown_clause_is_named() {
    let widgets = typed(&clause_set("widgets", "1", &["W-1", "W-2"]));
    let gears = typed(&clause_set("gears", "2", &["G-1", "G-2"]));
    let resolution = resolve_crosswalk_set(&loaded(&crosswalk()), [&gears, &widgets]);
    assert_eq!(resolution.from, CrosswalkAvailability::Available);
    assert_eq!(resolution.to, CrosswalkAvailability::Available);
    assert!(resolution.unknown_clauses.is_empty());

    // Two rows name G-1, which this version of the set does not hold.
    let gears = typed(&clause_set("gears", "2", &["G-2"]));
    let resolution = resolve_crosswalk_set(&loaded(&crosswalk()), [&widgets, &gears]);
    assert_eq!(resolution.to, CrosswalkAvailability::Available);
    assert_eq!(resolution.unknown_clauses.len(), 1);
    let unknown = &resolution.unknown_clauses[0];
    assert_eq!(unknown.side, CrosswalkSide::To);
    assert_eq!(unknown.clause.clause, "G-1");
    assert_eq!(unknown.clause.set, gears.key());
}

#[test]
#[trace("FR-101-AC-5")]
fn a_side_that_is_not_loaded_in_that_version_is_unavailable() {
    let widgets = typed(&clause_set("widgets", "1", &["W-1", "W-2"]));
    let other_version = typed(&clause_set("gears", "3", &[]));
    for loaded_sets in [vec![&widgets], vec![&widgets, &other_version]] {
        let resolution = resolve_crosswalk_set(&loaded(&crosswalk()), loaded_sets);
        assert_eq!(resolution.from, CrosswalkAvailability::Available);
        assert_eq!(resolution.to, CrosswalkAvailability::Unavailable);
        assert!(resolution.unknown_clauses.is_empty());
    }
}

/// A module with `widgets`, which holds one inline crosswalk to `gears`, and the
/// crosswalk set.
fn mixed(dir: &Path, text: &str) -> LoadOutcome {
    let mut widgets = clause_set("widgets", "1", &["W-1", "W-2"]);
    widgets["rights"]["text"] = json!(text);
    widgets["crosswalks"] = json!([{
        "sourceClause": "W-1",
        "target": {"set": key("gears", "2"), "clause": "G-1"},
        "relation": "informative",
        "rationale": SENTINEL
    }]);
    let mut set = crosswalk();
    set["rights"]["text"] = json!(text);
    set["rows"][0]["rationale"] = json!(SENTINEL);
    write(
        dir,
        "mixed",
        "clause_sets: [widgets.json]\ncrosswalk_sets: [set.json]\n",
        &[
            ("widgets.json", widgets.to_string()),
            ("set.json", set.to_string()),
        ],
    );
    let outcome = load_single_module(dir);
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    outcome
}

fn clause(id: &str, version: &str, clause: &str) -> ClauseRef {
    ClauseRef {
        set: serde_json::from_value::<ClauseSetKey>(key(id, version)).unwrap(),
        clause: clause.to_string(),
    }
}

#[test]
#[trace("FR-101-AC-6")]
fn the_index_finds_inline_crosswalks_and_set_rows_from_either_end() {
    let dir = tempfile::tempdir().unwrap();
    let outcome = mixed(dir.path(), "original");
    let index = crosswalk_index(&outcome.modules);
    assert_eq!(index.entries().len(), 4);

    let at_target: Vec<_> = index.at(&clause("gears", "2", "G-1")).collect();
    assert_eq!(at_target.len(), 3);
    assert!(at_target.iter().all(|(side, _)| *side == CrosswalkSide::To));
    let inline = at_target[0].1;
    assert!(
        matches!(&inline.origin, CrosswalkOrigin::ClauseSet(key) if key.id == "widgets"),
        "{inline:?}"
    );
    assert_eq!(
        inline.relation,
        CrosswalkEntryRelation::Inline(CrosswalkRelation::Informative)
    );
    let row = at_target[1].1;
    assert!(
        matches!(&row.origin, CrosswalkOrigin::CrosswalkSet(key) if key.id == "widgets-to-gears"),
        "{row:?}"
    );
    assert_eq!(
        row.relation,
        CrosswalkEntryRelation::Set(CrosswalkRelationship::IntersectsWith)
    );
    assert_eq!(
        serde_json::to_value(&row.relation).unwrap(),
        "intersects_with"
    );
    assert_eq!(
        serde_json::to_value(&inline.relation).unwrap(),
        "informative"
    );
    assert_eq!(row.source_relation, Some(CrosswalkRelation::Partial));
    assert_eq!(
        row.origin.key().to_string(),
        "example.invalid/widgets-to-gears@1"
    );
    assert_eq!(inline.origin.key(), &inline.from.set);
    assert_eq!(inline.source_relation, None);

    let at_source: Vec<_> = index.at(&clause("widgets", "1", "W-2")).collect();
    assert_eq!(at_source, [(CrosswalkSide::From, row)]);
    assert_eq!(index.at(&clause("gears", "3", "G-1")).count(), 0);
}

#[test]
#[trace("FR-101-AC-7")]
fn a_licensed_crosswalk_set_is_reported_without_its_rationales() {
    let dir = tempfile::tempdir().unwrap();
    let outcome = mixed(dir.path(), "licensed");
    let restricted = check_publishable(&outcome.modules[0]);
    let kinds: Vec<_> = restricted
        .iter()
        .map(|set| (set.kind, set.id.as_str(), set.text_clauses))
        .collect();
    assert_eq!(
        kinds,
        [
            (RestrictedSetKind::ClauseSet, "widgets", 0),
            (RestrictedSetKind::CrosswalkSet, "widgets-to-gears", 3)
        ]
    );
    assert!(!format!("{restricted:?}").contains(SENTINEL));
    let index = crosswalk_index(&outcome.modules);
    assert_eq!(index.entries().len(), 4);
    assert!(!format!("{index:?}").contains(SENTINEL));

    let dir = tempfile::tempdir().unwrap();
    let outcome = mixed(dir.path(), "original");
    assert!(check_publishable(&outcome.modules[0]).is_empty());
    assert!(format!("{:?}", crosswalk_index(&outcome.modules)).contains(SENTINEL));
}

#[test]
#[trace("FR-101-AC-9")]
fn a_module_without_the_key_holds_no_crosswalk_set() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "plain",
        "clause_sets: [set.json]\n",
        &[("set.json", clause_set("widgets", "1", &["W-1"]).to_string())],
    );
    let outcome = load_single_module(dir.path());
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    assert_eq!(outcome.modules[0].clause_sets.len(), 1);
    assert!(outcome.modules[0].crosswalk_sets.is_empty());
}

#[test]
#[trace("FR-101-AC-11")]
fn a_key_with_two_contents_keeps_the_first_and_names_both_modules() {
    let dir = tempfile::tempdir().unwrap();
    let mut changed = crosswalk();
    changed["title"] = json!("Another title");
    for (name, body) in [
        ("module-a", crosswalk()),
        ("module-b", changed),
        ("module-c", crosswalk()),
    ] {
        write(
            &dir.path().join(name),
            name,
            "crosswalk_sets: [set.json]\n",
            &[("set.json", body.to_string())],
        );
    }
    let registry = Registry::load_from(&[dir.path()]).unwrap();
    let titles: Vec<_> = registry
        .crosswalk_sets()
        .map(|set| set.title.as_str())
        .collect();
    assert_eq!(titles, ["Synthetic widgets to gears"]);
    let found: Vec<_> = registry
        .diagnostics()
        .iter()
        .map(ToString::to_string)
        .filter(|message| message.starts_with("DuplicateCrosswalkSet"))
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    for name in ["example.invalid/widgets-to-gears@1", "module-a", "module-b"] {
        assert!(found[0].contains(name), "{found:?}");
    }
    let strict = Registry::load_strict(&[dir.path()]).unwrap_err();
    assert!(
        strict.to_string().contains("DuplicateCrosswalkSet"),
        "{strict}"
    );
}

#[test]
#[trace("FR-101-AC-12")]
fn a_value_of_the_wrong_type_is_refused_without_its_text() {
    let mut rows = crosswalk()["rows"].clone();
    rows[0]["rationale"] = json!(SENTINEL);
    let first = rows[0].clone();
    for (pointer, value, place) in [
        ("/rows", json!({"first": first}), "in the crosswalk set"),
        ("/rows/0", json!(SENTINEL), "in the row at index 0"),
        ("/rows/0", json!([first]), "in the row at index 0"),
        ("/from", json!([SENTINEL]), "in the crosswalk set"),
        ("/provenance", json!(SENTINEL), "in the crosswalk set"),
    ] {
        let mut document = crosswalk();
        *document.pointer_mut(pointer).unwrap() = value;
        let reason = refusal(&document);
        assert!(
            reason.contains(place) && reason.contains(pointer),
            "{pointer}: {reason}"
        );
        assert!(!reason.contains(SENTINEL), "{pointer}: {reason}");
    }

    let mut set = clause_set("widgets", "1", &["W-1"]);
    set["clauses"] = json!({"id": "W-1", "force": "mandatory", "text": SENTINEL});
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "clauses-as-a-mapping",
        "clause_sets: [set.json]\n",
        &[("set.json", set.to_string())],
    );
    let failures = load_single_module(dir.path()).failures;
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0].reason.contains("/clauses"),
        "{}",
        failures[0].reason
    );
    assert!(!format!("{failures:?}").contains(SENTINEL));
}

#[test]
#[trace("FR-101-AC-11")]
fn the_lookups_take_the_first_set_with_a_key() {
    let dir = tempfile::tempdir().unwrap();
    for (name, relationship, clauses) in [
        ("module-a", "equal", &["G-1", "G-2"][..]),
        ("module-b", "no_relationship", &[]),
    ] {
        let mut set = crosswalk();
        set["rows"][0]["relationship"] = json!(relationship);
        let mut gears = clause_set("gears", "2", clauses);
        if let Some(clause) = clauses.first() {
            gears["crosswalks"] = json!([{
                "sourceClause": clause,
                "target": {"set": key("widgets", "1"), "clause": "W-1"},
                "relation": "informative"
            }]);
        }
        write(
            &dir.path().join(name),
            name,
            "clause_sets: [gears.json]\ncrosswalk_sets: [set.json]\n",
            &[
                ("gears.json", gears.to_string()),
                ("set.json", set.to_string()),
            ],
        );
    }
    let modules: Vec<_> = ["module-a", "module-b"]
        .iter()
        .flat_map(|name| load_single_module(&dir.path().join(name)).modules)
        .collect();
    let index = crosswalk_index(&modules);
    assert_eq!(index.entries().len(), 4);
    let relations: Vec<_> = index
        .at(&clause("widgets", "1", "W-2"))
        .map(|(_, entry)| entry.relation.clone())
        .collect();
    assert_eq!(
        relations,
        [CrosswalkEntryRelation::Set(CrosswalkRelationship::Equal)]
    );
    // The second module has the same clause set without the inline crosswalk and
    // without the clauses.
    let sets = modules.iter().flat_map(|module| &module.clause_sets);
    let resolution = resolve_crosswalk_set(&loaded(&crosswalk()), sets.map(AsRef::as_ref));
    assert_eq!(resolution.to, CrosswalkAvailability::Available);
    assert!(resolution.unknown_clauses.is_empty(), "{resolution:?}");
}

#[test]
#[trace("FR-083-AC-6", "FR-083-AC-8", "FR-101-AC-7")]
fn restricted_crosswalk_sets_come_after_restricted_clause_sets() {
    let mut set = crosswalk();
    set["id"] = json!("a-crosswalk");
    set["rights"]["text"] = json!("licensed");
    let mut clauses = clause_set("z-clauses", "1", &["Z-1"]);
    clauses["rights"]["text"] = json!("licensed");
    for (manifest, expected) in [
        (
            "clause_sets: [clauses.json]\ncrosswalk_sets: [set.json]\n",
            &["z-clauses", "a-crosswalk"][..],
        ),
        ("crosswalk_sets: [set.json]\n", &["a-crosswalk"]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "restricted",
            manifest,
            &[
                ("clauses.json", clauses.to_string()),
                ("set.json", set.to_string()),
            ],
        );
        let outcome = load_single_module(dir.path());
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let ids: Vec<_> = check_publishable(&outcome.modules[0])
            .into_iter()
            .map(|set| set.id)
            .collect();
        assert_eq!(ids, expected);
    }
}
