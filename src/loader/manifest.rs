//! `manifest.yaml` parser (FR-013 manifest section).
//!
//! Each module root contains a `manifest.yaml` enumerating its
//! archetypes. Only the fields we actually consume to load a module are
//! deserialized here — the rest (grammars, lint_rules, defaults) are
//! captured via `serde(flatten)` into a free-form map so authors can
//! evolve the manifest without breaking the loader.
//!
//! After the FR-031 unification (ADR 0003) there is **one** archetype
//! shape. A manifest entry MAY carry, all optional except `name`:
//!
//! - `frontmatter_schema_ref` — JSON Schema over the document frontmatter.
//! - `data_schema` — JSON Schema over the *extracted record*.
//! - `body_extraction` — the locator DSL (FR-011), driving both extract
//!   and `validate_document` (FR-032).
//! - carry-over fields: `defaults.id_pattern`, `allowed_links`,
//!   `has_plugin`, `grammar_ref`, and the raw object-type `construct`.
//!
//! Both `artifact_types:` and `object_types:` manifest sections (plus a
//! new `archetypes:` section) deserialize into the same [`Archetype`]
//! entry — the kind distinction is gone from the compiled model. The
//! retired fields `required_sections`, `variants`, and `template_ref`
//! (render removed) are **rejected** at load time (no
//! backward-compatibility layer, ADR 0003 / FR-031 / FR-035).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::loader::module_files::{read_module_file, ModuleFileError};
use crate::vocab::{EdgeTypeDef, RoleDef};

/// Authored source location of a declaration retained through manifest loading
/// and first-wins registry merging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclarationOrigin {
    pub path: PathBuf,
    /// One-based line of the smallest declaration key retained by the loader.
    pub line: usize,
}

/// Sidecar origins for declarations whose public value types intentionally
/// remain pure, serializable module data. Keeping source metadata here avoids
/// changing their YAML/JSON representation or forcing callers that construct a
/// `TraceabilityModel` in memory to invent a source file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ManifestOrigins {
    pub traceability: Option<DeclarationOrigin>,
    pub trace_targets: BTreeMap<String, DeclarationOrigin>,
    pub vocabulary_coverage: BTreeMap<String, DeclarationOrigin>,
    pub archetypes: BTreeMap<String, DeclarationOrigin>,
    pub selectors: BTreeMap<(String, String), DeclarationOrigin>,
    pub vocabularies: BTreeMap<String, DeclarationOrigin>,
}

impl ManifestOrigins {
    pub(crate) fn from_source(manifest: &Manifest, path: PathBuf, bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        let lines = source_lines(&text);
        let traceability = key_line(&lines, None, "traceability").map(|line| DeclarationOrigin {
            path: path.clone(),
            line,
        });
        let trace_targets = named_origins(
            &lines,
            Some("traceability"),
            "trace_targets",
            manifest
                .traceability
                .trace_targets
                .iter()
                .map(|item| item.name.as_str()),
            &path,
        );
        let vocabulary_coverage = named_origins(
            &lines,
            Some("traceability"),
            "vocabulary_coverage",
            manifest
                .traceability
                .vocabulary_coverage
                .iter()
                .map(|item| item.name.as_str()),
            &path,
        );
        let mut origins = Self {
            traceability,
            trace_targets,
            vocabulary_coverage,
            ..Self::default()
        };

        for (section, entries) in [
            ("artifact_types", &manifest.artifact_types),
            ("object_types", &manifest.object_types),
            ("archetypes", &manifest.archetypes),
        ] {
            for (name, origin) in named_origins(
                &lines,
                None,
                section,
                entries.iter().map(|item| item.name.as_str()),
                &path,
            ) {
                origins.archetypes.entry(name).or_insert(origin);
            }
        }

        if let Some((start, end, indent)) =
            section_range(&lines, Some("traceability"), "trace_targets")
        {
            let names = named_source_lines(&lines[start..end], indent);
            for (index, (name, name_line, item_indent)) in names.iter().enumerate() {
                let item_end = names
                    .get(index + 1)
                    .map(|(_, line, _)| line.saturating_sub(1))
                    .unwrap_or_else(|| lines[end - 1].number);
                for field in ["archetype", "section", "id_column"] {
                    if let Some(line) = lines.iter().find(|line| {
                        line.number > *name_line
                            && line.number <= item_end
                            && line.indent > *item_indent
                            && is_key(line.text, field)
                    }) {
                        origins.selectors.insert(
                            (name.clone(), field.to_string()),
                            DeclarationOrigin {
                                path: path.clone(),
                                line: line.number,
                            },
                        );
                    }
                }
            }
        }

        if let Some((start, end, indent)) =
            section_range(&lines, Some("traceability"), "vocabularies")
        {
            for line in &lines[start + 1..end] {
                if line.indent > indent {
                    if let Some(key) = mapping_key(line.text) {
                        origins
                            .vocabularies
                            .entry(key.to_string())
                            .or_insert_with(|| DeclarationOrigin {
                                path: path.clone(),
                                line: line.number,
                            });
                    }
                }
            }
        }
        origins
    }
}

#[derive(Debug)]
struct SourceLine<'a> {
    number: usize,
    indent: usize,
    text: &'a str,
}

fn source_lines(text: &str) -> Vec<SourceLine<'_>> {
    text.lines()
        .enumerate()
        .filter_map(|(index, raw)| {
            let text = raw.trim_start();
            (!text.is_empty() && !text.starts_with('#')).then_some(SourceLine {
                number: index + 1,
                indent: raw.len() - text.len(),
                text,
            })
        })
        .collect()
}

fn mapping_key(text: &str) -> Option<&str> {
    let text = text.strip_prefix("- ").unwrap_or(text);
    let (key, _) = text.split_once(':')?;
    (!key.is_empty() && !key.chars().any(char::is_whitespace)).then_some(key)
}

fn is_key(text: &str, key: &str) -> bool {
    mapping_key(text) == Some(key)
}

fn top_level_range(lines: &[SourceLine<'_>], key: &str) -> Option<(usize, usize, usize)> {
    let start = lines
        .iter()
        .position(|line| line.indent == 0 && is_key(line.text, key))?;
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.indent == 0 && !line.text.starts_with('-'))
        .map(|offset| start + 1 + offset)
        .unwrap_or(lines.len());
    Some((start, end, lines[start].indent))
}

fn section_range(
    lines: &[SourceLine<'_>],
    parent: Option<&str>,
    key: &str,
) -> Option<(usize, usize, usize)> {
    let (outer_start, outer_end) = match parent {
        Some(parent) => {
            let (start, end, _) = top_level_range(lines, parent)?;
            (start + 1, end)
        }
        None => (0, lines.len()),
    };
    let relative = lines[outer_start..outer_end]
        .iter()
        .position(|line| is_key(line.text, key))?;
    let start = outer_start + relative;
    let indent = lines[start].indent;
    let end = lines[start + 1..outer_end]
        .iter()
        .position(|line| line.indent <= indent && !line.text.starts_with('-'))
        .map(|offset| start + 1 + offset)
        .unwrap_or(outer_end);
    Some((start, end, indent))
}

fn key_line(lines: &[SourceLine<'_>], parent: Option<&str>, key: &str) -> Option<usize> {
    section_range(lines, parent, key).map(|(start, _, _)| lines[start].number)
}

fn named_source_lines(
    lines: &[SourceLine<'_>],
    section_indent: usize,
) -> Vec<(String, usize, usize)> {
    let candidates: Vec<&SourceLine<'_>> = lines
        .iter()
        .skip(1)
        .filter(|line| line.indent >= section_indent && is_key(line.text, "name"))
        .collect();
    let Some(item_indent) = candidates.iter().map(|line| line.indent).min() else {
        return Vec::new();
    };
    candidates
        .into_iter()
        .filter(|line| line.indent == item_indent)
        .filter_map(|line| {
            let text = line.text.strip_prefix("- ").unwrap_or(line.text);
            let (_, value) = text.split_once(':')?;
            let name = value
                .trim()
                .trim_matches(|ch| ch == '\'' || ch == '"')
                .to_string();
            (!name.is_empty()).then_some((name, line.number, line.indent))
        })
        .collect()
}

fn named_origins<'a>(
    lines: &[SourceLine<'_>],
    parent: Option<&str>,
    key: &str,
    expected: impl Iterator<Item = &'a str>,
    path: &Path,
) -> BTreeMap<String, DeclarationOrigin> {
    let expected: Vec<&str> = expected.collect();
    let Some((start, end, indent)) = section_range(lines, parent, key) else {
        return BTreeMap::new();
    };
    let found = named_source_lines(&lines[start..end], indent);
    expected
        .into_iter()
        .enumerate()
        .filter_map(|(index, expected_name)| {
            let (_, line, _) = found
                .iter()
                .find(|(name, _, _)| name == expected_name)
                .or_else(|| found.get(index))?;
            Some((
                expected_name.to_string(),
                DeclarationOrigin {
                    path: path.to_path_buf(),
                    line: *line,
                },
            ))
        })
        .collect()
}

/// Top-level `manifest.yaml` shape.
///
/// `name` is optional at the YAML layer — when absent, the loader
/// derives one from the parent directory and emits a
/// `Diagnostic::ManifestMissingName` (FR-014-AC-7).
///
/// Unknown top-level keys are refused (`deny_unknown_fields`): a key from a
/// newer engine must fail the module load, naming the key, rather than load
/// as if it were absent. Keys owned by other tools are declared below as
/// opaque values so they keep loading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Optional exact core record and domain profile selection (FR-069).
    #[serde(
        default,
        deserialize_with = "crate::concept::read_pin",
        skip_serializing_if = "Option::is_none"
    )]
    pub core_record: Option<crate::concept::RecordPin>,
    /// Manifest schema version; owned by the Filament module tooling
    /// (`filament-core-data`), opaque to this engine.
    #[serde(default)]
    pub manifest_version: Option<serde_yaml::Value>,
    /// Grammar declarations; owned by the Filament module tooling
    /// (`filament-core-data`), opaque to this engine.
    #[serde(default)]
    pub grammars: Option<serde_yaml::Value>,
    /// Document-kind declarations; owned by the Filament module tooling
    /// (`filament-core-data`), opaque to this engine.
    #[serde(default)]
    pub doc_kinds: Option<serde_yaml::Value>,
    /// Navigation declarations; owned by the Filament UI tooling, opaque to
    /// this engine.
    #[serde(default)]
    pub nav: Option<serde_yaml::Value>,
    /// Module dependency declarations; owned by the Filament semantic module
    /// manifest schema (`filament-core-data`), opaque to this engine.
    #[serde(default)]
    pub depends_on: Option<serde_yaml::Value>,
    /// State-schema declarations; owned by the Filament semantic module
    /// manifest schema (`filament-core-data`), opaque to this engine.
    #[serde(default)]
    pub state_schemas: Option<serde_yaml::Value>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub artifact_types: Vec<Archetype>,
    #[serde(default)]
    pub object_types: Vec<Archetype>,
    #[serde(default)]
    pub archetypes: Vec<Archetype>,
    /// Rights-aware clause-set files, resolved relative to the module root.
    /// The files are data; no domain vocabulary is compiled into the engine.
    #[serde(default, deserialize_with = "clause_set_paths")]
    pub clause_sets: Vec<String>,
    /// Crosswalk-set files, resolved relative to the module root (FR-101).
    #[serde(default, deserialize_with = "crosswalk_set_paths")]
    pub crosswalk_sets: Vec<String>,
    /// Declarative advisory lint rules (FR-036). Previously this key
    /// was inert; it is now typed — a malformed rule fails manifest
    /// parse like any other shape error.
    #[serde(default)]
    pub lint_rules: Vec<crate::lint::LintRule>,
    /// Mergeable edge-type registry (FR-040): verb → {description,
    /// category, optional inverse}. Merged across modules first-wins.
    #[serde(default)]
    pub edge_types: BTreeMap<String, EdgeTypeDef>,
    /// Mergeable role registry (FR-040): role name → {description}.
    /// Object types opt into roles via their `roles:` list; cross-domain
    /// `allowed_links` target roles instead of concrete type names.
    #[serde(default)]
    pub roles: BTreeMap<String, RoleDef>,
    /// Mergeable concrete-term lexicon (FR-043): term → {definition,
    /// optional category}. Merged across modules first-wins; the EARS
    /// object-aware vague-response check (FR-042) consumes the merged keys
    /// as accepted concrete objects, so the engine carries no hardcoded list.
    #[serde(default)]
    pub lexicon: BTreeMap<String, crate::vocab::LexiconTermDef>,
    /// Mergeable per-check grammar severity registry (FR-048):
    /// `<grammar>:<check>` → `off` | `warning` | `error`. Merged across
    /// modules first-wins; the grammar framework keys each emitted finding
    /// against the merged map, so a deployment can promote or suppress one
    /// check without a code change. A malformed entry (unknown level,
    /// non-string key) fails manifest parse like any other shape error.
    #[serde(default)]
    pub grammar_severity: BTreeMap<String, crate::grammar::GrammarSeverityLevel>,
    /// Mergeable observable-result verb registry (FR-047): verb →
    /// {definition, optional category}. Merged across modules first-wins and
    /// layered **over** the engine's built-in defaults, which stay at lowest
    /// precedence. The `ac` grammar's `unclassifiable` and `vacuous-outcome`
    /// checks consume the merged keys (CR-014), so the vocabulary is module
    /// data (ADR 0009).
    #[serde(default)]
    pub observable_verbs: BTreeMap<String, crate::vocab::ObservableVerbDef>,
    /// Mergeable vacuous-predicate registry (FR-047, CR-014): predicate →
    /// {definition, optional category}. Merged across modules first-wins and
    /// layered over the engine's built-in vacuity set. The `ac` grammar's
    /// `vacuous-outcome` check consumes the merged keys.
    #[serde(default)]
    pub vacuous_predicates: BTreeMap<String, crate::vocab::VacuousPredicateDef>,
    /// Mergeable property-idiom registry (FR-052): phrase → {definition,
    /// shape, optional category}. Merged across modules first-wins and layered
    /// **over** the engine's built-in idioms. The FR-052 property classifier
    /// consumes the merged entries as a label booster only — no finding is
    /// emitted on that path and `extractable` never depends on a declaration
    /// (FR-052-CON-4).
    #[serde(default)]
    pub property_idioms: BTreeMap<String, crate::vocab::PropertyIdiomDef>,
    /// Declarative traceability model (FR-050): which documents mint trace
    /// ids, which columns reference them, the status vocabulary, and the
    /// trace-tag grammar. Absent → the model is undeclared; malformed → module
    /// load fails like any other manifest shape error.
    #[serde(default)]
    pub traceability: crate::traceability::TraceabilityModel,
    /// The traceability declarations dropped while parsing, filled by
    /// [`parse_manifest`].
    #[serde(skip)]
    pub dropped_declarations: Vec<crate::traceability::DeclarationFailure>,
    /// Mergeable ambiguity lexicon (FR-056): term → {definition, optional
    /// category}. Merged first-wins and layered **over** the engine's built-in
    /// ambiguity terms, so a module extends the lexicon rather than replacing
    /// it — the `vacuous_predicates` arrangement (ADR 0009).
    #[serde(default)]
    pub ambiguity_terms: BTreeMap<String, crate::vocab::AmbiguityTermDef>,
    /// Mergeable verification-method catalog (FR-054): method id →
    /// {name, class, definition, evidence kind, applicability, tooling}.
    /// Merged across modules first-wins. The engine knows the entry *shape* and
    /// never the meaning of any value in it, so an external user's catalog
    /// drives their advice exactly as this ecosystem's drives ours.
    #[serde(default)]
    pub verification_catalog: BTreeMap<String, crate::vocab::VerificationMethodDef>,
    /// Mergeable evidence-kind registry (FR-106): kind → {description, facts}.
    /// Merged across modules first-wins. A type says with `provides` which
    /// kinds its records are, and a clause asks for a kind with `needs`.
    #[serde(default)]
    pub evidence_kinds: BTreeMap<String, crate::evidence_kinds::EvidenceKindDef>,
    /// The optional semantic module block (FR-069), kept raw: the semantic
    /// contract reads it in its own refusal order.
    #[serde(default)]
    pub semantic: Option<Value>,
    /// Named, versioned advisory language profiles (FR-074). The map key is
    /// the profile id; thresholds and vocabulary live in the typed body.
    #[serde(default)]
    pub plain_language_profiles: BTreeMap<String, crate::plain_language::PlainLanguageProfile>,
}

impl Manifest {
    /// Iterate every declared archetype across all manifest sections in
    /// declaration order (`artifact_types`, then `object_types`, then
    /// `archetypes`). After FR-031 they compile through one path.
    ///
    /// An entry identical to an earlier one is the same archetype declared in
    /// two blocks, and is yielded once; registering it twice would report the
    /// module as a duplicate of itself. Two entries that share a name but
    /// differ are both yielded, so the collision stays visible.
    ///
    /// An `archetypes` entry that declares no quire-owned key is a Filament
    /// presentation row, not a type (FR-013-AC-21): it is never yielded, so it
    /// neither registers an accept-anything type nor collides with the
    /// same-named `artifact_types`/`object_types` entry it presents.
    pub fn all_archetypes(&self) -> impl Iterator<Item = &Archetype> {
        let mut seen: Vec<&Archetype> = Vec::new();
        self.artifact_types
            .iter()
            .chain(self.object_types.iter())
            .chain(self.archetypes.iter().filter(|a| a.declares_quire_key()))
            .filter(move |a| {
                let repeat = seen.contains(a);
                if !repeat {
                    seen.push(a);
                }
                !repeat
            })
    }

    /// The manifest section that declares `a`, for naming it in a refusal path.
    pub fn section_of(&self, a: &Archetype) -> &'static str {
        if self.artifact_types.contains(a) {
            "artifact_types"
        } else if self.object_types.contains(a) {
            "object_types"
        } else {
            "archetypes"
        }
    }
}

/// One unified archetype entry (FR-031). Every field except `name` is
/// optional; validatability/extractability is derived downstream from
/// which parts are present.
///
/// `body_extraction` is validated at load time (FR-011-AC-6/7/8) and
/// the retired `required_sections`/`variants`/`template_ref` fields are
/// rejected (`retired_field`) — each surfaces as `ArchetypeLoadFailure`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Archetype {
    pub name: String,
    #[serde(default)]
    pub frontmatter_schema_ref: Option<PathBuf>,
    #[serde(default)]
    pub data_schema: Option<Value>,
    #[serde(default)]
    pub body_extraction: Option<crate::extract::dsl::ExtractionDsl>,
    /// `record_validation: { schema, locate_absence_at }` — FR-069 located
    /// record validation. Kept raw: its shape is checked, and every refusal
    /// named, by the loader (`loader::record_validation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_validation: Option<Value>,
    /// The first of [`NULL_REFUSED_KEYS`] this entry authored as an explicit
    /// `null`, which serde reads as absent. Filled by [`parse_manifest`] from
    /// the raw document; the loader refuses the archetype for it (PLAT-1484).
    #[serde(skip)]
    pub null_key: Option<&'static str>,
    /// Free-form passthrough for carry-over fields (`grammar_ref`,
    /// `allowed_links`, `has_plugin`, `defaults`, `construct`) and the retired fields
    /// the loader rejects.
    #[serde(flatten)]
    pub extras: Map<String, Value>,
}

/// The archetype keys whose authoritative schema type is not null (objects for
/// `data_schema`, `body_extraction`, `record_validation` and `defaults`;
/// strings for `grammar_ref` and `frontmatter_schema_ref`; an array for
/// `roles`; an array or object for `allowed_links`), so an authored `null` is
/// a mistake and not "absent". `construct` is deliberately not listed: FR-031-AC-7 carries it
/// raw (a `construct: null` is returned as `Some(Null)`), and the construct
/// declaration is owned downstream.
const NULL_REFUSED_KEYS: [&str; 8] = [
    "data_schema",
    "body_extraction",
    "frontmatter_schema_ref",
    "record_validation",
    "grammar_ref",
    "defaults",
    "allowed_links",
    "roles",
];

impl Archetype {
    /// Whether the entry declares any key the engine owns: a validation part
    /// (`frontmatter_schema_ref`, `data_schema`, `body_extraction`,
    /// `grammar_ref`), an FR-031 carry-over key (`allowed_links`, `roles`,
    /// `defaults.id_pattern`, `has_plugin`, `construct`) or a retired field
    /// (`required_sections`, `variants`, `template_ref`). An entry with none is
    /// a Filament presentation row.
    pub fn declares_quire_key(&self) -> bool {
        const OWNED: [&str; 9] = [
            "grammar_ref",
            "allowed_links",
            "roles",
            "provides",
            "has_plugin",
            "construct",
            "required_sections",
            "variants",
            "template_ref",
        ];
        let defaults_id_pattern = self
            .extras
            .get("defaults")
            .and_then(|d| d.get("id_pattern"))
            .is_some();
        self.frontmatter_schema_ref.is_some()
            || self.data_schema.is_some()
            || self.body_extraction.is_some()
            || self.record_validation.is_some()
            || self.null_key.is_some()
            || OWNED.iter().any(|k| self.extras.contains_key(*k))
            || defaults_id_pattern
    }

    /// Reject the retired `required_sections` / `variants` / `template_ref`
    /// fields with a caller-facing reason (no backward-compatibility layer
    /// — ADR 0003, render removed). Returns the offending field name on
    /// rejection.
    pub fn retired_field(&self) -> Option<&'static str> {
        if self.extras.contains_key("required_sections") {
            Some("required_sections")
        } else if self.extras.contains_key("variants") {
            Some("variants")
        } else if self.extras.contains_key("template_ref") {
            Some("template_ref")
        } else {
            None
        }
    }

    /// Extract the carry-over fields from `extras` (FR-031-AC-3).
    #[implements("FR-031-AC-3")]
    pub fn carry_over(&self) -> crate::loader::compile::ArchetypeCarryOver {
        let id_pattern = self
            .extras
            .get("defaults")
            .and_then(|d| d.get("id_pattern"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        // `allowed_links` accepts the legacy flat-array form (normalized
        // to `{verb: ["*"]}`) or the FR-040 map form (verb → targets).
        let allowed_links = crate::vocab::normalize_allowed_links(self.extras.get("allowed_links"));
        // `roles` — capability tags this object type opts into (FR-040).
        let roles = self
            .extras
            .get("roles")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let has_plugin = self
            .extras
            .get("has_plugin")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let grammar_ref = self
            .extras
            .get("grammar_ref")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        // `construct` — kept raw; filament-core-data owns its meaning.
        let construct = self.extras.get("construct").cloned();
        crate::loader::compile::ArchetypeCarryOver {
            core_record: None,
            id_pattern,
            allowed_links,
            roles,
            provides: crate::evidence_kinds::Provides::new(),
            has_plugin,
            grammar_ref,
            construct,
        }
    }
}

/// Parse a `manifest.yaml` document from `bytes`.
///
/// Returns the typed [`Manifest`] or a `String` error message suitable
/// for wrapping in `QuireError::ManifestError`.
#[implements("FR-074-AC-7", "FR-106-AC-1")]
pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    refuse_repeated_keys(bytes)?;
    let (mut manifest, section_errors) = deserialize_manifest(bytes)?;
    note_explicit_nulls(bytes, &mut manifest)?;
    check_grammar_severity_keys(&manifest)?;
    // FR-050-AC-2: a declaration that cannot be executed is dropped alone.
    manifest.dropped_declarations = section_errors;
    manifest
        .dropped_declarations
        .extend(manifest.traceability.prune());
    // FR-054-AC-5: a catalog entry that cannot say what it is advises nothing,
    // and would otherwise sit in the merged registry looking like data.
    for (id, method) in &manifest.verification_catalog {
        if let Some(field) = method.empty_field() {
            return Err(format!(
                "verification_catalog entry '{id}' has an empty `{field}`"
            ));
        }
    }
    // FR-106-AC-1: a kind that cannot say what it shows is no kind.
    for (kind, def) in &manifest.evidence_kinds {
        if !crate::evidence_kinds::is_name(kind) {
            return Err(format!(
                "evidence_kinds entry {kind:?}: a kind is {}",
                crate::evidence_kinds::A_NAME
            ));
        }
        if let Some(part) = def.empty_part() {
            return Err(format!("evidence_kinds entry '{kind}' has {part}"));
        }
    }
    for (id, profile) in &manifest.plain_language_profiles {
        profile.validate(id)?;
    }
    Ok(manifest)
}

/// Refuse a manifest that gives a key twice in one mapping. Without this only
/// a repeated field is an error: of two equal entries of a map the reader keeps
/// the last. The reader of `kind_targets` keeps both and names them itself.
#[implements("FR-013-AC-23")]
fn refuse_repeated_keys(bytes: &[u8]) -> Result<(), String> {
    use crate::parser::repeated_keys::{keys_repeated_in, refusal};

    keys_repeated_in(bytes, 1)?
        .iter()
        .find(|key| !key.path.contains("].kind_targets."))
        .map_or(Ok(()), |key| Err(refusal(key)))
}

/// Deserialize the manifest. A traceability entry that cannot be deserialized
/// is one dropped declaration, and a `traceability:` section whose shape cannot
/// be deserialized is one dropped declaration: the module loads with an empty
/// model and the failure names the deserialization error. A key the engine does
/// not know, at any depth of the section, is a manifest from a newer engine and
/// fails the load loud, naming the key (FR-013-AC-19).
fn deserialize_manifest(
    bytes: &[u8],
) -> Result<(Manifest, Vec<crate::traceability::DeclarationFailure>), String> {
    use crate::traceability::{DeclarationFailure, DeclarationKind, TraceabilityModel};

    let first = match serde_yaml::from_slice::<Manifest>(bytes) {
        Ok(manifest) => return Ok((manifest, Vec::new())),
        Err(error) => error.to_string(),
    };
    let Ok(mut raw) = serde_yaml::from_slice::<serde_yaml::Value>(bytes) else {
        return Err(first);
    };
    let Some(mut section) = raw
        .as_mapping_mut()
        .and_then(|mapping| mapping.remove("traceability"))
    else {
        return Err(first);
    };
    // A key the engine does not know is named whatever shape errors precede it.
    if let Some(key) = unknown_section_key(&section) {
        return Err(format!(
            "unknown field `{key}` in the `traceability:` section"
        ));
    }
    let Some(mut dropped) = drop_unreadable_entries(&mut section) else {
        return Err(first);
    };
    let model = match serde_yaml::from_value::<TraceabilityModel>(section) {
        Ok(model) => model,
        // A key the engine does not know in a nested mapping is a manifest from
        // a newer engine too.
        Err(section_error) if is_unknown_key(&section_error.to_string()) => {
            return Err(format!("{section_error} in the `traceability:` section"))
        }
        Err(section_error) => {
            dropped = vec![DeclarationFailure {
                kind: DeclarationKind::TraceabilitySection,
                item: "traceability".to_string(),
                reason: format!("traceability: the section cannot be read: {section_error}"),
                required_relation_cause: None,
            }];
            TraceabilityModel::default()
        }
    };
    if dropped.is_empty() {
        return Err(first);
    }
    let mut manifest = serde_yaml::from_value::<Manifest>(raw).map_err(|_| first)?;
    manifest.traceability = model;
    Ok((manifest, dropped))
}

/// The first key of a raw `traceability:` section the engine does not know.
fn unknown_section_key(section: &serde_yaml::Value) -> Option<String> {
    section
        .as_mapping()?
        .keys()
        .map(|key| {
            key.as_str()
                .map_or_else(|| format!("{key:?}"), str::to_string)
        })
        .find(|key| !crate::traceability::SECTION_KEYS.contains(&key.as_str()))
}

/// Whether a deserialization error names a key the engine does not know.
fn is_unknown_key(error: &str) -> bool {
    error.contains("unknown field")
}

/// Remove the list entries of a raw `traceability:` section that cannot be
/// deserialized, reporting each by name. `None` when an entry holds a key the
/// engine does not know.
fn drop_unreadable_entries(
    section: &mut serde_yaml::Value,
) -> Option<Vec<crate::traceability::DeclarationFailure>> {
    use crate::traceability as t;
    use serde_yaml::Value;

    fn readable<T: serde::de::DeserializeOwned>(entry: &Value) -> Result<(), String> {
        serde_yaml::from_value::<T>(entry.clone())
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    type Reader = fn(&Value) -> Result<(), String>;
    let lists: [(&str, t::DeclarationKind, &str, Reader); 19] = [
        (
            "trace_targets",
            t::DeclarationKind::TraceTarget,
            "name",
            readable::<t::TraceTarget>,
        ),
        (
            "table_assertions",
            t::DeclarationKind::TableAssertion,
            "name",
            readable::<t::TableAssertion>,
        ),
        (
            "document_references",
            t::DeclarationKind::DocumentReference,
            "name",
            readable::<t::DocumentReference>,
        ),
        (
            "obligations",
            t::DeclarationKind::Obligation,
            "name",
            readable::<t::ObligationSource>,
        ),
        (
            "required_relations",
            t::DeclarationKind::RequiredRelation,
            "name",
            readable::<t::RequiredRelation>,
        ),
        (
            "vocabulary_coverage",
            t::DeclarationKind::VocabularyCoverage,
            "name",
            readable::<t::VocabularyCoverage>,
        ),
        (
            "carried_fields",
            t::DeclarationKind::CarriedField,
            "name",
            readable::<t::CarriedField>,
        ),
        (
            "field_consistency",
            t::DeclarationKind::FieldConsistency,
            "name",
            readable::<t::FieldConsistency>,
        ),
        (
            "required_fields",
            t::DeclarationKind::RequiredField,
            "name",
            readable::<t::RequiredField>,
        ),
        (
            "vocabulary",
            t::DeclarationKind::Vocabulary,
            "name",
            readable::<t::VocabularyRule>,
        ),
        (
            "field_limits",
            t::DeclarationKind::FieldLimit,
            "name",
            readable::<t::FieldLimit>,
        ),
        (
            "row_order",
            t::DeclarationKind::RowOrder,
            "name",
            readable::<t::RowOrder>,
        ),
        (
            "link_agreement",
            t::DeclarationKind::LinkAgreement,
            "name",
            readable::<t::LinkAgreement>,
        ),
        (
            "row_names",
            t::DeclarationKind::RowNames,
            "name",
            readable::<t::RowNames>,
        ),
        (
            "single_owner",
            t::DeclarationKind::SingleOwner,
            "name",
            readable::<t::SingleOwner>,
        ),
        (
            "described_fields",
            t::DeclarationKind::DescribedField,
            "name",
            readable::<t::DescribedField>,
        ),
        (
            "flow_rules",
            t::DeclarationKind::FlowRule,
            "name",
            readable::<t::FlowRule>,
        ),
        (
            "remediations",
            t::DeclarationKind::Remediation,
            "name",
            readable::<t::FlowRemediation>,
        ),
        (
            "trace_id_qualifiers",
            t::DeclarationKind::TraceIdQualifier,
            "prefix",
            readable::<t::TraceIdQualifier>,
        ),
    ];
    let mut dropped = Vec::new();
    let Some(mapping) = section.as_mapping_mut() else {
        return Some(dropped);
    };
    for (key, kind, name_key, read) in lists {
        if let Some(Value::Sequence(entries)) = mapping.get_mut(key) {
            retain_readable(entries, key, kind, name_key, read, &mut dropped)?;
        }
    }
    if let Some(Value::Mapping(tags)) = mapping.get_mut("trace_tags") {
        for key in ["markers", "implements", "formalizes"] {
            if let Some(Value::Sequence(entries)) = tags.get_mut(key) {
                let read = readable::<t::TraceMarkerForm>;
                let kind = t::DeclarationKind::TraceTag;
                retain_readable(entries, key, kind, "name", read, &mut dropped)?;
            }
        }
    }
    Some(dropped)
}

/// Keep the entries `read` accepts; report each other by its `name_key`.
fn retain_readable(
    entries: &mut Vec<serde_yaml::Value>,
    key: &str,
    kind: crate::traceability::DeclarationKind,
    name_key: &str,
    read: fn(&serde_yaml::Value) -> Result<(), String>,
    dropped: &mut Vec<crate::traceability::DeclarationFailure>,
) -> Option<()> {
    let mut kept = Vec::new();
    for (index, entry) in std::mem::take(entries).into_iter().enumerate() {
        match read(&entry) {
            Ok(()) => kept.push(entry),
            Err(reason) if is_unknown_key(&reason) => return None,
            Err(reason) => dropped.push(crate::traceability::DeclarationFailure {
                kind,
                item: entry
                    .get(name_key)
                    .and_then(serde_yaml::Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .map_or_else(|| format!("#{}", index + 1), str::to_string),
                reason: format!("traceability: {key} entry cannot be read: {reason}"),
                required_relation_cause: (kind
                    == crate::traceability::DeclarationKind::RequiredRelation)
                    .then_some(crate::traceability::RequiredRelationDropCause::InvalidDeclaration),
            }),
        }
    }
    *entries = kept;
    Some(())
}

/// serde folds an authored `key: null` into "absent" for every optional
/// archetype key and for `semantic`, so the loader would accept what the
/// authoritative module-manifest schema refuses (PLAT-1484). Read the raw
/// document once more: a null `semantic` fails the manifest, and a null
/// archetype key is recorded on its entry for the loader to refuse by name.
fn note_explicit_nulls(bytes: &[u8], manifest: &mut Manifest) -> Result<(), String> {
    let Ok(raw) = serde_yaml::from_slice::<serde_yaml::Value>(bytes) else {
        return Ok(());
    };
    if matches!(raw.get("semantic"), Some(serde_yaml::Value::Null)) {
        return Err(
            "semantic.invalid-value: semantic: the semantic block must be a mapping or omitted, not null"
                .to_string(),
        );
    }
    for (section, entries) in [
        ("artifact_types", &mut manifest.artifact_types),
        ("object_types", &mut manifest.object_types),
        ("archetypes", &mut manifest.archetypes),
    ] {
        let Some(raw_entries) = raw.get(section).and_then(serde_yaml::Value::as_sequence) else {
            continue;
        };
        for (entry, raw_entry) in entries.iter_mut().zip(raw_entries) {
            entry.null_key = NULL_REFUSED_KEYS
                .into_iter()
                .find(|key| matches!(raw_entry.get(*key), Some(serde_yaml::Value::Null)));
        }
    }
    Ok(())
}

/// Deserialize `clause_sets` as a list of strings (FR-083-AC-1).
fn clause_set_paths<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    set_paths(deserializer, "clause_sets")
}

/// Deserialize `crosswalk_sets` as a list of strings (FR-101-AC-2).
fn crosswalk_set_paths<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    set_paths(deserializer, "crosswalk_sets")
}

/// Deserialize a list of path strings. YAML stringifies a bare scalar entry
/// (`- 1`) instead of failing, so each entry is checked to be a string node.
fn set_paths<'de, D>(deserializer: D, key: &str) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    let items = Vec::<serde_yaml::Value>::deserialize(deserializer)?;
    items
        .into_iter()
        .map(|item| match item {
            serde_yaml::Value::String(path) => Ok(path),
            other => Err(D::Error::custom(format!(
                "{key} entries must be path strings, found {other:?}"
            ))),
        })
        .collect()
}

/// Reject a malformed `grammar_severity` key (FR-048-AC-8). The level side is
/// already contracted by [`crate::grammar::GrammarSeverityLevel`]'s enum
/// deserializer; the key side is not, because YAML stringifies a non-string
/// scalar key (`12:`) instead of failing. A well-formed key is exactly
/// `<grammar>:<check>` — two non-empty, whitespace-free halves.
fn check_grammar_severity_keys(manifest: &Manifest) -> Result<(), String> {
    for key in manifest.grammar_severity.keys() {
        if crate::grammar::is_non_registrable_key(key) {
            return Err(format!(
                "grammar_severity key '{key}' is refused: that result is never configurable"
            ));
        }
        if !crate::grammar::is_severity_key(key) {
            return Err(format!(
                "grammar_severity key '{key}' is malformed: expected '<grammar>:<check>'"
            ));
        }
    }
    Ok(())
}

/// Read + parse `manifest.yaml` from `module_root`.
pub fn load_manifest(module_root: &Path) -> Result<Manifest, String> {
    load_manifest_with_origins(module_root)
        .map(|(manifest, _)| manifest)
        .map_err(|e| e.reason)
}

/// Why a `manifest.yaml` could not be loaded, with the `version` it declares
/// (when it parses as YAML at all) so the error can name the module version.
pub(crate) struct ManifestReadError {
    pub reason: String,
    pub version: Option<String>,
}

/// The `version` a manifest's bytes declare, read without the typed shape so
/// it is available even when the typed parse fails.
pub(crate) fn declared_version(bytes: &[u8]) -> Option<String> {
    let doc = serde_yaml::from_slice::<Value>(bytes).ok()?;
    doc.get("version")?.as_str().map(str::to_owned)
}

/// Read a manifest together with the authored declaration origins used by
/// configuration diagnostics.
#[implements("FR-013-AC-26")]
pub(crate) fn load_manifest_with_origins(
    module_root: &Path,
) -> Result<(Manifest, ManifestOrigins), ManifestReadError> {
    let manifest_path = module_root.join("manifest.yaml");
    let bytes = read_module_file(module_root, "manifest.yaml").map_err(|error| {
        let reason = match error {
            ModuleFileError::Leaves { .. } => error.to_string(),
            ModuleFileError::Unreadable { source, .. } => {
                format!("could not read {}: {source}", manifest_path.display())
            }
        };
        ManifestReadError {
            reason,
            version: None,
        }
    })?;
    let manifest = parse_manifest(&bytes).map_err(|reason| ManifestReadError {
        reason,
        version: declared_version(&bytes),
    })?;
    let origins = ManifestOrigins::from_source(&manifest, manifest_path, &bytes);
    Ok((manifest, origins))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use std::fs;
    use std::path::PathBuf;

    fn tmpdir(suffix: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "quire-rs-manifest-test-{}-{suffix}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("mkdir");
        p
    }

    #[trace("FR-013-AC-23")]
    #[test]
    fn the_typed_reader_refuses_a_repeated_field() {
        let once = b"name: m\nversion: 0.1.0\n";
        let twice = b"name: m\nversion: 0.1.0\nversion: 0.2.0\n";
        assert!(serde_yaml::from_slice::<Manifest>(once).is_ok());
        let error = serde_yaml::from_slice::<Manifest>(twice).expect_err("refused");
        assert!(error.to_string().contains("version"), "{error}");
        // The first reader of the bytes names both lines.
        let error = parse_manifest(twice).expect_err("refused");
        assert!(error.contains("on line 2 and again on line 3"), "{error}");
    }

    #[test]
    fn parses_artifact_types() {
        let yaml = br#"
name: spec-artifacts-iso
version: 0.1.0
description: ISO artifacts
artifact_types:
- name: FR
  frontmatter_schema_ref: schemas/fr-frontmatter.schema.json
- name: NFR
  frontmatter_schema_ref: schemas/nfr-frontmatter.schema.json
"#;
        let m = parse_manifest(yaml).expect("parse");
        assert_eq!(m.name.as_deref(), Some("spec-artifacts-iso"));
        assert_eq!(m.artifact_types.len(), 2);
        assert_eq!(m.artifact_types[0].name, "FR");
        assert_eq!(
            m.artifact_types[0].frontmatter_schema_ref,
            Some(PathBuf::from("schemas/fr-frontmatter.schema.json"))
        );
    }

    #[test]
    fn template_ref_is_a_retired_field() {
        // template_ref now lands in `extras` (flatten) and is rejected
        // by retired_field — the render feature is removed.
        let yaml = br#"
name: m
artifact_types:
- name: FR
  template_ref: templates/fr.md.j2
  frontmatter_schema_ref: schemas/fr.json
"#;
        let m = parse_manifest(yaml).expect("parse");
        let a = &m.artifact_types[0];
        assert!(a.extras.contains_key("template_ref"));
        assert_eq!(a.retired_field(), Some("template_ref"));
    }

    #[test]
    fn name_is_optional_when_yaml_omits_it() {
        let yaml = br#"
version: 0.1.0
artifact_types: []
"#;
        let m = parse_manifest(yaml).expect("parse");
        assert!(m.name.is_none());
        assert_eq!(m.version.as_deref(), Some("0.1.0"));
    }

    #[test]
    fn parses_object_types() {
        let yaml = br#"
name: ix-spec-objects
object_types:
- name: domain
  data_schema:
    type: object
"#;
        let m = parse_manifest(yaml).expect("parse");
        assert_eq!(m.object_types.len(), 1);
        assert_eq!(m.object_types[0].name, "domain");
        assert!(m.object_types[0].data_schema.is_some());
    }

    #[test]
    fn extras_are_captured_via_flatten() {
        let yaml = br#"
name: m
artifact_types:
- name: FR
  frontmatter_schema_ref: s/fr.json
  grammar_ref: iso-spec-core
  defaults:
    id_pattern: FR-{next:03d}
"#;
        let m = parse_manifest(yaml).expect("parse");
        let a = &m.artifact_types[0];
        assert!(a.extras.contains_key("grammar_ref"));
        assert!(a.extras.contains_key("defaults"));
    }

    #[test]
    fn load_manifest_reads_disk() {
        let root = tmpdir("disk");
        fs::write(
            root.join("manifest.yaml"),
            "name: disk-mod\nartifact_types: []\n",
        )
        .unwrap();
        let m = load_manifest(&root).expect("load");
        assert_eq!(m.name.as_deref(), Some("disk-mod"));
    }

    #[test]
    fn declaration_origins_retain_model_entries_and_selector_lines() {
        let yaml = br#"name: located
archetypes:
- name: FR
traceability:
  trace_targets:
  - name: acceptance-criterion
    archetype: FR
    section: Acceptance Criteria
    id_column: ID
  vocabularies:
    test_type: [Unit]
  vocabulary_coverage:
  - name: quality
    from: FR
    field: quality
    check: unowned-quality
"#;
        let manifest = parse_manifest(yaml).expect("parse");
        let path = PathBuf::from("/modules/located/manifest.yaml");
        let origins = ManifestOrigins::from_source(&manifest, path.clone(), yaml);

        assert_eq!(origins.traceability.as_ref().map(|o| o.line), Some(4));
        assert_eq!(
            origins
                .trace_targets
                .get("acceptance-criterion")
                .unwrap_or_else(|| panic!("missing target origin: {origins:#?}"))
                .line,
            6
        );
        assert_eq!(origins.vocabulary_coverage["quality"].line, 13);
        assert_eq!(origins.archetypes["FR"].line, 3);
        assert_eq!(
            origins.selectors[&("acceptance-criterion".into(), "archetype".into())].line,
            7
        );
        assert_eq!(
            origins.selectors[&("acceptance-criterion".into(), "section".into())].line,
            8
        );
        assert_eq!(
            origins.selectors[&("acceptance-criterion".into(), "id_column".into())].line,
            9
        );
        assert_eq!(origins.vocabularies["test_type"].line, 11);
        assert!(origins
            .trace_targets
            .values()
            .all(|origin| origin.path == path));
    }
}
