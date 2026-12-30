//! Bundle validation with two postures (OKF).
//!
//! A *bundle* is a directory tree of authored markdown documents. Two
//! postures answer two different questions:
//!
//! - [`BundlePosture::Strict`] — "is this one of *our* archetype-conformant
//!   specs?" Every document must carry a known `type`, satisfy its
//!   archetype (frontmatter schema + `body_extraction` + heading
//!   uniqueness), have resolvable `ix://` references, and every directory's
//!   `index.md` must list its sibling artifacts (with `okf_version` at the
//!   bundle root).
//! - [`BundlePosture::Okf`] — "can we read this *foreign* OKF bundle?"
//!   `type` is still required and non-empty, but unknown types are
//!   tolerated, broken references and index gaps degrade to **warnings**,
//!   and archetype-specific body contracts are not enforced.
//!
//! `index.md` keeps its archetype and is validated like any
//! other document; it is exempt only from *index-completeness*, which
//! asks an index to list its sibling artifacts.
//!
//! Nothing is exempt by filename at walk time (CR-044). Corpus membership
//! is decided by the presence of a frontmatter block, so a `README.md` is
//! not a document and a typed `tests.md` is.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::corpus::relation_edges::RelationContext;
use crate::corpus::resolve::Resolution;
use crate::corpus::spec::{CorpusError, Spec};
use crate::corpus::unread::{unread_input, UnreadReason};
use crate::corpus::walk::LoadedDocument;
use crate::diagnostic::Diagnostic;
use crate::grammar::{GrammarSeverity, GrammarSeverityLevel, GrammarSeverityMap};
use crate::query::section;
use crate::registry::Registry;
use ix_trace_rs::implements;

/// Bundle-structure files that an `index.md` is not expected to list among its
/// own siblings: the index cannot be a sibling of itself.
///
/// **Deliberately short** (CR-044). This was a second filename list holding
/// four names, overlapping the walk's and disagreeing with it. `README.md` is
/// gone permanently — with membership decided by the presence of a frontmatter
/// block, a README never becomes a document, so the entry could never fire.
/// `tests.md` is gone because it is an artifact: `TestMatrix` is a registered
/// archetype with a frontmatter schema, an `id_pattern` and a `body_extraction`
/// contract, and an index that omits it is incomplete. **[RAN]** across `~/dev`,
/// 4 of 180 repos with a `spec/tests.md` already name it in `spec/index.md`;
/// the other 172 now report `index-incomplete`, which is authoring debt the
/// suppression was hiding, not a regression this list should absorb.
const NON_ARTIFACT_FILES: &[&str] = &["index.md"];

/// Which validation posture to apply to a bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundlePosture {
    /// Our strict, archetype-conformant posture.
    Strict,
    /// The permissive OKF posture for reading foreign bundles.
    Okf,
}

/// The corpus check packs (FR-057). A pack is the `<pack>` half of the
/// `grammar_severity` registry key; the `<check>` half is the finding's existing
/// `reason` token, which this FR deliberately leaves unchanged — it is the
/// machine surface `quire validate` already prints.
///
/// Document-level results bridged into [`BundleReport`] (schema errors,
/// `unknown-type`, missing `type`) carry **no** pack and are not registrable:
/// mapping them would let a module switch off schema validation under a
/// severity key (FR-057-CON-1).
pub mod pack {
    /// Bundle structure — FR-038. Frontmatter presence and index completeness.
    pub const BUNDLE: &str = "bundle";
    /// Reference resolution — FR-026.
    pub const REFS: &str = "refs";
    /// Edge-target vocabulary — FR-040.
    pub const EDGES: &str = "edges";
    /// Declared traceability references — FR-049.
    pub const TRACE: &str = "trace";
}

/// One bundle-level finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleFinding {
    /// Document or directory the finding concerns.
    pub path: PathBuf,
    /// Human-readable message.
    pub message: String,
    /// Stable machine-readable reason token.
    ///
    /// `Cow` rather than `&'static str` (FR-058): every reason the engine emits
    /// is a literal, but a **module-declared** required-relation names its own
    /// check, and that token is owned by the manifest. Leaking it to obtain a
    /// `&'static str` would grow the heap on every `validate_bundle` call — a
    /// corpus sweep calls it once per repository.
    pub reason: Cow<'static, str>,
    /// Check pack this finding belongs to, or `None` for a document-level
    /// result bridged in from schema validation (FR-057-CON-1). With `reason`
    /// it forms the `<pack>:<check>` severity-registry key.
    pub pack: Option<&'static str>,
    /// The severity that was applied (FR-057-AC-7), so a surface renders the
    /// configured level instead of inferring it from which vector it landed in.
    pub severity: GrammarSeverity,
    /// 1-based line of the finding in the document at `path`, frontmatter
    /// counted, when the finding names a located element (FR-049-AC-19): the
    /// referencing row of a trace-reference finding, or the line a bridged
    /// document-level result carries. `None` for every other finding.
    pub line: Option<usize>,
    /// Identity of the corpus member holding the source document, omitted for
    /// a member that declares none (FR-085).
    pub repo: Option<String>,
}

impl BundleFinding {
    /// A finding from a check pack, before severity is resolved.
    pub(crate) fn in_pack(
        pack: &'static str,
        reason: impl Into<Cow<'static, str>>,
        path: PathBuf,
        message: String,
    ) -> Self {
        Self {
            path,
            message,
            reason: reason.into(),
            pack: Some(pack),
            severity: GrammarSeverity::Warning,
            line: None,
            repo: None,
        }
    }

    /// This finding located at `line` (1-based, frontmatter counted).
    pub(crate) fn at_line(mut self, line: Option<usize>) -> Self {
        self.line = line;
        self
    }

    /// A document-level result bridged into the bundle report. Not registrable
    /// (FR-057-CON-1), so it carries no pack.
    pub(crate) fn bridged(
        reason: impl Into<Cow<'static, str>>,
        path: PathBuf,
        message: String,
    ) -> Self {
        Self {
            path,
            message,
            reason: reason.into(),
            pack: None,
            severity: GrammarSeverity::Error,
            line: None,
            repo: None,
        }
    }

    /// The `<pack>:<check>` severity-registry key, when this finding is
    /// registrable at all.
    pub fn severity_key(&self) -> Option<String> {
        self.pack
            .map(|pack| crate::grammar::severity_key(pack, &self.reason))
    }
}

/// Outcome of [`validate_bundle`]: hard errors + non-fatal warnings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BundleReport {
    pub errors: Vec<BundleFinding>,
    pub warnings: Vec<BundleFinding>,
}

impl BundleReport {
    /// The bundle is valid for its posture when there are no hard errors.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    /// Push a document-level result bridged in from schema validation. Not
    /// registrable (FR-057-CON-1).
    pub(crate) fn bridged(&mut self, severity: GrammarSeverity, finding: BundleFinding) {
        match severity {
            GrammarSeverity::Error => self.errors.push(finding),
            GrammarSeverity::Warning => self.warnings.push(finding),
        }
    }

    /// Route a pack finding, honouring the module's `<pack>:<check>` entry when
    /// there is one (FR-057).
    ///
    /// `unconfigured` is the tier the check uses when the registry says nothing.
    /// It is **not** a blanket `warning`: FR-048-AC-4's default would silently
    /// downgrade every corpus check that hard-errors under `Strict` today, and
    /// turning a failing build green is not a severity mechanism's job. Each
    /// caller passes the tier it had before FR-057 (FR-057-AC-4); a pack added
    /// after FR-057 passes `Warning`.
    pub(crate) fn route(
        &mut self,
        severity: &GrammarSeverityMap,
        unconfigured: GrammarSeverity,
        mut finding: BundleFinding,
    ) {
        let key = finding
            .severity_key()
            .expect("route() is for pack findings; bridged ones use bridged()");
        // Deliberately not `grammar::severity_level`: that function bakes in
        // FR-048-AC-4's warning default, and this surface needs "absent" to mean
        // "whatever this check did before", not "warning".
        match severity.get(&key).copied() {
            Some(GrammarSeverityLevel::Off) => {}
            Some(GrammarSeverityLevel::Warning) => {
                finding.severity = GrammarSeverity::Warning;
                self.warnings.push(finding);
            }
            Some(GrammarSeverityLevel::Error) => {
                finding.severity = GrammarSeverity::Error;
                self.errors.push(finding);
            }
            None => {
                finding.severity = unconfigured;
                match unconfigured {
                    GrammarSeverity::Error => self.errors.push(finding),
                    GrammarSeverity::Warning => self.warnings.push(finding),
                }
            }
        }
    }
}

/// The tier a posture-routed check uses when the registry says nothing: a hard
/// error under `Strict`, a warning under `Okf` — the behaviour these checks had
/// before FR-057 (FR-057-AC-4).
pub(crate) fn posture_tier(posture: BundlePosture) -> GrammarSeverity {
    match posture {
        BundlePosture::Strict => GrammarSeverity::Error,
        BundlePosture::Okf => GrammarSeverity::Warning,
    }
}

/// Load `root` as a corpus and validate it under `posture`. Both the
/// document root and the reference root are `root` — the shape for a
/// self-contained bundle whose traceability model declares paths relative
/// to the bundle itself.
#[implements("FR-038-AC-7", "FR-038-AC-8")]
pub fn validate_bundle_at(
    root: &Path,
    registry: &Registry,
    posture: BundlePosture,
) -> BundleReport {
    let spec = Spec::from_path(root);
    validate_bundle(&spec, registry, posture, root, root)
}

/// Implements: FR-038
/// Validate an already-loaded `spec` under `posture`, with the two roots
/// stated separately (CR-045, the same split `compute_coverage` has always
/// had via its `root` parameter):
///
/// - `document_root` — the directory the corpus was walked from; locates
///   the root `index.md` for OKF completeness.
/// - `reference_root` — the base the module's `traceability:` model paths
///   and `exclude:` globs resolve against. Models are authored against the
///   repository scope (`document: spec/tests.md`), so a caller that walked
///   `<scope>/spec` passes `<scope>` here; conflating the two silently
///   un-mints every path-bound trace target.
#[implements("FR-050-AC-73")]
pub fn validate_bundle(
    spec: &Spec,
    registry: &Registry,
    posture: BundlePosture,
    document_root: &Path,
    reference_root: &Path,
) -> BundleReport {
    let spec = &*spec.with_reference_fields(registry);
    let criteria = relation_context(spec, registry, &[reference_root]);
    let mut report = dropped_declaration_report(registry);
    let part = validate_view(
        spec,
        registry,
        posture,
        document_root,
        reference_root,
        &criteria,
    );
    report.errors.extend(part.errors);
    report.warnings.extend(part.warnings);
    report
}

/// What the checks read beyond the documents of one view, with the findings
/// that only the whole corpus shows. `roots` holds each member's repository
/// root, in member order.
fn relation_context(corpus: &Spec, registry: &Registry, roots: &[&Path]) -> RelationContext {
    let mut context = RelationContext::build(corpus, registry, roots);
    if let Some(root) = roots.first() {
        context.owner_findings =
            crate::corpus::field_rules::owner_findings(corpus, registry, root, &context);
    }
    context
}

/// One `declared-model-dropped` error for each traceability declaration the
/// registry dropped at load. A bridged result like the schema findings: it
/// carries no pack, so no severity entry applies, and it is an error under both
/// postures.
fn dropped_declaration_report(registry: &Registry) -> BundleReport {
    let mut report = BundleReport::default();
    for (failure, declaration) in registry.dropped_declarations() {
        report.bridged(
            GrammarSeverity::Error,
            BundleFinding::bridged(
                "declared-model-dropped",
                failure.path.clone(),
                format!(
                    "module '{}' dropped {} '{}': {}",
                    failure.module,
                    declaration.kind.as_str(),
                    declaration.item,
                    failure.reason
                ),
            ),
        );
    }
    report
}

/// Implements: FR-085
/// Validate a corpus of several members (FR-085), the engine behaviour behind
/// `quire validate --okf --repo`. `roots` holds one `(document_root,
/// reference_root)` pair per member, in member order, each with the meaning it
/// has for [`validate_bundle`]; for a repository root `<DIR>` the pair is
/// `(<DIR>/spec, <DIR>)`. Each member is validated against the shared corpus,
/// so an edge into another member resolves, and the report concatenates the
/// members' findings in member order. Every finding carries the `repo` of its
/// source document's member.
pub fn validate_corpus(
    corpus: &Spec,
    registry: &Registry,
    posture: BundlePosture,
    roots: &[(&Path, &Path)],
) -> Result<BundleReport, CorpusError> {
    if roots.len() != corpus.member_count() {
        return Err(CorpusError::RootCount {
            members: corpus.member_count(),
            roots: roots.len(),
        });
    }
    let mut report = dropped_declaration_report(registry);
    let corpus = &*corpus.with_reference_fields(registry);
    let reference_roots: Vec<&Path> = roots.iter().map(|(_, reference)| *reference).collect();
    let criteria = relation_context(corpus, registry, &reference_roots);
    for (member, (document_root, reference_root)) in roots.iter().enumerate() {
        let part = validate_view(
            &corpus.member_view(member),
            registry,
            posture,
            document_root,
            reference_root,
            &criteria,
        );
        report.errors.extend(part.errors);
        report.warnings.extend(part.warnings);
    }
    Ok(report)
}

/// Validate what `spec` sees — a whole one-member corpus, or one member of a
/// larger corpus — and label every finding with the member's identity.
fn validate_view(
    spec: &Spec,
    registry: &Registry,
    posture: BundlePosture,
    document_root: &Path,
    reference_root: &Path,
    criteria: &RelationContext,
) -> BundleReport {
    let mut report = validate_view_findings(
        spec,
        registry,
        posture,
        document_root,
        reference_root,
        criteria,
    );
    if let Some(repo) = spec.view_identity() {
        for finding in report.errors.iter_mut().chain(report.warnings.iter_mut()) {
            finding.repo = Some(repo.to_string());
        }
    }
    report
}

/// Report every document whose `id` or `uuid` another document of the same
/// view already declares (FR-038-AC-13).
///
/// The corpus already records a shared `id` as
/// `Diagnostic::DuplicateArtifactId` (FR-025-AC-3) and keeps the first
/// occurrence for lookup, but that diagnostic lives on `Spec`, not in this
/// report, so `quire validate` never showed it: two records with one id
/// validated clean while every reference to that id silently resolved to
/// whichever sorted first. A shared `uuid` was not detected at all, though it
/// is the durable catalog identity.
///
/// Which document holds an `id` is the corpus's own first-wins decision, so a
/// later holder is any document whose id `Spec::by_id` answers with another
/// document; this check asks the corpus rather than keeping a second index.
/// Nothing indexes `uuid`, so shared uuids are found here, in path order. An
/// id-less document is keyed by its uuid, and is reported once, as
/// `duplicate-uuid`. The unconfigured tier is a warning in both postures
/// (advisory-first); FR-057 can promote `bundle:duplicate-id` or
/// `bundle:duplicate-uuid`.
#[implements("FR-038-AC-13")]
fn report_duplicate_identities(
    spec: &Spec,
    severity: &GrammarSeverityMap,
    report: &mut BundleReport,
) {
    let mut uuids: BTreeMap<uuid::Uuid, &LoadedDocument> = BTreeMap::new();
    for doc in spec.documents() {
        if !doc.id.is_empty() {
            let first = spec
                .by_id(&doc.id)
                .filter(|first| !std::ptr::eq(*first, doc));
            if let Some(first) = first {
                report.route(
                    severity,
                    GrammarSeverity::Warning,
                    BundleFinding::in_pack(
                        pack::BUNDLE,
                        "duplicate-id",
                        doc.path.clone(),
                        format!(
                            "id '{}' is already declared by {}; references to it resolve to \
                             that document",
                            doc.id,
                            first.path.display()
                        ),
                    ),
                );
            }
        }
        if let Some(uuid) = doc.uuid {
            if let Some(first) = uuids.get(&uuid) {
                report.route(
                    severity,
                    GrammarSeverity::Warning,
                    BundleFinding::in_pack(
                        pack::BUNDLE,
                        "duplicate-uuid",
                        doc.path.clone(),
                        format!(
                            "uuid '{uuid}' is already declared by {}; a uuid names one document",
                            first.path.display()
                        ),
                    ),
                );
            } else {
                uuids.insert(uuid, doc);
            }
        }
    }
}

/// Report every document whose frontmatter `id` is an `ix://` address
/// rather than a local id (FR-100-AC-1..AC-4).
///
/// A record's address is `ix://<org>/<repo>/<id>`: its repository plus its
/// local id. References resolve by matching the address's last segment
/// against local ids (FR-026, FR-085), so a record that writes its whole
/// address, or an address with a type segment, as its `id` is reached by no
/// reference. Quire used to accept it silently, and the only symptom was a
/// dangling reference at every link to it. The finding names the id and the
/// local id to write instead. The unconfigured tier is a warning in both
/// postures (advisory-first); FR-057 can promote `bundle:id-is-address`.
#[implements("FR-100-AC-1", "FR-100-AC-2", "FR-100-AC-3", "FR-100-AC-4")]
fn report_address_ids(spec: &Spec, severity: &GrammarSeverityMap, report: &mut BundleReport) {
    for doc in spec.documents() {
        let Some(local) = address_local_id(&doc.id) else {
            continue;
        };
        report.route(
            severity,
            GrammarSeverity::Warning,
            BundleFinding::in_pack(
                pack::BUNDLE,
                "id-is-address",
                doc.path.clone(),
                format!(
                    "id '{}' is an ix:// address, not a local id; a record's id is its local \
                     name and its address is ix://<org>/<repo>/<id>, so no reference reaches \
                     this record; write `id: {local}`",
                    doc.id
                ),
            ),
        );
    }
}

/// The local id an `ix://` address written as an `id` most likely meant: its
/// last non-empty `/`-segment. `None` when `id` does not begin with `ix://`
/// (ASCII case ignored).
fn address_local_id(id: &str) -> Option<&str> {
    let scheme = id.get(..5)?;
    if !scheme.eq_ignore_ascii_case("ix://") {
        return None;
    }
    let rest = &id[5..];
    Some(
        rest.trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|segment| !segment.is_empty())
            .unwrap_or(rest),
    )
}

impl Spec {
    /// The semantic bundle index corpus validation checks member `member`
    /// against: the member's identity and own artifacts, plus every other
    /// member's identity and artifact inventory (FR-085). `None` when
    /// `member` is past the last member.
    #[implements("FR-085-AC-29")]
    pub fn member_semantic_index(
        &self,
        member: usize,
        registry: &Registry,
    ) -> Option<crate::semantic::BundleIndex> {
        (member < self.member_count())
            .then(|| semantic_index_of(&self.member_view(member), registry))
    }
}

/// The semantic bundle index of one view (FR-070 Inputs): the view's own
/// artifacts, plus every other member's identity and artifact inventory so a
/// typed `ix://` reference into a sibling member resolves (FR-085). The one
/// place that index is built, read by document validation and by path queries.
pub(crate) fn semantic_index_of(spec: &Spec, registry: &Registry) -> crate::semantic::BundleIndex {
    let mut index = crate::semantic::BundleIndex::from_documents(
        spec.view_identity().unwrap_or_default(),
        spec.documents()
            .iter()
            .filter_map(|doc| Some((doc.frontmatter()?, doc.raw()))),
        registry.semantic_modules().map(|(_, module)| module),
    );
    // Each member keeps its own object/type namespace. Every other member is
    // listed with its artifact inventory, so a typed `ix://` reference into it
    // is checked against what that member holds (FR-085).
    for member in 0..spec.member_count() {
        let Some(package) = spec.member_identity(member) else {
            continue;
        };
        if Some(package) == spec.view_identity() {
            continue;
        }
        index.corpus_members.push(package.to_string());
        for doc in spec.member_view(member).documents() {
            let Some(frontmatter) = doc.frontmatter() else {
                continue;
            };
            let Some(id) = frontmatter.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            index
                .imported_artifacts
                .push(crate::semantic::ImportedArtifact {
                    package: package.to_string(),
                    id: id.to_string(),
                    names: ["id", "title", "name"]
                        .into_iter()
                        .filter_map(|key| {
                            frontmatter
                                .get(key)
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_string)
                        })
                        .collect(),
                    object: frontmatter
                        .get("object")
                        .or_else(|| frontmatter.get("type"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string),
                    source_span: None,
                });
        }
    }
    index
}

#[implements("FR-070-AC-4", "FR-081-AC-22")]
fn validate_view_findings(
    spec: &Spec,
    registry: &Registry,
    posture: BundlePosture,
    document_root: &Path,
    reference_root: &Path,
    criteria: &RelationContext,
) -> BundleReport {
    let mut report = BundleReport::default();
    // FR-057: the merged `<pack>:<check>` registry, already carrying whatever a
    // surface layered over the module map via `Registry::with_grammar_severity`
    // — which is how `quire validate --severity` reaches corpus checks without
    // any change to the CLI (FR-048-AC-5).
    let severity = registry.grammar_severity();

    // CR-048: a frontmatter-less markdown file under the document root is a
    // warning naming the path, in both postures, never an error: the file is
    // not a document, so nothing structural can be wrong with it as one. The
    // same holds for every input the walk could not read (FR-024-AC-16). Walk
    // diagnostics live on `Spec`, not in this report, so the findings are
    // bridged here or `quire validate` would never show them. The two
    // frontmatter flavors carry distinct reasons (CR-051), so a consumer can
    // tell a README from a block that does not parse.
    for diagnostic in spec.load_diagnostics() {
        let (path, reason, message) = match (unread_input(diagnostic), diagnostic) {
            (Some(input), _) => (input.path, input.reason, input.message),
            (None, Diagnostic::DocumentWithoutFrontmatter { path, .. }) => (
                path.as_path(),
                UnreadReason::NoFrontmatter,
                "no frontmatter block; file is not a document and was not loaded".to_string(),
            ),
            _ => continue,
        };
        report.route(
            severity,
            GrammarSeverity::Warning,
            BundleFinding::in_pack(pack::BUNDLE, reason.as_str(), path.to_path_buf(), message),
        );
    }

    report_duplicate_identities(spec, severity, &mut report);
    report_address_ids(spec, severity, &mut report);

    // FR-044: harvest the repo's project Ubiquitous-Language terms once and
    // compose the combined (module ∪ project) lexicon the EARS grammar check
    // consumes for every document in the bundle.
    let project_terms = crate::corpus::glossary_terms(spec);
    let lexicon = registry.lexicon_with(&project_terms);
    let semantic_index = semantic_index_of(spec, registry);

    for doc in spec.documents() {
        validate_concept(
            doc,
            registry,
            posture,
            &lexicon,
            spec.view_identity(),
            &semantic_index,
            &mut report,
        );
    }

    // Reference resolution: a dangling `ix://` ref is a hard error under
    // Strict, a warning under OKF. Foreign-authority targets are skipped when the bundle's package is declared.
    for edge in spec.edges() {
        // A target under an authority no member declares is cross-repo, not
        // dangling: this corpus cannot see it. Needs the source's member to
        // declare an identity to tell the two apart; without one, every miss
        // stays dangling. `authorities` lists only such unloaded authorities,
        // and any bare-id or loaded-member spelling claims the target visible.
        let cross_repo = !edge.authorities.is_empty()
            && spec
                .member_identity(spec.member_of(edge.source_slot))
                .is_some();
        // An edge to an acceptance-criterion id minted by one document is the
        // authoring pattern for realizing a criterion, not a broken reference
        // (CR-418).
        if edge.resolution == Resolution::Dangling
            && !cross_repo
            && !criteria.reads_every_spelling(spec, edge)
        {
            report.route(
                severity,
                posture_tier(posture),
                BundleFinding::in_pack(
                    pack::REFS,
                    "dangling-reference",
                    // The finding sits at the source document's path (first
                    // occurrence on a duplicate id, FR-025-AC-3).
                    spec.doc(edge.source_slot).path.clone(),
                    format!(
                        "dangling reference '{}' (edge '{}') has no target in the bundle",
                        edge.target, edge.edge_type
                    ),
                ),
            );
        }
    }

    // Tier-2 edge-target validation (FR-040-AC-9). `spec.inner.edges` is
    // already sorted by `(source, target, type)` (resolver collects into a
    // BTreeSet), so findings come out deterministically. Posture-routed
    // (FR-040-AC-13).
    validate_edge_targets(spec, registry, severity, posture, &mut report);

    // FR-049: declared table-cell trace references get the same dangling
    // check `ix://` edges get, driven entirely by the module's traceability
    // model. A no-op when no module declares one.
    crate::corpus::trace_refs::validate_trace_references(
        spec,
        registry,
        posture,
        reference_root,
        &mut report,
    );
    crate::corpus::table_assertions::validate_table_assertions(
        spec,
        registry,
        posture,
        reference_root,
        &mut report,
    );

    // FR-058: upward-trace completeness — the declared edges every document of
    // a kind must have, in either direction, plus any declared acyclic verb.
    // A no-op when the module declares neither.
    crate::corpus::required_relations::validate_required_relations(
        spec,
        registry,
        reference_root,
        criteria,
        &mut report,
    );
    crate::corpus::vocabulary_coverage::validate_vocabulary_coverage(
        spec,
        registry,
        posture,
        reference_root,
        &mut report,
    );

    // FR-090/FR-091: carried-field vocabularies, field consistency, required
    // fields and vocabulary rules. A no-op when the module declares none.
    crate::corpus::field_rules::validate_field_rules(
        spec,
        registry,
        reference_root,
        criteria,
        &mut report,
    );

    // FR-096: evaluate generic flow declarations over authored frontmatter
    // and resolved edges. The graph is shared across member views so paths can
    // follow cross-member relations without duplicating their index.
    crate::corpus::flow_rules::validate_flow_rules(
        spec,
        registry,
        reference_root,
        &criteria.flow_edges,
        criteria.evaluation_date,
        &mut report,
    );

    check_index_completeness(spec, posture, severity, document_root, &mut report);

    report
}

/// The frontmatter `object:` value of a loaded document, when present and
/// a non-empty string.
fn document_object(doc: &LoadedDocument) -> Option<&str> {
    doc.frontmatter()?
        .get("object")?
        .as_str()
        .filter(|s| !s.is_empty())
}

/// Tier-2: for each **resolved, authored relationship** edge, check that the target document's kind
/// — its own archetype name, or its `object:` type and that type's roles —
/// satisfies the verb's target list in the source's resolved `allowed_links`
/// (FR-040-AC-9, AC-12). Posture-routed (FR-040-AC-13).
///
/// Skipped when the source type/verb is unknown, the verb's target list
/// is `"*"` or empty (unconstrained), or the target has no `type:`.
/// Cross-repo targets never reach here — they resolve as dangling.
fn validate_edge_targets(
    spec: &Spec,
    registry: &Registry,
    severity: &GrammarSeverityMap,
    posture: BundlePosture,
    report: &mut BundleReport,
) {
    for edge in spec.edges() {
        if !edge.authored_relationship {
            continue;
        }
        if let Some(edge_target) = edge.target_slot {
            // FR-041: normalize an inverse-verb edge `(source, I, target)`
            // to its forward orientation `(target, F, source)` before the
            // target check, so the canonical-direction allowed_links rule
            // applies. A forward edge passes through unchanged.
            let (fwd_source, fwd_verb, fwd_target): (usize, &str, usize) =
                match registry.inverse_index().get(&edge.edge_type) {
                    Some(forward) => (edge_target, forward.as_str(), edge.source_slot),
                    None => (edge.source_slot, edge.edge_type.as_str(), edge_target),
                };
            // Resolve the forward source's vocabulary for the forward verb.
            let source_doc = spec.doc(fwd_source);
            let Some(source_type) = source_doc.concept_type() else {
                continue;
            };
            let Some(source_arch) = registry.archetype(source_type) else {
                continue;
            };
            let source_obj_arch = document_object(source_doc).and_then(|o| registry.archetype(o));
            let resolved = registry.resolve_allowed_links(source_arch, source_obj_arch);
            let Some(targets) = resolved.get(fwd_verb) else {
                // Verb not in the resolved vocabulary — that is Tier-1's
                // concern (DisallowedEdgeType), not a target violation.
                continue;
            };
            // Unconstrained target list — nothing to check.
            if targets.is_empty() || targets.iter().any(|t| t == "*") {
                continue;
            }
            // The target's kind: its own archetype name (`type:`), plus —
            // when it declares `object:` — that object type and its roles.
            // Both come from the manifest; nothing is named here.
            let target_doc = spec.doc(fwd_target);
            let Some(target_type) = target_doc.concept_type() else {
                continue; // no `type:` — nothing to constrain
            };
            let target_obj = document_object(target_doc);
            let target_type_arch = registry.archetype(target_type);
            let target_obj_arch = target_obj.and_then(|o| registry.archetype(o));
            let satisfied = targets.iter().any(|t| {
                target_type_arch.is_some_and(|a| registry.target_satisfies(t, a))
                    || target_obj_arch.is_some_and(|a| registry.target_satisfies(t, a))
            });
            if !satisfied {
                // Report with the edge as authored (inverse source/target/
                // verb), per FR-041-AC-4, at the authored source's file path.
                // Posture-routed (FR-040-AC-13).
                let authored_source = spec.doc(edge.source_slot);
                let authored_target = spec.doc(edge_target);
                let normalized_source = spec.doc(fwd_source);
                let normalized_target = spec.doc(fwd_target);
                let normalized_target_type = normalized_target.concept_type().unwrap_or("unknown");
                let normalized_target_obj = document_object(normalized_target);
                let normalized_target_kind = match normalized_target_obj {
                    Some(o) => format!("type '{normalized_target_type}', object '{o}'"),
                    None => format!("type '{normalized_target_type}'"),
                };
                report.route(
                    severity,
                    posture_tier(posture),
                    BundleFinding::in_pack(
                        pack::EDGES,
                        "disallowed-edge-target",
                        authored_source.path.clone(),
                        format!(
                            "authored edge '{}' from '{}' ({}) targets '{}' ({}); normalized forward edge '{}' from '{}' ({}) to '{}' ({}), whose target {} does not satisfy the forward target list {:?}",
                            edge.edge_type,
                            edge.source,
                            authored_source.path.display(),
                            edge.target,
                            authored_target.path.display(),
                            fwd_verb,
                            spec.doc(fwd_source).id,
                            normalized_source.path.display(),
                            spec.doc(fwd_target).id,
                            normalized_target.path.display(),
                            normalized_target_kind,
                            targets
                        ),
                    ),
                );
            }
        }
    }
}

/// Per-document checks: base concept contract + (Strict only) full
/// archetype validation against a known type.
#[implements("FR-038-AC-14", "FR-024-AC-16", "FR-024-AC-22")]
fn validate_concept(
    doc: &LoadedDocument,
    registry: &Registry,
    posture: BundlePosture,
    lexicon: &crate::grammar::GrammarLexicon,
    bundle_package: Option<&str>,
    semantic_index: &crate::semantic::BundleIndex,
    report: &mut BundleReport,
) {
    let ty = doc.concept_type().filter(|name| !name.is_empty());
    let artifact = ty.and_then(|name| registry.archetype(name));
    // Trace targets and relations select by the exact name, so a type that
    // finds its archetype only by ignoring case is passed over by them.
    if let (Some(ty), Some(found)) = (ty, artifact) {
        if found.name != ty {
            report.bridged(
                GrammarSeverity::Warning,
                BundleFinding::bridged(
                    "unknown-type",
                    doc.path.clone(),
                    format!(
                        "the type `{ty}` differs from the archetype `{}` only in letter case, \
                         so no declaration selects the document",
                        found.name
                    ),
                ),
            );
        }
    }
    // Strict validation of a known type performs the same checks in the
    // registry document path. Report each violation once.
    if posture == BundlePosture::Okf || artifact.is_none() {
        let empty = serde_json::Map::new();
        let fm = doc.frontmatter().unwrap_or(&empty);
        let object = fm
            .get("object")
            .and_then(|v| v.as_str())
            .and_then(|name| registry.archetype(name));
        let pin = crate::concept::selected_pin(artifact, object);
        let repeated = crate::validate_document::repeated_key_errors(doc.repeated_keys());
        for err in repeated.chain(crate::concept::validate_routed_record(fm, pin)) {
            report.bridged(
                GrammarSeverity::Error,
                BundleFinding::bridged(err.reason.as_str(), doc.path.clone(), err.message)
                    .at_line(err.line),
            );
        }
    }
    let Some(ty) = ty else { return };
    match posture {
        BundlePosture::Strict => {
            match artifact {
                Some(archetype) => {
                    // Composed type+object validation (FR-032-AC-11..13):
                    // the bundle has the registry, so resolve the
                    // frontmatter `object:` archetype too. Object errors
                    // merge into bundle errors; an unknown `object:`
                    // degrades to a bundle warning.
                    let result = match bundle_package {
                        Some(package) => crate::validate_document_in_indexed_bundle(
                            registry,
                            archetype,
                            doc.raw(),
                            package,
                            Some(lexicon),
                            semantic_index,
                        ),
                        None => crate::validate_document_in_registry_with_lexicon(
                            registry,
                            archetype,
                            doc.raw(),
                            lexicon,
                        ),
                    };
                    for err in result.errors {
                        report.bridged(
                            GrammarSeverity::Error,
                            BundleFinding::bridged(
                                err.reason.as_str(),
                                doc.path.clone(),
                                err.message,
                            )
                            .at_line(err.line),
                        );
                    }
                    for warn in result.warnings {
                        report.bridged(
                            GrammarSeverity::Warning,
                            BundleFinding::bridged(
                                warn.reason.as_str(),
                                doc.path.clone(),
                                warn.message,
                            )
                            .at_line(warn.line),
                        );
                    }
                }
                None => report.bridged(
                    GrammarSeverity::Error,
                    BundleFinding::bridged(
                        "unknown-type",
                        doc.path.clone(),
                        format!("unknown type '{ty}' (no archetype registered for it)"),
                    ),
                ),
            }
        }
        BundlePosture::Okf => {
            // Permissive: unknown types are tolerated as a warning; the
            // archetype body contract is not enforced for foreign bundles.
            if artifact.is_none() {
                report.bridged(
                    GrammarSeverity::Warning,
                    BundleFinding::bridged(
                        "unknown-type",
                        doc.path.clone(),
                        format!("unknown type '{ty}' tolerated under OKF posture"),
                    ),
                );
            }
        }
    }
}

/// Every directory holding an `index.md` must list its sibling artifacts in
/// the index `## Contents`, and the bundle-root `index.md` must declare
/// `okf_version`. Findings degrade to warnings under OKF.
fn check_index_completeness(
    spec: &Spec,
    posture: BundlePosture,
    severity: &GrammarSeverityMap,
    root: &Path,
    report: &mut BundleReport,
) {
    // Group documents by parent directory.
    let mut by_dir: BTreeMap<PathBuf, Vec<&LoadedDocument>> = BTreeMap::new();
    for doc in spec.documents() {
        let dir = doc.path.parent().map(Path::to_path_buf).unwrap_or_default();
        by_dir.entry(dir).or_default().push(doc);
    }

    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());

    for (dir, docs) in &by_dir {
        let Some(index_doc) = docs.iter().find(|d| file_name(&d.path) == "index.md") else {
            continue;
        };

        // Root index must carry okf_version.
        let dir_canon = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        if dir_canon == root {
            let has_okf = index_doc
                .frontmatter()
                .and_then(|fm| fm.get("okf_version"))
                .is_some();
            if !has_okf {
                report.route(
                    severity,
                    posture_tier(posture),
                    BundleFinding::in_pack(
                        pack::BUNDLE,
                        "index-okf-version",
                        index_doc.path.clone(),
                        "root index.md is missing 'okf_version' in frontmatter".to_string(),
                    ),
                );
            }
        }

        // Every sibling artifact must appear in the index Contents.
        let listed = contents_basenames(index_doc);
        for doc in docs {
            let name = file_name(&doc.path);
            if NON_ARTIFACT_FILES.contains(&name.as_str()) {
                continue;
            }
            if !listed.contains(&name) {
                report.route(
                    severity,
                    posture_tier(posture),
                    BundleFinding::in_pack(
                        pack::BUNDLE,
                        "index-incomplete",
                        index_doc.path.clone(),
                        format!("index.md does not list sibling artifact '{name}'"),
                    ),
                );
            }
        }
    }
}

/// Basenames of the files linked from an index document's `## Contents`
/// section. Falls back to the whole document when no `Contents` heading is
/// present (a permissive read).
fn contents_basenames(index_doc: &LoadedDocument) -> BTreeSet<String> {
    let text = section(index_doc.body(), "Contents")
        .map(|s| s.content.clone())
        .unwrap_or_else(|| index_doc.raw().to_string());

    let mut out = BTreeSet::new();
    for target in markdown_link_targets(&text) {
        if let Some(name) = Path::new(&target).file_name().and_then(|n| n.to_str()) {
            out.insert(name.to_string());
        }
    }
    out
}

/// The link targets inside `](...)` spans of a markdown fragment.
fn markdown_link_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b']' && bytes[i + 1] == b'(' {
            if let Some(end) = text[i + 2..].find(')') {
                let target = &text[i + 2..i + 2 + end];
                // Strip any "#fragment" or title after a space.
                let target = target.split(['#', ' ']).next().unwrap_or(target);
                out.push(target.to_string());
                i = i + 2 + end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string()
}
