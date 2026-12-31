//! The root crate's integration tests, linked as one test binary.
//!
//! Cargo builds every file directly under `tests/` as its own executable and
//! links the whole library into each. These suites are modules of one target
//! instead (PLAT-940). `concurrency` (`cfg(loom)`) and `corpus_concurrency`
//! (sanitizer lane) stay separate `[[test]]` targets; see `Cargo.toml`.

#[cfg(feature = "ada-symbols")]
mod ada_symbols;
#[cfg(not(feature = "ada-symbols"))]
mod ada_unavailable;
mod assurance_boundary;
mod assurance_export;
mod audit_table;
mod bundle_validate;
mod c_cpp_marks;
mod c_cpp_symbols;
mod clause_members;
mod clause_overlay;
mod clause_publishable;
mod combinatorial;
mod core_record;
mod corpus_case;
mod corpus_cases;
mod corpus_recall;
mod corpus_walk;
mod coverage_architecture;
mod coverage_baseline;
mod coverage_matrix;
mod coverage_rollup;
mod cross_repo;
mod crosswalk_sets;
mod csharp_symbols;
mod declaration_drop;
mod declared_reference_fields;
#[cfg(any(
    feature = "c-symbols",
    feature = "cpp-symbols",
    feature = "python-symbols",
    feature = "rust-symbols",
    feature = "shell-symbols",
    feature = "typescript-symbols"
))]
mod deep_nesting;
mod described_fields;
mod design_join;
mod design_matrix;
mod determinism;
mod edge_target_kinds;
mod error_snapshots;
mod evidence_kinds;
mod field_limits;
mod field_links;
mod field_rules;
mod filament_boundary_audit;
mod filament_core_fixtures;
mod flow_rule_rows;
mod flow_rules;
mod formalizes_relation;
mod frontmatter_owned_keys;
mod go_marks;
#[cfg(feature = "go-symbols")]
mod go_symbols;
#[cfg(not(feature = "go-symbols"))]
mod go_unavailable;
mod hardening_properties;
mod id_column_lists;
#[cfg(all(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
mod impact_languages;
#[cfg(feature = "rust-symbols")]
mod implements_relation;
mod implements_structural;
mod integration;
mod inverse_edges;
mod java_marks;
#[cfg(feature = "java-symbols")]
mod java_symbols;
#[cfg(not(feature = "java-symbols"))]
mod java_unavailable;
mod javascript_sources;
mod lean_symbols;
#[cfg(feature = "rust-symbols")]
mod legacy_implements_warning;
mod link_agreement;
mod linked_record_conditions;
mod located_findings;
mod markdown_validation;
#[cfg(all(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
mod marker_syntax;
mod module_files;
#[cfg(unix)]
mod mutation_target;
mod never_run;
mod no_hidden_recompile;
mod obligation_criticality;
mod obligations;
mod odd_tables;
mod output_contract;
#[cfg(feature = "rust-symbols")]
mod outside_marker_advisory;
mod outside_rows;
mod parser_golden;
mod parser_parity;
mod parser_real_documents;
mod plain_language;
mod plat_validation_batch;
mod props_fr_040;
mod props_metamorphic;
mod props_writeback;
mod qualified_trace_ids;
mod quality_lints;
mod record_carry;
#[path = "../regression/schema_number_range.rs"]
mod regression_schema_number_range;
mod relation_report;
mod relationship_rows;
mod release_workflow;
mod repeated_keys;
mod required_relations;
mod required_relations_every;
mod required_relations_to_where;
mod required_relations_when_any;
mod required_relations_where;
mod robustness;
mod row_names;
mod row_order;
mod section_bodies;
mod section_tables;
mod semantic_boundary;
mod semantic_bundle;
mod semantic_clauses;
mod semantic_contract;
mod semantic_embedded_schema;
mod semantic_features;
mod semantic_model;
mod semantic_properties;
mod semantic_record_sections;
mod semantic_relations;
mod semantic_surface;
mod semantic_systems;
#[cfg(feature = "shell-symbols")]
mod shell_symbols;
#[cfg(feature = "rust-symbols")]
mod single_owner;
mod skeptic_reading;
#[cfg(any(
    feature = "rust-symbols",
    all(feature = "python-symbols", feature = "typescript-symbols")
))]
mod source_symbols;
#[cfg(feature = "rust-symbols")]
mod source_walk;
mod spec_dogfood;
mod stress_coverage;
mod stress_resolve_write;
mod strict_decision;
mod trace_dogfood;
mod trace_reference_kinds;
mod trace_references;
mod trace_target_sources;
mod traceability_assertions;
#[cfg(all(unix, feature = "rust-symbols"))]
mod unread_documents;
mod verification_catalog;
mod vocabulary_coverage;
mod vocabulary_refs;
