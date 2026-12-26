//! PDF behaviour shared with WordCraft: what a reader copies, the structure tree, links and borders.
use std::sync::Arc;

use doc4me_doc::para::InlineObject;

use doc4me_doc::props::NumRef;

use doc4me_doc::{Block, CharProps, Document, ListKind, Paragraph, Table, para_block};

use doc4me_layout::display::{DeleteMark, MarkupOptions};

use crate::*;

use doc4me_layout::LayoutOptions;

use doc4me_layout::display::DisplayOptions;

/// Verify preset lines and connectors emit the requested PDF line-cap operator.
#[test]
fn shape_line_caps_reach_pdf_content() {
    use doc4me_doc::{
        connector::{LineCap as ShapeCap, ShapeExtra},
        para::{Anchor, Float, ShapeKind, Wrap},
    };
    for kind in [ShapeKind::Line, ShapeKind::StraightConnector] {
        for (cap, operator) in [(ShapeCap::Flat, None), (ShapeCap::Round, Some("1 J")), (ShapeCap::Square, Some("2 J"))] {
            let shape = InlineObject::Shape {
                kind,
                w: 40.0,
                h: 0.0,
                fill: None,
                stroke: Some(doc4me_doc::props::Rgb::BLACK),
                stroke_width: 10.0,
                float: Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 100.0, y: 100.0, ..Default::default() },
                story: None,
                freeform: None,
                effects: Default::default(),
                extra: ShapeExtra { cap, ..Default::default() },
            };
            let mut p = Paragraph::new();
            p.insert_object(0, shape, &Default::default()).unwrap();
            let mut d = Document::new();
            d.body = vec![para_block(p)];
            let bytes = export(&d, &PdfOptions { compress: false, ..Default::default() }).unwrap();
            let raw = String::from_utf8_lossy(&bytes);
            // Content operators can share a line: PDF separates them by whitespace.
            let tokens: Vec<_> = raw.split_ascii_whitespace().collect();
            let has_operator = |op: &str| {
                let expected: Vec<_> = op.split_ascii_whitespace().collect();
                tokens.windows(2).any(|pair| pair == expected.as_slice())
            };
            if let Some(op) = operator {
                assert!(has_operator(op), "{kind:?} {cap:?}: missing PDF cap operator {op}");
            } else {
                assert!(!has_operator("1 J") && !has_operator("2 J"), "flat cap must remain butt");
            }
        }
    }
}

/// Extraction mode for reading text back from exported PDF pages in tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextExtractionMode {
    /// Full extraction respecting `/ActualText` marked-content sequences.
    Full,
    /// Raw ToUnicode CMap extraction ignoring `/ActualText` replacements.
    RawToUnicode,
    /// Glyphs inside an artifact marked-content sequence.
    Artifacts,
    /// Glyphs inside a marked-content sequence associated with the structure tree.
    Tagged,
}

/// Text of every page through hayro's interpreter (glyph → Unicode via ToUnicode / ActualText).
fn extract_text(bytes: &[u8]) -> Vec<String> {
    extract_text_mode(bytes, TextExtractionMode::Full)
}

/// Raw ToUnicode text of every page through hayro's interpreter, ignoring `/ActualText` spans.
fn extract_raw_tounicode_text(bytes: &[u8]) -> Vec<String> {
    extract_text_mode(bytes, TextExtractionMode::RawToUnicode)
}

/// Extracts text from PDF bytes under the given extraction mode.
fn extract_text_mode(bytes: &[u8], mode: TextExtractionMode) -> Vec<String> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    struct MarkedText {
        actual: Option<String>,
        artifact: bool,
        tagged: bool,
    }

    struct Ex {
        text: String,
        actual: Vec<Option<String>>,
        begun: usize,
        open: Vec<MarkedText>,
        mode: TextExtractionMode,
    }
    impl Device<'_> for Ex {
        /// Ignores soft mask state changes during text extraction.
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        /// Ignores blend mode updates during text extraction.
        fn set_blend_mode(&mut self, _: BlendMode) {}
        /// Ignores vector path drawing during text extraction.
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        /// Ignores clip path additions during text extraction.
        fn push_clip_path(&mut self, _: &ClipPath) {}
        /// Ignores transparency group entry during text extraction.
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        /// Tracks opening of marked-content sequences for `/ActualText` resolution in full extraction mode.
        fn begin_marked_content(&mut self, tag: &[u8], mcid: Option<i32>) {
            self.open.push(MarkedText {
                actual: self.actual.get(self.begun).cloned().flatten(),
                artifact: tag == b"Artifact",
                tagged: mcid.is_some(),
            });
            self.begun += 1;
        }
        /// Closes marked-content sequences when exiting `/ActualText` scope.
        fn end_marked_content(&mut self) {
            self.open.pop();
        }
        /// Consumes `/ActualText` if an active span is open, or appends the glyph's Unicode mapping.
        fn draw_glyph(&mut self, g: &Glyph<'_>, _: kurbo::Affine, _: kurbo::Affine, _: &Paint<'_>, mode: &GlyphDrawMode) {
            if matches!(mode, GlyphDrawMode::Stroke(_)) {
                return;
            }
            let artifact = self.open.iter().any(|item| item.artifact);
            if (self.mode == TextExtractionMode::Artifacts && !artifact)
                || (self.mode == TextExtractionMode::Tagged && (artifact || !self.open.iter().any(|item| item.tagged)))
            {
                return;
            }
            if let Some(slot) = self.open.iter_mut().find_map(|item| item.actual.as_mut()) {
                if !slot.is_empty() {
                    self.text.push_str(&std::mem::take(slot));
                }
                return;
            }
            match g.as_unicode() {
                Some(hayro_cmap::BfString::Char(c)) => self.text.push(c),
                Some(hayro_cmap::BfString::String(s)) => self.text.push_str(&s),
                None => {
                    if self.mode != TextExtractionMode::RawToUnicode {
                        self.text.push('\u{FFFD}');
                    }
                }
            }
        }
        /// Ignores embedded image rendering during text extraction.
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        /// Ignores clip path popping during text extraction.
        fn pop_clip_path(&mut self) {}
        /// Ignores transparency group exit during text extraction.
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    pdf.pages()
        .iter()
        .map(|page| {
            let mut ctx =
                Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
            let actual = if mode == TextExtractionMode::RawToUnicode { Vec::new() } else { actual_texts(page) };
            let mut ex = Ex { text: String::new(), actual, begun: 0, open: Vec::new(), mode };
            interpret_page(page, &mut ctx, &mut ex);
            ex.text
        })
        .collect()
}

/// Extract text runs with their RGB fill colour from `bytes`.
fn extract_colored_text(bytes: &[u8]) -> Vec<(String, [u8; 3])> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    /// A testing device that records extracted text runs along with their RGB fill colour.
    struct Ex(Vec<(String, [u8; 3])>);
    impl Device<'_> for Ex {
        /// Ignore soft masks during text extraction.
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        /// Ignore blend modes during text extraction.
        fn set_blend_mode(&mut self, _: BlendMode) {}
        /// Ignore paths during text extraction.
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        /// Ignore clip paths during text extraction.
        fn push_clip_path(&mut self, _: &ClipPath) {}
        /// Ignore transparency groups during text extraction.
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        /// Records glyph text with its non-stroking RGB color, merging adjacent glyphs of identical color.
        fn draw_glyph(&mut self, g: &Glyph<'_>, _: kurbo::Affine, _: kurbo::Affine, paint: &Paint<'_>, mode: &GlyphDrawMode) {
            if matches!(mode, GlyphDrawMode::Stroke(_)) {
                return;
            }
            let Paint::Color(color) = paint else { return };
            let rgba = color.to_rgba().to_rgba8();
            let rgb = [rgba[0], rgba[1], rgba[2]];
            let ch = match g.as_unicode() {
                Some(hayro_cmap::BfString::Char(c)) => c.to_string(),
                Some(hayro_cmap::BfString::String(s)) => s.to_string(),
                None => "\u{FFFD}".to_string(),
            };
            if let Some((last_text, last_rgb)) = self.0.last_mut()
                && *last_rgb == rgb
            {
                last_text.push_str(&ch);
                return;
            }
            self.0.push((ch, rgb));
        }
        /// Ignore images during text extraction.
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        /// Ignore clip path pop during text extraction.
        fn pop_clip_path(&mut self) {}
        /// Ignore transparency group pop during text extraction.
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut ex = Ex(Vec::new());
    for page in pdf.pages().iter() {
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut ex);
    }
    ex.0
}

/// Collapses repeated whitespace runs into single space characters for string assertions.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// the Track Changes Options colours (blue insertions, red deletions) reach the PDF instead
/// of every revision taking its author's colour.
#[test]
fn markup_takes_the_track_changes_option_colours() {
    use doc4me_doc::props::Rgb;
    use doc4me_doc::{Revision, RevisionKind};
    let mut d = Document::new();
    d.revisions.push(Revision { kind: RevisionKind::Delete, author: "Ada".into(), date: String::new(), move_name: None, date_utc: String::new() });
    d.revisions.push(Revision { kind: RevisionKind::Insert, author: "Ada".into(), date: String::new(), move_name: None, date_utc: String::new() });
    let mut p = Paragraph::with_text("Keep ", CharProps::default());
    let n = p.len();
    p.insert_text(n, "Kansas ", &CharProps { del: Some(0), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, "Missouri", &CharProps { ins: Some(1), ..Default::default() }).unwrap();
    d.body = vec![para_block(p)];

    // By author: both revisions take Ada's colour (#B01E8F = [176, 30, 143]), no pure blue or red.
    let by_author_bytes = export(&d, &PdfOptions { include_markup: true, compress: false, ..Default::default() }).unwrap();
    let by_author_runs = extract_colored_text(&by_author_bytes);
    let kansas_author = by_author_runs.iter().find(|(s, _)| s.contains("Kansas")).map(|(_, c)| *c).expect("Kansas present");
    let missouri_author = by_author_runs.iter().find(|(s, _)| s.contains("Missouri")).map(|(_, c)| *c).expect("Missouri present");
    assert_eq!(kansas_author, missouri_author, "by-author colours must match for the same author");
    assert_ne!(kansas_author, [255, 0, 0], "by-author is not red");
    assert_ne!(missouri_author, [0, 0, 255], "by-author is not blue");

    // With explicit Track Changes colours: insertions are blue, deletions are red.
    let blue = Rgb(0, 0, 255);
    let red = Rgb(255, 0, 0);
    let coloured_opts = PdfOptions {
        include_markup: true,
        compress: false,
        revisions: MarkupOptions { insert_color: Some(blue), delete_color: Some(red), ..Default::default() },
        ..Default::default()
    };
    let coloured_bytes = export(&d, &coloured_opts).unwrap();
    let coloured_runs = extract_colored_text(&coloured_bytes);
    let kansas_color = coloured_runs.iter().find(|(s, _)| s.contains("Kansas")).map(|(_, c)| *c).expect("Kansas present");
    let missouri_color = coloured_runs.iter().find(|(s, _)| s.contains("Missouri")).map(|(_, c)| *c).expect("Missouri present");
    assert_eq!(kansas_color, [255, 0, 0], "deleted Kansas must be red");
    assert_eq!(missouri_color, [0, 0, 255], "inserted Missouri must be blue");

    // Also assert the PDF content stream has the corresponding color operators preceding each run.
    let raw = String::from_utf8_lossy(&coloured_bytes);
    let tokens: Vec<_> = raw.split_ascii_whitespace().collect();
    let has = |op: &str| {
        let want: Vec<_> = op.split_ascii_whitespace().collect();
        tokens.windows(want.len()).any(|w| w == want.as_slice())
    };
    assert!(has("1 0 0 rg"), "raw PDF stream contains red non-stroking operator");
    assert!(has("0 0 1 rg"), "raw PDF stream contains blue non-stroking operator");
}

/// deletions marked Hidden in Track Changes Options take no space and are omitted from
/// the exported PDF with markup.
#[test]
fn hidden_deletions_stay_out_of_markup_pdf() {
    use doc4me_doc::{Revision, RevisionKind};
    let mut d = Document::new();
    d.revisions.push(Revision { kind: RevisionKind::Delete, author: "Ada".into(), date: String::new(), move_name: None, date_utc: String::new() });
    d.revisions.push(Revision { kind: RevisionKind::Insert, author: "Ada".into(), date: String::new(), move_name: None, date_utc: String::new() });
    let mut p = Paragraph::with_text("Keep ", CharProps::default());
    let n = p.len();
    p.insert_text(n, "Kansas ", &CharProps { del: Some(0), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, "Missouri", &CharProps { ins: Some(1), ..Default::default() }).unwrap();
    d.body = vec![para_block(p)];

    // Strikethrough: deleted Kansas is included in markup PDF.
    let strike_opts = PdfOptions {
        include_markup: true,
        revisions: MarkupOptions { delete_mark: DeleteMark::Strikethrough, ..Default::default() },
        ..Default::default()
    };
    let strike_text = squash(&extract_text(&export(&d, &strike_opts).unwrap()).concat());
    assert_eq!(strike_text, "Keep Kansas Missouri");

    // Hidden: deleted Kansas is omitted from markup PDF.
    let hidden_opts =
        PdfOptions { include_markup: true, revisions: MarkupOptions { delete_mark: DeleteMark::Hidden, ..Default::default() }, ..Default::default() };
    let hidden_text = squash(&extract_text(&export(&d, &hidden_opts).unwrap()).concat());
    assert_eq!(hidden_text, "Keep Missouri");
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

/// The straight stroked segments drawn, over every page, in page space: `((x0, y0), (x1, y1), width)`.
fn stroked_segments(bytes: &[u8]) -> Vec<(kurbo::Point, kurbo::Point, f64)> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    struct Strokes(Vec<(kurbo::Point, kurbo::Point, f64)>);
    impl Device<'_> for Strokes {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, path: &kurbo::BezPath, transform: kurbo::Affine, _: &Paint<'_>, mode: &PathDrawMode) {
            use kurbo::PathEl;
            let PathDrawMode::Stroke(props) = mode else { return };
            if let [PathEl::MoveTo(a), PathEl::LineTo(b)] = path.elements() {
                let width = f64::from(props.line_width) * transform.determinant().abs().sqrt();
                self.0.push((transform * *a, transform * *b, width));
            }
        }
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, _: &Glyph<'_>, _: kurbo::Affine, _: kurbo::Affine, _: &Paint<'_>, _: &GlyphDrawMode) {}
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut strokes = Strokes(Vec::new());
    for page in pdf.pages().iter() {
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut strokes);
    }
    strokes.0
}

/// a triple border is three lines in the PDF (it was drawn as a double one).
#[test]
fn triple_borders_export_three_lines() {
    use doc4me_doc::props::{Border, BorderStyle, Borders};
    let pdf = |style: BorderStyle| {
        let mut p = Paragraph::with_text("Ruled", CharProps::default());
        p.props.borders = Some(Borders { bottom: Some(Border { style, width: 0.75, color: None, space: 1.0 }), ..Default::default() });
        let mut d = Document::new();
        d.body = vec![para_block(p)];
        export(&d, &PdfOptions { tagged: false, ..Default::default() }).unwrap()
    };
    let paths = |style: BorderStyle| count_glyphs_and_paths(&pdf(style)).1;
    let single = paths(BorderStyle::Single);
    assert_eq!(paths(BorderStyle::Double), single + 1);
    assert_eq!(paths(BorderStyle::Triple), single + 2);

    // The three lines run along the border, side by side: one on the single line's centre and one
    // either side of it, each 3 stroke widths away (1.8 x the line width apart, drawn 0.6 x wide).
    let flat = |style: BorderStyle| -> Vec<(kurbo::Point, kurbo::Point, f64)> {
        stroked_segments(&pdf(style)).into_iter().filter(|(a, b, _)| (a.y - b.y).abs() < 1e-3 && (a.x - b.x).abs() > 1.0).collect()
    };
    let centre = match flat(BorderStyle::Single).as_slice() {
        [(a, _, _)] => a.y,
        other => panic!("one single border line, got {other:?}"),
    };
    let mut triple = flat(BorderStyle::Triple);
    assert_eq!(triple.len(), 3, "three horizontal strokes: {triple:?}");
    triple.sort_by(|l, r| l.0.y.total_cmp(&r.0.y));
    let (x0, x1) = (triple[0].0.x, triple[0].1.x);
    for (a, b, _) in &triple {
        assert!((a.x - x0).abs() < 1e-3 && (b.x - x1).abs() < 1e-3, "the lines span the same run: {triple:?}");
    }
    let width = triple[0].2;
    assert!(width > 0.0 && triple.iter().all(|t| (t.2 - width).abs() < 1e-3), "equally thin lines: {triple:?}");
    let ys: Vec<f64> = triple.iter().map(|t| t.0.y).collect();
    assert!((ys[1] - centre).abs() < 1e-2, "the middle line sits on the border's centre: {ys:?} vs {centre}");
    for gap in [ys[1] - ys[0], ys[2] - ys[1]] {
        assert!((gap - 3.0 * width).abs() < 1e-2, "the lines are 3 stroke widths apart across the border: {ys:?}, width {width}");
    }
}

#[test]
fn margin_line_numbers_are_drawn_without_entering_the_tag_tree() {
    use doc4me_doc::section::LineNumbering;
    use hayro_syntax::object::{Array, Dict, Name};

    fn paragraph_count(dict: &Dict<'_>) -> usize {
        let is_paragraph = usize::from(dict.get::<Name<'_>>(b"S").is_some_and(|name| name.as_str() == "P"));
        let children = if let Some(kids) = dict.get::<Array<'_>>(b"K") {
            kids.iter::<Dict<'_>>().map(|kid| paragraph_count(&kid)).sum()
        } else {
            dict.get::<Dict<'_>>(b"K").map_or(0, |kid| paragraph_count(&kid))
        };
        is_paragraph + children
    }

    let mut doc = Document::from_text("Opening paragraph\nFollowing paragraph");
    doc.last_section.line_numbers = Some(LineNumbering { start: 71, ..Default::default() });
    let bytes = export(&doc, &PdfOptions { tagged: true, compress: false, ..Default::default() }).unwrap();
    let artifacts = extract_text_mode(&bytes, TextExtractionMode::Artifacts).concat();
    assert!(artifacts.contains("71") && artifacts.contains("72"), "both numbers draw as artifacts: {artifacts}");
    let tagged = extract_text_mode(&bytes, TextExtractionMode::Tagged).concat();
    assert!(tagged.contains("Opening paragraph") && tagged.contains("Following paragraph"), "{tagged}");
    assert!(!tagged.contains("71") && !tagged.contains("72"), "line numbers stay out of tagged text: {tagged}");
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    let catalog = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id()).unwrap();
    let tree = catalog.get::<Dict<'_>>(b"StructTreeRoot").unwrap();
    assert_eq!(paragraph_count(&tree), doc.body.len(), "only the document's paragraphs enter the structure tree");
}

#[test]
fn outline_after_leading_breaks() {
    use hayro_syntax::object::{Array, Dict};

    for (lead, marker) in [
        ("\u{c}", None),
        ("\u{c}\u{c}", None),
        ("\u{c}", Some(InlineObject::BookmarkStart { name: "leading".into() })),
        ("\u{c}\u{c}", Some(InlineObject::CommentStart { id: 0 })),
    ] {
        let mut d = Document::from_text("Earlier page");
        let mut heading = Paragraph::with_text(&format!("{lead}Navigation target"), CharProps::default()).styled("Heading1");
        heading.insert_object(lead.len(), InlineObject::BookmarkStart { name: "target".into() }, &CharProps::default()).unwrap();
        if let Some(marker) = marker {
            heading.insert_object(0, marker, &CharProps::default()).unwrap();
        }
        d.body.push(para_block(heading));
        let bytes = export(&d, &PdfOptions::default()).unwrap();
        let text = extract_text(&bytes);
        let target = text.iter().position(|t| squash(t).contains("Navigation target")).unwrap();
        assert!(target > 0, "the heading follows a page break");
        for pages in [None, Some(vec![target]), Some(vec![target, 0]), Some(vec![0])] {
            let expected = pages.as_ref().map_or(Some(target), |p| p.iter().position(|i| *i == target));
            let bytes = export(&d, &PdfOptions { pages, tagged: true, ..Default::default() }).unwrap();
            let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
            assert_eq!(heading_one_tags(&pdf), usize::from(expected.is_some()), "heading tags follow the visible heading past leading breaks");
            let catalog = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id()).unwrap();
            let outlines = catalog.get::<Dict<'_>>(b"Outlines");
            let Some(expected) = expected else {
                assert!(outlines.is_none(), "a page containing only the break has no heading outline");
                continue;
            };
            let first = outlines.unwrap().get::<Dict<'_>>(b"First").unwrap();
            let dest = first.get::<Array<'_>>(b"Dest").unwrap();
            assert_eq!(dest.iter::<Dict<'_>>().next().unwrap(), *pdf.pages()[expected].raw(), "outline must reach the visible heading");
            assert!(first.get::<Dict<'_>>(b"Next").is_none(), "one outline entry per heading");
        }
    }
}

#[test]
fn numbered_heading_after_column_break_keeps_heading_tag() {
    let mut d = Document::from_text("");
    d.last_section.columns = doc4me_doc::section::Columns { count: 2, space: 36.0, separator: false, widths: Vec::new() };
    let list = Arc::make_mut(&mut d.numbering).add_list(ListKind::Numbered);
    let mut heading = Paragraph::with_text("\u{e}Second column heading", CharProps::default()).styled("Heading1");
    heading.props.numbering = Some(NumRef { num: list, level: 0 });
    d.body = vec![para_block(Paragraph::with_text("First column", CharProps::default())), para_block(heading)];
    let bytes = export(&d, &PdfOptions { tagged: true, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    assert_eq!(heading_one_tags(&pdf), 1, "the heading is tagged where its text starts, though its number is drawn before the column break");
}

fn heading_one_tags(pdf: &hayro_syntax::Pdf) -> usize {
    use hayro_syntax::object::{Dict, Name, Object};

    fn count(node: Object<'_>) -> usize {
        match node {
            Object::Array(array) => array.iter::<Object>().map(count).sum(),
            Object::Dict(dict) => {
                let heading = dict.get::<Name>(b"S").is_some_and(|role| role.as_ref() == b"H1");
                usize::from(heading) + dict.get::<Object>(b"K").map_or(0, count)
            }
            _ => 0,
        }
    }

    let catalog = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    catalog.get::<Dict>(b"StructTreeRoot").and_then(|tree| tree.get::<Object>(b"K")).map_or(0, count)
}

#[test]
fn all_caps_and_small_caps_text_extracts_as_displayed() {
    // All Caps / Small Caps text is drawn with capital glyphs, so it extracts in capitals
    // (as Word's PDFs do), and later text without caps keeps its own case: a capital glyph
    // first drawn for a lowercase letter must not make every later capital read as lowercase.
    let mut d = Document::new();
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "CapsPara".into(),
        name: "Caps Para".into(),
        kind: doc4me_doc::StyleKind::Paragraph,
        chr: CharProps { caps: Some(true), ..Default::default() },
        ..Default::default()
    });
    let caps = CharProps { caps: Some(true), ..Default::default() };
    let small = CharProps { small_caps: Some(true), ..Default::default() };
    d.body = vec![
        para_block(Paragraph::with_text("Employment Period. Your employment will begin on the date below.", CharProps::default()).styled("CapsPara")),
        para_block(Paragraph::with_text("Direct caps on the run: Mixed Case Words.", caps.clone())),
        para_block(Paragraph::with_text("Plain text, no caps: Employment Period.", CharProps::default())),
        para_block(Paragraph::with_text("Small caps line: Quiet Words.", small)),
        para_block(Paragraph::with_text("Straße", caps)),
        para_block(Paragraph::with_text("Plain again: Straße, Quiet Period.", CharProps::default())),
    ];
    let text = extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat();
    let text = squash(&text);
    for line in [
        "EMPLOYMENT PERIOD. YOUR EMPLOYMENT WILL BEGIN ON THE DATE BELOW.",
        "DIRECT CAPS ON THE RUN: MIXED CASE WORDS.",
        "Plain text, no caps: Employment Period.",
        "SMALL CAPS LINE: QUIET WORDS.",
        "Plain again: Straße, Quiet Period.",
    ] {
        assert!(text.contains(line), "missing {line:?} in {text:?}");
    }
    // An All Caps ß is drawn as SS, as Word does, and reads as the SS drawn.
    assert!(text.contains("STRASSE"), "{text:?}");
}

#[test]
fn caps_list_labels_extract_as_displayed() {
    // a lowercase-letter list label in an All Caps paragraph is drawn with capital glyphs;
    // it reads as those capitals, and a later plain capital A still reads as "A".
    let mut d = Document::new();
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "CapsPara".into(),
        name: "Caps Para".into(),
        kind: doc4me_doc::StyleKind::Paragraph,
        chr: CharProps { caps: Some(true), ..Default::default() },
        ..Default::default()
    });
    let list = Arc::make_mut(&mut d.numbering).add_list(ListKind::Numbered);
    let mut item = Paragraph::with_text("item", CharProps::default()).styled("CapsPara");
    item.props.numbering = Some(NumRef { num: list, level: 1 });
    d.body = vec![para_block(item), para_block(Paragraph::with_text("Plain Apple.", CharProps::default()))];
    let text = squash(&extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat());
    assert!(text.contains("A."), "the label reads as the capital drawn: {text:?}");
    assert!(!text.contains("a."), "no lowercase label: {text:?}");
    assert!(text.contains("Plain Apple."), "a plain capital A keeps its case: {text:?}");
}

/// The reporter's four paragraphs from (Hebrew, Arabic and mixed right-to-left paragraphs,
/// and a Latin one), then right-to-left words with a lam-alef ligature and with vowel marks.
fn rtl_sample() -> Document {
    let mut d = Document::from_text("שלום עולם\nمرحبا بالعالم\nייפוי כח מס' 123 – Power of Attorney\nHello world\nالسلام مَرْحَبًا שָׁלוֹם");
    // Right to left: all but "Hello world".
    for i in [0, 1, 2, 4] {
        let at = doc4me_doc::Pos::body(i, 0);
        d.format_paragraphs(&at, &at, &|p: &mut doc4me_doc::ParaProps| p.bidi = Some(true)).unwrap();
    }
    for (i, rtl) in [true, true, true, false, true].into_iter().enumerate() {
        let Some(Block::Para(p)) = d.body.get(i).map(|b| &**b) else { panic!("paragraph {i}") };
        assert_eq!(p.props.bidi == Some(true), rtl, "paragraph {i}");
    }
    d
}

/// The `/ActualText` of each marked-content sequence (BMC/BDC) on a page, in content-stream order.
fn actual_texts(page: &hayro_syntax::page::Page<'_>) -> Vec<Option<String>> {
    use hayro_syntax::content::ops::TypedInstruction;
    use hayro_syntax::object::{Object, String as PdfString};
    let mut out = Vec::new();
    let mut ops = page.typed_operations();
    while let Some(op) = ops.next() {
        match op {
            TypedInstruction::BeginMarkedContent(_) => out.push(None),
            TypedInstruction::BeginMarkedContentWithProperties(bdc) => out.push(match bdc.1 {
                Object::Dict(d) => d.get::<PdfString<'_>>("ActualText").map(|s| pdf_text_string(s.as_bytes())),
                _ => None,
            }),
            _ => {}
        }
    }
    out
}

/// A PDF text string: UTF-16BE or UTF-8 after a byte order mark, else (near enough) PDFDocEncoding.
fn pdf_text_string(b: &[u8]) -> String {
    if let Some(utf16) = b.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = utf16.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c)).collect();
        String::from_utf16_lossy(&units)
    } else if let Some(utf8) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(utf8).into_owned()
    } else {
        b.iter().map(|&c| char::from(c)).collect()
    }
}

/// Each glyph's Unicode text in content-stream order, with its baseline y and its outline's left
/// and right edges (none for a space). Inside a marked-content sequence with `/ActualText` (a
/// cluster whose glyphs' ToUnicode entries can't spell it), that text goes with the first glyph and
/// the rest have none, as PDFium and poppler read it; elsewhere a glyph without a ToUnicode entry
/// has `None` text.
type StreamGlyph = (Option<String>, f64, Option<(f64, f64)>);

fn stream_glyphs(bytes: &[u8]) -> Vec<StreamGlyph> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    #[derive(Default)]
    struct Units {
        glyphs: Vec<StreamGlyph>,
        /// The page's ActualText per marked-content sequence, and how many have begun.
        actual: Vec<Option<String>>,
        begun: usize,
        /// Open sequences: the ActualText still to hand out (emptied by the first glyph).
        open: Vec<Option<String>>,
    }
    impl Device<'_> for Units {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn begin_marked_content(&mut self, _: &[u8], _: Option<i32>) {
            self.open.push(self.actual.get(self.begun).cloned().flatten());
            self.begun += 1;
        }
        fn end_marked_content(&mut self) {
            self.open.pop();
        }
        fn draw_glyph(&mut self, g: &Glyph<'_>, t: kurbo::Affine, gt: kurbo::Affine, _: &Paint<'_>, mode: &GlyphDrawMode) {
            if matches!(mode, GlyphDrawMode::Stroke(_)) {
                return;
            }
            let text = if let Some(actual) = self.open.iter_mut().find_map(Option::as_mut) {
                Some(std::mem::take(actual)).filter(|s| !s.is_empty())
            } else {
                match g.as_unicode() {
                    Some(hayro_cmap::BfString::Char(c)) => Some(c.to_string()),
                    Some(hayro_cmap::BfString::String(s)) => Some(s),
                    None => None,
                }
            };
            let edges = match g {
                Glyph::Outline(o) if !o.outline().elements().is_empty() => {
                    use kurbo::Shape;
                    let b = (t * gt * o.outline()).bounding_box();
                    Some((b.x0, b.x1))
                }
                _ => None,
            };
            self.glyphs.push((text, (t * gt * kurbo::Point::ZERO).y, edges));
        }
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut out = Units::default();
    for page in pdf.pages().iter() {
        out.actual = actual_texts(page);
        out.begun = 0;
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut out);
    }
    out.glyphs
}

/// One glyph drawn for two different letters: ToUnicode can map it to only one, so krilla wraps
/// the other in an ActualText span, and `stream_glyphs` reads the span's text. Whether
/// shaping reuses a glyph like this depends on the font: Noto Naskh Arabic draws a dotted letter
/// as a dotless body that other letters share, so the RTL tests met it only where it's installed.
#[test]
fn stream_glyphs_read_actual_text() {
    let font = Font::new(doc4me_fonts::bundled()[0].to_vec().into(), 0).unwrap();
    let glyph = |range| KrillaGlyph::new(GlyphId::new(10), 0.5, 0.0, 0.0, 0.0, range, None);
    let mut pdf = krilla::Document::new();
    let mut page = pdf.start_page_with(PageSettings::new(Size::from_wh(200.0, 100.0).unwrap()));
    let mut s = page.surface();
    s.draw_glyphs(Point::from_xy(10.0, 50.0), &[glyph(0..1), glyph(1..2)], font, "AB", 12.0, false);
    s.finish();
    page.finish();
    let bytes = pdf.finish().unwrap();
    let texts: Vec<_> = stream_glyphs(&bytes).into_iter().map(|(t, ..)| t).collect();
    assert_eq!(texts, [Some("A".to_string()), Some("B".to_string())]);
}

/// Words as PDF viewers' text extraction (PDFium in Chrome and Edge, pdf.js, poppler) reads them:
/// glyphs are taken to be in visual order, so a word in a right-to-left script is read with its
/// glyphs reversed. Words end at spaces, at a jump back to the left, and where the
/// baseline moves (more than a raised mark does). ActualText is read as PDFium and poppler read
/// it; pdf.js ignores it.
fn viewer_words(bytes: &[u8]) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Vec<String> = Vec::new();
    let mut flush = |word: &mut Vec<String>| {
        if word.concat().chars().any(doc4me_fonts::is_rtl) {
            word.reverse();
        }
        if !word.is_empty() {
            words.push(word.concat());
        }
        word.clear();
    };
    let mut last_y = None;
    let mut last_edges: Option<(f64, f64)> = None;
    for (text, y, edges) in stream_glyphs(bytes) {
        // A new line, or a letter wholly left of the last one (a jump back): a new word. Hebrew
        // and Arabic vowel marks sit anywhere over or under their letter.
        let mark = text.as_deref().is_some_and(|t| t.chars().all(|c| matches!(c, '\u{591}'..='\u{5C7}' | '\u{64B}'..='\u{65F}' | '\u{670}')));
        let edges = edges.filter(|_| !mark);
        let apart = matches!((last_edges, edges), (Some((l0, _)), Some((_, x1))) if x1 < l0);
        if last_y.is_some_and(|l: f64| (l - y).abs() > 6.0) || apart {
            flush(&mut word);
        }
        if !mark {
            last_y = Some(y);
        }
        if edges.is_some() {
            last_edges = edges;
        }
        let Some(text) = text else { continue };
        if text.chars().all(char::is_whitespace) {
            flush(&mut word);
        } else {
            word.push(text);
        }
    }
    flush(&mut word);
    words
}

/// Right-to-left text reads back whole: Chrome, Edge and other PDF viewers take a run's
/// glyphs to be written left to right as they appear, and reverse right-to-left words to get
/// their reading order. Written in reading order instead, `שלום` came back as `םולש`, and Arabic
/// came apart.
#[test]
fn right_to_left_text_extracts_in_logical_order() {
    let d = rtl_sample();
    let words = viewer_words(&export(&d, &PdfOptions::default()).unwrap());
    for w in ["שלום", "עולם", "مرحبا", "بالعالم", "ייפוי", "כח", "123", "Power", "Attorney", "Hello", "world", "السلام", "مَرْحَبًا", "שָׁלוֹם"]
    {
        assert!(words.iter().any(|x| x == w), "{w:?} not extracted intact from {words:?}");
    }
}

/// Every glyph's outline on the page, as a rounded bounding box in page space (sorted): what the
/// page looks like, whatever order the glyphs were written in.
fn glyph_boxes(bytes: &[u8]) -> Vec<[i64; 4]> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    use hayro_syntax::Pdf;
    use kurbo::Shape;
    struct Boxes(Vec<[i64; 4]>);
    impl Device<'_> for Boxes {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, g: &Glyph<'_>, t: kurbo::Affine, gt: kurbo::Affine, _: &Paint<'_>, mode: &GlyphDrawMode) {
            if matches!(mode, GlyphDrawMode::Stroke(_)) {
                return;
            }
            // Spaces have no outline: nothing to see.
            if let Glyph::Outline(o) = g
                && !o.outline().elements().is_empty()
            {
                let b = (t * gt * o.outline()).bounding_box();
                let r = |v: f64| (v * 10.0).round() as i64;
                self.0.push([r(b.x0), r(b.y0), r(b.x1), r(b.y1)]);
            }
        }
        fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = Pdf::new(bytes.to_vec()).expect("parse");
    let cache = InterpreterCache::new();
    let mut out = Boxes(Vec::new());
    for page in pdf.pages().iter() {
        let mut ctx = Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut ctx, &mut out);
    }
    out.0.sort_unstable();
    out.0
}

/// Writing right-to-left runs in reading order doesn't move a glyph: the page draws the same
/// glyph outlines at the same places as layout put them.
#[test]
fn right_to_left_glyphs_stay_where_layout_put_them() {
    use kurbo::Shape;
    let d = rtl_sample();
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    let got = glyph_boxes(&bytes);
    // Layout's glyphs, drawn as their outlines (y down from the page top; PDF is y up).
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let page = &lay.pages[0];
    let h = f64::from(page.h);
    let db = doc4me_fonts::FontDb::global();
    let mut want = Vec::new();
    for item in doc4me_layout::display::page_display(&d, page, &DisplayOptions::default()) {
        let Draw::Glyphs { face, size, glyphs, .. } = item else { continue };
        let scale = f64::from(size) / face.upem.max(1.0);
        for (g, x, y) in glyphs {
            let mut o = (*db.outline(&face, g)).clone();
            if o.elements().is_empty() {
                continue;
            }
            o.apply_affine(
                kurbo::Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, h])
                    * kurbo::Affine::translate((f64::from(x), f64::from(y)))
                    * kurbo::Affine::scale(scale),
            );
            let b = o.bounding_box();
            let r = |v: f64| (v * 10.0).round() as i64;
            want.push([r(b.x0), r(b.y0), r(b.x1), r(b.y1)]);
        }
    }
    want.sort_unstable();
    assert!(!want.is_empty());
    let close = got.len() == want.len() && got.iter().zip(&want).all(|(a, b)| a.iter().zip(b).all(|(p, q)| (p - q).abs() <= 2));
    assert!(close, "glyphs moved:\n got {got:?}\nwant {want:?}");
}

/// A separately formatted Latin run inside a right-to-left paragraph is written as it was, left
/// to right, and the Hebrew around it still reads back whole.
#[test]
fn latin_run_in_right_to_left_paragraph_reads_back_whole() {
    let mut p = Paragraph::with_text("שלום ", CharProps::default());
    p.props.bidi = Some(true);
    p.insert_text(p.len(), "Latin words", &CharProps { bold: Some(true), ..Default::default() }).unwrap();
    p.insert_text(p.len(), " עולם", &CharProps::default()).unwrap();
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    let words = viewer_words(&export(&d, &PdfOptions::default()).unwrap());
    for w in ["שלום", "Latin", "words", "עולם"] {
        assert!(words.iter().any(|x| x == w), "{w:?} not extracted intact from {words:?}");
    }
}

#[test]
fn extreme_page_index_returns_an_error() {
    let d = Document::from_text("Hostile page selection");
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let opts = PdfOptions { pages: Some(vec![usize::MAX]), ..Default::default() };
    assert_eq!(export(&d, &opts), Err(PdfError::BadPage(usize::MAX)));
    assert_eq!(export_layout(&d, &lay, &opts), Err(PdfError::BadPage(usize::MAX)));
}

#[test]
fn metadata_language_overrides_and_fallbacks_are_preserved() {
    let mut d = Document::from_text("Metadata export");
    d.core.created = "2024-05-06T07:08:09Z".into();
    d.core.title = "Original title".into();
    d.core.creator = "Original author".into();
    d.core.description = "Description fallback".into();
    d.core.keywords = "first; second, third;;".into();
    let opts = PdfOptions {
        title: Some("Override title".into()),
        author: Some("Override author".into()),
        tagged: false,
        compress: false,
        ..Default::default()
    };
    for language in [Some("es-CR"), Some("ja"), Some(""), Some("日本語"), None] {
        Arc::make_mut(&mut d.styles).default_chr.lang = language.map(str::to_owned);
        let bytes = export(&d, &opts).unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        let pdf = hayro_syntax::Pdf::new(bytes.clone()).unwrap();
        let catalog = pdf.xref().get::<hayro_syntax::object::Dict<'_>>(pdf.xref().root_id()).unwrap();
        let actual_language = catalog.get::<hayro_syntax::object::String<'_>>(b"Lang");
        for value in ["Override title", "Override author", "Description fallback", "first, second, third", "D:20240506070809"] {
            assert!(raw.contains(value), "missing {value}");
        }
        if let Some(language) = language.filter(|s| !s.is_empty() && s.is_ascii()) {
            assert_eq!(actual_language.unwrap().as_bytes(), language.as_bytes());
            assert!(raw.contains(&format!("<dc:language><rdf:Bag><rdf:li>{language}</rdf:li>")));
        } else {
            assert!(actual_language.is_none());
            assert!(!raw.contains("<dc:language>"));
        }
    }
}

#[test]
fn bundled_unicode_glyphs_are_visible_and_extractable() {
    const TEXT: &str = "café naïve — coöperate Ελληνικά Привет Tiếng Việt";
    let fonts = doc4me_fonts::FontDb::with_font_dirs(Vec::new());
    let bundled = fonts.face("Source Sans 3", "Regular");
    assert_eq!(bundled.family, "Source Sans 3");
    assert_eq!(bundled.style, "Regular");
    for ch in TEXT.chars() {
        assert!(bundled.covers(ch), "the explicitly bundled face must cover {ch:?}");
    }
    let mut d = Document::new();
    d.core.created = "2024-05-06T07:08:09Z".into();
    d.body = vec![para_block(Paragraph::with_text(TEXT, CharProps { font: Some("Source Sans 3".into()), size: Some(14.0), ..Default::default() }))];
    let lay = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let mut drawn = String::new();
    for page in &lay.pages {
        for draw in doc4me_layout::display::page_display(&d, page, &DisplayOptions::default()) {
            if let Draw::Glyphs { face, glyphs, text, .. } = draw {
                assert_eq!(face.data(), bundled.data(), "page glyphs must use the bundled face without system fallback");
                assert!(glyphs.iter().all(|(id, _, _)| *id != 0), "page glyphs must not use .notdef");
                drawn.push_str(&text);
            }
        }
    }
    assert_eq!(squash(&drawn), TEXT);
    let bytes = export_layout(&d, &lay, &PdfOptions::default()).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("/ToUnicode"));
    assert_eq!(squash(&extract_text(&bytes).concat()), TEXT);
}

/// text with legacy font effects is drawn from its outlines and keeps its text, once.
#[test]
fn legacy_font_effects_keep_their_text() {
    let mut d = Document::new();
    d.body = [
        CharProps { outline: Some(true), ..Default::default() },
        CharProps { shadow: Some(true), ..Default::default() },
        CharProps { emboss: Some(true), ..Default::default() },
        CharProps { engrave: Some(true), ..Default::default() },
    ]
    .into_iter()
    .map(|c| para_block(Paragraph::with_text("Effect", c)))
    .collect();
    let text = extract_text(&export(&d, &PdfOptions::default()).unwrap()).concat();
    assert_eq!(text.matches("Effect").count(), 4, "{text}");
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
fn scaled_letters_are_stretched_not_spaced() {
    // `w:w` 200: the letters are twice as wide and stand where the layout put them (their
    // advances doubled), as in Word; at 100 they are drawn as they are.
    let frames = |scale: Option<f32>| {
        let mut d = Document::new();
        d.body = vec![para_block(Paragraph::with_text("HHH", CharProps { scale, ..Default::default() }))];
        glyph_frames(&export(&d, &PdfOptions::default()).unwrap())
    };
    let plain = frames(None);
    let wide = frames(Some(200.0));
    assert_eq!((plain.len(), wide.len()), (3, 3), "{plain:?} {wide:?}");
    for ((x, sx, sy), (wx, wsx, wsy)) in plain.iter().zip(&wide) {
        assert!((sx / sy - 1.0).abs() < 1e-3, "plain letters keep their shape: {sx} {sy}");
        assert!((wsx / wsy - 2.0).abs() < 1e-3, "scaled letters are twice as wide: {wsx} {wsy}");
        assert!((wsy - sy).abs() < 1e-3, "and as high");
        let (x0, w0) = (plain[0].0, wide[0].0);
        assert!(((wx - w0) - 2.0 * (x - x0)).abs() < 0.01, "pen positions follow the doubled advances: {wide:?} {plain:?}");
    }
}

/// The PDF's bytes, uncompressed, as text: content stream operators can be read directly.
fn raw_pdf(d: &Document) -> String {
    String::from_utf8_lossy(&export(d, &PdfOptions { compress: false, tagged: false, ..Default::default() }).unwrap()).into_owned()
}

#[test]
fn borders_are_dashed_with_words_patterns() {
    // Word draws a border's dots one width on and one off, its dashes three on and one off, and
    // dash-dot as three, one, one, one; underlines keep their own patterns.
    use doc4me_doc::props::{Border, BorderStyle, Borders};
    let bordered = |style: BorderStyle, width: f32| {
        let mut p = Paragraph::with_text("Rule", CharProps::default());
        p.props.borders = Some(Borders { bottom: Some(Border { style, width, ..Default::default() }), ..Default::default() });
        para_block(p)
    };
    let mut d = Document::new();
    d.body = vec![bordered(BorderStyle::Dotted, 1.0), bordered(BorderStyle::Dashed, 2.0), bordered(BorderStyle::DotDash, 1.0)];
    let raw = raw_pdf(&d);
    assert!(raw.contains("[1 1]0 d") || raw.contains("[1 1] 0 d"), "the dotted border");
    assert!(raw.contains("[6 2]0 d") || raw.contains("[6 2] 0 d"), "the dashed border");
    assert!(raw.contains("[3 1 1 1]0 d") || raw.contains("[3 1 1 1] 0 d"), "the dash-dot border");
}

/// Exported text remains selectable; copies repeat complete padded sheet plans.
#[test]
fn imposed_pdf_keeps_text_sheet_geometry_and_copy_boundaries() {
    use crate::imposition::Imposition;
    let d = Document::from_text("PAGEONE\u{c}PAGETWO\u{c}PAGETHREE\u{c}PAGEFOUR\u{c}PAGEFIVE");
    for (mode, expected) in [
        (Imposition::NUp(2), vec!["PAGEONEPAGETWO", "PAGETHREEPAGEFOUR", "PAGEFIVE"]),
        (Imposition::NUp(4), vec!["PAGEONEPAGETWOPAGETHREEPAGEFOUR", "PAGEFIVE"]),
        (Imposition::Booklet { reverse: false }, vec!["PAGEONE", "PAGETWO", "PAGETHREE", "PAGEFOURPAGEFIVE"]),
        (Imposition::Booklet { reverse: true }, vec!["PAGEONE", "PAGETWO", "PAGETHREE", "PAGEFIVEPAGEFOUR"]),
    ] {
        for collate in [true, false] {
            let opts = PdfOptions {
                imposition: mode,
                sheet_copies: 2,
                sheet_collate: collate,
                tagged: false,
                paper: Some((612.0, 792.0)),
                ..Default::default()
            };
            let bytes = export(&d, &opts).unwrap();
            let actual: Vec<_> = extract_text(&bytes).iter().map(|s| s.split_whitespace().collect::<String>()).collect();
            let want: Vec<_> = if collate {
                expected.iter().chain(expected.iter()).copied().collect()
            } else if matches!(mode, Imposition::Booklet { .. }) {
                expected.chunks(2).flat_map(|pair| pair.iter().chain(pair.iter())).copied().collect()
            } else {
                expected.iter().flat_map(|p| [*p, *p]).collect()
            };
            assert_eq!(actual, want, "{mode:?}, collate={collate}");
            let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
            assert_eq!(pdf.pages().len(), want.len());
        }
    }
}

/// Every supported grid preserves chosen page order and stays within the sheet.
#[test]
fn imposed_grids_are_bounded_and_invalid_modes_fail() {
    use crate::imposition::Imposition;
    let doc = Document::from_text("a\u{c}b\u{c}c\u{c}d\u{c}e");
    let lay = layout(&doc, &mut Default::default(), &Default::default());
    for n in [2, 4, 6, 9, 16] {
        let sheets = Imposition::NUp(n).sheets(&lay, &[4, 1, 3, 0, 2], Some((595.0, 842.0))).unwrap();
        assert_eq!(sheets.len(), 5usize.div_ceil(n as usize));
        assert_eq!(sheets.iter().flat_map(|s| &s.slots).map(|s| s.page).collect::<Vec<_>>(), [4, 1, 3, 0, 2]);
        for sheet in sheets {
            for slot in sheet.slots {
                assert!(slot.x >= 0.0 && slot.y >= 0.0 && slot.x + slot.width <= sheet.width + 0.01 && slot.y + slot.height <= sheet.height + 0.01);
            }
        }
    }
    for n in [0, 1, 3, 255] {
        assert!(Imposition::NUp(n).sheets(&lay, &[0], None).is_err());
    }
    assert!(Imposition::NUp(2).sheets(&lay, &[usize::MAX], None).is_err());
    for paper in [(f32::NAN, 3.0), (0.0, 4.0), (1.0, f32::INFINITY), (20000.0, 2.0)] {
        assert!(Imposition::NUp(2).sheets(&lay, &[0], Some(paper)).is_err());
    }
}

#[test]
fn only_safe_link_targets_become_annotations() {
    use hayro_syntax::object::{Array, Dict, String as PdfString};

    let mut d = Document::new();
    d.body =
        ["https://example.com/", "mailto:ada@example.com", "javascript:alert(1)", "file:///etc/passwd", "data:text/html,hi", r"\\server\share\f.doc"]
            .into_iter()
            .map(|url| para_block(Paragraph::with_text("Click here", CharProps { link: Some(url.into()), ..Default::default() })))
            .collect();
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    assert_eq!(squash(&extract_text(&bytes)[0]).matches("Click here").count(), 6, "unlinked text stays");
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    let uris: Vec<String> = pdf.pages()[0]
        .raw()
        .get::<Array>(b"Annots")
        .into_iter()
        .flat_map(|a| a.iter::<Dict>().collect::<Vec<_>>())
        .map(|a| {
            let uri = a.get::<Dict>(b"A").unwrap().get::<PdfString>(b"URI").unwrap();
            String::from_utf8_lossy(uri.as_ref()).into_owned()
        })
        .collect();
    assert_eq!(uris, ["https://example.com/", "mailto:ada@example.com"]);
}

/// A glyph's text runs to the first later glyph with a cluster past its own (the end of the text
/// without one), found in one pass: a long run of glyphs sharing a cluster used to rescan the rest
/// of the run for every glyph.
#[test]
fn cluster_ends_match_the_next_larger_cluster_in_linear_time() {
    let brute = |cl: &[usize], len: usize| -> Vec<usize> {
        (0..cl.len()).map(|i| cl.iter().skip(i + 1).copied().find(|n| *n > cl[i]).unwrap_or(len)).collect::<Vec<_>>()
    };
    for cl in [vec![], vec![0], vec![0, 0, 3, 3, 5], vec![5, 3, 3, 0], vec![2, 0, 4, 1, 1, 6, 3], vec![0, 7, 2, 2, 9, 1]] {
        assert_eq!(cluster_ends(&cl, 10), brute(&cl, 10), "{cl:?}");
    }
    // One base letter and a million combining marks in its cluster, then one more letter.
    // Milliseconds; the rescan (`brute`) took 2.9 s at 50,000 and grows with the square, so
    // about 20 minutes here.
    let n = 1_000_000;
    let mut cl = vec![0; n + 1];
    cl.push(2 * n + 2);
    let start = std::time::Instant::now();
    let ends = cluster_ends(&cl, 2 * n + 4);
    assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
    assert!(ends[..=n].iter().all(|e| *e == 2 * n + 2));
    assert_eq!(ends.last(), Some(&(2 * n + 4)));
}

#[test]
fn the_author_is_left_out_when_personal_information_is_removed() {
    let mut d = Document::from_text("Private");
    d.core.creator = "Ada Writer".into();
    let opts = PdfOptions { tagged: false, compress: false, ..Default::default() };
    let raw = |d: &Document| String::from_utf8_lossy(&export(d, &opts).unwrap()).to_string();
    assert!(raw(&d).contains("Ada Writer"));
    d.settings.remove_personal_info = true;
    assert!(!raw(&d).contains("Ada Writer"), "the creator stays out of the PDF");
}

#[test]
fn tables_are_tagged_with_table_tr_th_and_td() {
    use doc4me_doc::{Cell, Row, Table, props::RowProps};
    let mut d = Document::from_text("A table.");
    let header = Row {
        props: RowProps { header: true, ..Default::default() },
        cells: vec![Cell::with_text("Head"), Cell::with_text("Col2")],
        ..Default::default()
    };
    let body = Row { cells: vec![Cell::with_text("Cell10"), Cell::with_text("Cell11")], ..Default::default() };
    let t = Table { grid: vec![120.0, 120.0], rows: vec![header, body], ..Default::default() };
    d.body.push(Arc::new(doc4me_doc::Block::Table(t)));
    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { tagged: true, compress: false, ..Default::default() }).unwrap()).into_owned();
    assert!(raw.contains("/S/Table") || raw.contains("/S /Table"), "missing /S /Table in:\n{raw}");
    assert!(raw.contains("/S/TR") || raw.contains("/S /TR"), "missing /S /TR in:\n{raw}");
    assert!(raw.contains("/S/TH") || raw.contains("/S /TH"), "missing /S /TH in:\n{raw}");
    assert!(raw.contains("/S/TD") || raw.contains("/S /TD"), "missing /S /TD in:\n{raw}");
    assert!(raw.contains("/Scope/Column") || raw.contains("/Scope /Column"), "missing /Scope /Column on TH");
}

/// Only the run of header rows at the top of the table are headers, as layout counts them: a
/// header-flagged row further down is a body row, so its cells are TD and not TH.
#[test]
fn a_header_row_below_the_top_of_the_table_is_tagged_td() {
    use doc4me_doc::{Cell, Row, Table, props::RowProps};
    let mut d = Document::from_text("A table.");
    let header = Row {
        props: RowProps { header: true, ..Default::default() },
        cells: vec![Cell::with_text("Head"), Cell::with_text("Col2")],
        ..Default::default()
    };
    let body = Row { cells: vec![Cell::with_text("Cell10"), Cell::with_text("Cell11")], ..Default::default() };
    let later_header = Row {
        props: RowProps { header: true, ..Default::default() },
        cells: vec![Cell::with_text("Mid"), Cell::with_text("Mid2")],
        ..Default::default()
    };
    let t = Table { grid: vec![120.0, 120.0], rows: vec![header, body, later_header], ..Default::default() };
    d.body.push(Arc::new(doc4me_doc::Block::Table(t)));
    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { tagged: true, compress: false, ..Default::default() }).unwrap()).into_owned();
    let count = |tag: &str| raw.matches(&format!("/S/{tag}")).count() + raw.matches(&format!("/S /{tag}")).count();
    assert_eq!(count("TH"), 2, "only the top header row's cells are TH");
    assert_eq!(count("TD"), 4, "the body row and the later header row are TD");
}

/// A blank cell still gets its TD or TH, so a filled cell after it keeps its column.
#[test]
fn blank_table_cells_keep_their_td_and_th() {
    use doc4me_doc::{Cell, Row, Table, props::RowProps};
    let mut d = Document::from_text("A table.");
    let header = Row {
        props: RowProps { header: true, ..Default::default() },
        cells: vec![Cell::with_text(""), Cell::with_text("Col2")],
        ..Default::default()
    };
    let body = Row { cells: vec![Cell::with_text(""), Cell::with_text("Cell11")], ..Default::default() };
    let t = Table { grid: vec![120.0, 120.0], rows: vec![header, body], ..Default::default() };
    d.body.push(Arc::new(doc4me_doc::Block::Table(t)));
    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { tagged: true, compress: false, ..Default::default() }).unwrap()).into_owned();
    let count = |tag: &str| raw.matches(&format!("/S/{tag}")).count() + raw.matches(&format!("/S /{tag}")).count();
    assert_eq!(count("TH"), 2, "both header cells, including the blank one");
    assert_eq!(count("TD"), 2, "both body cells, including the blank one");
}

/// A row whose cells are all blank is still a row: its TR and its cells are in the tree.
#[test]
fn an_all_blank_row_keeps_its_cells() {
    use doc4me_doc::{Cell, Row, Table};
    let mut d = Document::from_text("A table.");
    let blank = Row { cells: vec![Cell::with_text(""), Cell::with_text("")], ..Default::default() };
    let filled = Row { cells: vec![Cell::with_text("A"), Cell::with_text("B")], ..Default::default() };
    let t = Table { grid: vec![120.0, 120.0], rows: vec![blank, filled], ..Default::default() };
    d.body.push(Arc::new(doc4me_doc::Block::Table(t)));
    let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { tagged: true, compress: false, ..Default::default() }).unwrap()).into_owned();
    let count = |tag: &str| raw.matches(&format!("/S/{tag}")).count() + raw.matches(&format!("/S /{tag}")).count();
    assert_eq!(count("TR"), 2, "both rows, including the all-blank one");
    assert_eq!(count("TD"), 4, "every body cell");
}

#[test]
fn link_annotations_are_tagged_with_link_and_objr() {
    use hayro_syntax::object::{Array, Dict, Name, Object};

    let mut p = Paragraph::with_text("Visit ", CharProps::default());
    let link_props = CharProps { link: Some("https://example.com".into()), ..Default::default() };
    p.insert_text(p.len(), "Example", &link_props).unwrap();
    p.insert_text(p.len(), " now", &CharProps::default()).unwrap();
    let mut d = Document::new();
    d.core.title = "Link test".into();
    d.body = vec![para_block(p)];

    let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    let page = &pdf.pages()[0];
    let annots = page.raw().get::<Array>(b"Annots").expect("page Annots");
    let annot = annots.iter::<Dict>().next().expect("link annotation");
    assert!(annot.get::<i32>(b"StructParent").is_some(), "link annotation missing /StructParent");
    let annot_id = format!("{:?}", annot.obj_id().expect("indirect annotation"));

    let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    let struct_tree = root.get::<Dict>(b"StructTreeRoot").expect("StructTreeRoot");

    fn find_links(dict: &Dict, out: &mut Vec<(bool, Option<String>)>) {
        if dict.get::<Name>(b"S").is_some_and(|s| s.as_ref() == b"Link") {
            let mut has_mcid = false;
            let mut objr = None;
            if let Some(k) = dict.get::<Array>(b"K") {
                for item in k.iter::<Object>() {
                    match item {
                        Object::Number(_) => has_mcid = true,
                        Object::Dict(d) if d.get::<Name>(b"Type").is_some_and(|t| t.as_ref() == b"OBJR") => {
                            objr = d.get::<Dict>(b"Obj").and_then(|o| o.obj_id()).map(|id| format!("{id:?}"));
                        }
                        _ => {}
                    }
                }
            }
            out.push((has_mcid, objr));
        }
        if let Some(k) = dict.get::<Array>(b"K") {
            for item in k.iter::<Object>() {
                if let Object::Dict(child) = item {
                    find_links(&child, out);
                }
            }
        } else if let Some(child) = dict.get::<Dict>(b"K") {
            find_links(&child, out);
        }
    }

    let mut links = Vec::new();
    find_links(&struct_tree, &mut links);
    assert!(!links.is_empty(), "StructTreeRoot has no /Link structure element (annot {annot_id})");
    assert!(
        links.iter().any(|(mcid, objr)| *mcid && objr.as_deref() == Some(&annot_id)),
        "Link element missing MCID or OBJR for {annot_id}: {links:?}"
    );
}

/// Linked text split by unlinked text keeps reading order: two Link elements, not one that
/// swallows the later run ahead of the text between.
#[test]
fn separated_link_runs_are_separate_link_elements() {
    use hayro_syntax::object::{Array, Dict, Name, Object};

    let link_props = CharProps { link: Some("https://example.com".into()), ..Default::default() };
    let mut p = Paragraph::with_text("A", link_props.clone());
    p.insert_text(p.len(), ".", &CharProps::default()).unwrap();
    p.insert_text(p.len(), "B", &link_props).unwrap();
    let mut d = Document::new();
    d.body = vec![para_block(p)];

    let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    let tree = root.get::<Dict>(b"StructTreeRoot").expect("StructTreeRoot");

    fn count(dict: &Dict) -> usize {
        let mut n = usize::from(dict.get::<Name>(b"S").is_some_and(|s| s.as_ref() == b"Link"));
        if let Some(k) = dict.get::<Array>(b"K") {
            for item in k.iter::<Object>() {
                if let Object::Dict(c) = item {
                    n += count(&c);
                }
            }
        } else if let Some(c) = dict.get::<Dict>(b"K") {
            n += count(&c);
        }
        n
    }
    assert_eq!(count(&tree), 2, "each separated link run needs its own Link element");
}

#[test]
fn header_and_footer_link_annotations_are_tagged_on_every_page() {
    use hayro_syntax::object::{Array, Dict, Name, Object};

    let header_props = CharProps { link: Some("https://header.example.com".into()), ..Default::default() };
    let footer_props = CharProps { link: Some("https://footer.example.com".into()), ..Default::default() };
    let body_props = CharProps { link: Some("https://body.example.com".into()), ..Default::default() };

    let mut d = Document::new();
    d.core.title = "Header and footer links".into();
    let header_id = d.add_part(doc4me_doc::PartKind::Header, vec![para_block(Paragraph::with_text("Header site", header_props))]);
    let footer_id = d.add_part(doc4me_doc::PartKind::Footer, vec![para_block(Paragraph::with_text("Footer site", footer_props))]);
    d.last_section.headers.default = Some(header_id);
    d.last_section.footers.default = Some(footer_id);

    let mut p1 = Paragraph::with_text("Visit ", CharProps::default());
    p1.insert_text(p1.len(), "Body", &body_props).unwrap();
    let mut p2 = Paragraph::with_text("Second page", CharProps::default());
    p2.props.page_break_before = Some(true);
    d.body = vec![para_block(p1), para_block(p2)];

    let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    assert_eq!(pdf.pages().len(), 2, "expected two pages");

    // Collect every link annotation across both pages and check /StructParent on each.
    let mut expected_annots: Vec<(usize, String, i32)> = Vec::new();
    for (page_idx, page) in pdf.pages().iter().enumerate() {
        let annots = page.raw().get::<Array>(b"Annots").expect("page Annots");
        for annot in annots.iter::<Dict>() {
            let sp = annot.get::<i32>(b"StructParent").expect("link annotation missing /StructParent");
            let id = format!("{:?}", annot.obj_id().expect("indirect annotation"));
            expected_annots.push((page_idx, id, sp));
        }
    }
    assert_eq!(expected_annots.len(), 5, "page 1 has header+body+footer links, page 2 has header+footer links");

    let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    let struct_tree = root.get::<Dict>(b"StructTreeRoot").expect("StructTreeRoot");

    fn find_links(dict: &Dict, out: &mut Vec<(bool, Option<String>)>) {
        if dict.get::<Name>(b"S").is_some_and(|s| s.as_ref() == b"Link") {
            let mut has_mcid = false;
            let mut objr = None;
            if let Some(k) = dict.get::<Array>(b"K") {
                for item in k.iter::<Object>() {
                    match item {
                        Object::Number(_) => has_mcid = true,
                        Object::Dict(d) if d.get::<Name>(b"Type").is_some_and(|t| t.as_ref() == b"OBJR") => {
                            objr = d.get::<Dict>(b"Obj").and_then(|o| o.obj_id()).map(|id| format!("{id:?}"));
                        }
                        _ => {}
                    }
                }
            }
            out.push((has_mcid, objr));
        }
        if let Some(k) = dict.get::<Array>(b"K") {
            for item in k.iter::<Object>() {
                if let Object::Dict(child) = item {
                    find_links(&child, out);
                }
            }
        } else if let Some(child) = dict.get::<Dict>(b"K") {
            find_links(&child, out);
        }
    }

    let mut links = Vec::new();
    find_links(&struct_tree, &mut links);
    assert_eq!(links.len(), expected_annots.len(), "every link annotation needs a /Link structure element: {links:?}");
    for (page_idx, annot_id, _) in &expected_annots {
        assert!(
            links.iter().any(|(_, objr)| objr.as_deref() == Some(annot_id.as_str())),
            "page {page_idx} annotation {annot_id} has no /Link OBJR in StructTreeRoot: {links:?}"
        );
    }
    // The 4 header/footer links stay outside artifact content (OBJR only); the body link also holds its MCID.
    assert_eq!(links.iter().filter(|(mcid, _)| !*mcid).count(), 4, "header/footer links hold only OBJR: {links:?}");
    assert_eq!(links.iter().filter(|(mcid, _)| *mcid).count(), 1, "body link holds MCID and OBJR: {links:?}");

    // Verify /ParentTree maps every annotation's /StructParent to a /Link structure element.
    let parent_tree = struct_tree.get::<Dict>(b"ParentTree").expect("ParentTree");
    let nums = parent_tree.get::<Array>(b"Nums").expect("ParentTree Nums");
    let num_items: Vec<Object> = nums.iter::<Object>().collect();
    for (page_idx, annot_id, sp) in &expected_annots {
        let mut parent_role = None;
        for pair in num_items.as_chunks::<2>().0 {
            if let [Object::Number(k), Object::Dict(elem)] = pair
                && k.as_i64() == i64::from(*sp)
            {
                parent_role = elem.get::<Name>(b"S").map(|s| s.as_str().to_string());
                break;
            }
        }
        assert_eq!(
            parent_role.as_deref(),
            Some("Link"),
            "page {page_idx} annotation {annot_id} /StructParent {sp} must point to /Link in /ParentTree"
        );
    }

    // Verify reading order under Document: page 1 header link -> body P -> page 1 footer link -> page 2 header link -> body P -> page 2 footer link.
    let mut tops: Vec<Dict> = match struct_tree.get::<Object>(b"K") {
        Some(Object::Array(a)) => a.iter::<Dict>().collect(),
        Some(Object::Dict(d)) => vec![d],
        _ => Vec::new(),
    };
    while let [only] = tops.as_slice()
        && only.get::<Name>(b"S").is_some_and(|s| s.as_str() == "Document")
    {
        tops = match only.get::<Object>(b"K") {
            Some(Object::Array(a)) => a.iter::<Dict>().collect(),
            Some(Object::Dict(d)) => vec![d],
            _ => Vec::new(),
        };
    }
    let top_roles: Vec<String> = tops.iter().map(|d| d.get::<Name>(b"S").map(|s| s.as_str().to_string()).unwrap_or_default()).collect();
    assert_eq!(top_roles, vec!["Div", "P", "Div", "Div", "P", "Div"], "header link before body, footer link after body");
}

/// A two-row table whose tall first row pushes the second onto page 2, in a document whose header
/// and footer hold links when `links` is set.
fn two_page_table(rows: [Vec<doc4me_doc::Cell>; 2], links: bool) -> Document {
    use doc4me_doc::Row;
    use doc4me_doc::props::{HeightRule, RowProps};

    let mut d = Document::new();
    if links {
        let header_props = CharProps { link: Some("https://header.example.com".into()), ..Default::default() };
        let footer_props = CharProps { link: Some("https://footer.example.com".into()), ..Default::default() };
        let header_id = d.add_part(doc4me_doc::PartKind::Header, vec![para_block(Paragraph::with_text("Header site", header_props))]);
        let footer_id = d.add_part(doc4me_doc::PartKind::Footer, vec![para_block(Paragraph::with_text("Footer site", footer_props))]);
        d.last_section.headers.default = Some(header_id);
        d.last_section.footers.default = Some(footer_id);
    }
    let [first, second] = rows;
    let grid = vec![200.0; first.len()];
    let tall =
        Row { props: RowProps { height: Some(640.0), height_rule: HeightRule::Exact, ..Default::default() }, cells: first, ..Default::default() };
    let next = Row { cells: second, ..Default::default() };
    d.body = vec![Arc::new(Block::Table(Table { grid, rows: vec![tall, next], ..Default::default() }))];
    d
}

/// A table that continues onto the next page: the rows there are read after page 1's footer link
/// and page 2's header link, as a continued paragraph is.
#[test]
fn table_rows_on_the_next_page_are_read_after_the_footer_and_header_links() {
    use doc4me_doc::Cell;
    use hayro_syntax::object::{Dict, Name, Object};

    let d = two_page_table([vec![Cell::with_text("Page one")], vec![Cell::with_text("Page two")]], true);
    let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    assert_eq!(pdf.pages().len(), 2, "the second row goes to page 2");
    let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    let struct_tree = root.get::<Dict>(b"StructTreeRoot").expect("StructTreeRoot");
    fn kids<'a>(d: &Dict<'a>) -> Vec<Dict<'a>> {
        match d.get::<Object>(b"K") {
            Some(Object::Array(a)) => a.iter::<Dict>().collect(),
            Some(Object::Dict(d)) => vec![d],
            _ => Vec::new(),
        }
    }
    let mut tops: Vec<Dict> = kids(&struct_tree);
    while let [only] = tops.as_slice()
        && only.get::<Name>(b"S").is_some_and(|s| s.as_str() == "Document")
    {
        tops = kids(only);
    }
    let top_roles: Vec<String> = tops.iter().map(|d| d.get::<Name>(b"S").map(|s| s.as_str().to_string()).unwrap_or_default()).collect();
    // Page 1 header link, page 1 rows, page 1 footer link, page 2 header link, page 2 rows,
    // page 2 footer link.
    assert_eq!(top_roles, vec!["Div", "Table", "Div", "Div", "Table", "Div"], "page 2's rows come after the links between the pages");
}

/// A cell merged down across that split keeps no row span reaching into the next page's table,
/// and keeps its span when the table stays whole.
#[test]
fn a_merge_across_a_split_table_spans_only_its_own_part() {
    use doc4me_doc::Cell;
    use doc4me_doc::props::VMerge;

    let merged = |vmerge, text| {
        let mut c = Cell::with_text(text);
        c.props.vmerge = vmerge;
        c
    };
    let row_spans = |rows, links| {
        let d = two_page_table(rows, links);
        let raw = String::from_utf8_lossy(&export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap()).into_owned();
        raw.matches("/RowSpan").count()
    };
    let one_merge =
        || [vec![merged(VMerge::Restart, "Merged"), Cell::with_text("Page one")], vec![merged(VMerge::Continue, ""), Cell::with_text("Page two")]];
    assert!(row_spans(one_merge(), false) > 0, "the whole table keeps its row span");
    assert_eq!(row_spans(one_merge(), true), 0, "a split table's first part doesn't span into the second");
    // A row of only merged cells has no content of its own to tag.
    let all_merged =
        [vec![merged(VMerge::Restart, "A"), merged(VMerge::Restart, "B")], vec![merged(VMerge::Continue, ""), merged(VMerge::Continue, "")]];
    assert!(row_spans(all_merged, false) > 0, "a merge over a row of only merged cells keeps its span");

    // A header row repeated at the top of page 2: the table's rows are `head`, two body rows and
    // a tall last row on page 2.
    use doc4me_doc::props::{HeightRule, RowProps};
    use doc4me_doc::{Row, Table};
    let with_header = |head: Cell, body: [Vec<Cell>; 2]| {
        let mut d = two_page_table([vec![Cell::with_text("Head")], vec![Cell::with_text("Page two")]], true);
        if let Some(Block::Table(t)) = d.body.first_mut().map(Arc::make_mut) {
            let row = |cells, props| Row { cells, props, ..Default::default() };
            let [one, two] = body;
            t.grid = vec![200.0, 200.0];
            t.rows = vec![
                row(vec![head, Cell::with_text("Col")], RowProps { header: true, ..Default::default() }),
                row(one, RowProps::default()),
                row(two, RowProps::default()),
                row(
                    vec![Cell::with_text("Page two"), Cell::with_text("Three")],
                    RowProps { height: Some(600.0), height_rule: HeightRule::Exact, ..Default::default() },
                ),
            ];
        }
        let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
        assert_eq!(hayro_syntax::Pdf::new(bytes.clone()).unwrap().pages().len(), 2, "the last row goes to page 2");
        String::from_utf8_lossy(&bytes).matches("/RowSpan").count()
    };
    let spans = with_header(Cell::with_text("Head"), one_merge());
    assert!(spans > 0, "a repeated header row doesn't cut a merge wholly on page 1");
    // A table in the header row is drawn whole on each page: each copy keeps its own span.
    let mut head = Cell::with_text("");
    let inner = Table { grid: vec![80.0, 80.0], rows: one_merge().map(|cells| Row { cells, ..Default::default() }).to_vec(), ..Default::default() };
    head.blocks.insert(0, Arc::new(Block::Table(inner)));
    let plain = [vec![Cell::with_text("One"), Cell::with_text("1")], vec![Cell::with_text("Two"), Cell::with_text("2")]];
    assert!(with_header(head, plain) > 1, "each copy of a table in a repeated header row keeps its span");
    // A middle row long enough to run over three pages: the first part holds it and the row above,
    // and no part holds all three merged rows.
    let mut long = Cell::with_text("");
    long.blocks = (0..120).map(|i| para_block(Paragraph::with_text(&format!("Line {i}"), CharProps::default()))).collect();
    let rows = [
        vec![merged(VMerge::Restart, "Merged"), Cell::with_text("Top")],
        vec![merged(VMerge::Continue, ""), long],
        vec![merged(VMerge::Continue, ""), Cell::with_text("Bottom")],
    ];
    let mut d = two_page_table([vec![Cell::with_text("x")], vec![Cell::with_text("y")]], true);
    if let Some(Block::Table(t)) = d.body.first_mut().map(Arc::make_mut) {
        t.grid = vec![200.0, 200.0];
        t.rows = rows.into_iter().map(|cells| Row { cells, ..Default::default() }).collect();
    }
    let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
    assert!(hayro_syntax::Pdf::new(bytes.clone()).unwrap().pages().len() >= 3, "the middle row runs over three pages");
    let raw = String::from_utf8_lossy(&bytes);
    assert_eq!(raw.matches("/RowSpan").count(), 1, "the first part keeps its span over the row that breaks");
    assert!(raw.contains("/RowSpan 2"), "a span doesn't reach past its part's rows");
}

/// Neighbouring table cells carrying the same link URL keep separate Link elements, MCIDs, and
/// OBJRs inside their own TD cells (both in RTL tables and when a right-aligned first cell puts
/// the two runs within one em of each other).
#[test]
fn table_cell_links_with_same_target_stay_in_their_own_cells() {
    use doc4me_doc::props::{Align, TableProps};
    use doc4me_doc::{Cell, Row, Table};
    use hayro_syntax::object::{Array, Dict, Name, Object};

    let link_props = CharProps { link: Some("https://example.com".into()), ..Default::default() };
    let make_cell = |text: &str, align: Option<Align>| {
        let mut p = Paragraph::with_text(text, link_props.clone());
        p.props.align = align;
        Cell { blocks: vec![para_block(p)], ..Cell::empty() }
    };

    for (name, bidi_visual, first_align) in [("rtl", true, None), ("ltr-right-aligned", false, Some(Align::Right))] {
        let row = Row { cells: vec![make_cell("First", first_align), make_cell("Second", None)], ..Default::default() };
        let table = Table {
            props: TableProps { bidi_visual, cell_margins: Some([0.0, 5.4, 0.0, 5.4]), ..Default::default() },
            grid: vec![120.0, 120.0],
            rows: vec![row],
            ..Default::default()
        };
        let mut d = Document::new();
        d.body = vec![Arc::new(Block::Table(table))];

        let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
        let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
        let annots = pdf.pages()[0].raw().get::<Array>(b"Annots").expect("page Annots");
        let annot_ids: Vec<String> = annots.iter::<Dict>().map(|a| format!("{:?}", a.obj_id().expect("indirect annot"))).collect();
        assert_eq!(annot_ids.len(), 2, "{name}: expected two link annotations, got {annot_ids:?}");

        let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
        let struct_tree = root.get::<Dict>(b"StructTreeRoot").expect("StructTreeRoot");

        fn children<'a>(dict: &Dict<'a>) -> Vec<Object<'a>> {
            match dict.get::<Object>(b"K") {
                Some(Object::Array(a)) => a.iter::<Object>().collect(),
                Some(other) => vec![other],
                None => Vec::new(),
            }
        }
        fn collect_links(d: &Dict, out: &mut Vec<(bool, Option<String>)>) {
            if d.get::<Name>(b"S").is_some_and(|s| s.as_ref() == b"Link") {
                let mut has_mcid = false;
                let mut objr = None;
                for item in children(d) {
                    match item {
                        Object::Number(_) => has_mcid = true,
                        Object::Dict(o) if o.get::<Name>(b"Type").is_some_and(|t| t.as_ref() == b"OBJR") => {
                            objr = o.get::<Dict>(b"Obj").and_then(|obj| obj.obj_id()).map(|id| format!("{id:?}"));
                        }
                        _ => {}
                    }
                }
                out.push((has_mcid, objr));
            }
            for item in children(d) {
                if let Object::Dict(c) = item {
                    collect_links(&c, out);
                }
            }
        }
        fn collect_tds(dict: &Dict, out: &mut Vec<Vec<(bool, Option<String>)>>) {
            if dict.get::<Name>(b"S").is_some_and(|s| s.as_ref() == b"TD") {
                let mut cell_links = Vec::new();
                collect_links(dict, &mut cell_links);
                out.push(cell_links);
                return;
            }
            for item in children(dict) {
                if let Object::Dict(c) = item {
                    collect_tds(&c, out);
                }
            }
        }

        let mut tds = Vec::new();
        collect_tds(&struct_tree, &mut tds);
        assert_eq!(tds.len(), 2, "{name}: expected 2 TD cells, got {tds:?}");
        assert_eq!(tds[0].len(), 1, "{name}: first TD should hold 1 Link: {tds:?}");
        assert_eq!(tds[1].len(), 1, "{name}: second TD should hold 1 Link: {tds:?}");
        assert!(tds[0][0].0 && tds[1][0].0, "{name}: both cell Links must hold an MCID: {tds:?}");
        let objr0 = tds[0][0].1.as_deref().expect("first TD Link OBJR");
        let objr1 = tds[1][0].1.as_deref().expect("second TD Link OBJR");
        assert_ne!(objr0, objr1, "{name}: cells must reference distinct OBJR annotations: {tds:?}");
        assert!(annot_ids.iter().any(|id| id == objr0) && annot_ids.iter().any(|id| id == objr1), "{name}: OBJRs must match page Annots");
    }
}

/// A split heading has one heading tag, with its continuation read after the intervening footer and header.
#[test]
fn spanning_heading_has_one_heading_tag_and_keeps_link_order() {
    use hayro_syntax::object::{Array, Dict, Name, Object};

    let mut d = Document::new();
    let linked = |text: &str, target: &str| {
        Paragraph::with_text(text, CharProps { link: Some(format!("https://{target}.example.com")), ..Default::default() })
    };
    let header = d.add_part(doc4me_doc::PartKind::Header, vec![para_block(linked("Header", "header"))]);
    let footer = d.add_part(doc4me_doc::PartKind::Footer, vec![para_block(linked("Footer", "footer"))]);
    d.last_section.headers.default = Some(header);
    d.last_section.footers.default = Some(footer);
    let mut heading = linked("First page\u{c}Second page", "body");
    heading.props.outline_level = Some(0);
    d.body = vec![para_block(heading)];

    let bytes = export(&d, &PdfOptions { compress: false, tagged: true, ..Default::default() }).unwrap();
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    assert_eq!(pdf.pages().len(), 2);
    let mut expected = Vec::new();
    for page in pdf.pages().iter() {
        let annots: Vec<Dict> = page.raw().get::<Array>(b"Annots").unwrap().iter::<Dict>().collect();
        assert_eq!(annots.len(), 3, "each page has header, body and footer links");
        // Header and footer are drawn before the body, but read around it.
        for i in [0, 2, 1] {
            expected.push(format!("{:?}", annots[i].obj_id().unwrap()));
        }
    }
    fn collect(o: Object<'_>, links: &mut Vec<String>) {
        match o {
            Object::Array(a) => a.iter::<Object>().for_each(|o| collect(o, links)),
            Object::Dict(d) => {
                if d.get::<Name>(b"Type").is_some_and(|t| t.as_ref() == b"OBJR") {
                    links.push(format!("{:?}", d.get::<Dict>(b"Obj").unwrap().obj_id().unwrap()));
                } else if let Some(k) = d.get::<Object>(b"K") {
                    collect(k, links);
                }
            }
            _ => {}
        }
    }
    let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    let tree = root.get::<Dict>(b"StructTreeRoot").unwrap();
    let mut actual = Vec::new();
    collect(tree.get::<Object>(b"K").unwrap(), &mut actual);
    assert_eq!(heading_one_tags(&pdf), 1, "the second page continues the heading text without a duplicate heading tag");
    assert_eq!(actual, expected, "links must follow page reading order across a split paragraph");
}

/// Verifies that Thai text with stacked marks and composite vowels extracts cleanly
/// without control characters or cross-cluster word corruption.
#[test]
fn thai_text_extracts_correctly() {
    let original = "ห้อง ก๋วยเตี๋ยว น้ำ ที่นี่";
    let d = Document::from_text(original);
    let bytes = export(&d, &PdfOptions::default()).unwrap();

    // 1. Full extraction preserves the original source spelling (`U+0E33`) via `/ActualText`:
    let text = extract_text(&bytes).concat();
    // No control characters or replacement characters in the extracted text.
    assert!(!text.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{text:?}");
    // Each word decodes to its own text, and specifically 'นี่' does not decode as 'น้ำ'.
    assert!(text.contains("ห้อง"), "{text:?}");
    assert!(text.contains("ก๋วยเตี๋ยว"), "{text:?}");
    assert!(text.contains("น้ำ"), "{text:?}");
    assert!(text.contains("ที่นี่"), "{text:?}");
    assert!(!text.contains("ที่น้ำ"), "{text:?}");
    assert_eq!(text.trim(), original);

    // 2. Raw ToUnicode extraction without `/ActualText` yields decomposed NIKHAHIT + SARA AA:
    let raw = extract_raw_tounicode_text(&bytes).concat();
    let raw_expected = "ห้อง ก๋วยเตี๋ยว น\u{0E49}\u{0E4D}\u{0E32} ที่นี่";
    // No control characters or replacement characters in raw ToUnicode.
    assert!(!raw.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{raw:?}");
    assert!(raw.contains("ห้อง"), "{raw:?}");
    assert!(raw.contains("ก๋วยเตี๋ยว"), "{raw:?}");
    assert!(raw.contains("ที่"), "{raw:?}");
    assert!(raw.contains("นี่"), "{raw:?}");
    assert!(!raw.contains("ที่น้ำ"), "{raw:?}");
    assert!(raw.contains("น\u{0E49}\u{0E4D}\u{0E32}"), "{raw:?}");
    assert_eq!(raw.trim(), raw_expected);
    // Tone marks and vowels are present in ToUnicode CMap:
    assert!(raw.contains('\u{0E49}'), "ToUnicode missing MAI THO: {raw:?}");
    assert!(raw.contains('\u{0E48}'), "ToUnicode missing MAI EK: {raw:?}");
    assert!(raw.contains('\u{0E4B}'), "ToUnicode missing MAI CHATTAWA: {raw:?}");
    assert!(raw.contains('\u{0E35}'), "ToUnicode missing SARA II: {raw:?}");
}

/// Thai SARA AM in untagged paths (footers via `draw()`, and `tagged: false` exports)
/// still emits `/ActualText` so viewers extract the original `U+0E33` spelling.
#[test]
fn thai_sara_am_in_footer_and_untagged_export_preserves_actual_text() {
    let body_phrase = "บริษัท จำกัด";
    let footer_phrase = "น้ำดื่ม";
    let mut d = Document::from_text(body_phrase);
    let footer_para = Paragraph::with_text(footer_phrase, Default::default());
    let footer_id = d.add_part(doc4me_doc::PartKind::Footer, vec![Arc::new(Block::Para(footer_para))]);
    d.last_section.footers.default = Some(footer_id);

    let tagged_bytes = export(&d, &PdfOptions::default()).unwrap();
    let tagged_text = extract_text(&tagged_bytes).concat();
    assert!(tagged_text.contains(body_phrase), "tagged export must preserve body SARA AM: {tagged_text:?}");
    assert!(tagged_text.contains(footer_phrase), "tagged export must preserve footer SARA AM: {tagged_text:?}");

    let untagged_bytes = export(&d, &PdfOptions { tagged: false, ..PdfOptions::default() }).unwrap();
    let untagged_text = extract_text(&untagged_bytes).concat();
    assert!(untagged_text.contains(body_phrase), "untagged export must preserve body SARA AM: {untagged_text:?}");
    assert!(untagged_text.contains(footer_phrase), "untagged export must preserve footer SARA AM: {untagged_text:?}");
}

/// Verifies that Lao text with composite vowels (`\u{0EB3}`) extracts cleanly
/// without control characters or cluster corruption.
#[test]
fn lao_text_extracts_correctly() {
    let original = "ສະບາຍດີ ນ້ຳດື່ມ";
    let d = Document::from_text(original);
    let bytes = export(&d, &PdfOptions::default()).unwrap();

    let text = extract_text(&bytes).concat();
    assert!(!text.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{text:?}");
    assert!(text.contains("ສະບາຍດີ"), "{text:?}");
    assert!(text.contains("ນ້ຳດື່ມ"), "{text:?}");
    assert_eq!(text.trim(), original);

    let raw = extract_raw_tounicode_text(&bytes).concat();
    let raw_expected = "ສະບາຍດີ ນ\u{0EC9}\u{0ECD}\u{0EB2}ດື່ມ";
    assert!(!raw.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{raw:?}");
    assert!(raw.contains("ສະບາຍດີ"), "{raw:?}");
    assert!(raw.contains("ນ\u{0EC9}\u{0ECD}\u{0EB2}ດື່ມ"), "{raw:?}");
    assert!(!raw.contains("ນ້ຳາດື່ມ"), "SARA AA must not be duplicated: {raw:?}");
    assert_eq!(raw.trim(), raw_expected);
}

/// A font glyph shared by `นำ` and `น้ำ` preserves the original spelling in Full extraction
/// and extracts cleanly through raw ToUnicode without `/ActualText`.
#[test]
fn thai_repeated_sara_am_raw_tounicode_is_exact() {
    let original = "นำ น้ำ";
    let d = Document::from_text(original);
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    assert_eq!(extract_text(&bytes).concat().trim(), original);
    let raw = extract_raw_tounicode_text(&bytes).concat();
    let expected = "น\u{0E4D}\u{0E32} น\u{0E49}\u{0E4D}\u{0E32}";
    assert_eq!(raw.trim(), expected, "{raw:?}");
}

/// A document containing both `ນຳ` and `ນ້ຳ` preserves the original spelling in Full extraction
/// and extracts cleanly through raw ToUnicode without duplicating Lao NIKHAHIT (`\u{0ECD}`).
#[test]
fn lao_repeated_sara_am_raw_tounicode_has_no_extra_nikhahit() {
    let original = "ນຳ ນ້ຳ";
    let d = Document::from_text(original);
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    assert_eq!(extract_text(&bytes).concat().trim(), original);
    let raw = extract_raw_tounicode_text(&bytes).concat();
    assert!(!raw.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{raw:?}");
    for word in raw.split_whitespace() {
        assert!(word.chars().filter(|&c| c == '\u{0ECD}').count() <= 1, "extra U+0ECD in {word:?} ({raw:?})");
    }
    assert!(raw.contains("ນ\u{0EC9}\u{0ECD}\u{0EB2}"), "{raw:?}");
}

/// A document containing both SARA AM (`ำ`) and standalone SARA AA (`า`) (such as `ทำงาน` and `น้ำตา`)
/// keeps original spelling in Full extraction without duplicating SARA AA in ToUnicode extractors.
#[test]
fn thai_sara_am_and_standalone_sara_aa_extract_cleanly() {
    let original = "ทำงาน น้ำตา";
    let d = Document::from_text(original);
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    assert_eq!(extract_text(&bytes).concat().trim(), original);
    let raw = extract_raw_tounicode_text(&bytes).concat();
    assert!(!raw.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{raw:?}");
    assert!(raw.contains("ท\u{0E4D}างาน"), "{raw:?}");
    assert!(!raw.contains("ทำางาน"), "SARA AA must not be duplicated: {raw:?}");
    assert!(raw.contains("น\u{0E49}\u{0E4D}\u{0E32}ตา"), "{raw:?}");
    assert!(!raw.contains("น้ำาตา"), "SARA AA must not be duplicated: {raw:?}");
    let expected = "ท\u{0E4D}างาน น\u{0E49}\u{0E4D}\u{0E32}ตา";
    assert_eq!(raw.trim(), expected);
}

/// Verifies that mixed RTL and LTR text preserves correct visual and extraction ordering
/// across cluster and direction boundaries.
#[test]
fn mixed_rtl_ltr_text_extracts_correctly() {
    let mut p = Paragraph::with_text("Hello ", CharProps::default());
    p.props.bidi = Some(true);
    p.insert_text(p.len(), "עברית", &CharProps::default()).unwrap();
    p.insert_text(p.len(), " World ", &CharProps::default()).unwrap();
    p.insert_text(p.len(), "שלום", &CharProps::default()).unwrap();
    p.insert_text(p.len(), " 123", &CharProps::default()).unwrap();
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    let words = viewer_words(&bytes);
    for w in ["Hello", "עברית", "World", "שלום", "123"] {
        assert!(words.iter().any(|x| x == w), "{w:?} not extracted intact from {words:?}");
    }
    assert_eq!(words, ["123", "שלום", "World", "עברית", "Hello"]);
}

/// Verifies that Devanagari text with pre-base vowel signs (such as 'ि' U+093F)
/// preserves logical character order and ActualText spans during PDF export.
#[test]
fn devanagari_prebase_vowels_extract_in_logical_order() {
    let d = Document::from_text("किताब दिन हिंदी नमस्ते");
    let bytes = export(&d, &PdfOptions::default()).unwrap();
    let text = extract_text(&bytes).concat();
    assert!(!text.chars().any(|c| (c as u32) < 0x20 || c == '\u{FFFD}'), "{text:?}");
    assert!(text.contains("किताब"), "{text:?}");
    assert!(text.contains("दिन"), "{text:?}");
    assert!(text.contains("हिंदी"), "{text:?}");
    assert!(text.contains("नमस्ते"), "{text:?}");
    assert_eq!(text.trim(), "किताब दिन हिंदी नमस्ते");
}
