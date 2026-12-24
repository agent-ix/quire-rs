//! A build without `java-symbols` says that it cannot read Java (FR-051-AC-100).

use ix_trace_rs::trace;
use quire_rs::symbols::extract_file;
use quire_rs::traceability::SourceLanguage;

#[trace("FR-051-AC-100", "FR-051-AC-29")]
#[test]
fn a_build_without_the_feature_records_java_as_unavailable() {
    let extraction = extract_file("src/P.java", SourceLanguage::Java, "class P { }\n");
    assert_eq!(extraction.symbols, Vec::new());
    assert_eq!(extraction.unavailable_languages, [SourceLanguage::Java]);
}
