//! A build without `ada-symbols` says that it cannot read Ada (FR-051 Ada adapter).

use ix_trace_rs::trace;
use quire_rs::symbols::extract_file;
use quire_rs::traceability::SourceLanguage;

#[trace("FR-051-AC-84", "FR-051-AC-29")]
#[test]
fn a_build_without_the_feature_records_ada_as_unavailable() {
    let extraction = extract_file("src/p.ads", SourceLanguage::Ada, "package P is\nend P;\n");
    assert_eq!(extraction.symbols, Vec::new());
    assert_eq!(extraction.unavailable_languages, [SourceLanguage::Ada]);
}
