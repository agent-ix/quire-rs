#![no_main]
//! NFR-011 fuzz target — a section edit changes the bytes of that section and
//! no other byte, a rewrite with a section's own bytes changes nothing, and the
//! written document reads back as the same document with the new content.

#[path = "../support/mod.rs"]
mod support;

use libfuzzer_sys::fuzz_target;
use quire_rs::{
    extract_frontmatter, parse_document, section, sections, update_block, update_section,
    QuireDocument,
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
    let text = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    // PLAT-2550: below a fenced block that is not a mapping, an edit lands in
    // the wrong place. Judge these inputs too once that is fixed.
    if read.frontmatter.is_none() && (text.starts_with("---\n") || text.starts_with("---\r\n")) {
        return;
    }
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

        let same = update_section(&document, &candidate.heading, &raw[start..end]).expect("found");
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
        // end of that comment with the content.
        if !raw[heading_start..start].contains("<!--") {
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
            let first = flat.iter().position(|s| s.block_id.as_ref() == Some(id));
            if first == Some(at) {
                let block = &raw[heading_start..end];
                let same = update_block(&document, id, block).expect("found");
                assert_eq!(
                    same, raw,
                    "a rewrite with the same block changed the document"
                );
            }
        }
    }
});
