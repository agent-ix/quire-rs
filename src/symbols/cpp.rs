//! C++ source adapter (FR-051).

use ix_trace_rs::implements;
use quire_code_extraction::Language;

use super::RawSymbol;

#[implements(
    "FR-051-AC-1",
    "FR-051-AC-3",
    "FR-051-AC-9",
    "FR-051-AC-60",
    "FR-051-AC-61"
)]
pub(crate) fn parse(source: &str) -> Result<Vec<RawSymbol>, String> {
    super::c_family::parse(source, Language::Cpp, true)
}
