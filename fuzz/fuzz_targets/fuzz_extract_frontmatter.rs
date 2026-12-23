#![no_main]
//! NFR-011 fuzz target — `extract_frontmatter` must not panic, and its two
//! halves must account for the whole input: the fenced block plus the body is
//! the text that was read, and the mapping is what the block's YAML says.

use libfuzzer_sys::fuzz_target;
use quire_rs::extract_frontmatter;
use serde_json::Value;

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    let read = extract_frontmatter(input);
    let text = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let Some(mapping) = read.frontmatter else {
        assert_eq!(read.body, text, "no frontmatter, but the body lost bytes");
        return;
    };
    let block = text
        .strip_suffix(read.body.as_str())
        .expect("the body is the end of the input");
    let yaml = block
        .strip_prefix("---")
        .and_then(|rest| rest.strip_prefix("\r\n").or(rest.strip_prefix('\n')))
        .and_then(|rest| rest.trim_end_matches(['\r', '\n']).strip_suffix("\n---"))
        .expect("the bytes before the body are one fenced block");
    assert_eq!(
        serde_yaml::from_str::<Value>(yaml).expect("the block is YAML"),
        Value::Object(mapping),
        "the mapping is not what the block says"
    );
});
