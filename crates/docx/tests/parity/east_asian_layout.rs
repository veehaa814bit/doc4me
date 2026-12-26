//! East Asian typography settings of a run (`w:eastAsianLayout`, ISO/IEC 29500-1 §17.3.2.10):
//! two lines in one and horizontal in vertical are read and saved again. Fixtures are
//! hand-written from the spec.

use doc4me_doc::props::{CombineBrackets, EastAsianLayout};

fn docx(body: &str, styles: Option<&str>) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    let mut parts = vec![("_rels/.rels", root.to_string()), ("word/document.xml", doc)];
    if let Some(s) = styles {
        parts.push(("word/_rels/document.xml.rels", doc_rels.to_string()));
        parts.push((
            "word/styles.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{s}</w:styles>"#),
        ));
    }
    let mut zw = crate::craft_zip::Writer::new();
    for (name, xml) in &parts {
        zw.add(name, xml.as_bytes(), crate::craft_zip::Compression::Deflated).unwrap();
    }
    zw.finish().unwrap()
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();

    String::from_utf8(z.read(name, 16 << 20).unwrap().unwrap()).unwrap()
}

fn run(text: &str, rpr: &str) -> String {
    format!(r#"<w:r><w:rPr>{rpr}</w:rPr><w:t>{text}</w:t></w:r>"#)
}

#[test]
fn east_asian_layout_is_written_after_lang() {
    // CT_RPr's sequence: … w:lang, w:eastAsianLayout, w:specVanish.
    let body = format!(r#"<w:p>{}</w:p>"#, run("12", r#"<w:eastAsianLayout w:vert="1"/><w:lang w:val="ja-JP"/><w:b/>"#));
    let d = doc4me_docx::read(&docx(&body, None)).unwrap();
    let xml = part(&doc4me_docx::write(&d).unwrap(), "word/document.xml");
    let lang = xml.find("<w:lang ").unwrap();
    let eal = xml.find("<w:eastAsianLayout ").unwrap();
    assert!(lang < eal, "{xml}");
    assert!(xml.contains(r#"<w:eastAsianLayout w:vert="1"/>"#), "{xml}");
}

#[test]
fn a_character_style_keeps_its_east_asian_layout() {
    let styles = r#"<w:style w:type="character" w:styleId="TCY"><w:name w:val="Tate Chu Yoko"/><w:rPr><w:eastAsianLayout w:id="7" w:vert="on"/></w:rPr></w:style>"#;
    let body = format!(r#"<w:p>{}</w:p>"#, run("12", r#"<w:rStyle w:val="TCY"/>"#));
    let d = doc4me_docx::read(&docx(&body, Some(styles))).unwrap();
    let out = doc4me_docx::write(&d).unwrap();
    let xml = part(&out, "word/styles.xml");
    assert!(xml.contains(r#"<w:eastAsianLayout w:id="7" w:vert="1"/>"#), "{xml}");
}
