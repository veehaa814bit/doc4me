//! Page pictures, link ScreenTips, clearing breaks, arrowheads, corporate authors and the
//! per-document switches, through the commands.

use doc4me_doc::connector::{ArrowKind, ArrowSize};
use doc4me_doc::para::InlineObject;
use doc4me_doc::props::BreakClear;
use doc4me_doc::{Document, Pos, StoryRef};
use serde_json::{Value, json};

use crate::cmd::insert::base64_encode;
use crate::{Selection, Session};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn png() -> Vec<u8> {
    let mut d = Session::new(Document::from_text("x"));
    run(&mut d, "view.zoom", json!({"percent": 100}));
    let l = doc4me_layout::layout(&d.doc, &mut doc4me_layout::LayoutCache::new(), &Default::default());
    doc4me_render::render_page(&d.doc, &l.pages[0], 0.1, &Default::default()).to_png()
}

#[test]
fn a_page_picture_is_set_restyled_and_removed() {
    let mut s = Session::new(Document::from_text("On paper"));
    run(&mut s, "design.pageColor", json!({"color": "FFEEDD"}));
    run(&mut s, "design.pagePicture", json!({"data": base64_encode(&png())}));
    let pic = s.doc.settings.page_picture.clone().unwrap();
    assert_eq!(pic.fill_type, "tile");
    assert!(s.doc.media.contains_key(&pic.media));
    assert!(s.doc.settings.page_color.is_some(), "the color stays under it");
    run(&mut s, "design.pagePicture", json!({"fill": "frame"}));
    assert_eq!(s.doc.settings.page_picture.as_ref().unwrap().fill_type, "frame");
    // It is saved with the document.
    let again = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    assert_eq!(again.settings.page_picture.as_ref().unwrap().fill_type, "frame");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.settings.page_picture.as_ref().unwrap().fill_type, "tile");
    run(&mut s, "design.pagePicture", json!({"remove": true}));
    assert!(s.doc.settings.page_picture.is_none());
    assert!(s.run("design.pagePicture", &json!({"fill": "frame"})).is_err(), "there is none to change");
    assert!(s.run("design.pagePicture", &json!({"data": base64_encode(b"not a picture")})).is_err());
    assert!(s.run("design.pagePicture", &json!({"fill": "zigzag"})).is_err());
    // A color replaces a picture, as choosing one in Page Color does.
    run(&mut s, "design.pagePicture", json!({"data": base64_encode(&png())}));
    run(&mut s, "design.pageColor", json!({"color": null}));
    assert!(s.doc.settings.page_picture.is_none());
}

/// A link is one thing: the caret or a selection in it finds all of it, and removing it from there
/// removes all of it, not the word at the caret. A caret at its end is outside.
#[test]
fn a_link_is_found_and_removed_whole() {
    use crate::cmd::insert::link_here;
    let mut s = Session::new(Document::from_text("See the long manual here"));
    run(&mut s, "select.text", json!({"text": "the long manual"}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "tooltip": "Tip"}));
    run(&mut s, "select.text", json!({"text": "long"}));
    run(&mut s, "format.bold", json!({}));
    let bounds = |s: &Session| link_here(s).map(|l| (l.from.off, l.to.off));
    for (a, b, found) in [
        (4, 4, None),
        (5, 5, Some((4, 19))),
        (9, 9, Some((4, 19))),
        (19, 19, None),
        (8, 12, Some((4, 19))),
        (4, 19, Some((4, 19))),
        (2, 9, None),
        (9, 21, None),
        (0, 2, None),
    ] {
        s.sel = Selection { anchor: Pos::body(0, a), focus: Pos::body(0, b) };
        assert_eq!(bounds(&s), found, "{a}..{b}");
    }
    s.sel = Selection::caret(Pos::body(0, 6));
    let l = link_here(&s).unwrap();
    assert_eq!((l.url.as_str(), l.tooltip.as_deref()), ("https://example.org/", Some("Tip")));
    run(&mut s, "insert.removeLink", json!({}));
    let p = s.doc.body[0].as_para().unwrap();
    assert!(p.runs.iter().all(|r| r.props.link.is_none() && r.props.link_info.is_none() && r.props.style.is_none()), "{:?}", p.runs);
    assert_eq!(p.props_of_char(9).bold, Some(true), "its other formatting stays");
    // Two links side by side are two; a selection over both removes both.
    let mut s = Session::new(Document::new());
    for (url, text) in [("https://a.example/", "one"), ("https://b.example/", "two")] {
        run(&mut s, "insert.link", json!({"url": url, "text": text}));
    }
    s.sel = Selection::caret(Pos::body(0, 3));
    assert_eq!(bounds(&s), None);
    s.sel = Selection::caret(Pos::body(0, 4));
    assert_eq!(bounds(&s), Some((3, 6)));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "insert.removeLink", json!({}));
    assert!(s.doc.body[0].as_para().unwrap().runs.iter().all(|r| r.props.link.is_none()));
    // No text to display: the address is shown, not a link without text.
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://c.example/", "text": ""}));
    assert!(s.doc.plain_text(StoryRef::Body).contains("https://c.example/"));
}

#[test]
fn a_link_gets_a_screentip_and_loses_it_with_the_link() {
    let mut s = Session::new(Document::new());
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "here", "tooltip": " More about it "}));
    run(&mut s, "text.insert", json!({"text": " after"}));
    let tip = |s: &Session, off: usize| s.doc.body[0].as_para().unwrap().props_of_char(off).link_tooltip().map(str::to_string);
    assert_eq!(tip(&s, 0).as_deref(), Some("More about it"));
    assert_eq!(tip(&s, 5), None, "what is typed after it is not the link's");
    run(&mut s, "select.text", json!({"text": "here"}));
    // Clear Formatting keeps the link and what it says; Remove Hyperlink takes both.
    run(&mut s, "format.clear", json!({}));
    assert_eq!(tip(&s, 0).as_deref(), Some("More about it"));
    run(&mut s, "insert.removeLink", json!({}));
    assert_eq!(s.doc.body[0].as_para().unwrap().props_of_char(0).link_info, None);
    assert!(s.run("insert.link", &json!({"url": "https://example.org/", "tooltip": "x".repeat(5000)})).is_err());
}

#[test]
fn a_text_wrapping_break_clears_and_leaves_the_typing_alone() {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({"text": "one"}));
    run(&mut s, "layout.break", json!({"kind": "textWrapping"}));
    run(&mut s, "text.insert", json!({"text": "two"}));
    run(&mut s, "text.lineBreak", json!({}));
    run(&mut s, "text.insert", json!({"text": "three"}));
    let p = s.doc.body[0].as_para().unwrap();
    assert_eq!(p.text, "one\ntwo\nthree");
    let clears: Vec<_> = (0..p.text.len()).map(|o| p.props_of_char(o).break_clear).collect();
    assert_eq!(clears.iter().flatten().collect::<Vec<_>>(), [&BreakClear::All]);
    assert_eq!(clears[3], Some(BreakClear::All));
    assert!(s.run("text.lineBreak", &json!({"clear": "sideways"})).is_err());
}

#[test]
fn arrowheads_are_picked_by_kind_and_size() {
    let mut s = Session::new(Document::new());
    run(&mut s, "insert.shape", json!({"kind": "line"}));
    run(&mut s, "shape.outline", json!({"startArrow": "oval", "endArrow": {"kind": "stealth", "width": "lg"}}));
    let look = |s: &Session| match s.doc.body[0].as_para().unwrap().objects.first().unwrap() {
        InlineObject::Shape { extra, .. } => extra.clone(),
        o => panic!("{o:?}"),
    };
    let e = look(&s);
    assert!(e.arrow_start && e.arrow_end);
    assert_eq!((e.start_style.kind, e.end_style.kind, e.end_style.width), (ArrowKind::Oval, ArrowKind::Stealth, ArrowSize::Large));
    run(&mut s, "shape.outline", json!({"startArrow": "none"}));
    assert!(!look(&s).arrow_start && look(&s).arrow_end);
    assert!(s.run("shape.outline", &json!({"endArrow": "banana"})).is_err());
}

#[test]
fn a_corporate_author_is_cited_and_listed_as_written() {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({"text": "Hearing loss is common "}));
    let who = "World Health Organization";
    run(
        &mut s,
        "references.citation",
        json!({"source": {"kind": "report", "corporate": who, "title": "World report on hearing", "year": "2021", "publisher": "WHO Press", "city": "Geneva"}}),
    );
    run(&mut s, "text.insert", json!({"text": " and rising "}));
    run(&mut s, "references.citation", json!({"source": {"author": "Adams, Kim", "title": "Quiet Rooms", "year": "2019"}}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "references.bibliography", json!({}));
    assert_eq!(s.doc.sources[0].tag, "Wor21", "the tag starts with the corporate name");
    let t = s.doc.plain_text(StoryRef::Body);
    assert!(t.contains(&format!("({who}, 2021)")), "{t}");
    assert!(t.contains(&format!("{who}. (2021). World report on hearing. WHO Press.")), "{t}");
    let adams = t.find("Adams, K. (2019)").unwrap_or(usize::MAX);
    let world = t.find(&format!("{who}. (2021)")).unwrap_or(0);
    assert!(adams < world, "sorted by the corporate name: {t}");
    for style in ["MLA", "Chicago", "GB/T 7714", "Harvard (Anglia)", "Turabian", "IEEE", "SIST02"] {
        run(&mut s, "references.citationStyle", json!({"style": style}));
        let t = s.doc.plain_text(StoryRef::Body);
        let entry = t.lines().find(|l| l.contains("World report on hearing")).unwrap_or_default();
        assert!(entry.contains(who), "{style}: {entry}");
    }
}

#[test]
fn per_document_switches_are_set_and_reported() {
    let mut s = Session::new(Document::new());
    assert_eq!(run(&mut s, "review.hideErrors", json!({"spelling": true})), json!({"spelling": true, "grammar": false}));
    assert!(s.doc.settings.hide_spelling_errors && !s.doc.settings.hide_grammar_errors);
    run(&mut s, "layout.margins", json!({"gutter": 36, "gutterAtTop": true}));
    assert!(s.doc.settings.gutter_at_top);
    let again = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    assert!(again.settings.gutter_at_top && again.settings.hide_spelling_errors);
}
