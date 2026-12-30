//! The members a clause-set or crosswalk-set file may hold (FR-073, FR-101).
//!
//! The typed reader ignores a member it does not know, so a file could carry the
//! text or a title of its source and load. This check reads the whole file
//! against its schema in `schemas/input` before the typed reader does.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::OnceLock;

use ix_trace_rs::implements;
use jsonschema::error::ValidationErrorKind;
use jsonschema::Validator;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::Value;

use super::CrosswalkRow;
use crate::parser::repeated_keys::{keys_repeated_in, repeated_json_key, RepeatedKey};

/// A kind of set file.
pub(super) struct Form {
    schema: &'static str,
    validator: OnceLock<Result<Validator, String>>,
    /// What a finding calls the file.
    name: &'static str,
    /// The member that lists the entries of the set.
    entries: &'static str,
    /// What a finding calls the entry at an index.
    entry_name: fn(&Value, usize) -> String,
    /// Where the typed reader fails in a file whose members are all declared, when
    /// the form can say more than the reader does.
    typed_fault: fn(&Value) -> Option<String>,
}

pub(super) static CLAUSE_SET: Form = Form {
    schema: include_str!("../../schemas/input/clause-set-v1.schema.json"),
    validator: OnceLock::new(),
    name: "the clause set",
    entries: "clauses",
    entry_name: clause_name,
    typed_fault: |_| None,
};

pub(super) static CROSSWALK_SET: Form = Form {
    schema: include_str!("../../schemas/input/crosswalk-set-v1.schema.json"),
    validator: OnceLock::new(),
    name: "the crosswalk set",
    entries: "rows",
    entry_name: row_name,
    typed_fault: row_fault,
};

impl Form {
    fn validator(&self) -> Result<&Validator, String> {
        self.validator
            .get_or_init(|| {
                let schema: Value =
                    serde_json::from_str(self.schema).map_err(|error| error.to_string())?;
                jsonschema::options()
                    .with_draft(jsonschema::Draft::Draft202012)
                    .build(&schema)
                    .map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// Why `bytes` may not load as a set of this form: the file cannot be read whole, a
/// key is given twice, or a member is not declared. The typed reader skips what
/// it does not know and accepts there what a full read refuses, so a file that
/// this check cannot read is refused and not left to it.
#[implements("FR-073-AC-15", "FR-073-AC-16", "FR-073-AC-18", "FR-101-AC-10")]
pub(super) fn check(form: &Form, bytes: &[u8], is_json: bool) -> Result<(), String> {
    let document: Result<Value, String> = if is_json {
        serde_json::from_slice(bytes).map_err(|error| error.to_string())
    } else {
        serde_yaml::from_slice(bytes).map_err(|error| error.to_string())
    };
    let repeated: Option<(String, String)> = if is_json {
        repeated_json_key(bytes).map(|path| {
            let reason = format!(
                "the key '{path}' is given twice in one mapping; only the last value is read"
            );
            (path, reason)
        })
    } else {
        keys_repeated_in(bytes, 1)?
            .first()
            .map(|key: &RepeatedKey| (key.path.clone(), crate::parser::repeated_keys::refusal(key)))
    };
    if let Some((path, reason)) = repeated {
        let index = path
            .strip_prefix(form.entries)
            .and_then(|rest| rest.strip_prefix('['))
            .and_then(|rest| rest.split_once(']'))
            .and_then(|(index, _)| index.parse().ok());
        return Err(match (document.as_ref(), index) {
            (Ok(document), Some(index)) => {
                format!("{reason}, in {}", (form.entry_name)(document, index))
            }
            _ => reason,
        });
    }
    let document = document.map_err(|error| {
        format!("the file cannot be read whole, so its members cannot be checked: {error}")
    })?;
    if is_json {
        Entries
            .deserialize(&mut serde_json::Deserializer::from_slice(bytes))
            .map_err(|error| error.to_string())?;
    } else {
        Entries
            .deserialize(serde_yaml::Deserializer::from_slice(bytes))
            .map_err(|error| error.to_string())?;
    }
    let Some(error) = form.validator()?.iter_errors(&document).next() else {
        return Ok(());
    };
    let pointer = error.instance_path().to_string();
    let mut segments = pointer.split('/').skip(1);
    let place = match (
        segments.next(),
        segments.next().and_then(|s| s.parse().ok()),
    ) {
        (Some(entries), Some(index)) if entries == form.entries => {
            (form.entry_name)(&document, index)
        }
        _ => form.name.to_string(),
    };
    let at = if pointer.is_empty() { "/" } else { &pointer };
    Err(match error.kind() {
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            let fields: Vec<String> = unexpected.iter().map(|name| format!("{name:?}")).collect();
            format!("unknown field {} in {place} (at {at})", fields.join(", "))
        }
        // The value may hold clause text or a rationale, so it is not shown.
        _ => format!("{} in {place} (at {at})", error.masked()),
    })
}

/// Why the typed reader refused `bytes`, which passed [`check`].
pub(super) fn typed_refusal(form: &Form, bytes: &[u8], is_json: bool, error: String) -> String {
    let document: Option<Value> = if is_json {
        serde_json::from_slice(bytes).ok()
    } else {
        serde_yaml::from_slice(bytes).ok()
    };
    document
        .and_then(|document| (form.typed_fault)(&document))
        .unwrap_or(error)
}

/// The key under which `serde_json` reads a mapping as the JSON in its string.
const RAW_VALUE_KEY: &str = "$serde_json::private::RawValue";

/// Walks every entry of a file as written. A [`Value`] keeps one of two entries
/// whose keys read as one name (`0x1` and `"0x1"`), and takes the string under
/// [`RAW_VALUE_KEY`] for the whole mapping, so neither can be checked from it.
#[derive(Clone, Copy)]
struct Entries;

impl<'de> DeserializeSeed<'de> for Entries {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Entries {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON or YAML value")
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
        while items.next_element_seed(self)?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<(), A::Error> {
        let mut names = BTreeSet::new();
        while let Some(name) = entries.next_key::<String>()? {
            if name == RAW_VALUE_KEY {
                return Err(de::Error::custom(format!(
                    "the key {name:?} is not allowed"
                )));
            }
            if let Some(name) = names.replace(name) {
                return Err(de::Error::custom(format!(
                    "the key '{name}' is given twice in one mapping"
                )));
            }
            entries.next_value_seed(self)?;
        }
        Ok(())
    }
}

fn clause_name(document: &Value, index: usize) -> String {
    match document["clauses"][index]["id"].as_str() {
        Some(id) => format!("clause {id:?}"),
        None => format!("the clause at index {index}"),
    }
}

fn row_name(document: &Value, index: usize) -> String {
    let row = &document["rows"][index];
    match (row["fromClause"].as_str(), row["toClause"].as_str()) {
        (Some(from), Some(to)) => format!("row {from:?} to {to:?}"),
        _ => format!("the row at index {index}"),
    }
}

/// The first row that the typed reader refuses, with the key of its set.
#[implements("FR-101-AC-3")]
fn row_fault(document: &Value) -> Option<String> {
    let rows = document["rows"].as_array()?;
    let (index, error) = rows.iter().enumerate().find_map(|(index, row)| {
        let error = CrosswalkRow::deserialize(row).err()?;
        // Serde says "invalid number" for a value that does not fit and does not
        // name the member.
        let strength = &row["strength"];
        let reason = match Option::<u8>::deserialize(strength) {
            Ok(_) => error.to_string(),
            Err(_) if strength.is_number() => {
                format!("the strength {strength} is no integer from 1 to 10")
            }
            Err(_) => "the strength is no integer from 1 to 10".to_string(),
        };
        Some((index, reason))
    })?;
    let part = |name: &str| document[name].as_str().unwrap_or("?");
    Some(format!(
        "crosswalk set {}/{}@{}: {}: {error}",
        part("authority"),
        part("id"),
        part("version"),
        row_name(document, index)
    ))
}
