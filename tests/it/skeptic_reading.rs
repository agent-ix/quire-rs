//! What the skeptic checks read, and that they only read (FR-064).

use ix_trace_rs::trace;
use quire_rs::skeptic::{oracle_copies_in, vacuous_property_suites};
use quire_rs::symbols::{extract_file, SymbolExtraction};
use quire_rs::traceability::SourceLanguage;

fn rust(source: &str) -> SymbolExtraction {
    extract_file("tests/a.rs", SourceLanguage::Rust, source)
}

/// A test whose one check sits behind a narrowing guard.
fn guarded(check: &str) -> SymbolExtraction {
    rust(&format!(
        "#[test]\nfn property() {{\n    if let Some(v) = read() {{\n        {check};\n    }}\n}}\n"
    ))
}

/// A call of a helper is no assertion, whatever its name holds, so a test that
/// only calls one has no assertion to be suspicious about.
#[trace("FR-064-CON-3")]
#[test]
fn a_helper_named_after_an_assertion_is_no_assertion() {
    for assertion in ["assert!(v > 0)", "assert_eq!(v, 3)", "prop_assert!(v > 0)"] {
        let found = vacuous_property_suites(&guarded(assertion));
        assert_eq!(found.len(), 1, "{assertion} is an assertion: {found:?}");
    }
    for helper in [
        "assert_within_budget(v)",
        "budget.assert_held(v)",
        "check::assert(v)",
        "reasserts(v)",
    ] {
        let found = vacuous_property_suites(&guarded(helper));
        assert!(found.is_empty(), "{helper} is a helper: {found:?}");
    }
}

/// Both checks judge source that cannot be compiled, and nothing that the
/// source would do on import, build or run happens.
#[trace("FR-064-CON-2")]
#[test]
fn the_checks_read_source_that_cannot_be_built_and_run_none_of_it() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let trap = scratch.path().join("ran");
    let hostile = format!(
        "compile_error!(\"never built\");\nuse no_such_crate::nothing;\n\
         #[test]\nfn property() {{\n    std::fs::write({trap:?}, \"\");\n    \
         if let Some(v) = read() {{\n        assert!(v > 0);\n    }}\n}}\n"
    );
    let extraction = rust(&hostile);

    assert_eq!(vacuous_property_suites(&extraction).len(), 1);
    assert!(oracle_copies_in(&extraction).is_empty());
    assert!(!trap.exists(), "a check ran the source it reads");
}
