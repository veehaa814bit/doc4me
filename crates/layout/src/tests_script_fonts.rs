//! Fonts for complex scripts: one Thai face for a run in a Thai font that isn't installed, the
//! run's own complex-script font, and lines of scripts whose syllables stack. The tests with an
//! issue number are ported from WordCraft (MIT OR Apache-2.0).

use super::*;
use doc4me_doc::{Pos, StoryRef};

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

/// Body paragraph `i`'s layout.
fn para_layout(l: &DocLayout, i: u32) -> &ParaLayout {
    for p in &l.pages {
        for it in &p.items {
            if let Placed::Lines { story: StoryRef::Body, path, para, .. } = it
                && path.0 == vec![i]
            {
                return para;
            }
        }
    }
    panic!("paragraph {i} not laid out");
}

/// A justified line shares its spare width between syllables, even with just one space (#7869).
#[test]
fn aksara_justification_keeps_stacks_whole() {
    use doc4me_doc::props::Align;
    for syllable in ["\u{1B13}\u{1B44}\u{1B13}", "\u{A98F}\u{A9C0}\u{A98F}", "\u{11F12}\u{11F42}\u{11F12}"] {
        for space in ["", " "] {
            let pair = syllable.repeat(2);
            let first = format!("{pair}{space}{pair}");
            let mut p = doc4me_doc::Paragraph::with_text(&format!("{first}\n{pair}"), Default::default());
            // Split the first stack across two drawing runs.
            p.format(0, syllable.len() / 3, &|c| c.bold = Some(true)).unwrap();
            p.props.align = Some(Align::Justify);
            let mut d = Document::new();
            d.body = vec![doc4me_doc::para_block(p)];
            let layout = lay(&d);
            let pl = para_layout(&layout, 0);
            let line = &pl.lines[0];
            assert!((pl.x_of(0, first.len()).unwrap() - line.right).abs() < 0.05, "{first}");
            let mut gaps = Vec::new();
            for (k, c) in pl.clusters.iter().enumerate().take(line.c1).skip(line.c0) {
                let added = line.cl_right(k).unwrap() - line.cl_left(k).unwrap() - c.adv;
                if added > 0.05 {
                    assert!(doc4me_doc::cluster::is_cluster_boundary(&first, c.end), "{first} split at {}", c.end);
                    gaps.push(added);
                }
            }
            assert!(gaps.len() >= 3, "{first}: {gaps:?}");
            assert!(gaps.iter().all(|gap| (gap - gaps[0]).abs() < 0.05), "{gaps:?}");
            assert!(pl.lines[1].xs.last().unwrap() < &line.right);
        }
    }
}

#[test]
fn aksara_wrap_fills_the_line_past_a_lone_space() {
    use doc4me_doc::props::Align;
    for syllable in ["\u{1B13}\u{1B36}", "\u{A98F}\u{A9B6}", "\u{11F12}\u{11F36}"] {
        let prefix = format!("{syllable} ");
        let text = format!("{prefix}{}", syllable.repeat(200));
        let mut d = Document::from_text(&text);
        d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| p.align = Some(Align::Justify)).unwrap();
        let layout = lay(&d);
        let pl = para_layout(&layout, 0);
        assert!(pl.lines.len() > 1);
        assert!(pl.lines[0].stop > prefix.len(), "{syllable}");
        for line in pl.lines.iter().skip(1) {
            assert!((line.start - prefix.len()).is_multiple_of(syllable.len()));
        }
    }
}

/// The issue's run (#1549): Thai letters and digits, Latin letters, digits and the baht sign.
const THAI_RUN: &str = "[D] น้ำ ค่ำ ปั้น ฝั่ง ปู่ ๑๒๓๔๕๖๗๘๙๐ ฿1,250.50";

/// Is a font with Thai letters installed? `false` skips the test.
fn thai_font_installed() -> bool {
    doc4me_fonts::FontDb::global().fallback_for('\u{0E19}', 0).is_some()
}

/// Is a Thai font with Latin letters and digits installed (Tahoma, Leelawadee UI, Thonburi, the
/// TLWG fonts…)? Noto Sans Thai alone has none, so no face covers [`THAI_RUN`]: `false` skips.
fn thai_latin_font_installed() -> bool {
    let face = doc4me_fonts::word::resolve("TH Sarabun New", false, false).face;
    THAI_RUN.chars().filter(|c| !c.is_whitespace()).all(|c| face.covers(c))
}

/// Body paragraph 0 of `text`, its run set in `font` at 16 pt (`None` keeps the document's
/// default font), and the face of every cluster: (cluster start, face).
fn cluster_faces(text: &str, font: Option<&str>) -> Vec<(usize, doc4me_fonts::FaceRef)> {
    let mut d = Document::from_text(text);
    let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.runs[0].props.font = font.map(Into::into);
    p.runs[0].props.size = Some(16.0);
    let l = lay(&d);
    let pl = para_layout(&l, 0);
    pl.clusters.iter().map(|c| (c.start, pl.styles[c.style as usize].face)).collect()
}

#[test]
fn a_missing_thai_font_draws_the_whole_run_in_one_thai_face() {
    if !thai_latin_font_installed() {
        eprintln!("skipped: no Thai font with Latin letters installed");
        return;
    }
    // Word substitutes one font (Cordia New) for a missing Thai font, so the Latin letters, the
    // digits and the baht sign keep the Thai letters' face and size. A Thai name the lists don't
    // spell out ("TH Niramit AS") is matched by its "TH " prefix and substituted the same way.
    let db = doc4me_fonts::FontDb::global();
    for font in ["TH Sarabun New", "Angsana New", "TH Niramit AS"] {
        if db.has_family(font) {
            continue;
        }
        let faces = cluster_faces(THAI_RUN, Some(font));
        let first = faces[0].1;
        let names: Vec<&str> = faces.iter().map(|(_, f)| f.family.as_str()).collect();
        assert!(faces.iter().all(|(_, f)| f.id() == first.id()), "{font}: one face for the run, not {names:?}");
        assert!(first.covers('\u{0E19}') && first.covers('D') && first.covers('1') && first.covers('\u{0E3F}'), "{font} → {}", first.family);
    }
}

/// Body paragraph 0 of `text` at 16 pt, its run set in `font` whose font table alternate
/// (`w:altName`) is `alt`, and the face of every cluster: (cluster start, face).
fn cluster_faces_with_alternate(text: &str, font: &str, alt: &str) -> Vec<(usize, doc4me_fonts::FaceRef)> {
    let mut d = Document::from_text(text);
    let alias = doc4me_doc::FontAlias { font: font.into(), alternate: alt.into(), mac_charset: false };
    d.font_aliases.insert(font.to_lowercase(), alias);
    let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.runs[0].props.font = Some(font.into());
    p.runs[0].props.size = Some(16.0);
    let l = lay(&d);
    let pl = para_layout(&l, 0);
    pl.clusters.iter().map(|c| (c.start, pl.styles[c.style as usize].face)).collect()
}

#[test]
fn a_missing_thai_font_with_a_latin_alternate_still_draws_the_run_in_one_face() {
    if !thai_font_installed() {
        eprintln!("skipped: no Thai font installed");
        return;
    }
    // #2702 draws a missing font in its font table alternate. When the font is Thai and the
    // installed alternate has no Thai letters, the run still takes one face for its Thai and
    // Latin text (#1549), not the alternate for the Latin and per-letter fallback for the Thai.
    let alt = "Source Sans 3";
    let alt_face = doc4me_fonts::word::resolve(alt, false, false).face;
    assert!(!alt_face.covers('\u{0E19}'), "{} has no Thai, so the run must move", alt_face.family);
    let db = doc4me_fonts::FontDb::global();
    // One face for the run needs a Thai font with Latin letters and digits too.
    let thai_latin = thai_latin_font_installed();
    if !thai_latin {
        eprintln!("skipped the one-face cases: no Thai font with Latin letters installed");
    }
    for font in ["TH Sarabun New", "Angsana New"] {
        if !thai_latin || db.has_family(font) {
            continue;
        }
        let faces = cluster_faces_with_alternate(THAI_RUN, font, alt);
        let first = faces[0].1;
        let names: Vec<&str> = faces.iter().map(|(_, f)| f.family.as_str()).collect();
        assert!(faces.iter().all(|(_, f)| f.id() == first.id()), "{font} (alternate {alt}): one face for the run, not {names:?}");
        assert!(first.covers('\u{0E19}') && first.covers('D') && first.covers('1') && first.covers('\u{0E3F}'), "{font} → {}", first.family);
        // A Latin-only run in the same font is drawn in the alternate, as #2702 has it.
        let latin = cluster_faces_with_alternate("Lanterns 1,250", font, alt);
        assert!(latin.iter().all(|(_, f)| f.id() == alt_face.id()), "{font}: Latin text in {alt}");
    }
    // A missing Latin font with the same alternate isn't Thai: its Latin text stays in the
    // alternate and only the Thai letters fall back.
    let faces = cluster_faces_with_alternate("Hello \u{0E2A}\u{0E27}\u{0E31}\u{0E2A}\u{0E14}\u{0E35}", "No Such Latin Font 2702", alt);
    assert!(faces.iter().filter(|(at, _)| *at < 5).all(|(_, f)| f.id() == alt_face.id()), "Hello stays in {alt}");
    assert!(faces.iter().any(|(at, f)| *at >= 6 && f.id() != alt_face.id()), "the Thai letters fall back");
}

#[test]
fn latin_text_in_a_missing_latin_font_stays_in_its_substitute_beside_thai() {
    if !thai_font_installed() {
        eprintln!("skipped: no Thai font installed");
        return;
    }
    // Word keeps Latin text in the Latin font's substitute; only the Thai (or Myanmar) letters
    // fall back. A missing Latin family must not move "Hello" into a Thai face.
    let myanmar = crate::tests_complex::myanmar_face().is_some();
    for requested in ["No Such Latin Font 1549", "Aptos"] {
        let font = Some(requested);
        let latin = doc4me_fonts::word::resolve(requested, false, false).face;
        for text in ["Hello \u{0E2A}\u{0E27}\u{0E31}\u{0E2A}\u{0E14}\u{0E35}", "Hello \u{1019}\u{103C}\u{1014}\u{103A}\u{1019}\u{102C}"] {
            if text.contains('\u{1019}') && !myanmar {
                continue;
            }
            let faces = cluster_faces(text, font);
            let hello: Vec<_> = faces.iter().filter(|(at, _)| *at < 5).collect();
            assert_eq!(hello.len(), 5, "{faces:?}");
            assert!(
                hello.iter().all(|(_, f)| f.id() == latin.id()),
                "{requested}: Hello in {}, not {:?}",
                latin.family,
                hello.iter().map(|(_, f)| f.family.as_str()).collect::<Vec<_>>()
            );
            assert!(faces.iter().any(|(at, f)| *at >= 6 && f.id() != latin.id()), "the other script falls back");
        }
    }
}

#[test]
fn thai_in_an_installed_latin_font_keeps_the_latin_face_for_latin() {
    if !thai_font_installed() {
        eprintln!("skipped: no Thai font installed");
        return;
    }
    // The family exists, so nothing is substituted: Latin stays in it and only the Thai letters
    // fall back, character by character, as before.
    let faces = cluster_faces(THAI_RUN, Some("Source Sans 3"));
    let latin = doc4me_fonts::word::resolve("Source Sans 3", false, false).face;
    assert!(faces.iter().any(|(_, f)| f.id() == latin.id()), "Latin clusters stay in Source Sans 3");
    assert!(faces.iter().any(|(_, f)| f.id() != latin.id() && f.covers('\u{0E19}')), "Thai clusters fall back to a Thai face");
    assert_eq!(faces[0].1.id(), latin.id(), "[D] opens the run in Source Sans 3");
}

#[test]
fn a_missing_latin_font_with_a_thai_complex_script_font_keeps_both() {
    if !thai_font_installed() {
        eprintln!("skipped: no Thai font installed");
        return;
    }
    // A run with its own complex-script font (`w:cs`) draws the Thai letters in that font's
    // substitute and the Latin letters in the Latin font's substitute, as Word does.
    let mut d = Document::from_text(THAI_RUN);
    let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.runs[0].props.font = Some("No Such Latin Font 1549".into());
    p.runs[0].props.font_cs = Some("TH Sarabun New".into());
    let l = lay(&d);
    let pl = para_layout(&l, 0);
    let faces: Vec<_> = pl.clusters.iter().map(|c| pl.styles[c.style as usize].face).collect();
    let latin = doc4me_fonts::word::resolve("No Such Latin Font 1549", false, false).face;
    let thai = doc4me_fonts::word::resolve("TH Sarabun New", false, false).face;
    assert_eq!(faces[0].id(), latin.id(), "[D] in the Latin substitute");
    assert!(faces.iter().any(|f| f.id() == thai.id()), "Thai letters in the Thai substitute {}", thai.family);
}

#[test]
fn a_missing_roman_thai_font_is_not_drawn_in_cambria() {
    // Word draws a missing font the font table classes as roman in Cambria, but a missing Thai
    // font keeps its Thai substitute: the same face whether or not the table calls it roman.
    let db = doc4me_fonts::FontDb::global();
    if db.has_family("TH Sarabun New") {
        eprintln!("skipped: TH Sarabun New is installed");
        return;
    }
    let face = |roman: bool| {
        let mut d = Document::from_text("\u{0E19}\u{0E49}\u{0E33} Thai");
        if roman {
            d.settings.roman_fonts = vec!["TH Sarabun New".into()];
        }
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.runs[0].props.font = Some("TH Sarabun New".into());
        let l = lay(&d);
        let pl = para_layout(&l, 0);
        pl.styles[pl.clusters.last().expect("a cluster").style as usize].face
    };
    let cambria = doc4me_fonts::word::resolve("Cambria", false, false).face;
    assert_ne!(face(true).id(), cambria.id());
    assert_eq!(face(true).id(), face(false).id());
}

/// `w14:ligatures` (Word writes `historicalDiscretional` on whole Khmer documents) turns `liga`
/// and `clig` off, which breaks Khmer OS syllables: Khmer text is shaped the same either way.
#[test]
fn khmer_ignores_the_ligature_setting() {
    use doc4me_doc::props::CharProps;
    let text = "\u{179F}\u{17CA}\u{17BE}\u{1794}\u{17A2}\u{1784}\u{17D2}\u{1780}\u{17C1}\u{178F} \u{1795}\u{17D2}\u{178F}\u{1793}\u{17D2}\u{1791}\u{17B6}\u{1791}\u{17C4}\u{179F}";
    let gids = |ligatures: Option<&str>| {
        let chr = CharProps { font: Some("Khmer OS Siemreap".into()), size: Some(12.0), ligatures: ligatures.map(Into::into), ..Default::default() };
        let mut d = Document::new();
        d.body = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(text, chr))];
        let l = lay(&d);
        para_layout(&l, 0).glyphs.iter().map(|g| g.gid).collect::<Vec<_>>()
    };
    assert_eq!(gids(Some("historicalDiscretional")), gids(None));
    assert_eq!(gids(Some("none")), gids(None));
}

#[test]
fn a_complex_script_run_is_drawn_in_its_script_font_lookup() {
    // A missing complex-script font is looked up as a script font (#7064): it keeps its name,
    // and neither the core font its name starts with nor Calibri draws it. The text it covers is
    // shaped in that face, the one checked for coverage and reported as the substitute, not in
    // the run font lookup's (Courier New for a missing `Courier Foo`).
    let font = "Courier Foo 7064";
    let mut d = Document::from_text("Hello");
    let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.runs[0].props.cs = Some(true);
    p.runs[0].props.font_cs = Some(font.into());
    let l = lay(&d);
    let pl = para_layout(&l, 0);
    let script = doc4me_fonts::word::resolve(font, false, false).face;
    let core = doc4me_fonts::word::resolve("Courier New", false, false).face;
    assert_ne!(script.id(), core.id(), "the two lookups differ on this machine");
    assert!(script.covers('H'));
    for c in &pl.clusters {
        assert_eq!(pl.styles[c.style as usize].face.id(), script.id(), "{}", pl.styles[c.style as usize].face.family);
    }
}

#[test]
fn a_thai_alternate_with_the_letters_is_used() {
    // The file's alternate has the run's Thai and Latin letters, so it draws the run, as in Word.
    let alt = "Sarabun";
    let alt_face = doc4me_fonts::word::resolve(alt, false, false).face;
    if doc4me_fonts::FontDb::global().has_family("Angsana New") {
        return;
    }
    let mut d = Document::from_text(THAI_RUN);
    d.font_aliases.insert("angsana new".into(), doc4me_doc::FontAlias { font: "Angsana New".into(), alternate: alt.into(), mac_charset: false });
    assert!(!crate::para::thai_stand_in(&d, "Angsana New", (false, false), THAI_RUN));
    let faces = cluster_faces_with_alternate(THAI_RUN, "Angsana New", alt);
    assert!(faces.iter().all(|(_, f)| f.id() == alt_face.id()));
}

#[test]
fn a_missing_thai_font_with_a_latin_alternate_keeps_its_own_size() {
    // TH Sarabun New's letters are smaller than Sarabun's at the same size: its fit applies to a
    // run moved to Sarabun from the file's Latin alternate, Thai and Latin letters alike.
    let font = "TH Sarabun New";
    if doc4me_fonts::FontDb::global().has_family(font) || doc4me_fonts::FontDb::global().has_family("TH SarabunPSK") {
        return;
    }
    let widths = |alt: Option<&str>, complex_only: bool| -> Vec<f32> {
        let mut d = Document::from_text(THAI_RUN);
        if let Some(alt) = alt {
            d.font_aliases.insert(font.to_lowercase(), doc4me_doc::FontAlias { font: font.into(), alternate: alt.into(), mac_charset: false });
        }
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        if !complex_only {
            p.runs[0].props.font = Some(font.into());
        }
        p.runs[0].props.font_cs = Some(font.into());
        let l = lay(&d);
        para_layout(&l, 0).clusters.iter().map(|c| c.adv).collect()
    };
    for complex_only in [false, true] {
        assert_eq!(widths(Some("Source Sans 3"), complex_only), widths(None, complex_only), "complex only: {complex_only}");
    }
}
