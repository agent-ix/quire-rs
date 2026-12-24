//! C source adapter (FR-051).

#[cfg(feature = "cpp-symbols")]
use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quire_code_extraction::Language;

#[cfg(feature = "cpp-symbols")]
use super::c_family::lacks_definition;
use super::c_family::Parsed;
#[cfg(feature = "cpp-symbols")]
use super::{RawSymbol, SymbolKind};
use crate::traceability::SourceLanguage;

#[implements("FR-051-AC-1", "FR-051-AC-9", "FR-051-AC-60", "FR-051-AC-61")]
fn parse(source: &str) -> Result<Parsed, String> {
    super::c_family::parse(source, Language::C, false)
}

/// `first`, the reading of `source`, or the one without its macro names.
fn read_macro_names(source: &str, first: Result<Parsed, String>) -> Result<Parsed, String> {
    super::c_family::read_macro_names(source, Language::C, false, first)
}

/// The reading of a `.c` or `.h` file, with the language it was read in. That is
/// C, or C++ for a `.h` that C cannot read, or reads with a fault and without a
/// test while C++ finds a symbol that C does not.
#[implements("FR-051-AC-71", "FR-051-AC-74")]
pub(crate) fn parse_file(path: &str, source: &str) -> (SourceLanguage, Result<Parsed, String>) {
    let c = parse(source);
    #[cfg(feature = "cpp-symbols")]
    if path.ends_with(".h") && !c.as_ref().is_ok_and(|c| !c.has_fault) {
        let cpp = super::cpp::parse(source);
        if is_cpp(&c, &cpp) {
            let cpp = super::cpp::read_macro_names(source, cpp);
            return (SourceLanguage::Cpp, cpp);
        }
        let is_empty = c.as_ref().map_or(true, |c| c.symbols.is_empty());
        if is_empty && lacks_definition(&c) {
            // There is no symbol yet whose id depends on the language.
            let c = read_macro_names(source, c);
            let cpp = super::cpp::read_macro_names(source, cpp);
            return match is_cpp(&c, &cpp) {
                true => (SourceLanguage::Cpp, cpp),
                false => (SourceLanguage::C, c),
            };
        }
    }
    #[cfg(not(feature = "cpp-symbols"))]
    let _ = path;
    (SourceLanguage::C, read_macro_names(source, c))
}

/// Which of the two readings of a `.h` stands.
#[cfg(feature = "cpp-symbols")]
#[implements("FR-051-AC-71")]
fn is_cpp(c: &Result<Parsed, String>, cpp: &Result<Parsed, String>) -> bool {
    match (c, cpp) {
        (_, Err(_)) => false,
        (Err(_), Ok(_)) => true,
        (Ok(c), Ok(cpp)) => {
            c.has_fault && !holds_test(&c.symbols) && finds_more(&cpp.symbols, &c.symbols)
        }
    }
}

/// Whether the C reading holds a Unity test. The C++ reading would lose it, because
/// Unity is read in C only.
#[cfg(feature = "cpp-symbols")]
fn holds_test(c: &[RawSymbol]) -> bool {
    c.iter()
        .any(|symbol| symbol.kind == SymbolKind::TestFunction)
}

/// Whether `cpp` holds a symbol, by name and line, that `c` does not.
#[cfg(feature = "cpp-symbols")]
fn finds_more(cpp: &[RawSymbol], c: &[RawSymbol]) -> bool {
    let key = |symbol: &RawSymbol| (symbol.line, symbol.qualified_name.clone());
    let known = c.iter().map(key).collect::<BTreeSet<_>>();
    cpp.iter().any(|symbol| !known.contains(&key(symbol)))
}
