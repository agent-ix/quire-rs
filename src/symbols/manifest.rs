//! The Rust files that a cargo target compiles only with some features
//! (FR-051-AC-115).

use std::path::Path;

use ix_trace_rs::implements;

/// The root files, walk-relative, of the targets of the manifest at
/// `relative` that have `required-features`. A manifest that cannot be read
/// gates nothing: cargo cannot build it either.
#[implements("FR-051-AC-115")]
pub(super) fn gated_roots(relative: &str, manifest: &Path) -> Vec<String> {
    let Some(table) = std::fs::read_to_string(manifest)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
    else {
        return Vec::new();
    };
    let directory = relative.strip_suffix("Cargo.toml").unwrap_or_default();
    let kinds = [
        ("test", "tests"),
        ("bench", "benches"),
        ("example", "examples"),
        ("bin", "src/bin"),
    ];
    let mut roots = Vec::new();
    for (kind, home) in kinds {
        let targets = table.get(kind).and_then(toml::Value::as_array);
        for target in targets.into_iter().flatten() {
            let needs = target
                .get("required-features")
                .and_then(toml::Value::as_array);
            if needs.map_or(true, Vec::is_empty) {
                continue;
            }
            let text = |key: &str| target.get(key).and_then(toml::Value::as_str);
            if let Some(path) = text("path") {
                let path = path.strip_prefix("./").unwrap_or(path);
                roots.push(format!("{directory}{path}"));
            } else if let Some(name) = text("name") {
                roots.push(format!("{directory}{home}/{name}.rs"));
                roots.push(format!("{directory}{home}/{name}/main.rs"));
            }
        }
    }
    roots
}
