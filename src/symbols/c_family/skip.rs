//! Tests that skip themselves (FR-051-AC-88).

use ix_trace_rs::implements;
use quire_code_extraction::tree_sitter::Node;

use super::{call_name, Includes};

/// The calls that end a Unity test as ignored.
pub(super) const UNITY: &[&str] = &["TEST_IGNORE", "TEST_IGNORE_MESSAGE"];
/// The call that ends a GoogleTest test as skipped.
pub(super) const GOOGLE_TEST: &[&str] = &["GTEST_SKIP"];

/// Whether the body of `definition` begins with one of the calls `skips`, so
/// the test never checks anything.
///
/// Only the first statement counts. Any later one, and any one inside another
/// statement or a preprocessor conditional, can depend on something.
#[implements("FR-051-AC-88")]
pub(super) fn opens_with(
    skips: &[&str],
    definition: Node<'_>,
    source: &str,
    includes: &Includes,
) -> bool {
    let Some(body) = definition.child_by_field_name("body") else {
        return false;
    };
    let mut cursor = body.walk();
    let first = body
        .named_children(&mut cursor)
        .find(|statement| statement.kind() != "comment")
        .filter(|statement| statement.kind() == "expression_statement");
    let mut expression = first.and_then(|statement| statement.named_child(0));
    // `GTEST_SKIP() << "why" << 7` nests to the left.
    while let Some(chain) = expression.filter(|node| node.kind() == "binary_expression") {
        expression = chain.child_by_field_name("left");
    }
    expression
        .filter(|node| node.kind() == "call_expression")
        .and_then(|call| call_name(call, source))
        .is_some_and(|name| skips.contains(&name) && !includes.redefined.contains(name))
}
