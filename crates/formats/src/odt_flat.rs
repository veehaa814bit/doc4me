//! Flat OpenDocument text (`.fodt`, ODF 1.3 Part 3 §3.1.2): the whole document as one XML file,
//! with its pictures as base64. It is read and written through the package's own files.

use std::io::{Cursor, Write};

use base64::Engine as _;
use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::odt::{Parts, TEXT_MIME};

/// Largest flat file read.
const MAX_FILE: usize = 256 << 20;
/// Most pictures taken from one file.
const MAX_PICTURES: usize = 10_000;

/// The flat file as a package: the document itself is `content.xml` and `styles.xml`, its
/// pictures become files.
pub(crate) fn package(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_FILE {
        return Err("Flat ODF: the file is too large".into());
    }
    let err = |e: &dyn std::fmt::Display| format!("Flat ODF: {e}");
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().check_end_names = false;
    let mut content = Writer::new(Vec::new());
    let mut meta = Writer::new(b"<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\">".to_vec());
    let mut pictures: Vec<Vec<u8>> = Vec::new();
    let (mut root, mut in_meta, mut data) = (false, false, None::<String>);
    // A `draw:image` waits until it is known whether its picture is inside it.
    let mut image: Option<BytesStart<'static>> = None;
    loop {
        let ev = reader.read_event().map_err(|e| err(&e))?;
        match &ev {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if !root => {
                if e.local_name().as_ref() != b"document" {
                    return Err("Flat ODF: not an OpenDocument file".into());
                }
                let kind = e.attributes().flatten().find(|a| a.key.local_name().as_ref() == b"mimetype").map(|a| a.value.into_owned());
                if kind.is_some_and(|k| !k.starts_with(TEXT_MIME.as_bytes())) {
                    return Err("Flat ODF: not a text document".into());
                }
                root = true;
            }
            Event::Start(e) => match e.name().as_ref() {
                b"office:meta" => in_meta = true,
                b"office:binary-data" if image.is_some() => {
                    data = Some(String::new());
                    continue;
                }
                b"draw:image" => {
                    image = Some(e.to_owned());
                    continue;
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(d) = &mut data {
                    d.extend(t.iter().filter(|b| !b.is_ascii_whitespace()).map(|b| char::from(*b)));
                    continue;
                }
            }
            Event::End(e) if e.name().as_ref() == b"office:binary-data" => {
                if let (Some(d), Some(mut start)) = (data.take(), image.take()) {
                    if pictures.len() < MAX_PICTURES
                        && let Ok(picture) = base64::engine::general_purpose::STANDARD.decode(d)
                    {
                        pictures.push(picture);
                        start.push_attribute(("xlink:href", format!("Pictures/flat{}", pictures.len()).as_str()));
                    }
                    content.write_event(Event::Start(start)).map_err(|e| err(&e))?;
                }
                continue;
            }
            _ => {}
        }
        if let Some(start) = image.take() {
            // Its picture may still come: only white space is let past.
            if matches!(&ev, Event::Text(t) if t.iter().all(u8::is_ascii_whitespace)) {
                image = Some(start);
                continue;
            }
            content.write_event(Event::Start(start)).map_err(|e| err(&e))?;
        }
        let meta_ends = matches!(&ev, Event::End(e) if e.name().as_ref() == b"office:meta");
        let out = if in_meta { &mut meta } else { &mut content };
        out.write_event(ev).map_err(|e| err(&e))?;
        in_meta &= !meta_ends;
    }
    if !root {
        return Err("Flat ODF: the file is empty".into());
    }
    meta.write_event(Event::Text(BytesText::new(""))).map_err(|e| err(&e))?;
    let content = content.into_inner();
    let meta = [meta.into_inner(), b"</office:document-meta>".to_vec()].concat();
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, data: &[u8]| -> Result<(), String> {
        z.start_file(name, stored).map_err(|e| err(&e))?;
        z.write_all(data).map_err(|e| err(&e))
    };
    put("content.xml", &content)?;
    put("styles.xml", &content)?;
    put("meta.xml", &meta)?;
    for (i, p) in pictures.iter().enumerate() {
        put(&format!("Pictures/flat{}", i + 1), p)?;
    }
    Ok(z.finish().map_err(|e| err(&e))?.into_inner())
}

/// The text between `<tag…>` and `</tag>`, without them.
fn inside<'a>(xml: &'a str, tag: &str) -> &'a str {
    let Some((_, rest)) = xml.split_once(&format!("<{tag}>")) else { return "" };
    rest.rsplit_once(&format!("</{tag}>")).map(|(inner, _)| inner).unwrap_or("")
}

/// One flat file from the package's files.
pub(crate) fn write(p: Parts) -> Result<Vec<u8>, String> {
    let root = p.content.split_once("<office:document-content ").and_then(|(_, r)| r.split_once('>')).map(|(ns, _)| ns);
    let ns = root.ok_or("Flat ODF: nothing to write")?;
    let mut body = inside(&p.content, "office:body").to_string();
    for (path, data, _) in &p.pictures {
        let link = format!("<draw:image xlink:href=\"{path}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>");
        let flat = format!(
            "<draw:image><office:binary-data>{}</office:binary-data></draw:image>",
            base64::engine::general_purpose::STANDARD.encode(data.as_slice())
        );
        body = body.replace(&link, &flat);
    }
    // In the order the schema wants them.
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document {ns} office:mimetype=\"{TEXT_MIME}\"><office:meta>{}</office:meta><office:styles>{}</office:styles><office:automatic-styles>{}{}</office:automatic-styles><office:master-styles>{}</office:master-styles><office:body>{body}</office:body></office:document>\n",
        inside(&p.meta, "office:meta"),
        inside(&p.styles, "office:styles"),
        inside(&p.styles, "office:automatic-styles"),
        inside(&p.content, "office:automatic-styles"),
        inside(&p.styles, "office:master-styles"),
    )
    .into_bytes())
}

#[cfg(test)]
mod tests {
    use doc4me_doc::{Document, InlineObject};

    fn picture_doc() -> Document {
        let md = "# Heading\n\nBody **bold** ภาษาไทย <&> text\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
        let mut d = crate::markdown::import(md);
        d.core.title = "Flat & plain".into();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(3, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let html = format!(
            "<p>x<img src=\"data:image/png;base64,{}\">y</p>",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png.into_inner())
        );
        d.body.extend(crate::html::import(&html).body);
        let other = crate::html::import(&html);
        d.media = other.media;
        d
    }

    fn texts(d: &Document) -> Vec<String> {
        d.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect()
    }

    fn pictures(d: &Document) -> usize {
        d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).filter(|o| matches!(o, InlineObject::Image { .. })).count()
    }

    #[test]
    fn a_flat_file_holds_what_the_package_does() {
        let d = picture_doc();
        let flat = crate::odt::export_flat(&d).unwrap();
        assert!(String::from_utf8_lossy(&flat).contains("office:binary-data"));
        let (a, b) = (crate::odt::import_flat(&flat).unwrap(), crate::odt::import(&crate::odt::export(&d).unwrap()).unwrap());
        assert_eq!(texts(&a), texts(&b));
        assert_eq!((pictures(&a), pictures(&b)), (1, 1));
        assert_eq!((a.core.title.as_str(), a.last_section.page_w), ("Flat & plain", b.last_section.page_w));
        assert_eq!(a.body.iter().filter(|b| b.as_table().is_some()).count(), 1);
    }

    #[test]
    fn a_template_is_a_package_of_its_own_kind() {
        let ott = crate::odt::export_template(&Document::from_text("Letterhead")).unwrap();
        assert!(String::from_utf8_lossy(&ott).contains(crate::odt::TEMPLATE_MIME));
        assert_eq!(texts(&crate::odt::import(&ott).unwrap()), ["Letterhead"]);
    }

    #[test]
    fn other_files_are_refused_and_damage_never_panics() {
        for junk in [&b""[..], b"junk", b"<html/>", b"<office:document office:mimetype=\"application/vnd.oasis.opendocument.spreadsheet\"/>"] {
            assert!(crate::odt::import_flat(junk).is_err());
        }
        let flat = crate::odt::export_flat(&picture_doc()).unwrap();
        for n in (0..flat.len()).step_by(97) {
            let _ = crate::odt::import_flat(&flat[..n]);
        }
        let s = String::from_utf8(flat).unwrap();
        for (a, b) in [("<office:binary-data>", "<office:binary-data>!!"), ("</draw:image>", ""), ("</office:binary-data>", "")] {
            let _ = crate::odt::import_flat(s.replace(a, b).as_bytes());
        }
    }
}
