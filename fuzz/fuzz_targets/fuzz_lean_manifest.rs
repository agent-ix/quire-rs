#![no_main]
//! NFR-011 fuzz target — the reader of a Lean binding export. An accepted
//! manifest names the revision that was asked for and only source paths inside
//! the repository, and reads back from its own serialization.

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use quire_rs::symbols::lean_bindings::LeanManifest;

const REVISION: &str = "cb6074f83d5ea5774f29c762b723fc498482bc78";

fn judge(data: &[u8]) -> bool {
    let Ok(manifest) = LeanManifest::parse(data, REVISION) else {
        return false;
    };
    assert_eq!(manifest.revision(), REVISION);
    for module in manifest.modules() {
        let path = std::path::Path::new(&module.path);
        assert!(
            path.components()
                .all(|part| matches!(part, std::path::Component::Normal(_))),
            "{path:?} leaves the repository"
        );
    }
    let written = serde_json::to_vec(&manifest).expect("serializes");
    assert_eq!(
        LeanManifest::parse(&written, REVISION).expect("reads"),
        manifest
    );
    true
}

fuzz_target!(|data: &[u8]| {
    static HEALTHY: OnceLock<()> = OnceLock::new();
    HEALTHY.get_or_init(|| {
        let fixture = include_bytes!("../../tests/fixtures/traceability/lean-bindings-v1.json");
        assert!(judge(fixture), "the healthy fixture must be accepted");
    });
    judge(data);
});
