//! Requirement-link findings of the changed code in one file (FR-099-AC-7,
//! FR-099-AC-13, FR-099-AC-14, FR-099-AC-19, FR-099-AC-23).
//!
//! Everything here reads the binder's result: its relations, its index of
//! id-shaped tokens and the syntax candidates of the extractor. It holds no form
//! of a trace marker.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use regex::Regex;

use super::files::{has_attached_tags, is_c_family};
use super::go::is_generated;
use super::layout::Layout;
use super::suites::{is_base_class, tests_of_hook, tests_of_suite, Nesting, TestKey};
use super::tree::{FileParts, Tree};
use super::{ImpactFinding, LineRange, RevisionSide};
use crate::corpus::unread::leading_id;
use crate::symbols::trace::{
    first_attached_line, is_file_symbol, mask_source_string_contents, normalized_trace_id,
    trace_id_segments, IdKinds, ImplementsRelation, Mention, MentionBucket,
};
use crate::symbols::{Symbol, SymbolKind};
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
        let available_ids = normalized(available);
        let mut unavailable_ids = normalized(unavailable);
        // An unread page can be named by its file name: `FR-902-some-title`.
        unavailable_ids.extend(
            unavailable
                .iter()
                .filter_map(|entry| leading_id(entry))
                .map(|id| normalized_trace_id(&id.artifact))
                .filter(|id| !available_ids.contains(id)),
        );
        Self {
            available: available_ids,
            unavailable: unavailable_ids,
            kinds: IdKinds::from_minted(available.union(unavailable)),
        }
    }

    /// The finding for an id that `symbol` names, or `None` when the supplied
    /// specification holds the id.
    #[implements("FR-099-AC-7", "FR-099-AC-8", "FR-099-AC-13")]
    pub(super) fn finding(
        &self,
        path: &str,
        trace_id: &str,
        symbol: &str,
        side: RevisionSide,
    ) -> Option<ImpactFinding> {
        let normalized = normalized_trace_id(trace_id);
        let (path, trace_id, symbol) = (path.to_owned(), trace_id.to_owned(), symbol.to_owned());
        if self.unavailable.contains(&normalized)
            || (!self.available.contains(&normalized) && self.is_of_unread_requirement(&trace_id))
        {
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

    /// Whether `id` is a criterion of a requirement that only an unread page states.
    #[implements("FR-099-AC-8")]
    fn is_of_unread_requirement(&self, id: &str) -> bool {
        let segments = trace_id_segments(id);
        let [requirement @ .., kind, _] = segments.as_slice() else {
            return false;
        };
        let requirement = requirement.concat();
        matches!(kind.as_str(), "AC" | "CON" | "VC")
            && self.unavailable.contains(&requirement)
            && !self.available.contains(&requirement)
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

/// Whether `range` touches the declaration of `symbol` or the annotations above
/// it: a change of a tag alone changes what the symbol claims.
#[implements("FR-099-AC-1", "FR-099-AC-13")]
pub(super) fn overlaps(symbol: &Symbol, range: LineRange) -> bool {
    first_attached_line(symbol) <= range.end && range.start <= symbol.end_line
}

/// One file on one revision side. Its symbols are named by their position in
/// [`Self::symbols`].
pub(super) struct FileLinks<'a> {
    path: &'a str,
    tree: &'a Tree<'a>,
    parts: &'a FileParts<'a>,
    spec: &'a SpecIds,
    /// The declared symbols of each qualified name.
    by_name: BTreeMap<&'a str, Vec<usize>>,
    nesting: Nesting,
    /// Whether each symbol is a hook of a Unity program.
    is_hook: Vec<bool>,
    /// The tokens of each symbol that is the innermost one around them.
    mentions: Vec<Vec<&'a Mention>>,
    /// The tokens in no declared symbol.
    file_mentions: Vec<&'a Mention>,
    /// The lines of the source, and the same with string contents blanked.
    lines: Vec<&'a str>,
    unquoted: Vec<String>,
    is_generated_go: bool,
}

impl<'a> FileLinks<'a> {
    /// The links of `path`, or `None` when the revision holds nothing of it.
    pub(super) fn new(tree: &'a Tree<'a>, path: &str, spec: &'a SpecIds) -> Option<Self> {
        let parts = tree.parts(path)?;
        let file = parts.file?;
        let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (at, symbol) in parts.symbols.iter().enumerate() {
            if !is_file_symbol(symbol) {
                by_name.entry(&symbol.qualified_name).or_default().push(at);
            }
        }
        let mut mentions = vec![Vec::new(); parts.symbols.len()];
        let mut file_mentions = Vec::new();
        for mention in parts.mentions.iter().copied() {
            // The index names the innermost symbol. Of declarations with one name,
            // the innermost around the line is the one.
            let owner = mention
                .symbol
                .as_deref()
                .and_then(|name| by_name.get(name))
                .into_iter()
                .flatten()
                .copied()
                .filter(|at| spans(parts.symbols[*at], mention.line))
                .max_by_key(|at| {
                    let symbol = parts.symbols[*at];
                    (first_attached_line(symbol), symbol.line, symbol.column)
                });
            match owner {
                Some(at) => mentions[at].push(mention),
                None => file_mentions.push(mention),
            }
        }
        Some(Self {
            path: &file.path,
            tree,
            parts,
            spec,
            by_name,
            nesting: Nesting::new(&parts.symbols),
            is_hook: parts
                .symbols
                .iter()
                .map(|symbol| tests_of_hook(tree, symbol).is_some())
                .collect(),
            mentions,
            file_mentions,
            lines: file.source.lines().collect(),
            is_generated_go: file.language == SourceLanguage::Go && is_generated(&file.source),
            unquoted: mask_source_string_contents(&file.source, file.language)
                .lines()
                .map(str::to_owned)
                .collect(),
        })
    }

    /// The symbol at `at`.
    pub(super) fn symbol(&self, at: usize) -> &'a Symbol {
        self.parts.symbols[at]
    }

    /// The declared symbols with this qualified name.
    pub(super) fn named(&self, name: &str) -> &[usize] {
        self.by_name
            .get(name)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The declared symbols that overlap `range`.
    #[implements("FR-099-AC-1", "FR-099-AC-12")]
    pub(super) fn changed_symbols(&self, range: LineRange) -> Vec<usize> {
        (0..self.parts.symbols.len())
            .filter(|at| {
                let symbol = self.symbol(*at);
                !is_file_symbol(symbol) && overlaps(symbol, range)
            })
            .collect()
    }

    /// Whether a requirement link is expected on the symbol. No tag can stay in a
    /// generated Go file.
    #[implements("FR-099-AC-14", "FR-099-AC-18", "FR-099-AC-30")]
    pub(super) fn is_production(&self, at: usize) -> bool {
        !self.is_generated_go && self.is_behaviour(at)
    }

    /// Whether the symbol holds behaviour of the product, in a generated file too.
    /// Outside Rust the suites, and what stands inside a test or a suite, are test
    /// code.
    #[implements("FR-099-AC-14", "FR-099-AC-18", "FR-099-AC-30")]
    pub(super) fn is_behaviour(&self, at: usize) -> bool {
        let symbol = self.symbol(at);
        symbol.kind.carries_implements()
            && (symbol.language == SourceLanguage::Rust
                || !(self.nesting.is_suite(at)
                    || self.nesting.is_in_test_code(at)
                    || self.is_namespace(symbol)
                    || self.is_hook[at]))
    }

    /// A C++ or C# namespace, which names a scope and holds no behaviour of its own.
    fn is_namespace(&self, symbol: &Symbol) -> bool {
        matches!(
            symbol.language,
            SourceLanguage::Cpp | SourceLanguage::Csharp
        ) && symbol.kind == SymbolKind::Container
            && self
                .lines
                .get(symbol.line.saturating_sub(1))
                .and_then(|line| line.get(symbol.column.saturating_sub(1)..))
                .is_some_and(|text| {
                    text.split_whitespace()
                        .find(|word| *word != "inline")
                        .is_some_and(|word| word == "namespace")
                })
    }

    /// Whether the symbol is shared test code: a suite, or a hook of a Unity program.
    /// In Rust such code is a production symbol.
    #[implements("FR-099-AC-25")]
    pub(super) fn is_shared(&self, at: usize) -> bool {
        self.symbol(at).language != SourceLanguage::Rust
            && (self.nesting.is_suite(at) || self.is_hook[at])
    }

    /// The tests found in this revision that run the shared test code at `at`.
    #[implements("FR-099-AC-25")]
    pub(super) fn sharing_tests(&self, at: usize) -> BTreeSet<TestKey<'a>> {
        if self.is_hook[at] {
            tests_of_hook(self.tree, self.symbol(at)).unwrap_or_default()
        } else {
            tests_of_suite(self.tree, self.path, &self.nesting, at)
        }
    }

    /// Whether another class can run the Python, C# or Java test at `at`, see
    /// [`is_base_class`] and [`super::suites::Classes::is_named`].
    #[implements("FR-099-AC-25", "FR-099-AC-27", "FR-099-AC-28")]
    pub(super) fn is_inherited(&self, at: usize) -> bool {
        let language = self.symbol(at).language;
        let mut suites = std::iter::successors(self.nesting.suite_of(at), |suite| {
            self.nesting.suite_of(*suite)
        });
        match language {
            SourceLanguage::Python => suites
                .next()
                .is_some_and(|at| self.tree.classes().is_named(self.symbol(at).bare_name())),
            SourceLanguage::Csharp => suites
                .next()
                .is_some_and(|at| is_base_class(self.tree, self.symbol(at))),
            // JUnit runs a `@Nested` class in every class based on one around it.
            SourceLanguage::Java => suites.any(|at| is_base_class(self.tree, self.symbol(at))),
            _ => false,
        }
    }

    /// Whether `range` touches a line of the shared test code at `at` that is not
    /// blank and that no test or suite inside it holds alone.
    #[implements("FR-099-AC-25")]
    pub(super) fn changes_own_code(&self, at: usize, range: LineRange, layout: &Layout) -> bool {
        let symbol = self.symbol(at);
        let start = first_attached_line(symbol).max(range.start);
        let end = symbol.end_line.min(range.end).min(self.lines.len());
        let mut own: Vec<bool> = (start..=end).map(|line| !layout.is_blank(line)).collect();
        for inner in 0..self.parts.symbols.len() {
            let held = self.symbol(inner);
            let lines = first_attached_line(held).max(start)..=held.end_line.min(end);
            if !lines.is_empty()
                && (held.kind == SymbolKind::TestFunction || self.nesting.is_suite(inner))
                && self.nesting.holds(at, inner)
            {
                for line in lines.filter(|line| !layout.is_crowded(*line)) {
                    own[line - start] = false;
                }
            }
        }
        own.contains(&true)
    }

    /// The ids that the changed test verifies. Empty on the base side: the change
    /// removes or replaces the tags there.
    #[implements("FR-099-AC-13")]
    pub(super) fn verified_ids(&self, at: usize) -> Vec<&'a str> {
        match self.tree.side {
            RevisionSide::Base => Vec::new(),
            RevisionSide::Head => self.tree.verified_ids(self.symbol(at)),
        }
    }

    /// The ids that the symbol implements or verifies.
    fn bound_ids(&self, at: usize) -> Vec<&'a str> {
        let symbol = self.symbol(at);
        let mut ids = self.tree.implemented_ids(symbol);
        ids.extend(self.tree.verified_ids(symbol));
        ids
    }

    /// Whether the token names an id that `ids` holds.
    fn is_among(mention: &Mention, ids: &[&str]) -> bool {
        let trace_id = normalized_trace_id(&mention.trace_id);
        ids.iter().any(|id| normalized_trace_id(id) == trace_id)
    }

    /// Findings for the ids that the symbol names without binding them.
    #[implements("FR-099-AC-7", "FR-099-AC-13", "FR-099-AC-14", "FR-099-AC-19")]
    pub(super) fn unbound_id_findings(&self, at: usize) -> Vec<ImpactFinding> {
        let mut findings = Vec::new();
        // On the base side the change removes or replaces the tags of test code.
        if self.tree.side == RevisionSide::Base && !self.is_production(at) {
            return findings;
        }
        let symbol = self.symbol(at);
        for range in self
            .parts
            .ranges
            .iter()
            .filter(|range| range.symbol == symbol.qualified_name && spans(symbol, range.line))
        {
            findings.push(ImpactFinding::NonBindingMarker {
                path: self.path.to_owned(),
                trace_id: range.range_text.clone(),
                line: range.line,
                symbol: symbol.qualified_name.clone(),
                side: self.tree.side,
            });
        }
        if self.mentions[at].is_empty() {
            return findings;
        }
        let bound = self.bound_ids(at);
        for mention in self.mentions[at].iter().copied() {
            if Self::is_among(mention, &bound) || !self.is_unbound_tag(at, mention, &bound) {
                continue;
            }
            let in_marker = self.in_marker_syntax(Some(symbol), mention);
            if in_marker || self.spec.kinds.admits(&mention.trace_id) {
                // An unlinked production symbol has a finding for the missing link.
                let is_marker = in_marker || symbol.kind.binds_trace_ids() || !bound.is_empty();
                self.push(&mut findings, mention, &symbol.qualified_name, is_marker);
            }
        }
        findings
    }

    /// Whether the unbound token stands where its symbol declares ids. `bound` are
    /// the ids that the symbol binds.
    fn is_unbound_tag(&self, at: usize, mention: &Mention, bound: &[&str]) -> bool {
        let symbol = self.symbol(at);
        if only_in_title(symbol, mention) {
            return false;
        }
        let linked = !bound.is_empty();
        let is_test = symbol.kind.binds_trace_ids();
        if matches!(
            symbol.language,
            SourceLanguage::Csharp | SourceLanguage::Java
        ) {
            // Only an attribute or annotation declares an id, and it can hold one as data too.
            self.in_marker_syntax(Some(symbol), mention)
                && (!linked || self.is_written_as_bound(symbol, mention, bound))
        } else if is_c_family(symbol.language) && mention.line < symbol.line {
            // A comment can also refer to a requirement that it does not claim.
            let is_unknown = self
                .spec
                .finding(self.path, &mention.trace_id, "", self.tree.side)
                .is_some();
            !linked || is_unknown || self.is_written_as_bound(symbol, mention, bound)
        } else if is_c_family(symbol.language) && is_test {
            false
        } else if is_test && symbol.language == SourceLanguage::Go {
            // Any other call in the body can hold an id as data.
            self.in_unread_call(mention)
        } else if is_test {
            // Test bodies hold ids as data, except that a TypeScript test declares
            // its own there.
            self.is_quoted(mention)
                && (mention.bucket == MentionBucket::EvidenceNearMiss
                    || symbol.language == SourceLanguage::Typescript
                        && (!linked || self.is_written_as_bound(symbol, mention, bound)))
        } else {
            !linked || self.in_marker_syntax(Some(symbol), mention)
        }
    }

    /// Whether the word before the token is the one before an id that `symbol`
    /// binds: `trace` in `trace('FR-001')`, beside `trace("FR-002")`.
    fn is_written_as_bound(&self, symbol: &Symbol, mention: &Mention, bound: &[&str]) -> bool {
        let line_of = |line: usize| self.lines.get(line - 1).copied().unwrap_or_default();
        let Some(word) = word_before(line_of(mention.line), &mention.trace_id) else {
            return false;
        };
        (first_attached_line(symbol)..=symbol.end_line).any(|line| {
            bound.iter().any(|id| {
                word_before(line_of(line), id).is_some_and(|other| other.eq_ignore_ascii_case(word))
            })
        })
    }

    /// Findings for the ids on changed lines that no declared symbol holds: a
    /// test registered under a computed title, a module-level `pytestmark`, or a
    /// wrapper around an anonymous function.
    #[implements("FR-099-AC-13", "FR-099-AC-14")]
    pub(super) fn file_level_findings(&self, range: LineRange) -> Vec<ImpactFinding> {
        let mut findings = Vec::new();
        let mut symbols = self.parts.symbols.iter();
        let file = symbols.find(|symbol| is_file_symbol(symbol));
        let Some(file) = file.filter(|_| self.tree.side == RevisionSide::Head) else {
            return findings;
        };
        for mention in self.file_mentions.iter().copied() {
            if !(range.start..=range.end).contains(&mention.line) {
                continue;
            }
            let in_marker = self.in_marker_syntax(None, mention);
            if in_marker || self.is_quoted(mention) && self.spec.kinds.admits(&mention.trace_id) {
                self.push(&mut findings, mention, &file.qualified_name, in_marker);
            }
        }
        findings
    }

    /// Whether the token is a test tag that extraction or the binder did not read.
    /// `forms` are the declared `verifies` forms of the language.
    #[implements("FR-099-AC-23")]
    pub(super) fn is_unread_test_tag(&self, mention: &Mention, forms: &[Regex]) -> bool {
        // A helper inside a test can hold the tag of the test.
        let is_read = self.parts.symbols.iter().any(|symbol| {
            spans(symbol, mention.line) && Self::is_among(mention, &self.tree.verified_ids(symbol))
        });
        if is_read {
            return false;
        }
        if mention.language == SourceLanguage::Go.as_str() {
            return self.in_unread_call(mention);
        }
        let owner = (0..self.mentions.len()).find(|at| {
            self.mentions[*at]
                .iter()
                .any(|other| std::ptr::eq(*other, mention))
        });
        if self.matches_form(owner, mention, forms) {
            return true;
        }
        let in_test_file = || {
            let mut symbols = self.parts.symbols.iter();
            symbols.any(|symbol| symbol.kind.binds_trace_ids())
        };
        let is_tag = |symbol: Option<&Symbol>| {
            matches!(mention.language.as_str(), "typescript" | "python")
                && in_test_file()
                && !symbol.is_some_and(|symbol| only_in_title(symbol, mention))
                && (self.in_marker_syntax(symbol, mention)
                    || self.is_quoted(mention) && !self.is_in_docstring(mention))
        };
        match owner {
            None => is_tag(None),
            Some(at) if self.symbol(at).kind.binds_trace_ids() => {
                self.is_unbound_tag(at, mention, &self.bound_ids(at))
            }
            Some(at) => self.nesting.is_suite(at) && is_tag(Some(self.symbol(at))),
        }
    }

    /// Whether a declared `verifies` form reads the token as a tag.
    fn matches_form(&self, owner: Option<usize>, mention: &Mention, forms: &[Regex]) -> bool {
        let reads = |form: &Regex, text: &str| {
            form.find_iter(text)
                .any(|found| found.as_str().contains(&mention.trace_id))
        };
        let Some(file) = self.parts.file else {
            return false;
        };
        if has_attached_tags(file.language) {
            // The forms of these languages match one comment, mark or attribute.
            let claims = owner.map(|at| self.symbol(at)).into_iter();
            let claims = claims
                .flat_map(|symbol| symbol.tag_comments.iter().chain(&symbol.attributes))
                .collect::<Vec<_>>();
            return forms.iter().any(|form| {
                reads(form, &mention.excerpt)
                    || claims.iter().any(|comment| {
                        covers(comment.line, &comment.text, mention) && reads(form, &comment.text)
                    })
            });
        }
        if !self.is_quoted(mention) {
            return false;
        }
        let markers = owner.map_or(&[][..], |at| self.symbol(at).attributes.as_slice());
        forms.iter().any(|form| {
            markers.iter().any(|marker| {
                covers(marker.line, &marker.text, mention) && reads(form, &marker.text)
            }) || form.find_iter(&file.source).any(|found| {
                if !found.as_str().contains(&mention.trace_id) {
                    return false;
                }
                let line = file.source[..found.start()].matches('\n').count() + 1;
                // In a string the marker itself is blanked, and then it is data.
                let word = found.as_str().split(['"', '\'']).next().unwrap_or_default();
                let word = word.trim().lines().next().unwrap_or_default();
                covers(line, found.as_str(), mention)
                    && self
                        .unquoted
                        .get(line - 1)
                        .is_some_and(|code| code.contains(word))
            })
        })
    }

    /// The name that a finding gives the symbol around the token.
    pub(super) fn name_around(&self, mention: &Mention) -> String {
        mention
            .symbol
            .clone()
            .unwrap_or_else(|| self.path.to_owned())
    }

    /// Add the finding for one unbound token, once.
    fn push(
        &self,
        findings: &mut Vec<ImpactFinding>,
        mention: &Mention,
        symbol: &str,
        is_marker: bool,
    ) {
        let side = self.tree.side;
        let finding = self
            .spec
            .finding(self.path, &mention.trace_id, symbol, side)
            .or_else(|| {
                is_marker.then(|| ImpactFinding::NonBindingMarker {
                    path: self.path.to_owned(),
                    trace_id: mention.trace_id.clone(),
                    line: mention.line,
                    symbol: symbol.to_owned(),
                    side,
                })
            });
        if let Some(finding) = finding.filter(|finding| !findings.contains(finding)) {
            findings.push(finding);
        }
    }

    /// Whether the token stands in an attribute, decorator or wrapper call of
    /// `symbol`, or in a wrapper call that attaches to no declaration.
    fn in_marker_syntax(&self, symbol: Option<&Symbol>, mention: &Mention) -> bool {
        let of_symbol = symbol.is_some_and(|symbol| {
            let mut attributes = symbol.attributes.iter();
            attributes.any(|attribute| covers(attribute.line, &attribute.text, mention))
        });
        let mut unattached = self.parts.unattached.iter();
        of_symbol
            || unattached.any(|call| covers(call.line, &call.candidate, mention))
            || self.in_unread_call(mention)
    }

    /// Whether the token is in a marker call of Go that binds nothing.
    #[implements("FR-099-AC-30")]
    fn in_unread_call(&self, mention: &Mention) -> bool {
        let mut calls = self.parts.unread_calls.iter();
        calls.any(|call| {
            if mention.line < call.line {
                return false;
            }
            // The call is still open at the line of the token, or starts there.
            let mut depth = 0_i64;
            let above = self.unquoted.get(call.line - 1..mention.line - 1);
            above.unwrap_or_default().iter().all(|line| {
                depth += line.matches('(').count() as i64;
                depth -= line.matches(')').count() as i64;
                depth > 0
            })
        })
    }

    /// Whether the token is on a line of a Python docstring, or of another text that
    /// holds no code. Such prose names a requirement and tags nothing.
    fn is_in_docstring(&self, mention: &Mention) -> bool {
        let line = self.unquoted.get(mention.line.saturating_sub(1));
        line.is_some_and(|line| {
            let code = line.replace("\"\"\"", "").replace("'''", "");
            mention.language == "python" && code.trim().is_empty()
        })
    }

    /// Whether the token is in a string literal rather than in a comment.
    fn is_quoted(&self, mention: &Mention) -> bool {
        self.unquoted
            .get(mention.line.saturating_sub(1))
            .is_some_and(|line| !line.contains(&mention.trace_id))
    }
}

/// Whether `line` is in `symbol` or in what is attached to it.
fn spans(symbol: &Symbol, line: usize) -> bool {
    (first_attached_line(symbol)..=symbol.end_line).contains(&line)
}

/// Whether `text`, which starts on `line`, holds the token.
fn covers(line: usize, text: &str, mention: &Mention) -> bool {
    (line..=line + text.matches('\n').count()).contains(&mention.line)
        && text.contains(&mention.trace_id)
}

/// The last word before `id` in `line` that is not itself an id.
fn word_before<'l>(line: &'l str, id: &str) -> Option<&'l str> {
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    let mut text = line.split_once(id)?.0;
    loop {
        text = text.trim_end_matches(|c: char| !is_word(c));
        let word = &text[text.trim_end_matches(is_word).len()..];
        if word.is_empty() {
            return None;
        }
        if !(word.contains('-') && word.ends_with(|c: char| c.is_ascii_digit())) {
            return Some(word);
        }
        text = &text[..text.len() - word.len()];
    }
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

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::word_before;

    #[trace("FR-099-AC-13", "FR-099-AC-19")]
    #[test]
    fn the_word_before_an_id_skips_quotes_and_other_ids() {
        for (line, word) in [
            ("// trace: FR-002 (partly)", Some("trace")),
            ("  trace(\"FR-001\", 'FR-002');", Some("trace")),
            ("// FR-002", None),
            ("see FR-002", Some("see")),
            ("no id", None),
        ] {
            assert_eq!(word_before(line, "FR-002"), word, "{line}");
        }
    }
}
