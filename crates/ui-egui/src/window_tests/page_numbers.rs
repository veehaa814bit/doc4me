//! Insert › Page Number › Format Page Numbers…: the section's number format and where it starts.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::WordApp;
use crate::window_app::harness;

type Rig = egui_kittest::Harness<'static, WordApp>;

/// Two sections; the second one's footer shows its page number.
fn two_sections() -> Rig {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("text.insert", json!({"text": "Front"})).unwrap();
    a.run("layout.break", json!({"kind": "nextPage"})).unwrap();
    a.run("text.insert", json!({"text": "Body"})).unwrap();
    a.run("insert.pageNumber", json!({"position": "bottom"})).unwrap();
    let mut h = harness(a);
    h.run_steps(3);
    h
}

fn footer(h: &mut Rig) -> String {
    let layout = h.state_mut().session.layout();
    let mut out = String::new();
    for item in layout.pages.get(1).map(|p| p.footer.as_slice()).unwrap_or_default() {
        if let doc4me_layout::Placed::Lines { para, .. } = item {
            out.extend(para.shown.iter().map(|s| s.1.as_str()));
        }
    }
    out
}

fn open(h: &mut Rig) {
    h.state_mut().run("layout.pageNumberFormat", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(crate::dialogs::Dialog::name), Some("pageNumbers"));
}

fn type_start(h: &mut Rig, text: &str) {
    h.get_by_role_and_label(Role::TextInput, "Start at:").focus();
    h.run_steps(2);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

fn ok(h: &mut Rig) {
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
}

fn start(h: &Rig) -> Option<u32> {
    h.state().session.doc.last_section.page_num_start
}

#[test]
fn typing_a_start_chooses_it_and_the_footer_follows() {
    let mut h = two_sections();
    assert_eq!(footer(&mut h), "2");
    open(&mut h);
    type_start(&mut h, "5");
    ok(&mut h);
    assert_eq!((start(&h), footer(&mut h)), (Some(5), "5".into()));

    // In the numbers' own format, which the field shows them in.
    h.state_mut().run("layout.pageNumberFormat", json!({"format": "lowerRoman", "start": null})).unwrap();
    open(&mut h);
    type_start(&mut h, "iv");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Start at:").value().as_deref(), Some("iv"));
    ok(&mut h);
    assert_eq!((start(&h), footer(&mut h)), (Some(4), "iv".into()));

    // Going through the field, and Escape, leave the pages numbering on.
    h.state_mut().run("layout.pageNumberFormat", json!({"format": "decimal", "start": null})).unwrap();
    open(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Start at:").focus();
    h.run_steps(2);
    ok(&mut h);
    assert_eq!((start(&h), footer(&mut h)), (None, "2".into()));
    open(&mut h);
    type_start(&mut h, "5");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert_eq!(start(&h), None);

    // Continue wins over the number typed before it.
    h.state_mut().run("layout.pageNumberFormat", json!({"start": 7})).unwrap();
    open(&mut h);
    type_start(&mut h, "9");
    h.get_by_role_and_label(Role::RadioButton, "Continue from previous section").click();
    h.run_steps(2);
    ok(&mut h);
    assert_eq!((start(&h), footer(&mut h)), (None, "2".into()));
}

/// OK with nothing changed keeps the numbering, whatever a document brought: a start of zero, a
/// high one, a format the list doesn't offer.
#[test]
fn an_untouched_dialog_keeps_the_numbering() {
    let mut h = two_sections();
    for params in [
        json!({"format": "decimal", "start": 0}),
        json!({"format": "decimal", "start": 100_000}),
        json!({"format": "hebrew1", "start": 3}),
        json!({"format": "thaiNumbers", "start": null}),
    ] {
        h.state_mut().run("layout.pageNumberFormat", params.clone()).unwrap();
        let before = h.state().session.doc.last_section.clone();
        open(&mut h);
        ok(&mut h);
        assert_eq!(h.state().session.doc.last_section, before, "{params}");
    }
}

/// The menu's row opens it for the section whose header is being edited.
#[test]
fn it_shows_the_section_being_edited() {
    let mut h = two_sections();
    h.state_mut().run("layout.pageNumberFormat", json!({"format": "upperRoman", "start": 3})).unwrap();
    h.state_mut().run("caret.docStart", json!({})).unwrap();
    open(&mut h);
    let Some(crate::dialogs::Dialog::Layout(d)) = &h.state().dialog else { panic!("{:?}", h.state().dialog) };
    let shown = serde_json::to_value(&**d).unwrap();
    assert_eq!((&shown["format"], &shown["continues"]), (&json!("decimal"), &json!(true)));
}
