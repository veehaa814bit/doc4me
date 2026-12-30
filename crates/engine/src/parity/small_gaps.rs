//! Small rules that differed: malformed list ids, a move over a failed command, a picked canvas
//! member, template names, hidden drawings, and free connector ends in a scaled group.

use crate::{CmdError, Selection, Session};
use doc4me_doc::connector::{ConnEnd, ShapeExtra};
use doc4me_doc::para::{Float, GroupChild, InlineObject, ShapeKind};
use doc4me_doc::{Document, Path, Pos, StoryRef};
use serde_json::{Value, json};

fn s() -> Session {
    Session::new(Document::new())
}

fn shape(kind: ShapeKind, extra: ShapeExtra, float: Float) -> InlineObject {
    InlineObject::Shape {
        kind,
        w: 40.0,
        h: 20.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float,
        story: None,
        freeform: None,
        effects: Default::default(),
        extra,
    }
}

#[test]
fn a_malformed_list_id_never_reads_as_another_list() {
    let mut s = s();
    s.run("document.setText", &json!({"text": "One"})).unwrap();
    let num = s.run("list.define", &json!({"levels": [{"text": "Keep %1."}]})).unwrap()["num"].clone();
    let before = s.doc.clone();
    for bad in [json!(-1), json!(1.5), json!("1"), Value::Null, json!([])] {
        for id in ["list.get", "list.define"] {
            let r = s.run(id, &json!({"num": bad, "levels": [{"text": "%1)"}]}));
            assert!(matches!(r, Err(CmdError::Params(_))), "{id} took {bad}: {r:?}");
        }
    }
    assert_eq!(s.doc, before);
    assert_eq!(s.run("list.get", &json!({})).unwrap()["num"], num, "left out, it is the caret's list");
}

#[test]
fn a_command_that_fails_leaves_the_tracked_cut_waiting_for_its_paste() {
    let mut s = s();
    s.run("document.setText", &json!({"text": "First.\nSecond.\nThird."})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}})).unwrap();
    s.run("edit.cut", &json!({})).unwrap();
    assert!(s.run("format.charStyle", &json!({"style": "NoSuchStyle"})).is_err());
    s.run("caret.set", &json!({"pos": {"block": 0, "off": 0}})).unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    assert!(!s.doc.revisions.is_empty() && s.doc.revisions.iter().all(|r| r.move_name.is_some()), "{:?}", s.doc.revisions);
}

#[test]
fn a_page_break_never_replaces_a_canvas_whose_member_is_picked() {
    let mut s = s();
    s.run("insert.canvas", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
    s.run("select.member", &json!({"index": 0})).unwrap();
    let before = s.doc.clone();
    for id in ["insert.pageBreak", "insert.blankPage"] {
        assert!(matches!(s.run(id, &json!({})), Err(CmdError::Disabled(_))), "{id}");
        assert_eq!(s.doc, before, "{id}");
    }
    // A hidden member can't be picked.
    let pos = crate::cmd::canvas::selected_canvas(&s).unwrap().0;
    let Some(InlineObject::Group { children, .. }) = s.doc.para_mut(pos.story, &pos.path).unwrap().object_at_mut(pos.off) else { panic!() };
    children[0].obj.float_mut().unwrap().hidden = true;
    assert!(crate::cmd::canvas::selected_member(&s).is_none());
}

#[test]
fn saving_a_template_keeps_its_extension() {
    let dir = std::env::temp_dir().join(format!("doc4me-save-template-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = s();
    for (asked, saved) in [("A.dotm", "A.dotm"), ("B.DOTX", "B.DOTX"), ("C", "C.dotx")] {
        let r = s.run("file.saveTemplate", &json!({"path": dir.join(asked).to_string_lossy()})).unwrap();
        assert_eq!(r["path"], json!(dir.join(saved).to_string_lossy()));
        assert!(dir.join(saved).is_file());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_free_connector_end_in_a_stretched_group_stays_where_it_was_drawn() {
    // The group is drawn twice as wide as its members' space, and the connector is turned.
    let link = ShapeExtra { start: Some(ConnEnd { id: 7, site: 3 }), ..Default::default() };
    let mut group = InlineObject::Group {
        w: 400.0,
        h: 300.0,
        ch_w: 200.0,
        ch_h: 300.0,
        float: Float::default(),
        canvas: None,
        children: vec![
            GroupChild { x: 100.0, y: 200.0, obj: shape(ShapeKind::Rectangle, ShapeExtra { id: 7, ..Default::default() }, Float::default()) },
            GroupChild { x: 10.0, y: 30.0, obj: shape(ShapeKind::StraightConnector, link, Float { rot: 90.0, ..Default::default() }) },
        ],
    };
    // Where the free end is drawn: the frame scaled first, then turned about its middle.
    let end = |g: &InlineObject| {
        let ([x, y, w, h], o) = g.group_rects(0.0, 0.0, 400.0, 300.0)[1];
        let (_, _, f) = o.frame().unwrap();
        let (ex, ey) = (if f.flip_h { x } else { x + w }, if f.flip_v { y } else { y + h });
        if f.rot == 0.0 { (ex, ey) } else { f.spin().apply(x + w / 2.0, y + h / 2.0, x + w, y + h) }
    };
    let before = end(&group);
    assert!(doc4me_doc::connector::reroute_group(&mut group));
    let after = end(&group);
    assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01, "{before:?} {after:?}");
    assert!(!doc4me_doc::connector::reroute_group(&mut group), "settled");
}

/// A hidden drawing is saved and listed, but takes no room, draws nothing and isn't exported.
#[test]
fn a_hidden_drawing_is_kept_but_not_shown() {
    use doc4me_doc::para::Wrap;
    let mut s = s();
    s.run("document.setText", &json!({"text": "Words beside a drawing. ".repeat(20)})).unwrap();
    let plain = s.layout().pages[0].items.len();
    for wrap in [Wrap::Inline, Wrap::Square] {
        let at = s.doc.start_of(StoryRef::Body);
        let o = shape(ShapeKind::Rectangle, Default::default(), Float { wrap, hidden: true, ..Default::default() });
        s.doc.insert_object(&at, o, &Default::default()).unwrap();
    }
    s.touch();
    assert_eq!(s.layout().pages[0].items.len(), plain, "nothing placed for them");
    let list = s.run("arrange.selectionPane", &json!({})).unwrap();
    assert!(list.as_array().unwrap().iter().all(|o| o["hidden"] == true) && list.as_array().unwrap().len() == 2);
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    let objects = &back.body[0].as_para().unwrap().objects;
    assert!(objects.len() == 2 && objects.iter().all(InlineObject::is_hidden));
}

/// The Navigation pane's results stay on their words after typing, Undo and a caret elsewhere.
#[test]
fn find_results_follow_the_document() {
    let offs = |s: &mut Session| s.find_results().iter().map(|(a, b)| (a.path.0[0], a.off, b.off)).collect::<Vec<_>>();
    let mut s = Session::new(Document::from_text("cat แมว cat\nscatter cat"));
    s.run("edit.find", &json!({"text": "cat", "wholeWord": true})).unwrap();
    let first = offs(&mut s);
    assert_eq!(first.len(), 3);
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "ก "})).unwrap();
    let (sel, doc) = (s.sel.clone(), s.doc.clone());
    assert_eq!(offs(&mut s)[0], (0, 4, 7));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(offs(&mut s), first);
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!((offs(&mut s)[0], &s.sel, &s.doc), ((0, 4, 7), &sel, &doc), "looking changes nothing");
    s.run("document.setText", &json!({"text": "none"})).unwrap();
    assert!(offs(&mut s).is_empty());

    // Found in the selection only: later matches outside it don't join, and it follows the text.
    let mut s = Session::new(Document::from_text("cat cat cat"));
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 4}, "focus": {"block": 0, "off": 7}})).unwrap();
    s.run("edit.advancedFind", &json!({"text": "cat", "in": "selection"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " cat"})).unwrap();
    assert_eq!(offs(&mut s), [(0, 4, 7)]);
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "cat "})).unwrap();
    assert_eq!(offs(&mut s), [(0, 8, 11)]);
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    assert_eq!(offs(&mut s), [(1, 8, 11)], "a paragraph added before it");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(offs(&mut s), [(0, 8, 11)]);
    // Deleting a word before it takes it back, though every word reads the same.
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 4}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(offs(&mut s), [(0, 4, 7)]);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(offs(&mut s), [(0, 8, 11)]);
    // Another document opened over this one has no results.
    s.run("edit.find", &json!({"text": "cat"})).unwrap();
    s.set_document(Document::from_text("cat"));
    assert!(offs(&mut s).is_empty());
}

/// A list level a file gives past the last one (here 255) is taken down to the last level by
/// Demote, not past the end of its number.
#[test]
fn demoting_a_list_item_past_the_last_level_stops_there() {
    let mut s = Session::new(Document::from_text("หนึ่ง"));
    s.run("para.numbering", &json!({})).unwrap();
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.props.numbering = p.props.numbering.map(|n| doc4me_doc::props::NumRef { level: u8::MAX, ..n });
    s.run("para.demote", &json!({})).unwrap();
    assert_eq!(s.doc.body[0].as_para().unwrap().props.numbering.map(|n| n.level), Some(8));
}

/// Change Picture keeps the width and takes the new picture's own shape and no crop.
#[test]
fn a_changed_picture_takes_its_own_shape() {
    let png = |w, h| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
        crate::cmd::insert::base64_encode(&out.into_inner())
    };
    let mut s = Session::new(Document::new());
    s.run("insert.picture", &json!({"data": png(40, 20)})).unwrap();
    s.run("picture.crop", &json!({"left": 0.1})).unwrap();
    let shape = |s: &Session| match &s.doc.body[0].as_para().unwrap().objects[0] {
        InlineObject::Image { w, h, crop, .. } => (*w, *h, *crop),
        o => panic!("{o:?}"),
    };
    let (w, ..) = shape(&s);
    s.run("picture.change", &json!({"data": png(30, 60)})).unwrap();
    let (w1, h1, crop) = shape(&s);
    assert!((w1 - w).abs() < 0.01 && (h1 - w * 2.0).abs() < 0.01, "{w} → {w1} x {h1}");
    assert_eq!(crop, [0.0; 4]);
}

/// A table of figures lists captions by their SEQ identifier, those typed by hand by their label,
/// and reads the field another program writes with `\a` (no labels or numbers).
#[test]
fn a_table_of_figures_goes_by_the_seq_identifier() {
    let field = |instr: &str| InlineObject::Field { instr: instr.into(), result: "1".into(), locked: false, dirty: false, code: false, form: None };
    let plain = doc4me_doc::props::CharProps::default();
    let mut imported = doc4me_doc::Paragraph::new().styled("Caption");
    imported.insert_text(0, "Specimen ", &plain).unwrap();
    imported.insert_object(imported.len(), field("SEQ Figure \\* ARABIC"), &plain).unwrap();
    imported.insert_text(imported.len(), ": A rock", &plain).unwrap();
    let mut d = Document::from_text("Figure 1: Typed\nFigures 2: Not one\nfigure 3 \u{2014} Lower\nภาพที่ 1: ไห\n");
    for i in 0..4 {
        d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.style = Some("Caption".into());
    }
    d.insert_block(StoryRef::Body, &Path::top(4), doc4me_doc::Block::Para(imported)).unwrap();
    let listed = |label: &str| {
        let mut s = Session::new(d.clone());
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("references.tableOfFigures", &json!({"label": label, "includeLabel": false})).unwrap();
        let entry = |p: &doc4me_doc::Paragraph| p.props.style.as_deref() == Some("ListEntry");
        s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| entry(p)).map(|p| p.plain_text()).collect::<Vec<_>>()
    };
    assert_eq!(listed("Figure"), ["Typed\t1", "Lower\t1", "A rock\t1"]);
    assert_eq!(listed("ภาพที่"), ["ไห\t1"]);
    assert!(listed("Specimen").is_empty());

    let mut s = Session::new(d.clone());
    s.run("caret.docEnd", &json!({})).unwrap();
    let at = s.sel.focus.clone();
    s.doc.insert_object(&at, field("TOC \\h \\z \\a \"Figure\""), &plain).unwrap();
    s.run("references.updateFigures", &json!({})).unwrap();
    assert!(s.doc.plain_text(StoryRef::Body).contains("A rock\t1"));
}

/// A second picture goes after the one just inserted (still selected), and a picture in a table
/// cell fits the cell.
#[test]
fn inserted_pictures_are_all_kept_and_fit_their_cell() {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(900, 300).write_to(&mut out, image::ImageFormat::Png).unwrap();
    let data = json!({"data": crate::cmd::insert::base64_encode(&out.into_inner())});
    let mut s = Session::new(Document::new());
    s.run("insert.picture", &data).unwrap();
    s.run("insert.picture", &data).unwrap();
    assert_eq!(s.doc.body[0].as_para().unwrap().objects.len(), 2);

    let mut s = Session::new(Document::new());
    s.run("insert.table", &json!({"rows": 1, "cols": 4})).unwrap();
    let r = s.run("insert.picture", &data).unwrap();
    let w = r["width"].as_f64().unwrap_or_default();
    assert!(w > 60.0 && w < 468.0 / 4.0, "{r}");
    let r = s.run("insert.chart", &json!({"type": "column"})).unwrap();
    let w = r["width"].as_f64().unwrap_or_default();
    assert!(w > 60.0 && w < 468.0 / 4.0, "{w}");
}

/// A caret-only insertion keeps earlier pictures; a selected picture is replaced.
#[test]
fn an_inserted_picture_replaces_only_a_selected_one() {
    let data = json!({"data": png(8, 8)});
    let mut s = Session::new(Document::new());
    s.run("insert.picture", &data).unwrap();
    assert!(s.sel.is_collapsed());
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("insert.picture", &data).unwrap();
    assert_eq!(s.doc.body[0].as_para().unwrap().objects.len(), 1);
}

fn png(w: u32, h: u32) -> String {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(w, h, image::Rgba([200, 90, 30, 255])))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    crate::cmd::insert::base64_encode(&out.into_inner())
}

/// Transparency, Corrections and Color replace what they did before and leave the others alone.
#[test]
fn picture_adjustments_start_from_the_original() {
    let mut s = Session::new(Document::new());
    s.run("insert.picture", &json!({"data": png(8, 8)})).unwrap();
    let pixel = |s: &Session| {
        let Some((_, InlineObject::Image { media, .. })) = crate::cmd::objects::selected(s) else { panic!("no picture") };
        image::load_from_memory(&s.doc.media[&media]).unwrap().to_rgba8().get_pixel(3, 3).0
    };
    let first = pixel(&s);
    for percent in [80, 50, 50] {
        s.run("picture.transparency", &json!({"percent": percent})).unwrap();
    }
    assert_eq!(pixel(&s)[3], 127);
    s.run("picture.color", &json!({"mode": "grayscale"})).unwrap();
    s.run("picture.corrections", &json!({"brightness": 20})).unwrap();
    let [r, g, b, a] = pixel(&s);
    assert!(r == g && g == b && a == 127, "{:?}", pixel(&s));
    s.run("picture.corrections", &json!({})).unwrap();
    s.run("picture.color", &json!({"mode": "saturation", "saturation": 100})).unwrap();
    s.run("picture.transparency", &json!({"percent": 0})).unwrap();
    assert_eq!(pixel(&s), first);
}

/// Thousands of citations are refreshed in one pass.
#[test]
fn many_citations_refresh_quickly() {
    let mut d = Document::new();
    let source = |i: usize| doc4me_doc::Source {
        tag: format!("T{i}"),
        author: format!("Author {i}"),
        year: "2020".into(),
        title: format!("Book {i}"),
        ..Default::default()
    };
    d.sources = (0..3000).map(source).collect();
    let mut p = doc4me_doc::Paragraph::new();
    for i in (0..3000).rev() {
        let field = InlineObject::Field { instr: format!("CITATION T{i}"), result: "?".into(), locked: false, dirty: false, code: false, form: None };
        p.insert_object(p.len(), field, &Default::default()).unwrap();
    }
    d.body = vec![std::sync::Arc::new(doc4me_doc::Block::Para(p))];
    let mut s = Session::new(d);
    let start = std::time::Instant::now();
    s.run("references.citationStyle", &json!({"style": "IEEE"})).unwrap();
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    let results: Vec<String> = s.doc.body[0].as_para().unwrap().objects.iter().map(|o| o.plain_text().to_string()).collect();
    assert_eq!((results[0].as_str(), results[2999].as_str()), ("[1]", "[3000]"));
}

/// Results found in a selection follow an edit there, and Replace keeps to that selection.
#[test]
fn a_search_in_a_selection_stays_in_it() {
    let mut s = Session::new(Document::from_text("cat cat cat\ncat"));
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(0, 7), "extend": true})).unwrap();
    s.run("edit.advancedFind", &json!({"text": "cat", "in": "selection"})).unwrap();
    assert_eq!(s.find_results().len(), 2);
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(0, 3)})).unwrap();
    s.run("text.insert", &json!({"text": " cat"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    assert_eq!(s.find_results().len(), 3);
}

/// Promote and Demote change the list items of the selected cells only.
#[test]
fn demote_keeps_to_the_selected_cells() {
    let mut s = Session::new(Document::new());
    s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    s.run("table.selectTable", &json!({})).unwrap();
    s.run("para.numbering", &json!({})).unwrap();
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::new(StoryRef::Body, Path(vec![0, 0, 1, 0]), 0)})).unwrap();
    s.run("table.selectColumn", &json!({})).unwrap();
    s.run("para.demote", &json!({})).unwrap();
    let level = |r: u32, c: u32| s.doc.para(StoryRef::Body, &Path(vec![0, r, c, 0])).unwrap().props.numbering.unwrap().level;
    assert_eq!([level(0, 0), level(0, 1), level(1, 0), level(1, 1)], [0, 1, 0, 1]);
}

/// Only what the dictionary file keeps is added to it.
#[test]
fn a_dictionary_word_is_one_word() {
    let mut s = Session::new(Document::new());
    for bad in ["two words", "tab\tword", "bell\u{7}", &"x".repeat(65)] {
        assert!(s.run("review.addToDictionary", &json!({"word": bad})).is_err(), "{bad:?}");
    }
}

/// A linked text box cut with a block of columns comes back linked.
#[test]
fn a_column_cut_keeps_a_text_box_link() {
    let mut s = Session::new(Document::from_text("Para one here.\nPara two here.\nEnd."));
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
    s.run("insert.textBox", &json!({"text": "Some text that flows on"})).unwrap();
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(2, 0)})).unwrap();
    s.run("insert.textBox", &json!({})).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("shape.link", &json!({"target": 1})).unwrap();
    s.run("select.column", &json!({"anchor": doc4me_doc::Pos::body(0, 0), "focus": doc4me_doc::Pos::body(1, 14)})).unwrap();
    let clip = s.run("edit.cut", &json!({})).unwrap();
    let kept = s.clipboard.as_ref().map(|f| (f.parts.len(), f.link_marks.len()));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("edit.paste", &clip).unwrap();
    assert_eq!(s.doc.text_box_chains().len(), 1, "{clip} {kept:?}");
}

/// A document compared with its own saved copy has no changes: bold, a size and Thai text included.
#[test]
fn a_document_equals_its_saved_copy_in_compare() {
    let mut s = Session::new(Document::from_text("Bold words and ข้อความไทย here\nMore مرحبا بالعالم 12 text"));
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
    s.run("caret.set", &json!({"pos": doc4me_doc::Pos::body(0, 4), "extend": true})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("select.text", &json!({"text": "ข้อความ"})).unwrap();
    s.run("format.size", &json!({"size": 20})).unwrap();
    let path = std::env::temp_dir().join(format!("doc4me-compare-self-{}.docx", std::process::id()));
    crate::io::save_path(&path, &s.doc).unwrap();
    let r = s.run("review.compare", &json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_file(&path);
    let kept: Vec<_> = s
        .doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.run_ranges().map(|(r, c)| (p.text[r].to_string(), c.fmt_change.is_some(), c.cs)).collect::<Vec<_>>())
        .collect();
    assert_eq!(r.unwrap()["changes"], 0, "{kept:?}");
}

/// A replace refused by protection (outside the editable regions) leaves the matches of the
/// document that is put back, not those of the one it had begun to change.
#[test]
fn a_refused_replace_keeps_the_find_results() {
    let mut s = Session::new(Document::from_text("Locked cat.\nEditable cat."));
    s.run("select.text", &json!({"text": "Editable cat."})).unwrap();
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("edit.find", &json!({"text": "cat"})).unwrap();
    let matches = s.find_results().to_vec();
    assert_eq!(matches.len(), 2);
    let before = (s.doc.clone(), s.sel.clone(), s.rev());
    s.run("edit.replace", &json!({"with": "dog"})).unwrap_err();
    assert_eq!((s.doc.clone(), s.sel.clone(), s.rev()), before);
    assert_eq!(s.find_results(), matches.as_slice());
}

/// Update Field with `all` reaches the story the caret is in too, though no page shows it.
#[test]
fn updating_all_fields_covers_the_carets_story() {
    use doc4me_doc::{Block, Paragraph, PartKind};
    let mut d = Document::from_text("one");
    d.core.creator = "Ada".into();
    let mut p = Paragraph::new();
    let field = InlineObject::Field { instr: "AUTHOR".into(), result: "stale".into(), locked: false, dirty: false, code: false, form: None };
    p.insert_object(0, field, &Default::default()).unwrap();
    let story = StoryRef::Part(d.add_part(PartKind::Header, vec![std::sync::Arc::new(Block::Para(p))]));
    let mut s = Session::new(d);
    let path = s.doc.para_paths(story).remove(0);
    s.sel = Selection::caret(Pos { story, path: path.clone(), off: 0 });
    s.run("references.updateFields", &json!({"all": true})).unwrap();
    let shown = s.doc.para(story, &path).unwrap().objects.iter().any(|o| matches!(o, InlineObject::Field { result, .. } if result == "Ada"));
    assert!(shown);
}

/// A merged cell in the selection: what Cut takes away is what it copied, no more and no less.
#[test]
fn a_cut_over_a_merged_cell_clears_what_it_copied() {
    for merged in [true, false] {
        let mut s = s();
        s.run("insert.table", &json!({"rows": 3, "cols": 3})).unwrap();
        for (i, t) in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"].iter().enumerate() {
            if i > 0 {
                s.run("text.tab", &json!({})).unwrap();
            }
            s.run("text.insert", &json!({"text": t})).unwrap();
        }
        let pick = |s: &mut Session, a: &str, b: &str| {
            s.run("select.text", &json!({"text": a})).unwrap();
            let from = s.sel.ordered().0;
            s.run("select.text", &json!({"text": b})).unwrap();
            s.sel = Selection { anchor: from, focus: s.sel.ordered().1 };
        };
        if merged {
            pick(&mut s, "A1", "B1");
            s.run("table.merge", &json!({})).unwrap();
        }
        pick(&mut s, "A1", "A2");
        let copied = s.run("edit.copy", &json!({})).unwrap()["text"].as_str().unwrap().to_string();
        s.run("edit.cut", &json!({})).unwrap();
        let left = s.doc.plain_text(StoryRef::Body);
        for t in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"] {
            assert_ne!(copied.contains(t), left.contains(t), "{t}: copied {copied:?}, left {left:?}");
        }
    }
}

/// A row's own borders (`w:tblPrEx`) show in place of the table's, and Borders › All or None over
/// the whole table takes them off with its cells', so the line chosen is the one drawn.
#[test]
fn borders_over_the_whole_table_replace_a_rows_own() {
    use doc4me_doc::props::{Border, Borders, TableProps};
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    let path = s.sel.focus.path.cell().unwrap().0;
    let t = s.doc.table_mut(StoryRef::Body, &path).unwrap();
    t.rows[0].props.exceptions = Some(TableProps { borders: Some(Borders::all(Border::single(3.0))), ..Default::default() });
    let widths = |s: &mut Session| -> Vec<f32> {
        let l = s.layout();
        let rules = l.pages[0].items.iter().filter_map(|i| match i {
            doc4me_layout::Placed::Rule { border, .. } => Some(border.width),
            _ => None,
        });
        rules.collect()
    };
    assert!(widths(&mut s).contains(&3.0), "the row's own borders are drawn");
    s.run("table.selectTable", &json!({})).unwrap();
    s.run("table.borders", &json!({"kind": "none"})).unwrap();
    assert!(widths(&mut s).is_empty(), "no line stays: {:?}", widths(&mut s));
}

/// Select All, then a new size: an empty paragraph takes it at once, as the lines around it do.
#[test]
fn an_empty_paragraph_takes_a_new_size_with_the_rest() {
    let mut s = Session::new(doc4me_doc::Document::from_text("A\n\nB"));
    let height = |s: &mut Session| s.layout().caret(&Pos::body(1, 0)).unwrap().height;
    let before = height(&mut s);
    s.run("select.all", &json!({})).unwrap();
    s.run("format.size", &json!({"size": 40})).unwrap();
    let after = height(&mut s);
    assert!(after > before * 2.0, "{before} then {after}");
}

/// A drawing taken out of line goes over the floating ones already there, as in Word, whatever
/// order those were given.
#[test]
fn a_drawing_newly_floated_is_on_top() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let mut s = Session::new(doc4me_doc::Document::from_text("Text"));
    s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"})).unwrap();
    let at = s.sel.ordered().0;
    let old = Float { z_order: 251_658_240, wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, ..Default::default() };
    *s.doc.para_mut(StoryRef::Body, &at.path).unwrap().object_at_mut(at.off).unwrap().float_mut().unwrap() = old;
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse"})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"})).unwrap();
    let z = |s: &Session| crate::cmd::objects::selected(s).unwrap().1.frame().unwrap().2.z_order;
    assert_eq!(z(&s), 251_658_241);
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "straightConnector"})).unwrap();
    assert_eq!(z(&s), 251_658_242, "a connector floats from the start");
}

/// A date, time or document property inserted in a header or a text box has its value at once, so
/// a saved file and `document.text` hold it, as in the body.
#[test]
fn a_field_inserted_outside_the_body_gets_its_value() {
    for place in ["insert.editHeader", "insert.textBox"] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Text"));
        s.doc.core.title = "Plan".into();
        s.run(place, &json!({})).unwrap();
        for id in ["insert.dateField", "insert.timeField"] {
            s.run(id, &json!({})).unwrap();
        }
        s.run("insert.field", &json!({"instr": "TITLE"})).unwrap();
        let story = s.sel.focus.story;
        assert_ne!(story, StoryRef::Body, "{place}");
        let p = s.doc.para(story, &doc4me_doc::Path::top(0)).unwrap();
        let shown: Vec<&str> = p.objects.iter().map(|o| o.plain_text()).collect();
        assert_eq!(shown.len(), 3, "{place}");
        assert!(shown.iter().all(|t| !t.is_empty()) && shown[2] == "Plan", "{place}: {shown:?}");
    }
}

/// Without an app window there is nothing to arrange: the commands say so instead of succeeding.
#[test]
fn window_commands_are_refused_without_windows() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Text"));
    let ids = [
        "view.arrangeAll",
        "view.sideBySide",
        "view.syncScroll",
        "view.nextWindow",
        "view.previousWindow",
        "view.maximizeWindow",
        "view.restoreWindow",
    ];
    for id in ids {
        assert!(s.run(id, &json!({})).unwrap_err().to_string().contains("only the app has windows"), "{id}");
    }
    assert!(s.ui_requests.is_empty());
    s.has_windows = true;
    for id in ids {
        s.run(id, &json!({})).unwrap();
    }
}
