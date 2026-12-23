//! C++ source adapter (FR-051).

use ix_trace_rs::implements;
use quire_code_extraction::Language;

use super::c_family::Parsed;

#[implements(
    "FR-051-AC-1",
    "FR-051-AC-3",
    "FR-051-AC-9",
    "FR-051-AC-60",
    "FR-051-AC-61"
)]
pub(crate) fn parse(source: &str) -> Result<Parsed, String> {
    super::c_family::parse(source, Language::Cpp, true)
}

/// The reading of a C++ file.
#[implements("FR-051-AC-74")]
pub(crate) fn parse_file(source: &str) -> Result<Parsed, String> {
    read_macro_names(source, parse(source))
}

/// `first`, the reading of `source`, or the one without its macro names.
pub(crate) fn read_macro_names(
    source: &str,
    first: Result<Parsed, String>,
) -> Result<Parsed, String> {
    super::c_family::read_macro_names(source, Language::Cpp, true, first)
}
