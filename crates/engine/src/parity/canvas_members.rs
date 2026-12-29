//! Drawing canvas members and the text box in one, table handles, picture corrections and crops,
//! radio groups on the clipboard, inserted text's direction and other commands that behave as
//! WordCraft's.

use std::sync::Arc;

use doc4me_doc::para::*;
use doc4me_doc::props::*;
use doc4me_doc::*;
use doc4me_geom::Rect;
use doc4me_layout::Placed;
use serde_json::{Value, json};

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
            '\u{8}' => drop(run(s, "text.backspace", json!({}))),
            '\t' => drop(run(s, "text.tab", json!({}))),
            c => drop(run(s, "text.insert", json!({"text": c.to_string()}))),
        }
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        if x > 2 && x < w - 3 && y > 2 && y < h - 3 { image::Rgba([200, 30, 30, 255]) } else { image::Rgba([255, 255, 255, 255]) }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn obj_size(o: &InlineObject) -> (f32, f32) {
    o.frame().map(|(w, h, _)| (w, h)).unwrap_or_default()
}

fn fields(s: &Session) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for o in &s.doc.para(StoryRef::Body, &path).unwrap().objects {
            if let InlineObject::Field { instr, result, .. } = o {
                out.push((instr.clone(), result.clone()));
            }
        }
    }
    out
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

fn session(text: &str, rtl: bool) -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "document.setText", json!({"text": text}));
    if rtl {
        run(&mut s, "select.all", json!({}));
        run(&mut s, "para.rtl", json!({}));
        run(&mut s, "caret.docStart", json!({}));
    }
    s
}

fn bold_at(s: &Session, block: usize, off: usize) -> bool {
    s.doc.para_at(&Pos::body(block as _, off)).and_then(|p| p.props_of_char(off).bold).unwrap_or(false)
}

fn with_bold(text: &str, from: usize, to: usize, caret: usize) -> Session {
    let mut s = Session::new(Document::from_text(text));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": from}, "focus": {"block": 0, "off": to}}));
    run(&mut s, "format.bold", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": caret}}));
    s
}

fn cell_rect(s: &mut Session, row: usize, cell: usize) -> Rect {
    s.layout().pages[0]
        .items
        .iter()
        .find_map(|it| match it {
            Placed::Cell { rect, row: r, cell: c, .. } if *r == row && *c == cell => Some(*rect),
            _ => None,
        })
        .unwrap()
}

fn first_table(s: &Session) -> Table {
    s.doc.body.iter().find_map(|b| b.as_table()).cloned().unwrap()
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

fn table33() -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 3}));
    s
}

fn select_one_cell(s: &mut Session, how: &str, r: usize, c: usize) {
    let b = cell_rect(s, r, c);
    let y = b.y + b.h / 2.0;
    match how {
        "arrow" => drop(s.run("table.selectAt", &json!({"page": 0, "x": b.x + 4.5, "y": y})).unwrap()),
        "triple" => {
            s.run("caret.set", &json!({"page": 0, "x": b.x + b.w / 2.0, "y": y})).unwrap();
            s.run("select.paragraph", &json!({"cell": true})).unwrap();
        }
        _ => {
            s.run("caret.set", &json!({"page": 0, "x": b.x + b.w / 2.0, "y": y})).unwrap();
            s.run("table.selectCell", &json!({})).unwrap();
        }
    }
}

fn equations(s: &Session) -> Vec<String> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.objects.iter())
        .filter_map(|o| if let InlineObject::Equation { linear, .. } = o { Some(linear.clone()) } else { None })
        .collect()
}

/// A DOCX package with `body` and the paragraph `styles` after a default Normal style.
fn docx_with_styles(body: &str, styles: &str) -> Vec<u8> {
    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
    const TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut zip = zipw::Writer::new();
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
        zip.add(name, value.as_bytes(), 0).unwrap();
    }
    zip.finish().unwrap()
}

fn odt_radio_fixture_with_prefix(prefix: &str) -> Vec<u8> {
    let mut forms = String::new();
    let mut anchors = String::new();
    for (form, choices) in [("A", [("North", true, false), ("South", false, true)]), ("B", [("East", true, true), ("West", false, false)])] {
        forms.push_str(&format!(r#"<form:form form:name="{form}">"#));
        for (label, default, current) in choices {
            let label = format!("{prefix}{label}");
            forms.push_str(&format!(
                r#"<form:radio form:id="{label}" form:name="Direction" form:label="{label}" form:selected="{default}" form:current-selected="{current}"/>"#
            ));
            anchors.push_str(&format!(r#"<text:p><draw:control text:anchor-type="as-char" draw:control="{label}"/></text:p>"#));
        }
        if form == "A" {
            forms.push_str(r#"<form:checkbox form:id="ordinary" form:name="ordinary" form:label="Ordinary" form:current-state="checked"/>"#);
            anchors.push_str(r#"<text:p><draw:control text:anchor-type="as-char" draw:control="ordinary"/></text:p>"#);
        }
        forms.push_str("</form:form>");
    }
    let content = format!(
        r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:form="urn:oasis:names:tc:opendocument:xmlns:form:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
            office:version="1.3"><office:body><office:text><office:forms>{forms}</office:forms>{anchors}</office:text></office:body></office:document-content>"#,
    );
    let mut zip = zipw::Writer::new();
    zip.add("mimetype", b"application/vnd.oasis.opendocument.text", 0).unwrap();
    zip.add("content.xml", content.as_bytes(), 0).unwrap();
    zip.finish().unwrap()
}

fn clipboard_radio(doc: &doc4me_doc::Document, label: &str) -> (u32, bool, bool) {
    let range = doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.title == label).unwrap();
    let radio = range.control.radio_state().unwrap();
    assert_eq!(radio.group, "Direction");
    let checked = matches!(range.control.kind, doc4me_doc::ControlKind::CheckBox { checked: true, .. });
    (radio.form, radio.default_selected, checked)
}

/// The runs of the first paragraph in a saved DOCX: (has `w:rtl`, text).
fn saved_runs(s: &Session) -> Vec<(bool, String)> {
    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let xml = unzip(&bytes, "word/document.xml");
    let para = xml.split("<w:body>").nth(1).unwrap().split("</w:p>").next().unwrap().to_string();
    para.split("<w:r>")
        .skip(1)
        .map(|r| {
            let r = r.split("</w:r>").next().unwrap();
            let text: String = r.split("<w:t xml:space=\"preserve\">").skip(1).filter_map(|t| t.split("</w:t>").next()).collect();
            (r.contains("<w:rtl/>"), text)
        })
        .collect()
}

fn unzip(b: &[u8], n: &str) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b.to_vec())).unwrap();
    let mut o = String::new();
    z.by_name(n).unwrap().read_to_string(&mut o).unwrap();
    o
}

fn sel_or_box(s: &Session) -> Option<(Pos, InlineObject)> {
    selected(s).or_else(|| {
        let (pos, _) = crate::cmd::objects::text_box_target(s)?;
        let o = s.doc.para_at(&pos)?.object_at(pos.off)?.clone();
        Some((pos, o))
    })
}

/// #5428 review: a page can hold several continuous sections; a picture goes by the section of the
/// position, not of the page's first one (two columns, then a continuous single-column section).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_picture_after_a_continuous_break_fits_its_own_section() {
    let sect = |cols: &str, kind: &str| format!(r#"<w:sectPr>{kind}<w:pgSz w:w="11906" w:h="16838"/><w:cols {cols} w:space="708"/></w:sectPr>"#);
    let body = [
        "<w:p><w:r><w:t>one</w:t></w:r></w:p>".to_string(),
        format!("<w:p><w:pPr>{}</w:pPr></w:p>", sect(r#"w:num="2""#, "")),
        "<w:p><w:r><w:t>two</w:t></w:r></w:p>".to_string(),
        sect("", r#"<w:type w:val="continuous"/>"#),
    ]
    .concat();
    let mut s = Session::new(doc4me_docx::read(&docx_with_styles(&body, "")).unwrap());
    let last = s.doc.body.len() - 1;
    s.sel = crate::Selection::caret(Pos::body(last, 0));
    let room = crate::cmd::insert::room_at_caret(&mut s);
    let column = s.doc.sections()[0].1.column_boxes()[0].1;
    assert!(room > column + 50.0, "{room} is the single column's width, not the earlier two columns' ({column})");
}

/// #3618: a text box story sits two JSON levels below the body, and its deepest cell still reads
/// back from a `.json` save with the richest content measured pasted in: a gradient shape, and
/// gradient text effects changed with Track Changes on (the change keeps the old effects too).
#[test]
fn the_deepest_cell_of_a_text_box_reads_back_with_rich_content() {
    use doc4me_doc::table::MAX_TABLE_DEPTH;
    let mut s = s();
    run(&mut s, "insert.shape", json!({"kind": "rectangle"}));
    run(&mut s, "shape.fill", json!({"gradient": {"stops": [{"pos": 0, "color": "FF0000"}, {"pos": 100, "color": "0000FF"}]}}));
    run(&mut s, "select.collapse", json!({"end": true}));
    run(&mut s, "text.insert", json!({"text": "word"}));
    run(&mut s, "select.text", json!({"text": "word"}));
    run(&mut s, "format.textEffects", json!({"fill": {"gradient": ["FF0000", "0000FF"]}, "shadow": {"color": "FF0000"}}));
    run(&mut s, "review.trackChanges", json!({"on": true}));
    run(&mut s, "format.textEffects", json!({"fill": {"gradient": ["00FF00", "0000FF"]}, "glow": {"color": "00FF00"}}));
    run(&mut s, "review.trackChanges", json!({"on": false}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "select.collapse", json!({"end": true}));
    run(&mut s, "insert.textBox", json!({"text": "in box"}));
    for _ in 0..MAX_TABLE_DEPTH {
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    }
    assert_ne!(s.sel.focus.story, StoryRef::Body);
    assert_eq!(s.sel.focus.path.depth(), MAX_TABLE_DEPTH);
    run(&mut s, "edit.paste", json!({}));
    // Commands don't reach this deep (the paragraph walk stops at 16), so check the paste did.
    let para = s.doc.block(s.sel.focus.story, &s.sel.focus.path).and_then(|b| b.as_para()).unwrap();
    let gradient = |f: &Option<Rgb>| f.is_some();
    assert!(para.objects.iter().any(|o| matches!(o, doc4me_doc::InlineObject::Shape { fill, .. } if gradient(fill))), "{para:?}");
    assert!(
        para.runs.iter().any(|r| r.props.text_effects.is_some() && r.props.fmt_change.as_ref().is_some_and(|c| c.old.text_effects.is_some())),
        "{para:?}"
    );
    let saved = crate::io::save_bytes("deep.json", &s.doc).unwrap();
    assert_eq!(crate::io::open_bytes("deep.json", &saved).map(|d| d == s.doc), Ok(true));
}

/// Issue #5896 P2: typing inside a canvas text box routes Fill, Outline, Effects, Size, and
/// Rotation to that text box member (leaving the canvas and siblings untouched), keeps
/// canvas-owned placement commands disabled, and keeps commands disabled inside a regular group.
#[test]
fn typing_in_canvas_text_box_formats_member_not_canvas() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.canvas", &json!({"width": 400, "height": 300, "fill": "FFF2CC", "outline": "1F4E79"})).unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 40})).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    let tb_res = s.run("insert.textBox", &json!({"text": "Canvas note"})).unwrap();
    let tb_id = tb_res["story"].as_u64().unwrap() as u32;
    assert_eq!(s.sel.focus.story, StoryRef::Part(tb_id));
    assert!(selected(&s).is_none());
    assert!(crate::cmd::canvas::selected_member(&s).is_none());

    s.run("shape.fill", &json!({"color": "FF0000"})).unwrap();
    s.run("shape.outline", &json!({"color": null})).unwrap();
    let canvas_mid = all_objects(&s).into_iter().next().unwrap().1;
    let InlineObject::Group { children: mid_children, .. } = &canvas_mid else { panic!("{canvas_mid:?}") };
    assert!(matches!(&mid_children[1].obj, InlineObject::Shape { stroke: None, .. }));
    assert_eq!(canvas_mid.canvas_style().and_then(|st| st.stroke), Rgb::parse("1F4E79"));

    s.run("shape.outline", &json!({"color": "00AA00", "width": 2.0, "dash": "dash", "cap": "rnd"})).unwrap();
    s.run("shape.effects", &json!({"shadow": "offsetBottomRight"})).unwrap();
    s.run("picture.size", &json!({"width": 180.0, "height": 90.0, "lockAspect": false})).unwrap();
    s.run("arrange.rotation", &json!({"degrees": 15.0})).unwrap();

    let canvas = all_objects(&s).into_iter().next().unwrap().1;
    let InlineObject::Group { w: cw, h: ch, float: cf, children, canvas: Some(style), .. } = &canvas else {
        panic!("expected canvas: {canvas:?}");
    };
    assert_eq!((*cw, *ch, cf.spin().deg), (400.0, 300.0, 0.0));
    assert_eq!(style.fill, Rgb::parse("FFF2CC"));
    assert_eq!(style.stroke, Rgb::parse("1F4E79"));
    assert_eq!(style.stroke_width, 0.75);

    assert_eq!(obj_size(&children[0].obj), (100.0, 40.0), "sibling shape size untouched");
    let InlineObject::Shape { effects: sib_fx, .. } = &children[0].obj else { panic!() };
    assert!(sib_fx.shadow.is_none(), "sibling shape effects untouched");

    let InlineObject::Shape { w, h, fill, stroke, stroke_width, float, effects, extra, story, .. } = &children[1].obj else {
        panic!("expected text box member");
    };
    assert_eq!(*story, Some(tb_id));
    assert_eq!((*w, *h), (180.0, 90.0));
    assert_eq!(*fill, Rgb::parse("FF0000"));
    assert_eq!(*stroke, Rgb::parse("00AA00"));
    assert_eq!(*stroke_width, 2.0);
    assert_eq!(extra.dash, doc4me_doc::connector::LineDash::Dash);
    assert_eq!(extra.cap, doc4me_doc::connector::LineCap::Round);
    assert!(effects.shadow.is_some());
    assert_eq!(float.spin().deg, 15.0);

    for (cmd, params) in [
        ("arrange.wrap", json!({"wrap": "square"})),
        ("arrange.align", json!({"value": "center"})),
        ("arrange.position", json!({"preset": "middleCenter"})),
        ("arrange.moveWithText", json!({"value": true})),
        ("arrange.copyTo", json!({"x": 50.0, "y": 50.0})),
    ] {
        assert!(matches!(s.run(cmd, &params), Err(CmdError::Disabled(_))), "{cmd} stays disabled for canvas member");
    }

    // Regular group: typing inside a grouped text box leaves shape commands disabled without modifying the group.
    let mut g = Session::new(doc4me_doc::Document::new());
    g.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
    g.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    g.sel = Selection::caret(g.doc.end_of(StoryRef::Body));
    let grouped_tb_id = g.run("insert.textBox", &json!({"text": "Grouped note"})).unwrap()["story"].as_u64().unwrap() as u32;
    g.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    g.run("select.objects", &json!({"index": 0})).unwrap();
    g.run("select.addObject", &json!({"index": 1})).unwrap();
    g.run("arrange.group", &json!({})).unwrap();
    g.sel = Selection::caret(g.doc.end_of(StoryRef::Part(grouped_tb_id)));
    let before_group = all_objects(&g).into_iter().next().unwrap().1;
    for (cmd, params) in [
        ("shape.fill", json!({"color": "FF0000"})),
        ("shape.outline", json!({"color": null})),
        ("shape.effects", json!({"shadow": "offsetBottomRight"})),
        ("picture.size", json!({"width": 180.0, "lockAspect": false})),
        ("arrange.rotation", json!({"degrees": 15.0})),
    ] {
        assert!(matches!(g.run(cmd, &params), Err(CmdError::Disabled(_))), "{cmd} disabled inside regular group");
    }
    assert_eq!(all_objects(&g).into_iter().next().unwrap().1, before_group);
}

/// Issue #5896: shape.outline can remove the frame (color: null), change width without
/// erasing stroke color, set dash and cap, and acts on a text box while typing inside it.
#[test]
fn shape_outline_and_fill_on_text_box() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.textBox", &json!({"text": "A text box with a frame"})).unwrap();
    // While typing inside the text box:
    // 1. shape.outline with {"color": null} removes the frame (stroke is None).
    s.run("shape.outline", &json!({"color": null})).unwrap();
    let (pos, _id) = crate::cmd::objects::text_box_target(&s).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let InlineObject::Shape { stroke, .. } = o else { panic!("{o:?}") };
    assert_eq!(*stroke, None, "frame removed");

    // 2. shape.outline can restore the frame with color, width, dash and cap:
    s.run("shape.outline", &json!({"color": "156082", "width": 1.5, "dash": "dash", "cap": "rnd"})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let InlineObject::Shape { stroke, stroke_width, extra, .. } = o else { panic!("{o:?}") };
    assert_eq!(*stroke, Some(Rgb(0x15, 0x60, 0x82)));
    assert_eq!(*stroke_width, 1.5);
    assert_eq!(extra.dash, doc4me_doc::connector::LineDash::Dash);
    assert_eq!(extra.cap, doc4me_doc::connector::LineCap::Round);

    // 3. Changing only the width preserves the stroke color:
    s.run("shape.outline", &json!({"width": 3.0})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let InlineObject::Shape { stroke, stroke_width, .. } = o else { panic!("{o:?}") };
    assert_eq!(*stroke, Some(Rgb(0x15, 0x60, 0x82)), "color kept when width changed");
    assert_eq!(*stroke_width, 3.0);

    // 4. Malformed non-null colors are rejected before mutation:
    assert!(matches!(s.run("shape.outline", &json!({"color": 123})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("shape.outline", &json!({"color": "not-a-hex"})), Err(CmdError::Params(_))));
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let InlineObject::Shape { stroke, .. } = o else { panic!("{o:?}") };
    assert_eq!(*stroke, Some(Rgb(0x15, 0x60, 0x82)), "color preserved on error");

    // 5. Unlocked size edits preserve the other dimension:
    s.run("picture.size", &json!({"width": 100.0, "height": 80.0, "lockAspect": false})).unwrap();
    s.run("picture.size", &json!({"width": 250.0, "lockAspect": false})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let (w, h) = obj_size(o);
    assert_eq!((w, h), (250.0, 80.0), "height preserved on width edit");

    s.run("picture.size", &json!({"height": 150.0, "lockAspect": false})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let (w, h) = obj_size(o);
    assert_eq!((w, h), (250.0, 150.0), "width preserved on height edit");

    // 6. shape.effects targets the active text box when typing inside it:
    s.run("shape.effects", &json!({"shadow": "offsetBottomRight"})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let InlineObject::Shape { effects, .. } = o else { panic!("{o:?}") };
    assert!(effects.shadow.is_some(), "shadow applied to text box");

    // 7. arrange.bounds targets the active text box when typing inside it:
    let caret_sel = s.sel.clone();
    s.run("arrange.bounds", &json!({"width": 300.0, "height": 180.0})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let (w, h) = obj_size(o);
    assert_eq!((w, h), (300.0, 180.0), "bounds applied to active text box");

    // Restore typing caret inside text box so selected(&s) is None:
    s.sel = caret_sel.clone();
    assert!(selected(&s).is_none(), "caret is inside text box, no outer object selected");

    // arrange.moveWithText targets the active text box once it is floating:
    assert!(s.run("arrange.moveWithText", &json!({"value": true})).is_err(), "inline text box cannot move with text");
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.sel = caret_sel;
    assert!(selected(&s).is_none(), "caret restored inside text box");
    s.run("arrange.moveWithText", &json!({"value": false})).unwrap();
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let (_, _, float) = o.frame().unwrap();
    assert_eq!(float.v_rel, doc4me_doc::para::Anchor::Page, "moveWithText targets active floating text box");

    // 8. When a picture is selected, shape.fill, shape.effects, and shape.outline do not target the text box:
    let data = crate::cmd::insert::base64_encode(&png(10, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    assert!(matches!(s.run("shape.fill", &json!({"color": "FF0000"})), Err(CmdError::Disabled(_))));
    assert!(matches!(s.run("shape.effects", &json!({"shadow": "none"})), Err(CmdError::Disabled(_))));
    assert!(matches!(s.run("shape.outline", &json!({"color": "FF0000"})), Err(CmdError::Disabled(_))));
}

/// A picture opened with brightness, contrast and transparency from its file (`fx`, #1711,
/// #1766): Transparency and Corrections are absolute and replace the file's values instead of
/// stacking on them; Color leaves the file's brightness and contrast alone except Washout
/// (itself stored as brightness and contrast); Reset Picture discards every correction, the
/// file's included, as in Word.
#[test]
fn picture_edits_replace_the_file_corrections() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    let imported = doc4me_doc::picfx::PicFx::new(80_000, -80_000, 50_000);
    let set_fx = |s: &mut Session, v: doc4me_doc::picfx::PicFx| {
        with_obj(s, |o| {
            if let InlineObject::Image { float, .. } = o {
                float.pic_fx = v;
            }
        })
        .unwrap()
    };
    set_fx(&mut s, imported);
    let state = |s: &Session| {
        let (_, o) = selected(s).unwrap();
        let InlineObject::Image { media, float, .. } = o else { panic!("a picture") };
        let fx = float.pic_fx;
        let bytes = s.doc.media.get(&media).cloned().unwrap();
        (media, fx, image::load_from_memory(&bytes).unwrap().to_rgba8().pixels().map(|p| p.0).collect::<Vec<_>>())
    };
    let (orig_media, _, orig) = state(&s);
    // Transparency 50%: 50% (not 75%), the file's transparency dropped, its lum kept.
    s.run("picture.transparency", &json!({"percent": 50})).unwrap();
    let (_, fx, px) = state(&s);
    assert_eq!(fx, doc4me_doc::picfx::PicFx::new(80_000, -80_000, 0));
    assert!(px.iter().all(|p| p[3] == 127));
    // 0%: opaque, no `a:alphaModFix` left to write.
    s.run("picture.transparency", &json!({"percent": 0})).unwrap();
    let (_, fx, px) = state(&s);
    assert_eq!((fx.transparency, px), (0, orig.clone()));
    // Color other than Washout keeps the file's lum; Washout replaces it.
    s.run("picture.color", &json!({"mode": "grayscale"})).unwrap();
    assert_eq!(state(&s).1, doc4me_doc::picfx::PicFx::new(80_000, -80_000, 0));
    s.run("picture.color", &json!({"mode": "saturation", "saturation": 100})).unwrap();
    assert_eq!(state(&s).1, doc4me_doc::picfx::PicFx::new(80_000, -80_000, 0));
    s.run("picture.color", &json!({"mode": "washout"})).unwrap();
    assert_eq!(state(&s).1, doc4me_doc::picfx::PicFx::default());
    // Corrections bake from the original and replace the file's lum.
    set_fx(&mut s, imported);
    s.run("picture.corrections", &json!({"brightness": 0})).unwrap();
    let (_, fx, px) = state(&s);
    assert_eq!((fx, px), (doc4me_doc::picfx::PicFx::new(0, 0, 50_000), orig.clone()));
    // Reset: the imported bitmap, no corrections at all.
    set_fx(&mut s, imported);
    s.run("picture.reset", &json!({})).unwrap();
    let (media, fx, px) = state(&s);
    assert_eq!((media, fx, px), (orig_media, doc4me_doc::picfx::PicFx::default(), orig));
}

/// Two pictures showing the same media, one with Washout from its file and one without:
/// edits on both bake to the same bytes, and resetting the plain one leaves it without
/// corrections (it used to be able to pick up the other's).
#[test]
fn reset_never_borrows_another_pictures_corrections() {
    let mut d = doc4me_doc::Document::new();
    let media = d.add_media(png(20, 10), "png");
    let washout = doc4me_doc::picfx::PicFx::new(70_000, -70_000, 0);
    let mut p = doc4me_doc::Paragraph::new();
    for fx in [doc4me_doc::picfx::PicFx::default(), washout] {
        let pic = InlineObject::Image {
            media: media.clone(),
            w: 40.0,
            h: 20.0,
            alt: String::new(),
            float: Float { pic_fx: fx, ..Default::default() },
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        p.insert_object(0, pic, &Default::default()).unwrap();
    }
    d.body = vec![doc4me_doc::para_block(p)];
    let mut s = Session::new(d);
    let pick = |s: &mut Session, at: usize| {
        s.run("select.range", &json!({"anchor": {"block": 0, "off": at}, "focus": {"block": 0, "off": at + 3}})).unwrap();
    };
    let fx_at = |s: &mut Session, at: usize| {
        pick(s, at);
        match selected(s).unwrap().1 {
            InlineObject::Image { float, media, .. } => (float.pic_fx, media),
            o => panic!("{o:?}"),
        }
    };
    assert_eq!(fx_at(&mut s, 0).0, washout, "A");
    assert_eq!(fx_at(&mut s, 3).0, doc4me_doc::picfx::PicFx::default(), "B");
    for at in [0, 3] {
        pick(&mut s, at);
        s.run("picture.transparency", &json!({"percent": 30})).unwrap();
    }
    assert_eq!(fx_at(&mut s, 0).1, fx_at(&mut s, 3).1, "the same baked bytes");
    pick(&mut s, 3);
    s.run("picture.reset", &json!({})).unwrap();
    assert_eq!(fx_at(&mut s, 3), (doc4me_doc::picfx::PicFx::default(), media.clone()));
    assert_eq!(fx_at(&mut s, 0).0, washout, "A keeps its own until reset");
}

/// CREATEDATE shows when the document was created (ECMA-376 §17.16.5.11), not today's date.
#[test]
fn createdate_keeps_the_creation_date_on_update() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.doc.core.created = "2019-05-05T12:00:00Z".into();
    s.run("insert.field", &json!({"instr": r#"CREATEDATE \@ "yyyy-MM""#, "result": "2019-05"})).unwrap();
    s.run("insert.field", &json!({"instr": "CREATEDATE"})).unwrap();
    s.run("references.updateFields", &json!({})).unwrap();
    let results: Vec<String> = fields(&s).into_iter().map(|f| f.1).collect();
    // 12:00 UTC is 5 May from UTC-12 to UTC+11:59, the next day east of that.
    let unix = 1_557_057_600;
    let offset = crate::cmd::local_offset_secs_at(unix);
    let expected = crate::cmd::insert::format_date_at_in("M/d/yy h:mm:ss am/pm", None, unix, offset);
    assert_eq!(results, ["2019-05", expected.as_str()]);
    // W3CDTF may leave out the seconds; that is the same instant.
    for minutes in ["2019-05-05T12:00Z", "2019-05-05T14:00+02:00", "2019-05-05T07:00-05:00"] {
        // From another date first, so an unread stamp, which keeps the result, shows.
        s.doc.core.created = "2001-02-03".into();
        s.run("references.updateFields", &json!({})).unwrap();
        assert_eq!(fields(&s)[1].1, "2/3/01 12:00:00 AM");
        s.doc.core.created = minutes.into();
        s.run("references.updateFields", &json!({})).unwrap();
        let results: Vec<String> = fields(&s).into_iter().map(|f| f.1).collect();
        assert_eq!(results, ["2019-05", expected.as_str()], "{minutes}");
    }
    // A date without a time is that calendar day in every time zone.
    s.doc.core.created = "2019-06-07".into();
    s.run("references.updateFields", &json!({})).unwrap();
    let results: Vec<String> = fields(&s).into_iter().map(|f| f.1).collect();
    assert_eq!(results, ["2019-06", "6/7/19 12:00:00 AM"]);
}

/// #1055: the caret's own comment is the one whose range holds it, not any in its paragraph.
#[test]
fn comment_range_at_caret_needs_the_caret_inside_the_range() {
    let mut s = Session::new(doc4me_doc::Document::from_text("one two three"));
    s.run("select.text", &json!({"text": "two"})).unwrap();
    let id = s.run("review.newComment", &json!({"text": "note"})).unwrap()["id"].as_u64().unwrap() as u32;
    s.run("select.text", &json!({"text": "two"})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(crate::cmd::review::comment_range_at_caret(&s), Some(id), "inside the commented text");
    s.run("select.text", &json!({"text": "three"})).unwrap();
    assert_eq!(crate::cmd::review::comment_range_at_caret(&s), None, "elsewhere in the paragraph");
}

/// A table over more than one page shows its move handle only where it starts and its resize
/// handle only where it ends, also when its header row repeats or its one row runs on (#2428).
#[test]
fn the_caret_table_shows_its_handles_where_it_starts_and_ends() {
    for header in [true, false] {
        let mut s = s();
        if header {
            // 60 rows under a header row that repeats on the next page.
            run(&mut s, "insert.table", json!({"rows": 60, "cols": 2}));
            run(&mut s, "table.properties", json!({"headerRow": true}));
        } else {
            // One row whose cell runs on to the next page.
            run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
            for i in 0..80 {
                run(&mut s, "text.insert", json!({"text": format!("Line {i}")}));
                run(&mut s, "text.newParagraph", json!({}));
            }
        }
        let (tp, _, _) = s.sel.focus.path.cell().unwrap();
        let story = s.sel.focus.story;
        let l = s.layout();
        let holds = |p: usize, r: Option<usize>| {
            l.pages[p]
                .items
                .iter()
                .any(|it| matches!(it, doc4me_layout::Placed::Cell { table, row, .. } if *table == tp && r.is_none_or(|r| *row == r)))
        };
        assert!(l.pages.len() >= 2 && holds(1, Some(0)), "row 0 is drawn on page 2 too (header {header})");
        let end = (0..l.pages.len()).rev().find(|p| holds(*p, None)).unwrap();
        for p in 0..l.pages.len() {
            let (m, z) = crate::cmd::table_mouse::caret_handles(&l, &s.doc, story, &tp, p);
            assert_eq!((m.is_some(), z.is_some()), (p == 0, p == end), "page {p} (header {header})");
        }
    }
}

/// While the caret is in a table, Word shows its move handle past the top-left corner and its
/// resize handle past the bottom-right one (#2428); the app paints the ones this gives.
#[test]
fn the_caret_table_has_its_handles() {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let (tp, _, _) = s.sel.focus.path.cell().unwrap();
    let l = s.layout();
    let (m, z) = crate::cmd::table_mouse::caret_handles(&l, &s.doc, s.sel.focus.story, &tp, 0);
    let (m, z) = (m.expect("the move handle"), z.expect("the resize handle"));
    let (_, x, y) = crate::cmd::table_mouse::corner(&l, s.sel.focus.story, &tp).unwrap();
    assert!(m.right() <= x && m.bottom() <= y, "past the top-left corner");
    assert!(z.x > m.right() && z.y > m.bottom(), "past the bottom-right one");
    // Exactly where the pointer handles are, so a click on them grabs them.
    let mid = |r: doc4me_geom::Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (hx, hy) = mid(m);
    let g = crate::cmd::table_mouse::handle_table(&l, &s.doc, s.sel.focus.story, 0, hx, hy, 4.0).expect("the move handle grabs");
    assert_eq!(crate::cmd::table_mouse::handle(&g), m);
    let (hx, hy) = mid(z);
    let g = crate::cmd::table_resize::table_under(&l, &s.doc, 0, hx, hy, 4.0).expect("the resize handle grabs");
    assert_eq!(g.handle(), z);
    let (m, z) = crate::cmd::table_mouse::caret_handles(&l, &s.doc, s.sel.focus.story, &tp, 1);
    assert!(m.is_none() && z.is_none(), "not on a page without the table");
}

/// #3135: a picture can be cropped to any part of itself, not just its middle. A side goes to
/// 0.95 (5% stays, as the renderer draws), and the two sides of an axis keep their 5%.
#[test]
fn a_picture_can_be_cropped_to_any_part_of_itself() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run("picture.size", &json!({"width": 200.0, "height": 100.0, "lockAspect": false})).unwrap();
    let crop = |s: &Session| match selected(s) {
        Some((_, InlineObject::Image { crop, .. })) => crop,
        other => panic!("expected image, got {other:?}"),
    };
    let left = |s: &Session| {
        let (_, o) = selected(s).unwrap();
        crate::cmd::objects::original_size(s, &o).unwrap().0
    };
    // 90% off the left keeps the rightmost tenth: the side is not held at 45%.
    s.run("picture.crop", &json!({"left": 0.9})).unwrap();
    assert_eq!(crop(&s), [0.9, 0.0, 0.0, 0.0]);
    assert!((left(&s) - 1.5).abs() < 1e-3, "a tenth of the 15 pt original: {}", left(&s));
    // With the left at 0.9 the right can take only 5% more, and what the crop leaves of the
    // original follows the crop down to that 5%.
    s.run("picture.crop", &json!({"left": 0.9, "right": 0.9})).unwrap();
    let c = crop(&s);
    assert!((c[0] - 0.9).abs() < 1e-6 && (c[2] - 0.05).abs() < 1e-5 && c[1] == 0.0 && c[3] == 0.0, "{c:?}");
    assert!((left(&s) - 0.75).abs() < 1e-3, "5% of the 15 pt original: {}", left(&s));
    // A single side past the cap stops at 0.95.
    s.run("picture.crop", &json!({"right": 4.0})).unwrap();
    assert_eq!(crop(&s), [0.0, 0.0, 0.95, 0.0]);
}

/// Typing more than the cap inserts exactly `MAX_EQUATION_TYPE_CHARS` characters in both linear
/// and built-up form.
#[test]
fn equation_type_caps_linear_and_built_up_input() {
    for linear_mode in [false, true] {
        let mut s = s();
        s.run("insert.equation", &json!({})).unwrap();
        if linear_mode {
            s.run("equation.convert", &json!({"to": "linear"})).unwrap();
        }
        let text = "a".repeat(10_000 + 5);
        s.run("equation.type", &json!({"text": text})).unwrap();
        assert_eq!(equations(&s).concat().chars().count(), 10_000, "linear={linear_mode}");
    }
}

#[test]
fn foreign_radio_paste_reserves_form_ids_from_a_cut_in_the_destination() {
    for (keep_active_copy, evict_undo) in [(false, false), (false, true), (true, true)] {
        let open = |prefix| crate::io::open_bytes("directions.odt", &odt_radio_fixture_with_prefix(prefix)).unwrap();
        let mut s = Session::new(open(""));
        let destination = s.document_id();
        let original = s.doc.clone();
        let local_form = clipboard_radio(&s.doc, "East").0;
        assert_ne!(local_form, clipboard_radio(&s.doc, "South").0);

        let foreign = s.add_document(open("Foreign")).unwrap();
        run(&mut s, "select.all", json!({}));
        run(&mut s, "edit.copy", json!({}));
        s.activate(destination).unwrap();

        let end = s.doc.end_of(StoryRef::Body);
        run(&mut s, "select.range", json!({"anchor": Pos::body(3, 0), "focus": end}));
        run(&mut s, "edit.cut", json!({}));
        assert!(s.doc.control_ranges(StoryRef::Body).iter().all(|r| !matches!(r.control.title.as_str(), "East" | "West")));
        let after_cut = s.doc.clone();
        if evict_undo {
            // Exercise clipboard reservation independently of the cut's Undo record.
            s.reset_history();
        }

        if keep_active_copy {
            // Only the active clipboard holds the local form, not the pane or Undo.
            run(&mut s, "edit.deleteClipboardItem", json!({"index": 0}));
            run(&mut s, "caret.docEnd", json!({}));
            run(&mut s, "edit.pasteClipboardItem", json!({"index": 0}));
        } else {
            // Overwrite the active clipboard, leaving the cut local form in its earlier pane item.
            s.activate(foreign).unwrap();
            run(&mut s, "select.all", json!({}));
            run(&mut s, "edit.copy", json!({}));
            s.activate(destination).unwrap();
            run(&mut s, "caret.docEnd", json!({}));
            run(&mut s, "edit.paste", json!({}));
        }
        let after_foreign = s.doc.clone();
        let foreign_form = clipboard_radio(&s.doc, "ForeignNorth").0;
        assert_ne!(foreign_form, local_form);
        assert_eq!(clipboard_radio(&s.doc, "ForeignSouth"), (foreign_form, false, true));

        run(&mut s, "caret.docEnd", json!({}));
        if keep_active_copy {
            run(&mut s, "edit.paste", json!({}));
        } else {
            run(&mut s, "edit.pasteClipboardItem", json!({"index": 1}));
        }
        assert_eq!(clipboard_radio(&s.doc, "East"), (local_form, true, true));
        assert_eq!(clipboard_radio(&s.doc, "West"), (local_form, false, false));

        let before_select = s.doc.clone();
        run(&mut s, "developer.toggleCheckBox", json!({"control": "ForeignNorth"}));
        assert_eq!(clipboard_radio(&s.doc, "ForeignNorth"), (foreign_form, true, true));
        assert_eq!(clipboard_radio(&s.doc, "ForeignSouth"), (foreign_form, false, false));
        assert_eq!(clipboard_radio(&s.doc, "East"), (local_form, true, true));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, before_select);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, after_foreign);
        run(&mut s, "edit.redo", json!({}));
        assert_eq!(s.doc, before_select);
        run(&mut s, "edit.undo", json!({}));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, after_cut);
        if !evict_undo {
            run(&mut s, "edit.undo", json!({}));
            assert_eq!(s.doc, original);
        }
    }
}

#[test]
fn a_latin_link_inserted_into_reopened_hebrew_is_saved_left_to_right() {
    // Other insertions start from the caret's formatting too (#1543): a link's Latin text
    // inserted between reopened Hebrew words isn't saved as right-to-left.
    let s = session("לפני אחרי", true);
    let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
    let mut s = Session::new(crate::io::open_bytes("x.docx", &bytes).unwrap());
    s.sel = crate::Selection::caret(Pos::new(StoryRef::Body, doc4me_doc::Path::top(0), "לפני ".len()));
    run(&mut s, "insert.link", json!({"url": "https://example.com", "text": "Craft site"}));
    let runs = saved_runs(&s);
    assert!(runs.contains(&(false, "Craft site".to_string())), "{runs:?}");
    // The caret's own formatting, as Reveal Formatting shows it, still says right to left.
    s.sel = crate::Selection::caret(Pos::new(StoryRef::Body, doc4me_doc::Path::top(0), "לפ".len()));
    s.pending = None; // moving the caret by hand doesn't drop the link's pending formatting
    assert_eq!(s.caret_props().rtl, Some(true));
    assert_eq!(s.typing_props().rtl, None);
    assert_eq!(s.typing_props().lang_bidi.as_deref(), Some("he-IL"), "the bidi language stays");
}

/// One header drawing can have two sizes. Resize must start from the copy on the selected page.
#[test]
fn size_command_uses_the_hinted_pages_header_frame() {
    use doc4me_doc::para::{RelSize, SizeFrom, Wrap};

    let mut s = Session::new(doc4me_doc::Document::from_text("First section\nSecond section"));
    s.doc.last_section.page_w = 500.0;
    s.doc.last_section.page_h = 650.0;
    s.run("insert.editHeader", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "rectangle", "width": 100.0, "height": 50.0})).unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 72.0, "y": 25.0})).unwrap();
    with_obj(&mut s, |o| {
        let f = o.float_mut().unwrap();
        f.wrap = Wrap::InFrontOfText;
        f.rel_w = Some(RelSize { from: SizeFrom::Page, pct: 25_000 });
        f.rel_h = Some(RelSize { from: SizeFrom::Margin, pct: 12_500 });
    })
    .unwrap();
    let (pos, _) = selected(&s).unwrap();
    let first = s.doc.last_section.clone();
    s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().section = Some(Box::new(first));
    s.doc.last_section.headers = Default::default();
    s.doc.last_section.page_w = 600.0;
    s.doc.last_section.page_h = 800.0;
    s.touch();

    let layout = s.layout();
    let first = layout.object(&pos, 0).unwrap();
    let second = layout.object(&pos, 1).unwrap();
    assert_eq!((first.page, second.page), (0, 1));
    assert!(second.rect.w > first.rect.w && second.rect.h > first.rect.h);
    s.page_hint = second.page;

    let unplaced = Pos::body(0, 0);
    assert!(layout.object(&unplaced, 1).is_none());

    s.run("shape.size", &json!({"scale": 50})).unwrap();
    let size = obj_size(&selected(&s).unwrap().1);
    assert!((size.0 - second.rect.w * 0.5).abs() < 0.01, "{size:?}");
    assert!((size.1 - second.rect.h * 0.5).abs() < 0.01, "{size:?}");
}

#[test]
fn a_toc_title_is_capped() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let before = s.doc.body.len();
    let long = "x".repeat(1024 + 1);
    let r = s.run("references.toc", &json!({"title": long}));
    assert!(matches!(r, Err(crate::CmdError::Params(_))), "{r:?}");
    assert_eq!(s.doc.body.len(), before, "a rejected title changes nothing");
    let at_cap = "x".repeat(1024);
    s.run("references.toc", &json!({"title": at_cap})).unwrap();
}

#[test]
fn compare_tracks_a_toggled_check_box_and_reject_all_restores_it() {
    // A FORMCHECKBOX field has no result; its state is in the form data. A toggled box is the
    // old field deleted and the new one inserted, so Reject All restores the old state.
    fn with_box(checked: bool, text: &str) -> Session {
        let mut s = Session::new(Document::from_text(text));
        let form =
            Some(Box::new(doc4me_doc::form::FormField::new(doc4me_doc::form::FormKind::CheckBox { size: None, default: checked, checked: None })));
        let field = InlineObject::Field { instr: " FORMCHECKBOX ".into(), result: String::new(), locked: false, dirty: false, code: false, form };
        s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().insert_object(text.len(), field, &Default::default()).unwrap();
        s
    }
    /// Each check box in the paragraph: checked, deleted, inserted.
    fn boxes(d: &Document) -> Vec<(bool, bool, bool)> {
        let p = d.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        p.objects_with_offsets()
            .filter_map(|(off, o)| match o {
                InlineObject::Field { form, .. } => {
                    let checked = matches!(form.as_ref().map(|f| &f.kind), Some(doc4me_doc::form::FormKind::CheckBox { default, checked, .. }) if checked.unwrap_or(*default));
                    let c = p.props_of_char(off);
                    Some((checked, c.del.is_some(), c.ins.is_some()))
                }
                _ => None,
            })
            .collect()
    }
    let rev_path = std::env::temp_dir().join(format!("wc-compare-check-box-{}.docx", std::process::id()));
    for revised_text in ["Agree ", "I agree "] {
        crate::io::save_path(&rev_path, &with_box(true, revised_text).doc).unwrap();
        for (then, left) in [("review.acceptAll", true), ("review.rejectAll", false)] {
            let mut s = with_box(false, "Agree ");
            s.run("review.compare", &json!({"path": rev_path.to_string_lossy()})).unwrap();
            assert_eq!(boxes(&s.doc), [(false, true, false), (true, false, true)], "{revised_text}");
            s.run(then, &json!({})).unwrap();
            assert_eq!(boxes(&s.doc), [(left, false, false)], "{revised_text} {then}");
        }
    }
    let _ = std::fs::remove_file(&rev_path);
}

/// Issue #5896: `arrange.align` and `arrange.position` inside an active text box anchored in
/// a later section use that anchor section's margins rather than section 0's.
#[test]
fn arrange_align_and_position_use_text_box_anchor_section() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("layout.margins", &json!({"left": 144.0, "right": 144.0})).unwrap();
    let sect1_tw = crate::cmd::page::sect(&s).text_width();
    let sect0_tw = s.doc.sections()[0].1.text_width();
    assert!(sect1_tw < sect0_tw, "section 1 has narrower text area");

    s.run("insert.textBox", &json!({"text": "Section 1 box", "width": 100.0, "height": 50.0})).unwrap();
    s.run("arrange.align", &json!({"value": "right"})).unwrap();
    let (pos, o) = sel_or_box(&s).unwrap();
    let (_, _, f) = o.frame().unwrap();
    assert!((f.x - (sect1_tw - 100.0)).abs() < 0.01, "aligned to section 1 right margin ({} vs {})", f.x, sect1_tw - 100.0);

    s.run("arrange.position", &json!({"preset": "topRight"})).unwrap();
    let o2 = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap();
    let (_, _, f2) = o2.frame().unwrap();
    assert!((f2.x - (sect1_tw - 100.0)).abs() < 0.01, "positioned to section 1 right margin ({} vs {})", f2.x, sect1_tw - 100.0);
}

/// wordcraft#9768 review: a table's and its first cell's formatting changes from one revision share
/// the cell's start; Next Change steps from one to the other and on, without sticking.
#[test]
fn next_change_steps_through_changes_sharing_a_cells_start() {
    use doc4me_doc::props::{CellProps, PropChange, TableProps};
    use doc4me_doc::table::Table;
    use doc4me_doc::{Block, Path, Pos, Revision, RevisionKind};
    use std::sync::Arc;
    let mut d = Document::from_text("before\nafter");
    d.revisions.push(Revision::new(RevisionKind::Insert, "Ada", ""));
    d.revisions.push(Revision::new(RevisionKind::Format, "Reviewer", ""));
    d.format_range(&Pos::body(1, 0), &Pos::body(1, 5), &|c| c.ins = Some(0)).unwrap();
    let mut t = Table::new(1, 1, 144.0);
    t.props.fmt_change = PropChange::boxed(1, TableProps::default());
    t.rows[0].cells[0].props.fmt_change = PropChange::boxed(1, CellProps::default());
    d.body.insert(1, Arc::new(Block::Table(t)));
    let mut s = Session::new(d);
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    let mut seen = Vec::new();
    for _ in 0..3 {
        s.run("review.nextChange", &json!({})).unwrap();
        seen.push((s.sel.anchor.path.clone(), s.review_target.as_ref().and_then(|t| t.scope)));
    }
    use crate::cmd::review::Scope;
    let cell = Path(vec![1, 0, 0, 0]);
    assert_eq!(seen, [(cell.clone(), Some(Scope::Table)), (cell, Some(Scope::Cell)), (Path::top(2), None)]);
}

#[test]
fn column_delete_reconnects_linked_text_box() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let a = s.run("insert.textBox", &json!({"text": "Flow"})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("caret.set", &json!({"pos": Pos::body(0, doc4me_doc::para::OBJ.len_utf8())})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    let b = s.run("insert.textBox", &json!({})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("shape.link", &json!({"target": 1})).unwrap();
    // Exercise column dispatch with exact paragraph ranges, independent of screen geometry.
    let start = Pos::body(1, 0);
    let end = Pos::body(1, doc4me_doc::para::OBJ.len_utf8());
    assert_eq!(s.doc.para_at(&start).unwrap().object_at(0).and_then(|o| o.text_boxes().first().copied()), Some(b));
    let sel = crate::Selection { anchor: start.clone(), focus: end.clone() };
    s.sel = sel.clone();
    s.column = Some(crate::ColumnBlock { sel, anchor_x: 0.0, focus_x: 1.0, segments: vec![(start, end)] });
    assert_eq!(s.column_segments().unwrap().len(), 1);
    s.run("text.delete", &json!({})).unwrap();
    assert!(!s.doc.parts.contains_key(&b));
    assert!(s.doc.parts.contains_key(&a));
    assert!(s.doc.parts[&a].body.next.is_none());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.text_box_chains(), vec![vec![a, b]]);
}

/// #6518 review: a front end that moves the caret itself (a right-click) goes through
/// `Session::set_selection`: once the caret has been elsewhere, putting it back where the
/// character was deleted does not bring the carried formatting back.
#[test]
fn backspace_formatting_is_not_kept_past_a_direct_caret_move_and_back() {
    // "Xy plain word", "X" bold: Backspace the bold X, the caret goes to "word" and back: Q is plain.
    let mut s = with_bold("Xy plain word", 0, 1, 1);
    typ(&mut s, "\u{8}");
    s.set_selection(crate::Selection::caret(Pos::body(0, 8)));
    s.set_selection(crate::Selection::caret(Pos::body(0, 0)));
    assert_ne!(s.typing_props().bold, Some(true));
    typ(&mut s, "Q");
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "Qy plain word");
    assert!(!bold_at(&s, 0, 0));
    // Put where it already is, the caret keeps it: Q is bold.
    let mut s = with_bold("Xy plain word", 0, 1, 1);
    typ(&mut s, "\u{8}");
    s.set_selection(crate::Selection::caret(Pos::body(0, 0)));
    typ(&mut s, "Q");
    assert!(bold_at(&s, 0, 0));
}

/// A body picture set to stay on the page (`moveWithText` off) is still placed by its paragraph
/// once moved: the move is the placement, and the file keeps no page number to put it back
/// (#5705). Header and footer pictures stay page-anchored (see above).
#[test]
fn a_moved_body_picture_is_placed_by_its_paragraph_even_when_fixed_to_the_page() {
    use doc4me_doc::para::Anchor;
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("text.insert", &json!({"text": "First line of paragraph.\n"})).unwrap();
    let data = crate::cmd::insert::base64_encode(&png(20, 10));
    s.run("insert.picture", &json!({"data": data, "width": 100})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    // Default body float moves with text
    let (_pos, obj) = selected(&s).unwrap();
    let float = obj.frame().unwrap().2;
    assert_eq!((float.h_rel, float.v_rel), (Anchor::Column, Anchor::Column));

    // Turn off moveWithText: fixed on the page until it is moved.
    s.run("arrange.moveWithText", &json!({"value": false})).unwrap();
    let (_, obj) = selected(&s).unwrap();
    let float = obj.frame().unwrap().2;
    assert_eq!((float.h_rel, float.v_rel), (Anchor::Column, Anchor::Page));

    s.run("arrange.bounds", &json!({"page": 0, "x": 50.0, "y": 80.0})).unwrap();
    let (pos, obj) = selected(&s).unwrap();
    let float = obj.frame().unwrap().2;
    assert_eq!((float.h_rel, float.v_rel), (Anchor::Column, Anchor::Paragraph));
    assert_eq!(float.page, 0);
    let hit = s.layout().object(&pos, 0).expect("laid out");
    assert!((hit.rect.x - 50.0).abs() < 1.0 && (hit.rect.y - 80.0).abs() < 1.0, "dropped: {:?}", hit.rect);

    let _z_bytes = doc4me_formats::odt::export(&s.doc).unwrap();
    let content = unzip(&_z_bytes, "content.xml");

    assert!(content.contains(r#"text:anchor-type="paragraph""#), "body picture should export with paragraph anchor: {content}");
    assert!(!content.contains("anchor-page-number"), "{content}");
}

/// The jagged row a single cell's drag leaves is saved to .docx and read back the same.
#[test]
fn a_jagged_row_survives_a_docx_round_trip() {
    let mut s = table33();
    let b = cell_rect(&mut s, 1, 1);
    let y = b.y + b.h / 2.0;
    select_one_cell(&mut s, "arrow", 1, 1);
    s.run("table.resizeDrag", &json!({"page": 0, "x": b.right(), "y": y, "toX": b.right() + 30.0, "toY": y})).unwrap();
    let t = first_table(&s);
    let bytes = crate::io::save_bytes("jagged.docx", &s.doc).unwrap();
    let doc = crate::io::open_bytes("jagged.docx", &bytes).unwrap();
    let back = doc.body.iter().find_map(|b| b.as_table()).cloned().unwrap();
    let spans = |t: &Table| t.rows.iter().map(|r| r.cells.iter().map(Cell::span).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(spans(&back), spans(&t));
    let mut s2 = Session::new(doc);
    for c in 0..spans(&t)[1].len() {
        assert!((cell_rect(&mut s2, 1, c).w - cell_rect(&mut s, 1, c).w).abs() < 1.0, "cell {c}");
    }
}

/// With the selection across cells, a border of theirs moves only in their rows: the grid
/// gets a line for those rows' border and the other rows keep theirs. Text within one cell
/// isn't a cell selection; a border grabbed in a row outside the selection moves in the
/// whole column.
#[test]
fn with_cells_selected_their_border_moves_only_in_their_rows() {
    let mut s = table33();
    let (b, d) = (cell_rect(&mut s, 1, 1), cell_rect(&mut s, 2, 1));
    s.run("caret.set", &json!({"page": 0, "x": b.x + b.w / 2.0, "y": b.y + b.h / 2.0})).unwrap();
    s.run("text.insert", &json!({"text": "Wide"})).unwrap();
    let start = first_table(&s);
    let (b, c) = (cell_rect(&mut s, 1, 1), cell_rect(&mut s, 1, 2));
    let y = b.y + b.h / 2.0;
    let drag = json!({"page": 0, "x": b.right(), "y": y, "toX": b.right() + 30.0, "toY": y});
    s.run("select.text", &json!({"text": "Wide"})).unwrap();
    s.run("table.resizeDrag", &drag).unwrap();
    assert!((cell_rect(&mut s, 0, 1).w - (b.w + 30.0)).abs() < 1.0, "text in one cell: every row");
    s.run("edit.undo", &json!({})).unwrap();
    // From the second row's cell down into the third's.
    s.run("caret.set", &json!({"page": 0, "x": d.x + d.w / 2.0, "y": d.y + d.h / 2.0, "extend": true})).unwrap();
    s.run("table.resizeDrag", &drag).unwrap();
    for r in [1, 2] {
        let (b1, c1) = (cell_rect(&mut s, r, 1), cell_rect(&mut s, r, 2));
        assert!((b1.w - (b.w + 30.0)).abs() < 1.0 && (c1.w - (c.w - 30.0)).abs() < 1.0, "row {r}: {b1:?} {c1:?}");
    }
    assert!((cell_rect(&mut s, 0, 1).right() - b.right()).abs() < 0.5, "the first row keeps its border");
    let t = first_table(&s);
    assert_eq!(t.grid.len(), 4, "{:?}", t.grid);
    assert_eq!(t.rows[0].cells.iter().map(Cell::span).collect::<Vec<_>>(), [1, 1, 2]);
    assert_eq!(t.rows[2].cells.iter().map(Cell::span).collect::<Vec<_>>(), [1, 2, 1]);
    let a = cell_rect(&mut s, 0, 0);
    let ya = a.y + a.h / 2.0;
    s.run("table.resizeDrag", &json!({"page": 0, "x": a.right(), "y": ya, "toX": a.right() - 10.0, "toY": ya})).unwrap();
    assert!((cell_rect(&mut s, 1, 0).w - (a.w - 10.0)).abs() < 1.0, "a row outside the selection: the whole column");
    s.run("edit.undo", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(first_table(&s), start, "one undo step each");
}

#[test]
fn language_scope_document_sets_every_story() {
    let mut s = multi_story_doc();
    s.run("select.text", &json!({"text": "Guten"})).unwrap();
    let (sel, before) = (s.sel.clone(), s.doc.clone());
    let rows = proofing_rows(&s);
    assert!(rows.len() >= 10 && rows.iter().any(|r| r.1.as_deref() == Some("de-DE")));
    s.run("review.language", &json!({"lang": "fr-FR", "scope": "document"})).unwrap();
    // Runs that had their own language, the paragraph marks and the empty cell: all French.
    let rows = proofing_rows(&s);
    assert!(rows.iter().all(|r| r.1.as_deref() == Some("fr-FR")), "{rows:?}");
    for kind_story in s.doc.parts.keys() {
        assert!(rows.iter().any(|r| r.0 == StoryRef::Part(*kind_story)));
    }
    assert!(s.doc.plain_text(StoryRef::Body).contains("Zelle"));
    // The selection stays; the document is modified.
    assert_eq!(s.sel, sel);
    assert!(s.doc != before);
    // One undo restores everything.
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.doc == before);
    assert_eq!(s.sel, sel);
}

mod zipw {
    pub struct Writer(zip::ZipWriter<std::io::Cursor<Vec<u8>>>);
    impl Writer {
        pub fn new() -> Self {
            Self(zip::ZipWriter::new(std::io::Cursor::new(Vec::new())))
        }
        pub fn add(&mut self, n: &str, b: &[u8], _: u8) -> Result<(), ()> {
            use std::io::Write;
            self.0.start_file(n, zip::write::SimpleFileOptions::default()).map_err(|_| ())?;
            self.0.write_all(b).map_err(|_| ())
        }
        pub fn finish(self) -> Result<Vec<u8>, ()> {
            self.0.finish().map(|c| c.into_inner()).map_err(|_| ())
        }
    }
}

/// The members of the one drawing canvas in the text.
fn members(s: &Session) -> Vec<GroupChild> {
    all_objects(s)
        .into_iter()
        .find_map(|(_, o)| match o {
            InlineObject::Group { children, canvas: Some(_), .. } => Some(children),
            _ => None,
        })
        .unwrap()
}

/// A canvas with a rectangle at (40, 30) and an ellipse at (200, 100).
fn two_members() -> Session {
    let mut s = s();
    run(&mut s, "insert.canvas", json!({"width": 400, "height": 300}));
    run(&mut s, "insert.shape", json!({"kind": "rectangle", "width": 100, "height": 40}));
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "width": 50, "height": 50}));
    run(&mut s, "canvas.member", json!({"index": 0, "x": 40, "y": 30}));
    run(&mut s, "canvas.member", json!({"index": 1, "x": 200, "y": 100}));
    s
}

/// With a member picked, every command that formats, sizes or turns a shape is for the member: the
/// canvas and the other members stay as they are.
#[test]
fn a_picked_member_takes_the_shape_commands() {
    let mut s = two_members();
    run(&mut s, "select.member", json!({"index": 0}));
    let before = members(&s);
    let gradient = json!({"gradient": {"stops": [{"pos": 0, "color": "FF0000"}, {"pos": 100, "color": "0000FF"}]}});
    run(&mut s, "shape.fill", gradient);
    run(&mut s, "shape.effects", json!({"shadow": "offsetBottomRight"}));
    run(&mut s, "shape.rotation", json!({"degrees": 30}));
    // One side given: the other keeps the member's proportions, not the canvas's.
    run(&mut s, "shape.size", json!({"width": 50, "lockAspect": true}));
    let now = members(&s);
    assert_eq!(obj_size(&now[0].obj), (50.0, 20.0));
    let InlineObject::Shape { extra, effects, float, .. } = &now[0].obj else { panic!("{:?}", now[0].obj) };
    assert!(extra.gradient.is_some() && effects.shadow.is_some());
    assert_eq!(float.rot, 30.0);
    assert_eq!(now[1], before[1], "the other member is as it was");
    assert_eq!((now[0].x, now[0].y), (40.0, 30.0));
    let (_, canvas) = crate::cmd::canvas::selected_canvas(&s).expect("the canvas is still the selection");
    assert_eq!(obj_size(canvas), (400.0, 300.0));

    // What places an object in the text isn't for one the canvas places.
    let doc = s.doc.clone();
    for (id, v) in [
        ("arrange.wrap", json!({"wrap": "square"})),
        ("arrange.align", json!({"value": "right"})),
        ("arrange.position", json!({"preset": "topRight"})),
        ("arrange.layout", json!({"horizontal": 10})),
        ("arrange.moveWithText", json!({"value": true})),
        ("arrange.sendBehindText", json!({})),
        ("arrange.copyTo", json!({"x": 100, "y": 100, "page": 0})),
    ] {
        assert!(matches!(s.run(id, &v), Err(CmdError::Disabled(_))), "{id}");
        assert_eq!(s.doc, doc, "{id}");
    }
}

/// A picture inside a canvas is corrected and cropped like one in the text.
#[test]
fn a_picked_picture_takes_the_picture_commands() {
    let mut s = s();
    run(&mut s, "insert.canvas", json!({"width": 400, "height": 300}));
    run(&mut s, "insert.picture", json!({"data": crate::cmd::insert::base64_encode(&png(40, 20))}));
    run(&mut s, "select.member", json!({"index": 0}));
    let InlineObject::Image { media: before, .. } = members(&s)[0].obj.clone() else { panic!() };
    run(&mut s, "picture.crop", json!({"left": 0.5}));
    run(&mut s, "picture.color", json!({"mode": "grayscale"}));
    run(&mut s, "picture.altText", json!({"text": "A box"}));
    let InlineObject::Image { media, crop, alt, .. } = members(&s)[0].obj.clone() else { panic!() };
    assert!((crop[0] - 0.5).abs() < 0.001, "{crop:?}");
    assert_ne!(media, before, "the picture is drawn in gray");
    assert_eq!(alt, "A box");
    run(&mut s, "picture.reset", json!({}));
    let InlineObject::Image { media, .. } = members(&s)[0].obj.clone() else { panic!() };
    assert_eq!(media, before);
}

/// Moving, nudging and stacking a member keep it inside its canvas; a locked one stays put.
#[test]
fn a_picked_member_moves_and_stacks_inside_its_canvas() {
    let mut s = two_members();
    run(&mut s, "select.member", json!({"index": 0}));
    let (pos, _) = crate::cmd::canvas::selected_canvas(&s).unwrap();
    let frame = s.layout().object(&pos, 0).unwrap().rect;
    run(&mut s, "arrange.bounds", json!({"page": 0, "x": frame.x + 10.0, "y": frame.y + 20.0, "width": 60, "height": 30}));
    let m = &members(&s)[0];
    assert!((m.x - 10.0).abs() < 0.01 && (m.y - 20.0).abs() < 0.01, "{} {}", m.x, m.y);
    assert_eq!(obj_size(&m.obj), (60.0, 30.0));
    run(&mut s, "arrange.nudge", json!({"dx": 6, "dy": -6}));
    let m = &members(&s)[0];
    assert!((m.x - 16.0).abs() < 0.01 && (m.y - 14.0).abs() < 0.01, "{} {}", m.x, m.y);
    assert!(s.run("arrange.bounds", &json!({"page": 1, "x": 10.0, "y": 10.0})).is_err(), "not onto another page");

    // To the front: it is drawn after the ellipse, and stays the one picked.
    run(&mut s, "arrange.bringToFront", json!({}));
    assert_eq!(obj_size(&members(&s)[1].obj), (60.0, 30.0));
    assert_eq!(crate::cmd::canvas::selected_member(&s).map(|(_, i, _)| i), Some(1));
    run(&mut s, "arrange.bringForward", json!({}));
    assert_eq!(crate::cmd::canvas::selected_member(&s).map(|(_, i, _)| i), Some(1), "already in front");
    run(&mut s, "arrange.sendBackward", json!({}));
    assert_eq!(crate::cmd::canvas::selected_member(&s).map(|(_, i, _)| i), Some(0));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(obj_size(&members(&s)[1].obj), (60.0, 30.0));

    run(&mut s, "select.member", json!({"index": 1}));
    run(&mut s, "shape.lock", json!({"locked": true}));
    let doc = s.doc.clone();
    for (id, v) in [("arrange.nudge", json!({"dx": 5})), ("shape.fill", json!({"color": "00FF00"})), ("arrange.sendToBack", json!({}))] {
        assert!(s.run(id, &v).is_err(), "{id}");
        assert_eq!(s.doc, doc, "{id}");
    }
    run(&mut s, "shape.lock", json!({"locked": false}));
    run(&mut s, "arrange.nudge", json!({"dx": 5}));
    // The one that was never locked is free throughout.
    run(&mut s, "select.member", json!({"index": 0}));
    run(&mut s, "arrange.nudge", json!({"dx": 5}));
}

/// A color a program sends in the wrong form is refused; it used to take the color away.
#[test]
fn a_malformed_color_changes_nothing() {
    let mut s = s();
    run(&mut s, "insert.shape", json!({"kind": "rectangle", "width": 100, "height": 40}));
    run(&mut s, "shape.fill", json!({"color": "FF0000"}));
    let doc = s.doc.clone();
    for id in ["shape.fill", "shape.outline"] {
        for bad in [json!(123), json!("not-a-hex"), json!({"r": 1})] {
            assert!(matches!(s.run(id, &json!({"color": bad})), Err(CmdError::Params(_))), "{id} {bad}");
            assert_eq!(s.doc, doc, "{id} {bad}");
        }
        run(&mut s, id, json!({"color": null}));
        run(&mut s, "edit.undo", json!({}));
    }
}
