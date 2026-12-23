//! Which changed files the engine analyzed, and which it did not (FR-099-AC-17).

use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;

use super::{RevisionSide, SourceSnapshot};
use crate::symbols::{
    language_of, DiagnosticSeverity, SourceFile, SymbolDiagnostic, SymbolExtraction, SymbolKind,
};
use crate::traceability::{DeclarationKind, SourceLanguage, TraceabilityModel};

/// The analysis of one changed file on one revision side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileAnalysis {
    /// Repo-relative path.
    pub path: String,
    /// Revision side.
    pub side: RevisionSide,
    /// Label of the language the file was read as, or, for a file that was not
    /// read, of its extension. `None` for an extension the engine does not know.
    pub language: Option<String>,
    /// Whether the file was analyzed.
    pub status: FileAnalysisStatus,
    /// Relations whose tags were not read, because the traceability model has no
    /// usable form of them for this language. Empty for a file not analyzed.
    pub unread_tags: Vec<TagRelation>,
}

/// Whether the engine analyzed a changed file. An empty result for a file with a
/// status other than [`Self::Analyzed`] does not mean that nothing was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAnalysisStatus {
    /// The whole file was read.
    Analyzed,
    /// The file has a syntax error or a definition that was not read, and a symbol
    /// or a tag inside it could be missing.
    PartlyAnalyzed,
    /// Impact analysis does not cover the language.
    UncoveredLanguage,
    /// This build has no extractor for the language.
    LanguageNotInBuild,
    /// The extractor could not read the file.
    Unreadable,
    /// The snapshot does not hold the file.
    SourceNotSupplied,
}

/// A relation that a tag in source code declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TagRelation {
    /// A test verifies a requirement.
    Verifies,
    /// Production code implements a requirement.
    Implements,
}

/// The language of `path` when impact analysis covers it.
#[implements("FR-099-AC-12", "FR-099-AC-18")]
pub(super) fn covered_language(path: &str) -> Option<SourceLanguage> {
    language_of(Path::new(path)).filter(|language| {
        matches!(
            language,
            SourceLanguage::Rust
                | SourceLanguage::Typescript
                | SourceLanguage::Python
                | SourceLanguage::C
                | SourceLanguage::Cpp
        )
    })
}

/// Whether `language` is C or C++, whose tags are comments.
pub(super) fn is_c_family(language: SourceLanguage) -> bool {
    matches!(language, SourceLanguage::C | SourceLanguage::Cpp)
}

/// Whether the diagnostic only says that a file declares a name more than once.
/// The file was read in full.
pub(super) fn is_repeated_name(diagnostic: &SymbolDiagnostic) -> bool {
    diagnostic.severity == DiagnosticSeverity::Warning
        && diagnostic.reason.starts_with("symbol-id-collision")
}

/// Decide the status of `path` in one snapshot.
#[implements("FR-099-AC-17", "FR-099-AC-18", "FR-099-AC-20")]
pub(super) fn analyze_file(
    path: &str,
    side: RevisionSide,
    snapshot: &SourceSnapshot,
    extraction: &SymbolExtraction,
    unavailable: &[SourceLanguage],
    model: &TraceabilityModel,
) -> FileAnalysis {
    let by_extension = language_of(Path::new(path));
    let file = extraction.files.iter().find(|file| file.path == path);
    let status = match (covered_language(path), file) {
        (None, _) => FileAnalysisStatus::UncoveredLanguage,
        _ if !snapshot.files.contains_key(path) => FileAnalysisStatus::SourceNotSupplied,
        (Some(language), None) if unavailable.contains(&language) => {
            FileAnalysisStatus::LanguageNotInBuild
        }
        (_, None) => FileAnalysisStatus::Unreadable,
        (_, Some(file)) if has_unread_part(file, extraction) => FileAnalysisStatus::PartlyAnalyzed,
        _ => FileAnalysisStatus::Analyzed,
    };
    FileAnalysis {
        path: path.to_owned(),
        side,
        // A `.h` can be read as C++ (FR-051-AC-71).
        language: file
            .map(|file| file.language)
            .or(by_extension)
            .map(|language| language.as_str().to_owned()),
        status,
        unread_tags: file.map_or_else(Vec::new, |file| unread_tags(model, file.language)),
    }
}

/// Whether extraction left out a part of a file that it accepted.
fn has_unread_part(file: &SourceFile, extraction: &SymbolExtraction) -> bool {
    let is_reported = extraction
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.path == file.path && !is_repeated_name(diagnostic));
    is_reported || drops_test_tag(file, extraction) || has_syntax_error(file)
}

/// Whether a C or C++ test has a comment block above it that extraction did not
/// take, which it does for a test whose body has a syntax error (FR-051-AC-64).
fn drops_test_tag(file: &SourceFile, extraction: &SymbolExtraction) -> bool {
    is_c_family(file.language)
        && extraction.symbols.iter().any(|symbol| {
            symbol.path == file.path
                && symbol.kind == SymbolKind::TestFunction
                && symbol.leading_line < symbol.line
                && symbol.tag_comments.is_empty()
        })
}

/// The relations `model` declares no form of for `language`, or both when a
/// declared form was dropped at load and could be the missing one.
fn unread_tags(model: &TraceabilityModel, language: SourceLanguage) -> Vec<TagRelation> {
    let dropped = model.dropped.iter().any(|declaration| {
        matches!(
            declaration.kind,
            DeclarationKind::TraceTag | DeclarationKind::TraceabilitySection
        )
    });
    let forms = &model.trace_tags;
    [
        (TagRelation::Verifies, &forms.markers),
        (TagRelation::Implements, &forms.implements),
    ]
    .into_iter()
    .filter(|(_, forms)| dropped || !forms.iter().any(|form| form.language == language))
    .map(|(relation, _)| relation)
    .collect()
}

/// Whether a file that extraction accepted still has a syntax error. Extraction
/// tolerates one inside a function body, and a test registered there can be lost
/// without a diagnostic.
fn has_syntax_error(file: &SourceFile) -> bool {
    #[cfg(any(
        feature = "python-symbols",
        feature = "typescript-symbols",
        feature = "c-symbols",
        feature = "cpp-symbols"
    ))]
    {
        use quire_code_extraction::{parse_file, Language};
        let grammar = match file.language {
            #[cfg(feature = "python-symbols")]
            SourceLanguage::Python => Language::Python,
            #[cfg(feature = "typescript-symbols")]
            SourceLanguage::Typescript if file.path.ends_with(".tsx") => Language::Tsx,
            #[cfg(feature = "typescript-symbols")]
            SourceLanguage::Typescript => Language::TypeScript,
            #[cfg(feature = "c-symbols")]
            SourceLanguage::C => Language::C,
            #[cfg(feature = "cpp-symbols")]
            SourceLanguage::Cpp => Language::Cpp,
            _ => return false,
        };
        parse_file(grammar, &file.path, &file.source).is_ok_and(|parsed| {
            // Extraction refuses a C or C++ file with a declaration that cannot be
            // read. It accepted this one, so what this reading cannot follow is a
            // linkage guard, which extraction reads around (FR-051-AC-68).
            let is_guarded = is_c_family(file.language) && parsed.diagnostic().is_some();
            !is_guarded && parsed.root_node().has_error()
        })
    }
    #[cfg(not(any(
        feature = "python-symbols",
        feature = "typescript-symbols",
        feature = "c-symbols",
        feature = "cpp-symbols"
    )))]
    {
        let _ = file;
        false
    }
}

#[cfg(all(
    test,
    feature = "rust-symbols",
    not(all(feature = "python-symbols", feature = "typescript-symbols"))
))]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use ix_trace_rs::trace;

    use super::FileAnalysisStatus;
    use crate::impact::{
        analyze, FileChange, ImpactFinding, ImpactInput, LineRange, SourceSnapshot,
    };
    use crate::traceability::{SourceLanguage, TraceMarkerForm, TraceabilityModel};

    // `make check-no-adapters` has no covered language at all; this needs a
    // build with Rust and without one of the others.
    #[trace("FR-099-AC-17")]
    #[test]
    fn a_language_left_out_of_the_build_is_not_analyzed_and_rust_is() {
        let (path, language) = if cfg!(feature = "python-symbols") {
            ("tests/a.test.ts", "typescript")
        } else {
            ("tests/test_a.py", "python")
        };
        let form = |name: &str, pattern: &str| TraceMarkerForm {
            syntax: None,
            name: name.into(),
            language: SourceLanguage::Rust,
            pattern: pattern.into(),
            template: None,
            entry_paths: None,
        };
        let mut model = TraceabilityModel::default();
        model.trace_tags.markers = vec![form("trace", r#"#\[trace\(([^)]*)\)\]"#)];
        model.trace_tags.implements = vec![form("implements", r#"#\[implements\(([^)]*)\)\]"#)];
        let snapshot = |revision: &str, value: &str| {
            SourceSnapshot {
            revision: revision.into(),
            files: BTreeMap::from([
                (
                    "src/lib.rs".into(),
                    format!("#[implements(\"FR-001-AC-1\")]\nfn load() {{ {value}; }}\n#[test]\n#[trace(\"FR-001-AC-1\")]\nfn loads() {{}}\n"),
                ),
                (path.into(), format!("value = {value}\n")),
            ]),
        }
        };
        let change = |path: &str, line| FileChange {
            path: path.into(),
            base: Some(LineRange {
                start: line,
                end: line,
            }),
            head: Some(LineRange {
                start: line,
                end: line,
            }),
        };
        let report = analyze(ImpactInput {
            base: Some(&snapshot("base", "1")),
            head: Some(&snapshot("head", "2")),
            changes: &[change("src/lib.rs", 2), change(path, 1)],
            traceability: &model,
            available_spec_ids: &BTreeSet::from(["FR-001-AC-1".to_owned()]),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
        .unwrap();

        let not_analyzed = report.changed_files.iter().filter(|file| file.path == path);
        assert_eq!(not_analyzed.clone().count(), 2);
        assert!(not_analyzed
            .into_iter()
            .all(|file| file.status == FileAnalysisStatus::LanguageNotInBuild));
        assert_eq!(report.selected_tests.len(), 1);
        assert_eq!(report.selected_tests[0].name, "loads");
        assert!(report.findings.iter().any(|finding| matches!(
            finding,
            ImpactFinding::LanguagesUnavailable { languages, .. } if languages == &[language]
        )));
        assert!(!report.selection_complete);
    }
}
