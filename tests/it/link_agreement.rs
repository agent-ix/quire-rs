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

/// A `device` needs a `part`, and a spare `device` is for that part: the two
/// must be stored at different `site`s.
const APART: &str = "  - name: spare-elsewhere\n    from: [device]\n    \
    subject: {edges: [stored_at], direction: outgoing, to: [site]}\n    \
    link:\n    \
    - {edges: [needs], direction: outgoing, to: [part]}\n    \
    - {edges: [spare_for], direction: incoming, to: [device]}\n    \
    reaches: {edges: [stored_at], direction: outgoing, to: [site]}\n    \
    rule: different\n    check: spare-beside\n";

fn apart(entries: &str) -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    let kinds: String = ["device", "part", "site"]
        .iter()
        .map(|kind| {
            let prefix = kind[..2].to_uppercase();
            format!(
                "- {{kind: {kind}, name: {kind}, defaults: {{id_pattern: '{prefix}-{{next:03d}}'}}}}\n"
            )
        })
        .collect();
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: apart\nversion: 0.1.0\ndescription: x\narchetypes:\n{kinds}edge_types:\n  \
             spare_for: {{description: x, category: traceability, inverse: has_spare}}\n\
             traceability:\n  link_agreement:\n{entries}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("loads");
    (dir, registry)
}

/// The findings over `docs`, two parts and three sites.
fn run_apart(entries: &str, docs: &[(&'static str, &[(&str, &str)])]) -> Vec<String> {
    let (_m, registry) = apart(entries);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let mut all: Vec<Doc> = docs
        .iter()
        .map(|(id, rels)| (*id, record(id, "device", "", rels)))
        .collect();
    all.extend(["K-1", "K-2"].map(|id| (id, record(id, "part", "", &[]))));
    all.extend(["S-1", "S-2", "S-3"].map(|id| (id, record(id, "site", "", &[]))));
    messages(&validate(&corpus(&all), &registry), "spare-beside")
}

#[trace("FR-109-AC-8")]
#[test]
fn a_record_reached_in_two_steps_must_not_name_the_same_subject() {
    let device: &[(&str, &str)] = &[("needs", "K-1"), ("stored_at", "S-1")];
    let beside = run_apart(
        APART,
        &[
            ("D-1", device),
            ("D-2", &[("spare_for", "K-1"), ("stored_at", "S-1")]),
        ],
    );
    assert_eq!(
        beside,
        [
            "'D-1' names 'S-1', and so does 'D-2', which it links to through 'K-1' \
             — declared by 'spare-elsewhere'"
        ]
    );
    let elsewhere: &[(&str, &str)] = &[("spare_for", "K-1"), ("stored_at", "S-2")];
    assert_eq!(
        run_apart(APART, &[("D-1", device), ("D-2", elsewhere)]),
        [""; 0]
    );
    // The declared inverse label states the second step from the other end.
    let (_m, registry) = apart(APART);
    let docs = [
        ("D-1", record("D-1", "device", "", device)),
        ("D-2", record("D-2", "device", "", &[("stored_at", "S-1")])),
        ("K-1", record("K-1", "part", "", &[("has_spare", "D-2")])),
        ("S-1", record("S-1", "site", "", &[])),
    ];
    sole(
        &messages(&validate(&corpus(&docs), &registry), "spare-beside"),
        &["'D-1'", "'D-2'"],
    );

    let several = run_apart(
        APART,
        &[
            (
                "D-1",
                &[
                    ("needs", "K-1"),
                    ("needs", "K-2"),
                    ("stored_at", "S-1"),
                    ("stored_at", "S-2"),
                ],
            ),
            // Reached through both parts.
            (
                "D-2",
                &[
                    ("spare_for", "K-1"),
                    ("spare_for", "K-2"),
                    ("stored_at", "S-2"),
                    ("stored_at", "S-3"),
                ],
            ),
            ("D-3", &[("spare_for", "K-2"), ("stored_at", "S-3")]),
            ("D-4", &[("spare_for", "K-2"), ("stored_at", "S-1")]),
        ],
    );
    assert_eq!(several.len(), 2, "{several:?}");
    assert!(several[0]
        .contains("names 'S-2', and so does 'D-2', which it links to through 'K-1', 'K-2'"));
    assert!(several[1].contains("names 'S-1', and so does 'D-4', which it links to through 'K-2'"));
}

#[trace("FR-109-AC-9")]
#[test]
fn what_is_not_stated_is_not_shared_and_what_is_not_loaded_is_reported() {
    let device: &[(&str, &str)] = &[("needs", "K-1"), ("stored_at", "S-1")];
    let spare: &[(&str, &str)] = &[("spare_for", "K-1"), ("stored_at", "S-1")];
    for (own, other) in [
        (&device[1..], spare),
        (device, &spare[1..]),
        (&device[..1], spare),
        (device, &spare[..1]),
    ] {
        assert_eq!(
            run_apart(APART, &[("D-1", own), ("D-2", other)]),
            [""; 0],
            "{own:?} {other:?}"
        );
    }
    let itself: &[(&str, &str)] = &[("needs", "K-1"), ("spare_for", "K-1"), ("stored_at", "S-1")];
    assert_eq!(run_apart(APART, &[("D-1", itself)]), [""; 0]);

    let elsewhere: &[(&str, &str)] = &[("spare_for", "K-1"), ("stored_at", "S-2")];
    for (missing, part) in [
        (("stored_at", "S-9"), "'D-1' has a stored_at link to 'S-9'"),
        (("needs", "K-9"), "'D-1' has a needs link to 'K-9'"),
    ] {
        let own = [device, &[missing]].concat();
        let found = run_apart(APART, &[("D-1", &own), ("D-2", elsewhere)]);
        sole(&found, &[part, "not loaded"]);
    }
    let own = [elsewhere, &[("stored_at", "S-9")]].concat();
    let found = run_apart(APART, &[("D-1", device), ("D-2", &own)]);
    // The spare's own entry reports its dangling site too.
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("'D-1' links to 'D-2' through 'K-1', which names 'S-9'"));
    assert!(found[1].contains("'D-2' has a stored_at link to 'S-9'"));

    let (_m, registry) = apart(APART);
    let docs = [
        ("D-1", record("D-1", "device", "", device)),
        ("K-1", record("K-1", "part", "", &[("has_spare", "D-9")])),
        ("S-1", record("S-1", "site", "", &[])),
    ];
    sole(
        &messages(&validate(&corpus(&docs), &registry), "spare-beside"),
        &["'D-1' links to 'K-1', which has a spare_for link to 'D-9'"],
    );
}

#[trace("FR-109-AC-10")]
#[test]
fn two_steps_are_followed_under_the_default_rule_too() {
    let same = APART.replace("    rule: different\n", "");
    let device: &[(&str, &str)] = &[("needs", "K-1"), ("stored_at", "S-1")];
    let spare = |site| [("spare_for", "K-1"), ("needs", "K-2"), ("stored_at", site)];
    // `D-3` closes the chain, so only the pair under test can disagree.
    let third: &[(&str, &str)] = &[("spare_for", "K-2"), ("stored_at", "S-1")];
    let from_ends = |site| {
        let found = run_apart(
            &same,
            &[("D-1", device), ("D-2", &spare(site)), ("D-3", third)],
        );
        let of = |id: &str| -> Vec<String> {
            let start = format!("'{id}'");
            found
                .iter()
                .filter(|m| m.starts_with(&start))
                .cloned()
                .collect()
        };
        (of("D-1"), of("D-3"))
    };
    let (agrees, unlinked) = from_ends("S-1");
    assert_eq!(agrees, [""; 0]);
    sole(
        &unlinked,
        &["'D-3' has no needs, then spare_for link to a device"],
    );
    sole(
        &from_ends("S-2").0,
        &["is about 'S-1' but links to 'D-2' through 'K-1', which is about 'S-2'"],
    );
    let unspared = run_apart(&same, &[("D-1", device)]);
    sole(
        &unspared,
        &["'D-1' has no needs, then spare_for link to a device"],
    );

    let one = "{edges: [measured_by], direction: outgoing, to: [allowance]}";
    let listed = REACHES.replace(one, &format!("[{one}]"));
    assert_ne!(listed, REACHES);
    for allowed in [&["D-1"][..], &["D-2"], &[], &["D-9"]] {
        let docs = [
            trial(&[("tries", "D-1"), ("measured_by", "A-1")]),
            allowance("A-1", allowed),
        ];
        assert_eq!(run(&listed, &docs), run(REACHES, &docs));
    }
}

#[trace("FR-109-AC-11")]
#[test]
fn a_malformed_step_or_rule_drops_only_its_entry() {
    let steps_at = APART.find("    link:\n").expect("link");
    let steps_end = APART.find("    reaches:").expect("reaches");
    let with_link = |link: &str| {
        format!(
            "{}    link: {link}\n{}",
            &APART[..steps_at],
            &APART[steps_end..]
        )
    };
    let step = "{edges: [needs], direction: outgoing, to: [part]}";
    let good = APART.replace("spare-elsewhere", "kept");
    for entry in [
        with_link("[]"),
        with_link(&format!("[{step}, {step}, {step}]")),
        with_link("~"),
        with_link("needs"),
        APART.replace("edges: [spare_for]", "edges: []"),
        APART.replace("direction: incoming", "direction: inward"),
        APART.replace("rule: different", "rule: ~"),
        APART.replace("rule: different", "rule: other"),
    ] {
        let (_m, registry) = apart(&format!("{good}{entry}"));
        let (kind, item, _) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!(
            (kind, item.as_str()),
            ("link_agreement", "spare-elsewhere"),
            "{entry}"
        );
        let kept = &registry.traceability().expect("model").link_agreement;
        assert_eq!(kept.len(), 1, "{entry}");
    }

    let (_m, registry) = apart(&APART.replace("to: [part]", "to: [part, prat]"));
    let report = validate(&corpus(&[device("D-1")]), &registry);
    sole(
        &messages(&report, "undeclared-relation-vocabulary"),
        &["'spare-elsewhere'", "'prat'"],
    );

    // A key of a newer engine is named, not read as a malformed entry.
    let dir = TempDir::new().expect("tempdir");
    let entry = APART.replace("to: [part]}", "to: [part], unles: 1}");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: n\nversion: 0.1.0\ndescription: x\ntraceability:\n  link_agreement:\n{entry}"
        ),
    );
    let refused = match Registry::load_module(dir.path()) {
        Ok(registry) => format!("{:?}", registry.failures()),
        Err(error) => error.to_string(),
    };
    assert!(refused.contains("unknown field `unles`"), "{refused}");

    // The authored shape survives a round trip: one step stays a mapping, and
    // the default rule is not written.
    let (_m, registry) = apart(&format!(
        "{APART}{}",
        with_link(step)
            .replace("spare-elsewhere", "one")
            .replace("rule: different", "rule: same")
    ));
    let model = registry.traceability().expect("model");
    let json = serde_json::to_value(&model.link_agreement).expect("json");
    assert!(
        json[0]["link"].is_array() && json[0]["rule"] == "different",
        "{json}"
    );
    assert!(
        json[1]["link"].is_object() && json[1].get("rule").is_none(),
        "{json}"
    );
    let back: Vec<quire_rs::traceability::LinkAgreement> =
        serde_json::from_value(json).expect("reads back");
    assert_eq!(back, model.link_agreement);
}

#[trace("FR-109-AC-12")]
#[test]
fn documents_that_link_through_one_record_are_each_compared_with_all_it_leads_to() {
    let device: &[(&str, &str)] = &[("needs", "K-1"), ("stored_at", "S-1")];
    let (_m, registry) = apart(APART);
    let docs = [
        ("D-1", record("D-1", "device", "", device)),
        ("D-2", record("D-2", "device", "", device)),
        ("D-3", record("D-3", "device", "", &[("stored_at", "S-1")])),
        (
            "K-1",
            record(
                "K-1",
                "part",
                "",
                &[("has_spare", "D-3"), ("has_spare", "D-9")],
            ),
        ),
        ("S-1", record("S-1", "site", "", &[])),
    ];
    let found = messages(&validate(&corpus(&docs), &registry), "spare-beside");
    let by = "declared by 'spare-elsewhere'";
    let expected: Vec<String> = ["D-1", "D-2"]
        .iter()
        .flat_map(|id| {
            [
                format!(
                    "'{id}' names 'S-1', and so does 'D-3', which it links to through 'K-1' — {by}"
                ),
                format!(
                    "'{id}' links to 'K-1', which has a spare_for link to 'D-9', which is not \
                     loaded — {by}"
                ),
            ]
        })
        .collect();
    assert_eq!(found, expected);
}
