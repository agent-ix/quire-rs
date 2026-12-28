//! FR-058-AC-54, AC-55: a declaration that names verbs reads the rows of a
//! `## Relationships` table as it reads frontmatter edges.

use ix_trace_rs::trace;
use quire_rs::assurance::RelationAvailability;
use quire_rs::corpus::{relation_report, CorpusMember, RelationReportMember, RowState, Spec};
use quire_rs::symbols::extract_tree;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::{build_assurance_export, AssuranceInput, Registry};
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, write};
use crate::link_agreement::validate_members;

const RELATIONS: &str = "  required_relations:\n  \
    - {name: owned, from: part, edges: [owned_by], to: [unit], direction: outgoing, check: no-owner}\n  \
    - {name: owns, from: unit, edges: [owned_by], to: [part], direction: incoming, check: owns-nothing}\n  \
    - name: needed-is-owned\n    from: part\n    edges: [checked_by]\n    to: [unit]\n    direction: outgoing\n    \
    when_any: [{verb: needs, direction: outgoing, other: [part]}]\n    check: unchecked\n";

const LINKS: &str = "  field_consistency:\n  \
    - {name: level, from: part, field: level, edges: [needs], direction: outgoing, to: part, to_field: level, \
    order_from: {archetype: part, field: level}, rule: not_below, check: level-order}\n  \
    field_limits:\n  \
    - {name: size, from: part, field: size, link: {edges: [owned_by], direction: outgoing, to: [unit]}, \
    at_most: {amount: max_size}, check: too-large}\n  \
    row_order:\n  \
    - {name: order, from: plan, section: Sequence, order_column: Order, item_column: Part, \
    after: {edges: [needs], direction: outgoing, to: [part]}, check: out-of-order}\n  \
    link_agreement:\n  \
    - {name: same, from: part, subject: {edges: [needs], direction: outgoing, to: [part]}, \
    link: {edges: [checked_by], direction: outgoing, to: [unit]}, \
    reaches: {edges: [checks], direction: outgoing, to: [part]}, check: other-part}\n";

fn module(traceability: &str, mappings: &str) -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "schemas/Part.json",
        r#"{"type": "object", "properties": {"level": {"enum": ["low", "high"]}, "size": {}}}"#,
    );
    let links = "owned_by: [unit], needs: [part], checked_by: [unit], checks: [part]";
    let verbs: String = ["owned_by", "needs", "checked_by", "checks"]
        .iter()
        .map(|verb| format!("  {verb}: {{description: x, category: structural}}\n"))
        .collect();
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: rows\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/rows\n  \
             exports: [part, unit, plan]\n  targets: [json-schema, markdown]\n  \
             mappings: [{mappings}]\nedge_types:\n{verbs}artifact_types:\n\
             - {{name: part, frontmatter_schema_ref: schemas/Part.json, allowed_links: {{{links}}}}}\n\
             - {{name: unit, allowed_links: {{{links}}}}}\n- {{name: plan}}\n\
             traceability:\n{traceability}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (dir, registry)
}

type Doc<'a> = (&'a str, String);

fn doc<'a>(id: &'a str, kind: &str, fields: &str, rows: &[(&str, &str)]) -> Doc<'a> {
    let mut text = format!(
        "---\nid: {id}\ntype: {kind}\nobject: {kind}\ntitle: {id}\n{fields}---\n\n# {id}\n"
    );
    if !rows.is_empty() {
        text.push_str(
            "\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n",
        );
        for (index, (verb, target)) in rows.iter().enumerate() {
            text.push_str(&format!("| r{index} | {verb} | {target} | 0..1 |\n"));
        }
    }
    (id, text)
}

fn found(registry: &Registry, check: &str, docs: &[Doc]) -> Vec<String> {
    let dir = corpus(docs);
    messages(&validate_members(&[("o/a", &dir)], registry), check)
}

#[trace("FR-058-AC-54")]
#[test]
fn a_row_satisfies_a_required_relation_from_either_end() {
    let (_m, registry) = module(RELATIONS, "relationships");
    let unit = || doc("U-1", "unit", "", &[]);
    let owned = |target: &str| doc("P-1", "part", "", &[("owned_by", target)]);

    for target in ["ix://o/a/U-1", "`ix://o/a/U-1`"] {
        let docs = [unit(), owned(target)];
        assert_eq!(found(&registry, "no-owner", &docs), [""; 0]);
        assert_eq!(found(&registry, "owns-nothing", &docs), [""; 0]);
    }
    for part in [doc("P-1", "part", "", &[]), owned("ix://o/a/U-9")] {
        let docs = [unit(), part];
        let missing = found(&registry, "no-owner", &docs);
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert!(missing[0].contains("'P-1'"), "{missing:?}");
        assert_eq!(found(&registry, "owns-nothing", &docs).len(), 1);
    }

    // Through two repositories.
    let (a, b) = (corpus(&[owned("ix://o/b/U-1")]), corpus(&[unit()]));
    let report = validate_members(&[("o/a", &a), ("o/b", &b)], &registry);
    assert_eq!(messages(&report, "no-owner"), [""; 0]);
    assert_eq!(messages(&report, "owns-nothing"), [""; 0]);

    // A `when_any` condition a row holds.
    let needs = doc("P-1", "part", "", &[("needs", "ix://o/a/P-2")]);
    let docs = [needs, doc("P-2", "part", "", &[])];
    let unchecked = found(&registry, "unchecked", &docs);
    assert_eq!(unchecked.len(), 1, "{unchecked:?}");
    assert!(unchecked[0].contains("'P-1'"), "{unchecked:?}");
}

#[trace("FR-058-AC-54")]
#[test]
fn the_report_and_the_assurance_projection_read_the_same_rows() {
    let (_m, registry) = module(RELATIONS, "relationships");
    let dir = corpus(&[
        doc("U-1", "unit", "", &[]),
        doc("P-1", "part", "", &[("owned_by", "ix://o/a/U-1")]),
        doc("P-2", "part", "", &[]),
    ]);
    let load = quire_rs::corpus::walk::load_repo(&dir.path().join("spec"));
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("o/a".to_string()),
        load,
    }])
    .expect("corpus");
    let member = RelationReportMember {
        root: dir.path(),
        matrix: &[],
        unread_sources: &[],
    };
    let report = relation_report(&spec, &registry, &[member], &[]).expect("report");
    let states: Vec<_> = report
        .relations
        .iter()
        .filter(|section| section.name == "owned")
        .flat_map(|section| &section.rows)
        .map(|row| (row.document.id.as_str(), row.state))
        .collect();
    assert_eq!(
        states,
        [("P-1", RowState::Covered), ("P-2", RowState::Uncovered)]
    );

    let export = build_assurance_export(AssuranceInput {
        spec: &spec,
        registry: &registry,
        corpus_root: dir.path(),
        symbols: &extract_tree(dir.path()),
        symbol_graph: &SymbolGraph::default(),
    })
    .expect("export");
    let owned: Vec<_> = export
        .relation_observations
        .iter()
        .filter(|o| o.declaration == "owned")
        .map(|o| (o.subject.as_deref(), o.availability))
        .collect();
    assert_eq!(
        owned,
        [
            (Some("P-1"), RelationAvailability::Available),
            (Some("P-2"), RelationAvailability::Missing)
        ]
    );
}

/// A part that breaks each rule of [`LINKS`] through its links only.
fn breaking(frontmatter: &str, rows: &[(&str, &str)]) -> Vec<Doc<'static>> {
    let sequence = "\n## Sequence\n\n| Order | Part |\n|---|---|\n| 1 | P-1 |\n| 2 | P-2 |\n";
    let (id, plan) = doc("L-1", "plan", "", &[]);
    let fields = format!("level: low\nsize: 5\n{frontmatter}");
    vec![
        doc("P-1", "part", &fields, rows),
        doc("P-2", "part", "level: high\nsize: 1\n", &[]),
        doc("P-3", "part", "level: low\nsize: 1\n", &[]),
        doc(
            "U-1",
            "unit",
            "max_size: 4\n",
            &[("checks", "ix://o/a/P-3")],
        ),
        (id, plan + sequence),
    ]
}

#[trace("FR-058-AC-55", "FR-058-AC-56")]
#[test]
fn each_hop_and_link_follows_a_row_as_a_frontmatter_edge() {
    let (_m, registry) = module(LINKS, "relationships");
    let stated = [
        ("needs", "ix://o/a/P-2"),
        ("owned_by", "ix://o/a/U-1"),
        ("checked_by", "ix://o/a/U-1"),
    ];
    let frontmatter: String = stated
        .iter()
        .map(|(verb, target)| format!("  - {{type: {verb}, target: \"{target}\"}}\n"))
        .collect();
    let frontmatter = format!("relationships:\n{frontmatter}");
    // The findings that name P-1's links, not those of a part without any.
    let about = |docs: &[Doc], check: &str, part: &str| -> Vec<String> {
        let mut all = found(&registry, check, docs);
        all.retain(|message| message.contains(part));
        all
    };
    for (check, part) in [
        ("level-order", "'P-1'"),
        ("too-large", "above max_size 4"),
        ("out-of-order", "places 'P-1' at 1, not after 'P-2' at 2"),
        ("other-part", "is about 'P-2' but links to 'U-1'"),
    ] {
        let as_rows = about(&breaking("", &stated), check, part);
        assert_eq!(as_rows.len(), 1, "{check}: {as_rows:?}");
        assert_eq!(as_rows, about(&breaking(&frontmatter, &[]), check, part));
        let both = about(&breaking(&frontmatter, &stated), check, part);
        assert_eq!(as_rows, both, "one link in both forms");
        assert_eq!(about(&breaking("", &[]), check, part), [""; 0], "{check}");
    }

    // The same links in columns of the Properties table (FR-075 CR-002).
    let (_c, columns) = module(LINKS, "relationships, field-links");
    let mut in_columns = breaking("", &[]);
    in_columns[0].1.push_str(
        "\n## Properties\n\n\
         | Field | Type | Multiplicity | Constraints | Needs | Owned By | Checked By |\n\
         |---|---|---|---|---|---|---|\n\
         | a | String | 1 | | P-2 | | |\n| b | String | 1 | | | U-1 | U-1 |\n",
    );
    for (check, part) in [
        ("level-order", "'P-1'"),
        ("too-large", "above max_size 4"),
        ("out-of-order", "places 'P-1' at 1, not after 'P-2' at 2"),
        ("other-part", "is about 'P-2' but links to 'U-1'"),
    ] {
        let mut stated = found(&columns, check, &in_columns);
        stated.retain(|message| message.contains(part));
        assert_eq!(stated.len(), 1, "{check}: {stated:?}");
    }

    let dangling = [("needs", "ix://o/a/P-9"), ("owned_by", "ix://o/a/U-9")];
    for (check, target) in [
        ("too-large", "'ix://o/a/U-9', which is not loaded"),
        ("out-of-order", "'ix://o/a/P-9', which is not loaded"),
        ("other-part", "'ix://o/a/P-9', which is not loaded"),
    ] {
        let named = about(&breaking("", &dangling), check, target);
        assert_eq!(named.len(), 1, "{check}: {named:?}");
    }
}

#[trace("FR-058-AC-55")]
#[test]
fn a_table_of_a_module_without_the_mapping_states_no_edge() {
    let (_m, registry) = module(RELATIONS, "typed-table");
    let docs = [
        doc("U-1", "unit", "", &[]),
        doc("P-1", "part", "", &[("owned_by", "ix://o/a/U-1")]),
    ];
    assert_eq!(found(&registry, "no-owner", &docs).len(), 1);
}
