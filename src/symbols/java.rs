//! Java source adapter (FR-051 AC-100 to AC-102).
//!
//! Parses a `.java` file with the `tree-sitter-java` grammar through the
//! dependency-boundary crate `quire-code-extraction` (the `java-symbols`
//! feature), and reads every symbol, span and annotation from the tree's nodes.
//! It never builds or runs the code and resolves no import.
//!
//! **A file is read whole or not at all.** Any `ERROR` or `MISSING` node makes the
//! file unread: a missing `}` can turn later methods, marks included, into local
//! variables of the method before them.
//!
//! **The marker channel is the annotation.** Each annotation among the modifiers of
//! a declaration is one candidate. Comments and strings are none.

use std::borrow::Cow;
use std::rc::Rc;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::descent::{descend, too_many_scopes, Below, Place, MAX_SCOPES};
use super::{RawSymbol, Run, SourceAttribute, SymbolKind};
use crate::traceability::TraceMarkerSyntax;

/// The annotations that make a method a test: JUnit 4, JUnit 5 and TestNG.
const TEST_ANNOTATIONS: [&str; 5] = [
    "Test",
    "ParameterizedTest",
    "RepeatedTest",
    "TestFactory",
    "TestTemplate",
];

/// The TestNG annotations of a method that a `@Test` on the class does not make a
/// test.
const TESTNG_HELPERS: [&str; 12] = [
    "BeforeSuite",
    "AfterSuite",
    "BeforeTest",
    "AfterTest",
    "BeforeGroups",
    "AfterGroups",
    "BeforeClass",
    "AfterClass",
    "BeforeMethod",
    "AfterMethod",
    "DataProvider",
    "Factory",
];

#[derive(Clone)]
struct Scope {
    /// The package and the declarations around, as a dotted path.
    prefix: Option<Rc<str>>,
    depth: usize,
    run: Run,
    /// Inside a method or an anonymous class, where no runner looks for tests.
    hidden: bool,
    /// The `@Test` of the class directly around.
    class_test: Option<TestMark>,
}

/// One annotation that marks a test.
#[derive(Clone, Copy)]
struct TestMark {
    is_enabled: bool,
}

/// The modifiers of one declaration.
#[derive(Default)]
struct Modifiers {
    candidates: Vec<SourceAttribute>,
    test: Option<TestMark>,
    is_testng_helper: bool,
    /// What its `@Disabled`, `@Ignore` or conditional annotations say.
    run: Run,
    is_public: bool,
    is_static: bool,
}

/// The text that is parsed: `source` with each `import module …;` line as spaces.
/// Java has them since release 25, and the grammar does not know them.
#[implements("FR-051-AC-102")]
pub(crate) fn readable(source: &str) -> Cow<'_, str> {
    if !source.lines().any(|line| module_import(line).is_some()) {
        return Cow::Borrowed(source);
    }
    let mut text = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        let length = module_import(line).unwrap_or_default();
        text.extend(std::iter::repeat_n(' ', length));
        text.push_str(line.get(length..).unwrap_or_default());
    }
    Cow::Owned(text)
}

/// The length of the module import at the start of `line`, its indent included.
fn module_import(line: &str) -> Option<usize> {
    let rest = line.trim_start().strip_prefix("import")?;
    let after = rest.trim_start().strip_prefix("module")?;
    let is_spaced = rest.starts_with(char::is_whitespace) && after.starts_with(char::is_whitespace);
    let (name, tail) = after.split_once(';')?;
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.');
    let is_import = is_spaced && !name.trim().is_empty() && name.trim().chars().all(is_name);
    is_import.then(|| line.len() - tail.len())
}

/// Read the symbols of one file, or say why it cannot be read whole.
#[implements("FR-051-AC-100", "FR-051-AC-102")]
pub(crate) fn parse(source: &str) -> Result<Vec<RawSymbol>, String> {
    let text = &*readable(source);
    let parsed = parse_file(Language::Java, "<source>", text).map_err(|e| format!("parse: {e}"))?;
    if let Some(diagnostic) = parsed.syntax_error() {
        return Err(format!(
            "line {}: syntax error (column {})",
            diagnostic.line(),
            diagnostic.column()
        ));
    }
    let mut symbols = Vec::new();
    let mut fault = None;
    let start = Scope {
        prefix: package(parsed.root_node(), text).map(Rc::from),
        depth: 0,
        run: Run::Always,
        hidden: false,
        class_test: None,
    };
    descend(parsed.root_node(), start, |place, scope| {
        let node = place.node();
        let Some((name, kind)) = declaration(node, text) else {
            return Below::All(scope.clone());
        };
        if scope.depth >= MAX_SCOPES {
            fault = Some(too_many_scopes(node));
            return Below::Stop;
        }
        let modifiers = modifiers(node, text);
        let hidden = scope.hidden || !is_member(place);
        let test = test_mark(node, &modifiers, scope, text).filter(|_| !hidden);
        let run = scope.run.max(modifiers.run);
        let qualified_name = match &scope.prefix {
            Some(prefix) => format!("{prefix}.{name}"),
            None => name.to_owned(),
        };
        let declared = declared_at(node);
        symbols.push(RawSymbol {
            attributes: modifiers.candidates,
            position: Some(TraceMarkerSyntax::JavaAnnotation),
            qualified_name: qualified_name.clone(),
            kind: if test.is_some() {
                SymbolKind::TestFunction
            } else {
                kind
            },
            line: declared.start_position().row + 1,
            column: declared.start_position().column + 1,
            leading_line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            // A package names a scope and is no symbol.
            container: scope
                .prefix
                .as_deref()
                .filter(|_| scope.depth > 0)
                .map(str::to_owned),
            tag_comments: Vec::new(),
            body_calls: Vec::new(),
            run: test.map_or(
                Run::Always,
                |test| {
                    if test.is_enabled {
                        run
                    } else {
                        Run::Never
                    }
                },
            ),
        });
        Below::All(Scope {
            prefix: Some(qualified_name.into()),
            depth: scope.depth + 1,
            run,
            hidden: hidden || kind == SymbolKind::Function,
            class_test: modifiers
                .test
                .filter(|_| node.kind() == "class_declaration"),
        })
    });
    match fault {
        Some(fault) => Err(fault),
        None => Ok(symbols),
    }
}

/// The name of the package of a file.
fn package(root: Node<'_>, text: &str) -> Option<String> {
    let mut cursor = root.walk();
    let declared = root
        .children(&mut cursor)
        .find(|child| child.kind() == "package_declaration")?;
    let mut cursor = declared.walk();
    let name = declared
        .named_children(&mut cursor)
        .find(|child| matches!(child.kind(), "identifier" | "scoped_identifier"))?;
    Some(text_of(name, text).split_whitespace().collect())
}

/// The name and the kind of the declaration that `node` is.
#[implements("FR-051-AC-100")]
fn declaration<'s>(node: Node<'_>, text: &'s str) -> Option<(&'s str, SymbolKind)> {
    let kind = match node.kind() {
        "class_declaration"
        | "record_declaration"
        | "interface_declaration"
        | "annotation_type_declaration"
        | "enum_declaration" => SymbolKind::Container,
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration" => {
            SymbolKind::Function
        }
        _ => return None,
    };
    Some((text_of(node.child_by_field_name("name")?, text), kind))
}

/// Whether a declaration stands in the file or in the body of a named type, not in
/// an anonymous class, an enum constant or a method.
fn is_member(place: Place<'_, '_>) -> bool {
    let Some(body) = place.parent() else {
        return true;
    };
    match body.node().kind() {
        "class_body" => body.parent().is_some_and(|holder| {
            matches!(
                holder.node().kind(),
                "class_declaration" | "record_declaration"
            )
        }),
        "program" | "interface_body" | "annotation_type_body" | "enum_body_declarations" => true,
        _ => false,
    }
}

/// What makes the method `node` a test: its own annotation, or the `@Test` of its
/// class, which TestNG applies to each public instance method that returns nothing.
#[implements("FR-051-AC-100")]
fn test_mark(node: Node<'_>, modifiers: &Modifiers, scope: &Scope, text: &str) -> Option<TestMark> {
    if node.kind() != "method_declaration" {
        return None;
    }
    modifiers.test.or_else(|| {
        let returned = node.child_by_field_name("type");
        let is_applied = modifiers.is_public
            && !modifiers.is_static
            && !modifiers.is_testng_helper
            && returned.is_some_and(|returned| text_of(returned, text) == "void");
        scope.class_test.filter(|_| is_applied)
    })
}

/// The node at which a declaration starts after its leading annotations.
fn declared_at(node: Node<'_>) -> Node<'_> {
    let is_code = |child: &Node<'_>| {
        !matches!(
            child.kind(),
            "annotation" | "marker_annotation" | "line_comment" | "block_comment"
        )
    };
    let (mut outer, mut inner) = (node.walk(), node.walk());
    for child in node.children(&mut outer).filter(is_code) {
        if child.kind() != "modifiers" {
            return child;
        }
        if let Some(keyword) = child.children(&mut inner).find(is_code) {
            return keyword;
        }
    }
    node
}

/// The modifiers directly on `node`.
#[implements("FR-051-AC-100", "FR-051-AC-101")]
fn modifiers(node: Node<'_>, text: &str) -> Modifiers {
    let mut found = Modifiers::default();
    let (mut outer, mut inner) = (node.walk(), node.walk());
    let Some(list) = node
        .children(&mut outer)
        .find(|child| child.kind() == "modifiers")
    else {
        return found;
    };
    for modifier in list.children(&mut inner) {
        match modifier.kind() {
            "public" => found.is_public = true,
            "static" => found.is_static = true,
            "annotation" | "marker_annotation" => {
                let name = simple_name(modifier, text);
                if TEST_ANNOTATIONS.contains(&name) {
                    let is_enabled = !is_disabled(modifier, text);
                    found.test = Some(TestMark { is_enabled });
                }
                found.is_testng_helper |= TESTNG_HELPERS.contains(&name);
                found.run = found.run.max(annotation_run(name));
                found.candidates.push(SourceAttribute {
                    text: text_of(modifier, text).to_owned(),
                    line: modifier.start_position().row + 1,
                });
            }
            _ => {}
        }
    }
    found
}

/// What an annotation says about whether the tests under it run.
#[implements("FR-051-AC-27")]
fn annotation_run(name: &str) -> Run {
    match name {
        "Disabled" | "Ignore" => Run::Never,
        "DisabledInNativeImage" => Run::Gated,
        _ if [
            "DisabledIf",
            "DisabledOn",
            "DisabledFor",
            "EnabledIf",
            "EnabledOn",
            "EnabledFor",
            "EnabledIn",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix)) =>
        {
            Run::Gated
        }
        _ => Run::Always,
    }
}

/// The last name of an annotation.
fn simple_name<'s>(annotation: Node<'_>, text: &'s str) -> &'s str {
    let name = annotation.child_by_field_name("name");
    let last = name.map(|name| name.child_by_field_name("name").unwrap_or(name));
    last.map_or("", |last| text_of(last, text))
}

/// Whether a TestNG annotation has the argument `enabled = false`.
fn is_disabled(annotation: Node<'_>, text: &str) -> bool {
    let Some(arguments) = annotation.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = arguments.walk();
    let mut pairs = arguments.named_children(&mut cursor);
    pairs.any(|pair| {
        let is = |field: &str, written: &str| {
            let value = pair.child_by_field_name(field);
            value.is_some_and(|value| text_of(value, text) == written)
        };
        is("key", "enabled") && is("value", "false")
    })
}

fn text_of<'s>(node: Node<'_>, text: &'s str) -> &'s str {
    text.get(node.byte_range()).unwrap_or_default()
}
