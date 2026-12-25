//! Which embedded files Open With… may hand to another program: documents, spreadsheets,
//! presentations and plain text in formats that can't hold macros, checked by name and content,
//! because both come from whoever wrote the document. Everything else is only saved.

#[cfg(not(target_arch = "wasm32"))]
use std::io::{Cursor, Read};

/// May a file called `name` holding `bytes` be opened in another program from the document?
pub fn openable(name: &str, bytes: &[u8]) -> bool {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) || name.chars().any(char::is_control) {
        return false;
    }
    let Some((_, ext)) = name.rsplit_once('.') else { return false };
    let ext = ext.to_ascii_lowercase();
    match ext.as_str() {
        "docx" => macro_free_package("wordprocessingml.document.main+xml", bytes),
        "xlsx" => macro_free_package("spreadsheetml.sheet.main+xml", bytes),
        "pptx" => macro_free_package("presentationml.presentation.main+xml", bytes),
        "rtf" => bytes.starts_with(b"{\\rtf"),
        "csv" | "txt" => plain_text(bytes),
        _ => false,
    }
}

/// Text, not a binary file with a text name. SYLK spreadsheets are text too, but can hold macro
/// formulas and are recognised by their content (`ID;`), so they are refused.
fn plain_text(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    let start = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes).trim_ascii_start();
    !bytes.contains(&0) && !start.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(b"ID;"))
}

/// An Office Open XML package whose main part is declared as `kind`, with no macro project, macro
/// sheet or OpenDocument parts. Entry names are stored uncompressed, so the markers are looked for
/// in the raw bytes, which also finds entries the archive's directory leaves out.
#[cfg(not(target_arch = "wasm32"))]
fn macro_free_package(kind: &str, bytes: &[u8]) -> bool {
    const REFUSED: [&[u8]; 6] = [b"vbaProject", b"vbaData", b"macrosheets", b"macroEnabled", b"META-INF/", b"mimetype"];
    if !bytes.starts_with(b"PK\x03\x04") || REFUSED.iter().any(|m| count(bytes, m) > 0) {
        return false;
    }
    main_part_is(kind, bytes) == Some(true)
}

#[cfg(target_arch = "wasm32")]
fn macro_free_package(_: &str, _: &[u8]) -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn count(bytes: &[u8], needle: &[u8]) -> usize {
    bytes.windows(needle.len()).filter(|w| *w == needle).count()
}

#[cfg(not(target_arch = "wasm32"))]
fn main_part_is(kind: &str, bytes: &[u8]) -> Option<bool> {
    const MAX_PART: u64 = 4 << 20;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    // Two entries under one name: programs differ in which one they read.
    if zip.len() > 20_000 || count(bytes, b"PK\x01\x02") != zip.len() {
        return None;
    }
    let mut part = |name: &str| {
        let mut text = String::new();
        let mut entry = zip.by_name(name).ok()?;
        (&mut entry).take(MAX_PART).read_to_string(&mut text).ok()?;
        (u64::try_from(text.len()).ok()? < MAX_PART).then_some(text)
    };
    let rels = elements(&part("_rels/.rels")?)?;
    let types = elements(&part("[Content_Types].xml")?)?;
    let get = |attrs: &[(String, String)], k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    let mut mains = rels.iter().filter(|(n, a)| n == "Relationship" && get(a, "Type").is_some_and(|t| t.ends_with("/officeDocument")));
    let (Some((_, main)), None) = (mains.next(), mains.next()) else { return None };
    if get(main, "TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External")) {
        return None;
    }
    let target = get(main, "Target")?;
    let target = target.trim_start_matches('/');
    part(target)?;
    let declared = |element: &str, key: &str, value: &str| -> Vec<String> {
        types
            .iter()
            .filter(|(n, a)| n == element && get(a, key).is_some_and(|k| k.trim_start_matches('/').eq_ignore_ascii_case(value)))
            .map(|(_, a)| get(a, "ContentType").unwrap_or_default())
            .collect()
    };
    let mut kinds = declared("Override", "PartName", target);
    if kinds.is_empty() {
        kinds = declared("Default", "Extension", target.rsplit_once('.')?.1);
    }
    let expected = format!("application/vnd.openxmlformats-officedocument.{kind}");
    Some(!kinds.is_empty() && kinds.iter().all(|k| k.eq_ignore_ascii_case(&expected)))
}

/// The elements of a small XML part with their attributes; `None` when it is damaged or declares a
/// document type.
#[cfg(not(target_arch = "wasm32"))]
fn elements(xml: &str) -> Option<Vec<(String, Vec<(String, String)>)>> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let mut attrs = Vec::new();
                for a in e.attributes() {
                    let a = a.ok()?;
                    attrs.push((
                        String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned(),
                        a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?.into_owned(),
                    ));
                }
                out.push((name, attrs));
            }
            Event::DocType(_) => return None,
            Event::Eof => return Some(out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn package(kind: &str, extra: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let types = format!(
            r#"<?xml version="1.0"?><Types xmlns="t"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.{kind}"/></Types>"#
        );
        let rels = r#"<Relationships xmlns="r"><Relationship Id="a" Type="http://x/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
        for (n, t) in [("[Content_Types].xml", types.as_str()), ("_rels/.rels", rels), ("xl/workbook.xml", "<workbook/>")].iter().chain(extra) {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(t.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn only_macro_free_documents_open() {
        let sheet = "spreadsheetml.sheet.main+xml";
        assert!(openable("Data.XLSX", &package(sheet, &[])));
        assert!(!openable("data.docx", &package(sheet, &[])), "another kind than its name says");
        assert!(!openable("data.xlsm", &package(sheet, &[])));
        assert!(!openable("data.xlsx", &package("ms-excel.sheet.macroEnabled.main+xml", &[])));
        assert!(!openable("data.xlsx", &package(sheet, &[("xl/vbaProject.bin", "x")])));
        assert!(!openable("data.xlsx", &package(sheet, &[("META-INF/manifest.xml", "x")])));
        assert!(!openable("data.xlsx", b"\xD0\xCF\x11\xE0"));
        assert!(openable("a.csv", b"a,b") && openable("a.txt", "ไทย".as_bytes()) && openable("a.rtf", b"{\\rtf1}"));
        assert!(!openable("a.csv", b"ID;PWXL") && !openable("a.txt", b"a\0"));
        for name in ["", ".txt", "a/b.txt", "..\\b.txt", "c:b.txt", "run.exe", "a.pdf", "a.html", "noext", "a\n.txt"] {
            assert!(!openable(name, b"text"), "{name:?}");
        }
        let mut bytes = package(sheet, &[]);
        for n in 0..bytes.len() {
            bytes[n] ^= 0xA5;
            let _ = openable("a.xlsx", &bytes);
            bytes[n] ^= 0xA5;
            if n % 7 == 0 {
                let _ = openable("a.xlsx", &bytes[..n]);
            }
        }
    }
}
