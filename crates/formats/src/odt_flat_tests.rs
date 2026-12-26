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
