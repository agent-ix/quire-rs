// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! How deep a schema nests when each of its `$ref`s is followed.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use jsonschema::{uri, Uri};
use percent_encoding::percent_decode_str;
use serde_json::Value;

use crate::loader::compile::id_keyword;

/// How many files a schema may reach in one chain of `$ref`s.
pub(crate) const MAX_SCHEMA_FILES: usize = 128;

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

/// What a reference can name. A schema with an id of its own is a document too.
#[derive(Default)]
struct Documents<'a> {
    by_url: BTreeMap<String, &'a Value>,
    /// The URL and the file of each document.
    origins: BTreeMap<*const Value, (Uri<String>, &'a str)>,
    /// The anchors of each document.
    anchors: BTreeMap<(*const Value, &'a str), &'a Value>,
}

impl<'a> Documents<'a> {
    fn add(&mut self, url: &'a str, file: &'a str, document: &'a Value) {
        // A document without a URL is `json-schema:///`, as in the schema library.
        if let Ok(base) = uri::from_str(url).or_else(|_| uri::from_str("")) {
            self.add_document(base, file, document);
            self.add_inner(document, document, id_keyword(document));
        }
    }

    fn add_document(&mut self, mut url: Uri<String>, file: &'a str, document: &'a Value) {
        url.set_fragment(None);
        self.by_url.insert(url.to_string(), document);
        self.origins
            .insert(std::ptr::from_ref(document), (url, file));
    }

    /// Adds the ids and anchors in `value`, which stands in the document `root`.
    fn add_inner(&mut self, value: &'a Value, mut root: &'a Value, id_keyword: &str) {
        let text = |keyword: &str| value.get(keyword).and_then(Value::as_str);
        if let Some(id) = text(id_keyword) {
            if let Some(name) = id.strip_prefix('#') {
                self.anchors.insert((std::ptr::from_ref(root), name), value);
            } else if let Some((url, file)) = self.resolve(root, id) {
                self.add_document(url, file, value);
                root = value;
            }
        }
        for name in ANCHORS.into_iter().filter_map(text) {
            self.anchors.insert((std::ptr::from_ref(root), name), value);
        }
        match value {
            Value::Object(map) => {
                for member in map.values() {
                    self.add_inner(member, root, id_keyword);
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.add_inner(item, root, id_keyword);
                }
            }
            _ => {}
        }
    }

    /// What `url` means in the document `root`, and the file of that document.
    fn resolve(&self, root: &Value, url: &str) -> Option<(Uri<String>, &'a str)> {
        let (base, file) = self.origins.get(&std::ptr::from_ref(root))?;
        let url = uri::resolve_against(&base.borrow(), url).ok()?;
        Some((url, file))
    }

    /// The schema that `reference` names in the document `root`, and its document.
    fn named(&self, reference: &str, root: &'a Value) -> Option<(&'a Value, &'a Value)> {
        let (url, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let root = if url.is_empty() {
            root
        } else {
            let (url, _) = self.resolve(root, url)?;
            self.by_url.get(url.as_str()).copied()?
        };
        let fragment = percent_decode_str(fragment).decode_utf8_lossy();
        if !fragment.is_empty() && !fragment.starts_with('/') {
            let anchor = (std::ptr::from_ref(root), fragment.as_ref());
            return Some((self.anchors.get(&anchor).copied()?, root));
        }
        // The pointer can lead through a document inside this one.
        let passed = fragment
            .rmatch_indices('/')
            .map(|(end, _)| &fragment[..end]);
        let inner = passed
            .filter_map(|pointer| root.pointer(pointer))
            .find(|schema| self.origins.contains_key(&std::ptr::from_ref(*schema)));
        Some((root.pointer(&fragment)?, inner.unwrap_or(root)))
    }

    /// Adds each reference in `value` to `found`, with the document it stands in and
    /// its level. Returns how deep `value` nests. A JSON text nests no deeper than 128
    /// levels.
    fn visit(
        &self,
        value: &'a Value,
        root: &'a Value,
        level: usize,
        found: &mut Vec<(&'a str, &'a Value, usize)>,
    ) -> usize {
        let is_document = self.origins.contains_key(&std::ptr::from_ref(value));
        let root = if is_document { value } else { root };
        match value {
            Value::Object(map) => {
                let mut height = level + 1;
                for (key, member) in map {
                    match member.as_str() {
                        Some(reference) if REFERENCES.contains(&key.as_str()) => {
                            found.push((reference, root, level));
                        }
                        _ => height = height.max(self.visit(member, root, level + 1, found)),
                    }
                }
                height
            }
            Value::Array(items) => {
                let heights = items
                    .iter()
                    .map(|item| self.visit(item, root, level + 1, found))
                    .max();
                heights.unwrap_or(level + 1)
            }
            _ => level,
        }
    }
}

/// The schema to compile, first, and every target that it reaches.
fn graph<'a>(schema: &'a Value, others: &'a BTreeMap<String, Value>) -> Vec<Target<'a>> {
    let mut documents = Documents::default();
    for (url, document) in others {
        documents.add(url, url, document);
    }
    let id = schema.get(id_keyword(schema)).and_then(Value::as_str);
    documents.add(id.unwrap_or_default(), id.unwrap_or("the schema"), schema);
    let target = |schema: &'a Value, root: &'a Value| Target {
        schema,
        root,
        file: documents
            .origins
            .get(&std::ptr::from_ref(root))
            .map_or("the schema", |origin| origin.1),
        height: 0,
        refs: Vec::new(),
    };
    let mut targets = vec![target(schema, schema)];
    let mut known = BTreeMap::from([(std::ptr::from_ref(schema), 0)]);
    let mut next = 0;
    while next < targets.len() {
        let mut found = Vec::new();
        let here = &targets[next];
        let height = documents.visit(here.schema, here.root, 0, &mut found);
        let mut refs = Vec::new();
        for (reference, root, level) in found {
            if let Some((named, root)) = documents.named(reference, root) {
                let index = *known.entry(std::ptr::from_ref(named)).or_insert_with(|| {
                    targets.push(target(named, root));
                    targets.len() - 1
                });
                refs.push((index, level + 1));
            }
        }
        targets[next].height = height;
        targets[next].refs = refs;
        next += 1;
    }
    targets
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
        // Such a schema is found by its URL, also by one relative to the one around it.
        let two_ids = json!({
            "$id": "https://a.b/c/root.json",
            "not": { "not": { "not": { "not": { "$ref": "inner.json#x" } } } },
            "$defs": { "i": { "$id": "inner.json", "$defs": { "x": { "$anchor": "x", "not": two } } } },
        });
        assert_eq!(depth(&two_ids, &[]), Ok(9));
        let old = json!({
            "$schema": "http://json-schema.org/draft-04/schema#",
            "not": { "not": { "not": { "$ref": "u:x" } } },
            "definitions": { "x": { "id": "u:x", "not": two } },
        });
        assert_eq!(depth(&old, &[]), Ok(8));
        // The pointer leads through `u:c`, so `#` means `u:c` in what it names.
        let through = json!({
            "not": { "not": { "not": { "$ref": "#/$defs/c/$defs/y" } } },
            "$defs": { "c": { "$id": "u:c", "$defs": { "y": { "$ref": "#/$defs/x" }, "x": two } } },
        });
        assert_eq!(depth(&through, &[]), Ok(8));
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
