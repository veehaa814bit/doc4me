//! Links that Word writes as `HYPERLINK` fields (`w:fldChar` + `w:instrText`, or
//! `w:fldSimple`) are read as linked text, like a `w:hyperlink`, so Ctrl/⌘+click follows them.
//! Fixtures are hand-written from ECMA-376 Part 1 §17.16 (fields) and §17.16.5.25 (HYPERLINK).

use std::io::Write;

use doc4me_doc::{Document, InlineObject, Paragraph};

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

/// A package whose body is `body`, with an external hyperlink relationship `rId4`.
fn docx(body: &str) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}</w:body></w:document>"#
    );
    zip(&[("_rels/.rels", root.as_bytes()), ("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", rels.as_bytes())])
}

fn para(d: &Document) -> &Paragraph {
    d.body.iter().find_map(|b| b.as_para()).unwrap()
}

/// The link of every character of `p`'s text.
fn links(p: &Paragraph) -> Vec<Option<String>> {
    p.text.char_indices().map(|(i, _)| p.props_of_char(i).link.clone()).collect()
}

fn field(instr: &str, result: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instr} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{result}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

const SEE: &str = r#"<w:r><w:t xml:space="preserve">See </w:t></w:r>"#;
const STYLED: &str = r#"<w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>Example</w:t></w:r>"#;

#[test]
fn a_hyperlink_field_reads_as_linked_text() {
    let d = doc4me_docx::read(&docx(&format!(r#"<w:p>{SEE}{}</w:p>"#, field(r#"HYPERLINK "https://example.com/""#, STYLED)))).unwrap();
    let p = para(&d);
    assert_eq!(p.text, "See Example", "the result is text, not a field object");
    assert!(!p.objects.iter().any(|o| matches!(o, InlineObject::Field { .. })));
    let l = links(p);
    assert!(l[..4].iter().all(Option::is_none));
    assert!(l[4..].iter().all(|x| x.as_deref() == Some("https://example.com/")), "{l:?}");
    assert_eq!(p.props_of_char(4).style.as_deref(), Some("Hyperlink"), "the result keeps its formatting");
}

/// The same link written as `w:hyperlink` (what most Word versions write) reads the same.
#[test]
fn a_hyperlink_element_and_field_read_alike() {
    let el = doc4me_docx::read(&docx(&format!(r#"<w:p>{SEE}<w:hyperlink r:id="rId4" w:history="1">{STYLED}</w:hyperlink></w:p>"#))).unwrap();
    let fld = doc4me_docx::read(&docx(&format!(r#"<w:p>{SEE}{}</w:p>"#, field(r#"HYPERLINK "https://example.com/""#, STYLED)))).unwrap();
    assert_eq!(links(para(&el)), links(para(&fld)));
}

#[test]
fn simple_fields_bookmarks_and_switches() {
    let simple = format!(
        r#"<w:p>{SEE}<w:fldSimple w:instr=" HYPERLINK &quot;mailto:a@example.com&quot; \o &quot;Mail us&quot; ">{STYLED}</w:fldSimple></w:p>"#
    );
    let d = doc4me_docx::read(&docx(&simple)).unwrap();
    assert_eq!(links(para(&d))[4].as_deref(), Some("mailto:a@example.com"));

    let local = format!(r#"<w:p>{SEE}{}</w:p>"#, field(r#"HYPERLINK \l "_Toc123""#, STYLED));
    let d = doc4me_docx::read(&docx(&local)).unwrap();
    assert_eq!(links(para(&d))[4].as_deref(), Some("#_Toc123"));
}

/// The link is written back out and read again unchanged.
#[test]
fn a_hyperlink_field_round_trips_as_a_link() {
    let d = doc4me_docx::read(&docx(&format!(r#"<w:p>{SEE}{}</w:p>"#, field(r#"HYPERLINK "https://example.com/a?b=1""#, STYLED)))).unwrap();
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert_eq!(links(para(&again)), links(para(&d)));
}

/// Fields that aren't hyperlinks, and a HYPERLINK with no result, stay fields.
#[test]
fn other_fields_stay_fields() {
    for (instr, result) in [("PAGE", r#"<w:r><w:t>3</w:t></w:r>"#), ("HYPERLINKS \"x\"", STYLED), ("HYPERLINK \"https://example.com/\"", "")] {
        let d = doc4me_docx::read(&docx(&format!(r#"<w:p>{SEE}{}</w:p>"#, field(instr, result)))).unwrap();
        let p = para(&d);
        assert!(p.objects.iter().any(|o| matches!(o, InlineObject::Field { .. })), "{instr}: {p:?}");
        assert!(links(p).iter().all(Option::is_none), "{instr}");
    }
}

/// A tracked deletion inside a field's result (a formula's result edited by hand) is read as a
/// deletion, not as text of the result, and saved inside the result again.
#[test]
fn a_tracked_deletion_in_a_field_result_is_kept() {
    let who = r#"w:author="Tester" w:date="2026-10-12T00:00:00Z""#;
    let body = format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> =SUM(ABOVE) </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:del w:id="1" {who}><w:r><w:delText>$</w:delText></w:r></w:del><w:r><w:fldChar w:fldCharType="end"/></w:r><w:del w:id="2" {who}><w:r><w:delText>150</w:delText></w:r></w:del></w:p>"#
    );
    let check = |d: &Document| {
        let p = para(d);
        assert_eq!(p.text.replace(doc4me_doc::para::OBJ, ""), "$150");
        assert!(matches!(p.objects.as_slice(), [InlineObject::FieldStart { instr, .. }, InlineObject::FieldEnd] if instr == "=SUM(ABOVE)"));
        assert!(p.run_ranges().filter(|(r, _)| !p.text[r.clone()].contains(doc4me_doc::para::OBJ)).all(|(_, c)| c.del.is_some()));
    };
    let d = doc4me_docx::read(&docx(&body)).unwrap();
    check(&d);
    check(&doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap());
}
