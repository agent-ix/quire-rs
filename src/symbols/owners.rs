//! The innermost symbol at each line of one file (FR-077-AC-2).

use std::cmp::Reverse;
use std::iter::Peekable;
use std::vec::IntoIter;

use ix_trace_rs::implements;

use super::trace::{first_attached_line, is_file_symbol};
use super::{steps, Symbol, SymbolKind};

/// The part of a symbol's rank that does not depend on the place asked for: the
/// later first line wins, and the symbol of a whole file or a container loses.
fn rank(symbol: &Symbol) -> (usize, bool, bool) {
    (
        first_attached_line(symbol),
        !is_file_symbol(symbol),
        symbol.kind != SymbolKind::Container,
    )
}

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
        symbols.sort_by_key(|symbol| (rank(symbol), symbol.line, symbol.column));
        Self {
            ahead: symbols.into_iter().peekable(),
            open: Vec::new(),
        }
    }

    /// The innermost symbol whose span holds the token at `line` and `column`.
    /// `line` is never less than in the call before. Symbols of one rank start
    /// on one line; of those, one declared before the token wins.
    #[implements("FR-051-AC-112", "FR-077-AC-2")]
    pub(super) fn at(&mut self, line: usize, column: usize) -> Option<&'a Symbol> {
        while let Some(symbol) = self
            .ahead
            .next_if(|symbol| first_attached_line(symbol) <= line)
        {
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
        let top = rank(self.open.last()?);
        self.open
            .iter()
            .rev()
            .take_while(|symbol| rank(symbol) == top)
            .inspect(|_| steps::count(1))
            .filter(|symbol| line <= symbol.end_line)
            // Walking backwards, the first of the smallest reversed keys is the
            // best symbol, and on a full tie the one that was declared last.
            .min_by_key(|symbol| {
                Reverse((
                    (symbol.line, symbol.column) <= (line, column),
                    symbol.line,
                    symbol.column,
                ))
            })
            .copied()
    }
}

#[cfg(all(test, any(feature = "python-symbols", feature = "shell-symbols")))]
mod tests {
    use ix_trace_rs::trace;

    use super::*;
    use crate::symbols::extract_file;
    use crate::traceability::SourceLanguage;

    /// The rule without the ascending pass.
    fn innermost<'a>(symbols: &[&'a Symbol], line: usize, column: usize) -> Option<&'a Symbol> {
        symbols
            .iter()
            .filter(|s| first_attached_line(s) <= line && line <= s.end_line)
            .max_by_key(|s| {
                (
                    rank(s),
                    (s.line, s.column) <= (line, column),
                    s.line,
                    s.column,
                )
            })
            .copied()
    }

    /// A shell function on the first line starts where the script's own symbol
    /// does; the function owns the lines.
    #[cfg(feature = "shell-symbols")]
    #[trace("FR-077-AC-2")]
    #[test]
    fn a_function_on_the_first_line_of_a_script_owns_its_lines() {
        let source = "lamp() {\n  :  # See FR-009.\n}\n";
        let extraction = extract_file("lamp.sh", SourceLanguage::Shell, source);
        let symbols = extraction.symbols.iter().collect::<Vec<_>>();
        let owner = Owners::new(symbols.clone()).at(2, 9).expect("an owner");
        assert_eq!(owner.qualified_name, "lamp");
        assert_eq!(Some(owner), innermost(&symbols, 2, 9));
    }

    #[cfg(feature = "python-symbols")]
    #[trace("FR-051-AC-112", "FR-077-AC-2")]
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
            for column in [1, 9, 80] {
                assert_eq!(
                    owners.at(line, column),
                    innermost(&symbols, line, column),
                    "line {line} column {column}"
                );
            }
        }
        // Lines may be left out.
        let mut owners = Owners::new(symbols.clone());
        assert_eq!(owners.at(10, 1), innermost(&symbols, 10, 1));
        assert_eq!(owners.at(14, 1), innermost(&symbols, 14, 1));
    }
}
