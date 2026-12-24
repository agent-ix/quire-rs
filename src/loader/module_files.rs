//! The files that a module names (FR-013 "Files that a module names").
//!
//! Every path that a manifest or a schema of a module names is read through
//! [`read_below`], which refuses one that ends outside the module root.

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
    let drive = matches!(reference.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let url = reference.split_once("://").is_some_and(|(scheme, _)| {
        scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    let rooted = reference.starts_with(['/', '\\']);
    let up = reference.split(['/', '\\']).any(|part| part == "..");
    if drive || url || rooted || up {
        return Err(ModuleFileError::Leaves {
            reference: reference.to_string(),
        });
    }
    Ok(())
}

/// Read the file that a manifest names relative to the module root.
pub(crate) fn read_module_file(root: &Path, reference: &str) -> Result<Vec<u8>, ModuleFileError> {
    check_relative(reference)?;
    read_below(root, Path::new(reference), reference)
}

/// Read the file at `path`, relative to the module root or absolute, when it
/// ends below that root after every link is followed. `reference` is what the
/// module wrote, and is what a refusal names.
#[implements("FR-013-AC-24", "FR-013-AC-28")]
pub(crate) fn read_below(
    root: &Path,
    path: &Path,
    reference: &str,
) -> Result<Vec<u8>, ModuleFileError> {
    let unreadable = |source| ModuleFileError::Unreadable {
        reference: reference.to_string(),
        source,
    };
    let root = root.canonicalize().map_err(unreadable)?;
    let end = follow_links(&root.join(path)).map_err(unreadable)?;
    let below = end
        .strip_prefix(&root)
        .map_err(|_| ModuleFileError::Leaves {
            reference: reference.to_string(),
        })?;
    read_file(&root, below).map_err(unreadable)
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

fn read_file(root: &Path, below: &Path) -> io::Result<Vec<u8>> {
    let mut file = open_below(root, below)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Open `below`, a path with no link in it, one part at a time and follow none,
/// so that a part that has since become a link is refused.
#[cfg(unix)]
fn open_below(root: &Path, below: &Path) -> io::Result<File> {
    use rustix::fs::{openat, Mode, OFlags, CWD};

    let read = OFlags::RDONLY | OFlags::CLOEXEC;
    let mut at = openat(CWD, root, read | OFlags::DIRECTORY, Mode::empty())?;
    let mut names = below.components().peekable();
    while let Some(name) = names.next() {
        // `NONBLOCK` so that a pipe in the module does not hold the load.
        let kind = if names.peek().is_some() {
            OFlags::DIRECTORY
        } else {
            OFlags::NONBLOCK
        };
        let flags = read | OFlags::NOFOLLOW | kind;
        at = openat(&at, name.as_os_str(), flags, Mode::empty())?;
    }
    Ok(File::from(at))
}

#[cfg(not(unix))]
fn open_below(root: &Path, below: &Path) -> io::Result<File> {
    File::open(root.join(below))
}
