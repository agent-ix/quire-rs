#![no_main]
//! NFR-011 fuzz target — the path-query request reader, and the two canonical
//! spellings it is built on: an accepted address or timestamp reads back as
//! itself, and an address encodes any artifact id without loss.

use libfuzzer_sys::fuzz_target;
use quire_rs::path_query::{Address, PathQueryRequest, UtcTime};

fuzz_target!(|data: &[u8]| {
    let request = PathQueryRequest::from_json(data);
    assert_eq!(PathQueryRequest::from_json(data), request);
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(address) = Address::parse(input) {
        assert_eq!(Address::parse(address.as_str()), Some(address));
    }
    if let Some(time) = UtcTime::parse(input) {
        assert_eq!(time.as_str(), input);
    }
    match Address::new("agent-ix/quire-rs", input) {
        Some(address) => {
            assert_eq!(address.repo(), "agent-ix/quire-rs");
            assert_eq!(Address::parse(address.as_str()), Some(address));
        }
        None => assert!(input.is_empty(), "{input:?} has no address"),
    }
});
