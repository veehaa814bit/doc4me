use doc4me_doc::Rgb;

use super::*;
use crate::model::{FBlock, Flow, Inline};

fn texts(f: &Flow) -> Vec<String> {
    f.blocks
        .iter()
        .map(|b| match b {
            FBlock::Para(p) => format!("{:?}:{}", p.kind, p.text()),
            FBlock::Table(t) => {
                format!("table{}x{}:{}", t.rows.len(), t.cols(), t.rows.iter().flatten().map(|c| c.text()).collect::<Vec<_>>().join("|"))
            }
        })
        .collect()
}

#[test]
fn basic_reader() {
    let rtf = br#"{\rtf1\ansi{\fonttbl{\f0 Arial;}{\f1 Courier New;}}{\colortbl;\red255\green0\blue0;}{\stylesheet{\s0 Normal;}{\s1 heading 1;}}
{\info{\title My Doc}{\author Ann}}
\pard\s1 Head\par
\pard Plain {\b bold} \i it\i0  {\cf1 red} caf\'e9 \u8364? and\line next\tab x\par
{\*\unknown skip me}{\field{\*\fldinst{HYPERLINK "http://a.b"}}{\fldrslt{link}}}\par
\trowd\cellx100\cellx200 \pard\intbl a\cell b\cell\row
\pard after\par}"#;
    let f = parse(rtf).unwrap();
    assert_eq!(f.meta.title, "My Doc");
    assert_eq!(f.meta.author, "Ann");
    let t = texts(&f);
    assert_eq!(t[0], "Heading(1):Head");
    assert_eq!(t[1], "Normal:Plain bold it red café € and\nnext\tx");
    assert_eq!(t[2], "Normal:link");
    assert_eq!(t[3], "table1x2:a|b");
    assert_eq!(t[4], "Normal:after");
    let FBlock::Para(p) = &f.blocks[1] else { panic!() };
    assert!(p.inlines.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "bold" && f.bold)));
    assert!(p.inlines.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "red" && f.color == Some(Rgb(255, 0, 0)))));
    let FBlock::Para(l) = &f.blocks[2] else { panic!() };
    assert!(matches!(&l.inlines[0], Inline::Text(_, f) if f.link.as_deref() == Some("http://a.b")));
}

#[test]
fn shppict_imports_one_image_and_skips_legacy_duplicate() -> Result<(), String> {
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([40, 80, 160, 255]));
    let mut png = Vec::new();
    pixels.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
    let pict = format!("{{\\pict\\pngblip\\picwgoal1440\\pichgoal720 {hex}}}");
    // Also use a supported PNG as the legacy duplicate: it must still be skipped.
    for legacy in [format!("{{\\pict\\wmetafile8 {hex}}}"), pict.clone()] {
        for picture in [format!("{{\\*\\shppict{pict}}}"), pict.clone()] {
            let f = parse(format!("{{\\rtf1\\ansi Before{picture}{{\\nonshppict{legacy}}}After\\par}}").as_bytes())?;
            let images: Vec<_> = f
                .blocks
                .iter()
                .filter_map(|b| match b {
                    FBlock::Para(p) => Some(&p.inlines),
                    FBlock::Table(_) => None,
                })
                .flatten()
                .filter_map(|i| match i {
                    Inline::Image(img) => Some(img),
                    _ => None,
                })
                .collect();
            assert_eq!(images.len(), 1, "{picture}");
            let img = images.first().ok_or("missing picture")?;
            assert_eq!(img.data.as_ref(), &png);
            assert_eq!(img.ext, "png");
            assert_eq!((img.w, img.h), (72.0, 36.0));
            assert_eq!(texts(&f), vec!["Normal:BeforeAfter"]);
        }
    }
    // Recognizing shppict must not resurrect pictures inside skipped destinations.
    for dest in ["nonshppict", "unknown"] {
        let f = parse(format!("{{\\rtf1{{\\*\\{dest}{{\\*\\shppict{pict}}}}}Before\\par}}").as_bytes())?;
        assert_eq!(texts(&f), vec!["Normal:Before"]);
        assert!(f.blocks.iter().all(|b| match b {
            FBlock::Para(p) => p.inlines.iter().all(|i| !matches!(i, Inline::Image(_))),
            FBlock::Table(_) => false,
        }));
    }
    Ok(())
}

#[test]
fn unicode_in_info_bookmarks_and_field_instructions() {
    // #435: `\uN` (with its `\ucN` fallback skipped) decodes in every text destination.
    let rtf = br#"{\rtf1\ansi\uc1{\info{\title Caf\u233?}{\author Caf\u233\'3f}}{\*\bkmkstart caf\u233?}{\*\bkmkend caf\u233?}{\field{\*\fldinst{HYPERLINK "https://example.test/caf\u233?"}}{\fldrslt{link}}}\par Caf\u233?\par}"#;
    let f = parse(rtf).unwrap();
    assert_eq!(f.meta.title, "Café");
    assert_eq!(f.meta.author, "Café");
    let inl: Vec<&Inline> = f.blocks.iter().flat_map(|b| if let FBlock::Para(p) = b { p.inlines.iter().collect() } else { vec![] }).collect();
    assert!(inl.iter().any(|i| matches!(i, Inline::Anchor(n) if n == "café")), "{inl:?}");
    assert!(inl.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "link" && f.link.as_deref() == Some("https://example.test/café"))), "{inl:?}");
    assert_eq!(texts(&f).last().map(String::as_str), Some("Normal:Café"));
}

#[test]
fn rejects_non_rtf() {
    assert!(parse(b"hello").is_err());
    assert!(parse(b"{\\rtf1").is_ok());
}

#[test]
fn escapes() {
    let mut d = Document::from_text("a{b}\\c\té😀");
    d.core.title = "ชื่อ {1}".into();
    let out = export(&d).unwrap();
    assert!(out.contains("a\\{b\\}\\\\c\\tab"), "{out}");
    let back = import(out.as_bytes()).unwrap();
    assert_eq!(back.plain_text(doc4me_doc::StoryRef::Body).trim_end(), "a{b}\\c\té😀");
    assert_eq!(back.core.title, "ชื่อ {1}");
}

#[test]
fn column_break_import() {
    let f = parse(br"{\rtf1\ansi \pard a\column b\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:a\u{000E}b"]);
}
