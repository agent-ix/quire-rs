//! Canonical one-document Filament extraction (FR-045).
//!
//! This module is intentionally a pure boundary: callers provide the markdown
//! document and ObjectType snapshots, and the engine returns core-data-shaped
//! JSON records. It does not load registries, perform I/O, or reach into any
//! Filament runtime service.

use ix_trace_rs::implements;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::QuireError;
use crate::extract::dsl::{validate_dsl, ExtractionDsl};
use crate::loader::compile::{
    compile_schema_recording, property_field_reference_paths, CompiledPropertyFieldReference,
    FileRefs,
};
use crate::parser::FrontmatterStatus;
use crate::semantic::resolver::compile_with_settings;
use crate::semantic::{EdgeVerb, RelationVocabulary, FIELD_LINKS_TOKEN, RELATIONSHIPS_TOKEN};
use crate::validate_document::property_field_reference_findings;
use crate::vocab::AllowedLinks;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilamentExtractionInput {
    #[serde(rename = "project_id", alias = "projectId")]
    pub project_id: String,
    #[serde(rename = "document_id", alias = "documentId")]
    pub document_id: String,
    #[serde(rename = "artifact_id", alias = "artifactId", default)]
    pub artifact_id: Option<String>,
    #[serde(rename = "rel_path", alias = "relPath")]
    pub rel_path: String,
    pub markdown: String,
    #[serde(rename = "repo_name", alias = "repoName")]
    pub repo_name: String,
    /// GitHub-style organization that owns the repository, sourced by the
    /// consumer from the repo's git remote. Required and never defaulted: the
    /// extractor is pure mechanism and must not invent an org (the caller owns
    /// the fallback policy), so a missing `org` is a deserialization error.
    pub org: String,
    #[serde(rename = "object_types", alias = "objectTypes", default)]
    pub object_types: Vec<FilamentObjectType>,
    /// The merged verb registry for semantic relationships in this request.
    #[serde(rename = "edgeTypes", default, skip_serializing_if = "Option::is_none")]
    pub edge_types: Option<BTreeMap<String, EdgeVerb>>,
    /// The bundle-wide name index for FR-070 type resolution, supplied by
    /// the caller (FR-072 Inputs). Absent means an empty index: every
    /// non-kernel, non-import token resolves as `unresolved` with reason
    /// `no-bundle-index`.
    #[serde(
        rename = "semantic_bundle",
        alias = "semanticBundle",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub semantic_bundle: Option<crate::semantic::BundleIndex>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilamentObjectType {
    /// Exact module pin, resolved against the same profiles as the registry.
    #[serde(
        default,
        alias = "coreRecord",
        deserialize_with = "crate::concept::read_pin",
        skip_serializing_if = "Option::is_none"
    )]
    pub core_record: Option<crate::concept::RecordPin>,
    pub name: String,
    #[serde(default)]
    pub schema: Option<Value>,
    #[serde(alias = "dataSchema", default)]
    pub data_schema: Option<Value>,
    #[serde(rename = "allowed_links", alias = "allowedLinks", default)]
    pub allowed_links: Option<Value>,
    /// The role names declared by this object type's owning module.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    #[serde(rename = "body_extraction", alias = "bodyExtraction", default)]
    pub body_extraction: Option<Value>,
    #[serde(rename = "has_plugin", alias = "hasPlugin", default)]
    pub has_plugin: bool,
    #[serde(rename = "module_id", alias = "moduleId", default)]
    pub module_id: Option<String>,
    /// The module's semantic context (FR-069 Inputs), supplied by the
    /// registry owner (`agent-ix/filament-core-service#23`) with the data
    /// schema already inline. Absent for modules without a `semantic` block.
    #[serde(default)]
    pub semantic: Option<SemanticSnapshot>,
}

/// The `semantic` context carried on a Filament ObjectType snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticSnapshot {
    #[serde(rename = "contractVersion", alias = "contract_version")]
    pub contract_version: String,
    pub package: String,
    #[serde(default)]
    pub exports: Vec<String>,
    #[serde(default)]
    pub imports: BTreeMap<String, String>,
    /// The module `semantic.mappings`; FR-075 features are gated on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<String>,
    /// The object type's construct `references`, which admit FR-075
    /// declaration references.
    #[serde(
        rename = "constructReferences",
        alias = "construct_references",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub construct_references: Option<crate::semantic::ConstructReferences>,
}

impl FilamentObjectType {
    fn data_schema(&self) -> Value {
        self.data_schema
            .clone()
            .or_else(|| self.schema.clone())
            .unwrap_or_else(|| json!({"type": "object"}))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreExtractionResult {
    #[serde(rename = "documentId")]
    pub document_id: String,
    #[serde(rename = "artifactId")]
    pub artifact_id: Option<String>,
    #[serde(rename = "objectTypes")]
    pub object_types: Vec<CoreObjectTypeRecord>,
    pub nodes: Vec<CoreGraphNodeRef>,
    pub edges: Vec<CoreGraphEdgeRef>,
    pub diagnostics: Vec<CoreExtractionDiagnostic>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreObjectTypeRecord {
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub name: String,
    #[serde(rename = "schemaJson")]
    pub schema_json: String,
    #[serde(rename = "allowedLinksJson")]
    pub allowed_links_json: String,
    #[serde(rename = "bodyExtractionJson")]
    pub body_extraction_json: Option<String>,
    #[serde(rename = "hasPlugin")]
    pub has_plugin: bool,
    #[serde(rename = "moduleId")]
    pub module_id: Option<String>,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreGraphNodeRef {
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "documentId")]
    pub document_id: String,
    #[serde(rename = "artifactId")]
    pub artifact_id: Option<String>,
    #[serde(rename = "objectType")]
    pub object_type: String,
    pub name: String,
    #[serde(rename = "ref")]
    pub ref_: String,
    #[serde(rename = "dataJson")]
    pub data_json: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreGraphEdgeRef {
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "sourceRef")]
    pub source_ref: String,
    #[serde(rename = "targetRef")]
    pub target_ref: String,
    #[serde(rename = "edgeType")]
    pub edge_type: String,
    #[serde(rename = "dataJson")]
    pub data_json: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreExtractionDiagnostic {
    pub code: String,
    pub message: String,
    pub severity: String,
    #[serde(rename = "objectType")]
    pub object_type: Option<String>,
    /// Source locus of a semantic diagnostic (FR-072); absent for every
    /// pre-existing diagnostic, so their bytes are unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locus: Option<DiagnosticLocus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticLocus {
    pub path: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone)]
struct CompiledObjectType {
    snapshot: FilamentObjectType,
    schema: Value,
    /// Pre-compiled validator when the schema resolves through the vendored
    /// semantic-core bundle (FR-069); otherwise compiled on use.
    validator: Option<std::sync::Arc<jsonschema::Validator>>,
    body_extraction: Option<ExtractionDsl>,
    property_field_references: Vec<CompiledPropertyFieldReference>,
}

#[derive(Debug, Clone, PartialEq)]
struct GraphNode {
    object_type: String,
    name: String,
    data: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
struct GraphEdge {
    source_ref: String,
    edge_type: String,
    target_ref: String,
    metadata: Map<String, Value>,
}

/// Implements: FR-046
#[implements("FR-045-AC-7")]
pub fn extract_filament_core(input: FilamentExtractionInput) -> CoreExtractionResult {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    let (header, status) = crate::parser::parse_header_status(&input.markdown);
    let Some(header) = header else {
        return match status {
            FrontmatterStatus::Malformed => malformed_frontmatter_result(input),
            FrontmatterStatus::Absent | FrontmatterStatus::Present => {
                absent_frontmatter_result(input)
            }
        };
    };
    let doc = crate::parse_body(&input.markdown, &header);
    let body = &input.markdown[crate::parser::body_offset_in(&input.markdown, &header)..];
    let frontmatter = header.frontmatter;
    let (compiled, refused) = compile_object_type_snapshots(&input.object_types, &mut diagnostics);
    let object_type_records = object_type_records(&input.project_id, &input.object_types);
    let object_name = frontmatter
        .get("object")
        .and_then(Value::as_str)
        .map(str::to_string);

    let pin_for = |key: &str| {
        let name = frontmatter.get(key)?.as_str()?;
        compiled.get(name)?.snapshot.core_record
    };
    let pin = crate::concept::select_profile(pin_for("type"), pin_for("object"));
    errors.extend(
        crate::concept::validate_filament_record(&frontmatter, pin)
            .into_iter()
            .map(|err| err.message),
    );

    let mut nodes = Vec::new();
    let mut tier_edges = Vec::new();

    if let Some(object_name) = object_name {
        match compiled.get(&object_name) {
            // FR-069: a refused snapshot was diagnosed at compile; no node.
            None if refused.contains(&object_name) => {}
            None => diagnostics.push(diagnostic(
                "unknown_object_type",
                format!("frontmatter object={object_name:?} not in supplied object_types"),
                "warning",
                Some(object_name),
            )),
            Some(object_type) if object_type.snapshot.has_plugin => {
                if object_type.body_extraction.is_some() {
                    diagnostics.push(diagnostic(
                        "tier3_overrides_tier2",
                        "ObjectType has both body_extraction and has_plugin=true; plugin tier is unsupported in quire-rs core extraction",
                        "warning",
                        Some(object_name.clone()),
                    ));
                }
                errors.push(format!(
                    "missing_plugin: object type {object_name} declares has_plugin=true; quire-rs core extraction does not execute Python plugins"
                ));
            }
            Some(object_type) => {
                if let Some(dsl) = object_type.body_extraction.as_ref() {
                    match extract_tier2(&doc, &frontmatter, object_type, dsl, &input.rel_path) {
                        Ok((mut extracted_nodes, mut extracted_edges, mut ds)) => {
                            nodes.append(&mut extracted_nodes);
                            tier_edges.append(&mut extracted_edges);
                            diagnostics.append(&mut ds);
                        }
                        Err(err) => errors.push(format!("tier2 extraction failed: {err}")),
                    }
                } else {
                    match extract_tier1(&frontmatter, object_type, &input.rel_path, &input.markdown)
                    {
                        Ok(node) => nodes.push(node),
                        Err(err) => errors.push(format!("tier1 extraction failed: {err}")),
                    }
                }
            }
        }
    }

    // Tier 0: a document that minted no object-typed node but carries a
    // frontmatter `id` is still an addressable artifact (`type: FR` +
    // `id: FR-020` spec docs). Mint its primary node here so every edge
    // harvested below gets a resolvable `ix://` source ref instead of the
    // `document:` fallback, which downstream stores cannot bind to a node.
    // FR-072: the additive `semantic` record on nodes of a snapshot that
    // carries a semantic context.
    if let Some(object_name) = frontmatter.get("object").and_then(Value::as_str) {
        if let Some(object_type) = compiled.get(object_name) {
            attach_semantic(
                &input,
                &frontmatter,
                object_type,
                &compiled,
                &mut nodes,
                &mut diagnostics,
            );
        }
    }

    if nodes.is_empty() {
        if let Some(node) = primary_artifact_node(&frontmatter) {
            nodes.push(node);
        }
    }

    let primary_ref = nodes
        .first()
        .map(|n| n.name.clone())
        .unwrap_or_else(|| format!("document:{}", input.document_id));
    let mut raw_edges = Vec::new();
    match frontmatter_edges(
        &frontmatter,
        &primary_ref,
        &input.org,
        &input.repo_name,
        &mut diagnostics,
    ) {
        Ok(mut edges) => raw_edges.append(&mut edges),
        Err(err) => errors.push(err),
    }
    raw_edges.append(&mut body_ix_edges(body, &primary_ref, &mut diagnostics));
    raw_edges.append(&mut tier_edges);

    let raw_edges = dedupe_edges(raw_edges, &input.org, &input.repo_name, &mut diagnostics);
    let nodes = node_records(&input, nodes);
    let edges = edge_records(&input, raw_edges);

    CoreExtractionResult {
        document_id: input.document_id,
        artifact_id: input.artifact_id,
        object_types: object_type_records,
        nodes,
        edges,
        diagnostics,
        errors,
    }
}

#[implements("FR-076-AC-29")]
fn relation_vocabulary(
    compiled: &BTreeMap<String, CompiledObjectType>,
    object_name: &str,
    edge_types: BTreeMap<String, EdgeVerb>,
) -> RelationVocabulary {
    let mut roles = BTreeMap::new();
    let mut allowed_links = BTreeMap::new();
    for (name, object_type) in compiled {
        let snapshot = &object_type.snapshot;
        roles.insert(name.clone(), snapshot.roles.clone());
        let links = snapshot
            .allowed_links
            .as_ref()
            .and_then(|value| AllowedLinks::deserialize(value).ok())
            .unwrap_or_default();
        allowed_links.insert(name.clone(), links);
    }
    RelationVocabulary::new(
        Some(object_name.to_string()),
        edge_types,
        roles,
        allowed_links,
    )
}

/// Result for a document with no frontmatter block: a clean, non-Filament
/// document. Emits only an informational `no_frontmatter` diagnostic; `errors`
/// stays empty so nothing is recorded as a parse failure downstream.
fn absent_frontmatter_result(input: FilamentExtractionInput) -> CoreExtractionResult {
    CoreExtractionResult {
        document_id: input.document_id,
        artifact_id: input.artifact_id,
        object_types: Vec::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
        diagnostics: vec![diagnostic(
            "no_frontmatter",
            "Shared parser skipped markdown without parsable frontmatter",
            "info",
            None,
        )],
        errors: Vec::new(),
    }
}

/// Result for a document with a complete frontmatter fence block that failed
/// to parse into a YAML mapping. Records a `parse_failed` extraction error so
/// the failure reaches Filament's index_errors via the MarkStale→apply_stale
/// path (issue #127, CR-011), alongside a matching error-severity diagnostic.
fn malformed_frontmatter_result(input: FilamentExtractionInput) -> CoreExtractionResult {
    CoreExtractionResult {
        document_id: input.document_id,
        artifact_id: input.artifact_id,
        object_types: Vec::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
        diagnostics: vec![diagnostic(
            "frontmatter_unparsable",
            "Frontmatter block present but could not be parsed as a YAML mapping",
            "error",
            None,
        )],
        errors: vec![
            "parse_failed: frontmatter block present but could not be parsed as a YAML mapping"
                .to_string(),
        ],
    }
}

#[implements("FR-045-AC-7", "FR-069-AC-50")]
fn compile_object_type_snapshots(
    object_types: &[FilamentObjectType],
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> (
    BTreeMap<String, CompiledObjectType>,
    std::collections::BTreeSet<String>,
) {
    use crate::semantic::contract::DataSchemaForm;
    let mut out = BTreeMap::new();
    let mut refused = std::collections::BTreeSet::new();
    for snapshot in object_types {
        // FR-069 Filament path: the reference form must be resolved by the
        // registry owner; an unsupported semantic context is refused before
        // any node is produced.
        if let Some(schema) = &snapshot.data_schema {
            if !matches!(
                crate::semantic::reference_form(schema),
                DataSchemaForm::Inline
            ) {
                diagnostics.push(diagnostic(
                    "semantic.data-schema-unresolved-reference",
                    format!(
                        "{}: data_schema is the {{ schema }} reference form; the registry owner resolves it before the snapshot is served",
                        snapshot.name
                    ),
                    "error",
                    Some(snapshot.name.clone()),
                ));
                refused.insert(snapshot.name.clone());
                continue;
            }
        }
        let mut validator = None;
        let mut property_field_references = Vec::new();
        if let Some(semantic) = &snapshot.semantic {
            if semantic.contract_version != crate::semantic::embedded::CONTRACT_VERSION {
                diagnostics.push(diagnostic(
                    "semantic.unsupported-contract-version",
                    format!(
                        "{}: semantic.contractVersion {:?} is not {}",
                        snapshot.name,
                        semantic.contract_version,
                        crate::semantic::embedded::CONTRACT_VERSION
                    ),
                    "error",
                    Some(snapshot.name.clone()),
                ));
                refused.insert(snapshot.name.clone());
                continue;
            }
            let module_base = format!(
                "{}{}/",
                crate::semantic::embedded::MODULE_SCHEMA_BASE,
                semantic.package
            );
            let schema = snapshot.data_schema();
            let expanded = crate::concept::closed_record_root(&schema);
            let root = expanded.as_ref().unwrap_or(&schema);
            let compiled =
                crate::semantic::resolver::module_schema_documents(root, &|_| None, &module_base)
                    .and_then(|documents| {
                        let validator = compile_with_settings(root, &documents, &[], true)?;
                        let read = Default::default();
                        Ok((
                            validator,
                            property_field_reference_paths(&schema, &documents, &[], &read)?,
                        ))
                    });
            match compiled {
                Ok((v, references)) => {
                    validator = Some(std::sync::Arc::new(v));
                    property_field_references = references;
                }
                Err(f) => {
                    diagnostics.push(diagnostic(
                        &f.code,
                        format!("{}: {}", snapshot.name, f.message),
                        "error",
                        Some(snapshot.name.clone()),
                    ));
                    refused.insert(snapshot.name.clone());
                    continue;
                }
            }
        }
        if out.contains_key(&snapshot.name) {
            diagnostics.push(diagnostic(
                "duplicate_object_type",
                format!(
                    "duplicate object type {}; first definition wins",
                    snapshot.name
                ),
                "warning",
                Some(snapshot.name.clone()),
            ));
            continue;
        }
        let body_extraction = match snapshot.body_extraction.clone() {
            None | Some(Value::Null) => None,
            Some(value) => match serde_json::from_value::<ExtractionDsl>(value) {
                Ok(dsl) => match validate_dsl(&snapshot.name, &dsl) {
                    Ok(()) => Some(dsl),
                    Err(err) => {
                        diagnostics.push(diagnostic(
                            "body_extraction_invalid",
                            err.to_string(),
                            "error",
                            Some(snapshot.name.clone()),
                        ));
                        None
                    }
                },
                Err(err) => {
                    diagnostics.push(diagnostic(
                        "body_extraction_invalid",
                        format!("{}: body_extraction parse failed: {err}", snapshot.name),
                        "error",
                        Some(snapshot.name.clone()),
                    ));
                    None
                }
            },
        };
        out.insert(
            snapshot.name.clone(),
            CompiledObjectType {
                snapshot: snapshot.clone(),
                schema: snapshot.data_schema(),
                validator,
                body_extraction,
                property_field_references,
            },
        );
    }
    (out, refused)
}

fn object_type_records(
    project_id: &str,
    object_types: &[FilamentObjectType],
) -> Vec<CoreObjectTypeRecord> {
    object_types
        .iter()
        .map(|object_type| CoreObjectTypeRecord {
            id: stable_id(&[project_id, "object-type", &object_type.name]),
            project_id: project_id.to_string(),
            name: object_type.name.clone(),
            schema_json: json_string(&object_type.data_schema()),
            allowed_links_json: json_string(
                object_type
                    .allowed_links
                    .as_ref()
                    .unwrap_or(&Value::Object(Map::new())),
            ),
            body_extraction_json: object_type.body_extraction.as_ref().map(json_string),
            has_plugin: object_type.has_plugin,
            module_id: object_type.module_id.clone(),
            updated_at: None,
        })
        .collect()
}

#[implements("FR-045-AC-7", "FR-069-AC-51")]
fn extract_tier1(
    frontmatter: &Map<String, Value>,
    object_type: &CompiledObjectType,
    rel_path: &str,
    markdown: &str,
) -> Result<GraphNode, String> {
    let name = frontmatter
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| path_stem(rel_path));

    let mut data = Map::new();
    for (key, value) in frontmatter {
        if !is_reserved_frontmatter_key(key) {
            data.insert(key.clone(), value.clone());
        }
    }
    if let Some(explicit) = frontmatter.get("data") {
        let Some(map) = explicit.as_object() else {
            return Err("frontmatter `data` must be a mapping".to_string());
        };
        if map.contains_key("classification") && frontmatter.contains_key("classification") {
            let metadata =
                crate::extract::frontmatter_key_line(markdown, &["classification".into()])
                    .unwrap_or(1);
            let payload = crate::extract::frontmatter_key_line(
                markdown,
                &["data".into(), "classification".into()],
            )
            .unwrap_or(1);
            return Err(format!("semantic.duplicate-record-key: classification supplied by metadata at line {metadata} and data at line {payload}"));
        }
        for (key, value) in map {
            data.insert(key.clone(), value.clone());
        }
    }
    validate_against_schema(
        object_type,
        &Value::Object(data.clone()),
        frontmatter.get("data").and_then(Value::as_object),
    )?;
    apply_frontmatter_title_code(&mut data, frontmatter);
    Ok(GraphNode {
        object_type: object_type.snapshot.name.clone(),
        name,
        data,
    })
}

/// Nodes, record-derived edges, and diagnostics from one Tier 2 body extraction.
type Tier2Extraction = (
    Vec<GraphNode>,
    Vec<GraphEdge>,
    Vec<CoreExtractionDiagnostic>,
);

#[implements("FR-045-AC-2", "FR-069-AC-50")]
fn extract_tier2(
    doc: &crate::QuireDocument,
    frontmatter: &Map<String, Value>,
    object_type: &CompiledObjectType,
    dsl: &ExtractionDsl,
    rel_path: &str,
) -> Result<Tier2Extraction, String> {
    let extraction = crate::extract(doc, dsl).map_err(quire_error_message)?;
    let mut nodes = Vec::new();
    for record in &extraction.records {
        validate_against_schema(object_type, &Value::Object(record.clone()), None)?;
        let mut data = record.clone();
        apply_frontmatter_title_code(&mut data, frontmatter);
        nodes.push(GraphNode {
            object_type: object_type.snapshot.name.clone(),
            name: node_name_from_record(record, rel_path),
            data,
        });
    }
    let mut edges = Vec::new();
    for edge in &extraction.edges {
        if let Some(source) = nodes.get(edge.record_index) {
            let mut metadata = Map::new();
            metadata.insert(
                "source".to_string(),
                Value::String(format!("body_extraction.emit_edges[{}]", edge.record_index)),
            );
            edges.push(GraphEdge {
                source_ref: source.name.clone(),
                edge_type: edge.edge_type.clone(),
                target_ref: edge.target.clone(),
                metadata,
            });
        }
    }
    let diagnostics = extraction
        .diagnostics
        .iter()
        .map(|d| {
            diagnostic(
                "quire_extraction",
                d.to_string(),
                "info",
                Some(object_type.snapshot.name.clone()),
            )
        })
        .collect();
    Ok((nodes, edges, diagnostics))
}

#[implements("FR-045-AC-7", "FR-069-AC-50", "FR-013-AC-29")]
fn validate_against_schema(
    object_type: &CompiledObjectType,
    data: &Value,
    explicit: Option<&Map<String, Value>>,
) -> Result<(), String> {
    // Under a semantic context the data schema describes the declaration
    // record (FR-069), validated by `attach_semantic`; the DSL record is
    // emitted as before.
    if object_type.snapshot.semantic.is_some() {
        return Ok(());
    }
    let archetype = object_type.snapshot.name.as_str();
    let owned;
    let validator: &jsonschema::Validator = match &object_type.validator {
        Some(v) => v,
        None => {
            let expanded = object_type
                .body_extraction
                .is_none()
                .then(|| {
                    crate::concept::record_root_excluding_payload(&object_type.schema, explicit)
                })
                .flatten();
            // The caller hands over a module's object type and no module
            // root, so the schema reads no file (FR-013-AC-29).
            owned = compile_schema_recording(
                expanded.as_ref().unwrap_or(&object_type.schema),
                &FileRefs::Refused,
                &Default::default(),
            )
            .map_err(|err| format!("{archetype}: schema compile failed: {err}"))?;
            &owned
        }
    };
    let first = crate::validation_stack::validating(data, || {
        validator
            .iter_errors(data)
            .next()
            .map(|err| crate::validate::schema_validation_detail(&err))
    })
    .map_err(|reason| format!("{archetype}: {reason}"))?;
    match first {
        Some(detail) => Err(format!(
            "{archetype}: schema validation failed at {}: {}",
            detail.path, detail.message
        )),
        None => Ok(()),
    }
}

fn frontmatter_edges(
    frontmatter: &Map<String, Value>,
    primary_ref: &str,
    org: &str,
    repo_name: &str,
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> Result<Vec<GraphEdge>, String> {
    let mut edges = Vec::new();
    edges.extend(relationship_sugar_edges(
        frontmatter,
        primary_ref,
        org,
        repo_name,
        diagnostics,
    ));
    edges.extend(explicit_relationship_edges(
        frontmatter,
        primary_ref,
        org,
        repo_name,
        diagnostics,
    )?);
    edges.extend(explicit_frontmatter_edges(frontmatter, primary_ref)?);
    Ok(edges)
}

fn relationship_sugar_edges(
    frontmatter: &Map<String, Value>,
    primary_ref: &str,
    org: &str,
    repo_name: &str,
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> Vec<GraphEdge> {
    const SUGAR: &[(&str, &str, bool)] = &[
        ("depends_on", "depends_on", true),
        ("parent", "parent", false),
        ("parent_process", "parent", false),
        ("template_for", "template_for", true),
        ("archetype_for", "archetype_for", true),
        ("replaced_by", "replaced_by", false),
    ];
    let mut edges = Vec::new();
    for (key, edge_type, list) in SUGAR {
        let Some(raw) = frontmatter.get(*key) else {
            continue;
        };
        if *list {
            let items: Vec<(usize, &Value)> = match raw {
                Value::Array(values) => values.iter().enumerate().collect(),
                Value::String(_) => vec![(0, raw)],
                _ => Vec::new(),
            };
            for (index, item) in items {
                if let Some(target) = item.as_str().filter(|s| !s.trim().is_empty()) {
                    edges.push(relationship_edge(
                        primary_ref,
                        edge_type,
                        target,
                        format!("frontmatter.{key}[{index}]"),
                        org,
                        repo_name,
                        diagnostics,
                    ));
                }
            }
        } else if let Some(target) = raw.as_str().filter(|s| !s.trim().is_empty()) {
            edges.push(relationship_edge(
                primary_ref,
                edge_type,
                target,
                format!("frontmatter.{key}"),
                org,
                repo_name,
                diagnostics,
            ));
        }
    }
    edges
}

fn explicit_relationship_edges(
    frontmatter: &Map<String, Value>,
    primary_ref: &str,
    org: &str,
    repo_name: &str,
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> Result<Vec<GraphEdge>, String> {
    let Some(raw) = frontmatter.get("relationships") else {
        return Ok(Vec::new());
    };
    let Some(items) = raw.as_array() else {
        return Ok(Vec::new());
    };
    let mut edges = Vec::new();
    for (index, entry) in items.iter().enumerate() {
        let Some(map) = entry.as_object() else {
            return Err(format!(
                "malformed_relationship: relationships[{index}] must be a mapping"
            ));
        };
        let target = map
            .get("target")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!("malformed_relationship: relationships[{index}] missing or empty `target`")
            })?;
        let edge_type = map
            .get("type")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!("malformed_relationship: relationships[{index}] missing or empty `type`")
            })?;
        let mut metadata = Map::new();
        metadata.insert(
            "source".to_string(),
            Value::String(format!("frontmatter.relationships[{index}]")),
        );
        metadata.insert(
            "original_target".to_string(),
            Value::String(target.to_string()),
        );
        let target_ref = normalize_ref(org, repo_name, target);
        if target.starts_with("ix://") && !is_valid_ix_ref(target) {
            metadata.insert("unresolved".to_string(), Value::Bool(true));
            diagnostics.push(diagnostic(
                "ix_uri_malformed",
                format!("Malformed target in frontmatter.relationships[{index}]: {target:?}"),
                "warning",
                None,
            ));
        }
        edges.push(GraphEdge {
            source_ref: primary_ref.to_string(),
            edge_type: edge_type.to_string(),
            target_ref,
            metadata,
        });
    }
    Ok(edges)
}

fn explicit_frontmatter_edges(
    frontmatter: &Map<String, Value>,
    primary_ref: &str,
) -> Result<Vec<GraphEdge>, String> {
    let Some(raw) = frontmatter.get("edges") else {
        return Ok(Vec::new());
    };
    let Some(items) = raw.as_array() else {
        return Err("malformed_edge: frontmatter `edges` must be a list".to_string());
    };
    let mut edges = Vec::new();
    for (index, entry) in items.iter().enumerate() {
        let Some(map) = entry.as_object() else {
            return Err(format!("malformed_edge: edges[{index}] must be a mapping"));
        };
        let edge_type = map
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("malformed_edge: edges[{index}] missing required `type`"))?;
        let target = map
            .get("target")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("malformed_edge: edges[{index}] missing required `target`"))?;
        let metadata = map
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        edges.push(GraphEdge {
            source_ref: primary_ref.to_string(),
            edge_type: edge_type.to_string(),
            target_ref: target.to_string(),
            metadata,
        });
    }
    Ok(edges)
}

fn relationship_edge(
    primary_ref: &str,
    edge_type: &str,
    target: &str,
    provenance: String,
    org: &str,
    repo_name: &str,
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> GraphEdge {
    let mut metadata = Map::new();
    metadata.insert("source".to_string(), Value::String(provenance.clone()));
    metadata.insert(
        "original_target".to_string(),
        Value::String(target.to_string()),
    );
    if target.starts_with("ix://") && !is_valid_ix_ref(target) {
        metadata.insert("unresolved".to_string(), Value::Bool(true));
        diagnostics.push(diagnostic(
            "ix_uri_malformed",
            format!("Malformed target in {provenance}: {target:?}"),
            "warning",
            None,
        ));
    }
    GraphEdge {
        source_ref: primary_ref.to_string(),
        edge_type: edge_type.to_string(),
        target_ref: normalize_ref(org, repo_name, target),
        metadata,
    }
}

fn body_ix_edges(
    markdown: &str,
    primary_ref: &str,
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> Vec<GraphEdge> {
    let re = Regex::new(r#"\[([^\]]*)\]\((ix://[^)\s]+)\)"#)
        .expect("static body ix markdown-link regex is valid");
    let mut edges = Vec::new();
    for (index, captures) in re.captures_iter(markdown).enumerate() {
        let display = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
        let uri = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
        if !is_valid_ix_ref(uri) {
            diagnostics.push(diagnostic(
                "ix_uri_malformed",
                format!("Skipping malformed ix:// markdown link {uri:?}"),
                "warning",
                None,
            ));
            continue;
        }
        let mut metadata = Map::new();
        metadata.insert(
            "source".to_string(),
            Value::String(format!("body.ix_link[{index}]")),
        );
        metadata.insert("original_uri".to_string(), Value::String(uri.to_string()));
        metadata.insert("display".to_string(), Value::String(display.to_string()));
        metadata.insert("unresolved".to_string(), Value::Bool(true));
        edges.push(GraphEdge {
            source_ref: primary_ref.to_string(),
            edge_type: "references".to_string(),
            target_ref: uri.to_string(),
            metadata,
        });
    }
    edges
}

fn dedupe_edges(
    edges: Vec<GraphEdge>,
    org: &str,
    repo_name: &str,
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) -> Vec<GraphEdge> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for edge in edges {
        let key = (
            normalize_ref(org, repo_name, &edge.source_ref),
            edge.edge_type.clone(),
            normalize_ref(org, repo_name, &edge.target_ref),
        );
        if seen.insert(key) {
            out.push(edge);
        } else {
            let dup_source = edge
                .metadata
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("<unknown>");
            diagnostics.push(diagnostic(
                "duplicate_edge",
                format!(
                    "duplicate edge {:?} -> {:?}: dropped {dup_source}",
                    edge.edge_type, edge.target_ref
                ),
                "warning",
                None,
            ));
        }
    }
    out
}

fn node_records(input: &FilamentExtractionInput, nodes: Vec<GraphNode>) -> Vec<CoreGraphNodeRef> {
    nodes
        .into_iter()
        .map(|node| {
            let ref_ = normalize_ref(&input.org, &input.repo_name, &node.name);
            CoreGraphNodeRef {
                id: stable_id(&[&input.project_id, "graph-node", &ref_]),
                project_id: input.project_id.clone(),
                document_id: input.document_id.clone(),
                artifact_id: input.artifact_id.clone(),
                object_type: node.object_type,
                name: node.name,
                ref_,
                data_json: json_string(&Value::Object(node.data)),
                updated_at: None,
            }
        })
        .collect()
}

fn edge_records(input: &FilamentExtractionInput, edges: Vec<GraphEdge>) -> Vec<CoreGraphEdgeRef> {
    edges
        .into_iter()
        .map(|edge| {
            let source_ref = normalize_ref(&input.org, &input.repo_name, &edge.source_ref);
            let target_ref = normalize_ref(&input.org, &input.repo_name, &edge.target_ref);
            CoreGraphEdgeRef {
                id: stable_id(&[
                    &input.project_id,
                    "graph-edge",
                    &source_ref,
                    &target_ref,
                    &edge.edge_type,
                ]),
                project_id: input.project_id.clone(),
                source_ref,
                target_ref,
                edge_type: edge.edge_type,
                data_json: json_string(&Value::Object(edge.metadata)),
                updated_at: None,
            }
        })
        .collect()
}

fn apply_frontmatter_title_code(data: &mut Map<String, Value>, frontmatter: &Map<String, Value>) {
    if let Some(id) = frontmatter.get("id") {
        data.insert("code".to_string(), Value::String(value_to_string(id)));
    }
    if let Some(title) = frontmatter.get("title") {
        data.insert("title".to_string(), Value::String(value_to_string(title)));
    }
}

/// Tier-0 primary node for an identified artifact document: `name` is the
/// frontmatter `id`, typed `artifact`, carrying the frontmatter `type`
/// alongside the usual code/title projection. `None` when the document has
/// no usable `id` — only scalar string/number ids qualify; `null`, booleans,
/// lists, and maps would stringify into colliding or junk refs (every
/// blank-`id:` stub would share one `.../null` node), so those keep the
/// `document:` primary-ref fallback.
fn primary_artifact_node(frontmatter: &Map<String, Value>) -> Option<GraphNode> {
    let raw = frontmatter.get("id")?;
    if !matches!(raw, Value::String(_) | Value::Number(_)) {
        return None;
    }
    let id = value_to_string(raw).trim().to_string();
    if id.is_empty() {
        return None;
    }
    let mut data = Map::new();
    apply_frontmatter_title_code(&mut data, frontmatter);
    data.insert("code".to_string(), Value::String(id.clone()));
    if let Some(artifact_type) = frontmatter.get("type") {
        data.insert(
            "artifact_type".to_string(),
            Value::String(value_to_string(artifact_type)),
        );
    }
    Some(GraphNode {
        object_type: "artifact".to_string(),
        name: id,
        data,
    })
}

fn node_name_from_record(record: &Map<String, Value>, rel_path: &str) -> String {
    record
        .get("name")
        .or_else(|| record.get("heading"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| path_stem(rel_path))
}

fn path_stem(rel_path: &str) -> String {
    Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(rel_path)
        .to_string()
}

fn is_reserved_frontmatter_key(key: &str) -> bool {
    matches!(
        key,
        "object" | "id" | "name" | "tags" | "edges" | "relationships" | "parent" | "data"
    )
}

fn normalize_ref(org: &str, repo_name: &str, value: &str) -> String {
    if value.starts_with("ix://") {
        value.to_string()
    } else {
        format!("ix://{org}/{repo_name}/{value}")
    }
}

fn is_valid_ix_ref(value: &str) -> bool {
    crate::ix_ref::IxRef::parse(value).is_some()
}

fn value_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn json_string(value: &Value) -> String {
    serde_json::to_string(value).expect("serializing serde_json::Value cannot fail")
}

fn quire_error_message(error: QuireError) -> String {
    error.to_string()
}

fn diagnostic(
    code: impl Into<String>,
    message: impl Into<String>,
    severity: impl Into<String>,
    object_type: Option<String>,
) -> CoreExtractionDiagnostic {
    CoreExtractionDiagnostic {
        code: code.into(),
        message: message.into(),
        severity: severity.into(),
        object_type,
        locus: None,
    }
}

fn stable_id(parts: &[&str]) -> String {
    serde_json::to_string(parts).expect("string slices serialize")
}

/// Build the FR-072 record for one document and put it on every node of
/// `object_name` under `dataJson.semantic`; mirror its diagnostics into the
/// core result with a locus and the existing severity set.
#[implements("FR-045-AC-7", "FR-069-AC-50", "FR-069-AC-56", "FR-076-AC-29")]
fn attach_semantic(
    input: &FilamentExtractionInput,
    frontmatter: &Map<String, Value>,
    object_type: &CompiledObjectType,
    compiled: &BTreeMap<String, CompiledObjectType>,
    nodes: &mut [GraphNode],
    diagnostics: &mut Vec<CoreExtractionDiagnostic>,
) {
    use crate::semantic::{RequiredSections, SemanticContext, SemanticModule};
    let Some(snapshot) = &object_type.snapshot.semantic else {
        return;
    };
    let object_name = object_type.snapshot.name.as_str();
    let module = SemanticModule {
        contract_version: snapshot.contract_version.clone(),
        package: snapshot.package.clone(),
        exports: snapshot.exports.clone(),
        imports: snapshot.imports.clone(),
        import_types: Default::default(),
        targets: Vec::new(),
        compatibility_posture: "additive".to_string(),
        legacy_forms: "warning".to_string(),
        mappings: snapshot.mappings.clone(),
    };
    let ctx = SemanticContext::new(
        module,
        input.rel_path.clone(),
        input.semantic_bundle.clone().unwrap_or_default(),
    )
    .with_source_identity(format!("ix://{}/{}/spec", input.org, input.repo_name))
    .with_object_type(object_name)
    .with_data_schema(&object_type.schema)
    .with_record_schema(&object_type.schema, &BTreeMap::new());
    let ctx = match &snapshot.construct_references {
        Some(references) => ctx.with_construct_references(references.clone()),
        None => ctx,
    };
    let edge_types = input.edge_types.as_ref().filter(|_| {
        snapshot
            .mappings
            .iter()
            .any(|mapping| mapping == RELATIONSHIPS_TOKEN || mapping == FIELD_LINKS_TOKEN)
    });
    let ctx = match edge_types {
        Some(edge_types) => ctx.with_relation_vocabulary(relation_vocabulary(
            compiled,
            object_name,
            edge_types.clone(),
        )),
        None => ctx,
    };
    let ctx = match object_type.body_extraction.as_ref() {
        Some(dsl) => ctx.with_body_extraction(dsl),
        None => ctx,
    };
    let required = object_type
        .body_extraction
        .as_ref()
        .map(RequiredSections::from_extraction)
        .unwrap_or_default();
    let record = crate::semantic::extract_semantic(&input.markdown, &ctx, &required);
    // The resolved data schema validates the declaration record (FR-069-AC-1).
    if let Some(validator) = &object_type.validator {
        let first: Option<String> =
            match record.validation_record(frontmatter, &record.duplicate_record_keys()) {
                Err(err @ crate::semantic::DeclarationError::MultipleSystemsRecords) => Some(
                    format!("{object_name}: {err}; FR-075 admits at most one per artifact"),
                ),
                Err(err @ crate::semantic::DeclarationError::Serialize(_)) => {
                    Some(format!("{object_name}: {err}"))
                }
                Ok(declaration) => crate::validation_stack::validating(&declaration, || {
                    validator.iter_errors(&declaration).next().map(|err| {
                        let detail = crate::validate::schema_validation_detail(&err);
                        format!(
                            "{object_name}: declaration record fails the resolved data schema at {}: {}",
                            detail.path, detail.message
                        )
                    })
                })
                .unwrap_or_else(|reason| Some(format!("{object_name}: {reason}"))),
            };
        if let Some(message) = first {
            diagnostics.push(diagnostic(
                "semantic.record-invalid",
                message,
                "error",
                Some(object_name.to_string()),
            ));
        }
    }
    // An unreadable kind has its own diagnostic, and its rows are unknown.
    let omitted = record.duplicate_record_keys();
    let declaration = (!record.any_kind_unavailable_except(&omitted))
        .then(|| record.validation_record(frontmatter, &omitted).ok())
        .flatten();
    let findings = declaration.map(|declaration| {
        let references = &object_type.property_field_references;
        property_field_reference_findings(references, &declaration, &ctx, &record, &input.markdown)
    });
    for (message, line) in findings.unwrap_or_default() {
        diagnostics.push(CoreExtractionDiagnostic {
            code: "semantic.record-invalid".to_string(),
            message: format!("{object_name}: {message}"),
            severity: "error".to_string(),
            object_type: Some(object_name.to_string()),
            locus: Some(DiagnosticLocus {
                path: input.rel_path.clone(),
                line,
                column: 1,
            }),
        });
    }
    for d in &record.diagnostics {
        let severity = match d.severity {
            crate::semantic::SemanticSeverity::Error => "error",
            _ => "warning",
        };
        diagnostics.push(CoreExtractionDiagnostic {
            code: d.code.clone(),
            message: d.message.clone(),
            severity: severity.to_string(),
            object_type: Some(object_name.to_string()),
            locus: d.line.map(|line| DiagnosticLocus {
                path: input.rel_path.clone(),
                line,
                column: d.column.unwrap_or(1),
            }),
        });
    }
    let value = serde_json::to_value(&record).unwrap_or(Value::Null);
    for node in nodes.iter_mut().filter(|n| n.object_type == object_name) {
        node.data.insert("semantic".to_string(), value.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    fn base_input(markdown: &str) -> FilamentExtractionInput {
        FilamentExtractionInput {
            project_id: "project".to_string(),
            document_id: "doc-1".to_string(),
            artifact_id: Some("artifact-1".to_string()),
            rel_path: "spec/FR-001.md".to_string(),
            markdown: markdown.to_string(),
            repo_name: "example".to_string(),
            org: "agent-ix".to_string(),
            object_types: vec![FilamentObjectType {
                core_record: None,
                name: "capability".to_string(),
                schema: Some(json!({"type": "object", "additionalProperties": true})),
                data_schema: None,
                allowed_links: Some(json!({})),
                roles: Vec::new(),
                body_extraction: None,
                has_plugin: false,
                module_id: None,
                semantic: None,
            }],
            edge_types: None,
            semantic_bundle: None,
        }
    }

    #[trace("FR-045-AC-1")]
    #[test]
    fn tc681_tier1_frontmatter_extracts_core_node() {
        let result = extract_filament_core(base_input(
            "---\nid: FR-001\ntitle: Pay vendors\nobject: capability\npriority: P0\n---\n# Body\n",
        ));
        assert_eq!(result.errors, Vec::<String>::new());
        assert_eq!(result.nodes.len(), 1);
        assert_eq!(result.nodes[0].object_type, "capability");
        assert_eq!(result.nodes[0].name, "FR-001");
        assert_eq!(result.nodes[0].ref_, "ix://agent-ix/example/FR-001");
        let data: Value = serde_json::from_str(&result.nodes[0].data_json).unwrap();
        assert_eq!(data["code"], "FR-001");
        assert_eq!(data["title"], "Pay vendors");
        assert_eq!(data["priority"], "P0");
    }

    /// The `ix://` org is taken from the supplied input, not a hardcoded
    /// literal: the same document under a different org mints refs qualified
    /// with that org for both nodes and harvested edges (agent-ix/quire-rs#14).
    #[test]
    fn org_qualifies_refs_from_input_not_a_literal() {
        let mut input = base_input(
            "---\nid: FR-001\ntitle: Pay vendors\nobject: capability\ndepends_on: FR-002\n---\n# Body\n",
        );
        input.org = "other-org".to_string();
        let result = extract_filament_core(input);
        assert_eq!(result.errors, Vec::<String>::new());
        assert_eq!(result.nodes[0].ref_, "ix://other-org/example/FR-001");
        assert!(
            result
                .edges
                .iter()
                .all(|edge| edge.source_ref.starts_with("ix://other-org/example/")),
            "edge source refs must carry the supplied org, got {:?}",
            result.edges
        );
        assert!(
            result
                .edges
                .iter()
                .any(|edge| edge.edge_type == "depends_on"
                    && edge.target_ref == "ix://other-org/example/FR-002"),
            "relative depends_on target must be qualified with the supplied org, got {:?}",
            result.edges
        );
    }

    #[trace("FR-045-AC-2")]
    #[test]
    fn tc682_tier2_uses_rust_dsl_records_and_edges() {
        let mut input = base_input(
            "---\nid: API-001\ntitle: Payments API\nobject: endpoint\n---\n## Endpoint\nGET /payments\n",
        );
        input.object_types[0] = FilamentObjectType {
            core_record: None,
            name: "endpoint".to_string(),
            schema: Some(json!({
                "type": "object",
                "required": ["method", "target"],
                "properties": {
                    "method": {"type": "string"},
                    "target": {"type": "string"}
                }
            })),
            data_schema: None,
            allowed_links: Some(json!({})),
            roles: Vec::new(),
            body_extraction: Some(json!({
                "yield_pattern": {
                    "match": {
                        "method": {
                            "from": "section_body",
                            "after_heading": "Endpoint",
                            "regex": "^(GET)",
                            "required": true
                        },
                        "target": {
                            "from": "section_body",
                            "after_heading": "Endpoint",
                            "regex": "(/payments)",
                            "required": true
                        }
                    }
                },
                "emit_edges": [{"type": "serves", "target": "ix://agent-ix/example/API"}]
            })),
            has_plugin: false,
            module_id: None,
            semantic: None,
        };
        let result = extract_filament_core(input);
        assert_eq!(result.errors, Vec::<String>::new());
        assert_eq!(result.nodes.len(), 1);
        let data: Value = serde_json::from_str(&result.nodes[0].data_json).unwrap();
        assert_eq!(data["method"], "GET");
        assert_eq!(data["target"], "/payments");
        assert!(result.edges.iter().any(
            |edge| edge.edge_type == "serves" && edge.target_ref == "ix://agent-ix/example/API"
        ));
    }

    #[trace("FR-045-AC-3")]
    #[test]
    fn tc683_error_fixtures_are_reported_without_panic() {
        let no_frontmatter = extract_filament_core(base_input("# Body\n"));
        assert!(no_frontmatter.nodes.is_empty());
        assert_eq!(no_frontmatter.diagnostics[0].code, "no_frontmatter");

        let unknown = extract_filament_core(base_input(
            "---\nid: FR-001\nobject: missing\n---\n# Body\n",
        ));
        // The unknown object type is still surfaced, but the identified
        // document now falls back to its tier-0 primary artifact node
        // instead of extracting nothing.
        assert_eq!(unknown.nodes.len(), 1);
        assert_eq!(unknown.nodes[0].object_type, "artifact");
        assert!(unknown
            .diagnostics
            .iter()
            .any(|d| d.code == "unknown_object_type"));

        let mut plugin = base_input("---\nid: FR-001\nobject: capability\n---\n# Body\n");
        plugin.object_types[0].has_plugin = true;
        let plugin = extract_filament_core(plugin);
        assert!(plugin
            .errors
            .iter()
            .any(|err| err.contains("missing_plugin")));

        let duplicate = extract_filament_core(base_input(
            "---\nid: FR-001\nobject: capability\nrelationships:\n  - target: ix://agent-ix/example/FR-002\n    type: references\n---\nSee [FR-002](ix://agent-ix/example/FR-002).\n",
        ));
        assert_eq!(duplicate.edges.len(), 1);
        assert!(duplicate
            .diagnostics
            .iter()
            .any(|d| d.code == "duplicate_edge"));

        let malformed = extract_filament_core(base_input(
            "---\nid: FR-001\nobject: capability\nrelationships:\n  - target: ix://agent-ix\n    type: references\n---\n# Body\n",
        ));
        assert!(malformed
            .diagnostics
            .iter()
            .any(|d| d.code == "ix_uri_malformed"));
    }

    #[trace("FR-045-AC-6")]
    #[test]
    fn tc705_malformed_frontmatter_is_a_parse_failure_but_absent_is_clean() {
        // Complete `---` … `---` fence block with unparseable YAML → parse
        // failure: a non-empty `errors` entry (routed to Filament index_errors
        // via MarkStale→apply_stale) plus a `frontmatter_unparsable` diagnostic.
        let malformed = extract_filament_core(base_input("---\nid: : bad\n---\n# Body\n"));
        assert!(malformed.nodes.is_empty());
        assert!(malformed.edges.is_empty());
        assert!(
            malformed
                .errors
                .iter()
                .any(|err| err.contains("parse_failed")),
            "expected parse_failed error; got {:?}",
            malformed.errors
        );
        assert!(malformed
            .diagnostics
            .iter()
            .any(|d| d.code == "frontmatter_unparsable" && d.severity == "error"));

        // No frontmatter block at all → clean skip: empty errors, only the
        // informational `no_frontmatter` diagnostic.
        let absent = extract_filament_core(base_input("# Body\n"));
        assert_eq!(absent.errors, Vec::<String>::new());
        assert!(absent
            .diagnostics
            .iter()
            .any(|d| d.code == "no_frontmatter"));
    }

    #[trace("FR-045-AC-4")]
    #[test]
    fn tc684_relationship_sugar_and_body_ix_links_have_metadata() {
        let result = extract_filament_core(base_input(
            "---\nid: FR-001\nobject: capability\ndepends_on:\n  - FR-002\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
        ));
        assert_eq!(result.errors, Vec::<String>::new());
        assert!(result
            .edges
            .iter()
            .any(|edge| edge.edge_type == "depends_on"
                && edge.target_ref == "ix://agent-ix/example/FR-002"
                && edge.data_json.contains("original_target")));
        assert!(result
            .edges
            .iter()
            .any(|edge| edge.edge_type == "references"
                && edge.target_ref == "ix://agent-ix/example/US-001"
                && edge.data_json.contains("original_uri")));
    }

    #[test]
    fn tc706_identified_document_without_object_mints_primary_artifact_node() {
        let result = extract_filament_core(base_input(
            "---\nid: FR-020\ntype: FR\ntitle: Persist settings\nrelationships:\n  - type: implements\n    target: ix://agent-ix/example/US-012\n---\nSee [NFR-016](ix://agent-ix/example/NFR-016).\n",
        ));
        assert_eq!(result.errors, Vec::<String>::new());
        assert_eq!(result.nodes.len(), 1);
        assert_eq!(result.nodes[0].object_type, "artifact");
        assert_eq!(result.nodes[0].name, "FR-020");
        assert_eq!(result.nodes[0].ref_, "ix://agent-ix/example/FR-020");
        let data: Value = serde_json::from_str(&result.nodes[0].data_json).unwrap();
        assert_eq!(data["code"], "FR-020");
        assert_eq!(data["title"], "Persist settings");
        assert_eq!(data["artifact_type"], "FR");
        // Every harvested edge is sourced from the minted primary ref, not a
        // `document:` fallback.
        assert!(!result.edges.is_empty());
        for edge in &result.edges {
            assert_eq!(edge.source_ref, "ix://agent-ix/example/FR-020");
        }
    }

    #[test]
    fn tc707_document_without_id_keeps_document_fallback_source() {
        let result = extract_filament_core(base_input(
            "---\ntitle: Notes\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
        ));
        assert_eq!(result.errors, Vec::<String>::new());
        assert_eq!(result.nodes.len(), 0);
        assert_eq!(result.edges.len(), 1);
        assert_eq!(
            result.edges[0].source_ref,
            "ix://agent-ix/example/document:doc-1"
        );
    }

    #[test]
    fn tc708_object_typed_document_does_not_mint_extra_artifact_node() {
        let result = extract_filament_core(base_input(
            "---\nid: FR-001\ntitle: Pay vendors\nobject: capability\n---\n# Body\n",
        ));
        assert_eq!(result.errors, Vec::<String>::new());
        assert_eq!(result.nodes.len(), 1);
        assert_eq!(result.nodes[0].object_type, "capability");
    }

    #[test]
    fn tc709_non_scalar_or_blank_ids_do_not_mint_a_primary_node() {
        for markdown in [
            "---\nid:\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
            "---\nid: \"\"\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
            "---\nid: false\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
            "---\nid: [a, b]\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
            "---\nid: {a: b}\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
        ] {
            let result = extract_filament_core(base_input(markdown));
            assert_eq!(result.nodes.len(), 0, "no node for {markdown:?}");
            assert_eq!(
                result.edges[0].source_ref, "ix://agent-ix/example/document:doc-1",
                "fallback source for {markdown:?}"
            );
        }
        // Numeric ids are scalar and usable.
        let numeric = extract_filament_core(base_input("---\nid: 123\n---\n# Body\n"));
        assert_eq!(numeric.nodes.len(), 1);
        assert_eq!(numeric.nodes[0].name, "123");
    }

    #[trace("FR-045-AC-5", "NFR-020-AC-2")]
    #[test]
    fn tc685_repeated_extraction_is_byte_identical() {
        let input = base_input(
            "---\nid: FR-001\ntitle: Pay vendors\nobject: capability\ndepends_on:\n  - FR-002\n---\nSee [US-001](ix://agent-ix/example/US-001).\n",
        );
        let first = extract_filament_core(input.clone());
        let second = extract_filament_core(input);
        assert_eq!(
            serde_json::to_string(&first).unwrap(),
            serde_json::to_string(&second).unwrap()
        );
    }
}
