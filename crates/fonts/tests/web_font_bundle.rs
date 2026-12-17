//! Check the external browser font bundle without access to installed system fonts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use doc4me_fonts::{DocumentFont, FontDb};
use std::path::PathBuf;

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn desktop_bundles_psk_and_new_sarabun_faces() {
    let db = FontDb::with_font_dirs(vec![]);
    for (family, style, bytes) in [
        ("TH SarabunPSK", "Regular", include_bytes!("../../../assets/fonts/thai/THSarabun.ttf").as_slice()),
        ("TH SarabunPSK", "Bold", include_bytes!("../../../assets/fonts/thai/THSarabun Bold.ttf").as_slice()),
        ("TH SarabunPSK", "Italic", include_bytes!("../../../assets/fonts/thai/THSarabun Italic.ttf").as_slice()),
        ("TH SarabunPSK", "Bold Italic", include_bytes!("../../../assets/fonts/thai/THSarabun Bold Italic.ttf").as_slice()),
        ("TH Sarabun New", "Regular", include_bytes!("../../../assets/fonts/thai/THSarabunNew.ttf").as_slice()),
        ("TH Sarabun New", "Bold", include_bytes!("../../../assets/fonts/thai/THSarabunNew Bold.ttf").as_slice()),
        ("TH Sarabun New", "Italic", include_bytes!("../../../assets/fonts/thai/THSarabunNew Italic.ttf").as_slice()),
        ("TH Sarabun New", "Bold Italic", include_bytes!("../../../assets/fonts/thai/THSarabunNew BoldItalic.ttf").as_slice()),
    ] {
        let face = db.face(family, style);
        assert!(face.named(family), "{family} {style}");
        assert_eq!(face.data(), bytes, "{style}");
    }
}

#[test]
fn web_document_fonts_use_the_exact_original_faces() {
    let Some(dir) = std::env::var_os("DOC4ME_WEB_FONTS_DIR").map(PathBuf::from) else {
        eprintln!("external font bundle not supplied; set DOC4ME_WEB_FONTS_DIR to validate it");
        return;
    };
    let db = FontDb::with_font_dirs(vec![]);
    let mut originals = Vec::new();
    for (family, prefix) in [("TH Sarabun New", "THSarabunNew"), ("TH SarabunPSK", "THSarabunPSK")] {
        for (style, suffix) in [("Regular", "Regular"), ("Bold", "Bold"), ("Italic", "Italic"), ("Bold Italic", "BoldItalic")] {
            let bytes = std::fs::read(dir.join(format!("{prefix}-{suffix}.ttf"))).unwrap();
            originals.push((family, style, bytes));
        }
    }
    let document_fonts = originals
        .iter()
        .map(|(family, style, bytes)| DocumentFont {
            family: (*family).to_owned(),
            bold: style.contains("Bold"),
            italic: style.contains("Italic"),
            data: bytes.clone(),
        })
        .collect();
    let unchanged =
        originals.iter().filter(|(family, style, bytes)| db.has_family(family) && db.face(family, style).data() == bytes.as_slice()).count();
    assert_eq!(db.add_document_fonts(document_fonts, true), 8 - unchanged);
    for (family, style, bytes) in originals {
        let face = db.face(family, style);
        assert!(face.named(family), "{family} {style} was substituted");
        assert_eq!(face.data(), bytes, "{family} {style} used the wrong face");
        for c in ['ก', 'น', '่', '้', 'A', 'z', '0', '9'] {
            assert!(face.covers(c), "{family} {style} lacks {c}");
        }
    }
}
