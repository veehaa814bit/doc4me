//! Tracked row and cell insertions and deletions, tracked row exceptions, locked canvases and
//! shapes painted from the theme (ECMA-376 Part 1 §17.13.5, §20.1.2.2.24, §20.1.4.1).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{Read, Write};

use doc4me_doc::props::Rgb;
use doc4me_doc::{Document, RevisionKind};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:lc="http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas""#;

fn package(body: &str, theme: Option<&str>) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut put = |name: &str, text: &str| {
        z.start_file(name, opts).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    };
    put(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/></Types>"#,
    );
    put(
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
    );
    put("word/document.xml", &format!("<w:document {NS}><w:body>{body}<w:sectPr/></w:body></w:document>"));
    if let Some(t) = theme {
        put(
            "word/_rels/document.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/></Relationships>"#,
        );
        put("word/theme/theme1.xml", t);
    }
    z.finish().unwrap().into_inner()
}

fn document_xml(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name("word/document.xml").unwrap().read_to_string(&mut s).unwrap();
    s
}

const WHO: &str = r#"w:id="7" w:author="Ann" w:date="2024-05-01T10:00:00Z""#;

fn tracked_table() -> String {
    let cell =
        |pr: &str, t: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{pr}</w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>");
    format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid>\
         <w:tr><w:tblPrEx><w:jc w:val=\"center\"/><w:tblPrExChange {WHO}><w:tblPrEx><w:jc w:val=\"right\"/></w:tblPrEx></w:tblPrExChange></w:tblPrEx><w:trPr><w:ins {WHO}/></w:trPr>{}{}</w:tr>\
         <w:tr><w:trPr><w:cantSplit/><w:del {WHO}/></w:trPr>{}{}</w:tr>\
         <w:tr>{}{}</w:tr></w:tbl><w:p/>",
        cell("", "a"),
        cell("", "b"),
        cell("", "c"),
        cell("", "d"),
        cell(&format!("<w:cellIns {WHO}/>"), "e"),
        cell(&format!("<w:cellDel {WHO}/>"), "f"),
    )
}

fn check(doc: &Document) {
    let t = doc.body.iter().find_map(|b| b.as_table()).unwrap();
    let kind = |r: Option<u32>| r.and_then(|r| doc.revisions.get(r as usize)).map(|r| (r.kind, r.author.clone()));
    let ann = |k| Some((k, "Ann".to_string()));
    let [a, b, c] = t.rows.as_slice() else { panic!("{} rows", t.rows.len()) };
    assert_eq!((kind(a.props.ins), kind(a.props.del)), (ann(RevisionKind::Insert), None));
    assert_eq!((kind(b.props.ins), kind(b.props.del)), (None, ann(RevisionKind::Delete)));
    assert!(b.props.cant_split);
    assert_eq!(kind(c.cells[0].props.ins), ann(RevisionKind::Insert));
    assert_eq!(kind(c.cells[1].props.del), ann(RevisionKind::Delete));
    let ex = a.props.exceptions.as_ref().unwrap();
    assert_eq!(ex.align, Some(doc4me_doc::props::Align::Center));
    assert_eq!(ex.fmt_change.as_ref().unwrap().old.align, Some(doc4me_doc::props::Align::Right));
}

#[test]
fn tracked_rows_cells_and_exceptions_are_kept_through_a_save() {
    let doc = doc4me_docx::read(&package(&tracked_table(), None)).unwrap();
    check(&doc);
    let bytes = doc4me_docx::write(&doc).unwrap();
    let xml = document_xml(&bytes);
    for tag in ["<w:ins ", "<w:del ", "<w:cellIns ", "<w:cellDel ", "<w:tblPrExChange "] {
        assert_eq!(xml.matches(tag).count(), 1, "{tag} in {xml}");
    }
    // The schema's order: the row's own properties, then its insertion or deletion.
    assert!(xml.find("<w:cantSplit").unwrap() < xml.find("<w:del ").unwrap());
    check(&doc4me_docx::read(&bytes).unwrap());
}

fn drawing(graphic: &str) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="2540000" cy="1270000"/><wp:docPr id="1" name="d"/><a:graphic>{graphic}</a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

fn shape(sppr: &str, style: &str) -> String {
    format!(
        r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"/>{sppr}</wps:spPr>{style}<wps:bodyPr/></wps:wsp>"#
    )
}

/// Every shape's fill, groups opened.
fn fills(doc: &Document) -> Vec<(Option<Rgb>, bool)> {
    let v = serde_json::to_value(&doc.body).unwrap();
    let mut out = Vec::new();
    let mut stack = vec![&v];
    while let Some(v) = stack.pop() {
        match v {
            serde_json::Value::Object(m) => {
                if let Some(k) = m.get("fill").filter(|_| m.contains_key("kind")) {
                    let grad = v.pointer("/extra/gradient").is_some_and(|g| !g.is_null());
                    out.push((serde_json::from_value(k.clone()).unwrap_or(None), grad));
                }
                stack.extend(m.values());
            }
            serde_json::Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    out
}

#[test]
fn shapes_take_the_themes_gradient_style_in_their_reference_colour() {
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill></a:fillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
    let style = r#"<wps:style><a:lnRef idx="0"/><a:fillRef idx="2"><a:srgbClr val="112233"/></a:fillRef></wps:style>"#;
    let body = drawing(&format!(r#"<a:graphicData uri="x">{}</a:graphicData>"#, shape("", style)));
    let doc = doc4me_docx::read(&package(&body, Some(theme))).unwrap();
    assert_eq!(fills(&doc), [(Some(Rgb(0x11, 0x22, 0x33)), true)]);
}

#[test]
fn a_members_group_fill_is_the_groups() {
    let g = format!(
        r#"<a:graphicData uri="x"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="2540000" cy="1270000"/></a:xfrm><a:solidFill><a:srgbClr val="AA0011"/></a:solidFill></wpg:grpSpPr>{}{}</wpg:wgp></a:graphicData>"#,
        shape("<a:grpFill/>", ""),
        shape("<a:noFill/>", "")
    );
    let doc = doc4me_docx::read(&package(&drawing(&g), None)).unwrap();
    let mut f = fills(&doc);
    f.retain(|x| x.0.is_some());
    assert_eq!(f, [(Some(Rgb(0xAA, 0, 0x11)), false)]);
}

#[test]
fn a_locked_canvas_reads_as_a_group_of_its_shapes() {
    let sp = |x: u32, c: &str| {
        format!(
            r#"<a:sp><a:nvSpPr><a:cNvPr id="2" name="s"/><a:cNvSpPr/></a:nvSpPr><a:spPr><a:xfrm><a:off x="{x}" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="ellipse"/><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></a:spPr></a:sp>"#
        )
    };
    let g = format!(
        r#"<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas"><lc:lockedCanvas><a:nvGrpSpPr/><a:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="2540000" cy="1270000"/></a:xfrm></a:grpSpPr>{}{}</lc:lockedCanvas></a:graphicData>"#,
        sp(0, "00AA00"),
        sp(1_270_000, "0000BB")
    );
    let doc = doc4me_docx::read(&package(&drawing(&g), None)).unwrap();
    let mut f: Vec<_> = fills(&doc).into_iter().filter_map(|x| x.0).map(|c| (c.0, c.1, c.2)).collect();
    f.sort_unstable();
    assert_eq!(f, [(0, 0, 0xBB), (0, 0xAA, 0)]);
}
