use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_bench::perf::check;

fn estimate(root: &Path, name: &str, body: &str) {
    let directory = root.join(name).join("change");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("estimates.json"), body).unwrap();
}

/// 10% on the canonical runner and 50% on the hosted one, for each thread
/// count of the repository walk.
#[trace("NFR-015-AC-3", "NFR-015-M-4")]
#[test]
fn either_thread_count_fails_the_gate_above_the_allowance_of_its_runner() {
    for slow in ["threads_1", "threads_8"] {
        for (band, above, within) in [(0.10, 0.11, 0.09), (0.50, 0.51, 0.49)] {
            for (change, fails) in [(above, true), (within, false)] {
                let temp = tempfile::tempdir().unwrap();
                for bench in ["threads_1", "threads_8"] {
                    let change = if bench == slow { change } else { 0.0 };
                    estimate(
                        temp.path(),
                        &format!("load_repo_1k/{bench}"),
                        &format!(r#"{{"mean":{{"point_estimate":{change}}}}}"#),
                    );
                }
                let report = check(temp.path(), band).unwrap();
                assert_eq!(report.seen, 2);
                assert_eq!(report.failed, fails, "{slow} {band} {change}");
            }
        }
    }
}

#[trace("NFR-002-AC-2", "NFR-002-M-4")]
#[test]
fn regression_gate_checks_means_and_names_the_failed_bench() {
    let temp = tempfile::tempdir().unwrap();
    estimate(
        temp.path(),
        "parse/slow",
        r#"{"mean":{"point_estimate":0.11}}"#,
    );
    estimate(
        temp.path(),
        "render/fast",
        r#"{"mean":{"point_estimate":-0.20}}"#,
    );
    estimate(
        temp.path(),
        "load/edge",
        r#"{"mean":{"point_estimate":0.10}}"#,
    );
    let report = check(temp.path(), 0.10).unwrap();
    assert!(report.failed);
    assert_eq!(report.seen, 3);
    assert!(report
        .lines
        .iter()
        .any(|line| line.contains("regression in parse/slow")));
    assert!(report
        .lines
        .iter()
        .any(|line| line.contains("speedup render/fast")));
    assert!(report
        .lines
        .iter()
        .any(|line| line.contains("ok      load/edge")));
}

#[test]
fn unreadable_and_absent_estimates_do_not_invent_a_regression() {
    let temp = tempfile::tempdir().unwrap();
    let missing = check(&temp.path().join("absent"), 0.10).unwrap();
    assert!(!missing.failed);
    assert!(missing.lines[0].contains("no criterion output"));
    estimate(temp.path(), "broken", "not JSON");
    let report = check(temp.path(), 0.10).unwrap();
    assert!(!report.failed);
    assert_eq!(report.seen, 0);
    assert!(report.lines.iter().any(|line| line.contains("skip broken")));
    assert!(report
        .lines
        .iter()
        .any(|line| line.contains("no change/ files found")));
}

#[test]
fn invalid_band_fails_closed() {
    let temp = tempfile::tempdir().unwrap();
    assert!(check(temp.path(), f64::NAN).is_err());
    assert!(check(temp.path(), -0.1).is_err());
}
