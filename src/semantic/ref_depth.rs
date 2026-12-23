// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! How deep a schema nests when each of its `$ref`s is followed.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use percent_encoding::percent_decode_str;
use serde_json::Value;

/// How many levels a schema may nest with each `$ref` followed. The schema library
/// calls itself for each level, both when it compiles and when it validates.
pub(crate) const MAX_SCHEMA_DEPTH: usize = 512;

const REFERENCES: [&str; 3] = ["$ref", "$dynamicRef", "$recursiveRef"];
const ANCHORS: [&str; 2] = ["$anchor", "$dynamicAnchor"];

/// Refuses a `schema` that nests deeper than [`MAX_SCHEMA_DEPTH`], alone or through
/// `documents`, and names the file where the levels run out.
#[implements("FR-069-AC-58")]
pub(crate) fn check_ref_depth(
    schema: &Value,
    documents: &BTreeMap<String, Value>,
) -> Result<(), String> {
    match deepest(&graph(schema, documents)) {
        Ok(_) => Ok(()),
        Err(file) => Err(format!(
            "{file} nests deeper than {MAX_SCHEMA_DEPTH} levels when each $ref is followed"
        )),
    }
}

/// A schema that a `$ref` names, or the one to compile.
struct Target<'a> {
    schema: &'a Value,
    /// The document that a reference without a URL means here.
    root: &'a Value,
    file: &'a str,
    /// How deep the schema nests by itself.
    height: usize,
    /// Each target it names, with how many levels lead to it.
    refs: Vec<(usize, usize)>,
}

type Anchors<'a> = BTreeMap<(*const Value, &'a str), &'a Value>;

/// The schema to compile, first, and every target that it reaches.
fn graph<'a>(schema: &'a Value, documents: &'a BTreeMap<String, Value>) -> Vec<Target<'a>> {
    let id = schema.get("$id").and_then(Value::as_str);
    let file = id.unwrap_or("the schema");
    let mut anchors = Anchors::new();
    for document in documents.values().chain([schema]) {
        visit(document, document, 0, &mut |object, key, value, root, _| {
            if ANCHORS.contains(&key) {
                anchors.insert((std::ptr::from_ref(root), value), object);
            } else if let Some(name) = value.strip_prefix('#').filter(|_| key == "$id") {
                anchors.insert((std::ptr::from_ref(root), name), object);
            }
        });
    }
    let target = |schema, root, file| Target {
        schema,
        root,
        file,
        height: 0,
        refs: Vec::new(),
    };
    let mut targets = vec![target(schema, schema, file)];
    let mut known = BTreeMap::from([(std::ptr::from_ref(schema), 0)]);
    let mut next = 0;
    while let Some(&Target {
        schema: here,
        root,
        file,
        ..
    }) = targets.get(next)
    {
        let mut refs = Vec::new();
        let height = visit(here, root, 0, &mut |_, key, reference, root, levels| {
            if !REFERENCES.contains(&key) {
                return;
            }
            let (url, fragment) = reference.split_once('#').unwrap_or((reference, ""));
            let is_own = url.is_empty() || root["$id"].as_str() == Some(url);
            let (file, root) = if is_own {
                (file, root)
            } else if Some(url) == id {
                (url, schema)
            } else {
                match documents.get_key_value(url) {
                    Some((url, document)) => (url.as_str(), document),
                    None => return,
                }
            };
            let fragment = percent_decode_str(fragment).decode_utf8_lossy();
            let named = root.pointer(&fragment).or_else(|| {
                let anchor = (std::ptr::from_ref(root), fragment.as_ref());
                anchors.get(&anchor).copied()
            });
            if let Some(named) = named {
                let index = *known.entry(std::ptr::from_ref(named)).or_insert_with(|| {
                    targets.push(target(named, root, file));
                    targets.len() - 1
                });
                refs.push((index, levels + 1));
            }
        });
        targets[next].height = height;
        targets[next].refs = refs;
        next += 1;
    }
    targets
}

/// Calls `found` with each member of an object in `value` that is a string, and with
/// the object, its document and its level. Returns how deep `value` nests. A JSON
/// text nests no deeper than 128 levels.
fn visit<'a>(
    value: &'a Value,
    root: &'a Value,
    level: usize,
    found: &mut impl FnMut(&'a Value, &'a str, &'a str, &'a Value, usize),
) -> usize {
    match value {
        Value::Object(map) => {
            // A schema with an `$id` of its own is a document of its own.
            let id = map.get("$id").and_then(Value::as_str);
            let root = if id.is_some_and(|id| !id.starts_with('#')) {
                value
            } else {
                root
            };
            let mut height = level + 1;
            for (key, member) in map {
                if let Some(text) = member.as_str() {
                    found(value, key, text, root, level);
                } else {
                    height = height.max(visit(member, root, level + 1, found));
                }
            }
            height
        }
        Value::Array(items) => {
            let heights = items
                .iter()
                .map(|item| visit(item, root, level + 1, found))
                .max();
            heights.unwrap_or(level + 1)
        }
        _ => level,
    }
}

/// How deep the first target nests with each reference followed, or the file of a
/// target that nests too deep. Targets that name one another are one component
/// (Tarjan's algorithm): a path goes through each of them once at most.
fn deepest<'a>(targets: &[Target<'a>]) -> Result<usize, &'a str> {
    let mut order = vec![None; targets.len()];
    let mut lowest = vec![0; targets.len()];
    // Known for the targets of each closed component.
    let mut depths: Vec<Option<usize>> = vec![None; targets.len()];
    let mut open = Vec::new();
    let mut visited = 0;
    let mut path = vec![(0, 0)];
    while let Some((here, next)) = path.last_mut() {
        let here = *here;
        if order[here].is_none() {
            order[here] = Some(visited);
            lowest[here] = visited;
            visited += 1;
            open.push(here);
        }
        if let Some(&(to, _)) = targets[here].refs.get(*next) {
            *next += 1;
            match order[to] {
                None => path.push((to, 0)),
                Some(at) if depths[to].is_none() => lowest[here] = lowest[here].min(at),
                Some(_) => {}
            }
            continue;
        }
        path.pop();
        if let Some(&(from, _)) = path.last() {
            lowest[from] = lowest[from].min(lowest[here]);
        }
        if order[here] != Some(lowest[here]) {
            continue;
        }
        let start = open.iter().rposition(|target| *target == here);
        let component = open.split_off(start.unwrap_or(0));
        let (mut inside, mut below) = (0, 0);
        for target in component.iter().map(|target| &targets[*target]) {
            let mut longest = 0;
            below = below.max(target.height);
            for &(to, levels) in &target.refs {
                match depths[to] {
                    Some(depth) => below = below.max(levels + depth),
                    None if component.len() > 1 => longest = longest.max(levels),
                    None => {}
                }
            }
            inside += longest;
        }
        if inside + below > MAX_SCHEMA_DEPTH {
            return Err(targets[here].file);
        }
        for target in component {
            depths[target] = Some(inside + below);
        }
    }
    Ok(depths[0].unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;

    fn depth(schema: &Value, documents: &[(&str, Value)]) -> Result<usize, String> {
        let documents = documents
            .iter()
            .map(|(url, document)| (url.to_string(), document.clone()))
            .collect();
        deepest(&graph(schema, &documents)).map_err(str::to_string)
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn each_reference_adds_the_levels_of_what_it_names() {
        // Three levels by itself, and one level for `x`.
        assert_eq!(depth(&json!({ "properties": { "a": {} } }), &[]), Ok(3));
        assert_eq!(depth(&json!({ "type": "string" }), &[]), Ok(1));
        let two = json!({ "not": { "not": {} } });
        let third = |reference: &str| json!({ "not": { "$ref": reference } });
        let by_pointer = json!({ "not": third("#/$defs/a~1%20b"), "$defs": { "a/ b": two } });
        assert_eq!(depth(&by_pointer, &[]), Ok(6));
        let anchored = json!({ "$anchor": "two", "not": {} });
        let by_anchor = json!({ "not": third("#two"), "$defs": { "b": anchored } });
        assert_eq!(depth(&by_anchor, &[]), Ok(5));
        let other = json!({ "$id": "u:b", "$ref": "#/$defs/x", "$defs": { "x": two } });
        let root = json!({ "$id": "u:a", "not": { "$ref": "u:b" } });
        assert_eq!(depth(&root, &[("u:b", other)]), Ok(7));
        // A schema with an `$id` of its own is what `#` means inside it.
        let inner = json!({ "$id": "u:c", "not": third("#/$defs/x"), "$defs": { "x": two } });
        assert_eq!(depth(&json!({ "not": inner }), &[]), Ok(7));
        // What is not at hand adds nothing.
        assert_eq!(depth(&json!({ "$ref": "u:none#/x" }), &[]), Ok(1));
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn schemas_that_name_one_another_count_once_each() {
        assert_eq!(depth(&json!({ "not": { "$ref": "#" } }), &[]), Ok(2));
        let pair = json!({
            "$ref": "#/$defs/a",
            "$defs": {
                "a": { "not": { "$ref": "#/$defs/b" } },
                "b": { "items": { "not": { "$ref": "#/$defs/a" } }, "not": { "$ref": "#/$defs/c" } },
                "c": { "not": { "not": {} } },
            },
        });
        // One level to `a`, two to `b`, three round to `a`, two to `c`, three in it.
        assert_eq!(depth(&pair, &[]), Ok(11));
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn the_limit_holds_and_names_the_file() {
        let chain = |hops: usize| {
            let mut defs = serde_json::Map::new();
            for hop in 1..hops {
                let next = json!({ "$ref": format!("#/$defs/{}", hop + 1) });
                defs.insert(hop.to_string(), next);
            }
            defs.insert(hops.to_string(), json!({}));
            json!({ "$id": "u:chain", "$ref": "#/$defs/1", "$defs": defs })
        };
        assert_eq!(
            depth(&chain(MAX_SCHEMA_DEPTH - 1), &[]),
            Ok(MAX_SCHEMA_DEPTH)
        );
        for hops in [MAX_SCHEMA_DEPTH, 100_000] {
            assert_eq!(depth(&chain(hops), &[]), Err("u:chain".to_string()));
        }
        let failure = check_ref_depth(&chain(MAX_SCHEMA_DEPTH), &BTreeMap::new());
        assert!(failure.is_err_and(|reason| reason.contains("u:chain nests deeper than 512")));
    }
}
