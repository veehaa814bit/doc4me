//! KeyTips and the command search work the ribbon's own buttons.

use std::collections::BTreeMap;

use doc4me_doc::Document;
use doc4me_engine::Session;
use egui::{Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use crate::WordApp;
use crate::keytips::{self, Phase};
use crate::window_app::body_text;
use crate::window_rig::{BuildApp as _, Window, builder, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

/// A window wide enough for the whole of any tab.
fn wide(mut a: WordApp, language: &'static str) -> Window {
    a.ui.language = language.into();
    let mut h = builder().with_size(vec2(3200.0, 900.0)).build_app(a);
    frames(&mut h, 5);
    h
}

/// Alt, the tab's letters, then the control's.
fn tip(h: &mut Window, tab: &str, control: &str) {
    keytips::activate(h.state_mut());
    frames(h, 1);
    let letter = keytips::letter(h.state(), tab, control);
    for c in keytips::tab_letter(tab).chars().chain(letter.chars()) {
        h.key_press(Key::from_name(&c.to_string()).unwrap());
        frames(h, 1);
    }
    frames(h, 4);
}

const TABS: [&str; 18] = [
    "Home",
    "Insert",
    "Draw",
    "Design",
    "Layout",
    "References",
    "Mailings",
    "Review",
    "View",
    "Developer",
    "Table Design",
    "Table Layout",
    "Picture Format",
    "Shape Format",
    "SmartArt Design",
    "Chart Design",
    "Equation",
    "Outlining",
];

/// A document with what the tab is for selected.
fn for_tab(tab: &str) -> WordApp {
    let mut a = app("One two");
    match tab {
        "Table Design" | "Table Layout" => drop(a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap()),
        "Picture Format" => {
            let png = crate::window_rig::encode_format(&image::DynamicImage::new_rgb8(4, 4), image::ImageFormat::Png).unwrap();
            a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
        }
        "Shape Format" => drop(a.run("insert.shape", json!({"kind": "rectangle"})).unwrap()),
        "SmartArt Design" => drop(a.run("insert.smartArt", json!({"layout": "basicProcess", "items": ["One", "Two"]})).unwrap()),
        "Chart Design" => drop(a.run("insert.chart", json!({"type": "column"})).unwrap()),
        "Equation" => drop(a.run("insert.equation", json!({})).unwrap()),
        "Outlining" => drop(a.run("view.outline", json!({})).unwrap()),
        _ => {}
    }
    a.ui.tab = tab.into();
    a
}

fn menu_open(h: &Window) -> bool {
    egui::Popup::is_any_open(&h.ctx)
}

/// Every button the ribbon draws has one badge, and every badge a button, in any language.
#[test]
fn each_ribbon_button_has_a_badge_of_its_own() {
    for language in ["en", "th"] {
        for tab in TABS {
            let mut h = wide(for_tab(tab), language);
            assert_eq!(h.state().ui.tab, tab);
            h.state_mut().ui.keytips = Phase::Commands;
            frames(&mut h, 1);
            h.ctx.data_mut(|d| d.remove::<Vec<(String, String)>>(egui::Id::unique("keytip_controls")));
            h.step();
            let drawn: Vec<(String, String)> = h.ctx.data(|d| d.get_temp(egui::Id::unique("keytip_controls"))).unwrap_or_default();
            assert!(drawn.len() > 3, "{tab}: {drawn:?}");
            let bare: Vec<_> = drawn.iter().filter(|(id, name)| keytips::control_at(tab, id, name).is_none()).collect();
            assert!(bare.is_empty(), "{language} {tab}: no badge on {bare:?}");
            let mut count: BTreeMap<String, usize> = BTreeMap::new();
            for (_, letter) in h.ctx.data(|d| d.get_temp::<Vec<(egui::Rect, String)>>(keytips::rects_id())).unwrap_or_default() {
                *count.entry(letter).or_default() += 1;
            }
            for (control, letter) in keytips::tips(h.state(), tab) {
                // The one shows in a drawing canvas only; the other has no button.
                let off = matches!(control, "Drawing Canvas" if tab == "Shape Format") || control == "Language Preferences";
                assert_eq!(count.get(&letter).copied().unwrap_or(0), usize::from(!off), "{language} {tab}: {control} ({letter})");
            }
        }
    }
}

/// A KeyTip does what a click does: Font Color gives the colour the button shows, a menu opens with
/// its first item chosen, a box takes the keyboard.
#[test]
fn a_keytip_works_the_button() {
    let mut a = app("One two three");
    a.run("select.text", json!({"text": "two"})).unwrap();
    a.canvas.last_font_color = "00B050".into();
    let mut h = wide(a, "th");
    let props = |h: &Window| h.state().session.doc.body[0].as_para().unwrap().props_of_char(5).clone();
    tip(&mut h, "Home", "Font Color");
    assert_eq!(props(&h).color.map(|c| format!("{c:?}")), Some("Rgb(Rgb(0, 176, 80))".into()));
    assert!(!menu_open(&h));

    tip(&mut h, "Home", "Line and Paragraph Spacing");
    assert!(menu_open(&h));
    for _ in 0..2 {
        h.key_press(Key::ArrowDown);
        frames(&mut h, 1);
    }
    h.key_press(Key::Enter);
    frames(&mut h, 4);
    assert!(!menu_open(&h) && h.state().canvas.focused);
    let spacing = h.state().session.doc.body[0].as_para().unwrap().props.line_spacing;
    assert_eq!(spacing, Some(doc4me_doc::props::LineSpacing::Multiple(1.5)));
    assert_eq!(body_text(h.state()), "One two three", "the Enter that chose is not typed over the selection");

    tip(&mut h, "Home", "Font Size");
    assert!(!h.state().canvas.focused);
    h.event(egui::Event::Text("30".into()));
    frames(&mut h, 1);
    h.key_press(Key::Enter);
    frames(&mut h, 4);
    assert_eq!(props(&h).size, Some(30.0));
    assert_eq!(body_text(h.state()), "One two three");

    tip(&mut h, "Home", "Paragraph settings");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("paragraph"));
    h.key_press(Key::Escape);
    frames(&mut h, 4);

    // Alone the command would put the first cover page in.
    tip(&mut h, "Insert", "Cover Page");
    assert!(menu_open(&h));
    assert_eq!(h.state().session.doc.body.len(), 1);
    // The next KeyTips close the menu that is open.
    tip(&mut h, "Insert", "Equation");
    assert!(!menu_open(&h) && h.state().session.math.is_some());
}

/// Escape closes a menu a KeyTip opened, and typing goes on in the text.
#[test]
fn escape_from_a_keytips_menu_goes_back_to_the_text() {
    let mut h = wide(app("One"), "en");
    tip(&mut h, "Layout", "Margins");
    assert!(menu_open(&h));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        frames(&mut h, 4);
    }
    assert!(!menu_open(&h) && h.state().canvas.focused);
    h.event(egui::Event::Text("x".into()));
    frames(&mut h, 2);
    assert_eq!(body_text(h.state()).len(), 4);
}

/// The menu opens inside a narrow window too, and in Focus, whose ribbon is hidden.
#[test]
fn a_keytips_menu_opens_wherever_the_ribbon_is() {
    let mut a = app("One");
    a.ui.tab = "Home".into();
    let mut h = builder().with_size(vec2(700.0, 700.0)).build_app(a);
    frames(&mut h, 5);
    tip(&mut h, "Home", "Select");
    assert!(menu_open(&h));
    let item = h.get_by_label_contains("Select All").rect();
    assert!(item.max.x <= 700.0 && item.min.x >= 0.0, "{item}");
    h.key_press(Key::Escape);
    frames(&mut h, 3);
    h.state_mut().run("view.focus", json!({"value": true})).unwrap();
    frames(&mut h, 4);
    tip(&mut h, "Layout", "Margins");
    assert!(menu_open(&h) && h.state().ribbon_dropped);
}

fn search(h: &mut Window, text: &str) {
    h.state_mut().run("ui.dialog", json!({"name": "commands"})).unwrap();
    frames(h, 3);
    h.event(egui::Event::Text(text.into()));
    frames(h, 3);
    h.key_press(Key::Enter);
    frames(h, 6);
}

/// A command that is a menu on the ribbon opens there from the command search.
#[test]
fn the_command_search_opens_a_menu_commands_menu() {
    let mut h = wide(app("One two three"), "en");
    h.state_mut().run("select.text", json!({"text": "two"})).unwrap();
    for (id, tab) in [("design.theme", "Design"), ("layout.margins", "Layout"), ("stamp.save", "Insert"), ("list.multilevelPreset", "Home")] {
        search(&mut h, id);
        assert_eq!((h.state().ui.tab.as_str(), menu_open(&h)), (tab, true), "{id}");
        h.key_press(Key::Escape);
        frames(&mut h, 3);
    }
    search(&mut h, "format.bold");
    assert!(!menu_open(&h) && h.state().dialog.is_none());
    assert_eq!(h.state().session.doc.body[0].as_para().unwrap().props_of_char(5).bold, Some(true));
    // One that only answers what is set opens the box that shows it.
    search(&mut h, "layout.verticalAlign");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("pageSetup"));
    h.key_press(Key::Escape);
    frames(&mut h, 3);
    search(&mut h, "file.info");
    assert!(h.state().ui.backstage && h.state().ui.backstage_page == "info");
}

/// What the search lists runs, or opens where the rest is said: nobody gets "bad parameters".
#[test]
fn every_command_the_search_lists_can_be_run_from_it() {
    // These change what every document in the process shares, and other tests run beside this one.
    let shared = ["font.loadSystem", "review.addToDictionary"];
    let ids: Vec<String> = app("x")
        .session
        .registry
        .all()
        .iter()
        .map(|c| c.id.to_string())
        .filter(|id| crate::command_search::listed(id) && !shared.contains(&id.as_str()))
        .collect();
    assert!(ids.len() > 600);
    for tab in TABS {
        for id in &ids {
            let mut a = for_tab(tab);
            if a.session.why_disabled(id).is_some() || keytips::menu_of(&a, id).is_some() {
                continue;
            }
            let r = a.run(id, json!({}));
            if let Err(e) = r {
                assert!(!e.contains("bad parameters"), "{tab}: {id}: {e}");
            }
        }
    }
}

#[test]
fn a_command_that_needs_more_opens_where_it_is_given() {
    for (id, dialog) in [
        ("format.spacing", "font"),
        ("para.setDefault", "paragraph"),
        ("edit.replaceAll", "replace"),
        ("styles.create", "newStyle"),
        ("styles.delete", "manageStyles"),
        ("styles.copyFrom", "organizer"),
        ("tools.updateStyles", "templates"),
        ("references.convertNotes", "noteOptions"),
        ("insert.database", "insertDatabase"),
    ] {
        let mut a = app("One");
        a.run(id, json!({})).unwrap();
        assert_eq!(a.dialog.as_ref().map(|d| d.name()), Some(dialog), "{id}");
        assert!(!a.session.dirty);
    }
    for (id, page, pane) in [("file.exportPdf", "export", ""), ("file.embedFonts", "options", "save"), ("proof.installPack", "options", "language")] {
        let mut a = app("One");
        a.run(id, json!({})).unwrap();
        assert!(a.ui.backstage && a.ui.backstage_page == page, "{id}");
        assert!(pane.is_empty() || a.ui.options_pane == pane, "{id}: {}", a.ui.options_pane);
    }
    let mut a = app("One");
    a.run("para.style", json!({})).unwrap();
    assert!(a.session.view.styles_pane);
    // With what it needs, it runs.
    a.run("para.style", json!({"style": "Heading1"})).unwrap();
    assert_eq!(a.session.doc.body[0].as_para().unwrap().props.style.as_deref(), Some("Heading1"));
}

/// Ctrl+H opens Replace and changes nothing, before any search and after one.
#[test]
fn ctrl_h_opens_replace() {
    let mut a = app("One two two");
    a.ui.tab = "Home".into();
    let mut h = wide(a, "en");
    for searched in [false, true] {
        if searched {
            h.state_mut().run("edit.replace", json!({"text": "two", "with": "2"})).unwrap();
            h.state_mut().run("edit.undo", json!({})).unwrap();
        }
        h.state_mut().canvas.want_focus = true;
        frames(&mut h, 2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::H);
        frames(&mut h, 3);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("replace"), "searched: {searched}");
        assert_eq!(body_text(h.state()), "One two two");
        h.state_mut().dialog = None;
        frames(&mut h, 3);
    }
}

/// Position offers the nine places of the page, as in Word.
#[test]
fn position_offers_places_on_the_page() {
    let mut h = wide(for_tab("Shape Format"), "en");
    let float =
        |h: &Window| doc4me_engine::cmd::objects::selected(&h.state().session).and_then(|(_, o)| o.frame().map(|(_, _, f)| f.clone())).unwrap();
    for (place, x0, y0) in [("Top Left", true, true), ("Bottom Right", false, false)] {
        tip(&mut h, "Shape Format", "Position");
        assert!(menu_open(&h));
        h.get_by_label(place).click();
        frames(&mut h, 4);
        assert!(!menu_open(&h));
        let f = float(&h);
        assert_eq!((f.x == 0.0, f.y == 0.0), (x0, y0), "{place}: {} {}", f.x, f.y);
        assert_eq!(f.wrap, doc4me_doc::para::Wrap::Square);
    }
    tip(&mut h, "Shape Format", "Position");
    h.get_by_label_contains("More Layout Options").click();
    frames(&mut h, 4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("objectLayout"));
}
