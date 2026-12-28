//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/insert/tests.rs`.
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
fn rejecting_tracked_inline_fields_restores_the_original_text_after_reopening() {
    for (command, params) in
        [("insert.field", json!({"instr":"PAGE"})), ("insert.pageNumber", json!({"position":"current"})), ("insert.dateTime", json!({"update":true}))]
    {
        for protected in [false, true] {
            let mut s = Session::new(doc4me_doc::Document::from_text("Before text after"));
            if protected {
                s.run("review.restrict", &json!({"mode":"trackedChanges"})).unwrap();
            } else {
                s.run("review.trackChanges", &json!({"value":true})).unwrap();
            }
            s.run("select.text", &json!({"text":"text"})).unwrap();
            s.run(command, &params).unwrap();
            let p = s.doc.para_at(&s.sel.focus).unwrap();
            let (off, _) = p.objects_with_offsets().find(|(_, obj)| matches!(obj, InlineObject::Field { .. })).expect("inserted field");
            let changes = s.run("review.changes", &json!({})).unwrap();
            assert!(
                changes.as_array().unwrap().iter().any(|change| {
                    change["kind"] == "insert" && change["start"]["off"] == off && change["end"]["off"] == off + doc4me_doc::para::OBJ.len_utf8()
                }),
                "{command}: {changes}"
            );
            let bytes = doc4me_docx::write(&s.doc).unwrap();
            let mut reopened = Session::new(doc4me_docx::read(&bytes).unwrap());
            if protected {
                reopened.run("review.restrict", &json!({"stop":true})).unwrap();
            }
            reopened.run("review.rejectAll", &json!({})).unwrap();
            assert_eq!(reopened.doc.plain_text(StoryRef::Body), "Before text after", "{command}");
            assert!(reopened.doc.para_at(&Pos::body(0, 0)).unwrap().objects.is_empty());
        }
    }
}

/// Each paragraph of `lines` bookmarked whole, as Word keys them (`K0`, `K1`...).
fn keyed(lines: &[&str]) -> Session {
    let mut s = Session::new(doc4me_doc::Document::from_text(&lines.join("\n")));
    for (i, line) in lines.iter().enumerate() {
        s.run("select.text", &json!({"text": line})).unwrap();
        s.run("insert.bookmark", &json!({"name": format!("K{i}")})).unwrap();
    }
    s
}

/// The words of the paragraph each bookmark starts in, in order.
fn bookmark_starts(s: &Session) -> Vec<(String, String)> {
    let paths = s.doc.para_paths(StoryRef::Body);
    bookmark_marks(s)
        .into_iter()
        .filter(|m| m.1)
        .map(|(i, _, name)| {
            let p = s.doc.para(StoryRef::Body, &paths[i]).unwrap();
            (name, p.text.replace(doc4me_doc::para::OBJ, ""))
        })
        .collect()
}

/// Paragraphs copied or cut and pasted in front of a bookmarked paragraph: its bookmark stays
/// with its text, as in Word. The caret sits after the bookmark's start, and the paste split
/// the paragraph there, so the start went onto the pasted paragraph.
#[test]
fn pasting_in_front_of_a_bookmarked_paragraph_leaves_its_bookmark() {
    let lines = ["Upon termination return it", "Upon renewal bring it", "All personnel will keep it", "It is the duty to hold it", "Keep this copy"];
    let mut s = keyed(&lines);
    for (cmd, from, before) in [("edit.copy", "Upon termination", "Upon renewal"), ("edit.cut", "It is the duty", "All personnel")] {
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("select.text", &json!({"text": from})).unwrap();
        s.run("select.paragraph", &json!({})).unwrap();
        s.run(cmd, &json!({})).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("select.text", &json!({"text": before})).unwrap();
        s.run("caret.left", &json!({})).unwrap();
        s.run("edit.paste", &json!({})).unwrap();
    }
    let starts = bookmark_starts(&s);
    for (i, line) in lines.iter().enumerate() {
        let on: Vec<&str> = starts.iter().filter(|(n, _)| *n == format!("K{i}")).map(|(_, t)| t.as_str()).collect();
        // The copy of the copied paragraph carries its bookmark too; every other stays alone.
        assert!(!on.is_empty() && on.iter().all(|t| t == line), "K{i}: {starts:?}");
        assert!(i == 0 || on.len() == 1, "K{i}: {starts:?}");
    }
    let order: Vec<String> = s.doc.plain_text(StoryRef::Body).lines().map(str::to_owned).collect();
    assert_eq!(order, [lines[0], lines[0], lines[1], lines[3], lines[2], lines[4]], "the paste lands in front of the paragraph");
}

/// Whole paragraphs pasted in front of a heading, or inside it: the words after the paste keep the heading's style.
/// They took the formatting of the paragraph that came after the copied ones, or of the last one pasted.
#[test]
fn a_heading_keeps_its_style_when_paragraphs_are_pasted_in_front_of_it() {
    let look = |s: &Session| -> Vec<(String, Option<String>, Option<Align>)> {
        let of = |path: &Path| s.doc.para(StoryRef::Body, path).unwrap();
        s.doc
            .para_paths(StoryRef::Body)
            .iter()
            .map(|p| (of(p).text.replace(doc4me_doc::para::OBJ, ""), of(p).props.style.clone(), of(p).props.align))
            .collect()
    };
    let heading = || Some("Heading1".to_owned());
    for bookmarked in [false, true] {
        for (from, lead, want) in [
            // A whole paragraph; the one after it is right-aligned and isn't copied.
            (0, 0, vec![("Alpha", None, None), ("Title", heading(), None)]),
            (0, 2, vec![("TiAlpha", None, None), ("tle", heading(), None)]),
            // Two paragraphs, the last without its mark: its words join the heading.
            (1, 0, vec![("Alpha", None, None), ("BeTitle", heading(), None)]),
        ] {
            let mut s = Session::new(doc4me_doc::Document::from_text("Alpha\nBeta\nTitle\nEnd"));
            s.run("select.text", &json!({"text": "Beta"})).unwrap();
            s.run("para.alignRight", &json!({})).unwrap();
            s.run("select.text", &json!({"text": "Title"})).unwrap();
            s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
            if bookmarked {
                s.run("insert.bookmark", &json!({"name": "_Toc1"})).unwrap();
            }
            s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(1, 2 * from) };
            s.run("edit.copy", &json!({})).unwrap();
            s.sel = Selection::caret(Pos::body(2, if bookmarked { doc4me_doc::para::OBJ.len_utf8() } else { 0 } + lead));
            s.run("edit.paste", &json!({})).unwrap();
            let want: Vec<_> = want.into_iter().map(|(t, style, align)| (t.to_owned(), style, align)).collect();
            assert_eq!(look(&s)[2..4], want, "bookmarked: {bookmarked}, {lead} letters in");
            let on = usize::from(lead == 0);
            if bookmarked {
                assert_eq!(bookmark_starts(&s), [("_Toc1".to_owned(), want[on].0.clone())]);
            }
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(look(&s)[2], ("Title".to_owned(), heading(), None));
            // Tracked and rejected, also a list in front of the bookmarked heading: all as it was.
            let before = s.doc.body.clone();
            s.doc.settings.track_changes = true;
            let list = json!({"html": "<ul><li>a</li><li>b</li></ul>"});
            for args in [Some(json!({})), bookmarked.then_some(list)].into_iter().flatten() {
                s.sel = Selection::caret(Pos::body(2, if bookmarked { doc4me_doc::para::OBJ.len_utf8() } else { 0 } + lead));
                s.run("edit.paste", &args).unwrap();
                s.run("review.rejectAll", &json!({})).unwrap();
                assert!(s.doc.body == before, "bookmarked: {bookmarked}, {lead} letters in: {:?}", look(&s));
            }
        }
    }

    // Pasted right behind tracked typing: the paragraph's end is not part of that insertion.
    for tracked in [true, false] {
        let mut s = Session::new(doc4me_doc::Document::from_text("AB\nNext"));
        s.doc.settings.track_changes = true;
        s.sel = Selection::caret(Pos::body(0, 1));
        s.run("text.insert", &json!({"text": "x"})).unwrap();
        s.doc.settings.track_changes = tracked;
        s.run("edit.paste", &json!({"html": "<p>p</p><p>q</p>"})).unwrap();
        s.run("review.rejectAll", &json!({})).unwrap();
        let want: &[&str] = if tracked { &["AB", "Next"] } else { &["Ap", "qB", "Next"] };
        assert_eq!(look(&s).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), want);
    }

    // A list from a web page: its last item joins the heading and keeps its bullet. The list item
    // after a copied one is not copied, so its bullet doesn't come along.
    let mut s = Session::new(doc4me_doc::Document::from_text("Title"));
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    s.run("edit.paste", &json!({"html": "<ul><li>a</li><li>b</li></ul>"})).unwrap();
    let bullets = |s: &Session| -> Vec<bool> {
        s.doc.para_paths(StoryRef::Body).iter().map(|p| s.doc.para(StoryRef::Body, p).unwrap().props.numbering.is_some()).collect()
    };
    assert_eq!((look(&s)[1].0.as_str(), bullets(&s)), ("bTitle", vec![true, true]));
    let mut s = Session::new(doc4me_doc::Document::from_text("a\nb\nTitle"));
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(1, 1) };
    s.run("para.bullets", &json!({})).unwrap();
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(1, 0) };
    s.run("edit.copy", &json!({})).unwrap();
    s.sel = Selection::caret(Pos::body(2, 0));
    s.run("edit.paste", &json!({})).unwrap();
    assert_eq!(bullets(&s), [true, true, true, false]);
}

/// Every bookmark mark in the body, in order: (paragraph, start or end, name).
fn bookmark_marks(s: &Session) -> Vec<(usize, bool, String)> {
    let mut out = Vec::new();
    for (i, path) in s.doc.para_paths(StoryRef::Body).iter().enumerate() {
        let p = s.doc.para(StoryRef::Body, path).unwrap();
        for off in p.object_offsets() {
            match p.object_at(off) {
                Some(InlineObject::BookmarkStart { name }) => out.push((i, true, name.clone())),
                Some(InlineObject::BookmarkEnd { name }) => out.push((i, false, name.clone())),
                _ => {}
            }
        }
    }
    out
}
