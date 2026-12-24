//! The `#if` branches of a C# file (FR-051-AC-96).
//!
//! The grammar reads the first branch of each `#if` as code, whatever its
//! condition, and passes over the others. So the branches are chosen here, and
//! the grammar gets a text of the same length without any `#if`.

use std::collections::BTreeMap;
use std::ops::Range;

use ix_trace_rs::implements;

/// How a piece of the source is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    Code,
    /// A `#if`, `#elif`, `#else` or `#endif` line, or code that no build compiles.
    Blank,
    /// Code that another readable branch of the same `#if` stands before.
    Later,
}

/// What encloses the text at one place.
#[derive(Debug, Clone, Copy)]
struct Context {
    /// No build compiles it.
    dead: bool,
    /// Every build compiles it.
    certain: bool,
    /// See [`Piece::Later`].
    later: bool,
}

/// A `#if` that is still open.
struct Open {
    line: usize,
    outer: Context,
    now: Context,
    /// Whether an earlier branch is the compiled one, where that is decided.
    taken: Option<bool>,
    /// Whether an earlier branch is readable.
    has_read: bool,
    /// Whether two of its branches are readable.
    has_two: bool,
    has_else: bool,
    /// The [`Branches::splits`] of this `#if`.
    splits: Vec<usize>,
}

/// The branches of one file.
#[derive(Default)]
pub(super) struct Branches {
    pieces: Vec<(Range<usize>, Piece)>,
    /// Where each branch starts, and where its `#if` ends when more than one of
    /// its branches is readable, or 0.
    splits: Vec<(usize, usize)>,
    /// The line and text of each `#elif` or `#else` that opens a later branch.
    pub(super) later: Vec<(usize, String)>,
}

impl Branches {
    /// Find the branches of `source`, or say why it cannot be read whole.
    #[implements("FR-051-AC-96", "FR-051-AC-97")]
    pub(super) fn read(source: &str) -> Result<Self, String> {
        let mut found = Self::default();
        let mut open: Vec<Open> = Vec::new();
        let mut names: BTreeMap<&str, Option<bool>> = BTreeMap::new();
        let (mut at, mut line) = (0, 1);
        while at < source.len() {
            let now = open.last().map_or(
                Context {
                    dead: false,
                    certain: true,
                    later: false,
                },
                |open| open.now,
            );
            let end = source[at..]
                .find('\n')
                .map_or(source.len(), |found| at + found + 1);
            let text =
                source[at..end].trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            let Some(directive) = text.strip_prefix('#') else {
                let end = if now.dead {
                    end
                } else {
                    end_of_code(source, at)
                };
                found.pieces.push((
                    at..end,
                    match now {
                        Context { dead: true, .. } => Piece::Blank,
                        Context { later: true, .. } => Piece::Later,
                        _ => Piece::Code,
                    },
                ));
                line += source[at..end].matches('\n').count();
                at = end;
                continue;
            };
            let directive = directive.split("//").next().unwrap_or_default().trim();
            let word = directive
                .split(|c: char| !c.is_ascii_alphabetic())
                .next()
                .unwrap_or_default();
            let rest = directive[word.len()..].trim();
            let mut piece = Piece::Blank;
            match word {
                "if" => {
                    let condition = decide(rest, &names);
                    let mut chain = Open {
                        line,
                        outer: now,
                        now,
                        taken: Some(false),
                        has_read: false,
                        has_two: false,
                        has_else: false,
                        splits: Vec::new(),
                    };
                    chain.enter(condition);
                    found.split(at, &mut chain);
                    open.push(chain);
                }
                "elif" | "else" => {
                    let chain = open
                        .last_mut()
                        .filter(|chain| !chain.has_else)
                        .ok_or_else(|| format!("line {line}: `#{word}` without its `#if`"))?;
                    chain.has_else = word == "else";
                    chain.enter(if chain.has_else {
                        Some(true)
                    } else {
                        decide(rest, &names)
                    });
                    found.split(at, chain);
                    if chain.now.later && !chain.outer.later && !chain.now.dead {
                        found.later.push((line, format!("#{directive}")));
                    }
                }
                "endif" => {
                    let chain = open
                        .pop()
                        .ok_or_else(|| format!("line {line}: `#endif` without its `#if`"))?;
                    if chain.has_two {
                        for split in &chain.splits {
                            found.splits[*split].1 = at;
                        }
                    }
                }
                _ => {
                    if !now.dead {
                        if matches!(word, "define" | "undef") {
                            names.insert(rest, now.certain.then_some(word == "define"));
                        }
                        piece = if now.later { Piece::Later } else { Piece::Code };
                    }
                }
            }
            found.pieces.push((at..end, piece));
            line += 1;
            at = end;
        }
        match open.last() {
            Some(chain) => Err(format!("line {}: `#if` without its `#endif`", chain.line)),
            None => Ok(found),
        }
    }

    fn split(&mut self, at: usize, chain: &mut Open) {
        chain.splits.push(self.splits.len());
        self.splits.push((at, 0));
    }

    /// `source` with what is not read as spaces, lines and offsets kept. `all` keeps
    /// every readable branch, and otherwise the first of each `#if` is kept.
    pub(super) fn text(&self, source: &str, all: bool) -> String {
        let mut text = String::with_capacity(source.len());
        for (range, piece) in &self.pieces {
            let part = &source[range.clone()];
            if *piece == Piece::Code || (all && *piece == Piece::Later) {
                text.push_str(part);
            } else {
                text.extend(part.bytes().map(|byte| match byte {
                    b'\n' | b'\r' => char::from(byte),
                    _ => ' ',
                }));
            }
        }
        text
    }

    /// Whether `start` and `name` of one declaration are not in the same branches,
    /// where another readable branch could hold the declaration that `start`
    /// belongs to.
    pub(super) fn part(&self, start: usize, name: usize) -> bool {
        let from = self.splits.partition_point(|(at, _)| *at < start);
        self.splits[from..]
            .iter()
            .take_while(|(at, _)| *at < name)
            .any(|(_, end)| *end > name)
    }
}

impl Open {
    /// Go into the next branch, which has `condition`.
    fn enter(&mut self, condition: Option<bool>) {
        let compiled = both(self.taken.map(|taken| !taken), condition);
        let dead = self.outer.dead || compiled == Some(false);
        self.now = Context {
            dead,
            certain: self.outer.certain && compiled == Some(true),
            later: self.outer.later || (!dead && self.has_read),
        };
        self.has_two |= !dead && self.has_read;
        self.has_read |= !dead;
        self.taken = both(
            self.taken.map(|taken| !taken),
            condition.map(|value| !value),
        )
        .map(|neither| !neither);
    }
}

/// `a && b`, where `None` is not decided.
fn both(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// Whether every value is true, where `None` is not decided.
fn all(values: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let mut all = Some(true);
    for value in values {
        all = both(all, value);
    }
    all
}

/// The value of a condition that is the same in every build. Parentheses around more
/// than one operand, `==` and `!=` leave it undecided.
#[implements("FR-051-AC-96")]
fn decide(condition: &str, names: &BTreeMap<&str, Option<bool>>) -> Option<bool> {
    if condition.contains('(') && condition.contains(['&', '|']) {
        return None;
    }
    let operand = |text: &str| {
        let name = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '!' | '(' | ')'));
        let value = match name {
            "true" => Some(true),
            "false" => Some(false),
            _ => names.get(name).copied().flatten(),
        };
        let negated = text.matches('!').count() % 2 == 1;
        value.map(|value| value != negated)
    };
    let fails = |term: &str| all(term.split("&&").map(operand)).map(|holds| !holds);
    all(condition.split("||").map(fails)).map(|none_holds| !none_holds)
}

/// How an interpolated string is written.
#[derive(Clone, Copy)]
struct Interpolated {
    verbatim: bool,
    /// The quotes of a raw string, or 1.
    quotes: usize,
    /// The braces that open a hole of a raw string, or 1.
    braces: usize,
}

/// A hole of an interpolated string, which holds code.
struct Hole {
    of: Interpolated,
    /// The brackets that are open inside it.
    depth: usize,
}

/// The end of the line of code at `at`, after every string and comment that starts on
/// it: a line inside one of them holds no directive. The holes of an interpolated
/// string are read as code, on a stack of their own however deep they nest.
#[implements("FR-051-AC-96")]
fn end_of_code(source: &str, mut at: usize) -> usize {
    let bytes = source.as_bytes();
    let after = |from: usize, text: &str| {
        let found = source[from..].find(text);
        found.map_or(source.len(), |found| from + found + text.len())
    };
    let mut holes: Vec<Hole> = Vec::new();
    while at < bytes.len() {
        match bytes[at] {
            b'\n' if holes.is_empty() => return at + 1,
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                if holes.is_empty() {
                    return after(at, "\n");
                }
                at = after(at, "\n");
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => at = after(at + 2, "*/"),
            b'\'' => at = end_of_quoted(bytes, at),
            b'"' => {
                let quotes = run(bytes, at, b'"');
                let prefix = bytes[..at]
                    .iter()
                    .rev()
                    .take_while(|byte| matches!(byte, b'@' | b'$'));
                let (mut verbatim, mut dollars) = (false, 0);
                for byte in prefix {
                    verbatim |= *byte == b'@';
                    dollars += usize::from(*byte == b'$');
                }
                let raw = !verbatim && quotes >= 3;
                if dollars > 0 {
                    let of = Interpolated {
                        verbatim,
                        quotes: if raw { quotes } else { 1 },
                        braces: if raw { dollars } else { 1 },
                    };
                    at = string_text(bytes, at + of.quotes, of, &mut holes);
                } else if verbatim {
                    at = end_of_verbatim(bytes, at);
                } else if raw {
                    at = after(at + quotes, &source[at..at + quotes]);
                } else {
                    at = end_of_quoted(bytes, at);
                }
            }
            byte => {
                at += 1;
                let Some(hole) = holes.last_mut() else {
                    continue;
                };
                match byte {
                    b'{' | b'(' | b'[' => hole.depth += 1,
                    b')' | b']' => hole.depth = hole.depth.saturating_sub(1),
                    b'}' if hole.depth > 0 => hole.depth -= 1,
                    // The format of a hole is text up to its `}`.
                    b':' if hole.depth == 0 && bytes.get(at) == Some(&b':') => at += 1,
                    b':' if hole.depth == 0 => {
                        let end = bytes[at..].iter().position(|byte| *byte == b'}');
                        at = end.map_or(bytes.len(), |end| at + end);
                    }
                    b'}' => {
                        let of = hole.of;
                        holes.pop();
                        at += run(bytes, at, b'}').min(of.braces - 1);
                        at = string_text(bytes, at, of, &mut holes);
                    }
                    _ => {}
                }
            }
        }
    }
    bytes.len()
}

/// How often `byte` stands in a row at `at`.
fn run(bytes: &[u8], at: usize, byte: u8) -> usize {
    let rest = bytes.get(at..).unwrap_or_default();
    rest.iter().take_while(|next| **next == byte).count()
}

/// The end of the text of the interpolated string `of`, from `at` on: after its
/// closing quote, or after the braces of its next hole, which is put on `holes`.
fn string_text(bytes: &[u8], mut at: usize, of: Interpolated, holes: &mut Vec<Hole>) -> usize {
    let raw = of.quotes > 1;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'"' if raw => {
                let quotes = run(bytes, at, b'"');
                at += quotes;
                if quotes >= of.quotes {
                    return at;
                }
            }
            b'{' if raw => {
                let braces = run(bytes, at, b'{');
                at += braces;
                if braces >= of.braces {
                    holes.push(Hole { of, depth: 0 });
                    return at;
                }
            }
            b'"' if of.verbatim && bytes.get(at + 1) == Some(&b'"') => at += 2,
            b'"' => return at + 1,
            b'{' if !raw && bytes.get(at + 1) == Some(&b'{') => at += 2,
            b'{' => {
                holes.push(Hole { of, depth: 0 });
                return at + 1;
            }
            b'\\' if !raw && !of.verbatim && bytes.get(at + 1) != Some(&b'\n') => at += 2,
            // Unterminated: the code after it is read as code.
            b'\n' if !raw && !of.verbatim => return at,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// The end of a string or character that ends on its line.
fn end_of_quoted(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'\n' => return at,
            b'\\' if bytes.get(at + 1).is_some_and(|next| *next != b'\n') => at += 2,
            byte if *byte == bytes[start] => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// The end of a verbatim string, in which `""` is a quote.
fn end_of_verbatim(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while at < bytes.len() {
        match (bytes[at], bytes.get(at + 1)) {
            (b'"', Some(b'"')) => at += 2,
            (b'"', _) => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}
