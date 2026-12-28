//! A strict export checks the page's own background picture too.
use doc4me_doc::Document;
use doc4me_engine::{CmdError, Session};
use serde_json::{Value, json};

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("doc4me-strict-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn refused(r: Result<Value, CmdError>) -> String {
    match r {
        Err(CmdError::Failed(m)) => {
            assert!(m.starts_with("strict export: ") && !m.contains('{'), "words, not JSON: {m}");
            m
        }
        other => panic!("expected a strict refusal, got {other:?}"),
    }
}

fn garbage_background(d: &mut Document) {
    d.media.insert("bg.bin".into(), std::sync::Arc::new(b"this is not a picture".to_vec()));
    d.settings.page_picture = Some(doc4me_doc::PagePicture { media: "bg.bin".into(), fill_type: "stretch".into(), title: String::new() });
}

#[test]
fn an_undecodable_page_background_picture_is_refused_for_pdf_and_png() {
    let d = dir("background");
    let mut doc = Document::from_text("Hello");
    garbage_background(&mut doc);
    let mut s = Session::new(doc);
    let r = s.run("file.strictReport", &json!({})).unwrap();
    assert_eq!(r["strict"], "failed");
    assert_eq!(r["missing_pictures"][0], json!({"part": "bg.bin", "source_part": "background", "reason": "undecodable"}));
    let msg = refused(s.run("file.exportPdf", &json!({"path": d.join("a.pdf"), "strict": true})));
    assert!(msg.contains("bg.bin (background)"), "{msg}");
    refused(s.run("file.exportPng", &json!({"path": d.join("a.png"), "strict": true})));
    refused(s.run("file.save", &json!({"path": d.join("b.png"), "strict": true})));
    assert!(!d.join("a.pdf").exists() && !d.join("a.png").exists() && !d.join("b.png").exists());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_decodable_page_background_picture_passes() {
    let bytes = png(&image::DynamicImage::from(image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 200, 255, 255])).clone()));
    let mut doc = Document::from_text("Hello");
    doc.media.insert("bg.png".into(), std::sync::Arc::new(bytes));
    doc.settings.page_picture = Some(doc4me_doc::PagePicture { media: "bg.png".into(), fill_type: "stretch".into(), title: String::new() });
    let mut s = Session::new(doc);
    assert_eq!(s.run("file.strictReport", &json!({})).unwrap()["strict"], "passed");
}

#[test]
fn a_picture_wider_than_the_pdf_draws_is_refused_for_pdf_only() {
    // 40000 x 10: past the PDF's decode limit (30000), within what the page raster draws.
    let bytes = png(&image::DynamicImage::from(image::RgbaImage::from_pixel(40_000, 10, image::Rgba([9, 9, 9, 255])).clone()));
    let mut doc = Document::from_text("Hello");
    doc.media.insert("wide.png".into(), std::sync::Arc::new(bytes));
    doc.settings.page_picture = Some(doc4me_doc::PagePicture { media: "wide.png".into(), fill_type: "stretch".into(), title: String::new() });
    let mut s = Session::new(doc);
    assert_eq!(s.run("file.strictReport", &json!({})).unwrap()["strict"], "failed", "PDF");
    assert_eq!(s.run("file.strictReport", &json!({"page": 1})).unwrap()["strict"], "passed", "PNG");
}

fn png(picture: &image::DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
