//! FR-099 for Go. Its extractor is opt-in.

use super::*;

const PUMP: &str = "package pump\n\n//ix:implements FR-001-AC-1\nfunc Start() {\n\ton()\n}\n";

#[cfg(not(feature = "go-symbols"))]
#[trace("FR-099-AC-30")]
#[test]
fn a_go_file_without_its_extractor_is_not_analyzed() {
    let report = run(&[], &[("pump/pump.go", PUMP)]);
    let file = &report.changed_files[0];
    assert_eq!(file.status, FileAnalysisStatus::LanguageNotInBuild);
    assert_eq!(file.language.as_deref(), Some("go"));
    assert!(!report.selection_complete);
}

#[cfg(feature = "go-symbols")]
mod with_extractor {
    use super::*;

    const MODULE: (&str, &str) = ("go.mod", "module example.com/plant // plant\n\ngo 1.25.0\n");

    fn tests(id: &str) -> String {
        format!("package pump\n\nfunc TestStart(t *testing.T) {{\n\tixtrace.Verifies(t, \"{id}\")\n\tStart()\n}}\n")
    }

    /// The filter of the one test, and why it has none.
    fn filter(files: Files, path: &str, source: &str) -> (Option<String>, String) {
        let head = [files, &[(path, source)]].concat();
        let report = run(files, &head);
        assert_eq!(report.selected_tests.len(), 1, "{path}: {report:?}");
        let test = &report.selected_tests[0];
        let row = serde_json::to_value(test).unwrap();
        let kind = test.filter.as_str().map_or("inexpressible", |_| "go_test");
        assert_eq!(row["filter_kind"], kind);
        assert_eq!(row.get("not_runnable").is_some(), kind != "go_test");
        let filter = test.filter.as_str().map(str::to_owned);
        (filter, test.not_runnable.clone().unwrap_or_default())
    }

    #[trace("FR-099-AC-30", "FR-099-AC-31")]
    #[test]
    fn a_changed_function_selects_the_tests_of_its_id() {
        let tests = tests("FR-001-AC-1");
        let twin = "package pump\n\n//ix:implements FR-001-AC-1\nfunc (p *Pump) Prime() {}\n";
        let base = PUMP.replace("on()", "off()");
        let rest = [
            MODULE,
            ("pump/pump_test.go", tests.as_str()),
            ("pump/prime.go", twin),
        ];
        let report = run(
            &[&rest[..], &[("pump/pump.go", &base)]].concat(),
            &[&rest[..], &[("pump/pump.go", PUMP)]].concat(),
        );
        assert_eq!(report.changed_files[0].status, FileAnalysisStatus::Analyzed);
        assert_eq!(selected(&report), [("pump/pump_test.go", "TestStart")]);
        assert_eq!(
            report.selected_tests[0].filter,
            TestFilter::GoTest("./pump -run '^TestStart$'".into())
        );
        assert_eq!(report.related_implementations.len(), 1);
        assert_eq!(report.related_implementations[0].name, "Pump.Prime");
        assert_eq!(unlinked(&report), [""; 0]);
        assert_eq!(report.findings, []);
    }

    #[trace("FR-099-AC-30")]
    #[test]
    fn a_wrong_id_in_a_tag_is_a_finding_and_an_id_that_is_data_is_not() {
        for (id, is_wrong) in [("FR-001-AC-1", false), ("FR-009-AC-1", true)] {
            let source = tests(id).replace("Start()\n", "t.Log(\"FR-008-AC-1\")\n");
            let report = run(&[MODULE], &[MODULE, ("pump/pump_test.go", &source)]);
            assert_eq!(selected(&report), [("pump/pump_test.go", "TestStart")]);
            let expected = [("TestStart", "FR-009-AC-1", RevisionSide::Head)];
            assert_eq!(unresolved(&report), expected[..usize::from(is_wrong)]);
            assert_eq!(non_binding(&report), [("", ""); 0]);

            let source = PUMP.replace("FR-001-AC-1", id);
            let report = run(&[MODULE], &[MODULE, ("pump/pump.go", &source)]);
            let expected = [("Start", "FR-009-AC-1", RevisionSide::Head)];
            assert_eq!(unresolved(&report), expected[..usize::from(is_wrong)]);
        }
    }

    #[trace("FR-099-AC-30")]
    #[test]
    fn a_marker_call_that_binds_nothing_is_a_finding() {
        let split = tests("FR-001-AC-1\",\n\t\t\"FR-001-AC-2\", other, \"");
        let split = split.replace(", \"\")", ")");
        let report = run(&[MODULE], &[MODULE, ("pump/pump_test.go", &split)]);
        assert_eq!(
            non_binding(&report),
            [("TestStart", "FR-001-AC-1"), ("TestStart", "FR-001-AC-2")],
            "{split}"
        );
        // A changed implementation looks the id up, and the unread tag could name its test.
        let report = run(
            &[MODULE, ("pump/pump_test.go", &split)],
            &[
                MODULE,
                ("pump/pump_test.go", &split),
                ("pump/pump.go", PUMP),
            ],
        );
        let mut findings = report.findings.iter();
        assert!(
            findings.any(|finding| matches!(finding, ImpactFinding::UnreadTestTag { .. })),
            "{report:?}"
        );
    }

    #[trace("FR-099-AC-30")]
    #[test]
    fn unlinked_symbols_values_and_init_functions_are_told_apart() {
        let source = "package pump\n\nvar rate = 3\n\nfunc init() { a() }\n\n//ix:implements FR-001-AC-2\nfunc init() { b() }\n\nfunc Stop() {}\n";
        let report = run(&[MODULE], &[MODULE, ("pump/pump.go", source)]);
        assert_eq!(unlinked(&report), ["Stop", "init"]);
        let ids = |line: usize| {
            let mut symbols = report.changed_symbols.iter();
            let symbol = symbols.find(|symbol| symbol.lines.start == line).unwrap();
            (symbol.name.as_str(), symbol.implemented_ids.clone())
        };
        assert_eq!(ids(5), ("init", vec![]));
        assert_eq!(ids(8), ("init", vec!["FR-001-AC-2".to_owned()]));
        let mut open = report.unmapped_changes.iter().map(|change| change.lines);
        assert!(
            open.any(|lines| (lines.start..=lines.end).contains(&3)),
            "{report:?}"
        );
    }

    #[trace("FR-099-AC-30")]
    #[test]
    fn a_generated_file_is_read_and_never_unlinked() {
        let mark = "// Code generated by gen. DO NOT EDIT.\n\n";
        let code = format!("{mark}package pump\n\nfunc Stop() {{}}\n");
        let test = format!("{mark}{}", tests("FR-001-AC-1"));
        let report = run(
            &[MODULE],
            &[
                MODULE,
                ("pump/stop.go", &code),
                ("pump/stop_test.go", &test),
            ],
        );
        assert_eq!(unlinked(&report), [""; 0]);
        assert_eq!(report.changed_symbols.len(), 2);
        // Nothing accounts for the changed code of a generated file.
        let mut open = report.unmapped_changes.iter();
        assert!(
            open.any(|change| change.path == "pump/stop.go"
                && (change.lines.start..=change.lines.end).contains(&5)),
            "{report:?}"
        );
        assert_eq!(selected(&report), [("pump/stop_test.go", "TestStart")]);
        for file in &report.changed_files {
            assert_eq!(file.status, FileAnalysisStatus::Analyzed);
        }
    }

    #[trace("FR-099-AC-30", "FR-099-AC-32")]
    #[test]
    fn the_callers_of_a_changed_generated_function_are_searched() {
        let code =
            "// Code generated by gen. DO NOT EDIT.\n\npackage pump\n\nfunc Query() {\n\ton()\n}\n";
        let caller = "package pump\n\n//ix:implements FR-001-AC-1\nfunc Run() { Query() }\n";
        let test = tests("FR-001-AC-1").replace("\tStart()\n", "");
        let files = [
            MODULE,
            ("pump/query.go", code),
            ("pump/run.go", caller),
            ("pump/run_test.go", &test),
        ];
        let change = FileChange {
            path: "pump/query.go".into(),
            base: None,
            head: Some(LineRange { start: 6, end: 6 }),
        };
        let report = run_with(
            verifies_forms(),
            &files,
            &files,
            Some(vec![change]),
            Some(1),
        );
        assert_eq!(unlinked(&report), [""; 0]);
        assert_eq!(callers(&report, "Query"), (vec!["Run"], vec![]));
        assert_eq!(selected(&report), [("pump/run_test.go", "TestStart")]);
        let lines: Vec<_> = report.unmapped_changes.iter().map(|c| c.lines).collect();
        assert_eq!(lines, [LineRange { start: 6, end: 6 }]);
    }

    #[trace("FR-099-AC-23")]
    #[test]
    fn an_id_in_a_go_mod_comment_leaves_the_selection_complete() {
        let module = (MODULE.0, "// FR-001-AC-1\nmodule example.com/plant\n");
        let tests = tests("FR-001-AC-1");
        let files = [
            module,
            ("pump/pump_test.go", tests.as_str()),
            ("pump/pump.go", PUMP),
        ];
        // The line inside `Start`, so that nothing else is left open.
        let change = FileChange {
            path: "pump/pump.go".into(),
            base: None,
            head: Some(LineRange { start: 5, end: 5 }),
        };
        let report = run_with(verifies_forms(), &files, &files, Some(vec![change]), None);
        assert_eq!(report.findings, []);
        assert_eq!(selected(&report), [("pump/pump_test.go", "TestStart")]);
        assert!(report.selection_complete, "{report:?}");
    }

    #[trace("FR-099-AC-23")]
    #[test]
    fn an_id_in_another_mod_file_is_reported() {
        for path in ["pump/limits.mod", "pump/plant.go.mod"] {
            let report = run(
                &[MODULE],
                &[MODULE, (path, "// FR-001-AC-1\n"), ("pump/pump.go", PUMP)],
            );
            assert!(
                report
                    .findings
                    .contains(&ImpactFinding::UnsupportedSource { path: path.into() }),
                "{report:?}"
            );
            assert!(!report.selection_complete, "{report:?}");
        }
    }

    #[trace("FR-099-AC-30")]
    #[test]
    fn a_file_that_the_go_command_ignores_is_not_analyzed() {
        for path in ["vendor/a/a.go", "pump/testdata/a.go", "pump/_a.go"] {
            let report = run(&[MODULE], &[MODULE, (path, PUMP)]);
            assert_eq!(
                report.changed_files[0].status,
                FileAnalysisStatus::Unreadable,
                "{path}"
            );
            assert_eq!(report.changed_symbols.len(), 0, "{path}");
            assert!(
                report.findings.iter().any(|finding| matches!(
                    finding,
                    ImpactFinding::ExtractionUnavailable { reason, .. }
                        if reason.contains("the go command ignores")
                )),
                "{report:?}"
            );
        }
    }

    #[trace("FR-099-AC-31")]
    #[test]
    fn a_filter_runs_one_test_of_its_kind_in_its_module() {
        let tests = tests("FR-001-AC-1");
        let bench = "package pump\n\nfunc BenchmarkStart(b *testing.B) {}\n";
        let fuzz = "package pump\n\nfunc FuzzStart(f *testing.F) {}\n";
        let tool = ("tools/go.mod", "module example.com/tools\n\ngo 1.22\n");
        let spaced = ("my tools/go.mod", "module example.com/tools\n");
        let ignored = ("testdata/go.mod", "module example.com/data\n");
        for (modules, path, source, expected) in [
            (
                &[MODULE][..],
                "pump/pump_test.go",
                tests.as_str(),
                "./pump -run '^TestStart$'",
            ),
            (
                &[MODULE, ignored],
                "pump_test.go",
                &tests,
                "./ -run '^TestStart$'",
            ),
            (
                &[MODULE],
                "a/b/b_test.go",
                bench,
                "./a/b -run '^$' -bench '^BenchmarkStart$'",
            ),
            (&[MODULE], "a/a_test.go", fuzz, "./a -run '^FuzzStart$'"),
            (
                &[tool],
                "tools/a/a_test.go",
                &tests,
                "-C tools ./a -run '^TestStart$'",
            ),
            (
                &[MODULE, tool],
                "a/a_test.go",
                &tests,
                "-C . ./a -run '^TestStart$'",
            ),
            (
                &[MODULE, tool],
                "tools/a_test.go",
                &tests,
                "-C tools ./ -run '^TestStart$'",
            ),
            (
                &[spaced],
                "my tools/a_test.go",
                &tests,
                "-C 'my tools' ./ -run '^TestStart$'",
            ),
        ] {
            let found = filter(modules, path, source);
            assert_eq!(found, (Some(expected.to_owned()), String::new()), "{path}");
        }
    }

    #[trace("FR-099-AC-31")]
    #[test]
    fn a_build_constraint_adds_its_tags_or_names_the_term_that_prevents_the_run() {
        for (constraint, tags) in [
            ("integration", "-tags=integration "),
            ("a || b", "-tags=a "),
            ("go1.24", ""),
        ] {
            let source = format!("//go:build {constraint}\n\n{}", tests("FR-001-AC-1"));
            let (found, _) = filter(&[MODULE], "pump/pump_test.go", &source);
            let expected = format!("{tags}./pump -run '^TestStart$'");
            assert_eq!(found, Some(expected), "{constraint}");
        }
        for (constraint, term) in [
            ("linux", "linux"),
            ("!cgo && race", "race"),
            ("go1.99", "go1.99"),
            ("a && !a", "a && !a"),
        ] {
            let source = format!("//go:build {constraint}\n\n{}", tests("FR-001-AC-1"));
            let (found, reason) = filter(&[MODULE], "pump/pump_test.go", &source);
            assert_eq!(found, None, "{constraint}");
            assert!(reason.contains(term), "{constraint}: {reason}");
        }
        let source = tests("FR-001-AC-1");
        let (found, reason) = filter(&[MODULE], "pump/x_windows_test.go", &source);
        assert_eq!(found, None);
        assert!(reason.contains("windows"), "{reason}");
        let (found, reason) = filter(&[], "pump/pump_test.go", &source);
        assert_eq!(found, None);
        assert!(reason.contains("go.mod"), "{reason}");
    }

    /// The Go files around a changed, unlinked `Start` or `Pump.Start`.
    fn called(caller_path: &str, caller: &str, depth: usize) -> ImpactReport {
        let pump = "package pump\n\ntype Pump struct{}\n\nfunc Start() {\n\ton()\n}\n\nfunc (p *Pump) Start() {\n\ton()\n}\n\ntype Starter interface{ Start() }\n";
        let test = tests("FR-001-AC-1").replace("\tStart()\n", "");
        let files = [
            MODULE,
            ("tools/go.mod", "module example.com/plant/tools\n"),
            ("pump/pump.go", pump),
            ("line/line_test.go", &test),
            (caller_path, caller),
            // Another language with the same names.
            ("src/lib.rs", "pub fn run() { Start(); }\n"),
        ];
        let changes = [5, 9].map(|line| FileChange {
            path: "pump/pump.go".into(),
            base: None,
            head: Some(LineRange {
                start: line,
                end: line + 1,
            }),
        });
        run_with(
            verifies_forms(),
            &files,
            &files,
            Some(changes.to_vec()),
            Some(depth),
        )
    }

    /// The linked callers and the unresolved calls of the changed symbol `name`.
    fn callers<'r>(report: &'r ImpactReport, name: &str) -> (Vec<&'r str>, Vec<&'r str>) {
        let mut searches = report.caller_searches.iter();
        let search = searches
            .find(|search| search.changed_symbol == name)
            .unwrap();
        assert_eq!(search.status, CallerSearchStatus::Searched);
        let linked = search.linked_callers.iter().map(|c| c.symbol.as_str());
        let open = search.unresolved_calls.iter().map(|c| c.callee.as_str());
        (linked.collect(), open.collect())
    }

    const LINKED: &str = "//ix:implements FR-001-AC-1\n";

    #[trace("FR-099-AC-32")]
    #[test]
    fn a_plain_or_qualified_call_finds_its_function() {
        let same = format!("package pump\n\n{LINKED}func Run() {{ Start() }}\n");
        let import = "import \"example.com/plant/pump\"";
        let other =
            format!("package line\n\n{import}\n\n{LINKED}func Run() {{ go pump.Start() }}\n");
        let alias = other
            .replace("import ", "import p ")
            .replace("go pump.", "defer p.");
        let generic = same.replace("Start()", "Start[int]()");
        let external = other.replace("package line", "package pump_test");
        for (path, source) in [
            ("pump/run.go", &same),
            ("line/run.go", &other),
            ("line/run.go", &alias),
            ("pump/run.go", &generic),
            ("pump/run_test.go", &external),
        ] {
            let report = called(path, source, 1);
            assert_eq!(callers(&report, "Start"), (vec!["Run"], vec![]), "{source}");
            assert_eq!(selected(&report), [("line/line_test.go", "TestStart")]);
            let test = &report.selected_tests[0];
            let ImpactReason::CallerFollowing { call_path, .. } = &test.reasons[0] else {
                panic!("{:?}", test.reasons);
            };
            let from = format!("{path}::Run");
            assert_eq!(call_path, &[from.as_str(), "pump/pump.go::Start"]);
        }
        let deep = format!(
            "package pump\n\n{LINKED}func Run() {{ step() }}\n\nfunc step() {{ Start() }}\n"
        );
        let report = called("pump/run.go", &deep, 2);
        assert_eq!(callers(&report, "Start"), (vec!["Run"], vec![]));
    }

    #[trace("FR-099-AC-32")]
    #[test]
    fn a_method_call_resolves_where_the_function_writes_the_type() {
        for function in [
            "func (q *Pump) Run() { q.Start() }",
            "func Run(q Pump) { q.Start() }",
            "func Run(a, q *Pump) { func() { q.Start() }() }",
            "func Run() { q := Pump{}; q.Start() }",
            "func Run() { a, q := 1, &Pump{}; q.Start() }",
            "func Run() { q := new(Pump); q.Start() }",
            "func Run() { var q *Pump; q.Start() }",
            "func Run() { var q = &Pump{}; q.Start() }",
            "func Run() { if q := (Pump{}); ok { }; q := Pump{}; q.Start() }",
        ] {
            let source = format!("package pump\n\n{LINKED}{function}\n");
            let report = called("pump/run.go", &source, 1);
            let (linked, open) = callers(&report, "Pump.Start");
            assert_eq!(linked.len(), 1, "{function}");
            assert_eq!(open, [""; 0], "{function}");
            // The plain function of the same name has no caller.
            assert_eq!(callers(&report, "Start").0, [""; 0], "{function}");
        }
    }

    #[trace("FR-099-AC-32")]
    #[test]
    fn every_other_call_resolves_to_nothing_and_is_listed() {
        let import = |path: &str| format!("import {path}\n\n");
        let own = import("\"example.com/plant/pump\"");
        for (path, package, imports, function) in [
            ("pump/a_test.go", "pump_test", "", "func Run() { Start() }"),
            ("pump/a.go", "pump", "", "func Run(q Starter) { q.Start() }"),
            (
                "pump/a.go",
                "pump",
                "",
                "func Run() { var q Starter = &Pump{}; q.Start() }",
            ),
            ("pump/a.go", "pump", "", "func Run() { f := Start; f() }"),
            (
                "pump/a.go",
                "pump",
                "",
                "func Run(Start func()) { Start() }",
            ),
            (
                "pump/a.go",
                "pump",
                "",
                "func Run() { for _, Start := range all { Start() } }",
            ),
            (
                "pump/a.go",
                "pump",
                "",
                "type Rig struct{ Pump }\n\nfunc Run(r Rig) { r.Start() }",
            ),
            (
                "pump/a.go",
                "pump",
                "",
                "func Run() { type Pump struct{ Rig }; q := Pump{}; q.Start() }",
            ),
            (
                "pump/a.go",
                "pump",
                "",
                "func Run(q *Pump) { switch q := q.(type) { case Starter: q.Start() } }",
            ),
            ("pump/a.go", "pump", "", "func Run() { find().Start() }"),
            (
                "pump/a.go",
                "pump",
                "",
                "var shared = &Pump{}\n\nfunc Run() { shared.Start() }",
            ),
            (
                "line/a.go",
                "line",
                &import(". \"example.com/plant/pump\""),
                "func Run() { Start() }",
            ),
            (
                "line/a.go",
                "line",
                &import("\"example.com/other/pump\""),
                "func Run() { pump.Start() }",
            ),
            // The other module holds a folder below the path of this one.
            ("tools/a.go", "tools", &own, "func Run() { pump.Start() }"),
            ("pump/a.go", "pump", "", "var limit = Start()"),
            (
                "pump/a.go",
                "pump",
                "",
                "var _ = Describe(\"pump\", func() { Start() })",
            ),
            (
                "line/a.go",
                "line",
                &own,
                "var cmd = &cobra.Command{Run: func() { pump.Start() }}",
            ),
            (
                "line/a.go",
                "line",
                &own,
                "func Run(pump Starter) { pump.Start() }",
            ),
        ] {
            let (before, function) = match function.rsplit_once("\n\n") {
                Some((before, function)) => (format!("{before}\n\n"), function),
                None => (String::new(), function),
            };
            let source = format!("package {package}\n\n{imports}{before}{LINKED}{function}\n");
            let report = called(path, &source, 1);
            for name in ["Start", "Pump.Start"] {
                let (linked, open) = callers(&report, name);
                assert_eq!(linked, [""; 0], "{name}: {source}");
                assert_eq!(open.len(), 1, "{name}: {source}");
            }
            assert_eq!(selected(&report), [("", ""); 0], "{source}");
            assert!(!report.selection_complete);
        }
    }
}
