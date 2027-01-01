//! Filesystem-first archetype loader (FR-013, Task 005).
//!
//! Walks each resolved search-path entry one level deep, looking for
//! module roots (sub-directories containing a `manifest.yaml`). For
//! each module, parses the manifest and compiles every declared
//! archetype (schema only — render/templating is removed) into a
//! [`CompiledArchetype`] that the
//! [`Registry`](crate::registry::Registry) then exposes to
//! validate/extract consumers.
//!
//! Failures don't abort the load: per-archetype errors are aggregated
//! into [`QuireError::ArchetypeLoadError`], the rest of the registry
//! loads normally, and consumers decide whether to treat the failures
//! as fatal (`load_strict`, FR-014).

pub mod compile;
mod declarations;
pub(crate) mod flow_rules;
mod kept;
pub mod manifest;
pub(crate) mod module_files;
pub mod paths;
mod record_validation;
pub(crate) mod vocabulary_refs;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use ix_trace_rs::implements;
use serde_json::Value;

#[cfg(test)]
pub(crate) static HOME_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

use crate::diagnostic::Diagnostic;
use crate::error::{ArchetypeLoadFailure, QuireError};
use crate::evidence_kinds::EvidenceUser;
use crate::loader::compile::{
    compile_schema, compile_schema_recording, failure, parse_schema, CompiledArchetype, FileRefs,
    RetrievedDocuments,
};
use crate::loader::manifest::{load_manifest_with_origins, Archetype, Manifest, ManifestOrigins};
use crate::loader::paths::{
    default_module_root, module_path_env, resolve_search_paths, PathDiagnostic,
};
use crate::semantic::resolver::compile_with_settings;
use crate::vocab::{EdgeTypeDef, LexiconTermDef, RoleDef};

/// A declared-import `$ref` and the object type whose `data_schema` carries
/// it (FR-069 import checks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleImportRef {
    /// The manifest section holding the object type.
    pub section: String,
    /// The object type whose `data_schema` reaches the `$ref`.
    pub object_type: String,
    pub reference: crate::semantic::resolver::ImportRef,
}

/// What a load failure names in place of an archetype for a set file.
const CLAUSE_SET_LABEL: &str = "<clause-set>";
const CROSSWALK_SET_LABEL: &str = "<crosswalk-set>";

/// Module-level entry produced by [`load_modules`].
#[derive(Debug, Clone)]
pub struct LoadedModule {
    pub name: String,
    pub root: PathBuf,
    pub version: Option<String>,
    pub archetypes: Vec<Arc<CompiledArchetype>>,
    /// The loaded `semantic` block, when the manifest carries one (FR-069).
    pub semantic: Option<crate::semantic::SemanticModule>,
    /// Declared-import `$ref`s of the module's own data schemas (FR-069).
    pub import_refs: Vec<ModuleImportRef>,
    /// Validated, immutable clause sets contributed by this module.
    pub clause_sets: Vec<Arc<crate::clauses::ClauseSet>>,
    /// Validated, immutable crosswalk sets contributed by this module (FR-101).
    pub crosswalk_sets: Vec<Arc<crate::clauses::CrosswalkSet>>,
    /// Advisory lint rules declared by the module (FR-036).
    pub lint_rules: Vec<crate::lint::LintRule>,
    /// Edge-type registry contributed by this module (FR-040).
    pub edge_types: BTreeMap<String, EdgeTypeDef>,
    /// Role registry contributed by this module (FR-040).
    pub roles: BTreeMap<String, RoleDef>,
    /// Concrete-term lexicon contributed by this module (FR-043).
    pub lexicon: BTreeMap<String, LexiconTermDef>,
    /// Per-check grammar severity registry contributed by this module
    /// (FR-048).
    pub grammar_severity: BTreeMap<String, crate::grammar::GrammarSeverityLevel>,
    /// Observable-result verb registry contributed by this module (FR-047).
    pub observable_verbs: BTreeMap<String, crate::vocab::ObservableVerbDef>,
    /// Vacuous-predicate registry contributed by this module (FR-047, CR-014).
    pub vacuous_predicates: BTreeMap<String, crate::vocab::VacuousPredicateDef>,
    /// Property-idiom registry contributed by this module (FR-052).
    pub property_idioms: BTreeMap<String, crate::vocab::PropertyIdiomDef>,
    /// Verification-method catalog contributed by this module (FR-054).
    pub verification_catalog: BTreeMap<String, crate::vocab::VerificationMethodDef>,
    /// Evidence kinds (FR-106).
    pub evidence_kinds: BTreeMap<String, crate::evidence_kinds::EvidenceKindDef>,
    /// Ambiguity lexicon contributed by this module (FR-056).
    pub ambiguity_terms: BTreeMap<String, crate::vocab::AmbiguityTermDef>,
    /// Named advisory language profiles contributed by this module (FR-074).
    pub plain_language_profiles: BTreeMap<String, crate::plain_language::PlainLanguageProfile>,
    /// Traceability model contributed by this module (FR-050).
    pub traceability: crate::traceability::TraceabilityModel,
    /// Source origins retained separately from the serializable declaration
    /// values.
    pub(crate) origins: ManifestOrigins,
}

/// Outcome of a full load pass.
#[derive(Debug, Clone)]
pub struct LoadOutcome {
    pub modules: Vec<LoadedModule>,
    pub failures: Vec<ArchetypeLoadFailure>,
    pub diagnostics: Vec<Diagnostic>,
    pub path_diagnostics: Vec<PathDiagnostic>,
    /// One fatal error per module whose `manifest.yaml` exists but does not
    /// parse (for example a key from a newer engine). Every `Registry`
    /// constructor refuses to build while this is non-empty, so a
    /// version-skewed module can never degrade into an empty model.
    pub manifest_errors: Vec<ManifestFailure>,
}

/// A module whose `manifest.yaml` could not be loaded, in caller-facing form:
/// the message names the module, its declared version and the parse error.
#[derive(Debug, Clone)]
pub struct ManifestFailure {
    pub path: PathBuf,
    pub message: String,
}

/// A manifest that could not be loaded: the per-module failure record plus
/// the `version` read from the same bytes, so the error can name it.
pub(crate) struct ManifestLoadFailure {
    failure: Box<ArchetypeLoadFailure>,
    version: Option<String>,
}

impl ManifestLoadFailure {
    fn into_error(self) -> (ArchetypeLoadFailure, ManifestFailure) {
        let version = self.version.as_deref().unwrap_or("<undeclared>");
        let error = ManifestFailure {
            path: self.failure.path.clone(),
            message: format!(
                "module `{}` version {version}: {}",
                self.failure.module, self.failure.reason
            ),
        };
        (*self.failure, error)
    }
}

/// The refusal for an archetype that authored one of its object-typed keys as
/// an explicit `null` (PLAT-1484): `semantic.invalid-value` at
/// `<section>[<type>].<key>`, naming the archetype.
fn null_key_failure(
    module: &str,
    path: PathBuf,
    a: &Archetype,
    section: &str,
) -> Option<ArchetypeLoadFailure> {
    let key = a.null_key?;
    let reason = crate::semantic::SemanticFailure::error(
        "semantic.invalid-value",
        format!("{section}[{}].{key}", a.name),
        format!(
            "archetype `{}` declares {key} as null; give a value, or omit the key",
            a.name
        ),
    )
    .reason();
    Some(crate::loader::compile::failure(
        module, &a.name, path, reason,
    ))
}

/// Caller-facing reason for a retired manifest field (no
/// backward-compatibility layer — ADR 0003 / FR-031, render removed).
fn retired_field_reason(field: &str) -> String {
    match field {
        "template_ref" => "retired field `template_ref` is not supported; the render/templating \
             feature is removed (no backward-compatibility layer)"
            .to_string(),
        other => format!(
            "retired field `{other}` is not supported; move its intent into `body_extraction` \
             asserts (FR-033)"
        ),
    }
}

/// Load every module reachable from `explicit` (or
/// `IX_FILAMENT_MODULES_PATH` / `IX_SCHEMA_PATH` / `~/.ix/filament/modules`
/// when `explicit` is empty).
pub fn load_modules(explicit: &[&Path]) -> LoadOutcome {
    let env_value = module_path_env(
        std::env::var_os("IX_FILAMENT_MODULES_PATH"),
        std::env::var_os("IX_SCHEMA_PATH"),
    );
    let path_diagnostics = resolve_search_paths(explicit, env_value);

    let mut modules: Vec<LoadedModule> = Vec::new();
    let mut failures: Vec<ArchetypeLoadFailure> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut manifest_errors: Vec<ManifestFailure> = Vec::new();

    // Surface path-resolution problems as diagnostics too (they were
    // previously only accessible via Registry::path_diagnostics; both
    // channels now carry the information for consumer ergonomics).
    for diag in &path_diagnostics {
        match diag {
            PathDiagnostic::Missing(p) => {
                diagnostics.push(Diagnostic::SearchPathMissing { path: p.clone() })
            }
            PathDiagnostic::NotADirectory(p) => {
                diagnostics.push(Diagnostic::SearchPathNotADirectory { path: p.clone() })
            }
            PathDiagnostic::Unreadable { path, reason } => {
                diagnostics.push(Diagnostic::SearchPathUnreadable {
                    path: path.clone(),
                    reason: reason.clone(),
                })
            }
            PathDiagnostic::Ok(_) => {}
        }
    }

    let mut visited: Vec<PathBuf> = Vec::new();
    let mut found: Vec<Found> = Vec::new();
    for diag in &path_diagnostics {
        if let PathDiagnostic::Ok(root) = diag {
            walk_search_root(root, &mut found, &mut visited);
        }
    }
    // Every module is known before the first is read: one may name a schema of
    // another, whatever their order.
    let installed: Vec<PathBuf> = found
        .iter()
        .filter_map(|found| match found {
            Found::Module(root) => Some(root.clone()),
            Found::Loop(_) | Found::Unlisted(_) => None,
        })
        .collect();
    for found in found {
        let root = match found {
            Found::Module(root) => root,
            Found::Loop(path) => {
                diagnostics.push(Diagnostic::SymlinkLoop { path });
                continue;
            }
            Found::Unlisted(error) => {
                manifest_errors.push(error);
                continue;
            }
        };
        match load_one_module(&root, &installed, &mut diagnostics) {
            Ok((module, mut per_module_failures)) => {
                failures.append(&mut per_module_failures);
                modules.push(module);
            }
            Err(fail) => {
                let (failure, error) = fail.into_error();
                failures.push(failure);
                manifest_errors.push(error);
            }
        }
    }

    LoadOutcome {
        modules,
        failures,
        diagnostics,
        path_diagnostics,
        manifest_errors,
    }
}

/// Load a single module directory.
///
/// `module_root` MUST contain `manifest.yaml` directly. Unlike
/// [`load_modules`], this does NOT walk siblings under
/// `module_root.parent()` and does NOT promote to a sibling-search-root
/// — only the named directory is considered a module.
///
/// If `manifest.yaml` is absent, the returned `LoadOutcome` has zero
/// modules and a single failure listing the missing manifest path.
pub fn load_single_module(module_root: &Path) -> LoadOutcome {
    load_named_module(module_root, &[])
}

/// [`load_single_module`] for one module of a load that reads the modules at the
/// canonical roots `installed`.
#[implements("FR-013-AC-32", "FR-013-AC-33")]
fn load_named_module(module_root: &Path, installed: &[PathBuf]) -> LoadOutcome {
    let mut modules: Vec<LoadedModule> = Vec::new();
    let mut failures: Vec<ArchetypeLoadFailure> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut manifest_errors: Vec<ManifestFailure> = Vec::new();

    let canonical = match std::fs::canonicalize(module_root) {
        Ok(p) => p,
        Err(e) => {
            failures.push(ArchetypeLoadFailure {
                declaration: None,
                module: module_root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("<unknown>")
                    .to_string(),
                archetype: "<manifest>".to_string(),
                path: module_root.to_path_buf(),
                reason: format!("canonicalize: {e}"),
            });
            return LoadOutcome {
                modules,
                failures,
                diagnostics,
                path_diagnostics: Vec::new(),
                manifest_errors: Vec::new(),
            };
        }
    };

    if !has_manifest_entry(&canonical) {
        failures.push(ArchetypeLoadFailure {
            declaration: None,
            module: canonical
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("<unknown>")
                .to_string(),
            archetype: "<manifest>".to_string(),
            path: canonical.join("manifest.yaml"),
            reason: "manifest.yaml not found in module root".to_string(),
        });
        return LoadOutcome {
            modules,
            failures,
            diagnostics,
            path_diagnostics: Vec::new(),
            manifest_errors: Vec::new(),
        };
    }

    match load_one_module(&canonical, installed, &mut diagnostics) {
        Ok((module, mut per_module_failures)) => {
            if !per_module_failures.is_empty() {
                failures.append(&mut per_module_failures);
            }
            modules.push(module);
        }
        Err(fail) => {
            let (failure, error) = fail.into_error();
            failures.push(failure);
            manifest_errors.push(error);
        }
    }

    LoadOutcome {
        modules,
        failures,
        diagnostics,
        path_diagnostics: Vec::new(),
        manifest_errors,
    }
}

/// Load an exact, **closed** set of module directories (FR-013 closed
/// module set, agent-ix/quire-rs#405).
///
/// Each entry is a **module directory** resolved exactly as
/// [`load_single_module`] resolves its argument: `manifest.yaml` MUST live
/// directly under it, no sibling is inspected, and no entry is promoted to a
/// search root.
///
/// The difference from [`load_modules`] is what is NOT consulted.
/// `load_modules` falls back to `IX_FILAMENT_MODULES_PATH` /
/// `IX_SCHEMA_PATH` and then to `~/.ix/filament/modules/`, and those
/// fallbacks **add** roots rather than replacing them — so a module
/// materialized at its pinned revision and ALSO present in the ambient
/// install root is loaded twice, and which copy answers a given document is
/// decided by first-wins rather than by the pin. This entry point consults
/// neither, so the loaded set is the declared set: an empty `module_roots`
/// loads nothing rather than falling back to the environment.
///
/// Roots load in the order given. A root naming a module already loaded (same
/// canonical path) is skipped rather than loaded a second time, so naming a
/// module twice is not a collision — the duplicate would otherwise surface as
/// a `DuplicateModuleName` diagnostic about the caller's own declaration.
/// Two DIFFERENT directories declaring the same module name still collide and
/// still diagnose: that is a real ambiguity in the declared set.
///
/// A `frontmatter_schema_ref` of one of these modules may name a file of another
/// one of them (FR-013 "Files that a module names").
#[implements("FR-013-AC-32", "FR-013-AC-33")]
pub fn load_module_set(module_roots: &[&Path]) -> LoadOutcome {
    let mut manifest_errors: Vec<ManifestFailure> = Vec::new();
    let mut modules: Vec<LoadedModule> = Vec::new();
    let mut failures: Vec<ArchetypeLoadFailure> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut visited: Vec<PathBuf> = Vec::new();
    let installed: Vec<PathBuf> = module_roots
        .iter()
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .filter(|root| has_manifest_entry(root))
        .collect();

    let mut roots: Vec<&Path> = Vec::with_capacity(module_roots.len());
    for root in module_roots {
        if let Ok(canonical) = std::fs::canonicalize(root) {
            if visited.contains(&canonical) {
                continue;
            }
            visited.push(canonical);
        }
        roots.push(root);
    }
    let load = |root: &Path| load_named_module(root, &installed);
    for mut outcome in kept::KEPT.each_outcome(&roots, &visited, load) {
        modules.append(&mut outcome.modules);
        failures.append(&mut outcome.failures);
        diagnostics.append(&mut outcome.diagnostics);
        manifest_errors.append(&mut outcome.manifest_errors);
    }

    LoadOutcome {
        modules,
        failures,
        diagnostics,
        path_diagnostics: Vec::new(),
        manifest_errors,
    }
}

/// Build a `LoadOutcome` from an in-memory module blob — no filesystem
/// access (FR-013 wasm amendment).
///
/// `manifest_yaml` is the raw `manifest.yaml` bytes. `schemas` maps the
/// manifest's relative `frontmatter_schema_ref` strings to schema JSON
/// text. The render/templating feature is removed, so no `templates`
/// map is accepted; a manifest declaring `template_ref` is rejected
/// like any other retired field.
///
/// Per-archetype failures aggregate like the filesystem loader. Module
/// name is taken from the manifest; if absent it falls back to the
/// sentinel `"<inline>"` and emits a `ManifestMissingName` diagnostic
/// (mirroring FR-014-AC-7's path-derived behavior).
#[implements("FR-069-AC-48", "FR-069-AC-50")]
pub fn load_inline_module(manifest_yaml: &[u8], schemas: &BTreeMap<String, String>) -> LoadOutcome {
    use crate::loader::compile::{failure, CompiledArchetype};
    use crate::loader::manifest::{parse_manifest, ManifestOrigins};

    let mut modules: Vec<LoadedModule> = Vec::new();
    let mut failures: Vec<ArchetypeLoadFailure> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();

    let inline_root = PathBuf::from("<inline>");

    let manifest = match parse_manifest(manifest_yaml) {
        Ok(m) => m,
        Err(reason) => {
            let (failure, error) = ManifestLoadFailure {
                failure: Box::new(ArchetypeLoadFailure {
                    declaration: None,
                    module: "<inline>".to_string(),
                    archetype: "<manifest>".to_string(),
                    path: inline_root.clone(),
                    reason,
                }),
                version: crate::loader::manifest::declared_version(manifest_yaml),
            }
            .into_error();
            failures.push(failure);
            return LoadOutcome {
                modules,
                failures,
                diagnostics,
                path_diagnostics: Vec::new(),
                manifest_errors: vec![error],
            };
        }
    };
    let origins =
        ManifestOrigins::from_source(&manifest, inline_root.join("manifest.yaml"), manifest_yaml);

    let module_name = manifest.name.clone().unwrap_or_else(|| {
        diagnostics.push(Diagnostic::ManifestMissingName {
            path: inline_root.clone(),
            derived_name: "<inline>".to_string(),
        });
        "<inline>".to_string()
    });
    failures.extend(manifest.dropped_declarations.iter().map(|dropped| {
        declarations::declaration_failure(
            &module_name,
            inline_root.join("manifest.yaml"),
            dropped.kind,
            &dropped.item,
            dropped.reason.clone(),
        )
    }));

    let mut archetypes: Vec<Arc<CompiledArchetype>> = Vec::new();
    let mut import_refs: Vec<ModuleImportRef> = Vec::new();

    let inline_source = crate::semantic::SchemaSource::Inline { files: schemas };
    let inline_semantic = match read_module_semantic(&manifest) {
        Ok(s) => s,
        Err(semantic_failures) => {
            for at in manifest.all_archetypes() {
                for f in &semantic_failures {
                    failures.push(failure(
                        &module_name,
                        &at.name,
                        inline_root.clone(),
                        f.reason(),
                    ));
                }
            }
            return LoadOutcome {
                modules: vec![LoadedModule {
                    name: module_name,
                    root: inline_root,
                    version: manifest.version.clone(),
                    archetypes,
                    semantic: None,
                    import_refs: Vec::new(),
                    plain_language_profiles: Default::default(),
                    // This path returns before any clause-set file is resolved.
                    clause_sets: Vec::new(),
                    crosswalk_sets: Vec::new(),
                    lint_rules: manifest.lint_rules.clone(),
                    edge_types: manifest.edge_types.clone(),
                    roles: manifest.roles.clone(),
                    lexicon: manifest.lexicon.clone(),
                    grammar_severity: manifest.grammar_severity.clone(),
                    observable_verbs: manifest.observable_verbs.clone(),
                    vacuous_predicates: manifest.vacuous_predicates.clone(),
                    property_idioms: manifest.property_idioms.clone(),
                    verification_catalog: manifest.verification_catalog.clone(),
                    evidence_kinds: manifest.evidence_kinds.clone(),
                    ambiguity_terms: manifest.ambiguity_terms.clone(),
                    traceability: manifest.traceability.clone(),
                    origins,
                }],
                failures,
                diagnostics,
                path_diagnostics: Vec::new(),
                manifest_errors: Vec::new(),
            };
        }
    };

    'next_archetype: for a in manifest.all_archetypes() {
        // No-compat rule (ADR 0003): retired fields are a hard failure.
        if let Some(field) = a.retired_field() {
            failures.push(failure(
                &module_name,
                &a.name,
                inline_root.clone(),
                retired_field_reason(field),
            ));
            continue;
        }

        if let Some(f) =
            null_key_failure(&module_name, inline_root.clone(), a, manifest.section_of(a))
        {
            failures.push(f);
            continue;
        }

        // Frontmatter schema (optional, supplied via `schemas`).
        let frontmatter = match &a.frontmatter_schema_ref {
            None => CompiledFrontmatterSchema::default(),
            Some(rel) => {
                let schema_ref_str = rel.to_string_lossy().to_string();
                let schema_text = match schemas.get(&schema_ref_str) {
                    Some(s) => s,
                    None => {
                        failures.push(failure(
                            &module_name,
                            &a.name,
                            PathBuf::from(&schema_ref_str),
                            format!("inline schema '{schema_ref_str}' not provided"),
                        ));
                        continue;
                    }
                };
                let raw_schema: Value = match serde_json::from_str(schema_text) {
                    Ok(v) => v,
                    Err(e) => {
                        failures.push(failure(
                            &module_name,
                            &a.name,
                            PathBuf::from(&schema_ref_str),
                            format!("schema is not valid JSON: {e}"),
                        ));
                        continue;
                    }
                };
                let (documents, ref_error) =
                    match crate::semantic::resolver::frontmatter_schema_documents(
                        &inline_source,
                        &schema_ref_str,
                        &raw_schema,
                    ) {
                        Ok(documents) => (Some(Arc::new(documents)), None),
                        Err(error) => (None, Some(format!("{}: {}", error.path, error.message))),
                    };
                let validator = match &documents {
                    Some(documents) => {
                        match crate::semantic::resolver::compile_frontmatter_documents(
                            &raw_schema,
                            documents,
                        ) {
                            Ok(validator) => Some(Arc::new(validator)),
                            Err(error) => {
                                failures.push(failure(
                                    &module_name,
                                    &a.name,
                                    PathBuf::from(&schema_ref_str),
                                    error.message,
                                ));
                                continue;
                            }
                        }
                    }
                    None => None,
                };
                CompiledFrontmatterSchema {
                    schema: Some(Arc::new(raw_schema)),
                    validator,
                    documents,
                    path: Some(schema_ref_str),
                    ref_error,
                }
            }
        };

        // Data schema (optional): inline, or the FR-069 reference form served
        // from the `schemas` map.
        let data = match resolve_data_schema(
            &module_name,
            inline_root.clone(),
            a,
            manifest.section_of(a),
            inline_semantic.as_ref(),
            &inline_source,
            &mut diagnostics,
            &mut import_refs,
        ) {
            Ok(parts) => parts,
            Err(f) => {
                failures.push(f);
                continue;
            }
        };

        // body_extraction DSL validated at load time.
        if let Some(dsl) = &a.body_extraction {
            if let Err(e) = crate::extract::dsl::validate_dsl(&a.name, dsl) {
                failures.push(failure(
                    &module_name,
                    &a.name,
                    inline_root.clone(),
                    e.to_string(),
                ));
                continue 'next_archetype;
            }
        }

        let record_validation = match record_validation::resolve(
            &module_name,
            inline_root.clone(),
            a,
            manifest.section_of(a),
            inline_semantic.as_ref(),
            &inline_source,
        ) {
            Ok(resolved) => resolved,
            Err(f) => {
                failures.push(f);
                continue;
            }
        };

        match finish_compiled(
            &module_name,
            &manifest,
            a,
            frontmatter,
            data,
            record_validation,
            inline_semantic.as_ref(),
        ) {
            Ok(arch) => archetypes.push(Arc::new(arch)),
            Err(reason) => {
                failures.push(failure(&module_name, &a.name, inline_root.clone(), reason))
            }
        }
    }

    if let Some(reason) = duplicate_authority(
        &module_name,
        inline_semantic.as_ref(),
        &archetypes,
        &manifest,
    ) {
        for at in manifest.all_archetypes() {
            failures.push(failure(
                &module_name,
                &at.name,
                inline_root.clone(),
                reason.clone(),
            ));
        }
        archetypes.clear();
    }

    for (key, label, named) in [
        ("clause_sets", CLAUSE_SET_LABEL, &manifest.clause_sets),
        (
            "crosswalk_sets",
            CROSSWALK_SET_LABEL,
            &manifest.crosswalk_sets,
        ),
    ] {
        if !named.is_empty() {
            failures.push(failure(
                &module_name,
                label,
                inline_root.clone(),
                format!("inline module loading cannot resolve {key} file references"),
            ));
        }
    }
    modules.push(LoadedModule {
        name: module_name,
        root: inline_root,
        version: manifest.version.clone(),
        archetypes,
        semantic: inline_semantic,
        import_refs,
        clause_sets: Vec::new(),
        crosswalk_sets: Vec::new(),
        lint_rules: manifest.lint_rules.clone(),
        edge_types: manifest.edge_types.clone(),
        roles: manifest.roles.clone(),
        lexicon: manifest.lexicon.clone(),
        grammar_severity: manifest.grammar_severity.clone(),
        observable_verbs: manifest.observable_verbs.clone(),
        vacuous_predicates: manifest.vacuous_predicates.clone(),
        property_idioms: manifest.property_idioms.clone(),
        verification_catalog: manifest.verification_catalog.clone(),
        evidence_kinds: manifest.evidence_kinds.clone(),
        ambiguity_terms: manifest.ambiguity_terms.clone(),
        plain_language_profiles: manifest.plain_language_profiles.clone(),
        traceability: manifest.traceability.clone(),
        origins,
    });

    LoadOutcome {
        modules,
        failures,
        diagnostics,
        path_diagnostics: Vec::new(),
        manifest_errors: Vec::new(),
    }
}

/// Convenience: same as [`load_modules`] with no explicit paths — uses
/// `IX_FILAMENT_MODULES_PATH` / `IX_SCHEMA_PATH` (or the default
/// `~/.ix/filament/modules/`).
pub fn load_from_env() -> LoadOutcome {
    load_modules(&[])
}

/// Convenience: load only from `~/.ix/filament/modules/`, ignoring the
/// search-path env vars.
pub fn load_from_default() -> LoadOutcome {
    let default_root = default_module_root();
    match default_root {
        Some(root) => load_modules(&[&root]),
        None => LoadOutcome {
            modules: Vec::new(),
            failures: Vec::new(),
            diagnostics: Vec::new(),
            path_diagnostics: Vec::new(),
            manifest_errors: Vec::new(),
        },
    }
}

/// What the walk of a search root comes upon.
enum Found {
    /// The canonical root of a module.
    Module(PathBuf),
    /// A directory that the walk has already been to.
    Loop(PathBuf),
    /// A directory that hides whether it is or has a module.
    Unlisted(ManifestFailure),
}

/// Walk one search-path root looking for module sub-directories
/// (each containing a `manifest.yaml`).
#[implements("FR-013-AC-22")]
fn walk_search_root(root: &Path, found: &mut Vec<Found>, visited: &mut Vec<PathBuf>) {
    let unlisted = |path: &Path, error: std::io::Error| ManifestFailure {
        path: path.to_path_buf(),
        message: format!(
            "cannot read the module directory {}: {error}",
            path.display()
        ),
    };
    let canonical = match std::fs::canonicalize(root) {
        Ok(p) => p,
        Err(error) => {
            found.push(Found::Unlisted(unlisted(root, error)));
            return;
        }
    };
    if visited.iter().any(|p| p == &canonical) {
        found.push(Found::Loop(canonical));
        return; // FR-013-AC-7: symlink-loop guard
    }
    visited.push(canonical.clone());

    let listed: std::io::Result<Vec<_>> =
        std::fs::read_dir(&canonical).and_then(|entries| entries.collect());
    let entries = match listed {
        Ok(entries) => entries,
        Err(error) => {
            found.push(Found::Unlisted(unlisted(root, error)));
            return;
        }
    };
    // `read_dir` yields in filesystem order, which is unspecified and differs
    // between machines. Every merge in the registry is **first-wins**, so that
    // order decides which module's `lexicon` / `grammar_severity` /
    // `traceability` entry survives a collision — the outcome cannot depend on
    // how a directory happens to be laid out (NFR-006). Sorting by canonical
    // path makes module load order, and therefore first-wins, deterministic.
    let mut candidates: Vec<std::path::PathBuf> =
        entries.into_iter().map(|entry| entry.path()).collect();
    candidates.sort();
    for candidate in candidates {
        match std::fs::metadata(&candidate) {
            Ok(metadata) if metadata.is_dir() => {}
            // A root that can be listed and not entered hides what each entry is.
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                found.push(Found::Unlisted(unlisted(&candidate, error)));
                continue;
            }
            _ => continue,
        }
        let canon = match std::fs::canonicalize(&candidate) {
            Ok(c) => c,
            Err(_) => continue,
        };
        if visited.iter().any(|p| p == &canon) {
            found.push(Found::Loop(canon));
            continue; // already loaded via another search path
        }
        visited.push(canon.clone());

        if !has_manifest_entry(&canon) {
            continue; // not a module root
        }
        found.push(Found::Module(canon));
    }
}

/// Is this a module directory? It is one when it has an entry named
/// `manifest.yaml`, whatever that is or ends at: the manifest reader then
/// refuses or reports it, so no module is passed over. One that does not let
/// the engine see whether it has the entry counts as one too, so the load fails
/// with the reason.
#[implements("FR-013-AC-22", "FR-013-AC-26", "FR-013-AC-31")]
pub(crate) fn has_manifest_entry(path: &Path) -> bool {
    // The link itself and not its target: a link to nothing is still an entry.
    match std::fs::symlink_metadata(path.join("manifest.yaml")) {
        Ok(_) => true,
        Err(error) => error.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

/// Load a single module directory: parse manifest, compile every
/// declared archetype. Per-archetype failures don't abort the module —
/// they're returned alongside the partial module so the loader can
/// aggregate them. `installed` has the roots of all modules of the load.
#[implements("FR-069-AC-48")]
fn load_one_module(
    module_root: &Path,
    installed: &[PathBuf],
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(LoadedModule, Vec<ArchetypeLoadFailure>), ManifestLoadFailure> {
    let (manifest, origins): (Manifest, ManifestOrigins) = load_manifest_with_origins(module_root)
        .map_err(|e| ManifestLoadFailure {
            failure: Box::new(ArchetypeLoadFailure {
                declaration: None,
                module: module_root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("<unknown>")
                    .to_string(),
                archetype: "<manifest>".to_string(),
                path: module_root.join("manifest.yaml"),
                reason: e.reason,
            }),
            version: e.version,
        })?;

    let module_name: String = manifest.name.clone().unwrap_or_else(|| {
        let derived = module_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("<unknown>")
            .to_string();
        diagnostics.push(Diagnostic::ManifestMissingName {
            path: module_root.join("manifest.yaml"),
            derived_name: derived.clone(),
        });
        derived
    });

    let mut archetypes: Vec<Arc<CompiledArchetype>> = Vec::new();
    let mut import_refs: Vec<ModuleImportRef> = Vec::new();
    let mut failures: Vec<ArchetypeLoadFailure> = manifest
        .dropped_declarations
        .iter()
        .map(|dropped| {
            declarations::declaration_failure(
                &module_name,
                module_root.join("manifest.yaml"),
                dropped.kind,
                &dropped.item,
                dropped.reason.clone(),
            )
        })
        .collect();

    let source = crate::semantic::SchemaSource::Filesystem { module_root };
    let semantic = match read_module_semantic(&manifest) {
        Ok(s) => s,
        Err(semantic_failures) => {
            // FR-069: a manifest outside the contract fails every archetype
            // of the module; nothing loads as an empty model.
            for at in manifest.all_archetypes() {
                for f in &semantic_failures {
                    failures.push(failure(
                        &module_name,
                        &at.name,
                        module_root.join("manifest.yaml"),
                        f.reason(),
                    ));
                }
            }
            return Ok((
                LoadedModule {
                    name: module_name,
                    root: module_root.to_path_buf(),
                    version: manifest.version.clone(),
                    archetypes,
                    semantic: None,
                    import_refs: Vec::new(),
                    plain_language_profiles: Default::default(),
                    // This path returns before any clause-set file is resolved.
                    clause_sets: Vec::new(),
                    crosswalk_sets: Vec::new(),
                    lint_rules: manifest.lint_rules.clone(),
                    edge_types: manifest.edge_types.clone(),
                    roles: manifest.roles.clone(),
                    lexicon: manifest.lexicon.clone(),
                    grammar_severity: manifest.grammar_severity.clone(),
                    observable_verbs: manifest.observable_verbs.clone(),
                    vacuous_predicates: manifest.vacuous_predicates.clone(),
                    property_idioms: manifest.property_idioms.clone(),
                    verification_catalog: manifest.verification_catalog.clone(),
                    evidence_kinds: manifest.evidence_kinds.clone(),
                    ambiguity_terms: manifest.ambiguity_terms.clone(),
                    traceability: manifest.traceability.clone(),
                    origins,
                },
                failures,
            ));
        }
    };

    for at in manifest.all_archetypes() {
        match compile_archetype(
            &module_name,
            ModulePlace {
                root: module_root,
                installed,
            },
            at,
            &manifest,
            semantic.as_ref(),
            &source,
            diagnostics,
            &mut import_refs,
        ) {
            Ok(c) => archetypes.push(Arc::new(c)),
            Err(f) => failures.push(f),
        }
    }
    if let Some(reason) =
        duplicate_authority(&module_name, semantic.as_ref(), &archetypes, &manifest)
    {
        for at in manifest.all_archetypes() {
            failures.push(failure(
                &module_name,
                &at.name,
                module_root.join("manifest.yaml"),
                reason.clone(),
            ));
        }
        archetypes.clear();
    }

    let mut clause_sets = Vec::new();
    for relative in &manifest.clause_sets {
        match crate::clauses::load_clause_set(module_root, relative) {
            Ok(set) => clause_sets.push(Arc::new(set)),
            Err(error) => failures.push(failure(
                &module_name,
                CLAUSE_SET_LABEL,
                module_root.join(relative),
                error.to_string(),
            )),
        }
    }
    let mut crosswalk_sets = Vec::new();
    for relative in &manifest.crosswalk_sets {
        match crate::clauses::load_crosswalk_set(module_root, relative) {
            Ok(set) => crosswalk_sets.push(Arc::new(set)),
            Err(error) => failures.push(failure(
                &module_name,
                CROSSWALK_SET_LABEL,
                module_root.join(relative),
                error.to_string(),
            )),
        }
    }

    Ok((
        LoadedModule {
            name: module_name,
            root: module_root.to_path_buf(),
            version: manifest.version.clone(),
            archetypes,
            semantic,
            import_refs,
            clause_sets,
            crosswalk_sets,
            lint_rules: manifest.lint_rules.clone(),
            edge_types: manifest.edge_types.clone(),
            roles: manifest.roles.clone(),
            lexicon: manifest.lexicon.clone(),
            grammar_severity: manifest.grammar_severity.clone(),
            observable_verbs: manifest.observable_verbs.clone(),
            vacuous_predicates: manifest.vacuous_predicates.clone(),
            property_idioms: manifest.property_idioms.clone(),
            verification_catalog: manifest.verification_catalog.clone(),
            evidence_kinds: manifest.evidence_kinds.clone(),
            ambiguity_terms: manifest.ambiguity_terms.clone(),
            plain_language_profiles: manifest.plain_language_profiles.clone(),
            traceability: manifest.traceability.clone(),
            origins,
        },
        failures,
    ))
}

/// The canonical root of a module, among those of all modules of the load.
struct ModulePlace<'a> {
    root: &'a Path,
    installed: &'a [PathBuf],
}

/// Compile one unified archetype (FR-031). Resolves the optional
/// frontmatter schema + data_schema, validates the `body_extraction`
/// DSL and `assert` facets, and rejects the retired
/// `required_sections`/`variants`/`template_ref` fields (no
/// backward-compat layer, render removed).
#[implements("FR-069-AC-50")]
fn compile_archetype(
    module: &str,
    ModulePlace {
        root: module_root,
        installed,
    }: ModulePlace<'_>,
    a: &Archetype,
    manifest: &Manifest,
    semantic: Option<&crate::semantic::SemanticModule>,
    source: &crate::semantic::SchemaSource<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    import_refs: &mut Vec<ModuleImportRef>,
) -> Result<CompiledArchetype, ArchetypeLoadFailure> {
    let section = manifest.section_of(a);
    // No-compat rule (ADR 0003): retired fields are a hard failure.
    if let Some(field) = a.retired_field() {
        return Err(failure(
            module,
            &a.name,
            module_root.join("manifest.yaml"),
            retired_field_reason(field),
        ));
    }

    if let Some(f) = null_key_failure(module, module_root.join("manifest.yaml"), a, section) {
        return Err(f);
    }

    // Frontmatter schema (optional).
    let frontmatter = match &a.frontmatter_schema_ref {
        Some(rel) => {
            let schema_path = module_root.join(rel);
            let relative_path = rel.to_string_lossy().to_string();
            let refused = |reason| failure(module, &a.name, schema_path.clone(), reason);
            let file = module_files::read_schema_file(module_root, installed, &relative_path)
                .map_err(|e| refused(e.to_string()))?;
            let raw = parse_schema(&schema_path, file.bytes).map_err(refused)?;
            // The files that the schema names are those of the module that has it.
            let beside = crate::semantic::SchemaSource::Filesystem {
                module_root: file.root,
            };
            let (documents, ref_error) =
                match crate::semantic::resolver::frontmatter_schema_documents(
                    &beside, &file.path, &raw,
                ) {
                    Ok(documents) => (Some(Arc::new(documents)), None),
                    Err(error) => (None, Some(format!("{}: {}", error.path, error.message))),
                };
            let validator = match &documents {
                Some(documents) => Some(Arc::new(
                    crate::semantic::resolver::compile_frontmatter_documents(&raw, documents)
                        .map_err(|error| {
                            failure(module, &a.name, schema_path.clone(), error.message)
                        })?,
                )),
                None => None,
            };
            CompiledFrontmatterSchema {
                schema: Some(Arc::new(raw)),
                validator,
                documents,
                path: Some(relative_path),
                ref_error,
            }
        }
        None => CompiledFrontmatterSchema::default(),
    };

    // Data schema (optional): inline JSON Schema, or the FR-069 reference form.
    let data = resolve_data_schema(
        module,
        module_root.join("manifest.yaml"),
        a,
        section,
        semantic,
        source,
        diagnostics,
        import_refs,
    )?;

    // body_extraction DSL + assert facets validated at load time
    // (FR-011-AC-6/7/8, FR-033-AC-5).
    if let Some(dsl) = &a.body_extraction {
        crate::extract::dsl::validate_dsl(&a.name, dsl).map_err(|e| {
            failure(
                module,
                &a.name,
                module_root.join("manifest.yaml"),
                e.to_string(),
            )
        })?;
    }

    let record_validation = record_validation::resolve(
        module,
        module_root.join("manifest.yaml"),
        a,
        section,
        semantic,
        source,
    )?;

    finish_compiled(
        module,
        manifest,
        a,
        frontmatter,
        data,
        record_validation,
        semantic,
    )
    .map_err(|reason| failure(module, &a.name, module_root.join("manifest.yaml"), reason))
}

/// Read a manifest's `semantic` block under the FR-069 contract. `Ok(None)`
/// when the manifest carries none.
fn read_module_semantic(
    manifest: &Manifest,
) -> Result<Option<crate::semantic::SemanticModule>, Vec<crate::semantic::SemanticFailure>> {
    let Some(block) = &manifest.semantic else {
        return Ok(None);
    };
    let names: Vec<String> = manifest.all_archetypes().map(|a| a.name.clone()).collect();
    crate::semantic::read_semantic_block(block, &names).map(Some)
}

/// FR-069 duplicate declaration authority: under the `relationships`
/// mapping, a typed relation key (FR-076) is declared by the `## Relationships`
/// rows, so an object type whose `body_extraction` also keys a `table_row`
/// locator on it declares the key twice. The refusal reason, naming the
/// module, the object type and the locator key, for the first such locator.
fn duplicate_authority(
    module: &str,
    semantic: Option<&crate::semantic::SemanticModule>,
    archetypes: &[Arc<CompiledArchetype>],
    manifest: &Manifest,
) -> Option<String> {
    use crate::extract::locator::{Locator, LocatorPrimitive};
    let names_relationships = semantic.is_some_and(|s| {
        s.mappings
            .iter()
            .any(|m| m == crate::semantic::RELATIONSHIPS_TOKEN)
    });
    if !names_relationships {
        return None;
    }
    archetypes.iter().find_map(|arch| {
        let schema = crate::semantic::relations::RelationSchema::from_data_schema(arch.data_schema.as_deref()?);
        let dsl = arch.body_extraction()?;
        let table_row_keys = dsl
            .yield_pattern
            .r#match
            .iter()
            .chain(dsl.yield_pattern.per_match.iter())
            .flat_map(|map| map.iter())
            .filter(|(_, locator)| {
                let chain = match locator {
                    Locator::Primitive(p) => std::slice::from_ref(p),
                    Locator::Fallback(chain) => chain.as_slice(),
                };
                chain
                    .iter()
                    .any(|p| matches!(p, LocatorPrimitive::TableRow { .. }))
            })
            .map(|(key, _)| key.as_str());
        let typed: Vec<&str> = schema.typed_keys(arch.allowed_links()).collect();
        let key = table_row_keys.into_iter().find(|key| typed.contains(key))?;
        Some(
            crate::semantic::SemanticFailure::error(
                "semantic.duplicate-authority",
                format!(
                    "{}[{}].body_extraction",
                    manifest
                        .all_archetypes()
                        .find(|a| a.name == arch.name)
                        .map_or("archetypes", |a| manifest.section_of(a)),
                    arch.name
                ),
                format!(
                    "module {module}: object type {} declares a table_row locator keyed `{key}`, a typed relation key its `## Relationships` rows declare",
                    arch.name
                ),
            )
            .reason(),
        )
    })
}

/// The data schema, its validator, the documents its `$ref`s reach, what its
/// compilation read, and the files it may read.
type DataSchemaParts = (
    Option<Arc<Value>>,
    Option<Arc<jsonschema::Validator>>,
    Option<Arc<BTreeMap<String, Value>>>,
    RetrievedDocuments,
    FileRefs,
);

/// Resolve an archetype's `data_schema` (FR-069 Behavior): the reference
/// form is compiled offline; an inline schema under a
/// `semantic` block warns `semantic.inline-data-schema`.
fn resolve_data_schema(
    module: &str,
    manifest_path: PathBuf,
    a: &Archetype,
    section: &str,
    semantic: Option<&crate::semantic::SemanticModule>,
    source: &crate::semantic::SchemaSource<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    import_refs: &mut Vec<ModuleImportRef>,
) -> Result<DataSchemaParts, ArchetypeLoadFailure> {
    use crate::semantic::contract::DataSchemaForm;
    let Some(schema) = &a.data_schema else {
        return Ok(DataSchemaParts::default());
    };
    match crate::semantic::reference_form(schema) {
        DataSchemaForm::Ambiguous => Err(failure(
            module,
            &a.name,
            manifest_path,
            crate::semantic::SemanticFailure::error(
                "semantic.data-schema-ambiguous",
                format!("{section}[{}].data_schema", a.name),
                "data_schema carries both the { schema } reference and schema keywords",
            )
            .reason(),
        )),
        DataSchemaForm::Reference(reference) => {
            if semantic.is_none() {
                return Err(failure(
                    module,
                    &a.name,
                    manifest_path,
                    crate::semantic::SemanticFailure::error(
                        "semantic.data-schema-reference-without-block",
                        format!("{section}[{}].data_schema", a.name),
                        "the { schema } reference form requires a semantic block",
                    )
                    .reason(),
                ));
            }
            let resolved = crate::semantic::resolver::resolve_reference(
                source,
                &reference,
                section,
                &a.name,
                &semantic
                    .map(|s| s.imports.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default(),
            )
            .map_err(|f| failure(module, &a.name, manifest_path.clone(), f.reason()))?;
            import_refs.extend(
                resolved
                    .import_refs
                    .iter()
                    .map(|reference| ModuleImportRef {
                        section: section.to_string(),
                        object_type: a.name.clone(),
                        reference: reference.clone(),
                    }),
            );
            Ok((
                Some(Arc::new(resolved.schema)),
                Some(Arc::new(resolved.validator)),
                Some(Arc::new(resolved.documents)),
                RetrievedDocuments::default(),
                FileRefs::Refused,
            ))
        }
        DataSchemaForm::Inline => {
            if semantic.is_some() {
                diagnostics.push(Diagnostic::Semantic {
                    module: module.to_string(),
                    path: format!("{section}[{}].data_schema", a.name),
                    code: "semantic.inline-data-schema".to_string(),
                    message: format!(
                        "{}: inline data_schema under a semantic block; prefer the {{ schema }} reference form",
                        a.name
                    ),
                });
            }
            let retrieved = Default::default();
            let files = source.file_refs();
            let validator = compile_schema_recording(schema, &files, &retrieved)
                .map_err(|r| failure(module, &a.name, manifest_path, r))?;
            Ok((
                Some(Arc::new(schema.clone())),
                Some(Arc::new(validator)),
                None,
                retrieved,
                files,
            ))
        }
    }
}

/// Assemble a `CompiledArchetype` from resolved parts, picking the
/// primary `raw_schema`/`validator` (frontmatter when present, else
/// data, else an empty permissive object) for the FR-003 `schema_for`
/// surface and the `validate()` path.
#[derive(Default)]
struct CompiledFrontmatterSchema {
    schema: Option<Arc<Value>>,
    validator: Option<Arc<jsonschema::Validator>>,
    documents: Option<Arc<BTreeMap<String, Value>>>,
    path: Option<String>,
    ref_error: Option<String>,
}

#[implements("FR-037-AC-9", "FR-069-AC-48", "FR-069-AC-50")]
fn finish_compiled(
    module: &str,
    manifest: &Manifest,
    a: &Archetype,
    mut frontmatter: CompiledFrontmatterSchema,
    data: DataSchemaParts,
    record_validation: Option<crate::loader::compile::CompiledRecordValidation>,
    semantic: Option<&crate::semantic::SemanticModule>,
) -> Result<CompiledArchetype, String> {
    let (data_schema, mut data_validator, data_schema_documents, retrieved, files) = data;
    let (raw_schema, validator) = match (&frontmatter.schema, &frontmatter.validator) {
        (Some(s), Some(v)) => (Arc::clone(s), Arc::clone(v)),
        _ => match (&data_schema, &data_validator) {
            (Some(s), Some(v)) => (Arc::clone(s), Arc::clone(v)),
            _ => empty_schema_and_validator(),
        },
    };
    // The public primary validator still checks blocks against the exact
    // authored schema. Only record validation needs a second, expanded root.
    if let (Some(schema), Some(documents)) = (&frontmatter.schema, &frontmatter.documents) {
        if let Some(expanded) = crate::concept::closed_record_root(schema) {
            frontmatter.validator = Some(Arc::new(
                crate::semantic::resolver::compile_frontmatter_documents(&expanded, documents)
                    .map_err(|e| e.reason())?,
            ));
        }
    }
    let imports: Vec<_> = semantic.map_or_else(Vec::new, |module| {
        let names = module.imports.keys();
        names
            .filter(|name| **name != module.package)
            .cloned()
            .collect()
    });
    // A data schema also serves as the artifact JSON root when there is
    // no frontmatter schema. Never expand the separate yield validator.
    let record_schema = data_schema
        .as_deref()
        .filter(|_| semantic.is_some() || frontmatter.validator.is_none());
    if let Some(expanded) = record_schema.and_then(crate::concept::closed_record_root) {
        let compiled = match (&data_schema_documents, semantic) {
            (Some(documents), Some(_)) => {
                compile_with_settings(&expanded, documents, &imports, true)
                    .map_err(|e| e.reason())?
            }
            (None, _) | (Some(_), None) => compile_schema_recording(&expanded, &files, &retrieved)?,
        };
        data_validator = Some(Arc::new(compiled));
    }
    let empty_documents = BTreeMap::new();
    let property_field_references = Arc::new(match data_schema.as_deref() {
        Some(schema) => crate::loader::compile::property_field_reference_paths(
            schema,
            data_schema_documents.as_deref().unwrap_or(&empty_documents),
            &imports,
            &retrieved,
        )
        .map_err(|mut error| {
            error.path = format!("{}[{}].data_schema", manifest.section_of(a), a.name);
            error.reason()
        })?,
        None => Vec::new(),
    });
    let mut carry_over = a.carry_over();
    carry_over.core_record = manifest.core_record;
    if let Some(provides) = a.extras.get("provides") {
        carry_over.provides = crate::evidence_kinds::read_provides(
            provides,
            a.body_extraction.as_ref(),
            &carry_over.allowed_links,
        )?;
    }
    Ok(CompiledArchetype {
        name: a.name.clone(),
        module: module.to_string(),
        raw_schema,
        validator,
        frontmatter_schema: frontmatter.schema,
        frontmatter_validator: frontmatter.validator,
        frontmatter_schema_documents: frontmatter.documents,
        frontmatter_schema_path: frontmatter.path,
        frontmatter_schema_ref_error: frontmatter.ref_error,
        data_schema,
        data_validator,
        data_schema_documents,
        property_field_references,
        body_extraction: a.body_extraction.clone(),
        record_validation,
        carry_over,
    })
}

/// An empty (permissive) object schema + its compiled validator, used
/// when an archetype declares neither a frontmatter nor a data schema.
fn empty_schema_and_validator() -> (Arc<Value>, Arc<jsonschema::Validator>) {
    let schema = Value::Object(serde_json::Map::new());
    let validator = compile_schema(&schema).expect("empty object schema always compiles");
    (Arc::new(schema), Arc::new(validator))
}

/// Aggregate per-module load results into a single
/// `BTreeMap<name, Arc<CompiledArchetype>>` keyed by archetype name,
/// surfacing collisions as a fatal `ArchetypeCollision` error
/// (FR-014).
#[implements(
    "FR-013-AC-15",
    "FR-013-AC-20",
    "FR-013-AC-21",
    "FR-040-AC-1",
    "FR-040-AC-2",
    "FR-043-AC-1",
    "FR-043-AC-2",
    "FR-048-AC-1",
    "FR-048-AC-2"
)]
pub fn flatten_into_registry(mut outcome: LoadOutcome) -> RegistryShape {
    declarations::drop_unresolvable_archetypes(&mut outcome);
    semantic_cross_module_checks(&mut outcome);
    // `outcome.modules` is in search order and the first same-named module is
    // the active copy. Preserve its semantic block too; a plain `collect`
    // would silently replace it with the last shadowed copy.
    let semantic_modules: BTreeMap<String, crate::semantic::SemanticModule> = outcome
        .modules
        .iter()
        .filter_map(|module| {
            module
                .semantic
                .as_ref()
                .map(|semantic| (module.name.clone(), semantic.clone()))
        })
        .fold(BTreeMap::new(), |mut modules, (name, semantic)| {
            modules.entry(name).or_insert(semantic);
            modules
        });
    let mut module_paths: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut module_versions: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut module_collisions: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for module in &outcome.modules {
        match module_paths.get(&module.name) {
            Some(_) => {
                module_collisions
                    .entry(module.name.clone())
                    .or_default()
                    .push(module.root.clone());
            }
            None => {
                module_paths.insert(module.name.clone(), module.root.clone());
                module_versions.insert(module.name.clone(), module.version.clone());
            }
        }
    }
    for (name, mut later_paths) in module_collisions {
        let first = module_paths.get(&name).cloned().unwrap_or_default();
        let mut all_paths = vec![first];
        all_paths.append(&mut later_paths);
        outcome.diagnostics.push(Diagnostic::DuplicateModuleName {
            name,
            paths: all_paths,
        });
    }

    let mut active_archetypes: BTreeMap<String, Arc<CompiledArchetype>> = BTreeMap::new();
    let mut by_module_and_name: BTreeMap<(String, String), Arc<CompiledArchetype>> =
        BTreeMap::new();
    let mut arch_collisions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for module in &outcome.modules {
        for arch in &module.archetypes {
            by_module_and_name.insert((module.name.clone(), arch.name.clone()), Arc::clone(arch));
            match active_archetypes.get(&arch.name) {
                Some(existing) => {
                    let entry = arch_collisions.entry(arch.name.clone()).or_default();
                    if !entry.contains(&existing.module) {
                        entry.push(existing.module.clone());
                    }
                    entry.push(module.name.clone());
                }
                None => {
                    active_archetypes.insert(arch.name.clone(), Arc::clone(arch));
                }
            }
        }
    }
    for (name, modules) in arch_collisions {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateArchetype { name, modules });
    }

    let lint_rules: Vec<crate::lint::LintRule> = outcome
        .modules
        .iter()
        .flat_map(|m| m.lint_rules.iter().cloned())
        .collect();

    // FR-073, FR-101: clause sets and crosswalk sets by key, first-wins.
    let (clause_sets, conflicts) = merge_sets(
        &outcome.modules,
        |module| &module.clause_sets,
        |set| set.key(),
    );
    for (key, modules) in conflicts {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateClauseSet { key, modules });
    }
    let (crosswalk_sets, conflicts) = merge_sets(
        &outcome.modules,
        |module| &module.crosswalk_sets,
        |set| set.key(),
    );
    for (key, modules) in conflicts {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateCrosswalkSet { key, modules });
    }

    // ── FR-040: merge the edge_types + roles registries (first-wins,
    // mirroring archetype merge). A name re-declared with a *differing*
    // body emits a Duplicate{EdgeType,Role} diagnostic; identical
    // re-declaration is silently idempotent. ──
    let (edge_types, mut edge_type_dups) = merge_edge_types(&outcome.modules);
    for (name, modules) in edge_type_dups.drain(..) {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateEdgeType { name, modules });
    }
    let (roles, mut role_dups) = merge_vocab(&outcome.modules, |m| &m.roles);
    for (name, modules) in role_dups.drain(..) {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateRole { name, modules });
    }
    // FR-043: merge the concrete-term lexicon (same first-wins machinery).
    let (lexicon, mut lexicon_dups) = merge_vocab(&outcome.modules, |m| &m.lexicon);
    for (name, modules) in lexicon_dups.drain(..) {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateLexiconTerm { name, modules });
    }
    // FR-048: merge the per-check grammar severity registry (same machinery).
    // A key redeclared with a *differing* level is first-wins + one non-fatal
    // DuplicateGrammarSeverity; identical redeclaration is idempotent.
    let (grammar_severity, mut severity_dups) =
        merge_vocab(&outcome.modules, |m| &m.grammar_severity);
    for (name, modules) in severity_dups.drain(..) {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateGrammarSeverity { name, modules });
    }
    // FR-047: merge the observable-result verb registry (first-wins). The
    // engine's built-in defaults are layered underneath at matcher-build time,
    // so a module extends the vocabulary rather than replacing it.
    let (observable_verbs, _) = merge_vocab(&outcome.modules, |m| &m.observable_verbs);
    // CR-014: same first-wins merge for the vacuity vocabulary.
    let (vacuous_predicates, _) = merge_vocab(&outcome.modules, |m| &m.vacuous_predicates);
    // FR-052: same first-wins merge for the property-idiom vocabulary. It is
    // read only by the classifier, which emits no finding.
    let (property_idioms, _) = merge_vocab(&outcome.modules, |m| &m.property_idioms);
    // FR-054: same first-wins merge for the verification-method catalog. Unlike
    // the vocabularies above, a re-declared id IS reported — a catalog is a
    // registry of distinct methods, and two modules disagreeing about what
    // `mutation-testing` means is the kind of collision an operator must see.
    // FR-056: same first-wins merge as the other advisory vocabularies. A
    // conflict is not reported, matching `observable_verbs`/`vacuous_predicates`:
    // these are *sets*, and re-declaring a term with a different gloss changes
    // nothing the engine reads.
    let (ambiguity_terms, _) = merge_vocab(&outcome.modules, |m| &m.ambiguity_terms);
    let (plain_language_profiles, _) =
        merge_vocab(&outcome.modules, |m| &m.plain_language_profiles);
    let (verification_catalog, mut catalog_dups) =
        merge_vocab(&outcome.modules, |m| &m.verification_catalog);
    for (name, modules) in catalog_dups.drain(..) {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateVerificationMethod { name, modules });
    }

    // FR-050: merge the declarative traceability model across modules. Targets,
    // references, and tag forms accumulate first-wins by name; the singular
    // `status` vocabulary is taken from the first module that declares one.
    // A module that declares nothing contributes nothing, so the merged model
    // stays undeclared until some module declares one.
    // ── FR-041: derive the inverse-label → forward-verb index from the
    // merged edge_types. A declared `inverse:` label becomes an authorable
    // verb (a derived view of its forward edge). Precedence: a label that
    // is itself a forward `edge_types` key is governed by that forward
    // registration, never treated as an inverse. Two forward verbs
    // declaring the same inverse label are first-wins (edge_types is a
    // BTreeMap, so the lexicographically first forward wins
    // deterministically) and emit a non-fatal DuplicateInverseEdge. ──
    let crate::vocab::InverseIndex {
        forwards: inverse_edges,
        conflicts: inverse_conflicts,
    } = crate::vocab::InverseIndex::derive(&edge_types, |def| def.inverse.as_deref());
    for (name, forwards) in inverse_conflicts {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateInverseEdge { name, forwards });
    }

    // FR-050: merge the declarative traceability model across modules. Targets,
    // references, and tag forms accumulate first-wins by name; the singular
    // `status` vocabulary is taken from the first module that declares one.
    // A module that declares nothing contributes nothing, so the merged model
    // stays undeclared until some module declares one. A declaration that
    // cannot load is dropped alone first; nothing resets the merged model.
    declarations::resolve(
        &mut outcome,
        &active_archetypes,
        &edge_types,
        &inverse_edges,
    );
    let mut traceability = merge_traceability(&outcome.modules);
    traceability.dropped = declarations::dropped_refs(&outcome.failures);
    let declaration_origins = merge_declaration_origins(&outcome.modules);

    // ── FR-040: advisory check that every verb used in an archetype's
    // allowed_links is declared in edge_types, and every role used in a
    // `roles:` list or as a target token is declared in roles. Open
    // until declared — non-fatal (load_strict escalates). Deterministic:
    // active_archetypes is a BTreeMap, allowed_links a BTreeMap. ──
    for arch in active_archetypes.values() {
        for (verb, targets) in arch.allowed_links() {
            // FR-041: a declared inverse label is a valid verb, so an
            // `allowed_links` key that is an inverse label is not unknown.
            if !edge_types.contains_key(verb) && !inverse_edges.contains_key(verb) {
                outcome.diagnostics.push(Diagnostic::UnknownEdgeType {
                    module: arch.module.clone(),
                    archetype: arch.name.clone(),
                    edge_type: verb.clone(),
                });
            }
            for token in targets {
                // A target token may be "*", a concrete archetype name,
                // or a role. Only flag tokens that are neither "*", a
                // known archetype, nor a known role.
                if token == "*"
                    || active_archetypes.contains_key(token)
                    || roles.contains_key(token)
                {
                    continue;
                }
                outcome.diagnostics.push(Diagnostic::UnknownRole {
                    module: arch.module.clone(),
                    archetype: arch.name.clone(),
                    role: token.clone(),
                });
            }
        }
        for role in arch.roles() {
            if !roles.contains_key(role) {
                outcome.diagnostics.push(Diagnostic::UnknownRole {
                    module: arch.module.clone(),
                    archetype: arch.name.clone(),
                    role: role.clone(),
                });
            }
        }
    }

    // ── FR-106: every kind and fact that a type provides or a clause needs is
    // declared in evidence_kinds. Advisory like FR-040-AC-3, so that a pack or
    // a module still loads without the module that owns the kinds. ──
    let (evidence_kinds, mut kind_dups) = merge_vocab(&outcome.modules, |m| &m.evidence_kinds);
    for (name, modules) in kind_dups.drain(..) {
        outcome
            .diagnostics
            .push(Diagnostic::DuplicateEvidenceKind { name, modules });
    }
    let sets = clause_sets
        .values()
        .map(|(set, module)| (module.as_str(), set.as_ref()));
    outcome
        .diagnostics
        .extend(crate::evidence_kinds::unknown_evidence(
            &evidence_kinds,
            active_archetypes.values().map(Arc::as_ref),
            sets,
        ));

    RegistryShape {
        archetypes: active_archetypes,
        evidence_kinds,
        by_module_and_name,
        clause_sets: without_origin(clause_sets),
        crosswalk_sets: without_origin(crosswalk_sets),
        module_paths,
        module_versions,
        lint_rules,
        edge_types,
        inverse_edges,
        roles,
        lexicon,
        grammar_severity,
        observable_verbs,
        vacuous_predicates,
        property_idioms,
        verification_catalog,
        ambiguity_terms,
        plain_language_profiles,
        traceability,
        declaration_origins,
        failures: outcome.failures,
        diagnostics: outcome.diagnostics,
        path_diagnostics: outcome.path_diagnostics,
        semantic_modules,
    }
}

/// `(name, contributing-module-names)` for one conflicting vocabulary
/// re-declaration, used to build a `Duplicate{EdgeType,Role}` diagnostic.
type VocabConflicts = Vec<(String, Vec<String>)>;

/// Merge edge declarations that agree on relationship behavior. Descriptions
/// are display metadata, so the first declaration supplies the deterministic
/// description when multiple modules share the same edge semantics.
#[implements("FR-040-AC-1")]
#[implements("FR-040-AC-2")]
fn merge_edge_types(modules: &[LoadedModule]) -> (BTreeMap<String, EdgeTypeDef>, VocabConflicts) {
    merge_vocab_by(
        modules,
        |module| &module.edge_types,
        |left, right| {
            left.category == right.category
                && left.inverse == right.inverse
                && left.composite == right.composite
                && left.symmetric == right.symmetric
        },
    )
}

/// Merge a per-module vocabulary map (edge_types or roles) across modules
/// first-wins. Returns the merged map plus, for each name re-declared
/// with a *differing* body, the contributing module names (the original
/// winner followed by each conflicting module) for a Duplicate
/// diagnostic. Identical re-declarations are silently idempotent.
#[implements("FR-074-AC-8", "FR-106-AC-2")]
fn merge_vocab<V: Clone + PartialEq>(
    modules: &[LoadedModule],
    pick: impl Fn(&LoadedModule) -> &BTreeMap<String, V>,
) -> (BTreeMap<String, V>, VocabConflicts) {
    merge_vocab_by(modules, pick, |left, right| left == right)
}

/// Sets by key, each with the name of the module it is from.
type SetsWithOrigin<T> = BTreeMap<crate::clauses::ClauseSetKey, (Arc<T>, String)>;

/// The sets of [`merge_sets`] without the modules they are from.
fn without_origin<T>(sets: SetsWithOrigin<T>) -> BTreeMap<crate::clauses::ClauseSetKey, Arc<T>> {
    sets.into_iter().map(|(key, (set, _))| (key, set)).collect()
}

/// Merge the sets that `pick` gives of each module, first-wins by key, each with
/// the name of the module it is from. A later set with other contents gives a
/// conflict: its key, and the names of the module that has the key and of the
/// later one.
#[implements("FR-101-AC-11")]
fn merge_sets<T: PartialEq>(
    modules: &[LoadedModule],
    pick: impl Fn(&LoadedModule) -> &[Arc<T>],
    key: impl Fn(&T) -> crate::clauses::ClauseSetKey,
) -> (SetsWithOrigin<T>, VocabConflicts) {
    let mut first = BTreeMap::new();
    let mut conflicts = Vec::new();
    for module in modules {
        for set in pick(module) {
            let (existing, origin) = first
                .entry(key(set))
                .or_insert_with(|| (Arc::clone(set), module.name.clone()));
            if existing != set {
                conflicts.push((
                    key(set).to_string(),
                    vec![origin.clone(), module.name.clone()],
                ));
            }
        }
    }
    (first, conflicts)
}

#[implements("FR-040-AC-1")]
#[implements("FR-040-AC-2")]
fn merge_vocab_by<V: Clone>(
    modules: &[LoadedModule],
    pick: impl Fn(&LoadedModule) -> &BTreeMap<String, V>,
    compatible: impl Fn(&V, &V) -> bool,
) -> (BTreeMap<String, V>, VocabConflicts) {
    let mut merged: BTreeMap<String, V> = BTreeMap::new();
    let mut origin: BTreeMap<String, String> = BTreeMap::new();
    let mut conflicts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for module in modules {
        for (name, def) in pick(module) {
            match merged.get(name) {
                None => {
                    merged.insert(name.clone(), def.clone());
                    origin.insert(name.clone(), module.name.clone());
                }
                Some(existing) if compatible(existing, def) => {} // idempotent or compatible
                Some(_) => {
                    let entry = conflicts
                        .entry(name.clone())
                        .or_insert_with(|| vec![origin.get(name).cloned().unwrap_or_default()]);
                    entry.push(module.name.clone());
                }
            }
        }
    }
    (merged, conflicts.into_iter().collect())
}

/// Merge the per-module [`TraceabilityModel`](crate::traceability::TraceabilityModel)s
/// first-wins: an entry whose name is already declared is skipped, and the
/// first declared `status` vocabulary wins. Declaration order is module load
/// order, so the merged model is deterministic (NFR-006).
#[implements("FR-103-AC-6")]
fn merge_traceability(modules: &[LoadedModule]) -> crate::traceability::TraceabilityModel {
    let mut merged = crate::traceability::TraceabilityModel::default();
    for module in modules {
        let m = &module.traceability;
        // CR-060: the model-level exclusion is the one key that merges as a
        // **union**, not first-wins. It states a fact about the repository —
        // "these paths are not corpus data" — and a path one module declares
        // non-corpus must not become corpus because another module happened to
        // load first. The set it yields does not depend on load order, which
        // the named-entry merges get from their first-wins rule instead
        // (NFR-006).
        // CR-085: `source_exclude` merges as a union for exactly the CR-060
        // reason above — a path one module declares "not source" must not become
        // source because another module loaded first.
        for pattern in &m.source_exclude {
            if !merged.source_exclude.contains(pattern) {
                merged.source_exclude.push(pattern.clone());
            }
        }
        for pattern in &m.exclude {
            if !merged.exclude.contains(pattern) {
                merged.exclude.push(pattern.clone());
            }
        }
        for target in &m.trace_targets {
            if !merged.trace_targets.iter().any(|t| t.name == target.name) {
                merged.trace_targets.push(target.clone());
            }
        }
        for assertion in &m.table_assertions {
            if !merged
                .table_assertions
                .iter()
                .any(|existing| existing.name() == assertion.name())
            {
                merged.table_assertions.push(assertion.clone());
            }
        }
        for reference in &m.document_references {
            if !merged
                .document_references
                .iter()
                .any(|r| r.name == reference.name)
            {
                merged.document_references.push(reference.clone());
            }
        }
        // FR-053: obligation sources merge first-wins by name, like every
        // other named entry — a source one module declares must not be
        // redefined by another that happened to load later.
        for source in &m.obligations {
            if !merged.obligations.iter().any(|s| s.name == source.name) {
                merged.obligations.push(source.clone());
            }
        }
        // FR-058: required relations and acyclic verbs merge like every other
        // named entry — first-wins by name for relations, union for the verb
        // list (a verb one module declares acyclic must not become cyclic
        // because another loaded first, the same reasoning `exclude` uses).
        for relation in &m.required_relations {
            if !merged
                .required_relations
                .iter()
                .any(|r| r.name == relation.name)
            {
                merged.required_relations.push(relation.clone());
            }
        }
        for verb in &m.acyclic_edges {
            if !merged.acyclic_edges.contains(verb) {
                merged.acyclic_edges.push(verb.clone());
            }
        }
        // NFR-140: an identical declaration is deduplicated; a prefix declared for
        // another repository, or one overlapping another prefix, is kept so the
        // merged check below refuses it rather than dropping it silently.
        for qualifier in &m.trace_id_qualifiers {
            if !merged.trace_id_qualifiers.contains(qualifier) {
                merged.trace_id_qualifiers.push(qualifier.clone());
            }
        }
        // FR-086: the design relations merge in module order without duplicates.
        for name in &m.design_relations {
            if !merged.design_relations.contains(name) {
                merged.design_relations.push(name.clone());
            }
        }
        // FR-059: first-wins by name, like every other named entry.
        for coverage in &m.vocabulary_coverage {
            if !merged
                .vocabulary_coverage
                .iter()
                .any(|c| c.name == coverage.name)
            {
                merged.vocabulary_coverage.push(coverage.clone());
            }
        }
        // FR-090: one carried field per name; entries sharing a name and a key
        // unite their `from` lists, so the result does not depend on load
        // order. A name with two different keys is reported by
        // `carried_field_conflict`; the first key is kept here.
        for carried in &m.carried_fields {
            match merged
                .carried_fields
                .iter_mut()
                .find(|c| c.name == carried.name)
            {
                None => merged.carried_fields.push(carried.clone()),
                Some(existing) if existing.key == carried.key => {
                    for from in &carried.from {
                        if !existing.from.contains(from) {
                            existing.from.push(from.clone());
                        }
                    }
                }
                Some(_) => {}
            }
        }
        // FR-091: first-wins by name, like every other named entry.
        for rule in &m.field_consistency {
            if !merged.field_consistency.iter().any(|r| r.name == rule.name) {
                merged.field_consistency.push(rule.clone());
            }
        }
        for rule in &m.required_fields {
            if !merged.required_fields.iter().any(|r| r.name == rule.name) {
                merged.required_fields.push(rule.clone());
            }
        }
        for rule in &m.vocabulary {
            if !merged.vocabulary.iter().any(|r| r.name == rule.name) {
                merged.vocabulary.push(rule.clone());
            }
        }
        // FR-107 to FR-111: entries of one name with different bodies were dropped
        // as a conflict, so what is left under a name is identical.
        for rule in &m.field_limits {
            if !merged.field_limits.iter().any(|r| r.name == rule.name) {
                merged.field_limits.push(rule.clone());
            }
        }
        for rule in &m.row_order {
            if !merged.row_order.iter().any(|r| r.name == rule.name) {
                merged.row_order.push(rule.clone());
            }
        }
        for rule in &m.link_agreement {
            if !merged.link_agreement.iter().any(|r| r.name == rule.name) {
                merged.link_agreement.push(rule.clone());
            }
        }
        for rule in &m.row_names {
            if !merged.row_names.iter().any(|r| r.name == rule.name) {
                merged.row_names.push(rule.clone());
            }
        }
        for rule in &m.single_owner {
            if !merged.single_owner.iter().any(|r| r.name == rule.name) {
                merged.single_owner.push(rule.clone());
            }
        }
        for rule in &m.described_fields {
            if !merged.described_fields.iter().any(|r| r.name == rule.name) {
                merged.described_fields.push(rule.clone());
            }
        }
        // FR-096: flow declarations and their remediation vocabulary merge
        // first-wins by name, like the other named traceability entries.
        for rule in &m.flow_rules {
            if !merged.flow_rules.iter().any(|r| r.name == rule.name) {
                merged.flow_rules.push(rule.clone());
            }
        }
        merged.path_policies.extend_from_slice(&m.path_policies);
        let package = module
            .semantic
            .as_ref()
            .map_or(module.name.as_str(), |semantic| semantic.package.as_str());
        merged.path_families.invalid_ownership |=
            m.path_families.entries.iter().any(|(name, _)| {
                name.split_once(':')
                    .is_none_or(|(owner, _)| owner != package)
            });
        merged
            .path_families
            .entries
            .extend_from_slice(&m.path_families.entries);
        for remediation in &m.remediations {
            if !merged
                .remediations
                .iter()
                .any(|r| r.name == remediation.name)
            {
                merged.remediations.push(remediation.clone());
            }
        }
        for marker in &m.trace_tags.markers {
            if !merged
                .trace_tags
                .markers
                .iter()
                .any(|x| x.name == marker.name)
            {
                merged.trace_tags.markers.push(marker.clone());
            }
        }
        // CR-081: FR-062's forms merge like the other two lists. Omitting them
        // here made the whole relation inert through the loader — the only path
        // a consumer has — while the engine tests, which build the model in
        // memory, kept passing.
        for form in &m.trace_tags.implements {
            if !merged
                .trace_tags
                .implements
                .iter()
                .any(|x| x.name == form.name)
            {
                merged.trace_tags.implements.push(form.clone());
            }
        }
        for form in &m.trace_tags.formalizes {
            if !merged
                .trace_tags
                .formalizes
                .iter()
                .any(|x| x.name == form.name)
            {
                merged.trace_tags.formalizes.push(form.clone());
            }
        }
        if merged.status.is_none() {
            merged.status.clone_from(&m.status);
        }
        // CR-015: column vocabularies merge first-wins per column.
        if merged.vocabularies.test_type.is_empty() {
            merged
                .vocabularies
                .test_type
                .clone_from(&m.vocabularies.test_type);
        }
        // CR-041: the exemption vocabulary and the column it reads merge the
        // same way. They are separate keys, so a module may declare the
        // vocabulary while another supplies the test types it draws from.
        if merged.vocabularies.test_type_column.is_none() {
            merged
                .vocabularies
                .test_type_column
                .clone_from(&m.vocabularies.test_type_column);
        }
        if merged.vocabularies.no_source_symbol.is_empty() {
            merged
                .vocabularies
                .no_source_symbol
                .clone_from(&m.vocabularies.no_source_symbol);
        }
        if merged.vocabularies.retired.is_empty() {
            merged
                .vocabularies
                .retired
                .clone_from(&m.vocabularies.retired);
        }
    }
    merged
}

/// The first `record_keys` entry of `relation` that no endpoint archetype
/// (`from`, and each loaded archetype of `to`) declares as a top-level property
/// of its resolved `data_schema`. A key only some endpoints declare is accepted;
/// a relation with `to: []` has `from` as its only endpoint.
///
/// Only the root `properties` count: record extraction reads the same level
/// (`RecordSchema::new`), so a key declared solely through a root `allOf` or
/// `$ref` is never populated and carrying it would be vacuous.
fn undeclared_record_key(
    relation: &crate::traceability::RequiredRelation,
    archetypes: &BTreeMap<String, Arc<CompiledArchetype>>,
) -> Option<String> {
    let keys = relation.record_keys.as_deref()?;
    let endpoints: Vec<&str> = std::iter::once(relation.from.as_str())
        .chain(relation.to.iter().map(String::as_str))
        .collect();
    let declares = |archetype: &str, key: &str| {
        archetypes
            .get(archetype)
            .and_then(|a| a.data_schema.as_deref())
            .and_then(|schema| schema.get("properties"))
            .and_then(serde_json::Value::as_object)
            .is_some_and(|properties| properties.contains_key(key))
    };
    keys.iter()
        .find(|key| !endpoints.iter().any(|endpoint| declares(endpoint, key)))
        .map(|key| {
            format!(
                "required_relations entry '{}' selects `record_keys` entry '{key}', which no \
                 endpoint archetype ({}) declares in its resolved data_schema",
                relation.name,
                endpoints.join(", ")
            )
        })
}

/// Merge source origins with the same first-wins rules as the declarations
/// they describe. The sidecar must never select an origin from a declaration
/// that lost the value merge.
fn merge_declaration_origins(modules: &[LoadedModule]) -> ManifestOrigins {
    let mut merged = ManifestOrigins::default();
    for module in modules {
        if merged.traceability.is_none() && !module.traceability.is_empty() {
            merged.traceability.clone_from(&module.origins.traceability);
        }
        for target in &module.traceability.trace_targets {
            if let Some(origin) = module.origins.trace_targets.get(&target.name) {
                merged
                    .trace_targets
                    .entry(target.name.clone())
                    .or_insert_with(|| origin.clone());
            }
            for field in ["archetype", "section", "id_column"] {
                let key = (target.name.clone(), field.to_string());
                if let Some(origin) = module.origins.selectors.get(&key) {
                    merged
                        .selectors
                        .entry(key)
                        .or_insert_with(|| origin.clone());
                }
            }
        }
        for coverage in &module.traceability.vocabulary_coverage {
            if let Some(origin) = module.origins.vocabulary_coverage.get(&coverage.name) {
                merged
                    .vocabulary_coverage
                    .entry(coverage.name.clone())
                    .or_insert_with(|| origin.clone());
            }
        }
        for archetype in &module.archetypes {
            if let Some(origin) = module.origins.archetypes.get(&archetype.name) {
                merged
                    .archetypes
                    .entry(archetype.name.clone())
                    .or_insert_with(|| origin.clone());
            }
        }
        for (name, origin) in &module.origins.vocabularies {
            merged
                .vocabularies
                .entry(name.clone())
                .or_insert_with(|| origin.clone());
        }
    }
    merged
}

/// Strict counterpart of [`flatten_into_registry`]: promotes the first
/// collision diagnostic to a fatal `QuireError`.
pub fn flatten_into_registry_strict(outcome: LoadOutcome) -> Result<RegistryShape, QuireError> {
    let shape = flatten_into_registry(outcome);
    for diag in shape.diagnostics.iter() {
        match diag {
            Diagnostic::DuplicateModuleName { name, paths } => {
                let first = paths.first().cloned().unwrap_or_default();
                let second = paths.get(1).cloned().unwrap_or_default();
                return Err(QuireError::ModuleCollision {
                    name: name.clone(),
                    first_path: first,
                    second_path: second,
                });
            }
            Diagnostic::DuplicateArchetype { name, modules } => {
                let first_module = modules.first().cloned().unwrap_or_default();
                let second_module = modules.get(1).cloned().unwrap_or_default();
                return Err(QuireError::ArchetypeCollision {
                    name: name.clone(),
                    first_module,
                    second_module,
                });
            }
            Diagnostic::DuplicateClauseSet { key, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateClauseSet".to_string(),
                    name: key.clone(),
                });
            }
            Diagnostic::DuplicateCrosswalkSet { key, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateCrosswalkSet".to_string(),
                    name: key.clone(),
                });
            }
            // FR-040-AC-3: load_strict escalates edge-vocabulary
            // diagnostics (conflicts + unknown verb/role) to errors.
            Diagnostic::DuplicateEdgeType { name, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateEdgeType".to_string(),
                    name: name.clone(),
                });
            }
            Diagnostic::DuplicateRole { name, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateRole".to_string(),
                    name: name.clone(),
                });
            }
            // FR-043: load_strict escalates a conflicting lexicon term.
            Diagnostic::DuplicateLexiconTerm { name, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateLexiconTerm".to_string(),
                    name: name.clone(),
                });
            }
            // FR-041-AC-3: load_strict escalates a colliding inverse label.
            Diagnostic::DuplicateInverseEdge { name, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateInverseEdge".to_string(),
                    name: name.clone(),
                });
            }
            Diagnostic::UnknownEdgeType { edge_type, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "UnknownEdgeType".to_string(),
                    name: edge_type.clone(),
                });
            }
            // FR-106-AC-5: and the evidence vocabulary the same way.
            Diagnostic::DuplicateEvidenceKind { name, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "DuplicateEvidenceKind".to_string(),
                    name: name.clone(),
                });
            }
            // A pack that needs a kind also loads without the module that owns
            // the kinds, so only its own mistakes about a declared kind count.
            Diagnostic::UnknownEvidence {
                used_by,
                fact: None,
                ..
            } if matches!(**used_by, EvidenceUser::Clause { .. }) => {}
            Diagnostic::UnknownEvidence { kind, fact, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "UnknownEvidence".to_string(),
                    name: fact
                        .as_ref()
                        .map_or_else(|| kind.clone(), |fact| format!("{kind}.{fact}")),
                });
            }
            Diagnostic::UnknownRole { role, .. } => {
                return Err(QuireError::EdgeVocabularyViolation {
                    kind: "UnknownRole".to_string(),
                    name: role.clone(),
                });
            }
            _ => {}
        }
    }
    Ok(shape)
}

/// Pre-Registry shape returned by [`flatten_into_registry`]. The
/// `Registry` constructor wraps this in `Arc<Inner>` for cheap cloning.
#[derive(Debug)]
pub struct RegistryShape {
    /// Loaded `semantic` blocks keyed by module name (FR-069).
    pub semantic_modules: BTreeMap<String, crate::semantic::SemanticModule>,
    /// First-wins active archetype set keyed by bare archetype name.
    pub archetypes: BTreeMap<String, Arc<CompiledArchetype>>,
    /// Every (module, archetype) pair — includes shadowed copies for
    /// inspection via `Registry::archetype_in_module`.
    pub by_module_and_name: BTreeMap<(String, String), Arc<CompiledArchetype>>,
    /// Active clause sets keyed by authority/id/version.
    pub clause_sets: BTreeMap<crate::clauses::ClauseSetKey, Arc<crate::clauses::ClauseSet>>,
    /// Active crosswalk sets keyed by authority/id/version (FR-101).
    pub crosswalk_sets: BTreeMap<crate::clauses::ClauseSetKey, Arc<crate::clauses::CrosswalkSet>>,
    pub module_paths: BTreeMap<String, PathBuf>,
    pub module_versions: BTreeMap<String, Option<String>>,
    /// Advisory lint rules aggregated across modules in load order
    /// (FR-036).
    pub lint_rules: Vec<crate::lint::LintRule>,
    /// Merged edge-type registry, first-wins across modules (FR-040).
    pub edge_types: BTreeMap<String, EdgeTypeDef>,
    /// Inverse-label → forward-verb index derived from `edge_types`
    /// (FR-041). An `inverse:` label that is itself a forward `edge_types`
    /// key is excluded (the forward registration governs).
    pub inverse_edges: BTreeMap<String, String>,
    /// Merged role registry, first-wins across modules (FR-040).
    pub roles: BTreeMap<String, RoleDef>,
    /// Merged concrete-term lexicon, first-wins across modules (FR-043).
    pub lexicon: BTreeMap<String, LexiconTermDef>,
    /// Merged per-check grammar severity registry, first-wins across modules
    /// (FR-048). An absent key means `warning`.
    pub grammar_severity: BTreeMap<String, crate::grammar::GrammarSeverityLevel>,
    /// Merged observable-result verb registry, first-wins across modules
    /// (FR-047). Layered over the engine's built-in defaults.
    pub observable_verbs: BTreeMap<String, crate::vocab::ObservableVerbDef>,
    /// Merged vacuous-predicate registry, first-wins across modules
    /// (FR-047, CR-014). Layered over the engine's built-in vacuity set.
    pub vacuous_predicates: BTreeMap<String, crate::vocab::VacuousPredicateDef>,
    /// Merged property-idiom registry, first-wins across modules (FR-052).
    /// Layered over the engine's built-in idioms.
    pub property_idioms: BTreeMap<String, crate::vocab::PropertyIdiomDef>,
    pub verification_catalog: BTreeMap<String, crate::vocab::VerificationMethodDef>,
    /// Evidence kinds (FR-106).
    pub evidence_kinds: BTreeMap<String, crate::evidence_kinds::EvidenceKindDef>,
    pub ambiguity_terms: BTreeMap<String, crate::vocab::AmbiguityTermDef>,
    pub plain_language_profiles: BTreeMap<String, crate::plain_language::PlainLanguageProfile>,
    /// Merged traceability model, first-wins across modules (FR-050).
    pub traceability: crate::traceability::TraceabilityModel,
    pub(crate) declaration_origins: ManifestOrigins,
    pub failures: Vec<ArchetypeLoadFailure>,
    pub diagnostics: Vec<Diagnostic>,
    pub path_diagnostics: Vec<PathDiagnostic>,
}

/// FR-069 cross-module checks, after every module of a load has been read,
/// in sorted module-root order: a duplicated `semantic.package` or a type
/// name exported by two modules (`semantic.duplicate-export`) refuses the
/// later module, an unprovided import warns, an import cycle refuses every
/// module on it. A refused module keeps its vocabulary and loses its
/// archetypes, each recorded as a failure.
#[implements("FR-069-AC-18")]
fn semantic_cross_module_checks(outcome: &mut LoadOutcome) {
    use crate::semantic::SemanticFailure;
    let mut order: Vec<usize> = (0..outcome.modules.len())
        .filter(|i| outcome.modules[*i].semantic.is_some())
        .collect();
    order.sort_by(|a, b| outcome.modules[*a].root.cmp(&outcome.modules[*b].root));
    if order.is_empty() {
        return;
    }
    let mut refusals: BTreeMap<usize, Vec<SemanticFailure>> = BTreeMap::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for &i in &order {
        let package = outcome.modules[i]
            .semantic
            .as_ref()
            .unwrap()
            .package
            .clone();
        if let Some(&first) = seen.get(&package) {
            refusals.entry(i).or_default().push(SemanticFailure::error(
                "semantic.duplicate-package",
                "semantic.package",
                format!(
                    "package {package} is also declared by module {} ({}); later sorted root refused",
                    outcome.modules[first].name,
                    outcome.modules[first].root.display()
                ),
            ));
        } else {
            seen.insert(package, i);
        }
    }
    // Exports: one type name has one exporting module. The later sorted root
    // is refused rather than letting load order pick a definition.
    let mut exported: BTreeMap<String, usize> = BTreeMap::new();
    for &i in &order {
        if refusals.contains_key(&i) {
            continue;
        }
        let exports = outcome.modules[i]
            .semantic
            .as_ref()
            .unwrap()
            .exports
            .clone();
        let clashes: Vec<(String, usize)> = exports
            .iter()
            .filter_map(|name| match exported.get(name) {
                Some(&first) if first != i => Some((name.clone(), first)),
                _ => None,
            })
            .collect();
        if clashes.is_empty() {
            // A refused module claims no export name.
            for name in exports {
                exported.insert(name, i);
            }
        }
        for (name, first) in clashes {
            refusals.entry(i).or_default().push(SemanticFailure::error(
                "semantic.duplicate-export",
                format!("semantic.exports.{name}"),
                format!(
                    "type {name} is also exported by module {} ({}); later sorted root refused",
                    outcome.modules[first].name,
                    outcome.modules[first].root.display()
                ),
            ));
        }
    }
    // Imports: provided at exactly that version by a non-refused module?
    let providers: BTreeMap<String, Vec<(usize, String)>> = {
        let mut map: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
        for &i in &order {
            if refusals.contains_key(&i) {
                continue;
            }
            let m = &outcome.modules[i];
            map.entry(m.semantic.as_ref().unwrap().package.clone())
                .or_default()
                .push((i, m.version.clone().unwrap_or_default()));
        }
        map
    };
    let mut edges: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    // Type-level graph: `<org>/<repo>#<Type>` nodes, edges from `$ref`s of a
    // module's own type files into a loaded provider's type files.
    let mut type_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for &i in &order {
        let m = &outcome.modules[i];
        let sem = m.semantic.as_ref().unwrap();
        let mut own_refusals = Vec::new();
        for (package, version) in &sem.imports {
            let schema_uses_import = m
                .import_refs
                .iter()
                .any(|r| &r.reference.package == package);
            let allowed_link_uses_import =
                sem.import_types.get(package).is_some_and(|imported_types| {
                    m.archetypes.iter().any(|archetype| {
                        archetype
                            .allowed_links()
                            .values()
                            .flatten()
                            .any(|target| imported_types.contains(target))
                    })
                });
            if !schema_uses_import && !allowed_link_uses_import {
                outcome.diagnostics.push(Diagnostic::Semantic {
                    module: m.name.clone(),
                    path: format!("semantic.imports.{package}"),
                    code: "semantic.unused-import".to_string(),
                    message: format!(
                        "import {package} is referenced by neither a $ref of the module's data schemas nor an allowed_links target"
                    ),
                });
            }
            let found = providers
                .get(package)
                .and_then(|list| list.iter().find(|(_, v)| v == version).map(|(j, _)| *j));
            match found {
                Some(j) => {
                    edges.entry(i).or_default().push(j);
                    let exports = &outcome.modules[j].semantic.as_ref().unwrap().exports;
                    let unknown = |name: &str| !exports.iter().any(|e| e == name);
                    for name in sem.import_types.get(package).into_iter().flatten() {
                        if unknown(name) {
                            own_refusals.push(SemanticFailure::error(
                                "semantic.unknown-import-type",
                                format!("semantic.import_types.{package}"),
                                format!("package {package} does not export type {name}"),
                            ));
                        }
                    }
                    let mut reported = BTreeSet::new();
                    for r in m
                        .import_refs
                        .iter()
                        .filter(|r| &r.reference.package == package)
                    {
                        let name = &r.reference.type_name;
                        type_edges
                            .entry(format!("{}#{}", sem.package, r.reference.from_type))
                            .or_default()
                            .insert(format!("{package}#{name}"));
                        if unknown(name) && reported.insert((&r.object_type, name)) {
                            own_refusals.push(SemanticFailure::error(
                                "semantic.unknown-import-type",
                                format!("{}[{}].data_schema.schema", r.section, r.object_type),
                                format!(
                                    "package {package} does not export type {name} ($ref {})",
                                    r.reference.url
                                ),
                            ));
                        }
                    }
                }
                None => {
                    let loaded: Vec<String> = providers
                        .get(package)
                        .map(|l| l.iter().map(|(_, v)| v.clone()).collect())
                        .unwrap_or_default();
                    outcome.diagnostics.push(Diagnostic::Semantic {
                        module: m.name.clone(),
                        path: format!("semantic.imports.{package}"),
                        code: "semantic.import-unresolved".to_string(),
                        message: format!(
                            "import {package}@{version} is provided by no loaded module (loaded: {})",
                            if loaded.is_empty() { "none".to_string() } else { loaded.join(", ") }
                        ),
                    });
                }
            }
        }
        if !own_refusals.is_empty() {
            refusals.entry(i).or_default().extend(own_refusals);
        }
    }
    // Every package-level import cycle is refused. The type-level graph only
    // decides the name: types when its own edges form a cycle through the
    // module's package, otherwise packages.
    let packages: Vec<String> = order
        .iter()
        .map(|&i| {
            outcome.modules[i]
                .semantic
                .as_ref()
                .unwrap()
                .package
                .clone()
        })
        .collect();
    let slot_of: BTreeMap<usize, usize> = order.iter().enumerate().map(|(s, &i)| (i, s)).collect();
    let package_edges: Vec<Vec<usize>> = order
        .iter()
        .map(|i| {
            edges
                .get(i)
                .map(|js| js.iter().map(|j| slot_of[j]).collect())
                .unwrap_or_default()
        })
        .collect();
    let type_nodes: Vec<String> = type_edges
        .iter()
        .flat_map(|(from, tos)| std::iter::once(from).chain(tos))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let type_slot: BTreeMap<&str, usize> = type_nodes
        .iter()
        .enumerate()
        .map(|(s, n)| (n.as_str(), s))
        .collect();
    let type_graph: Vec<Vec<usize>> = type_nodes
        .iter()
        .map(|n| {
            type_edges
                .get(n)
                .map(|tos| tos.iter().map(|t| type_slot[t.as_str()]).collect())
                .unwrap_or_default()
        })
        .collect();
    let describe = |cycle: &[usize], names: &dyn Fn(usize) -> String| {
        cycle
            .iter()
            .chain(cycle.first())
            .map(|&n| names(n))
            .collect::<Vec<_>>()
            .join(" -> ")
    };
    let type_cycles: Vec<Vec<usize>> = find_cycles(&type_graph);
    let mut on_cycle: BTreeMap<usize, String> = BTreeMap::new();
    for cycle in find_cycles(&package_edges) {
        let text = describe(&cycle, &|s| packages[s].clone());
        for &slot in &cycle {
            on_cycle.insert(order[slot], text.clone());
        }
    }
    for cycle in &type_cycles {
        let text = describe(cycle, &|s| type_nodes[s].clone());
        for node in cycle {
            let package = type_nodes[*node].split('#').next().unwrap_or_default();
            if let Some(slot) = packages.iter().position(|p| p == package) {
                if on_cycle.contains_key(&order[slot]) {
                    on_cycle.insert(order[slot], text.clone());
                }
            }
        }
    }
    for (i, text) in on_cycle {
        refusals.entry(i).or_default().push(SemanticFailure::error(
            "semantic.import-cycle",
            "semantic.imports",
            format!("import cycle: {text}"),
        ));
    }
    for (i, fails) in refusals {
        let module = &mut outcome.modules[i];
        for arch in module.archetypes.drain(..) {
            for f in &fails {
                outcome.failures.push(ArchetypeLoadFailure {
                    declaration: None,
                    module: module.name.clone(),
                    archetype: arch.name.clone(),
                    path: module.root.join("manifest.yaml"),
                    reason: f.reason(),
                });
            }
        }
        module.semantic = None;
    }
}

/// The cycles of a directed graph given as adjacency lists: one node list
/// per back edge found by a depth-first walk in node order.
fn find_cycles(graph: &[Vec<usize>]) -> Vec<Vec<usize>> {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        New,
        Open,
        Done,
    }
    let mut marks = vec![Mark::New; graph.len()];
    let mut cycles = Vec::new();
    for first in 0..graph.len() {
        if marks[first] != Mark::New {
            continue;
        }
        marks[first] = Mark::Open;
        // The open nodes, each with its edges still to follow.
        let mut path = vec![(first, graph[first].iter())];
        while let Some((node, edges)) = path.last_mut() {
            let Some(&next) = edges.next() else {
                marks[*node] = Mark::Done;
                path.pop();
                continue;
            };
            match marks[next] {
                Mark::New => {
                    marks[next] = Mark::Open;
                    path.push((next, graph[next].iter()));
                }
                Mark::Open => {
                    let start = path.iter().position(|(open, _)| *open == next);
                    let cycle = &path[start.unwrap_or(0)..];
                    cycles.push(cycle.iter().map(|(open, _)| *open).collect());
                }
                Mark::Done => {}
            }
        }
    }
    cycles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;
    use ix_trace_rs::trace;
    use std::ffi::OsString;
    use std::fs;
    struct SearchEnvRestore([(&'static str, Option<OsString>); 4]);

    impl Drop for SearchEnvRestore {
        fn drop(&mut self) {
            for (name, value) in &self.0 {
                if let Some(value) = value {
                    std::env::set_var(name, value);
                } else {
                    std::env::remove_var(name);
                }
            }
        }
    }

    #[trace("FR-051-AC-75", "FR-069-AC-20")]
    #[test]
    fn a_reference_chain_longer_than_the_stack_has_no_cycle() {
        let mut graph: Vec<Vec<usize>> = (1..200_000).map(|next| vec![next]).collect();
        graph.push(vec![]);
        assert_eq!(find_cycles(&graph), Vec::<Vec<usize>>::new());
        graph[199_999] = vec![199_998, 0];
        let cycles = find_cycles(&graph);
        assert_eq!(cycles[0], [199_998, 199_999]);
        assert_eq!(cycles[1], (0..200_000).collect::<Vec<_>>());
        assert_eq!(cycles.len(), 2);
        // Each back edge gives one cycle, in the order of the walk.
        let graph = [vec![1, 2], vec![2, 0], vec![2, 1]];
        assert_eq!(find_cycles(&graph), [vec![2], vec![1, 2], vec![0, 1]]);
    }

    fn with_search_env<T>(
        home: &Path,
        module_path: Option<OsString>,
        schema_path: Option<OsString>,
        f: impl FnOnce() -> T,
    ) -> T {
        let _lock = super::HOME_ENV_LOCK.lock().expect("home env lock");
        let restore = SearchEnvRestore([
            ("HOME", std::env::var_os("HOME")),
            ("IX_HOME", std::env::var_os("IX_HOME")),
            (
                "IX_FILAMENT_MODULES_PATH",
                std::env::var_os("IX_FILAMENT_MODULES_PATH"),
            ),
            ("IX_SCHEMA_PATH", std::env::var_os("IX_SCHEMA_PATH")),
        ]);
        std::env::set_var("HOME", home);
        std::env::set_var("IX_HOME", home);
        if let Some(path) = module_path {
            std::env::set_var("IX_FILAMENT_MODULES_PATH", path);
        } else {
            std::env::remove_var("IX_FILAMENT_MODULES_PATH");
        }
        if let Some(path) = schema_path {
            std::env::set_var("IX_SCHEMA_PATH", path);
        } else {
            std::env::remove_var("IX_SCHEMA_PATH");
        }
        let result = f();
        drop(restore);
        result
    }

    fn tmpdir(suffix: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "quire-rs-loader-test-{}-{suffix}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("mkdir");
        p
    }

    #[trace("FR-013-AC-2")]
    #[test]
    fn ix_schema_path_loads_the_six_real_iso_archetypes() {
        let provider = std::env::var_os("VALIDATION_ISO_ROOT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../spec-artifacts-iso"),
            PathBuf::from,
        );
        assert!(
            provider.join("spec_artifacts_iso/manifest.yaml").is_file(),
            "ISO module provider missing at {}; CI sets VALIDATION_ISO_ROOT",
            provider.display()
        );
        let home = tmpdir("iso-schema-path-home");
        let registry = with_search_env(&home, None, Some(provider.into_os_string()), || {
            Registry::from_env().expect("load the ISO module through IX_SCHEMA_PATH")
        });

        for name in ["fr", "nfr", "str", "us", "it", "tc"] {
            assert!(
                registry.archetype(name).is_some(),
                "ISO archetype {name} must be registered"
            );
        }
        assert!(registry.archetype("fr").is_some());
        assert!(registry.archetype("ac").is_none());
        assert!(registry.archetype("con").is_none());
    }

    fn write_minimal_module(root: &Path, name: &str) {
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            format!(
                "name: {name}\nartifact_types:\n- name: foo\n  frontmatter_schema_ref: schemas/foo.schema.json\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("schemas/foo.schema.json"),
            r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
        )
        .unwrap();
    }

    #[trace("FR-013-AC-1")]
    #[test]
    fn from_env_without_search_roots_returns_an_empty_registry() {
        let home = tmpdir("empty-env-home");
        let empty = with_search_env(&home, None, None, || {
            crate::Registry::from_env().expect("an empty module search is valid")
        });
        assert_eq!(empty.archetype_names().count(), 0);
        assert!(empty.failures().is_empty());
    }

    #[trace("FR-013-AC-8")]
    #[test]
    fn duplicate_tilde_search_roots_load_the_module_once() {
        let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/loader-home");
        let roots = std::env::join_paths([OsString::from("~/foo"), OsString::from("~/foo")])
            .expect("join duplicate tilde roots");
        let registry = with_search_env(&home, None, Some(roots), || {
            crate::Registry::from_env().expect("duplicate tilde roots load")
        });

        assert!(registry.failures().is_empty(), "{:?}", registry.failures());
        assert_eq!(registry.module_names().count(), 1);
        assert_eq!(
            registry
                .module_names()
                .filter(|name| *name == "loader-fixture")
                .count(),
            1
        );
        assert_eq!(registry.archetype_names().count(), 1);
        assert!(registry.archetype("fr").is_some());
        assert!(registry.schema_for("FR").is_ok());
    }

    #[trace("FR-013-AC-10")]
    #[test]
    fn file_search_root_warns_and_other_roots_still_load() {
        let parent = tmpdir("file-root-does-not-stop-later-roots");
        let file = parent.join("not-a-directory");
        fs::write(&file, b"not a directory").expect("write file root");
        let module_root = parent.join("modules");
        write_minimal_module(&module_root.join("real-module"), "real-module");

        let outcome = load_modules(&[&file, &module_root]);

        assert_eq!(outcome.modules.len(), 1, "valid roots still load");
        assert_eq!(outcome.modules[0].name, "real-module");
        assert!(matches!(
            outcome.path_diagnostics.first(),
            Some(PathDiagnostic::NotADirectory(path)) if path == &file
        ));
        assert!(outcome.diagnostics.iter().any(
            |diagnostic| matches!(diagnostic, Diagnostic::SearchPathNotADirectory { path } if path == &file)
        ));
    }

    /// `write_minimal_module` with the archetype name chosen by the caller.
    /// Every module it writes declares `foo`, so a set of them collides on
    /// the archetype name alone — which is a real ambiguity, not the
    /// double-load this closed-set work is about.
    fn write_module_with_archetype(root: &Path, name: &str, archetype: &str) {
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            format!(
                "name: {name}\nartifact_types:\n- name: {archetype}\n  frontmatter_schema_ref: schemas/{archetype}.schema.json\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join(format!("schemas/{archetype}.schema.json")),
            r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
        )
        .unwrap();
    }

    #[trace("FR-050-AC-63")]
    #[test]
    fn an_obligation_bound_to_another_modules_unreadable_target_is_dropped() {
        for (a_target, expected) in [
            ("id_column: [ID, Other]", "list or contains"),
            ("id_column: 'I*'", "list or contains"),
            (
                "from: list_item\n    pattern: '^(X-\\d+)'",
                "does not mint from table rows",
            ),
        ] {
            let parent = tmpdir("merge-bound-target");
            // mod-a loads first, so its `x` wins the first-wins merge.
            let a = parent.join("mod-a");
            fs::create_dir_all(&a).unwrap();
            fs::write(
                a.join("manifest.yaml"),
                format!(
                    "name: mod-a\nartifact_types:\n- name: foo\ntraceability:\n  trace_targets:\n\
                     \x20 - name: x\n    archetype: foo\n    section: S\n    {a_target}\n"
                ),
            )
            .unwrap();
            let b = parent.join("mod-b");
            fs::create_dir_all(&b).unwrap();
            fs::write(
                b.join("manifest.yaml"),
                "name: mod-b\nartifact_types:\n- name: foo\ntraceability:\n  trace_targets:\n\
                 \x20 - name: x\n    archetype: foo\n    section: S\n    id_column: ID\n  \
                 obligations:\n  - name: o\n    target: x\n    statement_column: Criteria\n",
            )
            .unwrap();
            let shape = flatten_into_registry(load_modules(&[&parent]));
            assert!(
                shape.failures.iter().any(|f| f.module == "mod-b"
                    && f.reason.contains(expected)
                    && f.reason.contains("declared first by module 'mod-a'")),
                "{a_target}: {:?}",
                shape.failures
            );
            assert!(
                shape.traceability.obligations.is_empty(),
                "the contradicted source is dropped alone"
            );
            assert_eq!(shape.traceability.trace_targets.len(), 1);
        }
    }

    #[trace("FR-050-AC-15")]
    // the model-level exclusion is the one traceability key (CR-060)
    // that merges as a **union**. Every other key is first-wins by name, which
    // is right for a named declaration and wrong for a statement of fact: a
    // path one module declares non-corpus must not become corpus because
    // another module happened to load first.
    #[test]
    fn model_level_exclude_merges_as_a_union() {
        let parent = tmpdir("merge-exclude");
        for (name, exclude, target) in [
            ("mod-a", "spec/fixtures/**", "acceptance-criterion"),
            ("mod-b", "vendor/**", "test-case"),
            // A third module repeating mod-a's pattern must not duplicate it.
            ("mod-c", "spec/fixtures/**", "eval-case"),
        ] {
            let root = parent.join(name);
            fs::create_dir_all(&root).unwrap();
            fs::write(
                root.join("manifest.yaml"),
                format!(
                    "name: {name}\nartifact_types:\n- name: foo\n\
                     traceability:\n  exclude: ['{exclude}']\n  trace_targets:\n\
                     \x20 - name: {target}\n    archetype: foo\n    section: S\n    id_column: ID\n"
                ),
            )
            .unwrap();
        }

        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let merged = merge_traceability(&outcome.modules);
        assert_eq!(
            merged.exclude,
            vec!["spec/fixtures/**".to_string(), "vendor/**".to_string()],
            "both patterns survive, deduplicated"
        );
        assert_eq!(
            merged.trace_targets.len(),
            3,
            "and the named entries merge as before"
        );
    }

    // trace_id_qualifiers merge across modules: an identical declaration is
    // deduplicated, while the same prefix for another repository, or two
    // overlapping prefixes, are refused rather than resolved by load order.
    #[test]
    fn trace_id_qualifiers_are_checked_across_merged_modules() {
        let merged_failures = |label: &str, a: (&str, &str), b: (&str, &str)| {
            let parent = tmpdir(label);
            for (name, (prefix, repository)) in [("mod-a", a), ("mod-b", b)] {
                let root = parent.join(name);
                fs::create_dir_all(&root).unwrap();
                fs::write(
                    root.join("manifest.yaml"),
                    format!(
                        "name: {name}\nartifact_types:\n- name: foo\n\
                         traceability:\n  trace_id_qualifiers:\n  - prefix: '{prefix}'\n    \
                         repository: {repository}\n  trace_targets:\n\
                         \x20 - name: t-{name}\n    archetype: foo\n    section: S\n    id_column: ID\n"
                    ),
                )
                .unwrap();
            }
            flatten_into_registry(load_modules(&[&parent])).failures
        };
        let same = merged_failures("q-same", ("F-", "o/a"), ("F-", "o/a"));
        assert!(same.is_empty(), "{same:?}");
        let conflict = merged_failures("q-conflict", ("F-", "o/a"), ("F-", "o/b"));
        assert!(
            conflict
                .iter()
                .any(|f| f.reason.contains("prefix 'F-' is not unique or overlaps")),
            "{conflict:?}"
        );
        let overlap = merged_failures("q-overlap", ("F-", "o/a"), ("F-X-", "o/b"));
        assert!(
            overlap.iter().any(|f| f.reason.contains("overlaps")),
            "{overlap:?}"
        );
    }

    #[test]
    fn loads_minimal_module_from_explicit_path() {
        let parent = tmpdir("min");
        let module_root = parent.join("mod-a");
        fs::create_dir_all(&module_root).unwrap();
        write_minimal_module(&module_root, "mod-a");
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        assert_eq!(outcome.modules.len(), 1);
        assert_eq!(outcome.modules[0].archetypes.len(), 1);
        assert_eq!(outcome.modules[0].archetypes[0].name, "foo");
    }

    #[trace("FR-013-AC-3")]
    #[test]
    fn aggregates_failure_for_missing_schema() {
        let parent = tmpdir("fail");
        let module_root = parent.join("mod-b");
        fs::create_dir_all(&module_root).unwrap();
        fs::write(
            module_root.join("manifest.yaml"),
            "name: mod-b\nartifact_types:\n- name: foo\n  frontmatter_schema_ref: s/missing.json\n",
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert_eq!(outcome.failures.len(), 1);
        // continues — module loads (with zero archetypes).
        assert_eq!(outcome.modules.len(), 1);
        assert!(outcome.modules[0].archetypes.is_empty());
    }

    #[trace("FR-013-AC-15")]
    #[test]
    fn module_collision_emits_diagnostic_but_loads_first_wins() {
        let p1 = tmpdir("col-a");
        let p2 = tmpdir("col-b");
        let first = p1.join("dup");
        let shadowed = p2.join("dup");
        write_module_with_semantic_package(&first, "dup", "agent-ix/active-copy");
        write_module_with_semantic_package(&shadowed, "dup", "agent-ix/shadowed-copy");
        let outcome = load_modules(&[&p1, &p2]);
        let shape = flatten_into_registry(outcome);
        assert!(shape
            .diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::DuplicateModuleName { .. })));
        // First-wins: the bare name "dup" still resolves.
        assert!(shape.archetypes.contains_key("foo"));
        assert_eq!(
            shape.semantic_modules["dup"].package, "agent-ix/active-copy",
            "the semantic block follows the first module copy in search order"
        );
    }

    fn write_module_with_semantic_package(root: &Path, name: &str, package: &str) {
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            format!(
                "name: {name}\nversion: 0.1.0\nsemantic:\n  contract_version: 1.0.0\n  package: {package}\n  exports: [foo]\n  targets: [json-schema, markdown]\n  mappings: [relationships]\nartifact_types:\n- name: foo\n  frontmatter_schema_ref: schemas/foo.schema.json\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("schemas/foo.schema.json"),
            r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
        )
        .unwrap();
    }

    #[test]
    fn module_collision_is_fatal_in_strict_mode() {
        let p1 = tmpdir("strict-a");
        let p2 = tmpdir("strict-b");
        write_minimal_module(&p1.join("dup"), "dup");
        write_minimal_module(&p2.join("dup"), "dup");
        let outcome = load_modules(&[&p1, &p2]);
        let err = flatten_into_registry_strict(outcome).expect_err("collision");
        assert!(matches!(err, QuireError::ModuleCollision { .. }));
    }

    #[test]
    fn registry_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CompiledArchetype>();
    }

    #[trace("FR-013-AC-11")]
    // CompiledArchetype.body_extraction surfaces the
    // parsed DSL from the source object_type so downstream extract()
    // callers don't have to re-read manifest.yaml.
    #[test]
    fn compiled_archetype_exposes_body_extraction_dsl() {
        let parent = tmpdir("bx");
        let module_root = parent.join("bx-mod");
        fs::create_dir_all(&module_root).unwrap();
        fs::write(
            module_root.join("manifest.yaml"),
            r#"
name: bx-mod
object_types:
- name: with_dsl
  body_extraction:
    yield_pattern:
      match:
        title:
          from: heading
- name: without_dsl
"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let module = outcome
            .modules
            .iter()
            .find(|m| m.name == "bx-mod")
            .expect("loaded");
        let with_dsl = module
            .archetypes
            .iter()
            .find(|a| a.name == "with_dsl")
            .expect("with_dsl loaded");
        let without_dsl = module
            .archetypes
            .iter()
            .find(|a| a.name == "without_dsl")
            .expect("without_dsl loaded");
        assert!(with_dsl.body_extraction.is_some());
        assert!(with_dsl.body_extraction().is_some());
        assert!(without_dsl.body_extraction.is_none());
        assert!(without_dsl.body_extraction().is_none());
        let dsl = with_dsl.body_extraction().unwrap();
        assert!(dsl.yield_pattern.r#match.is_some());
        assert!(dsl.yield_pattern.iterate_over.is_none());
    }

    // ── Task 037: unified archetype shape (FR-031) ──────────────────

    #[trace("FR-031-AC-1")]
    // frontmatter_schema_ref + body_extraction
    // compiles to one CompiledArchetype that is validatable (frontmatter
    // schema) and extractable (resolvable body contract); no
    // renderability concept is exposed (render removed).
    #[test]
    fn tc522_unified_archetype_with_body_extraction() {
        let parent = tmpdir("u-522");
        let root = parent.join("u-mod");
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
artifact_types:
- name: FR
  frontmatter_schema_ref: schemas/fr.schema.json
  body_extraction:
    yield_pattern:
      match:
        purpose:
          from: section_body
          after_heading: Purpose
"#,
        )
        .unwrap();
        fs::write(
            root.join("schemas/fr.schema.json"),
            r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let arch = &outcome.modules[0].archetypes[0];
        assert_eq!(arch.name, "FR");
        assert!(arch.is_validatable());
        assert!(arch.body_extraction().is_some());
        assert!(arch.frontmatter_validator().is_some());
    }

    #[trace("FR-031-AC-2")]
    // body_extraction compiles, validatable +
    // extractable.
    #[test]
    fn tc523_unified_archetype_validatable_and_extractable() {
        let parent = tmpdir("u-523");
        let root = parent.join("u-mod");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
object_types:
- name: domain
  data_schema:
    type: object
  body_extraction:
    yield_pattern:
      match:
        title:
          from: heading
"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let arch = &outcome.modules[0].archetypes[0];
        assert!(arch.is_validatable());
        assert!(arch.body_extraction().is_some());
    }

    #[trace("FR-031-AC-3")]
    // carry-over fields retained + readable.
    #[test]
    fn tc524_carry_over_fields_retained() {
        let parent = tmpdir("u-524");
        let root = parent.join("u-mod");
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
artifact_types:
- name: FR
  frontmatter_schema_ref: schemas/fr.schema.json
  grammar_ref: iso-spec-core
  has_plugin: true
  allowed_links: [implements, refines]
  defaults:
    id_pattern: "FR-{next:03d}"
"#,
        )
        .unwrap();
        fs::write(root.join("schemas/fr.schema.json"), r#"{"type":"object"}"#).unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let arch = &outcome.modules[0].archetypes[0];
        assert_eq!(arch.id_pattern(), Some("FR-{next:03d}"));
        assert_eq!(arch.grammar_ref(), Some("iso-spec-core"));
        assert!(arch.has_plugin());
        // FR-040 CR-001: the flat-array authoring form normalizes to the
        // `{verb: ["*"]}` map (allowed against any target).
        assert_eq!(
            arch.allowed_links().get("implements"),
            Some(&vec!["*".to_string()])
        );
        assert_eq!(
            arch.allowed_links().get("refines"),
            Some(&vec!["*".to_string()])
        );
    }

    #[trace("FR-031-AC-7")]
    // an archetype's `construct` is carried as-is, `null` included; an
    // archetype without one returns `None`.
    #[test]
    fn tc1871_construct_declaration_is_carried_raw() {
        let parent = tmpdir("u-1871");
        let root = parent.join("u-mod");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
object_types:
- name: entity
  data_schema:
    type: object
  construct:
    identity: identified
    shape: record
    members:
      fields: required
      operations: optional
      variants: forbidden
    references:
      fields: [entity_like]
    rules: [unique_field_names]
    meaning: quire.meaning.entity
- name: plain
  data_schema:
    type: object
- name: nulled
  data_schema:
    type: object
  construct: null
"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let by_name = |name: &str| {
            outcome.modules[0]
                .archetypes
                .iter()
                .find(|a| a.name == name)
                .unwrap_or_else(|| panic!("archetype {name} loaded"))
        };
        let expected = serde_json::json!({
            "identity": "identified",
            "shape": "record",
            "members": {
                "fields": "required",
                "operations": "optional",
                "variants": "forbidden"
            },
            "references": { "fields": ["entity_like"] },
            "rules": ["unique_field_names"],
            "meaning": "quire.meaning.entity"
        });
        assert_eq!(by_name("entity").construct(), Some(&expected));
        assert_eq!(by_name("plain").construct(), None);
        assert_eq!(by_name("nulled").construct(), Some(&Value::Null));
    }

    #[trace("FR-031-AC-8")]
    // filament-core-service #38 (FR-035-AC-17) adds the optional boolean
    // `immutable` to `$defs/ConstructDeclaration`; it is not a distinct
    // carry-over field, it is carried as part of the raw `construct` value
    // (FR-031-AC-7) and must survive to `CompiledArchetype::construct()`.
    #[test]
    fn tc1876_construct_immutable_survives_to_construct() {
        let parent = tmpdir("u-1876");
        let root = parent.join("u-mod");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
object_types:
- name: event
  data_schema:
    type: object
  construct:
    identity: identified
    shape: record
    members:
      fields: required
      operations: forbidden
      variants: forbidden
    rules: []
    meaning: quire.meaning.event
    immutable: true
- name: entity
  data_schema:
    type: object
  construct:
    identity: identified
    shape: record
    members:
      fields: required
      operations: optional
      variants: forbidden
    rules: []
    meaning: quire.meaning.entity
"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let by_name = |name: &str| {
            outcome.modules[0]
                .archetypes
                .iter()
                .find(|a| a.name == name)
                .unwrap_or_else(|| panic!("archetype {name} loaded"))
        };
        let expected_event = serde_json::json!({
            "identity": "identified",
            "shape": "record",
            "members": {
                "fields": "required",
                "operations": "forbidden",
                "variants": "forbidden"
            },
            "rules": [],
            "meaning": "quire.meaning.event",
            "immutable": true
        });
        assert_eq!(by_name("event").construct(), Some(&expected_event));
        // absent means false (FR-035-AC-17): `entity` declares no `immutable`
        // key at all, not a defaulted-in `false` — the whole raw value, not
        // just the presence/absence of one key, is what FR-031-AC-8 claims
        // survives unchanged.
        let expected_entity = serde_json::json!({
            "identity": "identified",
            "shape": "record",
            "members": {
                "fields": "required",
                "operations": "optional",
                "variants": "forbidden"
            },
            "rules": [],
            "meaning": "quire.meaning.entity"
        });
        assert_eq!(by_name("entity").construct(), Some(&expected_entity));
    }

    #[trace("FR-031-AC-4")]
    // frontmatter_schema_ref + data_schema are
    // two distinct compiled validators, neither collapsed.
    #[test]
    fn tc525_frontmatter_and_data_schemas_are_distinct() {
        let parent = tmpdir("u-525");
        let root = parent.join("u-mod");
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
artifact_types:
- name: FR
  frontmatter_schema_ref: schemas/fr.schema.json
  data_schema:
    type: object
    required: [extracted_id]
    properties:
      extracted_id: { type: string }
"#,
        )
        .unwrap();
        fs::write(
            root.join("schemas/fr.schema.json"),
            r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        let arch = &outcome.modules[0].archetypes[0];
        // Frontmatter validator requires `id`.
        let fv = arch.frontmatter_validator().expect("frontmatter validator");
        assert!(fv.is_valid(&serde_json::json!({"id": "FR-1"})));
        assert!(!fv.is_valid(&serde_json::json!({"other": 1})));
        // Data validator requires `extracted_id` — distinct schema.
        let dv = arch.data_validator().expect("data validator");
        assert!(dv.is_valid(&serde_json::json!({"extracted_id": "x"})));
        assert!(!dv.is_valid(&serde_json::json!({"id": "FR-1"})));
    }

    #[trace("FR-031-AC-5")]
    // required_sections is rejected as a hard
    // ArchetypeLoadFailure (no-compat rule overrides FR-031-AC-5's
    // softer "non-fatal diagnostic" — see CR note in task 037).
    #[test]
    fn tc526_required_sections_is_hard_load_failure() {
        let parent = tmpdir("u-526");
        let root = parent.join("u-mod");
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
artifact_types:
- name: FR
  frontmatter_schema_ref: schemas/fr.schema.json
  required_sections:
  - Description
  - Specification
"#,
        )
        .unwrap();
        fs::write(root.join("schemas/fr.schema.json"), r#"{"type":"object"}"#).unwrap();
        let outcome = load_modules(&[&parent]);
        assert_eq!(outcome.modules[0].archetypes.len(), 0);
        assert_eq!(outcome.failures.len(), 1);
        let f = &outcome.failures[0];
        assert_eq!(f.archetype, "FR");
        assert!(
            f.reason.contains("required_sections") && f.reason.contains("body_extraction"),
            "got: {}",
            f.reason
        );
    }

    #[trace("FR-031-AC-5")]
    // `template_ref` is a hard ArchetypeLoadFailure
    // (render removed — no backward-compatibility layer).
    #[test]
    fn tc526_template_ref_is_hard_load_failure() {
        let parent = tmpdir("u-526c");
        let root = parent.join("u-mod");
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
artifact_types:
- name: FR
  template_ref: templates/fr.md.j2
  frontmatter_schema_ref: schemas/fr.schema.json
"#,
        )
        .unwrap();
        fs::write(root.join("schemas/fr.schema.json"), r#"{"type":"object"}"#).unwrap();
        let outcome = load_modules(&[&parent]);
        assert_eq!(outcome.modules[0].archetypes.len(), 0);
        assert_eq!(outcome.failures.len(), 1);
        let f = &outcome.failures[0];
        assert_eq!(f.archetype, "FR");
        assert!(
            f.reason.contains("template_ref") && f.reason.contains("render"),
            "got: {}",
            f.reason
        );
    }

    #[trace("FR-031-AC-5")]
    // `variants` is likewise a hard failure (no-compat rule).
    #[test]
    fn tc526_variants_is_hard_load_failure() {
        let parent = tmpdir("u-526b");
        let root = parent.join("u-mod");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
object_types:
- name: domain
  variants:
  - selector: kind
    value: a
"#,
        )
        .unwrap();
        let outcome = load_modules(&[&parent]);
        assert_eq!(outcome.modules[0].archetypes.len(), 0);
        assert_eq!(outcome.failures.len(), 1);
        assert!(outcome.failures[0].reason.contains("variants"));
    }

    #[trace("NFR-006-AC-5")]
    // module discovery is sorted, so first-wins (CR-018)
    // resolves the same way on every machine. Directories are created in
    // reverse order to keep the fixture honest — `read_dir` order is
    // unspecified, and it was the load order before this.
    #[test]
    fn tc762_module_discovery_is_sorted() {
        let p = tmpdir("sorted-discovery");
        for name in ["m-zulu", "m-mike", "m-alpha"] {
            write_minimal_module(&p.join(name), name);
        }
        let outcome = load_modules(&[&p]);
        let names: Vec<&str> = outcome.modules.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["m-alpha", "m-mike", "m-zulu"],
            "modules must load in sorted path order, not filesystem order"
        );
    }

    #[trace("FR-031-AC-6")]
    // Registry::archetype resolves unified
    // archetype identically (same keying + first-wins).
    #[test]
    fn tc527_registry_resolves_unified_archetype() {
        let parent = tmpdir("u-527");
        let root = parent.join("u-mod");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            r#"
name: u-mod
object_types:
- name: domain
  body_extraction:
    yield_pattern:
      match:
        title:
          from: heading
"#,
        )
        .unwrap();
        let r = crate::Registry::load_from(&[&parent]).expect("ok");
        let arch = r.archetype("domain").expect("resolved");
        assert_eq!(arch.name, "domain");
        assert!(arch.body_extraction().is_some());
    }

    #[trace("FR-013-AC-7")]
    // symlink loop is broken without panic.
    #[test]
    #[cfg(unix)]
    fn symlink_loop_does_not_panic_or_recurse() {
        let parent = tmpdir("loop");
        let mod_a = parent.join("a");
        let mod_b = parent.join("b");
        write_minimal_module(&mod_a, "a");
        write_minimal_module(&mod_b, "b");
        // Add a → b/back symlink and b → a/back symlink (mutual loop).
        let _ = std::os::unix::fs::symlink(&mod_b, mod_a.join("back-to-b"));
        let _ = std::os::unix::fs::symlink(&mod_a, mod_b.join("back-to-a"));
        let outcome = load_modules(&[&parent]);
        // We finish at all — the visited set breaks the loop.
        assert!(outcome.modules.len() >= 2);
    }

    // ---- FR-013 closed module set (agent-ix/quire-rs#405) ----

    #[trace("FR-013-AC-15")]
    // an exact set emits no duplicate-module or
    // duplicate-archetype diagnostic for a module declared once. The failing
    // case this replaces is not exotic: a module materialized at its pinned
    // revision AND installed in the ambient root was loaded from both, and
    // ~90 `DuplicateModuleName` / `DuplicateArchetype` lines preceded every
    // batch. Here the same three modules are named once each and the set is
    // closed, so there is nothing to collide with.
    #[test]
    fn tc1651_a_closed_set_of_distinct_modules_collides_with_nothing() {
        let parent = tmpdir("closed-set-distinct");
        // The ambient root shape the defect loaded a second copy from: a
        // sibling directory holding the very same modules by name.
        let ambient = parent.join("ambient");
        for (name, archetype) in [("mod-a", "a"), ("mod-b", "b"), ("mod-c", "c")] {
            let root = parent.join(name);
            fs::create_dir_all(&root).unwrap();
            write_module_with_archetype(&root, name, archetype);
            let shadow = ambient.join(name);
            fs::create_dir_all(&shadow).unwrap();
            write_module_with_archetype(&shadow, name, archetype);
        }

        let roots: Vec<PathBuf> = ["mod-a", "mod-b", "mod-c"]
            .iter()
            .map(|n| parent.join(n))
            .collect();
        let refs: Vec<&Path> = roots.iter().map(|p| p.as_path()).collect();
        let outcome = load_module_set(&refs);

        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        assert_eq!(outcome.modules.len(), 3, "each declared module loads once");
        let registry = crate::Registry::load_module_set(&refs).expect("load set");
        let collisions: Vec<_> = registry
            .diagnostics()
            .iter()
            .filter(|d| {
                matches!(
                    d,
                    Diagnostic::DuplicateModuleName { .. } | Diagnostic::DuplicateArchetype { .. }
                )
            })
            .collect();
        assert!(collisions.is_empty(), "{collisions:?}");

        // Naming the same module twice is the caller repeating itself, not an
        // ambiguity: it is skipped by canonical path rather than diagnosed.
        let repeated = [refs[0], refs[1], refs[0]];
        let twice = load_module_set(&repeated);
        assert_eq!(twice.modules.len(), 2);
    }

    #[trace("FR-013-AC-16")]
    // the set is CLOSED, not merely preferred. Removing a
    // module changes the outcome of a document that depends on it — the
    // archetype it contributed stops resolving, rather than being answered
    // from somewhere the caller did not name.
    #[test]
    fn tc1652_removing_a_module_from_the_set_changes_a_dependent_document() {
        let parent = tmpdir("closed-set-removal");
        let base = parent.join("base");
        let extra = parent.join("extra");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&extra).unwrap();
        write_module_with_archetype(&base, "base", "foo");
        // `extra` contributes the only archetype the document below declares.
        write_module_with_archetype(&extra, "extra", "bar");

        let both = crate::Registry::load_module_set(&[&base, &extra]).expect("load both");
        assert!(both.failures().is_empty(), "{:?}", both.failures());
        let bar = both.archetype("bar").expect("declared by `extra`");
        let doc = "---\nid: BAR-001\ntype: bar\n---\n\n# BAR-001: Title\n";
        assert!(
            crate::validate_document::validate_document(bar, doc)
                .errors
                .is_empty(),
            "the document validates while its module is in the set"
        );

        let reduced = crate::Registry::load_module_set(&[&base]).expect("load base only");
        assert!(
            reduced.archetype("bar").is_none(),
            "dropping `extra` drops what it contributed; nothing else answers for it"
        );
    }

    #[trace("FR-013-AC-17")]
    // a module reachable only from the ambient install root is
    // not consulted when an exact set is declared, and an empty declared set
    // loads nothing rather than falling back. `load_module_set` never calls
    // `resolve_search_paths`, which is where the env var and the default root
    // enter; the assertions below are that absence observed from outside.
    #[test]
    fn tc1653_an_exact_set_consults_neither_the_env_nor_the_default_root() {
        let parent = tmpdir("closed-set-ambient");
        let named = parent.join("named");
        let ambient = parent.join("ambient-only");
        fs::create_dir_all(&named).unwrap();
        fs::create_dir_all(&ambient).unwrap();
        write_minimal_module(&named, "named");
        write_minimal_module(&ambient, "ambient-only");

        let outcome = load_module_set(&[&named]);
        let loaded: Vec<&str> = outcome.modules.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(loaded, vec!["named"]);

        // An empty declared set is an empty registry. `load_modules(&[])`
        // falls back here to `IX_FILAMENT_MODULES_PATH` and then to
        // `~/.ix/filament/modules/` — on a machine where `quoin` has
        // materialized the default module set, that fallback is the ambient
        // copy the pin was meant to exclude.
        assert!(load_module_set(&[]).modules.is_empty());
        assert!(load_module_set(&[]).path_diagnostics.is_empty());
    }

    fn write_f4_module(root: &Path, name: &str, manifest_tail: &str) {
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::write(
            root.join("manifest.yaml"),
            format!("name: {name}\n{manifest_tail}"),
        )
        .unwrap();
        fs::write(
            root.join("schemas/adr.schema.json"),
            r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
        )
        .unwrap();
    }

    const F4_TYPED: &str =
        "artifact_types:\n- name: ADR\n  frontmatter_schema_ref: schemas/adr.schema.json\n";
    const F4_PRESENTATION: &str =
        "archetypes:\n- name: ADR\n  kind: navigation\n- name: Board\n  kind: composition\n";

    fn duplicate_archetypes(r: &crate::Registry) -> Vec<&Diagnostic> {
        r.diagnostics()
            .iter()
            .filter(|d| matches!(d, Diagnostic::DuplicateArchetype { .. }))
            .collect()
    }

    #[trace("FR-013-AC-20")]
    // the same name in `archetypes:` and `artifact_types:`/`object_types:` of
    // ONE module is one registry entry and no collision; a presentation row
    // that carries its own validation part is a real second declaration; the
    // same name from two modules still collides.
    #[test]
    fn tc2211_same_module_presentation_row_is_merged_not_a_duplicate() {
        let parent = tmpdir("f4-same-module");
        let only = parent.join("only");
        write_f4_module(&only, "only", &format!("{F4_TYPED}{F4_PRESENTATION}"));
        let r = crate::Registry::load_module_set(&[&only]).expect("loads");
        assert!(duplicate_archetypes(&r).is_empty(), "{:?}", r.diagnostics());
        assert_eq!(r.archetype("ADR").expect("ADR").module, "only");

        let objects = parent.join("objects");
        let object_types = F4_TYPED.replace("artifact_types", "object_types");
        write_f4_module(
            &objects,
            "objects",
            &format!("{object_types}{F4_PRESENTATION}"),
        );
        let r = crate::Registry::load_module_set(&[&objects]).expect("loads");
        assert!(duplicate_archetypes(&r).is_empty(), "{:?}", r.diagnostics());
        assert!(r.archetype("ADR").is_some());

        // A row of the same module that also carries a schema is a real conflict.
        let both = parent.join("both");
        let own_schema = "archetypes:\n- name: ADR\n  frontmatter_schema_ref: schemas/adr.schema.json\n  kind: navigation\n";
        write_f4_module(&both, "both", &format!("{F4_TYPED}{own_schema}"));
        let r = crate::Registry::load_module_set(&[&both]).expect("loads");
        let dups = duplicate_archetypes(&r);
        assert_eq!(dups.len(), 1, "{:?}", r.diagnostics());
        assert!(matches!(
            dups[0],
            Diagnostic::DuplicateArchetype { name, modules }
                if name == "ADR" && modules == &["both", "both"]
        ));

        // Control: two modules each really declaring ADR still collide.
        let other = parent.join("other");
        write_f4_module(&other, "other", F4_TYPED);
        let r = crate::Registry::load_module_set(&[&only, &other]).expect("loads");
        let dups = duplicate_archetypes(&r);
        assert_eq!(dups.len(), 1, "{:?}", r.diagnostics());
        assert!(matches!(
            dups[0],
            Diagnostic::DuplicateArchetype { name, modules }
                if name == "ADR" && modules.len() == 2
        ));
    }

    #[trace("FR-013-AC-21")]
    // an `archetypes:` row with no quire-owned key registers nothing, so it
    // is not an accept-anything type; a real artifact type still validates.
    #[test]
    fn tc2212_presentation_only_row_is_not_a_type() {
        let parent = tmpdir("f4-presentation-only");
        let m = parent.join("m");
        write_f4_module(&m, "m", &format!("{F4_TYPED}{F4_PRESENTATION}"));
        let r = crate::Registry::load_module_set(&[&m]).expect("loads");
        assert!(r.archetype("NoSuchType").is_none());
        assert!(r.archetype("Board").is_none(), "presentation-only row");
        let adr = r.archetype("ADR").expect("real type");
        assert!(
            crate::validate_document::validate_document(adr, "---\nid: A-1\n---\n# T\n").is_valid
        );
        assert!(
            !crate::validate_document::validate_document(adr, "---\nother: 1\n---\n# T\n").is_valid
        );
    }

    #[trace("FR-013-AC-21")]
    // a row with a carry-over key stays a registered type, and a row with a
    // retired field is still refused (FR-031-AC-5), not silently dropped.
    #[test]
    fn tc2213_carry_over_rows_stay_and_retired_rows_are_refused() {
        let parent = tmpdir("f4-owned-keys");
        let m = parent.join("m");
        write_f4_module(
            &m,
            "m",
            "archetypes:\n- name: Linked\n  allowed_links: [implements]\n- name: Roled\n  roles: [r]\n- name: Old\n  required_sections: [A]\n",
        );
        let outcome = load_module_set(&[&m]);
        assert!(
            outcome.failures.iter().any(|f| f.archetype == "Old"),
            "{:?}",
            outcome.failures
        );
        let names: Vec<&str> = outcome.modules[0]
            .archetypes
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(names, vec!["Linked", "Roled"]);
    }
}
