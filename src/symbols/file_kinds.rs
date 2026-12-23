//! The file kinds the extractor knows (FR-051-AC-60, AC-85, AC-86, AC-90).
//!
//! One table says for every spelling of a supported language whether the file is
//! read, or why it is not. A file that is not read is reported by name, so its
//! tests and claims are never missing without a word. A kind outside the table is
//! no source of a supported language and is passed over.

use std::path::Path;

use ix_trace_rs::implements;

use crate::traceability::SourceLanguage;

/// What the extractor does with a file of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FileKind {
    /// Read by the adapter of this language.
    Read(SourceLanguage),
    /// Source of a supported language that no adapter reads, and why.
    NotRead(&'static str),
}

const GENERATED: &str = "is generated JavaScript; only the source it was made from is read";
const LONG_LINE: &str = "has a line longer than 50,000 bytes and is taken to be generated";

/// Extensions in lower case, without the dot. `.C` and `.H` are not here, see
/// [`file_kind`].
const EXTENSIONS: &[(&[&str], FileKind)] = &[
    (&["rs"], FileKind::Read(SourceLanguage::Rust)),
    (&["py"], FileKind::Read(SourceLanguage::Python)),
    (
        &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
        FileKind::Read(SourceLanguage::Typescript),
    ),
    (&["c", "h"], FileKind::Read(SourceLanguage::C)),
    (
        &[
            "cc", "cpp", "cxx", "c++", "cp", "hh", "hpp", "hxx", "h++", "hp", "inl", "ipp", "tcc",
            "tpp", "txx", "icc",
        ],
        FileKind::Read(SourceLanguage::Cpp),
    ),
    (&["sh"], FileKind::Read(SourceLanguage::Shell)),
    (&["native", "qsl"], FileKind::Read(SourceLanguage::Qsl)),
    (&["lean"], FileKind::Read(SourceLanguage::Lean)),
    (
        &["ixx", "cppm", "ccm", "cxxm", "c++m", "mpp", "mxx"],
        FileKind::NotRead("is a C++ module unit, which the C++ grammar does not read"),
    ),
    (
        &["ino"],
        FileKind::NotRead("is an Arduino sketch, which is no complete C++ file"),
    ),
    (
        &["bash", "bats", "ksh", "zsh"],
        FileKind::NotRead("is a script of another shell or test runner; only a `.sh` file is read"),
    ),
    (
        &["pyw"],
        FileKind::NotRead("is a Python script; only a `.py` file is read"),
    ),
];

/// The extensions that hold plain JavaScript.
const JAVASCRIPT: [&str; 4] = ["js", "jsx", "mjs", "cjs"];

/// The longest line of JavaScript that a person is taken to have written, in bytes;
/// [`LONG_LINE`] names it too. A bundler writes a whole library on one line. Spans are
/// whole lines, so each symbol of such a file would hold the text of all the others.
const LONGEST_WRITTEN_LINE: usize = 50_000;

fn extension(path: &Path) -> Option<&str> {
    path.extension().and_then(|extension| extension.to_str())
}

fn has_extension(path: &Path, known: &[&str]) -> bool {
    extension(path).is_some_and(|extension| {
        known
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// The kind of the file at `path`, by its name alone, or `None` for a file that
/// is no source of a supported language.
///
/// Letter case counts only for `.C` and `.H`, which are C++ as compilers read
/// them, while `.c` and `.h` are C.
#[implements("FR-051-AC-60", "FR-051-AC-85", "FR-051-AC-86", "FR-051-AC-90")]
pub(super) fn file_kind(path: &Path) -> Option<FileKind> {
    if matches!(extension(path)?, "C" | "H") {
        return Some(FileKind::Read(SourceLanguage::Cpp));
    }
    let is_minified = has_extension(path, &JAVASCRIPT)
        && path
            .file_stem()
            .is_some_and(|stem| has_extension(Path::new(stem), &["min"]));
    if is_minified {
        return Some(FileKind::NotRead(GENERATED));
    }
    EXTENSIONS
        .iter()
        .find(|(extensions, _)| has_extension(path, extensions))
        .map(|(_, kind)| *kind)
}

/// Why `source` is not read although its kind is: JavaScript with a line that no
/// person is taken to have written. It can still be data in a test, so the cause
/// names the line and not a source that the file was made from.
#[implements("FR-051-AC-86")]
pub(super) fn unread_cause(path: &Path, source: &str) -> Option<&'static str> {
    let has_long_line = has_extension(path, &JAVASCRIPT)
        && source.lines().any(|line| line.len() > LONGEST_WRITTEN_LINE);
    has_long_line.then_some(LONG_LINE)
}

/// Whether the file at `path` can hold JSX. The TypeScript grammar does not read
/// JSX, and the TSX grammar does not read the cast `<T>value`, which is no
/// JavaScript.
#[cfg_attr(not(feature = "typescript-symbols"), allow(dead_code))]
#[implements("FR-051-AC-86")]
pub(crate) fn holds_jsx(path: &Path) -> bool {
    has_extension(path, &["tsx"]) || has_extension(path, &JAVASCRIPT)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ix_trace_rs::trace;

    use super::*;

    #[trace("FR-051-AC-85")]
    #[test]
    fn every_extension_has_one_row() {
        let listed = EXTENSIONS
            .iter()
            .flat_map(|(extensions, _)| *extensions)
            .collect::<Vec<_>>();
        let distinct = listed.iter().collect::<BTreeSet<_>>();
        assert_eq!(distinct.len(), listed.len());
        for extension in listed {
            assert_eq!(extension.to_ascii_lowercase(), *extension);
        }
    }
}
