//! Lines that look like a table row and are in no table (FR-010).
//!
//! The readers of a section's tables do not agree on every line that belongs
//! to one, so each gives the lines it took; what is left is judged here, once.

use std::borrow::Cow;

use ix_trace_rs::implements;

use super::walk::{
    backtick_run, closing_run, comment_opener, list_marker, parse_heading, starts_other_block,
    FenceTracker, LineKind,
};
use crate::query::{is_separator_row, split_row_unescaped};

/// What a finding says of such a line, after "a line".
pub(crate) const OUTSIDE_TABLE: &str =
    "that looks like a table row but is in no table, so it is not read";

/// The lines a reader took as one table, as indexes into the lines it read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TableLines {
    pub header: usize,
    /// The line after the last row.
    pub end: usize,
    pub columns: usize,
}

/// The indexes of the lines that are a row outside every table of `tables`,
/// which are in line order. `columns_above` is the width of a table above
/// `lines`, for a section read in parts.
#[implements("FR-010-AC-13")]
pub(crate) fn rows_outside_tables(
    lines: &[&str],
    tables: &[TableLines],
    columns_above: Option<usize>,
) -> Vec<usize> {
    let table_at = |index: usize| {
        tables
            .iter()
            .find(|table| (table.header..table.end).contains(&index))
    };
    let has_candidate = lines
        .iter()
        .enumerate()
        .any(|(index, line)| line.contains('|') && table_at(index).is_none());
    if !has_candidate {
        return Vec::new();
    }
    let shown = shown_text(lines);
    let is_header = |index: usize| {
        shown.get(index + 1).is_some_and(|next| {
            next.as_deref()
                .is_some_and(|next| next.contains('|') && is_separator_row(next.trim()))
        })
    };
    let mut columns = columns_above.or_else(|| tables.first().map(|table| table.columns));
    // Whether a Markdown renderer adds the line to the table above it.
    let mut attached = false;
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if let Some(table) = table_at(index) {
            columns = Some(table.columns);
            attached = true;
            continue;
        }
        let Some(text) = shown[index].as_deref().map(str::trim) else {
            attached = false;
            continue;
        };
        attached = attached
            && !text.is_empty()
            && !starts_other_block(line)
            && list_marker(line).is_none();
        if looks_like_row(text, columns, attached || is_header(index)) {
            out.push(index);
        }
    }
    out
}

/// Whether `text`, a trimmed line in no table, looks like a row. In a `place`
/// where a row stands, any pipe that separates cells is enough.
fn looks_like_row(text: &str, columns: Option<usize>, place: bool) -> bool {
    if !text.contains('|') || is_separator_row(text) || parse_heading(text).is_some() {
        return false;
    }
    // A list item is a row only when the row stands whole after its bullet.
    let item = ['-', '*', '+']
        .iter()
        .find_map(|&bullet| text.strip_prefix(bullet)?.strip_prefix(' '));
    let text = match item.map(str::trim_start) {
        Some(item) if item.starts_with('|') => item,
        Some(_) => return false,
        None => text,
    };
    let bare = without_code_spans(text);
    let cells = split_row_unescaped(&bare);
    if cells.iter().all(String::is_empty) {
        return false;
    }
    let bordered = text.starts_with('|') || bare.ends_with('|') && !bare.ends_with("\\|");
    bordered || cells.len() > 1 && (place || columns == Some(cells.len()))
}

/// Each line as a page shows it: `None` in a fenced code block and in a
/// comment, else the line without the comments in it and the marks of a block
/// quote around it.
fn shown_text<'a>(lines: &[&'a str]) -> Vec<Option<Cow<'a, str>>> {
    let last_close = lines.iter().rposition(|line| line.contains("-->"));
    let mut fences = FenceTracker::default();
    // The fences of the block quote the previous line is in.
    let mut quoted: Option<FenceTracker<'a>> = None;
    let mut in_comment = false;
    lines
        .iter()
        .enumerate()
        .map(|(index, &line)| {
            let mut text = line;
            if in_comment {
                let close = line.find("-->")?;
                in_comment = false;
                text = &line[close + 3..];
            } else {
                if fences.feed(line).kind != LineKind::Outside {
                    quoted = None;
                    return None;
                }
                match unquoted(line) {
                    Some(inner) => {
                        let tracker = quoted.get_or_insert_with(FenceTracker::default);
                        if tracker.feed(inner).kind != LineKind::Outside {
                            return None;
                        }
                        text = inner;
                    }
                    None => quoted = None,
                }
            }
            let closed_later = last_close.is_some_and(|close| close > index);
            let (text, open) = without_comments(text, closed_later);
            in_comment = open;
            Some(text)
        })
        .collect()
}

/// `line` without the `>` marks it begins with; `None` when it has none.
fn unquoted(line: &str) -> Option<&str> {
    let mut inner = None;
    let mut rest = line;
    while let Some(after) = rest.trim_start().strip_prefix('>') {
        rest = after.strip_prefix(' ').unwrap_or(after);
        inner = Some(rest);
    }
    inner
}

/// `text` without its comments, and whether the last one stays open.
fn without_comments(text: &str, closed_later: bool) -> (Cow<'_, str>, bool) {
    let Some(mut open) = comment_opener(text, 0, closed_later) else {
        return (Cow::Borrowed(text), false);
    };
    let mut kept = String::new();
    let mut from = 0;
    loop {
        kept.push_str(&text[from..open]);
        let Some(close) = text[open + 4..].find("-->") else {
            return (Cow::Owned(kept), true);
        };
        from = open + 4 + close + 3;
        match comment_opener(text, from, closed_later) {
            Some(next) => open = next,
            None => break,
        }
    }
    kept.push_str(&text[from..]);
    (Cow::Owned(kept), false)
}

/// `text` with each inline code span reduced to one backtick.
fn without_code_spans(text: &str) -> Cow<'_, str> {
    if !text.contains('`') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(tick) = rest.find('`') {
        out.push_str(&rest[..tick]);
        let width = backtick_run(&rest[tick..]);
        let body = &rest[tick + width..];
        out.push('`');
        // A run with no closing run of its length opens no span.
        rest = &body[closing_run(body, width).unwrap_or(0)..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::*;

    const TABLE: &str = "| Step | Task | Result |\n|---|---|---|\n| s1 | a | passed |\n";

    /// The lines after a three-column table that are rows outside it.
    fn outside(after: &str) -> Vec<String> {
        let found = |text: &str| {
            let lines: Vec<&str> = text.split('\n').collect();
            let table = TableLines {
                header: 0,
                end: 3,
                columns: 3,
            };
            rows_outside_tables(&lines, &[table], None)
                .into_iter()
                .map(|index| lines[index].trim_end_matches('\r').to_string())
                .collect::<Vec<_>>()
        };
        let text = format!("{TABLE}{after}");
        let rows = found(&text);
        assert_eq!(rows, found(&text.replace('\n', "\r\n")), "CRLF: {after}");
        rows
    }

    #[trace("FR-010-AC-13")]
    #[test]
    fn a_row_cut_off_from_its_table_is_found() {
        for (after, row) in [
            ("\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("\nNote.\n\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("Note.\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("<!-- x -->\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("<!--\nx\n--> | s2 | failed |", "--> | s2 | failed |"),
            ("\n### More\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("\ns2 | b | failed", "s2 | b | failed"),
            ("\ns2 | failed |", "s2 | failed |"),
            ("s2 | failed", "s2 | failed"),
            ("\ns2 | `x|y` | failed", "s2 | `x|y` | failed"),
            ("\n> | s2 | b | failed |", "> | s2 | b | failed |"),
            ("\n> > s2 | b | failed", "> > s2 | b | failed"),
            ("\n    | s2 | b | failed |", "    | s2 | b | failed |"),
            ("\n```\nx\n```\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("\n> ```\n> x\n\n| s2 | failed |", "| s2 | failed |"),
            ("<!--\n```\n-->\n| s2 | failed |", "| s2 | failed |"),
            ("\u{a0}\n| s2 | b | failed |", "| s2 | b | failed |"),
            ("\n- | s2 | b | failed |", "- | s2 | b | failed |"),
            ("\n1. s2 | b | failed", "1. s2 | b | failed"),
        ] {
            assert_eq!(outside(after), [row], "{after}");
        }
        let lost = "s1 | passed\n---|---\n";
        let lines: Vec<&str> = lost.split('\n').collect();
        assert_eq!(rows_outside_tables(&lines, &[], None), [0]);
        assert_eq!(rows_outside_tables(&["a | b"], &[], Some(2)), [0]);
    }

    #[trace("FR-010-AC-13")]
    #[test]
    fn text_that_is_no_row_is_not_found() {
        for after in [
            "",
            "\nThe drill ran as planned.",
            "\nEither a | b was used.",
            "\nWe ran `a | b | c`.",
            "\nWe ran `a | b | c` and ``x | ` |``.",
            "\nWe wrote a \\| b \\| c.",
            "\nWe wrote a \\|",
            "\n### a | b | c",
            "\n|---|---|---|",
            "\n| | | |",
            "\n```\n| s2 | b | failed |\n```",
            "\n~~~md\n| s2 | b | failed |\n~~~",
            "\n- example\n\n  ```\n  | s2 | b | failed |\n  ```",
            "\n> ```\n> | s2 | b | failed |\n> ```",
            "\n<!-- | s2 | b | failed | -->",
            "\n<!--\n| s2 | b | failed |\n-->",
            "\nText <!-- | s2 |\n| s3 | b | failed | -->",
            "- run a | b",
            "\n- run a | b | c",
        ] {
            assert_eq!(outside(after), Vec::<String>::new(), "{after}");
        }
    }
}
