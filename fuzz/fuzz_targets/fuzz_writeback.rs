#![no_main]
//! NFR-011 fuzz target — a section edit changes the bytes of that section and
//! no other byte, a rewrite with a section's own bytes changes nothing, and the
//! written document reads back as the same document with the new content.

#[path = "../support/mod.rs"]
mod support;

use libfuzzer_sys::fuzz_target;
use quire_rs::{
    extract_frontmatter, parse_document, section, sections, update_block, update_section,
    QuireDocument, QuireError,
};

const NEW: &str = "replaced\n";

/// Heading, level, block id and content of every section, in document order.
fn outline(document: &QuireDocument) -> Vec<(String, u8, Option<String>, String)> {
    sections(document, None)
        .into_iter()
        .map(|s| {
            let content = s.content.clone();
            (s.heading.clone(), s.level, s.block_id.clone(), content)
        })
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let Ok(raw) = std::str::from_utf8(data) else {
        return;
    };
    let read = extract_frontmatter(raw);
    let base = raw.len() - read.body.len();
    let starts = support::line_starts(&read.body);
    let document = parse_document(raw);
    let flat = sections(&document, None);

    for (at, candidate) in flat.iter().enumerate().take(8) {
        // A lookup answers with the first section of that heading.
        if !section(&document, &candidate.heading).is_some_and(|s| std::ptr::eq(s, *candidate)) {
            continue;
        }
        let heading_start = base + starts[candidate.start_line];
        let start = base + starts[candidate.start_line + 1];
        let end = flat
            .get(at + 1)
            .map_or(raw.len(), |next| base + starts[next.start_line]);

        // Lookup also folds case and section numbers, so the reported count may
        // exceed the number of identical headings.
        let namesakes = flat
            .iter()
            .filter(|s| s.heading == candidate.heading)
            .count();
        let same = match update_section(&document, &candidate.heading, &raw[start..end]) {
            Err(QuireError::AmbiguousTarget { count, .. }) => {
                assert!(count > 1 && count >= namesakes);
                continue;
            }
            result => result.expect("found"),
        };
        assert_eq!(namesakes, 1, "a repeated heading was written");
        assert_eq!(
            same, raw,
            "a rewrite with the same content changed the document"
        );

        let written = update_section(&document, &candidate.heading, NEW).expect("found");
        let separator = if raw[..start].ends_with('\n') {
            ""
        } else {
            "\n"
        };
        assert_eq!(
            written,
            format!("{}{separator}{NEW}{}", &raw[..start], &raw[end..]),
            "bytes outside the section changed"
        );

        // A heading that opens an HTML comment closed in its content loses the
        // end of that comment with the content. Replacing bytes inside a
        // malformed --- block can also move the body boundary; only compare
        // section outlines when both parses begin the body at the same byte.
        let written_body_start = written.len() - extract_frontmatter(&written).body.len();
        if !raw[heading_start..start].contains("<!--") && written_body_start == base {
            let mut expected = outline(&document);
            expected[at].3 = NEW.to_string();
            let reread = parse_document(&written);
            assert_eq!(
                outline(&reread),
                expected,
                "the written document reads differently"
            );
            assert_eq!(reread.frontmatter, document.frontmatter);
        }

        if let Some(id) = &candidate.block_id {
            let holders = flat
                .iter()
                .filter(|s| s.block_id.as_ref() == Some(id))
                .count();
            let block = &raw[heading_start..end];
            match update_block(&document, id, block) {
                Err(QuireError::AmbiguousTarget { count, .. }) => assert_eq!(count, holders),
                result => {
                    assert_eq!(holders, 1, "a repeated block id was written");
                    assert_eq!(
                        result.expect("found"),
                        raw,
                        "a rewrite with the same block changed the document"
                    );
                }
            }
        }
    }
});
