//! Schema compilation step (FR-013 load-time work).
//!
//! For each archetype in a module manifest the loader resolves the
//! referenced JSON Schema file, parses it, and caches the compiled
//! validator in a [`CompiledArchetype`]. Per-validate and per-extract
//! paths never re-read disk after this. The render/templating feature
//! is removed — no template files are read or compiled.
//!
//! Cross-file `$ref` is rejected at compile time (FR-002-AC-7) by
//! using the `jsonschema` crate without a network resolver — the
//! default file resolver only walks the document supplied at compile.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ix_trace_rs::implements;
use jsonschema::Validator;
use percent_encoding::percent_decode_str;
use serde_json::Value;

use crate::error::ArchetypeLoadFailure;
use crate::extract::dsl::ExtractionDsl;
#[cfg(feature = "resolve-file")]
use crate::loader::module_files::read_below;
use crate::semantic::ref_depth::check_ref_depth;
#[cfg(feature = "resolve-file")]
use crate::semantic::ref_depth::MAX_SCHEMA_FILES;
use crate::semantic::resolver::{compile_with_imports, import_package};
use crate::semantic::SemanticFailure;

/// Carry-over fields that the unified archetype shape (FR-031, ADR
/// 0003) retains but which have no DSL representation. Defaults are all
/// empty/absent so an archetype that declares none reads as `None`/`[]`.
#[derive(Clone, Default, PartialEq)]
pub struct ArchetypeCarryOver {
    /// Profile pinned by the declaring module, if migrated.
    pub core_record: Option<crate::concept::RecordPin>,
    /// `defaults.id_pattern` — ID-allocation hint.
    pub id_pattern: Option<String>,
    /// `allowed_links` — relationship edge vocabulary this archetype
    /// permits, as verb → allowed target tokens (FR-040, supersedes the
    /// FR-031 flat-array per CR-001). The legacy array form normalizes
    /// to `{verb: ["*"]}`.
    pub allowed_links: crate::vocab::AllowedLinks,
    /// `roles` — capability tags this (object) archetype opts into;
    /// cross-domain edges target these instead of concrete type names
    /// (FR-040).
    pub roles: Vec<String>,
    /// `provides` — the evidence kinds the records of this type are, and
    /// where a record holds each fact (FR-106). Read when the type compiles,
    /// because each place is checked against the rest of the type.
    pub provides: crate::evidence_kinds::Provides,
    /// `has_plugin` — whether a host-side plugin augments this archetype.
    pub has_plugin: bool,
    /// `grammar_ref` — grammar this archetype's body conforms to.
    pub grammar_ref: Option<String>,
    /// `construct` — the object type's semantic IR construct declaration,
    /// kept raw (FR-031-AC-7). filament-core-data owns its meaning; quire-rs
    /// does not interpret it.
    pub construct: Option<Value>,
}

/// `provides` and `construct` are printed only when declared, so the Debug
/// projection of an archetype without them is unchanged.
impl std::fmt::Debug for ArchetypeCarryOver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("ArchetypeCarryOver");
        s.field("id_pattern", &self.id_pattern)
            .field("allowed_links", &self.allowed_links)
            .field("roles", &self.roles)
            .field("has_plugin", &self.has_plugin)
            .field("grammar_ref", &self.grammar_ref);
        if !self.provides.is_empty() {
            s.field("provides", &self.provides);
        }
        if let Some(construct) = &self.construct {
            s.field("construct", construct);
        }
        s.finish()
    }
}

/// A resolved `record_validation` declaration (FR-069): the schema of the
/// record `body_extraction.yield_pattern.match` yields, and the `match` key
/// whose locator an absence is reported at.
#[derive(Clone)]
pub struct CompiledRecordValidation {
    /// The record schema document.
    pub schema: Arc<Value>,
    /// The schema compiled with every `$ref` resolved offline.
    pub validator: Arc<Validator>,
    /// A key of `yield_pattern.match`.
    pub locate_absence_at: String,
}

/// A unified compiled archetype (FR-031, ADR 0003): one shape that may
/// carry an optional frontmatter schema, an optional `body_extraction`
/// DSL, an optional `data_schema`, and the carry-over fields.
/// Validatability/extractability are *derived* from which parts are
/// present, not from a declared `artifact_type` / `object_type` kind.
/// The render/templating feature is removed — there is no template
/// field or renderability concept. Cloning is `Arc`-cheap.
#[derive(Clone)]
pub struct CompiledArchetype {
    /// Registered archetype name.
    pub name: String,
    /// Module the archetype belongs to.
    pub module: String,
    /// Primary schema document returned by `schema_for` (FR-003) —
    /// byte-exact. This is the frontmatter schema when present, else the
    /// data schema, else an empty (permissive) object. Distinct
    /// frontmatter/data validators are available via the accessors.
    pub raw_schema: Arc<Value>,
    /// Primary compiled validator paired with [`Self::raw_schema`].
    pub validator: Arc<Validator>,
    /// Compiled frontmatter-schema validator (FR-031), `None` when the
    /// archetype declares no `frontmatter_schema_ref`.
    pub frontmatter_schema: Option<Arc<Value>>,
    pub frontmatter_validator: Option<Arc<Validator>>,
    /// Module-local documents reached by the frontmatter schema's `$ref`s.
    /// Flow-rule enum validation reads these without resolving remote schemas.
    pub frontmatter_schema_documents: Option<Arc<std::collections::BTreeMap<String, Value>>>,
    /// Manifest-relative frontmatter schema path, used to locate enum-reference diagnostics.
    pub frontmatter_schema_path: Option<String>,
    /// Refusal from walking frontmatter `$ref`s, deferred until a flow rule
    /// actually uses the affected schema vocabulary.
    pub frontmatter_schema_ref_error: Option<String>,
    /// Compiled `data_schema` validator over the *extracted record*
    /// (FR-031-AC-4) — distinct from the frontmatter validator.
    pub data_schema: Option<Arc<Value>>,
    pub data_validator: Option<Arc<Validator>>,
    /// Every document the reference-form `data_schema` reaches through its
    /// `$ref`s, keyed by the URL the `$ref` names; `None` for an inline
    /// schema. FR-081 reads property types through them.
    pub data_schema_documents: Option<Arc<std::collections::BTreeMap<String, Value>>>,
    /// Instance paths marked as references to the declaration's Properties
    /// rows. Compiled once with the data schema, never rediscovered per note.
    pub property_field_references: Arc<Vec<CompiledPropertyFieldReference>>,
    /// Parsed `body_extraction` DSL (FR-011), `None` when absent.
    /// Drives both `extract()` and `validate_document()` (FR-032).
    pub body_extraction: Option<ExtractionDsl>,
    /// Located record validation (FR-069), `None` when the archetype declares
    /// no `record_validation`.
    pub record_validation: Option<CompiledRecordValidation>,
    /// Carry-over fields with no DSL representation (FR-031-AC-3).
    pub carry_over: ArchetypeCarryOver,
}

#[derive(Debug, Clone)]
pub struct CompiledPropertyFieldReference {
    pub path: Vec<String>,
    pub row: PropertyFieldRow,
    pub conditions: Vec<CompiledPropertyFieldCondition>,
}

/// The Properties row a marked member has to name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyFieldRow {
    /// `true`: any row.
    Any,
    /// `"list"`: a row whose multiplicity admits more than one value.
    List,
}

/// The schema extension that marks a member as naming a Properties row.
const PROPERTY_FIELD_REFERENCE: &str = "x-quire-property-field-reference";

/// The applicator keywords the marker is read under. `items` is read as one
/// schema and not as a list.
const READ_KEYWORDS: [&str; 5] = ["properties", "items", "allOf", "anyOf", "oneOf"];

/// The other keywords that apply a subschema to the instance or a part of it.
const UNREAD_KEYWORDS: [&str; 15] = [
    "additionalItems",
    "additionalProperties",
    "contains",
    "contentSchema",
    "dependencies",
    "dependentSchemas",
    "else",
    "if",
    "not",
    "patternProperties",
    "prefixItems",
    "propertyNames",
    "then",
    "unevaluatedItems",
    "unevaluatedProperties",
];

/// The subschemas `node` applies or defines through `keyword`.
fn keyword_schemas<'a>(node: &'a Value, keyword: &str) -> Vec<&'a Value> {
    match (keyword, node.get(keyword)) {
        (_, None) => Vec::new(),
        (_, Some(Value::Array(schemas))) => schemas.iter().collect(),
        (
            "properties" | "patternProperties" | "dependentSchemas" | "dependencies" | "$defs"
            | "definitions",
            Some(Value::Object(schemas)),
        ) => schemas.values().collect(),
        (_, Some(schema)) => vec![schema],
    }
}

/// The refusal of a marker at a position the check does not read. A marker
/// that is silently ignored turns the check off.
fn unread_marker(position: &str, path: &[String]) -> SemanticFailure {
    let member = if path.is_empty() {
        "the schema root".to_string()
    } else {
        format!("schema member {:?}", path.join("."))
    };
    SemanticFailure::error(
        "semantic.invalid-value",
        "",
        format!("{PROPERTY_FIELD_REFERENCE} is not read {position} {member}"),
    )
}

/// Read the marker of the schema at `path`. An unknown value is an error.
#[implements("FR-069-AC-54")]
fn property_field_row(
    node: &Value,
    path: &[String],
) -> Result<Option<PropertyFieldRow>, SemanticFailure> {
    match node.get(PROPERTY_FIELD_REFERENCE) {
        None => Ok(None),
        Some(Value::Bool(true)) => Ok(Some(PropertyFieldRow::Any)),
        Some(Value::String(value)) if value == "list" => Ok(Some(PropertyFieldRow::List)),
        Some(other) => Err(SemanticFailure::error(
            "semantic.invalid-value",
            "",
            format!(
                "{PROPERTY_FIELD_REFERENCE} of schema member {:?} is {other}; it must be true or \"list\"",
                path.join(".")
            ),
        )),
    }
}

#[derive(Debug, Clone)]
pub struct CompiledPropertyFieldCondition {
    pub path: Vec<String>,
    pub validator: Arc<Validator>,
}

/// Compile every schema path whose property opts into Properties-row
/// reference validation. `documents` and `imports` are those of the data
/// validator, and `retrieved` holds what its compilation read besides them.
pub(crate) fn property_field_reference_paths(
    schema: &Value,
    documents: &std::collections::BTreeMap<String, Value>,
    imports: &[String],
    retrieved: &RetrievedDocuments,
) -> Result<Vec<CompiledPropertyFieldReference>, SemanticFailure> {
    let mut found = Vec::new();
    let retrieved = retrieved.lock().expect("no retriever panics");
    let read = retrieved.iter().map(|(_, document)| document);
    let mut others = documents.values().chain(read);
    if !holds_marker_name(schema) && !others.any(holds_marker_name) {
        return Ok(found);
    }
    // The references in a document resolve against its `$id`. A semantic-core
    // document is also resolved under the URLs that give another version.
    for (url, document) in documents {
        let id = document.get("$id").and_then(Value::as_str).unwrap_or(url);
        if id != url && documents.get(id) != Some(document) {
            let position = format!("in {url:?} with $id {id:?}, referenced from");
            return Err(unread_marker(&position, &[]));
        }
    }
    let documents = &SchemaDocuments {
        resolved: documents,
        imports,
    };
    collect_property_field_reference_paths(
        schema,
        schema,
        documents,
        &mut Vec::new(),
        &mut Vec::new(),
        &mut Vec::new(),
        &mut found,
    )?;
    // An `$id` can give a definition the URL of another document, a `$schema`
    // can change how it is read, and a file that only the validator reads is
    // not searched.
    for document in std::iter::once(schema).chain(documents.resolved.values()) {
        if let Some((keyword, value)) = rebased_below_root(document, id_keyword(document)) {
            let position = format!("under {keyword} {value} below");
            return Err(unread_marker(&position, &[]));
        }
    }
    if let Some((url, _)) = retrieved.first() {
        return Err(unread_marker(&format!("in {url:?}, referenced below"), &[]));
    }
    Ok(found)
}

/// The keywords whose value is data and not a schema.
const DATA_KEYWORDS: [&str; 4] = ["const", "default", "enum", "examples"];

/// The first `$id` (`id_keyword`) or `$schema` of a schema below `node`.
fn rebased_below_root<'a>(
    node: &'a Value,
    id_keyword: &'static str,
) -> Option<(&'static str, &'a Value)> {
    let keys = node.as_object()?.keys();
    let mut schemas = keys
        .filter(|key| !DATA_KEYWORDS.contains(&key.as_str()))
        .flat_map(|key| keyword_schemas(node, key));
    schemas.find_map(|schema| {
        let mut own = [id_keyword, "$schema"]
            .into_iter()
            .filter_map(|keyword| Some((keyword, schema.get(keyword)?)));
        own.find(|(_, value)| value.is_string())
            .or_else(|| rebased_below_root(schema, id_keyword))
    })
}

/// `targets` holds the `$ref` targets that contain `node`.
#[implements("FR-069-AC-55")]
fn collect_property_field_reference_paths<'a>(
    node: &'a Value,
    document: &'a Value,
    documents: &SchemaDocuments<'a>,
    path: &mut Vec<String>,
    targets: &mut Vec<&'a Value>,
    conditions: &mut Vec<CompiledPropertyFieldCondition>,
    found: &mut Vec<CompiledPropertyFieldReference>,
) -> Result<(), SemanticFailure> {
    if path.is_empty() && node.get(PROPERTY_FIELD_REFERENCE).is_some() {
        return Err(unread_marker("at", path));
    }
    if let Some(row) = property_field_row(node, path)? {
        found.push(CompiledPropertyFieldReference {
            path: path.clone(),
            row,
            conditions: conditions.clone(),
        });
    }
    if let Some((schema, target)) = documents.referenced(node, document, path)? {
        if !targets.iter().any(|open| std::ptr::eq(*open, schema)) {
            targets.push(schema);
            collect_property_field_reference_paths(
                schema, target, documents, path, targets, conditions, found,
            )?;
            targets.pop();
        } else if has_marker(schema, target, documents, path)? {
            return Err(unread_marker("under recursive $ref of", path));
        }
    }
    let item_list = node.get("items").filter(|items| items.is_array());
    for keyword in UNREAD_KEYWORDS
        .into_iter()
        .chain(item_list.map(|_| "items"))
    {
        for schema in keyword_schemas(node, keyword) {
            if has_marker(schema, document, documents, path)? {
                return Err(unread_marker(&format!("under {keyword} of"), path));
            }
        }
    }
    if let Some(properties) = node.get("properties").and_then(Value::as_object) {
        for (name, property) in properties {
            path.push(name.clone());
            collect_property_field_reference_paths(
                property, document, documents, path, targets, conditions, found,
            )?;
            path.pop();
        }
    }
    if let Some(items) = node.get("items") {
        path.push("*".to_string());
        collect_property_field_reference_paths(
            items, document, documents, path, targets, conditions, found,
        )?;
        path.pop();
    }
    if let Some(branches) = node.get("allOf").and_then(Value::as_array) {
        for branch in branches {
            collect_property_field_reference_paths(
                branch, document, documents, path, targets, conditions, found,
            )?;
        }
    }
    for keyword in ["anyOf", "oneOf"] {
        if let Some(branches) = node.get(keyword).and_then(Value::as_array) {
            for branch in branches {
                if !has_marker(branch, document, documents, path)? {
                    continue;
                }
                let validator = compile_branch_condition(branch, document, documents)?;
                conditions.push(CompiledPropertyFieldCondition {
                    path: path.clone(),
                    validator,
                });
                collect_property_field_reference_paths(
                    branch, document, documents, path, targets, conditions, found,
                )?;
                conditions.pop();
            }
        }
    }
    Ok(())
}

/// Whether `node` or a subschema it applies, at any position, has the marker.
/// `path` is the nearest member that is read.
fn has_marker<'a>(
    node: &'a Value,
    document: &'a Value,
    documents: &SchemaDocuments<'a>,
    path: &[String],
) -> Result<bool, SemanticFailure> {
    let mut targets: Vec<&Value> = Vec::new();
    let mut open = vec![(node, document)];
    while let Some((node, document)) = open.pop() {
        if node.get(PROPERTY_FIELD_REFERENCE).is_some() {
            return Ok(true);
        }
        if let Some((schema, target)) = documents.referenced(node, document, path)? {
            if !targets.iter().any(|known| std::ptr::eq(*known, schema)) {
                targets.push(schema);
                open.push((schema, target));
            }
        }
        for keyword in READ_KEYWORDS.iter().chain(&UNREAD_KEYWORDS) {
            let schemas = keyword_schemas(node, keyword).into_iter();
            open.extend(schemas.map(|schema| (schema, document)));
        }
    }
    Ok(false)
}

/// The member that holds the alternative in the copy of its document.
const CONDITION_MEMBER: &str = "x-quire-alternative";

/// Compile one `anyOf` or `oneOf` alternative inside a copy of its whole
/// document, so that every `$ref` in it keeps its meaning.
fn compile_branch_condition(
    branch: &Value,
    document: &Value,
    documents: &SchemaDocuments,
) -> Result<Arc<Validator>, SemanticFailure> {
    let id = document.get("$id").and_then(Value::as_str);
    let id = id.map_or("", |id| id.trim_end_matches('#'));
    let id = if id.is_empty() {
        "https://schemas.agent-ix.org/x-quire-alternative.json"
    } else {
        id
    };
    let mut holder = document.clone();
    holder[CONDITION_MEMBER] = branch.clone();
    let mut resolved = documents.resolved.clone();
    resolved.insert(id.to_string(), holder);
    let condition = serde_json::json!({"$ref": format!("{id}#/{CONDITION_MEMBER}")});
    compile_with_imports(&condition, &resolved, documents.imports).map(Arc::new)
}

/// Whether the name of the marker is a key anywhere in `value`.
fn holds_marker_name(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.contains_key(PROPERTY_FIELD_REFERENCE) || map.values().any(holds_marker_name)
        }
        Value::Array(items) => items.iter().any(holds_marker_name),
        _ => false,
    }
}

/// Keywords whose target depends on the evaluation path, or that change it.
const DYNAMIC_KEYWORDS: [&str; 3] = ["$dynamicRef", "$recursiveRef", "$dynamicAnchor"];

/// The keyword that sets the base URI of a schema in `document`.
fn id_keyword(document: &Value) -> &'static str {
    match schema_draft(document) {
        jsonschema::Draft::Draft4 => "id",
        _ => "$id",
    }
}

/// What the references of a data schema resolve against.
struct SchemaDocuments<'a> {
    resolved: &'a std::collections::BTreeMap<String, Value>,
    imports: &'a [String],
}

impl<'a> SchemaDocuments<'a> {
    /// The schema that the `$ref` of `node` applies, and its document. `None`
    /// is no `$ref`, or one to a declared import, which accepts any value.
    /// A reference that cannot be followed for certain is refused: skipping it
    /// could turn a marker off.
    #[implements("FR-069-AC-57")]
    fn referenced(
        &self,
        node: &Value,
        document: &'a Value,
        path: &[String],
    ) -> Result<Option<(&'a Value, &'a Value)>, SemanticFailure> {
        let refusal =
            |keyword: &str| unread_marker(&format!("under {keyword} {} of", node[keyword]), path);
        let nested_id = (!std::ptr::eq(node, document)).then(|| id_keyword(document));
        let mut unsafe_keywords = DYNAMIC_KEYWORDS.into_iter().chain(nested_id);
        if let Some(keyword) = unsafe_keywords.find(|keyword| node.get(keyword).is_some()) {
            return Err(refusal(keyword));
        }
        let Some(reference) = node.get("$ref").and_then(Value::as_str) else {
            return Ok(None);
        };
        let (url, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let is_own = document.get("$id").and_then(Value::as_str) == Some(url);
        let target = match self.resolved.get(url) {
            _ if url.is_empty() || is_own => document,
            Some(target) => target,
            None if import_package(url, self.imports).is_some() => return Ok(None),
            None => return Err(refusal("$ref")),
        };
        let pointer = percent_decode_str(fragment).decode_utf8_lossy();
        // A relative URL resolves against the base URI, and so does a
        // reference in a schema that the pointer reaches through an `$id`.
        let is_relative = !url.is_empty() && !url.contains("://");
        let passes_id = pointer.match_indices('/').skip(1).any(|(end, _)| {
            let passed = target.pointer(&pointer[..end]);
            passed.is_some_and(|schema| schema[id_keyword(target)].is_string())
        });
        match target.pointer(&pointer) {
            Some(schema) if !is_relative && !passes_id => Ok(Some((schema, target))),
            _ => Err(refusal("$ref")),
        }
    }
}

impl CompiledArchetype {
    /// `true` if this archetype can be validated — it has a frontmatter
    /// schema and/or a `body_extraction` contract. (An archetype with
    /// neither still trivially "validates", so this reports whether any
    /// substantive contract exists.)
    pub fn is_validatable(&self) -> bool {
        self.frontmatter_validator.is_some()
            || self.data_validator.is_some()
            || self.body_extraction.is_some()
    }

    /// Parsed body-extraction DSL, if any.
    pub fn body_extraction(&self) -> Option<&ExtractionDsl> {
        self.body_extraction.as_ref()
    }

    /// Compiled frontmatter-schema validator (FR-031-AC-4), if declared.
    pub fn frontmatter_validator(&self) -> Option<&Validator> {
        self.frontmatter_validator.as_deref()
    }

    /// Compiled `data_schema` validator (FR-031-AC-4), if declared.
    pub fn data_validator(&self) -> Option<&Validator> {
        self.data_validator.as_deref()
    }

    /// `defaults.id_pattern`, if declared (FR-031-AC-3).
    pub fn id_pattern(&self) -> Option<&str> {
        self.carry_over.id_pattern.as_deref()
    }

    /// `allowed_links` as verb → allowed target tokens, possibly empty
    /// (FR-040-AC-4; supersedes FR-031-AC-3's flat array per CR-001).
    pub fn allowed_links(&self) -> &crate::vocab::AllowedLinks {
        &self.carry_over.allowed_links
    }

    /// `roles` this object archetype opts into, possibly empty
    /// (FR-040-AC-5).
    pub fn roles(&self) -> &[String] {
        &self.carry_over.roles
    }

    /// The evidence kinds the records of this type are, with the place of each
    /// fact, possibly empty (FR-106).
    pub fn provides(&self) -> &crate::evidence_kinds::Provides {
        &self.carry_over.provides
    }

    /// `has_plugin` flag (FR-031-AC-3).
    pub fn has_plugin(&self) -> bool {
        self.carry_over.has_plugin
    }

    /// `grammar_ref`, if declared (FR-031-AC-3).
    pub fn grammar_ref(&self) -> Option<&str> {
        self.carry_over.grammar_ref.as_deref()
    }

    /// The object type's `construct` declaration exactly as the manifest
    /// states it, if declared (FR-031-AC-7). Returned raw: its meaning is
    /// owned by filament-core-data.
    pub fn construct(&self) -> Option<&Value> {
        self.carry_over.construct.as_ref()
    }
}

impl std::fmt::Debug for CompiledArchetype {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledArchetype")
            .field("name", &self.name)
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

/// Read + parse a JSON schema file that the caller names. BOM-strip per FR-013
/// notes. A file that a module names is read by the loader, not through this.
pub fn read_schema(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    parse_schema(path, bytes)
}

/// Parse the bytes of the schema file at `path`.
pub(crate) fn parse_schema(path: &Path, bytes: Vec<u8>) -> Result<Value, String> {
    let text = String::from_utf8(bytes)
        .map_err(|e| format!("schema {} is not utf-8: {e}", path.display()))?;
    let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    serde_json::from_str::<Value>(stripped)
        .map_err(|e| format!("schema {} is not valid JSON: {e}", path.display()))
}

/// Compile a parsed JSON Schema document into a runtime validator. A document
/// holding a number outside the finite `f64` range is refused.
///
/// The schema is the caller's own and not a module's, so a `file:` URL in it is
/// read wherever it points.
pub fn compile_schema(schema: &Value) -> Result<Validator, String> {
    compile_schema_recording(schema, &FileRefs::Caller, &Default::default())
}

/// [`compile_schema`] that reads the `file:` URLs `files` admits, and adds each
/// document it reads to `retrieved`.
pub(crate) fn compile_schema_recording(
    schema: &Value,
    files: &FileRefs,
    retrieved: &RetrievedDocuments,
) -> Result<Validator, String> {
    check_number_range(schema)
        .and_then(|()| check_ref_depth(schema, &Default::default(), schema_draft(schema)))
        .map_err(|e| format!("schema compile error: {e}"))?;
    schema_options(schema, files, retrieved)
        .build(schema)
        .map_err(|e| format!("schema compile error: {e}"))
}

/// Refuse a schema document holding, anywhere in it, a number with no finite
/// `f64` form (`999e999`). `serde_json` is built with `arbitrary_precision`
/// and keeps such a literal; `jsonschema` is not, assumes every number has an
/// `f64` form, and panics on one that does not.
pub(crate) fn check_number_range(schema: &Value) -> Result<(), String> {
    match number_outside_f64_range(schema) {
        None => Ok(()),
        Some((pointer, number)) => Err(format!(
            "number {number} at \"{pointer}\" is outside the supported range (finite f64)"
        )),
    }
}

/// The first number in `value` with no finite `f64` form, with its JSON pointer.
pub(crate) fn number_outside_f64_range(value: &Value) -> Option<(String, &serde_json::Number)> {
    match value {
        Value::Number(number) => number.as_f64().is_none().then(|| (String::new(), number)),
        Value::Array(items) => items.iter().enumerate().find_map(|(index, item)| {
            let (rest, number) = number_outside_f64_range(item)?;
            Some((format!("/{index}{rest}"), number))
        }),
        Value::Object(map) => map.iter().find_map(|(key, item)| {
            let (rest, number) = number_outside_f64_range(item)?;
            let key = key.replace('~', "~0").replace('/', "~1");
            Some((format!("/{key}{rest}"), number))
        }),
        Value::Null | Value::Bool(_) | Value::String(_) => None,
    }
}

/// The draft `schema` is compiled under, with the fallback this crate has
/// always applied: a schema that declares a known `$schema` is compiled under
/// that draft, and one that declares none (or one this validator does not
/// know) is compiled as draft-07.
///
/// `jsonschema` 0.18 defaulted to draft-07 for an undeclared or unknown
/// dialect; 0.56 defaults an undeclared one to 2020-12 and refuses an unknown
/// one. Taking either silently would change verdicts (draft-07 ignores
/// `unevaluatedProperties` and `prefixItems`, 2020-12 enforces them), so the
/// fallback is stated here instead. A schema that wants 2020-12 declares it.
pub(crate) fn schema_draft(schema: &Value) -> jsonschema::Draft {
    match jsonschema::Draft::Draft7.detect(schema) {
        jsonschema::Draft::Unknown => jsonschema::Draft::Draft7,
        draft => draft,
    }
}

/// Each document a retriever has read, with its URL. A file that is read twice
/// is listed twice, because it can change in between.
pub(crate) type RetrievedDocuments = Arc<Mutex<Vec<(String, Value)>>>;

/// The files that a compilation may read for a `file:` `$ref`.
#[derive(Debug, Clone, Default)]
pub(crate) enum FileRefs {
    /// A schema that reads no file.
    #[default]
    Refused,
    /// A schema of the module at this root: the files below it.
    Below(#[cfg_attr(not(feature = "resolve-file"), allow(dead_code))] PathBuf),
    /// A schema that the caller of [`compile_schema`] gives as its own.
    Caller,
}

/// Validation options for `schema` under [`schema_draft`]. The validator reads
/// the files that `files` admits, and each is added to `retrieved`.
#[implements("FR-013-AC-25")]
#[cfg_attr(not(feature = "resolve-file"), allow(unused_variables))]
pub(crate) fn schema_options(
    schema: &Value,
    files: &FileRefs,
    retrieved: &RetrievedDocuments,
) -> jsonschema::ValidationOptions<'static> {
    let options = jsonschema::options().with_draft(schema_draft(schema));
    #[cfg(feature = "resolve-file")]
    let options = options.with_retriever(CheckedFileRetriever {
        files: files.clone(),
        schema: schema.clone(),
        read: Mutex::default(),
        retrieved: Arc::clone(retrieved),
    });
    options
}

/// `jsonschema`'s `file:` retrieval with [`check_number_range`] applied to the
/// document read, which would otherwise reach the validator unchecked, and with
/// the limits of [`check_ref_depth`] applied to all documents read so far.
#[cfg(feature = "resolve-file")]
struct CheckedFileRetriever {
    files: FileRefs,
    schema: Value,
    /// The documents read for `schema`, by URL.
    read: Mutex<std::collections::BTreeMap<String, Value>>,
    retrieved: RetrievedDocuments,
}

#[cfg(feature = "resolve-file")]
impl jsonschema::Retrieve for CheckedFileRetriever {
    fn retrieve(
        &self,
        uri: &jsonschema::Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        if uri.scheme().as_str() != "file" {
            return Err(format!("retrieval is limited to files, cannot fetch {uri}").into());
        }
        let path = uri.path().as_str();
        // A drive path arrives as `/C:/...`.
        #[cfg(windows)]
        let path = path.trim_start_matches('/');
        let document: Value = match &self.files {
            FileRefs::Refused => {
                return Err(format!("this schema reads no file, cannot fetch {uri}").into())
            }
            FileRefs::Below(root) => {
                let file = read_below(root, Path::new(path), uri.as_str())?;
                serde_json::from_slice(&file.bytes)?
            }
            FileRefs::Caller => serde_json::from_reader(std::fs::File::open(path)?)?,
        };
        check_number_range(&document)?;
        let mut read = self.read.lock().map_err(|e| e.to_string())?;
        // `schema` is the first file.
        if read.len() + 2 > MAX_SCHEMA_FILES {
            let reason = format!("{uri} is file {} of one schema", MAX_SCHEMA_FILES + 1);
            return Err(format!("{reason}, the limit is {MAX_SCHEMA_FILES}").into());
        }
        read.insert(uri.to_string(), document.clone());
        check_ref_depth(&self.schema, &read, schema_draft(&self.schema))?;
        let mut retrieved = self.retrieved.lock().map_err(|e| e.to_string())?;
        retrieved.push((uri.to_string(), document.clone()));
        Ok(document)
    }
}

/// Convert a (module, archetype, path, reason) tuple into a
/// `ArchetypeLoadFailure` ready to be aggregated by the loader.
pub fn failure(
    module: &str,
    archetype: &str,
    path: PathBuf,
    reason: String,
) -> ArchetypeLoadFailure {
    ArchetypeLoadFailure {
        declaration: None,
        module: module.to_string(),
        archetype: archetype.to_string(),
        path,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;
    use std::fs;

    fn tmppath(suffix: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "quire-rs-compile-test-{}-{suffix}",
            std::process::id()
        ));
        p
    }

    #[test]
    fn read_schema_strips_bom() {
        let path = tmppath("bom.json");
        let mut bytes: Vec<u8> = b"\xEF\xBB\xBF".to_vec();
        bytes.extend_from_slice(br#"{"type": "object"}"#);
        fs::write(&path, &bytes).unwrap();
        let v = read_schema(&path).unwrap();
        assert_eq!(v, json!({"type": "object"}));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn compile_schema_accepts_object_constraint() {
        let schema = json!({
            "type": "object",
            "required": ["id"],
            "properties": {"id": {"type": "string"}}
        });
        let validator = compile_schema(&schema).expect("compile");
        let good = json!({"id": "FR-001"});
        let bad = json!({});
        assert!(validator.is_valid(&good));
        assert!(!validator.is_valid(&bad));
    }

    /// Verdict change from `jsonschema` 0.18.3, kept on purpose (quire-rs#429):
    /// 0.18.3 accepted `[1]` against this `$dynamicRef` schema, which the
    /// 2020-12 specification rejects. 0.56 rejects it.
    #[test]
    fn compile_schema_enforces_dynamic_ref_under_2020_12() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$defs": {"item": {"$dynamicAnchor": "T", "type": "string"}},
            "items": {"$dynamicRef": "#T"}
        });
        let validator = compile_schema(&schema).expect("compile");
        assert!(validator.is_valid(&json!(["a"])));
        assert!(!validator.is_valid(&json!([1])));
    }

    /// A schema with no `$schema` keeps the draft-07 reading it had under
    /// 0.18, where `unevaluatedProperties` is an unknown keyword; the same
    /// schema that declares 2020-12 enforces it.
    #[test]
    fn compile_schema_reads_an_undeclared_dialect_as_draft_07() {
        let body = json!({
            "type": "object",
            "properties": {"a": {"type": "string"}},
            "unevaluatedProperties": false
        });
        let extra = json!({"a": "x", "b": 1});
        let undeclared = compile_schema(&body).expect("compile");
        assert!(undeclared.is_valid(&extra));

        let mut declared = body.clone();
        declared["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
        let declared = compile_schema(&declared).expect("compile");
        assert!(!declared.is_valid(&extra));
        assert!(declared.is_valid(&json!({"a": "x"})));
    }

    /// 0.18 compiled a schema with an unrecognised `$schema` as draft-07;
    /// 0.56 refuses it, so the fallback is kept.
    #[test]
    fn compile_schema_reads_an_unknown_dialect_as_draft_07() {
        let schema = json!({"$schema": "http://example.invalid/dialect", "type": "string"});
        let validator = compile_schema(&schema).expect("compile");
        assert!(validator.is_valid(&json!("a")));
        assert!(!validator.is_valid(&json!(1)));
    }

    /// a `$ref` to a remote document is refused when the schema
    /// is compiled, not fetched.
    #[trace("FR-002-AC-7")]
    #[test]
    fn compile_schema_refuses_a_remote_ref() {
        let schema = json!({"$ref": "https://absent.invalid/other.json"});
        assert!(compile_schema(&schema).is_err());
    }

    #[test]
    fn compile_schema_rejects_malformed() {
        let schema = json!({"type": 99}); // type must be string or array
        assert!(compile_schema(&schema).is_err());
    }
}
