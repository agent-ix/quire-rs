//! Hand-edited tables: a cell is never read as part of what it says, a styled
//! header is read, and a row cut off from its table is read or reported.

use ix_trace_rs::trace;
use quire_rs::Registry;
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, record, validate, write};

const TRACE: &str = "  row_order:\n  \
    - {name: order, from: plan, section: Sequence, order_column: Order, item_column: Part, \
    after: {edges: [needs], direction: outgoing, to: [part]}, check: bad-row}\n  \
    link_agreement:\n  \
    - {name: same, from: trial, subject: {edges: [tries], direction: outgoing, to: [part]}, \
    link: {edges: [follows], direction: outgoing, to: [plan]}, \
    lists: {section: Sequence, item_column: Part}, check: other-part}\n  \
    acyclic_edges: [needs]\n";

/// Every record states its links as `## Relationships` rows.
fn module() -> (TempDir, Registry) {
    let dir = TempDir::new().expect("tempdir");
    let links = "needs: [part], tries: [part], follows: [plan]";
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: odd\nmanifest_version: 1.0.0\nversion: 0.1.0\ndescription: x\n\
             semantic:\n  contract_version: 1.0.0\n  package: acme/odd\n  \
             exports: [part, plan, trial]\n  targets: [json-schema, markdown]\n  \
             mappings: [relationships]\nedge_types:\n  \
             needs: {{description: x, category: structural}}\n  \
             tries: {{description: x, category: structural}}\n  \
             follows: {{description: x, category: structural}}\nartifact_types:\n\
             - {{name: part, allowed_links: {{{links}}}}}\n\
             - {{name: plan, allowed_links: {{{links}}}}}\n\
             - {{name: trial, allowed_links: {{{links}}}}}\n\
             traceability:\n{TRACE}"
        ),
    );
    let registry = Registry::load_module(dir.path()).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (dir, registry)
}

fn doc(id: &'static str, kind: &str, body: &str) -> (&'static str, String) {
    let text = record(id, kind, "", &[]).replace("type:", &format!("object: {kind}\ntype:"));
    (id, text + body)
}

/// `B`, which needs `A`, listed by a plan with `sequence` and tried by a trial
/// that follows the plan.
fn findings(check: &str, a_rows: &str, b_rows: &str, sequence: &str) -> Vec<String> {
    let (_m, registry) = module();
    let docs = [
        doc("A", "part", a_rows),
        doc("B", "part", b_rows),
        doc("PL-1", "plan", sequence),
        doc(
            "T-1",
            "trial",
            &rows(&[("tries", "B"), ("follows", "PL-1")]),
        ),
    ];
    messages(&validate(&corpus(&docs), &registry), check)
}

fn rows(links: &[(&str, &str)]) -> String {
    let body: String = links
        .iter()
        .map(|(verb, target)| format!("| r | {verb} | {target} | 0..1 |\n"))
        .collect();
    format!(
        "\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n{body}"
    )
}

fn sequence(body: &str) -> String {
    format!("\n## Sequence\n\n| Order | Part |\n|---|---|\n{body}")
}

fn order(table: &str) -> Vec<String> {
    findings("bad-row", "", &rows(&[("needs", "A")]), table)
}

fn lists(table: &str) -> Vec<String> {
    findings("other-part", "", "", table)
}

fn has(found: &[String], part: &str) {
    assert!(found.iter().any(|m| m.contains(part)), "{part}: {found:?}");
}

#[trace("FR-108-AC-5", "FR-109-AC-5")]
#[test]
fn a_cell_that_is_not_one_reference_names_nothing() {
    for cell in [
        "B/A",
        "`B`/`A`",
        "B, A",
        "B<br>A",
        "B#A",
        "A.md",
        "./A.md",
        "https://wiki.example/A",
        "ix://acme/here/B ix://acme/here/A",
        "ix://acme/here/B,ix://acme/here/A",
        "[A](https://wiki.example/A)",
        "[A](https://wiki.example/A.md)",
        "[B](B.md) [A](A.md)",
        "[B](B.md),[A](A.md)",
        "[B](B.md \"t\") [A](A.md \"u\")",
        "[B](B.md) and A",
        "[B], [A](A.md)",
        "[B][A]",
        "~~A~~",
    ] {
        let table = sequence(&format!("| 1 | {cell} |\n"));
        has(&order(&table), "names no loaded document");
        has(&lists(&table), "not loaded");
    }
    // One reference in a mark or a link is still read.
    for cell in ["**[A](A.md)**", "[A](#x)", "`[A](./A.md 'title')`"] {
        assert_eq!(
            order(&sequence(&format!("| 1 | {cell} |\n"))),
            [""; 0],
            "{cell}"
        );
    }
}

#[trace("FR-108-AC-7", "FR-109-AC-5")]
#[test]
fn a_row_outside_its_table_is_reported() {
    for between in ["\n", "then\n", "\n### Later\n\n", "\n> note\n"] {
        for row in ["| 1 | B |", "1 | B |", "| 1 | B", "1 | B", "> | 1 | B |"] {
            let table = sequence(&format!("| 2 | A |\n{between}{row}\n"));
            has(&order(&table), "in no table");
            has(&lists(&table), "in no table");
        }
    }
    // A rule under a cut-off row does not make it a header.
    has(
        &order(&sequence("| 2 | A |\n\n| 1 | B |\n---\n")),
        "in no table",
    );
    // A table without its separator line, and a cell too many.
    let headless = sequence("| 1 | B |\n") + "\n| Order | Part |\n| 2 | A |\n";
    has(&order(&headless), "in no table");
    has(
        &order(&sequence("| 1 | B | A |\n")),
        "more cells than its header",
    );
    has(
        &lists(&sequence("| 1 | B | A |\n")),
        "more cells than its header",
    );
    let twice = "\n## Sequence\n\n| Part | Part |\n|---|---|\n| B | A |\n";
    has(&lists(twice), "more than one `Part` column");
    // Prose, comments, fences and empty trailing cells are not rows.
    let quiet =
        sequence("| 1 | B | |\n") + "\nChoose B.\n<!--\n| 9 | A |\n-->\n```\n| 9 | A |\n```\n";
    assert_eq!(lists(&quiet), [""; 0]);
}

#[trace("FR-108-AC-7", "FR-109-AC-5")]
#[test]
fn a_styled_header_is_read() {
    for header in [
        "| `Order` | `Part` |",
        "| **Order** | _Part_ |",
        "| [Order](#o) | **`Part`** |",
    ] {
        let table = format!("\n## Sequence\n\n{header}\n|---|---|\n| 1 | B |\n| 2 | A |\n");
        has(&order(&table), "places 'B' at 1, not after 'A' at 2");
        assert_eq!(lists(&table), [""; 0], "{header}");
    }
}

#[trace("FR-058-AC-53", "FR-058-AC-55")]
#[test]
fn a_relationship_table_edited_by_hand_still_states_its_edges() {
    let to = |target: &str| format!("| r | needs | {target} | 0..1 |\n");
    let head = "\n## Relationships\n\n| `Name` | `Verb` | **Target** | Multiplicity |\n|---|---|---|---|\n";
    let filler = "| s | tries | A | 0..1 |\n";
    for a in [
        format!("{head}{}", to("B")),
        rows(&[("**needs**", "**B**")]),
        format!("{head}{filler}\n{}", to("B")),
        format!("{head}{filler}and also\n{}", to("B")),
        format!("{head}{filler}\n### More\n\n{}", to("B")),
    ] {
        let found = findings("cyclic-needs", &a, &rows(&[("needs", "A")]), "");
        assert_eq!(found.len(), 1, "{a}: {found:?}");
    }
    let ordered = sequence("| 1 | B |\n| 2 | A |\n");
    let b = format!("{head}{filler}\n{}", to("`A`"));
    has(
        &findings("bad-row", "", &b, &ordered),
        "places 'B' at 1, not after 'A' at 2",
    );
    for target in [
        "https://wiki.example/A",
        "x/A",
        "ix://acme/here/B, ix://acme/here/A",
    ] {
        let found = findings("bad-row", "", &rows(&[("needs", target)]), &ordered);
        has(&found, &format!("'{target}', which is not loaded"));
        assert!(!found.iter().any(|m| m.contains("places")), "{found:?}");
    }
}
