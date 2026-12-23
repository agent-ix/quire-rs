use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;

use ix_trace_rs::implements;
use serde_json::Value;

use super::index::{
    Candidate, Node, OccurrenceTarget, OccurrenceValidity, OccurrenceVerification, PathQueryCorpus,
    SourceOccurrence,
};
use super::model::{ConfidenceFloor, PathQueryModules, PreparedStep, ScalarType};
use super::request::{
    BindingMember, EvidenceRecord, EvidenceState, FilterOn, PathQueryRequest, Predicate, Scalar,
};
use super::wire::{
    Address, Coverage, Direction, EvidenceKind, EvidencePremises, GapCode, JoinedEvidence,
    Occurrence, PathGap, PathHop, PathIdentity, PathQueryError, PathQueryErrorCode,
    PathQueryReport, PathWitness, Producer, ProducerKey, QueryMember, ReportStatus, Truncation,
};

/// Search a loaded occurrence index or report the missing scoped snapshots.
/// The request and policy are validated before performing search work.
/// The supplied modules must match the model used to index the corpus.
#[implements("FR-103-AC-1", "FR-103-AC-4", "FR-103-AC-5", "FR-103-AC-6")]
pub fn query_paths(
    corpus: Option<&PathQueryCorpus>,
    modules: &PathQueryModules,
    request: &PathQueryRequest,
) -> Result<PathQueryReport, PathQueryError> {
    if corpus.is_some_and(|corpus| &corpus.modules != modules) {
        return Err(PathQueryError::new(
            PathQueryErrorCode::InvalidPolicy,
            request.policy.to_string(),
        ));
    }
    let steps = modules.prepare(request)?;
    let mut gaps = BTreeSet::new();
    let members = effective_members(corpus, request, &mut gaps)?;
    let scope = members
        .iter()
        .map(|member| (member.repo.as_str(), member.coverage))
        .collect();
    let seeds = seeds(corpus, request, &scope)?;
    let mut paths = Vec::new();
    let mut truncation = BTreeSet::new();
    let index = EvidenceIndex::new(request, &members, &mut gaps);
    if let Some(corpus) = corpus {
        for address in &corpus.ambiguous_nodes {
            if available(&scope, address.repo()) {
                gaps.insert(node_gap(GapCode::AmbiguousNode, address));
            }
        }
        let mut search = Search {
            corpus,
            modules,
            request,
            steps,
            scope: &scope,
            gaps: &mut gaps,
            paths: &mut paths,
            seen: BTreeSet::new(),
            truncation: &mut truncation,
            work: 0,
            evidence: index,
        };
        let _ = search.run(seeds);
    }
    let status = if gaps.is_empty() && truncation.is_empty() {
        ReportStatus::Complete
    } else {
        ReportStatus::Partial
    };
    Ok(PathQueryReport {
        schema: "quire.path-report/v1",
        policy: request.policy.clone(),
        scope: request.scope.clone(),
        as_of: request.as_of.clone(),
        members,
        limits: request.limits,
        paths,
        gaps: gaps.into_iter().collect(),
        truncation: truncation.into_iter().collect(),
        status,
    })
}

#[implements("FR-103-AC-4", "FR-103-AC-6", "FR-103-AC-11")]
fn effective_members(
    corpus: Option<&PathQueryCorpus>,
    request: &PathQueryRequest,
    gaps: &mut BTreeSet<PathGap>,
) -> Result<Vec<QueryMember>, PathQueryError> {
    let mut members = request.members.clone();
    members.sort_by(|a, b| a.repo.cmp(&b.repo));
    for member in &mut members {
        let actual = corpus.and_then(|corpus| corpus.members.get(&member.repo));
        if actual.is_some_and(|actual| actual.revision != member.revision) {
            return Err(PathQueryError::new(
                PathQueryErrorCode::RevisionMismatch,
                &member.repo,
            ));
        }
        member.coverage = actual.map_or(Coverage::Unavailable, |actual| {
            actual.coverage.max(member.coverage)
        });
        let code = match member.coverage {
            Coverage::Complete => continue,
            Coverage::Partial => GapCode::PartialSource,
            Coverage::Stale => GapCode::StaleSource,
            Coverage::Unavailable => GapCode::MissingMember,
        };
        let unread = corpus.and_then(|corpus| corpus.unread.get(&member.repo));
        for path in unread.into_iter().flatten() {
            gaps.insert(PathGap {
                repo: Some(member.repo.clone()),
                reference: Some(path.clone()),
                ..PathGap::new(GapCode::PartialSource)
            });
        }
        // The named paths say why the member is partial.
        if unread.is_none() || code != GapCode::PartialSource {
            gaps.insert(PathGap {
                repo: Some(member.repo.clone()),
                ..PathGap::new(code)
            });
        }
    }
    Ok(members)
}

type Scope<'a> = BTreeMap<&'a str, Coverage>;

fn available(scope: &Scope<'_>, repo: &str) -> bool {
    scope
        .get(repo)
        .is_some_and(|coverage| *coverage != Coverage::Unavailable)
}

#[implements("FR-103-AC-4")]
fn seeds(
    corpus: Option<&PathQueryCorpus>,
    request: &PathQueryRequest,
    scope: &Scope<'_>,
) -> Result<BTreeSet<Address>, PathQueryError> {
    let mut seeds = BTreeSet::new();
    for raw in &request.seeds {
        if let Some(address) = Address::parse(raw) {
            if !scope.contains_key(address.repo()) {
                return Err(PathQueryError::new(PathQueryErrorCode::InvalidSeed, raw));
            }
            seeds.insert(address);
            continue;
        }
        if !raw.starts_with("ix://") {
            if let Some(corpus) = corpus {
                let candidates: Vec<String> = scope
                    .keys()
                    .filter(|repo| available(scope, repo))
                    .filter_map(|repo| Address::new(repo, raw))
                    .filter(|address| corpus.nodes.contains_key(address))
                    .map(|address| address.to_string())
                    .collect();
                if candidates.len() > 1 {
                    let mut error = PathQueryError::new(PathQueryErrorCode::AmbiguousSeed, raw);
                    error.candidates = candidates;
                    error.candidates.sort();
                    return Err(error);
                }
            }
        }
        return Err(PathQueryError::new(PathQueryErrorCode::InvalidSeed, raw));
    }
    Ok(seeds)
}

fn node_gap(code: GapCode, address: &Address) -> PathGap {
    PathGap {
        repo: Some(address.repo().to_owned()),
        reference: Some(address.to_string()),
        ..PathGap::new(code)
    }
}

struct Search<'a, 'out> {
    corpus: &'a PathQueryCorpus,
    modules: &'a PathQueryModules,
    request: &'a PathQueryRequest,
    steps: Vec<PreparedStep<'a>>,
    scope: &'a Scope<'a>,
    evidence: EvidenceIndex<'a>,
    gaps: &'out mut BTreeSet<PathGap>,
    paths: &'out mut Vec<PathWitness>,
    seen: BTreeSet<PathIdentity>,
    truncation: &'out mut BTreeSet<Truncation>,
    work: usize,
}

type SearchControl = ControlFlow<()>;

struct Branch<'a> {
    root: &'a Address,
    hops: Vec<PathHop>,
}

impl Search<'_, '_> {
    fn charge(&mut self) -> SearchControl {
        if self.work == self.request.limits.max_work {
            self.truncation.insert(Truncation::MaxWork);
            return ControlFlow::Break(());
        }
        self.work += 1;
        ControlFlow::Continue(())
    }

    #[implements("FR-103-AC-4", "FR-103-AC-5")]
    fn run(&mut self, seeds: BTreeSet<Address>) -> SearchControl {
        for (position, step) in self.request.steps.iter().enumerate() {
            if step.direction == Direction::Reverse && step.max > 0 {
                // The occurrence tuple begins with authoring repo, so the
                // scoped ranges concatenate in the required tuple order.
                for (&repo, &coverage) in self.scope {
                    if coverage == Coverage::Unavailable {
                        continue;
                    }
                    for candidate in self.corpus.reverse_gaps(&step.family, repo) {
                        self.charge()?;
                        let _ = self.evaluate(position, candidate);
                    }
                }
            }
        }
        for seed in seeds {
            if !available(self.scope, seed.repo()) {
                continue;
            }
            self.charge()?;
            match self.corpus.nodes.get(&seed) {
                None => {
                    self.gaps.insert(node_gap(GapCode::MissingSeed, &seed));
                }
                Some(Node::Ambiguous) => {}
                Some(Node::Unique(_)) => {
                    let mut branch = Branch {
                        root: &seed,
                        hops: Vec::new(),
                    };
                    self.visit(&seed, 0, 0, &mut BTreeSet::from([&seed]), &mut branch)?;
                }
            }
        }
        ControlFlow::Continue(())
    }

    // Every recursion either changes named steps or consumes one depth-bounded hop.
    #[implements("FR-103-AC-1", "FR-103-AC-5")]
    fn visit<'a>(
        &mut self,
        address: &'a Address,
        position: usize,
        repeats: usize,
        visited: &mut BTreeSet<&'a Address>,
        branch: &mut Branch<'_>,
    ) -> SearchControl
    where
        Self: 'a,
    {
        self.charge()?;
        let Some(step) = self.request.steps.get(position) else {
            return self.complete(branch);
        };
        if repeats >= step.min {
            self.visit(
                address,
                position + 1,
                0,
                &mut BTreeSet::from([address]),
                branch,
            )?;
        }
        if repeats == step.max {
            return ControlFlow::Continue(());
        }
        for candidate in self.corpus.adjacent(&step.family, step.direction, address) {
            self.charge()?;
            let edge = self.corpus.occurrence(candidate);
            let Some(occurrence) = self.evaluate(position, candidate) else {
                continue;
            };
            let Some(reached) = reached(edge, step.direction) else {
                continue;
            };
            if visited.contains(reached) {
                continue;
            }
            if branch.hops.len() == self.request.limits.max_depth {
                self.truncation.insert(Truncation::MaxDepth);
                continue;
            }
            visited.insert(reached);
            branch.hops.push(PathHop {
                step: step.name.clone(),
                direction: step.direction,
                occurrence,
                reached: reached.clone(),
            });
            self.visit(reached, position, repeats + 1, visited, branch)?;
            branch.hops.pop();
            visited.remove(reached);
        }
        ControlFlow::Continue(())
    }

    fn complete(&mut self, branch: &Branch<'_>) -> SearchControl {
        let path = PathIdentity {
            root: branch.root.clone(),
            hops: branch.hops.clone(),
        };
        if !self.seen.insert(path.clone()) {
            return ControlFlow::Continue(());
        }
        if self.paths.len() == self.request.limits.max_paths {
            self.truncation.insert(Truncation::MaxPaths);
            return ControlFlow::Break(());
        }
        let evidence = self
            .evidence
            .join(&path, self.modules.premises.as_ref(), self.gaps);
        self.paths.push(PathWitness {
            root: path.root,
            hops: path.hops,
            evidence,
        });
        ControlFlow::Continue(())
    }

    #[implements("FR-103-AC-4", "FR-103-AC-6", "FR-103-AC-9")]
    fn evaluate(&mut self, position: usize, candidate: &Candidate) -> Option<Occurrence> {
        let edge = self.corpus.occurrence(candidate);
        let step = &self.request.steps[position];
        let prepared = &self.steps[position];
        let location = edge.location.located();
        let mut gap = |code, reference: Option<&str>| {
            self.gaps.insert(PathGap {
                repo: Some(edge.location.repo.clone()),
                step: Some(step.name.clone()),
                occurrence: location.clone(),
                reference: reference.map(str::to_owned),
                ..PathGap::new(code)
            });
            None
        };
        if candidate.ambiguous {
            return gap(GapCode::AmbiguousEdge, None);
        }
        if !available(self.scope, edge.source.repo())
            || self
                .corpus
                .authored_target_member(candidate)
                .is_some_and(|repo| !self.scope.contains_key(repo))
            || edge
                .target
                .address()
                .is_some_and(|address| !available(self.scope, address.repo()))
        {
            return None;
        }
        if self.corpus.ambiguous_nodes.contains(&edge.source)
            || edge
                .target
                .address()
                .is_some_and(|target| self.corpus.ambiguous_nodes.contains(target))
        {
            return None;
        }
        let OccurrenceValidity::Interval { from, until } = &edge.validity else {
            return gap(GapCode::InvalidValidity, None);
        };
        if from
            .as_ref()
            .zip(until.as_ref())
            .is_some_and(|(from, until)| from >= until)
        {
            return gap(GapCode::InvalidValidity, None);
        }
        if from.as_ref().is_some_and(|from| &self.request.as_of < from)
            || until
                .as_ref()
                .is_some_and(|until| &self.request.as_of >= until)
        {
            return None;
        }

        let source_type = self
            .corpus
            .node(&edge.source)
            .and_then(|node| node.node_type.as_ref());
        let target_type = edge
            .target
            .address()
            .and_then(|target| self.corpus.node(target))
            .and_then(|node| node.node_type.as_ref());
        let family = prepared.family;
        if source_type.is_none_or(|kind| !family.from_types.contains(kind))
            || (edge.target.address().is_some()
                && target_type.is_none_or(|kind| !family.to_types.contains(kind)))
            || matches!(
                edge.target,
                OccurrenceTarget::TypeMismatch(_)
                    | OccurrenceTarget::Rejected {
                        type_mismatch: true,
                        ..
                    }
            )
        {
            return gap(GapCode::TypeMismatch, edge.target.reference());
        }
        let (current_type, reached_type) = match step.direction {
            Direction::Forward => (source_type, target_type),
            Direction::Reverse => (target_type, source_type),
        };
        if current_type.is_some_and(|kind| !step.from_types.contains(kind))
            || reached_type.is_some_and(|kind| !step.to_types.contains(kind))
        {
            return None;
        }
        if matches!(
            edge.target,
            OccurrenceTarget::InvalidDeclaration(_) | OccurrenceTarget::Rejected { .. }
        ) {
            return gap(GapCode::InvalidDeclaration, None);
        }
        let confidence_ok = match &edge.verification {
            OccurrenceVerification::Unknown => false,
            OccurrenceVerification::Declared => prepared.confidence == ConfidenceFloor::Declared,
            OccurrenceVerification::Verified(_) => true,
        };
        if !confidence_ok {
            return gap(GapCode::InsufficientConfidence, None);
        }
        let reached_node =
            reached(edge, step.direction).and_then(|address| self.corpus.node(address));
        for filter in &step.filters {
            let (kind, record) = match filter.on {
                FilterOn::Edge => (family.edge_fields.get(&filter.field), edge.fields.as_ref()),
                FilterOn::Target => (
                    reached_type
                        .and_then(|kind| self.modules.target_fields.get(kind))
                        .and_then(|fields| fields.get(&filter.field)),
                    reached_node.map(|node| &node.fields),
                ),
            };
            match predicate(&filter.predicate, kind.copied(), record, &filter.field) {
                Some(true) => {}
                Some(false) => return None,
                None => return gap(GapCode::MissingField, Some(&filter.field)),
            }
        }
        if location.is_none() {
            return gap(GapCode::MissingSpan, None);
        }
        if edge.target.address().is_none() {
            return gap(GapCode::DanglingTarget, edge.target.reference());
        }
        location
    }
}

fn reached(edge: &SourceOccurrence, direction: Direction) -> Option<&Address> {
    match direction {
        Direction::Forward => edge.target.address(),
        Direction::Reverse => Some(&edge.source),
    }
}

fn predicate(
    predicate: &Predicate,
    kind: Option<ScalarType>,
    record: Option<&BTreeMap<String, Value>>,
    field: &str,
) -> Option<bool> {
    let kind = kind?;
    let value = match record?.get(field) {
        None | Some(Value::Null) => None,
        Some(value) => {
            let value = Scalar::from_value(value)?;
            if value.kind() != kind {
                return None;
            }
            Some(value)
        }
    };
    Some(match predicate {
        Predicate::Present => value.is_some(),
        Predicate::Absent => value.is_none(),
        Predicate::Eq(expected) => value.as_ref() == Some(expected),
    })
}

struct EvidenceIndex<'a> {
    required: &'a BTreeSet<EvidenceKind>,
    paths: BTreeMap<&'a PathIdentity, Vec<&'a EvidenceRecord>>,
}

impl<'a> EvidenceIndex<'a> {
    #[implements("FR-103-AC-7")]
    fn new(
        request: &'a PathQueryRequest,
        members: &[QueryMember],
        gaps: &mut BTreeSet<PathGap>,
    ) -> Self {
        let mut native: BTreeMap<&ProducerKey, Option<&EvidenceRecord>> = BTreeMap::new();
        for record in &request.evidence.records {
            native
                .entry(&record.key)
                .and_modify(|prior| {
                    if prior.is_some_and(|prior| prior != record) {
                        *prior = None;
                    }
                })
                .or_insert(Some(record));
        }
        let members: Vec<_> = members
            .iter()
            .map(|member| BindingMember {
                repo: member.repo.clone(),
                revision: member.revision.clone(),
            })
            .collect();
        let mut paths = BTreeMap::<_, Vec<_>>::new();
        for (key, record) in native {
            let Some(record) = record else {
                gaps.insert(PathGap {
                    evidence_ref: Some(key.clone()),
                    ..PathGap::new(GapCode::AmbiguousEvidence)
                });
                continue;
            };
            let bound = &record.binding;
            if bound.scope == request.scope
                && bound.as_of == request.as_of
                && bound.members == members
                && bound.policy == request.policy
            {
                paths.entry(&bound.path).or_default().push(record);
            }
        }
        Self {
            required: &request.evidence.required,
            paths,
        }
    }

    #[implements("FR-103-AC-2", "FR-103-AC-3", "FR-103-AC-7")]
    fn join(
        &self,
        path: &PathIdentity,
        premises: Option<&EvidencePremises>,
        gaps: &mut BTreeSet<PathGap>,
    ) -> Vec<JoinedEvidence> {
        let mut joined = Vec::new();
        let mut present = BTreeSet::new();
        for record in self.paths.get(path).into_iter().flatten() {
            let failure = match record.state {
                EvidenceState::Stale => Some(GapCode::StaleEvidence),
                EvidenceState::Unavailable => Some(GapCode::UnavailableEvidence),
                EvidenceState::Current
                    if record.key.producer == Producer::Quoin
                        && (premises.is_none_or(|premises| {
                            premises.format != "quire-assurance" || premises.format_version != 1
                        }) || premises != record.premises.as_ref()) =>
                {
                    Some(GapCode::EvidencePremiseMismatch)
                }
                EvidenceState::Current => None,
            };
            if let Some(code) = failure {
                gaps.insert(PathGap {
                    path: Some(path.clone()),
                    evidence_ref: Some(record.key.clone()),
                    ..PathGap::new(code)
                });
                continue;
            }
            let Some(outcome) = &record.outcome else {
                continue;
            };
            present.insert(record.kind);
            joined.push(JoinedEvidence {
                kind: record.kind,
                key: record.key.clone(),
                outcome: outcome.clone(),
                premises: record.premises.clone(),
            });
        }
        for kind in self.required.difference(&present) {
            gaps.insert(PathGap {
                path: Some(path.clone()),
                reference: Some(kind.to_string()),
                ..PathGap::new(GapCode::MissingEvidence)
            });
        }
        joined.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.key.cmp(&b.key)));
        joined
    }
}
