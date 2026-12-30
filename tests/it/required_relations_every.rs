//! FR-058-AC-63 to AC-68: `every` asks `to_where` and `to_require` of each
//! linked record of a `to` archetype, not only of one.

use ix_trace_rs::trace;
use quire_rs::assurance::RelationAvailability;
use quire_rs::corpus::{
    relation_report, CorpusMember, LinkedEntry, RelationReportMember, RowState, Spec,
};
use quire_rs::symbols::extract_tree;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::{build_assurance_export, AssuranceInput, Registry};
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, write};
use crate::link_agreement::validate_members;

const IN_USE: &str = "to_where: {field: lifecycle, values: [installed, on_loan]}";
const NAMES_ONE: &str = "when_any: [{verb: tries, direction: outgoing, other: [device]}]";
const CHECK: &str = "idle-device";
const MISMATCH: &str = "target-kind-mismatch";

/// The relation `in-use` over `tries`, from a trial to its devices.
fn outgoing(keys: &[&str]) -> String {
    relation("from: trial, to: [device], direction: outgoing", keys)
}

fn relation(ends: &str, keys: &[&str]) -> String {
    let keys: String = keys.iter().map(|key| format!(", {key}")).collect();
    format!("  - {{name: in-use, {ends}, edges: [tries, repeats], check: {CHECK}{keys}}}\n")
}

fn module(relations: &str) -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: trials\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/trials\n  \
             exports: [trial, device, site]\n  targets: [json-schema, markdown]\n  \
             mappings: [relationships]\nedge_types:\n  \
             tries: {{description: x, category: structural, inverse: tried_by}}\n  \
             repeats: {{description: x, category: structural}}\nartifact_types:\n\
             - {{name: trial, allowed_links: {{tries: [device, site], repeats: [device]}}}}\n\
             - {{name: device}}\n- {{name: site}}\n\
             traceability:\n  required_relations:\n{relations}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("loads");
    (dir, registry)
}

fn load(relations: &str) -> (TempDir, Registry) {
    let (dir, registry) = module(relations);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (dir, registry)
}

type Doc<'a> = (&'a str, String);

fn doc<'a>(id: &'a str, kind: &str, fields: &str, links: &[(&str, &str)]) -> Doc<'a> {
    let mut text = format!("---\nid: {id}\ntype: {kind}\nobject: {kind}\ntitle: {id}\n{fields}");
    if !links.is_empty() {
        text.push_str("relationships:\n");
        for (verb, target) in links {
            text.push_str(&format!("  - {{type: {verb}, target: \"{target}\"}}\n"));
        }
    }
    text.push_str(&format!("---\n\n# {id}\n"));
    (id, text)
}

/// A trial that tries each of `targets`.
fn trial(targets: &[&str]) -> Doc<'static> {
    let links: Vec<_> = targets.iter().map(|target| ("tries", *target)).collect();
    doc("T-1", "trial", "", &links)
}

/// Two devices in use, one planned, one that states nothing, and a site.
fn records() -> Vec<Doc<'static>> {
    vec![
        doc("D-1", "device", "lifecycle: installed\n", &[]),
        doc("D-2", "device", "lifecycle: ' On_Loan '\n", &[]),
        doc("D-3", "device", "lifecycle: Planned\n", &[]),
        doc("D-4", "device", "", &[]),
        doc("S-1", "site", "", &[]),
    ]
}

fn found(registry: &Registry, check: &str, docs: &[Doc]) -> Vec<String> {
    let dir = corpus(docs);
    messages(&validate_members(&[("o/a", &dir)], registry), check)
}

/// The findings about one trial of `targets` beside [`records`].
fn tried(registry: &Registry, targets: &[&str]) -> Vec<String> {
    found(registry, CHECK, &[vec![trial(targets)], records()].concat())
}

#[trace("FR-058-AC-63")]
#[test]
fn each_linked_record_that_fails_is_a_finding() {
    let (_m, every) = load(&outgoing(&[IN_USE, "every: true"]));
    assert_eq!(tried(&every, &["D-1", "D-2"]), [""; 0]);
    let good_and_bad = tried(&every, &["D-1", "D-3"]);
    assert_eq!(
        good_and_bad,
        [
            "'T-1' is linked by 'tries' to 'D-3', whose `lifecycle` is 'Planned', not \
             'installed'/'on_loan' (`to_where`) — 'in-use' asks it of every such record"
        ]
    );
    let both_bad = tried(&every, &["D-4", "D-3"]);
    assert_eq!(both_bad.len(), 2, "{both_bad:?}");
    assert!(both_bad[0].contains("'D-3'"), "{both_bad:?}");
    assert!(both_bad[1].contains("to 'D-4', whose `lifecycle` is absent"));

    // One passing device is enough without the key.
    for keys in [&[IN_USE][..], &[IN_USE, "every: false"]] {
        let (_m, any) = load(&outgoing(keys));
        assert_eq!(tried(&any, &["D-1", "D-3"]), [""; 0], "{keys:?}");
        let none = tried(&any, &["D-3", "D-4"]);
        assert_eq!(none.len(), 1, "{none:?}");
        assert!(none[0].contains("has no 'tries/repeats' edge"), "{none:?}");
    }
}

#[trace("FR-058-AC-64")]
#[test]
fn a_record_of_another_archetype_does_not_count() {
    let docs = |targets: &[&str]| [vec![trial(targets)], records()].concat();
    let (_m, every) = load(&outgoing(&[IN_USE, "every: true"]));
    let (_n, any) = load(&outgoing(&[IN_USE]));
    let mixed = docs(&["D-1", "S-1"]);
    assert_eq!(found(&every, CHECK, &mixed), [""; 0]);
    assert_eq!(found(&every, MISMATCH, &mixed), [""; 0]);
    assert_eq!(found(&any, MISMATCH, &mixed).len(), 1);

    let one_bad = found(&every, CHECK, &docs(&["D-1", "S-1", "D-3"]));
    assert_eq!(one_bad.len(), 1, "{one_bad:?}");
    assert!(one_bad[0].contains("'D-3'") && !one_bad[0].contains("S-1"));

    // With `to: []` each loaded record counts, the site too.
    let ends = "from: trial, direction: outgoing";
    let (_l, all) = load(&relation(ends, &[IN_USE, "every: true"]));
    let site = found(&all, CHECK, &mixed);
    assert_eq!(site.len(), 1, "{site:?}");
    assert!(site[0].contains("to 'S-1', whose `lifecycle` is absent"));
}

#[trace("FR-058-AC-65")]
#[test]
fn a_document_that_names_no_such_record_is_held_to_the_obligation_alone() {
    let (_m, every) = load(&outgoing(&[IN_USE, "every: true"]));
    let (_n, named) = load(&outgoing(&[IN_USE, "every: true", NAMES_ONE]));
    for targets in [&[][..], &["S-1"], &["D-9"]] {
        let missing = tried(&every, targets);
        assert_eq!(missing.len(), 1, "{targets:?}: {missing:?}");
        assert!(
            missing[0].starts_with("'T-1' has no 'tries/repeats' edge to any device"),
            "{missing:?}"
        );
        assert_eq!(tried(&named, targets), [""; 0], "{targets:?}");
    }
    assert_eq!(tried(&every, &["D-1", "D-9"]), [""; 0]);
    assert_eq!(tried(&named, &["D-1", "D-3"]).len(), 1);

    // The same of a relation open to every archetype.
    let ends = "from: trial, to: [], direction: outgoing";
    let (_o, open) = load(&relation(ends, &[IN_USE, "every: true"]));
    assert_eq!(tried(&open, &["D-1", "D-9"]), [""; 0]);
    assert_eq!(tried(&open, &["D-9"]).len(), 1);

    // A link the device alone states, under the inverse label.
    let mut docs = vec![trial(&[])];
    docs.push(doc("D-3", "device", "", &[("tried_by", "T-1")]));
    assert_eq!(found(&named, CHECK, &docs), [""; 0]);
    let label = "{verb: tried_by, direction: incoming, other: [device]}";
    let both = NAMES_ONE.replace("}]", &format!("}}, {label}]"));
    let (_b, both) = load(&outgoing(&[IN_USE, "every: true", &both]));
    assert_eq!(found(&both, CHECK, &docs).len(), 1);
}

#[trace("FR-058-AC-66")]
#[test]
fn every_reads_each_form_and_direction_of_a_link() {
    let (_m, every) = load(&outgoing(&[IN_USE, "every: true"]));
    let with = |trial: Doc<'static>| [vec![trial], records()].concat();

    // Two verbs, and a row beside the frontmatter link.
    let twice = doc("T-1", "trial", "", &[("tries", "D-3"), ("repeats", "D-3")]);
    let twice = found(&every, CHECK, &with(twice));
    assert_eq!(twice.len(), 1, "{twice:?}");
    assert!(
        twice[0].contains("by 'repeats/tries' to 'D-3'"),
        "{twice:?}"
    );
    let table = "\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n\
                 |---|---|---|---|\n| a | tries | D-1 | 0..1 |\n| b | tries | D-3 | 0..1 |\n";
    for targets in [&[][..], &["D-3"]] {
        let (id, text) = trial(targets);
        let rows = found(&every, CHECK, &with((id, text + table)));
        assert_eq!(rows, tried(&every, &["D-1", "D-3"]), "{targets:?}");
    }

    // The same rule read from the device, and through the inverse label.
    let trials = |fields: &str| {
        vec![
            doc("D-1", "device", "", &[]),
            doc(
                "T-1",
                "trial",
                "lifecycle: installed\n",
                &[("tries", "D-1")],
            ),
            doc("T-2", "trial", fields, &[("tries", "D-1")]),
        ]
    };
    for direction in ["incoming", "either"] {
        let ends = format!("from: device, to: [trial], direction: {direction}");
        let (_m, back) = load(&relation(&ends, &[IN_USE, "every: true"]));
        assert_eq!(
            found(&back, CHECK, &trials("lifecycle: on_loan\n")),
            [""; 0]
        );
        let one = found(&back, CHECK, &trials("lifecycle: planned\n"));
        assert_eq!(one.len(), 1, "{direction}: {one:?}");
        assert!(one[0].starts_with("'D-1' is linked by 'tries' to 'T-2'"));
    }
    let mut inverse = vec![trial(&["D-1"])];
    inverse.extend(records());
    inverse[3] = doc(
        "D-3",
        "device",
        "lifecycle: planned\n",
        &[("tried_by", "T-1")],
    );
    let inverse = found(&every, CHECK, &inverse);
    assert_eq!(inverse.len(), 1, "{inverse:?}");
    assert!(inverse[0].starts_with("'T-1' is linked by 'tries' to 'D-3'"));

    // A record of another member is named by its repository.
    let here = corpus(&[trial(&["ix://o/b/D-1", "ix://o/b/D-3"])]);
    let there = corpus(&records());
    let report = validate_members(&[("o/a", &here), ("o/b", &there)], &every);
    let across = messages(&report, CHECK);
    assert_eq!(across.len(), 1, "{across:?}");
    assert!(across[0].contains("to 'o/b:D-3', whose"), "{across:?}");

    // The selectors keep their text, and an exempt trial is not read.
    let selectors = "where: {field: kind, values: [load]}, unless: {field: state, values: [draft]}";
    let (_s, selected) = load(&outgoing(&[IN_USE, "every: true", selectors]));
    let of = |fields: &str| {
        let links = [("tries", "D-1"), ("tries", "D-3")];
        found(&selected, CHECK, &with(doc("T-1", "trial", fields, &links)))
    };
    let text = of("kind: load\nstate: final\n");
    assert_eq!(text.len(), 1, "{text:?}");
    assert!(text[0].ends_with(
        "every such record, selected because `kind` is 'load', not exempt: `state` is 'final', \
         not 'draft' (`unless`)"
    ));
    assert_eq!(of("kind: load\nstate: draft\n"), [""; 0]);
    assert_eq!(of("kind: heat\n"), [""; 0]);
}

#[trace("FR-058-AC-66")]
#[test]
fn every_holds_for_to_require_too() {
    let require = "to_require: [{field: lifecycle, none_of: [planned]}]";
    let (_m, every) = load(&outgoing(&[require, "every: true"]));
    // An absent field passes a `none_of` test.
    assert_eq!(tried(&every, &["D-1", "D-4"]), [""; 0]);
    let one = tried(&every, &["D-1", "D-3"]);
    assert_eq!(
        one,
        [
            "'T-1' is linked by 'tries' to 'D-3', whose `lifecycle` fails `to_require` (holds \
             'Planned') — 'in-use' asks it of every such record"
        ]
    );
    // A record that fails both tests is one finding.
    let (_n, both) = load(&outgoing(&[IN_USE, require, "every: true"]));
    let failing = tried(&both, &["D-1", "D-3", "D-4"]);
    assert_eq!(failing.len(), 2, "{failing:?}");
}

#[trace("FR-058-AC-67")]
#[test]
fn an_every_that_asks_nothing_drops_its_relation_alone() {
    let kept = "  - {name: kept, from: trial, to: [device], direction: outgoing, \
                edges: [tries], check: kept-check}\n";
    let bad = [
        outgoing(&[IN_USE, "every: ~"]),
        outgoing(&[IN_USE, "every: 'true'"]),
        outgoing(&[IN_USE, "every: 1"]),
        outgoing(&[IN_USE, "every: [true]"]),
        outgoing(&["every: true"]),
        outgoing(&["every: true", NAMES_ONE]),
    ];
    for yaml in bad {
        let (_m, registry) = module(&format!("{yaml}{kept}"));
        let (kind, item, reason) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("required_relation", "in-use"));
        assert!(reason.contains("`every`"), "{yaml}: {reason}");
        let relations = &registry.traceability().expect("model").required_relations;
        let names: Vec<_> = relations.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["kept"], "{yaml}");
    }
    load(&outgoing(&["every: false"]));
}

#[trace("FR-058-AC-68")]
#[test]
fn the_report_and_the_assurance_projection_agree_with_every() {
    let (_m, registry) = load(&outgoing(&[IN_USE, "every: true"]));
    let mixed = [("tries", "D-1"), ("tries", "D-3"), ("tries", "S-1")];
    let passing = doc("T-2", "trial", "", &[("tries", "D-1"), ("tries", "S-1")]);
    let mut docs = vec![doc("T-1", "trial", "", &mixed), passing];
    docs.extend(records());
    let dir = corpus(&docs);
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
    let rows: Vec<_> = report.relations[0]
        .rows
        .iter()
        .map(|row| {
            let linked: Vec<&str> = row
                .linked
                .iter()
                .map(|entry| match entry {
                    LinkedEntry::Resolved { document, .. } => document.id.as_str(),
                    LinkedEntry::Dangling { reference, .. } => reference.as_str(),
                })
                .collect();
            let rejected: Vec<&str> = row.to_rejected.iter().map(|r| r.id.as_str()).collect();
            assert!(row.kind_mismatch.is_empty(), "{:?}", row.kind_mismatch);
            (row.document.id.as_str(), row.state, linked, rejected)
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("T-1", RowState::Uncovered, vec!["D-1"], vec!["D-3"]),
            ("T-2", RowState::Covered, vec!["D-1"], vec![]),
        ]
    );

    let export = build_assurance_export(AssuranceInput {
        spec: &spec,
        registry: &registry,
        corpus_root: dir.path(),
        symbols: &extract_tree(dir.path()),
        symbol_graph: &SymbolGraph::default(),
    })
    .expect("export");
    let availability: Vec<_> = export
        .relation_observations
        .iter()
        .map(|o| (o.subject.as_deref(), o.availability))
        .collect();
    assert_eq!(
        availability,
        [
            (Some("T-1"), RelationAvailability::Missing),
            (Some("T-2"), RelationAvailability::Available)
        ]
    );
}
