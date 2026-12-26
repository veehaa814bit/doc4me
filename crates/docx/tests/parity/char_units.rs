//! Indents in character units, common in Chinese documents: ECMA-376 Part 1 §17.3.1.12
//! `w:ind` `w:firstLineChars`, `w:hangingChars`, `w:leftChars` and `w:rightChars`, in hundredths
//! of a character. Fixtures are hand-written.

use doc4me_doc::Document;
use doc4me_doc::props::ParaProps;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = crate::craft_zip::Writer::new();
    for (name, bytes) in entries {
        zw.add(name, bytes, crate::craft_zip::Compression::Deflated).unwrap();
    }
    zw.finish().unwrap()
}

/// A package whose body is `body`.
fn docx(body: &str) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    zip(&[("_rels/.rels", root.as_bytes()), ("word/document.xml", doc.as_bytes())])
}

fn props(d: &Document) -> Vec<ParaProps> {
    d.body.iter().filter_map(|b| b.as_para()).map(|p| p.props.clone()).collect()
}

#[test]
fn adjust_right_indent_is_preserved() {
    let body = r#"<w:p><w:pPr><w:adjustRightInd w:val="0"/><w:snapToGrid w:val="0"/><w:spacing w:after="120"/><w:ind w:right="120"/></w:pPr><w:r><w:t>false</w:t></w:r></w:p>
        <w:p><w:pPr><w:adjustRightInd w:val="1"/></w:pPr><w:r><w:t>true</w:t></w:r></w:p>
        <w:p><w:r><w:t>absent</w:t></w:r></w:p>"#;
    let mut d = doc4me_docx::read(&docx(body)).unwrap();
    assert_eq!(props(&d).iter().map(|p| p.adjust_right_indent).collect::<Vec<_>>(), [Some(false), Some(true), None]);
    for _ in 0..2 {
        let out = doc4me_docx::write(&d).unwrap();
        let mut z = crate::craft_zip::Archive::open(&out, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
        let xml = String::from_utf8(z.read("word/document.xml", 16 << 20).unwrap().unwrap()).unwrap();
        assert!(xml.contains(r#"<w:adjustRightInd w:val="0""#), "explicit false was lost: {xml}");
        assert!(xml.contains("<w:adjustRightInd/>"), "explicit true was lost: {xml}");
        let tags = ["<w:adjustRightInd", "<w:snapToGrid", "<w:spacing", "<w:ind"];
        let pprs = xml.split("<w:pPr>").skip(1).filter_map(|rest| rest.split("</w:pPr>").next()).collect::<Vec<_>>();
        let first = pprs.first().expect("paragraph properties must be present");
        for &tag in &tags {
            assert!(first.contains(tag), "{tag} missing: {xml}");
        }
        for ppr in pprs {
            let order = tags.iter().filter_map(|tag| ppr.find(*tag)).collect::<Vec<_>>();
            assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "paragraph properties are out of schema order: {xml}");
        }
        d = doc4me_docx::read(&out).unwrap();
        assert_eq!(props(&d).iter().map(|p| p.adjust_right_indent).collect::<Vec<_>>(), [Some(false), Some(true), None]);
    }
}
