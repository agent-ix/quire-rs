// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The stack on which a value is validated against a schema.
//!
//! The schema library calls itself for each level of the schema it applies. A
//! recursive schema applies its cycle once more for each level of the value, so
//! [`crate::semantic::ref_depth::MAX_SCHEMA_DEPTH`], which counts a cycle once,
//! does not bound those calls on its own.
//!
//! A wasm build cannot make that stack. There the value is refused instead, when
//! a recursive schema could need more of the host's stack than it has.

use std::sync::atomic::{AtomicUsize, Ordering};

use ix_trace_rs::implements;
use serde_json::Value;

#[cfg(not(target_family = "wasm"))]
use crate::semantic::ref_depth::MAX_SCHEMA_DEPTH;

/// How many levels a validated value may nest. JSON and YAML text is read to 128
/// levels, and a declaration record adds a few around what was read.
const MAX_VALUE_DEPTH: usize = 160;

/// Stack for one level of the schema. A debug build needs about 6 KiB.
const BYTES_PER_LEVEL: usize = 8 << 10;

/// Levels that the stack of a wasm build holds. It is 1 MiB unless the build says
/// otherwise.
#[cfg(any(test, target_family = "wasm"))]
const WASM_LEVELS: usize = (1 << 20) / BYTES_PER_LEVEL;

/// How deep the deepest recursive schema compiled by this process nests, or 0.
static RECURSIVE_LEVELS: AtomicUsize = AtomicUsize::new(0);

/// Records a recursive schema that nests `levels` deep before it goes round again.
pub(crate) fn record_recursive_schema(levels: usize) {
    RECURSIVE_LEVELS.fetch_max(levels, Ordering::Relaxed);
}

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
fn on_stack<T: Send>(depth: usize, run: impl FnOnce() -> T + Send) -> Result<T, String> {
    check_wasm_stack(RECURSIVE_LEVELS.load(Ordering::Relaxed), depth)?;
    Ok(run())
}

/// Whether the stack of a wasm build holds a value of `depth` under a recursive
/// schema of `levels`, which is 0 if there is none. The validator of the value is
/// not known here, so the deepest recursive schema stands for all of them. A
/// schema that is not recursive needs no more stack than it did to compile.
#[cfg(any(test, target_family = "wasm"))]
fn check_wasm_stack(levels: usize, depth: usize) -> Result<(), String> {
    if depth == 0 || levels * (depth + 1) <= WASM_LEVELS {
        return Ok(());
    }
    Err(format!(
        "the value nests {depth} levels, too deep for a recursive schema on the stack of a \
         wasm build, and is not validated"
    ))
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

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::{json, Map, Value};

    use super::*;

    /// Runs natively: the rule a wasm build applies, with what compiling records.
    #[trace("FR-069-AC-59")]
    #[test]
    fn a_wasm_build_refuses_what_its_stack_cannot_hold() {
        let mut defs: Map<String, Value> = (1..200)
            .map(|definition| {
                let next = format!("#/definitions/{}", definition + 1);
                (definition.to_string(), json!({ "$ref": next }))
            })
            .collect();
        defs.insert(
            "200".to_string(),
            json!({ "properties": { "a": { "$ref": "#/definitions/1" } } }),
        );
        let schema = json!({ "$ref": "#/definitions/1", "definitions": defs });
        crate::loader::compile::compile_schema(&schema).expect("compile");

        let levels = RECURSIVE_LEVELS.load(Ordering::Relaxed);
        assert!(levels >= 200, "the recursive schema is recorded: {levels}");
        for depth in [1, 100] {
            assert!(check_wasm_stack(levels, depth)
                .is_err_and(|reason| reason.contains("not validated")));
        }
        assert_eq!(check_wasm_stack(levels, 0), Ok(()));
        // A small recursive schema, and the last value that fits it.
        assert_eq!(check_wasm_stack(8, WASM_LEVELS / 8 - 1), Ok(()));
        assert!(check_wasm_stack(8, WASM_LEVELS / 8).is_err());
        // No recursive schema: nothing to refuse here.
        assert_eq!(check_wasm_stack(0, MAX_VALUE_DEPTH), Ok(()));
    }
}
