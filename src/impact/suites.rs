//! Which symbols are shared test code, and which tests run them (FR-099-AC-22,
//! FR-099-AC-24).

use std::cmp::Reverse;
use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::files::is_c_family;
use super::tree::Tree;
use crate::symbols::trace::is_file_symbol;
use crate::symbols::{Symbol, SymbolKind};
use crate::traceability::SourceLanguage;

/// A test, as its path and qualified name.
pub(super) type TestKey<'a> = (&'a str, &'a str);

/// Which symbols of one file hold which others. Symbols are named by their
/// position in the list that [`Self::new`] got.
pub(super) struct Nesting {
    /// The innermost symbol that holds each symbol.
    parent: Vec<Option<usize>>,
    is_suite: Vec<bool>,
    in_test_code: Vec<bool>,
}

impl Nesting {
    pub(super) fn new(symbols: &[&Symbol]) -> Self {
        let is_test = |at: usize| symbols[at].kind == SymbolKind::TestFunction;
        let mut order: Vec<usize> = (0..symbols.len())
            .filter(|at| !is_file_symbol(symbols[*at]))
            .collect();
        order.sort_by_key(|at| {
            let symbol = symbols[*at];
            (symbol.line, symbol.column, Reverse(symbol.end_line))
        });
        let mut parent = vec![None; symbols.len()];
        let mut open: Vec<usize> = Vec::new();
        for &at in &order {
            while open
                .last()
                .is_some_and(|outer| !encloses(symbols[*outer], symbols[at]))
            {
                open.pop();
            }
            parent[at] = open.last().copied();
            open.push(at);
        }

        // A C++ test names its fixture or group: `<suite>.<name>`.
        let groups: BTreeSet<&str> = symbols
            .iter()
            .filter(|symbol| {
                symbol.language == SourceLanguage::Cpp && symbol.kind == SymbolKind::TestFunction
            })
            .filter_map(|test| test.qualified_name.split_once('.'))
            .map(|(suite, _)| suite)
            .collect();
        let mut is_suite: Vec<bool> = symbols
            .iter()
            .map(|symbol| {
                symbol.kind == SymbolKind::Container
                    && !is_file_symbol(symbol)
                    && match symbol.language {
                        SourceLanguage::Cpp => groups.contains(symbol.bare_name()),
                        // A `describe` block, unlike a class, admits no decorator.
                        SourceLanguage::Typescript => symbol.position.is_none(),
                        _ => false,
                    }
            })
            .collect();
        for &at in order.iter().filter(|at| is_test(**at)) {
            let mut outer = parent[at];
            while let Some(holder) = outer {
                let symbol = symbols[holder];
                if symbol.kind == SymbolKind::Container && symbol.language != SourceLanguage::Cpp {
                    is_suite[holder] = true;
                }
                outer = parent[holder];
            }
        }
        let mut in_test_code = vec![false; symbols.len()];
        for &at in &order {
            in_test_code[at] =
                parent[at].is_some_and(|p| in_test_code[p] || is_suite[p] || is_test(p));
        }
        Self {
            parent,
            is_suite,
            in_test_code,
        }
    }

    /// Whether `at` is a `describe` block, a class that holds tests, a GoogleTest
    /// fixture or a CppUTest group.
    pub(super) fn is_suite(&self, at: usize) -> bool {
        self.is_suite[at]
    }

    /// Whether `at` stands in a test or a suite.
    pub(super) fn is_in_test_code(&self, at: usize) -> bool {
        self.in_test_code[at]
    }

    /// Whether `outer` holds `inner`, directly or not.
    pub(super) fn holds(&self, outer: usize, inner: usize) -> bool {
        std::iter::successors(self.parent[inner], |at| self.parent[*at]).any(|at| at == outer)
    }
}

/// Whether the span of `outer` holds the declaration of `inner`.
fn encloses(outer: &Symbol, inner: &Symbol) -> bool {
    (outer.line, outer.column) < (inner.line, inner.column) && inner.end_line <= outer.end_line
}

/// The tests that run code of the suite `at` in `path`: its own, and those of
/// every suite that names it as a base class.
#[implements("FR-099-AC-22")]
pub(super) fn tests_of_suite<'a>(
    tree: &Tree<'a>,
    path: &'a str,
    nesting: &Nesting,
    at: usize,
) -> BTreeSet<TestKey<'a>> {
    let suite = tree.symbols(path)[at];
    let mut tests = own_tests(tree, path, nesting, at);
    if !matches!(suite.language, SourceLanguage::Cpp | SourceLanguage::Python) {
        return tests;
    }
    let mut known = BTreeSet::from([(path, at)]);
    let mut bases = vec![suite.bare_name()];
    while let Some(base) = bases.pop() {
        let holders = tree
            .read_files()
            .filter(|(file, _)| file.language == suite.language && file.source.contains(base));
        for (file, parts) in holders {
            let derived: Vec<usize> = (0..parts.symbols.len())
                .filter(|other| has_base(&file.source, parts.symbols[*other], base))
                .filter(|other| known.insert((file.path.as_str(), *other)))
                .collect();
            if derived.is_empty() {
                continue;
            }
            let nesting = Nesting::new(&parts.symbols);
            for other in derived {
                tests.extend(own_tests(tree, &file.path, &nesting, other));
                bases.push(parts.symbols[other].bare_name());
            }
        }
    }
    tests
}

fn own_tests<'a>(
    tree: &Tree<'a>,
    path: &'a str,
    nesting: &Nesting,
    at: usize,
) -> BTreeSet<TestKey<'a>> {
    let symbols = tree.symbols(path);
    let suite = symbols[at];
    symbols
        .iter()
        .enumerate()
        .filter(|(_, test)| test.kind == SymbolKind::TestFunction)
        .filter(|(inner, test)| match suite.language {
            SourceLanguage::Cpp => test
                .qualified_name
                .split_once('.')
                .is_some_and(|(name, _)| name == suite.bare_name()),
            _ => nesting.holds(at, *inner),
        })
        .map(|(_, test)| (path, test.qualified_name.as_str()))
        .collect()
}

/// Whether the head of the class `symbol` names `base` after its own name.
fn has_base(source: &str, symbol: &Symbol, base: &str) -> bool {
    if symbol.kind != SymbolKind::Container || is_file_symbol(symbol) {
        return false;
    }
    let ends: &[char] = match symbol.language {
        SourceLanguage::Cpp => &['{'],
        _ => &[')', ':'],
    };
    declaration(source, symbol)
        .split(ends)
        .next()
        .and_then(|head| head.split_once(symbol.bare_name()))
        .is_some_and(|(_, bases)| {
            bases
                .split(|c: char| c != '_' && !c.is_alphanumeric())
                .any(|word| word == base)
        })
}

/// `source` from the declaration of `symbol` on.
pub(super) fn declaration<'s>(source: &'s str, symbol: &Symbol) -> &'s str {
    let line: usize = source
        .split_inclusive('\n')
        .take(symbol.line.saturating_sub(1))
        .map(str::len)
        .sum();
    source
        .get(line + symbol.column.saturating_sub(1)..)
        .unwrap_or_default()
}

/// The tests that run together with the Unity hook `symbol`, or `None` when it is
/// not one: `main`, `setUp` or `tearDown` of a file with Unity tests, or a
/// function that registers tests.
#[implements("FR-099-AC-18", "FR-099-AC-24")]
pub(super) fn tests_of_hook<'a>(tree: &Tree<'a>, symbol: &Symbol) -> Option<BTreeSet<TestKey<'a>>> {
    if !is_c_family(symbol.language) || symbol.kind != SymbolKind::Function {
        return None;
    }
    let is_named = matches!(
        symbol.qualified_name.as_str(),
        "main" | "setUp" | "tearDown"
    );
    let registers = tree.runners.iter().any(|runner| {
        runner.path == symbol.path
            && runner
                .lines
                .iter()
                .any(|line| (symbol.line..=symbol.end_line).contains(line))
    });
    if !is_named && !registers {
        return None;
    }
    let of_file =
        tree.symbols(&symbol.path).iter().copied().filter(|test| {
            test.kind == SymbolKind::TestFunction && test.language == SourceLanguage::C
        });
    let registered = tree.runners.iter().filter(|runner| {
        runner.path == symbol.path || runner.tests.iter().any(|(path, _)| *path == symbol.path)
    });
    let tests: BTreeSet<TestKey> = of_file
        .map(|test| (test.path.as_str(), test.qualified_name.as_str()))
        .chain(
            registered
                .flat_map(|runner| &runner.tests)
                .map(|(path, name)| (path.as_str(), name.as_str())),
        )
        .collect();
    (!tests.is_empty()).then_some(tests)
}
