//! When a selection is complete (FR-099-AC-25). This module holds the whole rule:
//!
//! 1. each changed file was read in full: [`report_file`];
//! 2. each changed line has an outcome: [`open_lines`], and for shared test code
//!    [`SharedTests`];
//! 3. each test tag for a looked-up id was read: [`Lookup`].
//!
//! What a part does not find in order becomes a finding or an unmapped change, and
//! [`is_complete`] accepts neither.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use regex::Regex;

use super::files::{self, is_c_family, FileAnalysisStatus, TagRelation};
use super::layout::Layout;
use super::links::{self, FileLinks, SpecIds};
use super::tree::Tree;
use super::{
    contains_upstream_item, FileChange, ImpactFinding, ImpactReport, LineRange, RevisionSide,
};
use crate::symbols::trace::{first_attached_line, normalized_trace_id, Mention};
use crate::symbols::trace_search::{search, Query, SearchResult};
use crate::symbols::{Symbol, SymbolDiagnostic, SymbolKind};
use crate::traceability::{SourceLanguage, TraceabilityModel};

/// Whether the report leaves nothing open.
#[implements("FR-099-AC-8", "FR-099-AC-25")]
pub(super) fn is_complete(report: &ImpactReport) -> bool {
    report.findings.is_empty() && report.unmapped_changes.is_empty()
}

/// Record the status of one changed file on each side, with the finding for a side
/// that was not completely analyzed. `changes` are all changes of `path`.
#[implements("FR-099-AC-8", "FR-099-AC-17")]
pub(super) fn report_file(
    path: &str,
    changes: &[&FileChange],
    base: &Tree,
    head: &Tree,
    model: &TraceabilityModel,
    report: &mut ImpactReport,
) {
    if files::covered_language(path).is_none() {
        report.findings.push(ImpactFinding::UnsupportedSource {
            path: path.to_owned(),
        });
    }
    let has_lines = changes
        .iter()
        .any(|change| change.base.is_some() || change.head.is_some());
    for (tree, other) in [(base, head), (head, base)] {
        // Without lines, a missing side is a file that the caller could not read,
        // unless an empty file was added or deleted.
        let is_empty_file = || other.snapshot.files.get(path).is_some_and(String::is_empty);
        if !tree.snapshot.files.contains_key(path) && (has_lines || is_empty_file()) {
            continue;
        }
        let file = files::analyze_file(path, tree, model);
        let not_read = tree.parts(path).into_iter().flat_map(|p| &p.diagnostics);
        report.findings.extend(
            not_read
                .filter(|diagnostic| files::is_kind_not_read(diagnostic))
                .map(|diagnostic| kind_not_read(diagnostic, tree.side)),
        );
        let is_mapped = changes
            .iter()
            .any(|change| lines_of(change, tree).is_some());
        // The selection is made from the head side, and from the changed lines of
        // the base side.
        if is_mapped || !has_lines || tree.side == RevisionSide::Head {
            let gap = match file.status {
                FileAnalysisStatus::SourceNotSupplied => Some("the source was not supplied"),
                FileAnalysisStatus::PartlyAnalyzed => Some(
                    "a part of the file was not read, and a symbol or tag inside it could be missing",
                ),
                // The extraction or the language already has its own finding.
                FileAnalysisStatus::Analyzed
                | FileAnalysisStatus::UncoveredLanguage
                | FileAnalysisStatus::LanguageNotInBuild
                | FileAnalysisStatus::Unreadable => None,
            };
            report
                .findings
                .extend(gap.map(|reason| ImpactFinding::ExtractionUnavailable {
                    path: path.to_owned(),
                    side: tree.side,
                    reason: reason.to_owned(),
                }));
        }
        if tree.side == RevisionSide::Head
            && file.unread_tags.contains(&TagRelation::Verifies)
            && changes_test(path, changes, base, head)
        {
            report.findings.push(ImpactFinding::UnreadTags {
                path: path.to_owned(),
                side: tree.side,
                relation: TagRelation::Verifies,
            });
        }
        report.changed_files.push(file);
    }
}

/// The finding for a file that extraction left unread for its kind.
fn kind_not_read(diagnostic: &SymbolDiagnostic, side: RevisionSide) -> ImpactFinding {
    ImpactFinding::ExtractionUnavailable {
        path: diagnostic.path.clone(),
        side,
        reason: diagnostic.reason.clone(),
    }
}

/// The changed lines of `change` in `tree`.
pub(super) fn lines_of(change: &FileChange, tree: &Tree) -> Option<LineRange> {
    match tree.side {
        RevisionSide::Base => change.base,
        RevisionSide::Head => change.head,
    }
}

/// Whether a change touches a test that the head side holds.
fn changes_test(path: &str, changes: &[&FileChange], base: &Tree, head: &Tree) -> bool {
    [base, head].into_iter().any(|tree| {
        tree.symbols(path).iter().any(|symbol| {
            symbol.kind.binds_trace_ids()
                && changes
                    .iter()
                    .filter_map(|change| lines_of(change, tree))
                    .any(|lines| links::overlaps(symbol, lines))
                && head
                    .named(path, &symbol.qualified_name)
                    .any(|other| other.kind == symbol.kind)
        })
    })
}

/// The lines of `changed` that led to nothing. `settled` are the symbols whose change
/// has an outcome. A line that such a symbol shares with other code is open too: a
/// line range does not tell which of them changed.
#[implements("FR-099-AC-2", "FR-099-AC-25")]
pub(super) fn open_lines(
    changed: LineRange,
    settled: &[&Symbol],
    layout: &Layout,
) -> Vec<LineRange> {
    let mut open: Vec<LineRange> = uncovered_ranges(changed, settled)
        .into_iter()
        .filter_map(|mut lines| {
            while lines.start <= lines.end && layout.is_blank(lines.start) {
                lines.start += 1;
            }
            while lines.start < lines.end && layout.is_blank(lines.end) {
                lines.end -= 1;
            }
            (lines.start <= lines.end).then_some(lines)
        })
        .collect();
    let holds = |lines: &LineRange, line| (lines.start..=lines.end).contains(&line);
    for shared in layout.shared_lines() {
        let line = shared.line;
        if holds(&changed, line)
            && !shared.is_settled_by(settled)
            && !open.iter().any(|lines| holds(lines, line))
        {
            open.push(LineRange {
                start: line,
                end: line,
            });
        }
    }
    open.sort_by_key(|lines| lines.start);
    open
}

/// The tests that run changed shared test code: a suite, or a hook of a Unity
/// program.
pub(super) struct SharedTests {
    /// Path and name of each test found in the head revision.
    pub(super) found: BTreeSet<(String, String)>,
    /// Whether the syntax proves that there are no others. Finding a test proves
    /// nothing about the next one, so without this the change has a finding.
    pub(super) is_all: bool,
}

impl SharedTests {
    /// The tests for the shared code at `at` of `links`, which is the base or the head
    /// side of a file. For the base side these are the tests that ran it there and are
    /// left, and those that run what is left of it.
    #[implements("FR-099-AC-25", "FR-099-AC-24")]
    pub(super) fn new(
        links: &FileLinks,
        layout: &Layout,
        at: usize,
        head: Option<(&FileLinks, &Layout)>,
        head_tree: &Tree,
    ) -> Self {
        let symbol = links.symbol(at);
        let mut tests = links.sharing_tests(at);
        let mut is_all = layout.is_closed(symbol);
        let mut left = BTreeSet::new();
        if let Some((links, layout)) = head {
            for other in links.named(&symbol.qualified_name) {
                if links.is_shared(*other) {
                    left.extend(links.sharing_tests(*other));
                }
                is_all &= layout.is_closed(links.symbol(*other));
            }
        }
        tests.retain(|(path, name)| head_tree.has_test(path, name));
        Self {
            found: tests
                .into_iter()
                .chain(left)
                .map(|(path, name)| (path.to_owned(), name.to_owned()))
                .collect(),
            is_all,
        }
    }
}

fn uncovered_ranges(changed: LineRange, symbols: &[&Symbol]) -> Vec<LineRange> {
    let mut covered: Vec<(usize, usize)> = symbols
        .iter()
        .filter_map(|symbol| {
            let start = first_attached_line(symbol).max(changed.start);
            let end = symbol.end_line.min(changed.end);
            (start <= end).then_some((start, end))
        })
        .collect();
    covered.sort_unstable();
    let mut result = Vec::new();
    let mut next = changed.start;
    for (start, end) in covered {
        if start > next {
            result.push(LineRange {
                start: next,
                end: start - 1,
            });
        }
        if end >= next {
            next = match end.checked_add(1) {
                Some(after) => after,
                None => return result,
            };
        }
    }
    if next <= changed.end {
        result.push(LineRange {
            start: next,
            end: changed.end,
        });
    }
    result
}

/// The lookup of an id in the head revision. Every selection by id goes through
/// it, so that a test tag for the id that was not read always becomes a finding.
pub(super) struct Lookup<'a> {
    head: &'a Tree<'a>,
    model: &'a TraceabilityModel,
    spec: &'a SpecIds,
    /// The declared `verifies` forms of each language.
    forms: BTreeMap<&'static str, Vec<Regex>>,
    /// The unbound tokens of the head revision, by normalized id.
    mentions: BTreeMap<String, Vec<&'a Mention>>,
    links: BTreeMap<&'a str, Option<FileLinks<'a>>>,
    /// The path and folded text of each file that the engine does not cover and that
    /// can hold a test.
    uncovered: Vec<(&'a str, String)>,
    /// The diagnostic and folded text of each file left unread for its kind.
    not_read: Vec<(&'a SymbolDiagnostic, String)>,
    /// The result of each id looked up so far, `None` where the search refused.
    results: BTreeMap<String, Option<SearchResult>>,
}

impl<'a> Lookup<'a> {
    pub(super) fn new(head: &'a Tree<'a>, model: &'a TraceabilityModel, spec: &'a SpecIds) -> Self {
        let mut forms: BTreeMap<&str, Vec<Regex>> = BTreeMap::new();
        for form in &model.trace_tags.markers {
            // A form that does not compile is reported when the module is loaded.
            if let Ok(pattern) = Regex::new(&form.pattern) {
                forms
                    .entry(form.language.as_str())
                    .or_default()
                    .push(pattern);
            }
        }
        let mut mentions: BTreeMap<String, Vec<&Mention>> = BTreeMap::new();
        for mention in &head.graph.mentions {
            mentions
                .entry(normalized_trace_id(&mention.trace_id))
                .or_default()
                .push(mention);
        }
        Self {
            head,
            model,
            spec,
            forms,
            mentions,
            uncovered: Vec::new(),
            not_read: Vec::new(),
            links: BTreeMap::new(),
            results: BTreeMap::new(),
        }
    }

    /// What claims `id` in the head revision, or `None` when that is not known.
    #[implements("FR-099-AC-4", "FR-099-AC-23")]
    pub(super) fn search(
        &mut self,
        id: &str,
        findings: &mut Vec<ImpactFinding>,
    ) -> Option<&SearchResult> {
        let key = normalized_trace_id(id);
        if !self.results.contains_key(&key) {
            if self.results.is_empty() {
                self.uncovered = head_files_not_covered(self.head);
                self.not_read = head_files_of_kinds_not_read(self.head);
                findings.extend(self.unread_languages());
            }
            findings.extend(self.unread_tags(id, &key));
            let query = Query::Id(id.to_owned());
            let result = match search(self.head.graph, self.head.extraction, &query) {
                Ok(result) => Some(result),
                Err(error) => {
                    findings.push(ImpactFinding::TraceSearchUnavailable {
                        trace_id: id.to_owned(),
                        reason: error.to_string(),
                    });
                    None
                }
            };
            self.results.insert(key.clone(), result);
        }
        self.results.get(&key)?.as_ref()
    }

    /// The languages of the head revision whose test tags the model cannot name.
    fn unread_languages(&self) -> Vec<ImpactFinding> {
        let languages: BTreeSet<SourceLanguage> = self
            .head
            .read_files()
            .filter(|(file, parts)| {
                let mut symbols = parts.symbols.iter();
                symbols.any(|symbol| symbol.kind.binds_trace_ids())
                    || is_c_family(file.language) && includes_test_framework(&file.source)
            })
            .map(|(file, _)| file.language)
            .collect();
        languages
            .into_iter()
            .filter(|language| {
                files::unread_tags(self.model, *language).contains(&TagRelation::Verifies)
            })
            .map(|language| ImpactFinding::UnreadLanguageTags {
                language: language.as_str().to_owned(),
                relation: TagRelation::Verifies,
            })
            .collect()
    }

    /// The places in the head revision that name `id` as a test tag and bind
    /// nothing. `key` is the normalized id.
    fn unread_tags(&mut self, id: &str, key: &str) -> Vec<ImpactFinding> {
        let mut findings = Vec::new();
        for mention in self.mentions.get(key).into_iter().flatten().copied() {
            let (head, spec) = (self.head, self.spec);
            let links = self
                .links
                .entry(mention.path.as_str())
                .or_insert_with(|| FileLinks::new(head, &mention.path, spec));
            let forms = self.forms.get(mention.language.as_str());
            let forms = forms.map(Vec::as_slice).unwrap_or_default();
            let Some(links) = links else { continue };
            if links.is_unread_test_tag(mention, forms) {
                findings.push(ImpactFinding::UnreadTestTag {
                    path: mention.path.clone(),
                    trace_id: mention.trace_id.clone(),
                    line: mention.line,
                    symbol: links.name_around(mention),
                });
            }
        }
        for range in &self.head.graph.range_diagnostics {
            // `FR-001-AC-1..3` can hold every id that starts as its first one does.
            let first = range.range_text.split("..").next().unwrap_or_default();
            let stem = first.trim().trim_end_matches(|c: char| c.is_ascii_digit());
            let mut owners = self.head.named(&range.path, &range.symbol);
            if key.starts_with(&normalized_trace_id(stem))
                && owners.any(|symbol| {
                    symbol.kind.binds_trace_ids() || symbol.kind == SymbolKind::Container
                })
            {
                findings.push(ImpactFinding::UnreadTestTag {
                    path: range.path.clone(),
                    trace_id: range.range_text.clone(),
                    line: range.line,
                    symbol: range.symbol.clone(),
                });
            }
        }
        let id = folded(id);
        let naming = self
            .uncovered
            .iter()
            .filter(|(_, text)| contains_upstream_item(text, &id));
        findings.extend(naming.map(|(path, _)| ImpactFinding::UnsupportedSource {
            path: (*path).to_owned(),
        }));
        let naming = self
            .not_read
            .iter()
            .filter(|(_, text)| contains_upstream_item(text, &id));
        findings
            .extend(naming.map(|(diagnostic, _)| kind_not_read(diagnostic, RevisionSide::Head)));
        findings
    }
}

fn head_files_not_covered<'a>(head: &Tree<'a>) -> Vec<(&'a str, String)> {
    let files = head.snapshot.files.iter();
    files
        .filter(|(path, _)| files::covered_language(path).is_none() && !files::holds_no_tests(path))
        .map(|(path, source)| (path.as_str(), folded(source)))
        .collect()
}

fn head_files_of_kinds_not_read<'a>(head: &Tree<'a>) -> Vec<(&'a SymbolDiagnostic, String)> {
    let diagnostics = head.extraction.diagnostics.iter();
    diagnostics
        .filter(|diagnostic| files::is_kind_not_read(diagnostic))
        .filter_map(|diagnostic| {
            let source = head.snapshot.files.get(&diagnostic.path)?;
            Some((diagnostic, folded(source)))
        })
        .collect()
}

/// `text` in one spelling of ids: `fr_001_ac_1` is `FR-001-AC-1`.
fn folded(text: &str) -> String {
    text.to_ascii_uppercase().replace('_', "-")
}

/// Whether a C or C++ file includes a unit test framework.
fn includes_test_framework(source: &str) -> bool {
    source.lines().any(|line| {
        line.trim_start().starts_with('#')
            && line.contains("include")
            && ["unity.h", "unity_fixture.h", "gtest/gtest.h", "CppUTest/"]
                .iter()
                .any(|header| line.contains(header))
    })
}
