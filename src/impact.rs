//! Source-diff impact selection using FR-062 bindings and FR-077 exact lookup.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "rust-symbols")]
use std::ops::Range;
use std::rc::Rc;

use ix_trace_rs::implements;
#[cfg(feature = "rust-symbols")]
use quire_code_extraction::tree_sitter::Node;
#[cfg(feature = "rust-symbols")]
use quire_code_extraction::{parse_file, Language as CodeLanguage};
use serde::Serialize;

use crate::corpus::UnreadReason;
#[cfg(feature = "rust-symbols")]
use crate::symbols::descent::{descend, Below, Place};
use crate::symbols::lines::Spans;
use crate::symbols::{
    extract_file, is_ignored_go, trace, trace_search, DiagnosticSeverity, Symbol, SymbolDiagnostic,
    SymbolExtraction, SymbolKind,
};
use crate::traceability::{SourceLanguage, TraceabilityModel};

mod completeness;
mod files;
mod filter;
mod go;
#[cfg(feature = "go-symbols")]
mod go_calls;
mod layout;
mod links;
mod suites;
mod tree;
mod unity;

pub use files::{covered_language, FileAnalysis, FileAnalysisStatus, TagRelation};
pub use filter::TestFilter;

use completeness::{Lookup, SharedTests};
use layout::Layout;
use links::FileLinks;
use tree::Tree;

/// Inclusive, one-based changed line range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct LineRange {
    /// First changed line.
    pub start: usize,
    /// Last changed line.
    pub end: usize,
}

/// Source files at one revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSnapshot {
    /// Stable revision label.
    pub revision: String,
    /// Repo-relative file contents. Go tests get a filter, and calls between Go
    /// packages are followed, only when the `go.mod` files are here too.
    pub files: BTreeMap<String, String>,
}

/// Changed lines in one path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Repo-relative path.
    pub path: String,
    /// Base-side lines, absent for an added file.
    pub base: Option<LineRange>,
    /// Head-side lines, absent for a deleted file.
    pub head: Option<LineRange>,
}

/// Inputs to an impact calculation.
pub struct ImpactInput<'a> {
    /// Base source tree.
    pub base: Option<&'a SourceSnapshot>,
    /// Head source tree.
    pub head: Option<&'a SourceSnapshot>,
    /// Changed paths and line ranges.
    pub changes: &'a [FileChange],
    /// Existing declared marker grammar.
    pub traceability: &'a TraceabilityModel,
    /// IDs resolvable in the supplied specification set.
    pub available_spec_ids: &'a BTreeSet<String>,
    /// IDs whose specification could not be loaded.
    pub unavailable_spec_ids: &'a BTreeSet<String>,
    /// Optional finite reverse-call search depth for unlinked changed symbols.
    /// `None` disables caller following; `Some(0)` reports truncation if any
    /// callers exist without traversing them.
    pub caller_search_depth: Option<usize>,
}

/// Revision side containing a changed symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionSide {
    /// Base tree.
    Base,
    /// Head tree.
    Head,
}

/// Symbol overlapping a changed range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedSymbol {
    /// Revision side.
    pub side: RevisionSide,
    /// Stable extracted identity.
    pub id: String,
    /// Repo-relative path.
    pub path: String,
    /// Qualified name.
    pub name: String,
    /// Kind label.
    pub kind: String,
    /// Extracted span.
    pub lines: LineRange,
    /// Bound implementation ids.
    pub implemented_ids: Vec<String>,
}

/// A changed range outside all extracted symbols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnmappedChange {
    /// Repo-relative path.
    pub path: String,
    /// Revision side.
    pub side: RevisionSide,
    /// Changed lines.
    pub lines: LineRange,
}

/// Reason chain for a selected test.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImpactReason {
    /// Test directly changed by the diff.
    DirectTestChange {
        changed_path: String,
        changed_lines: LineRange,
        test_symbol: String,
    },
    /// Changed implementation and test share an exact id.
    ImplementedId {
        changed_path: String,
        changed_lines: LineRange,
        implementation_path: String,
        implementation: String,
        trace_id: String,
    },
    /// A suite, a fixture or a hook that the test runs was changed outside every test.
    SharedTestCode {
        changed_path: String,
        changed_lines: LineRange,
        /// Qualified name of the suite or hook.
        shared_symbol: String,
    },
    /// Linked caller reached from an unlinked changed symbol.
    CallerFollowing {
        changed_path: String,
        changed_lines: LineRange,
        changed_symbol: String,
        call_path: Vec<String>,
        trace_id: String,
    },
}

/// Test selected for the runner of its own language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SelectedTest {
    /// Test path.
    pub path: String,
    /// Qualified test name.
    pub name: String,
    /// How to run this test alone.
    #[serde(flatten)]
    pub filter: TestFilter,
    /// Why a Go test cannot be run as given, when it has no filter for that reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_runnable: Option<String>,
    /// Additive selection reasons.
    pub reasons: Vec<ImpactReason>,
}

/// Other code implementing an id on changed code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RelatedImplementation {
    /// Source path.
    pub path: String,
    /// Qualified name.
    pub name: String,
    /// Shared exact relation id.
    pub trace_id: String,
    /// Source-grounded reason.
    pub reason: ImpactReason,
}

/// Finding that makes the analysis incomplete or identifies unlinked code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImpactFinding {
    /// Changed production code has no bound implementation relation.
    UnlinkedSymbol {
        path: String,
        symbol: String,
        changed_lines: LineRange,
    },
    /// Existing extraction reported a parse problem.
    ExtractionUnavailable {
        path: String,
        side: RevisionSide,
        reason: String,
    },
    /// The build lacks an extractor for a language present in the snapshot.
    LanguagesUnavailable {
        side: RevisionSide,
        languages: Vec<String>,
    },
    /// A mentioned id has no entry in the supplied specifications.
    UnresolvedId {
        path: String,
        trace_id: String,
        /// Qualified name of the changed symbol the mention belongs to.
        symbol: String,
        /// Revision side of that changed symbol.
        side: RevisionSide,
    },
    /// A mentioned id belongs to an unavailable specification.
    UnavailableSpecification {
        path: String,
        trace_id: String,
        /// Qualified name of the changed symbol the mention belongs to.
        symbol: String,
        /// Revision side of that changed symbol.
        side: RevisionSide,
    },
    /// An id-bearing marker did not bind to the changed symbol.
    NonBindingMarker {
        path: String,
        trace_id: String,
        line: usize,
        /// Qualified name of the changed symbol the marker belongs to.
        symbol: String,
        /// Revision side of that changed symbol.
        side: RevisionSide,
    },
    /// The source is in a language that impact analysis does not cover.
    UnsupportedSource { path: String },
    /// Existing trace search could not prove a complete result.
    TraceSearchUnavailable { trace_id: String, reason: String },
    /// Caller following encountered a truncated call graph or unresolved call.
    CallerSearchIncomplete { path: String, symbol: String },
    /// A changed test is in a file whose tags of this relation were not read.
    UnreadTags {
        path: String,
        side: RevisionSide,
        relation: TagRelation,
    },
    /// A test tag in the head revision names an id that the selection looked up, and
    /// binds nothing. The test it belongs to could be missing from the selection.
    UnreadTestTag {
        path: String,
        trace_id: String,
        line: usize,
        /// Qualified name of the symbol around the tag, or the path when none is.
        symbol: String,
    },
    /// Changed code that tests share, and possibly others than the selected ones: a
    /// suite, a fixture, a hook, or a test that another class can inherit. Run every
    /// test of the file and of the suites and programs that use it. This finding is about
    /// the selection; it says nothing against a tag.
    SharedTestCodeChanged {
        path: String,
        side: RevisionSide,
        /// Qualified name of the changed symbol.
        symbol: String,
        changed_lines: LineRange,
    },
    /// The head revision holds tests in a language whose tags of this relation were
    /// not read, because the traceability model declares no form of them.
    UnreadLanguageTags {
        /// Label of the language.
        language: String,
        relation: TagRelation,
    },
}

/// Deterministically ordered impact report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImpactReport {
    /// Base revision label.
    pub base_revision: String,
    /// Head revision label.
    pub head_revision: String,
    /// The analysis status of each changed file on each side.
    pub changed_files: Vec<FileAnalysis>,
    /// Changed symbols on each side.
    pub changed_symbols: Vec<ChangedSymbol>,
    /// Unmapped changed ranges.
    pub unmapped_changes: Vec<UnmappedChange>,
    /// Additive test selection with complete reasons.
    pub selected_tests: Vec<SelectedTest>,
    /// Other implementers of changed ids.
    pub related_implementations: Vec<RelatedImplementation>,
    /// Optional bounded caller searches for unlinked changed symbols.
    pub caller_searches: Vec<CallerSearch>,
    /// False when any changed scope could not be completely interpreted.
    pub selection_complete: bool,
    /// Unlinked and incomplete areas.
    pub findings: Vec<ImpactFinding>,
}

/// Caller-search result for one unlinked changed symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CallerSearch {
    /// Changed source path.
    pub changed_path: String,
    /// Qualified changed symbol.
    pub changed_symbol: String,
    /// Whether callers were searched. The other members are empty when not.
    pub status: CallerSearchStatus,
    /// Requested maximum caller depth.
    pub depth_limit: usize,
    /// Nearest linked callers and their test evidence.
    pub linked_callers: Vec<LinkedCaller>,
    /// Unresolved call sites whose callee name could refer to this symbol.
    pub unresolved_calls: Vec<UnresolvedCallSite>,
    /// Whether additional caller edges remained beyond `depth_limit`.
    pub truncated: bool,
}

/// Whether callers of a changed symbol were searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallerSearchStatus {
    /// The call graph was searched.
    Searched,
    /// The engine has no call graph for the language of the symbol.
    LanguageNotSearched,
}

/// A linked caller reached during caller following.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct LinkedCaller {
    /// Source path containing the caller.
    pub path: String,
    /// Qualified caller symbol.
    pub symbol: String,
    /// Caller distance from the changed symbol.
    pub depth: usize,
    /// Requirement ids linked to the caller.
    pub linked_ids: Vec<String>,
    /// Full path from the changed symbol through callers to this symbol.
    pub call_path: Vec<String>,
}

/// A call site that cannot be assigned to an extracted symbol of its language.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct UnresolvedCallSite {
    /// Source path containing the call.
    pub path: String,
    /// Qualified caller symbol.
    pub caller: String,
    /// One-based line of the call expression.
    pub line: usize,
    /// Written callee expression.
    pub callee: String,
    /// Why the call could not be resolved syntactically.
    pub reason: String,
}

/// Inputs for comparing one dependency's two local and upstream revisions.
pub struct DependencyMoveInput<'a> {
    /// Cargo package name as it appears in Cargo.lock.
    pub dependency: &'a str,
    /// Local repository before the dependency move.
    pub base: &'a SourceSnapshot,
    /// Local repository after the dependency move.
    pub head: &'a SourceSnapshot,
    /// Upstream source before the move, when available.
    pub upstream_base: Option<&'a SourceSnapshot>,
    /// Upstream source after the move, when available.
    pub upstream_head: Option<&'a SourceSnapshot>,
    /// Existing declared marker grammar.
    pub traceability: &'a TraceabilityModel,
}

/// One changed file and the requirement/test items found in its changed contents.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct UpstreamChange {
    /// Upstream repository-relative path.
    pub path: String,
    /// Stable item identifiers mentioned by the changed file.
    pub items: Vec<String>,
}

/// A local source symbol referring to an upstream file or item.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct DependencyLocalReference {
    /// Upstream changed file this reference connects to.
    pub upstream_path: String,
    /// Local source path.
    pub path: String,
    /// Local extracted symbol.
    pub symbol: String,
    /// Upstream file or item that this symbol references.
    pub upstream_reference: String,
}

/// A dependency-move reason chain from upstream source to a local test.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct DependencyTestReason {
    /// Upstream file path.
    pub upstream_path: String,
    /// Upstream item changed in that file.
    pub upstream_item: String,
    /// Local source path containing the reference.
    pub local_path: String,
    /// Local symbol containing the reference.
    pub local_symbol: String,
    /// Selected test path.
    pub test_path: String,
    /// Selected test symbol.
    pub test_symbol: String,
    /// Rust test-runner substring filter for the selected test.
    pub filter: String,
    /// Local call path from the test to the upstream reference symbol.
    pub call_path: Vec<String>,
}

/// Deterministic dependency revision impact report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DependencyMoveReport {
    /// Cargo package name.
    pub dependency: String,
    /// Resolved package revision before the move, when read from Cargo.lock.
    pub old_revision: Option<String>,
    /// Resolved package revision after the move, when read from Cargo.lock.
    pub new_revision: Option<String>,
    /// Which upstream snapshot side was not supplied.
    pub unavailable_upstream: Vec<String>,
    /// Changed upstream files and extracted item identifiers.
    pub upstream_changes: Vec<UpstreamChange>,
    /// Local symbols that refer to changed upstream files or items.
    pub local_references: Vec<DependencyLocalReference>,
    /// Tests selected through an upstream-to-local-to-test chain.
    pub selected_tests: Vec<DependencyTestReason>,
    /// Changed upstream files/items for which no local reference was found.
    pub uncovered: Vec<UpstreamChange>,
    /// True when either upstream snapshot was unavailable or the local source
    /// extraction was incomplete.
    pub unresolved: bool,
}

/// Analyze a dependency revision move using Cargo.lock, upstream snapshots,
/// extracted local symbols, and the existing exact trace index.
#[implements("FR-099-AC-10")]
pub fn analyze_dependency_move(input: DependencyMoveInput<'_>) -> DependencyMoveReport {
    let old_revision = dependency_revision(input.base, input.dependency);
    let new_revision = dependency_revision(input.head, input.dependency);
    let Some((upstream_base, upstream_head)) = input.upstream_base.zip(input.upstream_head) else {
        let unavailable_upstream = unavailable_move_inputs(
            input.upstream_base.is_none(),
            input.upstream_head.is_none(),
            old_revision.is_none(),
            new_revision.is_none(),
        );
        return DependencyMoveReport {
            dependency: input.dependency.to_owned(),
            old_revision,
            new_revision,
            unavailable_upstream,
            upstream_changes: Vec::new(),
            local_references: Vec::new(),
            selected_tests: Vec::new(),
            uncovered: Vec::new(),
            unresolved: true,
        };
    };

    let changed_paths: BTreeSet<&str> = upstream_base
        .files
        .keys()
        .chain(upstream_head.files.keys())
        .filter(|path| upstream_base.files.get(*path) != upstream_head.files.get(*path))
        .map(String::as_str)
        .collect();
    let mut upstream_changes = Vec::new();
    for path in changed_paths {
        let before = upstream_base
            .files
            .get(path)
            .map(String::as_str)
            .unwrap_or("");
        let after = upstream_head
            .files
            .get(path)
            .map(String::as_str)
            .unwrap_or("");
        let mut items = upstream_items(path, before, after);
        items.sort();
        items.dedup();
        upstream_changes.push(UpstreamChange {
            path: path.to_owned(),
            items,
        });
    }

    let local_extraction =
        extract_snapshot(input.head, |language| language == SourceLanguage::Rust);
    let mut references = BTreeSet::new();
    let mut reasons = BTreeSet::new();
    let extraction_available = local_extraction.require_available().is_ok();
    let mut unresolved = !extraction_available
        || !local_extraction.diagnostics.is_empty()
        || old_revision.is_none()
        || new_revision.is_none();
    if extraction_available {
        let graph = trace::bind(&local_extraction, input.traceability);
        let spans = Spans::new(&local_extraction);
        let symbol_sources: Vec<(&Symbol, String)> = local_extraction
            .symbols
            .iter()
            .map(|symbol| (symbol, spans.of(symbol).unwrap_or_default()))
            .collect();
        let test_sources: Vec<(&Symbol, String)> = symbol_sources
            .iter()
            .filter(|(symbol, _)| matches!(symbol.kind, SymbolKind::TestFunction))
            .map(|(symbol, source)| (*symbol, source.clone()))
            .collect();
        for changed in &upstream_changes {
            for item in &changed.items {
                let local_item = qualified_upstream_item(item);
                let mut matching_symbols = Vec::new();
                for (symbol, source) in &symbol_sources {
                    let by_item = contains_upstream_item(source, item)
                        || contains_upstream_item(source, &local_item);
                    let by_path = source.contains(&changed.path);
                    if by_item || by_path {
                        let reference = if by_item {
                            item.as_str()
                        } else {
                            changed.path.as_str()
                        };
                        references.insert(DependencyLocalReference {
                            upstream_path: changed.path.clone(),
                            path: symbol.path.clone(),
                            symbol: symbol.qualified_name.clone(),
                            upstream_reference: reference.to_owned(),
                        });
                        matching_symbols.push((*symbol, by_item, by_path));
                        if matches!(symbol.kind, SymbolKind::TestFunction) {
                            reasons.insert(DependencyTestReason {
                                upstream_path: changed.path.clone(),
                                upstream_item: item.clone(),
                                local_path: symbol.path.clone(),
                                local_symbol: symbol.qualified_name.clone(),
                                test_path: symbol.path.clone(),
                                test_symbol: symbol.qualified_name.clone(),
                                filter: symbol.qualified_name.clone(),
                                call_path: vec![symbol.qualified_name.clone()],
                            });
                        }
                    }
                }
                for (symbol, by_item, by_path) in &matching_symbols {
                    let reference_name = symbol.bare_name();
                    for (test, test_source) in &test_sources {
                        let calls_reference = invokes_with_item(test_source, reference_name, item);
                        let calls_item_bearing_reference =
                            *by_item && test_source.contains(&format!("{reference_name}("));
                        if (*by_path && calls_reference) || calls_item_bearing_reference {
                            reasons.insert(DependencyTestReason {
                                upstream_path: changed.path.clone(),
                                upstream_item: item.clone(),
                                local_path: symbol.path.clone(),
                                local_symbol: symbol.qualified_name.clone(),
                                test_path: test.path.clone(),
                                test_symbol: test.qualified_name.clone(),
                                filter: test.qualified_name.clone(),
                                call_path: vec![
                                    test.qualified_name.clone(),
                                    symbol.qualified_name.clone(),
                                ],
                            });
                        }
                    }
                }
                if !matching_symbols.is_empty() {
                    if let Ok(matches) = trace_search::search(
                        &graph,
                        &local_extraction,
                        &trace_search::Query::Id(local_item),
                    ) {
                        for test in matches.verifies {
                            if let Some((symbol, _, _)) = matching_symbols.first() {
                                reasons.insert(DependencyTestReason {
                                    upstream_path: changed.path.clone(),
                                    upstream_item: item.clone(),
                                    local_path: symbol.path.clone(),
                                    local_symbol: symbol.qualified_name.clone(),
                                    test_path: test.path,
                                    test_symbol: test.symbol.clone(),
                                    filter: test.symbol.clone(),
                                    call_path: vec![test.symbol, symbol.qualified_name.clone()],
                                });
                            }
                        }
                    } else {
                        unresolved = true;
                    }
                }
            }
        }
    }
    let uncovered = upstream_changes
        .iter()
        .filter_map(|change| {
            let file_referenced = references.iter().any(|reference| {
                reference.upstream_path == change.path
                    && reference.upstream_reference == change.path
            });
            let unmatched_items: Vec<String> = change
                .items
                .iter()
                .filter(|item| {
                    !file_referenced
                        && !references.iter().any(|reference| {
                            reference.upstream_path == change.path
                                && (reference.upstream_reference == item.as_str()
                                    || reference.upstream_reference
                                        == qualified_upstream_item(item))
                        })
                })
                .cloned()
                .collect();
            (!file_referenced && change.items.is_empty() || !unmatched_items.is_empty()).then(
                || UpstreamChange {
                    path: change.path.clone(),
                    items: unmatched_items,
                },
            )
        })
        .collect();
    let unavailable_upstream =
        unavailable_move_inputs(false, false, old_revision.is_none(), new_revision.is_none());
    DependencyMoveReport {
        dependency: input.dependency.to_owned(),
        old_revision,
        new_revision,
        unavailable_upstream,
        upstream_changes,
        local_references: references.into_iter().collect(),
        selected_tests: reasons.into_iter().collect(),
        uncovered,
        unresolved,
    }
}

#[implements("FR-099-AC-10")]
fn locked_revision(lock: &str, package: &str) -> Option<String> {
    lock.split("[[package]]").skip(1).find_map(|block| {
        let name = block
            .lines()
            .find_map(|line| line.trim().strip_prefix("name = \"")?.strip_suffix('"'))?;
        if name != package {
            return None;
        }
        let source = block
            .lines()
            .find_map(|line| line.trim().strip_prefix("source = \"")?.strip_suffix('"'))?;
        source
            .rsplit_once('#')
            .map(|(_, revision)| revision.to_owned())
    })
}

#[implements("FR-099-AC-10")]
fn dependency_revision(snapshot: &SourceSnapshot, package: &str) -> Option<String> {
    snapshot
        .files
        .get("Cargo.lock")
        .and_then(|lock| locked_revision(lock, package))
        .or_else(|| {
            snapshot
                .files
                .get("Cargo.toml")
                .and_then(|manifest| declared_revision(manifest, package))
        })
}

#[implements("FR-099-AC-10")]
fn declared_revision(manifest: &str, package: &str) -> Option<String> {
    let mut declaration = String::new();
    let mut in_dependency = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_dependency = trimmed == "[dependencies]" || trimmed == "[workspace.dependencies]";
        }
        if in_dependency
            && (trimmed.starts_with(&format!("{package} ="))
                || trimmed.contains(&format!("package = \"{package}\"")))
        {
            declaration.clear();
            declaration.push_str(trimmed);
            if trimmed.contains('}') {
                break;
            }
            continue;
        }
        if !declaration.is_empty() {
            declaration.push_str(trimmed);
            if trimmed.contains('}') {
                break;
            }
        }
    }
    declaration.lines().find_map(|line| {
        let value = line
            .split_once("rev = \"")
            .map(|(_, rest)| rest)
            .or_else(|| line.split_once("tag = \"").map(|(_, rest)| rest))?;
        value
            .split_once('"')
            .map(|(revision, _)| revision.to_owned())
    })
}

#[implements("FR-099-AC-10")]
fn upstream_items(path: &str, before: &str, after: &str) -> Vec<String> {
    if path.ends_with(".json") {
        if let (Ok(before), Ok(after)) = (
            serde_json::from_str::<serde_json::Value>(before),
            serde_json::from_str::<serde_json::Value>(after),
        ) {
            let mut items = BTreeSet::new();
            changed_json_items(None, Some(&before), Some(&after), false, &mut items);
            if !items.is_empty() {
                return items.into_iter().collect();
            }
        }
    }
    if path.ends_with(".rs") {
        let before_items = rust_items(path, before);
        let after_items = rust_items(path, after);
        let mut items = BTreeSet::new();
        for name in before_items.keys().chain(after_items.keys()) {
            if before_items.get(name) != after_items.get(name) {
                items.insert(name.clone());
            }
        }
        if !items.is_empty() {
            return items.into_iter().collect();
        }
    }
    if let Some(item) = artifact_path_item(path) {
        return vec![item];
    }
    Vec::new()
}

#[implements("FR-099-AC-10")]
fn artifact_path_item(path: &str) -> Option<String> {
    let file = path.rsplit('/').next()?;
    let stem = file.split_once('.')?.0;
    let mut parts = stem.split('-');
    let prefix = parts.next()?;
    let number = parts.next()?;
    if matches!(prefix, "FR" | "TC") && number.chars().all(|c| c.is_ascii_digit()) {
        Some(format!("{prefix}-{number}"))
    } else {
        None
    }
}

#[implements("FR-099-AC-10")]
fn qualified_upstream_item(item: &str) -> String {
    if item.starts_with("FSpec-") || !(item.starts_with("FR-") || item.starts_with("TC-")) {
        item.to_owned()
    } else {
        format!("FSpec-{item}")
    }
}

#[implements("FR-099-AC-10")]
fn changed_json_items(
    key: Option<&str>,
    before: Option<&serde_json::Value>,
    after: Option<&serde_json::Value>,
    in_definitions: bool,
    items: &mut BTreeSet<String>,
) {
    if before == after {
        return;
    }
    if in_definitions {
        if let (Some(serde_json::Value::Object(before)), Some(serde_json::Value::Object(after))) =
            (before, after)
        {
            for definition in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
                if before.get(definition) != after.get(definition) {
                    items.insert(definition.to_owned());
                }
            }
        } else if let Some(key) = key {
            items.insert(key.to_owned());
        }
        return;
    }
    match (before, after) {
        (Some(serde_json::Value::Object(before)), Some(serde_json::Value::Object(after))) => {
            for key in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
                changed_json_items(
                    Some(key),
                    before.get(key),
                    after.get(key),
                    key == "$defs" || key == "definitions",
                    items,
                );
            }
        }
        _ => {
            if let Some(key) = key {
                items.insert(key.to_owned());
            }
        }
    }
}

#[implements("FR-099-AC-10")]
fn rust_items(path: &str, source: &str) -> BTreeMap<String, String> {
    let extraction = extract_file(path, SourceLanguage::Rust, source);
    let spans = Spans::new(&extraction);
    extraction
        .symbols
        .iter()
        .map(|symbol| {
            (
                symbol.qualified_name.clone(),
                spans.of(symbol).unwrap_or_default(),
            )
        })
        .collect()
}

#[implements("FR-099-AC-10")]
fn invokes_with_item(source: &str, function: &str, item: &str) -> bool {
    let needle = format!("{function}(");
    source.match_indices(&needle).any(|(start, _)| {
        let arguments_start = start + needle.len();
        source[arguments_start..].find(')').is_some_and(|end| {
            contains_upstream_item(&source[arguments_start..arguments_start + end], item)
        })
    })
}

#[implements("FR-099-AC-10")]
fn contains_upstream_item(source: &str, item: &str) -> bool {
    source.match_indices(item).any(|(start, _)| {
        let before = source[..start].chars().next_back();
        let after = source[start + item.len()..].chars().next();
        let is_identifier_character =
            |character: char| character.is_ascii_alphanumeric() || matches!(character, '_' | '-');
        before.is_none_or(|character| !is_identifier_character(character))
            && after.is_none_or(|character| !is_identifier_character(character))
    })
}

#[implements("FR-099-AC-10")]
fn unavailable_move_inputs(
    missing_base: bool,
    missing_head: bool,
    missing_base_revision: bool,
    missing_head_revision: bool,
) -> Vec<String> {
    [
        missing_base.then(|| "base upstream snapshot".to_owned()),
        missing_head.then(|| "head upstream snapshot".to_owned()),
        missing_base_revision.then(|| "base dependency revision".to_owned()),
        missing_head_revision.then(|| "head dependency revision".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Invalid revision or diff input.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImpactError {
    /// Base or head tree was unavailable.
    #[error("{side} revision is unavailable")]
    UnavailableRevision { side: &'static str },
    /// Revision labels must be present and distinct.
    #[error("invalid revision pair")]
    InvalidRevisionPair,
    /// A changed path is absent from its expected tree.
    #[error("changed path {path} is missing from {side} revision {revision}")]
    MissingChangedPath {
        path: String,
        side: &'static str,
        revision: String,
    },
    /// Changed range has invalid bounds.
    #[error("invalid line range for {path}: {start}..={end}")]
    InvalidLineRange {
        path: String,
        start: usize,
        end: usize,
    },
}

/// Analyze changed lines using the existing source extractor and trace binder.
#[implements("FR-099-AC-1")]
#[implements("FR-099-AC-2")]
#[implements("FR-099-AC-3")]
#[implements("FR-099-AC-4")]
#[implements("FR-099-AC-5")]
#[implements("FR-099-AC-6")]
#[implements("FR-099-AC-7")]
#[implements("FR-099-AC-8")]
#[implements("FR-099-AC-9")]
#[implements("FR-099-AC-11")]
#[implements("FR-099-CON-4")]
pub fn analyze(input: ImpactInput<'_>) -> Result<ImpactReport, ImpactError> {
    let base = input
        .base
        .ok_or(ImpactError::UnavailableRevision { side: "base" })?;
    let head = input
        .head
        .ok_or(ImpactError::UnavailableRevision { side: "head" })?;
    if base.revision.trim().is_empty()
        || head.revision.trim().is_empty()
        || base.revision == head.revision
    {
        return Err(ImpactError::InvalidRevisionPair);
    }
    for change in input.changes {
        for range in [change.base, change.head].into_iter().flatten() {
            if range.start == 0 || range.end < range.start {
                return Err(ImpactError::InvalidLineRange {
                    path: change.path.clone(),
                    start: range.start,
                    end: range.end,
                });
            }
        }
        if change.base.is_some() && !base.files.contains_key(&change.path) {
            return Err(ImpactError::MissingChangedPath {
                path: change.path.clone(),
                side: "base",
                revision: base.revision.clone(),
            });
        }
        if change.head.is_some() && !head.files.contains_key(&change.path) {
            return Err(ImpactError::MissingChangedPath {
                path: change.path.clone(),
                side: "head",
                revision: head.revision.clone(),
            });
        }
    }
    let mut base_extraction = extract_snapshot(base, |_| true);
    let mut head_extraction = extract_snapshot(head, |_| true);
    let base_runners = unity::register_tests(&mut base_extraction);
    let head_runners = unity::register_tests(&mut head_extraction);
    // Reported below, so that trace search still answers for the languages this
    // build does read.
    let base_unavailable = std::mem::take(&mut base_extraction.unavailable_languages);
    let head_unavailable = std::mem::take(&mut head_extraction.unavailable_languages);
    let spec_ids = links::SpecIds::new(input.available_spec_ids, input.unavailable_spec_ids);
    let base_graph = trace::bind(&base_extraction, input.traceability);
    let head_graph = trace::bind(&head_extraction, input.traceability);
    let base_tree = Tree::new(
        RevisionSide::Base,
        base,
        &base_extraction,
        &base_graph,
        &base_unavailable,
        &base_runners,
    );
    let head_tree = Tree::new(
        RevisionSide::Head,
        head,
        &head_extraction,
        &head_graph,
        &head_unavailable,
        &head_runners,
    );
    let mut lookup = Lookup::new(&head_tree, input.traceability, &spec_ids);
    let mut report = ImpactReport {
        base_revision: base.revision.clone(),
        head_revision: head.revision.clone(),
        changed_files: Vec::new(),
        changed_symbols: Vec::new(),
        unmapped_changes: Vec::new(),
        selected_tests: Vec::new(),
        related_implementations: Vec::new(),
        caller_searches: Vec::new(),
        selection_complete: true,
        findings: Vec::new(),
    };
    let mut selected: BTreeMap<(String, String), BTreeSet<ImpactReason>> = BTreeMap::new();
    let mut related = BTreeSet::new();
    // Changed functions of generated files, which are not reported as unlinked.
    let mut generated = BTreeSet::new();
    for tree in [&base_tree, &head_tree] {
        for diagnostic in tree.extraction.diagnostics.iter().filter(|diagnostic| {
            !files::is_kind_not_read(diagnostic)
                && (files::covered_language(&diagnostic.path) == Some(SourceLanguage::Rust)
                    || !files::is_repeated_name(diagnostic))
        }) {
            report.findings.push(ImpactFinding::ExtractionUnavailable {
                path: diagnostic.path.clone(),
                side: tree.side,
                reason: diagnostic.reason.clone(),
            });
        }
        if !tree.unavailable.is_empty() {
            report.findings.push(ImpactFinding::LanguagesUnavailable {
                side: tree.side,
                languages: tree
                    .unavailable
                    .iter()
                    .map(|language| language.as_str().to_string())
                    .collect(),
            });
        }
    }
    let mut changes_by_path: BTreeMap<&str, Vec<&FileChange>> = BTreeMap::new();
    for change in input.changes {
        changes_by_path
            .entry(&change.path)
            .or_default()
            .push(change);
    }
    for (path, changes) in changes_by_path {
        completeness::report_file(
            path,
            &changes,
            &base_tree,
            &head_tree,
            input.traceability,
            &mut report,
        );
        let base_links = FileLinks::new(&base_tree, path, &spec_ids);
        let head_links = FileLinks::new(&head_tree, path, &spec_ids);
        let head_links = head_links.as_ref();
        let base_layout = layout_of(&base_tree, path);
        let head_layout = layout_of(&head_tree, path);
        for (tree, links, layout) in [
            (&base_tree, base_links.as_ref(), &base_layout),
            (&head_tree, head_links, &head_layout),
        ] {
            let side = tree.side;
            let ranges: Vec<LineRange> = changes
                .iter()
                .filter_map(|change| completeness::lines_of(change, tree))
                .collect();
            if ranges.is_empty() {
                continue;
            }
            let Some(links) = links else {
                // A file that was not read: all its changed lines are open.
                report
                    .unmapped_changes
                    .extend(ranges.into_iter().map(|lines| UnmappedChange {
                        path: path.to_owned(),
                        side,
                        lines,
                    }));
                continue;
            };
            let left = head_links
                .filter(|_| side == RevisionSide::Base)
                .map(|links| (links, &head_layout));
            let mut shared: BTreeMap<usize, SharedTests> = BTreeMap::new();
            for range in ranges {
                report.findings.extend(links.file_level_findings(range));
                let mut settled = Vec::new();
                for at in links.changed_symbols(range) {
                    let symbol = links.symbol(at);
                    let ids = tree.implemented_ids(symbol);
                    report.changed_symbols.push(ChangedSymbol {
                        side,
                        id: symbol.id.clone(),
                        path: symbol.path.clone(),
                        name: symbol.qualified_name.clone(),
                        kind: symbol.kind.as_str().to_string(),
                        lines: LineRange {
                            start: symbol.line,
                            end: symbol.end_line,
                        },
                        implemented_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
                    });
                    let mut select = |path: &str, name: &str, reason: ImpactReason| {
                        selected
                            .entry((path.to_owned(), name.to_owned()))
                            .or_default()
                            .insert(reason);
                    };
                    if is_test(symbol) {
                        // On the base side the test can be deleted, which is an
                        // outcome too: there is nothing to run.
                        if head_tree.has_test(path, &symbol.qualified_name) {
                            let reason = ImpactReason::DirectTestChange {
                                changed_path: path.to_owned(),
                                changed_lines: range,
                                test_symbol: symbol.qualified_name.clone(),
                            };
                            select(path, &symbol.qualified_name, reason);
                        }
                        if links.is_inherited(at) {
                            report
                                .findings
                                .push(shared_code_finding(symbol, side, range));
                        }
                        settled.push(symbol);
                    } else if links.is_shared(at) {
                        if links.changes_own_code(at, range, layout) {
                            let tests = shared.entry(at).or_insert_with(|| {
                                SharedTests::new(links, layout, at, left, &head_tree)
                            });
                            for (path, name) in &tests.found {
                                let reason = ImpactReason::SharedTestCode {
                                    changed_path: symbol.path.clone(),
                                    changed_lines: range,
                                    shared_symbol: symbol.qualified_name.clone(),
                                };
                                select(path, name, reason);
                            }
                            if !tests.is_all {
                                report
                                    .findings
                                    .push(shared_code_finding(symbol, side, range));
                            }
                            // Only a suite whose own code changed accounts for a line that
                            // members of its body share.
                            settled.push(symbol);
                        }
                    } else if !ids.is_empty() {
                        settled.push(symbol);
                    } else if links.is_production(at) {
                        report.findings.push(ImpactFinding::UnlinkedSymbol {
                            path: symbol.path.clone(),
                            symbol: symbol.qualified_name.clone(),
                            changed_lines: range,
                        });
                        settled.push(symbol);
                    } else if links.is_behaviour(at) {
                        // A generated function: callers are the only route to its tests.
                        generated.insert((symbol.path.clone(), symbol.qualified_name.clone()));
                    }
                    let had_link = is_test(symbol) || !ids.is_empty();
                    if let Some(rest) =
                        head_links.filter(|_| side == RevisionSide::Base && had_link)
                    {
                        let lost = lost_link(&head_tree, rest, &changes, symbol, range);
                        report.findings.extend(lost);
                    }
                    report.findings.extend(links.unbound_id_findings(at));
                    let named = links
                        .verified_ids(at)
                        .into_iter()
                        .chain(ids.iter().copied());
                    report.findings.extend(named.filter_map(|id| {
                        spec_ids.finding(&symbol.path, id, &symbol.qualified_name, side)
                    }));
                    for id in ids {
                        let Some(matches) = lookup.search(id, &mut report.findings) else {
                            continue;
                        };
                        let reason = ImpactReason::ImplementedId {
                            changed_path: path.to_owned(),
                            changed_lines: range,
                            implementation_path: symbol.path.clone(),
                            implementation: symbol.qualified_name.clone(),
                            trace_id: id.to_owned(),
                        };
                        for test in &matches.verifies {
                            select(&test.path, &test.symbol, reason.clone());
                        }
                        for other in matches
                            .implements
                            .iter()
                            .filter(|edge| !links::is_own(symbol, side, edge))
                        {
                            related.insert((
                                other.path.clone(),
                                other.symbol.clone(),
                                id.to_owned(),
                                reason.clone(),
                            ));
                        }
                    }
                }
                let open = completeness::open_lines(range, &settled, layout);
                report
                    .unmapped_changes
                    .extend(open.into_iter().map(|lines| UnmappedChange {
                        path: path.to_owned(),
                        side,
                        lines,
                    }));
            }
        }
    }
    if let Some(depth_limit) = input.caller_search_depth {
        #[cfg(feature = "rust-symbols")]
        let caller_data = caller_call_graph(&head_extraction);
        #[cfg(not(feature = "rust-symbols"))]
        let caller_data = caller_call_graph_unavailable(&head_extraction);
        #[cfg(feature = "go-symbols")]
        let go_calls = go_calls::call_graph(&head_tree);
        // Without the extractor there is no Go symbol to search for.
        #[cfg(not(feature = "go-symbols"))]
        let go_calls = CallerCallGraph::new(".");
        let mut unlinked: BTreeSet<(String, String)> = report
            .findings
            .iter()
            .filter_map(|finding| match finding {
                ImpactFinding::UnlinkedSymbol { path, symbol, .. } => {
                    Some((path.clone(), symbol.clone()))
                }
                _ => None,
            })
            .collect();
        unlinked.append(&mut generated);
        let mut searched = BTreeSet::new();
        // A function that the change only shortens is changed on the base side alone.
        let (in_head, in_base): (Vec<_>, Vec<_>) = report
            .changed_symbols
            .iter()
            .filter(|changed| {
                changed.kind == SymbolKind::Function.as_str()
                    && unlinked.contains(&(changed.path.clone(), changed.name.clone()))
            })
            .partition(|changed| changed.side == RevisionSide::Head);
        for changed in in_head.into_iter().chain(in_base) {
            let Some(symbol) = head_tree
                .named(&changed.path, &changed.name)
                .find(|symbol| {
                    symbol.kind.carries_implements() && head_tree.implemented_ids(symbol).is_empty()
                })
            else {
                continue;
            };
            if !searched.insert((&changed.path, &changed.name)) {
                continue;
            }
            let calls = match symbol.language {
                SourceLanguage::Rust => Some(&caller_data),
                SourceLanguage::Go => Some(&go_calls),
                _ => None,
            };
            let search = match calls {
                Some(calls) => search_callers(symbol, depth_limit, &head_graph, calls),
                None => callers_not_searched(symbol, depth_limit),
            };
            if search.status != CallerSearchStatus::Searched
                || search.truncated
                || !search.unresolved_calls.is_empty()
            {
                report.findings.push(ImpactFinding::CallerSearchIncomplete {
                    path: changed.path.clone(),
                    symbol: changed.name.clone(),
                });
            }
            for caller in &search.linked_callers {
                for trace_id in &caller.linked_ids {
                    if let Some(matches) = lookup.search(trace_id, &mut report.findings) {
                        for test in &matches.verifies {
                            selected
                                .entry((test.path.clone(), test.symbol.clone()))
                                .or_default()
                                .insert(ImpactReason::CallerFollowing {
                                    changed_path: changed.path.clone(),
                                    changed_lines: changed.lines,
                                    changed_symbol: changed.name.clone(),
                                    call_path: caller.call_path.clone(),
                                    trace_id: trace_id.clone(),
                                });
                        }
                    }
                }
                if let Some(test_symbol) = head_extraction.symbols.iter().find(|candidate| {
                    candidate.path == caller.path
                        && candidate.qualified_name == caller.symbol
                        && candidate.kind == SymbolKind::TestFunction
                }) {
                    let verifies: BTreeSet<&str> = head_graph
                        .verifies
                        .iter()
                        .filter(|edge| edge.symbol_id == test_symbol.id)
                        .map(|edge| edge.trace_id.as_str())
                        .collect();
                    if !verifies.is_empty() {
                        let reasons = selected
                            .entry((caller.path.clone(), caller.symbol.clone()))
                            .or_default();
                        for trace_id in verifies {
                            reasons.insert(ImpactReason::CallerFollowing {
                                changed_path: changed.path.clone(),
                                changed_lines: changed.lines,
                                changed_symbol: changed.name.clone(),
                                call_path: caller.call_path.clone(),
                                trace_id: trace_id.to_string(),
                            });
                        }
                    }
                }
            }
            report.caller_searches.push(search);
        }
    }
    report.selected_tests = selected
        .into_iter()
        .map(|((path, name), reasons)| {
            let (filter, not_runnable) = filter::test_filter(&head_tree, &path, &name);
            SelectedTest {
                path,
                name,
                filter,
                not_runnable,
                reasons: reasons.into_iter().collect(),
            }
        })
        .collect();
    report.related_implementations = related
        .into_iter()
        .map(|(path, name, trace_id, reason)| RelatedImplementation {
            path,
            name,
            trace_id,
            reason,
        })
        .collect();
    report.selection_complete = completeness::is_complete(&report);
    report
        .changed_files
        .sort_by(|a, b| (&a.path, a.side).cmp(&(&b.path, b.side)));
    report.changed_files.dedup();
    report.changed_symbols.sort_by(|a, b| {
        (&a.path, a.lines.start, &a.name, a.side).cmp(&(&b.path, b.lines.start, &b.name, b.side))
    });
    report
        .unmapped_changes
        .sort_by(|a, b| (&a.path, a.side, a.lines).cmp(&(&b.path, b.side, b.lines)));
    report
        .findings
        .sort_by_key(|item| serde_json::to_string(item).unwrap_or_default());
    report.findings.dedup();
    report.caller_searches.sort_by(|left, right| {
        (&left.changed_path, &left.changed_symbol)
            .cmp(&(&right.changed_path, &right.changed_symbol))
    });
    Ok(report)
}

/// Whether a runner runs `symbol` itself. A Rust benchmark or fuzz target is a program
/// of its own.
fn is_test(symbol: &Symbol) -> bool {
    symbol.kind == SymbolKind::TestFunction
        || symbol.language == SourceLanguage::Go && symbol.kind.binds_trace_ids()
}

fn layout_of(tree: &Tree, path: &str) -> Layout {
    tree.parts(path)
        .and_then(|parts| Some(Layout::new(parts.file?, &parts.symbols)))
        .unwrap_or_default()
}

fn shared_code_finding(symbol: &Symbol, side: RevisionSide, range: LineRange) -> ImpactFinding {
    ImpactFinding::SharedTestCodeChanged {
        path: symbol.path.clone(),
        side,
        symbol: symbol.qualified_name.clone(),
        changed_lines: range,
    }
}

/// The finding for a base-side test or linked symbol whose tag or test syntax the
/// change deletes, so that what the head file `links` holds of it has no link. A
/// head symbol with changed lines of its own is judged by those.
#[implements("FR-099-AC-7", "FR-099-AC-25")]
fn lost_link(
    head: &Tree,
    links: &FileLinks,
    changes: &[&FileChange],
    symbol: &Symbol,
    range: LineRange,
) -> Option<ImpactFinding> {
    let same = links.named(&symbol.qualified_name);
    let is_kept = same.iter().any(|at| {
        let rest = links.symbol(*at);
        rest.kind == SymbolKind::TestFunction || !head.implemented_ids(rest).is_empty()
    });
    let is_lost = same.iter().any(|at| {
        let mut lines = changes.iter().filter_map(|change| change.head);
        links.is_production(*at) && !lines.any(|lines| links::overlaps(links.symbol(*at), lines))
    });
    (is_lost && !is_kept).then(|| ImpactFinding::UnlinkedSymbol {
        path: symbol.path.clone(),
        symbol: symbol.qualified_name.clone(),
        changed_lines: range,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SymbolKey {
    path: String,
    name: String,
}

impl SymbolKey {
    fn from_symbol(symbol: &Symbol) -> Self {
        Self {
            path: symbol.path.clone(),
            name: symbol.qualified_name.clone(),
        }
    }

    fn display(&self) -> String {
        format!("{}::{}", self.path, self.name)
    }
}

#[derive(Debug, Clone)]
#[cfg(feature = "rust-symbols")]
struct ParsedCall<'s> {
    caller: Rc<SymbolKey>,
    /// The bytes of the call.
    call: Range<usize>,
    /// The callee as the source has it, or `...` and its last name.
    written: Cow<'s, str>,
    /// The text of a callee that is a path.
    callee_path: Option<&'s str>,
    callee_hint: Option<String>,
    line: usize,
    unresolved_reason: Option<&'static str>,
}

#[derive(Debug, Clone)]
struct CallerEdge {
    caller: Rc<SymbolKey>,
}

#[derive(Debug, Clone)]
struct UnresolvedCall<'a> {
    caller: Rc<SymbolKey>,
    written: Cow<'a, str>,
    hint: Option<String>,
    line: usize,
    reason: &'static str,
}

#[derive(Debug)]
struct CallerCallGraph<'a> {
    /// What parts the last name of a symbol from those before it.
    separator: &'static str,
    callers_by_callee: BTreeMap<SymbolKey, Vec<CallerEdge>>,
    unresolved: Vec<UnresolvedCall<'a>>,
    symbols_by_file: BTreeMap<String, Vec<&'a Symbol>>,
}

impl CallerCallGraph<'_> {
    fn new(separator: &'static str) -> Self {
        Self {
            separator,
            callers_by_callee: BTreeMap::new(),
            unresolved: Vec::new(),
            symbols_by_file: BTreeMap::new(),
        }
    }

    /// Order the callers of each function, each of them once.
    fn sort_callers(&mut self) {
        for callers in self.callers_by_callee.values_mut() {
            callers.sort_by(|left, right| left.caller.cmp(&right.caller));
            callers.dedup_by(|left, right| left.caller == right.caller);
        }
    }

    /// The last name of a symbol, as a call writes it.
    fn last_name<'n>(&self, name: &'n str) -> &'n str {
        name.rsplit(self.separator).next().unwrap_or(name)
    }
}

#[implements("FR-099-AC-9")]
#[cfg(feature = "rust-symbols")]
fn caller_call_graph<'a>(extraction: &'a SymbolExtraction) -> CallerCallGraph<'a> {
    let mut graph = CallerCallGraph::new("::");
    let mut functions_by_path: BTreeMap<String, Vec<&Symbol>> = BTreeMap::new();
    for symbol in extraction
        .symbols
        .iter()
        .filter(|symbol| symbol.language == SourceLanguage::Rust)
    {
        graph
            .symbols_by_file
            .entry(symbol.path.clone())
            .or_default()
            .push(symbol);
        if matches!(
            symbol.kind,
            SymbolKind::Function | SymbolKind::TestFunction | SymbolKind::Benchmark
        ) {
            functions_by_path
                .entry(symbol.qualified_name.clone())
                .or_default()
                .push(symbol);
        }
    }
    let functions = FunctionPaths::new(&functions_by_path);
    for file in &extraction.files {
        if file.language != SourceLanguage::Rust {
            continue;
        }
        let Ok(parsed) = parse_file(CodeLanguage::Rust, &file.path, &file.source) else {
            continue;
        };
        if parsed.diagnostic().is_some() {
            continue;
        }
        let file_symbols = graph
            .symbols_by_file
            .get(&file.path)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let aliases = import_aliases(parsed.root_node(), &file.source);
        let mut scopes: Option<(Rc<SymbolKey>, Vec<usize>)> = None;
        for call in collect_calls(parsed.root_node(), &file.source, file_symbols) {
            let Some(callee_path) = call.callee_path.map(normalize_call_path) else {
                graph.unresolved.push(UnresolvedCall {
                    caller: call.caller,
                    written: call.written,
                    hint: call.callee_hint,
                    line: call.line,
                    reason: call.unresolved_reason.unwrap_or("dynamic-callee"),
                });
                continue;
            };
            if let Some(target) = aliases.get(&callee_path) {
                graph.unresolved.push(UnresolvedCall {
                    caller: call.caller,
                    written: call.written,
                    hint: target.rsplit("::").next().map(str::to_string),
                    line: call.line,
                    reason: "import-alias-call",
                });
                continue;
            }
            let (_, scopes) = match &mut scopes {
                Some(known) if Rc::ptr_eq(&known.0, &call.caller) => known,
                other => {
                    other.insert((Rc::clone(&call.caller), functions.scopes(&call.caller.name)))
                }
            };
            match functions.resolve(&callee_path, scopes) {
                Ok(callee) => graph
                    .callers_by_callee
                    .entry(SymbolKey::from_symbol(callee))
                    .or_default()
                    .push(CallerEdge {
                        caller: call.caller,
                    }),
                Err(reason) => graph.unresolved.push(UnresolvedCall {
                    caller: call.caller,
                    written: call.written,
                    hint: call.callee_hint,
                    line: call.line,
                    reason,
                }),
            }
        }
    }
    graph.sort_callers();
    graph
}

#[implements("FR-099-AC-9")]
#[cfg(not(feature = "rust-symbols"))]
fn caller_call_graph_unavailable(_extraction: &SymbolExtraction) -> CallerCallGraph<'_> {
    // Rust extraction records its language as unavailable in this build. An
    // empty graph avoids guessing callers; `analyze` retains that incomplete
    // status through the extraction finding.
    CallerCallGraph::new("::")
}

/// How many bytes of a file's callees that hold other calls are kept. In
/// `a().b().c()` each callee repeats the one before it, so all of them together
/// take the square of the length of a chain.
#[cfg(feature = "rust-symbols")]
const MAX_REPEATED_TEXT: usize = 1 << 20;

/// Every call inside a function of the file, in source order.
#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9", "FR-099-AC-22", "FR-051-AC-75")]
fn collect_calls<'s>(root: Node, source: &'s str, symbols: &[&Symbol]) -> Vec<ParsedCall<'s>> {
    /// What encloses a node.
    #[derive(Clone, Default)]
    struct Here<'t> {
        owner: Option<Rc<SymbolKey>>,
        /// The callee that the parent calls, and the call whose callee holds the
        /// parent, as its index in `calls`.
        callee: Option<(Node<'t>, usize)>,
        inside: Option<usize>,
        binder: InBinder<'t>,
    }
    // By its line and column, the first function there.
    let functions: BTreeMap<(usize, usize), &Symbol> = symbols
        .iter()
        .rev()
        .filter(|symbol| {
            matches!(
                symbol.kind,
                SymbolKind::Function | SymbolKind::TestFunction | SymbolKind::Benchmark
            )
        })
        .map(|symbol| ((symbol.line, symbol.column), *symbol))
        .collect();
    let mut calls: Vec<ParsedCall> = Vec::new();
    // Whether the callee of each call holds another call.
    let mut holds_call: Vec<bool> = Vec::new();
    let mut bindings = Bindings::default();
    descend(root, Here::default(), |place, here| {
        let node = place.node();
        let mut below = Here {
            binder: bindings.note(place, &here.binder, source),
            owner: here.owner.clone(),
            callee: None,
            inside: match here.callee {
                Some((callee, call)) if callee == node => Some(call),
                _ => here.inside,
            },
        };
        if node.kind() == "function_item" {
            let line = node.start_position().row + 1;
            let column = node.start_position().column + 1;
            if let Some(symbol) = functions.get(&(line, column)) {
                below.owner = Some(Rc::new(SymbolKey::from_symbol(symbol)));
            }
        }
        if let ("call_expression", Some(caller), Some(function)) = (
            node.kind(),
            &here.owner,
            node.child_by_field_name("function"),
        ) {
            let (callee_path, callee_hint, unresolved_reason) = call_path(function, source);
            below.callee = Some((function, calls.len()));
            if let Some(outer) = below.inside {
                holds_call[outer] = true;
            }
            holds_call.push(false);
            let written = source.get(function.byte_range()).unwrap_or_default();
            calls.push(ParsedCall {
                caller: Rc::clone(caller),
                call: node.byte_range(),
                written: Cow::Borrowed(written.trim()),
                callee_path,
                callee_hint,
                line: node.start_position().row + 1,
                unresolved_reason,
            });
        }
        Below::Named(below)
    });

    let bindings = bindings.sorted();
    let mut left = MAX_REPEATED_TEXT;
    // From the last call on, so that a callee comes after those inside it.
    for (call, holds_call) in calls.iter_mut().zip(holds_call).rev() {
        if holds_call {
            if let Some(rest) = left.checked_sub(call.written.len()) {
                left = rest;
            } else {
                let name = call.callee_hint.as_deref().unwrap_or_default();
                call.written = Cow::Owned(format!("...{name}"));
                if call.callee_path.take().is_some() {
                    call.unresolved_reason = Some("no-exact-symbol-path");
                }
                continue;
            }
        }
        if call
            .callee_path
            .is_some_and(|path| !path.contains("::") && bindings.hold(path, &call.call))
        {
            call.callee_path = None;
            call.unresolved_reason = Some("local-binding-shadows-symbol");
        }
    }
    calls
}

/// Where each name bound by a pattern is in scope, as byte ranges of the source.
#[cfg(feature = "rust-symbols")]
#[derive(Default)]
struct Bindings<'s> {
    scopes: BTreeMap<&'s str, Vec<Range<usize>>>,
    binders: Vec<Binder>,
    /// The names and binders that need no second look, with whether the name
    /// stood in the pattern of a `let` condition.
    seen: BTreeSet<(&'s str, usize, bool)>,
}

/// A node whose identifiers are names that hold elsewhere: the pattern of a
/// `let`, `for` or match arm, the parameters of a function or closure, or the
/// condition of an `if` or `while`.
#[cfg(feature = "rust-symbols")]
struct Binder {
    /// Where the names hold.
    scope: Range<usize>,
    /// Whether it is a condition, which binds only what a `let` pattern in it names.
    is_condition: bool,
    /// The binder around it, as its index in [`Bindings`].
    outer: Option<usize>,
}

/// Where a node stands among the binders.
#[cfg(feature = "rust-symbols")]
#[derive(Clone, Copy, Default)]
struct InBinder<'t> {
    /// The innermost binder around the node, as its index in [`Bindings`].
    innermost: Option<usize>,
    /// The child of the parent that is a binder, with its index.
    next: Option<(Node<'t>, usize)>,
    /// The child of the parent that is the pattern of a `let` condition.
    pattern: Option<Node<'t>>,
    /// Whether the node stands in such a pattern.
    in_pattern: bool,
}

#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9")]
impl<'s> Bindings<'s> {
    /// Record what the node at `place` binds, which stands at `here` among the
    /// binders. Returns where its children stand.
    fn note<'t>(
        &mut self,
        place: Place<'_, 't>,
        here: &InBinder<'t>,
        source: &'s str,
    ) -> InBinder<'t> {
        let node = place.node();
        let innermost = match here.next {
            Some((binder, index)) if binder == node => Some(index),
            _ => here.innermost,
        };
        let in_pattern = here.in_pattern || here.pattern == Some(node);
        if node.kind() == "identifier" {
            let name = source.get(node.byte_range()).unwrap_or_default();
            let mut around = innermost;
            // What was seen in one binder was seen in all around it.
            while let Some(index) = around.filter(|i| self.seen.insert((name, *i, in_pattern))) {
                let binder = &self.binders[index];
                if in_pattern || !binder.is_condition {
                    let scopes = self.scopes.entry(name).or_default();
                    scopes.push(binder.scope.clone());
                }
                around = binder.outer;
            }
        }
        let next = binder(place).map(|(child, scope)| {
            self.binders.push(Binder {
                scope,
                is_condition: matches!(node.kind(), "if_expression" | "while_expression"),
                outer: innermost,
            });
            (child, self.binders.len() - 1)
        });
        let pattern = Some(node)
            .filter(|node| node.kind() == "let_condition")
            .and_then(|node| node.child_by_field_name("pattern"));
        InBinder {
            innermost,
            next,
            pattern,
            in_pattern,
        }
    }

    /// The same scopes by their start, each ending where the last of those that
    /// start no later ends.
    fn sorted(mut self) -> Self {
        for scopes in self.scopes.values_mut() {
            scopes.sort_unstable_by_key(|scope| scope.start);
            let mut end = 0;
            for scope in scopes {
                end = end.max(scope.end);
                scope.end = end;
            }
        }
        self
    }

    /// Whether `name` is bound over the whole of `span`. Needs [`Self::sorted`].
    fn hold(&self, name: &str, span: &Range<usize>) -> bool {
        self.scopes.get(name).is_some_and(|scopes| {
            let after = scopes.partition_point(|scope| scope.start <= span.start);
            after > 0 && span.end <= scopes[after - 1].end
        })
    }
}

/// The child of the node at `place` that binds names, and where they hold.
#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9")]
fn binder<'t>(place: Place<'_, 't>) -> Option<(Node<'t>, Range<usize>)> {
    let node = place.node();
    let field = |name| node.child_by_field_name(name);
    let (child, holds) = match node.kind() {
        "let_declaration" => {
            let block = place.parent()?.node();
            let scope = node.end_byte()..block.end_byte();
            return (block.kind() == "block").then_some((field("pattern")?, scope));
        }
        "match_arm" => {
            let pattern = field("pattern")?;
            return Some((pattern, pattern.end_byte()..node.end_byte()));
        }
        "function_item" => (field("parameters"), field("body")),
        "closure_expression" => {
            let mut cursor = node.walk();
            let parameters = field("parameters").or_else(|| {
                node.named_children(&mut cursor)
                    .find(|child| child.kind() == "closure_parameters")
            });
            (parameters, field("body"))
        }
        "for_expression" => (field("pattern"), field("body")),
        "if_expression" => (field("condition"), field("consequence")),
        "while_expression" => (field("condition"), field("body")),
        _ => return None,
    };
    Some((child?, holds?.byte_range()))
}

#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9")]
fn import_aliases(root: Node, source: &str) -> BTreeMap<String, String> {
    let mut aliases = BTreeMap::new();
    descend(root, (), |place, ()| {
        let node = place.node();
        if node.kind() == "use_declaration" {
            if let Some(text) = source.get(node.start_byte()..node.end_byte()) {
                let declaration = text
                    .trim()
                    .strip_prefix("use ")
                    .unwrap_or(text.trim())
                    .trim_end_matches(';')
                    .trim();
                if !declaration.contains('{') && !declaration.contains('*') {
                    let (target, alias) = match declaration.split_once(" as ") {
                        Some((target, alias)) => (target.trim(), alias.trim()),
                        None => (
                            declaration,
                            declaration
                                .rsplit("::")
                                .next()
                                .unwrap_or(declaration)
                                .trim(),
                        ),
                    };
                    let target = normalize_call_path(target);
                    let alias: String = alias
                        .chars()
                        .filter(|character| !character.is_whitespace())
                        .collect();
                    if !target.is_empty() && !alias.is_empty() {
                        aliases.insert(alias, target);
                    }
                }
            }
        }
        Below::Named(())
    });
    aliases
}

#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9")]
fn call_path<'s>(
    node: Node,
    source: &'s str,
) -> (Option<&'s str>, Option<String>, Option<&'static str>) {
    match node.kind() {
        "identifier" | "scoped_identifier" | "scoped_type_identifier" => {
            let Some(text) = source.get(node.start_byte()..node.end_byte()) else {
                return (None, None, Some("invalid-callee-span"));
            };
            let hint = text.rsplit("::").next().map(normalize_call_path);
            (Some(text), hint, None)
        }
        "generic_function" => match node.child_by_field_name("function") {
            Some(function) => call_path(function, source),
            None => (None, None, Some("unreadable-generic-callee")),
        },
        "field_expression" => {
            let hint = node
                .child_by_field_name("field")
                .and_then(|field| source.get(field.start_byte()..field.end_byte()))
                .map(str::to_string);
            (None, hint, Some("method-call-needs-type-resolution"))
        }
        _ => (None, None, Some("dynamic-or-unsupported-callee")),
    }
}

#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9")]
fn normalize_call_path(text: &str) -> String {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let mut normalized = String::with_capacity(text.len());
    for part in text.split_whitespace() {
        // A space stays only where it parts two words.
        if normalized.ends_with(is_word) && part.starts_with(is_word) {
            normalized.push(' ');
        }
        normalized.push_str(part);
    }
    normalized
}

/// The functions by the segments of their paths.
#[cfg(feature = "rust-symbols")]
struct FunctionPaths<'a> {
    /// By a segment and the number of the path before it, the number of the path
    /// that ends with the segment. The empty path is 0.
    longer: BTreeMap<&'a str, BTreeMap<usize, usize>>,
    /// The functions of each path.
    functions: Vec<&'a [&'a Symbol]>,
}

#[cfg(feature = "rust-symbols")]
#[implements("FR-099-AC-9", "FR-099-AC-22")]
impl<'a> FunctionPaths<'a> {
    fn new(functions_by_path: &'a BTreeMap<String, Vec<&'a Symbol>>) -> Self {
        let mut paths = Self {
            longer: BTreeMap::new(),
            functions: vec![&[]],
        };
        for (path, functions) in functions_by_path {
            let mut number = 0;
            for segment in path.split("::") {
                let longer = paths.longer.entry(segment).or_default();
                number = *longer.entry(number).or_insert_with(|| {
                    paths.functions.push(&[]);
                    paths.functions.len() - 1
                });
            }
            paths.functions[number] = functions;
        }
        paths
    }

    /// The numbers of the path of a function and of each scope around it, from the
    /// empty path on.
    fn scopes(&self, function: &str) -> Vec<usize> {
        let mut scopes = vec![0];
        for segment in function.split("::") {
            let longer = self.longer.get(segment);
            match longer.and_then(|longer| longer.get(scopes.last()?)) {
                Some(number) => scopes.push(*number),
                None => break,
            }
        }
        scopes
    }

    /// The function that `callee` names in the innermost of `scopes` that has one.
    fn resolve(&self, callee: &str, scopes: &[usize]) -> Result<&'a Symbol, &'static str> {
        let segments = callee.split("::").map(|segment| self.longer.get(segment));
        let Some(segments) = segments.collect::<Option<Vec<_>>>() else {
            return Err("no-exact-symbol-path");
        };
        for scope in scopes.iter().rev() {
            let mut segments = segments.iter();
            let number = segments.try_fold(*scope, |number, longer| longer.get(&number).copied());
            match number.map_or(&[][..], |number| self.functions[number]) {
                [] => {}
                [function] => return Ok(function),
                _ => return Err("ambiguous-symbol-path"),
            }
        }
        Err("no-exact-symbol-path")
    }
}

/// The caller-search result of a symbol in a language without a call graph.
#[implements("FR-099-AC-16", "FR-099-AC-21")]
fn callers_not_searched(changed: &Symbol, depth_limit: usize) -> CallerSearch {
    CallerSearch {
        changed_path: changed.path.clone(),
        changed_symbol: changed.qualified_name.clone(),
        status: CallerSearchStatus::LanguageNotSearched,
        depth_limit,
        linked_callers: Vec::new(),
        unresolved_calls: Vec::new(),
        truncated: false,
    }
}

#[implements("FR-099-AC-9", "FR-099-AC-32")]
fn search_callers(
    changed: &Symbol,
    depth_limit: usize,
    graph: &crate::symbols::trace::SymbolGraph,
    calls: &CallerCallGraph,
) -> CallerSearch {
    let start = Rc::new(SymbolKey::from_symbol(changed));
    let mut frontier = vec![(start.clone(), vec![start.clone()])];
    let mut visited = BTreeSet::from([start.clone()]);
    let mut reached = Vec::new();
    let mut unresolved = BTreeSet::new();
    let mut truncated = false;

    if depth_limit == 0 {
        let target_name = calls.last_name(&start.name);
        for call in calls
            .unresolved
            .iter()
            .filter(|call| call.hint.as_deref() == Some(target_name))
        {
            unresolved.insert(UnresolvedCallSite {
                path: call.caller.path.clone(),
                caller: call.caller.name.clone(),
                line: call.line,
                callee: call.written.to_string(),
                reason: call.reason.to_string(),
            });
        }
        truncated = calls
            .callers_by_callee
            .get(&*start)
            .is_some_and(|callers| !callers.is_empty())
            || !unresolved.is_empty();
        return CallerSearch {
            changed_path: changed.path.clone(),
            changed_symbol: changed.qualified_name.clone(),
            status: CallerSearchStatus::Searched,
            depth_limit,
            linked_callers: reached,
            unresolved_calls: unresolved.into_iter().collect(),
            truncated,
        };
    }

    for depth in 1..=depth_limit {
        let mut next_frontier = Vec::new();
        let mut linked_at_depth = Vec::new();
        for (target, path) in frontier {
            let target_name = calls.last_name(&target.name);
            for call in calls
                .unresolved
                .iter()
                .filter(|call| call.hint.as_deref() == Some(target_name))
            {
                unresolved.insert(UnresolvedCallSite {
                    path: call.caller.path.clone(),
                    caller: call.caller.name.clone(),
                    line: call.line,
                    callee: call.written.to_string(),
                    reason: call.reason.to_string(),
                });
            }
            for edge in calls.callers_by_callee.get(&*target).into_iter().flatten() {
                if !visited.insert(edge.caller.clone()) {
                    continue;
                }
                let Some(caller_symbol) = calls
                    .symbols_by_file
                    .get(&edge.caller.path)
                    .into_iter()
                    .flatten()
                    .find(|symbol| symbol.qualified_name == edge.caller.name)
                else {
                    continue;
                };
                let linked_ids: BTreeSet<String> = graph
                    .implements
                    .iter()
                    .filter(|relation| relation.symbol_id == caller_symbol.id)
                    .map(|relation| relation.trace_id.clone())
                    .collect();
                if !linked_ids.is_empty() {
                    let mut call_path: Vec<String> = path.iter().map(|key| key.display()).collect();
                    call_path.push(edge.caller.display());
                    call_path.reverse();
                    linked_at_depth.push(LinkedCaller {
                        path: caller_symbol.path.clone(),
                        symbol: caller_symbol.qualified_name.clone(),
                        depth,
                        linked_ids: linked_ids.into_iter().collect(),
                        call_path,
                    });
                } else {
                    let mut next_path = path.clone();
                    next_path.push(edge.caller.clone());
                    next_frontier.push((edge.caller.clone(), next_path));
                }
            }
        }
        if !linked_at_depth.is_empty() {
            reached = linked_at_depth;
            break;
        }
        if depth == depth_limit {
            truncated = next_frontier.iter().any(|(symbol, _)| {
                calls
                    .callers_by_callee
                    .get(&**symbol)
                    .is_some_and(|callers| !callers.is_empty())
            });
            break;
        }
        frontier = next_frontier;
        if frontier.is_empty() {
            break;
        }
    }

    reached.sort();
    CallerSearch {
        changed_path: changed.path.clone(),
        changed_symbol: changed.qualified_name.clone(),
        status: CallerSearchStatus::Searched,
        depth_limit,
        linked_callers: reached,
        unresolved_calls: unresolved.into_iter().collect(),
        truncated,
    }
}

#[implements("FR-099-AC-1")]
#[implements("FR-099-AC-8")]
#[implements("FR-099-AC-10")]
#[implements("FR-099-AC-12")]
fn extract_snapshot(
    snapshot: &SourceSnapshot,
    include: impl Fn(SourceLanguage) -> bool,
) -> SymbolExtraction {
    let mut all = SymbolExtraction::default();
    for (path, source) in &snapshot.files {
        let Some(language) = files::covered_language(path).filter(|language| include(*language))
        else {
            continue;
        };
        if is_ignored_go(path) {
            all.diagnostics.push(SymbolDiagnostic {
                path: path.clone(),
                reason: "the go command ignores `vendor`, `testdata` and names that start with `_`"
                    .to_owned(),
                severity: DiagnosticSeverity::Warning,
                unread: Some(UnreadReason::SourceKindNotRead),
            });
            continue;
        }
        let part = extract_file(path, language, source);
        all.symbols.extend(part.symbols);
        all.files.extend(part.files);
        all.diagnostics.extend(part.diagnostics);
        all.unavailable_languages.extend(part.unavailable_languages);
    }
    all.symbols.sort_by(|a, b| {
        (&a.path, a.line, &a.qualified_name).cmp(&(&b.path, b.line, &b.qualified_name))
    });
    all.files.sort_by(|a, b| a.path.cmp(&b.path));
    all.diagnostics
        .sort_by(|a, b| (&a.path, &a.reason).cmp(&(&b.path, &b.reason)));
    all.unavailable_languages.sort();
    all.unavailable_languages.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    fn snapshot(revision: &str, source: &str) -> SourceSnapshot {
        SourceSnapshot {
            revision: revision.into(),
            files: BTreeMap::from([("src/lib.rs".into(), source.into())]),
        }
    }
    fn run(base: &str, head: &str, change: FileChange) -> Result<ImpactReport, ImpactError> {
        let base = snapshot("base", base);
        let head = snapshot("head", head);
        analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[change],
            traceability: &TraceabilityModel::default(),
            available_spec_ids: &BTreeSet::new(),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
    }

    fn run_with_callers(source: &str, changed_lines: LineRange, depth: usize) -> ImpactReport {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let base = snapshot("base", "");
        let head = snapshot("head", source);
        let available = BTreeSet::from(["FR-099-AC-9".to_string()]);
        analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(changed_lines),
            }],
            traceability: model,
            available_spec_ids: &available,
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: Some(depth),
        })
        .unwrap()
    }

    fn model_with_implements_form(root: &std::path::Path) -> crate::Registry {
        let module = root.join("module");
        std::fs::create_dir_all(&module).unwrap();
        let manifest = serde_json::json!({
            "name": "impact-fixture", "version": "0.1.0", "artifact_types": [],
            "traceability": { "trace_tags": {
                "markers": [{
                    "name": "rust-trace", "language": "rust",
                    "pattern": r#"#\[trace\(([^)]*)\)\]"#,
                    "template": "#[trace({ids})]"
                }],
                "implements": [{
                    "name": "rust-implements", "language": "rust",
                    "pattern": r#"#\[implements\(([^)]*)\)\]"#,
                    "template": "#[implements({ids})]", "syntax": "rust_attribute"
                }]
            }}
        });
        std::fs::write(
            module.join("manifest.yaml"),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();
        crate::Registry::load_module(&module).unwrap()
    }

    #[cfg(not(feature = "rust-symbols"))]
    #[trace("FR-099-AC-9")]
    #[test]
    fn disabled_rust_symbols_keeps_caller_selection_incomplete() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller() { changed(); }\n",
            LineRange { start: 1, end: 1 },
            3,
        );

        assert!(!report.selection_complete);
        assert!(report.selected_tests.is_empty());
        assert!(report.caller_searches.is_empty());
        assert!(report.findings.iter().any(|finding| matches!(
            finding,
            ImpactFinding::LanguagesUnavailable { languages, .. }
                if languages == &["rust".to_string()]
        )));
    }

    #[trace("FR-099-AC-1")]
    #[trace("FR-099-AC-2")]
    #[test]
    fn maps_both_sides_and_reports_unmapped_ranges() {
        let report = run(
            "fn old() {}\n",
            "fn new() {}\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            },
        )
        .unwrap();
        assert_eq!(report.changed_symbols.len(), 2);
        let report = run(
            "use std::fmt;\n",
            "use std::fmt;\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            },
        )
        .unwrap();
        assert_eq!(report.unmapped_changes.len(), 2);
        let blank = run(
            "\n",
            "\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            },
        )
        .unwrap();
        assert_eq!(blank.unmapped_changes, []);
        let report = run(
            "use std::fmt;\nfn changed() {}\n",
            "use std::fmt;\nfn changed() {}\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 2 }),
                head: Some(LineRange { start: 1, end: 2 }),
            },
        )
        .unwrap();
        assert_eq!(
            report.unmapped_changes[0].lines,
            LineRange { start: 1, end: 1 }
        );
        let report = run(
            "mod outer { fn changed() {} }\n",
            "mod outer { fn changed() {} }\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            },
        )
        .unwrap();
        assert!(report
            .changed_symbols
            .iter()
            .any(|symbol| symbol.name == "outer"));
        assert!(report
            .changed_symbols
            .iter()
            .any(|symbol| symbol.name.ends_with("changed")));
    }

    #[trace("FR-099-AC-1")]
    #[test]
    fn missing_revision_is_an_error() {
        let head = snapshot("head", "fn changed() {}\n");
        let empty = BTreeSet::new();
        let result = analyze(ImpactInput {
            base: None,
            head: Some(&head),
            changes: &[],
            traceability: &TraceabilityModel::default(),
            available_spec_ids: &empty,
            unavailable_spec_ids: &empty,
            caller_search_depth: None,
        });
        assert_eq!(
            result,
            Err(ImpactError::UnavailableRevision { side: "base" })
        );
    }

    #[trace("FR-099-AC-3")]
    #[trace("FR-099-AC-5")]
    #[test]
    fn changed_test_gets_a_filter_and_direct_reason() {
        let report = run(
            "",
            "#[test]\nfn added_test() {}\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(LineRange { start: 1, end: 2 }),
            },
        )
        .unwrap();
        assert_eq!(report.selected_tests[0].filter.as_str(), Some("added_test"));
        assert!(matches!(
            report.selected_tests[0].reasons[0],
            ImpactReason::DirectTestChange { .. }
        ));
    }

    #[trace("FR-099-AC-3")]
    #[test]
    fn deleted_test_is_not_selected() {
        let report = run(
            "#[test]\nfn deleted_test() {}\n",
            "",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 2 }),
                head: None,
            },
        )
        .unwrap();
        assert!(report.selected_tests.is_empty());
    }

    #[trace("FR-099-AC-3")]
    #[trace("FR-099-AC-4")]
    #[test]
    fn changed_base_implementation_does_not_select_a_test_deleted_at_head() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let base = snapshot(
            "base",
            "#[implements(\"FR-099-AC-4\")]\nfn changed() {}\n#[test]\n#[trace(\"FR-099-AC-4\")]\nfn deleted_test() {}\n",
        );
        let head = snapshot(
            "head",
            "#[implements(\"FR-099-AC-4\")]\nfn changed() { let _ = 1; }\n",
        );
        let available = BTreeSet::from(["FR-099-AC-4".to_string()]);
        let unavailable = BTreeSet::new();
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 2, end: 2 }),
                head: Some(LineRange { start: 2, end: 2 }),
            }],
            traceability: model,
            available_spec_ids: &available,
            unavailable_spec_ids: &unavailable,
            caller_search_depth: None,
        })
        .unwrap();
        assert!(!report
            .selected_tests
            .iter()
            .any(|test| test.name == "deleted_test"));
    }

    #[trace("FR-099-AC-4")]
    #[trace("FR-099-AC-5")]
    #[trace("FR-099-AC-6")]
    #[test]
    fn exact_implemented_id_selects_tests_and_lists_twin_implementers() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let source = "#[implements(\"fr_099_ac_4\")]\nfn changed() {}\n#[implements(\"FR-099-AC-4\")]\nfn twin() {}\n#[test]\n#[trace(\"FR-099-AC-4\")]\nfn matching_test() {}\n#[test]\n#[trace(\"FR-099-AC-3\")]\nfn different_test() {}\n";
        let base = snapshot("base", "");
        let head = snapshot("head", source);
        let available = BTreeSet::from(["FR-099-AC-4".to_string(), "FR-099-AC-3".to_string()]);
        let unavailable = BTreeSet::new();
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(LineRange { start: 1, end: 2 }),
            }],
            traceability: model,
            available_spec_ids: &available,
            unavailable_spec_ids: &unavailable,
            caller_search_depth: None,
        })
        .unwrap();
        assert!(report
            .selected_tests
            .iter()
            .any(|test| test.name == "matching_test"));
        assert!(!report
            .selected_tests
            .iter()
            .any(|test| test.name == "different_test"));
        assert!(report
            .related_implementations
            .iter()
            .any(|item| item.name == "twin" && item.trace_id == "fr_099_ac_4"));
    }

    #[trace("FR-099-AC-6")]
    #[test]
    fn requirement_and_repository_prefixed_ids_remain_distinct() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let source = "#[implements(\"FR-099\")]\nfn requirement_impl() {}\n#[implements(\"FR-099-AC-4\")]\nfn criterion_impl() {}\n#[implements(\"FSpec-FR-099-AC-4\")]\nfn foreign_impl() {}\n#[test]\n#[trace(\"FR-099\")]\nfn requirement_test() {}\n#[test]\n#[trace(\"FR-099-AC-4\")]\nfn criterion_test() {}\n#[test]\n#[trace(\"FSpec-FR-099-AC-4\")]\nfn foreign_test() {}\n";
        let base = snapshot("base", "");
        let head = snapshot("head", source);
        let available = BTreeSet::from([
            "FR-099".to_string(),
            "FR-099-AC-4".to_string(),
            "FSpec-FR-099-AC-4".to_string(),
        ]);
        let unavailable = BTreeSet::new();
        let run_range = |start, end| {
            analyze(ImpactInput {
                base: Some(&base),
                head: Some(&head),
                changes: &[FileChange {
                    path: "src/lib.rs".into(),
                    base: None,
                    head: Some(LineRange { start, end }),
                }],
                traceability: model,
                available_spec_ids: &available,
                unavailable_spec_ids: &unavailable,
                caller_search_depth: None,
            })
            .unwrap()
        };

        let requirement = run_range(1, 2);
        assert_eq!(
            requirement
                .selected_tests
                .iter()
                .map(|test| test.name.as_str())
                .collect::<Vec<_>>(),
            ["requirement_test"]
        );
        let criterion = run_range(3, 4);
        assert_eq!(
            criterion
                .selected_tests
                .iter()
                .map(|test| test.name.as_str())
                .collect::<Vec<_>>(),
            ["criterion_test"]
        );
        assert!(!criterion
            .selected_tests
            .iter()
            .any(|test| test.name == "foreign_test"));
    }

    #[trace("FR-099-AC-8")]
    #[test]
    fn unlinked_code_is_reported_with_empty_test_selection() {
        let report = run(
            "fn helper() {}\n",
            "fn helper() { let _ = 1; }\n",
            FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            },
        )
        .unwrap();
        assert!(report.selected_tests.is_empty());
        assert!(report.findings.iter().any(|item| matches!(item, ImpactFinding::UnlinkedSymbol { symbol, .. } if symbol == "helper")));
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn direct_linked_caller_selects_its_verifying_test_with_path() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller() { changed(); }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn caller_test() { caller(); }\n",
            LineRange { start: 1, end: 1 },
            3,
        );
        let search = report.caller_searches.first().unwrap();
        assert_eq!(search.linked_callers.len(), 1);
        assert_eq!(search.linked_callers[0].symbol, "caller");
        assert_eq!(
            search.linked_callers[0].call_path,
            ["src/lib.rs::caller", "src/lib.rs::changed"]
        );
        let selected = report
            .selected_tests
            .iter()
            .find(|test| test.name == "caller_test")
            .unwrap();
        assert!(selected.reasons.iter().any(|reason| matches!(
            reason,
            ImpactReason::CallerFollowing { call_path, trace_id, .. }
                if call_path == &["src/lib.rs::caller", "src/lib.rs::changed"]
                    && trace_id == "FR-099-AC-9"
        )));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn verifying_relation_does_not_make_a_caller_an_implementation() {
        let report = run_with_callers(
            "fn changed() {}\n#[verifies(\"FR-099-AC-9\")]\nfn caller() { changed(); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report.caller_searches.first().unwrap();
        assert!(search.linked_callers.is_empty());
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn multi_step_search_returns_nearest_linked_caller() {
        let report = run_with_callers(
            "fn changed() {}\nfn middle() { changed(); }\n#[implements(\"FR-099-AC-9\")]\nfn linked() { middle(); }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn linked_test() { linked(); }\n",
            LineRange { start: 1, end: 1 },
            3,
        );
        let search = report.caller_searches.first().unwrap();
        assert_eq!(search.linked_callers.len(), 1);
        assert_eq!(search.linked_callers[0].symbol, "linked");
        assert_eq!(search.linked_callers[0].depth, 2);
        assert_eq!(
            search.linked_callers[0].call_path,
            [
                "src/lib.rs::linked",
                "src/lib.rs::middle",
                "src/lib.rs::changed"
            ]
        );
        assert!(report
            .selected_tests
            .iter()
            .any(|test| test.name == "linked_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn depth_limit_reports_truncation_without_selecting_farther_callers() {
        let report = run_with_callers(
            "fn changed() {}\nfn middle() { changed(); }\n#[implements(\"FR-099-AC-9\")]\nfn linked() { middle(); }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn linked_test() { linked(); }\n",
            LineRange { start: 1, end: 1 },
            1,
        );
        let search = report.caller_searches.first().unwrap();
        assert!(search.linked_callers.is_empty());
        assert!(search.truncated);
        assert!(report.findings.iter().any(|finding| matches!(
            finding,
            ImpactFinding::CallerSearchIncomplete { symbol, .. } if symbol == "changed"
        )));
        assert!(!report
            .selected_tests
            .iter()
            .any(|test| test.name == "linked_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn caller_cycle_is_visited_once_without_false_truncation() {
        let report = run_with_callers(
            "fn changed() { helper(); }\nfn helper() { changed(); }\n",
            LineRange { start: 1, end: 1 },
            4,
        );
        let search = report.caller_searches.first().unwrap();
        assert!(search.linked_callers.is_empty());
        assert!(!search.truncated);
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn trait_qualified_caller_path_matches_one_extracted_symbol() {
        let report = run_with_callers(
            "trait Operations { fn changed() {} }\n#[implements(\"FR-099-AC-9\")]\nfn caller() { Operations::changed(); }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn caller_test() { caller(); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report.caller_searches.first().unwrap();
        assert_eq!(search.linked_callers.len(), 1);
        assert_eq!(search.linked_callers[0].symbol, "caller");
        assert!(report
            .selected_tests
            .iter()
            .any(|test| test.name == "caller_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn dynamic_method_call_is_unresolved_and_keeps_search_incomplete() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller(receiver: impl std::fmt::Debug) { receiver.changed(); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report.caller_searches.first().unwrap();
        assert_eq!(search.unresolved_calls.len(), 1);
        assert_eq!(
            search.unresolved_calls[0].reason,
            "method-call-needs-type-resolution"
        );
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn imported_alias_call_is_reported_unresolved_for_original_target() {
        let report = run_with_callers(
            "mod remote { pub fn changed() {} }\nuse remote::changed as renamed;\n#[implements(\"FR-099-AC-9\")]\nfn caller() { renamed(); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report
            .caller_searches
            .iter()
            .find(|search| search.changed_symbol == "remote::changed")
            .unwrap();
        assert!(search.unresolved_calls.iter().any(|call| {
            call.caller == "caller"
                && call.callee == "renamed"
                && call.reason == "import-alias-call"
        }));
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn local_closure_shadowing_is_unresolved_and_does_not_select_unrelated_test() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller() { let changed = || {}; changed(); }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn caller_test() { caller(); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report
            .caller_searches
            .iter()
            .find(|search| search.changed_symbol == "changed")
            .unwrap();
        assert!(search.linked_callers.is_empty());
        assert!(search.unresolved_calls.iter().any(|call| {
            call.caller == "caller"
                && call.callee == "changed"
                && call.reason == "local-binding-shadows-symbol"
        }));
        assert!(!report
            .selected_tests
            .iter()
            .any(|test| test.name == "caller_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn if_let_binding_shadowing_is_unresolved_and_does_not_select_unrelated_test() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller(value: Option<fn()>) { if let Some(changed) = value { changed(); } }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn caller_test() { caller(None); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report
            .caller_searches
            .iter()
            .find(|search| search.changed_symbol == "changed")
            .unwrap();
        assert!(search.linked_callers.is_empty());
        assert!(search.unresolved_calls.iter().any(|call| {
            call.caller == "caller"
                && call.callee == "changed"
                && call.reason == "local-binding-shadows-symbol"
        }));
        assert!(!report
            .selected_tests
            .iter()
            .any(|test| test.name == "caller_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn if_let_initializer_resolves_before_binding_then_body_is_unresolved() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller() { if let Some(changed) = changed() { changed(); } }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn caller_test() { caller(); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report
            .caller_searches
            .iter()
            .find(|search| search.changed_symbol == "changed")
            .unwrap();
        assert_eq!(search.linked_callers.len(), 1);
        assert_eq!(search.linked_callers[0].symbol, "caller");
        assert_eq!(search.unresolved_calls.len(), 1);
        assert_eq!(search.unresolved_calls[0].callee, "changed");
        assert_eq!(
            search.unresolved_calls[0].reason,
            "local-binding-shadows-symbol"
        );
        assert!(report
            .selected_tests
            .iter()
            .any(|test| test.name == "caller_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn match_arm_binding_shadowing_is_unresolved_and_does_not_select_unrelated_test() {
        let report = run_with_callers(
            "fn changed() {}\n#[implements(\"FR-099-AC-9\")]\nfn caller(value: Option<fn()>) { match value { Some(changed) => changed(), None => {} } }\n#[test]\n#[trace(\"FR-099-AC-9\")]\nfn caller_test() { caller(None); }\n",
            LineRange { start: 1, end: 1 },
            2,
        );
        let search = report
            .caller_searches
            .iter()
            .find(|search| search.changed_symbol == "changed")
            .unwrap();
        assert!(search.linked_callers.is_empty());
        assert!(search.unresolved_calls.iter().any(|call| {
            call.caller == "caller"
                && call.callee == "changed"
                && call.reason == "local-binding-shadows-symbol"
        }));
        assert!(!report
            .selected_tests
            .iter()
            .any(|test| test.name == "caller_test"));
    }

    #[trace("FR-099-AC-9")]
    #[test]
    fn duplicate_extracted_paths_make_the_caller_ambiguous() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let base = SourceSnapshot {
            revision: "base".into(),
            files: BTreeMap::from([
                ("src/a.rs".into(), "fn changed() {}\n".into()),
                ("src/b.rs".into(), "fn changed() {}\n".into()),
                (
                    "src/lib.rs".into(),
                    "#[implements(\"FR-099-AC-9\")]\nfn caller() { changed(); }\n".into(),
                ),
            ]),
        };
        let head = SourceSnapshot {
            revision: "head".into(),
            files: BTreeMap::from([
                ("src/a.rs".into(), "fn changed() { let _ = 1; }\n".into()),
                ("src/b.rs".into(), "fn changed() {}\n".into()),
                (
                    "src/lib.rs".into(),
                    "#[implements(\"FR-099-AC-9\")]\nfn caller() { changed(); }\n".into(),
                ),
            ]),
        };
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/a.rs".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            }],
            traceability: model,
            available_spec_ids: &BTreeSet::from(["FR-099-AC-9".to_string()]),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: Some(2),
        })
        .unwrap();
        let search = report.caller_searches.first().unwrap();
        assert!(search
            .unresolved_calls
            .iter()
            .any(|call| { call.caller == "caller" && call.reason == "ambiguous-symbol-path" }));
        assert!(!report.selection_complete);
    }

    fn assert_finding_place(report: &ImpactReport, kind: &str, symbol: &str, side: &str) {
        let found = report
            .findings
            .iter()
            .map(|item| serde_json::to_value(item).unwrap())
            .any(|value| {
                value["kind"] == kind && value["symbol"] == symbol && value["side"] == side
            });
        assert!(found, "no {kind} finding naming {symbol} on {side}");
    }

    #[trace("FR-099-AC-8")]
    #[test]
    fn a_criterion_of_an_unread_requirement_is_unverifiable() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let ids = |ids: &[&str]| {
            ids.iter()
                .map(|id| (*id).to_owned())
                .collect::<BTreeSet<_>>()
        };
        let kind = |link: &str, available: &[&str], unavailable: &[&str]| {
            let base = snapshot("base", "");
            let head = snapshot(
                "head",
                &format!("#[implements(\"{link}\")]\nfn changed() {{}}\n"),
            );
            let report = analyze(ImpactInput {
                base: Some(&base),
                head: Some(&head),
                changes: &[FileChange {
                    path: "src/lib.rs".into(),
                    base: None,
                    head: Some(LineRange { start: 1, end: 2 }),
                }],
                traceability: model,
                available_spec_ids: &ids(available),
                unavailable_spec_ids: &ids(unavailable),
                caller_search_depth: None,
            })
            .unwrap();
            report
                .findings
                .iter()
                .map(|item| serde_json::to_value(item).unwrap())
                .find(|value| value["trace_id"] == link)
                .map(|value| value["kind"].as_str().unwrap().to_owned())
        };

        for link in ["FR-902-AC-1", "FR-902-CON-2", "StR-902-VC-1", "fr_902_ac_1"] {
            let requirement = if link.starts_with("StR") {
                "StR-902"
            } else {
                "FR-902"
            };
            assert_eq!(
                kind(link, &[], &[requirement]).as_deref(),
                Some("unavailable_specification"),
                "{link}"
            );
        }
        // The page of FR-902 was read and states no such criterion.
        assert_eq!(
            kind("FR-902-AC-9", &["FR-902", "FR-902-AC-1"], &["FR-903"]).as_deref(),
            Some("unresolved_id")
        );
        assert_eq!(
            kind("FR-902-AC-9", &["FR-902"], &["FR-902"]).as_deref(),
            Some("unresolved_id")
        );
        // A page that could not be read is named by its file name.
        for link in ["FR-902", "FR-902-AC-1"] {
            assert_eq!(
                kind(link, &[], &["FR-902-some-title"]).as_deref(),
                Some("unavailable_specification"),
                "{link}"
            );
        }
        assert_eq!(
            kind("FR-902-AC-9", &["FR-902"], &["FR-902-some-title"]).as_deref(),
            Some("unresolved_id")
        );
        // Another requirement, and the same number in another repository, stay unresolved.
        for link in ["FR-9020-AC-1", "FSpec-FR-902-AC-1"] {
            assert_eq!(
                kind(link, &[], &["FR-902"]).as_deref(),
                Some("unresolved_id"),
                "{link}"
            );
        }
    }

    #[trace("FR-099-AC-7")]
    #[trace("FR-099-CON-4")]
    #[test]
    fn unmatched_requirement_mentions_are_classified_by_spec_availability() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let source = "#[some::implements(\"FR-099-AC-4\")]\nfn changed() {}\n";
        let base = snapshot("base", "");
        let head = snapshot("head", source);
        let unavailable = BTreeSet::from(["fr_099_ac_4".to_string()]);
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(LineRange { start: 1, end: 2 }),
            }],
            traceability: model,
            available_spec_ids: &BTreeSet::new(),
            unavailable_spec_ids: &unavailable,
            caller_search_depth: None,
        })
        .unwrap();
        assert!(report.findings.iter().any(|item| matches!(item, ImpactFinding::UnavailableSpecification { trace_id, .. } if trace_id == "FR-099-AC-4")));
        assert_finding_place(&report, "unavailable_specification", "changed", "head");
        assert!(!report.selection_complete);

        let known = BTreeSet::from(["FR-099-AC-4".to_string()]);
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(LineRange { start: 1, end: 2 }),
            }],
            traceability: model,
            available_spec_ids: &known,
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
        .unwrap();
        assert!(report.findings.iter().any(|item| matches!(item, ImpactFinding::NonBindingMarker { trace_id, .. } if trace_id == "FR-099-AC-4")));
        assert_finding_place(&report, "non_binding_marker", "changed", "head");

        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(LineRange { start: 1, end: 2 }),
            }],
            traceability: model,
            available_spec_ids: &BTreeSet::new(),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
        .unwrap();
        assert!(report.findings.iter().any(|item| matches!(item, ImpactFinding::UnresolvedId { trace_id, .. } if trace_id == "FR-099-AC-4")));
        assert_finding_place(&report, "unresolved_id", "changed", "head");
    }

    #[trace("FR-099-AC-7")]
    #[test]
    fn finding_on_removed_symbol_names_base_side() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let source = "#[some::implements(\"FR-099-AC-4\")]\nfn removed() {}\n";
        let base = snapshot("base", source);
        let head = snapshot("head", "");
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 1, end: 2 }),
                head: None,
            }],
            traceability: model,
            available_spec_ids: &BTreeSet::new(),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
        .unwrap();
        assert_finding_place(&report, "unresolved_id", "removed", "base");
    }

    #[trace("FR-099-AC-8")]
    #[test]
    fn unsupported_changed_source_marks_selection_incomplete() {
        let base = SourceSnapshot {
            revision: "base".into(),
            files: BTreeMap::from([("src/lib.rb".into(), "def changed; end\n".into())]),
        };
        let head = SourceSnapshot {
            revision: "head".into(),
            files: BTreeMap::from([("src/lib.rb".into(), "def changed; 1; end\n".into())]),
        };
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rb".into(),
                base: Some(LineRange { start: 1, end: 1 }),
                head: Some(LineRange { start: 1, end: 1 }),
            }],
            traceability: &TraceabilityModel::default(),
            available_spec_ids: &BTreeSet::new(),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
        .unwrap();
        assert!(report.findings.iter().any(
            |item| matches!(item, ImpactFinding::UnsupportedSource { path } if path == "src/lib.rb")
        ));
        assert!(!report.selection_complete);
        assert!(report.selected_tests.is_empty());
    }

    #[trace("FR-099-AC-8")]
    #[test]
    fn parser_failure_marks_selection_incomplete() {
        let broken = include_str!("../tests/fixtures/symbols/broken/truncated.rs");
        let report = run(
            "",
            broken,
            FileChange {
                path: "src/lib.rs".into(),
                base: None,
                head: Some(LineRange { start: 1, end: 4 }),
            },
        )
        .unwrap();
        assert!(report.findings.iter().any(
            |item| matches!(item, ImpactFinding::ExtractionUnavailable { path, .. } if path == "src/lib.rs")
        ));
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-8")]
    #[test]
    fn unchanged_malformed_file_keeps_whole_snapshot_selection_incomplete() {
        let malformed = include_str!("../tests/fixtures/symbols/broken/truncated.rs").to_string();
        let files = BTreeMap::from([
            (
                "src/lib.rs".to_string(),
                "#[test]\nfn touched() {}\n".to_string(),
            ),
            ("src/broken.rs".to_string(), malformed),
        ]);
        let base = SourceSnapshot {
            revision: "base".into(),
            files: files.clone(),
        };
        let head = SourceSnapshot {
            revision: "head".into(),
            files,
        };
        let report = analyze(ImpactInput {
            base: Some(&base),
            head: Some(&head),
            changes: &[FileChange {
                path: "src/lib.rs".into(),
                base: Some(LineRange { start: 2, end: 2 }),
                head: Some(LineRange { start: 2, end: 2 }),
            }],
            traceability: &TraceabilityModel::default(),
            available_spec_ids: &BTreeSet::new(),
            unavailable_spec_ids: &BTreeSet::new(),
            caller_search_depth: None,
        })
        .unwrap();
        assert!(report.findings.iter().any(
            |finding| matches!(finding, ImpactFinding::ExtractionUnavailable { path, .. } if path == "src/broken.rs")
        ));
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-11")]
    #[test]
    fn repeated_inputs_have_identical_bytes() {
        let change = FileChange {
            path: "src/lib.rs".into(),
            base: Some(LineRange { start: 1, end: 1 }),
            head: Some(LineRange { start: 1, end: 1 }),
        };
        let a = run(
            "fn helper() {}\n",
            "fn helper() { let _ = 1; }\n",
            change.clone(),
        )
        .unwrap();
        let b = run("fn helper() {}\n", "fn helper() { let _ = 1; }\n", change).unwrap();
        assert_eq!(
            serde_json::to_vec(&a).unwrap(),
            serde_json::to_vec(&b).unwrap()
        );
    }

    #[trace("FR-099-AC-10")]
    #[test]
    fn dependency_move_links_upstream_items_to_local_tests_and_reports_unmatched_items() {
        let root = tempfile::tempdir().unwrap();
        let registry = model_with_implements_form(root.path());
        let model = registry.traceability().unwrap();
        let lock = |revision: &str| {
            format!(
                "[[package]]\nname = \"filament-specification-qualification\"\nversion = \"0.1.1\"\nsource = \"git+https://example.invalid/spec?rev={revision}#{revision}\"\n"
            )
        };
        let local_before = SourceSnapshot {
            revision: "local-base".into(),
            files: BTreeMap::from([("Cargo.lock".into(), lock("old-rev"))]),
        };
        let local_after = SourceSnapshot {
            revision: "local-head".into(),
            files: BTreeMap::from([
                ("Cargo.lock".into(), lock("new-rev")),
                (
                    "tests/probability.rs".into(),
                    "fn provider_definition(name: &str) { let _ = \"proposals/backend-provider-v1/schema.json\"; let _ = name; }\n#[test]\n#[trace(\"FSpec-TC-374\")]\nfn probability_from_source() { provider_definition(\"CertificateIdentity\"); let _ = \"TC-374\"; }\n".into(),
                ),
                (
                    "tests/test_probability.py".into(),
                    "def test_probability():\n    use(\"TC-374\")\n".into(),
                ),
            ]),
        };
        let upstream_before = SourceSnapshot {
            revision: "old-rev".into(),
            files: BTreeMap::from([
                (
                    "spec/test-cases/TC-374-probability.md".into(),
                    "TC-374 legacy semantics".into(),
                ),
                ("src/logic.rs".into(), "fn old_logic() {}".into()),
                (
                    "proposals/backend-provider-v1/schema.json".into(),
                    r#"{"$defs":{"CertificateIdentity":{"type":"string"}}}"#.into(),
                ),
            ]),
        };
        let upstream_after = SourceSnapshot {
            revision: "new-rev".into(),
            files: BTreeMap::from([
                (
                    "spec/test-cases/TC-374-probability.md".into(),
                    "TC-374 updated semantics".into(),
                ),
                (
                    "src/logic.rs".into(),
                    "fn old_logic() { let _ = 1; }".into(),
                ),
                (
                    "proposals/backend-provider-v1/schema.json".into(),
                    r#"{"$defs":{"CertificateIdentity":{"type":"object"}}}"#.into(),
                ),
            ]),
        };
        let report = analyze_dependency_move(DependencyMoveInput {
            dependency: "filament-specification-qualification",
            base: &local_before,
            head: &local_after,
            upstream_base: Some(&upstream_before),
            upstream_head: Some(&upstream_after),
            traceability: model,
        });
        assert_eq!(report.old_revision.as_deref(), Some("old-rev"));
        assert_eq!(report.new_revision.as_deref(), Some("new-rev"));
        assert_eq!(report.upstream_changes.len(), 3);
        assert!(report.upstream_changes.iter().any(|change| {
            change.path == "spec/test-cases/TC-374-probability.md"
                && change.items.contains(&"TC-374".to_owned())
        }));
        assert!(!report.selected_tests.is_empty());
        for reason in &report.selected_tests {
            let value = serde_json::to_value(reason).unwrap();
            assert_eq!(value["filter"], value["test_symbol"]);
            assert!(reason.test_path.ends_with(".rs"), "{value}");
        }
        assert!(report.selected_tests.iter().any(|reason| {
            reason.test_symbol == "probability_from_source"
                && reason.upstream_item == "TC-374"
                && reason.local_symbol == "probability_from_source"
                && reason.call_path == ["probability_from_source"]
        }));
        assert!(report.upstream_changes.iter().any(|change| {
            change.path == "proposals/backend-provider-v1/schema.json"
                && change.items == ["CertificateIdentity"]
        }));
        assert!(report.selected_tests.iter().any(|reason| {
            reason.test_symbol == "probability_from_source"
                && reason.upstream_item == "CertificateIdentity"
                && reason.local_symbol == "provider_definition"
                && reason.call_path == ["probability_from_source", "provider_definition"]
        }));
        assert!(report
            .uncovered
            .iter()
            .any(|change| { change.path == "src/logic.rs" && change.items == ["old_logic"] }));
        assert!(!report.unresolved);
        assert_eq!(
            serde_json::to_vec(&report).unwrap(),
            serde_json::to_vec(&analyze_dependency_move(DependencyMoveInput {
                dependency: "filament-specification-qualification",
                base: &local_before,
                head: &local_after,
                upstream_base: Some(&upstream_before),
                upstream_head: Some(&upstream_after),
                traceability: model,
            }))
            .unwrap()
        );
    }

    #[trace("FR-099-AC-10")]
    #[test]
    fn dependency_move_does_not_match_a_short_item_id_prefix() {
        let lock = |revision: &str| {
            format!(
                "[[package]]\nname = \"example-dependency\"\nversion = \"0.1.0\"\nsource = \"git+https://example.invalid/dependency?rev={revision}#{revision}\"\n"
            )
        };
        let base = SourceSnapshot {
            revision: "local-base".into(),
            files: BTreeMap::from([("Cargo.lock".into(), lock("old-rev"))]),
        };
        let head = SourceSnapshot {
            revision: "local-head".into(),
            files: BTreeMap::from([
                ("Cargo.lock".into(), lock("new-rev")),
                (
                    "tests/unrelated.rs".into(),
                    "#[test]\n#[trace(\"FSpec-TC-374\")]\nfn unrelated_test() {}\n".into(),
                ),
            ]),
        };
        let upstream_base = SourceSnapshot {
            revision: "old-rev".into(),
            files: BTreeMap::from([(
                "spec/test-cases/TC-37-short-id.md".into(),
                "TC-37 old description".into(),
            )]),
        };
        let upstream_head = SourceSnapshot {
            revision: "new-rev".into(),
            files: BTreeMap::from([(
                "spec/test-cases/TC-37-short-id.md".into(),
                "TC-37 changed description".into(),
            )]),
        };

        let report = analyze_dependency_move(DependencyMoveInput {
            dependency: "example-dependency",
            base: &base,
            head: &head,
            upstream_base: Some(&upstream_base),
            upstream_head: Some(&upstream_head),
            traceability: &TraceabilityModel::default(),
        });

        assert!(!report
            .selected_tests
            .iter()
            .any(|selected| selected.test_symbol == "unrelated_test"));
        assert!(!report.local_references.iter().any(|reference| {
            reference.upstream_path == "spec/test-cases/TC-37-short-id.md"
                && reference.upstream_reference == "TC-37"
        }));
        assert!(report.uncovered.iter().any(|change| {
            change.path == "spec/test-cases/TC-37-short-id.md" && change.items == ["TC-37"]
        }));
    }

    #[trace("FR-099-AC-10")]
    #[test]
    fn unavailable_upstream_tree_remains_explicit_and_unresolved() {
        let local = snapshot("local", "");
        let report = analyze_dependency_move(DependencyMoveInput {
            dependency: "unknown-package",
            base: &local,
            head: &local,
            upstream_base: None,
            upstream_head: None,
            traceability: &TraceabilityModel::default(),
        });
        assert!(report.unresolved);
        assert_eq!(
            report.unavailable_upstream,
            [
                "base upstream snapshot",
                "head upstream snapshot",
                "base dependency revision",
                "head dependency revision"
            ]
        );
        assert!(report.upstream_changes.is_empty());
    }
}
