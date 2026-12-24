//! Go marker calls that bind nothing (FR-051-AC-108).
//!
//! The binder reads the calls that a `go_call` form matches whole. This module
//! reports the others: a call through the name that the form's `template` calls,
//! with an argument that cannot be read, and a marker call outside every test.

use ix_trace_rs::implements;
use regex::Regex;

use super::{SymbolExtraction, UnreadCall};
use crate::traceability::{SourceLanguage, TraceMarkerSyntax, TraceabilityModel};

/// Why a marker call binds nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CallProblem {
    /// An argument of a call in a test is no literal id.
    NotLiteral,
    /// The call stands in no test.
    NotEvidence,
}

/// One marker call that binds nothing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallFinding {
    /// Repo-relative source path.
    pub path: String,
    /// 1-based line of the call.
    pub line: usize,
    /// The function around the call, none for a call outside every function.
    pub function: Option<String>,
    pub problem: CallProblem,
    /// The first argument that cannot be read, or the call.
    pub cause: String,
    /// Module-declared form name.
    pub form: String,
}

/// One declared `go_call` form.
struct CallForm<'m> {
    name: &'m str,
    /// The name that its template calls.
    callee: &'m str,
    pattern: Regex,
}

impl CallForm<'_> {
    fn matches(&self, call: &str) -> bool {
        self.pattern
            .find_iter(call)
            .any(|found| found.range() == (0..call.len()))
    }
}

/// The name that a call `text` calls: a name, plain or dotted, before `(`.
pub(crate) fn callee(text: &str) -> Option<&str> {
    let (name, _) = text.trim_start().split_once('(')?;
    let is_name = |part: &str| {
        !part.is_empty()
            && !part.starts_with(char::is_numeric)
            && part.chars().all(|c| c == '_' || c.is_alphanumeric())
    };
    name.split('.').all(is_name).then_some(name)
}

/// Every marker call of `extraction` that binds nothing, ordered by place.
#[implements("FR-051-AC-108")]
pub(super) fn findings(
    extraction: &SymbolExtraction,
    model: &TraceabilityModel,
) -> Vec<CallFinding> {
    let markers = model.trace_tags.markers.iter();
    let forms: Vec<CallForm> = markers
        .filter(|form| form.syntax == Some(TraceMarkerSyntax::GoCall))
        .filter_map(|form| {
            Some(CallForm {
                name: &form.name,
                callee: callee(form.template.as_deref()?)?,
                pattern: Regex::new(&form.pattern).ok()?,
            })
        })
        .collect();
    if forms.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let go_symbols = extraction.symbols.iter();
    for symbol in go_symbols.filter(|symbol| symbol.language == SourceLanguage::Go) {
        let is_test = symbol.kind.binds_trace_ids();
        for call in &symbol.body_calls {
            let function = Some(symbol.qualified_name.as_str());
            let finding = readable(&forms, &symbol.path, function, is_test, call);
            found.extend(finding);
        }
    }
    let files = extraction.files.iter();
    for file in files.filter(|file| file.language == SourceLanguage::Go) {
        for call in &file.unattached_calls {
            found.extend(readable(&forms, &file.path, None, false, call));
        }
        for call in &file.unread_calls {
            found.extend(unread(&forms, &file.path, call));
        }
    }
    found.sort();
    found
}

/// The finding for a call that a form could match.
fn readable(
    forms: &[CallForm],
    path: &str,
    function: Option<&str>,
    is_test: bool,
    call: &super::SourceAttribute,
) -> Option<CallFinding> {
    let matched = forms.iter().find(|form| form.matches(&call.text));
    if is_test && matched.is_some() {
        return None;
    }
    let called = callee(&call.text)?;
    let form = matched.or_else(|| forms.iter().find(|form| form.callee == called))?;
    Some(CallFinding {
        path: path.to_owned(),
        line: call.line,
        function: function.map(str::to_owned),
        problem: problem(is_test),
        cause: if is_test {
            refused_argument(form, &call.text)
        } else {
            call.text.clone()
        },
        form: form.name.to_owned(),
    })
}

/// The finding for a call that no form can match.
fn unread(forms: &[CallForm], path: &str, call: &UnreadCall) -> Option<CallFinding> {
    let form = forms.iter().find(|form| form.callee == call.callee)?;
    Some(CallFinding {
        path: path.to_owned(),
        line: call.line,
        function: call.function.clone(),
        problem: problem(call.is_in_test),
        cause: call.cause.clone(),
        form: form.name.to_owned(),
    })
}

fn problem(is_test: bool) -> CallProblem {
    if is_test {
        CallProblem::NotLiteral
    } else {
        CallProblem::NotEvidence
    }
}

/// The first string of the canonical `call` that `form` does not take as the only
/// one, or the whole call.
fn refused_argument(form: &CallForm, call: &str) -> String {
    // The adapter writes no quote inside a string.
    let head = call.split('"').next().unwrap_or_default();
    let mut strings = call.split('"').skip(1).step_by(2);
    strings
        .find(|value| !form.matches(&format!("{head}\"{value}\")")))
        .map_or_else(|| call.to_owned(), |value| format!("\"{value}\""))
}
