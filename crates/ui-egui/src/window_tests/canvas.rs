use super::*;
use crate::WordApp;
use crate::table_border_tests::H;
use crate::table_border_tests::screen;
use crate::table_border_tests::steps;
use crate::window_rig::BuildApp as _;
use doc4me_doc::PartKind;
use doc4me_doc::Pos;
use doc4me_doc::StoryRef;
use egui::CursorIcon;
use egui::Pos2;
use serde_json::json;

/// A double-click in the body while editing a header closes the header and ends the gesture.
#[test]
fn double_clicking_body_while_editing_header_clears_drag_state() {
    use egui::{Event, PointerButton};

    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Body text")), Default::default());
    app.run("insert.header", json!({"text": "Header text"})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(app);
    for _ in 0..6 {
        h.step();
    }
    let caret = h.state_mut().session.layout().caret(&Pos::body(0, 0)).expect("body text caret");
    let at = page_to_screen(h.state_mut(), caret.page, caret.x as f32, caret.top + caret.height * 0.5).expect("body text is on screen");
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(Event::PointerMoved(at));
    for click in 0..2 {
        h.event(button(true));
        h.step();
        if click == 1 {
            assert!(h.state().canvas.dragging, "the second press starts the gesture");
            assert!(h.state().canvas.unit_drag.is_none(), "the header switch disables word dragging");
        }
        h.event(button(false));
        h.step();
        if click == 0 {
            h.step();
        }
    }
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Body, "the double-click closes the header");
    assert!(!h.state().canvas.dragging, "the press/release gesture has ended");
    assert!(h.state().canvas.column_drag.is_none(), "column drag state has ended");
    assert!(h.state().canvas.unit_drag.is_none(), "unit drag state has ended");
}

/// Notes belong to the body editing context, not the faded header/footer context.
#[test]
fn editing_notes_keeps_the_body_and_active_note_opaque() {
    use doc4me_layout::display::{Draw, page_display};
    for command in ["references.footnote", "references.endnote"] {
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Body marker.")), Default::default());
        app.run(command, json!({"text": "Note marker."})).unwrap();
        let note = app.session.sel.focus.story;
        assert!(matches!(part_kind(&app, note), Some(PartKind::Footnote | PartKind::Endnote)));
        app.run("insert.header", json!({"text": "Header marker."})).unwrap();
        let header = app.session.sel.focus.story;
        for story in [note, StoryRef::Body, header] {
            app.session.sel = doc4me_engine::Selection::caret(app.session.doc.end_of(story));
            let layout = app.session.layout();
            for dark in [false, true] {
                app.session.view.dark_mode = dark;
                let opts = page_render_options(&app, dims_body(&app, &layout));
                let draws = page_display(&app.session.doc, &layout.pages[0], &opts.display);
                for marker in ["Body", "Note", "Header"] {
                    let alphas: Vec<f32> = draws
                        .iter()
                        .filter_map(|d| match d {
                            Draw::Glyphs { text, alpha, .. } if text.contains(marker) => Some(*alpha),
                            _ => None,
                        })
                        .collect();
                    assert!(!alphas.is_empty(), "{command}: {marker} is drawn");
                    let active = if marker == "Header" { story == header } else { story != header };
                    assert!(
                        alphas.iter().all(|a| if active { *a == 1.0 } else { *a > 0.0 && *a < 1.0 }),
                        "{command}, {story:?}, dark={dark}, {marker}: {alphas:?}"
                    );
                }
            }
        }
    }
}

/// The page-turn row (position and Edit Document) sits in the bottom-right quadrant,
/// not at the bottom left.
#[test]
fn read_mode_pager_is_at_the_bottom_right() {
    use egui_kittest::kittest::Queryable;
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Hello Doc4Me")), Default::default());
    a.run("view.readMode", json!({})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
    h.run_steps(4);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    for label in ["Edit Document", "1 / 1"] {
        let r = h.get_all_by_label(label).last().unwrap().rect();
        assert!(r.center().x > screen.center().x && r.center().y > screen.center().y, "{label} at {r:?}: not bottom right");
    }
}

/// The caret's colour is worked out only when the caret is drawn: with text selected
/// there is no caret, so the page's draw list isn't built for it.
#[test]
fn caret_colour_is_not_worked_out_while_the_caret_is_hidden() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Hello Doc4Me")), Default::default());
    a.run("select.text", json!({"text": "Hello"})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
    h.run_steps(4);
    assert!(h.state().canvas.caret_bg.is_none(), "no caret, no colour lookup");
}

/// With the Format Painter armed, a double-click on a word paints that word, and the
/// painter goes off again (it was only dragging across the text that painted it).
#[test]
fn double_clicking_a_word_with_the_format_painter_paints_it() {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Bold source then target words"})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("select.text", json!({"text": "Bold"})).unwrap();
    a.run("format.bold", json!({})).unwrap();
    a.run("edit.formatPainter", json!({})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    assert!(h.state().session.painter.is_some(), "armed");
    let word_off = "Bold source then ".len() + 2;
    let c = h.state_mut().session.layout().caret(&Pos::body(0, word_off)).expect("caret");
    let at = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen");
    h.event(Event::PointerMoved(at));
    for _ in 0..2 {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.step();
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.step();
    }
    for _ in 0..3 {
        h.step();
    }
    let s = &h.state().session;
    let para = s.doc.para_at(&Pos::body(0, 0)).expect("paragraph");
    assert_eq!(para.props_of_char("Bold source then t".len()).bold, Some(true), "the double-clicked word is painted");
    assert_ne!(para.props_of_char("Bold source ".len()).bold, Some(true), "the other words are not");
    assert!(s.painter.is_none(), "the painter is used up");
}

/// With a caret, the ribbon's Text Highlight Color button turns highlighter mode on: a
/// highlighter pen replaces the I-beam, dragging across words highlights them and the mode stays
/// on; clicking the button again turns it off, and so does Esc.
#[test]
fn the_highlight_button_turns_highlighter_mode_on_and_off() {
    use doc4me_doc::props::Highlight;
    use egui::{Event, Key, PointerButton};
    use egui_kittest::kittest::Queryable;
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    let text = "Mark these words only";
    a.run("text.insert", json!({"text": text})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    let click = |h: &mut egui_kittest::Harness<'_, WordApp>, at: egui::Pos2| {
        h.event(Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
        h.step();
        h.step();
    };
    // The ribbon button's main part (its menu arrow is to its right; the mini toolbar's is lower down).
    let button = |h: &egui_kittest::Harness<'_, WordApp>| {
        h.get_all_by_label("Text Highlight Color")
            .map(|n| n.rect())
            .min_by(|a, b| a.min.y.total_cmp(&b.min.y).then_with(|| a.min.x.total_cmp(&b.min.x)))
            .expect("the ribbon has the button")
            .center()
    };
    let at = |h: &mut egui_kittest::Harness<'_, WordApp>, off: usize| {
        let c = h.state_mut().session.layout().caret(&Pos::body(0, off)).expect("caret");
        page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen")
    };
    let b = button(&h);
    click(&mut h, b);
    assert_eq!(h.state().canvas.highlighter.as_deref(), Some("yellow"), "the button turns highlighter mode on");
    assert!(h.state().session.pending.as_ref().is_none_or(|p| p.highlight.is_none()), "not a colour for what is typed next");
    // Over the text the system pointer gives way to a drawn highlighter.
    let (from, to) = (at(&mut h, "Mark ".len()), at(&mut h, "Mark these words".len()));
    h.event(Event::PointerMoved(from));
    h.step();
    assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::None, "a highlighter, not the I-beam");
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::None, "system pointer hidden for the highlighter");
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for i in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.step();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    for _ in 0..3 {
        h.step();
    }
    let para = h.state().session.doc.para_at(&Pos::body(0, 0)).expect("paragraph").clone();
    let hl = |off: usize| para.props_of_char(off).highlight;
    assert_eq!((hl("Mark ".len()), hl("Mark these words".len() - 1)), (Some(Highlight::Yellow), Some(Highlight::Yellow)), "the dragged words");
    assert_eq!((hl(0), hl(text.len() - 1)), (None, None), "the rest stays plain");
    assert_eq!(h.state().canvas.highlighter.as_deref(), Some("yellow"), "the mode stays on after a stroke");
    // Picking another colour from the menu while highlighter mode is on, at a caret, updates the
    // pen's colour and leaves no colour for what is typed next.
    let caret = at(&mut h, 2);
    click(&mut h, caret);
    assert!(h.state().session.sel.is_collapsed());
    let arrow = h
        .get_all_by_label("Text Highlight Color options")
        .map(|n| n.rect())
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("the ribbon button's menu arrow")
        .center();
    click(&mut h, arrow);
    let turquoise = h.query_all_by_label_contains("Turquoise").next().expect("Turquoise swatch").rect().center();
    click(&mut h, turquoise);
    assert_eq!(h.state().canvas.highlighter.as_deref(), Some("cyan"), "menu pick updates the pen's colour");
    assert!(h.state().session.pending.as_ref().is_none_or(|p| p.highlight.is_none()), "a pick at a caret only changes the pen");
    let b = button(&h);
    click(&mut h, b);
    assert_eq!(h.state().canvas.highlighter, None, "a second click turns it off");
    // Esc turns it off too.
    let mid = at(&mut h, 2);
    click(&mut h, mid);
    let b = button(&h);
    click(&mut h, b);
    assert!(h.state().canvas.highlighter.is_some());
    h.key_press(Key::Escape);
    h.step();
    assert_eq!(h.state().canvas.highlighter, None, "Esc turns it off");
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), text);
}

/// In a footnote or an endnote, a double-click selects the word and a triple-click the
/// paragraph, as in the body, whether the caret was in the note or in the body; it stays in the
/// note instead of going back to the body.
#[test]
fn double_and_triple_click_select_in_a_note() {
    use egui::{Event, PointerButton};
    for command in ["references.footnote", "references.endnote"] {
        for from_body in [false, true] {
            let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
            a.run("text.insert", json!({"text": "Body text"})).unwrap();
            a.run("view.commentsPane", json!({"value": false})).unwrap();
            a.run(command, json!({"text": "Alpha bravo charlie"})).unwrap();
            let note = a.session.sel.focus.story;
            assert!(matches!(part_kind(&a, note), Some(PartKind::Footnote | PartKind::Endnote)), "{command}");
            // A second paragraph in the note: the triple-click selects the first one only.
            a.run("text.newParagraph", json!({})).unwrap();
            a.run("text.insert", json!({"text": "Delta echo"})).unwrap();
            if from_body {
                a.session.sel = doc4me_engine::Selection::caret(Pos::body(0, 2));
            }
            let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 2200.0)).with_step_dt(1.0 / 60.0).build_app(a);
            for _ in 0..6 {
                h.step();
            }
            let clicks = |h: &mut egui_kittest::Harness<'_, WordApp>, at: Pos2, n: usize| {
                h.event(Event::PointerMoved(at));
                for _ in 0..n {
                    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
                    h.step();
                    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
                    h.step();
                }
                // Let the click time pass before the next clicks.
                for _ in 0..40 {
                    h.step();
                }
            };
            let start = Pos::new(note, doc4me_doc::Path::top(0), 0);
            let bravo = h.state().session.doc.para_at(&start).and_then(|p| p.text.find("bravo")).expect("the note's word") + 2;
            let c = h.state_mut().session.layout().caret(&Pos { off: bravo, ..start.clone() }).expect("caret in the note");
            let at = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("note on screen");
            let case = format!("{command}, from the body: {from_body}");
            clicks(&mut h, at, 2);
            assert_eq!(h.state().session.sel.focus.story, note, "{case}: the double-click stays in the note");
            assert_eq!(h.state().session.selected_text().trim_end(), "bravo", "{case}: the word is selected");
            // The double-click left the caret in the note: the triple-click starts from the body
            // again when the case says so.
            if from_body {
                h.state_mut().session.sel = doc4me_engine::Selection::caret(Pos::body(0, 2));
            }
            clicks(&mut h, at, 3);
            assert_eq!(h.state().session.sel.focus.story, note, "{case}: the triple-click stays in the note");
            let paragraph = h.state().session.selected_text();
            assert!(
                paragraph.contains("Alpha bravo charlie") && !paragraph.contains("Delta"),
                "{case}: the first paragraph is selected: {paragraph:?}"
            );
            // With the caret in a footnote, a double-click on the page's blank space between the
            // body text and the footnote (on no story's text) is the body's: the caret leaves
            // the note, as it did before the note kept its double-clicks.
            if command == "references.footnote" {
                let end = h.state_mut().session.layout().caret(&Pos::body(0, "Body text".len())).expect("caret in the body");
                let top = h.state_mut().session.layout().caret(&start).expect("caret in the note").top;
                let y = (end.top + end.height + top) / 2.0;
                assert!(top - (end.top + end.height) > 100.0, "the footnote stands well below the body text");
                assert_eq!(h.state_mut().session.layout().story_at(end.page, end.x, y), None, "{case}: on no story's text");
                let blank = page_to_screen(h.state_mut(), end.page, end.x, y).expect("blank space on screen");
                clicks(&mut h, blank, 2);
                assert_eq!(h.state().session.sel.focus.story, StoryRef::Body, "{case}: the double-click on blank body space leaves the note");
            }
        }
    }
}

/// Tab in the page types a tab and leaves the keyboard on the page.
#[test]
fn tab_in_the_page_types_a_tab_and_keeps_the_focus() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Some text"})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
    h.state_mut().canvas.want_focus = true;
    for _ in 0..6 {
        h.step();
    }
    h.key_press(egui::Key::Tab);
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().canvas.focused, "Tab leaves the keyboard on the page");
    assert!(h.state().session.doc.plain_text(StoryRef::Body).ends_with('\t'), "Tab typed a tab");
    h.key_press(egui::Key::F6);
    for _ in 0..3 {
        h.step();
    }
    assert!(!h.state().canvas.focused, "F6 still takes the keyboard out of the page: Tab is no trap");
}

/// Double-clicking the top margin of a document without a header creates one and
/// edits it (the bottom margin: a footer), as in Word; typing goes into it, and
/// double-clicking the body leaves it. One left empty is taken away again.
#[test]
fn double_click_margin_creates_header_and_footer() {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Body text"})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 2200.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    let double_click = |h: &mut H, at: Pos2| {
        h.event(Event::PointerMoved(at));
        for _ in 0..2 {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
            h.step();
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
            h.step();
        }
        // Let the double-click time pass before the next one.
        for _ in 0..40 {
            h.step();
        }
    };
    let kind = |h: &H| part_kind(h.state(), h.state().session.sel.focus.story);
    let page = h.state_mut().session.layout().pages[0].clone();
    assert!(page.header_story.is_none() && page.footer_story.is_none());
    let (x, top, bottom) = (page.body.x + 20.0, page.body.y / 2.0, (page.body.bottom() + page.h) / 2.0);
    let body = page_to_screen(h.state_mut(), 0, x, page.body.y + 6.0).expect("body on screen");
    // Top margin: a new header, the caret in it, typing goes there.
    let at = page_to_screen(h.state_mut(), 0, x, top).expect("top margin on screen");
    double_click(&mut h, at);
    assert_eq!(kind(&h), Some(PartKind::Header), "editing a new header");
    let header = h.state().session.sel.focus.story;
    h.event(Event::Text("Running head".into()));
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(h.state().session.doc.plain_text(header), "Running head");
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "Body text");
    // Double-click the body: back in it, the header kept.
    double_click(&mut h, body);
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Body);
    assert_eq!(h.state_mut().session.layout().pages[0].header_story.map(StoryRef::Part), Some(header));
    // Bottom margin: a new footer; left empty, leaving takes it away again.
    let at = page_to_screen(h.state_mut(), 0, x, bottom).expect("bottom margin on screen");
    double_click(&mut h, at);
    assert_eq!(kind(&h), Some(PartKind::Footer), "editing a new footer");
    double_click(&mut h, body);
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Body);
    assert!(h.state().session.doc.last_section.footers.default.is_none(), "the empty footer is gone");
    // And a written footer stays.
    double_click(&mut h, at);
    let footer = h.state().session.sel.focus.story;
    assert_eq!(kind(&h), Some(PartKind::Footer));
    h.event(Event::Text("Page foot".into()));
    h.step();
    double_click(&mut h, body);
    assert_eq!(h.state().session.sel.focus.story, StoryRef::Body);
    assert_eq!(h.state().session.doc.plain_text(footer), "Page foot");
}

/// While editing the header, double-clicking the bottom margin switches to the
/// footer (and back), as in Word, instead of selecting a word in the header.
#[test]
fn double_click_switches_between_header_and_footer() {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Body text"})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 2200.0)).with_step_dt(1.0 / 60.0).build_app(a);
    for _ in 0..6 {
        h.step();
    }
    let double_click = |h: &mut H, at: Pos2| {
        h.event(Event::PointerMoved(at));
        for _ in 0..2 {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
            h.step();
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
            h.step();
        }
        for _ in 0..40 {
            h.step();
        }
    };
    let kind = |h: &H| part_kind(h.state(), h.state().session.sel.focus.story);
    let page = h.state_mut().session.layout().pages[0].clone();
    let (x, top, bottom) = (page.body.x + 20.0, page.body.y / 2.0, (page.body.bottom() + page.h) / 2.0);
    let head_at = page_to_screen(h.state_mut(), 0, x, top).expect("top margin on screen");
    let foot_at = page_to_screen(h.state_mut(), 0, x, bottom).expect("bottom margin on screen");
    double_click(&mut h, head_at);
    assert_eq!(kind(&h), Some(PartKind::Header), "editing a new header");
    let header = h.state().session.sel.focus.story;
    h.event(Event::Text("Head".into()));
    for _ in 0..3 {
        h.step();
    }
    // Header -> footer.
    double_click(&mut h, foot_at);
    assert_eq!(kind(&h), Some(PartKind::Footer), "header -> footer band double-click switches");
    assert!(h.state().session.sel.is_collapsed(), "no word selected");
    assert_eq!(h.state().session.doc.plain_text(header), "Head");
    h.event(Event::Text("Foot".into()));
    for _ in 0..3 {
        h.step();
    }
    let footer = h.state().session.sel.focus.story;
    // Footer -> header.
    double_click(&mut h, head_at);
    assert_eq!(h.state().session.sel.focus.story, header, "footer -> header band double-click switches");
    assert!(h.state().session.sel.is_collapsed(), "no word selected");
    assert_eq!(h.state().session.doc.plain_text(footer), "Foot");
    assert_eq!(h.state().session.doc.plain_text(header), "Head");
}

/// Ctrl/⌘+click opens the parsed link, not the document's string: scheme and host
/// lower-cased, `|` percent-encoded.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ctrl_click_opens_the_parsed_link() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("See here")), Default::default());
    a.run("select.text", json!({"text": "here"})).unwrap();
    a.run("insert.link", json!({"url": "HTTPS://Example.com/a|b"})).unwrap();
    a.run("caret.docEnd", json!({})).unwrap();
    // Read each frame's OpenUrl commands inside the frame.
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let seen = opened.clone();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
        move |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
            seen.borrow_mut().extend(ctx.output(|o| {
                o.commands
                    .iter()
                    .filter_map(|c| match c {
                        egui::OutputCommand::OpenUrl(o) => Some(o.url.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            }));
        },
        a,
    );
    steps(&mut h, 6);
    // Between the link's "e" and "r".
    let c = h.state_mut().session.layout().caret(&Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(0), off: 6 }).unwrap();
    let at = screen(&mut h, c.x, c.top + c.height / 2.0);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    let press = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::COMMAND };
    h.event_modifiers(press, egui::Modifiers::COMMAND);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    steps(&mut h, 3);
    assert_eq!(*opened.borrow(), ["https://example.com/a%7Cb"]);
}

/// Ctrl/⌘ over a linked picture or shape shows the pointing hand (even when selected),
/// while Ctrl/⌘+Shift keeps the object drag/copy cursor since Shift suppresses link following.
#[test]
fn ctrl_over_linked_object_shows_pointing_hand() {
    for case in ["inline-picture", "floating-picture", "shape"] {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        if case == "shape" {
            a.run("insert.shape", json!({"kind": "rectangle", "width": 160, "height": 80})).unwrap();
        } else {
            let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
            let png = crate::window_rig::encode_format(&image::DynamicImage::ImageRgba8(img), image::ImageFormat::Png).unwrap();
            a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
            if case == "floating-picture" {
                a.run("arrange.wrap", json!({"wrap": "inFrontOfText"})).unwrap();
            }
        }
        let pos = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
        let end = Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos.clone() };
        a.run("insert.link", json!({"url": "https://example.com/obj"})).unwrap();
        // Also test when unselected (caret back in body text).
        a.session.sel = doc4me_engine::Selection::caret(Pos::body(0, 0));

        let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
        steps(&mut h, 6);
        let rect = h.state_mut().session.layout().object(&pos, 0).expect("the object is laid out").rect;
        let at = page_to_screen(h.state_mut(), 0, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0).expect("on screen");
        let cursor_at = |h: &mut H, mods: egui::Modifiers| {
            h.event(egui::Event::ModifiersChanged(mods));
            h.event(egui::Event::PointerMoved(at));
            h.step();
            h.output().platform_output.cursor_icon
        };

        assert_eq!(cursor_at(&mut h, egui::Modifiers::COMMAND), CursorIcon::PointingHand, "{case} unselected: Ctrl/Cmd shows hand");
        assert_eq!(
            cursor_at(&mut h, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT),
            CursorIcon::Move,
            "{case} unselected: Ctrl/Cmd+Shift keeps move cursor"
        );

        // Now select the object and verify Ctrl/Cmd still shows the hand, while Ctrl/Cmd+Shift shows Copy.
        h.state_mut().run("select.range", json!({"anchor": pos, "focus": end})).unwrap();
        steps(&mut h, 2);
        assert_eq!(cursor_at(&mut h, egui::Modifiers::COMMAND), CursorIcon::PointingHand, "{case} selected: Ctrl/Cmd shows hand");
        assert_eq!(
            cursor_at(&mut h, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT),
            CursorIcon::Copy,
            "{case} selected: Ctrl/Cmd+Shift keeps copy cursor"
        );
    }
}

#[test]
fn context_menu_spelling_suggestion_opens_with_shift_f10_and_keeps_focus() {
    use egui_kittest::kittest::Queryable;
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("teh")), Default::default());
    a.session.sel = doc4me_engine::Selection::caret(Pos::body(0, 1));
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
    steps(&mut h, 6);
    assert!(h.state().canvas.focused, "canvas starts focused");
    // Shift+F10 opens the context menu with spelling suggestions.
    h.event(egui::Event::Key { key: egui::Key::F10, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::SHIFT });
    steps(&mut h, 3);
    assert!(h.state().canvas.context_menu_open, "Shift+F10 opens the context menu");
    let suggestion = h
        .state()
        .canvas
        .context_issue
        .as_ref()
        .and_then(|v| v.get("suggestions"))
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .expect("spelling suggestion for 'teh'")
        .to_string();
    let btn = h.get_by_label(&suggestion).rect().center();
    h.event(egui::Event::PointerMoved(btn));
    steps(&mut h, 2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: btn, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    // The very next pass is the one that has to keep the keyboard: the page was drawn before the
    // menu, so it only takes focus back then, and a character typed before that used to be lost.
    h.event(egui::Event::Text("x".into()));
    h.step();
    assert!(!h.state().canvas.context_menu_open, "applying a suggestion closes the context menu");
    assert_eq!(
        h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body),
        format!("{suggestion}x"),
        "a character typed in the frame after the click lands in the document"
    );
    assert!(h.state().canvas.focused, "canvas keeps focus after applying a spelling suggestion so the caret remains visible");
}

/// A browser can deliver a quick click, or a short drag, in one frame after a slow
/// frame. With the Format Painter armed, the press and the release arriving together still paint
/// the target and use the painter up. (Press and release in separate frames are covered by
/// `format_painter_single_click_formats_the_target_word_and_finishes` and
/// `format_painter_double_click_drag_and_copy_paste_preserve_target_scope`.)
#[test]
fn format_painter_click_or_drag_delivered_in_one_frame_paints_the_target() {
    use egui::{Event, PointerButton};
    for drag in [false, true] {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": "ORIGEM formatada e DESTINO comum"})).unwrap();
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        a.run("select.text", json!({"text": "ORIGEM"})).unwrap();
        a.run("format.bold", json!({})).unwrap();
        a.run("edit.formatPainter", json!({})).unwrap();
        let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(a);
        for _ in 0..6 {
            h.step();
        }
        let start = "ORIGEM formatada e ".len();
        let c0 = h.state_mut().session.layout().caret(&Pos::body(0, start + 1)).expect("caret");
        let at = page_to_screen(h.state_mut(), c0.page, c0.x, c0.top + c0.height / 2.0).expect("on screen");
        let c1 = h.state_mut().session.layout().caret(&Pos::body(0, start + 6)).expect("caret");
        let end = page_to_screen(h.state_mut(), c1.page, c1.x, c1.top + c1.height / 2.0).expect("on screen");
        let (from, to) =
            if drag { (page_to_screen(h.state_mut(), c0.page, c0.x - 8.0, c0.top + c0.height / 2.0).expect("on screen"), end) } else { (at, at) };
        h.event(Event::PointerMoved(from));
        h.step();
        // Press, (move,) release: all delivered in a single raw-input frame.
        {
            let events = &mut h.input_mut().events;
            events.push(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
            if drag {
                events.push(Event::PointerMoved(to));
            }
            events.push(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
        }
        for _ in 0..4 {
            h.step();
        }
        let s = &h.state().session;
        let para = s.doc.para_at(&Pos::body(0, 0)).expect("paragraph");
        assert_eq!(para.props_of_char(start + 2).bold, Some(true), "drag={drag}: the target is painted");
        assert_ne!(para.props_of_char(start - 2).bold, Some(true), "drag={drag}: text before the target is not painted");
        assert!(s.painter.is_none(), "drag={drag}: the painter is used up");
    }
}

/// Ctrl/⌘ over text in a linked text box shows the hand; with Shift, where a click doesn't follow the box's link, it
/// shows the text cursor, but still the hand over a link in the box's own text.
#[test]
fn ctrl_shift_in_a_linked_text_box_shows_the_text_cursor() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("insert.textBox", json!({"text": "Plain inner"})).unwrap();
    let shape = a.session.layout().find_object(0, |o| o.text_box.is_some()).expect("the box");
    let story = StoryRef::Part(shape.text_box.expect("its text"));
    let inside = |off: usize| Pos::new(story, doc4me_doc::Path::top(0), off);
    let end = Pos { off: shape.off + doc4me_doc::para::OBJ.len_utf8(), ..shape.pos() };
    a.run("select.range", json!({"anchor": shape.pos(), "focus": end})).unwrap();
    a.run("insert.link", json!({"url": "https://example.com/box"})).unwrap();
    a.run("select.range", json!({"anchor": inside(6), "focus": inside(11)})).unwrap();
    a.run("insert.link", json!({"url": "https://example.com/inner"})).unwrap();
    a.session.sel = doc4me_engine::Selection::caret(Pos::body(0, 0));
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a);
    steps(&mut h, 6);
    let mut over = |off: usize, mods: egui::Modifiers| {
        let c = h.state_mut().session.layout().caret(&inside(off)).expect("in the box");
        let at = page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).expect("on screen");
        h.event(egui::Event::ModifiersChanged(mods));
        h.event(egui::Event::PointerMoved(at));
        h.step();
        h.output().platform_output.cursor_icon
    };
    let (ctrl, shift) = (egui::Modifiers::COMMAND, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
    assert_eq!(over(2, ctrl), CursorIcon::PointingHand, "the box's link");
    assert_eq!(over(2, shift), CursorIcon::Text, "only text there");
    assert_eq!(over(8, shift), CursorIcon::PointingHand, "the text's own link");
}
