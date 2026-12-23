#![no_main]
//! NFR-011 fuzz target — `parse_document` must not panic on any input, keeps
//! the input verbatim, and gives every byte after the first heading to exactly
//! one section.

#[path = "../support/mod.rs"]
mod support;

use libfuzzer_sys::fuzz_target;
use quire_rs::{extract_frontmatter, parse_document, sections};

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    let document = parse_document(input);
    assert_eq!(document.raw, input, "the input is not kept verbatim");

    let body = extract_frontmatter(input).body;
    let starts = support::line_starts(&body);
    let flat = sections(&document, None);
    let Some(first) = flat.first() else {
        return;
    };
    let mut rebuilt = body[..starts[first.start_line]].to_string();
    for section in flat {
        let heading = &body[starts[section.start_line]..starts[section.start_line + 1]];
        let marks = heading.bytes().take_while(|&byte| byte == b'#').count();
        assert_eq!(marks, usize::from(section.level), "{heading:?}");
        rebuilt.push_str(heading);
        rebuilt.push_str(&section.content);
    }
    assert_eq!(
        rebuilt, body,
        "headings and contents do not rebuild the body"
    );
});
