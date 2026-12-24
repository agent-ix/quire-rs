//! A build without `go-symbols` says that it cannot read Go (FR-051-AC-105).

use ix_trace_rs::trace;
use quire_rs::symbols::extract_tree;
use quire_rs::traceability::SourceLanguage;

#[trace("FR-051-AC-105", "FR-051-AC-29", "FR-051-AC-30")]
#[test]
fn a_build_without_the_feature_refuses_a_tree_with_go() {
    let root = tempfile::tempdir().unwrap();
    let tree = root.path().join("tree");
    let write = |path: &str| {
        let path = tree.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "package plant\n").unwrap();
    };
    // Go that is never read makes no language unavailable.
    write("vendor/pump.go");
    let vendored = extract_tree(&tree);
    assert_eq!(vendored.unavailable_languages, []);
    assert_eq!(vendored.excluded_source_files, 1);
    write("pump.go");
    let extraction = extract_tree(&tree);
    assert_eq!(extraction.symbols, []);
    assert_eq!(extraction.unavailable_languages, [SourceLanguage::Go]);
    let refusal = extraction.require_available().unwrap_err().to_string();
    assert!(refusal.contains("go-symbols"), "{refusal}");
}
