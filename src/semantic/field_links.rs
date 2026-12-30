//! The links of one field (FR-075 CR-002): a column of the typed
//! `## Properties` table whose header names a verb of the object type's
//! `allowed_links`, each cell a list of the artifacts the field links to.
//!
//! Nothing here is engine knowledge: the verb of a column comes from the
//! object type, and so do the targets it admits.

use ix_trace_rs::implements;

use super::clauses::SourceLocus;
use super::context::SemanticContext;
use super::contract::SemanticSeverity;
use super::model::FieldLinkDecl;
use super::properties::{is_typed_prefix, strip_ticks, PROPERTIES_SECTION, TYPED_HEADER};
use super::relations::{bundle_package, RelationVocabulary};
use super::scan::{blocks_in, level2_sections, lines, Block};
use super::target::{is_id_segment, resolve_target, OwnArtifact, OwnDeclaration, Target};
use super::{ResolvedReference, SemanticDiagnostic};
use crate::ix_ref::IxRef;

/// The `semantic.mappings` token that declares link columns.
pub const FIELD_LINKS_TOKEN: &str = "field-links";

/// Whether `mappings` declares link columns.
pub(crate) fn declares_field_links(mappings: &[String]) -> bool {
    mappings.iter().any(|mapping| mapping == FIELD_LINKS_TOKEN)
}

/// The verb a column `header` spells: lower case, `_` for a space.
fn spelled_verb(header: &str) -> String {
    strip_ticks(header).to_ascii_lowercase().replace(' ', "_")
}

/// The verb a link column with `header` states, when the object type of
/// `vocabulary` allows it.
pub(crate) fn allowed_verb(header: &str, vocabulary: &RelationVocabulary) -> Option<String> {
    let verb = spelled_verb(header);
    vocabulary.is_field_link(&verb).then_some(verb)
}

/// The verb of a column `header` under `ctx`; `None` when it is no link
/// column. Without a vocabulary every header with the form of a verb is one,
/// since nothing can tell which verbs the type allows.
#[implements("FR-075-AC-33", "FR-075-AC-34")]
pub(crate) fn link_verb(header: &str, ctx: &SemanticContext) -> Option<String> {
    if !declares_field_links(&ctx.module.mappings) {
        return None;
    }
    match ctx.relation_vocabulary.as_ref() {
        Some(vocabulary) => allowed_verb(header, vocabulary),
        None => {
            let verb = spelled_verb(header);
            let is_verb = verb.starts_with(|c: char| c.is_ascii_lowercase())
                && verb
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            is_verb.then_some(verb)
        }
    }
}

/// The items of a link cell.
pub(crate) fn cell_items(cell: &str) -> impl Iterator<Item = &str> {
    let listed = !cell.trim().is_empty();
    cell.split(',').filter(move |_| listed).map(strip_ticks)
}

/// One item of a link column.
pub(crate) struct StatedLink {
    /// The name in the row's `Field` cell.
    pub(crate) field: String,
    /// The verb of the column.
    pub(crate) verb: String,
    /// The item as authored.
    pub(crate) item: String,
}

/// Every item the link columns of `raw` state, in row and column order. Read
/// from the one table [`super::extract_fields`] reads: a table under another
/// heading, or one of two, states nothing.
#[implements("FR-058-AC-56", "FR-096-AC-30")]
pub(crate) fn stated_links(raw: &str, vocabulary: &RelationVocabulary) -> Vec<StatedLink> {
    let lines = lines(raw);
    let sections = level2_sections(&lines, PROPERTIES_SECTION);
    let [(start, end)] = sections[..] else {
        return Vec::new();
    };
    let blocks = blocks_in(&lines, start + 1, end);
    let mut tables = blocks.iter().filter_map(|block| match block {
        Block::Table(table) if is_typed_prefix(&table.headers) => Some(table),
        _ => None,
    });
    let (Some(table), None) = (tables.next(), tables.next()) else {
        return Vec::new();
    };
    let columns: Vec<(usize, String)> = table
        .headers
        .iter()
        .enumerate()
        .skip(TYPED_HEADER.len())
        .filter_map(|(index, header)| Some((index, allowed_verb(header, vocabulary)?)))
        .collect();
    let mut links = Vec::new();
    for (_, cells) in &table.rows {
        for (index, verb) in &columns {
            let cell = cells.get(*index).map_or("", String::as_str);
            let items = cell_items(cell).filter(|item| !item.is_empty());
            links.extend(items.map(|item| StatedLink {
                field: strip_ticks(cells.first().map_or("", String::as_str)).to_string(),
                verb: verb.clone(),
                item: item.to_string(),
            }));
        }
    }
    links
}

/// Why link cells cannot be read at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unreadable {
    NoVocabulary,
    NoPackage,
}

impl Unreadable {
    fn reason(self) -> &'static str {
        match self {
            Self::NoVocabulary => "no-relation-vocabulary",
            Self::NoPackage => "no-bundle-package",
        }
    }

    fn supplies_no(self) -> &'static str {
        match self {
            Self::NoVocabulary => "relation vocabulary (edge_types, roles, allowed_links)",
            Self::NoPackage => "bundle package",
        }
    }
}

/// What the link columns of one table read.
#[derive(Debug, Default)]
pub(crate) struct LinksRead {
    /// Row errors, and the advisories that hold when no row errs.
    pub(crate) errors: Vec<SemanticDiagnostic>,
    pub(crate) advisories: Vec<SemanticDiagnostic>,
    pub(crate) resolved_references: Vec<ResolvedReference>,
    /// The reason no link cell could be read, when a cell holds an item.
    pub(crate) unavailable: Option<&'static str>,
}

/// Reads the link cells of one typed table.
pub(crate) struct LinkReader<'a> {
    ctx: &'a SemanticContext,
    scope: Result<(&'a RelationVocabulary, &'a str), Unreadable>,
    own: OwnDeclaration,
    /// The span of the table's header.
    header: SourceLocus,
    pub(crate) read: LinksRead,
}

impl<'a> LinkReader<'a> {
    pub(crate) fn new(raw: &str, ctx: &'a SemanticContext, header: SourceLocus) -> Self {
        let scope = ctx
            .relation_vocabulary
            .as_ref()
            .ok_or(Unreadable::NoVocabulary)
            .and_then(|vocabulary| {
                bundle_package(ctx)
                    .map(|package| (vocabulary, package))
                    .ok_or(Unreadable::NoPackage)
            });
        Self {
            ctx,
            scope,
            own: OwnDeclaration::from_raw(raw),
            header,
            read: LinksRead::default(),
        }
    }

    /// The links the `cells` of the row of `field` at `span` state, in column order.
    #[implements("FR-075-AC-33", "FR-075-AC-35", "FR-075-AC-36")]
    pub(crate) fn row(
        &mut self,
        field: &str,
        cells: &[(String, String)],
        span: &SourceLocus,
    ) -> Vec<FieldLinkDecl> {
        let mut links = Vec::new();
        let mut unchecked = false;
        for (verb, cell) in cells {
            if cell_items(cell).next().is_none() {
                continue;
            }
            let (vocabulary, package) = match self.scope {
                Ok(scope) => scope,
                Err(why) => {
                    self.unreadable(why);
                    continue;
                }
            };
            let mut targets: Vec<String> = Vec::new();
            for item in cell_items(cell) {
                match self.resolve(vocabulary, package, verb, item, span) {
                    // Held in the declared spelling of the package, so one
                    // target is one identity.
                    Ok((identity, checked)) if !targets.contains(&identity) => {
                        unchecked |= !checked;
                        targets.push(identity);
                    }
                    Ok((identity, _)) => self.error(
                        "semantic.duplicate-model-entry",
                        "repeated-reference",
                        span,
                        &format!("`{verb}` of field {field} names {identity} twice"),
                    ),
                    Err(refusal) => self.error(
                        refusal.code,
                        refusal.reason,
                        span,
                        &format!("`{verb}` of field {field}: {}", refusal.detail),
                    ),
                }
            }
            links.push(FieldLinkDecl {
                verb: verb.clone(),
                targets,
            });
        }
        if unchecked {
            self.read.advisories.push(self.diagnostic(
                SemanticSeverity::Advisory,
                "semantic.unresolved-target",
                "no-bundle-index",
                span,
                &format!(
                    "the links of field {field} are not checked against the bundle: this surface supplies no bundle index"
                ),
            ));
        }
        links
    }

    /// The identity `item` names, and whether the bundle holds it.
    fn resolve(
        &mut self,
        vocabulary: &RelationVocabulary,
        package: &str,
        verb: &str,
        item: &str,
        span: &SourceLocus,
    ) -> Result<(String, bool), Refusal> {
        if item.is_empty() {
            return Err(Refusal {
                code: "semantic.invalid-model-cell",
                reason: "empty-item",
                detail: "the cell holds an empty item".to_string(),
            });
        }
        let own = OwnArtifact {
            id: self.own.id.as_deref(),
            object: self.own.object.as_deref(),
            operations: &[],
        };
        let target = resolve_target(self.ctx, package, &own, item, is_id_segment).map_err(|_| {
            Refusal {
                code: "semantic.unknown-reference",
                reason: "target-not-id",
                detail: format!(
                    "{item:?} is not an artifact id of the bundle, an `ix://<org>/<repo>/<id>` identity of one, or an identity in an imported package"
                ),
            }
        })?;
        let (object, checked) = match &target {
            Target::Bundle { object, .. } => (*object, true),
            Target::Imported {
                object, indexed, ..
            } => (*object, *indexed),
            Target::Unchecked { .. } => (None, false),
        };
        let admitted = vocabulary
            .allowed_targets(verb)
            .is_some_and(|tokens| tokens.iter().any(|t| vocabulary.satisfies(t, object)));
        if checked && !admitted {
            return Err(Refusal {
                code: "semantic.reference-kind-mismatch",
                reason: "target-not-allowed",
                detail: format!(
                    "{item} (object type {}) satisfies no allowed_links token of the verb",
                    object.unwrap_or("<none>")
                ),
            });
        }
        let unindexed_import = matches!(target, Target::Imported { indexed: false, .. });
        let identity = self.declared_spelling(target.identity());
        if let Target::Imported {
            indexed: true,
            source_span: Some(target_span),
            ..
        } = &target
        {
            self.read.resolved_references.push(ResolvedReference {
                identity: identity.clone(),
                reference_span: span.clone(),
                target_span: target_span.clone(),
            });
        }
        // An imported package without an inventory is a stated, unchecked
        // identity and takes no advisory (FR-076).
        Ok((identity, checked || unindexed_import))
    }

    /// `identity` with its package spelled as the artifact inventory spells it:
    /// packages compare ASCII case-insensitively (FR-076-AC-23).
    fn declared_spelling(&self, identity: &str) -> String {
        IxRef::parse(identity)
            .and_then(|parsed| {
                let artifacts = &self.ctx.bundle.imported_artifacts;
                let declared = artifacts
                    .iter()
                    .find(|artifact| artifact.package.eq_ignore_ascii_case(parsed.package()))?;
                Some(format!("ix://{}/{}", declared.package, parsed.path()))
            })
            .unwrap_or_else(|| identity.to_string())
    }

    fn unreadable(&mut self, why: Unreadable) {
        if self.read.unavailable.is_some() {
            return;
        }
        self.read.unavailable = Some(why.reason());
        let header = self.header.clone();
        self.read.advisories.push(self.diagnostic(
            SemanticSeverity::Advisory,
            "semantic.unresolved-target",
            why.reason(),
            &header,
            &format!(
                "the link columns are not read: this surface supplies no {}",
                why.supplies_no()
            ),
        ));
    }

    fn error(&mut self, code: &str, reason: &str, span: &SourceLocus, detail: &str) {
        let diagnostic = self.diagnostic(SemanticSeverity::Error, code, reason, span, detail);
        self.read.errors.push(diagnostic);
    }

    fn diagnostic(
        &self,
        severity: SemanticSeverity,
        code: &str,
        reason: &str,
        span: &SourceLocus,
        detail: &str,
    ) -> SemanticDiagnostic {
        let line = span.start_line;
        let mut diagnostic = SemanticDiagnostic::new(
            code,
            severity,
            line,
            format!(
                "artifact {} declares {FIELD_LINKS_TOKEN} in Properties at line {line}: {detail}",
                self.ctx.path
            ),
        )
        .with_reason(reason);
        diagnostic.section = Some(PROPERTIES_SECTION.to_string());
        diagnostic.source_span = Some(span.clone());
        diagnostic
    }
}

/// Why one item of a link cell is refused.
struct Refusal {
    code: &'static str,
    reason: &'static str,
    detail: String,
}
