//! Requirement-link findings of the changed code in one file (FR-099-AC-7,
//! FR-099-AC-13, FR-099-AC-14, FR-099-AC-19).
//!
//! Everything here reads the binder's result: its relations, its index of
//! id-shaped tokens and the syntax candidates of the extractor. It holds no form
//! of a trace marker.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::files::is_c_family;
use super::{ImpactFinding, LineRange, RevisionSide};
use crate::symbols::trace::{
    mask_source_string_contents, normalized_trace_id, IdKinds, ImplementsRelation, Mention,
    MentionBucket, SymbolGraph,
};
use crate::symbols::{Symbol, SymbolExtraction, SymbolKind};
use crate::traceability::SourceLanguage;

/// The ids of the supplied specification.
pub(super) struct SpecIds {
    available: BTreeSet<String>,
    unavailable: BTreeSet<String>,
    kinds: IdKinds,
}

impl SpecIds {
    pub(super) fn new(available: &BTreeSet<String>, unavailable: &BTreeSet<String>) -> Self {
        let normalized = |ids: &BTreeSet<String>| {
            ids.iter()
                .map(|id| normalized_trace_id(id))
                .collect::<BTreeSet<_>>()
        };
        Self {
            available: normalized(available),
            unavailable: normalized(unavailable),
            kinds: IdKinds::from_minted(available.union(unavailable)),
        }
    }

    /// The finding for an id that `symbol` names, or `None` when the supplied
    /// specification holds the id.
    #[implements("FR-099-AC-7", "FR-099-AC-13")]
    pub(super) fn finding(
        &self,
        path: &str,
        trace_id: &str,
        symbol: &str,
        side: RevisionSide,
    ) -> Option<ImpactFinding> {
        let normalized = normalized_trace_id(trace_id);
        let (path, trace_id, symbol) = (path.to_owned(), trace_id.to_owned(), symbol.to_owned());
        if self.unavailable.contains(&normalized) {
            Some(ImpactFinding::UnavailableSpecification {
                path,
                trace_id,
                symbol,
                side,
            })
        } else if !self.available.contains(&normalized) {
            Some(ImpactFinding::UnresolvedId {
                path,
                trace_id,
                symbol,
                side,
            })
        } else {
            None
        }
    }
}

/// Whether a relation of the binder belongs to `symbol`. TypeScript titles,
/// nested functions and C++ overloads repeat in one file and then share an id, so
/// there the declaration line decides as well.
pub(super) fn owns(symbol: &Symbol, symbol_id: &str, line: usize) -> bool {
    symbol.id == symbol_id && (symbol.language == SourceLanguage::Rust || symbol.line == line)
}

/// Whether `edge` of the head side is a relation of the changed `symbol` itself. A
/// `.h` that is C on one side and C++ on the other gives one symbol two ids.
pub(super) fn is_own(symbol: &Symbol, side: RevisionSide, edge: &ImplementsRelation) -> bool {
    match side {
        RevisionSide::Head => owns(symbol, &edge.symbol_id, edge.line),
        RevisionSide::Base => edge.path == symbol.path && edge.symbol == symbol.qualified_name,
    }
}

/// The first line of `symbol` with everything attached to it. The decorators of an
/// exported TypeScript class stand above the span that extraction gives it.
pub(super) fn first_line(symbol: &Symbol) -> usize {
    let attributes = symbol.attributes.iter().map(|attribute| attribute.line);
    attributes.fold(symbol.leading_line, usize::min)
}

/// Whether `range` touches the declaration of `symbol` or the annotations above
/// it: a change of a tag alone changes what the symbol claims.
#[implements("FR-099-AC-1", "FR-099-AC-13")]
pub(super) fn overlaps(symbol: &Symbol, range: LineRange) -> bool {
    first_line(symbol) <= range.end && range.start <= symbol.end_line
}

/// Whether `symbol` stands for a whole TypeScript or Python file.
fn is_file_symbol(symbol: &Symbol) -> bool {
    matches!(
        symbol.language,
        SourceLanguage::Typescript | SourceLanguage::Python
    ) && symbol.kind == SymbolKind::Container
        && symbol.container.is_none()
}

/// One changed file on one revision side.
pub(super) struct FileLinks<'a> {
    path: &'a str,
    side: RevisionSide,
    symbols: Vec<&'a Symbol>,
    mentions: Vec<&'a Mention>,
    graph: &'a SymbolGraph,
    spec: &'a SpecIds,
    /// The lines of the source with the contents of string literals blanked.
    unquoted: Vec<String>,
}

impl<'a> FileLinks<'a> {
    pub(super) fn new(
        path: &'a str,
        side: RevisionSide,
        extraction: &'a SymbolExtraction,
        graph: &'a SymbolGraph,
        spec: &'a SpecIds,
    ) -> Self {
        let unquoted = extraction
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| mask_source_string_contents(&file.source, file.language))
            .unwrap_or_default();
        Self {
            path,
            side,
            symbols: extraction
                .symbols
                .iter()
                .filter(|symbol| symbol.path == path)
                .collect(),
            mentions: graph
                .mentions
                .iter()
                .filter(|mention| mention.path == path)
                .collect(),
            graph,
            spec,
            unquoted: unquoted.lines().map(str::to_owned).collect(),
        }
    }

    /// The declared symbols that overlap `range`.
    #[implements("FR-099-AC-1", "FR-099-AC-12")]
    pub(super) fn changed_symbols(&self, range: LineRange) -> Vec<&'a Symbol> {
        self.symbols
            .iter()
            .copied()
            .filter(|symbol| !is_file_symbol(symbol) && overlaps(symbol, range))
            .collect()
    }

    /// Whether a requirement link is expected on `symbol`. Outside Rust the suites,
    /// and what stands inside a test or a suite, are test code.
    #[implements("FR-099-AC-14", "FR-099-AC-18")]
    pub(super) fn is_production(&self, symbol: &Symbol) -> bool {
        symbol.kind.carries_implements()
            && (symbol.language == SourceLanguage::Rust
                || !(self.is_suite(symbol)
                    || self.is_unity_runner(symbol)
                    || self.is_namespace(symbol)
                    || self.symbols.iter().any(|outer| {
                        encloses(outer, symbol)
                            && (outer.kind == SymbolKind::TestFunction || self.is_suite(outer))
                    })))
    }

    /// A `describe` block, a class that holds tests, a GoogleTest fixture or a
    /// CppUTest group.
    fn is_suite(&self, symbol: &Symbol) -> bool {
        if symbol.kind != SymbolKind::Container || is_file_symbol(symbol) {
            return false;
        }
        let mut tests = self
            .symbols
            .iter()
            .filter(|inner| inner.kind == SymbolKind::TestFunction);
        match symbol.language {
            // A test names its fixture or group: `<suite>.<name>`.
            SourceLanguage::Cpp => tests.any(|test| {
                test.qualified_name
                    .split_once('.')
                    .is_some_and(|(suite, _)| suite == symbol.bare_name())
            }),
            SourceLanguage::Typescript if symbol.position.is_none() => true,
            _ => tests.any(|test| encloses(symbol, test)),
        }
    }

    /// `main` and the hooks of a C file with a Unity test, which its own `main`
    /// registers (FR-051-AC-62).
    fn is_unity_runner(&self, symbol: &Symbol) -> bool {
        symbol.language == SourceLanguage::C
            && matches!(
                symbol.qualified_name.as_str(),
                "main" | "setUp" | "tearDown"
            )
            && self
                .symbols
                .iter()
                .any(|test| test.kind == SymbolKind::TestFunction)
    }

    /// A C++ namespace, which names a scope and holds no behaviour of its own.
    fn is_namespace(&self, symbol: &Symbol) -> bool {
        symbol.language == SourceLanguage::Cpp
            && symbol.kind == SymbolKind::Container
            && self
                .unquoted
                .get(symbol.line.saturating_sub(1))
                .and_then(|line| line.get(symbol.column.saturating_sub(1)..))
                .is_some_and(|text| {
                    text.split_whitespace()
                        .find(|word| *word != "inline")
                        .is_some_and(|word| word == "namespace")
                })
    }

    /// The ids that the changed test `symbol` verifies. Empty on the base side:
    /// the change removes or replaces the tags there.
    #[implements("FR-099-AC-13")]
    pub(super) fn verified_ids(&self, symbol: &Symbol) -> Vec<&'a str> {
        if self.side == RevisionSide::Base {
            return Vec::new();
        }
        self.graph
            .verifies
            .iter()
            .filter(|edge| edge.symbol_id == symbol.id && edge.line == symbol.line)
            .map(|edge| edge.trace_id.as_str())
            .collect()
    }

    /// Whether `mention` belongs to `symbol`, the innermost declared symbol that
    /// holds its line, or to none of them.
    fn is_owner(&self, symbol: Option<&Symbol>, mention: &Mention) -> bool {
        let innermost = self
            .symbols
            .iter()
            .filter(|outer| {
                !is_file_symbol(outer)
                    && (first_line(outer)..=outer.end_line).contains(&mention.line)
            })
            .max_by_key(|outer| (first_line(outer), outer.kind != SymbolKind::Container));
        match (symbol, innermost) {
            (Some(symbol), Some(innermost)) => {
                symbol.id == innermost.id
                    && (symbol.line, symbol.column) == (innermost.line, innermost.column)
            }
            (None, None) => true,
            _ => false,
        }
    }

    /// Whether `symbol` has a relation with `trace_id`.
    fn binds(&self, symbol: &Symbol, trace_id: &str) -> bool {
        let trace_id = normalized_trace_id(trace_id);
        let verified = self.graph.verifies.iter();
        let implemented = self.graph.implements.iter();
        verified
            .map(|edge| (&edge.symbol_id, edge.line, &edge.trace_id))
            .chain(implemented.map(|edge| (&edge.symbol_id, edge.line, &edge.trace_id)))
            .any(|(symbol_id, line, bound)| {
                owns(symbol, symbol_id, line) && normalized_trace_id(bound) == trace_id
            })
    }

    /// Findings for the ids that `symbol` names without binding them. `linked`
    /// says whether it binds any id.
    #[implements("FR-099-AC-7", "FR-099-AC-13", "FR-099-AC-14", "FR-099-AC-19")]
    pub(super) fn unbound_id_findings(&self, symbol: &Symbol, linked: bool) -> Vec<ImpactFinding> {
        let is_test = symbol.kind.binds_trace_ids();
        let mut findings = Vec::new();
        // On the base side the change removes or replaces the tags of test code.
        if self.side == RevisionSide::Base && !self.is_production(symbol) {
            return findings;
        }
        for mention in self.mentions.iter().filter(|mention| {
            self.is_owner(Some(symbol), mention)
                && !self.binds(symbol, &mention.trace_id)
                && !only_in_title(symbol, mention)
        }) {
            let in_marker = self.in_marker_syntax(Some(symbol), mention);
            let checked = if is_test && is_c_family(symbol.language) {
                // The comment block above the test is where it declares its ids.
                !linked && mention.line < symbol.line
            } else if is_test {
                // Test bodies hold ids as data, except that a TypeScript test
                // declares its own there.
                self.is_quoted(mention)
                    && (mention.bucket == MentionBucket::EvidenceNearMiss
                        || symbol.language == SourceLanguage::Typescript && !linked)
            } else {
                !linked || in_marker
            };
            if checked && (in_marker || self.spec.kinds.admits(&mention.trace_id)) {
                let is_marker = in_marker || is_test;
                self.push(&mut findings, mention, &symbol.qualified_name, is_marker);
            }
        }
        findings
    }

    /// Findings for the ids on changed lines that no declared symbol holds: a
    /// test registered under a computed title, a module-level `pytestmark`, or a
    /// wrapper around an anonymous function.
    #[implements("FR-099-AC-13", "FR-099-AC-14")]
    pub(super) fn file_level_findings(&self, range: LineRange) -> Vec<ImpactFinding> {
        let mut findings = Vec::new();
        let file = self.symbols.iter().find(|symbol| is_file_symbol(symbol));
        let Some(file) = file.filter(|_| self.side == RevisionSide::Head) else {
            return findings;
        };
        for mention in self.mentions.iter().filter(|mention| {
            (range.start..=range.end).contains(&mention.line) && self.is_owner(None, mention)
        }) {
            let in_marker = self.in_marker_syntax(None, mention);
            if in_marker || self.is_quoted(mention) && self.spec.kinds.admits(&mention.trace_id) {
                self.push(&mut findings, mention, &file.qualified_name, in_marker);
            }
        }
        findings
    }

    /// Add the finding for one unbound token, once.
    fn push(
        &self,
        findings: &mut Vec<ImpactFinding>,
        mention: &Mention,
        symbol: &str,
        is_marker: bool,
    ) {
        let finding = self
            .spec
            .finding(self.path, &mention.trace_id, symbol, self.side)
            .or_else(|| {
                is_marker.then(|| ImpactFinding::NonBindingMarker {
                    path: self.path.to_owned(),
                    trace_id: mention.trace_id.clone(),
                    line: mention.line,
                    symbol: symbol.to_owned(),
                    side: self.side,
                })
            });
        if let Some(finding) = finding.filter(|finding| !findings.contains(finding)) {
            findings.push(finding);
        }
    }

    /// Whether the token stands in an attribute, decorator or wrapper call of
    /// `symbol`, or in a wrapper call that attaches to no declaration.
    fn in_marker_syntax(&self, symbol: Option<&Symbol>, mention: &Mention) -> bool {
        let covers = |line: usize, text: &str| {
            (line..=line + text.matches('\n').count()).contains(&mention.line)
                && text.contains(&mention.trace_id)
        };
        symbol.is_some_and(|symbol| {
            symbol
                .attributes
                .iter()
                .any(|attribute| covers(attribute.line, &attribute.text))
        }) || self
            .graph
            .unattached_syntax
            .iter()
            .any(|call| call.path == self.path && covers(call.line, &call.candidate))
    }

    /// Whether the token is in a string literal rather than in a comment.
    fn is_quoted(&self, mention: &Mention) -> bool {
        self.unquoted
            .get(mention.line.saturating_sub(1))
            .is_some_and(|line| !line.contains(&mention.trace_id))
    }
}

/// Whether the span of `outer` holds the declaration of `inner`.
fn encloses(outer: &Symbol, inner: &Symbol) -> bool {
    (outer.line, outer.column) < (inner.line, inner.column) && inner.end_line <= outer.end_line
}

/// Whether the token is only in the registered title of `symbol`. A title names
/// a test and tags nothing.
fn only_in_title(symbol: &Symbol, mention: &Mention) -> bool {
    symbol.qualified_name.contains(&mention.trace_id)
        && mention.excerpt.contains(&symbol.qualified_name)
        && !mention
            .excerpt
            .replacen(&symbol.qualified_name, "", 1)
            .contains(&mention.trace_id)
}
