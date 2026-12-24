//! Which symbols are shared test code, and which tests run them (FR-099-AC-25,
//! FR-099-AC-24).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::files::is_c_family;
use super::tree::{FileParts, Tree};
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
                let is_namespace =
                    symbol.language == SourceLanguage::Csharp && symbol.position.is_none();
                if symbol.kind == SymbolKind::Container
                    && symbol.language != SourceLanguage::Cpp
                    && !is_namespace
                {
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

    /// The innermost suite that holds `at`.
    pub(super) fn suite_of(&self, at: usize) -> Option<usize> {
        std::iter::successors(self.parent[at], |at| self.parent[*at]).find(|at| self.is_suite[*at])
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

/// Which classes of one revision extend which others, read once.
#[derive(Default)]
pub(super) struct Classes<'a> {
    /// The C++, C#, Java and Python classes whose head names each word after their own name, as
    /// path and position in the symbols of the file.
    by_base: BTreeMap<&'a str, Vec<(&'a str, usize)>>,
    /// The Python test classes that something besides their declaration names, and
    /// the words that a C# `using` alias stands for.
    named: BTreeSet<&'a str>,
}

impl<'a> Classes<'a> {
    pub(super) fn new(files: &BTreeMap<&'a str, FileParts<'a>>) -> Self {
        let mut classes = Self::default();
        // The Python test classes, with the number of their declarations.
        let mut unnamed: BTreeMap<&str, usize> = BTreeMap::new();
        let read = || {
            files
                .values()
                .filter_map(|parts| Some((parts.file?, parts)))
                .filter(|(file, _)| {
                    matches!(
                        file.language,
                        SourceLanguage::Cpp
                            | SourceLanguage::Csharp
                            | SourceLanguage::Java
                            | SourceLanguage::Python
                    )
                })
        };
        for (file, parts) in read() {
            for (at, symbol) in parts.symbols.iter().enumerate() {
                if symbol.kind != SymbolKind::Container || is_file_symbol(symbol) {
                    continue;
                }
                for base in words(bases(parts.declaration(symbol), symbol)) {
                    let place = (file.path.as_str(), at);
                    classes.by_base.entry(base).or_default().push(place);
                }
                if symbol.language == SourceLanguage::Python {
                    *unnamed.entry(symbol.bare_name()).or_default() += 1;
                }
            }
        }
        for (file, _) in read().filter(|(file, _)| file.language == SourceLanguage::Csharp) {
            classes
                .named
                .extend(file.source.lines().filter_map(alias_target).flat_map(words));
        }
        for (file, _) in read().filter(|(file, _)| file.language == SourceLanguage::Python) {
            for word in words(&file.source) {
                if let Some(left) = unnamed.get_mut(word) {
                    if *left == 0 {
                        classes.named.insert(word);
                    }
                    *left = left.saturating_sub(1);
                }
            }
        }
        classes
    }

    /// Whether another class can run the tests of the Python class `name`: something
    /// names it, under an alias too.
    pub(super) fn is_named(&self, name: &str) -> bool {
        self.named.contains(name)
    }

    pub(super) fn extending(&self, base: &str) -> &[(&'a str, usize)] {
        self.by_base
            .get(base)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

/// What the C# line `using A = B;` gives the alias `A`.
fn alias_target(line: &str) -> Option<&str> {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let line = line.strip_prefix("global ").unwrap_or(line);
    let (alias, target) = line.strip_prefix("using ")?.split_once('=')?;
    (!alias.trim().contains(char::is_whitespace)).then_some(target)
}

/// Whether another class can run the tests of the C# or Java class `class`: it is
/// abstract or an interface, another class names it as a base, or an alias stands for it.
#[implements("FR-099-AC-27", "FR-099-AC-28")]
pub(super) fn is_base_class(tree: &Tree, class: &Symbol) -> bool {
    let head = tree.declaration(class).split(['{', ';', ':']).next();
    let name = class.bare_name();
    head.is_some_and(|head| words(head).any(|word| matches!(word, "abstract" | "interface")))
        || tree.classes().is_named(name)
        || tree.classes().extending(name).iter().any(|&(path, at)| {
            let other = tree.symbols(path)[at];
            other.language == class.language
                && (other.path != class.path || other.qualified_name != class.qualified_name)
        })
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c != '_' && !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// What stands between the name of the class `symbol` and its body. `declaration` is
/// the source from the class on.
fn bases<'s>(declaration: &'s str, symbol: &Symbol) -> &'s str {
    let ends: &[char] = match symbol.language {
        SourceLanguage::Cpp | SourceLanguage::Csharp | SourceLanguage::Java => &['{', ';'],
        _ => &[':'],
    };
    declaration
        .split(ends)
        .next()
        .and_then(|head| head.split_once(symbol.bare_name()))
        .map_or("", |(_, bases)| bases)
}

/// The tests found that run code of the suite `at` in `path`: its own, and those of
/// every suite that names it as a base class. There can be more: a class can be
/// extended under another name, and inherits the tests of its own bases.
#[implements("FR-099-AC-25")]
pub(super) fn tests_of_suite<'a>(
    tree: &Tree<'a>,
    path: &'a str,
    nesting: &Nesting,
    at: usize,
) -> BTreeSet<TestKey<'a>> {
    #[cfg(test)]
    tests::SEARCHES.with(|searches| searches.set(searches.get() + 1));
    let suite = tree.symbols(path)[at];
    let mut tests = own_tests(tree, path, nesting, at);
    if !matches!(
        suite.language,
        SourceLanguage::Cpp
            | SourceLanguage::Csharp
            | SourceLanguage::Java
            | SourceLanguage::Python
    ) {
        return tests;
    }
    let mut known = BTreeSet::from([(path, at)]);
    let mut bases = vec![suite.bare_name()];
    while let Some(base) = bases.pop() {
        for &(path, other) in tree.classes().extending(base) {
            let class = tree.symbols(path)[other];
            if class.language == suite.language && known.insert((path, other)) {
                tests.extend(own_tests(
                    tree,
                    path,
                    &Nesting::new(tree.symbols(path)),
                    other,
                ));
                bases.push(class.bare_name());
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

/// The tests that run together with the Unity hook `symbol`, or `None` when it is
/// not one: `main`, `setUp` or `tearDown` of a file with Unity tests, a function
/// that registers tests, or the setup, teardown or runner of a fixture group.
#[implements("FR-099-AC-18", "FR-099-AC-24", "FR-099-AC-29")]
pub(super) fn tests_of_hook<'a>(tree: &Tree<'a>, symbol: &Symbol) -> Option<BTreeSet<TestKey<'a>>> {
    if !is_c_family(symbol.language) || symbol.kind != SymbolKind::Function {
        return None;
    }
    if let Some(group) = fixture_group_of_hook(symbol) {
        let tests: BTreeSet<TestKey> = tree
            .read_files()
            .flat_map(|(_, parts)| parts.symbols.iter().copied())
            .filter(|test| {
                test.kind == SymbolKind::TestFunction
                    && test.language == SourceLanguage::C
                    && test
                        .qualified_name
                        .split_once('.')
                        .is_some_and(|(other, _)| other == group)
            })
            .map(|test| (test.path.as_str(), test.qualified_name.as_str()))
            .collect();
        return (!tests.is_empty()).then_some(tests);
    }
    let is_named = matches!(
        symbol.qualified_name.as_str(),
        "main" | "setUp" | "tearDown"
    );
    let registers = tree.runners(&symbol.path).iter().any(|runner| {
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
    let registered = tree.runners(&symbol.path).iter().copied();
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

/// The group of a Unity fixture hook, which extraction names `group.MACRO`.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn fixture_group_of_hook(symbol: &Symbol) -> Option<&str> {
    use crate::symbols::unity_fixture::HOOKS;
    let (group, hook) = symbol.qualified_name.split_once('.')?;
    (symbol.language == SourceLanguage::C && HOOKS.contains(&hook)).then_some(group)
}

/// A build without the C family grammars reads no fixture hook.
#[cfg(not(any(feature = "c-symbols", feature = "cpp-symbols")))]
fn fixture_group_of_hook(_: &Symbol) -> Option<&str> {
    None
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    #[cfg(feature = "python-symbols")]
    use ix_trace_rs::trace;

    thread_local! {
        /// How often the tests of a suite were searched for.
        pub(super) static SEARCHES: Cell<usize> = const { Cell::new(0) };
    }

    #[cfg(feature = "python-symbols")]
    #[trace("FR-099-AC-25")]
    #[test]
    fn the_tests_of_a_suite_are_searched_once_and_only_for_its_own_code() {
        use std::collections::{BTreeMap, BTreeSet};

        use crate::impact::{analyze, FileChange, ImpactInput, LineRange, SourceSnapshot};
        use crate::traceability::TraceabilityModel;

        let path = "t/test_a.py";
        let methods = |name: &str| -> String {
            (0..100)
                .map(|at| format!("    def {name}{at}(self):\n        pass\n"))
                .collect()
        };
        let source = format!("class TestA:\n{}{}", methods("test_"), methods("make_"));
        let snapshot = |revision: &str| SourceSnapshot {
            revision: revision.into(),
            files: BTreeMap::from([(path.to_owned(), source.clone())]),
        };
        let (base, head) = (snapshot("base"), snapshot("head"));
        let searches = |lines: std::ops::Range<usize>| {
            let changes: Vec<FileChange> = lines
                .step_by(2)
                .map(|line| FileChange {
                    path: path.into(),
                    base: None,
                    head: Some(LineRange {
                        start: line,
                        end: line,
                    }),
                })
                .collect();
            let before = SEARCHES.with(Cell::get);
            let report = analyze(ImpactInput {
                base: Some(&base),
                head: Some(&head),
                changes: &changes,
                traceability: &TraceabilityModel::default(),
                available_spec_ids: &BTreeSet::new(),
                unavailable_spec_ids: &BTreeSet::new(),
                caller_search_depth: None,
            })
            .unwrap();
            assert_eq!(report.selected_tests.len(), 100);
            SEARCHES.with(Cell::get) - before
        };
        // One change in each of a hundred tests, then in each of a hundred helpers.
        assert_eq!(searches(3..203), 0);
        assert_eq!(searches(203..403), 1);
    }
}
