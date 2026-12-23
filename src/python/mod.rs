//! PyO3 bindings (FR-023) — feature-gated behind `python`.
//!
//! Exposes the engine to Python as the `quire` module: parse a single
//! document, walk a repo, and query a `Spec` corpus. Results are
//! structured Python objects (dicts / lists / the `Spec` class), never
//! JSON strings or subprocess output (StR-005-AC-4). Heavy Rust work
//! releases the GIL (NFR-016).
//!
//! First-party code here contains **no** `unsafe` — PyO3's macro-
//! generated unsafe is upstream (NFR-003-AC-4).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ix_trace_rs::implements;
use pyo3::exceptions::{PyException, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList};
use serde_json::Value;

use crate::ast::{QuireDocument, QuireSection};
use crate::corpus::resolve::Edge;
use crate::corpus::walk::LoadedDocument;
use crate::error::QuireError;
use crate::loader::compile::CompiledArchetype;

pyo3::create_exception!(quire, QuireBaseError, PyException);
pyo3::create_exception!(quire, QuireValidationError, QuireBaseError);
pyo3::create_exception!(quire, QuireSchemaError, QuireBaseError);
pyo3::create_exception!(quire, QuireParseError, QuireBaseError);

/// Implements: FR-023, FR-028
/// The `quire` Python module.
#[pymodule]
fn quire(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("QuireBaseError", py.get_type::<QuireBaseError>())?;
    m.add(
        "QuireValidationError",
        py.get_type::<QuireValidationError>(),
    )?;
    m.add("QuireSchemaError", py.get_type::<QuireSchemaError>())?;
    m.add("QuireParseError", py.get_type::<QuireParseError>())?;
    m.add_function(wrap_pyfunction!(parse_document, m)?)?;
    m.add_function(wrap_pyfunction!(load_repo, m)?)?;
    m.add_function(wrap_pyfunction!(validate, m)?)?;
    m.add_function(wrap_pyfunction!(validate_document, m)?)?;
    m.add_function(wrap_pyfunction!(check_grammar, m)?)?;
    m.add_function(wrap_pyfunction!(classify_properties, m)?)?;
    m.add_function(wrap_pyfunction!(input_contract, m)?)?;
    m.add_function(wrap_pyfunction!(input_skeleton, m)?)?;
    m.add_function(wrap_pyfunction!(validate_manifest, m)?)?;
    m.add_function(wrap_pyfunction!(extract, m)?)?;
    m.add_function(wrap_pyfunction!(extract_filament_core, m)?)?;
    m.add_function(wrap_pyfunction!(extract_semantic, m)?)?;
    m.add_function(wrap_pyfunction!(extract_core_data, m)?)?;
    m.add_function(wrap_pyfunction!(extract_frontmatter, m)?)?;
    m.add_function(wrap_pyfunction!(harvest_edges, m)?)?;
    m.add_class::<Spec>()?;
    m.add_class::<Registry>()?;
    m.add_class::<ExtractionContext>()?;
    Ok(())
}

/// Validate `data` against `archetype_name` from `module_root`.
/// Raises `QuireValidationError` on schema violation (carrying field
/// path), `QuireSchemaError` if the module / archetype fails to load.
#[implements("FR-028-AC-8")]
#[pyfunction]
fn validate(
    py: Python<'_>,
    archetype_name: &str,
    module_root: &str,
    data: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let value = py_to_json(data)?;
    let module = module_root.to_string();
    let name = archetype_name.to_string();
    py.detach(|| -> PyResult<()> {
        let registry = crate::Registry::load_module(Path::new(&module))
            .map_err(quire_error_to_schema_pyerr)?;
        let arch = registry
            .archetype(&name)
            .ok_or_else(|| QuireSchemaError::new_err(format!("unknown archetype: {name}")))?;
        crate::validate(arch, &value).map_err(quire_error_to_validation_pyerr)
    })
}

/// Validate an authored markdown `document_text` against
/// `archetype_name` from `module_root` (FR-032 — the default,
/// markdown-default path). Composes the `type` archetype with the
/// frontmatter `object:` archetype (FR-032-AC-11..13). Returns
/// `{is_valid: bool, errors: [{message, line, reason}],
/// warnings: [{message, line, reason}]}` — object errors merge into
/// `errors`; an unknown `object:` is a `warnings` entry. Raises
/// `QuireSchemaError` if the module / archetype fails to load, and the
/// `UnknownArchetype`-style `QuireSchemaError` for an unknown archetype
/// (parity with `validate`). `bundle_package` (`<org>/<repo>`) is the
/// document's bundle: relationship targets qualify under it (FR-076); when
/// absent, a `## Relationships` table is `unavailable` with
/// `no-bundle-package`.
#[pyfunction]
#[pyo3(signature = (archetype_name, module_root, document_text, bundle_package=None))]
fn validate_document<'py>(
    py: Python<'py>,
    archetype_name: &str,
    module_root: &str,
    document_text: &str,
    bundle_package: Option<&str>,
) -> PyResult<Bound<'py, PyDict>> {
    let module = module_root.to_string();
    let name = archetype_name.to_string();
    let text = document_text.to_string();
    let bundle_package = bundle_package.map(str::to_string);

    let result = py.detach(|| -> PyResult<crate::validate_document::ValidationResult> {
        let registry = crate::Registry::load_module(Path::new(&module))
            .map_err(quire_error_to_schema_pyerr)?;
        let arch = registry
            .archetype(&name)
            .ok_or_else(|| QuireSchemaError::new_err(format!("unknown archetype: {name}")))?;
        // Composed type+object validation (FR-032-AC-11..13): the binding
        // has the registry, so resolve the frontmatter `object:` archetype
        // too. Object errors merge into `errors`; an unknown `object:` is
        // surfaced as a `warnings` entry.
        Ok(match bundle_package.as_deref() {
            Some(package) => {
                crate::validate_document_in_bundle(&registry, arch, &text, package, None)
            }
            None => crate::validate_document_in_registry(&registry, arch, &text),
        })
    })?;

    let out = PyDict::new(py);
    out.set_item("is_valid", result.is_valid)?;
    let errors = PyList::empty(py);
    for e in &result.errors {
        let d = PyDict::new(py);
        d.set_item("message", &e.message)?;
        d.set_item("line", e.line)?;
        d.set_item("reason", e.reason.as_str())?;
        errors.append(d)?;
    }
    out.set_item("errors", errors)?;
    let warnings = PyList::empty(py);
    for w in &result.warnings {
        let d = PyDict::new(py);
        d.set_item("message", &w.message)?;
        d.set_item("line", w.line)?;
        d.set_item("reason", w.reason.as_str())?;
        warnings.append(d)?;
    }
    out.set_item("warnings", warnings)?;
    Ok(out)
}

/// Load the registry for a grammar function's `module_root`: one module
/// directory (it has `manifest.yaml`) or a search root of module directories.
/// A root that loads no module raises `QuireSchemaError`, so a bad path never
/// reads as a module that declares no vocabulary.
#[implements("FR-028-AC-11")]
fn grammar_registry(module_root: &str) -> PyResult<crate::Registry> {
    let path = Path::new(module_root);
    let registry = if path.join("manifest.yaml").is_file() {
        crate::Registry::load_module(path)
    } else {
        crate::Registry::load_from(&[path])
    }
    .map_err(quire_error_to_schema_pyerr)?;
    if registry.module_names().next().is_none() {
        let mut message = format!("no module loaded from module_root: {module_root}");
        for failure in registry.failures() {
            message.push_str(&format!("; {}: {}", failure.path.display(), failure.reason));
        }
        return Err(QuireSchemaError::new_err(message));
    }
    Ok(registry)
}

/// Run the requirement-grammar bundle `grammar_ref` (e.g. `iso-spec-core`)
/// against `document_text` as the resolved `archetype` (FR-042). Returns the
/// list of grammar findings — the same findings the in-process Rust
/// `check_document_grammar` produces — each a dict
/// `{grammar, check, pattern, message, line, statement, severity}`. Unlike
/// `validate_document`, this surfaces the findings directly (not folded into
/// validation warnings) so the corpus report and review lens can consume them.
#[pyfunction]
#[pyo3(signature = (grammar_ref, archetype, document_text, module_root=None))]
fn check_grammar<'py>(
    py: Python<'py>,
    grammar_ref: &str,
    archetype: &str,
    document_text: &str,
    module_root: Option<&str>,
) -> PyResult<Bound<'py, PyList>> {
    let gref = grammar_ref.to_string();
    let arch = archetype.to_string();
    let text = document_text.to_string();
    let module = module_root.map(str::to_string);

    let findings = py.detach(|| -> PyResult<Vec<crate::grammar::GrammarFinding>> {
        let doc = crate::parse_document(&text);
        let line_offset = crate::validate_document::body_line_offset(&text);
        // FR-043: with a module, apply its merged lexicon; without, empty.
        let empty = crate::grammar::GrammarLexicon::empty();
        // `module_root` may be a single module dir (has `manifest.yaml`) or a
        // search root whose children are modules — merged like the CLI does.
        let registry = module.as_deref().map(grammar_registry).transpose()?;
        let lexicon = registry.as_ref().map_or(&empty, |r| r.lexicon_matcher());
        // FR-048: with a module, apply its merged severity map (an `off` check
        // is dropped, an `error` check is surfaced as such); without, the
        // all-default map keeps every finding a warning.
        let severity = match registry.as_ref() {
            Some(r) => r.grammar_severity(),
            None => crate::grammar::default_severity(),
        };
        // FR-047: likewise for the observable-verb vocabulary — module data
        // over the engine's built-in defaults.
        let observable = match registry.as_ref() {
            Some(r) => r.observable_verbs_matcher(),
            None => crate::grammar::default_observable_verbs(),
        };
        // CR-014: the vacuity vocabulary travels the same way.
        let vacuous = match registry.as_ref() {
            Some(r) => r.vacuous_predicates_matcher(),
            None => crate::grammar::default_vacuous_predicates(),
        };
        Ok(crate::grammar::apply_severity(
            crate::grammar::check_document_grammar(
                &gref,
                &arch,
                &doc,
                line_offset,
                crate::grammar::GrammarVocabularies {
                    lexicon,
                    observable,
                    vacuous,
                    idioms: match registry.as_ref() {
                        Some(r) => r.property_idioms_matcher(),
                        None => crate::grammar::property::default_property_idioms(),
                    },
                    ambiguous: match registry.as_ref() {
                        Some(r) => r.ambiguity_terms_matcher(),
                        None => crate::grammar::default_ambiguity_terms(),
                    },
                },
            ),
            severity,
        ))
    })?;

    let out = PyList::empty(py);
    for f in findings {
        let d = PyDict::new(py);
        d.set_item("grammar", &f.grammar)?;
        d.set_item("check", &f.check)?;
        d.set_item("pattern", f.pattern.as_deref())?;
        d.set_item("message", &f.message)?;
        d.set_item("line", f.line)?;
        d.set_item("statement", &f.statement)?;
        d.set_item("severity", f.severity.as_str())?;
        out.append(d)?;
    }
    Ok(out)
}

/// Classify the binding acceptance criteria of `document_text` by **property
/// shape** (FR-052) as the resolved `archetype`, under the grammar bundle
/// `grammar_ref`. Returns the same records the in-process Rust
/// `classify_document_properties` produces, each a dict `{row_id, statement,
/// line, shape, property, extractable, extraction, domain, precondition, oracle,
/// signals, obligation}`; a span is `{start, end, text}` or `None`, and an
/// absent obligation is `None`.
///
/// This surface carries **no severity and no check id** and never folds into a
/// validation result: the classification is metadata a generator consumes, not
/// a verdict (FR-052-CON-1). Span offsets are byte offsets into `statement`,
/// which is untruncated — the accompanying `text` is what a UTF-16 consumer
/// should read.
#[pyfunction]
#[pyo3(signature = (grammar_ref, archetype, document_text, module_root=None))]
#[implements("FR-052-AC-11")]
fn classify_properties<'py>(
    py: Python<'py>,
    grammar_ref: &str,
    archetype: &str,
    document_text: &str,
    module_root: Option<&str>,
) -> PyResult<Bound<'py, PyList>> {
    let gref = grammar_ref.to_string();
    let arch = archetype.to_string();
    let text = document_text.to_string();
    let module = module_root.map(str::to_string);

    let records = py.detach(
        || -> PyResult<Vec<crate::grammar::property::AcClassification>> {
            let doc = crate::parse_document(&text);
            let line_offset = crate::validate_document::body_line_offset(&text);
            let empty = crate::grammar::GrammarLexicon::empty();
            let registry = module.as_deref().map(grammar_registry).transpose()?;
            let lexicon = registry.as_ref().map_or(&empty, |r| r.lexicon_matcher());
            let observable = match registry.as_ref() {
                Some(r) => r.observable_verbs_matcher(),
                None => crate::grammar::default_observable_verbs(),
            };
            let vacuous = match registry.as_ref() {
                Some(r) => r.vacuous_predicates_matcher(),
                None => crate::grammar::default_vacuous_predicates(),
            };
            // FR-052-AC-8: module idioms over the engine built-ins.
            let idioms = match registry.as_ref() {
                Some(r) => r.property_idioms_matcher(),
                None => crate::grammar::property::default_property_idioms(),
            };
            // FR-056: module ambiguity terms over the engine built-ins, the
            // same layering the other three vocabularies use.
            let ambiguous = match registry.as_ref() {
                Some(r) => r.ambiguity_terms_matcher(),
                None => crate::grammar::default_ambiguity_terms(),
            };
            Ok(crate::grammar::classify_document_properties(
                &gref,
                &arch,
                &doc,
                line_offset,
                crate::grammar::GrammarVocabularies {
                    lexicon,
                    observable,
                    vacuous,
                    idioms,
                    ambiguous,
                },
            ))
        },
    )?;

    let span_dict =
        |span: Option<&crate::grammar::property::Span>| -> PyResult<Option<Bound<'py, PyDict>>> {
            match span {
                None => Ok(None),
                Some(s) => {
                    let d = PyDict::new(py);
                    d.set_item("start", s.start)?;
                    d.set_item("end", s.end)?;
                    d.set_item("text", &s.text)?;
                    Ok(Some(d))
                }
            }
        };

    let out = PyList::empty(py);
    for r in records {
        let d = PyDict::new(py);
        d.set_item("row_id", r.row_id.as_deref())?;
        d.set_item("statement", &r.statement)?;
        d.set_item("line", r.line)?;
        d.set_item("shape", r.shape.as_str())?;
        d.set_item("property", r.property.as_str())?;
        d.set_item("extractable", r.extractable)?;
        d.set_item("extraction", r.extraction.as_str())?;
        d.set_item("domain", span_dict(r.domain.as_ref())?)?;
        d.set_item("precondition", span_dict(r.precondition.as_ref())?)?;
        d.set_item("oracle", span_dict(r.oracle.as_ref())?)?;
        d.set_item("signals", r.signals)?;
        let obligation = serde_json::to_value(&r.obligation).map_err(|error| {
            PyValueError::new_err(format!("obligation serialization failed: {error}"))
        })?;
        d.set_item("obligation", json_to_py(py, &obligation)?)?;
        out.append(d)?;
    }
    Ok(out)
}

/// Return the input contract for `archetype_name` from `module_root`
/// (FR-029 recast) as a JSON-serializable dict: `{archetype,
/// frontmatter_schema, sections, diagnostics}`. Derived from the loaded
/// module (frontmatter schema + body_extraction asserts), never from
/// rendered markdown. Unknown archetype → `QuireSchemaError`.
#[pyfunction]
fn input_contract<'py>(
    py: Python<'py>,
    archetype_name: &str,
    module_root: &str,
) -> PyResult<Bound<'py, PyAny>> {
    let module = module_root.to_string();
    let name = archetype_name.to_string();
    let json = py.detach(|| -> PyResult<Value> {
        let registry = crate::Registry::load_module(Path::new(&module))
            .map_err(quire_error_to_schema_pyerr)?;
        let contract =
            crate::input_contract_for(&registry, &name).map_err(quire_error_to_schema_pyerr)?;
        Ok(contract.to_json())
    })?;
    json_to_py(py, &json)
}

/// Return the markdown authoring skeleton for `archetype_name` from
/// `module_root` (FR-029 recast) — the artifact handed to an authoring
/// agent. When `object` is given (FR-040-AC-11), the skeleton's
/// Relationships block lists the composed (artifact ∪ object) edge
/// vocabulary. Unknown archetype → `QuireSchemaError`.
#[pyfunction]
#[pyo3(signature = (archetype_name, module_root, object=None))]
fn input_skeleton(
    py: Python<'_>,
    archetype_name: &str,
    module_root: &str,
    object: Option<&str>,
) -> PyResult<String> {
    let module = module_root.to_string();
    let name = archetype_name.to_string();
    let object = object.map(str::to_string);
    py.detach(|| -> PyResult<String> {
        let registry = crate::Registry::load_module(Path::new(&module))
            .map_err(quire_error_to_schema_pyerr)?;
        let contract = crate::input_contract_for_object(&registry, &name, object.as_deref())
            .map_err(quire_error_to_schema_pyerr)?;
        Ok(contract.skeleton())
    })
}

/// Validate an arbitrary `payload` (dict) against the JSON Schema at
/// `schema_path`. Uses the same `jsonschema` validator the engine
/// uses internally. Returns a list of structured violations
/// (`[]` means valid); `QuireSchemaError` is raised if the schema file
/// fails to load / compile.
#[implements("FR-028-AC-8")]
#[pyfunction]
fn validate_manifest<'py>(
    py: Python<'py>,
    payload: &Bound<'_, PyAny>,
    schema_path: &str,
) -> PyResult<Bound<'py, PyList>> {
    let value = py_to_json(payload)?;
    let path = schema_path.to_string();
    let violations = py.detach(
        || -> PyResult<Vec<crate::validate::SchemaValidationDetail>> {
            let schema = crate::loader::compile::read_schema(Path::new(&path)).map_err(|m| {
                QuireSchemaError::new_err(format!("schema read failed at {path}: {m}"))
            })?;
            let validator = crate::loader::compile::compile_schema(&schema)
                .map_err(|m| QuireSchemaError::new_err(format!("schema compile failed: {m}")))?;
            Ok(validator
                .iter_errors(&value)
                .map(|e| crate::validate::schema_validation_detail(&e))
                .collect())
        },
    )?;

    let out = PyList::empty(py);
    for detail in violations {
        let d = PyDict::new(py);
        d.set_item("path", detail.path)?;
        d.set_item("message", detail.message)?;
        d.set_item("schema_keyword", detail.schema_keyword)?;
        out.append(d)?;
    }
    Ok(out)
}

/// Parse `document_text`, evaluate `archetype_name`'s `body_extraction`
/// DSL, and return `{extraction: [...], edges: [{target, edge_type}, ...]}`.
/// Raises `QuireSchemaError` on module / archetype load failure,
/// `QuireParseError` if the archetype has no `body_extraction` DSL.
#[implements("FR-028-AC-8")]
#[pyfunction]
fn extract<'py>(
    py: Python<'py>,
    archetype_name: &str,
    module_root: &str,
    document_text: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let module = module_root.to_string();
    let name = archetype_name.to_string();
    let text = document_text.to_string();

    struct ExtractOut {
        records: Vec<serde_json::Map<String, Value>>,
        edges: Vec<(String, String)>,
    }

    let outcome: PyResult<ExtractOut> = py.detach(|| {
        let registry = crate::Registry::load_module(Path::new(&module))
            .map_err(quire_error_to_schema_pyerr)?;
        let arch = registry
            .archetype(&name)
            .ok_or_else(|| QuireSchemaError::new_err(format!("unknown archetype: {name}")))?;
        let dsl = arch.body_extraction().ok_or_else(|| {
            QuireParseError::new_err(format!("archetype {name} has no body_extraction DSL"))
        })?;
        let doc = crate::parse_document(&text);
        let result = crate::extract(&doc, dsl).map_err(quire_error_to_pyerr)?;

        // Harvest edges off a LoadedDocument view.
        let id = doc
            .frontmatter
            .as_ref()
            .and_then(|fm| fm.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let loaded = LoadedDocument::from_parsed(std::path::PathBuf::new(), id, None, doc);
        let edges = crate::harvest_edges(&loaded);
        Ok(ExtractOut {
            records: result.records,
            edges,
        })
    });
    let outcome = outcome?;

    let out = PyDict::new(py);
    let records = PyList::empty(py);
    for r in &outcome.records {
        records.append(json_to_py(py, &Value::Object(r.clone()))?)?;
    }
    out.set_item("extraction", records)?;
    let edge_list = PyList::empty(py);
    for (target, edge_type) in &outcome.edges {
        let d = PyDict::new(py);
        d.set_item("target", target)?;
        d.set_item("edge_type", edge_type)?;
        edge_list.append(d)?;
    }
    out.set_item("edges", edge_list)?;
    Ok(out)
}

/// Run canonical Filament core-data extraction for one markdown
/// document. Accepts the JSON-serializable input shape from
/// `crate::filament::FilamentExtractionInput` as a native Python dict
/// and returns a native Python dict compatible with
/// `CoreExtractionResult`.
#[pyfunction]
fn extract_core_data<'py>(
    py: Python<'py>,
    input: &Bound<'_, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    extract_filament_core(py, input)
}

/// Run canonical Filament extraction for one markdown document. Accepts and
/// returns native Python JSON-ish values without subprocess or stdio policy.
#[pyfunction]
fn extract_filament_core<'py>(
    py: Python<'py>,
    input: &Bound<'_, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let value = py_to_json(input)?;
    let request: crate::filament::FilamentExtractionInput =
        serde_json::from_value(value).map_err(|err| PyTypeError::new_err(err.to_string()))?;
    let result = py.detach(|| crate::filament::extract_filament_core(request));
    let value =
        serde_json::to_value(result).map_err(|err| QuireParseError::new_err(err.to_string()))?;
    json_to_py(py, &value)
}

/// FR-072 semantic extraction for one document. `request` is a mapping:
/// `markdown`, `module` (contractVersion, package, exports,
/// imports, compatibilityPosture, legacyForms), optional `path`,
/// `sourceIdentity`, `scope`, `bundle` (BundleIndex), and
/// `required` ({properties, invariants, operations}). Returns the
/// `semantic-v1` record as native values.
#[pyfunction]
fn extract_semantic<'py>(
    py: Python<'py>,
    request: &Bound<'_, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let value = py_to_json(request)?;
    let record = crate::semantic::python_entry::extract_semantic_json(&value)
        .map_err(PyTypeError::new_err)?;
    let value =
        serde_json::to_value(record).map_err(|err| QuireParseError::new_err(err.to_string()))?;
    json_to_py(py, &value)
}

/// Extract frontmatter and body from `text` using the Rust FR-006 parser.
/// Returns `{frontmatter: dict | None, body: str}`.
#[implements("FR-028-AC-8")]
#[pyfunction]
fn extract_frontmatter<'py>(py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyDict>> {
    let text = text.to_owned();
    let result = py.detach(move || crate::extract_frontmatter(&text));
    let out = PyDict::new(py);
    match result.frontmatter.as_ref() {
        None => out.set_item("frontmatter", py.None())?,
        Some(fm) => {
            let frontmatter = PyDict::new(py);
            for (k, v) in fm {
                frontmatter.set_item(k, json_to_py(py, v)?)?;
            }
            out.set_item("frontmatter", frontmatter)?;
        }
    }
    out.set_item("body", result.body)?;
    Ok(out)
}

/// Harvest `ix://` + frontmatter `relationships` edges off `doc` —
/// either a parsed document dict (from `parse_document`) or raw
/// markdown text. Returns `[{target, edge_type}, ...]` sorted.
#[implements("FR-028-AC-8")]
#[pyfunction]
fn harvest_edges<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    // Accept either a string (parse it) or a dict (we re-extract raw
    // by serializing through parse_document). For dict input we read
    // `frontmatter`/`raw` if present; otherwise fall back to text.
    let (raw, frontmatter) = if let Ok(s) = doc.extract::<String>() {
        (Some(s), None)
    } else if let Ok(d) = doc.cast::<PyDict>() {
        // Reconstruct a minimal QuireDocument view from the dict.
        let raw = d
            .get_item("raw")?
            .and_then(|v| v.extract::<String>().ok())
            .unwrap_or_default();
        let value = py_to_json(d.as_any())?;
        // Re-parse from raw if available (canonical); else build a
        // doc with frontmatter-only edges from the dict.
        if !raw.is_empty() {
            (Some(raw), None)
        } else {
            // Build a QuireDocument with frontmatter only.
            let mut fm: serde_json::Map<String, Value> = serde_json::Map::new();
            if let Value::Object(map) = &value {
                if let Some(Value::Object(fmap)) = map.get("frontmatter") {
                    for (k, v) in fmap {
                        fm.insert(k.clone(), v.clone());
                    }
                }
            }
            (None, if fm.is_empty() { None } else { Some(fm) })
        }
    } else {
        return Err(PyTypeError::new_err(
            "harvest_edges expects a str (markdown) or dict (parsed doc)",
        ));
    };

    let edges = py.detach(move || {
        let qdoc = match raw {
            Some(raw) => crate::parse_document(&raw),
            None => QuireDocument {
                preamble: None,
                sections: Vec::new(),
                raw: String::new(),
                frontmatter,
            },
        };
        let loaded =
            LoadedDocument::from_parsed(std::path::PathBuf::new(), String::new(), None, qdoc);
        crate::harvest_edges(&loaded)
    });
    let out = PyList::empty(py);
    for (target, edge_type) in &edges {
        let d = PyDict::new(py);
        d.set_item("target", target)?;
        d.set_item("edge_type", edge_type)?;
        out.append(d)?;
    }
    Ok(out)
}

/// Parse one markdown document into a structured dict
/// (`{frontmatter, preamble, sections}`).
#[pyfunction]
fn parse_document<'py>(py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyDict>> {
    let doc = crate::parse_document(text);
    document_to_py(py, &doc)
}

/// Walk `root`, parse every markdown file, and return a list of
/// `{path, id, uuid, doc}` dicts. The Rust walk runs with the GIL
/// released (NFR-016).
#[implements("FR-023-AC-5")]
#[pyfunction]
fn load_repo<'py>(py: Python<'py>, root: &str) -> PyResult<Bound<'py, PyList>> {
    let load = py.detach(|| {
        use rayon::prelude::*;
        let load = crate::load_repo(Path::new(root));
        // This binding returns every parsed body, so force the lazy body
        // tier here (CR-047) — in parallel, on the rayon pool, with the
        // GIL still released — rather than one by one during conversion.
        load.documents.par_iter().for_each(|d| {
            d.body();
        });
        load
    });
    let list = PyList::empty(py);
    for d in &load.documents {
        let item = PyDict::new(py);
        item.set_item("path", d.path.to_string_lossy().into_owned())?;
        item.set_item("id", &d.id)?;
        item.set_item("uuid", d.uuid.map(|u| u.to_string()))?;
        item.set_item("doc", document_to_py(py, d.body())?)?;
        list.append(item)?;
    }
    Ok(list)
}

/// A loaded, resolved spec corpus (FR-025/026/027).
#[pyclass(name = "Spec")]
struct Spec {
    inner: crate::Spec,
}

#[pymethods]
impl Spec {
    /// Load + resolve a `spec/` tree. GIL released during the Rust work.
    #[staticmethod]
    fn from_path(py: Python<'_>, root: &str) -> Self {
        let inner = py.detach(|| crate::Spec::from_path(Path::new(root)));
        Spec { inner }
    }

    fn __len__(&self) -> usize {
        self.inner.len()
    }

    /// Artifact ids of every document of `artifact_type`, sorted.
    fn by_type(&self, ty: &str) -> Vec<String> {
        self.inner
            .by_type(ty)
            .iter()
            .map(|d| d.id.clone())
            .collect()
    }

    /// `{id, uuid, path, type}` for one artifact, or `None`.
    fn by_id<'py>(&self, py: Python<'py>, id: &str) -> PyResult<Option<Bound<'py, PyDict>>> {
        match self.inner.by_id(id) {
            None => Ok(None),
            Some(d) => {
                let item = PyDict::new(py);
                item.set_item("id", &d.id)?;
                item.set_item("uuid", d.uuid.map(|u| u.to_string()))?;
                item.set_item("path", d.path.to_string_lossy().into_owned())?;
                item.set_item("type", d.concept_type())?;
                Ok(Some(item))
            }
        }
    }

    /// Resolved edges referencing `id` (reverse lookup), as
    /// `(source, edge_type)` tuples.
    fn referencing(&self, id: &str) -> Vec<(String, String)> {
        self.inner
            .referencing(id)
            .iter()
            .map(|e| (e.source.clone(), e.edge_type.clone()))
            .collect()
    }

    /// Ids of artifacts of `of_type` lacking a resolved
    /// `missing_edge_type` edge (optionally toward `toward_type`).
    #[pyo3(signature = (of_type, missing_edge_type, toward_type=None))]
    fn orphans(
        &self,
        of_type: &str,
        missing_edge_type: &str,
        toward_type: Option<&str>,
    ) -> Vec<String> {
        self.inner
            .orphans(of_type, missing_edge_type, toward_type)
            .iter()
            .map(|d| d.id.clone())
            .collect()
    }

    /// Dangling edges as `(source, target, edge_type)` tuples.
    fn dangling(&self) -> Vec<(String, String, String)> {
        self.inner.dangling().iter().map(edge_tuple).collect()
    }

    /// Human-readable load + resolution diagnostics.
    fn diagnostics(&self) -> Vec<String> {
        self.inner
            .diagnostics()
            .iter()
            .map(|d| d.to_string())
            .collect()
    }
}

fn edge_tuple(e: &&Edge) -> (String, String, String) {
    (e.source.clone(), e.target.clone(), e.edge_type.clone())
}

/// A loaded archetype registry (FR-013) — schema validation surface
/// for Python (FR-023).
#[pyclass(name = "Registry")]
struct Registry {
    inner: crate::Registry,
}

#[pymethods]
impl Registry {
    /// Load archetypes from one or more search paths.
    #[staticmethod]
    fn load_from(py: Python<'_>, paths: Vec<String>) -> PyResult<Self> {
        let inner = py
            .detach(|| {
                let refs: Vec<&Path> = paths.iter().map(Path::new).collect();
                crate::Registry::load_from(&refs)
            })
            .map_err(quire_error_to_pyerr)?;
        Ok(Registry { inner })
    }

    /// Load from `IX_FILAMENT_MODULES_PATH` / `IX_SCHEMA_PATH` /
    /// `~/.ix/filament/modules/`.
    #[staticmethod]
    fn from_env(py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(crate::Registry::from_env)
            .map_err(quire_error_to_pyerr)?;
        Ok(Registry { inner })
    }

    /// Names of all loaded archetypes, sorted.
    fn archetype_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.inner.archetype_names().map(str::to_string).collect();
        names.sort();
        names
    }

    /// Validate `data` against `archetype`'s schema. Returns the list of
    /// violations (empty = valid); each is a dict with `archetype`,
    /// `field_path`, `expected`, `observed` (NFR-005). Raises if the
    /// archetype is unknown.
    fn validate<'py>(
        &self,
        py: Python<'py>,
        archetype: &str,
        data: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let arch = self
            .inner
            .archetype(archetype)
            .ok_or_else(|| PyValueError::new_err(format!("unknown archetype: {archetype}")))?;
        let value = py_to_json(data)?;

        let violations = PyList::empty(py);
        if let Err(errors) = crate::validate_all(arch, &value) {
            for e in &errors {
                violations.append(violation_to_py(py, e)?)?;
            }
        }
        Ok(violations)
    }
}

fn violation_to_py<'py>(py: Python<'py>, e: &QuireError) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    match e {
        QuireError::SchemaViolation {
            archetype,
            field_path,
            expected,
            observed,
        } => {
            d.set_item("archetype", archetype)?;
            d.set_item("field_path", field_path)?;
            d.set_item("expected", expected)?;
            d.set_item("observed", observed)?;
        }
        other => {
            d.set_item("error", other.to_string())?;
        }
    }
    Ok(d)
}

/// Pure compiled extraction state built from caller-provided ObjectType
/// definitions. This is intentionally not a source registry: it does
/// not read `~/.ix`, module paths, environment variables, or HTTP.
#[pyclass(name = "ExtractionContext")]
struct ExtractionContext {
    objects: BTreeMap<String, Arc<CompiledArchetype>>,
}

#[pymethods]
impl ExtractionContext {
    /// Compile ObjectType-shaped dicts into an in-memory extraction
    /// context. Accepts either `[{...}]` or `{"items": [{...}]}`.
    #[staticmethod]
    fn from_object_types(py: Python<'_>, object_types: &Bound<'_, PyAny>) -> PyResult<Self> {
        let value = py_to_json(object_types)?;
        let objects = py.detach(|| compile_object_types(value))?;
        Ok(Self { objects })
    }

    fn object_type_names(&self) -> Vec<String> {
        self.objects.keys().cloned().collect()
    }

    fn validate<'py>(
        &self,
        py: Python<'py>,
        object_type: &str,
        data: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let arch = self
            .objects
            .get(object_type)
            .ok_or_else(|| PyValueError::new_err(format!("unknown object type: {object_type}")))?;
        let value = py_to_json(data)?;

        let violations = PyList::empty(py);
        if let Err(errors) = crate::validate_all(arch, &value) {
            for e in &errors {
                violations.append(violation_to_py(py, e)?)?;
            }
        }
        Ok(violations)
    }

    /// Extract records for `object_type` from caller-provided document
    /// parts. `frontmatter` is the parsed YAML object supplied by the
    /// host workflow; `body` is the markdown body text.
    fn extract<'py>(
        &self,
        py: Python<'py>,
        object_type: &str,
        frontmatter: &Bound<'py, PyAny>,
        body: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let arch = self
            .objects
            .get(object_type)
            .ok_or_else(|| PyValueError::new_err(format!("unknown object type: {object_type}")))?;
        let dsl = arch.body_extraction().ok_or_else(|| {
            QuireParseError::new_err(format!(
                "object type {object_type} has no body_extraction DSL"
            ))
        })?;
        let fm = py_to_json(frontmatter)?;
        let body = body.to_string();
        let arch = Arc::clone(arch);
        let dsl = dsl.clone();

        let outcome = py.detach(|| -> PyResult<crate::extract::ExtractionResult> {
            let mut doc = crate::parse_document(&body);
            doc.frontmatter = match fm {
                Value::Object(map) if !map.is_empty() => Some(map),
                _ => None,
            };
            let result = crate::extract(&doc, &dsl).map_err(quire_error_to_pyerr)?;
            for record in &result.records {
                let value = Value::Object(record.clone());
                crate::validate(&arch, &value).map_err(quire_error_to_validation_pyerr)?;
            }
            Ok(result)
        })?;

        let out = PyDict::new(py);
        let records = PyList::empty(py);
        for r in &outcome.records {
            records.append(json_to_py(py, &Value::Object(r.clone()))?)?;
        }
        out.set_item("extraction", records)?;
        let edges = PyList::empty(py);
        for edge in &outcome.edges {
            let item = PyDict::new(py);
            item.set_item("record_index", edge.record_index)?;
            item.set_item("type", &edge.edge_type)?;
            item.set_item("target", &edge.target)?;
            edges.append(item)?;
        }
        out.set_item("edges", edges)?;
        let diagnostics = PyList::empty(py);
        for d in &outcome.diagnostics {
            diagnostics.append(d.to_string())?;
        }
        out.set_item("diagnostics", diagnostics)?;
        Ok(out)
    }
}

fn compile_object_types(value: Value) -> PyResult<BTreeMap<String, Arc<CompiledArchetype>>> {
    let items = match value {
        Value::Array(items) => items,
        Value::Object(mut map) => match map.remove("items") {
            Some(Value::Array(items)) => items,
            _ => {
                return Err(PyTypeError::new_err(
                    "object_types must be a list or {'items': list}",
                ))
            }
        },
        _ => {
            return Err(PyTypeError::new_err(
                "object_types must be a list or {'items': list}",
            ))
        }
    };
    let mut out = BTreeMap::new();
    for item in items {
        let Value::Object(mut map) = item else {
            return Err(PyTypeError::new_err("object type entries must be dicts"));
        };
        let name = map
            .remove("name")
            .and_then(|v| v.as_str().map(str::to_string))
            .ok_or_else(|| PyValueError::new_err("object type entry missing string name"))?;
        if out.contains_key(&name) {
            return Err(PyValueError::new_err(format!(
                "duplicate object type name: {name}"
            )));
        }
        let schema = map
            .remove("schema")
            .or_else(|| map.remove("data_schema"))
            .unwrap_or_else(|| serde_json::json!({"type": "object"}));
        let retrieved = Default::default();
        let validator = crate::loader::compile::compile_schema_recording(&schema, &retrieved)
            .map_err(|m| {
                QuireSchemaError::new_err(format!("{name}: schema compile failed: {m}"))
            })?;
        let body_extraction = match map.remove("body_extraction") {
            Some(Value::Null) | None => None,
            Some(value) => {
                let dsl: crate::extract::dsl::ExtractionDsl = serde_json::from_value(value)
                    .map_err(|e| {
                        QuireParseError::new_err(format!(
                            "{name}: body_extraction parse failed: {e}"
                        ))
                    })?;
                crate::extract::dsl::validate_dsl(&name, &dsl)
                    .map_err(quire_error_to_parse_pyerr)?;
                Some(dsl)
            }
        };
        let raw = Arc::new(schema);
        let v = Arc::new(validator);
        let property_field_references = Arc::new(
            crate::loader::compile::property_field_reference_paths(
                &raw,
                &std::collections::BTreeMap::new(),
                &[],
                &retrieved,
            )
            .map_err(|error| {
                QuireSchemaError::new_err(format!(
                    "{name}: property-reference schema compile failed: {}",
                    error.reason()
                ))
            })?,
        );
        out.insert(
            name.clone(),
            Arc::new(CompiledArchetype {
                name,
                module: "provided".to_string(),
                raw_schema: Arc::clone(&raw),
                validator: Arc::clone(&v),
                frontmatter_schema: None,
                frontmatter_validator: None,
                frontmatter_schema_documents: None,
                frontmatter_schema_path: None,
                frontmatter_schema_ref_error: None,
                data_schema: Some(Arc::clone(&raw)),
                data_validator: Some(Arc::clone(&v)),
                data_schema_documents: None,
                property_field_references,
                body_extraction,
                record_validation: None,
                carry_over: Default::default(),
            }),
        );
    }
    Ok(out)
}

fn quire_error_to_pyerr(e: QuireError) -> PyErr {
    // Route by variant; default to the base exception.
    match &e {
        QuireError::SchemaViolation { .. } | QuireError::MissingField { .. } => {
            QuireValidationError::new_err(e.to_string())
        }
        QuireError::UnknownArchetype { .. }
        | QuireError::ArchetypeCollision { .. }
        | QuireError::ModuleCollision { .. }
        | QuireError::EdgeVocabularyViolation { .. }
        | QuireError::ArchetypeLoadError { .. }
        | QuireError::ManifestError { .. }
        | QuireError::InvalidSearchPath { .. } => QuireSchemaError::new_err(e.to_string()),
        QuireError::DslValidationError { .. } => QuireParseError::new_err(e.to_string()),
    }
}

fn quire_error_to_validation_pyerr(e: QuireError) -> PyErr {
    QuireValidationError::new_err(e.to_string())
}

fn quire_error_to_schema_pyerr(e: QuireError) -> PyErr {
    QuireSchemaError::new_err(e.to_string())
}

fn quire_error_to_parse_pyerr(e: QuireError) -> PyErr {
    QuireParseError::new_err(e.to_string())
}

/// Convert a native Python object to a `serde_json::Value` (no JSON
/// string round-trip). Bool is checked before int (Python `bool`
/// subclasses `int`).
fn py_to_json(obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    py_to_json_within(obj, MAX_VALUE_DEPTH)
}

/// How deep lists and dicts may nest, as in a JSON text. A Python list can also
/// hold itself.
const MAX_VALUE_DEPTH: usize = 128;

#[implements("FR-051-AC-75")]
fn py_to_json_within(obj: &Bound<'_, PyAny>, depth: usize) -> PyResult<Value> {
    let inner = |obj: &Bound<'_, PyAny>| match depth.checked_sub(1) {
        Some(depth) => py_to_json_within(obj, depth),
        None => Err(PyValueError::new_err(format!(
            "value nested deeper than {MAX_VALUE_DEPTH} levels"
        ))),
    };
    if obj.is_none() {
        return Ok(Value::Null);
    }
    if let Ok(b) = obj.cast::<PyBool>() {
        return Ok(Value::Bool(b.is_true()));
    }
    if let Ok(i) = obj.extract::<i64>() {
        return Ok(Value::Number(i.into()));
    }
    if let Ok(f) = obj.extract::<f64>() {
        return Ok(serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number));
    }
    if let Ok(s) = obj.extract::<String>() {
        return Ok(Value::String(s));
    }
    if let Ok(list) = obj.cast::<PyList>() {
        let mut arr = Vec::with_capacity(list.len());
        for item in list.iter() {
            arr.push(inner(&item)?);
        }
        return Ok(Value::Array(arr));
    }
    if let Ok(dict) = obj.cast::<PyDict>() {
        let mut map = serde_json::Map::new();
        for (k, v) in dict.iter() {
            map.insert(k.extract::<String>()?, inner(&v)?);
        }
        return Ok(Value::Object(map));
    }
    Err(PyTypeError::new_err(
        "unsupported type for JSON conversion (expected None/bool/int/float/str/list/dict)",
    ))
}

fn document_to_py<'py>(py: Python<'py>, doc: &QuireDocument) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    out.set_item("preamble", doc.preamble.as_deref())?;
    match doc.frontmatter.as_ref() {
        Some(fm) => {
            let d = PyDict::new(py);
            for (k, v) in fm {
                d.set_item(k, json_to_py(py, v)?)?;
            }
            out.set_item("frontmatter", d)?;
        }
        None => out.set_item("frontmatter", py.None())?,
    }
    let sections = PyList::empty(py);
    for s in &doc.sections {
        sections.append(section_to_py(py, s)?)?;
    }
    out.set_item("sections", sections)?;
    Ok(out)
}

fn section_to_py<'py>(py: Python<'py>, s: &QuireSection) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("heading", &s.heading)?;
    d.set_item("level", s.level)?;
    d.set_item("block_id", s.block_id.as_deref())?;
    d.set_item("content", &s.content)?;
    let children = PyList::empty(py);
    for c in &s.children {
        children.append(section_to_py(py, c)?)?;
    }
    d.set_item("children", children)?;
    Ok(d)
}

/// Convert a `serde_json::Value` to a native Python object (no JSON
/// string round-trip).
#[implements("FR-075-AC-17", "FR-075-AC-20")]
fn json_to_py<'py>(py: Python<'py>, v: &Value) -> PyResult<Bound<'py, PyAny>> {
    let obj = match v {
        Value::Null => py.None().into_bound(py),
        Value::Bool(b) => pyo3::types::PyBool::new(py, *b).to_owned().into_any(),
        Value::Number(n) => {
            let number_text = n.to_string();
            if let Some(i) = n.as_i64() {
                i.into_pyobject(py)?.into_any()
            } else if let Some(u) = n.as_u64() {
                u.into_pyobject(py)?.into_any()
            } else if !number_text
                .chars()
                .any(|character| matches!(character, '.' | 'e' | 'E'))
            {
                decimal_integer_to_py(py, &number_text)?
            } else {
                n.as_f64().unwrap_or(f64::NAN).into_pyobject(py)?.into_any()
            }
        }
        Value::String(s) => s.into_pyobject(py)?.into_any(),
        Value::Array(a) => {
            let list = PyList::empty(py);
            for item in a {
                list.append(json_to_py(py, item)?)?;
            }
            list.into_any()
        }
        Value::Object(o) => {
            let d = PyDict::new(py);
            for (k, val) in o {
                d.set_item(k, json_to_py(py, val)?)?;
            }
            d.into_any()
        }
    };
    Ok(obj)
}

#[implements("FR-075-AC-17", "FR-075-AC-20")]
fn decimal_integer_to_py<'py>(py: Python<'py>, number_text: &str) -> PyResult<Bound<'py, PyAny>> {
    const DECIMAL_CHUNK_DIGITS: usize = 9;

    let negative = number_text.starts_with('-');
    let digits = number_text.strip_prefix('-').unwrap_or(number_text);
    let mut chunks = digits.as_bytes().chunks(DECIMAL_CHUNK_DIGITS);
    let first = chunks
        .next()
        .ok_or_else(|| PyValueError::new_err("JSON integer has no digits"))?;
    let first = std::str::from_utf8(first)
        .map_err(|_| PyValueError::new_err("JSON integer is not decimal"))?
        .parse::<u32>()
        .map_err(|_| PyValueError::new_err("JSON integer is not decimal"))?;
    let mut value = first.into_pyobject(py)?.into_any();

    for chunk in chunks {
        let chunk_len = chunk.len();
        let chunk = std::str::from_utf8(chunk)
            .map_err(|_| PyValueError::new_err("JSON integer is not decimal"))?
            .parse::<u32>()
            .map_err(|_| PyValueError::new_err("JSON integer is not decimal"))?;
        let chunk_base = 10u64.pow(chunk_len as u32);
        value = value.call_method1("__mul__", (chunk_base,))?;
        value = value.call_method1("__add__", (chunk,))?;
    }

    if negative {
        value.call_method0("__neg__")
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use pyo3::exceptions::PyValueError;
    use pyo3::types::{PyDict, PyList};
    use pyo3::{prelude::*, Python};
    use serde_json::{json, Value};

    use super::{check_grammar, classify_properties, py_to_json, QuireSchemaError};
    use crate::grammar::property::{AcClassification, Span};
    use crate::grammar::GrammarFinding;

    /// `Python::attach` for a test binary, which has to start the interpreter.
    fn attach<R>(body: impl FnOnce(Python<'_>) -> R) -> R {
        Python::initialize();
        Python::attach(body)
    }

    fn span_json(span: Option<&Span>) -> Value {
        span.map_or(Value::Null, |span| {
            json!({
                "start": span.start,
                "end": span.end,
                "text": span.text,
            })
        })
    }

    fn rust_records_json(records: &[AcClassification]) -> Value {
        Value::Array(
            records
                .iter()
                .map(|record| {
                    json!({
                        "row_id": record.row_id,
                        "statement": record.statement,
                        "line": record.line,
                        "shape": record.shape.as_str(),
                        "property": record.property.as_str(),
                        "extractable": record.extractable,
                        "extraction": record.extraction.as_str(),
                        "domain": span_json(record.domain.as_ref()),
                        "precondition": span_json(record.precondition.as_ref()),
                        "oracle": span_json(record.oracle.as_ref()),
                        "signals": record.signals,
                        "obligation": record.obligation,
                    })
                })
                .collect(),
        )
    }

    fn rust_findings_json(findings: &[GrammarFinding]) -> Value {
        Value::Array(
            findings
                .iter()
                .map(|finding| {
                    json!({
                        "grammar": finding.grammar,
                        "check": finding.check,
                        "pattern": finding.pattern,
                        "message": finding.message,
                        "line": finding.line,
                        "statement": finding.statement,
                        "severity": finding.severity.as_str(),
                    })
                })
                .collect(),
        )
    }

    #[trace("FR-051-AC-75")]
    #[test]
    fn a_value_nested_deeper_than_the_stack_is_refused() {
        attach(|py| {
            let list = |levels: usize| {
                let mut value = PyList::empty(py);
                for _ in 1..levels {
                    value = PyList::new(py, [value]).expect("a list");
                }
                value.into_any()
            };
            let dict = |levels: usize| {
                let mut value = PyDict::new(py);
                for _ in 1..levels {
                    let outer = PyDict::new(py);
                    outer.set_item("k", value).expect("an item");
                    value = outer;
                }
                value.into_any()
            };
            let (mut lists, mut dicts) = (json!([]), json!({}));
            for _ in 1..129 {
                (lists, dicts) = (json!([lists]), json!({ "k": dicts }));
            }
            assert_eq!(py_to_json(&list(129)).expect("lists"), lists);
            assert_eq!(py_to_json(&dict(129)).expect("dicts"), dicts);
            let cyclic = PyList::empty(py);
            cyclic.append(&cyclic).expect("a list that holds itself");
            let deep = [list(130), dict(130), list(100_000), cyclic.into_any()];
            for value in deep {
                let error = py_to_json(&value).expect_err("refused");
                assert!(error.is_instance_of::<PyValueError>(py));
                assert!(error.to_string().contains("deeper than 128 levels"));
            }
        });
    }

    #[trace("FR-047-AC-9")]
    #[test]
    fn tc983_check_grammar_binding_matches_rust_findings() {
        let markdown = concat!(
            "---\nid: FR-001\ntype: FR\n---\n",
            "## Acceptance Criteria\n\n",
            "| ID | Criteria | Verification |\n",
            "|----|----------|--------------|\n",
            "| FR-001-AC-1 | Navigation works. | Test |\n",
        );

        attach(|py| {
            let binding = check_grammar(py, "iso-spec-core", "FR", markdown, None)
                .expect("PyO3 grammar check");
            let actual = py_to_json(binding.as_any()).expect("Python findings convert to JSON");

            let document = crate::parse_document(markdown);
            let rust = crate::grammar::apply_severity(
                crate::grammar::check_document_grammar(
                    "iso-spec-core",
                    "FR",
                    &document,
                    crate::validate_document::body_line_offset(markdown),
                    crate::grammar::GrammarVocabularies::defaults(),
                ),
                crate::grammar::default_severity(),
            );
            let expected = rust_findings_json(&rust);
            assert!(
                !rust.is_empty(),
                "fixture must exercise at least one grammar finding"
            );
            assert_eq!(actual, expected);
        });
    }

    #[trace("FR-052-AC-11")]
    #[test]
    fn tc982_classify_properties_binding_matches_rust_records() {
        let markdown = concat!(
            "---\nid: FR-001\ntype: FR\n---\n",
            "## Acceptance Criteria\n\n",
            "| ID | Criteria | Verification |\n",
            "|----|----------|--------------|\n",
            "| FR-001-AC-1 | A finding whose key is absent from the merged map defaults to warning | Test |\n",
            "| FR-001-AC-2 | The loader emits a `Duplicate` diagnostic for the second declaration. | Test |\n",
        );

        attach(|py| {
            let binding = classify_properties(py, "iso-spec-core", "FR", markdown, None)
                .expect("PyO3 classifier");
            let actual = py_to_json(binding.as_any()).expect("Python records convert to JSON");

            let document = crate::parse_document(markdown);
            let rust = crate::grammar::classify_document_properties(
                "iso-spec-core",
                "FR",
                &document,
                crate::validate_document::body_line_offset(markdown),
                crate::grammar::GrammarVocabularies::defaults(),
            );
            assert_eq!(actual, rust_records_json(&rust));
        });
    }

    /// Module roots from which no module loads. The `~` case is literal: the
    /// binding does not expand it for a module directory.
    fn unloadable_module_roots(scratch: &std::path::Path) -> Vec<String> {
        let file = scratch.join("a-file");
        std::fs::write(&file, "not a module").expect("write file");
        let empty = scratch.join("empty");
        std::fs::create_dir(&empty).expect("create empty dir");
        let broken = scratch.join("broken");
        std::fs::create_dir(&broken).expect("create broken module dir");
        std::fs::write(broken.join("manifest.yaml"), "name: [").expect("write manifest");
        let mut roots: Vec<String> = [scratch.join("absent"), file, empty, broken]
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        roots.push("~/quire-no-such-module".to_string());
        roots
    }

    #[trace("FR-028-AC-11")]
    #[test]
    fn check_grammar_rejects_a_module_root_that_loads_no_module() {
        let scratch = tempfile::tempdir().expect("tempdir");
        attach(|py| {
            for root in unloadable_module_roots(scratch.path()) {
                let error =
                    check_grammar(py, "iso-spec-core", "FR", "", Some(&root)).expect_err(&root);
                assert!(
                    error.is_instance_of::<QuireSchemaError>(py),
                    "{root}: {error}"
                );
                assert!(error.to_string().contains(&root), "{root}: {error}");
            }
        });
    }

    #[trace("FR-028-AC-11")]
    #[test]
    fn classify_properties_rejects_a_module_root_that_loads_no_module() {
        let scratch = tempfile::tempdir().expect("tempdir");
        attach(|py| {
            for root in unloadable_module_roots(scratch.path()) {
                let error = classify_properties(py, "iso-spec-core", "FR", "", Some(&root))
                    .expect_err(&root);
                assert!(
                    error.is_instance_of::<QuireSchemaError>(py),
                    "{root}: {error}"
                );
                assert!(error.to_string().contains(&root), "{root}: {error}");
            }
        });
    }

    #[trace("FR-028-AC-11")]
    #[test]
    fn grammar_functions_accept_a_module_dir_and_a_search_root() {
        let scratch = tempfile::tempdir().expect("tempdir");
        let module = scratch.path().join("m");
        std::fs::create_dir(&module).expect("create module dir");
        std::fs::write(module.join("manifest.yaml"), "name: m\n").expect("write manifest");
        attach(|py| {
            for root in [module.as_path(), scratch.path()] {
                let root = root.to_string_lossy();
                check_grammar(py, "iso-spec-core", "FR", "", Some(&root)).expect("check");
                classify_properties(py, "iso-spec-core", "FR", "", Some(&root)).expect("classify");
            }
        });
    }

    /// Restores `HOME` when dropped, including when an assertion panics.
    struct RestoreHome(Option<std::ffi::OsString>);

    impl Drop for RestoreHome {
        fn drop(&mut self) {
            match &self.0 {
                Some(home) => std::env::set_var("HOME", home),
                None => std::env::remove_var("HOME"),
            }
        }
    }

    #[trace("FR-028-AC-11")]
    #[test]
    fn grammar_functions_reject_a_tilde_module_dir_that_exists_under_home() {
        let home = tempfile::tempdir().expect("tempdir");
        let module = home.path().join("m");
        std::fs::create_dir(&module).expect("create module dir");
        std::fs::write(module.join("manifest.yaml"), "name: m\n").expect("write manifest");
        let _lock = crate::loader::HOME_ENV_LOCK.lock().expect("home env lock");
        let _restore = RestoreHome(std::env::var_os("HOME"));
        std::env::set_var("HOME", home.path());
        attach(|py| {
            // `~` as a search root expands to the directory that holds `m`.
            check_grammar(py, "iso-spec-core", "FR", "", Some("~")).expect("check");
            classify_properties(py, "iso-spec-core", "FR", "", Some("~")).expect("classify");
            // `~/m` names that same module directly and is not expanded.
            for error in [
                check_grammar(py, "iso-spec-core", "FR", "", Some("~/m")).expect_err("check"),
                classify_properties(py, "iso-spec-core", "FR", "", Some("~/m"))
                    .expect_err("classify"),
            ] {
                assert!(error.is_instance_of::<QuireSchemaError>(py), "{error}");
                assert!(error.to_string().contains("~/m"), "{error}");
            }
        });
    }
}
