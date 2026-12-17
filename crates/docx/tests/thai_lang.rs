//! A document with Thai text names Thai as its complex-script language (`w:docDefaults`
//! `w:lang/@w:bidi`, ECMA-376 Part 1 §17.3.2.20). Without it Word does not lay Thai runs out
//! as Thai: a Thai Distributed paragraph (`w:jc="thaiDistribute"`) shows Thai Distributed in
//! Word's ribbon but spreads only at spaces, like Justify, until the text is pasted again.

use std::io::Read;

use doc4me_doc::props::Align;
use doc4me_doc::{Document, para_block};

const THAI: &str = "ในยามเช้าตรู่ที่สายหมอกสีขาวนวลยังคงลอยอ้อยอิ่งปกคลุมยอดไม้เขียวขจีของผืนป่าดิบชื้น แสงแดดอ่อน";

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn doc(text: &str, align: Align) -> Document {
    let mut d = Document::from_text(text);
    let mut p = d.body[0].as_para().unwrap().clone();
    p.props.align = Some(align);
    d.body = vec![para_block(p)];
    d
}

fn doc_defaults(styles: &str) -> &str {
    let a = styles.find("<w:docDefaults>").unwrap();
    let b = styles.find("</w:docDefaults>").unwrap();
    &styles[a..b]
}

#[test]
fn thai_text_names_thai_as_the_complex_script_language() {
    let out = doc4me_docx::write(&doc(THAI, Align::ThaiDistribute)).unwrap();
    let styles = part(&out, "word/styles.xml");
    assert!(doc_defaults(&styles).contains(r#"w:bidi="th-TH""#), "{styles}");
    assert!(part(&out, "word/document.xml").contains(r#"<w:jc w:val="thaiDistribute"/>"#));
    let back = doc4me_docx::read(&out).unwrap();
    assert_eq!(back.styles.default_chr.lang_bidi.as_deref(), Some("th-TH"));
    assert_eq!(back.body[0].as_para().unwrap().props.align, Some(Align::ThaiDistribute));
    // Saving again writes it once, as read.
    let again = part(&doc4me_docx::write(&back).unwrap(), "word/styles.xml");
    assert_eq!(doc_defaults(&again).matches("w:bidi=").count(), 1, "{again}");
}

#[test]
fn latin_text_adds_no_complex_script_language() {
    let out = doc4me_docx::write(&doc("Plain English text.", Align::Justify)).unwrap();
    let styles = part(&out, "word/styles.xml");
    assert!(!styles.contains("w:bidi="), "{styles}");
    assert_eq!(doc4me_docx::read(&out).unwrap().styles.default_chr.lang_bidi, None);
}

#[test]
fn a_document_with_its_own_complex_script_language_keeps_it() {
    let mut d = doc(THAI, Align::ThaiDistribute);
    std::sync::Arc::make_mut(&mut d.styles).default_chr.lang_bidi = Some("ar-SA".into());
    let styles = part(&doc4me_docx::write(&d).unwrap(), "word/styles.xml");
    assert!(doc_defaults(&styles).contains(r#"w:bidi="ar-SA""#), "{styles}");
    assert!(!styles.contains("th-TH"), "{styles}");
}
