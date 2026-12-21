//! FR-103 paths over an immutable index of resolved declaration occurrences.

mod engine;
mod index;
mod load;
mod model;
mod request;
mod wire;
mod yaml;

pub use engine::query_paths;
pub use index::{
    OccurrenceLocation, OccurrenceTarget, OccurrenceValidity, OccurrenceVerification,
    PathQueryCorpus, SnapshotMember, SourceNode, SourceOccurrence,
};
pub use model::{
    ConfidenceFloor, Declaration, PathFamily, PathFamilyDeclarations, PathPolicy, PathQueryModules,
    PolicyDisposition, ScalarType,
};
pub use request::PathQueryRequest;
pub use wire::{
    Address, Coverage, Direction, EvidenceKind, EvidencePremises, GapCode, JoinedEvidence,
    Occurrence, PathGap, PathHop, PathIdentity, PathQueryError, PathQueryErrorCode,
    PathQueryReport, PathWitness, PolicyIdentity, Producer, ProducerKey, QueryLimits, QueryMember,
    ReportStatus, Truncation, UtcTime,
};
