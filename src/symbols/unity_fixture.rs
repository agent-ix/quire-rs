//! The macros of the Unity fixture extension (FR-051-AC-104).
//!
//! The C grammar reads no `TEST(group, name) { }`, so each such head is replaced
//! by the head of a function of the same length before the parse. No macro is
//! expanded: the names are read from the tokens.

use std::borrow::Cow;
use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::c_family::blank_linkage_guards;
use super::macro_names::{tokens, Kind, Token};

/// The macros, with their number of arguments and what follows them.
const MACROS: [(&str, usize, u8); 6] = [
    ("TEST", 2, b'{'),
    ("IGNORE_TEST", 2, b'{'),
    ("TEST_SETUP", 1, b'{'),
    ("TEST_TEAR_DOWN", 1, b'{'),
    ("TEST_GROUP_RUNNER", 1, b'{'),
    ("TEST_GROUP", 1, b';'),
];

/// The macros whose definition is shared test code of a group.
pub(crate) const HOOKS: [&str; 3] = ["TEST_SETUP", "TEST_TEAR_DOWN", "TEST_GROUP_RUNNER"];

/// One definition that a fixture macro heads.
#[derive(Debug)]
pub(super) struct Fixture {
    pub macro_name: &'static str,
    pub group: String,
    /// The name of a test; the other macros have none.
    pub name: Option<String>,
}

/// Read `text`, a C file, where it includes `unity_fixture.h`: the text to parse,
/// and the definitions by the byte at which each starts. Every byte keeps its
/// place.
#[implements("FR-051-AC-104")]
pub(super) fn find(text: &str) -> (Cow<'_, str>, BTreeMap<usize, Fixture>) {
    let mut fixtures = BTreeMap::new();
    if !text.contains("unity_fixture.h") {
        return (Cow::Borrowed(text), fixtures);
    }
    // The braces of a linkage guard open no scope (FR-051-AC-68), so the scan
    // reads the text without them. Every byte keeps its place.
    let unguarded = blank_linkage_guards(text).map(|(blanked, _)| blanked);
    let tokens = tokens(unguarded.as_deref().unwrap_or(text));
    if !tokens.iter().any(|token| is_fixture_include(*token)) {
        return (Cow::Borrowed(text), fixtures);
    }
    let mut out = text.as_bytes().to_vec();
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Mark(b'{') => depth += 1,
            Kind::Mark(b'}') => depth = depth.saturating_sub(1),
            _ => {}
        }
        let starts = at.checked_sub(1).is_none_or(|before| {
            matches!(
                tokens[before].kind,
                Kind::Directive | Kind::Mark(b';' | b'}')
            )
        });
        let Some(head) = (depth == 0 && starts)
            .then(|| head(&tokens[at..]))
            .flatten()
        else {
            continue;
        };
        let end = head.last.end();
        for byte in &mut out[token.start..end] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
        // `TEST_GROUP(group);` declares only, so nothing of it stays.
        if head.last.kind == Kind::Mark(b';') {
            continue;
        }
        out[token.start..token.start + 3].copy_from_slice(b"int");
        out[head.open] = b'f';
        out[head.first] = b'(';
        out[end - 1] = b')';
        fixtures.insert(token.start, head.fixture);
    }
    match String::from_utf8(out) {
        Ok(out) => (Cow::Owned(out), fixtures),
        Err(_) => (Cow::Borrowed(text), BTreeMap::new()),
    }
}

/// `source`, a C file, as extraction parses it.
pub(crate) fn without_macros(source: &str) -> Cow<'_, str> {
    find(source).0
}

fn is_fixture_include(token: Token<'_>) -> bool {
    if token.kind != Kind::Directive {
        return false;
    }
    let directive: String = token.text.split_whitespace().collect();
    directive.starts_with("#include\"unity_fixture.h\"")
        || directive.starts_with("#include<unity_fixture.h>")
}

struct Head<'a> {
    fixture: Fixture,
    /// The bytes of the `(` and of the first argument.
    open: usize,
    first: usize,
    /// The `)`, or the `;` after it where the macro declares only.
    last: Token<'a>,
}

/// The fixture macro that `tokens` starts with, in its own shape.
fn head<'a>(tokens: &[Token<'a>]) -> Option<Head<'a>> {
    let [name, open, rest @ ..] = tokens else {
        return None;
    };
    let (macro_name, count, follows) = *MACROS.iter().find(|(known, ..)| *known == name.text)?;
    if open.kind != Kind::Mark(b'(') {
        return None;
    }
    // Words and commas in turn, then `)`.
    let arguments = rest.get(..2 * count)?;
    let (close, after) = (arguments.last()?, rest.get(2 * count)?);
    let well_formed = arguments.iter().enumerate().all(|(at, token)| {
        if at % 2 == 0 {
            token.kind == Kind::Word
        } else if at + 1 == arguments.len() {
            token.kind == Kind::Mark(b')')
        } else {
            token.kind == Kind::Mark(b',')
        }
    });
    if !well_formed || after.kind != Kind::Mark(follows) {
        return None;
    }
    Some(Head {
        fixture: Fixture {
            macro_name,
            group: arguments[0].text.to_owned(),
            name: (count == 2).then(|| arguments[2].text.to_owned()),
        },
        open: open.start,
        first: arguments[0].start,
        last: if follows == b';' { *after } else { *close },
    })
}
