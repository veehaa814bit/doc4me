//! Right-to-left editing commands: paragraph direction, alignment as seen on the page, font
//! commands on Persian text, arrow keys in bidirectional text, DOCX save and open.

use doc4me_doc::{Pos, StoryRef};
use serde_json::json;

use crate::Session;

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A session with `text` (paragraphs split on `\n`), every paragraph right to left when `rtl`.
fn session(text: &str, rtl: bool) -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "document.setText", json!({"text": text}));
    if rtl {
        run(&mut s, "select.all", json!({}));
        run(&mut s, "para.rtl", json!({}));
        run(&mut s, "caret.docStart", json!({}));
    }
    s
}

#[test]
fn bold_and_italic_buttons_follow_what_a_complex_script_run_shows() {
    // Thai marked `w:cs` with `w:b`/`w:i` and no `w:bCs`/`w:iCs` is drawn plain, so the buttons
    // are off and the first click makes it bold and italic.
    let mut s = session("ทดสอบ", false);
    let p = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    for r in &mut p.runs {
        (r.props.cs, r.props.bold, r.props.italic) = (Some(true), Some(true), Some(true));
    }
    run(&mut s, "select.all", json!({}));
    let state = run(&mut s, "format.state", json!({}));
    assert_eq!((state["bold"].as_bool(), state["italic"].as_bool()), (Some(false), Some(false)));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "format.italic", json!({}));
    let c = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props_of_char(0).clone();
    assert_eq!((c.bold_cs, c.italic_cs), (Some(true), Some(true)));
    let state = run(&mut s, "format.state", json!({}));
    assert_eq!((state["bold"].as_bool(), state["italic"].as_bool()), (Some(true), Some(true)));

    // A right-to-left run is drawn with its complex-script values too.
    let mut s = session("שלום", true);
    let p = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    for r in &mut p.runs {
        (r.props.rtl, r.props.bold, r.props.bold_cs, r.props.italic, r.props.italic_cs) =
            (Some(true), Some(true), Some(false), Some(true), Some(false));
    }
    run(&mut s, "select.all", json!({}));
    let state = run(&mut s, "format.state", json!({}));
    assert_eq!((state["bold"].as_bool(), state["italic"].as_bool()), (Some(false), Some(false)));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "format.italic", json!({}));
    let c = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props_of_char(0).clone();
    assert_eq!((c.bold, c.bold_cs, c.italic, c.italic_cs), (Some(true), Some(true), Some(true), Some(true)));
}

#[test]
fn word_moves_skip_hidden_deletions_in_rtl_text() {
    let mut s = session("אב גדה וז", true);
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "גדה "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    let third_word = "אב גדה ".len();
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus.off, third_word, "Ctrl+Left skips the hidden deleted word in RTL text");
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus.off, 0, "Ctrl+Right skips back across the hidden deleted word in RTL text");
}

/// #4198: inserting a styled table, typing Arabic into the header row with `para.rtl` and
/// saving as DOCX keeps `w:bCs` beside `w:b` in the table style's header row and first column.
#[test]
fn arabic_table_header_row_and_modified_styles_carry_complex_script_bold_and_italic() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2, "style": "Grid Table 4 – Blue"}));
    run(&mut s, "para.rtl", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": "العنوان"}));
    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let reopened = crate::io::open_bytes("x.docx", &bytes).unwrap();
    let blue = reopened.styles.table_style("GridTable4AccentBlue").unwrap();
    assert_eq!((blue.parts.header_chr.bold, blue.parts.header_chr.bold_cs), (Some(true), Some(true)));
    assert_eq!((blue.parts.first_col_chr.bold, blue.parts.first_col_chr.bold_cs), (Some(true), Some(true)));

    // Modifying a style's bold or italic without an explicit complex-script value formats both
    // scripts, while an explicit `boldCs` / `italicCs` still wins.
    run(&mut s, "styles.modify", json!({"style": "Heading 1", "chr": {"bold": true, "italic": true}}));
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((h1.chr.bold, h1.chr.bold_cs, h1.chr.italic, h1.chr.italic_cs), (Some(true), Some(true), Some(true), Some(true)));
    run(&mut s, "styles.modify", json!({"style": "Heading 1", "chr": {"bold": true, "boldCs": false, "italic": false}}));
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((h1.chr.bold, h1.chr.bold_cs, h1.chr.italic, h1.chr.italic_cs), (Some(true), Some(false), Some(false), Some(false)));
    run(&mut s, "styles.modify", json!({"style": "Heading 1", "chr": {"bold": true}}));
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((h1.chr.bold, h1.chr.bold_cs), (Some(true), Some(false)), "omitted boldCs keeps a distinct complex-script override");
    run(&mut s, "styles.modify", json!({"style": "TOC Heading", "chr": {"font": "Georgia", "bold": true}}));
    let toc = s.doc.styles.get("TOCHeading").unwrap();
    assert_eq!(toc.chr.bold_cs, None, "child style keeps inheriting parent's distinct complex-script override");
    let styles = std::sync::Arc::make_mut(&mut s.doc.styles);
    styles.default_chr.italic = Some(true);
    styles.default_chr.italic_cs = Some(false);
    run(&mut s, "styles.modify", json!({"style": "Normal", "chr": {"italic": true}}));
    let normal = s.doc.styles.get("Normal").unwrap();
    assert_eq!(normal.chr.italic_cs, None, "style keeps inheriting document default's distinct complex-script override");
}
