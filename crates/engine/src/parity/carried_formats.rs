//! What is copied, sized, coloured and exported keeps what it was: whole tables, long thin
//! pictures, coloured equations, header pictures, charts in other formats, and font lists.

use std::sync::Arc;

use crate::Session;
use doc4me_doc::para::{Anchor, InlineObject};
use doc4me_doc::props::{ParaProps, Rgb, TextColor};
use doc4me_doc::{Block, Document, Path, StoryRef, Table};
use serde_json::{Value, json};

fn s() -> Session {
    Session::new(Document::new())
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn encoded(img: image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    encoded(image::RgbImage::new(w, h).into(), image::ImageFormat::Png)
}

fn tables(s: &Session) -> usize {
    s.doc.body.iter().filter(|b| matches!(&***b, Block::Table(_))).count()
}

/// "Before", a 2×2 table a b / c d, and the paragraph after it, its text selected end to end.
fn table_selected() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Before"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    for (i, t) in ["a", "b", "c", "d"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    let at = |cell: [u32; 4], off: usize| doc4me_doc::Pos { story: StoryRef::Body, path: Path(cell.to_vec()), off };
    let t = s.doc.body.iter().position(|b| matches!(&**b, Block::Table(_))).unwrap() as u32;
    s.sel = crate::Selection { anchor: at([t, 0, 0, 0], 0), focus: at([t, 1, 1, 0], 1) };
    s
}

#[test]
fn text_selected_over_a_whole_table_copies_and_cuts_the_table() {
    let mut s = table_selected();
    let copied = run(&mut s, "edit.copy", json!({}));
    assert_eq!(copied["text"].as_str().unwrap().trim_end(), "a\tb\nc\td", "one line a row, a tab between cells");
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(tables(&s), 2, "the paste is a table");
    let mut s = table_selected();
    run(&mut s, "edit.cut", json!({}));
    assert_eq!(tables(&s), 0, "nothing is left of it");
    assert!(s.doc.plain_text(StoryRef::Body).starts_with("Before"));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(tables(&s), 1);
}

/// With Track Changes on, a cut table's rows are marked deleted with its text: accepting takes the
/// table out, rejecting brings it back whole.
#[test]
fn a_tracked_cut_of_a_whole_table_marks_its_rows() {
    let row_marks = |s: &Session| -> Vec<bool> {
        s.doc
            .body
            .iter()
            .find_map(|b| if let Block::Table(t) = &**b { Some(t.rows.iter().map(|r| r.props.del.is_some()).collect()) } else { None })
            .unwrap()
    };
    // Selected as text, and as a table (its handle); cut, and removed with Backspace.
    for (handle, command) in [(false, "edit.cut"), (true, "edit.cut"), (true, "text.backspace")] {
        for accept in [true, false] {
            let mut s = table_selected();
            if handle {
                run(&mut s, "table.selectTable", json!({}));
            }
            run(&mut s, "review.trackChanges", json!({"value": true}));
            run(&mut s, command, json!({}));
            assert_eq!(row_marks(&s), [true, true], "{command} handle={handle}");
            // The marks are written to and read from the file.
            let back = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
            assert_eq!(row_marks(&back), [true, true]);
            run(&mut s, if accept { "review.acceptAll" } else { "review.rejectAll" }, json!({}));
            assert_eq!(tables(&s), usize::from(!accept), "{command} handle={handle} accept={accept}");
            if !accept {
                assert_eq!(row_marks(&s), [false, false]);
                assert!(["a", "b", "c", "d"].iter().all(|t| s.doc.plain_text(StoryRef::Body).contains(t)));
            }
        }
    }
    // A row the author has just inserted, tracked, never was there for anyone else: it goes at once.
    let mut s = table_selected();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "table.insertRows", json!({"below": true}));
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "edit.cut", json!({}));
    assert_eq!(row_marks(&s), [true, true]);
}

#[test]
fn a_figure_table_finds_a_label_of_two_words() {
    let mut s = s();
    run(&mut s, "references.caption", json!({"label": "Photo Plate", "text": "A bridge"}));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "references.tableOfFigures", json!({"label": "Photo Plate"}));
    let text = s.doc.plain_text(StoryRef::Body);
    assert_eq!(text.matches("A bridge").count(), 2, "listed and captioned: {text}");
    let xml = part(&doc4me_docx::write(&s.doc).unwrap(), "word/document.xml");
    assert!(xml.contains("Photo_Plate"), "the label's sequence, as Word names it: {xml}");
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut xml).unwrap();
    xml
}

fn equation_color(s: &Session) -> Option<TextColor> {
    let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    let at = p.text.find(doc4me_doc::para::OBJ).unwrap();
    p.run_ranges().find(|(r, _)| r.contains(&at)).and_then(|(_, c)| c.color)
}

#[test]
fn an_equations_colour_is_saved_read_back_and_changed() {
    let mut s = s();
    run(&mut s, "insert.equation", json!({"linear": "(a+b)/c"}));
    run(&mut s, "equation.exit", json!({}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.color", json!({"color": "C00000"}));
    let bytes = doc4me_docx::write(&s.doc).unwrap();
    assert!(part(&bytes, "word/document.xml").contains(r#"<w:color w:val="C00000"/></w:rPr><m:t"#));
    let mut back = Session::new(doc4me_docx::read(&bytes).unwrap());
    assert_eq!(equation_color(&back), Some(TextColor::Rgb(Rgb(0xC0, 0, 0))));
    // Saved untouched, the equation is written back as it was read.
    let math = |xml: &str| xml[xml.find("<m:oMath").unwrap()..xml.rfind("</m:oMath").unwrap()].to_string();
    let first = part(&bytes, "word/document.xml");
    assert_eq!(math(&part(&doc4me_docx::write(&back.doc).unwrap(), "word/document.xml")), math(&first));
    // Another colour, then none.
    run(&mut back, "select.all", json!({}));
    run(&mut back, "format.color", json!({"color": "0000FF"}));
    let blue = part(&doc4me_docx::write(&back.doc).unwrap(), "word/document.xml");
    assert!(blue.contains("0000FF") && !blue.contains("C00000"), "{blue}");
    run(&mut back, "format.color", json!({"color": "auto"}));
    let plain = part(&doc4me_docx::write(&back.doc).unwrap(), "word/document.xml");
    assert!(!plain.contains("0000FF") && !plain.contains("C00000"), "{plain}");
}

fn picture_size(s: &Session) -> (f32, f32) {
    let (_, o) = crate::cmd::objects::selected(s).unwrap();
    let (w, h, _) = o.frame().unwrap();
    (w, h)
}

#[test]
fn a_long_thin_picture_keeps_its_proportions_at_the_size_limits() {
    let mut s = s();
    let data = crate::cmd::insert::base64_encode(&png(1000, 4));
    run(&mut s, "insert.picture", json!({"data": data, "width": 250}));
    let (w, h) = picture_size(&s);
    assert!((w / h - 250.0).abs() < 0.5, "{w}×{h}");
    run(&mut s, "picture.size", json!({"height": 200}));
    let (w, h) = picture_size(&s);
    assert!((w - 4000.0).abs() < 0.1 && (h - 16.0).abs() < 0.1, "both sides stop together: {w}×{h}");
    // One side alone, and a side left as it was.
    run(&mut s, "picture.size", json!({"width": 300, "lockAspect": false}));
    let (w, h) = picture_size(&s);
    assert!((w - 300.0).abs() < 0.1 && (h - 16.0).abs() < 0.1, "{w}×{h}");
    for bad in [json!({"height": 1e38}), json!({"scale": -5}), json!({"scale": 1e30}), json!({"width": 0})] {
        let _ = s.run("picture.size", &bad);
        let (w, h) = picture_size(&s);
        assert!((1.0..=4000.0).contains(&w) && (1.0..=4000.0).contains(&h), "{bad}: {w}×{h}");
    }
}

#[test]
fn a_tiff_that_cannot_be_drawn_is_refused() {
    // A little-endian TIFF, 4×3 pixels, whose strips are JPEG (compression 7).
    let mut tiff = vec![b'I', b'I', 42, 0, 8, 0, 0, 0, 3, 0];
    for (tag, v) in [(256u16, 4u16), (257, 3), (259, 7)] {
        tiff.extend(tag.to_le_bytes());
        tiff.extend([3, 0, 1, 0, 0, 0]);
        tiff.extend(v.to_le_bytes());
        tiff.extend([0, 0]);
    }
    tiff.extend([0; 4]);
    let data = crate::cmd::insert::base64_encode(&tiff);
    let mut s = s();
    assert!(s.run("insert.picture", &json!({"data": data})).is_err());
    assert!(s.doc.media.is_empty(), "nothing is left behind");
    let good = crate::cmd::insert::base64_encode(&png(20, 10));
    run(&mut s, "insert.picture", json!({"data": good}));
    let before = s.doc.clone();
    assert!(s.run("picture.change", &json!({"data": data})).is_err());
    assert_eq!(s.doc, before);
}

#[test]
fn a_header_picture_that_is_dragged_stays_on_the_page() {
    let mut s = s();
    run(&mut s, "insert.editHeader", json!({}));
    let data = crate::cmd::insert::base64_encode(&png(20, 10));
    run(&mut s, "insert.picture", json!({"data": data, "width": 100}));
    run(&mut s, "arrange.bounds", json!({"page": 0, "x": 200, "y": 60}));
    let (pos, o) = crate::cmd::objects::selected(&s).unwrap();
    let f = o.frame().unwrap().2.clone();
    assert_eq!((f.h_rel, f.v_rel, f.x, f.y), (Anchor::Page, Anchor::Page, 200.0, 60.0));
    let placed = s.layout().object(&pos, 0).unwrap().rect;
    assert!((placed.x - 200.0).abs() < 0.5 && (placed.y - 60.0).abs() < 0.5, "{placed:?}");
}

/// A 1000×500 px picture in a flat OpenDocument text with 306 pt of text room, its frame `size`.
fn odt_picture(size: &str) -> (f32, f32) {
    let data = crate::cmd::insert::base64_encode(&png(1000, 500));
    let xml = format!(
        r#"<?xml version="1.0"?><office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text"><office:automatic-styles><style:page-layout style:name="pm"><style:page-layout-properties fo:page-width="14.8cm" fo:page-height="21cm" fo:margin-left="2cm" fo:margin-right="2cm" fo:margin-top="2cm" fo:margin-bottom="2cm"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name="Standard" style:page-layout-name="pm"/></office:master-styles><office:body><office:text><text:p><draw:frame text:anchor-type="as-char"{size}><draw:image><office:binary-data>{data}</office:binary-data></draw:image></draw:frame></text:p></office:text></office:body></office:document>"#
    );
    let doc = crate::io::open_bytes("t.fodt", xml.as_bytes()).unwrap();
    let size = doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects).find_map(|o| match o {
        InlineObject::Image { w, h, .. } => Some((*w, *h)),
        _ => None,
    });
    size.expect("the picture is read")
}

#[test]
fn an_odt_picture_keeps_the_size_its_file_states() {
    let (w, h) = odt_picture("");
    assert!((w - 306.14).abs() < 0.5 && (h - 153.07).abs() < 0.5, "none stated: fitted to the text: {w}×{h}");
    // 12 cm, wider than the text's 10.8 cm.
    let (w, h) = odt_picture(r#" svg:width="12cm" svg:height="6cm""#);
    assert!((w - 340.16).abs() < 0.5 && (h - 170.08).abs() < 0.5, "{w}×{h}");
}

#[test]
fn a_chart_leaves_for_html_and_rtf_as_a_picture_and_for_odt_as_a_chart() {
    let mut s = s();
    run(&mut s, "insert.chart", json!({"type": "column", "title": "Sales"}));
    let opts = crate::io::ExportOptions::default();
    let save = |ext: &str| crate::io_ext::save(ext, &s.doc, &opts).unwrap().unwrap();
    let html = String::from_utf8(save("html")).unwrap();
    assert!(html.contains("data:image/png;base64,"), "a picture of it");
    assert!(String::from_utf8_lossy(&save("rtf")).contains("\\pngblip"));
    let back = crate::io::open_bytes("t.odt", &save("odt")).unwrap();
    let charts = |d: &doc4me_doc::Document| {
        d.body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .filter(|o| matches!(o, InlineObject::Graphic { graphic, .. } if graphic.chart.is_some()))
            .count()
    };
    assert_eq!((charts(&s.doc), charts(&back)), (1, 1), "still a chart");
    for (ext, bytes) in [("html", save("html")), ("rtf", save("rtf"))] {
        let back = crate::io::open_bytes(&format!("t.{ext}"), &bytes).unwrap();
        let drawn = back.media.values().filter_map(|b| image::load_from_memory(b).ok()).any(|i| {
            let i = i.to_rgba8();
            let first = i.get_pixel(0, 0);
            i.width() > 100 && i.pixels().any(|p| p != first)
        });
        assert!(drawn, "{ext}: the chart is drawn");
    }
    assert!(s.doc.media.is_empty(), "the document itself is unchanged");
}

#[test]
fn a_missing_fonts_page_face_is_named() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Body"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.font", json!({"name": "No Such Face;Cousine"}));
    // A list is not one missing font: the first of it there is, is what the page shows.
    let missing = crate::cmd::font::shown_as_in(&s.doc, "No Such Face;Cousine");
    let drawn = doc4me_layout::drawn_family(&s.doc, "No Such Face;Cousine");
    let face = doc4me_fonts::word::resolve(&drawn, false, false).face.get().family.clone();
    assert!(missing.is_none() || missing == Some(face.clone()), "{missing:?} {face}");
    assert_eq!(face, "Cousine");
}

#[cfg(unix)]
#[test]
fn a_dictionary_file_that_cannot_be_kept_is_refused() {
    let dir = std::env::temp_dir().join(format!("doc4me-dictionary-target-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("custom.dic");
    std::fs::write(&file, "word\n").unwrap();
    let link = dir.join("link.dic");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let mut s = s();
    let set = |s: &mut Session, p: &std::path::Path| s.run("file.options", &json!({"customDictionary": p.to_string_lossy()}));
    assert!(set(&mut s, &link).unwrap_err().to_string().contains("symbolic link"));
    assert!(set(&mut s, &dir).is_err(), "a folder");
    let mut perms = std::fs::metadata(&file).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&file, perms).unwrap();
    assert!(set(&mut s, &file).unwrap_err().to_string().contains("read-only"));
    assert!(s.prefs.custom_dictionary.is_none());
    // Outside the automation root nothing is told about the file but that.
    let inside = dir.join("inside");
    std::fs::create_dir_all(&inside).unwrap();
    let roots = crate::file_access::AutomationRoots::new(Some(&inside), None).unwrap();
    let refused = crate::file_access::confine(roots.as_ref(), || set(&mut s, &file).unwrap_err().to_string());
    assert!(!refused.contains("is read-only"), "{refused}");
    // One that isn't there yet is made when a word is added.
    set(&mut s, &dir.join("new.dic")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_paste_keeps_the_background_a_table_style_gives() {
    let mut d = Document::from_text("outside");
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "ShadedGrid".into(),
        name: "Shaded Grid".into(),
        kind: doc4me_doc::StyleKind::Table,
        para: ParaProps { shading: Some(Rgb(0x22, 0x22, 0x22)), ..Default::default() },
        ..Default::default()
    });
    let mut t = Table::new(1, 1, 200.0);
    t.props.style = Some("ShadedGrid".into());
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let mut src = doc4me_doc::Paragraph::with_text("pasted", Default::default());
    src.props.shading = Some(Rgb(0x11, 0x11, 0x11));
    let cell = doc4me_doc::Pos { story: StoryRef::Body, path: Path(vec![0, 0, 0, 0]), off: 0 };
    let frag = doc4me_doc::edit::Fragment { blocks: vec![Block::Para(src.clone()), Block::Para(src)], ..Default::default() };
    d.insert_fragment(&cell, &frag).unwrap();
    let p = d.para(StoryRef::Body, &cell.path).unwrap();
    let style = &d.styles.table_style("ShadedGrid").unwrap().para;
    assert_eq!(d.styles.resolve_para_in(&p.props, Some(style)).shading, Some(Rgb(0x22, 0x22, 0x22)));
}
