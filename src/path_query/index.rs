use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde_json::Value;

use super::model::PathQueryModules;
use super::request::valid_path;
use super::wire::{
    normalize_repo, Address, Direction, Occurrence, ProducerKey, QueryMember, UtcTime,
};

/// The actual immutable snapshot identity and observed coverage provided by the loader.
pub type SnapshotMember = QueryMember;

/// One artifact in the source inventory. Repeated addresses preserve ambiguity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceNode {
    /// Qualified node address.
    pub address: Address,
    /// Object type or artifact type derived from parsed frontmatter.
    pub node_type: Option<String>,
    /// Parsed top-level fields available to reached-node predicates.
    pub fields: BTreeMap<String, Value>,
}

/// Exact occurrence identity as extracted, including unavailable provenance.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OccurrenceLocation {
    /// Authoring member.
    pub repo: String,
    /// Authoring snapshot revision.
    pub revision: String,
    /// Slash-separated repository-relative file path.
    pub path: String,
    /// Half-open byte offsets when the extractor can locate the declaration.
    pub span: Option<[u64; 2]>,
    /// Qualified path family.
    pub family: String,
}

impl OccurrenceLocation {
    pub(super) fn located(&self) -> Option<Occurrence> {
        let [start, end] = self.span?;
        if start >= end || !valid_path(&self.path) {
            return None;
        }
        Some(Occurrence {
            repo: self.repo.clone(),
            revision: self.revision.clone(),
            path: self.path.clone(),
            span: [start, end],
            family: self.family.clone(),
        })
    }
}

/// A loader's disposition of the authored target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OccurrenceTarget {
    /// A resolved target whose canonical address also carries its supplied spelling.
    Resolved(Address),
    /// A resolved target with a separate declaration spelling.
    ResolvedAuthored { address: Address, reference: String },
    /// No target resolved under the authored grammar.
    Dangling(Option<String>),
    /// A target kind rejected by the declaration grammar.
    TypeMismatch(Option<String>),
    /// A malformed declaration whose verb is readable.
    InvalidDeclaration(Option<String>),
    /// A rejected declaration with a known target for scope and type checks.
    Rejected {
        address: Address,
        reference: String,
        type_mismatch: bool,
    },
}

impl OccurrenceTarget {
    pub(super) fn address(&self) -> Option<&Address> {
        match self {
            Self::Resolved(address)
            | Self::ResolvedAuthored { address, .. }
            | Self::Rejected { address, .. } => Some(address),
            Self::Dangling(_) | Self::TypeMismatch(_) | Self::InvalidDeclaration(_) => None,
        }
    }

    pub(super) fn reference(&self) -> Option<&str> {
        match self {
            Self::Resolved(address) => Some(address.as_str()),
            Self::ResolvedAuthored { reference, .. } | Self::Rejected { reference, .. } => {
                Some(reference)
            }
            Self::Dangling(reference)
            | Self::TypeMismatch(reference)
            | Self::InvalidDeclaration(reference) => reference.as_deref(),
        }
    }
}

/// Time facts recorded for an occurrence at index construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OccurrenceValidity {
    /// Half-open interval with optional unbounded endpoints.
    Interval {
        from: Option<UtcTime>,
        until: Option<UtcTime>,
    },
    /// Invalid or unreadable time facts.
    Invalid,
}

/// Evidence establishing the producer confidence of the exact occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OccurrenceVerification {
    /// Authored declaration with no attached verification.
    Declared,
    /// Producer-qualified reference for this exact occurrence and revision.
    Verified(ProducerKey),
    /// Unreadable or invalid verification metadata.
    Unknown,
}

/// A resolved source occurrence before duplicate key and adjacency indexing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOccurrence {
    /// Exact provenance.
    pub location: OccurrenceLocation,
    /// Authored source.
    pub source: Address,
    /// Authored target and resolution disposition.
    pub target: OccurrenceTarget,
    /// Parsed fields, or `None` if the source field object was unreadable.
    pub fields: Option<BTreeMap<String, Value>>,
    /// Time validity or the recorded parse failure.
    pub validity: OccurrenceValidity,
    /// Attached producer verification, if any.
    pub verification: OccurrenceVerification,
}

#[derive(Debug)]
pub(super) enum Node {
    Unique(SourceNode),
    Ambiguous,
}

#[derive(Debug)]
pub(super) struct Candidate {
    pub occurrence: usize,
    pub ambiguous: bool,
    reached: String,
}

type Adjacency = BTreeMap<String, BTreeMap<Address, Vec<Candidate>>>;

/// Loaded snapshot facts and ordered occurrence indexes. Queries do no source I/O or parsing.
#[derive(Debug)]
pub struct PathQueryCorpus {
    pub(super) modules: PathQueryModules,
    pub(super) members: BTreeMap<String, SnapshotMember>,
    /// The paths that a member's load could not read, or not whole, by member.
    pub(super) unread: BTreeMap<String, BTreeSet<String>>,
    pub(super) nodes: BTreeMap<Address, Node>,
    pub(super) ambiguous_nodes: BTreeSet<Address>,
    occurrences: Vec<SourceOccurrence>,
    authored_target_members: Vec<Option<String>>,
    outgoing: Adjacency,
    incoming: Adjacency,
    reverse_gaps: BTreeMap<String, BTreeMap<String, Vec<Candidate>>>,
}

impl PathQueryCorpus {
    /// Index normalized source facts qualified by a source adapter against these modules.
    #[implements("FR-103-AC-1", "FR-103-AC-4", "FR-103-AC-6", "FR-103-AC-8")]
    pub fn from_occurrences(
        members: Vec<SnapshotMember>,
        nodes: Vec<SourceNode>,
        mut occurrences: Vec<SourceOccurrence>,
        modules: &PathQueryModules,
    ) -> Self {
        let members = members
            .into_iter()
            .filter_map(|mut member| {
                member.repo = normalize_repo(&member.repo)?;
                Some((member.repo.clone(), member))
            })
            .collect();
        let mut node_index = BTreeMap::new();
        let mut ambiguous_nodes = BTreeSet::new();
        for node in nodes {
            let address = node.address.clone();
            if node_index
                .insert(address.clone(), Node::Unique(node))
                .is_some()
            {
                node_index.insert(address.clone(), Node::Ambiguous);
                ambiguous_nodes.insert(address);
            }
        }
        for occurrence in &mut occurrences {
            occurrence.location.repo.make_ascii_lowercase();
            if let OccurrenceTarget::ResolvedAuthored { address, reference } = &occurrence.target {
                if address.as_str() == reference {
                    occurrence.target = OccurrenceTarget::Resolved(address.clone());
                }
            }
        }
        occurrences.sort_by(|a, b| a.location.cmp(&b.location));
        let authored_target_members = occurrences
            .iter()
            .map(|occurrence| {
                occurrence
                    .target
                    .address()
                    .map(|address| address.repo().to_owned())
                    .or_else(|| {
                        let OccurrenceTarget::Dangling(Some(reference)) = &occurrence.target else {
                            return None;
                        };
                        crate::corpus::resolve::ix_authority(reference)
                            .and_then(|repo| normalize_repo(&repo))
                    })
            })
            .collect();
        let mut corpus = Self {
            modules: modules.clone(),
            members,
            unread: BTreeMap::new(),
            nodes: node_index,
            ambiguous_nodes,
            occurrences,
            authored_target_members,
            outgoing: BTreeMap::new(),
            incoming: BTreeMap::new(),
            reverse_gaps: BTreeMap::new(),
        };
        corpus.index_occurrences();
        corpus
    }

    pub(super) fn node(&self, address: &Address) -> Option<&SourceNode> {
        match self.nodes.get(address)? {
            Node::Unique(node) => Some(node),
            Node::Ambiguous => None,
        }
    }

    fn index_occurrences(&mut self) {
        let mut start = 0;
        while let Some(first) = self.occurrences.get(start) {
            let end = if first.location.located().is_some() {
                start
                    + self.occurrences[start..]
                        .partition_point(|edge| edge.location == first.location)
            } else {
                start + 1
            };
            let copies = &self.occurrences[start..end];
            let conflicting = copies.iter().any(|copy| copy != first);
            let mut outgoing = BTreeMap::new();
            let mut incoming = BTreeMap::new();
            let mut reverse_gap = None;
            for (offset, copy) in copies.iter().enumerate() {
                let position = start + offset;
                let reached = copy
                    .target
                    .address()
                    .map(Address::as_str)
                    .or_else(|| copy.target.reference())
                    .unwrap_or_default();
                keep_smallest(&mut outgoing, &copy.source, position, reached);
                if let Some(target) = copy.target.address() {
                    keep_smallest(&mut incoming, target, position, copy.source.as_str());
                } else {
                    reverse_gap = Some(reverse_gap.map_or(position, |prior: usize| {
                        let prior_copy = &self.occurrences[prior];
                        if copy.source < prior_copy.source {
                            position
                        } else {
                            prior
                        }
                    }));
                }
            }
            let family = &first.location.family;
            append_candidates(&mut self.outgoing, family, outgoing, conflicting);
            append_candidates(&mut self.incoming, family, incoming, conflicting);
            if let Some(occurrence) = reverse_gap {
                self.reverse_gaps
                    .entry(family.clone())
                    .or_default()
                    .entry(first.location.repo.clone())
                    .or_default()
                    .push(Candidate {
                        occurrence,
                        ambiguous: conflicting,
                        reached: String::new(),
                    });
            }
            start = end;
        }
        for candidates in self
            .outgoing
            .values_mut()
            .chain(self.incoming.values_mut())
            .flat_map(BTreeMap::values_mut)
        {
            candidates.sort_by(|a, b| {
                a.reached
                    .cmp(&b.reached)
                    .then(a.occurrence.cmp(&b.occurrence))
            });
        }
    }

    pub(super) fn adjacent(
        &self,
        family: &str,
        direction: Direction,
        address: &Address,
    ) -> &[Candidate] {
        let index = match direction {
            Direction::Forward => &self.outgoing,
            Direction::Reverse => &self.incoming,
        };
        index
            .get(family)
            .and_then(|adjacency| adjacency.get(address))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn reverse_gaps(&self, family: &str, repo: &str) -> &[Candidate] {
        self.reverse_gaps
            .get(family)
            .and_then(|members| members.get(repo))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn occurrence(&self, candidate: &Candidate) -> &SourceOccurrence {
        &self.occurrences[candidate.occurrence]
    }

    pub(super) fn authored_target_member(&self, candidate: &Candidate) -> Option<&str> {
        self.authored_target_members[candidate.occurrence].as_deref()
    }
}

fn keep_smallest<'a>(
    endpoints: &mut BTreeMap<&'a Address, (usize, &'a str)>,
    endpoint: &'a Address,
    position: usize,
    reached: &'a str,
) {
    let candidate = endpoints.entry(endpoint).or_insert((position, reached));
    if reached < candidate.1 {
        *candidate = (position, reached);
    }
}

fn append_candidates(
    index: &mut Adjacency,
    family: &str,
    endpoints: BTreeMap<&Address, (usize, &str)>,
    ambiguous: bool,
) {
    if endpoints.is_empty() {
        return;
    }
    let adjacency = index.entry(family.to_owned()).or_default();
    for (address, (occurrence, reached)) in endpoints {
        adjacency
            .entry(address.clone())
            .or_default()
            .push(Candidate {
                occurrence,
                ambiguous,
                reached: reached.to_owned(),
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[test]
    #[trace("FR-103-AC-4", "FR-103-AC-5")]
    fn reverse_gap_ranges_select_one_author_and_keep_occurrence_order() {
        let modules = PathQueryModules::new(Vec::new(), Vec::new(), BTreeMap::new(), None);
        let missing = |repo: &str, path: &str, ordinal: u64| SourceOccurrence {
            location: OccurrenceLocation {
                repo: repo.to_owned(),
                revision: "rev1".to_owned(),
                path: path.to_owned(),
                span: Some([ordinal, ordinal + 1]),
                family: "acme/model:route".to_owned(),
            },
            source: Address::new(repo, "SOURCE").unwrap(),
            target: OccurrenceTarget::Dangling(Some("MISSING".to_owned())),
            fields: Some(BTreeMap::new()),
            validity: OccurrenceValidity::Interval {
                from: None,
                until: None,
            },
            verification: OccurrenceVerification::Declared,
        };
        let corpus = PathQueryCorpus::from_occurrences(
            Vec::new(),
            Vec::new(),
            vec![
                missing("acme/unrelated", "spec/a.md", 1),
                missing("acme/scope", "spec/z.md", 3),
                missing("acme/scope", "spec/a.md", 8),
                missing("acme/scope", "spec/a.md", 1),
            ],
            &modules,
        );
        let candidates = corpus.reverse_gaps("acme/model:route", "acme/scope");
        let locations = candidates
            .iter()
            .map(|candidate| {
                let location = &corpus.occurrence(candidate).location;
                (
                    location.repo.as_str(),
                    location.path.as_str(),
                    location.span.unwrap()[0],
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            locations,
            [
                ("acme/scope", "spec/a.md", 1),
                ("acme/scope", "spec/a.md", 8),
                ("acme/scope", "spec/z.md", 3)
            ]
        );
        assert!(corpus
            .reverse_gaps("acme/model:route", "acme/absent")
            .is_empty());
    }
}
