//! Symbols that keep their own font (`w:sym`).
use super::*;
use doc4me_doc::Path;

/// Type like a person, one character at a time.
fn typ(s: &mut Session, keys: &str) {
    for c in keys.chars() {
        run(s, "text.insert", json!({"text": c.to_string()}));
    }
}

#[test]
fn an_inserted_symbol_keeps_its_font_when_the_text_font_changes() {
    // Insert › Symbol in Wingdings, then the whole document set in Times New Roman: the
    // symbol stays a check mark (as Word keeps a `w:sym` character's font).
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ab"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.symbol", json!({"char": "\u{F0FC}", "font": "Wingdings"}));
    run(&mut s, "text.insert", json!({"text": "c"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.font", json!({"name": "Times New Roman"}));
    assert_eq!(text(&s), "ab\u{F0FC}c", "the stored character is unchanged");
    assert_eq!(drawn_text(&mut s), "ab\u{2713}c");
    run(&mut s, "edit.copy", json!({}));
    assert_eq!(s.clipboard_text, "ab\u{2713}c");
    // Text typed after the symbol is in the text's font, not the symbol's.
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.insert", json!({"text": "J"}));
    assert_eq!(drawn_text(&mut s), "ab\u{2713}cJ");
    // Clear Formatting keeps the symbol too.
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.clear", json!({}));
    assert_eq!(drawn_text(&mut s), "ab\u{2713}cJ");
}

#[test]
fn format_painter_does_not_carry_a_symbol_font_to_text() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ok "}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.symbol", json!({"char": "\u{F0FC}", "font": "Wingdings"}));
    run(&mut s, "text.insert", json!({"text": " J"}));
    // Pick up the symbol's formatting and paint it on "J".
    run(&mut s, "select.text", json!({"text": "\u{F0FC}"}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "select.text", json!({"text": "J"}));
    run(&mut s, "edit.pasteFormat", json!({}));
    let shown = drawn_text(&mut s);
    assert!(shown.ends_with('J'), "{shown}");
}

/// "ab" then a Wingdings check mark, with the caret after it.
fn text_then_symbol() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ab"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.symbol", json!({"char": "\u{F0FC}", "font": "Wingdings"}));
    s
}

#[test]
fn a_style_created_next_to_a_symbol_does_not_take_its_font() {
    let mut s = text_then_symbol();
    let r = run(&mut s, "styles.create", json!({"name": "Mine"}));
    let id = r["id"].as_str().unwrap().to_string();
    assert_eq!(s.doc.styles.get(&id).unwrap().chr.sym_font, None);
    assert_eq!(drawn_text(&mut s), "ab\u{2713}");
}

#[test]
fn updating_a_style_to_match_a_symbol_does_not_take_its_font() {
    let mut s = text_then_symbol();
    run(&mut s, "select.text", json!({"text": "\u{F0FC}"}));
    run(&mut s, "styles.updateToMatch", json!({}));
    assert_eq!(s.doc.styles.get("Normal").unwrap().chr.sym_font, None);
    assert_eq!(drawn_text(&mut s), "ab\u{2713}");
}

#[test]
fn replacing_a_symbol_with_text_gives_the_text_no_symbol_font() {
    let mut s = text_then_symbol();
    run(&mut s, "edit.replaceAll", json!({"text": "\u{F0FC}", "with": "OK"}));
    assert_eq!(text(&s), "abOK");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.props_of_char(2).sym_font, None);
    assert_eq!(drawn_text(&mut s), "abOK");
}

/// a dash AutoFormat makes right after a symbol is text, not the symbol's font.
#[test]
fn a_dash_after_a_symbol_is_not_in_the_symbol_font() {
    let mut s = s();
    typ(&mut s, "e");
    run(&mut s, "insert.symbol", json!({"char": "\u{F0FC}", "font": "Wingdings"}));
    typ(&mut s, "--f ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let dash = p.text.find('\u{2014}').expect("em dash");
    assert_eq!(p.props_of_char(dash).sym_font, None);
}

/// the en dashes of "x -- y" and "x - y" after a symbol (and its symbol-font space) are
/// text, not the symbol's font.
#[test]
fn en_dashes_after_a_symbol_are_not_in_the_symbol_font() {
    for keys in ["-- f ", "- f "] {
        let mut s = s();
        typ(&mut s, "e");
        run(&mut s, "insert.symbol", json!({"char": "\u{F0FC} ", "font": "Wingdings"}));
        typ(&mut s, keys);
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        let dash = p.text.find('\u{2013}').unwrap_or_else(|| panic!("en dash for {keys:?}: {:?}", p.text));
        assert_eq!(p.props_of_char(dash).sym_font, None, "{keys:?}");
    }
}

/// an AutoCorrect replacement of a word that starts with a symbol-font character is text.
#[test]
fn an_autocorrect_replacement_of_a_symbol_word_is_not_in_the_symbol_font() {
    let mut s = s();
    run(&mut s, "insert.symbol", json!({"char": "(", "font": "Symbol"}));
    typ(&mut s, "c) ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let c = p.text.find('\u{A9}').unwrap_or_else(|| panic!("(c) → ©: {:?}", p.text));
    assert_eq!(p.props_of_char(c).sym_font, None);
}

/// a letter AutoCorrect capitalises after a symbol-font character is text, not the symbol's font.
#[test]
fn a_capitalised_word_after_a_symbol_is_not_in_the_symbol_font() {
    let mut s = s();
    run(&mut s, "insert.symbol", json!({"char": "m", "font": "Wingdings"}));
    typ(&mut s, "onday ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let m = p.text.find('M').unwrap_or_else(|| panic!("monday → Monday: {:?}", p.text));
    assert_eq!(p.props_of_char(m).sym_font, None);
}

/// Insert › Symbol with a font: only the symbol takes it, the caret's font carries on after.
#[test]
fn a_mixed_symbol_string_keeps_symbols_and_text_apart() {
    let mut s = Session::new(doc4me_doc::Document::from_text("a"));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.symbol", &json!({"char": "\u{F041}A", "font": "My Custom Font"})).unwrap();
    let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!(p.props_of_char(1).sym_font.as_deref(), Some("My Custom Font"), "the private-use glyph");
    assert_eq!(p.props_of_char(4).sym_font, None, "the plain letter");
    assert_eq!(p.props_of_char(4).font.as_deref(), Some("My Custom Font"));
}

#[test]
fn an_astral_symbol_stays_text_in_its_font() {
    let mut s = Session::new(doc4me_doc::Document::from_text("a"));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.symbol", &json!({"char": "\u{1F600}", "font": "Wingdings"})).unwrap();
    let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!(p.props_of_char(1).sym_font, None, "w:sym can't hold it");
    assert_eq!(p.props_of_char(1).font.as_deref(), Some("Wingdings"));
}

/// a guide over text that starts with a symbol doesn't draw the rest (and the guide)
/// in the symbol font; a guide over symbols only keeps their font.
#[test]
fn a_phonetic_guide_takes_a_symbol_font_only_over_symbols() {
    for (text, kept) in [("\u{F0FC}ab", None), ("\u{F0FC}\u{F0FB}", Some("Wingdings".to_string()))] {
        let mut s = Session::new(doc4me_doc::Document::from_text(text));
        let end = doc4me_doc::Pos::body(0, text.len());
        s.doc.format_range(&doc4me_doc::Pos::body(0, 0), &end, &|c| c.sym_font = Some("Wingdings".into())).unwrap();
        if kept.is_none() {
            s.doc.format_range(&doc4me_doc::Pos::body(0, 3), &end, &|c| c.sym_font = None).unwrap();
        }
        s.run("select.text", &json!({"text": text})).unwrap();
        s.run("format.phonetic", &json!({"ruby": "r"})).unwrap();
        assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).sym_font, kept, "{text:?}");
    }
}
