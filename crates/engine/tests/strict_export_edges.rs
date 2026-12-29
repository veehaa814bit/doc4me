//! Strict export: `strict: true` on the PDF and PNG exports refuses an output that would
//! silently lack something, before any byte is written; `file.strictReport` says what.
use doc4me_doc::Document;
use doc4me_engine::{CmdError, Session};
use doc4me_fonts::FontDb;
use serde_json::{Value, json};

/// Code points in unassigned plane 4 that no face of the host covers (as the layout tests find them).
fn uncovered_many(n: usize) -> Vec<char> {
    let db = FontDb::global();
    let primary = doc4me_fonts::word::resolve(&Document::default().settings.minor_font, false, false).face;
    let out: Vec<char> = (0x40000u32..0x4FFF0)
        .filter_map(char::from_u32)
        .filter(|c| {
            !primary.covers(*c) && db.fallback_styled(*c, primary.id(), false, false).is_none() && db.fallback_for(*c, primary.id()).is_none()
        })
        .take(n)
        .collect();
    assert_eq!(out.len(), n, "the host has faces covering all of plane 4");
    out
}

fn uncovered() -> char {
    uncovered_many(1)[0]
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wc-strict-export-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn refused(r: Result<Value, CmdError>) -> String {
    match r {
        Err(CmdError::Failed(m)) => {
            assert!(m.starts_with("strict export: "), "{m}");
            m
        }
        other => panic!("expected a strict refusal, got {other:?}"),
    }
}

#[test]
fn strict_refuses_an_uncovered_character_and_writes_nothing() {
    let c = uncovered();
    let d = dir("refuse");
    let mut s = Session::new(Document::from_text(&format!("a{c}b")));
    let pdf = d.join("out.pdf");
    let png = d.join("out.png");
    let msg = refused(s.run("file.exportPdf", &json!({"path": pdf, "strict": true})));
    assert!(msg.contains(&format!("U+{:04X} (×1)", c as u32)), "{msg}");
    refused(s.run("file.save", &json!({"path": pdf, "strict": true})));
    refused(s.run("file.saveAs", &json!({"path": pdf, "strict": true})));
    refused(s.run("file.exportPng", &json!({"path": png, "strict": true})));
    refused(s.run("file.save", &json!({"path": png, "strict": true})));
    assert!(!pdf.exists() && !png.exists());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_refusal_leaves_an_existing_output_untouched() {
    let c = uncovered();
    let d = dir("keep");
    let pdf = d.join("out.pdf");
    std::fs::write(&pdf, b"previous").unwrap();
    let mut s = Session::new(Document::from_text(&format!("a{c}")));
    refused(s.run("file.exportPdf", &json!({"path": pdf, "strict": true})));
    assert_eq!(std::fs::read(&pdf).unwrap(), b"previous");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_refused_save_leaves_the_stamps_path_and_dirty_flag_alone() {
    let c = uncovered();
    let d = dir("stamp");
    let mut s = Session::new(Document::from_text(&format!("a{c}")));
    s.dirty = true;
    let before = (s.doc.core.modified.clone(), s.doc.core.created.clone(), s.doc.core.revision, s.doc.core.last_modified_by.clone());
    refused(s.run("file.save", &json!({"path": d.join("out.pdf"), "strict": true})));
    let after = (s.doc.core.modified.clone(), s.doc.core.created.clone(), s.doc.core.revision, s.doc.core.last_modified_by.clone());
    assert_eq!(before, after);
    assert!(s.dirty);
    assert_eq!(s.path, None);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn strict_passes_and_writes_when_nothing_is_missing() {
    let d = dir("pass");
    let mut s = Session::new(Document::from_text("Hello, world."));
    for (cmd, file, magic) in [
        ("file.exportPdf", "a.pdf", &b"%PDF-"[..]),
        ("file.save", "b.pdf", &b"%PDF-"[..]),
        ("file.exportPng", "a.png", &b"\x89PNG"[..]),
        ("file.save", "b.png", &b"\x89PNG"[..]),
    ] {
        let path = d.join(file);
        s.run(cmd, &json!({"path": path, "strict": true})).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(magic), "{file}");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn strict_passes_a_document_the_same_pdf_as_without_it() {
    let d = dir("pdfsame");
    let mut s = Session::new(Document::from_text("Plain text"));
    s.run("file.exportPdf", &json!({"path": d.join("a.pdf")})).unwrap();
    s.run("file.exportPdf", &json!({"path": d.join("b.pdf"), "strict": true})).unwrap();
    let (a, b) = (std::fs::read(d.join("a.pdf")).unwrap(), std::fs::read(d.join("b.pdf")).unwrap());
    assert_eq!(a.len(), b.len());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn strict_is_for_pdf_and_png_outputs_only() {
    let d = dir("other");
    let mut s = Session::new(Document::from_text("Hello"));
    for file in ["a.docx", "a.txt", "a.odt", "a.html"] {
        let path = d.join(file);
        let r = s.run("file.save", &json!({"path": path, "strict": true}));
        assert!(matches!(r, Err(CmdError::Params(_))), "{file}: {r:?}");
        assert!(!path.exists(), "{file}");
    }
    let r = s.run("file.exportPng", &json!({"path": d.join("a.jpg"), "strict": true}));
    assert!(matches!(r, Err(CmdError::Params(_))), "{r:?}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn strict_report_has_the_schema_1_shape() {
    let c = uncovered();
    let mut s = Session::new(Document::from_text(&format!("a{c}b{c}")));
    let r = s.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(
        r,
        json!({
            "schema": 1,
            "strict": "failed",
            "missing_glyphs": [{"cp": format!("U+{:04X}", c as u32), "count": 2}],
            "missing_pictures": [],
            "truncated": false,
            "total_missing_glyphs": 1,
            "total_missing_pictures": 0,
            "glyphs_truncated": false,
            "pictures_truncated": false,
            "unidentified_glyphs": 0,
        })
    );
    let png = s.run("file.strictReport", &json!({"page": 1})).unwrap();
    assert_eq!(png, r);
    assert!(matches!(s.run("file.strictReport", &json!({"page": 99})), Err(CmdError::Params(_))));

    let mut ok = Session::new(Document::from_text("fine"));
    let r = ok.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(
        r,
        json!({"schema": 1, "strict": "passed", "missing_glyphs": [], "missing_pictures": [], "truncated": false, "total_missing_glyphs": 0, "total_missing_pictures": 0, "glyphs_truncated": false, "pictures_truncated": false, "unidentified_glyphs": 0})
    );
}

#[test]
fn watermark_text_no_font_can_draw_is_refused_and_latin_passes() {
    let cs = uncovered_many(2);
    let d = dir("watermark");
    let mut s = Session::new(watermark(&cs.iter().collect::<String>()));
    let r = s.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(r["strict"], "failed");
    let cps: Vec<String> = cs.iter().map(|c| format!("U+{:04X}", *c as u32)).collect();
    let got: Vec<String> = r["missing_glyphs"].as_array().unwrap().iter().map(|g| g["cp"].as_str().unwrap().to_string()).collect();
    assert_eq!(got, cps);
    refused(s.run("file.exportPdf", &json!({"path": d.join("w.pdf"), "strict": true})));
    refused(s.run("file.exportPng", &json!({"path": d.join("w.png"), "strict": true})));
    assert!(!d.join("w.pdf").exists() && !d.join("w.png").exists());

    let mut ok = Session::new(watermark("CONFIDENTIAL"));
    assert_eq!(ok.run("file.strictReport", &json!({})).unwrap()["strict"], "passed");
    ok.run("file.exportPdf", &json!({"path": d.join("ok.pdf"), "strict": true})).unwrap();
    ok.run("file.exportPng", &json!({"path": d.join("ok.png"), "strict": true})).unwrap();
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn wordart_text_effects_keep_their_glyphs_in_the_check() {
    let c = uncovered();
    let props = doc4me_doc::CharProps { shadow: Some(true), outline: Some(true), ..Default::default() };
    let mut doc = Document::from_text("");
    doc.body = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&format!("a{c}b"), props))].into_iter().collect();
    let mut s = Session::new(doc);
    let r = s.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(r["missing_glyphs"][0]["cp"], format!("U+{:04X}", c as u32), "{r}");
}

#[test]
fn each_list_says_for_itself_that_it_was_cut() {
    let many = uncovered_many(300);
    let doc = Document::from_text(&many.iter().collect::<String>());
    let mut s = Session::new(doc);
    let r = s.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(r["missing_glyphs"].as_array().unwrap().len(), 256);
    assert_eq!((r["truncated"].clone(), r["glyphs_truncated"].clone(), r["pictures_truncated"].clone()), (json!(true), json!(true), json!(false)));
    assert_eq!((r["total_missing_glyphs"].clone(), r["total_missing_pictures"].clone()), (json!(300), json!(0)));
}

#[test]
fn a_truncated_report_carries_totals_past_the_cap() {
    let many = uncovered_many(300);
    let mut doc = Document::from_text(&many.iter().collect::<String>());
    for n in 0..300 {
        doc.missing_pictures.push(doc4me_doc::MissingPicture {
            part: format!("word/media/gone{n}.png"),
            source_part: "word/document.xml".into(),
            reason: doc4me_doc::MissingPictureReason::MissingPart,
        });
    }
    let mut s = Session::new(doc);
    let r = s.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(r["missing_glyphs"].as_array().unwrap().len(), 256);
    assert_eq!(r["missing_pictures"].as_array().unwrap().len(), 256);
    assert_eq!(r["truncated"], true);
    assert_eq!(r["total_missing_glyphs"], 300);
    assert_eq!(r["total_missing_pictures"], 300);
    assert_eq!(r["missing_pictures"][0]["reason"], "missing_part");
    assert_eq!(r["missing_pictures"][0]["source_part"], "word/document.xml");
}

#[test]
fn strict_off_gives_the_same_png_as_before_even_with_a_missing_character() {
    let c = uncovered();
    let d = dir("pngsame");
    let mut s = Session::new(Document::from_text(&format!("Hello {c}")));
    let png: Vec<Vec<u8>> = [json!({}), json!({"strict": false})]
        .into_iter()
        .enumerate()
        .map(|(i, mut p)| {
            p["path"] = json!(d.join(format!("{i}.png")));
            s.run("file.exportPng", &p).unwrap();
            std::fs::read(d.join(format!("{i}.png"))).unwrap()
        })
        .collect();
    assert!(png[0].starts_with(b"\x89PNG"));
    assert_eq!(png[0], png[1]);
    std::fs::remove_dir_all(d).unwrap();
}

fn watermark(text: &str) -> Document {
    let mut doc = Document::from_text("Hello");
    doc.settings.watermark = Some(doc4me_doc::Watermark { text: text.into(), ..Default::default() });
    doc
}

fn record(function: u16, data: &[u8]) -> Vec<u8> {
    let mut data = data.to_vec();
    if !data.len().is_multiple_of(2) {
        data.push(0);
    }
    let mut out = ((data.len() as u32 + 6) / 2).to_le_bytes().to_vec();
    out.extend(function.to_le_bytes());
    out.extend(data);
    out
}

fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A WMF picture whose one record is `text` in the font `family`.
fn wmf(family: &str, charset: u8, text: &[u8], dx: &[i16]) -> Vec<u8> {
    let mut font = words(&[-20, 0, 0, 0, 400]);
    font.extend([0, 0, 0, charset, 0, 0, 0, 0]);
    font.extend(family.bytes());
    font.push(0);
    let mut run = words(&[20, 10, text.len() as i16, 0]);
    run.extend(text);
    if !text.len().is_multiple_of(2) {
        run.push(0);
    }
    run.extend(words(dx));
    let body = [
        record(0x0103, &words(&[8])),        // MM_ANISOTROPIC
        record(0x020C, &words(&[100, 300])), // SETWINDOWEXT
        record(0x02FB, &font),               // CREATEFONTINDIRECT
        record(0x012D, &words(&[0])),        // SELECTOBJECT
        record(0x0A32, &run),                // EXTTEXTOUT
        record(0, &[]),
    ]
    .concat();
    let mut out = words(&[1, 9, 0x300]);
    out.extend(((18 + body.len()) as u32 / 2).to_le_bytes());
    out.extend(words(&[1]));
    out.extend(0u32.to_le_bytes());
    out.extend(words(&[0]));
    out.extend(body);
    out
}

/// The words in a metafile picture are drawn as text: a character no font has is reported once a
/// placement, and a picture whose words can be drawn passes.
#[test]
fn a_metafile_pictures_words_count_too() {
    let page = |bytes: Vec<u8>| {
        let mut doc = Document::from_text("");
        let media = doc.add_media(bytes, "wmf");
        let mut p = doc4me_doc::Paragraph::new();
        for at in 0..2 {
            let picture = doc4me_doc::InlineObject::Image {
                media: media.clone(),
                w: 150.0,
                h: 50.0,
                alt: String::new(),
                float: Default::default(),
                crop: [0.0; 4],
                ole: None,
                video: None,
            };
            p.insert_object(at * doc4me_doc::para::OBJ.len_utf8(), picture, &Default::default()).unwrap();
        }
        doc.body = vec![doc4me_doc::para_block(p)].into_iter().collect();
        Session::new(doc)
    };
    let mut lacking = page(wmf("Symbol", 2, &[0x80], &[]));
    let r = lacking.run("file.strictReport", &json!({})).unwrap();
    assert_eq!((&r["strict"], &r["missing_glyphs"]), (&json!("failed"), &json!([{"cp": "U+F080", "count": 2}])), "{r}");
    assert_eq!(lacking.run("file.strictReport", &json!({"page": 1})).unwrap(), r);
    let mut drawn = page(wmf("Arial", 0, b"Cell 42", &[]));
    assert_eq!(drawn.run("file.strictReport", &json!({})).unwrap()["strict"], "passed");
}
