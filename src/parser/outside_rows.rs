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
use crate::corpus::declared_tables::undecorated;
use crate::query::{is_separator_row, normalize_name, split_row_unescaped};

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
/// which are in line order. `above` is the header of the last table above
/// `lines`, for a section read in parts.
#[implements("FR-010-AC-13")]
pub(crate) fn rows_outside_tables(
    lines: &[&str],
    tables: &[TableLines],
    above: Option<&[String]>,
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
    let mut shown = shown_text(lines);
    hide_wrapped_code(&mut shown);
    hide_quoted_tables(lines, tables, above, &mut shown);
    let is_header = |index: usize| {
        shown.get(index + 1).is_some_and(|next| {
            next.as_deref()
                .is_some_and(|next| next.contains('|') && is_separator_row(next.trim()))
        })
    };
    let mut columns = above
        .map(<[String]>::len)
        .or_else(|| tables.first().map(|table| table.columns));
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
    // A list item is a row only when the row stands whole after its marker.
    let text = match list_item_content(text) {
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

/// The content after a valid bullet or ordered-list marker.
fn list_item_content(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    if matches!(bytes.first().copied(), Some(b'-' | b'*' | b'+'))
        && matches!(bytes.get(1).copied(), Some(b' ' | b'\t'))
    {
        return Some(text[2..].trim_start());
    }
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0
        || digits > 9
        || !matches!(bytes.get(digits).copied(), Some(b'.' | b')'))
        || !matches!(bytes.get(digits + 1).copied(), Some(b' ' | b'\t'))
    {
        return None;
    }
    Some(text[digits + 2..].trim_start())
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

/// Whether `text` begins and ends with a pipe, as only a row does.
fn is_bordered(text: &str) -> bool {
    text.len() > 1 && text.starts_with('|') && text.ends_with('|') && !text.ends_with("\\|")
}

/// Reduce each code span that a sentence wraps onto further lines, so that no
/// line shows a pipe of it. A bordered line is a row all the same.
fn hide_wrapped_code(shown: &mut [Option<Cow<'_, str>>]) {
    let is_text = |line: &Option<Cow<'_, str>>| {
        line.as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty() && !is_bordered(text))
            .is_some()
    };
    let mut index = 0;
    while index < shown.len() {
        let text = shown[index].as_deref().unwrap_or_default();
        let Some((open, width)) = open_code_span(text).filter(|_| is_text(&shown[index])) else {
            index += 1;
            continue;
        };
        let close = (index + 1..shown.len())
            .take_while(|&at| is_text(&shown[at]))
            .find_map(|at| Some((at, closing_run(shown[at].as_deref()?, width)?)));
        let Some((last, end)) = close else {
            index += 1;
            continue;
        };
        let kept = format!("{}x", &text[..open]);
        shown[index] = Some(Cow::Owned(kept));
        for line in &mut shown[index + 1..last] {
            *line = Some(Cow::Borrowed("x"));
        }
        let rest = shown[last]
            .as_deref()
            .map(|text| format!("x{}", &text[end..]));
        shown[last] = rest.map(Cow::Owned);
        // The rest of the last line may open another span.
        index = last;
    }
}

/// The offset and width of the backtick run in `text` that no run of its width
/// closes.
fn open_code_span(text: &str) -> Option<(usize, usize)> {
    let mut at = 0;
    while let Some(found) = text[at..].find('`') {
        let open = at + found;
        let width = backtick_run(&text[open..]);
        match closing_run(&text[open + width..], width) {
            Some(end) => at = open + width + end,
            None => return Some((open, width)),
        }
    }
    None
}

/// The columns a header names, as the readers match them: in any order, and
/// without case, spaces, hyphens, underscores, emphasis, code and link marks.
fn column_names<'a>(header: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut names: Vec<String> = header
        .into_iter()
        .map(|cell| normalize_name(undecorated(cell)).replace(['*', '`'], ""))
        .collect();
    names.sort_unstable();
    names
}

/// Hide each whole table in a block quote whose columns are not those of a
/// table of the section: it is quoted material, not rows of the section.
fn hide_quoted_tables(
    lines: &[&str],
    tables: &[TableLines],
    above: Option<&[String]>,
    shown: &mut [Option<Cow<'_, str>>],
) {
    let columns = |text: &str| column_names(&split_row_unescaped(text));
    let headers: Vec<Vec<String>> = tables
        .iter()
        .filter_map(|table| lines.get(table.header).map(|line| columns(line)))
        .chain(above.map(column_names))
        .collect();
    if headers.is_empty() {
        return;
    }
    let is_quoted_row = |shown: &[Option<Cow<'_, str>>], at: usize| {
        lines.get(at).is_some_and(|line| unquoted(line).is_some())
            && shown[at].as_deref().is_some_and(|text| text.contains('|'))
    };
    let mut index = 0;
    while index + 1 < lines.len() {
        let whole = is_quoted_row(shown, index)
            && is_quoted_row(shown, index + 1)
            && shown[index + 1]
                .as_deref()
                .is_some_and(|text| is_separator_row(text.trim()));
        let header = shown[index].as_deref().map(columns).unwrap_or_default();
        if !whole || headers.contains(&header) {
            index += 1;
            continue;
        }
        while is_quoted_row(shown, index) {
            shown[index] = None;
            index += 1;
        }
    }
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
pub(crate) fn without_comments(text: &str, closed_later: bool) -> (Cow<'_, str>, bool) {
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
            ("\nIt`s\n| s2 | b | failed |\nit`s", "| s2 | b | failed |"),
            ("\n1. | s2 | b | failed |", "1. | s2 | b | failed |"),
        ] {
            assert_eq!(outside(after), [row], "{after}");
        }
        for header in [
            "| Step | Task | Result |",
            "| step | task | result |",
            "| Step | Task | **Result** |",
            "| _Step_ | _Task_ | _Result_ |",
            "| `Step` | [Task](#t) | **[Re-sult][r]** |",
            "| Result | Step | Task |",
            "step | task | result",
        ] {
            let quoted = format!("\n> {header}\n> |---|---|---|\n> | s2 | b | failed |");
            let rows = [format!("> {header}"), "> | s2 | b | failed |".to_string()];
            assert_eq!(outside(&quoted), rows, "{header}");
        }
        let lost = "s1 | passed\n---|---\n";
        let lines: Vec<&str> = lost.split('\n').collect();
        assert_eq!(rows_outside_tables(&lines, &[], None), [0]);
        let header = ["A", "B"].map(str::to_string);
        assert_eq!(rows_outside_tables(&["a | b"], &[], Some(&header)), [0]);
        let same = ["> | _a_ | b |", "> |---|---|", "> | c | d |"];
        assert_eq!(rows_outside_tables(&same, &[], Some(&header)), [0, 2]);
        let quoted = ["> | C | D |", "> |---|---|", "> | c | d |"];
        assert!(rows_outside_tables(&quoted, &[], Some(&header)).is_empty());
        assert_eq!(rows_outside_tables(&quoted, &[], None), [0, 2]);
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
            "\nThe set is `forall | exists | map |\ncount` and `x\n|| y | z\n|| w`.",
            "\n> | Kind | Before | After |\n> |---|---|---|\n> | all | 3 | 5 |",
            "- run a | b",
            "\n- run a | b | c",
            "\n1. s2 | b | failed",
        ] {
            assert_eq!(outside(after), Vec::<String>::new(), "{after}");
        }
    }
}
