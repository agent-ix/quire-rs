// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Peter Krenesky <agent-ix@kindmusic.org>

//! Whether a `#[cfg(..)]` leaves an item in every test build, in some, or in
//! none (FR-051-AC-27, AC-113).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::{SourceFile, Symbol, SymbolKind};

/// A `mod name;` declaration, whose items are in another file.
#[derive(Debug, Clone)]
pub(crate) struct ModDecl {
    pub name: String,
    /// The inline modules around the declaration, outermost first.
    pub inline: Vec<String>,
    /// The file a `#[path = ".."]` names.
    pub path: Option<String>,
    /// What stands on the declaration and on everything around it.
    pub gate: Gate,
}

/// Carry each `mod` declaration's gate to the tests of the file it brings in,
/// and on through that file's own declarations. `declarations` pairs each one
/// with the file it stands in.
#[implements("FR-051-AC-27", "FR-051-AC-113")]
pub(crate) fn apply_module_gates(
    symbols: &mut [Symbol],
    files: &[SourceFile],
    declarations: &[(String, ModDecl)],
) {
    let known: BTreeSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
    // Each declared file, with every file that declares it and the gate there.
    let mut declared: BTreeMap<String, Vec<(&str, Gate)>> = BTreeMap::new();
    for (parent, declaration) in declarations {
        let found = candidates(parent, declaration)
            .into_iter()
            .find(|path| known.contains(path.as_str()) && path != parent);
        if let Some(child) = found {
            declared
                .entry(child)
                .or_default()
                .push((parent, declaration.gate));
        }
    }
    // A file is as restricted as its least restricted declaration. Gates only
    // rise from `Runs`, so this settles.
    let mut gates: BTreeMap<&str, Gate> = BTreeMap::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (child, parents) in &declared {
            let gate = parents
                .iter()
                .map(|(parent, gate)| (*gate).max(gates.get(parent).copied().unwrap_or_default()))
                .min()
                .unwrap_or_default();
            if gates.get(child.as_str()).copied().unwrap_or_default() != gate {
                gates.insert(child, gate);
                changed = true;
            }
        }
    }
    for symbol in symbols {
        if symbol.kind != SymbolKind::TestFunction {
            continue;
        }
        match gates.get(symbol.path.as_str()) {
            Some(Gate::Never) => {
                symbol.ignored = true;
                symbol.gated = false;
            }
            Some(Gate::Gated) => symbol.gated = !symbol.ignored,
            Some(Gate::Runs) | None => {}
        }
    }
}

/// The repo-relative paths `declaration`, standing in `parent`, can name, in
/// the order to try them.
fn candidates(parent: &str, declaration: &ModDecl) -> Vec<String> {
    let (directory, file) = parent.rsplit_once('/').unwrap_or(("", parent));
    let stem = file.strip_suffix(".rs").unwrap_or(file);
    let join = |parts: &[&str]| {
        let mut out: Vec<&str> = Vec::new();
        for part in parts.iter().flat_map(|part| part.split('/')) {
            match part {
                "" | "." => {}
                ".." => {
                    out.pop();
                }
                other => out.push(other),
            }
        }
        out.join("/")
    };
    let inline = declaration.inline.join("/");
    if let Some(path) = &declaration.path {
        return vec![join(&[directory, &inline, path])];
    }
    // `mod.rs`, `lib.rs`, `main.rs` and every other crate root name their
    // neighbours; any other file names what is in its own directory.
    let own = (!matches!(stem, "mod" | "lib" | "main")).then_some(stem);
    let name = &declaration.name;
    own.into_iter()
        .map(Some)
        .chain([None])
        .flat_map(|own| {
            let base = join(&[directory, own.unwrap_or_default(), &inline]);
            [
                join(&[&base, &format!("{name}.rs")]),
                join(&[&base, name, "mod.rs"]),
            ]
        })
        .collect()
}

/// How far a predicate is followed; deeper ones depend on the build.
const MAX_PREDICATE_DEPTH: usize = 32;

/// Ordered so that the stricter of two nested gates is their maximum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Gate {
    /// In every test build.
    #[default]
    Runs,
    /// In some test builds, by feature, target or custom cfg.
    Gated,
    /// In none.
    Never,
}

/// The gate of one attribute, outer, inner, or the bare `[..]` of a macro
/// body: what a `cfg` leaves compiled, and whether a `cfg_attr(.., ignore)`
/// leaves a test run.
#[implements("FR-051-AC-27", "FR-051-AC-113")]
pub(crate) fn attribute_gate(text: &str) -> Gate {
    let inner = text
        .trim_start_matches(['#', '!'])
        .trim_start()
        .strip_prefix('[')
        .and_then(|rest| rest.trim_end().strip_suffix(']'));
    let Some(inner) = inner else {
        return Gate::Runs;
    };
    let tokens = tokens(inner);
    let conditional_ignore = match tokens.first() {
        Some(Token::Word("cfg")) => false,
        Some(Token::Word("cfg_attr")) if ignores(&tokens) => true,
        _ => return Gate::Runs,
    };
    let truths = [true, false].map(|kani| {
        let mut parser = Parser {
            tokens: &tokens,
            at: 2,
            kani,
        };
        parser.predicate(0)
    });
    let holds = truths.contains(&Truth::True);
    let fails = truths.iter().all(|truth| *truth == Truth::False);
    match (holds, fails, conditional_ignore) {
        (true, _, false) | (_, true, true) => Gate::Runs,
        (_, true, false) | (true, _, true) => Gate::Never,
        _ => Gate::Gated,
    }
}

/// Whether a `cfg_attr` applies `ignore`: the word directly after a comma of
/// its own argument list.
fn ignores(tokens: &[Token<'_>]) -> bool {
    let mut depth = 0usize;
    tokens.windows(2).any(|pair| {
        match pair[0] {
            Token::Open => depth += 1,
            Token::Close => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 1 && pair == [Token::Comma, Token::Word("ignore")]
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Word(&'a str),
    Open,
    Close,
    Comma,
    /// `=`, a literal, or anything else.
    Other,
}

fn tokens(source: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut chars = source.char_indices().peekable();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    while let Some((start, c)) = chars.next() {
        match c {
            '(' => out.push(Token::Open),
            ')' => out.push(Token::Close),
            ',' => out.push(Token::Comma),
            '"' => {
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
                out.push(Token::Other);
            }
            '/' if chars.peek().is_some_and(|(_, next)| *next == '/') => {
                while chars.next().is_some_and(|(_, c)| c != '\n') {}
            }
            c if is_word(c) => {
                let mut end = start + c.len_utf8();
                while let Some((at, next)) = chars.peek().copied() {
                    if !is_word(next) {
                        break;
                    }
                    end = at + next.len_utf8();
                    chars.next();
                }
                out.push(Token::Word(source.get(start..end).unwrap_or_default()));
            }
            c if c.is_whitespace() => {}
            _ => out.push(Token::Other),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Truth {
    False,
    Unknown,
    True,
}

struct Parser<'a, 's> {
    tokens: &'a [Token<'s>],
    at: usize,
    kani: bool,
}

impl<'s> Parser<'_, 's> {
    fn peek(&self) -> Option<Token<'s>> {
        self.tokens.get(self.at).copied()
    }

    /// Read one predicate, ending at the `,` or `)` that follows it.
    fn predicate(&mut self, depth: usize) -> Truth {
        let Some(Token::Word(word)) = self.peek() else {
            self.skip();
            return Truth::Unknown;
        };
        self.at += 1;
        if self.peek() != Some(Token::Open) {
            if self.peek() == Some(Token::Other) {
                self.skip();
                return Truth::Unknown;
            }
            return match word {
                "true" | "test" => Truth::True,
                "false" => Truth::False,
                "kani" if self.kani => Truth::True,
                "kani" => Truth::False,
                _ => Truth::Unknown,
            };
        }
        if depth == MAX_PREDICATE_DEPTH {
            self.skip();
            return Truth::Unknown;
        }
        self.at += 1;
        let mut parts = Vec::new();
        while !matches!(self.peek(), None | Some(Token::Close)) {
            parts.push(self.predicate(depth + 1));
            if self.peek() == Some(Token::Comma) {
                self.at += 1;
            }
        }
        self.at += 1;
        match word {
            "any" => parts.into_iter().max_by_key(rank).unwrap_or(Truth::False),
            "all" => parts.into_iter().min_by_key(rank).unwrap_or(Truth::True),
            "not" => match parts.as_slice() {
                [Truth::True] => Truth::False,
                [Truth::False] => Truth::True,
                _ => Truth::Unknown,
            },
            _ => Truth::Unknown,
        }
    }

    /// Step over tokens up to the `,` or `)` that ends this predicate.
    fn skip(&mut self) {
        let mut depth = 0usize;
        while let Some(token) = self.peek() {
            match token {
                Token::Comma | Token::Close if depth == 0 => return,
                Token::Open => depth += 1,
                Token::Close => depth -= 1,
                _ => {}
            }
            self.at += 1;
        }
    }
}

fn rank(truth: &Truth) -> u8 {
    match truth {
        Truth::False => 0,
        Truth::Unknown => 1,
        Truth::True => 2,
    }
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::{attribute_gate, Gate};

    #[trace("FR-051-AC-27", "FR-051-AC-113")]
    #[test]
    fn cfg_predicates_read_as_runs_gated_or_never() {
        for (attribute, gate) in [
            ("#[cfg(test)]", Gate::Runs),
            ("#[cfg(kani)]", Gate::Runs),
            ("#[cfg(not(kani))]", Gate::Runs),
            ("#[cfg(any(test, feature = \"a\"))]", Gate::Runs),
            ("#![cfg(feature = \"a\")]", Gate::Gated),
            ("#[cfg(all(test, unix))]", Gate::Gated),
            ("#[cfg(not(feature = \"a\"))]", Gate::Gated),
            ("#[cfg(any())]", Gate::Never),
            ("[cfg(false)]", Gate::Never),
            ("#[cfg(not(test))]", Gate::Never),
            ("#[cfg(all(feature = \"a\", any()))]", Gate::Never),
            ("#[cfg_attr(windows, ignore)]", Gate::Gated),
            ("#[cfg_attr(test, ignore = \"x, y\")]", Gate::Never),
            ("#[cfg_attr(any(), ignore)]", Gate::Runs),
            ("#[cfg_attr(windows, derive(ignore))]", Gate::Runs),
            ("#[derive(Debug)]", Gate::Runs),
        ] {
            assert_eq!(attribute_gate(attribute), gate, "{attribute}");
        }
    }

    #[trace("FR-051-AC-113")]
    #[test]
    fn a_deeply_nested_predicate_depends_on_the_build() {
        let nested = format!("#[cfg({}test{})]", "all(".repeat(5000), ")".repeat(5000));
        assert_eq!(attribute_gate(&nested), Gate::Gated);
    }
}
