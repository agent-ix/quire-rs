//! Writes into generated documents, compared with the document the test itself
//! put together: where each section starts and ends is known from the parts.

use ix_trace_rs::trace;
use proptest::prelude::*;
use quire_rs::{extract_frontmatter, parse_document, section, update_block, update_section};

/// One section: its level and its content, with line endings as written.
#[derive(Debug, Clone)]
struct Part {
    level: usize,
    content: String,
}

#[derive(Debug, Clone)]
struct Parts {
    mark: &'static str,
    frontmatter: String,
    end: &'static str,
    preamble: String,
    sections: Vec<Part>,
}

impl Parts {
    /// Every heading is unique and carries a block id.
    fn heading(&self, at: usize) -> String {
        let level = "#".repeat(self.sections[at].level);
        format!("{level} Part {at} {{#blk-{at}}}{}", self.end)
    }

    /// The document, with one section's content replaced when `edit` names it.
    fn document(&self, edit: Option<(usize, &str)>) -> String {
        let mut out = format!("{}{}{}", self.mark, self.frontmatter, self.preamble);
        for (at, part) in self.sections.iter().enumerate() {
            out.push_str(&self.heading(at));
            match edit {
                Some((edited, content)) if edited == at => out.push_str(content),
                _ => out.push_str(&part.content),
            }
        }
        out
    }
}

/// Lines that are no heading: text, non-ASCII text, blank lines, trailing
/// space, thematic breaks and a fence around a line that looks like a heading.
fn content(end: &'static str) -> impl Strategy<Value = String> {
    let line = prop_oneof![
        4 => "[a-zé漢 ]{0,8}",
        1 => Just("---".to_string()),
        1 => Just("text  ".to_string()),
        1 => Just("- item".to_string()),
        2 => Just(format!("```text{end}# not a heading{end}```")),
        1 => Just(format!("~~~~{end}~~~{end}## nor this{end}~~~~")),
    ];
    proptest::collection::vec(line, 0..5).prop_map(move |lines| {
        lines
            .into_iter()
            .map(|line| format!("{line}{end}"))
            .collect()
    })
}

fn parts() -> impl Strategy<Value = Parts> {
    prop_oneof![Just("\n"), Just("\r\n")].prop_flat_map(|end| {
        let frontmatter = prop_oneof![
            1 => Just(String::new()),
            3 => "[a-zé]{0,6}".prop_map(move |title| {
                format!("---{end}id: X-1{end}title: \"{title}\"{end}---{end}")
            }),
        ];
        let part = (1..=4usize, content(end)).prop_map(|(level, content)| Part { level, content });
        (
            prop_oneof![Just(""), Just("\u{FEFF}")],
            frontmatter,
            content(end),
            proptest::collection::vec(part, 1..6),
        )
            .prop_map(move |(mark, frontmatter, preamble, sections)| Parts {
                mark,
                // Without frontmatter a leading break would open a block.
                preamble: if frontmatter.is_empty() {
                    format!("start{end}{preamble}")
                } else {
                    preamble
                },
                frontmatter,
                end,
                sections,
            })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    #[trace("FR-006-AC-5", "FR-008-AC-3")]
    #[test]
    fn the_reader_finds_the_parts_the_document_was_made_of(parts in parts()) {
        let raw = parts.document(None);
        let read = extract_frontmatter(&raw);
        prop_assert_eq!(format!("{}{}{}", parts.mark, parts.frontmatter, read.body), raw.clone());
        prop_assert_eq!(read.frontmatter.is_some(), !parts.frontmatter.is_empty());

        let document = parse_document(&raw);
        for (at, part) in parts.sections.iter().enumerate() {
            let found = section(&document, &format!("Part {at}")).expect("a section per heading");
            prop_assert_eq!(&found.content, &part.content);
            prop_assert_eq!(usize::from(found.level), part.level);
        }
    }

    #[trace("FR-022-AC-1", "FR-022-AC-4")]
    #[test]
    fn a_section_write_changes_that_section_alone(
        parts in parts(),
        pick in any::<prop::sample::Index>(),
        new in "[a-z漢]{1,8}\n",
    ) {
        let at = pick.index(parts.sections.len());
        let before = parse_document(&parts.document(None));
        let written = update_section(&before, &format!("Part {at}"), &new).expect("found");
        prop_assert_eq!(&written, &parts.document(Some((at, &new))));

        let after = parse_document(&written);
        prop_assert_eq!(&after.frontmatter, &before.frontmatter);
        for (other, part) in parts.sections.iter().enumerate() {
            let expected = if other == at { &new } else { &part.content };
            let found = section(&after, &format!("Part {other}")).expect("still there");
            prop_assert_eq!(&found.content, expected);
        }
    }

    #[trace("FR-022-AC-2", "FR-022-AC-3", "FR-022-AC-4")]
    #[test]
    fn a_block_write_changes_that_block_alone(
        parts in parts(),
        pick in any::<prop::sample::Index>(),
        new in "[a-z漢]{1,8}\n",
    ) {
        let at = pick.index(parts.sections.len());
        let document = parse_document(&parts.document(None));
        let block = format!("{}{new}", parts.heading(at));
        let written = update_block(&document, &format!("blk-{at}"), &block).expect("found");
        prop_assert_eq!(written, parts.document(Some((at, &new))));
    }
}

/// A leading fenced block that is no mapping is read as body, so its lines are
/// part of the lines an edit counts.
#[trace("FR-006-AC-3", "FR-022-AC-1", "FR-022-AC-4")]
#[test]
#[ignore = "PLAT-2550: below a fenced block that is no mapping, an edit lands in the wrong place"]
fn a_section_write_below_a_block_that_is_no_mapping_changes_that_section_alone() {
    for block in ["- a\n", "a plain line\n", "id: : broken\n"] {
        let head = format!("---\n{block}---\n## A\n");
        let raw = format!("{head}old\n## B\nkept\n");
        let written = update_section(&parse_document(&raw), "A", "new\n").expect("found");
        assert_eq!(written, format!("{head}new\n## B\nkept\n"), "{block:?}");
    }
}
