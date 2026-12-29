use crate::Services;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use doc4me_engine::Session;
use serde_json::json;

pub(crate) fn app() -> WordApp {
    WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default())
}

pub(crate) fn options_frames(h: &mut egui_kittest::Harness<'static, WordApp>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

/// The Agents page names itself once.
#[test]
fn agents_page_has_one_heading() {
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "agents"})).unwrap();
    let mut h = crate::window_rig::builder().build_app(a);
    options_frames(&mut h, 3);
    use egui_kittest::kittest::NodeT;
    // The nav entry is a list item; every other node that carries the name is a title.
    let titles = h.query_all_by_label("Agents").filter(|n| n.accesskit_node().role() != egui::accesskit::Role::ListItem).count();
    assert_eq!(titles, 2, "the page's group and its title, no second heading");
}

/// An empty Initials box paints the initials it falls back to.
#[test]
fn empty_initials_box_paints_the_default_initials() {
    fn painted(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|c| walk(c, out)),
                _ => {}
            }
        }
        shapes.iter().for_each(|c| walk(&c.shape, out));
    }
    let shown = || {
        let mut a = app();
        a.session.author = "Zora Quentin".into();
        a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "general"})).unwrap();
        let mut h = crate::window_rig::builder().build_app(a);
        options_frames(&mut h, 3);
        let mut texts = Vec::new();
        painted(&h.output().shapes, &mut texts);
        texts
    };
    assert!(shown().iter().any(|t| t == "ZQ"), "empty box paints the default initials");
}
