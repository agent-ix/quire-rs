//! FR-105: evidence kinds, the facts a type provides and the facts a clause
//! needs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::{
    diff_clause_sets, parse_document, shown_facts, ClauseSet, Diagnostic, FactPlace, Registry,
};
use tempfile::TempDir;

const KINDS: &str = r#"
evidence_kinds:
  completed-training:
    description: A person finished a training.
    facts:
      person: Who was trained.
      completed: That the person finished it.
      date: When it was finished.
"#;

const TRAINING: &str = r#"
edge_types:
  trained: {category: governance, description: Names who was trained.}
object_types:
  - name: course_result
    allowed_links: {trained: ["*"]}
    provides:
      completed-training:
        person: {link: trained}
        completed: {field: outcome, is: [passed, completed]}
        date: completed_on
    body_extraction:
      yield_pattern:
        match:
          id: {from: frontmatter_field, path: [id], required: true}
          outcome: {from: section_body, after_heading: Outcome, required: true}
          completed_on: {from: frontmatter_field, path: [completed_on], required: false}
"#;

fn module(root: &Path, name: &str, body: &str, clause_set: Option<&str>) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let sets = clause_set.map_or("", |set| {
        std::fs::write(dir.join("set.json"), set).unwrap();
        "clause_sets: [set.json]\n"
    });
    let manifest = format!("name: {name}\nversion: 1.0.0\n{sets}{body}");
    std::fs::write(dir.join("manifest.yaml"), manifest).unwrap();
}

fn clause_set(clause: &str) -> String {
    format!(
        r#"{{"schemaVersion": "clause-set-v1", "authority": "example", "id": "set",
            "title": "Set", "version": "1",
            "rights": {{"structure": "original", "text": "none"}},
            "outputCatalog": {{
              "training": {{"kind": "record", "description": "Training of the staff.",
                "producers": ["customer-artifact"]}},
              "plan": {{"kind": "document", "description": "A plan."}}}},
            "clauses": [{{"id": "C-1", "force": "mandatory",
              "expectedOutputs": ["training"]{clause}}}]}}"#
    )
}

const NEEDS: &str = r#", "needs": {"training": {"completed-training": ["person", "completed"]}}"#;

fn registry(modules: &[(&str, &str)]) -> Registry {
    let tmp = TempDir::new().unwrap();
    for (name, body) in modules {
        module(tmp.path(), name, body, None);
    }
    Registry::load_from(&[tmp.path()]).unwrap()
}

fn unknown(registry: &Registry) -> Vec<String> {
    registry
        .diagnostics()
        .iter()
        .filter(|one| matches!(one, Diagnostic::UnknownEvidence { .. }))
        .map(ToString::to_string)
        .collect()
}

fn course_result(frontmatter: &str, outcome: &str, rows: &str) -> String {
    format!(
        "---\nid: T-1\ntype: course_result\n{frontmatter}---\n# T-1\n\n## Outcome\n\n{outcome}\n\n\
         ## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n{rows}"
    )
}

const WHO: &str = "| who | trained | ix://example/people/P-1 | 1 |\n";

fn shown(registry: &Registry, record: &str) -> Vec<String> {
    let archetype = registry.archetype("course_result").unwrap();
    let shown = shown_facts(archetype, &parse_document(record));
    assert_eq!(shown.len(), 1);
    shown["completed-training"].iter().cloned().collect()
}

#[trace("FR-105-AC-1", "FR-105-AC-3")]
#[test]
fn a_kind_of_one_module_is_provided_by_a_type_of_another() {
    let registry = registry(&[("a-kinds", KINDS), ("b-training", TRAINING)]);
    assert!(unknown(&registry).is_empty(), "{:?}", unknown(&registry));
    let kind = &registry.evidence_kinds()["completed-training"];
    assert_eq!(kind.facts["person"], "Who was trained.");
    let provides = registry.archetype("course_result").unwrap().provides();
    assert_eq!(
        provides["completed-training"],
        BTreeMap::from([
            (
                "person".to_string(),
                FactPlace::Link {
                    verb: "trained".to_string()
                }
            ),
            (
                "completed".to_string(),
                FactPlace::Field {
                    name: "outcome".to_string(),
                    is: vec!["passed".to_string(), "completed".to_string()]
                }
            ),
            (
                "date".to_string(),
                FactPlace::Field {
                    name: "completed_on".to_string(),
                    is: Vec::new()
                }
            ),
        ])
    );
}

#[trace("FR-105-AC-1")]
#[test]
fn a_kind_that_says_nothing_fails_the_manifest() {
    for (body, part) in [
        ("{description: '', facts: {a: b}}", "description"),
        ("{description: x, facts: {}}", "facts"),
        ("{description: x, facts: {a: ' '}}", "\"a\""),
        ("{description: x, facts: {a: b}, roles: []}", "roles"),
    ] {
        let tmp = TempDir::new().unwrap();
        module(
            tmp.path(),
            "m",
            &format!("evidence_kinds: {{k: {body}}}\n"),
            None,
        );
        let error = Registry::load_from(&[tmp.path()]).unwrap_err().to_string();
        assert!(error.contains(part), "{body}: {error}");
    }
}

#[trace("FR-105-AC-2")]
#[test]
fn the_first_of_two_different_kinds_wins_and_is_reported() {
    let other = KINDS.replace("Who was trained.", "Somebody.");
    let same = registry(&[("a", KINDS), ("b", KINDS)]);
    assert!(same.diagnostics().is_empty(), "{:?}", same.diagnostics());
    let both = registry(&[("a", KINDS), ("b", &other)]);
    assert_eq!(
        both.evidence_kinds()["completed-training"].facts["person"],
        "Who was trained."
    );
    assert!(both.diagnostics().iter().any(|one| matches!(
        one,
        Diagnostic::DuplicateEvidenceKind { name, modules }
            if name == "completed-training" && modules == &["a", "b"]
    )));
}

#[trace("FR-105-AC-4")]
#[test]
fn a_fact_without_a_place_in_the_type_refuses_the_type() {
    for (from, to, names) in [
        ("date: completed_on", "date: finished_on", "\"finished_on\""),
        ("{link: trained}", "{link: teaches}", "\"teaches\""),
        ("{link: trained}", "{section: Who}", "person must be"),
        ("is: [passed, completed]", "is: []", "completed must be"),
    ] {
        let registry = registry(&[("a", KINDS), ("b", &TRAINING.replace(from, to))]);
        assert!(registry.archetype("course_result").is_none(), "{to}");
        let failures = registry.failures();
        assert_eq!(failures.len(), 1, "{to}: {failures:?}");
        let reason = &failures[0].reason;
        assert!(
            reason.contains("provides.completed-training.") && reason.contains(names),
            "{to}: {reason}"
        );
    }
}

#[trace("FR-105-AC-5")]
#[test]
fn a_kind_or_a_fact_that_nothing_declares_is_reported_and_refused_by_a_strict_load() {
    let tmp = TempDir::new().unwrap();
    module(tmp.path(), "b-training", TRAINING, None);
    module(tmp.path(), "c-pack", "", Some(&clause_set(NEEDS)));
    let alone = Registry::load_from(&[tmp.path()]).unwrap();
    assert!(alone.archetype("course_result").is_some());
    assert_eq!(
        unknown(&alone),
        [
            "UnknownEvidence: module 'b-training' type 'course_result' names the evidence kind 'completed-training', which is not in any evidence_kinds registry",
            "UnknownEvidence: module 'c-pack' clause 'set/1/C-1' names the evidence kind 'completed-training', which is not in any evidence_kinds registry",
        ]
    );
    assert!(Registry::load_strict(&[tmp.path()]).is_err());

    // The pack alone also passes a strict load: only its kind is not known.
    let pack = TempDir::new().unwrap();
    module(pack.path(), "c-pack", "", Some(&clause_set(NEEDS)));
    assert!(Registry::load_strict(&[pack.path()]).is_ok());

    module(tmp.path(), "a-kinds", KINDS, None);
    assert!(Registry::load_strict(&[tmp.path()]).is_ok());

    module(
        tmp.path(),
        "c-pack",
        "",
        Some(&clause_set(
            &NEEDS.replace("\"completed\"", "\"competence\""),
        )),
    );
    assert_eq!(
        unknown(&Registry::load_from(&[tmp.path()]).unwrap()),
        ["UnknownEvidence: module 'c-pack' clause 'set/1/C-1' names the fact 'competence', which the evidence kind 'completed-training' does not have"]
    );
    assert!(Registry::load_strict(&[tmp.path()]).is_err());
}

#[trace("FR-105-AC-6", "FR-105-AC-7", "FR-105-AC-8")]
#[test]
fn a_record_shows_the_facts_that_it_fills() {
    let registry = registry(&[("a", KINDS), ("b", TRAINING)]);
    let date = "completed_on: '2026-01-12'\n";
    for (record, facts) in [
        (
            course_result(date, "`passed`", WHO),
            &["completed", "date", "person"][..],
        ),
        (
            course_result("", "completed", WHO),
            &["completed", "person"],
        ),
        // A value that says the opposite does not show the fact.
        (course_result(date, "`failed`", WHO), &["date", "person"]),
        // Neither does a blank value, a marker, or a row without a target.
        (
            course_result("completed_on: ' '\n", "{{ outcome }}", ""),
            &[],
        ),
        (
            course_result("", "passed", "| who | trained | | 1 |\n"),
            &["completed"],
        ),
        // The link can also stand in the frontmatter.
        (
            course_result(
                "relationships:\n  - {target: ix://example/people/P-1, type: trained}\n",
                "passed",
                "",
            ),
            &["completed", "person"],
        ),
        // A link by another verb is another fact.
        (
            course_result("", "passed", &WHO.replace("trained", "enrolled")),
            &["completed"],
        ),
    ] {
        assert_eq!(shown(&registry, &record), facts, "{record}");
    }
}

#[trace("FR-105-AC-6")]
#[test]
fn a_type_that_provides_nothing_shows_nothing() {
    let body = TRAINING.replace("provides:", "defaults:");
    let registry = registry(&[("b", &body)]);
    let archetype = registry.archetype("course_result").unwrap();
    let record = parse_document(&course_result("", "passed", WHO));
    assert!(shown_facts(archetype, &record).is_empty());
}

#[trace("FR-105-AC-9")]
#[test]
fn needs_round_trip_and_an_absent_member_stays_absent() {
    let with: ClauseSet = serde_json::from_str(&clause_set(NEEDS)).unwrap();
    with.validate().unwrap();
    assert_eq!(
        with.clauses[0].needs["training"]["completed-training"],
        ["person", "completed"]
    );
    let json = serde_json::to_string(&with).unwrap();
    assert_eq!(serde_json::from_str::<ClauseSet>(&json).unwrap(), with);

    let without: ClauseSet = serde_json::from_str(&clause_set("")).unwrap();
    without.validate().unwrap();
    assert!(!serde_json::to_string(&without).unwrap().contains("needs"));

    let mut later = with.clone();
    later.version = "2".into();
    later.clauses[0]
        .needs
        .get_mut("training")
        .unwrap()
        .get_mut("completed-training")
        .unwrap()
        .pop();
    let diff = diff_clause_sets(&with, &later).unwrap();
    assert_eq!(diff.changed.len(), 1);
    let schema = serde_json::from_str(include_str!(
        "../../schemas/output/clause-diff-v1.schema.json"
    ))
    .unwrap();
    let schema = jsonschema::validator_for(&schema).unwrap();
    let mut value = serde_json::to_value(&diff).unwrap();
    assert!(schema.is_valid(&value), "{value}");
    value["changed"][0]["after"]["needs"]["training"]["completed-training"] = serde_json::json!([]);
    assert!(!schema.is_valid(&value));
}

#[trace("FR-105-AC-10")]
#[test]
fn needs_that_no_record_can_meet_are_refused() {
    let names = BTreeSet::from([
        (
            r#"{"plan": {"completed-training": ["person"]}}"#,
            "\"plan\"",
        ),
        (r#"{"training": {}}"#, "no evidence kind"),
        (r#"{"training": {" k": ["person"]}}"#, "\" k\""),
        (r#"{"training": {"k": []}}"#, "the facts of \"k\""),
        (r#"{"training": {"k": ["a", "a"]}}"#, "the facts of \"k\""),
        (r#"{"training": {"k": [" "]}}"#, "the facts of \"k\""),
    ]);
    for (needs, says) in names {
        let set: ClauseSet =
            serde_json::from_str(&clause_set(&format!(r#", "needs": {needs}"#))).unwrap();
        let error = set.validate().unwrap_err().to_string();
        assert!(
            error.contains("clause \"C-1\" needs") && error.contains(says),
            "{needs}: {error}"
        );
    }
}
