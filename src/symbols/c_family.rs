//! Shared structural extraction for C-family grammars (FR-051).

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::{RawSymbol, SourceAttribute, SymbolKind};

#[derive(Clone, Copy)]
enum Family {
    C,
    Cpp,
}

#[implements(
    "FR-051-AC-1",
    "FR-051-AC-9",
    "FR-051-AC-60",
    "FR-051-AC-61",
    "FR-051-AC-62",
    "FR-051-AC-64"
)]
pub(crate) fn parse(source: &str, language: Language, cpp: bool) -> Result<Vec<RawSymbol>, String> {
    let family = if cpp { Family::Cpp } else { Family::C };
    let parsed =
        parse_file(language, "<source>", source).map_err(|error| format!("parse: {error}"))?;
    let root = parsed.root_node();
    let includes = Includes::from_source(source);
    if let Some(diagnostic) = parsed.diagnostic() {
        if !only_macro_header_errors(root, source, &includes) {
            return Err(format!(
                "line {}: unresolvable declaration structure (column {})",
                diagnostic.line(),
                diagnostic.column()
            ));
        }
    }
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
    let mut symbols = Vec::new();
    walk(root, source, family, &includes, &unity, None, &mut symbols);
    Ok(symbols)
}

fn only_macro_header_errors(root: Node<'_>, source: &str, includes: &Includes) -> bool {
    fn visit(
        node: Node<'_>,
        source: &str,
        includes: &Includes,
        found: &mut bool,
        all_allowed: &mut bool,
    ) {
        if node.is_error() || node.is_missing() {
            *found = true;
            let mut current = node;
            let mut owner = None;
            while let Some(parent) = current.parent() {
                if parent.kind() == "function_definition" {
                    owner = Some(parent);
                    break;
                }
                current = parent;
            }
            let allowed = owner.is_some_and(|definition| {
                definition.child_by_field_name("body").is_some()
                    && definition
                        .child_by_field_name("declarator")
                        .is_some_and(|declarator| {
                            let text = node_text(declarator, source).trim();
                            let Some(open) = text.find('(') else {
                                return false;
                            };
                            let Some(close) = text.rfind(')') else {
                                return false;
                            };
                            let arguments_start = declarator.start_byte() + open + 1;
                            let arguments_end = declarator.start_byte() + close;
                            if node.start_byte() < arguments_start
                                || node.end_byte() > arguments_end
                            {
                                return false;
                            }
                            let Some(name) = macro_name(text) else {
                                return false;
                            };
                            let framework =
                                if name == "IGNORE_TEST" || name.starts_with("TEST_GROUP") {
                                    includes.cpputest
                                } else {
                                    includes.gtest || (name == "TEST" && includes.cpputest)
                                };
                            framework && !includes.redefined.contains(name)
                        })
            });
            *all_allowed &= allowed;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            visit(child, source, includes, found, all_allowed);
        }
    }
    let mut found = false;
    let mut all_allowed = true;
    visit(root, source, includes, &mut found, &mut all_allowed);
    found && all_allowed
}

struct Includes {
    unity: bool,
    gtest: bool,
    cpputest: bool,
    redefined: BTreeSet<String>,
}

impl Includes {
    fn from_source(source: &str) -> Self {
        let unity = source
            .lines()
            .any(|line| line.trim() == "#include \"unity.h\"");
        let gtest = source
            .lines()
            .any(|line| line.trim() == "#include <gtest/gtest.h>");
        let cpputest = source
            .lines()
            .any(|line| line.trim() == "#include <CppUTest/TestHarness.h>");
        let redefined = [
            "TEST",
            "TEST_F",
            "TEST_P",
            "TYPED_TEST",
            "TYPED_TEST_P",
            "IGNORE_TEST",
            "TEST_GROUP",
            "TEST_GROUP_BASE",
        ]
        .into_iter()
        .filter(|name| {
            source.lines().any(|line| {
                line.trim_start().strip_prefix("#define ").and_then(|rest| {
                    rest.split(|ch: char| ch == '(' || ch.is_whitespace())
                        .next()
                }) == Some(*name)
            })
        })
        .map(str::to_owned)
        .collect();
        Self {
            unity,
            gtest,
            cpputest,
            redefined,
        }
    }
}

fn walk(
    node: Node<'_>,
    source: &str,
    family: Family,
    includes: &Includes,
    unity: &BTreeSet<String>,
    container: Option<&str>,
    out: &mut Vec<RawSymbol>,
) {
    let is_container = matches!(
        node.kind(),
        "class_specifier" | "struct_specifier" | "namespace_definition"
    );
    if is_container {
        if let Some(name) = declaration_name(node, source) {
            out.push(make_symbol(
                node,
                source,
                container.map_or_else(|| name.clone(), |c| format!("{c}.{name}")),
                SymbolKind::Container,
                container,
                false,
            ));
        }
    }

    if node.kind() == "function_definition" {
        let declarator = node.child_by_field_name("declarator");
        let macro_text = declarator
            .map(|n| node_text(n, source).trim())
            .unwrap_or_default();
        let body_present = node.child_by_field_name("body").is_some();
        let mut recognized = None;
        if matches!(family, Family::Cpp) && body_present {
            if includes.gtest && !includes.redefined.iter().any(|m| macro_text.starts_with(m)) {
                recognized = gtest_definition(macro_text);
            }
            if includes.cpputest && !includes.redefined.iter().any(|m| macro_text.starts_with(m)) {
                recognized = recognized.or_else(|| cpputest_definition(macro_text));
            }
        }
        if let Some((kind, name, ignored)) = recognized {
            if !has_error(node) {
                out.push(make_symbol(node, source, name, kind, container, ignored));
            }
        } else if let Some(declarator) = declarator {
            let identity = declarator_identity(declarator, source);
            let parsed_macro = macro_name_and_args(macro_text);
            if let Some((framework, kind, name, ignored)) = parsed_macro {
                let framework_macro = match framework {
                    Framework::Google => match macro_name(macro_text) {
                        Some(name) => includes.gtest && !includes.redefined.contains(name),
                        None => false,
                    },
                    Framework::Cpputest => match macro_name(macro_text) {
                        Some("TEST") => {
                            (includes.cpputest || includes.gtest)
                                && !includes.redefined.contains("TEST")
                        }
                        Some(name) => includes.cpputest && !includes.redefined.contains(name),
                        None => false,
                    },
                };
                if framework_macro && body_present {
                    if kind == SymbolKind::Container {
                        out.push(make_symbol(node, source, name, kind, container, ignored));
                    } else if !has_error(node) {
                        out.push(make_symbol(node, source, name, kind, container, ignored));
                    }
                }
            } else if macro_name(macro_text).is_some_and(|name| {
                (includes.gtest || includes.cpputest) && !includes.redefined.contains(name)
            }) {
                // A recognized framework token with the wrong argument shape
                // is not a production declaration and cannot mint evidence.
            } else if matches!(family, Family::C) {
                let registered = unity.contains(&identity);
                out.push(make_symbol(
                    node,
                    source,
                    container.map_or_else(|| identity.clone(), |c| format!("{c}.{identity}")),
                    if registered {
                        SymbolKind::TestFunction
                    } else {
                        SymbolKind::Function
                    },
                    container,
                    false,
                ));
            } else {
                out.push(make_symbol(
                    node,
                    source,
                    container.map_or_else(|| identity.clone(), |c| format!("{c}.{identity}")),
                    SymbolKind::Function,
                    container,
                    false,
                ));
            }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Framework {
    Google,
    Cpputest,
}

fn macro_name(text: &str) -> Option<&'static str> {
    [
        "TEST_GROUP_BASE",
        "TEST_GROUP",
        "IGNORE_TEST",
        "TEST_F",
        "TEST_P",
        "TYPED_TEST_P",
        "TYPED_TEST",
        "TEST",
    ]
    .into_iter()
    .find(|name| text.starts_with(name) && text[name.len()..].starts_with('('))
}

fn macro_name_and_args(text: &str) -> Option<(Framework, SymbolKind, String, bool)> {
    let (framework, name, rest) = if let Some(rest) = text.strip_prefix("TEST_GROUP_BASE(") {
        (Framework::Cpputest, "TEST_GROUP_BASE", rest)
    } else if let Some(rest) = text.strip_prefix("TEST_GROUP(") {
        (Framework::Cpputest, "TEST_GROUP", rest)
    } else if let Some(rest) = text.strip_prefix("IGNORE_TEST(") {
        (Framework::Cpputest, "IGNORE_TEST", rest)
    } else if let Some(rest) = text.strip_prefix("TEST(") {
        (Framework::Cpputest, "TEST", rest)
    } else if let Some(rest) = text.strip_prefix("TEST_F(") {
        (Framework::Google, "TEST_F", rest)
    } else if let Some(rest) = text.strip_prefix("TEST_P(") {
        (Framework::Google, "TEST_P", rest)
    } else if let Some(rest) = text.strip_prefix("TYPED_TEST_P(") {
        (Framework::Google, "TYPED_TEST_P", rest)
    } else if let Some(rest) = text.strip_prefix("TYPED_TEST(") {
        (Framework::Google, "TYPED_TEST", rest)
    } else if let Some(rest) = text.strip_prefix("TEST(") {
        (Framework::Google, "TEST", rest)
    } else {
        return None;
    };
    let close = rest.find(')')?;
    let args = rest[..close].split(',').map(str::trim).collect::<Vec<_>>();
    let (kind, name, ignored) = match name {
        "TEST_GROUP" if args.len() == 1 => (SymbolKind::Container, args[0].to_owned(), false),
        "TEST_GROUP_BASE" if args.len() == 2 => (SymbolKind::Container, args[0].to_owned(), false),
        "IGNORE_TEST" if args.len() == 2 => (
            SymbolKind::TestFunction,
            format!("{}.{}", args[0], args[1]),
            true,
        ),
        "TEST" if framework == Framework::Cpputest && args.len() == 2 => (
            SymbolKind::TestFunction,
            format!("{}.{}", args[0], args[1]),
            false,
        ),
        _ if args.len() == 2 => {
            let disabled = args.iter().any(|arg| arg.starts_with("DISABLED_"));
            (
                SymbolKind::TestFunction,
                format!("{}.{}", args[0], args[1]),
                disabled,
            )
        }
        _ => return None,
    };
    let ignored = ignored || name.split('.').any(|part| part.starts_with("DISABLED_"));
    Some((framework, kind, name, ignored))
}

fn gtest_definition(text: &str) -> Option<(SymbolKind, String, bool)> {
    let (framework, kind, name, ignored) = macro_name_and_args(text)?;
    (matches!(framework, Framework::Google) && kind == SymbolKind::TestFunction)
        .then_some((kind, name, ignored))
}

fn cpputest_definition(text: &str) -> Option<(SymbolKind, String, bool)> {
    let (framework, kind, name, ignored) = macro_name_and_args(text)?;
    matches!(framework, Framework::Cpputest).then_some((kind, name, ignored))
}

fn make_symbol(
    node: Node<'_>,
    source: &str,
    qualified_name: String,
    kind: SymbolKind,
    container: Option<&str>,
    ignored: bool,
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
        tag_comments: comments(node, source),
        ignored,
    }
}

fn declarator_identity(node: Node<'_>, source: &str) -> String {
    let name = node.child_by_field_name("declarator").unwrap_or(node);
    declaration_name(name, source).unwrap_or_else(|| node_text(name, source).trim().to_owned())
}

fn declaration_name(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "class_specifier" | "struct_specifier" | "namespace_definition"
    ) {
        if let Some(name) = node.child_by_field_name("name") {
            return declaration_name(name, source);
        }
    }
    if node.kind() == "qualified_identifier" || node.kind() == "scoped_identifier" {
        return Some(node_text(node, source).replace("::", "."));
    }
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "type_identifier" | "namespace_identifier"
    ) {
        return Some(node_text(node, source).to_owned());
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter_map(|child| declaration_name(child, source))
        .last()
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
            preceding.push(sibling);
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

fn leading_comments(node: Node<'_>, source: &str) -> usize {
    comments(node, source)
        .first()
        .map_or(node.start_position().row + 1, |c| c.line)
}

fn unity_registrations(root: Node<'_>, source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    fn visit(node: Node<'_>, source: &str, names: &mut BTreeSet<String>) {
        if node.kind() == "function_definition" {
            let name = node
                .child_by_field_name("declarator")
                .map(|d| declaration_name(d, source))
                .flatten();
            if name.as_deref() == Some("main") {
                let body = node.child_by_field_name("body");
                if let Some(body) = body {
                    let body_text = node_text(body, source);
                    let begin = body_text
                        .find("UNITY_BEGIN()")
                        .map(|p| p + body.start_byte());
                    let end = body_text.find("UNITY_END()").map(|p| p + body.start_byte());
                    if let (Some(begin), Some(end)) = (begin, end) {
                        if end > begin {
                            collect_calls(body, source, begin, end, names);
                        }
                    }
                }
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            visit(child, source, names);
        }
    }
    fn collect_calls(
        node: Node<'_>,
        source: &str,
        begin: usize,
        end: usize,
        names: &mut BTreeSet<String>,
    ) {
        if node.kind() == "call_expression" && node.start_byte() > begin && node.end_byte() < end {
            let call = node_text(node, source).trim();
            if let Some(args) = call
                .strip_prefix("RUN_TEST(")
                .and_then(|s| s.strip_suffix(')'))
            {
                let items = args.split(',').map(str::trim).collect::<Vec<_>>();
                if (items.len() == 1 || items.len() == 2)
                    && !items[0].is_empty()
                    && items[0]
                        .chars()
                        .all(|c| c == '_' || c.is_ascii_alphanumeric())
                {
                    names.insert(items[0].to_owned());
                }
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_calls(child, source, begin, end, names);
        }
    }
    visit(root, source, &mut names);
    names
}

fn collect_c_definitions(
    node: Node<'_>,
    source: &str,
    definitions: &mut BTreeSet<String>,
    duplicate: &mut BTreeSet<String>,
) {
    if node.kind() == "function_definition" {
        if let Some(declarator) = node.child_by_field_name("declarator") {
            let name = declarator_identity(declarator, source);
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
