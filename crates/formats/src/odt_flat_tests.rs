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

/// What the file says about its layout is kept for ours, and written back: how the space between
/// two paragraphs adds up, and where default tab stops are measured from.
#[test]
fn a_files_layout_settings_are_read_and_written_back() {
    let with = |items: &str| {
        let flat = crate::odt::export_flat(&Document::from_text("One\nTwo")).unwrap();
        let flat = String::from_utf8(flat).unwrap();
        let (a, b) = (flat.find("<office:settings>").unwrap(), flat.find("</office:settings>").unwrap());
        let own = "<office:settings><config:config-item-set config:name=\"ooo:configuration-settings\">";
        format!("{}{own}{items}</config:config-item-set>{}", &flat[..a], &flat[b..])
    };
    let item = |name: &str, on: bool| format!("<config:config-item config:name=\"{name}\" config:type=\"boolean\">{on}</config:config-item>");
    for (sum, tabs) in [(true, true), (true, false), (false, true), (false, false)] {
        let file = with(&(item("AddParaTableSpacing", sum) + &item("TabsRelativeToIndent", tabs)));
        let mut d = crate::odt::import_flat(file.as_bytes()).unwrap();
        for round in 0..2 {
            assert_eq!(d.settings.add_para_spacing, sum, "round {round}");
            assert_eq!(d.settings.odf, Some(doc4me_doc::OdfLayout { tabs_from_indent: tabs }), "round {round}");
            d = crate::odt::import(&crate::odt::export(&d).unwrap()).unwrap();
        }
    }
    // Not said: the larger of the two spaces, and stops from the margin.
    let d = crate::odt::import_flat(with("").as_bytes()).unwrap();
    assert_eq!((d.settings.add_para_spacing, d.settings.odf), (false, Some(Default::default())));
    // Our own setting reaches the file.
    let mut d = Document::from_text("One");
    d.settings.add_para_spacing = true;
    assert!(crate::odt::import(&crate::odt::export(&d).unwrap()).unwrap().settings.add_para_spacing);
}

/// Padding on a side without a line is kept for the layout (ODF's box model gives it room).
#[test]
fn padding_without_a_line_is_read() {
    let mut d = Document::from_text("Padded");
    let side = |space: f32| Some(doc4me_doc::props::Border { style: doc4me_doc::props::BorderStyle::None, width: 0.0, color: None, space });
    if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut d.body[0]) {
        p.props.borders = Some(doc4me_doc::props::Borders { left: side(9.0), top: side(4.5), ..Default::default() });
    }
    let back = crate::odt::import(&crate::odt::export(&d).unwrap()).unwrap();
    let rp = back.styles.resolve_para(&back.body[0].as_para().unwrap().props);
    assert!((rp.padding[1] - 9.0).abs() < 0.05 && (rp.padding[0] - 4.5).abs() < 0.05, "{:?}", rp.padding);
}

/// A table's space above and below, and which side of a right-to-left table's cells their margins
/// are on.
#[test]
fn a_tables_space_and_right_to_left_margins_are_read_and_written_back() {
    let mut d = Document::from_text("before\nafter");
    let mut t = doc4me_doc::Table::new(1, 2, 300.0);
    (t.props.space_before, t.props.space_after) = (Some(10.0), Some(20.0));
    t.props.bidi_visual = true;
    t.rows[0].cells[0].props.margins = Some([1.0, 2.0, 3.0, 8.0]);
    d.insert_block(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let flat = String::from_utf8(crate::odt::export_flat(&d).unwrap()).unwrap();
    assert!(flat.contains("fo:margin-top=\"10pt\"") && flat.contains("fo:margin-bottom=\"20pt\""), "{flat}");
    let back = crate::odt::import_flat(flat.as_bytes()).unwrap();
    let t = back.body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!((t.props.space_before, t.props.space_after, t.props.bidi_visual), (Some(10.0), Some(20.0), true));
    let m = t.rows[0].cells[0].props.margins.unwrap();
    assert!(m.iter().zip([1.0, 2.0, 3.0, 8.0]).all(|(a, b)| (a - b).abs() < 0.05), "{m:?}");
}

/// A document that names no font anywhere is Times New Roman's, as in Word, and says so to the
/// programs its RTF and OpenDocument exports are opened in; a new one keeps its own font.
#[test]
fn a_document_that_names_no_font_is_exported_in_times_new_roman() {
    let shown = |d: &Document| {
        let p = d.body.iter().find_map(|b| b.as_para()).expect("a paragraph");
        let run = p.runs.first().map(|r| r.props.clone()).unwrap_or_default();
        let c = d.styles.resolve_char(p.props.style.as_deref(), &run);
        (c.font, c.font_cs)
    };
    let mut unnamed = Document::from_text("Plain ข้อความ");
    unnamed.styles = std::sync::Arc::new(doc4me_doc::StyleSheet::empty());
    for (doc, font) in [(unnamed, doc4me_doc::styles::UNNAMED_FONT), (Document::from_text("Plain ข้อความ"), doc4me_doc::styles::BODY_FONT)]
    {
        let want = (font.to_string(), font.to_string());
        assert_eq!(shown(&doc), want);
        for ext in ["rtf", "odt", "fodt"] {
            let bytes = crate::export(ext, &doc).unwrap().unwrap();
            assert_eq!(shown(&crate::import(ext, &bytes).unwrap().unwrap()), want, "{ext}");
        }
    }
}
