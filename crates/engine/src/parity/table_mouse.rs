use super::*;
use serde_json::json;

fn table_session(rows: usize, cols: usize) -> Session {
    let mut s = Session::new(Document::new());
    s.run("insert.table", &json!({"rows": rows, "cols": cols})).unwrap();
    s
}

fn table_path(s: &Session) -> Path {
    Path(vec![s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32])
}

fn first_table(s: &Session) -> Table {
    s.doc.body.iter().find_map(|b| b.as_table()).cloned().unwrap()
}

fn cell_pos(s: &Session, r: usize, c: usize) -> Pos {
    let mut path = table_path(s).0;
    path.extend([r as u32, c as u32, 0]);
    Pos { story: StoryRef::Body, path: Path(path), off: 0 }
}

/// Type "r{row}c{cell}" into every cell.
fn fill(s: &mut Session) {
    let t = first_table(s);
    for (r, row) in t.rows.iter().enumerate() {
        for c in 0..row.cells.len() {
            s.sel = Selection::caret(cell_pos(s, r, c));
            s.run("text.insert", &json!({"text": format!("r{r}c{c}")})).unwrap();
        }
    }
}

fn para(s: &Session, r: usize, c: usize) -> doc4me_doc::Paragraph {
    s.doc.para(StoryRef::Body, &cell_pos(s, r, c).path).cloned().unwrap()
}

fn bold(s: &Session, r: usize, c: usize) -> bool {
    let p = para(s, r, c);
    if p.is_empty() { p.mark.bold == Some(true) } else { p.run_ranges().all(|(_, ch)| ch.bold == Some(true)) }
}

/// Toggling a format on a selected table column follows the first character in document order.
#[test]
fn toggle_on_a_selected_table_column_follows_first_character() {
    let toggled = |bold_row: usize| -> Vec<bool> {
        let mut s = table_session(3, 3);
        fill(&mut s);
        let p = cell_pos(&s, bold_row, 1);
        s.sel = Selection { anchor: p.clone(), focus: Pos { off: 4, ..p } };
        s.run("format.bold", &json!({"value": true})).unwrap();
        // Start from the bottom row so the caret is not on row 0.
        s.sel = Selection::caret(cell_pos(&s, 2, 1));
        s.run("table.selectColumn", &json!({})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        for r in 0..3 {
            assert!(!bold(&s, r, 0) && !bold(&s, r, 2), "row {r}'s other cells stay plain");
        }
        (0..3).map(|r| bold(&s, r, 1)).collect()
    };
    // First row bold, later rows plain: Bold turns off across the column.
    assert_eq!(toggled(0), vec![false, false, false]);
    // First row plain, middle row bold: Bold turns on across the column.
    assert_eq!(toggled(1), vec![true, true, true]);
}
