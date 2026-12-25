// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quire_rs::corpus::walk::{load_documents, load_repo};
use quire_rs::corpus::{CorpusMember, Spec};
use quire_rs::path_query::{
    query_paths, Address, Coverage, GapCode, Occurrence, OccurrenceLocation, OccurrenceTarget,
    OccurrenceValidity, OccurrenceVerification, PathQueryCorpus, PathQueryErrorCode,
    PathQueryModules, PathQueryRequest, Producer, ProducerKey, ReportStatus, SnapshotMember,
    SourceNode, SourceOccurrence,
};
use quire_rs::{Diagnostic, Registry};
use serde_json::{json, Value};

const FAMILY: &str = "acme/paths:telemetry";
const MANIFEST: &str = r#"
name: path-model
manifest_version: 1.0.0
version: 1.2.3
semantic:
  package: acme/paths
  contract_version: 1.0.0
  exports: [node]
  targets: [json-schema, markdown]
  mappings: [relationships, located-relationships]
edge_types:
  telemetry: {description: Samples carried to a receiver, category: structural}
object_types:
- name: node
  allowed_links: {telemetry: [node]}
  data_schema: {schema: node.json}
traceability:
  path_families:
    'acme/paths:telemetry':
      verb: telemetry
      from_types: [node]
      to_types: [node]
      declarations: [frontmatter, relationship_row]
      edge_fields: {signal: string}
      metadata_field: edge_metadata
  path_policies:
  - id: acme/telemetry
    version: '1'
    families:
      'acme/paths:telemetry': {directions: [forward, reverse], minimum_confidence: verified}
"#;

const SOURCE: &str = concat!(
    "\u{feff}---\r\nid: 'T7/振動'\r\nobject: node\r\ntype: node\r\n",
    "title: 'Télémétrie'\r\nrelationships:\r\n",
    "  - type: telemetry\r\n    target: ix://acme/archive/HISTORIAN # exact YAML entry stops here\r\n",
    "edge_metadata:\r\n",
    "  'frontmatter:0':\r\n",
    "    fields: {signal: vibration}\r\n",
    "    valid_from: '2026-04-01T09:00:00Z'\r\n",
    "    valid_until: '2026-04-01T11:00:00Z'\r\n",
    "    verification: {producer: filament, record_id: verified-yaml, record_revision: r2}\r\n",
    "  'row:measurement':\r\n",
    "    fields: {signal: vibration}\r\n",
    "    valid_from: '2026-04-01T09:00:00Z'\r\n",
    "    valid_until: '2026-04-01T11:00:00Z'\r\n",
    "  'row:missing':\r\n",
    "    fields: {signal: vibration}\r\n",
    "    verification: {producer: filament, record_id: verified-missing, record_revision: r2}\r\n",
    "---\r\n# Télémétrie\r\n\r\n## Relationships\r\n\r\n",
    "| Name | Verb | Target | Multiplicity |\r\n",
    "| --- | --- | --- | --- |\r\n",
    "| measurement | telemetry | ix://acme/archive/HISTORIAN | 1 |\r\n",
    "| broken | telemetry | ix://acme/archive/HISTORIAN | many |\r\n",
    "| missing | telemetry | ix://acme/archive/UNKNOWN | 1 |\r\n",
);

fn registry(manifest: &str) -> Registry {
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object", "properties": {
            "relations": {"type": "array"}, "edge_metadata": {"type": "object"},
            "medium": {"$ref": "https://schemas.agent-ix.org/semantic-core/0.4.4/Identifier.json"}
        },
    });
    let registry = Registry::from_inline_parts(
        manifest.as_bytes(),
        &BTreeMap::from([("node.json".to_owned(), schema.to_string())]),
    )
    .expect("load the real path module");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn request_body() -> Value {
    json!({
        "schema": "quire.path-query/v1",
        "policy": {"id":"acme/telemetry", "version":"1"},
        "members": [
            {"repo":"acme/turbine", "revision":"production-1", "coverage":"complete"},
            {"repo":"acme/archive", "revision":"archive-4", "coverage":"complete"}
        ],
        "scope":"staging", "as_of":"2026-04-01T09:00:00Z",
        "seeds":["ix://Acme/Turbine/T7%2F%E6%8C%AF%E5%8B%95"],
        "steps":[{
            "name":"measurement", "family":FAMILY, "direction":"forward",
            "from_types":["node"], "to_types":["node"], "repeat":{"min":1,"max":1},
            "where":[{"on":"edge","field":"signal","op":"eq","value":"vibration"}]
        }],
        "limits":{"max_depth":2, "max_paths":8, "max_work":30},
    })
}

fn request(body: &Value) -> PathQueryRequest {
    PathQueryRequest::from_json(&serde_json::to_vec(body).unwrap())
        .expect("valid path-query request")
}

#[test]
#[trace("FR-103-AC-1", "FR-103-AC-6", "FR-103-AC-9")]
fn resolved_load_retains_original_yaml_and_row_occurrences_with_rejections() {
    let registry = registry(MANIFEST);
    let modules = PathQueryModules::from_registry(&registry);
    let temp = tempfile::tempdir().expect("walk fixture directory");
    fs::create_dir(temp.path().join("spec")).unwrap();
    fs::write(temp.path().join("spec/source.md"), SOURCE).unwrap();
    let turbine = load_repo(temp.path());
    let target =
        "---\nid: HISTORIAN\nobject: node\ntype: node\nmedium: historian\n---\n# Historian\n";
    let archive = load_documents(vec![(
        PathBuf::from("spec/destination.md"),
        target.to_owned(),
    )]);
    let spec = Spec::from_members(vec![
        CorpusMember {
            identity: Some("acme/turbine".to_owned()),
            load: turbine,
        },
        CorpusMember {
            identity: Some("acme/archive".to_owned()),
            load: archive,
        },
    ])
    .unwrap();
    let snapshots = [
        SnapshotMember {
            repo: "acme/turbine".to_owned(),
            revision: "production-1".to_owned(),
            coverage: Coverage::Complete,
        },
        SnapshotMember {
            repo: "acme/archive".to_owned(),
            revision: "archive-4".to_owned(),
            coverage: Coverage::Complete,
        },
    ];
    let declaration = |start: &str, end: &str| {
        let start = SOURCE.find(start).unwrap();
        let end = start + SOURCE[start..].find(end).unwrap() + end.len();
        [start as u64, end as u64]
    };
    let spans = [
        declaration("- type: telemetry", "ix://acme/archive/HISTORIAN"),
        declaration("| measurement |", "| 1 |"),
    ];
    let locus = |span| Occurrence {
        repo: "acme/turbine".to_owned(),
        revision: "production-1".to_owned(),
        path: "spec/source.md".to_owned(),
        span,
        family: FAMILY.to_owned(),
    };
    let producer = |record_id: &str, revision: &str| ProducerKey {
        producer: Producer::Filament,
        record_id: record_id.to_owned(),
        record_revision: revision.to_owned(),
    };
    let missing_span = declaration("| missing |", "| 1 |");
    let qualified = BTreeMap::from([
        (locus(spans[0]), producer("verified-yaml", "r2")),
        (locus(spans[1]), producer("verified-row", "r2")),
        (locus(missing_span), producer("verified-missing", "r2")),
    ]);
    let wrong = BTreeMap::from([
        (locus(spans[0]), producer("verified-yaml", "r1")),
        (
            Occurrence {
                revision: "previous-snapshot".to_owned(),
                ..locus(spans[1])
            },
            producer("verified-row", "r2"),
        ),
        (
            locus([missing_span[0] + 1, missing_span[1]]),
            producer("verified-missing", "r2"),
        ),
    ]);
    let authored_only = PathQueryCorpus::from_spec(&spec, &registry, &snapshots).unwrap();
    let mismatched =
        PathQueryCorpus::from_spec_with_verifications(&spec, &registry, &snapshots, &wrong)
            .unwrap();
    let corpus =
        PathQueryCorpus::from_spec_with_verifications(&spec, &registry, &snapshots, &qualified)
            .unwrap();
    assert!(spec.documents().iter().all(|doc| !doc.body_is_parsed()));
    temp.close().unwrap();

    let mut input = request_body();
    let query = request(&input);
    for unqualified in [&authored_only, &mismatched] {
        let result = query_paths(Some(unqualified), &modules, &query).unwrap();
        assert!(result.paths.is_empty(), "{result:#?}");
        assert_eq!(
            result
                .gaps
                .iter()
                .filter(|gap| gap.code == GapCode::InsufficientConfidence)
                .count(),
            3
        );
    }
    let report = query_paths(Some(&corpus), &modules, &query).unwrap();
    assert_eq!(report.status, ReportStatus::Partial);
    assert_eq!(report.paths.len(), 2, "{report:#?}");
    assert_eq!(
        report.paths[0].root.as_str(),
        "ix://acme/turbine/T7%2F%E6%8C%AF%E5%8B%95"
    );
    for (path, span) in report.paths.iter().zip(spans) {
        let hop = &path.hops[0];
        assert_eq!(hop.reached.as_str(), "ix://acme/archive/HISTORIAN");
        assert_eq!(hop.occurrence.path, "spec/source.md");
        assert_eq!(hop.occurrence.span, span);
    }
    assert_eq!(
        report.gaps.iter().map(|gap| gap.code).collect::<Vec<_>>(),
        [GapCode::DanglingTarget, GapCode::InvalidDeclaration]
    );
    assert_eq!(
        report.gaps[0].reference.as_deref(),
        Some("ix://acme/archive/UNKNOWN")
    );
    assert_eq!(
        report.gaps[0].occurrence.as_ref().unwrap().span,
        missing_span
    );
    assert_eq!(
        report.gaps[1].occurrence.as_ref().unwrap().span,
        declaration("| broken |", "| many |")
    );

    input["steps"][0]["where"] =
        json!([{"on":"target","field":"medium","op":"eq","value":"historian"}]);
    let filtered = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
    assert_eq!(filtered.paths, report.paths);
    input["as_of"] = json!("2026-04-01T11:00:00Z");
    let expired = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
    assert!(expired.paths.is_empty(), "{expired:#?}");
    assert!(spec.documents().iter().all(|doc| !doc.body_is_parsed()));
}

#[test]
#[trace("FR-103-AC-10")]
fn malformed_queries_report_schema_order_escaped_keys_and_integer_syntax() {
    let valid = request_body().to_string();
    let wrong_schema_and_step = valid
        .replace("quire.path-query/v1", "bad-schema")
        .replace("forward", "sideways");
    for (bytes, pointer) in [
        (wrong_schema_and_step, "/schema"),
        (
            valid.replacen(
                r#""scope":"staging""#,
                r#""scope":"staging","scope":"other""#,
                1,
            ),
            "/scope",
        ),
        (
            valid.replacen(
                r#""scope":"staging""#,
                r#""scope":"staging","z":1,"a~/":2"#,
                1,
            ),
            "/a~0~1",
        ),
        (
            valid.replace(r#""value":"vibration""#, r#""value":1e0"#),
            "/steps/0/where/0/value",
        ),
        (
            valid.replace(
                r#""value":"vibration""#,
                r#""value":{"$serde_json::private::Number":"1"}"#,
            ),
            "/steps/0/where/0/value",
        ),
        (
            valid.replace(r#""value":"vibration""#, r#""value":-9223372036854775809"#),
            "/steps/0/where/0/value",
        ),
        (
            valid.replace("2026-04-01T09:00:00Z", "2025-02-29T09:00:00Z"),
            "/as_of",
        ),
        ("{\"scope\":".to_owned(), ""),
    ] {
        let error = PathQueryRequest::from_json(bytes.as_bytes()).expect_err(&bytes);
        assert_eq!(error.code, PathQueryErrorCode::InvalidRequest, "{bytes}");
        assert_eq!(error.subject, pointer, "{bytes}");
        assert_eq!(
            Diagnostic::from(error).to_json(),
            json!({
                "kind":"PathQueryError", "code":"invalid_request", "subject":pointer, "candidates":[]
            })
        );
    }
    for integer in ["-9223372036854775808", "9223372036854775807", "-0"] {
        let bytes = valid.replace(r#""value":"vibration""#, &format!(r#""value":{integer}"#));
        assert!(
            PathQueryRequest::from_json(bytes.as_bytes()).is_ok(),
            "{bytes}"
        );
    }
}

#[test]
#[trace("FR-103-AC-6")]
fn registry_policy_requires_one_disposition_per_family_and_one_declaration_per_version() {
    let (start, policy) = MANIFEST.split_once("  path_policies:\n").unwrap();
    let omit = format!(
        "{start}  path_policies:\n  - id: acme/telemetry\n    version: '1'\n    families: {{}}\n"
    );
    let duplicate = format!("{start}  path_policies:\n{policy}{policy}");
    let (policy_start, disposition) = policy.rsplit_once("      'acme/paths:telemetry':").unwrap();
    let present = format!("      'acme/paths:telemetry':{disposition}");
    let refusal = "      'acme/paths:telemetry': {directions: [], minimum_confidence: declared}\n";
    let duplicate_disposition = |first: &str, second: &str| {
        format!("{start}  path_policies:\n{policy_start}{first}{second}")
    };
    for manifest in [omit, duplicate] {
        let modules = PathQueryModules::from_registry(&registry(&manifest));
        let error = query_paths(None, &modules, &request(&request_body()))
            .expect_err("invalid loaded policy");
        assert_eq!(error.code, PathQueryErrorCode::InvalidPolicy);
        assert_eq!(error.subject, "acme/telemetry@1");
    }
    for manifest in [
        duplicate_disposition(&present, refusal),
        duplicate_disposition(refusal, &present),
    ] {
        let error = Registry::from_inline_parts(manifest.as_bytes(), &BTreeMap::new())
            .expect_err("a family given twice is a repeated key");
        assert!(
            error
                .to_string()
                .contains("acme/paths:telemetry' is given twice"),
            "{error}"
        );
    }
}

#[test]
#[trace("FR-103-AC-4", "FR-103-AC-6", "FR-103-AC-9")]
fn revision_checks_precede_seeds_and_unreadable_declarations_degrade_coverage() {
    let registry = registry(MANIFEST);
    let modules = PathQueryModules::from_registry(&registry);
    let source = "---\nid: NODE\nobject: node\ntype: node\nrelationships:\n  - type: false\n    target: LOST\n---\n";
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("acme/turbine".to_owned()),
        load: load_documents(vec![(PathBuf::from("spec/source.md"), source.to_owned())]),
    }])
    .unwrap();
    let snapshots = [SnapshotMember {
        repo: "acme/turbine".to_owned(),
        revision: "production-2".to_owned(),
        coverage: Coverage::Complete,
    }];
    let corpus = PathQueryCorpus::from_spec(&spec, &registry, &snapshots).unwrap();
    let mut input = request_body();
    input["seeds"] = json!(["malformed"]);
    let wrong_revision = query_paths(Some(&corpus), &modules, &request(&input)).unwrap_err();
    assert_eq!(wrong_revision.code, PathQueryErrorCode::RevisionMismatch);
    assert_eq!(wrong_revision.subject, "acme/turbine");
    input["members"][0]["revision"] = json!("production-2");
    input["seeds"] = json!(["ix://acme/turbine/NODE", "ix://acme/archive/ABSENT"]);
    input["steps"] = json!([]);
    let report = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
    assert_eq!(report.paths.len(), 1);
    assert_eq!(report.paths[0].root.as_str(), "ix://acme/turbine/NODE");
    assert_eq!(
        report.gaps.iter().map(|gap| gap.code).collect::<Vec<_>>(),
        [GapCode::MissingMember, GapCode::PartialSource]
    );
}

#[test]
#[trace("FR-103-AC-12")]
fn a_repeated_frontmatter_key_makes_its_member_partial() {
    let registry = registry(MANIFEST);
    let modules = PathQueryModules::from_registry(&registry);
    let gaps = |fields: &str| {
        let source = format!("---\nid: NODE\nobject: node\ntype: node\n{fields}---\n");
        let spec = Spec::from_members(vec![CorpusMember {
            identity: Some("acme/turbine".to_owned()),
            load: load_documents(vec![(PathBuf::from("spec/source.md"), source)]),
        }])
        .unwrap();
        let snapshots = [SnapshotMember {
            repo: "acme/turbine".to_owned(),
            revision: "production-2".to_owned(),
            coverage: Coverage::Complete,
        }];
        let corpus = PathQueryCorpus::from_spec(&spec, &registry, &snapshots).unwrap();
        let mut input = request_body();
        input["members"][0]["revision"] = json!("production-2");
        input["seeds"] = json!(["ix://acme/turbine/NODE"]);
        input["steps"] = json!([]);
        let report = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
        report.gaps.iter().map(|gap| gap.code).collect::<Vec<_>>()
    };
    assert!(gaps("status: a\nstatus: b\n").contains(&GapCode::PartialSource));
    assert!(!gaps("status: a\n").contains(&GapCode::PartialSource));
}

#[test]
#[trace("FR-103-AC-6", "FR-103-AC-7")]
fn a_prepared_corpus_requires_its_original_family_model_and_export_premises() {
    let original = registry(MANIFEST);
    let modules = PathQueryModules::from_registry(&original);
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("acme/turbine".to_owned()),
        load: load_documents(vec![(
            PathBuf::from("spec/source.md"),
            "---\nid: NODE\nobject: node\ntype: node\n---\n".to_owned(),
        )]),
    }])
    .unwrap();
    let snapshots = [SnapshotMember {
        repo: "acme/turbine".to_owned(),
        revision: "production-1".to_owned(),
        coverage: Coverage::Complete,
    }];
    let corpus = PathQueryCorpus::from_spec(&spec, &original, &snapshots).unwrap();
    let mut input = request_body();
    input["members"] = json!(snapshots);
    input["seeds"] = json!(["ix://acme/turbine/NODE"]);
    input["steps"] = json!([]);
    input["evidence"] = json!({ "required_kinds": ["authority"], "records": [{
        "kind": "authority", "producer": "quoin", "record_id": "Q-1", "record_revision": "proof-1",
        "state": "current", "outcome": "allow",
        "binding": {"root": "ix://acme/turbine/NODE", "hops": [], "scope": "staging", "as_of": "2026-04-01T09:00:00Z",
            "members": [{"repo": "acme/turbine", "revision": "production-1"}], "policy": input["policy"]},
        "premises": {"format": "quire-assurance", "format_version": 1,
            "modules": [{"name": "path-model", "version": "1.2.4", "schemas": [{"archetype": "node"}]}]},
    }] });
    let query = request(&input);
    let report = query_paths(Some(&corpus), &modules, &query).unwrap();
    assert!(report.paths[0].evidence.is_empty());
    assert!(report
        .gaps
        .iter()
        .any(|gap| gap.code == GapCode::EvidencePremiseMismatch));

    for (changed, accepts_proof) in [
        (MANIFEST.replace("version: 1.2.3", "version: 1.2.4"), true),
        (
            MANIFEST.replace(
                "edge_fields: {signal: string}",
                "edge_fields: {signal: boolean}",
            ),
            false,
        ),
    ] {
        let changed_registry = registry(&changed);
        let changed_modules = PathQueryModules::from_registry(&changed_registry);
        let changed_corpus =
            PathQueryCorpus::from_spec(&spec, &changed_registry, &snapshots).unwrap();
        let fresh = query_paths(Some(&changed_corpus), &changed_modules, &query).unwrap();
        assert_eq!(fresh.paths.len(), 1);
        assert_eq!(fresh.paths[0].evidence.len(), usize::from(accepts_proof));
        let error = query_paths(Some(&corpus), &changed_modules, &query)
            .expect_err("old index with a changed registry");
        assert_eq!(error.code, PathQueryErrorCode::InvalidPolicy);
        assert_eq!(error.subject, "acme/telemetry@1");
    }
}

#[test]
#[trace("FR-103-AC-1", "FR-103-AC-6")]
fn equivalent_resolved_copies_collapse_before_indexing() {
    let registry = registry(&MANIFEST.replace(
        "minimum_confidence: verified",
        "minimum_confidence: declared",
    ));
    let modules = PathQueryModules::from_registry(&registry);
    let input = request_body();
    let members: Vec<SnapshotMember> = serde_json::from_value(input["members"].clone()).unwrap();
    let source = Address::parse(input["seeds"][0].as_str().unwrap()).unwrap();
    let target = Address::new("acme/archive", "HISTORIAN").unwrap();
    let nodes = [&source, &target]
        .into_iter()
        .map(|address| SourceNode {
            address: address.clone(),
            node_type: Some("node".to_owned()),
            fields: BTreeMap::new(),
        })
        .collect::<Vec<_>>();
    let edge = SourceOccurrence {
        location: OccurrenceLocation {
            repo: "acme/turbine".to_owned(),
            revision: "production-1".to_owned(),
            path: "spec/source.md".to_owned(),
            span: Some([4, 18]),
            family: FAMILY.to_owned(),
        },
        source,
        target: OccurrenceTarget::Resolved(target.clone()),
        fields: Some(BTreeMap::from([("signal".to_owned(), json!("vibration"))])),
        validity: OccurrenceValidity::Interval {
            from: None,
            until: None,
        },
        verification: OccurrenceVerification::Declared,
    };
    let copy = SourceOccurrence {
        target: OccurrenceTarget::ResolvedAuthored {
            reference: target.to_string(),
            address: target,
        },
        ..edge.clone()
    };
    for occurrences in [vec![edge.clone(), copy.clone()], vec![copy, edge]] {
        let corpus = PathQueryCorpus::from_occurrences(
            members.clone(),
            nodes.clone(),
            occurrences,
            &modules,
        );
        let report = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
        assert_eq!(report.status, ReportStatus::Complete, "{report:#?}");
        assert_eq!(report.paths.len(), 1);
        assert_eq!(
            report.paths[0].hops[0].reached.as_str(),
            "ix://acme/archive/HISTORIAN"
        );
    }
}

#[test]
#[trace("FR-103-AC-4", "FR-103-AC-7")]
fn contradictory_native_records_are_reported_when_the_corpus_is_absent() {
    let modules = PathQueryModules::from_registry(&registry(MANIFEST));
    let mut input = request_body();
    input["limits"]["max_work"] = json!(1);
    let first = json!({
        "kind":"observation", "producer":"filament", "record_id":"F-1", "record_revision":"run-1",
        "state":"current", "outcome":"executed", "premises":null,
        "binding":{"root":"ix://acme/archive/HISTORIAN", "hops":[], "scope":"elsewhere", "as_of":"2026-04-01T09:00:00Z",
            "members":[{"repo":"acme/archive", "revision":"archive-4"}], "policy":input["policy"]},
    });
    let mut second = first.clone();
    second["outcome"] = json!("denied_attempt");
    input["evidence"] = json!({"required_kinds":["observation"], "records":[first,second]});
    let report = query_paths(None, &modules, &request(&input)).unwrap();
    assert_eq!(report.status, ReportStatus::Partial);
    assert!(report.paths.is_empty());
    assert!(report.truncation.is_empty());
    assert_eq!(
        report.gaps.iter().map(|gap| gap.code).collect::<Vec<_>>(),
        [
            GapCode::AmbiguousEvidence,
            GapCode::MissingMember,
            GapCode::MissingMember
        ]
    );
    assert_eq!(
        report.gaps[0].evidence_ref,
        Some(ProducerKey {
            producer: Producer::Filament,
            record_id: "F-1".to_owned(),
            record_revision: "run-1".to_owned(),
        })
    );
}

/// PLAT-2581: a member with a document that was not read never gives a
/// complete report, and the report names the document.
#[test]
#[trace("FR-103-AC-4", "FR-103-AC-11")]
fn a_member_with_an_unread_document_is_partial_and_names_it() {
    let registry = registry(MANIFEST);
    let modules = PathQueryModules::from_registry(&registry);
    let target = "---\nid: HISTORIAN\nobject: node\ntype: node\n---\n# Historian\n";
    let source = "---\nid: SENSOR\nobject: node\ntype: node\nrelationships:\n  - type: telemetry\n    target: ix://acme/archive/HISTORIAN\n---\n# Sensor\n";
    let gaps_of = |load| {
        let spec = Spec::from_members(vec![CorpusMember {
            identity: Some("acme/archive".to_owned()),
            load,
        }])
        .unwrap();
        let corpus = PathQueryCorpus::from_spec(
            &spec,
            &registry,
            &[SnapshotMember {
                repo: "acme/archive".to_owned(),
                revision: "archive-4".to_owned(),
                coverage: Coverage::Complete,
            }],
        )
        .unwrap();
        let mut input = request_body();
        input["seeds"] = json!(["ix://acme/archive/HISTORIAN"]);
        input["members"] =
            json!([{"repo":"acme/archive", "revision":"archive-4", "coverage":"complete"}]);
        let report = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
        assert_eq!(
            report.status == ReportStatus::Complete,
            report.gaps.is_empty()
        );
        report
            .gaps
            .into_iter()
            .map(|gap| (gap.code, gap.repo, gap.reference))
            .collect::<Vec<_>>()
    };
    let gap = |path: &str| {
        (
            GapCode::PartialSource,
            Some("acme/archive".to_owned()),
            Some(path.to_owned()),
        )
    };
    let load = |text: &str| {
        load_documents(vec![
            (PathBuf::from("spec/historian.md"), target.to_owned()),
            (PathBuf::from("spec/sensor.md"), text.to_owned()),
        ])
    };

    // Frontmatter without its closing fence.
    let unclosed = source.replace("---\n# Sensor\n", "\nThe sensor.\n");
    assert_eq!(gaps_of(load(&unclosed)), [gap("spec/sensor.md")]);
    // The same below a comment and below a blank line, and a block that lost its
    // opening fence.
    for damaged in [
        unclosed.replacen("---\n", "---\n# grant record\n", 1),
        unclosed.replacen("---\n", "---\n\n", 1),
        source.replacen("---\n", "", 1),
    ] {
        assert_eq!(
            gaps_of(load(&damaged)),
            [gap("spec/sensor.md")],
            "{damaged}"
        );
    }
    // No frontmatter at all, under a heading that states an id.
    assert_eq!(
        gaps_of(load("# SENSOR-1\n\nThe sensor.\n")),
        [gap("spec/sensor.md")]
    );
    // The first id a file states is of a kind that does not count, a later one
    // is of a kind that does.
    let numbered = "---\nid: FR-001\nobject: node\ntype: node\n---\n# First\n";
    for (path, text) in [
        ("spec/SHA-256-hashing.md", "# FR-002: Hashing\n"),
        (
            "spec/ISO-9001.md",
            "# ISO-9001\n\n| FR-002-AC-1 | It holds |\n",
        ),
    ] {
        let load = load_documents(vec![
            (PathBuf::from("spec/historian.md"), target.to_owned()),
            (PathBuf::from("spec/FR-001.md"), numbered.to_owned()),
            (PathBuf::from(path), text.to_owned()),
        ]);
        assert_eq!(gaps_of(load), [gap(path)], "{path}");
    }
    // A document of a type in the wrong letter case, and one with a relationship
    // that cannot be read.
    for (from, to) in [
        ("\ntype: node", "\ntype: Node"),
        ("- type: telemetry", "- type: false"),
    ] {
        let text = source.replace(from, to);
        assert_ne!(text, source);
        assert_eq!(gaps_of(load(&text)), [gap("spec/sensor.md")], "{to}");
    }
    // A document that the caller of the engine could not read.
    let mut skipped = load(source);
    skipped.diagnostics.push(Diagnostic::DocumentUnreadable {
        path: PathBuf::from("spec/other.md"),
        reason: "symbolic link not followed".to_owned(),
    });
    assert_eq!(gaps_of(skipped), [gap("spec/other.md")]);
    // A record that lost its content, or its frontmatter and kept only prose.
    for text in [
        "",
        " \n\t\r\n",
        "\u{feff}\n",
        "# Approved grant\nsome prose\n",
    ] {
        assert_eq!(gaps_of(load(text)), [gap("spec/sensor.md")], "{text:?}");
    }
    // Everything was read.
    assert_eq!(gaps_of(load(source)), []);

    // The same from a directory: a linked document and a linked folder.
    let temp = tempfile::tempdir().expect("walk fixture directory");
    let write = |path: &str, text: &str| {
        let path = temp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("spec/historian.md", target);
    write("shared/sensor.md", source);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let spec = temp.path().join("spec");
        symlink("../shared/sensor.md", spec.join("sensor.md")).unwrap();
        symlink("../shared", spec.join("shared")).unwrap();
        assert_eq!(gaps_of(load_repo(&spec)), [gap("sensor.md"), gap("shared")]);
    }
}

/// The paths that a path query names as partial for a member walked from `walk`.
fn partial_paths(walk: &Path) -> Vec<String> {
    let manifest = MANIFEST.replace(
        "traceability:\n",
        "traceability:\n  exclude: ['spec/fixtures/**']\n",
    );
    let registry = registry(&manifest);
    let modules = PathQueryModules::from_registry(&registry);
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("acme/turbine".to_owned()),
        load: load_repo(walk),
    }])
    .unwrap();
    let snapshots = [SnapshotMember {
        repo: "acme/turbine".to_owned(),
        revision: "production-2".to_owned(),
        coverage: Coverage::Complete,
    }];
    let corpus = PathQueryCorpus::from_spec(&spec, &registry, &snapshots).unwrap();
    let mut input = request_body();
    input["members"][0]["revision"] = json!("production-2");
    input["seeds"] = json!(["ix://acme/turbine/NODE"]);
    input["steps"] = json!([]);
    let report = query_paths(Some(&corpus), &modules, &request(&input)).unwrap();
    report
        .gaps
        .into_iter()
        .filter(|gap| gap.code == GapCode::PartialSource)
        .map(|gap| gap.reference.unwrap_or_default())
        .collect()
}

const NODE_FILE: (&str, &str) = (
    "spec/node.md",
    "---\nid: NODE\nobject: node\ntype: node\n---\n",
);
const BROKEN: &str = "---\nid: LOST\n";
const EXCLUDED_FILE: (&str, &str) = ("spec/fixtures/broken.md", BROKEN);
const KEPT_FILE: (&str, &str) = ("spec/broken.md", BROKEN);

fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

/// Run one test of this binary again with `directory` as the working directory,
/// which a test cannot change for itself beside others.
fn rerun_in(test: &str, directory: &Path, variables: &[(&str, &str)]) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact"])
        .envs(variables.iter().copied())
        .current_dir(directory)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "in {}:\n{stdout}",
        directory.display()
    );
}

#[test]
#[trace("FR-103-AC-11")]
fn unread_paths_of_a_walk_below_the_repository_root_are_written_from_it() {
    let gaps = |files: &[(&str, &str)]| {
        let dir = tree(files);
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        partial_paths(&dir.path().join("spec"))
    };
    assert_eq!(gaps(&[NODE_FILE, EXCLUDED_FILE]), Vec::<String>::new());
    assert_eq!(
        gaps(&[NODE_FILE, EXCLUDED_FILE, KEPT_FILE]),
        ["spec/broken.md"]
    );
    // With no document loaded the path is still written from the repository.
    assert_eq!(gaps(&[EXCLUDED_FILE, KEPT_FILE]), ["spec/broken.md"]);
    // A loaded document whose relationships cannot be read: under an entry that
    // is no relationship, of an unknown type as well, and in a document with no
    // id. Each is one gap.
    for head in [
        "id: SENSOR\ntype: node",
        "id: SENSOR\ntype: Node",
        "type: node",
    ] {
        let sensor = format!(
            "---\n{head}\nobject: node\nrelationships:\n  - type: false\n    \
             target: ix://acme/turbine/NODE\n---\n"
        );
        assert_eq!(
            gaps(&[NODE_FILE, ("spec/deep/sensor.md", &sensor)]),
            ["spec/deep/sensor.md"],
            "{head}"
        );
    }
}

/// A file without frontmatter is named when it is blank, or is prose in a
/// record folder.
#[test]
#[trace("FR-103-AC-13")]
fn a_blank_file_or_prose_in_a_record_folder_is_partial_and_prose_elsewhere_is_not() {
    let gaps = |files: &[(&str, &str)]| {
        let dir = tree(files);
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        partial_paths(dir.path())
    };
    const PROSE: &str = "# Notes\n\nsome prose\n";
    let record = "---\nid: NODE\nobject: node\ntype: node\n---\n";
    // Ordinary prose: at the root beside a record, in folders that hold no
    // record, in a README with text, and where the model excludes it.
    assert_eq!(
        gaps(&[
            ("root.md", record),
            ("docs/guide.md", PROSE),
            ("docs/deep/guide.md", PROSE),
            ("grants/node.md", record),
            ("grants/README.md", PROSE),
            ("spec/readme.md", PROSE),
            ("spec/fixtures/lost.md", PROSE),
            ("spec/fixtures/empty.md", ""),
        ]),
        Vec::<String>::new()
    );
    // A folder that holds a record, a folder below it, and `spec` itself.
    assert_eq!(
        gaps(&[
            ("grants/node.md", record),
            ("grants/lost.md", PROSE),
            ("grants/old/lost.md", PROSE),
            ("spec/a/b/lost.md", PROSE),
            ("docs/empty.md", ""),
            ("docs/README.md", "  \n\n"),
        ]),
        [
            "docs/README.md",
            "docs/empty.md",
            "grants/lost.md",
            "grants/old/lost.md",
            "spec/a/b/lost.md",
        ]
    );
    // The member root counts for the files that stand in it.
    assert_eq!(
        gaps(&[("root.md", record), ("lost.md", PROSE)]),
        ["lost.md"]
    );
    // A document of no loaded archetype makes no record folder.
    let skill = "---\nname: a-skill\ntype: skill\n---\n";
    assert_eq!(
        gaps(&[("skills/SKILL.md", skill), ("skills/notes.md", PROSE)]),
        Vec::<String>::new()
    );
    // With nothing loaded the path is still written from the repository.
    assert_eq!(gaps(&[("spec/lost.md", PROSE)]), ["spec/lost.md"]);
    assert_eq!(gaps(&[("spec/empty.md", "")]), ["spec/empty.md"]);

    // A member below its repository root has its own record folders.
    let member = |files: &[(&str, &str)]| {
        let dir = tree(files);
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        partial_paths(&dir.path().join("m"))
    };
    assert_eq!(member(&[("m/spec/access.md", PROSE)]), ["m/spec/access.md"]);
    assert_eq!(
        member(&[
            ("m/spec/roles/node.md", record),
            ("m/spec/grants/lost.md", PROSE),
        ]),
        ["m/spec/grants/lost.md"]
    );
    assert_eq!(
        member(&[("m/node.md", record), ("m/docs/guide.md", PROSE)]),
        Vec::<String>::new()
    );
    // Without `.git`: a walk of `spec` itself, and a member of which nothing
    // was loaded.
    let dir = tree(&[
        ("spec/roles/node.md", record),
        ("spec/grants/lost.md", PROSE),
    ]);
    assert_eq!(partial_paths(&dir.path().join("spec")), ["grants/lost.md"]);
    let dir = tree(&[("m/spec/access.md", PROSE)]);
    let walk = dir.path().join("m");
    assert_eq!(
        partial_paths(&walk),
        [walk.join("spec/access.md").to_str().unwrap()]
    );
}

/// With no document and no `.git` nothing says where the walk or the repository
/// began, so the path is the one the loader gave.
#[test]
#[trace("FR-103-AC-11")]
fn an_unread_path_outside_a_repository_with_no_document_is_kept_as_given() {
    let dir = tree(&[KEPT_FILE]);
    let spec = dir.path().join("spec");
    assert_eq!(
        partial_paths(&spec),
        [spec.join("broken.md").to_str().unwrap()]
    );
}

#[test]
#[trace("FR-103-AC-11")]
fn unread_paths_of_a_relative_walk_root_are_written_from_the_repository() {
    const WALK: &str = "QUIRE_TEST_RELATIVE_WALK";
    if let Ok(walk) = std::env::var(WALK) {
        assert_eq!(partial_paths(Path::new(&walk)), ["spec/broken.md"]);
        return;
    }
    let dir = tree(&[NODE_FILE, EXCLUDED_FILE, KEPT_FILE]);
    fs::create_dir_all(dir.path().join(".git")).unwrap();
    let name = "unread_paths_of_a_relative_walk_root_are_written_from_the_repository";
    rerun_in(name, &dir.path().join("spec"), &[(WALK, ".")]);
    rerun_in(name, &dir.path().join("spec/fixtures"), &[(WALK, "..")]);
}

/// Supplied documents have repository-relative paths, so what the process runs
/// in says nothing about them.
#[test]
#[trace("FR-103-AC-11")]
fn supplied_unread_paths_do_not_depend_on_the_working_directory() {
    let dir = tree(&[("src/x", "")]);
    let name = "a_member_with_an_unread_document_is_partial_and_names_it";
    rerun_in(name, dir.path(), &[]);
    rerun_in(name, &dir.path().join("src"), &[]);
}
