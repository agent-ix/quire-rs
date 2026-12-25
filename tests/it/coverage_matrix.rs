//! CR-187 `coverage_matrix` (FR-050-AC-47..51) and the range-in-trace-tag
//! finding (FR-050-AC-50, FR-051-AC-28).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::coverage::{
    compute, compute_with_declared_ids, CoverageMatrixStatus, CoverageReport, EvidenceCoverageMode,
};
use quire_rs::symbols::{extract_tree, trace as sym_trace};
use quire_rs::{Registry, Spec};

fn fixture_module(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("traceability")
        .join(name)
}

fn tmpdir(suffix: &str) -> PathBuf {
    // A per-call counter keeps two runs of one body (a test and the PLAT-1799
    // mutation oracle that re-invokes it) off the same directory.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut p = std::env::temp_dir();
    p.push(format!(
        "quire-rs-coverage-matrix-{}-{n}-{suffix}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("mkdir");
    p
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(path, body).expect("write");
}

fn report_over(scope: &Path, module: &str) -> CoverageReport {
    declared_over(scope, module).0
}

/// The report of [`report_over`] with the declared ids.
fn declared_over(scope: &Path, module: &str) -> (CoverageReport, BTreeSet<String>) {
    let registry = Registry::load_module(&fixture_module(module)).expect("load module");
    let spec = Spec::from_path(&scope.join("spec"));
    let extraction = extract_tree(&scope.join("src"));
    let model = registry.traceability().cloned().unwrap_or_default();
    let graph = sym_trace::bind(&extraction, &model);
    compute_with_declared_ids(&spec, &registry, &graph, scope).expect("model declared")
}

#[trace("FR-050-AC-47")]
// a fixture module declares an `obligations:` source over its FR
// documents, tagged tests and no `spec/tests.md` (or any other matrix file) at
// all: `coverage_matrix` lists one criterion per derived obligation, grouped
// by document; a minted `test-case` trace target has no corresponding
// obligation source declared here and so mints no criterion.
#[trace("FR-050-AC-47")]
// the identical fixture with a `spec/tests.md` added — and the module
// declaring no `obligations:` source that reads it — serializes a
// byte-identical `coverage_matrix`.
#[test]
fn tc1930_tc1931_coverage_matrix_population_is_the_obligation_set() {
    let root = tmpdir("1930");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | The system shall do it. | Test (TC-001) |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n    \
         #[trace(\"TC-001\", \"FR-001-AC-1\")]\n    #[test]\n    fn covers_0() {\n        let _ = 1;\n    }\n}\n",
    );
    let without_matrix = report_over(&root, "iso-obligations");
    assert_eq!(
        without_matrix.coverage_matrix.len(),
        1,
        "one requirement group for FR-001.md: {:?}",
        without_matrix.coverage_matrix
    );
    let requirement = &without_matrix.coverage_matrix[0];
    assert_eq!(requirement.document, "spec/FR-001.md");
    assert_eq!(requirement.criteria.len(), 1);
    assert_eq!(requirement.criteria[0].id, "FR-001-AC-1");
    assert_eq!(requirement.criteria[0].status, CoverageMatrixStatus::Tagged);

    // TC-1931: add a Test Matrix that mints a `test-case` trace target but no
    // obligation (this module declares no `obligations:` source reading it).
    // The obligations source only reads FR documents, so the matrix's
    // presence must not change `coverage_matrix` at all.
    write(
        &root,
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\ntitle: Test Matrix\n---\n\n\
         # Test Matrix\n\n## Test Cases\n\n\
         | ID | Traces To | Status |\n|----|-----------|--------|\n\
         | TC-001 | FR-001-AC-1 | \u{2705} |\n",
    );
    let with_matrix = report_over(&root, "iso-obligations");
    assert_eq!(
        serde_json::to_string(&with_matrix.coverage_matrix).unwrap(),
        serde_json::to_string(&without_matrix.coverage_matrix).unwrap(),
        "the matrix file mints a test-case trace target but no obligation, so \
         coverage_matrix must be byte-identical"
    );
    assert!(
        with_matrix.groups.iter().any(|g| g.target == "test-case"),
        "sanity: the matrix DID mint a test-case trace target"
    );

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-48")]
// a criterion bound by two TypeScript registrations on the same
// line carries two distinct binders, disambiguated by column; each binder
// carries path, line, column, qualified name, kind and ignored, ordered by
// (path, line, column) then qualified_name then kind; a criterion with no
// binder carries an empty binders list, never an absent key.
#[trace("FR-050-AC-48")]
// a criterion bound by two identically-titled `it(...)` registrations at
// different declaration sites in the same file — one inside `describe('A',
// ...)`, one inside `describe('B', ...)` — carries two distinct binders keyed
// on (path, line, column) rather than the identically-spelled qualified name.
#[test]
fn tc1932_tc1944_binders_are_keyed_on_path_line_column_not_qualified_name() {
    let root = tmpdir("1932");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | Every finding shall default to warning. | Test (TC-001) |\n\
         | FR-001-AC-2 | Every criterion shall bind. | Test (TC-002) |\n\
         | FR-001-AC-3 | An unbound criterion. | Test (TC-003) |\n",
    );
    write(
        &root,
        "src/service.test.ts",
        "it('a', () => { trace('TC-001', 'FR-001-AC-1'); }); it('b', () => { trace('TC-001', 'FR-001-AC-1'); });\n\
         describe('SuiteA', () => {\n  it('works', () => { trace('TC-002', 'FR-001-AC-2'); });\n});\n\
         describe('SuiteB', () => {\n  it('works', () => { trace('TC-002', 'FR-001-AC-2'); });\n});\n",
    );
    write(
        &root,
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n| ID | Traces To | Status |\n|---|---|---|\n| TC-001 | FR-001-AC-1 | 🚧 |\n| TC-002 | FR-001-AC-2 | 🚧 |\n",
    );
    let report = report_over(&root, "iso-obligations");

    let criterion = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no criterion {id}: {:?}", report.coverage_matrix))
    };

    // TC-1932: `a` and `b` share one line, disambiguated by column. Ordering
    // is asserted directly — (path, line, column, qualified_name, kind) —
    // not merely "both are present in some order".
    let ac1 = criterion("FR-001-AC-1");
    assert_eq!(
        ac1.binders.len(),
        2,
        "two distinct binders: {:?}",
        ac1.binders
    );
    assert_eq!(
        ac1.statement, "Every finding shall default to warning.",
        "CR-188: the criterion carries the obligation's own statement verbatim"
    );
    assert_eq!(ac1.binders[0].line, ac1.binders[1].line, "same line");
    assert!(
        ac1.binders[0].column < ac1.binders[1].column,
        "binders must be ordered by column ascending: {:?}",
        ac1.binders
    );
    assert_eq!(ac1.binders[0].qualified_name, "a");
    assert_eq!(ac1.binders[1].qualified_name, "b");

    // TC-1944: two `it('works', ...)` in different `describe` blocks.
    let ac2 = criterion("FR-001-AC-2");
    assert_eq!(
        ac2.binders.len(),
        2,
        "keying on qualified_name alone would have collapsed these into one: {:?}",
        ac2.binders
    );
    assert_eq!(
        ac2.statement, "Every criterion shall bind.",
        "CR-188: statement carried for this criterion too"
    );
    assert!(ac2.binders.iter().all(|b| b.qualified_name == "works"));
    assert!(
        ac2.binders[0].line < ac2.binders[1].line,
        "binders must be ordered by line ascending: {:?}",
        ac2.binders
    );

    // A criterion with no binder carries an empty list, never an absent key.
    let ac3 = criterion("FR-001-AC-3");
    assert!(ac3.binders.is_empty());
    let json = serde_json::to_value(ac3).expect("criterion serializes");
    assert!(
        json.get("binders").is_some(),
        "binders key must be present even when empty: {json}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-48")]
// A reserved TypeScript word is valid as an optional property name in a type
// literal. It must not make the whole source module disappear from the
// computed matrix (AGE-2236).
#[test]
fn optional_abstract_property_preserves_typescript_matrix_binding() {
    let root = tmpdir("age-2236-abstract");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | The TypeScript test shall remain visible. | Test (TC-001) |\n",
    );
    write(
        &root,
        "src/record.test.ts",
        "type TestRecord = { abstract?: boolean };\n\
         it('keeps the module binding', () => { trace('TC-001', 'FR-001-AC-1'); });\n",
    );

    write(
        &root,
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n| ID | Traces To | Status |\n|---|---|---|\n| TC-001 | FR-001-AC-1 | 🚧 |\n",
    );
    let report = report_over(&root, "iso-obligations");
    let criterion = report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .find(|criterion| criterion.id == "FR-001-AC-1")
        .expect("the criterion remains in the computed matrix");

    assert_eq!(criterion.status, CoverageMatrixStatus::Tagged);
    assert_eq!(
        criterion.binders.len(),
        1,
        "the TypeScript test remains bound"
    );
    assert_eq!(criterion.binders[0].path, "record.test.ts");
    assert_eq!(
        criterion.binders[0].qualified_name,
        "keeps the module binding"
    );
    assert_eq!(
        report
            .binding_census
            .iter()
            .find(|census| census.language == "typescript")
            .map(|census| census.bound),
        Some(1)
    );

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-051-AC-103")]
// The body of an interface is an object type, also inside a function.
#[test]
fn an_optional_abstract_property_of_an_interface_keeps_the_file() {
    for source in [
        "interface A { abstract?: boolean }\nfunction after() {}\n",
        "function f() { interface A { abstract?: boolean } }\nfunction after() {}\n",
        "interface A { abstract?: boolean }\ninterface B { abstract?: boolean }\nfunction after() {}\n",
        "type A = { abstract?: boolean; b: { abstract?: string } };\nfunction after() {}\n",
    ] {
        let language = quire_rs::traceability::SourceLanguage::Typescript;
        let extraction = quire_rs::symbols::extract_file("src/a.ts", language, source);
        let mut symbols = extraction.symbols.iter();
        assert!(
            symbols.any(|s| s.qualified_name.ends_with("after")),
            "{source}"
        );
    }
}

#[trace("FR-051-AC-103")]
// The recovery of `abstract?:` hides no other error of an enum or an interface.
#[test]
fn a_second_error_beside_an_abstract_property_is_unread() {
    for source in [
        "function f() { interface A { abstract?: boolean } enum E { A, , B } }\n",
        "function f() { interface A { abstract?: boolean } interface B { ??? } }\n",
        "interface A { abstract?: boolean }\ninterface B { abstract?: : boolean }\n",
    ] {
        let language = quire_rs::traceability::SourceLanguage::Typescript;
        let extraction = quire_rs::symbols::extract_file("src/a.ts", language, source);
        assert_eq!(extraction.symbols.len(), 0, "{source}");
        assert_eq!(extraction.diagnostics.len(), 1, "{source}");
    }
}

#[trace("FR-050-AC-48")]
// A malformed optional property must keep the parser diagnostic even when
// the first diagnostic points at the otherwise recoverable `abstract?` token.
#[test]
fn malformed_optional_abstract_property_remains_unbound() {
    let root = tmpdir("age-2236-malformed-abstract");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | The malformed TypeScript test shall be rejected. | Test (TC-002) |\n",
    );
    write(
        &root,
        "src/malformed.test.ts",
        "type TestRecord = { abstract?: : boolean };\n\
         type BrokenRecord = { ??? };\n\
         it('must remain unbound', () => { trace('FR-001-AC-1'); });\n",
    );

    let extraction = extract_tree(&root.join("src"));
    assert_eq!(
        extraction.symbols.len(),
        0,
        "malformed file must mint no symbols"
    );
    assert_eq!(extraction.diagnostics.len(), 1);
    assert_eq!(extraction.diagnostics[0].path, "malformed.test.ts");
    assert!(extraction.diagnostics[0]
        .reason
        .contains("unresolvable declaration structure"));

    let report = report_over(&root, "iso-obligations");
    let criterion = report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .find(|criterion| criterion.id == "FR-001-AC-1")
        .expect("the criterion remains in the computed matrix");
    assert_eq!(criterion.status, CoverageMatrixStatus::Untagged);
    assert!(criterion.binders.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-49")]
// a criterion bound by one non-ignored test symbol computes
// tagged; a criterion bound by none computes untagged.
#[trace("FR-050-AC-49")]
// a criterion whose sole binder is ignored computes
// tagged-by-ignored-test; adding a second, non-ignored binder changes it to
// tagged.
#[test]
fn tc1933_tc1934_computed_status_reads_the_binder_set() {
    let root = tmpdir("1933");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | Bound by one non-ignored test. | Test (TC-001) |\n\
         | FR-001-AC-2 | Bound by nothing. | Test (TC-002) |\n\
         | FR-001-AC-3 | Bound by an ignored test alone. | Test (TC-003) |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n\
         \x20   #[trace(\"TC-001\", \"FR-001-AC-1\")]\n    #[test]\n    fn covers_1() {\n        let _ = 1;\n    }\n\n\
         \x20   #[trace(\"TC-003\", \"FR-001-AC-3\")]\n    #[ignore]\n    #[test]\n    fn covers_3_ignored() {\n        let _ = 1;\n    }\n}\n",
    );
    write(
        &root,
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n| ID | Traces To | Status |\n|---|---|---|\n| TC-001 | FR-001-AC-1 | 🚧 |\n| TC-003 | FR-001-AC-3 | 🚧 |\n",
    );
    let report = report_over(&root, "iso-obligations");
    let status = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no criterion {id}"))
            .status
    };
    assert_eq!(status("FR-001-AC-1"), CoverageMatrixStatus::Tagged);
    assert_eq!(status("FR-001-AC-2"), CoverageMatrixStatus::Untagged);
    assert_eq!(
        status("FR-001-AC-3"),
        CoverageMatrixStatus::TaggedByIgnoredTest
    );

    // Add a second, non-ignored binder for FR-001-AC-3: it must flip to Tagged.
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n\
         \x20   #[trace(\"TC-001\", \"FR-001-AC-1\")]\n    #[test]\n    fn covers_1() {\n        let _ = 1;\n    }\n\n\
         \x20   #[trace(\"TC-003\", \"FR-001-AC-3\")]\n    #[ignore]\n    #[test]\n    fn covers_3_ignored() {\n        let _ = 1;\n    }\n\n\
         \x20   #[trace(\"TC-003\", \"FR-001-AC-3\")]\n    #[test]\n    fn covers_3_running() {\n        let _ = 1;\n    }\n}\n",
    );
    let report2 = report_over(&root, "iso-obligations");
    let status2 = |id: &str| {
        report2
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no criterion {id}"))
            .status
    };
    assert_eq!(
        status2("FR-001-AC-3"),
        CoverageMatrixStatus::Tagged,
        "adding a non-ignored binder flips tagged-by-ignored-test to tagged"
    );

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-49")]
// a criterion whose obligation's declared method is in the
// module's declared `no_source_symbol` vocabulary computes
// method-without-symbol whether or not it also carries a non-ignored binder —
// the method exemption wins over every other case.
#[test]
fn tc1935_method_without_symbol_wins_over_every_other_case() {
    let root = tmpdir("1935");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | Verified by inspection alone. | Inspection |\n\
         | FR-001-AC-2 | Verified by inspection, but also tagged. | Inspection |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n\
         \x20   #[trace(\"FR-001-AC-2\")]\n    #[test]\n    fn covers_2() {\n        let _ = 1;\n    }\n}\n",
    );
    let report = report_over(&root, "iso-obligations");
    let status = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no criterion {id}"))
            .status
    };
    assert_eq!(
        status("FR-001-AC-1"),
        CoverageMatrixStatus::MethodWithoutSymbol
    );
    assert_eq!(
        status("FR-001-AC-2"),
        CoverageMatrixStatus::MethodWithoutSymbol,
        "the method exemption wins even though a non-ignored binder exists"
    );

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-50", "FR-051-AC-28")]
// `#[trace("FR-034-AC-1..FR-034-AC-5")]` mints no `verifies`
// relation for any id in the range, including its endpoints, and is reported
// once under `range-in-trace-tag`; the range does not appear in
// `untracked_symbols` or `unmatched_tags`.
#[test]
fn tc1936_a_marker_range_binds_nothing_and_is_reported() {
    let root = tmpdir("1936");
    write(
        &root,
        "spec/FR-034.md",
        "---\nid: FR-034\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-034-AC-1 | First. | Test (TC-001) |\n\
         | FR-034-AC-2 | Second. | Test (TC-002) |\n\
         | FR-034-AC-3 | Third. | Test (TC-003) |\n\
         | FR-034-AC-4 | Fourth. | Test (TC-004) |\n\
         | FR-034-AC-5 | Fifth. | Test (TC-005) |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n\
         \x20   #[trace(\"FR-034-AC-1..FR-034-AC-5\")]\n    #[test]\n    fn covers_range() {\n        let _ = 1;\n    }\n}\n",
    );
    let report = report_over(&root, "iso-obligations");

    // "Reported once", naming the line and the qualified symbol — not merely
    // that a reason/value pair exists somewhere.
    let range_findings: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.reason == "range-in-trace-tag")
        .collect();
    assert_eq!(
        range_findings.len(),
        1,
        "reported exactly once: {:?}",
        report.diagnostics
    );
    let finding = range_findings[0];
    assert_eq!(finding.value.as_deref(), Some("FR-034-AC-1..FR-034-AC-5"));
    assert_eq!(finding.path.as_deref(), Some("lib.rs"));
    assert_eq!(finding.line, Some(5));
    assert_eq!(finding.declaration, "tests::covers_range");
    assert!(
        report.untracked_symbols.is_empty(),
        "the range must not land in untracked_symbols: {:?}",
        report.untracked_symbols
    );
    assert!(
        report.unmatched_tags.is_empty(),
        "the range must not land in unmatched_tags either: {:?}",
        report.unmatched_tags
    );
    // Every criterion in the range keeps its other status — untagged, since
    // this is its only tag and the tag bound nothing.
    for id in [
        "FR-034-AC-1",
        "FR-034-AC-2",
        "FR-034-AC-3",
        "FR-034-AC-4",
        "FR-034-AC-5",
    ] {
        let status = report
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no criterion {id}"))
            .status;
        assert_eq!(status, CoverageMatrixStatus::Untagged, "{id}: {status:?}");
    }

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-50", "FR-051-AC-28")]
// a range in a marker (same-prefix, differing-prefix, and short-suffix
// forms) binds no id at all — not even the left endpoint.
#[test]
fn tc1937_a_marker_range_binds_neither_endpoint() {
    let root = tmpdir("1937");
    write(
        &root,
        "spec/FR-034.md",
        "---\nid: FR-034\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-034-AC-1 | First. | Test (TC-001) |\n\
         | FR-034-AC-5 | Fifth. | Test (TC-005) |\n",
    );
    write(
        &root,
        "spec/FR-035.md",
        "---\nid: FR-035\ntype: FR\ntitle: Another requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-035-AC-2 | Second. | Test (TC-006) |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n\
         \x20   #[trace(\"FR-034-AC-1..FR-034-AC-5\")]\n    #[test]\n    fn same_prefix() {\n        let _ = 1;\n    }\n\n\
         \x20   #[trace(\"FR-034-AC-1..FR-035-AC-2\")]\n    #[test]\n    fn differing_prefix() {\n        let _ = 1;\n    }\n\n\
         \x20   #[trace(\"FR-034-AC-1..5\")]\n    #[test]\n    fn short_suffix() {\n        let _ = 1;\n    }\n}\n",
    );
    let report = report_over(&root, "iso-obligations");

    assert_eq!(
        report.untracked_symbols.len(),
        0,
        "no endpoint bound, so nothing to report as untracked either: {:?}",
        report.untracked_symbols
    );
    let ranges: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.reason == "range-in-trace-tag")
        .filter_map(|d| d.value.as_deref())
        .collect();
    assert!(ranges.contains(&"FR-034-AC-1..FR-034-AC-5"), "{ranges:?}");
    assert!(ranges.contains(&"FR-034-AC-1..FR-035-AC-2"), "{ranges:?}");
    assert!(ranges.contains(&"FR-034-AC-1..5"), "{ranges:?}");

    // FR-034-AC-1 must not be bound by any of the three.
    let status = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no criterion {id}"))
            .status
    };
    assert_eq!(status("FR-034-AC-1"), CoverageMatrixStatus::Untagged);
    assert_eq!(status("FR-034-AC-5"), CoverageMatrixStatus::Untagged);
    assert_eq!(status("FR-035-AC-2"), CoverageMatrixStatus::Untagged);

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-51", "FR-050-AC-7")]
// two runs over an identical corpus serialize byte-identically; a
// module declaring no `obligations:` source omits `coverage_matrix` entirely
// rather than emitting an empty structure.
#[test]
fn tc1938_determinism_and_zero_population_omission() {
    let root = tmpdir("1938");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | FR-001-AC-1 | The system shall do it. | Test (TC-001) |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n    \
         #[trace(\"FR-001-AC-1\")]\n    #[test]\n    fn covers_0() {\n        let _ = 1;\n    }\n}\n",
    );

    let a = report_over(&root, "iso-obligations");
    let b = report_over(&root, "iso-obligations");
    assert_eq!(
        a.to_json(),
        b.to_json(),
        "repeated runs must be byte-identical"
    );
    assert!(!a.coverage_matrix.is_empty());
    assert!(a.to_json().contains("\"coverage_matrix\""));

    // The `iso` module declares no `obligations:` source at all.
    let none = report_over(&root, "iso");
    assert!(
        none.coverage_matrix.is_empty(),
        "no obligations source means no population"
    );
    assert!(
        !none.to_json().contains("\"coverage_matrix\""),
        "omitted entirely, never an empty array"
    );

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-47", "FR-050-AC-5", "FR-050-AC-86", "FR-078-CON-3")]
// `#[trace("NFR-012-M-1")]` on a test function, where
// `NFR-012-M-1` is minted only as a derived NFR-metric obligation with no
// corresponding trace target, resolves against the obligation population and
// is not reported in `untracked_symbols`.
#[test]
fn tc1942_an_obligation_only_id_is_not_untracked() {
    let root = tmpdir("1942");
    write(
        &root,
        "spec/NFR-012.md",
        "---\nid: NFR-012\ntype: NFR\ntitle: Some NFR\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | NFR-012-AC-1 | Some criterion. | Analysis |\n\n\
         ## Measurement and Evaluation\n\n\
         | Metric | Method |\n|--------|--------|\n\
         | Some metric shall hold. | Test |\n",
    );
    write(
        &root,
        "src/lib.rs",
        "//! fixture\n\n#[cfg(test)]\nmod tests {\n    \
         #[trace(\"NFR-012-M-1\")]\n    #[test]\n    fn covers_metric() {\n        let _ = 1;\n    }\n}\n",
    );
    let (report, declared_ids) = declared_over(&root, "obligations-nfr-tagged");

    assert!(
        report.obligations.iter().any(|o| o.id == "NFR-012-M-1"),
        "fixture premise: the metric row mints this obligation id: {:?}",
        report.obligations
    );
    assert!(
        !report
            .untracked_symbols
            .iter()
            .any(|s| s.trace_id == "NFR-012-M-1"),
        "an obligation-only id must not be untracked: {:?}",
        report.untracked_symbols
    );
    assert!(declared_ids.contains("NFR-012-M-1"));
    let criterion = report
        .coverage_matrix
        .iter()
        .flat_map(|r| &r.criteria)
        .find(|c| c.id == "NFR-012-M-1")
        .expect("the obligation-only id is a coverage_matrix criterion");
    assert_eq!(criterion.status, CoverageMatrixStatus::Tagged);

    let _ = fs::remove_dir_all(&root);
}

/// Core projection fixtures deliberately do not assert producer qualification.
/// The Quoin bridge must separately exercise the actual auditor and FR-116 acts.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BackingComponentCase {
    name: String,
    issue_ref: String,
    id: String,
    method: String,
    statement: String,
    component_only: bool,
}

#[trace("FR-078-AC-12", "FR-078-AC-13", "FR-078-AC-14")]
#[test]
fn retained_backing_components_reconcile_named_source_free_boundaries() {
    use quire_rs::evidence::{
        strict_decision, trace, ActResult, BackingInput, CauseCode, RecordClaim, RecordLocator,
        TraceQuery,
    };
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};

    let cases: Vec<BackingComponentCase> = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/qualified-evidence-cases.json"
    ))
    .expect("attributed component fixture data");
    assert_eq!(cases.len(), 4);
    for case in cases {
        assert!(case.component_only && !case.issue_ref.is_empty());
        let root = tmpdir(&case.name);
        write(&root, "spec/FR-001.md", &format!(
            "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n| {} | {} | {} |\n",
            case.id, case.statement, case.method));
        let registry = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
        let model = registry.traceability().unwrap();
        let inventory = inventory(
            &root,
            model,
            &["acceptance-criterion"],
            InventoryOptions::default(),
        );
        let entry = inventory.entries().next().expect("native selected target");
        let spec = Spec::from_path(&root.join("spec"));
        let graph = sym_trace::SymbolGraph::default();
        let baseline = compute(&spec, &registry, &graph, &root).unwrap();
        assert_eq!(baseline.unbacked_rows.len(), 1, "{} before", case.name);
        assert!(baseline.coverage_matrix[0].criteria[0].binders.is_empty());
        assert_eq!(
            baseline.coverage_matrix[0].criteria[0].method.as_deref(),
            Some(case.method.as_str())
        );
        assert_eq!(
            baseline.coverage_matrix[0].criteria[0].status,
            if case.method == "Inspection" {
                CoverageMatrixStatus::MethodWithoutSymbol
            } else {
                CoverageMatrixStatus::Untagged
            },
            "the named owner method determines static no-symbol classification"
        );
        let legacy_json = baseline.to_json();
        assert!(!legacy_json.contains("record_binders"));
        assert!(!legacy_json.contains("evidence_results"));

        let absent = [ActResult {
            target: Some(entry.identity().into()),
            requested_target: &case.id,
            locator: None,
            cause: CauseCode::Absent,
            detail: "required retained act absent",
        }];
        let empty = BackingInput {
            inventory: &inventory,
            claims: &[],
            results: &absent,
        };
        let report = quire_rs::coverage::compute_with_evidence(
            &spec,
            &registry,
            &graph,
            &root,
            &empty,
            EvidenceCoverageMode::Strict,
        )
        .unwrap();
        assert_eq!(report.unbacked_rows, baseline.unbacked_rows);
        assert_eq!(
            report.coverage_matrix[0].criteria[0].record_binders,
            Some(vec![])
        );
        let rejection =
            strict_decision(&report, &[], quire_rs::evidence::WaiverPolicy::Reject).unwrap_err();
        assert_eq!(rejection.evidence[0].cause, CauseCode::Absent);
        assert!(rejection.evidence[0].locator.is_none());

        // This is a low-level input test, not a forged owner qualification token.
        let claims = [RecordClaim {
            target: entry.identity().into(),
            locator: RecordLocator {
                record: "owner/record",
                run: "owner/run",
                entry: "owner/entry",
            },
            method: &case.method,
            actor: "component-input",
            provenance: &["component-projection-only"],
        }];
        let backing = BackingInput {
            inventory: &inventory,
            claims: &claims,
            results: &[],
        };
        let report = quire_rs::coverage::compute_with_evidence(
            &spec,
            &registry,
            &graph,
            &root,
            &backing,
            EvidenceCoverageMode::Strict,
        )
        .unwrap();
        let schema_value: serde_json::Value =
            serde_json::from_str(include_str!("../../schemas/output/coverage-v1.schema.json"))
                .unwrap();
        let schema = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&schema_value)
            .unwrap();
        let payload = serde_json::to_value(&report).unwrap();
        let errors: Vec<_> = schema
            .iter_errors(&payload)
            .map(|error| error.to_string())
            .collect();
        assert!(
            errors.is_empty(),
            "{} runtime schema: {:?}",
            case.name,
            errors
        );
        let criterion = &report.coverage_matrix[0].criteria[0];
        assert_eq!(criterion.status, CoverageMatrixStatus::QualifiedRecord);
        assert!(
            criterion.binders.is_empty(),
            "records never manufacture symbols"
        );
        assert_eq!(criterion.record_binders.as_ref().unwrap().len(), 1);
        assert_eq!(criterion.method.as_deref(), Some(case.method.as_str()));
        assert_eq!(
            criterion.record_binders.as_ref().unwrap()[0].method,
            case.method,
            "retained binding preserves Inspection and compile-time-check without relabeling"
        );
        assert!(report.unbacked_rows.is_empty());
        assert!(report.no_symbol_rows.is_empty());
        assert_eq!(report.totals.backed, baseline.totals.backed + 1);
        assert!(strict_decision(&report, &[], quire_rs::evidence::WaiverPolicy::Reject).is_ok());
        assert_eq!(
            trace(&backing, TraceQuery::Target(entry.identity().into())),
            *criterion.record_binders.as_ref().unwrap()
        );
        assert_eq!(
            trace(&backing, TraceQuery::Run("owner/run")),
            *criterion.record_binders.as_ref().unwrap()
        );

        let failed = [ActResult {
            target: Some(entry.identity().into()),
            requested_target: &case.id,
            locator: Some(claims[0].locator),
            cause: CauseCode::Failed,
            detail: "original owner failure",
        }];
        let rejected = BackingInput {
            inventory: &inventory,
            claims: &claims,
            results: &failed,
        };
        let report = quire_rs::coverage::compute_with_evidence(
            &spec,
            &registry,
            &graph,
            &root,
            &rejected,
            EvidenceCoverageMode::Strict,
        )
        .unwrap();
        assert_eq!(report.unbacked_rows, baseline.unbacked_rows);
        assert!(report.coverage_matrix[0].criteria[0]
            .record_binders
            .as_ref()
            .unwrap()
            .is_empty());
        assert!(
            strict_decision(&report, &[], quire_rs::evidence::WaiverPolicy::Reject)
                .unwrap_err()
                .evidence
                .iter()
                .any(|r| r.cause == CauseCode::Failed)
        );
        assert_eq!(
            compute(&spec, &registry, &graph, &root).unwrap().to_json(),
            legacy_json
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[trace(
    "FR-078-AC-5",
    "FR-078-AC-9",
    "FR-078-AC-13",
    "FR-078-AC-14",
    "FR-078-AC-15",
    "FR-078-AC-18",
    "FR-078-CON-3"
)]
#[test]
fn retained_gate_targets_do_not_discharge_inspection_siblings() {
    use quire_rs::evidence::{
        declared_target, BackingInput, RecordClaim, RecordLocator, TraceQuery,
    };
    use quire_rs::obligation::inventory::{inventory, InventoryLookupError, InventoryOptions};
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/qualified-evidence-rt-gates.json"
    ))
    .unwrap();
    assert_eq!(fixture["component_only"], true);
    assert!(fixture["issue_ref"].as_str().unwrap().contains("#138"));
    let root = tmpdir("retained-rt-gates");
    for (path, body) in fixture["documents"].as_object().unwrap() {
        write(&root, path, body.as_str().unwrap());
    }
    let registry = Registry::load_module(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/qualified_evidence/rt-module"),
    )
    .unwrap();
    let model = registry.traceability().unwrap();
    let inventory = inventory(
        &root,
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    assert_eq!(
        inventory.len(),
        2,
        "TC rows are not invented criterion entries"
    );
    let spec = Spec::from_path(&root.join("spec"));
    let graph = sym_trace::SymbolGraph::default();
    let baseline = compute(&spec, &registry, &graph, &root).unwrap();
    let targets: Vec<_> = ["TC-198", "TC-199"]
        .iter()
        .map(|id| {
            declared_target(
                &inventory,
                &spec,
                "test-case",
                "spec/exact/matrix/tests.md",
                id,
            )
            .unwrap()
        })
        .collect();
    assert_eq!(targets[0].selection(), inventory.selection().unwrap());
    assert_eq!(targets[0].declaration().name, "test-case");
    assert_eq!(targets[0].document(), "spec/exact/matrix/tests.md");
    assert_eq!(targets[0].id(), "TC-198");
    assert!(targets[0].line().is_some());
    assert_eq!(
        declared_target(&inventory, &spec, "test-case", "spec/foreign.md", "TC-198"),
        Err(InventoryLookupError::UnknownIdentity)
    );
    let document_target = declared_target(
        &inventory,
        &spec,
        "test-case-document",
        "spec/exact/tests/TC-198.md",
        "TC-198",
    )
    .unwrap();
    assert!(
        document_target.line().is_none(),
        "frontmatter target is not a fabricated table row"
    );
    assert_eq!(document_target.id(), "TC-198");
    let targets: Vec<_> = targets.into_iter().chain([document_target]).collect();
    let claims: Vec<_> = targets
        .iter()
        .map(|target| RecordClaim {
            target: (*target).into(),
            locator: RecordLocator {
                record: "component-record",
                run: "component-run",
                entry: "per-target-observed-entry",
            },
            method: "Test",
            actor: "component-projection",
            provenance: &["not-producer-qualification"],
        })
        .collect();
    let backing = BackingInput {
        inventory: &inventory,
        claims: &claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(report.totals.backed, baseline.totals.backed + 2);
    assert_eq!(report.coverage_matrix.len(), 1);
    assert_eq!(report.coverage_matrix[0].criteria.len(), 2);
    for criterion in &report.coverage_matrix[0].criteria {
        assert_eq!(criterion.status, CoverageMatrixStatus::MethodWithoutSymbol);
        assert_eq!(
            criterion.record_binders,
            Some(vec![]),
            "TC receipt cannot discharge sibling Inspection"
        );
    }
    assert_eq!(report.no_symbol_rows.len(), 2);
    assert_eq!(report.record_binders.as_ref().unwrap().len(), 3);
    assert_eq!(
        quire_rs::evidence::trace(&backing, TraceQuery::Run("component-run")).len(),
        3
    );
    assert!(quire_rs::evidence::strict_decision(
        &report,
        &[],
        quire_rs::evidence::WaiverPolicy::Reject
    )
    .is_err());
    fs::remove_dir_all(root).unwrap();
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BackingContextCase {
    name: String,
    issue_ref: String,
    reject: bool,
}

#[trace("FR-078-AC-12", "FR-078-AC-16")]
#[test]
fn retained_backing_uses_native_snapshot_and_preserves_partial_population() {
    use quire_rs::evidence::{BackingInput, CauseCode};
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};
    let cases: Vec<BackingContextCase> = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/qualified-evidence-context-cases.json"
    ))
    .unwrap();
    for case in cases {
        assert!(!case.issue_ref.is_empty());
        let root = tmpdir(&case.name);
        let body = "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n| FR-001-AC-1 | The result shall be retained. | Test |\n";
        write(&root, "spec/FR-001.md", body);
        let registry = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
        let mut selected_model = registry.traceability().unwrap().clone();
        selected_model.obligations[0]
            .exclude
            .push("spec/excluded/**".into());
        // Give both producer and coverage the same declared source exclusion.
        let module_root = root.join("module");
        fs::create_dir_all(&module_root).unwrap();
        let mut module: serde_yaml::Value = serde_yaml::from_str(
            &fs::read_to_string(fixture_module("iso-obligations").join("manifest.yaml")).unwrap(),
        )
        .unwrap();
        module["traceability"] = serde_yaml::to_value(&selected_model).unwrap();
        fs::write(
            module_root.join("manifest.yaml"),
            serde_yaml::to_string(&module).unwrap(),
        )
        .unwrap();
        let registry = Registry::load_module(&module_root).unwrap();
        let model = registry.traceability().expect("valid model");
        let mut inventory_model = model.clone();
        if case.name == "model-changed" {
            inventory_model.exclude.push("unrelated/**".into());
        }
        if case.name == "source-exclusion-changed" {
            inventory_model.obligations[0]
                .exclude
                .push("additional/**".into());
        }
        let selected = inventory(
            &root,
            &inventory_model,
            &["acceptance-criterion"],
            InventoryOptions::default(),
        );
        assert_eq!(selected.len(), 1);
        match case.name.as_str() {
            "selected-added" => write(&root, "spec/FR-002.md", &body.replace("FR-001", "FR-002")),
            "selected-changed" => write(
                &root,
                "spec/FR-001.md",
                &body.replace("retained", "reported"),
            ),
            "selected-removed" => fs::remove_file(root.join("spec/FR-001.md")).unwrap(),
            "unselected-added" => write(
                &root,
                "spec/extra.md",
                "---\nid: TM-1\ntype: TestMatrix\n---\n",
            ),
            "excluded-added" => write(
                &root,
                "spec/excluded/FR-002.md",
                &body.replace("FR-001", "FR-002"),
            ),
            "model-changed" | "source-exclusion-changed" | "root-changed" => {}
            other => panic!("unknown fixture mutation: {other}"),
        }
        let spec = Spec::from_path(&root.join("spec"));
        let graph = sym_trace::SymbolGraph::default();
        let backing = BackingInput {
            inventory: &selected,
            claims: &[],
            results: &[],
        };
        let other_root = root.join("different-scope");
        let coverage_root = if case.name == "root-changed" {
            &other_root
        } else {
            &root
        };
        let report = quire_rs::coverage::compute_with_evidence(
            &spec,
            &registry,
            &graph,
            coverage_root,
            &backing,
            quire_rs::coverage::EvidenceCoverageMode::Strict,
        )
        .unwrap();
        assert_eq!(
            report
                .evidence_results
                .as_ref()
                .unwrap()
                .iter()
                .any(|r| r.cause == CauseCode::SelectionMismatch),
            case.reject,
            "{}",
            case.name
        );
        assert_eq!(
            report
                .coverage_matrix
                .iter()
                .map(|r| r.criteria.len())
                .sum::<usize>(),
            1,
            "owner population retained, not a second census"
        );
        if !case.reject {
            let partial = inventory(
                &root,
                model,
                &["acceptance-criterion"],
                InventoryOptions {
                    stop_limit: Some(1),
                    ..InventoryOptions::default()
                },
            );
            let backing = BackingInput {
                inventory: &partial,
                claims: &[],
                results: &[],
            };
            let report = quire_rs::coverage::compute_with_evidence(
                &spec,
                &registry,
                &graph,
                &root,
                &backing,
                quire_rs::coverage::EvidenceCoverageMode::Strict,
            )
            .unwrap();
            assert_eq!(report.coverage_matrix[0].criteria.len(), 1);
            assert!(report
                .evidence_results
                .as_ref()
                .unwrap()
                .iter()
                .any(|r| r.cause == CauseCode::InventoryIncomplete));
            assert!(quire_rs::evidence::strict_decision(
                &report,
                &[],
                quire_rs::evidence::WaiverPolicy::Reject
            )
            .is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[trace(
    "FR-078-AC-6",
    "FR-078-AC-10",
    "FR-078-AC-12",
    "FR-078-CON-3",
    "FR-078-CON-4"
)]
#[test]
fn retained_results_preserve_source_claims_all_causes_and_record_order() {
    use quire_rs::evidence::{ActResult, BackingInput, CauseCode, RecordClaim, RecordLocator};
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};
    let root = tmpdir("retained-source-causes");
    write(&root, "spec/FR-001.md", "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n| FR-001-AC-1 | Every failure shall retain its cause. | Test (TC-001) |\n");
    write(
        &root,
        "src/lib.rs",
        "#[cfg(test)]\nmod tests {\n#[trace(\"TC-001\", \"FR-001-AC-1\")]\n#[test]\nfn existing() {}\n}\n",
    );
    write(
        &root,
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n| ID | Traces To | Status |\n|---|---|---|\n| TC-001 | FR-001-AC-1 | 🚧 |\n",
    );
    let registry = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
    let model = registry.traceability().unwrap();
    let inventory = inventory(
        &root,
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    let entry = inventory.entries().next().unwrap();
    let spec = Spec::from_path(&root.join("spec"));
    let graph = sym_trace::bind(&extract_tree(&root.join("src")), model);
    let baseline = compute(&spec, &registry, &graph, &root).unwrap();
    assert_eq!(baseline.coverage_matrix[0].criteria[0].binders.len(), 1);
    let cause_data: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/qualified-evidence-cause-cases.json"
    ))
    .unwrap();
    assert!(!cause_data["issue_ref"].as_str().unwrap().is_empty());
    let causes: Vec<CauseCode> = serde_json::from_value(cause_data["cases"].clone()).unwrap();
    assert_eq!(causes.len(), 13);
    let results: Vec<_> = causes
        .iter()
        .map(|cause| ActResult {
            target: Some(entry.identity().into()),
            requested_target: "FR-001-AC-1",
            locator: None,
            cause: *cause,
            detail: "original owner cause and premise",
        })
        .collect();
    let backing = BackingInput {
        inventory: &inventory,
        claims: &[],
        results: &results,
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(
        report.coverage_matrix[0].criteria[0].binders,
        baseline.coverage_matrix[0].criteria[0].binders
    );
    assert_eq!(
        report.coverage_matrix[0].criteria[0].status,
        CoverageMatrixStatus::Tagged
    );
    assert!(report.unbacked_rows.is_empty());
    assert_eq!(report.evidence_results.as_ref().unwrap().len(), 13);
    let rejection =
        quire_rs::evidence::strict_decision(&report, &[], quire_rs::evidence::WaiverPolicy::Reject)
            .unwrap_err();
    assert_eq!(
        rejection.evidence.len(),
        13,
        "source backing never erases a requested failed act"
    );
    assert!(rejection.inherited.is_empty());
    let mut reversed = results.clone();
    reversed.reverse();
    let reordered = BackingInput {
        inventory: &inventory,
        claims: &[],
        results: &reversed,
    };
    let reordered_report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &reordered,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(report.to_json(), reordered_report.to_json());
    assert_eq!(
        quire_rs::evidence::strict_decision(&report, &[], quire_rs::evidence::WaiverPolicy::Reject),
        quire_rs::evidence::strict_decision(
            &reordered_report,
            &[],
            quire_rs::evidence::WaiverPolicy::Reject
        ),
        "strict rejection reasons retain the same order"
    );

    let claim = RecordClaim {
        target: entry.identity().into(),
        locator: RecordLocator {
            record: "record",
            run: "run",
            entry: "entry",
        },
        method: "Test",
        actor: "actor",
        provenance: &["component-only"],
    };
    let duplicate = [claim, claim];
    let backing = BackingInput {
        inventory: &inventory,
        claims: &duplicate,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(report.record_binders.as_ref().unwrap().len(), 1);
    let conflict = [
        claim,
        RecordClaim {
            actor: "other-actor",
            ..claim
        },
    ];
    let backing = BackingInput {
        inventory: &inventory,
        claims: &conflict,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert!(report.record_binders.as_ref().unwrap().is_empty());
    assert!(report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .all(|result| result.cause == CauseCode::RecordConflict));
    let reversed = [conflict[1], conflict[0]];
    let backing = BackingInput {
        inventory: &inventory,
        claims: &reversed,
        results: &[],
    };
    let reversed_conflict_report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(report.to_json(), reversed_conflict_report.to_json());
    assert_eq!(
        quire_rs::evidence::strict_decision(&report, &[], quire_rs::evidence::WaiverPolicy::Reject),
        quire_rs::evidence::strict_decision(
            &reversed_conflict_report,
            &[],
            quire_rs::evidence::WaiverPolicy::Reject
        ),
        "conflict rejection reasons retain the same order"
    );
    fs::remove_dir_all(root).unwrap();
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeBackingCases {
    issue_ref: String,
    authored_rows: String,
    duplicate_rows: String,
    unselected_rows: String,
    rendered_rows: String,
    reordered_rendered_rows: String,
    configuration_rows: String,
}

fn native_backing_cases() -> NativeBackingCases {
    let cases: NativeBackingCases = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/qualified-evidence-native-boundaries.json"
    ))
    .unwrap();
    assert_eq!(
        cases.issue_ref,
        "https://linear.app/agent-ix/issue/PLAT-1160"
    );
    cases
}

fn native_backing_registry(
    root: &Path,
    model: &quire_rs::traceability::TraceabilityModel,
) -> Registry {
    let mut module: serde_yaml::Value = serde_yaml::from_str(
        &fs::read_to_string(fixture_module("iso-obligations").join("manifest.yaml")).unwrap(),
    )
    .unwrap();
    module["traceability"] = serde_yaml::to_value(model).unwrap();
    write(
        root,
        "module/manifest.yaml",
        &serde_yaml::to_string(&module).unwrap(),
    );
    Registry::load_module(&root.join("module")).unwrap()
}

fn native_backing_document(root: &Path, path: &str, rows: &str) {
    write(root, path, &format!("---\nid: FR-900\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n{rows}"));
}

#[trace("FR-078-AC-15", "FR-078-AC-16")]
#[test]
fn evidence_population_uses_only_native_selected_observations() {
    use quire_rs::evidence::BackingInput;
    use quire_rs::obligation::inventory::{inventory, InventoryCauseCode, InventoryOptions};
    let cases = native_backing_cases();
    let root = tmpdir("native-selected-only");
    native_backing_document(&root, "spec/selected.md", &cases.authored_rows);
    write(&root, "spec/unselected.md", &format!("---\nid: NFR-900\ntype: NFR\n---\n\n## Measurements\n\n| Metric | Statement | Method |\n|---|---|---|\n{}", cases.unselected_rows));
    let base = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
    let mut model = base.traceability().unwrap().clone();
    let mut unselected = model.obligations[0].clone();
    unselected.name = "unselected-measurement".into();
    unselected.target = None;
    unselected.archetype = Some("NFR".into());
    unselected.section = Some("Measurements".into());
    unselected.id_format = Some("{document}-M-{row}".into());
    unselected.statement_column = "Statement".into();
    unselected.method_column = Some("Method".into());
    model.obligations.push(unselected);
    let registry = native_backing_registry(&root, &model);
    let model = registry.traceability().unwrap();
    let selected = inventory(
        &root,
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    assert!(selected.causes().is_empty());
    let spec = Spec::from_path(&root.join("spec"));
    let graph = sym_trace::SymbolGraph::default();
    let legacy = compute(&spec, &registry, &graph, &root).unwrap();
    assert!(
        legacy
            .diagnostics
            .iter()
            .any(|d| d.declaration == "unselected-measurement"
                && d.reason == "obligation-row-states-nothing"),
        "adverse unselected legacy source really reproduces the finding"
    );
    let backing = BackingInput {
        inventory: &selected,
        claims: &[],
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(report.obligations.len(), 2);
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|d| d.declaration == "unselected-measurement"
                && d.reason == "obligation-row-states-nothing"),
        "evidence mode must not derive skipped-row observations for unselected sources"
    );
    native_backing_document(&root, "spec/selected.md", "| FR-900-AC-1 | | Test |\n");
    let selected = inventory(
        &root,
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    let spec = Spec::from_path(&root.join("spec"));
    let backing = BackingInput {
        inventory: &selected,
        claims: &[],
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert!(report.obligations.is_empty());
    assert!(
        report
            .inventory_causes
            .as_ref()
            .unwrap()
            .iter()
            .any(|cause| cause.code == InventoryCauseCode::UnusableRow
                && cause.source.as_deref() == Some("acceptance-criterion")),
        "native selected defect causes are retained without the legacy census"
    );
    fs::remove_dir_all(root).unwrap();
}

#[trace("FR-078-AC-9", "FR-078-AC-14", "FR-078-AC-15")]
#[test]
fn criterion_claims_execute_native_lookup_refusals_and_exact_record_queries() {
    use quire_rs::evidence::{
        trace, BackingInput, CauseCode, RecordClaim, RecordLocator, TraceQuery,
    };
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};
    let cases = native_backing_cases();
    let root = tmpdir("native-lookup-refusals");
    native_backing_document(&root, "spec/first.md", &cases.authored_rows);
    // The same display IDs in a second document remain distinct native targets.
    native_backing_document(&root, "spec/second.md", &cases.authored_rows);
    let base = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
    let mut model = base.traceability().unwrap().clone();
    // A second owner source over the same rows also remains a separate identity.
    let mut second_source = model.obligations[0].clone();
    second_source.name = "other-source".into();
    model.obligations.push(second_source);
    let registry = native_backing_registry(&root, &model);
    let model = registry.traceability().unwrap();
    let selected = inventory(
        &root,
        model,
        &["acceptance-criterion", "other-source"],
        InventoryOptions::default(),
    );
    let entries: Vec<_> = selected.entries().collect();
    assert_eq!(entries.len(), 8);
    let claims = [
        RecordClaim {
            target: entries[0].identity().into(),
            locator: RecordLocator {
                record: "record",
                run: "shared-run",
                entry: "entry-one",
            },
            method: "Test",
            actor: "component",
            provenance: &["component-only"],
        },
        RecordClaim {
            target: entries[1].identity().into(),
            locator: RecordLocator {
                record: "record",
                run: "shared-run",
                entry: "entry-two",
            },
            method: "Test",
            actor: "component",
            provenance: &["component-only"],
        },
    ];
    let spec = Spec::from_path(&root.join("spec"));
    let graph = sym_trace::SymbolGraph::default();
    let backing = BackingInput {
        inventory: &selected,
        claims: &claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(report.record_binders.as_ref().unwrap().len(), 2);
    for requirement in &report.coverage_matrix {
        for criterion in &requirement.criteria {
            let identity = criterion.identity.as_ref().unwrap();
            let accepted =
                identity.document == "spec/first.md" && identity.source == "acceptance-criterion";
            assert_eq!(
                criterion.record_binders.as_ref().unwrap().len(),
                usize::from(accepted),
                "same display ID cannot discharge another source or document"
            );
        }
    }
    assert!(trace(&backing, TraceQuery::Target(entries[2].identity().into())).is_empty());
    assert!(trace(&backing, TraceQuery::Target(entries[4].identity().into())).is_empty());
    assert_eq!(trace(&backing, TraceQuery::Run("shared-run")).len(), 2);
    for claim in claims {
        let inverse = trace(&backing, TraceQuery::Record(claim.locator));
        assert_eq!(inverse.len(), 1);
        assert_eq!(inverse, trace(&backing, TraceQuery::Target(claim.target)));
        assert_eq!(inverse[0].locator.entry, claim.locator.entry);
    }
    for locator in [
        RecordLocator {
            record: "other-record",
            ..claims[0].locator
        },
        RecordLocator {
            run: "other-run",
            ..claims[0].locator
        },
        RecordLocator {
            entry: "other-entry",
            ..claims[0].locator
        },
    ] {
        assert!(trace(&backing, TraceQuery::Record(locator)).is_empty());
    }

    // An equal captured selection with a stopped prefix has no second entry:
    // exercise UnknownIdentity through the actual native lookup, not a cause list.
    let partial = inventory(
        &root,
        model,
        &["acceptance-criterion", "other-source"],
        InventoryOptions {
            stop_limit: Some(1),
            ..InventoryOptions::default()
        },
    );
    assert_eq!(partial.selection(), selected.selection());
    let backing = BackingInput {
        inventory: &partial,
        claims: &claims[1..],
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert!(report.record_binders.as_ref().unwrap().is_empty());
    assert!(report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .any(|result| result.cause == CauseCode::InvalidTarget));

    let foreign_root = tmpdir("native-foreign-selection");
    native_backing_document(&foreign_root, "spec/first.md", &cases.authored_rows);
    native_backing_document(&foreign_root, "spec/second.md", &cases.authored_rows);
    let foreign = inventory(
        &foreign_root,
        model,
        &["acceptance-criterion", "other-source"],
        InventoryOptions::default(),
    );
    let foreign_claims = [RecordClaim {
        target: foreign.entries().next().unwrap().identity().into(),
        ..claims[0]
    }];
    let backing = BackingInput {
        inventory: &selected,
        claims: &foreign_claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert!(report.record_binders.as_ref().unwrap().is_empty());
    assert!(report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .any(|result| result.cause == CauseCode::SelectionMismatch));

    native_backing_document(&root, "spec/first.md", &cases.duplicate_rows);
    let ambiguous = inventory(
        &root,
        model,
        &["acceptance-criterion", "other-source"],
        InventoryOptions::default(),
    );
    let duplicate_claims = [RecordClaim {
        target: ambiguous.entries().next().unwrap().identity().into(),
        ..claims[0]
    }];
    let spec = Spec::from_path(&root.join("spec"));
    let backing = BackingInput {
        inventory: &ambiguous,
        claims: &duplicate_claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert!(report.record_binders.as_ref().unwrap().is_empty());
    assert!(report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .any(|result| result.cause == CauseCode::AmbiguousTarget));
    assert!(trace(&backing, TraceQuery::Record(duplicate_claims[0].locator)).is_empty());
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(foreign_root).unwrap();
}

#[trace("FR-078-AC-9", "FR-078-AC-14", "FR-078-AC-15")]
#[test]
fn retained_native_origins_preserve_unmapped_rows_and_refuse_rendered_reordering() {
    use quire_rs::evidence::{
        trace, BackingInput, CauseCode, RecordClaim, RecordLocator, TraceQuery,
    };
    use quire_rs::obligation::inventory::{inventory, CriterionOrigin, InventoryOptions};
    use quire_rs::traceability::CombinatorialColumns;
    let cases = native_backing_cases();
    let root = tmpdir("native-rendered-origins");
    let body = |rows: &str| {
        format!("---\nid: FR-900\ntype: FR\n---\n\n## Measurements\n\n| Metric | Method |\n|---|---|\n{rows}\n## Configuration Dimensions\n\n| Dimension | Values | Excludes |\n|---|---|---|\n{}", cases.configuration_rows)
    };
    write(&root, "spec/FR-900.md", &body(&cases.rendered_rows));
    let base = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
    let mut model = base.traceability().unwrap().clone();
    let mut rendered = model.obligations[0].clone();
    rendered.name = "rendered".into();
    rendered.target = None;
    rendered.archetype = Some("FR".into());
    rendered.section = Some("Measurements".into());
    rendered.id_format = Some("{document}-M-{row}".into());
    rendered.statement_column = "Metric".into();
    rendered.method_column = Some("Method".into());
    let mut combinatorial = rendered.clone();
    combinatorial.name = "configuration-space".into();
    combinatorial.section = Some("Configuration Dimensions".into());
    combinatorial.id_format = Some("{document}-COMB".into());
    combinatorial.statement_column = "Dimension".into();
    combinatorial.method_column = None;
    combinatorial.combinatorial = Some(CombinatorialColumns {
        dimension_column: "Dimension".into(),
        values_column: "Values".into(),
        excludes_column: Some("Excludes".into()),
        strength: 2,
    });
    model.obligations = vec![rendered, combinatorial];
    let registry = native_backing_registry(&root, &model);
    let model = registry.traceability().unwrap();
    let selected = inventory(
        &root,
        model,
        &["rendered", "configuration-space"],
        InventoryOptions::default(),
    );
    let entries: Vec<_> = selected.entries().collect();
    assert_eq!(entries.len(), 3);
    assert!(matches!(
        entries[0].identity().origin(),
        CriterionOrigin::RenderedRow { row: 1, .. }
    ));
    assert!(matches!(
        entries[2].identity().origin(),
        CriterionOrigin::CombinatorialTable { .. }
    ));
    assert!(
        entries
            .iter()
            .all(|entry| entry.obligation().target_ids.is_empty()),
        "unmapped owner criteria stay in the population"
    );
    let claims = [RecordClaim {
        target: entries[0].identity().into(),
        locator: RecordLocator {
            record: "record",
            run: "run",
            entry: "rendered-one",
        },
        method: "Analysis",
        actor: "component",
        provenance: &["component-only"],
    }];
    let graph = sym_trace::SymbolGraph::default();
    let spec = Spec::from_path(&root.join("spec"));
    let backing = BackingInput {
        inventory: &selected,
        claims: &claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    let criteria = &report.coverage_matrix[0].criteria;
    assert_eq!(criteria.len(), 3);
    assert_eq!(
        criteria[0].identity.as_ref().unwrap().origin,
        "rendered-row"
    );
    assert_eq!(criteria[0].identity.as_ref().unwrap().row, Some(1));
    assert_eq!(criteria[0].record_binders.as_ref().unwrap().len(), 1);
    assert_eq!(criteria[1].record_binders, Some(vec![]));
    assert_eq!(
        criteria[2].identity.as_ref().unwrap().origin,
        "combinatorial-table"
    );
    assert_eq!(criteria[2].identity.as_ref().unwrap().row, None);
    assert_eq!(
        trace(&backing, TraceQuery::Record(claims[0].locator)),
        trace(&backing, TraceQuery::Target(claims[0].target))
    );
    // The native combinatorial source declares no method. Supplying its exact
    // identity must retain that origin and refuse an invented method, not infer Test.
    assert!(entries[2].obligation().method.is_none());
    let combinatorial_claims = [RecordClaim {
        target: entries[2].identity().into(),
        method: "Analysis",
        ..claims[0]
    }];
    let backing = BackingInput {
        inventory: &selected,
        claims: &combinatorial_claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    let result = report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .find(|r| r.cause == CauseCode::QualificationRejected)
        .unwrap();
    assert_eq!(
        result.target.as_ref().unwrap().origin,
        "combinatorial-table"
    );
    assert!(report.record_binders.as_ref().unwrap().is_empty());

    write(
        &root,
        "spec/FR-900.md",
        &body(&cases.reordered_rendered_rows),
    );
    let reordered = inventory(
        &root,
        model,
        &["rendered", "configuration-space"],
        InventoryOptions::default(),
    );
    let fresh = reordered.entries().next().unwrap();
    assert_eq!(fresh.obligation().id, entries[0].obligation().id);
    assert_eq!(fresh.row(), entries[0].row());
    assert_ne!(
        fresh.obligation().statement,
        entries[0].obligation().statement
    );
    let spec = Spec::from_path(&root.join("spec"));
    let backing = BackingInput {
        inventory: &reordered,
        claims: &claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert!(report.record_binders.as_ref().unwrap().is_empty());
    assert!(report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .any(|r| r.cause == CauseCode::SelectionMismatch));
    assert!(trace(&backing, TraceQuery::Record(claims[0].locator)).is_empty());
    let fresh_claims = [RecordClaim {
        target: fresh.identity().into(),
        ..claims[0]
    }];
    let backing = BackingInput {
        inventory: &reordered,
        claims: &fresh_claims,
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &backing,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(
        report.coverage_matrix[0].criteria[0]
            .record_binders
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        trace(&backing, TraceQuery::Record(fresh_claims[0].locator)).len(),
        1
    );
    fs::remove_dir_all(root).unwrap();
}

/// Named mutation oracle: run the existing focused refusal controls together
/// so `make mutants-fr` does not need the full workspace test population.
/// Run with `MUTANTS_ARGS='-- --lib --test it tc1799'` so the `src/evidence.rs`
/// unit tests run too. Untraced on purpose: it is a selector, not evidence.
#[test]
fn tc1799_mutation_sensitive_retained_evidence_refusals() {
    retained_backing_components_reconcile_named_source_free_boundaries();
    retained_gate_targets_do_not_discharge_inspection_siblings();
    retained_results_preserve_source_claims_all_causes_and_record_order();
    retained_backing_uses_native_snapshot_and_preserves_partial_population();
    criterion_claims_execute_native_lookup_refusals_and_exact_record_queries();
    retained_native_origins_preserve_unmapped_rows_and_refuse_rendered_reordering();
}

// FR-082: requirement-level criticality on `coverage_matrix` entries.

fn criticality_doc(id: &str, frontmatter_extra: &str, priority: &str) -> String {
    format!(
        "---\nid: {id}\ntype: FR\ntitle: A requirement\n{frontmatter_extra}---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification | Priority |\n|----|----------|--------------|----------|\n\
         | {id}-AC-1 | The system shall do it. | Test (TC-001) | {priority} |\n"
    )
}

fn entry(report: &CoverageReport, document: &str) -> serde_json::Value {
    let value = serde_json::to_value(report).expect("serialize report");
    value["coverage_matrix"]
        .as_array()
        .expect("coverage_matrix")
        .iter()
        .find(|e| e["document"] == document)
        .unwrap_or_else(|| panic!("no entry for {document}"))
        .clone()
}

#[trace(
    "FR-082-AC-1",
    "FR-082-AC-2",
    "FR-082-AC-3",
    "FR-082-AC-4",
    "FR-082-AC-6"
)]
#[test]
fn fr082_entries_carry_their_own_value_as_written_and_absent_when_missing() {
    let root = tmpdir("fr082-values");
    write(
        &root,
        "spec/FR-001.md",
        &criticality_doc("FR-001", "criticality: low\n", ""),
    );
    write(
        &root,
        "spec/FR-002.md",
        &criticality_doc("FR-002", "criticality: medium\n", ""),
    );
    write(
        &root,
        "spec/FR-003.md",
        &criticality_doc("FR-003", "criticality: high\n", ""),
    );
    write(&root, "spec/FR-004.md", &criticality_doc("FR-004", "", ""));
    write(
        &root,
        "spec/FR-005.md",
        &criticality_doc("FR-005", "criticality: unassigned\n", ""),
    );
    write(
        &root,
        "spec/FR-006.md",
        &criticality_doc("FR-006", "criticality: High\n", ""),
    );
    write(
        &root,
        "spec/FR-007.md",
        &criticality_doc("FR-007", "criticality: 3\n", ""),
    );
    write(&root, "src/lib.rs", "//! fixture\n");
    let report = report_over(&root, "obligations");

    assert_eq!(entry(&report, "spec/FR-001.md")["criticality"], "low");
    assert_eq!(entry(&report, "spec/FR-002.md")["criticality"], "medium");
    assert_eq!(entry(&report, "spec/FR-003.md")["criticality"], "high");
    // AC-2: no key at all, not null, empty or `unassigned`.
    assert!(entry(&report, "spec/FR-004.md")
        .as_object()
        .unwrap()
        .get("criticality")
        .is_none());
    // AC-3: a literal `unassigned` is a present value.
    assert_eq!(
        entry(&report, "spec/FR-005.md")["criticality"],
        "unassigned"
    );
    // AC-6: out-of-enumeration values are carried verbatim.
    assert_eq!(entry(&report, "spec/FR-006.md")["criticality"], "High");
    assert_eq!(entry(&report, "spec/FR-007.md")["criticality"], 3);

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-082-AC-5")]
#[test]
fn fr082_criticality_is_never_inferred_across_relationships() {
    let root = tmpdir("fr082-inference");
    write(
        &root,
        "spec/FR-001.md",
        &criticality_doc("FR-001", "criticality: high\n", ""),
    );
    for (n, verb) in ["traces_to", "satisfies", "implements", "refines"]
        .iter()
        .enumerate()
    {
        let id = format!("FR-1{n:02}");
        write(
            &root,
            &format!("spec/{id}.md"),
            &criticality_doc(
                &id,
                &format!("relationships:\n  - target: \"ix://x/y/FR-001\"\n    type: \"{verb}\"\n"),
                "",
            ),
        );
    }
    write(&root, "src/lib.rs", "//! fixture\n");
    let report = report_over(&root, "obligations");
    assert_eq!(entry(&report, "spec/FR-001.md")["criticality"], "high");
    for n in 0..4 {
        assert!(entry(&report, &format!("spec/FR-1{n:02}.md"))
            .as_object()
            .unwrap()
            .get("criticality")
            .is_none());
    }
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-082-AC-7")]
#[test]
fn fr082_requirement_and_obligation_criticality_never_fill_each_other() {
    let root = tmpdir("fr082-levels");
    // Frontmatter value, no obligation criticality.
    write(
        &root,
        "spec/FR-001.md",
        &criticality_doc("FR-001", "criticality: high\n", ""),
    );
    // No frontmatter value, obligation criticality P1.
    write(
        &root,
        "spec/FR-002.md",
        &criticality_doc("FR-002", "", "P1"),
    );
    write(&root, "src/lib.rs", "//! fixture\n");
    let report = report_over(&root, "obligations");
    let registry = Registry::load_module(&fixture_module("obligations")).expect("load");
    let model = registry.traceability().cloned().unwrap_or_default();
    let (obligations, _) = quire_rs::obligation::derive(
        &Spec::from_path(&root.join("spec")),
        &root.join("spec"),
        &model,
    );
    let by_doc = |d: &str| obligations.iter().find(|o| o.document == d).unwrap();
    assert_eq!(by_doc("FR-001.md").criticality, None);
    assert_eq!(by_doc("FR-002.md").criticality.as_deref(), Some("P1"));
    assert_eq!(entry(&report, "spec/FR-001.md")["criticality"], "high");
    assert!(entry(&report, "spec/FR-002.md")
        .as_object()
        .unwrap()
        .get("criticality")
        .is_none());
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-082-AC-8", "FR-082-AC-9")]
#[test]
fn fr082_matrix_is_deterministic_and_leaves_documents_untouched() {
    let root = tmpdir("fr082-determinism");
    write(
        &root,
        "spec/FR-001.md",
        &criticality_doc("FR-001", "criticality: low\n", ""),
    );
    write(&root, "spec/FR-002.md", &criticality_doc("FR-002", "", ""));
    write(&root, "src/lib.rs", "//! fixture\n");
    let before = (
        fs::read(root.join("spec/FR-001.md")).unwrap(),
        fs::read(root.join("spec/FR-002.md")).unwrap(),
    );
    let a = report_over(&root, "obligations");
    let b = report_over(&root, "obligations");
    assert_eq!(a.to_json(), b.to_json());
    let after = (
        fs::read(root.join("spec/FR-001.md")).unwrap(),
        fs::read(root.join("spec/FR-002.md")).unwrap(),
    );
    assert_eq!(before, after);
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-082-AC-2")]
#[test]
fn fr082_a_null_criticality_is_absent_like_a_missing_field() {
    let root = tmpdir("fr082-null");
    write(
        &root,
        "spec/FR-001.md",
        &criticality_doc("FR-001", "criticality:\n", ""),
    );
    write(
        &root,
        "spec/FR-002.md",
        &criticality_doc("FR-002", "criticality: ~\n", ""),
    );
    write(&root, "src/lib.rs", "//! fixture\n");
    let report = report_over(&root, "obligations");
    for doc in ["spec/FR-001.md", "spec/FR-002.md"] {
        assert!(entry(&report, doc)
            .as_object()
            .unwrap()
            .get("criticality")
            .is_none());
    }
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-082-AC-1", "FR-082-AC-2")]
#[test]
fn fr082_the_evidence_path_carries_criticality_too() {
    use quire_rs::evidence::BackingInput;
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};

    let root = tmpdir("fr082-evidence");
    write(
        &root,
        "spec/FR-001.md",
        &criticality_doc("FR-001", "criticality: high\n", ""),
    );
    write(&root, "spec/FR-002.md", &criticality_doc("FR-002", "", ""));
    let registry = Registry::load_module(&fixture_module("obligations")).unwrap();
    let model = registry.traceability().unwrap();
    let inventory = inventory(
        &root,
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    let spec = Spec::from_path(&root.join("spec"));
    let graph = sym_trace::SymbolGraph::default();
    let input = BackingInput {
        inventory: &inventory,
        claims: &[],
        results: &[],
    };
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &input,
        EvidenceCoverageMode::Strict,
    )
    .unwrap();
    assert_eq!(entry(&report, "spec/FR-001.md")["criticality"], "high");
    assert!(entry(&report, "spec/FR-002.md")
        .as_object()
        .unwrap()
        .get("criticality")
        .is_none());
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-078-AC-20", "FR-078-CON-2")]
#[test]
fn retained_coverage_and_trace_treat_untrusted_strings_as_data() {
    use quire_rs::evidence::{
        trace, ActResult, BackingInput, CauseCode, RecordClaim, RecordLocator, TraceQuery,
    };
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};

    let root = tmpdir("qualified-evidence-inert");
    write(
        &root,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n| FR-001-AC-1 | The retained result is current. | Inspection |\n",
    );
    let registry = Registry::load_module(&fixture_module("obligations")).unwrap();
    let model = registry.traceability().unwrap();
    let inventory = inventory(
        &root,
        model,
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    let target = inventory
        .entries()
        .next()
        .expect("selected target")
        .identity();
    let marker = root.join("must-not-execute");
    let untrusted = format!("$(touch {})", marker.display());
    let provenance = [untrusted.as_str()];
    let claims = [RecordClaim {
        target: target.into(),
        locator: RecordLocator {
            record: &untrusted,
            run: "https://127.0.0.1:9/no-service-call",
            entry: "malformed-retained-entry",
        },
        method: "UnknownMethod",
        actor: &untrusted,
        provenance: &provenance,
    }];
    let results = [ActResult {
        target: Some(target.into()),
        requested_target: "FR-001-AC-1",
        locator: Some(claims[0].locator),
        cause: CauseCode::Unevaluated,
        detail: &untrusted,
    }];
    let input = BackingInput {
        inventory: &inventory,
        claims: &claims,
        results: &results,
    };
    let before = fs::read(root.join("spec/FR-001.md")).unwrap();
    let spec = Spec::from_path(&root.join("spec"));
    let graph = sym_trace::SymbolGraph::default();
    let report = quire_rs::coverage::compute_with_evidence(
        &spec,
        &registry,
        &graph,
        &root,
        &input,
        EvidenceCoverageMode::Strict,
    )
    .expect("retained-input coverage is a read-only projection");

    let criterion = &report.coverage_matrix[0].criteria[0];
    assert!(criterion.record_binders.as_ref().unwrap().is_empty());
    assert!(report
        .evidence_results
        .as_ref()
        .unwrap()
        .iter()
        .any(|result| result.cause == CauseCode::Unevaluated && result.detail == untrusted));
    let traced = trace(&input, TraceQuery::Target(target.into()));
    assert!(
        traced.is_empty(),
        "unevaluated input cannot create a passing claim"
    );
    assert!(!marker.exists(), "retained text must never be executed");
    assert_eq!(before, fs::read(root.join("spec/FR-001.md")).unwrap());
    assert!(!root.join("published.json").exists());
    let _ = fs::remove_dir_all(&root);
}

/// One selected scope of authored criterion rows, with its native inventory.
struct Reconcile {
    root: PathBuf,
    registry: Registry,
    spec: Spec,
    inventory: quire_rs::obligation::inventory::SelectedInventory,
}

impl Reconcile {
    /// `rows` are `(id, method)` pairs of `spec/FR-001.md`; `matrix` rows are
    /// `(test case id, traced criterion, status)` rows of `spec/tests.md`.
    fn new(name: &str, rows: &[(&str, &str)], matrix: &[(&str, &str, &str)]) -> Self {
        use quire_rs::obligation::inventory::{inventory, InventoryOptions};
        let root = tmpdir(name);
        let criteria: String = rows
            .iter()
            .map(|(id, method)| format!("| {id} | The act shall pass. | {method} |\n"))
            .collect();
        write(
            &root,
            "spec/FR-001.md",
            &format!(
                "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n{criteria}"
            ),
        );
        if !matrix.is_empty() {
            let cases: String = matrix
                .iter()
                .map(|(id, traced, status)| format!("| {id} | {traced} | {status} |\n"))
                .collect();
            write(
                &root,
                "spec/tests.md",
                &format!(
                    "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n| ID | Traces To | Status |\n|---|---|---|\n{cases}"
                ),
            );
        }
        let registry = Registry::load_module(&fixture_module("iso-obligations")).unwrap();
        let inventory = inventory(
            &root,
            registry.traceability().unwrap(),
            &["acceptance-criterion"],
            InventoryOptions::default(),
        );
        let spec = Spec::from_path(&root.join("spec"));
        Self {
            root,
            registry,
            spec,
            inventory,
        }
    }

    fn target(&self, id: &str) -> quire_rs::evidence::EvidenceTarget<'_> {
        self.inventory
            .entries()
            .find(|entry| entry.obligation().id == id)
            .expect("selected criterion")
            .identity()
            .into()
    }

    fn report(
        &self,
        claims: &[quire_rs::evidence::RecordClaim<'_>],
        results: &[quire_rs::evidence::ActResult<'_>],
    ) -> CoverageReport {
        quire_rs::coverage::compute_with_evidence(
            &self.spec,
            &self.registry,
            &sym_trace::SymbolGraph::default(),
            &self.root,
            &quire_rs::evidence::BackingInput {
                inventory: &self.inventory,
                claims,
                results,
            },
            EvidenceCoverageMode::Strict,
        )
        .unwrap()
    }
}

impl Drop for Reconcile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const LOCATOR: quire_rs::evidence::RecordLocator<'static> = quire_rs::evidence::RecordLocator {
    record: "owner/record",
    run: "owner/run",
    entry: "owner/entry",
};

fn claim_of<'a>(
    target: quire_rs::evidence::EvidenceTarget<'a>,
    method: &'a str,
) -> quire_rs::evidence::RecordClaim<'a> {
    quire_rs::evidence::RecordClaim {
        target,
        locator: LOCATOR,
        method,
        actor: "owner/actor",
        provenance: &["owner/qualification"],
    }
}

fn result_of(
    target: quire_rs::evidence::EvidenceTarget<'_>,
    cause: quire_rs::evidence::CauseCode,
) -> quire_rs::evidence::ActResult<'_> {
    quire_rs::evidence::ActResult {
        target: Some(target),
        requested_target: "FR-001-AC-1",
        locator: None,
        cause,
        detail: "owner premise detail",
    }
}

fn criterion<'r>(
    report: &'r CoverageReport,
    id: &str,
) -> &'r quire_rs::coverage::CoverageMatrixCriterion {
    report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .find(|criterion| criterion.id == id)
        .expect("reported criterion")
}

fn unbacked_ids(report: &CoverageReport) -> Vec<&str> {
    report
        .unbacked_rows
        .iter()
        .filter_map(|row| row.row_id.as_deref())
        .collect()
}

fn causes_of(report: &CoverageReport) -> Vec<quire_rs::evidence::CauseCode> {
    report
        .evidence_results
        .iter()
        .flatten()
        .map(|result| result.cause)
        .collect()
}

fn strict(
    report: &CoverageReport,
    waivers: quire_rs::evidence::WaiverPolicy,
) -> Result<(), quire_rs::evidence::StrictRejection> {
    quire_rs::evidence::strict_decision(report, &[], waivers)
}

const REJECT: quire_rs::evidence::WaiverPolicy = quire_rs::evidence::WaiverPolicy::Reject;
const ACCEPT: quire_rs::evidence::WaiverPolicy = quire_rs::evidence::WaiverPolicy::Accept;

#[trace("FR-078-AC-1")]
#[test]
fn an_inspection_claim_backs_exactly_its_criterion_and_retains_its_provenance() {
    let scope = Reconcile::new(
        "ac1",
        &[("FR-001-AC-1", "Inspection"), ("FR-001-AC-2", "Inspection")],
        &[],
    );
    let claims = [claim_of(scope.target("FR-001-AC-1"), "Inspection")];
    let report = scope.report(&claims, &[]);

    let backed = criterion(&report, "FR-001-AC-1");
    assert_eq!(backed.status, CoverageMatrixStatus::QualifiedRecord);
    assert!(
        backed.binders.is_empty(),
        "no source symbol is manufactured"
    );
    let binder = &backed.record_binders.as_ref().unwrap()[0];
    assert_eq!(binder.locator.record, "owner/record");
    assert_eq!(binder.locator.run, "owner/run");
    assert_eq!(binder.locator.entry, "owner/entry");
    assert_eq!(binder.method, "Inspection");
    assert_eq!(binder.actor, "owner/actor");
    assert_eq!(binder.provenance, ["owner/qualification"]);
    assert_eq!(
        criterion(&report, "FR-001-AC-2").status,
        CoverageMatrixStatus::MethodWithoutSymbol
    );
    assert_eq!(unbacked_ids(&report), ["FR-001-AC-2"]);
}

#[trace("FR-078-AC-2")]
#[test]
fn an_analysis_claim_keeps_its_method_and_a_mismatched_method_grants_nothing() {
    use quire_rs::evidence::CauseCode;
    let scope = Reconcile::new("ac2", &[("FR-001-AC-1", "Analysis")], &[]);
    let target = scope.target("FR-001-AC-1");

    let qualified = [claim_of(target, "Analysis")];
    let report = scope.report(&qualified, &[]);
    assert_eq!(
        criterion(&report, "FR-001-AC-1")
            .record_binders
            .as_ref()
            .unwrap()[0]
            .method,
        "Analysis"
    );
    assert!(strict(&report, REJECT).is_ok());

    let relabeled = [claim_of(target, "Test")];
    let report = scope.report(&relabeled, &[]);
    assert_eq!(causes_of(&report), [CauseCode::QualificationRejected]);
    assert_eq!(unbacked_ids(&report), ["FR-001-AC-1"]);
    assert!(strict(&report, REJECT).is_err());

    let one_lane = [result_of(target, CauseCode::Absent)];
    let report = scope.report(&[], &one_lane);
    assert_eq!(causes_of(&report), [CauseCode::Absent]);
    assert_eq!(unbacked_ids(&report), ["FR-001-AC-1"]);
}

#[trace("FR-078-AC-3")]
#[test]
fn a_gate_claim_binds_only_the_named_gate_target() {
    use quire_rs::evidence::{declared_target, CauseCode, EvidenceTarget};
    let scope = Reconcile::new(
        "ac3",
        &[("FR-001-AC-1", "Test")],
        &[
            ("TC-001", "FR-001-AC-1", "🚧"),
            ("TC-002", "FR-001-AC-1", "🚧"),
        ],
    );
    let gate: EvidenceTarget<'_> = declared_target(
        &scope.inventory,
        &scope.spec,
        "test-case",
        "spec/tests.md",
        "TC-001",
    )
    .unwrap()
    .into();
    let claims = [claim_of(gate, "Test")];
    let report = scope.report(&claims, &[]);
    assert_eq!(unbacked_ids(&report), ["TC-002", "FR-001-AC-1"]);
    assert_eq!(report.record_binders.as_ref().unwrap().len(), 1);
    assert!(
        criterion(&report, "FR-001-AC-1")
            .record_binders
            .as_ref()
            .unwrap()
            .is_empty(),
        "a gate receipt does not discharge the criterion it traces to"
    );

    for cause in [
        CauseCode::Failed,
        CauseCode::WrongRevision,
        CauseCode::QualificationRejected,
    ] {
        let results = [result_of(gate, cause)];
        let report = scope.report(&[], &results);
        assert_eq!(causes_of(&report), [cause]);
        assert_eq!(
            unbacked_ids(&report),
            ["TC-001", "TC-002", "FR-001-AC-1"],
            "{cause:?}"
        );
        assert!(strict(&report, REJECT).is_err());
    }
}

#[trace("FR-078-AC-4")]
#[test]
fn a_compile_fail_claim_keeps_its_method_and_unrun_outcomes_stay_non_passing() {
    use quire_rs::evidence::CauseCode;
    let scope = Reconcile::new("ac4", &[("FR-001-AC-1", "compile-time-check")], &[]);
    let target = scope.target("FR-001-AC-1");
    let claims = [claim_of(target, "compile-time-check")];
    let report = scope.report(&claims, &[]);
    let backed = criterion(&report, "FR-001-AC-1");
    assert_eq!(backed.status, CoverageMatrixStatus::QualifiedRecord);
    assert_eq!(
        backed.record_binders.as_ref().unwrap()[0].method,
        "compile-time-check"
    );
    assert!(backed.binders.is_empty());

    for cause in [
        CauseCode::Skipped,
        CauseCode::Absent,
        CauseCode::Failed,
        CauseCode::Errored,
    ] {
        let results = [result_of(target, cause)];
        let report = scope.report(&[], &results);
        assert_eq!(causes_of(&report), [cause]);
        assert_eq!(unbacked_ids(&report), ["FR-001-AC-1"]);
        assert_eq!(report.totals.backed, 0);
        assert!(strict(&report, REJECT).is_err());
    }
}

#[trace("FR-078-AC-7")]
#[test]
fn a_projected_premise_refusal_adds_no_backing_and_refuses_a_contradicting_claim() {
    use quire_rs::evidence::{ActResult, CauseCode};
    let scope = Reconcile::new("ac7", &[("FR-001-AC-1", "Test")], &[]);
    let target = scope.target("FR-001-AC-1");
    for cause in [
        CauseCode::Unevaluated,
        CauseCode::QualificationRejected,
        CauseCode::WrongRevision,
        CauseCode::SelectionMismatch,
    ] {
        let results = [ActResult {
            locator: Some(LOCATOR),
            ..result_of(target, cause)
        }];
        let report = scope.report(&[], &results);
        assert_eq!(causes_of(&report), [cause]);
        assert_eq!(unbacked_ids(&report), ["FR-001-AC-1"]);
        let rejection = strict(&report, REJECT).unwrap_err();
        assert_eq!(rejection.evidence[0].detail, "owner premise detail");

        let claims = [claim_of(target, "Test")];
        let report = scope.report(&claims, &results);
        assert!(report.record_binders.as_ref().unwrap().is_empty());
        let mut expected = vec![cause, CauseCode::RecordConflict];
        expected.sort();
        let mut actual = causes_of(&report);
        actual.sort();
        assert_eq!(actual, expected);
    }
}

#[trace("FR-078-AC-8")]
#[test]
fn a_waived_act_is_never_a_pass_and_only_an_accepting_policy_passes_it() {
    use quire_rs::evidence::{CauseCode, StrictCause};
    let scope = Reconcile::new("ac8", &[("FR-001-AC-1", "Inspection")], &[]);
    let waived = [result_of(scope.target("FR-001-AC-1"), CauseCode::Waived)];
    let report = scope.report(&[], &waived);

    assert_eq!(causes_of(&report), [CauseCode::Waived]);
    assert_eq!(CauseCode::Waived.as_str(), "waived");
    assert_eq!(report.totals.backed, 0);
    assert!(report.record_binders.as_ref().unwrap().is_empty());
    assert_eq!(
        criterion(&report, "FR-001-AC-1").status,
        CoverageMatrixStatus::MethodWithoutSymbol
    );
    assert_eq!(unbacked_ids(&report), ["FR-001-AC-1"]);
    assert!(report.unbacked_rows[0].waived);

    let rejection = strict(&report, REJECT).unwrap_err();
    assert_eq!(rejection.evidence[0].cause, CauseCode::Waived);
    assert_eq!(rejection.inherited, [StrictCause::UnbackedRows]);
    assert_eq!(strict(&report, ACCEPT), Ok(()));
}

#[trace("FR-078-AC-8")]
#[test]
fn an_accepted_waiver_covers_only_its_exact_target_and_only_the_waived_cause() {
    use quire_rs::evidence::{CauseCode, StrictCause};
    let scope = Reconcile::new(
        "ac8-scope",
        &[("FR-001-AC-1", "Inspection"), ("FR-001-AC-2", "Inspection")],
        &[],
    );
    let target = scope.target("FR-001-AC-1");

    // A sibling's missing evidence still rejects.
    let waived = [result_of(target, CauseCode::Waived)];
    let report = scope.report(&[], &waived);
    let rejection = strict(&report, ACCEPT).unwrap_err();
    assert!(rejection.evidence.is_empty());
    assert_eq!(rejection.inherited, [StrictCause::UnbackedRows]);

    // Another cause on the waived target still rejects.
    let sibling = [claim_of(scope.target("FR-001-AC-2"), "Inspection")];
    let mixed = [
        result_of(target, CauseCode::Waived),
        result_of(target, CauseCode::Failed),
    ];
    let report = scope.report(&sibling, &mixed);
    let rejection = strict(&report, ACCEPT).unwrap_err();
    assert_eq!(rejection.evidence.len(), 1);
    assert_eq!(rejection.evidence[0].cause, CauseCode::Failed);

    // With the sibling backed, the waiver alone passes an accepting run.
    let report = scope.report(&sibling, &waived);
    assert_eq!(strict(&report, ACCEPT), Ok(()));
    assert!(strict(&report, REJECT).is_err());
}

#[trace("FR-078-AC-8")]
#[test]
fn an_accepted_waiver_does_not_excuse_a_row_that_claims_completion() {
    use quire_rs::evidence::{declared_target, CauseCode, EvidenceTarget, StrictCause};
    let scope = Reconcile::new(
        "ac8-lie",
        &[("FR-001-AC-1", "Test")],
        &[("TC-001", "FR-001-AC-1", "✅")],
    );
    let case: EvidenceTarget<'_> = declared_target(
        &scope.inventory,
        &scope.spec,
        "test-case",
        "spec/tests.md",
        "TC-001",
    )
    .unwrap()
    .into();
    let waived = [
        result_of(scope.target("FR-001-AC-1"), CauseCode::Waived),
        result_of(case, CauseCode::Waived),
    ];
    let report = scope.report(&[], &waived);
    assert!(report.unbacked_rows.iter().all(|row| row.waived));
    assert_eq!(
        strict(&report, ACCEPT).unwrap_err().inherited,
        [StrictCause::ContradictedStatus]
    );
}

#[trace("FR-078-AC-8", "FR-078-AC-9")]
#[test]
fn a_waiver_naming_no_selected_target_is_refused_under_either_policy() {
    use quire_rs::evidence::{ActResult, CauseCode};
    let scope = Reconcile::new("ac8-foreign", &[("FR-001-AC-1", "Test")], &[]);
    let foreign = Reconcile::new("ac8-other", &[("FR-001-AC-9", "Test")], &[]);
    let claims = [claim_of(scope.target("FR-001-AC-1"), "Test")];
    for (target, expected) in [
        (None, CauseCode::InvalidTarget),
        (
            Some(foreign.target("FR-001-AC-9")),
            CauseCode::SelectionMismatch,
        ),
    ] {
        let waived = [ActResult {
            target,
            requested_target: "FR-001-AC-9",
            locator: None,
            cause: CauseCode::Waived,
            detail: "approval-ref",
        }];
        let report = scope.report(&claims, &waived);
        assert_eq!(causes_of(&report), [expected]);
        let rejection = strict(&report, ACCEPT).unwrap_err();
        assert_eq!(rejection.evidence[0].cause, expected);
        assert!(rejection.evidence[0].detail.ends_with("approval-ref"));
    }
}

#[trace("FR-078-AC-11")]
#[test]
fn a_newer_failed_result_keeps_an_older_claim_revoked_in_either_order() {
    use quire_rs::evidence::{ActResult, CauseCode, RecordLocator};
    let scope = Reconcile::new("ac11", &[("FR-001-AC-1", "Test")], &[]);
    let target = scope.target("FR-001-AC-1");
    let older = claim_of(target, "Test");
    let newer = RecordLocator {
        record: "owner/record",
        run: "owner/newer-run",
        entry: "owner/entry",
    };
    let mut results = [
        ActResult {
            locator: Some(LOCATOR),
            ..result_of(target, CauseCode::Stale)
        },
        ActResult {
            locator: Some(newer),
            ..result_of(target, CauseCode::Failed)
        },
    ];
    let first = scope.report(&[older], &results);
    results.reverse();
    let second = scope.report(&[older], &results);

    assert_eq!(first.to_json(), second.to_json());
    assert!(first.record_binders.as_ref().unwrap().is_empty());
    assert_eq!(unbacked_ids(&first), ["FR-001-AC-1"]);
    for cause in [CauseCode::Stale, CauseCode::Failed] {
        assert!(causes_of(&first).contains(&cause), "{cause:?}");
    }
}

#[trace("FR-078-AC-19")]
#[test]
fn unknown_or_incompatible_methods_and_owner_refusals_never_infer_a_pass() {
    use quire_rs::evidence::CauseCode;
    let scope = Reconcile::new("ac19", &[("FR-001-AC-1", "Inspection")], &[]);
    let target = scope.target("FR-001-AC-1");
    for method in ["Test", "NotAMethod", ""] {
        let claims = [claim_of(target, method)];
        let report = scope.report(&claims, &[]);
        assert_eq!(causes_of(&report), [CauseCode::QualificationRejected]);
        assert_eq!(unbacked_ids(&report), ["FR-001-AC-1"], "{method:?}");
        assert!(strict(&report, ACCEPT).is_err());
    }
    // A criterion that declares no method cannot be claimed under any.
    let blank = Reconcile::new("ac19-blank", &[("FR-001-AC-1", "")], &[]);
    let claims = [claim_of(blank.target("FR-001-AC-1"), "Test")];
    let report = blank.report(&claims, &[]);
    assert_eq!(causes_of(&report), [CauseCode::QualificationRejected]);

    // The bridge's refusal for a missing catalog or unsupported version.
    for cause in [CauseCode::Unevaluated, CauseCode::QualificationRejected] {
        let results = [result_of(target, cause)];
        let report = scope.report(&[], &results);
        assert_eq!(causes_of(&report), [cause]);
        assert_eq!(report.totals.backed, 0);
        assert!(strict(&report, ACCEPT).is_err());
    }
}

#[trace("FR-078-AC-18")]
#[test]
fn source_free_boundaries_change_only_their_own_rows_before_and_after() {
    use quire_rs::evidence::CauseCode;
    let cases: Vec<BackingComponentCase> = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/qualified-evidence-cases.json"
    ))
    .unwrap();
    let rows: Vec<(&str, &str)> = cases
        .iter()
        .map(|case| (case.id.as_str(), case.method.as_str()))
        .collect();
    let scope = Reconcile::new("ac18", &rows, &[]);
    let ids: Vec<&str> = rows.iter().map(|(id, _)| *id).collect();
    for (index, (id, method)) in rows.iter().enumerate() {
        let absent = [result_of(scope.target(id), CauseCode::Absent)];
        let before = scope.report(&[], &absent);
        assert!(strict(&before, REJECT).is_err());
        assert_eq!(before.totals.backed, 0);

        let claims = [claim_of(scope.target(id), method)];
        let after = scope.report(&claims, &[]);
        assert_eq!(after.totals.backed, 1, "{id}");
        let mut remaining = ids.clone();
        remaining.remove(index);
        let mut actual = unbacked_ids(&after);
        actual.sort_unstable();
        remaining.sort_unstable();
        assert_eq!(actual, remaining, "{id} changes only its own row");
        assert_eq!(
            criterion(&after, id).status,
            CoverageMatrixStatus::QualifiedRecord
        );
        for other in ids.iter().filter(|other| *other != id) {
            assert_eq!(
                criterion(&after, other).status,
                criterion(&before, other).status
            );
        }
        // Three siblings remain unbacked, so the run is still not green.
        assert!(strict(&after, REJECT).is_err());
    }
    let claims: Vec<_> = rows
        .iter()
        .map(|(id, method)| quire_rs::evidence::RecordClaim {
            locator: quire_rs::evidence::RecordLocator {
                entry: id,
                ..LOCATOR
            },
            ..claim_of(scope.target(id), method)
        })
        .collect();
    let all = scope.report(&claims, &[]);
    assert!(all.unbacked_rows.is_empty());
    assert!(all.no_symbol_rows.is_empty());
    assert_eq!(strict(&all, REJECT), Ok(()));
}

#[trace("FR-078-AC-11", "FR-078-AC-8")]
#[test]
fn a_claim_beside_a_non_passing_result_for_its_target_is_refused_at_any_locator() {
    use quire_rs::evidence::{ActResult, CauseCode, RecordLocator};
    let scope = Reconcile::new("any-locator", &[("FR-001-AC-1", "Test")], &[]);
    let target = scope.target("FR-001-AC-1");
    let claims = [claim_of(target, "Test")];
    let elsewhere = RecordLocator {
        record: "owner/record",
        run: "owner/newer-run",
        entry: "owner/entry",
    };
    for cause in CauseCode::all()
        .iter()
        .copied()
        .filter(|cause| *cause != CauseCode::Waived)
    {
        for locator in [Some(elsewhere), None] {
            let results = [ActResult {
                locator,
                ..result_of(target, cause)
            }];
            let report = scope.report(&claims, &results);
            assert!(
                report.record_binders.as_ref().unwrap().is_empty(),
                "{cause:?}"
            );
            assert_eq!(
                criterion(&report, "FR-001-AC-1").status,
                CoverageMatrixStatus::Untagged
            );
            assert_eq!(report.totals.backed, 0);
            assert!(causes_of(&report).contains(&CauseCode::RecordConflict));
            assert!(causes_of(&report).contains(&cause));
        }
    }

    // A waiver of another act does not contradict the passing claim; one on
    // the claim's own record entry does.
    for (locator, backed) in [(Some(elsewhere), 1), (None, 1), (Some(LOCATOR), 0)] {
        let results = [ActResult {
            locator,
            ..result_of(target, CauseCode::Waived)
        }];
        let report = scope.report(&claims, &results);
        assert_eq!(report.record_binders.as_ref().unwrap().len(), backed);
    }
}

#[trace("FR-078-AC-8")]
#[test]
fn waiving_a_criterion_does_not_waive_the_test_case_row_that_traces_it() {
    use quire_rs::evidence::{CauseCode, StrictCause};
    let scope = Reconcile::new(
        "ac8-tracing-row",
        &[("FR-001-AC-1", "Test")],
        &[("TC-001", "FR-001-AC-1", "🚧")],
    );
    let waived = [result_of(scope.target("FR-001-AC-1"), CauseCode::Waived)];
    let report = scope.report(&[], &waived);

    let marked: Vec<_> = report
        .unbacked_rows
        .iter()
        .map(|row| (row.row_id.as_deref().unwrap(), row.waived))
        .collect();
    assert_eq!(marked, [("TC-001", false), ("FR-001-AC-1", true)]);
    assert_eq!(
        strict(&report, ACCEPT).unwrap_err().inherited,
        [StrictCause::UnbackedRows]
    );
}

#[trace("FR-050-AC-66", "FR-078-AC-8")]
#[test]
fn a_waived_row_is_not_counted_as_strict_exempt() {
    use quire_rs::evidence::CauseCode;
    let scope = Reconcile::new("ac66-waived", &[("FR-001-AC-1", "Test")], &[]);
    let waived = [result_of(scope.target("FR-001-AC-1"), CauseCode::Waived)];
    let report = scope.report(&[], &waived);

    assert!(report.unbacked_rows[0].waived);
    assert!(!report.unbacked_rows[0].strict_exempt);
    assert_eq!(report.strict_exempt_unbacked(), 0);
    assert_eq!(report.totals.strict_exempt_unbacked, 0);
    assert_eq!(report.non_exempt_unbacked(), 1);
}

#[trace("FR-078-AC-8", "FR-078-AC-9")]
#[test]
fn a_declared_target_covers_a_row_only_when_its_declaration_reads_that_id() {
    use quire_rs::evidence::{declared_target, CauseCode, EvidenceTarget};
    use quire_rs::obligation::inventory::{inventory, InventoryOptions};
    let mut scope = Reconcile::new("row-declaration", &[("FR-001-AC-1", "Test")], &[]);
    // A second declaration reads another column of the same table.
    write(
        &scope.root,
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n| ID | Alias | Traces To | Status |\n|---|---|---|---|\n| TC-001 | TC-001 | FR-001-AC-1 | 🚧 |\n",
    );
    let anchor = "  - name: test-case\n    archetype: TestMatrix\n    section: Test Cases\n    id_column: ID\n";
    let manifest =
        fs::read_to_string(fixture_module("iso-obligations").join("manifest.yaml")).unwrap();
    assert!(manifest.contains(anchor));
    write(
        &scope.root,
        "module/manifest.yaml",
        &manifest.replace(
            anchor,
            &format!("{anchor}  - name: test-alias\n    archetype: TestMatrix\n    section: Test Cases\n    id_column: Alias\n"),
        ),
    );
    scope.registry = Registry::load_module(&scope.root.join("module")).unwrap();
    scope.inventory = inventory(
        &scope.root,
        scope.registry.traceability().unwrap(),
        &["acceptance-criterion"],
        InventoryOptions::default(),
    );
    scope.spec = Spec::from_path(&scope.root.join("spec"));

    let target = |declaration: &str| -> EvidenceTarget<'_> {
        declared_target(
            &scope.inventory,
            &scope.spec,
            declaration,
            "spec/tests.md",
            "TC-001",
        )
        .unwrap()
        .into()
    };
    let row = |report: &CoverageReport| {
        report
            .unbacked_rows
            .iter()
            .find(|row| row.row_id.as_deref() == Some("TC-001"))
            .map(|row| row.waived)
    };

    let claims = [claim_of(target("test-case"), "Test")];
    assert_eq!(
        row(&scope.report(&claims, &[])),
        None,
        "the row's own declaration"
    );
    let claims = [claim_of(target("test-alias"), "Test")];
    assert_eq!(row(&scope.report(&claims, &[])), Some(false));

    let waived = [result_of(target("test-case"), CauseCode::Waived)];
    assert_eq!(row(&scope.report(&[], &waived)), Some(true));
    let waived = [result_of(target("test-alias"), CauseCode::Waived)];
    assert_eq!(row(&scope.report(&[], &waived)), Some(false));
}

/// An NFR with one criterion and one metric row, and an inspection record.
const INSPECTED_MODULE: &str = "\
name: inspected
version: 0.1.0
artifact_types:
- name: NFR
- name: Inspections
traceability:
  trace_targets:
  - name: acceptance-criterion
    archetype: NFR
    section: Acceptance Criteria
    id_column: ID
  document_references:
  - name: inspection-obligation
    archetype: Inspections
    section: Inspections
    column: Obligation
    row_id_column: ID
    pattern: '((?:NFR)-\\d+(?:-[A-Z]+-\\d+)?)'
    targets: [acceptance-criterion]
  obligations:
  - name: acceptance-criterion
    target: acceptance-criterion
    statement_column: Criteria
    method_column: Verification
  - name: nfr-metric
    archetype: NFR
    section: Measurement and Evaluation
    id_format: \"{document}-M-{row}\"
    statement_column: Metric
    method_column: Method
";

fn inspected(rows: &str) -> (PathBuf, CoverageReport) {
    let root = tmpdir("inspected");
    write(&root, "module/manifest.yaml", INSPECTED_MODULE);
    write(
        &root,
        "spec/NFR-012.md",
        "---\nid: NFR-012\ntype: NFR\ntitle: Some NFR\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n\
         | NFR-012-AC-1 | Some criterion. | Demonstration |\n\n\
         ## Measurement and Evaluation\n\n\
         | Metric | Method |\n|--------|--------|\n\
         | Some metric holds. | Demonstration |\n",
    );
    write(
        &root,
        "spec/inspections.md",
        &format!(
            "---\nid: INS-001\ntype: Inspections\ntitle: Record\n---\n\n## Inspections\n\n\
             | ID | Obligation | Who | Commit | Verdict |\n|----|----|----|----|----|\n{rows}"
        ),
    );
    let registry = Registry::load_module(&root.join("module")).expect("load module");
    let spec = Spec::from_path(&root.join("spec"));
    let model = registry.traceability().cloned().unwrap_or_default();
    let graph = sym_trace::bind(&extract_tree(&root.join("src")), &model);
    let report = compute(&spec, &registry, &graph, &root).expect("model declared");
    (root, report)
}

fn statuses(report: &CoverageReport) -> Vec<(&str, CoverageMatrixStatus)> {
    report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .map(|criterion| (criterion.id.as_str(), criterion.status))
        .collect()
}

#[trace("FR-050-AC-85")]
#[test]
fn a_passing_inspection_row_is_a_record_and_not_backing() {
    use CoverageMatrixStatus::{InspectionRecord, Untagged};
    let (root, report) = inspected(
        "| INSP-1 | NFR-012-AC-1 | a | abc | Pass |\n| INSP-2 | NFR-012-M-1 | a | abc | Pass |\n",
    );
    assert_eq!(
        statuses(&report),
        [
            ("NFR-012-AC-1", InspectionRecord),
            ("NFR-012-M-1", InspectionRecord)
        ]
    );
    let unbacked = report.unbacked_rows.len();
    let _ = fs::remove_dir_all(&root);

    let (root, report) = inspected(
        "| INSP-1 | NFR-012-AC-1 | a | abc | Fail |\n| INSP-2 | NFR-012-M-1 | a | abc | Waived |\n",
    );
    assert_eq!(
        statuses(&report),
        [("NFR-012-AC-1", Untagged), ("NFR-012-M-1", Untagged)]
    );
    assert_eq!(report.unbacked_rows.len(), unbacked);
    let _ = fs::remove_dir_all(&root);

    // A `Fail` row excludes in either order; a `Waived` row does not.
    for (rows, expected) in [
        (["Pass", "Fail"], Untagged),
        (["Fail", "Pass"], Untagged),
        (["Pass", "Waived"], InspectionRecord),
    ] {
        let (root, report) = inspected(&format!(
            "| INSP-1 | NFR-012-AC-1 | a | abc | {} |\n\
             | INSP-2 | NFR-012-AC-1 | a | abc | {} |\n",
            rows[0], rows[1]
        ));
        assert_eq!(statuses(&report)[0].1, expected, "{rows:?}");
        let _ = fs::remove_dir_all(&root);
    }

    // Another repository's criterion is not this one.
    let (root, report) = inspected("| INSP-1 | other-repo/NFR-012-AC-1 | a | abc | Pass |\n");
    assert_eq!(statuses(&report)[0].1, Untagged);
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-049-AC-36")]
#[test]
fn a_reference_to_a_metric_row_is_not_dangling() {
    let (root, _) = inspected(
        "| INSP-1 | NFR-012-M-1 | a | abc | Pass |\n| INSP-2 | NFR-012-M-7 | a | abc | Pass |\n",
    );
    let registry = Registry::load_module(&root.join("module")).expect("load module");
    let report = quire_rs::validate_bundle_at(
        &root.join("spec"),
        &registry,
        quire_rs::BundlePosture::Strict,
    );
    let dangling: Vec<&str> = report
        .errors
        .iter()
        .filter(|finding| finding.reason == "dangling-trace-reference")
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(dangling.len(), 1, "{dangling:?}");
    assert!(dangling[0].contains("NFR-012-M-7"), "{dangling:?}");

    // A declaration that reads test cases alone resolves neither an id another
    // target mints nor a metric row of a document it does not read.
    let narrow = INSPECTED_MODULE
        .replace("- name: NFR\n", "- name: NFR\n- name: TestMatrix\n")
        .replace(
            "  document_references:\n",
            "  - name: test-case\n    archetype: TestMatrix\n    section: Test Cases\n    \
             id_column: ID\n  document_references:\n",
        )
        .replace(
            "targets: [acceptance-criterion]\n",
            "targets: [test-case]\n",
        );
    write(&root, "narrow/manifest.yaml", &narrow);
    write(
        &root,
        "spec/inspections.md",
        "---\nid: INS-001\ntype: Inspections\ntitle: Record\n---\n\n## Inspections\n\n\
         | ID | Obligation | Who | Commit | Verdict |\n|----|----|----|----|----|\n\
         | INSP-1 | NFR-012-M-1 | a | abc | Pass |\n| INSP-2 | NFR-012-AC-1 | a | abc | Pass |\n",
    );
    let registry = Registry::load_module(&root.join("narrow")).expect("load module");
    let report = quire_rs::validate_bundle_at(
        &root.join("spec"),
        &registry,
        quire_rs::BundlePosture::Strict,
    );
    let dangling = report
        .errors
        .iter()
        .filter(|finding| finding.reason == "dangling-trace-reference")
        .count();
    assert_eq!(dangling, 2, "{:?}", report.errors);
    let _ = fs::remove_dir_all(&root);
}

fn criterion_status(report: &CoverageReport, id: &str) -> CoverageMatrixStatus {
    report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .find(|criterion| criterion.id == id)
        .unwrap_or_else(|| panic!("no criterion {id}: {:?}", report.coverage_matrix))
        .status
}

fn criteria_fr(id: &str, heading: &str, rows: usize) -> String {
    let rows: String = (1..=rows)
        .map(|n| format!("| {id}-AC-{n} | It holds. | Test |\n"))
        .collect();
    format!(
        "---\nid: {id}\ntype: FR\ntitle: A requirement\n---\n\n## {heading}\n\n\
         | ID | Criteria | Verification |\n|----|----------|--------------|\n{rows}"
    )
}

fn strict(report: &CoverageReport) -> bool {
    quire_rs::evidence::strict_decision(report, &[], quire_rs::evidence::WaiverPolicy::Reject)
        .is_ok()
}

#[trace("FR-050-AC-87", "FR-051-AC-27")]
// An ignored test and a test compiled out by `cfg(any())` back nothing, so the
// strict verdict fails; the same criteria with a test that runs pass it.
#[test]
fn a_test_that_cannot_run_backs_no_criterion() {
    let root = tmpdir("cannot-run");
    write(
        &root,
        "spec/FR-001.md",
        &criteria_fr("FR-001", "Acceptance Criteria", 2),
    );
    write(
        &root,
        "src/lib.rs",
        "#[ignore]\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn ignored() {}\n\n\
         #[cfg(any())]\nmod never {\n    #[trace(\"FR-001-AC-2\")]\n    #[test]\n    fn compiled_out() {}\n}\n",
    );
    let report = report_over(&root, "iso-obligations");
    for id in ["FR-001-AC-1", "FR-001-AC-2"] {
        assert_eq!(
            criterion_status(&report, id),
            CoverageMatrixStatus::TaggedByIgnoredTest,
            "{id}"
        );
    }
    assert_eq!((report.totals.backed, report.totals.total), (0, 2));
    assert_eq!(report.unbacked_rows.len(), 2, "{:?}", report.unbacked_rows);
    assert!(!strict(&report));

    write(
        &root,
        "src/runs.rs",
        "#[trace(\"FR-001-AC-1\", \"FR-001-AC-2\")]\n#[test]\nfn runs() {}\n",
    );
    let report = report_over(&root, "iso-obligations");
    assert_eq!((report.totals.backed, report.totals.total), (2, 2));
    assert_eq!(
        criterion_status(&report, "FR-001-AC-1"),
        CoverageMatrixStatus::Tagged
    );
    assert!(strict(&report), "{:?}", report.unbacked_rows);

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-49", "FR-051-AC-113")]
// A test behind a feature, whether by its own attribute, its file's inner
// attribute, a `proptest!` block or the `mod` declaration that brings its file
// in, is reported as gated and still backs. `cfg(test)` gates nothing.
#[test]
fn a_feature_gated_test_is_reported_as_gated_and_backs() {
    let root = tmpdir("gated");
    write(
        &root,
        "spec/FR-001.md",
        &criteria_fr("FR-001", "Acceptance Criteria", 6),
    );
    write(
        &root,
        "src/lib.rs",
        "#[cfg(feature = \"extra\")]\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn own() {}\n\n\
         #[cfg(feature = \"extra\")]\nmod outer;\n\n\
         #[cfg(test)]\nmod plain {\n    #[trace(\"FR-001-AC-4\")]\n    #[test]\n    fn runs() {}\n}\n\n\
         #[cfg(unix)]\nproptest! {\n    #[trace(\"FR-001-AC-5\")]\n    #[test]\n    fn property(x in 0..1) {}\n}\n\n\
         #[cfg(any())]\n#[path = \"elsewhere/dead.rs\"]\nmod dead;\n",
    );
    write(&root, "src/outer.rs", "mod inner;\n");
    write(
        &root,
        "src/outer/inner.rs",
        "#[trace(\"FR-001-AC-2\")]\n#[test]\nfn through_two_declarations() {}\n",
    );
    write(
        &root,
        "src/file.rs",
        "#![cfg(target_os = \"linux\")]\n\n#[trace(\"FR-001-AC-3\")]\n#[test]\nfn whole_file() {}\n",
    );
    write(
        &root,
        "src/elsewhere/dead.rs",
        "#[trace(\"FR-001-AC-6\")]\n#[test]\nfn never_compiled() {}\n",
    );
    let report = report_over(&root, "iso-obligations");
    for id in ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3", "FR-001-AC-5"] {
        assert_eq!(
            criterion_status(&report, id),
            CoverageMatrixStatus::TaggedByGatedTest,
            "{id}"
        );
    }
    assert_eq!(
        criterion_status(&report, "FR-001-AC-4"),
        CoverageMatrixStatus::Tagged
    );
    assert_eq!(
        criterion_status(&report, "FR-001-AC-6"),
        CoverageMatrixStatus::TaggedByIgnoredTest
    );
    assert_eq!((report.totals.backed, report.totals.total), (5, 6));

    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-050-AC-88")]
// A misspelled criteria heading drops the requirement's rows: the report names
// the document as unread and the strict verdict fails. The same tree with the
// heading spelled right has nothing unread.
#[test]
fn a_requirement_whose_criteria_were_not_read_fails_strict() {
    let root = tmpdir("criteria-not-read");
    write(
        &root,
        "spec/FR-001.md",
        &criteria_fr("FR-001", "Acceptance Criteria", 1),
    );
    write(
        &root,
        "spec/FR-002.md",
        &criteria_fr("FR-002", "Acceptance Criterias", 1),
    );
    write(
        &root,
        "src/lib.rs",
        "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn runs() {}\n",
    );
    let report = report_over(&root, "iso-obligations");
    let unread: Vec<(&str, &str)> = report
        .unread_documents
        .iter()
        .map(|unread| (unread.path.as_str(), unread.reason.as_str()))
        .collect();
    assert_eq!(unread, [("spec/FR-002.md", "criteria-not-read")]);
    assert!(!strict(&report));
    assert!(report.require_all_read().is_err());

    write(
        &root,
        "spec/FR-002.md",
        &criteria_fr("FR-002", "Acceptance Criteria", 1),
    );
    write(
        &root,
        "src/more.rs",
        "#[trace(\"FR-002-AC-1\")]\n#[test]\nfn runs_too() {}\n",
    );
    let report = report_over(&root, "iso-obligations");
    assert!(
        report.unread_documents.is_empty(),
        "{:?}",
        report.unread_documents
    );
    assert!(strict(&report), "{:?}", report.unbacked_rows);

    let _ = fs::remove_dir_all(&root);
}
