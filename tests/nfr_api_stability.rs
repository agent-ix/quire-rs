// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;

fn rust_sources(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        for entry in std::fs::read_dir(path)
            .expect("read source directory")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn source_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// `source` without its line comments.
fn without_comments(source: &str) -> String {
    source
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_identifier(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn is_non_exhaustive(lines: &[&str], item_line: usize) -> bool {
    for line in lines[..item_line].iter().rev() {
        let line = line.trim();
        if line == "#[non_exhaustive]" {
            return true;
        }
        if line.is_empty() || line.starts_with("#[") || line.starts_with("///") {
            continue;
        }
        break;
    }
    false
}

/// The names `lib` re-exports, from `pub use a::B;` and `pub use a::{B, C};`.
fn reexported_names(lib: &str) -> Vec<String> {
    without_comments(lib)
        .split(';')
        .filter_map(|statement| {
            statement
                .split_once("pub use ")
                .map(|(_, path)| path.to_owned())
        })
        .flat_map(|path| {
            let names = match path.split_once('{') {
                Some((_, names)) => names.trim_end().trim_end_matches('}').to_owned(),
                None => path,
            };
            names
                .split(',')
                .filter_map(|name| name.split_whitespace().next())
                .map(|name| name.rsplit("::").next().unwrap_or(name).to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Every enum the crate root re-exports, with whether it is `#[non_exhaustive]`.
fn reexported_enums() -> BTreeMap<String, bool> {
    let source = source_dir();
    let lib = std::fs::read_to_string(source.join("lib.rs")).expect("read crate root");
    let names = reexported_names(&lib);
    let mut enums = BTreeMap::new();
    for path in rust_sources(&source) {
        let text = std::fs::read_to_string(&path).expect("read Rust source");
        let lines: Vec<_> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let Some(rest) = line.trim().strip_prefix("pub enum ") else {
                continue;
            };
            let name = rest.split(|c| !is_identifier(c)).next().unwrap_or_default();
            if names.iter().any(|exported| exported == name) {
                let marked = is_non_exhaustive(&lines, index);
                *enums.entry(name.to_owned()).or_insert(true) &= marked;
            }
        }
    }
    enums
}

/// Re-exported enums that lack `#[non_exhaustive]` today. No name is added here.
const UNMARKED: [&str; 18] = [
    "AssertReason",
    "BundlePosture",
    "CorpusError",
    "CoverageError",
    "Extraction",
    "GrammarSeverity",
    "IterateKind",
    "LinkResolution",
    "LinkedEntry",
    "ListPattern",
    "PathTraversalReason",
    "PropertyShape",
    "RelationReportError",
    "RowState",
    "UnlinkedFix",
    "UnlinkedReason",
    "ValidationReason",
    "Verification",
];

/// The three enums NFR-010 names, and those that already follow it.
#[test]
fn enums_that_are_non_exhaustive_stay_so() {
    let enums = reexported_enums();
    for name in [
        "ApplicabilityExpr",
        "AssuranceError",
        "BindingOutcome",
        "ClauseForce",
        "ClauseSetError",
        "CrosswalkRelation",
        "Diagnostic",
        "FindingNextMove",
        "FrontmatterStatus",
        "LintRule",
        "LintSeverity",
        "Locator",
        "LocatorKind",
        "LocatorPrimitive",
        "QuireError",
        "ReaderBlockKind",
    ] {
        assert_eq!(
            enums.get(name),
            Some(&true),
            "{name} lacks #[non_exhaustive]"
        );
    }
}

/// A new re-exported enum is non-exhaustive: the only unmarked ones are those
/// that already were.
#[trace("NFR-010-AC-2")]
#[test]
fn no_new_reexported_enum_lacks_non_exhaustive() {
    let added: Vec<_> = reexported_enums()
        .into_iter()
        .filter(|(name, marked)| !marked && !UNMARKED.contains(&name.as_str()))
        .map(|(name, _)| name)
        .collect();
    assert!(
        added.is_empty(),
        "no #[non_exhaustive] on {}",
        added.join(", ")
    );
}

#[trace("NFR-010-AC-2", "NFR-010-M-2")]
#[test]
#[ignore = "PLAT-2756: re-exported enums such as AssertReason lack #[non_exhaustive]"]
fn every_reexported_public_enum_is_non_exhaustive() {
    let enums = reexported_enums();
    let unmarked: Vec<_> = enums
        .iter()
        .filter(|(_, marked)| !**marked)
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(
        unmarked.is_empty(),
        "no #[non_exhaustive] on {}",
        unmarked.join(", ")
    );
}

/// The compiler forbids `unsafe` in the default build only. This reads the
/// source, so it also covers what `python` and every other feature adds.
#[trace("NFR-003-AC-3", "NFR-003-AC-4", "NFR-003-M-1", "NFR-003-M-2")]
#[test]
fn no_first_party_source_holds_unsafe_code_under_any_feature() {
    let source = source_dir();
    let files = rust_sources(&source);
    assert!(
        files
            .iter()
            .any(|path| path.starts_with(source.join("python"))),
        "the binding source was not read"
    );
    for path in files {
        let text = std::fs::read_to_string(&path).expect("read Rust source");
        for (index, line) in without_comments(&text).lines().enumerate() {
            assert!(
                !line
                    .split(|c| !is_identifier(c))
                    .any(|word| word == "unsafe"),
                "{}:{}: {line}",
                path.display(),
                index + 1
            );
        }
    }
}
