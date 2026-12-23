//! The test-runner filter of a selected test, in the terms of the runner of its
//! own language (FR-099-AC-15).

use ix_trace_rs::implements;
use serde::Serialize;

use crate::symbols::{Symbol, SymbolExtraction, SymbolKind};
use crate::traceability::SourceLanguage;

/// Matches any text, line breaks included, in a JavaScript regular expression.
const WILDCARD: &str = r"[\s\S]*";

/// How to run one selected test.
///
/// Serialized as two members of the test's row: `filter_kind`, and `filter`
/// where there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "filter_kind", content = "filter", rename_all = "snake_case")]
pub enum TestFilter {
    /// Substring filter of the Rust test runner.
    RustTestName(String),
    /// pytest node id, relative to the repository root.
    PytestNodeId(String),
    /// Regular expression for the test-name option (`-t`) of vitest and jest, to
    /// be used with the path of the test. It can match further tests.
    TitlePattern(String),
    /// `<suite>.<name>`, the value of `--gtest_filter` of a GoogleTest program.
    GoogleTestName(String),
    /// No filter selects this test; only its whole file can be run.
    Inexpressible,
}

impl TestFilter {
    /// The filter text, or `None` when none can be expressed.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::RustTestName(text)
            | Self::PytestNodeId(text)
            | Self::TitlePattern(text)
            | Self::GoogleTestName(text) => Some(text),
            Self::Inexpressible => None,
        }
    }
}

/// The filter of the test `name` in `path`.
#[implements("FR-099-AC-3", "FR-099-AC-15", "FR-099-AC-21")]
pub(super) fn test_filter(extraction: &SymbolExtraction, path: &str, name: &str) -> TestFilter {
    let in_file: Vec<&Symbol> = extraction
        .symbols
        .iter()
        .filter(|symbol| symbol.path == path)
        .collect();
    let mut declarations = in_file
        .iter()
        .filter(|symbol| symbol.kind.binds_trace_ids() && symbol.qualified_name == name)
        .peekable();
    match declarations.peek().map(|symbol| symbol.language) {
        Some(SourceLanguage::Rust) => TestFilter::RustTestName(name.to_owned()),
        Some(SourceLanguage::Typescript) => {
            title_pattern(name).map_or(TestFilter::Inexpressible, TestFilter::TitlePattern)
        }
        // pytest does not collect a function that is nested in another one.
        Some(SourceLanguage::Python)
            if declarations.any(|test| !in_file.iter().any(|other| nests(other, test))) =>
        {
            TestFilter::PytestNodeId(format!("{path}::{}", name.replace('.', "::")))
        }
        Some(SourceLanguage::Cpp)
            if declarations.any(|test| is_plain_google_test(extraction, test)) =>
        {
            TestFilter::GoogleTestName(name.to_owned())
        }
        _ => TestFilter::Inexpressible,
    }
}

/// Whether `test` is a GoogleTest `TEST` or `TEST_F` that runs by its name. The
/// runtime names of the other GoogleTest macros are made by code elsewhere, and
/// CppUTest, which has a `TEST` too, takes another option.
fn is_plain_google_test(extraction: &SymbolExtraction, test: &Symbol) -> bool {
    let Some(source) = extraction.source_of(&test.path) else {
        return false;
    };
    let macro_name = source
        .lines()
        .nth(test.line.saturating_sub(1))
        .and_then(|line| line.get(test.column.saturating_sub(1)..))
        .map(|text| {
            text.split(|c: char| c != '_' && !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or_default()
        });
    !test.ignored
        && match macro_name {
            Some("TEST_F") => true,
            // Extraction counts a `TEST` only in a file that includes exactly one
            // of the two frameworks.
            Some("TEST") => !source.contains("CppUTest/TestHarness.h"),
            _ => false,
        }
}

/// Whether the function `outer` holds the declaration of `inner`.
fn nests(outer: &Symbol, inner: &Symbol) -> bool {
    matches!(outer.kind, SymbolKind::Function | SymbolKind::TestFunction)
        && (outer.line, outer.column) < (inner.line, inner.column)
        && inner.end_line <= outer.end_line
}

/// A regular expression that matches every name the test registered under `title`
/// can have when it runs, or `None` when the title has no fixed text.
///
/// `title` is the source text between the quotes. Its parts that a runner or a
/// template literal computes become wildcards, so the pattern is never narrower
/// than the test.
fn title_pattern(title: &str) -> Option<String> {
    let mut pattern = String::new();
    let mut fixed = false;
    let mut rest = title;
    while let Some(first) = rest.chars().next() {
        let after = &rest[first.len_utf8()..];
        let computed = match first {
            '\\' => match after.chars().next() {
                Some(quoted @ ('\'' | '"' | '`' | '\\' | '$')) => {
                    push_literal(&mut pattern, quoted);
                    fixed |= quoted.is_alphanumeric();
                    rest = &after[quoted.len_utf8()..];
                    continue;
                }
                Some('n' | 'r' | 't') => Some(&after[1..]),
                _ => Some(""),
            },
            '$' => after_interpolation(after),
            '%' => after_format(after),
            _ => None,
        };
        if let Some(remaining) = computed {
            if !pattern.ends_with(WILDCARD) {
                pattern.push_str(WILDCARD);
            }
            rest = remaining;
        } else {
            push_literal(&mut pattern, first);
            fixed |= first.is_alphanumeric();
            rest = after;
        }
    }
    fixed.then_some(pattern)
}

fn push_literal(pattern: &mut String, character: char) {
    if r"\^$.*+?()[]{}|".contains(character) {
        pattern.push('\\');
    }
    pattern.push(character);
}

/// What follows `${...}`, `$name`, `$name.member` or `$#`, given the text after
/// the `$`; `None` for a plain `$`. An expression that holds braces or quotes
/// takes the rest of the title with it.
fn after_interpolation(after: &str) -> Option<&str> {
    if let Some(expression) = after.strip_prefix('{') {
        let end = expression.find(['}', '{', '"', '\'', '`']);
        return Some(
            end.and_then(|at| expression[at..].strip_prefix('}'))
                .unwrap_or(""),
        );
    }
    if let Some(remaining) = after.strip_prefix('#') {
        return Some(remaining);
    }
    let name = after.trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.'));
    (name.len() < after.len()).then_some(name)
}

/// What follows a printf-style placeholder such as `%s`, `%#` or `%.2f`, given
/// the text after the `%`; `None` for a plain `%`.
fn after_format(after: &str) -> Option<&str> {
    let conversion = after.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    conversion.strip_prefix(|c: char| c.is_ascii_alphabetic() || matches!(c, '#' | '$' | '%'))
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::title_pattern;

    #[trace("FR-099-AC-15")]
    #[test]
    fn title_pattern_escapes_fixed_text_and_widens_computed_parts() {
        let cases = [
            ("rejects an order", Some("rejects an order")),
            ("adds (a+b)? [x]", Some(r"adds \(a\+b\)\? \[x\]")),
            ("adds %i to %.2f", Some(r"adds [\s\S]* to [\s\S]*")),
            ("reads $user.name now", Some(r"reads [\s\S]* now")),
            ("reads ${user} now", Some(r"reads [\s\S]* now")),
            ("reads ${f({ a: 1 })} now", Some(r"reads [\s\S]*")),
            (r"it\'s fine", Some("it's fine")),
            (r"a\u0041b", Some(r"a[\s\S]*")),
            ("100% sure, costs $", Some(r"100% sure, costs \$")),
            ("%s", None),
            ("${name}", None),
        ];
        for (title, expected) in cases {
            assert_eq!(title_pattern(title).as_deref(), expected, "{title}");
        }
    }
}
