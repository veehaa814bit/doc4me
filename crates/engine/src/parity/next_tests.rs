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

/// A table of three by three whose cells hold much of what a command can change: text, a tracked insertion, a
/// highlight, a field, an equation and Chinese; its middle column is selected.
fn full_table3() -> Session {
    let mut s = table3_doc();
    s.author = "Somchai".into();
    let at = |r: i32, c: i32| json!({"pos": {"story": "body", "path": [1, r, c, 0], "off": 0}});
    for r in 0..3 {
        for c in 0..3 {
            run(&mut s, "caret.set", at(r, c));
            run(&mut s, "insert.equation", json!({"linear": "x^2", "edit": false}));
            run(&mut s, "caret.set", at(r, c));
            run(&mut s, "insert.field", json!({"instr": "AUTHOR", "result": "Me"}));
            run(&mut s, "caret.set", at(r, c));
            run(&mut s, "text.insert", json!({"text": "汉 "}));
        }
    }
    run(&mut s, "review.trackChanges", json!({"value": true}));
    for r in 0..3 {
        for c in 0..3 {
            run(&mut s, "caret.set", at(r, c));
            run(&mut s, "text.insert", json!({"text": "new "}));
        }
    }
    run(&mut s, "review.trackChanges", json!({"value": false}));
    run(&mut s, "caret.set", at(0, 0));
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "format.highlight", json!({"color": "yellow"}));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "caret.set", at(1, 1));
    run(&mut s, "table.selectColumn", json!({}));
    s
}

fn first_table(s: &Session) -> Option<doc4me_doc::Table> {
    s.doc.body.iter().find_map(|b| if let Block::Table(t) = b.as_ref() { Some(t.clone()) } else { None })
}

/// What is in the cells to the left and the right of the middle column.
fn beside(t: &doc4me_doc::Table) -> Vec<Vec<std::sync::Arc<Block>>> {
    t.rows.iter().flat_map(|r| [0, 2].into_iter().filter_map(|c| r.cells.get(c)).map(|c| c.blocks.clone())).collect()
}

/// The ends of a selected column have the cells beside it between them: no command takes those for selected too.
#[test]
fn no_command_changes_the_cells_beside_a_selected_column() {
    let one = [
        json!({}),
        json!({"value": true}),
        json!({"value": false}),
        json!({"value": 20}),
        json!({"value": "Heading 1"}),
        json!({"value": "Arial"}),
        json!({"value": "#FF0000"}),
        json!({"value": "center"}),
        json!({"color": "#FF0000"}),
        json!({"color": null}),
        json!({"name": "Heading 1"}),
        json!({"style": "Heading 1"}),
        json!({"size": 20}),
        json!({"pt": 20}),
        json!({"delta": 1}),
        json!({"mode": "upper"}),
        json!({"kind": "upper"}),
        json!({"kind": "plainText"}),
        json!({"url": "https://example.org"}),
        json!({"tag": "ja-JP"}),
        json!({"lang": "th-TH"}),
        json!({"level": 1}),
        json!({"level": "paragraphStyle"}),
        json!({"level": "paragraphFormatting"}),
        json!({"to": "traditional"}),
        json!({"left": 20, "right": 20, "before": 20, "after": 20, "line": 2}),
        json!({"width": 30}),
        json!({"side": "all", "style": "single", "width": 1, "color": "#FF0000"}),
    ];
    // These act on the document, on the last change or on the table as a whole.
    let whole = [
        "document.setText",
        "edit.undo",
        "mailings.envelopes",
        "mailings.labels",
        "styles.updateToMatch",
        "review.acceptAll",
        "review.rejectAll",
        "review.compare",
        "review.combine",
        "table.split",
        "table.splitTable",
        "table.toText",
        "tools.autoSummarize",
        "tools.listCommands",
    ];
    let mut found = Vec::new();
    let mut ran = 0;
    let base = full_table3();
    let before = first_table(&base).unwrap();
    for spec in crate::cmd::registry().all() {
        if ["file.", "view.", "select.", "caret.", "table.delete", "table.insert"].iter().any(|p| spec.id.starts_with(p))
            || crate::tests::reaches_files(spec.id)
        {
            continue;
        }
        for params in &one {
            let mut s = Session::new(base.doc.clone());
            s.painter = base.painter.clone();
            s.author = "Somchai".into();
            run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 0}}));
            run(&mut s, "table.selectColumn", json!({}));
            if s.run(spec.id, params).is_err() {
                continue;
            }
            ran += 1;
            let kept = first_table(&s).is_some_and(|after| {
                // A column deleted leaves the two beside it.
                let two = after.rows.iter().all(|r| r.cells.len() == 2);
                let cells: Vec<_> =
                    if two { after.rows.iter().flat_map(|r| r.cells.iter().map(|c| c.blocks.clone())).collect() } else { beside(&after) };
                cells == beside(&before)
            });
            if !kept {
                found.push(format!("{} {params}", spec.id));
                break;
            }
        }
    }
    println!("ran {ran}");
    assert!(ran > 1000, "{ran}");
    let wrong: Vec<_> = found.iter().filter(|f| !whole.iter().any(|w| f.split(' ').next() == Some(w))).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Accept and Reject act on the changes in the selected cells, and Accept All on every change.
#[test]
fn accepting_a_column_leaves_the_changes_of_the_cells_beside_it() {
    let changed = |s: &Session| -> Vec<bool> {
        let t = first_table(s).unwrap();
        t.rows
            .iter()
            .flat_map(|r| r.cells.iter())
            .map(|c| c.blocks.iter().filter_map(|b| b.as_para()).any(|p| p.run_ranges().any(|(_, c)| c.ins.is_some() || c.del.is_some())))
            .collect()
    };
    for (id, text) in [("review.accept", true), ("review.reject", false)] {
        let mut s = full_table3();
        assert_eq!(changed(&s), vec![true; 9]);
        run(&mut s, id, json!({}));
        assert_eq!(changed(&s), [true, false, true, true, false, true, true, false, true], "{id}");
        let t = first_table(&s).unwrap();
        let middle = t.rows[1].cells[1].blocks[0].as_para().unwrap().plain_text();
        assert_eq!(middle.contains("new"), text, "{id}: {middle}");
        assert!(t.rows[1].cells[0].blocks[0].as_para().unwrap().plain_text().contains("new"));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(changed(&s), vec![true; 9]);
    }
    let mut s = full_table3();
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(changed(&s), vec![false; 9]);
}

/// A link, copied formatting and a style updated to match go on the selected cells alone.
#[test]
fn formatting_of_every_kind_stays_in_the_selected_column() {
    let cells = |s: &Session, f: &dyn Fn(&Paragraph) -> bool| -> Vec<bool> {
        let t = first_table(s).unwrap();
        t.rows.iter().flat_map(|r| r.cells.iter()).map(|c| c.blocks[0].as_para().is_some_and(f)).collect()
    };
    let column = [false, true, false, false, true, false, false, true, false];
    let mut s = table3_doc();
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 0}}));
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://example.org"}));
    assert_eq!(cells(&s, &|p| p.props_of_char(0).link.is_some()), column);
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "para.align", json!({"value": "right"}));
    run(&mut s, "styles.updateToMatch", json!({"style": "Heading 2"}));
    assert_eq!(cells(&s, &|p| p.props.style.as_deref() == Some("Heading2")), column, "the cells beside keep their style");

    // Formatting picked up in the text above and put on a column.
    let mut s = table3_doc();
    run(&mut s, "select.text", json!({"text": "Intro"}));
    run(&mut s, "format.italic", json!({}));
    run(&mut s, "para.align", json!({"value": "right"}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 0}}));
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "edit.pasteFormat", json!({}));
    assert_eq!(cells(&s, &|p| p.props_of_char(0).italic == Some(true)), column);
    assert_eq!(cells(&s, &|p| p.props.align.is_some()), column);
}

/// What is kept, read aloud, found or listed of a selected column is that column's.
#[test]
fn what_is_taken_from_a_selected_column_is_its_own() {
    let picked = || {
        let mut s = table3_doc();
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 1, 1, 0], "off": 0}}));
        run(&mut s, "table.selectColumn", json!({}));
        s
    };
    let of = |f: &doc4me_doc::edit::Fragment| f.plain_text().split_whitespace().map(str::to_string).collect::<Vec<_>>();
    let mut s = picked();
    run(&mut s, "insert.quickParts", json!({"save": "Column"}));
    assert_eq!(of(&s.building_blocks["Column"]), ["B1", "B2", "B3"]);
    // Move Text can't carry cells: said at once, not when it is put down.
    for id in ["edit.moveText", "edit.copyText"] {
        assert!(s.run(id, &json!({})).unwrap_err().to_string().contains("whole cells"));
        assert!(s.move_text.is_none());
    }
    run(&mut s, "edit.spike", json!({}));
    assert_eq!(of(&s.building_blocks[crate::cmd::edit::SPIKE]), ["B1", "B2", "B3"]);
    assert_eq!(text(&s).split_whitespace().collect::<Vec<_>>(), ["Intro", "A1", "C1", "A2", "C2", "A3", "C3"]);

    // Find in the selection, and after an edit above the table.
    let mut s = picked();
    let found = run(&mut s, "edit.advancedFind", json!({"text": "2", "in": "selection"}));
    assert_eq!((found["count"].clone(), found["matches"][0]["start"]["path"].clone()), (json!(1), json!([1, 1, 1, 0])));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "text.insert", json!({"text": "22 "}));
    assert_eq!(s.find_results().iter().map(|(a, _)| a.path.0.clone()).collect::<Vec<_>>(), [[1, 1, 1, 0]]);
    // With another row nothing tells which cells they were.
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 0, 0, 0], "off": 0}}));
    run(&mut s, "table.insertRowAbove", json!({}));
    assert!(s.find_results().is_empty());

    // Fields, and what Read Aloud reads.
    let mut s = full_table3();
    let fields = run(&mut s, "fields.selected", json!({}));
    assert_eq!(fields.as_array().map(Vec::len), Some(3), "{fields}");
    let read: String = s.selected_pieces().iter().flat_map(|(a, b)| crate::speech::sentences(&s.doc, a, Some(b), false)).map(|u| u.text).collect();
    assert!(read.contains("B1") && read.contains("B3") && !read.contains("A2") && !read.contains("C1"), "{read}");
}

/// Bold on a column with equations makes the equations of that column bold, and no others.
#[test]
fn bold_on_a_column_reaches_its_equations_only() {
    let mut s = full_table3();
    let math = |s: &Session| -> Vec<String> {
        let t = first_table(s).unwrap();
        t.rows
            .iter()
            .flat_map(|r| r.cells.iter())
            .map(|c| {
                let p = c.blocks[0].as_para().unwrap();
                p.objects.iter().filter(|o| matches!(o, doc4me_doc::InlineObject::Equation { .. })).map(|o| format!("{o:?}")).collect()
            })
            .collect()
    };
    let before = math(&s);
    assert!(before.iter().all(|m| !m.is_empty()));
    run(&mut s, "format.bold", json!({}));
    let after = math(&s);
    let changed: Vec<bool> = before.iter().zip(&after).map(|(a, b)| a != b).collect();
    assert_eq!(changed, [false, true, false, false, true, false, false, true, false]);
    assert!(s.selected_table_cells().is_some(), "the column stays selected");
}

/// Blank lines go between the paragraphs of a cell, not under the only paragraph of one.
#[test]
fn blank_lines_go_between_the_paragraphs_of_the_selected_cells() {
    let mut s = table3_doc();
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 0, 1, 0], "off": 2}}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "more"}));
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "para.blankBetween", json!({}));
    let t = first_table(&s).unwrap();
    let sizes: Vec<usize> = t.rows.iter().flat_map(|r| r.cells.iter()).map(|c| c.blocks.len()).collect();
    assert_eq!(sizes, [1, 3, 1, 1, 1, 1, 1, 1, 1]);
    run(&mut s, "outline.promoteToHeading1", json!({}));
    let t = first_table(&s).unwrap();
    let heads = t.rows.iter().flat_map(|r| r.cells.iter()).map(|c| c.blocks[0].as_para().unwrap().props.style.as_deref() == Some("Heading1"));
    assert_eq!(heads.collect::<Vec<_>>(), [false, true, false, false, true, false, false, true, false]);
}
