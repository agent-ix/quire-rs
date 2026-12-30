//! FR-110 row names.
//!
//! A `plan` lists stages, says which stage each follows and names the last one;
//! the engine knows none of these names.

use ix_trace_rs::trace;
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::Registry;
use tempfile::TempDir;

use crate::field_limits::{corpus, messages, record, validate, write};
use crate::link_agreement::validate_members;

const STAGES: &str = "  - name: stage-names\n    from: [plan]\n    \
    rows: {section: Stages, item_column: Stage}\n    \
    named_in:\n    \
    - {section: Stages, item_column: Follows}\n    \
    - {section: Last Stage}\n    check: unknown-stage\n";

fn module(name: &str, entries: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: {name}\nversion: 0.1.0\ndescription: x\narchetypes:\n\
             - {{kind: plan, name: plan, defaults: {{id_pattern: 'PL-{{next:03d}}'}}}}\n\
             traceability:\n  row_names:\n{entries}"
        ),
    );
    dir
}

fn load(entries: &str) -> (TempDir, Registry) {
    let dir = module("names", entries);
    let registry = Registry::load_module(dir.path()).expect("loads");
    (dir, registry)
}

fn plan(body: &str) -> String {
    record("PL-1", "plan", "", &[]) + body
}

fn table(rows: &str) -> String {
    format!("\n## Stages\n\n| Stage | Follows |\n|---|---|\n{rows}")
}

fn last(text: &str) -> String {
    format!("\n## Last Stage\n\n{text}\n")
}

/// The findings of `entries` over one plan with `body`, with their lines.
fn found(entries: &str, body: &str) -> Vec<(Option<usize>, String)> {
    let (_m, registry) = load(entries);
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    validate(&corpus(&[("PL-1", plan(body))]), &registry)
        .warnings
        .into_iter()
        .filter(|f| f.reason == "unknown-stage")
        .map(|f| (f.line, f.message))
        .collect()
}

/// The 1-based document line of `text` in a plan with `body`.
fn line_of(body: &str, text: &str) -> Option<usize> {
    Some(plan(body).lines().position(|line| line == text)? + 1)
}

#[trace("FR-110-AC-1")]
#[test]
fn a_name_of_a_row_is_known_wherever_the_row_is() {
    let rows = "| cut | sand |\n| `sand` | |\n| **paint** | `cut` |\n| pack | [paint](#paint) |\n";
    for text in ["pack", "`pack`", "`sand`", "[pack](#pack)"] {
        assert_eq!(found(STAGES, &(table(rows) + &last(text))), [], "{text}");
        assert_eq!(found(STAGES, &(last(text) + &table(rows))), [], "{text}");
    }
}

#[trace("FR-110-AC-2")]
#[test]
fn an_unknown_name_is_reported_at_its_line() {
    let rows = "| cut | |\n| sand | `cutt` |\n| paint | Cut |\n| pack | cut, sand |\n";
    let body = table(rows) + &last("`ship`");
    let found = found(STAGES, &body);
    let expected = [
        ("| sand | `cutt` |", "names 'cutt' as Follows"),
        ("| paint | Cut |", "names 'Cut' as Follows"),
        ("| pack | cut, sand |", "names 'cut, sand' as Follows"),
        ("`ship`", "names 'ship' as Last Stage"),
    ];
    assert_eq!(found.len(), expected.len(), "{found:?}");
    for ((line, message), (text, part)) in found.iter().zip(expected) {
        assert_eq!(*line, line_of(&body, text), "{message}");
        assert_eq!(
            *message,
            format!(
                "'PL-1' {part}, which is no Stage of a 'Stages' table — declared by 'stage-names'"
            )
        );
    }
}

#[trace("FR-110-AC-3")]
#[test]
fn a_place_that_names_nothing_yields_nothing() {
    let rows = "| cut | |\n| sand | `` |\n| paint | ** ** |\n";
    for body in [
        String::new(),
        table(rows),
        table(rows).replace("Follows", "Note"),
        "\n## Stages\n\n| Stage |\n|---|\n| cut |\n".to_string(),
        table(rows) + &last(""),
        table(rows) + &last("``"),
        table(rows) + &last("<!-- none\nyet -->"),
        table(rows) + &last("<!-- the last --> `cut` <!-- of all -->"),
    ] {
        assert_eq!(found(STAGES, &body), [], "{body}");
    }
}

#[trace("FR-110-AC-4")]
#[test]
fn without_a_row_every_name_is_unknown() {
    let unnamed = table("| cut | sand |\n| sand | |\n").replace("| Stage |", "| Step |");
    for (body, names) in [(last("cut"), 1), (unnamed.clone() + &last("cut"), 2)] {
        let found = found(STAGES, &body);
        assert_eq!(found.len(), names, "{body}: {found:?}");
    }
    let either = STAGES.replace("section: Stages", "section: [Stages, Steps]");
    let two = table("| cut | sand |\n") + &table("| sand | cut |\n").replace("Stages", "Steps");
    assert_eq!(found(&either, &(two.clone() + &last("sand"))), []);
    let one = found(STAGES, &(two + &last("sand")));
    assert_eq!(one.len(), 2, "{one:?}");
}

#[trace("FR-110-AC-5")]
#[test]
fn a_part_that_is_not_read_is_reported() {
    let whole = table("| cut | |\n| sand | cut |\n");
    let twice = "\n## Stages\n\n| Stage | Follows | follows |\n|---|---|---|\n| cut | x | y |\n";
    for (body, line, part) in [
        (
            whole.clone() + &last("cut\nsand"),
            "cut",
            "a section 'Last Stage' with more than one line of text",
        ),
        (
            whole.clone() + "\n| paint | sand |\n",
            "| paint | sand |",
            "looks like a table row but is in no table",
        ),
        (
            whole + "| paint | sand | cut |\n",
            "| paint | sand | cut |",
            "more cells than its header",
        ),
        (
            twice.to_string(),
            "| Stage | Follows | follows |",
            "more than one `Follows` column",
        ),
    ] {
        let found = found(STAGES, &body);
        assert_eq!(found.len(), 1, "{body}: {found:?}");
        assert!(found[0].1.contains(part), "{part}: {found:?}");
        assert_eq!(found[0].0, line_of(&body, line), "{body}");
    }
}

#[trace("FR-110-AC-6")]
#[test]
fn a_malformed_entry_drops_only_itself() {
    let good = STAGES.replace("stage-names", "kept");
    for entry in [
        STAGES.replace("name: stage-names", "name: ' '"),
        STAGES.replace("from: [plan]", "from: []"),
        STAGES.replace(
            "section: Stages, item_column: Stage}",
            "item_column: Stage}",
        ),
        STAGES.replace("section: Stages, item_column: Stage}", "section: Stages}"),
        STAGES.replace("item_column: Stage}", "item_column: ' '}"),
        STAGES.replace("item_column: Follows", "item_column: ' '"),
        STAGES.replace("item_column: Follows", "item_column: ~"),
        STAGES.replace("section: Last Stage", "section: ''"),
        STAGES.replace("section: Last Stage", "section: []"),
        STAGES.replace("check: unknown-stage", "check: 'unknown stage'"),
        "  - {name: stage-names, from: plan, rows: {section: A, item_column: B}, named_in: [], \
         check: unknown-stage}\n"
            .to_string(),
        format!("{STAGES}{STAGES}"),
    ] {
        let (_m, registry) = load(&format!("{good}{entry}"));
        let (kind, item, _) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!(kind, "row_names", "{entry}");
        assert!(
            item == "stage-names" || entry.contains("name: ' '"),
            "{item}"
        );
        let kept = &registry.traceability().expect("model").row_names;
        assert_eq!(kept.len(), 1, "{entry}");
        assert_eq!(kept[0].name, "kept");
    }

    let two = |second: &str| {
        let (a, b) = (module("one", STAGES), TempDir::new().expect("tempdir"));
        let text = format!(
            "name: two\nversion: 0.1.0\ndescription: x\ntraceability:\n  row_names:\n{second}"
        );
        write(b.path(), "manifest.yaml", &text);
        Registry::load_module_set(&[a.path(), b.path()]).expect("modules load")
    };
    let same = two(STAGES);
    assert!(same.failures().is_empty(), "{:?}", same.failures());
    assert_eq!(same.traceability().expect("model").row_names.len(), 1);
    let differing = two(&STAGES.replace("unknown-stage", "no-stage"));
    assert_eq!(differing.failures().len(), 2, "{:?}", differing.failures());

    let (_m, registry) = load(&STAGES.replace("[plan]", "[plan, paln]"));
    let report = validate(&corpus(&[("PL-1", plan(""))]), &registry);
    let dead = messages(&report, "undeclared-relation-vocabulary");
    assert_eq!(dead.len(), 1, "{dead:?}");
    assert!(dead[0].contains("'stage-names'") && dead[0].contains("'paln'"));
}

#[trace("FR-110-AC-7")]
#[test]
fn each_member_is_checked_against_its_own_table_and_severity_is_tunable() {
    let (_m, registry) = load(STAGES);
    let one = corpus(&[("PL-1", plan(&(table("| cut | |\n") + &last("cut"))))]);
    let two = corpus(&[("PL-1", plan(&(table("| sand | |\n") + &last("cut"))))]);
    let members = [("acme/one", &one), ("acme/two", &two)];
    let found = messages(&validate_members(&members, &registry), "unknown-stage");
    assert_eq!(found.len(), 1, "{found:?}");

    let mut severity = GrammarSeverityMap::new();
    let key = "trace:unknown-stage".to_string();
    severity.insert(key, GrammarSeverityLevel::Error);
    let raised = validate_members(&members, &registry.with_grammar_severity(severity));
    let errors = raised.errors.iter().filter(|f| f.reason == "unknown-stage");
    assert_eq!(errors.count(), 1);
}
