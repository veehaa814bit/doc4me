//! Behaviour pinned while matching the reference word processor: each test is a gap that was closed.

use doc4me_doc::{Pos, StoryRef};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Session, cmd};

mod bidi;
mod linked_styles;
mod paragraph_sort;
mod revision_checks;
mod typing;

fn s() -> Session {
    Session::new(doc4me_doc::Document::new())
}

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// A command that changes nothing is not an edit: no undo step, no unsaved changes
/// and no relayout.
#[test]
fn a_command_that_changes_nothing_is_not_an_edit() {
    let mut s = s();
    let rev = s.rev();
    // Backspace at the start of the document: there is nothing to delete.
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(s.undo_depth(), 0, "no undo step");
    assert!(!s.dirty, "no unsaved changes");
    assert_eq!(s.rev(), rev, "no relayout");
    // Typing nothing is the same.
    run(&mut s, "text.insert", json!({"text": ""}));
    assert_eq!(s.undo_depth(), 0, "no undo step");
    assert!(!s.dirty, "no unsaved changes");
    // A command that changes something is an edit.
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    assert_eq!(s.undo_depth(), 1, "one undo step");
    assert!(s.dirty, "the document is edited");
    // Setting the alignment a paragraph already has changes nothing.
    let depth = s.undo_depth();
    run(&mut s, "para.align", json!({"value": "center"}));
    assert_eq!(s.undo_depth(), depth + 1, "one undo step");
    let depth = s.undo_depth();
    run(&mut s, "para.align", json!({"value": "center"}));
    assert_eq!(s.undo_depth(), depth, "no undo step");
    // A command that changes nothing leaves the unsaved-changes flag and the layout revision as
    // they were, even when it calls `touch` itself: a saved document is not marked edited for
    // nothing, and its layout is not laid out again.
    let mut clean = Session::new(doc4me_doc::Document::new());
    run(&mut clean, "para.align", json!({"value": "left"}));
    clean.dirty = false;
    let rev = clean.rev();
    run(&mut clean, "para.align", json!({"value": "left"}));
    assert!(!clean.dirty, "no unsaved changes");
    assert_eq!(clean.rev(), rev, "no relayout");
    assert_eq!(clean.undo_depth(), 1, "only the first align is a step");
}

/// Five hundred commands that change nothing used to fill the whole undo stack and push the
/// user's own edits out of it, so they could never be undone again.
#[test]
fn no_op_commands_do_not_evict_the_undo_history() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    run(&mut s, "caret.docStart", json!({}));
    for _ in 0..600 {
        run(&mut s, "text.backspace", json!({}));
    }
    assert_eq!(s.undo_depth(), 1, "the typing step is still there");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "", "the typed text is still undoable");
}

/// A command that changes nothing does not throw the redo stack away.
#[test]
fn a_no_op_command_keeps_the_redo_stack() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    run(&mut s, "edit.undo", json!({}));
    assert!(s.can_redo());
    run(&mut s, "text.backspace", json!({}));
    assert!(s.can_redo(), "the redo stack survives a command that changed nothing");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(text(&s), "Hello");
}

/// A partly formatted selection toggles by its first character, as Word does.
#[test]
fn toggles_on_mixed_selection_follow_first_character() {
    // `Abc abc` with `fmt` set by `cmd`, then `cmd` with `v` on the selection `from` → `to`.
    let toggled = |cmd: &str, fmt: (usize, usize), from: usize, to: usize, v: serde_json::Value| -> String {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": "Abc abc"}));
        let sel = |s: &mut Session, a: usize, b: usize| {
            run(s, "select.range", json!({"anchor": {"block": 0, "off": a}, "focus": {"block": 0, "off": b}}));
        };
        sel(&mut s, fmt.0, fmt.1);
        run(&mut s, cmd, json!({"value": true}));
        sel(&mut s, from, to);
        run(&mut s, cmd, v);
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        (0..7)
            .map(|i| {
                let c = p.props_of_char(i);
                match cmd {
                    "format.italic" => c.italic == Some(true),
                    "format.underline" => c.underline.is_some_and(|u| u != doc4me_doc::props::Underline::None),
                    _ => c.bold == Some(true),
                }
            })
            .map(|on| if on { 'F' } else { '.' })
            .collect()
    };
    let t = || json!({});
    for cmd in ["format.bold", "format.italic", "format.underline"] {
        // `FFF....`: a selection starting on formatted text removes the format from all of it.
        assert_eq!(toggled(cmd, (0, 3), 2, 5, t()), "FF.....", "{cmd}");
        assert_eq!(toggled(cmd, (0, 3), 0, 7, t()), ".......", "{cmd}");
        assert_eq!(toggled(cmd, (0, 3), 1, 7, t()), "F......", "{cmd}");
        // Made right to left: still the first character in document order.
        assert_eq!(toggled(cmd, (0, 3), 5, 2, t()), "FF.....", "{cmd}");
        assert_eq!(toggled(cmd, (0, 3), 7, 0, t()), ".......", "{cmd}");
        // `....FFF`: a selection starting on plain text applies it to all of it.
        assert_eq!(toggled(cmd, (4, 7), 0, 7, t()), "FFFFFFF", "{cmd}");
        // An explicit value still sets.
        assert_eq!(toggled(cmd, (0, 3), 0, 7, json!({"value": true})), "FFFFFFF", "{cmd}");
        assert_eq!(toggled(cmd, (4, 7), 0, 7, json!({"value": false})), ".......", "{cmd}");
    }
}

/// Toggling a format on a selected text box follows the first character of its text.
#[test]
fn toggle_on_a_selected_text_box_follows_first_character() {
    let toggled = |first_bold: bool, second_bold: bool, leading_empty_bold: Option<bool>| -> String {
        let mut s = s();
        let id = run(&mut s, "insert.textBox", json!({}))["story"].as_u64().unwrap() as u32;
        let boxed = StoryRef::Part(id);
        if let Some(mark_bold) = leading_empty_bold {
            s.doc.para_mut(boxed, &doc4me_doc::Path::top(0)).unwrap().mark.bold = Some(mark_bold);
            run(&mut s, "text.newParagraph", json!({}));
        }
        let text_block = usize::from(leading_empty_bold.is_some());
        run(&mut s, "text.insert", json!({"text": "ab"}));
        let box_pos = |off| Pos { story: boxed, path: doc4me_doc::Path::top(text_block), off };
        run(&mut s, "select.range", json!({"anchor": box_pos(0), "focus": box_pos(1)}));
        run(&mut s, "format.bold", json!({"value": first_bold}));
        run(&mut s, "select.range", json!({"anchor": box_pos(1), "focus": box_pos(2)}));
        run(&mut s, "format.bold", json!({"value": second_bold}));
        let anchor = s.doc.text_box_anchor(id).unwrap();
        run(&mut s, "select.range", json!({"anchor": Pos { off: anchor.off - "\u{FFFC}".len(), ..anchor.clone() }, "focus": anchor}));
        run(&mut s, "format.bold", json!({}));
        let p = s.doc.para(boxed, &doc4me_doc::Path::top(text_block)).unwrap();
        (0..2).map(|i| if p.props_of_char(i).bold == Some(true) { 'B' } else { '.' }).collect()
    };
    // First character bold, second plain: Bold turns off across the box.
    assert_eq!(toggled(true, false, None), "..");
    // First character plain, second bold: Bold turns on across the box.
    assert_eq!(toggled(false, true, None), "BB");
    // A bold empty paragraph at the top of the box does not override plain text after it.
    assert_eq!(toggled(false, true, Some(true)), "BB");
}

/// Toggling a format on a column block follows the first character in document order.
#[test]
fn toggle_on_a_column_block_follows_first_character() {
    let toggled = |bold_row: usize, top_to_bottom: bool| -> Vec<bool> {
        let mut s = column_doc();
        run(&mut s, "select.range", json!({"anchor": {"block": bold_row, "off": 2}, "focus": {"block": bold_row, "off": 4}}));
        run(&mut s, "format.bold", json!({"value": true}));
        let (a, f) = if top_to_bottom { (Pos::body(0, 2), Pos::body(2, 4)) } else { (Pos::body(2, 4), Pos::body(0, 2)) };
        run(&mut s, "select.column", json!({"anchor": a, "focus": f}));
        run(&mut s, "format.bold", json!({}));
        (0..3).map(|i| s.doc.para_at(&Pos::body(i, 0)).unwrap().props_of_char(2).bold == Some(true)).collect()
    };
    // Row 0 bold, rows 1-2 plain: Bold turns off across the block even when selected bottom-to-top.
    assert_eq!(toggled(0, true), vec![false, false, false]);
    assert_eq!(toggled(0, false), vec![false, false, false]);
    // Row 0 plain, row 1 bold: Bold turns on across the block even when selected bottom-to-top.
    assert_eq!(toggled(1, true), vec![true, true, true]);
    assert_eq!(toggled(1, false), vec![true, true, true]);
}

/// Make the first `upto` bytes of body paragraph `block` 20 pt, red and bold.
fn formatted_words(s: &mut Session, block: usize, upto: usize) {
    select(s, (block, 0), (block, upto));
    run(s, "format.size", json!({"size": 20}));
    run(s, "format.color", json!({"color": "FF0000"}));
    run(s, "format.bold", json!({"value": true}));
}

/// 39 characters, 40 with the paragraph mark.
const WORDS: &str = "keep this text and some more words here";

fn select(s: &mut Session, from: (usize, usize), to: (usize, usize)) {
    run(s, "select.range", json!({"anchor": {"block": from.0, "off": from.1}, "focus": {"block": to.0, "off": to.1}}));
}

/// Size, colour and bold set directly on the character at `off` of body paragraph `block`.
fn direct(s: &Session, block: usize, off: usize) -> (Option<f32>, bool, Option<bool>) {
    let c = s.doc.para_at(&Pos::body(block, 0)).unwrap().props_of_char(off);
    (c.size, c.color.is_some(), c.bold)
}

const KEPT: (Option<f32>, bool, Option<bool>) = (Some(20.0), true, Some(true));
const RESET: (Option<f32>, bool, Option<bool>) = (None, false, None);

#[test]
fn a_paragraph_style_keeps_direct_formatting_on_less_than_half_the_paragraph() {
    // #5947, as in Word: "keep" is 4 of 40 characters (the paragraph mark counts), so Heading 1
    // keeps its size, colour and bold with the caret or the whole paragraph selected. Its size and
    // colour used to go.
    for (case, from, to) in [("caret", 37, 37), ("whole paragraph", 0, 39)] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": WORDS}));
        formatted_words(&mut s, 0, 4);
        select(&mut s, (0, from), (0, to));
        run(&mut s, "para.heading1", json!({}));
        assert_eq!(para_style(&s, 0).as_deref(), Some("Heading1"), "{case}");
        assert_eq!(direct(&s, 0, 0), KEPT, "{case}");
        let doc = crate::io::open_bytes("k.docx", &crate::io::save_bytes("k.docx", &s.doc).unwrap()).unwrap();
        let back = doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0);
        assert_eq!((back.size, back.bold), (Some(20.0), Some(true)), "{case}: saved and reopened");
    }
    // Characters, not bytes: 6 of 16 characters, but 12 of 22 bytes.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9} abcdefgh"}));
    formatted_words(&mut s, 0, 12);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 20}}));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!(direct(&s, 0, 0), KEPT);
}

#[test]
fn a_paragraph_style_resets_direct_formatting_on_half_the_paragraph_or_more() {
    // As in Word: "keep this text and some more" is 28 of 40 characters, so Heading 1 resets its
    // size, colour and bold everywhere in the paragraph, wherever the caret is. Each property
    // counts on its own: italic on "keep" alone stays, and highlight always stays.
    {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": WORDS}));
        formatted_words(&mut s, 0, 28);
        run(&mut s, "format.highlight", json!({"color": "yellow"}));
        select(&mut s, (0, 0), (0, 4));
        run(&mut s, "format.italic", json!({"value": true}));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 37}}));
        run(&mut s, "para.heading1", json!({}));
        for off in [0, 10, 27] {
            assert_eq!(direct(&s, 0, off), RESET, "offset {off}");
        }
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        assert_eq!(p.props_of_char(0).italic, Some(true), "italic on 4 characters stays");
        assert!(p.props_of_char(10).highlight.is_some(), "highlight stays");
    }
    // Exactly half resets: 11 of 22. 10 of 21 doesn't, but a formatted paragraph mark makes the
    // size 11 of 21.
    for (text, upto, mark, want) in [
        ("aaaa bbbb cccc ddddd.", 11, false, RESET),
        ("aaaa bbbb cccc dddd.", 10, false, KEPT),
        ("aaaa bbbb cccc dddd.", 10, true, (None, true, Some(true))),
    ] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": text}));
        formatted_words(&mut s, 0, upto);
        if mark {
            s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().mark.size = Some(20.0);
        }
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 18}}));
        run(&mut s, "para.heading1", json!({}));
        assert_eq!(direct(&s, 0, 0), want, "{upto} of {}, mark formatted: {mark}", text.len() + 1);
    }
}

#[test]
fn a_paragraph_style_on_part_of_a_paragraph_resets_only_the_selection() {
    // As in Word: with part of one paragraph selected, the selection loses its direct formatting
    // and nothing outside it changes, however much of the paragraph it covers. First the #5947
    // case: "keep" formatted, "this" selected. Then 28 of 40 formatted: "words" selected keeps it
    // all, "this" selected loses only its own. Checked at "keep", "this" and "more".
    for (upto, from, to, want) in [(4, 5, 9, (KEPT, RESET, RESET)), (28, 29, 34, (KEPT, KEPT, KEPT)), (28, 5, 9, (KEPT, RESET, KEPT))] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": WORDS}));
        formatted_words(&mut s, 0, upto);
        select(&mut s, (0, from), (0, to));
        run(&mut s, "para.heading1", json!({}));
        assert_eq!(para_style(&s, 0).as_deref(), Some("Heading1"));
        assert_eq!((direct(&s, 0, 0), direct(&s, 0, 6), direct(&s, 0, 24)), want, "{upto} formatted, {from}..{to} selected");
    }
}

#[test]
fn a_paragraph_style_on_several_paragraphs_follows_the_first() {
    // As in Word: the selection from its start to the end of its first paragraph decides, and
    // what it resets goes from every selected paragraph. Nothing was reset across paragraphs
    // before. One undo takes it all back.
    let two = |first: usize, second: usize| {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": format!("{WORDS}\n{WORDS}")}));
        formatted_words(&mut s, 0, first);
        formatted_words(&mut s, 1, second);
        s
    };
    // 4 of 40 in the first: both keep theirs, the second's 28 of 40 too.
    let mut s = two(4, 28);
    select(&mut s, (0, 0), (1, 2));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!((para_style(&s, 0).as_deref(), para_style(&s, 1).as_deref()), (Some("Heading1"), Some("Heading1")));
    assert_eq!((direct(&s, 0, 0), direct(&s, 1, 0), direct(&s, 1, 10)), (KEPT, KEPT, KEPT));
    // 28 of 40 in the first: both lose it, the second's 4 of 40 too.
    let mut s = two(28, 4);
    let before = s.doc.body.clone();
    select(&mut s, (0, 0), (1, 2));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!((direct(&s, 0, 0), direct(&s, 0, 10), direct(&s, 1, 0)), (RESET, RESET, RESET));
    let after = s.doc.body.clone();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.body, before, "one undo");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc.body, after, "redo");
    // From "here" (unformatted, 5 characters with the mark) in the first: nothing is reset.
    let mut s = two(28, 28);
    select(&mut s, (0, 35), (1, 2));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!((direct(&s, 0, 0), direct(&s, 1, 0)), (KEPT, KEPT));
}

#[test]
fn a_style_created_from_formatted_text_carries_its_formatting() {
    // New Style from the selection: the style takes the paragraph's look, so its direct
    // formatting (all of the paragraph) goes and the text looks the same.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": WORDS}));
    formatted_words(&mut s, 0, 39);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 6}}));
    let id = run(&mut s, "styles.create", json!({"name": "Loud"}))["id"].as_str().unwrap().to_string();
    let st = s.doc.styles.get(&id).unwrap();
    assert_eq!((st.chr.size, st.chr.color.is_some(), st.chr.bold), KEPT);
    assert_eq!(para_style(&s, 0).as_deref(), Some(id.as_str()));
    assert_eq!(direct(&s, 0, 6), RESET, "the style carries it now");
}

#[test]
fn paste_merge_formatting_keeps_bold_and_italic_in_a_complex_script_run() {
    // #4852 review: with the caret in a run marked `w:cs` (Thai from a WPS or Word file), the
    // pasted text takes `cs` too, so its bold and italic must be the complex-script ones as well.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ภาษาไทย"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.set", json!({"props": {"cs": true}}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.pasteMerge", json!({"rtf": r"{\rtf1{\b bold}{\i slant}\par}"}));
    let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let at = |word: &str| p.props_of_char(p.text.find(word).unwrap() + 1).clone();
    let (b, i) = (at("bold"), at("slant"));
    assert_eq!((b.cs, b.bold, b.bold_cs), (Some(true), Some(true), Some(true)), "{b:?}");
    assert_eq!((i.cs, i.italic, i.italic_cs), (Some(true), Some(true), Some(true)), "{i:?}");
    assert_ne!(b.italic, Some(true));
    let r = s.doc.styles.resolve_char(None, &b);
    assert!(r.bold_cs, "drawn bold as complex script");
}

/// A multi-block paste keeps the first pasted paragraph's shading when the destination has its own properties.
#[test]
fn multi_block_paste_keeps_first_paragraph_shading() {
    let mut s = s();
    run(&mut s, "para.align", json!({"value": "center"}));
    let html = r#"<div style="background-color:#1e1e1e"><p>one</p><p>two</p></div>"#;
    run(&mut s, "edit.paste", json!({"text": "one\ntwo", "html": html}));
    assert_eq!(text(&s), "one\ntwo");
    let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)), "first pasted paragraph keeps its shading");
}

/// A CF_HTML ("HTML Format") clipboard payload around `html`, with the byte offsets Windows writes.
fn cf_html(html: &str) -> String {
    let n = "Version:1.0\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n".len();
    let a = html.find("<body>").map_or(0, |i| i + 6);
    let b = html.find("</body>").unwrap_or(html.len());
    format!(
        "Version:1.0\r\nStartHTML:{n:010}\r\nEndHTML:{:010}\r\nStartFragment:{:010}\r\nEndFragment:{:010}\r\n{html}",
        n + html.len(),
        n + a,
        n + b
    )
}

/// LibreOffice copies a paragraph indented on both sides as `<blockquote>`, its margins in the
/// page's stylesheet. Pasting it gives a Normal paragraph with those indents — not the
/// Quote style (centred, italic) — by Paste and by Paste Special > HTML alike.
#[test]
fn pasted_blockquote_is_an_indented_paragraph_not_a_quote() {
    let page = "<!DOCTYPE html><html><head><meta name=\"generator\" content=\"LibreOffice\"/><style type=\"text/css\">\
        blockquote { margin-left: 1cm; margin-right: 2cm; background: transparent }\
        p { line-height: 115%; margin-bottom: 0.25cm }</style></head>\
        <body><p>First plain.</p><blockquote lang=\"en-US\"><b>Bold indented.</b></blockquote><p>Last plain.</p></body></html>";
    let check = |s: &Session, left: f32, right: f32| {
        assert!(text(s).starts_with("First plain.\nBold indented.\nLast plain."), "{}", text(s));
        let q = s.doc.body.get(1).and_then(|b| b.as_para()).unwrap();
        assert_ne!(q.props.style.as_deref(), Some("Quote"), "not the Quote style");
        let rp = s.doc.styles.resolve_para(&q.props);
        assert_ne!(rp.align, doc4me_doc::props::Align::Center, "not centred");
        assert!((rp.indent_left - left).abs() < 0.1, "left {}", rp.indent_left);
        assert!((rp.indent_right - right).abs() < 0.1, "right {}", rp.indent_right);
        let rc = s.doc.styles.resolve_char(q.props.style.as_deref(), q.props_of_char(0));
        assert!(!rc.italic, "not italic");
        assert!(rc.bold, "keeps its bold");
    };
    let mut s = s();
    run(&mut s, "edit.paste", json!({"text": "First plain.\nBold indented.\nLast plain.", "html": cf_html(page)}));
    check(&s, 72.0 / 2.54, 144.0 / 2.54);
    let mut s2 = self::s();
    run(&mut s2, "edit.pasteSpecial", json!({"as": "html", "html": cf_html(page)}));
    check(&s2, 72.0 / 2.54, 144.0 / 2.54);
    // No margins given: half an inch each side.
    let mut s3 = self::s();
    run(&mut s3, "edit.paste", json!({"text": "a\nq", "html": "<p>a</p><blockquote>q</blockquote>"}));
    let q = s3.doc.body.get(1).and_then(|b| b.as_para()).unwrap();
    assert_ne!(q.props.style.as_deref(), Some("Quote"));
    assert_eq!((q.props.indent_left, q.props.indent_right), (Some(36.0), Some(36.0)));
}

fn spiked(s: &Session) -> Option<String> {
    s.building_blocks.get("Spike").map(|f| f.plain_text())
}

#[test]
fn spike_outside_the_editable_regions_changes_nothing() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Locked intro.\nFill in here.\n"));
    run(&mut s, "select.text", json!({"text": "Fill in here."}));
    run(&mut s, "review.restrict", json!({"exception": "add"}));
    run(&mut s, "review.restrict", json!({"mode": "readOnly"}));
    // Collected inside the exception: allowed.
    run(&mut s, "select.text", json!({"text": "here"}));
    run(&mut s, "edit.spike", json!({}));
    assert_eq!(spiked(&s).as_deref(), Some("here\n"));
    // Outside it: refused, and neither the document nor the Spike changes.
    let before = text(&s);
    run(&mut s, "select.text", json!({"text": "intro"}));
    assert!(s.run("edit.spike", &json!({})).is_err());
    assert_eq!(text(&s), before);
    assert_eq!(spiked(&s).as_deref(), Some("here\n"));
    // Inserting outside it: refused, and the Spike keeps what it holds.
    assert!(s.run("edit.insertSpike", &json!({})).is_err());
    assert_eq!(text(&s), before);
    assert_eq!(spiked(&s).as_deref(), Some("here\n"));
}

#[cfg(any())]
fn cells(s: &Session) -> Option<((usize, usize), (usize, usize))> {
    s.cell_range().map(|x| (x.rows, x.cols))
}

#[test]
fn horizontal_caret_skips_hidden_tracked_deletions() {
    let mut s = s();
    let text = "Aé🧪ZUVΩT";
    let before = Pos::body(0, "A".len());
    let between = Pos::body(0, "Aé".len());
    let after = Pos::body(0, "Aé🧪".len());
    let far_start = Pos::body(0, "Aé🧪ZUV".len());
    let far_end = Pos::body(0, "Aé🧪ZUVΩ".len());
    run(&mut s, "document.setText", json!({"text": text}));
    // Keep the adjacent deleted characters in separate formatting runs.
    s.doc.format_range(&before, &between, &|c| c.bold = Some(true)).unwrap();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "é🧪"}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.text", json!({"text": "Ω"}));
    run(&mut s, "text.delete", json!({}));
    assert_eq!(s.doc.para_at(&before).unwrap().deleted_ranges(), [before.off..between.off, between.off..after.off, far_start.off..far_end.off]);

    s.sel = crate::Selection::caret(before.clone());
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "Aé".len()), "visible markup still has ordinary caret stops");

    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    s.sel = crate::Selection::caret(before.clone());
    run(&mut s, "caret.right", json!({"extend": true}));
    assert_eq!(s.sel.anchor, before);
    assert_eq!(s.sel.focus, Pos::body(0, "Aé🧪Z".len()), "Right crosses the next visible character in one step");

    s.sel = crate::Selection::caret(after);
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Left crosses the previous visible character in one step");
    assert!(s.sel.is_collapsed());

    s.sel = crate::Selection::caret(Pos::body(0, "Aé🧪Z".len()));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "Aé🧪ZU".len()), "a distant deletion does not change a visible stop");
    s.sel = crate::Selection::caret(far_end);
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "Aé🧪ZU".len()), "Left also skips the later deletion");
}

#[test]
fn word_caret_skips_hidden_tracked_deletions() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "one two three"}));
    let two_start = Pos::body(0, "one ".len());
    let two_mid = Pos::body(0, "one tw".len());
    let three_start = Pos::body(0, "one two ".len());
    let end = Pos::body(0, "one two three".len());
    // Keep the deleted word split across two formatting runs.
    s.doc.format_range(&two_start, &two_mid, &|c| c.bold = Some(true)).unwrap();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "two "}));
    run(&mut s, "text.delete", json!({}));

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, two_start, "visible markup still stops at the deleted word");

    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({"extend": true}));
    assert_eq!(s.sel.anchor, Pos::body(0, 0));
    assert_eq!(s.sel.focus, three_start, "Ctrl+Right skips the hidden deleted word in one press");

    s.sel = crate::Selection::caret(two_start.clone());
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, end, "Ctrl+Right from the hidden start moves across the next visible word");

    s.sel = crate::Selection::caret(end.clone());
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, three_start);
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Ctrl+Left skips the hidden deleted word in one press");

    s.sel = crate::Selection::caret(two_start);
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0));

    // A deleted space between two visible word fragments joins them into one visible word.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "foot ball next"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": " "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    let next_start = Pos::body(0, "foot ball ".len());
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, next_start, "Ctrl+Right crosses a hidden deleted space inside a word");
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Ctrl+Left crosses back over the joined word");

    // Trailing and leading hidden deletions step to the neighbouring paragraph once no visible text remains.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "alpha beta\ngamma delta"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "beta"}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.text", json!({"text": "gamma "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "alpha ".len()));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, 0), "Ctrl+Right before a trailing deletion crosses to the next paragraph");

    s.sel = crate::Selection::caret(Pos::body(1, "gamma delta".len()));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, "gamma ".len()));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "alpha beta".len()), "Ctrl+Left after a leading deletion crosses to the previous paragraph");

    // Multi-run paragraph with separately formatted words, a far-away deletion, and adjacent deleted runs.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "alpha beta gamma delta epsilon zeta"}));
    for word in ["alpha", "gamma", "epsilon"] {
        run(&mut s, "select.text", json!({"text": word}));
        run(&mut s, "format.bold", json!({}));
    }
    let beta_mid = Pos::body(0, "alpha be".len());
    let gamma_start = Pos::body(0, "alpha beta ".len());
    s.doc.format_range(&Pos::body(0, "alpha ".len()), &beta_mid, &|c| c.italic = Some(true)).unwrap();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "beta "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.text", json!({"text": "epsilon "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    let expected_right = [
        Pos::body(0, "alpha beta ".len()),
        Pos::body(0, "alpha beta gamma ".len()),
        Pos::body(0, "alpha beta gamma delta epsilon ".len()),
        Pos::body(0, "alpha beta gamma delta epsilon zeta".len()),
    ];
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    for expected in &expected_right {
        run(&mut s, "caret.wordRight", json!({}));
        assert_eq!(s.sel.focus, *expected, "Ctrl+Right keeps the same visible word stops across formatted runs and far-away/adjacent deletions");
    }

    let expected_left =
        [Pos::body(0, "alpha beta gamma delta epsilon ".len()), Pos::body(0, "alpha beta gamma ".len()), gamma_start, Pos::body(0, 0)];
    for expected in &expected_left {
        run(&mut s, "caret.wordLeft", json!({}));
        assert_eq!(s.sel.focus, *expected, "Ctrl+Left keeps the same visible word stops across formatted runs and far-away/adjacent deletions");
    }

    // Word boundaries at paragraph edges preserve step_to_neighbor (do not skip a wholly deleted neighbor paragraph).
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "AB\nCD\nEF"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 1), "focus": Pos::body(2, 1)}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    s.sel = crate::Selection::caret(Pos::body(0, 1));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, 0), "Ctrl+Right at paragraph edge uses step_to_neighbor(skip_deleted=false)");
    s.sel = crate::Selection::caret(Pos::body(2, 1));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, "CD".len()), "Ctrl+Left at paragraph edge uses step_to_neighbor(skip_deleted=false)");
}

/// Headings numbered through a list carry their numbers, and the level's separator, into the
/// TOC entries.
#[test]
fn toc_entries_carry_heading_numbers() {
    let mut s = s();
    run(&mut s, "references.toc", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    for name in ["Alpha", "Bravo"] {
        run(&mut s, "text.pageBreak", json!({}));
        run(&mut s, "text.insert", json!({"text": name}));
        run(&mut s, "para.heading1", json!({}));
        run(&mut s, "text.newParagraph", json!({}));
    }
    let num = Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Numbered);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b)
            && p.props.style.as_deref() == Some("Heading1")
        {
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        }
    }
    run(&mut s, "references.updateToc", json!({}));
    let t = text(&s);
    assert!(t.contains("1.\tAlpha\t2") && t.contains("2.\tBravo\t3"), "{t}");
}

/// A TOC of numbered headings (`1.`…`10.`, `1.1`) builds and updates.
fn numbered_toc(styles: impl FnOnce(&mut doc4me_doc::StyleSheet)) -> Session {
    let mut s = s();
    styles(Arc::make_mut(&mut s.doc.styles));
    run(&mut s, "references.toc", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    for (k, name) in ["One", "Section", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"].iter().enumerate() {
        run(&mut s, "text.insert", json!({"text": name}));
        run(&mut s, if k == 1 { "para.heading2" } else { "para.heading1" }, json!({}));
        run(&mut s, "text.newParagraph", json!({}));
    }
    let num = Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Numbered);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b) {
            let level = match p.props.style.as_deref() {
                Some("Heading1") => 0,
                Some("Heading2") => 1,
                _ => continue,
            };
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level });
        }
    }
    run(&mut s, "references.updateToc", json!({}));
    s
}

/// The TOC entries (body index, paragraph) of a session.
fn toc_entries(s: &Session) -> Vec<(usize, doc4me_doc::Paragraph)> {
    s.doc
        .body
        .iter()
        .enumerate()
        .filter_map(|(i, b)| Some((i, b.as_para()?)))
        .filter(|(_, p)| p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC") && st != "TOCHeading"))
        .map(|(i, p)| (i, p.clone()))
        .collect()
}

#[test]
fn toc_number_tab_follows_the_number() {
    use doc4me_doc::props::{TabAlign, TabLeader, TabStop};
    // Each entry's title starts 11 pt past its number (`exact`) or at least past it, and its page
    // number is on the title's line at the right margin.
    fn check(s: &mut Session, when: &str, exact: impl Fn(&str) -> bool) {
        let margin = s.doc.sections()[0].1.margin_left;
        let width = s.doc.sections()[0].1.text_width();
        let entries = toc_entries(s);
        assert_eq!(entries.len(), 11, "{}", text(s));
        assert!(entries.iter().any(|(_, p)| p.text.starts_with("10.\t")) && entries.iter().any(|(_, p)| p.props.style.as_deref() == Some("TOC2")));
        let l = s.layout();
        for (i, p) in entries {
            let tab = p.text.find('\t').unwrap();
            let number = l.caret(&Pos::body(i, tab)).unwrap();
            let title = l.caret(&Pos::body(i, tab + 1)).unwrap();
            let page = l.caret(&Pos::body(i, p.text.rfind('\t').unwrap() + 1)).unwrap();
            let gap = title.x - number.x;
            assert!(gap > 1.0 && gap < 11.5 && (!exact(&p.text) || gap > 10.5), "{when}, {:?}: title {gap} pt past the number", p.plain_text());
            assert!(page.top == title.top && page.x > margin + width - 30.0, "{when}, {:?}: page number at {page:?}", p.plain_text());
        }
    }
    let mut s = numbered_toc(|_| {});
    check(&mut s, "built", |_| true);
    // An update reuses the level's first stop, which a wider number ("2." in a font with
    // proportional digits, "10.") still fits: only that first entry, and the level-2 entries with
    // stops of their own, get the full 11 pt.
    let own_stop = |t: &str| t.starts_with("1.\t") || t.starts_with("a.\t");
    run(&mut s, "references.updateToc", json!({}));
    check(&mut s, "updated", own_stop);
    // A hanging indent the number ends past, and a style stop before the number's end, don't
    // serve the number's tab.
    let mut s = numbered_toc(|st| {
        let toc1 = st.get_mut("TOC1").unwrap();
        toc1.para.indent_left = Some(4.0);
        toc1.para.indent_first = Some(-4.0);
        st.get_mut("TOC2").unwrap().para.tabs = Some(vec![TabStop { pos: 5.0, align: TabAlign::Left, leader: TabLeader::None }]);
    });
    check(&mut s, "short hanging indent, early style stop", |_| true);
    // The number measured at its character scale and spacing, as layout draws it.
    let mut s = numbered_toc(|st| {
        let toc1 = st.get_mut("TOC1").unwrap();
        toc1.chr.scale = Some(200.0);
        toc1.chr.spacing = Some(3.0);
    });
    check(&mut s, "scaled and spaced number", |_| true);
    // A style stop a cached Clear removes doesn't serve the tab either.
    let mut s = numbered_toc(|_| {});
    let left = |pos| TabStop { pos, align: TabAlign::Left, leader: TabLeader::None };
    Arc::make_mut(&mut s.doc.styles).get_mut("TOC2").unwrap().para.tabs = Some(vec![left(60.0)]);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b)
            && p.props.style.as_deref() == Some("TOC2")
        {
            p.props.tabs = Some(vec![left(13.0), TabStop { pos: 60.0, align: TabAlign::Clear, leader: TabLeader::None }]);
        }
    }
    run(&mut s, "references.updateToc", json!({}));
    check(&mut s, "style stop cleared", own_stop);
    // A hanging indent past the number, and a style stop of its own, do: no stop is added.
    let own = TabStop { pos: 60.0, align: TabAlign::Left, leader: TabLeader::None };
    let s = numbered_toc(|st| {
        let toc1 = st.get_mut("TOC1").unwrap();
        toc1.para.indent_left = Some(30.0);
        toc1.para.indent_first = Some(-30.0);
        st.get_mut("TOC2").unwrap().para.tabs = Some(vec![own]);
    });
    for (_, p) in toc_entries(&s) {
        let lefts: Vec<f32> = p.props.tabs.iter().flatten().filter(|t| t.align == TabAlign::Left).map(|t| t.pos).collect();
        assert!(lefts.is_empty() || lefts == [own.pos], "{:?}: inferred left stops {lefts:?}", p.plain_text());
    }
}

/// Large parameters must return and lay out within a generous wall-clock budget, so a regression
/// that loops or allocates without a cap fails here with its command id.
#[test]
fn hostile_large_params_stay_bounded() {
    const BUDGET: Duration = Duration::from_secs(5);
    let reg = cmd::registry();
    // 1 MiB makes an uncapped copy or a quadratic scan visible without making the test itself
    // expensive; the counts are large enough that an uncapped loop takes seconds.
    let big = "x".repeat(1 << 20);
    let mut deep = json!([]);
    for _ in 0..64 {
        deep = json!([deep]);
    }
    let junk = [
        json!({
            "text": big, "name": big, "label": big, "find": big, "replace": big,
            "title": big, "author": big, "path": big,
        }),
        json!({
            "count": 1_000_000_000u64, "copies": 1_000_000_000u64, "times": 1_000_000_000u64,
            "cols": 1_000_000_000u64, "rows": 1_000_000_000u64, "level": 1_000_000_000u64,
            "page": 1_000_000_000u64, "from": 1_000_000_000u64, "to": 1_000_000_000u64,
            "id": 1_000_000_000u64,
        }),
        json!({"width": 3e38, "height": 3e38, "top": -3e38, "left": 3e38}),
        json!({"path": deep}),
    ];
    for spec in reg.all() {
        if spec.id.starts_with("file.") || spec.id == "insert.picture" || spec.id == "insert.textFromFile" {
            continue;
        }
        for j in &junk {
            let mut s = Session::new(crate::sample::sample_document());
            assert_ne!(s.read_aloud.backend, crate::speech::Backend::System, "tests must never start real speech");
            let start = Instant::now();
            let r = s.run(spec.id, j);
            let elapsed = start.elapsed();
            assert!(!caught_panic(&reg, &r), "{} panicked on large params: {r:?}", spec.id);
            assert_within_budget(spec.id, elapsed, BUDGET);
            // Laying the result out is not part of the command's budget; the layout tests
            // cover long text separately. It still runs so a bad parameter reaches the layout.
            s.clamp_selection();
            let _ = s.layout();
        }
    }
}

fn assert_within_budget(id: &str, elapsed: Duration, budget: Duration) {
    assert!(elapsed <= budget, "{id} took {elapsed:?} (budget {budget:?})");
}

/// A panic that `Session::run`'s guard turned into an error, in a command or one it ran: still a
/// crash path. Only the guard's own `"{id} panicked: "` counts, not an error that echoes
/// those words.
fn caught_panic(reg: &crate::Registry, r: &Result<serde_json::Value, crate::CmdError>) -> bool {
    matches!(r, Err(crate::CmdError::Failed(m)) if m.split_once(" panicked: ").is_some_and(|(id, _)| reg.get(id).is_some()))
}

#[test]
fn commands_after_the_largest_ids_take_free_ones() {
    // A file can carry any ids, 0 and u32::MAX included: comments, notes, boxes and lists the
    // commands add take free ids, without overflowing or replacing what has the id they wrap to.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Some words here"}));
    for id in [0, u32::MAX] {
        let blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::new())];
        s.doc.parts.insert(id, doc4me_doc::Part { kind: doc4me_doc::PartKind::Comment, blocks, ..Default::default() });
        s.doc.comments.insert(id, doc4me_doc::Comment { part: id, ..Default::default() });
    }
    Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Bullet);
    Arc::make_mut(&mut s.doc.numbering).abstracts[0].id = u32::MAX;
    Arc::make_mut(&mut s.doc.numbering).nums[0].id = u32::MAX;
    Arc::make_mut(&mut s.doc.numbering).nums[0].abstract_id = u32::MAX;
    let before = s.doc.clone();
    assert_eq!(run(&mut s, "review.newComment", json!({"text": "new"})), json!({"id": 1, "story": 1}));
    assert_eq!(run(&mut s, "review.reply", json!({"id": 0, "text": "re"})), json!({"id": 2}));
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(run(&mut s, "list.define", json!({"levels": []}))["num"], 2);
    assert_eq!(run(&mut s, "references.footnote", json!({"text": "note"}))["id"], 3);
    for id in ["insert.wordArt", "insert.textBox"] {
        run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
        run(&mut s, id, json!({"text": "Box"}));
    }
    assert_eq!((s.doc.parts.len(), s.doc.comments.len()), (before.parts.len() + 5, 4));
    assert!(before.parts.iter().all(|(k, p)| s.doc.parts.get(k) == Some(p)));
    assert!(before.comments.iter().all(|(k, c)| s.doc.comments.get(k) == Some(c)));
    let n = &s.doc.numbering;
    assert!(before.numbering.nums.iter().all(|x| n.nums.contains(x)) && before.numbering.abstracts.iter().all(|a| n.abstracts.contains(a)));
    let unique = |ids: Vec<u32>| ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len();
    assert!(unique(n.nums.iter().map(|x| x.id).collect()) && unique(n.abstracts.iter().map(|a| a.id).collect()), "{n:?}");
    assert_eq!(n.nums.len(), 3);
}

fn para_style(s: &Session, i: usize) -> Option<String> {
    s.doc.para_at(&Pos::body(i, 0)).and_then(|p| p.props.style.clone())
}

/// #9203: `styles.modify` rejects unknown keys in `para` and `chr` (such as snake_case names)
/// instead of silently dropping them, while applying camelCase `ParaProps` fields.
#[test]
fn styles_modify_rejects_unknown_para_and_chr_fields() {
    let mut s = s();
    let err = s
        .run("styles.modify", &json!({"style": "Heading1", "para": {"space_before": 123, "page_break_before": true}, "chr": {"size": 33}}))
        .unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(_)), "expected Params error, got {err:?}");
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_ne!(h1.chr.size, Some(33.0), "rejected para block must not partially apply chr");

    let err = s.run("styles.modify", &json!({"style": "Heading1", "chr": {"unknownKey": true}})).unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(_)), "expected Params error, got {err:?}");

    // #9291: unknown keys inside nested structs (such as Borders / Border) are rejected too,
    // naming the path and expected fields.
    let err = s.run("styles.modify", &json!({"style": "Heading1", "para": {"borders": {"Top": {"width": 1.0}}}})).unwrap_err();
    assert!(
        matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`para.borders`") && msg.contains("`Top`") && msg.contains("`top`")),
        "{err:?}"
    );
    let err = s.run("styles.modify", &json!({"style": "Heading1", "para": {"borders": {"top": {"bogus": 1.0}}}})).unwrap_err();
    assert!(
        matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`para.borders.top`") && msg.contains("`bogus`") && msg.contains("`width`")),
        "{err:?}"
    );
    let err = s.run("styles.modify", &json!({"style": "Heading1", "para": {"lineSpacing": {"Multiple": 1.5}}})).unwrap_err();
    assert!(
        matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`para.lineSpacing`") && msg.contains("`Multiple`") && msg.contains("expected `rule` or `value`")),
        "{err:?}"
    );
    // #9635: type/missing errors inside gradient stops keep the full `textEffects.fill.stops[i].field` path.
    let err = s
        .run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": {"type": "gradient", "stops": [{"pos": "bad"}]}}}}))
        .unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`chr.textEffects.fill.stops[0].pos`")), "{err:?}");

    s.run(
        "styles.modify",
        &json!({"style": "Heading1", "para": {"spaceBefore": 123.0, "pageBreakBefore": true, "borders": {"top": {"width": 1.5, "style": "single"}}}}),
    )
    .unwrap();
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_eq!(h1.para.space_before, Some(123.0));
    assert_eq!(h1.para.page_break_before, Some(true));
    assert!(h1.para.borders.as_ref().and_then(|b| b.top).is_some_and(|t| (t.width - 1.5).abs() < 0.01));
}

#[test]
fn styles_modify_numeric_text_fill_tags_match_decoder_and_reject_unknown_fields() {
    use doc4me_doc::Rgb;
    use doc4me_doc::wordart::{GradStop, TextFill};

    let samples = [
        TextFill::None,
        TextFill::Solid { color: Rgb(10, 20, 30), transparency: 15.0 },
        TextFill::Gradient { stops: vec![GradStop { pos: 0.0, color: Rgb(1, 2, 3), transparency: 5.0 }], angle: 135.0 },
    ];

    let mut matched = Vec::new();
    for index in 0..samples.len() as u64 {
        let mut decoded_sample = None;
        for sample in &samples {
            let mut obj = serde_json::to_value(sample).unwrap().as_object().unwrap().clone();
            obj.insert("type".to_string(), json!(index));
            let mut s_ok = s();
            if s_ok.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": serde_json::Value::Object(obj)}}})).is_ok() {
                let got = s_ok.doc.styles.get("Heading1").unwrap().chr.text_effects.as_ref().unwrap().fill.clone().unwrap();
                if std::mem::discriminant(&got) == std::mem::discriminant(sample) {
                    assert_eq!(got, *sample);
                    decoded_sample = Some(sample);
                    break;
                }
            }
        }
        let sample = decoded_sample.unwrap_or_else(|| panic!("numeric tag {index} did not decode to any TextFill variant"));
        matched.push(std::mem::discriminant(sample));

        let mut obj = serde_json::to_value(sample).unwrap().as_object().unwrap().clone();
        obj.insert("type".to_string(), json!(index));
        obj.insert("bogus".to_string(), json!(1));
        let mut s_err = s();
        let before = s_err.doc.styles.get("Heading1").unwrap().clone();
        let err =
            s_err.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": serde_json::Value::Object(obj)}}})).unwrap_err();
        assert!(matches!(err, crate::CmdError::Params(ref detail) if detail.contains("unknown field") && detail.contains("bogus")), "{err:?}");
        assert_eq!(s_err.doc.styles.get("Heading1"), Some(&before));
    }
    assert_eq!(matched.len(), samples.len());
}

/// The Paragraph dialog's indents in points win over indents in characters, as in Word: a
/// document from WPS with `w:firstLineChars="400" w:firstLine="1417"` set to a first line of
/// 2.5 cm keeps 2.5 cm, not four characters. The paragraph's own characters and its style's are
/// cancelled; a paragraph without any is left without, and characters given with it stay.
#[test]
fn para_set_indents_in_points_win_over_indents_in_characters() {
    use doc4me_doc::{Path, Pos};
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "One"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "Two"}));
    let own = |s: &Session, i: usize| s.doc.para_at(&Pos::body(i, 0)).unwrap().props.clone();
    let shown = |s: &Session, i: usize| s.doc.styles.resolve_para(&own(s, i));
    {
        let p = &mut s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        (p.indent_first_chars, p.indent_first) = (Some(4.0), Some(70.85));
    }
    assert!((shown(&s, 0).indent_first - 70.85).abs() > 1.0, "four characters, not the points beside them");
    let cm = 2.5 * 72.0 / 2.54;

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "para.set", json!({"props": {"indentFirst": cm}}));
    assert_eq!((own(&s, 0).indent_first, own(&s, 0).indent_first_chars), (Some(cm), Some(0.0)));
    assert!((shown(&s, 0).indent_first - cm).abs() < 0.01, "2.5 cm on the page");

    s.sel = crate::Selection::caret(Pos::body(1, 0));
    run(&mut s, "para.set", json!({"props": {"indentFirst": cm}}));
    assert_eq!(own(&s, 1).indent_first_chars, None, "no characters to cancel, none written");

    // The style's characters, on the start edge through `onPage`, give way too.
    run(&mut s, "styles.modify", json!({"style": "Normal", "para": {"indentLeftChars": 2.0}}));
    run(&mut s, "para.set", json!({"props": {}, "onPage": {"left": 36.0}}));
    assert_eq!((own(&s, 1).indent_left, own(&s, 1).indent_left_chars), (Some(36.0), Some(0.0)));
    assert!((shown(&s, 1).indent_left - 36.0).abs() < 0.01);

    // Characters given along with the points are kept.
    run(&mut s, "para.set", json!({"props": {"indentFirst": 24.0, "indentFirstChars": 2.0}}));
    assert_eq!(own(&s, 1).indent_first_chars, Some(2.0));
}

fn column_doc() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "abcdef\nabcdef\nabcdef"}));
    s
}

/// #4685: Home › Paragraph › Shading on text selected inside a paragraph shades that text, as in
/// Word, so No Color takes off a text shading a file gave it (an orange "highlight" from a .docx is
/// `w:shd`, which Text Highlight Color › No Color leaves, in Word too). A caret or a whole
/// paragraph still shades the paragraph.
#[test]
fn shading_selected_text_shades_the_text_and_no_color_clears_it() {
    let orange = doc4me_doc::Rgb::parse("FFA500");
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Orange text here"}));
    run(&mut s, "select.text", json!({"text": "Orange"}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(0).shading, p.props_of_char(7).shading), (None, orange, None));
    // Highlight › No Color doesn't take it off; Shading › No Color does.
    run(&mut s, "format.highlight", json!({"color": "none"}));
    assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().props_of_char(0).shading, orange);
    run(&mut s, "para.shading", json!({"color": null}));
    assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().props_of_char(0).shading, None);
    // A caret, or the whole paragraph, shades the paragraph and leaves the text alone.
    for whole in [false, true] {
        let mut s = self::s();
        run(&mut s, "text.insert", json!({"text": "Orange text here"}));
        run(&mut s, if whole { "select.all" } else { "caret.left" }, json!({}));
        run(&mut s, "para.shading", json!({"color": "FFA500"}));
        let p = s.doc.para_at(&s.sel.focus).unwrap();
        assert_eq!((p.props.shading, p.props_of_char(0).shading), (orange, None), "whole: {whole}");
    }
    // All the text of a paragraph that isn't the last is still text: a selection with its mark
    // would end at the next paragraph's start.
    let mut s = self::s();
    run(
        &mut s,
        "document.setText",
        json!({"text": "Word
More"}),
    );
    run(&mut s, "select.text", json!({"text": "Word"}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(0).shading), (None, orange));
    // A selected text box shades its anchor's paragraph, not every line of the box.
    let mut s = self::s();
    run(&mut s, "text.insert", json!({"text": "Anchor"}));
    run(&mut s, "insert.textBox", json!({"text": "Inside"}));
    let id = s.doc.parts.iter().find(|(_, p)| p.kind == doc4me_doc::PartKind::TextBox).map(|(id, _)| *id).unwrap();
    let end = s.doc.text_box_anchor(id).unwrap();
    let start = doc4me_doc::Pos { off: end.off - doc4me_doc::para::OBJ.len_utf8(), ..end.clone() };
    run(&mut s, "select.range", json!({"anchor": start, "focus": end}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let boxed = s.doc.parts.get(&id).and_then(|p| p.blocks.first()).and_then(|b| b.as_para()).unwrap();
    assert_eq!(boxed.props_of_char(0).shading, None, "the box's text isn't shaded");
    assert_eq!(s.doc.para_at(&end).unwrap().props.shading, orange);
    // A selected field is text (its object character isn't a drawing): No Color clears its shading.
    let mut s = self::s();
    run(&mut s, "text.insert", json!({"text": "Page "}));
    run(&mut s, "insert.pageNumber", json!({"position": "current"}));
    let end = s.sel.focus.clone();
    let start = doc4me_doc::Pos { off: end.off - doc4me_doc::para::OBJ.len_utf8(), ..end.clone() };
    run(&mut s, "select.range", json!({"anchor": start, "focus": end}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let p = s.doc.para_at(&end).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(start.off).shading), (None, orange), "the field is shaded");
    run(&mut s, "para.shading", json!({"color": null}));
    assert_eq!(s.doc.para_at(&end).unwrap().props_of_char(start.off).shading, None);
    // Borders and Shading › Apply to: Paragraph shades the paragraph, whatever is selected.
    run(&mut s, "select.text", json!({"text": "Page"}));
    run(&mut s, "para.shading", json!({"color": "FFA500", "paragraph": true}));
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(0).shading), (orange, None));
}

/// The shading of the cell holding `pos`.
fn cell_shading(s: &Session, pos: &Pos) -> Option<doc4me_doc::Rgb> {
    let (tp, r, c) = pos.path.cell().expect("in a cell");
    s.doc.table(pos.story, &tp).and_then(|t| t.rows.get(r)).and_then(|row| row.cells.get(c)).and_then(|cl| cl.props.shading)
}

/// #4685 review: in a cell's last paragraph all of its text stands for the paragraph with its
/// mark (a selection can't reach the next paragraph's start there), so Shading doesn't shade it as
/// text; part of the text is text. What isn't text shades the cell.
#[test]
fn shading_all_of_a_cells_last_paragraph_shades_the_cell() {
    let orange = doc4me_doc::Rgb::parse("FFA500");
    for (from, to, whole) in [(0, 9, true), (0, 4, false)] {
        let mut s = s();
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
        run(&mut s, "text.insert", json!({"text": "Cell text"}));
        let cell = s.sel.focus.clone();
        assert!(cell.path.cell().is_some());
        run(&mut s, "select.range", json!({"anchor": Pos { off: from, ..cell.clone() }, "focus": Pos { off: to, ..cell.clone() }}));
        run(&mut s, "para.shading", json!({"color": "FFA500"}));
        let p = s.doc.para_at(&cell).unwrap();
        let want = if whole { (orange, None, None) } else { (None, None, orange) };
        assert_eq!((cell_shading(&s, &cell), p.props.shading, p.props_of_char(0).shading), want, "{from}..{to}");
    }
}

/// #7873: with the caret in a table cell, Home › Paragraph › Shading shades the cell, to its edges, as in Word: a
/// paragraph's shading stops at the cell's margins. No Color takes it off, with a shading the paragraph carries;
/// Borders and Shading › Apply to: Paragraph still shades the paragraph.
#[test]
fn shading_in_a_table_cell_shades_the_cell() {
    let orange = doc4me_doc::Rgb::parse("FFA500");
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "text.insert", json!({"text": "Cell"}));
    let cell = s.sel.focus.clone();
    let shadings = |s: &Session| (cell_shading(s, &cell), s.doc.para_at(&cell).unwrap().props.shading);
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    assert_eq!(shadings(&s), (orange, None), "the cell is shaded, not its paragraph");
    let other = s.doc.table(cell.story, &cell.path.cell().unwrap().0).and_then(|t| t.rows.get(1)).and_then(|r| r.cells.first()).unwrap();
    assert_eq!(other.props.shading, None, "only the caret's cell");
    run(&mut s, "para.shading", json!({"color": "FFA500", "paragraph": true}));
    assert_eq!(shadings(&s), (orange, orange), "Apply to: Paragraph shades the paragraph");
    run(&mut s, "para.shading", json!({"color": null}));
    assert_eq!(shadings(&s), (None, None), "No Color clears the cell and the paragraph");
}

#[test]
fn list_buttons_follow_the_paragraphs_own_level() {
    use crate::cmd::para::{ListButtons, list_buttons};
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "item"}));
    let state = |s: &Session| {
        let rp = s.doc.para_at(&s.sel.focus).map(|p| s.doc.styles.resolve_para(&p.props));
        list_buttons(&s.doc, rp.and_then(|r| r.numbering))
    };
    assert_eq!(state(&s), ListButtons::default(), "plain text: no list button on");
    run(&mut s, "para.bullets", json!({}));
    assert_eq!(state(&s), ListButtons { bullets: true, numbering: false, multilevel: false });
    // A bulleted list whose second level is numbered: at level 2 the paragraph is numbered.
    let num = s.doc.para_at(&s.sel.focus).unwrap().props.numbering.unwrap().num;
    let numbered = doc4me_doc::numbering::Level { text: "%2.".into(), ..Default::default() };
    Arc::make_mut(&mut s.doc.numbering).nums.iter_mut().find(|n| n.id == num).unwrap().level_overrides.push((1, numbered));
    run(&mut s, "para.listLevel", json!({"level": 1}));
    assert_eq!(state(&s), ListButtons { bullets: false, numbering: true, multilevel: false });
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(state(&s), ListButtons::default(), "Numbering toggles off the paragraph's effective numbered level");
    run(&mut s, "para.numbering", json!({}));
    run(&mut s, "para.listLevel", json!({"level": 1}));
    assert_eq!(state(&s), ListButtons { bullets: false, numbering: true, multilevel: false }, "1. a. i. is not multilevel");
    // Legal numbering (1. 1.1. 1.1.1.) numbers levels together, even on its first level. (Its
    // first level reads like "1." numbering, which the button would toggle off, so start plain.)
    run(&mut s, "para.numbering", json!({"off": true}));
    run(&mut s, "para.multilevel", json!({"kind": "legal"}));
    run(&mut s, "para.listLevel", json!({"level": 0}));
    assert_eq!(state(&s), ListButtons { bullets: false, numbering: true, multilevel: true });
    run(&mut s, "para.listLevel", json!({"level": 2}));
    assert!(state(&s).multilevel);
    run(&mut s, "para.numbering", json!({"off": true}));
    assert_eq!(state(&s), ListButtons::default());
}

// Hand-written synthetic fixture (no system dictionary data).

// Hand-written synthetic fixtures (no system dictionary data): Spain's has `vosotros` forms,
// Uruguay's has `vos` ones' verbs only (the forms come from the voseo rules).

/// The result of the formula field in cell `c` of row `r` of the first table, if there is one.
fn formula_result(s: &Session, r: usize, c: usize) -> Option<String> {
    let t = s.doc.body.iter().find_map(|b| b.as_table())?;
    t.rows.get(r)?.cells.get(c)?.blocks.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| match o {
        doc4me_doc::InlineObject::Field { instr, result, .. } if instr.starts_with('=') => Some(result.clone()),
        _ => None,
    })
}

/// A 4 × 4 matrix (values 1 to 9 under the header) with an empty fifth row; the caret in its
/// second cell.
fn formula_table() -> Session {
    let mut s = s();
    run(&mut s, "table.quick", json!({"kind": "matrix"}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 3, 1, 0], "off": 0}}));
    run(&mut s, "table.insertRowBelow", json!({}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 4, 1, 0], "off": 0}}));
    s
}

#[test]
fn table_formula_reads_cell_references_and_functions() {
    let mut s = formula_table();
    let r = run(&mut s, "table.formula", json!({"formula": "=B2+B3*2"}));
    assert_eq!(r["result"], "9");
    assert_eq!(formula_result(&s, 4, 1).as_deref(), Some("9"));
    let mut s = formula_table();
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=IF(SUM(ABOVE)>10, 1, 0)"}))["result"], "1");
    let mut s = formula_table();
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(B2:C3) \\# \"0.00\""}))["result"], "12.00");
}

#[test]
fn table_formula_bare_function_name_takes_its_direction_from_the_cell() {
    let mut s = formula_table();
    let r = run(&mut s, "table.formula", json!({"formula": "=SUM"}));
    assert_eq!((r["formula"].as_str(), r["result"].as_str()), (Some("=SUM(ABOVE)"), Some("12")));
}

/// A formula's `\*` switches format its result when the formula is inserted and when Update Field
/// works it out again.
#[test]
fn table_formula_results_take_the_format_switches() {
    for (formula, inserted, updated) in [
        (r"=SUM(ABOVE) \* CardText", "twelve", "twenty-one"),
        (r"=SUM(ABOVE) \* CardText \* Caps", "Twelve", "Twenty-one"),
        (r"=SUM(ABOVE) \* OrdText \* Upper", "TWELFTH", "TWENTY-FIRST"),
        (r"=SUM(ABOVE) \* MERGEFORMAT", "12", "21"),
    ] {
        let mut s = formula_table();
        let r = run(&mut s, "table.formula", json!({"formula": formula}));
        assert_eq!((r["formula"].as_str(), r["result"].as_str()), (Some(formula), Some(inserted)));
        run(
            &mut s,
            "select.range",
            json!({"anchor": {"story": "body", "path": [1, 1, 1, 0], "off": 0}, "focus": {"story": "body", "path": [1, 1, 1, 0], "off": 1}}),
        );
        run(&mut s, "text.insert", json!({"text": "10"}));
        run(&mut s, "references.updateFields", json!({}));
        assert_eq!(formula_result(&s, 4, 1).as_deref(), Some(updated), "{formula}");
    }
}

#[test]
fn table_formula_results_take_dollar_text_and_hex() {
    for (formula, inserted, updated) in [
        (r"=SUM(ABOVE) \* DollarText", "twelve and 00/100", "twenty-one and 00/100"),
        (r"=SUM(ABOVE) \* DollarText \* Upper", "TWELVE AND 00/100", "TWENTY-ONE AND 00/100"),
        (r"=SUM(ABOVE) \* Hex", "C", "15"),
    ] {
        let mut s = formula_table();
        let r = run(&mut s, "table.formula", json!({"formula": formula}));
        assert_eq!((r["formula"].as_str(), r["result"].as_str()), (Some(formula), Some(inserted)));
        run(
            &mut s,
            "select.range",
            json!({"anchor": {"story": "body", "path": [1, 1, 1, 0], "off": 0}, "focus": {"story": "body", "path": [1, 1, 1, 0], "off": 1}}),
        );
        run(&mut s, "text.insert", json!({"text": "10"}));
        run(&mut s, "references.updateFields", json!({}));
        assert_eq!(formula_result(&s, 4, 1).as_deref(), Some(updated), "{formula}");
    }
}

/// A one-column table (no header row) holding `cells`, in a document whose default language
/// is `lang`; the caret ends in the last cell.
fn column_table(lang: &str, cells: &[&str]) -> Session {
    let mut s = s();
    run(&mut s, "review.language", json!({"lang": lang, "default": true}));
    run(&mut s, "insert.table", json!({"rows": cells.len(), "cols": 1}));
    for (k, c) in cells.iter().enumerate() {
        if k > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        if !c.is_empty() {
            run(&mut s, "text.insert", json!({"text": c}));
        }
    }
    s
}

/// #836: table formulas read each cell in its language and write the result with its decimal
/// separator.
#[test]
fn table_formula_reads_and_writes_decimal_comma_in_polish() {
    let mut s = column_table("pl-PL", &["3,50", "2,25", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "5,75");
    let mut s = column_table("pl-PL", &["1 250,00", "100", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "1350");
    let mut s = column_table("pl-PL", &["1\u{a0}250,50 zł", "100", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "1350,50");
    let mut s = column_table("en-US", &["$1,250.50", "3.25", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "1253.75");
}

#[test]
fn updating_table_formulas_does_not_drop_malformed_grouping_commas() {
    for (lang, operand, result) in [("en-US", "1,5", "0"), ("en-US", "190,00", "0"), ("en-US", "1,234", "1234"), ("de-DE", "190,00", "190")] {
        let mut s = column_table(lang, &["10", ""]);
        run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}));
        assert_eq!(formula_result(&s, 1, 0).as_deref(), Some("10"));
        let table = s.doc.body.iter().position(|block| block.as_table().is_some()).unwrap();
        run(
            &mut s,
            "select.range",
            json!({"anchor": {"story": "body", "path": [table, 0, 0, 0], "off": 0}, "focus": {"story": "body", "path": [table, 0, 0, 0], "off": 2}}),
        );
        run(&mut s, "text.insert", json!({"text": operand}));
        run(&mut s, "references.updateFields", json!({}));
        assert_eq!(formula_result(&s, 1, 0).as_deref(), Some(result), "{lang}: {operand}");
    }

    // A direct reference should report a nonnumeric cell rather than multiply the stripped digits.
    let mut s = column_table("en-US", &["190,00", ""]);
    let err = s.run("table.formula", &json!({"formula": "=A1*100"})).unwrap_err();
    assert_eq!(err, crate::CmdError::Failed("A1 doesn't hold a number".into()));
    assert_eq!(formula_result(&s, 1, 0), None);
}

/// Text typed right after a footnote or endnote number is plain body text, not another raised number.
#[test]
fn typing_after_a_note_number_is_not_superscript() {
    for (cmd_id, style) in [("references.footnote", "FootnoteReference"), ("references.endnote", "EndnoteReference")] {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": "One"}));
        run(&mut s, cmd_id, json!({"text": "Note"}));
        s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
        assert_eq!(s.doc.para_at(&s.sel.focus).and_then(|p| p.props_at(p.len()).style.clone()).as_deref(), Some(style));
        assert_eq!(s.typing_props().style, None, "{cmd_id}");
        run(&mut s, "text.insert", json!({"text": " after"}));
        let end = s.doc.end_of(StoryRef::Body);
        assert_eq!(s.doc.para_at(&end).map(|p| p.props_of_char(p.len() - 1).style.clone()), Some(None), "{cmd_id}");
    }
}

#[test]
fn page_down_and_up_move_by_a_page_in_the_continuous_views() {
    // Web Layout, Draft and Outline are one long page: Page Down/Up move as far as they do
    // between the pages of Print Layout.
    let after_page_down = |view: &str| {
        let mut s = s();
        for i in 0..200 {
            run(&mut s, "text.insert", json!({"text": format!("Paragraph {i}")}));
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, view, json!({}));
        run(&mut s, "caret.docStart", json!({}));
        let start = s.sel.focus.clone();
        run(&mut s, "caret.pageDown", json!({}));
        let down = s.sel.focus.clone();
        run(&mut s, "caret.pageUp", json!({}));
        assert_eq!(s.sel.focus, start, "{view}: Page Up goes back");
        run(&mut s, "caret.docEnd", json!({}));
        let end = s.sel.focus.clone();
        run(&mut s, "caret.pageDown", json!({}));
        assert_eq!(s.sel.focus, end, "{view}: Page Down stops at the end");
        down
    };
    let print = after_page_down("view.printLayout");
    assert!(print.path.0[0] > 10, "Print Layout: Page Down goes to the next page: {print:?}");
    for view in ["view.draft", "view.outline", "view.webLayout"] {
        assert_eq!(after_page_down(view), print, "{view}");
    }
}

#[test]
fn page_down_and_up_never_stay_on_a_line_in_the_continuous_views() {
    use doc4me_doc::props::LineSpacing;

    // The text area is less than an inch high, so the views use a 72 pt step. A step can cross
    // different numbers of 30 pt lines in the two directions. Start inside the document so the
    // test exercises movement in both directions without running into the first line.
    let lead_in = 12;
    let long = "Lorem ipsum dolor sit amet ".repeat(2);
    let text = format!("{}{long}{}", "a\n".repeat(lead_in), "\na".repeat(60));
    for view in ["view.draft", "view.outline", "view.webLayout"] {
        let mut s = Session::new(doc4me_doc::Document::from_text(&text));
        run(&mut s, "layout.margins", json!({"top": 370, "bottom": 370}));
        for (i, path) in s.doc.para_paths(StoryRef::Body).iter().enumerate() {
            let p = s.doc.para_mut(StoryRef::Body, path).unwrap();
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            p.props.line_spacing = Some(LineSpacing::Exactly(30.0));
            if i != lead_in {
                p.props.indent_right = Some(700.0);
            }
        }
        run(&mut s, view, json!({}));
        run(&mut s, "caret.set", json!({"pos": {"block": lead_in}}));
        run(&mut s, "caret.end", json!({}));
        assert_eq!(s.sel.focus, Pos::body(lead_in, long.len()), "{view}: the long paragraph is one line");
        let mut at = s.sel.focus.clone();
        let layout = s.layout();
        let start = layout.caret(&at).unwrap();
        let first = layout.caret(&Pos::body(0, 0)).unwrap();
        assert!(start.top - first.top > 3.0 * 72.0, "{view}: there is room above the long line for all three reverse steps");
        for step in 0..3 {
            run(&mut s, "caret.pageDown", json!({}));
            assert!(s.sel.focus.path > at.path, "{view}: Page Down {step} moves to a later paragraph from {at:?}");
            at = s.sel.focus.clone();
            if step == 0 {
                let next = s.layout().caret(&at).unwrap();
                assert!(next.x < start.x, "{view}: the destination line ends left of the starting caret");
            }
        }
        for step in 0..3 {
            run(&mut s, "caret.pageUp", json!({}));
            assert!(s.sel.focus.path < at.path, "{view}: Page Up {step} moves to an earlier paragraph from {at:?}");
            at = s.sel.focus.clone();
        }
    }
}

#[test]
fn page_down_extends_a_selection_that_ends_in_collapsed_outline_text() {
    // Selecting a collapsed heading and its content ends the selection in hidden text; Page Down
    // still extends it from where it shows (the heading), keeping its anchor.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "First"}));
    for i in 0..5 {
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text": format!("Hidden {i}")}));
    }
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "Second"}));
    for i in 0..200 {
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text": format!("Shown {i}")}));
    }
    run(&mut s, "view.outline", json!({}));
    for block in [0, 6] {
        run(&mut s, "caret.set", json!({"pos": {"block": block}}));
        run(&mut s, "outline.promoteToHeading1", json!({}));
    }
    run(&mut s, "outline.collapse", json!({"block": 0}));
    run(&mut s, "outline.selectSubtree", json!({"block": 0}));
    let anchor = s.sel.anchor.clone();
    assert_eq!(s.sel.focus.path.0, [5], "the selection ends in the last hidden paragraph");
    assert!(s.layout().caret(&s.sel.focus).is_none(), "the outline doesn't show its end");
    run(&mut s, "caret.pageDown", json!({"extend": true}));
    assert_eq!(s.sel.anchor, anchor, "the anchor stays");
    assert!(s.sel.focus.path.0[0] > 6, "Page Down extends the selection a page on: {:?}", s.sel.focus);
    assert!(s.layout().caret(&s.sel.focus).is_some(), "to a place the outline shows");
}

#[test]
fn page_down_and_up_reach_the_ends_on_first_and_last_page() {
    let mut s = s();
    for i in 0..80 {
        if i > 0 {
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": format!("Paragraph {i}")}));
    }
    let pages = s.layout().pages.len();
    assert!(pages >= 2, "expected a multi-page document, got {pages}");
    run(&mut s, "caret.docStart", json!({}));
    let start = s.sel.focus.clone();
    // Advance page by page until the last page, then one more PageDown must reach the end.
    for _ in 0..pages {
        run(&mut s, "caret.pageDown", json!({}));
    }
    let end = s.doc.end_of(doc4me_doc::StoryRef::Body);
    assert_eq!(s.sel.focus, end, "PageDown on the last page reaches the end of the document");
    // Step back page by page until page 0, then one more PageUp must reach the start.
    for _ in 0..pages {
        run(&mut s, "caret.pageUp", json!({}));
    }
    assert_eq!(s.sel.focus, start, "PageUp on the first page reaches the start of the document");
}
