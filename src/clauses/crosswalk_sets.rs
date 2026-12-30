//! Crosswalk sets: versioned mappings between two clause sets, held apart from
//! both (FR-101).
//!
//! A crosswalk is an aid to reading. Nothing here turns a row into a binding, a
//! discharge or a compliance value, and no caller should.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::{
    read_set_file, ClauseRef, ClauseSet, ClauseSetError, ClauseSetKey, ClauseSetRights,
    CrosswalkRelation, TextRights,
};
use crate::loader::LoadedModule;

const SCHEMA_VERSION: &str = "crosswalk-set-v1";

/// How far the subject matter of two clauses overlaps, read from the `from`
/// clause to the `to` clause. No value states that evidence for one clause
/// counts for the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CrosswalkRelationship {
    Equal,
    SubsetOf,
    SupersetOf,
    IntersectsWith,
    NoRelationship,
}

impl CrosswalkRelationship {
    /// The value as a crosswalk-set file writes it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::SubsetOf => "subset_of",
            Self::SupersetOf => "superset_of",
            Self::IntersectsWith => "intersects_with",
            Self::NoRelationship => "no_relationship",
        }
    }
}

/// How the rows of a crosswalk set were made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrosswalkProvenance {
    pub method: String,
    /// The public method that the relationships follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
}

/// One mapping from a clause of the `from` set to a clause of the `to` set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrosswalkRow {
    pub from_clause: String,
    pub to_clause: String,
    pub relationship: CrosswalkRelationship,
    /// The author's judgement of the overlap, 1 to 10. Carried, never computed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
    /// The relation the row had as an inline crosswalk, for rows that came from
    /// one. The engine does not convert it into `relationship` or back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_relation: Option<CrosswalkRelation>,
    pub rationale: String,
}

/// The mappings between two clause sets, with a key, rights and provenance of
/// their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrosswalkSet {
    pub schema_version: String,
    pub authority: String,
    pub id: String,
    pub title: String,
    pub version: String,
    /// `text` governs the rationales of the rows.
    pub rights: ClauseSetRights,
    pub provenance: CrosswalkProvenance,
    pub from: ClauseSetKey,
    pub to: ClauseSetKey,
    pub rows: Vec<CrosswalkRow>,
}

impl CrosswalkSet {
    pub fn key(&self) -> ClauseSetKey {
        ClauseSetKey {
            authority: self.authority.clone(),
            id: self.id.clone(),
            version: self.version.clone(),
        }
    }

    #[implements("FR-101-AC-3")]
    pub fn validate(&self) -> Result<(), ClauseSetError> {
        let key = self.key();
        let invalid =
            |reason: String| ClauseSetError::Invalid(format!("crosswalk set {key}: {reason}"));
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid(format!(
                "unsupported schemaVersion {:?}",
                self.schema_version
            )));
        }
        for (name, value) in [
            ("authority", &self.authority),
            ("id", &self.id),
            ("title", &self.title),
            ("version", &self.version),
            ("provenance.method", &self.provenance.method),
            ("from.authority", &self.from.authority),
            ("from.id", &self.from.id),
            ("from.version", &self.from.version),
            ("to.authority", &self.to.authority),
            ("to.id", &self.to.id),
            ("to.version", &self.to.version),
        ] {
            if value.trim().is_empty() {
                return Err(invalid(format!("{name} must not be empty")));
            }
        }
        self.rights.validate().map_err(&invalid)?;
        if self.rights.text == TextRights::None && !self.rows.is_empty() {
            return Err(invalid(
                "a row carries a rationale, which rights.text none prohibits".into(),
            ));
        }
        if self.from == self.to {
            return Err(invalid(format!("from and to are both {}", self.from)));
        }
        let mut pairs = BTreeSet::new();
        for row in &self.rows {
            let invalid = |reason: &str| {
                invalid(format!(
                    "row {:?} to {:?} {reason}",
                    row.from_clause, row.to_clause
                ))
            };
            if row.from_clause.trim().is_empty() || row.to_clause.trim().is_empty() {
                return Err(invalid("names no clause on one side"));
            }
            if row.rationale.trim().is_empty() {
                return Err(invalid("has no rationale"));
            }
            if row
                .strength
                .is_some_and(|strength| !(1..=10).contains(&strength))
            {
                return Err(invalid("has a strength outside 1 to 10"));
            }
            if !pairs.insert((&row.from_clause, &row.to_clause)) {
                return Err(invalid("stands twice"));
            }
        }
        Ok(())
    }
}

#[implements("FR-101-AC-1", "FR-101-AC-2")]
pub(crate) fn load_crosswalk_set(
    root: &Path,
    relative: &str,
) -> Result<CrosswalkSet, ClauseSetError> {
    let set: CrosswalkSet = read_set_file(root, relative, &super::members::CROSSWALK_SET)?;
    set.validate()?;
    Ok(set)
}

/// One of the two clause sets that a crosswalk set maps between.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CrosswalkSide {
    From,
    To,
}

/// Whether a clause set is loaded in the exact version a crosswalk set names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CrosswalkAvailability {
    Available,
    Unavailable,
}

/// A clause that a row names and the loaded clause set does not contain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownCrosswalkClause {
    pub side: CrosswalkSide,
    pub clause: ClauseRef,
}

/// How a crosswalk set stands against the loaded clause sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrosswalkResolution {
    pub from: CrosswalkAvailability,
    pub to: CrosswalkAvailability,
    /// Each clause id that an available side does not contain, once, in row
    /// order, the `from` side first.
    pub unknown_clauses: Vec<UnknownCrosswalkClause>,
}

/// Resolve both ends of `set` against the clause sets in `loaded`. A side that is
/// not loaded is `Unavailable`, and no row is checked against it. Of two loaded
/// sets with one key the first counts, as in the registry.
#[implements("FR-101-AC-4", "FR-101-AC-5")]
pub fn resolve_crosswalk_set<'a>(
    set: &CrosswalkSet,
    loaded: impl IntoIterator<Item = &'a ClauseSet>,
) -> CrosswalkResolution {
    let mut from = None;
    let mut to = None;
    for clause_set in loaded {
        let key = clause_set.key();
        if key == set.from {
            from.get_or_insert(clause_set);
        } else if key == set.to {
            to.get_or_insert(clause_set);
        }
    }
    let mut unknown_clauses = Vec::new();
    let mut resolve = |side: CrosswalkSide, key: &ClauseSetKey, loaded: Option<&ClauseSet>| {
        let Some(loaded) = loaded else {
            return CrosswalkAvailability::Unavailable;
        };
        let known: BTreeSet<&str> = loaded.clauses.iter().map(|c| c.id.as_str()).collect();
        let mut named = BTreeSet::new();
        for row in &set.rows {
            let id = match side {
                CrosswalkSide::From => &row.from_clause,
                CrosswalkSide::To => &row.to_clause,
            };
            if !known.contains(id.as_str()) && named.insert(id) {
                unknown_clauses.push(UnknownCrosswalkClause {
                    side,
                    clause: ClauseRef {
                        set: key.clone(),
                        clause: id.clone(),
                    },
                });
            }
        }
        CrosswalkAvailability::Available
    };
    let from = resolve(CrosswalkSide::From, &set.from, from);
    let to = resolve(CrosswalkSide::To, &set.to, to);
    CrosswalkResolution {
        from,
        to,
        unknown_clauses,
    }
}

/// Where a crosswalk entry stands.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CrosswalkOrigin {
    /// Inline in the clause set with this key.
    ClauseSet(ClauseSetKey),
    /// In the crosswalk set with this key.
    CrosswalkSet(ClauseSetKey),
}

impl CrosswalkOrigin {
    /// The key of the set that states the crosswalk, whichever kind it is.
    pub fn key(&self) -> &ClauseSetKey {
        match self {
            Self::ClauseSet(key) | Self::CrosswalkSet(key) => key,
        }
    }
}

/// The relation of an entry, in the words of its origin. Neither vocabulary is
/// converted into the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum CrosswalkEntryRelation {
    /// The relation of an inline crosswalk.
    Inline(CrosswalkRelation),
    /// The relationship of a crosswalk-set row.
    Set(CrosswalkRelationship),
}

/// One crosswalk, inline or from a crosswalk set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrosswalkEntry {
    pub origin: CrosswalkOrigin,
    pub from: ClauseRef,
    pub to: ClauseRef,
    pub relation: CrosswalkEntryRelation,
    /// [`CrosswalkRow::source_relation`] of a crosswalk-set row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_relation: Option<CrosswalkRelation>,
    /// Absent when the origin gives none, or when its text is `licensed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
}

/// Every crosswalk of a set of modules, to be looked up from either end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrosswalkIndex {
    entries: Vec<CrosswalkEntry>,
    by_clause: BTreeMap<ClauseRef, Vec<(CrosswalkSide, usize)>>,
}

impl CrosswalkIndex {
    /// Every entry: the modules in the order given, and in each module the
    /// inline crosswalks before the crosswalk sets, in file order.
    pub fn entries(&self) -> &[CrosswalkEntry] {
        &self.entries
    }

    /// The entries that name `clause`, each with the end at which it does.
    pub fn at(&self, clause: &ClauseRef) -> impl Iterator<Item = (CrosswalkSide, &CrosswalkEntry)> {
        self.by_clause
            .get(clause)
            .into_iter()
            .flatten()
            .filter_map(|(side, index)| Some((*side, self.entries.get(*index)?)))
    }

    fn push(&mut self, entry: CrosswalkEntry) {
        let index = self.entries.len();
        for (side, clause) in [
            (CrosswalkSide::From, &entry.from),
            (CrosswalkSide::To, &entry.to),
        ] {
            self.by_clause
                .entry(clause.clone())
                .or_default()
                .push((side, index));
        }
        self.entries.push(entry);
    }
}

/// Gather the inline crosswalks and the crosswalk-set rows of `modules`. Of two
/// sets of one kind with one key only the first counts, as in the registry.
#[implements("FR-101-AC-6", "FR-101-AC-7", "FR-101-AC-11")]
pub fn crosswalk_index(modules: &[LoadedModule]) -> CrosswalkIndex {
    let mut index = CrosswalkIndex::default();
    let mut clause_sets = BTreeSet::new();
    let mut crosswalk_sets = BTreeSet::new();
    for module in modules {
        for set in &module.clause_sets {
            let key = set.key();
            if !clause_sets.insert(key.clone()) {
                continue;
            }
            let licensed = set.rights.text == TextRights::Licensed;
            for crosswalk in &set.crosswalks {
                index.push(CrosswalkEntry {
                    origin: CrosswalkOrigin::ClauseSet(key.clone()),
                    from: ClauseRef {
                        set: key.clone(),
                        clause: crosswalk.source_clause.clone(),
                    },
                    to: crosswalk.target.clone(),
                    relation: CrosswalkEntryRelation::Inline(crosswalk.relation.clone()),
                    source_relation: None,
                    rationale: crosswalk.rationale.clone().filter(|_| !licensed),
                });
            }
        }
        for set in &module.crosswalk_sets {
            if !crosswalk_sets.insert(set.key()) {
                continue;
            }
            let licensed = set.rights.text == TextRights::Licensed;
            for row in &set.rows {
                index.push(CrosswalkEntry {
                    origin: CrosswalkOrigin::CrosswalkSet(set.key()),
                    from: ClauseRef {
                        set: set.from.clone(),
                        clause: row.from_clause.clone(),
                    },
                    to: ClauseRef {
                        set: set.to.clone(),
                        clause: row.to_clause.clone(),
                    },
                    relation: CrosswalkEntryRelation::Set(row.relationship),
                    source_relation: row.source_relation.clone(),
                    rationale: (!licensed).then(|| row.rationale.clone()),
                });
            }
        }
    }
    index
}
