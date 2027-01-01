//! FR-112 described fields.
//!
//! A `column` stands in a `store`, the store holds a `device`, and the device's
//! table labels its fields; the engine knows none of these names.

use ix_trace_rs::trace;
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::Registry;
use tempfile::TempDir;

use crate::declaration_drop::sole_drop;
use crate::field_limits::{corpus, messages, record as plain, validate, write};
use crate::link_agreement::validate_members;

const LABELS: &str = "  - name: one-label\n    from: [column]\n    field: field_name\n    \
    link:\n    - {edges: [stands_in], direction: outgoing, to: [store]}\n    \
    - {edges: [holds], direction: outgoing, to: [device]}\n    \
    edges: [carries]\n    to: [label]\n    check: label-differs\n";

fn module(name: &str, entries: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "schemas/label.json",
        r#"{"type": "object", "properties": {"level": {"enum": ["high", "low"]}}}"#,
    );
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: {name}\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/{name}\n  \
             exports: [column, store, device, label, unit]\n  targets: [json-schema, markdown]\n  \
             mappings: [relationships, field-links]\nedge_types:\n  \
             stands_in: {{description: x, category: structural, inverse: has_column}}\n  \
             holds: {{description: x, category: structural}}\n  \
             carries: {{description: x, category: traceability}}\n  \
             measures: {{description: x, category: structural}}\nartifact_types:\n\
             - {{name: column, allowed_links: {{stands_in: [store, device], carries: [label, unit]}}}}\n\
             - {{name: store, allowed_links: {{holds: [device]}}}}\n\
             - {{name: device, allowed_links: {{carries: [label, unit], measures: [label]}}}}\n\
             - {{name: label, frontmatter_schema_ref: schemas/label.json}}\n- {{name: unit}}\n\
             traceability:\n  described_fields:\n{entries}"
        ),
    );
    dir
}

fn load(entries: &str) -> (TempDir, Registry) {
    let dir = module("described", entries);
    let registry = Registry::load_module(dir.path()).expect("loads");
    (dir, registry)
}

type Doc = (&'static str, String);

/// A record whose tables are read as those of an object of its type.
fn record(id: &str, ty: &str, extra: &str, rels: &[(&str, &str)]) -> String {
    plain(id, ty, &format!("object: {ty}\n{extra}"), rels)
}

fn column(id: &'static str, field: &str, holder: &str, labels: &[&str]) -> Doc {
    let mut rels = vec![("stands_in", holder)];
    rels.extend(labels.iter().map(|label| ("carries", *label)));
    let field = match field {
        "" => String::new(),
        name => format!("field_name: {name}\n"),
    };
    (id, record(id, "column", &field, &rels))
}

fn store(id: &'static str, devices: &[&str]) -> Doc {
    let rels: Vec<_> = devices.iter().map(|device| ("holds", *device)).collect();
    (id, record(id, "store", "", &rels))
}

/// A device with one row for each of `rows`: a field and its label cell.
fn device(id: &'static str, rows: &[(&str, &str)]) -> Doc {
    let rows: String = rows
        .iter()
        .map(|(field, labels)| format!("| {field} | String | 1 | | {labels} | L-3 |\n"))
        .collect();
    let table = format!(
        "\n## Properties\n\n| Field | Type | Multiplicity | Constraints | Carries | Measures |\n\
         |---|---|---|---|---|---|\n{rows}"
    );
    (id, record(id, "device", "", &[]) + &table)
}

/// `docs` with a store that holds the device `D-1`, and three labels.
fn found(docs: &[Doc]) -> Vec<String> {
    let (_m, registry) = load(LABELS);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let mut all = vec![store("S-1", &["D-1"])];
    all.extend(["L-1", "L-2", "L-3"].map(|id| (id, record(id, "label", "", &[]))));
    all.extend_from_slice(docs);
    messages(&validate(&corpus(&all), &registry), "label-differs")
}

#[trace("FR-112-AC-1")]
#[test]
fn a_record_links_to_what_its_field_links_to() {
    let serial = device("D-1", &[("serial", "L-1")]);
    let differs = found(&[column("C-1", "serial", "S-1", &["L-2"]), serial.clone()]);
    assert_eq!(
        differs,
        [
            "'C-1' carries 'L-2', and the field 'serial' of 'D-1', which it describes, carries \
             'L-1' — declared by 'one-label'"
        ]
    );
    let same = column("C-1", "serial", "S-1", &["L-1"]);
    assert_eq!(found(&[same.clone(), serial]), [""; 0]);
}

#[trace("FR-112-AC-1")]
#[test]
fn one_label_has_the_same_name_by_id_and_by_address() {
    let (_m, registry) = load(LABELS);
    let with = |label| {
        let docs = [
            column("C-1", "serial", "S-1", &[label]),
            store("S-1", &["D-1"]),
            device("D-1", &[("serial", "ix://o/a/L-1")]),
            ("L-1", record("L-1", "label", "", &[])),
            ("L-2", record("L-2", "label", "", &[])),
        ];
        let report = validate_members(&[("o/a", &corpus(&docs))], &registry);
        messages(&report, "label-differs").len()
    };
    assert_eq!((with("L-1"), with("L-2")), (0, 1));
}

#[trace("FR-112-AC-2")]
#[test]
fn every_label_counts_and_their_order_does_not() {
    let both = device("D-1", &[("serial", "L-1, L-2")]);
    let with = |labels: &[&str]| found(&[column("C-1", "serial", "S-1", labels), both.clone()]);
    assert_eq!(with(&["L-1"]).len(), 1);
    assert_eq!(with(&["L-1", "L-2", "L-3"]).len(), 1);
    assert_eq!(with(&["L-2", "L-1"]), [""; 0]);
}

#[trace("FR-112-AC-3")]
#[test]
fn what_cannot_be_compared_is_not_reported() {
    let labeled = device("D-1", &[("serial", "L-1"), ("colour", "")]);
    for lone in [
        column("C-1", "", "S-1", &["L-2"]),
        column("C-1", "serial", "S-1", &[]),
        column("C-1", "weight", "S-1", &["L-2"]),
        column("C-1", "[serial]", "S-1", &["L-2"]),
        column("C-1", "colour", "S-1", &["L-2"]),
        column("C-1", "serial", "S-2", &["L-2"]),
        column("C-1", "serial", "S-1", &["L-2", "L-9"]),
    ] {
        let text = lone.1.clone();
        let docs = [lone, labeled.clone(), store("S-2", &[])];
        assert_eq!(found(&docs), [""; 0], "{text}");
    }
    for cell in ["L-9", "L-1, L-9"] {
        let docs = [
            column("C-1", "serial", "S-1", &["L-2"]),
            device("D-1", &[("serial", cell)]),
        ];
        assert_eq!(found(&docs), [""; 0], "{cell}");
    }
}

#[trace("FR-112-AC-4")]
#[test]
fn only_the_row_and_the_columns_named_are_read() {
    let rows = [("`serial`", "L-1"), ("colour", "L-2")];
    let with = |label| {
        found(&[
            column("C-1", "serial", "S-1", &[label]),
            device("D-1", &rows),
        ])
    };
    assert_eq!(with("L-1"), [""; 0]);
    let differs = with("L-2");
    assert_eq!(differs.len(), 1, "{differs:?}");
    assert!(!differs[0].contains("L-3"), "{differs:?}");
}

#[trace("FR-112-AC-4")]
#[test]
fn a_target_of_another_archetype_and_the_columns_own_rows_are_left_out() {
    let unit = ("U-1", record("U-1", "unit", "", &[]));
    let with = |cell: &str, labels: &[&str]| {
        let docs = [
            column("C-1", "serial", "S-1", labels),
            device("D-1", &[("serial", cell)]),
            unit.clone(),
        ];
        found(&docs).len()
    };
    assert_eq!(with("U-1, L-1", &["L-1"]), 0);
    assert_eq!(with("L-1", &["L-1", "U-1"]), 0);
    assert_eq!(with("U-1", &["L-1"]), 0);
    assert_eq!(with("U-1, L-1", &["L-2", "U-1"]), 1);

    let (id, mut text) = column("C-1", "serial", "S-1", &["L-1"]);
    text.push_str(
        "\n## Properties\n\n| Field | Type | Multiplicity | Constraints | Carries |\n\
         |---|---|---|---|---|\n| note | String | 1 | | L-2 |\n",
    );
    let docs = [(id, text), device("D-1", &[("serial", "L-1")])];
    assert_eq!(found(&docs), [""; 0]);
}

/// A label that states the criterion `<id>-AC-1`.
fn label_with_criterion(id: &'static str) -> Doc {
    let table =
        format!("\n## Acceptance Criteria\n\n| ID | Criteria |\n|---|---|\n| {id}-AC-1 | x |\n");
    (id, record(id, "label", "", &[]) + &table)
}

#[trace("FR-112-AC-7")]
#[test]
fn a_criterion_names_the_record_that_states_it_on_either_side() {
    let (_m, registry) = load(&format!(
        "{LABELS}  trace_targets:\n  - {{name: criterion, archetype: label, section: Acceptance \
         Criteria, id_column: ID}}\n  obligations:\n  - {{name: criterion, target: criterion, \
         statement_column: Criteria}}\n"
    ));
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let with = |own: &str, cell: &str| {
        let docs = [
            column("C-1", "serial", "S-1", &[own]),
            store("S-1", &["D-1"]),
            device("D-1", &[("serial", cell)]),
            label_with_criterion("L-1"),
            label_with_criterion("L-2"),
        ];
        messages(&validate(&corpus(&docs), &registry), "label-differs").len()
    };
    assert_eq!((with("L-2", "L-1-AC-1"), with("L-1", "L-1-AC-1")), (1, 0));
    assert_eq!((with("L-2-AC-1", "L-1"), with("L-1-AC-1", "L-1")), (1, 0));
}

#[trace("FR-112-AC-7")]
#[test]
fn a_link_stated_from_the_other_end_counts() {
    let dir = module("described", LABELS);
    let path = dir.path().join("manifest.yaml");
    let text = std::fs::read_to_string(&path).expect("manifest");
    let carries = "carries: {description: x, category: traceability";
    let inverse = text.replace(carries, &format!("{carries}, inverse: carried_by"));
    std::fs::write(&path, inverse).expect("written");
    let registry = Registry::load_module(dir.path()).expect("loads");
    let docs = [
        column("C-1", "serial", "S-1", &[]),
        store("S-1", &["D-1"]),
        device("D-1", &[("serial", "L-1")]),
        ("L-1", record("L-1", "label", "", &[])),
        ("L-2", record("L-2", "label", "", &[("carried_by", "C-1")])),
    ];
    let found = messages(&validate(&corpus(&docs), &registry), "label-differs");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("'C-1' carries 'L-2'"), "{found:?}");
}

#[trace("FR-112-AC-5")]
#[test]
fn a_malformed_entry_drops_itself_alone() {
    let step = "{edges: [stands_in], direction: outgoing, to: [store]}";
    let good = [
        ("name", "bad"),
        ("from", "[column]"),
        ("field", "f"),
        ("link", step),
        ("edges", "[carries]"),
        ("to", "[label]"),
        ("check", "c"),
    ];
    let three = format!("[{step}, {step}, {step}]");
    for (key, value) in [
        ("from", "[]"),
        ("field", "' '"),
        ("edges", "[]"),
        ("to", "[]"),
        ("link", "[]"),
        ("link", three.as_str()),
        ("link", "{edges: [stands_in], to: [store]}"),
        ("link", "{edges: [], direction: outgoing, to: [store]}"),
        ("link", "{edges: [holds], direction: outgoing, to: []}"),
        ("link", "{edges: [holds], direction: sideways, to: [store]}"),
        ("check", "'two words'"),
    ] {
        let body: Vec<String> = good
            .iter()
            .map(|(name, usual)| format!("{name}: {}", if *name == key { value } else { usual }))
            .collect();
        let entry = format!("  - {{{}}}\n", body.join(", "));
        let (_m, registry) = load(&format!("{entry}{LABELS}"));
        let (kind, item, reason) = sole_drop(&registry);
        assert_eq!(
            (kind, item.as_str()),
            ("described_field", "bad"),
            "{entry}: {reason}"
        );
        assert_eq!(names(&registry), ["one-label"], "{entry}");
    }
    let blank = LABELS.replace("one-label", "' '");
    let (_m, registry) = load(&format!("{blank}{LABELS}"));
    assert_eq!(sole_drop(&registry).0, "described_field");
    assert_eq!(names(&registry), ["one-label"]);
    let (_m, registry) = load(&format!("{LABELS}{LABELS}"));
    let (kind, item, _) = sole_drop(&registry);
    assert_eq!((kind, item.as_str()), ("described_field", "one-label"));
}

/// The names of the entries that `registry` kept.
fn names(registry: &Registry) -> Vec<String> {
    let model = registry.traceability().expect("model");
    let entries = model.described_fields.iter();
    entries.map(|rule| rule.name.clone()).collect()
}

#[trace("FR-112-AC-5")]
#[test]
fn modules_agree_on_an_entry_or_lose_it() {
    let both = |second: &str| {
        let (a, b) = (module("one", LABELS), module("two", second));
        let registry = Registry::load_module_set(&[a.path(), b.path()]).expect("modules load");
        let entries = registry.traceability().map(|m| m.described_fields.len());
        entries.unwrap_or_default()
    };
    assert_eq!(both(LABELS), 1);
    assert_eq!(both(&LABELS.replace("label-differs", "other-check")), 0);

    let (_m, registry) = load(&LABELS.replace("from: [column]", "from: [colum]"));
    let report = validate(&corpus(&[]), &registry);
    let undeclared = messages(&report, "undeclared-relation-vocabulary");
    assert_eq!(undeclared.len(), 1, "{undeclared:?}");
    assert!(undeclared[0].contains("colum"), "{undeclared:?}");

    let (_m, registry) = load(&LABELS.replace("field: field_name", "field: feild_name"));
    let docs = [column("C-1", "serial", "S-1", &["L-2"])];
    let dead = messages(
        &validate(&corpus(&docs), &registry),
        "undeclared-relation-vocabulary",
    );
    assert_eq!(dead.len(), 1, "{dead:?}");
    assert!(dead[0].contains("feild_name"), "{dead:?}");
}

#[trace("FR-112-AC-6")]
#[test]
fn each_holder_is_compared_and_the_order_of_documents_is_not_read() {
    let one_step = LABELS.replace(
        "    - {edges: [holds], direction: outgoing, to: [device]}\n",
        "",
    );
    let (_m, registry) = load(&one_step.replace("to: [store]", "to: [device]"));
    let labels = ["L-1", "L-2", "L-3"].map(|id| (id, record(id, "label", "", &[])));
    let mut docs = vec![
        column("C-1", "serial", "D-1", &["L-2"]),
        device("D-1", &[("serial", "L-1")]),
    ];
    docs.extend(labels.clone());
    let report = validate(&corpus(&docs), &registry);
    assert_eq!(messages(&report, "label-differs").len(), 1);

    let (_m, registry) = load(LABELS);
    let mut docs = vec![
        column("C-1", "serial", "S-1", &["L-2"]),
        column("C-2", "serial", "S-1", &["L-1"]),
        column("C-3", "colour", "S-1", &["L-1"]),
        store("S-1", &["D-1", "D-2"]),
        device("D-1", &[("serial", "L-1"), ("colour", "L-1")]),
        device("D-2", &[("serial", "L-2")]),
    ];
    docs.extend(labels);
    let report = validate(&corpus(&docs), &registry);
    let once = messages(&report, "label-differs");
    assert_eq!(once.len(), 2, "{once:?}");
    for (message, pair) in once.iter().zip([["'C-1'", "'D-1'"], ["'C-2'", "'D-2'"]]) {
        assert!(pair.iter().all(|id| message.contains(id)), "{once:?}");
    }
    let renamed = TempDir::new().expect("tempdir");
    for (index, (_, body)) in docs.iter().rev().enumerate() {
        write(renamed.path(), &format!("spec/{index}.md"), body);
    }
    let mut again = messages(&validate(&renamed, &registry), "label-differs");
    again.sort();
    assert_eq!(again, once);

    let mut severity = GrammarSeverityMap::new();
    let key = "trace:label-differs".to_string();
    severity.insert(key, GrammarSeverityLevel::Error);
    let raised = validate(&corpus(&docs), &registry.with_grammar_severity(severity));
    assert!(raised.errors.iter().any(|f| f.reason == "label-differs"));
}

#[trace("FR-112-AC-6")]
#[test]
fn a_holder_of_another_member_and_links_in_other_forms_are_read() {
    let (_m, registry) = load(LABELS);
    let label = |id| (id, record(id, "label", "", &[]));
    let there = corpus(&[
        device("D-1", &[("serial", "ix://o/b/L-1")]),
        label("L-1"),
        label("L-2"),
    ]);
    let rows = "\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n\
                |---|---|---|---|\n| label | carries | ix://o/b/L-2 | 1 |\n";
    let field = "field_name: serial\n";
    let here = corpus(&[
        ("C-1", record("C-1", "column", field, &[]) + rows),
        (
            "S-1",
            record(
                "S-1",
                "store",
                "",
                &[("has_column", "C-1"), ("holds", "ix://o/b/D-1")],
            ),
        ),
    ]);
    let report = validate_members(&[("o/a", &here), ("o/b", &there)], &registry);
    let found = messages(&report, "label-differs");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("o/b"), "{found:?}");
}

#[trace("FR-096-AC-33")]
#[test]
fn a_flow_rule_follows_three_links() {
    let steps = "[{edge: stands_in, direction: outgoing, to: [store]}, \
                 {edge: holds, direction: outgoing, to: [device]}, \
                 {edge: carries, direction: outgoing, to: [label]}]";
    let rule = |path: &str| {
        format!(
            "{LABELS}  flow_rules:\n  - {{name: far, subject: [column], check: far-label, \
             rationale: x, match: [{{path: {path}, field: level, any_of: [high]}}]}}\n"
        )
    };
    let (_m, registry) = load(&rule(steps));
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let denied = |holds: &[&str], label: &str, stands_in: &str| {
        let docs = [
            column("C-1", "serial", stands_in, &[]),
            store("S-1", holds),
            store("S-2", &[]),
            device("D-1", &[("serial", label)]),
            ("L-1", record("L-1", "label", "level: high\n", &[])),
            ("L-2", record("L-2", "label", "level: low\n", &[])),
        ];
        messages(&validate(&corpus(&docs), &registry), "far-label").len()
    };
    assert_eq!(denied(&["D-1"], "L-1", "S-1"), 1);
    assert_eq!(denied(&["D-1"], "L-2", "S-1"), 0);
    let docs = [
        column("C-1", "serial", "S-1", &[]),
        store("S-1", &["D-1"]),
        ("D-1", record("D-1", "device", "", &[("carries", "L-1")])),
        ("L-1", record("L-1", "label", "level: high\n", &[])),
    ];
    let stated = messages(&validate(&corpus(&docs), &registry), "far-label");
    assert_eq!(stated.len(), 1, "{stated:?}");
    assert_eq!(denied(&["D-1"], "", "S-1"), 0);
    assert_eq!(denied(&[], "L-1", "S-1"), 0);
    assert_eq!(denied(&["D-1"], "L-1", "S-2"), 0);

    let four = steps.replace(
        "}]",
        "}, {edge: carries, direction: outgoing, to: [label]}]",
    );
    let (_m, registry) = load(&rule(&four));
    let failures = format!("{:?}", registry.failures());
    assert!(failures.contains("at most three steps"), "{failures}");
}
