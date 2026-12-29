//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/tests.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
/// A column with a cell merged across the table is not the whole table: Backspace and Delete Columns take that column alone,
/// as without a merged cell, and Cut leaves the table.
#[test]
fn a_column_with_a_cell_merged_across_is_not_the_whole_table() {
    let cells = |s: &Session| body_table_cells(s).concat();
    for merged in [None, Some(0), Some(1), Some(2)] {
        let mut s = table3_doc();
        if let Some(row) = merged {
            select_table_cells(&mut s, (row, row), (0, 2));
            run(&mut s, "table.merge", json!({}));
        }
        let before = cells(&s);
        for (col, letter) in ["A", "B", "C"].into_iter().enumerate() {
            // The merged cell holds the text of its three cells.
            let is_merged = |cell: &String| cell.len() > 2;
            let kept: Vec<String> = before.iter().filter(|cell| is_merged(cell) || !cell.starts_with(letter)).cloned().collect();
            let emptied: Vec<String> =
                before.iter().map(|cell| if is_merged(cell) || cell.starts_with(letter) { String::new() } else { cell.clone() }).collect();
            for (command, left) in [("text.backspace", &kept), ("table.deleteColumn", &kept), ("text.delete", &emptied), ("edit.cut", &emptied)] {
                select_table_cells(&mut s, (0, 2), (col, col));
                run(&mut s, command, json!({}));
                assert_eq!(cells(&s), *left, "{command}, column {letter}, merged row {merged:?}");
                run(&mut s, "edit.undo", json!({}));
                assert_eq!(cells(&s), before, "one undo step: {command}, column {letter}, merged row {merged:?}");
            }
        }
    }
    // Every row one cell: the selected column has every cell, and is the table.
    let mut s = table3_doc();
    for row in 0..3 {
        select_table_cells(&mut s, (row, row), (0, 2));
        run(&mut s, "table.merge", json!({}));
    }
    select_table_cells(&mut s, (0, 2), (0, 0));
    run(&mut s, "edit.cut", json!({}));
    assert_eq!(body_table_cells(&s), Vec::<Vec<String>>::new());
}

/// Merge A1 and B1, then remove C3 without shrinking the grid. Start in B3.
fn table_with_a_short_last_row() -> Session {
    let mut s = table3_doc();
    select_table_cells(&mut s, (0, 0), (0, 1));
    run(&mut s, "table.merge", json!({}));
    select_table_cells(&mut s, (2, 2), (2, 2));
    run(&mut s, "table.deleteCells", json!({}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 2, 1, 0], "off": 0}}));
    s
}

#[test]
fn deleting_columns_from_a_short_row_keeps_the_column_beyond_it() {
    let mut s = table_with_a_short_last_row();
    run(&mut s, "table.selectRow", json!({}));
    let before = s.doc.clone();
    run(&mut s, "table.deleteColumn", json!({}));
    assert_eq!(table_texts(&s), [["C1"], ["C2"]]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before);
}

/// #9803: hand-written cover sidebar using the OOXML page and margin shares. Its
/// fixed extent is much smaller than the space it should occupy on either paper size.
#[test]
fn docx_sidebar_follows_the_paper_size_after_saving_and_reopening() {
    let body = r#"<w:p><w:r><w:drawing>
        <wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:wp14="http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
            simplePos="0" relativeHeight="1" behindDoc="1" locked="0" layoutInCell="1" allowOverlap="1">
            <wp:simplePos x="0" y="0"/>
            <wp:positionH relativeFrom="page"><wp:posOffset>0</wp:posOffset></wp:positionH>
            <wp:positionV relativeFrom="page"><wp:posOffset>0</wp:posOffset></wp:positionV>
            <wp:extent cx="635000" cy="1270000"/>
            <wp:wrapNone/><wp:docPr id="1" name="Sidebar"/>
            <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
                <wps:wsp><wps:cNvSpPr/><wps:spPr>
                    <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
                    <a:solidFill><a:srgbClr val="146280"/></a:solidFill>
                </wps:spPr><wps:bodyPr/></wps:wsp>
            </a:graphicData></a:graphic>
            <wp14:sizeRelH relativeFrom="margin"><wp14:pctWidth>25000</wp14:pctWidth></wp14:sizeRelH>
            <wp14:sizeRelV relativeFrom="page"><wp14:pctHeight>100000</wp14:pctHeight></wp14:sizeRelV>
        </wp:anchor>
    </w:drawing></w:r><w:r><w:t>Cover</w:t></w:r></w:p>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/>
    <w:pgMar w:left="1440" w:right="1440" w:top="1440" w:bottom="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let open = |bytes: &[u8]| Session::new(crate::io::open_bytes("cover.docx", bytes).unwrap());
    let check = |s: &Session| {
        let layout = s.export_layout();
        let page = &layout.pages[0];
        let rect = layout.object(&Pos::body(0, 0), 0).unwrap().rect;
        assert!((rect.h - page.h).abs() < 0.5, "the sidebar spans the page: {rect:?}");
        assert!((rect.w - page.body.w / 4.0).abs() < 0.5, "width follows the text area: {rect:?}");
        rect
    };
    let mut s = open(&docx_with_styles(body, ""));
    let letter = check(&s);
    s.run("layout.size", &json!({"name": "A4"})).unwrap();
    let a4 = check(&s);
    assert!(a4.h > letter.h && a4.w < letter.w, "the two shares follow the new page independently");
    let saved = crate::io::save_bytes("cover.docx", &s.doc).unwrap();
    let mut reopened = open(&saved);
    check(&reopened);
    reopened.run("layout.size", &json!({"name": "Letter"})).unwrap();
    let restored = check(&reopened);
    assert!((restored.h - letter.h).abs() < 0.5 && (restored.w - letter.w).abs() < 0.5, "both shares survived the round trip");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn exporting_to_another_format_does_not_count_as_a_document_save() {
    let dir = scratch_dir("export-save-stamps");
    let original = dir.join("original.docx");
    let mut doc = doc4me_doc::Document::from_text("Original");
    doc.core.modified = "2024-01-02T03:04:05Z".into();
    doc.core.revision = 7;
    doc.core.last_modified_by = "Previous editor".into();
    std::fs::write(&original, doc4me_docx::write(&doc).unwrap()).unwrap();
    let mut s = s();
    run(&mut s, "file.open", json!({"path":original.to_string_lossy()}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.insert", json!({"text":" edited"}));
    run(&mut s, "view.zoom", json!({"value":125}));
    let before = s.doc.core.clone();
    let zoom = s.doc.settings.zoom;
    for extension in ["pdf", "txt"] {
        let export = dir.join(format!("export.{extension}"));
        let result = run(&mut s, "file.save", json!({"path":export.to_string_lossy()}));
        assert_eq!(result["saved"], true);
        assert!(export.is_file());
        assert_eq!(s.path.as_deref(), Some(original.as_path()));
        assert!(s.dirty);
        assert_eq!(s.doc.core, before, "{extension} changed the document's save metadata");
        assert_eq!(s.doc.settings.zoom, zoom);
    }
    run(&mut s, "file.save", json!({}));
    let saved = crate::io::open_path(&original).unwrap();
    assert_eq!(saved.core.revision, before.revision + 1);
    assert_ne!(saved.core.modified, before.modified);
    assert_eq!(saved.plain_text(StoryRef::Body), "Original edited");
    std::fs::remove_dir_all(dir).unwrap();
}

struct CaptureLog;
thread_local! {
    /// Records logged on this thread while a capture is active (`None` = not capturing).
    static CAPTURED: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

impl log::Log for CaptureLog {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        CAPTURED.with(|c| {
            if let Some(v) = c.borrow_mut().as_mut() {
                v.push(format!("{}: {}", r.level(), r.args()));
            }
        });
    }
    fn flush(&self) {}
}

/// The warnings `f` logs that start with `"{LEVEL}: {prefix}"`, captured per thread so parallel tests don't mix their records.
fn captured_warnings<R>(prefix: &str, f: impl FnOnce() -> R) -> (R, Vec<String>) {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let _ = log::set_logger(&CaptureLog);
        log::set_max_level(log::LevelFilter::Warn);
    });
    CAPTURED.with(|c| *c.borrow_mut() = Some(Vec::new()));
    let r = f();
    let warnings = CAPTURED.with(|c| c.borrow_mut().take()).unwrap_or_default();
    let ours = format!("WARN: {prefix}");
    (r, warnings.into_iter().filter(|w| w.starts_with(&ours)).collect())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn markdown_head_read_failure_logs_no_path_and_falls_back() {
    let path = std::env::temp_dir().join("doc4me-secret-client-name/missing.md").to_string_lossy().into_owned();
    let (text, logs) = captured_warnings("file.open:", || cmd::file::markdown_file_text(&path, &json!({})));
    assert!(text.is_empty(), "falls back to no kept text");
    assert_eq!(logs, ["WARN: file.open: cannot read the head of the Markdown file"]);
    for l in &logs {
        assert!(!l.contains("secret-client-name") && !l.contains("missing.md"), "{l}");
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

/// A DOCX package with `body` and the paragraph `styles` after a default Normal style.
fn docx_with_styles(body: &str, styles: &str) -> Vec<u8> {
    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
    const TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, value) in [
        ("word/document.xml", format!(r#"<w:document {W}><w:body>{body}</w:body></w:document>"#)),
        (
            "word/styles.xml",
            format!(
                r#"<w:styles {W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>{styles}</w:styles>"#
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{TYPE}/styles" Target="styles.xml"/></Relationships>"#),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="main" Type="{TYPE}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, value.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Select whole cells of the body's table: rows and grid columns, both inclusive.
fn select_table_cells(s: &mut Session, rows: (usize, usize), cols: (usize, usize)) {
    let tp = doc4me_doc::Path(vec![1]);
    let t = s.doc.table(StoryRef::Body, &tp).unwrap();
    let cells: std::collections::BTreeSet<(usize, usize)> = (rows.0..=rows.1)
        .flat_map(|r| (0..t.rows[r].cells.len()).map(move |c| (r, c)))
        .filter(|&(r, c)| {
            let from = t.grid_col(r, c);
            from <= cols.1 && from + t.rows[r].cells[c].span() > cols.0
        })
        .collect();
    let whole_table = cells.len() == t.rows.iter().map(|r| r.cells.len()).sum::<usize>();
    let corner = |(r, c): (usize, usize)| Pos::new(StoryRef::Body, doc4me_doc::Path(vec![1, r as u32, c as u32, 0]), 0);
    let mut focus = corner(*cells.last().unwrap());
    focus.off = s.doc.para_at(&focus).unwrap().len();
    s.sel = Selection { anchor: corner(*cells.first().unwrap()), focus };
    s.table_selection = Some(std::sync::Arc::new(crate::TableSelection { sel: s.sel.clone(), story: StoryRef::Body, table: tp, cells, whole_table }));
    assert!(s.selected_table_cells().is_some());
}

/// A 3×3 table "A1 B1 C1 / A2 B2 C2 / A3 B3 C3" after an "Intro" paragraph (#1744).
fn table3_doc() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Intro"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 3}));
    for (i, t) in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    s
}

/// The column is copied and cleared alike: the merged cell whole, and nothing of the column beside it.
#[test]
fn cutting_the_column_ending_in_a_short_row_clears_every_cell_it_copies() {
    let mut s = table_with_a_short_last_row();
    run(&mut s, "table.selectColumn", json!({}));
    let before = s.doc.clone();
    run(&mut s, "edit.cut", json!({}));
    let cut = s.doc.clone();
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(body_table_cells(&s), [vec!["A1B1", "B2", "B3"], vec!["", "C1", "A2", "", "C2", "A3", ""]]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, cut);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, before);
}

/// Contents that can't be deleted refuse the cut of the column they are in, not of the one beside it.
#[test]
fn cutting_a_column_checks_the_lock_of_its_own_cells() {
    for (col, refused) in [(1, true), (2, false)] {
        let mut s = table_with_a_short_last_row();
        let b3 = s.sel.focus.clone();
        // The merged cell of the first row, then the column's own.
        let column = [(0, 0), (1, 1), (2, 1)];
        let cell = Pos::new(StoryRef::Body, Path(vec![1, 1, col, 0]), 0);
        run(&mut s, "caret.set", json!({"pos": cell}));
        run(&mut s, "developer.checkBox", json!({"tag": "keep"}));
        assert!(s.doc.control_ranges(StoryRef::Body).iter().any(|r| r.start == cell && !r.control.block));
        run(&mut s, "developer.properties", json!({"control": "keep", "lockDelete": true}));
        run(&mut s, "caret.set", json!({"pos": b3}));
        run(&mut s, "table.selectColumn", json!({}));
        let before = s.doc.clone();
        let cut = s.run("edit.cut", &json!({}));
        assert_eq!(cut.is_err(), refused, "column {col}");
        if refused {
            assert!(s.status.contains("can't be deleted"), "{}", s.status);
            assert_eq!(s.doc, before);
            assert_eq!(crate::cmd::table::selected_cells(&s), column);
        } else {
            assert!(!s.doc.para_at(&cell).unwrap().is_empty(), "C2 is another column's");
            run(&mut s, "edit.undo", json!({}));
            assert_eq!(s.doc, before);
        }
    }
}

/// Under Track Changes a cut strikes the column that was cut, not the cells beside it; pasted right after, it is a move,
/// and rejecting everything gives the table back.
#[test]
fn a_tracked_cut_of_a_column_strikes_that_column_only() {
    let struck = |s: &Session| -> Vec<String> {
        let Block::Table(t) = s.doc.body[1].as_ref() else { panic!("the table") };
        let paras = t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).filter_map(|b| b.as_para());
        paras.filter(|p| p.run_ranges().any(|(_, c)| c.del.is_some())).map(|p| p.text.to_string()).collect()
    };
    let mut s = table3_doc();
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 0}}));
    run(&mut s, "table.selectColumn", json!({}));
    let before = s.doc.clone();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "edit.cut", json!({}));
    assert_eq!(struck(&s), ["B1", "B2", "B3"]);
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "edit.paste", json!({}));
    let changes = run(&mut s, "review.changes", json!({}));
    let kinds = |kind: &str| changes.as_array().unwrap().iter().filter(|c| c["kind"] == kind).filter_map(|c| c["text"].as_str()).collect::<String>();
    assert_eq!((kinds("moveFrom").as_str(), kinds("delete").as_str()), ("B1B2B3", ""));
    // Rejected, the pasted table is gone and the first is as it was.
    run(&mut s, "review.rejectAll", json!({}));
    let texts = |d: &Document| -> Vec<Vec<String>> {
        let table = |b: &std::sync::Arc<Block>| match b.as_ref() {
            Block::Table(t) => Some(t.rows.iter().flat_map(|r| &r.cells).map(|c| c.blocks[0].as_para().unwrap().text.to_string()).collect()),
            _ => None,
        };
        d.body.iter().filter_map(table).collect()
    };
    assert_eq!(texts(&s.doc), texts(&before));
}

/// A table put in under Track Changes is an insertion of its rows: Reject takes the whole table away again, Accept keeps
/// it, and its text is not needed for either.
#[test]
fn a_table_inserted_under_track_changes_goes_with_reject() {
    let tables = |s: &Session| s.doc.body.iter().filter(|b| matches!(b.as_ref(), Block::Table(_))).count();
    for paste in [false, true] {
        for (answer, kept) in [("review.rejectAll", 0), ("review.acceptAll", 1)] {
            let mut s = s();
            run(&mut s, "document.setText", json!({"text": "Intro"}));
            if paste {
                let mut from = Session::new(Document::new());
                run(&mut from, "insert.table", json!({"rows": 2, "cols": 2}));
                run(&mut from, "table.selectTable", json!({}));
                run(&mut from, "edit.copy", json!({}));
                s.clipboard = from.clipboard.clone();
                s.clipboard_text = from.clipboard_text.clone();
            }
            run(&mut s, "review.trackChanges", json!({"value": true}));
            run(&mut s, "caret.docEnd", json!({}));
            if paste {
                run(&mut s, "edit.paste", json!({}));
            } else {
                run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
            }
            assert_eq!(tables(&s), 1);
            let changes = run(&mut s, "review.changes", json!({}));
            assert_eq!(changes.as_array().unwrap().iter().filter(|c| c["kind"] == "rowInsert").count(), 2, "pasted: {paste}");
            run(&mut s, answer, json!({}));
            assert_eq!(tables(&s), kept, "{answer}, pasted: {paste}");
            assert!(s.doc.plain_text(StoryRef::Body).starts_with("Intro"));
        }
    }
}
