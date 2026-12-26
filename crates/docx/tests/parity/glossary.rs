//! The glossary document (ECMA-376 §17.12: building blocks, Quick Parts, AutoText): kept byte
//! for byte while unchanged, read into `Document::glossary`, and written from the model once
//! edited. Hand-written fixtures (from the spec), no files produced by Word.

use std::collections::BTreeMap;
use std::sync::Arc;

use doc4me_doc::{Block, CharProps, Document, Paragraph, para_block};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const GLOSSARY_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument";
const GLOSSARY_CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml";

fn zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut zw = crate::craft_zip::Writer::new();
    for (name, bytes) in entries {
        zw.add(name, bytes, crate::craft_zip::Compression::Deflated).unwrap();
    }
    zw.finish().unwrap()
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    let names: Vec<String> = z.names().map(|n| n.into_owned()).collect();
    let mut out = BTreeMap::new();
    for name in names {
        let b = z.read(&name, 16 << 20).unwrap().unwrap();
        assert!(out.insert(name.clone(), b).is_none(), "duplicate part {name}");
    }
    out
}

fn text(files: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(files.get(name).unwrap_or_else(|| panic!("no {name} in {:?}", files.keys())).clone()).unwrap()
}

fn rels(list: &[(&str, &str, &str)]) -> String {
    let mut s =
        String::from(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (id, ty, target) in list {
        s.push_str(&format!(r#"<Relationship Id="{id}" Type="{ty}" Target="{target}"/>"#));
    }
    s.push_str("</Relationships>");
    s
}

fn content_types(extra: &[(&str, &str)]) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
    );
    for (part, ct) in extra {
        s.push_str(&format!(r#"<Override PartName="{part}" ContentType="{ct}"/>"#));
    }
    s.push_str("</Types>");
    s
}

/// A package with body text, a main document relating to `doc_rels`, and `extra` parts.
fn package(doc_rels: &[(&str, &str, &str)], extra: &[(&str, String)]) -> Vec<u8> {
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R_NS}"><w:body><w:p><w:r><w:t>Body</w:t></w:r></w:p></w:body></w:document>"#
    );
    let root = rels(&[("rIdMain", &format!("{REL}/officeDocument"), "word/document.xml")]);
    let mut entries: Vec<(&str, Vec<u8>)> = vec![
        ("_rels/.rels", root.into_bytes()),
        ("word/document.xml", doc.into_bytes()),
        ("word/_rels/document.xml.rels", rels(doc_rels).into_bytes()),
    ];
    for (p, c) in extra {
        entries.push((p, c.as_bytes().to_vec()));
    }
    zip(&entries)
}

fn glossary_xml(doc_parts: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:glossaryDocument xmlns:w="{W}" xmlns:r="{R_NS}"><w:docParts>{doc_parts}</w:docParts></w:glossaryDocument>"#
    )
}

const SIGNATURE: &str = r#"<w:docPart><w:docPartPr><w:name w:val="Signature"/><w:style w:val="Normal"/><w:category><w:name w:val="General"/><w:gallery w:val="docParts"/></w:category><w:types><w:type w:val="normal"/></w:types><w:behaviors><w:behavior w:val="content"/></w:behaviors><w:description w:val="A closing line"/><w:guid w:val="{0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0}"/></w:docPartPr><w:docPartBody><w:p><w:r><w:t>Kind regards, Ann</w:t></w:r></w:p></w:docPartBody></w:docPart>"#;
const PRICES: &str = r#"<w:docPart><w:docPartPr><w:name w:val="Price table"/><w:category><w:name w:val="Sales"/><w:gallery w:val="autoTxt"/></w:category><w:types><w:type w:val="bbPlcHdr"/><w:type w:val="autoExp"/><w:type w:val="madeUp"/></w:types><w:behaviors><w:behavior w:val="p"/><w:behavior w:val="pg"/></w:behaviors><w:guid w:val="{11111111-2222-3333-4444-555555555555}"/></w:docPartPr><w:docPartBody><w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Item</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Price</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>Prices exclude tax.</w:t></w:r></w:p></w:docPartBody></w:docPart>"#;
const GLOSSARY_STYLES: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#;
const GLOSSARY_WEB: &str =
    r#"<w:webSettings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:optimizeForBrowser/></w:webSettings>"#;

/// A document whose glossary holds a Quick Part and an AutoText entry (with a table), with the
/// glossary's own styles and web settings.
fn with_glossary() -> Vec<u8> {
    package(
        &[("rId7", GLOSSARY_REL, "glossary/document.xml")],
        &[
            (
                "[Content_Types].xml",
                content_types(&[
                    ("/word/glossary/document.xml", GLOSSARY_CT),
                    ("/word/glossary/styles.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"),
                    ("/word/glossary/webSettings.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.webSettings+xml"),
                ]),
            ),
            ("word/glossary/document.xml", glossary_xml(&format!("{SIGNATURE}{PRICES}"))),
            (
                "word/glossary/_rels/document.xml.rels",
                rels(&[("rId1", &format!("{REL}/styles"), "styles.xml"), ("rId2", &format!("{REL}/webSettings"), "webSettings.xml")]),
            ),
            ("word/glossary/styles.xml", GLOSSARY_STYLES.to_string()),
            ("word/glossary/webSettings.xml", GLOSSARY_WEB.to_string()),
        ],
    )
}

fn save(doc: &Document) -> BTreeMap<String, Vec<u8>> {
    unzip(&doc4me_docx::write(doc).expect("write"))
}

fn block_text(b: &Block) -> String {
    match b {
        Block::Para(p) => p.text.clone(),
        Block::Table(t) => {
            t.rows.iter().flat_map(|r| r.cells.iter()).flat_map(|c| c.blocks.iter()).map(|b| block_text(b)).collect::<Vec<_>>().join("|")
        }
    }
}

/// The glossary part a saved package's main document relates to.
fn glossary_target(files: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    let doc_rels = text(files, "word/_rels/document.xml.rels");
    assert!(doc_rels.matches("/glossaryDocument\"").count() <= 1, "{doc_rels}");
    let at = doc_rels.find("/glossaryDocument\"")?;
    let rest = doc_rels.get(at..)?;
    let t = rest.find("Target=\"")? + "Target=\"".len();
    let end = rest.get(t..)?.find('"')?;
    Some(format!("word/{}", rest.get(t..t + end)?))
}

#[test]
fn an_unchanged_glossary_follows_the_privacy_settings() {
    // An untouched glossary was written back byte for byte, so the names and dates of its
    // tracked changes survived a save that removes personal information.
    let tracked = r#"<w:docPart><w:docPartPr><w:name w:val="Clause"/><w:category><w:name w:val="General"/><w:gallery w:val="docParts"/></w:category></w:docPartPr><w:docPartBody><w:p><w:ins w:id="1" w:author="Quill Ramsey" w:date="2026-03-04T05:06:07Z"><w:r><w:t>Added clause</w:t></w:r></w:ins></w:p></w:docPartBody></w:docPart>"#;
    let bytes = package(
        &[("rId7", GLOSSARY_REL, "glossary/document.xml")],
        &[
            ("[Content_Types].xml", content_types(&[("/word/glossary/document.xml", GLOSSARY_CT)])),
            ("word/glossary/document.xml", glossary_xml(tracked)),
        ],
    );
    let doc = doc4me_docx::read(&bytes).unwrap();
    let as_read = save(&doc);
    let kept = text(&as_read, &glossary_target(&as_read).expect("a glossary"));
    assert!(kept.contains("Quill Ramsey"), "the fixture's glossary is kept verbatim: {kept}");
    for (personal, dates) in [(true, false), (false, true), (true, true)] {
        let mut private = doc.clone();
        private.settings.remove_personal_info = personal;
        private.settings.remove_date_time = dates;
        let files = save(&private);
        let g = text(&files, &glossary_target(&files).expect("a glossary"));
        assert!(g.contains("Added clause"), "{g}");
        assert_eq!(g.contains("Quill Ramsey"), !personal, "{g}");
        assert_eq!(g.contains("2026-03-04T05:06:07Z"), !dates, "{g}");
    }
}

/// `f`'s result and the warnings logged on this thread while it ran.
fn warnings<T>(f: impl FnOnce() -> T) -> (T, Vec<String>) {
    use std::cell::RefCell;
    struct Capture;
    thread_local! {
        static LINES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    impl log::Log for Capture {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::Level::Warn
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                LINES.with(|l| l.borrow_mut().push(r.args().to_string()));
            }
        }
        fn flush(&self) {}
    }
    static CAPTURE: Capture = Capture;
    let _ = log::set_logger(&CAPTURE);
    log::set_max_level(log::LevelFilter::Warn);
    LINES.with(|l| l.borrow_mut().clear());
    let out = f();
    (out, LINES.with(|l| std::mem::take(&mut *l.borrow_mut())))
}

/// The relationships part of a part in `word/`.
fn glossary_rels(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap();
    format!("{dir}/_rels/{file}.rels")
}
