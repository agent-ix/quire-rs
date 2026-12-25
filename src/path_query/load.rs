use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde_json::{Map, Value};

use super::index::{
    OccurrenceLocation, OccurrenceTarget, OccurrenceValidity, OccurrenceVerification,
    PathQueryCorpus, SnapshotMember, SourceNode, SourceOccurrence,
};
use super::model::{Declaration, PathFamily, PathQueryModules};
use super::wire::{
    normalize_repo, Address, Coverage, Occurrence, PathQueryError, ProducerKey, UtcTime,
};
use crate::corpus::declared_tables::relative_path;
use crate::corpus::resolve::extract_target_id;
use crate::corpus::unread::{lost_records, unread_in, unread_input};
use crate::corpus::walk::LoadedDocument;
use crate::corpus::Spec;
use crate::diagnostic::Diagnostic;
use crate::registry::Registry;
use crate::semantic::relations::{extract_path_rows, located_relationships, RowDisposition};

impl PathQueryCorpus {
    /// Index located declarations and recorded resolution from a loaded corpus and registry.
    /// Each loaded member needs its actual snapshot identity. Any additional supplied member
    /// must be unavailable. Paths supplied to the corpus must be repository-relative, or
    /// loaded by a walk rooted at the repository.
    /// Readable authored producer claims retain declared confidence on this route.
    #[implements("FR-103-AC-1", "FR-103-AC-4", "FR-103-AC-9")]
    pub fn from_spec(
        spec: &Spec,
        registry: &Registry,
        snapshots: &[SnapshotMember],
    ) -> Result<Self, PathQueryError> {
        Self::from_spec_with_verifications(spec, registry, snapshots, &BTreeMap::new())
    }

    /// Index a resolved corpus with qualifications from a trusted source adapter.
    /// Each entry supplies the producer key for the exact declaration location,
    /// including its authoring repository revision and family. The adapter establishes
    /// the producer's qualification before calling this function. An authored key,
    /// when present, must agree with that qualification.
    #[implements("FR-103-AC-6", "FR-103-AC-9")]
    pub fn from_spec_with_verifications(
        spec: &Spec,
        registry: &Registry,
        snapshots: &[SnapshotMember],
        qualifications: &BTreeMap<Occurrence, ProducerKey>,
    ) -> Result<Self, PathQueryError> {
        let mut by_repo = BTreeMap::new();
        for mut snapshot in snapshots.iter().cloned() {
            snapshot.repo = normalize_repo(&snapshot.repo)
                .ok_or_else(|| PathQueryError::invalid("/members"))?;
            if snapshot.revision.is_empty()
                || by_repo.insert(snapshot.repo.clone(), snapshot).is_some()
            {
                return Err(PathQueryError::invalid("/members"));
            }
        }
        let modules = PathQueryModules::from_registry(registry);
        let mut loader = OccurrenceLoader::new(spec, registry, &modules, qualifications);
        for member in 0..spec.member_count() {
            let repo = spec
                .member_identity(member)
                .and_then(normalize_repo)
                .ok_or_else(|| PathQueryError::invalid("/members"))?;
            let mut snapshot = by_repo
                .remove(&repo)
                .ok_or_else(|| PathQueryError::invalid("/members"))?;
            if snapshot.coverage == Coverage::Unavailable {
                return Err(PathQueryError::invalid("/members"));
            }
            loader.load_member(member, &mut snapshot);
            loader.members.push(snapshot);
        }
        if by_repo
            .values()
            .any(|snapshot| snapshot.coverage != Coverage::Unavailable)
        {
            return Err(PathQueryError::invalid("/members"));
        }
        loader.members.extend(by_repo.into_values());
        let mut corpus =
            Self::from_occurrences(loader.members, loader.nodes, loader.occurrences, &modules);
        corpus.unread = loader.unread;
        Ok(corpus)
    }
}

type FamilyList<'a> = BTreeMap<&'a str, Vec<(&'a str, &'a PathFamily)>>;

struct OccurrenceLoader<'a> {
    spec: &'a Spec,
    registry: &'a Registry,
    qualifications: &'a BTreeMap<Occurrence, ProducerKey>,
    frontmatter: FamilyList<'a>,
    rows: FamilyList<'a>,
    members: Vec<SnapshotMember>,
    /// The paths that each member's load could not read, or not whole.
    unread: BTreeMap<String, BTreeSet<String>>,
    nodes: Vec<SourceNode>,
    occurrences: Vec<SourceOccurrence>,
}

impl<'a> OccurrenceLoader<'a> {
    fn new(
        spec: &'a Spec,
        registry: &'a Registry,
        modules: &'a PathQueryModules,
        qualifications: &'a BTreeMap<Occurrence, ProducerKey>,
    ) -> Self {
        let mut frontmatter = FamilyList::new();
        let mut rows = FamilyList::new();
        for (name, family) in &modules.families {
            for declaration in &family.declarations {
                let index = match declaration {
                    Declaration::Frontmatter => &mut frontmatter,
                    Declaration::RelationshipRow => &mut rows,
                };
                index.entry(&family.verb).or_default().push((name, family));
            }
        }
        Self {
            spec,
            registry,
            qualifications,
            frontmatter,
            rows,
            members: Vec::new(),
            unread: BTreeMap::new(),
            nodes: Vec::new(),
            occurrences: Vec::new(),
        }
    }

    fn load_member(&mut self, member: usize, snapshot: &mut SnapshotMember) {
        let view = self.spec.member_view(member);
        let walked = view.documents().iter().find_map(|document| {
            let relative = document.provenance_path();
            let depth = relative.components().count();
            (relative != document.path)
                .then(|| document.path.ancestors().nth(depth))
                .flatten()
        });
        let (root, prefix) = match walked {
            Some(walked) => (walked, from_repository(walked)),
            // A relative entry is the path as a snapshot gave it.
            None => {
                let root = view
                    .load_diagnostics()
                    .iter()
                    .find_map(|diagnostic| match diagnostic {
                        Diagnostic::DocumentWithoutFrontmatter { path, .. } => Some(path.as_path()),
                        other => unread_input(other).map(|entry| entry.path),
                    })
                    .filter(|path| path.is_absolute())
                    .and_then(|path| repository_root(path.parent()?));
                (root.unwrap_or(Path::new("")), PathBuf::new())
            }
        };
        let mut unread: BTreeSet<String> = unread_in(&view, Some(self.registry), root, &prefix)
            .into_iter()
            .map(|unread| unread.path)
            .collect();
        unread.extend(lost_records(&view, self.registry, root, &prefix, walked));
        let written = |path: &str| relative_path(Path::new(""), &prefix.join(path));
        let mut contexts = BTreeMap::new();
        let bundle = (!self.rows.is_empty())
            .then(|| crate::corpus::validate::semantic_index_of(&view, self.registry));
        for document in view.documents() {
            let Some(frontmatter) = document.frontmatter() else {
                continue;
            };
            let Some(source) = Address::new(&snapshot.repo, &document.id) else {
                if frontmatter.contains_key("relationships") {
                    unread.insert(written(&provenance_path(document)));
                }
                continue;
            };
            let mut partial = false;
            let kind = frontmatter
                .get("object")
                .or_else(|| frontmatter.get("type"))
                .and_then(Value::as_str);
            self.nodes.push(SourceNode {
                address: source.clone(),
                node_type: kind.map(str::to_owned),
                fields: frontmatter
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            });
            let path = provenance_path(document);
            // A declaration can be under a key whose value was not kept.
            partial |= !document.repeated_keys().is_empty();
            let loaded = SourceDocument {
                spec: self.spec,
                qualifications: self.qualifications,
                snapshot,
                member,
                source: &source,
                path: &path,
                frontmatter,
                raw: document.raw(),
            };
            if !self.frontmatter.is_empty() {
                partial |= loaded.frontmatter_occurrences(&self.frontmatter, &mut self.occurrences);
            }
            if let (Some(bundle), Some(kind)) = (&bundle, kind) {
                let context = contexts.entry(kind).or_insert_with(|| {
                    let arch = self.registry.archetype(kind)?;
                    let module = self.registry.semantic_module(&arch.module)?;
                    let context = crate::validate_document::semantic_context(
                        self.registry,
                        arch,
                        module,
                        Some(&snapshot.repo),
                        Some(bundle),
                    )
                    .0;
                    located_relationships(&context).then_some(context)
                });
                if let Some(context) = context {
                    partial |= loaded.row_occurrences(
                        document.raw_body(),
                        context,
                        &self.rows,
                        &mut self.occurrences,
                    );
                }
            }
            if partial {
                unread.insert(written(&path));
            }
        }
        if unread.is_empty() {
            return;
        }
        if snapshot.coverage == Coverage::Complete {
            snapshot.coverage = Coverage::Partial;
        }
        self.unread.insert(snapshot.repo.clone(), unread);
    }
}

/// The nearest directory at or above `directory` that holds `.git`.
#[implements("FR-103-AC-11")]
fn repository_root(directory: &Path) -> Option<&Path> {
    directory
        .ancestors()
        .find(|directory| directory.join(".git").symlink_metadata().is_ok())
}

/// Where the walk root `walked` stands below its repository root, empty where no
/// `.git` is at or above it: what the model's `exclude` globs and the paths of a
/// report are written from.
#[implements("FR-103-AC-11")]
fn from_repository(walked: &Path) -> PathBuf {
    // `ancestors` of a relative path ends at the working directory, and it does
    // not resolve `..`.
    let as_given = walked.is_absolute() && !walked.components().any(|c| c == Component::ParentDir);
    let resolved = (!as_given).then(|| walked.canonicalize().ok()).flatten();
    let walked = resolved.as_deref().unwrap_or(walked);
    repository_root(walked)
        .and_then(|root| walked.strip_prefix(root).ok())
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

struct SourceDocument<'a> {
    spec: &'a Spec,
    qualifications: &'a BTreeMap<Occurrence, ProducerKey>,
    snapshot: &'a SnapshotMember,
    member: usize,
    source: &'a Address,
    path: &'a str,
    frontmatter: &'a Map<String, Value>,
    raw: &'a str,
}

fn provenance_path(document: &LoadedDocument) -> String {
    document
        .provenance_path()
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .map_or_else(String::new, |parts| parts.join("/"))
}

impl SourceDocument<'_> {
    fn frontmatter_occurrences(
        &self,
        families: &FamilyList<'_>,
        output: &mut Vec<SourceOccurrence>,
    ) -> bool {
        let Some(value) = self.frontmatter.get("relationships") else {
            return false;
        };
        let Some(entries) = value.as_array() else {
            return true;
        };
        let spans =
            super::yaml::relationship_spans(self.raw).filter(|spans| spans.len() == entries.len());
        let mut partial = false;
        for (ordinal, entry) in entries.iter().enumerate() {
            let verb = entry.as_object().and_then(|entry| match entry.get("type") {
                None => Some("references"),
                Some(value) => value.as_str().filter(|text| !text.is_empty()),
            });
            let Some(verb) = verb else {
                partial = true;
                continue;
            };
            let Some(matching) = families.get(verb) else {
                continue;
            };
            let target = crate::concept::relationship(entry).map(|(target, _)| target);
            let disposition = self.disposition(
                target,
                target.map(extract_target_id),
                if target.is_some() {
                    RowDisposition::Admitted
                } else {
                    RowDisposition::Invalid
                },
            );
            let span = spans.as_ref().and_then(|spans| spans.get(ordinal)).copied();
            let metadata_key = format!("frontmatter:{ordinal}");
            for (name, family) in matching {
                output.push(self.occurrence(name, family, span, &disposition, &metadata_key));
            }
        }
        partial
    }

    fn row_occurrences(
        &self,
        body: &str,
        context: &crate::semantic::SemanticContext,
        families: &FamilyList<'_>,
        output: &mut Vec<SourceOccurrence>,
    ) -> bool {
        let rows = extract_path_rows(self.raw, context, self.frontmatter, body);
        if rows.occurrences.is_empty() {
            return rows.incomplete_occurrences;
        }
        let line_offsets: Vec<_> = std::iter::once(0)
            .chain(self.raw.match_indices('\n').map(|(index, _)| index + 1))
            .collect();
        for row in rows.occurrences {
            let Some(matching) = families.get(row.verb.as_str()) else {
                continue;
            };
            let reference = (!row.target.is_empty()).then_some(row.target.as_str());
            let id = reference.map(|reference| {
                crate::ix_ref::IxRef::parse(reference).map_or(reference, |parsed| parsed.path())
            });
            let disposition = self.disposition(reference, id, row.disposition);
            let span = row.span.start_line.checked_sub(1).and_then(|index| {
                let start = *line_offsets.get(index)?;
                let end = start.checked_add(row.span.end_column?.checked_sub(1)?)?;
                Some([u64::try_from(start).ok()?, u64::try_from(end).ok()?])
            });
            let metadata_key = format!("row:{}", row.name);
            for (name, family) in matching {
                output.push(self.occurrence(name, family, span, &disposition, &metadata_key));
            }
        }
        rows.incomplete_occurrences
    }

    fn disposition(
        &self,
        reference: Option<&str>,
        id: Option<&str>,
        disposition: RowDisposition,
    ) -> OccurrenceTarget {
        let reached = reference.zip(id).and_then(|(reference, id)| {
            let member = self.spec.reference_member(self.member, reference)?;
            let repo = self.spec.member_identity(member)?;
            let target = self.spec.by_qualified_id(repo, id)?;
            Address::new(repo, &target.id)
        });
        match (disposition, reached, reference) {
            (RowDisposition::Admitted, Some(address), Some(reference)) => {
                OccurrenceTarget::ResolvedAuthored {
                    address,
                    reference: reference.to_owned(),
                }
            }
            (RowDisposition::Dangling | RowDisposition::Admitted, _, reference) => {
                OccurrenceTarget::Dangling(reference.map(str::to_owned))
            }
            (
                RowDisposition::Invalid | RowDisposition::TypeMismatch,
                Some(address),
                Some(reference),
            ) => OccurrenceTarget::Rejected {
                address,
                reference: reference.to_owned(),
                type_mismatch: disposition == RowDisposition::TypeMismatch,
            },
            (RowDisposition::TypeMismatch, _, reference) => {
                OccurrenceTarget::TypeMismatch(reference.map(str::to_owned))
            }
            (RowDisposition::Invalid, _, reference) => {
                OccurrenceTarget::InvalidDeclaration(reference.map(str::to_owned))
            }
        }
    }

    fn occurrence(
        &self,
        name: &str,
        family: &PathFamily,
        span: Option<[u64; 2]>,
        target: &OccurrenceTarget,
        metadata_key: &str,
    ) -> SourceOccurrence {
        let location = OccurrenceLocation {
            repo: self.snapshot.repo.clone(),
            revision: self.snapshot.revision.clone(),
            path: self.path.to_owned(),
            span,
            family: name.to_owned(),
        };
        let qualified = location
            .located()
            .and_then(|key| self.qualifications.get(&key));
        let metadata = Metadata::read(
            family
                .metadata_field
                .as_ref()
                .and_then(|field| self.frontmatter.get(field)),
            metadata_key,
            qualified,
        );
        SourceOccurrence {
            location,
            source: self.source.clone(),
            target: target.clone(),
            fields: metadata.fields,
            validity: metadata.validity,
            verification: metadata.verification,
        }
    }
}

struct Metadata {
    fields: Option<BTreeMap<String, Value>>,
    validity: OccurrenceValidity,
    verification: OccurrenceVerification,
}

impl Metadata {
    fn read(property: Option<&Value>, key: &str, qualified: Option<&ProducerKey>) -> Self {
        let qualified =
            qualified.filter(|key| !key.record_id.is_empty() && !key.record_revision.is_empty());
        let unclaimed = || {
            qualified.cloned().map_or(
                OccurrenceVerification::Declared,
                OccurrenceVerification::Verified,
            )
        };
        let empty = || Self {
            fields: Some(BTreeMap::new()),
            validity: OccurrenceValidity::Interval {
                from: None,
                until: None,
            },
            verification: unclaimed(),
        };
        let unreadable = || Self {
            fields: None,
            validity: OccurrenceValidity::Invalid,
            verification: OccurrenceVerification::Unknown,
        };
        let Some(property) = property else {
            return empty();
        };
        let Some(map) = property.as_object() else {
            return unreadable();
        };
        let Some(metadata) = map.get(key) else {
            return empty();
        };
        let Some(metadata) = metadata.as_object().filter(|entry| {
            entry.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "fields" | "valid_from" | "valid_until" | "verification"
                )
            })
        }) else {
            return unreadable();
        };
        let fields = match metadata.get("fields") {
            None => Some(BTreeMap::new()),
            Some(fields) => fields.as_object().map(|fields| {
                fields
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            }),
        };
        let bound = |key| match metadata.get(key) {
            None => Some(None),
            Some(value) => UtcTime::parse(value.as_str()?).map(Some),
        };
        let validity = match (bound("valid_from"), bound("valid_until")) {
            (Some(from), Some(until))
                if !from
                    .as_ref()
                    .zip(until.as_ref())
                    .is_some_and(|(from, until)| from >= until) =>
            {
                OccurrenceValidity::Interval { from, until }
            }
            _ => OccurrenceValidity::Invalid,
        };
        let verification = match metadata.get("verification") {
            None => unclaimed(),
            Some(value) => match serde_json::from_value::<ProducerKey>(value.clone())
                .ok()
                .filter(|key| !key.record_id.is_empty() && !key.record_revision.is_empty())
            {
                Some(key) if qualified == Some(&key) => OccurrenceVerification::Verified(key),
                Some(_) => OccurrenceVerification::Declared,
                None => OccurrenceVerification::Unknown,
            },
        };
        Self {
            fields,
            validity,
            verification,
        }
    }
}
