use std::sync::Arc;

use doc4me_doc::para::InlineObject;
use doc4me_doc::props::NumRef;
use doc4me_doc::{Block, CharProps, Document, ListKind, Paragraph, Table, Watermark, para_block};

use crate::*;

fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(16, 8, |x, y| image::Rgba([(x * 15) as u8, (y * 30) as u8, 200, 255]));
    let mut buf = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).unwrap();
    buf
}

/// Headings, a bold run, a hyperlink, an internal link, a list, a table and a picture.
fn sample() -> Document {
    let mut d = Document::new();
    d.core.title = "PDF Sample".into();
    d.core.creator = "Ada Writer".into();
    d.core.subject = "Testing".into();
    d.core.keywords = "pdf, export".into();
    d.core.created = "2024-05-06T07:08:09Z".into();
    let mut b = Vec::new();
    let mut h1 = Paragraph::with_text("Introduction", CharProps::default()).styled("Heading1");
    let n = h1.len();
    h1.insert_object(n, InlineObject::BookmarkStart { name: "intro".into() }, &CharProps::default()).unwrap();
    b.push(para_block(h1));
    let mut p = Paragraph::with_text("Hello Doc4Me, ", CharProps::default());
    let n = p.len();
    p.insert_text(n, "bold words", &CharProps { bold: Some(true), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, " and a website", &CharProps { link: Some("https://example.com/".into()), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, " back to top", &CharProps { link: Some("#intro".into()), italic: Some(true), ..Default::default() }).unwrap();
    b.push(para_block(p));
    b.push(para_block(Paragraph::with_text("Details", CharProps::default()).styled("Heading2")));
    let list = std::sync::Arc::make_mut(&mut d.numbering).add_list(ListKind::Numbered);
    for t in ["alpha item", "beta item"] {
        let mut q = Paragraph::with_text(t, CharProps::default()).styled("ListParagraph");
        q.props.numbering = Some(NumRef { num: list, level: 0 });
        b.push(para_block(q));
    }
    let mut t = Table::new(2, 2, 400.0);
    for (r, c, s) in [(0, 0, "Cell00"), (0, 1, "Cell01"), (1, 0, "Cell10"), (1, 1, "Cell11")] {
        t.rows[r].cells[c].blocks = vec![para_block(Paragraph::with_text(s, CharProps::default()))];
    }
    b.push(Arc::new(Block::Table(t)));
    let key = d.add_media(png(), "png");
    let mut ip = Paragraph::with_text("Figure: ", CharProps::default());
    let n = ip.len();
    ip.insert_object(
        n,
        InlineObject::Image {
            media: key,
            w: 80.0,
            h: 40.0,
            alt: "gradient".into(),
            float: Default::default(),
            crop: [0.1, 0.0, 0.0, 0.0],
            ole: None,
            video: None,
        },
        &CharProps::default(),
    )
    .unwrap();
    b.push(para_block(ip));
    let mut big = Paragraph::with_text("Second page", CharProps::default()).styled("Heading1");
    big.props.page_break_before = Some(true);
    b.push(para_block(big));
    b.push(para_block(Paragraph::with_text(
        "Dotted and wavy",
        CharProps { underline: Some(doc4me_doc::props::Underline::Wave), ..Default::default() },
    )));
    d.body = b;
    d.settings.watermark = Some(Watermark::default());
    d.settings.page_color = Some(Rgb(0xFF, 0xFE, 0xF0));
    d
}

/// Text of every page through hayro's interpreter (glyph → Unicode via ToUnicode / ActualText).
pub(crate) fn extract_text(bytes: &[u8]) -> Vec<String> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    struct Ex(String);
    impl Device<'_> for Ex {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, g: &Glyph<'_>, _: kurbo::Affine, _: kurbo::Affine, _: &Paint<'_>, mode: &GlyphDrawMode) {
            // Synthetic bold fills and then strokes each glyph: one character, two draws.
            if matches!(mode, GlyphDrawMode::Stroke(_)) {
                return;
            }
            match g.as_unicode() {
                Some(hayro_cmap::BfString::Char(c)) => self.0.push(c),
                Some(hayro_cmap::BfString::String(s)) => self.0.push_str(&s),
                None => self.0.push('\u{FFFD}'),
            }
        }
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    pdf.pages()
        .iter()
        .map(|page| {
            let mut ctx =
                Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
            let mut ex = Ex(String::new());
            interpret_page(page, &mut ctx, &mut ex);
            ex.0
        })
        .collect()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn exports_pages_text_and_structure() {
    let d = sample();
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert!(lay.pages.len() >= 2);
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let pdf = hayro_syntax::Pdf::new(bytes.clone()).expect("parse");
    assert_eq!(pdf.pages().len(), lay.pages.len());
    let text = extract_text(&bytes);
    let all = squash(&text.concat());
    for w in
        ["Introduction", "Hello Doc4Me,", "bold words", "website", "Details", "alpha item", "beta item", "Cell00", "Cell11", "Second page", "DRAFT"]
    {
        assert!(all.contains(w), "{w:?} missing from {all:?}");
    }
    assert!(squash(&text[0]).contains("Hello Doc4Me, bold words and a website back to top"), "{:?}", text[0]);

    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { compress: false, ..Default::default() }).unwrap()).into_owned();
    assert!(raw.contains("/FontFile2") || raw.contains("/FontFile3"), "embedded fonts");
    assert!(raw.contains("/ToUnicode"));
    assert!(raw.contains("/URI (https://example.com/)") || raw.contains("/URI(https://example.com/)"), "URL link");
    assert!(raw.contains("/Subtype /Link") || raw.contains("/Subtype/Link"));
    assert!(raw.contains("/Outlines"), "outline");
    assert!(raw.contains("Introduction"));
    assert!(raw.contains("/StructTreeRoot"), "tagged");
    assert!(raw.contains("/Image"), "picture");
    assert!(raw.contains("PDF Sample"), "title");
    assert!(raw.contains("Ada Writer"), "author");
    assert!(raw.contains("D:20240506070809"), "creation date");
}

#[test]
fn page_selection_and_errors() {
    let d = sample();
    let one = export(&d, &PdfOptions { pages: Some(vec![1]), tagged: false, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(one.clone()).unwrap();
    assert_eq!(pdf.pages().len(), 1);
    assert!(squash(&extract_text(&one)[0]).contains("Second page"));
    assert_eq!(export(&d, &PdfOptions { pages: Some(vec![99]), ..Default::default() }), Err(PdfError::BadPage(100)));
    assert_eq!(export(&d, &PdfOptions { pages: Some(vec![]), ..Default::default() }), Err(PdfError::NoPages));
}

#[test]
fn booklet_sheets_follow_fold_order_and_split_at_the_requested_sheet_count() {
    assert_eq!(booklet_sheets(&[0, 1, 2, 3], 0), vec![[Some(3), Some(0)], [Some(1), Some(2)]]);
    assert_eq!(booklet_sheets(&[0, 1], 0), vec![[None, Some(0)], [Some(1), None]]);
    assert_eq!(booklet_sheets(&[0, 1, 2, 3, 4], 1), vec![[Some(3), Some(0)], [Some(1), Some(2)], [None, Some(4)], [None, None]]);
}

#[test]
fn book_fold_exports_two_pages_per_landscape_sheet_and_can_be_disabled() {
    let mut d = sample();
    d.set_book_fold(true, 0);
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert!(lay.pages.len() >= 2);

    let options = PdfOptions { pages: Some(vec![0, 1]), compress: false, ..Default::default() };
    let bytes = export_layout(&d, &lay, &options).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes.clone()).expect("parse booklet");
    assert_eq!(pdf.pages().len(), 2, "two selected pages make one double-sided sheet");
    assert!(pdf.pages().iter().all(|p| {
        let r = p.media_box();
        (r.width().round(), r.height().round()) == (792.0, 612.0)
    }));
    let raw = String::from_utf8_lossy(&bytes);
    assert!(!raw.contains("/Outlines") && !raw.contains("/StructTreeRoot") && !raw.contains("/Subtype /Link"));
    let text = extract_text(&bytes);
    assert!(squash(&text.concat()).contains("Introduction"));

    let separate = export_layout(&d, &lay, &PdfOptions { pages: Some(vec![0, 1]), booklet: false, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(separate).expect("parse separate pages");
    assert_eq!(pdf.pages().len(), 2);
    let r = pdf.pages()[0].media_box();
    assert_eq!((r.width().round(), r.height().round()), (396.0, 612.0));

    let part = d.add_part(doc4me_doc::PartKind::Comment, vec![para_block(Paragraph::with_text("Booklet markup note", CharProps::default()))]);
    d.comments.insert(0, doc4me_doc::Comment { author: "Ada Reviewer".into(), part, ..Default::default() });
    d.insert_object(&doc4me_doc::Pos::body(1, 3), InlineObject::CommentStart { id: 0 }, &CharProps::default()).unwrap();
    let marked_layout = layout(&d, &mut LayoutCache::new(), &LayoutOptions { comment_balloons: true, ..Default::default() });
    let marked = export_layout(&d, &marked_layout, &PdfOptions { pages: Some(vec![0, 1]), comments: true, ..Default::default() }).unwrap();
    let text = squash(&extract_text(&marked).concat());
    assert!(!text.contains("Booklet markup note") && !text.contains("Ada Reviewer"), "booklet print leaves comment balloons off: {text}");
}

#[test]
fn hostile_documents_export() {
    let mut d = Document::from_text("x");
    d.last_section.page_w = f32::NAN;
    d.last_section.page_h = 1e9;
    d.media.insert("bad.png".into(), Arc::new(b"not an image".to_vec()));
    let mut p = Paragraph::with_text("pic ", CharProps::default());
    p.insert_object(
        4,
        InlineObject::Image {
            media: "bad.png".into(),
            w: f32::INFINITY,
            h: -3.0,
            alt: String::new(),
            float: Default::default(),
            crop: [f32::NAN; 4],
            ole: None,
            video: None,
        },
        &CharProps::default(),
    )
    .unwrap();
    p.insert_object(
        0,
        InlineObject::Image {
            media: "missing".into(),
            w: 10.0,
            h: 10.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
            video: None,
        },
        &CharProps::default(),
    )
    .unwrap();
    d.body.push(para_block(p));
    let mut q =
        Paragraph::with_text("Unknown font 😀 עברית", CharProps { font: Some("No Such Font".into()), size: Some(2000.0), ..Default::default() });
    q.props.style = Some("Heading9".into());
    d.body.push(para_block(q));
    d.settings.watermark = Some(Watermark { text: "   ".into(), ..Default::default() });
    let _ = export(&d, &PdfOptions::default());
    d.settings.watermark = Some(Watermark { text: "😀".repeat(500), font: "Nope".into(), diagonal: false, ..Default::default() });
    let _ = export(&d, &PdfOptions { tagged: false, ..Default::default() });
    assert!(export(&Document::new(), &PdfOptions::default()).unwrap().starts_with(b"%PDF"));
}

#[test]
fn tracked_deletions_are_left_out_without_markup() {
    use doc4me_doc::{Revision, RevisionKind};
    let mut d = Document::new();
    d.revisions.push(Revision { kind: RevisionKind::Delete, author: "Ada".into(), date: String::new(), date_utc: String::new(), move_name: None });
    d.revisions.push(Revision { kind: RevisionKind::Insert, author: "Ada".into(), date: String::new(), date_utc: String::new(), move_name: None });
    let mut p = Paragraph::with_text("Keep ", CharProps::default());
    let n = p.len();
    p.insert_text(n, "DELETEDTEXT ", &CharProps { del: Some(0), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, "INSERTED", &CharProps { ins: Some(1), ..Default::default() }).unwrap();
    d.body = vec![para_block(p)];
    // The default export shows the final text, as Word's "No Markup" does.
    let text = squash(&extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat());
    assert_eq!(text, "Keep INSERTED");
    // With markup the deletion is still there (struck through).
    let text = squash(&extract_text(&export(&d, &PdfOptions { include_markup: true, ..Default::default() }).unwrap()).concat());
    assert_eq!(text, "Keep DELETEDTEXT INSERTED");
}

#[test]
fn deleted_heading_text_stays_out_of_bookmarks_and_tags() {
    use doc4me_doc::{Revision, RevisionKind};
    let mut d = Document::new();
    d.revisions.push(Revision { kind: RevisionKind::Delete, author: "Ada".into(), date: String::new(), date_utc: String::new(), move_name: None });
    let del = CharProps { del: Some(0), ..Default::default() };
    // "Intro SECRET Part" with "SECRET " deleted, then a heading deleted as a whole.
    let mut h = Paragraph::with_text("Intro ", CharProps::default()).styled("Heading1");
    let n = h.len();
    h.insert_text(n, "SECRET ", &del).unwrap();
    let n = h.len();
    h.insert_text(n, "Part", &CharProps::default()).unwrap();
    let gone = Paragraph::with_text("GONE", del.clone()).styled("Heading1");
    d.body = vec![para_block(h), para_block(Paragraph::with_text("Body text", CharProps::default())), para_block(gone)];
    let raw = |opts: PdfOptions| String::from_utf8_lossy(&export(&d, &PdfOptions { compress: false, ..opts }).unwrap()).into_owned();
    // Bookmarks alone (untagged), then bookmarks and heading tags: the final text only.
    for tagged in [false, true] {
        let pdf = raw(PdfOptions { tagged, ..Default::default() });
        assert!(!pdf.contains("SECRET") && !pdf.contains("GONE"), "tagged {tagged}: deleted heading text in the PDF");
        assert!(pdf.contains("/Outlines") && pdf.contains("Intro Part"), "tagged {tagged}: no bookmark for the heading");
    }
    // With markup the deleted text is shown, and so it is in the bookmarks.
    let pdf = raw(PdfOptions { include_markup: true, ..Default::default() });
    assert!(pdf.contains("Intro SECRET Part") && pdf.contains("GONE"));
}

#[test]
fn hidden_heading_text_stays_out_of_bookmarks_and_tags() {
    let mut d = Document::new();
    // Hidden text both directly and through a character style.
    std::sync::Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "Secret".into(),
        name: "Secret".into(),
        kind: doc4me_doc::StyleKind::Character,
        chr: CharProps { hidden: Some(true), ..Default::default() },
        ..Default::default()
    });
    let hidden = CharProps { hidden: Some(true), ..Default::default() };
    // "Intro SECRET Part" with "SECRET " hidden, a heading hidden as a whole, and one hidden by style.
    let mut h = Paragraph::with_text("Intro ", CharProps::default()).styled("Heading1");
    let n = h.len();
    h.insert_text(n, "SECRET ", &hidden).unwrap();
    let n = h.len();
    h.insert_text(n, "Part", &CharProps::default()).unwrap();
    let gone = Paragraph::with_text("GONE", hidden.clone()).styled("Heading1");
    let styled = Paragraph::with_text("STYLED", CharProps { style: Some("Secret".into()), ..Default::default() }).styled("Heading1");
    d.body = vec![
        para_block(h),
        para_block(Paragraph::with_text("Body text", CharProps::default())),
        para_block(gone),
        para_block(styled),
        para_block(Paragraph::with_text("More text", CharProps::default())),
    ];
    let raw = |opts: PdfOptions| String::from_utf8_lossy(&export(&d, &PdfOptions { compress: false, ..opts }).unwrap()).into_owned();
    // The PDF never prints hidden text, with or without markup, so neither do bookmarks or tags.
    for (tagged, include_markup) in [(false, false), (true, false), (true, true)] {
        let pdf = raw(PdfOptions { tagged, include_markup, ..Default::default() });
        let what = format!("tagged {tagged} markup {include_markup}");
        assert!(!pdf.contains("SECRET") && !pdf.contains("GONE") && !pdf.contains("STYLED"), "{what}: hidden heading text in the PDF");
        assert!(pdf.contains("/Outlines") && pdf.contains("Intro Part"), "{what}: no bookmark for the heading");
    }
}

/// The CPU time `f` takes on this thread, in seconds. On Linux it is the scheduler's count of the
/// time the thread actually ran, so the time it waits while other work on a busy machine has the
/// CPU is left out; elsewhere, wall-clock time.
fn cpu_cost(f: &mut impl FnMut()) -> f64 {
    let ran = || {
        let s = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        s.split_whitespace().next()?.parse::<u64>().ok()
    };
    let (t, before) = (std::time::Instant::now(), ran());
    f();
    match (before, ran()) {
        (Some(a), Some(b)) => b.saturating_sub(a) as f64 * 1e-9,
        _ => t.elapsed().as_secs_f64(),
    }
}

/// How much more `big` costs than `small`, for `big` an input `scale` times the size of `small`'s:
/// (small, big, big / small), ~`scale` when linear and ~`scale`² when quadratic. Each is the
/// cheapest of several runs after a warm-up, the runs alternating so a busy spell slows both sizes
/// alike; `small` is timed `scale` times over per run, so both timings are long against the clock's
/// resolution.
fn cost_ratio(scale: usize, mut small: impl FnMut(), mut big: impl FnMut()) -> (f64, f64, f64) {
    small();
    big();
    let mut small_scaled = || (0..scale).for_each(|_| small());
    let (mut t1, mut tk) = (f64::INFINITY, f64::INFINITY);
    for _ in 0..5 {
        t1 = t1.min(cpu_cost(&mut small_scaled) / scale as f64);
        tk = tk.min(cpu_cost(&mut big));
    }
    (t1, tk, tk / t1.max(1e-9))
}

#[test]
fn long_fragmented_hidden_headings_export_in_linear_time() {
    // Headings of n chars in one-char runs: all hidden with bold alternating, and hidden and visible
    // alternating. Layout and the bookmark/tag titles once scanned every left-out range for every
    // char, quadratic in n. Machine-independent: the cost for 8n against n, linear ~8, quadratic ~64.
    let doc = |n: usize| {
        let heading = |visible_every_other: bool| {
            let mut h = Paragraph::with_text(&"abcdefg ".repeat(n / 8), CharProps::default()).styled("Heading1");
            h.runs = (0..n)
                .map(|i| {
                    let hidden = !(visible_every_other && i % 2 == 1);
                    doc4me_doc::Run { len: 1, props: CharProps { hidden: Some(hidden), bold: Some(i % 4 < 2), ..Default::default() } }
                })
                .collect();
            para_block(h)
        };
        let mut d = Document::new();
        d.body = vec![heading(false), heading(true), para_block(Paragraph::with_text("After", CharProps::default()))];
        d
    };
    let opts = PdfOptions { compress: false, ..Default::default() };
    let n = 12_500;
    let (small, big) = (doc(n), doc(8 * n));
    let (t1, t8, ratio) = cost_ratio(
        8,
        || {
            export(&small, &opts).unwrap();
        },
        || {
            export(&big, &opts).unwrap();
        },
    );
    eprintln!("t(n) {t1:.3} s, t(8n) {t8:.3} s, ratio {ratio:.1}");
    assert!(ratio < 24.0, "8x the text took {ratio:.1}x the time ({t1:.3} s → {t8:.3} s): not linear");
    let pdf = String::from_utf8_lossy(&export(&big, &opts).unwrap()).into_owned();
    // The all-hidden heading has no bookmark; the other is titled with its visible chars only.
    assert!(!pdf.contains("abcd"), "hidden heading text in a title");
    assert!(pdf.contains("bdf bdf"), "no title for the half-visible heading");
}

#[test]
fn table_style_hidden_heading_text_stays_out_of_bookmarks_and_tags() {
    // Hidden by the table style's header row, so only the layout's resolution (table conditional
    // formatting under the runs' own) says the text is hidden.
    let mut d = Document::new();
    std::sync::Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "SecretHeader".into(),
        name: "Secret Header".into(),
        kind: doc4me_doc::StyleKind::Table,
        table: Some(doc4me_doc::styles::TableStyleParts { header_chr: CharProps { hidden: Some(true), ..Default::default() }, ..Default::default() }),
        ..Default::default()
    });
    let mut t = Table::new(2, 2, 400.0);
    t.props.style = Some("SecretHeader".into());
    // Header row: a heading hidden as a whole, and "Shown SECRET" where "Shown " is unhidden directly.
    let mut partly = Paragraph::with_text("Shown ", CharProps { hidden: Some(false), ..Default::default() }).styled("Heading1");
    let n = partly.len();
    partly.insert_text(n, "SECRET", &CharProps::default()).unwrap();
    t.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("GONE", CharProps::default()).styled("Heading1"))];
    t.rows[0].cells[1].blocks = vec![para_block(partly)];
    t.rows[1].cells[0].blocks = vec![para_block(Paragraph::with_text("Body cell", CharProps::default()))];
    d.body = vec![para_block(Paragraph::with_text("Before", CharProps::default())), Arc::new(Block::Table(t))];
    let raw = |opts: PdfOptions| String::from_utf8_lossy(&export(&d, &PdfOptions { compress: false, ..opts }).unwrap()).into_owned();
    for (tagged, include_markup) in [(false, false), (true, false), (true, true)] {
        let pdf = raw(PdfOptions { tagged, include_markup, ..Default::default() });
        let what = format!("tagged {tagged} markup {include_markup}");
        assert!(!pdf.contains("SECRET") && !pdf.contains("GONE"), "{what}: hidden table heading text in the PDF");
        assert!(pdf.contains("/Outlines") && pdf.contains("Shown"), "{what}: no bookmark for the visible part");
    }
}

#[test]
fn positioned_words_keep_actual_text_and_individual_unicode_maps() {
    for (font, spacing, fitted) in [("Verdana", 0.0, true), ("Verdana", 2.0, false), ("Source Sans 3", 2.0, false)] {
        let mut d = Document::new();
        d.body = vec![para_block(Paragraph::with_text(
            "Management Objective",
            CharProps { font: Some(font.into()), size: Some(12.0), spacing: Some(spacing), ..Default::default() },
        ))];
        for tagged in [false, true] {
            let bytes = export(&d, &PdfOptions { tagged, compress: false, ..Default::default() }).unwrap();
            let raw = String::from_utf8_lossy(&bytes);
            if fitted {
                assert!(raw.matches("/ActualText").count() >= 2, "logical fitted words in tagged={tagged}");
            } else {
                assert!(!raw.contains("/ActualText"), "intentional tracking keeps native extraction: {font}/{tagged}");
            }
            for (at, _) in raw.match_indices("/ActualText") {
                let before = &raw[..at];
                let bt = before.rfind("\nBT").expect("ActualText must be inside a text object");
                assert!(before.rfind("\nET").is_none_or(|et| bt > et));
                let after = &raw[at..];
                assert!(after.find("EMC").unwrap() < after.find("\nET").unwrap(), "close the span before ending the text object");
            }
            // Hayro uses the individual font map. Every character must remain readable once.
            assert_eq!(squash(&extract_text(&bytes).concat()), "Management Objective");
        }
    }
}

#[test]
fn logical_word_spans_keep_tabs_spaces_long_words_and_reversed_maps() {
    let make = |ranges: Vec<std::ops::Range<usize>>| {
        ranges.into_iter().map(|r| KrillaGlyph::new(glyph_id(1), 1.0, 0.0, 0.0, 0.0, r, None)).collect::<Vec<_>>()
    };
    let text = "Ab\tCd é E";
    let gs = make(vec![0..1, 1..2, 3..4, 4..5, 5..6, 6..8, 8..9, 9..10]);
    assert_eq!(logical_word_spans(text, &gs, |_| 0.5), vec![(0..2, 0..2), (2..4, 3..5)]);
    assert!(logical_word_spans(text, &gs, |_| 1.0).is_empty(), "native advances retain the original mapping path");
    let mut spaced = gs.clone();
    spaced[0].x_advance = 1.02;
    assert_eq!(logical_word_spans(text, &spaced, |_| 1.0), vec![(0..2, 0..2)], "only the expanded word needs replacement text");
    let reverse = gs.into_iter().rev().collect::<Vec<_>>();
    assert!(logical_word_spans(text, &reverse, |_| 0.5).is_empty());
    let long = "a".repeat(129);
    assert!(logical_word_spans(&long, &make((0..129).map(|i| i..i + 1).collect()), |_| 0.5).is_empty());
    assert!(logical_word_spans("éé", &make(vec![0..2, 2..4]), |_| 0.5).is_empty());
}

#[test]
fn text_mapping_handles_ligatures_and_extras() {
    let d = Document::from_text("office affine");
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let bytes = export_layout(&d, &lay, &PdfOptions::default()).unwrap();
    assert!(squash(&extract_text(&bytes)[0]).contains("office affine"));
}

#[test]
fn shapes_have_paths() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    for k in [
        ShapeKind::Rectangle,
        ShapeKind::RoundedRectangle,
        ShapeKind::Ellipse,
        ShapeKind::Star,
        ShapeKind::Heart,
        ShapeKind::Arrow,
        ShapeKind::Line,
        ShapeKind::Diamond,
        ShapeKind::Triangle,
    ] {
        assert!(shape_path(k, &r, Default::default()).is_some(), "{k:?}");
    }
    // A line or connector may be flat (horizontal or vertical); a closed shape may not.
    for k in [ShapeKind::Line, ShapeKind::StraightConnector] {
        assert!(shape_path(k, &Rect::new(0.0, 5.0, 10.0, 0.0), Default::default()).is_some(), "{k:?} horizontal");
        assert!(shape_path(k, &Rect::new(5.0, 0.0, 0.0, 10.0), Default::default()).is_some(), "{k:?} vertical");
        assert!(shape_path(k, &Rect::new(5.0, 5.0, 0.0, 0.0), Default::default()).is_none(), "{k:?} without length");
        // Hostile sizes reach `shape_path` unclamped through the public fields.
        for (w, h) in [(f32::NAN, 0.0), (f32::INFINITY, 0.0), (10.0, f32::NEG_INFINITY), (-10.0, 0.0), (0.0, -10.0), (10.0, -1.0)] {
            assert!(shape_path(k, &Rect { x: 0.0, y: 0.0, w, h }, Default::default()).is_none(), "{k:?} {w} x {h}");
        }
    }
    assert!(shape_path(ShapeKind::Rectangle, &Rect::new(0.0, 5.0, 10.0, 0.0), Default::default()).is_none());
    assert!(shape_path(ShapeKind::Ellipse, &Rect::new(0.0, 0.0, f32::NAN, 1.0), Default::default()).is_none());
    assert_eq!(parse_iso("2024-02-03T04:05:06Z"), Some((2024, 2, 3, 4, 5, 6)));
    assert_eq!(parse_iso("garbage"), None);
    assert_eq!(civil(0), (1970, 1, 1, 0, 0, 0));
}

#[test]
fn fields_put_their_shown_text_in_the_text_layer() {
    // "Page 1 of 2" in the footer: the page fields' numbers, not the objects' placeholder
    // characters, are what copying, search and screen readers get.
    let mut d = Document::new();
    let mut f = Paragraph::with_text("Page  of ", CharProps::default());
    let field =
        |instr: &str| InlineObject::Field { instr: instr.into(), result: String::new(), locked: false, dirty: false, code: false, form: None };
    f.insert_object(5, field("PAGE"), &CharProps::default()).unwrap();
    let n = f.len();
    f.insert_object(n, field("NUMPAGES"), &CharProps::default()).unwrap();
    let id = d.add_part(doc4me_doc::PartKind::Footer, vec![para_block(f)]);
    d.last_section.footers.default = Some(id);
    let mut body = Paragraph::with_text("Body", CharProps::default());
    body.props.page_break_before = None;
    let mut second = Paragraph::with_text("More", CharProps::default());
    second.props.page_break_before = Some(true);
    d.body = vec![para_block(body), para_block(second)];
    let text = extract_text(&export(&d, &PdfOptions::default()).unwrap());
    assert_eq!(text.len(), 2);
    assert!(text.iter().all(|t| !t.contains('\u{FFFC}')), "{text:?}");
    assert!(squash(&text[0]).contains("Page 1 of 2") && squash(&text[1]).contains("Page 2 of 2"), "{text:?}");
}

/// Bundled Source Sans 3 renamed to `family`, with glyph `gid` turned into a composite glyph whose
/// component list is cut off: fonts still parse and shape, but krilla's subsetter rejects it.
fn unsubsettable_font(family: &str, gid: u16) -> Vec<u8> {
    let mut f = doc4me_fonts::bundled()[0].to_vec();
    let rename = |f: &mut Vec<u8>, from: &[u8], to: &[u8]| {
        let mut i = 0;
        while i + from.len() <= f.len() {
            if &f[i..i + from.len()] == from {
                f[i..i + from.len()].copy_from_slice(to);
            }
            i += 1;
        }
    };
    let wide = |s: &str| s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect::<Vec<u8>>();
    assert_eq!(family.len(), "Source Sans 3".len());
    rename(&mut f, &wide("Source Sans 3"), &wide(family));
    rename(&mut f, b"Source Sans 3", family.as_bytes());
    let u16_at = |f: &[u8], o: usize| u16::from_be_bytes([f[o], f[o + 1]]);
    let u32_at = |f: &[u8], o: usize| u32::from_be_bytes([f[o], f[o + 1], f[o + 2], f[o + 3]]);
    let table = |f: &[u8], tag: &[u8]| {
        (0..u16_at(f, 4) as usize).map(|t| 12 + t * 16).find(|r| &f[*r..*r + 4] == tag).map(|r| u32_at(f, r + 8) as usize).unwrap()
    };
    let (head, loca, glyf) = (table(&f, b"head"), table(&f, b"loca"), table(&f, b"glyf"));
    let g = gid as usize;
    let off = if u16_at(&f, head + 50) == 0 {
        // Short offsets (halved): the glyph keeps only its 10-byte header.
        let start = u16_at(&f, loca + g * 2);
        f[loca + g * 2 + 2..loca + g * 2 + 4].copy_from_slice(&(start + 5).to_be_bytes());
        start as usize * 2
    } else {
        let start = u32_at(&f, loca + g * 4);
        f[loca + g * 4 + 4..loca + g * 4 + 8].copy_from_slice(&(start + 10).to_be_bytes());
        start as usize
    };
    // numberOfContours = -1: a composite glyph, with no room left for its components.
    f[glyf + off..glyf + off + 2].copy_from_slice(&(-1i16).to_be_bytes());
    f
}

/// Glyphs drawn as text and paths drawn, over every page.
fn count_glyphs_and_paths(bytes: &[u8]) -> (usize, usize) {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    struct Count(usize, usize);
    impl Device<'_> for Count {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {
            self.1 += 1;
        }
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, _: &Glyph<'_>, _: kurbo::Affine, _: kurbo::Affine, _: &Paint<'_>, _: &GlyphDrawMode) {
            self.0 += 1;
        }
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut n = Count(0, 0);
    for page in pdf.pages().iter() {
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut n);
    }
    (n.0, n.1)
}

#[test]
fn unsubsettable_font_is_drawn_as_outlines() {
    let db = doc4me_fonts::FontDb::global();
    let o = db.face("Source Sans 3", "Regular").glyph_for('o');
    let family = "Broken Sans 3";
    db.add_font(unsubsettable_font(family, u16::try_from(o).unwrap()));
    assert!(db.has_family(family));
    // Leave out the glyph after the broken one: its start moved into the broken glyph's data.
    let text: String = "Broken font, good export".chars().filter(|c| db.face(family, "Regular").glyph_for(*c) != o + 1).collect();
    let doc = |font: &str| {
        let mut d = Document::new();
        d.body = vec![para_block(Paragraph::with_text(&text, CharProps { font: Some(font.into()), ..Default::default() }))];
        d
    };
    let opts = PdfOptions { tagged: false, ..Default::default() };
    // The intact font is embedded as text.
    let (glyphs, _) = count_glyphs_and_paths(&export(&doc("Source Sans 3"), &opts).unwrap());
    assert!(glyphs > 0);
    // The broken one used to fail the whole export ("failed to subset font: malformed font");
    // now its text is drawn as outlines.
    let bytes = export(&doc(family), &opts).unwrap();
    let (glyphs, paths) = count_glyphs_and_paths(&bytes);
    assert_eq!(glyphs, 0, "no text in the font krilla can't subset");
    assert!(paths > 0, "its glyphs are drawn as outlines");
}

#[test]
fn flat_lines_in_a_group_are_drawn() {
    // A horizontal divider inside a group has no height (`a:ext cy="0"`): it used to be left out
    // of the PDF, though the screen drew it. A floating line on its own gets a 1 pt frame.
    use doc4me_doc::para::{Anchor, Float, GroupChild, ShapeKind, Wrap};
    let line = |w: f32, h: f32| InlineObject::Shape {
        kind: ShapeKind::Line,
        w,
        h,
        fill: None,
        stroke: Some(doc4me_doc::props::Rgb(192, 0, 0)),
        stroke_width: 1.5,
        float: Float::default(),
        story: None,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    let doc = |children: Vec<GroupChild>| {
        let float = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 72.0, y: 200.0, ..Default::default() };
        let group = InlineObject::Group { w: 300.0, h: 100.0, float, ch_w: 300.0, ch_h: 100.0, children, canvas: None };
        let mut p = Paragraph::with_text("Anchor", CharProps::default());
        p.insert_object(0, group, &CharProps::default()).unwrap();
        let mut d = Document::new();
        d.body = vec![para_block(p)];
        d
    };
    let paths = |d: &Document| count_glyphs_and_paths(&export(d, &PdfOptions { tagged: false, ..Default::default() }).unwrap()).1;
    let empty = paths(&doc(Vec::new()));
    let flat = paths(&doc(vec![
        GroupChild { x: 10.0, y: 50.0, obj: line(280.0, 0.0) },
        GroupChild { x: 150.0, y: 0.0, obj: line(0.0, 100.0) },
        GroupChild { x: 20.0, y: 20.0, obj: line(0.0, 0.0) },
    ]));
    assert_eq!(flat, empty + 2, "the horizontal and the vertical line, not the one without length");
}

#[test]
fn field_results_are_extractable_text() {
    // Issue #97 (test from #112 by @LloydNicholson): a REF field's result, not the U+FFFC
    // placeholder, is what the text layer gets.
    let mut d = Document::new();
    let mut p = Paragraph::with_text("See  for details.", CharProps::default());
    p.insert_object(
        4,
        InlineObject::Field {
            instr: " REF _RefTarget \\h ".into(),
            result: "Section 3.01".into(),
            locked: false,
            dirty: false,
            code: false,
            form: None,
        },
        &CharProps::default(),
    )
    .unwrap();
    d.body = vec![para_block(p)];
    let text = extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat();
    assert!(!text.contains('\u{FFFC}'), "{text:?}");
    assert!(squash(&text).contains("See Section 3.01 for details."), "{text:?}");
}

#[test]
fn field_result_ligatures_extract_all_their_letters() {
    // A field result is shaped as one cluster; a ligature in it (Carlito, the Calibri substitute,
    // joins "ti") used to get only its first letter, shifting the rest: "Sectio  3.01". Bundled
    // Source Sans 3 joins "fi" and "ffi", so this doesn't depend on the installed fonts.
    let font = CharProps { font: Some("Source Sans 3".into()), ..Default::default() };
    let result = "the first office";
    let face = doc4me_fonts::FontDb::global().face("Source Sans 3", "Regular");
    assert!(doc4me_fonts::shape(&face, result, &[], |c| c).len() < result.chars().count(), "the result has ligatures");
    let mut d = Document::new();
    let mut p = Paragraph::with_text("See  here.", font.clone());
    p.insert_object(
        4,
        InlineObject::Field { instr: " REF _RefTarget \\h ".into(), result: result.into(), locked: false, dirty: false, code: false, form: None },
        &font,
    )
    .unwrap();
    d.body = vec![para_block(p)];
    let text = extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat();
    assert!(squash(&text).contains("See the first office here."), "{text:?}");
}

#[test]
fn synthetic_bold_text_is_extracted_once() {
    // JetBrains Mono ships without a bold face, so its bold is filled and stroked: the text
    // layer still holds each character once.
    let mut d = Document::new();
    let bold = CharProps { font: Some("JetBrains Mono".into()), bold: Some(true), ..Default::default() };
    d.body = vec![para_block(Paragraph::with_text("Mono bold", bold))];
    let text = squash(&extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat());
    assert!(text.contains("Mono bold"), "{text:?}");
}

#[test]
fn turned_cell_text_exports_as_text() {
    // Table Layout › Text Direction (#226): turned cell text is drawn in a turned frame and
    // stays real text in the PDF.
    for dir in [doc4me_doc::props::TextDirection::Down, doc4me_doc::props::TextDirection::Up] {
        let mut t = Table::new(1, 2, 300.0);
        t.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("Turned", CharProps::default()))];
        t.rows[0].cells[0].props.text_direction = dir;
        let mut d = Document::new();
        d.body = vec![Arc::new(Block::Table(t)), para_block(Paragraph::with_text("Below", CharProps::default()))];
        let text = squash(&extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat());
        assert!(text.contains("Turned") && text.contains("Below"), "{dir:?}: {text:?}");
    }
}

#[test]
fn inline_chart_is_a_figure_with_its_text_inside_it() {
    use doc4me_doc::graphic::{Graphic, GraphicItem, GraphicKind, TextAlign};
    use doc4me_doc::props::Rgb;
    let items = vec![GraphicItem::Text {
        rect: [0.0, 0.0, 216.0, 20.0],
        text: "Q1".into(),
        size: 10.0,
        color: Rgb::BLACK,
        bold: false,
        align: TextAlign::Center,
        font: None,
        angle: 0.0,
    }];
    let graphic = Graphic { kind: GraphicKind::Chart, items, ..Default::default() };
    let obj = InlineObject::Graphic { w: 216.0, h: 144.0, alt: "Sales by quarter".into(), float: Default::default(), graphic: Arc::new(graphic) };
    let mut d = Document::from_text("Chart");
    d.insert_object(&doc4me_doc::Pos::body(0, 0), obj, &Default::default()).unwrap();
    let raw = |tagged| String::from_utf8_lossy(&export(&d, &PdfOptions { tagged, compress: false, ..Default::default() }).unwrap()).into_owned();
    assert!(raw(true).contains("/Figure"), "tagged chart is a figure");
    assert!(!raw(false).contains("/Figure"));
}

#[test]
fn chart_without_alt_text_is_a_figure_called_chart() {
    use doc4me_doc::graphic::{Graphic, GraphicItem, GraphicKind, PathSeg};
    let segs = vec![PathSeg::Move(1.0, 1.0), PathSeg::Line(50.0, 50.0)];
    let items = vec![GraphicItem::Path { segs, fill: None, stroke: Some(doc4me_doc::props::Rgb::BLACK), stroke_width: 1.0 }];
    let graphic = Graphic { kind: GraphicKind::Chart, items, ..Default::default() };
    let obj = InlineObject::Graphic { w: 216.0, h: 144.0, alt: String::new(), float: Default::default(), graphic: Arc::new(graphic) };
    let mut d = Document::from_text("Chart");
    d.insert_object(&doc4me_doc::Pos::body(0, 0), obj, &Default::default()).unwrap();
    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { tagged: true, compress: false, ..Default::default() }).unwrap()).into_owned();
    assert!(raw.contains("/Alt(chart)"), "no chart alt text");
    assert!(!raw.contains("/Alt(picture)"));
}

/// A 25 mm square EMF with a red rectangle over its right half (device units 0.04 per 0.01 mm).
fn red_right_half_emf() -> Vec<u8> {
    fn rec(typ: u32, payload: &[u8]) -> Vec<u8> {
        let mut v = typ.to_le_bytes().to_vec();
        v.extend(((8 + payload.len()) as u32).to_le_bytes());
        v.extend(payload);
        v
    }
    let le32 = |vals: &[i32]| -> Vec<u8> { vals.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let mut h = vec![0u8; 88];
    h[0..4].copy_from_slice(&1u32.to_le_bytes());
    h[4..8].copy_from_slice(&88u32.to_le_bytes());
    h[8..24].copy_from_slice(&le32(&[0, 0, 100, 100]));
    h[24..40].copy_from_slice(&le32(&[0, 0, 2500, 2500]));
    h[40..44].copy_from_slice(&0x464D_4520u32.to_le_bytes());
    h[72..88].copy_from_slice(&le32(&[1000, 1000, 250, 250]));
    [h, rec(39, &le32(&[1, 0, 0x0000_00FF, 0])), rec(37, &le32(&[1])), rec(43, &le32(&[50, 0, 100, 100])), rec(14, &[0; 12])].concat()
}

#[test]
fn metafile_pictures_are_drawn_as_vector_paths() {
    let mut d = Document::new();
    let media = d.add_media(red_right_half_emf(), "emf");
    let mut p = Paragraph::with_text("Figure: ", CharProps::default());
    let n = p.len();
    p.insert_object(
        n,
        InlineObject::Image { media, w: 70.0, h: 70.0, alt: "red".into(), float: Default::default(), crop: [0.0; 4], ole: None, video: None },
        &CharProps::default(),
    )
    .unwrap();
    d.body = vec![para_block(p)];
    let bytes = export(&d, &PdfOptions { compress: false, tagged: false, ..Default::default() }).unwrap();
    let raw = String::from_utf8_lossy(&bytes);
    assert!(raw.contains("1 0 0 rg"), "the red rectangle is filled as a path");
    assert!(!raw.contains("0.8156"), "the grey placeholder box is not drawn");
}

/// An EMF file of the given records, with a 25 mm frame and 1000 device pixels across (0.04 per 0.01 mm).
pub(crate) fn emf_file(records: &[Vec<u8>]) -> Vec<u8> {
    let le32 = |vals: &[i32]| -> Vec<u8> { vals.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let body = records.concat();
    let mut h = vec![0u8; 88];
    h[0..4].copy_from_slice(&1u32.to_le_bytes());
    h[4..8].copy_from_slice(&88u32.to_le_bytes());
    h[8..24].copy_from_slice(&le32(&[0, 0, 100, 100]));
    h[24..40].copy_from_slice(&le32(&[0, 0, 2500, 2500]));
    h[40..44].copy_from_slice(&0x464D_4520u32.to_le_bytes());
    h[72..88].copy_from_slice(&le32(&[1000, 1000, 250, 250]));
    [h, body].concat()
}

/// One EMF record of the given type with little-endian i32 fields.
pub(crate) fn emf_rec(typ: u32, fields: &[i32]) -> Vec<u8> {
    let mut v = typ.to_le_bytes().to_vec();
    let payload: Vec<u8> = fields.iter().flat_map(|f| f.to_le_bytes()).collect();
    v.extend(((8 + payload.len()) as u32).to_le_bytes());
    v.extend(payload);
    v
}

#[test]
fn metafile_strokes_use_round_caps_and_joins() {
    // A 4-unit black pen (handle 1) outlines a rectangle, so the stroke is drawn with round caps and joins.
    let recs =
        [emf_rec(38, &[1, 0, 4, 0, 0]), emf_rec(37, &[1]), emf_rec(37, &[0x8000_0005u32 as i32]), emf_rec(43, &[0, 0, 50, 50]), emf_rec(14, &[0; 3])];
    let mut d = Document::new();
    let media = d.add_media(emf_file(&recs), "emf");
    let mut p = Paragraph::with_text("Figure: ", CharProps::default());
    let n = p.len();
    p.insert_object(
        n,
        InlineObject::Image { media, w: 70.0, h: 70.0, alt: String::new(), float: Default::default(), crop: [0.0; 4], ole: None, video: None },
        &CharProps::default(),
    )
    .unwrap();
    d.body = vec![para_block(p)];
    let bytes = export(&d, &PdfOptions { compress: false, tagged: false, ..Default::default() }).unwrap();
    let raw = String::from_utf8_lossy(&bytes);
    assert!(raw.contains("1 J"), "round line caps");
    assert!(raw.contains("1 j"), "round line joins");
}

#[test]
fn metafile_fill_items_carry_no_stroke_state() {
    // A stroked outline (NULL brush) followed by a filled rectangle (NULL pen): the fill must not inherit the stroke.
    let recs = [
        emf_rec(38, &[1, 0, 4, 0, 0]),
        emf_rec(37, &[1]),
        emf_rec(37, &[0x8000_0005u32 as i32]),
        emf_rec(43, &[0, 0, 50, 50]),
        emf_rec(39, &[2, 0, 0x0000_00FF, 0]),
        emf_rec(37, &[2]),
        emf_rec(37, &[0x8000_0008u32 as i32]),
        emf_rec(43, &[60, 0, 100, 50]),
        emf_rec(14, &[0; 3]),
    ];
    let mut d = Document::new();
    let media = d.add_media(emf_file(&recs), "emf");
    let mut p = Paragraph::with_text("Figure: ", CharProps::default());
    let n = p.len();
    p.insert_object(
        n,
        InlineObject::Image { media, w: 70.0, h: 70.0, alt: String::new(), float: Default::default(), crop: [0.0; 4], ole: None, video: None },
        &CharProps::default(),
    )
    .unwrap();
    d.body = vec![para_block(p)];
    let bytes = export(&d, &PdfOptions { compress: false, tagged: false, ..Default::default() }).unwrap();
    let raw = String::from_utf8_lossy(&bytes);
    let fill = raw.find("1 0 0 rg").expect("the red fill is drawn");
    let rest = &raw[fill..];
    let rest = &rest[..rest.find("endstream").unwrap_or(rest.len())];
    assert!(raw[..fill].contains("0 0 0 RG"), "the outline is stroked before the fill");
    assert!(!rest.contains(" RG") && !rest.contains("\nS\n"), "the fill item carries no stroke: {rest:?}");
}

#[test]
fn cosmetic_metafile_pens_are_thin_but_visible() {
    // MOVETO, LINETO with the default cosmetic (width 0) pen: drawn 0.25 pt wide, not 0.1 pt.
    let recs = [emf_rec(27, &[0, 50]), emf_rec(54, &[100, 50]), emf_rec(14, &[0; 3])];
    let mut d = Document::new();
    let media = d.add_media(emf_file(&recs), "emf");
    let mut p = Paragraph::with_text("Figure: ", CharProps::default());
    let n = p.len();
    p.insert_object(
        n,
        InlineObject::Image { media, w: 70.0, h: 70.0, alt: String::new(), float: Default::default(), crop: [0.0; 4], ole: None, video: None },
        &CharProps::default(),
    )
    .unwrap();
    d.body = vec![para_block(p)];
    let bytes = export(&d, &PdfOptions { compress: false, tagged: false, ..Default::default() }).unwrap();
    let raw = String::from_utf8_lossy(&bytes);
    assert!(raw.contains("0.25 w"), "the hairline is a quarter point wide");
}

/// #455: a link to a bookmark after a page break inside its paragraph goes to the page the
/// bookmark is on, not the paragraph's first page.
#[test]
fn bookmark_destination_is_the_page_of_its_start() {
    let mut d = Document::new();
    let mut p = Paragraph::with_text("Paragraph start\u{c}Bookmark target", CharProps::default());
    let at = "Paragraph start\u{c}".len();
    p.insert_object(at, InlineObject::BookmarkStart { name: "target".into() }, &CharProps::default()).unwrap();
    p.insert_object(0, InlineObject::BookmarkStart { name: "first".into() }, &CharProps::default()).unwrap();
    d.body = vec![para_block(p)];
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(lay.pages.len(), 2);
    let pages: Vec<usize> = (0..lay.pages.len()).collect();
    let outlined = HashSet::new();
    let ex = Exporter {
        doc: &d,
        lay: &lay,
        opts: &PdfOptions::default(),
        out_index: pages.iter().enumerate().map(|(o, p)| (*p, (o, Fit::of(&lay.pages[*p])))).collect(),
        fonts: HashMap::new(),
        outlined: &outlined,
        cmaps: HashMap::new(),
        images: HashMap::new(),
        vectors: HashMap::new(),
        tags: Vec::new(),
        tag_index: HashMap::new(),
        at: (0, 0),
        links: Vec::new(),
        last_link: None,
        turn: kurbo::Affine::IDENTITY,
        clips: Vec::new(),
        bookmarks: std::cell::OnceCell::new(),
    };
    let (page, x, y) = ex.bookmark("target").unwrap();
    assert_eq!(page, 1, "the bookmark is on the second page");
    assert!((x - 72.0).abs() < 1.0 && y < 150.0, "{x} {y}");
    assert_eq!(ex.bookmark("first").map(|b| b.0), Some(0));
}

/// Print Markup (#589): the comments and their replies print beside each page, which is scaled
/// down to keep its paper size; without it they stay out of the PDF.
#[test]
fn comments_print_in_balloons_beside_scaled_pages() {
    let mut d = Document::from_text("Intro line.\nThe quarterly figures look strong.\nClosing line.");
    let part = d.add_part(doc4me_doc::PartKind::Comment, vec![para_block(Paragraph::with_text("Check the totals", CharProps::default()))]);
    d.comments.insert(0, doc4me_doc::Comment { author: "Ada Reviewer".into(), part, ..Default::default() });
    let part = d.add_part(doc4me_doc::PartKind::Comment, vec![para_block(Paragraph::with_text("Totals checked", CharProps::default()))]);
    d.comments.insert(1, doc4me_doc::Comment { author: "Ben Editor".into(), part, parent: Some(0), ..Default::default() });
    d.insert_object(&doc4me_doc::Pos::body(1, 13), InlineObject::CommentEnd { id: 0 }, &CharProps::default()).unwrap();
    d.insert_object(&doc4me_doc::Pos::body(1, 4), InlineObject::CommentStart { id: 0 }, &CharProps::default()).unwrap();
    let size = |bytes: &[u8]| {
        let pdf = hayro_syntax::Pdf::new(bytes.to_vec()).expect("parse");
        pdf.pages().iter().map(|p| p.media_box()).map(|r| (r.width().round(), r.height().round())).collect::<Vec<_>>()
    };
    let plain = export(&d, &PdfOptions::default()).unwrap();
    let text = squash(&extract_text(&plain).concat());
    assert!(text.contains("quarterly figures") && !text.contains("Check the totals") && !text.contains("Ada Reviewer"), "{text}");
    let marked = export(&d, &PdfOptions { include_markup: true, comments: true, ..Default::default() }).unwrap();
    let text = squash(&extract_text(&marked).concat());
    for want in ["quarterly figures", "Ada Reviewer", "Check the totals", "Ben Editor", "Totals checked"] {
        assert!(text.contains(want), "{want} missing: {text}");
    }
    // Same paper: the page and its markup area are scaled to fit it.
    assert_eq!(size(&plain), size(&marked));
    assert_eq!(size(&marked), vec![(612.0, 792.0)]);
    // Tagged or not, with links and an outline, it still writes.
    let mut d2 = sample();
    let part = d2.add_part(doc4me_doc::PartKind::Comment, vec![para_block(Paragraph::with_text("On the heading", CharProps::default()))]);
    d2.comments.insert(0, doc4me_doc::Comment { author: "Ada".into(), part, ..Default::default() });
    d2.insert_object(&doc4me_doc::Pos::body(1, 3), InlineObject::CommentStart { id: 0 }, &CharProps::default()).unwrap();
    for tagged in [false, true] {
        let bytes = export(&d2, &PdfOptions { tagged, comments: true, ..Default::default() }).unwrap();
        assert!(squash(&extract_text(&bytes).concat()).contains("On the heading"));
    }
}

/// A long document whose every paragraph links to a bookmark (a linked table of contents, cross
/// references) exports in time proportional to its length: each link looked its bookmark up by
/// walking the whole document, so NIH's 67-page protocol template took 10.6 s (0.9 s now).
#[test]
fn internal_links_export_in_linear_time() {
    let doc = |n: usize| {
        let mut d = Document::new();
        d.body = (0..n)
            .map(|i| {
                // Eight links a paragraph, like a dense table of contents or cross-references.
                let mut p = doc4me_doc::Paragraph::new();
                for k in 0..8 {
                    let link = CharProps { link: Some(format!("#mark{}", (i * 7 + k) % n)), ..CharProps::default() };
                    p.insert_text(p.len(), &format!("see {k} "), &link).unwrap();
                }
                p.insert_object(0, InlineObject::BookmarkStart { name: format!("mark{i}") }, &CharProps::default()).unwrap();
                para_block(p)
            })
            .collect();
        d
    };
    let fastest = |d: &Document| {
        (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                let bytes = export(d, &PdfOptions::default()).unwrap();
                assert!(!bytes.is_empty());
                t.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min)
    };
    let (small, big) = (doc(100), doc(400));
    let _ = export(&small, &PdfOptions::default());
    let ratio = fastest(&big) / fastest(&small).max(1e-9);
    assert!(ratio < 9.0, "4x the paragraphs and links took {ratio:.1}x as long (quadratic would be ~16x)");
}

/// A PNG signature, an IHDR declaring `w`×`h` 8-bit RGBA and a short IDAT (all CRCs valid, so
/// the header parses), with no real pixel data.
fn ihdr_only_png(w: u32, h: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        let mut crc = 0xFFFF_FFFFu32;
        for b in &body {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &[0x78, 0x9c, 0, 0]);
    out
}

#[test]
fn image_budget_is_checked_from_the_header() {
    let data = Arc::new(png());
    // The decoded image and its RGBA conversion are charged: two buffers at peak.
    assert!(load_image_within(&data, Default::default(), 1024).is_some());
    assert!(load_image_within(&data, Default::default(), 1023).is_none());
    // A header (valid CRC) claiming 30000x30000 with no pixel data reads fine, then the budget refuses it.
    let hdr = ihdr_only_png(30_000, 30_000);
    let dims = image::ImageReader::new(std::io::Cursor::new(hdr.as_slice())).with_guessed_format().unwrap().into_dimensions().unwrap();
    assert_eq!(dims, (30_000, 30_000));
    assert!(load_image(&Arc::new(hdr), Default::default()).is_none());
}

/// WordCraft #3692: each glyph's text end is the first later cluster past its own, found in one
/// pass (a run of glyphs sharing a cluster was quadratic).
#[test]
fn cluster_ends_match_the_forward_search() {
    for clusters in [vec![], vec![0], vec![0, 0, 0, 3, 3, 7], vec![5, 3, 3, 0], vec![0, 4, 2, 4, 9, 1]] {
        let len = 12;
        let want: Vec<usize> =
            clusters.iter().enumerate().map(|(i, c)| clusters.iter().skip(i + 1).copied().find(|n| n > c).unwrap_or(len)).collect();
        assert_eq!(super::cluster_ends(&clusters, len), want, "{clusters:?}");
    }
    let many = vec![0usize; 200_000];
    assert!(super::cluster_ends(&many, 1).iter().all(|&e| e == 1));
}
/// #3674: shaping gives 32-bit glyph ids (a format-12 cmap can map a character to any of them),
/// but krilla takes 16-bit ones and panics on a larger id. That failed the export, and on wasm
/// (`panic = "abort"`) lost the tab. A glyph id above 65535 is now written as .notdef.
#[test]
fn glyph_id_above_u16_exports() {
    let mut d = Document::new();
    d.body = vec![para_block(Paragraph::with_text("Wide glyph", CharProps { font: Some("Source Sans 3".into()), ..Default::default() }))];
    let opts = PdfOptions { tagged: false, ..Default::default() };
    let mut lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let (want, _) = count_glyphs_and_paths(&export_layout(&d, &lay, &opts).unwrap());
    assert!(want > 0);
    let mut wide = 0;
    for item in lay.pages.iter_mut().flat_map(|p| p.items.iter_mut()) {
        if let Placed::Lines { para, .. } = item
            && let Some(g) = Arc::make_mut(para).glyphs.first_mut()
        {
            g.gid = 70_000;
            wide += 1;
        }
    }
    assert_eq!(wide, 1, "one glyph id is out of range");
    let bytes = export_layout(&d, &lay, &opts).expect("a glyph id above 65535 must not fail the export");
    let (glyphs, _) = count_glyphs_and_paths(&bytes);
    assert_eq!(glyphs, want, "every glyph is still drawn, the wide one as .notdef");
}

#[test]
fn only_web_and_mail_links_become_uri_actions() {
    // A script, file, data or UNC target exports as plain text, as in the other exporters (#3717).
    let links = [
        ("web", "https://example.com/ok"),
        ("mail", "mailto:a@example.com"),
        ("script", "javascript:alert(1)"),
        ("file", "file:///etc/passwd"),
        ("data", "data:text/html,x"),
        ("unc", r"\\host\share"),
    ];
    let mut p = Paragraph::with_text("Links:", CharProps::default());
    for (text, link) in links {
        let n = p.len();
        p.insert_text(n, &format!(" {text}"), &CharProps { link: Some(link.into()), ..Default::default() }).unwrap();
    }
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { compress: false, ..Default::default() }).unwrap()).into_owned();
    // `/URI (target)` per link (an action also says `/S /URI`).
    assert_eq!(raw.matches("/URI (").count() + raw.matches("/URI(").count(), 2);
    assert!(raw.contains("example.com/ok") && raw.contains("a@example.com"));
    for bad in ["javascript", "passwd", "text/html", "share"] {
        assert!(!raw.contains(bad), "{bad}");
    }
    let all = squash(&extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat());
    assert!(all.contains("Links: web mail script file data unc"), "{all:?}");
}

/// A floating text box showing story `part`, just below its anchor paragraph's first line.
fn floating_box(part: u32, wrap: doc4me_doc::para::Wrap) -> InlineObject {
    use doc4me_doc::para::{Anchor, Float, ShapeKind};
    InlineObject::Shape {
        kind: ShapeKind::TextBox,
        w: 90.0,
        h: 60.0,
        fill: None,
        stroke: None,
        stroke_width: 0.0,
        float: Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 10.0, y: 18.0, ..Default::default() },
        story: Some(part),
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    }
}

/// A paragraph of `text` anchoring `boxes` at its end.
fn anchoring(text: &str, boxes: Vec<InlineObject>) -> Arc<Block> {
    let mut p = Paragraph::with_text(text, CharProps::default());
    for b in boxes {
        p.insert_object(p.len(), b, &CharProps::default()).unwrap();
    }
    para_block(p)
}

/// A table of one row with these cells.
fn one_row<const N: usize>(cells: [Arc<Block>; N]) -> Arc<Block> {
    let mut t = Table::new(1, N, 400.0);
    for (cell, block) in t.rows[0].cells.iter_mut().zip(cells) {
        cell.blocks = vec![block];
    }
    Arc::new(Block::Table(t))
}

/// The tagged PDF's structure tree as `Table[TR[TD[P] TD[P]]] P`, checking each parent link.
fn structure(d: &Document) -> String {
    use hayro_syntax::Pdf;
    use hayro_syntax::object::{Dict, Name, Object};
    fn kids<'a>(dict: &Dict<'a>) -> Vec<Dict<'a>> {
        let all = match dict.get::<Object>(b"K") {
            Some(Object::Array(a)) => a.iter::<Dict>().collect(),
            Some(Object::Dict(one)) => vec![one],
            _ => Vec::new(),
        };
        all.into_iter().filter(|k| k.contains_key(b"S")).collect()
    }
    fn role(dict: &Dict) -> String {
        dict.get::<Name>(b"S").unwrap().as_str().to_owned()
    }
    fn list(parent: &Dict) -> String {
        let one = |k: &Dict| {
            assert_eq!(k.get_ref(b"P").map(Into::into), parent.obj_id(), "parent of {}", role(k));
            let inside = list(k);
            if inside.is_empty() { role(k) } else { format!("{}[{inside}]", role(k)) }
        };
        kids(parent).iter().map(one).collect::<Vec<_>>().join(" ")
    }
    let pdf = Pdf::new(export(d, &PdfOptions { tagged: true, ..Default::default() }).unwrap()).unwrap();
    let mut top = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap().get::<Dict>(b"StructTreeRoot").unwrap();
    if let [only] = &kids(&top)[..]
        && role(only) == "Document"
    {
        top = only.clone();
    }
    list(&top)
}

fn box_part(d: &mut Document, blocks: Vec<Arc<Block>>) -> u32 {
    d.add_part(doc4me_doc::PartKind::TextBox, blocks)
}

/// #11448: the section of a text box anchored in a table cell is in that cell, read before the
/// later cells.
#[test]
fn a_text_box_anchored_in_a_table_cell_is_a_section_of_that_cell() {
    use doc4me_doc::para::Wrap;
    for (wrap, cell) in [(Wrap::InFrontOfText, "P Sect[P]"), (Wrap::BehindText, "Sect[P] P")] {
        let mut d = Document::new();
        let part = box_part(&mut d, vec![anchoring("Inside", vec![])]);
        d.body = vec![one_row([anchoring("A", vec![floating_box(part, wrap)]), anchoring("B", vec![])])];
        assert_eq!(structure(&d), format!("Table[TR[TD[{cell}] TD[P]]]"));
    }
    // Also in a cell that holds nothing else.
    let mut d = Document::new();
    let part = box_part(&mut d, vec![anchoring("Inside", vec![])]);
    d.body = vec![one_row([anchoring("", vec![floating_box(part, Wrap::InFrontOfText)]), anchoring("B", vec![])])];
    assert_eq!(structure(&d), "Table[TR[TD[Sect[P]] TD[P]]]");
    // A box anchored straight in that box's text goes with it.
    let mut d = Document::new();
    let inner = box_part(&mut d, vec![anchoring("Inner", vec![])]);
    let outer = box_part(&mut d, vec![anchoring("Outer", vec![floating_box(inner, Wrap::InFrontOfText)])]);
    d.body = vec![one_row([anchoring("A", vec![floating_box(outer, Wrap::InFrontOfText)]), anchoring("B", vec![])])];
    assert_eq!(structure(&d), "Table[TR[TD[P Sect[P] Sect[P]] TD[P]]]");
    // A note's table stands at the root as the body's does.
    let mut d = Document::from_text("Body");
    let part = box_part(&mut d, vec![anchoring("Inside", vec![])]);
    let table = one_row([anchoring("A", vec![floating_box(part, Wrap::InFrontOfText)]), anchoring("B", vec![])]);
    let id = d.add_part(doc4me_doc::PartKind::Footnote, vec![table]);
    let mark = InlineObject::NoteRef { kind: doc4me_doc::para::NoteKind::Footnote, id, custom: String::new() };
    d.insert_object(&doc4me_doc::Pos::body(0, 4), mark, &CharProps::default()).unwrap();
    let tree = structure(&d);
    assert!(tree.ends_with("Table[TR[TD[P Sect[P]] TD[P]]]"), "{tree}");
}

/// Where no one cell can be told from the story alone, the section stays at the root: a box in a
/// table inside a text box (no second table there), linked boxes, one story shown twice.
#[test]
fn some_text_boxes_in_table_cells_keep_their_section_at_the_root() {
    use doc4me_doc::para::Wrap;
    let boxed = |part| floating_box(part, Wrap::InFrontOfText);
    let mut d = Document::new();
    let inner = box_part(&mut d, vec![anchoring("Inner", vec![])]);
    let outer = box_part(&mut d, vec![one_row([anchoring("A", vec![]), anchoring("B", vec![boxed(inner)])])]);
    d.body = vec![anchoring("Body", vec![boxed(outer)])];
    assert_eq!(structure(&d), "P Sect[Table[TR[TD[P] TD[P]]]] Sect[P]");

    let mut d = Document::new();
    let head = box_part(&mut d, vec![anchoring(&"word ".repeat(40), vec![])]);
    let next = box_part(&mut d, Vec::new());
    d.parts.get_mut(&head).unwrap().body.next = Some(next);
    d.body = vec![one_row([anchoring("A", vec![boxed(head)]), anchoring("B", vec![boxed(next)])])];
    assert_eq!(structure(&d), "Table[TR[TD[P] TD[P]]] Sect[P]");

    let mut d = Document::new();
    let part = box_part(&mut d, vec![anchoring("Inside", vec![])]);
    d.body = vec![one_row([anchoring("A", vec![boxed(part)]), anchoring("B", vec![boxed(part)])])];
    let tree = structure(&d);
    assert!(tree.starts_with("Table[TR[TD[P] TD[P]]] Sect["), "{tree}");
}

#[test]
fn a_watermark_fills_its_box() {
    // Word stretches the watermark's text over its shape (`fitshape`): one em down the box's
    // height, the advance across its width, the box centred on the margins. Doc4Me made the
    // text 70 % of the page diagonal, whatever the box.
    let mut d = Document::new();
    d.body = vec![para_block(Paragraph::with_text("Body", CharProps::default()))];
    d.settings.watermark = Some(Watermark { text: "COPY".into(), diagonal: false, size: Some([300.0, 80.0]), ..Default::default() });
    let frames = glyph_frames(&export(&d, &PdfOptions::default()).unwrap());
    // (Glyph space is a thousandth of the size.)
    let wm: Vec<&(f64, f64, f64)> = frames.iter().filter(|f| (f.2 * 1000.0 - 80.0).abs() < 0.01).collect();
    assert_eq!(wm.len(), 4, "four letters one box high: {frames:?}");
    let s = &d.last_section;
    let centre = f64::from(s.margin_left + (s.page_w - s.margin_left - s.margin_right) / 2.0);
    assert!((wm[0].0 - (centre - 150.0)).abs() < 0.05, "the text starts at the box's left edge: {wm:?}");
    // Stretched across (the box is wider than the text at 80 pt), the same for every letter.
    assert!(wm.iter().all(|f| f.1 > f.2 * 1.01 && (f.1 - wm[0].1).abs() < 1e-6), "{wm:?}");
}

/// Each glyph drawn as text: its origin and its horizontal and vertical scale, in page space.
fn glyph_frames(bytes: &[u8]) -> Vec<(f64, f64, f64)> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    struct Frames(Vec<(f64, f64, f64)>);
    impl Device<'_> for Frames {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, _: &Glyph<'_>, transform: kurbo::Affine, glyph: kurbo::Affine, _: &Paint<'_>, _: &GlyphDrawMode) {
            let [a, b, c, d, e, _] = (transform * glyph).as_coeffs();
            self.0.push((e, a.hypot(b), c.hypot(d)));
        }
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut f = Frames(Vec::new());
    for page in pdf.pages().iter() {
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut f);
    }
    f.0
}

#[test]
fn a_page_picture_goes_behind_every_page_and_changes_with_its_corrections() {
    let mut d = sample();
    let plain = export(&d, &PdfOptions::default()).unwrap();
    let media = d.add_media(png(), "png");
    d.settings.page_picture = Some(doc4me_doc::PagePicture { media, fill_type: "frame".into(), title: String::new() });
    let stretched = export(&d, &PdfOptions::default()).unwrap();
    assert!(stretched.len() > plain.len());
    d.settings.page_picture.as_mut().unwrap().fill_type = "tile".into();
    assert!(export(&d, &PdfOptions::default()).unwrap() != stretched, "tiled is drawn differently");
    // A key without a picture is left out.
    d.settings.page_picture.as_mut().unwrap().media = "gone".into();
    // (A few bytes of the compressed file change between two exports.)
    assert!(export(&d, &PdfOptions::default()).unwrap().len().abs_diff(plain.len()) < 64, "no picture is held");
}

/// Where each picture lands: its corners' bounding box in page space, from the bottom left.
fn picture_boxes(bytes: &[u8]) -> Vec<kurbo::Rect> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    struct Boxes(Vec<kurbo::Rect>);
    impl Device<'_> for Boxes {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, _: &Glyph<'_>, _: kurbo::Affine, _: kurbo::Affine, _: &Paint<'_>, _: &GlyphDrawMode) {}
        fn draw_image(&mut self, image: Image<'_, '_>, transform: kurbo::Affine) {
            let size = kurbo::Rect::new(0.0, 0.0, f64::from(image.width()), f64::from(image.height()));
            self.0.push(transform.transform_rect_bbox(size));
        }
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = hayro_syntax::Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut f = Boxes(Vec::new());
    for page in pdf.pages().iter() {
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut f);
    }
    f.0
}

#[test]
fn a_centred_page_picture_is_drawn_once_at_its_own_size() {
    // An ODT page background that doesn't repeat. It was stretched over the whole page.
    let mut d = Document::from_text("Text");
    let media = d.add_media(png(), "png");
    d.settings.page_picture = Some(doc4me_doc::PagePicture { media, fill_type: "center".into(), title: String::new() });
    let boxes = picture_boxes(&export(&d, &PdfOptions::default()).unwrap());
    let (w, h) = (f64::from(d.last_section.page_w), f64::from(d.last_section.page_h));
    // 16 × 8 pixels at 96 dpi: 12 × 6 points.
    let want = kurbo::Rect::new(w / 2.0 - 6.0, h / 2.0 - 3.0, w / 2.0 + 6.0, h / 2.0 + 3.0);
    assert_eq!(boxes.len(), 1, "{boxes:?}");
    let b = boxes[0];
    assert!([b.x0 - want.x0, b.y0 - want.y0, b.x1 - want.x1, b.y1 - want.y1].iter().all(|d| d.abs() < 0.01), "{b:?} is not {want:?}");
    // One far bigger than the page keeps its shape.
    assert_eq!(crate::centred_size(400, 200, 612.0, 792.0), (300.0, 150.0));
    let (w, h) = crate::centred_size(40_000, 1_000, 100.0, 100.0);
    assert!((w - 400.0).abs() < 0.01 && (h - 10.0).abs() < 0.01, "{w} × {h}");
    assert_eq!(crate::centred_size(0, 5, 100.0, 100.0), (0.0, 0.0));
}

// The title in the viewer's title bar: ported from WordCraft (MIT OR Apache-2.0).

/// What a reader sees of the catalog's `/ViewerPreferences`, the Info title and the page count.
struct ViewerView {
    display_doc_title: Option<bool>,
    title: Option<String>,
    pages: usize,
}

fn viewer_view(bytes: &[u8]) -> ViewerView {
    use hayro_syntax::object::Dict;
    let pdf = hayro_syntax::Pdf::new(bytes.to_vec()).expect("the export parses");
    let catalog = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id()).expect("catalog");
    let display_doc_title = catalog.get::<Dict<'_>>(b"ViewerPreferences").and_then(|vp| vp.get::<bool>(b"DisplayDocTitle"));
    let title = pdf.metadata().title.as_ref().map(|t| String::from_utf8_lossy(t).into_owned());
    ViewerView { display_doc_title, title, pages: pdf.pages().len() }
}

#[test]
fn titled_pdf_asks_viewers_to_show_the_title() {
    for compress in [false, true] {
        for (doc_title, opt_title) in [("Annual report", None), ("", Some("Title from options")), ("Doc title", Some("Override"))] {
            let mut d = Document::from_text("Body text");
            d.core.title = doc_title.into();
            let opts = PdfOptions { title: opt_title.map(str::to_owned), compress, tagged: true, ..Default::default() };
            let bytes = export(&d, &opts).unwrap();
            let label = format!("compress={compress} title={doc_title:?} override={opt_title:?}");

            let view = viewer_view(&bytes);
            assert_eq!(view.display_doc_title, Some(true), "{label}");
            assert!(view.title.is_some_and(|t| !t.is_empty()), "{label}: the Info title is kept");
            assert_eq!(view.pages, 1, "{label}");
        }
    }
}

#[test]
fn untitled_pdf_leaves_the_viewer_preferences_out() {
    for compress in [false, true] {
        for (doc_title, opt_title) in [("", None), ("  \t", None), ("Doc title", Some("  ")), ("Doc title", Some(""))] {
            let mut d = Document::from_text("Body text");
            d.core.title = doc_title.into();
            let opts = PdfOptions { title: opt_title.map(str::to_owned), compress, ..Default::default() };
            let bytes = export(&d, &opts).unwrap();
            let view = viewer_view(&bytes);
            assert_eq!(view.display_doc_title, None, "compress={compress} {doc_title:?} {opt_title:?}");
            assert_eq!(view.title, None);
            assert!(!String::from_utf8_lossy(&bytes).contains("DisplayDocTitle"));
        }
    }
}

/// A cross-reference (`REF … \h`) is a link to its bookmark in the PDF; one in a link keeps that.
#[test]
fn ref_fields_export_cached_links() {
    use hayro_syntax::object::{Array, Dict};

    for (instr, outer, code, expected) in [
        (r"REF target \w \h \* MERGEFORMAT", None, false, Some(1)),
        (r#"ref "target"\H"#, None, false, Some(1)),
        (r"REF target", None, false, None),
        (r"REF target \hello", None, false, None),
        (r#"REF target \d "\h""#, None, false, None),
        (r"REF absent \h", None, false, None),
        (r"REF target \h", None, true, None),
        (r"REF target \h", Some("#outer"), false, Some(2)),
    ] {
        let mut d = Document::new();
        let mut p = Paragraph::new();
        p.insert_object(
            0,
            InlineObject::Field { instr: instr.into(), result: "Cached label".into(), locked: true, dirty: false, code, form: None },
            &CharProps { link: outer.map(str::to_owned), ..Default::default() },
        )
        .unwrap();
        d.body = vec![para_block(p)];
        for name in ["target", "outer"] {
            let mut p = Paragraph::with_text("Current target", CharProps::default());
            p.props.page_break_before = Some(true);
            p.insert_object(0, InlineObject::BookmarkStart { name: name.into() }, &CharProps::default()).unwrap();
            d.body.push(para_block(p));
        }
        let before = d.body.clone();
        let bytes = export(&d, &PdfOptions::default()).unwrap();
        assert_eq!(d.body, before, "export must not refresh cached fields");
        if !code {
            assert_eq!(squash(&extract_text(&bytes)[0]), "Cached label");
        }
        let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
        let targets: Vec<_> = pdf.pages()[0]
            .raw()
            .get::<Array>(b"Annots")
            .into_iter()
            .flat_map(|a| a.iter::<Dict>().collect::<Vec<_>>())
            .map(|a| a.get::<Array>(b"Dest").unwrap().iter::<Dict>().next().unwrap().obj_id())
            .collect();
        let expected: Vec<_> = expected.map(|i| pdf.pages()[i].raw().obj_id()).into_iter().collect();
        assert_eq!(targets, expected, "{instr}, enclosing={outer:?}, code={code}");
    }
}
