//! Pieces shared by the fuzz targets.
#![allow(dead_code)]

use std::path::PathBuf;

/// A path below the repository root, so a target needs no environment.
pub fn repository(path: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the fuzz crate lies in the repository")
        .join(path)
}

/// Run `judge` on a stack large enough for any input libFuzzer generates.
///
/// Sanitizer frames are several times larger than release frames, and the parser
/// crate still recurses when it reports an error at the bottom of a deep file, so
/// a few hundred nested calls could end a campaign on the default stack. How deep
/// a file may nest is asserted by the integration tests on a stack of the usual
/// size.
pub fn on_large_stack(judge: impl FnOnce() + Send) {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn_scoped(scope, judge)
            .expect("spawn the judging thread")
            .join()
            .expect("the judging thread panicked");
    });
}

/// The byte offset at which each line of `text` starts, and its length last.
pub fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .chain(std::iter::once(text.len()))
        .collect()
}
