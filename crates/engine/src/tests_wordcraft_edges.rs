//! Edge cases of the ported commands, from Doc4Me's own tests: highlighter toggling, splitting
//! cells, converting between text and tables, columns for a selection and Go To.

use std::sync::Arc;

use doc4me_doc::{Document, Pos, StoryRef};
use serde_json::json;

use crate::cmd::page::sect;
use crate::tests::{body_texts, table_from, table_texts};
use crate::tests_typing::{press, typed};
use crate::{Selection, Session, cmd};
use doc4me_doc::section::{Columns, SectionStart};

fn s() -> Session {
    Session::new(Document::new())
}

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn select(s: &mut Session, a: (usize, usize), b: (usize, usize)) {
    s.sel = Selection { anchor: Pos::body(a.0, a.1), focus: Pos::body(b.0, b.1) };
}

fn doc() -> Session {
    Session::new(Document::from_text("one\ntwo\nthree"))
}

fn table_spans(s: &Session) -> Vec<Vec<usize>> {
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    t.rows.iter().map(|r| r.cells.iter().map(doc4me_doc::table::Cell::span).collect()).collect()
}

fn table_vmerge(s: &Session) -> Vec<Vec<doc4me_doc::props::VMerge>> {
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    t.rows.iter().map(|r| r.cells.iter().map(|c| c.props.vmerge).collect()).collect()
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

#[test]
fn split_cells_leaves_the_other_rows_alone() {
    // splitting a cell inserted a grid column with a new cell in every row.
    let spans = |s: &Session| -> Vec<Vec<usize>> {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("a table");
        t.rows.iter().map(|r| r.cells.iter().map(doc4me_doc::Cell::span).collect()).collect()
    };
    let mut s = table_from("Left\nA");
    let width: f32 = s.doc.body.iter().find_map(|b| b.as_table()).unwrap().total_width();
    run(&mut s, "table.split", json!({"columns": 2}));
    assert_eq!(table_texts(&s), [vec!["Left", ""], vec!["A"]]);
    assert_eq!(spans(&s), [vec![1, 1], vec![2]]);
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    assert!((t.total_width() - width).abs() < 0.1, "{:?}", t.grid);
    assert!((t.grid[0] - width / 2.0).abs() < 0.1, "{:?}", t.grid);
    let mut s = table_from("Left\tMiddle\tRight\nA\tB\tC");
    run(&mut s, "table.split", json!({"columns": 2}));
    assert_eq!(table_texts(&s), [vec!["Left", "", "Middle", "Right"], vec!["A", "B", "C"]]);
    assert_eq!(spans(&s), [vec![1, 1, 1, 1], vec![2, 1, 1]]);
}

/// Split Cells into columns and rows. A one-row cell gets new rows under it, the row's
/// other cells merging down over them; one undo puts the table back.
#[test]
fn split_cells_into_columns_and_rows() {
    use doc4me_doc::props::VMerge::{Continue, None as No, Restart};
    let mut s = table_from("A\tB\nC\tD");
    let depth = s.undo_depth();
    run(&mut s, "table.split", json!({"columns": 2, "rows": 2}));
    assert_eq!(s.undo_depth(), depth + 1);
    assert_eq!(table_texts(&s), [vec!["A", "", "B"], vec!["", "", ""], vec!["C", "D"]]);
    assert_eq!(table_spans(&s), [vec![1, 1, 1], vec![1, 1, 1], vec![2, 1]]);
    assert_eq!(table_vmerge(&s), [vec![No, No, Restart], vec![No, No, Continue], vec![No, No]]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table_texts(&s), [["A", "B"], ["C", "D"]]);
    assert_eq!(table_spans(&s), [[1, 1], [1, 1]]);
    // Rows only.
    let mut s = table_from("A\tB");
    run(&mut s, "table.split", json!({"columns": 1, "rows": 3}));
    assert_eq!(table_texts(&s), [vec!["A", "B"], vec!["", ""], vec!["", ""]]);
    assert_eq!(table_vmerge(&s), [[No, Restart], [No, Continue], [No, Continue]]);
}

/// Merge cells before split merges the selection, then splits the merged cell; without
/// it every selected cell is split on its own.
#[test]
fn split_cells_merge_before_split() {
    use doc4me_doc::props::VMerge::None as No;
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let mut s = table_from("A\tB\nC\tD");
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 1)}));
    let depth = s.undo_depth();
    run(&mut s, "table.split", json!({"columns": 2, "rows": 2}));
    assert_eq!(s.undo_depth(), depth + 1, "merge and split are one step");
    assert_eq!(table_spans(&s), [[1, 1], [1, 1]]);
    assert_eq!(table_vmerge(&s), [[No, No], [No, No]]);
    assert_eq!(table_texts(&s), [["ABCD", ""], ["", ""]]);

    let mut s = table_from("A\tB\nC\tD");
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 1)}));
    run(&mut s, "table.split", json!({"columns": 2, "mergeFirst": false}));
    assert_eq!(table_texts(&s), [["A", "", "B", ""], ["C", "", "D", ""]]);
    assert_eq!(table_spans(&s), [[1, 1, 1, 1], [1, 1, 1, 1]]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table_texts(&s), [["A", "B"], ["C", "D"]]);

    // As in Word: merged cells split into at most as many rows as were selected, and cells split
    // one by one keep their rows.
    let mut s = table_from("A\tB\nC\tD");
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 0)}));
    let depth = s.undo_depth();
    assert!(s.run("table.split", &json!({"columns": 1, "rows": 3})).is_err(), "rows 1 to 2 only");
    assert!(s.run("table.split", &json!({"columns": 2, "rows": 2, "mergeFirst": false})).is_err());
    assert_eq!(s.undo_depth(), depth);
    assert_eq!(table_texts(&s), [["A", "B"], ["C", "D"]]);
    run(&mut s, "table.split", json!({"columns": 1, "rows": 2}));
    assert_eq!(table_texts(&s), [["AC", "B"], ["", "D"]]);
}

/// a vertically merged cell splits into rows that divide its height; other counts are
/// refused without changing anything.
#[test]
fn split_cells_of_a_vertically_merged_cell() {
    use doc4me_doc::props::VMerge::{Continue, None as No, Restart};
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let merged = || {
        let mut s = table_from("A\tB\nC\tD\nE\tF\nG\tH");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(3, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    let mut s = merged();
    assert_eq!(table_vmerge(&s), [[Restart, No], [Continue, No], [Continue, No], [Continue, No]]);
    run(&mut s, "table.split", json!({"columns": 2, "rows": 2}));
    assert_eq!(s.doc.body.iter().find_map(|b| b.as_table()).unwrap().rows.len(), 4, "no new rows");
    assert_eq!(table_vmerge(&s), [[Restart, Restart, No], [Continue, Continue, No], [Restart, Restart, No], [Continue, Continue, No]]);
    assert_eq!(table_spans(&s), [[1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]]);
    // The caret in a continued cell splits the whole merged cell.
    let mut s = merged();
    run(&mut s, "caret.set", json!({"pos": cell(2, 0)}));
    run(&mut s, "table.split", json!({"columns": 1, "rows": 4}));
    assert_eq!(table_vmerge(&s), [[No, No], [No, No], [No, No], [No, No]]);
    let mut s = merged();
    let (depth, before) = (s.undo_depth(), table_vmerge(&s));
    let e = s.run("table.split", &json!({"columns": 1, "rows": 3})).unwrap_err();
    assert!(matches!(e, crate::CmdError::Params(_)), "{e:?}");
    assert!(e.to_string().contains("must be a divisor of 4"), "3 doesn't divide 4: {e}");
    assert_eq!((s.undo_depth(), table_vmerge(&s)), (depth, before));
    // 1 × 1 on the 4-row cell changes nothing either.
    let mut s = merged();
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_vmerge(&s), [[Restart, No], [Continue, No], [Continue, No], [Continue, No]]);
}

/// cells split one by one split a vertically merged cell once, not once per row it
/// covers, and every other selected cell in two.
#[test]
fn split_cells_one_by_one_with_a_merged_cell() {
    use doc4me_doc::props::VMerge::{Continue, None as No, Restart};
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let merged = || {
        let mut s = table_from("A\tB\nC\tD");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    let mut s = merged();
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "table.split", json!({"columns": 2, "mergeFirst": false}));
    assert_eq!(table_spans(&s), [[1, 1, 1, 1], [1, 1, 1, 1]]);
    assert_eq!(table_texts(&s), [["AC", "", "B", ""], ["", "", "D", ""]]);
    assert_eq!(table_vmerge(&s), [[Restart, Restart, No, No], [Continue, Continue, No, No]]);
    // The merged cell alone is one cell.
    let mut s = merged();
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 0)}));
    run(&mut s, "table.split", json!({"columns": 2, "mergeFirst": false}));
    assert_eq!(table_spans(&s), [[1, 1, 1], [1, 1, 1]]);
    assert_eq!(table_vmerge(&s), [[Restart, Restart, No], [Continue, Continue, No]]);
}

/// as Word does: a vertically merged cell splits into 1 to its height rows; its height
/// cuts it into one cell per row, 1 × 1 changes nothing, a number that doesn't divide the height or more than it is refused with Word's messages and
/// nothing changes, also when neighbours are merged with it first.
#[test]
fn split_cells_of_a_merged_cell_follow_word() {
    use doc4me_doc::props::VMerge::{Continue, None as No, Restart};
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let merged = || {
        let mut s = table_from("A\tB\nC\tD\nE\tF\nG\tH");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    for params in [json!({"columns": 1, "rows": 3}), json!({"columns": 1, "rows": 4}), json!({"columns": 2, "rows": 3})] {
        let mut s = merged();
        let (depth, before) = (s.undo_depth(), table_vmerge(&s));
        let e = s.run("table.split", &params).unwrap_err().to_string();
        assert!(e.contains("must be between 1 and 2"), "{e}");
        assert_eq!((s.undo_depth(), table_vmerge(&s)), (depth, before));
    }
    // 1 × 1 on a merged cell is a no-op (Word, 2 to 5 rows).
    let mut s = merged();
    let before = table_vmerge(&s);
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_vmerge(&s), before);
    {
        let params = json!({"columns": 1, "rows": 2});
        let mut s = merged();
        run(&mut s, "table.split", params.clone());
        assert_eq!(table_vmerge(&s), [[No, No], [No, No], [No, No], [No, No]], "{params}");
        assert_eq!(table_texts(&s)[0][0], "AC");
        assert_eq!(table_texts(&s)[1][0], "");
    }
    // A 3-row cell: 2 rows is not a divisor (Word's alert, nothing changes); 1 × 1 is a no-op; 3 rows gives one cell per row.
    let tall = || {
        let mut s = table_from("A\tB\nC\tD\nE\tF\nG\tH");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(2, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    for params in [json!({"columns": 1, "rows": 2}), json!({"columns": 2, "rows": 2})] {
        let mut s = tall();
        let (depth, before) = (s.undo_depth(), table_vmerge(&s));
        let e = s.run("table.split", &params).unwrap_err();
        assert!(matches!(e, crate::CmdError::Params(_)), "{e:?}");
        assert!(e.to_string().contains("must be a divisor of 3"), "{e}");
        assert_eq!((s.undo_depth(), table_vmerge(&s)), (depth, before));
    }
    let mut s = tall();
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_vmerge(&s), [[Restart, No], [Continue, No], [Continue, No], [No, No]]);
    assert_eq!(table_texts(&s)[0][0], "ACE");
    let mut s = tall();
    run(&mut s, "table.split", json!({"columns": 1, "rows": 3}));
    assert_eq!(table_vmerge(&s), [[No, No], [No, No], [No, No], [No, No]]);
    // Merge cells before split, then 1 × 1: one cell, as before (merging through Split Cells).
    let mut s = table_from("A\tB\nC\tD");
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 1)}));
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_spans(&s), [[2], [2]]);
    assert_eq!(table_vmerge(&s), [[doc4me_doc::props::VMerge::Restart], [doc4me_doc::props::VMerge::Continue]]);
    // The merged cell and its neighbours, merged first: the limit is the selection's height.
    let mut s = merged();
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 1)}));
    let e = s.run("table.split", &json!({"columns": 1, "rows": 3})).unwrap_err().to_string();
    assert!(e.contains("must be between 1 and 2"), "{e}");
}

/// as Word does: a cell merged across columns splits into equal parts inside its old
/// width; the other rows' cells keep their widths.
#[test]
fn split_cells_across_columns_into_equal_parts() {
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let widths = |s: &Session| -> Vec<Vec<f32>> {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        (0..t.rows.len())
            .map(|r| {
                let row = &t.rows[r];
                (0..row.cells.len()).map(|c| (0..row.cells[c].span()).map(|k| t.grid[t.grid_col(r, c) + k]).sum()).collect()
            })
            .collect()
    };
    for (across, parts) in [(2, 3), (3, 2), (2, 2)] {
        let mut s = table_from("A\tB\tC\nD\tE\tF");
        // Unequal columns, as in a real document.
        s.doc.table_mut(StoryRef::Body, &doc4me_doc::Path(vec![0])).unwrap().grid = vec![100.0, 50.0, 150.0];
        run(&mut s, "select.range", json!({"anchor": cell(1, 0), "focus": cell(1, across - 1)}));
        run(&mut s, "table.merge", json!({}));
        let (top, old) = (widths(&s)[0].clone(), widths(&s)[1][0]);
        run(&mut s, "table.split", json!({"columns": parts, "rows": 1}));
        let w = widths(&s);
        let new: Vec<f32> = w[1].iter().take(parts as usize).copied().collect();
        assert!(new.iter().all(|x| (x - old / parts as f32).abs() < 0.1), "{across}->{parts}: {w:?}");
        let mut top_lines: Vec<f32> = Vec::new();
        let mut x = 0.0;
        for v in &w[0] {
            x += v;
            top_lines.push(x);
        }
        let mut expect = Vec::new();
        let mut x = 0.0;
        for v in &top {
            x += v;
            expect.push(x);
        }
        assert_eq!(top_lines.len(), expect.len(), "{across}->{parts}: {w:?}");
        assert!(top_lines.iter().zip(&expect).all(|(a, b)| (a - b).abs() < 0.1), "{across}->{parts}: {w:?}");
    }
}

#[test]
fn convert_text_to_table_refuses_to_drop_content() {
    // a 64th field and a table between the selected paragraphs were silently lost.
    {
        let wide = (0..64).map(|i| i.to_string()).collect::<Vec<_>>().join("\t");
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": wide}));
        run(&mut s, "select.all", json!({}));
        let depth = s.undo_depth();
        assert!(s.run("table.fromText", &json!({})).is_err());
        assert_eq!(s.doc.body.len(), 1);
        assert!(s.doc.body.iter().all(|b| b.as_table().is_none()));
        assert_eq!(s.undo_depth(), depth);
    }
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x\ny\nz"}));
    let at = |i: u32| json!({"story": "body", "path": [i], "off": 0});
    run(&mut s, "select.range", json!({"anchor": at(1), "focus": at(1)}));
    run(&mut s, "table.fromText", json!({}));
    assert!(s.doc.body.get(1).and_then(|b| b.as_table()).is_some());
    run(&mut s, "select.range", json!({"anchor": at(0), "focus": at(2)}));
    let depth = s.undo_depth();
    assert!(s.run("table.fromText", &json!({})).is_err());
    assert_eq!(s.doc.body.len(), 3);
    assert!(s.doc.body.get(1).and_then(|b| b.as_table()).is_some());
    assert_eq!(s.undo_depth(), depth);
}

#[test]
fn convert_text_to_table_keeps_inline_content() {
    // the cells were rebuilt from plain text, losing formatting, pictures, links
    // and tracked deletions.
    use doc4me_doc::para::InlineObject;
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Name\t\tLink\tOld"}));
    {
        let p = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        p.format(0, 4, &|c| c.bold = Some(true)).unwrap();
        p.format(6, 10, &|c| c.link = Some("https://example.com".into())).unwrap();
        p.format(11, 14, &|c| c.del = Some(1)).unwrap();
        let img = InlineObject::Image {
            video: None,
            media: "pic".into(),
            w: 10.0,
            h: 10.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
        };
        p.insert_object(5, img, &Default::default()).unwrap();
    }
    run(&mut s, "select.all", json!({}));
    run(&mut s, "table.fromText", json!({}));
    let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("a table");
    let cell = |c: usize| t.rows[0].cells[c].blocks.iter().find_map(|b| b.as_para()).expect("a paragraph");
    assert_eq!(cell(0).text, "Name");
    assert_eq!(cell(0).props_of_char(0).bold, Some(true), "cell 1 lost bold");
    assert!(
        matches!(cell(1).objects.as_slice(), [InlineObject::Image {
 video: None, media, .. }] if media == "pic"),
        "cell 2 lost its picture"
    );
    assert_eq!(cell(2).text, "Link");
    assert_eq!(cell(2).props_of_char(0).link.as_deref(), Some("https://example.com"), "cell 3 lost its link");
    assert_eq!(cell(3).text, "Old");
    assert_eq!(cell(3).props_of_char(0).del, Some(1), "cell 4 lost its tracked deletion");
}

/// Convert to Text sets a row's cells apart with a tab, a comma, another character or
/// paragraph marks; rows are paragraphs.
#[test]
fn convert_to_text_takes_each_separator() {
    let cases = [
        (json!({}), vec!["a\tb", "c\td"]),
        (json!({"separator": "tab"}), vec!["a\tb", "c\td"]),
        (json!({"separator": "comma"}), vec!["a,b", "c,d"]),
        (json!({"separator": "other", "char": ";"}), vec!["a;b", "c;d"]),
        (json!({"separator": "paragraph"}), vec!["a", "b", "c", "d"]),
    ];
    for (params, want) in cases {
        let mut s = typed_table(2, &["a", "b", "c", "d"]);
        run(&mut s, "table.toText", params.clone());
        let got = body_outline(&s);
        assert_eq!(got.get(..want.len()), Some(&want.iter().map(|x| x.to_string()).collect::<Vec<_>>()[..]), "{params}: {got:?}");
        assert!(s.doc.body.iter().all(|b| b.as_table().is_none()), "{params}");
    }
    // U+FFFC marks an object in a paragraph's text, so it cannot be the separator.
    let obj = doc4me_doc::para::OBJ.to_string();
    for bad in [
        json!({"separator": "other"}),
        json!({"separator": "other", "char": ""}),
        json!({"separator": "other", "char": "\n"}),
        json!({"separator": "other", "char": "\r"}),
        json!({"separator": "other", "char": obj}),
        json!({"separator": "pipe"}),
    ] {
        let mut s = typed_table(2, &["a", "b", "c", "d"]);
        let depth = s.undo_depth();
        let err = s.run("table.toText", &bad).unwrap_err();
        if bad["separator"] == "other" {
            assert!(matches!(err, crate::CmdError::Params(_)), "{bad}: {err}");
        }
        assert!(s.doc.body.iter().any(|b| b.as_table().is_some()), "{bad}: the table stays");
        assert_eq!(s.undo_depth(), depth);
    }
}

/// With rows selected, only those become text; the rows above and below stay tables, and a
/// vertical merge cut by the selection starts again below it.
#[test]
fn convert_to_text_converts_the_selected_rows() {
    let mut s = typed_table(2, &["a", "b", "c", "d", "e", "f", "g", "h"]);
    let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
    // Column 1 merged down rows 1 to 3.
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 1), "focus": cell_at(t, 3, 1)}));
    run(&mut s, "table.merge", json!({}));
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 0), "focus": cell_at(t, 1, 1)}));
    run(&mut s, "table.toText", json!({}));
    let at = t as usize;
    // The merged cell holds d, f and h, one paragraph each.
    assert_eq!(body_outline(&s).get(at..at + 5), Some(&["T", "c\td", "f", "h", "T"].map(String::from)[..]), "{:?}", body_outline(&s));
    let head = s.doc.body[at].as_table().unwrap();
    let tail = s.doc.body[at + 4].as_table().unwrap();
    assert_eq!((head.rows.len(), tail.rows.len()), (1, 2));
    use doc4me_doc::props::VMerge;
    let merges: Vec<VMerge> = tail.rows.iter().map(|r| r.cells.last().unwrap().props.vmerge).collect();
    assert_eq!(merges, [VMerge::Restart, VMerge::Continue], "the merge starts again in the first row left");
    assert_eq!(s.sel.focus.path.0, [t + 1], "the caret goes to the converted text");

    // A merge that went on into the converted rows ends in the last row above them.
    let mut s = typed_table(2, &["a", "b", "c", "d", "e", "f"]);
    let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 0, 0), "focus": cell_at(t, 1, 0)}));
    run(&mut s, "table.merge", json!({}));
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 1), "focus": cell_at(t, 2, 1)}));
    run(&mut s, "table.toText", json!({}));
    let head = s.doc.body[t as usize].as_table().unwrap();
    assert_eq!(head.rows.len(), 1);
    assert_eq!(head.rows[0].cells[0].props.vmerge, VMerge::None, "no merge goes on below the table");

    // A floating table keeps its place in the part above; the part below goes in the text flow.
    let mut s = typed_table(2, &["a", "b", "c", "d", "e", "f"]);
    let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
    let float = doc4me_doc::props::TableFloat { x: 100.0, y: 200.0, overlap: true, ..Default::default() };
    s.doc.table_mut(StoryRef::Body, &doc4me_doc::Path(vec![t])).unwrap().props.float = Some(float);
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 0), "focus": cell_at(t, 1, 1)}));
    run(&mut s, "table.toText", json!({}));
    let at = t as usize;
    assert_eq!(s.doc.body[at].as_table().unwrap().props.float, Some(float));
    assert_eq!(s.doc.body[at + 2].as_table().unwrap().props.float, None, "the part below doesn't sit on the part above");

    // The caret alone in a cell converts every row, as before.
    let mut s = typed_table(2, &["a", "b", "c", "d", "e", "f"]);
    run(&mut s, "table.toText", json!({}));
    assert!(s.doc.body.iter().all(|b| b.as_table().is_none()));
}

/// A content control around the table keeps both its ends when the first rows, the last rows
/// or every row become text.
#[test]
fn convert_to_text_keeps_a_content_control_around_the_table() {
    use doc4me_doc::{ContentControl, ControlWrap, InlineObject};
    let has = |p: &doc4me_doc::Paragraph, start: bool| {
        p.objects.iter().any(|o| if start { matches!(o, InlineObject::ControlStart { .. }) } else { matches!(o, InlineObject::ControlEnd) })
    };
    for rows in [Some((0, 0)), Some((2, 2)), None] {
        let mut s = typed_table(2, &["a", "b", "c", "d", "e", "f"]);
        let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
        s.doc.table_mut(StoryRef::Body, &doc4me_doc::Path(vec![t])).unwrap().controls =
            ControlWrap { open: vec![ContentControl { tag: "wrap".into(), ..Default::default() }], close: 1 };
        assert!(!s.doc.has_unbalanced_controls());
        match rows {
            Some((r0, r1)) => run(&mut s, "select.range", json!({"anchor": cell_at(t, r0, 0), "focus": cell_at(t, r1, 1)})),
            None => run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 0), "focus": cell_at(t, 1, 0)})),
        };
        run(&mut s, "table.toText", json!({}));
        assert!(!s.doc.has_unbalanced_controls(), "{rows:?}: {:?}", body_outline(&s));
        let at = t as usize;
        if rows != Some((2, 2)) {
            assert!(s.doc.body[at].as_para().is_some_and(|p| has(p, true)), "{rows:?}: the control starts on the text");
        }
        if rows != Some((0, 0)) {
            let last = s.doc.body.iter().skip(at).rfind(|b| b.as_para().is_some_and(|p| !p.text.is_empty()) || b.as_table().is_some()).unwrap();
            assert!(last.as_para().is_some_and(|p| has(p, false)), "{rows:?}: the control ends on the text");
        }
    }

    // A control around rows 0 to 3, row 1 converted: the table above closes it, the table below
    // opens it again.
    let mut s = typed_table(2, &["a", "b", "c", "d", "e", "f", "g", "h"]);
    let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
    {
        let table = s.doc.table_mut(StoryRef::Body, &doc4me_doc::Path(vec![t])).unwrap();
        table.rows[0].controls.open = vec![ContentControl { id: Some(7), tag: "rows".into(), ..Default::default() }];
        table.rows[3].controls.close = 1;
    }
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 0), "focus": cell_at(t, 1, 1)}));
    run(&mut s, "table.toText", json!({}));
    let at = t as usize;
    let head = s.doc.body[at].as_table().unwrap();
    let tail = s.doc.body[at + 2].as_table().unwrap();
    assert_eq!((head.rows.len(), head.rows[0].controls.close), (1, 1), "the table above closes the control");
    assert_eq!(tail.rows[0].controls.open.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(), ["rows"], "the table below opens it");
    assert_eq!((head.rows[0].controls.open[0].id, tail.rows[0].controls.open[0].id), (Some(7), None), "one w:id in the file");
    assert_eq!(tail.rows[1].controls.close, 1);
    assert!(!s.doc.has_unbalanced_controls());
}

/// The text keeps its formatting, and a table nested in a cell stays a table.
#[test]
fn convert_to_text_keeps_formatting_and_nested_tables() {
    let mut s = typed_table(2, &["Name", "X"]);
    let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
    let first = json!({"story": "body", "path": [t, 0, 0, 0], "off": 0});
    let end = json!({"story": "body", "path": [t, 0, 0, 0], "off": 4});
    run(&mut s, "select.range", json!({"anchor": first, "focus": end}));
    run(&mut s, "format.bold", json!({}));
    // A table nested in the second cell, after its text.
    s.sel = crate::Selection::caret(doc4me_doc::Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![t, 0, 1, 0]), off: 1 });
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    run(&mut s, "text.insert", json!({"text": "Inner"}));
    s.sel = crate::Selection::caret(doc4me_doc::Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![t, 0, 0, 0]), off: 0 });
    run(&mut s, "table.toText", json!({}));
    let at = t as usize;
    let line = s.doc.body[at].as_para().unwrap();
    assert_eq!(line.text, "Name\tX");
    assert_eq!(line.props_of_char(0).bold, Some(true), "the text lost its bold");
    assert_ne!(line.props_of_char(4).bold, Some(true), "the tab takes no formatting");
    let inner = s.doc.body.iter().skip(at + 1).find_map(|b| b.as_table()).expect("the nested table stays a table");
    assert_eq!(table_cell_text(inner), "Inner");

    // A selected row whose first cell starts with a nested table: the caret goes to the row's
    // text, not back into the table above.
    let mut s = typed_table(2, &["A", "B", "", "D"]);
    let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap() as u32;
    s.sel = crate::Selection::caret(doc4me_doc::Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![t, 1, 0, 0]), off: 0 });
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    let row = &s.doc.body[t as usize].as_table().unwrap().rows[1];
    assert!(row.cells[0].blocks.first().is_some_and(|b| b.as_table().is_some()), "the cell starts with the nested table");
    run(&mut s, "select.range", json!({"anchor": cell_at(t, 1, 1), "focus": cell_at(t, 1, 1)}));
    s.sel.anchor = doc4me_doc::Pos { story: StoryRef::Body, path: doc4me_doc::Path(vec![t, 1, 0, 1]), off: 0 };
    run(&mut s, "table.toText", json!({}));
    let at = t as usize;
    assert_eq!(body_outline(&s).get(at..at + 3), Some(&["T", "T", "\tD"].map(String::from)[..]), "{:?}", body_outline(&s));
    assert_eq!(s.sel.focus.path.0, [t + 2], "the caret is on the row's text");
}

/// Convert Text to Table separates at paragraphs, commas, tabs or another character,
/// takes a column count and an AutoFit behaviour, and undoes in one step.
#[test]
fn convert_text_to_table_dialog_options() {
    let convert = |text: &str, params: serde_json::Value| {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": text}));
        run(&mut s, "select.all", json!({}));
        let depth = s.undo_depth();
        run(&mut s, "table.fromText", params);
        assert_eq!(s.undo_depth(), depth + 1);
        s
    };
    let s1 = convert("a;b;c\nd;e", json!({"separator": "other", "char": ";"}));
    assert_eq!(table_texts(&s1), [["a", "b", "c"], ["d", "e", ""]]);
    let s1 = convert("a\nb\nc\nd", json!({"separator": "paragraph"}));
    assert_eq!(table_texts(&s1), [["a"], ["b"], ["c"], ["d"]]);
    let s1 = convert("a\nb\nc", json!({"separator": "paragraph", "columns": 2}));
    assert_eq!(table_texts(&s1), [["a", "b"], ["c", ""]]);
    // More columns than fields pads; fewer wraps a paragraph's fields onto more rows.
    let s1 = convert("a\tb\tc\nd", json!({"columns": 4}));
    assert_eq!(table_texts(&s1), [["a", "b", "c", ""], ["d", "", "", ""]]);
    let s1 = convert("a\tb\tc\nd", json!({"columns": 2}));
    assert_eq!(table_texts(&s1), [["a", "b"], ["c", ""], ["d", ""]]);
    let mut s1 = convert("a,b\nc,d", json!({"separator": "comma", "autofit": "fixed"}));
    let t = |s: &Session| s.doc.body.iter().find_map(|b| b.as_table()).unwrap().clone();
    assert!(t(&s1).props.fixed);
    run(&mut s1, "edit.undo", json!({}));
    assert_eq!(body_texts(&s1), ["a,b", "c,d"]);
    let s1 = convert("a,b\nc,d", json!({"separator": "comma", "autofit": "window"}));
    assert_eq!((t(&s1).props.fixed, t(&s1).props.width_pct), (false, Some(100.0)));
    let s1 = convert("a,b\nc,d", json!({"separator": "comma", "autofit": "contents"}));
    let width = cmd::page::sect(&s1).text_width();
    assert!(!t(&s1).props.fixed && t(&s1).total_width() < width / 2.0, "{:?}", t(&s1).grid);
    // Junk is refused or clamped, never a panic.
    let mut s1 = s();
    run(&mut s1, "document.setText", json!({"text": "a-b"}));
    run(&mut s1, "select.all", json!({}));
    for bad in [
        json!({"separator": "other"}),
        json!({"separator": "other", "char": ""}),
        json!({"separator": "other", "char": "\n"}),
        json!({"separator": "other", "char": "\r"}),
    ] {
        let err = s1.run("table.fromText", &bad).unwrap_err();
        assert!(matches!(err, crate::CmdError::Params(_)), "{bad}: {err}");
    }
    assert!(s1.run("table.fromText", &json!({"separator": "nonsense"})).is_err());
    assert!(s1.run("table.fromText", &json!({"autofit": "nonsense"})).is_err());
    assert_eq!(body_texts(&s1), ["a-b"]);
    run(&mut s1, "table.fromText", json!({"separator": "other", "char": "-", "columns": 1_000_000_000_u64}));
    assert_eq!(table_texts(&s1).first().map(Vec::len), Some(63));
}

/// as Word does: Initial column width Auto gives equal columns across the text width;
/// a width gives every column that preferred width (kept even when the table is drawn narrower
/// to fit the text width), with no table width; both leave the table resizing to its contents.
#[test]
fn convert_text_to_table_initial_column_width() {
    let convert = |params: serde_json::Value| {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": "a\tb\tc\nd\te\tf"}));
        run(&mut s, "select.all", json!({}));
        let r = s.run("table.fromText", &params);
        (s, r)
    };
    let t = |s: &Session| s.doc.body.iter().find_map(|b| b.as_table()).unwrap().clone();
    let (s1, _) = convert(json!({"autofit": "initial"}));
    let width = cmd::page::sect(&s1).text_width();
    let tb = t(&s1);
    assert!(!tb.props.fixed && tb.props.width.is_none());
    assert!(tb.grid.iter().all(|&w| (w - width / 3.0).abs() < 0.1), "{:?}", tb.grid);
    let (s0, _) = convert(json!({"autofit": "initial", "width": 0}));
    assert_eq!(t(&s0).grid, tb.grid, "0 is Auto");

    let (s1, _) = convert(json!({"autofit": "initial", "width": 72}));
    let tb = t(&s1);
    assert_eq!(tb.grid, [72.0, 72.0, 72.0]);
    assert!(tb.rows.iter().flat_map(|r| &r.cells).all(|c| c.props.width == Some(72.0)));
    assert!(!tb.props.fixed && tb.props.width.is_none());

    // 5 in columns are stored as such but drawn within the text width.
    let (mut s1, _) = convert(json!({"width": 360}));
    assert_eq!(t(&s1).grid, [360.0, 360.0, 360.0]);
    let drawn: f32 = s1.layout().pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            doc4me_layout::Placed::Cell { rect, row: 0, .. } => Some(rect.w),
            _ => None,
        })
        .sum();
    assert!(drawn > 0.0 && drawn <= width + 0.5, "{drawn} vs {width}");

    // A width is the Initial column width only: AutoFit to contents or the window ignores it.
    for mode in ["contents", "window"] {
        let (with, _) = convert(json!({"autofit": mode, "width": 72}));
        let (without, _) = convert(json!({ "autofit": mode }));
        let cell_widths = |s: &Session| t(s).rows.iter().flat_map(|r| r.cells.iter().map(|c| c.props.width)).collect::<Vec<_>>();
        assert_eq!((t(&with).grid, cell_widths(&with)), (t(&without).grid, cell_widths(&without)), "{mode}");
    }

    // More than 22 in, or less than nothing, is refused without converting.
    for bad in [json!(1585), json!(-1), json!("wide")] {
        let (s1, r) = convert(json!({ "width": bad }));
        assert!(r.is_err(), "{bad}");
        assert!(s1.doc.body.iter().all(|b| b.as_table().is_none()));
    }
}

/// Pasting a single inline-highlighted word into the middle of an unshaded paragraph keeps its
/// colour on that word alone and leaves the destination paragraph unshaded. A CSS
/// background stays run shading; a `<mark>` is a highlighter mark, so it comes in as a yellow
/// highlight, as Word pastes it.
#[test]
fn pasting_inline_highlighted_word_mid_paragraph_keeps_run_shading_only() {
    use doc4me_doc::props::Highlight;
    let yellow = doc4me_doc::Rgb(0xff, 0xff, 0x00);
    for (html, want, want_highlight) in [
        (r#"<span style="background-color:yellow">word</span>"#, Some(yellow), None),
        (r"<mark>word</mark>", None, Some(Highlight::Yellow)),
        (r#"<code style="background-color:#eeeeee">word</code>"#, Some(doc4me_doc::Rgb(0xee, 0xee, 0xee)), None),
    ] {
        let mut s = self::s();
        run(&mut s, "document.setText", json!({"text": "before  after"}));
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 7}, "focus": {"block": 0, "off": 7}}));
        run(&mut s, "edit.paste", json!({"text": "word", "html": html}));
        assert_eq!(text(&s), "before word after", "{html}");
        let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
        assert_eq!(p.props.shading, None, "destination paragraph stays unshaded: {html}");
        assert_eq!(p.props_of_char(0).shading, None, "{html}");
        assert_eq!(p.props_of_char(7).shading, want, "pasted word keeps run shading: {html}");
        assert_eq!(p.props_of_char(7).highlight, want_highlight, "pasted word keeps its highlight: {html}");
        assert_eq!(p.props_of_char(0).highlight, None, "{html}");
        assert_eq!(p.props_of_char(12).shading, None, "{html}");
        assert_eq!(p.props_of_char(12).highlight, None, "{html}");
    }
}

/// as in Word: Ctrl+F (`edit.find` with no text) opens the Navigation pane and asks the UI
/// to put the keyboard in its search box, not the dialog; Ctrl+H (`edit.replace` with nothing to
/// replace) opens Find and Replace on its Replace tab instead of failing; Go To moves by pages from
/// the caret's page (`pageBy`).
#[test]
fn find_replace_and_go_to_open_like_word() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "cat dog cat"}));
    run(&mut s, "edit.find", json!({}));
    assert_eq!(s.ui_requests.last(), Some(&json!({"focus": "navSearch"})));
    assert!(s.view.nav_pane);
    run(&mut s, "edit.advancedFind", json!({}));
    assert_eq!(s.ui_requests.last(), Some(&json!({"open": "find"})));
    s.dirty = false;
    run(&mut s, "edit.findReplace", json!({}));
    assert_eq!(s.ui_requests.last(), Some(&json!({"open": "replace"})));
    assert!(!s.dirty, "opening the dialog changes nothing");
    assert!(s.run("edit.findReplace", &json!({"tab": "nope"})).is_err());
    run(&mut s, "edit.goto", json!({}));
    assert_eq!(s.ui_requests.last(), Some(&json!({"open": "goto"})));
    // Replace with a "with" and the last search still replaces, as before.
    run(&mut s, "edit.find", json!({"text": "dog"}));
    run(&mut s, "edit.replace", json!({"with": "cow"}));
    assert_eq!(text(&s), "cat cow cat");
}

#[test]
fn a_replace_without_a_search_is_a_mistake() {
    // A replace with no `text` and no earlier search is a mistake, not "0 matches".
    let mut s = self::s();
    for (id, params) in [("edit.replaceAll", json!({"find": "cat", "replace": "dog"})), ("edit.replace", json!({})), ("edit.replaceAll", json!({}))] {
        let e = s.run(id, &params).unwrap_err().to_string();
        assert!(e.contains("`text` (string) is required"), "{id}: {e}");
    }
    run(&mut s, "edit.replaceAll", json!({"text": "", "with": "x"}));

    // Five pages; Go To +2 / -1 from where the caret is, clamped to the document.
    let mut s = self::s();
    for i in 0..5 {
        if i > 0 {
            run(&mut s, "insert.pageBreak", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": format!("Page {}", i + 1)}));
    }
    let page = |s: &mut Session| s.layout().caret_on(&s.sel.focus, s.page_hint).unwrap().page + 1;
    run(&mut s, "edit.goto", json!({"page": 1}));
    assert_eq!(page(&mut s), 1);
    run(&mut s, "edit.goto", json!({"pageBy": 2}));
    assert_eq!(page(&mut s), 3);
    run(&mut s, "edit.goto", json!({"pageBy": -1}));
    assert_eq!(page(&mut s), 2);
    run(&mut s, "edit.goto", json!({"pageBy": 99}));
    assert_eq!(page(&mut s), 5, "past the end: the last page");
    run(&mut s, "edit.goto", json!({"pageBy": -99}));
    assert_eq!(page(&mut s), 1, "before the start: the first page");
    assert!(s.run("edit.goto", &json!({"pageBy": i64::MIN})).is_ok(), "hostile numbers never panic");
}

/// the registered shortcut toggles the last selected highlight, while explicit
/// colour commands remain idempotent setters for the palette, CLI and automation.
#[test]
#[cfg(not(target_os = "macos"))]
fn highlight_shortcut_toggles_the_last_colour() {
    let mut s = typed("Alpha Beta");
    run(&mut s, "select.all", json!({}));
    let colour = |s: &mut Session| s.run("format.state", &json!({})).unwrap()["highlight"].clone();
    press(&mut s, "Mod+Alt+H").unwrap();
    assert_eq!(colour(&mut s), json!("FFFF00"));
    press(&mut s, "Mod+Alt+H").unwrap();
    assert_eq!(colour(&mut s), serde_json::Value::Null);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(colour(&mut s), json!("FFFF00"));
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(colour(&mut s), serde_json::Value::Null);
    run(&mut s, "format.highlight", json!({"color":"blue"}));
    run(&mut s, "format.highlight", json!({"color":"blue"}));
    assert_eq!(colour(&mut s), json!("0000FF"));
    press(&mut s, "Mod+Alt+H").unwrap();
    assert_eq!(colour(&mut s), serde_json::Value::Null);
    press(&mut s, "Mod+Alt+H").unwrap();
    assert_eq!(colour(&mut s), json!("0000FF"));
    run(&mut s, "format.highlight", json!({"color":"none"}));
    press(&mut s, "Mod+Alt+H").unwrap();
    assert_eq!(colour(&mut s), serde_json::Value::Null);
    assert_eq!(s.doc.body[0].as_para().unwrap().text, "Alpha Beta");
}

/// mixed selections take one colour; removing an inherited colour writes an
/// explicit No Color, and a collapsed caret toggles pending formatting for future typing.
#[test]
fn highlight_toggle_handles_mixed_inherited_and_pending_formatting() {
    let mut s = typed("Alpha Beta ");
    run(&mut s, "select.text", json!({"text":"Alpha"}));
    run(&mut s, "format.highlight", json!({"color":"blue"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.highlight", json!({}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["highlight"], json!("0000FF"));
    run(&mut s, "format.highlight", json!({}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["highlight"], serde_json::Value::Null);
    Arc::make_mut(&mut s.doc.styles).default_chr.highlight = Some(doc4me_doc::props::Highlight::Blue);
    run(&mut s, "format.highlight", json!({"color":"blue"}));
    run(&mut s, "format.highlight", json!({}));
    assert!(s.doc.body[0].as_para().unwrap().runs.iter().all(|r| r.props.highlight == Some(doc4me_doc::props::Highlight::None)));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "format.highlight", json!({}));
    assert_eq!(s.pending.as_ref().unwrap().highlight, Some(doc4me_doc::props::Highlight::Blue));
    run(&mut s, "format.highlight", json!({}));
    assert_eq!(s.pending.as_ref().unwrap().highlight, Some(doc4me_doc::props::Highlight::None));
    run(&mut s, "text.insert", json!({"text":"X"}));
    run(&mut s, "select.text", json!({"text":"X"}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["highlight"], serde_json::Value::Null);
    let before = serde_json::to_value(&s.doc).unwrap();
    assert!(s.run("format.highlight", &json!({"color":123})).is_err());
    assert_eq!(serde_json::to_value(&s.doc).unwrap(), before);
}

/// a caret inside a word highlights what is typed next, not the word; Bold still
/// formats the word.
#[test]
fn highlight_at_a_caret_leaves_the_word_alone() {
    let mut s = typed("Alpha Beta");
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "caret.right", json!({}));
    run(&mut s, "format.highlight", json!({"color":"yellow"}));
    assert!(s.doc.body[0].as_para().unwrap().runs.iter().all(|r| r.props.highlight.is_none()));
    assert_eq!(s.pending.as_ref().unwrap().highlight, Some(doc4me_doc::props::Highlight::Yellow));
    run(&mut s, "text.insert", json!({"text":"X"}));
    run(&mut s, "select.text", json!({"text":"X"}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["highlight"], json!("FFFF00"));
    run(&mut s, "select.text", json!({"text":"Beta"}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["highlight"], serde_json::Value::Null);
    // The toggle reads the pending colour, not the word's: a second press turns it off.
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "caret.right", json!({}));
    run(&mut s, "format.highlight", json!({}));
    assert_eq!(s.pending.as_ref().unwrap().highlight, Some(doc4me_doc::props::Highlight::Yellow));
    run(&mut s, "format.highlight", json!({}));
    assert_eq!(s.pending.as_ref().unwrap().highlight, Some(doc4me_doc::props::Highlight::None));
    // Bold after Highlight formats the word and keeps both for what is typed next.
    run(&mut s, "format.highlight", json!({}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "text.insert", json!({"text":"Y"}));
    run(&mut s, "select.text", json!({"text":"Y"}));
    let state = s.run("format.state", &json!({})).unwrap();
    assert_eq!((state["highlight"].clone(), state["bold"].clone()), (json!("FFFF00"), json!(true)));
}

/// Whole-cell column selections include paragraph marks, including empty cells and
/// inherited mark colours; adjacent unselected cells and undo/redo keep their formatting.
#[test]
fn highlight_toggle_checks_whole_cell_marks() {
    use doc4me_doc::props::Highlight;
    use doc4me_doc::{CharProps, Paragraph};
    for inherited in [false, true] {
        for empty in [false, true] {
            let mut s = s();
            run(&mut s, "insert.table", json!({"rows":2,"cols":2}));
            let (table, _, _) = s.sel.focus.path.cell().unwrap();
            let pos = |row, col| {
                let mut path = table.clone();
                path.0.extend([row, col, 0]);
                Pos::new(StoryRef::Body, path, 0)
            };
            if inherited {
                Arc::make_mut(&mut s.doc.styles).default_chr.highlight = Some(Highlight::Yellow);
            }
            for row in 0..2 {
                for col in 0..2 {
                    let p = s.doc.para_mut(StoryRef::Body, &pos(row, col).path).unwrap();
                    let colour = if col == 0 { Highlight::Blue } else { Highlight::Red };
                    *p = Paragraph::with_text(
                        if empty && row == 1 && col == 0 { "" } else { "AB" },
                        CharProps { highlight: Some(colour), ..Default::default() },
                    );
                    p.mark.highlight = Some(colour);
                    if row == 1 && col == 0 {
                        p.mark.highlight = if inherited { None } else { Some(Highlight::Yellow) };
                    }
                }
            }
            s.last_highlight = Highlight::Blue;
            run(&mut s, "caret.set", json!({"pos":pos(0,0)}));
            run(&mut s, "table.selectColumn", json!({}));
            let original = serde_json::to_value(&s.doc).unwrap();
            run(&mut s, "format.highlight", json!({}));
            for row in 0..2 {
                let p = s.doc.para_at(&pos(row, 0)).unwrap();
                assert_eq!(p.mark.highlight, Some(Highlight::Blue), "inherited={inherited}, empty={empty}");
                assert!(p.runs.iter().all(|r| r.props.highlight == Some(Highlight::Blue)));
            }
            run(&mut s, "format.highlight", json!({}));
            for row in 0..2 {
                let p = s.doc.para_at(&pos(row, 0)).unwrap();
                assert_eq!(p.mark.highlight, Some(Highlight::None));
                assert!(p.runs.iter().all(|r| r.props.highlight == Some(Highlight::None)));
                let other = s.doc.para_at(&pos(row, 1)).unwrap();
                assert_eq!(other.mark.highlight, Some(Highlight::Red));
                assert!(other.runs.iter().all(|r| r.props.highlight == Some(Highlight::Red)));
            }
            run(&mut s, "edit.undo", json!({}));
            run(&mut s, "edit.undo", json!({}));
            assert_eq!(serde_json::to_value(&s.doc).unwrap(), original);
            run(&mut s, "edit.redo", json!({}));
            assert_eq!(s.doc.para_at(&pos(1, 0)).unwrap().mark.highlight, Some(Highlight::Blue));
        }
    }
}

/// Fully selected marks participate even when the selection has no text runs or an
/// empty paragraph between blue runs; repeated toggles and undo preserve these targets.
#[test]
fn highlight_toggle_checks_ordinary_paragraph_marks() {
    use doc4me_doc::props::Highlight;
    for text in ["AB", "AB\n\nAB", "\n"] {
        let mut doc = doc4me_doc::Document::from_text(text);
        Arc::make_mut(&mut doc.styles).default_chr.highlight = Some(Highlight::Blue);
        let paths = doc.para_paths(StoryRef::Body);
        for path in &paths {
            let p = doc.para_mut(StoryRef::Body, path).unwrap();
            p.mark.highlight = Some(Highlight::Blue);
            for r in &mut p.runs {
                r.props.highlight = Some(Highlight::Blue);
            }
        }
        let mismatch = if text == "AB\n\nAB" { 1 } else { 0 };
        doc.para_mut(StoryRef::Body, &paths[mismatch]).unwrap().mark.highlight = Some(Highlight::Yellow);
        let original = serde_json::to_value(&doc).unwrap();
        let mut s = Session::new(doc);
        s.last_highlight = Highlight::Blue;
        run(&mut s, "select.all", json!({}));
        run(&mut s, "format.highlight", json!({}));
        for path in &paths {
            let p = s.doc.para(StoryRef::Body, path).unwrap();
            assert_eq!(p.mark.highlight, Some(Highlight::Blue), "text={text:?}");
            assert!(p.runs.iter().all(|r| r.props.highlight == Some(Highlight::Blue)));
        }
        run(&mut s, "format.highlight", json!({}));
        assert!(paths.iter().all(|p| s.doc.para(StoryRef::Body, p).unwrap().mark.highlight == Some(Highlight::None)));
        run(&mut s, "edit.undo", json!({}));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(serde_json::to_value(&s.doc).unwrap(), original);
    }
}

/// A partial text column excludes paragraph marks and text beyond its selected offsets,
/// so a different mark colour must not prevent clearing the selected blue characters.
#[test]
fn highlight_partial_column_ignores_unselected_marks() {
    use doc4me_doc::props::Highlight;
    let mut doc = doc4me_doc::Document::from_text("AB\nAB");
    for path in doc.para_paths(StoryRef::Body) {
        let p = doc.para_mut(StoryRef::Body, &path).unwrap();
        p.mark.highlight = Some(Highlight::Yellow);
        for r in &mut p.runs {
            r.props.highlight = Some(Highlight::Blue);
        }
    }
    let mut s = Session::new(doc);
    s.last_highlight = Highlight::Blue;
    run(&mut s, "select.column", json!({"anchor":Pos::body(0,0),"focus":Pos::body(1,1)}));
    run(&mut s, "format.highlight", json!({}));
    for row in 0..2 {
        let p = s.doc.para_at(&Pos::body(row, 0)).unwrap();
        assert_eq!(p.props_of_char(0).highlight, Some(Highlight::None));
        assert_eq!(p.props_of_char(1).highlight, Some(Highlight::Blue));
        assert_eq!(p.mark.highlight, Some(Highlight::Yellow));
    }
}

/// More Columns: unequal widths with a line between, as one undo step.
#[test]
fn unequal_columns_with_a_line_between() {
    let mut s = doc();
    let tw = sect(&s).text_width();
    s.run("layout.columns", &json!({"widths": [[150.0, 24.0], [tw - 174.0, 0.0]], "separator": true})).unwrap();
    let c = sect(&s).columns;
    assert_eq!((c.count, c.separator, c.widths.len()), (2, true, 2));
    assert_eq!(c.widths.first(), Some(&(150.0, 24.0)));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(sect(&s).columns, Columns::default());
    // Too wide, too narrow, too many, or nonsense: refused.
    for bad in [json!([[tw, 36.0], [100.0, 0.0]]), json!([[5.0, 0.0], [100.0, 0.0]]), json!(vec![[40.0, 0.0]; 13]), json!("x")] {
        assert!(s.run("layout.columns", &json!({"widths": bad})).is_err(), "{bad}");
    }
}

/// The Left and Right presets refuse text too narrow for two columns, as custom widths do.
#[test]
fn column_presets_refuse_text_that_is_too_narrow() {
    let mut s = doc();
    s.run("layout.margins", &json!({"top": 0, "bottom": 0, "left": 0, "right": 0})).unwrap();
    s.run("layout.size", &json!({"width": 60, "height": 600})).unwrap();
    for preset in ["left", "right"] {
        for space in [300, 36, 12] {
            assert!(s.run("layout.columns", &json!({"preset": preset, "space": space})).is_err(), "{preset} {space}");
            assert_eq!(sect(&s).columns, Columns::default());
        }
    }
    // With no gap the narrow column is 20 pt, which fits.
    s.run("layout.columns", &json!({"preset": "left", "space": 0})).unwrap();
    assert_eq!(sect(&s).columns.widths, [(20.0, 0.0), (40.0, 0.0)]);
}

/// Apply to: the whole document, or from the caret on (a continuous section break first).
#[test]
fn columns_apply_to_the_document_or_from_the_caret_on() {
    let mut s = doc();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("layout.columns", &json!({"count": 3, "apply": "document"})).unwrap();
    assert!(s.doc.sections().iter().all(|(_, x)| x.columns.count == 3));
    let mut s = doc();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("layout.columns", &json!({"count": 2, "apply": "forward"})).unwrap();
    let counts: Vec<u32> = s.doc.sections().iter().map(|(_, x)| x.columns.count).collect();
    assert_eq!(counts, vec![1, 2]);
    assert_eq!(s.doc.last_section.start, SectionStart::Continuous);
    assert!(s.run("layout.columns", &json!({"count": 2, "apply": "elsewhere"})).is_err());
}

/// Columns on selected text, as observed in Word: a continuous section break before
/// and after the selection, the columns on the section between, the rest left alone.
#[test]
fn columns_apply_to_the_selected_text() {
    let five = || Session::new(doc4me_doc::Document::from_text("p1\np2\nalpha beta gamma\np4\np5"));
    // A whole paragraph (a triple-click takes its mark): each break gets a paragraph of its own.
    let mut s = five();
    select(&mut s, (2, 0), (3, 0));
    let whole = s.selected_text();
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s), vec![(strs(&["p1", "p2", ""]), 1), (strs(&["alpha beta gamma", ""]), 2), (strs(&["p4", "p5"]), 1)]);
    assert!(s.doc.sections().iter().skip(1).all(|(_, x)| x.start == SectionStart::Continuous));
    assert_eq!(s.selected_text(), whole, "the paragraph stays selected");
    // The same paragraph again: its section changes, no new breaks.
    select(&mut s, (3, 0), (4, 0));
    s.run("layout.columns", &json!({"count": 3})).unwrap();
    assert_eq!(sections_of(&s).iter().map(|(_, n)| *n).collect::<Vec<_>>(), vec![1, 3, 1]);
    // Taking the section break along changes nothing more.
    select(&mut s, (3, 0), (5, 0));
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s).iter().map(|(_, n)| *n).collect::<Vec<_>>(), vec![1, 2, 1]);
    // One undo step takes the breaks and the columns away.
    let mut s = five();
    select(&mut s, (2, 0), (3, 0));
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(sections_of(&s), vec![(strs(&["p1", "p2", "alpha beta gamma", "p4", "p5"]), 1)]);

    // Words inside a paragraph: the breaks split it there.
    let mut s = five();
    select(&mut s, (2, 10), (2, 6));
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s), vec![(strs(&["p1", "p2", "alpha "]), 1), (strs(&["beta"]), 2), (strs(&[" gamma", "p4", "p5"]), 1)]);
    assert_eq!(s.selected_text(), "beta");
    assert!(s.sel.anchor > s.sel.focus, "a backward selection stays backward");

    // At the document's start no break goes before it, at its end none after.
    let mut s = five();
    select(&mut s, (0, 0), (1, 0));
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s), vec![(strs(&["p1", ""]), 2), (strs(&["p2", "alpha beta gamma", "p4", "p5"]), 1)]);
    let mut s = five();
    select(&mut s, (4, 0), (4, 2));
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s), vec![(strs(&["p1", "p2", "alpha beta gamma", "p4", ""]), 1), (strs(&["p5"]), 2)]);
    // Select All: the whole document, no breaks.
    let mut s = five();
    s.run("select.all", &json!({})).unwrap();
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s), vec![(strs(&["p1", "p2", "alpha beta gamma", "p4", "p5"]), 2)]);

    // Without a selection the caret's section changes; "selection" then needs one.
    let mut s = five();
    s.run("layout.columns", &json!({"count": 2})).unwrap();
    assert_eq!(sections_of(&s).len(), 1);
    assert!(s.run("layout.columns", &json!({"count": 2, "apply": "selection"})).is_err());
}

/// A table `cols` wide holding `cells` row by row, typed in with Tab; the caret ends in the
/// last cell.
fn typed_table(cols: usize, cells: &[&str]) -> Session {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": cells.len() / cols, "cols": cols}));
    for (k, c) in cells.iter().enumerate() {
        if k > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        if !c.is_empty() {
            run(&mut s, "text.insert", json!({"text": c}));
        }
    }
    s
}

/// The body as `T` for a table and the text of each paragraph.
fn body_outline(s: &Session) -> Vec<String> {
    s.doc.body.iter().map(|b| b.as_para().map_or_else(|| "T".to_string(), |p| p.text.clone())).collect()
}

fn cell_at(table: u32, r: u32, c: u32) -> serde_json::Value {
    json!({"story": "body", "path": [table, r, c, 0], "off": 0})
}

fn table_cell_text(t: &doc4me_doc::Table) -> String {
    t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect()
}

fn sections_of(s: &Session) -> Vec<(Vec<String>, u32)> {
    let mut from = 0;
    let mut out = Vec::new();
    for (end, x) in s.doc.sections() {
        let paras = (from..=end).map(|i| s.doc.para_at(&Pos::body(i, 0)).map(|p| p.text.clone()).unwrap_or_default()).collect();
        out.push((paras, x.columns.count));
        from = end + 1;
    }
    out
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}
