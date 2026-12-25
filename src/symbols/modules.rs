//! Carry the run state of `mod name;` declarations to the files they reach
//! (FR-051-AC-113).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ix_trace_rs::implements;

use super::{Run, SourceLanguage, Symbol, SymbolKind};

/// One `mod name;` declaration of a Rust file.
pub(crate) struct ModuleDeclaration {
    /// The inline modules of the file that hold it, outermost first.
    pub inline: Vec<String>,
    pub name: String,
    /// The value of its `#[path]` attribute.
    pub path: Option<String>,
    /// Whether what it declares runs, its enclosing items included.
    pub run: Run,
}

/// Restrict each test by the declarations that reach its file. A file several
/// declarations reach takes the least restrictive of them. `gated_roots` are the
/// files of the targets that need features (FR-051-AC-115).
#[implements("FR-051-AC-113")]
pub(super) fn apply(
    symbols: &mut [Symbol],
    files: &BTreeSet<&str>,
    declarations: &[(String, ModuleDeclaration)],
    gated_roots: &BTreeSet<String>,
) {
    // What each file is declared by, and what each file declares.
    let mut reached: BTreeMap<String, Vec<(&str, Run)>> = BTreeMap::new();
    let mut declares: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (file, declaration) in declarations {
        let Some(target) = target(file, declaration, files) else {
            continue;
        };
        declares.entry(file).or_default().push(target.clone());
        reached
            .entry(target)
            .or_default()
            .push((file, declaration.run));
    }
    // A state only grows, so each file is queued at most once per state.
    let mut states: BTreeMap<&str, Run> = BTreeMap::new();
    let mut queue: VecDeque<&str> = reached.keys().map(String::as_str).collect();
    for root in gated_roots {
        states.insert(root, Run::Gated);
        queue.extend(
            declares
                .get(root.as_str())
                .into_iter()
                .flatten()
                .map(String::as_str),
        );
    }
    while let Some(file) = queue.pop_front() {
        let Some(by) = reached.get(file) else {
            continue;
        };
        let state = by
            .iter()
            .map(|(from, run)| (*run).max(states.get(from).copied().unwrap_or_default()))
            .min()
            .unwrap_or_default();
        if state > states.get(file).copied().unwrap_or_default() {
            states.insert(file, state);
            queue.extend(declares.get(file).into_iter().flatten().map(String::as_str));
        }
    }
    for symbol in symbols {
        if symbol.language != SourceLanguage::Rust
            || !matches!(
                symbol.kind,
                SymbolKind::TestFunction | SymbolKind::Benchmark | SymbolKind::FuzzTarget
            )
        {
            continue;
        }
        match states.get(symbol.path.as_str()) {
            Some(Run::Never) => (symbol.ignored, symbol.gated) = (true, false),
            Some(Run::Gated) => symbol.gated = !symbol.ignored,
            Some(Run::Always) | None => {}
        }
    }
}

/// The walked file that `declaration`, written in `file`, declares.
fn target(file: &str, declaration: &ModuleDeclaration, files: &BTreeSet<&str>) -> Option<String> {
    let (directory, name) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = name.strip_suffix(".rs").unwrap_or(name);
    // A crate root keeps its modules beside it and any other file below its
    // own name; which one a file is shows in what exists.
    let below = (!matches!(stem, "mod" | "lib" | "main")).then(|| join(directory, stem));
    let bases = below.into_iter().chain([directory.to_string()]);
    let inline = |base: String| declaration.inline.iter().fold(base, |b, m| join(&b, m));
    if let Some(path) = &declaration.path {
        let found = if declaration.inline.is_empty() {
            join(directory, path)
        } else {
            join(&inline(bases.into_iter().next()?), path)
        };
        return files.contains(found.as_str()).then_some(found);
    }
    bases
        .flat_map(|base| {
            let base = join(&inline(base), &declaration.name);
            [format!("{base}.rs"), format!("{base}/mod.rs")]
        })
        .find(|candidate| files.contains(candidate.as_str()))
}

/// `directory/path` with `.` and `..` resolved.
fn join(directory: &str, path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in directory.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}
