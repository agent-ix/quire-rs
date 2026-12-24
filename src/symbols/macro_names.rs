//! Macro names that stand where C and C++ allow no name (FR-051-AC-73).
//!
//! No macro is expanded and no macro name is known here. A word counts as a
//! macro only from its place. The scan reads words and brackets and no syntax
//! tree, because the trees of these files are the ones that cannot be used. It
//! keeps its place on the heap and passes over each token a fixed number of
//! times, so nesting costs neither stack nor time (FR-051-AC-75).

use std::collections::BTreeSet;
use std::ops::Range;

use ix_trace_rs::implements;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Word,
    /// One byte of punctuation.
    Mark(u8),
    /// `::`.
    Scope,
    /// A number, a string or a character.
    Literal,
    /// A preprocessor directive with its continuation lines.
    Directive,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub start: usize,
}

impl Token<'_> {
    pub(super) fn end(self) -> usize {
        self.start + self.text.len()
    }
}

/// The macro names of `source`, each with its arguments, in order.
#[implements("FR-051-AC-73", "FR-051-AC-75")]
pub(crate) fn find(source: &str) -> Vec<Range<usize>> {
    let tokens = tokens(source);
    let mut scan = Scan {
        ends: group_ends(&tokens),
        body_starts: (0..tokens.len())
            .filter(|&at| matches!(tokens[at].kind, Kind::Mark(b'{' | b';' | b'(')))
            .collect(),
        bodies: vec![Body {
            from: 0,
            to: tokens.len(),
            class: None,
        }],
        tokens,
        found: Vec::new(),
    };
    while let Some(body) = scan.bodies.pop() {
        scan.declarations(body);
    }
    scan.found.sort_by_key(|range| range.start);
    scan.found
}

pub(super) fn tokens(source: &str) -> Vec<Token<'_>> {
    let bytes = source.as_bytes();
    let is_word = |byte: u8| byte == b'_' || byte.is_ascii_alphanumeric() || !byte.is_ascii();
    let mut out: Vec<Token<'_>> = Vec::new();
    let mut at = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let mut starts_line = true;
    while let Some(&byte) = bytes.get(at) {
        let start = at;
        let rest = &source[at..];
        if byte.is_ascii_whitespace() {
            starts_line |= byte == b'\n';
            at += 1;
            continue;
        }
        if rest.starts_with("//") {
            at += line_comment_length(rest);
            continue;
        }
        if rest.starts_with("/*") {
            at += comment_length(rest);
            continue;
        }
        let kind = if byte == b'#' && starts_line {
            at += directive_length(rest);
            Kind::Directive
        } else if byte.is_ascii_digit() {
            at += rest
                .bytes()
                .take_while(|&byte| is_word(byte) || matches!(byte, b'.' | b'\''))
                .count();
            Kind::Literal
        } else if is_word(byte) {
            at += rest.bytes().take_while(|&byte| is_word(byte)).count();
            let is_raw = matches!(&source[start..at], "R" | "LR" | "uR" | "UR" | "u8R")
                && bytes.get(at) == Some(&b'"');
            if is_raw {
                at += raw_string_length(&source[at..]);
                Kind::Literal
            } else {
                Kind::Word
            }
        } else if matches!(byte, b'"' | b'\'') {
            at += quoted_length(rest.as_bytes());
            Kind::Literal
        } else if rest.starts_with("::") {
            at += 2;
            Kind::Scope
        } else {
            at += 1;
            Kind::Mark(byte)
        };
        starts_line = false;
        out.push(Token {
            kind,
            text: &source[start..at],
            start,
        });
    }
    out
}

/// The length of the block comment at the start of `text`.
fn comment_length(text: &str) -> usize {
    text[2..].find("*/").map_or(text.len(), |end| end + 4)
}

/// The length of the line comment at the start of `text`, without its line end.
/// A backslash at the end of a line continues the comment on the next one.
fn line_comment_length(text: &str) -> usize {
    let mut length = 0;
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        length += body.len();
        let continues = body.strip_suffix('\r').unwrap_or(body).ends_with('\\');
        if !continues || body.len() == line.len() {
            break;
        }
        length += 1;
    }
    length
}

/// The length of the directive at the start of `text`, without its line end.
fn directive_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let rest = &bytes[at..];
        if rest.starts_with(b"/*") {
            at += comment_length(&text[at..]);
        } else if rest.starts_with(b"//") {
            return at + line_comment_length(&text[at..]);
        } else if rest.starts_with(b"\\\r\n") {
            at += 3;
        } else if rest.starts_with(b"\\\n") {
            at += 2;
        } else if byte == b'"' {
            at += quoted_length(rest);
        } else if byte == b'\n' {
            break;
        } else {
            at += 1;
        }
    }
    at
}

/// The length of the string or character at the start of `text`. One without
/// an end stops at its line end.
fn quoted_length(text: &[u8]) -> usize {
    let mut at = 1;
    while let Some(&byte) = text.get(at) {
        match byte {
            b'\n' => return at,
            b'\\' => at += 2,
            _ if byte == text[0] => return at + 1,
            _ => at += 1,
        }
    }
    text.len()
}

/// The length of the raw string whose opening quote starts `text`. Its delimiter
/// has at most 16 characters.
fn raw_string_length(text: &str) -> usize {
    let Some(open) = text.bytes().take(18).position(|byte| byte == b'(') else {
        return 1;
    };
    let close = format!("){}\"", &text[1..open]);
    text.find(&close).map_or(text.len(), |at| at + close.len())
}

/// For each opening bracket the index of its closing one. Each branch of a
/// conditional starts with the brackets that were open before the conditional.
pub(super) fn group_ends(tokens: &[Token<'_>]) -> Vec<Option<usize>> {
    let mut ends = vec![None; tokens.len()];
    // For each opening bracket the one around it, so that a conditional can note
    // all open brackets by the innermost one.
    let mut around: Vec<Option<usize>> = vec![None; tokens.len()];
    let mut innermost: Option<usize> = None;
    let mut conditionals: Vec<Option<usize>> = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Mark(b'(' | b'[' | b'{') => {
                around[at] = innermost;
                innermost = Some(at);
            }
            Kind::Mark(byte @ (b')' | b']' | b'}')) => {
                let opening = match byte {
                    b')' => b'(',
                    b']' => b'[',
                    _ => b'{',
                };
                if let Some(open) =
                    innermost.filter(|&open| tokens[open].kind == Kind::Mark(opening))
                {
                    ends[open] = Some(at);
                    innermost = around[open];
                }
            }
            Kind::Directive => match directive_name(token.text) {
                "if" | "ifdef" | "ifndef" => conditionals.push(innermost),
                "else" | "elif" | "elifdef" | "elifndef" => {
                    if let Some(&before) = conditionals.last() {
                        innermost = before;
                    }
                }
                "endif" => {
                    conditionals.pop();
                }
                _ => {}
            },
            _ => {}
        }
    }
    ends
}

fn directive_name(text: &str) -> &str {
    let text = text[1..].trim_start();
    let end = text
        .find(|ch: char| !ch.is_ascii_alphabetic())
        .unwrap_or(text.len());
    &text[..end]
}

const TYPES: [&str; 22] = [
    "void",
    "bool",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "signed",
    "unsigned",
    "auto",
    "_Bool",
    "wchar_t",
    "char8_t",
    "char16_t",
    "char32_t",
    "__int128",
    "__signed__",
    "_Complex",
    "_Float128",
    "__float128",
    "__builtin_va_list",
];
const MODIFIERS: [&str; 24] = [
    "static",
    "extern",
    "inline",
    "const",
    "volatile",
    "constexpr",
    "consteval",
    "constinit",
    "virtual",
    "explicit",
    "friend",
    "mutable",
    "register",
    "thread_local",
    "_Thread_local",
    "typedef",
    "restrict",
    "_Noreturn",
    "__inline",
    "__inline__",
    "__extension__",
    "__restrict",
    "_Atomic",
    "__volatile__",
];
/// Words with an argument list that are no macro.
const WITH_ARGUMENTS: [&str; 8] = [
    "__attribute__",
    "__attribute",
    "__declspec",
    "alignas",
    "_Alignas",
    "decltype",
    "typeof",
    "__typeof__",
];
const CLASS_KEYS: [&str; 4] = ["class", "struct", "union", "enum"];
const ACCESS: [&str; 3] = ["public", "private", "protected"];
/// Words that start something else than a function or variable.
const OTHERS: [&str; 28] = [
    "using",
    "namespace",
    "template",
    "static_assert",
    "_Static_assert",
    "asm",
    "__asm__",
    "concept",
    "requires",
    "typename",
    "operator",
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "return",
    "goto",
    "new",
    "noexcept",
    "override",
    "final",
    "throw",
    "try",
    "delete",
];

pub(super) fn is_keyword(word: &str) -> bool {
    TYPES.contains(&word)
        || MODIFIERS.contains(&word)
        || WITH_ARGUMENTS.contains(&word)
        || CLASS_KEYS.contains(&word)
        || ACCESS.contains(&word)
        || OTHERS.contains(&word)
}

/// Whether `word` has the usual spelling of a macro. It decides only where the
/// place says that one of two words is a macro and not which.
fn is_spelled_as_macro(word: &str) -> bool {
    word.starts_with("__") || word.len() > 1 && !word.bytes().any(|b| b.is_ascii_lowercase())
}

/// A list of declarations: the file, or the body of a class.
struct Body<'a> {
    from: usize,
    to: usize,
    /// The name of the class, `""` for a class without one.
    class: Option<&'a str>,
}

/// A name among the specifiers of a declaration: `from..to` are its tokens.
#[derive(Clone, Copy)]
struct Item {
    from: usize,
    to: usize,
    /// The word that names it: `Lamp` in `room::Lamp<int>`.
    name: usize,
    form: Form,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Word,
    /// A word with arguments.
    Call,
    /// `room::Lamp`, `Lamp<int>`: always a type or the declared name.
    Path,
}

enum Head {
    /// A definition; the index after its body.
    Definition(usize),
    /// A mention of a type; the index after its tag.
    Mention(usize),
}

struct Scan<'a> {
    tokens: Vec<Token<'a>>,
    ends: Vec<Option<usize>>,
    /// The tokens that end the bases of a class or show that there is no class.
    body_starts: Vec<usize>,
    /// What is still to read.
    bodies: Vec<Body<'a>>,
    found: Vec<Range<usize>>,
}

impl<'a> Scan<'a> {
    fn kind(&self, at: usize) -> Option<Kind> {
        self.tokens.get(at).map(|token| token.kind)
    }

    fn is(&self, at: usize, mark: u8) -> bool {
        self.kind(at) == Some(Kind::Mark(mark))
    }

    /// The word at `at`, or `""`.
    fn word(&self, at: usize) -> &'a str {
        self.tokens
            .get(at)
            .filter(|token| token.kind == Kind::Word)
            .map_or("", |token| token.text)
    }

    /// Whether a word that is no keyword stands at `at`.
    fn is_name(&self, at: usize) -> bool {
        self.kind(at) == Some(Kind::Word) && !is_keyword(self.word(at))
    }

    /// Note a macro. One whose arguments hold a directive is left alone, because
    /// the directive belongs to the text around it too.
    fn mark(&mut self, from: usize, to: usize) {
        let tokens = &self.tokens[from..to];
        if let (Some(first), Some(last)) = (tokens.first(), tokens.last()) {
            if tokens.iter().all(|token| token.kind != Kind::Directive) {
                let range = first.start..last.start + last.text.len();
                self.found.push(range);
            }
        }
    }

    /// The index after the group that opens at `at`.
    fn after_group(&self, at: usize) -> Option<usize> {
        self.ends.get(at).copied().flatten().map(|end| end + 1)
    }

    /// The index after the template arguments that open at `at`. An argument with
    /// a brace is not followed.
    fn after_angles(&self, mut at: usize) -> Option<usize> {
        let mut depth = 0usize;
        loop {
            match self.kind(at)? {
                Kind::Mark(b'<') => depth += 1,
                Kind::Mark(b'>') => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at + 1);
                    }
                }
                Kind::Mark(b'(' | b'[') => {
                    at = self.after_group(at)?;
                    continue;
                }
                Kind::Mark(b';' | b')' | b'{' | b'}') | Kind::Directive => return None,
                _ => {}
            }
            at += 1;
        }
    }

    /// Read the declarations of `body`, up to a bracket without its counterpart.
    fn declarations(&mut self, body: Body<'a>) -> Option<()> {
        let mut at = body.from;
        while at < body.to {
            at = self.declaration(at, body.class)?;
        }
        Some(())
    }

    /// Read one declaration, or one part of the text that stands between two.
    /// Returns the index after it.
    fn declaration(&mut self, mut at: usize, class: Option<&str>) -> Option<usize> {
        if class.is_some() {
            if let Some(next) = self.member_macro(at, class) {
                return Some(next);
            }
        }
        while self.word(at) == "template" && self.is(at + 1, b'<') {
            let Some(next) = self.after_angles(at + 1) else {
                return self.rest(at + 1, false);
            };
            at = next;
        }
        match self.kind(at)? {
            Kind::Word | Kind::Scope | Kind::Mark(b'~') => {}
            Kind::Mark(b'{') => return self.after_group(at),
            Kind::Mark(b'[') if self.is(at + 1, b'[') => {}
            Kind::Directive | Kind::Mark(b';' | b'}') => return Some(at + 1),
            _ => return self.rest(at, false),
        }
        let first = at + usize::from(self.word(at) == "inline");
        if self.word(first) == "namespace" {
            return self.after_namespace_head(first);
        }
        let mut items: Vec<Item> = Vec::new();
        let mut type_at = None;
        // Where a run of attributes that reaches up to `at` starts.
        let mut attributes: Option<usize> = None;
        loop {
            let word = self.word(at);
            let is_attribute = WITH_ARGUMENTS.contains(&word) && self.is(at + 1, b'(')
                || self.is(at, b'[') && self.is(at + 1, b'[');
            if is_attribute {
                attributes.get_or_insert(at);
                if word.contains("type") {
                    type_at.get_or_insert(at);
                }
                at = self.after_group(at + usize::from(!word.is_empty()))?;
                continue;
            }
            let after_attributes = attributes.take();
            if word == "extern" && self.kind(at + 1) == Some(Kind::Literal) {
                at += 2;
                if self.is(at, b'{') {
                    // The members stand at file level, wherever the group ends.
                    return Some(at + 1);
                }
            } else if CLASS_KEYS.contains(&word) {
                match self.head(at)? {
                    Head::Definition(next) => {
                        // The class is the type, so a name before it is a macro.
                        for item in items {
                            if item.form == Form::Word || item.form == Form::Call && class.is_some()
                            {
                                self.mark(item.from, item.to);
                            }
                        }
                        return Some(next);
                    }
                    Head::Mention(next) => {
                        type_at.get_or_insert(at);
                        at = next;
                    }
                }
            } else if TYPES.contains(&word) {
                type_at.get_or_insert(at);
                at += 1;
            } else if MODIFIERS.contains(&word) {
                let next = self.word(at + 1);
                let ends_function = items.last().is_some_and(|item| item.form == Form::Call)
                    && matches!(word, "const" | "volatile")
                    && (next.is_empty() || OTHERS.contains(&next));
                if ends_function {
                    break;
                }
                at += 1;
            } else if word == "typename" {
                type_at.get_or_insert(at);
                at = self.item(at + 1)?.to;
            } else if self.is_name(at) {
                let item = self.item(at)?;
                at = item.to;
                items.push(item);
            } else {
                // Attributes before `;` or a body follow the declared name.
                let follows_name = self.is(at, b';')
                    || self.is(at, b'=')
                    || self.is(at, b',')
                    || self.is(at, b'{');
                let name_end = after_attributes.filter(|_| follows_name).unwrap_or(at);
                self.specifiers(&items, type_at, name_end, class);
                let has_parameters = items.last().is_some_and(|item| item.form == Form::Call);
                return self.rest(at, has_parameters);
            }
        }
        self.specifiers(&items, type_at, at, class);
        self.rest(at, true)
    }

    /// The index after the head of the namespace at `at`, whose members stand at
    /// file level as well.
    fn after_namespace_head(&self, mut at: usize) -> Option<usize> {
        while !matches!(self.kind(at)?, Kind::Mark(b'{' | b';') | Kind::Directive) {
            at += 1;
        }
        Some(at + 1)
    }

    /// The name at `at` with what belongs to it.
    fn item(&self, at: usize) -> Option<Item> {
        let mut item = Item {
            from: at,
            to: at + 1,
            name: at,
            form: Form::Word,
        };
        if self.is(item.to, b'(') {
            item.to = self.after_group(item.to)?;
            item.form = Form::Call;
            return Some(item);
        }
        loop {
            if self.kind(item.to) == Some(Kind::Scope) && self.kind(item.to + 1) == Some(Kind::Word)
            {
                item.name = item.to + 1;
                item.to += 2;
            } else if let Some(next) = self
                .is(item.to, b'<')
                .then(|| self.after_angles(item.to))
                .flatten()
            {
                item.to = next;
            } else {
                return Some(item);
            }
            item.form = Form::Path;
        }
    }

    /// Find the macros among the specifiers `items` of the declaration whose
    /// declarator goes on at `at`. A declaration has one type, so any further name
    /// before the declared one is a macro. `type_at` is the place of a type that
    /// is no name, such as `int` or `struct lamp`.
    fn specifiers(
        &mut self,
        mut items: &[Item],
        type_at: Option<usize>,
        at: usize,
        class: Option<&str>,
    ) {
        let mut macros = Vec::new();
        let mut name = at;
        let mut is_function = self.is(at, b'(');
        // A constructor, a destructor and a conversion operator have no type.
        let mut is_typeless = self.is(at, b'~');
        if self.is(at, b'*') || self.is(at, b'&') {
            while self.is(name, b'*') || self.is(name, b'&') || self.word(name) == "const" {
                name += 1;
            }
            // `* LAMP_API name(`: two names after the pointer.
            while self.is_name(name) && self.is_name(name + 1) {
                macros.push((name, name + 1));
                name += 1;
            }
            is_function = self.is(name + 1, b'(');
        } else if self.word(at) == "operator" {
            let target = self.word(at + 1);
            is_function = true;
            is_typeless = !matches!(target, "" | "new" | "delete" | "co_await");
        } else if let [before @ .., declared] = items {
            if declared.to == at && !is_typeless {
                is_function |= declared.form == Form::Call;
                name = declared.name;
                items = before;
            }
        }
        let declared = self.word(name);
        is_typeless |= !declared.is_empty() && class == Some(declared);
        let kept = (0..items.len())
            .max_by_key(|&index| {
                let rank = match items[index].form {
                    Form::Path => 3,
                    Form::Word if !is_spelled_as_macro(self.word(items[index].from)) => 2,
                    Form::Word => 1,
                    Form::Call => 0,
                };
                (rank, index)
            })
            .filter(|_| type_at.is_none() && !is_typeless);
        let type_at = type_at.or(kept.map(|kept| items[kept].from));
        for (index, item) in items.iter().enumerate() {
            if Some(index) == kept {
                continue;
            }
            // `int f(int a) FORMAT(1, 2)`: a macro with arguments counts only
            // before the type. `f(a) int a; { }` defines a function without a type.
            let is_macro = match item.form {
                Form::Path => false,
                Form::Word => true,
                Form::Call => {
                    type_at.is_none_or(|type_at| item.from < type_at)
                        && (class.is_some()
                            || is_function
                                && !(item.from..item.to).any(|at| self.word(at) == declared))
                }
            };
            if !is_macro {
                return;
            }
            macros.push((item.from, item.to));
        }
        if is_function && self.may_be_parameter_macro(name, &macros) {
            return;
        }
        for (from, to) in macros {
            self.mark(from, to);
        }
    }

    /// Whether the word at `name`, which has the place of a function's name, can
    /// be a macro around its parameters, so that one of `macros` is the name:
    /// `int level P((int a)) { }`, `int level ARGS(a) { }`. A declaration without
    /// a body lists nothing, so the question does not matter there.
    fn may_be_parameter_macro(&self, name: usize, macros: &[(usize, usize)]) -> bool {
        let Some(after) = self.after_group(name + 1) else {
            return false;
        };
        if self.is(after, b';') || self.is(after, b',') {
            return false;
        }
        let has_double = self.is(name + 2, b'(');
        let is_spelled = is_spelled_as_macro(self.word(name));
        macros.iter().any(|&(from, to)| {
            to == from + 1 && (has_double || is_spelled && !is_spelled_as_macro(self.word(from)))
        })
    }

    /// The index after the declaration whose declarator goes on at `at`.
    fn rest(&self, mut at: usize, mut has_parameters: bool) -> Option<usize> {
        loop {
            match self.kind(at) {
                None => return Some(at),
                Some(Kind::Mark(b';')) => return Some(at + 1),
                Some(Kind::Mark(b'}') | Kind::Directive) => return Some(at),
                Some(Kind::Mark(b'{')) => {
                    at = self.after_group(at)?;
                    if has_parameters {
                        return Some(at);
                    }
                }
                Some(Kind::Mark(b'(' | b'[')) => {
                    has_parameters = true;
                    at = self.after_group(at)?;
                }
                Some(Kind::Mark(b'=')) => {
                    has_parameters = false;
                    at += 1;
                }
                _ => at += 1,
            }
        }
    }

    /// Read the class, struct, union or enum whose key stands at `at`. The body of
    /// a class is read later.
    fn head(&mut self, mut at: usize) -> Option<Head> {
        let is_enum = self.word(at) == "enum";
        at += 1;
        let is_scoped = is_enum && matches!(self.word(at), "class" | "struct");
        at += usize::from(is_scoped);
        let first = at;
        let mut names = Vec::new();
        let mut macros = Vec::new();
        let mut path = None;
        let mut has_call_after_name = false;
        loop {
            let word = self.word(at);
            let has_name = !names.is_empty() || path.is_some();
            if WITH_ARGUMENTS.contains(&word) && self.is(at + 1, b'(') {
                at = self.after_group(at + 1)?;
            } else if self.is(at, b'[') && self.is(at + 1, b'[') {
                at = self.after_group(at)?;
            } else if word == "final" && has_name {
                at += 1;
            } else if self.is_name(at) {
                let item = self.item(at)?;
                match item.form {
                    Form::Word => names.push(at),
                    // `struct lamp make(int a) { }` is a function.
                    Form::Call if has_name && !is_spelled_as_macro(word) => break,
                    Form::Call => {
                        has_call_after_name |= has_name;
                        macros.push((item.from, item.to));
                    }
                    Form::Path if path.is_none() => path = Some(item.name),
                    Form::Path => break,
                }
                at = item.to;
            } else {
                break;
            }
        }
        // `for (struct lamp one : lamps)` stands in no declaration list.
        let has_bases = self.is(at, b':') && self.kind(at + 1) != Some(Kind::Literal);
        let body = if has_bases {
            let next = self.body_starts.partition_point(|&start| start < at);
            self.body_starts.get(next).copied()
        } else {
            Some(at)
        };
        let body = body.filter(|&body| {
            // `struct lamp MAKE(int a) { return a; }` is a function too.
            self.is(body, b'{')
                && !(has_call_after_name && self.members(body).any(|at| self.word(at) == "return"))
        });
        let Some(body) = body else {
            // `struct lamp LAMP_API *name`: the first name is the tag.
            let tag = if self.is_name(first) {
                self.item(first)?.to
            } else {
                at
            };
            return Some(Head::Mention(tag));
        };
        let end = self.after_group(body)?;
        let name = match (path, names.as_slice()) {
            (Some(path), _) => Some(path),
            (None, [name]) => Some(*name),
            (None, names) => self.class_name(names, body),
        };
        let is_plain = names.len() + usize::from(path.is_some()) <= 1 && macros.is_empty();
        let is_class = is_plain
            || has_bases
            || if is_enum {
                is_scoped || (body..end).any(|at| self.is(at, b','))
            } else {
                self.holds_member(body)
            };
        let name = name.filter(|_| is_class);
        if name.is_some() {
            macros.extend(names.iter().map(|&at| (at, at + 1)));
            for (from, to) in macros {
                if Some(from) != name {
                    self.mark(from, to);
                }
            }
        }
        if !is_enum && (name.is_some() || is_plain) {
            self.bodies.push(Body {
                from: body + 1,
                to: end - 1,
                class: Some(name.map_or("", |name| self.word(name))),
            });
        }
        Some(Head::Definition(end))
    }

    /// The tokens directly in the body that opens at `body`: of a group in it only
    /// the bracket, and for one in parentheses the closing bracket too.
    fn members(&self, body: usize) -> impl Iterator<Item = usize> + '_ {
        let end = self.ends.get(body).copied().flatten();
        std::iter::successors(Some(body + 1), move |&at| match self.kind(at)? {
            Kind::Mark(b'{') => self.after_group(at),
            Kind::Mark(b'(') => self.after_group(at).map(|after| after - 1),
            _ => Some(at + 1),
        })
        .take_while(move |&at| end.is_some_and(|end| at < end))
    }

    /// Which of `names` in a class head names the class with the body at `body`:
    /// the one with a constructor or destructor, or the only one that is not
    /// spelled as a macro.
    fn class_name(&self, names: &[usize], body: usize) -> Option<usize> {
        let called = self
            .members(body)
            .filter(|&at| self.is(at + 1, b'('))
            .map(|at| self.word(at))
            .collect::<BTreeSet<_>>();
        let only = |test: &dyn Fn(&str) -> bool| {
            let mut found = names.iter().copied().filter(|&at| test(self.word(at)));
            found.next().filter(|_| found.next().is_none())
        };
        only(&|name| called.contains(name)).or_else(|| only(&|name| !is_spelled_as_macro(name)))
    }

    /// Whether the body at `body` holds a member, which the initialiser in
    /// `struct point origin{1, 2};` does not.
    fn holds_member(&self, body: usize) -> bool {
        // `struct point origin{[] { return 1; }()};`
        !self.is(body + 1, b'[')
            && self
                .members(body)
                .any(|at| self.is(at, b';') || self.is(at, b')') && self.opens_body(at + 1))
    }

    /// Whether a function body opens at `at`, after what may stand between it
    /// and the parameter list: `const`, `noexcept(true)`, `-> int`.
    fn opens_body(&self, mut at: usize) -> bool {
        loop {
            let word = self.word(at);
            if word == "noexcept" && self.is(at + 1, b'(') {
                let Some(after) = self.after_group(at + 1) else {
                    return false;
                };
                at = after;
            } else if matches!(
                word,
                "const" | "volatile" | "noexcept" | "override" | "final"
            ) || self.is(at, b'&')
            {
                at += 1;
            } else {
                break;
            }
        }
        if self.is(at, b'-') && self.is(at + 1, b'>') {
            at += 2;
            while matches!(
                self.kind(at),
                Some(Kind::Word | Kind::Scope | Kind::Mark(b'<' | b'>' | b'*' | b'&'))
            ) {
                at += 1;
            }
        }
        self.is(at, b'{')
    }

    /// Find the macros at `at` that stand for themselves in a class body, or in an
    /// access label. Returns the index after them.
    fn member_macro(&mut self, at: usize, class: Option<&str>) -> Option<usize> {
        if ACCESS.contains(&self.word(at)) {
            if self.is_name(at + 1) && self.is(at + 2, b':') {
                self.mark(at + 1, at + 2);
                return Some(at + 3);
            }
            return self.is(at + 1, b':').then_some(at + 2);
        }
        if let Some(end) = self.after_labels(at) {
            for label in (at..end).step_by(2) {
                self.mark(label, label + 2);
            }
            return Some(end);
        }
        let run = self.lone_names(at, class)?;
        let end = run.last()?.to;
        for item in run {
            self.mark(item.from, item.to);
        }
        Some(end)
    }

    /// The index after the labels at `at`: `signals:` before a declaration, and not
    /// the bit-field without a name `uint32_t : WIDTH;`.
    fn after_labels(&self, at: usize) -> Option<usize> {
        let mut end = at;
        while self.is_name(end) && self.is(end + 1, b':') {
            end += 2;
        }
        let starts_declaration = if self.is_name(end) {
            let item = self.item(end)?;
            item.form != Form::Call && self.is_name(item.to)
        } else {
            self.is(end, b'}') || is_keyword(self.word(end))
        };
        (end > at && starts_declaration).then_some(end)
    }

    /// The macros at `at`, where what follows them shows that they are no part of
    /// a declaration.
    fn lone_names(&self, at: usize, class: Option<&str>) -> Option<Vec<Item>> {
        let mut run = Vec::new();
        let mut next = at;
        while self.is_name(next) && class != Some(self.word(next)) {
            let item = self.item(next).filter(|item| item.form != Form::Path)?;
            next = item.to;
            run.push(item);
            let word = self.word(next);
            let ends_run = match self.kind(next)? {
                Kind::Mark(b'}') => true,
                Kind::Directive => {
                    item.form == Form::Call || is_spelled_as_macro(self.word(item.from))
                }
                Kind::Word => {
                    ACCESS.contains(&word)
                        || matches!(
                            word,
                            "friend" | "using" | "template" | "typedef" | "static_assert"
                        )
                        || self.is(next + 1, b':') && self.after_labels(next).is_some()
                }
                _ => return None,
            };
            if ends_run {
                return Some(run);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    /// Checks what `find` takes for a macro in each source text.
    fn assert_macros(cases: &[(&str, &[&str])]) {
        for (source, macros) in cases {
            let found = find(source)
                .into_iter()
                .map(|range| &source[range])
                .collect::<Vec<_>>();
            assert_eq!(&found, macros, "{source}");
        }
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn a_class_head_gives_each_name_but_that_of_the_class() {
        assert_macros(&[
            ("class API Lamp : public Device { int on; };", &["API"]),
            ("class Lamp API : public Device { };", &["API"]),
            ("class API Lamp : D, E(1) { };", &[]),
            ("class API Lamp : public D;\nclass { };", &[]),
            ("class API Lamp { int on; };", &["API"]),
            ("class API Lamp { void on() { } };", &["API"]),
            ("class API Lamp { int on() const { } };", &["API"]),
            ("class API Lamp { void on() noexcept(true) { } };", &["API"]),
            (
                "class API Lamp { void on() & override final { } };",
                &["API"],
            ),
            (
                "class API Lamp { auto on() -> room::T<int> * { } };",
                &["API"],
            ),
            ("class API Lamp { (on) & mask{1} };", &[]),
            ("class API Lamp { on(1), 2 };", &[]),
            ("class API Lamp { [] { return 1; }() };", &[]),
            ("class API Lamp { {1; } };", &[]),
            ("class API(1) Lamp { int on; };", &["API(1)"]),
            ("class api(1) Lamp { int on; };", &["api(1)"]),
            ("struct lamp ALIGNED(8) { int on; };", &["ALIGNED(8)"]),
            ("struct room::Lamp ALIGNED(8) { int on; };", &["ALIGNED(8)"]),
            ("struct lamp aligned(8) { int on; };", &[]),
            ("class API room::Lamp final { int on; };", &["API"]),
            ("class room::Lamp final { API Lamp(); };", &["API"]),
            ("class API Lamp<int> { int on; };", &["API"]),
            ("class API Lamp<int> room::Fan { int on; };", &[]),
            (
                "struct __attribute__((packed)) API Lamp { int on; };",
                &["API"],
            ),
            ("struct [[nodiscard]] API Lamp { int on; };", &["API"]),
            ("template <class T> class API Lamp { T on; };", &["API"]),
            ("class API Lamp FINAL { int on; };", &["API", "FINAL"]),
            // Which of two names is the class.
            ("class API LED { int on; };", &[]),
            ("class API LED { LED(); };", &["API"]),
            ("class LED API { ~LED(); };", &["API"]),
            ("class api Lamp { int on; };", &[]),
            ("class api Lamp { Lamp(); };", &["api"]),
            ("class api Lamp { void on() { Lamp(); } };", &[]),
            ("class api Lamp { Lamp(); api(); };", &[]),
            ("class A Lamp { int on; };", &[]),
            ("class __api Lamp { int on; };", &["__api"]),
            // No definition.
            ("class API Lamp;", &[]),
            ("struct API Lamp *f(int a) { }", &["Lamp"]),
            ("struct lamp one : 3;", &[]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn an_enum_head_needs_more_than_a_variable_has() {
        assert_macros(&[
            ("enum API Colour { red, green };", &["API"]),
            ("enum API Colour { red };", &[]),
            ("enum class API Colour { red };", &["API"]),
            ("enum struct API Colour { red };", &["API"]),
            ("enum API Colour : int { red };", &["API"]),
            ("enum Colour { red, Q_OBJECT };", &[]),
            ("enum colour pick(int a, int b) { a, b; }", &[]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn a_function_that_returns_a_struct_is_no_class() {
        assert_macros(&[
            ("struct lamp make(int a) { int on; return on; }", &[]),
            ("struct lamp MAKE(int a) { int on; return on; }", &[]),
            ("struct lamp API make(int a) { int on; }", &["API"]),
            ("API struct lamp make(int a) { int on; }", &["API"]),
            ("struct lamp API *make(int a) { int on; }", &["API"]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn a_class_body_gives_the_names_that_start_no_member() {
        assert_macros(&[
            ("class L { Q_OBJECT };", &["Q_OBJECT"]),
            (
                "class L { Q_OBJECT Q_ENUM(X) };",
                &["Q_OBJECT", "Q_ENUM(X)"],
            ),
            ("class L { Q_OBJECT public: int on; };", &["Q_OBJECT"]),
            ("class L { Q_OBJECT friend class F; };", &["Q_OBJECT"]),
            ("class L { Q_OBJECT using B::B; };", &["Q_OBJECT"]),
            ("class L { Q_OBJECT typedef int on; };", &["Q_OBJECT"]),
            ("class L { Q_OBJECT static_assert(1); };", &["Q_OBJECT"]),
            (
                "class L { Q_OBJECT template <class T> T on(); };",
                &["Q_OBJECT"],
            ),
            (
                "class L { Q_OBJECT signals: void on(); };",
                &["Q_OBJECT", "signals:"],
            ),
            (
                "class L { Q_OBJECT\n#if A\nint on;\n#endif\n};",
                &["Q_OBJECT"],
            ),
            (
                "class L { q_enum(X)\n#if A\nint on;\n#endif\n};",
                &["q_enum(X)"],
            ),
            ("class L { lamp_t\n#if A\non;\n#endif\n};", &[]),
            ("class L { room::X public: int on; };", &[]),
            ("class L { L public: int on; };", &[]),
            (
                "class L { Q_ENUM(X) struct F { int on; }; };",
                &["Q_ENUM(X)"],
            ),
            ("class L { Q_OBJECT enum F { on }; };", &["Q_OBJECT"]),
            ("struct { Q_OBJECT };", &["Q_OBJECT"]),
            ("class L { struct { Q_OBJECT }; };", &["Q_OBJECT"]),
            // Labels.
            ("class L { public slots: void on(); };", &["slots"]),
            ("class L { public slots; };", &[]),
            ("class L { public: Q_OBJECT };", &["Q_OBJECT"]),
            ("class L { public: signals: void on(); };", &["signals:"]),
            ("class L { signals: lamp_t on(); };", &["signals:"]),
            (
                "class L { signals: slots: void on(); };",
                &["signals:", "slots:"],
            ),
            ("class L { signals: };", &["signals:"]),
            ("class L { uint32_t : 3; int on; };", &[]),
            ("class L { uint32_t : WIDTH; int on; };", &[]),
            ("class L { uint32_t : WIDTH(3) MORE; int on; };", &[]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn the_specifiers_give_each_name_but_the_type() {
        assert_macros(&[
            ("API void f();", &["API"]),
            ("void API f();", &["API"]),
            ("API lamp_t f();", &["API"]),
            ("lamp_t API f();", &["API"]),
            ("Foo Bar f();", &["Foo"]),
            ("API lamp_t on;", &["API"]),
            ("lamp_t on;", &[]),
            ("API f();", &[]),
            ("API std::string f();", &["API"]),
            ("API lamp_t<int> f();", &["API"]),
            ("lamp_t<int> std::string f();", &[]),
            ("API typename T::type f();", &["API"]),
            ("API decltype(1) f();", &["API"]),
            ("__attribute__((x)) API int f();", &["API"]),
            ("API __attribute__((x)) int f();", &["API"]),
            ("[[nodiscard]] API int f();", &["API"]),
            ("API extern \"C\" int f();", &["API"]),
            ("extern \"C\" { API int f(); }", &["API"]),
            ("namespace a { API int f(); }", &["API"]),
            ("inline namespace a { API int f(); }", &["API"]),
            ("namespace a = b; API int f();", &["API"]),
            ("template <class T> API T f();", &["API"]),
            ("template <int N = {1}> int g(); API int f();", &["API"]),
            ("API union shade f();", &["API"]),
            ("API struct lamp { int on; };", &["API"]),
            ("API enum { on };", &["API"]),
            ("API(1) struct lamp { int on; };", &[]),
            ("API int f() const;", &["API"]),
            ("API int f() const override;", &["API"]),
            ("lamp_t const API f();", &["API"]),
            ("API(1) const int f();", &["API(1)"]),
            ("int g() { } API int f();", &["API"]),
            ("int g[] = {1}; API int f();", &["API"]),
            ("int g = {1} + a b; int c;", &[]),
            ("; API int f();", &["API"]),
            ("{ API int f(); } API int g();", &["API"]),
            // Attributes after the declared name.
            ("API int f() __attribute__((x));", &["API"]),
            ("API lamp_t f() [[x]] { }", &["API"]),
            ("API lamp_t on __attribute__((x)) = 1;", &["API"]),
            ("API lamp_t on __attribute__((x)), off;", &["API"]),
            // Pointers and references.
            ("API lamp_t *f();", &["API"]),
            ("API lamp_t &f();", &["API"]),
            ("lamp_t * API f();", &["API"]),
            ("lamp_t * const API f();", &["API"]),
            ("lamp_t *&API f();", &["API"]),
            ("API(1) char *f();", &["API(1)"]),
            ("API(1) char *on;", &[]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn a_member_without_a_type_gives_each_name_before_it() {
        assert_macros(&[
            ("class L { API L(); };", &["API"]),
            ("class L { API explicit L(int a); };", &["API"]),
            ("class L { API ~L(); };", &["API"]),
            ("class L { API operator bool(); };", &["API"]),
            ("class L { API bool operator==(L o); };", &["API"]),
            ("class L { API lamp_t operator==(L o); };", &["API"]),
            ("class L { API operator new(int a); };", &[]),
            ("class L { API operator delete(int a); };", &[]),
            ("class L { API operator co_await(); };", &[]),
            ("class L { API F(); };", &[]),
            ("API(1) bool operator==(L o);", &["API(1)"]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn a_name_with_arguments_can_be_the_function() {
        assert_macros(&[
            ("API(1) int f();", &["API(1)"]),
            ("API(1) lamp_t f();", &["API(1)"]),
            ("API(1) int on;", &[]),
            ("class L { API(1) int on; };", &["API(1)"]),
            ("API(1)\nOLD(2)\nint f();", &["API(1)", "OLD(2)"]),
            ("API(1) OLD(2) int f();", &["API(1)", "OLD(2)"]),
            ("API(1)\nOLD(2) int f();", &["API(1)", "OLD(2)"]),
            ("OLD API(1) int f();", &["OLD", "API(1)"]),
            ("class L { API OLD(\"x\") L(); };", &["API", "OLD(\"x\")"]),
            ("f(a) int a; { }", &[]),
            ("f(a, b) char *b; { }", &[]),
            ("f(a) int a(); { }", &[]),
            ("int f(int a) FORMAT(1, 2);", &[]),
            ("lamp_t f(int a) FORMAT(1, 2) { }", &[]),
            ("API int f(int a) FORMAT(1, 2);", &[]),
            // A macro around the parameters.
            ("int f P((int a)) { }", &[]),
            ("char *f P((int a)) { }", &[]),
            ("int f P((int a));", &["f"]),
            ("int f P((int a)), g;", &["f"]),
            ("API int f((int a)) { }", &[]),
            ("int f ARGS(a) { }", &[]),
            ("API int ARGS(a) { }", &["API"]),
            ("API int f(a) { }", &["API"]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn only_words_of_the_language_count() {
        assert_macros(&[
            ("// API int f();\nint g();", &[]),
            ("/* API int f(); */ API int g();", &["API"]),
            ("/* { */ API int f();", &["API"]),
            ("/*/ { */ API int f();", &["API"]),
            ("char a[] = \"{\"; API int f();", &["API"]),
            ("char a[] = \"\\\"{\"; API int f();", &["API"]),
            ("char a = '{'; API int f();", &["API"]),
            ("char a[] = R\"x({)\" )x\"; API int f();", &["API"]),
            ("char a[] = u8R\"({)\"; API int f();", &["API"]),
            (
                "char a[] = R\"; int no_parenthesis_here;\nAPI int f();",
                &["API"],
            ),
            ("char a[] = FOR\"\\\"{\"; API int f();", &["API"]),
            ("char a[] = \"{\n;API int f();", &["API"]),
            ("int a = 1'000; API int f();", &["API"]),
            ("int a = 0x1.8p3; API int f();", &["API"]),
            ("\u{feff}#define A {\nAPI int f();", &["API"]),
            ("#define A { \\\n {\nAPI int f();", &["API"]),
            ("#define A { \\\r\n {\r\nAPI int f();", &["API"]),
            ("#define A /* \n { */ {\nAPI int f();", &["API"]),
            ("#define A \"/*\"\nAPI int f();", &["API"]),
            ("#define A // /*\nAPI int f();", &["API"]),
            ("  # define A {\nAPI int f();", &["API"]),
            ("Größe int f();", &["Größe"]),
            ("API(\n#if A\n1\n#endif\n) int f();", &[]),
        ]);
    }

    #[trace("FR-051-AC-73")]
    #[test]
    fn each_branch_of_a_conditional_has_its_own_brackets() {
        for (directive, end) in [
            ("#else", "#endif"),
            ("#elif B", "#endif"),
            ("#elifdef B", "#endif"),
            ("# elifndef B", "# endif"),
        ] {
            for start in ["#if A", "#ifdef A", "#ifndef A"] {
                let source = format!(
                    "class L {{\n{start}\n int f() {{\n{directive}\n int g() {{\n{end}\n }}\n}};\nAPI int h();"
                );
                assert_macros(&[(&source, &["API"])]);
            }
        }
        assert_macros(&[
            // A bracket that has no counterpart ends the reading of its list.
            ("{ API int f();", &[]),
            ("API int f(); { class API L { int on; };", &["API"]),
            ("( } API int f();", &[]),
            (
                "#if A\n#if B\n{\n#else\n{\n#endif\n}\n#else\n#endif\nAPI int f();",
                &[],
            ),
            (
                "int g() {\n#if A\n#if B\n#endif\n}\n#else\n}\n#endif\nAPI int f();",
                &["API"],
            ),
            (
                "int g(\n#if A\nint a)\n#if B\n#endif\n#else\nAPI int b)\n#endif\n;",
                &[],
            ),
        ]);
    }

    /// Each form costs a time in proportion to its length and no stack.
    #[trace("FR-051-AC-73", "FR-051-AC-75")]
    #[test]
    fn long_and_deep_text_is_read() {
        const COUNT: usize = 100_000;
        for (head, part, tail, closing, count) in [
            ("", "class API Lamp { ", "int on; ", "}; ", COUNT),
            ("", "class API L : B { ", "", "}; ", COUNT),
            ("", "class { Q_OBJECT ", "", "}; ", COUNT),
            ("", "namespace a { API int f(); ", "", "} ", COUNT),
            ("class L { ", "API ", "};", "", COUNT),
            ("class L { ", "API(1) ", "};", "", COUNT),
            ("class L { ", "a: ", "int on; };", "", COUNT),
            ("class ", "API ", "Lamp { int on; };", "", COUNT),
            ("", "API ", "int f();", "", COUNT),
            ("int *", "API ", "f();", "", COUNT),
            ("", "API int f() { { ", "", "} } ", 1),
            ("", "a<", ";", "", 0),
            ("", "a<(){} ", "", "", 0),
            ("", "struct a : ", "", "", 0),
            ("", "template <", "", "", 0),
            ("class L { ", "a: ", "1; };", "", 0),
            ("class L { ", "a ", "; };", "", COUNT - 2),
            ("", "#if A\n{\n", "", "", 0),
            ("", "R\"", "", "", 0),
        ] {
            let source = [head, &part.repeat(COUNT), tail, &closing.repeat(COUNT)].concat();
            assert_eq!(find(&source).len(), count, "{head}{part}{tail}{closing}");
        }
    }
}
