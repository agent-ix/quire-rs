//! Upward-trace completeness (FR-058).
//!
//! Downward coverage — FR → AC → TC → code — is what FR-049/FR-050 build, and
//! it answers "is what we wrote verified". It cannot answer "is anything
//! *missing*", because nothing operating over the existing spec text can:
//! a requirement nobody wrote leaves no trace to follow.
//!
//! Upward tracing is the analysis class that can. An FR with no upstream need
//! is a feature nobody asked for; a stakeholder requirement with no downstream
//! FR is a need nobody built. Both are invisible to every check that starts
//! from a document and walks down.
//!
//! Nothing here is engine knowledge — no archetype name, no verb, no direction
//! is written in this file. Each is read from the active module's declared
//! [`RequiredRelation`]s, exactly as `trace_refs` reads its patterns and columns
//! from `document_references`. That is what lets a security module state "every
//! hazard must be mitigated by something" as manifest data rather than as a
//! second engine check (agent-ix/spec-objects-security#5).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::declared_tables::ExcludeSet;
use super::relation_edges::{Match, RelationContext, RelationEdges};
use ix_trace_rs::implements;

use super::resolve::Edge;
use super::spec::{artifact_key, Spec};
use super::validate::{pack, BundleFinding, BundleReport};
use super::vocabulary_coverage::{declares_property, enum_at};
use super::walk::LoadedDocument;
use crate::grammar::GrammarSeverity;
use crate::registry::Registry;
use crate::traceability::{
    first_exclusion, fold_selector_value, EvaluationDate, Exclusion, RelationDirection,
    RequiredRelation, WhereSelector,
};

/// The `trace:` check token of a resolved edge whose target kind is outside a
/// relation's `to` (FR-085).
const KIND_MISMATCH: &str = "target-kind-mismatch";

/// Implements: FR-058
/// Check every declared required relation, plus any declared acyclic edge sets.
///
/// Findings are advisory under **both** postures (FR-058-AC-7, AC-18): the
/// unconfigured tier is a warning whatever the posture, and only the FR-057
/// registry promotes one.
///
/// A no-op when the active module declares neither (FR-058-AC-8), which is the
/// same early return `validate_trace_references` makes — a module that has not
/// adopted the declaration must see byte-identical output.
pub(crate) fn validate_required_relations(
    spec: &Spec,
    registry: &Registry,
    root: &Path,
    context: &RelationContext,
    report: &mut BundleReport,
) {
    let Some(model) = registry.traceability() else {
        return;
    };
    if model.required_relations.is_empty()
        && model.acyclic_edges.is_empty()
        && model.design_relations.is_empty()
    {
        return;
    }

    let severity = registry.grammar_severity();
    let model_exclude = ExcludeSet::compile_validated(&model.exclude);

    // Collected before pushing so order is a property of the bundle rather than
    // of the walk (the FR-049-AC-8 discipline).
    let mut findings: Vec<(PathBuf, String, String, String)> = Vec::new();

    for relation in &model.required_relations {
        check_declaration_is_live(spec, registry, relation, root, &mut findings);
        if let Some(edges) = context.edges_for(relation) {
            check_relation(
                spec,
                edges,
                relation,
                root,
                &model_exclude,
                context.evaluation_date,
                &mut findings,
            );
        }
    }
    // FR-086-AC-10: a design relation no loaded module declares names nothing
    // for the join to report.
    for entry in &model.design_relations {
        if !model.required_relations.iter().any(|r| &r.name == entry) {
            findings.push((
                root.to_path_buf(),
                String::new(),
                "undeclared-relation-vocabulary".to_string(),
                format!(
                    "design_relations entry '{entry}' names no required relation declared by any \
                     loaded module, so the design-element join cannot report it"
                ),
            ));
        }
    }
    for verb in &model.acyclic_edges {
        check_acyclic(spec, context.rows(), verb, &mut findings);
    }

    findings.sort();
    findings.dedup();
    for (path, _key, check, message) in findings {
        report.route(
            severity,
            GrammarSeverity::Warning,
            BundleFinding::in_pack(pack::TRACE, check, path, message),
        );
    }
}

/// Report a relation naming a document kind that is **dead**: no loaded module
/// declares it and no document in the bundle is one.
///
/// A typo in `from` selects **zero** documents, so the relation silently checks
/// nothing. Measured: changing `from: FR` to `from: FRR` in the fixture leaves a
/// genuine orphan requirement unreported and the whole run clean — a
/// one-character slip disables the check with no diagnostic anywhere, which from
/// the outside is indistinguishable from a bundle with nothing wrong.
///
/// [`TraceabilityModel::validate`] cannot catch it: it runs per module at
/// manifest-parse time, before the merge, and a relation legitimately names
/// kinds another module contributes (`from: hazard` in `spec-objects-safety`
/// pointing `to: [FR]` from `spec-artifacts-iso`). Here the merged registry and
/// the walked bundle are both available, which is what makes the question
/// answerable at all.
///
/// **Deliberately not checked: `edges`.** A verb is allowed to be absent from
/// `edge_types` — FR-041-AC-2 says so for inverse labels, and a single-module
/// fixture declares no vocabulary of its own while still using `satisfies`
/// correctly. Flagging verbs fired on the fixture's own working declaration,
/// which is a bad rule rather than a bad fixture. A misspelt verb also fails
/// *loudly* — nothing satisfies the relation, so every `from` document is
/// reported — where a misspelt `from` fails silently, and silence is the case
/// that needs a check.
///
/// [`TraceabilityModel::validate`]: crate::traceability::TraceabilityModel::validate
fn check_declaration_is_live(
    spec: &Spec,
    registry: &Registry,
    relation: &RequiredRelation,
    root: &Path,
    out: &mut Vec<(PathBuf, String, String, String)>,
) {
    // A kind is live if a module declares it OR a document in the bundle is
    // one. Either alone is enough: a declared kind with no documents yet is a
    // contract waiting for content, and an undeclared kind that documents do
    // use is a separate defect other checks already report.
    let is_live =
        |kind: &str| registry.archetype_names().any(|n| n == kind) || spec.corpus_has_type(kind);

    let mut dead: Vec<String> = Vec::new();
    if !is_live(&relation.from) {
        dead.push(format!("from '{}'", relation.from));
    }
    // `to: []` means "any document" and is not a defect (FR-058-AC-1).
    for target in &relation.to {
        if !is_live(target) {
            dead.push(format!("to '{target}'"));
        }
    }
    if !dead.is_empty() {
        out.push((
            root.to_path_buf(),
            String::new(),
            "undeclared-relation-vocabulary".to_string(),
            format!(
                "required relation '{}' names {} — no loaded module declares that kind and no \
                 document in this bundle is one, so the relation matches nothing",
                relation.name,
                dead.join(", ")
            ),
        ));
    }
    // The `other` kinds of a `when_any` are checked like `to`.
    let dead_other: BTreeSet<&str> = relation
        .when_any
        .iter()
        .flat_map(|c| c.other().iter().map(String::as_str))
        .filter(|kind| !is_live(kind))
        .collect();
    if !dead_other.is_empty() {
        out.push((
            root.to_path_buf(),
            String::new(),
            "undeclared-relation-vocabulary".to_string(),
            format!(
                "required relation '{}' names `when_any` other '{}' — no loaded module declares \
                 that kind and no document in this bundle is one, so that condition matches nothing",
                relation.name,
                dead_other.iter().copied().collect::<Vec<_>>().join("', '")
            ),
        ));
    }
    for role in [SelectorRole::Where, SelectorRole::Unless] {
        if let Some(selector) = role.selector(relation) {
            check_selector_is_live(spec, registry, relation, selector, role, root, out);
        }
    }
    check_to_require_is_live(spec, registry, relation, root, out);
}

/// Report a `to_require` field that no accepted `to` archetype (any loaded
/// archetype under `to: []`) declares in its frontmatter schema and no document
/// of those kinds carries (FR-105-AC-9). An absent field passes every test, so a
/// misspelt one would silently let every counterpart count.
#[implements("FR-105-AC-9")]
fn check_to_require_is_live(
    spec: &Spec,
    registry: &Registry,
    relation: &RequiredRelation,
    root: &Path,
    out: &mut Vec<(PathBuf, String, String, String)>,
) {
    let kinds: Vec<&str> = if relation.to.is_empty() {
        registry.archetype_names().collect()
    } else {
        relation.to.iter().map(String::as_str).collect()
    };
    for test in &relation.to_require {
        let field = test.field();
        let declared = kinds.iter().any(|kind| {
            registry
                .archetype(kind)
                .and_then(|a| a.frontmatter_schema.as_ref())
                .is_some_and(|schema| declares_property(schema, field))
        });
        let carried = || {
            let carries =
                |d: &LoadedDocument| d.frontmatter().is_some_and(|fm| fm.contains_key(field));
            if relation.to.is_empty() {
                spec.documents().iter().any(carries)
            } else {
                kinds
                    .iter()
                    .any(|kind| spec.corpus_by_type(kind).iter().any(|d| carries(d)))
            }
        };
        if !declared && !carried() {
            out.push((
                root.to_path_buf(),
                String::new(),
                "undeclared-relation-vocabulary".to_string(),
                format!(
                    "required relation '{}' tests `to_require` field '{field}', which no accepted \
                     archetype declares and no counterpart-kind document carries, so the test \
                     passes every counterpart",
                    relation.name
                ),
            ));
        }
    }
}

/// Which selector of the obliged side a liveness finding is about.
#[derive(Clone, Copy)]
enum SelectorRole {
    /// `where`: which documents carry the obligation.
    Where,
    /// `unless`: which of them are exempt.
    Unless,
}

impl SelectorRole {
    fn selector(self, relation: &RequiredRelation) -> Option<&WhereSelector> {
        match self {
            Self::Where => relation.selector.as_ref(),
            Self::Unless => relation.unless.as_ref(),
        }
    }

    /// The verb and key a finding names the selector by.
    fn named(self) -> &'static str {
        match self {
            Self::Where => "selects on `where`",
            Self::Unless => "exempts on `unless`",
        }
    }

    /// What a dead field leaves, and what a dead value does.
    fn consequences(self) -> (&'static str, &'static str) {
        match self {
            Self::Where => ("the relation matches nothing", "selects nothing"),
            Self::Unless => ("the relation exempts nothing", "exempts nothing"),
        }
    }
}

/// Report a `where` that selects nothing (FR-058-AC-22), or an `unless` that
/// exempts nothing (FR-058-AC-59): a `field` that is
/// neither a property of the `from` archetype's frontmatter schema nor carried
/// by any `from` document, or a `values` entry outside the field's schema
/// `enum` and held by no `from` document. Both comparisons trim and ASCII fold.
/// A field whose schema declares no `enum` leaves `values` unchecked.
fn check_selector_is_live(
    spec: &Spec,
    registry: &Registry,
    relation: &RequiredRelation,
    selector: &WhereSelector,
    role: SelectorRole,
    root: &Path,
    out: &mut Vec<(PathBuf, String, String, String)>,
) {
    let field = selector.field();
    let named = role.named();
    let (dead_field, dead_value) = role.consequences();
    let docs = spec.corpus_by_type(&relation.from);
    let schema = registry
        .archetype(&relation.from)
        .and_then(|a| a.frontmatter_schema.as_ref());
    let carried = docs
        .iter()
        .any(|d| d.frontmatter().is_some_and(|fm| fm.contains_key(field)));
    let mut push = |message: String| {
        out.push((
            root.to_path_buf(),
            String::new(),
            "undeclared-relation-vocabulary".to_string(),
            message,
        ));
    };

    if !carried && !schema.is_some_and(|s| declares_property(s, field)) {
        push(format!(
            "required relation '{}' {named} field '{field}', which is not a property of '{}' \
             frontmatter and no '{}' document carries it, so {dead_field}",
            relation.name, relation.from, relation.from
        ));
        return;
    }

    let Some(members) = schema
        .and_then(|s| enum_at(s, field))
        .filter(|m| !m.is_empty())
    else {
        return;
    };
    let members: BTreeSet<String> = members.iter().map(|m| fold_selector_value(m)).collect();
    let held: BTreeSet<String> = docs
        .iter()
        .filter_map(|d| {
            d.frontmatter()?
                .get(field)?
                .as_str()
                .map(fold_selector_value)
        })
        .collect();
    for entry in selector.values() {
        let folded = fold_selector_value(entry);
        if !members.contains(&folded) && !held.contains(&folded) {
            push(format!(
                "required relation '{}' {named} value '{entry}' for field '{field}', which is \
                 outside the field's declared enum and held by no '{}' document, so that value \
                 {dead_value}",
                relation.name, relation.from
            ));
        }
    }
}

/// Every document of `relation.from` that lacks the declared edge.
fn check_relation(
    spec: &Spec,
    edges: &RelationEdges,
    relation: &RequiredRelation,
    root: &Path,
    model_exclude: &ExcludeSet,
    on: Option<EvaluationDate>,
    out: &mut Vec<(PathBuf, String, String, String)>,
) {
    // Owned, not leaked. The check token is the `<check>` half of a
    // `trace:<check>` severity key and comes from the manifest, so it cannot be
    // a `&'static str` without leaking one per call — and a corpus sweep calls
    // `validate_bundle` once per repository. `BundleFinding::reason` is a
    // `Cow<'static, str>` for exactly this: literals stay borrowed and cost
    // nothing, a declared token is owned.
    let check = relation.check.clone();

    let accepted_targets: BTreeSet<&str> = relation.to.iter().map(String::as_str).collect();

    for Obliged { slot, value } in obliged(spec, edges, relation, root, model_exclude) {
        let doc = spec.doc(slot);
        // The authored value is kept for the finding text (AC-20).
        let selected_value = value.and_then(serde_json::Value::as_str);
        let seen = edges.matches(relation.direction, slot);
        // A listed-verb edge from this document to a resolved target of a kind
        // outside a non-empty `to` never satisfies the relation, and is
        // reported whether or not the relation is otherwise satisfied. Only the
        // obliged document's own outgoing reading names a mismatch: under
        // `incoming` a wrong-kind source simply leaves the relation
        // unsatisfied (FR-085-AC-25). Under `every` a record of another kind
        // is not counted, so it is no mismatch either (FR-058-AC-64).
        if names_kind_mismatch(relation) {
            for found in seen.iter().filter(|m| m.outgoing) {
                let Some(target) = found.counterpart else {
                    continue;
                };
                let actual = spec.doc(target).concept_type().unwrap_or("");
                if accepted_targets.contains(actual) {
                    continue;
                }
                let reading = found.reading;
                // Qualified by the member only when the target lives in another.
                let target_repo = spec.member_identity(spec.member_of(target));
                let reference = match target_repo {
                    Some(repo) if target_repo != spec.member_identity(spec.member_of(slot)) => {
                        format!("{repo}:{}", reading.authored)
                    }
                    _ => reading.authored.clone(),
                };
                out.push((
                    doc.path.clone(),
                    doc.id.clone(),
                    KIND_MISMATCH.to_string(),
                    format!(
                        "'{}' has a '{}' edge to '{reference}' of archetype '{}', outside the \
                         accepted {} — declared by '{}'; the edge does not satisfy the relation",
                        doc.id,
                        reading.verb,
                        if actual.is_empty() {
                            "(untyped)"
                        } else {
                            actual
                        },
                        relation.to.join("/"),
                        relation.name
                    ),
                ));
            }
        }
        if seen_satisfies(spec, relation, &seen, on) {
            continue;
        }
        let selection = selection_note(relation, doc, selected_value);
        if relation.every {
            let failing = failing_counterparts(spec, relation, slot, &seen, on);
            if !failing.is_empty() {
                out.extend(failing.into_iter().map(|failure| {
                    let message = format!("{failure}{selection}");
                    (doc.path.clone(), doc.id.clone(), check.clone(), message)
                }));
                continue;
            }
        }

        let verbs = relation.edges.join("/");
        // Renders the whole noun phrase, article included. The templates below
        // must NOT prepend "any": with `to: []` this is already "any document",
        // and a hardcoded article produced "from any any document" in the first
        // end-to-end run against `spec-objects-safety`.
        let kinds = if relation.to.is_empty() {
            "any document".to_string()
        } else {
            format!("any {}", relation.to.join("/"))
        };
        let mut message = match relation.direction {
            RelationDirection::Outgoing => format!(
                "'{}' has no '{verbs}' edge to {kinds} — declared by '{}'",
                doc.id, relation.name
            ),
            RelationDirection::Incoming => format!(
                "nothing reaches '{}' by '{verbs}' from {kinds} — declared by '{}'",
                doc.id, relation.name
            ),
            RelationDirection::Either => format!(
                "'{}' has no '{verbs}' edge to or from {kinds} — declared by '{}'",
                doc.id, relation.name
            ),
        };
        // A dangling reference never satisfies a relation whose `to` is
        // constrained; name each one as authored so the author can see which
        // target is missing (FR-085).
        let dangling: BTreeSet<&str> = seen
            .iter()
            .filter(|m| m.counterpart.is_none())
            .filter_map(|m| m.reading.reference.as_deref())
            .collect();
        if !dangling.is_empty() {
            let named: Vec<String> = dangling.iter().map(|r| format!("'{r}'")).collect();
            message.push_str(&format!(
                ", dangling reference {} not in the corpus",
                named.join(", ")
            ));
        }
        if let Some(selector) = relation.to_selector.as_ref() {
            let rejected = rejected_by_to_where(spec, relation, &seen);
            message.push_str(&format!(
                ", `{}` of the other end must be {} (`to_where`)",
                selector.field(),
                quoted_values(selector)
            ));
            if !rejected.is_empty() {
                let named: Vec<String> = rejected
                    .iter()
                    .map(|(slot, value)| {
                        format!("'{}' ({})", spec.doc(*slot).id, display_value(*value))
                    })
                    .collect();
                message.push_str(&format!(", rejected: {}", named.join(", ")));
            }
        }
        let excluded = excluded_by_to_require(spec, relation, &seen, on);
        if !excluded.is_empty() {
            let named: Vec<String> = excluded
                .iter()
                .map(|(slot, field, why)| format!("'{}' ({field} {why})", spec.doc(*slot).id))
                .collect();
            message.push_str(&format!(", `to_require` excluded: {}", named.join(", ")));
        }
        message.push_str(&selection);
        out.push((doc.path.clone(), doc.id.clone(), check.clone(), message));
    }
}

/// Whether an obliged document's own edge to a record outside `to` is a kind
/// mismatch: `to` names a kind, the document can be the source, and the
/// relation does not leave records of another kind out of account (`every`).
pub(crate) fn names_kind_mismatch(relation: &RequiredRelation) -> bool {
    !relation.to.is_empty() && relation.direction != RelationDirection::Incoming && !relation.every
}

/// Why a finding is about `doc`: the `where` value that selected it, and the
/// `unless` value that did not exempt it.
fn selection_note(
    relation: &RequiredRelation,
    doc: &LoadedDocument,
    selected_value: Option<&str>,
) -> String {
    let mut note = String::new();
    if let (Some(sel), Some(value)) = (relation.selector.as_ref(), selected_value) {
        note.push_str(&format!(
            ", selected because `{}` is '{value}'",
            sel.field()
        ));
    }
    if let Some(exempt) = relation.unless.as_ref() {
        let value = doc.frontmatter().and_then(|fm| fm.get(exempt.field()));
        note.push_str(&format!(
            ", not exempt: `{}` is {}, not {} (`unless`)",
            exempt.field(),
            display_value(value),
            quoted_values(exempt)
        ));
    }
    note
}

/// The values of a selector as a finding lists them.
fn quoted_values(selector: &WhereSelector) -> String {
    let quoted: Vec<String> = selector.values().iter().map(|v| format!("'{v}'")).collect();
    quoted.join("/")
}

/// One sentence for each counterpart that fails a relation with `every`: the
/// record, the verbs that link it, and the field and value it fails on.
#[implements("FR-058-AC-63")]
fn failing_counterparts(
    spec: &Spec,
    relation: &RequiredRelation,
    slot: usize,
    seen: &[Match<'_>],
    on: Option<EvaluationDate>,
) -> Vec<String> {
    let sentence = |other: usize, field: &str, why: String| {
        let verbs: BTreeSet<&str> = seen
            .iter()
            .filter(|m| m.counterpart == Some(other))
            .map(|m| m.reading.verb.as_str())
            .collect();
        let repo = spec.member_identity(spec.member_of(other));
        let name = match repo {
            Some(repo) if repo_differs(spec, slot, other) => {
                format!("{repo}:{}", artifact_key(spec.doc(other)))
            }
            _ => artifact_key(spec.doc(other)),
        };
        format!(
            "'{}' is linked by '{}' to '{name}', whose `{field}` {why} — '{}' asks it of every \
             such record",
            spec.doc(slot).id,
            verbs.into_iter().collect::<Vec<_>>().join("/"),
            relation.name
        )
    };
    let selected = relation.to_selector.as_ref().map(|selector| {
        rejected_by_to_where(spec, relation, seen)
            .into_iter()
            .map(|(other, value)| {
                let why = format!(
                    "is {}, not {} (`to_where`)",
                    display_value(value),
                    quoted_values(selector)
                );
                sentence(other, selector.field(), why)
            })
            .collect::<Vec<_>>()
    });
    let required = excluded_by_to_require(spec, relation, seen, on)
        .into_iter()
        .map(|(other, field, why)| sentence(other, &field, format!("fails `to_require` ({why})")));
    selected.into_iter().flatten().chain(required).collect()
}

/// Whether two documents are in members of different identity.
fn repo_differs(spec: &Spec, one: usize, other: usize) -> bool {
    spec.member_identity(spec.member_of(one)) != spec.member_identity(spec.member_of(other))
}

/// A selector-field value for a finding: the string as authored, `absent`, or
/// the JSON text of a non-string.
pub(crate) fn display_value(value: Option<&serde_json::Value>) -> String {
    match value {
        None => "absent".to_string(),
        Some(serde_json::Value::String(text)) => format!("'{text}'"),
        Some(other) => other.to_string(),
    }
}

/// A document a relation obliges, with the `where` value that selected it.
pub(crate) struct Obliged<'a> {
    /// Corpus slot of the obliged document.
    pub(crate) slot: usize,
    /// The selector field's value as authored; `None` when the relation has no
    /// `where`.
    pub(crate) value: Option<&'a serde_json::Value>,
}

/// The documents `relation` obliges in the view `spec` sees: the `from` kind,
/// then `where`, then `unless`, then `when_any`, then `exclude`, in id order. Shared by the
/// finding check, the relation report and the assurance projection so all
/// three select the same population.
pub(crate) fn obliged<'a>(
    spec: &'a Spec,
    edges: &RelationEdges,
    relation: &RequiredRelation,
    root: &Path,
    model_exclude: &ExcludeSet,
) -> Vec<Obliged<'a>> {
    let exclude = ExcludeSet::compile_validated(&relation.exclude);
    let selector = relation.selector.as_ref();
    let mut out = Vec::new();
    for slot in spec.by_type_slots(&relation.from) {
        let doc = spec.doc(slot);
        let value = match selector {
            Some(sel) => match doc.frontmatter().and_then(|fm| fm.get(sel.field())) {
                Some(value) if sel.selects(value) => Some(value),
                _ => continue,
            },
            None => None,
        };
        if relation
            .unless
            .as_ref()
            .is_some_and(|exempt| holds_selected(doc, exempt))
        {
            continue;
        }
        if !relation.when_any.is_empty() && !edges.holds_condition(slot) {
            continue;
        }
        if exclude.excludes(root, &doc.path) || model_exclude.excludes(root, &doc.path) {
            continue;
        }
        if doc.id.is_empty() {
            continue; // nothing to key an edge on
        }
        out.push(Obliged { slot, value });
    }
    out
}

/// Whether the document at `slot` satisfies `relation`. The one
/// definition of satisfaction: the finding and the report `state` both read it.
pub(crate) fn is_satisfied(
    spec: &Spec,
    edges: &RelationEdges,
    relation: &RequiredRelation,
    slot: usize,
    on: Option<EvaluationDate>,
) -> bool {
    seen_satisfies(spec, relation, &edges.matches(relation.direction, slot), on)
}

/// Whether the readings seen at a document satisfy the relation: one of them is
/// an accepted counterpart and, under `every`, no counterpart of an accepted
/// kind fails.
#[implements("FR-058-AC-63", "FR-058-AC-64", "FR-058-AC-65")]
fn seen_satisfies(
    spec: &Spec,
    relation: &RequiredRelation,
    seen: &[Match<'_>],
    on: Option<EvaluationDate>,
) -> bool {
    let accepted_targets: BTreeSet<&str> = relation.to.iter().map(String::as_str).collect();
    let passes = |m: &Match<'_>| {
        target_is_selected(spec, m.counterpart, relation.to_selector.as_ref())
            && passes_to_require(spec, m.counterpart, relation, on)
    };
    let mut counted = seen
        .iter()
        .filter(|m| target_is_accepted(spec, m.counterpart, &accepted_targets));
    if relation.every {
        // The kind of a record that is not loaded is not known.
        let mut loaded = counted.filter(|m| m.counterpart.is_some()).peekable();
        return loaded.peek().is_some() && loaded.all(passes);
    }
    counted.any(passes)
}

/// Whether the counterpart at `slot` passes every `to_require` test
/// (FR-105). With none every counterpart does; a dangling edge has no
/// frontmatter and never does.
#[implements("FR-105-AC-1", "FR-105-AC-5", "FR-105-AC-10")]
pub(crate) fn passes_to_require(
    spec: &Spec,
    slot: Option<usize>,
    relation: &RequiredRelation,
    on: Option<EvaluationDate>,
) -> bool {
    if relation.to_require.is_empty() {
        return true;
    }
    slot.is_some_and(|slot| {
        first_exclusion(&relation.to_require, spec.doc(slot).frontmatter(), on).is_none()
    })
}

/// The counterparts of an accepted kind, selected by `to_where`, that a
/// `to_require` test excludes, with the test's field and the reason, by repo
/// then id (FR-105).
pub(crate) fn excluded_by_to_require(
    spec: &Spec,
    relation: &RequiredRelation,
    seen: &[Match<'_>],
    on: Option<EvaluationDate>,
) -> Vec<(usize, String, Exclusion)> {
    if relation.to_require.is_empty() {
        return Vec::new();
    }
    let accepted: BTreeSet<&str> = relation.to.iter().map(String::as_str).collect();
    let mut slots: Vec<usize> = seen
        .iter()
        .filter_map(|m| m.counterpart)
        .filter(|&slot| target_is_accepted(spec, Some(slot), &accepted))
        .filter(|&slot| target_is_selected(spec, Some(slot), relation.to_selector.as_ref()))
        .collect();
    sort_by_repo_then_id(spec, &mut slots);
    slots
        .into_iter()
        .filter_map(|slot| {
            first_exclusion(&relation.to_require, spec.doc(slot).frontmatter(), on)
                .map(|(test, why)| (slot, test.field().to_string(), why))
        })
        .collect()
}

/// Sort counterpart slots by repo then id, each once.
fn sort_by_repo_then_id(spec: &Spec, slots: &mut Vec<usize>) {
    slots.sort_by(|&a, &b| {
        let key = |slot: usize| {
            (
                spec.member_identity(spec.member_of(slot)),
                &spec.doc(slot).id,
            )
        };
        key(a).cmp(&key(b))
    });
    slots.dedup();
}

/// Whether the document at the other end of an edge is an accepted kind.
///
/// A **dangling** edge (`slot` is `None`) cannot satisfy a relation whose
/// targets are constrained: its target is not in the corpus, so nothing can say
/// what archetype it is, and accepting it would let a typo satisfy the
/// requirement it broke. With no declared targets the verb alone is the
/// contract, and a cross-repo edge counts — which is the reading a module gets
/// by declaring `to: []` deliberately.
fn target_is_accepted(spec: &Spec, slot: Option<usize>, accepted: &BTreeSet<&str>) -> bool {
    if accepted.is_empty() {
        return true;
    }
    slot.and_then(|slot| spec.doc(slot).concept_type())
        .is_some_and(|ty| accepted.contains(ty))
}

/// Whether `document` is selected by a `to_where` (FR-058-AC-49) or exempted by
/// an `unless` (FR-058-AC-57): its frontmatter field holds one of the selector's
/// values. The one definition the finding check, the report and the assurance
/// projection share.
#[implements("FR-058-AC-49", "FR-058-AC-57")]
pub(crate) fn holds_selected(document: &LoadedDocument, selector: &WhereSelector) -> bool {
    document
        .frontmatter()
        .and_then(|fm| fm.get(selector.field()))
        .is_some_and(|value| selector.selects(value))
}

/// Whether the counterpart at `slot` passes the relation's `to_where`. With
/// no `to_where` every counterpart does; a dangling edge has no frontmatter and
/// does not.
fn target_is_selected(spec: &Spec, slot: Option<usize>, selector: Option<&WhereSelector>) -> bool {
    let Some(selector) = selector else {
        return true;
    };
    slot.is_some_and(|slot| holds_selected(spec.doc(slot), selector))
}

/// The counterparts of an accepted kind that `to_where` rejects, with their
/// value of the selector field as authored (`None` when absent), by repo then id.
pub(crate) fn rejected_by_to_where<'a>(
    spec: &'a Spec,
    relation: &RequiredRelation,
    seen: &[Match<'_>],
) -> Vec<(usize, Option<&'a serde_json::Value>)> {
    let Some(selector) = relation.to_selector.as_ref() else {
        return Vec::new();
    };
    let accepted: BTreeSet<&str> = relation.to.iter().map(String::as_str).collect();
    let mut slots: Vec<usize> = seen
        .iter()
        .filter_map(|m| m.counterpart)
        .filter(|&slot| target_is_accepted(spec, Some(slot), &accepted))
        .filter(|&slot| !holds_selected(spec.doc(slot), selector))
        .collect();
    sort_by_repo_then_id(spec, &mut slots);
    slots
        .into_iter()
        .map(|slot| {
            let value = spec
                .doc(slot)
                .frontmatter()
                .and_then(|fm| fm.get(selector.field()));
            (slot, value)
        })
        .collect()
}

/// Report every cycle reachable over one declared verb.
///
/// A requirement that transitively refines itself states nothing, and no
/// per-document check can see it — the defect is a property of the graph. Each
/// cycle is reported **once**, keyed on its lexicographically smallest member,
/// so a three-node cycle is one finding rather than three.
#[implements("FR-058-AC-53")]
fn check_acyclic(
    spec: &Spec,
    rows: &[Edge],
    verb: &str,
    out: &mut Vec<(PathBuf, String, String, String)>,
) {
    let check = format!("cyclic-{verb}");

    // Adjacency over the declared verb only, resolved edges only — a dangling
    // edge leaves the corpus and cannot close a cycle inside it. Frontmatter
    // edges and the edges stated in bodies over the verb are one graph, so a
    // hierarchy authored in either form, or in both, is checked. Nodes are
    // labelled by id, qualified by repository once a corpus has several
    // members, and the cycle search reads the corpus-wide edge set so a cycle
    // through two repositories is found.
    let label = |slot: usize| -> String {
        let id = &spec.doc(slot).id;
        match spec.member_identity(spec.member_of(slot)) {
            Some(repo) if spec.member_count() > 1 => format!("{repo}:{id}"),
            _ => id.clone(),
        }
    };
    let mut slots: BTreeMap<String, usize> = BTreeMap::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let resolved = spec.corpus_edges().iter().chain(rows).filter_map(|edge| {
        let target = edge.target_slot.filter(|_| edge.edge_type == verb)?;
        Some((edge.source_slot, target))
    });
    for (source, target) in resolved {
        let (from, to) = (label(source), label(target));
        slots.insert(from.clone(), source);
        slots.insert(to.clone(), target);
        pairs.push((from, to));
    }
    let mut adjacency: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (from, to) in &pairs {
        adjacency.entry(from).or_default().insert(to);
    }

    let mut reported: BTreeSet<String> = BTreeSet::new();
    for start in adjacency.keys().copied() {
        let Some(cycle) = shortest_cycle_through(start, &adjacency) else {
            continue;
        };
        // Key on the smallest member so every rotation of one cycle collapses.
        let Some(key) = cycle.iter().min() else {
            continue;
        };
        if !reported.insert((*key).to_string()) {
            continue;
        }
        let Some(&slot) = slots.get(*key) else {
            continue;
        };
        // Every member view sees the whole cycle; the one holding its key
        // reports it.
        if spec
            .scope
            .is_some_and(|member| spec.member_of(slot) != member)
        {
            continue;
        }
        let doc = spec.doc(slot);
        let mut path = cycle.clone();
        path.push(cycle[0]);
        out.push((
            doc.path.clone(),
            (*key).to_string(),
            check.clone(),
            format!(
                "'{verb}' edges form a cycle: {} — a requirement that transitively \
                 {verb}s itself states nothing",
                path.join(" → ")
            ),
        ));
    }
}

/// The shortest cycle containing `start`, as ids in traversal order, or `None`.
///
/// Breadth-first from `start` back to `start`, so the reported path is the
/// smallest one a reader has to check rather than whichever a depth-first walk
/// happened to find. Bounded by the node count, so a dense graph cannot spin.
fn shortest_cycle_through<'a>(
    start: &'a str,
    adjacency: &BTreeMap<&'a str, BTreeSet<&'a str>>,
) -> Option<Vec<&'a str>> {
    let mut previous: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue: std::collections::VecDeque<&str> = std::collections::VecDeque::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    queue.push_back(start);
    seen.insert(start);

    while let Some(node) = queue.pop_front() {
        for next in adjacency.get(node).into_iter().flatten().copied() {
            if next == start {
                // Walk `previous` back from `node` to `start`.
                let mut path = vec![node];
                let mut cursor = node;
                while let Some(prev) = previous.get(cursor).copied() {
                    path.push(prev);
                    cursor = prev;
                }
                path.reverse();
                return Some(path);
            }
            if seen.insert(next) {
                previous.insert(next, node);
                queue.push_back(next);
            }
        }
    }
    None
}
