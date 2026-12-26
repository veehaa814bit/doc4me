//! Round-trip tests: build documents programmatically → write → read → compare.

use std::sync::Arc;
// use doc4me_doc::fill::Fill;

use doc4me_doc::numbering::ListKind;
use doc4me_doc::para::{Anchor, Float, FloatAlign, NoteKind, ShapeKind, Wrap};
use doc4me_doc::props::{
    Align, Border, BorderStyle, Borders, CharProps, HeightRule, Highlight, LineSpacing, NumRef, ParaProps, ParagraphTextDirection, PropChange, Rgb,
    RowProps, TabAlign, TabLeader, TabStop, TableLook, TextAlignment, TextColor, TextDirection, Underline, VAlign, VMerge, VertAlign,
};
use doc4me_doc::section::{Columns, DocGrid, DocGridType, LineNumberRestart, LineNumbering, NumFormat, SectionProps, SectionStart};
use doc4me_doc::styles::{Style, StyleKind};
use doc4me_doc::table::{Cell, Table};
use doc4me_doc::{Block, Blocks, Comment, Document, InlineObject, Paragraph, PartKind, Revision, RevisionKind, Source, Watermark, para_block};

fn rt(doc: &Document) -> Document {
    let bytes = doc4me_docx::write(doc).expect("write");
    doc4me_docx::read(&bytes).expect("read")
}

fn paras(doc: &Document) -> Vec<&Paragraph> {
    doc.body.iter().filter_map(|b| b.as_para()).collect()
}

fn part_text(doc: &Document, id: Option<u32>) -> String {
    id.and_then(|i| doc.parts.get(&i))
        .map(|p| p.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

fn doc_with(blocks: Vec<Paragraph>) -> Document {
    let mut d = Document::new();
    d.body = blocks.into_iter().map(para_block).collect();
    d
}

/// A paragraph built from (text, props) runs.
fn para_runs(runs: &[(&str, CharProps)]) -> Paragraph {
    let mut p = Paragraph::new();
    for (t, c) in runs {
        let off = p.len();
        p.insert_text(off, t, c).unwrap();
    }
    p
}

/// A tracked change of a style's paragraph/run properties: valid `w:pPrChange` and
/// `w:rPrChange` elements carry the old properties and revision through the round trip.
#[test]
fn tracked_style_definition_change_round_trips() {
    let mut d = Document::new();
    d.revisions.push(Revision {
        kind: RevisionKind::Format,
        author: "Ana".into(),
        date: "2026-10-17T10:00:00Z".into(),
        move_name: None,
        date_utc: String::new(),
    });
    std::sync::Arc::make_mut(&mut d.styles).upsert(Style {
        id: "Mine".into(),
        name: "Mine".into(),
        kind: StyleKind::Paragraph,
        para: ParaProps { align: Some(Align::Center), ..Default::default() },
        chr: CharProps { bold: Some(true), size: Some(14.0), ..Default::default() },
        para_change: PropChange::boxed(0, ParaProps { align: Some(Align::Right), ..Default::default() }),
        chr_change: PropChange::boxed(0, CharProps { italic: Some(true), ..Default::default() }),
        ..Default::default()
    });
    d.body = vec![para_block(Paragraph::with_text("x", CharProps::default()))];
    let bytes = doc4me_docx::write(&d).expect("write");
    let mut zip = crate::craft_zip::Archive::open(&bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    let xml = String::from_utf8(zip.read("word/styles.xml", 16 << 20).unwrap().unwrap()).unwrap();
    assert!(xml.contains("<w:pPrChange") && xml.contains("<w:rPrChange"), "{xml}");
    assert!(!xml.contains("stylePrChange"), "CT_Style has no such element: {xml}");
    drop(zip);

    let r = doc4me_docx::read(&bytes).expect("read");
    let st = r.styles.get("Mine").expect("the style");
    let para = st.para_change.as_ref().expect("the paragraph change survives");
    let chr = st.chr_change.as_ref().expect("the run change survives");
    assert_eq!((st.para.align, para.old.align), (Some(Align::Center), Some(Align::Right)));
    assert_eq!(st.chr.bold, Some(true));
    assert_eq!((chr.old.italic, chr.old.bold), (Some(true), None), "the style as it was");
    assert_eq!(r.revisions.get(chr.rev as usize).map(|x| (x.kind, x.author.as_str())), Some((RevisionKind::Format, "Ana")));
}

#[test]
fn tracked_equations_round_trip() {
    // Issue: equations saved with tracked revision marks (w:ins / w:del) around math.
    let mut d = Document::new();
    d.revisions.push(Revision {
        kind: RevisionKind::Insert,
        author: "Alice".into(),
        date: "2026-05-01T10:00:00Z".into(),
        move_name: None,
        date_utc: String::new(),
    });
    d.revisions.push(Revision {
        kind: RevisionKind::Delete,
        author: "Bob".into(),
        date: "2026-05-02T10:00:00Z".into(),
        move_name: None,
        date_utc: String::new(),
    });
    d.settings.track_changes = true;
    let ins = CharProps { ins: Some(0), ..Default::default() };
    let del = CharProps { del: Some(1), ..Default::default() };
    let plain = CharProps::default();
    let mut p = Paragraph::with_text("Formula: ", CharProps::default());
    let end = p.len();
    p.insert_object(end, InlineObject::Equation { linear: "x+1".into(), display: false, math: Default::default() }, &ins).unwrap();
    let end = p.len();
    p.insert_object(end, InlineObject::Equation { linear: "E=mc^2".into(), display: true, math: Default::default() }, &del).unwrap();
    let end = p.len();
    p.insert_object(end, InlineObject::Equation { linear: "a^2+b^2=c^2".into(), display: true, math: Default::default() }, &ins).unwrap();
    let end = p.len();
    p.insert_object(end, InlineObject::Equation { linear: "y=mx+b".into(), display: false, math: Default::default() }, &del).unwrap();
    let end = p.len();
    p.insert_object(end, InlineObject::Equation { linear: "z=1".into(), display: false, math: Default::default() }, &plain).unwrap();
    d.body = vec![para_block(p.clone())];
    let bytes = doc4me_docx::write(&d).expect("write");
    let mut zip = crate::craft_zip::Archive::open(&bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    let xml = String::from_utf8(zip.read("word/document.xml", 16 << 20).unwrap().unwrap()).unwrap();
    assert!(xml.contains(r#"<w:ins w:id="1" w:author="Alice" w:date="2026-05-01T10:00:00Z"><m:oMath>"#), "ins directly encloses inline math: {xml}");
    assert!(
        xml.contains(r#"<w:del w:id="2" w:author="Bob" w:date="2026-05-02T10:00:00Z"><m:oMathPara>"#),
        "del directly encloses display math: {xml}"
    );
    assert!(
        xml.contains(r#"<w:ins w:id="3" w:author="Alice" w:date="2026-05-01T10:00:00Z"><m:oMathPara>"#),
        "ins directly encloses display math: {xml}"
    );
    assert!(xml.contains(r#"<w:del w:id="4" w:author="Bob" w:date="2026-05-02T10:00:00Z"><m:oMath>"#), "del directly encloses inline math: {xml}");
    assert!(xml.contains(r#"</w:del><m:oMath>"#), "plain equation follows closing tag without revision wrapper: {xml}");
    let r = doc4me_docx::read(&bytes).expect("read");
    assert_eq!(r.revisions, d.revisions);
    let got = &paras(&r)[0];
    assert_eq!(got.objects.len(), 5);
    let eq_summary: Vec<(bool, String)> = got
        .objects
        .iter()
        .map(|o| match o {
            InlineObject::Equation { display, linear, .. } => (*display, linear.clone()),
            _ => panic!("expected equation object, got {o:?}"),
        })
        .collect();
    assert_eq!(
        eq_summary,
        vec![(false, "x+1".into()), (true, "E=mc^2".into()), (true, "a^2+b^2=c^2".into()), (false, "y=mx+b".into()), (false, "z=1".into()),]
    );
    assert_eq!(got.runs, p.runs);
}

#[test]
fn nested_omath_para_revisions_read() {
    // Defensive reader check: w:ins and w:del nested inside m:oMathPara.
    let mut d = Document::new();
    d.revisions.push(Revision {
        kind: RevisionKind::Insert,
        author: "Ada".into(),
        date: "2026-05-01T10:00:00Z".into(),
        move_name: None,
        date_utc: String::new(),
    });
    d.revisions.push(Revision {
        kind: RevisionKind::Delete,
        author: "Charles".into(),
        date: "2026-05-02T10:00:00Z".into(),
        move_name: None,
        date_utc: String::new(),
    });
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body><w:p><m:oMathPara><w:ins w:id="1" w:author="Ada" w:date="2026-05-01T10:00:00Z"><m:oMath><m:r><m:t>x+1</m:t></m:r></m:oMath></w:ins><w:del w:id="2" w:author="Charles" w:date="2026-05-02T10:00:00Z"><m:oMath><m:r><m:t>y-1</m:t></m:r></m:oMath></w:del></m:oMathPara></w:p></w:body></w:document>"#;
    let base = doc4me_docx::write(&d).unwrap();
    let bytes = replace_part(&base, "word/document.xml", doc_xml.as_bytes());
    let r = doc4me_docx::read(&bytes).expect("read");
    let got = &paras(&r)[0];
    assert_eq!(got.objects.len(), 2);
    assert!(matches!(&got.objects[0], InlineObject::Equation { display: true, linear, .. } if linear == "x+1"));
    assert!(matches!(&got.objects[1], InlineObject::Equation { display: true, linear, .. } if linear == "y-1"));
    assert_eq!(got.runs[0].props.ins, Some(0));
    assert_eq!(got.runs[1].props.del, Some(1));
}

/// The `document.xml` of a written package.
fn document_xml(bytes: &[u8]) -> String {
    let mut zip = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();

    String::from_utf8(zip.read("word/document.xml", 16 << 20).unwrap().unwrap()).unwrap()
}

/// a TOC imported as a range field keeps `w:dirty` through a round trip — the flag sits on
/// the begin marker Word rebuilds the field from (#878's fixture shape: a placeholder result).
#[test]
fn range_toc_dirty_flag_round_trips() {
    let mut toc = Paragraph::new();
    toc.insert_object(0, InlineObject::FieldStart { instr: r#"TOC \o "1-3" \h \z \u"#.into(), locked: false, dirty: false }, &CharProps::default())
        .unwrap();
    let end = toc.len();
    toc.insert_text(end, "Placeholder: update fields (F9).", &CharProps::default()).unwrap();
    let end = toc.len();
    toc.insert_object(end, InlineObject::FieldEnd, &CharProps::default()).unwrap();
    let mut blocks = vec![toc];
    for (t, style) in [("Alpha", Some("Heading1")), ("Body text.", None), ("Beta", Some("Heading2")), ("Gamma", Some("Heading1"))] {
        let mut h = Paragraph::with_text(t, CharProps::default());
        h.props.style = style.map(str::to_string);
        blocks.push(h);
    }
    let bytes = doc4me_docx::write(&doc_with(blocks)).expect("write");
    let xml = document_xml(&bytes);
    let marked = xml.replacen(r#"<w:fldChar w:fldCharType="begin"/>"#, r#"<w:fldChar w:fldCharType="begin" w:dirty="true"/>"#, 1);
    assert_ne!(&marked, &xml, "the written begin marker must be bare: {xml}");
    let marked = replace_part(&bytes, "word/document.xml", marked.as_bytes());
    let r = doc4me_docx::read(&marked).expect("read");
    // Still the imported shape: a range field holding the placeholder as ordinary content.
    assert!(matches!(paras(&r)[0].objects.first(), Some(InlineObject::FieldStart { .. })), "{:?}", paras(&r)[0].objects);
    assert!(paras(&r)[0].objects.last().is_some_and(|o| matches!(o, InlineObject::FieldEnd)));
    assert_eq!(paras(&r)[0].plain_text(), "Placeholder: update fields (F9).");
    let out = document_xml(&doc4me_docx::write(&r).expect("write"));
    assert_eq!(out.matches("w:dirty").count(), 1, "the TOC keeps its flag: {out}");
    let (begin, placeholder) = (out.find("fldCharType=\"begin\"").unwrap(), out.find("Placeholder").unwrap());
    let (separate, end) = (out.find("fldCharType=\"separate\"").unwrap(), out.find("fldCharType=\"end\"").unwrap());
    assert!(begin < separate && separate < placeholder && placeholder < end, "the placeholder stays the field's result: {out}");
}

/// the zoom a document was saved at (`w:zoom`), One Page (`fullPage`) included, is read
/// and written back.
#[test]
fn zoom_round_trips() {
    let settings = |bytes: &[u8]| {
        let mut zip = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();

        String::from_utf8(zip.read("word/settings.xml", 16 << 20).unwrap().unwrap()).unwrap()
    };
    let plain = doc4me_docx::write(&Document::new()).unwrap();
    let xml = settings(&plain);
    assert!(xml.contains(r#"<w:zoom w:percent="100"/>"#), "{xml}");
    for (zoom, written) in [
        (r#"<w:zoom w:val="fullPage" w:percent="62"/>"#, r#"<w:zoom w:val="fullPage" w:percent="62"/>"#),
        (r#"<w:zoom w:percent="75%"/>"#, r#"<w:zoom w:percent="75"/>"#),
        (r#"<w:zoom w:val="bestFit" w:percent="99999"/>"#, r#"<w:zoom w:val="bestFit" w:percent="500"/>"#),
        (r#"<w:zoom w:val="sideways" w:percent="80"/>"#, r#"<w:zoom w:percent="80"/>"#),
    ] {
        let file = replace_part(&plain, "word/settings.xml", xml.replace(r#"<w:zoom w:percent="100"/>"#, zoom).as_bytes());
        let back = settings(&doc4me_docx::write(&doc4me_docx::read(&file).unwrap()).unwrap());
        assert!(back.contains(written), "{zoom}: {back}");
    }
}

fn part_xml(bytes: &[u8], name: &str) -> String {
    let mut z = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();

    String::from_utf8(z.read(name, 16 << 20).unwrap().unwrap()).unwrap()
}

/// Header parts in the document, by id.
fn header_ids(doc: &Document) -> Vec<u32> {
    doc.parts.iter().filter(|(_, p)| p.kind == PartKind::Header).map(|(id, _)| *id).collect()
}

/// a watermark font name round-trips through the textpath's CSS-like style whatever it
/// carries — apostrophes, semicolons, colons, quotes, backslashes. Before, those characters
/// were deleted (the font was saved under a different name) and a trailing backslash escaped
/// the style's closing quote.
#[test]
fn watermark_font_roundtrips_through_the_textpath_style() {
    for font in ["Georgia", "Bob's Serif", "A;Named:Font", "Quote\"Inside", "Ends with \\", "All \"of\" ;it: 'here\\", "'Serif'", "Trailing'"] {
        let mut d = doc_with(vec![Paragraph::with_text("Body", CharProps::default())]);
        d.settings.watermark = Some(Watermark { font: font.into(), ..Default::default() });
        assert_eq!(rt(&d).settings.watermark.map(|w| w.font), Some(font.into()), "{font:?}");
    }
}

/// the written textpath style stays well-formed CSS whatever the font name: control
/// characters are dropped (no font name carries one) and a backslash or quote is a CSS escape
/// (`\5c `, `\22 `) instead of escaping the string's closing quote.
#[test]
fn watermark_font_name_writes_wellformed_css() {
    let mut d = doc_with(vec![Paragraph::with_text("Body", CharProps::default())]);
    d.settings.watermark = Some(Watermark { font: "Ends with \\ and \n\"quoted\"".into(), ..Default::default() });
    let bytes = doc4me_docx::write(&d).unwrap();
    let hdr = part_xml(&bytes, "word/header1.xml");
    let style = hdr.split("v:textpath style=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or_default();
    assert!(!style.contains('\n'), "control characters are dropped: {style}");
    assert!(style.contains(r#"font-family:&quot;Ends with \5c  and \22 quoted\22 &quot;;"#), "CSS escapes: {style}");
}

/// a header keeps its own text, and the watermark goes into its first paragraph (no extra
/// line). Each header part carries the shape; footers don't.
#[test]
fn watermark_joins_existing_headers() {
    let mut d = doc_with(vec![Paragraph::with_text("Body", CharProps::default())]);
    let h = d.add_part(PartKind::Header, vec![para_block(Paragraph::with_text("Head", CharProps::default()))]);
    let hf = d.add_part(PartKind::Header, vec![para_block(Paragraph::with_text("First", CharProps::default()))]);
    let f = d.add_part(PartKind::Footer, vec![para_block(Paragraph::with_text("Foot", CharProps::default()))]);
    d.last_section.headers.default = Some(h);
    d.last_section.headers.first = Some(hf);
    d.last_section.title_page = true;
    d.last_section.footers.default = Some(f);
    d.settings.watermark = Some(Watermark::default());
    let bytes = doc4me_docx::write(&d).unwrap();
    for name in ["word/header1.xml", "word/header2.xml"] {
        assert_eq!(part_xml(&bytes, name).matches("<v:shape ").count(), 1, "{name}");
    }
    assert!(!part_xml(&bytes, "word/footer1.xml").contains("v:shape"));
    let r = doc4me_docx::read(&bytes).unwrap();
    assert_eq!(r.settings.watermark, d.settings.watermark);
    assert_eq!(header_ids(&r).len(), 2, "no header was added");
    assert_eq!(part_text(&r, r.last_section.headers.default), "Head");
    assert_eq!(part_text(&r, r.last_section.headers.first), "First");
    for id in header_ids(&r) {
        assert_eq!(r.parts[&id].blocks.len(), 1);
    }
}

/// a header holding only a table takes the watermark in the paragraph after the table
/// (one every story ends with), so it gains no line.
#[test]
fn watermark_in_table_only_header() {
    let mut d = doc_with(vec![Paragraph::with_text("Body", CharProps::default())]);
    let t = Table::new(1, 2, 400.0);
    let h = d.add_part(PartKind::Header, vec![Arc::new(Block::Table(t))]);
    d.last_section.headers.default = Some(h);
    let blocks = |d: &Document| d.parts[&d.last_section.headers.default.unwrap()].blocks.len();
    let plain = blocks(&rt(&d));
    d.settings.watermark = Some(Watermark::default());
    let r = rt(&d);
    assert_eq!(r.settings.watermark, d.settings.watermark);
    assert_eq!(blocks(&r), plain);
}

/// a blank watermark isn't written (it wouldn't read back), and adds no header.
#[test]
fn blank_watermark_writes_nothing() {
    let mut d = doc_with(vec![Paragraph::with_text("Body", CharProps::default())]);
    d.settings.watermark = Some(Watermark { text: "  ".into(), ..Watermark::default() });
    let r = rt(&d);
    assert_eq!(r.settings.watermark, None);
    assert!(header_ids(&r).is_empty());
}

fn assert_bibliography_parts(bytes: &[u8]) {
    let mut zip = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    assert!(zip.contains("customXml/item1.xml"));
    assert!(zip.contains("customXml/itemProps1.xml"));
    assert!(zip.contains("customXml/_rels/item1.xml.rels"));

    // The sources' data store is related from the main part's relationships only.
    let rels_xml = String::from_utf8(zip.read("word/_rels/document.xml.rels", 16 << 20).unwrap().unwrap()).unwrap();
    assert_eq!(rels_xml.matches("relationships/customXml\"").count(), 1, "{rels_xml}");
    assert!(rels_xml.contains("Target=\"../customXml/item1.xml\""), "{rels_xml}");
    let root_xml = String::from_utf8(zip.read("_rels/.rels", 16 << 20).unwrap().unwrap()).unwrap();
    assert!(!root_xml.contains("relationships/customXml\""), "{root_xml}");

    let ct_xml = String::from_utf8(zip.read("[Content_Types].xml", 16 << 20).unwrap().unwrap()).unwrap();
    // The store's data part takes the `xml` default; its properties keep their override.
    assert!(ct_xml.contains(r#"<Default Extension="xml" ContentType="application/xml"/>"#), "{ct_xml}");
    assert!(!ct_xml.contains(r#"PartName="/customXml/item1.xml""#), "{ct_xml}");
    assert!(
        ct_xml
            .contains(r#"PartName="/customXml/itemProps1.xml" ContentType="application/vnd.openxmlformats-officedocument.customXmlProperties+xml""#),
        "{ct_xml}"
    );

    let item_xml = String::from_utf8(zip.read("customXml/item1.xml", 16 << 20).unwrap().unwrap()).unwrap();
    assert_bibliography_types(&item_xml);
    assert_bibliography_people(&item_xml);
    assert_bibliography_details(&item_xml);
}

fn assert_bibliography_types(item_xml: &str) {
    assert!(item_xml.contains("SelectedStyle=\"\\APA.XSL\""), "{item_xml}");
    assert!(item_xml.contains("StyleName=\"APA\""), "{item_xml}");
    assert!(item_xml.contains("<b:SourceType>Book</b:SourceType>"), "{item_xml}");
    assert!(item_xml.contains("<b:SourceType>JournalArticle</b:SourceType>"), "{item_xml}");
    assert!(item_xml.contains("<b:SourceType>InternetSite</b:SourceType>"), "{item_xml}");
    assert!(item_xml.contains("<b:SourceType>BookSection</b:SourceType>"), "{item_xml}");
    assert!(item_xml.contains("<b:SourceType>Misc</b:SourceType>"), "{item_xml}");
}

fn assert_bibliography_people(item_xml: &str) {
    assert!(item_xml.contains("<b:Author><b:Author><b:NameList><b:Person>"), "{item_xml}");
    assert!(item_xml.contains("<b:Last>Rivera</b:Last><b:First>Alex</b:First>"), "{item_xml}");
    assert!(item_xml.contains("<b:Last>Smith</b:Last><b:First>John</b:First><b:Middle>David</b:Middle>"), "{item_xml}");
    assert!(item_xml.contains("<b:Last>Solo</b:Last>"), "{item_xml}");
    assert!(item_xml.contains("<b:Editor>"), "{item_xml}");
    assert!(item_xml.contains("<b:Last>Johnson</b:Last><b:First>Robert</b:First>"), "{item_xml}");
}

fn assert_bibliography_details(item_xml: &str) {
    assert!(item_xml.contains("<b:Edition>2nd</b:Edition>"), "{item_xml}");
    assert!(item_xml.contains("<b:Month>10</b:Month>"), "{item_xml}");
    assert!(item_xml.contains("<b:Day>15</b:Day>"), "{item_xml}");
    assert!(item_xml.contains("<b:Issue>4</b:Issue>"), "{item_xml}");
    assert!(item_xml.contains("<b:DOI>10.1000/182</b:DOI>"), "{item_xml}");
    assert!(item_xml.contains("<b:YearAccessed>2024</b:YearAccessed>"), "{item_xml}");
    assert!(item_xml.contains("<b:MonthAccessed>05</b:MonthAccessed>"), "{item_xml}");
    assert!(item_xml.contains("<b:DayAccessed>15</b:DayAccessed>"), "{item_xml}");
    assert!(item_xml.contains("<b:Accessed>2024-05-15</b:Accessed>"), "{item_xml}");
}

fn assert_bibliography_sources_round_trip(bytes: &[u8]) {
    let back = doc4me_docx::read(bytes).expect("read");
    assert_eq!(back.sources.len(), 5);
    assert_bibliography_source_0(&back.sources[0]);
    assert_bibliography_source_1(&back.sources[1]);
    assert_bibliography_source_2(&back.sources[2]);
    assert_bibliography_source_3(&back.sources[3]);
    assert_bibliography_source_4(&back.sources[4]);
}

fn assert_bibliography_source_0(source: &Source) {
    assert_eq!(source.tag, "Rivera2021");
    assert_eq!(source.kind, "book");
    assert_eq!(source.author, "Rivera, Alex; Chen, Mei");
    assert_eq!(source.title, "Shared Spaces");
    assert_eq!(source.year, "2021");
    assert_eq!(source.publisher, "Harbor Books");
    assert_eq!(source.city, "Portland");
    assert_eq!(source.editor, "Johnson, Robert");
    assert_eq!(source.edition, "2nd");
    assert_eq!(source.month, "10");
    assert_eq!(source.day, "15");
}

fn assert_bibliography_source_1(source: &Source) {
    assert_eq!(source.tag, "Smith2023");
    assert_eq!(source.kind, "article");
    assert_eq!(source.author, "Smith, John David");
    assert_eq!(source.title, "Modern Typography");
    assert_eq!(source.journal, "Design Quarterly");
    assert_eq!(source.volume, "12");
    assert_eq!(source.pages, "45-60");
    assert_eq!(source.url, "https://example.com/typo");
    assert_eq!(source.issue, "4");
    assert_eq!(source.doi, "10.1000/182");
}

fn assert_bibliography_source_2(source: &Source) {
    assert_eq!(source.tag, "WebSite2024");
    assert_eq!(source.kind, "website");
    assert_eq!(source.author, "Solo");
    assert_eq!(source.title, "Open Fonts");
    assert_eq!(source.url, "https://example.org");
    assert_eq!(source.accessed, "2024-05-15");
}

fn assert_bibliography_source_3(source: &Source) {
    assert_eq!(source.tag, "Chapter2025");
    assert_eq!(source.kind, "bookSection");
    assert_eq!(source.author, "Lee, Harper");
    assert_eq!(source.title, "Chapter One");
    assert_eq!(source.journal, "Anthology of Prose");
    assert_eq!(source.pages, "1-20");
}

fn assert_bibliography_source_4(source: &Source) {
    assert_eq!(source.tag, "Misc2026");
    assert_eq!(source.kind, "other");
    assert_eq!(source.title, "Archive Manuscript");
    assert_eq!(source.city, "Oxford");
}

/// `zip` with part `name` replaced by `data`.
fn replace_part(zip_bytes: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    let mut src = crate::craft_zip::Archive::open(zip_bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    let names: Vec<String> = src.names().map(|n| n.into_owned()).collect();
    let mut out = crate::craft_zip::Writer::new();
    for n in names {
        if n == name {
            out.add(&n, data, crate::craft_zip::Compression::Deflated).unwrap();
        } else {
            let bytes = src.read(&n, 16 << 20).unwrap().unwrap();
            out.add(&n, &bytes, crate::craft_zip::Compression::Deflated).unwrap();
        }
    }
    out.finish().unwrap()
}

/// A style definition's old properties in `w:pPrChange` with level-only numbering resolve the
/// list from their based-on style chain once the parsed style sheet is available, rather than
/// inheriting the revised style's own list or being discarded against unparsed styles.
#[test]
fn style_definition_level_only_numbering_resolves_from_based_on_chain() {
    const W_XML: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let doc_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W_XML}"><w:body><w:p><w:r><w:t>Sample</w:t></w:r></w:p></w:body></w:document>"#
    );
    let styles_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W_XML}">
        <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
        <w:style w:type="paragraph" w:styleId="CustomBase">
            <w:name w:val="Custom Base"/>
            <w:pPr>
                <w:numPr>
                    <w:ilvl w:val="0"/>
                    <w:numId w:val="42"/>
                </w:numPr>
            </w:pPr>
        </w:style>
        <w:style w:type="paragraph" w:styleId="CustomChild">
            <w:name w:val="Custom Child"/>
            <w:basedOn w:val="CustomBase"/>
            <w:pPr>
                <w:numPr>
                    <w:ilvl w:val="1"/>
                    <w:numId w:val="99"/>
                </w:numPr>
                <w:pPrChange w:id="1" w:author="Editor" w:date="2026-11-07T00:00:00Z">
                    <w:pPr>
                        <w:numPr>
                            <w:ilvl w:val="2"/>
                        </w:numPr>
                    </w:pPr>
                </w:pPrChange>
            </w:pPr>
        </w:style>
        </w:styles>"#
    );
    let mut zw = crate::craft_zip::Writer::new();
    for (name, content) in [
        ("_rels/.rels", root),
        ("word/document.xml", doc_xml.as_str()),
        ("word/_rels/document.xml.rels", rels),
        ("word/styles.xml", styles_xml.as_str()),
    ] {
        zw.add(name, content.as_bytes(), crate::craft_zip::Compression::Deflated).unwrap();
    }
    let bytes = zw.finish().unwrap();
    let doc = doc4me_docx::read(&bytes).expect("read");

    let child = doc.styles.get("CustomChild").expect("CustomChild style exists");
    assert_eq!(child.para.numbering, Some(doc4me_doc::props::NumRef { num: 99, level: 1 }));
    let pch = child.para_change.as_deref().expect("pPrChange preserved");
    // Resolved list from CustomBase (num: 42), not from revised style's list (num: 99):
    assert_eq!(pch.old.numbering, Some(doc4me_doc::props::NumRef { num: 42, level: 2 }));
}
