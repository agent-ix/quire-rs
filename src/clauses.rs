//! Rights-aware, domain-neutral clause sets.
//!
//! A clause set describes obligations without embedding any particular
//! publication or domain in the engine. Modules opt in with file references
//! from `manifest.yaml`; the loader verifies the rights posture, internal
//! references, and applicability vocabulary before a
//! set reaches the immutable registry.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::loader::module_files::{open_module_file, ModuleFileError};
use crate::loader::LoadedModule;

mod crosswalk_sets;
mod members;
mod overlay;
mod words;

pub(crate) use crosswalk_sets::load_crosswalk_set;
pub use crosswalk_sets::{
    crosswalk_index, resolve_crosswalk_set, CrosswalkAvailability, CrosswalkEntry,
    CrosswalkEntryRelation, CrosswalkIndex, CrosswalkOrigin, CrosswalkProvenance,
    CrosswalkRelationship, CrosswalkResolution, CrosswalkRow, CrosswalkSet, CrosswalkSide,
    UnknownCrosswalkClause,
};
pub use overlay::{
    apply_text_overlay, load_text_overlay, parse_text_overlay, OverlaidClause, OverlaidClauseSet,
    OverlayError, TextOverlay,
};
pub use words::{SourceDigests, SourceWordsDiff, WordsDiff};

const SCHEMA_VERSION: &str = "clause-set-v1";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseSetKey {
    pub authority: String,
    pub id: String,
    pub version: String,
}

impl std::fmt::Display for ClauseSetKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}@{}", self.authority, self.id, self.version)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ClauseForce {
    Mandatory,
    Recommended,
    Permitted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructureRights {
    Original,
    CitationOnly,
    ExplicitlyCleared,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextRights {
    None,
    Original,
    ExplicitlyCleared,
    /// Text its holder may use locally but may not publish; needs no
    /// `clearance_ref`. Such a set is reported by [`check_publishable`].
    Licensed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClauseSetRights {
    pub structure: StructureRights,
    pub text: TextRights,
    #[serde(default)]
    pub clearance_ref: Option<String>,
}

impl ClauseSetRights {
    /// Cleared content names its clearance.
    fn validate(&self) -> Result<(), String> {
        let cleared = self.structure == StructureRights::ExplicitlyCleared
            || self.text == TextRights::ExplicitlyCleared;
        let named = self
            .clearance_ref
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if cleared && !named {
            return Err("explicitly-cleared content requires clearance_ref".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseSource {
    pub title: String,
    #[serde(default)]
    pub identifier: Option<String>,
    #[serde(default)]
    pub official_url: Option<String>,
}

/// A dimension's values and optional ranked levels. Values in the same level
/// are equivalent for `at_least`; values absent from the order are
/// incomparable and therefore evaluate as unresolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassificationDimension {
    pub values: Vec<String>,
    #[serde(default)]
    pub order: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedOutput {
    pub kind: String,
    pub description: String,
    /// Retained record kinds that satisfy this output (open vocabulary). Absent means the output is not machine-produced, which is distinct from an empty list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producers: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ApplicabilityExpr {
    All {
        terms: Vec<ApplicabilityExpr>,
    },
    Any {
        terms: Vec<ApplicabilityExpr>,
    },
    Not {
        term: Box<ApplicabilityExpr>,
    },
    Eq {
        dimension: String,
        value: String,
    },
    In {
        dimension: String,
        values: Vec<String>,
    },
    AtLeast {
        dimension: String,
        value: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clause {
    pub id: String,
    pub force: ClauseForce,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub subjects: Vec<String>,
    #[serde(default)]
    pub obligated_actors: Vec<String>,
    #[serde(default)]
    pub approval_roles: Vec<String>,
    #[serde(default)]
    pub styles: BTreeMap<String, String>,
    #[serde(default)]
    pub applicability: Option<ApplicabilityExpr>,
    #[serde(default)]
    pub expected_outputs: Vec<String>,
    /// What a record has to show to count for an expected output, by the name
    /// of the output (FR-106). It adds to the `producers` of the output.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub needs: BTreeMap<String, EvidenceNeeds>,
    /// Why nobody may exclude this clause. Absent means it may be excluded.
    /// Quire carries the text; a discharge consumer applies it.
    // A present member is always `Some`, so a null or empty value reaches
    // `validate` as a blank reason instead of reading as an absent member.
    #[serde(
        default,
        deserialize_with = "present_reason",
        skip_serializing_if = "Option::is_none"
    )]
    pub not_excludable: Option<String>,
    /// Fingerprints of the source's own words, which the pack may not hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digests: Option<SourceDigests>,
}

/// Evidence kind → the facts a record of that kind has to show. A record of
/// any one of the kinds is enough.
pub type EvidenceNeeds = BTreeMap<String, Vec<String>>;

fn present_reason<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer).map(|reason| Some(reason.unwrap_or_default()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CrosswalkRelation {
    Equivalent,
    Partial,
    Informative,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseRef {
    pub set: ClauseSetKey,
    pub clause: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crosswalk {
    pub source_clause: String,
    pub target: ClauseRef,
    pub relation: CrosswalkRelation,
    #[serde(default)]
    pub rationale: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseSet {
    pub schema_version: String,
    pub authority: String,
    pub id: String,
    pub title: String,
    pub version: String,
    pub rights: ClauseSetRights,
    #[serde(default)]
    pub source: Option<ClauseSource>,
    #[serde(default)]
    pub classification_dimensions: BTreeMap<String, ClassificationDimension>,
    #[serde(default)]
    pub output_catalog: BTreeMap<String, ExpectedOutput>,
    pub clauses: Vec<Clause>,
    #[serde(default)]
    pub crosswalks: Vec<Crosswalk>,
}

impl ClauseSet {
    pub fn key(&self) -> ClauseSetKey {
        ClauseSetKey {
            authority: self.authority.clone(),
            id: self.id.clone(),
            version: self.version.clone(),
        }
    }

    #[implements("FR-073-AC-14")]
    pub fn validate(&self) -> Result<(), ClauseSetError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(ClauseSetError::Invalid(format!(
                "unsupported schemaVersion {:?}",
                self.schema_version
            )));
        }
        for (name, value) in [
            ("authority", &self.authority),
            ("id", &self.id),
            ("title", &self.title),
            ("version", &self.version),
        ] {
            if value.trim().is_empty() {
                return Err(ClauseSetError::Invalid(format!("{name} must not be empty")));
            }
        }
        self.rights.validate().map_err(ClauseSetError::Invalid)?;
        if self.rights.text == TextRights::None
            && self.clauses.iter().any(|clause| clause.text.is_some())
        {
            return Err(ClauseSetError::Invalid(
                "clause text is prohibited by the declared text rights".into(),
            ));
        }

        for (name, dimension) in &self.classification_dimensions {
            let values: BTreeSet<&str> = dimension.values.iter().map(String::as_str).collect();
            if name.trim().is_empty()
                || values.len() != dimension.values.len()
                || values.is_empty()
                || dimension.values.iter().any(|value| value.trim().is_empty())
            {
                return Err(ClauseSetError::Invalid(format!(
                    "classification dimension {name:?} has empty or duplicate values"
                )));
            }
            let mut ordered = BTreeSet::new();
            for level in &dimension.order {
                if level.is_empty() {
                    return Err(ClauseSetError::Invalid(format!(
                        "classification dimension {name:?} has an empty order level"
                    )));
                }
                for value in level {
                    if !values.contains(value.as_str()) || !ordered.insert(value.as_str()) {
                        return Err(ClauseSetError::Invalid(format!(
                            "classification dimension {name:?} has an unknown or repeated ordered value {value:?}"
                        )));
                    }
                }
            }
        }

        for (name, output) in &self.output_catalog {
            if name.trim().is_empty()
                || output.kind.trim().is_empty()
                || output.description.trim().is_empty()
            {
                return Err(ClauseSetError::Invalid(
                    "expected-output names, kinds, and descriptions must not be empty".into(),
                ));
            }
            if let Some(producers) = &output.producers {
                validate_producers(name, producers)?;
            }
        }

        let ids: BTreeSet<&str> = self
            .clauses
            .iter()
            .map(|clause| clause.id.as_str())
            .collect();
        if ids.len() != self.clauses.len()
            || self
                .clauses
                .iter()
                .any(|clause| clause.id.trim().is_empty())
        {
            return Err(ClauseSetError::Invalid(
                "clause ids must be non-empty and unique".into(),
            ));
        }
        for clause in &self.clauses {
            for (name, values) in [
                ("subjects", &clause.subjects),
                ("obligated actors", &clause.obligated_actors),
                ("approval roles", &clause.approval_roles),
                ("expected outputs", &clause.expected_outputs),
            ] {
                validate_non_empty_unique(name, &clause.id, values)?;
            }
            for output in &clause.expected_outputs {
                if !self.output_catalog.contains_key(output) {
                    return Err(ClauseSetError::Invalid(format!(
                        "clause {:?} references unknown expected output {output:?}",
                        clause.id
                    )));
                }
            }
            validate_needs(clause)?;
            words::validate(clause)?;
            if clause
                .not_excludable
                .as_deref()
                .is_some_and(|reason| reason.trim().is_empty())
            {
                return Err(ClauseSetError::Invalid(format!(
                    "clause {:?} notExcludable must give a reason",
                    clause.id
                )));
            }
            if let Some(expr) = &clause.applicability {
                validate_expr(expr, &self.classification_dimensions)?;
            }
        }
        let own_key = self.key();
        for crosswalk in &self.crosswalks {
            if !ids.contains(crosswalk.source_clause.as_str()) {
                return Err(ClauseSetError::Invalid(format!(
                    "crosswalk references unknown source clause {:?}",
                    crosswalk.source_clause
                )));
            }
            if crosswalk.target.set == own_key && !ids.contains(crosswalk.target.clause.as_str()) {
                return Err(ClauseSetError::Invalid(format!(
                    "crosswalk references unknown local target clause {:?}",
                    crosswalk.target.clause
                )));
            }
        }
        Ok(())
    }

    /// The dimensions that the applicability of at least one clause asks for. The
    /// value of any other one decides nothing in [`Self::evaluate`].
    #[implements("FR-073-AC-19")]
    #[must_use]
    pub fn asked_dimensions(&self) -> BTreeSet<&str> {
        let mut asked = BTreeSet::new();
        let rules = self.clauses.iter().map(|clause| &clause.applicability);
        let mut open: Vec<_> = rules.flatten().collect();
        while let Some(rule) = open.pop() {
            match rule {
                ApplicabilityExpr::All { terms } | ApplicabilityExpr::Any { terms } => {
                    open.extend(terms);
                }
                ApplicabilityExpr::Not { term } => open.push(term),
                ApplicabilityExpr::Eq { dimension, .. }
                | ApplicabilityExpr::In { dimension, .. }
                | ApplicabilityExpr::AtLeast { dimension, .. } => {
                    asked.insert(dimension.as_str());
                }
            }
        }
        asked
    }

    #[implements("FR-073-AC-3", "FR-073-AC-13")]
    pub fn evaluate(&self, context: &BTreeMap<String, String>) -> ClauseBindingReport {
        let clauses = self
            .clauses
            .iter()
            .map(|clause| {
                let (outcome, reasons) = match &clause.applicability {
                    None => (BindingOutcome::Binding, Vec::new()),
                    Some(expr) => evaluate_expr(expr, context, &self.classification_dimensions),
                };
                let reasons = match outcome {
                    BindingOutcome::Binding => Vec::new(),
                    BindingOutcome::NotBinding | BindingOutcome::Unresolved => reasons,
                };
                ClauseBinding {
                    clause_id: clause.id.clone(),
                    force: clause.force.clone(),
                    outcome,
                    reasons,
                    expected_outputs: clause.expected_outputs.clone(),
                }
            })
            .collect();
        ClauseBindingReport {
            schema_version: "clause-binding-v1".into(),
            clause_set: self.key(),
            context: context.clone(),
            clauses,
        }
    }
}

fn validate_producers(name: &str, producers: &[String]) -> Result<(), ClauseSetError> {
    let invalid = |reason: &str| {
        ClauseSetError::Invalid(format!("outputCatalog {name:?} producers {reason}"))
    };
    if producers.is_empty() {
        return Err(invalid("must not be an empty list"));
    }
    let mut seen = BTreeSet::new();
    for kind in producers {
        if kind.trim().is_empty() {
            return Err(invalid("must not contain an empty kind"));
        }
        if kind.trim() != kind {
            return Err(invalid(
                "kinds must not have leading or trailing whitespace",
            ));
        }
        if !seen.insert(kind.as_str()) {
            return Err(invalid(&format!("lists kind {kind:?} more than once")));
        }
    }
    Ok(())
}

/// Refuse `needs` that no record could be checked against. A kind without a
/// fact is refused too: the kind alone is only a claim about a type. Whether
/// the kinds and facts are declared is for the registry, which has them.
#[implements("FR-106-AC-9", "FR-106-AC-10")]
fn validate_needs(clause: &Clause) -> Result<(), ClauseSetError> {
    let invalid =
        |what: String| ClauseSetError::Invalid(format!("clause {:?} needs {what}", clause.id));
    for (output, kinds) in &clause.needs {
        if !clause.expected_outputs.contains(output) {
            return Err(invalid(format!(
                "names {output:?}, which is not one of its expected outputs"
            )));
        }
        if kinds.is_empty() {
            return Err(invalid(format!("names no evidence kind for {output:?}")));
        }
        for (kind, facts) in kinds {
            if kind.is_empty() || kind.trim() != kind {
                return Err(invalid(format!(
                    "has the kind {kind:?} for {output:?}: a kind is a name without spaces around it"
                )));
            }
            let unique: BTreeSet<&str> = facts.iter().map(String::as_str).collect();
            if facts.is_empty()
                || unique.len() != facts.len()
                || facts
                    .iter()
                    .any(|fact| fact.is_empty() || fact.trim() != fact)
            {
                return Err(invalid(format!(
                    "must name the facts of {kind:?} for {output:?}, each once and without spaces around it"
                )));
            }
        }
    }
    Ok(())
}

fn validate_non_empty_unique(
    name: &str,
    clause_id: &str,
    values: &[String],
) -> Result<(), ClauseSetError> {
    let unique: BTreeSet<&str> = values.iter().map(String::as_str).collect();
    if unique.len() != values.len() || values.iter().any(|value| value.trim().is_empty()) {
        return Err(ClauseSetError::Invalid(format!(
            "clause {clause_id:?} {name} must be non-empty strings without duplicates"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BindingOutcome {
    Binding,
    NotBinding,
    Unresolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingReason {
    pub code: String,
    #[serde(default)]
    pub dimension: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseBinding {
    pub clause_id: String,
    pub force: ClauseForce,
    pub outcome: BindingOutcome,
    pub reasons: Vec<BindingReason>,
    pub expected_outputs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseBindingReport {
    pub schema_version: String,
    pub clause_set: ClauseSetKey,
    pub context: BTreeMap<String, String>,
    pub clauses: Vec<ClauseBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedClause {
    pub clause_id: String,
    pub before: Clause,
    pub after: Clause,
}

/// An output catalog entry together with its catalog name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub name: String,
    #[serde(flatten)]
    pub output: ExpectedOutput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedCatalogEntry {
    pub name: String,
    pub before: ExpectedOutput,
    pub after: ExpectedOutput,
}

/// Output catalog differences, keyed by catalog name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputCatalogDiff {
    pub added: Vec<CatalogEntry>,
    pub removed: Vec<CatalogEntry>,
    pub changed: Vec<ChangedCatalogEntry>,
}

fn diff_output_catalogs(
    before: &BTreeMap<String, ExpectedOutput>,
    after: &BTreeMap<String, ExpectedOutput>,
) -> OutputCatalogDiff {
    let entry = |(name, output): (&String, &ExpectedOutput)| CatalogEntry {
        name: name.clone(),
        output: output.clone(),
    };
    OutputCatalogDiff {
        added: after
            .iter()
            .filter(|(name, _)| !before.contains_key(*name))
            .map(entry)
            .collect(),
        removed: before
            .iter()
            .filter(|(name, _)| !after.contains_key(*name))
            .map(entry)
            .collect(),
        changed: before
            .iter()
            .filter_map(|(name, before_output)| {
                let after_output = after.get(name)?;
                (before_output != after_output).then(|| ChangedCatalogEntry {
                    name: name.clone(),
                    before: before_output.clone(),
                    after: after_output.clone(),
                })
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClauseSetDiff {
    pub schema_version: String,
    pub before: ClauseSetKey,
    pub after: ClauseSetKey,
    pub added: Vec<Clause>,
    pub removed: Vec<Clause>,
    pub changed: Vec<ChangedClause>,
    pub output_catalog: OutputCatalogDiff,
    /// What the digests of the source's own words say. A change there is not
    /// among `changed`, because the pack itself says the same as before.
    #[serde(default)]
    pub source_words: SourceWordsDiff,
}

/// Whether the pack says something else of the clause.
fn differs_in_the_pack(before: &Clause, after: &Clause) -> bool {
    let own = |clause: &Clause| Clause {
        source_digests: None,
        ..clause.clone()
    };
    own(before) != own(after)
}

pub fn diff_clause_sets(
    before: &ClauseSet,
    after: &ClauseSet,
) -> Result<ClauseSetDiff, ClauseSetError> {
    if before.authority != after.authority || before.id != after.id {
        return Err(ClauseSetError::Invalid(
            "clause-set diff requires matching authority and id".into(),
        ));
    }
    let before_by_id: BTreeMap<&str, &Clause> = before
        .clauses
        .iter()
        .map(|clause| (clause.id.as_str(), clause))
        .collect();
    let after_by_id: BTreeMap<&str, &Clause> = after
        .clauses
        .iter()
        .map(|clause| (clause.id.as_str(), clause))
        .collect();
    let added = after_by_id
        .iter()
        .filter(|(id, _)| !before_by_id.contains_key(**id))
        .map(|(_, clause)| (*clause).clone())
        .collect();
    let removed = before_by_id
        .iter()
        .filter(|(id, _)| !after_by_id.contains_key(**id))
        .map(|(_, clause)| (*clause).clone())
        .collect();
    let changed = before_by_id
        .iter()
        .filter_map(|(id, before_clause)| {
            let after_clause = after_by_id.get(id)?;
            differs_in_the_pack(before_clause, after_clause).then(|| ChangedClause {
                clause_id: (*id).to_string(),
                before: (*before_clause).clone(),
                after: (*after_clause).clone(),
            })
        })
        .collect();
    Ok(ClauseSetDiff {
        schema_version: "clause-diff-v1".into(),
        before: before.key(),
        after: after.key(),
        added,
        removed,
        changed,
        output_catalog: diff_output_catalogs(&before.output_catalog, &after.output_catalog),
        source_words: words::diff(before, after),
    })
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ClauseSetError {
    #[error("{0}")]
    Invalid(String),
    #[error("{path}: {reason}")]
    Read { path: String, reason: String },
}

pub(crate) fn load_clause_set(root: &Path, relative: &str) -> Result<ClauseSet, ClauseSetError> {
    let set: ClauseSet = read_set_file(root, relative, &members::CLAUSE_SET)?;
    set.validate()?;
    Ok(set)
}

/// Read a set file of a module, JSON or YAML, whose members are those of `form`.
fn read_set_file<T: DeserializeOwned>(
    root: &Path,
    relative: &str,
    form: &'static members::Form,
) -> Result<T, ClauseSetError> {
    let path = root.join(relative);
    let file = open_module_file(root, relative).map_err(|error| match error {
        ModuleFileError::Leaves { .. } => ClauseSetError::Invalid(error.to_string()),
        ModuleFileError::Unreadable { source, .. } => ClauseSetError::Read {
            path: path.display().to_string(),
            reason: source.to_string(),
        },
    })?;
    let extension = file.resolved.extension().and_then(|value| value.to_str());
    let bytes = file.bytes;
    let is_json = extension == Some("json");
    let refused = |reason: String| ClauseSetError::Read {
        path: path.display().to_string(),
        reason,
    };
    members::check(form, &bytes, is_json).map_err(refused)?;
    if is_json {
        serde_json::from_slice(&bytes).map_err(|error| error.to_string())
    } else {
        serde_yaml::from_slice(&bytes).map_err(|error| error.to_string())
    }
    .map_err(|error| refused(members::typed_refusal(form, &bytes, is_json, error)))
}

fn validate_expr(
    expr: &ApplicabilityExpr,
    dimensions: &BTreeMap<String, ClassificationDimension>,
) -> Result<(), ClauseSetError> {
    match expr {
        ApplicabilityExpr::All { terms } | ApplicabilityExpr::Any { terms } => {
            if terms.is_empty() {
                return Err(ClauseSetError::Invalid(
                    "all/any applicability expressions require at least one term".into(),
                ));
            }
            for term in terms {
                validate_expr(term, dimensions)?;
            }
        }
        ApplicabilityExpr::Not { term } => validate_expr(term, dimensions)?,
        ApplicabilityExpr::Eq { dimension, value }
        | ApplicabilityExpr::AtLeast { dimension, value } => {
            validate_dimension_value(dimensions, dimension, value)?;
            if matches!(expr, ApplicabilityExpr::AtLeast { .. })
                && dimensions[dimension].order.is_empty()
            {
                return Err(ClauseSetError::Invalid(format!(
                    "at_least requires an order for dimension {dimension:?}"
                )));
            }
        }
        ApplicabilityExpr::In { dimension, values } => {
            if values.is_empty() {
                return Err(ClauseSetError::Invalid(
                    "in applicability expression requires at least one value".into(),
                ));
            }
            for value in values {
                validate_dimension_value(dimensions, dimension, value)?;
            }
        }
    }
    Ok(())
}

fn validate_dimension_value(
    dimensions: &BTreeMap<String, ClassificationDimension>,
    dimension: &str,
    value: &str,
) -> Result<(), ClauseSetError> {
    let Some(definition) = dimensions.get(dimension) else {
        return Err(ClauseSetError::Invalid(format!(
            "applicability references unknown dimension {dimension:?}"
        )));
    };
    if !definition.values.iter().any(|candidate| candidate == value) {
        return Err(ClauseSetError::Invalid(format!(
            "applicability references unknown {dimension:?} value {value:?}"
        )));
    }
    Ok(())
}

/// The outcome of `expr` and the reasons for it. A satisfied term gives its reasons
/// too, because a `not` around it needs them.
#[implements("FR-073-AC-3", "FR-073-AC-13")]
fn evaluate_expr(
    expr: &ApplicabilityExpr,
    context: &BTreeMap<String, String>,
    dimensions: &BTreeMap<String, ClassificationDimension>,
) -> (BindingOutcome, Vec<BindingReason>) {
    match expr {
        ApplicabilityExpr::All { terms } => combine_all(
            terms
                .iter()
                .map(|term| evaluate_expr(term, context, dimensions)),
        ),
        ApplicabilityExpr::Any { terms } => combine_any(
            terms
                .iter()
                .map(|term| evaluate_expr(term, context, dimensions)),
        ),
        ApplicabilityExpr::Not { term } => {
            let (outcome, reasons) = evaluate_expr(term, context, dimensions);
            let outcome = match outcome {
                BindingOutcome::Binding => BindingOutcome::NotBinding,
                BindingOutcome::NotBinding => BindingOutcome::Binding,
                BindingOutcome::Unresolved => BindingOutcome::Unresolved,
            };
            (outcome, reasons)
        }
        ApplicabilityExpr::Eq { dimension, value } => {
            match context_value(context, dimensions, dimension) {
                Ok(actual) => (
                    binding_if(actual == value),
                    vec![value_reason(dimension, actual)],
                ),
                Err(reason) => (BindingOutcome::Unresolved, vec![reason]),
            }
        }
        ApplicabilityExpr::In { dimension, values } => {
            match context_value(context, dimensions, dimension) {
                Ok(actual) => (
                    binding_if(values.contains(actual)),
                    vec![value_reason(dimension, actual)],
                ),
                Err(reason) => (BindingOutcome::Unresolved, vec![reason]),
            }
        }
        ApplicabilityExpr::AtLeast { dimension, value } => {
            let actual = match context_value(context, dimensions, dimension) {
                Ok(actual) => actual,
                Err(reason) => return (BindingOutcome::Unresolved, vec![reason]),
            };
            let order = &dimensions[dimension].order;
            let actual_rank = order.iter().position(|level| level.contains(actual));
            let threshold_rank = order.iter().position(|level| level.contains(value));
            match (actual_rank, threshold_rank) {
                (Some(rank), Some(threshold)) => (
                    binding_if(rank >= threshold),
                    vec![value_reason(dimension, actual)],
                ),
                _ => (
                    BindingOutcome::Unresolved,
                    vec![BindingReason {
                        code: "incomparable_value".into(),
                        dimension: Some(dimension.clone()),
                        message: format!(
                            "context value and threshold are not comparable in {dimension}"
                        ),
                    }],
                ),
            }
        }
    }
}

fn context_value<'a>(
    context: &'a BTreeMap<String, String>,
    dimensions: &BTreeMap<String, ClassificationDimension>,
    dimension: &str,
) -> Result<&'a String, BindingReason> {
    let Some(actual) = context.get(dimension) else {
        return Err(BindingReason {
            code: "missing_dimension".into(),
            dimension: Some(dimension.into()),
            message: format!("context does not declare {dimension}"),
        });
    };
    if !dimensions[dimension].values.contains(actual) {
        return Err(BindingReason {
            code: "unknown_value".into(),
            dimension: Some(dimension.into()),
            message: format!("context value {actual:?} is not declared for {dimension}"),
        });
    }
    Ok(actual)
}

/// The outcome of a term whose context value is known.
const fn binding_if(satisfied: bool) -> BindingOutcome {
    if satisfied {
        BindingOutcome::Binding
    } else {
        BindingOutcome::NotBinding
    }
}

/// The context value that decided a term.
#[implements("FR-073-AC-13")]
fn value_reason(dimension: &str, actual: &str) -> BindingReason {
    BindingReason {
        code: "context_value".into(),
        dimension: Some(dimension.into()),
        message: format!("{dimension} is {actual:?}"),
    }
}

#[implements("FR-073-AC-3", "FR-073-AC-13")]
fn combine_all(
    evaluations: impl Iterator<Item = (BindingOutcome, Vec<BindingReason>)>,
) -> (BindingOutcome, Vec<BindingReason>) {
    combine(
        evaluations,
        BindingOutcome::NotBinding,
        BindingOutcome::Binding,
    )
}

#[implements("FR-073-AC-3", "FR-073-AC-13")]
fn combine_any(
    evaluations: impl Iterator<Item = (BindingOutcome, Vec<BindingReason>)>,
) -> (BindingOutcome, Vec<BindingReason>) {
    combine(
        evaluations,
        BindingOutcome::Binding,
        BindingOutcome::NotBinding,
    )
}

/// Combine terms of which one with the outcome `decisive` decides alone. Without
/// one, an unresolved term leaves the result open, with the reasons of every
/// unresolved term; else it is `otherwise`, naming each reason of the terms once.
#[implements("FR-073-AC-3", "FR-073-AC-13")]
fn combine(
    evaluations: impl Iterator<Item = (BindingOutcome, Vec<BindingReason>)>,
    decisive: BindingOutcome,
    otherwise: BindingOutcome,
) -> (BindingOutcome, Vec<BindingReason>) {
    let mut unresolved = Vec::new();
    let mut resolved = Vec::new();
    for (outcome, reasons) in evaluations {
        if outcome == decisive {
            return (outcome, reasons);
        }
        if outcome == BindingOutcome::Unresolved {
            unresolved.extend(reasons);
            continue;
        }
        for reason in reasons {
            if !resolved.contains(&reason) {
                resolved.push(reason);
            }
        }
    }
    if unresolved.is_empty() {
        (otherwise, resolved)
    } else {
        (BindingOutcome::Unresolved, unresolved)
    }
}

/// What a [`RestrictedClauseSet`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum RestrictedSetKind {
    ClauseSet,
    CrosswalkSet,
}

/// A clause set or a crosswalk set whose text may be used locally but not
/// published.
///
/// Names the set by `authority/id@version` and never carries clause text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictedClauseSet {
    pub kind: RestrictedSetKind,
    pub authority: String,
    pub id: String,
    pub version: String,
    /// Number of clauses that carry text, or of rows of a crosswalk set, each
    /// of which carries a rationale.
    pub text_clauses: usize,
}

/// Report the module's licence-restricted clause sets, then its restricted
/// crosswalk sets, each ordered by authority, id, then version. An empty vector
/// means the module is publishable.
#[implements("FR-101-AC-7")]
pub fn check_publishable(module: &LoadedModule) -> Vec<RestrictedClauseSet> {
    let mut restricted: Vec<RestrictedClauseSet> = module
        .clause_sets
        .iter()
        .filter(|set| set.rights.text == TextRights::Licensed)
        .map(|set| RestrictedClauseSet {
            kind: RestrictedSetKind::ClauseSet,
            authority: set.authority.clone(),
            id: set.id.clone(),
            version: set.version.clone(),
            text_clauses: set.clauses.iter().filter(|c| c.text.is_some()).count(),
        })
        .chain(
            module
                .crosswalk_sets
                .iter()
                .filter(|set| set.rights.text == TextRights::Licensed)
                .map(|set| RestrictedClauseSet {
                    kind: RestrictedSetKind::CrosswalkSet,
                    authority: set.authority.clone(),
                    id: set.id.clone(),
                    version: set.version.clone(),
                    text_clauses: set.rows.len(),
                }),
        )
        .collect();
    restricted.sort_by(|a, b| {
        (a.kind, &a.authority, &a.id, &a.version).cmp(&(b.kind, &b.authority, &b.id, &b.version))
    });
    restricted
}

#[cfg(test)]
mod combination_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::Value;

    fn set(version: &str) -> ClauseSet {
        ClauseSet {
            schema_version: SCHEMA_VERSION.into(),
            authority: "example.test".into(),
            id: "widget-assurance".into(),
            title: "Synthetic widget assurance rules".into(),
            version: version.into(),
            rights: ClauseSetRights {
                structure: StructureRights::Original,
                text: TextRights::Original,
                clearance_ref: None,
            },
            source: None,
            classification_dimensions: BTreeMap::from([(
                "impact".into(),
                ClassificationDimension {
                    values: vec![
                        "low".into(),
                        "medium".into(),
                        "high".into(),
                        "special".into(),
                    ],
                    order: vec![
                        vec!["low".into()],
                        vec!["medium".into()],
                        vec!["high".into()],
                    ],
                },
            )]),
            output_catalog: BTreeMap::from([(
                "test-result".into(),
                ExpectedOutput {
                    kind: "record".into(),
                    description: "A synthetic test result".into(),
                    producers: None,
                },
            )]),
            clauses: vec![Clause {
                id: "W-1".into(),
                force: ClauseForce::Mandatory,
                title: Some("Exercise material widgets".into()),
                text: Some("Exercise each material widget before release.".into()),
                subjects: vec!["widget".into()],
                obligated_actors: vec!["release-owner".into()],
                approval_roles: vec!["reviewer".into()],
                styles: BTreeMap::new(),
                applicability: Some(ApplicabilityExpr::AtLeast {
                    dimension: "impact".into(),
                    value: "medium".into(),
                }),
                expected_outputs: vec!["test-result".into()],
                needs: BTreeMap::new(),
                not_excludable: None,
                source_digests: None,
            }],
            crosswalks: Vec::new(),
        }
    }

    #[test]
    #[trace("FR-073-AC-14")]
    fn a_clause_keeps_the_reason_it_cannot_be_excluded_and_a_blank_one_is_refused() {
        let mut marked = set("1.0.0");
        marked.clauses[0].not_excludable = Some("The source allows no exclusion".into());
        marked.validate().unwrap();
        let written = serde_json::to_value(&marked).unwrap();
        assert_eq!(
            written["clauses"][0]["notExcludable"],
            "The source allows no exclusion"
        );
        assert_eq!(
            serde_json::from_value::<ClauseSet>(written).unwrap(),
            marked
        );
        let unmarked = serde_json::to_value(set("1.0.0")).unwrap();
        assert!(unmarked["clauses"][0].get("notExcludable").is_none());

        let diff = diff_clause_sets(&set("1.0.0"), &{
            let mut after = marked.clone();
            after.version = "2.0.0".into();
            after
        })
        .unwrap();
        assert_eq!(diff.changed.len(), 1);
        let schema: Value =
            serde_json::from_str(include_str!("../schemas/output/clause-diff-v1.schema.json"))
                .unwrap();
        let validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&schema)
            .unwrap();
        assert!(validator
            .validate(&serde_json::to_value(diff).unwrap())
            .is_ok());

        marked.clauses[0].not_excludable = Some("  ".into());
        let error = marked.validate().unwrap_err().to_string();
        assert!(
            error.contains("notExcludable") && error.contains("W-1"),
            "{error}"
        );

        // A member that is present but null or empty is not an absent member.
        let mut null = serde_json::to_value(set("1.0.0")).unwrap();
        null["clauses"][0]["notExcludable"] = Value::Null;
        let yaml = serde_yaml::to_string(&set("1.0.0")).unwrap();
        let empty = yaml.replacen("  force:", "  notExcludable:\n  force:", 1);
        assert_ne!(empty, yaml);
        for loaded in [
            serde_json::from_value::<ClauseSet>(null).unwrap(),
            serde_yaml::from_str::<ClauseSet>(&empty).unwrap(),
        ] {
            let error = loaded.validate().unwrap_err().to_string();
            assert!(error.contains("notExcludable"), "{error}");
        }
    }

    #[test]
    #[trace("FR-073-AC-2", "FR-073-AC-3")]
    fn synthetic_set_validates_and_preserves_three_valued_applicability() {
        let set = set("1.0.0");
        set.validate().unwrap();
        let missing = set.evaluate(&BTreeMap::new());
        assert_eq!(missing.clauses[0].outcome, BindingOutcome::Unresolved);
        let low = set.evaluate(&BTreeMap::from([("impact".into(), "low".into())]));
        assert_eq!(low.clauses[0].outcome, BindingOutcome::NotBinding);
        let high = set.evaluate(&BTreeMap::from([("impact".into(), "high".into())]));
        assert_eq!(high.clauses[0].outcome, BindingOutcome::Binding);
        let incomparable = set.evaluate(&BTreeMap::from([("impact".into(), "special".into())]));
        assert_eq!(incomparable.clauses[0].outcome, BindingOutcome::Unresolved);
    }

    #[test]
    #[trace("FR-073-AC-19")]
    fn the_dimensions_that_a_clause_asks_for_are_found_at_every_depth() {
        let eq = |dimension: &str| ApplicabilityExpr::Eq {
            dimension: dimension.into(),
            value: "x".into(),
        };
        let one_of = ApplicabilityExpr::In {
            dimension: "region".into(),
            values: vec!["x".into()],
        };
        let not = ApplicabilityExpr::Not {
            term: Box::new(ApplicabilityExpr::Any {
                terms: vec![eq("kind"), one_of],
            }),
        };
        let mut fixture = set("1.0.0");
        assert_eq!(fixture.asked_dimensions(), BTreeSet::from(["impact"]));
        let mut second = fixture.clauses[0].clone();
        second.applicability = Some(ApplicabilityExpr::All {
            terms: vec![eq("size"), not],
        });
        fixture.clauses.push(second);
        assert_eq!(
            fixture.asked_dimensions(),
            BTreeSet::from(["impact", "kind", "region", "size"])
        );
        for clause in &mut fixture.clauses {
            clause.applicability = None;
        }
        assert_eq!(fixture.asked_dimensions(), BTreeSet::new());
    }

    #[test]
    #[trace("FR-073-AC-3")]
    fn every_unresolved_term_gives_its_reason_even_when_two_are_identical() {
        let terms = || {
            ["high", "low"]
                .map(|value| ApplicabilityExpr::Eq {
                    dimension: "impact".into(),
                    value: value.into(),
                })
                .to_vec()
        };
        for expr in [
            ApplicabilityExpr::All { terms: terms() },
            ApplicabilityExpr::Any { terms: terms() },
        ] {
            let label = format!("{expr:?}");
            let mut fixture = set("1.0.0");
            fixture.clauses[0].applicability = Some(expr);
            let clause = fixture.evaluate(&BTreeMap::new()).clauses.remove(0);
            assert_eq!(clause.outcome, BindingOutcome::Unresolved, "{label}");
            let codes: Vec<&str> = clause.reasons.iter().map(|r| r.code.as_str()).collect();
            assert_eq!(codes, ["missing_dimension"; 2], "{label}");
        }
    }

    #[test]
    #[trace("FR-073-AC-13")]
    fn a_clause_that_does_not_apply_names_the_context_values_that_decided_it() {
        let eq = |dimension: &str, value: &str| ApplicabilityExpr::Eq {
            dimension: dimension.into(),
            value: value.into(),
        };
        let not = |term| ApplicabilityExpr::Not {
            term: Box::new(term),
        };
        let site_is_field = || eq("site", "field");
        let impact_is_high = || eq("impact", "high");
        let evaluate = |expr: ApplicabilityExpr, context: &[(&str, &str)]| {
            let mut fixture = set("1.0.0");
            fixture.classification_dimensions.insert(
                "site".into(),
                ClassificationDimension {
                    values: vec!["field".into(), "office".into()],
                    order: Vec::new(),
                },
            );
            fixture.clauses[0].applicability = Some(expr);
            fixture.validate().unwrap();
            let context = context
                .iter()
                .map(|(dimension, value)| ((*dimension).into(), (*value).into()))
                .collect();
            let clause = fixture.evaluate(&context).clauses.remove(0);
            let reasons: Vec<(String, Option<String>, String)> = clause
                .reasons
                .into_iter()
                .map(|reason| (reason.code, reason.dimension, reason.message))
                .collect();
            (clause.outcome, reasons)
        };
        let low_office = [("impact", "low"), ("site", "office")];
        let reason = |code: &str, dimension: &str, message: &str| {
            (
                code.to_owned(),
                Some(dimension.to_owned()),
                message.to_owned(),
            )
        };
        let impact = || reason("context_value", "impact", "impact is \"low\"");
        let site = || reason("context_value", "site", "site is \"office\"");
        let at_least = ApplicabilityExpr::AtLeast {
            dimension: "impact".into(),
            value: "medium".into(),
        };
        let one_of = ApplicabilityExpr::In {
            dimension: "impact".into(),
            values: vec!["medium".into(), "high".into()],
        };
        let all = |terms| ApplicabilityExpr::All { terms };
        let any = |terms| ApplicabilityExpr::Any { terms };
        for (expr, expected) in [
            (impact_is_high(), vec![impact()]),
            (at_least, vec![impact()]),
            (one_of, vec![impact()]),
            (not(eq("impact", "low")), vec![impact()]),
            (
                all(vec![eq("impact", "low"), site_is_field()]),
                vec![site()],
            ),
            (all(vec![impact_is_high(), site_is_field()]), vec![impact()]),
            (
                any(vec![impact_is_high(), site_is_field()]),
                vec![impact(), site()],
            ),
            (
                any(vec![impact_is_high(), eq("impact", "medium")]),
                vec![impact()],
            ),
            (
                not(all(vec![eq("impact", "low"), eq("site", "office")])),
                vec![impact(), site()],
            ),
            (
                not(any(vec![site_is_field(), eq("impact", "low")])),
                vec![impact()],
            ),
            (
                not(any(vec![eq("impact", "low"), eq("site", "office")])),
                vec![impact()],
            ),
        ] {
            let label = format!("{expr:?}");
            assert_eq!(
                evaluate(expr, &low_office),
                (BindingOutcome::NotBinding, expected),
                "{label}"
            );
        }
        for expr in [
            eq("impact", "low"),
            not(impact_is_high()),
            any(vec![impact_is_high(), eq("site", "office")]),
            all(vec![eq("impact", "low"), eq("site", "office")]),
        ] {
            let label = format!("{expr:?}");
            assert_eq!(
                evaluate(expr, &low_office),
                (BindingOutcome::Binding, Vec::new()),
                "{label}"
            );
        }
        assert_eq!(
            evaluate(
                any(vec![impact_is_high(), site_is_field()]),
                &[("impact", "low")]
            ),
            (
                BindingOutcome::Unresolved,
                vec![reason(
                    "missing_dimension",
                    "site",
                    "context does not declare site"
                )]
            )
        );
    }

    #[test]
    #[trace("FR-073-AC-1", "FR-073-AC-6")]
    fn rights_fail_closed() {
        let mut fixture = set("1.0.0");
        fixture.rights.text = TextRights::None;
        assert!(fixture
            .validate()
            .unwrap_err()
            .to_string()
            .contains("text rights"));

        let mut duplicate_output = set("1.0.0");
        duplicate_output.clauses[0]
            .expected_outputs
            .push("test-result".into());
        assert!(duplicate_output
            .validate()
            .unwrap_err()
            .to_string()
            .contains("without duplicates"));

        let mut empty_output = set("1.0.0");
        empty_output.output_catalog.insert(
            String::new(),
            ExpectedOutput {
                kind: "record".into(),
                description: "Synthetic".into(),
                producers: None,
            },
        );
        assert!(empty_output
            .validate()
            .unwrap_err()
            .to_string()
            .contains("must not be empty"));
    }

    #[test]
    #[trace("FR-073-AC-4")]
    fn diff_reports_added_removed_and_changed_by_clause_id() {
        let before = set("1.0.0");
        let mut after = set("2.0.0");
        after.clauses[0].force = ClauseForce::Recommended;
        after.clauses.push(Clause {
            id: "W-2".into(),
            force: ClauseForce::Permitted,
            title: None,
            text: None,
            subjects: Vec::new(),
            obligated_actors: Vec::new(),
            approval_roles: Vec::new(),
            styles: BTreeMap::new(),
            applicability: None,
            expected_outputs: Vec::new(),
            needs: BTreeMap::new(),
            not_excludable: None,
            source_digests: None,
        });
        let diff = diff_clause_sets(&before, &after).unwrap();
        assert_eq!(diff.added[0].id, "W-2");
        assert_eq!(diff.changed[0].clause_id, "W-1");
        assert!(diff.removed.is_empty());
    }

    #[test]
    #[trace("FR-073-AC-20")]
    fn a_digest_of_the_source_is_kept_and_checked() {
        let digest = |of: char| format!("sha256:{}", of.to_string().repeat(64));
        let mut marked = set("1.0.0");
        marked.clauses[0].source_digests = Some(SourceDigests {
            rule: None,
            explanation: Some(digest('a')),
        });
        marked.validate().unwrap();
        let written = serde_json::to_value(&marked).unwrap();
        assert_eq!(
            written["clauses"][0]["sourceDigests"],
            serde_json::json!({ "explanation": digest('a') })
        );
        let read: ClauseSet = serde_json::from_value(written).unwrap();
        assert_eq!(read, marked);
        let unmarked = serde_json::to_value(set("1.0.0")).unwrap();
        assert!(unmarked["clauses"][0].get("sourceDigests").is_none());

        for wrong in [
            digest('A'),
            digest('g'),
            digest('a').replace("sha256", "sha1"),
            digest('a')[..70].to_owned(),
            String::new(),
        ] {
            for of_rule in [true, false] {
                let (rule, explanation) = if of_rule {
                    (Some(wrong.clone()), None)
                } else {
                    (None, Some(wrong.clone()))
                };
                marked.clauses[0].source_digests = Some(SourceDigests { rule, explanation });
                let error = marked.validate().unwrap_err().to_string();
                let part = if of_rule { "rule" } else { "explanation" };
                let named = format!("clause \"W-1\" sourceDigests.{part} must be");
                assert!(error.contains(&named), "{wrong}: {error}");
            }
        }
    }

    #[test]
    #[trace("FR-073-AC-21")]
    fn diff_names_the_clauses_whose_own_words_changed_at_the_source() {
        let digest = |of: &str| Some(format!("sha256:{}", of.repeat(64)));
        let edition = |version: &str, clauses: [(&str, Option<String>, Option<String>); 5]| {
            let mut edition = set(version);
            let form = edition.clauses[0].clone();
            edition.clauses = clauses
                .into_iter()
                .map(|(id, rule, explanation)| Clause {
                    id: id.into(),
                    source_digests: Some(SourceDigests { rule, explanation }),
                    ..form.clone()
                })
                .collect();
            edition.crosswalks.clear();
            edition
        };
        let before = edition(
            "1.0.0",
            [
                ("W-1", digest("a"), digest("b")),
                ("W-2", digest("a"), digest("b")),
                ("W-3", digest("a"), None),
                ("W-4", None, digest("b")),
                ("W-5", digest("a"), digest("b")),
            ],
        );
        let after = edition(
            "2.0.0",
            [
                ("W-1", digest("a"), digest("c")),
                ("W-2", digest("d"), digest("b")),
                ("W-3", digest("a"), digest("b")),
                ("W-4", None, digest("b")),
                ("W-6", digest("a"), digest("b")),
            ],
        );
        let diff = diff_clause_sets(&before, &after).unwrap();
        let words = |changed: &str, not_compared| WordsDiff {
            changed: vec![changed.to_owned()],
            not_compared,
        };
        assert_eq!(diff.source_words.rule, words("W-2", 1));
        assert_eq!(diff.source_words.explanation, words("W-1", 1));
        assert!(diff.changed.is_empty(), "{:?}", diff.changed);
        assert_eq!((diff.added.len(), diff.removed.len()), (1, 1));

        let schema: Value =
            serde_json::from_str(include_str!("../schemas/output/clause-diff-v1.schema.json"))
                .unwrap();
        let validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&schema)
            .unwrap();
        let written = serde_json::to_value(&diff).unwrap();
        let errors: Vec<String> = validator
            .iter_errors(&written)
            .map(|error| error.to_string())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");

        // Without a digest nobody knows, and the answer says so.
        let silent = diff_clause_sets(&set("1.0.0"), &set("2.0.0")).unwrap();
        assert_eq!(silent.source_words.rule.not_compared, 1);
        assert_eq!(silent.source_words.explanation.not_compared, 1);
    }

    #[test]
    #[trace("FR-073-AC-1", "FR-073-AC-5")]
    fn module_registry_loads_referenced_set_and_output_schemas_accept_reports() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("clauses")).unwrap();
        std::fs::write(
            root.path().join("manifest.yaml"),
            "name: synthetic-clause-module\nclause_sets:\n  - clauses/widget.json\n",
        )
        .unwrap();
        let fixture = set("1.0.0");
        std::fs::write(
            root.path().join("clauses/widget.json"),
            serde_json::to_vec_pretty(&fixture).unwrap(),
        )
        .unwrap();

        let registry = crate::Registry::load_module(root.path()).unwrap();
        assert!(registry.failures().is_empty());
        let loaded = registry
            .clause_set("example.test", "widget-assurance", "1.0.0")
            .unwrap();
        let report = loaded.evaluate(&BTreeMap::from([("impact".into(), "high".into())]));

        let binding_schema: Value = serde_json::from_str(include_str!(
            "../schemas/output/clause-binding-v1.schema.json"
        ))
        .unwrap();
        let binding_validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&binding_schema)
            .unwrap();
        assert!(binding_validator
            .validate(&serde_json::to_value(report).unwrap())
            .is_ok());

        let mut not_binding = set("1.0.0");
        not_binding.clauses[0].applicability = Some(ApplicabilityExpr::Eq {
            dimension: "impact".into(),
            value: "high".into(),
        });
        let report = not_binding.evaluate(&BTreeMap::from([("impact".into(), "low".into())]));
        assert_eq!(report.clauses[0].outcome, BindingOutcome::NotBinding);
        assert!(!report.clauses[0].reasons.is_empty());
        assert!(binding_validator
            .validate(&serde_json::to_value(report).unwrap())
            .is_ok());

        let diff = diff_clause_sets(loaded, &set("2.0.0")).unwrap();
        let diff_schema: Value =
            serde_json::from_str(include_str!("../schemas/output/clause-diff-v1.schema.json"))
                .unwrap();
        let diff_validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&diff_schema)
            .unwrap();
        assert!(diff_validator
            .validate(&serde_json::to_value(diff).unwrap())
            .is_ok());
    }

    fn with_producers(producers: Option<Vec<&str>>) -> ClauseSet {
        let mut fixture = set("1.0.0");
        fixture
            .output_catalog
            .get_mut("test-result")
            .unwrap()
            .producers = producers.map(|kinds| kinds.into_iter().map(String::from).collect());
        fixture
    }

    #[test]
    #[trace("FR-073-AC-7")]
    fn producers_round_trip_in_order_through_json_and_yaml() {
        let fixture = with_producers(Some(vec!["run", "scan"]));
        let json: ClauseSet =
            serde_json::from_slice(&serde_json::to_vec(&fixture).unwrap()).unwrap();
        let yaml: ClauseSet =
            serde_yaml::from_str(&serde_yaml::to_string(&fixture).unwrap()).unwrap();
        for loaded in [json, yaml] {
            loaded.validate().unwrap();
            assert_eq!(
                loaded.output_catalog["test-result"].producers,
                Some(vec!["run".to_string(), "scan".to_string()])
            );
        }
    }

    #[test]
    #[trace("FR-073-AC-8")]
    fn absent_producers_stay_absent() {
        let fixture = with_producers(None);
        let value = serde_json::to_value(&fixture).unwrap();
        assert!(value["outputCatalog"]["test-result"]
            .get("producers")
            .is_none());
        let loaded: ClauseSet = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.output_catalog["test-result"].producers, None);
        let yaml = serde_yaml::to_string(&fixture).unwrap();
        assert!(!yaml.contains("producers"));
    }

    #[test]
    #[trace("FR-073-AC-9")]
    fn invalid_producers_are_rejected_naming_output_catalog() {
        for producers in [
            vec![],
            vec!["run", "run"],
            vec![""],
            vec!["  "],
            vec![" run"],
            vec!["run "],
        ] {
            let error = with_producers(Some(producers.clone()))
                .validate()
                .unwrap_err()
                .to_string();
            assert!(error.contains("outputCatalog"), "{producers:?}: {error}");
            assert!(error.contains("\"test-result\""), "{producers:?}: {error}");
        }
    }

    #[test]
    #[trace("FR-073-AC-10")]
    fn unknown_producer_kinds_load() {
        with_producers(Some(vec!["vendor-experiment"]))
            .validate()
            .unwrap();
    }

    #[test]
    #[trace("FR-073-AC-11")]
    fn diff_reports_output_catalog_changes_by_name() {
        let before = set("1.0.0");
        let same = diff_clause_sets(&before, &set("2.0.0")).unwrap();
        assert_eq!(same.output_catalog, OutputCatalogDiff::default());

        let mut after = set("2.0.0");
        after.output_catalog.remove("test-result");
        let removed = diff_clause_sets(&before, &after).unwrap().output_catalog;
        assert_eq!(removed.removed[0].name, "test-result");
        assert!(removed.added.is_empty() && removed.changed.is_empty());
        let added = diff_clause_sets(&after, &before).unwrap().output_catalog;
        assert_eq!(added.added[0].name, "test-result");
        assert!(added.removed.is_empty() && added.changed.is_empty());

        let changed_after = with_producers(Some(vec!["run"]));
        let changed = diff_clause_sets(&before, &changed_after)
            .unwrap()
            .output_catalog;
        assert_eq!(changed.changed.len(), 1);
        assert_eq!(changed.changed[0].name, "test-result");
        assert_eq!(changed.changed[0].before.producers, None);
        assert_eq!(
            changed.changed[0].after.producers,
            Some(vec!["run".to_string()])
        );
    }

    #[test]
    #[trace("FR-073-AC-12")]
    fn diff_schema_requires_output_catalog() {
        let schema: Value =
            serde_json::from_str(include_str!("../schemas/output/clause-diff-v1.schema.json"))
                .unwrap();
        let validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&schema)
            .unwrap();
        let validate = |before: &ClauseSet, after: &ClauseSet| {
            let document = serde_json::to_value(diff_clause_sets(before, after).unwrap()).unwrap();
            validator.validate(&document).is_ok()
        };
        let mut with = with_producers(Some(vec!["run"]));
        with.version = "2.0.0".into();
        let mut without = set("2.0.0");
        without
            .output_catalog
            .get_mut("test-result")
            .unwrap()
            .producers = None;
        let mut empty = set("2.0.0");
        empty.output_catalog.clear();
        let base = set("1.0.0");
        assert!(validate(&base, &with));
        assert!(validate(&base, &empty));
        assert!(validate(&empty, &base));
        assert!(validate(&empty, &with));
        assert!(validate(&with, &empty));
        assert!(validate(&with, &without));

        let mut document = serde_json::to_value(diff_clause_sets(&base, &with).unwrap()).unwrap();
        document.as_object_mut().unwrap().remove("outputCatalog");
        assert!(validator.validate(&document).is_err());
    }

    #[test]
    #[trace("FR-073-AC-12")]
    fn diff_schema_rejects_padded_producer_kinds() {
        let schema: Value =
            serde_json::from_str(include_str!("../schemas/output/clause-diff-v1.schema.json"))
                .unwrap();
        let validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(&schema)
            .unwrap();
        let mut with = with_producers(Some(vec!["run"]));
        with.version = "2.0.0".into();
        let mut document =
            serde_json::to_value(diff_clause_sets(&set("1.0.0"), &with).unwrap()).unwrap();
        assert!(validator.validate(&document).is_ok());
        for kind in [" run", "run ", "  ", "run\n"] {
            document["outputCatalog"]["added"] = serde_json::json!([{
                "name": "x", "kind": "record", "description": "d", "producers": [kind]
            }]);
            assert!(validator.validate(&document).is_err(), "{kind:?}");
        }
    }
}
