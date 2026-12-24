//! What the `go` command makes of a Go file: its module, its build constraint and the
//! arguments that run one test (FR-099-AC-30, FR-099-AC-31).

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::tree::Tree;
use super::SourceSnapshot;
use crate::symbols::{is_ignored_go, Symbol, SymbolKind};

/// The most custom tags of one build constraint whose combinations are tried.
const MOST_TAGS: usize = 16;
/// The most parentheses and negations of a build constraint inside each other.
const DEEPEST_CONSTRAINT: usize = 64;
/// The language version of a module without a `go` line.
const OLDEST_MINOR: u32 = 16;

/// The modules of one revision, by folder.
pub(super) struct Modules<'a>(BTreeMap<&'a str, Module<'a>>);

/// One `go.mod` file.
pub(super) struct Module<'a> {
    /// Repo-relative folder, empty for the root.
    folder: &'a str,
    /// The import path of the folder.
    #[cfg_attr(not(feature = "go-symbols"), allow(dead_code))]
    import_path: &'a str,
    /// `N` of the `go 1.N` line.
    minor: u32,
}

impl<'a> Modules<'a> {
    #[implements("FR-099-AC-31", "FR-099-AC-32")]
    pub(super) fn new(snapshot: &'a SourceSnapshot) -> Self {
        let files = snapshot.files.iter();
        let modules = files.filter_map(|(path, text)| {
            let folder = folder_of(path);
            let is_module = path[folder.len()..].trim_start_matches('/') == "go.mod"
                // The `go` command does not look for modules there either.
                && !is_ignored_go(&format!("{folder}/x.go"));
            is_module.then(|| (folder, Module::new(folder, text)))
        });
        Self(modules.collect())
    }

    /// The module that holds the files of `folder`.
    pub(super) fn nearest(&self, folder: &str) -> Option<&Module<'a>> {
        let mut at = folder;
        loop {
            match self.0.get(at) {
                None if at.is_empty() => return None,
                None => at = folder_of(at),
                found => return found,
            }
        }
    }

    /// The folder of the package that a file in `folder` imports as `import_path`, when
    /// the module of the file holds it.
    #[cfg(feature = "go-symbols")]
    pub(super) fn imported_folder(&self, folder: &str, import_path: &str) -> Option<String> {
        let module = self.nearest(folder)?;
        let rest = import_path.strip_prefix(module.import_path)?;
        if !rest.is_empty() && !rest.starts_with('/') {
            return None;
        }
        let found = format!("{}{rest}", module.folder);
        let found = found.trim_start_matches('/').to_owned();
        let holder = self.nearest(&found)?;
        (holder.folder == module.folder).then_some(found)
    }
}

impl<'a> Module<'a> {
    fn new(folder: &'a str, text: &'a str) -> Self {
        let mut module = Self {
            folder,
            import_path: "",
            minor: OLDEST_MINOR,
        };
        for line in text.lines() {
            let code = line.split("//").next().unwrap_or_default();
            let mut words = code.split_whitespace();
            match (words.next(), words.next()) {
                (Some("module"), Some(path)) => {
                    module.import_path = path.trim_matches(['"', '`']);
                }
                (Some("go"), Some(version)) => {
                    let minor = version.strip_prefix("1.").map(|rest| {
                        let end = rest.find(|c: char| !c.is_ascii_digit());
                        &rest[..end.unwrap_or(rest.len())]
                    });
                    let minor = minor.and_then(|minor| minor.parse().ok());
                    module.minor = minor.unwrap_or(OLDEST_MINOR);
                }
                _ => {}
            }
        }
        module
    }
}

/// The folder of `path`, empty for the root.
pub(super) fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The arguments of `go test` that run `test`, or why there are none.
#[implements("FR-099-AC-31")]
pub(super) fn test_arguments(tree: &Tree, test: &Symbol) -> Result<String, String> {
    let folder = folder_of(&test.path);
    let modules = tree.go_modules();
    let module = modules
        .nearest(folder)
        .ok_or("no go.mod stands above this test")?;
    let source = tree.extraction.source_of(&test.path).unwrap_or_default();
    let tags = needed_tags(&test.path, source, module.minor)?;

    let mut arguments = String::new();
    if !module.folder.is_empty() || modules.0.len() > 1 {
        let of_module = match module.folder {
            "" => ".",
            folder => folder,
        };
        arguments.push_str(&format!("-C {} ", quoted(of_module)));
    }
    if !tags.is_empty() {
        arguments.push_str(&format!("-tags={} ", tags.join(",")));
    }
    let package = folder[module.folder.len()..].trim_start_matches('/');
    arguments.push_str(&quoted(&format!("./{package}")));
    let name = &test.qualified_name;
    arguments.push_str(&match test.kind {
        SymbolKind::Benchmark => format!(" -run '^$' -bench '^{name}$'"),
        _ => format!(" -run '^{name}$'"),
    });
    Ok(arguments)
}

/// `argument` as a shell reads it back.
fn quoted(argument: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_./+@,=".contains(c);
    if argument.chars().all(is_plain) {
        argument.to_owned()
    } else {
        format!("'{}'", argument.replace('\'', r"'\''"))
    }
}

/// Whether a generator wrote the file.
#[implements("FR-099-AC-30")]
pub(super) fn is_generated(source: &str) -> bool {
    header_comments(source).iter().any(|line| {
        line.strip_prefix("// Code generated ")
            .is_some_and(|rest| rest.ends_with(" DO NOT EDIT."))
    })
}

/// The `//` lines above the package clause.
fn header_comments(source: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut in_block = false;
    for line in source.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        loop {
            if in_block {
                let Some((_, after)) = rest.split_once("*/") else {
                    break;
                };
                in_block = false;
                rest = after.trim_start();
            } else if rest.starts_with("//") {
                found.push(rest);
                break;
            } else if let Some(after) = rest.strip_prefix("/*") {
                in_block = true;
                rest = after;
            } else if rest.is_empty() {
                break;
            } else {
                return found;
            }
        }
    }
    found
}

/// The smallest set of custom tags that includes the file `path` in a build, or the
/// term that no tag can give.
fn needed_tags<'s>(path: &str, source: &'s str, minor: u32) -> Result<Vec<&'s str>, String> {
    let of_name = platforms_of_name(path);
    if !of_name.is_empty() {
        return Err(format!("its file name needs {}", of_name.join(" and ")));
    }
    let comments = header_comments(source);
    let mut lines = comments
        .iter()
        .filter_map(|line| line.strip_prefix("//go:build"));
    let Some(text) = lines.find(|text| text.starts_with([' ', '\t'])) else {
        return Ok(Vec::new());
    };
    let text = text.trim();
    let constraint = Constraint::parse(text)
        .ok_or_else(|| format!("its build constraint `{text}` cannot be read"))?;
    let mut tags = Vec::new();
    constraint.custom_tags(&mut tags);
    if tags.len() > MOST_TAGS {
        return Err(format!(
            "its build constraint `{text}` has more than {MOST_TAGS} tags"
        ));
    }
    let reaches = |least: Truth| {
        smallest_set(&tags, |set| constraint.value(set, minor) >= least).map(|set| (set, least))
    };
    match reaches(Truth::True).or_else(|| reaches(Truth::Unknown)) {
        Some((set, Truth::True)) => Ok(set),
        Some((set, _)) => {
            let mut open = Vec::new();
            constraint.open_terms(&set, minor, &mut open);
            Err(format!("its build constraint needs {}", open.join(", ")))
        }
        None => Err(format!(
            "no set of tags makes its build constraint `{text}` true"
        )),
    }
}

/// The first of the smallest subsets of `tags` that `holds` accepts.
fn smallest_set<'s>(tags: &[&'s str], holds: impl Fn(&[&'s str]) -> bool) -> Option<Vec<&'s str>> {
    for size in 0..=tags.len() {
        let mut chosen: Vec<usize> = (0..size).collect();
        loop {
            let set: Vec<&str> = chosen.iter().map(|at| tags[*at]).collect();
            if holds(&set) {
                return Some(set);
            }
            let is_movable = |place: &usize| chosen[*place] < tags.len() - size + place;
            let Some(moved) = (0..size).rev().find(is_movable) else {
                break;
            };
            chosen[moved] += 1;
            for place in moved + 1..size {
                chosen[place] = chosen[place - 1] + 1;
            }
        }
    }
    None
}

/// The platform terms that the name of a file demands, as `pump_linux_test.go` does.
fn platforms_of_name(path: &str) -> Vec<&str> {
    let name = path.rsplit('/').next().unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    let mut parts: Vec<&str> = stem.split('_').skip(1).collect();
    parts.pop_if(|last| *last == "test");
    match parts.as_slice() {
        [.., system, processor] if is_system(system) && is_processor(processor) => {
            vec![*system, *processor]
        }
        [.., last] if is_system(last) || is_processor(last) => vec![*last],
        _ => Vec::new(),
    }
}

fn is_system(term: &str) -> bool {
    #[rustfmt::skip]
    const SYSTEMS: [&str; 18] = [
        "aix", "android", "darwin", "dragonfly", "freebsd", "hurd", "illumos", "ios", "js",
        "linux", "nacl", "netbsd", "openbsd", "plan9", "solaris", "wasip1", "windows", "zos",
    ];
    SYSTEMS.contains(&term)
}

fn is_processor(term: &str) -> bool {
    #[rustfmt::skip]
    const PROCESSORS: [&str; 24] = [
        "386", "amd64", "amd64p32", "arm", "armbe", "arm64", "arm64be", "loong64", "mips",
        "mipsle", "mips64", "mips64le", "mips64p32", "mips64p32le", "ppc", "ppc64", "ppc64le",
        "riscv", "riscv64", "s390", "s390x", "sparc", "sparc64", "wasm",
    ];
    PROCESSORS.contains(&term)
}

/// Whether the toolchain or the platform, and no `-tags`, decides the term.
fn is_given(term: &str) -> bool {
    #[rustfmt::skip]
    const TOOLCHAIN: [&str; 8] = [
        "unix", "cgo", "race", "msan", "asan", "gc", "gccgo", "boringcrypto",
    ];
    let feature_of = term.split_once('.').map(|(before, _)| before);
    is_system(term)
        || is_processor(term)
        || TOOLCHAIN.contains(&term)
        || feature_of.is_some_and(|before| before == "goexperiment" || is_processor(before))
}

/// `N` of a term `go1.N`.
fn release_of(term: &str) -> Option<u32> {
    let minor = term.strip_prefix("go1.")?;
    let is_number = !minor.is_empty() && minor.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| minor.parse().unwrap_or(u32::MAX))
}

/// What is known of a term when the platform is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Truth {
    False,
    Unknown,
    True,
}

/// The expression of a `//go:build` line.
enum Constraint<'s> {
    Term(&'s str),
    Not(Box<Self>),
    All(Vec<Self>),
    Any(Vec<Self>),
}

impl<'s> Constraint<'s> {
    fn parse(text: &'s str) -> Option<Self> {
        let mut rest = text;
        let found = Self::any(&mut rest, 0)?;
        rest.trim_start().is_empty().then_some(found)
    }

    fn any(rest: &mut &'s str, depth: usize) -> Option<Self> {
        let mut parts = vec![Self::all(rest, depth)?];
        while take(rest, "||") {
            parts.push(Self::all(rest, depth)?);
        }
        Some(Self::Any(parts))
    }

    fn all(rest: &mut &'s str, depth: usize) -> Option<Self> {
        let mut parts = vec![Self::one(rest, depth)?];
        while take(rest, "&&") {
            parts.push(Self::one(rest, depth)?);
        }
        Some(Self::All(parts))
    }

    fn one(rest: &mut &'s str, depth: usize) -> Option<Self> {
        if depth > DEEPEST_CONSTRAINT {
            return None;
        }
        if take(rest, "!") {
            return Some(Self::Not(Box::new(Self::one(rest, depth + 1)?)));
        }
        if take(rest, "(") {
            let inner = Self::any(rest, depth + 1)?;
            return take(rest, ")").then_some(inner);
        }
        let end = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')));
        let (term, after) = rest.split_at(end.unwrap_or(rest.len()));
        *rest = after;
        (!term.is_empty()).then_some(Self::Term(term))
    }

    /// The value for the custom tags of `set` in a module of Go `1.minor`.
    fn value(&self, set: &[&str], minor: u32) -> Truth {
        match self {
            Self::Term(term) => match release_of(term) {
                Some(release) if release <= minor => Truth::True,
                Some(_) => Truth::Unknown,
                None if is_given(term) => Truth::Unknown,
                None if set.contains(term) => Truth::True,
                None => Truth::False,
            },
            Self::Not(inner) => match inner.value(set, minor) {
                Truth::False => Truth::True,
                Truth::Unknown => Truth::Unknown,
                Truth::True => Truth::False,
            },
            Self::All(parts) => {
                let values = parts.iter().map(|part| part.value(set, minor));
                values.min().unwrap_or(Truth::True)
            }
            Self::Any(parts) => {
                let values = parts.iter().map(|part| part.value(set, minor));
                values.max().unwrap_or(Truth::False)
            }
        }
    }

    /// The terms that `-tags` can give, once each in the order of the line.
    fn custom_tags(&self, found: &mut Vec<&'s str>) {
        match self {
            Self::Term(term) => {
                if release_of(term).is_none() && !is_given(term) && !found.contains(term) {
                    found.push(term);
                }
            }
            Self::Not(inner) => inner.custom_tags(found),
            Self::All(parts) | Self::Any(parts) => {
                parts.iter().for_each(|part| part.custom_tags(found));
            }
        }
    }

    /// The terms that leave the value for `set` unknown.
    fn open_terms(&self, set: &[&str], minor: u32, found: &mut Vec<String>) {
        if self.value(set, minor) != Truth::Unknown {
            return;
        }
        match self {
            Self::Term(term) => {
                let term = format!("`{term}`");
                if !found.contains(&term) {
                    found.push(term);
                }
            }
            Self::Not(inner) => inner.open_terms(set, minor, found),
            Self::All(parts) | Self::Any(parts) => {
                parts
                    .iter()
                    .for_each(|part| part.open_terms(set, minor, found));
            }
        }
    }
}

/// Take `token` off the front of `rest`.
fn take(rest: &mut &str, token: &str) -> bool {
    *rest = rest.trim_start();
    let after = rest.strip_prefix(token);
    *rest = after.unwrap_or(rest);
    after.is_some()
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::{is_generated, needed_tags};

    #[trace("FR-099-AC-31")]
    #[test]
    fn a_build_constraint_gives_the_smallest_first_set_of_tags_or_names_the_term() {
        let deep = format!("{}a{}", "(".repeat(5000), ")".repeat(5000));
        let many: Vec<String> = (0..20).map(|n| format!("t{n}")).collect();
        for (line, expected) in [
            ("integration", Ok("integration")),
            ("a || b", Ok("a")),
            ("(a && b) || c", Ok("c")),
            ("b && a", Ok("b,a")),
            ("!a", Ok("")),
            ("!a && b", Ok("b")),
            ("linux || slow", Ok("slow")),
            ("go1.24", Ok("")),
            ("go1.25 && e2e", Ok("e2e")),
            ("linux", Err("`linux`")),
            ("!windows && slow", Err("`!windows`")),
            ("!cgo && race", Err("`cgo`, `race`")),
            ("go1.99", Err("`go1.99`")),
            ("!go1.20", Err("`!go1.20`")),
            ("a && !a", Err("`a && !a`")),
            ("amd64.v3", Err("`amd64.v3`")),
            ("a &&", Err("cannot be read")),
            (&deep, Err("cannot be read")),
            (&many.join(" && "), Err("more than 16 tags")),
        ] {
            let source = format!("// Plant.\n\n//go:build {line}\n\npackage pump\n");
            let found = needed_tags("a/pump_test.go", &source, 25).map(|tags| tags.join(","));
            match (found, expected) {
                (Ok(tags), Ok(expected)) => assert_eq!(tags, expected, "{line}"),
                (Err(reason), Err(part)) => {
                    let part = part.replace("`!windows`", "`windows`");
                    assert!(reason.contains(&part), "{line}: {reason}");
                }
                (found, _) => panic!("{line}: {found:?}"),
            }
        }
    }

    #[trace("FR-099-AC-31")]
    #[test]
    fn a_file_name_names_its_platform_after_the_first_underscore() {
        for (path, term) in [
            ("a/x_windows_test.go", Some("windows")),
            ("x_linux_arm64_test.go", Some("linux and arm64")),
            ("linux_test.go", None),
            ("x_unix_test.go", None),
            ("windows/x_test.go", None),
            ("x_linux_slow_test.go", None),
        ] {
            let reason = needed_tags(path, "package pump\n", 25).err();
            let expected = term.map(|term| format!("its file name needs {term}"));
            assert_eq!(reason, expected, "{path}");
        }
    }

    #[trace("FR-099-AC-30", "FR-099-AC-31")]
    #[test]
    fn only_a_line_comment_above_the_package_clause_counts() {
        let mark = "// Code generated by gen. DO NOT EDIT.";
        for (source, expected) in [
            (format!("{mark}\n\npackage pump\n"), true),
            (format!("/* License\n*/\n{mark}\r\npackage pump\n"), true),
            (format!("/*\n{mark}\n*/\npackage pump\n"), false),
            (format!("package pump\n\n{mark}\n"), false),
            (format!("{mark} Really.\npackage pump\n"), false),
            (format!("  {mark}\npackage pump\n"), true),
        ] {
            assert_eq!(is_generated(&source), expected, "{source}");
        }
        let blocked = "/*\n//go:build linux\n*/\npackage pump\n";
        assert_eq!(needed_tags("a_test.go", blocked, 25), Ok(Vec::new()));
        let below = "package pump\n\n//go:build linux\n";
        assert_eq!(needed_tags("a_test.go", below, 25), Ok(Vec::new()));
    }
}
