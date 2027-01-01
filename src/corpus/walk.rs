//! Parallel repository walk + parse — `load_repo` (FR-024, NFR-015).
//!
//! Walks a directory tree (ignore-file aware), parses every markdown
//! file's **header tier** on a rayon pool, and returns the collection
//! plus per-file diagnostics. Per-file failures are non-fatal. Bodies
//! are NOT parsed here (CR-047): each [`LoadedDocument`] carries the
//! verbatim text and materialises its [`QuireDocument`] on first
//! [`body()`](LoadedDocument::body) access, exactly once.
//!
//! **Identity is read, never derived** (CR-002): the human `id` and
//! durable `uuid` come straight from frontmatter; nothing is hashed,
//! and no file is written.
//!
//! **No shared mutable state** (FR-024-AC-9): the walk is sequential
//! (I/O-bound), then parsing is a data-parallel `par_iter().map(…)
//! .collect()` of *owned* results — no `Mutex`/`RwLock`/`Atomic`.
//! Diagnostics are gathered after the parallel region. Output is
//! sorted by path so results are reproducible regardless of thread
//! scheduling (NFR-006). The per-document lazy body cell is not walk
//! state — see `body_cache.rs` for why it does not touch this
//! invariant.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignore::WalkBuilder;
use ix_trace_rs::implements;
use rayon::prelude::*;
use uuid::Uuid;

use crate::ast::QuireDocument;
use crate::corpus::body_cache::LazyBody;
use crate::corpus::git_index::{tracked_below, Kind, Tracked};
use crate::corpus::unread::{opens_frontmatter, row_ids, stated_ids, StatedId};
use crate::diagnostic::Diagnostic;
use crate::parser::{FrontmatterStatus, Header};

/// One loaded document: its read identity plus the two parse tiers —
/// the eager header tier (verbatim text + frontmatter, FR-005/CR-046)
/// and the lazy body tier ([`QuireDocument`], parsed on first
/// [`body()`](LoadedDocument::body) access, CR-047).
#[derive(Clone)]
pub struct LoadedDocument {
    /// Path on disk (absolute or root-relative as discovered).
    pub path: PathBuf,
    /// Path relative to the input walk root, when the walk provides it.
    walk_relative_path: Option<PathBuf>,
    /// Human artifact id from frontmatter `id` (e.g. `"FR-023"`); the
    /// intra-spec resolution key. Empty string when absent.
    pub id: String,
    /// Durable catalog id from frontmatter `uuid` (a UUID7, authored by
    /// quire). `None` when absent or unparseable.
    pub uuid: Option<Uuid>,
    /// The full verbatim file text (header tier; what [`Self::raw`] serves).
    text: Arc<str>,
    /// The parsed header for walk-loaded documents. `None` only for
    /// [`Self::from_parsed`] documents, whose body cell is seeded at
    /// construction so the header is never needed to parse.
    header: Option<Header>,
    /// The lazy body tier (see `body_cache.rs`).
    body: LazyBody,
}

impl LoadedDocument {
    pub(crate) fn provenance_path(&self) -> &Path {
        self.walk_relative_path.as_deref().unwrap_or(&self.path)
    }
    /// The full verbatim document text, as read from disk.
    pub fn raw(&self) -> &str {
        &self.text
    }

    /// The body slice only, without materialising the lazy body tier.
    #[implements("FR-037-AC-8")]
    pub(crate) fn raw_body(&self) -> &str {
        match &self.header {
            Some(header) => &self.text[crate::parser::body_offset_in(&self.text, header)..],
            None => crate::parser::frontmatter::extract_frontmatter_ref(&self.text).body,
        }
    }

    /// The parsed frontmatter mapping (header tier — no body parse).
    /// Every walk-loaded corpus document has one; `None` can occur only
    /// for a [`Self::from_parsed`] document whose text carried no
    /// frontmatter block.
    pub fn frontmatter(&self) -> Option<&serde_json::Map<String, serde_json::Value>> {
        match &self.header {
            Some(h) => Some(&h.frontmatter),
            None => self.seeded_body().frontmatter.as_ref(),
        }
    }

    /// The keys its frontmatter gives more than once in one mapping (FR-006).
    pub fn repeated_keys(&self) -> &[crate::parser::RepeatedKey] {
        match &self.header {
            Some(header) => &header.repeated_keys,
            None => &self.seeded_body().repeated_keys,
        }
    }

    /// The document's concept type — frontmatter `type` as a string,
    /// exactly the [`crate::query::concept_type`] read, answered from
    /// the header tier without a body parse.
    pub fn concept_type(&self) -> Option<&str> {
        self.frontmatter()?.get("type").and_then(|v| v.as_str())
    }

    /// The parsed body tier. First access parses via the header
    /// (exactly once, no filesystem read — the text was captured at
    /// load); every later access returns the same cached value.
    pub fn body(&self) -> &QuireDocument {
        match &self.header {
            Some(header) => self.body.get_or_parse(&self.text, header),
            None => self.seeded_body(),
        }
    }

    /// Build a `LoadedDocument` from an already-parsed [`QuireDocument`]
    /// (test fixtures, fuzz targets, the PyO3 `harvest_edges` view). The
    /// body cell is seeded, so no re-parse ever happens and no header is
    /// needed; `frontmatter()` reports the parsed document's own map.
    pub fn from_parsed(path: PathBuf, id: String, uuid: Option<Uuid>, doc: QuireDocument) -> Self {
        LoadedDocument {
            path,
            walk_relative_path: None,
            id,
            uuid,
            text: doc.raw.clone().into(),
            header: None,
            body: LazyBody::seeded(doc),
        }
    }

    /// Whether the body tier has been materialised. Test observability
    /// only (TC-816/TC-817) — not part of the corpus contract.
    #[doc(hidden)]
    pub fn body_is_parsed(&self) -> bool {
        self.body.is_parsed()
    }

    /// The body cell of a headerless (`from_parsed`) document, which is
    /// seeded by construction.
    fn seeded_body(&self) -> &QuireDocument {
        self.body
            .get()
            .expect("a headerless LoadedDocument is always seeded (from_parsed)")
    }
}

/// Manual: equality is over the document's *content* — path, identity,
/// verbatim text, frontmatter — never over body-cache state, so two loads
/// of the same tree compare equal whether or not a body was touched
/// (TC-473 path-sorted determinism, NFR-006).
impl PartialEq for LoadedDocument {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.id == other.id
            && self.uuid == other.uuid
            && *self.text == *other.text
            && self.frontmatter() == other.frontmatter()
    }
}

/// Manual for the same reason as `PartialEq`: cache state is not part of
/// the document's observable identity.
impl std::fmt::Debug for LoadedDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedDocument")
            .field("path", &self.path)
            .field("id", &self.id)
            .field("uuid", &self.uuid)
            .field("raw", &self.text)
            .finish()
    }
}

/// Result of a [`load_repo`] call: the successes plus non-fatal
/// diagnostics (skipped/unreadable files, missing uuids).
#[derive(Debug, Clone, PartialEq)]
pub struct RepoLoad {
    /// Parsed documents, sorted by path (deterministic).
    pub documents: Vec<LoadedDocument>,
    /// Non-fatal diagnostics gathered during the load.
    pub diagnostics: Vec<Diagnostic>,
}

/// Walk configuration: markdown only, gitignore honored, dotfiles
/// skipped.
///
/// **Membership is type-driven, not filename-driven** (CR-044). There is
/// no skip list: a markdown file with a frontmatter block is a candidate
/// document whatever it is called, and one without a frontmatter block is
/// not a document at all. The previous `skip_names` default of
/// `{README.md, tests.md}` was ported from
/// `filament_parser/loader.py::_DEFAULT_SKIP`, where it meant *"not a
/// graph node"*; in this validation loader it silently became *"not a
/// document"*, which made the engine unable to load the canonical
/// instance of a document type its own module registers.
#[derive(Debug, Clone)]
pub struct WalkOptions {
    /// File extensions (without the dot) to parse. Default `["md"]`.
    pub extensions: Vec<String>,
    /// Honor `.gitignore`/`.ignore` files. Default `true`.
    pub respect_ignore_files: bool,
    /// Walk hidden files/directories (dotfiles). Default `false`.
    pub include_hidden: bool,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            extensions: vec!["md".to_string()],
            respect_ignore_files: true,
            include_hidden: false,
        }
    }
}

/// Walk `root`, parse every markdown file, return the collection +
/// diagnostics. Uses [`WalkOptions::default`].
pub fn load_repo(root: &Path) -> RepoLoad {
    load_repo_with(root, &WalkOptions::default())
}

/// Walk `root` with explicit options. A `root` that is missing or not
/// a directory yields an empty [`RepoLoad`] plus one warning — never a
/// panic or `Err` (FR-024-AC-7).
#[implements("FR-024-AC-5")]
pub fn load_repo_with(root: &Path, opts: &WalkOptions) -> RepoLoad {
    if !root.exists() {
        return RepoLoad {
            documents: Vec::new(),
            diagnostics: vec![Diagnostic::SearchPathMissing {
                path: root.to_path_buf(),
            }],
        };
    }
    if !root.is_dir() {
        return RepoLoad {
            documents: Vec::new(),
            diagnostics: vec![Diagnostic::SearchPathNotADirectory {
                path: root.to_path_buf(),
            }],
        };
    }

    // Phase 1 — sequential walk (I/O-bound), collect matching paths.
    let symlink_diagnostics = symlink_loop_diagnostics(root);
    let discovery = discover_files_observed(root, opts);
    let walk_diagnostics = discovery.diagnostics(root);
    let files = discovery.files;

    // Phase 2 — data-parallel parse. Each task produces an owned
    // `Outcome`; nothing is shared mutably across threads.
    let outcomes = files
        .par_iter()
        .map(|path| {
            let mut outcome = parse_one(path);
            if let Outcome::Loaded { doc, .. } = &mut outcome {
                doc.walk_relative_path = path.strip_prefix(root).ok().map(Path::to_path_buf);
            }
            outcome
        })
        .collect();
    let mut load = collect_outcomes(outcomes);
    load.diagnostics.extend(symlink_diagnostics);
    load.diagnostics.extend(walk_diagnostics);
    load
}

/// Parse Markdown supplied by a snapshot reader, preserving repository-relative paths.
/// The reader supplies the selected files, and the corpus applies its ordinary document rules.
#[implements("FR-103-AC-9")]
pub fn load_documents(files: Vec<(PathBuf, String)>) -> RepoLoad {
    collect_outcomes(
        files
            .into_par_iter()
            .map(|(path, text)| parse_text(&path, text))
            .collect(),
    )
}

fn collect_outcomes(mut outcomes: Vec<Outcome>) -> RepoLoad {
    // Deterministic order, independent of thread scheduling.
    outcomes.sort_by(|a, b| a.path().cmp(b.path()));

    settle_stated_ids(&mut outcomes);

    // Drain owned results into documents + diagnostics, single-threaded.
    let mut documents = Vec::new();
    let mut diagnostics = Vec::new();
    for outcome in outcomes {
        match outcome {
            Outcome::Loaded { doc, mut diags } => {
                documents.push(*doc);
                diagnostics.append(&mut diags);
            }
            Outcome::Failed { diag } => diagnostics.push(diag),
            Outcome::NotADocument { diag, .. } => diagnostics.push(diag),
        }
    }
    RepoLoad {
        documents,
        diagnostics,
    }
}

/// Give each file without frontmatter the ids that it states and no loaded
/// document holds. A table row holds only an id that the file states in a row:
/// an overview that lists `FR-002` is not the document FR-002.
#[implements("FR-024-AC-14")]
fn settle_stated_ids(outcomes: &mut [Outcome]) {
    let states_any = |outcome: &Outcome| matches!(outcome, Outcome::NotADocument { stated, .. } if !stated.is_empty());
    if !outcomes.iter().any(states_any) {
        return;
    }
    let mut documents: BTreeSet<String> = BTreeSet::new();
    let mut rows: BTreeSet<String> = BTreeSet::new();
    for outcome in outcomes.iter() {
        if let Outcome::Loaded { doc, .. } = outcome {
            documents.insert(doc.id.clone());
            rows.extend(row_ids(doc.raw()).map(|id| id.whole));
        }
    }
    let held = |id: &StatedId| {
        documents.contains(&id.artifact)
            || documents.contains(&id.whole)
            || (id.in_row && (rows.contains(&id.artifact) || rows.contains(&id.whole)))
    };
    for outcome in outcomes {
        if let Outcome::NotADocument {
            stated,
            diag: Diagnostic::DocumentWithoutFrontmatter { stated_ids, .. },
            ..
        } = outcome
        {
            *stated_ids = stated
                .iter()
                .filter(|id| !held(id))
                .map(|id| id.artifact.clone())
                .collect();
        }
    }
}

/// Report directory symlinks that point back to one of their ancestors.
/// The corpus walk does not follow links, so this scan is finite even when a
/// link closes a cycle; the diagnostic preserves the loader's warning
/// contract without traversing the target.
fn symlink_loop_diagnostics(root: &Path) -> Vec<crate::diagnostic::Diagnostic> {
    let Ok(canonical_root) = std::fs::canonicalize(root) else {
        return Vec::new();
    };
    let mut pending = vec![canonical_root.clone()];
    let mut loops = Vec::new();

    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let Ok(file_type) =
                std::fs::symlink_metadata(&path).map(|metadata| metadata.file_type())
            else {
                continue;
            };
            if file_type.is_symlink() {
                let (Some(parent), Ok(target)) = (path.parent(), std::fs::canonicalize(&path))
                else {
                    continue;
                };
                let Ok(parent) = std::fs::canonicalize(parent) else {
                    continue;
                };
                if target.starts_with(&canonical_root) && parent.starts_with(&target) {
                    loops.push(path);
                }
            } else if file_type.is_dir() {
                pending.push(path);
            }
        }
    }

    loops.sort();
    loops.dedup();
    loops
        .into_iter()
        .map(|path| crate::diagnostic::Diagnostic::SymlinkLoop { path })
        .collect()
}

/// Per-file parse result — owned, no shared state. The document is boxed
/// so the common `NotADocument`/`Failed` outcomes don't pay the large
/// variant's size (clippy::large_enum_variant).
pub(crate) enum Outcome {
    Loaded {
        doc: Box<LoadedDocument>,
        diags: Vec<Diagnostic>,
    },
    Failed {
        diag: Diagnostic,
    },
    /// Read fine, but carries no frontmatter block — not a document
    /// (CR-044), surfaced as a non-fatal warning naming the path (CR-048).
    /// Contributes no document; the path is kept so ordering stays
    /// deterministic.
    NotADocument {
        path: PathBuf,
        diag: Diagnostic,
        /// The ids the file states, until the whole load can say which of
        /// them a loaded document has.
        stated: Vec<StatedId>,
    },
}

impl Outcome {
    fn path(&self) -> &Path {
        match self {
            Outcome::Loaded { doc, .. } => &doc.path,
            Outcome::NotADocument { path, .. } => path,
            Outcome::Failed { diag } => match diag {
                Diagnostic::DocumentUnreadable { path, .. } => path,
                _ => Path::new(""),
            },
        }
    }
}

/// True for a cookiecutter placeholder directory name, e.g.
/// `{{cookiecutter.repo_name}}`. Such a tree is generated-project scaffolding:
/// its placeholder ids collide with the repository's real ids, so both the
/// document loader and the symbol walk prune it below the walk root.
pub(crate) fn is_template_dir(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|n| n.starts_with("{{") && n.ends_with("}}"))
}

/// What the walk found: the files to read, and everything that keeps the list
/// from being the whole tree (FR-024-AC-13).
pub(crate) struct Discovery {
    pub files: Vec<PathBuf>,
    /// Directories that could not be listed and ignore rules that could not be
    /// read.
    pub errors: Vec<ignore::Error>,
    /// Entries under a document name that the walk does not open: links to
    /// something it does not read, and files that are not regular.
    pub skipped: Vec<Diagnostic>,
}

impl Discovery {
    /// Everything but the files, as load diagnostics in path order.
    pub(crate) fn diagnostics(&self, root: &Path) -> Vec<Diagnostic> {
        let mut out = self.skipped.clone();
        for error in &self.errors {
            walk_error_diagnostics(error, None, root, &mut out);
        }
        out.sort_by_cached_key(ToString::to_string);
        out.dedup();
        out
    }
}

/// The path that a walk error is about, when it names one.
pub(crate) fn walk_error_path(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithLineNumber { err, .. } | ignore::Error::WithDepth { err, .. } => {
            walk_error_path(err)
        }
        ignore::Error::Loop { child, .. } => Some(child),
        _ => None,
    }
}

/// The diagnostics of one walk error: a rule in an ignore file that does not
/// parse is an unreadable file, anything else an unreadable directory. Only an
/// ignore file under `root` counts; one above it does not belong to the tree.
#[implements("FR-024-AC-13")]
fn walk_error_diagnostics(
    error: &ignore::Error,
    path: Option<&Path>,
    root: &Path,
    out: &mut Vec<Diagnostic>,
) {
    match error {
        ignore::Error::Partial(errors) => {
            for error in errors {
                walk_error_diagnostics(error, path, root, out);
            }
        }
        ignore::Error::WithPath { path, err } => {
            walk_error_diagnostics(err, Some(path), root, out);
        }
        ignore::Error::WithLineNumber { err, .. } | ignore::Error::WithDepth { err, .. } => {
            walk_error_diagnostics(err, path, root, out);
        }
        ignore::Error::Glob { .. } => {
            if let Some(path) = path.filter(|path| path.starts_with(root)) {
                out.push(Diagnostic::DocumentUnreadable {
                    path: path.to_path_buf(),
                    reason: format!("a line of this ignore file is not a pattern: {error}"),
                });
            }
        }
        _ => {
            let path = path.unwrap_or(root);
            if !path.starts_with(root) {
                return;
            }
            let path = path.to_path_buf();
            let reason = error.to_string();
            out.push(if path.is_dir() {
                Diagnostic::SearchPathUnreadable { path, reason }
            } else {
                Diagnostic::DocumentUnreadable { path, reason }
            });
        }
    }
}

/// What one walk collects, across the submodules below its root.
#[derive(Default)]
struct Found {
    files: BTreeSet<PathBuf>,
    directories: BTreeSet<PathBuf>,
    unopened: Vec<Unopened>,
    errors: Vec<ignore::Error>,
    /// Directories whose documents are unknown for a reason that the walk does
    /// not see.
    unlisted: Vec<Diagnostic>,
    /// Markdown files whose ending keeps them out of the corpus.
    other_endings: BTreeSet<PathBuf>,
}

impl Found {
    /// Collect the entries below `root` that no ignore rule matches. `parents`
    /// says whether the ignore files above it apply.
    fn walk(&mut self, root: &Path, opts: &WalkOptions, parents: bool) {
        let mut builder = WalkBuilder::new(root);
        builder
            .hidden(!opts.include_hidden)
            .git_ignore(opts.respect_ignore_files)
            .git_exclude(opts.respect_ignore_files)
            .ignore(opts.respect_ignore_files)
            .parents(parents && opts.respect_ignore_files)
            // Honor .gitignore even when `root` is not itself a git repo
            // (the default `require_git(true)` would otherwise ignore it).
            .require_git(false)
            // Linked directories are not traversed; loops are diagnosed separately.
            .follow_links(false);
        // Cookiecutter template trees below the root are not this repo's documents.
        builder.filter_entry(|e| {
            !(e.depth() > 0
                && e.file_type().is_some_and(|t| t.is_dir())
                && is_template_dir(e.file_name()))
        });

        for result in builder.build() {
            let entry = match result {
                Ok(entry) => entry,
                Err(error) => {
                    self.errors.push(error);
                    continue;
                }
            };
            if let Some(error) = entry.error() {
                self.errors.push(error.clone());
            }
            let path = entry.path();
            let file_type = entry.file_type();
            if file_type.is_some_and(|t| t.is_dir()) {
                self.directories.insert(path.to_path_buf());
            } else if !file_type.is_some_and(|t| t.is_file()) {
                self.unopened.push(Unopened {
                    path: path.to_path_buf(),
                    symlink: file_type.is_some_and(|t| t.is_symlink()),
                });
            } else if has_allowed_extension(path, &opts.extensions) {
                self.files.insert(path.to_path_buf());
            } else if has_other_markdown_ending(path) {
                self.other_endings.insert(path.to_path_buf());
            }
        }
    }

    /// Add what git tracks in the work tree of `tree` and the walk passed over.
    /// An ignore rule does not apply to a tracked file, so the file is read, and
    /// not to a submodule, which has rules and an index of its own.
    #[implements("FR-024-AC-18", "FR-024-AC-19", "FR-024-AC-21")]
    fn add_tracked(&mut self, tree: &Path, opts: &WalkOptions) {
        let tracked = match tracked_below(tree) {
            Ok(tracked) => tracked,
            Err(error) => {
                self.unlisted.push(Diagnostic::SearchPathUnreadable {
                    path: tree.to_path_buf(),
                    reason: format!(
                        "tracked documents that an ignore rule matches are unknown, {error}"
                    ),
                });
                return;
            }
        };
        for Tracked { path, kind, sparse } in tracked {
            let is_document = || has_allowed_extension(&path, &opts.extensions);
            if kind == Kind::File && !is_document() {
                continue;
            }
            let left_out = |name: &std::ffi::OsStr| {
                let hidden = name.as_encoded_bytes().starts_with(b".");
                (hidden && !opts.include_hidden) || is_template_dir(name)
            };
            if kind == Kind::Directory && !path.iter().any(left_out) {
                self.unlisted.push(Diagnostic::SearchPathUnreadable {
                    path: tree.join(&path),
                    reason: SPARSE.to_string(),
                });
                continue;
            }
            let full = tree.join(&path);
            if self.files.contains(&full) || path.iter().any(left_out) {
                continue;
            }
            // What stands behind a link is not what git tracks under this name.
            let parents = path.ancestors().skip(1);
            if parents
                .filter(|dir| *dir != Path::new(""))
                .any(|dir| tree.join(dir).is_symlink())
            {
                continue;
            }
            let metadata = match full.symlink_metadata() {
                Ok(metadata) => metadata,
                Err(error) => {
                    use std::io::ErrorKind::{NotADirectory, NotFound};
                    if !matches!(error.kind(), NotFound | NotADirectory) {
                        self.add_closed(&full, &error);
                    } else if sparse && kind == Kind::Submodule {
                        self.unlisted.push(Diagnostic::SearchPathUnreadable {
                            path: full,
                            reason: SPARSE.to_string(),
                        });
                    } else if sparse && (is_document() || path.extension().is_none()) {
                        self.unlisted.push(Diagnostic::DocumentUnreadable {
                            path: full,
                            reason: SPARSE.to_string(),
                        });
                    }
                    // Any other entry was removed by its author.
                    continue;
                }
            };
            if metadata.is_dir() {
                if kind == Kind::Submodule {
                    self.add_submodule(full, opts);
                }
            } else if metadata.is_file() {
                if is_document() {
                    self.files.insert(full);
                }
            } else if !self.unopened.iter().any(|entry| entry.path == full) {
                self.unopened.push(Unopened {
                    symlink: metadata.is_symlink(),
                    path: full,
                });
            }
        }
    }

    /// Name the directory that keeps a tracked document from being seen, once.
    /// The walk names it itself when no ignore rule matches it.
    #[implements("FR-024-AC-18")]
    fn add_closed(&mut self, document: &Path, error: &std::io::Error) {
        let is_seen = |path: &&Path| path.symlink_metadata().is_ok();
        let closed = document.ancestors().skip(1).find(is_seen);
        let closed = closed.unwrap_or(document);
        let by_walk = self
            .errors
            .iter()
            .any(|error| walk_error_path(error) == Some(closed));
        let named = |diagnostic: &Diagnostic| matches!(diagnostic, Diagnostic::SearchPathUnreadable { path, .. } if path == closed);
        if !by_walk && !self.unlisted.iter().any(named) {
            self.unlisted.push(Diagnostic::SearchPathUnreadable {
                path: closed.to_path_buf(),
                reason: format!("this directory holds tracked documents, {error}"),
            });
        }
    }

    #[implements("FR-024-AC-18", "FR-024-AC-19")]
    fn add_submodule(&mut self, tree: PathBuf, opts: &WalkOptions) {
        if !tree.join(".git").exists() {
            self.unlisted.push(Diagnostic::SearchPathUnreadable {
                path: tree,
                reason: "this submodule is not checked out".to_string(),
            });
            return;
        }
        if !self.directories.contains(&tree) {
            // An ignore rule outside the submodule matched it.
            self.walk(&tree, opts, false);
        }
        self.add_tracked(&tree, opts);
    }
}

/// Why a tracked document or directory is not in the work tree.
const SPARSE: &str = "a sparse checkout leaves this out of the work tree";

/// A link or special file that the walk met and did not open.
struct Unopened {
    path: PathBuf,
    symlink: bool,
}

/// Name every unopened entry that can hide a document. A link to something the
/// walk reads under its own name hides nothing, and neither does a file of
/// another type.
#[implements("FR-024-AC-13")]
fn skipped_entries(
    root: &Path,
    opts: &WalkOptions,
    files: &BTreeSet<PathBuf>,
    directories: &BTreeSet<PathBuf>,
    unopened: Vec<Unopened>,
) -> Vec<Diagnostic> {
    if unopened.is_empty() {
        return Vec::new();
    }
    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut out = Vec::new();
    for Unopened { path, symlink } in unopened {
        let named = has_allowed_extension(&path, &opts.extensions);
        if !symlink {
            if named {
                out.push(Diagnostic::DocumentUnreadable {
                    path,
                    reason: "this is not a regular file".to_string(),
                });
            }
            continue;
        }
        let target = match std::fs::canonicalize(&path) {
            Ok(target) => target,
            Err(error) => {
                if named || path.extension().is_none() {
                    out.push(Diagnostic::DocumentUnreadable {
                        path,
                        reason: format!("the target of this symbolic link is not there: {error}"),
                    });
                }
                continue;
            }
        };
        // The walk follows no link, so a path it walked is the root and plain
        // names below it.
        let walked = target
            .strip_prefix(&canonical_root)
            .ok()
            .map(|relative| root.join(relative));
        if target.is_dir() {
            let known = |walked: &PathBuf| walked == root || directories.contains(walked);
            if !walked.as_ref().is_some_and(known) {
                out.push(Diagnostic::SearchPathUnreadable {
                    path,
                    reason: "a symbolic link to a directory that is not part of the document \
                             root is not followed"
                        .to_string(),
                });
            }
        } else if (named || has_allowed_extension(&target, &opts.extensions))
            && !walked.is_some_and(|walked| files.contains(&walked))
        {
            out.push(Diagnostic::DocumentUnreadable {
                path,
                reason: "a symbolic link to a file that is not read as a document of its own is \
                         not followed"
                    .to_string(),
            });
        }
    }
    out
}

/// Every document below `root` that belongs to the corpus, and what keeps the
/// list from being complete.
pub(crate) fn discover_files_observed(root: &Path, opts: &WalkOptions) -> Discovery {
    let mut found = Found::default();
    found.walk(root, opts, true);
    found.add_tracked(root, opts);
    let mut skipped = skipped_entries(root, opts, &found.files, &found.directories, found.unopened);
    skipped.extend(found.unlisted);
    skipped.extend(documents_of_another_ending(&found.other_endings, opts));
    Discovery {
        files: found.files.into_iter().collect(),
        errors: found.errors,
        skipped,
    }
}

/// The text of a file under a document name. Shared with
/// [`glossary_terms_from_path`](crate::glossary_terms_from_path), which scans
/// raw text rather than building a `Spec`.
pub(crate) fn read_text(path: &Path) -> Result<String, Diagnostic> {
    std::fs::read_to_string(path).map_err(|error| Diagnostic::DocumentUnreadable {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })
}

/// What a text without a frontmatter block is, by the status of its extraction
/// (CR-044: a markdown file is a document iff it carries a block). Shared with
/// the glossary scan too, or a `README.md` could define a repository's ubiquitous
/// language while not being part of its corpus.
#[implements("FR-024-AC-13")]
pub(crate) fn not_a_document(path: &Path, text: &str, status: FrontmatterStatus) -> Diagnostic {
    // UTF-16 without a byte order mark is valid UTF-8 with a NUL beside
    // every ASCII letter, so it gets here instead of failing the read.
    if text.contains('\0') {
        return Diagnostic::DocumentUnreadable {
            path: path.to_path_buf(),
            reason: "the file has NUL characters, so it is not UTF-8 text".to_string(),
        };
    }
    Diagnostic::DocumentWithoutFrontmatter {
        path: path.to_path_buf(),
        malformed: status == FrontmatterStatus::Malformed || opens_frontmatter(text),
        blank: text.trim_start_matches('\u{feff}').trim().is_empty(),
        stated_ids: Vec::new(),
    }
}

/// Whether the name ends in one of the other endings that Markdown has.
fn has_other_markdown_ending(path: &Path) -> bool {
    let others = ["markdown", "mdown", "mdwn", "mkdn", "mkd"].map(str::to_string);
    has_allowed_extension(path, &others)
}

/// Name each file that would be a document with an id under another ending: one
/// whose frontmatter states an id, or whose name begins with one such as
/// `FR-002`, also when a letter in it is no UTF-8. Any other file is left out:
/// it says nothing about being one.
#[implements("FR-024-AC-23")]
fn documents_of_another_ending<'f>(
    files: &'f BTreeSet<PathBuf>,
    opts: &WalkOptions,
) -> impl Iterator<Item = Diagnostic> + 'f {
    let read = opts.extensions.join(", .");
    files.iter().filter_map(move |path| {
        let bytes = std::fs::read(path).unwrap_or_default();
        let header = crate::parser::parse_header(&String::from_utf8_lossy(&bytes));
        let stated = header.map(|header| header.id.trim().to_string());
        let id = (stated.filter(|id| !id.is_empty())).or_else(|| id_of_name(path))?;
        Some(Diagnostic::DocumentUnreadable {
            path: path.clone(),
            reason: format!(
                "it states the id {id} and was not read, because only names that end with \
                 .{read} are"
            ),
        })
    })
}

/// The id that a file name begins with, such as `FR-002` in `FR-002-brake`.
fn id_of_name(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?;
    let (letters, rest) = name.split_once('-')?;
    let digits = rest.split(|sign: char| !sign.is_ascii_digit()).next()?;
    let is_id = letters.starts_with(|sign: char| sign.is_ascii_uppercase())
        && letters.chars().all(|sign| sign.is_ascii_alphabetic())
        && !digits.is_empty();
    is_id.then(|| format!("{letters}-{digits}"))
}

fn has_allowed_extension(path: &Path, extensions: &[String]) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => extensions
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(ext)),
        None => false,
    }
}

pub(crate) fn parse_one(path: &Path) -> Outcome {
    match read_text(path) {
        Ok(text) => parse_text(path, text),
        Err(diag) => Outcome::Failed { diag },
    }
}

fn parse_text(path: &Path, text: String) -> Outcome {
    // The header tier decides membership AND identity in one frontmatter
    // extraction (CR-046) — no body work is done for a non-document.
    //
    // A markdown file with no frontmatter block is not a document (CR-044).
    // This is the rule that retires the `README.md` filename skip, and it
    // generalizes to every stray `.md` in a repository — CHANGELOG, AGENTS,
    // a design note — without the engine knowing any of their names.
    //
    // Dropped with a **warning** (CR-048, inverting CR-044's silence): the
    // silent drop was justified only by tolerating a walk pointed at a
    // repository root, where README/CHANGELOG are legitimately present and
    // legitimately not documents. With the walk bounded to the document
    // root (CR-045), what remains here is a markdown file someone put in
    // the spec directory that carries no front block — almost certainly an
    // authoring mistake, and silence made it a real error nobody ever saw:
    // absent from the corpus, from index completeness, and from coverage
    // denominators, with nothing saying so. Non-fatal; the file still
    // contributes nothing. Never re-suppressed by filename — the CR-044
    // rule holds. Frontmatter present but naming an unregistered type keeps
    // today's behavior — error under `Strict`, warning under `Okf`.
    // `malformed` is the sharper finding: the author wrote a block and it is
    // not a YAML mapping, is not closed, or does not begin on the first line.
    // A file without any block that states an id of its own is a document that
    // lost it; the load settles that when it knows every id. The status comes from the SAME
    // extraction that decided membership — recovering it used to cost a
    // second, copying `extract_frontmatter` over the whole text (CR-055).
    let (header, status) = crate::parser::parse_header_status(&text);
    let Some(header) = header else {
        let diag = not_a_document(path, &text, status);
        let Diagnostic::DocumentWithoutFrontmatter { malformed, .. } = diag else {
            return Outcome::Failed { diag };
        };
        return Outcome::NotADocument {
            path: path.to_path_buf(),
            diag,
            stated: if malformed {
                Vec::new()
            } else {
                stated_ids(path, &text)
            },
        };
    };

    // Identity comes from the header — read, never derived (CR-002).
    // NO body parse happens in the walk (CR-047): the body tier is
    // materialised lazily on first `body()` access, so the rayon region
    // stays a data-parallel collect of owned header-tier results.
    let mut diags = Vec::new();
    if header.uuid.is_none() {
        diags.push(Diagnostic::MissingUuid {
            path: path.to_path_buf(),
        });
    }
    diags.extend(repeated_key_diagnostics(path, &header));

    Outcome::Loaded {
        doc: Box::new(LoadedDocument {
            path: path.to_path_buf(),
            walk_relative_path: None,
            id: header.id.clone(),
            uuid: header.uuid,
            text: text.into(),
            header: Some(header),
            body: LazyBody::empty(),
        }),
        diags,
    }
}

/// One diagnostic for each key the frontmatter of `path` repeats. The document
/// is loaded all the same, with the last value.
#[implements("FR-024-AC-22")]
fn repeated_key_diagnostics<'h>(
    path: &'h Path,
    header: &'h crate::parser::Header,
) -> impl Iterator<Item = Diagnostic> + 'h {
    header
        .repeated_keys
        .iter()
        .map(|key| Diagnostic::RepeatedFrontmatterKey {
            path: path.to_path_buf(),
            key: key.clone(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use std::fs;
    use std::path::PathBuf;

    use crate::parser::parse_document;

    fn tmpdir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "quire_load_repo_{tag}_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write(dir: &Path, rel: &str, body: &str) {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, body).unwrap();
    }

    // Regression: a cookiecutter template tree below the root holds placeholder
    // documents whose ids duplicate real ones; the loader must not read them,
    // but a root that is itself a template dir is still walked.
    #[test]
    fn cookiecutter_template_tree_is_not_loaded() {
        let d = tmpdir("cookiecutter");
        let doc = "---\nid: FR-001\ntype: FR\n---\n# X\n";
        write(&d, "spec/FR-001-real.md", doc);
        let tpl = "templates/m/{{cookiecutter.repo_name}}";
        write(&d, &format!("{tpl}/spec/FR-001-tpl.md"), doc);

        let out = load_repo(&d);
        assert_eq!(out.documents.len(), 1);
        assert!(out.documents[0].path.ends_with("spec/FR-001-real.md"));

        let rooted = load_repo(&d.join(tpl));
        assert_eq!(rooted.documents.len(), 1, "a template root is still walked");
        let _ = fs::remove_dir_all(&d);
    }

    const FR_023: &str = "---\nid: FR-023\ntype: FR\nuuid: 0190b6a0-0000-7000-8000-000000000023\n---\n# Behavior\nbody\n";
    const STR_005: &str = "---\nid: StR-005\ntype: StR\nuuid: 0190b6a0-0000-7000-8000-000000000005\n---\n# Need\nbody\n";
    const TM_001: &str = "---\nid: TM-001\ntype: TestMatrix\nuuid: 0190b6a0-0000-7000-8000-000000000001\n---\n# Test Matrix\n\n## Test Case Summary\n";

    #[trace("FR-024-AC-1")]
    // N files -> N docs, each matching a direct parse_document.
    #[test]
    fn loads_one_document_per_markdown_file() {
        let root = tmpdir("n_docs");
        write(&root, "functional/FR-023.md", FR_023);
        write(&root, "stakeholder/StR-005.md", STR_005);

        let load = load_repo(&root);

        assert_eq!(load.documents.len(), 2);
        let fr = load.documents.iter().find(|d| d.id == "FR-023").unwrap();
        assert_eq!(fr.body(), &parse_document(FR_023));
        assert_eq!(
            fr.uuid,
            Some(Uuid::parse_str("0190b6a0-0000-7000-8000-000000000023").unwrap())
        );
    }

    // bad root -> empty + one warning, no panic.
    #[trace("FR-024-AC-7")]
    #[test]
    fn missing_root_yields_empty_with_warning() {
        let load = load_repo(Path::new("/no/such/dir/quire-test"));
        assert!(load.documents.is_empty());
        assert!(matches!(
            load.diagnostics.as_slice(),
            [Diagnostic::SearchPathMissing { .. }]
        ));
    }

    #[test]
    fn file_root_yields_empty_with_warning() {
        let root = tmpdir("file_root");
        write(&root, "FR-001.md", FR_023);
        let load = load_repo(&root.join("FR-001.md"));
        assert!(load.documents.is_empty());
        assert!(matches!(
            load.diagnostics.as_slice(),
            [Diagnostic::SearchPathNotADirectory { .. }]
        ));
    }

    // one malformed (non-UTF8) file -> N-1 docs + 1 diagnostic.
    #[trace("FR-024-AC-2")]
    #[test]
    fn malformed_file_is_diagnosed_not_fatal() {
        let root = tmpdir("malformed");
        write(&root, "functional/FR-023.md", FR_023);
        fs::write(root.join("functional/bad.md"), [0xff, 0xfe, 0x00, 0x9f]).unwrap();

        let load = load_repo(&root);

        assert_eq!(load.documents.len(), 1);
        assert_eq!(load.documents[0].id, "FR-023");
        assert_eq!(
            load.diagnostics
                .iter()
                .filter(|d| matches!(d, Diagnostic::DocumentUnreadable { .. }))
                .count(),
            1
        );
    }

    // path-sorted, byte-identical across runs (NFR-006).
    #[trace("FR-024-AC-4")]
    #[test]
    fn output_is_path_sorted_and_deterministic() {
        let root = tmpdir("sorted");
        write(&root, "z/StR-005.md", STR_005);
        write(&root, "a/FR-023.md", FR_023);

        let first = load_repo(&root);
        let second = load_repo(&root);

        assert_eq!(first, second);
        let paths: Vec<_> = first.documents.iter().map(|d| d.path.clone()).collect();
        let mut sorted = paths.clone();
        sorted.sort();
        assert_eq!(paths, sorted);
    }

    // .gitignore honored by default; overridable.
    #[trace("FR-024-AC-3")]
    #[test]
    fn gitignore_honored_by_default_and_overridable() {
        let root = tmpdir("gitignore");
        write(&root, ".gitignore", "vendor/\n");
        write(&root, "functional/FR-023.md", FR_023);
        write(&root, "vendor/StR-005.md", STR_005);

        let default = load_repo(&root);
        assert_eq!(default.documents.len(), 1);
        assert_eq!(default.documents[0].id, "FR-023");

        let opts = WalkOptions {
            respect_ignore_files: false,
            ..WalkOptions::default()
        };
        let all = load_repo_with(&root, &opts);
        assert_eq!(all.documents.len(), 2);
    }

    // FR-024 walk semantics (CR-044): membership is decided by the presence of
    // a frontmatter block, never by filename. `tests.md` is the case that
    // motivated the change — it is the canonical filename for `TestMatrix`,
    // a fully registered archetype, and the old skip list made the engine
    // unable to load the canonical instance of a type its own module declares.
    #[trace("FR-024-AC-10")]
    // (CR-048: the CR-044 "produce no diagnostic"
    // assertion is inverted — a frontmatter-less file INSIDE the walked
    // root warns; files outside the root are simply never visited, #91).
    #[test]
    fn tc807_membership_is_type_driven_and_frontmatterless_warns() {
        let scope = tmpdir("membership");
        let root = scope.join("spec");
        write(&root, "tests.md", TM_001);
        // Untyped: frontmatter present, no `type:` key. Still a document —
        // only a *missing frontmatter block* excludes a file, and which types
        // are acceptable is validation's question, not the walk's. In a
        // sibling directory because one directory cannot hold two `tests.md`.
        write(&root, "module/tests.md", "---\nid: TM-002\n---\n# matrix\n");
        write(
            &root,
            "notes.md",
            "---\nid: N-1\ntype: Nonsense\n---\n# note\n",
        );
        // Repo-root strays live OUTSIDE the document root (CR-045): the walk
        // never visits them, so they produce nothing at all.
        write(&scope, "README.md", "# readme\n\nno frontmatter here.\n");
        write(&scope, "CHANGELOG.md", "# changelog\n");
        // A frontmatter-less file INSIDE the document root: almost certainly
        // an authoring mistake — a draft that never got its front block.
        write(&root, "draft.md", "# a draft\n\nno front block yet.\n");
        // A malformed block (complete fences, not a YAML mapping) is the
        // sharper flavor of the same finding.
        write(&root, "broken.md", "---\n- a\n- b\n---\n# broken\n");

        let load = load_repo(&root);

        // Exactly three documents, and no filename decided any of it: a typed
        // `tests.md` is in, an untyped `tests.md` is in, and an unregistered
        // type is in (triaged downstream by validation, not here). The
        // frontmatter-less files contribute nothing to the corpus.
        let ids: Vec<&str> = load.documents.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["TM-002", "N-1", "TM-001"]);

        // Each in-root frontmatter-less file warns EXACTLY once, naming its
        // path and carrying the right flavor (CR-048).
        let fm_warnings: Vec<(&PathBuf, bool)> = load
            .diagnostics
            .iter()
            .filter_map(|d| match d {
                Diagnostic::DocumentWithoutFrontmatter {
                    path, malformed, ..
                } => Some((path, *malformed)),
                _ => None,
            })
            .collect();
        assert_eq!(
            fm_warnings.len(),
            2,
            "expected one warning per in-root frontmatter-less file: {fm_warnings:?}"
        );
        assert!(fm_warnings
            .iter()
            .any(|(p, malformed)| p.ends_with("draft.md") && !malformed));
        assert!(fm_warnings
            .iter()
            .any(|(p, malformed)| p.ends_with("broken.md") && *malformed));

        // Files outside the document root are never visited: no diagnostic
        // of any kind mentions them (#91 makes them invisible, not CR-044).
        for name in ["README.md", "CHANGELOG.md"] {
            assert!(
                !load
                    .diagnostics
                    .iter()
                    .any(|d| format!("{d:?}").contains(name)),
                "{name} is outside the document root and should never be visited"
            );
        }
    }

    // id + uuid read from frontmatter; missing uuid -> diagnostic.
    #[trace("FR-024-AC-6")]
    #[test]
    fn identity_is_read_and_missing_uuid_diagnosed() {
        let root = tmpdir("identity");
        write(
            &root,
            "functional/FR-099.md",
            "---\nid: FR-099\ntype: FR\n---\n# No uuid\n",
        );

        let load = load_repo(&root);

        assert_eq!(load.documents.len(), 1);
        let d = &load.documents[0];
        assert_eq!(d.id, "FR-099");
        assert_eq!(d.uuid, None);
        assert!(load
            .diagnostics
            .iter()
            .any(|x| matches!(x, Diagnostic::MissingUuid { .. })));
    }

    // FR-024-AC-9 guard: result types are owned + Send (data-parallel safe).
    #[test]
    fn repo_load_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<RepoLoad>();
        assert_send_sync::<LoadedDocument>();
    }
}
