//! Drawing rules the page renderer and the PDF export share for metafile pictures and picture
//! crops, so the two outputs draw the same file the same way: pens, pattern averages and how the
//! file's text runs are shaped and placed.

use std::collections::{BTreeMap, HashMap};

use doc4me_fonts::ShapedGlyph;

/// Most dashes and gaps one metafile stroke is split into. A path that a pen's pattern would split
/// into more draws solid.
pub const MAX_METAFILE_DASHES: f64 = 100_000.0;

/// The crop sides a picture is drawn with: each side of `crop` (left, top, right, bottom fractions
/// of the source) at least 0. A negative side draws as no crop, not as padding around the source.
pub fn crop_sides(crop: [f32; 4]) -> [f32; 4] {
    crop.map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 })
}

/// The part of a picture's source that `crop` keeps, as fractions of the source: [left, top,
/// width, height] (`craft_metafile::crop_window` of [`crop_sides`]).
pub fn crop_window(crop: [f32; 4]) -> [f64; 4] {
    craft_metafile::crop_window(crop_sides(crop))
}

/// The miter limit a metafile pen is drawn with: its own when it is finite and at least 1,
/// otherwise 10.
pub fn metafile_miter_limit(limit: f32) -> f32 {
    if limit.is_finite() && limit >= 1.0 { limit } else { 10.0 }
}

/// The dash lengths (page points) a metafile pen draws a path `length` points long with, or None
/// for a solid line. `dash` is the placed pen's pattern (`craft_metafile::LineStyle::dash`, page
/// points) and `pixel` is one output pixel in points.
///
/// A cosmetic pen (`cosmetic`: width 0) has its pattern scaled so that its shortest dash or gap is
/// one pixel, at any zoom. A pattern with a negative or non-finite length draws solid, and so does
/// one whose period is shorter than a pixel or that would split the path into more than
/// [`MAX_METAFILE_DASHES`] dashes and gaps.
pub fn metafile_dashes(dash: &[f32], cosmetic: bool, pixel: f64, length: f64) -> Option<Vec<f64>> {
    if dash.is_empty() || !pixel.is_finite() || pixel <= 0.0 {
        return None;
    }
    let mut out: Vec<f64> = dash.iter().map(|d| f64::from(*d)).collect();
    if !out.iter().all(|d| d.is_finite() && *d >= 0.0) {
        return None;
    }
    if cosmetic {
        let shortest = out.iter().copied().filter(|d| *d > 0.0).fold(f64::INFINITY, f64::min);
        if !shortest.is_finite() {
            return None;
        }
        let k = pixel / shortest;
        out.iter_mut().for_each(|d| *d *= k);
    }
    let period: f64 = out.iter().sum();
    if !period.is_finite() || period < pixel {
        return None;
    }
    // Each length of the pattern starts a new dash or gap.
    let pieces = out.len() as f64 * if length.is_finite() { length.max(0.0) / period } else { f64::INFINITY };
    (pieces <= MAX_METAFILE_DASHES).then_some(out)
}

/// The alpha-weighted average color of straight RGBA pixels (transparent when there are none): a
/// metafile pattern fill whose tile is too small to show is filled with it.
pub fn metafile_average_color(px: &[u8]) -> [u8; 4] {
    let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for p in px.as_chunks::<4>().0 {
        let w = u64::from(p[3]);
        r += u64::from(p[0]) * w;
        g += u64::from(p[1]) * w;
        b += u64::from(p[2]) * w;
        a += w;
        n += 1;
    }
    if a == 0 || n == 0 {
        return [0; 4];
    }
    [(r / a) as u8, (g / a) as u8, (b / a) as u8, (a / n) as u8]
}

/// True when the EMF holds EMF+ records (an "EMF+ dual" file from GDI+): Word plays those, and
/// GDI+ draws their text as outlines, so it is no text in Word's PDF (a chemistry editor's
/// figures), where a plain EMF's text runs are text (a gel picture's labels).
pub fn has_emf_plus(bytes: &[u8]) -> bool {
    if craft_metafile::sniff(bytes) != Some(craft_metafile::Kind::Emf) {
        return false;
    }
    let u32_at = |off: usize| bytes.get(off..).and_then(|b| b.first_chunk::<4>()).map(|b| u32::from_le_bytes(*b));
    let mut off = 0usize;
    for _ in 0..MAX_EMF_RECORDS {
        let (Some(typ), Some(size)) = (u32_at(off), off.checked_add(4).and_then(u32_at)) else { return false };
        // EMR_COMMENT whose data starts with the "EMF+" identifier.
        if typ == 70 && bytes.get(off.saturating_add(12)..).is_some_and(|b| b.starts_with(b"EMF+")) {
            return true;
        }
        // EMR_EOF, or a record too short to be one.
        if typ == 14 || size < 8 {
            return false;
        }
        let Some(next) = off.checked_add(size as usize) else { return false };
        off = next;
    }
    false
}

/// Records looked at for EMF+ ones.
const MAX_EMF_RECORDS: usize = 200_000;

/// How a metafile text run is shaped for output, as the PDF export and the page raster both do.
/// Known symbol encodings use their Unicode equivalents when the named font cannot draw its
/// codes. Clusters still address the original text, preserving WMF character advances.
pub fn metafile_text_run(t: &craft_metafile::Text) -> MetafileTextRun {
    let family = t.font.family.trim();
    let family = if family.is_empty() { METAFILE_DEFAULT_FONT } else { family };
    let bold = t.font.weight >= 600;
    let db = doc4me_fonts::FontDb::global();
    let resolved = doc4me_fonts::word::resolve(family, bold, t.font.italic);
    let mut face = resolved.face;
    let encoded = doc4me_doc::symbol_fonts::is_symbol_font(family)
        && (t.font.charset == craft_metafile::SYMBOL_CHARSET || t.text.chars().any(|c| matches!(c, '\u{F020}'..='\u{F0FF}')));
    let single = |face: doc4me_fonts::FaceRef, glyphs: Vec<ShapedGlyph>| MetafileTextRun {
        face,
        spans: vec![MetafileTextSpan { face, glyphs }],
        synth_bold: resolved.synth_bold,
        synth_italic: resolved.synth_italic,
    };
    // Characters the font lacks (Thai in a figure set in Arial) take a font that has them, as
    // Windows links fonts: the spans below.
    if !encoded && (t.text.chars().all(|c| face.covers(c)) || t.text.is_empty()) {
        return single(face, doc4me_fonts::shape(&face, &t.text, &[], |c| c));
    }
    let unicode = |c| doc4me_doc::symbol_fonts::symbol_char(family, c).unwrap_or(c);
    let private = |c| matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{10FFFF}');
    let missing_private = |c| private(unicode(c)) && (resolved.substituted || !resolved.face.covers(c));
    let own = |c| if !resolved.substituted && resolved.face.covers(c) { c } else { unicode(c) };
    if t.text.chars().all(|c| !missing_private(c) && face.covers(own(c))) {
        return single(face, doc4me_fonts::shape(&face, &t.text, &[], own));
    }
    let shown: Vec<char> = t.text.chars().map(unicode).filter(|c| !private(*c)).collect();
    // A named font's own encoded glyph must not be translated or moved to another
    // face, even when that code also has a public Unicode equivalent. Unmapped
    // codes without an owned glyph must not prevent fallback for recognized ones.
    let owns_codes = !resolved.substituted
        && t.text.chars().any(|c| resolved.face.covers(c) && (private(c) || doc4me_doc::symbol_fonts::symbol_char(family, c).is_some()));
    if encoded && !shown.is_empty() && !owns_codes {
        if shown.iter().all(|c| face.covers(*c)) {
            return single(face, shape_metafile_symbols(face, &t.text, unicode, |c| private(unicode(c))));
        }
        if let Some(fallback) =
            shown.first().and_then(|c| db.fallback_styled(*c, face.id(), bold, t.font.italic)).filter(|f| shown.iter().all(|c| f.covers(*c)))
        {
            face = doc4me_fonts::FaceRef::of(&fallback);
            return single(face, shape_metafile_symbols(face, &t.text, unicode, |c| private(unicode(c))));
        }
    }
    // Preserve owned codes in the named face, but resolve recognized uncovered characters
    // independently. Unknown private codes stay missing rather than borrowing an unrelated icon.
    let mut spans = Vec::new();
    let mut choices = HashMap::new();
    let (mut start, mut current) = (0, face);
    let append = |spans: &mut Vec<MetafileTextSpan>, start, end, selected: doc4me_fonts::FaceRef| {
        if let Some(text) = t.text.get(start..end) {
            let named = selected.id() == face.id();
            let mut glyphs = shape_metafile_symbols(
                selected,
                text,
                |c| if named { own(c) } else { unicode(c) },
                |c| if named { missing_private(c) } else { private(unicode(c)) },
            );
            for glyph in &mut glyphs {
                glyph.cluster += start;
            }
            spans.push(MetafileTextSpan { face: selected, glyphs });
        }
    };
    for (offset, c) in t.text.char_indices() {
        let selected = if crate::para::is_mark(c) && offset > start && current.covers(own(c)) {
            // A mark is drawn with the letter it belongs to.
            current
        } else if missing_private(c) || face.covers(own(c)) {
            face
        } else {
            *choices.entry(unicode(c)).or_insert_with(|| {
                db.fallback_styled(unicode(c), face.id(), bold, t.font.italic).map_or(face, |fallback| doc4me_fonts::FaceRef::of(&fallback))
            })
        };
        if offset > start && selected.id() != current.id() {
            append(&mut spans, start, offset, current);
            start = offset;
        }
        current = selected;
    }
    append(&mut spans, start, t.text.len(), current);
    MetafileTextRun { face, spans, synth_bold: resolved.synth_bold, synth_italic: resolved.synth_italic }
}

/// A shaped metafile record, retaining the record's metrics and each span's actual font.
pub struct MetafileTextRun {
    /// The font whose metrics determine the record's em size, alignment and background cells.
    pub face: doc4me_fonts::FaceRef,
    /// Contiguous shaped spans, with clusters in the original record's byte coordinates.
    pub spans: Vec<MetafileTextSpan>,
    /// The font has no bold (italic) of its own: the glyphs are thickened (slanted) when drawn.
    pub synth_bold: bool,
    pub synth_italic: bool,
}

/// Contiguous glyphs drawn by one face in a metafile record.
pub struct MetafileTextSpan {
    /// The actual face that owns these glyph ids and their font-unit metrics.
    pub face: doc4me_fonts::FaceRef,
    /// Shaped glyphs with original text clusters and this face's native font-unit advances.
    pub glyphs: Vec<ShapedGlyph>,
}

impl MetafileTextRun {
    /// Each glyph and the font that owns its id, in the record's drawing order.
    pub fn glyphs(&self) -> impl Iterator<Item = (doc4me_fonts::FaceRef, &ShapedGlyph)> {
        self.spans.iter().flat_map(|span| span.glyphs.iter().map(move |glyph| (span.face, glyph)))
    }

    /// Place all spans together, normalizing their font units without changing WMF advances.
    pub fn layout(&self, t: &craft_metafile::Text) -> Option<MetafileTextLayout> {
        let upem = if self.face.upem.is_finite() && self.face.upem > 0.0 { self.face.upem } else { 1000.0 };
        let glyphs: Vec<_> = self
            .glyphs()
            .map(|(face, g)| {
                let scale = upem / face.upem.max(1.0);
                (g.cluster, f64::from(g.x_advance) * scale, f64::from(g.x_offset) * scale, f64::from(g.y_offset) * scale)
            })
            .collect();
        layout_metafile_text(t, upem, self.face.ascent, self.face.descent, &glyphs)
    }
}

/// Shape the recognized spans without exposing unknown private-use codes to a
/// substitute's cmap or substitutions: a glyph there could be an unrelated icon.
fn shape_metafile_symbols(face: doc4me_fonts::FaceRef, text: &str, shown: impl Fn(char) -> char, missing: impl Fn(char) -> bool) -> Vec<ShapedGlyph> {
    let mut out = Vec::new();
    let append = |out: &mut Vec<ShapedGlyph>, start, end| {
        if let Some(span) = text.get(start..end) {
            for mut glyph in doc4me_fonts::shape(&face, span, &[], &shown) {
                glyph.cluster += start;
                out.push(glyph);
            }
        }
    };
    let mut start = 0;
    for (offset, c) in text.char_indices() {
        if missing(c) {
            append(&mut out, start, offset);
            out.push(ShapedGlyph { gid: 0, cluster: offset, x_advance: face.advance(0).round() as i32, x_offset: 0, y_offset: 0 });
            start = offset + c.len_utf8();
        }
    }
    append(&mut out, start, text.len());
    out
}

/// The characters a metafile picture's text draws as an empty box (glyphs `lacking` accepts, by id),
/// with how often: what strict export reports of the picture. Nothing for bytes that are no metafile
/// or do not parse: none of it is drawn.
pub fn metafile_missing_chars(bytes: &[u8], lacking: impl Fn(u32) -> bool) -> BTreeMap<char, u64> {
    let mut out = BTreeMap::new();
    if !craft_metafile::is_metafile(bytes) {
        return out;
    }
    let Ok(pic) = craft_metafile::parse(bytes) else { return out };
    if !pic.has_size() {
        return out;
    }
    for item in &pic.items {
        let craft_metafile::Item::Text(t) = item else { continue };
        let run = metafile_text_run(t);
        if run.layout(t).is_none() {
            continue;
        }
        for (_, g) in run.glyphs().filter(|(_, g)| lacking(g.gid)) {
            if let Some(c) = t.text.get(g.cluster..).and_then(|s| s.chars().next()).filter(|c| !c.is_control() && !c.is_whitespace()) {
                *out.entry(c).or_default() += 1;
            }
        }
    }
    out
}

/// The face a metafile font with no face name is drawn in.
const METAFILE_DEFAULT_FONT: &str = "Arial";
/// The cell height (text units) of a metafile font whose height is 0, the file's default size.
const METAFILE_DEFAULT_HEIGHT: f64 = 16.0;

/// A metafile text run laid out with a font's metrics: the em size (text units), the baseline's y
/// and each glyph's (x, y), alignment included, in the run's text space (see
/// `craft_metafile::Text::transform`).
pub struct MetafileTextLayout {
    pub em: f64,
    pub baseline: f64,
    pub glyphs: Vec<(f64, f64)>,
    /// The rectangle of the character cells (x0, y0, x1, y1): from the leftmost to the rightmost
    /// pen position of the run, the font's ascent above the baseline and its descent below. An
    /// opaque background fills it.
    pub cell: [f64; 4],
}

/// Lays out the shaped glyphs of `t`, given as (cluster byte offset, x advance, x offset, y offset)
/// in font units of a font with `upem` units per em, `ascent` above and `descent` below the
/// baseline. The font height is the em size when negative and the cell height (ascent plus
/// descent) when positive. The per-character advances `dx` place each cluster when there is one
/// per character. None when the size is not finite and positive.
pub fn layout_metafile_text(
    t: &craft_metafile::Text,
    upem: f64,
    ascent: f64,
    descent: f64,
    glyphs: &[(usize, f64, f64, f64)],
) -> Option<MetafileTextLayout> {
    let upem = if upem.is_finite() && upem > 0.0 { upem } else { 1000.0 };
    let height = if t.font.height == 0.0 { METAFILE_DEFAULT_HEIGHT } else { f64::from(t.font.height) };
    let cell = ascent + descent;
    let em = if height > 0.0 && cell.is_finite() && cell > 0.0 { height * upem / cell } else { height.abs() };
    if !em.is_finite() || em <= 0.0 {
        return None;
    }
    let k = em / upem;
    let starts: Vec<usize> = t.text.char_indices().map(|(i, _)| i).collect();
    let dx = (t.dx.len() == starts.len() && !starts.is_empty()).then(|| {
        let mut cum = Vec::with_capacity(t.dx.len() + 1);
        let mut x = 0.0;
        cum.push(x);
        for d in &t.dx {
            x += f64::from(*d);
            cum.push(x);
        }
        cum
    });
    let mut out = Vec::with_capacity(glyphs.len());
    let (mut pen, mut cluster_pen, mut last) = (0.0, 0.0, None);
    // The leftmost and rightmost pen positions: advances can move backward.
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for &(cluster, adv, xo, yo) in glyphs {
        let ci = starts.partition_point(|&b| b <= cluster).saturating_sub(1);
        if last != Some(ci) {
            cluster_pen = pen;
            last = Some(ci);
        }
        let x = match &dx {
            Some(cum) => cum.get(ci).copied().unwrap_or(0.0) + pen - cluster_pen,
            None => pen,
        };
        out.push((x + xo * k, -yo * k));
        pen += adv * k;
        (lo, hi) = (lo.min(pen), hi.max(pen));
    }
    if let Some(cum) = &dx {
        (lo, hi) = cum.iter().fold((0.0f64, 0.0f64), |(l, h), x| (l.min(*x), h.max(*x)));
    }
    let width = dx.as_ref().and_then(|c| c.last().copied()).unwrap_or(pen);
    let hoff = match t.h_align {
        craft_metafile::HAlign::Left => 0.0,
        craft_metafile::HAlign::Center => -width / 2.0,
        craft_metafile::HAlign::Right => -width,
    };
    let baseline = match t.v_align {
        craft_metafile::VAlign::Top => ascent * k,
        craft_metafile::VAlign::Baseline => 0.0,
        craft_metafile::VAlign::Bottom => -descent * k,
    };
    let glyphs = out.into_iter().map(|(x, y)| (x + hoff, y + baseline)).collect();
    let cell = [hoff + lo, baseline - ascent * k, hoff + hi, baseline + descent * k];
    Some(MetafileTextLayout { em, baseline, glyphs, cell })
}
