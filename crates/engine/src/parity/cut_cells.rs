//! Cut and the Spike over text that runs from one cell into another.
use super::*;
use crate::tests::body_texts;

/// A new row types in the font of the first character of the cell it was copied from. A bookmark's
/// or a comment's start in front of it is no character and has no font, and neither a content
/// control's placeholder nor a link passes on its style.
#[test]
fn new_table_rows_type_in_the_font_of_the_first_character() {
    // What is done to the "A2" of a cell "A2 sum" after it is set in Courier New.
    for (case, steps) in [
        ("a bookmark and a comment on it", vec![("insert.bookmark", json!({"name": "Total"})), ("review.newComment", json!({"text": "Check"}))]),
        ("a field in its place", vec![("insert.field", json!({"instr": "AUTHOR", "result": "Ann"}))]),
        ("an empty content control in its place", vec![("developer.datePicker", json!({}))]),
        ("a link on it", vec![("insert.link", json!({"url": "https://example.com"}))]),
    ] {
        let mut s = table_doc();
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 0, 0], "off": 2}}));
        run(&mut s, "text.insert", json!({"text": " sum"}));
        run(&mut s, "select.text", json!({"text": "A2"}));
        run(&mut s, "format.font", json!({"name": "Courier New"}));
        for (cmd, params) in steps {
            run(&mut s, "select.text", json!({"text": "A2"}));
            run(&mut s, cmd, params);
        }
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 2}}));
        run(&mut s, "text.tab", json!({}));
        run(&mut s, "text.insert", json!({"text": "new"}));
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        let p = t.rows[2].cells[0].blocks[0].as_para().unwrap();
        let typed = (p.plain_text(), p.props_at(0).font.clone(), p.props_at(0).style.clone());
        assert_eq!(typed, ("new".to_string(), Some("Courier New".to_string()), None), "{case}");
    }
}

fn body_table_cells(s: &Session) -> Vec<Vec<String>> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_table())
        .map(|t| {
            t.rows
                .iter()
                .flat_map(|r| r.cells.iter())
                .map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<String>())
                .collect()
        })
        .collect()
}

/// #5906: Cut and Spike across table cells with non-corner endpoints must preserve every removed character.
#[test]
fn cut_and_spike_across_table_cells_preserves_every_removed_character() {
    // 1. Test Spike then insertSpike
    {
        let mut s = s();
        run(&mut s, "insert.table", json!({"rows": 3, "cols": 3}));
        for (i, text) in ["R0C0", "R0C1", "R0C2", "R1C0", "R1C1", "R1C2", "R2C0", "R2C1", "R2C2"].iter().enumerate() {
            if i > 0 {
                run(&mut s, "text.tab", json!({}));
            }
            run(&mut s, "text.insert", json!({"text": text}));
        }

        // Set linear text range across non-corner cells: (0, 1) off 1 ("0C1") through (1, 1) off 3 ("R1C").
        // Traversed in linear document order: (0, 1) "0C1", (0, 2) "R0C2", (1, 0) "R1C0", (1, 1) "R1C".
        s.sel = crate::Selection {
            anchor: doc4me_doc::Pos { story: doc4me_doc::StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 1, 0]), off: 1 },
            focus: doc4me_doc::Pos { story: doc4me_doc::StoryRef::Body, path: doc4me_doc::Path(vec![0, 1, 1, 0]), off: 3 },
        };
        s.column = None;

        run(&mut s, "edit.spike", json!({}));

        // Verify the table content after spike:
        // (0, 1) has "R" remaining, (0, 2) emptied, (1, 0) emptied, (1, 1) has "1" remaining.
        let cells_after = body_table_cells(&s);
        assert_eq!(
            cells_after,
            vec![vec!["R0C0".to_string(), "R".into(), "".into(), "".into(), "1".into(), "R1C2".into(), "R2C0".into(), "R2C1".into(), "R2C2".into(),]]
        );

        // Paste the spike at the end of the document: all 4 removed pieces must be present.
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "edit.insertSpike", json!({}));
        let texts = body_texts(&s);
        assert!(
            texts.iter().any(|t| t == "0C1")
                && texts.iter().any(|t| t == "R0C2")
                && texts.iter().any(|t| t == "R1C0")
                && texts.iter().any(|t| t == "R1C"),
            "every removed character must be preserved and inserted from spike, got: {:?}",
            texts
        );
    }

    // 2. Test Cut then paste
    {
        let mut s = s();
        run(&mut s, "insert.table", json!({"rows": 3, "cols": 3}));
        for (i, text) in ["R0C0", "R0C1", "R0C2", "R1C0", "R1C1", "R1C2", "R2C0", "R2C1", "R2C2"].iter().enumerate() {
            if i > 0 {
                run(&mut s, "text.tab", json!({}));
            }
            run(&mut s, "text.insert", json!({"text": text}));
        }

        s.sel = crate::Selection {
            anchor: doc4me_doc::Pos { story: doc4me_doc::StoryRef::Body, path: doc4me_doc::Path(vec![0, 0, 1, 0]), off: 1 },
            focus: doc4me_doc::Pos { story: doc4me_doc::StoryRef::Body, path: doc4me_doc::Path(vec![0, 1, 1, 0]), off: 3 },
        };
        s.column = None;

        run(&mut s, "edit.cut", json!({}));

        let cells_after_cut = body_table_cells(&s);
        assert_eq!(
            cells_after_cut,
            vec![vec!["R0C0".to_string(), "R".into(), "".into(), "".into(), "1".into(), "R1C2".into(), "R2C0".into(), "R2C1".into(), "R2C2".into(),]]
        );

        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "edit.paste", json!({}));
        let texts_cut = body_texts(&s);
        assert!(
            texts_cut.iter().any(|t| t == "0C1")
                && texts_cut.iter().any(|t| t == "R0C2")
                && texts_cut.iter().any(|t| t == "R1C0")
                && texts_cut.iter().any(|t| t == "R1C"),
            "every removed character must be preserved and inserted from cut, got: {:?}",
            texts_cut
        );
    }
}
