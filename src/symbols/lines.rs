//! Finding lines in a long text without reading it from its start each time.

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::{steps, Symbol, SymbolExtraction};

/// The attached text of each symbol, without a pass over its file for each one.
pub(crate) struct Spans<'a> {
    /// The text of each file and the byte at which each of its lines starts.
    files: BTreeMap<&'a str, (&'a str, Vec<usize>)>,
}

impl<'a> Spans<'a> {
    pub(crate) fn new(extraction: &'a SymbolExtraction) -> Self {
        let files = extraction.files.iter().map(|file| {
            let source = file.source.as_str();
            let starts = std::iter::once(0)
                .chain(source.match_indices('\n').map(|(at, _)| at + 1))
                .collect();
            (file.path.as_str(), (source, starts))
        });
        Self {
            files: files.collect(),
        }
    }

    /// [`Symbol::attached_source`] of `symbol` in its own file, at a cost that
    /// depends on the size of the symbol alone. `None` without that file.
    #[implements("FR-051-AC-112")]
    pub(crate) fn of(&self, symbol: &Symbol) -> Option<String> {
        let (source, starts) = self.files.get(symbol.path.as_str())?;
        let first = symbol.leading_line.saturating_sub(1);
        let count = symbol.end_line.saturating_sub(symbol.leading_line) + 1;
        let byte = |line: usize| starts.get(line).copied().unwrap_or(source.len());
        let lines = &source[byte(first)..byte(first.saturating_add(count))];
        steps::count(lines.lines().count());
        Some(lines.lines().collect::<Vec<_>>().join("\n"))
    }
}

/// Counts the line ends before positions in one text. It goes on from the last
/// position asked for, so ascending positions take one pass over the text.
pub(super) struct LinesBefore<'t> {
    text: &'t str,
    position: usize,
    lines: usize,
}

impl<'t> LinesBefore<'t> {
    pub(super) fn new(text: &'t str) -> Self {
        Self {
            text,
            position: 0,
            lines: 0,
        }
    }

    /// The number of line ends before `position`, a byte offset in the text.
    #[implements("FR-051-AC-112")]
    pub(super) fn at(&mut self, position: usize) -> usize {
        let position = position.min(self.text.len());
        let line_ends = |from: usize, to: usize| {
            let passed = &self.text.as_bytes()[from..to];
            passed.iter().filter(|byte| **byte == b'\n').count()
        };
        if position >= self.position {
            let passed = line_ends(self.position, position);
            steps::count(passed);
            self.lines += passed;
        } else {
            let passed = line_ends(position, self.position);
            steps::count(passed);
            self.lines -= passed;
        }
        self.position = position;
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::*;
    #[cfg(feature = "rust-symbols")]
    use crate::symbols::extract_file;
    #[cfg(feature = "rust-symbols")]
    use crate::traceability::SourceLanguage;

    #[trace("FR-051-AC-112")]
    #[test]
    fn each_line_end_is_passed_once_for_ascending_positions() {
        let text = "one\ntwo\r\n\nfour \u{e9}\nfive";
        let mut lines = LinesBefore::new(text);
        let steps = steps::taken(|| {
            for (position, _) in text.char_indices() {
                assert_eq!(lines.at(position), text[..position].matches('\n').count());
            }
        });
        assert_eq!(steps, 4);
    }

    #[trace("FR-051-AC-112")]
    #[cfg(feature = "rust-symbols")]
    #[test]
    fn a_span_is_the_attached_source_of_the_symbol() {
        for source in [
            "fn a() {}\n\n/// doc\nfn b() {\r\n}\r\nfn c() {}",
            "mod m {\n    fn d() {}\n}\n",
        ] {
            let extraction = extract_file("src/a.rs", SourceLanguage::Rust, source);
            let spans = Spans::new(&extraction);
            assert!(!extraction.symbols.is_empty());
            for symbol in &extraction.symbols {
                assert_eq!(spans.of(symbol), Some(symbol.attached_source(source)));
            }
        }
    }

    #[test]
    fn an_earlier_position_and_one_past_the_end_are_counted_too() {
        let mut lines = LinesBefore::new("a\nb\nc\n");
        assert_eq!(lines.at(4), 2);
        assert_eq!(lines.at(1), 0);
        assert_eq!(lines.at(2), 1);
        assert_eq!(lines.at(99), 3);
    }
}
