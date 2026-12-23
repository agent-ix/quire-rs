//! Where an edit counts its lines from, for every short document (NFR-022).

use super::body_start_offset;
use crate::parser::frontmatter::{
    extract_frontmatter, frontmatter_slices, FrontmatterResult, FrontmatterStatus,
};
use ix_trace_rs::trace;

/// A fence, a mapping entry, a list item, a broken entry, a blank line and a
/// heading: together they form mappings, fenced blocks that are no mapping,
/// unclosed blocks and documents with no block.
const LINES: [&str; 6] = ["---", "a: é", "- a", "id: : x", "", "## A"];
const MOST_LINES: u32 = 5;

/// Call `check` with every document of up to [`MOST_LINES`] of [`LINES`], each
/// ended by LF or CR LF, with and without the last line ending and a byte order
/// mark. The last argument says whether the document opens with a fenced block
/// that is no mapping.
fn for_every_document(mut check: impl FnMut(&str, &FrontmatterResult, bool)) {
    let choices = 2 * LINES.len() as u32;
    let mut text = String::new();
    for mark in ["", "\u{FEFF}"] {
        for count in 0..=MOST_LINES {
            for case in 0..choices.pow(count) {
                for cut in [false, true] {
                    text.clear();
                    text.push_str(mark);
                    let mut rest = case;
                    let mut ending = "";
                    for _ in 0..count {
                        let choice = (rest % choices) as usize;
                        rest /= choices;
                        ending = ["\n", "\r\n"][choice % 2];
                        text.push_str(LINES[choice / 2]);
                        text.push_str(ending);
                    }
                    if cut {
                        text.truncate(text.len() - ending.len());
                    }
                    let read = extract_frontmatter(&text);
                    let no_mapping = read.status != FrontmatterStatus::Present
                        && frontmatter_slices(&text).is_some();
                    check(&text, &read, no_mapping);
                }
            }
        }
    }
}

/// For every document of up to 5 lines out of [`LINES`] that does not open with
/// a fenced block that is no mapping, an edit starts counting lines at the body
/// the frontmatter reader returns.
///
/// Not covered: more lines, other lines, mixed endings within one line, a line
/// that only starts with `---`, and a fenced block that is no mapping, which
/// the ignored test below holds.
#[trace("FR-022-AC-4", "NFR-022-AC-1")]
#[test]
fn an_edit_and_the_reader_agree_where_the_body_starts() {
    let (mut mappings, mut crlf, mut marked, mut unclosed) = (0_u32, 0_u32, 0_u32, 0_u32);
    for_every_document(|text, read, no_mapping| {
        if no_mapping {
            return;
        }
        assert_eq!(
            body_start_offset(text),
            text.len() - read.body.len(),
            "{text:?}"
        );
        let present = read.status == FrontmatterStatus::Present;
        mappings += u32::from(present && !read.body.is_empty());
        crlf += u32::from(present && text.contains("---\r\n"));
        marked += u32::from(present && text.starts_with('\u{FEFF}'));
        unclosed += u32::from(!present && text.starts_with("---\n"));
    });
    // The cases the claim is about are among the documents.
    assert!(mappings > 0 && crlf > 0 && marked > 0 && unclosed > 0);
}

/// The same for the documents whose leading fenced block is no mapping (empty,
/// a list, broken YAML), which the reader returns whole, as body.
#[trace("FR-006-AC-3", "FR-022-AC-4", "NFR-022-AC-1")]
#[test]
#[ignore = "PLAT-2550: below a fenced block that is no mapping, an edit lands in the wrong place"]
fn an_edit_counts_the_lines_of_a_block_that_is_no_mapping() {
    let mut blocks = 0_u32;
    for_every_document(|text, read, no_mapping| {
        if no_mapping {
            blocks += 1;
            assert_eq!(
                body_start_offset(text),
                text.len() - read.body.len(),
                "{text:?}"
            );
        }
    });
    assert!(blocks > 0);
}
