//! The box about missing fonts that can be downloaded.

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

use super::*;
use crate::window_app::harness;
use crate::window_rig::{BuildApp as _, Window, builder, frames};

/// Aptos is installed here: nothing is missing, so there is nothing to tell.
fn aptos_installed() -> bool {
    doc4me_fonts::FontDb::global().families().iter().any(|f| f.eq_ignore_ascii_case("Aptos"))
}

/// Text in Aptos and Aptos Display, one download of Microsoft's, and in a font nobody has; opened from a file when `opened`.
fn app(opened: bool) -> WordApp {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    for (font, text) in [("Aptos", "Lanterns"), ("Aptos Display", "Quay"), ("Doc4Me Nowhere Face", "Harbour")] {
        a.session.run("format.font", &json!({"name": font})).unwrap();
        a.session.run("text.insert", &json!({"text": text})).unwrap();
        a.session.run("text.newParagraph", &json!({})).unwrap();
    }
    if opened {
        a.session.path = Some("letter.docx".into());
    }
    a.tell_about_font_downloads();
    a
}

fn listed(h: &Window) -> Option<usize> {
    match &h.state().dialog {
        Some(Dialog::FontDownload { fonts, .. }) => Some(fonts.len()),
        _ => None,
    }
}

/// A document opened from a file is told about once: its fonts of one download in one row, the font nobody gives away
/// not at all. A download opens the publisher's page and says so.
#[test]
fn an_opened_document_is_told_about_once() {
    if aptos_installed() {
        return;
    }
    let mut h = harness(app(true));
    frames(&mut h, 4);
    assert_eq!(listed(&h), Some(2));
    assert!(h.query_by_label("Aptos, Aptos Display").is_some(), "one row for one download");
    assert!(h.query_by_label_contains("Nowhere Face").is_none());
    let notice = "Check your browser for the font download page.";
    assert!(h.query_by_label(notice).is_none());
    h.get_by_role_and_label(Role::Link, "Download from Microsoft").click();
    let mut opened = false;
    for _ in 0..4 {
        h.step();
        opened |= h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url.contains("microsoft.com")));
    }
    assert!(opened, "the page is opened");
    assert_eq!(h.get_by_label(notice).accesskit_node().live(), egui::accesskit::Live::Polite);
    assert_eq!(listed(&h), Some(2), "the box stays for the next step");
    h.query_all_by_role_and_label(Role::Button, "Close").last().unwrap().click();
    frames(&mut h, 8);
    assert_eq!(listed(&h), None, "closed, it stays closed for this document");
    assert!(h.state().ui.font_download_notice, "closing alone keeps the box on");
}

/// Nothing comes up for a new document, one a script opened, where the host didn't ask for the box, or after "Don't show this again".
#[test]
fn the_box_keeps_quiet() {
    if aptos_installed() {
        return;
    }
    let quiet = |a: WordApp, why: &str| {
        let mut h = harness(a);
        frames(&mut h, 4);
        assert_eq!(listed(&h), None, "{why}");
    };
    quiet(app(false), "a new document's fonts are Doc4Me's choice");
    let mut a = app(true);
    let id = a.session.document_id();
    skip(&mut a, id);
    skip(&mut a, id);
    assert_eq!(a.font_notice_seen, vec![id]);
    quiet(a, "opened by a script");
    let mut a = app(true);
    a.font_notices = false;
    quiet(a, "not asked for");
    let mut h = harness(app(true));
    frames(&mut h, 4);
    h.get_by_label("Don't show this again").click();
    frames(&mut h, 3);
    assert!(!h.state().ui.font_download_notice);
    quiet(
        {
            let mut a = app(true);
            a.ui.font_download_notice = false;
            a
        },
        "turned off",
    );
}

/// It waits for an open dialog, and opens by hand with what there is to say.
#[test]
fn the_box_waits_and_opens_by_hand() {
    if aptos_installed() {
        return;
    }
    let mut a = app(true);
    a.run("ui.dialog", json!({"name": "wordCount"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    assert_eq!(h.state().dialog.as_ref().map(Dialog::name), Some("wordCount"));
    h.state_mut().dialog = None;
    frames(&mut h, 4);
    assert_eq!(listed(&h), Some(2));
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Lanterns")), Default::default());
    a.run("select.all", json!({})).unwrap();
    a.run("format.font", json!({"name": "Doc4Me Nowhere Face"})).unwrap();
    a.run("ui.dialog", json!({"name": "fontDownload"})).unwrap();
    let mut h = harness(a);
    frames(&mut h, 4);
    assert!(h.query_by_label("No downloadable fonts are listed for this document.").is_some());
}

/// As many downloads as the box lists, one of them a very long unbroken name, in a short and in a very short window: the
/// list scrolls, so the opt-out and Close stay on the screen, and the links stay in the box.
#[test]
fn a_long_list_leaves_close_on_the_screen() {
    let row = |i: usize| Row {
        font: if i == 3 { "Unbroken".repeat(30) } else { format!("Font {i}") },
        shown_as: vec!["Carlito".into()],
        publisher: format!("Publisher {i}"),
        url: Some(format!("https://example.com/{i}")),
        restricted: i.is_multiple_of(2),
    };
    for height in [600.0, 420.0] {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Lanterns")), Default::default());
        a.dialog = Some(Dialog::FontDownload { fonts: (0..LISTED).map(row).collect(), dont_show: false, requested: true });
        let mut h = builder().with_size(egui::vec2(900.0, height)).build_app(a);
        frames(&mut h, 6);
        let screen = h.ctx.content_rect();
        for label in ["Don't show this again", "Close"] {
            let at = h.query_all_by_label(label).last().unwrap().rect();
            assert!(screen.contains_rect(at), "{height}: {label} at {at:?}");
        }
        let link = h.get_by_role_and_label(Role::Link, "Download from Publisher 0").rect();
        assert!(screen.contains_rect(link), "{height}: {link:?}");
    }
}

/// No more documents are remembered than the limit, the latest among them.
#[test]
fn only_so_many_documents_are_remembered() {
    let mut a = app(false);
    let more = REMEMBERED as u64 + 50;
    (0..more).for_each(|id| skip(&mut a, id));
    assert_eq!((a.font_notice_seen.len(), a.font_notice_seen.last()), (REMEMBERED, Some(&(more - 1))));
}
