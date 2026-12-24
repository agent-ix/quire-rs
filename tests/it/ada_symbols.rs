//! Ada and SPARK source-symbol extraction and tag binding (FR-051 Ada adapter).

use ix_trace_rs::trace;
use quire_rs::symbols::trace::bind;
use quire_rs::symbols::{extract_file, extract_tree, SymbolExtraction, SymbolKind};
use quire_rs::traceability::{SourceLanguage, TraceabilityModel};
use serde_json::json;

fn model() -> TraceabilityModel {
    let form = |name: &str, word: &str| {
        json!({"name": name, "language": "ada", "template": format!("--  {word}: {{ids}}"),
            "pattern": format!(r"--\s*{word}:\s*(FR-[0-9]+-AC-[0-9]+)")})
    };
    serde_json::from_value(json!({"trace_tags": {
        "markers": [form("ada-verifies", "Verifies")],
        "implements": [form("ada-implements", "Implements")],
    }}))
    .expect("Ada marker model")
}

fn extract(path: &str, source: &str) -> SymbolExtraction {
    extract_file(path, SourceLanguage::Ada, source)
}

fn listed(extraction: &SymbolExtraction) -> Vec<(&str, SymbolKind)> {
    extraction
        .symbols
        .iter()
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.kind))
        .collect()
}

fn verified(extraction: &SymbolExtraction) -> Vec<(String, String)> {
    bind(extraction, &model())
        .verifies
        .into_iter()
        .map(|relation| (relation.symbol, relation.trace_id))
        .collect()
}

fn implemented(extraction: &SymbolExtraction) -> Vec<(String, String)> {
    bind(extraction, &model())
        .implements
        .into_iter()
        .map(|relation| (relation.symbol, relation.trace_id))
        .collect()
}

fn pair(symbol: &str, id: &str) -> (String, String) {
    (symbol.to_owned(), id.to_owned())
}

const SPEC: &str = "\
with Ada.Text_IO;

--  Implements: FR-001-AC-1
package Lamps.Control with SPARK_Mode is

   --  Implements: FR-001-AC-2
   procedure Switch (On : Boolean)
     with Pre => On;

   function Is_On return Boolean is (True);

   generic
      type T is private;
   procedure Swap (A, B : in out T);

   --  Verifies: FR-001-AC-9
   procedure Test_Declared_Only;

   procedure Reset is null;

   protected type Guard is
      entry Wait;
   end Guard;

end Lamps.Control;
";

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn packages_and_subprograms_of_a_specification_are_read_and_implement() {
    let extraction = extract("src/lamps-control.ads", SPEC);
    assert_eq!(extraction.diagnostics, Vec::new());
    use SymbolKind::{Container, Function};
    assert_eq!(
        listed(&extraction),
        [
            ("Lamps.Control", Container),
            ("Lamps.Control.Switch", Function),
            ("Lamps.Control.Is_On", Function),
            ("Lamps.Control.Swap", Function),
            ("Lamps.Control.Test_Declared_Only", Function),
            ("Lamps.Control.Reset", Function),
            ("Lamps.Control.Guard", Container),
            ("Lamps.Control.Guard.Wait", Function),
        ]
    );
    assert_eq!(
        implemented(&extraction),
        [
            pair("Lamps.Control", "FR-001-AC-1"),
            pair("Lamps.Control.Switch", "FR-001-AC-2"),
        ]
    );
    // A generic subprogram is declared at its specification line.
    let swap = extraction
        .symbols
        .iter()
        .find(|symbol| symbol.qualified_name == "Lamps.Control.Swap")
        .expect("generic subprogram");
    assert_eq!(swap.line, 14);
    // A declaration is no evidence, whatever its name.
    assert_eq!(verified(&extraction), Vec::new());
}

const TESTS: &str = "\
package body Lamp_Tests is

   --  Verifies: FR-001-AC-1
   --  Switching the lamp on lights it.
   procedure Test_Switch_On (T : in out Test) is
   begin
      null;
   end Test_Switch_On;

   --  Verifies: FR-001-AC-2
   procedure Check_Off (T : in out Test) is
   begin
      null;
   end Check_Off;

   --  Verifies: FR-001-AC-3
   procedure Helper is
   begin
      null;
   end Helper;

   procedure Register_Tests (T : in out Test) is
   begin
      Register_Routine (T, Check_Off'Access, \"off\");
   end Register_Tests;

end Lamp_Tests;
";

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn test_procedures_by_name_and_by_registration_verify() {
    let extraction = extract("tests/lamp_tests.adb", TESTS);
    assert_eq!(extraction.diagnostics, Vec::new());
    assert_eq!(
        verified(&extraction),
        [
            pair("Lamp_Tests.Check_Off", "FR-001-AC-2"),
            pair("Lamp_Tests.Test_Switch_On", "FR-001-AC-1"),
        ]
    );
    let helper = extraction
        .symbols
        .iter()
        .find(|symbol| symbol.qualified_name == "Lamp_Tests.Helper")
        .expect("helper symbol");
    assert_eq!(helper.kind, SymbolKind::Function);
}

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn the_run_test_body_of_a_simple_test_case_verifies() {
    let extraction = extract(
        "tests/math-test.adb",
        "package body Math.Test is\n\n   --  Verifies: FR-001-AC-1\n   overriding procedure Run_Test (T : in out Test) is\n   begin\n      null;\n   end Run_Test;\n\nend Math.Test;\n",
    );
    assert_eq!(extraction.diagnostics, Vec::new());
    assert_eq!(
        verified(&extraction),
        [pair("Math.Test.Run_Test", "FR-001-AC-1")]
    );
}

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn a_routine_a_test_caller_creates_is_a_test() {
    let extraction = extract(
        "tests/suite.adb",
        "package body Suite is\n\n   package Caller is new AUnit.Test_Caller (Fixture);\n\n   --  Verifies: FR-001-AC-1\n   procedure Check_On (T : in out Fixture) is\n   begin\n      null;\n   end Check_On;\n\n   --  Verifies: FR-001-AC-2\n   procedure Check_Off (T : in out Fixture) is\n   begin\n      null;\n   end Check_Off;\n\n   function Suite return Access_Test_Suite is\n   begin\n      Result.Add_Test (Caller.Create (\"on\", Check_On'Access));\n      Other.Create (\"off\", Check_Off'Access);\n      return Result;\n   end Suite;\n\nend Suite;\n",
    );
    assert_eq!(extraction.diagnostics, Vec::new());
    // `Other.Create` is no test caller, so `Check_Off` stays a subprogram.
    assert_eq!(
        verified(&extraction),
        [pair("Suite.Check_On", "FR-001-AC-1")]
    );
}

/// A test package with one tagged procedure, registered by `registration`
/// after the declarations of `context`.
fn registered(context: &str, registration: &str) -> SymbolExtraction {
    let source = format!(
        "package body Suite is\n\n{context}\n\n   --  Verifies: FR-001-AC-1\n   procedure Check (T : in out Fixture) is\n   begin\n      null;\n   end Check;\n\n   procedure Register is\n   begin\n      {registration}\n   end Register;\n\nend Suite;\n"
    );
    let extraction = extract("tests/suite.adb", &source);
    assert_eq!(extraction.diagnostics, Vec::new(), "{source}");
    extraction
}

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn a_test_caller_of_any_name_registers_a_test() {
    let extraction = registered(
        "   package Runner is new AUnit.Test_Caller (Fixture);",
        "Result.Add_Test (Runner.Create (\"a\", Check\x27Access));",
    );
    assert_eq!(verified(&extraction), [pair("Suite.Check", "FR-001-AC-1")]);
}

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn a_plain_create_of_a_used_test_caller_registers_a_test() {
    let caller = "   package Caller is new AUnit.Test_Caller (Fixture);";
    let call = "Result.Add_Test (Create (\"a\", Check\x27Access));";
    let extraction = registered(&format!("{caller}\n   use Caller;"), call);
    assert_eq!(verified(&extraction), [pair("Suite.Check", "FR-001-AC-1")]);
    // Without the `use` clause a plain `Create` is some other subprogram.
    assert_eq!(verified(&registered(caller, call)), Vec::new());
}

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn unchecked_and_unrestricted_access_register_a_test() {
    for attribute in ["Unrestricted_Access", "Unchecked_Access"] {
        let extraction = registered(
            "",
            &format!("Register_Routine (T, Check\x27{attribute}, \"a\");"),
        );
        assert_eq!(
            verified(&extraction),
            [pair("Suite.Check", "FR-001-AC-1")],
            "{attribute}"
        );
    }
}

#[trace("FR-051-AC-84", "FR-051-AC-85")]
#[test]
fn tasks_stubs_renamings_and_instantiations_are_read_and_implement() {
    let extraction = extract(
        "src/p.adb",
        "package body P is\n\n   --  Implements: FR-001-AC-1\n   task type Worker;\n\n   --  Implements: FR-001-AC-2\n   task Single;\n\n   --  Implements: FR-001-AC-3\n   task body Worker is\n   begin\n      null;\n   end Worker;\n\n   --  Implements: FR-001-AC-4\n   procedure Later is separate;\n\n   --  Implements: FR-001-AC-5\n   package body Inner is separate;\n\n   --  Implements: FR-001-AC-6\n   procedure Again renames Later;\n\n   --  Implements: FR-001-AC-7\n   package IO renames Ada.Text_IO;\n\n   --  Implements: FR-001-AC-8\n   procedure Free is new Ada.Unchecked_Deallocation (T, A);\n\n   --  Implements: FR-001-AC-9\n   package Lists is new Ada.Containers.Vectors (Positive, T);\n\nend P;\n",
    );
    // The file is read whole; a task and its body share one name, which is
    // reported (FR-051-AC-31).
    let reasons: Vec<&str> = extraction
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.reason.as_str())
        .collect();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(reasons[0].starts_with("symbol-id-collision"), "{reasons:?}");
    use SymbolKind::{Container, Function};
    assert_eq!(
        listed(&extraction),
        [
            ("P", Container),
            ("P.Worker", Container),
            ("P.Single", Container),
            ("P.Worker", Container),
            ("P.Later", Function),
            ("P.Inner", Container),
            ("P.Again", Function),
            ("P.IO", Container),
            ("P.Free", Function),
            ("P.Lists", Container),
        ]
    );
    let mut bound = implemented(&extraction);
    bound.sort_by(|a, b| a.1.cmp(&b.1));
    let names = [
        "Worker", "Single", "Worker", "Later", "Inner", "Again", "IO", "Free", "Lists",
    ];
    let wanted: Vec<_> = names
        .iter()
        .zip(1..)
        .map(|(name, n)| pair(&format!("P.{name}"), &format!("FR-001-AC-{n}")))
        .collect();
    assert_eq!(bound, wanted);
}

#[trace("FR-051-AC-85")]
#[test]
fn a_tag_outside_the_tag_position_binds_nothing() {
    let source = "\
package body Lamp_Tests is

   --  Verifies: FR-001-AC-1

   procedure Test_Blank_Line is
      S : constant String := \"--  Verifies: FR-001-AC-2\";
      --  Verifies: FR-001-AC-3
   begin
      null;
   end Test_Blank_Line;

   X : Integer;  --  Verifies: FR-001-AC-4
   procedure Test_Trailing is
   begin
      null;
   end Test_Trailing;

   --  See the note that says Verifies: FR-001-AC-5
   procedure Test_Mid_Sentence is
   begin
      null;
   end Test_Mid_Sentence;

   X2 : Integer;
   --  Verifies: FR-001-AC-6
   Y : Integer; procedure Test_Same_Line is begin null; end Test_Same_Line;

end Lamp_Tests;
";
    let extraction = extract("tests/lamp_tests.adb", source);
    assert_eq!(extraction.diagnostics, Vec::new());
    assert_eq!(
        extraction
            .symbols
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
            .count(),
        4
    );
    assert_eq!(verified(&extraction), Vec::new());
    assert_eq!(implemented(&extraction), Vec::new());
}

#[trace("FR-051-AC-86", "FR-051-AC-81")]
#[test]
fn a_file_that_is_not_read_whole_yields_nothing_and_is_named() {
    let test = "   --  Verifies: FR-001-AC-1\n   procedure Test_A is\n   begin\n      null;\n   end Test_A;\n";
    let in_body = |line: &str| format!("package body P is\n{test}{line}end P;\n");
    let cases = [
        in_body("   procedure B is begin if then end B;\n"),
        in_body("#if Debug\n   X : Integer;\n#end if;\n"),
        in_body("<<<<<<< HEAD\n"),
        in_body("   S : String := \"open\n   closed\";\n"),
        format!("{test}Run_It;\n"),
        format!("package body P is\n{test}"),
    ];
    for source in &cases {
        let extraction = extract("tests/p.adb", source);
        assert_eq!(extraction.symbols, Vec::new(), "{source}");
        assert_eq!(verified(&extraction), Vec::new(), "{source}");
        let unread = extraction.unread_sources();
        assert_eq!(unread.len(), 1, "{source}");
        assert_eq!(unread[0].path, "tests/p.adb");
    }
    // The control: the same body without the fault is read and binds.
    let extraction = extract("tests/p.adb", &in_body(""));
    assert_eq!(verified(&extraction), [pair("P.Test_A", "FR-001-AC-1")]);
}

#[trace("FR-051-AC-86", "FR-051-AC-84")]
#[test]
fn a_tree_reads_ads_and_adb_and_names_a_file_that_is_not_utf8() {
    let dir = tempfile::tempdir().expect("temp dir");
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.path().join(name), bytes).expect("write source")
    };
    write("p.ads", b"package P is\nend P;\n");
    write("p.adb", b"package body P is\nend P;\n");
    write("latin.ads", b"--  caf\xe9\npackage Latin is\nend Latin;\n");
    let extraction = extract_tree(dir.path());
    assert_eq!(
        listed(&extraction),
        [("P", SymbolKind::Container), ("P", SymbolKind::Container)]
    );
    let unread = extraction.unread_sources();
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].path, "latin.ads");
}

#[trace("FR-051-AC-84")]
#[test]
fn a_subunit_is_named_under_its_parent() {
    let extraction = extract(
        "src/p-q.adb",
        "separate (P)\nprocedure Q is\nbegin\n   null;\nend Q;\n",
    );
    assert_eq!(extraction.diagnostics, Vec::new());
    assert_eq!(listed(&extraction), [("P.Q", SymbolKind::Function)]);
}

#[trace("FR-051-AC-75")]
#[test]
fn a_deeply_nested_file_is_read_on_a_small_stack() {
    let run = || {
        let n = 20_000;
        let blocks = format!(
            "procedure P is\nbegin\n{}null;\n{}end P;\n",
            "begin\n".repeat(n),
            "end;\n".repeat(n)
        );
        let brackets = format!(
            "procedure P is\n   X : Integer := {}1{};\nbegin\n   null;\nend P;\n",
            "(".repeat(n),
            ")".repeat(n)
        );
        for source in [blocks, brackets] {
            let extraction = extract("p.adb", &source);
            assert_eq!(extraction.diagnostics, []);
            assert_eq!(listed(&extraction)[0].0, "P");
        }
    };
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(run)
        .expect("a thread")
        .join()
        .expect("the deep files are read");
}
