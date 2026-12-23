//! Which changed files the engine analyzed, and which it did not (FR-099-AC-17).

use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;

use super::{RevisionSide, SourceSnapshot};
use crate::symbols::{language_of, SymbolExtraction};
use crate::traceability::{DeclarationKind, SourceLanguage, TraceabilityModel};

/// The analysis of one changed file on one revision side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileAnalysis {
    /// Repo-relative path.
    pub path: String,
    /// Revision side.
    pub side: RevisionSide,
    /// Language label, or `None` for a file extension the engine does not know.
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
    /// The file has a syntax error, and a symbol inside it could be missing.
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
#[implements("FR-099-AC-12")]
pub(super) fn covered_language(path: &str) -> Option<SourceLanguage> {
    language_of(Path::new(path)).filter(|language| {
        matches!(
            language,
            SourceLanguage::Rust | SourceLanguage::Typescript | SourceLanguage::Python
        )
    })
}

/// Decide the status of `path` in one snapshot.
#[implements("FR-099-AC-17")]
pub(super) fn analyze_file(
    path: &str,
    side: RevisionSide,
    snapshot: &SourceSnapshot,
    extraction: &SymbolExtraction,
    unavailable: &[SourceLanguage],
    model: &TraceabilityModel,
) -> FileAnalysis {
    let covered = covered_language(path);
    let status = match (covered, snapshot.files.get(path)) {
        (None, _) => FileAnalysisStatus::UncoveredLanguage,
        (_, None) => FileAnalysisStatus::SourceNotSupplied,
        (Some(language), _) if unavailable.contains(&language) => {
            FileAnalysisStatus::LanguageNotInBuild
        }
        _ if extraction.source_of(path).is_none() => FileAnalysisStatus::Unreadable,
        (Some(language), Some(source)) if has_syntax_error(path, language, source) => {
            FileAnalysisStatus::PartlyAnalyzed
        }
        _ => FileAnalysisStatus::Analyzed,
    };
    let unread_tags = match (covered, status) {
        (Some(language), FileAnalysisStatus::Analyzed | FileAnalysisStatus::PartlyAnalyzed) => {
            unread_tags(model, language)
        }
        _ => Vec::new(),
    };
    FileAnalysis {
        path: path.to_owned(),
        side,
        language: language_of(Path::new(path)).map(|language| language.as_str().to_owned()),
        status,
        unread_tags,
    }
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

/// Whether a TypeScript or Python file that extraction accepted still has a
/// syntax error. Extraction tolerates one inside a function body, and a test
/// registered there can be lost without a diagnostic.
fn has_syntax_error(path: &str, language: SourceLanguage, source: &str) -> bool {
    #[cfg(any(feature = "python-symbols", feature = "typescript-symbols"))]
    {
        use quire_code_extraction::{parse_file, Language};
        let grammar = match language {
            #[cfg(feature = "python-symbols")]
            SourceLanguage::Python => Language::Python,
            #[cfg(feature = "typescript-symbols")]
            SourceLanguage::Typescript if path.ends_with(".tsx") => Language::Tsx,
            #[cfg(feature = "typescript-symbols")]
            SourceLanguage::Typescript => Language::TypeScript,
            _ => return false,
        };
        parse_file(grammar, path, source).is_ok_and(|parsed| parsed.root_node().has_error())
    }
    #[cfg(not(any(feature = "python-symbols", feature = "typescript-symbols")))]
    {
        let _ = (path, language, source);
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
