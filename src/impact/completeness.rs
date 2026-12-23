//! When a selection is complete (FR-099-AC-22). This module holds the whole rule:
//!
//! 1. each changed file was read in full: [`report_file`];
//! 2. each changed line has an outcome: [`open_lines`];
//! 3. each test tag for a looked-up id was read: [`Lookup`].
//!
//! What a part does not find in order becomes a finding or an unmapped change, and
//! [`is_complete`] accepts neither.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use regex::Regex;

use super::files::{self, is_c_family, FileAnalysisStatus, TagRelation};
use super::links::{self, FileLinks, SpecIds};
use super::tree::Tree;
use super::{
    contains_upstream_item, FileChange, ImpactFinding, ImpactReport, LineRange, RevisionSide,
};
use crate::symbols::trace::{first_attached_line, normalized_trace_id, Mention};
use crate::symbols::trace_search::{search, Query, SearchResult};
use crate::symbols::{Symbol, SymbolKind};
use crate::traceability::{SourceLanguage, TraceabilityModel};

/// Whether the report leaves nothing open.
#[implements("FR-099-AC-8", "FR-099-AC-22")]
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

/// The lines of `changed` that led to nothing. `settled` are the symbols whose
/// change has an outcome, and `untitled` the tests that are no symbol: what stands
/// around such a test says nothing about it.
#[implements("FR-099-AC-2", "FR-099-AC-22")]
pub(super) fn open_lines(
    changed: LineRange,
    settled: &[&Symbol],
    untitled: &[LineRange],
) -> Vec<LineRange> {
    let mut open = uncovered_ranges(changed, settled);
    for test in untitled {
        let is_in_test = settled.iter().any(|symbol| {
            symbol.kind == SymbolKind::TestFunction
                && symbol.line <= test.start
                && test.end <= symbol.end_line
        });
        let lines = LineRange {
            start: test.start.max(changed.start),
            end: test.end.min(changed.end),
        };
        if is_in_test || lines.start > lines.end {
            continue;
        }
        let inside: Vec<&Symbol> = settled
            .iter()
            .copied()
            .filter(|symbol| test.start < symbol.line && symbol.end_line < test.end)
            .collect();
        open.extend(uncovered_ranges(lines, &inside));
    }
    open.sort_unstable();
    let mut merged: Vec<LineRange> = Vec::new();
    for range in open {
        match merged.last_mut() {
            Some(last) if range.start <= last.end.saturating_add(1) => {
                last.end = last.end.max(range.end);
            }
            _ => merged.push(range),
        }
    }
    merged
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
        findings.extend(
            self.head
                .snapshot
                .files
                .iter()
                .filter(|(path, source)| {
                    files::covered_language(path).is_none()
                        && files::is_uncovered_test_language(path)
                        && contains_upstream_item(source, id)
                })
                .map(|(path, _)| ImpactFinding::UnsupportedSource { path: path.clone() }),
        );
        findings
    }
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
