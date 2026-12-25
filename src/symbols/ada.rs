//! Ada and SPARK source adapter (FR-051 Ada adapter).
//!
//! Parses a `.ads` or `.adb` file with the `tree-sitter-ada` grammar through
//! the dependency-boundary crate `quire-code-extraction` (the `ada-symbols`
//! feature), and reads every symbol, span and comment from the tree's nodes.
//! It never builds, preprocesses or runs the code.
//!
//! **A file is read whole or not at all.** Any `ERROR` or `MISSING` node, and
//! any text the grammar accepts but does not compile as written (a
//! preprocessor line, a merge marker, a string over two lines, a statement
//! outside every unit), makes the file unread: no symbol and no tag comes from
//! it, so nothing in it counts as covered.
//!
//! **The tag channel is the comment block above a declaration** (the own-line
//! comments directly above it, ended by a blank line or by code). A string, a
//! trailing comment and a comment after the declaration are not part of it.
//!
//! Ada has no test syntax. A procedure body is a test where its name is `Test`
//! or `Run_Test` (the body AUnit's `Simple_Test_Cases` runs) or starts with
//! `Test_`, in any case, or where the same file registers it with AUnit
//! (`Register_Routine` or a test caller's `Create`, see [`Registrations`]).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::descent::{descend, too_many_scopes, Below, Place, MAX_SCOPES};
use super::{steps, RawSymbol, SourceAttribute, SymbolKind};

/// The kinds that may stand in a compilation unit: context clauses, library
/// units, subunits and pragmas. The grammar also accepts statements there.
const UNIT_ITEMS: [&str; 20] = [
    "with_clause",
    "use_clause",
    "pragma_g",
    "comment",
    "subunit",
    "subprogram_body",
    "package_body",
    "task_body",
    "protected_body",
    "subprogram_declaration",
    "package_declaration",
    "generic_subprogram_declaration",
    "generic_package_declaration",
    "generic_instantiation",
    "generic_renaming_declaration",
    "package_renaming_declaration",
    "subprogram_renaming_declaration",
    "expression_function_declaration",
    "null_procedure_declaration",
    "single_protected_declaration",
];

#[derive(Clone)]
struct Scope {
    prefix: Option<Rc<str>>,
    depth: usize,
}

/// A declaration before its test classification and its comment block.
struct Found {
    qualified_name: String,
    simple_name: String,
    /// Whether this is a procedure body, the only form a test takes.
    procedure_body: bool,
    kind: SymbolKind,
    line: usize,
    column: usize,
    /// The line where the whole declaration starts, when it is the first thing
    /// on that line.
    opens_line: Option<usize>,
    end_line: usize,
    container: Option<String>,
}

/// Read the symbols of one file, or say why it cannot be read whole.
#[implements("FR-051-AC-84", "FR-051-AC-86")]
pub(crate) fn parse(source: &str) -> Result<Vec<RawSymbol>, String> {
    let parsed =
        parse_file(Language::Ada, "<source>", source).map_err(|e| format!("parse: {e}"))?;
    if let Some(diagnostic) = parsed.syntax_error() {
        return Err(format!(
            "line {}: syntax error (column {})",
            diagnostic.line(),
            diagnostic.column()
        ));
    }

    let mut found: Vec<Found> = Vec::new();
    // Own-line comments by line.
    let mut comments: BTreeMap<usize, &str> = BTreeMap::new();
    let mut registrations = Registrations::default();
    let mut failure: Option<String> = None;
    let start = Scope {
        prefix: None,
        depth: 0,
    };
    descend(parsed.root_node(), start, |place, scope| {
        let node = place.node();
        if let Some(reason) = unreadable_node(place, source) {
            failure = Some(reason);
            return Below::Stop;
        }
        match node.kind() {
            "comment" => {
                if opens_its_line(node, source) {
                    comments.insert(
                        node.start_position().row + 1,
                        text_of(node, source).trim_end(),
                    );
                }
            }
            "function_call" | "procedure_call_statement" => registrations.call(node, source),
            "generic_instantiation" => registrations.instantiation(node, source),
            "use_clause" => registrations.use_clause(node, source),
            "tick" => {
                if let Some(name) = accessed_name(place, source) {
                    registrations.accessed.push((node.start_byte(), name));
                }
            }
            "subunit" => {
                if let Some(parent) = node.child_by_field_name("parent_unit_name") {
                    return Below::All(Scope {
                        prefix: Some(written_name(parent, source).into()),
                        depth: scope.depth + 1,
                    });
                }
            }
            _ => {}
        }
        let Some((name, kind, procedure_body)) = declaration(node, source) else {
            return Below::All(scope.clone());
        };
        let Some(name) = name else {
            failure = Some(format!(
                "line {}: a declaration has no readable name",
                node.start_position().row + 1
            ));
            return Below::Stop;
        };
        if scope.depth >= MAX_SCOPES {
            failure = Some(too_many_scopes(node));
            return Below::Stop;
        }
        let container = scope.prefix.as_deref().map(str::to_owned);
        let qualified_name = match &container {
            Some(prefix) => format!("{prefix}.{name}"),
            None => name.clone(),
        };
        let outer = outermost(place);
        // A generic subprogram is declared where its specification stands, not
        // at `generic`.
        let declared = child_of_kind(node, &["procedure_specification", "function_specification"])
            .filter(|_| node.kind() == "generic_subprogram_declaration")
            .unwrap_or(node);
        found.push(Found {
            simple_name: name.rsplit('.').next().unwrap_or(&name).to_lowercase(),
            procedure_body,
            kind,
            line: declared.start_position().row + 1,
            column: declared.start_position().column + 1,
            opens_line: opens_its_line(outer, source).then(|| outer.start_position().row + 1),
            end_line: node.end_position().row + 1,
            container,
            qualified_name: qualified_name.clone(),
        });
        Below::All(Scope {
            prefix: Some(qualified_name.into()),
            depth: scope.depth + 1,
        })
    });
    if let Some(reason) = failure {
        return Err(reason);
    }
    let registered = registrations.routines();

    Ok(found
        .into_iter()
        .map(|item| {
            let mut block = Vec::new();
            let mut above = item.opens_line.unwrap_or(1).saturating_sub(1);
            while let Some(text) = comments.get(&above) {
                block.push(SourceAttribute {
                    text: (*text).to_owned(),
                    line: above,
                });
                above -= 1;
            }
            block.reverse();
            let test = item.procedure_body
                && (item.simple_name == "test"
                    || item.simple_name == "run_test"
                    || item.simple_name.starts_with("test_")
                    || registered.contains(&item.simple_name));
            RawSymbol {
                attributes: Vec::new(),
                position: None,
                qualified_name: item.qualified_name,
                kind: if test {
                    SymbolKind::TestFunction
                } else {
                    item.kind
                },
                line: item.line,
                column: item.column,
                leading_line: block
                    .first()
                    .map_or_else(|| item.opens_line.unwrap_or(item.line), |c| c.line),
                end_line: item.end_line,
                container: item.container,
                tag_comments: block,
                body_calls: Vec::new(),
                ignored: false,
                gated: false,
            }
        })
        .collect())
}

/// Why the file cannot be read whole because of this node, if it cannot.
#[implements("FR-051-AC-86")]
fn unreadable_node(place: Place<'_, '_>, source: &str) -> Option<String> {
    let node = place.node();
    let line = node.start_position().row + 1;
    let kind = node.kind();
    if kind.starts_with("gnatprep") {
        return Some(format!("line {line}: preprocessor text is not read"));
    }
    if kind == "git_conflict_mark" {
        return Some(format!("line {line}: merge conflict marker"));
    }
    if kind == "string_literal" && node.end_position().row != node.start_position().row {
        return Some(format!("line {line}: a string is not closed on its line"));
    }
    let in_unit = place
        .parent()
        .is_some_and(|parent| parent.node().kind() == "compilation_unit");
    if in_unit && node.is_named() && !UNIT_ITEMS.contains(&kind) {
        return Some(format!(
            "line {line}: `{kind}` outside every library unit; the file is not Ada as written"
        ));
    }
    // A preprocessor symbol or line the grammar took for a comment or name.
    let text = source.as_bytes().get(node.start_byte()).copied();
    (node.child_count() == 0 && kind != "comment" && text == Some(b'#'))
        .then(|| format!("line {line}: preprocessor line"))
}

/// The declaration `node` is, as its name, kind and whether it is a procedure
/// body. A name is `None` where the grammar gives none.
#[implements("FR-051-AC-84")]
fn declaration(node: Node<'_>, source: &str) -> Option<(Option<String>, SymbolKind, bool)> {
    use SymbolKind::{Container, Function};
    let named = |name: Option<Node<'_>>| name.map(|name| written_name(name, source));
    Some(match node.kind() {
        "package_declaration" | "package_body" | "package_renaming_declaration" => {
            (named(node.child_by_field_name("name")), Container, false)
        }
        "package_body_stub"
        | "protected_type_declaration"
        | "single_protected_declaration"
        | "protected_body"
        | "protected_body_stub"
        | "task_type_declaration"
        | "single_task_declaration"
        | "task_body"
        | "task_body_stub" => (
            named(child_of_kind(node, &["identifier"])),
            Container,
            false,
        ),
        "entry_declaration" => (
            named(node.child_by_field_name("entry_name")),
            Function,
            false,
        ),
        "entry_body" => (named(child_of_kind(node, &["identifier"])), Function, false),
        "subprogram_declaration"
        | "subprogram_body"
        | "subprogram_body_stub"
        | "expression_function_declaration"
        | "null_procedure_declaration"
        | "subprogram_renaming_declaration"
        | "generic_subprogram_declaration" => {
            let specification =
                child_of_kind(node, &["procedure_specification", "function_specification"]);
            let procedure_body = node.kind() == "subprogram_body"
                && specification.is_some_and(|s| s.kind() == "procedure_specification");
            (
                named(specification.and_then(|s| s.child_by_field_name("name"))),
                Function,
                procedure_body,
            )
        }
        "generic_instantiation" => {
            let package = text_of(node, source)
                .get(..7)
                .is_some_and(|head| head.eq_ignore_ascii_case("package"));
            (
                named(node.child_by_field_name("name")),
                if package { Container } else { Function },
                false,
            )
        }
        _ => return None,
    })
}

/// The node a declaration's comment block stands above: the declaration with
/// what introduces it (`generic`, `private`, `separate (..)`).
fn outermost<'t>(place: Place<'_, 't>) -> Node<'t> {
    let mut outer = place;
    while let Some(parent) = outer.parent() {
        if !matches!(
            parent.node().kind(),
            "generic_package_declaration" | "compilation_unit" | "subunit"
        ) {
            break;
        }
        outer = parent;
    }
    outer.node()
}

/// Whether nothing but white space stands before `node` on its line.
fn opens_its_line(node: Node<'_>, source: &str) -> bool {
    source.get(..node.start_byte()).is_some_and(|before| {
        before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .all(|c| c.is_whitespace() || c == '\u{feff}')
    })
}

fn text_of<'s>(node: Node<'_>, source: &'s str) -> &'s str {
    source.get(node.byte_range()).unwrap_or_default()
}

/// A name as written, without the white space a dotted name may hold.
fn written_name(node: Node<'_>, source: &str) -> String {
    text_of(node, source).split_whitespace().collect()
}

fn child_of_kind<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|child| kinds.contains(&child.kind()));
    found
}

/// What a file says about the routines it registers with AUnit. Calls are
/// judged once the whole file is read, so no rule depends on the order of the
/// walk.
#[derive(Default)]
struct Registrations {
    /// Each `Register_Routine` or `Create` call: its bytes and folded callee.
    calls: Vec<(Range<usize>, String)>,
    /// The folded names of the instances of `AUnit.Test_Caller` declared here.
    callers: BTreeSet<String>,
    /// The folded simple names that a `use` clause names.
    used: BTreeSet<String>,
    /// Where each `X'Access` stands, with the folded simple name of `X`.
    accessed: Vec<(usize, String)>,
}

impl Registrations {
    fn call(&mut self, node: Node<'_>, source: &str) {
        let call = text_of(node, source);
        let callee = folded(call.split('(').next().unwrap_or_default());
        if matches!(simple_name(&callee), "register_routine" | "create") {
            self.calls.push((node.byte_range(), callee));
        }
    }

    fn instantiation(&mut self, node: Node<'_>, source: &str) {
        let generic = node.child_by_field_name("generic_name");
        let generic = folded(generic.map_or("", |name| text_of(name, source)));
        let generic = generic.split('(').next().unwrap_or_default();
        if simple_name(generic) == "test_caller" {
            if let Some(name) = node.child_by_field_name("name") {
                let name = folded(text_of(name, source));
                self.callers.insert(simple_name(&name).to_owned());
            }
        }
    }

    fn use_clause(&mut self, node: Node<'_>, source: &str) {
        let mut cursor = node.walk();
        for name in node.named_children(&mut cursor) {
            let name = folded(text_of(name, source));
            self.used.insert(simple_name(&name).to_owned());
        }
    }

    /// The folded simple names of the registered routines.
    #[implements("FR-051-AC-112")]
    fn routines(&self) -> BTreeSet<String> {
        let plain_create = !self.callers.is_disjoint(&self.used);
        let registers = |callee: &str| match callee.rsplit_once('.') {
            _ if simple_name(callee) == "register_routine" => true,
            Some((prefix, _)) => {
                prefix.ends_with("caller") || self.callers.contains(simple_name(prefix))
            }
            None => plain_create,
        };
        let mut ranges: Vec<(usize, usize)> = self
            .calls
            .iter()
            .filter(|(_, callee)| registers(callee))
            .map(|(range, _)| (range.start, range.end))
            .collect();
        ranges.sort_unstable();
        let mut accessed: Vec<&(usize, String)> = self.accessed.iter().collect();
        accessed.sort_unstable();
        // One pass over both in order of position: an access is inside a call
        // where a call that starts before it reaches past it.
        let mut ahead = ranges.into_iter().peekable();
        let mut reach = 0;
        accessed
            .into_iter()
            .filter(|(at, _)| {
                steps::count(1);
                while let Some((_, end)) = ahead.next_if(|(start, _)| start <= at) {
                    steps::count(1);
                    reach = reach.max(end);
                }
                *at < reach
            })
            .map(|(_, name)| name.clone())
            .collect()
    }
}

/// A name without white space, in lower case: Ada does not tell cases apart.
fn folded(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_lowercase()
}

fn simple_name(dotted: &str) -> &str {
    dotted.rsplit('.').next().unwrap_or_default()
}

/// The simple name, folded, of `X` in `X'Access` (or an unchecked or
/// unrestricted access) at this tick.
fn accessed_name(tick: Place<'_, '_>, source: &str) -> Option<String> {
    let designator = tick.after().first()?;
    let attribute = folded(text_of(*designator, source));
    if !matches!(
        attribute.as_str(),
        "access" | "unchecked_access" | "unrestricted_access"
    ) {
        return None;
    }
    let prefix = folded(text_of(*tick.before().last()?, source));
    Some(simple_name(&prefix).to_owned())
}
