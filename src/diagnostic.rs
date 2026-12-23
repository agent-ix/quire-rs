//! Load-time + extract-time non-fatal diagnostics.
//!
//! Consumers inspect load warnings via the `&[Diagnostic]` slice
//! exposed on [`crate::registry::Registry::diagnostics`] and
//! [`crate::extract::ExtractionResult::diagnostics`].

use std::path::PathBuf;

use ix_trace_rs::implements;

use crate::grammar::GrammarSeverity;

/// One advisory note from a loader or extract call.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Diagnostic {
    /// Typed fatal validation error for a versioned path query (FR-103).
    PathQueryError {
        code: crate::path_query::PathQueryErrorCode,
        subject: String,
        candidates: Vec<String>,
    },
    /// A warning-level semantic module diagnostic (FR-069): the module
    /// loaded, and `code` says what was advisory about it.
    Semantic {
        module: String,
        path: String,
        code: String,
        message: String,
    },
    DuplicateModuleName {
        name: String,
        paths: Vec<PathBuf>,
    },
    DuplicateArchetype {
        name: String,
        modules: Vec<String>,
    },
    /// The same authority/id/version clause-set key was contributed with
    /// different content. First-wins in tolerant loading; strict loading
    /// rejects the collision.
    DuplicateClauseSet {
        key: String,
        modules: Vec<String>,
    },
    ManifestMissingName {
        path: PathBuf,
        derived_name: String,
    },
    SearchPathNotADirectory {
        path: PathBuf,
    },
    SearchPathMissing {
        path: PathBuf,
    },
    SearchPathUnreadable {
        path: PathBuf,
        reason: String,
    },
    SymlinkLoop {
        path: PathBuf,
    },
    IterateRootMissing {
        path: Vec<String>,
    },
    FallbackLocatorUsed {
        key: String,
        position: usize,
        locator: String,
    },
    /// A document loaded by `load_repo` has no frontmatter `uuid`
    /// (CR-002). Non-fatal — the document still loads; its durable
    /// catalog id is simply absent until quire authors one.
    MissingUuid {
        path: PathBuf,
    },
    /// A file discovered by `load_repo` could not be read (missing,
    /// permission denied, or not valid UTF-8). Non-fatal: the file is
    /// skipped and the rest of the repo loads (FR-024-AC-2).
    DocumentUnreadable {
        path: PathBuf,
        reason: String,
    },
    /// Two or more loaded documents share the same artifact key
    /// (FR-025-AC-3). First occurrence wins for lookup; the duplicate
    /// is recorded here. Construction does not fail.
    DuplicateArtifactId {
        id: String,
        paths: Vec<PathBuf>,
    },
    /// A reference (frontmatter `relationships` entry or `ix://` body
    /// link) whose target id is absent from the loaded set (FR-026-AC-3).
    /// Non-fatal — resolution never reaches outside the corpus.
    DanglingReference {
        source: String,
        target: String,
        edge_type: String,
    },
    /// A loaded document has no frontmatter `type`
    /// (FR-027-AC-9). It is never returned by `by_type` and is reachable
    /// only via `by_id`. Non-fatal.
    UntypedArtifact {
        id: String,
        path: PathBuf,
    },
    /// An `edge_types` verb is declared with differing bodies by more
    /// than one module (FR-040-AC-2). First-wins; advisory, mirrors
    /// `DuplicateArchetype`. `load_strict` escalates.
    DuplicateEdgeType {
        name: String,
        modules: Vec<String>,
    },
    /// A `roles` name is declared with differing bodies by more than one
    /// module (FR-040-AC-2). First-wins; advisory. `load_strict`
    /// escalates.
    DuplicateRole {
        name: String,
        modules: Vec<String>,
    },
    /// A `lexicon` term is declared with differing bodies by more than one
    /// module (FR-043). First-wins; advisory, mirrors `DuplicateEdgeType`.
    /// `load_strict` escalates.
    DuplicateLexiconTerm {
        name: String,
        modules: Vec<String>,
    },
    /// A `grammar_severity` key is declared with differing levels by more
    /// than one module (FR-048-AC-2). First-wins; non-fatal, mirrors
    /// `DuplicateLexiconTerm`.
    DuplicateGrammarSeverity {
        name: String,
        modules: Vec<String>,
    },
    /// A `verification_catalog` method id is declared with differing bodies by
    /// more than one module (FR-054-AC-2). First-wins; non-fatal, mirrors
    /// `DuplicateLexiconTerm`.
    DuplicateVerificationMethod {
        name: String,
        modules: Vec<String>,
    },
    /// Two distinct forward `edge_types` verbs declare the **same**
    /// `inverse:` label (FR-041-AC-3). First-wins (the lexicographically
    /// first forward verb owns the label); advisory, mirrors
    /// `DuplicateEdgeType`. `load_strict` escalates.
    DuplicateInverseEdge {
        name: String,
        forwards: Vec<String>,
    },
    /// An archetype's `allowed_links` references a verb absent from the
    /// merged `edge_types` registry (FR-040-AC-3). Advisory; the
    /// vocabulary is open until declared. `load_strict` escalates.
    UnknownEdgeType {
        module: String,
        archetype: String,
        edge_type: String,
    },
    /// An archetype's `roles:` list, or an `allowed_links` target token,
    /// references a role absent from the merged `roles` registry
    /// (FR-040-AC-3). Advisory. `load_strict` escalates.
    UnknownRole {
        module: String,
        archetype: String,
        role: String,
    },
    /// A markdown file under the document root carries no usable
    /// frontmatter block, so it is not a document and contributes nothing
    /// to the corpus (CR-048, inverting CR-044's silent drop). Warning
    /// tier, non-fatal: the run's exit code is unchanged. Inside `spec/`
    /// this is almost certainly an authoring mistake — a draft that never
    /// got its front block, a malformed `---` fence, a note filed in the
    /// wrong place — and silence was a real error nobody ever saw.
    /// `malformed` distinguishes a complete fence block that is not a
    /// YAML mapping (a sharper finding) from an absent/unterminated block.
    DocumentWithoutFrontmatter {
        path: PathBuf,
        malformed: bool,
    },
    /// A caller-supplied path argument failed a path-safety check.
    ///
    /// Surfaced by consumers (CLIs, services) that resolve user-controlled
    /// path strings before handing them to the loader / extractor. The
    /// engine itself does not currently emit this variant, but exposing
    /// it here keeps per-consumer path-safety enums collapsed into a
    /// single `Diagnostic` channel rather than each downstream tool
    /// inventing a parallel `PathSafetyViolation` shape.
    PathTraversal {
        /// The caller-facing argument name (`--module`, `path`, etc.).
        argument: String,
        /// The offending path as supplied (pre-canonicalization).
        path: PathBuf,
        /// Why the path was rejected.
        reason: PathTraversalReason,
    },
}

/// Why a [`Diagnostic::PathTraversal`] was emitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathTraversalReason {
    /// The path contains one or more `..` segments after normalization.
    DotDotSegment,
    /// The path resolves through a symlink that points outside the
    /// allowed root.
    SymlinkEscape,
    /// The canonicalized path is not contained within the module root
    /// the caller declared.
    EscapesModuleRoot,
}

impl PathTraversalReason {
    /// Stable, machine-readable discriminator string used in JSON output.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DotDotSegment => "DotDotSegment",
            Self::SymlinkEscape => "SymlinkEscape",
            Self::EscapesModuleRoot => "EscapesModuleRoot",
        }
    }
}

impl std::fmt::Display for PathTraversalReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let human = match self {
            Self::DotDotSegment => "contains .. segment",
            Self::SymlinkEscape => "symlink escapes allowed root",
            Self::EscapesModuleRoot => "escapes declared module root",
        };
        f.write_str(human)
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PathQueryError { code, subject, candidates } => {
                write!(f, "{code}: {subject}")?;
                if !candidates.is_empty() {
                    write!(f, " ({})", candidates.join(", "))?;
                }
                Ok(())
            }
            Self::Semantic {
                module,
                path,
                code,
                message,
            } => write!(f, "{code}: {message} (module {module}, {path})"),
            Self::DuplicateModuleName { name, paths } => write!(
                f,
                "DuplicateModuleName: '{}' declared at {} path(s); first-wins",
                name,
                paths.len()
            ),
            Self::DuplicateArchetype { name, modules } => write!(
                f,
                "DuplicateArchetype: '{}' contributed by modules {:?}; first-wins",
                name, modules
            ),
            Self::DuplicateClauseSet { key, modules } => write!(
                f,
                "DuplicateClauseSet: '{}' contributed by modules {:?}; first-wins",
                key, modules
            ),
            Self::ManifestMissingName { path, derived_name } => write!(
                f,
                "ManifestMissingName at {}: using parent-dir name '{}'",
                path.display(),
                derived_name
            ),
            Self::SearchPathNotADirectory { path } => {
                write!(f, "SearchPathNotADirectory: {} is a file", path.display())
            }
            Self::SearchPathMissing { path } => {
                write!(f, "SearchPathMissing: {}", path.display())
            }
            Self::SearchPathUnreadable { path, reason } => {
                write!(f, "SearchPathUnreadable {}: {}", path.display(), reason)
            }
            Self::SymlinkLoop { path } => write!(f, "SymlinkLoop broken at {}", path.display()),
            Self::IterateRootMissing { path } => {
                write!(f, "IterateRootMissing: section_path {:?} not found", path)
            }
            Self::FallbackLocatorUsed {
                key,
                position,
                locator,
            } => write!(
                f,
                "FallbackLocatorUsed: key '{key}' resolved via fallback position {position} ({locator})"
            ),
            Self::MissingUuid { path } => {
                write!(f, "MissingUuid: {} has no frontmatter uuid", path.display())
            }
            Self::DocumentUnreadable { path, reason } => {
                write!(f, "DocumentUnreadable {}: {}", path.display(), reason)
            }
            Self::DuplicateArtifactId { id, paths } => write!(
                f,
                "DuplicateArtifactId: '{}' at {} path(s); first-wins",
                id,
                paths.len()
            ),
            Self::DanglingReference {
                source,
                target,
                edge_type,
            } => write!(
                f,
                "DanglingReference: {source} --{edge_type}--> {target} (target not in loaded set)"
            ),
            Self::UntypedArtifact { id, path } => write!(
                f,
                "UntypedArtifact: '{}' ({}) has no type field",
                id,
                path.display()
            ),
            Self::DuplicateEdgeType { name, modules } => write!(
                f,
                "DuplicateEdgeType: '{}' contributed by modules {:?}; first-wins",
                name, modules
            ),
            Self::DuplicateRole { name, modules } => write!(
                f,
                "DuplicateRole: '{}' contributed by modules {:?}; first-wins",
                name, modules
            ),
            Self::DuplicateLexiconTerm { name, modules } => write!(
                f,
                "DuplicateLexiconTerm: '{}' contributed by modules {:?}; first-wins",
                name, modules
            ),
            Self::DuplicateGrammarSeverity { name, modules } => write!(
                f,
                "DuplicateGrammarSeverity: '{}' contributed by modules {:?}; first-wins",
                name, modules
            ),
            Self::DuplicateVerificationMethod { name, modules } => write!(
                f,
                "DuplicateVerificationMethod: '{}' contributed by modules {:?}; first-wins",
                name, modules
            ),
            Self::DuplicateInverseEdge { name, forwards } => write!(
                f,
                "DuplicateInverseEdge: inverse label '{}' declared by verbs {:?}; first-wins",
                name, forwards
            ),
            Self::UnknownEdgeType {
                module,
                archetype,
                edge_type,
            } => write!(
                f,
                "UnknownEdgeType: module '{module}' archetype '{archetype}' allowed_links uses '{edge_type}' which is not in any edge_types registry"
            ),
            Self::UnknownRole { module, archetype, role } => write!(
                f,
                "UnknownRole: module '{module}' archetype '{archetype}' references role '{role}' which is not in any roles registry"
            ),
            Self::DocumentWithoutFrontmatter { path, malformed } => {
                if *malformed {
                    write!(
                        f,
                        "DocumentWithoutFrontmatter: {} has a frontmatter block that is not a YAML mapping — not a document, not loaded",
                        path.display()
                    )
                } else {
                    write!(
                        f,
                        "DocumentWithoutFrontmatter: {} is under the document root but has no frontmatter block — not a document, not loaded",
                        path.display()
                    )
                }
            }
            Self::PathTraversal {
                argument,
                path,
                reason,
            } => write!(
                f,
                "PathTraversal: argument '{argument}' rejected for {} ({reason})",
                path.display()
            ),
        }
    }
}

impl Diagnostic {
    /// The variant's name: the class of diagnostic, and the `kind` of
    /// [`Self::to_json`].
    pub fn kind(&self) -> &'static str {
        match self {
            Self::PathQueryError { .. } => "PathQueryError",
            Self::Semantic { .. } => "Semantic",
            Self::DuplicateModuleName { .. } => "DuplicateModuleName",
            Self::DuplicateArchetype { .. } => "DuplicateArchetype",
            Self::DuplicateClauseSet { .. } => "DuplicateClauseSet",
            Self::ManifestMissingName { .. } => "ManifestMissingName",
            Self::SearchPathNotADirectory { .. } => "SearchPathNotADirectory",
            Self::SearchPathMissing { .. } => "SearchPathMissing",
            Self::SearchPathUnreadable { .. } => "SearchPathUnreadable",
            Self::SymlinkLoop { .. } => "SymlinkLoop",
            Self::IterateRootMissing { .. } => "IterateRootMissing",
            Self::FallbackLocatorUsed { .. } => "FallbackLocatorUsed",
            Self::MissingUuid { .. } => "MissingUuid",
            Self::DocumentUnreadable { .. } => "DocumentUnreadable",
            Self::DuplicateArtifactId { .. } => "DuplicateArtifactId",
            Self::DanglingReference { .. } => "DanglingReference",
            Self::UntypedArtifact { .. } => "UntypedArtifact",
            Self::DuplicateEdgeType { .. } => "DuplicateEdgeType",
            Self::DuplicateRole { .. } => "DuplicateRole",
            Self::DuplicateLexiconTerm { .. } => "DuplicateLexiconTerm",
            Self::DuplicateGrammarSeverity { .. } => "DuplicateGrammarSeverity",
            Self::DuplicateVerificationMethod { .. } => "DuplicateVerificationMethod",
            Self::DuplicateInverseEdge { .. } => "DuplicateInverseEdge",
            Self::UnknownEdgeType { .. } => "UnknownEdgeType",
            Self::UnknownRole { .. } => "UnknownRole",
            Self::DocumentWithoutFrontmatter { .. } => "DocumentWithoutFrontmatter",
            Self::PathTraversal { .. } => "PathTraversal",
        }
    }

    /// The stable name of the condition: the code a variant carries, else its
    /// [`Self::kind`], which names one condition.
    #[implements("FR-013-AC-27")]
    pub fn code(&self) -> &str {
        match self {
            Self::PathQueryError { code, .. } => code.as_str(),
            Self::Semantic { code, .. } => code,
            _ => self.kind(),
        }
    }

    /// Whether the condition stopped what was asked for (`Error`) or left a
    /// result that the diagnostic qualifies (`Warning`).
    #[implements("FR-013-AC-28")]
    pub fn severity(&self) -> GrammarSeverity {
        match self {
            Self::PathQueryError { .. } | Self::PathTraversal { .. } => GrammarSeverity::Error,
            Self::Semantic { .. }
            | Self::DuplicateModuleName { .. }
            | Self::DuplicateArchetype { .. }
            | Self::DuplicateClauseSet { .. }
            | Self::ManifestMissingName { .. }
            | Self::SearchPathNotADirectory { .. }
            | Self::SearchPathMissing { .. }
            | Self::SearchPathUnreadable { .. }
            | Self::SymlinkLoop { .. }
            | Self::IterateRootMissing { .. }
            | Self::FallbackLocatorUsed { .. }
            | Self::MissingUuid { .. }
            | Self::DocumentUnreadable { .. }
            | Self::DuplicateArtifactId { .. }
            | Self::DanglingReference { .. }
            | Self::UntypedArtifact { .. }
            | Self::DuplicateEdgeType { .. }
            | Self::DuplicateRole { .. }
            | Self::DuplicateLexiconTerm { .. }
            | Self::DuplicateGrammarSeverity { .. }
            | Self::DuplicateVerificationMethod { .. }
            | Self::DuplicateInverseEdge { .. }
            | Self::UnknownEdgeType { .. }
            | Self::UnknownRole { .. }
            | Self::DocumentWithoutFrontmatter { .. } => GrammarSeverity::Warning,
        }
    }

    /// Render this diagnostic as a JSON object suitable for structured
    /// logging or wire transport. Each object carries the `kind`
    /// discriminator, the `code`, and the variant's payload.
    #[implements("FR-013-AC-27")]
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::json;
        let mut value = match self {
            Self::PathQueryError {
                subject,
                candidates,
                ..
            } => json!({
                "kind": self.kind(), "subject": subject, "candidates": candidates,
            }),
            Self::Semantic {
                module,
                path,
                message,
                ..
            } => json!({
                "kind": self.kind(),
                "module": module,
                "path": path,
                "message": message,
            }),
            Self::DuplicateModuleName { name, paths } => json!({
                "kind": self.kind(),
                "name": name,
                "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            }),
            Self::DuplicateArchetype { name, modules } => json!({
                "kind": self.kind(),
                "name": name,
                "modules": modules,
            }),
            Self::DuplicateClauseSet { key, modules } => json!({
                "kind": self.kind(),
                "key": key,
                "modules": modules,
            }),
            Self::ManifestMissingName { path, derived_name } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
                "derived_name": derived_name,
            }),
            Self::SearchPathNotADirectory { path } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
            }),
            Self::SearchPathMissing { path } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
            }),
            Self::SearchPathUnreadable { path, reason } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
                "reason": reason,
            }),
            Self::SymlinkLoop { path } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
            }),
            Self::IterateRootMissing { path } => json!({
                "kind": self.kind(),
                "path": path,
            }),
            Self::FallbackLocatorUsed {
                key,
                position,
                locator,
            } => json!({
                "kind": self.kind(),
                "key": key,
                "position": position,
                "locator": locator,
            }),
            Self::MissingUuid { path } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
            }),
            Self::DocumentUnreadable { path, reason } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
                "reason": reason,
            }),
            Self::DuplicateArtifactId { id, paths } => json!({
                "kind": self.kind(),
                "id": id,
                "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            }),
            Self::DanglingReference {
                source,
                target,
                edge_type,
            } => json!({
                "kind": self.kind(),
                "source": source,
                "target": target,
                "edge_type": edge_type,
            }),
            Self::UntypedArtifact { id, path } => json!({
                "kind": self.kind(),
                "id": id,
                "path": path.display().to_string(),
            }),
            Self::DuplicateEdgeType { name, modules } => json!({
                "kind": self.kind(),
                "name": name,
                "modules": modules,
            }),
            Self::DuplicateRole { name, modules } => json!({
                "kind": self.kind(),
                "name": name,
                "modules": modules,
            }),
            Self::DuplicateLexiconTerm { name, modules } => json!({
                "kind": self.kind(),
                "name": name,
                "modules": modules,
            }),
            Self::DuplicateGrammarSeverity { name, modules } => json!({
                "kind": self.kind(),
                "name": name,
                "modules": modules,
            }),
            Self::DuplicateVerificationMethod { name, modules } => json!({
                "kind": self.kind(),
                "name": name,
                "modules": modules,
            }),
            Self::DuplicateInverseEdge { name, forwards } => json!({
                "kind": self.kind(),
                "name": name,
                "forwards": forwards,
            }),
            Self::UnknownEdgeType {
                module,
                archetype,
                edge_type,
            } => json!({
                "kind": self.kind(),
                "module": module,
                "archetype": archetype,
                "edge_type": edge_type,
            }),
            Self::UnknownRole {
                module,
                archetype,
                role,
            } => json!({
                "kind": self.kind(),
                "module": module,
                "archetype": archetype,
                "role": role,
            }),
            Self::DocumentWithoutFrontmatter { path, malformed } => json!({
                "kind": self.kind(),
                "path": path.display().to_string(),
                "malformed": malformed,
            }),
            Self::PathTraversal {
                argument,
                path,
                reason,
            } => json!({
                "kind": self.kind(),
                "argument": argument,
                "path": path.display().to_string(),
                "reason": reason.as_str(),
            }),
        };
        value["code"] = json!(self.code());
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[test]
    fn display_strings_carry_variant_name_and_identifier() {
        let cases: Vec<(Diagnostic, &[&str])> = vec![
            (
                Diagnostic::DuplicateModuleName {
                    name: "iso".into(),
                    paths: vec![PathBuf::from("/a"), PathBuf::from("/b")],
                },
                &["DuplicateModuleName", "iso"],
            ),
            (
                Diagnostic::DuplicateArchetype {
                    name: "fr".into(),
                    modules: vec!["mod-a".into(), "mod-b".into()],
                },
                &["DuplicateArchetype", "fr", "mod-a", "mod-b"],
            ),
            (
                Diagnostic::ManifestMissingName {
                    path: PathBuf::from("/x/manifest.yaml"),
                    derived_name: "x".into(),
                },
                &["ManifestMissingName", "/x/manifest.yaml", "x"],
            ),
            (
                Diagnostic::SearchPathNotADirectory {
                    path: PathBuf::from("/etc/passwd"),
                },
                &["SearchPathNotADirectory", "/etc/passwd"],
            ),
            (
                Diagnostic::SearchPathMissing {
                    path: PathBuf::from("/nope"),
                },
                &["SearchPathMissing", "/nope"],
            ),
            (
                Diagnostic::SearchPathUnreadable {
                    path: PathBuf::from("/locked"),
                    reason: "permission denied".into(),
                },
                &["SearchPathUnreadable", "/locked", "permission denied"],
            ),
            (
                Diagnostic::SymlinkLoop {
                    path: PathBuf::from("/loopy"),
                },
                &["SymlinkLoop", "/loopy"],
            ),
            (
                Diagnostic::IterateRootMissing {
                    path: vec!["Algorithms".into(), "Sort".into()],
                },
                &["IterateRootMissing", "Algorithms", "Sort"],
            ),
            (
                Diagnostic::FallbackLocatorUsed {
                    key: "k".into(),
                    position: 2,
                    locator: "heading".into(),
                },
                &["FallbackLocatorUsed", "k", "2", "heading"],
            ),
            (
                Diagnostic::MissingUuid {
                    path: PathBuf::from("/spec/functional/FR-099.md"),
                },
                &["MissingUuid", "/spec/functional/FR-099.md"],
            ),
            (
                Diagnostic::DocumentUnreadable {
                    path: PathBuf::from("/spec/bad.md"),
                    reason: "stream did not contain valid UTF-8".into(),
                },
                &["DocumentUnreadable", "/spec/bad.md", "valid UTF-8"],
            ),
            (
                Diagnostic::DuplicateArtifactId {
                    id: "FR-023".into(),
                    paths: vec![PathBuf::from("/a/FR-023.md"), PathBuf::from("/b/FR-023.md")],
                },
                &["DuplicateArtifactId", "FR-023"],
            ),
            (
                Diagnostic::DanglingReference {
                    source: "FR-023".into(),
                    target: "StR-099".into(),
                    edge_type: "implements".into(),
                },
                &["DanglingReference", "FR-023", "StR-099", "implements"],
            ),
            (
                Diagnostic::UntypedArtifact {
                    id: "X-1".into(),
                    path: PathBuf::from("/spec/x.md"),
                },
                &["UntypedArtifact", "X-1", "/spec/x.md"],
            ),
        ];
        for (d, needles) in cases {
            let s = d.to_string();
            for needle in needles {
                assert!(s.contains(needle), "{d:?} Display missing '{needle}': {s}");
            }
        }
    }

    #[test]
    fn diagnostic_satisfies_trait_bounds() {
        fn assert_full<T: Send + Sync + std::fmt::Debug + Clone + Eq>() {}
        assert_full::<Diagnostic>();
    }

    /// Path-safety violations route through the shared Diagnostic
    /// channel rather than a per-consumer parallel enum. Both the
    /// human (Display) and JSON renderings MUST carry the variant
    /// name, argument, path, and reason discriminator.
    #[trace("FR-013-AC-14")]
    #[test]
    fn path_traversal_variant_renders_human_and_json() {
        let cases = [
            (
                PathTraversalReason::DotDotSegment,
                PathBuf::from("/tmp/evil/../etc"),
                "DotDotSegment",
                "contains .. segment",
            ),
            (
                PathTraversalReason::SymlinkEscape,
                PathBuf::from("/tmp/linked/outside"),
                "SymlinkEscape",
                "symlink escapes allowed root",
            ),
            (
                PathTraversalReason::EscapesModuleRoot,
                PathBuf::from("/modules/other"),
                "EscapesModuleRoot",
                "escapes declared module root",
            ),
        ];

        for (reason, path, discriminator, human_reason) in cases {
            let diagnostic = Diagnostic::PathTraversal {
                argument: "--module".into(),
                path: path.clone(),
                reason,
            };

            let display = diagnostic.to_string();
            assert!(display.contains("PathTraversal"), "{display}");
            assert!(display.contains("--module"), "{display}");
            assert!(display.contains(&path.display().to_string()), "{display}");
            assert!(display.contains(human_reason), "{display}");

            let json = diagnostic.to_json();
            assert_eq!(json["kind"], "PathTraversal");
            assert_eq!(json["argument"], "--module");
            assert_eq!(json["path"], path.display().to_string());
            assert_eq!(json["reason"], discriminator);
        }
    }

    /// One value of every variant.
    fn every_variant() -> Vec<Diagnostic> {
        let path = || PathBuf::from("/m/manifest.yaml");
        let paths = || vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let s = || "x".to_string();
        let two = || vec!["a".to_string(), "b".to_string()];
        vec![
            Diagnostic::PathQueryError {
                code: crate::path_query::PathQueryErrorCode::AmbiguousSeed,
                subject: s(),
                candidates: two(),
            },
            Diagnostic::Semantic {
                module: s(),
                path: s(),
                code: "semantic.unused-import".to_string(),
                message: s(),
            },
            Diagnostic::DuplicateModuleName {
                name: s(),
                paths: paths(),
            },
            Diagnostic::DuplicateArchetype {
                name: s(),
                modules: two(),
            },
            Diagnostic::DuplicateClauseSet {
                key: s(),
                modules: two(),
            },
            Diagnostic::ManifestMissingName {
                path: path(),
                derived_name: s(),
            },
            Diagnostic::SearchPathNotADirectory { path: path() },
            Diagnostic::SearchPathMissing { path: path() },
            Diagnostic::SearchPathUnreadable {
                path: path(),
                reason: s(),
            },
            Diagnostic::SymlinkLoop { path: path() },
            Diagnostic::IterateRootMissing { path: two() },
            Diagnostic::FallbackLocatorUsed {
                key: s(),
                position: 1,
                locator: s(),
            },
            Diagnostic::MissingUuid { path: path() },
            Diagnostic::DocumentUnreadable {
                path: path(),
                reason: s(),
            },
            Diagnostic::DuplicateArtifactId {
                id: s(),
                paths: paths(),
            },
            Diagnostic::DanglingReference {
                source: s(),
                target: s(),
                edge_type: s(),
            },
            Diagnostic::UntypedArtifact {
                id: s(),
                path: path(),
            },
            Diagnostic::DuplicateEdgeType {
                name: s(),
                modules: two(),
            },
            Diagnostic::DuplicateRole {
                name: s(),
                modules: two(),
            },
            Diagnostic::DuplicateLexiconTerm {
                name: s(),
                modules: two(),
            },
            Diagnostic::DuplicateGrammarSeverity {
                name: s(),
                modules: two(),
            },
            Diagnostic::DuplicateVerificationMethod {
                name: s(),
                modules: two(),
            },
            Diagnostic::DuplicateInverseEdge {
                name: s(),
                forwards: two(),
            },
            Diagnostic::UnknownEdgeType {
                module: s(),
                archetype: s(),
                edge_type: s(),
            },
            Diagnostic::UnknownRole {
                module: s(),
                archetype: s(),
                role: s(),
            },
            Diagnostic::DocumentWithoutFrontmatter {
                path: path(),
                malformed: false,
            },
            Diagnostic::PathTraversal {
                argument: s(),
                path: path(),
                reason: PathTraversalReason::DotDotSegment,
            },
        ]
    }

    #[trace("FR-013-AC-27", "FR-013-AC-28")]
    #[test]
    fn every_variant_states_its_code_and_its_severity() {
        for diagnostic in every_variant() {
            let json = diagnostic.to_json();
            let expected = match &diagnostic {
                Diagnostic::PathQueryError { .. } => "ambiguous_seed",
                Diagnostic::Semantic { .. } => "semantic.unused-import",
                other => {
                    // The derived name of the variant, not the code under test.
                    let debug = format!("{other:?}");
                    let variant = debug.split(' ').next().unwrap_or_default().to_string();
                    assert_eq!(diagnostic.code(), variant);
                    diagnostic.kind()
                }
            };
            assert_eq!(json["code"], expected, "{diagnostic:?}");
            assert_eq!(json["kind"], diagnostic.kind(), "{diagnostic:?}");
            let refuses = matches!(
                diagnostic,
                Diagnostic::PathQueryError { .. } | Diagnostic::PathTraversal { .. }
            );
            assert_eq!(
                diagnostic.severity() == GrammarSeverity::Error,
                refuses,
                "{diagnostic:?}"
            );
        }
    }
}
