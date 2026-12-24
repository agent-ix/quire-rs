//! What the syntax tree of a changed file says about its lines: which blank ones
//! change nothing, and which `describe` blocks show all their tests
//! (FR-099-AC-2, FR-099-AC-25).

use std::collections::BTreeSet;

use crate::symbols::Symbol;

/// One-based line and column.
type Position = (usize, usize);

/// A line on which two members of one body meet, such as two statements.
#[cfg_attr(
    not(any(
        feature = "rust-symbols",
        feature = "python-symbols",
        feature = "typescript-symbols",
        feature = "c-symbols",
        feature = "cpp-symbols",
        feature = "csharp-symbols",
        feature = "java-symbols",
        feature = "go-symbols"
    )),
    allow(dead_code)
)]
pub(super) struct SharedLine {
    pub(super) line: usize,
    /// Where the body starts, before every symbol for the file itself.
    body: Position,
    members: BTreeSet<Position>,
}

impl SharedLine {
    /// Whether the change of `settled` accounts for the whole line: one of them holds
    /// the body, or each member is one of them.
    pub(super) fn is_settled_by(&self, settled: &[&Symbol]) -> bool {
        let start = |symbol: &Symbol| (symbol.line, symbol.column);
        settled
            .iter()
            .any(|symbol| start(symbol) < self.body && symbol.end_line >= self.line)
            || self
                .members
                .iter()
                .all(|member| settled.iter().any(|symbol| start(symbol) == *member))
    }
}

/// The lines and `describe` blocks of one changed file.
#[derive(Default)]
pub(super) struct Layout {
    /// The blank lines that are no part of a string or a comment.
    blank: BTreeSet<usize>,
    /// The position of each `describe` block that shows all its tests.
    closed: BTreeSet<Position>,
    /// The lines on which a member of a `describe` block shares the line with
    /// another member or with a brace of the block.
    crowded: BTreeSet<usize>,
    /// The lines that a symbol can share with code outside it.
    shared: Vec<SharedLine>,
}

impl Layout {
    /// Whether a change of `line` changes nothing.
    pub(super) fn is_blank(&self, line: usize) -> bool {
        self.blank.contains(&line)
    }

    /// Whether every test that runs code of the `describe` block `symbol` is
    /// extracted. Never true of a class or a C++ fixture: another file can extend it
    /// under a name that no lookup finds.
    pub(super) fn is_closed(&self, symbol: &Symbol) -> bool {
        self.closed.contains(&(symbol.line, symbol.column))
    }

    /// The lines that a symbol can share with code outside it.
    pub(super) fn shared_lines(&self) -> &[SharedLine] {
        &self.shared
    }

    /// Whether `line` holds more than one member of a `describe` block.
    pub(super) fn is_crowded(&self, line: usize) -> bool {
        self.crowded.contains(&line)
    }
}

#[cfg(not(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols",
    feature = "c-symbols",
    feature = "cpp-symbols",
    feature = "csharp-symbols",
    feature = "java-symbols",
    feature = "go-symbols"
)))]
impl Layout {
    pub(super) fn new(_: &crate::symbols::SourceFile, _: &[&Symbol]) -> Self {
        Self::default()
    }
}

#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols",
    feature = "c-symbols",
    feature = "cpp-symbols",
    feature = "csharp-symbols",
    feature = "java-symbols",
    feature = "go-symbols"
))]
mod syntax {
    use std::collections::{BTreeMap, BTreeSet};

    use ix_trace_rs::implements;
    use quire_code_extraction::tree_sitter::Node;

    use super::{Layout, Position, SharedLine};
    use crate::impact::files::{visit, with_tree};
    use crate::symbols::trace::is_file_symbol;
    use crate::symbols::{SourceFile, Symbol, SymbolKind};
    use crate::traceability::SourceLanguage;

    impl Layout {
        #[implements("FR-099-AC-2", "FR-099-AC-25")]
        pub(in crate::impact) fn new(file: &SourceFile, symbols: &[&Symbol]) -> Self {
            let blank = blank_lines(file);
            let registrations = registrations(symbols);
            let has_blocks = registrations.values().any(|is_suite| *is_suite);
            with_tree(file, |root| {
                let mut layout = Self {
                    blank: outside_text(root, blank),
                    shared: shared_lines(root),
                    ..Self::default()
                };
                if has_blocks {
                    read_blocks(root, &file.source, &registrations, &mut layout);
                }
                layout
            })
            .unwrap_or_default()
        }
    }

    /// The first byte of each blank line whose loss or addition cannot change what
    /// stands around it. A blank line ends a line continuation, and it parts a
    /// comment from the declaration that the comment tags.
    fn blank_lines(file: &SourceFile) -> BTreeMap<usize, usize> {
        let mut found = BTreeMap::new();
        let mut start = 0;
        let mut above = "";
        for (at, line) in file.source.split_inclusive('\n').enumerate() {
            let text = line.trim();
            let is_comment = above.starts_with("//")
                || above.ends_with("*/")
                || file.language == SourceLanguage::Python && above.starts_with('#');
            if text.is_empty() && !above.ends_with('\\') && !is_comment {
                found.insert(start, at + 1);
            }
            above = text;
            start += line.len();
        }
        found
    }

    /// The lines of `blank` that no string and no comment holds.
    fn outside_text(root: Node<'_>, mut blank: BTreeMap<usize, usize>) -> BTreeSet<usize> {
        visit(root, |node| {
            let is_text = node.kind().contains("string") || node.kind().contains("comment");
            if is_text {
                let inside: Vec<usize> =
                    blank.range(node.byte_range()).map(|(at, _)| *at).collect();
                for at in inside {
                    blank.remove(&at);
                }
            }
            !is_text
        });
        blank.into_values().collect()
    }

    /// The lines on which two members of one body meet. Comments, attributes and
    /// empty statements are no members: they belong to what they stand beside.
    fn shared_lines(root: Node<'_>) -> Vec<SharedLine> {
        let mut found = Vec::new();
        visit(root, |node| {
            if !matches!(
                node.kind(),
                "program"
                    | "source_file"
                    | "translation_unit"
                    | "statement_block"
                    | "declaration_list"
                    | "class_body"
                    | "field_declaration_list"
                    | "preproc_if"
                    | "preproc_ifdef"
                    | "preproc_elif"
                    | "preproc_elifdef"
                    | "preproc_else"
            ) {
                return true;
            }
            let mut lines: BTreeMap<usize, BTreeSet<Position>> = BTreeMap::new();
            let mut last: Option<Node<'_>> = None;
            let mut cursor = node.walk();
            for member in node.named_children(&mut cursor) {
                if member.kind().contains("comment")
                    || matches!(member.kind(), "attribute_item" | "empty_statement")
                {
                    continue;
                }
                let line = member.start_position().row + 1;
                if let Some(last) = last.filter(|last| end_line(*last) == line) {
                    let members = lines.entry(line).or_default();
                    members.extend([position(last), position(member)]);
                }
                last = Some(member);
            }
            // The file itself is in no symbol.
            let body = if node.id() == root.id() {
                (0, 0)
            } else {
                position(node)
            };
            found.extend(lines.into_iter().map(|(line, members)| SharedLine {
                line,
                body,
                members,
            }));
            true
        });
        found
    }

    /// The last line of `node`. The node of a preprocessor line ends with its line
    /// break, at the start of the next line.
    fn end_line(node: Node<'_>) -> usize {
        let end = node.end_position();
        if end.column == 0 && end.row > node.start_position().row {
            end.row
        } else {
            end.row + 1
        }
    }

    /// The position of each TypeScript test and `describe` block, and whether it is a
    /// block.
    fn registrations(symbols: &[&Symbol]) -> BTreeMap<Position, bool> {
        symbols
            .iter()
            .filter(|symbol| symbol.language == SourceLanguage::Typescript)
            .filter_map(|symbol| {
                let is_block = symbol.kind == SymbolKind::Container
                    && symbol.position.is_none()
                    && !is_file_symbol(symbol);
                (is_block || symbol.kind == SymbolKind::TestFunction)
                    .then_some(((symbol.line, symbol.column), is_block))
            })
            .collect()
    }

    /// Decide for each `describe` block whether it is closed. A block is closed when
    /// it stands directly in the file or in another block, and each member is a test
    /// that extraction read, a hook, a closed block, or a declaration. A call of
    /// anything else could register a test, and so could a loop.
    fn read_blocks(
        root: Node<'_>,
        source: &str,
        registrations: &BTreeMap<Position, bool>,
        layout: &mut Layout,
    ) {
        // Each block that may be closed, outer ones first, with the blocks in it.
        let mut candidates: Vec<(Position, Vec<Position>)> = Vec::new();
        let mut seen = BTreeSet::new();
        visit(root, |node| {
            if node.kind() != "call_expression" {
                return true;
            }
            // `describe.each(rows)(title, body)` is two calls in one place.
            let at = position(statement_of(node));
            if registrations.get(&at) != Some(&true) || !seen.insert(at) {
                return true;
            }
            let Some(body) = body_of(node) else {
                return true;
            };
            let mut inner = Vec::new();
            let mut is_plain = is_direct(statement_of(node), registrations);
            let mut last_row = body.start_position().row;
            let mut cursor = body.walk();
            for member in body.named_children(&mut cursor) {
                if member.kind() == "comment" {
                    continue;
                }
                if member.start_position().row == last_row {
                    layout.crowded.insert(last_row + 1);
                }
                last_row = member.end_position().row;
                let start = position(member);
                if registrations.get(&start) == Some(&true) {
                    inner.push(start);
                }
                is_plain &= is_known_member(member, source, registrations);
            }
            if body.end_position().row == last_row {
                layout.crowded.insert(last_row + 1);
            }
            if is_plain {
                candidates.push((at, inner));
            }
            true
        });
        for (at, inner) in candidates.into_iter().rev() {
            if inner.iter().all(|block| layout.closed.contains(block)) {
                layout.closed.insert(at);
            }
        }
    }

    fn position(node: Node<'_>) -> Position {
        let start = node.start_position();
        (start.row + 1, start.column + 1)
    }

    /// The statement that is only the call `node`, or the call itself.
    fn statement_of(node: Node<'_>) -> Node<'_> {
        node.parent()
            .filter(|parent| parent.kind() == "expression_statement")
            .unwrap_or(node)
    }

    /// The body of the function that the registration `call` gets as its last
    /// argument.
    fn body_of(call: Node<'_>) -> Option<Node<'_>> {
        let arguments = call.child_by_field_name("arguments")?;
        let last = arguments.named_child_count().checked_sub(1)?;
        let mut cursor = arguments.walk();
        let callback = arguments.named_children(&mut cursor).nth(last)?;
        matches!(callback.kind(), "arrow_function" | "function_expression")
            .then(|| callback.child_by_field_name("body"))
            .flatten()
            .filter(|body| body.kind() == "statement_block")
    }

    /// Whether `statement` stands in the file itself or directly in a chain of
    /// `describe` blocks. Any other code decides whether and where it runs.
    fn is_direct(mut statement: Node<'_>, registrations: &BTreeMap<Position, bool>) -> bool {
        loop {
            let Some(holder) = statement.parent() else {
                return false;
            };
            if holder.kind() == "program" {
                return true;
            }
            let block = (holder.kind() == "statement_block")
                .then(|| holder.parent()?.parent())
                .flatten()
                .filter(|arguments| arguments.kind() == "arguments")
                .and_then(|arguments| arguments.parent())
                .map(statement_of)
                .filter(|block| registrations.get(&position(*block)) == Some(&true));
            match block {
                Some(block) => statement = block,
                None => return false,
            }
        }
    }

    /// Whether `member` of a `describe` block registers nothing that extraction did
    /// not read.
    fn is_known_member(
        member: Node<'_>,
        source: &str,
        registrations: &BTreeMap<Position, bool>,
    ) -> bool {
        if !matches!(
            member.kind(),
            "empty_statement"
                | "expression_statement"
                | "lexical_declaration"
                | "variable_declaration"
                | "function_declaration"
                | "generator_function_declaration"
                | "interface_declaration"
                | "type_alias_declaration"
        ) {
            return false;
        }
        // The calls that make up the registration itself.
        let mut known = BTreeSet::new();
        let mut call = member.named_child(0).filter(|call| {
            member.kind() == "expression_statement"
                && call.kind() == "call_expression"
                && (registrations.contains_key(&position(member)) || is_hook(*call, source))
        });
        while let Some(node) = call {
            known.insert(node.id());
            call = match node.kind() {
                "member_expression" => node.child_by_field_name("object"),
                _ => node.child_by_field_name("function"),
            };
        }
        let mut is_known = true;
        visit(member, |node| match node.kind() {
            // What a function calls runs with a test or a hook, or by a call that is
            // seen itself.
            "arrow_function"
            | "function_expression"
            | "function_declaration"
            | "generator_function"
            | "generator_function_declaration"
            | "method_definition" => false,
            "call_expression" | "new_expression" => {
                is_known &= known.contains(&node.id());
                is_known
            }
            _ => is_known,
        });
        is_known
    }

    /// Whether `call` is `beforeEach(...)` or another hook, also as a member of `test`.
    fn is_hook(call: Node<'_>, source: &str) -> bool {
        let text = |node: Node<'_>| source.get(node.byte_range()).unwrap_or_default();
        let name = call
            .child_by_field_name("function")
            .and_then(|callee| match callee.kind() {
                "identifier" => Some(callee),
                "member_expression" => {
                    let object = callee.child_by_field_name("object")?;
                    matches!(text(object), "test" | "it")
                        .then(|| callee.child_by_field_name("property"))?
                }
                _ => None,
            });
        name.is_some_and(|name| {
            matches!(
                text(name),
                "beforeEach" | "afterEach" | "beforeAll" | "afterAll" | "before" | "after"
            )
        })
    }
}
