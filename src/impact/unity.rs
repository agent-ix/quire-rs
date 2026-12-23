//! Unity tests across functions and files (FR-099-AC-24).
//!
//! Extraction reads one file at a time and takes the `RUN_TEST` calls in `main`
//! of functions of the same file (FR-051-AC-62). A revision holds the other
//! files too, so here a call in any function names a test in any file.

use std::collections::BTreeSet;

/// A file that registers Unity tests.
#[cfg_attr(
    not(any(feature = "c-symbols", feature = "cpp-symbols")),
    allow(dead_code)
)]
pub(super) struct Runner {
    /// Repo-relative path.
    pub(super) path: String,
    /// The lines of its registrations.
    pub(super) lines: Vec<usize>,
    /// The path and name of each function it registers.
    pub(super) tests: BTreeSet<(String, String)>,
}

#[cfg(not(any(feature = "c-symbols", feature = "cpp-symbols")))]
pub(super) fn register_tests(_: &mut crate::symbols::SymbolExtraction) -> Vec<Runner> {
    Vec::new()
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
pub(super) use registration::register_tests;

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
mod registration {
    use std::collections::{BTreeMap, BTreeSet};
    use std::ops::Range;

    use ix_trace_rs::implements;
    use quire_code_extraction::tree_sitter::Node;

    use super::Runner;
    use crate::impact::files::{is_c_family, visit, with_tree};
    use crate::impact::tree::{from_symbol, line_starts};
    use crate::symbols::{
        stable_id, DiagnosticSeverity, SourceFile, SymbolDiagnostic, SymbolExtraction, SymbolKind,
    };
    use crate::traceability::SourceLanguage;

    /// The calls that run a function as a Unity test: the macro, the function of a
    /// generated runner, and the function behind both.
    const REGISTRATIONS: [&str; 3] = ["RUN_TEST", "run_test", "UnityDefaultTestRun"];

    /// Make a test of every function that a Unity registration names, and drop the
    /// warning about a registration that is resolved this way.
    #[implements("FR-099-AC-24")]
    pub(in crate::impact) fn register_tests(extraction: &mut SymbolExtraction) -> Vec<Runner> {
        let mut definitions: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (at, symbol) in extraction.symbols.iter().enumerate() {
            let is_unity_test =
                symbol.kind == SymbolKind::TestFunction && symbol.language == SourceLanguage::C;
            if is_c_family(symbol.language)
                && symbol.container.is_none()
                && (symbol.kind == SymbolKind::Function || is_unity_test)
            {
                definitions
                    .entry(&symbol.qualified_name)
                    .or_default()
                    .push(at);
            }
        }
        // The first byte of each line of the files looked into so far.
        let mut starts: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let read: &SymbolExtraction = extraction;
        let mut is_external = |at: usize| {
            let symbol = &read.symbols[at];
            let source = read.source_of(&symbol.path).unwrap_or_default();
            let lines = starts
                .entry(&symbol.path)
                .or_insert_with(|| line_starts(source));
            let head = from_symbol(source, lines, symbol).split('(').next();
            !head.is_some_and(|head| head.split_whitespace().any(|word| word == "static"))
        };
        let mut redefined = Vec::new();
        let mut runners = Vec::new();
        let mut tests = BTreeSet::new();
        for file in &read.files {
            let mut runner = Runner {
                path: file.path.clone(),
                lines: Vec::new(),
                tests: BTreeSet::new(),
            };
            let calls = match registrations(file) {
                Ok(calls) => calls,
                Err(diagnostic) => {
                    redefined.push(diagnostic);
                    continue;
                }
            };
            for (name, line) in calls {
                let found = definitions
                    .get(name.as_str())
                    .into_iter()
                    .flatten()
                    .copied();
                let (own, other): (Vec<usize>, Vec<usize>) =
                    found.partition(|at| read.symbols[*at].path == file.path);
                // A name that several programs define is a test in each of them.
                let named: Vec<usize> = if own.is_empty() {
                    let mut other = other;
                    other.retain(|at| is_external(*at));
                    other
                } else {
                    own
                };
                if named.is_empty() {
                    continue;
                }
                runner.lines.push(line);
                for at in named {
                    let path = read.symbols[at].path.clone();
                    runner.tests.insert((path, name.clone()));
                    tests.insert(at);
                }
            }
            if !runner.lines.is_empty() {
                runners.push(runner);
            }
        }
        for at in tests {
            let symbol = &mut extraction.symbols[at];
            symbol.kind = SymbolKind::TestFunction;
            symbol.id = stable_id(&[
                symbol.language.as_str(),
                &symbol.path,
                &symbol.qualified_name,
                symbol.kind.as_str(),
            ]);
        }
        extraction.diagnostics.retain(|diagnostic| {
            !diagnostic.reason.starts_with("unbound-registration")
                || !runners.iter().any(|runner| {
                    runner.path == diagnostic.path
                        && runner.tests.iter().any(|(_, name)| {
                            diagnostic.reason.contains(&format!("RUN_TEST({name})"))
                        })
                })
        });
        extraction.diagnostics.extend(redefined);
        runners
    }

    /// The function that each registration in `file` names, with its line. A file that
    /// defines or undefines one of the macros itself registers nothing that can be
    /// known (FR-051-AC-62), and gives a diagnostic.
    fn registrations(file: &SourceFile) -> Result<Vec<(String, usize)>, SymbolDiagnostic> {
        if !is_c_family(file.language)
            || !REGISTRATIONS.iter().any(|name| file.source.contains(name))
        {
            return Ok(Vec::new());
        }
        let source = file.source.as_str();
        let read = with_tree(file, |root| {
            let mut found = Vec::new();
            let mut redefined = None;
            let mut disabled: Vec<Range<usize>> = Vec::new();
            visit(root, |node| {
                if disabled
                    .iter()
                    .any(|range| range.contains(&node.start_byte()))
                {
                    return false;
                }
                disabled.extend(disabled_part(node, source));
                redefined = redefined.or_else(|| redefined_macro(node, source));
                if let Some(name) = registered_name(node, source) {
                    found.push((name.to_owned(), node.start_position().row + 1));
                }
                true
            });
            (found, redefined)
        });
        match read {
            Some((found, Some((name, line)))) if !found.is_empty() => Err(SymbolDiagnostic {
                path: file.path.clone(),
                reason: format!(
                    "redefined-registration: {}:{line} this file defines or undefines {name} \
                     itself, so its calls make nothing a test",
                    file.path
                ),
                severity: DiagnosticSeverity::Warning,
                unread: None,
            }),
            Some((found, _)) => Ok(found),
            None => Ok(Vec::new()),
        }
    }

    /// The registration macro that `node` defines or undefines, with the line.
    fn redefined_macro(node: Node<'_>, source: &str) -> Option<(&'static str, usize)> {
        let name = match node.kind() {
            "preproc_def" | "preproc_function_def" => {
                text(node.child_by_field_name("name")?, source)
            }
            "preproc_call" => text(node, source)
                .trim_start()
                .strip_prefix('#')?
                .trim_start()
                .strip_prefix("undef")?
                .split_whitespace()
                .next()?,
            _ => return None,
        };
        let found = REGISTRATIONS
            .into_iter()
            .find(|macro_name| *macro_name == name)?;
        Some((found, node.start_position().row + 1))
    }

    /// The function that the call `node` registers.
    fn registered_name<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
        if node.kind() != "call_expression" {
            return None;
        }
        let callee = text(node.child_by_field_name("function")?, source);
        // The lower-case name is common, so it needs the framework beside it.
        if !REGISTRATIONS.contains(&callee) || callee == "run_test" && !source.contains("unity.h") {
            return None;
        }
        let name = node.child_by_field_name("arguments")?.named_child(0)?;
        (name.kind() == "identifier").then(|| text(name, source))
    }

    /// The part of a conditional that a literal `#if 0` or `#if 1` disables
    /// (FR-051-AC-70).
    fn disabled_part(node: Node<'_>, source: &str) -> Option<Range<usize>> {
        if node.kind() != "preproc_if" {
            return None;
        }
        let condition = node.child_by_field_name("condition")?;
        let alternative = node.child_by_field_name("alternative");
        match text(condition, source) {
            "0" => {
                let end = alternative.map_or(node.end_byte(), |other| other.start_byte());
                Some(condition.end_byte()..end)
            }
            "1" => alternative.map(|other| other.byte_range()),
            _ => None,
        }
    }

    fn text<'s>(node: Node<'_>, source: &'s str) -> &'s str {
        source.get(node.byte_range()).unwrap_or_default()
    }
}
