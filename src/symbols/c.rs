//! C source adapter (FR-051).

#[cfg(feature = "cpp-symbols")]
use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quire_code_extraction::Language;

use super::c_family::Parsed;
#[cfg(feature = "cpp-symbols")]
use super::{RawSymbol, SymbolKind};
use crate::traceability::SourceLanguage;

#[implements("FR-051-AC-1", "FR-051-AC-9", "FR-051-AC-60", "FR-051-AC-61")]
fn parse(source: &str) -> Result<Parsed, String> {
    super::c_family::parse(source, Language::C, false)
}

/// The reading of a `.c` or `.h` file, with the language it was read in. That is
/// C, or C++ for a `.h` that C cannot read, or reads with a fault and without a
/// test while C++ finds a symbol that C does not.
#[implements("FR-051-AC-71")]
pub(crate) fn parse_file(path: &str, source: &str) -> (SourceLanguage, Result<Parsed, String>) {
    let c = parse(source);
    #[cfg(feature = "cpp-symbols")]
    if path.ends_with(".h") && !c.as_ref().is_ok_and(|c| !c.has_fault) {
        if let Ok(cpp) = super::cpp::parse(source) {
            if c.as_ref().map_or(true, |c| {
                !holds_test(&c.symbols) && finds_more(&cpp.symbols, &c.symbols)
            }) {
                return (SourceLanguage::Cpp, Ok(cpp));
            }
        }
    }
    #[cfg(not(feature = "cpp-symbols"))]
    let _ = path;
    (SourceLanguage::C, c)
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
