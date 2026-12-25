//! What the engine did not read: the one record that every result computed
//! over a corpus carries (FR-024-AC-13 to FR-024-AC-15), for documents and for
//! source files.
//!
//! The walk is tolerant: a file it cannot read becomes a [`Diagnostic`] and the
//! rest of the corpus still loads. A result computed over that corpus is then
//! smaller than the corpus on disk, and nothing in its numbers says so. This
//! module turns the walk's diagnostics into [`UnreadInput`] records and
//! decides which files are missing documents and which were never meant as
//! documents.

use std::collections::BTreeSet;
use std::path::Path;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::declared_tables::{relative_path, ExcludeSet};
use super::Spec;
use crate::diagnostic::Diagnostic;
use crate::Registry;

/// Why a document is missing from a corpus, or a source file from an
/// extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum UnreadReason {
    /// The file could not be read as UTF-8 text, or is a link that the walk
    /// does not follow.
    Unreadable,
    /// The directory could not be listed, so its documents are unknown.
    UnreadableDirectory,
    /// The source file could not be parsed.
    Unparseable,
    /// The source file is of a kind that extraction does not read, which is
    /// generated JavaScript.
    SourceKindNotRead,
    /// The file has a frontmatter block that cannot be read as one.
    MalformedFrontmatter,
    /// The file has no frontmatter block and states an artifact id that no
    /// document of the corpus has.
    NoFrontmatter,
    /// The document's `type` is not the name of a loaded archetype, so no
    /// declaration of a module selects the document.
    UnknownType,
    /// The document was read and its acceptance criteria were not: the
    /// declared section, table or id column is missing.
    CriteriaNotRead,
}

impl UnreadReason {
    /// The stable token, as it is serialized.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::UnreadableDirectory => "unreadable-directory",
            Self::Unparseable => "unparseable",
            Self::SourceKindNotRead => "source-kind-not-read",
            Self::MalformedFrontmatter => "malformed-frontmatter",
            Self::NoFrontmatter => "no-frontmatter",
            Self::UnknownType => "unknown-type",
            Self::CriteriaNotRead => "criteria-not-read",
        }
    }
}

/// One document or source file, or a directory of them, that a result does not
/// contain.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnreadInput {
    /// The file or directory, `/`-separated and relative to the root of its
    /// repository.
    pub path: String,
    /// The identity of the corpus member that holds it, when it declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// Why it was not read.
    pub reason: UnreadReason,
    /// The same, for a person.
    pub message: String,
}

/// A result was computed without documents or source files that were not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} input(s) were not read: {}", inputs.len(), listed(inputs))]
pub struct InputsUnread {
    /// The documents and then the source files, in report order.
    pub inputs: Vec<UnreadInput>,
}

fn listed(inputs: &[UnreadInput]) -> String {
    let entries: Vec<String> = inputs
        .iter()
        .map(|unread| format!("{} ({})", unread.path, unread.message))
        .collect();
    entries.join("; ")
}

/// Refuse a result with unread inputs. The reports offer this as
/// `require_all_read`.
#[implements("FR-024-AC-17")]
pub(crate) fn require_all_read(
    documents: &[UnreadInput],
    sources: &[UnreadInput],
) -> Result<(), InputsUnread> {
    let inputs = [documents, sources].concat();
    if inputs.is_empty() {
        Ok(())
    } else {
        Err(InputsUnread { inputs })
    }
}

/// One load diagnostic, read as an input that is missing from the corpus.
pub(crate) struct InputFault<'a> {
    pub(crate) path: &'a Path,
    pub(crate) reason: UnreadReason,
    pub(crate) message: String,
    /// The ids that a file without frontmatter states and no loaded document
    /// has; empty for every other input.
    stated_ids: &'a [String],
}

/// `None` for a diagnostic about a document that was read, and for a file that
/// states no id and so was never meant as a document.
#[implements("FR-024-AC-13", "FR-024-AC-14")]
pub(crate) fn unread_input(diagnostic: &Diagnostic) -> Option<InputFault<'_>> {
    let (path, reason, message, stated_ids): (_, _, _, &[String]) = match diagnostic {
        Diagnostic::DocumentUnreadable { path, reason } => {
            (path, UnreadReason::Unreadable, reason.clone(), &[])
        }
        Diagnostic::SearchPathMissing { path } => (
            path,
            UnreadReason::UnreadableDirectory,
            "the directory does not exist".to_string(),
            &[],
        ),
        Diagnostic::SearchPathNotADirectory { path } => (
            path,
            UnreadReason::UnreadableDirectory,
            "this is a file, not a directory".to_string(),
            &[],
        ),
        Diagnostic::SearchPathUnreadable { path, reason } => {
            (path, UnreadReason::UnreadableDirectory, reason.clone(), &[])
        }
        Diagnostic::DocumentWithoutFrontmatter {
            path,
            malformed: true,
            ..
        } => (
            path,
            UnreadReason::MalformedFrontmatter,
            "the frontmatter block is not a YAML mapping, is not closed, or does not begin on \
             the first line; the file was not loaded"
                .to_string(),
            &[],
        ),
        Diagnostic::DocumentWithoutFrontmatter {
            path, stated_ids, ..
        } => (
            path,
            UnreadReason::NoFrontmatter,
            states_unheld(stated_ids.first()?),
            stated_ids,
        ),
        _ => return None,
    };
    Some(InputFault {
        path,
        reason,
        message,
        stated_ids,
    })
}

fn states_unheld(id: &str) -> String {
    format!(
        "no frontmatter block, but the file states the id {id}, which no document that was read \
         has"
    )
}

impl Spec {
    /// Every document that a result computed over this corpus does not
    /// contain, ordered by member and path.
    ///
    /// `roots` holds the repository root of each member, in member order; the
    /// last one serves the members after it. With a `registry` the list also
    /// has the documents whose `type` names no loaded archetype, and leaves
    /// out what the model's `exclude` globs take from the corpus.
    #[implements("FR-024-AC-13", "FR-024-AC-14", "FR-024-AC-15")]
    pub fn unread_documents(
        &self,
        registry: Option<&Registry>,
        roots: &[&Path],
    ) -> Vec<UnreadInput> {
        let mut out = Vec::new();
        for member in 0..self.member_count() {
            let root = roots.get(member).or(roots.last());
            let root = root.copied().unwrap_or(Path::new(""));
            let unread = unread_in(&self.member_view(member), registry, root, Path::new(""));
            let repo = self.member_identity(member);
            out.extend(unread.into_iter().map(|entry| UnreadInput {
                repo: repo.map(str::to_string),
                ..entry
            }));
        }
        out
    }
}

/// What the corpus of one member does not contain, ordered by path. A path is
/// written as `prefix` and then what follows `root`, or as given where it does
/// not start with `root`.
#[implements("FR-024-AC-13", "FR-024-AC-14", "FR-024-AC-15")]
pub(crate) fn unread_in(
    view: &Spec,
    registry: Option<&Registry>,
    root: &Path,
    prefix: &Path,
) -> Vec<UnreadInput> {
    let written = |path: &Path| written_from(path, root, prefix);
    let mut unread = unread_inputs(view, registry, &written);
    if let Some(registry) = registry {
        unread.extend(unknown_types(view, registry, &written));
        if let Some(model) = registry.traceability() {
            let exclude = ExcludeSet::compile_validated(&model.exclude);
            unread.retain(|entry| !out_of_scope(&exclude, &entry.path, entry.reason));
        }
    }
    unread.sort();
    unread
}

fn written_from(path: &Path, root: &Path, prefix: &Path) -> String {
    let path = match path.strip_prefix(root) {
        Ok(rest) => prefix.join(rest),
        Err(_) => path.to_path_buf(),
    };
    // Joining the parts of an absolute path would double its first `/`.
    if path.is_absolute() {
        path.to_string_lossy().into_owned()
    } else {
        relative_path(Path::new(""), &path)
    }
}

/// The files of one member that lost a record and state no id: each one that
/// is blank, and each one of prose in a record folder. Paths are written as by
/// [`unread_in`].
///
/// `walked` is the walk root, `None` where no walked document says where it
/// is. Record folders are decided on the path below it.
#[implements("FR-103-AC-13")]
pub(crate) fn lost_records(
    view: &Spec,
    registry: &Registry,
    root: &Path,
    prefix: &Path,
    walked: Option<&Path>,
) -> Vec<String> {
    let in_spec = walked.is_some_and(is_named_spec);
    // With nothing loaded and no walk root, any `spec` directory may be the member's.
    let any_spec = walked.is_none() && view.documents().is_empty();
    let below = |path: &Path| {
        let below = path.strip_prefix(walked.unwrap_or(root)).unwrap_or(path);
        relative_path(Path::new(""), below)
    };
    let folders: BTreeSet<String> = view
        .documents()
        .iter()
        .filter(|document| {
            document
                .frontmatter()
                .and_then(|fields| fields.get("object").or_else(|| fields.get("type")))
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| registry.archetype(kind).is_some())
        })
        .map(|document| {
            let path = relative_path(Path::new(""), document.provenance_path());
            folder_of(&path).to_string()
        })
        .collect();
    let exclude = registry
        .traceability()
        .map(|model| ExcludeSet::compile_validated(&model.exclude));
    view.load_diagnostics()
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            Diagnostic::DocumentWithoutFrontmatter { path, blank, .. } => {
                let below = below(path);
                let path = written_from(path, root, prefix);
                let spec = in_spec
                    || path.starts_with("spec/")
                    || (any_spec && folder_of(&path).split('/').any(|name| name == "spec"));
                (*blank || is_lost_prose(&below, spec, &folders)).then_some(path)
            }
            _ => None,
        })
        .filter(|path| !exclude.as_ref().is_some_and(|globs| globs.matches(path)))
        .collect()
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Is the walk root `walked` a directory called `spec`, as given or as resolved?
fn is_named_spec(walked: &Path) -> bool {
    let named = |path: &Path| path.file_name().is_some_and(|name| name == "spec");
    named(walked) || walked.canonicalize().is_ok_and(|resolved| named(&resolved))
}

/// Is the file of prose at `path`, written from the walk root, in a record
/// folder, and not a `README.md`? `in_spec` says that it is in the member's
/// `spec`. The member root, the folder `""`, counts only for the files in it.
fn is_lost_prose(path: &str, in_spec: bool, folders: &BTreeSet<String>) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let folder = folder_of(path);
    !name.eq_ignore_ascii_case("README.md")
        && (in_spec
            || path.starts_with("spec/")
            || folders.contains(folder)
            || std::iter::successors(Some(folder), |below| Some(folder_of(below)))
                .take_while(|above| !above.is_empty())
                .any(|above| folders.contains(above)))
}

/// Do the globs take an entry that the walk did not read from the corpus? A
/// name without a dot is one of a directory too: a link to nothing does not say
/// what it was a link to.
#[implements("FR-024-AC-13")]
pub(crate) fn out_of_scope(exclude: &ExcludeSet, relative: &str, reason: UnreadReason) -> bool {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    if reason == UnreadReason::UnreadableDirectory || !name.contains('.') {
        exclude.matches_directory(relative, "~.md")
    } else {
        exclude.matches(relative)
    }
}

/// The files and directories that the load of `view` could not read.
#[implements("FR-024-AC-13", "FR-024-AC-14")]
fn unread_inputs(
    view: &Spec,
    registry: Option<&Registry>,
    written: &dyn Fn(&Path) -> String,
) -> Vec<UnreadInput> {
    let kinds = IdKinds::of(view, registry);
    view.load_diagnostics()
        .iter()
        .filter_map(unread_input)
        .filter_map(|mut input| {
            // A file that states ids is named by the first whose kind counts.
            if !input.stated_ids.is_empty() {
                let id = input.stated_ids.iter().find(|id| kinds.has(id))?;
                input.message = states_unheld(id);
            }
            Some(input)
        })
        .map(|input| {
            let path = written(input.path);
            UnreadInput {
                path: if path.is_empty() {
                    ".".to_string()
                } else {
                    path
                },
                repo: None,
                reason: input.reason,
                message: input.message,
            }
        })
        .collect()
}

/// The loaded documents whose `type` is not the exact name of a loaded
/// archetype although the document belongs to one: the name differs only in
/// letter case, or the id is one that an archetype's `id_pattern` produces.
/// Validation finds the archetype whatever the case is; trace targets and
/// relations select by the exact name and pass such a document over.
#[implements("FR-024-AC-15")]
fn unknown_types(
    view: &Spec,
    registry: &Registry,
    written: &dyn Fn(&Path) -> String,
) -> Vec<UnreadInput> {
    let mut out = Vec::new();
    for document in view.documents() {
        let stated = document.concept_type().unwrap_or_default();
        let of_type = registry.archetype(stated);
        if of_type.is_some_and(|archetype| archetype.name == stated) {
            continue;
        }
        let kind = id_kind(&document.id);
        let of_id = || {
            registry.active_archetypes().find(|archetype| {
                let pattern = archetype.carry_over.id_pattern.as_deref();
                kind.is_some() && pattern.and_then(pattern_kind) == kind
            })
        };
        let Some(expected) = of_type.or_else(of_id) else {
            continue;
        };
        out.push(UnreadInput {
            path: written(&document.path),
            repo: None,
            reason: UnreadReason::UnknownType,
            message: format!(
                "the document {} has {}, which no declaration selects; it looks like a {}",
                document.id,
                if stated.is_empty() {
                    "no type".to_string()
                } else {
                    format!("the type `{stated}`")
                },
                expected.name
            ),
        });
    }
    out
}

/// The part of an id before its final number: `FR` for `FR-002`.
fn id_kind(id: &str) -> Option<&str> {
    let (kind, number) = id.rsplit_once('-')?;
    (!kind.is_empty() && is_number(number)).then_some(kind)
}

/// The kind that a manifest `id_pattern` such as `FR-{next:03d}` produces.
fn pattern_kind(pattern: &str) -> Option<&str> {
    let (kind, _) = pattern.split_once("-{next")?;
    (!kind.is_empty() && !kind.contains('{')).then_some(kind)
}

fn is_number(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
}

/// The kinds of id under which a standard is named.
const STANDARD_KINDS: [&str; 5] = ["IEC", "IEEE", "ISO", "ISO-IEC", "RFC"];

/// The kinds of artifact id that a corpus uses, from its modules and its loaded
/// documents. Where it uses some, an id of another kind (`ISO-9001`,
/// `RFC-2119`) in a file without frontmatter is only a name.
struct IdKinds<'a> {
    used: BTreeSet<&'a str>,
    /// A document was loaded.
    loaded: bool,
}

impl<'a> IdKinds<'a> {
    fn of(view: &'a Spec, registry: Option<&'a Registry>) -> Self {
        let mut kinds: BTreeSet<&str> = registry
            .into_iter()
            .flat_map(Registry::active_archetypes)
            .filter_map(|archetype| pattern_kind(archetype.carry_over.id_pattern.as_deref()?))
            .collect();
        let mut loaded = false;
        for document in view.documents() {
            loaded = true;
            kinds.extend(id_kind(&document.id));
        }
        Self {
            used: kinds,
            loaded,
        }
    }

    fn has(&self, id: &str) -> bool {
        let Some(kind) = id_kind(id) else {
            return false;
        };
        if !self.used.is_empty() {
            return self.used.contains(kind);
        }
        // `FR-2` and `StR-2` read as ids, `Step-2` as words. With nothing
        // loaded even a standard's name counts: the corpus is not empty.
        kind.ends_with(|c: char| c.is_ascii_uppercase())
            && !(self.loaded && STANDARD_KINDS.contains(&kind))
    }
}

/// An artifact id at the start of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatedId {
    /// The id of the artifact: `FR-002`.
    pub(crate) artifact: String,
    /// The whole id: longer for an element of the artifact, `FR-002-AC-1`.
    pub(crate) whole: String,
    /// The id stands in the first cell of a table row, not in the name or the
    /// first heading of the file.
    pub(crate) in_row: bool,
}

impl StatedId {
    fn is_element(&self) -> bool {
        self.whole != self.artifact
    }
}

/// The id at the start of `text`, after any punctuation such as a backtick.
pub(crate) fn leading_id(text: &str) -> Option<StatedId> {
    let text = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(text.len());
    let mut parts: Vec<&str> = text[..end].split('-').collect();
    if text[end..].starts_with(char::is_alphanumeric) {
        // The last part goes on with a letter outside ASCII: it is a word.
        parts.pop();
    }
    let is_kind = |part: &str| part.starts_with(|c: char| c.is_ascii_uppercase());
    let number = parts.iter().position(|part| is_number(part))?;
    if number == 0 || !parts[..number].iter().all(|part| is_kind(part)) {
        return None;
    }
    let elements = parts[number + 1..]
        .as_chunks::<2>()
        .0
        .iter()
        .take_while(|pair| is_kind(pair[0]) && is_number(pair[1]))
        .count();
    Some(StatedId {
        artifact: parts[..=number].join("-"),
        whole: parts[..=number + 2 * elements].join("-"),
        in_row: false,
    })
}

/// The ids that a markdown file claims for itself: the one its name begins
/// with, the one its first heading begins with, those of its `id:` lines, and
/// those that its table rows define. A row defines the id in its first cell
/// when that is an element of an artifact, or when another cell of the row
/// names such an element.
#[implements("FR-024-AC-14")]
pub(crate) fn stated_ids(path: &Path, text: &str) -> Vec<StatedId> {
    let stem = path.file_stem().and_then(|stem| stem.to_str());
    let heading = prose_lines(text).find(|line| line.starts_with('#'));
    let defines = |line: &&str| {
        row_id(line).is_some_and(|id| id.is_element()) || cells(line).any(names_element)
    };
    let key_lines = unfenced_lines(text).filter_map(|line| line.strip_prefix("id:"));
    stem.and_then(leading_id)
        .into_iter()
        .chain(heading.and_then(leading_id))
        .chain(key_lines.filter_map(leading_id))
        .chain(prose_lines(text).filter(defines).filter_map(row_id))
        .collect()
}

/// The ids in the first cells of the table rows of a document.
pub(crate) fn row_ids(text: &str) -> impl Iterator<Item = StatedId> + '_ {
    prose_lines(text).filter_map(row_id)
}

/// The lines outside fenced code blocks.
fn unfenced_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut fenced = false;
    text.lines().filter(move |line| {
        let line = line.trim_start();
        let fence = line.starts_with("```") || line.starts_with("~~~");
        fenced ^= fence;
        !fence && !fenced
    })
}

/// The same without their indentation.
fn prose_lines(text: &str) -> impl Iterator<Item = &str> {
    unfenced_lines(text).map(str::trim)
}

/// The cells of a table row; nothing for any other line.
fn cells(line: &str) -> impl Iterator<Item = &str> {
    line.strip_prefix('|')
        .into_iter()
        .flat_map(|row| row.split('|'))
}

fn row_id(line: &str) -> Option<StatedId> {
    let id = leading_id(cells(line).next()?)?;
    Some(StatedId { in_row: true, ..id })
}

fn names_element(cell: &str) -> bool {
    cell.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter_map(leading_id)
        .any(|id| id.is_element())
}

/// Does a text without a readable frontmatter block show that its author meant
/// one? Nothing but blank lines and HTML comments may stand above it.
#[implements("FR-024-AC-13")]
pub(crate) fn opens_frontmatter(text: &str) -> bool {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    let mut rest = text.trim_start_matches(blank);
    while let Some(comment) = rest.strip_prefix("<!--") {
        let Some((_, after)) = comment.split_once("-->") else {
            return false;
        };
        rest = after.trim_start_matches(blank);
    }
    let is_fence = |line: &str| line.trim_end() == "---";
    let is_filler = |line: &str| line.trim().is_empty() || line.starts_with('#');
    let is_record_key = |line: &str| key_of(line).is_some_and(|key| RECORD_KEYS.contains(&key));
    let mut lines = rest.split("\r\n").flat_map(|part| part.split(['\n', '\r']));
    let Some(first) = lines.next() else {
        return false;
    };
    if is_fence(first) {
        let mut lines = lines.peekable();
        // Below a blank line or a comment, `Note: see below` is prose.
        return lines.peek().is_some_and(|line| key_of(line).is_some())
            || lines
                .find(|line| !is_filler(line))
                .is_some_and(is_record_key);
    }
    // The opening line is gone, the one that closes the block is there.
    is_record_key(first)
        && lines
            .find(|line| {
                let in_block = is_filler(line)
                    || line.starts_with([' ', '\t'])
                    || line.starts_with("- ")
                    || key_of(line).is_some();
                !in_block
            })
            .is_some_and(is_fence)
}

/// The keys that tell the start of a record from prose with a colon.
const RECORD_KEYS: [&str; 4] = ["id", "type", "object", "relationships"];

/// The key of a YAML `key: value` line that is not indented.
fn key_of(line: &str) -> Option<&str> {
    let (key, value) = line.split_once(':')?;
    let is_key = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    (!key.is_empty()
        && key.bytes().all(is_key)
        && (value.is_empty() || value.starts_with(char::is_whitespace)))
    .then_some(key)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ix_trace_rs::trace;

    use super::{
        id_kind, leading_id, opens_frontmatter, out_of_scope, pattern_kind, row_ids, stated_ids,
        ExcludeSet, IdKinds, UnreadReason,
    };

    #[trace("FR-024-AC-14")]
    #[test]
    fn an_id_is_read_from_the_start_of_a_text() {
        for (text, artifact, whole) in [
            ("FR-002", "FR-002", "FR-002"),
            ("FR-002-login-page", "FR-002", "FR-002"),
            ("FR-002-caf\u{e9}", "FR-002", "FR-002"),
            ("# `FR-002`: Login", "FR-002", "FR-002"),
            ("[StR-12](x.md)", "StR-12", "StR-12"),
            ("FR-AUTH-002 x", "FR-AUTH-002", "FR-AUTH-002"),
            ("FR-002-AC-1", "FR-002", "FR-002-AC-1"),
            ("FR-002-AC-1-VC-2.", "FR-002", "FR-002-AC-1-VC-2"),
            ("FR-002-AC", "FR-002", "FR-002"),
            ("FR-002-AC-x", "FR-002", "FR-002"),
        ] {
            let id = leading_id(text).unwrap_or_else(|| panic!("no id in {text}"));
            assert_eq!((id.artifact.as_str(), id.whole.as_str()), (artifact, whole));
        }
        for text in [
            "",
            "FR",
            "FR-",
            "FR-x",
            "2-3",
            "fr-002",
            "FR-002x",
            "FR-002\u{e9}",
            "the FR-002",
            "a-FR-2",
            "FR--2",
        ] {
            assert_eq!(leading_id(text), None, "{text}");
        }
    }

    #[trace("FR-024-AC-14")]
    #[test]
    fn a_file_states_ids_by_name_first_heading_and_defining_rows() {
        let of = |path: &str, text: &str| -> Vec<String> {
            let ids = stated_ids(Path::new(path), text);
            ids.into_iter().map(|id| id.whole).collect()
        };
        assert_eq!(of("spec/FR-1-x.md", "text"), ["FR-1"]);
        assert_eq!(of("a.md", "# FR-2: x\n## FR-3\n# FR-4\n"), ["FR-2"]);
        assert_eq!(of("a.md", "# x\n# FR-2\n"), [""; 0]);
        assert_eq!(of("a.md", "  | FR-2-AC-1 | x |\n"), ["FR-2-AC-1"]);
        assert_eq!(of("a.md", "| TC-1 | see (FR-2-AC-1) |\n"), ["TC-1"]);
        assert_eq!(of("a.md", "| FR-2 | see FR-3 |\n"), [""; 0]);
        assert_eq!(of("a.md", "| x | FR-2-AC-1 |\nFR-2-AC-1 |\n"), [""; 0]);
        assert_eq!(of("a.md", "```\n# FR-2\n```\n# FR-3\n"), ["FR-3"]);
        assert_eq!(of("a.md", "~~~\n| FR-2-AC-1 |\n~~~\n"), [""; 0]);
        assert_eq!(of("a.md", "id: FR-2\ntype: FR\n# Login\n"), ["FR-2"]);
        assert_eq!(of("a.md", "# Login\nid: \"FR-2\" # two\n"), ["FR-2"]);
        assert_eq!(of("a.md", "```\nid: FR-2\n```\n"), [""; 0]);
        assert_eq!(of("a.md", "  id: FR-2\nThe id: FR-3\n"), [""; 0]);
        let rows: Vec<String> = row_ids("| FR-2 | x |\n|--|--|\n| x |\n")
            .map(|id| id.whole)
            .collect();
        assert_eq!(rows, ["FR-2"]);
    }

    #[trace("FR-024-AC-14", "FR-024-AC-15")]
    #[test]
    fn the_kind_of_an_id_is_what_stands_before_the_number() {
        assert_eq!(id_kind("FR-002"), Some("FR"));
        assert_eq!(id_kind("FR-AUTH-002"), Some("FR-AUTH"));
        for id in ["", "FR", "FR-", "-2", "FR-x2", "FR-2x"] {
            assert_eq!(id_kind(id), None, "{id}");
        }
        assert_eq!(pattern_kind("FR-{next:03d}"), Some("FR"));
        for pattern in ["", "FR", "-{next}", "{id}-{next}", "{next:03d}"] {
            assert_eq!(pattern_kind(pattern), None, "{pattern}");
        }
        // The corpus uses no kind at all: the shape decides, and once a
        // document was loaded the name of a standard is left out.
        for loaded in [false, true] {
            let any = IdKinds {
                used: Default::default(),
                loaded,
            };
            assert!(any.has("StR-2"));
            assert!(any.has("SENSOR-1"));
            assert!(!any.has("Step-2"));
            assert!(!any.has("FR"));
            for standard in [
                "IEC-62443",
                "IEEE-754",
                "ISO-9001",
                "ISO-IEC-27001",
                "RFC-2119",
            ] {
                assert_eq!(any.has(standard), !loaded, "{standard}");
            }
        }
    }

    #[trace("FR-024-AC-13")]
    #[test]
    fn a_directory_is_out_of_scope_when_everything_below_it_is() {
        let of = |glob: &str, path: &str, reason| {
            let exclude = ExcludeSet::compile(&[glob.to_string()]).expect("a glob");
            out_of_scope(&exclude, path, reason)
        };
        let directory = UnreadReason::UnreadableDirectory;
        for glob in [
            "spec/vendor/**",
            "spec/vendor/**/*",
            "spec/vendor/**/*.md",
            "spec/{vendor,more}/**",
            "spec/vendor",
            "**",
        ] {
            assert!(of(glob, "spec/vendor", directory), "{glob}");
            // A link to nothing.
            assert!(of(glob, "spec/vendor", UnreadReason::Unreadable), "{glob}");
        }
        assert!(of("spec/v1.2/**", "spec/v1.2", directory));
        assert!(of("**/*.md", ".", directory));
        for glob in [
            "spec/vendor/a/**",
            "spec/vendor/RULE-*.md",
            "spec/vendor/**/*.txt",
            "spec/vendo/**",
            "vendor/**",
        ] {
            assert!(!of(glob, "spec/vendor", directory), "{glob}");
        }
        // Every directory below `spec`, not a file or an ignore file in it.
        for name in ["spec/a.md", "spec/.gitignore"] {
            assert!(!of("spec/*/**", name, UnreadReason::Unreadable), "{name}");
        }
        assert!(of("spec/*.md", "spec/a.md", UnreadReason::Unreadable));
    }

    #[trace("FR-024-AC-13")]
    #[test]
    fn a_fence_directly_before_a_key_opens_frontmatter() {
        for text in [
            "---\nid: x",
            "---\r\nid: x\r\n",
            "---\rid: x",
            "--- \t\r\nid: x",
            "\n\n---\nid:\n",
            "\u{feff}\n---\nid: x",
            "  ---\nid: x",
            "<!-- a\n---\n b --> <!-- c -->\n---\nmy-key_1: x",
            "---\n\nid: x",
            "---\r\n\r\nid: x",
            "---\n# grant record\n\n# two\nrelationships:\n",
            "id: FR-002\ntype: FR\n---\n# Login\n",
            "\ntype: FR\r\nrelationships:\r\n  - target: x\r\n\r\n# more\r\n- y\r\n---\r\n",
        ] {
            assert!(opens_frontmatter(text), "{text:?}");
        }
        for text in [
            "",
            "---",
            "---\n",
            "---\n\n# Rules\n\nNote: see below",
            "---\n\n  id: x",
            "id: FR-002",
            "id: FR-002\ntype: FR\n",
            "id: FR-002\nSome text.\n---\n",
            "status: open\n---\n",
            "# Login\nid: FR-002\n---\n",
            "--- a\nid: x",
            "----\nid: x",
            "---\nSee the note: it is long",
            "---\n: x",
            "---\nhttp://example.org",
            "text\n---\nid: x",
            "<!-- a\n---\nid: x",
        ] {
            assert!(!opens_frontmatter(text), "{text:?}");
        }
    }
}
