//! Odd input for heading walk, write-back and reference resolution.

use std::fs;

use ix_trace_rs::trace;
use quire_rs::corpus::Spec;
use quire_rs::{parse_document, reader_blocks, update_block, update_section, QuireError};

fn corpus(files: &[(&str, &str)]) -> Spec {
    let dir = tempfile::tempdir().expect("tempdir");
    for (id, body) in files {
        let text = format!("---\nid: {id}\ntitle: {id}\ntype: Rule\n---\n{body}");
        fs::write(dir.path().join(format!("{id}.md")), text).expect("write");
    }
    Spec::from_path(dir.path())
}

#[trace("FR-026-AC-18")]
#[test]
fn foreign_spellings_of_one_target_keep_every_authority() {
    let spec = corpus(&[(
        "RULE-001",
        "[b](ix://two/b/X-9) [a](ix://one/a/X-9) [again](ix://two/b/X-9)\n",
    )]);
    let edges = spec.edges();
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(edges[0].authorities, ["one/a", "two/b"]);

    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(
        dir.path().join("RULE-001.md"),
        "---\nid: RULE-001\ntype: Rule\nrelationships:\n  - target: X-9\n    type: references\n---\n[a](ix://one/a/X-9)\n",
    )
    .expect("write");
    let spec = Spec::from_path(dir.path());
    let edges = spec.edges();
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert!(edges[0].authorities.is_empty(), "{edges:?}");
}

#[trace("FR-026-AC-17")]
#[test]
fn a_difference_in_any_public_field_makes_edges_unequal() {
    let spec = corpus(&[("RULE-001", "[b](ix://two/b/X-9)\n")]);
    let edge = spec.edges()[0].clone();
    assert_eq!(edge, edge.clone());

    let differ = |change: fn(&mut quire_rs::corpus::Edge)| {
        let mut other = edge.clone();
        change(&mut other);
        assert_ne!(edge, other, "{other:?}");
    };
    differ(|e| e.source = "OTHER".into());
    differ(|e| e.target = "OTHER".into());
    differ(|e| e.edge_type = "OTHER".into());
    differ(|e| e.resolution = quire_rs::corpus::Resolution::Resolved);
    differ(|e| e.authorities.clear());
    differ(|e| e.source_repo = Some("o/r".into()));
    differ(|e| e.target_repo = Some("o/r".into()));
    differ(|e| e.references.clear());
}

fn headings(text: &str) -> Vec<String> {
    fn walk(sections: &[quire_rs::QuireSection], out: &mut Vec<String>) {
        for section in sections {
            out.push(section.heading.clone());
            walk(&section.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&parse_document(text).sections, &mut out);
    out
}

#[trace("FR-007-AC-10")]
#[test]
fn a_comment_opener_that_is_only_text_hides_no_heading() {
    for line in [
        "write `<!--` to open a comment",
        "write ``a ` <!--`` to open a comment",
        "the marker <!-- is never closed",
        "- an item naming <!--",
        "`x` then <!-- never closed",
    ] {
        let text = format!("## A\n{line}\n## Acceptance Criteria\nx\n");
        assert_eq!(headings(&text), ["A", "Acceptance Criteria"], "{line}");
    }
    // A later comment does not make the quoted opener real.
    let text = "## A\n`<!--`\n## B\n<!-- note -->\n## C\n";
    assert_eq!(headings(text), ["A", "B", "C"]);
}

#[trace("FR-007-AC-10")]
#[test]
fn a_real_comment_still_hides_its_headings() {
    for opener in [
        "<!--",
        "  <!-- draft",
        "text <!--",
        "<!-- `-->` <!--",
        "` <!--",
    ] {
        let text = format!("## A\n{opener}\n## Hidden\n-->\n## B\n");
        assert_eq!(headings(&text), ["A", "B"], "{opener}");
    }
    assert_eq!(headings("## A\n<!--\n## Hidden\n"), ["A"]);
}

#[trace("FR-022-AC-9")]
#[test]
fn a_name_two_sections_answer_to_is_not_written() {
    let text = "## Notes {#blk-n}\nfirst\n## Other\n### notes\nsecond\n## Tail {#blk-n}\nt\n";
    let doc = parse_document(text);
    for result in [
        update_section(&doc, "Notes", "new\n"),
        update_block(&doc, "blk-n", "## Notes {#blk-n}\nnew\n"),
    ] {
        match result {
            Err(QuireError::AmbiguousTarget { count, .. }) => assert_eq!(count, 2),
            other => panic!("wrote to one of two: {other:?}"),
        }
    }
    let out = update_section(&doc, "Other", "").expect("one section");
    assert_eq!(out, text);
}

#[trace("FR-007-AC-10")]
#[test]
fn a_quoted_comment_opener_hides_no_prose() {
    for first in ["write `<!--` to open", "the marker <!-- is never closed"] {
        let blocks = reader_blocks(&format!("{first}\n\nLater words.\n"));
        assert!(
            blocks.iter().any(|b| b.text.contains("Later words")),
            "{first}: {blocks:?}"
        );
    }
    let closed = reader_blocks("the marker <!--\n\nLater words.\n-->\n");
    assert!(
        !closed.iter().any(|b| b.text.contains("Later words")),
        "{closed:?}"
    );
}
