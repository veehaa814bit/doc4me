//! The glossary document (ECMA-376 §17.12): Quick Parts and AutoText kept inside a `.docx`.
//!
//! A file's glossary rides along untouched with the other unmodelled parts (see `read::embed`).
//! [`entries`] lists it, [`fragment`] reads one entry, and [`put`] and [`remove`] change it.
//! [`put`] reads every entry into one document, one marker paragraph before each, and writes that
//! document as the new glossary; entry properties (category, behaviours, GUID…) are kept.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use doc4me_doc::edit::Fragment;
use doc4me_doc::graphic::EmbeddedRef;
use doc4me_doc::{Block, Document, Paragraph, Pos};

use crate::package::{ContentTypes, EMBEDDED_PARTS, EmbeddedManifest, EmbeddedPart, OPAQUE_RELS, Package, relative, rt};
use crate::xml::{self, El, Node, W, body_ns};
use crate::{DocxError, Flavor};

const KIND: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument";
const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml";
const PART: &str = "word/glossary/document.xml";
/// Most entries read or written.
const MAX_ENTRIES: usize = 2_000;
/// Longest entry name in characters.
const MAX_NAME: usize = 1_024;
/// Largest glossary part written.
const MAX_BYTES: usize = 64 << 20;

/// One building block of the glossary shown in the Quick Parts or AutoText gallery.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GlossaryEntry {
    pub name: String,
    pub autotext: bool,
}

/// Is `kind` the glossary relationship (also in Strict files)?
fn is_kind(kind: &str) -> bool {
    kind.ends_with("/relationships/glossaryDocument")
}

/// The part name of the document's glossary.
fn part_name(doc: &Document) -> Option<String> {
    let rels = doc.passthrough.get(OPAQUE_RELS)?;
    String::from_utf8_lossy(rels).lines().find_map(|line| match line.split('\t').collect::<Vec<_>>().as_slice() {
        ["D", _, kind, target, "0"] if is_kind(kind) && doc.passthrough.contains_key(*target) => Some((*target).to_string()),
        _ => None,
    })
}

/// The entry a `w:docPart` holds. Galleries other than Quick Parts and AutoText (cover pages,
/// content-control placeholders…) are kept in the file but not offered.
fn entry(part: &El) -> Option<GlossaryEntry> {
    let props = part.child("w:docPartPr")?;
    let name = props.child_val("w:name").filter(|n| !n.trim().is_empty() && n.chars().count() <= MAX_NAME)?;
    let autotext = match props.child("w:category").and_then(|c| c.child_val("w:gallery")) {
        Some("autoTxt" | "custAutoTxt") => true,
        Some("docParts" | "custQuickParts") => false,
        _ => return None,
    };
    Some(GlossaryEntry { name: name.to_string(), autotext })
}

fn doc_parts(root: &El) -> impl Iterator<Item = &El> {
    root.child("w:docParts").into_iter().flat_map(|p| p.children("w:docPart")).take(MAX_ENTRIES)
}

type Listed = (Weak<Vec<u8>>, Vec<GlossaryEntry>);
/// The last glossary listed: AutoText asks on every key.
static LISTED: Mutex<Option<Listed>> = Mutex::new(None);

/// The Quick Parts and AutoText entries of the document's glossary, in file order.
pub fn entries(doc: &Document) -> Vec<GlossaryEntry> {
    let Some(bytes) = part_name(doc).and_then(|p| doc.passthrough.get(&p).cloned()) else { return Vec::new() };
    let mut listed = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, names)) = listed.as_ref()
        && of.upgrade().is_some_and(|of| Arc::ptr_eq(&of, &bytes))
    {
        return names.clone();
    }
    let names: Vec<GlossaryEntry> = xml::parse(&bytes).map(|root| doc_parts(&root).filter_map(entry).collect()).unwrap_or_default();
    *listed = Some((Arc::downgrade(&bytes), names.clone()));
    names
}

/// The paragraph written before entry `i` while all entries share one document.
fn marker(i: usize) -> String {
    format!("doc4me:glossary-entry:{i}")
}

/// The kept glossary as a package of its own whose main document holds `body`.
fn package(doc: &Document, main: &str, body: String) -> Package {
    let manifest = doc.passthrough.get(EMBEDDED_PARTS).map(|m| EmbeddedManifest::parse(m)).unwrap_or_default();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut types = W::new();
    types.open("Types", &[("xmlns", "http://schemas.openxmlformats.org/package/2006/content-types")]);
    let mut todo = vec![main.to_string()];
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(part) = todo.pop() {
        if !seen.insert(part.clone()) {
            continue;
        }
        if let Some(info) = manifest.parts.get(&part) {
            types.empty("Override", &[("PartName", &format!("/{part}")), ("ContentType", &info.content_type)]);
            let (dir, file) = part.rsplit_once('/').unwrap_or(("", &part));
            let at = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
            files.insert(at, rels_xml(&part, &info.rels));
            todo.extend(info.rels.iter().filter(|r| !r.external).map(|r| r.target.clone()));
        }
        if part != main
            && let Some(bytes) = doc.passthrough.get(&part)
        {
            files.insert(part, bytes.to_vec());
        }
    }
    types.close("Types");
    files.insert("[Content_Types].xml".into(), types.into_bytes());
    let root = EmbeddedRef { id: "rId1".into(), kind: rt::OFFICE_DOC.into(), target: main.into(), external: false };
    files.insert("_rels/.rels".into(), rels_xml("", &[root]));
    files.insert(main.to_string(), body.into_bytes());
    Package::from_parts(files)
}

fn rels_xml(from: &str, rels: &[EmbeddedRef]) -> Vec<u8> {
    let mut w = W::new();
    w.open("Relationships", &[("xmlns", "http://schemas.openxmlformats.org/package/2006/relationships")]);
    for r in rels {
        let target = if r.external { r.target.clone() } else { relative(from, &r.target) };
        let mut attrs = vec![("Id", r.id.as_str()), ("Type", r.kind.as_str()), ("Target", target.as_str())];
        if r.external {
            attrs.push(("TargetMode", "External"));
        }
        w.empty("Relationship", &attrs);
    }
    w.close("Relationships");
    w.into_bytes()
}

/// `<root xmlns…>`, with the prefixes [`El::to_xml`] writes.
fn open_root(name: &str) -> String {
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><{name}");
    for (k, v) in body_ns() {
        s.push_str(&format!(" {k}=\"{}\"", xml::esc(&v)));
    }
    s.push('>');
    s
}

/// The entries' blocks as one document, each after its [`marker`] paragraph.
fn read_parts(doc: &Document, main: &str, parts: &[&El]) -> Result<Document, DocxError> {
    let mut s = open_root("w:document");
    s.push_str("<w:body>");
    for (i, part) in parts.iter().enumerate() {
        s.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", marker(i)));
        for e in part.child("w:docPartBody").into_iter().flat_map(El::els) {
            // A section of its own ends with the entry, not with the document it is inserted in.
            if e.name != "w:sectPr" {
                s.push_str(&e.to_xml());
            }
        }
    }
    s.push_str("</w:body></w:document>");
    crate::read::read_opened(&package(doc, main, s), None)
}

fn kept_root(doc: &Document) -> Result<Option<(String, El)>, DocxError> {
    let Some(main) = part_name(doc) else { return Ok(None) };
    let Some(bytes) = doc.passthrough.get(&main) else { return Ok(None) };
    Ok(Some((main, xml::parse(bytes)?)))
}

/// The content of the entry called `name`, or `None` when the glossary has none.
pub fn fragment(doc: &Document, name: &str, autotext: bool) -> Result<Option<Fragment>, DocxError> {
    let Some((main, root)) = kept_root(doc)? else { return Ok(None) };
    let Some(part) = doc_parts(&root).find(|p| entry(p).is_some_and(|e| e.name == name && e.autotext == autotext)) else { return Ok(None) };
    let mut one = read_parts(doc, &main, &[part])?;
    if !one.body.is_empty() {
        one.body.remove(0);
    }
    // A Word story can't end with a table: the paragraph after it isn't part of the entry.
    if one.body.len() > 1
        && one.body.last().is_some_and(|b| b.as_para().is_some_and(Paragraph::is_empty))
        && one.body.iter().rev().nth(1).is_some_and(|b| b.as_table().is_some())
    {
        one.body.pop();
    }
    if one.body.is_empty() {
        one.body.push(Arc::new(Block::Para(Paragraph::default())));
    }
    let mut f = one.body_fragment();
    for b in &mut f.blocks {
        if let Block::Para(p) = b {
            p.section = None;
        }
    }
    Ok(Some(f))
}

/// `w:docPartPr` for a new entry. The elements stand in the schema's order.
fn new_props(e: &GlossaryEntry) -> String {
    let mut w = W::new();
    w.open("w:docPartPr", &[]);
    w.val("w:name", &e.name);
    w.open("w:category", &[]);
    w.val("w:name", "General");
    w.val("w:gallery", if e.autotext { "autoTxt" } else { "docParts" });
    w.close("w:category");
    w.open("w:behaviors", &[]);
    w.val("w:behavior", "content");
    w.close("w:behaviors");
    w.close("w:docPartPr");
    let s = String::from_utf8(w.into_bytes()).unwrap_or_default();
    // `W` starts every part with an XML declaration.
    s.find("<w:docPartPr").and_then(|at| s.get(at..)).unwrap_or_default().to_string()
}

/// Save `frag` as an entry of the document's glossary, replacing the one of that name.
pub fn put(doc: &mut Document, entry_: &GlossaryEntry, frag: &Fragment) -> Result<(), DocxError> {
    let kept = kept_root(doc)?;
    let mut props: Vec<String> = Vec::new();
    let mut all = Document::new();
    if let Some((main, root)) = &kept {
        let others: Vec<&El> = doc_parts(root).filter(|p| entry(p).as_ref() != Some(entry_)).collect();
        if others.len() >= MAX_ENTRIES {
            return Err(DocxError::Limit("too many building blocks".into()));
        }
        all = read_parts(doc, main, &others)?;
        props = others.iter().map(|p| p.child("w:docPartPr").map(El::to_xml).unwrap_or_default()).collect();
    }
    if props.is_empty() {
        all.body.clear();
    }
    all.body.push(Arc::new(Block::Para(Paragraph::with_text(&marker(props.len()), Default::default()))));
    all.body.push(Arc::new(Block::Para(Paragraph::default())));
    let at = Pos::body(all.body.len().saturating_sub(1), 0);
    all.insert_fragment(&at, frag).map_err(|e| DocxError::Limit(e.to_string()))?;
    props.push(new_props(entry_));
    write_back(doc, &all, &props)
}

/// Delete an entry; the others keep their markup. False when there is none of that name.
pub fn remove(doc: &mut Document, gone: &GlossaryEntry) -> Result<bool, DocxError> {
    let Some((main, mut root)) = kept_root(doc)? else { return Ok(false) };
    let mut removed = false;
    for n in &mut root.kids {
        if let Node::El(parts) = n
            && parts.name == "w:docParts"
        {
            let before = parts.kids.len();
            parts.kids.retain(|k| !matches!(k, Node::El(p) if entry(p).as_ref() == Some(gone)));
            removed |= parts.kids.len() != before;
        }
    }
    if !removed {
        return Ok(false);
    }
    if root.child("w:docParts").is_none_or(|p| p.els().next().is_none()) {
        detach(doc);
        return Ok(true);
    }
    let mut s = open_root("w:glossaryDocument");
    s.extend(root.els().map(El::to_xml));
    s.push_str("</w:glossaryDocument>");
    doc.passthrough.insert(main, Arc::new(s.into_bytes()));
    Ok(true)
}

/// Take the glossary out of the document. Parts of it left behind are not written: nothing
/// relates to them.
fn detach(doc: &mut Document) {
    let Some(main) = part_name(doc) else { return };
    if let Some(rels) = doc.passthrough.get(OPAQUE_RELS) {
        let rest: String =
            String::from_utf8_lossy(rels).lines().filter(|l| !l.split('\t').nth(2).is_some_and(is_kind)).flat_map(|l| [l, "\n"]).collect();
        if rest.is_empty() {
            doc.passthrough.remove(OPAQUE_RELS);
        } else {
            doc.passthrough.insert(OPAQUE_RELS.into(), Arc::new(rest.into_bytes()));
        }
    }
    let mut manifest = doc.passthrough.get(EMBEDDED_PARTS).map(|m| EmbeddedManifest::parse(m)).unwrap_or_default();
    manifest.parts.remove(&main);
    doc.passthrough.remove(&main);
    store(doc, &manifest);
}

fn store(doc: &mut Document, manifest: &EmbeddedManifest) {
    if manifest.parts.is_empty() {
        doc.passthrough.remove(EMBEDDED_PARTS);
    } else {
        doc.passthrough.insert(EMBEDDED_PARTS.into(), Arc::new(manifest.to_bytes()));
    }
}

/// Write `all` (every entry after its marker) as the document's glossary.
fn write_back(doc: &mut Document, all: &Document, props: &[String]) -> Result<(), DocxError> {
    let pkg = Package::from_parts(crate::write::write_parts(all, Flavor::Document)?.into_iter().collect());
    let main = "word/document.xml";
    let root = pkg.xml(main)?.ok_or_else(|| DocxError::MissingPart(main.into()))?;
    let mut bodies: Vec<String> = Vec::new();
    for e in root.child("w:body").into_iter().flat_map(El::els).filter(|e| e.name != "w:sectPr") {
        if e.name == "w:p" && bodies.len() < props.len() && e.deep_text() == marker(bodies.len()) {
            bodies.push(String::new());
        } else if let Some(b) = bodies.last_mut() {
            b.push_str(&e.to_xml());
        }
    }
    if bodies.len() != props.len() {
        return Err(DocxError::Limit("a building block can't be separated from the others".into()));
    }
    let mut s = open_root("w:glossaryDocument");
    s.push_str("<w:docParts>");
    for (p, b) in props.iter().zip(&bodies) {
        s.push_str("<w:docPart>");
        s.push_str(p);
        s.push_str("<w:docPartBody>");
        s.push_str(if b.is_empty() { "<w:p/>" } else { b });
        s.push_str("</w:docPartBody></w:docPart>");
    }
    s.push_str("</w:docParts></w:glossaryDocument>");
    if s.len() > MAX_BYTES {
        return Err(DocxError::Limit("the glossary is too large".into()));
    }

    detach(doc);
    let mut manifest = doc.passthrough.get(EMBEDDED_PARTS).map(|m| EmbeddedManifest::parse(m)).unwrap_or_default();
    let types = ContentTypes::read(&pkg);
    // `word/x` becomes `word/glossary/x`, anything else `word/glossary/_/x`.
    let place = |part: &str| {
        if part == main {
            PART.to_string()
        } else {
            format!("word/glossary/{}", part.strip_prefix("word/").map_or_else(|| format!("_/{part}"), str::to_string))
        }
    };
    let mut todo = vec![main.to_string()];
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(part) = todo.pop() {
        if !seen.insert(part.clone()) {
            continue;
        }
        let Some(bytes) = pkg.get(&part) else { continue };
        let mut rels = pkg.rels(&part).list;
        rels.retain(|r| r.external || pkg.get(&r.target).is_some());
        for r in rels.iter_mut().filter(|r| !r.external) {
            todo.push(r.target.clone());
            r.target = place(&r.target);
        }
        let (bytes, content_type) = if part == main {
            (std::mem::take(&mut s).into_bytes(), CONTENT_TYPE.to_string())
        } else {
            (bytes.to_vec(), types.of(&part).unwrap_or("application/octet-stream").to_string())
        };
        doc.passthrough.insert(place(&part), Arc::new(bytes));
        manifest.parts.insert(place(&part), EmbeddedPart { content_type, rels });
    }
    if manifest.parts.len() > crate::package::MAX_EMBEDDED_PARTS {
        return Err(DocxError::Limit("the document has too many parts".into()));
    }
    store(doc, &manifest);
    let mut roots = doc.passthrough.get(OPAQUE_RELS).map(|r| r.to_vec()).unwrap_or_default();
    roots.extend_from_slice(format!("D\trIdGlossary\t{KIND}\t{PART}\t0\n").as_bytes());
    doc.passthrough.insert(OPAQUE_RELS.into(), Arc::new(roots));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::zip_entries;

    const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

    fn part(name: &str, gallery: &str, body: &str) -> String {
        format!(
            r#"<w:docPart><w:docPartPr><w:name w:val="{name}"/><w:category><w:name w:val="งานขาย"/><w:gallery w:val="{gallery}"/></w:category><w:description w:val="note"/><w:guid w:val="{{11111111-2222-3333-4444-555555555555}}"/></w:docPartPr><w:docPartBody>{body}</w:docPartBody></w:docPart>"#
        )
    }

    fn words(t: &str) -> String {
        format!(r#"<w:p><w:r><w:t>{t}</w:t></w:r></w:p>"#)
    }

    /// A file with a glossary of these parts, with styles and an image of its own.
    fn file(parts: &str) -> Vec<u8> {
        let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let rels =
            |list: &str| format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#);
        let entries = [
            (
                "[Content_Types].xml",
                format!(
                    r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/glossary/document.xml" ContentType="{CONTENT_TYPE}"/></Types>"#
                ),
            ),
            ("_rels/.rels", rels(&format!(r#"<Relationship Id="rId1" Type="{rel}/officeDocument" Target="word/document.xml"/>"#))),
            ("word/document.xml", format!(r#"<w:document {ns}><w:body>{}</w:body></w:document>"#, words("Body"))),
            ("word/_rels/document.xml.rels", rels(&format!(r#"<Relationship Id="rId7" Type="{KIND}" Target="glossary/document.xml"/>"#))),
            ("word/glossary/document.xml", format!(r#"<w:glossaryDocument {ns}><w:docParts>{parts}</w:docParts></w:glossaryDocument>"#)),
            (
                "word/glossary/_rels/document.xml.rels",
                rels(&format!(
                    r#"<Relationship Id="rId1" Type="{rel}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{IMAGE}" Target="media/a.png"/>"#
                )),
            ),
            (
                "word/glossary/styles.xml",
                format!(
                    r#"<w:styles {ns}><w:style w:type="paragraph" w:styleId="Closing"><w:name w:val="Closing"/><w:rPr><w:b/></w:rPr></w:style></w:styles>"#
                ),
            ),
            ("word/glossary/media/a.png", "image".to_string()),
        ];
        zip_entries(&entries.map(|(n, b)| (n.to_string(), b.into_bytes()))).unwrap()
    }

    fn reopen(doc: &Document) -> Document {
        crate::read(&crate::write(doc).unwrap()).unwrap()
    }

    fn text(doc: &Document, name: &str, autotext: bool) -> Option<String> {
        fragment(doc, name, autotext).unwrap().map(|f| f.plain_text())
    }

    fn e(name: &str, autotext: bool) -> GlossaryEntry {
        GlossaryEntry { name: name.into(), autotext }
    }

    fn sample() -> Vec<u8> {
        let styled = r#"<w:p><w:pPr><w:pStyle w:val="Closing"/></w:pPr><w:r><w:t>ขอแสดงความนับถือ</w:t></w:r></w:p>"#;
        let table = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Item</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
        file(
            &[
                part("ลงท้าย", "docParts", styled),
                part("Price", "autoTxt", &format!("{table}<w:p/>")),
                part("Ask", "placeholder", &words("Click here")),
            ]
            .concat(),
        )
    }

    #[test]
    fn a_words_glossary_is_listed_and_kept_byte_for_byte() {
        let bytes = sample();
        let doc = crate::read(&bytes).unwrap();
        assert_eq!(entries(&doc), [e("ลงท้าย", false), e("Price", true)]);
        assert_eq!(text(&doc, "ลงท้าย", false).as_deref(), Some("ขอแสดงความนับถือ"));
        assert_eq!(text(&doc, "ลงท้าย", true), None);
        let price = fragment(&doc, "Price", true).unwrap().unwrap();
        assert!(matches!(price.blocks.as_slice(), [Block::Table(_)]));
        let saved = Package::open(&crate::write(&doc).unwrap()).unwrap();
        let first = Package::open(&bytes).unwrap();
        for p in ["word/glossary/document.xml", "word/glossary/styles.xml", "word/glossary/media/a.png"] {
            assert_eq!(saved.get(p), first.get(p), "{p}");
        }
        assert_eq!(ContentTypes::read(&saved).of("word/glossary/document.xml"), Some(CONTENT_TYPE));
    }

    #[test]
    fn entries_are_added_replaced_and_deleted() {
        let mut doc = crate::read(&sample()).unwrap();
        let new = Document::from_text("หนึ่ง\nสอง").body_fragment();
        put(&mut doc, &e("ใหม่", false), &new).unwrap();
        put(&mut doc, &e("Price", true), &Document::from_text("free").body_fragment()).unwrap();
        let doc = reopen(&doc);
        assert_eq!(entries(&doc), [e("ลงท้าย", false), e("ใหม่", false), e("Price", true)]);
        assert_eq!(text(&doc, "ใหม่", false).as_deref(), Some("หนึ่ง\nสอง"));
        assert_eq!(text(&doc, "Price", true).as_deref(), Some("free"));
        assert_eq!(text(&doc, "ลงท้าย", false).as_deref(), Some("ขอแสดงความนับถือ"));
        let closing = fragment(&doc, "ลงท้าย", false).unwrap().unwrap();
        assert!(closing.styles.unwrap().styles.iter().any(|s| s.name == "Closing"), "its style came along");
        let xml = String::from_utf8(doc.passthrough.get(PART).unwrap().to_vec()).unwrap();
        assert!(xml.contains(r#"<w:gallery w:val="placeholder"/>"#) && xml.contains("Click here"), "other galleries stay");
        assert!(xml.contains("งานขาย") && xml.contains("{11111111-2222-3333-4444-555555555555}"));
        assert!(!xml.contains("doc4me:glossary-entry"));

        let mut doc = doc;
        assert!(!remove(&mut doc, &e("ใหม่", true)).unwrap());
        for x in entries(&doc) {
            assert!(remove(&mut doc, &x).unwrap());
        }
        assert!(entries(&reopen(&doc)).is_empty());
        assert!(doc.passthrough.contains_key(PART), "the placeholder still needs it");
    }

    #[test]
    fn a_new_glossary_comes_and_goes() {
        let mut doc = Document::from_text("Body");
        assert!(entries(&doc).is_empty() && fragment(&doc, "x", false).unwrap().is_none());
        for i in 0..3 {
            put(&mut doc, &e(&format!("n{i} <&\""), false), &Document::from_text(&format!("t{i}")).body_fragment()).unwrap();
        }
        let mut doc = reopen(&reopen(&doc));
        assert_eq!(entries(&doc).len(), 3);
        assert_eq!(text(&doc, "n1 <&\"", false).as_deref(), Some("t1"));
        for x in entries(&doc) {
            remove(&mut doc, &x).unwrap();
        }
        assert!(part_name(&doc).is_none());
        assert_eq!(reopen(&doc).plain_text(doc4me_doc::StoryRef::Body), "Body");
    }

    #[test]
    fn damaged_glossaries_never_panic() {
        for parts in
            ["<w:docPart/>", "<w:docPart><w:docPartPr/></w:docPart>", &part("x", "docParts", ""), &part("", "docParts", &words("a")), "<w:docPart>"]
        {
            let Ok(mut doc) = crate::read(&file(parts)) else { continue };
            for x in entries(&doc) {
                assert!(fragment(&doc, &x.name, x.autotext).unwrap().is_some());
            }
            let _ = put(&mut doc, &e("ok", true), &Document::from_text("a").body_fragment());
            let _ = reopen(&doc);
        }
        // Text that looks like a marker doesn't tear the entries apart.
        let mut doc = crate::read(&file(&[part("a", "docParts", &words(&marker(1))), part("b", "docParts", &words("two"))].concat())).unwrap();
        let before = doc.passthrough.clone();
        if put(&mut doc, &e("c", false), &Document::from_text("three").body_fragment()).is_err() {
            assert_eq!(doc.passthrough, before);
        }
    }
}
