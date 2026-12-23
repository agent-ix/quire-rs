//! The names that git tracks below a directory (FR-024-AC-18).
//!
//! An ignore rule is a rule for files that git does not track, so the walk has
//! to know which ones it does. Only the entry names and modes of the index are
//! read: versions 2 to 4, both object formats, and the shared part of a split
//! index.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

/// One index entry below the directory that was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tracked {
    /// Relative to that directory.
    pub(crate) path: PathBuf,
    pub(crate) kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Link,
    /// A directory with an index of its own.
    Submodule,
    /// A directory of a sparse index: none of it is in the work tree.
    Absent,
}

impl Kind {
    fn of_mode(mode: u32) -> Option<Self> {
        match mode & 0o170_000 {
            0o100_000 => Some(Self::File),
            0o120_000 => Some(Self::Link),
            0o160_000 => Some(Self::Submodule),
            0o040_000 => Some(Self::Absent),
            _ => None,
        }
    }
}

/// What git tracks below `root`: nothing outside a work tree or before the
/// first `git add`. The error says why the index could not be read.
#[implements("FR-024-AC-18")]
pub(crate) fn tracked_below(root: &Path) -> Result<Vec<Tracked>, String> {
    let named = |what: &str, error: &dyn std::fmt::Display| format!("{what}: {error}");
    let root = std::fs::canonicalize(root).map_err(|e| named("the directory", &e))?;
    let Some(tree) = root.ancestors().find(|dir| dir.join(".git").exists()) else {
        return Ok(Vec::new());
    };
    let git_dir = git_dir(tree).map_err(|e| named("the .git entry", &e))?;
    let bytes = match std::fs::read(git_dir.join("index")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(named("the git index", &error)),
    };
    let malformed = || "the git index: its format is not known".to_string();
    let index = Index::parse(&bytes).ok_or_else(malformed)?;
    let mut entries = index.entries;
    if let Some(shared) = index.shared {
        let bytes = std::fs::read(git_dir.join(format!("sharedindex.{shared}")))
            .map_err(|e| named("the shared git index", &e))?;
        entries.extend(Index::parse(&bytes).ok_or_else(malformed)?.entries);
    }
    let below = root.strip_prefix(tree).unwrap_or(Path::new(""));
    Ok(entries
        .into_iter()
        .filter_map(|(kind, name)| {
            let path = path_of(name)?.strip_prefix(below).ok()?.to_path_buf();
            Some(Tracked { path, kind })
        })
        .collect())
}

/// The git directory of the work tree at `tree`. A linked work tree and a
/// submodule have a `.git` file that names it.
fn git_dir(tree: &Path) -> std::io::Result<PathBuf> {
    let entry = tree.join(".git");
    if entry.is_dir() {
        return Ok(entry);
    }
    let text = std::fs::read_to_string(&entry)?;
    let named = text.strip_prefix("gitdir:").map(str::trim);
    let named = named.ok_or_else(|| std::io::Error::other("it names no git directory"))?;
    Ok(tree.join(named))
}

#[cfg(unix)]
fn path_of(name: Vec<u8>) -> Option<PathBuf> {
    Some(<OsString as std::os::unix::ffi::OsStringExt>::from_vec(name).into())
}

#[cfg(not(unix))]
fn path_of(name: Vec<u8>) -> Option<PathBuf> {
    Some(OsString::from(String::from_utf8(name).ok()?).into())
}

struct Index {
    entries: Vec<(Kind, Vec<u8>)>,
    /// The id of the shared index that a split index adds to.
    shared: Option<String>,
}

impl Index {
    /// The index does not say how long its object ids are. With the other length
    /// the name of an entry does not have the length that its flags state.
    fn parse(bytes: &[u8]) -> Option<Self> {
        [20, 32]
            .into_iter()
            .find_map(|id_length| Self::parse_with(bytes, id_length))
    }

    fn parse_with(bytes: &[u8], id_length: usize) -> Option<Self> {
        let body = bytes.get(..bytes.len().checked_sub(id_length)?)?;
        let version = number(body, 4)?;
        if !body.starts_with(b"DIRC") || !(2..=4).contains(&version) {
            return None;
        }
        let mut entries: Vec<(Kind, Vec<u8>)> = Vec::new();
        let mut name: Vec<u8> = Vec::new();
        let mut at = 12;
        for _ in 0..number(body, 8)? {
            let kind = Kind::of_mode(number(body, at + 24)?)?;
            let flags = at + 40 + id_length;
            let flag = u16::from_be_bytes(body.get(flags..flags + 2)?.try_into().ok()?);
            let extended = flag & 0x4000 != 0;
            let mut start = flags + if extended { 4 } else { 2 };
            if version == 4 {
                let dropped = offset(body, &mut start)?;
                name.truncate(name.len().checked_sub(dropped)?);
            } else {
                name.clear();
            }
            let length = body.get(start..)?.iter().position(|byte| *byte == 0)?;
            name.extend(&body[start..start + length]);
            if usize::from(flag & 0x0fff) != name.len().min(0x0fff) {
                return None;
            }
            at = if version == 4 {
                start + length + 1
            } else {
                // Padded with one to eight NULs to a multiple of eight.
                at + (start + length - at + 8) / 8 * 8
            };
            // A split index leaves out a name that the shared one has.
            if !name.is_empty() {
                entries.push((kind, name.clone()));
            }
        }
        let mut shared = None;
        while at < body.len() {
            let size = usize::try_from(number(body, at + 4)?).ok()?;
            let data = body.get(at + 8..(at + 8).checked_add(size)?)?;
            if body[at..].starts_with(b"link") {
                let id = data.get(..id_length)?;
                shared = id
                    .iter()
                    .any(|byte| *byte != 0)
                    .then(|| id.iter().map(|byte| format!("{byte:02x}")).collect());
            }
            at += 8 + size;
        }
        (at == body.len()).then_some(Self { entries, shared })
    }
}

/// The big-endian number at `at`.
fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// The variable-length number of git's pack offsets.
fn offset(bytes: &[u8], at: &mut usize) -> Option<usize> {
    let mut value = 0usize;
    loop {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value = value.checked_mul(0x80)? | usize::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some(value);
        }
        value = value.checked_add(1)?;
    }
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::{offset, Index, Kind};

    const FILE: u32 = 0o100_644;
    const SUBMODULE: u32 = 0o160_000;

    /// An index as git writes it. A name given with a number is written as
    /// version 4 does: drop that many bytes of the last name, then add these.
    fn index(version: u32, id_length: usize, entries: &[(u32, &str, u8, &str)]) -> Vec<u8> {
        let mut out = b"DIRC".to_vec();
        out.extend(version.to_be_bytes());
        out.extend(u32::try_from(entries.len()).expect("count").to_be_bytes());
        for (mode, name, dropped, added) in entries {
            let start = out.len();
            out.extend([1; 24]);
            out.extend(mode.to_be_bytes());
            out.extend([1; 12]);
            // The bytes of an object id can look like anything, a NUL included.
            out.extend((0..id_length).map(|at| u8::try_from(at * 7 % 5).expect("byte")));
            let extended = version > 2;
            let length = u16::try_from(name.len().min(0xfff)).expect("length");
            out.extend((length | if extended { 0x4000 } else { 0 }).to_be_bytes());
            if extended {
                out.extend([0; 2]);
            }
            if version == 4 {
                out.push(*dropped);
                out.extend(added.bytes());
                out.push(0);
            } else {
                out.extend(name.bytes());
                out.push(0);
                while (out.len() - start) % 8 != 0 {
                    out.push(0);
                }
            }
        }
        out
    }

    fn close(mut bytes: Vec<u8>, id_length: usize) -> Vec<u8> {
        bytes.extend(vec![9; id_length]);
        bytes
    }

    #[trace("FR-024-AC-18")]
    #[test]
    fn every_format_of_the_index_gives_its_names() {
        let long = "d/".repeat(2500) + "x.md";
        let entries = [
            (FILE, "a", 0, "a"),
            (FILE, "spec/FR-1.md", 1, "spec/FR-1.md"),
            (SUBMODULE, "spec/FR-22", 4, "22"),
            (FILE, "", 10, ""),
            (FILE, long.as_str(), 0, long.as_str()),
        ];
        for version in 2..=4 {
            for id_length in [20, 32] {
                let bytes = close(index(version, id_length, &entries), id_length);
                let read = Index::parse(&bytes).expect("an index");
                let names: Vec<_> = read.entries.iter().map(|(_, name)| name.clone()).collect();
                let named = ["a", "spec/FR-1.md", "spec/FR-22", long.as_str()];
                assert_eq!(names, named.map(|name| name.as_bytes().to_vec()));
                let kinds = read.entries.iter().map(|(kind, _)| *kind);
                let file = Kind::File;
                assert!(kinds.eq([file, file, Kind::Submodule, file]));
                assert_eq!(read.shared, None);
            }
        }
    }

    #[trace("FR-024-AC-18")]
    #[test]
    fn a_split_index_names_the_shared_one() {
        let with_link = |id: u8| {
            let mut bytes = index(2, 20, &[(FILE, "a", 0, "")]);
            bytes.extend(b"TREE\0\0\0\x03abc");
            bytes.extend(b"link\0\0\0\x16");
            bytes.extend([id; 20]);
            bytes.extend([0; 2]);
            Index::parse(&close(bytes, 20)).expect("an index").shared
        };
        assert_eq!(with_link(0xab), Some("ab".repeat(20)));
        assert_eq!(with_link(0), None);
    }

    #[trace("FR-024-AC-18")]
    #[test]
    fn a_file_that_is_no_index_is_refused_at_every_length() {
        let whole = close(index(3, 20, &[(FILE, "spec/FR-1.md", 0, "")]), 20);
        assert!(Index::parse(&whole).is_some());
        for length in 0..whole.len() {
            assert!(Index::parse(&whole[..length]).is_none(), "{length} bytes");
        }
        let mut other = whole.clone();
        other[7] = 5;
        assert!(Index::parse(&other).is_none(), "version 5");
        let mut kind = whole.clone();
        kind[12 + 26] = 0;
        assert!(Index::parse(&kind).is_none(), "an entry of no kind");
        let mut count = whole;
        count[8..12].copy_from_slice(&[0xff; 4]);
        assert!(Index::parse(&count).is_none(), "more entries than bytes");
    }

    #[trace("FR-024-AC-18")]
    #[test]
    fn an_offset_is_read_as_git_writes_it() {
        for (bytes, value) in [
            (&[0x00][..], 0),
            (&[0x7f], 127),
            (&[0x80, 0x00], 128),
            (&[0x80, 0x7f], 255),
            (&[0x81, 0x00], 256),
            (&[0x80, 0x80, 0x00], 16_512),
        ] {
            let mut at = 0;
            assert_eq!(offset(bytes, &mut at), Some(value));
            assert_eq!(at, bytes.len());
        }
        assert_eq!(offset(&[0x80], &mut 0), None);
        assert_eq!(offset(&[0xff; 20], &mut 0), None);
    }
}
