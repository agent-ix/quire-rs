//! FR-108 row order.
//!
//! A `plan` lists `part` records in a `Sequence` table and a part `needs` other
//! parts; the engine knows none of these names.

use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::corpus::{validate_corpus, CorpusMember, Spec};
use quire_rs::{BundlePosture, Registry};
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, record, validate, write};

const RULE: &str = "  - name: sequence\n    from: [plan]\n    section: Sequence\n    \
    order_column: Order\n    item_column: Part\n    \
    after: {edges: [needs], direction: outgoing, to: [part]}\n    check: out-of-order\n";

fn module(entries: &str) -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: order\nversion: 0.1.0\ndescription: x\narchetypes:\n\
             - {{kind: plan, name: plan, defaults: {{id_pattern: 'PL-{{next:03d}}'}}}}\n- {{kind: part, name: part, defaults: {{id_pattern: 'PA-{{next:03d}}'}}}}\n\
             - {{kind: gauge, name: gauge, defaults: {{id_pattern: 'GA-{{next:03d}}'}}}}\nedge_types:\n  \
             needs: {{description: a part needs a part, category: traceability, inverse: needed_by}}\n\
             traceability:\n  row_order:\n{entries}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("the module loads");
    (dir, registry)
}

fn plan(body: &str) -> (&'static str, String) {
    ("PL-1", record("PL-1", "plan", "", &[]) + body)
}

fn table(rows: &[(&str, &str)]) -> String {
    let mut text = "\n## Sequence\n\n| Order | Part |\n|---|---|\n".to_string();
    for (order, part) in rows {
        text.push_str(&format!("| {order} | {part} |\n"));
    }
    text
}

fn part<'a>(id: &'a str, needs: &[&str]) -> (&'a str, String) {
    let rels: Vec<(&str, &str)> = needs.iter().map(|need| ("needs", *need)).collect();
    (id, record(id, "part", "", &rels))
}

/// Four parts: `D` needs `C` and `B`, each of which needs `A`.
fn diamond() -> Vec<(&'static str, String)> {
    vec![
        part("A", &[]),
        part("B", &["A"]),
        part("C", &["A"]),
        part("D", &["C", "B"]),
    ]
}

fn run(body: &str, mut docs: Vec<(&'static str, String)>) -> Vec<String> {
    let (_m, registry) = module(RULE);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    docs.push(plan(body));
    messages(&validate(&corpus(&docs), &registry), "out-of-order")
}

fn sole(found: &[String], parts: &[&str]) {
    assert_eq!(found.len(), 1, "{found:?}");
    for part in parts {
        assert!(found[0].contains(part), "{part}: {found:?}");
    }
}

#[trace("FR-108-AC-1")]
#[test]
fn an_order_that_follows_the_links_yields_nothing() {
    let rows = [("1", "A"), ("2", "B"), ("2", "C"), ("10", "D")];
    assert_eq!(run(&table(&rows), diamond()), Vec::<String>::new());
    let mut shuffled = rows;
    shuffled.reverse();
    assert_eq!(run(&table(&shuffled), diamond()), Vec::<String>::new());
    assert!(run(&table(&[("0", "A")]), diamond()).is_empty());
}

#[trace("FR-108-AC-2")]
#[test]
fn a_part_not_after_one_it_needs_is_reported_at_its_row() {
    for (own, needed) in [("1", "2"), ("2", "2")] {
        let docs = vec![part("A", &[]), part("B", &["A"])];
        let found = run(&table(&[(own, "B"), (needed, "A")]), docs.clone());
        sole(
            &found,
            &[
                &format!("'B' at {own}"),
                &format!("'A' at {needed}"),
                "'sequence'",
            ],
        );
        let (_m, registry) = module(RULE);
        let (id, text) = plan(&table(&[(own, "B"), (needed, "A")]));
        let row = text.lines().position(|line| line.ends_with("| B |"));
        let mut all = docs;
        all.push((id, text));
        let report = validate(&corpus(&all), &registry);
        let line = report
            .warnings
            .iter()
            .find(|f| f.reason == "out-of-order")
            .and_then(|f| f.line);
        assert_eq!(line, row.map(|index| index + 1));
    }
}

#[trace("FR-108-AC-3")]
#[test]
fn an_omitted_need_is_reported_once_each() {
    let found = run(&table(&[("1", "D")]), diamond());
    assert_eq!(found.len(), 3, "{found:?}");
    for omitted in ["omits 'A'", "omits 'B'", "omits 'C'"] {
        assert!(found.iter().any(|m| m.contains(omitted)), "{found:?}");
    }
    sole(
        &run(&table(&[("1", "A"), ("2", "B"), ("3", "D")]), diamond()),
        &["omits 'C'", "'D'"],
    );
}

#[trace("FR-108-AC-4")]
#[test]
fn a_cycle_is_reported_whatever_the_numbers() {
    let two = || vec![part("A", &["B"]), part("B", &["A"])];
    for rows in [
        [("1", "A"), ("2", "B")],
        [("2", "A"), ("1", "B")],
        [("1", "A"), ("1", "B")],
        [("x", "A"), ("1", "B")],
    ] {
        let found = run(&table(&rows), two());
        assert!(
            found.iter().any(|m| m.contains("depend on each other")),
            "{rows:?}: {found:?}"
        );
    }
    sole(
        &run(&table(&[("1", "A")]), vec![part("A", &["A"])]),
        &["depend on each other"],
    );
    let three = vec![part("A", &["C"]), part("B", &["A"]), part("C", &["B"])];
    let found = run(&table(&[("1", "A"), ("2", "B"), ("3", "C")]), three);
    sole(&found, &["depend on each other"]);
    // A cycle through a part the table omits is reported as the omission.
    sole(
        &run(&table(&[("1", "A")]), two()),
        &["omits 'B', which 'A' depends on"],
    );
}

#[trace("FR-108-AC-5")]
#[test]
fn a_row_the_check_cannot_use_is_reported() {
    let docs = || {
        vec![
            part("A", &[]),
            ("G", record("G", "gauge", "", &[])),
            part("X", &["GONE"]),
        ]
    };
    let twice = run(&table(&[("1", "A"), ("2", "A")]), docs());
    sole(&twice, &["'A' more than once"]);
    let same = run(&table(&[("1", "A"), ("1", "A")]), docs());
    sole(&same, &["'A' more than once"]);
    for order in ["", "-1", "+1", "1.5", "1.", "first", "99999999999999999999"] {
        sole(
            &run(&table(&[(order, "A")]), docs()),
            &["not a whole number"],
        );
    }
    sole(&run(&table(&[("1", "")]), docs()), &["names no Part"]);
    for unknown in [
        "Nope",
        "A, X",
        "ix://acme/other/A9",
        "[A](./gone.md)",
        "[A](#a), [X](#x)",
        "[A](#a),[X](#x)",
    ] {
        sole(
            &run(&table(&[("1", unknown)]), docs()),
            &["names no loaded document"],
        );
    }
    sole(
        &run(&table(&[("1", "G")]), docs()),
        &["'G', which is not a part"],
    );
    sole(
        &run(&table(&[("1", "X")]), docs()),
        &["'X', which depends on 'GONE', which is not loaded"],
    );
}

#[trace("FR-010-AC-13")]
#[test]
fn a_quoted_table_with_the_same_columns_is_reported() {
    let docs = || vec![part("A", &[]), part("B", &[])];
    let listed = table(&[("1", "A"), ("2", "B")]);
    assert_eq!(run(&listed, docs()), Vec::<String>::new());
    for header in [
        "| Order | Part |",
        "| order | part |",
        "| _Order_ | _Part_ |",
    ] {
        let found = run(
            &format!("{listed}\n> {header}\n> |---|---|\n> | 3 | B |\n"),
            docs(),
        );
        for line in [header, "| 3 | B |"] {
            let line = format!("so it is not read: '> {line}'");
            assert!(found.iter().any(|m| m.contains(&line)), "{line}: {found:?}");
        }
    }
    let other = format!("{listed}\n> | Kind | Count |\n> |---|---|\n> | all | 3 |\n");
    assert_eq!(run(&other, docs()), Vec::<String>::new());
}

#[trace("FR-108-AC-6")]
#[test]
fn an_item_is_read_in_each_written_form() {
    for form in [
        "B",
        "`B`",
        "**B**",
        "ix://acme/here/B",
        "[the second](ix://acme/here/B)",
        "[the second](./B.md)",
        "[the second](B.md#top)",
        "[A](B.md)",
        "[B](#b)",
    ] {
        let docs = vec![part("A", &[]), part("B", &["A"])];
        let found = run(&table(&[("1", form), ("2", "A")]), docs);
        sole(&found, &["places 'B' at 1, not after 'A' at 2"]);
    }
}

#[trace("FR-108-AC-7")]
#[test]
fn a_section_without_a_readable_table_is_reported() {
    let docs = || vec![part("A", &[]), part("B", &["A"])];
    assert!(run("", docs()).is_empty(), "no section states no order");
    sole(&run("\n## Sequence\n\nFirst A.\n", docs()), &["'Sequence'"]);
    sole(&run(&table(&[]), docs()), &["lists nothing"]);
    for lacking in [
        "\n## Sequence\n\n| Step | Part |\n|---|---|\n| 1 | A |\n",
        "\n## Sequence\n\n| Order | Thing |\n|---|---|\n| 1 | A |\n",
        "\n## Sequence\n\n| Order | Part | Part |\n|---|---|---|\n| 1 | A | B |\n",
        "\n## Sequence\n\n| Key | Meaning |\n|---|---|\n| 1 | A |\n",
    ] {
        sole(&run(lacking, docs()), &["`Order`", "`Part`"]);
    }
    // A legend beside the table is not an order, and two tables are one order.
    let legend = table(&[("1", "A")]) + "\n| Key | Meaning |\n|---|---|\n| x | y |\n";
    assert!(run(&legend, docs()).is_empty());
    let split = table(&[("5", "A")]) + "\n### Later\n\n| order | part |\n|---|---|\n| 4 | B |\n";
    sole(
        &run(&split, docs()),
        &["places 'B' at 4, not after 'A' at 5"],
    );
}

#[trace("FR-108-AC-8")]
#[test]
fn a_malformed_entry_drops_only_itself() {
    let good = RULE.replace("name: sequence", "name: good");
    for (from, to) in [
        ("from: [plan]", "from: []"),
        ("section: Sequence", "section: ''"),
        ("section: Sequence", "section: []"),
        ("order_column: Order", "order_column: ''"),
        ("item_column: Part", "item_column: ' '"),
        ("item_column: Part", "item_column: order"),
        ("edges: [needs]", "edges: []"),
        ("to: [part]", "to: []"),
        ("direction: outgoing, ", ""),
        ("direction: outgoing", "direction: up"),
        ("check: out-of-order", "check: ''"),
    ] {
        let bad = RULE
            .replacen(from, to, 1)
            .replace("name: sequence", "name: bad");
        let (_m, registry) = module(&format!("{good}{bad}"));
        assert_eq!(registry.failures().len(), 1, "{to}");
        let (kind, item, _) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("row_order", "bad"), "{to}");
        assert_eq!(registry.traceability().expect("model").row_order.len(), 1);
    }
    let (_m, registry) = module(&format!("{RULE}{RULE}"));
    crate::declaration_drop::sole_drop(&registry);

    let (_m, registry) = module(&RULE.replace("to: [part]", "to: [part, prat]"));
    let report = validate(&corpus(&[plan("")]), &registry);
    let dead = messages(&report, "undeclared-relation-vocabulary");
    sole(&dead, &["'sequence'", "'prat'"]);
}

#[trace("FR-108-AC-9")]
#[test]
fn an_inverse_edge_and_another_member_are_followed() {
    let inverse = vec![
        ("A", record("A", "part", "", &[("needed_by", "B")])),
        part("B", &[]),
    ];
    let found = run(&table(&[("1", "B"), ("2", "A")]), inverse);
    sole(&found, &["places 'B' at 1, not after 'A' at 2"]);

    let (_m, registry) = module(RULE);
    let one = corpus(&[
        plan(&table(&[("1", "B"), ("2", "ix://acme/two/A")])),
        part("B", &["ix://acme/two/A"]),
    ]);
    let two = corpus(&[part("A", &["Z"]), part("Z", &[])]);
    let dirs = [("acme/one", &one), ("acme/two", &two)];
    let members = dirs
        .iter()
        .map(|(identity, dir)| CorpusMember {
            identity: Some((*identity).to_string()),
            load: quire_rs::corpus::walk::load_repo(&dir.path().join("spec")),
        })
        .collect();
    let joined = Spec::from_members(members).expect("members");
    let docs: Vec<_> = dirs.iter().map(|(_, d)| d.path().join("spec")).collect();
    let roots: Vec<(&Path, &Path)> = docs
        .iter()
        .zip(&dirs)
        .map(|(docs, (_, dir))| (docs.as_path(), dir.path()))
        .collect();
    let report =
        validate_corpus(&joined, &registry, BundlePosture::Okf, &roots).expect("validates");
    let found = messages(&report, "out-of-order");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found
            .iter()
            .any(|m| m.contains("not after 'acme/two:A' at 2")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|m| m.contains("omits 'acme/two:Z'")),
        "{found:?}"
    );
}
