//! Import Lean's elaborated theorem bindings without running Lean or reading its source.

use std::{collections::BTreeMap, collections::BTreeSet, fmt::Write, num::NonZeroUsize};

use ix_trace_rs::implements;
use serde::{ser::SerializeStruct, Deserialize, Serialize, Serializer};

use super::{
    trace::{FormalizesRelation, SymbolGraph},
    SymbolExtraction,
};

const SCHEMA: &str = "ix-trace-lean.bindings/v1";
const LEAN_VERSION: &str = "4.36.0";
const LEAN_COMMIT: &str = "611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9";
const FORM: &str = "ix-trace-lean";

/// A Lean kernel name component. Numeric components are canonical decimal
/// strings so their identity does not depend on the consumer's integer width.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "lowercase",
    deny_unknown_fields
)]
pub enum LeanNameComponent {
    String(String),
    Number(String),
}

impl LeanNameComponent {
    fn valid(&self) -> bool {
        match self {
            Self::String(value) => !value.is_empty(),
            Self::Number(value) => {
                value == "0"
                    || (!value.is_empty()
                        && !value.starts_with('0')
                        && value.bytes().all(|byte| byte.is_ascii_digit()))
            }
        }
    }

    pub(super) fn display(&self) -> String {
        match self {
            Self::Number(value) => value.clone(),
            Self::String(value) => {
                let mut chars = value.chars();
                if chars.next().is_some_and(is_lean_identifier_first)
                    && chars.all(is_lean_identifier_rest)
                {
                    return value.clone();
                }
                let mut rendered = String::from("«");
                for character in value.chars() {
                    match character {
                        '\\' => rendered.push_str("\\\\"),
                        '«' | '»' | '#' => {
                            let _ = write!(rendered, "\\u{{{:x}}}", u32::from(character));
                        }
                        character if character.is_control() => {
                            let _ = write!(rendered, "\\u{{{:x}}}", u32::from(character));
                        }
                        character => rendered.push(character),
                    }
                }
                rendered.push('»');
                rendered
            }
        }
    }
}

fn is_lean_identifier_first(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || is_lean_letter_like(c)
}

fn is_lean_identifier_rest(c: char) -> bool {
    is_lean_identifier_first(c)
        || c.is_ascii_digit()
        || matches!(c, '\'' | '!' | '?')
        || matches!(c as u32, 0x2080..=0x2089 | 0x2090..=0x209c | 0x1d62..=0x1d6a | 0x2c7c)
}

// Lean 4.36.0's identifier ranges are narrower than Unicode alphabetic.
// This affects the human rendering only. IDs encode the structured names.
fn is_lean_letter_like(c: char) -> bool {
    match c as u32 {
        0x3b1..=0x3c9 => c != 'λ',
        0x391..=0x3a9 => !matches!(c, 'Π' | 'Σ'),
        0xc0..=0xff => !matches!(c, '×' | '÷'),
        0x3ca..=0x3fb | 0x1f00..=0x1ffe | 0x2100..=0x214f | 0x1d49c..=0x1d59f | 0x100..=0x17f => {
            true
        }
        _ => false,
    }
}

/// The imported declaration, independently of the criteria it formalizes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeanDeclaration {
    pub module: String,
    pub path: String,
    pub theorem: Vec<LeanNameComponent>,
    pub line: Option<usize>,
    pub qualified_name: String,
}

impl LeanDeclaration {
    pub(super) fn matches_bare_name(&self, name: &str) -> bool {
        self.theorem
            .last()
            .is_some_and(|part| part.display() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LeanBinding {
    pub theorem: Vec<LeanNameComponent>,
    pub criterion_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<NonZeroUsize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LeanModule {
    pub module: String,
    pub path: String,
    pub bindings: Vec<LeanBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LeanToolchain {
    pub version: String,
    pub commit: String,
}

/// A validated compiler export. Callers must independently obtain the Git
/// revision they pass to `parse` from the repository being queried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeanManifest {
    revision: String,
    toolchain: LeanToolchain,
    modules: Vec<LeanModule>,
}

impl Serialize for LeanManifest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut object = serializer.serialize_struct("LeanManifest", 4)?;
        object.serialize_field("schema", SCHEMA)?;
        object.serialize_field("revision", &self.revision)?;
        object.serialize_field("toolchain", &self.toolchain)?;
        object.serialize_field("modules", &self.modules)?;
        object.end()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestWire {
    schema: String,
    revision: String,
    toolchain: LeanToolchain,
    modules: Vec<LeanModule>,
}

#[derive(Debug, thiserror::Error)]
pub enum LeanBindingError {
    #[error("invalid Lean bindings JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported Lean bindings schema {0:?}")]
    Schema(String),
    #[error("invalid Lean bindings Git revision {0:?}")]
    Revision(String),
    #[error("Lean bindings revision {actual} differs from checkout revision {expected}")]
    Stale { expected: String, actual: String },
    #[error("unsupported Lean toolchain {version} ({commit})")]
    Toolchain { version: String, commit: String },
    #[error("Lean bindings must select at least one module")]
    NoModules,
    #[error("invalid Lean module name {0:?}")]
    ModuleName(String),
    #[error("invalid Lean module path {0:?}")]
    Path(String),
    #[error("duplicate Lean module name or source path: {module} ({path})")]
    DuplicateModule { module: String, path: String },
    #[error("invalid Lean theorem name or criterion ID in module {module}: {criterion_id:?}")]
    Binding {
        module: String,
        criterion_id: String,
    },
    #[error("duplicate Lean binding in module {module} for criterion {criterion_id:?}")]
    DuplicateBinding {
        module: String,
        criterion_id: String,
    },
    #[error("inconsistent source lines for theorem {theorem} in module {module}")]
    InconsistentLine { module: String, theorem: String },
    #[error("Lean module {module} has a source path outside the selected scope: {path}")]
    OutsideScope { module: String, path: String },
    #[error("Lean bindings must be imported once, before formalizations are resolved")]
    ImportOrder,
}

impl LeanManifest {
    #[implements("FR-094-AC-20")]
    pub fn parse(bytes: &[u8], expected_revision: &str) -> Result<Self, LeanBindingError> {
        let wire: ManifestWire = serde_json::from_slice(bytes)?;
        if wire.schema != SCHEMA {
            return Err(LeanBindingError::Schema(wire.schema));
        }
        if !matches!(wire.revision.len(), 40 | 64)
            || !wire
                .revision
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(LeanBindingError::Revision(wire.revision));
        }
        if wire.revision != expected_revision {
            return Err(LeanBindingError::Stale {
                expected: expected_revision.into(),
                actual: wire.revision,
            });
        }
        if wire.toolchain.version != LEAN_VERSION || wire.toolchain.commit != LEAN_COMMIT {
            return Err(LeanBindingError::Toolchain {
                version: wire.toolchain.version,
                commit: wire.toolchain.commit,
            });
        }
        validate_modules(&wire.modules)?;
        Ok(Self {
            revision: wire.revision,
            toolchain: wire.toolchain,
            modules: wire.modules,
        })
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    pub fn toolchain(&self) -> &LeanToolchain {
        &self.toolchain
    }

    pub fn modules(&self) -> &[LeanModule] {
        &self.modules
    }

    /// Add compiler-authored relations after source binding and before corpus
    /// resolution. The scoped regular paths come from the existing source walk.
    #[implements("FR-094-AC-19", "FR-094-AC-20", "FR-094-AC-22")]
    pub fn import(
        &self,
        extraction: &SymbolExtraction,
        graph: &mut SymbolGraph,
    ) -> Result<(), LeanBindingError> {
        if graph.formalizes_resolved || graph.lean_bindings_imported {
            return Err(LeanBindingError::ImportOrder);
        }
        for module in &self.modules {
            if !extraction.lean_source_paths.contains(&module.path) {
                return Err(LeanBindingError::OutsideScope {
                    module: module.module.clone(),
                    path: module.path.clone(),
                });
            }
        }
        for module in &self.modules {
            for binding in &module.bindings {
                let symbol_id = format!(
                    "lean:{}",
                    serde_json::to_string(&(&module.path, &module.module, &binding.theorem))
                        .expect("structured names serialize")
                );
                let declaration = graph
                    .lean_declarations
                    .entry(symbol_id.clone())
                    .or_insert_with(|| LeanDeclaration {
                        module: module.module.clone(),
                        path: module.path.clone(),
                        theorem: binding.theorem.clone(),
                        line: binding.line.map(NonZeroUsize::get),
                        qualified_name: display_name(&binding.theorem),
                    });
                graph.formalizes.push(FormalizesRelation {
                    symbol_id,
                    symbol: declaration.qualified_name.clone(),
                    path: module.path.clone(),
                    trace_id: binding.criterion_id.clone(),
                    form: FORM.into(),
                    line: declaration.line,
                });
            }
        }
        graph.formalizes.sort_by(|a, b| {
            (&a.path, &a.symbol)
                .cmp(&(&b.path, &b.symbol))
                .then_with(|| {
                    if a.is_lean() && b.is_lean() {
                        a.trace_id.cmp(&b.trace_id)
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
        });
        graph.lean_bindings_imported = true;
        Ok(())
    }
}

fn display_name(name: &[LeanNameComponent]) -> String {
    name.iter()
        .map(LeanNameComponent::display)
        .collect::<Vec<_>>()
        .join(".")
}

/// Whether the name is accepted by the compiler exporter's dotted Lake module
/// selector under Lean 4.36.0.
pub fn is_lean_module_name(name: &str) -> bool {
    name.split('.').all(|part| {
        let mut chars = part.chars();
        chars.next().is_some_and(is_lean_identifier_first) && chars.all(is_lean_identifier_rest)
    })
}

fn validate_modules(modules: &[LeanModule]) -> Result<(), LeanBindingError> {
    if modules.is_empty() {
        return Err(LeanBindingError::NoModules);
    }
    let mut names = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for module in modules {
        if !is_lean_module_name(&module.module) {
            return Err(LeanBindingError::ModuleName(module.module.clone()));
        }
        if !valid_source_path(&module.path) {
            return Err(LeanBindingError::Path(module.path.clone()));
        }
        if !names.insert(&module.module) || !paths.insert(&module.path) {
            return Err(LeanBindingError::DuplicateModule {
                module: module.module.clone(),
                path: module.path.clone(),
            });
        }
        let mut links = BTreeSet::new();
        let mut lines = BTreeMap::new();
        for binding in &module.bindings {
            let theorem = binding.theorem.as_slice();
            if theorem.is_empty()
                || !theorem.iter().all(LeanNameComponent::valid)
                || !valid_criterion_id(&binding.criterion_id)
            {
                return Err(LeanBindingError::Binding {
                    module: module.module.clone(),
                    criterion_id: binding.criterion_id.clone(),
                });
            }
            if !links.insert((theorem, &binding.criterion_id)) {
                return Err(LeanBindingError::DuplicateBinding {
                    module: module.module.clone(),
                    criterion_id: binding.criterion_id.clone(),
                });
            }
            if lines
                .insert(theorem, binding.line)
                .is_some_and(|previous| previous != binding.line)
            {
                return Err(LeanBindingError::InconsistentLine {
                    module: module.module.clone(),
                    theorem: display_name(theorem),
                });
            }
        }
    }
    Ok(())
}

#[implements("FR-094-AC-20")]
fn valid_source_path(path: &str) -> bool {
    path.ends_with(".lean")
        && !matches!(path.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
        && !path.chars().any(|c| c.is_control() || c == '\\')
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// Check the attribute's lexical contract separately from corpus resolution.
fn valid_criterion_id(id: &str) -> bool {
    let bare = if let Some(qualified) = id.strip_prefix("ix://") {
        let Some((owner, remainder)) = qualified.split_once('/') else {
            return false;
        };
        let Some((repo, bare)) = remainder.split_once('/') else {
            return false;
        };
        if !valid_authority_part(owner) || !valid_authority_part(repo) {
            return false;
        }
        bare
    } else {
        id
    };

    let mut parts = bare.split(['-', '_']);
    let first = parts.next().unwrap_or_default();
    let Some(last) = parts.next_back() else {
        return false;
    };
    first.bytes().any(|c| c.is_ascii_alphabetic())
        && first.bytes().all(|c| c.is_ascii_alphanumeric())
        && parts.all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric()))
        && !last.is_empty()
        && last.bytes().all(|c| c.is_ascii_digit())
}

fn valid_authority_part(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
        && part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}
