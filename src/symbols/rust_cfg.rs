//! Whether a Rust attribute lets a test run, read from the source alone
//! (FR-051-AC-113).
//!
//! A `cfg` predicate is evaluated three-valued: a test build sets `test`, the
//! empty `all()` holds, the empty `any()` does not, and every atom the source
//! does not decide is unknown.

use ix_trace_rs::implements;

use super::Run;

/// The deepest predicate read; anything nested further is unknown.
const MAX_DEPTH: usize = 32;

/// What one attribute, written without its `#[` and `]`, says about whether
/// the item under it runs. `ignore` counts only on a test.
#[implements("FR-051-AC-27", "FR-051-AC-113")]
pub(super) fn attribute_run(attribute: &str, is_test: bool) -> Run {
    meta_run(&without_comments(attribute), is_test, 0)
}

/// The value of a `#[path = "..."]` attribute.
pub(super) fn path_value(attribute: &str) -> Option<&str> {
    let (name, value) = attribute.split_once('=')?;
    (name.trim() == "path").then(|| value.trim().trim_matches('"'))
}

fn meta_run(meta: &str, is_test: bool, depth: usize) -> Run {
    let (path, arguments) = split_meta(meta);
    if depth >= MAX_DEPTH {
        return Run::Gated;
    }
    match path {
        "cfg" => match arguments.as_deref() {
            Some([predicate]) => match evaluate(predicate, depth + 1) {
                Some(true) => Run::Always,
                Some(false) => Run::Never,
                None => Run::Gated,
            },
            _ => Run::Gated,
        },
        "cfg_attr" => {
            let Some([predicate, attributes @ ..]) = arguments.as_deref() else {
                return Run::Gated;
            };
            let inner = attributes
                .iter()
                .map(|attribute| meta_run(attribute, is_test, depth + 1))
                .max()
                .unwrap_or_default();
            match evaluate(predicate, depth + 1) {
                Some(true) => inner,
                Some(false) => Run::Always,
                None if inner == Run::Always => Run::Always,
                None => Run::Gated,
            }
        }
        _ if is_test && path.rsplit("::").next() == Some("ignore") => Run::Never,
        _ => Run::Always,
    }
}

fn evaluate(predicate: &str, depth: usize) -> Option<bool> {
    if depth >= MAX_DEPTH {
        return None;
    }
    let (name, arguments) = split_meta(predicate);
    let Some(arguments) = arguments else {
        return match predicate.trim() {
            "test" | "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
    };
    let mut values = arguments.iter().map(|p| evaluate(p, depth + 1));
    match name {
        "all" => values
            .try_fold(true, |all, value| match value {
                Some(false) => Err(()),
                Some(true) => Ok(all),
                None => Ok(false),
            })
            .map_or(Some(false), |all| all.then_some(true)),
        "any" => values
            .try_fold(false, |unknown, value| match value {
                Some(true) => Err(()),
                Some(false) => Ok(unknown),
                None => Ok(true),
            })
            .map_or(Some(true), |unknown| (!unknown).then_some(false)),
        // No test build sets `kani`, so `not(kani)` restricts nothing.
        "not" if arguments.iter().map(|a| a.trim()).eq(["kani"]) => Some(true),
        "not" if arguments.len() == 1 => values.next().flatten().map(|value| !value),
        _ => None,
    }
}

/// `name(a, b)` as its name and its top-level arguments; anything else is its
/// name up to a `=`, with no arguments.
fn split_meta(meta: &str) -> (&str, Option<Vec<&str>>) {
    let meta = meta.trim();
    let call = meta.strip_suffix(')').and_then(|rest| rest.split_once('('));
    match call {
        Some((name, inner)) if !name.contains(['=', '"']) => {
            (name.trim(), Some(split_arguments(inner)))
        }
        _ => (meta.split('=').next().unwrap_or(meta).trim(), None),
    }
}

/// `inner` split at its top-level commas; a comma in a string or a nested
/// list does not split.
fn split_arguments(inner: &str) -> Vec<&str> {
    let (mut arguments, mut start, mut depth) = (Vec::new(), 0usize, 0usize);
    let (mut quoted, mut escaped) = (false, false);
    for (at, c) in inner.char_indices() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                arguments.extend(inner.get(start..at));
                start = at + 1;
            }
            _ => {}
        }
    }
    arguments.extend(inner.get(start..));
    arguments.retain(|argument| !argument.trim().is_empty());
    arguments
}

/// `text` with each comment outside a string replaced by a space.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut quoted, mut escaped) = (false, false);
    while let Some(c) = chars.next() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            out.push(c);
            continue;
        }
        match (c, chars.peek()) {
            ('/', Some('/')) => {
                chars.by_ref().find(|&c| c == '\n');
                out.push(' ');
            }
            ('/', Some('*')) => {
                chars.next();
                let mut star = false;
                for c in chars.by_ref() {
                    if star && c == '/' {
                        break;
                    }
                    star = c == '*';
                }
                out.push(' ');
            }
            _ => {
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    out
}
