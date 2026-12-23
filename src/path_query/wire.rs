use std::fmt::{self, Display, Write};

use serde::{Deserialize, Serialize};

use crate::assurance::AssuranceModulePremise;

macro_rules! tokens {
    ($(#[$metadata:meta])* pub enum $name:ident { $($variant:ident => $token:literal),+ $(,)? }) => {
        $(#[$metadata])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name {
            $(#[doc = $token] #[serde(rename = $token)] $variant,)+
        }
        impl $name {
            /// Stable wire spelling.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $token,)+ }
            }
            /// All values in declaration order.
            pub const fn all() -> &'static [Self] {
                &[$(Self::$variant,)+]
            }
            /// Read the exact wire spelling.
            pub fn from_code(token: &str) -> Option<Self> {
                match token { $($token => Some(Self::$variant),)+ _ => None }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

pub(super) use tokens;

tokens! {
    /// Fatal query failure codes.
    pub enum PathQueryErrorCode {
        InvalidRequest => "invalid_request", InvalidPolicy => "invalid_policy",
        UnknownPolicy => "unknown_policy", InvalidStep => "invalid_step",
        PolicyRefusal => "policy_refusal", RevisionMismatch => "revision_mismatch",
        AmbiguousSeed => "ambiguous_seed", InvalidSeed => "invalid_seed",
    }
}

/// A fatal query error. A failure produces no partial report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{code}: {subject}")]
pub struct PathQueryError {
    /// Machine-readable reason.
    pub code: PathQueryErrorCode,
    /// Offending JSON pointer or named query premise.
    pub subject: String,
    /// Possible canonical addresses for an ambiguous seed.
    pub candidates: Vec<String>,
}

impl PathQueryError {
    pub(super) fn new(code: PathQueryErrorCode, subject: impl Into<String>) -> Self {
        Self {
            code,
            subject: subject.into(),
            candidates: Vec::new(),
        }
    }

    pub(super) fn invalid(pointer: impl Into<String>) -> Self {
        Self::new(PathQueryErrorCode::InvalidRequest, pointer)
    }
}

impl From<PathQueryError> for crate::diagnostic::Diagnostic {
    fn from(error: PathQueryError) -> Self {
        Self::PathQueryError {
            code: error.code,
            subject: error.subject,
            candidates: error.candidates,
        }
    }
}

tokens! {
    /// Snapshot coverage reported by the caller or source adapter.
    pub enum Coverage {
        Complete => "complete", Partial => "partial", Stale => "stale", Unavailable => "unavailable",
    }
}

tokens! {
    /// Direction relative to the authored relationship.
    pub enum Direction { Forward => "forward", Reverse => "reverse" }
}

tokens! {
    /// Normalized role of an independent evidence record.
    pub enum EvidenceKind {
        Assessment => "assessment", Authority => "authority", Declaration => "declaration",
        Observation => "observation", Package => "package",
    }
}

tokens! {
    /// Native source of an evidence or verification record.
    pub enum Producer { Dossier => "dossier", Filament => "filament", Quire => "quire", Quoin => "quoin" }
}

tokens! {
    /// Gap code in the report's lexical ordering.
    pub enum GapCode {
        AmbiguousEdge => "ambiguous_edge", AmbiguousEvidence => "ambiguous_evidence",
        AmbiguousNode => "ambiguous_node", DanglingTarget => "dangling_target",
        EvidencePremiseMismatch => "evidence_premise_mismatch",
        InsufficientConfidence => "insufficient_confidence", InvalidDeclaration => "invalid_declaration",
        InvalidValidity => "invalid_validity", MissingEvidence => "missing_evidence",
        MissingField => "missing_field", MissingMember => "missing_member", MissingSeed => "missing_seed",
        MissingSpan => "missing_span", PartialSource => "partial_source", StaleEvidence => "stale_evidence",
        StaleSource => "stale_source", TypeMismatch => "type_mismatch", UnavailableEvidence => "unavailable_evidence",
    }
}

tokens! {
    /// A limit that suppressed a transition, path, or work item.
    pub enum Truncation { MaxDepth => "max_depth", MaxPaths => "max_paths", MaxWork => "max_work" }
}

tokens! {
    /// Whether the report can establish absence within its pinned scope.
    pub enum ReportStatus { Complete => "complete", Partial => "partial" }
}

/// Canonical FR-103 wire address ordered by its encoded bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Address(String);

impl Address {
    /// Encode a nonempty local artifact id under a valid member identity.
    pub fn new(repo: &str, id: &str) -> Option<Self> {
        let repo = normalize_repo(repo)?;
        if id.is_empty() {
            return None;
        }
        let mut address = format!("ix://{repo}/");
        for byte in id.bytes() {
            if unreserved(byte) {
                address.push(char::from(byte));
            } else {
                let _ = write!(address, "%{byte:02X}");
            }
        }
        Some(Self(address))
    }

    /// Read a canonically encoded local id and normalize the authority.
    pub fn parse(value: &str) -> Option<Self> {
        let rest = value.strip_prefix("ix://")?;
        let (repo, id) = rest.rsplit_once('/')?;
        let mut bytes = id.bytes();
        let mut decoded = Vec::with_capacity(id.len());
        while let Some(byte) = bytes.next() {
            if byte == b'%' {
                let high = upper_hex(bytes.next()?)?;
                let low = upper_hex(bytes.next()?)?;
                let byte = (high << 4) | low;
                if unreserved(byte) {
                    return None;
                }
                decoded.push(byte);
            } else if unreserved(byte) {
                decoded.push(byte);
            } else {
                return None;
            }
        }
        Self::new(repo, std::str::from_utf8(&decoded).ok()?)
    }

    /// Lowercase member identity.
    pub fn repo(&self) -> &str {
        self.0[5..].rsplit_once('/').map_or("", |(repo, _)| repo)
    }

    /// Encoded canonical address.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn upper_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

pub(super) fn normalize_repo(repo: &str) -> Option<String> {
    let (org, name) = repo.split_once('/')?;
    let segment = |part: &str| {
        !part.is_empty() && part != "." && part != ".." && part.bytes().all(unreserved)
    };
    (segment(org) && segment(name)).then(|| repo.to_ascii_lowercase())
}

/// UTC timestamp in the fixed-width FR-103 spelling, ordered chronologically.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct UtcTime(String);

impl UtcTime {
    /// Read a real calendar date and a time with seconds 00–59 in UTC.
    pub fn parse(value: &str) -> Option<Self> {
        let bytes = value.as_bytes();
        let [_, _, _, _, b'-', _, _, b'-', _, _, b'T', _, _, b':', _, _, b':', _, _, b'Z'] = bytes
        else {
            return None;
        };
        let decimal = |part: &[u8]| {
            part.iter().try_fold(0u16, |n, digit| {
                digit
                    .is_ascii_digit()
                    .then(|| n * 10 + u16::from(*digit - b'0'))
            })
        };
        let year = decimal(&bytes[..4])?;
        let month = decimal(&bytes[5..7])?;
        let day = decimal(&bytes[8..10])?;
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        ((1..=days).contains(&day)
            && decimal(&bytes[11..13])? < 24
            && decimal(&bytes[14..16])? < 60
            && decimal(&bytes[17..19])? < 60)
            .then(|| Self(value.to_owned()))
    }

    /// Canonical timestamp text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for UtcTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Immutable identity of the selected path policy.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyIdentity {
    /// Policy identifier.
    pub id: String,
    /// Exact policy version.
    pub version: String,
}

impl Display for PolicyIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.id, self.version)
    }
}

/// One requested or effective snapshot in the graph's scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryMember {
    /// Repository identity.
    pub repo: String,
    /// Immutable source revision.
    pub revision: String,
    /// Snapshot coverage.
    pub coverage: Coverage,
}

/// Traversal limits in request and report order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct QueryLimits {
    /// Maximum number of hops in one path.
    pub max_depth: usize,
    /// Maximum number of distinct paths returned.
    pub max_paths: usize,
    /// Maximum count of lookups, states and candidates visited.
    pub max_work: usize,
}

/// Exact source identity of a located relationship declaration.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Occurrence {
    /// Authoring member.
    pub repo: String,
    /// Revision of the authoring member.
    pub revision: String,
    /// Slash-separated repository-relative path.
    pub path: String,
    /// Half-open byte offsets.
    pub span: [u64; 2],
    /// Qualified family name.
    pub family: String,
}

/// One transition across an authored occurrence.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct PathHop {
    /// Requested step name.
    pub step: String,
    /// Direction requested by the step.
    pub direction: Direction,
    /// Original declaration locus.
    pub occurrence: Occurrence,
    /// Node reached in the requested direction.
    pub reached: Address,
}

/// Structural witness identity used in evidence bindings and gaps.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct PathIdentity {
    /// Initial qualified seed.
    pub root: Address,
    /// Ordered sequence of consumed occurrences.
    pub hops: Vec<PathHop>,
}

/// Native versioned record identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProducerKey {
    /// Native producer token.
    pub producer: Producer,
    /// Producer's immutable record id within its revision.
    pub record_id: String,
    /// Producer's record revision.
    pub record_revision: String,
}

/// Accepted export contract supplied by Quoin, with the FR-067 module premise types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidencePremises {
    /// Export format name.
    pub format: String,
    /// Export format version.
    pub format_version: u32,
    /// Canonically ordered module versions and schema premises.
    pub modules: Vec<AssuranceModulePremise>,
}

/// One independent native record joined to the exact witness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JoinedEvidence {
    /// Evidence role.
    pub kind: EvidenceKind,
    /// Versioned producer identity, flattened in the wire object.
    #[serde(flatten)]
    pub key: ProducerKey,
    /// Producer's native outcome.
    pub outcome: String,
    /// Producer's accepted export premises when applicable.
    pub premises: Option<EvidencePremises>,
}

/// One bounded structural witness and all joined records, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathWitness {
    /// Initial qualified seed.
    pub root: Address,
    /// Ordered sequence of consumed occurrences.
    pub hops: Vec<PathHop>,
    /// Matching native evidence, ordered by kind and producer key.
    pub evidence: Vec<JoinedEvidence>,
}

/// A query limitation with the applicable declaration or evidence context.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct PathGap {
    /// Gap condition.
    pub code: GapCode,
    /// Affected authoring or scoped member, when available.
    pub repo: Option<String>,
    /// Step in which the gap was discovered, when applicable.
    pub step: Option<String>,
    /// Locus of the declaration, when available.
    pub occurrence: Option<Occurrence>,
    /// Condition-specific field, address, target or evidence kind.
    pub reference: Option<String>,
    /// Exact affected witness for an evidence gap.
    pub path: Option<PathIdentity>,
    /// Versioned producer key for a record-specific gap.
    pub evidence_ref: Option<ProducerKey>,
}

impl PathGap {
    pub(super) fn new(code: GapCode) -> Self {
        Self {
            code,
            repo: None,
            step: None,
            occurrence: None,
            reference: None,
            path: None,
            evidence_ref: None,
        }
    }
}

/// Canonical report. Serialize this type directly to preserve field order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathQueryReport {
    /// Report schema id.
    pub schema: &'static str,
    /// Selected policy identity.
    pub policy: PolicyIdentity,
    /// Case-sensitive evidence binding scope.
    pub scope: String,
    /// Query time for validity and evidence binding.
    pub as_of: UtcTime,
    /// Scoped snapshots with effective coverage.
    pub members: Vec<QueryMember>,
    /// Applied search limits.
    pub limits: QueryLimits,
    /// Witnesses in discovery order.
    pub paths: Vec<PathWitness>,
    /// Ordered distinct gaps.
    pub gaps: Vec<PathGap>,
    /// Applicable truncation tokens in contract order.
    pub truncation: Vec<Truncation>,
    /// Completeness of the bounded search.
    pub status: ReportStatus,
}

#[cfg(test)]
mod calendar_tests;
