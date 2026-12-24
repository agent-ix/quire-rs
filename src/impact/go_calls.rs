//! The calls of Go source, read off its syntax alone (FR-099-AC-32).
//!
//! A plain call names a function of its package, and a qualified one the package that
//! the file imports. A method call resolves only where the same function writes the type
//! of the variable.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;

use super::files::with_tree;
use super::go::folder_of;
use super::tree::Tree;
use super::{CallerCallGraph, CallerEdge, SymbolKey, UnresolvedCall};
use crate::symbols::descent::{descend, Below};
use crate::symbols::{Symbol, SymbolKind};
use crate::traceability::SourceLanguage;

/// A folder and a package clause in it.
type Package<'a> = (&'a str, &'a str);

/// What one Go file declares and calls.
struct GoFile<'a> {
    folder: &'a str,
    package: &'a str,
    is_test: bool,
    imports: Vec<Import<'a>>,
    calls: Vec<Call<'a>>,
}

struct Import<'a> {
    /// The name the file gives the package, `.` for a dot import.
    alias: Option<&'a str>,
    path: &'a str,
}

struct Call<'a> {
    caller: Rc<SymbolKey>,
    line: usize,
    callee: Callee<'a>,
    /// Whether the call stands outside every function declaration.
    of_package: bool,
}

enum Callee<'a> {
    /// `F()`
    Function(&'a str),
    /// `x.F()`, where the function declares no `x`.
    Qualified(&'a str, &'a str),
    /// `x.M()`, where the function writes the type of `x`.
    Method {
        variable: &'a str,
        type_name: &'a str,
        name: &'a str,
    },
    Unresolved {
        written: Cow<'a, str>,
        /// The last name of what is called.
        name: &'a str,
        reason: &'static str,
    },
}

/// A name that a function or the file declares.
struct Binding<'a> {
    /// The bytes in which the name means this declaration.
    scope: Range<usize>,
    holds: Holds<'a>,
}

#[derive(Clone, Copy)]
enum Holds<'a> {
    /// A value of the type written at this byte.
    Type(&'a str, usize),
    /// The value of a function or method of this name.
    Function(&'a str),
    Other,
}

type Bindings<'a> = BTreeMap<&'a str, Vec<Binding<'a>>>;

/// The callers of every Go function of `tree`.
#[implements("FR-099-AC-32")]
pub(super) fn call_graph<'a>(tree: &Tree<'a>) -> CallerCallGraph<'a> {
    let mut graph = CallerCallGraph::new(".");
    let mut files: BTreeMap<&str, GoFile> = BTreeMap::new();
    for (file, parts) in tree.read_files() {
        if file.language != SourceLanguage::Go {
            continue;
        }
        let read = with_tree(file, |root| {
            read_file(root, &file.path, &file.source, &parts.symbols)
        });
        files.extend(read.map(|read| (file.path.as_str(), read)));
        graph
            .symbols_by_file
            .insert(file.path.clone(), parts.symbols.clone());
    }

    // Files for other platforms declare one function more than once. A call can reach
    // each of them, so it counts as a call of each.
    let mut functions: BTreeMap<(Package, &str), Vec<&Symbol>> = BTreeMap::new();
    let mut packages: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (path, file) in &files {
        let package = (file.folder, file.package);
        // Nothing imports a test file or a program.
        if !file.is_test && file.package != "main" {
            packages
                .entry(file.folder)
                .or_default()
                .insert(file.package);
        }
        for symbol in tree.symbols(path) {
            if symbol.kind == SymbolKind::Function || symbol.kind.binds_trace_ids() {
                let name = symbol.qualified_name.as_str();
                functions.entry((package, name)).or_default().push(symbol);
            }
        }
    }

    for file in files.into_values() {
        let own = (file.folder, file.package);
        let has_dot_import = file.imports.iter().any(|import| import.alias == Some("."));
        for call in file.calls {
            let (found, written, name, reason) = match call.callee {
                Callee::Function(name) => {
                    let found = functions.get(&(own, name)).cloned().unwrap_or_default();
                    let reason = if has_dot_import {
                        "dot-import-or-no-function-of-package"
                    } else {
                        "no-function-of-package"
                    };
                    (found, Cow::Borrowed(name), name, reason)
                }
                Callee::Method {
                    variable,
                    type_name,
                    name,
                } => {
                    let method = format!("{type_name}.{name}");
                    let found = functions.get(&(own, method.as_str()));
                    let written = Cow::Owned(format!("{variable}.{name}"));
                    let found = found.cloned().unwrap_or_default();
                    (found, written, name, "interface-or-promoted-method")
                }
                Callee::Qualified(qualifier, name) => {
                    let found = imported_packages(tree, &file.imports, own, &packages, qualifier);
                    let found = found.iter().flat_map(|(folder, package)| {
                        let of_package = functions.get(&((folder.as_str(), *package), name));
                        let of_package = of_package.into_iter().flatten().copied();
                        of_package.filter(|symbol| !symbol.path.ends_with("_test.go"))
                    });
                    let written = Cow::Owned(format!("{qualifier}.{name}"));
                    (found.collect(), written, name, "no-function-of-module")
                }
                Callee::Unresolved {
                    written,
                    name,
                    reason,
                } => (Vec::new(), written, name, reason),
            };
            // No symbol holds a call of the package, so no edge can name its caller.
            let (found, reason) = if call.of_package {
                (Vec::new(), "package-level-call")
            } else {
                (found, reason)
            };
            if found.is_empty() {
                graph.unresolved.push(UnresolvedCall {
                    caller: Rc::clone(&call.caller),
                    written,
                    hint: Some(name.to_owned()),
                    line: call.line,
                    reason,
                });
            }
            for callee in found {
                let callers = graph
                    .callers_by_callee
                    .entry(SymbolKey::from_symbol(callee))
                    .or_default();
                callers.push(CallerEdge {
                    caller: Rc::clone(&call.caller),
                });
            }
        }
    }
    graph.sort_callers();
    graph
}

/// The packages of the module that `qualifier` can name in a file of the package `own`.
fn imported_packages<'a>(
    tree: &Tree,
    imports: &[Import],
    own: Package,
    packages: &BTreeMap<&str, BTreeSet<&'a str>>,
    qualifier: &str,
) -> Vec<(String, &'a str)> {
    let named = imports
        .iter()
        .filter(|import| import.alias.is_none_or(|alias| alias == qualifier));
    let found = named.filter_map(|import| {
        let folder = tree.go_modules().imported_folder(own.0, import.path)?;
        let held = packages.get(folder.as_str())?.iter();
        // Without an alias the package clause gives the name.
        let mut held = held.filter(|package| import.alias.is_some() || **package == qualifier);
        let package = *held.next()?;
        Some((folder, package))
    });
    found.collect()
}

fn read_file<'a>(
    root: Node<'_>,
    path: &'a str,
    source: &'a str,
    symbols: &[&'a Symbol],
) -> GoFile<'a> {
    let mut file = GoFile {
        folder: folder_of(path),
        package: "",
        is_test: path.ends_with("_test.go"),
        imports: Vec::new(),
        calls: Vec::new(),
    };
    let mut of_file = Bindings::new();
    for node in children(root) {
        match node.kind() {
            "package_clause" => {
                file.package = child(node).map_or("", |name| text_of(name, source));
            }
            "import_declaration" => descend(node, (), |place, ()| {
                if place.node().kind() == "import_spec" {
                    file.imports.extend(import(place.node(), source));
                }
                Below::Named(())
            }),
            "var_declaration" => descend(node, (), |place, ()| match place.node().kind() {
                "var_declaration" | "var_spec_list" => Below::Named(()),
                "var_spec" => {
                    bind_variables(place.node(), 0..source.len(), source, &mut of_file);
                    Below::Nothing
                }
                _ => Below::Nothing,
            }),
            _ => {}
        }
    }
    let of_package = Rc::new(SymbolKey {
        path: path.to_owned(),
        name: "(package level)".to_owned(),
    });
    for node in children(root) {
        if !matches!(node.kind(), "function_declaration" | "method_declaration") {
            read_calls(node, source, &of_file, &of_package, true, &mut file.calls);
            continue;
        }
        let start = node.start_position();
        let symbol = symbols.iter().find(|symbol| {
            (symbol.line, symbol.column) == (start.row + 1, start.column + 1)
                && symbol.kind != SymbolKind::Container
        });
        if let Some(symbol) = symbol {
            let caller = Rc::new(SymbolKey::from_symbol(symbol));
            read_calls(node, source, &of_file, &caller, false, &mut file.calls);
        }
    }
    file
}

fn import<'a>(spec: Node<'_>, source: &'a str) -> Option<Import<'a>> {
    let path = text_of(spec.child_by_field_name("path")?, source);
    let alias = spec.child_by_field_name("name");
    Some(Import {
        alias: alias.map(|name| text_of(name, source)),
        path: path.trim_matches(['"', '`']),
    })
}

/// Add every call below `declaration`.
fn read_calls<'a>(
    declaration: Node<'_>,
    source: &'a str,
    of_file: &Bindings<'a>,
    caller: &Rc<SymbolKey>,
    of_package: bool,
    calls: &mut Vec<Call<'a>>,
) {
    let bindings = bindings_of(declaration, source);
    descend(declaration, (), |place, ()| {
        let node = place.node();
        if node.kind() == "call_expression" {
            for callee in callees(node, source, &bindings, of_file) {
                calls.push(Call {
                    caller: Rc::clone(caller),
                    line: node.start_position().row + 1,
                    callee,
                    of_package,
                });
            }
        }
        Below::Named(())
    });
}

/// What `call` calls. A function value gives two when it has another name than the
/// function it holds, and a call of a call gives none.
fn callees<'a>(
    call: Node<'_>,
    source: &'a str,
    bindings: &Bindings<'a>,
    of_file: &Bindings<'a>,
) -> Vec<Callee<'a>> {
    let mut at = call.child_by_field_name("function");
    while let Some(node) = at {
        at = match node.kind() {
            "parenthesized_expression" => child(node),
            // `F[int](x)` names its type arguments as an index does.
            "index_expression" => node.child_by_field_name("operand"),
            "type_instantiation_expression" => node.child_by_field_name("type"),
            _ => break,
        };
    }
    let Some(node) = at else {
        return Vec::new();
    };
    let position = node.start_byte();
    let declared = |name: &str| {
        let of_function = innermost(bindings, name, position);
        of_function.map(|holds| (holds, true)).or_else(|| {
            let of_file = innermost(of_file, name, position);
            of_file.map(|holds| (holds, false))
        })
    };
    match node.kind() {
        "identifier" | "type_identifier" => {
            let name = text_of(node, source);
            let Some((holds, _)) = declared(name) else {
                return vec![Callee::Function(name)];
            };
            let value = match holds {
                Holds::Function(value) if value != name => Some(value),
                _ => None,
            };
            let names = std::iter::once(name).chain(value);
            names
                .map(|called| Callee::Unresolved {
                    written: Cow::Borrowed(name),
                    name: called,
                    reason: "function-value",
                })
                .collect()
        }
        "selector_expression" => {
            let (Some(operand), Some(field)) = (
                node.child_by_field_name("operand"),
                node.child_by_field_name("field"),
            ) else {
                return Vec::new();
            };
            let name = text_of(field, source);
            if operand.kind() != "identifier" {
                return vec![Callee::Unresolved {
                    written: Cow::Owned(format!("...{name}")),
                    name,
                    reason: "receiver-is-no-variable",
                }];
            }
            let variable = text_of(operand, source);
            vec![match declared(variable) {
                None => Callee::Qualified(variable, name),
                Some((Holds::Type(type_name, written_at), true))
                    if innermost(bindings, type_name, written_at).is_none() =>
                {
                    Callee::Method {
                        variable,
                        type_name,
                        name,
                    }
                }
                Some(_) => Callee::Unresolved {
                    written: Cow::Owned(format!("{variable}.{name}")),
                    name,
                    reason: "receiver-without-written-type",
                },
            }]
        }
        _ => Vec::new(),
    }
}

/// What `name` means at the byte `position`. A scope starts where its name is
/// declared, so the innermost one starts last.
fn innermost<'a>(bindings: &Bindings<'a>, name: &str, position: usize) -> Option<Holds<'a>> {
    let known = bindings.get(name)?;
    let before = known.partition_point(|binding| binding.scope.start <= position);
    let mut before = known[..before].iter().rev();
    let found = before.find(|binding| position < binding.scope.end)?;
    Some(found.holds)
}

/// Every name that `function` declares, by the start of its scope.
fn bindings_of<'a>(function: Node<'_>, source: &'a str) -> Bindings<'a> {
    let mut found = Bindings::new();
    if let Some(receiver) = function.child_by_field_name("receiver") {
        // The names in `(s *Stack[K, V])` are new type parameters.
        descend(receiver, false, |place, in_arguments| {
            let node = place.node();
            if *in_arguments && node.kind() == "type_identifier" {
                let scope = function.byte_range();
                bind(&mut found, node, scope, Holds::Other, source);
            }
            Below::Named(*in_arguments || node.kind() == "type_arguments")
        });
    }
    descend(
        function,
        function.byte_range(),
        |place, scope: &Range<usize>| {
            let node = place.node();
            let after = node.end_byte()..scope.end;
            match node.kind() {
                "parameter_declaration" => {
                    let holds = node
                        .child_by_field_name("type")
                        .and_then(|written| written_type(written, source));
                    let holds = holds.unwrap_or(Holds::Other);
                    bind_names(&mut found, node, scope, holds, source);
                }
                "variadic_parameter_declaration" | "type_parameter_declaration" => {
                    bind_names(&mut found, node, scope, Holds::Other, source);
                }
                "const_spec" => bind_names(&mut found, node, &after, Holds::Other, source),
                "type_spec" | "type_alias" => {
                    let scope = node.start_byte()..scope.end;
                    bind_names(&mut found, node, &scope, Holds::Other, source);
                }
                "var_spec" => bind_variables(node, after, source, &mut found),
                "short_var_declaration" => {
                    let names = listed(node.child_by_field_name("left"));
                    let values = listed(node.child_by_field_name("right"));
                    bind_values(&names, &values, &after, source, &mut found);
                }
                "range_clause" | "receive_statement" if declares(node) => {
                    let names = listed(node.child_by_field_name("left"));
                    bind_values(&names, &[], &after, source, &mut found);
                }
                "type_switch_statement" => {
                    if let Some(alias) = node.child_by_field_name("alias") {
                        let scope = alias.end_byte()..node.end_byte();
                        bind_values(&children(alias), &[], &scope, source, &mut found);
                    }
                }
                _ => {}
            }
            Below::Named(if opens_scope(node) {
                node.byte_range()
            } else {
                scope.clone()
            })
        },
    );
    for bindings in found.values_mut() {
        bindings.sort_by_key(|binding| binding.scope.start);
    }
    found
}

/// Whether names declared directly in `node` end with it.
fn opens_scope(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "block"
            | "func_literal"
            | "function_type"
            | "method_elem"
            | "if_statement"
            | "for_statement"
            | "expression_switch_statement"
            | "type_switch_statement"
            | "expression_case"
            | "type_case"
            | "default_case"
            | "communication_case"
    )
}

/// Whether `node` has a `:=`, which declares the names before it.
fn declares(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let mut tokens = node.children(&mut cursor);
    tokens.any(|token| token.kind() == ":=")
}

/// Bind the names of a `var` line in `scope`.
fn bind_variables<'a>(
    spec: Node<'_>,
    scope: Range<usize>,
    source: &'a str,
    found: &mut Bindings<'a>,
) {
    if let Some(written) = spec.child_by_field_name("type") {
        let holds = written_type(written, source).unwrap_or(Holds::Other);
        let values = listed(spec.child_by_field_name("value"));
        // `var f func() = Start` is a function value too.
        let holds = match (holds, values.as_slice()) {
            (Holds::Other, [value]) => match value_of(*value, source) {
                Holds::Function(name) => Holds::Function(name),
                _ => Holds::Other,
            },
            _ => holds,
        };
        bind_names(found, spec, &scope, holds, source);
        return;
    }
    let mut cursor = spec.walk();
    let names: Vec<Node> = spec.children_by_field_name("name", &mut cursor).collect();
    let names: Vec<Node> = names.into_iter().filter(Node::is_named).collect();
    let values = listed(spec.child_by_field_name("value"));
    bind_values(&names, &values, &scope, source, found);
}

/// Bind each name to the value at its place, when there is one for each.
fn bind_values<'a>(
    names: &[Node<'_>],
    values: &[Node<'_>],
    scope: &Range<usize>,
    source: &'a str,
    found: &mut Bindings<'a>,
) {
    for (at, name) in names.iter().enumerate() {
        let value = values.get(at).filter(|_| names.len() == values.len());
        let holds = value.map_or(Holds::Other, |value| value_of(*value, source));
        bind(found, *name, scope.clone(), holds, source);
    }
}

/// Bind every `name` of a declaration.
fn bind_names<'a>(
    found: &mut Bindings<'a>,
    declaration: Node<'_>,
    scope: &Range<usize>,
    holds: Holds<'a>,
    source: &'a str,
) {
    let mut cursor = declaration.walk();
    for name in declaration.children_by_field_name("name", &mut cursor) {
        // The commas between the names have the field too.
        if name.is_named() {
            bind(found, name, scope.clone(), holds, source);
        }
    }
}

fn bind<'a>(
    found: &mut Bindings<'a>,
    name: Node<'_>,
    scope: Range<usize>,
    holds: Holds<'a>,
    source: &'a str,
) {
    let known = found.entry(text_of(name, source)).or_default();
    known.push(Binding { scope, holds });
}

/// `Pump`, `*Pump` or `Pump[int]`, a type that the package names.
fn written_type<'a>(written: Node<'_>, source: &'a str) -> Option<Holds<'a>> {
    match written.kind() {
        "pointer_type" => named_type(child(written)?, source),
        _ => named_type(written, source),
    }
}

fn named_type<'a>(written: Node<'_>, source: &'a str) -> Option<Holds<'a>> {
    match written.kind() {
        "type_identifier" => Some(Holds::Type(text_of(written, source), written.start_byte())),
        "generic_type" => {
            let name = written.child_by_field_name("type")?;
            (name.kind() == "type_identifier")
                .then(|| Holds::Type(text_of(name, source), name.start_byte()))
        }
        _ => None,
    }
}

/// What a variable holds that starts as `value`: `Pump{}`, `&Pump{}`, `new(Pump)`, or
/// the name of a function.
fn value_of<'a>(value: Node<'_>, source: &'a str) -> Holds<'a> {
    let of_literal = |literal: Node<'_>| {
        let written = literal.child_by_field_name("type");
        written.and_then(|written| named_type(written, source))
    };
    let holds = match value.kind() {
        "composite_literal" => of_literal(value),
        "unary_expression" if text_of(value, source).starts_with('&') => value
            .child_by_field_name("operand")
            .filter(|operand| operand.kind() == "composite_literal")
            .and_then(of_literal),
        "call_expression" => value
            .child_by_field_name("function")
            .filter(|function| text_of(*function, source) == "new")
            .and_then(|_| child(value.child_by_field_name("arguments")?))
            .and_then(|written| named_type(written, source)),
        "identifier" => Some(Holds::Function(text_of(value, source))),
        "selector_expression" => value
            .child_by_field_name("field")
            .map(|field| Holds::Function(text_of(field, source))),
        _ => None,
    };
    holds.unwrap_or(Holds::Other)
}

/// The parts of an expression list.
fn listed(list: Option<Node<'_>>) -> Vec<Node<'_>> {
    list.map(children).unwrap_or_default()
}

/// The named children that are no comments.
fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let named = node.named_children(&mut cursor);
    named.filter(|child| child.kind() != "comment").collect()
}

/// The first of [`children`].
fn child(node: Node<'_>) -> Option<Node<'_>> {
    children(node).into_iter().next()
}

fn text_of<'s>(node: Node<'_>, source: &'s str) -> &'s str {
    source.get(node.byte_range()).unwrap_or_default()
}
