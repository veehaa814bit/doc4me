//! The page's shortcut menu: its rows follow what was right-clicked.

use doc4me_doc::props::TextDirection;
use doc4me_doc::{Document, Pos, StoryRef};
use doc4me_engine::cmd::objects;
use doc4me_engine::{Selection, Session};
use egui::Pos2;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use crate::WordApp;
use crate::canvas::page_to_screen;
use crate::canvas::window_canvas_markup::{add_heading, caret_point, menu_entry, pick, right_click, toc_window, window};
use crate::context_rows::{TablePick, table_pick};
use crate::window_rig::Window as H;

fn app(text: &str) -> WordApp {
    WordApp::new(Session::new(Document::from_text(text)), crate::Services::default())
}

/// A window with a table of 2 rows and 3 columns, the caret in its first cell.
fn table_window() -> H {
    let mut a = app("");
    a.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
    window(a)
}

/// Where the cell at `row`, `col` of the table is on screen.
fn cell(h: &mut H, row: u32, col: u32) -> Pos2 {
    let path = h
        .state()
        .session
        .doc
        .para_paths(StoryRef::Body)
        .into_iter()
        .find(|p| p.cell().is_some_and(|(_, r, c)| (r, c) == (row as usize, col as usize)));
    caret_point(h, &Pos { story: StoryRef::Body, path: path.expect("the cell's paragraph"), off: 0 })
}

/// Where the object at `pos` is on screen.
fn object(h: &mut H, pos: &Pos) -> Pos2 {
    let layout = h.state_mut().session.layout();
    let rect = layout.object(pos, 0).expect("laid out").rect;
    let page = layout.caret(pos).map_or(0, |c| c.page);
    page_to_screen(h.state_mut(), page, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0).expect("on screen")
}

fn has(h: &H, present: &[&str], absent: &[&str]) {
    for label in present {
        assert!(menu_entry(h, label).is_some(), "{label} is in the menu");
    }
    for label in absent {
        assert!(menu_entry(h, label).is_none(), "{label} isn't in the menu");
    }
}

fn table(h: &H) -> &doc4me_doc::Table {
    h.state().session.doc.body.iter().find_map(|b| b.as_table()).expect("the table")
}

#[test]
fn the_rows_of_text_a_contents_entry_and_a_shape() {
    let mut a = app("Bold\nTarget");
    a.run("select.text", json!({"text": "Bold"})).unwrap();
    a.run("edit.copy", json!({})).unwrap();
    let mut h = window(a);
    let at = caret_point(&mut h, &Pos::body(1, 6));
    right_click(&mut h, at);
    has(&h, &["Paste", "Keep Text Only", "Merge Formatting", "Paste Special…"], &["Update Field", "Wrap Text", "Table Properties…"]);
    pick(&mut h, &["Keep Text Only"]);
    assert_eq!(crate::window_app::body_text(h.state()), "Bold\nTargetBold");

    let (mut h, entry) = toc_window();
    add_heading(&mut h, "Fresh heading");
    let at = caret_point(&mut h, &Pos::body(entry, 2));
    right_click(&mut h, at);
    has(&h, &["Update Field", "Remove Table of Contents"], &["Format Shape…", "Wrap Text"]);
    pick(&mut h, &["Remove Table of Contents"]);
    let left = h.state().session.doc.body.iter().filter_map(|b| b.as_para()).any(|p| p.props.style.as_deref() == Some("TOC1"));
    assert!(!left, "the table of contents went");

    let mut a = app("");
    a.run("text.insert", json!({"text": "Text before the shape "})).unwrap();
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    let pos = objects::selected(&a.session).unwrap().0;
    a.session.view.object_pane = false;
    let mut h = window(a);
    let at = object(&mut h, &pos);
    right_click(&mut h, at);
    has(&h, &["Format Shape…", "Wrap Text", "Insert Caption…"], &["Update Field", "Change Picture…"]);
    pick(&mut h, &["Format Shape…"]);
    assert!(h.state().session.view.object_pane && !h.state().session.view.format_pane, "the row opens the shape's pane");
}

/// A picture in a table cell gets a Figure caption, in that cell, and has the cell's rows too.
#[test]
fn a_caption_from_a_picture_in_a_cell_is_a_figure() {
    let mut a = app("");
    a.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
    a.run("insert.icon", json!({"id": "sun"})).unwrap();
    let pos = objects::selected(&a.session).expect("the picture is selected").0;
    let mut h = window(a);
    let at = object(&mut h, &pos);
    right_click(&mut h, at);
    assert!(objects::object_selection(&h.state().session).is_some(), "the right-click selected the picture");
    has(&h, &["Insert Caption…", "Wrap Text", "Table Properties…"], &[]);
    pick(&mut h, &["Insert Caption…"]);
    crate::window_rig::frames(&mut h, 3);
    h.get_by_label("OK").click();
    crate::window_rig::frames(&mut h, 3);
    let (tp, r, c) = pos.path.cell().unwrap();
    let t = h.state().session.doc.table(StoryRef::Body, &tp).unwrap();
    let paras: Vec<String> = t.rows[r].cells[c].blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect();
    assert!(paras.iter().any(|p| p.starts_with("Figure 1")), "{paras:?}");
}

#[test]
fn the_rows_of_a_cell_and_of_the_whole_table() {
    let mut h = table_window();
    let at = cell(&mut h, 1, 2);
    right_click(&mut h, at);
    assert_eq!(h.state().session.sel.focus.path.cell().map(|(_, r, c)| (r, c)), Some((1, 2)), "the caret moved to the cell");
    has(&h, &["Split Cells…", "Text Direction", "Table Properties…"], &["Merge Cells", "Distribute Rows", "AutoFit", "Insert Caption…"]);
    let depth = h.state().session.undo_depth();
    pick(&mut h, &["Delete", "Delete Table"]);
    assert!(h.state().session.doc.body.iter().all(|b| b.as_table().is_none()));
    assert_eq!(h.state().session.undo_depth(), depth + 1);

    let mut h = table_window();
    h.state_mut().run("table.selectTable", json!({})).unwrap();
    let at = cell(&mut h, 1, 1);
    right_click(&mut h, at);
    assert_eq!(table_pick(&h.state().session), Some(TablePick::Table), "a right-click on the selected table keeps it");
    has(&h, &["Distribute Rows", "Distribute Columns", "AutoFit", "Insert Caption…", "Table Properties…"], &["Split Cells…", "Merge Cells"]);
    pick(&mut h, &["Table Properties…"]);
    assert!(h.state().dialog.is_some(), "the row opens the dialog");
}

/// A right-click on one of a column's selected cells keeps them, and one on another cell doesn't.
#[test]
fn a_right_click_keeps_selected_cells_only_on_them() {
    let mut h = table_window();
    h.state_mut().run("table.selectColumn", json!({})).unwrap();
    let at = cell(&mut h, 1, 0);
    right_click(&mut h, at);
    assert_eq!(table_pick(&h.state().session), Some(TablePick::Columns));
    has(&h, &["Merge Cells", "Distribute Rows", "Distribute Columns", "Text Direction"], &["Split Cells…", "AutoFit"]);
    let depth = h.state().session.undo_depth();
    pick(&mut h, &["Text Direction"]);
    assert_eq!(h.state().session.undo_depth(), depth + 1);
    let dir = |r: usize, c: usize| table(&h).rows[r].cells[c].props.text_direction;
    assert_eq!(
        [dir(0, 0), dir(1, 0), dir(0, 1), dir(1, 2)],
        [TextDirection::Down, TextDirection::Down, TextDirection::Horizontal, TextDirection::Horizontal]
    );
    // Between the first and the last selected cell in the text, but not one of them.
    let at = cell(&mut h, 0, 2);
    right_click(&mut h, at);
    assert!(h.state().session.selected_table_cells().is_none(), "the column is no longer selected");
    assert_eq!(h.state().session.sel.focus.path.cell().map(|(_, r, c)| (r, c)), Some((0, 2)));
    has(&h, &["Split Cells…"], &["Merge Cells"]);
}

#[test]
fn what_of_a_table_is_picked() {
    let mut s = Session::new(Document::new());
    assert_eq!(table_pick(&s), None);
    s.run("insert.table", &json!({"rows": 2, "cols": 3})).unwrap();
    assert_eq!(table_pick(&s), Some(TablePick::Cell), "the caret in a cell");
    let start = s.sel.focus.clone();
    for (command, picked) in [
        ("table.selectCell", TablePick::Cell),
        ("table.selectRow", TablePick::Rows),
        ("table.selectColumn", TablePick::Columns),
        ("table.selectTable", TablePick::Table),
    ] {
        s.set_selection(Selection::caret(start.clone()));
        s.run(command, &json!({})).unwrap();
        assert_eq!(table_pick(&s), Some(picked), "{command}");
    }
    let other = s.doc.para_paths(StoryRef::Body).into_iter().find(|p| p.cell().is_some_and(|(_, r, c)| (r, c) == (0, 1))).unwrap();
    s.set_selection(Selection { anchor: start, focus: Pos { story: StoryRef::Body, path: other, off: 0 } });
    assert_eq!(table_pick(&s), Some(TablePick::Cells), "from one cell into another");
}

/// A link in a footnote shows its own tip while the caret is in the body, and not the tracked
/// insertion's over it.
#[test]
fn a_link_tip_comes_before_the_tracked_changes() {
    let mut a = app("Body text");
    a.run("caret.docEnd", json!({})).unwrap();
    a.run("review.trackChanges", json!({"value": true})).unwrap();
    a.run("references.footnote", json!({})).unwrap();
    a.run("text.insert", json!({"text": "Note link"})).unwrap();
    let note = a.session.sel.focus.clone();
    let word = a.session.doc.para_at(&note).unwrap().text.find("link").unwrap();
    let at = |off: usize| json!({"story": note.story, "path": [0], "off": off});
    a.run("select.range", json!({"anchor": at(word), "focus": at(word + 4)})).unwrap();
    a.run("insert.link", json!({"url": "https://example.com/note"})).unwrap();
    a.run("caret.set", json!({"pos": {"block": 0, "off": 2}})).unwrap();
    a.run("view.zoom", json!({"value": 40})).unwrap();
    let mut h = window(a);
    let at = |h: &mut H, off: usize| caret_point(h, &Pos { off, ..note.clone() });
    let link = at(&mut h, word + 2);
    h.event(egui::Event::PointerMoved(link));
    crate::window_rig::frames(&mut h, 4);
    assert!(h.query_all_by_label_contains("https://example.com/note").next().is_some(), "the footnote's link shows its tip");
    assert!(h.query_all_by_label_contains("Inserted").next().is_none(), "not the tracked insertion's too");
    let plain = at(&mut h, word - 3);
    h.event(egui::Event::PointerMoved(plain));
    crate::window_rig::frames(&mut h, 4);
    assert!(h.query_all_by_label_contains("Inserted").next().is_some(), "beside the link the insertion has its tip");
}

/// Selected Thai digits can go back to 0–9 from the menu; text without one isn't offered it.
#[test]
fn selected_thai_digits_go_back_to_arabic() {
    for (word, offered) in [("๒๕๖๙", true), ("ฉบับ", false)] {
        let mut a = app("ฉบับ ๒๕๖๙ จบ");
        a.run("select.text", json!({"text": word})).unwrap();
        let mut h = window(a);
        let mut at = h.state().session.sel.ordered().0;
        at.off += "๒".len();
        let p = caret_point(&mut h, &at);
        right_click(&mut h, p);
        if !offered {
            has(&h, &["Cut"], &["Convert to Arabic Digits"]);
            continue;
        }
        pick(&mut h, &["Convert to Arabic Digits"]);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body).trim(), "ฉบับ 2569 จบ");
    }
}
