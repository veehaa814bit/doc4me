//! Markup kept from an .odt goes back out with what wasn't edited, until the document inspector
//! removes something.
use crate::craft_zip;
use doc4me_engine::Session;
use doc4me_engine::io::{open_bytes, save_bytes};
use serde_json::json;

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:x="urn:example:x""#;

fn content(s: &Session) -> String {
    let saved = save_bytes("a.odt", &s.doc).unwrap();
    let mut z = craft_zip::Archive::open(&saved, craft_zip::Limits { max_entries: 100, max_total_bytes: 1 << 24 }).unwrap();
    String::from_utf8(z.read("content.xml", 1 << 24).unwrap().unwrap()).unwrap()
}

#[test]
fn unknown_markup_survives_editing_elsewhere_and_goes_with_the_inspector() {
    let xml = format!(
        r#"<office:document-content {NS}><office:body><office:text><text:p x:by="Someone">First</text:p><text:p>Second</text:p></office:text></office:body></office:document-content>"#
    );
    let mut z = craft_zip::Writer::new();
    z.add("mimetype", b"application/vnd.oasis.opendocument.text", craft_zip::Compression::Stored).unwrap();
    z.add("content.xml", xml.as_bytes(), craft_zip::Compression::Deflated).unwrap();
    let mut s = Session::new(open_bytes("a.odt", &z.finish().unwrap()).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " more"})).unwrap();
    let c = content(&s);
    assert!(c.contains(r#"<text:p x:by="Someone">First</text:p>"#) && c.contains("Second more"), "{c}");
    s.run("edit.undo", &json!({})).unwrap();
    assert!(content(&s).contains("x:by"));
    s.run("file.inspect", &json!({"remove": ["properties"]})).unwrap();
    assert!(!content(&s).contains("Someone"));
}
