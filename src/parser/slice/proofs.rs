//! Bounded proof of the line table and the section ranges (NFR-022).

use super::{line_offsets, slice_section_content};
use ix_trace_rs::trace;

const BYTES: usize = 6;

/// The start of line `line`, found by counting line breaks one at a time.
fn start_of(text: &[u8], line: usize) -> Option<usize> {
    let mut at = 0;
    let mut seen = 0;
    while seen < line {
        if at == text.len() {
            return None;
        }
        if text[at] == b'\n' {
            seen += 1;
        }
        at += 1;
    }
    Some(at)
}

/// For every ASCII body of up to 6 bytes and every heading line with every
/// later line, the content of a section is exactly the bytes from the end of
/// the heading line to the start of the next heading or the end of the body.
///
/// Not covered: longer bodies and non-ASCII text. Which lines are headings is
/// the heading walk's answer and an input here.
#[trace("FR-008-AC-3", "NFR-022-AC-1")]
#[kani::proof]
#[kani::unwind(9)]
fn a_section_is_the_bytes_between_two_headings() {
    let mut bytes = [0u8; BYTES];
    let length: usize = kani::any();
    kani::assume(length <= BYTES);
    for byte in &mut bytes[..length] {
        *byte = kani::any();
        kani::assume(byte.is_ascii());
    }
    let Ok(body) = std::str::from_utf8(&bytes[..length]) else {
        unreachable!("ASCII is UTF-8");
    };
    let offsets = line_offsets(body);

    let line: usize = kani::any();
    kani::assume(line <= BYTES + 1);
    assert!(offsets.get(line).copied() == start_of(body.as_bytes(), line));

    let heading: usize = kani::any();
    let next: usize = kani::any();
    kani::assume(heading < next && next <= offsets.len());
    let content = slice_section_content(body, &offsets, heading, next);

    let start = start_of(body.as_bytes(), heading + 1).unwrap_or(length);
    let end = start_of(body.as_bytes(), next).unwrap_or(length);
    assert!(content.len() == end - start);
    assert!(content.is_empty() || content.as_ptr() == body[start..].as_ptr());
    kani::cover!(
        content.len() == 3 && end < length,
        "a section inside the body"
    );
    kani::cover!(
        next == offsets.len() && !content.is_empty(),
        "the last section"
    );
    kani::cover!(content.is_empty(), "an empty section");
}
