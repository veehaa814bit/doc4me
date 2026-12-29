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
