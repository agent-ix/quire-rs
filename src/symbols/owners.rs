//! The innermost symbol at each line of one file (FR-077-AC-2).

use std::iter::Peekable;
use std::vec::IntoIter;

use ix_trace_rs::implements;

use super::{steps, Symbol, SymbolKind};

/// Answers for ascending lines, so that all lines of a file together visit each
/// symbol once.
pub(super) struct Owners<'a> {
    /// Symbols that start further down, by first line.
    ahead: Peekable<IntoIter<&'a Symbol>>,
    /// Symbols that have started, the innermost last. One that has ended stays
    /// until it is the last.
    open: Vec<&'a Symbol>,
}

impl<'a> Owners<'a> {
    /// `symbols` are those of one file.
    pub(super) fn new(mut symbols: Vec<&'a Symbol>) -> Self {
        // Of two symbols that start on one line, a container is the outer one:
        // its span can start at the top of the file.
        symbols.sort_by_key(|symbol| (symbol.leading_line, symbol.kind != SymbolKind::Container));
        Self {
            ahead: symbols.into_iter().peekable(),
            open: Vec::new(),
        }
    }

    /// The symbol with the latest start among those whose span holds `line`.
    /// `line` is never less than in the call before.
    #[implements("FR-051-AC-89", "FR-077-AC-2")]
    pub(super) fn at(&mut self, line: usize) -> Option<&'a Symbol> {
        while let Some(symbol) = self.ahead.next_if(|symbol| symbol.leading_line <= line) {
            steps::count(1);
            self.open.push(symbol);
        }
        while self
            .open
            .last()
            .is_some_and(|symbol| symbol.end_line < line)
        {
            steps::count(1);
            self.open.pop();
        }
        self.open.last().copied()
    }
}

#[cfg(all(test, feature = "python-symbols"))]
mod tests {
    use ix_trace_rs::trace;

    use super::*;
    use crate::symbols::extract_file;
    use crate::traceability::SourceLanguage;

    /// The rule without the ascending pass: the latest start wins, a container
    /// loses a tie, and the later symbol wins what is left.
    fn innermost<'a>(symbols: &[&'a Symbol], line: usize) -> Option<&'a Symbol> {
        symbols
            .iter()
            .filter(|symbol| symbol.leading_line <= line && line <= symbol.end_line)
            .max_by_key(|symbol| (symbol.leading_line, symbol.kind != SymbolKind::Container))
            .copied()
    }

    #[trace("FR-051-AC-89", "FR-077-AC-2")]
    #[test]
    fn the_pass_finds_the_innermost_symbol_at_every_line() {
        let source = "\
# FR-001 stands above everything
class Outer:
    class Inner:
        def first(self):
            def nested():
                pass
            return nested
        value = 1

        def second(self): pass

    after = 2

def last(): pass
# FR-002 stands below everything
";
        let extraction = extract_file("room.py", SourceLanguage::Python, source);
        let symbols = extraction.symbols.iter().collect::<Vec<_>>();
        assert!(symbols.len() > 5);
        let mut owners = Owners::new(symbols.clone());
        for line in 1..=source.lines().count() + 1 {
            assert_eq!(owners.at(line), innermost(&symbols, line), "line {line}");
        }
        // Lines may be left out.
        let mut owners = Owners::new(symbols.clone());
        assert_eq!(owners.at(10), innermost(&symbols, 10));
        assert_eq!(owners.at(14), innermost(&symbols, 14));
    }
}
