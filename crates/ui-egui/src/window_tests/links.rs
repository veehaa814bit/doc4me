//! Insert and Edit Hyperlink, and the menu of a link on the page.

use doc4me_doc::{Document, Path, Pos, StoryRef};
use doc4me_engine::{Selection, Session};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

use crate::WordApp;
use crate::canvas::page_to_screen;
use crate::dialogs::Dialog;
use crate::dialogs_link::LinkForm;
use crate::window_app::{body_text, harness};
use crate::window_rig::{Window, encode_format, frames};

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

fn form(h: &Window) -> &LinkForm {
    match &h.state().dialog {
        Some(Dialog::Link { form }) => form,
        other => panic!("no link dialog: {other:?}"),
    }
}

fn link_keys(h: &mut Window) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    frames(h, 3);
}

fn typed(h: &mut Window, text: &str) {
    h.event(Event::Text(text.into()));
    frames(h, 2);
}

fn press(h: &mut Window, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    frames(h, 3);
}

fn link_at(h: &Window, off: usize) -> Option<String> {
    h.state().session.doc.para(StoryRef::Body, &Path::top(0)).and_then(|p| p.props_of_char(off).link.clone())
}

fn right_click(h: &mut Window, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    frames(h, 3);
}

fn on_page(h: &mut Window, off: usize) -> Pos2 {
    let c = h.state_mut().session.layout().caret(&Pos::body(0, off)).unwrap();
    page_to_screen(h.state_mut(), c.page, c.x, c.top + c.height / 2.0).unwrap()
}

/// The dialog opened with the keyboard still on the page's side, so an address typed or pasted went
/// nowhere, and OK made a link to a bare `https://`.
#[test]
fn an_address_typed_or_pasted_goes_into_the_address() {
    let mut a = app("Keep this text");
    a.run("select.text", json!({"text": "this"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    for (event, expected) in
        [(Event::Paste("https://example.com".into()), "https://example.com"), (Event::Text("www.example.org".into()), "www.example.org")]
    {
        link_keys(&mut h);
        assert!(h.get_by_role_and_label(Role::Button, "OK").accesskit_node().is_disabled(), "no address yet");
        h.event(event);
        frames(&mut h, 2);
        assert_eq!((form(&h).url.as_str(), form(&h).text.as_str()), (expected, "this"));
        h.key_press(Key::Escape);
        frames(&mut h, 2);
        assert!(h.state().dialog.is_none());
        assert_eq!((h.state().session.selected_text().as_str(), body_text(h.state()).trim()), ("this", "Keep this text"));
    }
    link_keys(&mut h);
    typed(&mut h, "www.example.org");
    h.key_press(Key::Enter);
    frames(&mut h, 3);
    assert!(h.state().dialog.is_none());
    assert_eq!((link_at(&h, 5).as_deref(), link_at(&h, 0)), (Some("http://www.example.org"), None));
    assert_eq!(body_text(h.state()).trim(), "Keep this text");
}

/// With the caret in a link the dialog shows that link and changes all of it, where it was; it used to
/// show an empty address and put a second link into the first one's text.
#[test]
fn the_caret_in_a_link_edits_that_link() {
    let mut a = app("See the manual here");
    a.run("select.text", json!({"text": "the manual"})).unwrap();
    a.run("insert.link", json!({"url": "https://example.com/a", "tooltip": "Read me"})).unwrap();
    a.run("select.text", json!({"text": "manual"})).unwrap();
    a.run("format.bold", json!({})).unwrap();
    a.session.sel = Selection::caret(Pos::body(0, 6));
    let mut h = harness(a);
    frames(&mut h, 4);
    link_keys(&mut h);
    let f = form(&h);
    assert_eq!((f.url.as_str(), f.text.as_str(), f.tip.as_str(), f.editing), ("https://example.com/a", "the manual", "Read me", true));
    typed(&mut h, "https://example.com/b");
    press(&mut h, "OK");
    assert!(h.state().dialog.is_none());
    for off in [4, 9, 13] {
        assert_eq!(link_at(&h, off).as_deref(), Some("https://example.com/b"), "{off}");
    }
    assert_eq!((link_at(&h, 3), link_at(&h, 14)), (None, None));
    let p = h.state().session.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!((p.props_of_char(4).bold, p.props_of_char(9).bold, p.props_of_char(9).link_tooltip()), (None, Some(true), Some("Read me")));
    assert_eq!(h.state().session.sel, Selection::caret(Pos::body(0, 6)), "the caret stays");

    // Other text for it.
    link_keys(&mut h);
    if let Some(Dialog::Link { form }) = &mut h.state_mut().dialog {
        form.text = "our guide".into();
    }
    press(&mut h, "OK");
    assert_eq!(body_text(h.state()).trim(), "See our guide here");
    assert_eq!((link_at(&h, 4).as_deref(), link_at(&h, 13)), (Some("https://example.com/b"), None));

    // And none at all: the text stays.
    h.state_mut().session.sel = Selection::caret(Pos::body(0, 6));
    link_keys(&mut h);
    press(&mut h, "Remove Hyperlink");
    assert!(h.state().dialog.is_none());
    assert_eq!((body_text(h.state()).trim(), link_at(&h, 4), link_at(&h, 12)), ("See our guide here", None, None));
    assert_eq!(h.state().session.doc.para(StoryRef::Body, &Path::top(0)).unwrap().props_of_char(6).style, None);
}

/// A place and an e-mail address, and both read back when the link is edited.
#[test]
fn places_and_mail_addresses_are_made_and_read_back() {
    let mut a = app("Go up or write");
    a.run("select.text", json!({"text": "up"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    link_keys(&mut h);
    h.get_by_label("Place in This Document").click();
    frames(&mut h, 3);
    assert!(h.get_by_role_and_label(Role::Button, "OK").accesskit_node().is_disabled(), "no place yet");
    h.get_by_label("Top of the Document").click();
    frames(&mut h, 2);
    press(&mut h, "OK");
    assert_eq!((link_at(&h, 3).as_deref(), body_text(h.state()).trim()), (Some("#_top"), "Go up or write"));

    h.state_mut().run("select.text", json!({"text": "write"})).unwrap();
    link_keys(&mut h);
    h.get_by_label("E-mail Address").click();
    frames(&mut h, 3);
    typed(&mut h, "someone@example.org");
    h.key_press(Key::Tab);
    frames(&mut h, 2);
    typed(&mut h, "Two words");
    press(&mut h, "OK");
    assert_eq!(link_at(&h, 9).as_deref(), Some("mailto:someone@example.org?subject=Two%20words"));

    for (off, to) in [(4, crate::dialogs_link::LinkTo::Place), (11, crate::dialogs_link::LinkTo::Email)] {
        h.state_mut().session.sel = Selection::caret(Pos::body(0, off));
        link_keys(&mut h);
        assert_eq!((form(&h).to, form(&h).editing), (to, true));
        assert!(!h.get_by_role_and_label(Role::Button, "OK").accesskit_node().is_disabled());
        press(&mut h, "Cancel");
    }
    h.state_mut().session.sel = Selection::caret(Pos::body(0, 11));
    link_keys(&mut h);
    assert_eq!((form(&h).email.as_str(), form(&h).subject.as_str()), ("someone@example.org", "Two words"));
}

/// A link to a heading opens on that heading again.
#[test]
fn a_link_to_a_heading_opens_on_it() {
    let mut a = app("Method\nsee above");
    a.session.sel = Selection::caret(Pos::body(0, 0));
    a.run("styles.apply", json!({"style": "Heading1"})).unwrap();
    a.run("select.text", json!({"text": "above"})).unwrap();
    a.run("insert.link", json!({"heading": 0})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    h.state_mut().session.sel = Selection::caret(Pos::body(1, 6));
    link_keys(&mut h);
    let f = form(&h);
    assert_eq!((f.to, f.text.as_str(), f.url.as_str()), (crate::dialogs_link::LinkTo::Place, "above", "https://"));
    assert!(!h.get_by_role_and_label(Role::Button, "OK").accesskit_node().is_disabled(), "the heading is chosen");
}

/// Over several paragraphs Text to display can't show the selection, and linking leaves it as it is.
#[test]
fn a_selection_that_isnt_one_line_keeps_its_text() {
    let mut a = app("one\ntwo");
    a.run("select.all", json!({})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    link_keys(&mut h);
    assert_eq!(form(&h).text, "<<Selection in document>>");
    assert!(h.get_by_role_and_label(Role::TextInput, "Text to display:").accesskit_node().is_disabled());
    typed(&mut h, "https://example.com");
    press(&mut h, "OK");
    assert_eq!((body_text(h.state()).trim(), link_at(&h, 0).as_deref()), ("one\ntwo", Some("https://example.com")));
}

/// The menu of a link changes, follows, copies and removes it.
#[test]
fn the_menu_on_a_link_is_about_the_link() {
    let mut a = app("See the manual here");
    a.run("select.text", json!({"text": "the manual"})).unwrap();
    a.run("insert.link", json!({"url": "https://example.com/a"})).unwrap();
    a.session.sel = Selection::caret(Pos::body(0, 0));
    let mut h = harness(a);
    frames(&mut h, 5);
    let plain = on_page(&mut h, 2);
    right_click(&mut h, plain);
    assert!(h.query_by_label_contains("Link…").is_some() && h.query_by_label("Remove Hyperlink").is_none(), "plain text");
    h.key_press(Key::Escape);
    frames(&mut h, 3);
    let link = on_page(&mut h, 9);
    right_click(&mut h, link);
    h.get_by_label("Open Hyperlink").click();
    frames(&mut h, 1);
    let opened = h.state().canvas.open_url.is_some()
        || h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url == "https://example.com/a"));
    assert!(opened, "{:?}", h.output().platform_output.commands);
    frames(&mut h, 3);
    right_click(&mut h, link);
    h.get_by_label("Copy Hyperlink").click();
    h.step();
    let copied = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "https://example.com/a"));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    frames(&mut h, 3);
    right_click(&mut h, link);
    h.get_by_label_contains("Remove Hyperlink").click();
    frames(&mut h, 3);
    assert_eq!((link_at(&h, 4), link_at(&h, 13)), (None, None), "all of it");
}

/// A picture linked from its menu, in line with the text and floating: pointing at it shows where the
/// link goes, and Ctrl/⌘+click goes there.
#[test]
fn a_picture_linked_from_its_menu_shows_and_follows_its_link() {
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    let data = doc4me_engine::cmd::insert::base64_encode(&encode_format(&image::DynamicImage::ImageRgba8(img), image::ImageFormat::Png).unwrap());
    for floating in [false, true] {
        let mut a = app("");
        a.run("text.insert", json!({"text": "Text before the picture "})).unwrap();
        a.run("select.text", json!({"text": "before"})).unwrap();
        a.run("insert.bookmark", json!({"name": "Spot"})).unwrap();
        a.run("caret.docEnd", json!({})).unwrap();
        a.run("insert.picture", json!({"data": data, "width": 160})).unwrap();
        if floating {
            a.run("arrange.wrap", json!({"wrap": "inFrontOfText"})).unwrap();
        }
        let pos = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
        a.session.sel = Selection::caret(Pos::body(0, 0));
        let mut h = harness(a);
        frames(&mut h, 6);
        let r = h.state_mut().session.layout().object(&pos, 0).unwrap().rect;
        let at = page_to_screen(h.state_mut(), 0, r.x + r.w / 2.0, r.y + r.h / 2.0).unwrap();
        right_click(&mut h, at);
        h.get_by_label_contains("Link…").click();
        frames(&mut h, 4);
        assert_eq!(form(&h).text, "<<Selection in document>>", "{floating}");
        typed(&mut h, "https://example.com/picture");
        press(&mut h, "OK");
        let link = h.state().session.doc.para_at(&pos).and_then(|p| p.props_of_char(pos.off).link.clone());
        assert_eq!(link.as_deref(), Some("https://example.com/picture"), "{floating}");
        h.event(Event::PointerMoved(at + egui::vec2(1.0, 0.0)));
        frames(&mut h, 8);
        assert!(h.query_all_by_label_contains("https://example.com/picture").next().is_some(), "{floating}: the tip");

        h.state_mut().run("insert.link", json!({"bookmark": "Spot"})).unwrap();
        frames(&mut h, 2);
        for pressed in [true, false] {
            let press = Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::COMMAND };
            h.event_modifiers(press, Modifiers::COMMAND);
            h.step();
        }
        frames(&mut h, 3);
        let s = &h.state().session;
        let (start, _) = doc4me_engine::cmd::insert::bookmark_range(&s.doc, "Spot").unwrap();
        assert!(s.sel.is_collapsed() && s.sel.focus.path == start.path, "{floating}: {:?}", s.sel);
        assert!(s.sel.focus.off >= 5 && s.sel.focus.off <= start.off, "{floating}: the caret is at the bookmark: {:?}", s.sel);
    }
}
