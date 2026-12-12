//! Syntax-only extraction of Lean theorem declarations and standalone comments.

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::{lean_name_parts, LeanComment, RawSymbol, SourceAttribute, SymbolKind};

pub(super) struct Parsed {
    pub symbols: Vec<RawSymbol>,
    pub comments: Vec<LeanComment>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScopeKind {
    Namespace,
    Section,
}

struct Scope<'src> {
    name: Option<&'src str>,
    kind: ScopeKind,
    public: bool,
}

#[implements("FR-051-AC-58", "FR-051-AC-59", "FR-094-AC-20")]
pub(super) fn parse(path: &str, source: &str) -> Result<Parsed, String> {
    let parsed =
        parse_file(Language::Lean, path, source).map_err(|error| format!("parse: {error}"))?;
    if let Some(diagnostic) = parsed.diagnostic() {
        return Err(format!(
            "line {}: unresolvable declaration structure (column {})",
            diagnostic.line(),
            diagnostic.column()
        ));
    }
    let root = parsed.root_node();
    let mut cursor = root.walk();
    let mut scopes = Vec::new();
    let mut module = false;
    let mut leading_line = None;
    let mut standalone = Vec::new();
    let mut out = Parsed {
        symbols: Vec::new(),
        comments: Vec::new(),
    };
    for command in root.named_children(&mut cursor) {
        match command.kind() {
            "line_comment" | "block_comment" | "doc_comment" => {
                if is_own_line(command, source) {
                    let line = command.start_position().row + 1;
                    leading_line.get_or_insert(line);
                    if command.kind() == "line_comment" {
                        standalone.push(SourceAttribute {
                            text: text(command, source).to_string(),
                            line,
                        });
                    }
                }
                continue;
            }
            "moduleTk" => module = true,
            "namespace" => open_scope(command, source, ScopeKind::Namespace, &mut scopes),
            "section" | "public_section" => {
                open_scope(command, source, ScopeKind::Section, &mut scopes);
            }
            "end" => close_scope(command, source, &mut scopes)?,
            _ => {}
        }
        let symbol = theorem(command, source, &scopes, module, leading_line.take());
        let target = symbol.as_ref().map(|symbol| (symbol.line, symbol.column));
        if command.kind() == "declaration" {
            let mut cursor = command.walk();
            // Extras between a declaration's prefixes and its keyword belong
            // to the declaration node. Do not descend into the theorem body.
            standalone.extend(
                command
                    .named_children(&mut cursor)
                    .take_while(|node| node.kind() != "theorem")
                    .filter(|node| node.kind() == "line_comment" && is_own_line(*node, source))
                    .map(|node| SourceAttribute {
                        text: text(node, source).to_string(),
                        line: node.start_position().row + 1,
                    }),
            );
        }
        out.comments
            .extend(standalone.drain(..).map(|comment| LeanComment {
                comment,
                theorem: target,
            }));
        out.symbols.extend(symbol);
    }
    out.comments
        .extend(standalone.into_iter().map(|comment| LeanComment {
            comment,
            theorem: None,
        }));
    Ok(out)
}

fn open_scope<'src>(
    command: Node<'_>,
    source: &'src str,
    kind: ScopeKind,
    scopes: &mut Vec<Scope<'src>>,
) {
    let public = command.kind() == "public_section";
    match command.child_by_field_name("name") {
        Some(name) => scopes.extend(lean_name_parts(text(name, source)).map(|part| Scope {
            name: Some(part),
            kind,
            public,
        })),
        None => scopes.push(Scope {
            name: None,
            kind,
            public,
        }),
    }
}

fn close_scope(command: Node<'_>, source: &str, scopes: &mut Vec<Scope<'_>>) -> Result<(), String> {
    let unmatched = || {
        format!(
            "line {}: unmatched Lean scope terminator",
            command.start_position().row + 1
        )
    };
    let last = scopes.last().ok_or_else(unmatched)?;
    let Some(name) = command.child_by_field_name("name") else {
        if last.name.is_some() {
            return Err(unmatched());
        }
        scopes.pop();
        return Ok(());
    };
    let closing: Vec<_> = lean_name_parts(text(name, source)).collect();
    let start = scopes
        .len()
        .checked_sub(closing.len())
        .ok_or_else(unmatched)?;
    if !scopes[start..].iter().zip(closing).all(|(scope, name)| {
        scope.kind == last.kind
            && scope
                .name
                .is_some_and(|opened| name_component(opened) == name_component(name))
    }) {
        return Err(unmatched());
    }
    scopes.truncate(start);
    Ok(())
}

fn name_component(part: &str) -> &str {
    part.strip_prefix('«')
        .and_then(|inner| inner.strip_suffix('»'))
        .unwrap_or(part)
}

fn theorem(
    command: Node<'_>,
    source: &str,
    scopes: &[Scope<'_>],
    module: bool,
    leading_line: Option<usize>,
) -> Option<RawSymbol> {
    if command.kind() != "declaration" {
        return None;
    }
    let mut cursor = command.walk();
    let mut body = None;
    let mut public = !module || scopes.iter().any(|scope| scope.public);
    for child in command.named_children(&mut cursor) {
        match child.kind() {
            "public" => public = true,
            "decl_modifiers" => {
                let mut cursor = child.walk();
                if child
                    .children(&mut cursor)
                    .any(|modifier| modifier.kind() == "private")
                {
                    return None;
                }
            }
            "theorem" => body = Some(child),
            _ => {}
        }
    }
    let declaration = body.filter(|_| public)?;
    let name = text(declaration.child_by_field_name("name")?, source);
    let qualified_name = match name.strip_prefix("_root_.") {
        Some(rooted) => rooted.to_string(),
        None => scopes
            .iter()
            .filter(|scope| scope.kind == ScopeKind::Namespace)
            .filter_map(|scope| scope.name)
            .chain(std::iter::once(name))
            .collect::<Vec<_>>()
            .join("."),
    };
    let position = declaration.start_position();
    Some(RawSymbol {
        attributes: Vec::new(),
        position: None,
        qualified_name,
        kind: SymbolKind::Declaration,
        line: position.row + 1,
        column: position.column + 1,
        leading_line: leading_line.unwrap_or(command.start_position().row + 1),
        end_line: declaration.end_position().row + 1,
        container: None,
        tag_comments: Vec::new(),
        ignored: false,
    })
}

fn is_own_line(node: Node<'_>, source: &str) -> bool {
    source[..node.start_byte()]
        .rsplit('\n')
        .next()
        .is_some_and(|prefix| prefix.trim().is_empty())
}

fn text<'src>(node: Node<'_>, source: &'src str) -> &'src str {
    &source[node.byte_range()]
}
