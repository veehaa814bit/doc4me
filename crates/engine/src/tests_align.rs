//! Layout › Align.

use doc4me_doc::para::{Anchor, Wrap};
use serde_json::json;

use crate::{CmdError, Session};

fn float(s: &Session) -> doc4me_doc::para::Float {
    s.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| o.frame().map(|(_, _, f)| f.clone())).unwrap()
}

/// Each edge and middle, against the margins and the page; one Undo each, and an unknown value is refused.
#[test]
fn objects_align_across_and_down_to_the_margins_or_the_page() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100.0, "height": 40.0})).unwrap();
    let sect = crate::cmd::page::sect(&s).clone();
    let start = float(&s);
    for (value, share, down) in
        [("left", 0.0, false), ("center", 0.5, false), ("right", 1.0, false), ("top", 0.0, true), ("middle", 0.5, true), ("bottom", 1.0, true)]
    {
        for (to, anchor, room) in
            [("margin", Anchor::Margin, (sect.text_width(), sect.text_height())), ("page", Anchor::Page, (sect.page_w, sect.page_h))]
        {
            let (before, undo) = (float(&s), s.undo_depth());
            s.run("arrange.align", &json!({"value": value, "to": to})).unwrap();
            let f = float(&s);
            assert_ne!(f.wrap, Wrap::Inline);
            if down {
                assert_eq!((f.v_rel, f.v_align), (anchor, None), "{value} {to}");
                assert!((f.y - (room.1 - 40.0) * share).abs() < 0.6, "{value} {to}: {}", f.y);
                assert_eq!((f.h_rel, f.x), (before.h_rel, before.x), "{value} keeps the place across");
            } else {
                assert_eq!((f.h_rel, f.h_align), (anchor, None), "{value} {to}");
                assert!((f.x - (room.0 - 100.0) * share).abs() < 0.6, "{value} {to}: {}", f.x);
                assert_eq!((f.v_rel, f.y), (before.v_rel, before.y), "{value} keeps the place down");
            }
            assert_eq!(s.undo_depth(), undo + usize::from(f != before));
        }
    }
    let before = s.doc.clone();
    for junk in [json!({"value": "sideways"}), json!({"value": "left", "to": "moon"})] {
        assert!(matches!(s.run("arrange.align", &junk), Err(CmdError::Params(_))), "{junk}");
    }
    assert_eq!(s.doc, before);
    while float(&s) != start {
        s.run("edit.undo", &json!({})).unwrap();
    }
}
