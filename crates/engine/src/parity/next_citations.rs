//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/citations/tests.rs`.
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
#[test]
fn cross_reference_to_a_bookmark_holding_an_equation_refuses_text() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Sum \t(1) end\nSee "));
    let at = |off: usize| Pos { story: StoryRef::Body, path: Path::top(0), off };
    let eq = InlineObject::Equation { linear: "a/b".into(), display: false, math: Default::default() };
    s.doc.insert_object(&at(4), eq, &CharProps::default()).unwrap();
    let len = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().len();
    s.sel = Selection { anchor: at(0), focus: at(len - 4) };
    s.run("insert.bookmark", &json!({"name": "Whole"})).unwrap();
    s.run("select.text", &json!({"text": "end"})).unwrap();
    s.run("insert.bookmark", &json!({"name": "Beside"})).unwrap();
    s.run("select.text", &json!({"text": "See"})).unwrap();
    for v in [json!({"to": "bookmark", "target": "Whole"}), json!({"to": "bookmark", "target": "Whole", "show": "text"})] {
        let err = s.run("insert.crossReference", &v).unwrap_err();
        assert!(matches!(err, CmdError::Disabled(_)), "{err:?}");
    }
    assert!(fields(&s).is_empty(), "no REF field should be inserted: {:?}", fields(&s));
    assert_eq!(s.doc.para(StoryRef::Body, &Path::top(1)).unwrap().plain_text(), "See ");
    // Page references to the equation bookmark and text references beside it still work.
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.crossReference", &json!({"to": "bookmark", "target": "Whole", "show": "page"})).unwrap();
    s.run("insert.crossReference", &json!({"to": "bookmark", "target": "Beside"})).unwrap();
    assert_eq!(fields(&s), vec![("PAGEREF Whole \\h".to_string(), "1".to_string()), ("REF Beside \\h".to_string(), "end".to_string())]);
}

/// A contents table and cross-references put their hidden bookmarks at the same place on a
/// heading: each is found again, in either order, and the person's own bookmark stays.
#[test]
fn a_toc_and_cross_references_reuse_their_bookmarks_on_one_heading() {
    for toc_first in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Kilns: hot\nGlaze\nSee "));
        for heading in ["Kilns", "Glaze"] {
            s.run("select.text", &json!({"text": heading})).unwrap();
            s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
        }
        s.run("select.text", &json!({"text": "Kilns: hot"})).unwrap();
        s.run("insert.bookmark", &json!({"name": "Mine"})).unwrap();
        let toc = |s: &mut Session| {
            s.run("caret.docStart", &json!({})).unwrap();
            s.run("references.toc", &json!({})).unwrap();
        };
        let refer = |s: &mut Session| {
            for (target, show) in [("Kilns", "text"), ("Kilns", "number"), ("Glaze", "text"), ("Glaze", "number")] {
                s.run("caret.docEnd", &json!({})).unwrap();
                s.run("insert.crossReference", &json!({"to": "heading", "target": target, "show": show})).unwrap();
            }
        };
        if toc_first {
            toc(&mut s);
        }
        refer(&mut s);
        if !toc_first {
            toc(&mut s);
        }
        refer(&mut s);
        s.run("references.updateToc", &json!({})).unwrap();
        let names: Vec<String> = s.doc.bookmarks().into_iter().map(|(n, _)| n).collect();
        let count = |prefix: &str| names.iter().filter(|n| n.starts_with(prefix)).count();
        // `Kilns: hot` has one for its text and one up to the colon; `Glaze` has no colon.
        assert_eq!((count("_Ref"), count("_Toc"), count("Mine")), (3, 2, 1), "toc_first {toc_first}: {names:?}");
    }
}

/// #12281: imported headings can have a bookmark before a page break. Both the
/// cached number and the link target must follow the heading onto the next page.
#[test]
fn toc_page_and_link_follow_a_break_after_a_bookmark() {
    for old in ["Mine", "_Toc000000007"] {
        let mut s = Session::new(Document::from_text("Front\nKilns"));
        s.run("select.text", &json!({"text": "Kilns"})).unwrap();
        s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
        let p = s.doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
        let props = CharProps::default();
        p.insert_text(0, "\u{0C}", &props).unwrap();
        p.insert_object(p.len(), InlineObject::BookmarkEnd { name: old.into() }, &props).unwrap();
        p.insert_object(0, InlineObject::BookmarkStart { name: old.into() }, &props).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        for cmd in ["references.toc", "references.updateToc", "references.updateFields"] {
            s.run(cmd, &json!({})).unwrap();
            let (instr, page) = fields(&s).into_iter().find(|(i, _)| i.starts_with("PAGEREF ")).unwrap();
            assert_eq!(page, "2", "{cmd} with {old}");
            let bookmarks = s.doc.bookmarks();
            assert_eq!(bookmarks.len(), 2, "{cmd} should reuse the new target");
            assert!(bookmarks.iter().any(|(name, pos)| name == old && pos.off == 0));
            let target = instr.split_whitespace().nth(1).unwrap();
            let (_, pos) = bookmarks.iter().find(|(name, _)| name == target).unwrap();
            assert!(s.doc.para_at(pos).unwrap().text[..pos.off].ends_with('\u{0C}'), "{cmd} with {old}");
        }
    }
}

/// A heading's `_Toc` bookmark after its page break is found although another bookmark starts
/// before the break.
#[test]
fn a_toc_bookmark_is_reused_past_a_mark_before_the_page_break() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Front\nKilns"));
    s.run("select.text", &json!({"text": "Kilns"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    let props = CharProps::default();
    s.doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().insert_text(0, "\u{0C}", &props).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    let heading = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.text.starts_with('\u{0C}'))).unwrap();
    let start = Pos { story: StoryRef::Body, path: Path::top(heading), off: 0 };
    s.doc.insert_object(&start, InlineObject::BookmarkStart { name: "Mine".into() }, &props).unwrap();
    s.run("references.updateToc", &json!({})).unwrap();
    let names: Vec<String> = s.doc.bookmarks().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.iter().filter(|n| n.starts_with("_Toc")).count(), 1, "{names:?}");
}

/// A `_Ref` bookmark before a heading's page break with another mark before it is not reused: `PAGEREF` would read the page
/// it starts on. The new one after the break is, so there is one more, however many cross-references there are.
#[test]
fn a_ref_bookmark_after_another_mark_before_a_page_break_is_not_reused() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Front\nPreface\nSee "));
    s.run("select.text", &json!({"text": "Preface"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    let props = CharProps::default();
    s.doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().insert_text(0, "\u{0C}", &props).unwrap();
    for name in ["_Ref000000003", "_Toc000000001"] {
        let at = |off: usize| Pos { story: StoryRef::Body, path: Path::top(1), off };
        let len = s.doc.para(StoryRef::Body, &Path::top(1)).unwrap().len();
        s.doc.insert_object(&at(len), InlineObject::BookmarkEnd { name: name.into() }, &props).unwrap();
        s.doc.insert_object(&at(0), InlineObject::BookmarkStart { name: name.into() }, &props).unwrap();
    }
    for _ in 0..2 {
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.crossReference", &json!({"to": "heading", "target": "Preface", "show": "page"})).unwrap();
    }
    crate::cmd::references::update_fields_in(&mut s, &[StoryRef::Body]).unwrap();
    let see = s.doc.para(StoryRef::Body, &Path::top(2)).unwrap();
    let pages: Vec<_> =
        see.objects.iter().filter_map(|o| if let InlineObject::Field { result, .. } = o { Some(result.as_str()) } else { None }).collect();
    assert_eq!(pages, ["2", "2"]);
    assert_eq!(s.doc.bookmarks().iter().filter(|(n, _)| n.starts_with("_Ref")).count(), 2);
}

/// #12296: a range can include a heading's page break. Its marks take no space.
#[test]
fn heading_page_follows_a_break_inside_a_comment_or_editable_range() {
    for (open, close) in [
        (InlineObject::CommentStart { id: 1 }, InlineObject::CommentEnd { id: 1 }),
        (InlineObject::PermStart { id: 2, group: "everyone".into(), editor: String::new() }, InlineObject::PermEnd { id: 2 }),
    ] {
        let mut s = Session::new(Document::from_text("Front\nKilns\nSee "));
        s.run("select.text", &json!({"text": "Kilns"})).unwrap();
        s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
        let p = s.doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
        let props = CharProps::default();
        p.insert_text(0, "\u{0C}", &props).unwrap();
        p.insert_object(p.len(), close, &props).unwrap();
        p.insert_object(0, open, &props).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.crossReference", &json!({"to": "heading", "target": "Kilns", "show": "page"})).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        for cmd in ["references.toc", "references.updateToc", "references.updateFields"] {
            s.run(cmd, &json!({})).unwrap();
            let refs: Vec<_> = fields(&s).into_iter().filter(|(i, _)| i.starts_with("PAGEREF ")).collect();
            for prefix in ["PAGEREF _Ref", "PAGEREF _Toc"] {
                let (_, page) = refs.iter().find(|(i, _)| i.starts_with(prefix)).unwrap();
                assert_eq!(page, "2", "{cmd} with {prefix}");
            }
        }
    }
}

/// Field instructions and results in the body, in order.
fn fields(s: &Session) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for o in &s.doc.para(StoryRef::Body, &path).unwrap().objects {
            if let InlineObject::Field { instr, result, .. } = o {
                out.push((instr.clone(), result.clone()));
            }
        }
    }
    out
}
