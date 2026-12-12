//! The embedded, open CoreRecord and the OKF concept fields (FR-037).
//! Validate the complete input once, independently of local schema closure.

use ix_trace_rs::implements;
use std::sync::LazyLock;

use jsonschema::Validator;
use serde_json::{json, Map, Value};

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

static PROFILES: LazyLock<[Profile; 1]> = LazyLock::new(|| {
    [Profile::embedded(
        agent_ix_semantic_schema::ENTERPRISE_PROFILE,
    )]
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

/// Admit shared keys before root closure. The independent core check supplies
/// their constraints once, so local requirements and validators stay intact.
/// In particular this does not descend into definitions or nested objects.
#[implements("FR-069-AC-50")]
pub(crate) fn closed_record_root(schema: &Value) -> Option<Value> {
    if schema.get("additionalProperties").is_none() && schema.get("unevaluatedProperties").is_none()
    {
        return None;
    }
    let mut schema = schema.clone();
    if let Some(root) = schema.as_object_mut() {
        let properties = root.entry("properties").or_insert_with(|| json!({}));
        if let Some(properties) = properties.as_object_mut() {
            for key in core_keys() {
                properties.entry(key).or_insert_with(|| json!({}));
            }
        }
    }
    Some(schema)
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
    schema_options(&schema)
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
