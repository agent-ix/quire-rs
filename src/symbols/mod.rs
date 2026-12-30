//! Source-symbol extraction (FR-051).
//!
//! Given a source tree, return its symbols with **stable identities** and the
//! spans needed to bind them to spec trace ids. One extraction feeds three
//! consumers: the coverage rollup (FR-050), semantic review, and
//! knowledge-graph ingestion.
//!
//! Adapters work at **syntax level** — no build, no type resolution, no
//! dependency installation, and never any execution of the extracted code
//! (FR-051-CON-1, amended by PLAT-842). The Ada, Rust (PLAT-843), Python
//! (PLAT-868), TypeScript (PLAT-882), and C/C++ adapters all parse over a
//! tree-sitter syntax tree, through `quire-code-extraction` ->
//! `quire-code-parse` — CON-1's grammar-driven-parser clause now covers
//! every language the FR names. "Syntax level" is what the constraint
//! actually buys either way: no build, no type resolution, no execution —
//! not "no parser dependency," which the amended constraint no longer
//! claims.
//!
//! Identity is `(language, repo-relative path, qualified name, kind)` — never
//! line numbers, byte offsets, or formatting, so reformatting a file leaves
//! every id unchanged (FR-051-AC-2). The current line is carried as a
//! non-identity attribute, alongside the span the trace-tag binder reads.

pub mod call_marks;
pub mod lean_bindings;
pub(crate) mod lines;
#[cfg(all(
    test,
    any(
        feature = "rust-symbols",
        feature = "python-symbols",
        feature = "typescript-symbols",
        feature = "shell-symbols",
        feature = "c-symbols",
        feature = "cpp-symbols",
        feature = "ada-symbols",
        feature = "csharp-symbols",
        feature = "java-symbols",
        feature = "go-symbols"
    )
))]
mod many_siblings;
mod owners;
pub(crate) mod qsl;
pub(crate) mod steps;
// Gated by `python-symbols` (on by default; off under `wasm` — see that
// feature's own Cargo.toml comment): `quire-code-extraction` pulls in a
// tree-sitter grammar with a C build script that cannot cross-compile for
// `wasm32-unknown-unknown` here (PLAT-843, widened to Python by PLAT-868).
#[cfg(feature = "ada-symbols")]
pub mod ada;
#[cfg(feature = "c-symbols")]
pub mod c;
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
mod c_family;
#[cfg(feature = "cpp-symbols")]
pub mod cpp;
#[cfg(feature = "csharp-symbols")]
pub(crate) mod csharp;
#[cfg(feature = "csharp-symbols")]
mod csharp_branches;
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols",
    feature = "shell-symbols",
    feature = "c-symbols",
    feature = "cpp-symbols",
    feature = "ada-symbols",
    feature = "csharp-symbols",
    feature = "java-symbols",
    feature = "go-symbols"
))]
pub(crate) mod descent;
#[cfg(feature = "go-symbols")]
pub(crate) mod go;
#[cfg(feature = "java-symbols")]
pub(crate) mod java;
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
pub(crate) mod macro_marks;
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
mod macro_names;
#[cfg(feature = "rust-symbols")]
mod manifest;
mod modules;
#[cfg(feature = "python-symbols")]
pub mod python;
#[cfg(feature = "rust-symbols")]
mod rust_cfg;
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
pub(crate) mod unity_fixture;
// Gated by `rust-symbols` (on by default; off under `wasm` — see that
// feature's own Cargo.toml comment): `quire-code-extraction` pulls in a
// tree-sitter grammar with a C build script that cannot cross-compile for
// `wasm32-unknown-unknown` here (PLAT-843).
#[cfg(feature = "rust-symbols")]
pub mod rust;
// Gated by `shell-symbols` (on by default; off under `wasm`), the same shape as
// the other adapters: `tree-sitter-bash`'s C build script cannot cross-compile
// for `wasm32-unknown-unknown` here either (PLAT-362).
#[cfg(feature = "shell-symbols")]
pub mod shell;
pub mod shell_trace;
pub mod trace;
pub mod trace_search;
// Gated by `typescript-symbols` (on by default; off under `wasm` — see that
// feature's own Cargo.toml comment), the same shape as `rust-symbols` above:
// `tree-sitter-typescript`'s C build script cannot cross-compile for
// `wasm32-unknown-unknown` here either (PLAT-882).
#[cfg(feature = "typescript-symbols")]
pub mod typescript;

use std::path::Path;

use ix_trace_rs::implements;

use crate::corpus::{UnreadInput, UnreadReason};
use crate::traceability::{SourceLanguage, TraceMarkerSyntax};
use modules::ModuleDeclaration;

/// What a symbol is. `kind` is part of the identity: a `Container` named `Foo`
/// and a function named `Foo` in the same file are different symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SymbolKind {
    /// A plain function or method.
    Function,
    /// A function the language's test convention marks as a test.
    TestFunction,
    /// A container: Rust `struct`/`enum`/`trait`/`mod`, a Python class or
    /// module, a TypeScript class or module.
    Container,
    /// A benchmark: a function the language's benchmark convention registers
    /// as one — a Rust `#[bench]`, or a function named in a `criterion_group!`
    /// (CR-061). It is evidence a matrix row can be verified by, and it is not
    /// a container, so it binds trace ids.
    Benchmark,
    /// A fuzz target: the entry point of a `#![no_main]` fuzz-target file
    /// (CR-061). The macro invocation declares no `fn`, so this is the one
    /// symbol whose span is the whole file — see the Rust adapter.
    FuzzTarget,
    /// The whole-file entry point of a shell script (FR-051-AC-37, PLAT-362).
    /// Minted for every `.sh` file; it spans the file, is evidence like a fuzz
    /// target, and binds ids only where the binding stage finds its path under
    /// a declared `entry_paths` glob (AC-38).
    EntryPoint,
    /// A QSL declaration head or Lean theorem (FR-094). Neither evidence nor production code:
    /// it carries only `formalizes`, so it is a census candidate for nothing.
    Declaration,
}

impl SymbolKind {
    /// Stable machine-readable label (part of the identity).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::TestFunction => "test_function",
            Self::Container => "container",
            Self::Benchmark => "benchmark",
            Self::FuzzTarget => "fuzz_target",
            Self::EntryPoint => "entry_point",
            Self::Declaration => "declaration",
        }
    }

    /// True when a trace tag attached to this symbol **binds** (CR-061).
    ///
    /// The rule is not "test functions", it is **leaf evidence**. Two things
    /// are excluded and for two different reasons:
    ///
    /// - A [`Container`](Self::Container) would let a `mod tests` block inherit
    ///   every marker nested inside it (the original FR-051 reason).
    /// - A plain [`Function`](Self::Function) is production code, whose doc
    ///   comments routinely cite the acceptance criteria they implement.
    ///   Binding those would mass-manufacture backing out of prose.
    ///
    /// A bench and a fuzz target are neither: each is a leaf artifact that
    /// exists to verify something and runs in CI.
    pub fn binds_trace_ids(self) -> bool {
        matches!(
            self,
            Self::TestFunction | Self::Benchmark | Self::FuzzTarget | Self::EntryPoint
        )
    }

    /// Whether this symbol can carry an `implements` marker (FR-062).
    ///
    /// The exact complement of [`Self::binds_trace_ids`], and deliberately so.
    /// `verifies` says *"this test would fail if the behaviour broke"* and only
    /// evidence symbols may claim it; `implements` says *"this code is what the
    /// requirement is about"* and only production symbols may.
    ///
    /// Making them complements means the two relations cannot be confused by a
    /// mis-declared pattern: a marker on a test binds nothing as `implements`,
    /// and a marker on a production function binds nothing as `verifies`. That
    /// is the CR-061 separation enforced by symbol kind rather than by
    /// convention — widening `verifies` was the wrong fix, and so would be
    /// widening this.
    pub fn carries_implements(self) -> bool {
        matches!(self, Self::Function | Self::Container)
    }
}

/// An adapter-resolved outer attribute; offsets are not symbol identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAttribute {
    /// Verbatim complete attribute node, excluding comments and declaration.
    pub text: String,
    /// Actual 1-based source line of the attribute start.
    pub line: usize,
}

/// One extracted symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Syntax-node candidates owned by this declaration, in source order: the
    /// outer Rust attributes, the Python or TypeScript decorators attached to it,
    /// the callee calls of a TypeScript wrapper chain (FR-062), the macro marks
    /// above a C or C++ definition (FR-051-AC-91), or the C# attributes or Java
    /// annotations on it (FR-051-AC-97, FR-051-AC-101).
    pub attributes: Vec<SourceAttribute>,
    /// The structural trace syntax this declaration's position admits
    /// (FR-062): `python_decorator` for a Python `def` or `class`,
    /// `typescript_decorator` for a class or method, `typescript_wrapper` for a
    /// `const`/`let`/`var`-bound function, `c_macro` for a C or C++ definition,
    /// `csharp_attribute` for a C# declaration other than a namespace, `java_annotation` for a Java
    /// declaration, or `rust_attribute` for a native Rust test (FR-051-AC-116).
    /// `None` where the language declares no
    /// structural position (a TypeScript `function` declaration, a `describe` suite,
    /// the file's module container, a Rust production declaration).
    pub position: Option<TraceMarkerSyntax>,
    pub language: SourceLanguage,
    /// Repo-relative path, `/`-separated so identities are platform-stable.
    pub path: String,
    /// Qualified path within the file (`outer::inner::name`, `Class.method`,
    /// or a test registration's title).
    pub qualified_name: String,
    pub kind: SymbolKind,
    /// 1-based declaration line — a **non-identity** attribute.
    pub line: usize,
    /// 1-based UTF-8 byte column of the declaration's own start, as
    /// tree-sitter itself reports it (CR-187, FR-051-AC-23) — a
    /// **non-identity** attribute, like [`Self::line`].
    pub column: usize,
    /// 1-based first line of the attached annotation block (attributes,
    /// decorators, or leading comments). Equals `line` when nothing precedes.
    pub leading_line: usize,
    /// 1-based last line of the symbol's body.
    pub end_line: usize,
    /// Qualified name of the containing symbol, when nested.
    pub container: Option<String>,
    /// The comment nodes that a comment form may read. Shell stores its tag
    /// channel, C-family adapters the comments of the symbol span, and Rust,
    /// Python and TypeScript those of a test's annotation block.
    pub tag_comments: Vec<SourceAttribute>,
    /// The calls in the body of a TypeScript test that can be its marker
    /// (FR-051-AC-76), or those in a Go function that a `go_call` form can read, each in
    /// one line (FR-051-AC-107). Kept apart from [`Self::attributes`]: a call in a body
    /// is marker syntax only where a declared form reads it.
    pub body_calls: Vec<SourceAttribute>,
    /// The identity itself (FR-045 record-id convention): language, path,
    /// qualified name, kind.
    pub id: String,
    /// Whether a statically decidable language form marks this test-kind or
    /// suite-kind symbol ignored (CR-187, FR-051-AC-27) — inherited by every
    /// test or suite a skipped suite or class encloses, transitively. Each
    /// adapter resolves inheritance through its own scope stack at the
    /// declaration site, never by qualified name, because TypeScript titles
    /// need not be unique (FR-051-AC-21). `false` for a kind the forms never
    /// mark (`Function`, `Benchmark`, `FuzzTarget`).
    pub ignored: bool,
    /// Whether a form lets it run under some condition only (FR-051-AC-27).
    /// Never set beside `ignored`.
    pub gated: bool,
}

impl Symbol {
    /// The identity: language, path, qualified name, kind. Excludes
    /// every positional and formatting attribute (FR-051-AC-2).
    fn compute_id(
        language: SourceLanguage,
        path: &str,
        qualified_name: &str,
        kind: SymbolKind,
    ) -> String {
        stable_id(&[language.as_str(), path, qualified_name, kind.as_str()])
    }

    /// The source text attached to this symbol: its annotation block, its
    /// declaration, and its body. This is the span the trace-tag binder
    /// (FR-051 markers) matches against.
    pub fn attached_source<'s>(&self, source: &'s str) -> String {
        source
            .lines()
            .inspect(|_| steps::count(1))
            .skip(self.leading_line.saturating_sub(1))
            .take(self.end_line.saturating_sub(self.leading_line) + 1)
            .collect::<Vec<&'s str>>()
            .join("\n")
    }

    /// The bare, unqualified name: `qualified_name`'s segment after its last
    /// separator, or the whole string when it carries none.
    ///
    /// The separator is language-specific — Rust nests with `::`
    /// (`outer::inner::name`), Python and TypeScript with `.`
    /// (`Class.method`) — so this reads `self.language` rather than trying
    /// one separator and falling back to the other, which would silently
    /// mis-split a Rust path containing a literal `.` in, say, a
    /// `proptest!`-registered name. This is what a bare-name lookup
    /// ([`crate::symbols::trace_search::Query::SymbolName`]) matches against
    /// (FR-077-AC-4): the qualified name itself is a different, more
    /// specific identity a caller must ask for explicitly.
    pub fn bare_name(&self) -> &str {
        let separator = match self.language {
            SourceLanguage::Rust => "::",
            SourceLanguage::Python
            | SourceLanguage::Typescript
            | SourceLanguage::C
            | SourceLanguage::Cpp
            | SourceLanguage::Csharp
            | SourceLanguage::Java
            | SourceLanguage::Go
            | SourceLanguage::Ada => ".",
            // A shell function is named by its own name alone, and the name
            // may itself contain `.` (FR-051-AC-35).
            SourceLanguage::Shell => return self.qualified_name.as_str(),
            // A QSL declaration is named by its label alone (FR-094).
            SourceLanguage::Qsl => return self.qualified_name.as_str(),
            SourceLanguage::Lean => return self.qualified_name.as_str(),
        };
        match self.qualified_name.rsplit_once(separator) {
            Some((_, tail)) => tail,
            None => self.qualified_name.as_str(),
        }
    }
}

/// A call through a name in a Go file that no `go_call` form can read, because of an
/// argument or of the statement around it (FR-051-AC-108).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadCall {
    /// The name called, plain or dotted.
    pub callee: String,
    /// The first line of the argument or statement that cannot be read.
    pub cause: String,
    /// 1-based line of the statement.
    pub line: usize,
    /// The function or method around the call.
    pub function: Option<String>,
    /// Whether that function is a test, a benchmark or a fuzz target.
    pub is_in_test: bool,
}

/// One source file the extractor read, retained so downstream trace binding
/// can slice symbol spans without re-reading the tree. Every file the
/// extractor successfully parsed is recorded here, whether or not it
/// yielded any symbols — `find_mentions` (FR-077) walks this list
/// expecting exactly that, so a symbol-less file's citations are not
/// silently skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: String,
    pub language: SourceLanguage,
    pub source: String,
    /// Every `#` comment node of a shell script, in source order (FR-051-AC-41,
    /// AC-44). Empty for other languages.
    pub comments: Vec<SourceAttribute>,
    /// Curried calls of a TypeScript file that no wrapper chain attaches to a
    /// declarator, as the callee call of each (FR-062). The binder alone decides
    /// which of them a declared `typescript_wrapper` form names. In a Go file, the calls
    /// outside every function (FR-051-AC-108). Empty for other languages.
    pub unattached_calls: Vec<SourceAttribute>,
    /// The calls of a Go file that no `go_call` form can read (FR-051-AC-108). Empty for
    /// other languages.
    pub unread_calls: Vec<UnreadCall>,
    /// A `.native` file whose braces do not balance (FR-094-AC-16): it mints no
    /// symbol and binds no `formalizes` marker. `false` for other languages.
    pub unbalanced_braces: bool,
}

/// A per-file problem. Extraction degrades per file: one unreadable or
/// unparseable file never aborts the tree (FR-051-CON-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolDiagnostic {
    pub path: String,
    pub reason: String,
    /// `Warning` for findings that never change an exit code or refuse a
    /// result (FR-051-AC-31); `Error` for a file extraction could not read.
    pub severity: DiagnosticSeverity,
    /// Set when nothing at `path` is in the extraction because it could not be
    /// read (FR-051-AC-81).
    pub unread: Option<UnreadReason>,
}

/// Severity of a [`SymbolDiagnostic`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    /// A file or glob extraction could not honour.
    #[default]
    Error,
    /// Advisory: reported, never refuses and never changes an exit code.
    Warning,
}

/// This build has no symbol adapter for a language the tree holds source in
/// (FR-051-AC-29): its counts, answers and records would silently omit those
/// files.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "this build cannot extract symbols for: {}; the result would silently omit those files \
     (rebuild with the matching `rust-symbols` / `python-symbols` / `typescript-symbols` / `c-symbols` / `cpp-symbols` / `shell-symbols` / `ada-symbols` / `csharp-symbols` / `java-symbols` / `go-symbols` \
     Cargo feature)",
    languages.iter().map(|l| l.as_str()).collect::<Vec<_>>().join(", ")
)]
pub struct ExtractionUnavailable {
    /// The unavailable languages, sorted.
    pub languages: Vec<SourceLanguage>,
}

/// The result of extracting a tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SymbolExtraction {
    /// Symbols, ordered by `(path, line, qualified_name)` — deterministic
    /// regardless of walk order (NFR-006).
    pub symbols: Vec<Symbol>,
    /// Files that yielded symbols, ordered by path.
    pub files: Vec<SourceFile>,
    /// Per-file diagnostics, ordered by path.
    pub diagnostics: Vec<SymbolDiagnostic>,
    /// Regular Lean files surviving the scope's exclusions and ignores.
    pub lean_source_paths: std::collections::BTreeSet<String>,
    /// Source files a declared `source_exclude` glob removed from the walk, with the Go
    /// files that the `go` command ignores (FR-050-AC-24, FR-051-AC-110). A count, not a
    /// listing: what the operator needs is to notice that an over-broad glob subtracted
    /// real backing, which otherwise reads exactly like tests that were never written.
    pub excluded_source_files: usize,
    /// Supported-extension, non-hidden source entries a repository ignore file
    /// removed from the walk (FR-051-AC-55, FR-050-AC-69), those under an
    /// ignored directory included. Disjoint from `excluded_source_files`.
    pub ignored_source_files: usize,
    /// Languages with source in the tree that this build has no adapter for
    /// (FR-051-AC-29), sorted. Not a diagnostic and not a zero: a consumer
    /// that reads counts must refuse to when this is non-empty, because every
    /// number it would report omits those files.
    pub unavailable_languages: Vec<SourceLanguage>,
}

impl SymbolExtraction {
    /// The files and directories whose source is missing from this extraction,
    /// ordered by path.
    #[implements("FR-051-AC-81")]
    pub fn unread_sources(&self) -> Vec<UnreadInput> {
        let mut out: Vec<UnreadInput> = self
            .diagnostics
            .iter()
            .filter_map(|diagnostic| {
                Some(UnreadInput {
                    path: diagnostic.path.clone(),
                    repo: None,
                    reason: diagnostic.unread?,
                    message: diagnostic.reason.clone(),
                })
            })
            .collect();
        out.sort();
        out
    }

    /// The retained source of `path`, if the file was read.
    pub fn source_of(&self, path: &str) -> Option<&str> {
        self.files
            .binary_search_by(|file| file.path.as_str().cmp(path))
            .ok()
            .map(|index| self.files[index].source.as_str())
    }
}

/// A symbol as an adapter produces it, before identity and path are attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawSymbol {
    pub attributes: Vec<SourceAttribute>,
    pub position: Option<TraceMarkerSyntax>,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub line: usize,
    pub column: usize,
    pub leading_line: usize,
    pub end_line: usize,
    pub container: Option<String>,
    pub tag_comments: Vec<SourceAttribute>,
    pub body_calls: Vec<SourceAttribute>,
    pub run: Run,
}

/// Whether a test runs, as far as its source says (FR-051-AC-27). Ordered
/// from least to most restrictive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Run {
    /// No form restricts it.
    #[default]
    Always,
    /// It runs under some condition only.
    Gated,
    /// It never runs.
    Never,
}

/// The language an extension binds to, or `None` for a file the extractor
/// ignores. A `.h` is C here; [`extract_file`] can read it as C++ instead
/// (FR-051-AC-71). QSL covers `.native` and `.qsl`. JavaScript is read by the
/// TypeScript adapter and has its language.
#[implements(
    "FR-051-AC-52",
    "FR-051-AC-58",
    "FR-051-AC-60",
    "FR-051-AC-94",
    "FR-051-AC-96",
    "FR-051-AC-100",
    "FR-051-AC-105"
)]
pub fn language_of(path: &Path) -> Option<SourceLanguage> {
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => Some(SourceLanguage::Rust),
        Some("py") => Some(SourceLanguage::Python),
        Some("ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs") => {
            Some(SourceLanguage::Typescript)
        }
        Some("c") | Some("h") => Some(SourceLanguage::C),
        Some("cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx") => Some(SourceLanguage::Cpp),
        // Only `.sh` (FR-051-AC-34): not `.bash`, and not an extension-less
        // file with a `#!` line.
        Some("sh") => Some(SourceLanguage::Shell),
        Some("native" | "qsl") => Some(SourceLanguage::Qsl),
        Some("lean") => Some(SourceLanguage::Lean),
        Some("ads" | "adb") => Some(SourceLanguage::Ada),
        Some("cs") => Some(SourceLanguage::Csharp),
        Some("java") => Some(SourceLanguage::Java),
        Some("go") => Some(SourceLanguage::Go),
        _ => None,
    }
}

/// The extensions that hold plain JavaScript.
const JAVASCRIPT: [&str; 4] = ["js", "jsx", "mjs", "cjs"];

/// The longest line of JavaScript that a person is taken to have written, in
/// bytes. A bundler writes a whole library on one line, and spans are whole
/// lines, so each symbol of such a file would hold the text of all the others.
const LONGEST_WRITTEN_LINE: usize = 50_000;

fn is_javascript(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| JAVASCRIPT.contains(&extension))
}

/// Whether the file at `path` can hold JSX. The TypeScript grammar does not
/// read JSX, and the TSX grammar does not read the cast `<T>value`, which is no
/// JavaScript.
#[cfg(feature = "typescript-symbols")]
#[implements("FR-051-AC-94")]
pub(crate) fn holds_jsx(path: &Path) -> bool {
    is_javascript(path) || path.extension().is_some_and(|extension| extension == "tsx")
}

/// Why the file is taken to be generated JavaScript, which is not read.
#[implements("FR-051-AC-95")]
fn generated_javascript(path: &Path, source: &str) -> Option<&'static str> {
    if !is_javascript(path) {
        return None;
    }
    if path
        .file_stem()
        .is_some_and(|stem| Path::new(stem).extension().is_some_and(|e| e == "min"))
    {
        return Some("is minified JavaScript");
    }
    source
        .lines()
        .any(|line| line.len() > LONGEST_WRITTEN_LINE)
        .then_some("has a line longer than 50,000 bytes and is taken to be generated")
}

/// Whether the `go` command ignores the Go file at `relative` by a folder or by its
/// name: `vendor`, `testdata` or a leading `_`.
#[implements("FR-051-AC-110")]
pub(crate) fn is_ignored_go(relative: &str) -> bool {
    language_of(Path::new(relative)) == Some(SourceLanguage::Go)
        && relative
            .split('/')
            .any(|part| matches!(part, "vendor" | "testdata") || part.starts_with('_'))
}

/// Count the entries under a pruned template tree whose name carries a
/// supported source extension, so the prune is visible in
/// `excluded_source_files`. Symlinks count by name and are never followed.
fn count_source_entries(dir: &Path) -> usize {
    ignore::WalkBuilder::new(dir)
        .standard_filters(false)
        .follow_links(false)
        .build()
        .flatten()
        .filter(|e| !e.file_type().is_some_and(|t| t.is_dir()) && language_of(e.path()).is_some())
        .count()
}

/// The document roots rule 1 prunes, in both forms the walk can meet them: the
/// path as stated (a symlink standing at the document root is the root as it
/// resolves) and its canonical target (the real directory, wherever a case
/// -insensitive or symlinked spelling reaches it). A symlink under any other
/// name that merely points at the root is not the root and is judged by the
/// symlink rule.
struct DocumentRoots {
    stated: Vec<std::path::PathBuf>,
    canonical: Vec<std::path::PathBuf>,
}

/// One non-directory entry the source walk met.
struct WalkedEntry {
    path: std::path::PathBuf,
    relative: String,
    symlink: bool,
    regular_file: bool,
}

/// Walk `root` under rules 1 and 2 of FR-051's Source walk, and rule 3 when
/// `honour_ignores`. Only the code root's own `.gitignore` / `.ignore` files
/// apply: ancestor, user-global and `.git/info/exclude` sources are off, so the
/// result never depends on where the tree sits or on the machine. Links are
/// never followed. Source files under pruned template trees are tallied into
/// `template_files` when it is given.
fn walk_entries(
    root: &Path,
    document_roots: std::sync::Arc<DocumentRoots>,
    honour_ignores: bool,
    template_files: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
) -> (Vec<WalkedEntry>, Vec<ignore::Error>) {
    let mut walk = ignore::WalkBuilder::new(root);
    walk.standard_filters(false)
        .hidden(true)
        .follow_links(false);
    if honour_ignores {
        walk.ignore(true).git_ignore(true).require_git(false);
    }
    walk.filter_entry(move |entry| {
        let file_type = entry.file_type();
        let is_dir = file_type.is_some_and(|t| t.is_dir());
        // A symlinked document root is pruned like the directory it names; any
        // other symlink is not a subtree and is judged by the later rules.
        if !is_dir && !file_type.is_some_and(|t| t.is_symlink()) {
            return true;
        }
        let path = entry.path();
        // A cookiecutter template tree (`{{cookiecutter.repo_name}}/`) is
        // generated-project scaffolding. Its placeholder FR ids collide with
        // the repo's real ids, so tags inside it must never bind.
        if is_dir && entry.depth() > 0 && crate::corpus::walk::is_template_dir(entry.file_name()) {
            if let Some(counter) = &template_files {
                counter.fetch_add(
                    count_source_entries(path),
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            return false;
        }
        // A symlink is the document root only where the root is stated; a
        // directory is compared by canonical path so the exclusion holds on a
        // case-insensitive filesystem and for a symlinked `spec/` (CR-056).
        if !is_dir {
            return !document_roots.stated.iter().any(|ex| ex == path);
        }
        let canonical = std::fs::canonicalize(path);
        let candidate: &Path = canonical.as_deref().unwrap_or(path);
        !document_roots.canonical.iter().any(|ex| ex == candidate)
    });
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for result in walk.build() {
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        let Some(file_type) = entry.file_type().filter(|t| !t.is_dir()) else {
            continue;
        };
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap_or(path);
        entries.push(WalkedEntry {
            relative: normalize_path(rel),
            path: path.to_path_buf(),
            symlink: file_type.is_symlink(),
            regular_file: file_type.is_file(),
        });
    }
    (entries, errors)
}

/// One diagnostic for each directory that the source walk could not list
/// (FR-051-AC-80): what it holds is not in the extraction.
#[implements("FR-051-AC-80")]
fn unlisted_directories(
    root: &Path,
    errors: &[ignore::Error],
    globs: &crate::corpus::declared_tables::ExcludeSet,
) -> Vec<SymbolDiagnostic> {
    let mut out: Vec<SymbolDiagnostic> = errors
        .iter()
        // What is not there holds nothing: a missing root or a directory that
        // went away during the walk is not one that cannot be listed.
        .filter(|error| {
            use std::io::ErrorKind::{NotADirectory, NotFound};
            !error
                .io_error()
                .is_some_and(|e| matches!(e.kind(), NotFound | NotADirectory))
        })
        .filter_map(|error| {
            let path = crate::corpus::walk::walk_error_path(error).unwrap_or(root);
            let relative = normalize_path(path.strip_prefix(root).unwrap_or(path));
            (!globs.matches_directory(&relative, "~")).then(|| SymbolDiagnostic {
                reason: format!(
                    "unreadable-directory: {} cannot be listed, so the source below it is not \
                     read: {}",
                    if relative.is_empty() {
                        "the root"
                    } else {
                        &relative
                    },
                    error
                        .io_error()
                        .map_or_else(|| error.to_string(), ToString::to_string),
                ),
                path: relative,
                severity: DiagnosticSeverity::Error,
                unread: Some(UnreadReason::UnreadableDirectory),
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.path, &a.reason).cmp(&(&b.path, &b.reason)));
    out
}

/// Extract every symbol under `root`, applying the FR-051 Source walk rules:
/// only ignore files at or under `root` apply, and symlinks are reported, not
/// followed. `root` is the identity base: emitted paths are relative to it.
pub fn extract_tree(root: &Path) -> SymbolExtraction {
    extract_tree_excluding(root, &[])
}

/// Like [`extract_tree`], but subtrees named in `exclude` (root-relative
/// directory paths) are never entered. Coverage passes the document root
/// here: documents are not source, so the code walk must not descend into
/// `spec/` (FR-050 two-roots, CR-045).
pub fn extract_tree_excluding(root: &Path, exclude: &[&Path]) -> SymbolExtraction {
    extract_tree_scoped(root, exclude, &[])
}

/// Like [`extract_tree_excluding`], but additionally skips files matching a
/// declared `traceability.source_exclude` glob (FR-050-AC-22, CR-085).
///
/// Two filters, deliberately different in kind:
///
/// * `exclude_dirs` is the caller's **non-configurable** argument — the document
///   root. No manifest key and no flag names it (FR-050 CR-045), and it prunes
///   whole subtrees before they are walked.
/// * `exclude_globs` is **module-declared data** naming fixture trees that hold
///   no traceable source. It can only subtract, and it is applied per file
///   *after* `language_of`, never as a directory prune: `tests/fixtures/**` does
///   not match the directory `tests/fixtures` itself, so glob-based
///   `filter_entry` pruning would be unreliable in exactly the case it is for.
pub fn extract_tree_scoped(
    root: &Path,
    exclude_dirs: &[&Path],
    exclude_globs: &[String],
) -> SymbolExtraction {
    let exclude = exclude_dirs;
    let mut glob_diagnostics: Vec<SymbolDiagnostic> = Vec::new();
    // Compiled once, outside the walk, for the CR-060 reason `ExcludeSet` was
    // given its own type: this is asked about every source file in the repo.
    //
    // This is a `pub` entry point taking `&[String]`, so nothing guarantees
    // the globs went through `TraceabilityModel::validate`. A list that does
    // not compile is refused **as one unit** (FR-050-AC-25, #215): no glob
    // applies — never a partial subset — and a diagnostic names the pattern.
    let globs = match crate::corpus::declared_tables::ExcludeSet::compile(exclude_globs) {
        Ok(globs) => globs,
        Err(reason) => {
            let pattern = exclude_globs
                .iter()
                .find(|p| globset::Glob::new(p).is_err())
                .map(String::as_str)
                .unwrap_or_default();
            glob_diagnostics.push(SymbolDiagnostic {
                path: pattern.to_string(),
                reason: format!("source_exclude not applied — {reason}"),
                severity: DiagnosticSeverity::Error,
                unread: None,
            });
            crate::corpus::declared_tables::ExcludeSet::default()
        }
    };
    let mut excluded_source_files = 0usize;
    // Canonicalized, because an exclusion stated as a path must hold wherever
    // the caller's `is_dir()` check held (CR-056): on a case-insensitive
    // filesystem an exact path `==` never matches `Spec`, and a symlinked
    // `spec/` resolves to its target on one side only.
    let stated: Vec<std::path::PathBuf> = exclude.iter().map(|e| root.join(e)).collect();
    let excluded = std::sync::Arc::new(DocumentRoots {
        canonical: stated
            .iter()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
            .collect(),
        stated,
    });
    // Two walks under the same rules 1-2: one without repository ignore files
    // sees what rule 3 removes, so the removal is counted rather than silent
    // (FR-051-AC-55). Template-tree files are tallied once, on that walk.
    let pruned_template_files = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (unignored, _) = walk_entries(
        root,
        std::sync::Arc::clone(&excluded),
        false,
        Some(std::sync::Arc::clone(&pruned_template_files)),
    );
    // An ignored directory is not entered, so only this walk's errors count.
    let (surviving, errors) = walk_entries(root, excluded, true, None);
    glob_diagnostics.extend(unlisted_directories(root, &errors, &globs));
    let kept: std::collections::BTreeSet<&str> =
        surviving.iter().map(|e| e.relative.as_str()).collect();
    let ignored_source_files = unignored
        .iter()
        .filter(|e| !kept.contains(e.relative.as_str()) && language_of(&e.path).is_some())
        .count();

    let mut pending: Vec<(String, Pending)> = Vec::new();
    for entry in surviving {
        let language = language_of(&entry.path);
        if is_ignored_go(&entry.relative) || (!globs.is_empty() && globs.matches(&entry.relative)) {
            if language.is_some() {
                excluded_source_files += 1;
            }
            continue;
        }
        if entry.symlink {
            pending.push((entry.relative, Pending::Symlink));
        } else if let (Some(language), true) = (language, entry.regular_file) {
            pending.push((entry.relative, Pending::Source(language, entry.path)));
        } else if entry.regular_file && entry.path.ends_with("Cargo.toml") {
            pending.push((entry.relative, Pending::Manifest(entry.path)));
        }
    }
    excluded_source_files += pruned_template_files.load(std::sync::atomic::Ordering::Relaxed);
    let out = SymbolExtraction {
        excluded_source_files,
        ignored_source_files,
        // A refused glob list is reported ahead of any per-file diagnostic:
        // it is about the declaration, not about a file the walk touched.
        diagnostics: glob_diagnostics,
        ..SymbolExtraction::default()
    };
    read_pending(pending, out)
}

/// What the walk decided about one surviving path.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pending {
    /// A regular source file to read.
    Source(SourceLanguage, std::path::PathBuf),
    /// A symlink: reported, never followed or read (FR-051-AC-54).
    Symlink,
    /// A `Cargo.toml`, read for the targets that need features.
    Manifest(std::path::PathBuf),
}

/// Read the surviving paths into `out` in path order, so the symbols,
/// files and per-file diagnostics never depend on the order the walk, or the
/// filesystem, listed them in (FR-051-AC-57).
#[implements("FR-051-AC-58")]
fn read_pending(
    mut pending: Vec<(String, Pending)>,
    mut out: SymbolExtraction,
) -> SymbolExtraction {
    pending.sort();
    let mut declarations = Vec::new();
    #[cfg_attr(not(feature = "rust-symbols"), allow(unused_mut))]
    let mut gated_roots = std::collections::BTreeSet::new();
    for (rel, entry) in pending {
        match entry {
            #[cfg(feature = "rust-symbols")]
            Pending::Manifest(abs) => gated_roots.extend(manifest::gated_roots(&rel, &abs)),
            #[cfg(not(feature = "rust-symbols"))]
            Pending::Manifest(_) => {}
            Pending::Symlink => out.diagnostics.push(SymbolDiagnostic {
                reason: format!(
                    "symlink-not-followed: {rel} is a symbolic link; it is not followed and \
                     yields no symbols"
                ),
                path: rel,
                severity: DiagnosticSeverity::Warning,
                unread: None,
            }),
            Pending::Source(SourceLanguage::Lean, _) => {
                out.lean_source_paths.insert(rel);
            }
            Pending::Source(language, abs) => match std::fs::read_to_string(&abs) {
                Ok(source) => {
                    let modules = out.extend_with_file(&rel, language, source);
                    declarations.extend(modules.into_iter().map(|module| (rel.clone(), module)));
                }
                Err(e) => out.diagnostics.push(SymbolDiagnostic {
                    path: rel,
                    reason: format!("unreadable: {e}"),
                    severity: DiagnosticSeverity::Error,
                    unread: Some(UnreadReason::Unreadable),
                }),
            },
        }
    }
    let files = out.files.iter().map(|file| file.path.as_str()).collect();
    modules::apply(&mut out.symbols, &files, &declarations, &gated_roots);
    out
}

/// Extract one in-memory file — the unit-testable entry point, and what
/// [`extract_tree`] calls per file.
#[implements("FR-051-AC-47")]
pub fn extract_file(path: &str, language: SourceLanguage, source: &str) -> SymbolExtraction {
    let mut out = SymbolExtraction::default();
    out.extend_with_file(path, language, source.to_string());
    out
}

impl SymbolExtraction {
    /// Refuse to proceed when this build could not read a language the tree
    /// holds (FR-051-AC-29). Every consumer that turns the extraction into
    /// counts, answers or records calls this first.
    pub fn require_available(&self) -> Result<(), ExtractionUnavailable> {
        if self.unavailable_languages.is_empty() {
            Ok(())
        } else {
            Err(ExtractionUnavailable {
                languages: self.unavailable_languages.clone(),
            })
        }
    }

    #[cfg(any(
        not(feature = "rust-symbols"),
        not(feature = "python-symbols"),
        not(feature = "typescript-symbols"),
        not(feature = "shell-symbols"),
        not(feature = "c-symbols"),
        not(feature = "cpp-symbols"),
        not(feature = "ada-symbols"),
        not(feature = "csharp-symbols"),
        not(feature = "java-symbols"),
        not(feature = "go-symbols")
    ))]
    fn record_unavailable(&mut self, language: SourceLanguage) {
        if !self.unavailable_languages.contains(&language) {
            self.unavailable_languages.push(language);
            self.unavailable_languages.sort();
        }
    }

    #[implements(
        "FR-051-AC-29",
        "FR-051-AC-58",
        "FR-051-AC-59",
        "FR-051-AC-60",
        "FR-051-AC-61",
        "FR-051-AC-71",
        "FR-051-AC-81",
        "FR-051-AC-95"
    )]
    fn extend_with_file(
        &mut self,
        path: &str,
        language: SourceLanguage,
        source: String,
    ) -> Vec<ModuleDeclaration> {
        if let Some(cause) = generated_javascript(Path::new(path), &source) {
            self.diagnostics.push(SymbolDiagnostic {
                path: path.to_string(),
                reason: format!("source-kind-not-read: {path} {cause}; it yields no symbol"),
                severity: DiagnosticSeverity::Warning,
                unread: Some(UnreadReason::SourceKindNotRead),
            });
            return Vec::new();
        }
        // FR-051-AC-29: a build without the language's adapter cannot measure
        // the file. That is a fact about the binary, not about this file, so
        // it is recorded once per language — never as a per-file diagnostic
        // (AC-9's channel) and never as a silent zero.
        // Explicit type (PLAT-882): under `--features wasm` every adapter's
        // `Ok`-returning arm below is `#[cfg]`d out, so nothing left in the
        // match constrains `Vec<RawSymbol>`'s type.
        //
        // FR-051-AC-29: a `#[cfg(not(..))]` arm is a build without that
        // language's adapter. That is a fact about the binary, not about this
        // file, so it is recorded once per language — never as a per-file
        // diagnostic (AC-9's channel) and never as a silent zero.
        #[cfg_attr(not(feature = "shell-symbols"), allow(unused_mut))]
        let mut file_comments: Vec<SourceAttribute> = Vec::new();
        #[cfg_attr(
            not(any(feature = "typescript-symbols", feature = "go-symbols")),
            allow(unused_mut)
        )]
        let mut unattached_calls: Vec<SourceAttribute> = Vec::new();
        #[cfg_attr(not(feature = "go-symbols"), allow(unused_mut))]
        let mut unread_calls: Vec<UnreadCall> = Vec::new();
        #[cfg_attr(
            not(any(
                feature = "c-symbols",
                feature = "cpp-symbols",
                feature = "csharp-symbols"
            )),
            allow(unused_mut)
        )]
        let mut unread: Vec<(usize, &str, String)> = Vec::new();
        // A `.h` can turn out to be C++ (FR-051-AC-71).
        #[cfg_attr(not(feature = "c-symbols"), allow(unused_mut))]
        let mut language = language;
        let mut unbalanced_braces = false;
        #[cfg_attr(not(feature = "rust-symbols"), allow(unused_mut))]
        let mut modules = Vec::new();
        let parsed: Option<Result<Vec<RawSymbol>, String>> = match language {
            SourceLanguage::Qsl => {
                let scanned = qsl::scan(&source);
                if let Some(line) = scanned.unbalanced_at {
                    unbalanced_braces = true;
                    self.diagnostics.push(SymbolDiagnostic {
                        path: path.to_string(),
                        reason: format!(
                            "qsl-unbalanced-braces: {path}:{line} braces do not balance; the \
                             file yields no symbol and binds no formalizes marker"
                        ),
                        severity: DiagnosticSeverity::Warning,
                        unread: None,
                    });
                }
                Some(Ok(scanned.symbols))
            }
            #[cfg(feature = "rust-symbols")]
            SourceLanguage::Rust => {
                Some(rust::parse_with_modules(&source).map(|(symbols, found)| {
                    modules = found;
                    symbols
                }))
            }
            #[cfg(not(feature = "rust-symbols"))]
            SourceLanguage::Rust => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "python-symbols")]
            SourceLanguage::Python => Some(python::parse(path, &source)),
            #[cfg(not(feature = "python-symbols"))]
            SourceLanguage::Python => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "typescript-symbols")]
            SourceLanguage::Typescript => {
                Some(typescript::parse_with_calls(path, &source).map(|parsed| {
                    unattached_calls = parsed.unattached_calls;
                    parsed.symbols
                }))
            }
            #[cfg(not(feature = "typescript-symbols"))]
            SourceLanguage::Typescript => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "shell-symbols")]
            SourceLanguage::Shell => Some(shell::parse(&source).map(|parsed| {
                file_comments = parsed.comments;
                parsed.symbols
            })),
            #[cfg(not(feature = "shell-symbols"))]
            SourceLanguage::Shell => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "c-symbols")]
            SourceLanguage::C => {
                let (read_as, parsed) = c::parse_file(path, &source);
                language = read_as;
                Some(parsed.map(|parsed| {
                    unread = parsed.unread;
                    parsed.symbols
                }))
            }
            #[cfg(not(feature = "c-symbols"))]
            SourceLanguage::C => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "cpp-symbols")]
            SourceLanguage::Cpp => Some(cpp::parse_file(&source).map(|parsed| {
                unread = parsed.unread;
                parsed.symbols
            })),
            #[cfg(not(feature = "cpp-symbols"))]
            SourceLanguage::Cpp => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "ada-symbols")]
            SourceLanguage::Ada => Some(ada::parse(&source)),
            #[cfg(not(feature = "ada-symbols"))]
            SourceLanguage::Ada => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "csharp-symbols")]
            SourceLanguage::Csharp => Some(csharp::parse(&source).map(|parsed| {
                unread = parsed.unread;
                parsed.symbols
            })),
            #[cfg(not(feature = "csharp-symbols"))]
            SourceLanguage::Csharp => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "java-symbols")]
            SourceLanguage::Java => Some(java::parse(&source)),
            #[cfg(not(feature = "java-symbols"))]
            SourceLanguage::Java => {
                self.record_unavailable(language);
                None
            }
            #[cfg(feature = "go-symbols")]
            SourceLanguage::Go => Some(go::parse(path, &source).map(|parsed| {
                unattached_calls = parsed.outside_calls;
                unread_calls = parsed.unread_calls;
                parsed.symbols
            })),
            #[cfg(not(feature = "go-symbols"))]
            SourceLanguage::Go => {
                self.record_unavailable(language);
                None
            }
            SourceLanguage::Lean => {
                self.lean_source_paths.insert(path.to_string());
                None
            }
        };
        let Some(parsed) = parsed else {
            return Vec::new();
        };
        let raw = match parsed {
            Ok(raw) => raw,
            Err(reason) => {
                self.diagnostics.push(SymbolDiagnostic {
                    path: path.to_string(),
                    reason,
                    severity: DiagnosticSeverity::Error,
                    unread: Some(UnreadReason::Unparseable),
                });
                return Vec::new();
            }
        };
        // FR-051-AC-67, AC-69: the rest of the file is read, so this is a warning.
        self.diagnostics.extend(
            unread
                .into_iter()
                .map(|(line, reason, text)| SymbolDiagnostic {
                    path: path.to_string(),
                    reason: format!("{reason}: {path}:{line} {text}"),
                    severity: DiagnosticSeverity::Warning,
                    unread: None,
                }),
        );
        let mut file_symbols: Vec<Symbol> = Vec::with_capacity(raw.len());
        for r in raw {
            file_symbols.push(Symbol {
                attributes: r.attributes,
                position: r.position,
                language,
                path: path.to_string(),
                id: Symbol::compute_id(language, path, &r.qualified_name, r.kind),
                qualified_name: r.qualified_name,
                kind: r.kind,
                line: r.line,
                column: r.column,
                leading_line: r.leading_line,
                end_line: r.end_line,
                container: r.container,
                tag_comments: r.tag_comments,
                body_calls: r.body_calls,
                ignored: r.run == Run::Never,
                gated: r.run == Run::Gated,
            });
        }
        self.diagnostics
            .extend(id_collision_diagnostics(path, &file_symbols));
        self.symbols.extend(file_symbols);
        self.symbols.sort_by(|a, b| {
            (&a.path, a.line, &a.qualified_name).cmp(&(&b.path, b.line, &b.qualified_name))
        });
        self.files.push(SourceFile {
            path: path.to_string(),
            language,
            source,
            comments: file_comments,
            unattached_calls,
            unread_calls,
            unbalanced_braces,
        });
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        modules
    }
}

/// FR-051-AC-31: one diagnostic per group of two or more symbols in a file
/// that share an id, naming every declaration's line and outer attributes.
/// Identity is left alone: the ids stay identical, and the collision is
/// reported rather than silently collapsed (CR-206, PLAT-877). Typical cause:
/// two `#[cfg]`-gated variants of one Rust item.
/// Go allows several `init` functions in a file, and nothing can name one.
#[implements("FR-051-AC-31", "FR-051-AC-105")]
fn id_collision_diagnostics(path: &str, symbols: &[Symbol]) -> Vec<SymbolDiagnostic> {
    let mut groups: std::collections::BTreeMap<&str, Vec<&Symbol>> = Default::default();
    for s in symbols {
        groups.entry(s.id.as_str()).or_default().push(s);
    }
    let mut out: Vec<SymbolDiagnostic> = groups
        .into_values()
        .filter(|g| g.len() > 1 && !is_go_init(g[0]))
        .map(|mut g| {
            g.sort_by_key(|s| (s.line, s.column));
            let decls = g
                .iter()
                .map(|s| {
                    // Only the conditions that explain a shared id, one line each.
                    let attrs = s
                        .attributes
                        .iter()
                        .filter(|a| is_cfg_attribute(&a.text))
                        .map(|a| a.text.split_whitespace().collect::<Vec<_>>().join(" "))
                        .collect::<Vec<_>>()
                        .join(" ");
                    if attrs.is_empty() {
                        format!("{path}:{}", s.line)
                    } else {
                        format!("{path}:{} [{attrs}]", s.line)
                    }
                })
                .collect::<Vec<_>>()
                .join(" and ");
            SymbolDiagnostic {
                path: path.to_string(),
                severity: DiagnosticSeverity::Warning,
                unread: None,
                reason: format!(
                    "symbol-id-collision: {} declarations of {} `{}` share one symbol id: {decls}",
                    g.len(),
                    g[0].kind.as_str(),
                    g[0].qualified_name
                ),
            }
        })
        .collect();
    out.sort_by(|a, b| a.reason.cmp(&b.reason));
    out
}

fn is_go_init(symbol: &Symbol) -> bool {
    symbol.language == SourceLanguage::Go
        && symbol.kind == SymbolKind::Function
        && symbol.qualified_name == "init"
}

/// True for a `#[cfg(...)]` / `#[cfg_attr(...)]` outer attribute.
fn is_cfg_attribute(text: &str) -> bool {
    let t = text.trim_start();
    let Some(inner) = t.strip_prefix("#[").or_else(|| t.strip_prefix("#![")) else {
        return false;
    };
    let name: String = inner
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    name == "cfg" || name == "cfg_attr"
}

/// `/`-separated relative path, so identities do not vary by platform.
fn normalize_path(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

/// Record id from its identity parts: the JSON array of the parts, so the id
/// is the identity itself, readable and injective, with nothing derived from it.
pub(crate) fn stable_id(parts: &[&str]) -> String {
    serde_json::to_string(parts).expect("string slices serialize")
}

/// Shared adapter helper (PLAT-897): the 1-based first line of `node`'s
/// leading annotation block — the contiguous run of preceding sibling nodes
/// `is_annotation` accepts, stopping at the first sibling it rejects, the
/// first blank-line gap, or a sibling that is itself **trailing** on the
/// line real code (not another annotation sibling) ends on.
///
/// The trailing stop exists because of a property of tree-sitter, not of
/// any one language: a *trailing* comment (`x = 1  // note`) is emitted as
/// its own sibling node, indistinguishable by `.kind()` alone from a
/// comment that starts its own line — so a walk that only checks
/// `is_annotation` reaches a comment that belongs to the *previous*
/// statement, silently pulling whatever it says into the span `trace.rs`'s
/// binder reads from the *next* declaration. `rust.rs`, `python.rs` and
/// `typescript.rs` each derived this same rule independently (`rust.rs`
/// had not yet, until this ticket — see its own module docs); one
/// implementation here, called by all three, so a fourth adapter inherits
/// it instead of rediscovering it (PLAT-897, closing PLAT-868 PR #479
/// review finding F4/F4(b) and PLAT-882 PR #481's own parallel finding).
///
/// **The candidate being tested for trailing is walked back to the nearest
/// *non*-annotation sibling before the row comparison, rather than only
/// checking the one sibling immediately before it.** Two (or more)
/// annotation-kind siblings can share one physical line — `fn a() {}  /* x
/// */ // y\nfn b() {}` is valid in every one of these three languages — and
/// checking only the immediate predecessor misses this: `// y`'s own
/// predecessor is `/* x */`, an annotation, so a one-hop check would accept
/// `// y` as `b`'s leading annotation without ever comparing it to `fn a()
/// {}`, the real code both are trailing on (PLAT-897 PR #485 review F1,
/// caught measuring TypeScript's own production pipeline: `const q = 1; /*
/// x */ // y\nfunction b() {}` regressed `b.leading_line` from `2` on
/// `main` to `1`). Walking back past every annotation sibling first makes
/// the comparison correct regardless of how many annotation-kind siblings
/// sit on the trailing line, and — unlike comparing to the *immediate*
/// predecessor — never needs to special-case comparing two annotation
/// siblings to each other, so it is immune to whichever grammar's comment
/// node does or does not fold its trailing newline into `end_position()`
/// (PLAT-897 PR #485 review F3: only `tree-sitter-rust`'s `doc_comment`
/// child node — `///`/`//!` — does; a plain `//` `line_comment` does not,
/// contrary to this function's own first-pass claim).
///
/// Purely structural — `Node` positions and siblings only, never
/// source text or a trace form — matching this subsystem's own seam:
/// language (and now cross-language) adapters answer structural questions;
/// `trace.rs` alone knows what a trace form looks like.
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
fn leading_span(
    place: descent::Place<'_, '_>,
    is_annotation: fn(quire_code_extraction::tree_sitter::Node) -> bool,
) -> usize {
    let before = place.before();
    // The nearest real code, past every annotation-kind sibling — see this
    // function's own doc for why a one-hop check against only the immediate
    // predecessor is wrong when two annotation siblings share one line.
    let code = before.iter().rposition(|sibling| !is_annotation(*sibling));
    let mut boundary_row = place.node().start_position().row;
    for annotation in before[code.map_or(0, |at| at + 1)..].iter().rev() {
        let (start, end) = (annotation.start_position(), annotation.end_position());
        // A blank line between this annotation and the block already
        // collected breaks the run.
        if boundary_row.saturating_sub(end.row) > 1
            || code.is_some_and(|at| start.row == before[at].end_position().row)
        {
            break;
        }
        boundary_row = start.row;
    }
    boundary_row + 1
}

/// A marker candidate (FR-051-AC-76): the source from byte `from`, on 1-based
/// `line`, to the end of `node`, with every comment below `node` blanked, so a
/// comment between the arguments of a marker is no argument (AC-77). Lines and
/// byte offsets are kept.
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
#[implements("FR-051-AC-76", "FR-051-AC-77")]
fn marker_text(
    source: &str,
    from: usize,
    line: usize,
    node: quire_code_extraction::tree_sitter::Node,
) -> SourceAttribute {
    let end = node.end_byte();
    let mut text = String::new();
    let mut copied = from;
    descent::descend(node, (), |place, ()| {
        let comment = place.node();
        if !comment.kind().ends_with("comment") {
            return descent::Below::All(());
        }
        text.push_str(source.get(copied..comment.start_byte()).unwrap_or_default());
        let blanked = source.get(comment.byte_range()).unwrap_or_default();
        text.extend(blanked.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }));
        copied = comment.end_byte();
        descent::Below::Nothing
    });
    text.push_str(source.get(copied..end).unwrap_or_default());
    SourceAttribute { text, line }
}

/// [`marker_text`] of one whole node.
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
fn marker_node(source: &str, node: quire_code_extraction::tree_sitter::Node) -> SourceAttribute {
    let line = node.start_position().row + 1;
    marker_text(source, node.start_byte(), line, node)
}

/// A comment of an annotation block, for the forms that declare a comment as
/// their marker (FR-051-AC-78).
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
fn comment_node(source: &str, node: quire_code_extraction::tree_sitter::Node) -> SourceAttribute {
    SourceAttribute {
        text: source
            .get(node.byte_range())
            .unwrap_or_default()
            .trim_end()
            .to_owned(),
        line: node.start_position().row + 1,
    }
}

/// The comments among the siblings `before` a declaration that stand in its
/// annotation block, which starts on `leading_line`, in source order.
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
fn annotation_comments(
    source: &str,
    before: &[quire_code_extraction::tree_sitter::Node],
    leading_line: usize,
) -> Vec<SourceAttribute> {
    // The walk stops at code, so a comment is read for one declaration and a
    // long line is not walked again for each declaration on it (AC-75).
    let mut comments: Vec<SourceAttribute> = before
        .iter()
        .rev()
        .take_while(|node| {
            node.start_position().row + 1 >= leading_line
                && (node.kind().ends_with("comment")
                    || matches!(node.kind(), "attribute_item" | "decorator"))
        })
        .filter(|node| node.kind().ends_with("comment"))
        .map(|node| comment_node(source, *node))
        .collect();
    comments.reverse();
    comments
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    fn fixture_root() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("symbols")
    }

    #[trace("FR-050-AC-17")]
    // the code walk never enters an excluded subtree —
    // coverage passes the document root so documents are not scanned as
    // source — and an empty exclusion list is exactly extract_tree (CR-045).
    #[test]
    fn tc809_excluded_subtree_is_never_entered() {
        let all = extract_tree(&fixture_root());
        let without_rust = extract_tree_excluding(&fixture_root(), &[Path::new("rust")]);
        assert!(all.symbols.iter().any(|s| s.path.starts_with("rust/")));
        assert!(
            without_rust
                .symbols
                .iter()
                .all(|s| !s.path.starts_with("rust/")),
            "excluded subtree leaked into the extraction"
        );
        assert!(without_rust
            .symbols
            .iter()
            .any(|s| s.path.starts_with("python/")));

        let empty_exclude = extract_tree_excluding(&fixture_root(), &[]);
        assert_eq!(all.symbols, empty_exclude.symbols);
        assert_eq!(all.diagnostics, empty_exclude.diagnostics);
    }

    // FR-051-AC-29: an adapter this build lacks is recorded as an unavailable
    // language — no symbols, no per-file diagnostic. Under the default
    // features every adapter is present, so the converse is asserted. `make
    // check-no-adapters` runs the `tc206` tests with every adapter off, which
    // is the only configuration where the first arm executes.
    #[trace("FR-051-AC-29")]
    /// FR-051-AC-57: the read stage orders its input itself. Every permutation
    /// of one listing yields the same extraction, diagnostics included.
    #[trace("FR-051-AC-57")]
    #[test]
    fn read_order_never_depends_on_listing_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let colliding = "#[cfg(unix)]\nfn go() {}\n#[cfg(not(unix))]\nfn go() {}\n";
        for name in ["a.rs", "b.rs", "c.rs"] {
            std::fs::write(dir.path().join(name), colliding).expect("write");
        }
        let listing = |order: &[usize]| -> Vec<(String, Pending)> {
            let entries = ["c.rs", "a.rs", "b.rs", "b_link", "a_link"];
            order
                .iter()
                .map(|&i| {
                    let name = entries[i];
                    let pending = if name.ends_with("_link") {
                        Pending::Symlink
                    } else {
                        Pending::Source(SourceLanguage::Rust, dir.path().join(name))
                    };
                    (name.to_string(), pending)
                })
                .collect()
        };
        let reference = read_pending(listing(&[0, 1, 2, 3, 4]), SymbolExtraction::default());
        let paths: Vec<&str> = reference
            .diagnostics
            .iter()
            .map(|d| d.path.as_str())
            .collect();
        assert_eq!(paths, ["a.rs", "a_link", "b.rs", "b_link", "c.rs"]);
        for order in [[4, 3, 2, 1, 0], [2, 4, 0, 3, 1], [1, 0, 3, 2, 4]] {
            assert_eq!(
                read_pending(listing(&order), SymbolExtraction::default()),
                reference,
                "{order:?}"
            );
        }
    }

    #[test]
    fn tc2060_missing_adapter_is_unavailable_not_a_diagnostic() {
        let out = extract_file("src/lib.rs", SourceLanguage::Rust, "fn a() {}\n");
        let report = crate::symbol_table::build(&out, None);
        if cfg!(feature = "rust-symbols") {
            assert!(out.unavailable_languages.is_empty());
            assert!(!out.symbols.is_empty());
            assert!(report.unavailable_languages.is_empty());
        } else {
            assert_eq!(out.unavailable_languages, vec![SourceLanguage::Rust]);
            assert!(out.symbols.is_empty() && out.diagnostics.is_empty());
            assert_eq!(report.unavailable_languages, vec!["rust".to_string()]);
            // Only the language the tree holds is named, once.
            let mut again = out.clone();
            again.extend_with_file("src/b.rs", SourceLanguage::Rust, String::new());
            assert_eq!(again.unavailable_languages, vec![SourceLanguage::Rust]);
        }
        // A tree with no file in an unavailable language is unaffected.
        assert!(SymbolExtraction::default().require_available().is_ok());
    }

    // FR-051-AC-31: same-id declarations are reported, naming both, and the
    // ids stay as they were.
    #[cfg(feature = "rust-symbols")]
    #[trace("FR-051-AC-31")]
    #[test]
    fn tc2082_rust_cfg_gated_duplicates_are_reported() {
        let src = "#[cfg(feature = \"pg18\")]\nfn rec() { go(); }\n\n#[cfg(not(feature = \"pg18\"))]\nfn rec() {}\n\nfn other() {}\n";
        let out = extract_file("src/a.rs", SourceLanguage::Rust, src);
        assert_eq!(out.symbols.len(), 3);
        assert_eq!(out.symbols[0].id, out.symbols[1].id);
        assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
        let d = &out.diagnostics[0];
        assert_eq!(d.path, "src/a.rs");
        for want in [
            "symbol-id-collision",
            "`rec`",
            "src/a.rs:2 [#[cfg(feature = \"pg18\")]]",
            "src/a.rs:5 [#[cfg(not(feature = \"pg18\"))]]",
        ] {
            assert!(d.reason.contains(want), "{want} missing: {}", d.reason);
        }
        // The message names the kind; the finding is advisory and refuses nothing.
        assert!(d.reason.contains("function `rec`"), "{}", d.reason);
        assert_eq!(d.severity, DiagnosticSeverity::Warning);
        assert!(out.require_available().is_ok());
        let report = crate::symbol_table::build(&out, None);
        assert_eq!(report.diagnostics[0].severity, DiagnosticSeverity::Warning);
        // Only cfg conditions are listed, normalized to one line.
        let multi = "#[cfg(\n    unix\n)]\n#[inline]\nfn g() {}\n#[cfg(windows)]\nfn g() {}\n";
        let out = extract_file("src/b.rs", SourceLanguage::Rust, multi);
        let r = &out.diagnostics[0].reason;
        assert!(r.contains("src/b.rs:5 [#[cfg( unix )]]"), "{r}");
        assert!(!r.contains("inline") && !r.contains('\n'), "{r}");
        // Control: distinct names report nothing.
        let ok = extract_file("src/a.rs", SourceLanguage::Rust, "fn a() {}\nfn b() {}\n");
        assert!(ok.diagnostics.is_empty());
    }

    #[cfg(feature = "python-symbols")]
    #[trace("FR-051-AC-31")]
    #[test]
    fn tc2082_python_redefinition_is_reported() {
        let src = "if X:\n    def f():\n        pass\nelse:\n    def f():\n        pass\n";
        let out = extract_file("a.py", SourceLanguage::Python, src);
        assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
        assert!(out.diagnostics[0].reason.contains("a.py:2 and a.py:5"));
        let ok = extract_file(
            "a.py",
            SourceLanguage::Python,
            "def f():\n    pass\ndef g():\n    pass\n",
        );
        assert!(ok.diagnostics.is_empty());
    }

    #[cfg(feature = "typescript-symbols")]
    #[trace("FR-051-AC-31")]
    #[test]
    fn tc2082_typescript_duplicate_title_is_reported() {
        let src = "it('same', () => {});\nit('same', () => {});\nit('other', () => {});\n";
        let out = extract_file("a.test.ts", SourceLanguage::Typescript, src);
        assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
        assert!(out.diagnostics[0]
            .reason
            .contains("a.test.ts:1 and a.test.ts:2"));
    }

    fn unavailable_rust() -> SymbolExtraction {
        SymbolExtraction {
            unavailable_languages: vec![SourceLanguage::Rust],
            ..SymbolExtraction::default()
        }
    }

    #[trace("FR-077-AC-7")]
    #[test]
    fn tc2062_search_refuses_an_unavailable_language() {
        use crate::symbols::trace_search::{search, Query};
        let extraction = unavailable_rust();
        let graph = crate::symbols::trace::bind(&extraction, &Default::default());
        let err = search(&graph, &extraction, &Query::Id("FR-1".to_string())).unwrap_err();
        assert_eq!(
            err,
            crate::symbols::trace_search::SearchError::ExtractionUnavailable(
                ExtractionUnavailable {
                    languages: vec![SourceLanguage::Rust]
                }
            )
        );
        assert!(err.to_string().contains("rust"));
        let capable = SymbolExtraction::default();
        let graph = crate::symbols::trace::bind(&capable, &Default::default());
        assert!(search(&graph, &capable, &Query::Id("FR-1".to_string())).is_ok());
    }

    #[trace("FR-051-AC-30")]
    #[test]
    fn tc2064_graph_records_refuse_an_unavailable_language() {
        use crate::symbols::trace::{bind, graph_records, SymbolRecordInput};
        let input = SymbolRecordInput {
            project_id: "p".into(),
            document_id: "d".into(),
            artifact_id: None,
            org: "o".into(),
            repo_name: "r".into(),
        };
        let extraction = unavailable_rust();
        let graph = bind(&extraction, &Default::default());
        let err = graph_records(&extraction, &graph, &input).unwrap_err();
        assert_eq!(err.languages, vec![SourceLanguage::Rust]);
        let capable = SymbolExtraction::default();
        let graph = bind(&capable, &Default::default());
        assert!(graph_records(&capable, &graph, &input).is_ok());
    }

    // Regression (PLAT-1290): a cookiecutter template tree under the root
    // contributes no symbols, while sibling real source still does.
    #[test]
    fn cookiecutter_template_tree_is_never_walked() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let tpl = dir.join("templates/mod/{{cookiecutter.repo_name}}/tests");
        std::fs::create_dir_all(&tpl).unwrap();
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        let body = "def test_x():\n    pass\n";
        std::fs::write(tpl.join("test_t.py"), body).unwrap();
        std::fs::write(dir.join("tests/test_real.py"), body).unwrap();

        let out = extract_tree(&dir);
        assert!(out.symbols.iter().any(|s| s.path == "tests/test_real.py"));
        // A scope that IS a template root is still walked (only descendants prune).
        let rooted = extract_tree(&dir.join("templates/mod/{{cookiecutter.repo_name}}"));
        assert!(rooted.symbols.iter().any(|s| s.path == "tests/test_t.py"));
        assert!(
            out.symbols.iter().all(|s| !s.path.contains("cookiecutter")),
            "template tree leaked into the source walk"
        );
        assert_eq!(
            out.excluded_source_files, 1,
            "the pruned template file is counted"
        );
        assert_eq!(rooted.excluded_source_files, 0);
    }

    #[trace("FR-050-AC-22")]
    // a declared `source_exclude` glob removes the matching
    // file's symbols, a non-matching one changes nothing, and the key can only
    // subtract: it cannot un-exclude the document root (CR-085).
    #[test]
    fn tc944_declared_globs_subtract_from_the_source_walk() {
        let all = extract_tree(&fixture_root());
        assert!(
            all.symbols.iter().any(|s| s.path.starts_with("rust/")),
            "fixture premise: the tree holds rust symbols",
        );

        // A matching glob removes exactly those files.
        let filtered = extract_tree_scoped(&fixture_root(), &[], &["rust/**".to_string()]);
        assert!(
            filtered
                .symbols
                .iter()
                .all(|s| !s.path.starts_with("rust/")),
            "a declared glob did not remove its files",
        );
        assert!(filtered
            .symbols
            .iter()
            .any(|s| s.path.starts_with("python/")));

        // A non-matching glob changes nothing at all — byte-identity for every
        // repository that declares one and is not affected by it.
        let untouched = extract_tree_scoped(&fixture_root(), &[], &["no/such/path/**".to_string()]);
        assert_eq!(all.symbols, untouched.symbols);
        assert_eq!(all.diagnostics, untouched.diagnostics);

        // An empty glob list is exactly `extract_tree_excluding`.
        let empty = extract_tree_scoped(&fixture_root(), &[], &[]);
        assert_eq!(all.symbols, empty.symbols);

        // Anchoring: `globset` anchors at the start unless the pattern opens
        // with `**/`, so a fixture glob cannot reach a same-named directory
        // nested under source. This is why `tests/fixtures/**` is safe to
        // declare ecosystem-wide and `tests/**` would not be.
        let nested = extract_tree_scoped(&fixture_root(), &[], &["fixtures/rust/**".to_string()]);
        assert_eq!(
            all.symbols, nested.symbols,
            "a start-anchored glob must not match a nested directory of the same name",
        );
    }

    #[trace("FR-050-AC-24")]
    // the walk counts what a declared glob subtracts. A
    // matching glob's removals are counted, a non-matching or empty glob list
    // counts zero — the count is what makes an over-broad glob observable
    // instead of indistinguishable from tests that were never written (#215).
    #[test]
    fn tc952_excluded_source_files_are_counted() {
        let all = extract_tree(&fixture_root());
        assert_eq!(
            all.excluded_source_files, 0,
            "no globs means nothing was excluded"
        );

        let filtered = extract_tree_scoped(&fixture_root(), &[], &["rust/**".to_string()]);
        let removed = all
            .files
            .iter()
            .filter(|f| f.path.starts_with("rust/"))
            .count();
        assert!(removed > 0, "fixture premise: the glob removes files");
        assert_eq!(
            filtered.excluded_source_files, removed,
            "every file the glob removed is counted, and nothing else",
        );

        let untouched = extract_tree_scoped(&fixture_root(), &[], &["no/such/path/**".to_string()]);
        assert_eq!(
            untouched.excluded_source_files, 0,
            "a non-matching glob excludes nothing"
        );
    }

    #[trace("FR-050-AC-25")]
    // an invalid glob errors loudly instead of partially
    // filtering. `ExcludeSet::compile` used to drop what did not compile and
    // apply the rest — so a caller bypassing `TraceabilityModel::validate` got
    // silent partial filtering. Now the whole list is refused as one unit: no
    // glob applies, and a diagnostic names the pattern (#215).
    #[test]
    fn tc954_an_invalid_glob_is_loud_and_never_partially_filters() {
        let all = extract_tree(&fixture_root());
        let globs = vec!["rust/**".to_string(), "fixtures/[**".to_string()];
        let out = extract_tree_scoped(&fixture_root(), &[], &globs);

        assert!(
            out.symbols.iter().any(|s| s.path.starts_with("rust/")),
            "the valid glob must NOT apply once the list is refused — partial \
             filtering is the defect",
        );
        assert_eq!(all.symbols, out.symbols, "no glob filtering at all");
        assert_eq!(out.excluded_source_files, 0, "nothing was excluded");
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.path == "fixtures/[**" && d.reason.contains("source_exclude")),
            "the diagnostic must name the pattern that does not compile: {:?}",
            out.diagnostics,
        );
    }

    #[trace("FR-050-AC-22", "FR-050-AC-17")]
    // the key can only subtract. Declaring `spec/**` as a
    // source glob cannot un-exclude the document root, because the two filters
    // are different in kind: the root is the caller's non-configurable argument
    // (CR-045) and the globs are a second filter applied after it.
    // (Re-idded from a duplicate TC-944 by CR-087 — one test-case id names one
    // source symbol.)
    #[test]
    fn tc949_source_globs_cannot_un_exclude_the_document_root() {
        // `TempDir` rather than a hand-rolled `std::env::temp_dir()` path
        // (#215): the manual pattern's cleanup line is unreachable on any
        // assertion failure, so every red run leaked the tree.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("spec")).expect("mkdir");
        std::fs::write(root.join("spec/doc.rs"), "fn in_spec() {}\n").expect("write");
        std::fs::write(root.join("lib.rs"), "fn in_source() {}\n").expect("write");

        let out = extract_tree_scoped(root, &[Path::new("spec")], &["spec/**".to_string()]);
        assert!(
            out.symbols.iter().all(|s| !s.path.starts_with("spec/")),
            "declaring the document root as a source glob must not admit it",
        );
        assert!(
            out.symbols.iter().any(|s| s.path == "lib.rs"),
            "and must not remove real source: {:?}",
            out.symbols,
        );
    }

    #[trace("FR-050-AC-17")]
    // the exclusion must hold wherever the (CR-056)
    // caller's `is_dir()` check held. On a case-insensitive filesystem
    // `<scope>/Spec` satisfies `scope.join("spec").is_dir()` while an exact
    // path `==` never matches it — so `quire coverage` on macOS/APFS excluded
    // nothing and ingested every spec document a second time as source. The
    // assertion is conditional on the filesystem actually being
    // case-insensitive, since on ext4 the two directories are simply distinct.
    #[test]
    fn tc809_exclusion_survives_a_case_insensitive_filesystem() {
        let root = std::env::temp_dir().join(format!(
            "quire-sym-case-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Spec")).expect("mkdir");
        std::fs::write(root.join("Spec/doc.rs"), "fn in_spec() {}\n").expect("write");
        std::fs::write(root.join("lib.rs"), "fn in_source() {}\n").expect("write");

        // Does this filesystem resolve `spec` to the `Spec` we created?
        let case_insensitive = root.join("spec").is_dir();

        let out = extract_tree_excluding(&root, &[Path::new("spec")]);
        let saw_spec = out.symbols.iter().any(|s| s.path.starts_with("Spec/"));
        if case_insensitive {
            assert!(
                !saw_spec,
                "a case-insensitive filesystem accepted `spec` as the directory, \
                 so excluding `spec` must exclude it: {:?}",
                out.symbols
            );
        }
        // Either way the rest of the tree is still extracted.
        assert!(out.symbols.iter().any(|s| s.path == "lib.rs"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[trace("FR-050-AC-17")]
    // and a symlinked document root is excluded (CR-056)
    // by what it resolves to, not by the name the caller happened to use.
    #[cfg(unix)]
    #[test]
    fn tc809_exclusion_follows_a_symlinked_root() {
        let root = std::env::temp_dir().join(format!(
            "quire-sym-link-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("real_spec")).expect("mkdir");
        std::fs::write(root.join("real_spec/doc.rs"), "fn in_spec() {}\n").expect("write");
        std::fs::write(root.join("lib.rs"), "fn in_source() {}\n").expect("write");
        std::os::unix::fs::symlink(root.join("real_spec"), root.join("spec")).expect("symlink");

        let out = extract_tree_excluding(&root, &[Path::new("spec")]);
        assert!(
            !out.symbols.iter().any(|s| s.path.starts_with("real_spec/")),
            "the symlink target is the excluded subtree: {:?}",
            out.symbols
        );
        assert!(out.symbols.iter().any(|s| s.path == "lib.rs"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[trace("FR-051-AC-1")]
    // each adapter extracts functions, test functions,
    // and containers from a fixture tree, and every symbol carries language,
    // repo-relative path, qualified path, kind, and a line attribute.
    #[test]
    fn tc741_adapters_extract_symbols_with_attributes() {
        let out = extract_tree(&fixture_root());
        assert!(
            out.diagnostics.iter().all(|d| d.path.contains("broken")),
            "only the deliberately broken fixture may diagnose: {:?}",
            out.diagnostics
        );

        for (path, language) in [
            ("rust/lib.rs", SourceLanguage::Rust),
            ("python/service.py", SourceLanguage::Python),
            ("typescript/service.ts", SourceLanguage::Typescript),
        ] {
            let file_symbols: Vec<&Symbol> =
                out.symbols.iter().filter(|s| s.path == path).collect();
            assert!(!file_symbols.is_empty(), "no symbols for {path}");
            assert!(file_symbols.iter().all(|s| s.language == language));
            assert!(file_symbols.iter().all(|s| !s.qualified_name.is_empty()));
            assert!(file_symbols.iter().all(|s| s.line >= 1));
            assert!(file_symbols.iter().all(|s| !s.id.is_empty()));
            for kind in [
                SymbolKind::Function,
                SymbolKind::TestFunction,
                SymbolKind::Container,
            ] {
                assert!(
                    file_symbols.iter().any(|s| s.kind == kind),
                    "{path} has no {kind:?} symbol: {:?}",
                    file_symbols
                        .iter()
                        .map(|s| (&s.qualified_name, s.kind))
                        .collect::<Vec<_>>()
                );
            }
        }

        // Ordering is deterministic and by (path, line).
        let keys: Vec<(&str, usize)> = out
            .symbols
            .iter()
            .map(|s| (s.path.as_str(), s.line))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
    }

    #[trace("FR-051-AC-2")]
    // reformatting changes no id; renaming changes only
    // the renamed symbol's id.
    #[test]
    fn tc742_identity_survives_reformatting() {
        let src = "fn alpha() {\n    let x = 1;\n}\n\nstruct Holder {\n    a: u8,\n}\n";
        let base = extract_file("src/lib.rs", SourceLanguage::Rust, src);

        // Reformat: blank lines, indentation, and every line number shift.
        let reformatted =
            "\n\n// a comment\nfn alpha()\n{\n        let x = 1;\n}\n\n\n\nstruct Holder {\n\n    a: u8,\n}\n";
        let after = extract_file("src/lib.rs", SourceLanguage::Rust, reformatted);
        let ids = |e: &SymbolExtraction| {
            let mut v: Vec<(String, String)> = e
                .symbols
                .iter()
                .map(|s| (s.qualified_name.clone(), s.id.clone()))
                .collect();
            v.sort();
            v
        };
        assert_eq!(ids(&base), ids(&after), "ids must survive reformatting");
        // …while the line attribute did move.
        let line_of = |e: &SymbolExtraction, name: &str| {
            e.symbols
                .iter()
                .find(|s| s.qualified_name == name)
                .unwrap()
                .line
        };
        assert_ne!(line_of(&base, "alpha"), line_of(&after, "alpha"));

        // Renaming one symbol changes only that id.
        let renamed = extract_file(
            "src/lib.rs",
            SourceLanguage::Rust,
            "fn beta() {\n    let x = 1;\n}\n\nstruct Holder {\n    a: u8,\n}\n",
        );
        let id_of = |e: &SymbolExtraction, name: &str| {
            e.symbols
                .iter()
                .find(|s| s.qualified_name == name)
                .map(|s| s.id.clone())
        };
        assert_eq!(id_of(&base, "Holder"), id_of(&renamed, "Holder"));
        assert!(id_of(&renamed, "alpha").is_none());
        assert_ne!(id_of(&base, "alpha"), id_of(&renamed, "beta"));
    }

    #[trace("FR-051-AC-3")]
    // each language's test convention classifies test
    // symbols; sibling non-test symbols stay plain functions.
    #[test]
    fn tc743_test_classification_per_language() {
        let out = extract_tree(&fixture_root());
        let kind_of = |name: &str| {
            out.symbols
                .iter()
                .find(|s| s.qualified_name == name)
                .unwrap_or_else(|| panic!("no symbol {name}"))
                .kind
        };

        // Rust: `#[test]`-family attributes.
        assert_eq!(kind_of("tests::tc741_extracts"), SymbolKind::TestFunction);
        assert_eq!(kind_of("tests::helper"), SymbolKind::Function);
        assert_eq!(kind_of("parse_config"), SymbolKind::Function);

        // Python: `test_`-prefixed functions and test-class methods.
        assert_eq!(kind_of("test_parses_config"), SymbolKind::TestFunction);
        assert_eq!(
            kind_of("TestService.test_rejects_empty"),
            SymbolKind::TestFunction
        );
        assert_eq!(kind_of("TestService.make_fixture"), SymbolKind::Function);
        assert_eq!(kind_of("parse_config"), SymbolKind::Function);

        // TypeScript: `test(...)` / `it(...)` registrations, titled.
        assert_eq!(kind_of("parses the config"), SymbolKind::TestFunction);
        assert_eq!(kind_of("rejects an empty config"), SymbolKind::TestFunction);
        assert_eq!(kind_of("parseConfig"), SymbolKind::Function);
    }

    #[trace("FR-051-AC-18")]
    // every widened registration form — curried, (CR-090)
    // parametrised, multi-modifier, wrapped, whitespace-separated, awaited —
    // reaches `extract_tree` as a test symbol named by its title, in
    // declaration order, with the span and container any other registration
    // gets. CR-084 verified the scanner only through the crate-private
    // `parse()`; this is the same grammar on the path every consumer uses.
    #[test]
    fn tc958_widened_registrations_reach_extract_tree() {
        let out = extract_tree(&fixture_root());
        let file = "typescript/registration.test.ts";
        let tests: Vec<&Symbol> = out
            .symbols
            .iter()
            .filter(|s| s.path == file && s.kind == SymbolKind::TestFunction)
            .collect();
        let titles: Vec<&str> = tests.iter().map(|s| s.qualified_name.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "the ordinary form registers",
                "a curried condition with a wrapped title registers",
                "a parametrised case registers %i",
                "a multi-modifier chain registers",
                "a plain call wrapped for width registers",
                "whitespace before the argument list registers",
                "whitespace between curried groups registers",
                "whitespace before the dot registers too",
                "an awaited registration registers",
            ],
            "every widened form must yield exactly one test symbol, in order",
        );
        for symbol in &tests {
            assert_eq!(symbol.language, SourceLanguage::Typescript);
            // A registration's container is its enclosing SUITE where it has
            // one, and the module otherwise (CR-119). It was the module in
            // every case until `describe(…)` registered a symbol to be
            // enclosed by; the titles are unchanged, because a suite parents
            // its members without naming them.
            let expected = if symbol.qualified_name == "an awaited registration registers" {
                "typescript/registration.test"
            } else {
                "registration forms"
            };
            assert_eq!(
                symbol.container.as_deref(),
                Some(expected),
                "a registration's container is its suite, or the module: {symbol:?}",
            );
            assert!(
                symbol.leading_line <= symbol.line && symbol.line <= symbol.end_line,
                "span attributes must bracket the declaration: {symbol:?}",
            );
            assert!(!symbol.id.is_empty());
        }
        // The rest of the file still extracts around them.
        assert!(out
            .symbols
            .iter()
            .any(|s| s.path == file && s.qualified_name == "currentVersion"));
        assert!(out
            .symbols
            .iter()
            .any(|s| s.path == file && s.qualified_name == "Harness.ready"));
    }

    #[trace("FR-051-AC-18")]
    // the negative shapes in the same fixture register (CR-090)
    // nothing through `extract_tree`: a variable title, a registration with
    // no callback argument, and an identifier merely starting with `it`. A
    // wrong symbol name is worse than none, so absence — not some fallback
    // — is the pinned outcome.
    //
    // PLAT-882: a whitespace-split modifier chain (`it .skip(...)`) is no
    // longer one of these — it now registers, because real TypeScript reads
    // it identically to `it.skip(...)` and the AST does too (see
    // `tc958_widened_registrations_reach_extract_tree` and
    // `src/symbols/typescript.rs`'s own docs).
    #[test]
    fn tc960_non_registrations_stay_out_of_extract_tree() {
        let out = extract_tree(&fixture_root());
        assert!(
            out.diagnostics
                .iter()
                .all(|d| !d.path.contains("registration")),
            "the fixture must parse cleanly: {:?}",
            out.diagnostics,
        );
        for absent in [
            "a variable is never a title",
            "no callback argument means no test body",
            "an identifier merely starting with it",
            "iterate",
        ] {
            assert!(
                out.symbols.iter().all(|s| s.qualified_name != absent),
                "`{absent}` must not become a symbol",
            );
        }
    }

    #[trace("FR-051-AC-9")]
    // an unparseable file yields a per-file (CON-2)
    // diagnostic while the rest of the tree extracts normally.
    #[test]
    fn tc749_unparseable_file_degrades_per_file() {
        let out = extract_tree(&fixture_root());
        let broken: Vec<&SymbolDiagnostic> = out
            .diagnostics
            .iter()
            .filter(|d| d.path.contains("broken"))
            .collect();
        assert_eq!(broken.len(), 1, "diagnostics: {:?}", out.diagnostics);
        assert!(!broken[0].reason.is_empty());
        // The broken file contributes no symbols…
        assert!(out.symbols.iter().all(|s| !s.path.contains("broken")));
        // …and its siblings extract normally.
        assert!(out.symbols.iter().any(|s| s.path == "rust/lib.rs"));
    }
}
