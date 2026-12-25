//! Shell source adapter (FR-051 shell adapter, CR-213, PLAT-362).
//!
//! Parses a `.sh` file with the `tree-sitter-bash` grammar through the
//! dependency-boundary crate `quire-code-extraction` (the `shell-symbols`
//! feature forwards to `quire-code-parse`'s `bash` feature), and reads every
//! symbol, span and comment from the tree's nodes — never from line text. It
//! never executes or sources the script it reads (FR-051-CON-1).
//!
//! Two kinds of symbol, both read without consulting module data so the
//! candidate population is the same with or without a module (AC-23):
//!
//! - a [`SymbolKind::Function`] for every `function_definition` node outside a
//!   command substitution (`$( )`, backticks: a subshell's function is not a
//!   global one, and FR-051-AC-36 lists them as decoys), whatever its
//!   spelling. Shell functions are global, so the qualified name is the
//!   function's own name even when the definition sits inside another
//!   function's body; the enclosing function is only its `container`.
//! - one [`SymbolKind::EntryPoint`] per file, named `entry_point` and spanning
//!   the whole file (the Rust `fuzz_target` precedent). Whether it may bind is
//!   the binding stage's question (`entry_paths`), not this file's.
//!
//! **The tag channel is the comment node.** Shell has no attribute syntax, so
//! each symbol carries the `#` comment nodes of its channel in
//! [`RawSymbol::tag_comments`] (AC-40): the contiguous own-line comment block
//! immediately above a function (a blank line ends it), and the first run of
//! consecutive own-line comments of the file's header — before the first
//! command, after any `#!` line and blank lines — for the entry point. A `#`
//! inside a string, a heredoc, `$#`, `${#x}`, `${x#pat}` or a word is never a
//! comment node, so none of them is ever a tag (AC-41).

use std::rc::Rc;

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;
use quire_code_extraction::{parse_file, Language};

use super::descent::{descend, too_many_scopes, Below, MAX_SCOPES};
use super::{steps, RawSymbol, SourceAttribute, SymbolKind};

/// What one `.sh` file yields.
pub(crate) struct Parsed {
    pub symbols: Vec<RawSymbol>,
    /// Every comment node of the file, in source order (AC-41, AC-44).
    pub comments: Vec<SourceAttribute>,
}

/// A comment node and whether it is the first thing on its line.
struct Comment {
    attribute: SourceAttribute,
    own_line: bool,
}

struct Function {
    name: String,
    line: usize,
    column: usize,
    end_line: usize,
    container: Option<String>,
}

#[implements("FR-051-AC-45")]
pub(crate) fn parse(source: &str) -> Result<Parsed, String> {
    let parsed =
        parse_file(Language::Bash, "<source>", source).map_err(|e| format!("parse: {e}"))?;
    // The grammar yields a tree for every input; a file is unparseable only
    // where the tree carries an error over its declaration structure, and the
    // diagnostic names the line the error sits at (FR-051-AC-45).
    if let Some(diagnostic) = parsed.diagnostic() {
        if !is_here_string_grammar_error(source, parsed.root_node(), diagnostic) {
            return Err(format!(
                "line {}: unresolvable declaration structure (column {})",
                diagnostic.line(),
                diagnostic.column()
            ));
        }
    }
    let root = parsed.root_node();
    let line_starts = line_starts(source);

    let mut functions: Vec<Function> = Vec::new();
    let mut comments: Vec<Comment> = Vec::new();
    walk(root, source, &line_starts, &mut functions, &mut comments)?;

    let line_count = source.lines().count().max(1);
    let header = header_comments(root, &comments);
    let mut symbols = vec![RawSymbol {
        attributes: Vec::new(),
        position: None,
        qualified_name: "entry_point".to_string(),
        kind: SymbolKind::EntryPoint,
        line: 1,
        column: 1,
        leading_line: 1,
        end_line: line_count,
        container: None,
        tag_comments: header,
        body_calls: Vec::new(),
        ignored: false,
        gated: false,
    }];
    for function in functions {
        let block = block_above(&comments, function.line);
        symbols.push(RawSymbol {
            attributes: Vec::new(),
            position: None,
            qualified_name: function.name,
            kind: SymbolKind::Function,
            line: function.line,
            column: function.column,
            leading_line: block.first().map_or(function.line, |c| c.line),
            end_line: function.end_line,
            container: function.container,
            tag_comments: block,
            body_calls: Vec::new(),
            ignored: false,
            gated: false,
        });
    }
    Ok(Parsed {
        symbols,
        comments: comments.into_iter().map(|c| c.attribute).collect(),
    })
}

/// tree-sitter-bash reports the `<<<` operator as an error node when it follows
/// another redirect, even though it parses the here-string target as a redirect.
fn is_here_string_grammar_error(
    source: &str,
    root: Node<'_>,
    diagnostic: quire_code_extraction::Diagnostic<'_>,
) -> bool {
    let Some(line_index) = diagnostic
        .line()
        .checked_sub(1)
        .and_then(|line| usize::try_from(line).ok())
    else {
        return false;
    };
    let Some(line) = source.lines().nth(line_index) else {
        return false;
    };
    let Ok(column) = usize::try_from(diagnostic.column()) else {
        return false;
    };
    if !line
        .get(column..)
        .is_some_and(|rest| rest.starts_with("<<<"))
    {
        return false;
    }

    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let start = node.start_position();
        if node.is_error() && start.row == line_index && start.column == column {
            let mut next = cursor.clone();
            if next.goto_next_sibling() && next.node().kind() == "file_redirect" {
                return true;
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return false;
            }
        }
    }
}

/// Byte offset of every line start.
fn line_starts(source: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(source.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

/// Where a node stands.
#[derive(Clone, Default)]
struct Here {
    /// The innermost function around it.
    function: Option<Rc<str>>,
    /// The number of functions around it.
    depth: usize,
    /// Inside a command substitution (`$( )` or backticks).
    substituted: bool,
}

/// Collect the functions and comments below `root`, in source order.
#[implements("FR-051-AC-75")]
fn walk(
    root: Node<'_>,
    source: &str,
    line_starts: &[usize],
    functions: &mut Vec<Function>,
    comments: &mut Vec<Comment>,
) -> Result<(), String> {
    let mut outcome = Ok(());
    descend(root, Here::default(), |place, here| {
        let node = place.node();
        let mut inside = here.clone();
        match node.kind() {
            "comment" => {
                let start = node.start_position();
                let text = source[node.byte_range()].trim_end_matches('\r');
                let before = &source[line_starts[start.row]..node.start_byte()];
                comments.push(Comment {
                    attribute: SourceAttribute {
                        text: text.to_string(),
                        line: start.row + 1,
                    },
                    own_line: before.trim().is_empty(),
                });
            }
            "command_substitution" => inside.substituted = true,
            // A definition inside a command substitution lives in a subshell and
            // is not a global function; FR-051-AC-36 lists the substitution among
            // the places a definition-shaped line mints nothing.
            "function_definition" if !here.substituted => {
                if let Some(name) = node
                    .child_by_field_name("name")
                    .map(|n| source[n.byte_range()].to_string())
                {
                    if here.depth == MAX_SCOPES {
                        outcome = Err(too_many_scopes(node));
                        return Below::Stop;
                    }
                    let start = node.start_position();
                    let end = node.end_position();
                    // A node ending at column 0 ends on the previous line.
                    let end_line = if end.column == 0 && end.row > start.row {
                        end.row
                    } else {
                        end.row + 1
                    };
                    inside.function = Some(Rc::from(name.as_str()));
                    inside.depth += 1;
                    functions.push(Function {
                        container: here.function.as_deref().map(str::to_owned),
                        name,
                        line: start.row + 1,
                        column: start.column + 1,
                        end_line,
                    });
                }
            }
            _ => {}
        }
        Below::All(inside)
    });
    outcome
}

/// The contiguous own-line comment lines ending on the line just above `line`.
#[implements("FR-051-AC-112")]
fn block_above(comments: &[Comment], line: usize) -> Vec<SourceAttribute> {
    let mut block: Vec<SourceAttribute> = Vec::new();
    let mut expected = line.saturating_sub(1);
    // Comments are in source order, so the block is the run just before `line`.
    let end = comments.partition_point(|comment| comment.attribute.line < line);
    for comment in comments[..end].iter().rev() {
        steps::count(1);
        if !comment.own_line || comment.attribute.line != expected {
            break;
        }
        block.push(comment.attribute.clone());
        expected -= 1;
    }
    block.reverse();
    block
}

/// The file's header block: the first run of consecutive own-line comments
/// that precedes the first command, skipping a `#!` line (AC-40).
fn header_comments(root: Node<'_>, comments: &[Comment]) -> Vec<SourceAttribute> {
    let mut cursor = root.walk();
    let first_command_line = root
        .named_children(&mut cursor)
        .find(|n| n.kind() != "comment")
        .map_or(usize::MAX, |n| n.start_position().row + 1);
    let mut run: Vec<SourceAttribute> = Vec::new();
    for comment in comments {
        let attribute = &comment.attribute;
        if attribute.line >= first_command_line {
            break;
        }
        if !comment.own_line || (attribute.line == 1 && attribute.text.starts_with("#!")) {
            continue;
        }
        match run.last() {
            Some(last) if last.line + 1 != attribute.line => break,
            _ => run.push(attribute.clone()),
        }
    }
    run
}
