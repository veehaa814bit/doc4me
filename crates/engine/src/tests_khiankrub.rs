//! What was ported from KhianKrub (<https://github.com/chanonss/kruboffice-desktop>, MIT OR Apache-2.0).

use crate::Selection;
use crate::Session;
use crate::cmd::citations::{ENTRY_STYLE, THAI_FIGURE, THAI_TABLE, list_kind};
use crate::cmd::objects::{all_objects, object_selection, selected};
use crate::cmd::ref_lists::caption_list_at_caret;
use crate::cmd::references::toc_range;
use doc4me_doc::Document;
use doc4me_doc::Pos;
use doc4me_doc::StoryRef;
use doc4me_doc::para::InlineObject;
use doc4me_doc::props::VAlign;
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// Insert › QR Code: one picture, square, in a centred paragraph, the link under it as a
/// centred hyperlink, the text after the caret going on as before; one undo step takes it all out.
#[test]
fn insert_qr_code_adds_one_centred_picture_and_caption_in_one_undo_step() {
    use doc4me_doc::para::InlineObject;
    use doc4me_doc::props::Align;
    let mut s = Session::new(doc4me_doc::Document::from_text("Scan here: after"));
    run(&mut s, "select.text", json!({"text": "after"}));
    run(&mut s, "caret.left", json!({}));
    let before = text(&s);
    assert!(s.run("insert.qrCode", &json!({"text": "  "})).is_err());
    assert!(s.run("insert.qrCode", &json!({"text": "x", "color": "navy"})).is_err());
    let r = run(&mut s, "insert.qrCode", json!({"text": "https://doc4me.example", "size": 113.4, "color": "0E2F84"}));
    let w = r["width"].as_f64().unwrap();
    assert!((w - 113.4).abs() < 0.1 && r["height"] == r["width"]);
    assert_eq!(s.doc.media.len(), 1);
    let paras: Vec<_> = s.doc.para_paths(StoryRef::Body).iter().filter_map(|p| s.doc.para(StoryRef::Body, p).cloned()).collect();
    assert_eq!(paras.len(), 4, "text before, the code, the caption, text after");
    assert_eq!(paras[0].text, "Scan here: ");
    assert!(matches!(paras[1].objects.as_slice(), [InlineObject::Image { .. }]));
    assert_eq!(paras[1].props.align, Some(Align::Center));
    assert_eq!(paras[2].text, "https://doc4me.example");
    assert_eq!(paras[2].props.align, Some(Align::Center));
    assert_eq!(paras[3].text, "after");
    assert_eq!(paras[3].props.align, None);
    let png = image::load_from_memory(s.doc.media.values().next().unwrap()).unwrap().to_rgba8();
    assert_eq!(png.width(), png.height());
    // One undo step.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), before);
    // Without the caption: the code and the text after only.
    let mut t = Session::new(doc4me_doc::Document::new());
    run(&mut t, "insert.qrCode", json!({"text": "hello", "caption": false}));
    assert_eq!(t.doc.para_paths(StoryRef::Body).len(), 2);
    // A caret inside a hyperlink: the code goes after the link, which stays whole.
    let mut u = Session::new(doc4me_doc::Document::new());
    run(&mut u, "insert.link", json!({"url": "https://example.com", "text": "example"}));
    run(&mut u, "caret.left", json!({}));
    run(&mut u, "insert.qrCode", json!({"text": "https://example.com"}));
    let first = u.doc.para_paths(StoryRef::Body).first().and_then(|p| u.doc.para(StoryRef::Body, p)).map(|p| p.text.clone());
    assert_eq!(first.as_deref(), Some("example"));
    // A logo in the middle: the code's centre is the logo's colour; a bad logo is refused.
    let logo = crate::qr::encode_png(&image::RgbaImage::from_pixel(16, 16, image::Rgba([200, 20, 20, 255])));
    let mut l = Session::new(doc4me_doc::Document::new());
    assert!(l.run("insert.qrCode", &json!({"text": "https://example.com", "logo": "%%"})).is_err());
    run(&mut l, "insert.qrCode", json!({"text": "https://example.com", "logo": crate::qr::base64_encode(&logo), "logoSize": 2}));
    let png = image::load_from_memory(l.doc.media.values().next().unwrap()).unwrap().to_rgba8();
    assert_eq!(png.get_pixel(png.width() / 2, png.height() / 2).0, [200, 20, 20, 255]);
}

fn png() -> Vec<u8> {
    crate::qr::encode_png(&image::RgbaImage::from_pixel(40, 20, image::Rgba([10, 120, 10, 255])))
}

/// What a page looks like, small.
fn pixels(s: &mut Session) -> Vec<u8> {
    let layout = s.layout();
    doc4me_render::render_page(&s.doc, &layout.pages[0], 0.5, &Default::default()).pixels
}

/// `s`'s document saved as .docx and opened again.
fn reopened(s: &Session) -> doc4me_doc::Document {
    doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap()
}

#[test]
fn a_picture_watermark_is_drawn_and_kept_in_docx() {
    let mut s = Session::new(doc4me_doc::Document::from_text("x"));
    let plain = pixels(&mut s);
    let data = crate::cmd::insert::base64_encode(&png());
    run(&mut s, "design.watermark", json!({"picture": {"data": data}}));
    let auto = pixels(&mut s);
    assert_ne!(plain, auto);
    assert!(doc4me_pdf::export(&s.doc, &Default::default()).is_ok());
    let d = reopened(&s);
    let back = d.settings.watermark.clone().unwrap().picture.unwrap();
    assert!(back.scale.is_none() && back.washout && d.media.contains_key(&back.media));
    assert!((back.w / back.h - 2.0).abs() < 0.01);
    // No header is left from it.
    assert_eq!(d.parts.len(), s.doc.parts.len());
    run(&mut s, "design.watermark", json!({"scale": 1.5, "washout": false}));
    assert_ne!(pixels(&mut s), auto);
    let back = reopened(&s).settings.watermark.unwrap().picture.unwrap();
    assert_eq!((back.scale, back.washout), (Some(1.5), false));
    assert!((back.w - 30.0).abs() < 0.1 && (back.h - 15.0).abs() < 0.1, "{back:?}");
    // Text takes its place, and the picture with nothing to read is refused as a whole.
    assert!(s.run("design.watermark", &json!({"picture": {"data": "bm90IGEgcGljdHVyZQ=="}})).is_err());
    assert!(s.doc.settings.watermark.as_ref().unwrap().picture.is_some());
    run(&mut s, "design.watermark", json!({"text": "ลับ"}));
    assert!(s.doc.settings.watermark.as_ref().unwrap().picture.is_none());
}

#[test]
fn a_text_watermark_takes_a_font_and_a_size() {
    let mut s = Session::new(doc4me_doc::Document::from_text("x"));
    run(&mut s, "design.watermark", json!({"text": "DRAFT", "font": "TH Sarabun New", "size": 48, "semitransparent": false, "diagonal": false}));
    let wm = s.doc.settings.watermark.clone().unwrap();
    let [w, h] = wm.size.unwrap();
    assert!(h == 48.0 && w > 48.0 && w < 400.0, "{w}");
    assert!(wm.font == "TH Sarabun New" && !wm.semitransparent);
    let back = reopened(&s).settings.watermark.unwrap();
    assert!((back.size.unwrap()[1] - 48.0).abs() < 0.1 && back.font == wm.font);
    run(&mut s, "design.watermark", json!({"size": "auto"}));
    assert_eq!(s.doc.settings.watermark.unwrap().size, None);
}

#[test]
fn secrecy_and_urgency_are_stamped_and_kept_in_docx() {
    let mut s = Session::new(doc4me_doc::Document::from_text("x"));
    let plain = pixels(&mut s);
    run(&mut s, "design.officialMarks", json!({"secrecy": "ลับมาก", "urgency": "ด่วนที่สุด"}));
    let marked = pixels(&mut s);
    assert_ne!(plain, marked);
    // Red in the top margin and in the bottom one.
    let page = s.layout().pages[0].clone();
    let red = |rows: std::ops::Range<usize>| {
        let row = (page.w * 0.5).ceil() as usize * 4;
        marked[rows.start * row..rows.end * row].chunks(4).any(|p| p[0] > 200 && p[1] < 60)
    };
    let h = (page.h * 0.5) as usize;
    assert!(red(0..36) && red(h - 36..h) && !red(60..h - 60));
    assert!(doc4me_pdf::export(&s.doc, &Default::default()).is_ok());
    let d = reopened(&s);
    assert_eq!(d.settings.official_marks, s.doc.settings.official_marks);
    assert!(d.parts.is_empty() && d.settings.watermark.is_none(), "the stamps left a header behind");
    // With a watermark and a header of its own.
    run(&mut s, "design.watermark", json!({"text": "ร่าง"}));
    run(&mut s, "insert.header", json!({"preset": "title"}));
    let d = reopened(&s);
    assert!(d.settings.watermark.is_some_and(|w| w.text == "ร่าง"));
    assert_eq!(d.settings.official_marks, s.doc.settings.official_marks);
    assert_eq!(d.parts.len(), s.doc.parts.len());
    assert!(s.run("design.officialMarks", &json!({"secrecy": "ลับสุดยอด"})).is_err());
    run(&mut s, "design.officialMarks", json!({"secrecy": ""}));
    run(&mut s, "design.officialMarks", json!({"urgency": null}));
    assert!(s.doc.settings.official_marks.is_none());
}

const KHA: &str = "ข้าพเจ้าขอรับรองว่า ข้า กินข้าวแล้ว ข้าจะไปตลาด";

#[test]
fn exception_words_stay_whole_and_are_counted() {
    let mut s = Session::new(doc4me_doc::Document::from_text(KHA));
    // As it always was without them: every match.
    assert_eq!(run(&mut s, "edit.find", json!({"text": "ข้า"}))["count"], 4);
    let words = run(&mut s, "edit.containingWords", json!({}));
    assert!(words["words"].as_array().unwrap().iter().any(|w| w["word"] == "ข้าพเจ้า" && w["count"] == 1), "{words}");
    let r = run(&mut s, "edit.replaceAll", json!({"text": "ข้า", "with": "ฉัน", "except": ["ข้าพเจ้า", "ข้าว"]}));
    assert_eq!(r, json!({"replaced": 2, "skipped": 2}));
    assert_eq!(text(&s), "ข้าพเจ้าขอรับรองว่า ฉัน กินข้าวแล้ว ฉันจะไปตลาด");
    assert_eq!(run(&mut s, "edit.replaceAll", json!({"text": "ข้า", "with": "ฉัน", "except": null})), json!({"replaced": 2}));
    assert!(s.run("edit.find", &json!({"text": "ข้า", "except": 5})).is_err());
}

#[test]
fn whole_thai_words_follow_the_dictionary() {
    let mut s = Session::new(doc4me_doc::Document::from_text(KHA));
    assert_eq!(run(&mut s, "edit.find", json!({"text": "ข้า", "thaiWords": true}))["count"], 2);
    assert_eq!(run(&mut s, "edit.find", json!({"text": "ข้า", "thaiWords": false}))["count"], 4);
}

fn labels(s: &mut Session) -> Vec<String> {
    let l = s.layout();
    let items = l.pages.iter().flat_map(|p| &p.items);
    items
        .filter_map(|i| if let doc4me_layout::Placed::Lines { para, l0: 0, .. } = i { para.label.as_ref().map(|lb| lb.text.clone()) } else { None })
        .collect()
}

#[test]
fn a_level_changes_its_number_style_and_the_list_its_digits() {
    let mut s = Session::new(doc4me_doc::Document::from_text("a\nb\nc"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "para.multilevel", json!({"kind": "legal"}));
    for level in [1, 2] {
        run(&mut s, "caret.docStart", json!({}));
        for _ in 0..level {
            run(&mut s, "caret.down", json!({}));
        }
        run(&mut s, "para.listLevel", json!({"level": level}));
    }
    run(&mut s, "list.levelStyle", json!({"style": "parenThaiLetters"}));
    assert_eq!(labels(&mut s)[2], "(ก)");
    run(&mut s, "list.levelStyle", json!({"style": "joined"}));
    assert_eq!(labels(&mut s)[2], "1.1.1");
    run(&mut s, "list.levelStyle", json!({"digits": "thai"}));
    assert_eq!(labels(&mut s)[2], "๑.๑.๑");
    run(&mut s, "list.levelStyle", json!({"style": "decimalDot"}));
    assert_eq!(labels(&mut s)[2], "๑.");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(labels(&mut s)[2], "๑.๑.๑");
    assert!(s.run("list.levelStyle", &json!({"style": "nope"})).is_err());
    let mut s = Session::new(doc4me_doc::Document::from_text("a"));
    assert!(s.run("list.levelStyle", &json!({"style": "joined"})).is_err());
}

/// The Thai external letter template (หนังสือภายนอก) opens with its Garuda emblem, its heading
/// lines, the guidance text and the signature block, as a new untitled A4 document.
#[test]
fn the_external_letter_template_opens_with_its_emblem() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "file.new", json!({"template": "external-letter"}));
    let body = text(&s);
    for part in ["ที่ (รหัสหน่วยงาน)", "เรื่อง", "เรียน", "อ้างถึง", "สิ่งที่ส่งมาด้วย", "(ภาคเหตุ)", "(ภาคความประสงค์)", "(ภาคสรุป)", "ขอแสดงความนับถือ", "ตำแหน่งผู้จัดทำ"]
    {
        assert!(body.contains(part), "{part} in the external letter");
    }
    assert_eq!(s.doc.media.len(), 1, "the Garuda emblem");
    assert!(s.path.is_none() && !s.dirty);
    assert_eq!((s.doc.last_section.page_w.round(), s.doc.last_section.page_h.round()), (595.0, 842.0), "A4");
    assert!(crate::sample::TEMPLATE_IDS.contains(&"external-letter"));
}

// Objects and pictures: `cmd/object_sets.rs`.

/// Three 80 × 40 rectangles at (100, 100), (250, 160) and (420, 130) on a blank page.
fn three_rectangles() -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    for (i, (x, y)) in [(100, 100), (250, 160), (420, 130)].into_iter().enumerate() {
        if i > 0 {
            s.run("select.collapse", &json!({"end": true})).unwrap();
        }
        s.run("insert.shape", &json!({"kind": "rectangle", "width": 80, "height": 40})).unwrap();
        s.run("arrange.bounds", &json!({"x": x, "y": y})).unwrap();
    }
    s
}

/// Each object's frame on the page, in Selection Pane order.
fn frames(s: &mut Session) -> Vec<doc4me_geom::Rect> {
    let list: Vec<Pos> = all_objects(s).into_iter().map(|(p, _)| p).collect();
    let layout = s.layout();
    list.iter().map(|p| layout.object(p, 0).unwrap().rect).collect()
}

fn pick_all(s: &mut Session, n: u64) {
    s.run("select.collapse", &json!({})).unwrap();
    s.run("select.objects", &json!({"index": 0})).unwrap();
    for i in 1..n {
        s.run("select.addObject", &json!({"index": i})).unwrap();
    }
}

fn back_text(p: &doc4me_doc::Part) -> String {
    p.blocks
        .iter()
        .filter_map(|b| match b.as_ref() {
            doc4me_doc::Block::Para(q) => Some(q.plain_text().to_string()),
            _ => None,
        })
        .collect()
}

/// Add Text: any shape but a line takes text, centred; typing goes into it, it lays out
/// inside the shape and saves as the shape's text; a second Add Text reuses the story.
#[test]
fn shapes_take_text() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.shape", &json!({"kind": "ellipse"})).unwrap();
    let (pos, _) = object_selection(&s).map(|(p, o)| (p, o.clone())).expect("the new shape is selected");
    let story = s.run("shape.addText", &json!({})).unwrap()["story"].as_u64().unwrap() as u32;
    assert_eq!(s.sel.focus.story, StoryRef::Part(story), "the caret is in the shape's text");
    s.run("text.insert", &json!({"text": "สวัสดี"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Part(story)).trim(), "สวัสดี");
    let o = s.doc.para_at(&pos).unwrap().object_at(pos.off).unwrap().clone();
    assert!(matches!(o, InlineObject::Shape { kind: doc4me_doc::para::ShapeKind::Ellipse, story: Some(id), .. } if id == story), "{o:?}");
    assert_eq!(s.doc.parts.get(&story).map(|p| p.body.anchor), Some(VAlign::Center));
    assert!(s.layout().text_box(story, 0).is_some(), "its text is laid out in the shape");
    // Again on the selected shape: the same story, caret at its end.
    s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos.clone() } };
    assert_eq!(s.run("shape.addText", &json!({})).unwrap()["story"].as_u64(), Some(u64::from(story)));
    // Saved and read back, the ellipse keeps its text.
    let bytes = doc4me_docx::write(&s.doc).unwrap();
    let back = doc4me_docx::read(&bytes).unwrap();
    assert!(back.parts.values().any(|p| p.kind == doc4me_doc::PartKind::TextBox && back_text(p).contains("สวัสดี")));
    // A line takes none.
    s.run("insert.shape", &json!({"kind": "line"})).unwrap();
    assert!(s.run("shape.addText", &json!({})).is_err());
}

/// Delete in the Selection pane takes out every selected object as one edit, and no locked one.
#[test]
fn object_delete_takes_out_every_selected_object() {
    let mut s = three_rectangles();
    let count = |s: &Session| all_objects(s).len();
    assert_eq!(count(&s), 3);
    s.run("select.objects", &json!({"index": 2})).unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("object.delete", &json!({})).unwrap();
    assert_eq!((count(&s), s.also_selected.len()), (1, 0));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(count(&s), 3, "one undo step");
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("shape.lock", &json!({"locked": true})).unwrap();
    s.run("select.addObject", &json!({"index": 1})).unwrap();
    assert!(s.run("object.delete", &json!({})).is_err(), "one of them is locked");
    assert_eq!(count(&s), 3);
}

/// Align with several objects picked lines them up with each other (Word's Align
/// Selected Objects), each side and the middles, in one undo step.
#[test]
fn align_lines_picked_objects_up_with_each_other() {
    let mut s = three_rectangles();
    let before = frames(&mut s);
    pick_all(&mut s, 3);
    s.run("arrange.alignObjects", &json!({"value": "top"})).unwrap();
    let ys: Vec<f32> = frames(&mut s).iter().map(|r| r.y).collect();
    assert!(ys.iter().all(|y| (y - before[0].y).abs() < 0.5), "all at the topmost: {ys:?}");
    let xs: Vec<f32> = frames(&mut s).iter().map(|r| r.x).collect();
    assert!(xs.iter().zip(&before).all(|(x, b)| (x - b.x).abs() < 0.5), "Align Top leaves x alone: {xs:?}");
    s.run("arrange.alignObjects", &json!({"value": "right"})).unwrap();
    let right = before[2].x + before[2].w;
    let now = frames(&mut s);
    assert!(now.iter().all(|r| (r.x + r.w - right).abs() < 0.5), "all at the rightmost edge {right}: {now:?} (before {before:?})");
    // Same widths: already centred on each other, so nothing changes and no undo step is made.
    s.run("arrange.alignObjects", &json!({"value": "center"})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    let back = frames(&mut s);
    assert!(back.iter().zip(&before).all(|(r, b)| (r.x - b.x).abs() < 0.5), "one undo step: {back:?}");
    pick_all(&mut s, 3);
    s.run("arrange.alignObjects", &json!({"value": "middle"})).unwrap();
    let mid = frames(&mut s).iter().map(|r| r.y + r.h / 2.0).collect::<Vec<_>>();
    assert!(mid.iter().all(|m| (m - mid[0]).abs() < 0.5), "{mid:?}");
}

/// Distribute spaces three or more picked objects evenly between the outer two, or
/// across the margins.
#[test]
fn distribute_spaces_picked_objects_evenly() {
    let mut s = three_rectangles();
    pick_all(&mut s, 2);
    assert!(s.run("arrange.distribute", &json!({"direction": "horizontal"})).is_err(), "two objects: nothing to distribute");
    pick_all(&mut s, 3);
    let before = frames(&mut s);
    s.run("arrange.distribute", &json!({"direction": "vertical"})).unwrap();
    let r = frames(&mut s);
    // Sorted by middle: 100 (#0), 130 (#2), 160 (#1); outer two stay, the middle one centres.
    assert!((r[0].y - before[0].y).abs() < 0.5 && (r[1].y - before[1].y).abs() < 0.5);
    assert!((r[2].y - 130.0 - (r[0].y - 100.0)).abs() < 0.5, "already even: {r:?}");
    s.run("arrange.alignObjects", &json!({"value": "top"})).unwrap();
    s.run("arrange.distribute", &json!({"direction": "horizontal", "to": "margin"})).unwrap();
    let sect = crate::cmd::page::sect(&s);
    let r = frames(&mut s);
    let x0 = sect.page_w - sect.margin_right - sect.text_width();
    assert!((r[0].x - x0).abs() < 0.5, "first at the left margin: {r:?}");
    assert!((r[2].x + r[2].w - (sect.page_w - sect.margin_right)).abs() < 0.5, "last at the right margin: {r:?}");
    let gaps = [r[1].x - (r[0].x + r[0].w), r[2].x - (r[1].x + r[1].w)];
    assert!((gaps[0] - gaps[1]).abs() < 0.5, "{gaps:?}");
}

#[test]
fn compress_pictures_downsamples_and_crops() {
    let mut s = Session::new(doc4me_doc::Document::new());
    // A noisy 800 × 400 PNG shown at 72 × 36 pt (1 × 0.5 in): at 150 ppi needs 150 × 75 px.
    let img = image::RgbImage::from_fn(800, 400, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x ^ y) % 256) as u8]));
    let mut raw = Vec::new();
    image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut raw), image::ImageFormat::Png).unwrap();
    let data = crate::cmd::insert::base64_encode(&raw);
    s.run("insert.picture", &json!({"data": data, "width": 72, "height": 36})).unwrap();
    s.run("picture.crop", &json!({"left": 0.25, "right": 0.25})).unwrap();
    let r = s.run("picture.compress", &json!({"ppi": 150, "deleteCropped": true})).unwrap();
    assert_eq!(r["pictures"], 1);
    assert!(r["after"].as_u64().unwrap() < r["before"].as_u64().unwrap(), "compressed smaller: {r}");
    assert!(!doc4me_docx::write(&s.doc).unwrap().windows(raw.len()).any(|w| w == raw), "the original is not saved");
    let (_, InlineObject::Image { media, crop, .. }) = selected(&s).unwrap() else { panic!("expected image") };
    assert_eq!(crop, [0.0; 4], "cropped area was deleted");
    let out = image::load_from_memory(s.doc.media.get(&media).unwrap()).unwrap();
    assert_eq!((out.width(), out.height()), (150, 150), "downsampled cropped 400x400 square to 150 ppi");
    // Invalid PPI is rejected cleanly.
    assert!(s.run("picture.compress", &json!({"ppi": 5})).is_err());
}

/// With `keepScale` a crop trims the picture instead of squeezing it, and taking the crop off
/// brings the size back; a floating picture's visible part stays in place.
#[test]
fn a_crop_keeping_the_scale_sizes_the_picture() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let data = crate::cmd::insert::base64_encode(&gray(20, 10));
    s.run("insert.picture", &json!({"data": data})).unwrap();
    s.run("picture.size", &json!({"width": 200.0, "height": 100.0, "lockAspect": false})).unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    let at = |s: &Session| match selected(s) {
        Some((_, InlineObject::Image { w, h, float, .. })) => [w, h, float.x, float.y],
        other => panic!("expected image, got {other:?}"),
    };
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-2);
    let [_, _, x, y] = at(&s);
    s.run("picture.crop", &json!({"left": 0.5, "bottom": 0.8, "keepScale": true})).unwrap();
    assert!(near(at(&s), [100.0, 20.0, x + 100.0, y]), "{:?}", at(&s));
    s.run("picture.crop", &json!({"left": 0.5, "right": 0.25, "bottom": 0.8, "keepScale": true})).unwrap();
    assert!(near(at(&s), [50.0, 20.0, x + 100.0, y]), "{:?}", at(&s));
    s.run("picture.crop", &json!({"keepScale": true})).unwrap();
    assert!(near(at(&s), [200.0, 100.0, x, y]), "{:?}", at(&s));
}

fn gray(w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::new();
    image::DynamicImage::new_rgb8(w, h).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    b
}

/// Compressing to a resolution reaches pictures in tables and headers too, `maxPixels` keeps its
/// own way, and a picture that is small enough stays as it is.
#[test]
fn compress_every_picture_of_the_document() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    let img = image::RgbImage::from_fn(300, 300, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x ^ y) % 256) as u8]));
    let mut raw = Vec::new();
    image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut raw), image::ImageFormat::Png).unwrap();
    run(&mut s, "insert.picture", json!({"data": crate::cmd::insert::base64_encode(&raw), "width": 72, "height": 72}));
    let r = run(&mut s, "picture.compress", json!({"ppi": 96, "all": true}));
    assert_eq!(r["pictures"], 1, "{r}");
    assert_eq!(run(&mut s, "picture.compress", json!({"ppi": 96, "all": true}))["pictures"], 0, "nothing left to take");
    run(&mut s, "edit.undo", json!({}));
}

/// Update page numbers only: the entries keep what was typed
/// into them and take the page their heading is on now, with and without hyperlinks (PAGEREF).
#[test]
fn update_toc_pages_keeps_entry_text() {
    for hyperlinks in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::new());
        run(&mut s, "document.setText", json!({"text": "Alpha\nBeta"}));
        for i in 0..2 {
            run(&mut s, "caret.set", json!({"pos": Pos::body(i, 0)}));
            run(&mut s, "styles.apply", json!({"style": "Heading 1"}));
        }
        run(&mut s, "caret.docStart", json!({}));
        run(&mut s, "references.toc", json!({"levels": 1, "hyperlinks": hyperlinks}));
        let t = text(&s);
        assert!(t.contains("Beta\t1"), "{hyperlinks}: {t}");
        // Type into the first entry, then push Beta onto page 2.
        let (start, _) = toc_range(&s).unwrap();
        let first = (start + 1..s.doc.body.len()).find(|i| text_of(&s, *i).starts_with("Alpha")).unwrap();
        run(&mut s, "caret.set", json!({"pos": Pos::body(first, 0)}));
        run(&mut s, "text.insert", json!({"text": "Chapter "}));
        let beta = s
            .doc
            .body
            .iter()
            .position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("Heading1") && p.plain_text().contains("Beta")))
            .unwrap();
        let off = s.doc.body[beta].as_para().unwrap().text.find("Beta").unwrap();
        run(&mut s, "caret.set", json!({"pos": Pos::body(beta, off)}));
        run(&mut s, "insert.pageBreak", json!({}));
        run(&mut s, "references.updateTocPages", json!({}));
        let t = text(&s);
        assert!(t.contains("Chapter Alpha\t1"), "{hyperlinks}: typed text kept: {t}");
        assert!(t.contains("Beta\t2"), "{hyperlinks}: new page: {t}");
        // Update Entire Table drops the typed text.
        run(&mut s, "references.updateToc", json!({}));
        let t = text(&s);
        assert!(!t.contains("Chapter"), "{hyperlinks}: {t}");
        assert!(t.contains("Beta\t2"), "{hyperlinks}: {t}");
    }
}

///  the caret in a caption finds it; Remove Caption
/// takes it out and Update Numbering numbers the rest again.
#[test]
fn caption_at_caret_removes_and_renumbers() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "document.setText", json!({"text": "หนึ่ง\nสอง"}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    run(&mut s, "references.caption", json!({"label": "ภาพที่", "text": "แรก"}));
    run(&mut s, "caret.set", json!({"pos": Pos::body(2, 0)}));
    run(&mut s, "references.caption", json!({"label": "ภาพที่", "text": "ที่สอง"}));
    run(&mut s, "references.updateCaptionNumbers", json!({}));
    assert!(text(&s).contains("ภาพที่ 2: ที่สอง"), "{}", text(&s));
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
    assert!(crate::cmd::references::caption_at_caret(&s).is_none(), "body text is not a caption");
    run(&mut s, "caret.set", json!({"pos": Pos::body(1, 2)}));
    assert_eq!(crate::cmd::references::caption_at_caret(&s), Some((1, "ภาพที่".to_string())));
    run(&mut s, "references.removeCaption", json!({}));
    assert!(!text(&s).contains("แรก"), "{}", text(&s));
    run(&mut s, "references.updateCaptionNumbers", json!({}));
    assert!(text(&s).contains("ภาพที่ 1: ที่สอง"), "{}", text(&s));
}

fn text_of(s: &Session, i: usize) -> String {
    s.doc.body.get(i).and_then(|b| b.as_para()).map(|p| p.plain_text()).unwrap_or_default()
}

/// The menu on a table of figures or tables: found from any of
/// its blocks; Update Page Numbers Only keeps text typed into an entry, Update rebuilds only
/// that list, Remove takes the whole list out.
#[test]
fn the_list_at_the_caret_updates_and_removes() {
    let mut s = Session::new(doc4me_doc::Document::from_text("เตาเผา\nตาราง\nท้าย"));
    s.run("select.text", &json!({"text": "เตาเผา"})).unwrap();
    s.run("references.caption", &json!({"label": THAI_FIGURE, "text": "เตาเผา"})).unwrap();
    s.run("select.text", &json!({"text": "ตาราง"})).unwrap();
    s.run("references.caption", &json!({"label": THAI_TABLE, "text": "ราคา"})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("references.tableOfFigures", &json!({"label": THAI_FIGURE})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    assert!(s.run("references.updateListHere", &json!({})).is_err(), "the caret is not in a list");
    let entry = |s: &Session, label: &str| {
        s.doc
            .body
            .iter()
            .position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some(ENTRY_STYLE) && p.plain_text().contains(label)))
            .unwrap()
    };
    let fig = entry(&s, THAI_FIGURE);
    s.run("caret.set", &json!({"pos": Pos::body(fig, 0)})).unwrap();
    let (start, end, _) = caption_list_at_caret(&s).unwrap();
    assert!((start..=end).contains(&fig));
    s.run("text.insert", &json!({"text": "(แก้) "})).unwrap();
    // Push the figure caption onto page 2.
    let cap = s.doc.body.iter().rposition(|b| b.as_para().is_some_and(|p| p.plain_text().starts_with(THAI_FIGURE))).unwrap();
    s.run("caret.set", &json!({"pos": Pos::body(cap, 0)})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    let fig = entry(&s, THAI_FIGURE);
    s.run("caret.set", &json!({"pos": Pos::body(fig, 0)})).unwrap();
    s.run("references.updateListHere", &json!({"pagesOnly": true})).unwrap();
    let line = s.doc.body[entry(&s, THAI_FIGURE)].as_para().unwrap().plain_text();
    assert!(line.starts_with("(แก้) ") && line.ends_with("\t2"), "{line:?}");
    s.run("references.updateListHere", &json!({})).unwrap();
    let line = s.doc.body[entry(&s, THAI_FIGURE)].as_para().unwrap().plain_text();
    assert!(!line.contains("(แก้)") && line.ends_with("\t2"), "{line:?}");
    s.run("caret.set", &json!({"pos": Pos::body(entry(&s, THAI_FIGURE), 0)})).unwrap();
    s.run("references.removeListHere", &json!({})).unwrap();
    assert!(s.doc.body.iter().all(|b| b.as_para().is_none_or(|p| list_kind(p).is_none() && p.props.style.as_deref() != Some(ENTRY_STYLE))));
}

/// Book Pages is Multiple Pages with the cover alone; any other zoom leaves it.
#[test]
fn book_pages_is_left_by_any_other_zoom() {
    let mut s = Session::new(doc4me_doc::Document::new());
    for leave in ["view.multiplePages", "view.zoom100", "view.onePage", "view.vertical", "view.sideToSide", "view.zoomIn"] {
        run(&mut s, "view.bookPages", json!({}));
        assert!(s.view.multi_page && s.view.book_pages && s.view.fit == "multiplePages");
        run(&mut s, leave, json!({}));
        assert!(!s.view.book_pages, "{leave}");
    }
}

/// Both rulers show as before; each can be turned off on its own, unticking the last hides them,
/// and the Ruler box shows both again when neither is chosen.
#[test]
fn each_ruler_can_be_shown_alone() {
    let mut s = Session::new(doc4me_doc::Document::new());
    assert!(s.view.ruler && s.view.ruler_horizontal && s.view.ruler_vertical);
    run(&mut s, "view.rulerHorizontal", json!({"value": false}));
    assert!(s.view.ruler && s.view.ruler_vertical && !s.view.ruler_horizontal, "only the vertical ruler");
    run(&mut s, "view.ruler", json!({}));
    run(&mut s, "view.ruler", json!({}));
    assert!(s.view.ruler && !s.view.ruler_horizontal, "the Ruler box keeps the choice");
    run(&mut s, "view.rulerVertical", json!({}));
    assert!(!s.view.ruler, "unticking the last ruler hides them");
    run(&mut s, "view.ruler", json!({}));
    assert!(s.view.ruler && s.view.ruler_horizontal && s.view.ruler_vertical, "both again");
    run(&mut s, "view.ruler", json!({}));
    run(&mut s, "view.rulerVertical", json!({"value": true}));
    assert!(s.view.ruler && s.view.ruler_vertical && !s.view.ruler_horizontal, "ticked while hidden: that one alone");
}

/// A captioned table of `rows` rows, each 30 pt: three hold well over a page.
fn captioned_table(caption: &str, rows: usize) -> Session {
    let mut s = Session::new(doc4me_doc::Document::from_text(&format!("{caption}\n")));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.table", &json!({"rows": rows, "cols": 2})).unwrap();
    for (i, b) in s.doc.body.iter_mut().enumerate() {
        if let doc4me_doc::Block::Table(t) = std::sync::Arc::make_mut(b) {
            for r in &mut t.rows {
                r.props.height = Some(30.0);
            }
            let path = doc4me_doc::Path(vec![i as u32, 0, 0, 0]);
            s.sel = crate::Selection::caret(Pos { story: StoryRef::Body, path, off: 0 });
        }
    }
    s.touch();
    s
}

/// How long the text is that stands on each page outside the document's own stories.
fn repeated(s: &mut Session) -> Vec<usize> {
    let l = s.layout();
    l.pages
        .iter()
        .map(|p| {
            p.items
                .iter()
                .filter_map(|it| match it {
                    doc4me_layout::Placed::Lines { story, para, .. } if *story == doc4me_layout::DECOR_STORY => Some(para.text_len),
                    _ => None,
                })
                .sum()
        })
        .collect()
}

/// A table that runs on says its caption again over each further page when asked to, above its
/// repeated header rows; off (the default) nothing changes.
#[test]
fn a_caption_goes_on_with_its_table() {
    let mut s = captioned_table("ตารางที่ 1 ผลการทดลอง", 60);
    let plain = s.layout().pages.len();
    assert!(plain >= 3, "{plain}");
    assert!(repeated(&mut s).iter().all(|n| *n == 0), "off by default");
    s.run("table.continuedCaption", &json!({})).unwrap();
    let on = repeated(&mut s);
    assert_eq!(on[0], 0);
    assert!(on[1..].iter().filter(|n| **n > 0).count() >= 2 && on[1] == "ตารางที่ 1 (ต่อ)".len(), "{on:?}");
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    assert_eq!(repeated(&mut Session::new(back)), on, "kept in .docx");
    // No row is lost or drawn into the bottom margin.
    let l = s.layout();
    let rows =
        |l: &doc4me_layout::DocLayout| l.pages.iter().flat_map(|p| &p.items).filter(|i| matches!(i, doc4me_layout::Placed::Cell { .. })).count();
    assert_eq!(rows(&l), 120);
    assert!(l.pages.iter().all(|p| p.items.iter().all(|i| !matches!(i, doc4me_layout::Placed::Cell { rect, .. } if rect.bottom() > p.h - 70.0))));
    s.run("table.continuedCaption", &json!({"suffix": "(หน้าถัดไป)"})).unwrap();
    assert_eq!(repeated(&mut s)[1], "ตารางที่ 1 (หน้าถัดไป)".len());
    s.run("table.continuedCaption", &json!({})).unwrap();
    assert_eq!(s.layout().pages.len(), plain);
    assert!(repeated(&mut s).iter().all(|n| *n == 0));
    let bytes = doc4me_docx::write(&s.doc).unwrap();
    assert!(!bytes.windows(15).any(|w| w == b"doc4meContinued"));
    // An English caption gets English words; a table without one gets none.
    let mut s = captioned_table("Table 2.1: Results", 60);
    s.run("table.continuedCaption", &json!({"value": true})).unwrap();
    assert_eq!(repeated(&mut s)[1], "Table 2.1 (continued)".len());
    let mut s = captioned_table("Some words", 60);
    s.run("table.continuedCaption", &json!({"value": true})).unwrap();
    assert!(repeated(&mut s).iter().all(|n| *n == 0));
    s.run("caret.docStart", &json!({})).unwrap();
    assert!(s.run("table.continuedCaption", &json!({})).is_err(), "the caret is not in the table");
}

/// Thai vowels and tone marks typed over another: only with the option on.
#[test]
fn thai_marks_replace_only_when_asked() {
    let typed = |on: bool, keys: &str| {
        let mut s = Session::new(doc4me_doc::Document::new());
        if on {
            s.run("tools.autocorrect", &json!({"thaiMarks": true})).unwrap();
        }
        for k in keys.chars() {
            s.run("text.insert", &json!({"text": k.to_string()})).unwrap();
        }
        s.doc.plain_text(StoryRef::Body).trim_end().to_string()
    };
    assert_eq!(typed(false, "อิีื"), "อิีื", "as before");
    assert_eq!(typed(true, "อิีื"), "อื");
    assert_eq!(typed(true, "ก่์ ก่ิ พิมพ์์"), "ก์ กิ่ พิมพ์");
    assert_eq!(typed(true, "สวัสดีครับ น้ำ ที่นี่"), "สวัสดีครับ น้ำ ที่นี่");
}

#[test]
fn text_from_file_takes_the_file_itself() {
    let mut s = Session::new(doc4me_doc::Document::new());
    let data = crate::cmd::insert::base64_encode("หนึ่ง\nสอง".as_bytes());
    s.run("insert.textFromFile", &json!({"data": data})).unwrap();
    assert!(s.doc.plain_text(StoryRef::Body).contains("หนึ่ง\nสอง"));
    assert!(s.run("insert.textFromFile", &json!({"data": "%%%"})).is_err());
    assert!(s.run("insert.textFromFile", &json!({})).is_err());
}

/// A cell's diagonals: on for the selected cells, off again when all have them, gone with
/// `none`, kept in the file, and never turning the cell's other lines off.
#[test]
fn diagonal_cell_borders_toggle_save_and_draw() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let cell = |s: &Session, r: usize, c: usize| {
        let (path, ..) = s.sel.focus.path.cell().expect("in a table");
        s.doc.table(StoryRef::Body, &path).unwrap().rows[r].cells[c].props.clone()
    };
    let edges = cell(&s, 0, 0).borders;
    run(&mut s, "table.borders", json!({"kind": "diagDown", "color": "FF0000"}));
    run(&mut s, "table.borders", json!({"kind": "diagUp", "style": "double"}));
    let first = cell(&s, 0, 0);
    assert_eq!(first.diag_down.and_then(|b| b.color), Some(doc4me_doc::Rgb(255, 0, 0)));
    assert!(first.diag_up.is_some() && first.borders == edges);
    assert!(cell(&s, 0, 1).diag_down.is_none(), "only the caret's cell");

    let bytes = doc4me_docx::write(&s.doc).unwrap();
    let back = doc4me_docx::read(&bytes).unwrap();
    let (path, ..) = s.sel.focus.path.cell().unwrap();
    let again = back.table(StoryRef::Body, &path).unwrap();
    let saved = &again.rows[0].cells[0].props;
    assert_eq!((saved.diag_down, saved.diag_up), (first.diag_down, first.diag_up));

    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "table.borders", json!({"kind": "diagDown"}));
    assert!(cell(&s, 1, 1).diag_down.is_some(), "one cell lacked it, so all get it");
    run(&mut s, "table.borders", json!({"kind": "diagDown"}));
    assert!(cell(&s, 0, 0).diag_down.is_none() && cell(&s, 0, 0).diag_up.is_some());
    run(&mut s, "table.borders", json!({"kind": "none"}));
    assert!(cell(&s, 0, 0).diag_up.is_none());
}

/// The numbering of Thai official documents, level by level, and the numbers in brackets.
#[test]
fn thai_list_kinds_number_as_they_say() {
    use doc4me_doc::numbering::{Counters, ListKind, Numbering};
    let labels = |kind: &str| -> Vec<String> {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::parse(kind).unwrap());
        let mut c = Counters::default();
        (0..5).filter_map(|level| c.next_label(&n, id, level).map(|l| l.0.to_string())).collect()
    };
    assert_eq!(labels("hierarchical"), ["1.", "1.1", "1.1.1", "(ก)", "(1)"]);
    assert_eq!(labels("thaiHierarchical"), ["๑.", "๑.๑", "๑.๑.๑", "(ก)", "(๑)"]);
    assert_eq!(labels("thaiLegal")[..3], ["๑.", "๑.๑.", "๑.๑.๑."]);
    assert_eq!(labels("thaiOutline")[..4], ["๑.", "ก.", "(๑)", "(ก)"]);
    assert_eq!(labels("parenDecimal")[0], "(1)");
    assert_eq!(labels("parenThaiNumbers")[0], "(๑)");
    assert_eq!(labels("parenThaiLetters")[0], "(ก)");
    // Letters past the thirtieth round start over, as Word writes them.
    assert_eq!(doc4me_doc::section::thai_letters(2001), "ล".repeat(19));
    assert!(doc4me_doc::section::thai_letters(u32::MAX).chars().count() <= 30);
}

/// Every diagram layout goes in, draws something inside its frame, and comes back from the file.
#[test]
fn every_smart_art_layout_inserts_and_reopens() {
    use doc4me_doc::smart_art::SmartArtLayout;
    for layout in SmartArtLayout::ALL {
        let mut s = Session::new(doc4me_doc::Document::new());
        run(&mut s, "insert.smartArt", json!({"layout": layout.id()}));
        let bytes = doc4me_docx::write(&s.doc).unwrap();
        let mut back = Session::new(doc4me_docx::read(&bytes).unwrap());
        let (pos, _) = all_objects(&back).into_iter().next().unwrap_or_else(|| panic!("{layout:?}: no diagram"));
        back.sel = crate::Selection { anchor: pos.clone(), focus: Pos { off: pos.off + 1, ..pos } };
        let got = crate::cmd::smart_art::selected_smart_art(&back);
        assert_eq!(got.map(|g| g.layout), Some(layout));
        run(&mut back, "smartArt.layout", json!({"layout": "process"}));
    }
}

/// An alignment tab keeps the text after it at the right margin when the margins change.
#[test]
fn an_alignment_tab_follows_the_margin() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "Left"}));
    assert!(s.run("insert.alignmentTab", &json!({"align": "middle"})).is_err());
    run(&mut s, "insert.alignmentTab", json!({"leader": "dot"}));
    run(&mut s, "text.insert", json!({"text": "Right"}));
    let right = |s: &mut Session| {
        let l = s.layout();
        l.caret(&s.sel.focus).expect("a caret").x
    };
    let before = right(&mut s);
    run(&mut s, "layout.margins", json!({"right": 144.0}));
    assert!((before - right(&mut s) - 72.0).abs() < 1.0, "the text moves with the margin");
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    assert!(back.body[0].as_para().unwrap().objects.iter().any(|o| matches!(o, InlineObject::PositionalTab { .. })));
    run(&mut s, "edit.undo", json!({}));
}

/// A chart or diagram made here moves, resizes, wraps and lines up like a picture, drawn again at
/// its new size and kept so in the file; it can't be turned.
#[test]
fn charts_and_diagrams_move_and_resize() {
    for (insert, params) in [("insert.chart", json!({"type": "column"})), ("insert.smartArt", json!({"layout": "gear"}))] {
        let mut s = Session::new(doc4me_doc::Document::new());
        run(&mut s, insert, params);
        run(&mut s, "arrange.wrap", json!({"wrap": "square"}));
        run(&mut s, "arrange.bounds", json!({"page": 0, "x": 150, "y": 200, "width": 180, "height": 120}));
        let moved = |s: &mut Session| {
            let (pos, o) = all_objects(s).into_iter().next().expect("the graphic");
            let InlineObject::Graphic { graphic, .. } = &o else { panic!("{insert}: not a graphic") };
            assert_eq!((graphic.w, graphic.h), (180.0, 120.0), "{insert}: drawn at the new size");
            let hit = s.layout().object(&pos, 0).expect("laid out");
            assert!((hit.rect.x - 150.0).abs() < 1.0 && (hit.rect.y - 200.0).abs() < 1.0, "{insert}: {:?}", hit.rect);
        };
        moved(&mut s);
        run(&mut s, "arrange.bringToFront", json!({}));
        assert!(s.run("arrange.rotate", &json!({"direction": "right"})).is_err(), "{insert}");
        moved(&mut Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap()));
    }
}

/// A recipient list under Thai headings is addressed and greeted in Thai; one under English
/// headings as before, whatever the names.
#[test]
fn a_thai_recipient_list_is_greeted_in_thai() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(
        &mut s,
        "mailings.recipients",
        json!({"csv": "คำนำหน้า,ชื่อ,นามสกุล,ที่อยู่,อำเภอ,จังหวัด,รหัสไปรษณีย์\nนาย,สมชาย,ใจดี,1 ถนนสุขใจ,เมือง,เชียงใหม่,50000\n,,,,,,"}),
    );
    run(&mut s, "mailings.addressBlock", json!({}));
    run(&mut s, "mailings.greetingLine", json!({}));
    run(&mut s, "mailings.preview", json!({"value": true}));
    let text = serde_json::to_string(&s.doc.body).unwrap();
    for part in ["นายสมชาย ใจดี", "1 ถนนสุขใจ", "เมือง, เชียงใหม่ 50000", "เรียน นายสมชาย ใจดี"]
    {
        assert!(text.contains(part), "{part} in {text}");
    }
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "mailings.recipients", json!({"csv": "FirstName,LastName\nสมชาย,ใจดี"}));
    run(&mut s, "mailings.greetingLine", json!({}));
    run(&mut s, "mailings.preview", json!({"value": true}));
    assert!(serde_json::to_string(&s.doc.body).unwrap().contains("Dear สมชาย ใจดี,"));
}

/// Text pasted into every selected cell, where Paste fills the first; one undo step.
#[test]
fn a_copy_pastes_into_every_selected_cell() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    assert!(s.run("edit.pasteIntoCells", &json!({"text": "x"})).is_err(), "no cells are selected");
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "edit.pasteIntoCells", json!({"text": "x"}));
    let texts = |s: &Session| {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("a table");
        let cell = |c: &doc4me_doc::Cell| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect::<Vec<_>>().join("|");
        t.rows.iter().flat_map(|r| &r.cells).map(cell).collect::<Vec<_>>()
    };
    assert_eq!(texts(&s), ["x"; 4]);
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "edit.pasteIntoCells", json!({"text": "ab", "html": "<p>a<b>b</b></p>"}));
    assert_eq!(texts(&s), ["ab"; 4]);
    s.undo();
    assert_eq!(texts(&s), ["x"; 4], "one undo step");
}

/// The copy of commented text has a comment of its own, with its replies: deleting it leaves the
/// original. Part of the commented text takes none along.
#[test]
fn copied_text_brings_a_comment_of_its_own() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "document.setText", json!({"text": "Before noted after\nTarget"}));
    run(&mut s, "select.text", json!({"text": "noted"}));
    let id = run(&mut s, "review.newComment", json!({"text": "original"}))["id"].as_u64().unwrap();
    run(&mut s, "review.reply", json!({"id": id, "text": "agreed"}));
    run(&mut s, "select.text", json!({"text": "noted"}));
    run(&mut s, "edit.copy", json!({}));
    let end = s.doc.end_of(StoryRef::Body);
    run(&mut s, "caret.set", json!({"pos": end}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(s.doc.comments.len(), 4, "the comment and its reply");
    let copy = s.doc.comments.iter().find(|(k, c)| u64::from(**k) != id && c.parent.is_none()).map(|(k, _)| *k).unwrap();
    run(&mut s, "review.deleteComment", json!({"id": copy}));
    assert_eq!(s.doc.comments.len(), 2);
    assert!(s.doc.comments.contains_key(&(id as u32)));
    // A few letters of it: no comment.
    run(&mut s, "select.text", json!({"text": "not"}));
    run(&mut s, "edit.copy", json!({}));
    let end = s.doc.end_of(StoryRef::Body);
    run(&mut s, "caret.set", json!({"pos": end}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(s.doc.comments.len(), 2);
    // To another document, by way of the system clipboard.
    run(&mut s, "select.text", json!({"text": "noted"}));
    run(&mut s, "edit.copy", json!({}));
    let html = crate::clip_transfer::export(&mut s, Default::default()).unwrap().html;
    let mut t = Session::new(doc4me_doc::Document::new());
    run(&mut t, "edit.paste", json!({"text": "noted", "html": html}));
    assert_eq!(t.doc.comments.len(), 2);
}

/// Digits convert in the whole document when asked; otherwise where the caret or selection is.
#[test]
fn digits_convert_in_the_whole_document() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Order 123\nand 45"));
    run(&mut s, "format.thaiDigits", json!({"scope": "document"}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Order \u{0E51}\u{0E52}\u{0E53}\nand \u{0E54}\u{0E55}");
    run(&mut s, "format.arabicDigits", json!({"scope": "document"}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Order 123\nand 45");
    assert!(s.run("format.thaiDigits", &json!({"scope": "page"})).is_err());
}

/// Every column of a table at once, the columns left open sharing the rest; the other table
/// settings that `table.properties` takes.
#[test]
fn table_properties_set_every_column_and_keep_with_next() {
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 3}));
    let table = |s: &Session| s.doc.body.iter().find_map(|b| b.as_table()).unwrap().clone();
    let total: f32 = table(&s).grid.iter().sum();
    run(&mut s, "table.properties", json!({"columnWidths": [50, null, 120.5]}));
    let t = table(&s);
    assert_eq!((t.grid[0], t.grid[2]), (50.0, 120.5));
    assert!((t.grid.iter().sum::<f32>() - total).abs() < 0.01, "as wide as before: {:?}", t.grid);
    assert_eq!(t.rows[1].cells[1].props.width, Some(t.grid[1]));
    run(&mut s, "table.properties", json!({"columnWidths": [50, 80, 120]}));
    assert_eq!(table(&s).grid, [50.0, 80.0, 120.0]);
    assert_eq!(run(&mut s, "table.properties", json!({}))["columnWidths"], json!([50.0, 80.0, 120.0]));
    // Too little room left: the open columns are as narrow as a column gets, never negative.
    run(&mut s, "table.properties", json!({"columnWidths": [1e9, null, null]}));
    assert!(table(&s).grid.iter().all(|w| (6.0..=1584.0).contains(w)), "{:?}", table(&s).grid);
    let before = table(&s);
    for bad in [json!([50, 80]), json!([50, 80, "x"]), json!(50), json!([])] {
        assert!(s.run("table.properties", &json!({"columnWidths": bad})).is_err(), "{bad}");
    }
    for bad in [json!({"cellMargins": 3}), json!({"background": "FF0000"}), json!({"background": {"cell": "nope"}})] {
        assert!(s.run("table.properties", &bad).is_err(), "{bad}");
    }
    assert_eq!(table(&s), before, "a refused change leaves the table alone");

    assert_eq!(run(&mut s, "table.properties", json!({}))["keepWithNext"], false);
    run(
        &mut s,
        "table.properties",
        json!({"keepWithNext": true, "cellMargins": {"left": 3}, "background": {"table": "DDEEFF", "row": "FFFF00", "cell": "00FF00"}}),
    );
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    for t in [table(&s), back.body.iter().find_map(|b| b.as_table()).unwrap().clone()] {
        assert!(crate::cmd::table::keeps_with_next(&t));
        assert_eq!(t.props.cell_margins, Some([0.0, 3.0, 0.0, 5.4]));
        let fill = |r: usize, c: usize| t.rows[r].cells[c].props.shading;
        assert_eq!(t.props.shading, doc4me_doc::Rgb::parse("DDEEFF"));
        assert_eq!((fill(0, 0), fill(0, 1)), (doc4me_doc::Rgb::parse("00FF00"), doc4me_doc::Rgb::parse("FFFF00")));
        assert_eq!(fill(1, 0), None);
    }
    run(&mut s, "table.properties", json!({"keepWithNext": false, "background": {"cell": null}}));
    assert!(!crate::cmd::table::keeps_with_next(&table(&s)));
    assert_eq!(table(&s).rows[0].cells[0].props.shading, None);
    run(&mut s, "edit.undo", json!({}));
    assert!(crate::cmd::table::keeps_with_next(&table(&s)));
}

/// A multilevel list copied to another window keeps its numbers beside a list of that window's own.
#[test]
fn a_multilevel_list_pasted_into_another_window_keeps_its_numbers() {
    let mut s = Session::new(doc4me_doc::Document::from_text("One\nOne.one\nTwo"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "para.multilevel", json!({}));
    run(&mut s, "select.text", json!({"text": "One.one"}));
    run(&mut s, "para.indent", json!({}));
    let want = labels(&mut s);
    assert!(want[1].len() > want[0].len() || want[1] != want[0], "a second level: {want:?}");
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    let clip = crate::clip_transfer::export(&mut s, Default::default()).unwrap();
    let mut t = Session::new(doc4me_doc::Document::from_text("Mine\n"));
    run(&mut t, "para.numbering", json!({}));
    run(&mut t, "caret.docEnd", json!({}));
    run(&mut t, "edit.paste", json!({"text": clip.text, "html": clip.html}));
    let got = labels(&mut t);
    assert_eq!(got[1..=want.len()], want, "{got:?}");
    assert_eq!(got[0], "1.", "the window's own list is untouched");
}

/// The first of several paragraphs pasted from another document keeps its look where a style of
/// that name looks otherwise here, as the ones after it do.
#[test]
fn the_first_pasted_paragraph_keeps_its_style_from_another_document() {
    let mut s = Session::new(doc4me_doc::Document::from_text("One\nTwo"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "para.style", json!({"style": "Heading1"}));
    let id = s.doc.para_at(&Pos::body(0, 0)).unwrap().props.style.clone().unwrap();
    std::sync::Arc::make_mut(&mut s.doc.styles).styles.iter_mut().find(|st| st.id == id).unwrap().para.space_before = Some(77.0);
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    let clip = crate::clip_transfer::export(&mut s, Default::default()).unwrap();
    let mut t = Session::new(doc4me_doc::Document::new());
    run(&mut t, "edit.paste", json!({"text": clip.text, "html": clip.html}));
    let style = |i: usize| t.doc.para_at(&Pos::body(i, 0)).unwrap().props.style.clone();
    assert_eq!(style(0), style(1), "both bring the same style");
}

/// The menu offers Arabic digits only where the selection itself holds a Thai digit that isn't
/// deleted.
#[test]
fn only_a_selection_with_live_thai_digits_has_them() {
    use crate::cmd::format::selection_has_thai_digits as has;
    let mut s = Session::new(Document::from_text("เล่ม ๑๒ จบ\nไม่มี"));
    assert!(!has(&s), "no selection");
    for (text, yes) in [("เล่ม", false), ("๑", true), ("ไม่มี", false)] {
        s.run("select.text", &json!({"text": text})).unwrap();
        assert_eq!(has(&s), yes, "{text}");
    }
    s.run("select.all", &json!({})).unwrap();
    assert!(has(&s));
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.text", &json!({"text": "๑๒"})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    assert!(!has(&s), "deleted ones don't count");
}
