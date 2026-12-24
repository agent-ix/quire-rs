//! FR-051-AC-94, AC-95 — JavaScript, `.mts` and `.cts` source, through the
//! public extraction, binding, coverage and trace-query entry points.

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::coverage::{compute, CoverageMatrixStatus};
use quire_rs::symbols::trace::bind;
use quire_rs::symbols::trace_search::{search, Query};
use quire_rs::symbols::{extract_tree, SymbolKind};
use quire_rs::{Registry, Spec};

const EXTENSIONS: [&str; 6] = ["js", "mjs", "cjs", "jsx", "mts", "cts"];

fn module() -> Registry {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/traceability/iso-obligations");
    Registry::load_module(&dir).expect("load module")
}

/// A fresh scope directory with an `src` and a `spec` directory.
fn scope(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("quire-javascript-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("mkdir");
    fs::create_dir_all(root.join("spec")).expect("mkdir");
    root
}

fn write(root: &Path, rel: &str, body: &str) {
    fs::write(root.join(rel), body).expect("write");
}

/// One test of one criterion, in the text that `extension` alone can hold: JSX
/// where JSX is read, a type assertion where only the TypeScript grammar reads it.
fn source(extension: &str, criterion: usize) -> String {
    let body = match extension {
        "mts" | "cts" => "const n = <number>value;",
        _ => "const view = <div>{value}</div>;",
    };
    format!("it('{extension} case', () => {{\n  trace('FR-001-AC-{criterion}');\n  {body}\n}});\n")
}

#[trace("FR-051-AC-94")]
#[test]
fn a_tag_in_each_extension_reaches_the_matrix_and_a_trace_query() {
    let root = scope("matrix");
    let rows: String = (1..=EXTENSIONS.len())
        .map(|n| format!("| FR-001-AC-{n} | It shall do thing {n}. | Test |\n"))
        .collect();
    write(
        &root,
        "spec/FR-001.md",
        &format!(
            "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n|----|----------|--------------|\n{rows}"
        ),
    );
    for (index, extension) in EXTENSIONS.iter().enumerate() {
        write(
            &root,
            &format!("src/case.test.{extension}"),
            &source(extension, index + 1),
        );
    }

    let registry = module();
    let extraction = extract_tree(&root.join("src"));
    let model = registry.traceability().cloned().expect("model declared");
    let graph = bind(&extraction, &model);
    let spec = Spec::from_path(&root.join("spec"));
    let report = compute(&spec, &registry, &graph, &root).expect("coverage");

    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    let criteria: Vec<_> = report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .collect();
    for (index, extension) in EXTENSIONS.iter().enumerate() {
        let id = format!("FR-001-AC-{}", index + 1);
        let path = format!("case.test.{extension}");
        let criterion = criteria.iter().find(|c| c.id == id).expect("criterion");
        assert_eq!(criterion.status, CoverageMatrixStatus::Tagged, "{path}");
        assert!(
            criterion.binders.iter().any(|b| b.path.ends_with(&path)),
            "{path}: {:?}",
            criterion.binders
        );

        let found = search(&graph, &extraction, &Query::File(path.clone())).expect("search");
        let ids: Vec<&str> = found.verifies.iter().map(|v| v.trace_id.as_str()).collect();
        assert_eq!(ids, [id.as_str()], "{path}");

        let module_symbol = extraction
            .symbols
            .iter()
            .find(|s| s.path == path && s.kind == SymbolKind::Container)
            .expect("module symbol");
        assert_eq!(module_symbol.qualified_name, "case.test");
        assert_eq!(module_symbol.language.as_str(), "typescript", "{path}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-051-AC-76", "FR-051-AC-94")]
#[test]
fn a_member_call_on_a_required_module_binds() {
    let root = scope("require");
    write(
        &root,
        "src/case.test.cjs",
        "const ix = require('ix-trace');\nconst other = load('x');\n\
         it('case', () => {\n  ix.trace('FR-001-AC-1');\n  other.trace('FR-001-AC-2');\n});\n",
    );
    let extraction = extract_tree(&root.join("src"));
    let registry = module();
    let model = registry.traceability().cloned().expect("model declared");
    let graph = bind(&extraction, &model);
    let ids: Vec<&str> = graph.verifies.iter().map(|v| v.trace_id.as_str()).collect();
    assert_eq!(ids, ["FR-001-AC-1"]);
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-051-AC-81", "FR-051-AC-95")]
#[test]
fn a_test_file_with_an_overlong_line_is_unread() {
    let root = scope("overlong");
    write(
        &root,
        "src/big.test.js",
        &format!(
            "it('case', () => {{\n  trace('FR-001-AC-1');\n  load('{}');\n}});\n",
            "x".repeat(60_000)
        ),
    );
    let registry = module();
    let extraction = extract_tree(&root.join("src"));
    let model = registry.traceability().cloned().expect("model declared");
    let graph = bind(&extraction, &model);
    let spec = Spec::from_path(&root.join("spec"));
    let report = compute(&spec, &registry, &graph, &root).expect("coverage");

    let unread: Vec<(&str, &str)> = report
        .unread_sources
        .iter()
        .map(|u| (u.path.as_str(), u.reason.as_str()))
        .collect();
    assert_eq!(unread, [("big.test.js", "source-kind-not-read")]);
    assert!(report.require_all_read().is_err());
    let _ = fs::remove_dir_all(&root);
}

#[trace("FR-051-AC-95")]
#[test]
fn generated_javascript_is_named_and_yields_no_symbol() {
    let root = scope("generated");
    let written = "export function run() { return 1; }\n";
    write(&root, "src/lib.min.js", written);
    write(&root, "src/lib.min.mjs", written);
    write(
        &root,
        "src/bundle.cjs",
        &format!("{written}const data = '{}';\n", "x".repeat(50_001)),
    );
    write(&root, "src/kept.js", written);
    // A long line in TypeScript is data that a person put there.
    write(
        &root,
        "src/kept.ts",
        &format!("{written}const data = '{}';\n", "x".repeat(50_001)),
    );

    let extraction = extract_tree(&root.join("src"));

    let read: Vec<&str> = extraction.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(read, ["kept.js", "kept.ts"]);
    let named: Vec<(&str, bool)> = extraction
        .diagnostics
        .iter()
        .filter(|d| d.reason.starts_with("source-kind-not-read: "))
        .map(|d| (d.path.as_str(), d.reason.contains("is minified JavaScript")))
        .collect();
    assert_eq!(
        named,
        [
            ("bundle.cjs", false),
            ("lib.min.js", true),
            ("lib.min.mjs", true)
        ]
    );
    let _ = fs::remove_dir_all(&root);
}
