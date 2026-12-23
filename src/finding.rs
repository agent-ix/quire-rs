//! Stable structured guidance shared by machine-generated findings.

use serde::{Deserialize, Serialize};

/// A finding's affected subject, repair target, and one safe next move.
///
/// The next move is an enum so a producer cannot serialize both a prescribed
/// remedy and an uncertainty-shaped diagnostic step. Human messages remain a
/// separate backward-compatible surface; consumers grade these typed fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingGuidance {
    pub subject: String,
    pub change_target: String,
    #[serde(flatten)]
    pub next_move: FindingNextMove,
}

impl FindingGuidance {
    pub fn remedy(
        subject: impl Into<String>,
        change_target: impl Into<String>,
        remedy: impl Into<String>,
    ) -> Self {
        Self {
            subject: subject.into(),
            change_target: change_target.into(),
            next_move: FindingNextMove::Remedy {
                remedy: remedy.into(),
            },
        }
    }

    pub fn diagnostic(
        subject: impl Into<String>,
        change_target: impl Into<String>,
        next_diagnostic_step: impl Into<String>,
    ) -> Self {
        Self {
            subject: subject.into(),
            change_target: change_target.into(),
            next_move: FindingNextMove::NextDiagnosticStep {
                next_diagnostic_step: next_diagnostic_step.into(),
            },
        }
    }
}

/// Exactly one action shape, flattened beside the rest of the finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum FindingNextMove {
    Remedy { remedy: String },
    NextDiagnosticStep { next_diagnostic_step: String },
}

/// What the engine knows about where a finding comes from, in the names the
/// module and the document use. Document and bundle findings share it, and a
/// surface leaves out each member that is `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct FindingSource {
    /// The archetype whose contract the finding fails, or that the declaration
    /// selects documents by.
    pub archetype: Option<String>,
    /// The name the module gives the failed declaration: a `body_extraction`
    /// key, or the `name` of a traceability declaration.
    pub declaration: Option<String>,
    /// The id the document gives the table row or criterion.
    pub row_id: Option<String>,
}

impl FindingSource {
    /// A finding about the contract of `archetype`.
    pub(crate) fn archetype(archetype: impl Into<String>) -> Self {
        Self {
            archetype: Some(archetype.into()),
            ..Self::default()
        }
    }

    /// A finding about a declaration that names no one archetype.
    pub(crate) fn declaration(declaration: impl Into<String>) -> Self {
        Self::default().declared_by(declaration)
    }

    /// This source, narrowed to one declaration.
    pub(crate) fn declared_by(mut self, declaration: impl Into<String>) -> Self {
        self.declaration = Some(declaration.into());
        self
    }

    /// This source, narrowed to one row where the row has an id.
    pub(crate) fn at_row(mut self, row_id: Option<String>) -> Self {
        self.row_id = row_id.filter(|id| !id.trim().is_empty());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remedy_and_diagnostic_step_are_mutually_exclusive_on_the_wire() {
        let remedy = serde_json::to_value(FindingGuidance::remedy("row", "cell", "fix it"))
            .expect("guidance serializes");
        assert_eq!(
            remedy,
            json!({"subject": "row", "change_target": "cell", "remedy": "fix it"})
        );

        let diagnostic = serde_json::to_value(FindingGuidance::diagnostic(
            "metric",
            "trace forms",
            "inspect the census",
        ))
        .expect("guidance serializes");
        assert_eq!(
            diagnostic,
            json!({
                "subject": "metric",
                "change_target": "trace forms",
                "next_diagnostic_step": "inspect the census"
            })
        );
    }

    #[test]
    fn pre_guidance_coverage_diagnostics_still_deserialize() {
        let diagnostic: crate::coverage::CoverageDiagnostic = serde_json::from_value(json!({
            "declaration": "acceptance-criterion",
            "reason": "section-matches-nothing",
            "message": "the declared section matched no heading"
        }))
        .expect("old diagnostic payload remains readable");

        assert_eq!(diagnostic.guidance, None);
    }
}
