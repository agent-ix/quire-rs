// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Executable FR-103 vectors at the normalized corpus and JSON request boundaries.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use indexmap::IndexMap;
use ix_trace_rs::trace;
use quire_rs::path_query::{query_paths, PathQueryRequest};
use serde_json::value::RawValue;
use serde_json::Value;

#[path = "path_query_vectors/fixture.rs"]
mod fixture;

use fixture::{Case, Vectors};

const VECTORS: &str = include_str!("../spec/assets/path-query-v1-vectors.json");

#[derive(Clone, Copy)]
enum Shape {
    Leaf,
    Object(&'static [(&'static str, Shape)]),
    Array(&'static Shape),
    Nullable(&'static Shape),
}

use Shape::{Array, Leaf, Nullable, Object};

const OCCURRENCE: Shape = Object(&[
    ("repo", Leaf),
    ("revision", Leaf),
    ("path", Leaf),
    ("span", Leaf),
    ("family", Leaf),
]);
const HOP: Shape = Object(&[
    ("step", Leaf),
    ("direction", Leaf),
    ("occurrence", OCCURRENCE),
    ("reached", Leaf),
]);
const PATH: Shape = Object(&[("root", Leaf), ("hops", Array(&HOP))]);
const NATIVE_KEY: Shape = Object(&[
    ("producer", Leaf),
    ("record_id", Leaf),
    ("record_revision", Leaf),
]);
const SCHEMA_PREMISE: Shape = Object(&[("archetype", Leaf)]);
const MODULE_PREMISE: Shape = Object(&[
    ("name", Leaf),
    ("version", Leaf),
    ("schemas", Array(&SCHEMA_PREMISE)),
]);
const PREMISES: Shape = Object(&[
    ("format", Leaf),
    ("format_version", Leaf),
    ("modules", Array(&MODULE_PREMISE)),
]);
const JOINED: Shape = Object(&[
    ("kind", Leaf),
    ("producer", Leaf),
    ("record_id", Leaf),
    ("record_revision", Leaf),
    ("outcome", Leaf),
    ("premises", Nullable(&PREMISES)),
]);
const WITNESS: Shape = Object(&[
    ("root", Leaf),
    ("hops", Array(&HOP)),
    ("evidence", Array(&JOINED)),
]);
const GAP: Shape = Object(&[
    ("code", Leaf),
    ("repo", Leaf),
    ("step", Leaf),
    ("occurrence", Nullable(&OCCURRENCE)),
    ("reference", Leaf),
    ("path", Nullable(&PATH)),
    ("evidence_ref", Nullable(&NATIVE_KEY)),
]);
const MEMBER: Shape = Object(&[("repo", Leaf), ("revision", Leaf), ("coverage", Leaf)]);
const REPORT: Shape = Object(&[
    ("schema", Leaf),
    ("policy", Object(&[("id", Leaf), ("version", Leaf)])),
    ("scope", Leaf),
    ("as_of", Leaf),
    ("members", Array(&MEMBER)),
    (
        "limits",
        Object(&[("max_depth", Leaf), ("max_paths", Leaf), ("max_work", Leaf)]),
    ),
    ("paths", Array(&WITNESS)),
    ("gaps", Array(&GAP)),
    ("truncation", Leaf),
    ("status", Leaf),
]);
const ERROR: Shape = Object(&[("code", Leaf), ("subject", Leaf), ("candidates", Leaf)]);

fn check_wire_order(raw: &RawValue, shape: Shape, location: &str) -> Result<(), String> {
    match shape {
        Leaf => Ok(()),
        Nullable(_) if raw.get() == "null" => Ok(()),
        Nullable(child) => check_wire_order(raw, *child, location),
        Array(child) => {
            let items: Vec<&RawValue> =
                serde_json::from_str(raw.get()).map_err(|error| format!("{location}: {error}"))?;
            for (index, value) in items.into_iter().enumerate() {
                check_wire_order(value, *child, &format!("{location}/{index}"))?;
            }
            Ok(())
        }
        Object(children) => {
            let fields: IndexMap<String, &RawValue> =
                serde_json::from_str(raw.get()).map_err(|error| format!("{location}: {error}"))?;
            let keys: Vec<_> = fields.keys().map(String::as_str).collect();
            let expected: Vec<_> = children.iter().map(|(name, _)| *name).collect();
            if keys != expected {
                return Err(format!(
                    "{location}: fields {keys:?}, expected {expected:?}"
                ));
            }
            for ((name, shape), value) in children.iter().zip(fields.into_values()) {
                check_wire_order(value, *shape, &format!("{location}/{name}"))?;
            }
            Ok(())
        }
    }
}

fn execute(vectors: &Vectors, case: &Case, reverse: bool) -> Result<Vec<u8>, Vec<u8>> {
    let query = vectors.request(case, reverse);
    let wire = serde_json::to_vec(&query).expect("encode request");
    let result = PathQueryRequest::from_json(&wire).and_then(|request| {
        let modules = vectors.modules(reverse);
        let corpus = vectors.corpus(case, &query, reverse, &modules);
        query_paths(corpus.as_ref(), &modules, &request)
    });
    match result {
        Ok(report) => Ok(serde_json::to_vec(&report).expect("encode report")),
        Err(error) => Err(serde_json::to_vec(&error).expect("encode typed error")),
    }
}

#[trace(
    "FR-103-AC-1",
    "FR-103-AC-2",
    "FR-103-AC-3",
    "FR-103-AC-4",
    "FR-103-AC-5",
    "FR-103-AC-6",
    "FR-103-AC-7",
    "FR-103-AC-8",
    "FR-103-AC-10"
)]
#[test]
fn path_query_conformance_vectors() {
    let vectors: Vectors = serde_json::from_str(VECTORS).expect("decode FR-103 vectors");
    assert_eq!(vectors.schema, "quire.path-conformance/v1");
    assert_eq!(vectors.cases.len(), 46);
    let mut ids = BTreeSet::new();
    let mut failures = Vec::new();

    for case in &vectors.cases {
        assert!(ids.insert(&case.id), "duplicate case id {}", case.id);
        let bytes = execute(&vectors, case, false);
        let (wire, shape) = match &bytes {
            Ok(report) => (report, REPORT),
            Err(error) => (error, ERROR),
        };
        let raw: &RawValue = serde_json::from_slice(wire).expect("read ordered output");
        if let Err(mismatch) = check_wire_order(raw, shape, &case.id) {
            failures.push(mismatch);
        }

        let decode = |wire: &[u8]| serde_json::from_slice::<Value>(wire).expect("decode output");
        let actual = bytes
            .as_ref()
            .map(|wire| decode(wire))
            .map_err(|wire| decode(wire));
        let expected = vectors.expected(case);
        if actual != expected {
            failures.push(format!(
                "{}\nexpected {expected:#?}\nreceived {actual:#?}",
                case.id
            ));
        }

        if case.reverse_input && bytes != execute(&vectors, case, true) {
            failures.push(format!("{} changed bytes under input reorder", case.id));
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
