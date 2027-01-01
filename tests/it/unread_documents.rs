//! A document that the walk could not read is named by every result computed
//! over the corpus, and a file that was never meant as a document is not.
//!
//! The fixture module is `tests/fixtures/traceability/relation-report`. The
//! cases need real files: bytes that are not UTF-8, permissions and links.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quire_rs::corpus::glossary::glossary_terms_from_path_with_diagnostics;
use quire_rs::corpus::walk::load_repo;
use quire_rs::corpus::{
    design_matrix, relation_report, validate_bundle_at, CorpusMember, DesignMatrix, RelationReport,
    RelationReportMember, Spec,
};
use quire_rs::coverage::{compute, CoverageReport};
use quire_rs::evidence::{strict_decision, StrictCause, WaiverPolicy};
use quire_rs::symbols::{
    extract_tree, extract_tree_scoped, trace as sym_trace, DiagnosticSeverity,
};
use quire_rs::{parse_document, update_block, update_section, BundlePosture, Diagnostic, Registry};
use serde_json::{json, Value};
use tempfile::TempDir;

const CONCERN: &str = "---\nid: CON-001\ntype: Concern\ntitle: One\n---\n\n# CON-001\n";
const RULE: &str = "---\nid: RULE-001\ntype: Rule\ntitle: One\nrelationships:\n  - target: \"CON-001\"\n    type: \"addresses\"\n---\n\n# RULE-001\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----|----|\n| RULE-001-AC-1 | It holds. | Test |\n";
/// The document each case damages: its only criterion has no test.
const LOST: &str = "---\nid: RULE-002\ntype: Rule\ntitle: Two\n---\n\n# RULE-002\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----|----|\n| RULE-002-AC-1 | It holds. | Test |\n";

fn registry() -> Registry {
    Registry::load_module(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/relation-report"),
    )
    .expect("fixture module loads")
}

fn write(root: &Path, rel: &str, body: impl AsRef<[u8]>) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, body).expect("write");
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

/// A repository with one concern, one backed rule and `change` applied to it.
fn repository(change: impl FnOnce(&Path)) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    write(dir.path(), "spec/CON-001.md", CONCERN);
    write(dir.path(), "spec/RULE-001.md", RULE);
    write(
        dir.path(),
        "src/lib.rs",
        "#[trace(\"RULE-001-AC-1\")]\n#[test]\nfn holds() {}\n",
    );
    change(dir.path());
    dir
}

/// The coverage, relation and design matrix reports.
fn reports(root: &Path) -> (CoverageReport, RelationReport, DesignMatrix) {
    let registry = registry();
    let spec = Spec::from_path(&root.join("spec"));
    let model = registry.traceability().expect("model");
    let graph = sym_trace::bind(&extract_tree(&root.join("src")), model);
    let coverage = compute(&spec, &registry, &graph, root).expect("coverage");
    let members = [RelationReportMember {
        root,
        matrix: &coverage.coverage_matrix,
        unread_sources: &coverage.unread_sources,
    }];
    let relations = relation_report(&spec, &registry, &members, &[]).expect("relations");
    let matrix = design_matrix(&spec, &registry, &members).expect("matrix");
    (coverage, relations, matrix)
}

/// The `unread_documents` of each report, `null` when it has no such key.
fn unread(root: &Path) -> [(&'static str, Value); 3] {
    let (coverage, relations, matrix) = reports(root);
    let of = |report: serde_json::Result<Value>| report.expect("json")["unread_documents"].clone();
    [
        ("coverage", of(serde_json::to_value(coverage))),
        ("relations", of(serde_json::to_value(relations))),
        ("matrix", of(serde_json::to_value(matrix))),
    ]
}

/// Each case: a name, the change, and the one unread entry it must give.
type Case = (&'static str, fn(&Path), &'static str, &'static str);

const UNREAD: [Case; 29] = [
    (
        "one byte that is not UTF-8",
        |root| {
            let mut bytes = LOST.as_bytes().to_vec();
            bytes.push(0xe9);
            write(root, "spec/RULE-002.md", bytes);
        },
        "spec/RULE-002.md",
        "unreadable",
    ),
    (
        "UTF-16 with a byte order mark",
        |root| {
            let bytes: Vec<u8> = "\u{feff}"
                .encode_utf16()
                .chain(LOST.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect();
            write(root, "spec/RULE-002.md", bytes);
        },
        "spec/RULE-002.md",
        "unreadable",
    ),
    (
        "UTF-16 without a byte order mark",
        |root| {
            let bytes: Vec<u8> = LOST.encode_utf16().flat_map(u16::to_be_bytes).collect();
            write(root, "spec/lost.md", bytes);
        },
        "spec/lost.md",
        "unreadable",
    ),
    (
        "no read permission",
        |root| {
            write(root, "spec/RULE-002.md", LOST);
            chmod(&root.join("spec/RULE-002.md"), 0o000);
        },
        "spec/RULE-002.md",
        "unreadable",
    ),
    (
        "frontmatter that is not YAML",
        |root| {
            write(
                root,
                "spec/RULE-002.md",
                LOST.replace("title: Two", "title: Two: other: x"),
            );
        },
        "spec/RULE-002.md",
        "malformed-frontmatter",
    ),
    (
        "frontmatter without the closing fence",
        |root| {
            write(
                root,
                "spec/lost.md",
                "---\nid: RULE-002\ntype: Rule\n\nThe rule holds.\n",
            );
        },
        "spec/lost.md",
        "malformed-frontmatter",
    ),
    (
        "frontmatter without the closing fence, below a comment",
        |root| {
            write(
                root,
                "spec/lost.md",
                "---\n# grant record\nid: RULE-002\nrelationships: []\n\nIt holds.\n",
            );
        },
        "spec/lost.md",
        "malformed-frontmatter",
    ),
    (
        "frontmatter without the closing fence, below a blank line",
        |root| write(root, "spec/lost.md", "---\n\nid: RULE-002\ntype: Rule\n"),
        "spec/lost.md",
        "malformed-frontmatter",
    ),
    (
        "frontmatter without the opening fence",
        |root| write(root, "spec/lost.md", LOST.replacen("---\n", "", 1)),
        "spec/lost.md",
        "malformed-frontmatter",
    ),
    (
        "frontmatter without fences",
        |root| write(root, "spec/lost.md", LOST.replace("---\n", "\n")),
        "spec/lost.md",
        "no-frontmatter",
    ),
    (
        "the id is in a line of its own below the heading",
        |root| {
            write(
                root,
                "spec/lost.md",
                "# Two\n\nid: RULE-002\n\nThe rule holds.\n",
            )
        },
        "spec/lost.md",
        "no-frontmatter",
    ),
    (
        "frontmatter below a blank line",
        |root| write(root, "spec/lost.md", format!("\n{LOST}")),
        "spec/lost.md",
        "malformed-frontmatter",
    ),
    (
        "frontmatter below a fence with a trailing space",
        |root| write(root, "spec/lost.md", LOST.replacen("---\n", "--- \n", 1)),
        "spec/lost.md",
        "malformed-frontmatter",
    ),
    (
        "no frontmatter, the id is in the file name",
        |root| write(root, "spec/RULE-002-two.md", "# Two\n\nThe rule holds.\n"),
        "spec/RULE-002-two.md",
        "no-frontmatter",
    ),
    (
        "no frontmatter, the id is in the first heading",
        |root| {
            write(
                root,
                "spec/lost.md",
                "\n# `RULE-002`: Two\n\nThe rule holds.\n",
            )
        },
        "spec/lost.md",
        "no-frontmatter",
    ),
    (
        "no frontmatter, and a loaded overview lists the id",
        |root| {
            write(root, "spec/RULE-002-two.md", "# Two\n\nThe rule holds.\n");
            let rows = "\n| Rule | Title |\n|--|--|\n| RULE-002 | Two |\n";
            write(root, "spec/CON-001.md", format!("{CONCERN}{rows}"));
        },
        "spec/RULE-002-two.md",
        "no-frontmatter",
    ),
    (
        "no frontmatter, and a loaded overview lists the id of the heading",
        |root| {
            write(root, "spec/lost.md", "# RULE-002: Two\n\nThe rule holds.\n");
            let rows = "\n| Rule | Title |\n|--|--|\n| RULE-002-AC-1 | Two |\n| RULE-002 | Two |\n";
            write(root, "spec/CON-001.md", format!("{CONCERN}{rows}"));
        },
        "spec/lost.md",
        "no-frontmatter",
    ),
    (
        "no frontmatter, the ids are in a table",
        |root| {
            let body = LOST.split("# RULE-002\n").nth(1).expect("body");
            write(root, "spec/lost.md", body);
        },
        "spec/lost.md",
        "no-frontmatter",
    ),
    (
        "a link to a document outside the document root",
        |root| {
            write(root, "shared/RULE-002.md", LOST);
            symlink("../shared/RULE-002.md", root.join("spec/RULE-002.md")).expect("symlink");
        },
        "spec/RULE-002.md",
        "unreadable",
    ),
    (
        "a link to a document that the walk leaves out",
        |root| {
            write(root, "spec/.hidden/RULE-002.md", LOST);
            symlink(".hidden/RULE-002.md", root.join("spec/lost.md")).expect("symlink");
        },
        "spec/lost.md",
        "unreadable",
    ),
    (
        "a link to nothing",
        |root| symlink("gone.md", root.join("spec/RULE-002.md")).expect("symlink"),
        "spec/RULE-002.md",
        "unreadable",
    ),
    (
        "a link to a directory of documents",
        |root| {
            write(root, "shared/RULE-002.md", LOST);
            symlink("../shared", root.join("spec/more")).expect("symlink");
        },
        "spec/more",
        "unreadable-directory",
    ),
    (
        "a link to the directory above the document root",
        |root| symlink("..", root.join("spec/more")).expect("symlink"),
        "spec/more",
        "unreadable-directory",
    ),
    (
        "a directory without read permission",
        |root| {
            write(root, "spec/more/RULE-002.md", LOST);
            chmod(&root.join("spec/more"), 0o000);
        },
        "spec/more",
        "unreadable-directory",
    ),
    (
        "an ignore file with a line that is not a pattern",
        |root| {
            write(root, "spec/more/.gitignore", "RULE-*\n!RULE-{002\n");
            write(root, "spec/more/RULE-002.md", LOST);
        },
        "spec/more/.gitignore",
        "unreadable",
    ),
    (
        "a socket under a document name",
        |root| {
            // The name of a socket is limited to about a hundred bytes.
            UnixListener::bind(root.join("spec/RULE-002.md")).expect("socket");
        },
        "spec/RULE-002.md",
        "unreadable",
    ),
    (
        "a type in the wrong letter case",
        |root| {
            write(
                root,
                "spec/RULE-002.md",
                LOST.replace("type: Rule", "type: rule"),
            )
        },
        "spec/RULE-002.md",
        "unknown-type",
    ),
    (
        "an unknown type over an id of a known one",
        |root| {
            write(
                root,
                "spec/RULE-002.md",
                LOST.replace("type: Rule", "type: Ruel"),
            )
        },
        "spec/RULE-002.md",
        "unknown-type",
    ),
    (
        "no type over an id of a known one",
        |root| write(root, "spec/RULE-002.md", LOST.replace("type: Rule\n", "")),
        "spec/RULE-002.md",
        "unknown-type",
    ),
];

#[trace("FR-050-AC-80", "FR-084-AC-33", "FR-092-AC-21")]
#[trace("FR-024-AC-13", "FR-024-AC-14", "FR-024-AC-15", "FR-024-AC-16")]
#[test]
fn each_unread_document_is_named_by_every_report() {
    let mut wrong = Vec::new();
    for (name, change, path, reason) in UNREAD {
        let dir = repository(change);
        for (report, entries) in unread(dir.path()) {
            let named = entries.as_array().is_some_and(|entries| {
                entries.len() == 1
                    && entries[0]["path"] == path
                    && entries[0]["reason"] == reason
                    && entries[0]["message"]
                        .as_str()
                        .is_some_and(|m| !m.is_empty())
            });
            if !named {
                wrong.push(format!("{name}: {report} says {entries}"));
            }
        }
        let bundle = validate_bundle_at(&dir.path().join("spec"), &registry(), BundlePosture::Okf);
        let named = bundle
            .warnings
            .iter()
            .filter(|finding| finding.reason == reason && finding.path == dir.path().join(path))
            .count();
        // A document without a type has the missing-`type` finding instead.
        if name != "no type over an id of a known one" && named != 1 {
            wrong.push(format!("{name}: validate names it {named} time(s)"));
        }
        // A directory without permission would keep the tempdir alive.
        let _ = fs::set_permissions(
            dir.path().join("spec/more"),
            fs::Permissions::from_mode(0o755),
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Trees that are fine: nothing is unread, and the key is absent.
#[trace("FR-050-AC-80", "FR-084-AC-33", "FR-092-AC-21")]
#[trace("FR-024-AC-13", "FR-024-AC-14", "FR-024-AC-15")]
#[test]
fn a_file_that_was_never_meant_as_a_document_is_not_unread() {
    type Control = (&'static str, fn(&Path));
    let controls: [Control; 18] = [
        ("the repository itself", |_| {}),
        ("the document in good order", |root| {
            write(root, "spec/RULE-002.md", LOST)
        }),
        ("a README", |root| {
            write(
                root,
                "spec/README.md",
                "# Rules\n\nWhat this folder holds.\n",
            )
        }),
        ("a README that opens with a rule", |root| {
            write(
                root,
                "spec/README.md",
                "---\n\n# Rules\n\nNote: see below.\n",
            )
        }),
        ("a page that shows the frontmatter of a rule", |root| {
            write(
                root,
                "spec/README.md",
                "# Rules\n\n```\nid: RULE-002\ntype: Rule\n```\n",
            )
        }),
        ("a note on a loaded document", |root| {
            write(root, "spec/note.md", "# Note\n\nid: RULE-001\n")
        }),
        ("an index of loaded documents", |root| {
            write(
                root,
                "spec/README.md",
                "# RULE-001 and others\n\n| Id | Title |\n|--|--|\n| RULE-001 | One |\n| [CON-001](CON-001.md) | One |\n| RULE-001-AC-1 | It holds |\n| other | RULE-009 |\n",
            )
        }),
        ("a copy of rows that a loaded document has", |root| {
            let rows = "\n| Note | Of |\n|--|--|\n| NOTE-001 | RULE-001-AC-1 |\n";
            write(root, "spec/tables.md", rows);
            write(root, "spec/CON-001.md", format!("{CONCERN}{rows}"));
        }),
        ("notes beside a loaded document", |root| {
            write(root, "spec/RULE-001-notes.md", "# Notes\n")
        }),
        ("a release note", |root| {
            write(root, "spec/Release-2-notes.md", "# Release-2\n")
        }),
        ("a page that names a standard", |root| {
            write(root, "spec/ISO-9001.md", "# ISO-9001 and RFC-2119\n")
        }),
        ("a document of a type that no module has", |root| {
            write(
                root,
                "spec/idea.md",
                "---\nid: IDEA-1\ntype: Idea\n---\n# Idea\n",
            )
        }),
        ("a document without type and id", |root| {
            write(root, "spec/idea.md", "---\ntitle: Idea\n---\n# Idea\n")
        }),
        ("an ignored document", |root| {
            write(root, "spec/.gitignore", "RULE-002.md\n");
            write(root, "spec/RULE-002.md", [0xff, 0xfe]);
        }),
        ("a file of another type", |root| {
            write(root, "spec/picture.png", [0xff, 0xfe]);
            write(root, "shared/picture.png", [0xff]);
            symlink("../shared/picture.png", root.join("spec/linked.png")).expect("symlink");
        }),
        ("a second name for a loaded document", |root| {
            symlink("RULE-001.md", root.join("spec/latest.md")).expect("symlink")
        }),
        ("a second name for a walked directory", |root| {
            write(root, "spec/rules/RULE-002.md", LOST);
            symlink("rules", root.join("spec/latest")).expect("symlink");
        }),
        ("a link back to the document root", |root| {
            symlink(".", root.join("spec/loop")).expect("symlink")
        }),
    ];
    for (name, change) in controls {
        let dir = repository(change);
        for (report, entries) in unread(dir.path()) {
            assert_eq!(entries, Value::Null, "{name}: {report}");
        }
    }
}

/// The strict verdict fails on an unread document although the counts pass, and
/// each report's own check names it.
#[trace("FR-050-AC-81", "FR-024-AC-17", "FR-084-AC-33", "FR-092-AC-21")]
#[test]
fn no_strict_check_passes_a_result_with_an_unread_document() {
    let good = reports(repository(|_| {}).path());
    assert_eq!(
        strict_decision(&good.0, &[], WaiverPolicy::Reject).map_err(|e| e.inherited),
        Ok(())
    );
    good.0.require_all_read().expect("coverage");
    good.1.require_all_read().expect("relations");
    good.2.require_all_read().expect("matrix");

    let bad = reports(repository(|root| write(root, "spec/RULE-002.md", [0xff])).path());
    assert_eq!(good.0.totals, bad.0.totals, "the counts do not show it");
    assert_eq!(
        strict_decision(&bad.0, &[], WaiverPolicy::Reject).map_err(|e| e.inherited),
        Err(vec![StrictCause::UnreadDocuments])
    );
    for refused in [
        bad.0.require_all_read(),
        bad.1.require_all_read(),
        bad.2.require_all_read(),
    ] {
        let refused = refused.expect_err("an unread document").to_string();
        assert!(
            refused.starts_with("1 input(s) were not read: spec/RULE-002.md ("),
            "{refused}"
        );
    }
}

/// The published schema reads a report with the new key.
#[trace("FR-050-AC-80", "FR-050-AC-82")]
#[test]
fn the_published_schema_has_the_unread_documents() {
    let schema: Value =
        serde_json::from_str(include_str!("../../schemas/output/coverage-v1.schema.json"))
            .expect("schema");
    let schema = jsonschema::validator_for(&schema).expect("schema compiles");
    let dir = repository(|root| {
        write(root, "spec/RULE-002.md", [0xff]);
        write(root, "src/bytes.rs", [0xff]);
    });
    let report = serde_json::to_value(reports(dir.path()).0).expect("json");
    assert!(report["unread_documents"].is_array());
    assert!(report["unread_sources"].is_array());
    let errors: Vec<_> = schema.iter_errors(&report).map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

/// The glossary walk names what it could not read, as the corpus walk does.
#[trace("FR-024-AC-13")]
#[test]
fn the_glossary_walk_names_what_it_could_not_read() {
    let dir = repository(|root| {
        write(root, "spec/terms.md", [0xff]);
        let terms = "---\nid: TERMS\ntype: Glossary\n---\n## Terms\n\n| Term |\n|--|\n| Dose |\n";
        let wide: Vec<u8> = terms.encode_utf16().flat_map(u16::to_le_bytes).collect();
        write(root, "spec/wide.md", wide);
        symlink("gone.md", root.join("spec/linked.md")).expect("symlink");
    });
    let (_, diagnostics) = glossary_terms_from_path_with_diagnostics(&dir.path().join("spec"));
    let named: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| match diagnostic {
            Diagnostic::DocumentUnreadable { path, .. } => path.clone(),
            other => panic!("{other}"),
        })
        .collect();
    let spec = dir.path().join("spec");
    let expected = ["linked.md", "terms.md", "wide.md"].map(|name| spec.join(name));
    assert_eq!(named, expected);
}

/// A source directory that cannot be listed is named, and the rest is read.
#[trace("FR-051-AC-80")]
#[test]
fn a_source_directory_that_cannot_be_listed_is_named() {
    let dir = repository(|root| {
        write(root, "src/closed/more.rs", "fn more() {}\n");
        chmod(&root.join("src/closed"), 0o000);
    });
    let extraction = extract_tree(&dir.path().join("src"));
    chmod(&dir.path().join("src/closed"), 0o755);
    assert_eq!(extraction.symbols.len(), 1, "the rest is read");
    let named: Vec<_> = extraction
        .diagnostics
        .iter()
        .map(|d| (d.path.as_str(), d.severity))
        .collect();
    assert_eq!(named, [("closed", DiagnosticSeverity::Error)]);
    assert!(
        extraction.diagnostics[0]
            .reason
            .starts_with("unreadable-directory: closed "),
        "{}",
        extraction.diagnostics[0].reason
    );
    // Outside the declared scope nothing is missed.
    chmod(&dir.path().join("src/closed"), 0o000);
    let excluded = ["src/closed", "src/closed/**", "src/**"].map(|glob| {
        extract_tree_scoped(dir.path(), &[Path::new("spec")], &[glob.to_string()]).diagnostics
    });
    write(dir.path(), ".gitignore", "closed/\n");
    let ignored = extract_tree_scoped(dir.path(), &[Path::new("spec")], &[]);
    chmod(&dir.path().join("src/closed"), 0o755);
    assert_eq!(excluded, [vec![], vec![], vec![]]);
    assert_eq!(ignored.diagnostics, []);
    // A root that is not there holds nothing: it is absent, or below a file.
    for root in ["absent", "src/closed/more.rs/below"] {
        assert_eq!(
            extract_tree(&dir.path().join(root)).diagnostics,
            [],
            "{root}"
        );
    }
}

/// A block that is no YAML mapping belongs to the body, for the parser and for
/// the writer, so an edit changes the section that it names.
#[trace("FR-022-AC-8")]
#[test]
fn an_edit_below_a_block_that_is_no_mapping_hits_the_named_section() {
    let sections =
        "## Purpose\nold\n## Steps {#blk-steps}\none\ntwo\n## Limits\nmax 5\n## End\nend\n";
    for block in [
        "---\nid: S-1\ntitle: Dose: high\n---\n",
        "---\n- a\n- b\n---\n",
        "---\n# only a comment\n---\n",
        "---\r\nid: [S-1\r\n---\r\n",
        "\u{feff}---\nid: [S-1\n---\n",
        "---\nid: S-1\n---\n",
        "\u{feff}---\r\nid: S-1\r\n---\r\n",
        "\n---\nid: S-1\n---\n",
        "",
    ] {
        let text = format!("{block}{sections}");
        let doc = parse_document(&text);
        assert_eq!(
            update_section(&doc, "Steps", "NEW\n").expect("section"),
            text.replace("one\ntwo\n", "NEW\n"),
            "section below {block:?}"
        );
        assert_eq!(
            update_block(&doc, "blk-steps", "## Steps {#blk-steps}\nNEW\n").expect("block"),
            text.replace("one\ntwo\n", "NEW\n"),
            "block below {block:?}"
        );
    }
}

/// The JSON of one entry is closed: path, reason and message.
#[trace("FR-050-AC-80")]
#[test]
fn an_unread_entry_states_path_reason_and_message() {
    let dir = repository(|root| write(root, "spec/RULE-002-two.md", "# Two\n"));
    let [(_, coverage), ..] = unread(dir.path());
    assert_eq!(
        coverage,
        json!([{
            "path": "spec/RULE-002-two.md",
            "reason": "no-frontmatter",
            "message": "no frontmatter block, but the file states the id RULE-002, which no document that was read has",
        }])
    );
}

/// What the model's `exclude` takes from the corpus is not missed.
#[trace("FR-024-AC-13")]
#[test]
fn an_unread_file_that_the_model_excludes_is_not_named() {
    let dir = repository(|root| {
        write(root, "spec/fixtures/RULE-002.md", [0xff]);
        write(root, "spec/fixtures/closed/RULE-004.md", LOST);
        write(root, "spec/closed/RULE-005.md", LOST);
        write(root, "spec/RULE-003.md", [0xff]);
        write(root, "shared/RULE-006.md", LOST);
        symlink("../shared", root.join("spec/vendor")).expect("symlink");
        symlink("gone", root.join("spec/third")).expect("symlink");
        chmod(&root.join("spec/fixtures/closed"), 0o000);
        chmod(&root.join("spec/closed"), 0o000);
    });
    let globs = "['spec/fixtures/**', 'spec/closed/**', 'spec/vendor/**', 'spec/third/**']";
    let manifest = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/relation-report/manifest.yaml"),
    )
    .expect("manifest")
    .replace(
        "traceability:\n",
        &format!("traceability:\n  exclude: {globs}\n"),
    );
    let registry = Registry::from_inline_parts(manifest.as_bytes(), &Default::default())
        .expect("module loads");
    let spec = Spec::from_path(&dir.path().join("spec"));
    let model = registry.traceability().expect("model");
    let graph = sym_trace::bind(&extract_tree(&dir.path().join("src")), model);
    let coverage = compute(&spec, &registry, &graph, dir.path()).expect("coverage");
    for closed in ["spec/fixtures/closed", "spec/closed"] {
        chmod(&dir.path().join(closed), 0o755);
    }
    let coverage = serde_json::to_value(coverage).expect("json");
    let paths: Vec<_> = coverage["unread_documents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| entry["path"].clone())
        .collect();
    assert_eq!(paths, ["spec/RULE-003.md"]);
}

/// A module that cannot be read is an error, not a module that is not there:
/// what it declares would be missing from every result.
#[trace("FR-013-AC-22")]
#[test]
fn a_module_directory_that_cannot_be_read_is_an_error() {
    let dir = TempDir::new().expect("tempdir");
    let module = |name: &str| format!("name: {name}\nversion: 0.1.0\n");
    write(dir.path(), "modules/one/manifest.yaml", module("one"));
    write(dir.path(), "modules/two/manifest.yaml", module("two"));
    write(dir.path(), "modules/notes/README.md", "text");
    let root = dir.path().join("modules");
    let load = || Registry::load_from(&[&root]);
    let registry = load().expect("both load");
    assert_eq!(registry.module_names().collect::<Vec<_>>(), ["one", "two"]);

    for closed in [root.join("two"), root.clone()] {
        chmod(&closed, 0o000);
        let refused = load();
        chmod(&closed, 0o755);
        let refused = refused.expect_err("a directory is closed").to_string();
        assert!(refused.contains(&closed.display().to_string()), "{refused}");
    }
    // Listed, but not entered.
    chmod(&root, 0o444);
    let refused = load();
    chmod(&root, 0o755);
    let refused = refused.expect_err("a directory is closed").to_string();
    assert!(refused.contains(&root.display().to_string()), "{refused}");
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {args:?}: {error}");
}

/// The documents that each report counts or names, and the unread entries.
fn counted(root: &Path) -> (Vec<String>, [(&'static str, Value); 3]) {
    let (coverage, _, matrix) = reports(root);
    let documents = |entries: Value| -> Vec<String> {
        let entries = entries.as_array().expect("entries").iter();
        entries
            .map(|entry| entry["document"].as_str().expect("document").to_string())
            .collect()
    };
    let counted = documents(serde_json::to_value(coverage.coverage_matrix).expect("json"));
    let in_matrix = documents(serde_json::to_value(matrix.entries).expect("json"));
    assert_eq!(counted, in_matrix);
    (counted, unread(root))
}

/// An ignore rule is a rule for files that git does not track. A tracked
/// document below one is read, in every form of the index.
#[trace("FR-024-AC-18", "FR-050-AC-80")]
#[test]
fn a_tracked_document_under_an_ignore_rule_is_read() {
    let forms: [(&str, &[&str], &[&str]); 6] = [
        ("version 2", &[], &["update-index", "--index-version", "2"]),
        // An intent to add needs the extended flags of version 3.
        (
            "version 3",
            &[],
            &["add", "-f", "-N", "spec/build/RULE-005.md"],
        ),
        ("version 4", &[], &["update-index", "--index-version", "4"]),
        ("a split index", &[], &["update-index", "--split-index"]),
        (
            "SHA-256",
            &["--object-format=sha256"],
            &["update-index", "--refresh"],
        ),
        ("SHA-1", &[], &["update-index", "--refresh"]),
    ];
    for (name, init, form) in forms {
        let dir = repository(|root| {
            write(root, ".gitignore", "RULE-002.md\nbuild/\n");
            write(root, "spec/RULE-002.md", LOST);
            for id in ["003", "004", "005"] {
                let text = LOST.replace("RULE-002", &format!("RULE-{id}"));
                write(root, &format!("spec/build/RULE-{id}.md"), text);
            }
            write(root, "spec/build/.hidden/RULE-006.md", LOST);
            write(root, "spec/build/{{name}}/RULE-007.md", LOST);
            symlink("../../shared.md", root.join("spec/build/linked.md")).expect("symlink");
            symlink("../../more", root.join("spec/build/more")).expect("symlink");
            write(root, "shared.md", LOST);
            write(root, "more/RULE-008.md", LOST);
        });
        let root = dir.path();
        git(root, &[&["init", "-q"][..], init].concat());
        git(root, &["add", "."]);
        let hidden = "spec/build/.hidden/RULE-006.md";
        let template = "spec/build/{{name}}/RULE-007.md";
        git(root, &["add", "-f", "spec/RULE-002.md", hidden, template]);
        git(root, &["add", "-f", "spec/build/RULE-003.md"]);
        git(root, form);
        let (documents, unread) = counted(root);
        let mut expected = vec![
            "spec/RULE-001.md",
            "spec/RULE-002.md",
            "spec/build/RULE-003.md",
        ];
        if name == "version 3" {
            expected.push("spec/build/RULE-005.md");
        }
        assert_eq!(documents, expected, "{name}");
        for (report, entries) in unread {
            assert_eq!(entries, Value::Null, "{name}: {report}");
        }

        // A tracked document that cannot be read is named, and so is a link.
        write(root, "spec/RULE-002.md", [0xff]);
        let links = ["spec/build/linked.md", "spec/build/more"];
        git(root, &["add", "-f", links[0], links[1]]);
        for (report, entries) in self::unread(root) {
            let paths: Vec<_> = entries
                .as_array()
                .unwrap_or_else(|| panic!("{name}: {report}"))
                .iter()
                .map(|entry| entry["path"].as_str().expect("path").to_string())
                .collect();
            assert_eq!(
                paths,
                ["spec/RULE-002.md", links[0], links[1]],
                "{name}: {report}"
            );
        }
        // A tracked file that is gone from the work tree is no document.
        fs::remove_file(root.join("spec/RULE-002.md")).expect("remove");
        for link in links {
            fs::remove_file(root.join(link)).expect("remove");
        }
        assert_eq!(self::unread(root)[0].1, Value::Null, "{name}");
    }
}

/// A linked work tree has an index of its own, and an index that cannot be read
/// leaves the tracked documents unknown.
#[trace("FR-024-AC-18")]
#[test]
fn the_index_of_the_work_tree_decides_and_a_broken_one_is_named() {
    let dir = repository(|root| {
        write(root, ".gitignore", "RULE-002.md\n");
        write(root, "spec/RULE-002.md", LOST);
    });
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["add", "-f", "spec/RULE-002.md"]);
    git(dir.path(), &["commit", "-q", "-m", "one"]);
    let other = TempDir::new().expect("tempdir");
    let tree = other.path().join("tree");
    git(
        dir.path(),
        &["worktree", "add", "-q", tree.to_str().expect("UTF-8")],
    );
    let both = ["spec/RULE-001.md", "spec/RULE-002.md"];
    assert_eq!(counted(&tree).0, both);
    git(dir.path(), &["rm", "-q", "--cached", "spec/RULE-002.md"]);
    assert_eq!(counted(dir.path()).0, ["spec/RULE-001.md"]);
    assert_eq!(counted(&tree).0, both);

    write(dir.path(), ".git/index", "not an index");
    for (report, entries) in unread(dir.path()) {
        assert_eq!(entries[0]["path"], "spec", "{report}: {entries}");
        assert_eq!(entries[0]["reason"], "unreadable-directory", "{report}");
    }
}

/// A git directory that is not there says nothing about what is tracked. One
/// without an index says that nothing is.
#[trace("FR-024-AC-18")]
#[test]
fn a_missing_git_directory_is_named_and_an_empty_one_is_not() {
    let dir = repository(|root| {
        write(root, ".gitignore", "RULE-002.md\n");
        write(root, "spec/RULE-002.md", LOST);
        write(root, ".git", "gitdir: ../moved/.git/worktrees/tree\n");
    });
    for (report, entries) in unread(dir.path()) {
        assert_eq!(entries.as_array().map(Vec::len), Some(1), "{report}");
        assert_eq!(entries[0]["path"], "spec", "{report}");
        assert_eq!(entries[0]["reason"], "unreadable-directory", "{report}");
    }
    fs::remove_file(dir.path().join(".git")).expect("remove");
    assert_eq!(unread(dir.path())[0].1, Value::Null, "no work tree");
    symlink("moved", dir.path().join(".git")).expect("symlink");
    assert_eq!(
        unread(dir.path())[0].1[0]["path"],
        "spec",
        "a dangling link"
    );
    fs::remove_file(dir.path().join(".git")).expect("remove");
    git(dir.path(), &["init", "-q"]);
    assert_eq!(unread(dir.path())[0].1, Value::Null, "nothing was added");
}

/// The split part of an index says which entries of the shared part are gone or
/// have changed.
#[trace("FR-024-AC-18", "FR-024-AC-21")]
#[test]
fn a_split_index_with_changes_names_what_is_tracked_now() {
    let dir = repository(|root| {
        write(root, ".gitignore", "build/\n");
        for id in ["002", "003", "004", "005"] {
            let text = LOST.replace("RULE-002", &format!("RULE-{id}"));
            write(root, &format!("spec/build/RULE-{id}.md"), text);
        }
    });
    let root = dir.path();
    let of = |id: &str| format!("spec/build/RULE-{id}.md");
    let [two, three, four, five] = ["002", "003", "004", "005"].map(of);
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(root, &["add", "-f", &two, &three, &four]);
    // Git writes the shared part anew when a fifth of the entries changed.
    git(root, &["config", "splitIndex.maxPercentChange", "100"]);
    git(root, &["update-index", "--split-index"]);
    git(root, &["rm", "-q", "--cached", &two]);
    git(root, &["add", "-f", &five]);
    git(root, &["update-index", "--skip-worktree", &four]);
    fs::remove_file(root.join(&four)).expect("remove");
    assert!(
        fs::read_dir(root.join(".git"))
            .expect("the git directory")
            .flatten()
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with("sharedindex.")),
        "the index is split"
    );
    let (documents, unread) = counted(root);
    assert_eq!(documents, ["spec/RULE-001.md", &three, &five]);
    for (report, entries) in unread {
        assert_eq!(entries.as_array().map(Vec::len), Some(1), "{report}");
        assert_eq!(entries[0]["path"], four.as_str(), "{report}");
    }
}

/// The walk does not enter an ignored directory, so only the index says that
/// something is missing when it is closed.
#[trace("FR-024-AC-18")]
#[test]
fn a_closed_directory_with_tracked_documents_is_named_once() {
    let dir = repository(|root| {
        write(root, ".gitignore", "build/\n");
        write(root, "spec/build/deep/RULE-002.md", LOST);
        let third = LOST.replace("RULE-002", "RULE-003");
        write(root, "spec/build/deep/RULE-003.md", third);
    });
    let root = dir.path();
    git(root, &["init", "-q"]);
    git(root, &["add", "-f", "spec"]);
    let closed = root.join("spec/build");
    for ignored in [true, false] {
        chmod(&closed, 0o000);
        let named = unread(root);
        chmod(&closed, 0o755);
        for (report, entries) in named {
            let case = format!("{report}, ignored: {ignored}");
            assert_eq!(entries.as_array().map(Vec::len), Some(1), "{case}");
            assert_eq!(entries[0]["path"], "spec/build", "{case}");
            assert_eq!(entries[0]["reason"], "unreadable-directory", "{case}");
        }
        write(root, ".gitignore", "");
    }
}

/// Git left these documents out of the work tree, not their author.
#[trace("FR-024-AC-21")]
#[test]
fn a_document_that_a_sparse_checkout_leaves_out_is_named() {
    for form in ["--no-sparse-index", "--sparse-index"] {
        let dir = repository(|root| {
            write(root, "spec/usecase/RULE-002.md", LOST);
            write(root, "spec/usecase/picture.png", [0xff]);
            write(root, "spec/functional/RULE-003.md", LOST);
        });
        let root = dir.path();
        git(root, &["init", "-q"]);
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "one"]);
        // Git 2.34 accepts the mode flags on init, but not on set.
        git(root, &["sparse-checkout", "init", "--cone", form]);
        git(root, &["sparse-checkout", "set", "src", "spec/functional"]);
        assert!(!root.join("spec/usecase").exists(), "{form}");
        let named = if form == "--sparse-index" {
            ("spec/usecase", "unreadable-directory")
        } else {
            ("spec/usecase/RULE-002.md", "unreadable")
        };
        for (report, entries) in unread(root) {
            let case = format!("{report}, {form}");
            assert_eq!(entries.as_array().map(Vec::len), Some(1), "{case}");
            assert_eq!(entries[0]["path"], named.0, "{case}");
            assert_eq!(entries[0]["reason"], named.1, "{case}");
        }
        // The author removed this one.
        fs::remove_file(root.join("spec/functional/RULE-003.md")).expect("remove");
        assert_eq!(unread(root)[0].1.as_array().map(Vec::len), Some(1));
        git(root, &["sparse-checkout", "disable"]);
        assert_eq!(unread(root)[0].1, Value::Null, "{form}");
    }
}

#[trace("FR-024-AC-19")]
#[test]
fn a_submodule_is_read_by_its_own_rules_or_named() {
    let rules = TempDir::new().expect("tempdir");
    write(rules.path(), "RULE-002.md", LOST);
    git(rules.path(), &["init", "-q"]);
    git(rules.path(), &["add", "."]);
    git(rules.path(), &["commit", "-q", "-m", "one"]);
    let dir = repository(|_| {});
    git(dir.path(), &["init", "-q"]);
    let url = rules.path().to_str().expect("UTF-8");
    git(dir.path(), &["submodule", "add", "-q", url, "spec/more"]);
    let both = ["spec/RULE-001.md", "spec/more/RULE-002.md"];
    assert_eq!(counted(dir.path()).0, both);

    // Ignored outside and below: the submodule has rules of its own, and none of
    // them applies to what it tracks.
    write(dir.path(), ".gitignore", "more/\nRULE-004.md\n");
    let rules = "RULE-003.md\nRULE-005.md\n";
    write(dir.path(), "spec/more/.gitignore", rules);
    for id in ["RULE-003", "RULE-004", "RULE-005"] {
        let text = LOST.replace("RULE-002", id);
        write(dir.path(), &format!("spec/more/{id}.md"), text);
    }
    let more = dir.path().join("spec/more");
    git(&more, &["add", "-f", "RULE-003.md"]);
    let (documents, named) = counted(dir.path());
    let added = ["spec/more/RULE-003.md", "spec/more/RULE-004.md"];
    assert_eq!(documents, [both, added].concat());
    assert_eq!(named[0].1, Value::Null);
    write(&more, "RULE-003.md", [0xff]);
    for (report, entries) in unread(dir.path()) {
        assert_eq!(entries.as_array().map(Vec::len), Some(1), "{report}");
        assert_eq!(entries[0]["path"], "spec/more/RULE-003.md", "{report}");
    }

    git(
        dir.path(),
        &["submodule", "deinit", "-q", "-f", "spec/more"],
    );
    for (report, entries) in unread(dir.path()) {
        assert_eq!(entries.as_array().map(Vec::len), Some(1), "{report}");
        assert_eq!(entries[0]["path"], "spec/more", "{report}");
        assert_eq!(entries[0]["reason"], "unreadable-directory", "{report}");
    }
}

/// A merge conflict lists a path once for each side.
#[trace("FR-024-AC-19")]
#[test]
fn a_document_in_a_merge_conflict_is_loaded_once() {
    let dir = repository(|root| {
        write(root, ".gitignore", "RULE-002.md\n");
        write(root, "spec/RULE-002.md", LOST);
    });
    let root = dir.path();
    let commit = |title: &str| {
        write(root, "spec/RULE-002.md", LOST.replace("title: Two", title));
        git(root, &["add", "-f", ".gitignore", "spec"]);
        git(root, &["commit", "-q", "-m", title]);
    };
    git(root, &["init", "-q", "-b", "first"]);
    commit("title: Base");
    git(root, &["checkout", "-q", "-b", "second"]);
    commit("title: Second");
    git(root, &["checkout", "-q", "first"]);
    commit("title: First");
    let merge = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
        .args(["merge", "-q", "second"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(!merge.status.success(), "the merge has a conflict");
    write(root, "spec/RULE-002.md", LOST);
    let spec = Spec::from_path(&root.join("spec"));
    let ids: Vec<_> = spec.documents().iter().map(|doc| doc.id.clone()).collect();
    assert_eq!(ids, ["CON-001", "RULE-001", "RULE-002"]);
}

#[trace("FR-024-AC-20")]
#[test]
fn an_extension_in_capital_letters_is_a_document_extension() {
    let dir = repository(|root| write(root, "spec/RULE-002.MD", LOST));
    let (documents, unread) = counted(dir.path());
    assert_eq!(documents, ["spec/RULE-001.md", "spec/RULE-002.MD"]);
    assert_eq!(unread[0].1, Value::Null);
}

/// A requirement whose name ends with `.markdown` was in no count and no list.
#[trace("FR-024-AC-23")]
#[test]
fn a_document_with_another_markdown_ending_is_named() {
    let plain = "---\ntitle: Notes\n---\n\nWords.\n";
    let dir = repository(|root| {
        write(root, "spec/RULE-002.markdown", LOST);
        write(root, "spec/deep/RULE-002.MKD", LOST);
        write(root, "spec/notes.markdown", plain);
        write(root, "spec/words.markdown", "RULE-002 is a rule.\n");
        write(root, "spec/RULE-002.txt", LOST);
        // Without an id, without a head, and with a letter in Latin-1.
        write(root, "spec/RULE-003.markdown", plain);
        write(root, "spec/RULE-004-b.markdown", "Words.\n");
        let latin = [LOST.as_bytes(), b"R\xe8gle\n"].concat();
        std::fs::write(root.join("spec/other.markdown"), latin).expect("write");
        write(root, "spec/utf-8.markdown", plain);
    });
    let (documents, unread) = counted(dir.path());
    assert_eq!(documents, ["spec/RULE-001.md"]);
    for (_, unread) in unread {
        let unread = unread.as_array().expect("unread documents").iter();
        let named: Vec<_> = unread.map(|one| &one["path"]).collect();
        let expected = [
            "spec/RULE-002.markdown",
            "spec/RULE-003.markdown",
            "spec/RULE-004-b.markdown",
            "spec/deep/RULE-002.MKD",
            "spec/other.markdown",
        ];
        assert_eq!(named, expected);
    }
}

/// A source file whose tests are missing is named by every report, and fails
/// the strict verdict although the counts pass.
#[trace("FR-050-AC-82", "FR-051-AC-81", "FR-084-AC-34", "FR-092-AC-21")]
#[trace("FR-024-AC-17")]
#[test]
fn each_unread_source_file_is_named_by_every_report() {
    let dir = repository(|root| {
        write(root, "src/bytes.rs", [0xff]);
        write(root, "src/broken.rs", "fn open( {{{ \n");
        write(root, "src/closed/a.rs", "fn a() {}\n");
        symlink("lib.rs", root.join("src/linked.rs")).expect("symlink");
        chmod(&root.join("src/closed"), 0o000);
    });
    let (coverage, relations, matrix) = reports(dir.path());
    chmod(&dir.path().join("src/closed"), 0o755);
    let expected = json!([
        ["broken.rs", "unparseable"],
        ["bytes.rs", "unreadable"],
        ["closed", "unreadable-directory"],
    ]);
    for report in [
        serde_json::to_value(&coverage),
        serde_json::to_value(&relations),
        serde_json::to_value(&matrix),
    ] {
        let report = report.expect("json");
        assert_eq!(report.get("unread_documents"), None);
        let sources = report["unread_sources"].as_array().expect("sources").iter();
        let named: Vec<Value> = sources
            .map(|unread| json!([unread["path"], unread["reason"]]))
            .collect();
        assert_eq!(Value::from(named), expected);
    }
    assert_eq!(
        strict_decision(&coverage, &[], WaiverPolicy::Reject).map_err(|e| e.inherited),
        Err(vec![StrictCause::UnreadSources])
    );
    for refused in [
        coverage.require_all_read(),
        relations.require_all_read(),
        matrix.require_all_read(),
    ] {
        let refused = refused.expect_err("unread sources").to_string();
        assert!(refused.starts_with("3 input(s) were not read: broken.rs ("));
    }

    let good = serde_json::to_value(reports(repository(|_| {}).path()).0).expect("json");
    assert_eq!(good.get("unread_sources"), None);
}

#[trace("FR-024-AC-14")]
#[test]
fn without_an_id_pattern_the_loaded_documents_say_which_kinds_count() {
    let unread = |files: &[(&str, &str)]| {
        let dir = TempDir::new().expect("tempdir");
        for (path, text) in files {
            write(dir.path(), path, text);
        }
        Spec::from_path(&dir.path().join("spec"))
            .unread_documents(None, &[dir.path()])
            .into_iter()
            .map(|entry| entry.path)
            .collect::<Vec<_>>()
    };
    let loaded = ("spec/FR-001.md", "---\nid: FR-001\n---\n# FR-001\n");
    let standard = ("spec/ISO-9001.md", "# ISO-9001\n");
    let lost = ("spec/FR-002.md", "# FR-002\n");
    assert_eq!(unread(&[loaded, standard, lost]), ["spec/FR-002.md"]);
    // The first id a file states need not be the one whose kind counts.
    let hashing = ("spec/SHA-256-hashing.md", "# FR-002: Hashing\n");
    let rows = (
        "spec/ISO-9001.md",
        "# ISO-9001\n\n| FR-002-AC-1 | It holds |\n",
    );
    assert_eq!(
        unread(&[loaded, hashing, rows]),
        ["spec/ISO-9001.md", "spec/SHA-256-hashing.md"]
    );
    // Nothing was read: there is no kind to compare with, and no silence.
    assert_eq!(unread(&[lost]), ["spec/FR-002.md"]);
    assert_eq!(unread(&[standard]), ["spec/ISO-9001.md"]);
    // Documents were read and none has a numbered id: only the name of a
    // standard is left out.
    let named = ("spec/pump.md", "---\nid: SENSOR\n---\n# Pump\n");
    let page = ("spec/sensor.md", "# SENSOR-1\n");
    assert_eq!(
        unread(&[named, standard, lost, page]),
        ["spec/FR-002.md", "spec/sensor.md"]
    );
}

/// Validation finds the archetype in any letter case, so this is the one unread
/// document that no other finding of a document's type names.
#[trace("FR-024-AC-16")]
#[test]
fn validate_names_a_type_that_differs_only_in_letter_case() {
    let cased = repository(|root| {
        write(
            root,
            "spec/RULE-002.md",
            LOST.replace("type: Rule", "type: rule"),
        )
    });
    let exact = repository(|root| write(root, "spec/RULE-002.md", LOST));
    for posture in [BundlePosture::Okf, BundlePosture::Strict] {
        let named = |dir: &TempDir| {
            validate_bundle_at(&dir.path().join("spec"), &registry(), posture)
                .warnings
                .iter()
                .filter(|finding| finding.reason == "unknown-type")
                .count()
        };
        assert_eq!(named(&cased), 1, "{posture:?}");
        assert_eq!(named(&exact), 0, "{posture:?}");
    }
}

/// A spec root that is not there, or is a file, was not read: no report over
/// it is complete.
#[trace("FR-024-AC-7")]
#[test]
fn a_document_root_that_is_no_directory_is_unread() {
    let dir = TempDir::new().expect("tempdir");
    write(dir.path(), "plain", "text");
    for root in ["missing", "plain"] {
        let unread = Spec::from_path(&dir.path().join(root)).unread_documents(None, &[dir.path()]);
        let named: Vec<_> = unread
            .iter()
            .map(|entry| (entry.path.as_str(), entry.reason.as_str()))
            .collect();
        assert_eq!(named, [(root, "unreadable-directory")]);
    }
}

/// An unread document of a later member of a corpus is named with its member.
#[trace("FR-024-AC-13")]
#[test]
fn an_unread_document_of_the_second_member_is_named() {
    let first = repository(|_| {});
    let second = repository(|root| write(root, "spec/RULE-002.md", [0xe9_u8]));
    let member = |dir: &TempDir, identity: &str| CorpusMember {
        identity: Some(identity.to_string()),
        load: load_repo(&dir.path().join("spec")),
    };
    let spec =
        Spec::from_members(vec![member(&first, "o/a"), member(&second, "o/b")]).expect("corpus");
    let unread = spec.unread_documents(None, &[first.path(), second.path()]);
    let named: Vec<_> = unread
        .iter()
        .map(|entry| (entry.repo.as_deref(), entry.path.as_str()))
        .collect();
    assert_eq!(named, [(Some("o/b"), "spec/RULE-002.md")]);
}
