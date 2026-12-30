//! Fingerprints of a source's own words (FR-073 "Digests of the source").
//!
//! A pack often may not hold the words of a rule, or holds nothing of the
//! explanation that is published beside it. A digest lets two editions be
//! compared without either.

use serde::{Deserialize, Serialize};

use ix_trace_rs::implements;

use super::{Clause, ClauseSet, ClauseSetError};

/// `sha256:` and 64 lower-case hexadecimal digits, for each part of a clause that
/// the source publishes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDigests {
    /// Of the rule itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Of the explanation that the source publishes with the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
}

/// What two editions say about one part of the clauses that are in both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordsDiff {
    /// The clauses whose words changed, in the order of their ids.
    pub changed: Vec<String>,
    /// How many clauses have no digest in one of the editions, so nobody knows.
    pub not_compared: usize,
}

/// The comparison of the source's own words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceWordsDiff {
    /// The rules.
    pub rule: WordsDiff,
    /// The explanations.
    pub explanation: WordsDiff,
}

fn is_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// Refuses a digest in another form: it would differ from the same words.
#[implements("FR-073-AC-20")]
pub(super) fn validate(clause: &Clause) -> Result<(), ClauseSetError> {
    let Some(digests) = &clause.source_digests else {
        return Ok(());
    };
    let parts = [
        ("rule", &digests.rule),
        ("explanation", &digests.explanation),
    ];
    for (name, value) in parts {
        if value.as_deref().is_some_and(|value| !is_digest(value)) {
            return Err(ClauseSetError::Invalid(format!(
                "clause {:?} sourceDigests.{name} must be sha256: and 64 lower-case hexadecimal digits",
                clause.id
            )));
        }
    }
    Ok(())
}

/// Compares the clauses that both editions have.
#[implements("FR-073-AC-21")]
pub(super) fn diff(before: &ClauseSet, after: &ClauseSet) -> SourceWordsDiff {
    let part = |of: fn(&SourceDigests) -> Option<&str>| {
        let digest = |clause: &Clause| {
            let digests = clause.source_digests.as_ref();
            digests.and_then(of).map(str::to_owned)
        };
        let mut found = WordsDiff::default();
        for clause in &before.clauses {
            let Some(other) = after.clauses.iter().find(|other| other.id == clause.id) else {
                continue;
            };
            match (digest(clause), digest(other)) {
                (Some(before), Some(after)) if before != after => {
                    found.changed.push(clause.id.clone());
                }
                (Some(_), Some(_)) => {}
                _ => found.not_compared += 1,
            }
        }
        found.changed.sort();
        found
    };
    SourceWordsDiff {
        rule: part(|digests| digests.rule.as_deref()),
        explanation: part(|digests| digests.explanation.as_deref()),
    }
}
