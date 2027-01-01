//! What was ported from KhianKrub (<https://github.com/chanonss/kruboffice-desktop>, MIT OR Apache-2.0).

use crate::Session;
use doc4me_doc::StoryRef;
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
