//! Fetches the published `@agent-ix/spec-objects-architecture` npm package
//! (FR-075-AC-13) via `npm pack` and extracts its `manifest.yaml`,
//! `schemas/`, and `templates/` into `OUT_DIR/module/`.
//!
//! The `npm pack` -> find `.tgz` -> `tar xzf` sequence itself lives in the
//! `build-npm-fetch` crate (PLAT-901), shared with quire-rs's own root
//! `build.rs` (`@agent-ix/semantic-core`/`@agent-ix/semantic-schema`) so
//! there is exactly one copy of that logic: build-time network access,
//! cached under `OUT_DIR` (so it happens once per `target/`/
//! `CARGO_TARGET_DIR`, not on every build), never at runtime. Nothing here
//! is a copy of the package's bytes committed to this repository — this
//! crate asserts a real module's schemas, resolved through the package
//! manager, the way TC-1872/TC-1873 (FR-075-AC-13) require: the tests read
//! a real module, not an authored-minimal stand-in.
//!
//! Unlike root `build.rs`'s two fetches, this one is allowed to fail: a
//! registry or network failure is surfaced through
//! `SPEC_OBJECTS_ARCHITECTURE_AVAILABLE`/`_UNAVAILABLE_REASON`, which
//! `src/lib.rs` exposes as `is_available()`/`unavailable_reason()` for the
//! two dependent tests to check at runtime.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use build_npm_fetch::FetchError;

/// The declared npm fetch pin. `src/lib.rs`'s `VERSION` reads this same value
/// back via `env!` at compile time — there is only one literal.
const VERSION: &str = "0.10.3";
const REGISTRY: &str = "https://registry.npmjs.org";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=SPEC_OBJECTS_ARCHITECTURE_VERSION={VERSION}");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR set by cargo"));

    match fetch_spec_objects_architecture(VERSION, &out_dir) {
        Ok(()) => {
            println!("cargo:rustc-env=SPEC_OBJECTS_ARCHITECTURE_AVAILABLE=true");
            println!("cargo:rustc-env=SPEC_OBJECTS_ARCHITECTURE_UNAVAILABLE_REASON=");
        }
        Err(reason) => {
            // Single line: `cargo:rustc-env=NAME=VALUE` directives are
            // parsed one per line, and `FetchError`'s `Display` never
            // embeds a newline, but flatten defensively anyway.
            let reason = reason.replace(['\n', '\r'], " ");
            println!(
                "cargo:warning=spec-objects-architecture-fixture: could not fetch \
                 @agent-ix/spec-objects-architecture@{VERSION} ({reason}). This package is \
                 available from the public npm registry. The two tests \
                 that need the real fetched module will skip themselves at runtime instead of \
                 failing the build."
            );
            println!("cargo:rustc-env=SPEC_OBJECTS_ARCHITECTURE_AVAILABLE=false");
            println!("cargo:rustc-env=SPEC_OBJECTS_ARCHITECTURE_UNAVAILABLE_REASON={reason}");
        }
    }
}

/// Fetch `@agent-ix/spec-objects-architecture@<version>` and copy its
/// `manifest.yaml`, `schemas/`, and authoring templates into `out_dir/module`.
///
/// Releases up to 0.16.0 ship the authoring templates under `skeletons/`
/// (PLAT-3109). They are placed under `templates/` whichever name the package
/// uses, so the tests read one layout.
///
/// Idempotent per `out_dir`: `marker` is written **last**, only after every
/// copy below has succeeded, and is what a later build checks. An
/// interruption between copies must not leave a marker that makes a later
/// build short-circuit on an incomplete `module/` — this mirrors how root
/// `build.rs`'s own `.fetched` marker (in `build-npm-fetch`) is written
/// only once its own fetch-and-unpack has fully succeeded.
///
/// Returns `Err(reason)` — rather than panicking — when the npm fetch
/// itself fails (package/version absent on the configured registry); every
/// other failure (local I/O) still panics, matching `build-npm-fetch`'s own
/// fallible/fatal split.
fn fetch_spec_objects_architecture(version: &str, out_dir: &Path) -> Result<(), String> {
    let dest = out_dir.join("module");
    let marker = out_dir.join(".module-fetched");
    let identity = format!("version={version}\nregistry={REGISTRY}\nlayout=templates\n");
    if build_npm_fetch::cache_marker_matches(&marker, &identity) {
        return Ok(());
    }

    // The shared fetch helper also caches unpacked npm packages. Clear the
    // package-specific cache when this fixture's version/registry identity
    // changes so its own marker cannot preserve bytes from another source.
    build_npm_fetch::clear_npm_package_cache(
        "@agent-ix/spec-objects-architecture",
        version,
        out_dir,
    )
    .unwrap_or_else(|e| panic!("clear stale npm package cache: {e}"));

    let package_dir = match build_npm_fetch::try_fetch_npm_package_from_registry(
        "@agent-ix/spec-objects-architecture",
        version,
        REGISTRY,
        out_dir,
    ) {
        Ok(dir) => dir,
        Err(e @ (FetchError::Spawn { .. } | FetchError::PackFailed { .. })) => {
            return Err(e.to_string())
        }
        Err(e) => panic!("{e}"),
    };

    if dest.exists() {
        fs::remove_dir_all(&dest)
            .unwrap_or_else(|e| panic!("remove stale {}: {e}", dest.display()));
    }
    fs::create_dir_all(&dest).unwrap_or_else(|e| panic!("create {}: {e}", dest.display()));

    let name = "manifest.yaml";
    fs::copy(package_dir.join(name), dest.join(name))
        .unwrap_or_else(|e| panic!("copy {name}: {e}"));
    copy_dir(&package_dir.join("schemas"), &dest.join("schemas"));
    let templates = ["templates", "skeletons"]
        .map(|name| package_dir.join(name))
        .into_iter()
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| panic!("no templates/ or skeletons/ in {}", package_dir.display()));
    copy_dir(&templates, &dest.join("templates"));

    // OUT_DIR hygiene: `package_dir` (the unpacked npm-pack tree) is
    // intermediate once its files are copied into `dest` — keep only the
    // final destination directory.
    let npm_packages_dir = out_dir.join("npm-packages");
    let _ = fs::remove_dir_all(&npm_packages_dir);

    // Written last: everything above succeeded, so `dest` is complete.
    fs::write(&marker, identity)
        .unwrap_or_else(|e| panic!("write marker {}: {e}", marker.display()));
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|e| panic!("create {}: {e}", to.display()));
    for entry in fs::read_dir(from).unwrap_or_else(|e| panic!("read_dir {}: {e}", from.display())) {
        let entry = entry.expect("readable dir entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target)
                .unwrap_or_else(|e| panic!("copy {}: {e}", entry.path().display()));
        }
    }
}
