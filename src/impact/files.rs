//! Which changed files the engine analyzed, and which it did not (FR-099-AC-17).

use std::path::Path;

use ix_trace_rs::implements;
#[cfg(any(
    feature = "python-symbols",
    feature = "typescript-symbols",
    feature = "c-symbols",
    feature = "cpp-symbols"
))]
use quire_code_extraction::{parse_file, tree_sitter::Node, Language};
use serde::Serialize;

use super::tree::{FileParts, Tree};
use super::{LineRange, RevisionSide};
use crate::symbols::{language_of, DiagnosticSeverity, SourceFile, SymbolDiagnostic, SymbolKind};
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

/// The language of `path` when impact analysis covers it, whether or not this
/// build can read it. By extension only: extraction can read a `.h` as C++.
#[implements("FR-099-AC-12", "FR-099-AC-18")]
pub fn covered_language(path: &str) -> Option<SourceLanguage> {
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

/// Whether `path` is in a language that impact analysis does not cover and that
/// tests are written in: shell or plain JavaScript.
#[implements("FR-099-AC-23")]
pub(super) fn is_uncovered_test_language(path: &str) -> bool {
    language_of(Path::new(path)) == Some(SourceLanguage::Shell)
        || Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension, "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts")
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

/// Decide the status of `path` in one revision.
#[implements("FR-099-AC-17", "FR-099-AC-18", "FR-099-AC-20")]
pub(super) fn analyze_file(path: &str, tree: &Tree, model: &TraceabilityModel) -> FileAnalysis {
    let by_extension = language_of(Path::new(path));
    let read = tree
        .parts(path)
        .and_then(|parts| parts.file.map(|file| (file, parts)));
    let status = match (covered_language(path), read) {
        (None, _) => FileAnalysisStatus::UncoveredLanguage,
        _ if !tree.snapshot.files.contains_key(path) => FileAnalysisStatus::SourceNotSupplied,
        (Some(language), None) if tree.unavailable.contains(&language) => {
            FileAnalysisStatus::LanguageNotInBuild
        }
        (_, None) => FileAnalysisStatus::Unreadable,
        (_, Some((file, parts))) if has_unread_part(file, parts) => {
            FileAnalysisStatus::PartlyAnalyzed
        }
        _ => FileAnalysisStatus::Analyzed,
    };
    FileAnalysis {
        path: path.to_owned(),
        side: tree.side,
        // A `.h` can be read as C++ (FR-051-AC-71).
        language: read
            .map(|(file, _)| file.language)
            .or(by_extension)
            .map(|language| language.as_str().to_owned()),
        status,
        unread_tags: read.map_or_else(Vec::new, |(file, _)| unread_tags(model, file.language)),
    }
}

/// Whether extraction left out a part of a file that it accepted.
fn has_unread_part(file: &SourceFile, parts: &FileParts) -> bool {
    let is_reported = parts
        .diagnostics
        .iter()
        .any(|diagnostic| !is_repeated_name(diagnostic));
    is_reported || drops_test_tag(file, parts) || has_syntax_error(file)
}

/// Whether a C or C++ test has a comment block above it that extraction did not
/// take, which it does for a test whose body has a syntax error (FR-051-AC-64).
fn drops_test_tag(file: &SourceFile, parts: &FileParts) -> bool {
    is_c_family(file.language)
        && parts.symbols.iter().any(|symbol| {
            symbol.kind == SymbolKind::TestFunction
                && symbol.leading_line < symbol.line
                && symbol.tag_comments.is_empty()
        })
}

/// The relations `model` declares no form of for `language`, or both when a
/// declared form was dropped at load and could be the missing one.
pub(super) fn unread_tags(model: &TraceabilityModel, language: SourceLanguage) -> Vec<TagRelation> {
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
        with_tree(file, |root| root.has_error()).unwrap_or(false)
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

/// Read the syntax tree of a file that extraction accepted, as extraction read it.
/// `None` for Rust, whose files extraction reads in full or not at all, and for a
/// language that this build has no grammar for.
#[cfg(any(
    feature = "python-symbols",
    feature = "typescript-symbols",
    feature = "c-symbols",
    feature = "cpp-symbols"
))]
pub(super) fn with_tree<T>(file: &SourceFile, read: impl FnOnce(Node<'_>) -> T) -> Option<T> {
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
        _ => return None,
    };
    let direct = parse_file(grammar, &file.path, &file.source).ok()?;
    #[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
    if is_c_family(file.language) && direct.diagnostic().is_some() {
        let text = without_linkage_guards(&file.source);
        let blanked = parse_file(grammar, &file.path, &text).ok()?;
        return Some(read(blanked.root_node()));
    }
    Some(read(direct.root_node()))
}

/// Go through `root` in source order. `enter` says whether to go into a node.
#[cfg(any(
    feature = "typescript-symbols",
    feature = "c-symbols",
    feature = "cpp-symbols"
))]
pub(super) fn visit<'t>(root: Node<'t>, mut enter: impl FnMut(Node<'t>) -> bool) {
    let mut cursor = root.walk();
    loop {
        if enter(cursor.node()) && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// `source` with both halves of each linkage guard blanked: a `__cplusplus`
/// conditional that holds only `extern "C" {` or only `}`. Extraction reads around
/// them (FR-051-AC-68), because no grammar follows a brace pair that two
/// conditionals split. Every byte offset stays.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[implements("FR-099-AC-17")]
fn without_linkage_guards(source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    // Where the open conditional starts, and its content so far.
    let mut open: Option<(usize, String)> = None;
    for line in source.split_inclusive('\n') {
        let start = text.len();
        text.push_str(line);
        let code = bare_code(line);
        open = match (code.as_str(), open) {
            ("#ifdef__cplusplus" | "#ifdefined(__cplusplus)" | "#ifdefined__cplusplus", _) => {
                Some((start, String::new()))
            }
            ("#endif", Some((from, content))) => {
                if matches!(content.as_str(), "extern\"C\"{" | "}") {
                    let blank = text.split_off(from);
                    text.extend(blank.bytes().map(|byte| match byte {
                        b'\n' | b'\r' => char::from(byte),
                        _ => ' ',
                    }));
                }
                None
            }
            (code, Some((from, content))) if !code.starts_with('#') => Some((from, content + code)),
            _ => None,
        };
    }
    text
}

/// A line without white space and without the comments that end on it.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn bare_code(line: &str) -> String {
    let mut code = String::new();
    let mut rest = line.split("//").next().unwrap_or_default();
    while let Some((before, comment)) = rest.split_once("/*") {
        code.push_str(before);
        rest = comment.split_once("*/").map_or("", |(_, after)| after);
    }
    code.push_str(rest);
    code.retain(|c| !c.is_whitespace());
    code
}

/// The lines of each TypeScript test whose title extraction cannot read, because
/// it is computed or spans lines. Such a test is no symbol (FR-051-AC-18).
#[implements("FR-099-AC-22")]
pub(super) fn untitled_tests(file: &SourceFile) -> Vec<LineRange> {
    #[cfg(feature = "typescript-symbols")]
    if file.language == SourceLanguage::Typescript {
        return with_tree(file, |root| {
            let mut found = Vec::new();
            visit(root, |node| {
                if is_untitled_test(node, &file.source) {
                    found.push(LineRange {
                        start: node.start_position().row + 1,
                        end: node.end_position().row + 1,
                    });
                }
                true
            });
            found
        })
        .unwrap_or_default();
    }
    let _ = file;
    Vec::new()
}

#[cfg(feature = "typescript-symbols")]
fn is_untitled_test(node: Node<'_>, source: &str) -> bool {
    let text = |node: Node<'_>| source.get(node.byte_range()).unwrap_or_default();
    if node.kind() != "call_expression" {
        return false;
    }
    // `it.each(rows)` is only the callee of the call that registers.
    let is_callee = node.parent().is_some_and(|outer| {
        outer.kind() == "call_expression" && outer.child_by_field_name("function") == Some(node)
    });
    let mut callee = node.child_by_field_name("function");
    let base = loop {
        match callee {
            Some(name) if name.kind() == "identifier" => break text(name),
            Some(member) if member.kind() == "member_expression" => {
                let is_suite = member
                    .child_by_field_name("property")
                    .is_some_and(|property| matches!(text(property), "describe" | "suite"));
                if is_suite {
                    return false;
                }
                callee = member.child_by_field_name("object");
            }
            Some(call) if call.kind() == "call_expression" => {
                callee = call.child_by_field_name("function");
            }
            _ => return false,
        }
    };
    if is_callee || !matches!(base, "test" | "it" | "xtest" | "xit") {
        return false;
    }
    let Some(arguments) = node.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = arguments.walk();
    let mut arguments = arguments.named_children(&mut cursor);
    let Some(title) = arguments.next() else {
        return false;
    };
    let is_read = title.kind() == "string"
        || title.kind() == "template_string"
            && title.start_position().row == title.end_position().row;
    !is_read
        && arguments.any(|argument| {
            matches!(
                argument.kind(),
                "arrow_function" | "function_expression" | "identifier"
            )
        })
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
