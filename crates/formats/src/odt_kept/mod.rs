//! Markup kept from an opened .odt: the reader's and writer's own tests (craft-odf, MIT or
//! Apache-2.0), run through Doc4Me's document model.

use std::io::{Cursor, Read, Write};

mod lossless;
mod saves;

pub(crate) const NS_T: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0""#;

fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn package(content: &str, styles: Option<&str>) -> Vec<u8> {
    let mut e: Vec<(&str, &[u8])> = vec![("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", content.as_bytes())];
    e.extend(styles.map(|s| ("styles.xml", s.as_bytes())));
    zip_with(&e)
}

fn entry(bytes: &[u8], name: &str) -> String {
    let mut out = String::new();
    zip::ZipArchive::new(Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

/// One event of a part's markup.
enum Ev {
    Start(String, Vec<(String, String)>),
    End,
    Text(String),
}

/// Whether `xml` reads as XML; `f` of its events as far as it does.
fn read_xml(xml: &[u8], mut f: impl FnMut(Ev)) -> bool {
    use quick_xml::events::{BytesStart, Event};
    let start = |e: &BytesStart| -> Option<(String, Vec<(String, String)>)> {
        let attrs = e.attributes().map(|a| {
            let a = a.ok()?;
            Some((
                String::from_utf8_lossy(a.key.as_ref()).into_owned(),
                quick_xml::escape::unescape(std::str::from_utf8(&a.value).ok()?).ok()?.into_owned(),
            ))
        });
        Some((String::from_utf8_lossy(e.name().as_ref()).into_owned(), attrs.collect::<Option<_>>()?))
    };
    let mut r = quick_xml::Reader::from_reader(xml);
    let mut open = 0usize;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let Some((q, a)) = start(&e) else { return false };
                open += 1;
                f(Ev::Start(q, a));
            }
            Ok(Event::Empty(e)) => {
                let Some((q, a)) = start(&e) else { return false };
                f(Ev::Start(q, a));
                f(Ev::End);
            }
            Ok(Event::End(_)) => {
                open = open.saturating_sub(1);
                f(Ev::End);
            }
            Ok(Event::Text(t)) => f(Ev::Text(String::from_utf8_lossy(&t).into_owned())),
            Ok(Event::Eof) => return open == 0,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

fn events(xml: &[u8], f: impl FnMut(Ev)) {
    read_xml(xml, f);
}

/// A package, read entry by entry.
struct Package<'a>(zip::ZipArchive<Cursor<&'a [u8]>>);

impl<'a> Package<'a> {
    fn open(bytes: &'a [u8]) -> Result<Package<'a>, String> {
        zip::ZipArchive::new(Cursor::new(bytes)).map(Package).map_err(|e| e.to_string())
    }
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Ok(mut f) = self.0.by_name(name) else { return Ok(None) };
        let mut out = Vec::new();
        f.read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(Some(out))
    }
    fn names(&self) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
        self.0.file_names().filter_map(Result::ok)
    }
}

/// With Remove date and time on, comments and tracked changes don't say when they were made.
#[test]
fn a_save_without_dates_says_no_time() {
    let content = format!(
        r#"<office:document-content {NS_T} xmlns:dc="http://purl.org/dc/elements/1.1/"><office:body><office:text><text:p>Hi<office:annotation office:name="1"><dc:creator>Ann</dc:creator><dc:date>2024-05-06T07:08:09</dc:date><text:p>Note</text:p></office:annotation> there</text:p></office:text></office:body></office:document-content>"#
    );
    let file = zip_with(&[("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", content.as_bytes())]);
    let mut d = crate::odt::import(&file).unwrap();
    let dated = |d: &doc4me_doc::Document| entry(&crate::odt::export(d).unwrap(), "content.xml").contains("2024-05-06");
    assert!(dated(&d));
    d.settings.remove_date_time = true;
    assert!(!dated(&d));
    assert!(entry(&crate::odt::export(&d).unwrap(), "content.xml").contains("Ann"), "names stay");
}

/// With Remove personal information on, no name comes back from the file's own markup, its
/// properties, comments or tracked changes.
#[test]
fn a_private_save_names_nobody() {
    let content = format!(
        r#"<office:document-content {NS_T} xmlns:dc="http://purl.org/dc/elements/1.1/"><office:body><office:text><text:p>Hi<office:annotation office:name="1"><dc:creator>Someone Real</dc:creator><text:p>Note</text:p></office:annotation> there</text:p></office:text></office:body></office:document-content>"#
    );
    let meta = r#"<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><office:meta><meta:printed-by>Someone Real</meta:printed-by><meta:initial-creator>Someone Real</meta:initial-creator><dc:creator>Someone Real</dc:creator></office:meta></office:document-meta>"#;
    let file =
        zip_with(&[("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", content.as_bytes()), ("meta.xml", meta.as_bytes())]);
    let mut d = crate::odt::import(&file).unwrap();
    let names = |d: &doc4me_doc::Document| {
        let saved = crate::odt::export(d).unwrap();
        ["content.xml", "styles.xml", "meta.xml"].map(|p| entry(&saved, p).matches("Someone Real").count())
    };
    let open = names(&d);
    assert!(open[0] > 0 && open[2] >= 3, "{open:?}");
    d.settings.remove_personal_info = true;
    assert_eq!(names(&d), [0, 0, 0]);
}
