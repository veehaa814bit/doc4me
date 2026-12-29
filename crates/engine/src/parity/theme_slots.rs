//! Text set in theme font slots follows the theme, a font chosen by name leaves it, and the cells
//! and turned pictures of other programs' files keep what those files say.

use doc4me_doc::props::ThemeFont;
use doc4me_doc::{Block, Document, Pos, Table};
use serde_json::json;

use crate::Session;

/// One paragraph in the theme's body font by slot and one in a font by name.
fn themed() -> Session {
    let mut d = Document::from_text("ข้อความตามธีม\nชื่อฟอนต์ตรง");
    d.settings.theme_script_fonts.minor_cs = "Cordia New".into();
    d.settings.minor_font = "Tahoma".into();
    let (first, second) = (Pos::body(0, 0), Pos::body(1, 0));
    let end = |d: &Document, at: &Pos| Pos { off: d.para_at(at).unwrap().len(), ..at.clone() };
    let to = end(&d, &first);
    d.format_range(&first, &to, &|c| {
        (c.font, c.font_ascii_theme, c.font_hansi_theme) = (Some("Tahoma".into()), Some(ThemeFont::MinorHAnsi), Some(ThemeFont::MinorHAnsi));
        (c.font_cs, c.font_cs_theme) = (Some("Cordia New".into()), Some(ThemeFont::MinorBidi));
    })
    .unwrap();
    let to = end(&d, &second);
    d.format_range(&second, &to, &|c| c.set_font(Some("Tahoma".into()))).unwrap();
    Session::new(d)
}

fn font(s: &Session, para: usize) -> (Option<String>, Option<ThemeFont>) {
    let c = &s.doc.para_at(&Pos::body(para, 0)).unwrap().runs[0].props;
    (c.font.clone(), c.font_ascii_theme)
}

#[test]
fn new_theme_fonts_reach_text_in_theme_slots_and_no_other() {
    let mut s = themed();
    s.run("design.themeFonts", &json!({"heading": "Verdana", "body": "Georgia"})).unwrap();
    assert_eq!(font(&s, 0), (Some("Georgia".into()), Some(ThemeFont::MinorHAnsi)));
    assert_eq!(font(&s, 1), (Some("Tahoma".into()), None));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(font(&s, 0), (Some("Tahoma".into()), Some(ThemeFont::MinorHAnsi)));
}

#[test]
fn a_font_chosen_by_name_leaves_the_theme() {
    let mut s = themed();
    s.run("select.all", &json!({})).unwrap();
    // Even the font the slots name: it was chosen, and stays when the theme changes.
    s.run("format.font", &json!({"name": "Tahoma"})).unwrap();
    let c = s.doc.para_at(&Pos::body(0, 0)).unwrap().runs[0].props.clone();
    assert_eq!((c.font_ascii_theme, c.font_hansi_theme, c.font_cs_theme), (None, None, None));
    assert_eq!((c.font.as_deref(), c.font_cs.as_deref()), (Some("Tahoma"), Some("Tahoma")));
    s.run("design.themeFonts", &json!({"heading": "Verdana", "body": "Georgia"})).unwrap();
    assert_eq!(font(&s, 0), (Some("Tahoma".into()), None));
}

/// The margins a cell leaves to the table are the table's, also after the table's change; Cell
/// Options shows them, and gives the cell all four.
#[test]
fn cell_options_show_and_replace_partial_margins() {
    let mut table = Table::new(1, 1, 200.0);
    table.props.cell_margins = Some([1.0, 2.0, 3.0, 4.0]);
    table.rows[0].cells[0].props.partial_margins = Some([None, Some(9.0), None, None]);
    let mut d = Document::from_text("หลังตาราง");
    d.body.insert(0, std::sync::Arc::new(Block::Table(table)));
    let mut s = Session::new(d);
    s.sel = crate::Selection::caret(Pos { story: doc4me_doc::StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 0, 0]), off: 0 });
    let read = s.run("table.cellOptions", &json!({})).unwrap();
    assert_eq!((&read["top"], &read["left"], &read["right"], &read["sameAsTable"]), (&json!(1.0), &json!(9.0), &json!(4.0), &json!(false)));
    let margins = |s: &Session| {
        let c = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path(vec![0])).unwrap().rows[0].cells[0].props.clone();
        (c.margins, c.partial_margins)
    };
    s.run("table.cellOptions", &json!({"top": 5.0})).unwrap();
    assert_eq!(margins(&s), (Some([5.0, 9.0, 3.0, 4.0]), None));
    s.run("table.cellOptions", &json!({"sameAsTable": true})).unwrap();
    assert_eq!(margins(&s), (None, None));
}
