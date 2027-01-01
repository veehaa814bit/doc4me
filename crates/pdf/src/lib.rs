//! Doc4Me PDF export, written with `krilla`.
//!
//! [`export`] lays the document out and draws each page's display list
//! ([`doc4me_layout::display::page_display`]) into a PDF page:
//!
//! - **Text as real text:** glyph runs are written with embedded, subsetted fonts and a Unicode
//!   mapping taken from the paragraph text, so text is selectable, searchable and extractable.
//!   Synthetic bold (fill + stroke) and italic (skew) follow the renderer.
//! - **Graphics:** fills (highlight, shading, cell fills), rules and underlines (solid, dotted,
//!   dashed, double, wave), shapes, pictures (decoded with `image`; JPEG passed through, the rest
//!   embedded losslessly; WMF and EMF drawn as vector paths and embedded bitmaps) with cropping and
//!   opacity, the page colour and the watermark.
//! - **Interactive:** link annotations for hyperlinked runs (URLs and internal `#bookmark`
//!   links) and a document outline built from the headings (outline levels).
//! - **Metadata:** title, author, subject, keywords, language, creation date.
//! - **Tagged PDF (best effort):** one structure element per paragraph (`H1`–`H6` for headings,
//!   `P` otherwise), `Figure` for pictures with their alt text; headers, footers, decorations and
//!   the watermark are artifacts.
//!
//! Nothing here panics on hostile documents: sizes are clamped, unknown fonts or undecodable
//! pictures are skipped (a grey box stands in for a picture).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod glyphs;
pub mod imposition;
mod metafile;
mod tags;

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU16;
use std::sync::Arc;

use doc4me_doc::graphic::GraphicKind;
use doc4me_doc::para::{InlineObject, ShapeKind};
use doc4me_doc::picfx::PicFx;
use doc4me_doc::preset::Form;
use doc4me_doc::section::NumFormat;
use doc4me_doc::{Document, Path as DocPath, Rgb, StoryRef};
use doc4me_fonts::FaceRef;
use doc4me_geom::Rect;
use doc4me_layout::display::{DisplayOptions, Draw, ItemDisplay, MarkupOptions, Stroke as LineStyle};
use doc4me_layout::paint::Paint;
use doc4me_layout::para::{ClKind, LineEnd};
use doc4me_layout::wordart::ArtPaint;
use doc4me_layout::{DocLayout, LayoutCache, LayoutOptions, NumeralMode, Page, Placed, layout};
use glyphs::{baseline, left_to_right, split_clusters_with_actual, visual_order};
use imposition::Imposition;
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::error::KrillaError;
use krilla::geom::{Path, PathBuilder, Point, Size, Transform};
use krilla::image::Image;
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::tagging::{Artifact, ArtifactType, ContentTag, Identifier, Node, SpanTag, Tag, TagGroup, TagKind, TagTree};
use krilla::text::{Font, GlyphId, KrillaGlyph};
use metafile::{Vector, build_vector, vector_picture};
use tags::TagEntry;

/// A shaped glyph id as krilla takes it. Shaping gives 32-bit ids (a format-12 cmap can map to
/// any), but krilla's font subsetting takes 16-bit ones and panics on a larger id: one that
/// doesn't fit is written as .notdef (glyph 0), keeping its place. Its own character doesn't
/// extract, since krilla maps no text to .notdef.
fn glyph_id(g: u32) -> GlyphId {
    GlyphId::new(u16::try_from(g).map_or(0, u32::from))
}

/// Largest page side we write (200", the PDF limit).
const MAX_SIDE: f32 = 14_400.0;
/// Largest picture side we embed (pixels).
const MAX_IMAGE_SIDE: u32 = 30_000;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PdfError {
    #[error("the document has no pages to export")]
    NoPages,
    #[error("page {0} does not exist")]
    BadPage(usize),
    #[error("PDF writing failed: {0}")]
    Write(String),
}

/// Export options.
#[derive(Clone, Debug)]
pub struct PdfOptions {
    /// Pages to export (0-based layout page indexes, in output order); `None` = all.
    pub pages: Option<Vec<usize>>,
    /// Title / author overrides (default: the document properties).
    pub title: Option<String>,
    pub author: Option<String>,
    /// Write a structure tree (tagged PDF, best effort).
    pub tagged: bool,
    /// Show tracked changes as markup (coloured, underlined / struck through).
    pub include_markup: bool,
    /// Print Markup's comments: each page is scaled down to make room on its right for the
    /// comments in balloons joined to their anchors (Word's "Document showing markup").
    pub comments: bool,
    /// Include clickable link annotations.
    pub include_links: bool,
    /// Compress content streams.
    pub compress: bool,
    /// Impose Book fold documents as landscape sheets when enabled.
    pub booklet: bool,
    /// How document pages are placed on each side of a sheet (Print › Pages per sheet). Anything
    /// but [`Imposition::Single`] replaces the Book fold sheets `booklet` asks for.
    pub imposition: Imposition,
    /// Scale every page to this paper (width, height in points), centred; the document keeps its
    /// size.
    pub paper: Option<(f32, f32)>,
    /// Copies of the planned sheets (1–999), used with `imposition` or `paper`.
    pub sheet_copies: u32,
    /// With several copies: whole sets one after another (true) or each sheet repeated.
    pub sheet_collate: bool,
    /// With `include_markup`: how tracked changes are marked and coloured (Track Changes Options).
    pub revisions: MarkupOptions,
    /// How digits are drawn (File › Options › Numeral), resolved for this computer.
    pub numeral: NumeralMode,
    /// The document's file name and full path, for FILENAME fields without a result.
    pub file_names: Option<(Arc<str>, Arc<str>)>,
}

impl PdfOptions {
    /// How the document is laid out for these options.
    fn layout_options(&self) -> LayoutOptions {
        LayoutOptions {
            hide_deleted: !self.include_markup,
            hide_marked: self.revisions.hidden_deletions(),
            comment_balloons: self.comments,
            numeral: self.numeral,
            file_names: self.file_names.clone(),
            ..Default::default()
        }
    }

    /// Are sheets planned (imposed or scaled to paper) rather than one PDF page per layout page?
    fn physical(&self) -> bool {
        self.imposition != Imposition::Single || self.paper.is_some()
    }
}

impl Default for PdfOptions {
    fn default() -> Self {
        PdfOptions {
            pages: None,
            title: None,
            author: None,
            tagged: true,
            include_markup: false,
            comments: false,
            include_links: true,
            compress: true,
            booklet: true,
            imposition: Imposition::Single,
            paper: None,
            sheet_copies: 1,
            sheet_collate: true,
            revisions: MarkupOptions::default(),
            numeral: NumeralMode::default(),
            file_names: None,
        }
    }
}

/// Lay out `doc` and write it as PDF. Without markup the layout is the final text: tracked
/// deletions are left out, as in Word's "No Markup" view. With `comments` each page carries the
/// markup area with the comment balloons.
pub fn export(doc: &Document, opts: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    let (output, lay) = prepare_export(doc, opts);
    export_layout(&output, &lay, opts)
}

/// Prepare the same document and layout used by PDF export, including refreshed page references.
pub fn prepare_export(doc: &Document, opts: &PdfOptions) -> (Document, DocLayout) {
    let lo = opts.layout_options();
    let mut cache = LayoutCache::new();
    let mut lay = layout(doc, &mut cache, &lo);
    let mut output = doc.clone();
    // A new page number can change wrapping. Repeat with the new layout, with a bound
    // for references whose widths make pagination alternate.
    for _ in 0..3 {
        if !refresh_page_refs(&mut output, &lay) {
            break;
        }
        lay = layout(&output, &mut cache, &lo);
    }
    (output, lay)
}

/// Refresh absolute page references for the export copy.
fn refresh_page_refs(doc: &mut Document, lay: &DocLayout) -> bool {
    use doc4me_layout::fields::{field_name, format_switch};

    let sections = doc.sections();
    let mut targets = HashMap::new();
    for (name, pos) in doc.bookmarks() {
        if let Some(page) = lay.caret(&pos).and_then(|caret| lay.pages.get(caret.page)) {
            let format = sections.get(page.section).map(|(_, section)| section.page_num_format).unwrap_or_default();
            targets.entry(name.to_ascii_lowercase()).or_insert((page.number, format));
        }
    }
    if targets.is_empty() {
        return false;
    }
    let mut changed = false;
    for path in doc.para_paths(StoryRef::Body) {
        let Some(para) = doc.para(StoryRef::Body, &path) else { continue };
        let updates: Vec<_> = para
            .objects
            .iter()
            .enumerate()
            .filter_map(|(index, object)| {
                let InlineObject::Field { instr, result, locked: false, .. } = object else { return None };
                if field_name(instr) != "PAGEREF" || instr.split('\\').skip(1).any(|switch| switch.trim().eq_ignore_ascii_case("p")) {
                    return None;
                }
                let target = instr.split_whitespace().nth(1)?.trim_matches('"');
                let (page, format) = targets.get(&target.to_ascii_lowercase())?;
                let value = format_switch(instr).unwrap_or(*format).format(*page);
                (value != *result).then_some((index, value))
            })
            .collect();
        if updates.is_empty() {
            continue;
        }
        if let Ok(para) = doc.para_mut(StoryRef::Body, &path) {
            for (index, value) in updates {
                if let Some(InlineObject::Field { result, .. }) = para.objects.get_mut(index) {
                    *result = value;
                }
            }
            para.touch();
            changed = true;
        }
    }
    changed
}

/// Write an existing layout of `doc` as PDF.
pub fn export_layout(doc: &Document, lay: &DocLayout, opts: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    // Comment balloons live in a side area outside the page. Booklet sheets print the document
    // pages themselves, so rebuild only this layout without that area when given a marked layout.
    let imposed_layout;
    let lay = if doc.settings.book_fold && opts.booklet && !opts.physical() && lay.pages.iter().any(|page| page.markup > 0.0) {
        let mut cache = LayoutCache::new();
        imposed_layout = layout(doc, &mut cache, &LayoutOptions { comment_balloons: false, ..opts.layout_options() });
        &imposed_layout
    } else {
        lay
    };
    let pages: Vec<usize> = match &opts.pages {
        Some(v) => {
            if let Some(bad) = v.iter().find(|p| **p >= lay.pages.len()) {
                return Err(PdfError::BadPage(bad.saturating_add(1)));
            }
            v.clone()
        }
        None => (0..lay.pages.len()).collect(),
    };
    if pages.is_empty() {
        return Err(PdfError::NoPages);
    }
    // krilla subsets fonts only when the document is finished, so one font it can't subset fails
    // the whole export. Draw that font's glyphs as outlines instead and write the document again.
    let mut outlined = HashSet::new();
    loop {
        match write(doc, lay, opts, &pages, &outlined)? {
            Attempt::Done(bytes) => return Ok(bytes),
            Attempt::BadFont(id, msg) if outlined.len() < MAX_OUTLINED_FONTS && outlined.insert(id) => {
                log::warn!("PDF: {msg}; its text is drawn as outlines");
            }
            Attempt::BadFont(_, msg) => return Err(PdfError::Write(msg)),
        }
    }
}

/// How many unsubsettable fonts we fall back to outlines for before giving up.
const MAX_OUTLINED_FONTS: usize = 32;

/// One try at writing the PDF.
enum Attempt {
    Done(Vec<u8>),
    /// The face with this id could not be embedded (and why).
    BadFont(u32, String),
}

/// The landscape sheets of a booklet in print order. A booklet is padded with blank pages to a
/// multiple of four; a positive `sheets` count splits the selected pages into smaller booklets.
pub fn booklet_sheets(pages: &[usize], sheets: u32) -> Vec<[Option<usize>; 2]> {
    let per = if sheets == 0 { pages.len().div_ceil(4).max(1) * 4 } else { (sheets as usize).saturating_mul(4) };
    let mut out = Vec::new();
    for chunk in pages.chunks(per.max(4)) {
        let n = chunk.len().div_ceil(4) * 4;
        let at = |k: usize| chunk.get(k).copied();
        for i in 0..n / 4 {
            out.push([at(n - 1 - 2 * i), at(2 * i)]);
            out.push([at(2 * i + 1), at(n - 2 - 2 * i)]);
        }
    }
    out
}

fn write(doc: &Document, lay: &DocLayout, opts: &PdfOptions, pages: &[usize], outlined: &HashSet<u32>) -> Result<Attempt, PdfError> {
    let impose = doc.settings.book_fold && opts.booklet && !opts.physical();
    let imposed_opts;
    let opts = if impose {
        imposed_opts = PdfOptions { tagged: false, comments: false, booklet: false, ..opts.clone() };
        &imposed_opts
    } else {
        opts
    };
    let sheets = if opts.physical() { planned_sheets(lay, opts, pages)? } else { Vec::new() };
    // Where each layout page lands: its output page and how it is scaled there.
    let mut destinations: HashMap<usize, (usize, Fit)> = HashMap::new();
    if opts.physical() {
        for (output, sheet) in sheets.iter().enumerate() {
            for slot in &sheet.slots {
                let page = lay.pages.get(slot.page).ok_or(PdfError::BadPage(slot.page.saturating_add(1)))?;
                destinations.entry(slot.page).or_insert((output, Fit::in_slot(page, *slot)));
            }
        }
    } else {
        for (output, p) in pages.iter().enumerate() {
            if let Some(page) = lay.pages.get(*p) {
                destinations.insert(*p, (output, Fit::of(page)));
            }
        }
    }
    let settings = krilla::SerializeSettings { compress_content_streams: opts.compress, enable_tagging: opts.tagged, ..Default::default() };
    let mut pdf = krilla::Document::new_with(settings);
    pdf.set_metadata(metadata(doc, opts));

    let mut ex = Exporter {
        doc,
        lay,
        opts,
        out_index: destinations,
        fonts: HashMap::new(),
        outlined,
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
    if !impose && let Some(o) = ex.outline(pages) {
        pdf.set_outline(o);
    }
    if opts.physical() {
        for sheet in &sheets {
            let size = Size::from_wh(clamp_side(sheet.width), clamp_side(sheet.height)).ok_or(PdfError::NoPages)?;
            let mut kp = pdf.start_page_with(PageSettings::new(size));
            let mut annotations = Vec::new();
            let mut s = kp.surface();
            for slot in &sheet.slots {
                let page = lay.pages.get(slot.page).ok_or(PdfError::BadPage(slot.page.saturating_add(1)))?;
                let fit = Fit::in_slot(page, *slot);
                ex.links.clear();
                // Nothing a page draws past its edge reaches the page beside it.
                let clip = rect_path(&Rect::new(slot.x, slot.y, slot.width, slot.height));
                if let Some(clip) = &clip {
                    s.push_clip_path(clip, &FillRule::NonZero);
                }
                s.push_transform(&Transform::from_row(fit.k, 0.0, 0.0, fit.k, fit.dx, fit.dy));
                ex.page(&mut s, page, clamp_side(page.w - page.markup), clamp_side(page.h));
                s.pop();
                if clip.is_some() {
                    s.pop();
                }
                if opts.include_links {
                    annotations.extend(ex.annotations(fit));
                }
            }
            s.finish();
            for a in annotations {
                ex.annotate(&mut kp, a);
            }
            kp.finish();
        }
    } else if impose {
        let sheets = booklet_sheets(pages, doc.settings.book_fold_sheets);
        let first = pages.first().and_then(|p| lay.pages.get(*p)).ok_or(PdfError::NoPages)?;
        let first_fit = Fit::of(first);
        let (w, h) = (clamp_side(first_fit.paper_w), clamp_side(first.h));
        let size = Size::from_wh(clamp_side(w * 2.0), h).ok_or(PdfError::NoPages)?;
        for sheet in sheets {
            let mut kp = pdf.start_page_with(PageSettings::new(size));
            let mut s = kp.surface();
            for (side, index) in sheet.iter().enumerate() {
                let Some(page) = index.and_then(|i| lay.pages.get(i)) else { continue };
                let fit = Fit::of(page);
                ex.links.clear();
                s.push_transform(&Transform::from_translate(side as f32 * w, 0.0));
                let scaled = fit.k < 1.0;
                if scaled {
                    s.push_transform(&Transform::from_row(fit.k, 0.0, 0.0, fit.k, 0.0, fit.dy));
                }
                ex.page(&mut s, page, w, h);
                if scaled {
                    s.pop();
                }
                s.pop();
            }
            s.finish();
            kp.finish();
        }
    } else {
        for &pi in pages {
            let Some(page) = lay.pages.get(pi) else { return Err(PdfError::BadPage(pi.saturating_add(1))) };
            let fit = Fit::of(page);
            let (w, h) = (clamp_side(fit.paper_w), clamp_side(page.h));
            let size = Size::from_wh(w, h).ok_or(PdfError::NoPages)?;
            let mut kp = pdf.start_page_with(PageSettings::new(size));
            let mut s = kp.surface();
            ex.links.clear();
            // A page with a markup area is scaled down to fit its paper with the area beside it.
            let scaled = fit.k < 1.0;
            if scaled {
                s.push_transform(&Transform::from_row(fit.k, 0.0, 0.0, fit.k, 0.0, fit.dy));
            }
            // `w` is the document page's width: the page colour and watermark stay off the markup area.
            ex.page(&mut s, page, w, h);
            if scaled {
                s.pop();
            }
            s.finish();
            if opts.include_links {
                for a in ex.annotations(fit) {
                    ex.annotate(&mut kp, a);
                }
            }
            kp.finish();
        }
    }
    if opts.tagged {
        pdf.set_tag_tree(ex.tag_tree());
    }
    match pdf.finish() {
        Ok(bytes) => Ok(Attempt::Done(bytes)),
        Err(KrillaError::Font(font, msg)) => {
            let bad = ex.fonts.iter().find(|(_, (_, f))| f.as_ref() == Some(&font));
            match bad {
                Some(((id, _), (face, _))) => Ok(Attempt::BadFont(*id, format!("font {} {} could not be embedded ({msg})", face.family, face.style))),
                None => Err(PdfError::Write(format!("a font could not be embedded ({msg})"))),
            }
        }
        Err(e) => Err(PdfError::Write(format!("{e:?}"))),
    }
}

/// How a layout page maps onto its PDF page: a page with a markup area (Print Markup) is scaled
/// by `k` to its paper width and centred vertically (`dy`); any other page is drawn as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    paper_w: f32,
    paper_h: f32,
    k: f32,
    dx: f32,
    dy: f32,
}

/// The sheets of every copy of an imposed or scaled job, in print order.
fn planned_sheets(lay: &DocLayout, opts: &PdfOptions, pages: &[usize]) -> Result<Vec<imposition::Sheet>, PdfError> {
    let one_copy = opts.imposition.sheets(lay, pages, opts.paper)?;
    let copies = opts.sheet_copies.clamp(1, 999) as usize;
    if one_copy.len().checked_mul(copies).is_none_or(|n| n > MAX_SHEET_SIDES) {
        return Err(PdfError::Write(format!("the print job exceeds {MAX_SHEET_SIDES} sheet sides")));
    }
    Ok(if opts.sheet_collate {
        (0..copies).flat_map(|_| one_copy.iter().cloned()).collect()
    } else if matches!(opts.imposition, Imposition::Booklet { .. }) {
        // A booklet's front and back stay one physical sheet even without collation.
        one_copy.chunks(2).flat_map(|pair| (0..copies).flat_map(move |_| pair.iter().cloned())).collect()
    } else {
        one_copy.iter().flat_map(|s| std::iter::repeat_n(s.clone(), copies)).collect()
    })
}

/// Most sheet sides one imposed print job writes.
const MAX_SHEET_SIDES: usize = 5000;

impl Fit {
    fn of(page: &Page) -> Fit {
        let paper_w = page.w - page.markup;
        if page.markup > 0.0 && ok(page.markup) && ok(page.w) && paper_w > 1.0 {
            let k = paper_w / page.w;
            Fit { paper_w, paper_h: page.h, k, dx: 0.0, dy: page.h * (1.0 - k) / 2.0 }
        } else {
            Fit { paper_w: page.w, paper_h: page.h, k: 1.0, dx: 0.0, dy: 0.0 }
        }
    }

    /// The sheet for `page` on its own: its size, or the chosen paper turned the page's way.
    fn sheet_size(page: &Page, paper: Option<(f32, f32)>) -> (f32, f32) {
        let own = Self::of(page);
        match paper {
            Some((w, h)) => {
                let f = doc4me_geom::fit_to_paper(own.paper_w, own.paper_h, w, h);
                (f.paper_w, f.paper_h)
            }
            None => (own.paper_w, own.paper_h),
        }
    }

    /// The whole page (with its markup area) scaled into one cell of a sheet and centred there.
    fn in_slot(page: &Page, slot: imposition::Slot) -> Fit {
        let own = Self::of(page);
        let k = (slot.width / page.w.max(1.0)).min(slot.height / page.h.max(1.0));
        let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
        Fit {
            paper_w: own.paper_w,
            paper_h: own.paper_h,
            k,
            dx: slot.x + (slot.width - page.w * k) / 2.0,
            dy: slot.y + (slot.height - page.h * k) / 2.0,
        }
    }

    /// A layout point on the PDF page.
    fn point(self, x: f32, y: f32) -> (f32, f32) {
        (x * self.k + self.dx, y * self.k + self.dy)
    }
}

/// The outlines of `glyphs` (glyph id, pen position) at `size`, as one path in page coordinates.
fn glyph_outlines(face: &FaceRef, size: f32, glyphs: &[(u32, f32, f32)]) -> Option<Path> {
    let db = doc4me_fonts::FontDb::global();
    let scale = f64::from(size) / face.upem.max(1.0);
    let mut pb = PathBuilder::new();
    for &(g, x, y) in glyphs {
        // Outlines are in font units, y-down: scale to the size, move to the pen position.
        let mut outline = (*db.outline(face, g)).clone();
        outline.apply_affine(kurbo::Affine::translate((f64::from(x), f64::from(y))) * kurbo::Affine::scale(scale));
        append_path(&mut pb, &outline);
    }
    pb.finish()
}

/// A chart's or diagram's alt text: its own, else what it is ("chart", "diagram").
fn graphic_alt(alt: &str, kind: GraphicKind) -> &str {
    if alt.trim().is_empty() { kind.noun() } else { alt }
}

/// Add the segments of a kurbo path to a krilla path.
fn append_path(pb: &mut PathBuilder, path: &kurbo::BezPath) {
    let f = |v: f64| v as f32;
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(p) => pb.move_to(f(p.x), f(p.y)),
            kurbo::PathEl::LineTo(p) => pb.line_to(f(p.x), f(p.y)),
            kurbo::PathEl::QuadTo(a, p) => pb.quad_to(f(a.x), f(a.y), f(p.x), f(p.y)),
            kurbo::PathEl::CurveTo(a, b, p) => pb.cubic_to(f(a.x), f(a.y), f(b.x), f(b.y), f(p.x), f(p.y)),
            kurbo::PathEl::ClosePath => pb.close(),
        }
    }
}

fn clamp_side(v: f32) -> f32 {
    if v.is_finite() { v.clamp(3.0, MAX_SIDE) } else { 612.0 }
}

fn metadata(doc: &Document, opts: &PdfOptions) -> Metadata {
    let c = &doc.core;
    let mut m = Metadata::new().creator("Doc4Me".into()).producer("Doc4Me".into());
    let title = opts.title.clone().unwrap_or_else(|| c.title.clone());
    if !title.trim().is_empty() {
        m = m.title(title);
    }
    // "Remove personal information from file properties on save" covers the PDF's author too: the
    // document's creator is left out (an author the caller names is still written).
    let kept = if doc.settings.remove_personal_info { String::new() } else { c.creator.clone() };
    let author = opts.author.clone().unwrap_or(kept);
    if !author.trim().is_empty() {
        m = m.authors(vec![author]);
    }
    if !c.subject.trim().is_empty() {
        m = m.description(c.subject.clone());
    } else if !c.description.trim().is_empty() {
        m = m.description(c.description.clone());
    }
    let kw: Vec<String> = c.keywords.split([',', ';']).map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
    if !kw.is_empty() {
        m = m.keywords(kw);
    }
    if let Some(lang) = doc.styles.default_chr.lang.clone().filter(|l| !l.is_empty() && l.is_ascii()) {
        m = m.language(lang);
    }
    let date = parse_iso(&c.created).or_else(|| source_date().and_then(|s| i64::try_from(s).ok()).or_else(now_unix).map(civil));
    if let Some((y, mo, d, h, mi, s)) = date {
        m = m.creation_date(
            DateTime::new(y.clamp(0, 9999) as u16).month(mo).day(d).hour(h).minute(mi).second(s).utc_offset_hour(0).utc_offset_minute(0),
        );
    }
    m
}

/// The time `SOURCE_DATE_EPOCH` gives the files written now, in Unix seconds, so that writing the
/// same document twice makes the same bytes (<https://reproducible-builds.org/specs/source-date-epoch/>).
/// `None` when it isn't set, or [isn't a time a file can hold](source_date_problem).
pub fn source_date() -> Option<u64> {
    std::env::var("SOURCE_DATE_EPOCH").ok().as_deref().and_then(epoch_seconds)
}

/// Why `SOURCE_DATE_EPOCH` is set and still not used, for the command line to say.
pub fn source_date_problem() -> Option<String> {
    let v = std::env::var("SOURCE_DATE_EPOCH").ok()?;
    (!v.trim().is_empty() && epoch_seconds(&v).is_none()).then(|| {
        format!("SOURCE_DATE_EPOCH={v:?} is not a whole number of seconds from 1970 to 9999-12-31, so saved and exported files take the clock's date")
    })
}

/// Up to 9999-12-31T23:59:59Z: a date in a file has a year of four digits.
fn epoch_seconds(v: &str) -> Option<u64> {
    v.trim().parse::<u64>().ok().filter(|secs| *secs <= 253_402_300_799)
}

type Civil = (i64, u8, u8, u8, u8, u8);

/// `YYYY-MM-DD[THH:MM[:SS]]…` → civil time.
fn parse_iso(s: &str) -> Option<Civil> {
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (y, mo, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let h = n(11, 13).unwrap_or(0).clamp(0, 23);
    let mi = n(14, 16).unwrap_or(0).clamp(0, 59);
    let sec = n(17, 19).unwrap_or(0).clamp(0, 59);
    Some((y, mo as u8, d as u8, h as u8, mi as u8, sec as u8))
}

/// The system clock, or the browser's on the web.
fn now_unix() -> Option<i64> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        i64::try_from(secs).ok()
    }
    // `SystemTime::now()` panics on wasm32-unknown-unknown, so ask the browser's clock.
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        (ms.is_finite() && ms > 0.0).then(|| (ms / 1000.0) as i64)
    }
}

/// Unix seconds (UTC) → civil time (proleptic Gregorian).
fn civil(t: i64) -> Civil {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month as u8, day as u8, (secs / 3600) as u8, (secs / 60 % 60) as u8, (secs % 60) as u8)
}

fn norm(v: f32) -> NormalizedF32 {
    NormalizedF32::new(if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }).unwrap_or(NormalizedF32::ONE)
}

fn dash_of(look: &doc4me_layout::display::ShapeLook, width: f32) -> Option<StrokeDash> {
    let array = look.dash.lengths(width, look.cap);
    (!array.is_empty()).then_some(StrokeDash { array, offset: 0.0 })
}

fn cap_of(look: &doc4me_layout::display::ShapeLook) -> LineCap {
    use doc4me_doc::connector::LineCap as Cap;
    match look.cap {
        Cap::Flat => LineCap::Butt,
        Cap::Square => LineCap::Square,
        Cap::Round => LineCap::Round,
    }
}

fn fill(c: Rgb, alpha: f32) -> Fill {
    Fill { paint: rgb::Color::new(c.0, c.1, c.2).into(), opacity: norm(alpha), rule: FillRule::NonZero }
}

/// A fill in paint `p`: a colour with its opacity, or a gradient whose stops carry theirs.
fn paint_fill(p: &Paint) -> Fill {
    let stops = |stops: &[(f32, Rgb, f32)]| -> Vec<krilla::paint::Stop> {
        stops
            .iter()
            .map(|(o, c, a)| krilla::paint::Stop { offset: norm(*o), color: rgb::Color::new(c.0, c.1, c.2).into(), opacity: norm(*a) })
            .collect()
    };
    let paint: krilla::paint::Paint = match p {
        Paint::Solid(c, a) => return fill(*c, *a),
        Paint::Linear { p0, p1, stops: st } => krilla::paint::LinearGradient {
            x1: p0.0,
            y1: p0.1,
            x2: p1.0,
            y2: p1.1,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        Paint::Radial { c, r, stops: st } => krilla::paint::RadialGradient {
            fx: c.0,
            fy: c.1,
            fr: 0.0,
            cx: c.0,
            cy: c.1,
            cr: *r,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
    };
    Fill { paint, opacity: NormalizedF32::ONE, rule: FillRule::NonZero }
}

fn ok(v: f32) -> bool {
    v.is_finite() && v.abs() < 1e6
}

/// A centred page picture's size: its natural size (pixels at 96 dpi), made smaller by one factor
/// both ways where it is more than four pages wide or tall, so it keeps its shape.
fn centred_size(pw: u32, ph: u32, w: f32, h: f32) -> (f32, f32) {
    let (nw, nh) = (pw as f32 * 0.75, ph as f32 * 0.75);
    if !(nw > 0.0 && nh > 0.0) {
        return (0.0, 0.0);
    }
    let k = ((w * 4.0) / nw).min((h * 4.0) / nh).min(1.0);
    (nw * k, nh * k)
}

fn rect_path(r: &Rect) -> Option<Path> {
    if !(ok(r.x) && ok(r.y) && ok(r.w) && ok(r.h)) || r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.push_rect(krilla::geom::Rect::from_xywh(r.x, r.y, r.w, r.h)?);
    pb.finish()
}

/// `r` grown by `g` points on every side and moved by (`dx`, `dy`).
fn grown(r: &Rect, g: f32, dx: f32, dy: f32) -> Rect {
    Rect { x: r.x - g + dx, y: r.y - g + dy, w: r.w + 2.0 * g, h: r.h + 2.0 * g }
}

/// A shape's shadow and glow, behind it: bands of its silhouette (the same approximation of a
/// blur as the raster renderer, see [`doc4me_doc::effects::bands`]).
fn shape_effects(
    s: &mut Surface,
    kind: ShapeKind,
    rect: &Rect,
    form: Form<'_>,
    fx: &doc4me_doc::effects::ShapeEffects,
    filled: bool,
    stroked: bool,
    sw: f32,
) {
    let sw = if sw.is_finite() { sw.clamp(0.25, 200.0) } else { 0.75 };
    let silhouette = |s: &mut Surface, c: Rgb, a: f32, g: f32, dx: f32, dy: f32| {
        if filled {
            let grow = g + if stroked { sw / 2.0 } else { 0.0 };
            if let Some(p) = shape_path(kind, &grown(rect, grow, dx, dy), form) {
                s.set_stroke(None);
                s.set_fill(Some(fill(c, a)));
                s.draw_path(&p);
            }
        } else if sw + 2.0 * g > 0.05
            && let Some(p) = shape_path(kind, &grown(rect, 0.0, dx, dy), form)
        {
            s.set_fill(None);
            s.set_stroke(Some(Stroke { paint: rgb::Color::new(c.0, c.1, c.2).into(), width: sw + 2.0 * g, opacity: norm(a), ..Default::default() }));
            s.draw_path(&p);
        }
    };
    if let Some(sh) = fx.shadow {
        let (dx, dy) = sh.offset();
        for (g, a) in doc4me_doc::effects::bands(-sh.blur / 2.0, sh.blur / 2.0, sh.opacity()) {
            silhouette(s, sh.color, a, g, dx, dy);
        }
    }
    if let Some(gl) = fx.glow {
        for (g, a) in doc4me_doc::effects::bands(0.0, gl.size, gl.opacity()) {
            silhouette(s, gl.color, a, g, 0.0, 0.0);
        }
    }
    s.set_fill(None);
    s.set_stroke(None);
}

/// A standard shape face by face, as the raster renderer draws it: its fills, each with the
/// shading the standard gives it, and the outlines over them.
fn draw_preset(
    s: &mut Surface,
    id: doc4me_doc::preset::PresetId,
    r: &Rect,
    fill_with: Option<Paint>,
    stroke: Option<Stroke>,
    look: &doc4me_layout::display::ShapeLook,
) {
    for face in id.faces(f64::from(r.w), f64::from(r.h), &look.adjust) {
        let mut pb = PathBuilder::new();
        append_path(&mut pb, &(kurbo::Affine::translate((f64::from(r.x), f64::from(r.y))) * face.path));
        let Some(p) = pb.finish() else { continue };
        let rule = if face.even_odd { FillRule::EvenOdd } else { FillRule::NonZero };
        if let (Some(paint), true) = (&fill_with, face.fill) {
            s.set_stroke(None);
            s.set_fill(Some(Fill { rule, ..paint_fill(paint) }));
            s.draw_path(&p);
            if face.shade != 0.0 {
                let over = if face.shade > 0.0 { Rgb::WHITE } else { Rgb::BLACK };
                s.set_fill(Some(Fill { rule, ..fill(over, face.shade.abs() * look.fill_alpha) }));
                s.draw_path(&p);
            }
        }
        if let (Some(st), true) = (&stroke, face.stroke) {
            s.set_fill(None);
            s.set_stroke(Some(st.clone()));
            s.draw_path(&p);
        }
    }
    s.set_fill(None);
    s.set_stroke(None);
}

/// Outline of a basic shape in a rectangle (same geometry as the raster renderer).
/// A line or connector may be flat (zero width or height: horizontal or vertical), not both.
fn shape_path(kind: ShapeKind, r: &Rect, form: Form<'_>) -> Option<Path> {
    let corner = form.corner;
    let flat_ok = kind.is_open() && r.w.max(r.h) > 0.0 && r.w.min(r.h) >= 0.0;
    if !(ok(r.x) && ok(r.y) && ok(r.w) && ok(r.h)) || !(flat_ok || r.w > 0.0 && r.h > 0.0) {
        return None;
    }
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let (cx, cy) = (x0 + r.w / 2.0, y0 + r.h / 2.0);
    let mut pb = PathBuilder::new();
    let poly = |pb: &mut PathBuilder, pts: &[(f32, f32)]| {
        for (i, (x, y)) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(*x, *y);
            } else {
                pb.line_to(*x, *y);
            }
        }
        pb.close();
    };
    const K: f32 = 0.552_284_8;
    let ellipse = |pb: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32| {
        pb.move_to(cx + rx, cy);
        pb.cubic_to(cx + rx, cy + ry * K, cx + rx * K, cy + ry, cx, cy + ry);
        pb.cubic_to(cx - rx * K, cy + ry, cx - rx, cy + ry * K, cx - rx, cy);
        pb.cubic_to(cx - rx, cy - ry * K, cx - rx * K, cy - ry, cx, cy - ry);
        pb.cubic_to(cx + rx * K, cy - ry, cx + rx, cy - ry * K, cx + rx, cy);
        pb.close();
    };
    match kind {
        // A freeform is drawn from its own paths; without them, its frame.
        ShapeKind::Rectangle | ShapeKind::TextBox | ShapeKind::Freeform => poly(&mut pb, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]),
        ShapeKind::RoundedRectangle => {
            let rad = doc4me_doc::connector::corner_radius(corner, r.w, r.h);
            let k = rad * (1.0 - K);
            pb.move_to(x0 + rad, y0);
            pb.line_to(x1 - rad, y0);
            pb.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + rad);
            pb.line_to(x1, y1 - rad);
            pb.cubic_to(x1, y1 - k, x1 - k, y1, x1 - rad, y1);
            pb.line_to(x0 + rad, y1);
            pb.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - rad);
            pb.line_to(x0, y0 + rad);
            pb.cubic_to(x0, y0 + k, x0 + k, y0, x0 + rad, y0);
            pb.close();
        }
        ShapeKind::Ellipse => ellipse(&mut pb, cx, cy, r.w / 2.0, r.h / 2.0),
        ShapeKind::FlowchartOr => {
            ellipse(&mut pb, cx, cy, r.w / 2.0, r.h / 2.0);
            pb.move_to(x0, cy);
            pb.line_to(x1, cy);
            pb.move_to(cx, y0);
            pb.line_to(cx, y1);
        }
        ShapeKind::Triangle => poly(&mut pb, &[(cx, y0), (x1, y1), (x0, y1)]),
        ShapeKind::RightTriangle => poly(&mut pb, &[(x0, y0), (x1, y1), (x0, y1)]),
        ShapeKind::Diamond => poly(&mut pb, &[(cx, y0), (x1, cy), (cx, y1), (x0, cy)]),
        // DrawingML's `line`: top-left to bottom-right (flips give the other directions).
        ShapeKind::Line => {
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
        }
        // Connectors are drawn as paths (`Draw::Path`); this is their frame's diagonal.
        ShapeKind::StraightConnector | ShapeKind::ElbowConnector | ShapeKind::CurvedConnector => {
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
        }
        ShapeKind::Arrow | ShapeKind::ArrowLeft | ShapeKind::ArrowUp | ShapeKind::ArrowDown => {
            let pts: Vec<(f32, f32)> = doc4me_doc::wrap::arrow_outline(kind, r.w, r.h).iter().map(|&(u, v)| (x0 + u * r.w, y0 + v * r.h)).collect();
            poly(&mut pb, &pts)
        }
        ShapeKind::Star => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 5.0 - std::f32::consts::FRAC_PI_2;
                    let rad = if i % 2 == 0 { 1.0 } else { 0.4 };
                    (cx + a.cos() * r.w / 2.0 * rad, cy + a.sin() * r.h / 2.0 * rad)
                })
                .collect();
            poly(&mut pb, &pts);
        }
        ShapeKind::Heart => {
            let (w, h) = (r.w, r.h);
            pb.move_to(cx, y0 + h * 0.3);
            pb.cubic_to(cx, y0, x0, y0, x0, y0 + h * 0.3);
            pb.cubic_to(x0, y0 + h * 0.6, cx - w * 0.1, y0 + h * 0.75, cx, y1);
            pb.cubic_to(cx + w * 0.1, y0 + h * 0.75, x1, y0 + h * 0.6, x1, y0 + h * 0.3);
            pb.cubic_to(x1, y0, cx, y0, cx, y0 + h * 0.3);
            pb.close();
        }
        ShapeKind::Preset(id) => {
            let faces = id.faces(f64::from(r.w), f64::from(r.h), form.adjust);
            let filled = faces.iter().any(|f| f.fill);
            for f in faces.into_iter().filter(|f| f.fill || !filled) {
                append_path(&mut pb, &(kurbo::Affine::translate((f64::from(x0), f64::from(y0))) * f.path));
            }
        }
        // The outer rectangle, and the hole wound the other way: a hole under either fill rule.
        ShapeKind::Frame => {
            poly(&mut pb, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
            let t = doc4me_doc::connector::frame_width(corner, r.w, r.h);
            let (i0, j0, i1, j1) = (x0 + t, y0 + t, x1 - t, y1 - t);
            if i1 > i0 && j1 > j0 {
                poly(&mut pb, &[(i0, j0), (i0, j1), (i1, j1), (i1, j0)]);
            }
        }
    }
    pb.finish()
}

/// A link on the page being drawn.
struct LinkRect {
    /// Bounds on the page, in layout points.
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    /// The corners, when the text is turned to an angle other than a quarter turn.
    quad: Option<[(f32, f32); 4]>,
    target: String,
    /// Drawn in turned text: neighbours join along either axis.
    turned: bool,
    /// On text, rather than a picture.
    text: bool,
    /// The entry in `Exporter::tags` and the child there holding this link's `Link` element.
    tag: Option<(usize, usize)>,
    /// Where the link is read ([`TagEntry::at`]).
    at: (usize, usize),
}

/// Whether two axis-aligned rectangles `(x0, y0, x1, y1)` of turned text sit one after the other
/// along the page's x or y axis: equal extent on the other axis, and a gap under one `size`.
fn turned_neighbours(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), size: f32) -> bool {
    let same = |p: f32, q: f32| (p - q).abs() < 0.5;
    let stacked = same(a.0, b.0) && same(a.2, b.2) && (b.1 - a.3).max(a.1 - b.3) < size;
    let beside = same(a.1, b.1) && same(a.3, b.3) && (b.0 - a.2).max(a.0 - b.2) < size;
    stacked || beside
}

/// A link annotation with the structure entry of its text and where it is read.
type PageLink = (Annotation, Option<(usize, usize)>, (usize, usize));

struct Exporter<'a> {
    doc: &'a Document,
    lay: &'a DocLayout,
    opts: &'a PdfOptions,
    /// Layout page index → output page index.
    out_index: HashMap<usize, (usize, Fit)>,
    /// Embedded fonts by face id (`None`: krilla can't read it).
    fonts: HashMap<(u32, bool), (FaceRef, Option<Font>)>,
    /// Faces whose glyphs are drawn as outlines because krilla can't subset them.
    outlined: &'a HashSet<u32>,
    cmaps: HashMap<u32, Arc<HashMap<u32, char>>>,
    images: HashMap<String, Option<Image>>,
    /// Parsed metafiles by media key (`None`: not readable).
    vectors: HashMap<String, Option<Arc<Vector>>>,
    tags: Vec<TagEntry>,
    tag_index: HashMap<(StoryRef, DocPath), usize>,
    /// Where the item being drawn is read ([`TagEntry::at`]).
    at: (usize, usize),
    /// Links on the current page.
    links: Vec<LinkRect>,
    /// The entry in `links` the last glyph run belongs to.
    last_link: Option<usize>,
    /// How the drawing under way is turned on the page, and the clips it shows in (each with the
    /// turn it is under), for the place of its links.
    turn: kurbo::Affine,
    clips: Vec<(kurbo::Affine, kurbo::Rect)>,
    /// Bookmark positions by name (the first of a name wins), gathered once: looking each internal
    /// link up by walking the whole document made a long document with a linked table of contents
    /// take seconds to export.
    bookmarks: std::cell::OnceCell<HashMap<String, doc4me_doc::Pos>>,
}

/// What the content being drawn is, for tagging.
#[derive(Clone, Copy, PartialEq)]
enum Role<'a> {
    /// Paragraph content of the structure entry at this index.
    Para(usize),
    /// Header/footer, decorations: not part of the structure.
    Artifact(ArtifactType),
    /// A picture or other graphic (its own `Figure`), with the paragraph it is anchored in.
    Figure(Option<(StoryRef, &'a DocPath)>),
}

impl Exporter<'_> {
    fn font(&mut self, face: &FaceRef, bullet: bool) -> Option<Font> {
        if self.outlined.contains(&face.id()) {
            return None;
        }
        self.fonts
            .entry((face.id(), bullet))
            .or_insert_with(|| {
                let data: krilla::Data = face.data().to_vec().into();
                let font = if face.is_variable() {
                    let coords: Vec<(krilla::text::Tag, f32)> = face.coords.iter().map(|(t, v)| (krilla::text::Tag::new(t), *v)).collect();
                    Font::new_variable(data, face.index(), &coords)
                } else {
                    Font::new(data, face.index())
                };
                // Use a dedicated resource for ordinary bullets. The symbol font's full
                // 2.05 em span covers many unrelated glyphs and gives these list markers
                // oversized selection boxes. Use Symbol's 1.225 em line for the bullet.
                let font = if bullet { font.and_then(|font| font.with_vertical_metrics(2059.0 / 2048.0, -450.0 / 2048.0)) } else { font };
                (*face, font)
            })
            .1
            .clone()
    }

    fn cmap(&mut self, face: &FaceRef) -> Arc<HashMap<u32, char>> {
        self.cmaps
            .entry(face.id())
            .or_insert_with(|| {
                let mut m = HashMap::new();
                for (c, g) in face.chars() {
                    m.entry(g).or_insert(c);
                }
                Arc::new(m)
            })
            .clone()
    }

    /// The metafile picture for a media key, parsed once. None when the bytes are not a metafile
    /// (the raster path takes them) or do not parse (the raster path then draws the grey box).
    fn vector(&mut self, key: &str) -> Option<Arc<Vector>> {
        let doc = self.doc;
        let bytes = doc.media.get(key)?;
        if !craft_metafile::is_metafile(bytes) {
            return None;
        }
        if let Some(v) = self.vectors.get(key) {
            return v.clone();
        }
        let v = build_vector(bytes).map(Arc::new);
        if v.is_none() {
            log::warn!("PDF: metafile `{key}` could not be read");
        }
        self.vectors.insert(key.to_string(), v.clone());
        v
    }

    fn image(&mut self, key: &str, fx: PicFx) -> Option<Image> {
        // Corrected pixels are another picture.
        let fx = fx.clamped();
        let slot = if fx.changes_pixels() { format!("{key}#fx{},{}", fx.bright, fx.contrast) } else { key.to_string() };
        if let Some(i) = self.images.get(&slot) {
            return i.clone();
        }
        let img = self.doc.media.get(key).and_then(|data| load_image(data, fx));
        if img.is_none() {
            log::warn!("PDF: picture `{key}` could not be decoded");
        }
        self.images.insert(slot, img.clone());
        img
    }

    /// Run `f` inside a marked-content section for `role`.
    fn tagged(&mut self, s: &mut Surface, role: Role, alt: Option<&str>, f: impl FnOnce(&mut Self, &mut Surface)) {
        if !self.opts.tagged {
            f(self, s);
            return;
        }
        match role {
            Role::Artifact(kind) => {
                s.start_tagged(ContentTag::Artifact(Artifact::new(kind, None)));
                f(self, s);
                s.end_tagged();
            }
            Role::Para(i) => {
                let id = s.start_tagged(ContentTag::Span(SpanTag::empty()));
                f(self, s);
                s.end_tagged();
                if let Some(e) = self.tags.get_mut(i) {
                    e.children.push(Node::Leaf(id));
                }
            }
            Role::Figure(source) => {
                let id: Identifier = s.start_tagged(ContentTag::Other);
                self.last_link = None;
                f(self, s);
                s.end_tagged();
                let alt = alt.map(str::to_string).filter(|a| !a.is_empty()).or_else(|| Some("picture".to_string()));
                let mut g = TagGroup::with_children(Tag::Figure(alt), vec![Node::Leaf(id)]);
                // A linked picture's figure goes inside its link, as linked text does.
                if let Some(link) = self.last_link.take().and_then(|k| self.links.get_mut(k)).filter(|l| !l.text) {
                    link.tag = Some((self.tags.len(), 0));
                    g = TagGroup::with_children(Tag::Link, vec![Node::Group(g)]);
                }
                // A figure in a table cell or a text box goes with the text there.
                let source = source.filter(|(st, p)| matches!(st, StoryRef::Part(_)) || p.0.len() >= 4).map(|(st, p)| (st, p.clone()));
                self.tags.push(TagEntry { kind: Tag::Div.into(), children: vec![Node::Group(g)], source, at: self.at });
            }
        }
    }

    /// Put a linked run's marked content in its `Link` element, or in the paragraph when the run
    /// made no link.
    fn attach_para_link(&mut self, idx: usize, id: Identifier) {
        if let Some(li) = self.last_link.take()
            && let Some(link) = self.links.get_mut(li)
        {
            if let Some((entry, child)) = link.tag
                && let Some(Node::Group(g)) = self.tags.get_mut(entry).and_then(|e| e.children.get_mut(child))
            {
                g.push(Node::Leaf(id));
                return;
            }
            if let Some(e) = self.tags.get_mut(idx) {
                link.tag = Some((idx, e.children.len()));
                e.children.push(Node::Group(TagGroup::with_children(Tag::Link, vec![Node::Leaf(id)])));
                return;
            }
        }
        if let Some(e) = self.tags.get_mut(idx) {
            e.children.push(Node::Leaf(id));
        }
    }

    /// Put a link annotation in the `Link` element of its text, or in one of its own when the text
    /// has none (a link in a header or footer).
    fn attach_link_annotation(&mut self, tag: Option<(usize, usize)>, at: (usize, usize), annot: Identifier) {
        if let Some((entry, child)) = tag
            && let Some(Node::Group(g)) = self.tags.get_mut(entry).and_then(|e| e.children.get_mut(child))
        {
            g.children.insert(0, Node::Leaf(annot));
            return;
        }
        let g = TagGroup::with_children(Tag::Link, vec![Node::Leaf(annot)]);
        self.tags.push(TagEntry { kind: Tag::Div.into(), children: vec![Node::Group(g)], source: None, at });
    }

    /// One draw of a paragraph's line, tagged for what it is: text as the content of the
    /// paragraph's element `idx`, pictures and figures on their own, anything else an artifact.
    fn line_item(&mut self, s: &mut Surface, d: &Draw, idx: usize, story: StoryRef, path: &DocPath) {
        match d {
            Draw::Glyphs { link: Some(_), .. } if self.opts.tagged && self.opts.include_links => {
                self.last_link = None;
                let id = s.start_tagged(ContentTag::Span(SpanTag::empty()));
                self.draw(s, d);
                s.end_tagged();
                self.attach_para_link(idx, id);
            }
            Draw::Glyphs { .. } => self.tagged(s, Role::Para(idx), None, |me, s| me.draw(s, d)),
            // A picture marked decorative: an artifact screen readers skip.
            Draw::Image { decorative: true, .. } => self.tagged(s, Role::Artifact(ArtifactType::Other), None, |me, s| me.draw(s, d)),
            Draw::Image { alt, .. } => self.tagged(s, Role::Figure(Some((story, path))), Some(alt), |me, s| me.draw(s, d)),
            // Turned text, a rotated picture or group, a cut-off line: each part for what it is.
            Draw::Turned { items, .. } | Draw::Rotated { items, .. } | Draw::Clip { items, .. } => self.within(s, d, |me, s| {
                for it in items {
                    me.line_item(s, it, idx, story, path);
                }
            }),
            // An inline chart or diagram: its text is part of the figure, not the paragraph.
            Draw::Figure { alt, kind, draws } => self.tagged(s, Role::Figure(Some((story, path))), Some(graphic_alt(alt, *kind)), |me, s| {
                for d in draws {
                    me.draw(s, d);
                }
            }),
            _ => self.tagged(s, Role::Artifact(ArtifactType::Other), None, |me, s| me.draw(s, d)),
        }
    }

    /// Run `f` for the items of a turned, rotated or clipped group, in its coordinate system.
    fn within(&mut self, s: &mut Surface, d: &Draw, f: impl FnOnce(&mut Self, &mut Surface)) {
        let (turn, clips) = (self.turn, self.clips.len());
        match d {
            Draw::Clip { rect, .. } => {
                let Some(p) = rect_path(rect) else { return };
                s.push_clip_path(&p, &FillRule::NonZero);
                let r = kurbo::Rect::new(f64::from(rect.x), f64::from(rect.y), f64::from(rect.x + rect.w), f64::from(rect.y + rect.h));
                self.clips.push((turn, r));
            }
            Draw::Turned { .. } | Draw::Rotated { .. } => {
                let m = match d {
                    Draw::Turned { x, y, turn, .. } if ok(*x) && ok(*y) => Draw::turn_matrix(*turn, *x, *y),
                    Draw::Rotated { cx, cy, spin, .. } if ok(*cx) && ok(*cy) => spin.matrix(*cx, *cy),
                    _ => return,
                };
                let [a, b, c, d, e, f] = m;
                s.push_transform(&Transform::from_row(a, b, c, d, e, f));
                self.turn = turn * kurbo::Affine::new(m.map(f64::from));
            }
            _ => return,
        }
        f(self, s);
        s.pop();
        self.turn = turn;
        self.clips.truncate(clips);
    }

    fn page(&mut self, s: &mut Surface, page: &Page, w: f32, h: f32) {
        self.at = (self.at.0.saturating_add(1), 0);
        self.turn = kurbo::Affine::IDENTITY;
        self.clips.clear();
        // A paragraph's continuation has its own element, so what is read between its two parts
        // (the links in the footer and header) comes between them.
        self.tag_index.clear();
        if let Some(c) = self.doc.settings.page_color
            && let Some(p) = rect_path(&Rect::new(0.0, 0.0, w, h))
        {
            self.tagged(s, Role::Artifact(ArtifactType::Other), None, |_, s| {
                s.set_stroke(None);
                s.set_fill(Some(fill(c, 1.0)));
                s.draw_path(&p);
                s.set_fill(None);
            });
        }
        if let Some(pic) = self.doc.settings.page_picture.clone() {
            self.tagged(s, Role::Artifact(ArtifactType::Other), None, |me, s| me.page_picture(s, &pic, w, h));
        }
        if let Some(marks) = self.doc.settings.official_marks.clone() {
            let body = page.body;
            self.tagged(s, Role::Artifact(ArtifactType::Other), None, |me, s| me.official_marks(s, &marks, h, body));
        }
        if let Some(wm) = self.doc.settings.watermark.clone()
            && wm.is_visible()
        {
            let area = page.body;
            self.tagged(s, Role::Artifact(ArtifactType::Watermark), None, |me, s| match &wm.picture {
                Some(pic) => me.watermark_picture(s, pic, area),
                None => me.watermark(s, &wm, w, h, area),
            });
        }
        let dopts = DisplayOptions {
            marks: false,
            dim_header: false,
            dim_body: false,
            markup: self.opts.include_markup,
            revisions: self.opts.revisions.clone(),
            placeholders: false,
            ..Default::default()
        };
        let shown = ItemDisplay::new(self.doc, page);
        for (order, it) in page.header.iter().map(|it| (0, it)).chain(page.footer.iter().map(|it| (usize::MAX, it))) {
            self.at.1 = order;
            let draws = shown.draws(it, &dopts);
            self.tagged(s, Role::Artifact(ArtifactType::Other), None, |me, s| {
                for d in &draws {
                    me.draw(s, d);
                }
            });
        }
        for (i, it) in page.items.iter().enumerate() {
            self.at.1 = i.saturating_add(1).min(usize::MAX - 1);
            let draws = shown.draws(it, &dopts);
            match it {
                // The notice under a continued note is text too: it shares the decorations' story,
                // but names its paragraph.
                Placed::Lines { story, path, para, l0, l1, .. } if *story != doc4me_layout::DECOR_STORY || !path.0.is_empty() => {
                    let idx = self.entry(*story, path, para, *l0..*l1);
                    for i in visual_text_order(&draws) {
                        if let Some(d) = draws.get(i) {
                            self.line_item(s, d, idx, *story, path);
                        }
                    }
                }
                Placed::Image { story, path, off, .. } => {
                    let obj = self.doc.para(*story, path).and_then(|p| p.object_at(*off));
                    // A picture marked decorative: an artifact screen readers skip.
                    let role = if obj.is_some_and(InlineObject::is_decorative) {
                        Role::Artifact(ArtifactType::Other)
                    } else {
                        Role::Figure(Some((*story, path)))
                    };
                    let alt = match obj {
                        Some(InlineObject::Image { alt, .. }) => alt.clone(),
                        _ => String::new(),
                    };
                    self.tagged(s, role, Some(&alt), |me, s| {
                        for d in &draws {
                            me.draw(s, d);
                        }
                    });
                }
                Placed::Graphic { story, path, off, graphic, .. } => {
                    let alt = match self.doc.para(*story, path).and_then(|p| p.object_at(*off)) {
                        Some(InlineObject::Graphic { alt, .. }) => graphic_alt(alt, graphic.kind).to_string(),
                        _ => graphic.kind.noun().to_string(),
                    };
                    self.tagged(s, Role::Figure(Some((*story, path))), Some(&alt), |me, s| {
                        for d in &draws {
                            me.draw(s, d);
                        }
                    });
                }
                _ => self.tagged(s, Role::Artifact(ArtifactType::Other), None, |me, s| {
                    for d in &draws {
                        me.draw(s, d);
                    }
                }),
            }
        }
    }

    /// A heading's text for bookmarks and tags: what the pages show. That leaves out what its
    /// layout `pl` left out (hidden text, resolved as laid out, so table formatting counts too) and,
    /// without markup, tracked deletions.
    fn title_text(&self, p: &doc4me_doc::Paragraph, pl: &doc4me_layout::para::ParaLayout) -> String {
        let mut dropped = pl.left_out.clone();
        if !self.opts.include_markup {
            dropped.extend(p.deleted_ranges());
        }
        p.text_without(&dropped)
    }

    /// The structure entry for a paragraph on this page. A heading starts at its first visible line.
    fn entry(&mut self, story: StoryRef, path: &DocPath, pl: &doc4me_layout::para::ParaLayout, lines: std::ops::Range<usize>) -> usize {
        let key = (story, path.clone());
        let heading: Option<TagKind> = match self.doc.para(story, path).map(|p| (p, self.doc.styles.resolve_para(&p.props).outline_level)) {
            Some((p, Some(l))) if l < 6 && lines.contains(&first_heading_line(pl)) => {
                let title = self.title_text(p, pl).trim().chars().take(200).collect::<String>();
                Some(Tag::Hn(NonZeroU16::new(u16::from(l) + 1).unwrap_or(NonZeroU16::MIN), Some(title)).into())
            }
            _ => None,
        };
        if let Some(&i) = self.tag_index.get(&key) {
            // A piece holding only a break, in an earlier column, can have opened the entry.
            if let (Some(kind), Some(e)) = (heading, self.tags.get_mut(i))
                && !matches!(e.kind, TagKind::Hn(..))
            {
                e.kind = kind;
                if e.children.is_empty() {
                    e.at = self.at;
                }
            }
            return i;
        }
        self.tags.push(TagEntry { kind: heading.unwrap_or_else(|| Tag::P.into()), children: Vec::new(), source: Some(key.clone()), at: self.at });
        let i = self.tags.len() - 1;
        self.tag_index.insert(key, i);
        i
    }

    fn tag_tree(&mut self) -> TagTree {
        let mut tags = std::mem::take(&mut self.tags);
        // Stable: what is read at one place keeps its order.
        tags.sort_by_key(|e| e.at);
        self.tag_index.clear();
        tags::build_tag_tree(self.doc, tags)
    }

    fn draw(&mut self, s: &mut Surface, d: &Draw) {
        match d {
            Draw::Figure { draws, .. } => {
                for d in draws {
                    self.draw(s, d);
                }
            }
            Draw::Glyphs { face, size, glyphs, color, alpha, synth_bold, synth_italic, text, link, ranges, preserve_words, x_scale, .. } => {
                let scale = if x_scale.is_finite() && *x_scale > 0.0 && (x_scale - 1.0).abs() > 1e-4 { *x_scale } else { 1.0 };
                match glyphs.first().map(|g| g.1).filter(|x0| scale != 1.0 && ok(*x0)) {
                    // Scaled letters (`w:w`): drawn stretched across from the run's start, their
                    // positions brought back so the stretch puts each where the layout has it.
                    Some(x0) => {
                        let moved: Vec<(u32, f32, f32)> = glyphs.iter().map(|&(g, x, y)| (g, x0 + (x - x0) / scale, y)).collect();
                        s.push_transform(&Transform::from_row(scale, 0.0, 0.0, 1.0, x0 * (1.0 - scale), 0.0));
                        self.glyphs(s, face, *size, &moved, *color, *alpha, *synth_bold, *synth_italic, text, ranges, *preserve_words);
                        s.pop();
                    }
                    None => self.glyphs(s, face, *size, glyphs, *color, *alpha, *synth_bold, *synth_italic, text, ranges, *preserve_words),
                }
                if let Some(l) = link.as_ref().filter(|_| self.opts.include_links) {
                    self.link_rect(face, *size, glyphs, l, scale);
                }
            }
            Draw::Fill { rect, color, alpha, .. } => {
                if let Some(p) = rect_path(rect) {
                    s.set_stroke(None);
                    s.set_fill(Some(fill(*color, *alpha)));
                    s.draw_path(&p);
                    s.set_fill(None);
                }
            }
            Draw::Line { x0, y0, x1, y1, width, color, stroke, alpha, .. } => self.line(s, (*x0, *y0, *x1, *y1), *width, *color, *stroke, *alpha),
            Draw::Image { rect, media, crop, alpha, fx, link, .. } => {
                self.picture(s, rect, media, crop, *alpha, *fx);
                if let Some(l) = link.as_ref().filter(|_| self.opts.include_links) {
                    let r = kurbo::Rect::new(f64::from(rect.x), f64::from(rect.y), f64::from(rect.x + rect.w), f64::from(rect.y + rect.h));
                    self.link_area(r, l, None);
                }
            }
            Draw::Path { segs, fill: f, stroke, stroke_width, look } => {
                let mut pb = PathBuilder::new();
                append_path(&mut pb, &doc4me_layout::display::seg_path(segs));
                let Some(p) = pb.finish() else { return };
                s.set_fill(f.map(|c| paint_fill(&look.fill_paint(c))));
                let width = if stroke_width.is_finite() && *stroke_width > 0.0 { stroke_width.clamp(0.25, 200.0) } else { 0.75 };
                s.set_stroke(stroke.map(|c| Stroke {
                    paint: rgb::Color::new(c.0, c.1, c.2).into(),
                    width,
                    opacity: norm(look.stroke_alpha),
                    dash: dash_of(look, width),
                    line_cap: cap_of(look),
                    ..Default::default()
                }));
                if f.is_some() || stroke.is_some() {
                    s.draw_path(&p);
                }
                s.set_fill(None);
                s.set_stroke(None);
            }
            Draw::Ink { pts, color, width, alpha } => {
                let mut pb = PathBuilder::new();
                let mut used = 0usize;
                let mut last = (0.0, 0.0);
                for &(x, y) in pts.iter().filter(|(x, y)| ok(*x) && ok(*y)) {
                    if used > 0 {
                        pb.line_to(x, y);
                    } else {
                        pb.move_to(x, y);
                    }
                    used += 1;
                    last = (x, y);
                }
                // A tap (one usable point): a zero-length line, which round caps draw as a dot.
                if used == 1 {
                    pb.line_to(last.0, last.1);
                }
                let Some(p) = pb.finish() else { return };
                s.set_fill(None);
                s.set_stroke(Some(Stroke {
                    paint: rgb::Color::new(color.0, color.1, color.2).into(),
                    width: if width.is_finite() { width.clamp(0.25, 200.0) } else { 1.0 },
                    opacity: norm(*alpha),
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
                s.draw_path(&p);
                s.set_stroke(None);
            }
            Draw::Shape { rect, kind, fill: f, stroke, stroke_width, effects, corner, look } => {
                let form = look.form(*corner);
                let Some(p) = shape_path(*kind, rect, form) else { return };
                let can_fill = *kind != ShapeKind::Line;
                let fx = effects.sanitized();
                if !fx.is_empty() && (f.is_some() && can_fill || stroke.is_some()) {
                    shape_effects(s, *kind, rect, form, &fx, f.is_some() && can_fill, stroke.is_some(), *stroke_width);
                }
                // Soft edges: the fill fades out toward the outline (which fades with it).
                if let (Some(rad), Some(c), true) = (fx.soft_edge, f, can_fill) {
                    let rad = rad.min(rect.w.min(rect.h) / 2.0).max(0.0);
                    s.set_stroke(None);
                    for (g, paint) in look.fill_paint(*c).soft_bands(rad) {
                        if let Some(p) = shape_path(*kind, &grown(rect, g, 0.0, 0.0), form) {
                            s.set_fill(Some(paint_fill(&paint)));
                            s.draw_path(&p);
                        }
                    }
                    s.set_fill(None);
                    return;
                }
                let outline = |c: Rgb| {
                    let width = if stroke_width.is_finite() { stroke_width.clamp(0.25, 200.0) } else { 0.75 };
                    Stroke {
                        paint: rgb::Color::new(c.0, c.1, c.2).into(),
                        width,
                        opacity: norm(look.stroke_alpha),
                        dash: dash_of(look, width),
                        line_cap: cap_of(look),
                        ..Default::default()
                    }
                };
                if let ShapeKind::Preset(id) = kind {
                    draw_preset(s, *id, rect, f.map(|c| look.fill_paint(c)), stroke.map(outline), look);
                    return;
                }
                s.set_fill(f.filter(|_| can_fill).map(|c| paint_fill(&look.fill_paint(c))));
                s.set_stroke(stroke.map(outline));
                if f.is_some() && can_fill || stroke.is_some() {
                    s.draw_path(&p);
                }
                s.set_fill(None);
                s.set_stroke(None);
            }
            Draw::Art { path, fx, color, alpha } => {
                for l in doc4me_layout::wordart::art_layers(path, fx, *color, *alpha) {
                    let mut pb = PathBuilder::new();
                    append_path(&mut pb, &l.path);
                    let Some(p) = pb.finish() else { continue };
                    let (paint, opacity): (krilla::paint::Paint, f32) = match &l.paint {
                        ArtPaint::Solid(c, a) => (rgb::Color::new(c.0, c.1, c.2).into(), *a),
                        ArtPaint::Linear { p0, p1, stops } => {
                            let stops = stops
                                .iter()
                                .map(|(o, c, a)| krilla::paint::Stop {
                                    offset: norm(*o),
                                    color: rgb::Color::new(c.0, c.1, c.2).into(),
                                    opacity: norm(*a),
                                })
                                .collect();
                            let g = krilla::paint::LinearGradient {
                                x1: p0.0,
                                y1: p0.1,
                                x2: p1.0,
                                y2: p1.1,
                                transform: Transform::default(),
                                spread_method: krilla::paint::SpreadMethod::Pad,
                                stops,
                                anti_alias: true,
                            };
                            (g.into(), 1.0)
                        }
                    };
                    match l.stroke {
                        Some(w) => {
                            s.set_fill(None);
                            s.set_stroke(Some(Stroke {
                                paint,
                                width: w.clamp(0.1, 400.0),
                                opacity: norm(opacity),
                                line_join: LineJoin::Round,
                                ..Default::default()
                            }));
                        }
                        None => {
                            s.set_stroke(None);
                            s.set_fill(Some(Fill { paint, opacity: norm(opacity), rule: FillRule::NonZero }));
                        }
                    }
                    s.draw_path(&p);
                }
                s.set_fill(None);
                s.set_stroke(None);
            }
            Draw::Mark { .. } | Draw::MarkText { .. } => {}
            Draw::Clip { items, .. } | Draw::Turned { items, .. } | Draw::Rotated { items, .. } => self.within(s, d, |me, s| {
                for it in items {
                    me.draw(s, it);
                }
            }),
        }
    }

    fn line(&mut self, s: &mut Surface, (x0, y0, x1, y1): (f32, f32, f32, f32), width: f32, c: Rgb, style: LineStyle, alpha: f32) {
        if ![x0, y0, x1, y1].iter().all(|v| ok(*v)) {
            return;
        }
        let w = if width.is_finite() { width.clamp(0.1, 100.0) } else { 0.5 };
        let paint: krilla::paint::Paint = rgb::Color::new(c.0, c.1, c.2).into();
        let stroke = |width: f32, dash: Option<StrokeDash>, cap: LineCap| Stroke {
            paint: paint.clone(),
            width,
            opacity: norm(alpha),
            dash,
            line_cap: cap,
            ..Default::default()
        };
        let seg = |s: &mut Surface, dx: f32, dy: f32| {
            let mut pb = PathBuilder::new();
            pb.move_to(x0 + dx, y0 + dy);
            pb.line_to(x1 + dx, y1 + dy);
            if let Some(p) = pb.finish() {
                s.draw_path(&p);
            }
        };
        s.set_fill(None);
        match style {
            LineStyle::Solid
            | LineStyle::Dotted
            | LineStyle::Dashed
            | LineStyle::BorderDotted
            | LineStyle::BorderDashed
            | LineStyle::BorderDotDash
            | LineStyle::LongDashed
            | LineStyle::DotDash
            | LineStyle::DotDotDash => {
                let dash = style.dashes().map(|d| StrokeDash { array: d.iter().map(|k| k * w).collect(), offset: 0.0 });
                s.set_stroke(Some(stroke(w, dash, LineCap::Butt)));
                seg(s, 0.0, 0.0);
            }
            LineStyle::Double | LineStyle::Triple => {
                // Two thinner lines either side of the centre line; three as far apart as those two.
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                let gap = if style == LineStyle::Triple { w * 1.8 } else { w * 0.9 };
                let (nx, ny) = (-dy / len * gap, dx / len * gap);
                s.set_stroke(Some(stroke(w * 0.6, None, LineCap::Butt)));
                seg(s, nx, ny);
                seg(s, -nx, -ny);
                if style == LineStyle::Triple {
                    seg(s, 0.0, 0.0);
                }
            }
            LineStyle::Wave => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len = dx.hypot(dy).max(1e-3);
                let point = |along: f32, across: f32| (x0 + (dx * along - dy * across) / len, y0 + (dy * along + dx * across) / len);
                let amp = (w * 1.2).max(0.8);
                let step = amp * 2.0;
                let mut pb = PathBuilder::new();
                pb.move_to(x0, y0);
                let mut x = 0.0;
                let mut up = true;
                while x < len && x < 20_000.0 {
                    let next = (x + step).min(len);
                    if next <= x {
                        break;
                    }
                    let (cx, cy) = point((x + next) / 2.0, if up { -amp } else { amp });
                    let (ex, ey) = point(next, 0.0);
                    pb.quad_to(cx, cy, ex, ey);
                    x = next;
                    up = !up;
                }
                s.set_stroke(Some(stroke(w * 0.8, None, LineCap::Round)));
                if let Some(p) = pb.finish() {
                    s.draw_path(&p);
                }
            }
        }
        s.set_stroke(None);
    }

    /// The page's picture or texture fill: tiled at 96 dpi for a `tile` fill (when that is a sane
    /// number of tiles), once in the middle for a `center` one, else stretched over the page.
    fn page_picture(&mut self, s: &mut Surface, pic: &doc4me_doc::PagePicture, w: f32, h: f32) {
        const MAX_TILES: f32 = 40_000.0;
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) || !self.doc.media.contains_key(&pic.media) {
            return;
        }
        let size = self.doc.media.get(&pic.media).and_then(|b| doc4me_geom::picture::probe(b).ok()).map(|p| (p.width, p.height));
        // Centred once at its natural size (an ODT page background that doesn't repeat).
        if let Some((pw, ph)) = size.filter(|_| pic.fill_type.eq_ignore_ascii_case("center")) {
            let (iw, ih) = centred_size(pw, ph, w, h);
            self.picture(s, &Rect::new((w - iw) / 2.0, (h - ih) / 2.0, iw, ih), &pic.media, &[0.0; 4], 1.0, PicFx::default());
            return;
        }
        if let Some((pw, ph)) = size.filter(|_| pic.fill_type.eq_ignore_ascii_case("tile")) {
            let (tw, th) = (pw as f32 * 0.75, ph as f32 * 0.75);
            if tw >= 1.0 && th >= 1.0 && (w / tw).ceil() * (h / th).ceil() <= MAX_TILES {
                let mut y = 0.0;
                while y < h {
                    let mut x = 0.0;
                    while x < w {
                        self.picture(s, &Rect::new(x, y, tw, th), &pic.media, &[0.0; 4], 1.0, PicFx::default());
                        x += tw;
                    }
                    y += th;
                }
                return;
            }
        }
        self.picture(s, &Rect::new(0.0, 0.0, w, h), &pic.media, &[0.0; 4], 1.0, PicFx::default());
    }

    fn picture(&mut self, s: &mut Surface, rect: &Rect, media: &str, crop: &[f32; 4], alpha: f32, fx: PicFx) {
        let Some(clip) = rect_path(rect) else { return };
        if let Some(v) = self.vector(media) {
            vector_picture(self, s, &v, rect, crop, &clip, alpha);
            return;
        }
        let Some(img) = self.image(media, fx) else {
            s.set_stroke(None);
            s.set_fill(Some(fill(Rgb(0xD0, 0xD0, 0xD0), 1.0)));
            s.draw_path(&clip);
            s.set_fill(None);
            return;
        };
        let [cl, ct, vis_w, vis_h] = doc4me_layout::crop_window(*crop).map(|v| v as f32);
        let (fw, fh) = (rect.w / vis_w, rect.h / vis_h);
        let Some(size) = Size::from_wh(fw.max(0.01), fh.max(0.01)) else { return };
        let fade = alpha < 0.999;
        if fade {
            s.push_opacity(norm(alpha));
        }
        s.push_clip_path(&clip, &FillRule::NonZero);
        s.push_transform(&Transform::from_translate(rect.x - cl * fw, rect.y - ct * fh));
        s.draw_image(img, size);
        s.pop();
        s.pop();
        if fade {
            s.pop();
        }
    }

    /// Unicode text for each glyph: (text, per-glyph byte range). Glyphs and the run's text are
    /// aligned through the font's reverse character map (ligatures take several characters,
    /// extra glyphs share their cluster's text).
    fn map_text(&mut self, face: &FaceRef, glyphs: &[(u32, f32, f32)], text: &str) -> (String, Vec<std::ops::Range<usize>>) {
        let cmap = self.cmap(face);
        let rev = |g: u32| cmap.get(&g).copied();
        if text.is_empty() {
            let mut t = String::new();
            let ranges = glyphs
                .iter()
                .map(|(g, _, _)| {
                    let a = t.len();
                    t.push(rev(*g).unwrap_or(' '));
                    a..t.len()
                })
                .collect();
            return (t, ranges);
        }
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let n = chars.len();
        let byte = |i: usize| chars.get(i).map(|c| c.0).unwrap_or(text.len());
        let mut ranges = Vec::with_capacity(glyphs.len());
        let mut i = 0usize;
        for (k, (g, _, _)) in glyphs.iter().enumerate() {
            let left_g = glyphs.len() - k;
            let left_c = n.saturating_sub(i);
            if left_c == 0 {
                let r = ranges.last().cloned().unwrap_or(0..text.len());
                ranges.push(r);
                continue;
            }
            if k + 1 == glyphs.len() {
                ranges.push(byte(i)..text.len());
                i = n;
                continue;
            }
            let this = chars.get(i).map(|c| c.1);
            let take = if left_c <= left_g || rev(*g) == this {
                if left_g > left_c && rev(*g) != this && k > 0 {
                    // More glyphs than characters: this one shares the previous cluster.
                    let r = ranges.last().cloned().unwrap_or(byte(i)..byte(i + 1));
                    ranges.push(r);
                    continue;
                }
                1
            } else {
                // A ligature (or substituted glyph): consume until the next glyph's character.
                let next = glyphs.get(k + 1).and_then(|(ng, _, _)| rev(*ng));
                let max = left_c - (left_g - 1);
                let mut t = 1;
                while t < max && chars.get(i + t).map(|c| c.1) != next {
                    t += 1;
                }
                if t == max && next.is_some() && chars.get(i + t).map(|c| c.1) != next {
                    // The next glyph doesn't match anything: assume one character each.
                    t = 1;
                }
                t
            };
            ranges.push(byte(i)..byte(i + take));
            i += take;
        }
        (text.to_string(), ranges)
    }

    #[allow(clippy::too_many_arguments)]
    fn glyphs(
        &mut self,
        s: &mut Surface,
        face: &FaceRef,
        size: f32,
        glyphs: &[(u32, f32, f32)],
        color: Rgb,
        alpha: f32,
        bold: bool,
        italic: bool,
        text: &str,
        known: &[std::ops::Range<usize>],
        preserve_words: bool,
    ) {
        if !size.is_finite() || size <= 0.0 || size > 5000.0 {
            return;
        }
        let Some(&(_, _, y0)) = glyphs.first() else { return };
        if !glyphs.iter().all(|(_, x, y)| ok(*x) && ok(*y)) {
            return;
        }
        let bullet = text == "•" && face.family == "Noto Sans Symbols";
        let font = self.font(face, bullet);
        if font.is_none() && !self.outlined.contains(&face.id()) {
            log::warn!("PDF: font {} {} could not be embedded", face.family, face.style);
            return;
        }
        // Layout's glyph → text mapping when it has one (right-to-left text, contextual forms and
        // ligatures can't be guessed back from the font's cmap), else a guess.
        let valid = known.len() == glyphs.len() && known.iter().all(|r| r.start < r.end && text.get(r.clone()).is_some());
        let (txt, ranges) = if valid { (text.to_string(), known.to_vec()) } else { self.map_text(face, glyphs, text) };
        let rtl = txt.chars().any(doc4me_fonts::is_rtl);
        let thai_or_lao = txt.chars().any(|c| matches!(c, '\u{0E00}'..='\u{0EFF}')) && ranges.windows(2).any(|w| matches!(w, [a, b] if a == b));
        // Spaces and punctuation alone between right-to-left words come in reading order too.
        let reorder = (rtl || !txt.chars().any(char::is_alphanumeric)) && !left_to_right(glyphs);
        let (txt, placed, actual) = if reorder || thai_or_lao {
            let (split, parts, actual) = split_clusters_with_actual(&txt, glyphs, &ranges, &self.cmap(face));
            let order = if reorder {
                visual_order(&txt, glyphs, &ranges, &parts)
            } else {
                let mut order: Vec<usize> = (0..glyphs.len()).collect();
                if !rtl {
                    // Marks come out of shaping in the order drawn: written as spelled, a reader
                    // that ignores ActualText still gets the letters in order.
                    order.sort_by_key(|&g| parts.get(g).map_or(usize::MAX, |r| r.start));
                }
                order
            };
            let placed: Vec<_> = order.iter().filter_map(|&i| Some((*glyphs.get(i)?, parts.get(i)?.clone()))).collect();
            let actual: Vec<(std::ops::Range<usize>, String)> = actual.into_iter().map(|(r, t)| (r, t.to_string())).collect();
            (split.into_owned(), placed, actual)
        } else {
            (txt, glyphs.iter().copied().zip(ranges).collect(), Vec::new())
        };
        // The run's baseline: the y most of its glyphs share (marks can sit higher or lower).
        let y0 = baseline(glyphs).unwrap_or(y0);
        let upem = face.upem.max(1.0) as f32;
        let kg: Vec<KrillaGlyph> = placed
            .iter()
            .enumerate()
            .map(|(k, ((g, x, y), r))| {
                let adv = match placed.get(k + 1) {
                    Some(((_, nx, _), _)) => (nx - x) / size,
                    None => face.advance(*g) as f32 / upem,
                };
                KrillaGlyph::new(glyph_id(*g), adv, 0.0, (y0 - y) / size, 0.0, r.clone(), None)
            })
            .collect();
        let pushed = italic;
        if italic {
            s.push_transform(&Transform::from_row(1.0, 0.0, -0.21, 1.0, 0.21 * y0, 0.0));
        }
        s.set_fill(Some(fill(color, alpha)));
        s.set_stroke(if bold {
            Some(Stroke { paint: rgb::Color::new(color.0, color.1, color.2).into(), width: size * 0.03, opacity: norm(alpha), ..Default::default() })
        } else {
            None
        });
        match font {
            Some(font) => {
                // ActualText describes logical words without changing each glyph's Unicode map.
                // Positioned open-font substitutes can otherwise be extracted with spaces inside
                // words. Keep complex/reversed mappings on krilla's existing shaping path.
                let spans: Vec<(std::ops::Range<usize>, String)> = if !actual.is_empty() {
                    actual_segments(&kg, &actual)
                } else if preserve_words && valid && glyphs.iter().all(|(_, _, y)| (y - y0).abs() < 0.01) {
                    logical_word_spans(&txt, &kg, |g| face.advance(g) as f32 / upem)
                        .into_iter()
                        .filter_map(|(gs, word)| Some((gs, txt.get(word)?.to_string())))
                        .collect()
                } else {
                    Vec::new()
                };
                let draw = |s: &mut Surface, range: std::ops::Range<usize>, actual: Option<&str>| {
                    if let Some(gs) = kg.get(range.clone())
                        && !gs.is_empty()
                        && let Some(((_, gx, _), _)) = placed.get(range.start)
                    {
                        if let Some(actual) = actual {
                            s.draw_glyphs_with_actual_text(Point::from_xy(*gx, y0), gs, font.clone(), &txt, size, actual);
                        } else {
                            s.draw_glyphs(Point::from_xy(*gx, y0), gs, font.clone(), &txt, size, false);
                        }
                    }
                };
                let mut at = 0;
                for (gs, word) in spans {
                    draw(s, at..gs.start, None);
                    draw(s, gs.clone(), Some(&word));
                    at = gs.end;
                }
                draw(s, at..kg.len(), None);
            }
            None => {
                if let Some(path) = glyph_outlines(face, size, glyphs) {
                    s.draw_path(&path);
                }
            }
        }
        s.set_fill(None);
        s.set_stroke(None);
        if pushed {
            s.pop();
        }
    }

    fn link_rect(&mut self, face: &FaceRef, size: f32, glyphs: &[(u32, f32, f32)], link: &str, scale: f32) {
        let Some(first) = glyphs.first() else { return };
        // The run's edges can be at any glyph: right-to-left text ends at its left.
        let k = size / face.upem.max(1.0) as f32;
        let (mut x0, mut x1) = (f32::INFINITY, f32::NEG_INFINITY);
        for (g, x, _) in glyphs {
            x0 = x0.min(*x);
            x1 = x1.max(x + face.advance(*g) as f32 * k * scale);
        }
        let (y0, y1) = (first.2 - size * 0.85, first.2 + size * 0.25);
        self.link_area(kurbo::Rect::new(f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1)), link, Some(size));
    }

    /// A link over `r`, as drawn under the turn and clips in force. Text of `size` right after more of
    /// the same link joins it; a picture (`None`) keeps its own.
    fn link_area(&mut self, mut r: kurbo::Rect, link: &str, size: Option<f32>) {
        self.last_link = None;
        let good = |r: kurbo::Rect| [r.x0, r.y0, r.x1, r.y1].iter().all(|v| ok(*v as f32)) && r.x0 < r.x1 && r.y0 < r.y1;
        if !good(r) || self.link_target(link).is_none() {
            return;
        }
        let turned = self.turn != kurbo::Affine::IDENTITY;
        if self.turn.determinant().abs() < 1e-9 {
            return;
        }
        // Cut to the clips in the text's own frame, before taking the box on the page, so turned
        // text keeps no hidden part.
        for (turn, clip) in &self.clips {
            r = r.intersect((self.turn.inverse() * *turn).transform_rect_bbox(*clip));
            if r.is_zero_area() {
                return;
            }
        }
        let seen = self.turn.transform_rect_bbox(r);
        if !good(seen) {
            return;
        }
        let [x0, y0, x1, y1] = [seen.x0, seen.y0, seen.x1, seen.y1].map(|v| v as f32);
        let [a, b, c, d, ..] = self.turn.as_coeffs();
        let square = (a.abs() < 1e-4 && d.abs() < 1e-4) || (b.abs() < 1e-4 && c.abs() < 1e-4);
        let quad = (!square).then(|| {
            // Bottom left, bottom right, top right, top left, as read: a mirrored group swaps the
            // sides, which keeps the corners in one winding.
            let (l, r2) = if a * d - b * c < 0.0 { (r.x1, r.x0) } else { (r.x0, r.x1) };
            [(l, r.y1), (r2, r.y1), (r2, r.y0), (l, r.y0)].map(|p| {
                let p = self.turn * kurbo::Point::from(p);
                (p.x as f32, p.y as f32)
            })
        });
        // More of the same link right after the last: one annotation, unless other text of the
        // paragraph came between.
        let continues = self.links.last().is_some_and(|prev| {
            prev.at == self.at && prev.tag.is_none_or(|(entry, child)| self.tags.get(entry).is_some_and(|e| e.children.len() == child + 1))
        });
        if let Some(size) = size
            && let Some(prev) = self.links.last_mut()
            && continues
            && prev.text
            && prev.target == link
            && prev.turned == turned
            && prev.quad.is_none()
            && quad.is_none()
            && if turned {
                turned_neighbours((prev.x0, prev.y0, prev.x1, prev.y1), (x0, y0, x1, y1), size)
            } else {
                (prev.y0 - y0).abs() < 0.5 && x0 - prev.x1 < size && prev.x0 - x1 < size
            }
        {
            (prev.x0, prev.y0) = (prev.x0.min(x0), prev.y0.min(y0));
            (prev.x1, prev.y1) = (prev.x1.max(x1), prev.y1.max(y1));
            self.last_link = Some(self.links.len() - 1);
            return;
        }
        if self.links.len() < 10_000 {
            self.links.push(LinkRect { x0, y0, x1, y1, quad, target: link.to_string(), turned, text: size.is_some(), tag: None, at: self.at });
            self.last_link = Some(self.links.len() - 1);
        }
    }

    /// Where a link goes, or `None` for a missing bookmark and for targets that stay plain text.
    fn link_target(&self, target: &str) -> Option<Target> {
        if let Some(name) = target.strip_prefix('#') {
            return self.bookmark(name).map(|(page, x, y)| Target::Destination(XyzDestination::new(page, Point::from_xy(x, y)).into()));
        }
        let url = target.trim();
        // Only web and mail links become URI actions: a script, `file:`, `data:` or UNC target
        // stays plain text, as in the HTML, Markdown and RTF exporters (a reader that follows a
        // UNC link sends the user's credentials to that host).
        doc4me_doc::link::is_web_or_mail_link(url).then(|| Target::Action(Action::Link(LinkAction::new(url.to_string()))))
    }

    /// Add a page's link annotation, in the structure tree too when the PDF is tagged.
    fn annotate(&mut self, page: &mut krilla::page::Page, (annotation, tag, at): PageLink) {
        if self.opts.tagged {
            let id = page.add_tagged_annotation(annotation);
            self.attach_link_annotation(tag, at, id);
        } else {
            page.add_annotation(annotation);
        }
    }

    /// Where a bookmark is: (output page, x, y) — the page and line its start lands on, which
    /// in a paragraph split across pages need not be the paragraph's first page.
    fn bookmark(&self, name: &str) -> Option<(usize, f32, f32)> {
        let marks = self.bookmarks.get_or_init(|| {
            let mut m = HashMap::new();
            for (n, pos) in self.doc.bookmarks() {
                m.entry(n).or_insert(pos);
            }
            m
        });
        let pos = marks.get(name)?.clone();
        if let Some(c) = self.lay.caret(&pos)
            && let Some((out, fit)) = self.out_index.get(&c.page)
        {
            // The left edge of the paragraph's piece on that page, at the top of the line.
            let x = self
                .lay
                .index
                .get(&(pos.story, pos.path.clone()))
                .into_iter()
                .flatten()
                .filter(|(pi, _)| *pi == c.page)
                .find_map(|(pi, ii)| match self.lay.pages.get(*pi).and_then(|p| p.items.get(*ii)) {
                    Some(Placed::Lines { x, .. }) => Some(*x),
                    _ => None,
                })
                .unwrap_or(c.x);
            let (x, y) = fit.point(x, c.top);
            return Some((*out, x, y));
        }
        self.locate(pos.story, &pos.path)
    }

    /// The first output page showing a paragraph, with the top of its first line.
    fn locate(&self, story: StoryRef, path: &DocPath) -> Option<(usize, f32, f32)> {
        let places = self.lay.index.get(&(story, path.clone()))?;
        for (pi, ii) in places {
            let Some((out, fit)) = self.out_index.get(pi) else { continue };
            let Some(page) = self.lay.pages.get(*pi) else { continue };
            let (x, y) = match page.items.get(*ii) {
                Some(Placed::Lines { x, y, .. }) => fit.point(*x, *y),
                _ => (0.0, 0.0),
            };
            return Some((*out, x, y));
        }
        None
    }

    fn annotations(&self, fit: Fit) -> Vec<PageLink> {
        let mut v = Vec::new();
        for l in &self.links {
            let ((x0, y0), (x1, y1)) = (fit.point(l.x0, l.y0), fit.point(l.x1, l.y1));
            let Some(rect) = krilla::geom::Rect::from_ltrb(x0, y0, x1, y1) else { continue };
            let Some(target) = self.link_target(&l.target) else { continue };
            let link = match l.quad {
                Some(q) => {
                    let q = q.map(|(x, y)| fit.point(x, y)).map(|(x, y)| Point::from_xy(x, y));
                    LinkAnnotation::new_with_quad_points(vec![krilla::geom::Quadrilateral(q)], target)
                }
                None => LinkAnnotation::new(rect, target),
            };
            v.push((Annotation::new_link(link, Some(l.target.clone())), l.tag, l.at));
        }
        v
    }

    /// The outline from body headings (outline levels 1–9) on the exported pages.
    fn outline(&self, pages: &[usize]) -> Option<Outline> {
        let mut flat: Vec<(u8, String, usize, f32, f32)> = Vec::new();
        for pi in pages {
            let (Some(page), Some((out, fit))) = (self.lay.pages.get(*pi), self.out_index.get(pi)) else { continue };
            for it in &page.items {
                let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, x, y, .. } = it else { continue };
                let Some(p) = self.doc.para(StoryRef::Body, path) else { continue };
                let Some(level) = self.doc.styles.resolve_para(&p.props).outline_level else { continue };
                // The heading starts at its first visible line, which a leading break puts on a
                // later page.
                let first = first_heading_line(para);
                if !(*l0..*l1).contains(&first) {
                    continue;
                }
                let (Some(line), Some(piece)) = (para.lines.get(first), para.lines.get(*l0)) else { continue };
                let text = self.title_text(p, para);
                if text.trim().is_empty() {
                    continue;
                }
                // With its number, as the page shows it; not a bullet.
                let number = para.label.as_ref().filter(|_| {
                    p.props
                        .numbering
                        .or(para.rp.numbering)
                        .and_then(|n| self.doc.numbering.level(n.num, n.level.min(8)))
                        .is_some_and(|level| !matches!(level.format, NumFormat::Bullet | NumFormat::None))
                });
                let title: String = number
                    .map_or("", |label| label.text.as_str())
                    .split_whitespace()
                    .chain(text.split_whitespace())
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(200)
                    .collect();
                let (x, y) = fit.point(*x, *y + line.top - piece.top);
                flat.push((level.min(8), title, *out, x, y));
            }
        }
        if flat.is_empty() {
            return None;
        }
        fn build(flat: &[(u8, String, usize, f32, f32)], i: &mut usize, level: u8) -> Vec<OutlineNode> {
            let mut out = Vec::new();
            while let Some((l, title, page, x, y)) = flat.get(*i) {
                if *l < level {
                    break;
                }
                *i += 1;
                let mut node = OutlineNode::new(title.clone(), XyzDestination::new(*page, Point::from_xy(*x, *y)));
                // Children: following entries with a deeper level.
                if flat.get(*i).is_some_and(|n| n.0 > *l) {
                    for c in build(flat, i, l + 1) {
                        node.push_child(c);
                    }
                }
                out.push(node);
            }
            out
        }
        let mut o = Outline::new();
        let mut i = 0;
        while i < flat.len() {
            let before = i;
            for n in build(&flat, &mut i, 0) {
                o.push_child(n);
            }
            if i == before {
                i += 1;
            }
        }
        Some(o)
    }

    /// A picture watermark, centred in the text area `body` at its watermark size, pale when
    /// washed out.
    fn watermark_picture(&mut self, s: &mut Surface, pic: &doc4me_doc::WatermarkPicture, body: Rect) {
        if !self.doc.media.contains_key(&pic.media) {
            return;
        }
        let (w, h) = pic.size_in(body.w, body.h);
        let (cx, cy) = (body.x + body.w / 2.0, body.y + body.h / 2.0);
        if !(cx.is_finite() && cy.is_finite()) {
            return;
        }
        self.picture(s, &Rect::new(cx - w / 2.0, cy - h / 2.0, w, h), &pic.media, &[0.0; 4], pic.alpha(), PicFx::default());
    }

    /// One shaped line of `text` in `face` at `size`, its baseline origin placed by `at`: as
    /// text when the font embeds, as outlines otherwise. `outline` also strokes the glyphs in
    /// that colour (bold drawn from a regular face).
    #[allow(clippy::too_many_arguments)]
    fn text_line(
        &mut self,
        s: &mut Surface,
        face: &doc4me_fonts::FaceRef,
        shaped: &[doc4me_fonts::ShapedGlyph],
        text: &str,
        size: f32,
        at: Transform,
        paint: Fill,
        outline: Option<(Rgb, f32)>,
    ) {
        let upem = face.upem.max(1.0) as f32;
        let font = self.font(face, false);
        if font.is_none() && !self.outlined.contains(&face.id()) {
            return;
        }
        let ends = cluster_ends(&shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), text.len());
        let glyphs: Vec<KrillaGlyph> = shaped
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let end = ends.get(i).copied().unwrap_or(text.len());
                let start = g.cluster.min(end);
                KrillaGlyph::new(
                    glyph_id(g.gid),
                    g.x_advance as f32 / upem,
                    g.x_offset as f32 / upem,
                    g.y_offset as f32 / upem,
                    0.0,
                    start..end,
                    None,
                )
            })
            .collect();
        s.push_transform(&at);
        s.set_stroke(outline.map(|(c, w)| Stroke { paint: rgb::Color::new(c.0, c.1, c.2).into(), width: w, ..Default::default() }));
        s.set_fill(Some(paint));
        match font {
            Some(font) => {
                s.draw_glyphs(Point::from_xy(0.0, 0.0), &glyphs, font, text, size, false);
            }
            None => {
                let k = size / upem;
                let mut x = 0.0;
                let mut pen = Vec::with_capacity(shaped.len());
                for g in shaped {
                    pen.push((g.gid, x + g.x_offset as f32 * k, -(g.y_offset as f32) * k));
                    x += g.x_advance as f32 * k;
                }
                if let Some(path) = glyph_outlines(face, size, &pen) {
                    s.draw_path(&path);
                }
            }
        }
        s.set_stroke(None);
        s.set_fill(None);
        s.pop();
    }

    /// The secrecy and urgency stamps, as the screen draws them.
    fn official_marks(&mut self, s: &mut Surface, marks: &doc4me_doc::OfficialMarks, page_h: f32, body: Rect) {
        use doc4me_doc::OfficialMarks;
        for (text, place) in marks.marks() {
            let text: String = text.chars().take(40).collect();
            let face = doc4me_fonts::word::resolve_weight_for_text(OfficialMarks::FONT, &text, true).face;
            let shaped = doc4me_fonts::shape(&face, &text, &[], |c| c);
            let size = OfficialMarks::SIZE;
            let width = shaped.iter().map(|g| g.x_advance as f32).sum::<f32>() * size / face.upem.max(1.0) as f32;
            if !width.is_finite() || width <= 0.0 {
                continue;
            }
            let (x, y) = OfficialMarks::origin(place, width, page_h.min(2000.0), (body.x, body.y, body.w, body.h));
            let outline = (face.weight < 600.0).then_some((OfficialMarks::COLOR, size * 0.03));
            self.text_line(s, &face, &shaped, &text, size, Transform::from_translate(x, y), fill(OfficialMarks::COLOR, 1.0), outline);
        }
    }

    /// The watermark text stretched over its box: its advance across the box's width, its em down
    /// the box's height with the em's foot (the font's descent below the baseline) on the box's
    /// bottom; the box centred on the margins (`area`, else the page) and, when diagonal, turned
    /// 45° counterclockwise.
    fn watermark(&mut self, s: &mut Surface, wm: &doc4me_doc::Watermark, w: f32, h: f32, area: Rect) {
        let r = doc4me_fonts::word::resolve_for_text(&wm.font, &wm.text);
        let face = r.face;
        let text: String = wm.text.chars().take(200).collect();
        let shaped = doc4me_fonts::shape(&face, &text, &[], |c| c);
        let upem = face.upem.max(1.0) as f32;
        let raw_w: f32 = shaped.iter().map(|g| g.x_advance as f32).sum::<f32>() / upem;
        if raw_w <= 0.0 || !raw_w.is_finite() {
            return;
        }
        let [bw, bh] = wm.frame(w, h);
        let size = bh.min(2000.0);
        let stretch = bw / (raw_w * size);
        let descent = (doc4me_fonts::word::line_metrics(&face).1 / face.upem.max(1.0)) as f32;
        let angle = if wm.diagonal { -std::f32::consts::FRAC_PI_4 } else { 0.0 };
        let (c, sn) = (angle.cos(), angle.sin());
        let (dx, dy) = (-bw / 2.0, bh / 2.0 - descent.clamp(0.0, 1.0) * bh);
        let (cx, cy) = if area.w > 0.0 && area.h > 0.0 { (area.x + area.w / 2.0, area.y + area.h / 2.0) } else { (w / 2.0, h.min(2000.0) / 2.0) };
        let font = self.font(&face, false);
        if font.is_none() && !self.outlined.contains(&face.id()) {
            return;
        }
        // Each glyph's text end in one pass: searching ahead from every glyph was quadratic in a
        // run of glyphs sharing a cluster (a letter with many combining marks; WordCraft #3692).
        let ends = cluster_ends(&shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), text.len());
        let glyphs: Vec<KrillaGlyph> = shaped
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let end = ends.get(i).copied().unwrap_or(text.len());
                let start = g.cluster.min(end);
                KrillaGlyph::new(
                    glyph_id(g.gid),
                    g.x_advance as f32 / upem,
                    g.x_offset as f32 / upem,
                    g.y_offset as f32 / upem,
                    0.0,
                    start..end,
                    None,
                )
            })
            .collect();
        s.push_transform(&Transform::from_row(c * stretch, sn * stretch, -sn, c, c * dx - sn * dy + cx, sn * dx + c * dy + cy));
        s.set_stroke(None);
        s.set_fill(Some(fill(wm.color, if wm.semitransparent { 0.5 } else { 1.0 })));
        match font {
            Some(font) => {
                s.draw_glyphs(Point::from_xy(0.0, 0.0), &glyphs, font, &text, size, false);
            }
            None => {
                let k = size / upem;
                let mut x = 0.0;
                let mut pen = Vec::with_capacity(shaped.len());
                for g in &shaped {
                    pen.push((g.gid, x + g.x_offset as f32 * k, -(g.y_offset as f32) * k));
                    x += g.x_advance as f32 * k;
                }
                if let Some(path) = glyph_outlines(&face, size, &pen) {
                    s.draw_path(&path);
                }
            }
        }
        s.set_fill(None);
        s.pop();
    }
}

/// Check a picture with the same vector and raster decoders as the PDF writer.
pub fn can_embed_picture(doc: &Document, key: &str) -> bool {
    picture_omission(doc, key).is_none()
}

/// Why the PDF writer omits a picture, using the same decoders as export.
pub fn picture_omission(doc: &Document, key: &str) -> Option<&'static str> {
    use doc4me_geom::picture::{Refusal, probe};
    let Some(bytes) = doc.media.get(key) else { return Some("missing") };
    if craft_metafile::is_metafile(bytes) && build_vector(bytes).is_some() || load_image(bytes, PicFx::default()).is_some() {
        return None;
    }
    let explicitly_unsupported = match probe(bytes) {
        Err(Refusal::Unsupported(_)) => true,
        Err(Refusal::NotAPicture) => {
            image::guess_format(bytes).is_ok()
                || key.rsplit_once('.').is_some_and(|(_, ext)| ["svg", "svgz", "heic", "heif"].iter().any(|svg| ext.eq_ignore_ascii_case(svg)))
        }
        _ => false,
    };
    Some(if explicitly_unsupported { "unsupported_format" } else { "undecodable" })
}

/// Whether a JPEG has four colour components (CMYK or YCCK), by its frame header (ITU-T T.81 §B.2.2).
fn is_ink_jpeg(data: &[u8]) -> bool {
    let mut at = 2usize;
    while let Some(&[0xFF, marker]) = data.get(at..at.saturating_add(2)) {
        match marker {
            0xFF => at = at.saturating_add(1),
            0x01 | 0xD0..=0xD7 => at = at.saturating_add(2),
            // The scan or the end comes only after the frame header.
            0xDA | 0xD9 => return false,
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => return data.get(at.saturating_add(9)) == Some(&4),
            _ => {
                let Some(&[hi, lo]) = data.get(at.saturating_add(2)..at.saturating_add(4)) else { return false };
                at = at.saturating_add(2).saturating_add(usize::from(u16::from_be_bytes([hi, lo])));
            }
        }
    }
    false
}

/// Decode a picture for embedding (validated with the `image` crate first, so a broken file
/// can't fail the whole export).
fn load_image(data: &Arc<Vec<u8>>, fx: PicFx) -> Option<Image> {
    load_image_within(data, fx, doc4me_geom::MAX_DECODED_BYTES)
}

/// [`load_image`] with an explicit RGBA byte budget (a small one in tests): the header's size is
/// checked before anything is allocated (WordCraft #1321).
fn load_image_within(data: &Arc<Vec<u8>>, fx: PicFx, budget: u64) -> Option<Image> {
    // One decoder for every picture: the header's size, the decoder's own working memory (a
    // progressive JPEG's coefficients) and the format (no TIFF with JPEG strips) are checked
    // against the budget before anything is allocated (WordCraft #3644, #3645).
    let probe = doc4me_geom::picture::probe(data).ok()?;
    let fmt = probe.format;
    if probe.width > MAX_IMAGE_SIDE || probe.height > MAX_IMAGE_SIDE {
        return None;
    }
    let dec = probe.decode(budget).ok()?;
    let (w, h) = (dec.width(), dec.height());
    if w == 0 || h == 0 || w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE {
        return None;
    }
    // A JPEG goes in as it is unless its pixels change. One in printing inks (CMYK) goes in as the
    // colours decoded from it: viewers disagree on whether its inks are stored inverted.
    if !fx.changes_pixels()
        && fmt == image::ImageFormat::Jpeg
        && matches!(dec.color(), image::ColorType::L8 | image::ColorType::Rgb8)
        && !is_ink_jpeg(data)
    {
        return Image::from_jpeg(data.clone().into(), true).ok();
    }
    let mut px = dec.to_rgba8().into_raw();
    fx.apply_rgba(&mut px);
    Some(Image::from_rgba8(px, w, h))
}

/// Where each glyph's text ends: the cluster (byte offset) of the first later glyph whose cluster
/// is past the glyph's own, else `len`. One backward pass keeping the later clusters that can
/// still be an answer, so a long run of glyphs sharing a cluster (combining marks) stays linear.
fn cluster_ends(clusters: &[usize], len: usize) -> Vec<usize> {
    let mut ends = vec![len; clusters.len()];
    // Later clusters, nearest last, each greater than every one nearer.
    let mut later: Vec<usize> = Vec::new();
    for (end, &c) in ends.iter_mut().zip(clusters).rev() {
        while later.last().is_some_and(|&n| n <= c) {
            later.pop();
        }
        *end = later.last().copied().unwrap_or(len);
        later.push(c);
    }
    ends
}

/// The glyphs written for each piece of `actual` (a byte range of the run's text and what it was
/// typed as). A piece whose glyphs aren't all together keeps the glyphs' own text.
fn actual_segments(glyphs: &[KrillaGlyph], actual: &[(std::ops::Range<usize>, String)]) -> Vec<(std::ops::Range<usize>, String)> {
    let mut segs: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
    let mut k = 0usize;
    for (i, g) in glyphs.iter().enumerate() {
        // Glyphs come in text order here (or in reverse), so the piece is near the last one.
        let holds = |k: usize| actual.get(k).is_some_and(|(r, _)| r.start <= g.text_range.start && g.text_range.end <= r.end);
        if !holds(k) {
            k = if holds(k + 1) { k + 1 } else { actual.partition_point(|(r, _)| r.end <= g.text_range.start) };
        }
        if !holds(k) {
            continue;
        }
        match segs.last_mut() {
            Some((gs, last)) if *last == k && gs.end == i => gs.end = i + 1,
            _ => segs.push((i..i + 1, k)),
        }
    }
    let mut seen = HashMap::new();
    for (_, k) in &segs {
        *seen.entry(*k).or_insert(0usize) += 1;
    }
    segs.into_iter().filter(|(_, k)| seen.get(k) == Some(&1)).filter_map(|(gs, k)| Some((gs, actual.get(k)?.1.clone()))).collect()
}

/// Bounded, forward-ordered ASCII word spans. Glyph ranges stay unchanged: readers that use
/// ToUnicode still see individual characters; ActualText-aware readers also retain positioned
/// words. Spaces/tabs stay outside spans, and complex or reversed clusters keep their own maps.
fn logical_word_spans(text: &str, glyphs: &[KrillaGlyph], nominal: impl Fn(u32) -> f32) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    if glyphs.len() < 2 || !glyphs.windows(2).all(|g| matches!(g, [a, b] if a.text_range.start <= b.text_range.start)) {
        return Vec::new();
    }
    let mut words = Vec::new();
    let mut start = None;
    for (i, b) in text.bytes().chain(std::iter::once(b' ')).enumerate() {
        if b.is_ascii_whitespace() {
            if let Some(a) = start.take()
                && i - a <= 128
                && text.get(a..i).is_some_and(str::is_ascii)
            {
                if words.len() >= glyphs.len() {
                    return Vec::new();
                }
                words.push(a..i);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    let mut spans: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> = Vec::new();
    let mut wi = 0;
    for (i, g) in glyphs.iter().enumerate() {
        while words.get(wi).is_some_and(|w| w.end <= g.text_range.start) {
            wi += 1;
        }
        if let Some(w) = words.get(wi).filter(|w| w.start <= g.text_range.start && g.text_range.end <= w.end) {
            if let Some((gs, _)) = spans.last_mut().filter(|(gs, word)| gs.end == i && word == w) {
                gs.end = i + 1;
            } else {
                spans.push((i..i + 1, w.clone()));
            }
        }
    }
    // Ordinary glyph advances need no replacement text. Only positioned expansion inside a
    // logical word can make readers invent spaces; inter-word spacing is deliberately excluded.
    spans.retain(|(gs, _)| {
        glyphs
            .get(gs.clone())
            .is_some_and(|word| word.windows(2).any(|pair| pair.first().is_some_and(|g| g.x_advance > nominal(g.glyph_id.to_u32()) + 0.001)))
    });
    spans
}

/// A leading page or column break can be placed separately from the heading.
fn first_heading_line(para: &doc4me_layout::para::ParaLayout) -> usize {
    para.lines
        .iter()
        .take_while(|line| {
            matches!(line.end, LineEnd::PageBreak | LineEnd::ColumnBreak)
                && para
                    .clusters
                    .get(line.c0..line.c1)
                    .is_some_and(|cs| cs.iter().all(|c| matches!(c.kind, ClKind::PageBreak | ClKind::ColumnBreak | ClKind::Marker)))
        })
        .count()
}

/// The order to write a paragraph's draws in: as given, except that the glyph runs of a line holding
/// right-to-left text go left to right as they appear. Layout gives a line's runs in reading order,
/// but PDF viewers read the runs as written and take them to be in visual order, as each run's own
/// glyphs are (`visual_order`): a right-to-left word in another face than the Latin around it came
/// out in the wrong place. A line's runs are the glyph draws one after another whose baselines are
/// within half a size of each other (a raised or lowered run stays on its line).
fn visual_text_order(draws: &[Draw]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..draws.len()).collect();
    let runs: Vec<(usize, f32, f32, f32, bool)> = draws
        .iter()
        .enumerate()
        .filter_map(|(i, d)| match d {
            Draw::Glyphs { glyphs, size, text, .. } => {
                let y = baseline(glyphs)?;
                let left = glyphs.iter().map(|g| g.1).fold(f32::INFINITY, f32::min);
                Some((i, y, *size, left, text.chars().any(doc4me_fonts::is_rtl)))
            }
            _ => None,
        })
        .collect();
    let mut start = 0;
    while start < runs.len() {
        let mut end = start + 1;
        while let (Some(a), Some(b)) = (runs.get(end - 1), runs.get(end))
            && (a.1 - b.1).abs() < a.2.max(b.2) / 2.0
        {
            end += 1;
        }
        if let Some(line) = runs.get(start..end)
            && line.iter().any(|r| r.4)
        {
            let mut sorted = line.to_vec();
            sorted.sort_by(|a, b| a.3.total_cmp(&b.3));
            for (slot, run) in line.iter().zip(&sorted) {
                if let Some(o) = order.get_mut(slot.0) {
                    *o = run.0;
                }
            }
        }
        start = end;
    }
    order
}

#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_metafile;
