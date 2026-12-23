//! Where an edit counts its lines from, for every short text (NFR-022).

use super::body_start_offset;
use crate::parser::frontmatter::frontmatter_slices;
use ix_trace_rs::trace;

const BYTES: u32 = 10;

/// For every text of up to 10 bytes out of a letter, a dash, LF and CR, with
/// and without a byte order mark, an edit starts counting lines at the body the
/// frontmatter reader returns.
///
/// Not covered: longer texts, other characters, and a fenced block that is no
/// YAML mapping, where the parser reads the whole text as body.
#[trace("FR-022-AC-4", "NFR-022-AC-1")]
#[test]
fn an_edit_and_the_reader_agree_where_the_body_starts() {
    let (mut with_body, mut crlf, mut unclosed) = (0_u32, 0_u32, 0_u32);
    let mut text = String::new();
    for mark in ["", "\u{FEFF}"] {
        for length in 0..=BYTES {
            for mut case in 0..4_u32.pow(length) {
                text.clear();
                text.push_str(mark);
                for _ in 0..length {
                    text.push(['a', '-', '\n', '\r'][(case % 4) as usize]);
                    case /= 4;
                }
                let start = body_start_offset(&text);
                if let Some((_, body, _)) = frontmatter_slices(&text) {
                    assert_eq!(start, text.len() - body.len(), "{text:?}");
                    with_body += u32::from(!body.is_empty());
                    crlf += u32::from(text[mark.len()..].starts_with("---\r\n"));
                } else {
                    assert_eq!(start, mark.len(), "{text:?}");
                    unclosed += u32::from(text[mark.len()..].starts_with("---\n"));
                }
            }
        }
    }
    // The cases the claim is about are among the texts.
    assert!(with_body > 0 && crlf > 0 && unclosed > 0);
}
