//! Go source adapter (FR-051 AC-105 to AC-111).
//!
//! Parses a `.go` file with the `tree-sitter-go` grammar through the
//! dependency-boundary crate `quire-code-extraction` (the `go-symbols` feature),
//! and reads every symbol, span, comment and call from the tree's nodes. It never
//! builds or runs the code, resolves no import and decides no build constraint.
//!
//! **A file is read whole or not at all.** Any `ERROR` or `MISSING` node makes the
//! file unread: a missing `}` hides the functions after it in the body before them.
//!
//! **Two marker channels.** A test is marked by a call in its body, production code
//! by a `//` line of the comment block directly above it.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::OnceLock;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};
use regex::Regex;

use super::descent::{descend, Below, Place};
use super::{RawSymbol, Run, SourceAttribute, SymbolKind, UnreadCall};

/// The longest text that names what is wrong with a call, in bytes. An argument can
/// be a function literal that holds further calls, so whole texts would repeat.
const LONGEST_CAUSE: usize = 80;

/// What one Go file holds.
#[derive(Default)]
pub(crate) struct Parsed {
    pub symbols: Vec<RawSymbol>,
    /// The readable calls outside every function that is a symbol.
    pub outside_calls: Vec<SourceAttribute>,
    /// The calls that no `go_call` form can read.
    pub unread_calls: Vec<UnreadCall>,
}

/// The comment block directly above a declaration.
struct Block {
    /// The 1-based line where the block starts, or that of the declaration.
    first_line: usize,
    /// Each `//` comment that is alone on its line, in source order.
    lines: Vec<SourceAttribute>,
}

/// Whether a build constraint stands before the package clause.
fn has_build_constraint(source: &str) -> bool {
    source
        .lines()
        .take_while(|line| !line.starts_with("package "))
        .any(|line| line.starts_with("//go:build") || line.starts_with("// +build"))
}

/// Read one file, or say why it cannot be read whole.
#[implements("FR-051-AC-105", "FR-051-AC-111")]
pub(crate) fn parse(path: &str, source: &str) -> Result<Parsed, String> {
    let file = parse_file(Language::Go, path, source).map_err(|e| format!("parse: {e}"))?;
    if let Some(diagnostic) = file.syntax_error() {
        return Err(format!(
            "line {}: syntax error (column {})",
            diagnostic.line(),
            diagnostic.column()
        ));
    }
    let is_test_file = path.ends_with("_test.go");
    let mut parsed = Parsed::default();
    // The state is the index of the function around a node.
    descend(file.root_node(), None, |place, function: &Option<usize>| {
        let node = place.node();
        match node.kind() {
            "function_declaration" | "method_declaration" if place.depth() == 1 => {
                let symbol = function_symbol(place, source, is_test_file);
                let at = symbol.is_some().then_some(parsed.symbols.len());
                parsed.symbols.extend(symbol);
                return Below::Named(at);
            }
            // Below the declaration, which stands in the file.
            "type_spec" | "type_alias" if place.depth() == 2 => {
                parsed.symbols.extend(type_symbol(place, source));
            }
            "expression_statement" | "go_statement" | "defer_statement" => {
                match call(node, source) {
                    Some(Ok(call)) => match function {
                        Some(at) => parsed.symbols[*at].body_calls.push(call),
                        None => parsed.outside_calls.push(call),
                    },
                    Some(Err(mut call)) => {
                        if let Some(symbol) = function.map(|at| &parsed.symbols[at]) {
                            call.function = Some(symbol.qualified_name.clone());
                            call.is_in_test = symbol.kind.binds_trace_ids();
                        }
                        parsed.unread_calls.push(call);
                    }
                    None => {}
                }
            }
            _ => {}
        }
        Below::Named(*function)
    });
    keep_declared_containers(&mut parsed.symbols);
    // FR-051-AC-27: a constraint leaves the file out of some builds.
    if has_build_constraint(source) {
        for symbol in parsed
            .symbols
            .iter_mut()
            .filter(|s| s.kind.binds_trace_ids())
        {
            symbol.run = Run::Gated;
        }
    }
    Ok(parsed)
}

/// Drop the container of each method whose type another file declares.
fn keep_declared_containers(symbols: &mut [RawSymbol]) {
    let types: BTreeSet<String> = symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::Container)
        .map(|symbol| symbol.qualified_name.clone())
        .collect();
    for symbol in symbols {
        symbol.container = symbol.container.take().filter(|name| types.contains(name));
    }
}

/// The symbol of a function or a method, none for one named `_`.
#[implements("FR-051-AC-105")]
fn function_symbol(place: Place<'_, '_>, source: &str, is_test_file: bool) -> Option<RawSymbol> {
    let node = place.node();
    let name = named(node, source)?;
    let receiver = node
        .child_by_field_name("receiver")
        .and_then(|receiver| receiver_type(receiver, source));
    let qualified_name = match receiver {
        Some(receiver) => format!("{receiver}.{name}"),
        None => name.to_owned(),
    };
    let is_function = node.kind() == "function_declaration";
    let test = (is_test_file && is_function)
        .then(|| test_kind(node, name, source))
        .flatten();
    let block = comment_block(place, source);
    Some(symbol(
        node,
        qualified_name,
        test.unwrap_or(SymbolKind::Function),
        block,
        node,
        receiver.map(str::to_owned),
    ))
}

/// The symbol of one type of a package-level `type` declaration.
#[implements("FR-051-AC-105", "FR-051-AC-109")]
fn type_symbol(place: Place<'_, '_>, source: &str) -> Option<RawSymbol> {
    let declaration = place.parent()?;
    let node = place.node();
    let name = named(node, source)?.to_owned();
    let is_group = declaration_has_group(declaration.node());
    if !is_group {
        let whole = declaration.node();
        let block = comment_block(declaration, source);
        let kind = SymbolKind::Container;
        return Some(symbol(whole, name, kind, block, whole, None));
    }
    let mut block = comment_block(place, source);
    let is_type = |node: &Node<'_>| matches!(node.kind(), "type_spec" | "type_alias");
    let has_other = place.before().iter().rev().any(is_type) || place.after().iter().any(is_type);
    let mut whole = node;
    if !has_other {
        let mut outer = comment_block(declaration, source);
        outer.lines.append(&mut block.lines);
        block = outer;
        whole = declaration.node();
    }
    Some(symbol(
        node,
        name,
        SymbolKind::Container,
        block,
        whole,
        None,
    ))
}

/// Whether a `type` declaration is written `type ( ... )`.
fn declaration_has_group(declaration: Node<'_>) -> bool {
    let mut cursor = declaration.walk();
    let mut children = declaration.children(&mut cursor);
    children
        .find(|child| !matches!(child.kind(), "type" | "comment"))
        .is_some_and(|child| child.kind() == "(")
}

/// The symbol declared at `node`, which ends where `whole` does.
fn symbol(
    node: Node<'_>,
    qualified_name: String,
    kind: SymbolKind,
    block: Block,
    whole: Node<'_>,
    container: Option<String>,
) -> RawSymbol {
    RawSymbol {
        attributes: Vec::new(),
        position: None,
        qualified_name,
        kind,
        line: node.start_position().row + 1,
        column: node.start_position().column + 1,
        leading_line: block.first_line,
        end_line: whole.end_position().row + 1,
        container,
        tag_comments: block.lines,
        body_calls: Vec::new(),
        run: Run::Always,
    }
}

/// The name of a declaration, none for `_`, which nothing can refer to.
fn named<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let name = text_of(node.child_by_field_name("name")?, source);
    (name != "_").then_some(name)
}

/// The type that a receiver names, without its pointer and its type parameters.
#[implements("FR-051-AC-105")]
fn receiver_type<'s>(receiver: Node<'_>, source: &'s str) -> Option<&'s str> {
    let mut at = only_code_child(receiver)?.child_by_field_name("type")?;
    loop {
        at = match at.kind() {
            "type_identifier" => return Some(text_of(at, source)),
            "generic_type" => at.child_by_field_name("type")?,
            "pointer_type" | "parenthesized_type" => only_code_child(at)?,
            _ => return None,
        };
    }
}

/// What the `go` command runs the function `node` of a test file as: the rule of
/// `isTest` and `isTestFunc` in `cmd/go/internal/load`.
#[implements("FR-051-AC-106")]
fn test_kind(node: Node<'_>, name: &str, source: &str) -> Option<SymbolKind> {
    static NAME: OnceLock<Regex> = OnceLock::new();
    let pattern = NAME.get_or_init(|| {
        Regex::new(r"^(Test|Benchmark|Fuzz)(?:\P{Ll}|$)").expect("test name pattern compiles")
    });
    let (letter, kind) = match pattern.captures(name)?.get(1)?.as_str() {
        "Test" => ("T", SymbolKind::TestFunction),
        "Benchmark" => ("B", SymbolKind::Benchmark),
        _ => ("F", SymbolKind::FuzzTarget),
    };
    let has_result = node
        .child_by_field_name("result")
        .is_some_and(|result| result.kind() != "parameter_list" || has_code_child(result));
    if has_result || node.child_by_field_name("type_parameters").is_some() {
        return None;
    }
    let parameter = only_code_child(node.child_by_field_name("parameters")?)?;
    let mut cursor = parameter.walk();
    let names = parameter.children_by_field_name("name", &mut cursor);
    if parameter.kind() != "parameter_declaration" || names.count() > 1 {
        return None;
    }
    let pointer = parameter.child_by_field_name("type")?;
    let target = only_code_child(pointer).filter(|_| pointer.kind() == "pointer_type")?;
    let target = match target.kind() {
        "type_identifier" => target,
        "qualified_type" => target.child_by_field_name("name")?,
        _ => return None,
    };
    (text_of(target, source) == letter).then_some(kind)
}

fn code_children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    let children = node.named_children(&mut cursor);
    children.filter(|child| child.kind() != "comment").collect()
}

fn has_code_child(node: Node<'_>) -> bool {
    !code_children(node).is_empty()
}

/// The one named child of `node` that is no comment.
fn only_code_child(node: Node<'_>) -> Option<Node<'_>> {
    match code_children(node)[..] {
        [child] => Some(child),
        _ => None,
    }
}

/// The comment block directly above the declaration at `place`: no blank line and no
/// code parts it from the declaration, and it holds no comment that trails code.
#[implements("FR-051-AC-109")]
fn comment_block(place: Place<'_, '_>, source: &str) -> Block {
    let before = place.before();
    // The grammar gives the end of a declaration as a node of its own.
    let is_passed = |node: &&Node<'_>| matches!(node.kind(), "comment" | "\n");
    let code_row = before
        .iter()
        .rev()
        .find(|node| !is_passed(node))
        .map(|code| code.end_position().row);
    let mut first_row = place.node().start_position().row;
    let mut lines = Vec::new();
    let above = before.iter().rev().take_while(is_passed);
    for comment in above.filter(|node| node.kind() == "comment") {
        let start = comment.start_position();
        let is_parted = first_row.saturating_sub(comment.end_position().row) > 1;
        if is_parted || code_row == Some(start.row) {
            break;
        }
        first_row = start.row;
        let text = text_of(*comment, source).trim_end();
        if text.starts_with("//") && is_first_on_line(*comment, source) {
            lines.push(SourceAttribute {
                text: text.to_owned(),
                line: start.row + 1,
            });
        }
    }
    lines.reverse();
    Block {
        first_line: first_row + 1,
        lines,
    }
}

fn is_first_on_line(node: Node<'_>, source: &str) -> bool {
    let line_start = node
        .start_byte()
        .saturating_sub(node.start_position().column);
    source
        .get(line_start..node.start_byte())
        .is_some_and(|indent| indent.trim().is_empty())
}

/// The call that the statement `node` is, in the one line that a `go_call` form
/// matches, or why no form can read it. None when it is no call through a name.
#[implements("FR-051-AC-107", "FR-051-AC-108")]
fn call(node: Node<'_>, source: &str) -> Option<Result<SourceAttribute, UnreadCall>> {
    let call = only_code_child(node).filter(|call| call.kind() == "call_expression")?;
    let callee = callee(call, source)?;
    let line = node.start_position().row + 1;
    let refused = |cause: &str| {
        Some(Err(UnreadCall {
            callee: callee.clone(),
            cause: shortened(cause),
            line,
            function: None,
            is_in_test: false,
        }))
    };
    if node.kind() != "expression_statement" {
        return refused(text_of(node, source));
    }
    let mut arguments: Vec<Cow<'_, str>> = Vec::new();
    for argument in code_children(call.child_by_field_name("arguments")?) {
        let text = text_of(argument, source);
        if arguments.is_empty() {
            if argument.kind() != "identifier" {
                return refused(text);
            }
            arguments.push(text.into());
        } else {
            let Some(value) = plain_string(argument, source) else {
                return refused(text);
            };
            arguments.push(format!("\"{value}\"").into());
        }
    }
    Some(Ok(SourceAttribute {
        text: format!("{callee}({})", arguments.join(", ")),
        line,
    }))
}

/// The name that a call calls, plain or dotted.
fn callee(call: Node<'_>, source: &str) -> Option<String> {
    if call.child_by_field_name("type_arguments").is_some() {
        return None;
    }
    let mut parts = Vec::new();
    let mut at = call.child_by_field_name("function")?;
    while at.kind() == "selector_expression" {
        parts.push(text_of(at.child_by_field_name("field")?, source));
        at = at.child_by_field_name("operand")?;
    }
    if at.kind() != "identifier" {
        return None;
    }
    parts.push(text_of(at, source));
    parts.reverse();
    Some(parts.join("."))
}

/// The value of a string literal that reads the same between double quotes.
fn plain_string<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let quote = match node.kind() {
        "interpreted_string_literal" => '"',
        "raw_string_literal" => '`',
        _ => return None,
    };
    let value = text_of(node, source)
        .strip_prefix(quote)?
        .strip_suffix(quote)?;
    let is_plain = !value.contains(|c: char| matches!(c, '"' | '\\') || c.is_control());
    is_plain.then_some(value)
}

/// The first line of `text`, cut where it is long.
fn shortened(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim_end();
    let cut = line
        .char_indices()
        .map(|(at, _)| at)
        .find(|&at| at >= LONGEST_CAUSE);
    match cut {
        Some(cut) => format!("{}...", &line[..cut]),
        None if line.len() < text.trim_end().len() => format!("{line}..."),
        None => line.to_owned(),
    }
}

fn text_of<'s>(node: Node<'_>, source: &'s str) -> &'s str {
    source.get(node.byte_range()).unwrap_or_default()
}
