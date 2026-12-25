//! Section + block writeback (FR-022).
//!
//! Two primitives that take a parsed `QuireDocument` and an edit and
//! return the **full updated markdown** with the rest of the file
//! byte-identical:
//!
//! - [`update_section`]: replace one section's *content* (everything
//!   after the heading line, up to the next heading or EOF).
//!   Heading line + frontmatter + other sections stay byte-identical.
//!   Port of TS `agent-ix/quire`'s `updateSection` from
//!   `~/dev/quire/src/core/writeback.ts`.
//! - [`update_block`]: replace one *block's bytes entirely* — the
//!   heading line and its content together. Found by block_id (the
//!   stable `{#blk-id}` attribute). This is a pure byte-splice edit;
//!   the render-dependent block edit API has been removed.
//!
//! Both functions operate on byte ranges in `doc.raw`, never on the
//! parsed tree. The on-disk markdown stays canonical.

use crate::ast::{QuireDocument, QuireSection};
use crate::error::QuireError;
use crate::query::{matches_heading, section as q_section, sections as q_sections};
use ix_trace_rs::implements;

/// Replace the content of the section whose heading matches
/// `heading` (case-insensitive, section-number-prefix normalized
/// per [`crate::query::section`]) with `new_content`. Returns the
/// updated full-file markdown.
///
/// Errors:
/// - `MissingField` when no section matches.
/// - `AmbiguousTarget` when more than one does.
pub fn update_section(
    doc: &QuireDocument,
    heading: &str,
    new_content: &str,
) -> Result<String, QuireError> {
    let target = q_section(doc, heading).ok_or_else(|| QuireError::MissingField {
        key: heading.to_string(),
        locator: format!("section({heading})"),
    })?;
    only_one(doc, heading, |s| matches_heading(s, heading))?;
    splice_section_content(doc, target, new_content)
}

/// Replace the bytes of the block identified by `block_id` (the
/// stable Pandoc heading attribute `{#blk-id}`) with `new_bytes`.
/// `new_bytes` should be a complete block rendering — heading line
/// (with its `{#blk-id}` attribute preserved) followed by the
/// content. Returns the updated full-file markdown.
///
/// Errors:
/// - `MissingField` when no block carries the given id.
/// - `AmbiguousTarget` when more than one does.
pub fn update_block(
    doc: &QuireDocument,
    block_id: &str,
    new_bytes: &str,
) -> Result<String, QuireError> {
    let target =
        find_block_by_id(&doc.sections, block_id).ok_or_else(|| QuireError::MissingField {
            key: block_id.to_string(),
            locator: format!("block({block_id})"),
        })?;
    only_one(doc, block_id, |s| s.block_id.as_deref() == Some(block_id))?;
    splice_block(doc, target, new_bytes)
}

/// Refuse a name that more than one section answers to: writing to the first
/// of them would change a section the caller may not have meant.
#[implements("FR-022-AC-9")]
fn only_one(
    doc: &QuireDocument,
    key: &str,
    answers: impl Fn(&QuireSection) -> bool,
) -> Result<(), QuireError> {
    let count = q_sections(doc, None)
        .into_iter()
        .filter(|section| answers(section))
        .count();
    if count > 1 {
        return Err(QuireError::AmbiguousTarget {
            key: key.to_string(),
            count,
        });
    }
    Ok(())
}

/// Recursive find by stable block ID. Returns the first section
/// whose `block_id == Some(block_id)`.
fn find_block_by_id<'d>(sections: &'d [QuireSection], block_id: &str) -> Option<&'d QuireSection> {
    for s in sections {
        if s.block_id.as_deref() == Some(block_id) {
            return Some(s);
        }
        if let Some(found) = find_block_by_id(&s.children, block_id) {
            return Some(found);
        }
    }
    None
}

/// The byte offset in `raw` where the body begins, taken from the extraction
/// that the parser counts its lines from. A block that is not a YAML mapping is
/// body text there, so it is body text here too.
#[implements("FR-022-AC-8")]
fn body_start_offset(raw: &str) -> usize {
    raw.len()
        - crate::parser::frontmatter::extract_frontmatter_ref(raw)
            .body
            .len()
}

/// Splice `new_content` into the section's content range, returning
/// the updated full-file markdown. The heading line stays
/// byte-identical; only the content between this heading and the
/// next heading (or EOF) is replaced.
fn splice_section_content(
    doc: &QuireDocument,
    target: &QuireSection,
    new_content: &str,
) -> Result<String, QuireError> {
    let body_offset = body_start_offset(&doc.raw);
    let body = &doc.raw[body_offset..];

    // Walk the body line offsets to find the byte range we're
    // replacing: from "after the heading line" to "start of next
    // heading line" (or end of body).
    let line_offsets = crate::parser::line_offsets(body);
    let content_start_body = line_offsets
        .get(target.start_line + 1)
        .copied()
        .unwrap_or(body.len());
    let next_line = target.end_line + 1; // line *after* the last content line
    let content_end_body = line_offsets.get(next_line).copied().unwrap_or(body.len());

    let abs_start = body_offset + content_start_body;
    let abs_end = body_offset + content_end_body;
    let trailing_newline = doc.raw[..abs_end].ends_with('\n');

    let mut out = String::with_capacity(doc.raw.len() + new_content.len());
    out.push_str(&doc.raw[..abs_start]);

    // CR-069: the heading line has no `\n` of its own when it is the last line
    // of the document, and the content range then starts *at EOF*, immediately
    // after the heading text. Writing content there without a separator
    // concatenates the two: `## Aa` + `body` became the heading `Aa body` —
    // document corruption, not a formatting wobble. Found by TC-896.
    let needs_separator =
        !new_content.is_empty() && abs_start > 0 && !doc.raw[..abs_start].ends_with('\n');
    if needs_separator {
        out.push('\n');
    }

    out.push_str(new_content);
    // Keep the original line boundary at content_end. If the
    // original content ended with `\n` (next-heading boundary or EOF
    // after `\n`), preserve it; otherwise don't add one.
    //
    // CR-069: only when there is content to terminate. An **empty** section has
    // an empty byte range, so there is no trailing newline of its own to
    // preserve — `trailing_newline` is reading the heading line's newline, and
    // acting on it inserted a blank line every time. Rewriting an empty section
    // with its own (empty) content therefore was not the identity, so a tool
    // that rewrites speculatively churned the document on every pass.
    if trailing_newline && !new_content.is_empty() && !new_content.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&doc.raw[abs_end..]);
    Ok(out)
}

/// Splice `new_bytes` into the block's *full* byte range (heading
/// line + content) — returns the updated full-file markdown.
fn splice_block(
    doc: &QuireDocument,
    target: &QuireSection,
    new_bytes: &str,
) -> Result<String, QuireError> {
    let body_offset = body_start_offset(&doc.raw);
    let body = &doc.raw[body_offset..];
    let line_offsets = crate::parser::line_offsets(body);

    let block_start_body = line_offsets
        .get(target.start_line)
        .copied()
        .unwrap_or(body.len());
    let next_line = target.end_line + 1;
    let block_end_body = line_offsets.get(next_line).copied().unwrap_or(body.len());

    let abs_start = body_offset + block_start_body;
    let abs_end = body_offset + block_end_body;
    let trailing_newline = doc.raw[..abs_end].ends_with('\n');

    let mut out = String::with_capacity(doc.raw.len() + new_bytes.len());
    out.push_str(&doc.raw[..abs_start]);
    out.push_str(new_bytes);
    if trailing_newline && !new_bytes.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&doc.raw[abs_end..]);
    Ok(out)
}

#[cfg(test)]
mod exhaustive;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_document;
    use ix_trace_rs::trace;

    // ─── update_section ─────────────────────────────────────────────

    // Port of TS writeback.test.ts FR-014-AC-1: target section replaced.
    #[trace("FR-022-AC-1")]
    // the content range is what changes.
    #[test]
    fn update_section_replaces_target_content() {
        let md = "## Purpose\nold purpose\n## Scope\nthe scope\n";
        let doc = parse_document(md);
        let out = update_section(&doc, "Purpose", "new purpose\n").expect("ok");
        assert_eq!(out, "## Purpose\nnew purpose\n## Scope\nthe scope\n");
    }

    #[trace("FR-014-AC-2")]
    // other sections byte-identical.
    #[trace("FR-022-AC-1")]
    // and nothing else does.
    #[test]
    fn update_section_preserves_other_sections_byte_identical() {
        let md = "## Purpose\nold\n## Scope\nthe scope   \n  with  spaces\n";
        let doc = parse_document(md);
        let out = update_section(&doc, "Purpose", "x\n").expect("ok");
        // The Scope section's bytes survive unchanged.
        assert!(out.contains("## Scope\nthe scope   \n  with  spaces\n"));
    }

    #[trace("FR-014-AC-3")]
    // frontmatter preserved.
    #[trace("FR-022-AC-4")]
    // frontmatter is byte-identical through the edit.
    #[test]
    fn update_section_preserves_frontmatter_byte_identical() {
        let md = "---\nid: FR-001\ntitle: x\n---\n## Behavior\nold\n## Acceptance\n- AC-1\n";
        let doc = parse_document(md);
        let out = update_section(&doc, "Behavior", "new behavior\n").expect("ok");
        assert!(out.starts_with("---\nid: FR-001\ntitle: x\n---\n"));
        assert!(out.contains("## Behavior\nnew behavior\n"));
        assert!(out.contains("## Acceptance\n- AC-1\n"));
    }

    #[trace("FR-022-AC-5")]
    // an unknown heading errors and changes nothing.
    #[test]
    fn update_section_unknown_heading_returns_missing_field() {
        let md = "## A\nbody\n";
        let doc = parse_document(md);
        let err = update_section(&doc, "Nope", "x").expect_err("missing");
        assert!(matches!(err, QuireError::MissingField { .. }));
    }

    #[test]
    fn update_section_handles_no_frontmatter() {
        let md = "## A\nold\n## B\nb\n";
        let doc = parse_document(md);
        let out = update_section(&doc, "A", "new\n").unwrap();
        assert_eq!(out, "## A\nnew\n## B\nb\n");
    }

    // ─── update_block (block_id addressing) ──────────────────────────

    #[trace("FR-022-AC-2")]
    // a block edit replaces heading and content together.
    #[test]
    fn update_block_replaces_heading_and_content() {
        let md =
            "## Behavior {#blk-7af2}\nold body\nold line 2\n## Acceptance {#blk-9c14}\n- AC-1\n";
        let doc = parse_document(md);
        let new_bytes = "## Behavior {#blk-7af2}\nnew body\n";
        let out = update_block(&doc, "blk-7af2", new_bytes).expect("ok");
        assert_eq!(
            out,
            "## Behavior {#blk-7af2}\nnew body\n## Acceptance {#blk-9c14}\n- AC-1\n"
        );
    }

    #[trace("FR-022-AC-3")]
    // untouched blocks keep their exact bytes.
    #[test]
    fn update_block_other_blocks_byte_identical() {
        let md =
            "---\nid: FR-001\n---\n## Behavior {#blk-a}\nold\n## Acceptance {#blk-b}\n- AC-1\n  - nested  \n";
        let doc = parse_document(md);
        let out = update_block(&doc, "blk-a", "## Behavior {#blk-a}\nnew\n").unwrap();
        assert!(out.starts_with("---\nid: FR-001\n---\n"));
        assert!(out.contains("## Acceptance {#blk-b}\n- AC-1\n  - nested  \n"));
    }

    #[trace("FR-020-AC-1")]
    // lookup walks the nested section tree.
    #[test]
    fn update_block_finds_nested_block_id() {
        let md = "## Parent\nparent body\n### Inner {#blk-deep}\ninner old\n## Other\nother\n";
        let doc = parse_document(md);
        let out = update_block(&doc, "blk-deep", "### Inner {#blk-deep}\ninner new\n").unwrap();
        assert!(out.contains("### Inner {#blk-deep}\ninner new\n"));
        assert!(out.contains("## Parent\nparent body\n"));
        assert!(out.contains("## Other\nother\n"));
    }

    #[trace("FR-022-AC-5")]
    // an unknown block id errors and changes nothing.
    #[test]
    fn update_block_unknown_id_returns_missing_field() {
        let md = "## A {#blk-x}\nbody\n";
        let doc = parse_document(md);
        let err = update_block(&doc, "nope", "## A {#blk-x}\nbody\n").expect_err("missing");
        assert!(matches!(err, QuireError::MissingField { .. }));
    }

    #[trace("FR-022-AC-2")]
    // the heading after the block stays a heading.
    #[test]
    fn update_block_without_a_final_newline_keeps_the_next_heading() {
        let md = "## Behavior {#blk-a}\nold\n## Acceptance {#blk-b}\n- AC-1\n";
        let doc = parse_document(md);
        let out = update_block(&doc, "blk-a", "## Behavior {#blk-a}\nnew").expect("ok");
        assert_eq!(
            out,
            "## Behavior {#blk-a}\nnew\n## Acceptance {#blk-b}\n- AC-1\n"
        );
    }

    // Stable round-trip property: update_block followed by
    // parse_document of the result gives back a doc whose block_id is
    // preserved.
    #[trace("FR-019-AC-3")]
    // the id survives the write-back it addressed.
    #[test]
    fn update_block_preserves_block_id_through_roundtrip() {
        let md = "## Behavior {#blk-7af2}\nold\n## Acceptance {#blk-9c14}\n- AC\n";
        let doc1 = parse_document(md);
        let out = update_block(&doc1, "blk-7af2", "## Behavior {#blk-7af2}\nnew\n").unwrap();
        let doc2 = parse_document(&out);
        let id1: Vec<Option<&str>> = doc1
            .sections
            .iter()
            .map(|s| s.block_id.as_deref())
            .collect();
        let id2: Vec<Option<&str>> = doc2
            .sections
            .iter()
            .map(|s| s.block_id.as_deref())
            .collect();
        assert_eq!(id1, id2);
        assert_eq!(id1, vec![Some("blk-7af2"), Some("blk-9c14")]);
    }
}
