//! The text of metafile pictures: how records are shaped, with which fonts, and where they lie.
//! Original synthetic WMF records, constructed from the public MS-WMF record layout.

use doc4me_fonts::{FontDb, shape};
use doc4me_layout::{layout_metafile_text, metafile_dashes, metafile_missing_chars, metafile_text_run};

/// The characters a picture's text draws as empty boxes, with how often.
fn missing(bytes: &[u8]) -> Vec<(char, u64)> {
    metafile_missing_chars(bytes, |gid| gid == 0).into_iter().collect()
}

fn single_face_run(t: &craft_metafile::Text) -> (doc4me_fonts::FaceRef, Vec<doc4me_fonts::ShapedGlyph>) {
    let run = metafile_text_run(t);
    assert!(run.spans.iter().all(|span| span.face.id() == run.face.id()), "this control uses one face");
    (run.face, run.glyphs().map(|(_, glyph)| *glyph).collect())
}

/// A runtime-only fixture derived from the bundled OFL Source Sans 3 font.
/// Give the known Symbol alias its own raw-code glyph, distinct from its Unicode glyph.
/// The format-12 cmap layout follows the public OpenType cmap specification.
fn named_symbol_fixture(raw: u32, unicode: u32) -> Vec<u8> {
    let mut data = include_bytes!("../../../assets/fonts/SourceSans3-Regular.ttf").to_vec();
    for (from, to) in [
        ("Source Sans 3".as_bytes().to_vec(), "Symbol (PCL6)".as_bytes().to_vec()),
        ("Source Sans 3".encode_utf16().flat_map(u16::to_be_bytes).collect(), "Symbol (PCL6)".encode_utf16().flat_map(u16::to_be_bytes).collect()),
    ] {
        assert_eq!(from.len(), to.len());
        let mut at = 0;
        while let Some(found) = data[at..].windows(from.len()).position(|part| part == from) {
            let start = at + found;
            data[start..start + to.len()].copy_from_slice(&to);
            at = start + to.len();
        }
    }
    let mut cmap: Vec<u8> = [0u16, 1, 3, 10].into_iter().flat_map(u16::to_be_bytes).collect();
    cmap.extend(12u32.to_be_bytes());
    cmap.extend([12u16, 0].into_iter().flat_map(u16::to_be_bytes));
    cmap.extend([52u32, 0, 3].into_iter().flat_map(u32::to_be_bytes));
    for (code, glyph) in [(0xE5u32, raw), (0x2211, unicode), (0xF0E5, raw)] {
        cmap.extend([code, code, glyph].into_iter().flat_map(u32::to_be_bytes));
    }
    let tables = u16::from_be_bytes(data[4..6].try_into().unwrap());
    let record = (0..usize::from(tables)).map(|i| 12 + 16 * i).find(|&i| data[i..i + 4] == *b"cmap").unwrap();
    // Different valid font units make a missing per-face advance/outline scale visible.
    let head = (0..usize::from(tables)).map(|i| 12 + 16 * i).find(|&i| data[i..i + 4] == *b"head").unwrap();
    let head = u32::from_be_bytes(data[head + 8..head + 12].try_into().unwrap()) as usize;
    data[head + 18..head + 20].copy_from_slice(&4096u16.to_be_bytes());
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let offset = data.len() as u32;
    data[record + 8..record + 12].copy_from_slice(&offset.to_be_bytes());
    data[record + 12..record + 16].copy_from_slice(&(cmap.len() as u32).to_be_bytes());
    data.extend(cmap);
    data
}

fn record(function: u16, data: &[u8]) -> Vec<u8> {
    let mut data = data.to_vec();
    if !data.len().is_multiple_of(2) {
        data.push(0);
    }
    let mut out = ((data.len() as u32 + 6) / 2).to_le_bytes().to_vec();
    out.extend(function.to_le_bytes());
    out.extend(data);
    out
}

fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn wmf(family: &str, charset: u8, text: &[u8], dx: &[i16]) -> Vec<u8> {
    let mut font = words(&[-20, 0, 0, 0, 400]);
    font.extend([0, 0, 0, charset, 0, 0, 0, 0]);
    font.extend(family.bytes());
    font.push(0);
    let mut run = words(&[20, 10, text.len() as i16, 0]);
    run.extend(text);
    if !text.len().is_multiple_of(2) {
        run.push(0);
    }
    run.extend(words(dx));
    let body = [
        record(0x0103, &words(&[8])),        // MM_ANISOTROPIC
        record(0x020C, &words(&[100, 300])), // SETWINDOWEXT
        record(0x02FB, &font),               // CREATEFONTINDIRECT
        record(0x012D, &words(&[0])),        // SELECTOBJECT
        record(0x0A32, &run),                // EXTTEXTOUT
        record(0, &[]),
    ]
    .concat();
    let mut out = words(&[1, 9, 0x300]);
    out.extend(((18 + body.len()) as u32 / 2).to_le_bytes());
    out.extend(words(&[1]));
    out.extend(0u32.to_le_bytes());
    out.extend(words(&[0]));
    out.extend(body);
    out
}

fn text(bytes: &[u8]) -> craft_metafile::Text {
    craft_metafile::parse(bytes)
        .expect("synthetic WMF parses")
        .items
        .into_iter()
        .find_map(|item| match item {
            craft_metafile::Item::Text(text) => Some(*text),
            _ => None,
        })
        .expect("WMF has a text record")
}

#[test]
fn symbol_codes_shape_as_their_unicode_equivalents_without_symbol_installed() {
    if !doc4me_fonts::word::resolve("Symbol", false, false).substituted {
        return; // Symbol itself is installed: its own glyphs are drawn.
    }
    let t = text(&wmf("Symbol", 2, &[0xE5, 0xB4, 0x3D, 0x74], &[30, 20, 15, 25]));
    assert_eq!(t.text, "\u{F0E5}\u{F0B4}\u{F03D}\u{F074}");
    let (face, actual) = single_face_run(&t);
    let expected = shape(&face, &t.text, &[], |c| doc4me_doc::symbol_fonts::symbol_char("Symbol", c).unwrap_or(c));
    assert!(expected.iter().all(|g| g.gid != 0), "the chosen fallback must cover the equation symbols");
    assert_eq!(actual, expected, "WMF output must shape the Symbol encoding, not unrelated private-use characters");
    assert_eq!(actual.iter().map(|g| g.cluster).collect::<Vec<_>>(), t.text.char_indices().map(|(i, _)| i).collect::<Vec<_>>());
    let glyphs: Vec<_> = actual.iter().map(|g| (g.cluster, f64::from(g.x_advance), f64::from(g.x_offset), f64::from(g.y_offset))).collect();
    let placed = layout_metafile_text(&t, face.upem, face.ascent, face.descent, &glyphs).unwrap();
    assert_eq!(
        placed.glyphs.iter().map(|p| p.0).collect::<Vec<_>>(),
        vec![0.0, 30.0, 50.0, 65.0],
        "WMF per-character advances use original clusters"
    );
}

#[test]
fn symbol_parenthesis_pieces_have_standard_unicode_equivalents() {
    for (code, unicode) in [(0xE6, '\u{239B}'), (0xE7, '\u{239C}'), (0xE8, '\u{239D}'), (0xF6, '\u{239E}'), (0xF7, '\u{239F}'), (0xF8, '\u{23A0}')] {
        let private = char::from_u32(0xF000 + code).unwrap();
        assert_eq!(doc4me_doc::symbol_fonts::symbol_char("Symbol", private), Some(unicode));
    }
}

#[test]
fn symbol_parenthesis_pieces_choose_a_covering_fallback_face() {
    let pieces = ['\u{239B}', '\u{239C}', '\u{239D}', '\u{239E}', '\u{239F}', '\u{23A0}'];
    let requested = doc4me_fonts::word::resolve("Symbol", false, false).face;
    if pieces.iter().all(|c| requested.covers(*c)) {
        return;
    }
    let t = text(&wmf("Symbol", 2, &[0xE6, 0xE7, 0xE8, 0xF6, 0xF7, 0xF8], &[14; 6]));
    let (face, actual) = single_face_run(&t);
    assert!(pieces.iter().all(|c| face.covers(*c)), "one fallback face must draw all parenthesis pieces");
    assert!(actual.iter().all(|g| g.gid != 0), "parenthesis pieces must draw actual glyphs");
    let expected = shape(&face, &t.text, &[], |c| doc4me_doc::symbol_fonts::symbol_char("Symbol", c).unwrap_or(c));
    assert_eq!(actual, expected);
    assert_eq!(actual.iter().map(|g| g.cluster).collect::<Vec<_>>(), t.text.char_indices().map(|(i, _)| i).collect::<Vec<_>>());
}

#[test]
fn a_named_symbol_faces_raw_glyph_survives_uncovered_and_unmapped_codes() {
    let db = FontDb::global();
    let base = db.face("Source Sans 3", "Regular");
    let (raw, unicode) = (base.glyph_for('A'), base.glyph_for('∑'));
    assert_ne!(raw, 0);
    assert_ne!(unicode, 0);
    assert_ne!(raw, unicode, "the fixture must distinguish the font's own encoding from Unicode");
    assert_eq!(db.add_font(named_symbol_fixture(raw, unicode)), 1);
    let resolved = doc4me_fonts::word::resolve("Symbol (PCL6)", false, false);
    assert!(!resolved.substituted);
    assert_eq!(resolved.face.glyph_for('\u{F0E5}'), raw);
    assert_eq!(resolved.face.glyph_for('∑'), unicode);
    assert!(!resolved.face.covers('\u{F080}'));
    assert!(!resolved.face.covers('\u{239B}'), "the named fixture must need another face for the piece");
    let fallback = db.fallback_styled('\u{239B}', resolved.face.id(), false, false).expect("a covering parenthesis-piece face");
    let piece = fallback.glyph_for('\u{239B}');
    let fallback = doc4me_fonts::FaceRef::of(&fallback);
    assert_ne!(piece, 0);
    assert_ne!(resolved.face.upem, fallback.upem, "the fixture must exercise mixed font units");
    let cases = [
        (&[0xE5u8, 0x80][..], &[17i16, 19][..], ["\u{F0E5}\u{F080}", "\u{00E5}\u{F080}"], vec![raw, 0], vec![resolved.face.id()], vec![0.0, 17.0]),
        (
            &[0xE5u8, 0xE6, 0x80][..],
            &[17i16, 19, 23][..],
            ["\u{F0E5}\u{F0E6}\u{F080}", "\u{00E5}\u{00E6}\u{F080}"],
            vec![raw, piece, 0],
            vec![resolved.face.id(), fallback.id(), resolved.face.id()],
            vec![0.0, 17.0, 36.0],
        ),
    ];
    for (codes, dx, storage, want, faces, positions) in cases {
        let bytes = wmf("Symbol (PCL6)", 2, codes, dx);
        let mut t = text(&bytes);
        for stored in storage {
            t.text = stored.into();
            let run = metafile_text_run(&t);
            let shaped: Vec<_> = run.glyphs().map(|(_, glyph)| *glyph).collect();
            assert_eq!(run.spans.iter().map(|span| span.face.id()).collect::<Vec<_>>(), faces);
            assert_eq!(run.face.id(), resolved.face.id(), "keep the genuine named face");
            assert_eq!(
                shaped.iter().map(|g| g.gid).collect::<Vec<_>>(),
                want,
                "keep owned glyphs, cover recognized pieces, and leave unknown codes missing"
            );
            assert_eq!(shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), t.text.char_indices().map(|(i, _)| i).collect::<Vec<_>>());
            let placed = run.layout(&t).unwrap();
            assert_eq!(placed.glyphs.iter().map(|p| p.0).collect::<Vec<_>>(), positions);
            let mut natural = t.clone();
            natural.dx.clear();
            let placed = run.layout(&natural).unwrap();
            let owned_advance = f64::from(shaped[0].x_advance) * placed.em / resolved.face.upem;
            let mut expected = vec![0.0, owned_advance];
            if want.len() == 3 {
                expected.push(owned_advance + f64::from(shaped[1].x_advance) * placed.em / fallback.upem);
            }
            assert_eq!(placed.glyphs.iter().map(|p| p.0).collect::<Vec<_>>(), expected);
            t.h_align = craft_metafile::HAlign::Right;
            let right = run.layout(&t).unwrap();
            let width = dx.iter().map(|d| f64::from(*d)).sum::<f64>();
            assert_eq!(right.glyphs.iter().map(|p| p.0).collect::<Vec<_>>(), positions.iter().map(|x| x - width).collect::<Vec<_>>());
            assert_eq!([right.cell[0], right.cell[2]], [-width, 0.0], "one background cell spans the whole record");
            t.h_align = craft_metafile::HAlign::Left;
        }
        assert_eq!(missing(&bytes), [('\u{F080}', 1)], "the unknown code counts once");
    }
}

#[test]
fn an_unmapped_symbol_code_does_not_hide_supported_parenthesis_pieces() {
    let bytes = wmf("Symbol", 2, &[0xE6, 0xE7, 0xE8, 0x80, 0xF6, 0xF7, 0xF8], &[11, 13, 17, 19, 23, 29, 31]);
    let t = text(&bytes);
    let (face, shaped) = single_face_run(&t);
    assert_eq!(missing(&bytes), [('\u{F080}', 1)], "only the unmapped code may be missing");
    assert_eq!(shaped.iter().filter(|g| g.gid == 0).map(|g| g.cluster).collect::<Vec<_>>(), vec![9]);
    assert_eq!(shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), t.text.char_indices().map(|(i, _)| i).collect::<Vec<_>>());
    let glyphs: Vec<_> = shaped.iter().map(|g| (g.cluster, f64::from(g.x_advance), f64::from(g.x_offset), f64::from(g.y_offset))).collect();
    let placed = layout_metafile_text(&t, face.upem, face.ascent, face.descent, &glyphs).unwrap();
    assert_eq!(placed.glyphs.iter().map(|p| p.0).collect::<Vec<_>>(), vec![0.0, 11.0, 24.0, 41.0, 60.0, 83.0, 112.0]);
}

#[test]
fn ordinary_wmf_text_keeps_its_decoded_characters_and_shaping() {
    let t = text(&wmf("Source Sans 3", 0, &[b'A', 0xE9], &[]));
    assert_eq!(t.text, "Aé");
    let (face, actual) = single_face_run(&t);
    assert_eq!(actual, shape(&face, &t.text, &[], |c| c));
    assert!(actual.iter().all(|g| g.gid != 0));
    assert!(missing(&wmf("Source Sans 3", 0, &[b'A', 0xE9], &[])).is_empty());
    assert_eq!(missing(&wmf("Source Sans 3", 2, &[0x80, 0x80], &[])), [('\u{F080}', 2)]);
}

#[test]
fn unknown_symbol_families_do_not_borrow_another_fonts_private_glyphs() {
    let t = text(&wmf("Unknown symbol family", 2, &[0xE5], &[]));
    let (face, actual) = single_face_run(&t);
    assert_eq!(t.text, "\u{F0E5}");
    assert_eq!(actual, shape(&face, &t.text, &[], |c| c));
    assert!(actual.iter().all(|g| g.gid == 0));
}

/// A metafile text run with the given font height and advances, left-aligned at the baseline.
fn meta_text(height: f32, dx: Vec<f32>) -> craft_metafile::Text {
    craft_metafile::Text {
        transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        text: "ab".into(),
        dx,
        font: craft_metafile::Font { family: "Arial".into(), height, ..Default::default() },
        color: [0, 0, 0, 255],
        background: Some([255, 255, 255, 255]),
        h_align: craft_metafile::HAlign::Left,
        v_align: craft_metafile::VAlign::Baseline,
        clip: None,
        region: None,
        clips: Vec::new(),
    }
}

/// A metafile font height of 0 is the file's default size: a 16-unit cell. A negative height is
/// the em size, and a positive one the cell (ascent plus descent, 1200 units of a 1000-unit em
/// here).
#[test]
fn metafile_text_heights() {
    let glyphs = [(0, 500.0, 0.0, 0.0), (1, 500.0, 0.0, 0.0)];
    let em = |h| layout_metafile_text(&meta_text(h, Vec::new()), 1000.0, 900.0, 300.0, &glyphs).map(|l| l.em);
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-9);
    assert!(near(em(0.0), 16.0 * 1000.0 / 1200.0), "{:?}", em(0.0));
    assert!(near(em(-10.0), 10.0), "{:?}", em(-10.0));
    assert!(near(em(24.0), 20.0), "a positive height is the cell: {:?}", em(24.0));
}

/// A cosmetic pen's dashes become whole output pixels (the shortest one pixel), a period under a
/// pixel draws solid, and so does a pattern that would split the path into too many pieces.
#[test]
fn metafile_dashes_follow_the_output_pixel() {
    let cosmetic = metafile_dashes(&[0.75, 0.25], true, 0.5, 100.0).unwrap_or_default();
    assert!(cosmetic.len() == 2 && (cosmetic[0] - 1.5).abs() < 1e-6 && (cosmetic[1] - 0.5).abs() < 1e-6, "{cosmetic:?}");
    assert_eq!(metafile_dashes(&[3.0, 1.0], false, 0.5, 100.0), Some(vec![3.0, 1.0]));
    assert_eq!(metafile_dashes(&[0.2, 0.2], false, 0.5, 100.0), None, "a period under a pixel");
    assert_eq!(metafile_dashes(&[1.0, 1.0], false, 0.5, 1e6), None, "a million pieces");
    assert_eq!(metafile_dashes(&[1.0, -1.0], false, 0.5, 100.0), None, "a negative length");
    assert_eq!(metafile_dashes(&[0.0, 0.0], true, 0.5, 100.0), None, "no length at all");
}

/// The opaque background of a run whose advances move backward covers every pen position, not
/// only the run's total advance.
#[test]
fn metafile_text_cell_spans_backward_advances() {
    let glyphs = [(0, 500.0, 0.0, 0.0), (1, 500.0, 0.0, 0.0)];
    let lay = layout_metafile_text(&meta_text(-10.0, vec![50.0, -40.0]), 1000.0, 800.0, 200.0, &glyphs).expect("a layout");
    assert_eq!(lay.cell, [0.0, -8.0, 50.0, 2.0]);
}

/// Characters the file's font lacks take a font that has them, a mark with its letter; the record's
/// own font still places them.
#[test]
fn text_the_font_lacks_is_drawn_in_another() {
    let mut t = meta_text(-10.0, Vec::new());
    t.text = "a ที่ b".into();
    let run = metafile_text_run(&t);
    assert!(run.glyphs().all(|(_, g)| g.gid != 0));
    assert!(run.spans.len() >= 3, "Arial's letters, Thai ones, Arial's again");
    let thai = &run.spans[1];
    assert_ne!(thai.face.id(), run.face.id());
    assert!("ที่".chars().all(|c| thai.face.covers(c)), "the marks go with their letter");
    let lay = run.layout(&t).expect("a layout");
    assert!(lay.glyphs.windows(2).all(|p| p[1].0 + 4.0 > p[0].0), "left to right: {:?}", lay.glyphs);
}
