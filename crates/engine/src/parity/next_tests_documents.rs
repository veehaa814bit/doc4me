//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/tests/documents.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
/// Each window on a document has its own shape picked in a drawing canvas; a new window starts with
/// the same one. An edit made in another window ends the pick: its index can be another shape's
/// now, and Delete would take that one.
#[test]
fn a_shape_picked_in_a_canvas_stays_with_its_window_until_another_window_edits() {
    let mut s = s();
    insert_canvas(&mut s);
    run(&mut s, "select.member", json!({"index": 0}));
    let mut other = s.copy_view();
    s.swap_view(&mut other);
    assert_eq!(picked(&s), Some(0), "the new window has the same selection");
    run(&mut s, "select.member", json!({"index": 1}));
    s.swap_view(&mut other);
    assert_eq!(picked(&s), Some(0), "the first window keeps its own pick");
    s.swap_view(&mut other);
    assert_eq!(picked(&s), Some(1), "and the second its own");

    run(&mut s, "canvas.member", json!({"index": 0, "delete": true}));
    s.swap_view(&mut other);
    assert_eq!(picked(&s), None, "the second window took that shape out");
}

#[test]
fn the_pen_gallery_follows_window_switches_but_the_tool_stays_with_its_window() {
    let mut s = s();
    let mut other = s.copy_view();
    let original_mode = s.view.draw.mode;
    run(&mut s, "draw.addPen", json!({"kind": "pencil", "color": "1166AA"}));
    let gallery = s.view.draw.pens.clone();
    s.swap_view(&mut other);
    assert_eq!(s.view.draw.pens, gallery);
    assert_eq!(s.view.draw.mode, original_mode);

    run(&mut s, "draw.removePen", json!({"index": 0}));
    s.swap_view(&mut other);
    assert!(s.view.draw.pens.is_empty(), "returning to the drawing window must not bring the pen back");
    assert_ne!(s.view.draw.mode, original_mode);
}

/// Insert a drawing canvas with two shapes in it; the canvas is selected.
fn insert_canvas(s: &mut Session) {
    run(s, "insert.canvas", json!({}));
    for kind in ["rectangle", "ellipse"] {
        run(s, "insert.shape", json!({"kind": kind}));
    }
}

/// The index of the shape picked in the selected drawing canvas.
fn picked(s: &Session) -> Option<usize> {
    crate::cmd::canvas::selected_member(s).map(|(_, i, _)| i)
}
