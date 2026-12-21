use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ix_trace_rs::implements;
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::request::{FilterOn, PathQueryRequest, Predicate, Step};
use super::wire::{
    tokens, Direction, EvidencePremises, PathQueryError, PathQueryErrorCode, PolicyIdentity,
};
use crate::registry::Registry;
use crate::semantic::record::{schema_scalar, Scalar as SchemaScalar};

tokens! {
    /// Scalar field categories available to path predicates.
    pub enum ScalarType { String => "string", Boolean => "boolean", Integer => "integer" }
}

tokens! {
    /// Declaration sources enabled for a path family.
    pub enum Declaration { Frontmatter => "frontmatter", RelationshipRow => "relationship_row" }
}

tokens! {
    /// Minimum admitted producer classification for a path family.
    pub enum ConfidenceFloor { Declared => "declared", Verified => "verified" }
}

/// An FR-103 family declaration in `traceability.path_families`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathFamily {
    /// Relation verb in authored direction.
    pub verb: String,
    /// Allowed authoring-side types.
    pub from_types: BTreeSet<String>,
    /// Allowed authored target types.
    pub to_types: BTreeSet<String>,
    /// Permitted declaration sources.
    pub declarations: BTreeSet<Declaration>,
    /// Scalar types of occurrence metadata fields.
    pub edge_fields: BTreeMap<String, ScalarType>,
    /// Optional top-level source property holding metadata by declaration key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_field: Option<String>,
}

/// Family manifest map with declaration multiplicity preserved when merged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathFamilyDeclarations {
    pub(crate) entries: Vec<(String, PathFamily)>,
    pub(crate) invalid_ownership: bool,
}

impl PathFamilyDeclarations {
    /// Whether the map declares any family.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Serialize for PathFamilyDeclarations {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.entries.len()))?;
        for (name, family) in &self.entries {
            map.serialize_entry(name, family)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for PathFamilyDeclarations {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FamiliesVisitor;
        impl<'de> Visitor<'de> for FamiliesVisitor {
            type Value = PathFamilyDeclarations;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map of qualified family names to family declarations")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut input: M) -> Result<Self::Value, M::Error> {
                let mut fields = Vec::new();
                while let Some(entry) = input.next_entry()? {
                    fields.push(entry);
                }
                Ok(PathFamilyDeclarations {
                    entries: fields,
                    invalid_ownership: false,
                })
            }
        }
        deserializer.deserialize_map(FamiliesVisitor)
    }
}

/// One policy declaration in `traceability.path_policies`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathPolicy {
    /// Exact policy identifier.
    pub id: String,
    /// Immutable policy version.
    pub version: String,
    /// Disposition per qualified family.
    pub families: BTreeMap<String, PolicyDisposition>,
    #[serde(skip)]
    duplicate_dispositions: bool,
}

impl PathPolicy {
    /// Construct a policy from a map with one disposition per family.
    pub fn new(id: String, version: String, families: BTreeMap<String, PolicyDisposition>) -> Self {
        Self {
            id,
            version,
            families,
            duplicate_dispositions: false,
        }
    }
}

impl<'de> Deserialize<'de> for PathPolicy {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            id: String,
            version: String,
            #[serde(deserialize_with = "read_dispositions")]
            families: (BTreeMap<String, PolicyDisposition>, bool),
        }
        let Wire {
            id,
            version,
            families: (families, duplicate_dispositions),
        } = Wire::deserialize(deserializer)?;
        Ok(Self {
            id,
            version,
            families,
            duplicate_dispositions,
        })
    }
}

fn read_dispositions<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<(BTreeMap<String, PolicyDisposition>, bool), D::Error> {
    struct DispositionsVisitor;
    impl<'de> Visitor<'de> for DispositionsVisitor {
        type Value = (BTreeMap<String, PolicyDisposition>, bool);

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a map of qualified family names to policy dispositions")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut input: M) -> Result<Self::Value, M::Error> {
            let mut families = BTreeMap::new();
            let mut duplicate = false;
            while let Some((name, disposition)) = input.next_entry()? {
                duplicate |= families.insert(name, disposition).is_some();
            }
            Ok((families, duplicate))
        }
    }
    deserializer.deserialize_map(DispositionsVisitor)
}

/// Policy disposition for one family.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyDisposition {
    /// Directions permitted by this policy.
    pub directions: BTreeSet<Direction>,
    /// Minimum producer confidence required to propagate.
    pub minimum_confidence: ConfidenceFloor,
}

/// Immutable policy and field metadata for an FR-103 corpus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathQueryModules {
    pub(super) families: BTreeMap<String, PathFamily>,
    policies: BTreeMap<PolicyIdentity, PathPolicy>,
    pub(super) target_fields: BTreeMap<String, BTreeMap<String, ScalarType>>,
    pub(super) premises: Option<EvidencePremises>,
    invalid: bool,
}

impl PathQueryModules {
    /// Load the path-specific metadata and FR-067 premises from a compiled registry.
    #[implements("FR-103-AC-6", "FR-103-AC-7", "FR-103-AC-9")]
    pub fn from_registry(registry: &Registry) -> Self {
        let model = registry.traceability();
        let families = model
            .map(|model| model.path_families.entries.clone())
            .unwrap_or_default();
        let policies = model
            .map(|model| model.path_policies.clone())
            .unwrap_or_default();
        let target_fields = registry
            .active_archetypes()
            .map(|arch| {
                let mut fields = scalar_properties(
                    arch.data_schema.as_deref(),
                    arch.data_schema_documents.as_deref(),
                );
                fields.extend(scalar_properties(
                    arch.frontmatter_schema.as_deref(),
                    arch.frontmatter_schema_documents.as_deref(),
                ));
                (arch.name.clone(), fields)
            })
            .collect();
        let premises = crate::assurance::module_premises(registry)
            .ok()
            .map(|modules| EvidencePremises {
                format: "quire-assurance".to_owned(),
                format_version: 1,
                modules,
            });
        let mut modules = Self::new(families, policies, target_fields, premises);
        modules.invalid |= model.is_some_and(|model| model.path_families.invalid_ownership);
        modules.invalid |= modules.families.values().any(|family| {
            let verb_is_known = registry.edge_types().contains_key(&family.verb)
                || registry.inverse_index().contains_key(&family.verb);
            let metadata_is_declared = family.metadata_field.as_ref().is_none_or(|field| {
                family.from_types.iter().all(|name| {
                    declares_property(registry.schema_for(name).ok(), field)
                        || declares_property(
                            registry
                                .archetype(name)
                                .and_then(|arch| arch.data_schema.as_deref()),
                            field,
                        )
                })
            });
            !verb_is_known || !metadata_is_declared
        });
        modules
    }

    /// Build from already normalized module metadata, retaining duplicate keys as errors.
    #[implements("FR-103-AC-6")]
    pub fn new(
        families: Vec<(String, PathFamily)>,
        policies: Vec<PathPolicy>,
        target_fields: BTreeMap<String, BTreeMap<String, ScalarType>>,
        premises: Option<EvidencePremises>,
    ) -> Self {
        let mut invalid = false;
        let mut family_index = BTreeMap::new();
        for (name, family) in families {
            invalid |= name
                .split_once(':')
                .is_none_or(|(package, family)| package.is_empty() || family.is_empty())
                || family.verb.is_empty()
                || family.from_types.is_empty()
                || family.to_types.is_empty()
                || family.declarations.is_empty()
                || family.edge_fields.contains_key("")
                || family.metadata_field.as_ref().is_some_and(String::is_empty)
                || family
                    .from_types
                    .iter()
                    .chain(&family.to_types)
                    .any(|kind| !target_fields.contains_key(kind));
            invalid |= family_index.insert(name, family).is_some();
        }
        let mut policy_index = BTreeMap::new();
        for policy in policies {
            invalid |=
                policy.id.is_empty() || policy.version.is_empty() || policy.duplicate_dispositions;
            let identity = PolicyIdentity {
                id: policy.id.clone(),
                version: policy.version.clone(),
            };
            invalid |= policy_index.insert(identity, policy).is_some();
        }
        Self {
            families: family_index,
            policies: policy_index,
            target_fields,
            premises,
            invalid,
        }
    }

    #[implements("FR-103-AC-6", "FR-103-AC-10")]
    pub(super) fn prepare(
        &self,
        request: &PathQueryRequest,
    ) -> Result<Vec<PreparedStep<'_>>, PathQueryError> {
        use PathQueryErrorCode::*;
        if self.invalid {
            return Err(PathQueryError::new(
                InvalidPolicy,
                request.policy.to_string(),
            ));
        }
        let policy = self
            .policies
            .get(&request.policy)
            .ok_or_else(|| PathQueryError::new(UnknownPolicy, request.policy.to_string()))?;
        if self
            .families
            .keys()
            .any(|family| !policy.families.contains_key(family))
        {
            return Err(PathQueryError::new(
                InvalidPolicy,
                request.policy.to_string(),
            ));
        }
        request
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| self.prepare_step(index, step, policy))
            .collect()
    }

    fn prepare_step(
        &self,
        index: usize,
        step: &Step,
        policy: &PathPolicy,
    ) -> Result<PreparedStep<'_>, PathQueryError> {
        use PathQueryErrorCode::*;
        let fail = |code| PathQueryError::new(code, &step.name);
        let family = self
            .families
            .get(&step.family)
            .ok_or_else(|| fail(InvalidStep))?;
        let disposition = policy
            .families
            .get(&step.family)
            .ok_or_else(|| fail(InvalidPolicy))?;
        if !disposition.directions.contains(&step.direction) {
            return Err(fail(PolicyRefusal));
        }
        let (from, to) = match step.direction {
            Direction::Forward => (&family.from_types, &family.to_types),
            Direction::Reverse => (&family.to_types, &family.from_types),
        };
        if !step.from_types.is_subset(from) || !step.to_types.is_subset(to) {
            return Err(fail(InvalidStep));
        }
        for (position, filter) in step.filters.iter().enumerate() {
            if let Predicate::Eq(value) = &filter.predicate {
                let wrong = match filter.on {
                    FilterOn::Edge => family
                        .edge_fields
                        .get(&filter.field)
                        .is_some_and(|kind| *kind != value.kind()),
                    FilterOn::Target => step
                        .to_types
                        .iter()
                        .filter_map(|kind| self.target_fields.get(kind)?.get(&filter.field))
                        .any(|kind| *kind != value.kind()),
                };
                if wrong {
                    return Err(PathQueryError::invalid(format!(
                        "/steps/{index}/where/{position}/value"
                    )));
                }
            }
        }
        Ok(PreparedStep {
            family,
            confidence: disposition.minimum_confidence,
        })
    }
}

pub(super) struct PreparedStep<'a> {
    pub family: &'a PathFamily,
    pub confidence: ConfidenceFloor,
}

fn scalar_properties(
    schema: Option<&Value>,
    documents: Option<&BTreeMap<String, Value>>,
) -> BTreeMap<String, ScalarType> {
    let Some(schema) = schema else {
        return BTreeMap::new();
    };
    schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, property)| {
            let scalar = match schema_scalar(property, schema, documents) {
                Some(SchemaScalar::Text | SchemaScalar::SemanticId) => ScalarType::String,
                Some(SchemaScalar::Boolean) => ScalarType::Boolean,
                Some(SchemaScalar::Integer) => ScalarType::Integer,
                Some(SchemaScalar::Number | SchemaScalar::IntegerOrText) => return None,
                None => {
                    let kinds = property.get("type")?.as_array()?;
                    let mut concrete = kinds
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|kind| *kind != "null");
                    let scalar = ScalarType::from_code(concrete.next()?)?;
                    if concrete.next().is_some() {
                        return None;
                    }
                    scalar
                }
            };
            Some((key.clone(), scalar))
        })
        .collect()
}

fn declares_property(schema: Option<&Value>, field: &str) -> bool {
    schema
        .and_then(|schema| schema.get("properties"))
        .and_then(|properties| properties.get(field))
        .is_some()
}
