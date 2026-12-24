//! One revision of the source, indexed by path, symbol and Unity runner once, so
//! that no lookup of the analysis scans the repository.

use std::collections::{BTreeMap, BTreeSet};

use super::go::Modules;
use super::suites::Classes;
use super::unity::Runner;
use super::{RevisionSide, SourceSnapshot};
use crate::symbols::call_marks::CallFinding;
use crate::symbols::trace::{Mention, RangeInTraceTag, SymbolGraph, UnattachedSyntax};
use crate::symbols::{SourceFile, Symbol, SymbolDiagnostic, SymbolExtraction};
use crate::traceability::SourceLanguage;

/// What one file of a revision holds.
#[derive(Default)]
pub(super) struct FileParts<'a> {
    /// The file as extraction read it, or `None` when it could not.
    pub(super) file: Option<&'a SourceFile>,
    /// The first byte of each line of the file.
    line_starts: Vec<usize>,
    pub(super) symbols: Vec<&'a Symbol>,
    pub(super) mentions: Vec<&'a Mention>,
    pub(super) diagnostics: Vec<&'a SymbolDiagnostic>,
    pub(super) unattached: Vec<&'a UnattachedSyntax>,
    /// Marker calls of Go that bind nothing.
    pub(super) unread_calls: Vec<&'a CallFinding>,
    /// Id ranges in tags, which bind nothing.
    pub(super) ranges: Vec<&'a RangeInTraceTag>,
}

impl<'a> FileParts<'a> {
    /// The source from the declaration of `symbol` on.
    pub(super) fn declaration(&self, symbol: &Symbol) -> &'a str {
        self.file.map_or("", |file| {
            from_symbol(&file.source, &self.line_starts, symbol)
        })
    }
}

/// The first byte of each line of `source`.
pub(super) fn line_starts(source: &str) -> Vec<usize> {
    let breaks = source.match_indices('\n').map(|(at, _)| at + 1);
    std::iter::once(0).chain(breaks).collect()
}

/// `source` from the declaration of `symbol` on. `line_starts` are those of `source`.
pub(super) fn from_symbol<'s>(source: &'s str, line_starts: &[usize], symbol: &Symbol) -> &'s str {
    line_starts
        .get(symbol.line.saturating_sub(1))
        .and_then(|start| source.get(start + symbol.column.saturating_sub(1)..))
        .unwrap_or_default()
}

/// The declaration line and the id of each relation, by symbol id.
type Relations<'a> = BTreeMap<&'a str, Vec<(usize, &'a str)>>;

/// One revision and what the extraction and the binder made of it.
pub(super) struct Tree<'a> {
    pub(super) side: RevisionSide,
    pub(super) snapshot: &'a SourceSnapshot,
    pub(super) extraction: &'a SymbolExtraction,
    pub(super) graph: &'a SymbolGraph,
    /// Covered languages in the tree that this build cannot read.
    pub(super) unavailable: &'a [SourceLanguage],
    /// The runners in each file, and those that register a test of it.
    runners: BTreeMap<&'a str, Vec<&'a Runner>>,
    classes: Classes<'a>,
    go_modules: Modules<'a>,
    files: BTreeMap<&'a str, FileParts<'a>>,
    /// The declarations of each path and qualified name.
    names: BTreeMap<(&'a str, &'a str), Vec<&'a Symbol>>,
    verifies: Relations<'a>,
    implements: Relations<'a>,
}

impl<'a> Tree<'a> {
    pub(super) fn new(
        side: RevisionSide,
        snapshot: &'a SourceSnapshot,
        extraction: &'a SymbolExtraction,
        graph: &'a SymbolGraph,
        unavailable: &'a [SourceLanguage],
        runners: &'a [Runner],
    ) -> Self {
        let mut files: BTreeMap<&str, FileParts> = BTreeMap::new();
        for file in &extraction.files {
            let parts = files.entry(&file.path).or_default();
            parts.file = Some(file);
            parts.line_starts = line_starts(&file.source);
        }
        let mut names: BTreeMap<(&str, &str), Vec<&Symbol>> = BTreeMap::new();
        for symbol in &extraction.symbols {
            files.entry(&symbol.path).or_default().symbols.push(symbol);
            names
                .entry((symbol.path.as_str(), symbol.qualified_name.as_str()))
                .or_default()
                .push(symbol);
        }
        for diagnostic in &extraction.diagnostics {
            let parts = files.entry(&diagnostic.path).or_default();
            parts.diagnostics.push(diagnostic);
        }
        for mention in &graph.mentions {
            let parts = files.entry(&mention.path).or_default();
            parts.mentions.push(mention);
        }
        for call in &graph.unattached_syntax {
            files.entry(&call.path).or_default().unattached.push(call);
        }
        for call in &graph.call_findings {
            let parts = files.entry(&call.path).or_default();
            parts.unread_calls.push(call);
        }
        for range in &graph.range_diagnostics {
            files.entry(&range.path).or_default().ranges.push(range);
        }
        let mut verifies = Relations::new();
        for edge in &graph.verifies {
            let ids = verifies.entry(&edge.symbol_id).or_default();
            ids.push((edge.line, edge.trace_id.as_str()));
        }
        let mut implements = Relations::new();
        for edge in &graph.implements {
            let ids = implements.entry(&edge.symbol_id).or_default();
            ids.push((edge.line, edge.trace_id.as_str()));
        }
        let mut runners_of: BTreeMap<&str, Vec<&Runner>> = BTreeMap::new();
        for runner in runners {
            let tests = runner.tests.iter().map(|(path, _)| path.as_str());
            for path in tests.chain([runner.path.as_str()]).collect::<BTreeSet<_>>() {
                runners_of.entry(path).or_default().push(runner);
            }
        }
        Self {
            side,
            snapshot,
            extraction,
            graph,
            unavailable,
            runners: runners_of,
            classes: Classes::new(&files),
            go_modules: Modules::new(snapshot),
            files,
            names,
            verifies,
            implements,
        }
    }

    /// What `path` holds, when extraction knows the file.
    pub(super) fn parts(&self, path: &str) -> Option<&FileParts<'a>> {
        self.files.get(path)
    }

    /// Every file that extraction read.
    pub(super) fn read_files(&self) -> impl Iterator<Item = (&'a SourceFile, &FileParts<'a>)> {
        self.files
            .values()
            .filter_map(|parts| parts.file.map(|file| (file, parts)))
    }

    /// The symbols of `path`, by line.
    pub(super) fn symbols(&self, path: &str) -> &[&'a Symbol] {
        self.parts(path)
            .map(|parts| parts.symbols.as_slice())
            .unwrap_or_default()
    }

    /// The declarations of `name` in `path`.
    pub(super) fn named<'s>(
        &'s self,
        path: &'s str,
        name: &'s str,
    ) -> impl Iterator<Item = &'a Symbol> + 's {
        let declared = self.names.get(&(path, name));
        declared.into_iter().flatten().copied()
    }

    /// The runners that register tests in `path` or of `path`.
    pub(super) fn runners(&self, path: &str) -> &[&'a Runner] {
        self.runners
            .get(path)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub(super) fn classes(&self) -> &Classes<'a> {
        &self.classes
    }

    /// The Go modules of the revision.
    pub(super) fn go_modules(&self) -> &Modules<'a> {
        &self.go_modules
    }

    /// The source from the declaration of `symbol` on.
    pub(super) fn declaration(&self, symbol: &Symbol) -> &'a str {
        self.parts(&symbol.path)
            .map_or("", |parts| parts.declaration(symbol))
    }

    /// Whether this revision holds the test `name` in `path`.
    pub(super) fn has_test(&self, path: &str, name: &str) -> bool {
        self.named(path, name).any(super::is_test)
    }

    /// The ids that `symbol` implements.
    pub(super) fn implemented_ids(&self, symbol: &Symbol) -> Vec<&'a str> {
        own_ids(&self.implements, symbol)
    }

    /// The ids that `symbol` verifies.
    pub(super) fn verified_ids(&self, symbol: &Symbol) -> Vec<&'a str> {
        own_ids(&self.verifies, symbol)
    }
}

fn own_ids<'a>(relations: &Relations<'a>, symbol: &Symbol) -> Vec<&'a str> {
    let edges = relations.get(symbol.id.as_str());
    edges
        .into_iter()
        .flatten()
        .filter(|(line, _)| super::links::owns(symbol, &symbol.id, *line))
        .map(|(_, id)| *id)
        .collect()
}
