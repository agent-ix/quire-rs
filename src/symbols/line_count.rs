//! The line on which a match in a longer text stands.

use ix_trace_rs::implements;

use super::steps;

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
    #[implements("FR-051-AC-89")]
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

    #[trace("FR-051-AC-89")]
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

    #[test]
    fn an_earlier_position_and_one_past_the_end_are_counted_too() {
        let mut lines = LinesBefore::new("a\nb\nc\n");
        assert_eq!(lines.at(4), 2);
        assert_eq!(lines.at(1), 0);
        assert_eq!(lines.at(2), 1);
        assert_eq!(lines.at(99), 3);
    }
}
