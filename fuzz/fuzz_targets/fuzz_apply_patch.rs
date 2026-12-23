#![no_main]
//! NFR-011 fuzz target — `apply_patch` on the demo archetype must not panic, and
//! a patch it accepts gives a value the archetype's schema accepts (FR-002-AC-4).

use libfuzzer_sys::fuzz_target;
use quire_rs::{apply_patch, validate, Registry};
use serde_json::Value;
use std::sync::OnceLock;

fn registry() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(|| {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tests")
            .join("fixtures")
            .join("modules");
        Registry::load_from(&[p.as_path()]).expect("load")
    })
}

fuzz_target!(|data: &[u8]| {
    let s = match std::str::from_utf8(data) {
        Ok(s) => s,
        Err(_) => return,
    };
    let patch: Value = match serde_json::from_str(s) {
        Ok(v) => v,
        Err(_) => return,
    };
    let r = registry();
    let arch = match r.archetype("demo-item") {
        Some(a) => a,
        None => return,
    };
    if let Ok(patched) = apply_patch(arch, &Value::Object(Default::default()), &patch) {
        assert!(
            validate(arch, &patched).is_ok(),
            "an accepted patch gives a value the schema refuses"
        );
    }
});
