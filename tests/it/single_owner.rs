//! FR-111 single owner.
//!
//! A `site` holds inventories, and each `inventory` lists kinds; the engine
//! knows none of these names.

use ix_trace_rs::trace;
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::Registry;
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, record, validate, write};
use crate::link_agreement::validate_members;

const KINDS: &str = "  - name: one-site\n    from: [site]\n    \
    link: {edges: [holds], direction: outgoing, to: [inventory]}\n    \
    lists: {section: Contents, item_column: Kind}\n    check: two-sites\n";

fn module(name: &str, entries: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: {name}\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/{name}\n  \
             exports: [site, inventory]\n  targets: [json-schema, markdown]\n  \
             mappings: [relationships]\nedge_types:\n  \
             holds: {{description: x, category: structural, inverse: held_by}}\nartifact_types:\n\
             - {{name: site, allowed_links: {{holds: [inventory]}}}}\n- {{name: inventory}}\n\
             traceability:\n  single_owner:\n{entries}"
        ),
    );
    dir
}

fn load(entries: &str) -> (TempDir, Registry) {
    let dir = module("owner", entries);
    let registry = Registry::load_module(dir.path()).expect("loads");
    (dir, registry)
}

type Doc = (&'static str, String);

fn site(id: &'static str, holds: &[&str]) -> Doc {
    let rels: Vec<_> = holds.iter().map(|held| ("holds", *held)).collect();
    (id, record(id, "site", "", &rels))
}

fn inventory(id: &'static str, kinds: &[&str]) -> Doc {
    let rows: String = kinds.iter().map(|k| format!("| x | {k} |\n")).collect();
    let table = format!("\n## Contents\n\n| Shelf | Kind |\n|---|---|\n{rows}");
    (id, record(id, "inventory", "", &[]) + &table)
}

fn run(docs: &[Doc]) -> Vec<String> {
    let (_m, registry) = load(KINDS);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    messages(&validate(&corpus(docs), &registry), "two-sites")
}

#[trace("FR-111-AC-1")]
#[test]
fn a_value_listed_under_two_owners_is_reported_once() {
    let docs = |second: &[&str]| {
        [
            site("S-1", &["I-1"]),
            site("S-2", &["I-2"]),
            inventory("I-1", &["pump", "valve"]),
            inventory("I-2", second),
        ]
    };
    assert_eq!(
        run(&docs(&["valve", "fan"])),
        [
            "Kind 'valve' is listed under more than one site: 'S-1' (in 'I-1'), 'S-2' (in 'I-2') \
             — declared by 'one-site'"
        ]
    );
    assert_eq!(run(&docs(&["fan"])), [""; 0]);
}

#[trace("FR-111-AC-2")]
#[test]
fn a_value_listed_again_under_one_owner_is_not_reported() {
    let mut docs = vec![
        site("S-1", &["I-1", "I-2"]),
        inventory("I-1", &["pump", "pump"]),
        inventory("I-2", &["pump"]),
    ];
    assert_eq!(run(&docs), [""; 0]);
    docs.extend([
        site("S-2", &["I-3"]),
        site("S-3", &["I-4"]),
        inventory("I-3", &["pump"]),
        inventory("I-4", &["pump"]),
    ]);
    let found = run(&docs);
    assert_eq!(found.len(), 1, "{found:?}");
    let owners = "'S-1' (in 'I-1', 'I-2'), 'S-2' (in 'I-3'), 'S-3' (in 'I-4')";
    assert!(found[0].contains(owners), "{found:?}");
}

#[trace("FR-111-AC-3")]
#[test]
fn a_shared_record_lists_its_values_under_each_owner() {
    let shared = inventory("I-1", &["pump", "valve"]);
    let found = run(&[site("S-1", &["I-1"]), site("S-2", &["I-1"]), shared.clone()]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found
        .iter()
        .all(|m| m.contains("'S-1' (in 'I-1'), 'S-2' (in 'I-1')")));
    let unheld = inventory("I-2", &["pump"]);
    assert_eq!(run(&[site("S-1", &["I-1"]), shared, unheld]), [""; 0]);
}

#[trace("FR-111-AC-4")]
#[test]
fn a_value_is_compared_as_text_and_an_empty_cell_lists_none() {
    let with = |second: Doc| {
        run(&[
            site("S-1", &["I-1"]),
            site("S-2", &["I-2"]),
            inventory("I-1", &["pump", "", "``"]),
            second,
        ])
    };
    let styled = with(inventory("I-2", &["`pump`"]));
    assert_eq!(styled.len(), 1, "{styled:?}");
    let (id, text) = inventory("I-2", &["pump"]);
    for second in [
        inventory("I-2", &["", "Pump", "``"]),
        (id, text.replace("Contents", "Notes")),
        (id, text.replace("Kind", "Sort")),
        (id, record(id, "inventory", "", &[])),
    ] {
        assert_eq!(with(second), [""; 0]);
    }
}

#[trace("FR-111-AC-5")]
#[test]
fn what_is_not_loaded_or_not_read_is_reported_at_the_owner() {
    let (id, text) = inventory("I-1", &["pump"]);
    let cut_off = (id, text.clone() + "\n| y | valve |\n");
    let twice = (id, text.replace("Shelf", "kind"));
    for (docs, part) in [
        (
            vec![site("S-1", &["I-1", "I-9"]), inventory("I-1", &["pump"])],
            "'S-1' has a holds link to 'I-9', which is not loaded",
        ),
        (
            vec![site("S-1", &["I-1"]), cut_off],
            "'S-1' links to 'I-1', which has a line that looks like a table row",
        ),
        (
            vec![site("S-1", &["I-1"]), twice],
            "'S-1' links to 'I-1', which has a table under 'Contents' with more than one `Kind`",
        ),
    ] {
        let found = run(&docs);
        assert_eq!(found.len(), 1, "{part}: {found:?}");
        assert!(found[0].contains(part), "{part}: {found:?}");
    }
}

#[trace("FR-111-AC-6")]
#[test]
fn a_malformed_entry_drops_only_itself() {
    let good = KINDS.replace("one-site", "kept");
    for entry in [
        KINDS.replace("name: one-site", "name: ' '"),
        KINDS.replace("from: [site]", "from: []"),
        KINDS.replace("edges: [holds]", "edges: []"),
        KINDS.replace("to: [inventory]", "to: []"),
        KINDS.replace("direction: outgoing, ", ""),
        KINDS.replace("outgoing", "sideways"),
        KINDS.replace("section: Contents, ", ""),
        KINDS.replace("section: Contents", "section: ' '"),
        KINDS.replace(", item_column: Kind", ""),
        KINDS.replace("item_column: Kind", "item_column: ' '"),
        KINDS.replace("check: two-sites", "check: 'two sites'"),
        format!("{KINDS}{KINDS}"),
    ] {
        let (_m, registry) = load(&format!("{good}{entry}"));
        let (kind, item, _) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!(kind, "single_owner", "{entry}");
        assert!(item == "one-site" || entry.contains("name: ' '"), "{item}");
        let kept = &registry.traceability().expect("model").single_owner;
        assert_eq!(kept.len(), 1, "{entry}");
        assert_eq!(kept[0].name, "kept");
    }

    let two = |second: &str| {
        let (a, b) = (module("one", KINDS), TempDir::new().expect("tempdir"));
        let text = format!(
            "name: two\nversion: 0.1.0\ndescription: x\ntraceability:\n  single_owner:\n{second}"
        );
        write(b.path(), "manifest.yaml", &text);
        Registry::load_module_set(&[a.path(), b.path()]).expect("modules load")
    };
    let same = two(KINDS);
    assert!(same.failures().is_empty(), "{:?}", same.failures());
    assert_eq!(same.traceability().expect("model").single_owner.len(), 1);
    let differing = two(&KINDS.replace("two-sites", "many-sites"));
    assert_eq!(differing.failures().len(), 2, "{:?}", differing.failures());

    let (_m, registry) = load(&KINDS.replace("to: [inventory]", "to: [inventory, invntory]"));
    let report = validate(&corpus(&[site("S-1", &[])]), &registry);
    let dead = messages(&report, "undeclared-relation-vocabulary");
    assert_eq!(dead.len(), 1, "{dead:?}");
    assert!(dead[0].contains("'one-site'") && dead[0].contains("'invntory'"));
}

#[trace("FR-111-AC-7")]
#[test]
fn owners_in_two_members_are_compared_and_every_edge_form_is_read() {
    let (_m, registry) = load(KINDS);
    let one = corpus(&[site("S-1", &["I-1"]), inventory("I-1", &["pump"])]);
    let two = corpus(&[site("S-1", &["I-1"]), inventory("I-1", &["pump"])]);
    for members in [
        [("acme/one", &one), ("acme/two", &two)],
        [("acme/two", &two), ("acme/one", &one)],
    ] {
        let found = messages(&validate_members(&members, &registry), "two-sites");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("'S-1' (in 'I-1'), 'acme/two:S-1' (in 'acme/two:I-1')"),
            "{found:?}"
        );
    }

    let (id, text) = inventory("I-2", &["pump"]);
    let held = "title: I-2\nrelationships:\n  - target: S-2\n    type: held_by\n";
    let inverse = (id, text.replace("title: I-2\n", held));
    let rows = "\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n\
                | r | holds | I-1 | 0..1 |\n";
    let (id, text) = site("S-1", &[]);
    let by_row = (
        id,
        text.replace("type: site", "type: site\nobject: site") + rows,
    );
    let mut docs = vec![
        by_row,
        inventory("I-1", &["pump"]),
        site("S-2", &[]),
        inverse,
    ];
    let found = run(&docs);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("'S-1' (in 'I-1'), 'S-2' (in 'I-2')"));
    docs.reverse();
    assert_eq!(run(&docs), found);

    let mut severity = GrammarSeverityMap::new();
    let key = "trace:two-sites".to_string();
    severity.insert(key, GrammarSeverityLevel::Error);
    let raised = validate(&corpus(&docs), &registry.with_grammar_severity(severity));
    assert!(raised.errors.iter().any(|f| f.reason == "two-sites"));
}

#[trace("FR-111-AC-8")]
#[test]
fn an_owner_is_excluded_by_the_root_of_its_own_member() {
    let exclude = format!("{KINDS}  exclude: ['spec/archive/**']\n");
    let (_m, registry) = load(&exclude);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let live = |id: &'static str| corpus(&[site(id, &["I-1"]), inventory("I-1", &["pump"])]);
    let archived = |path: &'static str, id: &'static str| {
        let (_, text) = site(id, &["I-1"]);
        corpus(&[(path, text), inventory("I-1", &["pump"])])
    };
    let run =
        |members: &[(&str, &TempDir)]| messages(&validate_members(members, &registry), "two-sites");
    let (one, two) = (live("S-1"), archived("archive/S-9", "S-9"));
    assert_eq!(run(&[("acme/one", &one), ("acme/two", &two)]), [""; 0]);
    assert_eq!(run(&[("acme/two", &two), ("acme/one", &one)]), [""; 0]);

    // The excluded site would be the first owner, and the one that reports.
    let (a, b, c) = (archived("archive/S-0", "S-0"), live("S-1"), live("S-1"));
    let found = run(&[("acme/a", &a), ("acme/b", &b), ("acme/c", &c)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("site: 'S-1' (in 'I-1'), 'acme/c:S-1' (in 'acme/c:I-1')"),
        "{found:?}"
    );
}

#[trace("FR-111-AC-9")]
#[test]
fn a_cell_of_several_links_is_one_value_and_a_comment_is_none() {
    let with = |first: &str, second: &str| {
        run(&[
            site("S-1", &["I-1"]),
            site("S-2", &["I-2"]),
            inventory("I-1", &[first]),
            inventory("I-2", &[second]),
        ])
    };
    for list in ["[a](#a), [b](#b)", "[a](#a) and [b](#b)", "[a](#a),[b](#b)"] {
        assert_eq!(with(list, "a"), [""; 0], "{list}");
        let found = with(list, list);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains(&format!("Kind '{list}'")), "{found:?}");
    }
    for one in ["[a](#a)", "a <!-- the large one -->", "<!-- large --> `a`"] {
        let found = with(one, "a");
        assert_eq!(found.len(), 1, "{one}: {found:?}");
        assert!(found[0].contains("Kind 'a'"), "{one}: {found:?}");
    }
    assert_eq!(with("<!-- none -->", "<!-- none -->"), [""; 0]);
}

#[trace("FR-111-AC-10")]
#[test]
fn an_owner_without_an_id_is_named_by_its_key() {
    let uuid = "0b9c1f3e-5f0a-4c7e-9d55-1f6f0a7c2b11";
    let unnamed = |key: &str| {
        let (_, text) = site("S-0", &["I-1", "I-9"]);
        ("S-0", text.replace("id: S-0\n", key))
    };
    let docs = |key: &str| {
        [
            unnamed(key),
            site("S-1", &["I-2"]),
            inventory("I-1", &["pump"]),
            inventory("I-2", &["pump"]),
        ]
    };
    let found = run(&docs(&format!("uuid: {uuid}\n")));
    let part = |part: &str| found.iter().any(|m| m.contains(part));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(part(&format!("'{uuid}' (in 'I-1')")), "{found:?}");
    assert!(part(&format!("'{uuid}' has a holds link to 'I-9'")));
    let found = run(&docs(""));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().all(|m| m.contains("spec/S-0.md'")),
        "{found:?}"
    );
}
