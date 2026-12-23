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
    /// A sparse checkout leaves it out of the work tree.
    pub(crate) sparse: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Link,
    /// A directory with an index of its own.
    Submodule,
    /// A directory that a sparse index lists as a whole, without its files.
    Directory,
}

impl Kind {
    fn of_mode(mode: u32) -> Option<Self> {
        match mode & 0o170_000 {
            0o100_000 => Some(Self::File),
            0o120_000 => Some(Self::Link),
            0o160_000 => Some(Self::Submodule),
            0o040_000 => Some(Self::Directory),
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
    let holds_git = |dir: &&Path| dir.join(".git").symlink_metadata().is_ok();
    let Some(tree) = root.ancestors().find(holds_git) else {
        return Ok(Vec::new());
    };
    let git_dir = git_dir(tree).map_err(|e| named("the .git entry", &e))?;
    let bytes = match std::fs::read(git_dir.join("index")) {
        Ok(bytes) => bytes,
        // Nothing was added yet. A git directory that is not there says nothing.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && git_dir.is_dir() => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(named("the git index", &error)),
    };
    let malformed = || "the git index: its format is not known".to_string();
    let mut index = Index::parse(&bytes).ok_or_else(malformed)?;
    if let Some(link) = index.link.take() {
        let bytes = std::fs::read(git_dir.join(format!("sharedindex.{}", link.shared)))
            .map_err(|e| named("the shared git index", &e))?;
        let shared = Index::parse(&bytes).ok_or_else(malformed)?;
        index = index.over(shared, &link.bitmaps).ok_or_else(malformed)?;
    }
    if index.entries.iter().any(|entry| entry.name.is_empty()) {
        return Err(malformed());
    }
    let below = root.strip_prefix(tree).unwrap_or(Path::new(""));
    Ok(index
        .entries
        .into_iter()
        .filter_map(|Entry { kind, sparse, name }| {
            let name = path_of(name)?;
            let path = if kind == Kind::Directory && below.starts_with(&name) {
                PathBuf::new()
            } else {
                name.strip_prefix(below).ok()?.to_path_buf()
            };
            Some(Tracked { path, kind, sparse })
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    kind: Kind,
    sparse: bool,
    /// Empty in a split index for an entry that replaces a shared one.
    name: Vec<u8>,
}

struct Index {
    entries: Vec<Entry>,
    /// What a split index adds to.
    link: Option<Link>,
}

struct Link {
    /// The id of the shared index.
    shared: String,
    /// Which of its entries are deleted, and which are replaced.
    bitmaps: Vec<u8>,
}

impl Index {
    /// The whole index of which `self` is the split part. Its first entries take
    /// the places of the replaced ones, in order and without a name.
    fn over(self, shared: Self, bitmaps: &[u8]) -> Option<Self> {
        let mut base = shared.entries;
        let mut own = self.entries.into_iter();
        let mut deleted = Vec::new();
        if !bitmaps.is_empty() {
            let mut at = 0;
            deleted = set_bits(bitmaps, &mut at, base.len())?;
            for position in set_bits(bitmaps, &mut at, base.len())? {
                let new = own.next().filter(|entry| entry.name.is_empty())?;
                let old = base.get_mut(position)?;
                (old.kind, old.sparse) = (new.kind, new.sparse);
            }
        }
        let mut position = 0;
        base.retain(|_| {
            position += 1;
            deleted.binary_search(&(position - 1)).is_err()
        });
        base.extend(own);
        Some(Self {
            entries: base,
            link: None,
        })
    }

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
        let mut entries: Vec<Entry> = Vec::new();
        let mut name: Vec<u8> = Vec::new();
        let mut at = 12;
        for _ in 0..number(body, 8)? {
            let kind = Kind::of_mode(number(body, at + 24)?)?;
            let flags = at + 40 + id_length;
            let flag = u16::from_be_bytes(body.get(flags..flags + 2)?.try_into().ok()?);
            let extended = flag & 0x4000 != 0;
            let mut start = flags + 2;
            let mut sparse = false;
            if extended {
                // Its second bit is git's "skip-worktree".
                sparse = body.get(start)? & 0x40 != 0;
                start += 2;
            }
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
            entries.push(Entry {
                kind,
                sparse,
                name: name.clone(),
            });
        }
        let mut link = None;
        while at < body.len() {
            let size = usize::try_from(number(body, at + 4)?).ok()?;
            let data = body.get(at + 8..(at + 8).checked_add(size)?)?;
            if body[at..].starts_with(b"link") {
                let (id, bitmaps) = data.split_at_checked(id_length)?;
                link = id.iter().any(|byte| *byte != 0).then(|| Link {
                    shared: id.iter().map(|byte| format!("{byte:02x}")).collect(),
                    bitmaps: bitmaps.to_vec(),
                });
            }
            at += 8 + size;
        }
        (at == body.len()).then_some(Self { entries, link })
    }
}

/// The big-endian number at `at`.
fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// The positions of the bits that are set in the EWAH bitmap at `at`, in order.
/// The bitmap is a sequence of 64-bit words: a marker word that says how many
/// words are all zeros or all ones and how many follow as they are, then those.
/// `None` when a bit at or after `limit` is set.
fn set_bits(bytes: &[u8], at: &mut usize, limit: usize) -> Option<Vec<usize>> {
    let words = usize::try_from(number(bytes, *at + 4)?).ok()?;
    let start = *at + 8;
    let end = start.checked_add(words.checked_mul(8)?)?;
    let mut words = bytes.get(start..end)?.chunks_exact(8).map(|word| {
        word.iter()
            .fold(0u64, |value, byte| (value << 8) | u64::from(*byte))
    });
    let mut out = Vec::new();
    let mut position = 0usize;
    while let Some(marker) = words.next() {
        let run = usize::try_from((marker >> 1) & 0xffff_ffff).ok()?;
        let run_end = position.checked_add(run.checked_mul(64)?)?;
        if marker & 1 == 1 {
            if run_end > limit.next_multiple_of(64) {
                return None;
            }
            out.extend(position..run_end);
        }
        position = run_end;
        for _ in 0..marker >> 33 {
            let word = words.next()?;
            out.extend(
                (0..64)
                    .filter(|bit| (word >> bit) & 1 == 1)
                    .map(|bit| position + bit),
            );
            position = position.checked_add(64)?;
        }
    }
    // The bitmap ends with the position of its last marker word.
    *at = end.checked_add(4).filter(|end| *end <= bytes.len())?;
    out.last().is_none_or(|last| *last < limit).then_some(out)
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

    use super::{offset, set_bits, Entry, Index, Kind};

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
            (FILE, long.as_str(), 10, long.as_str()),
        ];
        for version in 2..=4 {
            for id_length in [20, 32] {
                let bytes = close(index(version, id_length, &entries), id_length);
                let read = Index::parse(&bytes).expect("an index");
                let names: Vec<_> = read.entries.iter().map(|e| e.name.clone()).collect();
                let named = ["a", "spec/FR-1.md", "spec/FR-22", long.as_str()];
                assert_eq!(names, named.map(|name| name.as_bytes().to_vec()));
                let kinds = read.entries.iter().map(|entry| entry.kind);
                let file = Kind::File;
                assert!(kinds.eq([file, file, Kind::Submodule, file]));
                assert!(read.link.is_none());
                assert!(read.entries.iter().all(|entry| !entry.sparse));
            }
        }
    }

    /// A bitmap as git writes it: the words, each marker word as its bit, the
    /// length of its run and the count of the words after it.
    fn bitmap(words: &[u64]) -> Vec<u8> {
        let mut out = 640u32.to_be_bytes().to_vec();
        out.extend(u32::try_from(words.len()).expect("count").to_be_bytes());
        out.extend(words.iter().flat_map(|word| word.to_be_bytes()));
        out.extend([0; 4]);
        out
    }

    fn marker(bit: u64, run: u64, literals: u64) -> u64 {
        bit | (run << 1) | (literals << 33)
    }

    #[trace("FR-024-AC-18")]
    #[test]
    fn a_split_index_names_the_shared_one() {
        let with_link = |id: u8| {
            let mut bytes = index(2, 20, &[(FILE, "a", 0, "")]);
            bytes.extend(b"TREE\0\0\0\x03abc");
            bytes.extend(b"link\0\0\0\x16");
            bytes.extend([id; 20]);
            bytes.extend([7; 2]);
            Index::parse(&close(bytes, 20)).expect("an index").link
        };
        let link = with_link(0xab).expect("a link");
        assert_eq!((link.shared, link.bitmaps), ("ab".repeat(20), vec![7, 7]));
        assert!(with_link(0).is_none());
    }

    #[trace("FR-024-AC-18", "FR-024-AC-21")]
    #[test]
    fn a_split_index_deletes_and_replaces_shared_entries() {
        let entry = |kind, sparse, name: &str| Entry {
            kind,
            sparse,
            name: name.into(),
        };
        let index = |entries: &[Entry]| Index {
            entries: entries.to_vec(),
            link: None,
        };
        let file = |name: &str| entry(Kind::File, false, name);
        let shared = [file("a"), file("b"), file("c"), file("d")];
        let own = [entry(Kind::Link, true, ""), file("e")];
        let over = |own: &[Entry], deleted: &[u64], replaced: &[u64]| {
            let bitmaps = [bitmap(deleted), bitmap(replaced)].concat();
            let whole = index(own).over(index(&shared), &bitmaps)?;
            Some(whole.entries)
        };
        let literal = |word: u64| [marker(0, 0, 1), word];
        assert_eq!(
            over(&own, &literal(0b0101), &literal(0b1000)).expect("an index"),
            [file("b"), entry(Kind::Link, true, "d"), file("e")]
        );
        let none = [marker(0, 1, 0)];
        assert_eq!(over(&own[1..], &none, &none).expect("an index").len(), 5);
        let without = index(&own[1..]).over(index(&shared), &[]);
        assert_eq!(without.expect("an index").entries.len(), 5);
        // More replaced entries than the split part has, a name on a
        // replacement, and a position after the last shared entry.
        assert_eq!(over(&own[..1], &none, &literal(0b11)), None);
        assert_eq!(over(&own[1..], &none, &literal(0b1)), None);
        assert_eq!(over(&own, &literal(0b1_0000), &none), None);
    }

    #[trace("FR-024-AC-18")]
    #[test]
    fn a_bitmap_is_read_as_git_writes_it() {
        let words = [marker(0, 1, 2), 1, 1 << 63, marker(1, 1, 1), 0b10];
        let mut expected = vec![64, 191];
        expected.extend(192..256);
        expected.push(257);
        let bytes = [bitmap(&words), bitmap(&[])].concat();
        let mut at = 0;
        assert_eq!(set_bits(&bytes, &mut at, 258), Some(expected));
        assert_eq!(at, 8 + 5 * 8 + 4);
        assert_eq!(set_bits(&bytes, &mut at, 258), Some(vec![]));
        assert_eq!(at, bytes.len());
        assert_eq!(set_bits(&bytes, &mut 0, 257), None, "a bit too far");
        for length in 0..8 + 5 * 8 + 4 {
            assert_eq!(set_bits(&bytes[..length], &mut 0, 258), None, "{length}");
        }
        // A run of ones over the whole number range gives no list of that size.
        let long = bitmap(&[marker(1, 0xffff_ffff, 0)]);
        assert_eq!(set_bits(&long, &mut 0, 258), None);
        assert_eq!(set_bits(&bitmap(&[marker(0, 0, 1)]), &mut 0, 258), None);
    }

    #[trace("FR-024-AC-21")]
    #[test]
    fn an_entry_that_a_sparse_checkout_leaves_out_has_its_mark() {
        for version in [3, 4] {
            let entries = [(FILE, "a", 0, "a"), (0o040_000, "b/", 1, "b/")];
            let mut bytes = index(version, 20, &entries);
            // The extended flags stand after the 62 bytes of the fixed part.
            bytes[12 + 62] = 0x40;
            let read = Index::parse(&close(bytes, 20)).expect("an index").entries;
            let read: Vec<_> = read.iter().map(|e| (e.kind, e.sparse)).collect();
            assert_eq!(read, [(Kind::File, true), (Kind::Directory, false)]);
        }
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
