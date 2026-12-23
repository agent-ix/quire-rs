//! The places that name the fuzz targets name the same ones, so a target
//! cannot be left out of a run without a failing test (NFR-011).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use serde_yaml::Value;

fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repository().join(path)).expect(path)
}

fn names(directory: PathBuf) -> BTreeSet<String> {
    std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| {
            let path = entry.expect("directory entry").path();
            path.file_stem().expect("a name").to_string_lossy().into()
        })
        .collect()
}

fn targets() -> BTreeSet<String> {
    let targets = names(repository().join("fuzz/fuzz_targets"));
    assert!(targets.contains("fuzz_parse_document"), "{targets:?}");
    targets
}

#[trace("NFR-011-AC-1")]
#[test]
fn the_requirement_lists_every_fuzz_target() {
    let listed: Vec<String> = read("spec/non-functional/NFR-011-fuzz-testing.md")
        .lines()
        .filter_map(|line| line.strip_prefix("| `fuzz_")?.split_once('`'))
        .map(|(name, _)| format!("fuzz_{name}"))
        .collect();
    assert_eq!(listed.iter().cloned().collect::<BTreeSet<_>>(), targets());
    assert_eq!(listed.len(), targets().len(), "a target is listed twice");
}

#[trace("NFR-011-AC-1")]
#[test]
fn every_fuzz_target_is_built() {
    let built: BTreeSet<String> = read("fuzz/Cargo.toml")
        .lines()
        .filter_map(|line| {
            line.strip_prefix("path = \"fuzz_targets/")?
                .strip_suffix(".rs\"")
        })
        .map(str::to_string)
        .collect();
    assert_eq!(built, targets());
}

#[trace("NFR-011-AC-3")]
#[test]
fn the_local_run_covers_every_fuzz_target() {
    let makefile = read("Makefile");
    let (_, list) = makefile
        .split_once("FUZZ_TARGETS := \\\n")
        .expect("the Makefile lists the targets");
    let (list, _) = list.split_once("\n\n").expect("the list ends");
    let run: BTreeSet<String> = list
        .split_whitespace()
        .filter(|word| *word != "\\")
        .map(str::to_string)
        .collect();
    assert_eq!(run, targets());
}

#[trace("NFR-011-AC-5")]
#[test]
fn the_hosted_run_covers_every_fuzz_target_and_starts_only_by_hand() {
    let workflow: Value =
        serde_yaml::from_str(&read(".github/workflows/fuzz.yml")).expect("the workflow is YAML");
    let matrix = &workflow["jobs"]["fuzz"]["strategy"]["matrix"]["target"];
    let run: BTreeSet<String> = matrix
        .as_sequence()
        .expect("the matrix lists targets")
        .iter()
        .map(|target| target.as_str().expect("a name").to_string())
        .collect();
    assert_eq!(run, targets());

    let events = workflow["on"]
        .as_mapping()
        .expect("the workflow has events");
    let events: Vec<&str> = events.keys().filter_map(Value::as_str).collect();
    assert_eq!(events, ["workflow_dispatch"]);
}

#[trace("NFR-011-AC-4")]
#[test]
fn every_saved_input_belongs_to_a_fuzz_target() {
    let saved = names(repository().join("fuzz/corpus"));
    let unknown: Vec<_> = saved.difference(&targets()).cloned().collect();
    assert!(unknown.is_empty(), "no such target: {unknown:?}");
}
