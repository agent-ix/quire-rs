//! The test-runner filter of a selected test, in the terms of the runner of its
//! own language (FR-099-AC-15, FR-099-AC-21).

use ix_trace_rs::implements;
use serde::Serialize;

use super::go;
use super::suites::is_base_class;
use super::tree::Tree;
use crate::symbols::{Symbol, SymbolKind};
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
    /// The value of `--gtest_filter` of a GoogleTest program. For a parameterized
    /// or typed test it is a pattern, which can match further tests.
    GoogleTestName(String),
    /// The same for a disabled test, which runs only when the program also gets
    /// `--gtest_also_run_disabled_tests`.
    DisabledGoogleTestName(String),
    /// Command-line arguments of a CppUTest program, separated by spaces.
    CpputestArguments(String),
    /// The value of `--filter` of `dotnet test`. It can match further tests.
    DotnetTestFilter(String),
    /// `package.Class#method`, the value of `-Dtest` of Maven Surefire.
    JavaMethod(String),
    /// The arguments of `go test`, quoted for a shell.
    GoTest(String),
    /// No filter selects this test; only its whole file or program can be run.
    Inexpressible,
}

impl TestFilter {
    /// The filter text, or `None` when none can be expressed.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::RustTestName(text)
            | Self::PytestNodeId(text)
            | Self::TitlePattern(text)
            | Self::GoogleTestName(text)
            | Self::DisabledGoogleTestName(text)
            | Self::CpputestArguments(text)
            | Self::DotnetTestFilter(text)
            | Self::JavaMethod(text)
            | Self::GoTest(text) => Some(text),
            Self::Inexpressible => None,
        }
    }
}

/// The filter of the test `name` in `path`, and why a Go test has none.
#[implements("FR-099-AC-31")]
pub(super) fn test_filter(tree: &Tree, path: &str, name: &str) -> (TestFilter, Option<String>) {
    let mut tests = tree.named(path, name);
    let go_test =
        tests.find(|test| test.language == SourceLanguage::Go && test.kind.binds_trace_ids());
    match go_test.map(|test| go::test_arguments(tree, test)) {
        Some(Ok(arguments)) => (TestFilter::GoTest(arguments), None),
        Some(Err(reason)) => (TestFilter::Inexpressible, Some(reason)),
        None => (runner_filter(tree, path, name), None),
    }
}

/// The filter of a test in a language other than Go.
#[implements(
    "FR-099-AC-3",
    "FR-099-AC-15",
    "FR-099-AC-21",
    "FR-099-AC-27",
    "FR-099-AC-28"
)]
fn runner_filter(tree: &Tree, path: &str, name: &str) -> TestFilter {
    let mut tests = tree
        .named(path, name)
        .filter(|symbol| symbol.kind.binds_trace_ids())
        .peekable();
    match tests.peek().map(|symbol| symbol.language) {
        Some(SourceLanguage::Rust) => TestFilter::RustTestName(name.to_owned()),
        Some(SourceLanguage::Typescript) => {
            title_pattern(name).map_or(TestFilter::Inexpressible, TestFilter::TitlePattern)
        }
        // pytest does not collect a function that is nested in another one.
        Some(SourceLanguage::Python)
            if tests.any(|test| !tree.symbols(path).iter().any(|other| nests(other, test))) =>
        {
            TestFilter::PytestNodeId(format!("{path}::{}", name.replace('.', "::")))
        }
        Some(SourceLanguage::Cpp) => tests
            .find_map(|test| cpp_filter(tree, test))
            .unwrap_or(TestFilter::Inexpressible),
        Some(SourceLanguage::Csharp) => tests
            .find_map(|test| csharp_filter(tree, test))
            .unwrap_or(TestFilter::Inexpressible),
        Some(SourceLanguage::Java) => tests
            .find_map(|test| java_filter(tree, test))
            .unwrap_or(TestFilter::Inexpressible),
        _ => TestFilter::Inexpressible,
    }
}

/// The filter of a C# test. The full name joins nested classes with `+`, so it is
/// matched by its last class. It does not start with that class and the method
/// where another class runs the test or the fixture takes arguments, so only the
/// method is matched there. That of a generic class holds its number of type
/// parameters, and that of an explicit implementation is written otherwise.
fn csharp_filter(tree: &Tree, test: &Symbol) -> Option<TestFilter> {
    let container = test.container.as_deref()?;
    let class = container.rsplit('.').next()?;
    let method = test.qualified_name.strip_prefix(container)?;
    if method.matches('.').count() != 1 {
        return None;
    }
    let holders: Vec<&Symbol> = tree.named(&test.path, container).collect();
    let is_renamed = holders
        .iter()
        .any(|holder| has_fixture_arguments(holder) || is_base_class(tree, holder));
    let is_generic = holders.iter().any(|holder| {
        let head = tree.declaration(holder).split(['{', ';', ':']).next();
        let after = head.and_then(|head| head.split_once(class));
        after.is_some_and(|(_, rest)| rest.trim_start().starts_with('<'))
    });
    let name = match (is_renamed, is_generic) {
        (true, _) => method.to_owned(),
        (false, false) => format!("{class}{method}"),
        (false, true) => return None,
    };
    Some(TestFilter::DotnetTestFilter(format!(
        "FullyQualifiedName~{name}"
    )))
}

/// Whether NUnit puts arguments of the fixture into the names of its tests.
fn has_fixture_arguments(class: &Symbol) -> bool {
    class.attributes.iter().any(|attribute| {
        let Some((name, arguments)) = attribute.text.split_once('(') else {
            return false;
        };
        let name = name
            .trim_end()
            .rsplit(['.', ':'])
            .next()
            .unwrap_or_default();
        let name = name.strip_suffix("Attribute").unwrap_or(name);
        matches!(name, "TestFixture" | "TestFixtureSource")
            && !arguments.trim_start().starts_with(')')
    })
}

/// The filter of a Java test, with the binary name of its class: `$` joins nested
/// classes. A test in an abstract class or an interface, also in a class nested in
/// one, runs only in the classes based on that type, so no filter names it.
fn java_filter(tree: &Tree, test: &Symbol) -> Option<TestFilter> {
    let holder_of = |symbol: &Symbol| {
        let mut holders = tree.named(&test.path, symbol.container.as_deref()?);
        holders.find(|holder| holder.kind == SymbolKind::Container)
    };
    let class = holder_of(test)?;
    let (_, method) = test.qualified_name.rsplit_once('.')?;
    let is_inherited = |class: &Symbol| {
        tree.declaration(class)
            .split_whitespace()
            .take_while(|word| !matches!(*word, "class" | "record" | "enum"))
            .any(|word| matches!(word, "abstract" | "interface"))
    };
    let mut nested = String::new();
    let mut at = class;
    loop {
        if is_inherited(at) {
            return None;
        }
        if at.container.is_none() {
            break;
        }
        let (_, name) = at.qualified_name.rsplit_once('.')?;
        nested = format!("${name}{nested}");
        at = holder_of(at)?;
    }
    let outer = &at.qualified_name;
    Some(TestFilter::JavaMethod(format!("{outer}{nested}#{method}")))
}

/// The filter of a GoogleTest or CppUTest test, read off the macro that declares
/// it. GoogleTest puts a parameterized name between an optional prefix and an
/// index, and the index of a type after the suite.
fn cpp_filter(tree: &Tree, test: &Symbol) -> Option<TestFilter> {
    let source = tree.extraction.source_of(&test.path)?;
    let (suite, name) = test.qualified_name.split_once('.')?;
    let macro_name = tree
        .declaration(test)
        .split(|c: char| c != '_' && !c.is_ascii_alphanumeric())
        .next()?;
    let pattern = match macro_name {
        "IGNORE_TEST" => {
            return Some(TestFilter::CpputestArguments(format!(
                "-ri -sg {suite} -sn {name}"
            )))
        }
        // Extraction counts a `TEST` only in a file that includes exactly one of the
        // two frameworks.
        "TEST" if source.contains("CppUTest/TestHarness.h") => {
            return Some(TestFilter::CpputestArguments(format!(
                "-sg {suite} -sn {name}"
            )))
        }
        "TEST" | "TEST_F" => format!("{suite}.{name}"),
        "TEST_P" => format!("*{suite}.{name}/*"),
        "TYPED_TEST" => format!("{suite}/*.{name}"),
        "TYPED_TEST_P" => format!("*{suite}/*.{name}"),
        _ => return None,
    };
    Some(if test.ignored {
        TestFilter::DisabledGoogleTestName(pattern)
    } else {
        TestFilter::GoogleTestName(pattern)
    })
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
