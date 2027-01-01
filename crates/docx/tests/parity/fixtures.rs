//! Hand-written minimal WordprocessingML fixtures (written for these tests from the spec).

use std::sync::Arc;

// use doc4me_doc::fill::Fill;
use doc4me_doc::para::{Anchor, FloatAlign, NoteKind, ShapeKind, Wrap};
use doc4me_doc::props::{Align, Border, BorderStyle, Rgb, TextColor, Underline, VMerge};
use doc4me_doc::{Block, Document, InlineObject, Paragraph, RevisionKind};

const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

pub fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = crate::craft_zip::Writer::new();
    for (name, bytes) in entries {
        zw.add(name, bytes, crate::craft_zip::Compression::Deflated).unwrap();
    }
    zw.finish().unwrap()
}

fn rels(list: &[(&str, &str, &str)]) -> String {
    let mut s = String::from(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (id, ty, target) in list {
        let ext = if target.starts_with("http") { r#" TargetMode="External""# } else { "" };
        s.push_str(&format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}" Target="{target}"{ext}/>"#
        ));
    }
    s.push_str("</Relationships>");
    s
}

/// A package with `body` as the document body and extra (path, content) parts.
fn docx(body: &str, doc_rels: &[(&str, &str, &str)], extra: &[(&str, &str)]) -> Vec<u8> {
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W_NS}><w:body>{body}</w:body></w:document>"#);
    let r = rels(doc_rels);
    let mut entries: Vec<(&str, &[u8])> =
        vec![("_rels/.rels", ROOT_RELS.as_bytes()), ("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", r.as_bytes())];
    for (p, c) in extra {
        entries.push((p, c.as_bytes()));
    }
    zip(&entries)
}

fn read_body(body: &str) -> Document {
    doc4me_docx::read(&docx(body, &[], &[])).unwrap()
}

/// Markup compatibility replaces an AlternateContent wrapper with one selected branch,
/// including where a table expects rows or cells (ECMA-376 Part 3).
#[test]
fn table_alternate_content_keeps_selected_rows_and_cells() {
    let cell = |text: &str| format!("<w:tc><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>");
    let row = |text: &str| format!("<w:tr>{}</w:tr>", cell(text));
    let table =
        |rows: &str, columns: usize| format!(r#"<w:tbl><w:tblGrid>{}</w:tblGrid>{rows}</w:tbl>"#, r#"<w:gridCol w:w="2400"/>"#.repeat(columns));
    let alternate = |chosen: &str, fallback: &str, requires: &str| {
        format!(
            r#"<mc:AlternateContent><mc:Choice Requires="{requires}">{chosen}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"#
        )
    };
    for (requires, use_choice) in [("wps", true), ("alias", true), ("unknown", false), ("wps unknown", false)] {
        for cells in [false, true] {
            let choice = if cells { cell("Chosen cell") } else { row("Chosen row") };
            let fallback = if cells { cell("Fallback cell") } else { row("Fallback row") };
            let selected = if use_choice { &choice } else { &fallback };
            let middle = alternate(&choice, &fallback, requires);
            let (actual, expected) = if cells {
                (
                    format!("<w:tr>{}{middle}{}</w:tr>", cell("Before"), cell("After")),
                    format!("<w:tr>{}{selected}{}</w:tr>", cell("Before"), cell("After")),
                )
            } else {
                (format!("{}{middle}{}", row("Before"), row("After")), format!("{}{selected}{}", row("Before"), row("After")))
            };
            let columns = if cells { 3 } else { 1 };
            let expected = read_body(&table(&expected, columns));
            let wrapped = format!(
                r#"<w:customXml xmlns:alias="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:unknown="urn:original:unsupported">{}</w:customXml>"#,
                table(&actual, columns)
            );
            let mut actual = read_body(&wrapped);
            for round in 0..=2 {
                assert_eq!(actual.body, expected.body, "requires={requires}, cells={cells}, round={round}");
                if round < 2 {
                    actual = doc4me_docx::read(&doc4me_docx::write(&actual).unwrap()).unwrap();
                }
            }
        }
    }
}

#[test]
fn table_alternate_content_keeps_nested_row_and_cell_controls() {
    let wrap =
        |tag: &str, content: &str| format!(r#"<w:sdt><w:sdtPr><w:tag w:val="{tag}"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>"#);
    let alternate =
        |content: &str| format!(r#"<mc:AlternateContent><mc:Choice Requires="wps">{content}</mc:Choice><mc:Fallback/></mc:AlternateContent>"#);
    let cell = "<w:tc><w:p><w:r><w:t>Controlled cell</w:t></w:r></w:p></w:tc>";
    let oracle_cell = wrap("cell", cell);
    let actual_cell = alternate(&wrap("cell", &alternate(cell)));
    let oracle_row = wrap("row", &format!("<w:tr>{oracle_cell}</w:tr>"));
    let actual_row = wrap("row", &alternate(&format!("<w:tr>{actual_cell}</w:tr>")));
    let expected = read_body(&format!("<w:tbl>{oracle_row}</w:tbl>"));
    let mut actual = read_body(&format!("<w:tbl>{}</w:tbl>", alternate(&actual_row)));
    for round in 0..=2 {
        assert_eq!(actual.body, expected.body, "round={round}");
        let table = actual.body.iter().find_map(|b| b.as_table()).unwrap();
        assert_eq!(table.rows[0].controls.open[0].tag, "row");
        assert_eq!(table.rows[0].controls.close, 1);
        assert_eq!(table.rows[0].cells[0].controls.open[0].tag, "cell");
        assert_eq!(table.rows[0].cells[0].controls.close, 1);
        if round < 2 {
            actual = doc4me_docx::read(&doc4me_docx::write(&actual).unwrap()).unwrap();
        }
    }
}

#[test]
fn repeated_style_ids_use_last() {
    let styles = format!(
        r#"<w:styles {W_NS}>
        <w:style w:type="paragraph" w:styleId="Repeated"><w:name w:val="First"/>
          <w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:smallCaps/><w:sz w:val="28"/></w:rPr>
        </w:style>
        <w:style w:type="paragraph" w:styleId="Repeated"><w:name w:val="Last"/>
          <w:pPr><w:spacing w:before="120"/></w:pPr><w:rPr><w:i/><w:caps/><w:sz w:val="20"/></w:rPr>
        </w:style></w:styles>"#
    );
    let bytes = docx(
        r#"<w:p><w:pPr><w:pStyle w:val="Repeated"/></w:pPr><w:r><w:t>Original style probe</w:t></w:r></w:p>"#,
        &[("styles", "styles", "styles.xml")],
        &[("word/styles.xml", &styles)],
    );
    let mut document = doc4me_docx::read(&bytes).unwrap();
    for round in 0..=2 {
        let style = document.styles.get("Repeated").unwrap();
        assert_eq!(style.name, "Last");
        assert_eq!(style.chr.size, Some(10.0));
        assert_eq!(style.chr.italic, Some(true));
        assert_eq!(style.chr.bold, None);
        assert_eq!(style.chr.caps, Some(true));
        assert_eq!(style.chr.small_caps, None);
        assert_eq!(style.para.space_before, Some(6.0));
        assert_eq!(style.para.space_after, None);
        assert_eq!(document.styles.styles.iter().filter(|style| style.id == "Repeated").count(), 1);
        if round < 2 {
            document = doc4me_docx::read(&doc4me_docx::write(&document).unwrap()).unwrap();
        }
    }
}

#[test]
fn zero_frame_keeps_normal_flow() {
    const ROUND_TRIPS: usize = 2;
    let zero = r#"<w:framePr w:w="0" w:h="0" w:xAlign="left" w:y="0" w:hRule="exact" w:vAnchor="margin"/>"#;
    let sized = r#"<w:framePr w:w="2400" w:h="1200" w:x="1440" w:y="2880" w:hAnchor="page" w:vAnchor="page" w:hRule="exact"/>"#;
    for frame in [zero, sized] {
        let styles = format!(
            r#"<w:styles {W_NS}><w:docDefaults><w:pPrDefault><w:pPr>{frame}<w:spacing w:after="160"/></w:pPr></w:pPrDefault></w:docDefaults>
            <w:style w:type="paragraph" w:styleId="Framed"><w:name w:val="Framed"/><w:pPr>{sized}</w:pPr></w:style></w:styles>"#
        );
        let header = format!(r#"<w:hdr {W_NS}><w:p><w:r><w:t>Header alpha</w:t></w:r></w:p><w:p><w:r><w:t>Header beta</w:t></w:r></w:p></w:hdr>"#);
        let footer = format!(r#"<w:ftr {W_NS}><w:p><w:r><w:t>Footer delta</w:t></w:r></w:p></w:ftr>"#);
        let body = format!(
            r#"<w:p><w:r><w:t>Body one</w:t></w:r></w:p>
            <w:p><w:pPr>{sized}</w:pPr><w:r><w:t>Direct frame</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Framed"/></w:pPr><w:r><w:t>Styled frame</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Framed"/>{zero}</w:pPr><w:r><w:t>Frame reset</w:t></w:r></w:p>
            <w:sectPr><w:headerReference w:type="default" r:id="header"/><w:footerReference w:type="default" r:id="footer"/></w:sectPr>"#
        );
        let mut document = doc4me_docx::read(&docx(
            &body,
            &[("styles", "styles", "styles.xml"), ("header", "header", "header1.xml"), ("footer", "footer", "footer1.xml")],
            &[("word/styles.xml", &styles), ("word/header1.xml", &header), ("word/footer1.xml", &footer)],
        ))
        .unwrap();
        for pass in 0..=ROUND_TRIPS {
            let body = paras(&document);
            let resolved = document.styles.resolve_para(&body[0].props);
            assert!(resolved.frame.is_none(), "document defaults never create a frame");
            assert!(document.styles.default_para.frame.is_none());
            let reset = body[3].props.frame.as_ref().unwrap();
            assert_eq!((reset.w, reset.h), (Some(0.0), Some(0.0)), "the direct reset survives saving");
            assert_eq!(resolved.space_after, 8.0);
            assert!(document.styles.resolve_para(&body[1].props).frame.is_some());
            assert!(document.styles.resolve_para(&body[2].props).frame.is_some());
            assert!(document.styles.resolve_para(&body[3].props).frame.is_none());
            for id in [document.last_section.headers.default, document.last_section.footers.default] {
                for block in &document.parts.get(&id.unwrap()).unwrap().blocks {
                    let paragraph = block.as_para().unwrap();
                    assert!(document.styles.resolve_para(&paragraph.props).frame.is_none(), "defaults do not frame headers or footers");
                }
            }
            if pass == ROUND_TRIPS {
                break;
            }
            document = doc4me_docx::read(&doc4me_docx::write(&document).unwrap()).unwrap();
        }
    }
}

#[test]
fn frame_zero_side_is_automatic() {
    for (attrs, width, height) in
        [(r#"w:w="0" w:h="1200""#, None, Some(60.0)), (r#"w:w="2400" w:h="0" w:hRule="exact""#, Some(120.0), None), ("", None, None)]
    {
        let document = read_body(&format!(r#"<w:p><w:pPr><w:framePr {attrs}/></w:pPr><w:r><w:t>Original automatic frame</w:t></w:r></w:p>"#));
        let paragraph = paras(&document)[0];
        let frame = document.styles.resolve_para(&paragraph.props).frame.unwrap();
        assert_eq!((frame.w, frame.h), (width, height));
    }
}

/// Word takes a frame's vertical position of 0, or none, on the page or its margins for "where the
/// text is" and writes 1 for the very top; one beside its paragraph keeps its 0.
#[test]
fn a_frame_with_no_vertical_position_is_in_line_with_its_text() {
    use doc4me_doc::para::Anchor;
    let cases = [
        (r#"w:w="2400" w:vAnchor="page" w:hAnchor="page" w:x="100""#, true, 0.0),
        (r#"w:w="2400" w:vAnchor="margin" w:y="0""#, true, 0.0),
        (r#"w:w="2400" w:vAnchor="page" w:y="1""#, false, 0.05),
        (r#"w:w="2400" w:vAnchor="page" w:yAlign="top""#, false, 0.0),
        (r#"w:w="2400" w:vAnchor="text" w:y="0""#, false, 0.0),
    ];
    for (attrs, inline, y) in cases {
        let mut document = read_body(&format!(r#"<w:p><w:pPr><w:framePr {attrs}/></w:pPr><w:r><w:t>Framed</w:t></w:r></w:p>"#));
        for pass in ["read", "read back"] {
            let frame = paras(&document)[0].props.frame.clone().unwrap();
            assert_eq!(frame.v_inline, inline, "{attrs}, {pass}");
            assert!((frame.y - y).abs() < 0.001, "{attrs}, {pass}: {}", frame.y);
            document = doc4me_docx::read(&doc4me_docx::write(&document).unwrap()).unwrap();
        }
    }
    // One set to the page's very top here stays there.
    let mut document = read_body(r#"<w:p><w:pPr><w:framePr w:w="2400" w:vAnchor="page" w:y="1440"/></w:pPr><w:r><w:t>Framed</w:t></w:r></w:p>"#);
    let p = document.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    p.props.frame.as_mut().unwrap().y = 0.0;
    let again = doc4me_docx::read(&doc4me_docx::write(&document).unwrap()).unwrap();
    let frame = paras(&again)[0].props.frame.clone().unwrap();
    assert!(!frame.v_inline && frame.v_rel == Anchor::Page && frame.y < 0.1, "{frame:?}");
}

fn paras(d: &Document) -> Vec<&Paragraph> {
    d.body.iter().filter_map(|b| b.as_para()).collect()
}

#[test]
fn ref_links_keep_cached_results() {
    let d = read_body(
        r#"
<w:p><w:fldSimple w:instr="REF destination \h" w:fldLock="1"><w:r><w:rPr><w:b/></w:rPr><w:t>Cached simple</w:t></w:r></w:fldSimple></w:p>
<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">REF destination </w:instrText></w:r><w:r><w:instrText>\w \h</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Cached complex</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:bookmarkStart w:id="0" w:name="destination"/><w:r><w:t>Changed destination</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#,
    );
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    for doc in [&d, &again] {
        let p = paras(doc);
        for (index, instr, cached, locked) in
            [(0, r"REF destination \h", "Cached simple", true), (1, r"REF destination \w \h", "Cached complex", false)]
        {
            assert!(matches!(&p[index].objects[0], InlineObject::Field { instr: actual, result, locked: lock, .. }
                if actual == instr && result == cached && *lock == locked));
        }
        assert_eq!(p[0].props_of_char(0).bold, Some(true));
        assert!(doc.bookmarks().iter().any(|(name, _)| name == "destination"));
    }
}

/// The `w:sym` elements of a document's main part, as written.
fn sym_elements(bytes: &[u8]) -> Vec<String> {
    let parts = unzip(bytes);
    let xml = String::from_utf8_lossy(parts.get("word/document.xml").unwrap()).to_string();
    xml.match_indices("<w:sym ").map(|(i, _)| xml[i..].split("/>").next().unwrap().to_string() + "/>").collect()
}

#[test]
fn sym_hex_prefixes_and_break_type_casing() {
    let body = r##"
<w:p>
 <w:r><w:sym w:font="Wingdings" w:char="0xF0FC"/><w:sym w:font="Symbol" w:char="U+F061"/><w:sym w:font="Webdings" w:char="#xF061"/></w:r>
 <w:r><w:br w:type="Page"/><w:br w:type="Column"/><w:br w:type="textWrapping"/></w:r>
</w:p>"##;
    let d = doc4me_docx::read(&docx(body, &[], &[])).unwrap();
    let p = paras(&d);
    assert_eq!(p[0].plain_text(), "\u{F0FC}\u{F061}\u{F061}\u{C}\u{E}\n");
}

fn assert_imported_styles(d: &Document) {
    // Styles: localized default id renamed to Normal; display names mapped.
    let h = d.styles.get("1").unwrap();
    assert_eq!(h.name, "Heading 1");
    assert_eq!(h.based_on.as_deref(), Some("Normal"));
    assert!(h.builtin && h.quick);
    assert_eq!(h.chr.font.as_deref(), Some("Major Face"));
    assert!(d.styles.get("Normal").is_some());
    assert_eq!(d.styles.get("Fancy").unwrap().based_on, None, "self-reference dropped");
    assert!(!d.styles.get("Fancy").unwrap().builtin);
    assert_eq!(d.styles.default_chr.font.as_deref(), Some("Minor Face"));
    assert_eq!(d.styles.default_chr.size, Some(11.0));
    let g = d.styles.get("Grid").unwrap().table.as_ref().unwrap();
    assert_eq!(g.header_fill, Some(doc4me_doc::Rgb(0x44, 0x72, 0xC4)));
    assert_eq!(g.header_chr.bold, Some(true));
    assert_eq!(d.settings.theme_colors[4], doc4me_doc::Rgb(0x44, 0x72, 0xC4));
    assert_eq!(d.settings.major_font, "Major Face");
}

fn assert_imported_numbering_and_settings(d: &Document) {
    // Numbering.
    let lv = d.numbering.level(2, 0).unwrap();
    assert_eq!((lv.start, lv.text.as_str(), lv.indent, lv.hanging, lv.align), (3, "%1)", 36.0, 18.0, Align::Right));
    let lv1 = d.numbering.level(2, 1).unwrap();
    assert_eq!(lv1.chr.font.as_deref(), Some("Courier New"));
    assert_eq!(lv1.suffix, doc4me_doc::numbering::LevelSuffix::Space);
    assert_eq!(d.numbering.num(2).unwrap().start_overrides, vec![(0, 5)]);
    // Settings.
    assert!(d.settings.track_changes && d.settings.even_odd_headers);
    assert_eq!(d.settings.default_tab, 35.4);
    assert_eq!(d.settings.footnote_format, doc4me_doc::section::NumFormat::LowerRoman);
    // A hostile start is clamped, an unknown position left out.
    let fp = d.settings.footnote_pr;
    assert_eq!((fp.pos, fp.num_start, fp.num_restart), (None, Some(1), Some(doc4me_doc::section::NoteRestart::EachPage)));
}

fn assert_imported_body_and_metadata(d: &Document) {
    // Body.
    let p = paras(d);
    assert_eq!(p[0].props.style.as_deref(), Some("1"));
    assert_eq!(p[0].props.numbering, Some(doc4me_doc::props::NumRef { num: 2, level: 1 }));
    assert_eq!(p[0].props_of_char(4).font.as_deref(), Some("Major Face"));
    match &p[0].objects[..] {
        [InlineObject::CommentStart { id: 5 }, InlineObject::NoteRef { kind: NoteKind::Footnote, id, .. }, InlineObject::CommentEnd { id: 5 }] => {
            let note = d.parts.get(id).unwrap().blocks[0].as_para().unwrap();
            assert_eq!(note.text, format!("{} Note text", doc4me_doc::para::OBJ));
            assert_eq!(note.objects, vec![InlineObject::NoteRef { kind: NoteKind::Footnote, id: *id, custom: String::new() }]);
        }
        o => panic!("{o:?}"),
    }
    let c = d.comments.get(&5).unwrap();
    assert_eq!((c.author.as_str(), c.initials.as_str()), ("Zed", "Z"));
    assert_eq!(d.parts.get(&c.part).unwrap().blocks[0].as_para().unwrap().text, "Look");
    assert_eq!(p[1].props.style.as_deref(), Some("Normal"));
    assert_eq!(p[1].text, "newold");
    assert_eq!(d.revisions.len(), 2);
    assert_eq!(p[1].props_of_char(0).ins, Some(0));
    assert_eq!(p[1].props_of_char(3).del, Some(1));
    // Section + header.
    let s = &d.last_section;
    assert!(s.landscape);
    assert_eq!((s.page_w, s.page_h), (841.9, 595.3));
    assert!(!s.title_page);
    let hid = s.headers.default.unwrap();
    assert_eq!(d.parts.get(&hid).unwrap().blocks[0].as_para().unwrap().text, "H");
    assert_eq!(d.core.title, "Doc Title");
    assert_eq!(d.core.revision, 3);
}

/// A built-in heading's tracked change keeps the implicit outline level in its old snapshot, so
/// rejecting the change leaves the heading in the Navigation pane and TOC.
#[test]
fn builtin_heading_change_old_snapshot_keeps_its_outline_level() {
    let styles = format!(
        r#"<w:styles {W_NS}>
 <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
 <w:style w:type="paragraph" w:styleId="Heading1">
  <w:name w:val="heading 1"/>
  <w:basedOn w:val="Normal"/>
  <w:pPr>
   <w:pPrChange w:id="1" w:author="Editor" w:date="2026-01-01T00:00:00Z"><w:pPr><w:jc w:val="left"/></w:pPr></w:pPrChange>
  </w:pPr>
 </w:style>
</w:styles>"#
    );
    let d = doc4me_docx::read(&docx("<w:p/>", &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
    let st = d.styles.get("Heading1").expect("Heading1 style");
    assert_eq!(st.para.outline_level, Some(0), "the built-in heading gets its level");
    let ch = st.para_change.as_deref().expect("pPrChange read");
    assert_eq!(ch.old.outline_level, Some(0), "the old snapshot keeps the built-in level");
}

fn gallery_ids(styles: &str) -> Vec<String> {
    let bytes = docx("<w:p/>", &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", styles)]);
    let d = doc4me_docx::read(&bytes).unwrap();
    d.styles.gallery().iter().map(|s| s.id.clone()).collect()
}

/// LibreOffice writes no `w:qFormat`: the Styles gallery still shows Word's usual quick styles.
#[test]
fn styles_without_qformat_get_the_default_gallery() {
    let styles = format!(
        r#"<w:styles {W_NS}>
 <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
 <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/></w:style>
 <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/></w:style>
 <w:style w:type="character" w:styleId="Emphasis"><w:name w:val="Emphasis"/></w:style>
</w:styles>"#
    );
    let ids = gallery_ids(&styles);
    for id in ["Normal", "NoSpacing", "Heading1", "Heading2", "Title", "Subtitle"] {
        assert!(ids.iter().any(|i| i == id), "{id} in {ids:?}");
    }
}

/// A custom style called "Title" is not the built-in one: it stays out of the gallery, and the
/// built-in Title is not added over its name.
#[test]
fn custom_style_named_like_a_quick_builtin_is_not_quick() {
    let styles = format!(
        r#"<w:styles {W_NS}>
 <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
 <w:style w:type="paragraph" w:customStyle="1" w:styleId="MyTitle"><w:name w:val="Title"/></w:style>
</w:styles>"#
    );
    let ids = gallery_ids(&styles);
    assert!(ids.iter().any(|i| i == "Normal"), "{ids:?}");
    assert!(!ids.iter().any(|i| i == "MyTitle" || i == "Title"), "{ids:?}");
}

/// A file that uses `w:qFormat` (Word's own) keeps exactly the gallery it says.
#[test]
fn styles_with_qformat_keep_their_gallery() {
    let styles = format!(
        r#"<w:styles {W_NS}>
 <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
 <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/></w:style>
</w:styles>"#
    );
    assert_eq!(gallery_ids(&styles), vec!["Normal".to_string()]);
}

/// A style ID defined twice is its last definition, whole (Word drops the earlier one rather
/// than merging: observed with synthetic documents). Generators that write a placeholder
/// Heading 1 and then their own made headings come out in the placeholder's font and size.
#[test]
fn a_style_defined_twice_is_its_last_definition() {
    let styles = format!(
        r#"<w:styles {W_NS}>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:i/><w:color w:val="FF0000"/><w:sz w:val="40"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:b/><w:color w:val="0000FF"/><w:sz w:val="24"/></w:rPr></w:style>
</w:styles>"#
    );
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Probe</w:t></w:r></w:p>"#;
    let d = doc4me_docx::read(&docx(body, &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
    assert_eq!(d.styles.styles.iter().filter(|s| s.id == "Heading1").count(), 1);
    let h = d.styles.get("Heading1").unwrap();
    assert_eq!((h.chr.bold, h.chr.italic, h.chr.size), (Some(true), None, Some(12.0)));
    assert_eq!(h.chr.color, Some(TextColor::Rgb(Rgb(0, 0, 0xFF))));
    assert_eq!(h.para.align, None, "nothing kept from the first definition");
}

/// Word in another language writes the TOC styles under ids in that language (`toc 1` is
/// `Sumrio1` in Portuguese). They take the engine's ids, which Update Table and the writer know
/// the entries by, with their formatting and references; an id the file already uses stays.
#[test]
fn localized_toc_style_ids_take_the_engine_ids() {
    let styles = format!(
        r#"<w:styles {W_NS}>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="CabealhodoSumrio"><w:name w:val="TOC Heading"/><w:next w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Sumrio1"><w:name w:val="toc 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:spacing w:after="100"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Sumrio2"><w:name w:val="toc 2"/><w:basedOn w:val="Sumrio1"/><w:pPr><w:ind w:left="220"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="TOC3"><w:name w:val="toc 3"/></w:style>
<w:style w:type="paragraph" w:styleId="Sumrio3"><w:name w:val="toc 3"/></w:style>
</w:styles>"#
    );
    let p = |st: &str| format!(r#"<w:p><w:pPr><w:pStyle w:val="{st}"/></w:pPr><w:r><w:t>{st}</w:t></w:r></w:p>"#);
    let body = ["CabealhodoSumrio", "Sumrio1", "Sumrio2", "Sumrio3"].map(p).concat();
    let d = doc4me_docx::read(&docx(&body, &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
    let ids: Vec<Option<&str>> = paras(&d).iter().map(|p| p.props.style.as_deref()).collect();
    assert_eq!(ids, [Some("TOCHeading"), Some("TOC1"), Some("TOC2"), Some("Sumrio3")]);
    let toc2 = d.styles.get("TOC2").unwrap();
    assert_eq!((toc2.name.as_str(), toc2.based_on.as_deref(), toc2.para.indent_left), ("TOC 2", Some("TOC1"), Some(11.0)));
    assert_eq!(d.styles.get("TOC1").unwrap().para.space_after, Some(5.0));
    assert!(d.styles.get("Sumrio1").is_none() && d.styles.get("TOC3").is_some() && d.styles.get("Sumrio3").is_some());
}

#[test]
fn field_code_spans_paragraphs() {
    let body = r#"
<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>IF</w:instrText></w:r></w:p>
<w:p><w:r><w:instrText> MERGEFIELD x</w:instrText><w:br/><w:instrText> = "y"</w:instrText></w:r></w:p>
<w:p><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:r><w:t>Visible</w:t></w:r></w:p>"#;
    let doc = read_body(body);
    let p = paras(&doc);
    assert_eq!(p.len(), 4);
    for code in &p[..2] {
        assert!(code.plain_text().is_empty());
        assert_eq!(code.mark.hidden, Some(true));
    }
    assert_eq!(p[2].mark.hidden, None);
    assert_eq!(p[3].plain_text(), "Visible");
    assert_eq!(p[3].mark.hidden, None);
}

#[test]
fn empty_field_results_keep_line() {
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/><w:instrText>PAGE</w:instrText><w:fldChar w:fldCharType="separate"/><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:r><w:fldChar w:fldCharType="begin"/><w:instrText>IF</w:instrText></w:r></w:p>
<w:p/>
<w:p><w:r><w:instrText> x = y</w:instrText><w:fldChar w:fldCharType="separate"/><w:t>Result</w:t><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let doc = read_body(body);
    let p = paras(&doc);
    assert_eq!(p[0].mark.hidden, None);
    assert!(matches!(&p[0].objects[0], InlineObject::Field { instr, .. } if instr == "PAGE"));
    assert_eq!(p[1].mark.hidden, Some(true));
    assert_eq!(p[2].mark.hidden, Some(true));
    assert_eq!(p[3].mark.hidden, None);
    assert_eq!(p[3].plain_text(), "Result");
}

/// A document whose settings part is `settings` (None: no settings part at all).
fn with_settings(settings: Option<&str>) -> Document {
    let body = "<w:p><w:r><w:t>x</w:t></w:r></w:p>";
    match settings {
        None => read_body(body),
        Some(inner) => {
            let s = format!(r#"<w:settings {W_NS}>{inner}</w:settings>"#);
            doc4me_docx::read(&docx(body, &[("rId1", "settings", "settings.xml")], &[("word/settings.xml", &s)])).unwrap()
        }
    }
}

fn compatibility_settings(value: &str) -> String {
    format!(r#"<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="{value}"/></w:compat>"#)
}

/// Word 2024 saves strict OOXML with the line height written out with a unit
/// (`w:line="13.90pt"`). Under `auto` it reads through twips, as Word renders it (13.90 × 20 =
/// 278; the 1.1583 multiple), not as 240ths of a line like the bare number — a Word file with
/// a `line="13.90pt"` default came in at 13.9 lines per line of text.
#[test]
fn strict_line_heights_with_a_unit_are_read_as_point_multiples() {
    let d = read_body(
        r#"<w:p><w:pPr><w:spacing w:after="8pt" w:line="13.90pt" w:lineRule="auto"/></w:pPr><w:r><w:t>x</w:t></w:r></w:p><w:p><w:pPr><w:spacing w:line="13.90pt" w:lineRule="exact"/></w:pPr></w:p>"#,
    );
    let p = paras(&d);
    let Some(doc4me_doc::props::LineSpacing::Multiple(m)) = p[0].props.line_spacing else {
        panic!("auto line spacing: {:?}", p[0].props.line_spacing)
    };
    assert!((m - 278.0 / 240.0).abs() < 1e-5, "{m}");
    assert_eq!(p[0].props.space_after, Some(8.0), "the unit form of w:after too");
    assert_eq!(p[1].props.line_spacing, Some(doc4me_doc::props::LineSpacing::Exactly(13.9)), "exact keeps reading it as points");
    // Saves as the transitional 240ths form and reads back the same multiple.
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    let Some(doc4me_doc::props::LineSpacing::Multiple(m2)) = paras(&again)[0].props.line_spacing else { panic!("multiple after a save") };
    assert!((m2 - m).abs() < 1e-5, "{m2} vs {m}");
}

/// Issue: Word's text watermark, a VML shape with a `v:textpath` in a header or footer,
/// becomes the document's watermark (drawn on every page) instead of being dropped; other WordArt
/// is not a watermark, and hostile values don't panic.
#[test]
fn vml_textpath_in_header_is_the_watermark() {
    let read = |shape: &str, in_header: bool| {
        let pict = format!("<w:p><w:r><w:t>Header label</w:t></w:r><w:r><w:pict>{shape}</w:pict></w:r></w:p>");
        let header = format!(r#"<w:hdr {W_NS}>{}</w:hdr>"#, if in_header { pict.as_str() } else { "<w:p/>" });
        let body = format!(
            r#"{}<w:p><w:r><w:t>Body</w:t></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rIdH"/></w:sectPr>"#,
            if in_header { "" } else { pict.as_str() }
        );
        let d = doc4me_docx::read(&docx(&body, &[("rIdH", "header", "header1.xml")], &[("word/header1.xml", &header)])).unwrap();
        let hid = d.last_section.headers.default.unwrap();
        let header_objects = d.parts.get(&hid).unwrap().blocks.iter().filter_map(|b| b.as_para()).map(|p| p.objects.len()).sum::<usize>();
        let header_text = d.parts.get(&hid).unwrap().blocks.first().and_then(|b| b.as_para()).map(|p| p.text.clone()).unwrap_or_default();
        (d.settings.watermark.clone(), header_objects, header_text)
    };

    // Word's Design › Watermark shape: turned 315°, silver, semitransparent, quoted font name.
    let word = r##"<v:shape id="PowerPlusWaterMarkObject1" o:spid="_x0000_s1025" type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:412.4pt;height:247.4pt;rotation:315;z-index:-251657216;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" fillcolor="silver" stroked="f"><v:fill opacity=".5"/><v:textpath style="font-family:&quot;Calibri Light&quot;;font-size:1pt" string="CONFIDENTIAL"/></v:shape>"##;
    let (wm, objects, text) = read(word, true);
    let wm = wm.expect("watermark");
    assert_eq!((wm.text.as_str(), wm.font.as_str(), wm.color), ("CONFIDENTIAL", "Calibri Light", Rgb(0xC0, 0xC0, 0xC0)));
    assert!(wm.diagonal && wm.semitransparent, "{wm:?}");
    // Consumed: not also drawn as a shape in the header, whose text stays.
    assert_eq!((objects, text.as_str()), (0, "Header label"));

    // A page-centred, gray, opaque shape turned -40° (no `v:fill`).
    let gray = r##"<v:shape id="WaterMark" type="#_x0000_t136" style="width:500pt;height:100pt;margin-top:0;margin-left:0;mso-position-horizontal:center;mso-position-horizontal-relative:page;mso-position-vertical:center;mso-position-vertical-relative:page;position:absolute;rotation:-40" fillcolor="gray" strokecolor="gray"><v:textpath style="font-family:Arial" string="BOZZA"/></v:shape>"##;
    let wm = read(gray, true).0.expect("watermark");
    assert_eq!(
        (wm.text.as_str(), wm.font.as_str(), wm.color, wm.diagonal, wm.semitransparent),
        ("BOZZA", "Arial", Rgb(0x80, 0x80, 0x80), true, false)
    );

    // Horizontal, centred both ways without Word's id, opacity in 65536ths.
    let flat = r##"<v:shape type="#_x0000_t136" style="position:absolute;width:300pt;height:60pt;mso-position-horizontal:center;mso-position-vertical:center" fillcolor="#336699"><v:fill opacity="32768f"/><v:textpath string="ASAP"/></v:shape>"##;
    let wm = read(flat, true).0.expect("watermark");
    assert_eq!((wm.color, wm.diagonal, wm.semitransparent), (Rgb(0x33, 0x66, 0x99), false, true));

    // Not watermarks: the same shape in the body (WordArt); header WordArt that isn't centred
    // and isn't Word's watermark (a logo); a textpath turned off; a watermark-like shape inside a
    // header's text box.
    assert_eq!(read(gray, false).0, None);
    let logo = r##"<v:shape type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:120pt;height:30pt;mso-position-horizontal:left;mso-position-horizontal-relative:margin" fillcolor="navy"><v:textpath string="ACME"/></v:shape>"##;
    assert_eq!(read(logo, true).0, None);
    assert_eq!(read(&word.replace(r#"<v:textpath "#, r#"<v:textpath on="f" "#), true).0, None);
    let boxed = format!(
        r##"<v:shape type="#_x0000_t202" style="width:200pt;height:100pt"><v:textbox><w:txbxContent><w:p><w:r><w:pict>{word}</w:pict></w:r></w:p></w:txbxContent></v:textbox></v:shape>"##
    );
    assert_eq!(read(&boxed, true).0, None);

    // A footer's watermark counts too, and the first one found wins.
    let footer = format!(r#"<w:ftr {W_NS}><w:p><w:r><w:pict>{gray}</w:pict></w:r></w:p></w:ftr>"#);
    let header = format!(r#"<w:hdr {W_NS}><w:p><w:r><w:pict>{word}</w:pict></w:r></w:p></w:hdr>"#);
    let body = r#"<w:p/><w:sectPr><w:headerReference w:type="default" r:id="rIdH"/><w:footerReference w:type="default" r:id="rIdF"/></w:sectPr>"#;
    let only_footer = r#"<w:p/><w:sectPr><w:footerReference w:type="default" r:id="rIdF"/></w:sectPr>"#;
    let parts = [("word/header1.xml", header.as_str()), ("word/footer1.xml", footer.as_str())];
    let rels = [("rIdH", "header", "header1.xml"), ("rIdF", "footer", "footer1.xml")];
    let wm = |body: &str| doc4me_docx::read(&docx(body, &rels, &parts)).unwrap().settings.watermark.map(|w| w.text);
    assert_eq!(wm(only_footer).as_deref(), Some("BOZZA"));
    assert_eq!(wm(body).as_deref(), Some("CONFIDENTIAL"));

    // Hostile values: an oversized string is capped, garbage rotation/opacity/colour don't panic,
    // an empty string is no watermark.
    let long = "W".repeat(10_000);
    let hostile = format!(
        r##"<v:shape id="PowerPlusWaterMarkObject9" style="rotation:NaNfd;width:-1e40pt" fillcolor="#zz" ><v:fill opacity="1e99f"/><v:textpath style="font-family:;" string="{long}"/></v:shape>"##
    );
    let wm = read(&hostile, true).0.expect("watermark");
    assert_eq!(wm.text.chars().count(), 200);
    assert!(!wm.font.is_empty());
    assert_eq!(read(r#"<v:shape id="PowerPlusWaterMarkObject2"><v:textpath string="  "/></v:shape>"#, true).0, None);
}

/// Issue: Word 2007 WordArt, a body `v:shape` with a `v:textpath`, is shown as a text shape
/// holding its string in the textpath's font and the shape's colour, bent by the warp of its WordArt
/// shape, not dropped; a textpath turned off or with an empty string draws nothing.
#[test]
fn vml_textpath_in_body_is_shown() {
    let read = |shape: &str| {
        let body = format!("<w:p><w:r><w:t>Before</w:t></w:r><w:r><w:pict>{shape}</w:pict></w:r></w:p>");
        doc4me_docx::read(&docx(&body, &[], &[])).unwrap()
    };
    let art = r##"<v:shape type="#_x0000_t136" style="position:absolute;width:300pt;height:60pt" fillcolor="#336699" stroked="f"><v:textpath style="font-family:&quot;Impact&quot;;font-size:1pt" string="Sale"/></v:shape>"##;
    let d = read(art);
    let objs = &paras(&d)[0].objects;
    assert_eq!(objs.len(), 1);
    let InlineObject::Shape { story: Some(id), w, h, .. } = &objs[0] else { panic!("not a text shape: {:?}", objs[0]) };
    assert_eq!((*w, *h), (300.0, 60.0));
    let p = d.parts.get(id).unwrap().blocks[0].as_para().unwrap();
    assert_eq!(p.text, "Sale");
    assert_eq!(p.runs[0].props.font.as_deref(), Some("Impact"));
    assert_eq!(p.runs[0].props.color, Some(TextColor::Rgb(Rgb(0x33, 0x66, 0x99))));

    // Its WordArt shape bends the text: shapetype 144 (Arch Up) is DrawingML's `textArchUp`.
    let warp = |shape: &str| match &paras(&read(shape))[0].objects[..] {
        [InlineObject::Shape { extra, .. }] => extra.warp.as_ref().map(|w| w.preset.clone()),
        other => panic!("not one shape: {other:?}"),
    };
    assert_eq!(warp(&art.replace("_x0000_t136", "_x0000_t144")).as_deref(), Some("textArchUp"));
    assert_eq!(warp(&art.replace("_x0000_t136", "_x0000_t175")).as_deref(), Some("textCanDown"));
    assert_eq!(warp(art).as_deref(), Some("textPlain"));

    assert!(paras(&read(&art.replace("<v:textpath ", r#"<v:textpath on="f" "#)))[0].objects.is_empty());
    assert!(paras(&read(&art.replace(r#"string="Sale""#, r#"string=" ""#)))[0].objects.is_empty());
}

/// Issue: a file with Word's watermark keeps it through save and reopen: the same
/// watermark, the same headers with the same text and paragraphs, one shape per header written;
/// header WordArt that isn't a watermark doesn't become one on the way.
#[test]
fn word_watermark_survives_save() {
    let shape = |id: &str, text: &str| {
        format!(
            r##"<w:r><w:pict><v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" path="m0,0l21600,0m0,21600l21600,21600e"><v:textpath on="t" fitshape="t"/></v:shapetype><v:shape id="{id}" type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:412pt;height:247pt;rotation:315;z-index:-251657216;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" fillcolor="silver" stroked="f"><v:fill opacity=".5"/><v:textpath style="font-family:&quot;Calibri Light&quot;;font-size:1pt" string="{text}"/></v:shape></w:pict></w:r>"##
        )
    };
    let hdr = |inner: &str| {
        format!(r#"<w:hdr {W_NS}><w:p>{inner}<w:r><w:t>Header label</w:t></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p></w:hdr>"#)
    };
    let h1 = hdr(&shape("PowerPlusWaterMarkObject1", "CONFIDENTIAL"));
    let h2 = hdr(&shape("PowerPlusWaterMarkObject2", "CONFIDENTIAL"));
    let body = r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rIdH"/><w:headerReference w:type="first" r:id="rIdF"/><w:titlePg/></w:sectPr>"#;
    let rels = [("rIdH", "header", "header1.xml"), ("rIdF", "header", "header2.xml")];
    let d = doc4me_docx::read(&docx(body, &rels, &[("word/header1.xml", &h1), ("word/header2.xml", &h2)])).unwrap();
    let wm = d.settings.watermark.clone().expect("watermark");
    let bytes = doc4me_docx::write(&d).unwrap();
    let d2 = doc4me_docx::read(&bytes).unwrap();
    assert_eq!(d2.settings.watermark, Some(wm));
    let headers = |d: &Document| {
        let mut v: Vec<Vec<String>> = [d.last_section.headers.default, d.last_section.headers.first]
            .iter()
            .map(|id| d.parts[&id.unwrap()].blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect())
            .collect();
        v.push(vec![d.parts.len().to_string()]);
        v
    };
    assert_eq!(headers(&d2), headers(&d));
    assert_eq!(headers(&d2)[0], vec!["Header label".to_string(), "Second line".to_string()]);
    let mut z = crate::craft_zip::Archive::open(&bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    for name in ["word/header1.xml", "word/header2.xml"] {
        let xml = String::from_utf8(z.read(name, 16 << 20).unwrap().unwrap()).unwrap();
        assert_eq!(xml.matches("<v:shape ").count(), 1, "{name}");
    }

    // A header logo in WordArt isn't a watermark, so none is written.
    let logo = r##"<w:r><w:pict><v:shape type="#_x0000_t136" style="position:absolute;width:120pt;height:30pt;mso-position-horizontal:left" fillcolor="navy"><v:textpath string="ACME"/></v:shape></w:pict></w:r>"##;
    let d = doc4me_docx::read(&docx(body, &rels, &[("word/header1.xml", &hdr(logo)), ("word/header2.xml", &hdr(""))])).unwrap();
    assert_eq!(d.settings.watermark, None);
    let d2 = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert_eq!(d2.settings.watermark, None);
}

// ---- charts and OLE objects written back ----

const CHART_XML: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#;
/// Stands in for the chart's workbook: opaque bytes, never opened.
const WORKBOOK: &str = "PK\u{3}\u{4} not really a workbook";
const COLORS_XML: &str = r#"<cs:colorStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" meth="cycle" id="10"/>"#;
const CT_CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const CT_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// A package holding one inline chart (3 × 1.5 in) with its workbook and colour style parts.
fn chart_docx() -> Vec<u8> {
    let body = r#"<w:p><w:r><w:t>Sales</w:t></w:r><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="2743200" cy="1371600"/><wp:docPr id="1" name="Chart 1"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId7"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let chart_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" Target="../embeddings/Microsoft_Excel_Worksheet.xlsx"/><Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2011/relationships/chartColorStyle" Target="colors1.xml"/></Relationships>"#;
    let types = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="xlsx" ContentType="{CT_XLSX}"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/charts/chart1.xml" ContentType="{CT_CHART}"/><Override PartName="/word/charts/colors1.xml" ContentType="application/vnd.ms-office.chartcolorstyle+xml"/></Types>"#
    );
    docx(
        body,
        &[("rId7", "chart", "charts/chart1.xml")],
        &[
            ("[Content_Types].xml", &types),
            ("word/charts/chart1.xml", CHART_XML),
            ("word/charts/_rels/chart1.xml.rels", chart_rels),
            ("word/charts/colors1.xml", COLORS_XML),
            ("word/embeddings/Microsoft_Excel_Worksheet.xlsx", WORKBOOK),
        ],
    )
}

/// The entries of a zip, by name.
fn unzip(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut z = crate::craft_zip::Archive::open(bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    let names: Vec<String> = z.names().map(|n| n.into_owned()).collect();
    let mut out = std::collections::BTreeMap::new();
    for name in names {
        let b = z.read(&name, 16 << 20).unwrap().unwrap();
        out.insert(name, b);
    }
    out
}

fn text(files: &std::collections::BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(files.get(name).unwrap_or_else(|| panic!("no {name} in {:?}", files.keys())).clone()).unwrap()
}

/// Values of attribute `attr` on the elements named `el` (in written order).
fn attr_values(xml: &str, el: &str, attr: &str) -> Vec<String> {
    let start = |s: &str| format!(" {}", s.split('>').next().unwrap_or(""));
    xml.split(&format!("<{el} "))
        .skip(1)
        .filter_map(|s| start(s).split(&format!(" {attr}=\"")).nth(1)?.split('"').next().map(str::to_string))
        .collect()
}

/// (type, target) of relationship `id` in a relationships part.
fn rel(rels: &str, id: &str) -> (String, String) {
    let r = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap_or_else(|| panic!("no {id} in {rels}"));
    let get = |a: &str| r.split(&format!("{a}=\"")).nth(1).unwrap().split('"').next().unwrap().to_string();
    (get("Type"), get("Target"))
}

/// Package part a relationship target of `from_dir` names.
fn part_at(from_dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Checks a written chart: its part and the parts it relates to are all in the package, with the
/// original bytes and content types. Returns the chart's part name.
fn check_chart(files: &std::collections::BTreeMap<String, Vec<u8>>, rid: &str) -> String {
    let (kind, target) = rel(&text(files, "word/_rels/document.xml.rels"), rid);
    assert!(kind.ends_with("/chart"), "{kind}");
    let chart = part_at("word", &target);
    assert_eq!(text(files, &chart), CHART_XML);
    let (dir, file) = chart.rsplit_once('/').unwrap();
    let chart_rels = text(files, &format!("{dir}/_rels/{file}.rels"));
    let (kind, wb) = rel(&chart_rels, "rId1");
    assert!(kind.ends_with("/package"), "{kind}");
    let wb = part_at(dir, &wb);
    assert_eq!(files.get(&wb).map(Vec::as_slice), Some(WORKBOOK.as_bytes()), "{wb}");
    let (kind, colors) = rel(&chart_rels, "rId2");
    assert!(kind.ends_with("/chartColorStyle"), "{kind}");
    assert_eq!(text(files, &part_at(dir, &colors)), COLORS_XML);
    let types = text(files, "[Content_Types].xml");
    assert!(types.contains(&format!(r#"PartName="/{chart}" ContentType="{CT_CHART}""#)), "{types}");
    assert!(types.contains(&format!(r#"PartName="/{wb}" ContentType="{CT_XLSX}""#)), "{types}");
    chart
}

fn graphics(d: &Document) -> Vec<InlineObject> {
    paras(d).iter().flat_map(|p| p.objects.iter()).filter(|o| matches!(o, InlineObject::Graphic { .. })).cloned().collect()
}

// ---- Office 2016 charts (cx:chart) written back with their fallback picture ----

const CHARTEX_NS: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const CHARTEX_XML: &str = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><cx:chartData><cx:externalData r:id="rId1" cx:autoUpdate="0"/></cx:chartData><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="boxWhisker"/></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#;
const CT_CHARTEX: &str = "application/vnd.ms-office.chartex+xml";

/// A package holding one box & whisker chart the way Word writes it: the `cx:chart` in an
/// `mc:Choice` requiring `requires` (bound to `requires_ns`), a picture of it in the `mc:Fallback`.
fn chartex_docx(requires: &str, requires_ns: &str) -> Vec<u8> {
    chartex_docx_linked(requires, requires_ns, false)
}

/// [`chartex_docx`], its drawing linked to a web address (`wp:docPr/a:hlinkClick`) when `link`,
/// after a first choice linked elsewhere, which needs a namespace no reader knows, so a reader
/// takes the chart's choice.
fn chartex_docx_linked(requires: &str, requires_ns: &str, link: bool) -> Vec<u8> {
    let click = if link { r#"<a:hlinkClick r:id="rIdWeb"/>"# } else { "" };
    let other = if link {
        r#"<mc:Choice xmlns:w99="urn:example:unsupported" Requires="w99"><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="254000" cy="254000"/><wp:docPr id="9" name="Other"><a:hlinkClick r:id="rIdOther"/></wp:docPr><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Choice>"#
    } else {
        ""
    };
    let frame = format!(
        r#"<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="2743200" cy="1371600"/><wp:docPr id="1" name="Chart 1">{click}</wp:docPr><wp:cNvGraphicFramePr/>"#
    );
    let body = format!(
        r#"<w:p><w:r><w:t>Spread</w:t></w:r><w:r><mc:AlternateContent>{other}<mc:Choice xmlns:{requires}="{requires_ns}" Requires="{requires}"><w:drawing>{frame}<a:graphic><a:graphicData uri="{CHARTEX_NS}"><cx:chart xmlns:cx="{CHARTEX_NS}" r:id="rIdCx"/></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Choice><mc:Fallback><w:drawing>{frame}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="Chart 1"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdPic"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2743200" cy="1371600"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Fallback></mc:AlternateContent></w:r></w:p>"#
    );
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W_NS}><w:body>{body}</w:body></w:document>"#);
    let doc_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdCx" Type="http://schemas.microsoft.com/office/2014/relationships/chartEx" Target="charts/chartEx1.xml"/><Relationship Id="rIdPic" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rIdWeb" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/chart" TargetMode="External"/><Relationship Id="rIdOther" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/other" TargetMode="External"/></Relationships>"#;
    let chart_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" Target="../embeddings/Microsoft_Excel_Worksheet.xlsx"/><Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2011/relationships/chartColorStyle" Target="colors1.xml"/></Relationships>"#;
    let types = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="xlsx" ContentType="{CT_XLSX}"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/charts/chartEx1.xml" ContentType="{CT_CHARTEX}"/><Override PartName="/word/charts/colors1.xml" ContentType="application/vnd.ms-office.chartcolorstyle+xml"/></Types>"#
    );
    zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("word/charts/chartEx1.xml", CHARTEX_XML.as_bytes()),
        ("word/charts/_rels/chartEx1.xml.rels", chart_rels.as_bytes()),
        ("word/charts/colors1.xml", COLORS_XML.as_bytes()),
        ("word/embeddings/Microsoft_Excel_Worksheet.xlsx", WORKBOOK.as_bytes()),
        ("word/media/image1.png", b"fallback picture bytes"),
    ])
}

#[test]
fn office_2016_chart_keeps_its_chart_part_and_fallback_through_saves() {
    // Word binds `cx1`… to the chart type's own namespace; Apache POI's sample binds `cx`.
    for (requires, requires_ns) in [("cx1", "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex"), ("cx", CHARTEX_NS)] {
        let mut d = doc4me_docx::read(&chartex_docx(requires, requires_ns)).unwrap();
        for _ in 0..2 {
            let g = graphics(&d);
            let [InlineObject::Graphic { w, graphic, .. }] = g.as_slice() else { panic!("{requires}: {g:?}") };
            assert_eq!(*w, 216.0);
            assert!(
                graphic.items.iter().any(|i| matches!(i, doc4me_doc::graphic::GraphicItem::Image { media, .. } if d.media.contains_key(media))),
                "{requires}: the chart shows its fallback picture"
            );
            let files = unzip(&doc4me_docx::write(&d).unwrap());
            let body = text(&files, "word/document.xml");
            assert_eq!(attr_values(&body, "mc:Choice", "Requires"), [requires], "{body}");
            assert!(body.contains(&format!(r#"xmlns:{requires}="{requires_ns}""#)), "{requires} is declared: {body}");
            let doc_rels = text(&files, "word/_rels/document.xml.rels");
            let [cx_id] = attr_values(&body, "cx:chart", "r:id").try_into().unwrap_or_else(|_| panic!("chart lost: {body}"));
            let (kind, target) = rel(&doc_rels, &cx_id);
            assert!(kind.ends_with("/chartEx"), "{kind}");
            let chart = part_at("word", &target);
            assert_eq!(text(&files, &chart), CHARTEX_XML);
            let types = text(&files, "[Content_Types].xml");
            assert!(types.contains(&format!(r#"PartName="/{chart}" ContentType="{CT_CHARTEX}""#)), "{types}");
            let (dir, file) = chart.rsplit_once('/').unwrap();
            let (_, wb) = rel(&text(&files, &format!("{dir}/_rels/{file}.rels")), "rId1");
            assert_eq!(files.get(&part_at(dir, &wb)).map(Vec::as_slice), Some(WORKBOOK.as_bytes()));
            let fallback = body.split("<mc:Fallback>").nth(1).unwrap_or_else(|| panic!("no fallback: {body}"));
            let [pic_id] = attr_values(fallback, "a:blip", "r:embed").try_into().unwrap_or_else(|_| panic!("fallback picture lost: {body}"));
            assert_eq!(files.get(&part_at("word", &rel(&doc_rels, &pic_id).1)).map(Vec::as_slice), Some(&b"fallback picture bytes"[..]));
            assert!(attr_values(&body, "wp:docPr", "name").iter().all(|n| n.starts_with("Chart ")), "{body}");
            let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
            d = doc4me_docx::read(&zip(&entries)).unwrap();
        }
    }
}

/// a link on an Office 2016 chart's drawing is the chart's link (not an earlier choice's),
/// and saving keeps it on both branches (the writer rebuilds their frames).
#[test]
fn a_link_on_an_office_2016_charts_drawing_is_kept() {
    let mut d = doc4me_docx::read(&chartex_docx_linked("cx1", "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex", true)).unwrap();
    for _ in 0..2 {
        let p = d.body[0].as_para().unwrap();
        let off = p.object_offsets().into_iter().find(|o| matches!(p.object_at(*o), Some(InlineObject::Graphic { .. }))).unwrap();
        assert_eq!(p.props_of_char(off).link.as_deref(), Some("https://example.com/chart"));
        let files = unzip(&doc4me_docx::write(&d).unwrap());
        let body = text(&files, "word/document.xml");
        let ids = attr_values(&body, "a:hlinkClick", "r:id");
        assert_eq!(ids.len(), 2, "on the chart and its fallback picture: {body}");
        assert_eq!(rel(&text(&files, "word/_rels/document.xml.rels"), &ids[0]).1, "https://example.com/chart");
        let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
        d = doc4me_docx::read(&zip(&entries)).unwrap();
    }
}

#[test]
fn resized_office_2016_chart_resizes_its_fallback_too() {
    let mut d = doc4me_docx::read(&chartex_docx("cx1", "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex")).unwrap();
    if let Some(Block::Para(p)) = d.body.first_mut().map(std::sync::Arc::make_mut)
        && let Some(InlineObject::Graphic { w, h, .. }) = p.objects.first_mut()
    {
        (*w, *h) = (288.0, 144.0);
    }
    let body = text(&unzip(&doc4me_docx::write(&d).unwrap()), "word/document.xml");
    assert_eq!(attr_values(&body, "wp:extent", "cx"), ["3657600", "3657600"], "{body}");
}

#[test]
fn an_unqualified_relationship_attribute_round_trips() {
    // A producer that left the relationship prefix out: the VML picture names its image with an
    // unqualified `id`. The reader resolves it (the alias `El::attr` accepts), the writer keeps
    // the attribute and gives it the id the new package holds the image under.
    let body = r##"<w:p><w:r><w:object w:dxaOrig="1440" w:dyaOrig="720"><v:shape id="_x0000_i1025" type="#_x0000_t75" style="width:72pt;height:36pt" o:ole=""><v:imagedata id="rId8" o:title=""/></v:shape><o:OLEObject Type="Embed" ProgID="Package" ShapeID="_x0000_i1025" DrawAspect="Content" ObjectID="_1000000001" r:id="rId9"/></w:object></w:r></w:p>"##;
    let picture = "\u{89}PNG stand-in";
    let ole = "\u{d0}\u{cf} opaque OLE storage";
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/></Types>"#;
    let bytes = docx(
        body,
        &[("rId8", "image", "media/image1.png"), ("rId9", "oleObject", "embeddings/oleObject1.bin")],
        &[("[Content_Types].xml", types), ("word/media/image1.png", picture), ("word/embeddings/oleObject1.bin", ole)],
    );
    let d = doc4me_docx::read(&bytes).unwrap();
    let Some(InlineObject::Image { ole: Some(_), .. }) = paras(&d)[0].objects.first() else { panic!("{:?}", paras(&d)[0].objects) };

    let out = doc4me_docx::write(&d).unwrap();
    let files = unzip(&out);
    let body = text(&files, "word/document.xml");
    let rels = text(&files, "word/_rels/document.xml.rels");
    // The attribute is still unqualified, and names the image the new package holds.
    let [pic_id] = attr_values(&body, "v:imagedata", "id").try_into().unwrap();
    let (kind, target) = rel(&rels, &pic_id);
    assert!(kind.ends_with("/image"), "{kind}");
    assert_eq!(files.get(&part_at("word", &target)).map(Vec::as_slice), Some(picture.as_bytes()));
    // The object itself is kept whole, as before.
    let [ole_id] = attr_values(&body, "o:OLEObject", "r:id").try_into().unwrap();
    let (kind, target) = rel(&rels, &ole_id);
    assert!(kind.ends_with("/oleObject"), "{kind}");
    assert_eq!(files.get(&part_at("word", &target)).map(Vec::as_slice), Some(ole.as_bytes()));
}

#[test]
fn signature_line_round_trips() {
    // Insert › Signature Line: a VML picture (the line, its X and the signer drawn in a metafile)
    // with an `o:signatureline` that makes it signable in Word. Saving keeps it a signature line,
    // not a plain picture; a VML picture without one still becomes a DrawingML picture.
    let body = r##"<w:p><w:r><w:pict><v:shapetype id="_x0000_t75" coordsize="21600,21600" o:spt="75" o:preferrelative="t" path="m@4@5l@4@11@9@11@9@5xe" filled="f" stroked="f"><v:path o:extrusionok="f" gradientshapeok="t" o:connecttype="rect"/><o:lock v:ext="edit" aspectratio="t"/></v:shapetype><v:shape id="_x0000_i1025" type="#_x0000_t75" alt="Signature line" style="width:192pt;height:96pt"><v:imagedata r:id="rId8" o:title=""/><o:lock v:ext="edit" ungrouping="t" rotation="t" cropping="t" verticies="t" text="t" grouping="t"/><o:signatureline v:ext="edit" id="{00000000-0000-0000-0000-000000000001}" provid="{00000000-0000-0000-0000-000000000000}" o:suggestedsigner="A. Example" o:suggestedsigner2="Director" showsigndate="f" issignatureline="t"/></v:shape></w:pict></w:r><w:r><w:pict><v:shape style="width:72pt;height:36pt" alt="plain"><v:imagedata r:id="rId8" o:title=""/></v:shape></w:pict></w:r></w:p>"##;
    let picture = "\u{89}PNG stand-in";
    let types =
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/></Types>"#;
    let bytes = docx(body, &[("rId8", "image", "media/image1.png")], &[("[Content_Types].xml", types), ("word/media/image1.png", picture)]);
    let d = doc4me_docx::read(&bytes).unwrap();
    let objects = &paras(&d)[0].objects;
    let [InlineObject::Image { w, alt, ole: Some(_), .. }, InlineObject::Image { ole: None, .. }] = objects.as_slice() else { panic!("{objects:?}") };
    assert_eq!((*w, alt.as_str()), (192.0, "Signature line"));

    // Resized in Doc4Me.
    let mut doc = d.clone();
    if let Some(doc4me_doc::Block::Para(p)) = doc.body.first_mut().map(std::sync::Arc::make_mut)
        && let Some(InlineObject::Image { w, h, .. }) = p.objects.first_mut()
    {
        (*w, *h) = (144.0, 72.0);
    }
    let out = doc4me_docx::write(&doc).unwrap();
    let files = unzip(&out);
    let body = text(&files, "word/document.xml");
    let rels = text(&files, "word/_rels/document.xml.rels");
    assert_eq!(attr_values(&body, "o:signatureline", "o:suggestedsigner"), ["A. Example"]);
    assert_eq!(attr_values(&body, "o:signatureline", "o:suggestedsigner2"), ["Director"]);
    assert_eq!(attr_values(&body, "v:shape", "style"), ["width:144pt;height:72pt"]);
    assert_eq!(attr_values(&body, "v:shapetype", "id"), ["_x0000_t75"]);
    let [pic_id] = attr_values(&body, "v:imagedata", "r:id").try_into().unwrap();
    let (kind, target) = rel(&rels, &pic_id);
    assert!(kind.ends_with("/image"), "{kind}");
    assert_eq!(files.get(&part_at("word", &target)).map(Vec::as_slice), Some(picture.as_bytes()));
    assert_eq!(body.matches("<w:drawing>").count(), 1, "only the plain picture becomes a DrawingML picture");

    let back = doc4me_docx::read(&out).unwrap();
    assert!(matches!(paras(&back)[0].objects.first(), Some(InlineObject::Image { w: 144.0, ole: Some(_), .. })));
}

/// The first object of the first paragraph, made mutable.
fn first_object(doc: &mut Document) -> &mut InlineObject {
    let Some(doc4me_doc::Block::Para(p)) = doc.body.first_mut().map(std::sync::Arc::make_mut) else { panic!("a paragraph") };
    p.objects.first_mut().expect("an object")
}

/// A package with `styles`, a theme (accent1 4472C4, accent2 ED7D31, major font "Major Face") and,
/// when given, `settings`.
fn themed_docx(body: &str, styles: &str, settings: Option<&str>) -> Document {
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements><a:clrScheme name="T"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="T"><a:majorFont><a:latin typeface="Major Face"/></a:majorFont><a:minorFont><a:latin typeface="Minor Face"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;
    let styles = format!(
        r#"<w:styles {W_NS}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>{styles}</w:styles>"#
    );
    let mut doc_rels = vec![("rId1", "styles", "styles.xml"), ("rId2", "theme", "theme/theme1.xml")];
    let mut extra = vec![("word/styles.xml", styles.as_str()), ("word/theme/theme1.xml", theme)];
    let settings = settings.map(|s| format!(r#"<w:settings {W_NS}>{s}</w:settings>"#));
    if let Some(s) = &settings {
        doc_rels.push(("rId3", "settings", "settings.xml"));
        extra.push(("word/settings.xml", s.as_str()));
    }
    doc4me_docx::read(&docx(body, &doc_rels, &extra)).unwrap()
}

/// Within one step per channel: Word's tint and shade round differently from ours in the last bit.
fn near(c: Option<TextColor>, want: Rgb) -> bool {
    matches!(c, Some(TextColor::Rgb(Rgb(r, g, b))) if r.abs_diff(want.0) <= 1 && g.abs_diff(want.1) <= 1 && b.abs_diff(want.2) <= 1)
}

/// `w:shd w:val="nil"` paints nothing despite its fill: a CV template's red cell showed over the name.
#[test]
fn nil_shading_paints_no_fill() {
    let body = r#"
<w:tbl><w:tblGrid><w:gridCol w:w="200"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>
 <w:tc><w:tcPr><w:shd w:val="nil" w:color="auto" w:fill="C00000"/></w:tcPr><w:p/></w:tc>
 <w:tc><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="C00000"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>
<w:p><w:pPr><w:shd w:val="nil" w:fill="C00000" w:themeFill="accent2"/></w:pPr><w:r><w:rPr><w:shd w:val="nil" w:color="C00000" w:fill="C00000"/></w:rPr><w:t>x</w:t></w:r></w:p>"#;
    let d = read_body(body);
    let Block::Table(t) = &*d.body[0] else { panic!("table first") };
    assert_eq!(t.rows[0].cells[0].props.shading, None);
    assert_eq!(t.rows[0].cells[1].props.shading, Some(Rgb(0xC0, 0, 0)));
    let p = paras(&d);
    assert_eq!(p[0].props.shading, None);
    assert_eq!(p[0].props_of_char(0).shading, None);
}

/// A border's theme colour wins over its stale `w:color`: a template's white rule showed as black.
#[test]
fn border_theme_colour_wins_over_the_fixed_colour() {
    let body = r#"
<w:p><w:pPr><w:pBdr><w:top w:val="single" w:sz="4" w:color="000000" w:themeColor="background1"/><w:left w:val="single" w:sz="4" w:color="FF0000"/></w:pBdr></w:pPr><w:r><w:rPr><w:bdr w:val="single" w:sz="4" w:color="auto" w:themeColor="accent2"/></w:rPr><w:t>x</w:t></w:r></w:p>
<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:color="000000" w:themeColor="accent1"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcBorders><w:left w:val="single" w:sz="4" w:color="000000" w:themeColor="accent6" w:themeShade="BF"/></w:tcBorders></w:tcPr><w:p/></w:tc></w:tr></w:tbl>
<w:p/>
<w:sectPr><w:pgBorders><w:top w:val="single" w:sz="4" w:color="000000" w:themeColor="text2"/></w:pgBorders></w:sectPr>"#;
    let styles = r#"<w:style w:type="table" w:styleId="T"><w:name w:val="T"/><w:tblPr><w:tblBorders><w:bottom w:val="single" w:sz="4" w:color="000000" w:themeColor="accent3"/></w:tblBorders></w:tblPr></w:style>"#;
    let d = themed_docx(body, styles, None);
    let p = paras(&d);
    let pb = p[0].props.borders.unwrap();
    assert_eq!(pb.top.and_then(|b| b.color), Some(Rgb(0xFF, 0xFF, 0xFF)));
    assert_eq!(pb.left.and_then(|b| b.color), Some(Rgb(0xFF, 0, 0)), "no theme colour keeps the fixed one");
    assert_eq!(p[0].props_of_char(0).border.and_then(|b| b.color), Some(Rgb(0xED, 0x7D, 0x31)));
    let Block::Table(t) = &*d.body[1] else { panic!("table second") };
    assert_eq!(t.props.borders.and_then(|b| b.top).and_then(|b| b.color), Some(Rgb(0x44, 0x72, 0xC4)));
    let cell = t.rows[0].cells[0].props.borders.and_then(|b| b.left).and_then(|b| b.color);
    assert!(near(cell.map(TextColor::Rgb), Rgb(0x53, 0x81, 0x35)), "{cell:?}");
    assert_eq!(d.last_section.page_borders.and_then(|b| b.top).and_then(|b| b.color), Some(Rgb(0x44, 0x54, 0x6A)));
    let st = d.styles.get("T").and_then(|s| s.table.as_ref()).and_then(|t| t.borders);
    assert_eq!(st.and_then(|b| b.bottom).and_then(|b| b.color), Some(Rgb(0xA5, 0xA5, 0xA5)));
}

/// Given both `themeTint` and `themeShade`, Word applies the tint alone, for text colours,
/// shading and borders (MS-OI29500 17.3.2.6 b, 17.4.32 a; MS-OE376 2.3.2.3 a).
#[test]
fn theme_tint_wins_over_theme_shade() {
    let both = r#"w:themeColor="accent1" w:themeTint="99" w:themeShade="7F""#;
    let body = format!(
        r#"<w:p><w:pPr><w:pBdr><w:top w:val="single" w:sz="4" w:color="000000" {both}/></w:pBdr></w:pPr><w:r><w:rPr><w:color w:val="000000" {both}/><w:bdr w:val="single" w:sz="4" w:color="000000" {both}/><w:shd w:val="clear" w:color="auto" w:fill="000000" w:themeFill="accent1" w:themeFillTint="99" w:themeFillShade="7F"/></w:rPr><w:t>a</w:t></w:r></w:p>"#
    );
    let d = themed_docx(&body, "", None);
    let p = paras(&d);
    let ch = p[0].props_of_char(0);
    // accent1 4472C4 lightened by tint 99 alone, as Word writes it into w:val.
    let tinted = Rgb(0x8E, 0xAA, 0xDB);
    assert!(near(ch.color, tinted), "text colour {:?}", ch.color);
    let run_border = ch.border.and_then(|b| b.color).map(TextColor::Rgb);
    assert!(near(run_border, tinted), "text border {run_border:?}");
    let para_border = p[0].props.borders.and_then(|b| b.top).and_then(|b| b.color).map(TextColor::Rgb);
    assert!(near(para_border, tinted), "paragraph border {para_border:?}");
    assert!(near(ch.shading.map(TextColor::Rgb), tinted), "shading {:?}", ch.shading);
}

/// a level with numFmt none and literal text (`RESPONSE:`) labels its paragraph with that
/// text, as in Word, and keeps both through a save.
#[test]
fn a_none_level_s_literal_text_is_its_label() {
    use doc4me_doc::numbering::Counters;
    use doc4me_doc::section::NumFormat;
    let numbering = format!(
        r#"<w:numbering {W_NS}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="none"/><w:lvlText w:val="RESPONSE:"/><w:pPr><w:ind w:left="1440" w:hanging="1440"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let body = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>X</w:t></w:r></w:p>"#;
    let bytes = docx(body, &[("rId1", "numbering", "numbering.xml")], &[("word/numbering.xml", &numbering)]);
    let label = |d: &Document| {
        let n = paras(d).first().and_then(|p| p.props.numbering)?;
        Counters::default().next_label(&d.numbering, n.num, n.level).map(|l| l.0)
    };
    let d = doc4me_docx::read(&bytes).unwrap();
    assert_eq!(label(&d).as_deref(), Some("RESPONSE:"));
    let back = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert_eq!(
        back.numbering.level(1, 0).map(|l| (l.format, l.text.as_str(), l.indent, l.hanging)),
        Some((NumFormat::None, "RESPONSE:", 72.0, 72.0))
    );
    assert_eq!(label(&back).as_deref(), Some("RESPONSE:"));
}

/// One anchored Word shape (`wps:wsp` inside `mc:AlternateContent`, as Word writes them) with
/// shape properties `sppr`, style `style` and extra `wsp` content.
fn anchored_wsp(name: &str, cx: u32, cy: u32, sppr: &str, style: &str, extra: &str) -> String {
    format!(
        r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>12700</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>25400</wp:posOffset></wp:positionV><wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/><wp:docPr id="1" name="{name}"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp>{extra}<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>{sppr}</wps:spPr>{style}<wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:line from="0,0" to="1pt,2pt"/></w:pict></mc:Fallback></mc:AlternateContent></w:r>"#
    )
}

/// A rounded rectangle's corner is its `adj` (100000ths of the shorter side), read, capped and
/// written back; without one, and for presets only drawn as rounded rectangles, the default.
#[test]
fn rounded_rectangle_corners_are_read_and_saved() {
    let geom = |prst: &str, av: &str| {
        format!(r#"<a:prstGeom prst="{prst}"><a:avLst>{av}</a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="D9D9D9"/></a:solidFill>"#)
    };
    let gd = |fmla: &str| format!(r#"<a:gd name="adj" fmla="{fmla}"/>"#);
    let body = [
        geom("roundRect", &gd("val 3565")),
        geom("roundRect", ""),
        geom("roundRect", &gd("val 90000")),
        geom("roundRect", &gd("val -20")),
        geom("roundRect", &gd("*/ 1 2 3")),
        geom("roundRect", r#"<a:gd name="adj1" fmla="val 100"/>"#),
        geom("wedgeRoundRectCallout", &gd("val 3565")),
    ]
    .iter()
    .map(|sppr| anchored_wsp("Rounded", 2540000, 1270000, sppr, "", "<wps:cNvSpPr/>"))
    .collect::<String>();
    let corners = |d: &Document| -> Vec<(ShapeKind, Option<u32>)> {
        paras(d)[0]
            .objects
            .iter()
            .filter_map(|o| match o {
                InlineObject::Shape { kind, extra, .. } => Some((*kind, extra.corner)),
                _ => None,
            })
            .collect()
    };
    let rounded = ShapeKind::RoundedRectangle;
    let callout = ShapeKind::from_preset("wedgeRoundRectCallout").unwrap();
    let expected =
        vec![(rounded, Some(3565)), (rounded, None), (rounded, Some(50_000)), (rounded, Some(0)), (rounded, None), (rounded, None), (callout, None)];
    let d = read_body(&format!("<w:p>{body}</w:p>"));
    assert_eq!(corners(&d), expected);
    let bytes = doc4me_docx::write(&d).unwrap();
    let mut zip = crate::craft_zip::Archive::open(&bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    let xml = String::from_utf8(zip.read("word/document.xml", 16 << 20).unwrap().unwrap()).unwrap();
    assert!(xml.contains(r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 3565"/></a:avLst></a:prstGeom>"#), "{xml}");
    assert_eq!(corners(&doc4me_docx::read(&bytes).unwrap()), expected);
}

/// The right arrow's shapetype as Word writes it (ECMA-376 Part 4 `v:shapetype`, `o:spt` 13).
const VML_RIGHT_ARROW_TYPE: &str = r#"<v:shapetype id="_x0000_t13" coordsize="21600,21600" o:spt="13" adj="16200,5400" path="m@0,l@0@1,0@1,0@2@0@2@0,21600,21600,10800xe"><v:stroke joinstyle="miter"/><v:formulas><v:f eqn="val #0"/><v:f eqn="val #1"/></v:formulas><v:path o:connecttype="custom"/></v:shapetype>"#;

/// hostile shape type numbers and references are skipped, never a panic.
#[test]
fn vml_preset_hostile_types_never_panic() {
    let shapes = [
        r##"<v:shape o:spt="99999999999999999999999" style="width:9pt;height:9pt"/>"##,
        r##"<v:shape o:spt="-13" style="width:9pt;height:9pt"/>"##,
        r##"<v:shape o:spt="" type="#_x0000_t" style="width:9pt;height:9pt"/>"##,
        r##"<v:shape type="#_x0000_t13abc" style="width:9pt;height:9pt"/>"##,
        r##"<v:shape type="#" style="width:9pt;height:9pt"/>"##,
        r##"<v:shape type="#_x0000_tépée" style="width:9pt;height:9pt"/>"##,
        r##"<v:shapetype id="x" o:spt="nope"/><v:shape type="#x" style="width:9pt;height:9pt"/>"##,
        r##"<v:shape type="#_x0000_t13" style="width:-1e39pt;height:NaNpt" fillcolor="#zzz" strokeweight="1e30pt"/>"##,
    ];
    let body: String = shapes.iter().map(|s| format!("<w:p><w:r><w:pict>{s}</w:pict></w:r></w:p>")).collect();
    let d = read_body(&body);
    for (i, p) in paras(&d).iter().enumerate().take(7) {
        assert!(p.objects.is_empty(), "shape {i}: {:?}", p.objects);
    }
    match paras(&d)[7].objects.first() {
        Some(InlineObject::Shape { kind: ShapeKind::Arrow, w, h, stroke_width, .. }) => {
            assert!(w.is_finite() && h.is_finite() && *w >= 0.0 && *h >= 0.0 && *stroke_width <= 100.0)
        }
        o => panic!("{o:?}"),
    }
}

/// The text of the first text box in `d`.
fn part_text_box(d: &Document) -> String {
    let story = paras(d)[0].objects.iter().find_map(|o| match o {
        InlineObject::Shape { kind: ShapeKind::TextBox, story, .. } => *story,
        _ => None,
    });
    story.and_then(|id| d.parts.get(&id)).map(|p| p.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()).unwrap_or_default()
}

/// Word's cover pages place their shapes relative to the page's size, wrapped in
/// `mc:AlternateContent` with an offset as the Fallback, and draw their freeforms back to the
/// start without `a:close`. Both shapes are read: placed at the offset, and filled.
#[test]
fn cover_page_relative_position_and_freeform_drawn_back_to_its_start() {
    let geom = r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="0" y="90"/></a:lnTo><a:cubicBezTo><a:pt x="30" y="100"/><a:pt x="70" y="100"/><a:pt x="100" y="90"/></a:cubicBezTo><a:lnTo><a:pt x="100" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="0"/></a:lnTo></a:path><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="50"/></a:moveTo><a:lnTo><a:pt x="100" y="50"/></a:lnTo></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="0E2841"/></a:solidFill>"#;
    let pct = r#"<mc:AlternateContent><mc:Choice Requires="wp14"><wp:positionV relativeFrom="page"><wp14:pctPosVOffset>4500</wp14:pctPosVOffset></wp:positionV></mc:Choice><mc:Fallback><wp:positionV relativeFrom="page"><wp:posOffset>480695</wp:posOffset></wp:positionV></mc:Fallback></mc:AlternateContent>"#;
    let shape = anchored_wsp("Freeform 1", 5486400, 5334000, geom, "", "<wps:cNvSpPr/>")
        .replace(r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>25400</wp:posOffset></wp:positionV>"#, pct);
    let check = |d: &Document| {
        let objs = &paras(d)[0].objects;
        let InlineObject::Shape { kind, float, freeform: Some(f), .. } = &objs[0] else { panic!("{:?}", objs[0]) };
        assert_eq!(*kind, ShapeKind::Freeform);
        assert_eq!((float.v_rel, float.v_align, float.y), (Anchor::Page, None, 480695.0 / 12700.0), "the Fallback's offset");
        let closed: Vec<bool> = f.paths.iter().map(|p| p.closed).collect();
        assert_eq!(closed, [true, false], "a path back at its start is closed and filled; an open line isn't");
    };
    let d = read_body(&format!("<w:p>{shape}</w:p>"));
    check(&d);
    check(&doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap());
}

// ---- native Word ink: opaque preservation, never re-encoded as Doc4Me freeforms ----

const INK_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingInk";
const INK_XML: &str = r##"<ink xmlns="http://www.w3.org/2003/InkML"><definitions><context xml:id="ctx"><inkSource xml:id="src"><traceFormat><channel name="X" type="integer" units="cm"/><channel name="Y" type="integer" units="cm"/></traceFormat></inkSource></context><brush xml:id="blue"><brushProperty name="color" value="#2563EB"/><brushProperty name="width" value="0.08" units="cm"/></brush></definitions><trace contextRef="#ctx" brushRef="#blue">0 0, 1 1, 2 0</trace></ink>"##;
const INK_TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/ink/ink1.xml" ContentType="application/inkml+xml"/><Default Extension="png" ContentType="image/png"/></Types>"#;

fn ink_docx(fallback: bool, alias: bool) -> Vec<u8> {
    let content = r#"<q:contentPart xmlns:q="http://schemas.microsoft.com/office/word/2010/wordml" r:id="rInk"><q:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></q:xfrm></q:contentPart>"#;
    let drawing = format!(
        r#"<w:drawing><wp:inline><wp:extent cx="1828800" cy="914400"/><wp:docPr id="1" name="Study ink"/><a:graphic><a:graphicData uri="{INK_NS}">{content}</a:graphicData></a:graphic></wp:inline></w:drawing>"#
    );
    let prefix = if alias { "pen" } else { "wpi" };
    let markup = if fallback {
        format!(
            r##"<mc:AlternateContent><mc:Choice xmlns:{prefix}="{INK_NS}" Requires="{prefix}">{drawing}</mc:Choice><mc:Fallback><w:pict><v:shape id="preview" style="width:144pt;height:72pt"><v:imagedata r:id="rPreview"/></v:shape></w:pict></mc:Fallback></mc:AlternateContent>"##
        )
    } else {
        drawing
    };
    let body = format!("<w:p><w:r><w:t>Original</w:t></w:r></w:p><w:p><w:r>{markup}</w:r></w:p>");
    let mut relationships = vec![("rInk", "customXml", "ink/ink1.xml")];
    let mut extra = vec![("[Content_Types].xml", INK_TYPES), ("word/ink/ink1.xml", INK_XML)];
    if fallback {
        relationships.push(("rPreview", "image", "media/preview.png"));
        extra.push(("word/media/preview.png", "original preview bytes"));
    }
    docx(&body, &relationships, &extra)
}

fn check_ink(files: &std::collections::BTreeMap<String, Vec<u8>>) -> String {
    let body = text(files, "word/document.xml");
    let [id] = attr_values(&body, "w14:contentPart", "r:id").try_into().unwrap_or_else(|_| panic!("ink reference lost: {body}"));
    let (kind, target) = rel(&text(files, "word/_rels/document.xml.rels"), &id);
    assert!(kind.ends_with("/customXml"));
    let part = part_at("word", &target);
    assert_eq!(text(files, &part), INK_XML);
    assert!(text(files, "[Content_Types].xml").contains(&format!(r#"PartName="/{part}" ContentType="application/inkml+xml""#)));
    part
}

#[test]
fn native_ink_survives_unrelated_edit_and_two_saves() {
    let mut d = doc4me_docx::read(&ink_docx(false, false)).unwrap();
    let g = graphics(&d);
    assert_eq!(g.len(), 1, "native ink must remain a model object");
    let InlineObject::Graphic { graphic, .. } = &g[0] else { panic!() };
    assert_eq!(graphic.kind.noun(), "ink");
    assert!(graphic.source.is_some());
    assert!(!graphic.items.is_empty(), "a missing preview must not silently leave a blank frame");
    let p = std::sync::Arc::make_mut(&mut d.body[0]);
    let Block::Para(p) = p else { panic!() };
    p.delete(0, p.len()).unwrap();
    p.insert_text(0, "Edited", &Default::default()).unwrap();
    for _ in 0..2 {
        let out = doc4me_docx::write(&d).unwrap();
        let files = unzip(&out);
        check_ink(&files);
        assert!(text(&files, "word/document.xml").contains("Edited"));
        d = doc4me_docx::read(&out).unwrap();
        assert_eq!(graphics(&d).len(), 1);
    }
}

#[test]
fn direct_native_ink_content_part_survives_unrelated_edit_and_two_saves() {
    let body = r#"<w:p><w:r><w:t>Original</w:t></w:r><w:r><w:contentPart r:id="rInk"/></w:r></w:p>"#;
    let mut d = doc4me_docx::read(&docx(
        body,
        &[("rInk", "customXml", "ink/ink1.xml")],
        &[("[Content_Types].xml", INK_TYPES), ("word/ink/ink1.xml", INK_XML)],
    ))
    .unwrap();
    assert_eq!(graphics(&d).len(), 1, "direct native ink must remain a model object");
    let p = std::sync::Arc::make_mut(&mut d.body[0]);
    let Block::Para(p) = p else { panic!() };
    p.delete(0, 8).unwrap();
    p.insert_text(0, "Edited", &Default::default()).unwrap();
    for _ in 0..2 {
        let out = doc4me_docx::write(&d).unwrap();
        let files = unzip(&out);
        let body = text(&files, "word/document.xml");
        assert!(body.contains("<w:contentPart"), "direct content part must stay direct: {body}");
        let [id] = attr_values(&body, "w:contentPart", "r:id").try_into().unwrap();
        let (kind, target) = rel(&text(&files, "word/_rels/document.xml.rels"), &id);
        assert!(kind.ends_with("/customXml"));
        let part = part_at("word", &target);
        assert_eq!(text(&files, &part), INK_XML);
        assert!(text(&files, "[Content_Types].xml").contains(&format!(r#"PartName="/{part}" ContentType="application/inkml+xml""#)));
        d = doc4me_docx::read(&out).unwrap();
        assert_eq!(graphics(&d).len(), 1);
    }
}

#[test]
fn native_ink_keeps_alternate_content_and_preview_with_renamed_prefixes() {
    for alias in [false, true] {
        let mut d = doc4me_docx::read(&ink_docx(true, alias)).unwrap();
        let g = graphics(&d);
        assert_eq!(g.len(), 1, "fallback must not replace native ink");
        let InlineObject::Graphic { graphic, .. } = &g[0] else { panic!() };
        assert!(
            graphic.items.iter().any(|item| matches!(item, doc4me_doc::graphic::GraphicItem::Image { media, .. } if d.media.contains_key(media)))
        );
        for _ in 0..2 {
            let out = doc4me_docx::write(&d).unwrap();
            let files = unzip(&out);
            check_ink(&files);
            let body = text(&files, "word/document.xml");
            assert!(body.contains("<mc:AlternateContent>") && body.contains("<mc:Fallback>"));
            let [id] = attr_values(&body, "v:imagedata", "r:id").try_into().unwrap();
            let (kind, target) = rel(&text(&files, "word/_rels/document.xml.rels"), &id);
            assert!(kind.ends_with("/image"));
            assert_eq!(text(&files, &part_at("word", &target)), "original preview bytes");
            d = doc4me_docx::read(&out).unwrap();
            assert_eq!(graphics(&d).len(), 1);
        }
    }
}

#[test]
fn native_ink_missing_part_uses_available_fallback() {
    let bytes = ink_docx(true, true);
    let mut files = unzip(&bytes);
    files.remove("word/ink/ink1.xml");
    let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let d = doc4me_docx::read(&zip(&entries)).unwrap();
    assert!(graphics(&d).is_empty());
    assert!(paras(&d).iter().flat_map(|p| &p.objects).any(|o| matches!(o, InlineObject::Image { .. })));
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    assert!(!text(&files, "word/document.xml").contains("w14:contentPart"));
    assert!(files.values().any(|bytes| bytes == b"original preview bytes"));
}

#[test]
fn native_ink_missing_optional_preview_keeps_native_part() {
    let mut files = unzip(&ink_docx(true, false));
    files.remove("word/media/preview.png");
    let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let d = doc4me_docx::read(&zip(&entries)).unwrap();
    assert_eq!(graphics(&d).len(), 1);
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    check_ink(&files);
    assert!(!text(&files, "word/document.xml").contains("<mc:Fallback>"));
}

#[test]
fn native_ink_requires_the_bound_namespace_and_ink_content_type() {
    for wrong_namespace in [true, false] {
        let mut files = unzip(&ink_docx(true, false));
        let name = if wrong_namespace { "word/document.xml" } else { "[Content_Types].xml" };
        let old = text(&files, name);
        let changed = if wrong_namespace {
            old.replace(&format!(r#"xmlns:wpi="{INK_NS}""#), r#"xmlns:wpi="urn:future:unsupported""#)
        } else {
            old.replace("application/inkml+xml", "application/xml")
        };
        files.insert(name.into(), changed.into_bytes());
        let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
        let d = doc4me_docx::read(&zip(&entries)).unwrap();
        assert!(graphics(&d).is_empty());
        assert!(paras(&d).iter().flat_map(|p| &p.objects).any(|o| matches!(o, InlineObject::Image { .. })));
    }
}

#[test]
fn native_ink_copies_have_independent_parts_and_current_frames() {
    let mut d = doc4me_docx::read(&ink_docx(true, false)).unwrap();
    let [mut object] = graphics(&d).try_into().unwrap();
    let InlineObject::Graphic { w, h, float, .. } = &mut object else { panic!() };
    (*w, *h) = (288.0, 144.0);
    *float = doc4me_doc::para::Float { wrap: Wrap::Square, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 72.0, y: 36.0, ..Default::default() };
    let mut p = Paragraph::new();
    p.insert_object(0, object.clone(), &Default::default()).unwrap();
    p.insert_object(p.len(), object, &Default::default()).unwrap();
    d.body = vec![doc4me_doc::para_block(p)];
    let out = doc4me_docx::write(&d).unwrap();
    let files = unzip(&out);
    let body = text(&files, "word/document.xml");
    let ids = attr_values(&body, "w14:contentPart", "r:id");
    assert_eq!(ids.len(), 2);
    let parts: Vec<_> = ids.iter().map(|id| part_at("word", &rel(&text(&files, "word/_rels/document.xml.rels"), id).1)).collect();
    assert_ne!(parts[0], parts[1]);
    for part in parts {
        assert_eq!(text(&files, &part), INK_XML);
    }
    assert_eq!(attr_values(&body, "wp:extent", "cx"), ["3657600", "3657600"]);
    assert_eq!(attr_values(&body, "a:ext", "cx"), ["3657600", "3657600"]);
    assert_eq!(attr_values(&body, "v:shape", "style"), ["width:288pt;height:144pt", "width:288pt;height:144pt"]);
    assert_eq!(body.matches("<wp:posOffset>914400</wp:posOffset>").count(), 2);
    let back = doc4me_docx::read(&out).unwrap();
    let g = graphics(&back);
    assert_eq!(g.len(), 2);
    for object in g {
        let InlineObject::Graphic { w, h, float, .. } = object else { panic!() };
        assert_eq!((w, h, float.x, float.y), (288.0, 144.0, 72.0, 36.0));
    }
}

#[test]
fn native_ink_markup_limit_does_not_write_a_dangling_reference() {
    let mut files = unzip(&ink_docx(false, false));
    let body = text(&files, "word/document.xml").replace("<a:graphicData ", &format!(r#"<a:graphicData padding="{}" "#, "x".repeat(1024 * 1024 + 1)));
    files.insert("word/document.xml".into(), body.into_bytes());
    let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let d = doc4me_docx::read(&zip(&entries)).unwrap();
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    assert!(!text(&files, "word/document.xml").contains("w14:contentPart"));
}

// ---- native Word ink as a member of a group or a drawing canvas (gap 2) ----

const GROUP_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup";
const CANVAS_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas";
const W14_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordml";

/// A rectangle member `name` at `x` (EMU) in its group's space.
fn rect_member(name: &str, x: u32) -> String {
    format!(
        r#"<wps:wsp><wps:cNvPr id="{x}" name="{name}"/><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="{x}" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp>"#
    )
}

/// A native-ink member (`w14:contentPart`) at `x` (EMU), optionally inside `mc:AlternateContent`
/// with a picture fallback.
fn ink_member(x: u32, fallback: bool) -> String {
    let content = format!(
        r#"<w14:contentPart xmlns:w14="{W14_NS}" bwMode="auto" r:id="rInk"><w14:nvContentPartPr><w14:cNvPr id="9" name="Ink 9"/><w14:cNvContentPartPr/></w14:nvContentPartPr><w14:xfrm><a:off x="{x}" y="0"/><a:ext cx="914400" cy="457200"/></w14:xfrm></w14:contentPart>"#
    );
    if !fallback {
        return content;
    }
    format!(
        r#"<mc:AlternateContent><mc:Choice xmlns:wpi="{INK_NS}" Requires="wpi">{content}</mc:Choice><mc:Fallback><pic:pic><pic:nvPicPr><pic:cNvPr id="9" name="Ink 9"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rPreview"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="{x}" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></mc:Fallback></mc:AlternateContent>"#
    )
}

/// A document whose second paragraph holds a group (or canvas) of a rectangle, `ink` and another
/// rectangle, in that order.
fn nested_ink_docx(canvas: bool, ink: &str, fallback: bool) -> Vec<u8> {
    let members = format!("{}{ink}{}", rect_member("Before", 0), rect_member("After", 1828800));
    let graphic = if canvas {
        format!(r#"<a:graphicData uri="{CANVAS_URI}"><wpc:wpc xmlns:wpc="{CANVAS_URI}"><wpc:bg/><wpc:whole/>{members}</wpc:wpc></a:graphicData>"#)
    } else {
        format!(
            r#"<a:graphicData uri="{GROUP_URI}"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2743200" cy="914400"/><a:chOff x="0" y="0"/><a:chExt cx="2743200" cy="914400"/></a:xfrm></wpg:grpSpPr>{members}</wpg:wgp></a:graphicData>"#
        )
    };
    let body = format!(
        r#"<w:p><w:r><w:t>Original</w:t></w:r></w:p><w:p><w:r><w:drawing><wp:inline><wp:extent cx="2743200" cy="914400"/><wp:docPr id="1" name="Group 1"/><a:graphic>{graphic}</a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    );
    let mut relationships = vec![("rInk", "customXml", "ink/ink1.xml")];
    let mut extra = vec![("[Content_Types].xml", INK_TYPES), ("word/ink/ink1.xml", INK_XML)];
    if fallback {
        relationships.push(("rPreview", "image", "media/preview.png"));
        extra.push(("word/media/preview.png", "original preview bytes"));
    }
    docx(&body, &relationships, &extra)
}

/// The members of the one group or canvas in `d`.
fn group_children(d: &Document) -> Vec<doc4me_doc::para::GroupChild> {
    let groups: Vec<_> = paras(d)
        .iter()
        .flat_map(|p| p.objects.iter())
        .filter_map(|o| match o {
            InlineObject::Group { children, .. } => Some(children.clone()),
            _ => None,
        })
        .collect();
    let [children] = groups.try_into().unwrap_or_else(|g: Vec<_>| panic!("expected one group, found {}", g.len()));
    children
}

fn assert_ink_between_rects(d: &Document) {
    let c = group_children(d);
    let kinds: Vec<_> = c
        .iter()
        .map(|c| match &c.obj {
            InlineObject::Shape { .. } => "shape",
            InlineObject::Graphic { graphic, .. } if graphic.kind.noun() == "ink" => "ink",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["shape", "ink", "shape"], "the ink member keeps its place among the members");
    let ink = &c[1];
    assert_eq!((ink.x, ink.y), (72.0, 0.0));
    let InlineObject::Graphic { w, h, .. } = &ink.obj else { panic!() };
    assert_eq!((*w, *h), (72.0, 36.0));
}

fn edit_first_para(d: &mut Document) {
    let p = std::sync::Arc::make_mut(&mut d.body[0]);
    let Block::Para(p) = p else { panic!() };
    p.delete(0, p.len()).unwrap();
    p.insert_text(0, "Edited", &Default::default()).unwrap();
}

#[test]
fn native_ink_in_a_group_or_canvas_survives_unrelated_edit_and_two_saves() {
    for canvas in [false, true] {
        for fallback in [false, true] {
            let what = format!("canvas {canvas}, fallback {fallback}");
            let mut d = doc4me_docx::read(&nested_ink_docx(canvas, &ink_member(914400, fallback), fallback)).unwrap();
            assert_ink_between_rects(&d);
            edit_first_para(&mut d);
            for _ in 0..2 {
                let out = doc4me_docx::write(&d).unwrap();
                let files = unzip(&out);
                check_ink(&files);
                let body = text(&files, "word/document.xml");
                assert!(body.contains("Edited"));
                let at = |s: &str| body.find(s).unwrap_or_else(|| panic!("{s} missing ({what}): {body}"));
                let ink = at("<w14:contentPart");
                assert!(at("<wps:wsp") < ink && body.rfind("<wps:wsp").unwrap() > ink, "member order lost ({what}): {body}");
                assert!(body.contains("<w14:nvContentPartPr>") && body.contains(r#"name="Ink 9""#), "{what}: {body}");
                let xfrm = &body[ink..];
                let xfrm = &xfrm[xfrm.find("<w14:xfrm").unwrap()..];
                assert_eq!(attr_values(xfrm, "a:off", "x").first().map(String::as_str), Some("914400"), "{what}");
                assert_eq!(attr_values(xfrm, "a:ext", "cx").first().map(String::as_str), Some("914400"), "{what}");
                if fallback {
                    assert!(body.contains("<mc:Fallback>"), "{what}: {body}");
                    let [id] = attr_values(&body, "a:blip", "r:embed").try_into().unwrap();
                    let (_, target) = rel(&text(&files, "word/_rels/document.xml.rels"), &id);
                    assert_eq!(text(&files, &part_at("word", &target)), "original preview bytes");
                }
                d = doc4me_docx::read(&out).unwrap();
                assert_ink_between_rects(&d);
            }
        }
    }
}

#[test]
fn native_ink_in_a_group_shows_its_fallback_picture() {
    let d = doc4me_docx::read(&nested_ink_docx(false, &ink_member(914400, true), true)).unwrap();
    let c = group_children(&d);
    let InlineObject::Graphic { graphic, .. } = &c[1].obj else { panic!() };
    assert!(
        graphic.items.iter().any(|item| matches!(item, doc4me_doc::graphic::GraphicItem::Image { media, .. } if d.media.contains_key(media))),
        "{:?}",
        graphic.items
    );
}

#[test]
fn native_ink_in_a_nested_group_is_written_at_its_place_in_the_outer_group() {
    // The inner group doubles its members: 1 inch of its space is 2 inches of the outer group's.
    let inner = format!(
        r#"<wpg:grpSp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="914400" y="0"/><a:ext cx="1828800" cy="1828800"/><a:chOff x="0" y="0"/><a:chExt cx="914400" cy="914400"/></a:xfrm></wpg:grpSpPr>{}</wpg:grpSp>"#,
        ink_member(0, false)
    );
    let d = doc4me_docx::read(&nested_ink_docx(false, &inner, false)).unwrap();
    let c = group_children(&d);
    let ink = c.iter().find(|c| matches!(c.obj, InlineObject::Graphic { .. })).expect("ink member kept");
    let InlineObject::Graphic { w, h, .. } = &ink.obj else { panic!() };
    assert_eq!((ink.x, ink.y, *w, *h), (72.0, 0.0, 144.0, 72.0));
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    check_ink(&files);
    let body = text(&files, "word/document.xml");
    let xfrm = &body[body.find("<w14:xfrm").unwrap()..];
    assert_eq!(attr_values(xfrm, "a:off", "x").first().map(String::as_str), Some("914400"));
    assert_eq!(attr_values(xfrm, "a:ext", "cx").first().map(String::as_str), Some("1828800"));
    assert_eq!(attr_values(xfrm, "a:ext", "cy").first().map(String::as_str), Some("914400"));
}

/// Ink parts share the custom XML relationship type with real custom XML stores: the store is
/// carried as before, the ink part only with the ink that refers to it.
#[test]
fn custom_xml_store_beside_native_ink_is_kept_and_ink_leaves_no_orphan() {
    const STORE: &str = r#"<?xml version="1.0" encoding="UTF-8"?><data xmlns="urn:example:store"><item>kept</item></data>"#;
    let types = INK_TYPES.replace("<Default ", r#"<Override PartName="/customXml/item1.xml" ContentType="application/xml"/><Default "#);
    let mut files = unzip(&nested_ink_docx(false, &ink_member(914400, false), false));
    let rels = text(&files, "word/_rels/document.xml.rels").replace(
        "</Relationships>",
        r#"<Relationship Id="rStore" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="../customXml/item1.xml"/></Relationships>"#,
    );
    files.insert("word/_rels/document.xml.rels".into(), rels.into_bytes());
    files.insert("[Content_Types].xml".into(), types.into_bytes());
    files.insert("customXml/item1.xml".into(), STORE.as_bytes().to_vec());
    let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let mut d = doc4me_docx::read(&zip(&entries)).unwrap();
    let out = unzip(&doc4me_docx::write(&d).unwrap());
    check_ink(&out);
    assert!(out.values().any(|b| b == STORE.as_bytes()), "the store is kept");
    assert_eq!(out.values().filter(|b| *b == INK_XML.as_bytes()).count(), 1, "one ink part, not a second copy as a store");
    // Without the ink the store stays and the ink part goes.
    d.body.truncate(1);
    let out = unzip(&doc4me_docx::write(&d).unwrap());
    assert!(out.values().any(|b| b == STORE.as_bytes()), "the store is kept");
    assert!(!out.values().any(|b| b == INK_XML.as_bytes()), "orphan ink part: {:?}", out.keys().collect::<Vec<_>>());
    assert!(!text(&out, "[Content_Types].xml").contains("inkml"));
    assert_eq!(text(&out, "word/_rels/document.xml.rels").matches("/customXml\"").count(), 1, "only the store's relationship");
}

#[test]
fn deleting_drawing_level_native_ink_writes_no_orphan_ink_part() {
    for fallback in [false, true] {
        let mut d = doc4me_docx::read(&ink_docx(fallback, false)).unwrap();
        assert_eq!(graphics(&d).len(), 1);
        d.body.truncate(1);
        let files = unzip(&doc4me_docx::write(&d).unwrap());
        assert!(!files.values().any(|b| b == INK_XML.as_bytes()), "orphan ink part: {:?}", files.keys().collect::<Vec<_>>());
        assert!(!text(&files, "[Content_Types].xml").contains("inkml"));
        assert!(!text(&files, "word/_rels/document.xml.rels").contains("customXml"));
    }
}

/// A group member's ink taken out of its group (not something Doc4Me's commands do: Ungroup
/// refuses such a group) can't be written as a stand-alone drawing: it is left out whole, never
/// written in the wrong place, and its parts aren't written either.
#[test]
fn group_member_ink_on_its_own_is_left_out_without_orphans() {
    for fallback in [false, true] {
        let d = doc4me_docx::read(&nested_ink_docx(false, &ink_member(914400, fallback), fallback)).unwrap();
        let ink = group_children(&d).into_iter().find(|c| matches!(c.obj, InlineObject::Graphic { .. })).expect("ink member").obj;
        let mut d = d;
        d.body.truncate(1);
        let mut p = Paragraph::new();
        p.insert_object(0, ink, &Default::default()).unwrap();
        d.body.push(doc4me_doc::para_block(p));
        let files = unzip(&doc4me_docx::write(&d).unwrap());
        let body = text(&files, "word/document.xml");
        assert!(!body.contains("contentPart"), "fallback {fallback}: {body}");
        assert!(!files.values().any(|b| b == INK_XML.as_bytes()), "orphan ink part: {:?}", files.keys().collect::<Vec<_>>());
        assert!(!text(&files, "word/_rels/document.xml.rels").contains("customXml"));
    }
}

#[test]
fn deleting_a_group_with_native_ink_writes_no_orphan_ink_part() {
    let mut d = doc4me_docx::read(&nested_ink_docx(false, &ink_member(914400, true), true)).unwrap();
    d.body.truncate(1);
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    assert!(!text(&files, "word/document.xml").contains("contentPart"));
    assert!(!files.values().any(|b| b == INK_XML.as_bytes()), "orphan ink part: {:?}", files.keys().collect::<Vec<_>>());
    assert!(!text(&files, "[Content_Types].xml").contains("inkml"));
    assert!(!text(&files, "word/_rels/document.xml.rels").contains("customXml"));
}

#[test]
fn hostile_native_ink_in_a_group_never_panics() {
    // A dangling relationship, a missing part, or a part that isn't InkML: the ink member is
    // dropped (as drawing-level ink is), the other members stay.
    for fallback in [false, true] {
        for case in ["dangling", "missing", "wrong type"] {
            let mut files = unzip(&nested_ink_docx(false, &ink_member(914400, fallback), fallback));
            match case {
                "dangling" => {
                    let body = text(&files, "word/document.xml").replace(r#"r:id="rInk""#, r#"r:id="rNowhere""#);
                    files.insert("word/document.xml".into(), body.into_bytes());
                }
                "missing" => {
                    files.remove("word/ink/ink1.xml");
                }
                _ => {
                    let types = text(&files, "[Content_Types].xml").replace("application/inkml+xml", "application/xml");
                    files.insert("[Content_Types].xml".into(), types.into_bytes());
                }
            }
            let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
            let d = doc4me_docx::read(&zip(&entries)).unwrap();
            let c = group_children(&d);
            assert!(!c.iter().any(|c| matches!(c.obj, InlineObject::Graphic { .. })), "{case}");
            // With a picture fallback the picture takes the ink's place.
            let pictures = c.iter().filter(|c| matches!(c.obj, InlineObject::Image { .. })).count();
            assert_eq!(c.len(), if fallback { 3 } else { 2 }, "{case}, fallback {fallback}");
            assert_eq!(pictures, usize::from(fallback), "{case}");
            let out = unzip(&doc4me_docx::write(&d).unwrap());
            assert!(!text(&out, "word/document.xml").contains("contentPart"), "{case}");
        }
    }
    // A garbled ink part is kept as it is: InkML stays opaque.
    let mut files = unzip(&nested_ink_docx(true, &ink_member(914400, false), false));
    files.insert("word/ink/ink1.xml".into(), vec![0xff, 0x00, b'<', 0xfe]);
    let entries: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let d = doc4me_docx::read(&zip(&entries)).unwrap();
    let out = unzip(&doc4me_docx::write(&d).unwrap());
    assert!(out.values().any(|b| b == &[0xff, 0x00, b'<', 0xfe]));
}

/// Word draws a table of contents' entry links without the Hyperlink character style (measured in
/// Word for Windows); the import drops the style from them, keeping the link. A Hyperlink-styled run
/// outside a hyperlink, and a hyperlink in another field, keep it.
#[test]
fn toc_entry_links_lose_the_hyperlink_style() {
    let styles = format!(
        r#"<w:styles {W_NS}><w:style w:type="paragraph" w:styleId="Normal" w:default="1"><w:name w:val="Normal"/></w:style>
        <w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0066FF"/><w:u w:val="single"/></w:rPr></w:style></w:styles>"#
    );
    let field = |instr: &str, inner: &str| {
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{instr}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{inner}</w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let link =
        |t: &str| format!(r#"<w:hyperlink w:anchor="_Toc1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>{t}</w:t></w:r></w:hyperlink>"#);
    let body = [
        field(r#" TOC \o "1-3" \h \z \u "#, &link("entry")),
        field(" TOC ", r#"<w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>styled</w:t></w:r>"#),
        field(" QUOTE x ", &link("quoted")),
        format!("<w:p>{}</w:p>", link("plain")),
        r#"<w:p><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:r><w:t>Target</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#.to_string(),
    ]
    .concat();
    let d = doc4me_docx::read(&docx(&body, &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
    let run = |word: &str| {
        paras(&d).into_iter().find_map(|p| p.text.find(word).map(|at| p.props_of_char(at).clone())).unwrap_or_else(|| panic!("no run with {word}"))
    };
    let entry = run("entry");
    assert_eq!((entry.style.as_deref(), entry.link.as_deref()), (None, Some("#_Toc1")), "a TOC entry: plain, still a link");
    assert_eq!(run("styled").style.as_deref(), Some("Hyperlink"), "not in a hyperlink: kept");
    assert_eq!(run("quoted").style.as_deref(), Some("Hyperlink"), "another field: kept");
    assert_eq!(run("plain").style.as_deref(), Some("Hyperlink"), "outside fields: kept");
}

/// Localized Word (Spanish: `Hipervnculo`) and older files (`Hyperlnk`) give the built-in
/// Hyperlink character style another id; its name stays "Hyperlink". TOC entries carrying it are
/// plain too (#3239: entries showed blue).
#[test]
fn toc_entry_links_lose_a_localized_hyperlink_style() {
    for id in ["Hipervnculo", "Hyperlnk"] {
        let styles = format!(
            r#"<w:styles {W_NS}><w:style w:type="paragraph" w:styleId="Normal" w:default="1"><w:name w:val="Normal"/></w:style>
            <w:style w:type="character" w:styleId="{id}"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style></w:styles>"#
        );
        let link = |t: &str| {
            format!(
                r#"<w:hyperlink w:anchor="_Toc1"><w:r><w:rPr><w:rStyle w:val="{id}"/></w:rPr><w:t>{t}</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF _Toc1 \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:hyperlink>"#
            )
        };
        let body = format!(
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}</w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt><w:p>{}</w:p><w:p><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:r><w:t>Target</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
            link("entry"),
            link("plain")
        );
        let d = doc4me_docx::read(&docx(&body, &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
        let run = |word: &str| {
            paras(&d)
                .into_iter()
                .find_map(|p| p.text.find(word).map(|at| p.props_of_char(at).clone()))
                .unwrap_or_else(|| panic!("no run with {word}"))
        };
        let entry = run("entry");
        assert_eq!((entry.style.as_deref(), entry.link.as_deref()), (None, Some("#_Toc1")), "{id}: a TOC entry: plain, still a link");
        assert_eq!(run("plain").style.as_deref(), Some(id), "{id}: outside fields: kept");
    }
}

/// A style or paragraph whose `w:numPr` gives only a level (`w:ilvl`) takes the list from its
/// style chain (ECMA-376 §17.3.1.19): a Heading 3 based on a numbered Heading 2 is level 3 of the
/// same list. Doc4Me dropped the level, so Heading 3s numbered as Heading 2s (6.15 where Word
/// shows 6.4.5 in NIH's monitoring-plan template).
#[test]
fn a_list_level_without_a_list_takes_the_style_s_list() {
    let styles = format!(
        r#"<w:styles {W_NS}>
        <w:style w:type="paragraph" w:styleId="Normal" w:default="1"><w:name w:val="Normal"/></w:style>
        <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="15"/></w:numPr></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Heading2"/><w:pPr><w:numPr><w:ilvl w:val="2"/></w:numPr></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="Heading4"><w:name w:val="heading 4"/><w:basedOn w:val="Heading3"/><w:pPr><w:numPr><w:ilvl w:val="3"/></w:numPr></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="Loose"><w:name w:val="Loose"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="4"/></w:numPr></w:pPr></w:style>
        </w:styles>"#
    );
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Heading3"/></w:pPr><w:r><w:t>three</w:t></w:r></w:p>
        <w:p><w:pPr><w:pStyle w:val="Heading2"/><w:numPr><w:ilvl w:val="2"/></w:numPr></w:pPr><w:r><w:t>direct level</w:t></w:r></w:p>
        <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/></w:numPr></w:pPr><w:r><w:t>no list anywhere</w:t></w:r></w:p>"#;
    let d = doc4me_docx::read(&docx(body, &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
    let num = |id: &str| d.styles.get(id).and_then(|s| s.para.numbering).map(|n| (n.num, n.level));
    assert_eq!(num("Heading3"), Some((15, 2)), "Heading 3 is level 3 of Heading 2's list");
    assert_eq!(num("Heading4"), Some((15, 3)), "through two level-only styles");
    assert_eq!(num("Loose"), None, "no list in the chain: no numbering");
    let p = paras(&d);
    assert_eq!(d.styles.resolve_para(&p[0].props).numbering.map(|n| (n.num, n.level)), Some((15, 2)));
    assert_eq!(p[1].props.numbering.map(|n| (n.num, n.level)), Some((15, 2)), "a paragraph's own level, its style's list");
    assert_eq!(p[2].props.numbering, None);
    // Saved, a style's level is still a level alone, so its list goes on following the base's.
    let bytes = doc4me_docx::write(&d).unwrap();
    let again = doc4me_docx::read(&bytes).unwrap();
    for (id, level, from_base) in [("Heading2", 1, false), ("Heading3", 2, true), ("Heading4", 3, true)] {
        let st = again.styles.get(id).unwrap();
        assert_eq!((st.para.numbering.map(|n| (n.num, n.level)), st.numbering_from_base), (Some((15, level)), from_base), "{id}");
    }
}

/// `w:hideMark` on a cell is read and written back (it was dropped, and the empty rows NIH's
/// tables collapse with it showed as blank lines).
#[test]
fn cell_hide_mark_reads_and_round_trips() {
    let body = r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/><w:hideMark/></w:tcPr><w:p/></w:tc><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    let hides =
        |d: &Document| -> Vec<bool> {
            d.body
                .iter()
                .find_map(|b| {
                    if let doc4me_doc::Block::Table(t) = &**b { Some(t.rows[0].cells.iter().map(|c| c.props.hide_mark).collect()) } else { None }
                })
                .unwrap()
        };
    let d = read_body(body);
    assert_eq!(hides(&d), [true, false]);
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert_eq!(hides(&again), [true, false]);
}

/// Hostile VML paths and coordinate spaces read without panicking and stay finite.
#[test]
fn hostile_vml_paths_stay_finite() {
    let paths = [
        "m,",
        "l",
        "mxe",
        "m99999999999999999999999999,0l-99999999999999999999,1e",
        "minf,nanlNaN,-inf",
        "m@1,@2l@3,@4nfnse",
        "wa1",
        "c1",
        "m١٢,٣l٤,٥",
        "m0,0c",
        "m0,0v1,2,3",
        "ar0,0,10,10,0,0,10,10at",
        "m0,0r1,1,1,1,1,1,1,1,1,1x x x l",
        "--..,,@@ ,,, xm1.5.5,2..3l+-+,-e",
        "\u{1F600}m1,1l2,2",
        "qbqxqyaeal1,2,3,4,5,6",
    ];
    let spaces = [("0,0", "0,0"), ("-5,-5", "x,y"), ("1e39,x", "-99999999999999999999,99999999999999999999"), ("", ""), ("1,1", "1e308,1e308")];
    for path in paths {
        for (size, origin) in spaces {
            let body = format!(
                r#"<w:p><w:r><w:pict><v:shape style="width:1e30pt;height:-4pt" coordsize="{size}" coordorigin="{origin}" path="{path}" strokecolor="black"/></w:pict></w:r></w:p>"#
            );
            let d = read_body(&body);
            // A path with formulas isn't drawn (they aren't evaluated).
            if path.contains('@') {
                assert!(paras(&d)[0].objects.iter().all(|o| !matches!(o, InlineObject::Shape { freeform: Some(_), .. })), "{path}");
            }
            for o in &paras(&d)[0].objects {
                if let InlineObject::Shape { w, h, freeform: Some(f), .. } = o {
                    assert!(w.is_finite() && h.is_finite() && f.alpha.is_finite(), "{path}");
                    assert!(f.paths.iter().flat_map(|p| &p.pts).all(|[x, y]| x.is_finite() && y.is_finite()), "{path} {size} {origin}");
                    for (pts, _) in f.placed(0.0, 0.0, *w, *h) {
                        assert!(pts.iter().all(|[x, y]| x.is_finite() && y.is_finite()), "{path}");
                    }
                }
            }
            doc4me_docx::write(&d).unwrap();
        }
    }
}

/// Measured in Word for Mac: a `majorBidi`/`minorBidi` theme slot names the theme's font for the
/// script of the settings' `w:themeFontLang/@w:bidi` (the Latin font for a Latin language), else
/// the theme's `a:cs`, else Times New Roman; with no bidi language there, Times New Roman whatever
/// the theme says. The run's own `w:lang` and the inherited fonts play no part. Papers set in
/// `majorBidi` with Office's usual theme (`Arab` → Times New Roman) came out in Calibri Light.
#[test]
fn bidi_theme_slots_follow_the_theme_font_language() {
    let tnr = "Times New Roman";
    // (themeFontLang, a:cs, Arab entries present, run lang) → (majorBidi, minorBidi)
    let cases: &[(Option<&str>, &str, bool, &str, [&str; 2])] = &[
        (None, "", true, "", [tnr, tnr]),
        (None, "Arial", true, r#"<w:lang w:bidi="ar-SA"/>"#, [tnr, tnr]),
        (Some(r#"w:val="en-US""#), "Arial", true, "", [tnr, tnr]),
        (Some(r#"w:bidi="ar-SA""#), "", true, r#"<w:lang w:bidi="he-IL"/>"#, ["Georgia", "Trebuchet MS"]),
        (Some(r#"w:bidi="ar-SA""#), "Arial", true, "", ["Georgia", "Trebuchet MS"]),
        (Some(r#"w:bidi="he-IL""#), "", true, "", ["Courier New", "Comic Sans MS"]),
        (Some(r#"w:bidi="ur-PK""#), "Arial", true, "", ["Georgia", "Trebuchet MS"]),
        (Some(r#"w:bidi="pa-PK""#), "Arial", true, "", ["Georgia", "Trebuchet MS"]),
        (Some(r#"w:bidi="pa-IN""#), "Arial", true, "", ["Arial", "Arial"]),
        (Some(r#"w:bidi="fr-FR""#), "Arial", true, "", ["Verdana", "Impact"]),
        (Some(r#"w:bidi="th-TH""#), "Arial", true, "", ["Arial", "Arial"]),
        (Some(r#"w:bidi="th-TH""#), "", true, "", [tnr, tnr]),
        (Some(r#"w:bidi="ar-SA""#), "Arial", false, "", ["Arial", "Arial"]),
    ];
    for (i, (lang, cs, arab, run_lang, want)) in cases.iter().enumerate() {
        let script = |f: &str| if *arab { format!(r#"<a:font script="Arab" typeface="{f}"/>"#) } else { String::new() };
        let theme = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements><a:fontScheme name="F"><a:majorFont><a:latin typeface="Verdana"/><a:ea typeface=""/><a:cs typeface="{cs}"/>{}<a:font script="Hebr" typeface="Courier New"/></a:majorFont><a:minorFont><a:latin typeface="Impact"/><a:ea typeface=""/><a:cs typeface="{cs}"/>{}<a:font script="Hebr" typeface="Comic Sans MS"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#,
            script("Georgia"),
            script("Trebuchet MS")
        );
        let font_lang = lang.map(|l| format!("<w:themeFontLang {l}/>")).unwrap_or_default();
        let settings = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings {W_NS}>{font_lang}</w:settings>"#);
        let styles = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Andale Mono" w:hAnsi="Andale Mono" w:cs="Andale Mono"/><w:lang w:val="en-US" w:bidi="ar-SA"/></w:rPr></w:rPrDefault></w:docDefaults></w:styles>"#
        );
        let run = |slot: &str| {
            format!(r#"<w:p><w:r><w:rPr><w:rFonts w:asciiTheme="{slot}" w:hAnsiTheme="{slot}"/>{run_lang}</w:rPr><w:t>x</w:t></w:r></w:p>"#)
        };
        let body = [run("majorBidi"), run("minorBidi"), run("majorHAnsi")].concat();
        let rels = [
            ("rId7", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings", "settings.xml"),
            ("rId8", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles", "styles.xml"),
            ("rId9", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "theme/theme1.xml"),
        ];
        let parts = [("word/theme/theme1.xml", theme.as_str()), ("word/settings.xml", settings.as_str()), ("word/styles.xml", styles.as_str())];
        let d = doc4me_docx::read(&docx(&body, &rels, &parts)).unwrap();
        let fonts: Vec<_> = paras(&d).iter().map(|p| p.runs[0].props.font.clone().unwrap_or_default()).collect();
        assert_eq!(fonts, [want[0], want[1], "Verdana"], "case {i}");
    }
}

/// Text set in theme fonts, as Word writes it by default: Thai takes the theme's font for the Thai
/// script, East Asian text the one for the theme's East Asian language, and saving keeps the slots
/// and the theme's fonts, so the text goes on following the theme in Word.
#[test]
fn theme_font_slots_are_resolved_and_kept_through_a_save() {
    use doc4me_doc::props::ThemeFont;
    let theme = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements><a:fontScheme name="F"><a:majorFont><a:latin typeface="Verdana"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="Yu Gothic Light"/><a:font script="Thai" typeface="Angsana New"/></a:majorFont><a:minorFont><a:latin typeface="Tahoma"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="Yu Mincho"/><a:font script="Thai" typeface="Cordia New"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;
    let styles = format!(
        r#"<w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:eastAsiaTheme="majorEastAsia" w:hAnsiTheme="majorHAnsi" w:cstheme="majorBidi"/></w:rPr></w:style></w:styles>"#
    );
    let body = r#"<w:p><w:r><w:t>เนื้อความ</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>หัวเรื่อง</w:t></w:r></w:p><w:p><w:r><w:rPr><w:rFonts w:ascii="Georgia" w:hAnsi="Georgia" w:eastAsia="MS Mincho" w:cs="TH Sarabun New"/></w:rPr><w:t>ตรง</w:t></w:r></w:p>"#;
    let open = |font_lang: &str| {
        let settings = format!(r#"<w:settings {W_NS}>{font_lang}</w:settings>"#);
        let rels = [
            ("rId7", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings", "settings.xml"),
            ("rId8", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles", "styles.xml"),
            ("rId9", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "theme/theme1.xml"),
        ];
        let parts = [("word/theme/theme1.xml", theme), ("word/settings.xml", settings.as_str()), ("word/styles.xml", styles.as_str())];
        doc4me_docx::read(&docx(body, &rels, &parts)).unwrap()
    };
    let shown = |d: &Document| -> Vec<(String, String, Option<String>)> {
        let of = |p: &&Paragraph| {
            let c = d.styles.resolve_char(p.props.style.as_deref(), &p.runs[0].props);
            (c.font, c.font_cs, c.font_ea)
        };
        paras(d).iter().map(of).collect()
    };
    let row = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), Some(c.to_string()));
    let want = vec![
        row("Tahoma", "Cordia New", "Yu Mincho"),
        row("Verdana", "Angsana New", "Yu Gothic Light"),
        row("Georgia", "TH Sarabun New", "MS Mincho"),
    ];
    let d = open(r#"<w:themeFontLang w:val="en-US" w:eastAsia="ja-JP" w:bidi="th-TH"/>"#);
    assert_eq!(shown(&d), want);
    let heading = &d.styles.get("Heading1").unwrap().chr;
    assert_eq!((heading.font_cs_theme, heading.font_ea_theme), (Some(ThemeFont::MajorBidi), Some(ThemeFont::MajorEastAsia)));

    // Saved: the slots, beside the fonts they name, and the theme's fonts for every script.
    let out = doc4me_docx::write(&d).unwrap();
    let parts = unzip(&out);
    let saved = text(&parts, "word/styles.xml");
    for (attr, values) in [
        ("w:cstheme", ["minorBidi", "majorBidi"]),
        ("w:eastAsiaTheme", ["minorEastAsia", "majorEastAsia"]),
        ("w:asciiTheme", ["minorHAnsi", "majorHAnsi"]),
    ] {
        assert_eq!(attr_values(&saved, "w:rFonts", attr), values, "{attr}");
    }
    let saved = text(&parts, "word/theme/theme1.xml");
    assert_eq!(attr_values(&saved, "a:font", "typeface"), ["Yu Gothic Light", "Angsana New", "Yu Mincho", "Cordia New"]);
    assert!(attr_values(&text(&parts, "word/document.xml"), "w:rFonts", "w:cstheme").is_empty(), "a named font has no slot");
    let again = doc4me_docx::read(&out).unwrap();
    assert_eq!(shown(&again), want);
    assert_eq!(again.styles.get("Heading1").unwrap().chr, *heading);

    // A font chosen in place of the theme's drops the slot, which Word would read over it.
    let mut d = again;
    std::sync::Arc::make_mut(&mut d.styles).get_mut("Heading1").unwrap().chr.font_cs = Some("Sarabun".into());
    let saved = text(&unzip(&doc4me_docx::write(&d).unwrap()), "word/styles.xml");
    assert_eq!(attr_values(&saved, "w:rFonts", "w:cstheme"), ["minorBidi"]);

    // No East Asian theme language: the slot names no font, and is kept so; Thai with no
    // complex-script theme language is Times New Roman's, as in Word.
    let d = open(r#"<w:themeFontLang w:val="en-US"/>"#);
    let c = d.styles.resolve_char(Some("Heading1"), &Default::default());
    assert_eq!((c.font_cs.as_str(), c.font_ea), ("Times New Roman", None));
    let saved = text(&unzip(&doc4me_docx::write(&d).unwrap()), "word/styles.xml");
    assert_eq!(attr_values(&saved, "w:rFonts", "w:eastAsiaTheme"), ["minorEastAsia", "majorEastAsia"]);
    assert!(attr_values(&saved, "w:rFonts", "w:eastAsia").is_empty());
}

/// A `w:rFonts` fallback list longer than the reader keeps is cut at the last complete family
/// within the bound, so the family a real list would pick survives while a hostile list cannot
/// cost its whole length in every piece of text drawn in it.
#[test]
fn a_hostile_fallback_list_keeps_its_leading_families() {
    let candidates: Vec<String> = (0..500).map(|i| format!("MissingCandidateFont{i}")).collect();
    let list = format!("{};Source Serif 4", candidates.join(";"));
    let body = format!(r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="{list}" w:hAnsi="{list}"/></w:rPr><w:t>x</w:t></w:r></w:p>"#);
    let d = read_body(&body);
    let c = &d.body[0].as_para().unwrap().runs[0].props;
    let kept = c.font.as_deref().expect("the leading families are kept");
    assert!(kept.len() <= 256, "{} bytes kept", kept.len());
    assert!(kept.starts_with("MissingCandidateFont0"), "{kept}");
    // Every kept entry is a whole family name: the cut lands on a `;`, never inside a name.
    assert!(kept.split(';').all(|f| f.starts_with("MissingCandidateFont") || f.contains("Source Serif")), "{kept}");
    assert!(!kept.ends_with(';'), "no dangling separator: {kept}");
}

/// A real LibreOffice fallback list is read whole: a few families, well under any bound.
#[test]
fn a_real_fallback_list_is_read_whole() {
    let body = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Liberation Sans;Arial" w:hAnsi="Liberation Sans;Arial"/></w:rPr><w:t>x</w:t></w:r></w:p>"#;
    let d = read_body(body);
    let c = &d.body[0].as_para().unwrap().runs[0].props;
    assert_eq!(c.font.as_deref(), Some("Liberation Sans;Arial"));
}

#[test]
fn hyperlink_with_empty_target_is_no_link() {
    // LibreOffice writes `Target=""` for the Hyperlink character style without an address.
    let body = r#"<w:p><w:hyperlink r:id="rId2"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>plain</w:t></w:r></w:hyperlink><w:hyperlink r:id="rId3"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>mail</w:t></w:r></w:hyperlink><w:hyperlink w:anchor="top"><w:r><w:t>jump</w:t></w:r></w:hyperlink></w:p>"#;
    let bytes = docx(body, &[("rId2", "hyperlink", "https://x"), ("rId3", "hyperlink", "mailto:a@example.com")], &[]);
    // Blank the first target and mark the mailto one external (the helper only does that for http).
    let bytes = {
        let mut zr = crate::craft_zip::Archive::open(&bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
        let names: Vec<String> = zr.names().map(|n| n.into_owned()).collect();
        let mut entries = Vec::new();
        for name in names {
            let mut buf = zr.read(&name, 16 << 20).unwrap().unwrap();
            if name == "word/_rels/document.xml.rels" {
                buf = String::from_utf8(buf)
                    .unwrap()
                    .replace("Target=\"https://x\"", "Target=\"\"")
                    .replace("a@example.com\"", "a@example.com\" TargetMode=\"External\"")
                    .into_bytes();
            }
            entries.push((name, buf));
        }
        let refs: Vec<(&str, &[u8])> = entries.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        zip(&refs)
    };
    let doc = doc4me_docx::read(&bytes).unwrap();
    let p = doc.body.iter().find_map(|b| b.as_para()).unwrap();
    assert_eq!(p.plain_text(), "plainmailjump");
    assert_eq!(p.props_of_char(0).link, None);
    assert_eq!(p.props_of_char(0).style.as_deref(), Some("Hyperlink"));
    assert_eq!(p.props_of_char(5).link.as_deref(), Some("mailto:a@example.com"));
    assert_eq!(p.props_of_char(9).link.as_deref(), Some("#top"));
    // Round trip keeps exactly the real links.
    let back = doc4me_docx::read(&doc4me_docx::write(&doc).unwrap()).unwrap();
    let p = back.body.iter().find_map(|b| b.as_para()).unwrap();
    assert_eq!(p.props_of_char(0).link, None);
    assert_eq!(p.props_of_char(5).link.as_deref(), Some("mailto:a@example.com"));
}

#[test]
fn row_table_borders_round_trip() {
    let d = read_body(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>
<w:tr><w:tblPrEx><w:tblBorders><w:top w:val="single" w:sz="8"/><w:insideV w:val="single" w:sz="4"/></w:tblBorders></w:tblPrEx>
<w:trPr><w:trHeight w:val="400"/></w:trPr><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr>
<w:tr><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#,
    );
    let saved = doc4me_docx::write(&d).unwrap();
    let xml = text(&unzip(&saved), "word/document.xml");
    assert!(xml.contains("<w:tblPrEx>"), "row table borders were dropped: {xml}");
    assert!(xml.contains("<w:insideV"));
    let again = doc4me_docx::read(&saved).unwrap();
    assert_eq!(d.body, again.body);
}

#[test]
fn field_result_keeps_run_props() {
    let styles = format!(
        r#"<w:styles {W_NS}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:rPr><w:sz w:val="8"/></w:rPr></w:style><w:style w:type="character" w:styleId="Result"><w:name w:val="Result"/><w:rPr><w:sz w:val="16"/><w:b/></w:rPr></w:style></w:styles>"#
    );
    for result_pr in [r#"<w:sz w:val="16"/><w:b/>"#, r#"<w:rStyle w:val="Result"/>"#, ""] {
        for simple in [false, true] {
            let result = format!(r#"<w:r><w:rPr>{result_pr}</w:rPr><w:t>7</w:t></w:r>"#);
            let field = if simple {
                format!(r#"<w:fldSimple w:instr="PAGE" w:fldLock="1" w:dirty="1">{result}</w:fldSimple>"#)
            } else {
                format!(
                    r#"<w:r><w:rPr><w:sz w:val="6"/><w:i/></w:rPr><w:fldChar w:fldCharType="begin" w:fldLock="1" w:dirty="1"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:sz w:val="40"/></w:rPr><w:t/></w:r>{result}<w:r><w:rPr><w:sz w:val="50"/></w:rPr><w:fldChar w:fldCharType="end"/></w:r>"#
                )
            };
            let body = format!(r#"<w:p><w:r><w:rPr><w:sz w:val="16"/></w:rPr><w:t>Counter </w:t></w:r>{field}</w:p>"#);
            let mut d = doc4me_docx::read(&docx(&body, &[("styles", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
            for _ in 0..2 {
                let p = paras(&d)[0];
                let props = p.props_of_char("Counter ".len());
                assert_eq!(p.props_at(0).size, Some(8.0));
                assert_eq!(props.size, result_pr.starts_with("<w:sz").then_some(8.0), "simple={simple}, result={result_pr}");
                assert_eq!(props.style.as_deref(), result_pr.starts_with("<w:rStyle").then_some("Result"));
                assert_eq!(props.italic, None);
                assert!(
                    matches!(&p.objects[0], InlineObject::Field { instr, result, locked: true, dirty: true, .. } if instr == "PAGE" && result == "7")
                );
                d = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
            }
        }
    }
}

#[test]
fn empty_field_keeps_begin_props() {
    let d = read_body(
        r#"<w:p><w:r><w:rPr><w:sz w:val="12"/><w:i/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:sz w:val="40"/></w:rPr><w:t/></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    );
    let p = paras(&d)[0];
    assert_eq!(p.props_at(0).size, Some(6.0));
    assert_eq!(p.props_at(0).italic, Some(true));
    assert!(matches!(&p.objects[0], InlineObject::Field { result, .. } if result.is_empty()));
}

/// Preserve explicit caps, default missing/unknown caps, and retain caps on unpainted outlines.
#[test]
fn shape_caps_import_and_round_trip() {
    use doc4me_doc::connector::LineCap;
    for (attr, expected) in
        [("", LineCap::Flat), ("flat", LineCap::Flat), ("sq", LineCap::Square), ("rnd", LineCap::Round), ("unknown", LineCap::Flat)]
    {
        for outline in [true, false] {
            let cap = if attr.is_empty() { String::new() } else { format!(r#" cap="{attr}""#) };
            let fill = if outline { r#"<a:solidFill><a:srgbClr val="C00000"/></a:solidFill>"# } else { "<a:noFill/>" };
            let sppr = format!(r#"<a:prstGeom prst="line"/><a:noFill/><a:ln w="12700"{cap}>{fill}</a:ln>"#);
            let body = anchored_wsp("Cap probe", 889000, 0, &sppr, "", "<wps:cNvSpPr/>");
            let d = read_body(&format!("<w:p>{body}</w:p>"));
            let saved = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
            for doc in [&d, &saved] {
                let InlineObject::Shape { extra, .. } = &paras(doc)[0].objects[0] else { panic!("shape") };
                assert_eq!(extra.cap, expected, "{attr:?}, outline={outline}");
            }
        }
    }
}

/// Preserve direct and shapetype-inherited VML end caps through a DrawingML save.
#[test]
fn vml_line_caps_import_and_round_trip() {
    use doc4me_doc::connector::LineCap;
    for (attr, expected) in [("", LineCap::Flat), ("flat", LineCap::Flat), ("square", LineCap::Square), ("round", LineCap::Round)] {
        for inherited in [false, true] {
            let cap = if attr.is_empty() { String::new() } else { format!(r#" endcap="{attr}""#) };
            let stroke = format!("<v:stroke{cap}/>");
            let (base, own) = if inherited { (stroke.as_str(), "") } else { ("", stroke.as_str()) };
            let body = format!(
                r##"<w:p><w:r><w:pict><v:shapetype id="probe" o:spt="32">{base}</v:shapetype><v:shape type="#probe" style="width:40pt;height:1pt" strokecolor="#ff0000">{own}</v:shape></w:pict></w:r></w:p>"##
            );
            let d = read_body(&body);
            let saved = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
            for doc in [&d, &saved] {
                let InlineObject::Shape { extra, .. } = &paras(doc)[0].objects[0] else { panic!("shape") };
                assert_eq!(extra.cap, expected, "{attr:?}, inherited={inherited}");
            }
        }
    }
}

#[test]
fn zero_effects_stay_zero_rotated() {
    const ANGLE_UNITS_PER_DEGREE: i32 = 60_000;

    // ECMA-376 §20.4.2.6: zero effect extents add no space around a rotated picture.
    for degrees in [0, 90, 180, 270] {
        for effects in ["", r#"<wp:effectExtent l="0" t="0" r="0" b="0"/>"#] {
            let body = format!(
                r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="914400" cy="457200"/>{effects}<wp:docPr id="1" name="Synthetic picture"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="rId1"/></pic:blipFill><pic:spPr><a:xfrm rot="{}"><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
                degrees * ANGLE_UNITS_PER_DEGREE
            );
            let d = doc4me_docx::read(&docx(&body, &[("rId1", "image", "media/marker.png")], &[("word/media/marker.png", "synthetic")])).unwrap();
            let (w, h, float) = paras(&d)[0].objects[0].frame().unwrap();
            assert_eq!(float.rot, degrees as f32);
            assert_eq!(float.effect, [0.0; 4], "rotation {degrees} must not invent effects");
            let (px, py) = float.spin_pad(w, h);
            let expected = if degrees % 180 == 0 { (w, h) } else { (h, w) };
            assert!((w + 2.0 * px - expected.0).abs() < 0.001);
            assert!((h + 2.0 * py - expected.1).abs() < 0.001);
        }
    }
}

/// The math namespace, declared on the math element itself (the fixture root doesn't).
const M_NS: &str = r#"xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math""#;

fn equations(p: &Paragraph) -> Vec<(String, bool)> {
    p.objects
        .iter()
        .filter_map(|o| match o {
            InlineObject::Equation { linear, display, .. } => Some((linear.clone(), *display)),
            _ => None,
        })
        .collect()
}

/// an equation straight in the body (EG_BlockLevelElts allows math content) gets a
/// paragraph of its own instead of vanishing.
#[test]
fn body_level_equation_is_kept() {
    let d = read_body(&format!(
        r#"<w:p><w:r><w:t>before</w:t></w:r></w:p><m:oMathPara {M_NS}><m:oMath><m:r><m:t>a=b</m:t></m:r></m:oMath></m:oMathPara><m:oMath {M_NS}><m:r><m:t>c</m:t></m:r></m:oMath><w:p><w:r><w:t>after</w:t></w:r></w:p>"#
    ));
    let ps = paras(&d);
    assert_eq!(ps.len(), 4, "{:?}", ps.iter().map(|p| p.plain_text()).collect::<Vec<_>>());
    assert_eq!(equations(ps[1]), vec![("a=b".to_string(), true)]);
    assert_eq!(equations(ps[2]), vec![("c".to_string(), false)]);
}

/// an equation guarded by markup compatibility (`Requires="m"`) is read as an equation,
/// not replaced by its fallback.
#[test]
fn equation_in_alternate_content_is_read() {
    let d = read_body(&format!(
        r#"<w:p><mc:AlternateContent {M_NS}><mc:Choice Requires="m"><m:oMath><m:r><m:t>x+1</m:t></m:r></m:oMath></mc:Choice><mc:Fallback><w:r><w:t>[picture]</w:t></w:r></mc:Fallback></mc:AlternateContent></w:p>"#
    ));
    let p = paras(&d)[0];
    assert_eq!(equations(p), vec![("x+1".to_string(), false)]);
    assert!(!p.plain_text().contains("[picture]"));
}

/// a table style's row and column band sizes (`w:tblStyleRowBandSize`,
/// `w:tblStyleColBandSize`, ECMA-376 §17.7.6.5 and §17.7.6.7) are read, zero included, and left
/// unset when the file has none, which is how Word reads it: no bands. A style based on one with
/// sizes inherits them.
#[test]
fn table_style_band_sizes_read_as_word_reads_them() {
    let band = r#"<w:tblStylePr w:type="band1Horz"><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="C1E4F5"/></w:tcPr></w:tblStylePr>"#;
    let styles = format!(
        r#"<w:styles {W_NS}>
 <w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style>
 <w:style w:type="table" w:styleId="Missing"><w:name w:val="Missing"/><w:basedOn w:val="TableNormal"/>{band}</w:style>
 <w:style w:type="table" w:styleId="One"><w:name w:val="One"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblStyleColBandSize w:val="1"/></w:tblPr>{band}</w:style>
 <w:style w:type="table" w:styleId="Zero"><w:name w:val="Zero"/><w:basedOn w:val="One"/><w:tblPr><w:tblStyleRowBandSize w:val="0"/></w:tblPr></w:style>
 <w:style w:type="table" w:styleId="Child"><w:name w:val="Child"/><w:basedOn w:val="One"/>{band}</w:style>
</w:styles>"#
    );
    let d = doc4me_docx::read(&docx("<w:p/>", &[("rId1", "styles", "styles.xml")], &[("word/styles.xml", &styles)])).unwrap();
    let sizes = |id: &str| d.styles.table_style(id).map(|t| (t.parts.band_size, t.parts.col_band_size));
    assert_eq!(sizes("Missing"), Some((None, None)), "no sizes: no bands, as in Word");
    assert_eq!(sizes("One"), Some((Some(1), Some(1))));
    assert_eq!(sizes("Zero"), Some((Some(0), Some(1))));
    assert_eq!(sizes("Child"), Some((Some(1), Some(1))), "inherited");
    // Written back as read: still no sizes where there were none.
    let xml = text(&unzip(&doc4me_docx::write(&d).unwrap()), "word/styles.xml");
    let style = |id: &str| {
        let start = xml.find(&format!(r#"w:styleId="{id}""#)).unwrap();
        xml[start..start + xml[start..].find("</w:style>").unwrap()].to_string()
    };
    assert!(!style("Missing").contains("BandSize"), "{}", style("Missing"));
    assert!(style("One").contains(r#"<w:tblStyleRowBandSize w:val="1"/><w:tblStyleColBandSize w:val="1"/>"#), "{}", style("One"));
    assert!(style("Zero").contains(r#"<w:tblStyleRowBandSize w:val="0"/>"#), "{}", style("Zero"));
}

/// a document saved with one of our banded table styles tells Word its band sizes, so Word
/// shades the same rows we do (it reads a style without them as having no bands).
#[test]
fn our_banded_table_styles_write_their_band_sizes() {
    let d = Document::new();
    let xml = text(&unzip(&doc4me_docx::write(&d).unwrap()), "word/styles.xml");
    let start = xml.find(r#"w:styleId="GridTable4AccentBlue""#).expect("Grid Table 4 – Blue is written");
    let style = &xml[start..start + xml[start..].find("</w:style>").unwrap()];
    assert!(style.contains(r#"<w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblStyleColBandSize w:val="1"/>"#), "{style}");
    let back = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert_eq!(back.styles.table_style("GridTable4AccentBlue").map(|t| t.parts.band_size), Some(Some(1)));
}

/// built-in styles and table styles write `w:bCs` beside `w:b` and `w:iCs` beside `w:i` in
/// `word/styles.xml`, so Word and LibreOffice draw Arabic and Hebrew headers and emphasis bold or
/// italic just as Doc4Me does.
#[test]
fn builtin_styles_write_bcs_and_ics_with_b_and_i() {
    let d = Document::new();
    let xml = text(&unzip(&doc4me_docx::write(&d).unwrap()), "word/styles.xml");
    let start = xml.find(r#"w:styleId="GridTable4AccentBlue""#).expect("Grid Table 4 – Blue is written");
    let style = &xml[start..start + xml[start..].find("</w:style>").unwrap()];
    assert!(
        style.contains(r#"<w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:bCs/><w:color w:val="FFFFFF"/></w:rPr>"#),
        "firstRow has w:bCs beside w:b: {style}"
    );
    assert!(
        style.contains(r#"<w:tblStylePr w:type="firstCol"><w:rPr><w:b/><w:bCs/></w:rPr></w:tblStylePr>"#),
        "firstCol has w:bCs beside w:b: {style}"
    );
    for rpr in xml.split("<w:rPr>").skip(1).filter_map(|s| s.split("</w:rPr>").next()) {
        assert_eq!(rpr.contains("<w:b/>"), rpr.contains("<w:bCs/>"), "unpaired w:b / w:bCs in {rpr}");
        assert_eq!(rpr.contains("<w:i/>"), rpr.contains("<w:iCs/>"), "unpaired w:i / w:iCs in {rpr}");
    }
}

#[test]
fn vml_shape_wrap_side_and_anchor_case_insensitivity() {
    let body = r##"<w:p>
        <w:r>
            <w:pict xmlns:w10="urn:schemas-microsoft-com:office:word">
                <v:rect style="position:absolute;width:100pt;height:50pt;mso-position-horizontal-relative:Page;mso-position-vertical-relative:Margin" filled="False" stroked="t">
                    <w10:wrap type="Square" side="left"/>
                </v:rect>
            </w:pict>
        </w:r>
    </w:p>"##;
    let doc = doc4me_docx::read(&docx(body, &[], &[])).unwrap();
    let p = doc.body.iter().find_map(|b| b.as_para()).unwrap();
    let shape = match p.objects.first() {
        Some(InlineObject::Shape { fill, float, .. }) => (fill, float),
        o => panic!("expected shape, got {o:?}"),
    };
    assert_eq!(*shape.0, None);
    assert_eq!(shape.1.wrap, doc4me_doc::para::Wrap::Square);
    assert_eq!(shape.1.wrap_text, doc4me_doc::para::WrapText::Left);
    assert_eq!(shape.1.h_rel, doc4me_doc::para::Anchor::Page);
    assert_eq!(shape.1.v_rel, doc4me_doc::para::Anchor::Margin);
}

#[test]
fn vml_textbox_style_anchor_and_fit() {
    let body = r#"<w:p>
        <w:r>
            <w:pict>
                <v:rect style="width:100pt;height:50pt">
                    <v:textbox style="v-text-anchor:Middle;mso-fit-shape-to-text:True">
                        <w:txbxContent>
                            <w:p><w:r><w:t>Centered text</w:t></w:r></w:p>
                        </w:txbxContent>
                    </v:textbox>
                </v:rect>
            </w:pict>
        </w:r>
    </w:p>"#;
    let doc = doc4me_docx::read(&docx(body, &[], &[])).unwrap();
    let p = doc.body.first().unwrap().as_para().unwrap();
    let story_id = match p.objects.first() {
        Some(InlineObject::Shape { story: Some(id), .. }) => *id,
        o => panic!("expected shape with story, got {o:?}"),
    };
    let tb = doc.parts.get(&story_id).unwrap();
    assert_eq!(tb.body.anchor, doc4me_doc::props::VAlign::Center);
    assert!(tb.body.auto_fit);
}

#[test]
fn hide_spelling_and_grammar_errors_survive_a_save() {
    let settings_xml = |d: &Document| {
        let bytes = doc4me_docx::write(d).unwrap();
        let mut z = crate::craft_zip::Archive::open(&bytes, crate::craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
        String::from_utf8(z.read("word/settings.xml", 16 << 20).unwrap().unwrap()).unwrap()
    };
    let d = with_settings(Some("<w:hideSpellingErrors/><w:hideGrammaticalErrors/>"));
    let saved = settings_xml(&d);
    assert!(saved.contains("<w:hideSpellingErrors") && saved.contains("<w:hideGrammaticalErrors"), "{saved}");
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    let saved = settings_xml(&again);
    assert!(saved.contains("<w:hideSpellingErrors") && saved.contains("<w:hideGrammaticalErrors"), "second save: {saved}");
    let plain = settings_xml(&with_settings(Some("")));
    assert!(!plain.contains("hideSpellingErrors") && !plain.contains("hideGrammaticalErrors"), "not invented: {plain}");
}
