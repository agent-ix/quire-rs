//! Syntax-only extraction of Lean theorem declarations and standalone comments.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Diagnostic, Language};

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
    let Some(diagnostic) = parsed.diagnostic() else {
        return extract(parsed.root_node(), source, &BTreeSet::new());
    };
    let structural_error = || declaration_error(diagnostic);
    let (masked, public_sections) =
        mask_root_public_sections(parsed.root_node(), source).ok_or_else(structural_error)?;
    let recovered = parse_file(Language::Lean, path, &masked).map_err(|_| structural_error())?;
    let root = recovered.root_node();
    if !recovers_public_sections(root, &public_sections) {
        return Err(structural_error());
    }
    if let Some(diagnostic) = recovered.diagnostic() {
        return Err(declaration_error(diagnostic));
    }
    extract(root, source, &public_sections)
}

fn declaration_error(diagnostic: Diagnostic<'_>) -> String {
    format!(
        "line {}: unresolvable declaration structure (column {})",
        diagnostic.line(),
        diagnostic.column()
    )
}

// The pinned grammar recognizes a public section header but does not consume
// its optional name. Reparse only grammar-recognized root headers as ordinary
// sections, preserving offsets and retaining their public semantics.
fn mask_root_public_sections(root: Node<'_>, source: &str) -> Option<(String, BTreeSet<usize>)> {
    let mut masked = None;
    let mut public_sections = BTreeSet::new();
    let mut cursor = root.walk();
    for command in root
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "public_section")
    {
        let keyword = section_keyword(command)?;
        public_sections.insert(keyword.start_byte());
        let masked = masked.get_or_insert_with(|| source.to_string());
        let mut cursor = command.walk();
        for token in command
            .children(&mut cursor)
            .filter(|node| matches!(node.kind(), "public" | "meta"))
        {
            let range = token.byte_range();
            masked.replace_range(range.clone(), &" ".repeat(range.len()));
        }
    }
    Some((masked?, public_sections))
}

fn recovers_public_sections(root: Node<'_>, public_sections: &BTreeSet<usize>) -> bool {
    let mut cursor = root.walk();
    let recovered: BTreeSet<_> = root
        .named_children(&mut cursor)
        .filter(|command| command.kind() == "section")
        .filter_map(section_keyword)
        .map(|keyword| keyword.start_byte())
        .collect();
    public_sections.is_subset(&recovered)
}

fn section_keyword(command: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = command.walk();
    let keyword = command
        .children(&mut cursor)
        .find(|token| token.kind() == "section");
    keyword
}

fn extract(
    root: Node<'_>,
    source: &str,
    public_sections: &BTreeSet<usize>,
) -> Result<Parsed, String> {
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
            "namespace" => open_scope(command, source, ScopeKind::Namespace, false, &mut scopes),
            "section" | "public_section" => {
                let public = command.kind() == "public_section"
                    || section_keyword(command)
                        .is_some_and(|keyword| public_sections.contains(&keyword.start_byte()));
                open_scope(command, source, ScopeKind::Section, public, &mut scopes);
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
    public: bool,
    scopes: &mut Vec<Scope<'src>>,
) {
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

fn canonical_component(part: &str) -> &str {
    let unquoted = name_component(part);
    let mut chars = unquoted.chars();
    if chars.next().is_some_and(is_lean_identifier_first) && chars.all(is_lean_identifier_rest) {
        unquoted
    } else {
        part
    }
}

fn is_lean_identifier_first(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || is_lean_letter_like(c)
}

fn is_lean_identifier_rest(c: char) -> bool {
    is_lean_identifier_first(c)
        || c.is_ascii_digit()
        || matches!(c, '\'' | '!' | '?')
        || matches!(c as u32, 0x2080..=0x2089 | 0x2090..=0x209c | 0x1d62..=0x1d6a | 0x2c7c)
}

// Lean 4.36.0's Init.Meta.Defs uses these specific ranges, not the full
// Unicode alphabetic class. In particular λ, Π, and Σ are reserved tokens.
fn is_lean_letter_like(c: char) -> bool {
    match c as u32 {
        0x3b1..=0x3c9 => c != 'λ',
        0x391..=0x3a9 => !matches!(c, 'Π' | 'Σ'),
        0xc0..=0xff => !matches!(c, '×' | '÷'),
        0x3ca..=0x3fb | 0x1f00..=0x1ffe | 0x2100..=0x214f | 0x1d49c..=0x1d59f | 0x100..=0x17f => {
            true
        }
        _ => false,
    }
}

fn qualified_name(name: &str, scopes: &[Scope<'_>]) -> Option<String> {
    let mut parts = lean_name_parts(name).peekable();
    let first = parts.next()?;
    let rooted = name_component(first) == "_root_" && parts.peek().is_some();
    Some(
        scopes
            .iter()
            .filter(|scope| !rooted && scope.kind == ScopeKind::Namespace)
            .filter_map(|scope| scope.name)
            .chain((!rooted).then_some(first))
            .chain(parts)
            .map(canonical_component)
            .collect::<Vec<_>>()
            .join("."),
    )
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
    // The grammar aliases `lemma` to this node, while core Lean only defines
    // the direct `theorem` command.
    if declaration.child(0)?.kind() != "theorem" {
        return None;
    }
    let name = text(declaration.child_by_field_name("name")?, source);
    let qualified_name = qualified_name(name, scopes)?;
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
