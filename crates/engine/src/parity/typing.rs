//! Typing behaviour checked side by side against Word: keystrokes go through the same commands
//! as the keyboard (one `text.insert` per character, Enter, Tab, Backspace), and the expected
//! results are what Word produces for the same keys.

use doc4me_doc::{Pos, StoryRef};
use serde_json::json;
use std::sync::Arc;

use crate::Session;

/// Leaf #152: deleting the empty heading above body text must not promote that text to a heading.
/// Deleting the empty heading mark keeps the next paragraph as body text.
#[test]
fn deleting_a_preceding_empty_heading_keeps_the_body_paragraph_style() {
    let mut s = Session::new(doc4me_doc::Document::from_text("\nBody paragraph."));
    run(&mut s, "para.style", json!({"style": "Heading1"}));
    run(&mut s, "text.delete", json!({}));
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.text, "Body paragraph.");
    assert_eq!(p.props.style, None);
    assert_eq!(doc4me_layout::outline::levels(&s.doc), [doc4me_layout::outline::BODY]);
}

/// Create an empty session for command-driven typing fixtures.
fn s() -> Session {
    Session::new(doc4me_doc::Document::new())
}

/// Execute a registry command and report its id on a test failure.
fn run(s: &mut Session, id: &str, v: serde_json::Value) {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"));
}

/// Type like a person: `\n` is Enter, `\t` is Tab, `\u{8}` is Backspace, everything else one
/// character at a time.
fn typ(s: &mut Session, keys: &str) {
    for c in keys.chars() {
        match c {
            '\n' => run(s, "text.newParagraph", json!({})),
            '\t' => run(s, "text.tab", json!({})),
            '\u{8}' => run(s, "text.backspace", json!({})),
            c => run(s, "text.insert", json!({"text": c.to_string()})),
        }
    }
}

/// Body paragraphs as (text, list level if in a list, in "List Paragraph").
fn paras(s: &Session) -> Vec<(String, Option<u8>, bool)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| (p.text.clone(), p.props.numbering.filter(|n| n.num != 0).map(|n| n.level), p.props.style.as_deref() == Some("ListParagraph")))
        .collect()
}

/// Expected paragraph text and list membership for typing assertions.
fn para(text: &str, level: Option<u8>) -> (String, Option<u8>, bool) {
    (text.to_string(), level, level.is_some())
}

/// Create a session and enter its fixture through the actual typing commands.
fn typed(keys: &str) -> Session {
    let mut s = s();
    typ(&mut s, keys);
    s
}

/// #11536: selecting a font and size before inserting a table applies to every new cell,
/// including cells visited after pending caret formatting has been discarded and after reopening.
#[test]
fn new_table_cells_inherit_direct_caret_font_and_size() {
    for existing_text in [false, true] {
        let mut s = if existing_text { typed("Text") } else { s() };
        if existing_text {
            run(&mut s, "select.all", json!({}));
        }
        run(&mut s, "format.font", json!({"name": "DejaVu Serif", "eastAsia": "Noto Sans CJK JP"}));
        run(&mut s, "format.size", json!({"size": 20}));
        if existing_text {
            run(&mut s, "caret.docEnd", json!({}));
        }
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        let (table, _, _) = s.sel.focus.path.cell().unwrap();
        let reopened = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        for doc in [s.doc.clone(), reopened] {
            let mut session = Session::new(doc);
            for row in 0..2 {
                for col in 0..2 {
                    let mut path = table.clone();
                    path.0.extend([row, col, 0]);
                    let pos = Pos::new(StoryRef::Body, path, 0);
                    run(&mut session, "caret.set", json!({"pos": pos}));
                    typ(&mut session, "Ab");
                    let p = session.doc.para_at(&pos).unwrap();
                    assert_eq!(p.plain_text(), "Ab");
                    let props = p.props_of_char(0);
                    assert_eq!(props.font.as_deref(), Some("DejaVu Serif"));
                    assert_eq!(props.font_cs.as_deref(), Some("DejaVu Serif"));
                    assert_eq!(props.font_ea.as_deref(), Some("Noto Sans CJK JP"));
                    assert_eq!(props.size, Some(20.0));
                    assert_eq!(props.size_cs, Some(20.0));
                }
            }
        }
    }
}

#[test]
fn sample_text_formulas_expand_on_enter() {
    for name in ["rand", "lorem"] {
        for (args, paragraphs, sentences) in [
            ("", 5, 3),
            ("2", 2, 3),
            (" 2 ", 2, 3),
            ("2,4", 2, 4),
            ("2, 4", 2, 4),
            (" 2 , 4 ", 2, 4),
            ("1,1", 1, 1),
            ("200,1", 200, 1),
            ("1,200", 1, 200),
        ] {
            let mut s = typed(&format!("={name}({args})"));
            let depth = s.undo_depth();
            typ(&mut s, "\n");
            let generated: Vec<_> = paras(&s).into_iter().map(|p| p.0).collect();
            assert_eq!(generated.len(), paragraphs + 1, "{name}({args})");
            for text in generated.iter().take(paragraphs) {
                assert_eq!(text.matches('.').count(), sentences);
                assert!(text.starts_with(if name == "lorem" { "Lorem ipsum" } else { "A blank page" }), "{name}({args}): {text:?}");
            }
            assert_eq!(generated.last().unwrap(), "");
            assert_eq!(s.sel.focus, Pos::body(paragraphs, 0));
            assert_eq!(s.undo_depth(), depth + 1);
            let expanded = s.doc.clone();
            run(&mut s, "edit.undo", json!({}));
            assert_eq!(texts(&s), [format!("={name}({args})")]);
            run(&mut s, "edit.redo", json!({}));
            assert_eq!(s.doc, expanded);
        }
    }
}

#[test]
fn sample_text_invalid_parameters_use_defaults() {
    for name in ["rand", "lorem"] {
        for args in ["0", "-1", "201", "abc", "1.5", "99999999999999999999999999999", "2,0", "0,4", "2,201", "2,no", "2,", ",4", "1,2,3"] {
            let s = typed(&format!("={name}({args})\n"));
            let texts = texts(&s);
            assert_eq!(texts.len(), 6, "{name}({args})");
            assert!(texts.iter().take(5).all(|text| text.matches('.').count() == 3));
        }
    }
}

#[test]
fn sample_text_replacement_tracks_changes() {
    let mut s = typed("=lorem(2,1)");
    run(&mut s, "review.trackChanges", json!({}));
    typ(&mut s, "\n");
    assert!(s.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.runs).any(|r| r.props.ins.is_some()));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(texts(&s), ["=lorem(2,1)"]);
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(texts(&s).len(), 3);
    assert!(!s.doc.plain_text(StoryRef::Body).contains("=lorem"));
}

#[test]
fn enter_outdents_an_empty_list_item_and_drops_direct_indents() {
    use doc4me_doc::props::{NumRef, ParaProps};
    use doc4me_doc::styles::Style;

    let fixture = typed("* One\n\tTwo\n");
    let at = fixture.sel.focus.clone();
    let item = fixture.doc.para_at(&at).unwrap();
    assert!(item.is_empty());
    let nested = item.props.numbering.unwrap();
    assert_eq!(nested.level, 1);
    let promoted = NumRef { level: 0, ..nested };

    let mut doc = fixture.doc.clone();
    Arc::make_mut(&mut doc.styles).upsert(Style {
        id: "NestedFixture".into(),
        name: "Nested Fixture".into(),
        para: ParaProps { numbering: Some(nested), ..Default::default() },
        ..Default::default()
    });
    let caret_x = |s: &mut Session| s.layout().caret(&at).expect("the empty list item's caret").x;
    for inherited in [false, true] {
        let mut doc = doc.clone();
        let props = &mut doc.para_mut(at.story, &at.path).unwrap().props;
        props.style = Some("NestedFixture".into());
        props.numbering = (!inherited).then_some(nested);
        props.indent_right = Some(12.0);
        props.space_after = Some(9.0);
        let mut expected = props.clone();
        expected.numbering = Some(promoted);

        let mut control = Session::new(doc.clone());
        control.sel = crate::Selection::caret(at.clone());
        typ(&mut control, "\n");
        assert_eq!(control.doc.para_at(&at).unwrap().props, expected);
        let promoted_x = caret_x(&mut control);

        for chars in [false, true] {
            let mut s = Session::new(doc.clone());
            s.sel = crate::Selection::caret(at.clone());
            let props = &mut s.doc.para_mut(at.story, &at.path).unwrap().props;
            if chars {
                props.indent_left_chars = Some(8.0);
                props.indent_first_chars = Some(-2.0);
            } else {
                props.indent_left = Some(144.0);
                props.indent_first = Some(-18.0);
            }
            let before = props.clone();
            let depth = s.undo_depth();
            typ(&mut s, "\n");

            assert_eq!(s.doc.para_at(&at).unwrap().props, expected, "inherited={inherited}, chars={chars}");
            assert_eq!(caret_x(&mut s), promoted_x, "indent matches the new level without an override");
            assert_eq!(s.sel.focus, at);
            assert_eq!(s.undo_depth(), depth + 1);
            run(&mut s, "edit.undo", json!({}));
            assert_eq!(s.doc.para_at(&at).unwrap().props, before, "Undo restores both numbering and indentation");
        }
    }
}

fn label_at(s: &Session, i: usize) -> String {
    let n = s.doc.para_at(&Pos::body(i, 0)).and_then(|p| p.props.numbering).unwrap();
    s.doc.numbering.level(n.num, n.level).map(|l| l.text.clone()).unwrap_or_default()
}

/// A heading numbered only through its style's linked Multilevel List keeps "---" and "+--+--+"
/// as text on Enter, as a paragraph numbered directly does: no border, no table, and at the top
/// of the document the heading keeps its number.
#[test]
fn border_and_table_lines_stay_text_in_a_style_numbered_heading() {
    for (above, keys) in [("", "---"), ("Above\n", "---"), ("", "+--+--+"), ("Above\n", "+--+--+")] {
        let mut s = s();
        typ(&mut s, &format!("{above}{keys}"));
        run(&mut s, "para.heading1", json!({}));
        run(&mut s, "list.multilevelPreset", json!({"preset": "headings"}));
        let at = Pos::body(s.doc.body.len() - 1, 0);
        assert_eq!(s.doc.para_at(&at).unwrap().props.numbering, None, "numbered through the style, not directly");
        typ(&mut s, "\nText");
        assert_eq!(s.doc.plain_text(StoryRef::Body), format!("{above}{keys}\nText"), "{above:?}{keys}");
        assert!(s.doc.body.iter().all(|b| b.as_para().is_some_and(|p| p.props.borders.is_none())), "{above:?}{keys}");
        let mut want = vec![num(Some("1"), "Heading1"), num(None, "Normal")];
        if !above.is_empty() {
            want.insert(0, num(None, "Normal"));
        }
        assert_eq!(numbers(&mut s), want, "{above:?}{keys}");
    }
}

/// #3352: typing the trigger at the start of an already-written paragraph (not only a fresh,
/// empty one) still turns it into a list item, keeping the rest of the paragraph's text — as in
/// Word, confirmed in Word for Windows 2026-10-21.
#[test]
fn list_autoformat_triggers_in_front_of_existing_text() {
    let mut s = s();
    typ(&mut s, "On peut faire mieux");
    run(&mut s, "caret.home", json!({}));
    typ(&mut s, "- ");
    assert_eq!(paras(&s), vec![para("On peut faire mieux", Some(0))]);
    assert_eq!(label_at(&s, 0), "-");
    // Undo right after takes only the AutoFormat back, as for a fresh paragraph.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(paras(&s), vec![("- On peut faire mieux".to_string(), None, false)]);
}

#[test]
fn smart_quotes_nested_and_opening_delimiters() {
    let s = typed("\"'nested'\" '\"inner\"' (\"'parens'\")");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "“‘nested’” ‘“inner”’ (“‘parens’”)");
    // Empty quotes preserve open then close
    let s = typed("\"\" ''");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "“” ‘’");
    // After opening guillemets and low quotes
    let s = typed("«'french'» „'german'“");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "«‘french’» „‘german’“");
}

/// #2223: the double-hyphen arrow is a replacement, not the existing arrow bullet.
#[test]
fn double_hyphen_arrow_autocorrect_preserves_typing_scope_and_undo() {
    let mut s = typed("go --> ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Go → ");
    assert_eq!(paras(&s)[0].1, None);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Go --> ");
    let s = typed("go --> here");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Go → here");
    let s = typed("--> ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "→ ");
    assert_eq!(paras(&s)[0].1, None);
}

#[test]
fn double_hyphen_arrow_respects_autocorrect_preferences() {
    for prefs in [json!({"enabled": false}), json!({"replaceText": false}), json!({"delete": "-->"})] {
        let mut s = s();
        run(&mut s, "tools.autocorrect", prefs);
        typ(&mut s, "go --> here");
        assert!(s.doc.plain_text(StoryRef::Body).ends_with(" --> here"));
    }
    let mut s = s();
    run(&mut s, "review.language", json!({"lang": "pl-PL", "default": true}));
    typ(&mut s, "go --> here");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Go → here");
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"add": {"from": "-->", "to": "custom"}}));
    typ(&mut s, "go --> here");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Go custom here");
}

/// #835: the English replacement list applies only to English text. Polish "i" ("and") stays
/// lowercase; symbols still change; English and untagged text still get "I".
#[test]
fn autocorrect_replacement_list_follows_the_texts_language() {
    // Polish as the document's default language.
    let mut s = s();
    run(&mut s, "review.language", json!({"lang": "pl-PL", "default": true}));
    typ(&mut s, "Ala i kot. kawa i herbata teh (c) ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ala i kot. Kawa i herbata teh © ");
    // Polish on the run only: the word's own language counts.
    let mut s = self::s();
    typ(&mut s, "Ala");
    run(&mut s, "select.all", json!({}));
    run(&mut s, "review.language", json!({"lang": "pl-PL"}));
    run(&mut s, "caret.docEnd", json!({}));
    typ(&mut s, " i kot ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ala i kot ");
    // English (any region) and untagged text (the default proofing language is English).
    let mut s = self::s();
    run(&mut s, "review.language", json!({"lang": "en-GB", "default": true}));
    typ(&mut s, "so i think teh end ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I think the end ");
    let s = typed("so i think teh end ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I think the end ");
    // A Polish interface: a new document is Polish by its default language, and text with no
    // language at all (a .docx without `w:lang`) follows the editing language too.
    let mut s = self::s();
    s.set_editing_language(Some("pl-PL"));
    typ(&mut s, "Ala i kot ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ala i kot ", "document default from the editing language");
    let mut s = self::s();
    s.set_editing_language(Some("pl-PL"));
    Arc::make_mut(&mut s.doc.styles).default_chr.lang = None;
    typ(&mut s, "Ala i kot ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ala i kot ", "untagged text in the editing language");
    // `eng` is English too, as for proofing.
    let mut s = self::s();
    run(&mut s, "review.language", json!({"lang": "eng", "default": true}));
    typ(&mut s, "so i think ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I think ");
}

#[test]
fn bold_and_italic_marks_become_formatting() {
    let mut s = s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true, "capSentences": false}));
    typ(&mut s, "say *very* nice, _quite_ good *two words*. ok\n*end*\nnext");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "say very nice, quite good two words. ok\nend\nnext");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let at = |t: &str| p.props_of_char(p.text.find(t).unwrap());
    assert_eq!((at("very").bold, at("very").italic), (Some(true), None));
    assert_eq!((at("quite").italic, at("quite").bold), (Some(true), None));
    // Complex-script text (Arabic, Hebrew) takes the formatting too.
    assert_eq!((at("very").bold_cs, at("quite").italic_cs), (Some(true), Some(true)));
    assert_eq!(at("two").bold, Some(true));
    assert_eq!(at("words").bold, Some(true));
    for plain in ["say", " nice", ", ", " good", ". ok"] {
        assert_eq!((at(plain).bold, at(plain).italic), (None, None), "{plain:?}");
    }
    // Enter finishes the marked word too, and the next paragraph is not bold.
    let p = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!((p.props_of_char(0).bold, p.mark.bold), (Some(true), None));
    let p = s.doc.para_at(&Pos::body(2, 0)).unwrap();
    assert_eq!((p.props_of_char(0).bold, p.mark.bold), (None, None));
    // With Track Changes on, the paragraph marks carry the same revisions as for unmarked text.
    let marks = |keys: &str| {
        let mut s = self::s();
        run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
        run(&mut s, "review.trackChanges", json!({"value": true}));
        typ(&mut s, keys);
        s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| (p.mark.ins.is_some(), p.mark.del.is_some())).collect::<Vec<_>>()
    };
    assert_eq!(marks("x *end*\n"), marks("x end\n"));
    // After a no-break space too.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "a\u{a0}*word* ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "a\u{a0}word ");
    // A red word between plain marks: the next paragraph takes the closing mark's formatting.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "*");
    run(&mut s, "format.color", json!({"color": "FF0000"}));
    typ(&mut s, "red");
    run(&mut s, "format.color", json!({"color": "auto"}));
    typ(&mut s, "*\nnext");
    let red = s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).color;
    let p = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert!(red.is_some());
    assert_ne!(p.mark.color, red);
    assert_ne!(p.props_of_char(0).color, red);
    // A heading's next style starts afresh after Enter, as without the marks.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    run(&mut s, "para.heading1", json!({}));
    run(&mut s, "format.bold", json!({}));
    typ(&mut s, "*title*\n");
    let p = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!((p.props.style.as_deref(), p.mark.bold), (Some("Normal"), None));
    // Marks typed before Track Changes was turned on stay: removing them would not be tracked.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "x *end*");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, " ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "X *end* ");
    // Marks the same author typed with Track Changes on are converted.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "x *end* ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "X end ");
    // Marks another author inserted stay.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "file.setAuthor", json!({"name": "Ana"}));
    typ(&mut s, "x *end*");
    run(&mut s, "file.setAuthor", json!({"name": "Ben"}));
    typ(&mut s, " ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "X *end* ");
    // Undo right after brings the marks back.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "a *b* ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A b ");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A *b* ");
    // After Enter, Undo brings the marks back and the Enter stays.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "a *b*\n");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A b\n");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A *b*\n");
}

#[test]
fn autocorrect_goes_on_after_bold_and_italic_marks() {
    // After a space or punctuation, the word without its marks is replaced and capitalized.
    let mut s = s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true, "add": {"from": "wc", "to": "Doc4Me"}}));
    typ(&mut s, "*teh* end. _wc_.");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The end. Doc4Me.");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let at = |t: &str| p.props_of_char(p.text.find(t).unwrap()).clone();
    assert_eq!((at("The").bold, at("Doc4Me").italic, at(" end").bold), (Some(true), Some(true), None));
    // One Undo brings the marks back as typed.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The end. _wc_.");
    // A marked web address becomes a link, and the text typed after it is neither bold nor italic.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "see *www.example.org* and _www.example.com_ next ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let at = |t: &str| p.props_of_char(p.text.find(t).unwrap()).clone();
    assert_eq!((at("www.example.org").bold, at("www.example.org").link.is_some()), (Some(true), true));
    assert_eq!((at("www.example.com").italic, at("www.example.com").link.is_some()), (Some(true), true));
    for plain in [" and", " next"] {
        assert_eq!((at(plain).bold, at(plain).italic, at(plain).link.is_some()), (None, None, false), "{plain:?}");
    }
    // After Enter too; a longer replacement moves the Enter with it, and Undo keeps the Enter.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true, "add": {"from": "wc", "to": "Doc4Me"}}));
    typ(&mut s, "*teh*\nok. *wc*\nnext");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The\nOk. Doc4Me\nnext");
    let p = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!(p.props_of_char(p.text.find("Doc4Me").unwrap()).bold, Some(true));
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "*teh*\n");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "*teh*\n");
    // In a span of several words, the first word is replaced and capitalized as it is typed.
    let mut s = self::s();
    run(&mut s, "tools.autocorrect", json!({"boldItalic": true}));
    typ(&mut s, "*teh end* and _teh rest_ ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The end and the rest ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let at = |t: &str| p.props_of_char(p.text.find(t).unwrap()).clone();
    assert_eq!((at("The end").bold, at("the rest").italic, at(" and").bold), (Some(true), Some(true), None));
}

/// Whether every character of the body paragraph `i` is marked deleted.
fn all_deleted(s: &Session, i: usize, text: &str) -> bool {
    s.doc.para_at(&Pos::body(i, 0)).is_some_and(|p| p.text == text && p.run_ranges().all(|(_, c)| c.del.is_some()))
}

#[test]
fn a_tracked_border_line_is_a_deletion_and_a_formatting_change() {
    let bottom = |s: &Session, i| s.doc.para_at(&Pos::body(i, 0)).and_then(|p| p.props.borders).and_then(|b| b.bottom);
    let tracked = |s: &Session, i| s.doc.para_at(&Pos::body(i, 0)).is_some_and(|p| p.props.fmt_change.is_some());
    // Characters that were there before Track Changes was turned on are marked deleted.
    let mut s = typed("Above\n---");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "\n");
    assert!(bottom(&s, 0).is_some() && tracked(&s, 0));
    assert!(all_deleted(&s, 1, "---"), "{:?}", paras(&s));
    // Enter again after the deleted characters is a plain Enter.
    typ(&mut s, "\n");
    assert_eq!(texts(&s), ["above", "---", ""]);
    assert_eq!(s.sel.focus, Pos::body(2, 0));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(texts(&s), ["above", "---"]);
    assert!(bottom(&s, 0).is_none());
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(texts(&s), ["above", ""]);
    assert!(bottom(&s, 0).is_some());
    // At the top of the document the border goes on the characters' paragraph, and typing
    // continues in a new one.
    let mut s = typed("---");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "\nText");
    assert!(bottom(&s, 0).is_some() && tracked(&s, 0));
    assert!(all_deleted(&s, 0, "---"), "{:?}", paras(&s));
    assert_eq!(texts(&s)[1], "text");
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(texts(&s), ["---"]);
    assert!(bottom(&s, 0).is_none());
    // Typed with Track Changes on, the characters go and the border is still a change.
    let mut s = typed("");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "---\n");
    assert_eq!(texts(&s), ["", ""]);
    assert!(bottom(&s, 0).is_some() && tracked(&s, 0));
    run(&mut s, "review.rejectAll", json!({}));
    assert!(bottom(&s, 0).is_none());
}

#[test]
fn a_tracked_border_line_at_the_top_supersedes_another_authors_formatting() {
    use doc4me_doc::props::Align;
    // Ana centers the characters' paragraph; Ben's Enter gives it the border. The formatting
    // change is Ben's and holds Ana's centered paragraph without a border.
    let mut s = typed("---");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.author = "Ana".into();
    run(&mut s, "para.align", json!({"value": "center"}));
    s.author = "Ben".into();
    typ(&mut s, "\n");
    let p = s.doc.para_at(&Pos::body(0, 0)).cloned().unwrap_or_default();
    assert!(p.props.borders.and_then(|b| b.bottom).is_some());
    let ch = p.props.fmt_change.as_deref();
    let author = ch.and_then(|c| s.doc.revisions.get(c.rev as usize)).map(|r| r.author.as_str());
    assert_eq!(author, Some("Ben"), "{:?}", s.doc.revisions);
    assert_eq!(ch.map(|c| (c.old.align, c.old.borders.and_then(|b| b.bottom).is_some())), Some((Some(Align::Center), false)));
    run(&mut s, "review.rejectAll", json!({}));
    let p = s.doc.para_at(&Pos::body(0, 0)).cloned().unwrap_or_default();
    assert_eq!((p.props.align, p.props.borders.and_then(|b| b.bottom).is_some()), (Some(Align::Center), false));
}

#[test]
fn a_tracked_table_line_keeps_its_characters_as_a_deletion() {
    let mut s = typed("+--+------+");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "\nA");
    let Some(doc4me_doc::Block::Table(t)) = s.doc.body.first().map(|b| &**b) else { panic!("no table: {:?}", paras(&s)) };
    assert_eq!(t.rows[0].cells[0].blocks[0].as_para().map(|p| p.text.as_str()), Some("A"), "the caret is in the first cell");
    assert!(all_deleted(&s, 1, "+--+------+"), "{:?}", paras(&s));
    // Enter after the deleted characters makes no second table.
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 11}}));
    typ(&mut s, "\n");
    assert_eq!(s.doc.body.iter().filter(|b| b.as_para().is_none()).count(), 1, "{:?}", paras(&s));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "review.rejectAll", json!({}));
    assert!(s.doc.body.get(1).and_then(|b| b.as_para()).is_some_and(|p| p.text == "+--+------+"));
    // The table was inserted untracked, so Reject All keeps it before the characters.
    assert_eq!(s.doc.body.len(), 2, "{:?}", paras(&s));
    assert!(matches!(s.doc.body.first().map(|b| &**b), Some(doc4me_doc::Block::Table(_))));
}

#[test]
fn a_border_line_at_the_top_with_formatting_markup_off_is_not_a_formatting_change() {
    // Track Changes on with formatting left out of the markup: the characters are still marked
    // deleted, the border is not a formatting change, and Reject All keeps it.
    let mut s = typed("---");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.prefs.markup.track_formatting = false;
    typ(&mut s, "\n");
    let p = s.doc.para_at(&Pos::body(0, 0)).cloned().unwrap_or_default();
    assert!(p.props.borders.and_then(|b| b.bottom).is_some());
    assert!(p.props.fmt_change.is_none(), "{:?}", p.props.fmt_change);
    assert!(all_deleted(&s, 0, "---"), "{:?}", paras(&s));
    run(&mut s, "review.rejectAll", json!({}));
    let p = s.doc.para_at(&Pos::body(0, 0)).cloned().unwrap_or_default();
    assert_eq!(p.text, "---");
    assert!(p.props.borders.and_then(|b| b.bottom).is_some());
}

#[test]
fn a_border_line_at_the_top_keeps_the_authors_own_earlier_formatting_change() {
    // Ana centers the characters' paragraph, then her Enter gives it the border: the paragraph
    // keeps Ana's one formatting change, which holds the paragraph from before both.
    let mut s = typed("---");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.author = "Ana".into();
    run(&mut s, "para.align", json!({"value": "center"}));
    let rev = s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.props.fmt_change.as_deref()).map(|c| c.rev);
    typ(&mut s, "\n");
    let p = s.doc.para_at(&Pos::body(0, 0)).cloned().unwrap_or_default();
    assert!(p.props.borders.and_then(|b| b.bottom).is_some());
    let ch = p.props.fmt_change.as_deref();
    assert_eq!(ch.map(|c| c.rev), rev);
    assert_eq!(ch.map(|c| (c.old.align, c.old.borders.and_then(|b| b.bottom).is_some())), Some((None, false)));
    run(&mut s, "review.rejectAll", json!({}));
    let p = s.doc.para_at(&Pos::body(0, 0)).cloned().unwrap_or_default();
    assert_eq!((p.text.as_str(), p.props.align, p.props.borders.and_then(|b| b.bottom).is_some()), ("---", None, false));
}

#[test]
fn a_border_line_the_content_control_locks_refuse_to_delete_stays_as_backspace_leaves_it() {
    // "---" inside an editable rich text control that sits in one locked against editing:
    // Backspace can't delete its characters, so Enter is refused too, untracked, and the line
    // stays as it is.
    let mut s = Session::new(doc4me_doc::Document::from_text("A\nB\n---\nC\nD"));
    s.sel = crate::Selection { anchor: Pos::body(0, 0), focus: Pos::body(4, 1) };
    run(&mut s, "developer.richText", json!({"tag": "outer"}));
    s.sel = crate::Selection { anchor: Pos::body(1, 0), focus: Pos::body(3, 1) };
    run(&mut s, "developer.richText", json!({"tag": "inner"}));
    run(&mut s, "developer.properties", json!({"control": "outer", "lockEdit": true}));
    let before = s.doc.clone();
    for key in ["text.backspace", "text.newParagraph"] {
        s.sel = crate::Selection::caret(Pos::body(2, 3));
        assert!(s.run(key, &json!({})).is_err(), "{key}");
        assert_eq!(s.doc, before, "{key}");
    }
    assert!(s.doc.para_at(&Pos::body(2, 0)).is_some_and(|p| p.text == "---" && p.props.borders.is_none()));
}

/// The first paragraph's (left, first-line) indents as set on the paragraph itself.
fn indents(s: &Session) -> (Option<f32>, Option<f32>) {
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    (p.props.indent_left, p.props.indent_first)
}

/// Body paragraph texts, lower-cased (AutoCorrect may capitalise a sentence start).
fn texts(s: &Session) -> Vec<String> {
    paras(s).into_iter().map(|p| p.0.to_lowercase()).collect()
}

/// Linked text in each body paragraph, and whether its paragraph mark carries a link.
fn links(s: &Session) -> Vec<(String, bool)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| {
            let linked = p.run_ranges().filter(|(_, c)| c.link.is_some()).filter_map(|(r, _)| p.text.get(r)).collect();
            (linked, p.mark.link.is_some())
        })
        .collect()
}

/// Plain text pasted inside a hyperlink follows that link in the current paragraph, but a
/// pasted paragraph break, like Enter, ends the link for the newly inserted text.
#[test]
fn plain_text_paste_does_not_extend_hyperlink_across_paragraphs() {
    for (command, params) in [
        ("edit.pasteText", json!({"text": "X\nY\nZ"})),
        ("edit.pasteSpecial", json!({"as": "text", "text": "X\nY\nZ"})),
        ("edit.paste", json!({"text": "X\nY\nZ"})),
    ] {
        let mut s = Session::new(doc4me_doc::Document::from_text("site tail\nfollowing"));
        run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 4)}));
        run(&mut s, "format.bold", json!({"value": true}));
        run(&mut s, "insert.link", json!({"url": "https://example.org/"}));
        run(&mut s, "caret.set", json!({"pos": Pos::body(0, 2)}));
        let before = s.doc.clone();
        run(&mut s, command, params);
        assert_eq!(s.doc.plain_text(StoryRef::Body), "siX\nY\nZte tail\nfollowing", "{command}");
        assert_eq!(links(&s), [("siX".into(), false), (String::new(), false), ("te".into(), false), (String::new(), false)], "{command}");
        // Destination character formatting survives the break even though the hyperlink does not.
        for block in [1, 2] {
            let p = s.doc.para_at(&Pos::body(block, 0)).unwrap();
            assert_eq!(p.props_of_char(0).bold, Some(true));
            assert_ne!(p.props_of_char(0).style.as_deref(), Some("Hyperlink"));
        }
        assert_eq!(s.sel.focus, Pos::body(2, 1));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, before);
        assert_eq!(s.sel.focus, Pos::body(0, 2));
    }
}

#[test]
fn a_link_on_a_selection_shows_the_text_to_display() {
    // Ctrl+K on selected text with a new Text to display: the selection is retyped with it and
    // linked, keeping its formatting; typing after it stays outside the link (as in Word).
    let mut s = typed("go see kiln now");
    run(&mut s, "select.text", json!({"text": "kiln"}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Oven"}));
    typ(&mut s, "!");
    assert_eq!(texts(&s), ["go see oven! now"]);
    assert_eq!(links(&s), [("Oven".into(), false)]);
    let p = s.doc.body.iter().find_map(|b| b.as_para()).unwrap();
    assert!(p.run_ranges().any(|(r, c)| &p.text[r] == "Oven" && c.bold == Some(true)), "the new text keeps the selection's formatting");
    // The same text, or text that can't stand in one line, leaves the selection as it is.
    run(&mut s, "select.text", json!({"text": "see"}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "see"}));
    run(&mut s, "select.text", json!({"text": "now"}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "two\nlines"}));
    assert_eq!(texts(&s), ["go see oven! now"]);
}

#[test]
fn a_new_selection_drops_the_formatting_left_after_a_link() {
    // A link leaves plain formatting for what is typed after it. A selection made next doesn't
    // take it: retyping that selection keeps its own formatting.
    let bold_run = |s: &Session, text: &str| {
        let p = s.doc.body.iter().find_map(|b| b.as_para()).unwrap();
        p.run_ranges().any(|(r, c)| &p.text[r] == text && c.bold == Some(true))
    };
    let mut s = typed("kiln");
    run(&mut s, "select.text", json!({"text": "kiln"}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Oven"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Stove"}));
    assert!(bold_run(&s, "Stove"), "select.all");
    run(&mut s, "select.word", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Range"}));
    assert!(bold_run(&s, "Range"), "select.word");
    let anchor = serde_json::to_value(s.doc.start_of(s.sel.focus.story)).unwrap();
    let focus = serde_json::to_value(s.sel.focus.clone()).unwrap();
    run(&mut s, "select.range", json!({"anchor": anchor, "focus": focus}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Hob"}));
    assert!(bold_run(&s, "Hob"), "select.range");
}

#[test]
fn a_link_over_two_paragraphs_keeps_their_text() {
    // Word shows <<Selection in Document>> for such a selection: the text to display is ignored.
    // The caller is told the text was not applied, not left to think it was.
    let mut s = typed("one\ntwo");
    run(&mut s, "select.all", json!({}));
    let r = s.run("insert.link", &json!({"url": "https://example.org/", "text": "both"})).unwrap();
    assert_eq!(texts(&s), ["one", "two"]);
    assert_eq!(links(&s), [("One".into(), false), ("two".into(), false)]);
    let warning = r.get("warning").and_then(|w| w.as_str()).unwrap_or_default();
    assert!(!warning.is_empty(), "the result says the text was kept: {r}");
    assert_eq!(s.status, warning, "the status line says the same");
    // Text to display left as the selection shows it is no change, so there is nothing to report.
    let mut s = typed("go see kiln now");
    run(&mut s, "select.text", json!({"text": "see"}));
    let r = s.run("insert.link", &json!({"url": "https://example.org/", "text": "see"})).unwrap();
    assert!(r.get("warning").is_none(), "{r}");
}

#[test]
fn a_retyped_link_text_is_tracked() {
    let mut s = typed("go see kiln now");
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "kiln"}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Oven"}));
    let p = s.doc.body.iter().find_map(|b| b.as_para()).unwrap();
    assert!(p.run_ranges().any(|(r, c)| &p.text[r] == "kiln" && c.del.is_some()), "the old text stays as a deletion");
    assert!(p.run_ranges().any(|(r, c)| &p.text[r] == "Oven" && c.ins.is_some() && c.link.is_some()));
}

#[test]
fn backspace_at_the_start_of_the_document_is_not_an_edit() {
    // #23: a key that changes nothing adds no undo step, marks no unsaved changes and
    // leaves the redo stack alone.
    let mut s = typed("alpha");
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 0}}));
    s.dirty = false;
    let depth = s.undo_depth();
    typ(&mut s, "\u{8}");
    assert_eq!(s.undo_depth(), depth, "no undo step");
    assert!(!s.dirty, "no unsaved changes");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "alpha");
}

/// `text` with the characters from `from` to `to` bold, the caret at `caret`.
fn with_bold(text: &str, from: usize, to: usize, caret: usize) -> Session {
    let mut s = Session::new(doc4me_doc::Document::from_text(text));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": from}, "focus": {"block": 0, "off": to}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": caret}}));
    s
}

/// Whether the character at `off` of the first paragraph is bold.
fn bold_at(s: &Session, off: usize) -> bool {
    s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(off).bold == Some(true)
}

/// #6518: after Backspace, Word types with the deleted character's formatting, not the one to
/// the left of the caret, and the Bold button shows it.
#[test]
fn typing_after_backspace_takes_the_deleted_characters_formatting() {
    // "Abc abc", "Abc" bold: Backspace after the plain space, then X is plain.
    let mut s = with_bold("Abc abc", 0, 3, 4);
    typ(&mut s, "\u{8}");
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(false));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "AbcXabc");
    assert!(!bold_at(&s, 3));
    // "abc Abc", "Abc" bold: Backspace after the bold A, then X is bold beside a plain space.
    let mut s = with_bold("abc Abc", 4, 7, 5);
    typ(&mut s, "\u{8}");
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true));
    typ(&mut s, "XY");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "abc XYbc");
    assert!(bold_at(&s, 4) && bold_at(&s, 5));
    // Several Backspaces: the last character deleted wins ("c", then the plain space).
    let mut s = with_bold("Abc abc", 0, 3, 4);
    typ(&mut s, "\u{8}\u{8}X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "AbXabc");
    assert!(bold_at(&s, 2));
    // Inside a word the Bold button shows the deleted character too, not the word: in "Ab c"
    // with all but the space bold, Backspace after the space leaves the caret in a bold "Abc".
    let mut s = with_bold("Ab c", 0, 2, 3);
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 4}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 3}}));
    typ(&mut s, "\u{8}");
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(false));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "AbXc");
    assert!(!bold_at(&s, 2));
}

/// #6518: a Backspace that changes nothing, at the start of the document, keeps formatting waiting
/// at the caret; one that joins paragraphs drops it. Observed in Word for Windows.
#[test]
fn backspace_at_the_document_start_keeps_waiting_formatting() {
    // "Abc def", "Abc" bold: Backspace deletes the bold A, the second one does nothing, X is bold.
    let mut s = with_bold("Abc def", 0, 3, 1);
    typ(&mut s, "\u{8}\u{8}");
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "Xbc def");
    assert!(bold_at(&s, 0));
    // Bold at the caret before plain "abc", then a Backspace that does nothing: X is still bold.
    let mut s = Session::new(doc4me_doc::Document::from_text("abc"));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 0}}));
    run(&mut s, "format.bold", json!({"value": true}));
    typ(&mut s, "\u{8}X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "Xabc");
    assert!(bold_at(&s, 0) && !bold_at(&s, 1));
    // "xyz" then bold "Abc": Backspace deletes the bold A, the second joins the paragraphs, and X
    // takes the plain z to its left.
    let mut s = Session::new(doc4me_doc::Document::from_text("xyz\nAbc"));
    run(&mut s, "select.range", json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 3}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 1}}));
    typ(&mut s, "\u{8}\u{8}X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "xyzXbc");
    assert!(!bold_at(&s, 3) && bold_at(&s, 4));
}

/// #6518: Ctrl+Backspace that deletes nothing, at the start of the document, keeps formatting
/// waiting at the caret, as a plain Backspace there does; one that deletes a word or joins
/// paragraphs drops it. Observed in Word for Windows.
#[test]
fn ctrl_backspace_at_the_document_start_keeps_waiting_formatting() {
    // "Ab def", "A" bold: Backspace deletes the bold A, Ctrl+Backspace does nothing, X is bold
    // beside a plain "b".
    let mut s = with_bold("Ab def", 0, 1, 1);
    typ(&mut s, "\u{8}");
    run(&mut s, "text.deleteWordBack", json!({}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "Xb def");
    assert!(bold_at(&s, 0) && !bold_at(&s, 1));
    // Bold at the caret before plain "abc", then a Ctrl+Backspace that does nothing: X is bold.
    let mut s = Session::new(doc4me_doc::Document::from_text("abc"));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 0}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "text.deleteWordBack", json!({}));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "Xabc");
    assert!(bold_at(&s, 0) && !bold_at(&s, 1));
    // "pq xy Ab", "A" bold: Backspace deletes the bold A, Ctrl+Backspace deletes "xy ", X is plain.
    let mut s = with_bold("pq xy Ab", 6, 7, 7);
    typ(&mut s, "\u{8}");
    run(&mut s, "text.deleteWordBack", json!({}));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "pq Xb");
    assert!(!bold_at(&s, 3));
    // "pq" then "Ab", "A" bold: Backspace deletes the bold A, Ctrl+Backspace joins the
    // paragraphs, X is plain.
    let mut s = Session::new(doc4me_doc::Document::from_text("pq\nAb"));
    run(&mut s, "select.range", json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 1}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 1}}));
    typ(&mut s, "\u{8}");
    run(&mut s, "text.deleteWordBack", json!({}));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "pqXb");
    assert!(!bold_at(&s, 2));
}

/// #6518 review: Find, Go To and a click elsewhere move the caret without the caret commands;
/// the formatting Backspace carried over stays behind. Observed in Word for Windows: typing over
/// a found word takes that word's formatting, and a Find with no match keeps the carried one.
#[test]
fn backspace_formatting_is_not_kept_past_find_or_go_to() {
    // "Xy plain word", "X" bold: Backspace the bold X, Find "word" and type over it: Q is plain.
    let mut s = with_bold("Xy plain word", 0, 1, 1);
    typ(&mut s, "\u{8}");
    run(&mut s, "edit.find", json!({"text": "word"}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(false));
    typ(&mut s, "Q");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "y plain Q");
    assert!(!bold_at(&s, 8));
    // Go To a paragraph puts a caret before a plain word: Q is plain.
    let mut s = Session::new(doc4me_doc::Document::from_text("Xy plain\nword"));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 1}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 1}}));
    typ(&mut s, "\u{8}");
    run(&mut s, "edit.goto", json!({"paragraph": 2}));
    assert_eq!(s.sel, crate::Selection::caret(Pos::body(1, 0)));
    typ(&mut s, "Q");
    assert_eq!(s.doc.para_at(&Pos::body(1, 0)).unwrap().text, "Qword");
    assert_ne!(s.doc.para_at(&Pos::body(1, 0)).unwrap().props_of_char(0).bold, Some(true));
    // A caret the front end puts elsewhere itself (a right-click in the text): Q is plain.
    let mut s = with_bold("Xy plain word", 0, 1, 1);
    typ(&mut s, "\u{8}");
    s.sel = crate::Selection::caret(Pos::body(0, 8));
    assert_ne!(s.typing_props().bold, Some(true));
    typ(&mut s, "Q");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "y plain Qword");
    assert!(!bold_at(&s, 8));
    // A Find with no match leaves the caret where it was, and the formatting with it: Q is bold.
    let mut s = with_bold("Xy plain word", 0, 1, 1);
    typ(&mut s, "\u{8}");
    run(&mut s, "edit.find", json!({"text": "zzz"}));
    typ(&mut s, "Q");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "Qy plain word");
    assert!(bold_at(&s, 0));
}

/// #6518: the carried formatting goes on with the typing that follows, and Undo of that typing
/// brings it back where it was, so typing again there takes it once more.
#[test]
fn backspace_formatting_follows_typing_and_comes_back_with_undo() {
    // "ab Cd", "C" bold: Backspace the bold C, then Y and X are both bold (Word).
    let mut s = with_bold("ab Cd", 3, 4, 4);
    typ(&mut s, "\u{8}YX");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "ab YXd");
    assert!(bold_at(&s, 3) && bold_at(&s, 4) && !bold_at(&s, 5));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "ab d");
    typ(&mut s, "Z");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "ab Zd");
    assert!(bold_at(&s, 3));
}

/// #6518: with Track Changes on, Backspace leaves the character in place marked deleted, and text
/// typed next still takes its formatting (a tracked insertion, never marked deleted); moving the
/// caret away and back drops it. Backspace over the author's own tracked insertion, which removes
/// it, carries it too. Observed in Word for Windows.
#[test]
fn tracked_backspace_carries_the_deleted_characters_formatting() {
    // "xy Abc", "Abc" bold: Backspace after the bold A, then X is bold beside a plain space.
    let mut s = with_bold("xy Abc", 3, 6, 4);
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "\u{8}");
    assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, 3)));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true));
    typ(&mut s, "X");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.text, "xy XAbc", "the A stays, marked deleted");
    let x = p.props_of_char(3);
    assert!(x.bold == Some(true) && x.ins.is_some() && x.del.is_none(), "X is a bold tracked insertion: {x:?}");
    assert!(p.props_of_char(4).del.is_some() && p.props_of_char(5).del.is_none());
    // Moving the caret right and back after the Backspace drops it: X is plain.
    let mut s = with_bold("xy Abc", 3, 6, 4);
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "\u{8}");
    run(&mut s, "caret.right", json!({}));
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, 3)));
    typ(&mut s, "X");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "xy XAbc");
    assert!(!bold_at(&s, 3));
    // A bold A this author typed with Track Changes on: Backspace removes it, X is still bold.
    let mut s = Session::new(doc4me_doc::Document::from_text("xy "));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 3}}));
    run(&mut s, "format.bold", json!({"value": true}));
    typ(&mut s, "A");
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 4}}));
    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "xy ");
    typ(&mut s, "X");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.text, "xy X");
    let x = p.props_of_char(3);
    assert!(x.bold == Some(true) && x.ins.is_some() && x.del.is_none(), "X is a bold tracked insertion: {x:?}");
}

/// #6766: a haraka typed after a letter of right-to-left text that came from a file (its runs
/// marked right to left, as a reopened DOCX has them) goes into the letter's run, so the font
/// places it on the letter. Typed text takes its direction from its own letters, but a
/// combining mark has none: it took no direction, landed in a run of its own, and was shaped
/// apart from its letter, drawn beside it instead of on it.
#[test]
fn a_typed_haraka_joins_the_run_of_its_letter() {
    let mut s = typed("\u{0628}\u{064E}");
    let path = s.sel.focus.path.clone();
    for r in &mut s.doc.para_mut(StoryRef::Body, &path).unwrap().runs {
        r.props.rtl = Some(true);
    }
    typ(&mut s, "\u{8}");
    typ(&mut s, "\u{0650}");
    let p = s.doc.para(StoryRef::Body, &path).unwrap();
    assert_eq!(p.text, "\u{0628}\u{0650}");
    assert_eq!(p.runs.len(), 1, "the mark is in its letter's run: {:?}", p.runs);
    assert_eq!(p.props_of_char("\u{0628}".len()).rtl, Some(true));
    // Typed letters still take their direction from themselves: Latin isn't right to left.
    typ(&mut s, "a");
    let p = s.doc.para(StoryRef::Body, &path).unwrap();
    assert_eq!(p.props_of_char(p.text.len() - 1).rtl, None, "a typed Latin letter");
}

/// Arabic vowel and Quranic marks are individually editable without retyping their base.
#[test]
fn arabic_backspace_removes_one_mark_and_keeps_the_base() {
    for mark in [
        '\u{0610}',
        '\u{064B}',
        '\u{064C}',
        '\u{064D}',
        '\u{064E}',
        '\u{064F}',
        '\u{0650}',
        '\u{0651}',
        '\u{0652}',
        '\u{065F}',
        '\u{0670}',
        '\u{06D6}',
        '\u{06DF}',
        '\u{06E7}',
        '\u{06EA}',
        '\u{0897}',
        '\u{089F}',
        '\u{08CA}',
        '\u{08E1}',
        '\u{08E3}',
        '\u{08FF}',
        '\u{10EFA}',
        '\u{10EFF}',
    ] {
        let original = format!("Λ ب{mark}");
        let mut s = typed(&original);
        typ(&mut s, "\u{8}");
        assert_eq!(paras(&s)[0].0, "Λ ب", "mark U+{:04X}", u32::from(mark));
        assert_eq!(s.sel.focus.off, "Λ ب".len());
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(paras(&s)[0].0, original);
        run(&mut s, "edit.redo", json!({}));
        typ(&mut s, "\u{0650}");
        assert_eq!(paras(&s)[0].0, "Λ ب\u{0650}");
    }
}

#[test]
fn arabic_backspace_uses_stored_mark_order_but_delete_keeps_the_cluster() {
    for marks in ["\u{0651}\u{064E}", "\u{064E}\u{0651}"] {
        let mut s = typed(&format!("ب{marks}"));
        typ(&mut s, "\u{8}");
        assert_eq!(paras(&s)[0].0, format!("ب{}", marks.chars().next().unwrap()));
        typ(&mut s, "\u{8}");
        assert_eq!(paras(&s)[0].0, "ب");
        typ(&mut s, "\u{8}");
        assert!(paras(&s)[0].0.is_empty());
        let original = format!("ب{marks}ت");
        let mut s = typed(&original);
        // Arabic arrows move visually. They still visit only whole-cluster boundaries.
        let boundaries = [0, original.len() - "ت".len(), original.len()];
        let mut visited = vec![s.sel.focus.off];
        for command in ["caret.right", "caret.right", "caret.left", "caret.left"] {
            run(&mut s, command, json!({}));
            assert!(boundaries.contains(&s.sel.focus.off));
            visited.push(s.sel.focus.off);
        }
        assert!(boundaries.iter().all(|off| visited.contains(off)));
        s.sel = crate::Selection::caret(Pos::body(0, 0));
        run(&mut s, "text.delete", json!({}));
        assert_eq!(paras(&s)[0].0, "ت");
    }
    for cluster in ["e\u{0301}", "👩‍💻", "👍🏽", "🇵🇱", "ב\u{05B7}"] {
        let s = typed(&format!("a{cluster}\u{8}"));
        assert_eq!(paras(&s)[0].0, "a", "unchanged grapheme {cluster}");
    }
}

#[test]
fn down_and_up_from_a_line_start_beside_a_table_go_into_it() {
    let mut s = typed("Intro line\n");
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let (table, _, _) = s.sel.focus.path.cell().unwrap();
    typ(&mut s, "a");
    let cell = |r: u32, c: u32| {
        let mut p = table.0.clone();
        p.extend([r, c, 0]);
        doc4me_doc::Path(p)
    };
    // From the start of the line above, left of the cells' text: the first cell, then the one
    // below, not the paragraph after the table.
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "caret.down", json!({}));
    assert_eq!(s.sel.focus.path, cell(0, 0));
    run(&mut s, "caret.down", json!({}));
    assert_eq!(s.sel.focus.path, cell(1, 0), "then the cell below");
    // Up from the start of the paragraph after it: the last row's first cell.
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "caret.up", json!({}));
    assert_eq!(s.sel.focus.path, cell(1, 0));
    // Shift+Down from the line above takes the first row, not the whole table.
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "caret.down", json!({"extend": true}));
    assert_eq!(s.sel.focus.path, cell(0, 1));
}

/// Left or Right as the canvas sends it: while an equation is edited the arrows move inside it
/// (`equation.move`, as ui-egui's `equation_key` does); otherwise they run the command bound to the
/// key, with Shift extending the selection.
fn arrow(s: &mut Session, key: &str) {
    if s.math.is_some() {
        run(s, "equation.move", json!({"dir": if key == "Left" { "left" } else { "right" }}));
        return;
    }
    let (key, extend) = key.strip_prefix("Shift+").map_or((key, false), |k| (k, true));
    let id = s.registry.by_shortcut(key).map(|c| c.id).unwrap_or_else(|| panic!("nothing bound to {key}"));
    run(s, id, if extend { json!({"extend": true}) } else { json!({}) });
}

#[test]
fn arrow_keys_skip_wholly_deleted_paragraphs_in_no_markup() {
    for (text, last) in [("AB\nCD\nEF", 2), ("AB\nCD\nDE\nEF", 3)] {
        let mut s = typed(text);
        let after_a = Pos::body(0, 1);
        let before_f = Pos::body(last, 1);
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, "select.range", json!({"anchor": after_a, "focus": before_f}));
        run(&mut s, "text.delete", json!({}));
        for i in 1..last {
            let middle = s.doc.para_at(&Pos::body(i, 0)).unwrap();
            assert!(middle.mark.del.is_some() && middle.runs.iter().all(|r| r.props.del.is_some()));
        }

        run(&mut s, "review.markup", json!({"value": "noMarkup"}));
        for (from, key, shift, across, next) in [
            (after_a.clone(), "Right", "Shift+Right", Pos::body(last, 0), Pos::body(last, 2)),
            (before_f.clone(), "Left", "Shift+Left", Pos::body(0, 2), Pos::body(0, 0)),
        ] {
            run(&mut s, "caret.set", json!({"pos": from}));
            arrow(&mut s, shift);
            assert_eq!((&s.sel.anchor, &s.sel.focus), (&from, &across));
            run(&mut s, "caret.set", json!({"pos": from}));
            arrow(&mut s, key);
            assert!(s.sel.is_collapsed());
            assert_eq!(s.sel.focus, across);
            arrow(&mut s, key);
            assert_eq!(s.sel.focus, next);
        }

        run(&mut s, "review.markup", json!({"value": "allMarkup"}));
        run(&mut s, "review.trackingOptions", json!({"balloons": "inline"}));
        for (from, key, expected) in [(Pos::body(0, 2), "Right", Pos::body(1, 0)), (Pos::body(last, 0), "Left", Pos::body(last - 1, 2))] {
            run(&mut s, "caret.set", json!({"pos": from}));
            arrow(&mut s, key);
            assert_eq!(s.sel.focus, expected);
        }
    }
}

/// The equation being edited and the caret in it.
fn editing(s: &Session) -> Option<(Pos, doc4me_doc::math_edit::MathPos)> {
    s.math.as_ref().map(|m| (m.at.clone(), m.pos.clone()))
}

/// Presses `key` until the caret is out of the equation (at most 10 times).
fn arrow_out(s: &mut Session, key: &str) {
    for _ in 0..10 {
        if s.math.is_none() {
            return;
        }
        arrow(s, key);
    }
    panic!("{key} didn't leave the equation");
}

/// "a", an equation `x+y`, "b"; or with `n` equations side by side.
fn equations_between_a_and_b(n: usize) -> Session {
    let mut s = typed("ab");
    for _ in 0..n {
        run(&mut s, "caret.set", json!({"pos": Pos::body(0, 1)}));
        run(&mut s, "insert.equation", json!({"linear": "x+y", "edit": false}));
    }
    s
}

#[test]
fn left_and_right_keys_step_into_and_out_of_an_equation() {
    use doc4me_doc::math_edit::{MathPos, units};
    let e = doc4me_doc::para::OBJ.len_utf8();
    let end = MathPos::new(Vec::new(), units(&doc4me_doc::math::parse_linear("x+y")));
    let mut s = equations_between_a_and_b(1);
    // Right from "a|" opens the equation at its start; leaving it past its end puts the caret
    // after it, so the next Right goes on over "b".
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 1)}));
    arrow(&mut s, "Right");
    assert_eq!(editing(&s), Some((Pos::body(0, 1), MathPos::default())));
    arrow_out(&mut s, "Right");
    assert_eq!(s.sel.focus, Pos::body(0, 1 + e));
    arrow(&mut s, "Right");
    assert_eq!((editing(&s), s.sel.focus.clone()), (None, Pos::body(0, 2 + e)));
    // Left over "b", then into the equation at its end; out past its start, then on over "a".
    arrow(&mut s, "Left");
    assert_eq!((editing(&s), s.sel.focus.clone()), (None, Pos::body(0, 1 + e)));
    arrow(&mut s, "Left");
    assert_eq!(editing(&s), Some((Pos::body(0, 1), end)));
    arrow_out(&mut s, "Left");
    assert_eq!(s.sel.focus, Pos::body(0, 1));
    arrow(&mut s, "Left");
    assert_eq!((editing(&s), s.sel.focus.clone()), (None, Pos::body(0, 0)));
    // Shift+Right selects over the equation as one character, as before.
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 1)}));
    arrow(&mut s, "Shift+Right");
    assert_eq!((editing(&s), s.sel.anchor.clone(), s.sel.focus.clone()), (None, Pos::body(0, 1), Pos::body(0, 1 + e)));
    // With text selected, Left and Right only collapse the selection, even when its moving end is
    // next to the equation.
    arrow(&mut s, "Left");
    assert_eq!((editing(&s), s.sel.anchor.clone(), s.sel.focus.clone()), (None, Pos::body(0, 1), Pos::body(0, 1)));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    arrow(&mut s, "Shift+Right");
    arrow(&mut s, "Right");
    assert_eq!((editing(&s), s.sel.anchor.clone(), s.sel.focus.clone()), (None, Pos::body(0, 1), Pos::body(0, 1)));
}

#[test]
fn arrow_keys_skip_a_deleted_equation_in_no_markup() {
    let mut s = equations_between_a_and_b(1);
    let before = Pos::body(0, 1);
    let after = Pos::body(0, 1 + doc4me_doc::para::OBJ.len_utf8());
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": before, "focus": after}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    let end = Pos::body(0, after.off + 1);
    for (from, key, expected) in [(before, "Right", end), (after, "Left", Pos::body(0, 0))] {
        run(&mut s, "caret.set", json!({"pos": from}));
        arrow(&mut s, key);
        assert!(editing(&s).is_none(), "{key} must not open a hidden equation");
        assert_eq!(s.sel.focus, expected);
    }
}

#[test]
fn arrow_keys_enter_a_visible_equation_across_a_hidden_deletion() {
    use doc4me_doc::math_edit::{MathPos, units};

    let equation_width = doc4me_doc::para::OBJ.len_utf8();
    let before = "a".len();
    let after = "aé".len();
    let end = MathPos::new(Vec::new(), units(&doc4me_doc::math::parse_linear("x+y")));
    for markup in ["noMarkup", "allMarkup"] {
        for (key, shift_key, equation, from, across, math_pos) in [
            ("Right", "Shift+Right", after, before, after + equation_width, MathPos::default()),
            ("Left", "Shift+Left", before, after + equation_width, before, end.clone()),
        ] {
            let mut s = typed("aéb");
            let from = Pos::body(0, from);
            let equation = Pos::body(0, equation);
            run(&mut s, "caret.set", json!({"pos": equation}));
            run(&mut s, "insert.equation", json!({"linear": "x+y", "edit": false}));
            run(&mut s, "review.trackChanges", json!({"value": true}));
            run(&mut s, "select.text", json!({"text": "é"}));
            run(&mut s, "text.delete", json!({}));
            run(&mut s, "review.markup", json!({"value": markup}));
            if markup == "allMarkup" {
                run(&mut s, "review.trackingOptions", json!({"balloons": "inline", "deleteMark": "hidden"}));
            }

            run(&mut s, "caret.set", json!({"pos": from}));
            arrow(&mut s, shift_key);
            assert!(editing(&s).is_none(), "{shift_key} extends the selection");
            assert_eq!((s.sel.anchor.clone(), s.sel.focus.clone()), (from.clone(), Pos::body(0, across)));

            run(&mut s, "caret.set", json!({"pos": from}));
            arrow(&mut s, key);
            assert_eq!(editing(&s), Some((equation, math_pos)), "{key} with {markup}");
        }
    }
}

#[test]
fn right_out_of_an_equation_steps_into_the_one_beside_it() {
    let e = doc4me_doc::para::OBJ.len_utf8();
    let mut s = equations_between_a_and_b(2);
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 1)}));
    arrow(&mut s, "Right");
    assert_eq!(editing(&s).map(|(at, _)| at), Some(Pos::body(0, 1)), "into the first one");
    arrow_out(&mut s, "Right");
    assert_eq!(s.sel.focus, Pos::body(0, 1 + e), "between the two equations");
    arrow(&mut s, "Right");
    assert_eq!(editing(&s), Some((Pos::body(0, 1 + e), doc4me_doc::math_edit::MathPos::default())), "into the second one");
    arrow_out(&mut s, "Right");
    arrow(&mut s, "Left");
    assert_eq!(editing(&s).map(|(at, _)| at), Some(Pos::body(0, 1 + e)), "Left goes back into the second one");
    arrow_out(&mut s, "Left");
    arrow(&mut s, "Left");
    assert_eq!(editing(&s).map(|(at, _)| at), Some(Pos::body(0, 1)), "then into the first");
}

#[test]
fn overtype_keeps_combining_characters_whole_through_autocorrect_history() {
    let original = "tehe\u{301}";
    let mut s = Session::new(doc4me_doc::Document::from_text(original));
    run(&mut s, "review.language", json!({"lang": "en-US", "default": true}));
    run(&mut s, "tools.autocorrect", json!({"enabled": true, "replaceText": true, "capSentences": false}));
    run(&mut s, "text.overtype", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 3)}));

    for (command, params, expected, offset) in [
        ("text.insert", json!({"text": " "}), "the ", 4),
        ("edit.undo", json!({}), "teh ", 4),
        ("edit.redo", json!({}), "the ", 4),
        ("edit.undo", json!({}), "teh ", 4),
        ("edit.undo", json!({}), original, 3),
        ("edit.redo", json!({}), "teh ", 4),
        ("edit.redo", json!({}), "the ", 4),
    ] {
        run(&mut s, command, params);
        assert_eq!(s.doc.plain_text(StoryRef::Body), expected, "{command}");
        assert_eq!(s.sel.anchor, Pos::body(0, offset), "{command}: anchor");
        assert_eq!(s.sel.focus, Pos::body(0, offset), "{command}: focus");
    }
}

#[test]
fn overtype_keeps_caret_after_a_cluster_joined_to_the_untouched_suffix() {
    let original = "e\u{301}x\u{1f1e6}\u{1f1e7}";
    let joined = "X\u{1f1fa}\u{1f1e6}\u{1f1e7}";
    let after_flag = "X\u{1f1fa}\u{1f1e6}".len();
    for paragraphs in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::from_text(original));
        run(&mut s, "text.overtype", json!({"value": true}));
        run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
        for (command, params, expected, offset) in [
            ("text.insert", json!({"text": "X\u{1f1fa}", "paragraphs": paragraphs}), joined, after_flag),
            ("edit.undo", json!({}), original, 0),
            ("edit.redo", json!({}), joined, after_flag),
        ] {
            run(&mut s, command, params);
            assert_eq!(s.doc.plain_text(StoryRef::Body), expected, "{command}");
            assert_eq!(s.sel.anchor, Pos::body(0, offset), "{command}: anchor");
            assert_eq!(s.sel.focus, Pos::body(0, offset), "{command}: focus");
        }
    }
}

#[test]
fn overtype_typed_key_by_key_completes_conjuncts_and_marks_without_erasing_more() {
    let hindi_old = "\u{917}\u{918}\u{91a}\u{91b}\u{91c}\u{91d}";
    let cases = [
        ("\u{915}\u{94d}\u{937}", hindi_old, "\u{915}\u{94d}\u{937}\u{918}\u{91a}\u{91b}\u{91c}\u{91d}"),
        ("\u{1781}\u{17d2}\u{1798}", "\u{1782}\u{1783}\u{1784}", "\u{1781}\u{17d2}\u{1798}\u{1783}\u{1784}"),
        ("\u{1019}\u{1039}\u{1018}", "\u{101a}\u{101b}\u{101c}", "\u{1019}\u{1039}\u{1018}\u{101b}\u{101c}"),
        ("\u{915}\u{94d}\u{937}", "\u{915}\u{94d}\u{937} abc", "\u{915}\u{94d}\u{937} abc"),
        ("\u{915}\u{93f}\u{938}\u{940}", "\u{915}\u{93f}\u{938}\u{940} abc", "\u{915}\u{93f}\u{938}\u{940} abc"),
        ("e\u{301}", "e\u{301}bcd", "e\u{301}bcd"),
    ];
    for (typed, old, expected) in cases {
        let mut s = Session::new(doc4me_doc::Document::from_text(old));
        run(&mut s, "text.overtype", json!({"value": true}));
        run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
        for c in typed.chars() {
            run(&mut s, "text.insert", json!({"text": c.to_string(), "raw": true}));
        }
        assert_eq!(s.doc.plain_text(StoryRef::Body), expected, "typing {typed:?} over {old:?}");
    }
}

#[test]
fn overtype_counts_typed_clusters_and_stops_before_an_invisible_marker() {
    let mut s = Session::new(doc4me_doc::Document::from_text("abc"));
    let at = Pos::body(0, 2);
    let bookmark = doc4me_doc::InlineObject::BookmarkStart { name: "anchor".into() };
    s.doc.insert_object(&at, bookmark.clone(), &Default::default()).unwrap();
    run(&mut s, "text.overtype", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    run(&mut s, "text.insert", json!({"text": "e\u{301}", "raw": true}));
    assert_eq!(s.doc.para_at(&at).unwrap().text, "e\u{301}b\u{fffc}c");

    run(&mut s, "text.insert", json!({"text": "XY", "raw": true}));
    let para = s.doc.para_at(&at).unwrap();
    assert_eq!(para.text, "e\u{301}XY\u{fffc}c");
    assert_eq!(para.objects_with_offsets().next(), Some((5, &bookmark)));
}

#[test]
fn tracked_replacement_keeps_inserted_paragraphs_on_accept() {
    for (original, replacement) in
        [("one", "A1\nB1"), ("one\ntwo", "A1\nB1"), ("one\ntwo", "A1\nB1\nC1"), ("第一行\nسطر ثان", "新しい行\nسطر جديد\nFinal")]
    {
        let mut s = Session::new(doc4me_doc::Document::from_text(original));
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, "select.all", json!({}));
        let before = s.doc.body.clone();
        let depth = s.undo_depth();
        run(&mut s, "edit.pasteText", json!({"text": replacement}));
        assert_eq!(s.undo_depth(), depth + 1, "the replacement is one undo step");
        let pending = s.doc.clone();
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.body, before);
        run(&mut s, "edit.redo", json!({}));
        assert_eq!(s.doc.body, pending.body);
        for reopen in [false, true] {
            let doc = if reopen { doc4me_docx::read(&doc4me_docx::write(&pending).unwrap()).unwrap() } else { pending.clone() };
            let mut accept = Session::new(doc.clone());
            run(&mut accept, "review.acceptAll", json!({}));
            assert_eq!(accept.doc.plain_text(StoryRef::Body), replacement, "{original:?}, reopen={reopen}");
            assert!(accept.doc.revisions.is_empty());
            let mut reject = Session::new(doc);
            run(&mut reject, "review.rejectAll", json!({}));
            assert_eq!(reject.doc.plain_text(StoryRef::Body), original, "reopen={reopen}");
            assert!(reject.doc.revisions.is_empty());
        }
    }
}

#[test]
fn tracked_replacement_split_preserves_original_marks_and_formatting() {
    let mut s = typed("old");
    s.author = "Original author".into();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    typ(&mut s, "\nlast");
    let first = s.doc.para_mut(StoryRef::Body, &Pos::body(0, 0).path).unwrap();
    first.mark.bold = Some(true);
    first.mark.size = Some(14.0);
    first
        .format(0, first.len(), &|c| {
            c.bold = Some(true);
            c.size = Some(14.0);
        })
        .unwrap();
    first.props.space_after = Some(7.0);
    let original_mark = first.mark.clone();
    let original_props = first.props.clone();
    assert!(original_mark.ins.is_some());
    s.author = "Replacement author".into();
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.pasteText", json!({"text": "A1\nB1"}));
    let inserted = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert!(inserted.mark.ins.is_some());
    assert_ne!(inserted.mark.ins, original_mark.ins, "the new break belongs to the replacement author");
    assert_eq!(inserted.mark.del, None, "a new break is not the original deleted break");
    assert_eq!((inserted.mark.bold, inserted.mark.size), (Some(true), Some(14.0)));
    assert_eq!(inserted.props, original_props);
    let tail = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!(tail.mark.ins, original_mark.ins, "the original mark retains its insertion identity");
    assert!(tail.mark.del.is_some(), "the replacement still deletes the original mark");
    assert_eq!((tail.mark.bold, tail.mark.size), (Some(true), Some(14.0)));
    assert_eq!(tail.props, original_props);
}

#[test]
fn tracked_replacement_preserves_partial_selection_formatting() {
    let mut s = Session::new(doc4me_doc::Document::from_text("prefix old\nlast suffix"));
    run(&mut s, "para.bullets", json!({}));
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 6)}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": Pos::body(1, 4), "focus": Pos::body(1, 11)}));
    run(&mut s, "format.italic", json!({"value": true}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 7), "focus": Pos::body(1, 4)}));
    run(&mut s, "edit.pasteText", json!({"text": "A1\nB1"}));
    let pending = s.doc.clone();
    for reopen in [false, true] {
        let doc = if reopen { doc4me_docx::read(&doc4me_docx::write(&pending).unwrap()).unwrap() } else { pending.clone() };
        let mut accept = Session::new(doc);
        run(&mut accept, "review.acceptAll", json!({}));
        assert_eq!(accept.doc.plain_text(StoryRef::Body), "prefix A1\nB1 suffix");
        let first = accept.doc.para_at(&Pos::body(0, 0)).unwrap();
        assert!(first.props.numbering.is_some(), "the untouched prefix stays in its list");
        assert_eq!(first.props_of_char(0).bold, Some(true));
        let last = accept.doc.para_at(&Pos::body(1, 0)).unwrap();
        assert_eq!(last.props_of_char(last.len() - 1).italic, Some(true));
    }
}

#[test]
fn plain_text_paste_keeps_an_empty_paragraph_in_a_list() {
    // Issue #422: the pasted paragraph separators went through Enter, which ends the list on an
    // empty item, so `A\n\nB` lost its empty paragraph.
    // Paste of plain text from another program goes the same way.
    for (id, v) in [
        ("edit.pasteText", json!({"text": "A\n\nB"})),
        ("edit.pasteSpecial", json!({"as": "text", "text": "A\n\nB"})),
        ("edit.paste", json!({"text": "A\n\nB"})),
    ] {
        let mut s = s();
        run(&mut s, "para.bullets", json!({}));
        run(&mut s, id, v);
        assert_eq!(paras(&s), vec![para("A", Some(0)), para("", Some(0)), para("B", Some(0))], "{id}");
    }
    // Enter twice still ends the list.
    let mut s = s();
    run(&mut s, "para.bullets", json!({}));
    typ(&mut s, "A\n\nB");
    assert_eq!(paras(&s), vec![para("A", Some(0)), para("B", None)]);
}

/// Each body paragraph's text and paragraph formatting.
fn para_formats(s: &Session) -> Vec<(String, doc4me_doc::props::ParaProps)> {
    s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| (p.text.clone(), p.props.clone())).collect()
}

/// Plain text from another program pastes as Keep Text Only does, as in Word: every pasted line
/// becomes a paragraph formatted like the paragraph it lands in. Paste gave the lines after the
/// first default formatting, and the text after the caret went with the last line, so a
/// right-to-left paragraph came out left-to-right from its second line on.
#[test]
fn plain_text_paste_gives_every_line_the_formatting_of_its_paragraph() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "بداية نهاية", "raw": true}));
    run(&mut s, "para.rtl", json!({}));
    run(&mut s, "para.indents", json!({"left": 18, "right": 36}));
    run(&mut s, "para.spacing", json!({"after": 12}));
    let before = para_formats(&s);
    let [(_, props)] = &before[..] else { panic!("{before:?}") };
    assert_eq!(props.bidi, Some(true));
    let off = "بداية ".len();
    for id in ["edit.paste", "edit.pasteText"] {
        run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": off}}));
        run(&mut s, id, json!({"text": "سطر أول\r\nسطر ثان\r\nسطر ثالث"}));
        let want: Vec<(String, _)> = ["بداية سطر أول", "سطر ثان", "سطر ثالثنهاية"].iter().map(|t| (t.to_string(), props.clone())).collect();
        assert_eq!(para_formats(&s), want, "{id}");
        // One undo step takes the whole paste out again.
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(para_formats(&s), before, "{id}");
    }
}

/// Empty lines in pasted plain text come through as empty paragraphs, formatted like the rest,
/// and so does a line break at the end of the text. The text takes the formatting before the
/// caret.
#[test]
fn plain_text_paste_keeps_empty_lines_as_paragraphs() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Lead ", "raw": true}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "para.alignCenter", json!({}));
    run(&mut s, "para.spacing", json!({"before": 6, "after": 18}));
    let props = para_formats(&s)[0].1.clone();
    run(&mut s, "edit.paste", json!({"text": "Alpha one.\n\nAlpha two.\n\n\nAlpha three.\n"}));
    let got = para_formats(&s);
    let texts: Vec<&str> = got.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(texts, ["Lead Alpha one.", "", "Alpha two.", "", "", "Alpha three.", ""]);
    assert!(got.iter().all(|(_, p)| *p == props), "{got:?}");
    assert_eq!(s.sel.focus, Pos::body(6, 0), "the caret ends after the pasted text");
    let bold = s.doc.body.iter().filter_map(|b| b.as_para()).all(|p| p.runs.iter().all(|r| r.props.bold == Some(true)));
    assert!(bold, "the pasted text takes the bold before the caret");
}

/// Select All then Delete or Backspace empties the document, tables included (Word, #1198):
/// whether the text starts with a table or with a paragraph.
#[test]
fn select_all_then_delete_removes_tables() {
    let tables = |s: &Session| s.doc.body.iter().filter(|b| b.as_table().is_some()).count();
    for key in ["text.delete", "text.backspace"] {
        let mut s = typed("");
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        typ(&mut s, "cell");
        assert_eq!(tables(&s), 1);
        run(&mut s, "select.all", json!({}));
        run(&mut s, key, json!({}));
        assert_eq!(tables(&s), 0, "{key}: a table at the start of the document goes");
        assert_eq!(s.doc.plain_text(StoryRef::Body), "", "{key}");

        let mut s = typed("before\n");
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        typ(&mut s, "cell");
        assert_eq!(tables(&s), 1);
        run(&mut s, "select.all", json!({}));
        run(&mut s, key, json!({}));
        assert_eq!(tables(&s), 0, "{key}: a table after text goes");
        assert_eq!(s.doc.plain_text(StoryRef::Body), "", "{key}");
    }
}

/// Tab in a table typed in right-to-left text: like Word, a table inserted in a
/// right-to-left paragraph is a right-to-left table, so its first cell stands at the right and
/// Tab moves to the cell on the left (the next one in reading order); Shift+Tab comes back. A
/// table inserted in a left-to-right paragraph is unchanged: Tab moves right.
#[test]
fn tab_in_a_table_inserted_in_right_to_left_text_moves_left() {
    // The caret's cell column and the x of that cell on the page.
    fn caret_cell_x(s: &mut Session) -> (usize, f32) {
        let (_, r, c) = s.sel.focus.path.cell().expect("caret in a cell");
        let x = s
            .layout()
            .pages
            .iter()
            .flat_map(|p| p.items.iter())
            .find_map(|it| match it {
                doc4me_layout::Placed::Cell { rect, row, cell, covered: false, .. } if *row == r && *cell == c => Some(rect.x),
                _ => None,
            })
            .expect("cell laid out");
        (c, x)
    }
    for (keys, rtl) in [("مرحبا\n", true), ("Hello\n", false)] {
        let mut s = s();
        typ(&mut s, keys);
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 3}));
        let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("table");
        assert_eq!(t.props.bidi_visual, rtl, "{keys:?}: the table takes the paragraph's direction");
        let (c0, x0) = caret_cell_x(&mut s);
        typ(&mut s, "\t");
        let (c1, x1) = caret_cell_x(&mut s);
        assert_eq!((c0, c1), (0, 1), "{keys:?}: Tab goes to the next cell in reading order");
        assert_eq!(x1 < x0, rtl, "{keys:?}: Tab moves {} ({x0} -> {x1})", if rtl { "left" } else { "right" });
        run(&mut s, "text.backTab", json!({}));
        assert_eq!(caret_cell_x(&mut s), (0, x0), "{keys:?}: Shift+Tab comes back");
    }
}

fn first_letter_list(s: &Session) -> Vec<String> {
    s.prefs.autocorrect.exceptions.clone()
}

#[test]
fn backspacing_an_automatic_i_keeps_the_retyped_word_lowercase() {
    let mut s = typed("so i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I ");
    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So i");
    typ(&mut s, " want this and i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So i want this and I ");

    let mut s = typed("so i ");
    typ(&mut s, "\u{8}\u{8}i want this and i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So i want this and I ");

    let s = typed("i \u{8}\u{8}i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "i ");

    let s = typed("so I \u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I");
}

#[test]
fn automatic_i_keeps_pending_first_letter_exception_from_earlier_sentence_capital() {
    let mut s = typed("hello there. so i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello there. So I ");
    // Backspacing back to "hello there. " and retyping "so " still learns "there.".
    typ(&mut s, "\u{8}\u{8}\u{8}\u{8}\u{8}so ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello there. so ");
    assert_eq!(first_letter_list(&s), ["there."]);

    // Restoring lowercase "i" first still leaves the earlier sentence-capital record intact.
    let mut s = typed("hello there. so i ");
    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello there. So i");
    typ(&mut s, " \u{8}\u{8}\u{8}\u{8}\u{8}so ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello there. so ");
    assert_eq!(first_letter_list(&s), ["there."]);
}

#[test]
fn restoring_a_lowercase_i_preserves_the_deleted_separators_formatting_for_typing() {
    let mut s = typed("so ");
    run(&mut s, "format.bold", json!({"value": true}));
    typ(&mut s, "i");
    run(&mut s, "format.bold", json!({"value": false}));
    typ(&mut s, " ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I ");
    assert!(bold_at(&s, 3) && !bold_at(&s, 4));

    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So i");
    assert!(bold_at(&s, 3));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(false));
    typ(&mut s, "x");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So ix");
    assert!(!bold_at(&s, 4), "the deleted separator was plain");
}

#[test]
fn restoring_a_lowercase_i_keeps_its_hyperlink() {
    let mut s = typed("so ");
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "ab"}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 4}}));
    typ(&mut s, " i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So a I b");
    assert_eq!(links(&s), [("a I b".into(), false)]);

    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So a ib");
    assert_eq!(links(&s), [("a ib".into(), false)]);
    typ(&mut s, "x");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So a ixb");
    assert_eq!(links(&s), [("a ib".into(), false)], "the next letter uses the unlinked separator formatting");
}

/// Each body paragraph's laid-out number (`None`: none) and its style.
fn numbers(s: &mut Session) -> Vec<(Option<String>, String)> {
    let l = s.layout();
    let labels: Vec<Option<String>> =
        l.pages
            .iter()
            .flat_map(|p| &p.items)
            .filter_map(|i| {
                if let doc4me_layout::Placed::Lines { para, l0: 0, .. } = i { Some(para.label.as_ref().map(|lb| lb.text.clone())) } else { None }
            })
            .collect();
    let styles = s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.props.style.clone().unwrap_or_else(|| "Normal".into()));
    labels.into_iter().zip(styles).collect()
}

fn num(label: Option<&str>, style: &str) -> (Option<String>, String) {
    (label.map(str::to_string), style.to_string())
}

/// #1793: applying a heading style that carries list numbering numbers the paragraph, even one
/// whose numbering was switched off before.
#[test]
fn applying_a_numbered_heading_style_numbers_the_paragraph() {
    let mut s = s();
    typ(&mut s, "One");
    run(&mut s, "para.heading1", json!({}));
    run(&mut s, "list.multilevelPreset", json!({"preset": "headings"}));
    typ(&mut s, "\nTwo");
    run(&mut s, "para.numbering", json!({}));
    run(&mut s, "para.numbering", json!({"off": true}));
    assert_eq!(numbers(&mut s)[1].0, None);
    run(&mut s, "para.heading2", json!({}));
    assert_eq!(numbers(&mut s), [num(Some("1"), "Heading1"), num(Some("1.1"), "Heading2")]);
}

/// #1793: "1. " typed at the start of a heading numbers it and keeps the heading style; only
/// body text becomes List Paragraph.
#[test]
fn typing_1_dot_in_a_heading_keeps_the_heading_style() {
    let mut s = s();
    run(&mut s, "para.heading1", json!({}));
    typ(&mut s, "1. One\n");
    run(&mut s, "para.normal", json!({}));
    typ(&mut s, "1. Body");
    assert_eq!(numbers(&mut s), [num(Some("1."), "Heading1"), num(Some("1."), "ListParagraph")]);
    for (style, keys) in [("Heading2", "a) Part"), ("Subtitle", "1. Item")] {
        let mut s = self::s();
        run(&mut s, "para.style", json!({"style": style}));
        typ(&mut s, keys);
        let got = numbers(&mut s);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.is_some(), "{style}: a list");
        assert_eq!(got[0].1, style);
    }
}

// Backspace and Delete on selected tables, rows and columns (Word for Mac, #1844).

/// "before", a 3×3 table with cells `a1`…`c3` (column letter, row number), "after"; the caret
/// in the cell at row `r`, column `c`.
fn table_between(r: u32, c: u32) -> Session {
    let mut s = typed("before\n");
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 3}));
    typ(&mut s, "a1\tb1\tc1\ta2\tb2\tc2\ta3\tb3\tc3");
    run(&mut s, "caret.docEnd", json!({}));
    typ(&mut s, "after");
    let shape: Vec<&str> = s.doc.body.iter().map(|b| if b.as_table().is_some() { "table" } else { "para" }).collect();
    assert_eq!(shape, ["para", "table", "para"], "setup");
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, r, c, 0], "off": 0}}));
    s
}

fn tables(s: &Session) -> usize {
    s.doc.body.iter().filter(|b| b.as_table().is_some()).count()
}

/// The first top-level table's cells, row by row (tracked deletions included).
fn table_cells(s: &Session) -> Vec<Vec<String>> {
    s.doc
        .body
        .iter()
        .find_map(|b| b.as_table())
        .map(|t| {
            t.rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()).collect())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn backspace_with_the_whole_table_selected_removes_the_table() {
    let mut s = table_between(1, 1);
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(tables(&s), 0, "the table stays: {:?}", table_cells(&s));
    assert_eq!(texts(&s), ["before", "after"]);
    // The caret is in the paragraph that followed the table.
    assert_eq!(s.sel.focus, Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(1), off: 0 });
    assert!(s.sel.is_collapsed());
    // One undo brings it back.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(tables(&s), 1);
    assert_eq!(table_cells(&s), [["a1", "b1", "c1"], ["a2", "b2", "c2"], ["a3", "b3", "c3"]]);
}

#[test]
fn delete_or_backspace_with_the_table_and_the_paragraph_after_selected_removes_the_table() {
    for key in ["text.delete", "text.backspace"] {
        // From the first cell to the end of the document: Word's rule widens it to whole rows.
        let mut s = table_between(0, 0);
        run(&mut s, "caret.docEnd", json!({"extend": true}));
        run(&mut s, key, json!({}));
        assert_eq!(tables(&s), 0, "{key}: {:?}", table_cells(&s));
        assert_eq!(texts(&s), ["before", ""], "{key}");
    }
}

#[test]
fn delete_or_backspace_with_the_paragraph_before_and_the_table_selected_removes_the_table() {
    for key in ["text.delete", "text.backspace"] {
        // From the start of "before" down into the last row: the rows are taken whole.
        let mut s = table_between(0, 0);
        run(&mut s, "caret.docStart", json!({}));
        for _ in 0..3 {
            run(&mut s, "caret.down", json!({"extend": true}));
        }
        assert_eq!(s.sel.focus.path.cell().map(|(_, r, _)| r), Some(2), "{key}: the selection reaches the last row");
        run(&mut s, key, json!({}));
        assert_eq!(tables(&s), 0, "{key}: {:?}", table_cells(&s));
        assert_eq!(texts(&s), ["after"], "{key}");
        assert_eq!(s.sel.focus, Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(0), off: 0 }, "{key}");
    }
}

#[test]
fn backspace_deletes_selected_rows_and_delete_clears_them() {
    let mut s = table_between(1, 0);
    run(&mut s, "table.selectRow", json!({}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(table_cells(&s), [["a1", "b1", "c1"], ["a3", "b3", "c3"]]);

    let mut s = table_between(1, 0);
    run(&mut s, "table.selectRow", json!({}));
    run(&mut s, "text.delete", json!({}));
    assert_eq!(table_cells(&s), [["a1", "b1", "c1"], ["", "", ""], ["a3", "b3", "c3"]]);
}

#[test]
fn backspace_deletes_selected_columns_and_delete_clears_them() {
    let mut s = table_between(0, 1);
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(table_cells(&s), [["a1", "c1"], ["a2", "c2"], ["a3", "c3"]]);

    let mut s = table_between(0, 1);
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "text.delete", json!({}));
    assert_eq!(table_cells(&s), [["a1", "", "c1"], ["a2", "", "c2"], ["a3", "", "c3"]]);
}

/// The first top-level table's cells, row by row, one entry per block: a paragraph's text, or
/// `<table>` for a nested table.
fn cell_blocks(s: &Session) -> Vec<Vec<Vec<String>>> {
    let block = |b: &std::sync::Arc<doc4me_doc::Block>| b.as_para().map_or_else(|| "<table>".to_string(), |p| p.plain_text());
    s.doc
        .body
        .iter()
        .find_map(|b| b.as_table())
        .map(|t| t.rows.iter().map(|r| r.cells.iter().map(|c| c.blocks.iter().map(block).collect()).collect()).collect())
        .unwrap_or_default()
}

#[test]
fn delete_on_whole_cells_leaves_one_empty_paragraph_in_each() {
    // a1 starts with a nested table and holds three paragraphs (centred, centred, right-aligned),
    // b2 holds a nested table after its text.
    let setup = || {
        let mut s = table_between(0, 0);
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 0, 0, 0], "off": 2}}));
        run(&mut s, "para.alignCenter", json!({}));
        typ(&mut s, "\nX\nY");
        run(&mut s, "para.alignRight", json!({}));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 2}}));
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 2}));
        typ(&mut s, "n");
        let b2 = |s: &Session| s.doc.body.get(1).and_then(|b| b.as_table()).map(|t| t.rows[1].cells[1].blocks.clone()).unwrap_or_default();
        let nested = b2(&s).iter().find(|b| b.as_table().is_some()).map(|b| (**b).clone()).expect("setup: a table nested in b2");
        s.doc.insert_block(StoryRef::Body, &doc4me_doc::Path(vec![1, 0, 0, 0]), nested).unwrap();
        s
    };
    let all: Vec<(usize, usize)> = (0..3).flat_map(|r| (0..3).map(move |c| (r, c))).collect();
    let cases: [(&str, (usize, usize), &str, Vec<(usize, usize)>); 5] = [
        ("table.selectRow", (0, 0), "text.delete", vec![(0, 0), (0, 1), (0, 2)]),
        ("table.selectColumn", (0, 0), "text.delete", vec![(0, 0), (1, 0), (2, 0)]),
        ("table.selectRow", (1, 1), "text.delete", vec![(1, 0), (1, 1), (1, 2)]),
        ("table.selectTable", (0, 0), "text.delete", all),
        // One cell of several: Backspace clears it too.
        ("table.selectCell", (0, 0), "text.backspace", vec![(0, 0)]),
    ];
    for (select, (r, c), key, cleared) in cases {
        let mut s = setup();
        let before = cell_blocks(&s);
        assert_eq!(before[0][0], ["<table>", "a1", "X", "Y"], "setup");
        assert!(before[1][1].len() > 2 && before[1][1].contains(&"<table>".to_string()), "setup: {:?}", before[1][1]);
        // a1's first paragraph is after the nested table.
        let first = usize::from((r, c) == (0, 0));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, r, c, first], "off": 0}}));
        run(&mut s, select, json!({}));
        run(&mut s, key, json!({}));
        let mut want = before.clone();
        for &(r, c) in &cleared {
            want[r][c] = vec![String::new()];
        }
        assert_eq!(cell_blocks(&s), want, "{select} {key}");
        // The paragraph left keeps the cell's last paragraph's formatting (its mark ends the cell).
        if cleared.contains(&(0, 0)) {
            let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path(vec![1, 0, 0, 0])).map(|p| p.props.align);
            assert_eq!(p, Some(Some(doc4me_doc::props::Align::Right)), "{select} {key}");
        }
        assert!(s.sel.is_collapsed(), "{select} {key}");
        assert_eq!(s.sel.focus.path.cell().map(|(_, r, c)| (r, c)), cleared.first().copied(), "{select} {key}");
        // One undo brings everything back.
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(cell_blocks(&s), before, "{select} {key}: undo");
    }
}

#[test]
fn backspace_on_a_selected_nested_table_removes_only_it() {
    let mut s = table_between(1, 1);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 2}}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    typ(&mut s, "x");
    let cell_blocks = |s: &Session| {
        s.doc
            .body
            .iter()
            .find_map(|b| b.as_table())
            .and_then(|t| t.rows.get(1)?.cells.get(1))
            .map(|c| c.blocks.iter().filter(|b| b.as_table().is_some()).count())
    };
    assert_eq!(cell_blocks(&s), Some(1), "setup: a table nested in b2");
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(cell_blocks(&s), Some(0), "the nested table stays");
    assert_eq!(tables(&s), 1, "the outer table goes too");
    // The caret is in the cell's paragraph after where the nested table was.
    assert_eq!(s.sel.focus.path.cell().map(|(t, r, c)| (t.0, r, c)), Some((vec![1], 1, 1)));
    assert!(s.doc.para_at(&s.sel.focus).is_some());
}

#[test]
fn backspace_on_a_selected_table_that_is_the_only_block_leaves_an_empty_paragraph() {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    typ(&mut s, "x");
    s.doc.body.retain(|b| b.as_table().is_some());
    assert_eq!(s.doc.body.len(), 1, "setup: the table is the only block");
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(tables(&s), 0);
    assert_eq!(texts(&s), [""]);
    assert!(s.doc.para_at(&s.sel.focus).is_some(), "the caret is in a paragraph: {:?}", s.sel.focus);
}

// Spelling as you type: the word being typed gets no red squiggle until the caret leaves
// it; F7 and the Spelling pane still report it. See docs/typing-parity.md. Paragraphs start with
// a correct word so AutoCorrect's sentence capital doesn't change the misspelled one.

/// The words body paragraph `i` has a spelling squiggle under, in order.
fn squiggles(s: &mut Session, i: usize) -> Vec<String> {
    let path = doc4me_doc::Path::top(i);
    let text = s.doc.para(StoryRef::Body, &path).map(|p| p.text.clone()).unwrap_or_default();
    let l = s.layout();
    l.pages
        .iter()
        .flat_map(|pg| pg.items.iter())
        .filter_map(|it| match it {
            doc4me_layout::Placed::Lines { para, path: p, l0: 0, .. } if *p == path => {
                Some(para.issues.iter().filter(|i| !i.2).filter_map(|i| text.get(i.0..i.1).map(str::to_string)).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// The misspelled words `review.issues` (the Spelling pane) reports, in order.
fn reported(s: &mut Session) -> Vec<String> {
    let issues = s.run("review.issues", &json!({})).unwrap();
    issues.as_array().unwrap().iter().filter(|i| i["kind"] == "spelling").map(|i| i["text"].as_str().unwrap().to_string()).collect()
}

#[test]
fn the_word_being_typed_is_not_marked_until_it_ends() {
    let mut s = typed("The helo");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new(), "no squiggle while the word is typed");
    // F7 and the Spelling pane still see it.
    assert_eq!(reported(&mut s), ["helo"]);
    let next = s.run("review.spelling", &json!({})).unwrap();
    assert_eq!(next["text"], "helo");
    // A space ends the word.
    let mut s = typed("The helo ");
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
    typ(&mut s, "wrld");
    assert_eq!(squiggles(&mut s, 0), ["helo"], "the next word is being typed");
    assert_eq!(reported(&mut s), ["helo", "wrld"]);
    // So does punctuation.
    typ(&mut s, ".");
    assert_eq!(squiggles(&mut s, 0), ["helo", "wrld"]);
    // Enter and Tab too.
    let mut s = typed("The helo\n");
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
    let mut s = typed("The helo\t");
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
}

#[test]
fn a_click_elsewhere_marks_the_typed_word_and_a_click_back_keeps_the_mark() {
    let mut s = typed("Fine\nThe helo");
    assert_eq!(squiggles(&mut s, 1), Vec::<String>::new());
    // The canvas sets the caret directly on a click.
    s.sel = crate::Selection::caret(Pos::body(0, 2));
    assert_eq!(squiggles(&mut s, 1), ["helo"]);
    s.sel = crate::Selection::caret(Pos::body(1, 8));
    assert_eq!(squiggles(&mut s, 1), ["helo"], "an existing misspelled word keeps its squiggle");
    // Typing into it makes it the word being typed again.
    typ(&mut s, "o");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Fine\nThe heloo");
    assert_eq!(squiggles(&mut s, 1), Vec::<String>::new());
    typ(&mut s, " ");
    assert_eq!(squiggles(&mut s, 1), ["heloo"]);
}

#[test]
fn backspace_into_a_finished_word_edits_it_again() {
    let mut s = typed("The helo ");
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
    typ(&mut s, "\u{8}");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    typ(&mut s, "\u{8}\u{8}llo ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The hello ");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
}

#[test]
fn autocorrect_and_inserted_text_are_marked_as_usual() {
    // AutoCorrect fixes the word as the space ends it: nothing to mark.
    let mut s = typed("I typed teh ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "I typed the ");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    // Text inserted whole (a paste, an agent): only the word the caret ends in is being typed.
    let mut s = typed("");
    run(&mut s, "text.insert", json!({"text": "The helo wrld"}));
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
    // Undo moves the caret: whatever is left is marked, as the Spelling pane reports it.
    let mut s = typed("The helo");
    run(&mut s, "caret.left", json!({}));
    typ(&mut s, "x");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The helxo");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The helo");
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
    assert_eq!(reported(&mut s), ["helo"]);
}

#[test]
fn apostrophes_and_hyphens_stay_part_of_the_word_being_typed() {
    // Smart quotes turn the apostrophe into ’, which the spelling check keeps in the word.
    let mut s = typed("It doesn'");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "It doesn’");
    assert_eq!(reported(&mut s), ["doesn"], "the stem alone is a misspelling");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    let mut s = typed("It doesn't ");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    // A hyphen joins the parts of a compound being typed.
    let mut s = typed("The nonn-");
    assert_eq!(reported(&mut s), ["nonn"]);
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    typ(&mut s, "exist");
    assert_eq!(squiggles(&mut s, 0), Vec::<String>::new());
    typ(&mut s, " ");
    assert!(!squiggles(&mut s, 0).is_empty());
    assert_eq!(squiggles(&mut s, 0), reported(&mut s));
    // A hyphen after a space starts no word.
    let mut s = typed("The helo -");
    assert_eq!(squiggles(&mut s, 0), ["helo"]);
}

#[test]
fn typing_over_backward_selection_keeps_its_font() {
    // As in Word, text typed over a selection takes the first selected character's formatting,
    // whichever way the selection was made.
    for (anchor, focus) in [(6, 11), (11, 6)] {
        let mut s = s();
        typ(&mut s, "Hello world");
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}}));
        run(&mut s, "format.font", json!({"name": "Courier New"}));
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": anchor}, "focus": {"block": 0, "off": focus}}));
        typ(&mut s, "X");
        let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
        assert_eq!(p.text, "Hello X", "anchor={anchor} focus={focus}");
        assert_eq!(p.props_of_char(6).font.as_deref(), Some("Courier New"), "anchor={anchor} focus={focus}");
        assert_eq!(p.props_of_char(0).font, None, "anchor={anchor} focus={focus}");
    }
}

#[test]
fn tab_with_a_whole_paragraph_selected_indents_it() {
    let mut s = typed("Hello world");
    run(&mut s, "select.paragraph", json!({}));
    run(&mut s, "text.tab", json!({}));
    assert_eq!(paras(&s), vec![para("Hello world", None)]);
    assert_eq!(indents(&s).0, Some(36.0));
}

/// Tab with a whole paragraph selected indents it as one Undo step: the selection stays while
/// the indent is applied, and Undo restores both the indentation and that same selection. A
/// partial selection still types a tab character (the test above), and Tab in a table cell still
/// navigates (the table tests above).
#[test]
fn tab_with_a_whole_paragraph_selected_undoes_indent_and_selection_together() {
    let mut s = typed("Hello world");
    run(&mut s, "select.paragraph", json!({}));
    let selected = s.sel.clone();
    let depth = s.undo_depth();
    run(&mut s, "text.tab", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello world", "Tab indents, it types no tab");
    assert_eq!(s.sel, selected, "the whole paragraph stays selected");
    assert_eq!(indents(&s), (Some(36.0), None));
    assert_eq!(s.undo_depth(), depth + 1, "one paragraph, one Undo step");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(indents(&s), (None, None), "Undo takes the indent back");
    assert_eq!(s.sel, selected, "and restores the selection the indent was applied to");
    assert_eq!(paras(&s), vec![para("Hello world", None)]);
}

#[test]
fn backspace_after_a_floating_shape_anchor_joins_paragraphs_and_keeps_the_shape() {
    let mut s = typed("Line one\nLine two");
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 0}}));
    run(&mut s, "insert.textBox", json!({"text": "Box"}));
    let (a, f) = (Pos::body(1, 0), Pos::body(1, 3));
    run(&mut s, "select.range", json!({"anchor": a, "focus": f}));
    run(&mut s, "arrange.wrap", json!({"wrap": "inFrontOfText"}));
    let objects = |s: &Session| s.doc.para_at(&Pos::body(1, 0)).map(|p| p.object_offsets().len());
    assert_eq!(objects(&s), Some(1));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 3}}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(s.doc.body.iter().filter(|b| b.as_para().is_some()).count(), 1);
    assert_eq!(objects(&s), None);
    assert_eq!(
        s.doc.para_at(&Pos::body(0, 0)).map(|p| (p.text.replace('\u{FFFC}', ""), p.object_offsets().len())),
        Some(("Line oneLine two".to_string(), 1))
    );
}

#[test]
fn backspace_after_marker_and_floating_anchors_still_joins_paragraphs() {
    let mut s = typed("Line one\nLine two");
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 0}}));
    run(&mut s, "insert.textBox", json!({"text": "Box"}));
    let (a, f) = (Pos::body(1, 0), Pos::body(1, 3));
    run(&mut s, "select.range", json!({"anchor": a, "focus": f}));
    run(&mut s, "arrange.wrap", json!({"wrap": "inFrontOfText"}));
    s.doc.insert_object(&Pos::body(1, 0), doc4me_doc::InlineObject::BookmarkStart { name: "anchor".into() }, &Default::default()).unwrap();
    s.doc.insert_object(&Pos::body(1, 0), doc4me_doc::InlineObject::CommentStart { id: 1 }, &Default::default()).unwrap();
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 9}}));
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(s.doc.body.iter().filter(|b| b.as_para().is_some()).count(), 1);
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).map(|p| p.text.replace('\u{FFFC}', "")), Some("Line oneLine two".to_string()));
}

#[test]
fn backspace_cannot_join_into_locked_content_control() {
    let mut s = typed("Above\nInside");
    run(&mut s, "select.range", json!({"anchor": {"story": "body", "path": [1], "off": 0}, "focus": {"story": "body", "path": [1], "off": 6}}));
    run(&mut s, "developer.richText", json!({"tag": "locked"}));
    run(&mut s, "developer.properties", json!({"control": "locked", "lockEdit": true}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 0}}));
    let before = s.doc.clone();
    assert!(s.run("text.backspace", &json!({})).is_err());
    assert_eq!(s.doc, before);
}

/// Type into a new equation one key at a time, as the keyboard does inside an equation; returns
/// its linear and LaTeX forms.
fn typed_equation(keys: &str, latex_input: bool) -> (String, String) {
    let mut s = s();
    run(&mut s, "insert.equation", json!({}));
    if latex_input {
        run(&mut s, "equation.inputFormat", json!({"format": "latex"}));
    }
    for c in keys.chars() {
        run(&mut s, "equation.type", json!({"text": c.to_string()}));
    }
    let got = s.run("equation.get", &json!({})).unwrap();
    (got["linear"].as_str().unwrap_or_default().to_string(), got["latex"].as_str().unwrap_or_default().to_string())
}

/// #4255: a `\name` becomes its symbol as soon as a character that can't continue it follows, as
/// in Word; a letter or digit keeps it open. Left as `\sqrt` it stayed literal text inside the
/// fraction, and the backslash stopped the next build-up altogether. A space that finishes a name
/// only replaces it, so the radicand is typed after `√` instead of next to an empty radical.
#[test]
fn equation_names_finish_where_a_name_cannot_continue() {
    // The report's equations: the fraction holds a radical, not the text `\sqrt(13)`.
    for (keys, linear, latex) in
        [("a=64\\sqrt(13)/13 ", "a=(64√13)/13", "a=\\frac{64\\sqrt{13}}{13}"), ("b=16\\sqrt(13)/13 ", "b=(16√13)/13", "b=\\frac{16\\sqrt{13}}{13}")]
    {
        assert_eq!(typed_equation(keys, false), (linear.to_string(), latex.to_string()), "{keys}");
    }
    // `\sqrt` then Space: √ to type after, not an empty radical with the radicand beside it.
    for keys in ["\\sqrt x ", "\\sqrt (x) "] {
        assert_eq!(typed_equation(keys, false), ("√x".to_string(), "\\sqrt{x}".to_string()), "{keys}");
    }
    assert_eq!(typed_equation("\\alpha+\\beta ", false).0, "α+β");
    assert_eq!(typed_equation("\\alpha+", false).0, "α+");
    assert_eq!(typed_equation("\\alpha ", false).0, "α");
    // A name that is the start of a longer one waits for the next character: `\in` then `t` is
    // `\int`, and `\in` then `fty` is `\infty`.
    for (keys, linear) in [("\\in ", "∈"), ("\\in+", "∈+"), ("\\int ", "∫"), ("\\int+", "∫+"), ("\\infty ", "∞"), ("\\le+\\leq ", "≤+≤")]
    {
        assert_eq!(typed_equation(keys, false).0, linear, "{keys}");
    }
    // A name that isn't in the list stays as typed.
    assert_eq!(typed_equation("\\alp+", false).0, "\\alp+");
    // The backslash of the next name finishes the one before.
    assert_eq!(typed_equation("\\alpha\\beta ", false).0, "αβ");
    // A name followed by a letter or digit is still being typed.
    assert_eq!(typed_equation("\\alphax", false).0, "\\alphax");
    assert_eq!(typed_equation("\\alpha1", false).0, "\\alpha1");
    // LaTeX input keeps its control words for its own parser.
    assert_eq!(typed_equation("\\sqrt{2} ", true).0, "√2");
}

// #3693 is an additional editing shortcut, not a claim of Word's default key behaviour.

// English spelling from SCOWL 2026 (CP2): each English reads its own SCOWL dictionary, with
// `en-variants.txt` deciding the other dialect's spellings. Typed text, as a person types it.

/// Where the first paragraph's list label starts (points from the page's text edge), and where its text starts.
fn label_and_text_x(s: &mut Session) -> (f32, f32) {
    let l = s.layout();
    l.pages
        .iter()
        .flat_map(|p| &p.items)
        .find_map(|i| {
            if let doc4me_layout::Placed::Lines { para, l0: 0, .. } = i {
                // The text starts where the first cluster is placed, after the label's suffix or tab stop.
                para.label.as_ref().and_then(|lb| para.lines.first().and_then(|line| line.xs.first().map(|&x| (lb.x, x))))
            } else {
                None
            }
        })
        .expect("a list label")
}

/// #4287: changing a list item's level (Change List Level, Tab, Shift+Tab, Promote, Demote) puts it
/// at the new level's indent, also when it carried a direct indent (a ruler drag, a pasted block, a
/// Word file's `w:ind`).
#[test]
fn changing_a_list_level_drops_a_direct_indent() {
    // The reference: a fresh list item moved to level 2 with no direct indent in the way.
    let fresh = |command: &str, params: serde_json::Value| {
        let mut s = s();
        typ(&mut s, "Item");
        run(&mut s, "para.numbering", json!({"kind": "upperLetter"}));
        run(&mut s, command, params);
        label_and_text_x(&mut s)
    };
    let dragged = |command: &str, params: serde_json::Value| {
        let mut s = s();
        typ(&mut s, "Item");
        run(&mut s, "para.numbering", json!({"kind": "upperLetter"}));
        // The ruler's left-indent marker dragged to a custom place.
        run(&mut s, "para.indents", json!({"left": 120.0, "firstLine": -6.0}));
        run(&mut s, command, params);
        label_and_text_x(&mut s)
    };
    for (command, params) in [("para.listLevel", json!({"level": 1})), ("para.indent", json!({})), ("para.demote", json!({}))] {
        assert_eq!(dragged(command, params.clone()), fresh(command, params), "{command}");
    }
    // Tab at the start of the item takes it down a level the same way.
    let tabbed = |drag: bool| {
        let mut s = s();
        typ(&mut s, "Item");
        run(&mut s, "para.numbering", json!({"kind": "upperLetter"}));
        if drag {
            run(&mut s, "para.indents", json!({"left": 120.0, "firstLine": -6.0}));
        }
        run(&mut s, "caret.home", json!({}));
        run(&mut s, "text.tab", json!({}));
        label_and_text_x(&mut s)
    };
    assert_eq!(tabbed(true), tabbed(false), "text.tab");
    // Shift+Tab takes it back up.
    let backtabbed = |drag: bool| {
        let mut s = s();
        typ(&mut s, "Item");
        run(&mut s, "para.numbering", json!({"kind": "upperLetter"}));
        run(&mut s, "para.listLevel", json!({"level": 1}));
        if drag {
            run(&mut s, "para.indents", json!({"left": 200.0, "firstLine": -30.0}));
        }
        run(&mut s, "text.backTab", json!({}));
        label_and_text_x(&mut s)
    };
    assert_eq!(backtabbed(true), backtabbed(false), "text.backTab");
    // Back out (Shift+Tab, Promote, #8905) from level 2 to 1 as well.
    let back = |command: &str, drag: bool| {
        let mut s = s();
        typ(&mut s, "Item");
        run(&mut s, "para.numbering", json!({"kind": "upperLetter"}));
        run(&mut s, "para.listLevel", json!({"level": 1}));
        if drag {
            run(&mut s, "para.indents", json!({"left": 200.0, "firstLine": -30.0}));
        }
        run(&mut s, command, json!({}));
        label_and_text_x(&mut s)
    };
    for command in ["para.outdent", "para.promote"] {
        assert_eq!(back(command, true), back(command, false), "{command}");
    }
    // A ruler drag with no level change sticks.
    let mut s = s();
    typ(&mut s, "Item");
    run(&mut s, "para.numbering", json!({"kind": "upperLetter"}));
    let before = label_and_text_x(&mut s);
    run(&mut s, "para.indents", json!({"left": 120.0, "firstLine": -6.0}));
    assert_ne!(label_and_text_x(&mut s), before, "the drag moves the item");
}

/// #6074, Word for Windows (build 16.0.20527): `a^b^c` + Space typed key by key, as the canvas
/// sends each key to `equation.type` while an equation is edited, builds a^(b^c).
#[test]
fn stacked_scripts_typed_key_by_key_nest_to_the_right() {
    use doc4me_doc::InlineObject;
    use doc4me_doc::math::{MNode, ScriptKind, parse_linear};
    let mut s = s();
    run(&mut s, "insert.equation", json!({}));
    for c in "a^b^c ".chars() {
        run(&mut s, "equation.type", json!({"text": c.to_string()}));
    }
    let at = s.math.as_ref().expect("still editing the equation").at.clone();
    let nodes = match s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) {
        Some(InlineObject::Equation { math, linear, .. }) => {
            if math.nodes.is_empty() && !math.linear {
                parse_linear(linear)
            } else {
                math.nodes.clone()
            }
        }
        other => panic!("no equation at the caret: {other:?}"),
    };
    let [MNode::Script { kind: ScriptKind::Sup, base, sup, .. }] = &nodes[..] else { panic!("{nodes:#?}") };
    assert!(matches!(base.as_slice(), [MNode::Run(r)] if r.text == "a"), "{nodes:#?}");
    assert!(
        matches!(sup.as_slice(), [MNode::Script { kind: ScriptKind::Sup, base, sup, .. }]
            if matches!(base.as_slice(), [MNode::Run(r)] if r.text == "b") && matches!(sup.as_slice(), [MNode::Run(r)] if r.text == "c")),
        "{nodes:#?}"
    );
}

#[test]
fn setting_caret_to_same_position_preserves_pending_formatting() {
    let mut s = typed("Hello ");
    run(&mut s, "format.font", json!({"name": "JetBrains Mono"}));
    run(&mut s, "format.size", json!({"size": 18.0}));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("JetBrains Mono"));
    assert_eq!(s.pending.as_ref().and_then(|p| p.size), Some(18.0));

    // Setting the caret to the exact same position (e.g. clicking the sheet at the caret)
    // must not drop pending formatting.
    let pos = s.sel.focus.clone();
    run(&mut s, "caret.set", json!({"pos": pos}));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("JetBrains Mono"));
    assert_eq!(s.pending.as_ref().and_then(|p| p.size), Some(18.0));

    // Extending to the same focus (no-op shift extend) preserves pending formatting.
    run(&mut s, "caret.set", json!({"pos": pos, "extend": true}));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("JetBrains Mono"));
    assert_eq!(s.pending.as_ref().and_then(|p| p.size), Some(18.0));

    // Subsequent typing takes the pending font and size across the whole inserted run.
    typ(&mut s, "world");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    for off in 6..11 {
        assert_eq!(p.props_of_char(off).font.as_deref(), Some("JetBrains Mono"), "char at {off} font");
        assert_eq!(p.props_of_char(off).size, Some(18.0), "char at {off} size");
    }

    // Moving the caret away drops pending formatting.
    run(&mut s, "format.font", json!({"name": "Georgia"}));
    run(&mut s, "format.size", json!({"size": 24.0}));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("Georgia"));
    assert_eq!(s.pending.as_ref().and_then(|p| p.size), Some(24.0));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    assert!(s.pending.is_none());

    // Collapsing a non-empty selection to its focus drops pending formatting.
    run(&mut s, "format.font", json!({"name": "Georgia"}));
    assert!(s.pending.is_some());
    s.sel = crate::Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 5) };
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 5)}));
    assert!(s.pending.is_none());

    // No-op navigation at a document boundary (e.g. left arrow at doc start) preserves pending formatting.
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    run(&mut s, "format.font", json!({"name": "Courier New"}));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("Courier New"));
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("Courier New"));
    run(&mut s, "caret.left", json!({"extend": true}));
    assert_eq!(s.sel.focus, Pos::body(0, 0));
    assert_eq!(s.pending.as_ref().and_then(|p| p.font.as_deref()), Some("Courier New"));
}

/// #8986: Up/Down step along vertical lines and Left/Right cross stacked lines (preserving
/// goal distance, collapsing or extending selections, and falling back along the line when
/// there is no adjacent line in the flow) for both `tbRl` (`"down"`) and `btLr` (`"up"`).
#[test]
fn arrow_keys_navigate_vertical_text() {
    use doc4me_doc::Path;

    let set = |s: &mut Session, anchor: Pos, focus: Pos| {
        s.sel = crate::Selection { anchor, focus };
        s.goal_x = None;
    };

    // 1. Top-to-bottom (`tbRl`): Down advances, Up retreats; Left goes to next line, Right to previous.
    let mut doc = typed("abcd\nx\nabcd");
    run(&mut doc, "layout.textDirection", json!({"value": "down"}));
    set(&mut doc, Pos::body(0, 1), Pos::body(0, 1));
    run(&mut doc, "caret.down", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(0, 2), "tbRl Down advances along the line");
    run(&mut doc, "caret.up", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(0, 1), "tbRl Up moves back along the line");

    set(&mut doc, Pos::body(0, 3), Pos::body(0, 3));
    run(&mut doc, "caret.left", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(1, 1), "tbRl Left steps to the shorter next line");
    run(&mut doc, "caret.left", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(2, 3), "tbRl Left keeps goal distance across the short middle line");
    run(&mut doc, "caret.right", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(1, 1), "tbRl Right steps to the previous line");
    run(&mut doc, "caret.right", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(0, 3), "tbRl Right returns to offset 3 with preserved goal distance");

    set(&mut doc, Pos::body(0, 1), Pos::body(2, 2));
    run(&mut doc, "caret.left", json!({}));
    assert!(doc.sel.is_collapsed() && doc.sel.focus == Pos::body(2, 2), "tbRl Left collapses selection to end");
    set(&mut doc, Pos::body(0, 1), Pos::body(2, 2));
    run(&mut doc, "caret.right", json!({}));
    assert!(doc.sel.is_collapsed() && doc.sel.focus == Pos::body(0, 1), "tbRl Right collapses selection to start");

    set(&mut doc, Pos::body(1, 1), Pos::body(1, 1));
    run(&mut doc, "caret.left", json!({"extend": true}));
    assert_eq!((&doc.sel.anchor, &doc.sel.focus), (&Pos::body(1, 1), &Pos::body(2, 1)), "extend=true keeps anchor across lines");

    // 2. Bottom-to-top (`btLr`): Up advances, Down retreats; Right goes to next line, Left to previous.
    run(&mut doc, "layout.textDirection", json!({"value": "up"}));
    set(&mut doc, Pos::body(0, 1), Pos::body(0, 1));
    run(&mut doc, "caret.up", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(0, 2), "btLr Up advances along the line");
    run(&mut doc, "caret.down", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(0, 1), "btLr Down moves back along the line");

    set(&mut doc, Pos::body(0, 3), Pos::body(0, 3));
    run(&mut doc, "caret.right", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(1, 1), "btLr Right steps to the shorter next line");
    run(&mut doc, "caret.right", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(2, 3), "btLr Right keeps goal distance across the short middle line");
    run(&mut doc, "caret.left", json!({}));
    assert_eq!(doc.sel.focus, Pos::body(1, 1), "btLr Left steps to the previous line");

    set(&mut doc, Pos::body(0, 1), Pos::body(2, 2));
    run(&mut doc, "caret.left", json!({}));
    assert!(doc.sel.is_collapsed() && doc.sel.focus == Pos::body(0, 1), "btLr Left collapses selection to start");
    set(&mut doc, Pos::body(0, 1), Pos::body(2, 2));
    run(&mut doc, "caret.right", json!({}));
    assert!(doc.sel.is_collapsed() && doc.sel.focus == Pos::body(2, 2), "btLr Right collapses selection to end");

    // 3. Single-line vertical table cell fallback: Left/Right stay inside the cell and step along its text.
    let mut tbl = s();
    run(&mut tbl, "insert.table", json!({"rows": 1, "cols": 2}));
    run(&mut tbl, "text.insert", json!({"text": "abc"}));
    run(&mut tbl, "table.textDirection", json!({"value": "down"}));
    let cell0 = |off| Pos { story: StoryRef::Body, path: Path(vec![0, 0, 0, 0]), off };
    set(&mut tbl, cell0(2), cell0(2));
    run(&mut tbl, "caret.left", json!({}));
    assert_eq!(tbl.sel.focus, cell0(1), "single-line vertical cell Left falls back backwards along text");
    run(&mut tbl, "caret.right", json!({}));
    assert_eq!(tbl.sel.focus, cell0(2), "single-line vertical cell Right falls back forwards along text");
}

#[test]
fn pasting_words_right_after_punctuation_adds_the_missing_space() {
    // Issue #6931: "word3." + paste "word4" gave "word3.word4".
    let after = |before: &str, id: &str, v: serde_json::Value| {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": before, "raw": true}));
        run(&mut s, id, v);
        s.doc.plain_text(StoryRef::Body)
    };
    for (id, v) in [
        ("edit.paste", json!({"text": "word4"})),
        ("edit.paste", json!({"html": "<p><b>word4</b></p>"})),
        ("edit.pasteText", json!({"text": "word4"})),
        ("edit.pasteMerge", json!({"html": "<p><i>word4</i></p>"})),
        ("edit.pasteSpecial", json!({"as": "text", "text": "word4"})),
        ("edit.pasteSpecial", json!({"as": "html", "html": "<p>word4</p>"})),
    ] {
        assert_eq!(after("word1 word2 word3.", id, v.clone()), "word1 word2 word3. word4", "{id} {v}");
    }
    // No space where one would change what the text means.
    for (before, pasted) in [
        ("word3. ", "word4"),
        ("word", "s"),
        ("3.", "14"),
        ("(", "word4"),
        ("...", "word4"),
        ("word3.", " word4"),
        ("word3,", "word4"),
        ("word3;", "word4"),
        ("word3:", "word4"),
    ] {
        assert_eq!(after(before, "edit.paste", json!({"text": pasted})), format!("{before}{pasted}"));
    }
    // Inside a word.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "a.b", "raw": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 2}}));
    run(&mut s, "edit.paste", json!({"text": "x"}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "a.xb");
}

#[test]
fn the_other_paste_commands_add_the_missing_space_too() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "alpha beta word3."}));
    for (a, b) in [(0, 5), (6, 10)] {
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": a}, "focus": {"block": 0, "off": b}}));
        run(&mut s, "edit.copy", json!({}));
    }
    let base = s.doc.plain_text(StoryRef::Body);
    let pasted = |s: &mut Session, id: &str, v: serde_json::Value| {
        run(s, "caret.docEnd", json!({}));
        run(s, id, v);
        let t = s.doc.plain_text(StoryRef::Body);
        run(s, "edit.undo", json!({}));
        t.strip_prefix(&base).map(str::to_string)
    };
    for (id, v) in [
        ("edit.pasteNestedTable", json!({"html": "<p>word4</p>"})),
        ("edit.pasteSpecial", json!({"as": "rtf", "rtf": r"{\rtf1\ansi word4}"})),
        ("edit.pasteClipboardItem", json!({"index": 0})),
    ] {
        assert!(pasted(&mut s, id, v.clone()).is_some_and(|t| t.starts_with(' ') && !t.starts_with("  ")), "{id} {v}");
    }
    // Paste All: one space before the first item only; the items follow each other as copied.
    assert_eq!(pasted(&mut s, "edit.pasteAllClipboard", json!({})).as_deref(), Some(" alphabeta"));
}

#[test]
fn a_pasted_fragment_is_judged_by_its_first_visible_character() {
    // Copied text that starts with a tracked deletion (`1`) reads from `two`: it gets the space.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "1two End."}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 1}}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 4}}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "two End. two");
}

#[test]
fn replacing_a_column_selection_with_a_word_adds_no_space() {
    // Review of #6931: Alt+drag over `com` in two lines, paste `org`.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "www.example.com\nwww.example.com"}));
    run(&mut s, "select.column", json!({"anchor": {"block": 0, "off": 12}, "focus": {"block": 1, "off": 15}}));
    assert!(s.column_segments().is_some());
    run(&mut s, "edit.paste", json!({"text": "org"}));
    let text = s.doc.plain_text(StoryRef::Body);
    assert!(text.starts_with("www.example.org"), "{text:?}");
    assert!(!text.contains(". org"), "{text:?}");
    // A block that starts with a space still gets the space.
    run(&mut s, "document.setText", json!({"text": "Hello. x\nHello. y"}));
    run(&mut s, "select.column", json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 1, "off": 8}}));
    run(&mut s, "edit.paste", json!({"text": "word"}));
    assert!(s.doc.plain_text(StoryRef::Body).starts_with("Hello. word"));
}

#[test]
fn a_deleted_paragraph_mark_is_read_through_when_spacing_a_paste() {
    // `One.` + deleted break + `X`: accepted it reads `One.X`, so the caret is inside a word.
    let build = |deleted: bool| {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": "One.\nX"}));
        if deleted {
            run(&mut s, "review.trackChanges", json!({"value": true}));
            run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 4}, "focus": {"block": 1, "off": 0}}));
            run(&mut s, "text.delete", json!({}));
        }
        run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 4}}));
        s
    };
    let mut t = build(true);
    assert!(t.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().mark.del.is_some());
    run(&mut t, "edit.paste", json!({"text": "two"}));
    run(&mut t, "review.acceptAll", json!({}));
    assert_eq!(t.doc.plain_text(StoryRef::Body), "One.twoX");
    // A surviving mark stops the read: the space is added.
    let mut t = build(false);
    run(&mut t, "edit.paste", json!({"text": "two"}));
    assert_eq!(t.doc.plain_text(StoryRef::Body), "One. two\nX");
}

#[test]
fn a_deleted_paragraph_mark_before_the_caret_is_read_through_when_spacing_a_paste() {
    // `One.` + deleted break + empty paragraph: the caret reads as just after `One.`.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "One.\n"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 4}, "focus": {"block": 1, "off": 0}}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 0}}));
    run(&mut s, "edit.paste", json!({"text": "two"}));
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "One. two");
}

/// A session holding `text` in one paragraph with the caret at `off`.
fn caret_in(text: &str, off: usize) -> Session {
    let mut s = s();
    typ(&mut s, text);
    s.sel = crate::Selection::caret(Pos::body(0, off));
    s
}

/// The page (from 0) the caret is on.
fn caret_page(s: &mut Session) -> Option<usize> {
    let at = s.sel.focus.clone();
    s.layout().page_of(&at)
}

/// Word for Mac (user-checked; the Windows run agrees): a page break gets a paragraph of its own, and
/// the caret goes on in the paragraph after it, on the new page, so the first Enter adds a line
/// there and not one beside the break on the page before.
#[test]
fn a_page_break_gets_a_paragraph_of_its_own() {
    let brk = doc4me_doc::para::PAGE_BREAK.to_string();
    for id in ["text.pageBreak", "insert.pageBreak"] {
        // In the middle the paragraph is split before and after the break.
        let mut s = caret_in("onetwo", 3);
        run(&mut s, id, json!({}));
        assert_eq!(texts(&s), ["one", brk.as_str(), "two"], "{id}");
        assert_eq!(s.sel.focus, Pos::body(2, 0), "{id}");
        assert_eq!(caret_page(&mut s), Some(1), "{id}");
        typ(&mut s, "\n");
        assert_eq!(texts(&s), ["one", brk.as_str(), "", "two"], "{id}");
        assert_eq!(caret_page(&mut s), Some(1), "{id}");
        // At the end an empty paragraph follows it.
        let mut s = caret_in("one", 3);
        run(&mut s, id, json!({}));
        assert_eq!(texts(&s), ["one", brk.as_str(), ""], "{id}");
        assert_eq!(caret_page(&mut s), Some(1), "{id}");
        // At the start nothing is split off before it.
        let mut s = caret_in("one", 0);
        run(&mut s, id, json!({}));
        assert_eq!(texts(&s), [brk.as_str(), "one"], "{id}");
        assert_eq!(s.sel.focus, Pos::body(1, 0), "{id}");
        assert_eq!(caret_page(&mut s), Some(1), "{id}");
        // The text after the break is its own paragraph: centring it leaves the rest.
        let mut s = caret_in("onetwo", 3);
        run(&mut s, id, json!({}));
        run(&mut s, "para.alignCenter", json!({}));
        let align = |s: &Session, i: usize| s.doc.body.get(i).and_then(|b| b.as_para()).and_then(|p| p.props.align);
        assert_eq!((align(&s, 0), align(&s, 1), align(&s, 2)), (None, None, Some(doc4me_doc::props::Align::Center)), "{id}");
    }
    // Blank Page is two breaks: the second one fills the page the first one starts.
    let mut s = caret_in("one", 3);
    run(&mut s, "insert.blankPage", json!({}));
    assert_eq!(texts(&s), ["one", brk.as_str(), brk.as_str(), ""]);
    assert_eq!(caret_page(&mut s), Some(2));
    // One undo takes the break back, whole.
    let mut s = caret_in("onetwo", 3);
    run(&mut s, "text.pageBreak", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(texts(&s), ["onetwo"]);
}

/// A break in a table cell starts no page, and a one-line control refuses a paragraph mark: the
/// break stays inside the paragraph. A selection over the control's edge counts from its start,
/// whichever way it was made.
#[test]
fn a_page_break_stays_in_a_table_cell_and_a_one_line_control() {
    let brk = doc4me_doc::para::PAGE_BREAK;
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    typ(&mut s, "a");
    run(&mut s, "text.pageBreak", json!({}));
    assert_eq!(s.doc.para_at(&s.sel.focus).map(|p| p.text.clone()), Some(format!("a{brk}")));
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "developer.plainText", json!({}));
    typ(&mut s, "a");
    run(&mut s, "text.pageBreak", json!({}));
    let obj = doc4me_doc::para::OBJ;
    assert_eq!(texts(&s), [format!("{obj}a{brk}{obj}")]);
    let w = obj.len_utf8();
    let (inside, after) = (1 + w + 1, 1 + 2 * w + 2);
    for (a, b, expect) in [(0, inside, vec![brk.to_string(), format!("{obj}b{obj}y")]), (inside, after, vec![format!("x{obj}a{brk}{obj}y")])] {
        for (anchor, focus) in [(a, b), (b, a)] {
            let mut s = Session::new(doc4me_doc::Document::new());
            typ(&mut s, "x");
            run(&mut s, "developer.plainText", json!({}));
            typ(&mut s, "ab");
            run(&mut s, "caret.docEnd", json!({}));
            typ(&mut s, "y");
            s.sel = crate::Selection { anchor: Pos::body(0, anchor), focus: Pos::body(0, focus) };
            run(&mut s, "text.pageBreak", json!({}));
            assert_eq!(texts(&s), expect, "{anchor}..{focus}");
        }
    }
}

/// A selection is replaced by the break from its start: selecting a paragraph's first word leaves
/// nothing to split off before the break, and a reversed selection acts the same.
#[test]
fn a_page_break_over_a_selection_goes_where_the_selection_starts() {
    let brk = doc4me_doc::para::PAGE_BREAK.to_string();
    for (anchor, focus) in [(0, 3), (3, 0)] {
        let mut s = caret_in("one two", 0);
        s.sel = crate::Selection { anchor: Pos::body(0, anchor), focus: Pos::body(0, focus) };
        run(&mut s, "text.pageBreak", json!({}));
        assert_eq!(texts(&s), [brk.as_str(), " two"], "{anchor}..{focus}");
        assert_eq!(s.sel.focus, Pos::body(1, 0), "{anchor}..{focus}");
    }
    for (anchor, focus) in [(4, 7), (7, 4)] {
        let mut s = caret_in("one two", 0);
        s.sel = crate::Selection { anchor: Pos::body(0, anchor), focus: Pos::body(0, focus) };
        run(&mut s, "text.pageBreak", json!({}));
        assert_eq!(texts(&s), ["one ", brk.as_str(), ""], "{anchor}..{focus}");
    }
}

/// Layout › Breaks › Page is the same break as Ctrl+Enter.
#[test]
fn layout_break_page_gets_a_paragraph_of_its_own() {
    let brk = doc4me_doc::para::PAGE_BREAK.to_string();
    let mut s = caret_in("onetwo", 3);
    run(&mut s, "layout.break", json!({"kind": "page"}));
    assert_eq!(texts(&s), ["one", brk.as_str(), "two"]);
    assert_eq!(s.sel.focus, Pos::body(2, 0));
}

/// A break in a header (or any story but the body) stays inside its paragraph.
#[test]
fn a_page_break_in_a_header_stays_in_its_paragraph() {
    let mut s = s();
    let hid = s.doc.add_part(
        doc4me_doc::PartKind::Header,
        vec![std::sync::Arc::new(doc4me_doc::Block::Para(doc4me_doc::Paragraph::with_text("head", Default::default())))],
    );
    s.doc.last_section.headers.default = Some(hid);
    s.sel = crate::Selection::caret(Pos { story: StoryRef::Part(hid), path: doc4me_doc::Path::top(0), off: 2 });
    run(&mut s, "text.pageBreak", json!({}));
    let head = s.doc.para(StoryRef::Part(hid), &doc4me_doc::Path::top(0)).map(|p| p.text.clone());
    assert_eq!(head, Some(format!("he{}ad", doc4me_doc::para::PAGE_BREAK)));
    assert_eq!(s.doc.container(StoryRef::Part(hid), &doc4me_doc::Path::default()).map(|c| c.len()), Some(1));
}

/// Not compared with Word: the paragraphs a break splits off keep the paragraph's formatting, as
/// Enter does, so a break in a heading or a list item sits in a paragraph of that heading or list.
#[test]
fn a_page_break_in_a_heading_or_list_item_splits_it_like_enter() {
    let brk = doc4me_doc::para::PAGE_BREAK.to_string();
    let mut s = caret_in("onetwo", 3);
    run(&mut s, "para.heading1", json!({}));
    run(&mut s, "text.pageBreak", json!({}));
    assert_eq!(texts(&s), ["one", brk.as_str(), "two"]);
    let style = |s: &Session, i: usize| s.doc.body.get(i).and_then(|b| b.as_para()).and_then(|p| p.props.style.clone());
    assert!((0..3).all(|i| style(&s, i) == style(&s, 0) && style(&s, i).is_some()), "{:?}", (0..3).map(|i| style(&s, i)).collect::<Vec<_>>());
    let mut s = Session::new(doc4me_doc::Document::new());
    typ(&mut s, "1. onetwo");
    s.sel = crate::Selection::caret(Pos::body(0, 3));
    run(&mut s, "text.pageBreak", json!({}));
    assert_eq!(texts(&s), ["one", brk.as_str(), "two"]);
    assert_eq!(paras(&s).iter().map(|p| p.1.is_some()).collect::<Vec<_>>(), [true, true, true]);
}

/// Tracked, the break and the paragraph marks around it are all insertions, and one undo takes
/// the whole break back.
#[test]
fn a_tracked_page_break_is_one_undo_step() {
    let brk = doc4me_doc::para::PAGE_BREAK.to_string();
    let mut s = caret_in("onetwo", 3);
    s.doc.settings.track_changes = true;
    run(&mut s, "text.pageBreak", json!({}));
    assert_eq!(texts(&s), ["one", brk.as_str(), "two"]);
    let para = |s: &Session, i: usize| s.doc.body.get(i).and_then(|b| b.as_para()).cloned();
    assert!(para(&s, 0).is_some_and(|p| p.mark.ins.is_some()));
    assert!(para(&s, 1).is_some_and(|p| p.mark.ins.is_some() && p.props_of_char(0).ins.is_some()));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(texts(&s), ["onetwo"]);
}

#[test]
fn undo_right_after_enter_undoes_only_the_autocorrect() {
    let mut s = typed("hello\n");
    let exact = |s: &Session| paras(s).into_iter().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(exact(&s), ["Hello", ""]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(exact(&s), ["hello", ""]);
    assert_eq!(s.sel.focus, Pos::body(1, 0));
}
