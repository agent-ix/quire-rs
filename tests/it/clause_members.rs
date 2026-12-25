//! FR-073 closed member set of a clause-set file.
//!
//! `quire publish-check` loads one module with `load_single_module`, refuses on
//! any load failure and only then asks `check_publishable`. A refused set is
//! therefore a failure here that no verdict is read after.

use std::fs;

use ix_trace_rs::trace;
use quire_rs::check_publishable;
use quire_rs::loader::{load_single_module, LoadOutcome};
use serde_json::{json, Value};

/// A synthetic set that carries every member the input schema declares.
fn full() -> Value {
    let strings = json!(["x"]);
    let target = json!({"set": {"authority": "example.invalid", "id": "other", "version": "1"}, "clause": "C-9"});
    let record = json!({
        "title": "t", "url": "u", "edition": "e", "read": "r", "limits": "l", "statement": "s",
        "level": "v", "dimension": "d", "ids": strings, "identifiers": strings,
        "levels": strings, "values": strings
    });
    json!({
        "schemaVersion": "clause-set-v1",
        "authority": "example.invalid",
        "id": "full",
        "title": "Synthetic full set",
        "version": "1",
        "rights": {
            "structure": "citation_only", "text": "original", "clearance_ref": null,
            "licence": "l", "attribution": "a", "share_alike": "s"
        },
        "source": {
            "title": "t", "identifier": "i", "officialUrl": "https://example.invalid",
            "applicationDates": [{"date": "d", "source": "s", "clauses": strings, "provisions": "p", "scope": "c", "amendedBy": "a"}],
            "applicationExceptions": [{"date": "d", "source": "s", "text": "t"}],
            "amendments": [{"act": "a", "appliesFrom": "d", "article": "r", "clauses": strings, "identifier": "i", "officialUrl": "u", "source": "s"}]
        },
        "classificationDimensions": {"impact": {"values": ["low", "high"], "order": [["low"], ["high"]]}},
        "outputCatalog": {"record": {"kind": "record", "description": "d", "producers": ["run"]}},
        "clauses": [{
            "id": "C-1",
            "force": "mandatory",
            "title": "Synthetic title",
            "text": "Synthetic text",
            "subjects": strings,
            "obligatedActors": strings,
            "approvalRoles": strings,
            "styles": {"plain": "p"},
            "applicability": {"op": "all", "terms": [
                {"op": "eq", "dimension": "impact", "value": "low"},
                {"op": "not", "term": {"op": "in", "dimension": "impact", "values": ["high"]}},
                {"op": "any", "terms": [{"op": "at_least", "dimension": "impact", "value": "low"}]}
            ]},
            "expectedOutputs": ["record"],
            "notExcludable": "n",
            "reportingObligations": [{
                "regime": "r", "stage": "s",
                "deadline": {"kind": "k", "hours": 1, "days": 1, "months": 1, "awareHours": 1, "ordinaryHours": 1, "trustHours": 1, "stage": "s", "occurrence": "first"},
                "recipient": "r", "recipientKinds": strings, "contents": strings,
                "citations": strings, "conditions": strings, "note": "n"
            }]
        }],
        "crosswalks": [{"sourceClause": "C-1", "target": target, "relation": "partial", "rationale": "r"}],
        "scope": {
            "schema": "s", "selection": "s",
            "omissions": [{"what": "w", "ids": strings, "reason": "r", "heldBy": strings}],
            "comparison": {"status": "s", "reason": "r", "edition": "e", "method": "m", "date": "d", "comparedBy": "c", "sourceIds": 1, "record": "r"}
        },
        "labels": {"C-1": "l"},
        "verification": {"date": "d", "outcome": "o", "verifier": "v"},
        "reportingObligationSchema": "reporting-packs/v1",
        "applicabilitySources": [record], "crosswalkSources": [record], "forceSources": [record],
        "levelSources": [record], "numberSources": [record],
        "objectiveReferences": {"A-1": {"section": "s", "dataItems": strings}},
        "cprtCrosswalks": [{
            "sourceElementId": "s", "relation": "r", "rationale": "r", "target": target,
            "normalization": {"from": "f", "to": "t", "method": "m", "reason": "r"},
            "provenance": {"direction": "d", "focalElement": "f", "referenceElement": "r", "row": 1, "worksheet": "w",
                "workbook": {"id": "i", "released": "r", "title": "t", "url": "u", "version": "v"}}
        }],
        "unmappedSourceClauses": strings
    })
}

/// Load a module whose one clause set is `body`, written under `name`.
fn load(name: &str, body: &str) -> LoadOutcome {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("manifest.yaml"),
        format!("name: members-fixture\nversion: 0.1.0\nclause_sets:\n  - {name}\n"),
    )
    .unwrap();
    fs::write(dir.path().join(name), body).unwrap();
    load_single_module(dir.path())
}

/// Assert that the set is refused, naming the file and every `needle`.
fn refused(name: &str, body: &str, needles: &[&str]) {
    let outcome = load(name, body);
    assert_eq!(outcome.failures.len(), 1, "{body}\n{:?}", outcome.failures);
    let failure = &outcome.failures[0];
    assert!(failure.path.ends_with(name), "{:?}", failure.path);
    assert!(failure.reason.contains(name), "{}", failure.reason);
    for needle in needles {
        assert!(
            failure.reason.contains(needle),
            "{needle}: {}",
            failure.reason
        );
    }
    assert!(
        outcome
            .modules
            .iter()
            .all(|module| module.clause_sets.is_empty()),
        "a refused set was loaded"
    );
}

/// Both file forms of `document`.
fn forms(document: &Value) -> [(&'static str, String); 2] {
    [
        ("set.json", serde_json::to_string_pretty(document).unwrap()),
        ("set.yaml", serde_yaml::to_string(document).unwrap()),
    ]
}

#[test]
#[trace("FR-073-AC-17")]
fn a_set_with_every_declared_member_loads_and_is_publishable() {
    for (name, body) in forms(&full()) {
        let outcome = load(name, &body);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        assert_eq!(outcome.modules[0].clause_sets.len(), 1);
        assert!(check_publishable(&outcome.modules[0]).is_empty());
    }
}

#[test]
#[trace("FR-073-AC-15")]
fn an_undeclared_member_is_refused_at_every_level() {
    // The object that gets the member, and whether it is inside clause C-1.
    let places = [
        ("", false),
        ("/rights", false),
        ("/source", false),
        ("/source/applicationDates/0", false),
        ("/source/applicationExceptions/0", false),
        ("/source/amendments/0", false),
        ("/classificationDimensions/impact", false),
        ("/outputCatalog/record", false),
        ("/clauses/0", true),
        ("/clauses/0/applicability", true),
        ("/clauses/0/applicability/terms/0", true),
        ("/clauses/0/applicability/terms/1", true),
        ("/clauses/0/applicability/terms/1/term", true),
        ("/clauses/0/applicability/terms/2/terms/0", true),
        ("/clauses/0/reportingObligations/0", true),
        ("/clauses/0/reportingObligations/0/deadline", true),
        ("/crosswalks/0", false),
        ("/crosswalks/0/target", false),
        ("/crosswalks/0/target/set", false),
        ("/scope", false),
        ("/scope/omissions/0", false),
        ("/scope/comparison", false),
        ("/verification", false),
        ("/numberSources/0", false),
        ("/objectiveReferences/A-1", false),
        ("/cprtCrosswalks/0", false),
        ("/cprtCrosswalks/0/target", false),
        ("/cprtCrosswalks/0/normalization", false),
        ("/cprtCrosswalks/0/provenance", false),
        ("/cprtCrosswalks/0/provenance/workbook", false),
    ];
    for (pointer, in_clause) in places {
        let mut document = full();
        document
            .pointer_mut(pointer)
            .and_then(Value::as_object_mut)
            .unwrap_or_else(|| panic!("no object at {pointer:?}"))
            .insert("heading".into(), json!("Publisher wording"));
        let place = if in_clause {
            "clause \"C-1\""
        } else {
            "the clause set"
        };
        for (name, body) in forms(&document) {
            refused(name, &body, &["unknown field \"heading\"", place]);
        }
    }
}

#[test]
#[trace("FR-073-AC-15")]
fn a_misspelled_empty_or_foreign_member_of_a_clause_is_refused() {
    // Misspelled declared members, an empty name, and empty values.
    for (member, value) in [
        ("titel", json!("Publisher wording")),
        ("Title", json!("Publisher wording")),
        ("Text", json!("Publisher wording")),
        ("obligated_actors", json!(["x"])),
        ("", json!("Publisher wording")),
        ("heading", json!("")),
        ("heading", Value::Null),
        ("heading", json!([])),
        ("heading", json!({})),
    ] {
        let mut document = full();
        document["clauses"][0][member] = value;
        let needle = format!("unknown field {member:?}");
        for (name, body) in forms(&document) {
            refused(name, &body, &[&needle, "clause \"C-1\""]);
        }
    }
    // A member that another `op` takes is not read by this one.
    for (pointer, member, value) in [
        ("/clauses/0/applicability/terms/0", "values", json!(["x"])),
        ("/clauses/0/applicability", "value", json!("x")),
    ] {
        let mut document = full();
        document.pointer_mut(pointer).unwrap()[member] = value;
        let needle = format!("unknown field {member:?}");
        for (name, body) in forms(&document) {
            refused(name, &body, &[&needle, "clause \"C-1\""]);
        }
    }
}

const HEAD: &str = "schemaVersion: clause-set-v1\nauthority: example.invalid\nid: raw\n\
                    title: Raw\nversion: \"1\"\nrights:\n  structure: original\n  text: none\n";

#[test]
#[trace("FR-073-AC-15")]
fn a_non_string_yaml_key_is_refused() {
    for key in ["7", "true", "~"] {
        let body = format!("{HEAD}clauses:\n  - id: C-1\n    force: mandatory\n    {key}: words\n");
        refused("set.yaml", &body, &["unknown field", "clause \"C-1\""]);
    }
    let body =
        format!("{HEAD}clauses:\n  - id: C-1\n    force: mandatory\n    ? [a]\n    : words\n");
    refused("set.yaml", &body, &[]);
}

#[test]
#[trace("FR-073-AC-16")]
fn a_key_given_twice_is_refused_in_json_and_yaml() {
    let yaml = |tail: &str| format!("{HEAD}clauses:\n  - id: C-1\n    force: mandatory\n{tail}");
    let json = |clause: &str, tail: &str| {
        format!(
            "{{\"schemaVersion\":\"clause-set-v1\",\"authority\":\"example.invalid\",\"id\":\"raw\",\
             \"title\":\"Raw\",\"version\":\"1\",\
             \"rights\":{{\"structure\":\"original\",\"text\":\"none\"}},\
             \"clauses\":[{{\"id\":\"C-1\",\"force\":\"mandatory\"{clause}}}]{tail}}}"
        )
    };
    // A repeated member of a clause, of a free-key map inside it, and of one
    // outside any clause.
    for (body, key) in [
        (yaml("    title: a\n    title: b\n"), "clauses[0].title"),
        (
            yaml("    styles:\n      plain: a\n      plain: b\n"),
            "clauses[0].styles.plain",
        ),
    ] {
        refused("set.yaml", &body, &[key, "clause \"C-1\""]);
    }
    for (body, key) in [
        (
            json(",\"title\":\"a\",\"title\":\"b\"", ""),
            "clauses[0].title",
        ),
        (
            json(",\"styles\":{\"plain\":\"a\",\"plain\":\"b\"}", ""),
            "clauses[0].styles.plain",
        ),
    ] {
        refused("set.json", &body, &[key, "clause \"C-1\""]);
    }
    let labels = ",\"labels\":{\"C-1\":\"a\",\"C-1\":\"b\"}";
    refused("set.json", &json("", labels), &["labels.C-1"]);
    let labels = yaml("labels:\n  C-1: a\n  C-1: b\n");
    refused("set.yaml", &labels, &["labels.C-1"]);
}
