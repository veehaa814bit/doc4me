use std::io::{Cursor, Write};

use doc4me_doc::Rgb;
use doc4me_doc::para::{Anchor, Float, FloatAlign, ShapeKind, Wrap};

use super::*;
use crate::model::{self, FBlock, Flow, Inline, Para};

fn boxes(d: &Document) -> Vec<(InlineObject, String)> {
    let shapes = d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).filter(|o| o.text_box().is_some());
    shapes.map(|o| (o.clone(), d.plain_text(doc4me_doc::StoryRef::Part(o.text_box().unwrap())))).collect()
}

fn add_box(d: &mut Document, off: usize, float: Float, text: &str) -> u32 {
    let blocks = text.lines().map(|t| doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(t, Default::default()))).collect();
    let id = d.add_part(doc4me_doc::PartKind::TextBox, blocks);
    let shape = InlineObject::Shape {
        kind: ShapeKind::TextBox,
        w: 120.0,
        h: 48.0,
        fill: Some(Rgb(0xff, 0xee, 0xdd)),
        stroke: Some(Rgb(0, 0x40, 0x80)),
        stroke_width: 1.5,
        float,
        story: Some(id),
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    d.insert_object(&doc4me_doc::Pos::body(0, off), shape, &Default::default()).unwrap();
    id
}

/// Text boxes keep their text, size, colours, place and wrapping, and the paragraph around
/// them stays one, through `.odt` and `.fodt`.
#[test]
fn text_boxes_keep_their_text_and_place() {
    let mut d = Document::from_text("Before after");
    let place = Float {
        wrap: Wrap::Square,
        h_rel: Anchor::Margin,
        v_rel: Anchor::Page,
        x: 20.0,
        y: 100.0,
        dist: 9.0,
        alt: doc4me_doc::para::AltText { text: "A note".into(), title: "Note".into(), decorative: false },
        ..Default::default()
    };
    add_box(&mut d, 7, place, "กล่องข้อความ\nสองย่อหน้า");
    add_box(&mut d, 0, Float::default(), "Inline");
    add_box(
        &mut d,
        0,
        Float { wrap: Wrap::TopAndBottom, v_rel: Anchor::Paragraph, h_align: Some(FloatAlign::Center), ..Default::default() },
        "Centred",
    );
    for back in [import(&export(&d).unwrap()).unwrap(), import_flat(&export_flat(&d).unwrap()).unwrap()] {
        assert_eq!(back.plain_text(doc4me_doc::StoryRef::Body).trim_end(), "Before after");
        let (now, was) = (boxes(&back), boxes(&d));
        assert_eq!(now.len(), 3);
        for ((a, at), (b, bt)) in now.iter().zip(&was) {
            assert_eq!(at, bt);
            let (InlineObject::Shape { .. }, mut b) = (a, b.clone()) else { panic!() };
            if let (InlineObject::Shape { story: s, .. }, InlineObject::Shape { story, .. }) = (&mut b, a) {
                *s = *story;
            }
            // Shapes come back stacked in the order they were written.
            if let (InlineObject::Shape { float: f, .. }, InlineObject::Shape { float, .. }) = (&mut b, a) {
                f.z_order = float.z_order;
            }
            assert_eq!(*a, b);
        }
    }
}

/// A drawn shape's text stays in the shape: the paragraph around it isn't cut in two. A shape
/// without text, and a story that holds itself, do no harm.
#[test]
fn drawn_shapes_keep_their_text_apart_from_the_paragraph() {
    let xml = format!(
        r#"<office:document-content {NS_T}><office:body><office:text><text:p>One <draw:custom-shape text:anchor-type="as-char" svg:width="2in" svg:height="1in"><text:p>In the shape</text:p></draw:custom-shape><draw:custom-shape svg:width="1in"><text:p/></draw:custom-shape><draw:frame svg:width="1in"><draw:text-box fo:min-height="1in"><text:list><text:list-item><text:p>Item</text:p></text:list-item></text:list><table:table><table:table-row><table:table-cell><text:p>Cell</text:p></table:table-cell></table:table-row></table:table></draw:text-box></draw:frame> two</text:p></office:text></office:body></office:document-content>"#
    );
    let d = import(&package(&xml, None)).unwrap();
    assert_eq!(d.body.len(), 1);
    assert_eq!(d.plain_text(doc4me_doc::StoryRef::Body), "One  two");
    let b = boxes(&d);
    assert_eq!(b.len(), 2);
    assert_eq!(b[0].1, "In the shape");
    assert!(b[1].1.contains("Item") && b[1].1.contains("Cell"), "{:?}", b[1].1);

    let mut own = Document::from_text("Loop");
    let id = add_box(&mut own, 0, Float::default(), "x");
    let shape = own.body[0].as_para().unwrap().objects[0].clone();
    let part = own.parts.get_mut(&id).unwrap();
    let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut part.blocks[0]) else { panic!() };
    p.insert_object(0, shape, &Default::default()).unwrap();
    assert_eq!(boxes(&import(&export(&own).unwrap()).unwrap()).len(), 1);

    // Boxes in boxes thousands deep are written as far as they are read.
    let mut deep = Document::from_text("Deep");
    let mut inner = add_box(&mut deep, 0, Float::default(), "0");
    let shape = deep.body[0].as_para().unwrap().objects[0].clone();
    for n in 1..5000 {
        let mut p = doc4me_doc::Paragraph::with_text(&n.to_string(), Default::default());
        let mut shape = shape.clone();
        if let InlineObject::Shape { story, .. } = &mut shape {
            *story = Some(inner);
        }
        p.insert_object(0, shape, &Default::default()).unwrap();
        inner = deep.add_part(doc4me_doc::PartKind::TextBox, vec![doc4me_doc::para_block(p)]);
    }
    let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut deep.body[0]) else { panic!() };
    if let Some(InlineObject::Shape { story, .. }) = p.objects.first_mut() {
        *story = Some(inner);
    }
    assert_eq!(boxes(&import(&export(&deep).unwrap()).unwrap())[0].1, "4999");
}

/// Boxes in boxes without end, and boxes cut off by the end of the file.
#[test]
fn hostile_text_boxes_open_without_harm() {
    let nest = "<draw:frame><draw:text-box><text:p>a".repeat(3000);
    for inner in [nest.as_str(), "<draw:frame><draw:text-box><text:p>cut", "<draw:text-box><text:p>no frame</text:p></draw:text-box>"] {
        let xml = format!("<office:document-content {NS_T}><office:body><office:text><text:p>Kept {inner}");
        if let Ok(d) = import(&package(&xml, None)) {
            assert!(d.plain_text(doc4me_doc::StoryRef::Body).contains("Kept"), "{}", d.plain_text(doc4me_doc::StoryRef::Body));
            export(&d).unwrap();
        }
    }
}

/// Right-to-left tables and paragraphs, and a paragraph's background, survive.
#[test]
fn right_to_left_tables_and_paragraphs_round_trip() {
    let mut d = Document::from_text("שלום\nleft\nplain");
    let set = |d: &mut Document, i: usize, bidi, shading| {
        let p = d.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(i)).unwrap();
        (p.props.bidi, p.props.shading) = (bidi, shading);
    };
    set(&mut d, 0, Some(true), Some(Rgb(1, 2, 3)));
    set(&mut d, 1, Some(false), None);
    for bidi in [true, false] {
        let mut t = doc4me_doc::Table::new(1, 2, 200.0);
        t.props.bidi_visual = bidi;
        d.body.push(std::sync::Arc::new(doc4me_doc::Block::Table(t)));
    }
    let back = import(&export(&d).unwrap()).unwrap();
    let paras: Vec<_> = back.body.iter().filter_map(|b| b.as_para()).map(|p| (p.props.bidi, p.props.shading)).take(3).collect();
    assert_eq!(paras, [(Some(true), Some(Rgb(1, 2, 3))), (None, None), (None, None)]);
    let tables: Vec<_> = back.body.iter().filter_map(|b| b.as_table()).map(|t| t.props.bidi_visual).collect();
    assert_eq!(tables, [true, false]);
}

#[test]
fn rejects_garbage() {
    assert!(parse(b"not a zip").is_err());
}

/// A package holding `entries`, deflated.
fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        z.start_file(*name, o).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn frames_sharing_a_picture_all_show_it() {
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7u8; 300]].concat();
    let frames = r#"<draw:frame svg:width="1in" svg:height="1in"><draw:image xlink:href="Pictures/a.png"/></draw:frame>"#.repeat(3);
    let content = format!(
        r#"<office:document-content {NS_T}><office:body><office:text><text:p>{frames}</text:p></office:text></office:body></office:document-content>"#
    );
    let pkg = zip_of(&[("content.xml", content.as_bytes()), ("Pictures/a.png", &png)]);
    let flow = parse(&pkg).unwrap();
    let imgs: Vec<&model::Img> =
        paras(&flow).into_iter().flat_map(|p| &p.inlines).filter_map(|i| if let Inline::Image(img) = i { Some(img) } else { None }).collect();
    assert_eq!(imgs.len(), 3);
    assert!(imgs.iter().all(|i| i.data.as_slice() == png.as_slice()));
    assert_eq!(import(&pkg).unwrap().media.len(), 1);
}

const NS_T: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0""#;

/// A package with `content.xml` and, when given, `styles.xml`.
fn package(content: &str, styles: Option<&str>) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in
        [("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", content)].into_iter().chain(styles.map(|s| ("styles.xml", s)))
    {
        z.start_file(name, o).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn paras(f: &Flow) -> Vec<&Para> {
    f.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).collect()
}

#[test]
fn common_paragraph_styles_give_text_formatting() {
    // #436: a common paragraph style's text properties reach its paragraphs, directly,
    // through a derived common style and through an automatic style's parent.
    let props = r##"<style:text-properties fo:font-weight="bold" fo:color="#ff0000" fo:font-size="24pt"/>"##;
    let styles = format!(
        r#"<office:document-styles {NS_T}><office:styles><style:style style:name="Standard" style:family="paragraph"/><style:style style:name="Emphasis" style:family="paragraph" style:parent-style-name="Standard">{props}</style:style><style:style style:name="Derived" style:family="paragraph" style:parent-style-name="Emphasis"/></office:styles></office:document-styles>"#
    );
    let content = format!(
        r#"<office:document-content {NS_T}><office:automatic-styles><style:style style:name="Bridge" style:family="paragraph" style:parent-style-name="Emphasis"/></office:automatic-styles><office:body><office:text><text:p>Plain</text:p><text:p text:style-name="Emphasis">Common</text:p><text:p text:style-name="Derived">Derived</text:p><text:p text:style-name="Bridge">Bridge</text:p></office:text></office:body></office:document-content>"#
    );
    let d = import(&package(&content, Some(&styles))).unwrap();
    let ps: Vec<_> = d.body.iter().filter_map(|b| b.as_para()).collect();
    assert_eq!(ps.len(), 4);
    let look = |p: &doc4me_doc::Paragraph| d.styles.resolve_char(p.props.style.as_deref(), &p.runs[0].props);
    assert!(!look(ps[0]).bold);
    for p in &ps[1..] {
        let r = look(p);
        assert!(r.bold && r.color == doc4me_doc::TextColor::Rgb(Rgb(255, 0, 0)) && r.size == 24.0, "{}: {r:?}", p.text);
    }
    // The styles stay named styles, so they are there to pick and change.
    assert!(d.styles.styles.iter().any(|s| s.name == "Emphasis"));
}

#[test]
fn table_cell_style_background_is_shading() {
    // #437: `fo:background-color` on `style:table-cell-properties` is the cell's shading.
    let content = format!(
        r##"<office:document-content {NS_T}><office:automatic-styles><style:style style:name="RedCell" style:family="table-cell"><style:table-cell-properties fo:background-color="#ff0000"/></style:style></office:automatic-styles><office:body><office:text><table:table><table:table-column table:number-columns-repeated="2"/><table:table-row><table:table-cell table:style-name="RedCell"><text:p>Red</text:p></table:table-cell><table:table-cell><text:p>Plain</text:p></table:table-cell></table:table-row></table:table></office:text></office:body></office:document-content>"##
    );
    let f = parse(&package(&content, None)).unwrap();
    let Some(FBlock::Table(t)) = f.blocks.iter().find(|b| matches!(b, FBlock::Table(_))) else { panic!("no table") };
    let row: Vec<_> = t.rows[0].iter().map(|c| (c.text(), c.shading)).collect();
    assert_eq!(row, vec![("Red".to_string(), Some(Rgb(255, 0, 0))), ("Plain".to_string(), None)]);
}

/// A header's and footer's spacing and a section's balanced columns come from the file and go
/// back into it (they used to be dropped on opening).
#[test]
fn header_spacing_and_balanced_columns_survive() {
    let mut d = Document::from_text("หนึ่ง\nสอง\nสาม");
    let header =
        d.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("หัวกระดาษ", Default::default()))]);
    let footer = d.add_part(doc4me_doc::PartKind::Footer, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("ท้าย", Default::default()))]);
    d.last_section.headers.default = Some(header);
    d.last_section.footers.default = Some(footer);
    (d.last_section.header_gap, d.last_section.footer_gap) = (10.0, 8.0);
    // The columns of the page's second, continuous section.
    let first = d.last_section.clone();
    d.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().section = Some(Box::new(first));
    d.last_section.start = doc4me_doc::section::SectionStart::Continuous;
    d.last_section.columns.count = 2;
    for balance in [Some(true), Some(false)] {
        d.last_section.balance_columns = balance;
        let again = super::import(&super::export(&d).unwrap()).unwrap();
        let s = &again.last_section;
        assert!((s.header_gap - 10.0).abs() < 0.1 && (s.footer_gap - 8.0).abs() < 0.1, "{} {}", s.header_gap, s.footer_gap);
        assert_eq!((s.columns.count, s.balance_columns), (2, balance));
    }
}
