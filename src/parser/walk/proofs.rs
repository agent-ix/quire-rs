//! Bounded proofs of the fence and indentation arithmetic (NFR-022).

use super::{leading_columns, Fence, FenceKind};
use ix_trace_rs::trace;

/// Fill `bytes` with any ASCII text of any length up to its size.
fn any_line(bytes: &mut [u8]) -> &str {
    let length: usize = kani::any();
    kani::assume(length <= bytes.len());
    for byte in &mut bytes[..length] {
        *byte = kani::any();
        kani::assume(byte.is_ascii() && *byte != b'\n');
    }
    match std::str::from_utf8(&bytes[..length]) {
        Ok(line) => line,
        Err(_) => unreachable!("ASCII is UTF-8"),
    }
}

/// For every ASCII line of up to 6 bytes, indentation is counted in columns:
/// a space is one, a tab runs to the next multiple of four, and counting stops
/// at the first other byte.
///
/// Not covered: longer lines, text that is not ASCII, and text holding a line
/// feed.
#[trace("FR-007-AC-5", "NFR-022-AC-1")]
#[kani::proof]
#[kani::unwind(9)]
fn indentation_counts_columns() {
    let mut bytes = [0u8; 6];
    let line = any_line(&mut bytes);
    let (columns, width) = leading_columns(line);

    let text = line.as_bytes();
    assert!(width <= text.len());
    assert!(text.get(width).is_none_or(|b| *b != b' ' && *b != b'\t'));
    let mut expected = 0;
    for &byte in &text[..width] {
        assert!(byte == b' ' || byte == b'\t');
        expected = if byte == b'\t' {
            (expected / 4 + 1) * 4
        } else {
            expected + 1
        };
    }
    assert!(columns == expected);
    kani::cover!(columns == 5 && width == 3, "a tab after a space");
    kani::cover!(columns == 0 && !text.is_empty(), "no indentation");
}

/// For every fence of 3 to 5 marks at top level and every ASCII line of up to
/// 7 bytes: the line closes the fence exactly when it is at most three columns
/// of indentation, then at least as many of the same mark, then only white
/// space.
///
/// Not covered: longer lines, fences inside a list item.
#[trace("FR-007-AC-5", "FR-007-AC-6", "NFR-022-AC-1")]
#[kani::proof]
#[kani::unwind(10)]
fn only_an_equal_or_longer_bare_run_closes_a_fence() {
    let tilde: bool = kani::any();
    let marks: usize = kani::any();
    kani::assume((3..=5).contains(&marks));
    let fence = Fence {
        kind: if tilde {
            FenceKind::Tilde
        } else {
            FenceKind::Backtick
        },
        len: marks,
        container: 0,
        info: "",
    };
    let mut bytes = [0u8; 7];
    let line = any_line(&mut bytes);

    let closes = fence.closes(line);

    let mark = if tilde { b'~' } else { b'`' };
    let text = line.as_bytes();
    let mut at = 0;
    let mut columns = 0;
    while at < text.len() && (text[at] == b' ' || text[at] == b'\t') {
        columns = if text[at] == b'\t' {
            (columns / 4 + 1) * 4
        } else {
            columns + 1
        };
        at += 1;
    }
    let mut run = 0;
    while at < text.len() && text[at] == mark {
        run += 1;
        at += 1;
    }
    let mut bare = true;
    while at < text.len() {
        bare &= matches!(text[at], b' ' | b'\t' | b'\r' | 0x0B | 0x0C);
        at += 1;
    }
    assert!(closes == (columns <= 3 && run >= marks && bare));
    kani::cover!(closes && run > marks, "a longer run closes");
    kani::cover!(!closes && columns == 4 && run >= marks, "indented too far");
    kani::cover!(
        !closes && columns == 0 && run == marks,
        "marks with an info string"
    );
    kani::cover!(!closes && run == marks - 1 && bare, "one mark too few");
}
