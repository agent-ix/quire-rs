//! C# source adapter (FR-051 AC-96 to AC-99).
//!
//! Parses a `.cs` file with the `tree-sitter-c-sharp` grammar through the
//! dependency-boundary crate `quire-code-extraction` (the `csharp-symbols`
//! feature), and reads every symbol, span and attribute from the tree's nodes.
//! It never builds or runs the code.
//!
//! **A file is read whole or not at all.** Any `ERROR` or `MISSING` node makes the
//! file unread, so nothing in it counts as covered. The branches of its `#if`
//! directives are chosen before the parse, see [`Branches`].
//!
//! **The marker channel is the attribute.** Each attribute of a declaration is one
//! candidate, whether alone in its list or not. Comments and strings are none.

use std::rc::Rc;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::csharp_branches::Branches;
use super::descent::{descend, too_many_scopes, Below, MAX_SCOPES};
use super::{RawSymbol, Run, SourceAttribute, SymbolKind};
use crate::traceability::TraceMarkerSyntax;

/// The attributes that make a method a test: xUnit, NUnit and MSTest.
const TEST_ATTRIBUTES: [&str; 7] = [
    "Fact",
    "Theory",
    "Test",
    "TestCase",
    "TestCaseSource",
    "TestMethod",
    "DataTestMethod",
];

/// What one file yields.
pub(crate) struct Parsed {
    pub(crate) symbols: Vec<RawSymbol>,
    /// The branches left out: line, reason and text (FR-051-AC-98).
    pub(crate) unread: Vec<(usize, &'static str, String)>,
    /// The text that the symbols come from: the source with what was not read as
    /// spaces.
    pub(crate) text: String,
}

/// Why one reading of a file failed.
enum Fault {
    /// An attribute in one branch of a `#if` belongs to a declaration in another.
    MixedBranches,
    Unread(String),
}

#[derive(Clone)]
struct Scope {
    prefix: Option<Rc<str>>,
    depth: usize,
    run: Run,
}

/// The attributes of one declaration.
#[derive(Default)]
struct Attributes {
    candidates: Vec<SourceAttribute>,
    is_test: bool,
    /// What the `Skip` of its `Fact` or `Theory` says.
    skip: Run,
    has_ignore: bool,
}

/// Read the symbols of one file, or say why it cannot be read whole.
#[implements("FR-051-AC-96", "FR-051-AC-98", "FR-051-AC-99")]
pub(crate) fn parse(source: &str) -> Result<Parsed, String> {
    let branches = Branches::read(source)?;
    let text = branches.text(source, true);
    match read(&text, &branches) {
        Ok(symbols) => {
            return Ok(Parsed {
                symbols,
                unread: Vec::new(),
                text,
            })
        }
        Err(Fault::Unread(reason)) if branches.later.is_empty() => return Err(reason),
        Err(_) => {}
    }
    let text = branches.text(source, false);
    match read(&text, &Branches::default()) {
        Ok(symbols) => Ok(Parsed {
            symbols,
            unread: branches
                .later
                .into_iter()
                .map(|(line, directive)| (line, "unread-branch", directive))
                .collect(),
            text,
        }),
        Err(Fault::Unread(reason)) => Err(reason),
        Err(Fault::MixedBranches) => Err("the branches of an `#if` do not form one text".into()),
    }
}

fn read(text: &str, branches: &Branches) -> Result<Vec<RawSymbol>, Fault> {
    let parsed = parse_file(Language::CSharp, "<source>", text)
        .map_err(|e| Fault::Unread(format!("parse: {e}")))?;
    if let Some(diagnostic) = parsed.syntax_error() {
        return Err(Fault::Unread(format!(
            "line {}: syntax error (column {})",
            diagnostic.line(),
            diagnostic.column()
        )));
    }
    let mut symbols = Vec::new();
    let mut fault = None;
    let start = Scope {
        prefix: None,
        depth: 0,
        run: Run::Always,
    };
    descend(parsed.root_node(), start, |place, scope| {
        let node = place.node();
        let Some((name, name_at, kind)) = declaration(node, text) else {
            return Below::All(scope.clone());
        };
        if scope.depth >= MAX_SCOPES {
            fault = Some(Fault::Unread(too_many_scopes(node)));
            return Below::Stop;
        }
        if branches.part(node.start_byte(), name_at) {
            fault = Some(Fault::MixedBranches);
            return Below::Stop;
        }
        let attributes = attributes(node, text);
        let container = scope.prefix.as_deref().map(str::to_owned);
        let qualified_name = match &container {
            Some(prefix) => format!("{prefix}.{name}"),
            None => name,
        };
        let is_test = attributes.is_test && node.kind() == "method_declaration";
        let run = scope.run.max(if attributes.has_ignore {
            Run::Never
        } else {
            Run::Always
        });
        let declared = declared_at(node);
        symbols.push(RawSymbol {
            attributes: attributes.candidates,
            // A namespace admits no attribute, which also keeps it from being a
            // suite.
            position: (!node.kind().ends_with("namespace_declaration"))
                .then_some(TraceMarkerSyntax::CsharpAttribute),
            qualified_name: qualified_name.clone(),
            kind: if is_test {
                SymbolKind::TestFunction
            } else {
                kind
            },
            line: declared.start_position().row + 1,
            column: declared.start_position().column + 1,
            leading_line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            container,
            tag_comments: Vec::new(),
            body_calls: Vec::new(),
            run: if is_test {
                run.max(attributes.skip)
            } else {
                Run::Always
            },
        });
        Below::All(Scope {
            prefix: Some(qualified_name.into()),
            depth: scope.depth + 1,
            run,
        })
    });
    match fault {
        Some(fault) => Err(fault),
        None => Ok(symbols),
    }
}

/// The declaration `node` is, as its name, where that name stands, and its kind.
#[implements("FR-051-AC-96")]
fn declaration(node: Node<'_>, text: &str) -> Option<(String, usize, SymbolKind)> {
    use SymbolKind::{Container, Function};
    let field = |field: &str| node.child_by_field_name(field);
    let (prefix, name, kind) = match node.kind() {
        "namespace_declaration"
        | "file_scoped_namespace_declaration"
        | "class_declaration"
        | "struct_declaration"
        | "record_declaration"
        | "interface_declaration"
        | "union_declaration"
        | "enum_declaration" => (String::new(), field("name")?, Container),
        "delegate_declaration" | "constructor_declaration" | "local_function_statement" => {
            (String::new(), field("name")?, Function)
        }
        // `void IPump.Start()` is named with its interface.
        "method_declaration" | "property_declaration" | "event_declaration" => {
            (interface_of(node, text), field("name")?, Function)
        }
        "destructor_declaration" => ("~".into(), field("name")?, Function),
        "operator_declaration" => ("operator ".into(), field("operator")?, Function),
        "conversion_operator_declaration" => ("operator ".into(), field("type")?, Function),
        "indexer_declaration" => {
            let name = format!("{}this", interface_of(node, text));
            return Some((name, field("parameters")?.start_byte(), Function));
        }
        _ => return None,
    };
    let written = format!("{prefix}{}", written_name(name, text));
    Some((written, name.start_byte(), kind))
}

/// The interface that an explicit implementation names, with its dot.
fn interface_of(node: Node<'_>, text: &str) -> String {
    let mut cursor = node.walk();
    let specifier = node
        .children(&mut cursor)
        .find(|child| child.kind() == "explicit_interface_specifier");
    specifier.map_or_else(String::new, |specifier| written_name(specifier, text))
}

/// The node at which a declaration starts after its attributes.
fn declared_at(node: Node<'_>) -> Node<'_> {
    let mut cursor = node.walk();
    let declared = node.children(&mut cursor).find(|child| {
        !(child.kind() == "attribute_list"
            || child.kind().contains("comment")
            || child.kind().starts_with("preproc"))
    });
    declared.unwrap_or(node)
}

/// The attributes directly on `node`, without those that name a target.
#[implements("FR-051-AC-96", "FR-051-AC-97")]
fn attributes(node: Node<'_>, text: &str) -> Attributes {
    let mut found = Attributes::default();
    let (mut lists, mut members) = (node.walk(), node.walk());
    for list in node
        .children(&mut lists)
        .filter(|child| child.kind() == "attribute_list")
    {
        // Among all children: a comment before the target is a named child too.
        let has_target = list
            .named_children(&mut members)
            .any(|child| child.kind() == "attribute_target_specifier");
        if has_target {
            continue;
        }
        for attribute in list
            .named_children(&mut members)
            .filter(|child| child.kind() == "attribute")
        {
            let name = simple_name(attribute, text);
            found.is_test |= TEST_ATTRIBUTES.contains(&name);
            if matches!(name, "Fact" | "Theory") {
                found.skip = found.skip.max(skip_run(attribute, text));
            }
            found.has_ignore |= name == "Ignore";
            found.candidates.push(SourceAttribute {
                text: text_of(attribute, text).to_owned(),
                line: attribute.start_position().row + 1,
            });
        }
    }
    found
}

/// The last name of an attribute, without type arguments and the `Attribute` suffix.
fn simple_name<'s>(attribute: Node<'_>, text: &'s str) -> &'s str {
    let mut name = attribute.child_by_field_name("name");
    while let Some(node) = name {
        name = match node.kind() {
            "qualified_name" | "alias_qualified_name" => node.child_by_field_name("name"),
            "generic_name" => node.named_child(0),
            _ => {
                let written = text_of(node, text);
                return written.strip_suffix("Attribute").unwrap_or(written);
            }
        };
    }
    ""
}

/// What the `Skip` reason of a `Fact` or `Theory` says: a `SkipWhen` or
/// `SkipUnless` beside it gates the test.
#[implements("FR-051-AC-27")]
fn skip_run(attribute: Node<'_>, text: &str) -> Run {
    let (mut lists, mut members) = (attribute.walk(), attribute.walk());
    let mut skips = false;
    for list in attribute
        .children(&mut lists)
        .filter(|child| child.kind() == "attribute_argument_list")
    {
        for argument in list.named_children(&mut members) {
            let name = argument.child_by_field_name("name");
            match name.map(|name| text_of(name, text)) {
                Some("Skip") => skips = !text_of(argument, text).trim_end().ends_with("null"),
                Some("SkipWhen" | "SkipUnless") => return Run::Gated,
                _ => {}
            }
        }
    }
    if skips {
        Run::Never
    } else {
        Run::Always
    }
}

fn text_of<'s>(node: Node<'_>, text: &'s str) -> &'s str {
    text.get(node.byte_range()).unwrap_or_default()
}

/// A name as written, without white space.
fn written_name(node: Node<'_>, text: &str) -> String {
    text_of(node, text).split_whitespace().collect()
}
