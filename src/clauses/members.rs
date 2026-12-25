//! The members a clause-set file may hold (FR-073).
//!
//! The typed reader ignores a member it does not know, so a file could carry the
//! text or a title of its source and load. This check reads the whole file
//! against `schemas/input/clause-set-v1.schema.json` before the typed reader
//! does.

use std::sync::OnceLock;

use ix_trace_rs::implements;
use jsonschema::error::ValidationErrorKind;
use jsonschema::Validator;
use serde_json::Value;

use crate::parser::repeated_keys::{keys_repeated_in, repeated_json_key, RepeatedKey};

const SCHEMA: &str = include_str!("../../schemas/input/clause-set-v1.schema.json");

fn validator() -> Result<&'static Validator, String> {
    static VALIDATOR: OnceLock<Result<Validator, String>> = OnceLock::new();
    VALIDATOR
        .get_or_init(|| {
            let schema: Value = serde_json::from_str(SCHEMA).map_err(|error| error.to_string())?;
            jsonschema::options()
                .with_draft(jsonschema::Draft::Draft202012)
                .build(&schema)
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Why `bytes` may not load as a clause set, if a key is given twice or a member
/// is not declared. A text that is no JSON or YAML passes: the typed reader
/// refuses it with its own reason.
#[implements("FR-073-AC-15", "FR-073-AC-16")]
pub(super) fn check(bytes: &[u8], is_json: bool) -> Result<(), String> {
    let document: Option<Value> = if is_json {
        serde_json::from_slice(bytes).ok()
    } else {
        serde_yaml::from_slice(bytes).ok()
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
            .strip_prefix("clauses[")
            .and_then(|rest| rest.split_once(']'))
            .and_then(|(index, _)| index.parse().ok());
        return Err(match (document.as_ref(), index) {
            (Some(document), Some(index)) => {
                format!("{reason}, in {}", clause_name(document, index))
            }
            _ => reason,
        });
    }
    let Some(document) = document else {
        return Ok(());
    };
    let Some(error) = validator()?.iter_errors(&document).next() else {
        return Ok(());
    };
    let pointer = error.instance_path().to_string();
    let mut segments = pointer.split('/').skip(1);
    let place = match (
        segments.next(),
        segments.next().and_then(|s| s.parse().ok()),
    ) {
        (Some("clauses"), Some(index)) => clause_name(&document, index),
        _ => "the clause set".to_string(),
    };
    let at = if pointer.is_empty() { "/" } else { &pointer };
    Err(match error.kind() {
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            let fields: Vec<String> = unexpected.iter().map(|name| format!("{name:?}")).collect();
            format!("unknown field {} in {place} (at {at})", fields.join(", "))
        }
        _ => format!("{error} in {place} (at {at})"),
    })
}

fn clause_name(document: &Value, index: usize) -> String {
    match document["clauses"][index]["id"].as_str() {
        Some(id) => format!("clause {id:?}"),
        None => format!("the clause at index {index}"),
    }
}
