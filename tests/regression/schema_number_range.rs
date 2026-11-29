//! Regression for the `fuzz_load_schema` crash on a schema number outside the
//! `f64` range (`999e999`): the validator panicked instead of the load failing.

use std::collections::BTreeMap;

use ix_trace_rs::trace;
use quire_rs::loader::compile::compile_schema;
use quire_rs::semantic::compile_module_schema;
use quire_rs::{apply_patch, validate, validate_all, QuireError, Registry};
use serde_json::Value;

/// The input the fuzz target crashed on, kept as its corpus entry.
const REPRODUCER: &str =
    include_str!("../../fuzz/corpus/fuzz_load_schema/minimum-outside-f64-range");

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("test input is JSON")
}

fn refusal(schema: &str) -> String {
    compile_schema(&parse(schema))
        .map(|_| ())
        .expect_err(schema)
}

#[trace("NFR-011-AC-4")]
#[test]
fn the_fuzz_reproducer_is_refused_with_the_number_and_its_location() {
    let reason = refusal(REPRODUCER.trim_end());
    // `serde_json` writes the exponent with its sign.
    assert!(reason.contains("999e+999"), "{reason}");
    assert!(reason.contains("/minimum"), "{reason}");
    assert!(reason.contains("range"), "{reason}");
}

#[trace("NFR-011-AC-4")]
#[test]
fn every_keyword_position_refuses_a_number_outside_the_f64_range() {
    for (schema, location) in [
        (r#"{"minimum": 999e999}"#, "/minimum"),
        (r#"{"maximum": -999e999}"#, "/maximum"),
        (r#"{"exclusiveMinimum": 1e2000000}"#, "/exclusiveMinimum"),
        (r#"{"exclusiveMaximum": 999e999}"#, "/exclusiveMaximum"),
        (r#"{"multipleOf": 999e999}"#, "/multipleOf"),
        (r#"{"const": 1e2000000}"#, "/const"),
        (r#"{"const": {"a": [999e999]}}"#, "/const/a/0"),
        (r#"{"enum": [1, 999e999]}"#, "/enum/1"),
        (r#"{"maxLength": 999e999}"#, "/maxLength"),
        (
            r#"{"properties": {"a/b": {"minimum": 999e999}}}"#,
            "/properties/a~1b/minimum",
        ),
    ] {
        let reason = refusal(schema);
        assert!(reason.contains(location), "{schema}: {reason}");
    }
}

/// A caller's value can hold such a number even though no schema can; it is a
/// violation, and the validator is not handed it.
#[trace("NFR-011-AC-4")]
#[test]
fn a_value_outside_the_f64_range_is_a_violation() {
    let manifest = b"name: typed\nversion: 1.0.0\nartifact_types:\n\
        - name: count\n  frontmatter_schema_ref: count.json\n";
    let schemas = BTreeMap::from([(
        "count.json".to_string(),
        r#"{"properties": {"n": {"type": "integer"}}}"#.to_string(),
    )]);
    let registry = Registry::from_inline_parts(manifest, &schemas).expect("loads");
    let archetype = registry.archetype("count").expect("count");
    let data = parse(r#"{"n": 999e999}"#);

    for violations in [
        vec![validate(archetype, &data).expect_err("validate")],
        validate_all(archetype, &data).expect_err("validate_all"),
        vec![apply_patch(archetype, &parse("{}"), &data).expect_err("apply_patch")],
    ] {
        let [QuireError::SchemaViolation {
            field_path,
            observed,
            ..
        }] = violations.as_slice()
        else {
            panic!("one schema violation: {violations:?}");
        };
        assert_eq!(field_path, "n");
        assert_eq!(observed, "999e+999");
    }
}

/// An absolute `file://` `$ref` is read by the validator's retrieval, so the
/// document it names is checked there.
#[cfg(unix)]
#[trace("NFR-011-AC-4")]
#[test]
fn a_file_ref_target_holding_such_a_number_is_refused() {
    let directory = tempfile::tempdir().expect("temp dir");
    let target = directory.path().join("bound.json");
    std::fs::write(&target, r#"{"minimum": 999e999}"#).expect("write target");
    let schema = serde_json::json!({"$ref": format!("file://{}", target.display())});

    let reason = compile_schema(&schema)
        .map(|_| ())
        .expect_err("file ref target");

    assert!(reason.contains("999e+999"), "{reason}");

    std::fs::write(&target, r#"{"minimum": 2}"#).expect("write target");
    let validator = compile_schema(&schema).expect("an in-range target still compiles");
    assert!(validator.is_valid(&parse("2")));
    assert!(!validator.is_valid(&parse("1")));
}

#[trace("NFR-011-AC-4")]
#[test]
fn a_frontmatter_schema_or_its_ref_target_fails_the_module_load() {
    let manifest = b"name: huge\nversion: 1.0.0\nartifact_types:\n\
        - name: direct\n  frontmatter_schema_ref: direct.json\n\
        - name: referring\n  frontmatter_schema_ref: referring.json\n";
    let schemas = BTreeMap::from([
        (
            "direct.json".to_string(),
            r#"{"properties": {"n": {"minimum": 999e999}}}"#.to_string(),
        ),
        (
            "referring.json".to_string(),
            r#"{"$id": "https://example.invalid/m/referring.json",
                "properties": {"n": {"$ref": "https://example.invalid/m/bound.json"}}}"#
                .to_string(),
        ),
        (
            "bound.json".to_string(),
            r#"{"maximum": 999e999}"#.to_string(),
        ),
    ]);

    let registry = Registry::from_inline_parts(manifest, &schemas).expect("tolerant load");

    for (name, location) in [
        ("direct", "/properties/n/minimum"),
        ("referring", "bound.json"),
    ] {
        assert!(registry.archetype(name).is_none(), "{name} loaded");
        let failure = registry
            .failures()
            .iter()
            .find(|failure| failure.archetype == name)
            .expect(name);
        assert!(failure.reason.contains("999e+999"), "{}", failure.reason);
        assert!(failure.reason.contains(location), "{}", failure.reason);
    }
}

#[trace("NFR-011-AC-4")]
#[test]
fn a_module_data_schema_is_refused_as_not_a_schema() {
    let schema = parse(r#"{"properties": {"n": {"enum": [999e999]}}}"#);

    let failure = compile_module_schema(&schema, &|_| None, "https://example.invalid/m/")
        .map(|_| ())
        .expect_err("out-of-range number");

    assert_eq!(failure.code, "semantic.data-schema-not-schema");
    assert!(
        failure.message.contains("/properties/n/enum/0"),
        "{}",
        failure.message
    );
}
