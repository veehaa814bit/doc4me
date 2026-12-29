use crate::WordApp;
use crate::window_rig::BuildApp as _;
use serde_json::json;

pub(crate) fn harness(a: WordApp) -> egui_kittest::Harness<'static, WordApp> {
    crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).build_app(a)
}

/// Showing the pane leaves a shape with dimensions outside the NumberField range alone.
#[test]
fn format_shape_pane_leaves_out_of_range_layout_alone() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("picture.size", json!({"width": 2500.0, "lockAspect": false})).unwrap();
    let (doc, depth) = (a.session.doc.clone(), a.session.undo_depth());
    a.run("view.formatShapePane", json!({"value": true})).unwrap();
    let mut h = harness(a);
    h.run_steps(4);
    assert_eq!(h.state().session.undo_depth(), depth, "opening pane does not mutate size");
    assert!(h.state().session.doc == doc);
}
