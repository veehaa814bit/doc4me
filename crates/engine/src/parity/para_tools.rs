//! Advanced paragraph tools: conversion and cleanup over the selection or the whole
//! document, one undo step, Track Changes respected.

use doc4me_doc::{Path, StoryRef};
use serde_json::json;

use crate::Session;

fn s() -> Session {
    Session::new(doc4me_doc::Document::new())
}

fn run(s: &mut Session, id: &str, v: serde_json::Value) {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"));
}

/// Select the whole document (Mod+A's command).
fn select_all(s: &mut Session) {
    run(s, "select.all", json!({}));
}

/// One paragraph with `\n` as manual line breaks, typed as text.
fn type_breaks(s: &mut Session, t: &str) {
    run(s, "text.insert", json!({"text": t}));
}

#[test]
fn paragraph_tools_refuse_content_locked_controls() {
    for (text, command) in [("a  b", "para.removeExtraSpaces"), ("a\nb", "para.convertBreaks")] {
        let mut s = s();
        type_breaks(&mut s, text);
        select_all(&mut s);
        run(&mut s, "developer.richText", json!({"tag": "locked"}));
        run(&mut s, "developer.properties", json!({"control": "locked", "lockEdit": true}));
        select_all(&mut s);
        let before = s.doc.clone();
        let error = s.run(command, &json!({"scope": "all"})).unwrap_err();
        assert!(error.to_string().contains("can't be edited"), "{command}: {error}");
        assert_eq!(s.doc, before, "{command} changed locked content");
    }
}

#[test]
fn indent_space_conversions_are_reversible_track_changes() {
    let mut to_indent = s();
    run(&mut to_indent, "document.setText", json!({"text": "  a"}));
    run(&mut to_indent, "review.trackChanges", json!({"value": true}));
    select_all(&mut to_indent);
    run(&mut to_indent, "para.spacesToIndent", json!({"scope": "all"}));
    assert_eq!(to_indent.doc.para(StoryRef::Body, &Path::top(0)).unwrap().props.indent_first, Some(144.0));
    run(&mut to_indent, "review.rejectAll", json!({}));
    let p = to_indent.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!((p.text.as_str(), p.props.indent_first), ("  a", None));

    let mut to_spaces = s();
    run(&mut to_spaces, "document.setText", json!({"text": "a"}));
    run(&mut to_spaces, "para.indents", json!({"firstLine": 144.0}));
    run(&mut to_spaces, "review.trackChanges", json!({"value": true}));
    select_all(&mut to_spaces);
    run(&mut to_spaces, "para.indentToSpaces", json!({"scope": "all"}));
    run(&mut to_spaces, "review.rejectAll", json!({}));
    let p = to_spaces.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!((p.text.as_str(), p.props.indent_first), ("a", Some(144.0)));

    let mut accepted = s();
    run(&mut accepted, "document.setText", json!({"text": "a"}));
    run(&mut accepted, "para.indents", json!({"firstLine": 144.0}));
    run(&mut accepted, "review.trackChanges", json!({"value": true}));
    select_all(&mut accepted);
    run(&mut accepted, "para.indentToSpaces", json!({"scope": "all"}));
    run(&mut accepted, "review.acceptAll", json!({}));
    let p = accepted.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!((p.text.as_str(), p.props.indent_first), ("  a", Some(0.0)));
}
