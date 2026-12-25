//! FR-107 field limits.
//!
//! The archetypes, fields and verbs belong to no real module: a `probe` is
//! measured by an `allowance`, and the engine knows neither.

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::corpus::{validate_bundle_at, validate_corpus, CorpusMember, Spec};
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::{BundlePosture, BundleReport, Registry};
use tempfile::TempDir;

const AMOUNT: &str = "  - name: within-allowance\n    from: [probe]\n    \
    where: {field: outcome, values: [good]}\n    field: measured_minutes\n    \
    link: {edges: [measured_by], direction: outgoing, to: [allowance]}\n    \
    at_most: {amount: allowed_minutes}\n    check: over-allowance\n";
const VALIDITY: &str = "  - name: within-interval\n    from: probe\n    \
    field: validity.end\n    \
    link: {edges: [measured_by], direction: outgoing, to: [allowance]}\n    \
    at_most: {time: ended, plus: interval_days, unit: days}\n    check: valid-too-long\n";
const CLOCK: &str = "  - name: clock\n    from: [probe]\n    field: started\n    \
    at_most: {time: ended}\n    check: clock-order\n";

pub(crate) fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, body).expect("write");
}

fn module(name: &str, entries: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    write(
        dir.path(),
        "manifest.yaml",
        &format!(
            "name: {name}\nversion: 0.1.0\ndescription: x\narchetypes:\n\
             - {{kind: probe, name: probe, defaults: {{id_pattern: 'PR-{{next:03d}}'}}}}\n- {{kind: allowance, name: allowance, defaults: {{id_pattern: 'AL-{{next:03d}}'}}}}\n\
             - {{kind: gauge, name: gauge, defaults: {{id_pattern: 'GA-{{next:03d}}'}}}}\nedge_types:\n  \
             measured_by: {{description: a probe is measured by an allowance, category: traceability, inverse: measures}}\n\
             traceability:\n  field_limits:\n{entries}"
        ),
    );
    dir
}

fn load(entries: &str) -> (TempDir, Registry) {
    let dir = module("limits", entries);
    let registry = Registry::load_module(dir.path()).expect("loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    (dir, registry)
}

pub(crate) fn record(id: &str, ty: &str, extra: &str, rels: &[(&str, &str)]) -> String {
    let mut text = format!("---\nid: {id}\ntype: {ty}\ntitle: {id}\n{extra}");
    if !rels.is_empty() {
        text.push_str("relationships:\n");
        for (verb, target) in rels {
            text.push_str(&format!("  - target: \"{target}\"\n    type: \"{verb}\"\n"));
        }
    }
    text.push_str(&format!("---\n\n# {id}\n"));
    text
}

pub(crate) fn corpus(docs: &[(&str, String)]) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    for (id, body) in docs {
        write(dir.path(), &format!("spec/{id}.md"), body);
    }
    dir
}

pub(crate) fn validate(dir: &TempDir, registry: &Registry) -> BundleReport {
    validate_bundle_at(dir.path(), registry, BundlePosture::Okf)
}

/// The messages of the `reason` warnings, in report order.
pub(crate) fn messages(report: &BundleReport, reason: &str) -> Vec<String> {
    report
        .warnings
        .iter()
        .filter(|f| f.reason == reason)
        .map(|f| f.message.clone())
        .collect()
}

fn allowance<'a>(id: &'a str, fields: &str) -> (&'a str, String) {
    (id, record(id, "allowance", fields, &[]))
}

fn check(registry: &Registry, reason: &str, docs: &[(&str, String)]) -> Vec<String> {
    messages(&validate(&corpus(docs), registry), reason)
}

/// One probe with `fields`, measured by one allowance with `limits`.
fn pair(registry: &Registry, reason: &str, fields: &str, limits: &str) -> Vec<String> {
    let probe = record("P-1", "probe", fields, &[("measured_by", "A-1")]);
    check(
        registry,
        reason,
        &[("P-1", probe), allowance("A-1", limits)],
    )
}

#[trace("FR-107-AC-1")]
#[test]
fn a_measure_above_its_linked_limit_is_reported_and_one_at_it_is_not() {
    let (_m, registry) = load(AMOUNT);
    let run = |outcome: &str, measured: u64, allowed: u64| {
        pair(
            &registry,
            "over-allowance",
            &format!("outcome: {outcome}\nmeasured_minutes: {measured}\n"),
            &format!("allowed_minutes: {allowed}\n"),
        )
    };
    let over = run("good", 241, 240);
    assert_eq!(over.len(), 1, "{over:?}");
    for part in [
        "'P-1'",
        "measured_minutes 241",
        "allowed_minutes 240",
        "'A-1'",
        "'within-allowance'",
    ] {
        assert!(over[0].contains(part), "{part}: {over:?}");
    }
    assert!(run("good", 240, 240).is_empty(), "equal is within");
    assert!(run("good", 0, 0).is_empty(), "zero within a zero limit");
    assert_eq!(run("good", 1, 0).len(), 1);
    assert_eq!(run("\" Good \"", 241, 240).len(), 1, "a hand-edited value");
    assert!(run("bad", 241, 240).is_empty(), "not selected by `where`");
    assert_eq!(run("good", u64::MAX, u64::MAX - 1).len(), 1);
}

#[trace("FR-107-AC-2")]
#[test]
fn a_missing_or_unreadable_amount_is_reported_on_either_side() {
    let (_m, registry) = load(AMOUNT);
    for bad in [
        "",
        "K: ~\n",
        "K: \"\"\n",
        "K: -5\n",
        "K: 1.5\n",
        "K: \"10\"\n",
        "K: 4h\n",
        "K: [1]\n",
        "K: true\n",
        "K: 1e400\n",
    ] {
        let own = pair(
            &registry,
            "over-allowance",
            &format!("outcome: good\n{}", bad.replace('K', "measured_minutes")),
            "allowed_minutes: 240\n",
        );
        assert_eq!(own.len(), 1, "{bad}: {own:?}");
        assert!(
            own[0].contains("'P-1' states") && own[0].contains("`measured_minutes`"),
            "{bad}: {own:?}"
        );
        let theirs = pair(
            &registry,
            "over-allowance",
            "outcome: good\nmeasured_minutes: 1\n",
            &bad.replace('K', "allowed_minutes"),
        );
        assert_eq!(theirs.len(), 1, "{bad}: {theirs:?}");
        assert!(
            theirs[0].contains("'A-1' states") && theirs[0].contains("`allowed_minutes`"),
            "{bad}: {theirs:?}"
        );
    }
    let both = pair(&registry, "over-allowance", "outcome: good\n", "");
    assert_eq!(both.len(), 2, "each side is named: {both:?}");
}

#[trace("FR-107-AC-3")]
#[test]
fn a_document_that_reaches_no_limit_is_reported() {
    let (_m, registry) = load(AMOUNT);
    let fields = "outcome: good\nmeasured_minutes: 1\n";
    let run = |rels: &[(&str, &str)]| {
        check(
            &registry,
            "over-allowance",
            &[
                ("P-1", record("P-1", "probe", fields, rels)),
                ("G-1", record("G-1", "gauge", "allowed_minutes: 5\n", &[])),
                allowance("A-1", "allowed_minutes: 240\n"),
            ],
        )
    };
    let none = run(&[]);
    assert_eq!(none.len(), 1, "{none:?}");
    assert!(
        none[0].contains("no measured_by link to a allowance"),
        "{none:?}"
    );
    assert_eq!(run(&[("measured_by", "G-1")]).len(), 1, "another archetype");
    let dangling = run(&[("measured_by", "A-9")]);
    assert_eq!(dangling.len(), 1, "{dangling:?}");
    assert!(
        dangling[0].contains("'A-9', which is not loaded"),
        "{dangling:?}"
    );
    let beside = run(&[("measured_by", "A-1"), ("measured_by", "A-9")]);
    assert_eq!(beside.len(), 1, "a good link does not hide it: {beside:?}");
    assert!(run(&[("measured_by", "A-1")]).is_empty());
}

#[trace("FR-107-AC-4")]
#[test]
fn every_linked_limit_is_compared_and_a_repeated_link_counts_once() {
    let (_m, registry) = load(AMOUNT);
    let fields = "outcome: good\nmeasured_minutes: 100\n";
    let docs = |rels: &[(&str, &str)], back: &[(&str, &str)]| {
        check(
            &registry,
            "over-allowance",
            &[
                ("P-1", record("P-1", "probe", fields, rels)),
                (
                    "A-1",
                    record("A-1", "allowance", "allowed_minutes: 50\n", back),
                ),
                allowance("A-2", "allowed_minutes: 200\n"),
            ],
        )
    };
    let two = docs(&[("measured_by", "A-1"), ("measured_by", "A-2")], &[]);
    assert_eq!(two.len(), 1, "{two:?}");
    assert!(two[0].contains("'A-1'"), "{two:?}");
    let twice = [("measured_by", "A-1"), ("measured_by", "A-1")];
    assert_eq!(docs(&twice, &[("measures", "P-1")]).len(), 1);
    assert_eq!(
        docs(&[], &[("measures", "P-1")]).len(),
        1,
        "authored from the other end only"
    );
}

#[trace("FR-107-AC-5")]
#[test]
fn a_time_is_held_to_a_time_plus_an_amount() {
    let (_m, registry) = load(VALIDITY);
    let run = |ended: &str, days: u64, end: &str| {
        pair(
            &registry,
            "valid-too-long",
            &format!("ended: {ended}\nvalidity: {{start: 2026-01-01, end: {end}}}\n"),
            &format!("interval_days: {days}\n"),
        )
    };
    for (ended, days, last, over) in [
        (
            "2026-06-01T15:00:00Z",
            90,
            "2026-08-30T15:00:00Z",
            "2026-08-30T15:00:01Z",
        ),
        ("2026-06-01T15:00:00Z", 90, "2026-08-30", "2026-08-31"),
        // 2028 is a leap year.
        ("2028-02-28", 2, "2028-03-01", "2028-03-02"),
        ("2026-12-31", 1, "2027-01-01", "2027-01-02"),
        // The same instants written with other offsets.
        (
            "2026-06-01T23:30:00-05:00",
            1,
            "2026-06-03T06:30:00+02:00",
            "2026-06-03T06:30:01+02:00",
        ),
        ("2026-06-01", 0, "2026-06-01", "2026-06-02"),
    ] {
        assert!(
            run(ended, days, last).is_empty(),
            "{ended} + {days}: {last}"
        );
        let late = run(ended, days, over);
        assert_eq!(late.len(), 1, "{ended} + {days}: {over}");
        assert!(
            late[0].contains(&format!("validity.end {over}")),
            "{late:?}"
        );
    }
    let far = run("2026-06-01T15:00:00Z", 90, "2099-01-01");
    assert!(
        far[0].contains("later than 2026-08-30T15:00:00Z, which is ended 2026-06-01T15:00:00Z plus interval_days 90 days"),
        "{far:?}"
    );
}

#[trace("FR-107-AC-6")]
#[test]
fn an_unreadable_time_or_interval_is_reported() {
    let (_m, registry) = load(VALIDITY);
    let good_end = "validity: {start: 2026-01-01, end: 2026-06-02}\n";
    for (fields, days, named) in [
        (
            "ended: 2026-06-01T10:00:00\n".to_string() + good_end,
            "30",
            "`ended`",
        ),
        (
            "ended: \"2026-02-30\"\n".to_string() + good_end,
            "30",
            "`ended`",
        ),
        (good_end.to_string(), "30", "`ended`"),
        (
            "ended: 2026-06-01\nvalidity: 2026-06-02\n".to_string(),
            "30",
            "`validity.end`",
        ),
        (
            "ended: 2026-06-01\nvalidity: {start: 2026-06-01}\n".to_string(),
            "30",
            "`validity.end`",
        ),
        (
            "ended: 2026-06-01\nvalidity: {end: next year}\n".to_string(),
            "30",
            "`validity.end`",
        ),
        ("ended: 2026-06-01\n".to_string(), "30", "`validity.end`"),
        (
            "ended: 2026-06-01\n".to_string() + good_end,
            "18446744073709551615",
            "interval_days",
        ),
        (
            "ended: 2026-06-01\n".to_string() + good_end,
            "106751991167300",
            "interval_days",
        ),
    ] {
        let found = pair(
            &registry,
            "valid-too-long",
            &fields,
            &format!("interval_days: {days}\n"),
        );
        assert_eq!(found.len(), 1, "{fields}: {found:?}");
        assert!(found[0].contains(named), "{named}: {found:?}");
    }
}

#[trace("FR-107-AC-7")]
#[test]
fn a_limit_without_a_link_is_read_from_the_same_record() {
    let (_m, registry) = load(CLOCK);
    let run = |started: &str, ended: &str| {
        let fields = format!("started: {started}\nended: {ended}\n");
        check(
            &registry,
            "clock-order",
            &[("P-1", record("P-1", "probe", &fields, &[]))],
        )
    };
    let back = run("2026-06-01T12:00:01Z", "2026-06-01T12:00:00Z");
    assert_eq!(back.len(), 1, "{back:?}");
    assert!(back[0].contains("later than ended"), "{back:?}");
    assert!(run("2026-06-01T12:00:00Z", "2026-06-01T14:00:00+02:00").is_empty());
    assert_eq!(run("~", "~").len(), 2, "both unstated times are named");
}

#[trace("FR-107-AC-8")]
#[test]
fn a_malformed_entry_drops_only_itself() {
    let good = CLOCK.replace("name: clock", "name: good");
    for (base, from, to) in [
        (AMOUNT, "from: [probe]", "from: []"),
        (AMOUNT, "field: measured_minutes", "field: ' '"),
        (AMOUNT, "field: measured_minutes", "field: a.b.c"),
        (AMOUNT, "field: measured_minutes", "field: a."),
        (AMOUNT, "edges: [measured_by]", "edges: []"),
        (AMOUNT, "to: [allowance]", "to: []"),
        (AMOUNT, "direction: outgoing, ", ""),
        (AMOUNT, "direction: outgoing", "direction: sideways"),
        (AMOUNT, "values: [good]", "values: []"),
        (
            AMOUNT,
            "link: {edges: [measured_by], direction: outgoing, to: [allowance]}",
            "link: ~",
        ),
        (AMOUNT, "{amount: allowed_minutes}", "{}"),
        (AMOUNT, "{amount: allowed_minutes}", "{amount: a, time: b}"),
        (
            AMOUNT,
            "{amount: allowed_minutes}",
            "{amount: a, unit: days}",
        ),
        (AMOUNT, "{amount: allowed_minutes}", "{time: ended}"),
        (AMOUNT, "check: over-allowance", "check: 'a:b'"),
        (VALIDITY, ", unit: days", ""),
        (VALIDITY, "unit: days", "unit: weeks"),
        (VALIDITY, "time: ended, ", ""),
    ] {
        assert!(base.contains(from), "{from}");
        let bad = base
            .replacen(from, to, 1)
            .replace("name: within-allowance", "name: bad")
            .replace("name: within-interval", "name: bad");
        let dir = module("limits", &format!("{good}{bad}"));
        let registry = Registry::load_module(dir.path()).expect("the module loads");
        assert_eq!(registry.failures().len(), 1, "{to}");
        let (kind, item, _) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("field_limit", "bad"), "{to}");
        let kept = &registry.traceability().expect("model").field_limits;
        assert_eq!(kept.len(), 1, "{to}");
    }
    for bad in [
        CLOCK.replace("name: clock", "name: ''"),
        format!("{CLOCK}{CLOCK}"),
    ] {
        let dir = module("limits", &format!("{good}{bad}"));
        let registry = Registry::load_module(dir.path()).expect("the module loads");
        crate::declaration_drop::sole_drop(&registry);
        assert_eq!(
            registry.traceability().expect("model").field_limits.len(),
            1
        );
    }
}

#[trace("FR-107-AC-8")]
#[test]
fn two_modules_declaring_one_name_differently_drop_both() {
    let load_two = |second: &str| {
        let (a, b) = (module("one", CLOCK), TempDir::new().expect("tempdir"));
        write(
            b.path(),
            "manifest.yaml",
            &format!(
                "name: two\nversion: 0.1.0\ndescription: x\ntraceability:\n  field_limits:\n{second}"
            ),
        );
        Registry::load_module_set(&[a.path(), b.path()]).expect("modules load")
    };
    let same = load_two(CLOCK);
    assert!(same.failures().is_empty(), "{:?}", same.failures());
    assert_eq!(same.traceability().expect("model").field_limits.len(), 1);
    let differing = load_two(&CLOCK.replace("field: started", "field: begun"));
    assert_eq!(differing.failures().len(), 2, "{:?}", differing.failures());
    assert!(differing
        .traceability()
        .is_none_or(|model| model.field_limits.is_empty()));
}

#[trace("FR-107-AC-9")]
#[test]
fn an_entry_naming_nothing_is_reported() {
    let docs = [(
        "P-1",
        record(
            "P-1",
            "probe",
            "started: 2026-06-01\nended: 2026-06-01\n",
            &[],
        ),
    )];
    for (entry, named) in [
        (CLOCK.replace("[probe]", "[probe, prob]"), "'prob'"),
        (CLOCK.replace("time: ended", "time: endde"), "'endde'"),
        (
            CLOCK.replace("field: started", "field: startde"),
            "'startde'",
        ),
    ] {
        let (_m, registry) = load(&entry);
        let dead = check(&registry, "undeclared-relation-vocabulary", &docs);
        assert_eq!(dead.len(), 1, "{dead:?}");
        assert!(
            dead[0].contains("'clock'") && dead[0].contains(named),
            "{dead:?}"
        );
    }
    let (_m, registry) = load(CLOCK);
    assert!(check(&registry, "undeclared-relation-vocabulary", &docs).is_empty());
}

#[trace("FR-107-AC-10")]
#[test]
fn severity_is_tunable_and_a_limit_in_another_member_is_compared() {
    let (_m, registry) = load(AMOUNT);
    let probe = record(
        "P-1",
        "probe",
        "outcome: good\nmeasured_minutes: 300\n",
        &[("measured_by", "ix://acme/two/A-1")],
    );
    let one = corpus(&[("P-1", probe)]);
    let two = corpus(&[allowance("A-1", "allowed_minutes: 240\n")]);
    let run = |dirs: &[(&str, &TempDir)], registry: &Registry| {
        let members = dirs
            .iter()
            .map(|(identity, dir)| CorpusMember {
                identity: Some((*identity).to_string()),
                load: quire_rs::corpus::walk::load_repo(&dir.path().join("spec")),
            })
            .collect();
        let corpus = Spec::from_members(members).expect("members");
        let roots: Vec<_> = dirs
            .iter()
            .map(|(_, dir)| (dir.path().join("spec"), dir.path().to_path_buf()))
            .collect();
        let refs: Vec<(&Path, &Path)> = roots
            .iter()
            .map(|(docs, root)| (docs.as_path(), root.as_path()))
            .collect();
        validate_corpus(&corpus, registry, BundlePosture::Okf, &refs).expect("validates")
    };
    let both = [("acme/one", &one), ("acme/two", &two)];
    let over = messages(&run(&both, &registry), "over-allowance");
    assert_eq!(over.len(), 1, "{over:?}");
    assert!(over[0].contains("above allowed_minutes 240"), "{over:?}");
    let alone = messages(&run(&both[..1], &registry), "over-allowance");
    assert_eq!(alone.len(), 1, "{alone:?}");
    assert!(alone[0].contains("not loaded"), "{alone:?}");

    let mut severity = GrammarSeverityMap::new();
    severity.insert(
        "trace:over-allowance".to_string(),
        GrammarSeverityLevel::Error,
    );
    let raised = run(&both, &registry.with_grammar_severity(severity));
    assert!(raised.errors.iter().any(|f| f.reason == "over-allowance"));
    assert!(messages(&raised, "over-allowance").is_empty());
}
