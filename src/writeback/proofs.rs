//! Bounded proof of where an edit counts its lines from (NFR-022).

use super::body_start_offset;
use crate::parser::frontmatter::frontmatter_slices;
use ix_trace_rs::trace;

const BYTES: usize = 12;

/// For every ASCII text of up to 12 bytes, with and without a byte order mark,
/// an edit starts counting lines at the body the frontmatter reader returns.
///
/// Not covered: longer texts, other non-ASCII text, and a fenced block that is
/// no YAML mapping, where the parser reads the whole text as body.
#[trace("FR-022-AC-4", "NFR-022-AC-1")]
#[kani::proof]
#[kani::unwind(17)]
fn an_edit_and_the_reader_agree_where_the_body_starts() {
    let mut bytes = [0u8; BYTES + 3];
    let marked: bool = kani::any();
    let mark = if marked { 3 } else { 0 };
    if marked {
        [bytes[0], bytes[1], bytes[2]] = [0xEF, 0xBB, 0xBF];
    }
    let length: usize = kani::any();
    kani::assume(length <= BYTES);
    for byte in &mut bytes[mark..mark + length] {
        *byte = kani::any();
        kani::assume(byte.is_ascii());
    }
    let Ok(text) = std::str::from_utf8(&bytes[..mark + length]) else {
        unreachable!("ASCII after a byte order mark is UTF-8");
    };

    let start = body_start_offset(text);

    match frontmatter_slices(text) {
        Some((_, body, _)) => {
            assert!(start == text.len() - body.len());
            kani::cover!(marked && !body.is_empty(), "a body behind a mark");
            kani::cover!(text.as_bytes()[mark + 3] == b'\r', "a CRLF fence");
        }
        None => {
            assert!(start == mark);
            kani::cover!(
                length > 3 && bytes[mark + 3] == b'\n',
                "a fence never closed"
            );
        }
    }
}
