//! A holder's private text is separate from the clause set and its reports.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::Deserialize;

use super::{ClauseSet, TextRights};
use crate::parser::repeated_keys::{keys_repeated_in, repeated_json_key};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    title: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Document {
    schema_version: String,
    set: String,
    entries: BTreeMap<String, Entry>,
}

/// An overlay never serializes into a module, binding or report.
pub struct TextOverlay(Document);

impl TextOverlay {
    /// The exact key this overlay belongs to.
    pub fn set(&self) -> &str {
        &self.0.set
    }

    /// Inspect coverage without exposing private titles or text.
    pub fn coverage(&self) -> impl Iterator<Item = (&str, bool)> {
        self.0.entries.iter().map(|(id, entry)| {
            (
                id.as_str(),
                entry.text.as_deref().is_some_and(|s| !s.trim().is_empty()),
            )
        })
    }
}

/// One row for a local reader. No rights or executable clause data are copied.
pub struct OverlaidClause<'a> {
    pub id: &'a str,
    pub title: Option<&'a str>,
    pub text: Option<&'a str>,
    pub missing: bool,
}

/// A display-only view borrowing both inputs. It cannot act as a clause set.
pub struct OverlaidClauseSet<'a> {
    clauses: Vec<OverlaidClause<'a>>,
}

impl<'a> OverlaidClauseSet<'a> {
    pub fn clauses(&self) -> &[OverlaidClause<'a>] {
        &self.clauses
    }
}

/// Never wrap parser errors: even their Debug output can quote licensed values.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OverlayError {
    #[error("cannot read clause text overlay")]
    Read,
    #[error("invalid clause text overlay")]
    Invalid,
    #[error("overlay for {actual} does not match {expected}")]
    WrongSet { expected: String, actual: String },
    #[error("clause set {0} does not have text rights none")]
    Rights(String),
    #[error("unknown clause id {0}")]
    UnknownClause(String),
}

/// Load a local JSON or YAML overlay. No module discovery is performed.
#[implements("FR-102-AC-1", "FR-102-AC-7")]
pub fn load_text_overlay(path: &Path) -> Result<TextOverlay, OverlayError> {
    let bytes = std::fs::read(path).map_err(|_| OverlayError::Read)?;
    parse_text_overlay(&bytes, path.extension().is_some_and(|ext| ext == "json"))
}

/// Read an already-opened private file without reopening a path checked by the caller.
#[implements("FR-102-AC-1", "FR-102-AC-7")]
pub fn parse_text_overlay(bytes: &[u8], is_json: bool) -> Result<TextOverlay, OverlayError> {
    let doc: Document = if is_json {
        if repeated_json_key(bytes).is_some() {
            return Err(OverlayError::Invalid);
        }
        serde_json::from_slice(bytes).map_err(|_| OverlayError::Invalid)?
    } else {
        if !keys_repeated_in(bytes, 1)
            .map_err(|_| OverlayError::Invalid)?
            .is_empty()
        {
            return Err(OverlayError::Invalid);
        }
        serde_yaml::from_slice(bytes).map_err(|_| OverlayError::Invalid)?
    };
    let (authority, rest) = doc.set.split_once('/').ok_or(OverlayError::Invalid)?;
    let (id, version) = rest.split_once('@').ok_or(OverlayError::Invalid)?;
    if doc.schema_version != "clause-text-overlay-v1"
        || [authority, id, version].iter().any(|part| {
            part.trim().is_empty()
                || part.contains(['/', '@'])
                || part.chars().any(char::is_control)
        })
    {
        return Err(OverlayError::Invalid);
    }
    Ok(TextOverlay(doc))
}

/// Join for display only, retaining the installed set's order and omissions.
#[implements(
    "FR-102-AC-1",
    "FR-102-AC-2",
    "FR-102-AC-3",
    "FR-102-AC-4",
    "FR-102-AC-5",
    "FR-102-AC-7"
)]
pub fn apply_text_overlay<'a>(
    set: &'a ClauseSet,
    overlay: &'a TextOverlay,
) -> Result<OverlaidClauseSet<'a>, OverlayError> {
    let expected = format!("{}/{}@{}", set.authority, set.id, set.version);
    if overlay.set() != expected {
        return Err(OverlayError::WrongSet {
            expected,
            actual: overlay.set().to_owned(),
        });
    }
    if set.rights.text != TextRights::None {
        return Err(OverlayError::Rights(expected));
    }
    let known: BTreeSet<_> = set
        .clauses
        .iter()
        .map(|clause| clause.id.as_str())
        .collect();
    if let Some(id) = overlay
        .0
        .entries
        .keys()
        .find(|id| !known.contains(id.as_str()))
    {
        return Err(OverlayError::UnknownClause(id.clone()));
    }
    let clauses = set
        .clauses
        .iter()
        .map(|clause| {
            let entry = overlay.0.entries.get(&clause.id);
            OverlaidClause {
                id: &clause.id,
                title: entry.and_then(|e| e.title.as_deref()),
                text: entry.and_then(|e| e.text.as_deref()),
                missing: entry.is_none(),
            }
        })
        .collect();
    Ok(OverlaidClauseSet { clauses })
}
