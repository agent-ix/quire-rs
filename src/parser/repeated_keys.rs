//! The keys that a YAML mapping gives more than once (FR-006-AC-8).
//!
//! The reader builds each mapping as a map, so it keeps the last value of a
//! repeated key and the result no longer shows that there was another. The
//! parser's events still have every key with its line, and expand no alias.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use ix_trace_rs::implements;
use saphyr_parser::{Event, Parser, ScalarStyle, ScanError, Tag};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One key that its mapping has already.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RepeatedKey {
    /// The keys and sequence indexes that lead to the key, and the key itself,
    /// as `relationships[0].type`.
    pub path: String,
    /// The 1-based line of the file that gives the key again.
    pub line: usize,
    /// The 1-based line of the file that gives it first.
    pub first_line: usize,
}

impl std::fmt::Display for RepeatedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the key '{}' is given twice in one mapping, on line {} and again on line {}; only \
             the last value is read",
            self.path, self.first_line, self.line
        )
    }
}

/// A mapping or sequence that the events have opened and not closed.
enum Collection {
    Mapping {
        /// Each key so far and the line that gives it.
        lines: BTreeMap<String, usize>,
        /// The last key; blank for a key that is no scalar.
        key: String,
        is_value_next: bool,
    },
    Sequence {
        items: usize,
    },
}

impl Collection {
    /// Take the next node. Whether it is a key.
    fn take(&mut self) -> bool {
        match self {
            Self::Sequence { items } => {
                *items += 1;
                false
            }
            Self::Mapping {
                key, is_value_next, ..
            } => {
                let is_key = !*is_value_next;
                *is_value_next = is_key;
                if is_key {
                    key.clear();
                }
                is_key
            }
        }
    }

    /// Keep the key that was just taken. The line that gave it before, if one
    /// did.
    fn name(&mut self, text: String, line: usize) -> Option<usize> {
        let Self::Mapping { lines, key, .. } = self else {
            return None;
        };
        key.clone_from(&text);
        match lines.entry(text) {
            Entry::Vacant(entry) => {
                entry.insert(line);
                None
            }
            Entry::Occupied(entry) => Some(*entry.get()),
        }
    }
}

/// The repeated keys of `yaml`, whose first line is line `first_line` of its
/// file, in document order.
///
/// Two keys are the same when they have the same text as JSON keys: `1` and
/// `"1"`, `~` and `null`, a key and an alias of it. The merge key `<<` is an
/// ordinary key. A mapping or sequence used as a key has no text; the readers
/// refuse such a block.
///
/// # Errors
///
/// Returns the scan error when `yaml` is not well-formed.
#[implements("FR-006-AC-8", "FR-006-AC-9")]
pub(crate) fn repeated_keys(yaml: &str, first_line: usize) -> Result<Vec<RepeatedKey>, ScanError> {
    let mut repeated = Vec::new();
    let mut open: Vec<Collection> = Vec::new();
    // The key text of each anchored scalar, by anchor.
    let mut anchored: BTreeMap<usize, String> = BTreeMap::new();
    for event in Parser::new_from_str(yaml) {
        let (event, span) = event?;
        let text = match event {
            Event::MappingEnd | Event::SequenceEnd => {
                open.pop();
                continue;
            }
            Event::MappingStart(..) => {
                open.last_mut().map(Collection::take);
                open.push(Collection::Mapping {
                    lines: BTreeMap::new(),
                    key: String::new(),
                    is_value_next: false,
                });
                continue;
            }
            Event::SequenceStart(..) => {
                open.last_mut().map(Collection::take);
                open.push(Collection::Sequence { items: 0 });
                continue;
            }
            Event::Scalar(text, style, anchor, tag) => {
                let is_key = open.last_mut().is_some_and(Collection::take);
                if !is_key && anchor == 0 {
                    continue;
                }
                let text = key_text(&text, style, tag.as_deref());
                if anchor > 0 {
                    anchored.insert(anchor, text.clone());
                }
                is_key.then_some(text)
            }
            Event::Alias(anchor) => {
                let is_key = open.last_mut().is_some_and(Collection::take);
                anchored.get(&anchor).filter(|_| is_key).cloned()
            }
            _ => continue,
        };
        let line = first_line + span.start.line() - 1;
        let first = text.and_then(|text| open.last_mut()?.name(text, line));
        if let Some(first_line) = first {
            repeated.push(RepeatedKey {
                path: path_of(&open),
                line,
                first_line,
            });
        }
    }
    Ok(repeated)
}

/// Refuse a YAML text, whose first line is line `first_line` of its file, that
/// gives a key twice in one mapping, naming the key and both lines. The typed
/// readers refuse a repeated field and keep the last of two equal map entries.
pub(crate) fn refuse_repeated_keys(bytes: &[u8], first_line: usize) -> Result<(), String> {
    match keys_repeated_in(bytes, first_line).first() {
        Some(key) => Err(refusal(key)),
        None => Ok(()),
    }
}

/// [`repeated_keys`] of a text that is refused by its reader when it is not
/// UTF-8 or not well-formed.
pub(crate) fn keys_repeated_in(bytes: &[u8], first_line: usize) -> Vec<RepeatedKey> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| repeated_keys(text, first_line).ok())
        .unwrap_or_default()
}

/// The error of a reader that refuses a text because of `key`.
pub(crate) fn refusal(key: &RepeatedKey) -> String {
    format!(
        "the key '{}' is given twice in one mapping, on line {} and again on line {}",
        key.path, key.first_line, key.line
    )
}

/// The keys and indexes of the open collections.
fn path_of(open: &[Collection]) -> String {
    let mut path = String::new();
    for collection in open {
        match collection {
            Collection::Mapping { key, .. } => {
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
            }
            Collection::Sequence { items } => {
                path.push_str(&format!("[{}]", items.saturating_sub(1)));
            }
        }
    }
    path
}

/// The text of a scalar as a JSON key: a string as it stands, any other scalar
/// as its value is written.
fn key_text(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> String {
    let core_tag = tag
        .filter(|tag| tag.is_yaml_core_schema())
        .map(|tag| tag.suffix.as_str());
    let is_string = match core_tag {
        Some(suffix) => suffix == "str",
        None => style != ScalarStyle::Plain,
    };
    if is_string || is_plain_word(text) {
        return text.to_string();
    }
    match serde_yaml::from_str::<Value>(text) {
        Ok(Value::Null) => "null".to_string(),
        Ok(Value::Bool(value)) => value.to_string(),
        Ok(Value::Number(number)) => number.to_string(),
        _ => text.to_string(),
    }
}

/// True for a text that can be no null, boolean or number, which almost every
/// key is.
fn is_plain_word(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && !["null", "true", "false"]
            .iter()
            .any(|word| text.eq_ignore_ascii_case(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    /// `(path, first line, line)` of each repeated key.
    fn found(yaml: &str) -> Vec<(String, usize, usize)> {
        repeated_keys(yaml, 1)
            .expect("well-formed")
            .into_iter()
            .map(|key| (key.path, key.first_line, key.line))
            .collect()
    }

    #[trace("FR-006-AC-8")]
    #[test]
    fn a_repeated_key_is_found_at_any_depth() {
        for (yaml, expected) in [
            ("a: 1\nb: 2\na: 3\n", vec![("a", 1, 3)]),
            ("a: 1\na: 2\na: 3\n", vec![("a", 1, 2), ("a", 1, 3)]),
            ("m:\n  x: 1\n  x: 2\n", vec![("m.x", 2, 3)]),
            (
                "r:\n- t: 1\n- t: 1\n  u: 2\n  t: 3\n",
                vec![("r[1].t", 3, 5)],
            ),
            ("m: {x: 1, y: 2,\n  x: 3}\n", vec![("m.x", 1, 2)]),
            ("m: &m\n  x: 1\n  x: 2\nn: *m\n", vec![("m.x", 2, 3)]),
        ] {
            let expected: Vec<_> = expected
                .into_iter()
                .map(|(path, first, line)| (path.to_string(), first, line))
                .collect();
            assert_eq!(found(yaml), expected, "{yaml}");
        }
    }

    #[trace("FR-006-AC-8")]
    #[test]
    fn lines_count_with_carriage_returns_and_non_ascii_text() {
        assert_eq!(
            found("a: 1\r\nm: \"\u{e9} \u{1f300}\"\r\n# c\r\na: 2\r\n"),
            [("a".to_string(), 1, 4)]
        );
    }

    #[trace("FR-006-AC-8")]
    #[test]
    fn a_key_twice_on_one_line_is_found() {
        assert_eq!(found("m: {x: 1, x: 2}\n"), [("m.x".to_string(), 1, 1)]);
    }

    #[trace("FR-006-AC-8")]
    #[test]
    fn a_mapping_without_a_repeated_key_gives_none() {
        for yaml in [
            "",
            "a: 1\nb: 2\n",
            "a: {x: 1}\nb: {x: 1}\n",
            "- x: 1\n- x: 1\n",
            "a: a\nb: a\n",
            "a: |\n  b: 1\n  b: 2\n",
        ] {
            assert_eq!(found(yaml), [], "{yaml}");
        }
    }

    #[trace("FR-006-AC-9")]
    #[test]
    fn keys_with_one_text_are_the_same_key() {
        for yaml in [
            "1: a\n\"1\": b\n",
            "0x1: a\n1: b\n",
            "true: a\n\"true\": b\n",
            "True: a\ntrue: b\n",
            "~: a\nnull: b\n",
            "a: &k x\n*k : 1\nx: 2\n",
            "&k x: 1\n*k : 2\n",
            "!own x: 1\nx: 2\n",
            "!!str 1: a\n1: b\n",
            "<<: {a: 1}\n<<: {b: 1}\n",
        ] {
            assert_eq!(found(yaml).len(), 1, "{yaml}");
        }
        for yaml in [
            "<<: {a: 1}\na: 2\n",
            "1: a\n1.5: b\n",
            "\"~\": a\nnull: b\n",
        ] {
            assert_eq!(found(yaml), [], "{yaml}");
        }
    }
}
