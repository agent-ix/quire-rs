//! Every short body through the line table and the section ranges (NFR-022).

use super::{line_offsets, slice_section_content};
use ix_trace_rs::trace;

const CHARS: usize = 6;

/// The start of line `line`, found by counting line breaks one at a time.
fn start_of(text: &str, line: usize) -> Option<usize> {
    let mut at = 0;
    for _ in 0..line {
        at += text[at..].find('\n')? + 1;
    }
    Some(at)
}

/// For every body of up to 6 characters out of a letter, a two-byte letter, LF
/// and CR, and every heading line with every later line, the content of a
/// section is exactly the bytes from the end of the heading line to the start
/// of the next heading or the end of the body.
///
/// Not covered: longer bodies. Which lines are headings is the heading walk's
/// answer and an input here.
#[trace("FR-008-AC-3", "NFR-022-AC-1")]
#[test]
fn a_section_is_the_bytes_between_two_headings() {
    let mut bodies = vec![String::new()];
    let mut longest = bodies.clone();
    for _ in 0..CHARS {
        longest = longest
            .iter()
            .flat_map(|body| ['a', 'é', '\n', '\r'].map(|next| format!("{body}{next}")))
            .collect();
        bodies.extend(longest.clone());
    }
    assert_eq!(bodies.len(), 5461);

    for body in &bodies {
        let offsets = line_offsets(body);
        for line in 0..=CHARS + 1 {
            assert_eq!(offsets.get(line).copied(), start_of(body, line), "{body:?}");
        }
        for next in 1..=offsets.len() {
            for heading in 0..next {
                let content = slice_section_content(body, &offsets, heading, next);
                let start = start_of(body, heading + 1).unwrap_or(body.len());
                let end = start_of(body, next).unwrap_or(body.len());
                assert_eq!(content, &body[start..end], "{body:?} {heading}..{next}");
            }
        }
    }
}
