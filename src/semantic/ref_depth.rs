// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! How deep a schema nests when each of its `$ref`s is followed.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use jsonschema::{uri, Draft, Uri};
use percent_encoding::percent_decode_str;
use serde_json::Value;

/// How many files a schema may reach in one chain of `$ref`s.
pub(crate) const MAX_SCHEMA_FILES: usize = 128;

/// How many levels a schema may nest with each `$ref` followed. The schema library
/// calls itself for each level, both when it compiles and when it validates. A stack of
/// 2 MiB, which a spawned thread has, held 345 levels of the kind that needs most in a
/// debug build, and 800 in a release build.
pub(crate) const MAX_SCHEMA_DEPTH: usize = 256;

const REFERENCES: [&str; 3] = ["$ref", "$dynamicRef", "$recursiveRef"];
/// Keywords with schemas that apply only where a reference names them.
const DEFINITIONS: [&str; 2] = ["$defs", "definitions"];
/// Keywords with a schema for each name.
const BY_NAME: [&str; 4] = [
    "properties",
    "patternProperties",
    "dependentSchemas",
    "dependencies",
];
/// Keywords with a value that is no schema.
const DATA: [&str; 4] = ["const", "enum", "default", "examples"];

/// Refuses a `schema` that nests deeper than [`MAX_SCHEMA_DEPTH`], alone or through
/// `documents`, and names the file where the levels run out. A document that states no
/// `$schema` is read as `draft`.
#[implements("FR-069-AC-58")]
pub(crate) fn check_ref_depth(
    schema: &Value,
    documents: &BTreeMap<String, Value>,
    draft: Draft,
) -> Result<(), String> {
    match depth(schema, documents, draft) {
        Ok(_) => Ok(()),
        Err(file) => Err(format!(
            "{file} nests deeper than {MAX_SCHEMA_DEPTH} levels when each $ref is followed"
        )),
    }
}

/// How deep `schema` nests, or the file where it nests too deep.
fn depth(
    schema: &Value,
    documents: &BTreeMap<String, Value>,
    draft: Draft,
) -> Result<usize, String> {
    let graph = Graph::new(schema, documents, draft);
    let mut levels = Levels {
        state: vec![State::Open(0); graph.targets.len()],
        order: vec![None; graph.targets.len()],
        groups: 0,
        graph: &graph,
    };
    match levels.measure(&[0], 0) {
        Ok(()) => {
            let deepest = levels.below(0);
            if graph.is_recursive() {
                crate::validation_stack::record_recursive_schema(deepest);
            }
            Ok(deepest)
        }
        Err(target) => Err(graph.file(target).to_string()),
    }
}

/// Whether a `$ref` hides all other keywords in `schema`, the id included.
fn is_only_ref(schema: &Value, draft: Draft) -> bool {
    let is_old = matches!(draft, Draft::Draft4 | Draft::Draft6 | Draft::Draft7);
    is_old && schema.get("$ref").is_some()
}

/// The parts of `value` that can hold a schema, and whether each has a schema for each
/// name. `value` itself is such a map if `by_name` is set.
fn parts(value: &Value, by_name: bool, definitions: bool) -> Vec<(&Value, bool)> {
    match value {
        Value::Object(map) if by_name => map.values().map(|schema| (schema, false)).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, part)| (key.as_str(), part))
            .filter(|(key, _)| !DATA.contains(key) && (definitions || !DEFINITIONS.contains(key)))
            .map(|(key, part)| (part, BY_NAME.contains(&key) || DEFINITIONS.contains(&key)))
            .collect(),
        Value::Array(items) => items.iter().map(|item| (item, false)).collect(),
        _ => Vec::new(),
    }
}

/// What a reference can name. A schema with an id of its own is a document too.
#[derive(Default)]
struct Documents<'a> {
    by_url: BTreeMap<String, Vec<&'a Value>>,
    /// The URL and the file of each document.
    origins: BTreeMap<*const Value, (Uri<String>, &'a str)>,
    /// The anchors of each document.
    anchors: BTreeMap<(*const Value, &'a str), Vec<&'a Value>>,
    /// The schemas of all documents that a reference can also mean when the anchor it
    /// names is dynamic, each with its document. `""` stands for `$recursiveAnchor`.
    dynamic: BTreeMap<&'a str, Vec<(&'a Value, &'a Value)>>,
    /// The schemas with a `$ref` that hides all other keywords, as drafts 4 to 7 have it.
    only_ref: BTreeSet<*const Value>,
}

/// A reference, the document it stands in and its level.
type Found<'a> = (&'a str, &'a Value, usize);

impl<'a> Documents<'a> {
    fn add_document(&mut self, mut url: Uri<String>, file: &'a str, document: &'a Value) {
        url.set_fragment(None);
        let same_url = self.by_url.entry(url.to_string()).or_default();
        if !same_url.iter().any(|known| std::ptr::eq(*known, document)) {
            same_url.push(document);
        }
        self.origins
            .insert(std::ptr::from_ref(document), (url, file));
    }

    /// Adds the ids and anchors in `value`, which stands in the document `root`.
    fn add_inner(&mut self, value: &'a Value, mut root: &'a Value, draft: Draft, by_name: bool) {
        let draft = draft.detect(value);
        if !by_name && value.is_object() {
            let text = |keyword: &str| value.get(keyword).and_then(Value::as_str);
            let is_only_ref = is_only_ref(value, draft);
            if is_only_ref {
                self.only_ref.insert(std::ptr::from_ref(value));
            }
            let mut anchors = vec![text("$anchor"), text("$dynamicAnchor")];
            if let Some(id) = text(draft.id_keyword()) {
                if id.starts_with('#') {
                    anchors.push(id.strip_prefix('#'));
                } else if let Some((url, file)) = self.resolve(root, id).filter(|_| !is_only_ref) {
                    self.add_document(url, file, value);
                    root = value;
                }
            }
            for name in anchors.into_iter().flatten() {
                let place = (std::ptr::from_ref(root), name);
                self.anchors.entry(place).or_default().push(value);
            }
            let is_recursive = value.get("$recursiveAnchor") == Some(&Value::Bool(true));
            let name = text("$dynamicAnchor").or(is_recursive.then_some(""));
            if let Some(name) = name {
                self.dynamic.entry(name).or_default().push((value, root));
            }
        }
        for (part, by_name) in parts(value, by_name, true) {
            self.add_inner(part, root, draft, by_name);
        }
    }

    /// What `reference` means in the document `root`, and the file of that document.
    fn resolve(&self, root: &Value, reference: &str) -> Option<(Uri<String>, &'a str)> {
        let (base, file) = self.origins.get(&std::ptr::from_ref(root))?;
        let url = uri::resolve_against(&base.borrow(), reference).ok()?;
        Some((url, file))
    }

    /// The schemas at `fragment` in the document `root`, each with its document.
    fn at(&self, root: &'a Value, fragment: &str) -> Vec<(&'a Value, &'a Value)> {
        if !fragment.is_empty() && !fragment.starts_with('/') {
            let anchor = (std::ptr::from_ref(root), fragment);
            let named = self.anchors.get(&anchor).into_iter().flatten();
            return named.map(|schema| (*schema, root)).collect();
        }
        // The pointer can lead through a document inside this one.
        let inner = fragment
            .rmatch_indices('/')
            .filter_map(|(end, _)| root.pointer(&fragment[..end]))
            .find(|schema| self.origins.contains_key(&std::ptr::from_ref(*schema)));
        let named = root.pointer(fragment).into_iter();
        named
            .map(|schema| (schema, inner.unwrap_or(root)))
            .collect()
    }

    /// Adds each reference that `value` applies to `found`. Returns how deep `value`
    /// nests. A JSON text nests no deeper than 128 levels.
    fn visit(
        &self,
        value: &'a Value,
        root: &'a Value,
        level: usize,
        by_name: bool,
        found: &mut Vec<Found<'a>>,
    ) -> usize {
        let address = std::ptr::from_ref(value);
        let is_document = self.origins.contains_key(&address);
        let root = if is_document { value } else { root };
        if !by_name {
            let references = REFERENCES
                .into_iter()
                .filter_map(|key| value.get(key)?.as_str());
            found.extend(references.map(|reference| (reference, root, level)));
        }
        if self.only_ref.contains(&address) {
            return level + 1;
        }
        let below = parts(value, by_name, false)
            .into_iter()
            .map(|(part, by_name)| self.visit(part, root, level + 1, by_name, found))
            .max();
        let own = usize::from(value.is_object() || value.is_array());
        below.unwrap_or(0).max(level + own)
    }
}

/// Schemas that one reference can mean.
struct Body<'a> {
    file: &'a str,
    /// How deep they nest by themselves.
    height: usize,
    /// Each target they name, with how many levels lead to it.
    refs: Vec<(usize, usize)>,
}

/// The targets that `schema` reaches. A target is a URL that a reference names, as in the
/// schema library, which does not enter a URL again while it is inside it.
struct Graph<'a> {
    /// The bodies of each target. The first target is the schema to compile.
    targets: Vec<Vec<usize>>,
    bodies: Vec<Body<'a>>,
}

impl<'a> Graph<'a> {
    fn new(schema: &'a Value, others: &'a BTreeMap<String, Value>, default: Draft) -> Self {
        let draft = |document: &Value| match default.detect(document) {
            Draft::Unknown => Draft::Draft7,
            draft => draft,
        };
        let id = schema.get(draft(schema).id_keyword());
        let id = id.and_then(Value::as_str);
        let url = id.filter(|_| !is_only_ref(schema, draft(schema)));
        let mut documents = Documents::default();
        let others = others
            .iter()
            .filter(|(other, _)| Some(other.as_str()) != url);
        for (url, document) in others {
            if let Ok(base) = uri::from_str(url) {
                documents.add_document(base, url, document);
                documents.add_inner(document, document, draft(document), false);
            }
        }
        // A schema without a URL is `json-schema:///`, as in the schema library.
        let base = uri::from_str(url.unwrap_or_default()).or_else(|_| uri::from_str(""));
        if let Ok(base) = base {
            documents.add_document(base, id.unwrap_or("the schema"), schema);
        }
        documents.add_inner(schema, schema, draft(schema), false);

        let mut targets = vec![vec![0]];
        let mut bodies = Vec::new();
        let mut known = BTreeMap::new();
        let mut known_bodies = BTreeMap::from([((std::ptr::from_ref(schema), ""), 0)]);
        // What each body consists of.
        let mut sources = vec![vec![(schema, schema)]];
        while let Some(source) = sources.get(bodies.len()).cloned() {
            let mut found = Vec::new();
            let heights = source
                .iter()
                .map(|&(schema, root)| documents.visit(schema, root, 0, false, &mut found));
            let height = heights.max().unwrap_or(0);
            let mut refs = Vec::new();
            for (reference, root, level) in found {
                let Some((url, _)) = documents.resolve(root, reference) else {
                    continue;
                };
                let next = targets.len();
                let index = *known.entry(url.to_string()).or_insert(next);
                refs.push((index, level + 1));
                if index != next {
                    continue;
                }
                let (document, fragment) =
                    url.as_str().split_once('#').unwrap_or((url.as_str(), ""));
                let fragment = percent_decode_str(fragment).decode_utf8_lossy();
                let roots = documents.by_url.get(document).into_iter().flatten();
                let named = roots.flat_map(|root| documents.at(root, &fragment));
                // The schemas with a dynamic anchor are one body for all who name it.
                let dynamic = documents.dynamic.get_key_value(fragment.as_ref());
                let mut parts: Vec<_> = named
                    .map(|named| ((std::ptr::from_ref(named.0), ""), vec![named]))
                    .collect();
                parts.extend(dynamic.map(|(name, all)| ((std::ptr::null(), *name), all.clone())));
                let mut target = Vec::new();
                for (key, source) in parts {
                    target.push(*known_bodies.entry(key).or_insert_with(|| {
                        sources.push(source);
                        sources.len() - 1
                    }));
                }
                targets.push(target);
            }
            let origin = source
                .first()
                .and_then(|(_, root)| documents.origins.get(&std::ptr::from_ref(*root)));
            bodies.push(Body {
                file: origin.map_or("the schema", |origin| origin.1),
                height,
                refs,
            });
        }
        Graph { targets, bodies }
    }

    /// Whether a target leads back to itself.
    fn is_recursive(&self) -> bool {
        let mut names = vec![0_usize; self.targets.len()];
        for target in 0..self.targets.len() {
            for (to, _) in self.refs(target) {
                names[to] += 1;
            }
        }
        // Take out each target that no other one left names; a cycle stays.
        let mut free: Vec<_> = (0..names.len()).filter(|to| names[*to] == 0).collect();
        let mut taken = 0;
        while let Some(target) = free.pop() {
            taken += 1;
            for (to, _) in self.refs(target) {
                names[to] -= 1;
                if names[to] == 0 {
                    free.push(to);
                }
            }
        }
        taken < names.len()
    }

    fn file(&self, target: usize) -> &'a str {
        let body = self.targets[target].first();
        body.map_or("the schema", |body| self.bodies[*body].file)
    }

    fn height(&self, target: usize) -> usize {
        let heights = self.targets[target]
            .iter()
            .map(|body| self.bodies[*body].height);
        heights.max().unwrap_or(0)
    }

    fn refs(&self, target: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let bodies = self.targets[target].iter();
        bodies.flat_map(|body| self.bodies[*body].refs.iter().copied())
    }

    fn reference(&self, target: usize, mut index: usize) -> Option<(usize, usize)> {
        for body in &self.targets[target] {
            let refs = &self.bodies[*body].refs;
            if let Some(reference) = refs.get(index) {
                return Some(*reference);
            }
            index -= refs.len();
        }
        None
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Not measured yet, with the group it is in.
    Open(usize),
    /// Taken out of its group, so that no path enters it twice.
    Out,
    /// How deep it nests at most.
    Known(usize),
}

/// Measures the longest path that enters each target once at most. Finding it exactly
/// takes exponential time in groups of targets that name one another, so this is an upper
/// bound there. It is exact if each group is entered in one place.
struct Levels<'a> {
    graph: &'a Graph<'a>,
    state: Vec<State>,
    /// When the current walk came to each target, and the first one it can get back to.
    order: Vec<Option<(usize, usize)>>,
    groups: usize,
}

impl Levels<'_> {
    /// The levels below `target`, over all targets that are known.
    fn below(&self, target: usize) -> usize {
        let refs = self.graph.refs(target).filter(|(to, _)| *to != target);
        let depths = refs.filter_map(|(to, levels)| match self.state[to] {
            State::Known(depth) => Some(levels + depth),
            _ => None,
        });
        depths.fold(self.graph.height(target), usize::max)
    }

    /// Measures `targets`, the open ones of `group`, with Tarjan's algorithm. `outer`
    /// groups are around it, each with one target taken out; a path leads through all of
    /// those. Returns a target where the levels run out.
    fn measure(&mut self, targets: &[usize], outer: usize) -> Result<(), usize> {
        let group = self.groups;
        for target in targets {
            self.order[*target] = None;
        }
        let (mut open, mut visited) = (Vec::new(), 0);
        for start in targets {
            if self.order[*start].is_some() {
                continue;
            }
            let mut path = vec![(*start, 0, 0)];
            while let Some((here, next, level)) = path.last_mut() {
                let (here, level) = (*here, *level);
                let (at, lowest) = *self.order[here].get_or_insert_with(|| {
                    open.push(here);
                    visited += 1;
                    (visited, visited)
                });
                if let Some((to, levels)) = self.graph.reference(here, *next) {
                    *next += 1;
                    if self.state[to] != State::Open(group) {
                        continue;
                    }
                    match self.order[to] {
                        Some((other, _)) => self.order[here] = Some((at, lowest.min(other))),
                        None if outer + level + levels > MAX_SCHEMA_DEPTH => return Err(to),
                        None => path.push((to, 0, level + levels)),
                    }
                    continue;
                }
                path.pop();
                if let Some((from, ..)) = path.last() {
                    let from = &mut self.order[*from];
                    *from = from.map(|(at, other)| (at, other.min(lowest)));
                }
                if at == lowest {
                    let first = open.iter().rposition(|target| *target == here);
                    let members = open.split_off(first.unwrap_or(0));
                    self.close(&members, outer)?;
                    let is_too_deep = self.below(here) > MAX_SCHEMA_DEPTH;
                    if outer == 0 && is_too_deep {
                        return Err(here);
                    }
                }
            }
        }
        Ok(())
    }

    /// Measures the `members` of the open group that name one another. The first one is
    /// where the walk entered them.
    fn close(&mut self, members: &[usize], outer: usize) -> Result<(), usize> {
        let Some((first, others)) = members.split_first() else {
            return Ok(());
        };
        if others.is_empty() {
            self.state[*first] = State::Known(self.below(*first));
            return Ok(());
        }
        let open = self.state[*first];
        let (mut inside, mut below) = (0, 0);
        for member in members {
            let refs = self.graph.refs(*member);
            let refs = refs.filter(|(to, _)| to != member && self.state[*to] == open);
            inside += refs.map(|(_, levels)| levels).max().unwrap_or(0);
            below = below.max(self.below(*member));
        }
        // No path is longer than one through all of them.
        let most = inside + below;

        self.state[*first] = State::Out;
        self.groups += 1;
        for other in others {
            self.state[*other] = State::Open(self.groups);
        }
        self.measure(others, outer + 1)?;
        let depth = self.below(*first).min(most);
        for other in others {
            // A path from here goes through the first one at most once.
            if let State::Known(without) = self.state[*other] {
                self.state[*other] = State::Known((without + depth).min(most));
            }
        }
        self.state[*first] = State::Known(depth);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::{json, Map};

    fn depth(schema: &Value, documents: &[(&str, Value)]) -> Result<usize, String> {
        let documents = documents
            .iter()
            .map(|(url, document)| (url.to_string(), document.clone()))
            .collect();
        super::depth(schema, &documents, Draft::Draft202012)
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
        assert_eq!(depth(&root, &[("u:b", other)]), Ok(6));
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
    fn only_what_a_schema_applies_counts() {
        let four = json!({ "not": { "not": { "not": {} } } });
        for unused in ["$defs", "definitions", "const", "default"] {
            assert_eq!(depth(&json!({ unused: { "a": four } }), &[]), Ok(1));
            // Below `properties` it is the name of a property.
            let property = json!({ "properties": { unused: four } });
            assert_eq!(depth(&property, &[]), Ok(6));
        }
        // An id in a value that is no schema names nothing.
        let data = json!({ "$id": "u:x", "not": {} });
        let schema = json!({ "$ref": "u:x", "enum": [data], "$defs": { "x": { "$id": "u:x", "not": four } } });
        assert_eq!(depth(&schema, &[]), Ok(6));
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn a_reference_hides_the_id_beside_it_in_old_drafts_only() {
        let schema = |draft: &str, id: &str| {
            json!({
                "$schema": draft,
                "$ref": "#/definitions/a",
                "definitions": {
                    "a": { id: "https://x.y/a.json", "$ref": "#/definitions/b", "not": { "not": {} } },
                    "b": { "not": { "not": { "not": {} } } },
                },
            })
        };
        for (draft, id) in [("04", "id"), ("06", "$id"), ("07", "$id")] {
            let draft = format!("http://json-schema.org/draft-{draft}/schema#");
            assert_eq!(depth(&schema(&draft, id), &[]), Ok(6), "{draft}");
        }
        // `#` means `a.json` there, which has no definitions.
        let new = "https://json-schema.org/draft/2020-12/schema";
        assert_eq!(depth(&schema(new, "$id"), &[]), Ok(4));
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn a_dynamic_anchor_can_be_the_one_of_another_file() {
        let four = json!({ "$dynamicAnchor": "x", "not": { "not": { "not": {} } } });
        let other = json!({ "$dynamicRef": "#x", "$defs": { "x": { "$dynamicAnchor": "x" } } });
        let root = json!({ "$ref": "u:b", "$defs": { "x": four } });
        assert_eq!(depth(&root, &[("u:b", other)]), Ok(6));
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn a_path_enters_schemas_that_name_one_another_once_each() {
        // The library enters `#` once more, as it does not know the URL of the root yet.
        assert_eq!(depth(&json!({ "not": { "$ref": "#" } }), &[]), Ok(4));
        let pair = json!({
            "$ref": "#/$defs/a",
            "$defs": {
                "a": { "not": { "$ref": "#/$defs/b" } },
                "b": { "items": { "not": { "$ref": "#/$defs/a" } }, "not": { "$ref": "#/$defs/c" } },
                "c": { "not": { "not": {} } },
            },
        });
        // One level to `a`, two to `b`, two to `c`, three in it.
        assert_eq!(depth(&pair, &[]), Ok(8));
        // An expression: each operator has a list of expressions. It is wide, not deep.
        let mut defs = Map::new();
        let operators = 0..5_000;
        let names = operators
            .clone()
            .map(|operator| json!({ "$ref": format!("#/$defs/{operator}") }));
        defs.insert("any".into(), json!({ "anyOf": names.collect::<Vec<_>>() }));
        for operator in operators {
            let list = json!({ "type": "array", "items": { "$ref": "#/$defs/any" } });
            defs.insert(
                operator.to_string(),
                json!({ "properties": { "args": list } }),
            );
        }
        // One level to `any`, three to an operator, four in it.
        let wide = json!({ "$ref": "#/$defs/any", "$defs": defs.clone() });
        assert_eq!(depth(&wide, &[]), Ok(8));
        // Entered at an operator, then `any`, then another operator.
        let wide = json!({ "$ref": "#/$defs/7", "$defs": defs });
        assert_eq!(depth(&wide, &[]), Ok(12));
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn a_deep_way_round_a_cycle_counts_in_whatever_order_it_is_named() {
        // Schemas in a row, each also with what `back` adds. The root names all of them, from
        // the last one to the first.
        let row = |count: usize, back: &dyn Fn(usize) -> Value| {
            let mut defs = Map::new();
            for at in 1..=count {
                let mut all = vec![back(at)];
                if at < count {
                    all.push(json!({ "$ref": format!("#/$defs/{}", at + 1) }));
                }
                defs.insert(at.to_string(), json!({ "allOf": all }));
            }
            let last_first = (1..=count).rev();
            let named = last_first.map(|at| json!({ "$ref": format!("#/$defs/{at}") }));
            json!({ "$id": "u:row", "allOf": named.collect::<Vec<_>>(), "$defs": defs })
        };
        let to_root = |_: usize| json!({ "items": { "$ref": "#" } });
        let to_last =
            |at: usize| json!({ "items": { "$ref": format!("#/$defs/{}", at.max(2) - 1) } });
        for back in [&to_root as &dyn Fn(usize) -> Value, &to_last] {
            // Each step from one to the next has three levels.
            let within = depth(&row(40, back), &[]).expect("within the limit");
            assert!(within >= 120, "{within}");
            for count in [200, 20_000] {
                assert_eq!(depth(&row(count, back), &[]), Err("u:row".to_string()));
            }
        }
    }

    #[trace("FR-069-AC-58")]
    #[test]
    fn the_limit_holds_and_names_the_file() {
        let chain = |hops: usize| {
            let mut defs = Map::new();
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
        let chain = chain(MAX_SCHEMA_DEPTH);
        let failure = check_ref_depth(&chain, &BTreeMap::new(), Draft::Draft7);
        assert!(failure.is_err_and(|reason| reason.contains("u:chain nests deeper than 256")));
    }
}
