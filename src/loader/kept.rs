//! The last closed module sets that this process loaded (FR-013 "Closed module
//! set").
//!
//! A program that asks several questions about one set of modules names the set
//! each time. Compiling its schemas again is most of the time of such a program.
//! A set is loaded again only when a file of it, its name or its place differs
//! from what the kept answer was made of, so the answer is the one of a new load.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ix_trace_rs::implements;

use super::module_files::read_file;
use super::LoadOutcome;

/// How many sets are kept.
const KEPT_SETS: usize = 2;
/// A larger folder is no installed module, but for example a whole repository.
const MAX_ENTRIES: usize = 20_000;
/// The most bytes that the files of one set may have together.
const MAX_BYTES: usize = 64 << 20;

/// The sets that this process keeps.
pub(super) static KEPT: Kept = Kept(Mutex::new(Vec::new()));

/// Loaded sets, the newest first.
pub(super) struct Kept(Mutex<Vec<Arc<KeptSet>>>);

/// One set: everything that a load of it can read, and what each load gave.
struct KeptSet {
    installed: BTreeSet<PathBuf>,
    content: Content,
    /// By the root as the caller wrote it, because messages repeat it.
    outcomes: BTreeMap<PathBuf, LoadOutcome>,
}

/// Every entry below the module roots, with the bytes of each file.
#[derive(PartialEq, Eq)]
struct Content(BTreeMap<PathBuf, Option<Vec<u8>>>);

impl Content {
    /// Reads the modules at the canonical roots `installed`. `None` is for a set
    /// that is not kept: one with an entry that cannot be read, with a link,
    /// with anything else that is no file and no directory, or a very large one.
    fn read(installed: &BTreeSet<PathBuf>) -> Option<Self> {
        let mut entries = BTreeMap::new();
        let mut bytes = 0;
        for root in installed {
            let mut open = vec![root.clone()];
            while let Some(directory) = open.pop() {
                for entry in std::fs::read_dir(&directory).ok()? {
                    let entry = entry.ok()?;
                    let kind = entry.file_type().ok()?;
                    let path = entry.path();
                    let content = if kind.is_dir() {
                        open.push(path.clone());
                        None
                    } else if kind.is_file() {
                        bytes += usize::try_from(entry.metadata().ok()?.len()).ok()?;
                        if bytes > MAX_BYTES {
                            return None;
                        }
                        Some(read_file(root, path.strip_prefix(root).ok()?).ok()?)
                    } else {
                        return None;
                    };
                    entries.insert(path, content);
                    if entries.len() > MAX_ENTRIES {
                        return None;
                    }
                }
            }
        }
        Some(Self(entries))
    }
}

impl Kept {
    /// The outcome of each of `roots`, in their order: the kept ones where nothing
    /// of the set changed, and those of `load` otherwise.
    #[implements("FR-013-AC-34", "FR-013-AC-35")]
    pub(super) fn each_outcome(
        &self,
        roots: &[&Path],
        installed: &[PathBuf],
        load: impl Fn(&Path) -> LoadOutcome,
    ) -> Vec<LoadOutcome> {
        let fresh = || roots.iter().map(|root| load(root)).collect::<Vec<_>>();
        // A root that is no module is reported by the load and never kept.
        if installed.len() != roots.len() {
            return fresh();
        }
        let installed: BTreeSet<PathBuf> = installed.iter().cloned().collect();
        let Some(content) = Content::read(&installed) else {
            return fresh();
        };
        let kept = {
            let sets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            sets.iter()
                .find(|set| set.installed == installed && set.content == content)
                .cloned()
        };
        if let Some(kept) = kept {
            let outcomes = roots.iter().map(|root| kept.outcomes.get(*root).cloned());
            if let Some(outcomes) = outcomes.collect::<Option<Vec<_>>>() {
                return outcomes;
            }
        }
        let outcomes = fresh();
        let by_root = roots.iter().map(|root| root.to_path_buf());
        let set = Arc::new(KeptSet {
            content,
            outcomes: by_root.zip(outcomes.iter().cloned()).collect(),
            installed,
        });
        let mut sets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sets.retain(|other| other.installed != set.installed);
        sets.truncate(KEPT_SETS - 1);
        sets.insert(0, set);
        outcomes
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ix_trace_rs::trace;

    use super::*;
    use crate::loader::load_named_module;

    fn module(folder: &Path, name: &str) -> PathBuf {
        let root = folder.join(name);
        fs::create_dir_all(root.join("schemas")).expect("folder");
        fs::write(
            root.join("manifest.yaml"),
            format!("name: {name}\nversion: 1.0.0\narchetypes:\n  - name: {name}-note\n    frontmatter_schema_ref: schemas/note.json\n"),
        )
        .expect("manifest");
        fs::write(root.join("schemas/note.json"), r#"{"type":"object"}"#).expect("schema");
        root.canonicalize().expect("root")
    }

    /// Loads `roots` through `kept`, and says how many modules were read.
    fn load(kept: &Kept, roots: &[&PathBuf]) -> (Vec<LoadOutcome>, usize) {
        let installed: Vec<PathBuf> = roots.iter().map(|root| root.to_path_buf()).collect();
        let roots: Vec<&Path> = roots.iter().map(|root| root.as_path()).collect();
        let read = std::cell::Cell::new(0);
        let outcomes = kept.each_outcome(&roots, &installed, |root| {
            read.set(read.get() + 1);
            load_named_module(root, &installed)
        });
        (outcomes, read.get())
    }

    fn names(outcomes: &[LoadOutcome]) -> Vec<&str> {
        outcomes
            .iter()
            .flat_map(|one| &one.modules)
            .map(|one| one.name.as_str())
            .collect()
    }

    #[trace("FR-013-AC-34")]
    #[test]
    fn the_same_set_is_compiled_once_in_any_order() {
        let folder = tempfile::tempdir().expect("folder");
        let (a, b) = (module(folder.path(), "a"), module(folder.path(), "b"));
        let kept = Kept(Mutex::new(Vec::new()));
        let (first, read) = load(&kept, &[&a, &b]);
        assert_eq!((names(&first), read), (vec!["a", "b"], 2));
        let (second, read) = load(&kept, &[&b, &a]);
        assert_eq!((names(&second), read), (vec!["b", "a"], 0));
        assert!(Arc::ptr_eq(
            &first[0].modules[0].archetypes[0],
            &second[1].modules[0].archetypes[0]
        ));
        // Another set is another load, and both are kept.
        assert_eq!(load(&kept, &[&a]).1, 1);
        assert_eq!(load(&kept, &[&a, &b]).1, 0);
        assert_eq!(load(&kept, &[&b]).1, 1);
        assert_eq!(kept.0.lock().expect("sets").len(), KEPT_SETS);
    }

    #[trace("FR-013-AC-35")]
    #[test]
    fn a_change_in_the_set_is_always_read() {
        let folder = tempfile::tempdir().expect("folder");
        let (a, b) = (module(folder.path(), "a"), module(folder.path(), "b"));
        let kept = Kept(Mutex::new(Vec::new()));
        load(&kept, &[&a, &b]);
        let file = b.join("schemas/note.json");
        let time = fs::metadata(&file).expect("file").modified().expect("time");
        // As long as before, and with the same time.
        fs::write(&file, r#"{"type":"obiect"}"#).expect("schema");
        fs::File::options()
            .write(true)
            .open(&file)
            .expect("file")
            .set_modified(time)
            .expect("time");
        let (outcomes, read) = load(&kept, &[&a, &b]);
        assert_eq!(read, 2);
        assert_eq!(outcomes[1].failures.len(), 1, "{outcomes:?}");
        let (outcomes, read) = load(&kept, &[&a, &b]);
        assert_eq!(
            (outcomes[1].failures.len(), read),
            (1, 0),
            "a failure is kept too"
        );
        for change in [
            |b: &Path| fs::write(b.join("new.md"), "new").expect("new file"),
            |b: &Path| fs::remove_file(b.join("schemas/note.json")).expect("removed file"),
            |b: &Path| fs::rename(b.join("schemas"), b.join("other")).expect("renamed folder"),
        ] {
            change(&b);
            assert_eq!(load(&kept, &[&a, &b]).1, 2);
        }
    }

    #[cfg(unix)]
    #[trace("FR-013-AC-35")]
    #[test]
    fn a_set_with_a_link_is_not_kept() {
        let folder = tempfile::tempdir().expect("folder");
        let a = module(folder.path(), "a");
        std::os::unix::fs::symlink(a.join("schemas"), a.join("linked")).expect("link");
        let kept = Kept(Mutex::new(Vec::new()));
        for _ in 0..2 {
            assert_eq!(load(&kept, &[&a]).1, 1);
        }
        assert!(kept.0.lock().expect("sets").is_empty());
    }
}
