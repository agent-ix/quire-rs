use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ix_trace_rs::implements;
use serde::de::{MapAccess, Visitor};
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::Value;

use super::model::ScalarType;
use super::wire::{
    normalize_repo, Address, Direction, EvidenceKind, EvidencePremises, Occurrence, PathHop,
    PathIdentity, PathQueryError, PolicyIdentity, Producer, ProducerKey, QueryLimits, QueryMember,
    UtcTime,
};
use crate::assurance::{AssuranceModulePremise, AssuranceSchemaPremise};

/// A validated v1 request, with seed resolution and policy checks deferred to execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathQueryRequest {
    pub(super) policy: PolicyIdentity,
    pub(super) members: Vec<QueryMember>,
    pub(super) scope: String,
    pub(super) as_of: UtcTime,
    pub(super) seeds: Vec<String>,
    pub(super) steps: Vec<Step>,
    pub(super) limits: QueryLimits,
    pub(super) evidence: Evidence,
}

impl PathQueryRequest {
    /// Decode a closed request and report the first invalid field in contract order.
    #[implements("FR-103-AC-10")]
    pub fn from_json(bytes: &[u8]) -> Result<Self, PathQueryError> {
        let raw =
            serde_json::from_slice::<&RawValue>(bytes).map_err(|_| PathQueryError::invalid(""))?;
        let mut object = Field {
            raw,
            pointer: String::new(),
        }
        .object()?;
        object.take("schema", |field| {
            field.text().and_then(|value| {
                (value == "quire.path-query/v1")
                    .then_some(())
                    .ok_or_else(|| field.error())
            })
        })?;
        let request = Self {
            policy: object.take("policy", policy)?,
            members: object.take("members", |field| {
                let mut seen = BTreeSet::new();
                field.array(1, usize::MAX, |entry| query_member(entry, &mut seen))
            })?,
            scope: object.take("scope", Field::identifier)?,
            as_of: object.take("as_of", Field::time)?,
            seeds: object.take("seeds", |field| {
                field.array(1, usize::MAX, Field::identifier)
            })?,
            steps: object.take("steps", |field| {
                let mut seen = BTreeSet::new();
                field.array(0, 64, |entry| step(entry, &mut seen))
            })?,
            limits: object.take("limits", limits)?,
            evidence: object.optional("evidence", evidence)?.unwrap_or_default(),
        };
        object.finish(request)
    }

    /// The requested snapshots in input order, with normalized identities.
    pub fn members(&self) -> &[QueryMember] {
        &self.members
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Step {
    pub name: String,
    pub family: String,
    pub direction: Direction,
    pub from_types: BTreeSet<String>,
    pub to_types: BTreeSet<String>,
    pub min: usize,
    pub max: usize,
    pub filters: Vec<Filter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Filter {
    pub on: FilterOn,
    pub field: String,
    pub predicate: Predicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum FilterOn {
    Edge,
    Target,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operator {
    Eq,
    Present,
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EvidenceState {
    Current,
    Stale,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Scalar {
    String(String),
    Boolean(bool),
    Integer(i64),
}

impl Scalar {
    pub(super) fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::String(text) => Some(Self::String(text.clone())),
            Value::Bool(flag) => Some(Self::Boolean(*flag)),
            Value::Number(number) => number.as_i64().map(Self::Integer),
            _ => None,
        }
    }

    pub(super) fn kind(&self) -> ScalarType {
        match self {
            Self::String(_) => ScalarType::String,
            Self::Boolean(_) => ScalarType::Boolean,
            Self::Integer(_) => ScalarType::Integer,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Predicate {
    Eq(Scalar),
    Present,
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Evidence {
    pub required: BTreeSet<EvidenceKind>,
    pub records: Vec<EvidenceRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct BindingMember {
    pub repo: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Binding {
    pub path: PathIdentity,
    pub scope: String,
    pub as_of: UtcTime,
    pub members: Vec<BindingMember>,
    pub policy: PolicyIdentity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EvidenceRecord {
    pub kind: EvidenceKind,
    pub binding: Binding,
    pub key: ProducerKey,
    pub state: EvidenceState,
    pub outcome: Option<String>,
    pub premises: Option<EvidencePremises>,
}

// Raw values preserve number spelling and duplicate object keys. Only the selected
// field is decoded, so JSON member order cannot change which error is returned.
struct Field<'a> {
    raw: &'a RawValue,
    pointer: String,
}

fn pointer(parent: &str, part: &str) -> String {
    format!("{parent}/{}", part.replace('~', "~0").replace('/', "~1"))
}

type Decode<T> = Result<T, PathQueryError>;

impl<'a> Field<'a> {
    fn error(&self) -> PathQueryError {
        PathQueryError::invalid(&self.pointer)
    }

    fn deserialize<T: Deserialize<'a>>(&self) -> Decode<T> {
        serde_json::from_str(self.raw.get()).map_err(|_| self.error())
    }

    fn object(&self) -> Decode<Object<'a>> {
        let Fields(values) = self.deserialize()?;
        Ok(Object {
            values,
            pointer: self.pointer.clone(),
        })
    }

    fn text(&self) -> Decode<String> {
        self.deserialize()
    }

    fn identifier(&self) -> Decode<String> {
        let value = self.text()?;
        if value.is_empty() {
            return Err(self.error());
        }
        Ok(value)
    }

    fn repo(&self) -> Decode<String> {
        normalize_repo(&self.text()?).ok_or_else(|| self.error())
    }

    fn address(&self) -> Decode<Address> {
        Address::parse(&self.text()?).ok_or_else(|| self.error())
    }

    fn time(&self) -> Decode<UtcTime> {
        UtcTime::parse(&self.text()?).ok_or_else(|| self.error())
    }

    fn range(&self, min: usize, max: usize) -> Decode<usize> {
        let count = self.deserialize()?;
        if !(min..=max).contains(&count) {
            return Err(self.error());
        }
        Ok(count)
    }

    fn nullable<T>(&self, read: impl FnOnce(&Self) -> Decode<T>) -> Decode<Option<T>> {
        if self.raw.get() == "null" {
            Ok(None)
        } else {
            read(self).map(Some)
        }
    }

    fn array<T>(
        &self,
        min: usize,
        max: usize,
        mut read: impl FnMut(&Self) -> Decode<T>,
    ) -> Decode<Vec<T>> {
        let raw: Vec<&RawValue> = self.deserialize()?;
        if !(min..=max).contains(&raw.len()) {
            return Err(self.error());
        }
        raw.into_iter()
            .enumerate()
            .map(|(index, raw)| {
                read(&Field {
                    raw,
                    pointer: pointer(&self.pointer, &index.to_string()),
                })
            })
            .collect()
    }

    fn set<T: Ord>(
        &self,
        min: usize,
        mut read: impl FnMut(&Self) -> Decode<T>,
    ) -> Decode<BTreeSet<T>> {
        let mut seen = BTreeSet::new();
        self.array(min, usize::MAX, |entry| {
            let item = read(entry)?;
            if !seen.insert(item) {
                return Err(entry.error());
            }
            Ok(())
        })?;
        Ok(seen)
    }
}

struct Object<'a> {
    values: BTreeMap<String, Option<&'a RawValue>>,
    pointer: String,
}

impl<'a> Object<'a> {
    fn optional<T>(
        &mut self,
        key: &str,
        read: impl FnOnce(&Field<'a>) -> Decode<T>,
    ) -> Decode<Option<T>> {
        let Some(raw) = self.values.remove(key) else {
            return Ok(None);
        };
        let pointer = pointer(&self.pointer, key);
        let raw = raw.ok_or_else(|| PathQueryError::invalid(&pointer))?;
        read(&Field { raw, pointer }).map(Some)
    }

    fn take<T>(&mut self, key: &str, read: impl FnOnce(&Field<'a>) -> Decode<T>) -> Decode<T> {
        self.optional(key, read)?
            .ok_or_else(|| PathQueryError::invalid(pointer(&self.pointer, key)))
    }

    fn finish<T>(self, value: T) -> Decode<T> {
        if let Some((key, _)) = self.values.first_key_value() {
            return Err(PathQueryError::invalid(pointer(&self.pointer, key)));
        }
        Ok(value)
    }
}

struct Fields<'a>(BTreeMap<String, Option<&'a RawValue>>);

impl<'de> Deserialize<'de> for Fields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;
        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = Fields<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut input: M) -> Result<Self::Value, M::Error> {
                let mut values = BTreeMap::new();
                while let Some((key, value)) = input.next_entry::<String, &'de RawValue>()? {
                    values
                        .entry(key)
                        .and_modify(|entry| *entry = None)
                        .or_insert(Some(value));
                }
                Ok(Fields(values))
            }
        }
        deserializer.deserialize_map(FieldsVisitor)
    }
}

fn policy(field: &Field<'_>) -> Decode<PolicyIdentity> {
    let mut object = field.object()?;
    let value = PolicyIdentity {
        id: object.take("id", Field::identifier)?,
        version: object.take("version", Field::identifier)?,
    };
    object.finish(value)
}

fn query_member(field: &Field<'_>, seen: &mut BTreeSet<String>) -> Decode<QueryMember> {
    let mut object = field.object()?;
    let value = QueryMember {
        repo: object.take("repo", |field| {
            let repo = field.repo()?;
            if !seen.insert(repo.clone()) {
                return Err(PathQueryError::invalid("/members"));
            }
            Ok(repo)
        })?,
        revision: object.take("revision", Field::identifier)?,
        coverage: object.take("coverage", |field| field.deserialize())?,
    };
    object.finish(value)
}

fn step(field: &Field<'_>, names: &mut BTreeSet<String>) -> Decode<Step> {
    let mut object = field.object()?;
    let name = object.take("name", |field| {
        let name = field.identifier()?;
        if !names.insert(name.clone()) {
            return Err(field.error());
        }
        Ok(name)
    })?;
    let family = object.take("family", Field::identifier)?;
    let direction = object.take("direction", |field| field.deserialize())?;
    let from_types = object.take("from_types", |field| field.set(1, Field::identifier))?;
    let to_types = object.take("to_types", |field| field.set(1, Field::identifier))?;
    let (min, max) = object.take("repeat", |field| {
        let mut repeat = field.object()?;
        let min = repeat.take("min", |field| field.range(0, 64))?;
        let max = repeat.take("max", |field| field.range(min, 64))?;
        repeat.finish((min, max))
    })?;
    let filters = object.take("where", |field| field.array(0, usize::MAX, filter))?;
    object.finish(Step {
        name,
        family,
        direction,
        from_types,
        to_types,
        min,
        max,
        filters,
    })
}

fn filter(field: &Field<'_>) -> Decode<Filter> {
    let mut object = field.object()?;
    let on = object.take("on", |field| field.deserialize())?;
    let field = object.take("field", Field::identifier)?;
    let op = object.take("op", |field| field.deserialize())?;
    let predicate = match op {
        Operator::Eq => Predicate::Eq(object.take("value", |field| {
            let raw = field.raw.get();
            match raw.as_bytes().first() {
                Some(b'"') => field.text().map(Scalar::String),
                Some(b't' | b'f') => field.deserialize().map(Scalar::Boolean),
                Some(b'-' | b'0'..=b'9') => {
                    raw.parse().map(Scalar::Integer).map_err(|_| field.error())
                }
                _ => Err(field.error()),
            }
        })?),
        Operator::Present => Predicate::Present,
        Operator::Absent => Predicate::Absent,
    };
    object.finish(Filter {
        on,
        field,
        predicate,
    })
}

fn limits(field: &Field<'_>) -> Decode<QueryLimits> {
    let mut object = field.object()?;
    let limits = QueryLimits {
        max_depth: object.take("max_depth", |field| field.range(0, 64))?,
        max_paths: object.take("max_paths", |field| field.range(1, 10_000))?,
        max_work: object.take("max_work", |field| field.range(1, 100_000))?,
    };
    object.finish(limits)
}

fn evidence(field: &Field<'_>) -> Decode<Evidence> {
    let mut object = field.object()?;
    let required = object.take("required_kinds", |field| {
        field.set(0, |field| field.deserialize())
    })?;
    let records = object.take("records", |field| field.array(0, usize::MAX, record))?;
    object.finish(Evidence { required, records })
}

fn record(field: &Field<'_>) -> Decode<EvidenceRecord> {
    let mut object = field.object()?;
    let kind = object.take("kind", |field| field.deserialize())?;
    let bound = object.take("binding", binding)?;
    let producer = object.take("producer", |field| {
        let producer = field.deserialize()?;
        let accepts = match producer {
            Producer::Quire => kind == EvidenceKind::Declaration,
            Producer::Quoin | Producer::Filament => matches!(
                kind,
                EvidenceKind::Authority | EvidenceKind::Observation | EvidenceKind::Assessment
            ),
            Producer::Dossier => kind == EvidenceKind::Package,
        };
        accepts.then_some(producer).ok_or_else(|| field.error())
    })?;
    let key = ProducerKey {
        producer,
        record_id: object.take("record_id", Field::identifier)?,
        record_revision: object.take("record_revision", Field::identifier)?,
    };
    let state = object.take("state", |field| field.deserialize())?;
    let outcome = object.take("outcome", |field| {
        let outcome = field.nullable(Field::identifier)?;
        let valid = match (state, outcome.as_deref()) {
            (EvidenceState::Unavailable, result) => result.is_none(),
            (EvidenceState::Stale, None) => true,
            (EvidenceState::Current, None) => false,
            (_, Some(result)) => match kind {
                EvidenceKind::Authority => matches!(result, "allow" | "deny" | "unknown"),
                EvidenceKind::Observation => matches!(
                    result,
                    "executed" | "denied_attempt" | "not_observed" | "unknown"
                ),
                _ => true,
            },
        };
        valid.then_some(outcome).ok_or_else(|| field.error())
    })?;
    let premises = object.take("premises", |field| {
        if producer != Producer::Quoin {
            return if field.raw.get() == "null" {
                Ok(None)
            } else {
                Err(field.error())
            };
        }
        if state == EvidenceState::Unavailable {
            field.nullable(premises)
        } else {
            premises(field).map(Some)
        }
    })?;
    object.finish(EvidenceRecord {
        kind,
        binding: bound,
        key,
        state,
        outcome,
        premises,
    })
}

fn binding(field: &Field<'_>) -> Decode<Binding> {
    let mut object = field.object()?;
    let value = Binding {
        path: PathIdentity {
            root: object.take("root", Field::address)?,
            hops: object.take("hops", |field| field.array(0, 64, hop))?,
        },
        scope: object.take("scope", Field::identifier)?,
        as_of: object.take("as_of", Field::time)?,
        members: object.take("members", |field| {
            let mut prior = None;
            field.array(1, usize::MAX, |entry| {
                let mut member = entry.object()?;
                let repo = member.take("repo", |field| {
                    let repo = field.repo()?;
                    if prior.as_ref().is_some_and(|last| last >= &repo) {
                        return Err(field.error());
                    }
                    prior = Some(repo.clone());
                    Ok(repo)
                })?;
                let revision = member.take("revision", Field::identifier)?;
                member.finish(BindingMember { repo, revision })
            })
        })?,
        policy: object.take("policy", policy)?,
    };
    object.finish(value)
}

fn hop(field: &Field<'_>) -> Decode<PathHop> {
    let mut object = field.object()?;
    let value = PathHop {
        step: object.take("step", Field::identifier)?,
        direction: object.take("direction", |field| field.deserialize())?,
        occurrence: object.take("occurrence", occurrence)?,
        reached: object.take("reached", Field::address)?,
    };
    object.finish(value)
}

fn occurrence(field: &Field<'_>) -> Decode<Occurrence> {
    let mut object = field.object()?;
    let value = Occurrence {
        repo: object.take("repo", Field::repo)?,
        revision: object.take("revision", Field::identifier)?,
        path: object.take("path", |field| {
            let path = field.identifier()?;
            valid_path(&path)
                .then_some(path)
                .ok_or_else(|| field.error())
        })?,
        span: object.take("span", |field| {
            let mut start = None;
            let span = field.array(2, 2, |bound| {
                let offset: u64 = bound.deserialize()?;
                if start.is_some_and(|start| start >= offset) {
                    return Err(bound.error());
                }
                start = Some(offset);
                Ok(offset)
            })?;
            span.try_into().map_err(|_| field.error())
        })?,
        family: object.take("family", Field::identifier)?,
    };
    object.finish(value)
}

pub(super) fn valid_path(path: &str) -> bool {
    !path.contains(['\\', '\0']) && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn premises(field: &Field<'_>) -> Decode<EvidencePremises> {
    let mut object = field.object()?;
    let value = EvidencePremises {
        format: object.take("format", Field::identifier)?,
        format_version: object.take("format_version", |field| {
            let version: u32 = field.deserialize()?;
            (version > 0)
                .then_some(version)
                .ok_or_else(|| field.error())
        })?,
        modules: object.take("modules", |field| {
            let mut preceding_module = None;
            field.array(0, usize::MAX, |entry| {
                let mut module = entry.object()?;
                let name =
                    module.take("name", |field| sorted_name(field, &mut preceding_module))?;
                let version = module.take("version", Field::identifier)?;
                let schemas = module.take("schemas", |field| {
                    let mut preceding_schema = None;
                    field.array(0, usize::MAX, |entry| {
                        let mut schema = entry.object()?;
                        let archetype = schema.take("archetype", |field| {
                            sorted_name(field, &mut preceding_schema)
                        })?;
                        schema.finish(AssuranceSchemaPremise { archetype })
                    })
                })?;
                module.finish(AssuranceModulePremise {
                    name,
                    version,
                    schemas,
                })
            })
        })?,
    };
    object.finish(value)
}

fn sorted_name(field: &Field<'_>, prior: &mut Option<String>) -> Decode<String> {
    let name = field.identifier()?;
    if prior.as_ref().is_some_and(|last| last >= &name) {
        return Err(field.error());
    }
    *prior = Some(name.clone());
    Ok(name)
}
