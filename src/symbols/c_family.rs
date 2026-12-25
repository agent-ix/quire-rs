//! Shared structural extraction for C-family grammars (FR-051).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language, ParsedFile};

use super::descent::{descend, too_many_scopes, Below, Place, MAX_SCOPES};
use super::macro_marks::{self, Mark, Marks};
use super::unity_fixture::{self, Fixture};
use super::{macro_names, RawSymbol, Run, SourceAttribute, SymbolKind};
use crate::traceability::TraceMarkerSyntax;

#[derive(Clone, Copy)]
enum Family {
    C,
    Cpp,
}

/// The reason of the report on a definition whose name cannot be read.
const UNNAMED_DECLARATION: &str = "unnamed-declaration";

/// What one C or C++ file yields.
pub(crate) struct Parsed {
    pub symbols: Vec<RawSymbol>,
    /// Every definition that yields no symbol: its line, the reason token and
    /// the cause in words.
    pub unread: Vec<(usize, &'static str, String)>,
    /// Whether the grammar did not follow the text somewhere (FR-051-AC-71).
    #[cfg_attr(
        not(all(feature = "c-symbols", feature = "cpp-symbols")),
        allow(dead_code)
    )]
    pub has_fault: bool,
}

impl Parsed {
    fn report(&mut self, node: Node<'_>, reason: &'static str, text: String) {
        self.unread
            .push((node.start_position().row + 1, reason, text));
    }

    fn report_unnamed(&mut self, node: Node<'_>) {
        let text = "no name can be read for this definition; it yields no symbol";
        self.report(node, UNNAMED_DECLARATION, text.to_owned());
    }
}

#[implements(
    "FR-051-AC-1",
    "FR-051-AC-9",
    "FR-051-AC-60",
    "FR-051-AC-61",
    "FR-051-AC-62",
    "FR-051-AC-64",
    "FR-051-AC-67",
    "FR-051-AC-68",
    "FR-051-AC-69",
    "FR-051-AC-70"
)]
pub(crate) fn parse(source: &str, language: Language, cpp: bool) -> Result<Parsed, String> {
    read(source, source, language, cpp)
}

/// Whether `reading` is none, or reports a definition that it could not name.
pub(crate) fn lacks_definition(reading: &Result<Parsed, String>) -> bool {
    reading.as_ref().map_or(true, |parsed| {
        parsed
            .unread
            .iter()
            .any(|(_, reason, _)| *reason == UNNAMED_DECLARATION)
    })
}

/// `first`, the reading of `source`, or in its place a second reading without the
/// macro names that stand where the languages allow no name. The second is tried
/// only where the first lacks a definition, and taken only where it lacks no
/// symbol of the first.
#[implements("FR-051-AC-73", "FR-051-AC-74")]
pub(crate) fn read_macro_names(
    source: &str,
    language: Language,
    cpp: bool,
    first: Result<Parsed, String>,
) -> Result<Parsed, String> {
    if !lacks_definition(&first) {
        return first;
    }
    let macros = macro_names::find(&macro_marks::without_marks(source));
    if macros.is_empty() {
        return first;
    }
    let Some(text) = blank(source, &macros) else {
        return first;
    };
    let second = read(source, &text, language, cpp);
    match (&first, &second) {
        (Ok(_), Err(_)) => first,
        (Ok(one), Ok(other)) if !keeps_all(&one.symbols, &other.symbols) => first,
        _ => second,
    }
}

/// What a second reading must keep of a symbol: its name, its kind, whether it
/// runs, and its comments and marks.
type Kept<'a> = (&'a str, &'a str, Run, Vec<(usize, &'a str)>);

/// Whether each of `symbols` is in `others` too, with the same claims.
fn keeps_all(symbols: &[RawSymbol], others: &[RawSymbol]) -> bool {
    fn count(symbols: &[RawSymbol]) -> BTreeMap<Kept<'_>, usize> {
        let mut counts = BTreeMap::new();
        for symbol in symbols {
            let comments = symbol
                .tag_comments
                .iter()
                .chain(&symbol.attributes)
                .map(|comment| (comment.line, comment.text.as_str()))
                .collect::<Vec<_>>();
            let key = (
                symbol.qualified_name.as_str(),
                symbol.kind.as_str(),
                symbol.run,
                comments,
            );
            *counts.entry(key).or_insert(0) += 1;
        }
        counts
    }
    let others = count(others);
    count(symbols)
        .iter()
        .all(|(key, count)| others.get(key).is_some_and(|other| other >= count))
}

/// `source` with each byte of `ranges` replaced by one space. Line ends stay, so
/// nothing else moves.
fn blank(source: &str, ranges: &[Range<usize>]) -> Option<String> {
    let mut text = source.as_bytes().to_vec();
    for byte in ranges.iter().flat_map(Clone::clone) {
        if !matches!(text[byte], b'\n' | b'\r') {
            text[byte] = b' ';
        }
    }
    String::from_utf8(text).ok()
}

/// `source` with the comma after an empty instantiation prefix blanked:
/// `INSTANTIATE_TEST_SUITE_P(, Suite, ...)` is valid GoogleTest that the
/// grammar cannot read. Offsets and lines stay.
#[implements("FR-051-AC-114")]
fn blank_empty_prefixes(source: &str) -> Option<String> {
    const INSTANTIATIONS: [&str; 4] = [
        "INSTANTIATE_TEST_SUITE_P",
        "INSTANTIATE_TEST_CASE_P",
        "INSTANTIATE_TYPED_TEST_SUITE_P",
        "INSTANTIATE_TYPED_TEST_CASE_P",
    ];
    let commas: Vec<Range<usize>> = macro_names::tokens(source)
        .windows(3)
        .filter(|w| INSTANTIATIONS.contains(&w[0].text) && w[1].text == "(" && w[2].text == ",")
        .map(|w| w[2].start..w[2].end())
        .collect();
    (!commas.is_empty()).then(|| blank(source, &commas))?
}

/// Read `text`, which is `source` or a copy with some bytes replaced by spaces.
#[implements("FR-051-AC-93")]
fn read(source: &str, text: &str, language: Language, cpp: bool) -> Result<Parsed, String> {
    let family = if cpp { Family::Cpp } else { Family::C };
    let prefixed = blank_empty_prefixes(text);
    let text = prefixed.as_deref().unwrap_or(text);
    let marks = macro_marks::find(text);
    let text = &*marks.blank(text);
    let (text, fixtures) = match family {
        Family::C => unity_fixture::find(text),
        Family::Cpp => (text.into(), BTreeMap::new()),
    };
    let text = &*text;
    let direct = parse_text(text, language)?;
    let guards = direct.diagnostic().and_then(|_| blank_linkage_guards(text));
    // Blanking keeps every byte offset, so the nodes of either tree index `source`.
    let parsed = match &guards {
        Some((text, halves)) => Some(parse_text(text, language)?)
            .filter(|blanked| {
                // A file that stays unreadable is reported at its remaining cause.
                blanked.diagnostic().is_some() || share_brace_scopes(blanked.root_node(), halves)
            })
            .unwrap_or(direct),
        None => direct,
    };
    if let Some(diagnostic) = parsed.diagnostic() {
        return Err(format!(
            "line {}: unresolvable declaration structure (column {})",
            diagnostic.line(),
            diagnostic.column()
        ));
    }
    let root = parsed.root_node();
    let includes = Includes::from_tree(root, source);
    let mut out = Parsed {
        symbols: Vec::new(),
        unread: Vec::new(),
        has_fault: false,
    };
    let unity = if matches!(family, Family::C) && includes.unity {
        registered_tests(root, source, &includes, &mut out)
    } else {
        BTreeSet::new()
    };
    let reading = Reading {
        source,
        family,
        includes: &includes,
        unity: &unity,
        marks: &marks,
        fixtures: &fixtures,
    };
    reading.walk(root, &mut out)?;
    Ok(out)
}

fn parse_text(text: &str, language: Language) -> Result<ParsedFile<'_>, String> {
    parse_file(language, "<source>", text).map_err(|error| format!("parse: {error}"))
}

/// Blank both halves of each linkage guard: a `__cplusplus` conditional whose
/// whole content is `extern "C" {`, and a later one whose whole content is `}`.
/// Neither grammar reads a brace pair that two conditionals split.
///
/// Every blanked byte becomes one space and line ends stay, so no declaration
/// moves; a conditional with any other content is left alone, so none is
/// hidden. Returns the text and the halves in order, or `None` where opening and
/// closing halves do not alternate.
pub(super) fn blank_linkage_guards(source: &str) -> Option<(String, Vec<Range<usize>>)> {
    const HALVES: [&str; 2] = ["extern\"C\"{", "}"];
    let mut halves = Vec::new();
    let mut block: Option<(usize, String)> = None;
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        block = match (code_of_line(line).as_deref(), block) {
            (
                Some("#ifdef __cplusplus" | "#if defined(__cplusplus)" | "#if defined __cplusplus"),
                _,
            ) => Some((start, String::new())),
            (Some("#endif"), Some((from, body))) => {
                let content = compact(&body);
                if content == HALVES[halves.len() % 2] {
                    halves.push(from..offset);
                } else if HALVES.contains(&content.as_str()) {
                    return None;
                }
                None
            }
            (Some(code), Some((from, body))) => Some((from, body + "\n" + code)),
            _ => None,
        };
    }
    if halves.is_empty() || halves.len() % 2 != 0 {
        return None;
    }
    Some((blank(source, &halves)?, halves))
}

/// Whether both halves of every guard stand in one brace scope. Where they do
/// not, the closing brace may belong to something else than `extern "C"`.
fn share_brace_scopes(root: Node<'_>, halves: &[Range<usize>]) -> bool {
    // The scope of a half is the innermost node around it that is no conditional.
    let scope = |half: &Range<usize>| {
        let mut cursor = root.walk();
        let (mut around, mut scope) = (Some(root), None);
        while let Some(node) = around {
            if !is_conditional(node) {
                scope = Some(node.id());
            }
            around = node
                .children(&mut cursor)
                .find(|child| child.start_byte() <= half.start && half.end <= child.end_byte());
        }
        scope
    };
    halves
        .chunks(2)
        .all(|pair| scope(&pair[0]) == scope(&pair[pair.len() - 1]))
}

/// Whether `node` belongs to the preprocessor, which declares no scope.
fn is_conditional(node: Node<'_>) -> bool {
    node.kind().starts_with("preproc_")
}

/// The scopes around a node, each as the number of its own ancestors.
#[derive(Clone, Copy, Default)]
struct Scopes {
    /// The innermost ancestor that is not a preprocessor conditional.
    inner: Option<usize>,
    /// The innermost ancestor seen through what may enclose a definition.
    declaring: Option<usize>,
}

impl Scopes {
    /// The scopes around the children of the node at `place`, which stands in
    /// `self`.
    fn below(self, place: Place<'_, '_>) -> Self {
        let node = place.node();
        if is_conditional(node) {
            return self;
        }
        let transparent = matches!(
            node.kind(),
            "ERROR" | "template_declaration" | "linkage_specification" | "friend_declaration"
        );
        let here = Some(place.depth());
        Self {
            inner: here,
            declaring: if transparent { self.declaring } else { here },
        }
    }
}

/// Whether the node is a function body that the grammar attached to no
/// definition, as it does for `char *name(id) int id; { }`.
fn is_loose_body(place: Place<'_, '_>, scopes: Scopes) -> bool {
    place.node().kind() == "compound_statement"
        && scopes.inner.is_some_and(|scope| {
            let scope = place.ancestor(scope).node();
            matches!(scope.kind(), "translation_unit" | "declaration_list")
        })
}

/// Whether the definition stands in the body of a function or lambda, where C and
/// C++ define none. A method of a local class stands in the class, and a member
/// of a CppUTest group in the group.
fn is_in_body(definition: Place<'_, '_>, scopes: Scopes, source: &str) -> bool {
    scopes.declaring.is_some_and(|scope| {
        let scope = definition.ancestor(scope);
        let group = scope
            .parent()
            .map(Place::node)
            .filter(|owner| owner.child_by_field_name("type").is_none())
            .and_then(|owner| owner.child_by_field_name("declarator"))
            .and_then(|declarator| function_macro_name(declarator, source))
            .is_some_and(is_group_macro);
        !group
            && !matches!(
                scope.node().kind(),
                "translation_unit" | "declaration_list" | "field_declaration_list"
            )
    })
}

/// Whether `child` stands in the branch of `conditional` that a literal `#if 0`
/// or `#if 1` disables. No other condition is evaluated.
#[implements("FR-051-AC-70")]
fn is_disabled(place: Place<'_, '_>, source: &str) -> bool {
    let child = place.node();
    let Some(conditional) = place.parent().map(Place::node) else {
        return false;
    };
    if conditional.kind() != "preproc_if" {
        return false;
    }
    let is_alternative = conditional.child_by_field_name("alternative") == Some(child);
    match conditional
        .child_by_field_name("condition")
        .map(|condition| node_text(condition, source))
    {
        Some("0") => !is_alternative,
        Some("1") => is_alternative,
        _ => false,
    }
}

/// Whether the node at `place` stands in a conditional that the source does not
/// decide, the include guard of the file apart.
#[implements("FR-051-AC-115")]
fn is_gated(mut place: Place<'_, '_>, source: &str) -> bool {
    while let Some(parent) = place.parent() {
        let node = parent.node();
        let undecided = match node.kind() {
            "preproc_if" => !matches!(
                node.child_by_field_name("condition")
                    .map(|condition| node_text(condition, source)),
                Some("0" | "1")
            ),
            "preproc_ifdef" => !is_include_guard(node, source),
            _ => false,
        };
        if undecided {
            return true;
        }
        place = parent;
    }
    false
}

/// Whether `conditional` is `#ifndef G` followed by `#define G`.
fn is_include_guard(conditional: Node<'_>, source: &str) -> bool {
    let Some(name) = conditional.child_by_field_name("name") else {
        return false;
    };
    let name = node_text(name, source);
    conditional
        .child(0)
        .is_some_and(|directive| directive.kind() == "#ifndef")
        && conditional.named_child(1).is_some_and(|define| {
            define.kind() == "preproc_def"
                && define
                    .child_by_field_name("name")
                    .is_some_and(|defined| node_text(defined, source) == name)
        })
}

/// Whether `node` names the type of a `new` expression or a trailing return
/// type. C++ defines no type there; the braces hold an initialiser or a body.
fn is_type_mention(place: Place<'_, '_>) -> bool {
    let mut outer = place.parent();
    while let Some(descriptor) = outer.filter(|outer| outer.node().kind() == "type_descriptor") {
        outer = descriptor.parent();
    }
    outer.is_some_and(|outer| {
        matches!(
            outer.node().kind(),
            "new_expression" | "trailing_return_type"
        )
    })
}

/// Whether `definition` is a declaration without a body, `virtual ~Lamp() = 0;`.
fn is_pure_virtual(definition: Node<'_>) -> bool {
    let mut cursor = definition.walk();
    let found = definition
        .named_children(&mut cursor)
        .any(|child| child.kind() == "pure_virtual_clause");
    found
}

fn is_group_macro(name: &str) -> bool {
    matches!(name, "TEST_GROUP" | "TEST_GROUP_BASE")
}

/// Whether `definition`, which stands in a body, is a macro call with a block,
/// `TRACE(TLS) { }`: it lacks a type, or a parameter list after the name.
fn is_block_call(definition: Node<'_>, source: &str) -> bool {
    let Some(declarator) = definition.child_by_field_name("declarator") else {
        return true;
    };
    match definition.child_by_field_name("type") {
        // A macro has a plain name; `X::X() { }` and `operator int() { }` do not.
        None => !matches!(
            Some(declarator)
                .filter(|outer| outer.kind() == "function_declarator")
                .and_then(inner_declarator)
                .unwrap_or(declarator)
                .kind(),
            "qualified_identifier" | "operator_cast" | "destructor_name"
        ),
        Some(declared) => {
            node_text(declared, source) == "else"
                || matches!(declared.kind(), "type_identifier" | "macro_type_specifier")
                    && (declarator.kind() == "parenthesized_declarator"
                        || !has_parameters(declarator))
        }
    }
}

/// Whether `node` is the head of an enum behind a macro that the C++ grammar
/// reads as a variable: `enum class EXPORT Color { Red, Green };`. No variable
/// of an enum is written so: `enum class` declares none, and an enum variable
/// takes one value.
fn is_enum_head(node: Node<'_>) -> bool {
    let declarator = node.child_by_field_name("declarator");
    let (name, values) = match node.kind() {
        "declaration" => (
            declarator.and_then(|init| init.child_by_field_name("declarator")),
            declarator.and_then(|init| init.child_by_field_name("value")),
        ),
        "field_declaration" => (declarator, node.child_by_field_name("default_value")),
        _ => return false,
    };
    let count = |list: Node<'_>| {
        let mut cursor = list.walk();
        let count = list
            .named_children(&mut cursor)
            .filter(|child| child.kind() != "comment")
            .count();
        count
    };
    node.child_by_field_name("type").is_some_and(|declared| {
        declared.kind() == "enum_specifier"
            && name.is_some_and(|name| matches!(name.kind(), "identifier" | "field_identifier"))
            && values.is_some_and(|list| {
                let scoped = declared
                    .child(1)
                    .is_some_and(|word| matches!(word.kind(), "class" | "struct"));
                list.kind() == "initializer_list" && (scoped || count(list) > 1)
            })
    })
}

/// A line without its closing comment and optional spacing, or `None` where the
/// comment or the line runs on into the next line or code follows the comment.
fn code_of_line(line: &str) -> Option<String> {
    let line = line.trim_end();
    let comment_at = ["//", "/*"].iter().filter_map(|mark| line.find(mark)).min();
    let (code, comment) = line.split_at(comment_at.unwrap_or(line.len()));
    let ends_here = !comment.starts_with("/*")
        || comment[2..]
            .split_once("*/")
            .is_some_and(|(_, after)| after.is_empty());
    (ends_here && !line.ends_with('\\')).then(|| compact(code))
}

/// `text` with whitespace kept, as one space, only between two words.
fn compact(text: &str) -> String {
    let is_word = |ch: char| ch == '_' || ch.is_alphanumeric();
    let mut out = String::new();
    for part in text.split_whitespace() {
        if out.ends_with(is_word) && part.starts_with(is_word) {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}

struct Includes {
    unity: bool,
    unity_fixture: bool,
    gtest: bool,
    cpputest: bool,
    /// Each macro that the file defines or undefines, with the line of the
    /// first such directive.
    redefined: BTreeMap<String, usize>,
}

impl Includes {
    fn from_tree(root: Node<'_>, source: &str) -> Self {
        let mut includes = Self {
            unity: false,
            unity_fixture: false,
            gtest: false,
            cpputest: false,
            redefined: BTreeMap::new(),
        };
        descend(root, (), |place, ()| {
            let node = place.node();
            if is_disabled(place, source) {
                return Below::Nothing;
            }
            match node.kind() {
                "preproc_include" => {
                    if let Some(path) = node.child_by_field_name("path") {
                        let path = node_text(path, source).trim_matches(['<', '>', '"']);
                        includes.unity |= path == "unity.h";
                        includes.unity_fixture |= path == "unity_fixture.h";
                        includes.gtest |= path == "gtest/gtest.h";
                        includes.cpputest |= path == "CppUTest/TestHarness.h";
                    }
                }
                "preproc_def" | "preproc_function_def" => {
                    if let Some(name) = node.child_by_field_name("name") {
                        includes
                            .redefined
                            .entry(node_text(name, source).to_owned())
                            .or_insert(node.start_position().row + 1);
                    }
                }
                "preproc_call" => {
                    let text = node_text(node, source).trim_start();
                    let directive = text.strip_prefix('#').unwrap_or(text).trim_start();
                    if let Some(rest) = directive.strip_prefix("undef") {
                        if let Some(name) = rest.split_whitespace().next() {
                            includes
                                .redefined
                                .entry(name.to_owned())
                                .or_insert(node.start_position().row + 1);
                        }
                    }
                }
                _ => {}
            }
            Below::All(())
        });
        includes
    }
}

/// A node's scopes, and the symbols around it.
#[derive(Clone, Default)]
struct Here {
    scopes: Scopes,
    /// The qualified name of the innermost container.
    container: Option<Rc<str>>,
    /// The number of symbols around the node.
    depth: usize,
}

/// What decides how the nodes of one file are read.
struct Reading<'a> {
    source: &'a str,
    family: Family,
    includes: &'a Includes,
    unity: &'a BTreeSet<String>,
    marks: &'a Marks,
    /// The definitions that a Unity fixture macro heads, by their first byte.
    fixtures: &'a BTreeMap<usize, Fixture>,
}

impl Reading<'_> {
    /// Collect the symbols below `root` and what cannot be read as one.
    #[implements("FR-051-AC-75")]
    fn walk(&self, root: Node<'_>, out: &mut Parsed) -> Result<(), String> {
        let mut outcome = Ok(());
        descend(root, Here::default(), |place, here| {
            self.visit(place, here, out).unwrap_or_else(|reason| {
                outcome = Err(reason);
                Below::Stop
            })
        });
        outcome
    }

    fn visit<'t>(
        &self,
        place: Place<'_, 't>,
        here: &Here,
        out: &mut Parsed,
    ) -> Result<Below<'t, Here>, String> {
        let Self {
            source,
            family,
            includes,
            unity,
            ..
        } = *self;
        if is_disabled(place, source) {
            return Ok(Below::Nothing);
        }
        let node = place.node();
        let scopes = here.scopes;
        let container = here.container.as_deref();
        let known = out.symbols.len();
        if node.is_error() || node.is_missing() {
            out.has_fault = true;
        }
        let is_container = matches!(
            node.kind(),
            "class_specifier"
                | "struct_specifier"
                | "union_specifier"
                | "enum_specifier"
                | "namespace_definition"
        ) && node.child_by_field_name("body").is_some()
            && !is_type_mention(place);
        let own_name = is_container
            .then(|| container_name(place, source))
            .flatten()
            .map(|name| container.map_or(name.clone(), |c| format!("{c}.{name}")));
        if let Some(name) = &own_name {
            out.symbols.push(self.symbol(
                place,
                name.clone(),
                SymbolKind::Container,
                container,
                false,
                false,
            ));
        }

        let mut group = None;
        if let Some(fixture) = self
            .fixtures
            .get(&node.start_byte())
            .filter(|_| node.kind() == "function_definition")
        {
            self.visit_fixture(place, fixture, container, out);
        } else if node.kind() == "function_definition" && !is_pure_virtual(node) {
            let in_body = is_in_body(place, scopes, source);
            let untyped = node.child_by_field_name("type").is_none();
            let test_macro = node
                .child_by_field_name("declarator")
                .filter(|_| matches!(family, Family::Cpp))
                .map(without_indirection)
                .and_then(|d| Some((d, function_macro_name(d, source)?)))
                .filter(|(d, name)| {
                    untyped
                        || framework_enabled(name, includes)
                            && framework_arguments(*d, source).is_some()
                });
            if let Some((declarator, macro_name)) = test_macro {
                let enabled = framework_enabled(macro_name, includes);
                let read = framework_definition(place, declarator, source, includes);
                if let Some((kind, name, ignored)) = read.filter(|_| enabled) {
                    group = (kind == SymbolKind::Container).then(|| name.clone());
                    out.symbols.push(self.symbol(
                        place,
                        name,
                        kind,
                        container,
                        ignored,
                        has_error(node),
                    ));
                } else {
                    let cause: Cow<'_, str> = if enabled {
                        "it needs its own arguments, no type or macro before it and a place \
                         at file or namespace level, outside any conditional"
                            .into()
                    } else if let Some(line) = includes.redefined.get(macro_name) {
                        redefined_cause(*line).into()
                    } else {
                        "this file must itself include gtest/gtest.h or CppUTest/TestHarness.h, \
                         whichever defines the macro, and not both"
                            .into()
                    };
                    let text = format!("{macro_name} counts as no test here: {cause}");
                    out.report(node, "uncounted-test", text);
                    if is_group_macro(macro_name) {
                        return Ok(Below::Nothing);
                    }
                }
            } else if let Some(identity) = function_name(place, scopes, source, family, container) {
                let kind = if unity.contains(&identity) {
                    SymbolKind::TestFunction
                } else {
                    SymbolKind::Function
                };
                out.symbols.push(self.symbol(
                    place,
                    container.map_or_else(|| identity.clone(), |c| format!("{c}.{identity}")),
                    kind,
                    container,
                    false,
                    kind == SymbolKind::TestFunction && has_error(node),
                ));
            } else if !(in_body && is_block_call(node, source)) {
                let parameters = node
                    .child_by_field_name("declarator")
                    .is_some_and(has_parameters);
                if in_body && parameters {
                    let text = "this reads as a function definition inside a function body, \
                                where C and C++ have none; it yields no symbol";
                    out.report(node, "definition-in-body", text.to_owned());
                } else if parameters {
                    out.report_unnamed(node);
                } else {
                    // A misread class head: the names of its members lack the class.
                    out.has_fault = true;
                    out.report_unnamed(node);
                    return Ok(Below::Nothing);
                }
            }
        }

        if is_loose_body(place, scopes) || is_enum_head(node) {
            out.report_unnamed(node);
        }

        let nested = if is_container { own_name } else { group };
        let mints = out.symbols.len() > known;
        if mints && here.depth == MAX_SCOPES {
            return Err(too_many_scopes(node));
        }
        Ok(Below::All(Here {
            scopes: scopes.below(place),
            container: nested.map(Rc::from).or_else(|| here.container.clone()),
            depth: here.depth + usize::from(mints),
        }))
    }

    /// The symbol of the definition that the fixture macro `fixture` heads.
    #[implements("FR-051-AC-104")]
    fn visit_fixture(
        &self,
        place: Place<'_, '_>,
        fixture: &Fixture,
        container: Option<&str>,
        out: &mut Parsed,
    ) {
        let node = place.node();
        let macro_name = fixture.macro_name;
        let cause: Cow<'_, str> = if let Some(line) = self.includes.redefined.get(macro_name) {
            redefined_cause(*line).into()
        } else if !self.includes.unity_fixture || !is_scope_level_definition(place) {
            "it needs a place at file level, outside any conditional, after an include \
             of unity_fixture.h"
                .into()
        } else {
            let (kind, name, ignored) = match &fixture.name {
                Some(name) => (
                    SymbolKind::TestFunction,
                    format!("{}.{name}", fixture.group),
                    macro_name == "IGNORE_TEST",
                ),
                None => (
                    SymbolKind::Function,
                    format!("{}.{macro_name}", fixture.group),
                    false,
                ),
            };
            let drops_claims = kind == SymbolKind::TestFunction && has_error(node);
            out.symbols
                .push(self.symbol(place, name, kind, container, ignored, drops_claims));
            return;
        };
        let text = format!("{macro_name} counts as no test here: {cause}");
        out.report(node, "uncounted-test", text);
    }

    /// The symbol of the definition at `place`, with the comments and marks above
    /// it, or without them where `drops_claims`.
    #[implements("FR-051-AC-92", "FR-051-AC-93")]
    fn symbol(
        &self,
        place: Place<'_, '_>,
        qualified_name: String,
        kind: SymbolKind,
        container: Option<&str>,
        ignored: bool,
        drops_claims: bool,
    ) -> RawSymbol {
        let node = place.node();
        let marks = marks_above(place, self.marks);
        let mut comments = comments(place, self.source, marks);
        let mut attributes = marks
            .iter()
            .map(|mark| mark.attribute.clone())
            .collect::<Vec<_>>();
        let line = node.start_position().row + 1;
        let leading_line = [comments.first(), attributes.first()]
            .into_iter()
            .flatten()
            .map(|claim| claim.line)
            .fold(line, usize::min);
        if drops_claims {
            comments.clear();
            attributes.clear();
        }
        RawSymbol {
            attributes,
            position: Some(TraceMarkerSyntax::CMacro),
            qualified_name,
            kind,
            line,
            column: node.start_position().column + 1,
            leading_line,
            end_line: node.end_position().row + 1,
            container: container.map(str::to_owned),
            tag_comments: comments,
            body_calls: Vec::new(),
            run: if ignored {
                Run::Never
            } else if kind != SymbolKind::Container && is_gated(place, self.source) {
                Run::Gated
            } else {
                Run::Always
            },
        }
    }
}

fn function_macro_name<'a>(declarator: Node<'a>, source: &'a str) -> Option<&'static str> {
    if declarator.kind() != "function_declarator" {
        return None;
    }
    let name = declarator.child_by_field_name("declarator")?;
    if name.kind() != "identifier" {
        return None;
    }
    function_macro_token(name, source)
}

fn function_macro_token(name: Node<'_>, source: &str) -> Option<&'static str> {
    match node_text(name, source) {
        "TEST" => Some("TEST"),
        "TEST_F" => Some("TEST_F"),
        "TEST_P" => Some("TEST_P"),
        "TYPED_TEST" => Some("TYPED_TEST"),
        "TYPED_TEST_P" => Some("TYPED_TEST_P"),
        "IGNORE_TEST" => Some("IGNORE_TEST"),
        "TEST_GROUP" => Some("TEST_GROUP"),
        "TEST_GROUP_BASE" => Some("TEST_GROUP_BASE"),
        _ => None,
    }
}

fn framework_enabled(name: &str, includes: &Includes) -> bool {
    match name {
        "TEST_F" | "TEST_P" | "TYPED_TEST" | "TYPED_TEST_P" => {
            includes.gtest && !includes.redefined.contains_key(name)
        }
        "IGNORE_TEST" | "TEST_GROUP" | "TEST_GROUP_BASE" => {
            includes.cpputest && !includes.redefined.contains_key(name)
        }
        "TEST" => includes.gtest ^ includes.cpputest && !includes.redefined.contains_key("TEST"),
        _ => false,
    }
}

/// The arguments of a test or group macro, or `None` where their number or form
/// is not the macro's own.
fn framework_arguments<'a>(declarator: Node<'a>, source: &'a str) -> Option<Vec<&'a str>> {
    let name = function_macro_name(declarator, source)?;
    let parameters = declarator.child_by_field_name("parameters")?;
    if parameters.kind() != "parameter_list" {
        return None;
    }
    let mut cursor = parameters.walk();
    let args = parameters.named_children(&mut cursor).collect::<Vec<_>>();
    let expected = match name {
        "TEST_GROUP" => 1,
        "TEST_GROUP_BASE" => 2,
        _ => 2,
    };
    if args.len() != expected {
        return None;
    }
    args.iter()
        .map(|arg| single_identifier_parameter(*arg, source))
        .collect::<Option<Vec<_>>>()
}

fn framework_definition(
    place: Place<'_, '_>,
    declarator: Node<'_>,
    source: &str,
    includes: &Includes,
) -> Option<(SymbolKind, String, bool)> {
    let definition = place.node();
    if !is_scope_level_definition(place)
        || definition.child_by_field_name("type").is_some()
        || definition.child_by_field_name("body")?.kind() != "compound_statement"
    {
        return None;
    }
    let name = function_macro_name(declarator, source)?;
    let names = framework_arguments(declarator, source)?;
    let (kind, qualified, ignored) = match name {
        "TEST_GROUP" | "TEST_GROUP_BASE" => (SymbolKind::Container, names[0].to_owned(), false),
        "IGNORE_TEST" => (
            SymbolKind::TestFunction,
            format!("{}.{}", names[0], names[1]),
            true,
        ),
        "TEST" if includes.cpputest => (
            SymbolKind::TestFunction,
            format!("{}.{}", names[0], names[1]),
            false,
        ),
        _ => (
            SymbolKind::TestFunction,
            format!("{}.{}", names[0], names[1]),
            names.iter().any(|part| part.starts_with("DISABLED_")),
        ),
    };
    Some((kind, qualified, ignored))
}

fn single_identifier_parameter<'a>(parameter: Node<'a>, source: &'a str) -> Option<&'a str> {
    if parameter.kind() != "parameter_declaration" {
        return None;
    }
    let mut cursor = parameter.walk();
    let children = parameter.named_children(&mut cursor).collect::<Vec<_>>();
    let [child] = children.as_slice() else {
        return None;
    };
    if matches!(child.kind(), "identifier" | "type_identifier")
        && is_identifier(node_text(*child, source))
    {
        Some(node_text(*child, source))
    } else {
        None
    }
}

fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn is_scope_level_definition(definition: Place<'_, '_>) -> bool {
    definition.parent().is_some_and(|parent| {
        parent.node().kind() == "translation_unit"
            || (parent.node().kind() == "declaration_list"
                && parent
                    .parent()
                    .is_some_and(|owner| owner.node().kind() == "namespace_definition"))
    })
}

/// The name of the container at `place`. A type that has none takes the first
/// plain name of the `typedef` that defines it; a pointer or array declarator
/// names another type.
#[implements("FR-051-AC-60")]
fn container_name(place: Place<'_, '_>, source: &str) -> Option<String> {
    let node = place.node();
    if node.child_by_field_name("name").is_some() {
        return declaration_name(node, source);
    }
    let typedef = place.parent()?.node();
    if typedef.kind() != "type_definition" || typedef.child_by_field_name("type") != Some(node) {
        return None;
    }
    let mut cursor = typedef.walk();
    let name = typedef
        .children_by_field_name("declarator", &mut cursor)
        .find(|declarator| matches!(declarator.kind(), "type_identifier" | "primitive_type"))?;
    Some(node_text(name, source).to_owned()).filter(|name| !name.is_empty())
}

/// The name of the function that `definition` defines, `class` being the
/// container it stands in. `None` where the grammar offers a name that is not
/// the function's own: a macro made it, or the text is a macro call or a class
/// head and declares no function. `None` for every definition in a body too.
#[implements("FR-051-AC-67")]
fn function_name(
    place: Place<'_, '_>,
    scopes: Scopes,
    source: &str,
    family: Family,
    class: Option<&str>,
) -> Option<String> {
    if is_in_body(place, scopes, source) {
        return None;
    }
    let definition = place.node();
    let declarator = definition.child_by_field_name("declarator")?;
    let head = match declarator.kind() {
        "function_declarator" => declarator.child_by_field_name("declarator")?,
        _ => declarator,
    };
    let macro_made = match definition.child_by_field_name("type") {
        // `FN(name)(int x) { }`, which C reads as `FN (name)(int x) { }`.
        Some(declared) => {
            declared.kind() == "type_identifier"
                && head.kind() == "parenthesized_declarator"
                && inner_declarator(head).is_some_and(|inner| {
                    // `T (*pick(int x))(int y) { }` returns a pointer, and so on.
                    declarator.kind() != "function_declarator"
                        || !matches!(
                            inner.kind(),
                            "pointer_declarator" | "reference_declarator" | "qualified_identifier"
                        )
                })
        }
        // Only a constructor inside its class has a plain name and no type.
        None => {
            let in_class = scopes.declaring.is_some_and(|scope| {
                place.ancestor(scope).node().kind() == "field_declaration_list"
            });
            let class = class.and_then(|class| class.rsplit('.').next());
            head.kind() == "identifier" && !(in_class && class == Some(node_text(head, source)))
        }
    };
    if macro_made
        || !has_parameters(declarator)
        || matches!(family, Family::C) && is_guarded_call(definition, source)
    {
        return None;
    }
    // `GUARD` before `if (a) { }` reads as a function of that name.
    declaration_name(declarator, source)
        .filter(|name| !matches!(name.as_str(), "if" | "for" | "while" | "switch"))
}

/// Whether the C `definition` is a macro without a semicolon and then a macro
/// call with a block: `GUARD` before `foreach(x, xs) { }`. A C definition usually
/// names its parameters or declares them before its body. C23 no longer requires
/// it, so `row_t get(row_t, col_t) { }` is refused too. One bare name stays a
/// definition, because it can be a typedef of `void`.
fn is_guarded_call(definition: Node<'_>, source: &str) -> bool {
    let is_macro_like = definition
        .child_by_field_name("type")
        .is_some_and(|declared| {
            matches!(declared.kind(), "type_identifier" | "macro_type_specifier")
        });
    let parameters = definition
        .child_by_field_name("declarator")
        .filter(|declarator| declarator.kind() == "function_declarator")
        .and_then(|declarator| declarator.child_by_field_name("parameters"));
    is_macro_like
        && parameters.is_some_and(|list| {
            let mut cursor = list.walk();
            let bare = list
                .named_children(&mut cursor)
                .map(|parameter| single_identifier_parameter(parameter, source))
                .collect::<Option<Vec<_>>>();
            bare.is_some_and(|names| names.len() > 1)
        })
}

/// Whether a parameter list follows the name `declarator` declares. Without one
/// the body belongs to a macro call or a class head.
fn has_parameters(mut declarator: Node<'_>) -> bool {
    loop {
        let next = match declarator.kind() {
            "operator_cast" => return true,
            // `T (*name)(int x)` declares a pointer, and `T (*name(int x))(int y)`
            // a function that returns one.
            "function_declarator" => {
                let mut inner = inner_declarator(declarator);
                while let Some(group) = inner.filter(|inner| {
                    matches!(
                        inner.kind(),
                        "parenthesized_declarator" | "qualified_identifier"
                    )
                }) {
                    inner = match group.kind() {
                        "qualified_identifier" => qualified_name(group),
                        _ => inner_declarator(group),
                    };
                }
                let returned = inner.filter(|inner| {
                    matches!(
                        inner.kind(),
                        "pointer_declarator"
                            | "pointer_type_declarator"
                            | "reference_declarator"
                            | "array_declarator"
                    )
                });
                if returned.is_none() {
                    return true;
                }
                returned
            }
            "qualified_identifier" => qualified_name(declarator),
            _ => inner_declarator(declarator),
        };
        let Some(next) = next else {
            return false;
        };
        declarator = next;
    }
}

/// `declarator` without the pointers and references of the return type.
fn without_indirection(mut declarator: Node<'_>) -> Node<'_> {
    while let Some(inner) = Some(declarator)
        .filter(|outer| matches!(outer.kind(), "pointer_declarator" | "reference_declarator"))
        .and_then(inner_declarator)
    {
        declarator = inner;
    }
    declarator
}

/// The declarator that `node`, itself a declarator, holds.
fn inner_declarator(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "function_declarator"
        | "pointer_declarator"
        | "pointer_type_declarator"
        | "array_declarator" => node.child_by_field_name("declarator"),
        // These declarators hold the inner one as a child without a field name.
        "parenthesized_declarator"
        | "reference_declarator"
        | "attributed_declarator"
        | "dependent_name" => {
            let mut cursor = node.walk();
            let inner = node.named_children(&mut cursor).find(|child| {
                !matches!(
                    child.kind(),
                    "comment" | "attribute_declaration" | "ms_call_modifier"
                )
            });
            inner
        }
        _ => None,
    }
}

/// What a qualified name qualifies.
fn qualified_name(node: Node<'_>) -> Option<Node<'_>> {
    // The field also covers a `template` keyword before the name.
    let mut cursor = node.walk();
    let name = node
        .children_by_field_name("name", &mut cursor)
        .find(Node::is_named);
    name
}

/// The name a declarator, class or namespace declares, read down the grammar's
/// `declarator` and `name` fields only. `None` where they end in no name; no
/// other identifier of the declaration stands in for it.
#[implements("FR-051-AC-66", "FR-051-AC-67")]
fn declaration_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut parts = Vec::new();
    // The nodes that spell the name and are still to read, the next one last.
    let mut open = vec![node];
    while let Some(node) = open.pop() {
        match node.kind() {
            "identifier" | "field_identifier" | "type_identifier" | "namespace_identifier" => {
                let name = Some(node_text(node, source)).filter(|name| !name.is_empty())?;
                parts.push(name.to_owned());
            }
            "destructor_name" | "operator_name" | "operator_cast" => {
                parts.push(compact(&spell_name(node, source)));
            }
            "class_specifier"
            | "struct_specifier"
            | "union_specifier"
            | "enum_specifier"
            | "namespace_definition"
            | "template_function"
            | "template_method"
            | "template_type" => open.push(node.child_by_field_name("name")?),
            "function_declarator" => {
                let mut inner = inner_declarator(node)?;
                while inner.kind() == "parenthesized_declarator" {
                    inner = inner_declarator(inner)?;
                }
                // `int FN(name)(int x)`: no function returns a function, so `FN`
                // is a macro that makes the name.
                if inner.kind() == "function_declarator" {
                    return None;
                }
                open.push(inner);
            }
            "nested_namespace_specifier" => {
                let mut cursor = node.walk();
                let first = open.len();
                open.extend(
                    node.named_children(&mut cursor)
                        .filter(|child| child.kind() != "comment"),
                );
                open[first..].reverse();
            }
            "qualified_identifier" => {
                let mut scopes = Vec::new();
                let mut declared = node;
                while declared.kind() == "qualified_identifier" {
                    scopes.extend(declared.child_by_field_name("scope"));
                    declared = qualified_name(declared)?;
                }
                // `(room::Lamp::*pick(int))`: the scopes belong to the return type.
                if declared.kind() == "pointer_type_declarator" {
                    scopes.clear();
                }
                open.push(declared);
                open.extend(scopes.into_iter().rev());
            }
            _ => open.push(inner_declarator(node)?),
        }
    }
    Some(parts.join("."))
}

/// The tokens that spell a destructor or operator name: no comment, and
/// for a conversion operator the target type without the parameter list.
fn spell_name(node: Node<'_>, source: &str) -> String {
    let mut out = String::new();
    descend(node, (), |place, ()| {
        let node = place.node();
        match node.kind() {
            "comment" => Below::Nothing,
            "abstract_function_declarator" => match node.child_by_field_name("declarator") {
                Some(inner) => Below::Only(inner, ()),
                None => Below::Nothing,
            },
            _ => {
                if node.child_count() == 0 {
                    out.push_str(node_text(node, source));
                    out.push(' ');
                }
                Below::All(())
            }
        }
    });
    out
}

fn node_text<'a>(node: Node<'a>, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

fn has_error(node: Node<'_>) -> bool {
    let mut found = false;
    descend(node, (), |place, ()| {
        let node = place.node();
        found = node.is_error() || node.is_missing();
        match node.has_error() {
            _ if found => Below::Stop,
            true => Below::All(()),
            false => Below::Nothing,
        }
    });
    found
}

/// The declaration that encloses the definition at `place` and starts it.
fn enclosing<'a, 't>(place: Place<'a, 't>) -> Option<Place<'a, 't>> {
    place.parent().filter(|outer| match outer.node().kind() {
        "template_declaration" | "linkage_specification" | "friend_declaration" => true,
        "type_definition" | "declaration" | "field_declaration" => {
            outer.node().child_by_field_name("type") == Some(place.node())
        }
        _ => false,
    })
}

/// The marks that stand directly before the definition at `place`, or before the
/// declaration that encloses it.
#[implements("FR-051-AC-92")]
fn marks_above<'m>(mut place: Place<'_, '_>, marks: &'m Marks) -> &'m [Mark] {
    while let Some(outer) = enclosing(place) {
        place = outer;
    }
    let start = place.node().start_byte();
    // The struct in `struct lamp { } make(void) { }` starts the function and is
    // not what the mark stands above.
    let is_part = place.parent().map(Place::node).is_some_and(|outer| {
        outer.start_byte() == start && !matches!(outer.kind(), "translation_unit" | "ERROR")
    });
    if is_part {
        return &[];
    }
    marks.before(start)
}

/// The comment block directly above a definition, or else directly above the
/// declaration that encloses it. The block reads through `marks`, those of the
/// definition.
#[implements("FR-051-AC-61", "FR-051-AC-93")]
fn comments(mut place: Place<'_, '_>, source: &str, marks: &[Mark]) -> Vec<SourceAttribute> {
    loop {
        let own = comments_above(place, source, marks);
        match enclosing(place) {
            Some(outer) if own.is_empty() => place = outer,
            _ => return own,
        }
    }
}

fn comments_above(place: Place<'_, '_>, source: &str, mut marks: &[Mark]) -> Vec<SourceAttribute> {
    let mut block = Vec::new();
    let row = place.node().start_position().row;
    let mut boundary_row = row;
    let mut siblings = place.before().iter().rev().copied();
    // The nodes before a kept semicolon that are still to read, the next one last.
    let mut inside = Vec::new();
    let mut next = siblings.next();
    while let Some(comment) = next {
        // A semicolon that a mark left in the text is part of that mark: what
        // stands above it can be inside the node that it ends. Only the first
        // mark of a definition can keep one.
        if let Some(semicolon) = marks
            .first()
            .and_then(|mark| mark.semicolon)
            .filter(|semicolon| comment.end_byte() == semicolon + 1)
        {
            nodes_before(comment, semicolon, &mut inside);
            next = inside.pop().or_else(|| siblings.next());
            continue;
        }
        let end_row = comment.end_position().row;
        while let [above @ .., mark] = marks {
            // Lines count from 1 and rows from 0.
            if mark.end_line <= end_row + 1 || boundary_row > mark.end_line {
                break;
            }
            boundary_row = boundary_row.min(mark.attribute.line - 1);
            marks = above;
        }
        if comment.kind() != "comment"
            || end_row >= row
            || boundary_row.saturating_sub(end_row) > 1
            || !is_standalone_comment(comment, source)
        {
            break;
        }
        block.push(SourceAttribute {
            text: node_text(comment, source).to_owned(),
            line: comment.start_position().row + 1,
        });
        boundary_row = end_row;
        next = inside.pop().or_else(|| siblings.next());
    }
    block.reverse();
    block
}

/// Adds to `out` the nodes inside `node` that end at or before `semicolon`, in
/// source order. One cursor walks down to the semicolon, because a node's own
/// `prev_sibling` and `parent` each start again from the root of the tree.
fn nodes_before<'t>(node: Node<'t>, semicolon: usize, out: &mut Vec<Node<'t>>) {
    let mut cursor = node.walk();
    while cursor.goto_first_child() {
        while cursor.node().end_byte() <= semicolon {
            out.push(cursor.node());
            if !cursor.goto_next_sibling() {
                return;
            }
        }
    }
}

fn is_standalone_comment(comment: Node<'_>, source: &str) -> bool {
    let Some(line_start) = source[..comment.start_byte()]
        .rfind('\n')
        .map(|index| index + 1)
    else {
        return source[..comment.start_byte()].trim().is_empty();
    };
    let line_end = source[comment.end_byte()..]
        .find('\n')
        .map_or(source.len(), |offset| comment.end_byte() + offset);
    source[line_start..comment.start_byte()].trim().is_empty()
        && source[comment.end_byte()..line_end].trim().is_empty()
}

/// Why a test macro counts for nothing in a file whose directive on `line`
/// defines or undefines it.
fn redefined_cause(line: usize) -> String {
    format!("this file defines or undefines the macro itself on line {line}")
}

/// The macros that run a Unity test: a file that defines or undefines one of
/// them runs what it pleases (FR-051-AC-83).
const UNITY_MACROS: [&str; 3] = ["RUN_TEST", "UNITY_BEGIN", "UNITY_END"];

/// The functions that a Unity registration makes a test. A registration whose
/// function `source` does not define exactly once is reported instead, and so
/// is every registration of a file that defines or undefines a Unity macro.
#[implements("FR-051-AC-62", "FR-051-AC-72", "FR-051-AC-83")]
fn registered_tests(
    root: Node<'_>,
    source: &str,
    includes: &Includes,
    out: &mut Parsed,
) -> BTreeSet<String> {
    let (definitions, main) = c_definitions(root, source);
    let registrations = main.map(|main| unity_registrations(main, source));
    let replaced = UNITY_MACROS
        .iter()
        .find_map(|name| Some((*name, *includes.redefined.get(*name)?)));
    let mut tests = BTreeSet::new();
    for (registration, name) in registrations.unwrap_or_default() {
        let cause = match (replaced, definitions.get(name)) {
            (Some((replaced, line)), _) => {
                &format!("defines or undefines {replaced} on line {line}")
            }
            (None, Some(1)) => {
                tests.insert(name.to_owned());
                continue;
            }
            (None, Some(_)) => "defines this function more than once",
            (None, None) => "does not define this function",
        };
        let text = format!("RUN_TEST({name}) makes nothing a test here: this file {cause}");
        out.report(registration, "unbound-registration", text);
    }
    tests
}

/// Every `RUN_TEST` call of the manual runner in `main`, with the name it gives.
fn unity_registrations<'a>(main: Node<'a>, source: &'a str) -> Vec<(Node<'a>, &'a str)> {
    let Some(body) = main.child_by_field_name("body") else {
        return Vec::new();
    };

    let calls = direct_calls(body);
    let begins = calls
        .iter()
        .copied()
        .filter(|(call, is_return)| {
            !*is_return
                && call_name(*call, source) == Some("UNITY_BEGIN")
                && call_arguments(*call).is_some_and(|args| args.named_child_count() == 0)
        })
        .collect::<Vec<_>>();
    let ends = calls
        .iter()
        .copied()
        .filter(|(call, _)| {
            call_name(*call, source) == Some("UNITY_END")
                && call_arguments(*call).is_some_and(|args| args.named_child_count() == 0)
        })
        .collect::<Vec<_>>();
    if begins.len() != 1 || ends.len() != 1 || begins[0].0.start_byte() >= ends[0].0.start_byte() {
        return Vec::new();
    }
    calls
        .into_iter()
        .filter(|(call, is_return)| {
            !*is_return
                && call.start_byte() > begins[0].0.start_byte()
                && call.end_byte() < ends[0].0.start_byte()
                && call_name(*call, source) == Some("RUN_TEST")
        })
        .filter_map(|(call, _)| {
            let args = call_arguments(call)?;
            let mut cursor = args.walk();
            let children = args.named_children(&mut cursor).collect::<Vec<_>>();
            let ([test_name] | [test_name, _]) = children.as_slice() else {
                return None;
            };
            if test_name.kind() != "identifier"
                || (children.len() == 2
                    && (children[1].kind() != "number_literal"
                        || !is_integer_literal(node_text(children[1], source))))
            {
                return None;
            }
            Some((call, node_text(*test_name, source)))
        })
        .collect()
}

fn direct_calls(body: Node<'_>) -> Vec<(Node<'_>, bool)> {
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter_map(|statement| match statement.kind() {
            "expression_statement" => statement.named_child(0).map(|node| (node, false)),
            "return_statement" => statement.named_child(0).map(|node| (node, true)),
            _ => None,
        })
        .filter(|(expression, _)| expression.kind() == "call_expression")
        .collect()
}

fn is_integer_literal(text: &str) -> bool {
    let text = text.replace('\'', "");
    let (digits, suffix, radix) =
        if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            let split = hex.bytes().take_while(u8::is_ascii_hexdigit).count();
            let (digits, suffix) = hex.split_at(split);
            (digits, suffix, 16)
        } else if let Some(binary) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
            let split = binary
                .bytes()
                .take_while(|byte| matches!(byte, b'0' | b'1'))
                .count();
            let (digits, suffix) = binary.split_at(split);
            (digits, suffix, 2)
        } else {
            let split = text.bytes().take_while(u8::is_ascii_digit).count();
            let (digits, suffix) = text.split_at(split);
            (digits, suffix, 10)
        };
    if digits.is_empty()
        || !matches!(
            suffix.to_ascii_lowercase().as_str(),
            "" | "u" | "l" | "ll" | "ul" | "lu" | "ull" | "llu"
        )
    {
        return false;
    }
    match radix {
        16 => digits.bytes().all(|byte| byte.is_ascii_hexdigit()),
        2 => digits.bytes().all(|byte| matches!(byte, b'0' | b'1')),
        _ => {
            digits.bytes().all(|byte| byte.is_ascii_digit())
                && (digits == "0"
                    || !digits.starts_with('0')
                    || digits.bytes().all(|byte| matches!(byte, b'0'..=b'7')))
        }
    }
}

fn call_name<'a>(call: Node<'a>, source: &'a str) -> Option<&'a str> {
    let function = call.child_by_field_name("function")?;
    (function.kind() == "identifier").then(|| node_text(function, source))
}

fn call_arguments(call: Node<'_>) -> Option<Node<'_>> {
    call.child_by_field_name("arguments")
}

/// How often the file defines each function, and the definition of a `main` at
/// file level.
fn c_definitions<'t>(root: Node<'t>, source: &str) -> (BTreeMap<String, usize>, Option<Node<'t>>) {
    let mut definitions = BTreeMap::new();
    let mut main = None;
    descend(root, Scopes::default(), |place, scopes| {
        if is_disabled(place, source) {
            return Below::Nothing;
        }
        let node = place.node();
        if node.kind() == "function_definition" {
            if let Some(name) = function_name(place, *scopes, source, Family::C, None) {
                let at_file_level = place
                    .parent()
                    .is_some_and(|parent| parent.node().kind() == "translation_unit");
                if main.is_none() && at_file_level && name == "main" {
                    main = Some(node);
                }
                *definitions.entry(name).or_default() += 1;
            }
        }
        Below::All(scopes.below(place))
    });
    (definitions, main)
}
