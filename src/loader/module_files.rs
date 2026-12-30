//! The files that a module names (FR-013 "Files that a module names").
//!
//! Every path that a manifest or a schema of a module names is read through
//! [`read_below`], which refuses one that ends outside the module root. Only a
//! `frontmatter_schema_ref` can name a file of another module, and
//! [`read_schema_file`] then reads it below the root of that module.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;

/// The most links one path is followed through.
const MAX_LINKS: usize = 40;

/// Why a module file was not read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ModuleFileError {
    /// The reference is not a plain relative path, or ends outside the root.
    #[error("path '{reference}' leaves the module root")]
    Leaves { reference: String },
    /// The reference stays inside and could not be read.
    #[error("read {reference}: {source}")]
    Unreadable {
        reference: String,
        source: io::Error,
    },
}

impl ModuleFileError {
    /// Whether the reference stays inside the root and no file is there.
    pub(crate) fn is_missing(&self) -> bool {
        matches!(self, Self::Unreadable { source, .. } if source.kind() == io::ErrorKind::NotFound)
    }
}

/// Refuse a reference that any platform reads as absolute, as a URL or as
/// leading up.
pub(crate) fn check_relative(reference: &str) -> Result<(), ModuleFileError> {
    // A URL scheme (RFC 3986), which a drive letter also is.
    let scheme = reference.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    let rooted = reference.starts_with(['/', '\\']);
    let up = reference.split(['/', '\\']).any(|part| part == "..");
    if scheme || rooted || up {
        return Err(ModuleFileError::Leaves {
            reference: reference.to_string(),
        });
    }
    Ok(())
}

/// A file of a module.
pub(crate) struct ModuleFile {
    pub(crate) bytes: Vec<u8>,
    /// The path that the reference ends at, with every link followed.
    pub(crate) resolved: PathBuf,
}

/// Read the file that a manifest names relative to the module root.
pub(crate) fn read_module_file(root: &Path, reference: &str) -> Result<Vec<u8>, ModuleFileError> {
    open_module_file(root, reference).map(|file| file.bytes)
}

/// [`read_module_file`], with the path that the reference ends at.
pub(crate) fn open_module_file(
    root: &Path,
    reference: &str,
) -> Result<ModuleFile, ModuleFileError> {
    check_relative(reference)?;
    read_below(root, Path::new(reference), reference)
}

/// A frontmatter schema file, and the module that has it.
pub(crate) struct SchemaFile<'a> {
    pub(crate) bytes: Vec<u8>,
    /// The root of the module that has the file.
    pub(crate) root: &'a Path,
    /// The path of the file, relative to that root.
    pub(crate) path: String,
}

/// Read the file that a `frontmatter_schema_ref` of the module at the canonical
/// `root` names, in that module or in another one of `installed`, the canonical
/// roots of the modules of the load.
#[implements("FR-013-AC-32", "FR-013-AC-33")]
pub(crate) fn read_schema_file<'a>(
    root: &'a Path,
    installed: &'a [PathBuf],
    reference: &str,
) -> Result<SchemaFile<'a>, ModuleFileError> {
    let (root, path) = match in_other_module(root, installed, reference) {
        Some(found) => found,
        None => {
            check_relative(reference)?;
            (root, reference.to_string())
        }
    };
    let file = read_below(root, Path::new(&path), reference)?;
    Ok(SchemaFile {
        bytes: file.bytes,
        root,
        path,
    })
}

/// The other installed module that `reference` leads into from `root`, and the
/// path below its root. This looks only at which folder is which module: that
/// the path stays inside the module is for [`read_below`] to say.
#[implements("FR-013-AC-32", "FR-013-AC-33")]
fn in_other_module<'a>(
    root: &Path,
    installed: &'a [PathBuf],
    reference: &str,
) -> Option<(&'a Path, String)> {
    let parts: Vec<&str> = reference.split('/').collect();
    let up = parts.iter().take_while(|part| **part == "..").count();
    let (_, down) = parts.split_at(up);
    let plain = |part: &&str| !matches!(*part, "" | "." | "..") && !part.contains(['\\', ':']);
    if up == 0 || !down.iter().all(plain) {
        return None;
    }
    let start = root.ancestors().nth(up)?;
    // The last part is the file, so it is never the folder of a module.
    let (module, below) = (0..down.len()).find_map(|taken| {
        let (folders, below) = down.split_at(taken);
        let folder = folders
            .iter()
            .fold(start.to_path_buf(), |folder, name| folder.join(name))
            .canonicalize()
            .ok()?;
        let module = installed.iter().find(|module| **module == folder)?;
        Some((module.as_path(), below))
    })?;
    (module != root).then(|| (module, below.join("/")))
}

/// Read the file at `path`, relative to the module root or absolute, when it
/// ends below that root after every link is followed. `reference` is what the
/// module wrote, and is what a refusal names.
#[implements("FR-013-AC-24", "FR-013-AC-28")]
pub(crate) fn read_below(
    root: &Path,
    path: &Path,
    reference: &str,
) -> Result<ModuleFile, ModuleFileError> {
    let unreadable = |source| ModuleFileError::Unreadable {
        reference: reference.to_string(),
        source,
    };
    let root = root.canonicalize().map_err(unreadable)?;
    let end = follow_links(&root.join(path)).map_err(unreadable)?;
    // Both sides of the comparison must be written one way: on Windows the
    // canonical root is `\\?\C:\..` while a link's target is `C:\..`.
    let end = end.canonicalize().unwrap_or(end);
    let below = end
        .strip_prefix(&root)
        .map_err(|_| ModuleFileError::Leaves {
            reference: reference.to_string(),
        })?;
    let bytes = read_file(&root, below).map_err(unreadable)?;
    Ok(ModuleFile {
        bytes,
        resolved: end,
    })
}

/// The path that the absolute `path` ends at, with every link followed. A part
/// that is not a link, or that cannot be seen, is kept as written, so a path to
/// nothing is judged like any other.
#[implements("FR-013-AC-27")]
fn follow_links(path: &Path) -> io::Result<PathBuf> {
    let parts = |path: &Path| -> Vec<PathBuf> {
        let parts = path.components().rev();
        parts.map(|part| PathBuf::from(part.as_os_str())).collect()
    };
    let mut pending = parts(path);
    let mut resolved = PathBuf::new();
    let mut links = 0;
    while let Some(part) = pending.pop() {
        match part.components().next() {
            Some(Component::Prefix(_) | Component::RootDir) => resolved.push(&part),
            Some(Component::ParentDir) => {
                resolved.pop();
            }
            Some(Component::Normal(name)) => {
                resolved.push(name);
                let Ok(target) = std::fs::read_link(&resolved) else {
                    continue;
                };
                links += 1;
                if links > MAX_LINKS {
                    return Err(io::Error::other("too many levels of symbolic links"));
                }
                resolved.pop();
                pending.extend(parts(&target));
            }
            Some(Component::CurDir) | None => {}
        }
    }
    Ok(resolved)
}

/// The bytes of the regular file at `below`; anything else there is an error.
#[implements("FR-013-AC-31")]
pub(super) fn read_file(root: &Path, below: &Path) -> io::Result<Vec<u8>> {
    let mut file = open_below(root, below)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Open `below` through a handle on the root that no path leads out of, so that
/// a part which has become a link since the path was resolved cannot reach a
/// file outside.
#[cfg(any(unix, windows))]
#[implements("FR-013-AC-30")]
fn open_below(root: &Path, below: &Path) -> io::Result<File> {
    let root = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
    let mut options = cap_std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        // So that a pipe in the module does not hold the load.
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    Ok(root.open_with(below, &options)?.into_std())
}

/// A target that is neither has no file system of a module to confine.
#[cfg(not(any(unix, windows)))]
fn open_below(root: &Path, below: &Path) -> io::Result<File> {
    File::open(root.join(below))
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use ix_trace_rs::trace;

    use super::*;

    /// The state between the check of a path and its open: a directory on the
    /// path has become a link to one outside the root.
    #[trace("FR-013-AC-30")]
    #[test]
    fn a_directory_that_became_a_link_after_the_check_is_not_followed() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("mod");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(root.join("schemas")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(root.join("schemas/a.json"), "inside").unwrap();
        fs::write(outside.join("a.json"), "outside").unwrap();
        let root = root.canonicalize().unwrap();
        let below = Path::new("schemas/a.json");
        assert_eq!(read_file(&root, below).unwrap(), b"inside");

        fs::rename(root.join("schemas"), root.join("moved")).unwrap();
        for target in [Path::new("../outside"), outside.as_path()] {
            symlink(target, root.join("schemas")).unwrap();
            // The link leads to the file by path, and not through the root.
            assert_eq!(fs::read(root.join(below)).unwrap(), b"outside");
            let read = read_file(&root, below);
            assert!(read.is_err(), "{}: {read:?}", target.display());
            fs::remove_file(root.join("schemas")).unwrap();
        }
    }
}
