//! Schema bundle embedded at compile time (FR-069 Inputs).
//!
//! The real reason semantic-core bytes must be *embedded* (rather than read
//! at call time from a registry, a module, or the filesystem) is
//! `properties.rs`'s and `clauses.rs`'s internal gate: `field_decl_validator`
//! and `model_validator` synthesize a throwaway schema that `$ref`s straight
//! into the semantic-core bundle to validate a `FieldDecl`/`ClauseRef`/etc.
//! record quire-rs *itself* just produced, deep inside extraction with no
//! registry, module, or caller in scope (`&|_| None` for the sibling
//! resolver) — so the only bytes available to validate against are whatever
//! this module has compiled in. This is unrelated to the `wasm` feature: no
//! `wasm`-gated code path reads the filesystem, and the resolver
//! (`resolver.rs`) never did — that used to be this file's stated reason,
//! and it was false.
//!
//! Sourced from `agent-ix-semantic-schema` — a plain Cargo `git` dependency
//! on `filament-core-data` (public repo, the revision pinned in `Cargo.toml`), not
//! a `build.rs` npm fetch. That crate embeds the exact same bytes
//! `@agent-ix/semantic-core`/`@agent-ix/semantic-schema` publish to npm, via
//! `include_str!` from filament-core-data's own tree — the canonical,
//! public source. A git dependency on a public repo needs no npm, no node,
//! and no registry authentication anywhere in this crate's build, which a
//! `build.rs` npm fetch did (and which needed working `REGISTRY_TOKEN`
//! plumbing, npm/node present on every runner including inside the
//! manylinux container, and a token visible to a build-script subprocess
//! four layers deep — none of which the actual wheel build needs when the
//! source is a git dependency instead of a network fetch at build time).

use ix_trace_rs::implements;

/// The `semantic.contract_version` this engine understands.
pub const CONTRACT_VERSION: &str = "1.0.0";
/// Base of every semantic-core `$id`.
pub const SEMANTIC_CORE_BASE: &str = "https://schemas.agent-ix.org/semantic-core/";
/// Base of every module-emitted `$id`.
pub const MODULE_SCHEMA_BASE: &str = "https://schemas.agent-ix.org/";

/// `@agent-ix/semantic-schema`'s `semantic/v2/module-manifest.schema.json`.
pub const MODULE_MANIFEST_SCHEMA: &str = agent_ix_semantic_schema::MODULE_MANIFEST;

/// The semantic-core version of the embedded bundle, read from its own `$id`
/// (`https://schemas.agent-ix.org/semantic-core/<version>/<Name>.json`).
#[implements("FR-069-AC-8")]
pub fn embedded_semantic_core_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        let (_, text) = semantic_core_bundle()
            .first()
            .expect("the embedded semantic-core bundle is never empty");
        let doc: serde_json::Value =
            serde_json::from_str(text).expect("embedded semantic-core schemas are valid JSON");
        let id = doc["$id"]
            .as_str()
            .expect("embedded semantic-core schemas carry an $id");
        id.strip_prefix(SEMANTIC_CORE_BASE)
            .and_then(|rest| rest.split('/').next())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| panic!("embedded semantic-core $id {id:?} has no version segment"))
            .to_string()
    })
}

/// The semantic-core bundle selected by this Quire build.
#[implements("FR-069-AC-8")]
pub fn semantic_core_bundle() -> &'static [(&'static str, &'static str)] {
    agent_ix_semantic_schema::SEMANTIC_CORE_SCHEMAS_0_4_6
}

/// Resolve only an exact published semantic-core URI from the pinned crate.
#[implements("FR-069-AC-5")]
pub fn semantic_core_schema_by_uri(identifier: &str) -> Option<&'static str> {
    agent_ix_semantic_schema::semantic_core_by_uri(identifier)
}

/// A separately embedded relationship schema, selected by its full identity.
pub(crate) fn located_relation_schema(url: &str) -> Option<serde_json::Value> {
    let name = url.strip_prefix("https://schemas.agent-ix.org/semantic-core/0.5.0/")?;
    let (_, text) = agent_ix_semantic_schema::RELATION_CARRIER_SCHEMAS
        .iter()
        .find(|(file, _)| *file == name)?;
    let schema: serde_json::Value = serde_json::from_str(text).expect("embedded schema is JSON");
    (schema["$id"].as_str() == Some(url)).then_some(schema)
}
