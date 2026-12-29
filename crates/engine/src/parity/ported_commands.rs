//! Commands and imports that behave as WordCraft's: breaks and Enter at pictures, captions in other
//! styles, table styles by part, pictures that fit where they go, ungrouping share-sized groups,
//! style sets over imported styles, languages, page numbers, Merge Formatting and the clipboard.

use std::sync::Arc;

use doc4me_doc::para::*;
use doc4me_doc::props::*;
use doc4me_doc::section::*;
use doc4me_doc::{Block, Document, InlineObject, Path, Pos, StoryRef, Table, *};
use serde_json::{Value, json};

use crate::cmd::citations::caption_labels;
use crate::cmd::objects::selected;
use crate::*;

fn s() -> Session {
    Session::new(Document::new())
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn typ(s: &mut Session, keys: &str) {
    for c in keys.chars() {
        match c {
            '\n' => drop(run(s, "text.newParagraph", json!({}))),
            '\t' => drop(run(s, "text.tab", json!({}))),
            '\u{8}' => drop(run(s, "text.backspace", json!({}))),
            c => drop(run(s, "text.insert", json!({"text": c.to_string()}))),
        }
    }
}

fn typed(keys: &str) -> Session {
    let mut s = s();
    typ(&mut s, keys);
    s
}

fn paras(s: &Session) -> Vec<(String, Option<u8>, bool)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| (p.text.clone(), p.props.numbering.filter(|n| n.num != 0).map(|n| n.level), p.props.style.as_deref() == Some("ListParagraph")))
        .collect()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        if x > 2 && x < w - 3 && y > 2 && y < h - 3 { image::Rgba([200, 30, 30, 255]) } else { image::Rgba([255, 255, 255, 255]) }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn tiny_png() -> Vec<u8> {
    png(2, 2)
}

fn obj_size(o: &InlineObject) -> (f32, f32) {
    o.frame().map(|(w, h, _)| (w, h)).unwrap_or_default()
}

fn object_area(s: &mut Session) -> doc4me_layout::hit::ObjectHit {
    s.layout().find_object(0, |o| o.text_box.is_none()).unwrap()
}

fn scratch_dir(n: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("up-{n}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn table_texts(s: &Session) -> Vec<Vec<String>> {
    s.doc
        .body
        .iter()
        .find_map(|b| b.as_table())
        .unwrap()
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<Vec<_>>().join("\n")).collect())
        .collect()
}

fn table_from(t: &str) -> Session {
    let mut s = Session::new(Document::from_text(t));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "table.fromText", json!({"separator": "tab"}));
    s
}

fn edit_at(s: &mut Session, pos: &Pos, f: impl Fn(&mut InlineObject)) -> std::result::Result<(), String> {
    let p = s.doc.para_mut(pos.story, &pos.path).unwrap();
    let i = p.text[..pos.off].chars().filter(|c| *c == OBJ).count();
    f(&mut p.objects[i]);
    p.touch();
    Ok(())
}

fn with_obj(s: &mut Session, f: impl Fn(&mut InlineObject)) -> std::result::Result<(), String> {
    let (pos, _) = selected(s).unwrap();
    edit_at(s, &pos, f)
}

fn with_float(s: &mut Session, f: impl Fn(&mut Float)) -> std::result::Result<(), String> {
    with_obj(s, |o| f(o.float_mut().unwrap()))
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn bold_at(s: &Session, block: usize, off: usize) -> bool {
    s.doc.para_at(&Pos::body(block as _, off)).and_then(|p| p.props_of_char(off).bold).unwrap_or(false)
}

fn props_at(s: &Session, off: usize) -> CharProps {
    s.doc.para_at(&Pos::body(0, off)).map(|p| p.props_of_char(off).clone()).unwrap_or_default()
}

fn rect_of(s: &mut Session, pos: &Pos) -> [f32; 4] {
    let r = s.layout().object(pos, 0).unwrap().rect;
    [r.x, r.y, r.w, r.h]
}

fn multi_story_doc() -> Session {
    let de = || CharProps { lang: Some("de-DE".into()), ..Default::default() };
    let blk = |t: &str| Arc::new(Block::Para(Paragraph::with_text(t, de())));
    let mut d = Document::from_text("Guten Tag");
    d.body = vec![blk("Guten Tag")];
    let mut t = Table::new(1, 2, 200.0);
    if let Some(c) = t.rows.first_mut().and_then(|r| r.cells.first_mut()) {
        c.blocks = vec![blk("Zelle")];
    }
    d.body.push(Arc::new(Block::Table(t)));
    d.body.push(blk("Ende"));
    for kind in [PartKind::Header, PartKind::Footnote, PartKind::Comment, PartKind::TextBox] {
        d.add_part(kind, vec![blk("Teil")]);
    }
    Session::new(d)
}

fn proofing_rows(s: &Session) -> Vec<(StoryRef, Option<String>, Option<bool>)> {
    let stories = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)));
    let mut out = Vec::new();
    for st in stories {
        for path in s.doc.para_paths(st) {
            let Some(p) = s.doc.para(st, &path) else { continue };
            out.push((st, p.mark.lang.clone(), p.mark.no_proof));
            out.extend(p.runs.iter().map(|r| (st, r.props.lang.clone(), r.props.no_proof)));
        }
    }
    out
}

fn section_index_of_focus(s: &mut Session) -> usize {
    crate::cmd::hf::section_of_focus(s)
}

fn sect(s: &mut Session) -> SectionProps {
    let i = section_index_of_focus(s);
    s.doc.sections()[i].1.clone()
}

fn list_entries(s: &Session) -> Vec<(String, Option<TabLeader>)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .filter(|p| p.props.style.as_deref() == Some("ListEntry"))
        .map(|p| (p.plain_text(), p.props.tabs.as_ref().and_then(|t| t.last()).map(|t| t.leader)))
        .collect()
}

fn body_texts(s: &Session) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect()
}

fn all_objects(s: &Session) -> Vec<(Pos, InlineObject)> {
    let mut v = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        let offs: Vec<usize> = p.text.char_indices().filter(|(_, c)| *c == OBJ).map(|(i, _)| i).collect();
        for (off, o) in offs.into_iter().zip(&p.objects) {
            if o.is_drawing() {
                v.push((Pos { story: StoryRef::Body, path: path.clone(), off }, o.clone()));
            }
        }
    }
    v
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5)
}

fn grouped_in_second_section(continuous: bool) -> Session {
    let mut d = Document::from_text("one\ntwo");
    let first = SectionProps { margin_left: 72.0, margin_right: 72.0, ..d.last_section.clone() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
    if continuous {
        d.last_section.start = SectionStart::Continuous;
        (d.last_section.margin_left, d.last_section.margin_right) = (172.0, 72.0);
    }
    let mut s = Session::new(d);
    s.sel = Selection::caret(Pos::body(1, 0));
    let page = if continuous { 0 } else { 1 };
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    s.run("arrange.bounds", &json!({"page": page, "x": 100, "y": 300})).unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
    s.run("arrange.bounds", &json!({"page": page, "x": 300, "y": 350})).unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    s
}

fn ungroups_keeping_widths(s: &mut Session, share: doc4me_doc::para::RelSize, group_w: f32) {
    with_obj(s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = Some(share);
        }
    })
    .unwrap();
    s.touch();
    let (gpos, _) = selected(s).unwrap();
    assert_eq!(gpos.path.0.first(), Some(&1), "the group is anchored in the second section");
    let drawn = rect_of(s, &gpos)[2];
    assert!((drawn - group_w).abs() < 0.5, "{drawn}, not {group_w}");
    s.run("arrange.ungroup", &json!({})).unwrap();
    let mut widths: Vec<f32> = all_objects(s).iter().map(|(p, _)| rect_of(s, p)[2]).collect();
    widths.sort_by(f32::total_cmp);
    let want = [drawn * 60.0 / 260.0, drawn * 100.0 / 260.0];
    assert!(widths.len() == 2 && widths.iter().zip(want).all(|(w, x)| (w - x).abs() < 1.0), "{widths:?}, not {want:?}");
}

fn links(s: &Session) -> Vec<(String, bool)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| {
            let linked = p.run_ranges().filter(|(_, c)| c.link.is_some()).filter_map(|(r, _)| p.text.get(r)).collect();
            (linked, p.mark.link.is_some())
        })
        .collect()
}

fn list_marks(d: &Document) -> Vec<Option<(bool, u8)>> {
    d.body
        .iter()
        .filter_map(|b| b.as_para())
        .filter(|p| !p.text.is_empty())
        .map(|p| {
            let n = p.props.numbering?;
            let lvl = d.numbering.level(n.num, n.level)?;
            Some((lvl.format == NumFormat::Bullet, n.level))
        })
        .collect()
}

trait Ext {
    fn room_at(&mut self, p: &Pos) -> f32;
}

impl Ext for Session {
    fn room_at(&mut self, p: &Pos) -> f32 {
        let k = std::mem::replace(&mut self.sel, Selection::caret(p.clone()));
        let r = crate::cmd::insert::room_at_caret(self);
        self.sel = k;
        r
    }
}

trait Ext3 {
    fn grid_after(&self) -> usize;
}

impl Ext3 for Row {
    fn grid_after(&self) -> usize {
        self.props.grid_after as usize
    }
}

trait Ext4 {
    fn has_custom_colors(&self) -> bool;
}

impl Ext4 for doc4me_doc::smart_art::SmartArtSpec {
    fn has_custom_colors(&self) -> bool {
        self.items.iter().any(|it| it.color.is_some())
    }
}

/// Enter in a paragraph with a drop cap makes a normal paragraph; only the first keeps
/// the cap (Word behaviour), for a dropped cap and one in the margin.
#[test]
fn enter_in_a_drop_cap_paragraph_makes_a_normal_paragraph() {
    for position in ["dropped", "margin"] {
        let mut s = typed("Sugar and knowledge");
        run(&mut s, "insert.dropCap", json!({"position": position, "lines": 3, "distance": 4.0, "font": "Liberation Mono"}));
        let first_has_cap = s.doc.body.first().and_then(|b| b.as_para()).is_some_and(|p| p.props.drop_cap == Some(3));
        assert!(first_has_cap, "{position}: the cap is set");
        run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 10}, "focus": {"block": 0, "off": 10}}));
        run(&mut s, "text.newParagraph", json!({}));
        let paras: Vec<_> = s.doc.body.iter().filter_map(|b| b.as_para()).collect();
        assert_eq!(paras.len(), 2, "{position}");
        let (first, second) = (&paras[0].props, &paras[1].props);
        assert_eq!(first.drop_cap, Some(3), "{position}: the first paragraph keeps its cap");
        assert_eq!(second.drop_cap, None, "{position}");
        assert_eq!(second.drop_cap_margin, None, "{position}");
        assert_eq!(second.drop_cap_distance, None, "{position}");
    }
}

/// `One`, a picture (floating with Square wrapping when `floating`), `Two`; the picture selected,
/// right to left when floating.
fn picture_between_paragraphs(floating: bool) -> Session {
    let mut s = s();
    typ(&mut s, "One\n");
    run(&mut s, "insert.picture", json!({"data": crate::cmd::insert::base64_encode(&tiny_png()), "width": 50}));
    typ(&mut s, "\nTwo");
    let pic = Pos::body(1, 0);
    let end = Pos { off: pic.off + doc4me_doc::para::OBJ.len_utf8(), ..pic.clone() };
    run(&mut s, "select.range", json!({"anchor": pic, "focus": end}));
    if floating {
        run(&mut s, "arrange.wrap", json!({"wrap": "square"}));
        s.sel = crate::Selection { anchor: s.sel.focus.clone(), focus: s.sel.anchor.clone() };
    }
    assert!(crate::cmd::objects::object_selection(&s).is_some_and(|(_, o)| o.is_floating() == floating));
    s
}

#[test]
fn a_break_on_a_selected_picture_goes_in_front_of_it() {
    // Word for Mac: Shift+Enter or a page break on a selected picture puts the break in front of
    // it (an inline picture moves down a line or to the next page; a floating one's anchor does)
    // and keeps it selected. A column break is treated the same way. A page break gets a
    // paragraph of its own, so the picture then starts the paragraph after it.
    use doc4me_doc::para::{COLUMN_BREAK, OBJ, PAGE_BREAK};
    for (id, c) in [("text.lineBreak", '\n'), ("text.pageBreak", PAGE_BREAK), ("text.columnBreak", COLUMN_BREAK)] {
        for floating in [false, true] {
            let mut s = picture_between_paragraphs(floating);
            let (doc, sel) = (s.doc.clone(), s.sel.clone());
            let (at, before) = crate::cmd::objects::object_selection(&s).map(|(p, o)| (p, o.clone())).unwrap();
            run(&mut s, id, json!({}));
            run(&mut s, id, json!({}));
            let text: Vec<_> = paras(&s).into_iter().map(|p| p.0).collect();
            let (expected, picture_at) = if c == PAGE_BREAK {
                (vec!["One".to_string(), c.to_string(), c.to_string(), OBJ.to_string(), "Two".to_string()], Pos::body(3, 0))
            } else {
                (vec!["One".to_string(), format!("{c}{c}{OBJ}"), "Two".to_string()], Pos { off: at.off + 2 * c.len_utf8(), ..at.clone() })
            };
            assert_eq!(text, expected, "{id}, floating: {floating}");
            let (pos, o) = crate::cmd::objects::object_selection(&s).expect("the picture stays selected");
            assert_eq!((pos, o), (picture_at, &before), "{id}, floating: {floating}");
            run(&mut s, "edit.undo", json!({}));
            run(&mut s, "edit.undo", json!({}));
            assert_eq!((&s.doc, &s.sel), (&doc, &sel), "{id}, floating: {floating}");
        }
    }
}

#[test]
fn enter_on_a_selected_picture_does_nothing() {
    // Word for Mac: with a picture selected, inline or floating, Enter (any number of times)
    // leaves it alone.
    for floating in [false, true] {
        let mut s = picture_between_paragraphs(floating);
        let (doc, sel) = (s.doc.clone(), s.sel.clone());
        typ(&mut s, "\n\n\n");
        assert_eq!(s.doc, doc, "the picture and the paragraphs stay as they were (floating: {floating})");
        assert_eq!(s.sel, sel, "the picture stays selected (floating: {floating})");
    }
}

#[test]
fn a_break_on_a_picture_in_a_picture_control_keeps_the_picture_selected() {
    // The break goes in front of the control, and the picture (not the control's start) stays
    // selected.
    let mut s = picture_between_paragraphs(false);
    run(&mut s, "developer.picture", json!({}));
    let obj = doc4me_doc::para::OBJ.len_utf8();
    let pic = Pos::body(1, obj);
    run(&mut s, "select.range", json!({"anchor": pic, "focus": Pos { off: obj * 2, ..pic.clone() }}));
    let before = crate::cmd::objects::object_selection(&s).map(|(_, o)| o.clone()).expect("the picture is selected");
    run(&mut s, "text.lineBreak", json!({}));
    assert!(paras(&s)[1].0.starts_with('\n'), "{:?}", paras(&s)[1].0);
    let (_, o) = crate::cmd::objects::object_selection(&s).expect("the picture stays selected");
    assert_eq!(o, &before);
}

/// captions restyled with a style based on Caption, directly (`Caption Table`) or through
/// another (`Caption Table Wide`), are still captions after a DOCX save and reopen: every `tableX`
/// caption is a cross-reference target and in the table of figures, and a Table caption is a
/// Table target. Captions in a style not based on Caption are not, nor are their labels.
#[test]
fn captions_in_a_style_based_on_caption() {
    let mut s = Session::new(doc4me_doc::Document::from_text("T1\nT2\nT3\nT4\nT5\nNote\nGrid\nStone\nSee "));
    let caption = |s: &mut Session, text: &str, label: &str, title: &str| {
        s.run("select.text", &json!({"text": text})).unwrap();
        s.run("references.caption", &json!({"label": label, "text": title})).unwrap();
    };
    for k in 1..=5 {
        caption(&mut s, &format!("T{k}"), "tableX", &format!("Row {k}"));
    }
    caption(&mut s, "Note", "tableX", "Aside");
    caption(&mut s, "Grid", "Table", "Grid");
    caption(&mut s, "Stone", "Plate", "Stone");
    s.run("styles.create", &json!({"name": "Caption Table", "basedOn": "Caption", "fromSelection": false})).unwrap();
    s.run("styles.create", &json!({"name": "Caption Table Wide", "basedOn": "Caption Table", "fromSelection": false})).unwrap();
    s.run("styles.create", &json!({"name": "Aside", "fromSelection": false})).unwrap();
    let style = |s: &Session, name: &str| s.doc.styles.find(name).map(|st| st.id.clone());
    let (table, wide, aside) = (style(&s, "Caption Table"), style(&s, "Caption Table Wide"), style(&s, "Aside"));
    for path in s.doc.para_paths(StoryRef::Body) {
        let p = s.doc.para_mut(StoryRef::Body, &path).unwrap();
        let text = p.plain_text();
        p.props.style = match text.get(..8).unwrap_or_default() {
            "tableX 1" | "tableX 2" => table.clone(),
            "tableX 3" | "Table 1:" => wide.clone(),
            "tableX 6" | "Plate 1:" => aside.clone(),
            _ => continue,
        };
    }
    let bytes = doc4me_docx::write(&s.doc).expect("docx write");
    let mut s = Session::new(doc4me_docx::read(&bytes).expect("docx read"));
    let want: Vec<String> = (1..=5).map(|k| format!("tableX {k}: Row {k}")).collect();
    assert_eq!(s.run("insert.crossReference", &json!({"to": "label:tableX"})).unwrap(), json!(want));
    assert_eq!(s.run("insert.crossReference", &json!({"to": "table"})).unwrap(), json!(["Table 1: Grid"]));
    assert_eq!(caption_labels(&s), ["tableX", "Table"]);
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("references.tableOfFigures", &json!({"label": "tableX", "pageNumbers": false})).unwrap();
    assert_eq!(list_entries(&s).into_iter().map(|(t, _)| t).collect::<Vec<_>>(), want);
}

/// A heading that starts with a page break and has a `_Ref` bookmark from before the break: the
/// page cross-reference reuses it and reads the heading's page, and still does after Update Field.
#[test]
fn a_ref_bookmark_before_a_page_break_reads_the_heading_page() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Front\nPreface"));
    s.run("select.text", &json!({"text": "Preface"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    s.run("caret.home", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "page"})).unwrap();
    let path =
        s.doc.para_paths(StoryRef::Body).into_iter().find(|p| s.doc.para(StoryRef::Body, p).is_some_and(|p| p.text.contains("Preface"))).unwrap();
    let len = s.doc.para(StoryRef::Body, &path).unwrap().len();
    let props = CharProps::default();
    s.doc
        .insert_object(
            &Pos { story: StoryRef::Body, path: path.clone(), off: len },
            InlineObject::BookmarkEnd { name: "_Ref000000003".into() },
            &props,
        )
        .unwrap();
    s.doc.insert_object(&Pos { story: StoryRef::Body, path, off: 0 }, InlineObject::BookmarkStart { name: "_Ref000000003".into() }, &props).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.crossReference", &json!({"to": "heading", "target": "Preface", "show": "page"})).unwrap();
    let pageref = |s: &Session| {
        s.doc
            .para_paths(StoryRef::Body)
            .into_iter()
            .flat_map(|p| s.doc.para(StoryRef::Body, &p).map(|p| p.objects.clone()).unwrap_or_default())
            .find_map(|o| match o {
                InlineObject::Field { instr, result, .. } if instr.starts_with("PAGEREF") => Some((instr, result)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(pageref(&s), ("PAGEREF _Ref000000003 \\h".to_string(), "2".to_string()));
    crate::cmd::references::update_fields_in(&mut s, &[StoryRef::Body]).unwrap();
    assert_eq!(pageref(&s).1, "2");
}

/// `layout.verticalAlign` sets the section's vertical alignment, Justified included
/// ("justify", or "both"/"justified"); a value it doesn't know is Top, as before. Section JSON
/// for `layout.pageSetup` keeps its names.
#[test]
fn vertical_align_command_sets_justified() {
    let mut s = s();
    let va = |s: &Session| s.doc.sections()[0].1.clone().valign;
    for (value, want) in [
        ("justify", VAlign::Justify),
        ("center", VAlign::Center),
        ("both", VAlign::Justify),
        ("bottom", VAlign::Bottom),
        ("justified", VAlign::Justify),
        ("top", VAlign::Top),
        ("sideways", VAlign::Top),
    ] {
        run(&mut s, "layout.verticalAlign", json!({"value": value}));
        assert_eq!(va(&s), want, "{value}");
    }
    run(&mut s, "layout.verticalAlign", json!({"value": "justify"}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(va(&s), VAlign::Top, "one Undo step");
    let spec = s.registry.get("layout.verticalAlign").unwrap();
    assert!(spec.params.contains("justify"), "documents its values: {}", spec.params);
    // Section JSON: today's names still read, and Justified is "justify".
    let mut props = serde_json::to_value(s.doc.sections()[0].1.clone()).unwrap();
    assert_eq!(props["valign"], json!("top"));
    for (name, want) in [("center", VAlign::Center), ("bottom", VAlign::Bottom), ("justify", VAlign::Justify), ("top", VAlign::Top)] {
        props["valign"] = json!(name);
        run(&mut s, "layout.pageSetup", json!({"section": props.clone()}));
        assert_eq!(va(&s), want, "{name}");
        assert_eq!(serde_json::to_value(s.doc.sections()[0].1.clone()).unwrap()["valign"], json!(name));
    }
}

/// Table Properties' row settings apply to every selected row (the whole table, say), the
/// column width to every selected column and the cell settings to every selected cell, as in
/// Word, in one undo step; with nothing selected, to the caret's alone.
#[test]
fn table_properties_apply_to_the_selected_rows_columns_and_cells() {
    use doc4me_doc::props::VAlign;
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 2}));
    let table = |s: &Session| s.doc.body.iter().find_map(|b| b.as_table()).unwrap().clone();
    let cant_split = |s: &Session| table(s).rows.iter().map(|r| r.props.cant_split).collect::<Vec<_>>();
    run(&mut s, "table.properties", json!({"allowBreak": false}));
    assert_eq!(cant_split(&s), [true, false, false], "the caret's row alone");
    run(&mut s, "edit.undo", json!({}));
    let before = table(&s);
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "table.properties", json!({"allowBreak": false, "rowHeight": 30.0, "columnWidth": 100.0, "cellWidth": 90.0, "valign": "center"}));
    let t = table(&s);
    assert_eq!(cant_split(&s), [true, true, true], "every selected row");
    assert!(t.rows.iter().all(|r| r.props.height == Some(30.0)));
    assert_eq!(t.grid, [100.0, 100.0], "every selected column");
    assert!(t.rows.iter().flat_map(|r| &r.cells).all(|c| c.props.width == Some(90.0) && c.props.valign == Some(VAlign::Center)));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table(&s), before, "one undo step");
    // A selected row: that row alone; a selected column: that column alone.
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "table.selectRow", json!({}));
    run(&mut s, "table.properties", json!({"allowBreak": false}));
    assert_eq!(cant_split(&s), [false, true, false]);
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "table.selectColumn", json!({}));
    run(&mut s, "table.properties", json!({"columnWidth": 150.0}));
    assert_eq!(table(&s).grid.get(1), Some(&150.0));
    assert_ne!(table(&s).grid.first(), Some(&150.0));
}

/// Automatic (HTML-style) paragraph spacing: `para.spacing` turns it on and off, and a number
/// replaces it, as typing one in Word's Paragraph dialog does; Ctrl+0 and Remove Space After work
/// on it too.
#[test]
fn spacing_commands_handle_automatic_spacing() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Pasted from the web"}));
    let rp = |s: &Session| s.doc.styles.resolve_para(&s.doc.para_at(&s.sel.focus).unwrap().props);
    run(&mut s, "para.spacing", json!({"beforeAuto": true, "afterAuto": true}));
    assert_eq!((rp(&s).space_before, rp(&s).space_after, rp(&s).space_before_auto), (14.0, 14.0, true));
    run(&mut s, "para.spacing", json!({"before": 6}));
    assert_eq!((rp(&s).space_before, rp(&s).space_before_auto, rp(&s).space_after_auto), (6.0, false, true), "a number replaces Auto");
    run(&mut s, "para.removeSpaceAfter", json!({}));
    assert_eq!((rp(&s).space_after, rp(&s).space_after_auto), (0.0, false));
    run(&mut s, "para.spacing", json!({"beforeAuto": true}));
    run(&mut s, "para.addSpaceBefore", json!({}));
    assert_eq!((rp(&s).space_before, rp(&s).space_before_auto), (0.0, false), "Ctrl+0 removes the automatic space");
    assert!(s.run("para.spacing", &json!({"beforeAuto": "yes"})).is_ok(), "junk is ignored, never a panic");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn text_from_file_brings_the_files_pictures() {
    let dir = scratch_dir("text-from-file-pictures");
    let mut src = Session::new(doc4me_doc::Document::new());
    let list = Arc::make_mut(&mut src.doc.numbering).add_list(doc4me_doc::numbering::ListKind::Bullet);
    // A list item, then a paragraph (a single paragraph would take the caret's formatting).
    src.doc.split_paragraph(&Pos::body(0, 0)).unwrap();
    src.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props.numbering = Some(doc4me_doc::props::NumRef { num: list, level: 0 });
    let key = src.doc.add_media(tiny_png(), "png");
    let image = doc4me_doc::InlineObject::Image {
        media: key,
        w: 20.0,
        h: 20.0,
        alt: String::new(),
        float: Default::default(),
        crop: [0.0; 4],
        ole: None,
        video: None,
    };
    src.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().insert_object(0, image, &Default::default()).unwrap();
    let path = dir.join("pictures.docx");
    std::fs::write(&path, doc4me_docx::write(&src.doc).unwrap()).unwrap();

    let mut s = s();
    // A picture and a list of our own first, so the file's key and list id would point at ours.
    let ours = s.doc.add_media(vec![9, 9, 9], "png");
    let our_list = Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::numbering::ListKind::Numbered);
    run(&mut s, "insert.textFromFile", json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_dir_all(&dir);
    let shown: Vec<String> = s
        .doc
        .body
        .iter()
        .filter_map(|b| match &**b {
            doc4me_doc::Block::Para(p) => p.objects.iter().find_map(|o| match o {
                doc4me_doc::InlineObject::Image { media, .. } => Some(media.clone()),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(shown.len(), 1);
    assert_ne!(shown[0], ours);
    assert_eq!(s.doc.media.get(&shown[0]).map(|m| m.to_vec()), Some(tiny_png()));
    let listed: Vec<u32> = s
        .doc
        .body
        .iter()
        .filter_map(|b| match &**b {
            doc4me_doc::Block::Para(p) => p.props.numbering.map(|n| n.num),
            _ => None,
        })
        .collect();
    assert_eq!(listed.len(), 1);
    assert_ne!(listed[0], our_list);
    assert!(s.doc.numbering.level(listed[0], 0).is_some_and(|l| l.format == doc4me_doc::section::NumFormat::Bullet));
}

/// Size from the original. `original` alone gives the picture back its original size
/// (its pixels at 96 ppi, less what is cropped) and `scale` is a percentage of it; Compress
/// Pictures doesn't change what the original is. Only a picture has one.
#[test]
fn picture_size_counts_from_the_original() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&png(40, 20));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    let size = |s: &Session| obj_size(&selected(s).unwrap().1);
    assert_eq!(size(&s), (30.0, 15.0), "40×20 px at 96 ppi");
    s.run("picture.size", &json!({"width": 300.0, "height": 100.0, "lockAspect": false})).unwrap();
    s.run("picture.compress", &json!({"maxPixels": 32})).unwrap();
    let Some((_, InlineObject::Image { media, .. })) = selected(&s) else { panic!("a picture") };
    assert_eq!(doc4me_render::image_size(&s.doc.media[&media]), Some((32, 16)), "compressed");

    s.run("picture.size", &json!({"original": true})).unwrap();
    assert_eq!(size(&s), (30.0, 15.0));
    s.run("picture.size", &json!({"original": true, "scale": 250})).unwrap();
    assert_eq!(size(&s), (75.0, 37.5));
    // Half the width cropped away: half the original width is left.
    s.run("picture.crop", &json!({"left": 0.25, "right": 0.25})).unwrap();
    s.run("picture.size", &json!({"original": true})).unwrap();
    assert_eq!(size(&s), (15.0, 15.0));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(size(&s), (75.0, 37.5), "one undo step");
    s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
    assert!(s.run("picture.size", &json!({"original": true})).is_err(), "a shape has no original size");
}

/// a size past 4000 pt (or under 1 pt) that keeps the proportions scales as a whole
/// instead of flattening against the limit; both sides given are clamped each on its own.
#[test]
fn picture_size_past_the_limit_keeps_the_proportions() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&png(40, 20));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    let size = |s: &Session| obj_size(&selected(s).unwrap().1);
    s.run("picture.size", &json!({"width": 9000.0})).unwrap();
    assert_eq!(size(&s), (4000.0, 2000.0));
    s.run("picture.size", &json!({"scale": 1000})).unwrap();
    assert_eq!(size(&s), (4000.0, 2000.0));
    s.run("picture.size", &json!({"width": 9000.0, "height": 10.0})).unwrap();
    assert_eq!(size(&s), (4000.0, 10.0));
    s.run("picture.size", &json!({"height": 30.0, "lockAspect": false})).unwrap();
    assert_eq!(size(&s), (4000.0, 30.0));
    // Below 1 pt as well: a 1% scale of 50×200 pt is 1×4 pt, not 1×2.
    s.run("picture.size", &json!({"width": 50.0, "height": 200.0})).unwrap();
    s.run("picture.size", &json!({"scale": 1})).unwrap();
    assert_eq!(size(&s), (1.0, 4.0));
    // Hostile values never leave the 1–4000 pt range.
    for v in [json!({"scale": -50}), json!({"width": -1.0}), json!({"original": "yes", "scale": 1e30}), json!({"height": 1e30})] {
        s.run("picture.size", &v).unwrap();
        let (w, h) = size(&s);
        assert!((1.0..=4000.0).contains(&w) && (1.0..=4000.0).contains(&h), "{v}: {w}×{h}");
    }
}

/// Wrapping can leave the anchor alone to the left and put the text on the right
/// of the same physical row. A drop after the break must still stay on the destination page.
#[test]
fn a_picture_with_wrap_spacing_dropped_after_a_leading_break_stays_there() {
    for gap in [0.0, 6.0, 12.0] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Source\nDestination"));
        s.run("caret.set", &json!({"pos": Pos::body(1, 0)})).unwrap();
        s.run("layout.break", &json!({"kind": "page"})).unwrap();
        s.run("caret.set", &json!({"pos": Pos::body(0, 0)})).unwrap();
        let data = crate::cmd::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data, "width": 120})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
        with_float(&mut s, |f| {
            f.dist = gap;
            f.dist_top = gap;
            f.dist_bottom = gap;
        })
        .unwrap();
        let before = serde_json::to_value(&s.doc.body).unwrap();
        let depth = s.undo_depth();
        s.run("arrange.bounds", &json!({"page": 1, "x": 100, "y": 110})).unwrap();
        let hit = object_area(&mut s);
        assert_eq!(hit.page, 1, "gap={gap}: {hit:?}");
        assert!((hit.rect.x - 100.0).abs() < 0.5 && (hit.rect.y - 110.0).abs() < 0.5, "gap={gap}: {:?}", hit.rect);
        assert_eq!(s.undo_depth(), depth + 1);
        let after = serde_json::to_value(&s.doc.body).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(serde_json::to_value(&s.doc.body).unwrap(), before);
        s.run("edit.redo", &json!({})).unwrap();
        assert_eq!(serde_json::to_value(&s.doc.body).unwrap(), after);
        let mut copy = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
        let saved = object_area(&mut copy);
        assert_eq!(saved.page, 1, "DOCX gap={gap}: {saved:?}");
        assert!((saved.rect.x - hit.rect.x).abs() < 0.5 && (saved.rect.y - hit.rect.y).abs() < 0.5, "saved at the drop position");
    }
}

/// an inserted or pasted picture fits where it goes, as in Word: a table cell's width
/// (a nested cell's too), a column's, not the whole page's text width.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_inserted_or_pasted_picture_fits_where_it_goes() {
    let png = |w: u32, h: u32| {
        let mut b = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([30, 90, 200, 255]))
            .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
            .unwrap();
        cmd::insert::base64_encode(&b)
    };
    let widths = |s: &Session| {
        let mut v = Vec::new();
        for b in s.doc.body.iter() {
            let mut b = (**b).clone();
            cmd::paste::each_para(&mut b, 0, &mut |p| {
                for o in &p.objects {
                    if let doc4me_doc::InlineObject::Image { w, h, .. } = o {
                        v.push((*w, *h));
                    }
                }
            });
        }
        v
    };
    let text_w = crate::io::text_width(&Session::new(doc4me_doc::Document::new()).doc);
    let in_cell = |cols: u32| {
        let mut s = Session::new(doc4me_doc::Document::new());
        run(&mut s, "insert.table", json!({"rows": 1, "cols": cols}));
        assert!(s.sel.focus.path.depth() > 0, "the caret is in the first cell");
        s
    };
    // Insert › Pictures and Paste in a cell of a three-column table.
    let cell = text_w / 3.0;
    let mut s = in_cell(3);
    run(&mut s, "insert.picture", json!({"data": png(1000, 200)}));
    let mut p = in_cell(3);
    let html = format!("<p><img src=\"data:image/png;base64,{}\"></p>", png(1000, 200));
    run(&mut p, "edit.pasteSpecial", json!({"as": "html", "html": html}));
    for (how, s) in [("inserted", &s), ("pasted", &p)] {
        let got = widths(s);
        let [(w, h)] = got.as_slice() else { panic!("{how}: {got:?}") };
        assert!(*w <= cell && *w > cell - 20.0, "{how}: {w} fits the cell's text area ({cell} less its margins)");
        assert!((h * 5.0 - w).abs() < 0.1, "{how}: proportions kept: {w} × {h}");
    }
    // A table in that cell: its own narrower cell.
    let mut s = in_cell(2);
    let outer = s.room_at(&s.sel.focus.clone());
    // (A table inserted in a cell takes the page's text width for its columns, so four columns
    // make its cells narrower than the outer one.)
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 4}));
    assert!(s.sel.focus.path.depth() > 1, "the caret is in the nested cell");
    let nested = s.room_at(&s.sel.focus.clone());
    assert!(nested < outer - 50.0, "the nested cell ({nested}) is narrower than the outer one ({outer})");
    run(&mut s, "insert.picture", json!({"data": png(1000, 200)}));
    let w = widths(&s)[0].0;
    assert!((w - nested).abs() < 0.5 && w <= text_w / 4.0, "{w} fits the nested cell ({nested})");
    // Two text columns: one column's width.
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "layout.columns", json!({"count": 2}));
    let column = s.doc.sections()[0].1.column_boxes()[0].1;
    run(&mut s, "insert.picture", json!({"data": png(1000, 200)}));
    let w = widths(&s)[0].0;
    assert!((w - column).abs() < 0.5, "{w} fits the column ({column})");
    // Body text keeps the full text width.
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.picture", json!({"data": png(1000, 200)}));
    assert!((widths(&s)[0].0 - text_w).abs() < 0.5);
}

/// Web Layout and Read Mode reflow the text to the window, but a picture put in
/// there is fitted to the page's text width, as in Print Layout: the size stays in the document.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_picture_put_in_in_web_layout_fits_the_page_not_the_window() {
    let png = |w: u32, h: u32| {
        let mut b = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([30, 90, 200, 255]))
            .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
            .unwrap();
        cmd::insert::base64_encode(&b)
    };
    let width = |s: &Session| {
        s.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| match o {
            doc4me_doc::InlineObject::Image { w, .. } => Some(*w),
            _ => None,
        })
    };
    let text_w = crate::io::text_width(&Session::new(doc4me_doc::Document::new()).doc);
    let web = || {
        let mut s = Session::new(doc4me_doc::Document::new());
        run(&mut s, "view.webLayout", json!({}));
        // A narrow window, or a high zoom.
        s.view.web_width = 350.0;
        assert!(s.layout().pages[0].w < text_w, "the window is narrower than the page's text");
        s
    };
    let mut s = web();
    run(&mut s, "insert.picture", json!({"data": png(1000, 200)}));
    let mut p = web();
    let html = format!("<p><img src=\"data:image/png;base64,{}\"></p>", png(1000, 200));
    run(&mut p, "edit.pasteSpecial", json!({"as": "html", "html": html}));
    for (how, s) in [("inserted", &s), ("pasted", &p)] {
        let w = width(s).unwrap();
        assert!((w - text_w).abs() < 0.5, "{how}: {w} fits the page's text width ({text_w})");
    }
    // Read Mode's narrow pages don't set it either.
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "Read"}));
    run(&mut s, "view.readMode", json!({}));
    s.view.read_width = 240.0;
    let room = s.room_at(&s.sel.focus.clone());
    assert!((room - text_w).abs() < 0.5, "Read Mode: {room} is the page's text width ({text_w})");
}

#[test]
fn style_set_keeps_imported_styles_latent_styles_and_defaults() {
    use doc4me_doc::props::{Rgb, TextColor};
    use doc4me_doc::styles::{Style, StyleKind};
    for name in ["basic", "lines", "shaded", "casual", "centered", "minimalist", "title"] {
        let mut s = s();
        let mut body = s.doc.styles.get("Normal").unwrap().clone();
        body.id = "BodyText".into();
        body.name = "Body Text".into();
        body.builtin = true;
        body.based_on = Some("Normal".into());
        body.chr.size = Some(20.0);
        body.chr.color = Some(TextColor::Rgb(Rgb(0xFF, 0, 0)));
        let grid = Style { id: "GridTable4".into(), name: "Grid Table 4".into(), kind: StyleKind::Table, builtin: true, ..Default::default() };
        Arc::make_mut(&mut s.doc.styles).styles.push(body.clone());
        Arc::make_mut(&mut s.doc.styles).styles.push(grid.clone());

        Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("de-DE".into());
        Arc::make_mut(&mut s.doc.styles).default_chr.size = Some(11.0);
        run(&mut s, "design.styleSet", json!({ "name": name }));
        assert_eq!(s.doc.styles.get("BodyText"), Some(&body), "{name}: BodyText");
        assert_eq!(s.doc.styles.get("GridTable4"), Some(&grid), "{name}: GridTable4");

        assert_eq!(s.doc.styles.default_chr.lang.as_deref(), Some("de-DE"), "{name}");
        assert_eq!(s.doc.styles.default_chr.size, Some(11.0), "{name}");
        assert_eq!(s.doc.styles.styles.iter().filter(|x| x.id == "Heading1").count(), 1, "{name}");
        let saved = crate::io::save_bytes("x.docx", &s.doc).unwrap();
        let back = crate::io::open_bytes("x.docx", &saved).unwrap();
        assert!(back.styles.get("BodyText").is_some(), "{name}: BodyText after round trip");
    }
    let mut s = s();
    run(&mut s, "design.styleSet", json!({ "name": "title" }));
    assert_eq!(s.doc.styles.get("Title").unwrap().chr.size, Some(36.0));
    // the sets that make headings bold or italic do it in both scripts, so a Thai
    // heading in a run marked `w:cs` is drawn bold or italic too.
    let cs = doc4me_doc::props::CharProps { cs: Some(true), ..Default::default() };
    run(&mut s, "design.styleSet", json!({ "name": "basic" }));
    assert!(s.doc.styles.resolve_char(Some("Heading1"), &cs).bold_cs, "basic");
    run(&mut s, "design.styleSet", json!({ "name": "casual" }));
    assert!(s.doc.styles.resolve_char(Some("Heading2"), &cs).italic_cs, "casual");
}

#[test]
fn column_edits_follow_the_grid_across_rows_with_skipped_cells() {
    let mut s = table_from("A\tB\tC\tD\n-\tX\tY\t-");
    let doc4me_doc::Block::Table(t) = Arc::make_mut(&mut s.doc.body[0]) else { panic!("no table") };
    let row = &mut t.rows[1];
    row.cells.remove(0);
    row.cells.pop();
    row.props.grid_before = 1;
    row.props.w_before = t.grid.first().copied();
    row.props.grid_after = 1;
    row.props.w_after = t.grid.last().copied();
    let original = t.clone();

    // B and X share a grid column even though X is the first cell of its row.
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 1, 0], "off": 0}}));
    run(&mut s, "table.deleteColumn", json!({}));
    let texts = table_texts(&s);
    assert_eq!(texts[0], ["A", "C", "D"]);
    assert_eq!(texts[1], ["Y"]);
    let reopened = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
    assert_eq!(table_texts(&reopened), texts);
    let sparse = &reopened.doc.body[0].as_table().unwrap().rows[1];
    assert_eq!((sparse.first_grid(), sparse.grid_after()), (1, 1));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.body[0].as_table(), Some(&original));

    // At either edge, the caret lands in the new cell between the old text and the gap.
    let edges = [("table.insertColumnLeft", 0, 0, ["", "X", "Y"]), ("table.insertColumnRight", 1, 2, ["X", "Y", ""])];
    for (command, from, to, expected) in edges {
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 1, from, 0], "off": 0}}));
        run(&mut s, command, json!({}));
        assert_eq!(table_texts(&s)[1], expected);
        assert_eq!(s.sel.focus.path.0, [0, 1, to, 0]);
        let t = s.doc.body[0].as_table().unwrap();
        assert_eq!(t.rows[1].props.w_before, t.grid.first().copied());
        assert_eq!(t.rows[1].props.w_after, t.grid.last().copied());
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.body[0].as_table(), Some(&original));
    }
}

/// Modify Table Style edits one part at a time (header row, even bands, a corner cell…)
/// with font, fill, borders and cell alignment, and every table using the style follows.
/// a cell's own Top alignment beats a table style that centres vertically, and it
/// survives a .docx round trip (`w:vAlign w:val="top"`).
#[test]
fn explicit_cell_top_beats_a_centred_table_style() {
    use doc4me_doc::props::VAlign;
    fn text_y(s: &mut Session) -> f32 {
        s.layout().pages[0]
            .items
            .iter()
            .find_map(|i| match i {
                crate::layout::Placed::Lines { para, y, .. } if para.text_len == 4 => Some(*y),
                _ => None,
            })
            .unwrap()
    }
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "text.insert", json!({"text": "Cell"}));
    run(&mut s, "table.properties", json!({"rowHeight": 120.0, "rowHeightRule": "exact"}));
    let top = text_y(&mut s);
    run(&mut s, "table.newStyle", json!({"name": "Mid", "wholeTable": {"vAlign": "center"}}));
    let centred = text_y(&mut s);
    assert!(centred > top + 20.0, "the style centres the text: {top} {centred}");
    run(&mut s, "table.cellAlign", json!({"value": "topLeft"}));
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!(t.rows[0].cells[0].props.valign, Some(VAlign::Top));
    assert!((text_y(&mut s) - top).abs() < 0.5, "the cell's Top wins over the style");
    // It saves and comes back as an explicit Top.
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    let t = back.body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!((t.rows[0].cells[0].props.valign, t.rows[0].cells[1].props.valign), (Some(VAlign::Top), None));
    let mut back = Session::new(back);
    assert!((text_y(&mut back) - top).abs() < 0.5);
}

#[test]
fn paste_merge_keeps_emphasis_on_note_marks_and_generated_fields() {
    // a note reference's mark and the numbers or equations layout generates draw in the
    // run's font, so a run made only of one keeps its bold and italic. ASK and SET draw nothing.
    use doc4me_doc::Path;

    for (label, command, params, expected) in [
        ("footnote", "references.footnote", json!({"text": "Note"}), true),
        ("endnote", "references.endnote", json!({"text": "Note"}), true),
        ("PAGE", "insert.field", json!({"instr": "PAGE"}), true),
        ("NUMPAGES", "insert.field", json!({"instr": "NUMPAGES"}), true),
        ("EQ", "insert.field", json!({"instr": r"EQ \f(1,2)"}), true),
        ("ASK", "insert.field", json!({"instr": r#"ASK Name "Who?""#, "result": "Ada"}), false),
        ("SET", "insert.field", json!({"instr": r#"SET Code "X""#, "result": "X"}), false),
    ] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Source \nTarget Z"));
        let start = "Source ".len();
        s.set_selection(crate::Selection::caret(Pos::body(0, start)));
        run(&mut s, command, params);
        let end = start + doc4me_doc::para::OBJ.len_utf8();
        let selection = json!({"anchor": Pos::body(0, start), "focus": Pos::body(0, end)});
        run(&mut s, "select.range", selection.clone());
        run(&mut s, "format.set", json!({"props": {"bold": true, "italic": true}}));
        run(&mut s, "select.range", selection);
        run(&mut s, "edit.copy", json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "edit.pasteMerge", json!({}));

        let target = s.doc.para(StoryRef::Body, &Path::top(1)).unwrap();
        assert_eq!(target.text, format!("Target Z{}", doc4me_doc::para::OBJ), "{label}");
        let pasted = target.props_of_char("Target Z".len());
        assert_eq!((pasted.bold == Some(true), pasted.italic == Some(true)), (expected, expected), "{label}");
    }

    // STYLEREF uses its stored result when non-empty (so complex-script results keep their own
    // emphasis channel) and falls back to "1" when empty.
    for (label, result, props, expected) in [
        ("empty STYLEREF", "", json!({"bold": true, "italic": true}), (true, true)),
        ("Latin STYLEREF", "Heading", json!({"bold": true, "italic": false}), (true, false)),
        ("Arabic STYLEREF", "عنوان", json!({"bold": true, "boldCs": false, "italic": false, "italicCs": true}), (false, true)),
    ] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Source \nTarget Z"));
        let start = "Source ".len();
        s.doc
            .insert_object(
                &Pos::body(0, start),
                doc4me_doc::InlineObject::Field {
                    instr: r#"STYLEREF "Heading 1""#.into(),
                    result: result.into(),
                    locked: false,
                    dirty: false,
                    code: false,
                    form: None,
                },
                &doc4me_doc::CharProps::default(),
            )
            .unwrap();
        let end = start + doc4me_doc::para::OBJ.len_utf8();
        let selection = json!({"anchor": Pos::body(0, start), "focus": Pos::body(0, end)});
        run(&mut s, "select.range", selection.clone());
        run(&mut s, "format.set", json!({"props": props}));
        run(&mut s, "select.range", selection);
        run(&mut s, "edit.copy", json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "edit.pasteMerge", json!({}));

        let target = s.doc.para(StoryRef::Body, &Path::top(1)).unwrap();
        let pasted = target.props_of_char("Target Z".len());
        assert_eq!((pasted.bold == Some(true), pasted.italic == Some(true)), expected, "{label}");
    }
}

#[test]
fn paste_merge_keeps_emphasis_on_stored_field_results() {
    use doc4me_doc::{InlineObject, Path, para::OBJ};

    for (label, field, source_text, props, expected) in [
        ("DATE", true, "", json!({"bold": true, "italic": true}), (true, true)),
        ("complex DATE", true, "", json!({"cs": true, "bold": true, "boldCs": false, "italic": false, "italicCs": true}), (false, true)),
        ("ordinary text", false, "Visible word", json!({"bold": true, "italic": true}), (true, true)),
        ("whitespace", false, "  ", json!({"bold": true, "italic": true}), (false, false)),
    ] {
        let mut s = Session::new(doc4me_doc::Document::from_text(&format!("Source {source_text}\nTarget Z")));
        let start = "Source ".len();
        if field {
            s.set_selection(crate::Selection::caret(Pos::body(0, start)));
            run(&mut s, "insert.field", json!({"instr": r#"DATE \@ "yyyy-MM-dd""#, "result": "2000-01-02"}));
        }
        let copied = if field { OBJ.to_string() } else { source_text.into() };
        let selection = json!({"anchor": Pos::body(0, start), "focus": Pos::body(0, start + copied.len())});
        run(&mut s, "select.range", selection.clone());
        run(&mut s, "format.set", json!({"props": props}));
        run(&mut s, "select.range", selection);
        let source = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
        let source_field = source.objects.first().cloned();
        if field {
            let Some(InlineObject::Field { result, .. }) = &source_field else { panic!("the native DATE field must exist") };
            assert!(result.chars().any(doc4me_layout::para::draws_something), "DATE must have visible text");
        }
        let before = s.doc.body.clone();
        run(&mut s, "edit.copy", json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        let depth = s.undo_depth();
        run(&mut s, "edit.pasteMerge", json!({}));

        let target = s.doc.para(StoryRef::Body, &Path::top(1)).unwrap();
        assert_eq!(target.text, format!("Target Z{copied}"));
        assert_eq!(target.objects.first(), source_field.as_ref(), "{label} must keep the same field");
        let pasted = target.props_of_char("Target Z".len());
        assert_eq!((pasted.bold == Some(true), pasted.italic == Some(true)), expected, "{label}");
        assert_eq!((pasted.bold_cs == Some(true), pasted.italic_cs == Some(true)), expected, "{label}");
        assert_eq!(s.undo_depth(), depth + 1, "{label}");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.body, before, "{label}");
    }
}

#[test]
fn a_synonym_replaces_the_word_and_keeps_its_quotes() {
    // The range a chosen synonym replaces (the context menu's): the word without its quotes or the
    // space after it, while an apostrophe inside a word stays part of it.
    let word = |text: &str, caret: usize| {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": text, "raw": true}));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": caret}}));
        let (a, b) = crate::cmd::review::thesaurus_word(&s, &s.sel.focus).unwrap();
        s.set_selection(crate::Selection { anchor: a, focus: b });
        run(&mut s, "text.insert", json!({"text": "fine", "raw": true}));
        s.doc.plain_text(StoryRef::Body)
    };
    assert_eq!(word("a ‘good’ day", 6), "a ‘fine’ day");
    assert_eq!(word("a 'good' day", 4), "a 'fine' day");
    assert_eq!(word("a good day", 3), "a fine day");
    assert_eq!(word("don’t go", 1), "fine go");
}

/// Document scope returns the caret/selection like the selection path, plus the scope.
#[test]
fn language_scope_document_returns_the_selection_result() {
    let mut s = multi_story_doc();
    s.run("select.text", &json!({"text": "Guten"})).unwrap();
    let out = s.run("review.language", &json!({"lang": "fr-FR", "scope": "document"})).unwrap();
    assert_eq!(out["scope"], "document");
    assert_eq!(out["anchor"], crate::cmd::pos_json(&s.sel.anchor), "{out}");
    assert_eq!(out["focus"], crate::cmd::pos_json(&s.sel.focus), "{out}");
}

/// Linked text objects carry rename metadata explicitly and retain the existing input bounds.
#[test]
fn custom_properties_linked_values_are_typed_bounded_and_atomic() {
    let mut s = s();
    s.doc.set_custom_prop("Status", "draft");
    s.doc.custom_props[0].link_target = Some("OriginalBookmark".into());
    let before = s.doc.clone();
    let depth = s.undo_depth();
    let max = 1 << 20;
    for value in [
        json!({"value": "changed", "linkTarget": 7}),
        json!({"value": 7, "linkTarget": "OriginalBookmark"}),
        json!({"value": "changed", "linkTarget": "OriginalBookmark", "kind": "raw"}),
        json!({"value": "x".repeat(max + 1), "linkTarget": "OriginalBookmark"}),
        json!({"value": "changed", "linkTarget": "x".repeat(max + 1)}),
    ] {
        assert!(s.run("file.properties", &json!({"title": "must roll back", "custom": {"Status": null, "Renamed": value}})).is_err());
        assert_eq!(s.doc, before);
        assert_eq!(s.undo_depth(), depth);
    }
    run(&mut s, "file.properties", json!({"custom": {"Status": {"value": "final", "linkTarget": "OriginalBookmark"}}}));
    run(&mut s, "file.properties", json!({"custom": {"Status": "string edit"}}));
    assert_eq!(s.doc.custom_props[0].link_target.as_deref(), Some("OriginalBookmark"));
    for value in [json!({"value": "unlinked", "linkTarget": null}), json!({"value": "unlinked"})] {
        s.doc.custom_props[0].link_target = Some("OriginalBookmark".into());
        run(&mut s, "file.properties", json!({"custom": {"Status": value}}));
        assert_eq!(s.doc.custom_props[0].link_target, None);
    }
}

#[test]
fn format_state_reports_the_east_asian_theme_face_and_per_run_fallbacks() {
    use doc4me_doc::props::ThemeFont;
    use doc4me_doc::{Document, Path, StoryRef};
    use std::sync::Arc;

    let first = "漢".len();
    let second = "漢字".len();
    let mut doc = Document::from_text("漢字文");
    let defaults = &mut Arc::make_mut(&mut doc.styles).default_chr;
    defaults.font = Some("Example Latin".into());
    defaults.font_ea = Some("Times New Roman".into());
    let para = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    para.format(0, second, &|props| props.font_ea_theme = Some(ThemeFont::MinorEastAsia)).unwrap();
    para.format(first, second, &|props| props.font = Some("Other Latin".into())).unwrap();
    let mut fallback = Session::new(doc.clone());
    for (start, end, family) in [(0, first, "Example Latin"), (first, second, "Other Latin")] {
        fallback.run("select.range", &json!({"anchor": Pos::body(0, start), "focus": Pos::body(0, end)})).unwrap();
        assert_eq!(fallback.run("format.state", &json!({})).unwrap()["fontEastAsia"], family);
    }
    fallback.run("select.range", &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, second)})).unwrap();
    assert!(fallback.run("format.state", &json!({})).unwrap()["fontEastAsia"].is_null(), "the unresolved slot uses each run's own font");

    // Reading a file fills in the face its theme gives a slot.
    let block = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    block
        .format(0, second, &|c| {
            if c.font_ea_theme.is_some() {
                c.font_ea = Some("Example CJK Face".into());
            }
        })
        .unwrap();
    let mut s = Session::new(doc);
    s.run("select.range", &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, second)})).unwrap();
    assert_eq!(s.run("format.state", &json!({})).unwrap()["fontEastAsia"], "Example CJK Face");
    s.run("select.all", &json!({})).unwrap();
    assert!(s.run("format.state", &json!({})).unwrap()["fontEastAsia"].is_null(), "the theme face and named face differ");
}

/// the line cap on typed paragraphs is the engine's, so a control-channel or
/// CLI `text.insert` is held to it as the MCP tool is. At the cap every line goes in as one undo
/// step; one line more is refused before anything is typed.
#[test]
fn typed_paragraphs_are_capped_for_every_caller() {
    use crate::CmdError;
    use crate::cmd::text::MAX_TYPED_PARAGRAPHS;
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "keep"}));
    let (before, depth) = (body_texts(&s), s.undo_depth());
    // "x\n" repeated ends in an empty line: one over the cap. A lone "\r" counts as a break too.
    for over in ["x\n".repeat(MAX_TYPED_PARAGRAPHS), format!("{}x", "x\r\n".repeat(MAX_TYPED_PARAGRAPHS - 1)) + "\rx"] {
        match s.run("text.insert", &json!({"text": over, "paragraphs": true})) {
            Err(CmdError::Params(m)) => assert!(m.contains("10001 lines") && m.contains("at most 10000"), "{m}"),
            r => panic!("not refused: {r:?}"),
        }
        assert_eq!(body_texts(&s), before, "nothing typed");
        assert_eq!(s.undo_depth(), depth, "no undo step");
    }
    let at_cap = vec!["y"; MAX_TYPED_PARAGRAPHS].join("\r\n");
    run(&mut s, "text.insert", json!({"text": at_cap, "paragraphs": true}));
    let paras = body_texts(&s);
    assert_eq!(paras.len(), MAX_TYPED_PARAGRAPHS);
    // Each break is Enter's own, AutoCorrect included: the first sentence gets its capital.
    assert_eq!((paras.first().map(String::as_str), paras.last().map(String::as_str)), (Some("Keepy"), Some("y")));
    assert!(s.undo(), "undo");
    assert_eq!(body_texts(&s).len(), 1, "one undo step takes every line back out");
    assert!(!body_texts(&s).iter().any(|p| p.contains('y')));
}

/// Paste of another program's formatted copy keeps its formatting; Merge Formatting keeps
/// only its emphasis, in the destination's font; Keep Text Only drops it all.
#[test]
fn paste_keeps_source_formatting_from_other_programs() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x"}));
    run(&mut s, "caret.docEnd", json!({}));
    let html = "<p><span style=\"font-family:'Courier New';color:#ff0000\">red <b>bold</b></span></p>";
    let clip = json!({"text": "red bold", "html": html});
    run(&mut s, "edit.paste", clip.clone());
    assert_eq!(text(&s), "xred bold");
    assert_eq!(props_at(&s, 1).font.as_deref(), Some("Courier New"));
    assert!(props_at(&s, 1).color.is_some());
    assert!(!bold_at(&s, 0, 1) && bold_at(&s, 0, 5));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "x");
    run(&mut s, "edit.pasteMerge", clip.clone());
    assert_eq!(text(&s), "xred bold");
    assert_eq!(props_at(&s, 1).font, None, "Merge Formatting takes the destination's font");
    assert_eq!(props_at(&s, 1).color, None);
    assert!(bold_at(&s, 0, 5), "and keeps the emphasis");
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.pasteText", clip);
    assert_eq!(text(&s), "xred bold");
    assert!(!bold_at(&s, 0, 5));

    // Windows' "HTML Format" carries a header with the fragment's byte offsets.
    run(&mut s, "document.setText", json!({"text": ""}));
    let body = "<html><body><!--StartFragment--><b>win</b><!--EndFragment--></body></html>";
    let head = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:SSSSSSSSSS\r\nEndFragment:EEEEEEEEEE\r\n";
    let start = head.len() + body.find("<b>").unwrap();
    let end = head.len() + body.find("<!--EndFragment").unwrap();
    let cf = format!("{head}{body}").replace("SSSSSSSSSS", &format!("{start:010}")).replace("EEEEEEEEEE", &format!("{end:010}"));
    run(&mut s, "edit.paste", json!({"text": "win", "html": cf}));
    assert_eq!(text(&s), "win");
    assert!(bold_at(&s, 0, 0));

    // RTF when there is no HTML.
    run(&mut s, "document.setText", json!({"text": ""}));
    run(&mut s, "edit.paste", json!({"text": "bold then", "rtf": r"{\rtf1\ansi {\b bold}\b0  then}"}));
    assert!(text(&s).starts_with("bold"), "{}", text(&s));
    assert!(bold_at(&s, 0, 0));

    // HTML with nothing to paste (a web picture by address): the text is pasted.
    run(&mut s, "document.setText", json!({"text": ""}));
    run(&mut s, "edit.paste", json!({"text": "alt", "html": "<img src='https://example.com/a.png'>"}));
    assert_eq!(text(&s), "alt");
    let huge = format!("<b>{}</b>", "a".repeat(crate::clip_transfer::MAX_HTML_BYTES));
    assert!(s.run("edit.paste", &json!({"text": "!", "html": huge})).is_err(), "too large is refused");
    assert!(s.run("edit.paste", &json!({"html": "<p> </p>"})).is_err(), "nothing to paste is an error");
    assert!(s.run("edit.pasteMerge", &json!({"rtf": "not rtf"})).is_err());
    assert!(s.run("edit.pasteText", &json!({})).is_err());

    // Our own copy still wins while the system clipboard holds its text.
    run(&mut s, "document.setText", json!({"text": "Own"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.italic", json!({}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({"text": "Own"}));
    assert_eq!(text(&s), "OwnOwn");
    assert_eq!(props_at(&s, 4).italic, Some(true));
}

/// in Web view a share is of the page as wide as the window, so ungrouping a
/// share-sized group there works its members' shares out from that page: they keep their sizes.
#[test]
fn an_ungrouped_member_in_web_view_keeps_its_size() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("document.setText", &json!({"text": "one\ntwo"})).unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200})).unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    s.view.mode = doc4me_layout::ViewMode::Web;
    s.view.web_width = 1000.0;
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = Some(RelSize { from: SizeFrom::Page, pct: 2_000_000 });
        }
    })
    .unwrap();
    s.touch();
    let (gpos, _) = selected(&s).unwrap();
    let group_w = rect_of(&mut s, &gpos)[2];
    assert!((group_w - doc4me_doc::para::MAX_SHARE_LEN).abs() < 0.5, "{group_w}");
    s.run("arrange.ungroup", &json!({})).unwrap();
    let mut widths: Vec<f32> = all_objects(&s).iter().map(|(p, _)| rect_of(&mut s, p)[2]).collect();
    widths.sort_by(f32::total_cmp);
    // The group was 260 pt wide: the rectangle 100 of them, the ellipse 60.
    let want = [group_w * 60.0 / 260.0, group_w * 100.0 / 260.0];
    assert!(widths.len() == 2 && widths.iter().zip(want).all(|(w, x)| (w - x).abs() < 1.0), "{widths:?}, not {want:?}");
}

/// a side a size call leaves keeps its share and its own length, not the length the share
/// draws it at, so removing the share later gives back the size it had.
#[test]
fn size_command_keeps_the_own_length_of_a_side_that_keeps_its_share() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    let half_page = Some(RelSize { from: SizeFrom::Page, pct: 50_000 });
    for (params, kept) in [
        (json!({"width": 200, "lockAspect": false}), (false, true)),
        (json!({"height": 80, "lockAspect": false}), (true, false)),
        (json!({"lockAspect": false}), (true, true)),
    ] {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("document.setText", &json!({"text": "one"})).unwrap();
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
        with_obj(&mut s, |o| {
            if let Some(f) = o.float_mut() {
                f.rel_w = half_page;
                f.rel_h = half_page;
            }
        })
        .unwrap();
        s.touch();
        s.run("shape.size", &params).unwrap();
        let (_, o) = selected(&s).unwrap();
        let (w, h, f) = o.frame().unwrap();
        assert_eq!((f.rel_w.is_some(), f.rel_h.is_some()), kept, "{params}");
        if kept.0 {
            assert_eq!(w, 100.0, "{params}: the width keeps its own length");
        }
        if kept.1 {
            assert_eq!(h, 50.0, "{params}: the height keeps its own length");
        }
    }
}

/// `picture.size` / `shape.size` work from the drawn size when a share applies, and clear
/// the share of any side they set even when the new value equals the object's hidden own size.
#[test]
fn size_command_uses_drawn_size_and_clears_share_even_at_own_size() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    let half_page = Some(RelSize { from: SizeFrom::Page, pct: 50_000 });
    let share_of = |s: &Session| selected(s).and_then(|(_, o)| o.frame().map(|(_, _, f)| (f.rel_w, f.rel_h)));

    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("document.setText", &json!({"text": "one"})).unwrap();
    let (page_w, page_h) = (s.doc.last_section.page_w, s.doc.last_section.page_h);
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = half_page;
            f.rel_h = half_page;
        }
    })
    .unwrap();
    s.touch();
    let (pos, _) = selected(&s).unwrap();
    assert!((rect_of(&mut s, &pos)[2] - page_w / 2.0).abs() < 0.5);
    assert!((rect_of(&mut s, &pos)[3] - page_h / 2.0).abs() < 0.5);

    // Scaling by 50% scales from the drawn half-page size, not the hidden 100x50 own size.
    s.run("shape.size", &json!({"scale": 50})).unwrap();
    assert_eq!(share_of(&s), Some((None, None)));
    let (pos, _) = selected(&s).unwrap();
    let scaled = rect_of(&mut s, &pos);
    assert!((scaled[2] - page_w / 4.0).abs() < 0.5, "{scaled:?}");
    assert!((scaled[3] - page_h / 4.0).abs() < 0.5, "{scaled:?}");

    // Setting width to the hidden own width (100) with lockAspect=false clears rel_w while keeping rel_h.
    s.run("shape.size", &json!({"width": 100, "height": 50, "lockAspect": false})).unwrap();
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = half_page;
            f.rel_h = half_page;
        }
    })
    .unwrap();
    s.touch();
    s.run("shape.size", &json!({"width": 100, "lockAspect": false})).unwrap();
    assert_eq!(share_of(&s), Some((None, half_page)));
    let (pos, _) = selected(&s).unwrap();
    let resized = rect_of(&mut s, &pos);
    assert!((resized[2] - 100.0).abs() < 0.5, "{resized:?}");
    assert!((resized[3] - page_h / 2.0).abs() < 0.5, "{resized:?}");
}

/// ungrouping a group its share of the page draws past 4000 pt leaves a member that
/// tall its size, as its share of what the group's share is of; the 4000 pt an object's own size
/// stops at would shrink it. A share past the longest a share draws (4000 % here, as JSON import
/// accepts) leaves the group drawn at that longest, and its members at their part of it.
#[test]
fn an_ungrouped_member_past_4000_pt_keeps_its_size() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    for pct in [1_000_000, 4_000_000] {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("document.setText", &json!({"text": "one\ntwo"})).unwrap();
        let page_h = s.doc.last_section.page_h;
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200})).unwrap();
        s.run("select.addObject", &json!({"index": 0})).unwrap();
        s.run("arrange.group", &json!({})).unwrap();
        with_obj(&mut s, |o| {
            if let Some(f) = o.float_mut() {
                f.rel_h = Some(RelSize { from: SizeFrom::Page, pct });
            }
        })
        .unwrap();
        s.touch();
        let (gpos, _) = selected(&s).unwrap();
        let group_h = rect_of(&mut s, &gpos)[3];
        let drawn = (page_h * pct as f32 / 100_000.0).min(doc4me_doc::para::MAX_SHARE_LEN);
        assert!((group_h - drawn).abs() < 0.5, "{pct}: {group_h}");
        s.run("arrange.ungroup", &json!({})).unwrap();
        let mut heights: Vec<f32> = all_objects(&s).iter().map(|(p, _)| rect_of(&mut s, p)[3]).collect();
        heights.sort_by(f32::total_cmp);
        // The group was 90 pt tall: the rectangle 50 of them, the ellipse 40.
        let want = [group_h * 40.0 / 90.0, group_h * 50.0 / 90.0];
        assert!(heights.len() == 2 && heights.iter().zip(want).all(|(h, w)| (h - w).abs() < 1.0), "{pct}: {heights:?}, not {want:?}");
    }
}

/// a group in line with text is drawn at its own size whatever share it holds, so
/// ungrouping it leaves its members the sizes it showed them at, not the share's.
#[test]
fn an_inline_group_with_a_share_ungroups_at_its_own_size() {
    use doc4me_doc::para::{RelSize, SizeFrom, Wrap};
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("document.setText", &json!({"text": "one\ntwo"})).unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200})).unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.wrap = Wrap::Inline;
            f.rel_w = Some(RelSize { from: SizeFrom::Page, pct: 50_000 });
        }
    })
    .unwrap();
    s.touch();
    s.run("arrange.ungroup", &json!({})).unwrap();
    let sizes: Vec<(f32, f32)> = all_objects(&s).iter().filter_map(|(_, o)| o.frame().map(|(w, h, _)| (w, h))).collect();
    let has = |w: f32, h: f32| sizes.iter().any(|&(x, y)| (x - w).abs() < 0.5 && (y - h).abs() < 0.5);
    assert!(sizes.len() == 2 && has(100.0, 50.0) && has(60.0, 40.0), "{sizes:?}");
}

/// an object's size as a share of the page or a margin stays its own: a size set by
/// dragging replaces it (even the object's own size, which the share hid), a group made with it
/// first doesn't take it, and ungrouping a group sized so leaves each member the size it showed.
#[test]
fn a_share_of_the_page_stays_with_its_object() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    let quarter = Some(RelSize { from: SizeFrom::Page, pct: 25_000 });
    let share_of = |s: &Session| selected(s).and_then(|(_, o)| o.frame().map(|(_, _, f)| (f.rel_w, f.rel_h)));
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("document.setText", &json!({"text": "one\ntwo"})).unwrap();
    let page_w = s.doc.last_section.page_w;
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = quarter;
        }
    })
    .unwrap();
    s.touch();
    let (pos, _) = selected(&s).unwrap();
    assert!((rect_of(&mut s, &pos)[2] - page_w / 4.0).abs() < 0.5);
    // Dragged to 100 pt wide, its own width: that is the width it shows now.
    s.run("arrange.bounds", &json!({"width": 100, "height": 50})).unwrap();
    assert_eq!(share_of(&s), Some((None, None)));
    let (pos, _) = selected(&s).unwrap();
    assert!((rect_of(&mut s, &pos)[2] - 100.0).abs() < 0.5);
    // Grouped first with another: the group's box is the one around them, not a share.
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = quarter;
        }
    })
    .unwrap();
    s.touch();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200})).unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    let g = s.run("arrange.group", &json!({})).unwrap();
    let gpos: Pos = serde_json::from_value(g["pos"].clone()).unwrap();
    assert_eq!(share_of(&s), Some((None, None)));
    assert!(near(rect_of(&mut s, &gpos), [100.0, 150.0, 260.0, 90.0]), "{:?}", rect_of(&mut s, &gpos));
    // A group sized as half the page: ungrouped, its members keep the places and sizes it showed
    // them at, none of them half the page.
    with_obj(&mut s, |o| {
        if let Some(f) = o.float_mut() {
            f.rel_w = Some(RelSize { from: SizeFrom::Page, pct: 50_000 });
        }
    })
    .unwrap();
    s.touch();
    let shown = rect_of(&mut s, &gpos);
    assert!((shown[2] - page_w / 2.0).abs() < 0.5, "{shown:?}");
    s.run("arrange.ungroup", &json!({})).unwrap();
    let list = all_objects(&s);
    assert_eq!(list.len(), 2);
    for (_, o) in &list {
        assert_eq!(o.frame().map(|(_, _, f)| (f.rel_w, f.rel_h)), Some((None, None)));
    }
    let rects: Vec<[f32; 4]> = list.iter().map(|(p, _)| rect_of(&mut s, p)).collect();
    let (x0, x1) = rects.iter().fold((f32::MAX, f32::MIN), |(a, b), r| (a.min(r[0]), b.max(r[0] + r[2])));
    assert!((x0 - shown[0]).abs() < 0.5 && (x1 - (shown[0] + shown[2])).abs() < 0.5, "{rects:?} in {shown:?}");
}

/// Toggling `moveWithText` preserves horizontal anchor relations (`Margin`, `RightMargin`,
/// `Character`, `Column`, `Page`) and offset when the object has no horizontal alignment.
#[test]
fn move_with_text_preserves_horizontal_anchor_relations_without_alignment() {
    use doc4me_doc::para::Anchor;
    for rel in [Anchor::Margin, Anchor::RightMargin, Anchor::Character, Anchor::Column, Anchor::Page] {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("text.insert", &json!({"text": "A line of body text.\n"})).unwrap();
        let data = crate::cmd::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data, "width": 100})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();

        with_float(&mut s, |f| {
            f.h_align = None;
            f.h_rel = rel;
            f.x = 35.0;
        })
        .unwrap();
        s.touch();

        // Toggle moveWithText false
        s.run("arrange.moveWithText", &json!({"value": false})).unwrap();
        let (_, obj) = selected(&s).unwrap();
        let float = obj.frame().unwrap().2;
        assert_eq!(float.v_rel, Anchor::Page, "expected Page v_rel for {rel:?}");
        assert_eq!(float.h_rel, rel, "expected {rel:?} preserved on moveWithText false");
        assert!((float.x - 35.0).abs() < 0.01, "expected x preserved on moveWithText false");

        // Toggle moveWithText true
        s.run("arrange.moveWithText", &json!({"value": true})).unwrap();
        let (_, obj) = selected(&s).unwrap();
        let float = obj.frame().unwrap().2;
        assert_eq!(float.v_rel, Anchor::Paragraph, "expected Paragraph v_rel for {rel:?}");
        assert_eq!(float.h_rel, rel, "expected {rel:?} preserved on moveWithText true");
        assert!((float.x - 35.0).abs() < 0.01, "expected x preserved on moveWithText true");
    }
}

/// Changing `moveWithText` on an object with `h_align` set preserves its horizontal
/// anchor relation and layout position without displacement.
#[test]
fn move_with_text_preserves_horizontal_position_when_h_align_set() {
    use doc4me_doc::para::{Anchor, FloatAlign};
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("text.insert", &json!({"text": "First body paragraph with some text.\n"})).unwrap();
    let data = crate::cmd::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data, "width": 100})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();

    // Set horizontal alignment to End (right)
    let (pos, _) = selected(&s).unwrap();
    with_float(&mut s, |f| {
        f.h_align = Some(FloatAlign::End);
        f.h_rel = Anchor::Margin;
    })
    .unwrap();
    s.touch();

    let hit_before = s.layout().object(&pos, 0).unwrap();
    let x_before = hit_before.rect.x;

    // Toggle moveWithText false
    s.run("arrange.moveWithText", &json!({"value": false})).unwrap();
    let (pos, obj) = selected(&s).unwrap();
    let float = obj.frame().unwrap().2;
    assert_eq!(float.v_rel, Anchor::Page);
    assert_eq!(float.h_align, Some(FloatAlign::End));
    assert_eq!(float.h_rel, Anchor::Margin);
    s.touch();
    let hit_after = s.layout().object(&pos, 0).unwrap();
    assert!((hit_after.rect.x - x_before).abs() < 0.01, "{:?} vs {:?}", hit_after.rect.x, x_before);

    // Toggle moveWithText true
    s.run("arrange.moveWithText", &json!({"value": true})).unwrap();
    let (pos, obj) = selected(&s).unwrap();
    let float = obj.frame().unwrap().2;
    assert_eq!(float.v_rel, Anchor::Paragraph);
    assert_eq!(float.h_align, Some(FloatAlign::End));
    assert_eq!(float.h_rel, Anchor::Margin);
    s.touch();
    let hit_after2 = s.layout().object(&pos, 0).unwrap();
    assert!((hit_after2.rect.x - x_before).abs() < 0.01, "{:?} vs {:?}", hit_after2.rect.x, x_before);
}

/// `layout.pageNumberFormat` sets the section's number format and start; a call without
/// `start` keeps it (the ribbon's old plain call cleared it), and a null `start` numbers on
/// from the section before — the Format Page Numbers dialog's "Continue from previous
/// section".
#[test]
fn page_number_format_keeps_or_clears_the_start() {
    let mut s = s();
    s.run("layout.pageNumberFormat", &json!({"format": "upperRoman", "start": 3})).unwrap();
    let x = sect(&mut s);
    assert_eq!((x.page_num_format, x.page_num_start), (NumFormat::UpperRoman, Some(3)));
    s.run("layout.pageNumberFormat", &json!({"format": "lowerLetter"})).unwrap();
    let x = sect(&mut s);
    assert_eq!((x.page_num_format, x.page_num_start), (NumFormat::LowerLetter, Some(3)), "a format change keeps the start");
    s.run("layout.pageNumberFormat", &json!({"start": null})).unwrap();
    let x = sect(&mut s);
    assert_eq!((x.page_num_format, x.page_num_start), (NumFormat::LowerLetter, None), "continue numbers on from the section before");
    // The result carries the section back (scripts read it instead of the dialog).
    let back = s.run("layout.pageNumberFormat", &json!({"format": "decimal", "start": 1})).unwrap();
    assert_eq!(back["pageNumFormat"], "decimal");
    assert_eq!(back["pageNumStart"], 1);

    // from a linked footer on a later section's page, `sect` and `layout.pageNumberFormat`
    // read and update that page's section, not the earlier section that defined the footer.
    let mut s = Session::new(doc4me_doc::Document::from_text("front\nbody"));
    s.run("select.text", &json!({"text": "front"})).unwrap();
    s.run("caret.end", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("insert.editFooter", &json!({"page": 0})).unwrap();
    s.run("text.insert", &json!({"text": "Footer on sec 0"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("insert.editFooter", &json!({"page": 1})).unwrap();
    assert_eq!(section_index_of_focus(&mut s), 1);
    s.run("layout.pageNumberFormat", &json!({"format": "lowerRoman", "start": 5})).unwrap();
    let secs = s.doc.sections();
    assert_eq!((secs[0].1.page_num_format, secs[0].1.page_num_start), (NumFormat::Decimal, None));
    assert_eq!((secs[1].1.page_num_format, secs[1].1.page_num_start), (NumFormat::LowerRoman, Some(5)));
    assert_eq!(s.layout().pages[1].number, 5);
}

/// Inserting a page number into the footer while editing an inherited header preserves the
/// inherited footer content and keeps both sections sharing the footer part without unlinking.
#[test]
fn inherited_footer_preserves_content_when_numbering_from_inherited_header() {
    let mut s = Session::new(doc4me_doc::Document::from_text("front\nbody"));
    s.run("select.text", &json!({"text": "front"})).unwrap();
    s.run("caret.end", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();

    // Set up header and footer in section 0.
    s.run("insert.editHeader", &json!({"page": 0})).unwrap();
    s.run("text.insert", &json!({"text": "Header on sec 0"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();

    s.run("insert.editFooter", &json!({"page": 0})).unwrap();
    s.run("text.insert", &json!({"text": "Footer on sec 0"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();

    // Edit the inherited header from section 1's page.
    s.run("insert.editHeader", &json!({"page": 1})).unwrap();
    assert_eq!(section_index_of_focus(&mut s), 1);

    // Insert page number at bottom of page (into the footer).
    s.run("insert.pageNumber", &json!({"position": "bottom", "align": "right"})).unwrap();

    // Verify footer text retains "Footer on sec 0" as well as the PAGE field.
    let secs = s.doc.sections();
    assert_eq!(secs[1].1.footers.default, None, "section 1 continues to inherit footer from section 0");
    let fid = secs[0].1.footers.default.expect("section 0 footer exists");
    let footer_text = s.doc.plain_text(doc4me_doc::StoryRef::Part(fid));
    assert!(footer_text.contains("Footer on sec 0"), "inherited footer content was preserved");
    let has_page_field = s.doc.story(doc4me_doc::StoryRef::Part(fid)).is_some_and(|blocks| {
        blocks.iter().any(|b| match &**b {
            doc4me_doc::Block::Para(p) => p.objects.iter().any(|obj| match obj {
                doc4me_doc::InlineObject::Field { instr, .. } | doc4me_doc::InlineObject::FieldStart { instr, .. } => {
                    instr.split_whitespace().next().is_some_and(|name| name.eq_ignore_ascii_case("PAGE"))
                }
                _ => false,
            }),
            _ => false,
        })
    });
    assert!(has_page_field, "footer contains the PAGE field");

    // Both page 0 and page 1 render the shared footer with page numbers.
    let l = s.layout();
    assert_eq!(l.pages[0].footer_story, Some(fid));
    assert_eq!(l.pages[1].footer_story, Some(fid));
}

/// Inserting a page number while editing an inherited footer preserves the inherited content
/// and keeps both sections sharing the footer part without unlinking.
#[test]
fn inherited_footer_preserves_content_when_numbering_from_inherited_footer() {
    let mut s = Session::new(doc4me_doc::Document::from_text("front\nbody"));
    s.run("select.text", &json!({"text": "front"})).unwrap();
    s.run("caret.end", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("insert.editFooter", &json!({"page": 0})).unwrap();
    s.run("text.insert", &json!({"text": "Footer on sec 0"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();

    // Edit the inherited footer from section 1's page.
    s.run("insert.editFooter", &json!({"page": 1})).unwrap();
    assert_eq!(section_index_of_focus(&mut s), 1);

    // Insert page number at bottom of page.
    s.run("insert.pageNumber", &json!({"position": "bottom", "align": "right"})).unwrap();

    // Verify footer text retains "Footer on sec 0" as well as the PAGE field.
    let secs = s.doc.sections();
    assert_eq!(secs[1].1.footers.default, None, "section 1 continues to inherit footer from section 0");
    let fid = secs[0].1.footers.default.expect("section 0 footer exists");
    let footer_text = s.doc.plain_text(doc4me_doc::StoryRef::Part(fid));
    assert!(footer_text.contains("Footer on sec 0"), "inherited footer content was preserved");
    let has_page_field = s.doc.story(doc4me_doc::StoryRef::Part(fid)).is_some_and(|blocks| {
        blocks.iter().any(|b| match &**b {
            doc4me_doc::Block::Para(p) => p.objects.iter().any(|obj| match obj {
                doc4me_doc::InlineObject::Field { instr, .. } | doc4me_doc::InlineObject::FieldStart { instr, .. } => {
                    instr.split_whitespace().next().is_some_and(|name| name.eq_ignore_ascii_case("PAGE"))
                }
                _ => false,
            }),
            _ => false,
        })
    });
    assert!(has_page_field, "footer contains the PAGE field");

    // Both page 0 and page 1 render the shared footer with page numbers.
    let l = s.layout();
    assert_eq!(l.pages[0].footer_story, Some(fid));
    assert_eq!(l.pages[1].footer_story, Some(fid));
}

/// in Read Mode a section whose text runs down is laid out on its page turned on
/// its side, not on the reflowed page, and its members' shares are worked out from that page.
#[test]
fn an_ungrouped_member_in_a_turned_section_in_read_mode_keeps_its_size() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    let mut s = grouped_in_second_section(false);
    s.doc.last_section.text_direction = doc4me_doc::props::TextDirection::Down;
    s.touch();
    s.view.read_mode = true;
    s.view.read_width = 500.0;
    let page_h = s.doc.last_section.page_h;
    ungroups_keeping_widths(&mut s, RelSize { from: SizeFrom::Page, pct: 2_000_000 }, (page_h * 20.0).min(doc4me_doc::para::MAX_SHARE_LEN));
}

/// a group in a continuous section that starts partway down a page is sized from
/// that section's margins, not the page's first section's, and so are its members' shares.
#[test]
fn an_ungrouped_member_in_a_continuous_section_keeps_its_size() {
    use doc4me_doc::para::{RelSize, SizeFrom};
    let mut s = grouped_in_second_section(true);
    let text_w = s.doc.last_section.text_width();
    ungroups_keeping_widths(&mut s, RelSize { from: SizeFrom::Margin, pct: 3_000_000 }, (text_w * 30.0).min(doc4me_doc::para::MAX_SHARE_LEN));
}

/// Document scope is refused under editing protection, before anything changes.
#[test]
fn language_document_scope_is_refused_under_protection() {
    for mode in ["readOnly", "comments", "forms"] {
        let mut s = multi_story_doc();
        s.doc.settings.protection = Some(mode.into());
        let before = s.doc.clone();
        let e = s.run("review.language", &json!({"lang": "fr-FR", "detect": false, "scope": "document"})).unwrap_err();
        assert!(matches!(e, CmdError::Disabled(_)), "{mode}: {e:?}");
        assert!(s.doc == before, "{mode}: nothing changed");
        assert!(s.prefs.detect_language, "{mode}: the detect preference is untouched");
    }
}

#[test]
fn language_bad_scope_is_a_params_error() {
    let mut s = multi_story_doc();
    let before = s.doc.clone();
    for bad in [json!("everything"), json!(1), json!(true), json!(["document"])] {
        let e = s.run("review.language", &json!({"lang": "fr-FR", "detect": false, "scope": bad})).unwrap_err();
        assert!(matches!(e, CmdError::Params(_)), "{e:?}");
    }
    assert!(s.doc == before);
    assert!(s.prefs.detect_language);
}

#[test]
fn language_default_scope_is_selection_only() {
    let mut s = multi_story_doc();
    s.run("select.text", &json!({"text": "Guten"})).unwrap();
    s.run("review.language", &json!({"lang": "fr-FR"})).unwrap();
    let rows = proofing_rows(&s);
    assert!(rows.iter().any(|r| r.1.as_deref() == Some("fr-FR")));
    assert!(rows.iter().filter(|r| r.1.as_deref() == Some("fr-FR")).count() < rows.len() / 2);
    let mut s = multi_story_doc();
    s.run("select.text", &json!({"text": "Guten"})).unwrap();
    s.run("review.language", &json!({"lang": "fr-FR", "scope": "selection"})).unwrap();
    assert_eq!(proofing_rows(&s), rows);
}

#[test]
fn a_table_style_cant_take_normal_tables_names() {
    // Word reads a table style named Normal Table or Table Normal, in any case, as Normal Table,
    // which gives a table nothing; Word refuses those names for other styles.
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let normal = s.doc.styles.styles.iter().find(|x| x.is_normal_table()).map(|x| x.name.clone()).expect("Normal Table");
    for name in ["Normal Table", "Table Normal", "normal table", "TABLE NORMAL"] {
        assert!(s.run("table.newStyle", &json!({"name": name})).is_err(), "table.newStyle `{name}`");
    }
    run(&mut s, "table.newStyle", json!({"name": "Mine", "basedOn": "Table Grid"}));
    for name in ["Normal Table", "table normal"] {
        assert!(s.run("table.modifyStyle", &json!({"style": "Mine", "name": name})).is_err(), "table.modifyStyle `{name}`");
        assert!(s.run("styles.modify", &json!({"style": "Mine", "name": name})).is_err(), "styles.modify `{name}`");
    }
    assert!(s.run("styles.modify", &json!({"style": "Mine", "name": "Table Grid"})).is_err(), "another style's name");
    // The Organizer's rename refuses them too, padded or not.
    for name in ["Normal Table", "Table Normal", "table normal", " table normal "] {
        assert!(s.run("styles.rename", &json!({"style": "Mine", "name": name})).is_err(), "styles.rename `{name}`");
    }
    assert!(s.doc.styles.find("Mine").is_some_and(|x| !x.is_normal_table()), "Mine keeps its name");
    // Normal Table itself may still take either of its names, and other names stay free.
    run(&mut s, "table.modifyStyle", json!({"style": normal, "name": "table normal"}));
    assert!(s.doc.styles.styles.iter().any(|x| x.is_normal_table()));
    run(&mut s, "styles.modify", json!({"style": "Mine", "name": "Mine Two"}));
    assert!(s.doc.styles.find("Mine Two").is_some_and(|x| x.kind == doc4me_doc::styles::StyleKind::Table));
    // Blanks around a name don't count: the name stored is the one checked, so a padded one is
    // refused alike, leaves Normal Table what it is, and can't be given twice.
    assert!(s.run("styles.modify", &json!({"style": "Mine Two", "name": " Table Normal "})).is_err(), "a padded reserved name");
    run(&mut s, "styles.modify", json!({"style": "table normal", "name": " normal table "}));
    assert_eq!(s.doc.styles.styles.iter().find(|x| x.is_normal_table()).map(|x| x.name.as_str()), Some("normal table"));
    run(&mut s, "styles.modify", json!({"style": "normal table", "name": "Normal Table"}));
    run(&mut s, "styles.modify", json!({"style": "Mine Two", "name": " Padded "}));
    assert_eq!(s.doc.styles.find("Padded").map(|x| x.name.as_str()), Some("Padded"));
    assert!(s.run("styles.modify", &json!({"style": "Table Grid", "name": " Padded "})).is_err(), "a padded name already taken");
    // A blank name still changes nothing.
    run(&mut s, "styles.modify", json!({"style": "Padded", "name": "  "}));
    assert!(s.doc.styles.find("Padded").is_some());
}

/// A malformed colour must not silently replace a coloured item with its style colour.
#[test]
fn smart_art_item_colors_reject_invalid_values_without_changing_the_graphic() {
    let mut s = s();
    run(&mut s, "insert.smartArt", json!({"items": [{"text": "Keep", "color": "123456"}]}));
    let before = cmd::smart_art::selected_smart_art(&s).unwrap();
    for command in ["insert.smartArt", "smartArt.items"] {
        for color in [json!("nope"), json!(42), json!(true), json!([]), json!({})] {
            assert!(s.run(command, &json!({"items": [{"text": "Replace", "color": color}]})).is_err(), "{command}: {color}");
            assert_eq!(cmd::smart_art::selected_smart_art(&s).unwrap(), before);
        }
        run(&mut s, command, json!({"items": [{"text": "Default", "color": null}, {"text": "Omitted"}]}));
        assert!(!cmd::smart_art::selected_smart_art(&s).unwrap().has_custom_colors());
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(cmd::smart_art::selected_smart_art(&s).unwrap(), before);
    }
}

/// An item's own colour survives item edits and layout changes, and a style colour drops it.
#[test]
fn smart_art_item_colors_stay_until_a_style_is_picked() {
    let mut s = s();
    run(&mut s, "insert.smartArt", json!({"layout": "process"}));
    let colors = |s: &Session| cmd::smart_art::selected_smart_art(s).unwrap().items.iter().map(|i| i.color.map(|c| c.hex())).collect::<Vec<_>>();
    assert!(!cmd::smart_art::selected_smart_art(&s).unwrap().has_custom_colors());
    run(&mut s, "smartArt.itemColor", json!({"index": 1, "color": "FF8800"}));
    assert_eq!(colors(&s), [None, Some("FF8800".to_string()), None, None]);
    run(&mut s, "smartArt.items", json!({"items": [{"text": "A"}, {"text": "B", "color": "#ff8800"}]}));
    run(&mut s, "smartArt.layout", json!({"layout": "cycle"}));
    run(&mut s, "smartArt.addShape", json!({"after": 0}));
    assert_eq!(colors(&s), [None, None, Some("FF8800".to_string())]);
    assert!(s.run("smartArt.itemColor", &json!({"index": 0, "color": "nope"})).is_err());
    run(&mut s, "smartArt.itemColor", json!({"index": 2}));
    assert!(!cmd::smart_art::selected_smart_art(&s).unwrap().has_custom_colors());
    run(&mut s, "smartArt.itemColor", json!({"index": 0, "color": "00FF00"}));
    run(&mut s, "smartArt.colors", json!({"variant": "accent2"}));
    assert!(!cmd::smart_art::selected_smart_art(&s).unwrap().has_custom_colors());
    run(&mut s, "edit.undo", json!({}));
    assert!(cmd::smart_art::selected_smart_art(&s).unwrap().has_custom_colors(), "undo brings the colours back");
}

/// A comment or reply made here carries its UTC time as `date_utc` too, so it shows in local time
/// and is saved as `dateUtc`.
#[test]
fn new_comments_and_replies_carry_their_utc_time() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Some text"}));
    run(&mut s, "select.all", json!({}));
    let id = run(&mut s, "review.newComment", json!({"text": "one"}))["id"].as_u64().unwrap();
    run(&mut s, "review.reply", json!({"id": id, "text": "two"}));
    assert_eq!(s.doc.comments.len(), 2);
    for c in s.doc.comments.values() {
        assert!(c.date.ends_with('Z'), "{}", c.date);
        assert_eq!(c.date_utc.as_str(), c.date.as_str());
    }
}

#[test]
fn copying_a_list_puts_real_lists_on_the_clipboard() {
    // other programs read lists from the copy's HTML and RTF, so a copied numbered list
    // with a nested item, and a bulleted list, arrive as lists of the same kind and depth.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "one\ntwo\nthree\ndot"}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 2, "off": 5}}));
    run(&mut s, "para.numbering", json!({}));
    run(&mut s, "select.range", json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 3}}));
    run(&mut s, "para.listLevel", json!({"level": 1}));
    run(&mut s, "select.range", json!({"anchor": {"block": 3, "off": 0}, "focus": {"block": 3, "off": 3}}));
    run(&mut s, "para.bullets", json!({}));
    let source = list_marks(&s.doc);
    assert_eq!(source, [Some((false, 0)), Some((false, 1)), Some((false, 0)), Some((true, 0))]);
    run(&mut s, "select.all", json!({}));
    let r = run(&mut s, "edit.copy", json!({"formats": true}));

    // HTML: the nested item sits in a list inside the outer numbered list.
    let html = r["html"].as_str().unwrap_or_default().to_string();
    let (ol, two, three) = (html.find("<ol"), html.find("two"), html.find("three"));
    assert!(ol.is_some_and(|ol| Some(ol) < two), "a numbered list around the items: {html}");
    let inner = html.get(ol.unwrap_or(0) + 3..two.unwrap_or(0)).unwrap_or_default();
    assert!(inner.contains("<ol") || inner.contains("<ul"), "the second item is nested: {html}");
    assert!(html.get(three.unwrap_or(0)..).is_some_and(|t| t.contains("<ul")), "a bulleted list for the last item: {html}");
    assert_eq!(list_marks(&doc4me_formats::html::import(&html)), source, "{html}");

    // RTF: the same lists, read back.
    let rtf = r["rtf"].as_str().unwrap_or_default();
    assert_eq!(list_marks(&doc4me_formats::rtf::import(rtf.as_bytes()).unwrap()), source, "{rtf}");
}

#[test]
fn paragraph_spacing_preset_cancels_lines_inherited_from_custom_base_style() {
    use doc4me_doc::props::ParaProps;

    let mut s = Session::new(Document::new());
    {
        let sheet = Arc::make_mut(&mut s.doc.styles);
        sheet.default_para.space_before_lines = Some(2.0);
        sheet.get_mut("Normal").unwrap().para.space_after_lines = Some(1.5);
        sheet.styles.push(Style {
            id: "CustomBase".into(),
            name: "Custom Base".into(),
            kind: StyleKind::Paragraph,
            builtin: false,
            para: ParaProps { space_before_lines: Some(1.0), space_after_lines: Some(0.5), ..Default::default() },
            ..Default::default()
        });
        sheet.styles.push(Style {
            id: "CustomBeforeOnly".into(),
            name: "Custom Before Only".into(),
            kind: StyleKind::Paragraph,
            builtin: false,
            para: ParaProps { space_before_lines: Some(1.0), ..Default::default() },
            ..Default::default()
        });
        sheet.get_mut("Heading1").unwrap().based_on = Some("CustomBase".into());
        sheet.get_mut("Heading2").unwrap().based_on = Some("Heading1".into());
        sheet.get_mut("Subtitle").unwrap().based_on = Some("CustomBeforeOnly".into());
    }

    let resolve = |s: &Session, style: &str| {
        let rp = s.doc.styles.resolve_para(&ParaProps { style: Some(style.into()), ..Default::default() });
        (rp.space_before, rp.space_after)
    };
    assert_eq!(resolve(&s, "Heading1"), (12.0, 6.0));
    assert_eq!(resolve(&s, "Heading2"), (12.0, 6.0));
    assert_eq!(resolve(&s, "Subtitle"), (12.0, 8.0));

    s.run("design.paragraphSpacing", &json!({"value": "open"})).unwrap();

    // Defaults and plain built-in styles have no custom-inherited lines, so they stay `None`.
    assert_eq!((s.doc.styles.default_para.space_before_lines, s.doc.styles.default_para.space_after_lines), (None, None));
    let normal = s.doc.styles.get("Normal").unwrap();
    assert_eq!((normal.para.space_before_lines, normal.para.space_after_lines), (None, None));
    assert_eq!(resolve(&s, "Normal"), (0.0, 10.0));

    // Built-in styles inheriting lines from a custom base cancel them with `Some(0.0)`.
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((h1.para.space_before_lines, h1.para.space_after_lines), (Some(0.0), Some(0.0)));
    assert_eq!(resolve(&s, "Heading1"), (0.0, 10.0));
    assert_eq!(resolve(&s, "Heading2"), (0.0, 10.0));

    let subtitle = s.doc.styles.get("Subtitle").unwrap();
    assert_eq!((subtitle.para.space_before_lines, subtitle.para.space_after_lines), (Some(0.0), None));
    assert_eq!(resolve(&s, "Subtitle"), (0.0, 10.0));

    // Custom base styles themselves are left untouched.
    let custom = s.doc.styles.get("CustomBase").unwrap();
    assert_eq!((custom.para.space_before_lines, custom.para.space_after_lines), (Some(1.0), Some(0.5)));
    assert_eq!(resolve(&s, "CustomBase"), (12.0, 6.0));

    // Applying another preset remains idempotent and still cancels the inherited lines.
    s.run("design.paragraphSpacing", &json!({"value": "none"})).unwrap();
    assert_eq!(resolve(&s, "Heading1"), (0.0, 0.0));
    assert_eq!(resolve(&s, "Heading2"), (0.0, 0.0));
    assert_eq!(resolve(&s, "Subtitle"), (0.0, 0.0));
}

#[test]
fn paragraph_spacing_preset_updates_builtin_styles_and_keeps_custom_styles() {
    let mut s = Session::new(Document::new());
    Arc::make_mut(&mut s.doc.styles).styles.push(Style {
        id: "CustomSpacing".into(),
        name: "Custom Spacing".into(),
        kind: StyleKind::Paragraph,
        builtin: false,
        para: doc4me_doc::props::ParaProps { space_after: Some(24.0), ..Default::default() },
        ..Default::default()
    });

    s.run("design.paragraphSpacing", &json!({"value": "double"})).unwrap();

    let normal = s.doc.styles.get("Normal").unwrap();
    assert_eq!(normal.para.line_spacing, Some(LineSpacing::Multiple(2.0)));
    let heading = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((heading.para.space_before, heading.para.space_after), (Some(0.0), Some(8.0)));
    assert_eq!(heading.para.line_spacing, Some(LineSpacing::Multiple(2.0)));
    let custom = s.doc.styles.get("CustomSpacing").unwrap();
    assert_eq!(custom.para.space_after, Some(24.0));
    assert_eq!(custom.para.line_spacing, None);
}

#[test]
fn plain_text_paste_ends_a_pending_hyperlink_at_a_paragraph_break() {
    let mut s = Session::new(doc4me_doc::Document::from_text("site"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "insert.link", json!({"url": "https://example.org/"}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 2)}));
    // Highlight is a character format that waits at the caret, including the link it is in.
    run(&mut s, "format.highlight", json!({"color": "yellow"}));
    assert!(s.caret_props().link.is_some());
    run(&mut s, "edit.pasteText", json!({"text": "X\nY"}));
    run(&mut s, "text.insert", json!({"text": "Z", "raw": true}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "siX\nYZte");
    assert_eq!(links(&s), [("siX".into(), false), ("te".into(), false)]);
    let p = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    for off in [0, 1] {
        assert_eq!(p.props_of_char(off).highlight, Some(doc4me_doc::props::Highlight::Yellow));
    }
}

#[test]
fn insert_page_break_commands_keep_selected_pictures_and_shapes() {
    use doc4me_doc::para::{OBJ, PAGE_BREAK};

    for (command, breaks) in [("insert.pageBreak", 1), ("insert.blankPage", 2)] {
        for kind in ["picture", "shape"] {
            let mut s = Session::new(doc4me_doc::Document::from_text("One\nTwo"));
            s.sel = crate::Selection::caret(Pos::body(1, 0));
            if kind == "picture" {
                run(&mut s, "insert.picture", json!({"data": crate::cmd::insert::base64_encode(&tiny_png()), "width": 50}));
                s.sel = crate::Selection { anchor: Pos::body(1, 0), focus: Pos::body(1, OBJ.len_utf8()) };
            } else {
                run(&mut s, "insert.shape", json!({"kind": "rectangle"}));
            }
            let before_doc = s.doc.clone();
            let before_sel = s.sel.clone();
            let object = crate::cmd::objects::object_selection(&s).map(|(_, o)| o.clone()).expect("the inserted object is selected");
            let undo_depth = s.undo_depth();

            run(&mut s, command, json!({}));

            let expected = vec!["One".to_string()]
                .into_iter()
                .chain(std::iter::repeat_n(PAGE_BREAK.to_string(), breaks))
                .chain([format!("{OBJ}Two")])
                .collect::<Vec<_>>();
            assert_eq!(paras(&s).into_iter().map(|p| p.0).collect::<Vec<_>>(), expected, "{command}, {kind}");
            assert_eq!(crate::cmd::objects::object_selection(&s).map(|(_, o)| o), Some(&object), "{command} keeps the same {kind} selected");
            assert_eq!(s.undo_depth(), undo_depth + 1, "{command} is one undo step");
            run(&mut s, "edit.undo", json!({}));
            assert_eq!((&s.doc, &s.sel), (&before_doc, &before_sel), "Undo restores the {kind} and neighboring text");
        }
    }
}

#[test]
fn moving_the_caret_away_and_back_drops_the_pending_lowercase_i_restore() {
    let mut s = typed("so i ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I ");
    run(&mut s, "caret.left", json!({}));
    run(&mut s, "caret.right", json!({}));
    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I", "caret move via command clears pronoun restore");

    let mut s = typed("so i ");
    let after = s.sel.clone();
    let start = crate::Selection::caret(Pos { off: 0, ..after.focus.clone() });
    s.set_selection(start);
    s.set_selection(after);
    typ(&mut s, "\u{8}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "So I", "caret move via set_selection clears pronoun restore");
}

#[test]
fn replace_all_refuses_unknown_parameters_before_editing() {
    let original = "cedar Cedar maple";
    let mut fresh = Session::new(doc4me_doc::Document::from_text(original));
    let selection = fresh.sel.clone();
    let undo = fresh.undo_depth();
    let err = fresh.run("edit.replaceAll", &json!({"text": "cedar", "with": "birch", "matchcase": true})).unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(msg) if msg == "unknown parameter `matchcase`"));
    assert_eq!(text(&fresh), original);
    assert_eq!(fresh.sel, selection);
    assert_eq!(fresh.undo_depth(), undo);
    assert!(!fresh.dirty);
    assert!(fresh.find.query.is_empty() && fresh.find.replace.is_empty());

    let default = run(&mut fresh, "edit.replaceAll", json!({"text": "cedar", "with": "birch"}));
    assert_eq!(default["replaced"], 2);
    assert_eq!(text(&fresh), "birch birch maple");

    let mut exact = Session::new(doc4me_doc::Document::from_text(original));
    let case_sensitive = run(&mut exact, "edit.replaceAll", json!({"text": "cedar", "with": "birch", "matchCase": true}));
    assert_eq!(case_sensitive["replaced"], 1);
    assert_eq!(text(&exact), "birch Cedar maple");
}

/// A table style part's formatting reaches every table using the style, saves, and hostile params
/// change nothing.
#[test]
fn table_style_parts_format_every_table_using_the_style() {
    use doc4me_doc::props::{Align, BorderStyle, VAlign};
    use doc4me_doc::table_part::TablePart;
    use doc4me_doc::{Rgb, TextColor};
    let mut s = s();
    let look = json!({"headerRow": true, "bandedRows": true, "firstColumn": true, "totalRow": false});
    run(&mut s, "insert.table", json!({"rows": 4, "cols": 3}));
    run(&mut s, "text.insert", json!({"text": "Head"}));
    run(&mut s, "table.look", look.clone());
    run(&mut s, "table.newStyle", json!({"name": "Parts", "basedOn": "Table Grid"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.table", json!({"rows": 4, "cols": 3}));
    run(&mut s, "text.insert", json!({"text": "Head"}));
    run(&mut s, "table.look", look);
    run(&mut s, "table.style", json!({"style": "Parts"}));
    let tables: Vec<_> = s.doc.body.iter().filter_map(|b| b.as_table()).collect();
    assert_eq!(tables.len(), 2);
    assert!(tables.iter().all(|t| t.props.style.as_deref() == Some("Parts")));

    run(
        &mut s,
        "table.modifyStyle",
        json!({"style": "Parts",
            "firstRow": {"bold": true, "underline": true, "color": "FFFFFF", "font": "Liberation Serif", "cellAlign": "bottomCenter",
                "borders": [{"edges": "none"}, {"edges": "bottom", "style": "double", "width": 1.5, "color": "FF0000"}]},
            "band2Horz": {"fill": "DDEEFF"},
            "nwCell": {"fill": "112233"},
            "parts": [{"part": "lastCol", "italic": true}]}),
    );
    run(&mut s, "table.modifyStyle", json!({"style": "Parts", "part": "band1Horz", "fill": "AABBCC", "vAlign": "center"}));
    let st = s.doc.styles.get("Parts").unwrap().clone();
    let head = st.table_part(TablePart::FirstRow);
    assert_eq!((head.chr.bold, head.align, head.v_align), (Some(true), Some(Align::Center), Some(VAlign::Bottom)));
    let b = head.borders.unwrap();
    assert_eq!(b.bottom.map(|x| (x.style, x.width, x.color)), Some((BorderStyle::Double, 1.5, Some(Rgb(0xFF, 0, 0)))));
    assert_eq!(b.top.map(|x| x.style), Some(BorderStyle::None), "`none` clears the other edges");
    assert_eq!(st.table_part(TablePart::LastCol).chr.italic, Some(true));
    assert_eq!(st.table_part(TablePart::Band1Horz).v_align, Some(VAlign::Center));

    let fills = |s: &mut Session, c: Rgb| {
        s.layout().pages[0].items.iter().filter(|i| matches!(i, crate::layout::Placed::Fill { color, .. } if *color == c)).count()
    };
    // Per table: the top-left corner cell; odd bands are rows 1 and 3, the even band row 2.
    assert_eq!(fills(&mut s, Rgb(0x11, 0x22, 0x33)), 2, "top left cells");
    assert_eq!(fills(&mut s, Rgb(0xAA, 0xBB, 0xCC)), 12, "odd banded rows");
    assert_eq!(fills(&mut s, Rgb(0xDD, 0xEE, 0xFF)), 6, "even banded rows");
    let rules = s
        .layout()
        .pages[0]
        .items
        .iter()
        .filter(|i| matches!(i, crate::layout::Placed::Rule { border, .. } if border.style == BorderStyle::Double && border.color == Some(Rgb(0xFF, 0, 0))))
        .count();
    assert!(rules >= 6, "the header rows' bottom edges in both tables: {rules}");
    // The header text: bold, white, underlined and centred, in both tables.
    let heads: Vec<_> = s.layout().pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            crate::layout::Placed::Lines { para, .. } if para.text_len == 4 => Some((para.rp.align, para.styles[0].rc.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(heads.len(), 2, "{heads:?}");
    for (align, rc) in heads {
        assert_eq!(align, Align::Center);
        assert!(rc.bold && rc.underline != doc4me_doc::props::Underline::None, "{rc:?}");
        assert_eq!(rc.color, TextColor::Rgb(Rgb::WHITE));
    }
    // It saves: the parts come back.
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    let got = back.styles.get("Parts").unwrap();
    for part in TablePart::ALL {
        assert_eq!(got.table_part(part), st.table_part(part), "{}", part.ooxml());
    }

    // Hostile params fail cleanly and change nothing.
    for bad in [
        json!({"style": "Parts", "part": 5}),
        json!({"style": "Parts", "part": "diagonal"}),
        json!({"style": "Parts", "parts": "x"}),
        json!({"style": "Parts", "parts": [{"fill": "FF0000"}]}),
        json!({"style": "Parts", "firstRow": {"borders": {"edges": "diagonal"}}}),
        json!({"style": "Parts", "firstRow": {"borders": {"style": "zigzag"}}}),
        json!({"style": "Parts", "firstRow": {"borders": [1, 2]}}),
        json!({"style": "Parts", "firstRow": {"cellAlign": 3}}),
        json!({"style": "Parts", "firstRow": {"cellAlign": "middleish"}}),
        json!({"style": "Parts", "firstRow": {"align": "up"}}),
        json!({"style": "Parts", "firstRow": {"underline": "zigzag"}}),
        json!({"style": "Parts", "firstRow": "bold"}),
        // Part fields without `part`.
        json!({"style": "Parts", "fill": "FF0000"}),
        json!({"style": "Parts", "bold": true}),
        json!({"style": "Parts", "borders": false}),
        json!({"style": "Parts", "firstRow": {"font": 5}}),
    ] {
        assert!(s.run("table.modifyStyle", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.doc.styles.get("Parts"), Some(&st));
    // Huge and odd numbers are clamped.
    run(&mut s, "table.modifyStyle", json!({"style": "Parts", "firstRow": {"size": 1e30, "borders": {"edges": "top", "width": -5}}}));
    let head = s.doc.styles.get("Parts").unwrap().table_part(TablePart::FirstRow);
    assert_eq!((head.chr.size, head.borders.and_then(|b| b.top).map(|b| b.width)), (Some(1638.0), Some(0.25)));
    // A null or empty font makes the part's font inherited again.
    assert_eq!(head.chr.font.as_deref(), Some("Liberation Serif"));
    run(&mut s, "table.modifyStyle", json!({"style": "Parts", "firstRow": {"font": null}}));
    assert_eq!(s.doc.styles.get("Parts").unwrap().table_part(TablePart::FirstRow).chr.font, None);
    run(&mut s, "table.modifyStyle", json!({"style": "Parts", "part": "lastCol", "font": "Liberation Mono"}));
    run(&mut s, "table.modifyStyle", json!({"style": "Parts", "part": "lastCol", "font": " "}));
    assert_eq!(s.doc.styles.get("Parts").unwrap().table_part(TablePart::LastCol).chr.font, None);
}

/// A copied footnote or endnote reference pastes with a note of its own, whose text starts with
/// the copy's own mark.
#[test]
fn a_copied_note_reference_pastes_with_a_note_of_its_own() {
    for command in ["references.footnote", "references.endnote"] {
        for paste in ["edit.paste", "edit.pasteMerge"] {
            let mut s = Session::new(Document::from_text("Source \nTarget"));
            s.set_selection(Selection::caret(Pos::body(0, 7)));
            run(&mut s, command, json!({"text": "Note"}));
            run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 7 + OBJ.len_utf8())}));
            run(&mut s, "edit.copy", json!({}));
            run(&mut s, "caret.docEnd", json!({}));
            run(&mut s, paste, json!({}));
            let notes: Vec<(u32, String, Vec<u32>)> = s
                .doc
                .parts
                .iter()
                .filter(|(_, p)| matches!(p.kind, PartKind::Footnote | PartKind::Endnote))
                .map(|(id, p)| {
                    let paras: Vec<_> = p.blocks.iter().filter_map(|b| b.as_para()).collect();
                    let marks = paras.iter().flat_map(|p| &p.objects).filter_map(|o| match o {
                        InlineObject::NoteRef { id, .. } => Some(*id),
                        _ => None,
                    });
                    (*id, paras.iter().map(|p| p.plain_text()).collect::<String>(), marks.collect())
                })
                .collect();
            assert_eq!(notes.len(), 2, "{command}, {paste}: {notes:?}");
            assert!(notes.iter().all(|(id, text, marks)| text.trim() == notes[0].1.trim() && *marks == [*id]), "{command}, {paste}: {notes:?}");
            let refs: Vec<u32> = s
                .doc
                .body
                .iter()
                .filter_map(|b| b.as_para())
                .flat_map(|p| &p.objects)
                .filter_map(|o| match o {
                    InlineObject::NoteRef { id, .. } => Some(*id),
                    _ => None,
                })
                .collect();
            assert_eq!(refs, notes.iter().map(|n| n.0).collect::<Vec<_>>(), "{command}, {paste}");
        }
    }
}

/// A frame's new geometry keeps its anchor lock unless that is given too.
#[test]
fn para_set_frame_geometry_keeps_anchor_lock_unless_replaced() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Framed text"}));
    let paragraph = s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    paragraph.props.frame = Some(FrameProps { anchor_lock: true, ..Default::default() });
    let frame = |s: &Session| s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.props.frame).unwrap();
    run(&mut s, "para.set", json!({"props": {"frame": {"x": 36.0, "y": 72.0, "w": 108.0}}}));
    let f = frame(&s);
    assert_eq!((f.x, f.y, f.w, f.anchor_lock), (36.0, 72.0, Some(108.0), true));
    run(&mut s, "para.set", json!({"props": {"frame": {"x": 54.0, "anchorLock": false}}}));
    assert!(!frame(&s).anchor_lock);
}

/// A caption's label comes from its structure, so letter and roman numbering, which have no digit,
/// still name it, as do several words and Thai ones.
#[test]
fn caption_labels_do_not_need_a_digit() {
    let mut s = Session::new(Document::from_text("Rock\nGem\nSand\nKiln\nSee "));
    for (text, label, format) in
        [("Rock", "Plate", "ALPHABETIC"), ("Gem", "Photo Plate", "ROMAN"), ("Sand", "Chart", "ARABIC"), ("Kiln", "แผนภูมิที่", "ARABIC")]
    {
        run(&mut s, "select.text", json!({"text": text}));
        run(&mut s, "references.caption", json!({"label": label, "text": text, "format": format}));
    }
    assert_eq!(caption_labels(&s), ["Plate", "Photo Plate", "Chart", "แผนภูมิที่"]);
    let targets = |s: &mut Session, to: &str| run(s, "insert.crossReference", json!({"to": to})).as_array().map_or(0, Vec::len);
    for to in ["label:Plate", "label:Photo Plate", "label:Chart", "label:แผนภูมิที่"] {
        assert_eq!(targets(&mut s, to), 1, "{to}");
    }
    assert_eq!((targets(&mut s, "label:Pla"), targets(&mut s, "label:")), (0, 0), "the whole label");
    // Captions typed by hand, Thai digits included.
    let mut hand = Paragraph::with_text("รูปที่ ๑ เตาเผา", CharProps::default());
    hand.props.style = Some("Caption".into());
    s.doc.insert_block(StoryRef::Body, &Path::top(0), Block::Para(hand)).unwrap();
    assert!(caption_labels(&s).contains(&"รูปที่".to_string()), "{:?}", caption_labels(&s));
}

/// A caption may start with its chapter number and carry its label between that and its own
/// number; failing any text, the number's identifier names it.
#[test]
fn caption_label_after_a_chapter_number_field() {
    let field =
        |instr: &str| InlineObject::Field { instr: instr.into(), result: String::new(), locked: false, dirty: false, code: false, form: None };
    let plain = CharProps::default();
    let caption = |parts: &[(&str, bool)]| {
        let mut p = Paragraph::new().styled("Caption");
        for (text, is_field) in parts {
            let at = p.len();
            if *is_field {
                p.insert_object(at, field(text), &plain).unwrap();
            } else {
                p.insert_text(at, text, &plain).unwrap();
            }
        }
        Block::Para(p)
    };
    let mut s = Session::new(Document::from_text("Rock"));
    for b in [
        caption(&[("STYLEREF 1 \\s", true), (" Specimen ", false), ("SEQ Figure \\* ARABIC", true), (": A rock", false)]),
        caption(&[("STYLEREF 1 \\s", true), ("-", false), ("SEQ Photo_Plate", true)]),
    ] {
        s.doc.insert_block(StoryRef::Body, &Path::top(1), b).unwrap();
    }
    assert_eq!(caption_labels(&s), ["Photo Plate", "Specimen"]);
}

/// A table without an indent of its own takes its style's, on the page and in the dialogs.
#[test]
fn a_table_takes_its_styles_indent() {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "table.newStyle", json!({"name": "Inset"}));
    let left = |s: &mut Session| {
        {
            s.layout().pages[0].items.iter().find_map(|i| match i {
                doc4me_layout::Placed::Cell { rect, .. } => Some(rect.x),
                _ => None,
            })
        }
        .unwrap()
    };
    let before = left(&mut s);
    Arc::make_mut(&mut s.doc.styles).get_mut("Inset").unwrap().table.get_or_insert_default().indent = Some(36.0);
    s.touch();
    assert!((left(&mut s) - before - 36.0).abs() < 0.1);
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    assert_eq!(back.styles.get("Inset").and_then(|st| st.table.as_ref()?.indent), Some(36.0));
    let mut back = Session::new(back);
    assert!((left(&mut back) - before - 36.0).abs() < 0.1);
    // Its own indent, 0 included, wins.
    run(&mut s, "table.properties", json!({"indent": 0.0}));
    assert!((left(&mut s) - before).abs() < 0.1);
}

/// Heading 1 in a list of its own and Heading 2 giving a level alone, both styles in use.
fn level_only_heading() -> Session {
    let mut s = Session::new(Document::from_text("one\ntwo"));
    run(&mut s, "select.all", json!({}));
    let sheet = Arc::make_mut(&mut s.doc.styles);
    sheet.get_mut("Heading1").unwrap().para.numbering = Some(NumRef { num: 1, level: 0 });
    let h2 = sheet.get_mut("Heading2").unwrap();
    h2.based_on = Some("Heading1".into());
    h2.para.numbering = Some(NumRef { num: 1, level: 1 });
    h2.numbering_from_base = true;
    s
}

/// Changing a base style's list with `list.define` or `styles.modify` changes it at once for the
/// styles that take their list from it, as saving and opening the file again would.
#[test]
fn changing_base_style_list_recomputes_inheriting_styles() {
    let mut s = level_only_heading();
    let defined = run(&mut s, "list.define", json!({"levels": [{"format": "decimal", "text": "%1.", "style": "Heading1"}]}));
    let new_num = defined["num"].as_u64().unwrap() as u32;
    let h2 = |s: &Session| s.doc.styles.get("Heading2").map(|h| (h.numbering_from_base, h.para.numbering)).unwrap();
    assert_eq!(h2(&s), (true, Some(NumRef { num: new_num, level: 1 })));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "para": {"numbering": {"num": new_num + 1, "level": 0}}}));
    assert_eq!(h2(&s), (true, Some(NumRef { num: new_num + 1, level: 1 })));
    // Rejecting a tracked change of the base's list takes the followers back with it, and they
    // have no change of their own.
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading1", "para": {"numbering": {"num": 1, "level": 0}}}));
    assert_eq!(h2(&s), (true, Some(NumRef { num: 1, level: 1 })));
    assert!(s.doc.styles.get("Heading1").unwrap().para_change.is_some());
    assert!(s.doc.styles.get("Heading2").unwrap().para_change.is_none());
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(h2(&s), (true, Some(NumRef { num: new_num + 1, level: 1 })));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    // Based on a style without a list, it has none.
    run(&mut s, "styles.modify", json!({"style": "Heading2", "basedOn": "Normal"}));
    assert_eq!(h2(&s).1, None);
}

/// A list given to a style itself is its own from then on; rejecting that gives the base's back.
#[test]
fn setting_style_numbering_clears_numbering_from_base() {
    let own = |s: &Session| !s.doc.styles.get("Heading2").unwrap().numbering_from_base;
    let mut s = level_only_heading();
    run(&mut s, "styles.modify", json!({"style": "Heading2", "para": {"numbering": {"num": 2, "level": 1}}}));
    assert!(own(&s));
    let mut s = level_only_heading();
    run(&mut s, "list.define", json!({"levels": [{"format": "decimal", "text": "%1.", "style": "Heading2"}]}));
    assert!(own(&s));
    let mut s = level_only_heading();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "styles.modify", json!({"style": "Heading2", "para": {"numbering": {"num": 2, "level": 1}}}));
    assert!(own(&s) && s.doc.styles.get("Heading2").unwrap().old_numbering_from_base);
    // Both sides of the change are saved as they are: the old one as a level alone.
    let bytes = doc4me_docx::write(&s.doc).unwrap();
    let back = doc4me_docx::read(&bytes).unwrap();
    let h2 = back.styles.get("Heading2").unwrap();
    assert_eq!((h2.numbering_from_base, h2.old_numbering_from_base), (false, true));
    assert_eq!(h2.para_change.as_ref().and_then(|c| c.old.numbering), Some(NumRef { num: 1, level: 1 }));
    run(&mut s, "review.rejectAll", json!({}));
    assert!(!own(&s));
    assert_eq!(s.doc.styles.get("Heading2").unwrap().para.numbering, Some(NumRef { num: 1, level: 1 }));
}
