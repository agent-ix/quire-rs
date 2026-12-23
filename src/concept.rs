//! The embedded, open CoreRecord and the OKF concept fields (FR-037).
//! Validate the complete input once, independently of local schema closure.

use ix_trace_rs::implements;
use std::sync::LazyLock;

use jsonschema::Validator;
use serde_json::{json, Map, Value};

use crate::finding::FindingSource;
use crate::loader::compile::{schema_options, CompiledArchetype};
use crate::validate_document::{ValidationError, ValidationReason};

static CORE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(agent_ix_semantic_schema::CORE_RECORD).expect("embedded CoreRecord JSON")
});

#[derive(Debug, PartialEq, Eq)]
struct Profile {
    pin: Value,
    classification: Vec<String>,
}

impl Profile {
    #[implements("FR-069-AC-48")]
    fn embedded(text: &str) -> Self {
        let mut identity: Value = serde_json::from_str(text).expect("embedded profile JSON");
        let classification = identity
            .as_object_mut()
            .expect("profile object")
            .remove("classification")
            .expect("profile classification list");
        let version = CORE["$id"]
            .as_str()
            .and_then(|id| id.rsplit('/').nth(1))
            .expect("versioned CoreRecord identifier");
        Self {
            pin: json!({"version":version,"profile":identity}),
            classification: serde_json::from_value(classification).expect("profile string values"),
        }
    }
}

static PROFILES: LazyLock<[Profile; 2]> = LazyLock::new(|| {
    [
        Profile::embedded(agent_ix_semantic_schema::ENTERPRISE_PROFILE),
        Profile::embedded(agent_ix_semantic_schema::ENTERPRISE_PROFILE_V2),
    ]
});

/// Exact core and domain profile pin resolved from the embedded package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordPin(&'static Profile);

impl serde::Serialize for RecordPin {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.pin.serialize(serializer)
    }
}

/// A missing key uses the unpinned default. Explicit null is an invalid pin.
#[implements("FR-069-AC-48")]
pub(crate) fn read_pin<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<RecordPin>, D::Error> {
    let pin = <Value as serde::Deserialize>::deserialize(input)?;
    PROFILES
        .iter()
        .find(|profile| profile.pin == pin)
        .map(|profile| Some(RecordPin(profile)))
        .ok_or_else(|| serde::de::Error::custom("unsupported core_record version or profile"))
}

#[implements("FR-069-AC-49")]
pub(crate) fn selected_pin(
    artifact: Option<&CompiledArchetype>,
    object: Option<&CompiledArchetype>,
) -> Option<RecordPin> {
    select_profile(
        artifact.and_then(|a| a.carry_over.core_record),
        object.and_then(|o| o.carry_over.core_record),
    )
}

#[implements("FR-069-AC-49")]
pub(crate) fn select_profile(
    artifact: Option<RecordPin>,
    object: Option<RecordPin>,
) -> Option<RecordPin> {
    object.or(artifact)
}

#[implements("FR-069-AC-49")]
pub(crate) fn profile_errors(
    pin: Option<RecordPin>,
    fields: &Map<String, Value>,
) -> impl Iterator<Item = (&'static str, String)> {
    let rename = (pin.is_some() && fields.contains_key("audience")).then(|| {
        (
            "audience",
            "rename `audience` to `classification`".to_string(),
        )
    });
    let invalid = pin.and_then(|RecordPin(profile)| {
        let value = fields.get("classification")?.as_str()?;
        (!profile
            .classification
            .iter()
            .any(|allowed| allowed == value))
        .then(|| {
            (
                "classification",
                format!(
                    "classification must be one of {}",
                    profile.classification.join(", ")
                ),
            )
        })
    });
    rename.into_iter().chain(invalid)
}

/// Admit metadata at the record root without modifying shared definitions.
/// A referenced record receives a private copy so a nested use of the
/// original definition still observes its unmodified closure.
#[implements("FR-037-AC-9", "FR-069-AC-50")]
pub(crate) fn closed_record_root(schema: &Value) -> Option<Value> {
    record_root_excluding_payload(schema, None)
}

#[implements("FR-037-AC-9", "FR-045-AC-7", "FR-069-AC-50")]
pub(crate) fn record_root_excluding_payload(
    schema: &Value,
    payload: Option<&Map<String, Value>>,
) -> Option<Value> {
    let mut expanded = expand_seal(schema, payload);
    let mut current = schema;
    let mut visited = std::collections::BTreeSet::new();
    let mut chain = Vec::new();
    while let Some(reference) = current.get("$ref").and_then(Value::as_str) {
        let Some((base, pointer)) = reference.split_once('#') else {
            break;
        };
        if !base.is_empty() && schema.get("$id").and_then(Value::as_str) != Some(base) {
            break;
        }
        if pointer.is_empty() || !visited.insert(pointer) {
            break;
        }
        let Some(target) = schema.pointer(pointer) else {
            break;
        };
        chain.push(target);
        current = target;
    }

    // Materialize only the changed suffix of the reference chain. Leave
    // authored definitions available to nested references and avoid cycles.
    let mut private = Vec::new();
    let mut replacement = None;
    for target in chain.into_iter().rev() {
        let mut copy = expand_seal(target, payload);
        if let Some(reference) = replacement.take() {
            copy.get_or_insert_with(|| target.clone())["$ref"] = reference;
        }
        if let Some(copy) = copy {
            let mut key = format!("x-quire-record-{}", private.len());
            while schema.get(&key).is_some() {
                key.push('_');
            }
            replacement = Some(json!(format!("#/{key}")));
            private.push((key, copy));
        }
    }
    if let Some(reference) = replacement {
        let root = expanded.get_or_insert_with(|| schema.clone());
        root["$ref"] = reference;
        root.as_object_mut()?.extend(private);
    }
    expanded
}

/// TypeSpec emits `{"not":{}}` for a closed record. Other schema-valued
/// catch-alls validate undeclared values and must still see the metadata.
#[implements("FR-037-AC-9", "FR-045-AC-7", "FR-069-AC-50")]
fn expand_seal(schema: &Value, payload: Option<&Map<String, Value>>) -> Option<Value> {
    let seal = schema
        .get("additionalProperties")
        .or_else(|| schema.get("unevaluatedProperties"))?;
    if seal != false && seal != &json!({"not":{}}) {
        return None;
    }
    let mut expanded = schema.clone();
    let properties = expanded
        .as_object_mut()?
        .entry("properties")
        .or_insert_with(|| json!({}))
        .as_object_mut()?;
    for key in core_keys() {
        if !payload.is_some_and(|explicit| explicit.contains_key(key)) {
            properties.entry(key).or_insert_with(|| json!({}));
        }
    }
    Some(expanded)
}

#[implements("FR-069-AC-50")]
pub(crate) fn core_keys() -> impl Iterator<Item = &'static String> {
    CORE["properties"]
        .as_object()
        .expect("CoreRecord properties")
        .keys()
}

/// The OKF concept schema requires a nonempty `type` for routing.
#[implements("FR-037-AC-7", "FR-037-AC-8")]
pub fn base_concept_schema() -> Value {
    let mut schema = CORE.clone();
    schema["properties"]["description"] = json!({"type":"string"});
    schema["properties"]["tags"] = json!({"type":"array","items":{"type":"string"}});
    schema
}

#[implements("FR-037-AC-7")]
fn concept_validator(mut schema: Value, require_type: bool) -> Validator {
    if !require_type {
        schema["required"] = json!([]);
    }
    schema_options(&schema, &Default::default())
        .should_validate_formats(true)
        .build(&schema)
        .expect("embedded CoreRecord and concept fields form a valid schema")
}

static BASE: LazyLock<Validator> = LazyLock::new(|| concept_validator(base_concept_schema(), true));
static SHAPE: LazyLock<Validator> =
    LazyLock::new(|| concept_validator(base_concept_schema(), false));
pub(crate) static CORE_SHAPE: LazyLock<Validator> =
    LazyLock::new(|| concept_validator(CORE.clone(), false));

/// Only omission permits the document reader's default verb.
#[implements("FR-037-AC-8")]
pub(crate) fn relationship(entry: &Value) -> Option<(&str, &str)> {
    let target = entry.get("target")?.as_str().filter(|s| !s.is_empty())?;
    let verb = match entry.get("type") {
        Some(value) => value.as_str().filter(|s| !s.is_empty())?,
        None => "references",
    };
    Some((target, verb))
}

#[implements("FR-037-AC-7", "FR-069-AC-49")]
pub(crate) fn validate_record(
    frontmatter: &Map<String, Value>,
    pin: Option<RecordPin>,
) -> Vec<ValidationError> {
    validate_with_profile(validate_concept_shape(frontmatter), frontmatter, pin)
}

/// Routing requires the discriminator even for foreign bundles.
#[implements("FR-038-AC-14")]
pub(crate) fn validate_routed_record(
    frontmatter: &Map<String, Value>,
    pin: Option<RecordPin>,
) -> Vec<ValidationError> {
    validate_with_profile(validate_base_concept(frontmatter), frontmatter, pin)
}

/// Filament payloads may use description and tags outside the OKF concept.
#[implements("FR-045-AC-7")]
pub(crate) fn validate_filament_record(
    frontmatter: &Map<String, Value>,
    pin: Option<RecordPin>,
) -> Vec<ValidationError> {
    validate_with_profile(run(&CORE_SHAPE, frontmatter), frontmatter, pin)
}

#[implements("FR-069-AC-49")]
fn validate_with_profile(
    mut errors: Vec<ValidationError>,
    frontmatter: &Map<String, Value>,
    pin: Option<RecordPin>,
) -> Vec<ValidationError> {
    errors.extend(
        profile_errors(pin, frontmatter).map(|(_, message)| ValidationError {
            message,
            line: None,
            code: ValidationReason::Frontmatter.as_str().into(),
            source: FindingSource::default(),
            reason: ValidationReason::Frontmatter,
        }),
    );
    errors
}

#[implements("FR-037-AC-7")]
fn run(validator: &'static Validator, frontmatter: &Map<String, Value>) -> Vec<ValidationError> {
    let value = Value::Object(frontmatter.clone());
    validator
        .iter_errors(&value)
        .map(|v| ValidationError {
            message: format!(
                "frontmatter: {v} (at {})",
                dotted_path(&v.instance_path().to_string())
            ),
            line: None,
            code: ValidationReason::Frontmatter.as_str().into(),
            source: FindingSource::default(),
            reason: ValidationReason::Frontmatter,
        })
        .collect()
}

/// Validate frontmatter against the base concept schema (required `type`).
///
/// Returns one [`ValidationError`] per violation (missing/empty `type`,
/// mistyped `description`/`tags`). Used where routing depends on `type`.
#[implements("FR-037-AC-7", "FR-037-AC-8")]
pub fn validate_base_concept(frontmatter: &Map<String, Value>) -> Vec<ValidationError> {
    run(&BASE, frontmatter)
}

/// Validate frontmatter against the concept **shape** schema (typing only,
/// `type` not required). Used on the per-document validation path so a
/// `--archetype`-overridden typeless document still has its `description`/
/// `tags` typed correctly.
#[implements("FR-037-AC-7", "FR-037-AC-8")]
pub fn validate_concept_shape(frontmatter: &Map<String, Value>) -> Vec<ValidationError> {
    run(&SHAPE, frontmatter)
}

/// Render a JSON Pointer instance path as a dotted field path, matching the
/// archetype frontmatter-validator surface in
/// [`crate::validate_document`].
fn dotted_path(ptr: &str) -> String {
    if ptr.is_empty() {
        "<frontmatter>".to_string()
    } else {
        ptr.trim_start_matches('/').replace('/', ".")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;

    fn fm(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[trace("FR-069-AC-49")]
    #[test]
    fn object_profile_precedes_artifact_then_local_constraints() {
        static OTHER: LazyLock<Profile> = LazyLock::new(|| {
            Profile::embedded(
                r#"{"owner":"org/module","id":"example","version":"1.0.0","classification":["other"]}"#,
            )
        });
        let artifact = Some(RecordPin(&PROFILES[0]));
        let object = Some(RecordPin(&OTHER));
        let fields = fm(json!({"classification":"other"}));
        assert!(validate_record(&fields, select_profile(artifact, object)).is_empty());
        assert_eq!(
            validate_record(&fields, select_profile(artifact, None)).len(),
            1
        );
        assert!(validate_record(&fields, select_profile(None, None)).is_empty());
    }

    #[trace("FR-037-AC-1")]
    // a minimal typed concept is valid.
    #[test]
    fn accepts_minimal_typed_concept() {
        let errors = validate_base_concept(&fm(json!({ "type": "FR" })));
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[trace("FR-037-AC-2")]
    // the optional OKF fields when well-formed.
    #[test]
    fn accepts_optional_description_and_tags() {
        let errors = validate_base_concept(&fm(json!({
            "type": "FR",
            "description": "a thing",
            "tags": ["a", "b"]
        })));
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[trace("FR-037-AC-3")]
    // `type` is required, and the error names it.
    #[test]
    fn rejects_missing_type() {
        let errors = validate_base_concept(&fm(json!({ "id": "FR-001" })));
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].reason, ValidationReason::Frontmatter);
        assert!(errors[0].message.contains("type"));
    }

    #[trace("FR-037-AC-4")]
    // an empty `type` fails `minLength`.
    #[test]
    fn rejects_empty_type() {
        let errors = validate_base_concept(&fm(json!({ "type": "" })));
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].reason, ValidationReason::Frontmatter);
    }

    #[trace("FR-037-AC-5")]
    // a non-string `description`.
    #[test]
    fn rejects_mistyped_description() {
        let errors = validate_base_concept(&fm(json!({ "type": "FR", "description": 7 })));
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("description"));
    }

    #[trace("FR-037-AC-5")]
    // a non-array `tags`.
    #[test]
    fn rejects_mistyped_tags() {
        let errors = validate_base_concept(&fm(json!({ "type": "FR", "tags": "not-an-array" })));
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("tags"));
    }

    #[trace("FR-037-AC-5")]
    // a non-string item inside `tags`.
    #[test]
    fn rejects_non_string_tag_item() {
        let errors = validate_base_concept(&fm(json!({ "type": "FR", "tags": ["ok", 3] })));
        assert_eq!(errors.len(), 1);
    }
}
