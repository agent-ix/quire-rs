//! The keys that a YAML mapping gives more than once (FR-006-AC-8).
//!
//! The reader builds each mapping as a map, so it keeps the last value of a
//! repeated key and the result no longer shows that there was another. The
//! parser's events still have every key with its line, and expand no alias.
//! That parser rejects some YAML that the reader accepts; such a text is walked
//! with the reader's own parser instead ([`walk`]).

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use ix_trace_rs::implements;
use saphyr_parser::{Event, Parser, ScalarStyle, Tag};
use serde::de::{self, DeserializeSeed, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor};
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

/// Why the parser's events gave no list of repeated keys.
#[derive(Debug)]
pub(crate) enum KeyError {
    /// The text is not well-formed to the event parser.
    Scan,
    /// The key on this line has a tag its text does not fit.
    Unfit(usize),
}

/// The repeated keys of `yaml`, whose first line is line `first_line` of its
/// file, in document order.
///
/// Two keys are the same when they have the same text as JSON keys: `1` and
/// `"1"`, `~` and `null`, a key and an alias of it. The merge key `<<` is an
/// ordinary key. A number key has the text of its value, so `1.0` is `1`. A
/// mapping or sequence used as a key has no text; the readers refuse such a
/// block.
///
/// # Errors
///
/// Returns the scan error when `yaml` is not well-formed, and the line of a key
/// whose text does not fit its tag.
#[implements("FR-006-AC-8", "FR-006-AC-9", "FR-006-AC-10", "FR-006-AC-11")]
pub(crate) fn repeated_keys(yaml: &str, first_line: usize) -> Result<Vec<RepeatedKey>, KeyError> {
    let mut repeated = Vec::new();
    let mut open: Vec<Collection> = Vec::new();
    // The key text of each anchored scalar, by anchor.
    let mut anchored: BTreeMap<usize, String> = BTreeMap::new();
    for event in Parser::new_from_str(yaml) {
        let (event, span) = event.map_err(|_| KeyError::Scan)?;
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
                if is_key && !fits_tag(&text, style, tag.as_deref()) {
                    return Err(KeyError::Unfit(first_line + span.start.line() - 1));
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

/// The line breaks of the reader that the event parser does not count.
const OTHER_BREAKS: [char; 3] = ['\u{85}', '\u{2028}', '\u{2029}'];

/// The repeated keys of a text in the eyes of its reader. A text the event
/// parser cannot read, or whose lines it counts otherwise, is walked with the
/// reader's parser, so that a text which was not checked never reads as one
/// without a repeated key.
///
/// # Errors
///
/// Returns why the keys could not be checked, for a text the reader accepts.
#[implements("FR-006-AC-8")]
pub(crate) fn checked_keys(yaml: &str, first_line: usize) -> Result<Vec<RepeatedKey>, String> {
    let unfit = |line| format!("the key on line {line} does not fit its tag");
    // Line breaks to the reader, and ordinary characters to the event parser.
    if !yaml.contains(OTHER_BREAKS) {
        match repeated_keys(yaml, first_line) {
            Ok(found) => return Ok(found),
            Err(KeyError::Unfit(line)) => return Err(unfit(line)),
            Err(KeyError::Scan) => {}
        }
    }
    // The walk sees no core tag, so the tags are read from a copy that the
    // event parser can take: the same nodes on the same lines.
    let readable = yaml.replace(OTHER_BREAKS, "\n").replace('\t', " ");
    match repeated_keys(&readable, first_line) {
        Ok(_) => {}
        Err(KeyError::Unfit(line)) => return Err(unfit(line)),
        Err(KeyError::Scan) => {
            let has_core_tag = yaml.contains("!!") || yaml.contains("tag:yaml.org");
            if has_core_tag && serde_yaml::from_str::<Value>(yaml).is_ok() {
                return Err("the tags of its keys could not be checked".to_string());
            }
        }
    }
    match walk::repeated_keys(yaml, first_line) {
        Ok(found) => Ok(found),
        // The reader refuses the text itself, with its own reason.
        Err(_) if serde_yaml::from_str::<Value>(yaml).is_err() => Ok(Vec::new()),
        Err(error) => Err(format!(
            "its keys could not be checked for repeats: {error}"
        )),
    }
}

/// The walk of a text with the reader's parser, which tells the line of a node
/// only in an error. So one pass finds the repetitions by the ordinal of each
/// key, and one pass for each of their keys stops at it to learn its line.
mod walk {
    use super::*;

    #[derive(Default)]
    struct State {
        keys: usize,
        stop_at: Option<usize>,
        path: String,
        /// `(path, ordinal of the first, ordinal of the repetition)`.
        found: Vec<(String, usize, usize)>,
    }

    fn run(yaml: &str, state: &mut State) -> Result<(), serde_yaml::Error> {
        Node(state).deserialize(serde_yaml::Deserializer::from_str(yaml))
    }

    /// The first key a JSON text gives twice in one object, as
    /// `clauses[0].title`. None for a text that is no JSON.
    pub(super) fn repeated_json_key(bytes: &[u8]) -> Option<String> {
        let mut state = State::default();
        Node(&mut state)
            .deserialize(&mut serde_json::Deserializer::from_slice(bytes))
            .ok()?;
        state.found.into_iter().next().map(|(path, _, _)| path)
    }

    pub(super) fn repeated_keys(
        yaml: &str,
        first_line: usize,
    ) -> Result<Vec<RepeatedKey>, serde_yaml::Error> {
        let mut state = State::default();
        run(yaml, &mut state)?;
        let line_of = |ordinal: usize| {
            let mut state = State {
                stop_at: Some(ordinal),
                ..State::default()
            };
            match run(yaml, &mut state) {
                Err(error) => match error.location() {
                    Some(location) => Ok(first_line + location.line() - 1),
                    None => Err(error),
                },
                Ok(()) => Err(de::Error::custom("a key was not met again")),
            }
        };
        let mut repeated: Vec<RepeatedKey> = Vec::new();
        for (path, first, again) in state.found {
            let key = RepeatedKey {
                path,
                line: line_of(again)?,
                first_line: line_of(first)?,
            };
            // An alias gives the mapping it stands for a second time.
            let is_known = repeated
                .iter()
                .any(|known| (known.line, known.first_line) == (key.line, key.first_line));
            if !is_known {
                repeated.push(key);
            }
        }
        Ok(repeated)
    }

    /// Any node.
    struct Node<'a>(&'a mut State);

    impl<'de> DeserializeSeed<'de> for Node<'_> {
        type Value = ();

        fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            deserializer.deserialize_any(self)
        }
    }

    impl<'de> Visitor<'de> for Node<'_> {
        type Value = ();

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a YAML node")
        }

        fn visit_bool<E>(self, _: bool) -> Result<(), E> {
            Ok(())
        }

        fn visit_i64<E>(self, _: i64) -> Result<(), E> {
            Ok(())
        }

        fn visit_i128<E>(self, _: i128) -> Result<(), E> {
            Ok(())
        }

        fn visit_u64<E>(self, _: u64) -> Result<(), E> {
            Ok(())
        }

        fn visit_u128<E>(self, _: u128) -> Result<(), E> {
            Ok(())
        }

        fn visit_f64<E>(self, _: f64) -> Result<(), E> {
            Ok(())
        }

        fn visit_str<E>(self, _: &str) -> Result<(), E> {
            Ok(())
        }

        fn visit_unit<E>(self) -> Result<(), E> {
            Ok(())
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
            let at = self.0.path.len();
            for index in 0.. {
                self.0.path.push_str(&format!("[{index}]"));
                let item = items.next_element_seed(Node(&mut *self.0))?;
                self.0.path.truncate(at);
                if item.is_none() {
                    break;
                }
            }
            Ok(())
        }

        fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<(), A::Error> {
            let at = self.0.path.len();
            let mut firsts: BTreeMap<String, usize> = BTreeMap::new();
            while let Some(text) = entries.next_key_seed(Key(&mut *self.0))? {
                if at > 0 {
                    self.0.path.push('.');
                }
                if let Some(text) = text {
                    self.0.path.push_str(&text);
                    let ordinal = self.0.keys;
                    match firsts.entry(text) {
                        Entry::Vacant(entry) => {
                            entry.insert(ordinal);
                        }
                        Entry::Occupied(entry) => {
                            self.0
                                .found
                                .push((self.0.path.clone(), *entry.get(), ordinal));
                        }
                    }
                }
                entries.next_value_seed(Node(&mut *self.0))?;
                self.0.path.truncate(at);
            }
            Ok(())
        }

        fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<(), A::Error> {
            let (_, value) = tagged.variant::<String>()?;
            value.newtype_variant_seed(self)
        }
    }

    /// A mapping key: its text, or none for a mapping or sequence.
    struct Key<'a>(&'a mut State);

    impl<'de> DeserializeSeed<'de> for Key<'_> {
        type Value = Option<String>;

        fn deserialize<D: de::Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> Result<Self::Value, D::Error> {
            self.0.keys += 1;
            let stops = self.0.stop_at == Some(self.0.keys);
            deserializer.deserialize_any(KeyText { stops })
        }
    }

    struct KeyText {
        stops: bool,
    }

    impl KeyText {
        fn text<E: de::Error>(&self, text: impl ToString) -> Result<Option<String>, E> {
            if self.stops {
                return Err(E::custom("the key that was looked for"));
            }
            Ok(Some(text.to_string()))
        }
    }

    impl<'de> Visitor<'de> for KeyText {
        type Value = Option<String>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a mapping key")
        }

        fn visit_bool<E: de::Error>(self, key: bool) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_i64<E: de::Error>(self, key: i64) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_i128<E: de::Error>(self, key: i128) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_u64<E: de::Error>(self, key: u64) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_u128<E: de::Error>(self, key: u128) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_f64<E: de::Error>(self, key: f64) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_str<E: de::Error>(self, key: &str) -> Result<Self::Value, E> {
            self.text(key)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            self.text("null")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self::Value, A::Error> {
            while items.next_element::<de::IgnoredAny>()?.is_some() {}
            Ok(None)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
            while entries
                .next_entry::<de::IgnoredAny, de::IgnoredAny>()?
                .is_some()
            {}
            Ok(None)
        }

        fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<Self::Value, A::Error> {
            let (_, value) = tagged.variant::<String>()?;
            value.newtype_variant_seed(Key(&mut State::default()))
        }
    }
}
/// The first key a JSON text gives twice in one object.
#[implements("FR-073-AC-16")]
pub(crate) fn repeated_json_key(bytes: &[u8]) -> Option<String> {
    walk::repeated_json_key(bytes)
}

/// Refuse a YAML text, whose first line is line `first_line` of its file, that
/// gives a key twice in one mapping, naming the key and both lines. The typed
/// readers refuse a repeated field and keep the last of two equal map entries.
pub(crate) fn refuse_repeated_keys(bytes: &[u8], first_line: usize) -> Result<(), String> {
    match keys_repeated_in(bytes, first_line)?.first() {
        Some(key) => Err(refusal(key)),
        None => Ok(()),
    }
}

/// [`checked_keys`] of a text that is refused by its reader when it is not
/// UTF-8.
pub(crate) fn keys_repeated_in(
    bytes: &[u8],
    first_line: usize,
) -> Result<Vec<RepeatedKey>, String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => checked_keys(text, first_line),
        Err(_) => Ok(Vec::new()),
    }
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
    // The reader's own value keeps `.inf` and `.nan`, which JSON has not.
    match serde_yaml::from_str::<serde_yaml::Value>(text) {
        Ok(serde_yaml::Value::Null) => "null".to_string(),
        Ok(serde_yaml::Value::Bool(value)) => value.to_string(),
        Ok(serde_yaml::Value::Number(number)) => match number.as_f64() {
            // As Quoin writes a float key: `1.0` is `1`.
            Some(float) if number.is_f64() => float.to_string(),
            _ => number.to_string(),
        },
        _ => text.to_string(),
    }
}

/// False for a plain scalar with a core-schema tag its text does not fit, by
/// the rules of the YAML reader Quoin uses.
fn fits_tag(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> bool {
    let Some(tag) = tag.filter(|tag| tag.is_yaml_core_schema()) else {
        return true;
    };
    if style != ScalarStyle::Plain {
        return true;
    }
    match tag.suffix.as_str() {
        "str" => true,
        "bool" => text.parse::<bool>().is_ok(),
        "int" => text.parse::<i64>().is_ok(),
        "float" => {
            let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
            matches!(unsigned, ".inf" | ".Inf" | ".INF")
                || matches!(text, ".nan" | ".NaN" | ".NAN")
                || (text.bytes().any(|byte| byte.is_ascii_digit()) && text.parse::<f64>().is_ok())
        }
        "null" => matches!(text, "~" | "null"),
        _ => false,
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
    use crate::parser::{extract_frontmatter, FrontmatterStatus};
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

    #[trace("FR-006-AC-10")]
    #[test]
    fn number_keys_of_one_value_are_the_same_key() {
        for yaml in ["1: a\n1.0: b\n", "0.5: a\n5e-1: b\n"] {
            assert_eq!(found(yaml).len(), 1, "{yaml}");
        }
        for yaml in ["1: a\n1.5: b\n", "\"1.0\": a\n1: b\n", ".inf: a\nnull: b\n"] {
            assert_eq!(found(yaml), [], "{yaml}");
        }
    }

    fn status(yaml: &str) -> FrontmatterStatus {
        extract_frontmatter(&format!("---\n{yaml}---\nbody\n")).status
    }

    #[trace("FR-006-AC-11")]
    #[test]
    fn a_key_that_does_not_fit_its_tag_is_refused() {
        for key in ["!!int x", "!!bool x", "!!float x", "!!null x", "!!binary x"] {
            let yaml = format!("a: 1\n{key}: 1\n");
            assert_eq!(
                checked_keys(&yaml, 1),
                Err("the key on line 2 does not fit its tag".to_string()),
                "{yaml}"
            );
        }
        // Blocks the event parser rejects: a tab after a colon, a U+2028.
        for key in ["!!binary x", "!!foo x"] {
            for yaml in [
                format!("a:\t1\n{key}: 1\n"),
                format!("a: 1\u{2028}{key}: 1\n"),
            ] {
                assert_eq!(status(&yaml), FrontmatterStatus::Malformed, "{yaml}");
            }
        }
        for yaml in [
            "!!int 1: a\n",
            "!!str x: 1\n",
            "!own x: 1\n",
            "a: !!int 1\n",
            "a: !!str x\n",
            "a:\t1\n!!str x: 1\n",
        ] {
            assert_eq!(status(yaml), FrontmatterStatus::Present, "{yaml}");
        }
        assert_eq!(status("a: !!int x\n"), FrontmatterStatus::Malformed);
        assert_eq!(checked_keys("a: !!int x\n", 1), Ok(Vec::new()));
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
