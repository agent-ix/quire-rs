//! Marks of C and C++: `NAME("id", ...);` above a definition (FR-051-AC-91).
//!
//! Neither grammar reads a mark in a class body, so the marks are found in the
//! tokens of the text and taken out of it before the parse. No macro name is
//! known here: a module's form decides which marks it reads.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

use ix_trace_rs::implements;

use super::macro_names::{group_ends, is_keyword, tokens, Kind, Token};
use super::SourceAttribute;

/// The most ids that one mark holds.
const MAX_IDS: usize = 16;

/// One mark of the text.
#[derive(Debug)]
pub(super) struct Mark {
    /// The mark from its name through its semicolon, each comment as spaces.
    pub attribute: SourceAttribute,
    pub end_line: usize,
    /// The byte of the semicolon that stays in the parsed text.
    pub semicolon: Option<usize>,
}

/// The marks of one text.
#[derive(Debug, Default)]
pub(super) struct Marks {
    ranges: Vec<Range<usize>>,
    /// The marks by the byte at which the code after them starts.
    before: BTreeMap<usize, Vec<Mark>>,
}

impl Marks {
    /// The marks that stand directly before the code at `start`.
    pub(super) fn before(&self, start: usize) -> &[Mark] {
        self.before.get(&start).map_or(&[], Vec::as_slice)
    }

    /// `text`, in which these marks were found, without them. Every other byte
    /// keeps its place, and so does a semicolon that the text before can need.
    pub(super) fn blank<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.ranges.is_empty() {
            return Cow::Borrowed(text);
        }
        let mut out = String::with_capacity(text.len());
        let mut from = 0;
        for range in &self.ranges {
            out.push_str(&text[from..range.start]);
            push_spaces(&mut out, &text[range.clone()]);
            from = range.end;
        }
        out.push_str(&text[from..]);
        Cow::Owned(out)
    }
}

/// `source` as extraction parses it: without its marks.
pub(crate) fn without_marks(source: &str) -> Cow<'_, str> {
    find(source).blank(source)
}

/// Add a space for each byte of `text`, and its line ends.
fn push_spaces(out: &mut String, text: &str) {
    out.extend(text.bytes().map(|byte| match byte {
        b'\n' | b'\r' => char::from(byte),
        _ => ' ',
    }));
}

/// Whether a mark can stand at the next token.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// After the end of a statement, declaration or label.
    Start,
    /// After `}`, or a name or call without a semicolon: on a later line only,
    /// because on the same line the word can belong to what stands before it.
    NextLine,
    /// Inside a statement or declaration.
    Inside,
}

/// The marks of `text`.
#[implements("FR-051-AC-91", "FR-051-AC-92")]
pub(super) fn find(text: &str) -> Marks {
    let tokens = tokens(text);
    let ends = group_ends(&tokens);
    let mut openers = vec![None; tokens.len()];
    for (open, end) in ends.iter().enumerate() {
        if let Some(end) = *end {
            openers[end] = Some(open);
        }
    }
    let mut marks = Marks::default();
    let mut open = Vec::new();
    let mut lines = Lines {
        text,
        at: 0,
        line: 1,
    };
    let mut place = Place::Start;
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let previous = at.checked_sub(1).map(|before| tokens[before]);
        let starts_here = match place {
            Place::Start => true,
            Place::NextLine => {
                previous.is_some_and(|before| text[before.end()..token.start].contains('\n'))
            }
            Place::Inside => false,
        };
        if let Some(length) = starts_here.then(|| mark_length(&tokens[at..])).flatten() {
            let mark = &tokens[at..at + length];
            // The semicolon stays where it can be the end of what stands before.
            let semicolon = needs_semicolon(&tokens, &openers, at).then(|| mark[length - 1].start);
            let blanked = &mark[..length - usize::from(semicolon.is_some())];
            let range = token.start..mark[length - 1].end();
            open.push(Mark {
                attribute: SourceAttribute {
                    text: without_comments(text, mark),
                    line: lines.of(range.start),
                },
                end_line: lines.of(range.end),
                semicolon,
            });
            marks
                .ranges
                .push(token.start..blanked[blanked.len() - 1].end());
            place = Place::Start;
            at += length;
            continue;
        }
        if !open.is_empty() {
            marks.before.insert(token.start, std::mem::take(&mut open));
        }
        place = match token.kind {
            Kind::Directive => place,
            Kind::Mark(b';' | b'{') => Place::Start,
            Kind::Mark(b'}') => Place::NextLine,
            Kind::Mark(b':') if previous.is_some_and(is_access) => Place::Start,
            Kind::Word if place != Place::Inside && is_macro_name(token.text) => Place::NextLine,
            Kind::Word if starts_here && !is_keyword(token.text) => Place::NextLine,
            Kind::Mark(b'(')
                if place == Place::NextLine
                    && previous.is_some_and(|before| before.kind == Kind::Word) =>
            {
                Place::NextLine
            }
            _ => Place::Inside,
        };
        // Nothing in parentheses or brackets starts a declaration of the file.
        at = match (token.kind, ends[at]) {
            (Kind::Mark(b'(' | b'['), Some(end)) => end + 1,
            _ => at + 1,
        };
    }
    marks
}

/// Whether the text before the mark at `at` ends in a name, a call or the body
/// of a type, which a semicolon can have to end.
fn needs_semicolon(tokens: &[Token<'_>], openers: &[Option<usize>], at: usize) -> bool {
    let Some(before) = tokens[..at]
        .iter()
        .rposition(|token| token.kind != Kind::Directive)
    else {
        return false;
    };
    match tokens[before].kind {
        Kind::Word | Kind::Mark(b')') => true,
        // The `{` of a function body follows the `)` of its parameters.
        Kind::Mark(b'}') => openers[before]
            .and_then(|open| open.checked_sub(1))
            .is_some_and(|head| tokens[head].kind != Kind::Mark(b')')),
        _ => false,
    }
}

fn is_access(token: Token<'_>) -> bool {
    matches!(token.text, "public" | "protected" | "private")
}

/// Whether `word` is spelled as a macro is: with an upper-case letter and no
/// lower-case one.
fn is_macro_name(word: &str) -> bool {
    word.contains(char::is_uppercase) && !word.contains(char::is_lowercase)
}

/// The number of tokens of the mark that `tokens` starts with.
fn mark_length(tokens: &[Token<'_>]) -> Option<usize> {
    let [name, open, arguments @ ..] = tokens else {
        return None;
    };
    if name.kind != Kind::Word || !is_macro_name(name.text) || open.kind != Kind::Mark(b'(') {
        return None;
    }
    let pairs = arguments.as_chunks::<2>().0;
    for (index, [argument, after]) in pairs.iter().take(MAX_IDS).enumerate() {
        if !is_plain_string(*argument) {
            return None;
        }
        match after.kind {
            Kind::Mark(b',') => {}
            Kind::Mark(b')') => {
                let semicolon = 2 * index + 4;
                return (tokens.get(semicolon)?.kind == Kind::Mark(b';')).then_some(semicolon + 1);
            }
            _ => return None,
        }
    }
    None
}

/// Whether `token` is a string that is not empty and holds no escape.
fn is_plain_string(token: Token<'_>) -> bool {
    token.kind == Kind::Literal
        && token
            .text
            .strip_prefix('"')
            .and_then(|text| text.strip_suffix('"'))
            .is_some_and(|text| !text.is_empty() && !text.contains('\\'))
}

/// The text of `mark`, a run of tokens of `text`, with spaces for its comments.
fn without_comments(text: &str, mark: &[Token<'_>]) -> String {
    let mut out = String::new();
    let mut from = mark.first().map_or(0, |token| token.start);
    for token in mark {
        for char in text[from..token.start].chars() {
            out.push(if char.is_whitespace() { char } else { ' ' });
        }
        out.push_str(token.text);
        from = token.end();
    }
    out
}

/// Counts lines forward, so that the whole text is read once.
struct Lines<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl Lines<'_> {
    /// The 1-based line of the byte at `offset`, which is not before the last one.
    fn of(&mut self, offset: usize) -> usize {
        self.line += self.text[self.at..offset].matches('\n').count();
        self.at = offset;
        self.line
    }
}
