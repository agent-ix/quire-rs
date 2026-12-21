// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Expands the compact FR-103 fixture dictionaries into query and report values.

use std::collections::BTreeMap;
use std::fmt::Write;

use indexmap::IndexMap;
use quire_rs::path_query::{
    Address, Coverage, EvidencePremises, OccurrenceLocation, OccurrenceTarget, OccurrenceValidity,
    OccurrenceVerification, PathFamily, PathPolicy, PathQueryCorpus, PathQueryModules, ProducerKey,
    SnapshotMember, SourceNode, SourceOccurrence, UtcTime,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

type Object = Map<String, Value>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vectors {
    pub(super) schema: String,
    types: Vec<String>,
    assurance_premises: Value,
    families: IndexMap<String, Value>,
    policy: Value,
    query: Object,
    nodes: IndexMap<String, Node>,
    edges: IndexMap<String, Edge>,
    steps: BTreeMap<String, Value>,
    paths: BTreeMap<String, Path>,
    records: BTreeMap<String, Record>,
    pub(super) cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Node(String, String, String);

#[derive(Deserialize)]
struct Edge(
    String,
    String,
    String,
    String,
    [u64; 2],
    BTreeMap<String, Value>,
    #[serde(default)] Option<[Option<String>; 2]>,
);

#[derive(Deserialize)]
struct Path(String, Vec<[String; 2]>);

#[derive(Deserialize)]
struct Record(
    String,
    String,
    String,
    String,
    String,
    Value,
    #[serde(default)] RecordOptions,
);

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordOptions {
    #[serde(default)]
    binding: Object,
    state: Option<String>,
    #[serde(default, deserialize_with = "explicit_json")]
    premises: Option<Value>,
}

fn explicit_json<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Case {
    pub(super) id: String,
    seeds: Vec<String>,
    steps: Vec<String>,
    #[serde(default, rename = "override")]
    overrides: Object,
    #[serde(default)]
    add_members: Vec<Value>,
    #[serde(default)]
    duplicate_nodes: Vec<String>,
    #[serde(default)]
    verification: BTreeMap<String, Value>,
    #[serde(default)]
    pub(super) reverse_input: bool,
    evidence: Option<Evidence>,
    expect: Option<Report>,
    expect_error: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    required_kinds: Vec<String>,
    records: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    status: String,
    paths: Vec<String>,
    #[serde(default)]
    joins: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    gaps: Vec<Gap>,
    #[serde(default)]
    truncation: Vec<String>,
}

#[derive(Deserialize)]
struct Gap(
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    #[serde(default)] Option<String>,
);

impl Vectors {
    pub(super) fn request(&self, case: &Case, reverse: bool) -> Object {
        let mut request = self.query.clone();
        request.extend(case.overrides.clone());

        let mut seeds: Vec<_> = case.seeds.iter().map(|seed| self.address(seed)).collect();
        let members = request
            .get_mut("members")
            .and_then(Value::as_array_mut)
            .expect("fixture request members");
        members.extend(case.add_members.iter().cloned());
        if reverse {
            members.reverse();
            seeds.reverse();
        }

        request.insert("seeds".into(), json!(seeds));
        let steps: Vec<_> = case.steps.iter().map(|label| &self.steps[label]).collect();
        request.insert("steps".into(), json!(steps));

        if let Some(evidence) = &case.evidence {
            let records: Vec<_> = evidence
                .records
                .iter()
                .map(|label| self.request_record(label, &request))
                .collect();
            request.insert(
                "evidence".into(),
                json!({"required_kinds": evidence.required_kinds, "records": records}),
            );
        }
        request
    }

    pub(super) fn modules(&self, reverse: bool) -> PathQueryModules {
        let mut families: Vec<_> = self
            .families
            .iter()
            .map(|(name, wire)| {
                let family: PathFamily =
                    serde_json::from_value(wire.clone()).expect("fixture path family");
                (name.clone(), family)
            })
            .collect();
        if reverse {
            families.reverse();
        }
        let policy: PathPolicy =
            serde_json::from_value(self.policy.clone()).expect("fixture path policy");
        let premises: EvidencePremises = serde_json::from_value(self.assurance_premises.clone())
            .expect("fixture module premises");
        let target_fields = self
            .types
            .iter()
            .map(|node_type| (node_type.clone(), BTreeMap::new()))
            .collect();
        PathQueryModules::new(families, vec![policy], target_fields, Some(premises))
    }

    pub(super) fn corpus(
        &self,
        case: &Case,
        request: &Object,
        reverse: bool,
        modules: &PathQueryModules,
    ) -> Option<PathQueryCorpus> {
        let mut members: Vec<SnapshotMember> =
            serde_json::from_value(request["members"].clone()).expect("fixture snapshot members");
        members.retain(|member| member.coverage != Coverage::Unavailable);
        if members.is_empty() {
            return None;
        }

        for member in &mut members {
            member.revision = self.snapshot_revision(&member.repo).to_owned();
        }
        let available = |repo: &str| members.iter().any(|member| member.repo == repo);
        let mut nodes: Vec<_> = self
            .nodes
            .values()
            .chain(case.duplicate_nodes.iter().map(|label| &self.nodes[label]))
            .filter(|Node(repo, ..)| available(repo))
            .map(|node @ Node(_, _, node_type)| SourceNode {
                address: source_address(node),
                node_type: Some(node_type.clone()),
                fields: BTreeMap::new(),
            })
            .collect();
        let mut occurrences: Vec<_> = self
            .edges
            .iter()
            .filter(|(_, edge)| available(&self.nodes[&edge.0].0))
            .map(|(label, edge)| self.source_occurrence(case, label, edge))
            .collect();
        if reverse {
            nodes.reverse();
            occurrences.reverse();
        }
        Some(PathQueryCorpus::from_occurrences(
            members,
            nodes,
            occurrences,
            modules,
        ))
    }

    fn source_occurrence(&self, case: &Case, label: &str, edge: &Edge) -> SourceOccurrence {
        let Edge(source, target, _, _, _, fields, interval) = edge;
        let parse_time = |time: &String| UtcTime::parse(time).expect("fixture interval endpoint");
        let validity = match interval {
            Some([from, until]) => OccurrenceValidity::Interval {
                from: from.as_ref().map(parse_time),
                until: until.as_ref().map(parse_time),
            },
            None => OccurrenceValidity::Interval {
                from: None,
                until: None,
            },
        };
        let verification = match case.verification.get(label) {
            Some(wire) => {
                let key: ProducerKey =
                    serde_json::from_value(wire.clone()).expect("fixture verification key");
                OccurrenceVerification::Verified(key)
            }
            None => OccurrenceVerification::Declared,
        };
        let target_node = self.nodes.get(target).or_else(|| {
            let address = Address::parse(target)?;
            self.nodes
                .values()
                .find(|node| source_address(node) == address)
        });
        SourceOccurrence {
            location: self.location(edge),
            source: source_address(&self.nodes[source]),
            target: target_node.map_or_else(
                || OccurrenceTarget::Dangling(Some(target.clone())),
                |node| OccurrenceTarget::Resolved(source_address(node)),
            ),
            fields: Some(fields.clone()),
            validity,
            verification,
        }
    }

    pub(super) fn expected(&self, case: &Case) -> Result<Value, Value> {
        let expected = match (&case.expect, &case.expect_error) {
            (Some(report), None) => report,
            (None, Some(error)) => return Err(error.clone()),
            _ => panic!("{} must specify one outcome", case.id),
        };
        let request = self.request(case, false);
        let paths: Vec<_> = expected
            .paths
            .iter()
            .map(|label| {
                let mut path = self.path(label);
                let evidence: Vec<_> = expected
                    .joins
                    .get(label)
                    .into_iter()
                    .flatten()
                    .map(|label| self.joined_record(label))
                    .collect();
                path.insert("evidence".into(), json!(evidence));
                path
            })
            .collect();
        let gaps: Vec<_> = expected.gaps.iter().map(|gap| self.gap(gap)).collect();
        Ok(json!({
            "schema": "quire.path-report/v1",
            "policy": request["policy"],
            "scope": request["scope"],
            "as_of": request["as_of"],
            "members": ordered_members(&request),
            "limits": request["limits"],
            "paths": paths,
            "gaps": gaps,
            "truncation": expected.truncation,
            "status": expected.status,
        }))
    }

    fn snapshot_revision(&self, repo: &str) -> &str {
        self.query["members"]
            .as_array()
            .expect("fixture base members")
            .iter()
            .find(|member| member["repo"] == repo)
            .and_then(|member| member["revision"].as_str())
            .unwrap_or_else(|| panic!("no fixture snapshot for {repo}"))
    }

    fn location(&self, edge: &Edge) -> OccurrenceLocation {
        let Edge(source, _, family, path, span, ..) = edge;
        let Node(repo, ..) = &self.nodes[source];
        OccurrenceLocation {
            revision: self.snapshot_revision(repo).to_owned(),
            repo: repo.clone(),
            path: path.clone(),
            span: Some(*span),
            family: family.clone(),
        }
    }

    fn occurrence(&self, label: &str) -> Value {
        let location = self.location(&self.edges[label]);
        json!({
            "repo": location.repo,
            "revision": location.revision,
            "path": location.path,
            "span": location.span,
            "family": location.family,
        })
    }

    fn address(&self, label: &str) -> String {
        let Some(Node(repo, id, _)) = self.nodes.get(label) else {
            return label.to_owned();
        };
        let mut address = format!("ix://{}/", repo.to_ascii_lowercase());
        for byte in id.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                address.push(char::from(byte));
            } else {
                write!(address, "%{byte:02X}").expect("write to a string");
            }
        }
        address
    }

    fn path(&self, label: &str) -> Object {
        let Path(root, hops) = &self.paths[label];
        let hops: Vec<_> = hops
            .iter()
            .map(|[step_label, edge_label]| {
                let step = &self.steps[step_label];
                let Edge(source, target, ..) = &self.edges[edge_label];
                let reached = match step["direction"].as_str() {
                    Some("forward") => self.address(target),
                    Some("reverse") => self.address(source),
                    other => panic!("invalid fixture path direction {other:?}"),
                };
                json!({
                    "step": step["name"],
                    "direction": step["direction"],
                    "occurrence": self.occurrence(edge_label),
                    "reached": reached,
                })
            })
            .collect();
        Object::from_iter([
            ("root".into(), json!(self.address(root))),
            ("hops".into(), json!(hops)),
        ])
    }

    fn gap(&self, gap: &Gap) -> Value {
        let Gap(code, repo, step, edge, reference, path, record) = gap;
        json!({
            "code": code,
            "repo": repo,
            "step": step,
            "occurrence": edge.as_deref().map(|label| self.occurrence(label)),
            "reference": reference,
            "path": path.as_deref().map(|label| self.path(label)),
            "evidence_ref": record.as_deref().map(|label| self.record_key(label)),
        })
    }

    fn request_record(&self, label: &str, request: &Object) -> Value {
        let Record(_, path, _, _, _, _, options) = &self.records[label];
        let mut binding = self.path(path);
        let members: Vec<_> = ordered_members(request)
            .into_iter()
            .map(|member| json!({"repo": member["repo"], "revision": member["revision"]}))
            .collect();
        binding.insert("members".into(), json!(members));
        for key in ["scope", "as_of", "policy"] {
            binding.insert(key.into(), request[key].clone());
        }
        binding.extend(options.binding.clone());

        let mut record = self.joined_record(label);
        record.insert("binding".into(), json!(binding));
        record.insert(
            "state".into(),
            json!(options.state.as_deref().unwrap_or("current")),
        );
        json!(record)
    }

    fn record_key(&self, label: &str) -> Object {
        let Record(_, _, producer, record_id, record_revision, ..) = &self.records[label];
        Object::from_iter([
            ("producer".into(), json!(producer)),
            ("record_id".into(), json!(record_id)),
            ("record_revision".into(), json!(record_revision)),
        ])
    }

    fn joined_record(&self, label: &str) -> Object {
        let Record(kind, _, producer, _, _, outcome, options) = &self.records[label];
        let premises = options.premises.clone().unwrap_or_else(|| {
            if producer == "quoin" {
                self.assurance_premises.clone()
            } else {
                Value::Null
            }
        });
        let mut record = self.record_key(label);
        record.insert("kind".into(), json!(kind));
        record.insert("outcome".into(), outcome.clone());
        record.insert("premises".into(), premises);
        record
    }
}

fn source_address(Node(repo, local_id, _): &Node) -> Address {
    Address::new(repo, local_id).expect("fixture source node address")
}

fn ordered_members(request: &Object) -> Vec<Value> {
    let mut members = request["members"]
        .as_array()
        .expect("fixture members")
        .clone();
    members.sort_by(|left, right| left["repo"].as_str().cmp(&right["repo"].as_str()));
    members
}
