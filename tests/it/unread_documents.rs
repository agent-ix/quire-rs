//! A document that the walk could not read is named by every result computed
//! over the corpus, and a file that was never meant as a document is not.
//!
//! The fixture module is `tests/fixtures/traceability/relation-report`. The
//! cases need real files: bytes that are not UTF-8, permissions and links.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::corpus::{
    design_matrix, relation_report, validate_bundle_at, RelationReportMember, Spec,
};
use quire_rs::coverage::compute;
use quire_rs::symbols::{extract_tree, trace as sym_trace, DiagnosticSeverity};
use quire_rs::{parse_document, update_block, update_section, BundlePosture, Registry};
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

/// The `unread_documents` of the coverage, relation and design matrix reports.
fn unread(root: &Path) -> [(&'static str, Value); 3] {
    let registry = registry();
    let spec = Spec::from_path(&root.join("spec"));
    let model = registry.traceability().expect("model");
    let graph = sym_trace::bind(&extract_tree(&root.join("src")), model);
    let coverage = compute(&spec, &registry, &graph, root).expect("coverage");
    let members = [RelationReportMember {
        root,
        matrix: &coverage.coverage_matrix,
    }];
    let relations = relation_report(&spec, &registry, &members, &[]).expect("relations");
    let matrix = design_matrix(&spec, &registry, &members).expect("matrix");
    let of = |report: Value| report["unread_documents"].clone();
    [
        (
            "coverage",
            of(serde_json::to_value(&coverage).expect("json")),
        ),
        (
            "relations",
            of(serde_json::to_value(relations).expect("json")),
        ),
        ("matrix", of(serde_json::to_value(matrix).expect("json"))),
    ]
}

/// Each case: a name, the change, and the one unread entry it must give.
type Case = (&'static str, fn(&Path), &'static str, &'static str);

const UNREAD: [Case; 22] = [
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
        // Validation reads a document whatever its type is, and has its own
        // finding for an unknown one.
        if named != usize::from(reason != "unknown-type") {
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
    let controls: [Control; 15] = [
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
        ("an index of loaded documents", |root| {
            write(
                root,
                "spec/README.md",
                "# RULE-001 and others\n\n| Id | Title |\n|--|--|\n| RULE-001 | One |\n| [CON-001](CON-001.md) | One |\n| RULE-001-AC-1 | It holds |\n| other | RULE-009 |\n",
            )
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
        write(root, "spec/RULE-003.md", [0xff]);
    });
    let manifest = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/relation-report/manifest.yaml"),
    )
    .expect("manifest")
    .replace(
        "traceability:\n",
        "traceability:\n  exclude: ['spec/fixtures/**']\n",
    );
    let registry = Registry::from_inline_parts(manifest.as_bytes(), &Default::default())
        .expect("module loads");
    let spec = Spec::from_path(&dir.path().join("spec"));
    let model = registry.traceability().expect("model");
    let graph = sym_trace::bind(&extract_tree(&dir.path().join("src")), model);
    let coverage = compute(&spec, &registry, &graph, dir.path()).expect("coverage");
    let coverage = serde_json::to_value(coverage).expect("json");
    let paths: Vec<_> = coverage["unread_documents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| entry["path"].clone())
        .collect();
    assert_eq!(paths, ["spec/RULE-003.md"]);
}
