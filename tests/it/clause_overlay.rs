//! Local, synthetic clause text never becomes module or evaluation data.

use std::fs;

use ix_trace_rs::trace;
use quire_rs::clauses::TextRights;
use quire_rs::loader::load_single_module;
use quire_rs::{apply_text_overlay, load_text_overlay, ClauseSet, OverlayError};
use serde_json::json;

const KEY: &str = "example.invalid/widgets@1";
const TITLE: &str = "PRIVATE_WIDGET_HEADING";
const TEXT: &str = "PRIVATE_WIDGET_CONTENT";

fn set() -> ClauseSet {
    serde_json::from_value(json!({
        "schemaVersion": "clause-set-v1", "authority": "example.invalid",
        "id":"widgets", "version":"1", "title":"Widgets",
        "rights":{"structure":"original","text":"none"},
        "clauses":[{"id":"Z","force":"mandatory"},{"id":"A","force":"mandatory"}]
    }))
    .unwrap()
}

fn overlay(key: &str, id: &str) -> String {
    json!({"schemaVersion":"clause-text-overlay-v1","set":key,
        "entries":{(id):{"title":TITLE,"text":TEXT}}})
    .to_string()
}

fn redacted(error: &OverlayError) {
    let message = format!("{error} {error:?}");
    assert!(!message.contains(TITLE) && !message.contains(TEXT));
}

#[trace("FR-102-AC-1", "FR-102-AC-5")]
#[test]
fn display_retains_set_order_and_evaluation_ignores_private_text() {
    let set = set();
    set.validate().unwrap();
    let before = set.evaluate(&Default::default());
    let root = tempfile::tempdir().unwrap();
    for (file, content) in [
        ("private.json", overlay(KEY, "A")),
        ("private.yaml", format!("schemaVersion: clause-text-overlay-v1\nset: {KEY}\nentries:\n  A:\n    title: {TITLE}\n    text: {TEXT}\n")),
    ] {
        let path = root.path().join(file);
        fs::write(&path, content).unwrap();
        let text = load_text_overlay(&path).unwrap();
        let view = apply_text_overlay(&set, &text).unwrap();
        let rows = view.clauses();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "Z");
        assert!(rows[0].missing && rows[0].title.is_none() && rows[0].text.is_none());
        assert_eq!(rows[1].id, "A");
        assert!(!rows[1].missing);
        assert_eq!(rows[1].title, Some(TITLE));
        assert_eq!(rows[1].text, Some(TEXT));
        assert_eq!(set.evaluate(&Default::default()), before);
    }
}

#[trace("FR-102-AC-2", "FR-102-AC-3", "FR-102-AC-4", "FR-102-AC-7")]
#[test]
fn errors_identify_sets_and_clauses_without_quoting_the_entry() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("private.json");
    let mut set = set();
    for key in [
        "elsewhere.invalid/widgets@1",
        "example.invalid/other@1",
        "example.invalid/widgets@2",
    ] {
        fs::write(&path, overlay(key, "A")).unwrap();
        let text = load_text_overlay(&path).unwrap();
        let err = apply_text_overlay(&set, &text).err().unwrap();
        redacted(&err);
        assert!(err.to_string().contains(key) && err.to_string().contains(KEY));
    }
    fs::write(&path, overlay(KEY, "UNKNOWN")).unwrap();
    let text = load_text_overlay(&path).unwrap();
    let err = apply_text_overlay(&set, &text).err().unwrap();
    redacted(&err);
    assert!(err.to_string().contains("UNKNOWN"));
    fs::write(&path, overlay(KEY, "A")).unwrap();
    let text = load_text_overlay(&path).unwrap();
    for rights in [
        TextRights::Original,
        TextRights::Licensed,
        TextRights::ExplicitlyCleared,
    ] {
        set.rights.text = rights;
        let err = apply_text_overlay(&set, &text).err().unwrap();
        redacted(&err);
        assert!(matches!(err, OverlayError::Rights(_)));
    }
}

#[trace("FR-102-AC-7")]
#[test]
fn invalid_documents_do_not_surface_parser_diagnostics() {
    let root = tempfile::tempdir().unwrap();
    for ext in ["json", "yaml"] {
        let path = root.path().join(format!("private.{ext}"));
        for invalid in [
            overlay(KEY, "A").replace("clause-text-overlay-v1", "wrong"),
            overlay(KEY, "A").replace("\"entries\"", "\"rights\":{},\"entries\""),
            overlay(KEY, "A").replace("\"title\"", "\"title\":\"duplicate\",\"title\""),
            format!("{TITLE}: [{TEXT}"),
        ] {
            fs::write(&path, invalid).unwrap();
            redacted(&load_text_overlay(&path).err().unwrap());
        }
    }
}

#[trace("FR-102-AC-2", "FR-102-AC-7")]
#[test]
fn ambiguous_set_keys_cannot_attach_private_text_to_another_set() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("private.json");
    for key in [
        "example.invalid/widgets/model@1",
        "example.invalid/widgets@model@1",
        "example.invalid@other/widgets@1",
    ] {
        fs::write(&path, overlay(key, "A")).unwrap();
        let error = load_text_overlay(&path).err().unwrap();
        assert!(matches!(error, OverlayError::Invalid));
        redacted(&error);
    }
}

#[trace("FR-102-AC-6")]
#[test]
fn an_overlay_cannot_be_loaded_as_a_clause_set() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("manifest.yaml"),
        "name: widgets\nversion: 1.0.0\nclause_sets: [private.json]\n",
    )
    .unwrap();
    fs::write(root.path().join("private.json"), overlay(KEY, "A")).unwrap();
    let loaded = load_single_module(root.path());
    assert!(loaded
        .failures
        .iter()
        .any(|failure| failure.path.ends_with("private.json")));
}
