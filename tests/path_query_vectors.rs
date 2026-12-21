// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Executable FR-103 vectors at the normalized corpus and JSON request boundaries.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use indexmap::IndexMap;
use ix_trace_rs::trace;
use quire_rs::path_query::{query_paths, PathQueryRequest};
use serde_json::Value;

#[path = "path_query_vectors/fixture.rs"]
mod fixture;

use fixture::{Case, Vectors};

const VECTORS: &str = include_str!("../spec/assets/path-query-v1-vectors.json");
const REPORT_KEYS: &[&str] = &[
    "schema",
    "policy",
    "scope",
    "as_of",
    "members",
    "limits",
    "paths",
    "gaps",
    "truncation",
    "status",
];
const ERROR_KEYS: &[&str] = &["code", "subject", "candidates"];

fn execute(vectors: &Vectors, case: &Case, reverse: bool) -> Result<Vec<u8>, Vec<u8>> {
    let query = vectors.request(case, reverse);
    let wire = serde_json::to_vec(&query).expect("encode request");
    let result = PathQueryRequest::from_json(&wire).and_then(|request| {
        let corpus = vectors.corpus(case, &query, reverse);
        let modules = vectors.modules(reverse);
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
        let (wire, expected_keys) = match &bytes {
            Ok(report) => (report, REPORT_KEYS),
            Err(error) => (error, ERROR_KEYS),
        };
        let fields: IndexMap<String, Value> =
            serde_json::from_slice(wire).expect("read output field order");
        let keys: Vec<_> = fields.keys().map(String::as_str).collect();
        if keys != expected_keys {
            failures.push(format!("{} field order: {keys:?}", case.id));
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
