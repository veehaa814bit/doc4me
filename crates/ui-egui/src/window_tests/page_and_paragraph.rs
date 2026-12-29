//! The Page Setup and Paragraph dialogs in the window: boxes typed in, lists picked from, OK.

use doc4me_doc::Pos;
use doc4me_doc::section::{SectionProps, SectionStart};
use doc4me_engine::{Selection, cmd::page::sect};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value, json};

use crate::WordApp;
use crate::dialogs::Dialog;
use crate::window_app::harness;
use crate::window_rig::{Window, frames};

fn over(text: &str, dialog: &str, prepare: impl FnOnce(&mut WordApp)) -> Window {
    let doc = doc4me_doc::Document::from_text(text);
    let mut a = WordApp::new(doc4me_engine::Session::new(doc), crate::Services::default());
    (a.session.prefs.units, a.session.prefs.units_auto) = (doc4me_geom::Unit::Centimeters, false);
    prepare(&mut a);
    a.run("ui.dialog", json!({"name": dialog})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 5);
    h
}

fn click(h: &mut Window, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    frames(h, 4);
}

/// Turn to the dialog's tab `label`; the ribbon has a Layout tab of its own.
fn turn_to(h: &mut Window, label: &str) {
    h.get_all_by_role_and_label(Role::Tab, label).last().unwrap().click();
    frames(h, 4);
}

/// Pick `label` from the list named `list`.
fn pick(h: &mut Window, list: &str, label: &str) {
    click(h, Role::ComboBox, list);
    h.get_all_by_label(label).last().unwrap().click();
    frames(h, 4);
}

/// Type in the box named `label`.
fn fill(h: &mut Window, label: &str, text: &str) {
    let at = h.get_all_by_role(Role::TextInput).find(|n| n.accesskit_node().label().as_deref() == Some(label)).unwrap().rect().center();
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
    }
    frames(h, 3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    frames(h, 2);
    h.event(egui::Event::Text(text.into()));
    frames(h, 2);
}

fn shown(h: &Window, label: &str) -> String {
    h.get_all_by_role(Role::TextInput)
        .find(|n| n.accesskit_node().label().as_deref() == Some(label))
        .unwrap()
        .accesskit_node()
        .value()
        .unwrap_or_default()
}

fn section(h: &Window) -> SectionProps {
    sect(&h.state().session)
}

fn near(a: f32, cm: f32) -> bool {
    (a - cm * 72.0 / 2.54).abs() < 0.05
}

/// Paper, margins and layout from their pages go in with one OK and come out with one Undo.
#[test]
fn page_setup_applies_all_its_pages_in_one_step() {
    let mut h = over("One\nTwo", "pageSetup", |_| {});
    let (before, undo) = (h.state().session.doc.clone(), h.state().session.undo_depth());
    fill(&mut h, "Top:", "1.5");
    fill(&mut h, "Left:", "20 mm");
    turn_to(&mut h, "Paper");
    pick(&mut h, "Paper size:", "A5");
    turn_to(&mut h, "Layout");
    pick(&mut h, "Vertical alignment:", "Center");
    pick(&mut h, "Section start:", "Odd Page");
    click(&mut h, Role::CheckBox, "Different First Page");
    fill(&mut h, "Header from Top", "1");
    click(&mut h, Role::Button, "OK");
    assert!(h.state().dialog.is_none());
    let x = section(&h);
    assert!(near(x.margin_top, 1.5) && near(x.margin_left, 2.0) && near(x.header, 1.0), "{x:?}");
    assert_eq!(doc4me_geom::paper_name(x.page_w, x.page_h), Some("A5"));
    assert_eq!((x.valign, x.start, x.title_page), (doc4me_doc::props::VAlign::Center, SectionStart::OddPage, true));
    assert_eq!(x.margin_right, 72.0, "what wasn't changed stays exactly");
    assert_eq!(h.state().session.undo_depth(), undo + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state().session.doc, before);
}

/// Margins that leave no room for text keep the dialog open and say so; it used to close and drop them.
#[test]
fn page_setup_says_why_margins_dont_fit() {
    let mut h = over("One", "pageSetup", |_| {});
    let before = h.state().session.doc.clone();
    fill(&mut h, "Left:", "18");
    click(&mut h, Role::Button, "OK");
    let Some(Dialog::PageSetup { form }) = &h.state().dialog else { panic!("closed") };
    let why = crate::i18n::refusal(&form.message).into_owned();
    assert!(why.starts_with("The margins"), "without the kind of refusal it is: {why}");
    assert_eq!(h.query_all_by_label(&why).count(), 2, "in the dialog and on the status bar: {why}");
    assert_eq!(h.state().session.doc, before);
    fill(&mut h, "Left:", "3");
    click(&mut h, Role::Button, "OK");
    assert!(h.state().dialog.is_none() && near(section(&h).margin_left, 3.0));
}

/// OK without a change adds no undo step, whatever the paper and margins are.
#[test]
fn page_setup_unchanged_changes_nothing() {
    for landscape in [false, true] {
        let mut h = over("One", "pageSetup", |a| {
            let x = a.session.doc.section_mut(0);
            (x.page_w, x.page_h, x.margin_top, x.margin_left) = (500.123, 700.777, -40.001, 33.333);
            x.set_landscape(landscape);
        });
        let (before, undo) = (h.state().session.doc.clone(), h.state().session.undo_depth());
        for tab in ["Paper", "Layout", "Document Grid", "Margins"] {
            turn_to(&mut h, tab);
        }
        h.key_press(egui::Key::Tab);
        frames(&mut h, 2);
        h.key_press(egui::Key::Tab);
        frames(&mut h, 2);
        click(&mut h, Role::Button, "OK");
        assert!(h.state().dialog.is_none());
        assert_eq!((&h.state().session.doc, h.state().session.undo_depth()), (&before, undo));
    }
}

/// Turning the page in the dialog turns the margins shown with it, and applies just that.
#[test]
fn page_setup_turns_the_margins_with_the_page() {
    let mut h = over("One", "pageSetup", |a| {
        let x = a.session.doc.section_mut(0);
        (x.margin_top, x.margin_bottom, x.margin_left, x.margin_right) = (36.0, 45.0, 54.0, 63.0);
    });
    let mut turned = section(&h);
    turned.set_landscape(true);
    click(&mut h, Role::RadioButton, "Landscape");
    let Some(Dialog::PageSetup { form }) = &h.state().dialog else { panic!() };
    assert_eq!((form.now.top, form.now.left, form.now.width), (turned.margin_top, turned.margin_left, turned.page_w));
    click(&mut h, Role::Button, "OK");
    assert_eq!(section(&h), turned);
}

/// Sides typed wider than high make a landscape page, and Apply to goes to the text after the caret.
#[test]
fn page_setup_takes_its_own_paper_for_part_of_the_document() {
    let mut h = over("One\nTwo\nThree", "paperSize", |a| a.session.sel = Selection::caret(Pos::body(1, 0)));
    let first = section(&h);
    fill(&mut h, "Width:", "25");
    fill(&mut h, "Height:", "15");
    pick(&mut h, "Apply to:", "This point forward");
    click(&mut h, Role::Button, "OK");
    let s = h.state().session.doc.sections();
    assert_eq!(s.len(), 2);
    assert_eq!((s[0].1.page_w, s[0].1.page_h, s[0].1.landscape), (first.page_w, first.page_h, false));
    assert!(near(s[1].1.page_w, 25.0) && near(s[1].1.page_h, 15.0) && s[1].1.landscape, "{:?}", s[1].1);
}

fn props(h: &Window) -> Vec<doc4me_doc::props::ParaProps> {
    h.state().session.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.props.clone()).collect()
}

/// Over paragraphs that differ the boxes are blank; what is typed goes to all of them, and what is
/// left blank stays each one's own.
#[test]
fn the_paragraph_dialog_types_over_blank_boxes() {
    let mut h = over("One\nTwo", "paragraph", |a| {
        a.run("para.set", json!({"props": {"indentLeft": 36, "spaceAfter": 6, "lineSpacing": {"rule": "exactly", "value": 20}, "keepNext": true}}))
            .unwrap();
        a.run("select.all", json!({})).unwrap();
    });
    let undo = h.state().session.undo_depth();
    for label in ["Left:", "After:", "At:"] {
        assert_eq!(shown(&h, label), "", "{label}");
    }
    assert_eq!((shown(&h, "Right:"), shown(&h, "Before:")), ("0.0 cm".into(), "0 pt".into()));
    fill(&mut h, "After:", "9");
    fill(&mut h, "Right:", "-");
    fill(&mut h, "Right:", "-1");
    pick(&mut h, "Special:", "Hanging");
    fill(&mut h, "By:", "2");
    turn_to(&mut h, "Line and Page Breaks");
    click(&mut h, Role::CheckBox, "Keep lines together");
    click(&mut h, Role::Button, "OK");
    let p = props(&h);
    assert_eq!((p[0].indent_left, p[0].line_spacing, p[0].keep_next), (Some(36.0), Some(doc4me_doc::props::LineSpacing::Exactly(20.0)), Some(true)));
    assert_eq!((p[1].indent_left, p[1].line_spacing, p[1].keep_next), (None, None, None));
    for p in &p {
        assert!(
            p.space_after == Some(9.0) && p.keep_lines == Some(true) && near(p.indent_right.unwrap(), -1.0) && near(p.indent_first.unwrap(), -2.0),
            "{p:?}"
        );
    }
    assert_eq!(h.state().session.undo_depth(), undo + 1);
}

/// Line spacing by name, and its size in points; automatic space by its name.
#[test]
fn the_paragraph_dialog_sets_exact_and_automatic_spacing() {
    let mut h = over("One\nTwo", "paragraph", |a| {
        a.run("para.set", json!({"props": {"spaceBefore": 6}})).unwrap();
        a.run("select.all", json!({})).unwrap();
    });
    assert_eq!(shown(&h, "Before:"), "");
    pick(&mut h, "Line spacing:", "Exactly");
    assert_eq!(shown(&h, "At:"), "12 pt");
    fill(&mut h, "At:", "15.5");
    fill(&mut h, "After:", "auto");
    pick(&mut h, "Outline level:", "Level 3");
    click(&mut h, Role::Button, "OK");
    let p = props(&h);
    assert_eq!((p[0].space_before, p[1].space_before), (Some(6.0), None));
    for p in &p {
        assert_eq!((p.line_spacing, p.space_after_auto, p.outline_level), (Some(doc4me_doc::props::LineSpacing::Exactly(15.5)), Some(true), Some(2)));
    }
    let _: Value = serde_json::to_value(Dialog::open("paragraph", h.state_mut())).unwrap();
}

/// Tabs… applies what was set and goes on to the Tabs dialog.
#[test]
fn the_paragraph_dialog_goes_on_to_tabs() {
    let mut h = over("One", "asianTypography", |_| {});
    click(&mut h, Role::CheckBox, "Allow Latin text to wrap in the middle of a word");
    click(&mut h, Role::Button, "Tabs…");
    assert_eq!(props(&h)[0].word_wrap, Some(false));
    assert!(matches!(h.state().dialog, Some(Dialog::Tabs { .. })));
}
