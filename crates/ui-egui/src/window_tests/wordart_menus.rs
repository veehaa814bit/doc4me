use super::*;
use crate::WordApp;
use doc4me_engine::Session;
use serde_json::json;

/// A caret in a text box formats the box's whole text, so its outline is read from the box's
/// start; back in the body, the body text's (none here).
#[test]
fn a_caret_in_a_text_box_reads_the_boxs_outline() {
    let mut a = WordApp::new(Session::new(doc4me_doc::Document::from_text("Body")), crate::Services::default());
    a.run("insert.textBox", json!({"text": "Boxed words"})).unwrap();
    a.run("format.textEffects", json!({"outline": {"color": "00B050", "width": 2.25}})).unwrap();
    assert_eq!(current_outline(&a), Rgb::parse("00B050").map(|c| (c, 2.25)));
    a.run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 2)})).unwrap();
    assert_eq!(current_outline(&a), None, "the body text has no outline");
}

/// The Weight menu is about the selected text, not the document's first: its weight is marked, and
/// a new one keeps its colour and leaves the other paragraphs alone.
#[test]
fn the_weight_menu_reads_and_keeps_the_selected_texts_outline() {
    use crate::window_rig::{BuildApp as _, builder, frames};
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    let rgb = |h: &str, w: f32| Rgb::parse(h).map(|c| (c, w));
    let mut a = WordApp::new(Session::new(doc4me_doc::Document::from_text("Red line\nBlue line")), crate::Services::default());
    for (text, color, width) in [("Red line", "C00000", 1.0), ("Blue line", "1F4E79", 3.0)] {
        a.run("select.text", json!({"text": text})).unwrap();
        a.run("format.textEffects", json!({"outline": {"color": color, "width": width}})).unwrap();
    }
    assert_eq!(current_outline(&a), rgb("1F4E79", 3.0));
    let mut h = builder().with_size(egui::vec2(1500.0, 1000.0)).build_app(a);
    frames(&mut h, 4);
    for (role, name) in [(Role::Button, "Text Effects and Typography"), (Role::MenuItem, "Text Outline"), (Role::MenuItem, "Weight")] {
        h.query_all_by_role_and_label(role, name).next().unwrap_or_else(|| panic!("{name}")).click();
        frames(&mut h, 4);
    }
    let mark = |h: &crate::window_rig::Window, name: &str| h.get_by_role_and_label(Role::RadioButton, name).accesskit_node().toggled();
    assert_eq!((mark(&h, "3 pt"), mark(&h, "1 pt")), (Some(Toggled::True), Some(Toggled::False)));
    h.get_by_role_and_label(Role::RadioButton, "6 pt").click();
    frames(&mut h, 3);
    let of = |para: usize| {
        let p = h.state().session.doc.para_at(&doc4me_doc::Pos::body(para, 0)).unwrap();
        p.props_of_char(0).text_effects.as_deref().and_then(|fx| fx.outline).and_then(|o| o.color.map(|c| (c, o.width)))
    };
    assert_eq!((of(0), of(1)), (rgb("C00000", 1.0), rgb("1F4E79", 6.0)));
}
