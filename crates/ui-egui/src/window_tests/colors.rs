use super::*;
use crate::WordApp;
use doc4me_engine::Session;
use serde_json::json;

/// Text selected inside a paragraph is what Shading changes, so Current must not report the
/// paragraph's shading for it.
#[test]
fn partial_selection_reads_the_text_shading_not_the_paragraph() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("hello world")), crate::Services::default());
    let at = app.session.sel.focus.clone();
    app.session.doc.para_mut(at.story, &at.path).unwrap().props.shading = Some(Rgb(0xAA, 0xAA, 0xAA));
    let mut end = at.clone();
    end.off = 5;
    app.session.sel = doc4me_engine::Selection { anchor: at, focus: end };
    let shading = Target::cmd("para.shading");
    assert_eq!(current_of(&mut app, &shading), None, "the text has no shading, whatever its paragraph has");
    let _ = app.session.run("format.shading", &json!({"color": "112233"}));
    assert_eq!(current_of(&mut app, &shading), Some(Rgb(0x11, 0x22, 0x33)), "the selected run's shading");
}

/// In a table cell Shading shades the cell, so Current reads the cell and not its paragraph.
#[test]
fn shading_in_a_table_cell_reads_the_cells_shading() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.session.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    let shading = Target::cmd("para.shading");
    assert_eq!(current_of(&mut app, &shading), None, "no shading yet");
    app.session.run("para.shading", &json!({"color": "112233"})).unwrap();
    assert_eq!(current_of(&mut app, &shading), Some(Rgb(0x11, 0x22, 0x33)), "the caret's cell");
    assert_eq!(current_of(&mut app, &shading), current_of(&mut app, &Target::cmd("table.shading")), "as Table Design's Shading reads it");
}
