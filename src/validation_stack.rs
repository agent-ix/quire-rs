// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The stack on which a value is validated against a schema.
//!
//! The schema library calls itself for each level of the schema it applies. A
//! recursive schema applies its cycle once more for each level of the value, so
//! [`crate::semantic::ref_depth::MAX_SCHEMA_DEPTH`], which counts a cycle once,
//! does not bound those calls on its own.

use ix_trace_rs::implements;
use serde_json::Value;

#[cfg(not(target_family = "wasm"))]
use crate::semantic::ref_depth::MAX_SCHEMA_DEPTH;

/// How many levels a validated value may nest. JSON and YAML text is read to 128
/// levels, and a declaration record adds a few around what was read.
const MAX_VALUE_DEPTH: usize = 160;

/// Stack for one level of the schema. A debug build needs about 6 KiB.
#[cfg(not(target_family = "wasm"))]
const BYTES_PER_LEVEL: usize = 8 << 10;

/// Runs `run`, which validates `value`, on a stack that holds every level the
/// schema library can reach on it. Says why when `value` is not validated.
#[implements("FR-069-AC-59")]
pub(crate) fn validating<T: Send>(
    value: &Value,
    run: impl FnOnce() -> T + Send,
) -> Result<T, String> {
    let depth = depth(value);
    if depth > MAX_VALUE_DEPTH {
        return Err(format!(
            "the value nests deeper than {MAX_VALUE_DEPTH} levels and is not validated"
        ));
    }
    on_stack(depth, run)
}

/// A wasm host has no threads to give a stack to.
#[cfg(target_family = "wasm")]
fn on_stack<T: Send>(_depth: usize, run: impl FnOnce() -> T + Send) -> Result<T, String> {
    Ok(run())
}

#[cfg(not(target_family = "wasm"))]
fn on_stack<T: Send>(depth: usize, run: impl FnOnce() -> T + Send) -> Result<T, String> {
    // A value without members cannot make a schema go round again.
    if depth == 0 {
        return Ok(run());
    }
    // The pages are reserved here and used only as deep as the calls go.
    let size = MAX_SCHEMA_DEPTH * (depth + 1) * BYTES_PER_LEVEL;
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .stack_size(size)
            .spawn_scoped(scope, run)
            .map_err(|error| format!("the value is not validated: no thread for it: {error}"))?;
        Ok(thread
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

/// How many arrays and objects are around the deepest member of `value`, counted
/// without recursion.
fn depth(value: &Value) -> usize {
    let mut deepest = 0;
    let mut open = vec![(value, 0)];
    while let Some((value, level)) = open.pop() {
        let inside = level + 1;
        match value {
            Value::Array(items) => open.extend(items.iter().map(|item| (item, inside))),
            Value::Object(map) => open.extend(map.values().map(|item| (item, inside))),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => continue,
        }
        deepest = deepest.max(inside);
    }
    deepest
}
