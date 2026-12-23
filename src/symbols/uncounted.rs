//! Tags on C and C++ functions that are no tests (FR-051-AC-87).
//!
//! The adapter decides from the text of one file whether Unity runs a function,
//! and leaves out every registration that does not show it: a runner in another
//! file, or one under a condition. The function then counts as production code
//! and its tag binds nothing. Only the binder knows which comment is a tag, so
//! the loss is found here.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::trace::SymbolGraph;
use super::{Symbol, SymbolKind};
use crate::traceability::SourceLanguage;

/// The reason token. The adapter uses it too, for a test macro that does not
/// count (FR-051-AC-69).
pub const UNCOUNTED_TEST: &str = "uncounted-test";

/// An id in a declared `verifies` form on a function that is no test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncountedTag {
    /// Repo-relative path.
    pub path: String,
    /// 1-based line of the comment that holds the id.
    pub line: usize,
    /// The id, as the declared form yields it.
    pub trace_id: String,
    /// Qualified name of the function.
    pub symbol: String,
    /// The language the function was read in.
    pub language: SourceLanguage,
}

impl UncountedTag {
    /// What was lost and what makes a function a test.
    pub fn message(&self) -> String {
        let rule = if self.language == SourceLanguage::Cpp {
            "Unity tests are read in C files only, and GoogleTest and CppUTest tests by \
             their macros"
        } else {
            "a C function is a test only where its own file includes unity.h and names it in \
             one RUN_TEST between UNITY_BEGIN() and UNITY_END() in `main`, outside any \
             conditional"
        };
        format!(
            "`{}` carries the trace id `{}` and counts as no test, so this tag backs nothing: \
             {rule}. Tests of other frameworks are not read",
            self.symbol, self.trace_id
        )
    }
}

/// Add the ids that `symbol`, which is no evidence symbol, carries in the
/// `verifies` forms of its language. `forms` holds each id with its form.
#[implements("FR-051-AC-87")]
pub(super) fn record(symbol: &Symbol, forms: Vec<(String, String)>, graph: &mut SymbolGraph) {
    if symbol.kind != SymbolKind::Function
        || !matches!(symbol.language, SourceLanguage::C | SourceLanguage::Cpp)
    {
        return;
    }
    let ids: BTreeSet<String> = forms.into_iter().map(|(id, _)| id).collect();
    graph
        .uncounted_tags
        .extend(ids.into_iter().map(|trace_id| UncountedTag {
            path: symbol.path.clone(),
            line: comment_line(symbol, &trace_id),
            trace_id,
            symbol: symbol.qualified_name.clone(),
            language: symbol.language,
        }));
}

/// The line of the comment above `symbol` that names `id` and no longer id.
fn comment_line(symbol: &Symbol, id: &str) -> usize {
    let names_id = |text: &str| {
        text.match_indices(id).any(|(at, _)| {
            !text[at + id.len()..].starts_with(|next: char| next == '-' || next.is_alphanumeric())
        })
    };
    symbol
        .tag_comments
        .iter()
        .find(|comment| names_id(&comment.text))
        .map_or(symbol.line, |comment| comment.line)
}
