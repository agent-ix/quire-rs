//! `apply_patch` — merge then validate (FR-002).
//!
//! Merge-then-validate is load-bearing: a patch that looks valid in
//! isolation can still produce an invalid *merged* shape (e.g. a
//! patch wiping a required field). The pre-compiled validator from
//! the loader (Task 005) catches the merged result.

use ix_trace_rs::implements;
use jsonschema::error::ValidationErrorKind;
use jsonschema::ValidationError;

use crate::validation_stack::validating;
use serde_json::Value;

use crate::error::QuireError;
use crate::loader::compile::{number_outside_f64_range, CompiledArchetype};
use crate::merge::deep_merge;

/// Structured JSON Schema violation returned by manifest validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaValidationDetail {
    pub path: String,
    pub message: String,
    pub schema_keyword: String,
}

/// Merge `patch` onto `current`, validate the merged value against
/// the archetype's compiled JSON Schema, and return either the
/// validated merged value or the first `SchemaViolation`.
#[implements("FR-037-AC-9")]
pub fn apply_patch(
    archetype: &CompiledArchetype,
    current: &Value,
    patch: &Value,
) -> Result<Value, QuireError> {
    let merged = deep_merge(current, patch);
    validate(archetype, &merged)?;
    Ok(merged)
}

/// Validate a fully-merged `data` value against the archetype's
/// compiled schema. Returns the *first* violation; consumers wanting
/// the full list can use [`validate_all`].
#[implements("FR-037-AC-9")]
pub fn validate(archetype: &CompiledArchetype, data: &Value) -> Result<(), QuireError> {
    if let Some(violation) = number_range_violation(&archetype.name, data) {
        return Err(violation);
    }
    match artifact_errors(archetype, data).next() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[implements("FR-037-AC-9", "FR-069-AC-49")]
fn artifact_errors<'a>(
    archetype: &'a CompiledArchetype,
    data: &'a Value,
) -> impl Iterator<Item = QuireError> + 'a {
    let validator = archetype
        .frontmatter_validator()
        .or_else(|| archetype.data_validator())
        .unwrap_or(&archetype.validator);
    let profile = data
        .as_object()
        .into_iter()
        .flat_map(move |fields| {
            crate::concept::profile_errors(archetype.carry_over.core_record, fields)
        })
        .map(|(key, message)| QuireError::SchemaViolation {
            archetype: archetype.name.clone(),
            field_path: key.to_owned(),
            expected: message,
            observed: preview_value(&data[key]),
        });
    // A migrated closed schema may also reject audience as unknown.
    // The migration diagnostic must reach first-error callers.
    let shape = crate::concept::CORE_SHAPE
        .iter_errors(data)
        .map(|e| to_schema_violation(&archetype.name, &e));
    let own = validating(data, || {
        validator
            .iter_errors(data)
            .map(|e| to_schema_violation(&archetype.name, &e))
            .collect()
    })
    .unwrap_or_else(|reason| vec![unchecked(&archetype.name, reason)]);
    profile.chain(shape).chain(own)
}

/// The violation for a value that is not validated.
fn unchecked(archetype: &str, reason: String) -> QuireError {
    QuireError::SchemaViolation {
        archetype: archetype.to_string(),
        field_path: "<root>".to_string(),
        expected: reason,
        observed: "a value that was not validated".to_string(),
    }
}

/// Validate `data` against a block-type's schema (INPUT.md block
/// model). v0.2: block_type maps 1:1 to archetype.
#[implements("FR-037-AC-9")]
pub fn validate_block(block_type: &CompiledArchetype, data: &Value) -> Result<(), QuireError> {
    if let Some(violation) = number_range_violation(&block_type.name, data) {
        return Err(violation);
    }
    validating(data, || {
        block_type
            .validator
            .validate(data)
            .map_err(|err| to_schema_violation(&block_type.name, &err))
    })
    .map_err(|reason| unchecked(&block_type.name, reason))?
}

/// Validate `data` and collect every violation as a `Vec<QuireError>`.
/// Returns `Ok(())` when valid; `Err(Vec<QuireError>)` otherwise.
#[implements("FR-037-AC-9")]
pub fn validate_all(archetype: &CompiledArchetype, data: &Value) -> Result<(), Vec<QuireError>> {
    if let Some(violation) = number_range_violation(&archetype.name, data) {
        return Err(vec![violation]);
    }
    let v: Vec<QuireError> = artifact_errors(archetype, data).collect();
    if v.is_empty() {
        Ok(())
    } else {
        Err(v)
    }
}

/// The violation for `data` holding a number with no finite `f64` form, which
/// the validator would panic on and so must not be handed.
fn number_range_violation(archetype: &str, data: &Value) -> Option<QuireError> {
    let (pointer, number) = number_outside_f64_range(data)?;
    Some(QuireError::SchemaViolation {
        archetype: archetype.to_string(),
        field_path: json_pointer_to_dotted(&pointer),
        expected: "a number in the finite f64 range".to_string(),
        observed: preview_value(&Value::Number(number.clone())),
    })
}

/// Map a `jsonschema::ValidationError` into the public
/// `QuireError::SchemaViolation` shape per NFR-005.
fn to_schema_violation(archetype: &str, err: &ValidationError<'_>) -> QuireError {
    let field_path = json_pointer_to_dotted(&err.instance_path().to_string());
    let expected = describe_expected(err);
    let observed = preview_value(err.instance());
    QuireError::SchemaViolation {
        archetype: archetype.to_string(),
        field_path,
        expected,
        observed,
    }
}

/// Convert a `jsonschema::ValidationError` into the structured shape
/// exposed by the Python manifest validator.
pub fn schema_validation_detail(err: &ValidationError<'_>) -> SchemaValidationDetail {
    SchemaValidationDetail {
        path: validation_path(err),
        message: err.to_string(),
        schema_keyword: schema_keyword(err).to_string(),
    }
}

fn validation_path(err: &ValidationError<'_>) -> String {
    let base = json_pointer_to_dotted(&err.instance_path().to_string());
    match err.kind() {
        ValidationErrorKind::Required { property } => {
            let Some(prop) = property.as_str() else {
                return base;
            };
            if base == "<root>" {
                prop.to_string()
            } else {
                format!("{base}.{prop}")
            }
        }
        _ => base,
    }
}

fn schema_keyword(err: &ValidationError<'_>) -> &'static str {
    match err.kind() {
        ValidationErrorKind::AdditionalItems { .. } => "additionalItems",
        ValidationErrorKind::AdditionalProperties { .. } => "additionalProperties",
        ValidationErrorKind::AnyOf { .. } => "anyOf",
        ValidationErrorKind::BacktrackLimitExceeded { .. } => "pattern",
        ValidationErrorKind::RegexEngineFailure { .. } => "pattern",
        ValidationErrorKind::Constant { .. } => "const",
        ValidationErrorKind::Contains => "contains",
        ValidationErrorKind::ContentEncoding { .. } => "contentEncoding",
        ValidationErrorKind::ContentMediaType { .. } => "contentMediaType",
        ValidationErrorKind::Custom { .. } => "custom",
        ValidationErrorKind::Enum { .. } => "enum",
        ValidationErrorKind::ExclusiveMaximum { .. } => "exclusiveMaximum",
        ValidationErrorKind::ExclusiveMinimum { .. } => "exclusiveMinimum",
        ValidationErrorKind::FalseSchema => "falseSchema",
        ValidationErrorKind::Format { .. } => "format",
        ValidationErrorKind::FromUtf8 { .. } => "contentEncoding",
        ValidationErrorKind::MaxItems { .. } => "maxItems",
        ValidationErrorKind::Maximum { .. } => "maximum",
        ValidationErrorKind::MaxLength { .. } => "maxLength",
        ValidationErrorKind::MaxProperties { .. } => "maxProperties",
        ValidationErrorKind::MinItems { .. } => "minItems",
        ValidationErrorKind::Minimum { .. } => "minimum",
        ValidationErrorKind::MinLength { .. } => "minLength",
        ValidationErrorKind::MinProperties { .. } => "minProperties",
        ValidationErrorKind::MultipleOf { .. } => "multipleOf",
        ValidationErrorKind::Not { .. } => "not",
        ValidationErrorKind::OneOfMultipleValid { .. } => "oneOf",
        ValidationErrorKind::OneOfNotValid { .. } => "oneOf",
        ValidationErrorKind::Pattern { .. } => "pattern",
        ValidationErrorKind::PropertyNames { .. } => "propertyNames",
        ValidationErrorKind::Required { .. } => "required",
        ValidationErrorKind::Type { .. } => "type",
        ValidationErrorKind::UnevaluatedItems { .. } => "unevaluatedItems",
        ValidationErrorKind::UnevaluatedProperties { .. } => "unevaluatedProperties",
        ValidationErrorKind::Referencing(_) => "$ref",
        ValidationErrorKind::UniqueItems => "uniqueItems",
    }
}

/// Convert a JSON Pointer (`/relationships/0/target`) to dotted form
/// (`relationships[0].target`) per NFR-005 example. An empty pointer
/// (root) yields `"<root>"`.
fn json_pointer_to_dotted(ptr: &str) -> String {
    if ptr.is_empty() {
        return "<root>".to_string();
    }
    let mut out = String::with_capacity(ptr.len());
    let parts: Vec<&str> = ptr.split('/').filter(|s| !s.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        if let Ok(n) = part.parse::<usize>() {
            out.push('[');
            out.push_str(&n.to_string());
            out.push(']');
        } else {
            if i > 0 {
                out.push('.');
            }
            // Per RFC 6901, ~1 → '/' and ~0 → '~'. Decode.
            let decoded = part.replace("~1", "/").replace("~0", "~");
            out.push_str(&decoded);
        }
    }
    if out.is_empty() {
        "<root>".to_string()
    } else {
        out
    }
}

/// Build a stable, neutral "expected" description from a validator
/// error's kind. Avoids leaking the native debug form (NFR-005-AC-2).
fn describe_expected(err: &ValidationError<'_>) -> String {
    match err.kind() {
        ValidationErrorKind::Required { property } => {
            format!("required property {property}")
        }
        ValidationErrorKind::Type { kind } => format!("type {kind:?}"),
        ValidationErrorKind::Pattern { pattern } => format!("pattern {pattern}"),
        ValidationErrorKind::Enum { options } => format!("enum {options}"),
        ValidationErrorKind::MinLength { limit } => format!("min length {limit}"),
        ValidationErrorKind::MaxLength { limit } => format!("max length {limit}"),
        ValidationErrorKind::MinItems { limit } => format!("min items {limit}"),
        ValidationErrorKind::MaxItems { limit } => format!("max items {limit}"),
        ValidationErrorKind::Minimum { limit } => format!("minimum {limit}"),
        ValidationErrorKind::Maximum { limit } => format!("maximum {limit}"),
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            format!("no additional properties (unexpected: {unexpected:?})")
        }
        ValidationErrorKind::OneOfMultipleValid { .. } => "exactly one oneOf branch".to_string(),
        ValidationErrorKind::OneOfNotValid { .. } => "exactly one oneOf branch".to_string(),
        ValidationErrorKind::AnyOf { .. } => "any of the listed schemas".to_string(),
        // Catch-all — every other variant gets a stable label without
        // leaking inner debug forms.
        _ => "schema constraint".to_string(),
    }
}

/// Render a JSON value as a compact preview suitable for the
/// `observed` slot. Truncation is the caller's responsibility (see
/// `error::format_violation`); this just gives a compact string.
fn preview_value(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        Value::Array(_) | Value::Object(_) => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::compile::{compile_schema, CompiledArchetype};
    use ix_trace_rs::trace;
    use proptest::prelude::*;
    use serde_json::json;
    use std::sync::Arc;

    fn archetype(schema: Value) -> CompiledArchetype {
        let validator = compile_schema(&schema).expect("compile");
        let raw = Arc::new(schema);
        let v = Arc::new(validator);
        CompiledArchetype {
            name: "fr".into(),
            module: "test".into(),
            raw_schema: Arc::clone(&raw),
            validator: Arc::clone(&v),
            frontmatter_schema: Some(raw),
            frontmatter_validator: Some(v),
            frontmatter_schema_documents: None,
            frontmatter_schema_path: None,
            frontmatter_schema_ref_error: None,
            data_schema: None,
            data_validator: None,
            data_schema_documents: None,
            property_field_references: Arc::new(Vec::new()),
            body_extraction: None,
            record_validation: None,
            carry_over: Default::default(),
        }
    }

    #[trace("FR-002-AC-1")]
    #[test]
    fn merge_preserves_siblings_through_apply_patch() {
        let arch = archetype(json!({
            "type": "object",
            "required": ["title", "body"],
            "properties": {
                "title": {"type": "string", "minLength": 1},
                "body": {"type": "string"}
            }
        }));
        let current = json!({"title": "old", "body": "content"});
        let patch = json!({"title": "new"});
        let out = apply_patch(&arch, &current, &patch).expect("ok");
        assert_eq!(out, json!({"title": "new", "body": "content"}));
    }

    #[trace("FR-002-AC-2")]
    // merged-shape validation catches a patch that wipes
    // a required-by-minLength field.
    #[test]
    fn merged_shape_validation_rejects_emptied_required_field() {
        let arch = archetype(json!({
            "type": "object",
            "required": ["title"],
            "properties": {"title": {"type": "string", "minLength": 1}}
        }));
        let current = json!({"title": "valid"});
        let patch = json!({"title": ""});
        let err = apply_patch(&arch, &current, &patch).expect_err("violation");
        let s = err.to_string();
        assert!(s.contains("title"), "{s}");
        assert!(
            s.contains("min length 1") || s.contains("min length"),
            "{s}"
        );
    }

    #[trace("FR-002-AC-3")]
    #[test]
    fn additional_property_is_rejected_when_disallowed() {
        let arch = archetype(json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {"title": {"type": "string"}}
        }));
        let current = json!({"title": "x"});
        let patch = json!({"unknown": "y"});
        let err = apply_patch(&arch, &current, &patch).expect_err("violation");
        let s = err.to_string();
        assert!(s.contains("unknown") || s.contains("additional"), "{s}");
    }

    #[trace("FR-002-AC-6")]
    // $defs + recursive $ref compiles and validates.
    #[test]
    fn recursive_ref_through_defs_validates_tree() {
        let schema = json!({
            "$id": "https://test/recursive",
            "$defs": {
                "node": {
                    "type": "object",
                    "required": ["name"],
                    "properties": {
                        "name": {"type": "string"},
                        "children": {
                            "type": "array",
                            "items": {"$ref": "#/$defs/node"}
                        }
                    }
                }
            },
            "$ref": "#/$defs/node"
        });
        let arch = archetype(schema);
        let good = json!({"name": "root", "children": [{"name": "kid"}]});
        let bad = json!({"name": "root", "children": [{"missing": true}]});
        assert!(apply_patch(&arch, &json!({}), &good).is_ok());
        assert!(apply_patch(&arch, &json!({}), &bad).is_err());
    }

    /// Verdict and `(path, keyword)` contract across the keyword families the
    /// archetype schemas use. Error text is not part of the contract; these
    /// rows were taken from `jsonschema` 0.18.3 and hold under 0.56 (quire-rs#429).
    #[test]
    fn violation_verdicts_paths_and_keywords_match_the_recorded_contract() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["id"],
            "properties": {
                "id": {"type": "string", "pattern": "^FR-[0-9]+$"},
                "level": {"enum": ["a", "b"]},
                "tags": {"type": "array", "items": {"type": "string"}, "minItems": 1, "uniqueItems": true},
                "n": {"type": "integer", "minimum": 1, "maximum": 5},
                "pick": {"oneOf": [{"type": "string"}, {"type": "string", "minLength": 1}]},
                "either": {"anyOf": [{"type": "string"}, {"type": "integer"}]}
            },
            "additionalProperties": false
        });
        let validator = compile_schema(&schema).expect("compile");
        let cases: Vec<(Value, Vec<(&str, &str)>)> = vec![
            (json!({"id": "FR-1"}), vec![]),
            (json!({}), vec![("id", "required")]),
            (json!({"id": "x"}), vec![("id", "pattern")]),
            (json!({"id": 3}), vec![("id", "type")]),
            (json!({"id": "FR-1", "level": "c"}), vec![("level", "enum")]),
            (
                json!({"id": "FR-1", "tags": []}),
                vec![("tags", "minItems")],
            ),
            (
                json!({"id": "FR-1", "tags": ["a", "a"]}),
                vec![("tags", "uniqueItems")],
            ),
            (
                json!({"id": "FR-1", "tags": [1]}),
                vec![("tags[0]", "type")],
            ),
            (json!({"id": "FR-1", "n": 0}), vec![("n", "minimum")]),
            (json!({"id": "FR-1", "n": 6}), vec![("n", "maximum")]),
            (json!({"id": "FR-1", "pick": "s"}), vec![("pick", "oneOf")]),
            (
                json!({"id": "FR-1", "either": true}),
                vec![("either", "anyOf")],
            ),
            (
                json!({"id": "FR-1", "extra": 1}),
                vec![("<root>", "additionalProperties")],
            ),
        ];
        for (data, want) in cases {
            let mut got: Vec<(String, String)> = validator
                .iter_errors(&data)
                .map(|e| {
                    let d = schema_validation_detail(&e);
                    (d.path, d.schema_keyword)
                })
                .collect();
            got.sort();
            let mut want: Vec<(String, String)> = want
                .into_iter()
                .map(|(p, k)| (p.to_string(), k.to_string()))
                .collect();
            want.sort();
            assert_eq!(got, want, "{data}");
            assert_eq!(validator.is_valid(&data), want.is_empty(), "{data}");
        }
    }

    #[test]
    fn json_pointer_to_dotted_handles_indices_and_keys() {
        assert_eq!(
            json_pointer_to_dotted("/relationships/0/target"),
            "relationships[0].target"
        );
        assert_eq!(json_pointer_to_dotted(""), "<root>");
        assert_eq!(json_pointer_to_dotted("/title"), "title");
        // RFC 6901 escapes.
        assert_eq!(json_pointer_to_dotted("/a~1b"), "a/b");
    }

    #[test]
    fn schema_validation_detail_preserves_keyword_and_missing_field_path() {
        let schema = json!({
            "type": "object",
            "required": ["name"],
            "additionalProperties": false,
            "properties": {"name": {"type": "string"}}
        });
        let validator = compile_schema(&schema).expect("compile");
        let data = json!({"extra": true});
        let details: Vec<SchemaValidationDetail> = validator
            .iter_errors(&data)
            .map(|err| schema_validation_detail(&err))
            .collect();

        assert!(details
            .iter()
            .any(|d| { d.path == "name" && d.schema_keyword == "required" }));
        assert!(details
            .iter()
            .any(|d| { d.path == "<root>" && d.schema_keyword == "additionalProperties" }));
    }

    fn flexible_archetype() -> CompiledArchetype {
        // Schema accepts any object but pins one shape constraint
        // (`id` must be a string when present) so the validator
        // actually does work.
        archetype(json!({
            "type": "object",
            "properties": {
                "id": {"type": "string"}
            }
        }))
    }

    /// Generate small arbitrary JSON values. Bounded depth + length
    /// to keep each proptest iteration cheap.
    fn any_json() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i64>().prop_map(|n| json!(n)),
            "[a-zA-Z0-9 _-]{0,16}".prop_map(Value::String),
        ];
        leaf.prop_recursive(4, 32, 8, |inner| {
            prop_oneof![
                proptest::collection::vec(inner.clone(), 0..8).prop_map(Value::Array),
                proptest::collection::vec(("[a-z]{1,6}", inner), 0..8).prop_map(|kvs| {
                    let mut m = serde_json::Map::new();
                    for (k, v) in kvs {
                        m.insert(k, v);
                    }
                    Value::Object(m)
                }),
            ]
        })
    }

    proptest! {
        // apply_patch never panics on arbitrary input.
        // Outcome may be Ok(_) or Err(SchemaViolation); both are fine
        // — the AC is "no panic".
        #![proptest_config(ProptestConfig::with_cases(10_000))]
        #[test]
        #[trace("FR-002-AC-4")]
        fn apply_patch_never_panics(
            current in any_json(),
            patch   in any_json(),
        ) {
            let arch = flexible_archetype();
            let _ = apply_patch(&arch, &current, &patch);
        }
    }
}
