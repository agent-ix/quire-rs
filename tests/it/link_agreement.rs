//! FR-109 link agreement.
//!
//! A `trial` tries a `device` and links to an `allowance` for one and to a
//! `procedure` that lists some; the engine knows none of these names.

use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::corpus::{validate_corpus, CorpusMember, Spec};
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::{BundlePosture, BundleReport, Registry};
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, record, validate, write};

const REACHES: &str = "  - name: same-device\n    from: [trial]\n    \
    where: {field: outcome, values: [good]}\n    \
    subject: {edges: [tries], direction: outgoing, to: [device]}\n    \
    link: {edges: [measured_by], direction: outgoing, to: [allowance]}\n    \
    reaches: {edges: [allowance_for], direction: outgoing, to: [device]}\n    \
    check: other-device\n";
const LISTS: &str = "  - name: covers-device\n    from: trial\n    \
    subject: {edges: [tries], direction: outgoing, to: [device]}\n    \
    link: {edges: [follows], direction: outgoing, to: [procedure]}\n    \
    lists: {section: Sequence, item_column: Device}\n    check: other-device\n";

fn module(name: &str, entries: &str) -> TempDir {
    let kinds: String = ["trial", "device", "allowance", "procedure"]
        .iter()
        .map(|kind| {
            let prefix = kind[..2].to_uppercase();
            format!(
                "- {{kind: {kind}, name: {kind}, defaults: {{id_pattern: '{prefix}-{{next:03d}}'}}}}\n"
            )
        })
        .collect();
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: {name}\nversion: 0.1.0\ndescription: x\narchetypes:\n{kinds}edge_types:\n  \
             allowance_for: {{description: x, category: traceability, inverse: has_allowance}}\n\
             traceability:\n  link_agreement:\n{entries}"
        ),
    );
    dir
}

fn load(entries: &str) -> (TempDir, Registry) {
    let dir = module("agreement", entries);
    let registry = Registry::load_module(dir.path()).expect("loads");
    (dir, registry)
}

type Doc = (&'static str, String);

fn trial(rels: &[(&str, &str)]) -> Doc {
    ("T-1", record("T-1", "trial", "outcome: good\n", rels))
}

fn device(id: &'static str) -> Doc {
    (id, record(id, "device", "", &[]))
}

fn allowance(id: &'static str, devices: &[&str]) -> Doc {
    let rels: Vec<_> = devices.iter().map(|d| ("allowance_for", *d)).collect();
    (id, record(id, "allowance", "", &rels))
}

/// The findings over `docs` and two devices, `D-1` and `D-2`.
fn run(entries: &str, docs: &[Doc]) -> Vec<String> {
    let (_m, registry) = load(entries);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let mut docs = docs.to_vec();
    docs.extend([device("D-1"), device("D-2")]);
    messages(&validate(&corpus(&docs), &registry), "other-device")
}

fn sole(found: &[String], parts: &[&str]) {
    assert_eq!(found.len(), 1, "{found:?}");
    for part in parts {
        assert!(found[0].contains(part), "{part}: {found:?}");
    }
}

#[trace("FR-109-AC-1")]
#[test]
fn a_linked_record_about_another_subject_is_reported() {
    let linked = || trial(&[("tries", "D-1"), ("measured_by", "A-1")]);
    assert_eq!(
        run(REACHES, &[linked(), allowance("A-1", &["D-1"])]),
        [""; 0]
    );
    let other = allowance("A-1", &["D-2"]);
    sole(
        &run(REACHES, &[linked(), other.clone()]),
        &["'T-1'", "'A-1'", "'D-1'", "'D-2'", "'same-device'"],
    );
    let (id, text) = linked();
    let unselected = (id, text.replace("outcome: good", "outcome: bad"));
    assert_eq!(run(REACHES, &[unselected, other]), [""; 0]);
}

#[trace("FR-109-AC-2")]
#[test]
fn a_missing_ambiguous_or_dangling_link_of_the_record_is_reported() {
    let a = || allowance("A-1", &["D-1"]);
    let measured = ("measured_by", "A-1");
    for (rels, part) in [
        (vec![measured], "has no tries link to a device"),
        (
            vec![("tries", "D-1"), ("tries", "D-2"), measured],
            "more than one device ('D-1', 'D-2')",
        ),
        (
            vec![("tries", "D-9"), measured],
            "has a tries link to 'D-9', which is not loaded",
        ),
        (
            vec![("tries", "D-1")],
            "has no measured_by link to a allowance",
        ),
        (
            vec![("tries", "D-1"), ("measured_by", "D-2")],
            "has no measured_by link to a allowance",
        ),
        (
            vec![("tries", "D-1"), ("measured_by", "A-9")],
            "has a measured_by link to 'A-9', which is not loaded",
        ),
        (
            vec![("tries", "D-1"), measured, ("measured_by", "A-9")],
            "has a measured_by link to 'A-9', which is not loaded",
        ),
    ] {
        sole(&run(REACHES, &[trial(&rels), a()]), &[part]);
    }
    let twice = trial(&[("tries", "D-1"), ("tries", "ix://acme/one/D-1"), measured]);
    assert_eq!(run(REACHES, &[twice, a()]), [""; 0]);
}

#[trace("FR-109-AC-3")]
#[test]
fn a_linked_record_that_names_no_subject_is_reported() {
    let linked = || trial(&[("tries", "D-1"), ("measured_by", "A-1")]);
    let with = |devices: &[&str]| run(REACHES, &[linked(), allowance("A-1", devices)]);
    sole(&with(&[]), &["'A-1', which names no device"]);
    sole(&with(&["D-9"]), &["'A-1', which names 'D-9'", "not loaded"]);
    sole(
        &with(&["D-1", "D-9"]),
        &["'A-1', which names 'D-9'", "not loaded"],
    );
}

#[trace("FR-109-AC-4")]
#[test]
fn every_linked_record_is_compared() {
    let both = trial(&[
        ("tries", "D-1"),
        ("measured_by", "A-1"),
        ("measured_by", "A-2"),
    ]);
    let found = run(
        REACHES,
        &[
            both,
            allowance("A-1", &["D-1", "D-2"]),
            allowance("A-2", &["D-2"]),
        ],
    );
    sole(&found, &["'A-2', which is about 'D-2'"]);
}

#[trace("FR-109-AC-5")]
#[test]
fn a_listed_subject_is_read_from_the_linked_record_table() {
    let with = |body: &str| {
        let text = record("P-1", "procedure", "", &[]) + body;
        let linked = trial(&[("tries", "D-1"), ("follows", "P-1")]);
        run(LISTS, &[linked, ("P-1", text)])
    };
    let table = |cells: &[&str]| {
        let rows: String = cells.iter().map(|c| format!("| 1 | {c} |\n")).collect();
        format!("\n## Sequence\n\n| Order | Device |\n|---|---|\n{rows}")
    };
    for cell in [
        "D-1",
        "`D-1`",
        "ix://acme/one/D-1",
        "[the device](ix://acme/one/D-1)",
        "[the device](./D-1.md)",
    ] {
        assert_eq!(with(&table(&["D-2", cell])), [""; 0], "{cell}");
    }
    sole(&with(&table(&["D-2"])), &["'P-1', which is about 'D-2'"]);
    sole(
        &with(&table(&["D-1", "D-9"])),
        &["names 'D-9'", "not loaded"],
    );
    for body in [
        String::new(),
        table(&[]),
        table(&["T-1"]),
        "\n## Sequence\n\nFirst the device D-1.\n".to_string(),
        table(&["D-1"]).replace("Device", "Part"),
        table(&["D-1"]).replace("Sequence", "Notes"),
    ] {
        sole(&with(&body), &["'P-1', which names no device"]);
    }
}

#[trace("FR-109-AC-6")]
#[test]
fn a_malformed_entry_drops_only_itself() {
    let subject = "    subject: {edges: [tries], direction: outgoing, to: [device]}\n";
    let bad = [
        REACHES.replace("name: same-device", "name: ' '"),
        REACHES.replace("from: [trial]", "from: []"),
        REACHES.replace("[tries]", "[]"),
        REACHES.replace("direction: outgoing, to: [allowance]", "to: [allowance]"),
        REACHES.replace("to: [allowance]", "to: []"),
        REACHES.replacen("outgoing", "sideways", 1),
        REACHES.replace(subject, ""),
        format!("{REACHES}{REACHES}"),
        REACHES.replace(
            "[allowance_for], direction: outgoing, to: [device]",
            "[allowance_for], direction: outgoing, to: [trial]",
        ),
        REACHES.replace("values: [good]", "values: []"),
        REACHES.replace("check: other-device", "check: 'other device'"),
        format!("{REACHES}    lists: {{section: Sequence, item_column: Device}}\n"),
        LISTS.replace("    lists: {section: Sequence, item_column: Device}\n", ""),
        LISTS.replace("section: Sequence", "section: ''"),
        LISTS.replace("item_column: Device", "item_column: ' '"),
    ];
    let good = REACHES.replace("same-device", "kept");
    for entry in bad {
        let (_m, registry) = load(&format!("{good}{entry}"));
        assert_eq!(registry.failures().len(), 1, "{entry}");
        let (kind, item, _) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!(kind, "link_agreement", "{entry}");
        assert!(
            ["same-device", "covers-device"].contains(&item.as_str()) || entry.contains("' '"),
            "{item}: {entry}"
        );
        let kept = &registry.traceability().expect("model").link_agreement;
        assert_eq!(kept.len(), 1, "{entry}");
        assert_eq!(kept[0].name, "kept");
    }

    let two = |second: &str| {
        let (a, b) = (module("one", REACHES), module("two", second));
        // The second module declares the entry only.
        let text = std::fs::read_to_string(b.path().join("manifest.yaml")).expect("read");
        let head = text.find("archetypes:").expect("archetypes");
        let tail = text.find("traceability:").expect("traceability");
        let bare = format!("{}{}", &text[..head], &text[tail..]);
        write(b.path(), "manifest.yaml", &bare);
        Registry::load_module_set(&[a.path(), b.path()]).expect("modules load")
    };
    let same = two(REACHES);
    assert!(same.failures().is_empty(), "{:?}", same.failures());
    assert_eq!(same.traceability().expect("model").link_agreement.len(), 1);
    let differing = two(&REACHES.replace("other-device", "wrong-device"));
    assert_eq!(differing.failures().len(), 2, "{:?}", differing.failures());

    let (_m, registry) = load(&REACHES.replace("to: [allowance]", "to: [allowance, allowence]"));
    let report = validate(&corpus(&[device("D-1")]), &registry);
    let dead = messages(&report, "undeclared-relation-vocabulary");
    assert!(
        dead.iter()
            .any(|m| m.contains("'same-device'") && m.contains("'allowence'")),
        "{dead:?}"
    );
}

/// Validate members, each an identity and its directory, as one corpus.
pub(crate) fn validate_members(members: &[(&str, &TempDir)], registry: &Registry) -> BundleReport {
    let loaded = members
        .iter()
        .map(|(identity, dir)| CorpusMember {
            identity: Some((*identity).to_string()),
            load: quire_rs::corpus::walk::load_repo(&dir.path().join("spec")),
        })
        .collect();
    let spec = Spec::from_members(loaded).expect("members");
    let docs: Vec<_> = members.iter().map(|(_, d)| d.path().join("spec")).collect();
    let roots: Vec<(&Path, &Path)> = docs
        .iter()
        .zip(members)
        .map(|(docs, (_, dir))| (docs.as_path(), dir.path()))
        .collect();
    validate_corpus(&spec, registry, BundlePosture::Okf, &roots).expect("validates")
}

#[trace("FR-109-AC-7")]
#[test]
fn another_member_and_an_inverse_edge_are_read_and_severity_is_tunable() {
    let (_m, registry) = load(REACHES);
    let one = corpus(&[
        trial(&[
            ("tries", "ix://acme/two/D-1"),
            ("measured_by", "ix://acme/two/A-1"),
        ]),
        // The same id as the tried device, in another repository.
        device("D-1"),
    ]);
    let two = |device_rels: &[(&str, &str)], allowed: &[&str]| {
        corpus(&[
            ("D-1", record("D-1", "device", "", device_rels)),
            allowance("A-1", allowed),
        ])
    };
    let run = |second: &TempDir, registry: &Registry| {
        validate_members(&[("acme/one", &one), ("acme/two", second)], registry)
    };
    let found = |report: &BundleReport| messages(report, "other-device");
    assert_eq!(found(&run(&two(&[], &["D-1"]), &registry)), [""; 0]);
    let inverse = two(&[("has_allowance", "A-1")], &[]);
    assert_eq!(found(&run(&inverse, &registry)), [""; 0]);

    let wrong = two(&[], &["ix://acme/one/D-1"]);
    sole(
        &found(&run(&wrong, &registry)),
        &["is about 'acme/two:D-1'", "which is about 'D-1'"],
    );
    let mut severity = GrammarSeverityMap::new();
    severity.insert(
        "trace:other-device".to_string(),
        GrammarSeverityLevel::Error,
    );
    let raised = run(&wrong, &registry.with_grammar_severity(severity));
    assert!(raised.errors.iter().any(|f| f.reason == "other-device"));
}
