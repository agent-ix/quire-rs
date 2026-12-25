#![no_main]
//! NFR-011 fuzz target — a source file through its language adapter and the
//! trace binder. The first byte selects the language, the rest is the file.
//!
//! The file is recorded or named by a diagnostic, every symbol lies inside it,
//! every id a symbol claims stands in the file, only evidence symbols verify
//! and only production symbols implement, and a second run answers the same.

#[path = "../support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use ix_trace_rs::trace;
use libfuzzer_sys::fuzz_target;
use quire_rs::symbols::{extract_file, trace::bind, SymbolKind};
use quire_rs::traceability::{
    SourceLanguage, TraceMarkerForm, TraceMarkerSyntax, TraceabilityModel,
};

const FILES: [(SourceLanguage, &str); 13] = [
    (SourceLanguage::Rust, "a.rs"),
    (SourceLanguage::Python, "test_a.py"),
    (SourceLanguage::Typescript, "a.test.ts"),
    (SourceLanguage::Typescript, "a.test.tsx"),
    (SourceLanguage::Shell, "scripts/audits/a.sh"),
    (SourceLanguage::C, "a.c"),
    (SourceLanguage::C, "a.h"),
    (SourceLanguage::Cpp, "a.cpp"),
    (SourceLanguage::Qsl, "a.native"),
    (SourceLanguage::Ada, "a.adb"),
    (SourceLanguage::Csharp, "ATests.cs"),
    (SourceLanguage::Java, "ATest.java"),
    (SourceLanguage::Go, "a_test.go"),
];

fn form(
    language: SourceLanguage,
    syntax: Option<TraceMarkerSyntax>,
    pattern: &str,
) -> TraceMarkerForm {
    TraceMarkerForm {
        syntax,
        name: format!("{}-form", language.as_str()),
        language,
        pattern: pattern.to_string(),
        template: (syntax == Some(TraceMarkerSyntax::GoCall))
            .then(|| "trace(t, {ids})".to_string()),
        entry_paths: (language == SourceLanguage::Shell)
            .then(|| vec!["scripts/audits/**/*.sh".to_string()]),
    }
}

fn model() -> &'static TraceabilityModel {
    static MODEL: OnceLock<TraceabilityModel> = OnceLock::new();
    MODEL.get_or_init(|| {
        use SourceLanguage::{Ada, Cpp, Csharp, Go, Java, Python, Qsl, Rust, Shell, Typescript, C};
        let comment = Some(TraceMarkerSyntax::Comment);
        let mut model = TraceabilityModel::default();
        model.trace_tags.markers = vec![
            form(Rust, None, r"#\[trace\(([^)]*)\)\]"),
            form(Python, None, r"@pytest\.mark\.trace\(([^)]*)\)"),
            form(Typescript, None, r"\btrace\(([^)]*)\)"),
            form(Shell, comment, r"#\s*trace:\s*(.+)$"),
            form(C, comment, r"trace:\s*([A-Za-z0-9, -]+)"),
            form(Cpp, comment, r"trace:\s*([A-Za-z0-9, -]+)"),
            form(Ada, None, r"--\s*trace:\s*([A-Za-z0-9, -]+)"),
            form(Go, comment, r"\A//\s*trace:\s*([A-Za-z0-9, -]+)\z"),
            form(Go, Some(TraceMarkerSyntax::GoCall), r"\Atrace\((.*)\)\z"),
            form(
                Csharp,
                Some(TraceMarkerSyntax::CsharpAttribute),
                r"\ATrace\((.*)\)\z",
            ),
            form(
                Java,
                Some(TraceMarkerSyntax::JavaAnnotation),
                r"\A@Trace\((.*)\)\z",
            ),
        ];
        model.trace_tags.implements = vec![
            form(
                Rust,
                Some(TraceMarkerSyntax::RustAttribute),
                r"#\[implements\(([^)]*)\)\]",
            ),
            form(
                Python,
                Some(TraceMarkerSyntax::PythonDecorator),
                r"\A@implements\(([^)]*)\)",
            ),
            form(
                Typescript,
                Some(TraceMarkerSyntax::TypescriptWrapper),
                r"\Aimplementing\(([^)]*)\)",
            ),
        ];
        model.trace_tags.formalizes = vec![form(Qsl, comment, r"^//\s*formalizes:\s*(.*)$")];
        let healthy = extract_file(
            "a.rs",
            Rust,
            "#[trace(\"FR-001\")]\n#[test]\nfn a() { assert!(true); }\n",
        );
        assert_eq!(
            bind(&healthy, &model)
                .backed_trace_ids()
                .into_iter()
                .collect::<Vec<_>>(),
            ["FR-001"],
            "a real marker must bind"
        );
        let mut unbound = Vec::new();
        for (language, path, seed) in [
            (
                Ada,
                "a.adb",
                include_str!("../corpus/fuzz_extract_symbols/ada-markers"),
            ),
            (
                Csharp,
                "ATests.cs",
                include_str!("../corpus/fuzz_extract_symbols/csharp-markers"),
            ),
            (
                Java,
                "ATest.java",
                include_str!("../corpus/fuzz_extract_symbols/java-markers"),
            ),
            (
                Go,
                "a_test.go",
                include_str!("../corpus/fuzz_extract_symbols/go-markers"),
            ),
        ] {
            // The first byte is the selector, not source.
            let extraction = extract_file(path, language, &seed[1..]);
            let graph = bind(&extraction, &model);
            if !graph.backed_trace_ids().into_iter().eq(["FR-001-AC-1"]) {
                unbound.push(path);
            }
        }
        assert_eq!(unbound, [""; 0], "every seed must bind");
        model
    })
}

fn judge(language: SourceLanguage, path: &str, source: &str) {
    let extraction = extract_file(path, language, source);
    assert!(
        extraction.files.len() == 1 || !extraction.diagnostics.is_empty(),
        "the file vanished without a word"
    );
    let lines = source.split('\n').count();
    let mut kinds: BTreeMap<&str, Vec<SymbolKind>> = BTreeMap::new();
    for symbol in &extraction.symbols {
        assert!(
            1 <= symbol.leading_line
                && symbol.leading_line <= symbol.line
                && symbol.line <= symbol.end_line
                && symbol.end_line <= lines
                && 1 <= symbol.column,
            "{symbol:?} is not inside a file of {lines} lines"
        );
        kinds.entry(&symbol.id).or_default().push(symbol.kind);
    }

    let graph = bind(&extraction, model());
    for relation in &graph.verifies {
        let owners = &kinds[relation.symbol_id.as_str()];
        assert!(owners.iter().all(|k| k.binds_trace_ids()), "{relation:?}");
        assert!(source.contains(&relation.trace_id), "{relation:?}");
    }
    for relation in &graph.implements {
        let owners = &kinds[relation.symbol_id.as_str()];
        assert!(
            owners.iter().all(|k| k.carries_implements()),
            "{relation:?}"
        );
        assert!(source.contains(&relation.trace_id), "{relation:?}");
    }

    let again = extract_file(path, language, source);
    assert_eq!(again, extraction, "extraction is not deterministic");
    assert_eq!(bind(&again, model()), graph, "binding is not deterministic");
}

#[trace("NFR-019-AC-3")]
fuzz_target!(|data: &[u8]| {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let Ok(source) = std::str::from_utf8(rest) else {
        return;
    };
    let (language, path) = FILES[usize::from(selector) % FILES.len()];
    support::on_large_stack(|| judge(language, path, source));
});
