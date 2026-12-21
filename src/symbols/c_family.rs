//! Shared structural extraction for C-family grammars (FR-051).

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::{RawSymbol, SourceAttribute, SymbolKind};

#[implements("FR-051-AC-1", "FR-051-AC-9", "FR-051-AC-60", "FR-051-AC-61")]
pub(crate) fn parse(source: &str, language: Language, cpp: bool) -> Result<Vec<RawSymbol>, String> {
    let parsed =
        parse_file(language, "<source>", source).map_err(|error| format!("parse: {error}"))?;
    if let Some(diagnostic) = parsed.diagnostic() {
        return Err(format!(
            "line {}: unresolvable declaration structure (column {})",
            diagnostic.line(),
            diagnostic.column()
        ));
    }
    let mut symbols = Vec::new();
    walk(parsed.root_node(), source, cpp, None, &mut symbols);
    Ok(symbols)
}

fn walk(
    node: Node<'_>,
    source: &str,
    cpp: bool,
    container: Option<&str>,
    out: &mut Vec<RawSymbol>,
) {
    let is_container = matches!(
        node.kind(),
        "class_specifier" | "struct_specifier" | "namespace_definition"
    );
    if is_container {
        if let Some(name) = declaration_name(node, source) {
            out.push(RawSymbol {
                attributes: Vec::new(),
                position: None,
                qualified_name: container.map_or_else(|| name.clone(), |c| format!("{c}.{name}")),
                kind: SymbolKind::Container,
                line: node.start_position().row + 1,
                column: node.start_position().column + 1,
                leading_line: leading_comments(node),
                end_line: node.end_position().row + 1,
                container: container.map(str::to_owned),
                tag_comments: comments(node, source),
                ignored: false,
            });
        }
    }
    if node.kind() == "function_definition" {
        if cpp {
            if let Some((suite, case)) = gtest_invocation(node, source) {
                out.push(RawSymbol {
                    attributes: Vec::new(),
                    position: None,
                    qualified_name: format!("{suite}.{case}"),
                    kind: SymbolKind::TestFunction,
                    line: node.start_position().row + 1,
                    column: node.start_position().column + 1,
                    leading_line: leading_comments(node),
                    end_line: node.end_position().row + 1,
                    container: container.map(str::to_owned),
                    tag_comments: comments(node, source),
                    ignored: false,
                });
                return;
            }
        }
        if let Some(name) = node
            .child_by_field_name("declarator")
            .and_then(|declarator| declaration_name(declarator, source))
        {
            let line = node.start_position().row + 1;
            let end_line = node.end_position().row + 1;
            let kind = if name.starts_with("test_") || name.starts_with("test") {
                SymbolKind::TestFunction
            } else {
                SymbolKind::Function
            };
            out.push(RawSymbol {
                attributes: Vec::new(),
                position: None,
                qualified_name: container.map_or_else(|| name.clone(), |c| format!("{c}.{name}")),
                kind,
                line,
                column: node.start_position().column + 1,
                leading_line: leading_comments(node),
                end_line,
                container: container.map(str::to_owned),
                tag_comments: comments(node, source),
                ignored: false,
            });
        }
    }

    if cpp && node.kind() == "call_expression" {
        if let Some((suite, case)) = gtest_invocation(node, source) {
            out.push(RawSymbol {
                attributes: Vec::new(),
                position: None,
                qualified_name: format!("{suite}.{case}"),
                kind: SymbolKind::TestFunction,
                line: node.start_position().row + 1,
                column: node.start_position().column + 1,
                leading_line: leading_comments(node),
                end_line: node.end_position().row + 1,
                container: container.map(str::to_owned),
                tag_comments: comments(node, source),
                ignored: false,
            });
        }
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
        walk(child, source, cpp, nested.as_deref(), out);
    }
}

fn declaration_name(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "type_identifier" | "namespace_identifier"
    ) {
        return Some(node_text(node, source).to_owned());
    }
    let mut cursor = node.walk();
    let name = node
        .children(&mut cursor)
        .find_map(|child| declaration_name(child, source));
    name
}

fn node_text<'a>(node: Node<'a>, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

fn comments(node: Node<'_>, source: &str) -> Vec<SourceAttribute> {
    fn visit(node: Node<'_>, source: &str, out: &mut Vec<SourceAttribute>) {
        if node.kind() == "comment" {
            out.push(SourceAttribute {
                text: node_text(node, source).to_owned(),
                line: node.start_position().row + 1,
            });
            return;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            visit(child, source, out);
        }
    }
    let mut result = Vec::new();
    visit(node, source, &mut result);
    let Some(parent) = node.parent() else {
        return result;
    };
    let leading_line = leading_comments(node);
    let mut cursor = parent.walk();
    for sibling in parent.children(&mut cursor) {
        if sibling.id() == node.id() {
            break;
        }
        let line = sibling.start_position().row + 1;
        if sibling.kind() == "comment" && line >= leading_line {
            result.push(SourceAttribute {
                text: node_text(sibling, source).to_owned(),
                line,
            });
        }
    }
    result.sort_by_key(|comment| comment.line);
    result
}

fn leading_comments(node: Node<'_>) -> usize {
    let mut line = node.start_position().row + 1;
    let Some(parent) = node.parent() else {
        return line;
    };
    let mut cursor = parent.walk();
    let mut block = Vec::new();
    for sibling in parent.children(&mut cursor) {
        if sibling.id() == node.id() {
            break;
        }
        if sibling.kind() != "comment" {
            block.clear();
            continue;
        }
        if block.last().is_some_and(|last: &Node<'_>| {
            sibling
                .start_position()
                .row
                .saturating_sub(last.end_position().row)
                > 1
        }) {
            block.clear();
        }
        block.push(sibling);
    }
    if let Some(last) = block.last() {
        if node
            .start_position()
            .row
            .saturating_sub(last.end_position().row)
            <= 1
        {
            if let Some(first) = block.first() {
                line = first.start_position().row + 1;
            }
        }
    }
    line
}

fn gtest_invocation(node: Node<'_>, source: &str) -> Option<(String, String)> {
    let text = node_text(node, source).trim_start();
    let _name = ["TEST", "TEST_F", "TEST_P", "TYPED_TEST", "TYPED_TEST_P"]
        .into_iter()
        .find(|name| text.starts_with(name) && text[name.len()..].trim_start().starts_with('('))?;
    let open = text.find('(')?;
    let close = text[open + 1..].find(')')? + open + 1;
    let mut args = text[open + 1..close].split(',').map(str::trim);
    Some((args.next()?.to_owned(), args.next()?.to_owned()))
}
