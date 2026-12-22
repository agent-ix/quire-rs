//! Shared structural extraction for C-family grammars (FR-051).

use std::collections::BTreeSet;
use std::ops::Range;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language, ParsedFile};

use super::{RawSymbol, SourceAttribute, SymbolKind};

#[derive(Clone, Copy)]
enum Family {
    C,
    Cpp,
}

/// What one C or C++ file yields.
pub(crate) struct Parsed {
    pub symbols: Vec<RawSymbol>,
    /// The line of every function body without a readable name: its declarator
    /// names nothing, or the grammar attached the body to no definition.
    pub unnamed: Vec<usize>,
}

#[implements(
    "FR-051-AC-1",
    "FR-051-AC-9",
    "FR-051-AC-60",
    "FR-051-AC-61",
    "FR-051-AC-62",
    "FR-051-AC-64",
    "FR-051-AC-67",
    "FR-051-AC-68"
)]
pub(crate) fn parse(source: &str, language: Language, cpp: bool) -> Result<Parsed, String> {
    let family = if cpp { Family::Cpp } else { Family::C };
    let direct = parse_text(source, language)?;
    let guards = direct
        .diagnostic()
        .and_then(|_| blank_linkage_guards(source));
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
    let mut unity = if matches!(family, Family::C) && includes.unity {
        unity_registrations(root, source)
    } else {
        BTreeSet::new()
    };
    if matches!(family, Family::C) {
        let mut definitions = BTreeSet::new();
        let mut duplicate = BTreeSet::new();
        collect_c_definitions(root, source, &mut definitions, &mut duplicate);
        if let Some(name) = unity
            .iter()
            .find(|name| !definitions.contains(*name) || duplicate.contains(*name))
        {
            return Err(format!(
                "Unity registration '{name}' does not resolve to exactly one same-file definition"
            ));
        }
        unity.retain(|name| definitions.contains(name) && !duplicate.contains(name));
    }
    let mut out = Parsed {
        symbols: Vec::new(),
        unnamed: Vec::new(),
    };
    walk(root, source, family, &includes, &unity, None, &mut out);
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
fn blank_linkage_guards(source: &str) -> Option<(String, Vec<Range<usize>>)> {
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
    let mut text = source.as_bytes().to_vec();
    for byte in halves.iter().flat_map(|half| half.clone()) {
        if !matches!(text[byte], b'\n' | b'\r') {
            text[byte] = b' ';
        }
    }
    Some((String::from_utf8(text).ok()?, halves))
}

/// Whether both halves of every guard stand in one brace scope. Where they do
/// not, the closing brace may belong to something else than `extern "C"`.
fn share_brace_scopes(root: Node<'_>, halves: &[Range<usize>]) -> bool {
    let scope = |half: &Range<usize>| {
        let node = root.descendant_for_byte_range(half.start, half.end)?;
        outside_conditionals(node).map(|node| node.id())
    };
    halves
        .chunks(2)
        .all(|pair| scope(&pair[0]) == scope(&pair[pair.len() - 1]))
}

/// `node`, or its innermost ancestor that is not a preprocessor conditional.
fn outside_conditionals(mut node: Node<'_>) -> Option<Node<'_>> {
    while node.kind().starts_with("preproc_") {
        node = node.parent()?;
    }
    Some(node)
}

/// Whether `node` is a function body that the grammar attached to no
/// definition, as it does for `char *name(id) int id; { }`.
fn is_loose_body(node: Node<'_>) -> bool {
    node.kind() == "compound_statement"
        && node
            .parent()
            .and_then(outside_conditionals)
            .is_some_and(|scope| matches!(scope.kind(), "translation_unit" | "declaration_list"))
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
    gtest: bool,
    cpputest: bool,
    redefined: BTreeSet<String>,
}

impl Includes {
    fn from_tree(root: Node<'_>, source: &str) -> Self {
        let mut includes = Self {
            unity: false,
            gtest: false,
            cpputest: false,
            redefined: BTreeSet::new(),
        };
        fn visit(node: Node<'_>, source: &str, includes: &mut Includes) {
            match node.kind() {
                "preproc_include" => {
                    if let Some(path) = node.child_by_field_name("path") {
                        let path = node_text(path, source).trim_matches(['<', '>', '"']);
                        includes.unity |= path == "unity.h";
                        includes.gtest |= path == "gtest/gtest.h";
                        includes.cpputest |= path == "CppUTest/TestHarness.h";
                    }
                }
                "preproc_def" | "preproc_function_def" => {
                    if let Some(name) = node.child_by_field_name("name") {
                        includes
                            .redefined
                            .insert(node_text(name, source).to_owned());
                    }
                }
                "preproc_call" => {
                    let text = node_text(node, source).trim_start();
                    if let Some(rest) = text
                        .strip_prefix("#undef")
                        .or_else(|| text.strip_prefix("undef"))
                    {
                        if let Some(name) = rest.split_whitespace().next() {
                            includes.redefined.insert(name.to_owned());
                        }
                    }
                }
                _ => {}
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                visit(child, source, includes);
            }
        }
        visit(root, source, &mut includes);
        includes
    }
}

fn walk(
    node: Node<'_>,
    source: &str,
    family: Family,
    includes: &Includes,
    unity: &BTreeSet<String>,
    container: Option<&str>,
    out: &mut Parsed,
) {
    let is_container = matches!(
        node.kind(),
        "class_specifier" | "struct_specifier" | "namespace_definition"
    );
    if is_container {
        if let Some(name) = declaration_name(node, source) {
            out.symbols.push(make_symbol(
                node,
                source,
                container.map_or_else(|| name.clone(), |c| format!("{c}.{name}")),
                SymbolKind::Container,
                container,
                false,
                false,
            ));
        }
    }

    if node.kind() == "function_definition" {
        let declarator = node.child_by_field_name("declarator");
        let macro_name = declarator.and_then(|d| function_macro_name(d, source));
        let framework_macro = matches!(family, Family::Cpp)
            && macro_name.is_some_and(|name| framework_enabled(name, includes));
        if framework_macro && node.child_by_field_name("type").is_none() {
            if let Some((kind, name, ignored)) =
                declarator.and_then(|d| framework_definition(node, d, source, includes))
            {
                out.symbols.push(make_symbol(
                    node,
                    source,
                    name,
                    kind,
                    container,
                    ignored,
                    has_error(node),
                ));
            }
        } else if declarator
            .and_then(|d| d.child_by_field_name("declarator"))
            .is_some_and(|name| function_macro_token(name, source).is_some())
            && matches!(family, Family::Cpp)
            && node.child_by_field_name("type").is_none()
        {
            // An untyped framework-looking declaration with the wrong shape is not
            // a production function or framework test.
        } else if let Some(identity) = declarator.and_then(|d| declaration_name(d, source)) {
            let kind = if unity.contains(&identity) {
                SymbolKind::TestFunction
            } else {
                SymbolKind::Function
            };
            out.symbols.push(make_symbol(
                node,
                source,
                container.map_or_else(|| identity.clone(), |c| format!("{c}.{identity}")),
                kind,
                container,
                false,
                matches!(family, Family::C) && has_error(node),
            ));
        } else {
            out.unnamed.push(node.start_position().row + 1);
        }
    }

    if is_loose_body(node) {
        out.unnamed.push(node.start_position().row + 1);
    }

    let nested = if is_container {
        declaration_name(node, source)
            .map(|name| container.map_or(name.clone(), |c| format!("{c}.{name}")))
            .or_else(|| container.map(str::to_owned))
    } else {
        container.map(str::to_owned)
    };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(
            child,
            source,
            family,
            includes,
            unity,
            nested.as_deref(),
            out,
        );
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
            includes.gtest && !includes.redefined.contains(name)
        }
        "IGNORE_TEST" | "TEST_GROUP" | "TEST_GROUP_BASE" => {
            includes.cpputest && !includes.redefined.contains(name)
        }
        "TEST" => includes.gtest ^ includes.cpputest && !includes.redefined.contains("TEST"),
        _ => false,
    }
}

fn framework_definition(
    definition: Node<'_>,
    declarator: Node<'_>,
    source: &str,
    includes: &Includes,
) -> Option<(SymbolKind, String, bool)> {
    if !is_scope_level_definition(definition)
        || definition.child_by_field_name("type").is_some()
        || definition.child_by_field_name("body")?.kind() != "compound_statement"
    {
        return None;
    }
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
    let names = args
        .iter()
        .map(|arg| single_identifier_parameter(*arg, source))
        .collect::<Option<Vec<_>>>()?;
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

fn is_scope_level_definition(definition: Node<'_>) -> bool {
    definition.parent().is_some_and(|parent| {
        parent.kind() == "translation_unit"
            || (parent.kind() == "declaration_list"
                && parent
                    .parent()
                    .is_some_and(|owner| owner.kind() == "namespace_definition"))
    })
}

fn make_symbol(
    node: Node<'_>,
    source: &str,
    qualified_name: String,
    kind: SymbolKind,
    container: Option<&str>,
    ignored: bool,
    suppress_verifies: bool,
) -> RawSymbol {
    RawSymbol {
        attributes: Vec::new(),
        position: None,
        qualified_name,
        kind,
        line: node.start_position().row + 1,
        column: node.start_position().column + 1,
        leading_line: leading_comments(node, source),
        end_line: node.end_position().row + 1,
        container: container.map(str::to_owned),
        tag_comments: if suppress_verifies {
            Vec::new()
        } else {
            comments(node, source)
        },
        ignored,
    }
}

/// The name a declarator, class or namespace declares, read down the grammar's
/// `declarator` and `name` fields only. `None` where they end in no name; no
/// other identifier of the declaration stands in for it.
#[implements("FR-051-AC-66", "FR-051-AC-67")]
fn declaration_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" | "field_identifier" | "type_identifier" | "namespace_identifier" => {
            Some(node_text(node, source).to_owned()).filter(|name| !name.is_empty())
        }
        "destructor_name" | "operator_name" | "operator_cast" => {
            let mut spelling = String::new();
            spell_name(node, source, &mut spelling);
            Some(compact(&spelling))
        }
        "class_specifier"
        | "struct_specifier"
        | "namespace_definition"
        | "template_function"
        | "template_method"
        | "template_type" => declaration_name(node.child_by_field_name("name")?, source),
        "function_declarator"
        | "pointer_declarator"
        | "pointer_type_declarator"
        | "array_declarator" => declaration_name(node.child_by_field_name("declarator")?, source),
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
            })?;
            declaration_name(inner, source)
        }
        "nested_namespace_specifier" => {
            let mut cursor = node.walk();
            let parts = node
                .named_children(&mut cursor)
                .filter(|child| child.kind() != "comment")
                .map(|child| declaration_name(child, source))
                .collect::<Option<Vec<_>>>()?;
            Some(parts.join("."))
        }
        "qualified_identifier" => {
            let mut scopes = Vec::new();
            let mut declared = node;
            while declared.kind() == "qualified_identifier" {
                scopes.extend(declared.child_by_field_name("scope"));
                // The field also covers a `template` keyword before the name.
                let mut cursor = declared.walk();
                let name = declared
                    .children_by_field_name("name", &mut cursor)
                    .find(Node::is_named)?;
                declared = name;
            }
            // `(room::Lamp::*pick(int))`: the scopes belong to the return type.
            if declared.kind() == "pointer_type_declarator" {
                scopes.clear();
            }
            scopes.push(declared);
            let parts = scopes
                .into_iter()
                .map(|part| declaration_name(part, source))
                .collect::<Option<Vec<_>>>()?;
            Some(parts.join("."))
        }
        _ => None,
    }
}

/// Append the tokens that spell a destructor or operator name: no comment, and
/// for a conversion operator the target type without the parameter list.
fn spell_name(node: Node<'_>, source: &str, out: &mut String) {
    if node.kind() == "comment" {
        return;
    }
    if node.kind() == "abstract_function_declarator" {
        if let Some(inner) = node.child_by_field_name("declarator") {
            spell_name(inner, source, out);
        }
        return;
    }
    if node.child_count() == 0 {
        out.push_str(node_text(node, source));
        out.push(' ');
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        spell_name(child, source, out);
    }
}

fn node_text<'a>(node: Node<'a>, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

fn has_error(node: Node<'_>) -> bool {
    if node.is_error() || node.is_missing() {
        return true;
    }
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(has_error);
    found
}

fn comments(node: Node<'_>, source: &str) -> Vec<SourceAttribute> {
    let Some(parent) = node.parent() else {
        return Vec::new();
    };
    let mut preceding = Vec::new();
    let mut cursor = parent.walk();
    for sibling in parent.children(&mut cursor) {
        if sibling.id() == node.id() {
            break;
        }
        if sibling.kind() == "comment" {
            if is_standalone_comment(sibling, source)
                && sibling.end_position().row < node.start_position().row
            {
                preceding.push(sibling);
            } else {
                preceding.clear();
            }
        } else {
            preceding.clear();
        }
    }
    if preceding.last().is_some_and(|comment| {
        node.start_position()
            .row
            .saturating_sub(comment.end_position().row)
            > 1
    }) {
        return Vec::new();
    }
    let mut block = Vec::new();
    let mut last_end = None;
    for comment in preceding.into_iter().rev() {
        if last_end.is_some_and(|line: usize| line.saturating_sub(comment.end_position().row) > 1) {
            break;
        }
        block.push(SourceAttribute {
            text: node_text(comment, source).to_owned(),
            line: comment.start_position().row + 1,
        });
        last_end = Some(comment.end_position().row);
    }
    block.reverse();
    block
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

fn leading_comments(node: Node<'_>, source: &str) -> usize {
    comments(node, source)
        .first()
        .map_or(node.start_position().row + 1, |c| c.line)
}

fn unity_registrations(root: Node<'_>, source: &str) -> BTreeSet<String> {
    let Some(main) = find_main_definition(root, source) else {
        return BTreeSet::new();
    };
    let Some(body) = main.child_by_field_name("body") else {
        return BTreeSet::new();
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
        return BTreeSet::new();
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
            Some(node_text(*test_name, source).to_owned())
        })
        .collect()
}

fn find_main_definition<'a>(root: Node<'a>, source: &'a str) -> Option<Node<'a>> {
    if root.kind() == "function_definition"
        && root
            .parent()
            .is_some_and(|parent| parent.kind() == "translation_unit")
        && root
            .child_by_field_name("declarator")
            .and_then(|declarator| declaration_name(declarator, source))
            .is_some_and(|name| name == "main")
    {
        return Some(root);
    }
    let mut cursor = root.walk();
    let found = root
        .children(&mut cursor)
        .find_map(|child| find_main_definition(child, source));
    found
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

fn collect_c_definitions(
    node: Node<'_>,
    source: &str,
    definitions: &mut BTreeSet<String>,
    duplicate: &mut BTreeSet<String>,
) {
    if node.kind() == "function_definition" {
        if let Some(name) = node
            .child_by_field_name("declarator")
            .and_then(|declarator| declaration_name(declarator, source))
        {
            if !definitions.insert(name.clone()) {
                duplicate.insert(name);
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_c_definitions(child, source, definitions, duplicate);
    }
}
