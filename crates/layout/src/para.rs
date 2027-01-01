//! Paragraph layout: resolve runs, shape them into clusters, break lines (first-fit, as word
//! processors do), place tabs, list labels and alignment.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

use doc4me_doc::math::MathJc;
use doc4me_doc::numbering::{Level, LevelSuffix};
use doc4me_doc::para::{COLUMN_BREAK, InlineObject, LINE_BREAK, NoteKind, OBJ, PAGE_BREAK, PTabAlign, PTabBase, RubyAlign, SOFT_HYPHEN, WrapText};
use doc4me_doc::props::{Align, BreakClear, CharProps, LineSpacing, ParaProps, TabAlign, TabLeader, TabStop};
use doc4me_doc::resolve::{ResolvedChar, ResolvedPara};
use doc4me_doc::{Document, Paragraph};
use doc4me_fonts::FaceRef;
use doc4me_fonts::ShapeContext;

use crate::NumeralMode;
use crate::fields::{FIELD_SHADING, FieldCtx, field_code_text, field_text_on, reference_link};

/// A face at a size with the formatting needed to draw it.
#[derive(Clone, Debug)]
pub struct StyleRun {
    pub face: FaceRef,
    pub size: f32,
    pub synth_bold: bool,
    pub synth_italic: bool,
    /// The requested family was missing, including when its DOCX `w:altName` was used.
    pub substituted: bool,
    pub rc: Arc<ResolvedChar>,
    /// Line ascent/descent at this size, points.
    pub ascent: f32,
    pub descent: f32,
    /// Baseline shift (superscript etc.), points, positive up.
    pub shift: f32,
    /// The face's glyphs are drawn this much smaller or larger than `size` (1 but for a
    /// substitute standing in for another font, [`StyleRun::fit`]).
    pub glyph_scale: f32,
    /// Metric adjustments for a substitute: full Thai fitting, or measured Latin advances
    /// with the substitute's line metrics retained ([`doc4me_fonts::word::metric_fit`]).
    pub fit: Option<doc4me_fonts::word::MetricFit>,
}

impl StyleRun {
    /// How much larger the full size of a superscript or subscript is than the size it is drawn
    /// at; `None` for other text, and for Word 2010's higher Calibri superscripts, which do make
    /// their line taller.
    fn full_size(&self) -> Option<f32> {
        let draw = self.rc.draw_size();
        let plain = self.rc.vert_align == doc4me_doc::props::VertAlign::Baseline || (self.shift - self.rc.baseline_shift()).abs() > 0.001;
        (!plain && draw > 0.0).then(|| self.rc.size / draw)
    }

    /// How far a paragraph mark alone on its line reaches above and below the baseline: moved up or
    /// down with a raised or lowered one (`w:position`), as text is.
    fn mark_extent(&self) -> (f32, f32) {
        let rise = doc4me_geom::finite(self.rc.position);
        ((self.ascent + rise).max(0.0), (self.descent - rise).max(0.0))
    }

    /// The size the face's glyphs are drawn at.
    pub fn glyph_size(&self) -> f32 {
        self.size * self.glyph_scale
    }
}

/// A positioned glyph inside its cluster.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub gid: u32,
    /// Offset from the cluster's x, points.
    pub dx: f32,
    pub dy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClKind {
    Text,
    Space,
    Tab,
    LineBreak,
    PageBreak,
    ColumnBreak,
    /// Inline object with its index in `Paragraph::objects`.
    Object(usize),
    /// Zero-width marker (bookmark, comment anchor) or hidden text.
    Marker,
}

/// The smallest unit of layout: a grapheme cluster (or object, tab, break).
#[derive(Clone, Debug)]
pub struct Cluster {
    pub start: usize,
    pub end: usize,
    pub adv: f32,
    pub kind: ClKind,
    /// Index into `ParaLayout::styles`.
    pub style: u32,
    /// Glyph range in `ParaLayout::glyphs`.
    pub g0: u32,
    pub g1: u32,
    /// A line may break after this cluster.
    pub break_after: bool,
    /// Height above the baseline for objects (images), points.
    pub obj_h: f32,
    /// Depth below the baseline for objects (equations), points. A drawing's is how far its run's
    /// position lowers it (negative: raises it), its `obj_h` staying its height.
    pub obj_d: f32,
    /// The cluster is a decimal separator (decimal tabs align on it).
    pub dot: bool,
    /// Text that is only white space other than a plain space (an en space, U+2002): it
    /// doesn't make a line taller when it trails the line's last text, like a space.
    pub blank: bool,
    /// The kerning between this cluster and the next (part of `adv`, usually negative): a line
    /// that ends between them lays the cluster out without it.
    pub kern: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    /// Wrapped (or last line).
    Wrap,
    LineBreak,
    PageBreak,
    ColumnBreak,
    /// End of paragraph.
    Para,
}

/// A laid-out line. Coordinates are relative to the paragraph's content box: x from the
/// column's left edge, y from the top of the first line.
#[derive(Clone, Debug)]
pub struct Line {
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    /// Descent below the baseline without the leading added by line spacing.
    pub text_desc: f32,
    /// How far a caret on the line reaches above and below the baseline: its text and pictures,
    /// without the extra room of the line spacing.
    pub caret: (f32, f32),
    /// Cluster index range.
    pub c0: usize,
    pub c1: usize,
    /// x of each cluster in the line, plus the end x (len = c1 - c0 + 1).
    pub xs: Vec<f32>,
    /// For tab clusters: the leader to draw across them.
    pub leaders: Vec<(usize, TabLeader)>,
    pub end: LineEnd,
    /// Byte range of the paragraph covered by the line.
    pub start: usize,
    pub stop: usize,
    /// Left and right edges available to the line.
    pub left: f32,
    pub right: f32,
    /// The line ends at a hyphenation point: (style, glyph, advance) of the hyphen drawn there.
    pub hyphen: Option<(u32, u32, f32)>,
    /// The text continues the previous line's row on the far side of a floating object (same top
    /// and height): one row, two lines. Row counts (line numbers, keeping rows on one page) skip it.
    pub beside: bool,
    /// Bidirectional lines (right-to-left text, or any line of a right-to-left paragraph): each
    /// cluster's visual box, in cluster order (len = c1 - c0), after the Unicode Bidirectional
    /// Algorithm reordered the line. Empty for plain left-to-right lines, whose clusters sit at
    /// `xs`. Read cluster geometry through [`Line::cl_left`] and friends, which handle both.
    pub vis: Vec<VisCl>,
    /// The paragraph reads right to left (its start edge is on the right).
    pub rtl: bool,
}

/// Where a cluster of a bidirectional line is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisCl {
    /// Left edge and width, points (paragraph coordinates, like `Line::xs`).
    pub x: f32,
    pub w: f32,
    /// Embedding level after rule L1 of UAX #9 (odd = right to left).
    pub level: u8,
}

impl VisCl {
    pub fn is_rtl(&self) -> bool {
        self.level % 2 == 1
    }
    /// The edge a caret before this cluster sits at (right edge of right-to-left text).
    pub fn leading(&self) -> f32 {
        if self.is_rtl() { self.x + self.w } else { self.x }
    }
    /// The edge a caret after this cluster sits at.
    pub fn trailing(&self) -> f32 {
        if self.is_rtl() { self.x } else { self.x + self.w }
    }
}

/// Width of a paragraph mark's box, points: what a selection running past the paragraph's end
/// highlights, and how much room the mark takes for assistive technology.
pub const PARA_MARK_WIDTH: f32 = 5.0;

impl Cluster {
    /// The baseline a drawing stands on in a line whose text's is `base`: raised or lowered with
    /// its run, but never with its top below the line's (Word).
    pub fn object_base(&self, base: f32) -> f32 {
        base + self.obj_d.min(self.obj_h)
    }
}

impl Line {
    /// Height needed at a page margin: multiple spacing's trailing leading may extend below
    /// it while the glyphs fit. Callers keep full boxes above notes and an intrusive footer.
    pub(crate) fn fit_height(&self, spacing: LineSpacing, margin_leading: bool) -> f32 {
        match spacing {
            LineSpacing::Multiple(m) if m > 1.0 && margin_leading => (self.baseline - self.top + self.text_desc).max(0.0).min(self.height.max(0.0)),
            _ => self.height,
        }
    }

    /// Left edge of cluster `k` (a paragraph cluster index on this line).
    pub fn cl_left(&self, k: usize) -> Option<f32> {
        let i = k.checked_sub(self.c0)?;
        if self.vis.is_empty() { self.xs.get(i).copied() } else { self.vis.get(i).map(|v| v.x) }
    }
    /// Right edge of cluster `k`.
    pub fn cl_right(&self, k: usize) -> Option<f32> {
        let i = k.checked_sub(self.c0)?;
        if self.vis.is_empty() { self.xs.get(i + 1).copied() } else { self.vis.get(i).map(|v| v.x + v.w) }
    }
    /// Is cluster `k` right-to-left text?
    pub fn cl_rtl(&self, k: usize) -> bool {
        k.checked_sub(self.c0).and_then(|i| self.vis.get(i)).is_some_and(VisCl::is_rtl)
    }
    /// Caret x after the line's last cluster (its logical end), hyphen included.
    pub fn end_x(&self) -> f32 {
        let h = self.hyphen.map_or(0.0, |h| h.2);
        match self.vis.last() {
            Some(v) if v.is_rtl() => v.x - h,
            Some(v) => v.x + v.w + h,
            None => self.xs.last().copied().unwrap_or(self.left),
        }
    }
    /// x of the line's visual end for the paragraph's direction, where its paragraph mark goes:
    /// the right edge of the rightmost cluster in a left-to-right paragraph, the left edge of the
    /// leftmost in a right-to-left one. Differs from [`Line::end_x`] when the logically last text
    /// runs the other way (Hebrew ending a left-to-right paragraph, Latin ending a right-to-left one).
    pub fn visual_end_x(&self) -> f32 {
        let end = self.end_x();
        if self.rtl { self.vis.iter().map(|v| v.x).fold(end, f32::min) } else { self.vis.iter().map(|v| v.x + v.w).fold(end, f32::max) }
    }
    /// The box of the mark ending the line (its paragraph mark or line break) as its left edge and
    /// width: [`PARA_MARK_WIDTH`] at the line's visual end, past the text in a left-to-right
    /// paragraph and before it in a right-to-left one.
    pub fn mark_box(&self) -> (f32, f32) {
        let x = self.visual_end_x();
        (if self.rtl { x - PARA_MARK_WIDTH } else { x }, PARA_MARK_WIDTH)
    }
    /// x where the hyphen of a hyphenated line (advance `adv`) is drawn.
    pub fn hyphen_x(&self, adv: f32) -> f32 {
        match self.vis.last() {
            Some(v) if v.is_rtl() => v.x - adv,
            Some(v) => v.x + v.w,
            None => self.xs.last().copied().unwrap_or(0.0) - adv,
        }
    }
    /// Visual extents, left to right, of clusters `k0..k1`: one span on a left-to-right line,
    /// possibly several where bidirectional text splits a logical range.
    pub fn spans(&self, k0: usize, k1: usize) -> Vec<(f32, f32)> {
        let (k0, k1) = (k0.max(self.c0), k1.min(self.c1));
        if k0 >= k1 {
            return Vec::new();
        }
        if self.vis.is_empty() {
            return match (self.cl_left(k0), self.cl_left(k1).or_else(|| self.xs.last().copied())) {
                (Some(a), Some(b)) => vec![(a, b)],
                _ => Vec::new(),
            };
        }
        let mut boxes: Vec<(f32, f32)> =
            self.vis.get(k0 - self.c0..k1 - self.c0).unwrap_or(&[]).iter().filter(|v| v.w > 0.0).map(|v| (v.x, v.x + v.w)).collect();
        boxes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f32, f32)> = Vec::new();
        for (a, b) in boxes {
            match out.last_mut() {
                Some(last) if a <= last.1 + 0.01 => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }
}

/// The list label drawn on the first line.
#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    /// Style of the label's last run (the suffix space and the bidi tests measure with it).
    pub style: u32,
    pub glyphs: Vec<Glyph>,
    /// Font runs over `glyphs`, in drawing order: font fallback can split a label ("1、" takes
    /// the digit from the Latin face and the comma from a CJK one), and each glyph id only means
    /// something in the face it was shaped with.
    pub runs: Vec<LabelRun>,
    pub x: f32,
    pub width: f32,
    /// Where the text after the label starts, from the line's start edge and before the paragraph's
    /// alignment moves it: past the label's own alignment and its tab or space.
    pub(crate) text_x: f32,
}

/// Ruby text laid out over its base text's cluster.
#[derive(Clone, Debug)]
pub struct RubyLayout {
    /// The base text's cluster (the one cluster standing for an [`InlineObject::Ruby`]).
    pub cluster: usize,
    /// Glyphs with their style (index into `ParaLayout::styles`); `dx` is from the cluster's left
    /// edge.
    pub glyphs: Vec<(u32, Glyph)>,
    /// The ruby text and each glyph's byte range in it.
    pub text: String,
    pub ranges: Vec<std::ops::Range<usize>>,
    /// The ruby's baseline above the base text's, points.
    pub raise: f32,
}

/// The character drawn for `c` in a run formatted `rc`: its capital in All Caps, and in Small Caps
/// for a small letter.
pub(crate) fn caps_char(rc: &ResolvedChar, c: char) -> char {
    if rc.caps || (rc.small_caps && c.is_lowercase()) { c.to_uppercase().next().unwrap_or(c) } else { c }
}

/// Appends the text drawn for `c` in a run formatted `rc`: like [`caps_char`], but with a letter's
/// full capital, which can be several characters (ß → SS).
pub(crate) fn push_caps(rc: &ResolvedChar, c: char, out: &mut String) {
    if rc.caps || (rc.small_caps && c.is_lowercase()) { out.extend(c.to_uppercase()) } else { out.push(c) }
}

/// One font run of a list label.
#[derive(Clone, Debug)]
pub struct LabelRun {
    /// Index into `ParaLayout::styles`.
    pub style: u32,
    /// Glyph range in `Label::glyphs`.
    pub glyphs: std::ops::Range<usize>,
    /// The run's characters (for the PDF text layer).
    pub text: String,
}

/// A laid-out paragraph.
#[derive(Clone, Debug)]
pub struct ParaLayout {
    pub rp: ResolvedPara,
    /// Fonts the shown text and list label use that aren't installed, with the faces drawn instead.
    pub substituted: Vec<(String, FaceRef)>,
    pub styles: Vec<StyleRun>,
    pub glyphs: Vec<Glyph>,
    pub clusters: Vec<Cluster>,
    pub lines: Vec<Line>,
    /// The paragraph mark's style (an index into `styles`).
    pub(crate) mark_style: u32,
    /// Its first line shares the last line of the paragraph before it (see [`ParaEnv::joined`]).
    pub joined: bool,
    /// The height rows are tried at beside floating objects.
    pub(crate) row_est: f32,
    pub label: Option<Label>,
    /// Sum of line heights (without space before/after).
    pub height: f32,
    /// The width it was laid out in: its column's, cell's or text box's.
    pub width: f32,
    pub text_len: usize,
    /// Paragraph contains fields whose text depends on the page.
    pub has_page_fields: bool,
    /// Note references (part id) in this paragraph, by cluster index.
    pub notes: Vec<(usize, u32)>,
    /// Proofing issues: (byte start, byte end, grammar?).
    pub issues: Vec<(usize, usize, bool)>,
    /// Drop cap: (clusters at the start that form it, lines it drops, width with its gap).
    pub drop_cap: Option<(usize, u8, f32)>,
    /// Clusters after which the line may break with a hyphen (soft hyphens, auto hyphenation), sorted.
    pub hyph_after: Vec<u32>,
    /// By cluster: whether a justified line may widen the gap after it although no space is there
    /// (between syllables of a script written without spaces, [`mark_syllable_gaps`]).
    syllable_gaps: Vec<bool>,
    /// Starts of clusters inside a grapheme ([`joined_cluster_starts`]), sorted: never a caret
    /// place nor a line end.
    joined_cluster_starts: Vec<usize>,
    /// Bidi embedding level of each byte of the paragraph text (UAX #9, before the per-line
    /// rule L1). Empty when the paragraph is plain left-to-right text.
    pub bidi_levels: Vec<u8>,
    /// Width of the drop cap letter itself (without the gap to the text).
    pub drop_cap_w: f32,
    /// Laid-out equations by object index.
    pub maths: Vec<(usize, Arc<crate::math::MathLayout>)>,
    /// Text boxes standing in the text, by object index: a line of one keeps its font's descent.
    pub inline_boxes: Vec<usize>,
    /// Positional tabs (`w:ptab`), by cluster index.
    pub ptabs: Vec<(usize, PTabAlign, PTabBase, TabLeader)>,
    /// Line breaks that clear floating objects (`w:br/@w:clear`), by cluster index, sorted.
    pub break_clears: Vec<(usize, BreakClear)>,
    /// Ruby (Phonetic Guide) text over base-text clusters, in cluster order.
    pub rubies: Vec<RubyLayout>,
    /// Display equations (on lines of their own): cluster index and justification.
    pub displays: Vec<(usize, doc4me_doc::math::MathJc)>,
    /// Byte ranges of the text laid out as nothing ([`left_out`]): hidden text that is not shown,
    /// tracked deletions in the final text. Resolved as laid out, table formatting included.
    pub left_out: Vec<std::ops::Range<usize>>,
    /// The text drawn by clusters that stand for an object (field results, note numbers,
    /// equations) rather than for the paragraph's own text, by cluster index, sorted, with each of
    /// the cluster's glyphs' byte range in that text (a ligature's glyph spans its letters).
    pub shown: Vec<(usize, String, Vec<std::ops::Range<usize>>)>,
    /// Shapes drawn around overstruck field text (enclosed characters, `EQ \o`), by cluster index.
    pub enclosures: Vec<(usize, Enclosed)>,
    /// Room after a cluster between Asian text and Latin text or digits ([`auto_space`]), by
    /// cluster index, sorted. It is part of the cluster's advance.
    pub auto_space: Vec<(usize, f32)>,
}

impl ParaLayout {
    /// The automatic space in cluster `k`'s advance ([`auto_space`]), 0 without one.
    fn auto_space_after(&self, k: usize) -> f32 {
        self.auto_space.binary_search_by_key(&k, |a| a.0).ok().and_then(|i| self.auto_space.get(i)).map_or(0.0, |a| a.1)
    }
}

/// A shape drawn over a cluster (an enclosed character's circle, square, triangle or diamond),
/// relative to the cluster's left edge and baseline, in the cluster's text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enclosed {
    pub kind: doc4me_doc::para::ShapeKind,
    /// Left edge from the cluster's x; top above the baseline (up is positive), points.
    pub x: f32,
    pub top: f32,
    pub w: f32,
    pub h: f32,
    pub stroke: f32,
    /// Crossed corner to corner too (a checked form check box).
    pub cross: bool,
}

/// What a table style gives the text of a cell: its paragraph and run formatting, with the
/// cell's conditional formatting (header row, first column…) applied. It sits between document
/// defaults and the paragraph's style (`StyleSheet::resolve_para_in`, `resolve_char_in`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellText {
    pub para: ParaProps,
    pub chr: CharProps,
}

/// Inputs that change a paragraph's layout beyond its own content.
pub struct ParaEnv<'a> {
    pub doc: &'a Document,
    /// Column width, points.
    pub width: f32,
    pub label: Option<(String, Level)>,
    pub fields: &'a FieldCtx,
    pub show_hidden: bool,
    /// Show field codes instead of results ([`crate::LayoutOptions::field_codes`]).
    pub field_codes: bool,
    /// Shade legacy form fields ([`crate::LayoutOptions::form_shading`]).
    pub form_shading: bool,
    /// Leave tracked deletions out, like hidden text (the final, "No Markup" text).
    pub hide_deleted: crate::HideDeleted,
    /// The table style's formatting for text in this paragraph's cell (`None` outside tables).
    pub table: Option<&'a CellText>,
    /// Check spelling (and grammar, as the options say) for squiggles; `None` = no squiggles.
    pub proofing: Option<crate::ProofOptions>,
    /// The byte range of the word being typed in this paragraph: it gets no spelling squiggle
    /// until the caret leaves it ([`crate::LayoutOptions::typing_word`]).
    pub typing_word: Option<(usize, usize)>,
    /// How digits look on screen (an unresolved `System` shows Western digits).
    pub numeral: NumeralMode,
    /// Areas text must flow around (floating objects), relative to the paragraph: x from the
    /// column's left edge, y from the top of the first line.
    pub exclusions: &'a [Exclusion],
    /// Automatic equation numbers used before this paragraph.
    pub eq_number: u32,
    pub read_line_spacing: Option<f32>,
    /// The section's document grid (`Grid::default()`: none).
    pub grid: Grid,
    /// Shrink inline drawings wider than the line to fit it: in text boxes, which don't clip what
    /// runs past their sides. Elsewhere such a drawing keeps its size and the page edge clips it.
    pub fit_objects: bool,
    /// The heights of its inline text boxes that resize to fit their text, by object index.
    pub fitted: &'a [(usize, f32)],
    /// The paragraph goes on from the last line of the one before it, whose mark is hidden: its
    /// first line starts right after that text, with no list label drawn and no indent.
    pub joined: bool,
}

/// The section's document grid as layout applies it (`w:docGrid`, ECMA-376 §17.6.5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    /// Line pitch, points: line heights snap to multiples of it.
    pub line: Option<f32>,
    /// Character pitch, points: East Asian characters advance by it.
    pub chars: Option<f32>,
    /// The default font size the character pitch is based on, points.
    pub font_size: f32,
    /// `snapToChars`: all text snaps to the character grid, not just East Asian characters.
    pub snap_all: bool,
}

impl Grid {
    /// The grid of section `s` of `doc` (its default font size from the Normal style).
    pub fn of(doc: &Document, s: &doc4me_doc::SectionProps) -> Grid {
        let Some(line) = s.grid_line_pitch() else { return Grid::default() };
        let size = doc.styles.resolve_char(Some("Normal"), &CharProps::default()).size;
        let font_size = if size.is_finite() { size.clamp(1.0, 1584.0) } else { 10.5 };
        let chars = s.grid_char_pitch(font_size);
        let snap_all = s.doc_grid.is_some_and(|g| g.kind == doc4me_doc::section::DocGridType::SnapToChars);
        Grid { line: Some(line), chars, font_size, snap_all }
    }
    /// A cache key for paragraph layouts.
    pub fn key(&self) -> (u32, u32, u32, bool) {
        (self.line.map_or(0, f32::to_bits), self.chars.map_or(0, f32::to_bits), self.font_size.to_bits(), self.snap_all)
    }
    /// `h` rounded up to whole line pitches (unchanged without a line grid).
    pub fn snap_height(&self, h: f32) -> f32 {
        match self.line {
            Some(p) if h.is_finite() => ((h / p - 0.001).ceil().clamp(1.0, 10_000.0) * p).min(1e6),
            _ => h,
        }
    }
}

/// East Asian characters the character grid places on its pitch: CJK ideographs, kana, Hangul,
/// CJK punctuation and full-width forms.
pub fn is_east_asian(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x2E80..=0x2FDF | 0x2FF0..=0x303F | 0x3040..=0x30FF | 0x3100..=0x312F | 0x3130..=0x318F
        | 0x3190..=0x31FF | 0x3200..=0x4DBF | 0x4E00..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF01..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFF)
}

/// Character grid: East Asian characters (all text with `snapToChars`) take whole cells of the
/// pitch, the glyph centred in them. A character at the default size takes one cell, a larger one
/// as many as its size needs; Latin text stays proportional unless everything snaps.
fn snap_chars(b: &mut Builder, text: &str, grid: &Grid) {
    let Some(pitch) = grid.chars else { return };
    let base = grid.font_size.max(1.0);
    for c in b.clusters.iter_mut() {
        if !matches!(c.kind, ClKind::Text | ClKind::Space) || c.adv <= 0.0 {
            continue;
        }
        let Some(ch) = text.get(c.start..).and_then(|t| t.chars().next()) else { continue };
        let east_asian = is_east_asian(ch);
        if !(east_asian || (grid.snap_all && c.kind == ClKind::Text)) {
            continue;
        }
        let size = b.styles.get(c.style as usize).map_or(base, |st| st.size);
        let cells = if east_asian { (size / base).round() } else { (c.adv / pitch - 0.01).ceil() }.clamp(1.0, 64.0);
        let adv = cells * pitch;
        let shift = (adv - c.adv) / 2.0;
        for g in b.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
            g.dx += shift;
        }
        c.adv = adv;
        // The width in whole cells no longer includes the kerning.
        c.kern = 0.0;
    }
}

/// An area text wraps around.
#[derive(Clone, Debug, PartialEq)]
pub struct Exclusion {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// Text only above and below (no text beside it).
    pub top_bottom: bool,
    /// Tight and Through wrapping: the outline text follows inside the area (relative to its
    /// top-left); `None` = the whole area.
    pub contour: Option<Arc<crate::contour::Contour>>,
    /// The sides of the object text may go on (Square, Tight, Through).
    pub side: WrapText,
    /// A floating table, or a Tight or Through object (see `min_span`).
    pub table: bool,
    pub tight: bool,
}

impl Exclusion {
    /// It is in the way of a line at `top`, `h` tall, between `lo` and `hi`. A line that ends
    /// right where a floating table starts meets it (Word); objects keep a strict boundary.
    fn meets(&self, top: f32, h: f32, lo: f32, hi: f32) -> bool {
        self.bottom > top && (self.top < top + h || (self.table && self.top <= top + h)) && self.right > lo && self.left < hi
    }
}

struct Builder<'a> {
    env: &'a ParaEnv<'a>,
    legacy_calibri: bool,
    styles: Vec<StyleRun>,
    /// Hash of a style's format → (index in `styles`, small caps), see `style`.
    style_index: std::collections::HashMap<u64, Vec<(u32, bool)>>,
    glyphs: Vec<Glyph>,
    clusters: Vec<Cluster>,
    /// Bidi level per byte of the paragraph text (empty: all left to right).
    levels: Vec<u8>,
    /// Text drawn by clusters that stand for an object, by cluster index (see `ParaLayout::shown`).
    shown: Vec<(usize, String, Vec<std::ops::Range<usize>>)>,
    /// Requested fonts absent from this system, and the faces each segment was drawn in.
    substituted: Vec<(String, FaceRef)>,
    /// Clusters that may end a line though their object's text has no break opportunity (the
    /// words of a form field's text, see `shape_wrappable`).
    wrap_after: Vec<usize>,
    /// Clusters that never end a line: a bracket of combined text, and the combined text before
    /// its closing bracket (see `shape_combined`).
    keep_with_next: Vec<usize>,
    /// Every line of the paragraph has the height its settings give, whatever is on it.
    exact_lines: bool,
}

/// Missing fonts named by the run's Latin, complex-script and East Asian properties.
struct MissingFonts<'a> {
    latin: Option<&'a str>,
    complex: Option<&'a str>,
    east_asian: Option<&'a str>,
    names_east_asian: bool,
}

/// Cap names recorded from a document, which may contain hostile unbounded strings.
fn reported_font_name(font: &str) -> &str {
    font.char_indices().nth(256).and_then(|(i, _)| font.get(..i)).unwrap_or(font)
}

fn is_symbol_font(font: &str) -> bool {
    doc4me_doc::symbol_fonts::is_symbol_font(font)
}

/// The character a proprietary symbol font displays, using its face when installed and a
/// Unicode mapping when the font or a code point is unavailable.
fn symbol_char_for_draw(family: &str, ch: char, resolved: &doc4me_fonts::word::Resolved) -> char {
    if !is_symbol_font(family) {
        return ch;
    }
    if !resolved.substituted {
        if resolved.face.covers(ch) {
            return ch;
        }
        if let Some(pua) = (0x20..=0xFF).contains(&u32::from(ch)).then(|| char::from_u32(0xF000 + u32::from(ch))).flatten()
            && resolved.face.covers(pua)
        {
            return pua;
        }
    }
    let Some(unicode) = doc4me_doc::symbol_fonts::symbol_char(family, ch) else { return ch };
    let alternate = match unicode {
        '\u{26AB}' => Some('\u{25CF}'),
        '\u{25FC}' => Some('\u{25A0}'),
        '\u{2B9A}' => Some('\u{27A2}'),
        _ => None,
    };
    let has = |c| resolved.face.covers(c) || doc4me_fonts::FontDb::global().fallback_for(c, resolved.face.id()).is_some();
    match alternate {
        Some(c) if !has(unicode) && has(c) => c,
        _ => unicode,
    }
}

/// Whether this character produces visible glyphs in the current layout.
pub fn draws_something(c: char) -> bool {
    !c.is_whitespace()
        && !c.is_control()
        && c != OBJ
        && !matches!(c,
            '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}'..='\u{1160}' | '\u{17B4}'..='\u{17B5}' | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFF8}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}')
}

/// The family `doc` draws text in `family` with: itself, its font table's alternate, or the core
/// font a missing one is drawn in.
pub fn drawn_family(doc: &Document, family: &str) -> String {
    font_for_document(doc, family).into_owned()
}

/// The family Chinese, Japanese and Korean text is drawn in when its East Asian font `font_ea`
/// isn't available, the run's font being `font`: that font when it has the characters, else the
/// first fallback face that does. `None` when `font_ea` draws them itself.
pub fn east_asian_drawn_family(doc: &Document, font_ea: &str, font: &str) -> Option<String> {
    // The text isn't known: one ideograph stands for it.
    const IDEOGRAPH: char = '\u{65E5}';
    if font_ea.trim().is_empty() || !doc4me_fonts::word::resolve(&script_font_for_document(doc, font_ea), false, false).substituted {
        return None;
    }
    let primary = doc4me_fonts::word::resolve(&font_for_document(doc, font), false, false).face;
    if primary.covers(IDEOGRAPH) {
        return Some(primary.get().family.clone());
    }
    let fallback = doc4me_fonts::FontDb::global().fallback_for_run(&[IDEOGRAPH], primary.id(), false, false);
    Some(fallback.map_or_else(|| primary.get().family.clone(), |f| f.family.clone()))
}

/// Use a DOCX font-table alternate only when the requested family is unavailable. Keep the
/// original name in `ResolvedChar` so formatting and round-trip serialization stay unchanged.
pub(crate) fn font_for_document<'a>(doc: &'a Document, family: &'a str) -> Cow<'a, str> {
    lookup_family(doc, family, true)
}

/// The family a run's complex-script (`w:cs`) or East Asian (`w:eastAsia`) font is drawn in:
/// [`font_for_document`] without the core font a missing one's name starts with, whose letters
/// aren't the script's; the script's own fallback draws what the font's substitute lacks.
fn script_font_for_document<'a>(doc: &'a Document, family: &'a str) -> Cow<'a, str> {
    lookup_family(doc, family, false)
}

fn lookup_family<'a>(doc: &'a Document, family: &'a str, run_font: bool) -> Cow<'a, str> {
    // A list of fallbacks is the one of them that can be drawn; when none can, the whole list is
    // in the file's roman or modern class when one of its names is.
    if family.contains(';') && !doc.font_aliases.contains_key(&family.trim().to_lowercase()) {
        let one = doc4me_fonts::word::listed_family(family);
        if doc4me_fonts::word::is_unknown(one) {
            let listed = |l: &[String]| family.split(';').any(|f| l.iter().any(|r| r.eq_ignore_ascii_case(f.trim())));
            if listed(&doc.settings.roman_fonts) {
                return Cow::Borrowed("Cambria");
            }
        }
        return if one.contains(';') { Cow::Borrowed(one) } else { lookup_family(doc, one, run_font) };
    }
    let named = font_for_aliases(&doc.font_aliases, family);
    // An alternate that can be drawn, or the font itself.
    let family = if doc4me_fonts::word::is_unknown(&named) { family } else { return named };
    if !doc4me_fonts::word::is_unknown(family) {
        return Cow::Borrowed(family);
    }
    // Word draws a font it doesn't have in a core font its name starts with (`Arial MT`,
    // `Times…`), else, when the file's font table classes it as roman, in Cambria.
    let f = family.trim().to_ascii_lowercase();
    let core = [("arial", "Arial"), ("helv", "Arial"), ("times", "Times New Roman"), ("courier", "Courier New"), ("segoe ui", "Segoe UI")]
        .into_iter()
        .find_map(|(start, core)| f.starts_with(start).then_some(core))
        .filter(|_| run_font);
    let listed = |list: &[String]| list.iter().any(|r| r.eq_ignore_ascii_case(family.trim()));
    let alternate = || doc.font_aliases.get(&family.trim().to_lowercase()).is_some_and(|a| !a.alternate.trim().is_empty());
    match core {
        Some(core) => Cow::Borrowed(core),
        None if listed(&doc.settings.roman_fonts) => Cow::Borrowed("Cambria"),
        // A modern (fixed pitch) font: in Cambria too when it names an alternate that isn't there
        // either, else in Calibri.
        None if listed(&doc.settings.modern_fonts) => Cow::Borrowed(if alternate() { "Cambria" } else { "Calibri" }),
        None => named,
    }
}

/// Whether `text` in `font`, a Thai font that isn't installed, is drawn in the Thai font standing in
/// for it although the file's font table names an alternate: the alternate (`Cordia New` often names
/// Microsoft Sans Serif) lacks some of the text's Thai or Latin characters and the stand-in has them
/// all. One face draws the Thai letters and the Latin letters, digits and ฿ beside them, at one size
/// (WordCraft #1549, MIT OR Apache-2.0). Text the alternate covers keeps it.
pub(crate) fn thai_stand_in(doc: &Document, font: &str, (bold, italic): (bool, bool), text: &str) -> bool {
    let thai_or_latin =
        |c: &char| matches!(u32::from(*c), 0x21..=0x24F | 0xE00..=0xE7F) && !c.is_whitespace() && !c.is_control() && *c != SOFT_HYPHEN;
    if doc.font_aliases.is_empty() || !doc4me_fonts::word::is_thai_family(font) || doc4me_fonts::FontDb::global().has_family(font) {
        return false;
    }
    let family = font_for_document(doc, font);
    if family.eq_ignore_ascii_case(font) {
        return false;
    }
    let alternate = doc4me_fonts::word::resolve(&family, bold, italic).face;
    if text.chars().filter(thai_or_latin).all(|c| alternate.covers(c)) {
        return false;
    }
    let stand_in = doc4me_fonts::word::resolve(font, bold, italic).face;
    text.chars().filter(thai_or_latin).all(|c| stand_in.covers(c))
}

/// Use a DOCX font-table alternate only when the requested family isn't installed.
pub(crate) fn font_for_aliases<'a>(aliases: &'a std::collections::BTreeMap<String, doc4me_doc::FontAlias>, family: &'a str) -> Cow<'a, str> {
    let key = family.trim().to_lowercase();
    let alias = aliases.get(&key).filter(|alias| !alias.alternate.trim().is_empty());
    // A font the font table lists with the Macintosh character set is drawn with its alternate
    // even where it is installed, as Word for Windows does (`FontAlias::mac_charset`).
    if alias.is_none_or(|a| !a.mac_charset) && doc4me_fonts::FontDb::global().has_family(family) {
        return Cow::Borrowed(family);
    }
    let Some(alias) = alias else { return Cow::Borrowed(family) };
    Cow::Borrowed(&alias.alternate)
}

/// Break opportunities after each hyphen-minus with a digit after it and a letter or digit before
/// it, as byte offsets just past the hyphen (Word breaks zenodo-136's "post-COVID-" | "19", where
/// UAX #14 keeps "COVID-19" whole and Doc4Me squeezed it onto the line).
pub(crate) fn digit_hyphen_breaks(text: &str) -> Vec<usize> {
    let b = text.as_bytes();
    (1..b.len().saturating_sub(1)).filter(|&i| b[i] == b'-' && b[i - 1].is_ascii_alphanumeric() && b[i + 1].is_ascii_digit()).map(|i| i + 1).collect()
}

/// How a piece of text asks its font for its scale and line ([`Builder::style_for`]).
#[derive(Clone, Copy, Default)]
struct Piece {
    /// Complex-script text, which a substitute may scale apart from Latin text.
    thai: bool,
    /// A fallback face draws letters the requested font holds in Word.
    requested_has: bool,
    /// The fallback face draws only emoji or dingbats.
    pictographs: bool,
    /// Drawn in the font's own Thai stand-in, not the file's alternate ([`thai_stand_in`]).
    stand_in: bool,
}

/// What a piece of text is shaped as: one face, case, script formatting and direction.
#[derive(Clone, Copy)]
struct SegKey {
    face: Option<FaceRef>,
    small: bool,
    /// Formatted with the complex-script properties (Persian, Arabic, Hebrew…).
    complex: bool,
    /// Odd bidi level: shaped right to left.
    rtl: bool,
}

impl SegKey {
    fn same(&self, o: &SegKey) -> bool {
        self.face.map(|f| f.id()) == o.face.map(|f| f.id()) && self.small == o.small && self.complex == o.complex && self.rtl == o.rtl
    }
}

/// Combining marks and joiners (bidi classes NSM, BN: harakat, ZWNJ, ZWJ) belong to the
/// character before them: same font, same shaping run, so Arabic joining isn't broken.
pub(crate) fn is_mark(c: char) -> bool {
    use unicode_bidi::BidiClass::{BN, NSM};
    matches!(unicode_bidi::bidi_class(c), NSM | BN) && !c.is_control()
}

/// A digit Word's Numeral modes substitute: ASCII or Arabic-Indic (U+0660–U+0669).
fn is_numeral_digit(c: char) -> bool {
    c.is_ascii_digit() || ('\u{660}'..='\u{669}').contains(&c)
}

/// Characters skipped when looking for the text around a number: digits, spaces and the
/// Arabic decimal/thousands separators (٫ ٬).
fn is_number_inside(c: char) -> bool {
    is_numeral_digit(c) || ('\u{6f0}'..='\u{6f9}').contains(&c) || c == ' ' || c == '\t' || c == '\u{66b}' || c == '\u{66c}'
}

/// Which digits of run `text` sit in right-to-left surroundings (Word › Numeral › Context), by
/// byte offset. European numbers take an even bidi level, so a digit's own level says little;
/// the nearest neighbour on either side that isn't part of the number (digits, spaces,
/// separators) decides. One pass each way, so long runs of digits and spaces stay linear.
/// Offsets past `levels` count as left to right.
fn context_digit_dirs(text: &str, levels: &[u8], base: usize) -> Vec<bool> {
    let odd = |o: usize| levels.get(base.saturating_add(o)).is_some_and(|l| l % 2 == 1);
    let mut out = vec![false; text.len()];
    let mut left_rtl = false;
    for (o, c) in text.char_indices() {
        if !is_number_inside(c) {
            left_rtl = odd(o);
        } else if is_numeral_digit(c)
            && let Some(v) = out.get_mut(o)
        {
            *v = odd(o) || left_rtl;
        }
    }
    let mut right_rtl = false;
    for (o, c) in text.char_indices().rev() {
        if !is_number_inside(c) {
            right_rtl = odd(o);
        } else if right_rtl
            && is_numeral_digit(c)
            && let Some(v) = out.get_mut(o)
        {
            *v = true;
        }
    }
    out
}

/// Map a byte range of numeral-substituted display text back to the original text.
///
/// `map_starts[i]` is the display byte offset of the `i`th char and `orig_of[i]` its original
/// byte offset (`orig_of` ends with the original length as a sentinel). Substitution is
/// 1 char → 1 char, so both ends land on char boundaries; anything else falls back to the
/// end of the original text instead of panicking or slicing mid-character.
pub(crate) fn remap_range(map_starts: &[usize], orig_of: &[usize], orig_len: usize, ms: usize, me: usize) -> (usize, usize) {
    let n = map_starts.len();
    let i = map_starts.partition_point(|&b| b < ms).min(n);
    let j = map_starts.partition_point(|&b| b < me).min(n);
    let s = orig_of.get(i).copied().unwrap_or(orig_len);
    let e = orig_of.get(j).copied().unwrap_or(orig_len);
    (s.min(e), s.max(e))
}

/// Bidi embedding levels per byte of `text` (UAX #9 rules up to I2), or empty when the
/// paragraph is left to right and has no right-to-left characters.
pub fn bidi_levels(text: &str, rtl_para: bool) -> Vec<u8> {
    if !rtl_para && !text.chars().any(doc4me_fonts::is_rtl) {
        return Vec::new();
    }
    let level = if rtl_para { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
    let info = unicode_bidi::ParagraphBidiInfo::new(text, Some(level));
    info.levels.iter().map(|l| l.number()).collect()
}

/// Rule L2 of UAX #9: the visual order (left to right) of items with these levels: from the
/// highest level down to the lowest odd one, reverse every run at that level or above.
pub fn visual_order(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let Some(min_odd) = levels.iter().copied().filter(|l| l % 2 == 1).min() else { return order };
    let max = levels.iter().copied().max().unwrap_or(0);
    let level_at = |order: &[usize], i: usize| order.get(i).and_then(|&o| levels.get(o)).copied().unwrap_or(0);
    let mut lvl = max;
    while lvl >= min_odd {
        let mut i = 0;
        while i < order.len() {
            if level_at(&order, i) >= lvl {
                let mut j = i;
                while j < order.len() && level_at(&order, j) >= lvl {
                    j += 1;
                }
                if let Some(run) = order.get_mut(i..j) {
                    run.reverse();
                }
                i = j;
            } else {
                i += 1;
            }
        }
        if lvl == 0 {
            break;
        }
        lvl -= 1;
    }
    order
}

/// The OpenType features a run is shaped with besides the shaper's defaults: no pair kerning
/// unless the run asks for it (`w:kern`), no standard or contextual ligatures unless it asks for
/// them (`w14:ligatures`), the way Word sets text, since both change widths and so where lines
/// break. A substitute standing in for another font (`fit`) is never kerned or ligated by its own
/// tables; that font's widths and kerning apply instead.
/// `tnum` turns on the substitute's tabular figures ([`doc4me_fonts::word::MetricFit::tabular_digits`]).
fn run_features(rc: &ResolvedChar, fit: bool, complex: bool, tnum: bool) -> Vec<doc4me_fonts::Feature> {
    let (liga, clig, hlig, dlig) = if fit { (false, false, false, false) } else { rc.ligature_features() };
    let kern = !fit && rc.kerned();
    // Complex scripts keep the font's own ligatures: Arabic fonts put required forms such as
    // lam + alef with hamza (لأ) in `liga`, and Word always forms them.
    let ligatures = if complex && !fit { &[][..] } else { &[("liga", liga), ("clig", clig), ("hlig", hlig), ("dlig", dlig)][..] };
    std::iter::once(("kern", kern))
        .chain(ligatures.iter().copied())
        .chain(tnum.then_some(("tnum", true)))
        .filter_map(|(tag, on)| doc4me_fonts::feature(&if on { format!("+{tag}") } else { format!("-{tag}") }))
        .collect()
}

/// Emoji and dingbats (✅, 🚫…) with their joiners and selectors. Arrows and geometric shapes
/// aren't: they make lines taller in Word too (govuk-016, zenodo-095).
fn is_pictograph(c: char) -> bool {
    matches!(u32::from(c), 0x2700..=0x27BF | 0x1F000..=0x1FAFF | 0xFE0F | 0x200D)
}

/// Text Word sets in the East Asian font: CJK ideographs, kana, bopomofo, CJK punctuation and
/// fullwidth forms, and Hangul.
fn east_asian(c: char) -> bool {
    crate::kinsoku::is_east_asian(c) || matches!(u32::from(c), 0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF)
}

/// A character both Latin and East Asian fonts hold, which a run hinted as East Asian
/// (`w:hint="eastAsia"`) sets in its East Asian font: Latin-1 symbols (±, ×, °, §…), Greek and
/// Cyrillic, general punctuation (curly quotes, dashes, …) and the symbol blocks (letterlike,
/// arrows, mathematical operators, box drawing, shapes). zenodo-108's hinted "the ±0.0000" has
/// the ± in 宋体 and the rest in Times New Roman in Word's PDF.
fn east_asian_when_hinted(c: char) -> bool {
    matches!(
        u32::from(c),
        0xA1 | 0xA4 | 0xA7 | 0xA8 | 0xAA | 0xAD | 0xAF | 0xB0..=0xB4 | 0xB6..=0xBA | 0xBC..=0xBF | 0xD7 | 0xF7
            | 0x2C7 | 0x2C9..=0x2CB | 0x2CD | 0x2D0 | 0x2D8..=0x2DB | 0x2DD
            | 0x391..=0x3C9 | 0x401..=0x451
            | 0x2010..=0x2027 | 0x2030..=0x2035 | 0x203B
            | 0x2100..=0x23FF | 0x2460..=0x26FF
    )
}

/// Whether `face` draws `cluster`, a character and its combining marks, with no missing glyph.
/// The shaper composes a pair the face has a precomposed glyph for (`=` and U+0338 as `≠`), so a
/// face without the mark itself can still draw the pair.
fn draws_all(face: FaceRef, cluster: &str) -> bool {
    let glyphs = doc4me_fonts::shape(&face, cluster, &[], |c| c);
    !glyphs.is_empty() && glyphs.iter().all(|g| g.gid != 0)
}

/// A face other than `current` that draws all of `cluster`: the run's own font when it does, else
/// the first face in fallback order with every character of it that draws something.
fn cluster_face(cluster: &str, current: FaceRef, primary: FaceRef, bold: bool, italic: bool) -> Option<FaceRef> {
    if primary.id() != current.id() && draws_all(primary, cluster) {
        return Some(primary);
    }
    let chars: Vec<char> = cluster.chars().filter(|c| draws_something(*c)).collect();
    doc4me_fonts::FontDb::global().fallback_for_run(&chars, primary.id(), bold, italic).map(|f| FaceRef::of(&f))
}

impl<'a> Builder<'a> {
    /// Displayed form of `c` at run-relative byte `at` (Word › Numeral): one char in, one
    /// char out. `rtl` is the shaping direction; in Context mode `context` (from
    /// [`context_digit_dirs`], empty otherwise) gives each digit's surroundings, since European
    /// numbers take an even bidi level.
    fn numeral_char(&self, context: &[bool], at: usize, c: char, rtl: bool) -> char {
        let dir = if !context.is_empty() && is_numeral_digit(c) { context.get(at).copied().unwrap_or(false) } else { rtl };
        self.env.numeral.map(c, dir)
    }

    /// Style index for a resolved char in `face` (caps-scaled `size` override for small caps).
    fn style(&mut self, rc: &Arc<ResolvedChar>, face_override: Option<FaceRef>, small: bool) -> u32 {
        self.style_for(rc, face_override, small, Piece::default())
    }

    /// [`Self::style`] for Thai (or other complex-script) text when `thai`: a substitute with a
    /// [`MetricFit`](doc4me_fonts::word::MetricFit) scales Thai and Latin letters apart.
    /// `requested_has` says a fallback face draws letters the requested font itself holds in Word
    /// (neither complex-script nor East Asian text), so the line keeps that font's spacing where
    /// it is known ([`doc4me_fonts::word::covered_fallback_line`]).
    ///
    /// `pictographs` says the fallback face draws only emoji or dingbats: the line keeps the
    /// requested font's height, as in Word (zenodo-123's 10 pt Arial lines starting with ✅ or 🚫
    /// step 12.42 pt like the others in Word's PDF, though Segoe UI Symbol draws the signs).
    fn style_for(
        &mut self,
        rc: &Arc<ResolvedChar>,
        face_override: Option<FaceRef>,
        small: bool,
        Piece { thai, requested_has, pictographs, stand_in }: Piece,
    ) -> u32 {
        let family = match (stand_in, thai) {
            (true, _) => Cow::Borrowed(rc.font.as_str()),
            (false, true) => script_font_for_document(self.env.doc, &rc.font),
            (false, false) => font_for_document(self.env.doc, &rc.font),
        };
        let r = doc4me_fonts::word::resolve(&family, rc.bold, rc.italic);
        let substituted = r.substituted || !doc4me_fonts::word::names_family(&rc.font, &family);
        let face = face_override.unwrap_or(r.face);
        let fit = if face_override.is_none() { doc4me_fonts::word::metric_fit(&family, rc.bold, rc.italic) } else { None };
        let glyph_scale = fit.map_or(1.0, |f| f.scale(thai));
        // Small capitals are set at 80% of the size rounded to the half point, as Word does
        // (16 pt → 13, 14 → 11, 12 → 9.5).
        let size = if small { (rc.draw_size() * 0.8 * 2.0).round() / 2.0 } else { rc.draw_size() };
        // Measured for the line at the full size: a Small Caps line is as tall as without Small Caps.
        let line_size = rc.draw_size();
        // A substitute standing in for another font takes that font's line spacing, as do letters
        // a fallback face draws for a font known to hold them.
        // DengXian (等线) holds its own CJK letters and punctuation: a fallback face drawing them
        // keeps DengXian's line, as the Latin letters do (zenodo-056's "Abstract：" line, whose
        // full-width colon came from a taller CJK face, was 13 pt deeper than Word's).
        let dengxian = family == "等线" || family.eq_ignore_ascii_case("DengXian");
        let covered = if face_override.is_some() && pictographs {
            Some(doc4me_fonts::word::single_line(&family, &r.face, r.substituted, line_size as f64))
        } else if let Some(f) = face_override.filter(|_| dengxian).and_then(|_| doc4me_fonts::word::metric_fit(&family, rc.bold, rc.italic)) {
            let (a, d) = f.line();
            Some((a * line_size as f64, d * line_size as f64))
        } else {
            face_override.filter(|_| requested_has).and_then(|_| doc4me_fonts::word::covered_fallback_line(&family, line_size as f64))
        };
        let ((a, d), k) = match (fit, covered) {
            (Some(f), _) => (f.line(), line_size as f64),
            (None, _) if face_override.is_none() => (doc4me_fonts::word::single_line(&family, &face, r.substituted, line_size as f64), 1.0),
            (None, Some(line)) => (line, 1.0),
            (None, None) => (doc4me_fonts::word::line_metrics(&face), line_size as f64 / face.upem.max(1.0)),
        };
        let (mut ascent, mut descent) = ((a * k) as f32, (d * k) as f32);
        // A check box's font has a line of its own, not at exact spacing nor for text of the run
        // drawn in another East Asian font.
        let other_font = face_override.is_some_and(|f| f.id() != r.face.id() && f.is_east_asian());
        if !self.exact_lines
            && !other_font
            && let Some((a, d)) = doc4me_fonts::word::check_box_font_line(&rc.font, &r)
        {
            (ascent, descent) = ((a * line_size as f64) as f32, (d * line_size as f64) as f32);
        }
        use doc4me_doc::props::EmphasisMark as E;
        match rc.emphasis {
            E::None => {}
            E::UnderDot => descent = descent.max(size * 0.42),
            _ => ascent = ascent.max(size * 1.33),
        }
        // The display list reads every run's format (link target, strike kind, underline colour,
        // baseline shift…) from its StyleRun, so runs share one only when their formats are equal.
        // Keyed by a hash of the commonly varying fields (no allocation: this runs for every shaped
        // piece), then confirmed by comparing whole formats within the bucket.
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (face.id(), small, &rc.font, rc.size.to_bits(), rc.bold, rc.italic, rc.color, rc.highlight, rc.shading).hash(&mut h);
            (rc.underline_color, rc.strike, rc.double_strike, &rc.link, rc.ins, rc.del, rc.hidden).hash(&mut h);
            h.finish()
        };
        let bucket = self.style_index.entry(key).or_default();
        // Formats that never compare equal (a NaN from a hostile file) get their own styles; a capped
        // scan keeps such a bucket from turning quadratic.
        for &(i, s) in bucket.iter().rev().take(64) {
            if s == small
                && let Some(st) = self.styles.get(i as usize)
                && st.face.id() == face.id()
                && st.glyph_scale == glyph_scale
                && st.ascent.to_bits() == ascent.to_bits()
                && st.descent.to_bits() == descent.to_bits()
                && (Arc::ptr_eq(&st.rc, rc) || *st.rc == **rc)
            {
                return i;
            }
        }
        // A fallback face (letters the requested font lacks) is emboldened or slanted when it has
        // no bold or italic of its own.
        let (synth_bold, synth_italic) = match face_override {
            None => (r.synth_bold, r.synth_italic),
            Some(f) => (rc.bold && f.get().weight < 600.0, rc.italic && !f.get().italic),
        };
        // Word 2010 raises 10 pt Calibri superscripts by 5.04 pt in Calibri paragraphs.
        // A mixed-font line needs its own height calculation. In govuk-060 the Calibri
        // label above Tahoma text does not increase line height the way it does in govuk-047.
        let shift = if self.legacy_calibri
            && family.eq_ignore_ascii_case("Calibri")
            && rc.vert_align == doc4me_doc::props::VertAlign::Superscript
            && rc.size == 10.0
        {
            rc.position + 5.04
        } else {
            rc.baseline_shift()
        };
        let st = StyleRun { face, size, synth_bold, synth_italic, substituted, rc: rc.clone(), ascent, descent, shift, glyph_scale, fit };
        let i = self.styles.len().min(u32::MAX as usize) as u32;
        self.styles.push(st);
        self.style_index.entry(key).or_default().push((i, small));
        i
    }

    /// Shape `text` (a piece of the paragraph starting at byte `base`) in one style and append clusters.
    fn shape(&mut self, text: &str, base: usize, rc: &Arc<ResolvedChar>, kind_override: Option<ClKind>) {
        self.shape_with(text, base, rc, kind_override, true);
    }

    fn note_substituted(&mut self, font: &str, drawn: FaceRef) {
        if font.trim().is_empty() || is_symbol_font(font) {
            return;
        }
        let font = reported_font_name(font);
        if !self.substituted.iter().any(|(f, d)| d.id() == drawn.id() && f == font) && self.substituted.len() < 64 {
            self.substituted.push((font.to_string(), drawn));
        }
    }

    fn note_missing_fonts(
        &mut self,
        text: &str,
        segs: &[(usize, usize, SegKey)],
        (primary, primary_cs, primary_ea): (FaceRef, Option<FaceRef>, Option<FaceRef>),
        missing: &MissingFonts,
    ) {
        if missing.latin.is_none() && missing.complex.is_none() && missing.east_asian.is_none() {
            return;
        }
        for &(a, b, key) in segs {
            let Some(sub) = text.get(a..b).filter(|t| t.chars().any(draws_something)) else { continue };
            let drawn = key.face.unwrap_or(if key.complex { primary_cs.unwrap_or(primary) } else { primary });
            if key.complex {
                if let Some(font) = missing.complex {
                    self.note_substituted(font, drawn);
                }
                continue;
            }
            let in_ea_font = key.face.zip(primary_ea).is_some_and(|(face, ea)| face.id() == ea.id());
            let latin_chars = sub.chars().any(|c| draws_something(c) && !east_asian(c));
            let asks_latin = latin_chars || (!missing.names_east_asian && !in_ea_font);
            if let Some(font) = missing.latin.filter(|_| asks_latin) {
                self.note_substituted(font, drawn);
            }
            if let Some(font) = missing.east_asian.filter(|_| !in_ea_font && sub.chars().any(east_asian)) {
                self.note_substituted(font, drawn);
            }
        }
    }

    /// `para_text`: `text` is paragraph text at `base`, so the paragraph's bidi levels apply
    /// (false for field results and list labels, which are shaped on their own).
    fn shape_with(&mut self, text: &str, base: usize, rc: &Arc<ResolvedChar>, kind_override: Option<ClKind>, para_text: bool) {
        self.shape_around(text, base, rc, kind_override, para_text, ShapeContext::default());
    }

    /// `around`: the text shown beside `text`, which its first and last letters may join.
    fn shape_around(
        &mut self,
        text: &str,
        base: usize,
        rc: &Arc<ResolvedChar>,
        kind_override: Option<ClKind>,
        para_text: bool,
        around: ShapeContext<'_>,
    ) {
        if text.is_empty() {
            return;
        }
        // Complex-script characters (Persian, Arabic…) use the run's complex-script font, size,
        // bold and italic.
        let rc_cs: Option<Arc<ResolvedChar>> = text.chars().any(|c| rc.uses_complex(c)).then(|| Arc::new(rc.complex()));
        let thai_run = thai_stand_in(self.env.doc, &rc.font, (rc.bold, rc.italic), text);
        let primary_family = if thai_run { Cow::Borrowed(rc.font.as_str()) } else { font_for_document(self.env.doc, &rc.font) };
        let primary_r = doc4me_fonts::word::resolve(&primary_family, rc.bold, rc.italic);
        let primary = primary_r.face;
        // A Symbol or Wingdings character (U+F000 + its code) without that font, or in a face
        // with no glyph at the private-use code, shows as its standard character, as list
        // labels do: zenodo-048's footer brackets (Symbol F05B/F05D) are 2.3 pt wide in Word's
        // PDF, where a fallback face's 7 pt private-use boxes pushed a word onto another line.
        let sym = |c: char| symbol_char_for_draw(&rc.font, c, &primary_r);
        let thai_cs = rc_cs.as_ref().is_some_and(|r| thai_stand_in(self.env.doc, &r.font, (r.bold, r.italic), text));
        let resolved_cs: Option<(FaceRef, bool)> = rc_cs.as_ref().map(|r| {
            let family = if thai_cs { Cow::Borrowed(r.font.as_str()) } else { script_font_for_document(self.env.doc, &r.font) };
            let resolved = doc4me_fonts::word::resolve(&family, r.bold, r.italic);
            (resolved.face, resolved.substituted || !doc4me_fonts::word::names_family(&r.font, &family))
        });
        let primary_cs = resolved_cs.map(|(face, _)| face);
        // Chinese, Japanese and Korean characters use the run's East Asian font (`w:eastAsia`) when
        // it is installed and has them.
        let wanted_ea: Option<(&str, doc4me_fonts::word::Resolved)> = rc
            .font_ea
            .as_deref()
            .filter(|f| !f.eq_ignore_ascii_case(&rc.font) && text.chars().any(|c| east_asian(c) || (rc.hint_ea && east_asian_when_hinted(c))))
            .map(|f| {
                let family = script_font_for_document(self.env.doc, f);
                (f, doc4me_fonts::word::resolve(&family, rc.bold, rc.italic))
            });
        let primary_ea = wanted_ea.filter(|(_, r)| !r.substituted).map(|(_, r)| r.face);
        let use_levels = para_text && !self.levels.is_empty();
        let context = if self.env.numeral == NumeralMode::Context && use_levels { context_digit_dirs(text, &self.levels, base) } else { Vec::new() };
        // One fallback face for the run's East Asian characters: the first face in fallback order
        // covering every character the primary font lacks, so the run draws in a single CJK face
        // instead of mixing faces per character (e.g. a bundled Japanese Mincho for JIS-covered
        // ideographs beside a Simplified-Chinese sans for the rest). Whitespace and characters the
        // primary covers don't constrain the choice. `None` keeps the per-character fallback.
        let ea_face: Option<FaceRef> = {
            let ea: Vec<char> = text
                .chars()
                .filter(|c| crate::kinsoku::is_east_asian(*c) && !primary.covers(*c) && !c.is_whitespace() && !c.is_control() && *c != SOFT_HYPHEN)
                .collect();
            if ea.is_empty() {
                None
            } else {
                doc4me_fonts::FontDb::global().fallback_for_run(&ea, primary.id(), rc.bold, rc.italic).map(|f| FaceRef::of(&f))
            }
        };
        // The font table's alternate for the requested font, when that font is installed here and
        // so drawn itself: characters it lacks are drawn in the alternate before any other face,
        // as Word for Windows, which hasn't the font, draws the whole run in the alternate
        // (zenodo-008's "●" list bullets in Noto Sans Symbols, altName Calibri: Word's PDF draws
        // them in Calibri and steps the lines by Calibri's line, where Source Sans 3 drawing
        // them made each item 0.57 pt taller).
        let alias_face: Option<FaceRef> = self
            .env
            .doc
            .font_aliases
            .get(&rc.font.trim().to_lowercase())
            .map(|a| a.alternate.trim())
            .filter(|alt| !alt.is_empty() && !alt.eq_ignore_ascii_case(rc.font.trim()))
            .filter(|_| font_for_document(self.env.doc, &rc.font).eq_ignore_ascii_case(&rc.font))
            // (Only for a font drawn as itself: MS Gothic is drawn with BIZ UDPGothic everywhere,
            // and its alternate "ＭＳ ゴシック", installed on Windows under that name, drew
            // govuk-016's and zenodo-096's ☐ boxes in the real MS Gothic there.)
            .filter(|_| !doc4me_fonts::word::resolve(&rc.font, rc.bold, rc.italic).substituted)
            // (Another font drawn as itself or by its metric stand-in, not a generic substitute
            // or the same font under another name: "ＭＳ ゴシック", MS Gothic's Japanese name,
            // changed govuk-016's and zenodo-096's ☐ boxes on Windows.)
            .filter(|alt| doc4me_fonts::word::is_known_face(alt))
            .map(|alt| doc4me_fonts::word::resolve(alt, rc.bold, rc.italic).face)
            .filter(|f| f.id() != primary.id());
        // Split by font coverage (fallback faces), small caps case, script formatting and direction.
        let mut seg_start = 0;
        let mut cur: Option<SegKey> = None;
        let mut segs: Vec<(usize, usize, SegKey)> = Vec::new();
        // The character the marks after it belong to: where it starts, and as drawn.
        let mut base_char: Option<(usize, char)> = None;
        // The character whose cluster was matched, and whether its marks stay with it.
        let mut matched: Option<(usize, bool)> = None;
        for (i, c) in text.char_indices() {
            let rtl = use_levels && self.levels.get(base + i).is_some_and(|l| l % 2 == 1);
            // Displayed form (Word › Numeral): one char in, one char out. Coverage and the
            // fallback face are picked for the displayed char, so Hindi digits land in an
            // Arabic-capable face and Western digits in a Latin one.
            let dc = self.numeral_char(&context, i, sym(c), rtl);
            let mark = is_mark(c);
            let complex = match cur {
                Some(k) if mark => k.complex,
                _ => rc_cs.is_some() && rc.uses_complex(dc),
            };
            let prim = if complex { primary_cs.unwrap_or(primary) } else { primary };
            let (bold, italic) = if complex { (rc.bold_cs, rc.italic_cs) } else { (rc.bold, rc.italic) };
            // A mark stays in the face of the character it belongs to (Arabic harakat with their
            // letter, so the letters join) while that face draws it. When it doesn't, the
            // character and its marks go together to a face that draws them all (CSS Fonts 4
            // §5.3, cluster matching). With no such face, a mark in left-to-right text that isn't
            // complex script is matched on its own like any other character; elsewhere it stays
            // with its letter. A cluster is matched once, at its first mark the face lacks:
            // matching it again at every later mark would make a long run of marks quadratic.
            let mut with_base = false;
            if let Some(k) = cur.filter(|_| mark) {
                let current = k.face.unwrap_or(prim);
                with_base = !draws_something(c) || current.covers(dc);
                if !with_base {
                    let at = base_char.filter(|(at, _)| *at >= seg_start);
                    with_base = match (at, matched) {
                        (Some((at, _)), Some((done, stays))) if done == at => stays,
                        (Some((at, b)), _) => {
                            let marks = text.get(at..).unwrap_or("").chars().skip(1).map(sym).take_while(|m| is_mark(*m));
                            let all: String = std::iter::once(b).chain(marks).collect();
                            let stays = if draws_all(current, &all) {
                                true
                            } else if let Some(f) = cluster_face(&all, current, prim, bold, italic) {
                                // The character goes to that face with its marks.
                                if at > seg_start {
                                    segs.push((seg_start, at, k));
                                    seg_start = at;
                                }
                                cur = Some(SegKey { face: (f.id() != prim.id()).then_some(f), ..k });
                                true
                            } else {
                                k.complex || k.rtl
                            };
                            matched = Some((at, stays));
                            stays
                        }
                        (None, _) => k.complex || k.rtl,
                    };
                }
            }
            if !mark {
                base_char = (!c.is_control() && c != OBJ).then_some((i, dc));
            }
            let face = match cur {
                Some(k) if with_base => k.face,
                _ if !complex && (east_asian(c) || (rc.hint_ea && east_asian_when_hinted(c))) && primary_ea.is_some_and(|f| f.covers(c)) => {
                    primary_ea
                }
                _ if prim.covers(dc) || c.is_whitespace() || c.is_control() || c == SOFT_HYPHEN => None,
                // Stay in the fallback face the word started in while it covers the letters.
                Some(SegKey { face: Some(f), .. }) if f.covers(dc) => Some(f),
                // The run's unified East Asian face, when one face covers the whole run.
                _ if !complex && ea_face.is_some() && crate::kinsoku::is_east_asian(c) => ea_face,
                _ if !complex && alias_face.is_some_and(|f| f.covers(dc)) => alias_face,
                _ => doc4me_fonts::FontDb::global().fallback_styled(dc, prim.id(), bold, italic).map(|f| FaceRef::of(&f)),
            };
            // A mark is set in small capitals at the size of the letter it belongs to, so the two
            // stay in one shaping run and compose or position together.
            let small = match cur {
                Some(k) if mark => k.small,
                _ => rc.small_caps && !rc.caps && (c.is_lowercase() || c == ' ' || c == '\u{3000}'),
            };
            let k = SegKey { face, small, complex, rtl };
            match cur {
                Some(p) if p.same(&k) => {}
                Some(p) => {
                    segs.push((seg_start, i, p));
                    seg_start = i;
                    cur = Some(k);
                }
                None => cur = Some(k),
            }
        }
        if let Some(p) = cur {
            segs.push((seg_start, text.len(), p));
        }
        let missing = MissingFonts {
            latin: (primary_r.substituted || !doc4me_fonts::word::names_family(&rc.font, &primary_family)).then_some(rc.font.as_str()),
            complex: rc_cs.as_ref().filter(|_| resolved_cs.is_some_and(|(_, missing)| missing)).map(|r| r.font.as_str()),
            east_asian: wanted_ea.filter(|(_, r)| r.substituted).map(|(font, _)| font),
            names_east_asian: wanted_ea.is_some(),
        };
        self.note_missing_fonts(text, &segs, (primary, primary_cs, primary_ea), &missing);
        for (a, b, key) in segs {
            let Some(sub) = text.get(a..b) else { continue };
            let rc = match (&rc_cs, key.complex) {
                (Some(cs), true) => cs.clone(),
                _ => rc.clone(),
            };
            let rc = &rc;
            let small = key.small;
            // Letters outside complex and East Asian scripts are drawn by the requested font in Word.
            let requested_has = key.face.is_some() && !key.complex && !sub.chars().any(east_asian);
            let pictographs =
                key.face.is_some() && !key.complex && sub.chars().all(|c| is_pictograph(c) || c.is_whitespace()) && sub.chars().any(is_pictograph);
            let stand_in = if key.complex { thai_cs } else { thai_run };
            let si = self.style_for(rc, key.face, small, Piece { thai: key.complex, requested_has, pictographs, stand_in });
            let Some(st) = self.styles.get(si as usize).cloned() else { continue };
            let upper = rc.caps || small;
            // Displayed text: numeral substitution is 1 char → 1 char and a capital may be several;
            // `map_starts` holds where each document char's displayed form starts and `orig_of`
            // maps it back to the char's original byte offset (+ a `sub.len()` sentinel).
            // All Caps and Small Caps draw a letter's full capital, which can be several characters
            // (ß → SS, ﬀ → FF, ŉ → ʼN). A symbol font's codes are symbols, never expanded capitals.
            let expands = upper && !doc4me_doc::symbol_fonts::is_symbol_font(&rc.font) && sub.chars().any(|c| c.to_uppercase().nth(1).is_some());
            let substituted = expands || sub.char_indices().any(|(i, c)| self.numeral_char(&context, a + i, sym(c), key.rtl) != c);
            let mut mapped = String::new();
            let mut map_starts: Vec<usize> = Vec::new();
            let mut orig_of: Vec<usize> = Vec::new();
            if substituted {
                mapped = String::with_capacity(sub.len());
                for (i, c) in sub.char_indices() {
                    map_starts.push(mapped.len());
                    orig_of.push(i);
                    let shown = self.numeral_char(&context, a + i, sym(c), key.rtl);
                    if expands { mapped.extend(shown.to_uppercase()) } else { mapped.push(shown) }
                }
                orig_of.push(sub.len());
            }
            let shape_text = if substituted { mapped.as_str() } else { sub };
            let fit = st.fit;
            // Word sets a no-break space as wide as a space; some fonts draw their own U+00A0
            // glyph wider. Only the shaping changes: line breaking reads the text.
            let map = |c: char| match c {
                '\u{a0}' => ' ',
                c if upper => c.to_uppercase().next().unwrap_or(c),
                c => c,
            };
            let features = run_features(rc, fit.is_some(), key.complex, fit.is_some_and(|f| f.tabular_digits()));
            // Letters join across a change of font or direction inside the run too.
            let around = ShapeContext {
                before: if a == 0 { around.before } else { text.get(..a).unwrap_or("") },
                after: if b == text.len() { around.after } else { text.get(b..).unwrap_or("") },
            };
            let shaped = if use_levels {
                doc4me_fonts::shape_run_in(&st.face, shape_text, &features, map, key.rtl, around)
            } else {
                doc4me_fonts::shape_in(&st.face, shape_text, &features, map, around)
            };
            let k = st.glyph_size() / st.face.upem.max(1.0) as f32;
            let hscale = rc.scale / 100.0;
            // Group glyphs by cluster byte offset; graphemes may span several shaper clusters.
            // Complex-script syllables the graphemes split (Myanmar vowel signs, stacked
            // consonants) stay one cluster: the caret never stops inside them.
            let mut bounds: Vec<usize> = doc4me_doc::cluster::cluster_starts(shape_text);
            if expands {
                // The capitals of one letter (SS for ß) stay one cluster: the caret has no place
                // between them.
                bounds.retain(|b| map_starts.binary_search(b).is_ok());
            }
            let seg_c0 = self.clusters.len();
            let kerned_ltr = para_text && rc.kerned() && !key.rtl && kind_override.is_none_or(|k| k == ClKind::Text);
            let mut unscaled = None;
            let mut gi = 0usize;
            for (bi, &gs) in bounds.iter().enumerate() {
                let ge = bounds.get(bi + 1).copied().unwrap_or(shape_text.len());
                let g0 = self.glyphs.len() as u32;
                let gi0 = gi;
                let mut adv = 0.0f32;
                while let Some(g) = shaped.get(gi) {
                    if g.cluster >= ge {
                        break;
                    }
                    self.glyphs.push(Glyph { gid: g.gid, dx: adv + g.x_offset as f32 * k * hscale, dy: g.y_offset as f32 * k });
                    adv += g.x_advance as f32 * k * hscale;
                    gi += 1;
                }
                let g1 = self.glyphs.len() as u32;
                let s = shape_text.get(gs..ge).unwrap_or("");
                // What kerning added to the advance of a cluster of one glyph: its pair with the
                // next glyph.
                let mut kern = match shaped.get(gi0) {
                    Some(g) if kerned_ltr && fit.is_none() && gi == gi0 + 1 => {
                        let metrics = unscaled.get_or_insert_with(|| st.face.unscaled_metrics());
                        pair_with_next(g, metrics.advance(g.gid)) * k * hscale
                    }
                    _ => 0.0,
                };
                // A substitute for another font sets each cluster on that font's width (its
                // glyphs centred in it) and kerns with that font's pairs.
                if let Some(f) = fit {
                    let widths: Option<f32> = s.chars().map(|c| f.advance(map(c))).sum();
                    if let Some(w) = widths {
                        let w = w * st.size * hscale;
                        let shift = (w - adv) / 2.0;
                        for g in self.glyphs.get_mut(g0 as usize..g1 as usize).into_iter().flatten() {
                            g.dx += shift;
                        }
                        adv = w;
                    }
                    if rc.kerned() {
                        let left = s.chars().rev().find(|c| !is_mark(*c)).map(map);
                        let right = shape_text.get(ge..).and_then(|t| t.chars().next()).map(map);
                        if let (Some(l), Some(r)) = (left, right) {
                            let pair = f.kern(l, r) * st.size * hscale;
                            adv += pair;
                            if kerned_ltr {
                                kern = pair;
                            }
                        }
                    }
                }
                let ch = s.chars().next().unwrap_or(' ');
                let kind = kind_override.unwrap_or(if ch == ' ' || ch == '\u{3000}' {
                    ClKind::Space
                } else if ch == SOFT_HYPHEN {
                    ClKind::Marker
                } else {
                    ClKind::Text
                });
                let adv = if kind == ClKind::Marker { 0.0 } else { adv + rc.spacing };
                let kern = if kind == ClKind::Text { kern } else { 0.0 };
                // Clusters index the document text, never the displayed text.
                let (cs, ce) = if substituted { remap_range(&map_starts, &orig_of, sub.len(), gs, ge) } else { (gs, ge) };
                self.clusters.push(Cluster {
                    start: base + a + cs,
                    end: base + a + ce,
                    adv,
                    kind,
                    style: si,
                    g0,
                    g1: if kind == ClKind::Marker { g0 } else { g1 },
                    break_after: false,
                    obj_h: 0.0,
                    obj_d: 0.0,
                    dot: s == "." || s == ",",
                    blank: kind == ClKind::Text && !s.is_empty() && s.chars().all(char::is_whitespace),
                    kern,
                });
            }
            if para_text {
                self.split_ligature_advances(seg_c0, rc.spacing, key.rtl);
            }
        }
    }

    /// A ligature glyph (fi, ffi, lam-alef) sits on the first cluster of the letters it draws and
    /// the clusters after it have no glyph and no width, so the caret, clicks and selection edges
    /// inside it would all land after the whole glyph. Give each letter an even share of the
    /// glyph's advance, as Word does (WordCraft #1974). The glyph stays on the first cluster; in
    /// right-to-left text that cluster is the rightmost, so the glyph moves back by the other
    /// letters' shares to start at the ligature's left edge. Clusters are graphemes, so a letter
    /// with its marks (a Thai consonant and its tone mark) is never split.
    fn split_ligature_advances(&mut self, from: usize, spacing: f32, rtl: bool) {
        let mut i = from;
        while let Some(head) = self.clusters.get(i) {
            let n = if head.kind == ClKind::Text && head.g1 > head.g0 {
                let rest = self.clusters.get(i + 1..).unwrap_or_default();
                rest.iter().take_while(|c| c.kind == ClKind::Text && c.g1 <= c.g0 && c.adv == spacing).count()
            } else {
                0
            };
            if n == 0 {
                i += 1;
                continue;
            }
            // The letters after the head carry only their character spacing, so the ligature is as
            // wide as its glyph (its own spacing included) and those spacings.
            let share = (head.adv + spacing * n as f32) / (n + 1) as f32;
            let glyphs = head.g0 as usize..head.g1 as usize;
            if share.is_finite() {
                for c in self.clusters.get_mut(i..=i + n).unwrap_or_default() {
                    c.adv = share;
                }
                if rtl {
                    for g in self.glyphs.get_mut(glyphs).unwrap_or_default() {
                        g.dx -= share * n as f32;
                    }
                }
            }
            // The ligature's kerning pair is with the letter after its last one, not inside it.
            if let Some((head, rest)) = self.clusters.get_mut(i..=i + n).and_then(|cs| cs.split_first_mut())
                && let Some(last) = rest.last_mut()
            {
                last.kern = std::mem::take(&mut head.kern);
            }
            i += n + 1;
        }
    }

    /// One cluster for a whole object with its display text (fields, note references).
    fn shape_atomic(&mut self, text: &str, start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        self.shape_pieces(&[text], start, end, rc);
    }

    /// Like `shape_atomic`, but a field's result text wraps after each space as ordinary text does
    /// (a blank field stays whole). Every word is a cluster of the object's `start..end`.
    fn shape_wrappable(&mut self, text: &str, start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        let mut pieces: Vec<&str> = text.split_inclusive(' ').collect();
        if pieces.len() < 2 || text.chars().all(char::is_whitespace) {
            pieces = vec![text];
        }
        self.shape_pieces(&pieces, start, end, rc);
    }

    /// One cluster for each of `pieces` (the text of one object cut into words), the first
    /// pieces being places where a line may end.
    fn shape_pieces(&mut self, pieces: &[&str], start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        for (i, text) in pieces.iter().enumerate() {
            let c0 = self.clusters.len();
            self.shape_one(text, start, end, rc);
            if i + 1 < pieces.len() && self.clusters.len() == c0 + 1 {
                self.wrap_after.push(c0);
            }
        }
    }

    fn shape_one(&mut self, text: &str, start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        let before = self.clusters.len();
        self.shape_with(text, start, rc, None, false);
        let added: Vec<Cluster> = self.clusters.drain(before..).collect();
        let Some(first) = added.first() else {
            let si = self.style(rc, None, false);
            let g = self.glyphs.len() as u32;
            self.clusters.push(Cluster {
                start,
                end,
                adv: 0.0,
                kind: ClKind::Marker,
                style: si,
                g0: g,
                g1: g,
                break_after: false,
                obj_h: 0.0,
                obj_d: 0.0,
                dot: false,
                blank: false,
                kern: 0.0,
            });
            return;
        };
        // Merge into one cluster: rebase glyph dx onto the first cluster, and keep each glyph's
        // text (a ligature's glyph takes the letters of the clusters after it that have none).
        let mut x = 0.0;
        let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
        for c in &added {
            for g in self.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                g.dx += x;
            }
            x += c.adv;
            let (a, b) = (c.start.saturating_sub(start), c.end.saturating_sub(start));
            if c.g1 <= c.g0 {
                let from = ranges.last().map(|r| r.start);
                for r in ranges.iter_mut().rev().take_while(|r| Some(r.start) == from) {
                    r.end = b;
                }
            }
            ranges.extend((c.g0..c.g1).map(|_| a..b));
        }
        let g0 = first.g0;
        let style = first.style;
        let g1 = added.last().map(|c| c.g1).unwrap_or(g0);
        self.shown.push((self.clusters.len(), text.to_string(), ranges));
        let blank = !text.is_empty() && text.chars().all(char::is_whitespace);
        self.clusters.push(Cluster {
            start,
            end,
            adv: x,
            kind: ClKind::Text,
            style,
            g0,
            g1,
            break_after: false,
            obj_h: 0.0,
            obj_d: 0.0,
            dot: false,
            blank,
            kern: 0.0,
        });
    }

    /// Two Lines in One (`w:eastAsianLayout/@w:combine`): `text` (document range `start..end`)
    /// set as two lines of half size within one line, the first half of its characters above the
    /// second, each centred in the width of the longer, between full-size brackets when the run
    /// asks for them. All of it is one piece of the text: the line never breaks inside it.
    fn shape_combined(&mut self, text: &str, start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        let n = text.chars().count();
        let cut = text.char_indices().nth(n.div_ceil(2)).map_or(text.len(), |(i, _)| i);
        let (top, bottom) = text.split_at(cut);
        let mut plain = (**rc).clone();
        plain.east_asian = None;
        let size = plain.size;
        let mut small = plain.clone();
        small.size = (size * 0.5).max(1.0);
        let small = Arc::new(small);
        let brackets = rc.east_asian.and_then(|l| l.brackets.chars());
        let full = Arc::new(plain);
        if let Some((open, _)) = brackets {
            let k = self.clusters.len();
            self.shape_atomic(&open.to_string(), start, end, &full);
            self.keep_with_next.extend(k..self.clusters.len());
        }
        let c0 = self.clusters.len();
        // The second line on the baseline, lowered a little; the first raised a small line above it.
        let (raise, lower) = (size * 0.47, size * 0.09);
        let texts: Vec<&str> = [top, bottom].into_iter().filter(|t| !t.is_empty()).collect();
        let k = match texts.as_slice() {
            [one] => self.shape_overstruck(&[*one], start, end, &small, doc4me_doc::eq::OAlign::Center, 0.0, 0.0),
            _ => {
                let a = self.shape_overstruck(&[top], start, end, &small, doc4me_doc::eq::OAlign::Center, 0.0, raise);
                let b = self.shape_overstruck(&[bottom], start, end, &small, doc4me_doc::eq::OAlign::Center, 0.0, -lower);
                self.merge_stacked(a, b)
            }
        };
        if let Some(k) = k
            && let Some(c) = self.clusters.get_mut(k)
        {
            // The line grows to fit the raised line, as it does for ruby text.
            c.obj_h = raise + size * 0.5 * 0.9;
        }
        if brackets.is_some() {
            self.keep_with_next.extend(c0..self.clusters.len());
        }
        if let Some((_, close)) = brackets {
            self.shape_atomic(&close.to_string(), start, end, &full);
        }
    }

    /// Two clusters just made (`a` before `b`, the last two) as one, each centred in the wider:
    /// returns its index.
    fn merge_stacked(&mut self, a: Option<usize>, b: Option<usize>) -> Option<usize> {
        let (Some(a), Some(b)) = (a, b) else { return a.or(b) };
        if b != a + 1 || b + 1 != self.clusters.len() {
            return Some(b);
        }
        let cb = self.clusters.pop()?;
        let ca = self.clusters.get(a)?.clone();
        let adv = ca.adv.max(cb.adv);
        for (c, glyphs) in [(&ca, ca.g0..ca.g1), (&cb, cb.g0..cb.g1)] {
            let dx = (adv - c.adv) / 2.0;
            for g in self.glyphs.get_mut(glyphs.start as usize..glyphs.end as usize).into_iter().flatten() {
                g.dx += dx;
            }
        }
        // The shown text of `b` follows that of `a`, its ranges moved past `a`'s text.
        if let Some(pos_b) = self.shown.iter().position(|(i, _, _)| *i == b) {
            let (_, tb, rb) = self.shown.remove(pos_b);
            if let Some((_, ta, ra)) = self.shown.iter_mut().find(|(i, _, _)| *i == a) {
                let off = ta.len();
                ra.extend(rb.into_iter().map(|r| r.start + off..r.end + off));
                ta.push_str(&tb);
            }
        }
        let c = self.clusters.get_mut(a)?;
        c.adv = adv;
        c.g1 = cb.g1.max(c.g1);
        c.g0 = c.g0.min(cb.g0);
        Some(a)
    }

    /// Shape `texts` on top of one another as one cluster for `start..end`: each aligned within
    /// the cluster (at least `width` wide) and raised `dy`. Returns the cluster's index.
    #[allow(clippy::too_many_arguments)]
    fn shape_overstruck(
        &mut self,
        texts: &[&str],
        start: usize,
        end: usize,
        rc: &Arc<ResolvedChar>,
        align: doc4me_doc::eq::OAlign,
        width: f32,
        dy: f32,
    ) -> Option<usize> {
        use doc4me_doc::eq::OAlign;
        let (c0, s0) = (self.clusters.len(), self.shown.len());
        for t in texts {
            self.shape_atomic(t, start, end, rc);
        }
        let added: Vec<Cluster> = self.clusters.drain(c0..).collect();
        let shown: Vec<(usize, String, Vec<std::ops::Range<usize>>)> = self.shown.drain(s0..).collect();
        let adv = added.iter().filter(|c| c.kind == ClKind::Text).map(|c| c.adv).fold(width.max(0.0), f32::max);
        let (mut text, mut ranges) = (String::new(), Vec::new());
        let (mut g0, mut g1) = (u32::MAX, 0u32);
        for (ci, t, r) in &shown {
            let Some(c) = added.get(ci.saturating_sub(c0)) else { continue };
            let dx = match align {
                OAlign::Left => 0.0,
                OAlign::Center => (adv - c.adv) / 2.0,
                OAlign::Right => adv - c.adv,
            };
            for g in self.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                g.dx += dx;
                g.dy += dy;
            }
            let off = text.len();
            ranges.extend(r.iter().map(|x| x.start + off..x.end + off));
            text.push_str(t);
            g0 = g0.min(c.g0);
            g1 = g1.max(c.g1);
        }
        let g = self.glyphs.len() as u32;
        let (g0, g1) = if g0 <= g1 { (g0, g1) } else { (g, g) };
        let style = match added.iter().find(|c| c.kind == ClKind::Text) {
            Some(c) => c.style,
            None => self.style(rc, None, false),
        };
        let k = self.clusters.len();
        if !text.is_empty() {
            self.shown.push((k, text, ranges));
        }
        self.clusters.push(Cluster {
            start,
            end,
            adv,
            kind: ClKind::Text,
            style,
            g0,
            g1,
            break_after: false,
            obj_h: 0.0,
            obj_d: 0.0,
            dot: false,
            blank: false,
            kern: 0.0,
        });
        Some(k)
    }
}

/// Lay out an `EQ \o` field (ECMA-376 Part 1 §17.16.5.20): its arguments drawn on top of one
/// another, as one cluster. An enclosure symbol among them (○ □ △ ◇, see
/// [`doc4me_doc::eq::EncloseShape`]) is drawn as a shape around the text rather than as a
/// glyph, so it never depends on the font: "shrink text" scales the text to fit inside a shape
/// one em high, "enlarge symbol" grows the shape around text at its own size.
fn overstrike(
    b: &mut Builder,
    o: &doc4me_doc::eq::Overstrike,
    instr: &str,
    start: usize,
    end: usize,
    rc: &Arc<ResolvedChar>,
    enclosures: &mut Vec<(usize, Enclosed)>,
) {
    use doc4me_doc::eq::{EncloseShape, EncloseStyle, Enclosure};
    use doc4me_doc::para::ShapeKind;
    let shapes: Vec<EncloseShape> = o.args.iter().filter_map(|a| EncloseShape::from_symbol(a)).collect();
    let texts: Vec<&str> = o.args.iter().filter(|a| !a.is_empty() && EncloseShape::from_symbol(a).is_none()).map(String::as_str).collect();
    let Some(shape) = shapes.first().copied() else {
        b.shape_overstruck(&texts, start, end, rc, o.align, 0.0, 0.0);
        return;
    };
    let style = Enclosure::parse(instr).map(|e| e.style).unwrap_or_default();
    let s = rc.size.clamp(1.0, 1638.0);
    // The widest text at the run's own size.
    let (c0, g0, s0) = (b.clusters.len(), b.glyphs.len(), b.shown.len());
    for t in &texts {
        b.shape_atomic(t, start, end, rc);
    }
    let w0 = b.clusters.get(c0..).map(|cs| cs.iter().map(|c| c.adv).fold(0.0f32, f32::max)).unwrap_or(0.0).max(0.0);
    b.clusters.truncate(c0);
    b.glyphs.truncate(g0);
    b.shown.truncate(s0);
    b.wrap_after.retain(|&k| k < c0);
    // The shape's box (`bw` × `bh`, centred `cy` above the baseline) and the text's size.
    let cy = s * 0.34;
    let (bw, bh, size) = match style {
        EncloseStyle::Shrink => {
            // Room for the text inside each shape: (height, width) as fractions of the box.
            let (fh, fw) = match shape {
                EncloseShape::Circle => (0.62, 0.7),
                EncloseShape::Square => (0.68, 0.78),
                EncloseShape::Triangle => (0.45, 0.5),
                EncloseShape::Diamond => (0.5, 0.55),
            };
            let bh = s * 1.05;
            let mut t = s * fh;
            if w0 > 0.0 && w0 * t / s > bh * fw {
                t = bh * fw * s / w0;
            }
            (bh, bh, t.max(s * 0.2))
        }
        EncloseStyle::Enlarge => {
            let (kh, kw) = match shape {
                EncloseShape::Circle => (1.4, 1.4),
                EncloseShape::Square => (1.3, 1.3),
                EncloseShape::Triangle => (1.75, 2.0),
                EncloseShape::Diamond => (1.7, 1.8),
            };
            let bh = s * kh;
            (bh.max(w0 * kw), bh, s)
        }
    };
    // A triangle's middle is low; the text sits there.
    let ty = if shape == EncloseShape::Triangle { cy - bh * 0.13 } else { cy };
    let trc = if (size - rc.size).abs() > 0.01 {
        let mut r = (**rc).clone();
        r.size = size;
        Arc::new(r)
    } else {
        rc.clone()
    };
    let pad = s * 0.05;
    let Some(k) = b.shape_overstruck(&texts, start, end, &trc, o.align, bw + 2.0 * pad, ty - size * 0.34) else { return };
    let adv = b.clusters.get(k).map(|c| c.adv).unwrap_or(bw);
    let kind = match shape {
        EncloseShape::Circle => ShapeKind::Ellipse,
        EncloseShape::Square => ShapeKind::Rectangle,
        EncloseShape::Triangle => ShapeKind::Triangle,
        EncloseShape::Diamond => ShapeKind::Diamond,
    };
    let stroke = (s * 0.06).clamp(0.4, 4.0);
    enclosures.push((k, Enclosed { kind, x: (adv - bw) / 2.0, top: cy + bh / 2.0, w: bw, h: bh, stroke, cross: false }));
}

impl Builder<'_> {
    /// One cluster for ruby `base` text (an [`InlineObject::Ruby`] at `start..end`), as wide as the
    /// wider of the base and the ruby, with the ruby text laid out over it by `align`. The line
    /// grows to fit the ruby through the cluster's `obj_h`.
    #[allow(clippy::too_many_arguments)]
    fn ruby(
        &mut self,
        base: &str,
        ruby: &str,
        align: RubyAlign,
        raise: f32,
        start: usize,
        end: usize,
        rc: &Arc<ResolvedChar>,
        ruby_rc: &Arc<ResolvedChar>,
    ) -> Option<RubyLayout> {
        self.shape_atomic(base, start, end, rc);
        let ci = self.clusters.len().checked_sub(1)?;
        let (bc, bg) = (self.clusters.len(), self.glyphs.len());
        self.shape_with(ruby, 0, ruby_rc, None, false);
        let cl: Vec<Cluster> = self.clusters.drain(bc..).collect();
        let ruby_w: f32 = cl.iter().map(|c| c.adv).sum();
        let base_w = self.clusters.get(ci).map_or(0.0, |c| c.adv);
        let w = base_w.max(ruby_w);
        let n = cl.len().max(1) as f32;
        // Where the narrower text starts, and the extra gap between its letters (ruby only).
        let lead = |room: f32| match align {
            RubyAlign::Left => 0.0,
            RubyAlign::Right | RubyAlign::RightVertical => room,
            _ => room / 2.0,
        };
        let (x0, gap) = match align {
            RubyAlign::DistributeLetter if cl.len() > 1 => (0.0, (w - ruby_w) / (n - 1.0)),
            RubyAlign::DistributeSpace => ((w - ruby_w) / n / 2.0, (w - ruby_w) / n),
            _ => (lead(w - ruby_w), 0.0),
        };
        let mut glyphs = Vec::new();
        let mut ranges = Vec::new();
        let mut x = x0;
        for c in &cl {
            for g in self.glyphs.get(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                glyphs.push((c.style, Glyph { dx: g.dx + x, ..*g }));
                ranges.push(c.start..c.end);
            }
            x += c.adv + gap;
        }
        self.glyphs.truncate(bg);
        // The base text centres (or aligns) under a wider ruby.
        let shift = lead(w - base_w);
        let ascent = cl.iter().filter_map(|c| self.styles.get(c.style as usize)).map(|s| s.ascent).fold(0.0f32, f32::max);
        let c = self.clusters.get_mut(ci)?;
        for g in self.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
            g.dx += shift;
        }
        c.adv = w;
        c.obj_h = raise + ascent;
        Some(RubyLayout { cluster: ci, glyphs, text: ruby.to_string(), ranges, raise })
    }
}

/// Whether text with this formatting is left out of the layout: hidden text unless it is shown, and
/// tracked deletions in the final text. It takes no room, draws nothing and is no place to break.
pub(crate) fn left_out(doc: &Document, rc: &ResolvedChar, show_hidden: bool, hide_deleted: crate::HideDeleted) -> bool {
    (rc.hidden && !show_hidden) || hide_deleted.hides(doc, rc.del)
}

/// The paragraph's text less what is left out of the layout, when it has letters that take their
/// form from their neighbours: a letter joins the next one on the page, across a change of
/// formatting and past text that isn't shown. `None` when nothing in it joins.
fn joining_text(p: &Paragraph, env: &ParaEnv, resolve: &impl Fn(&CharProps) -> Arc<ResolvedChar>) -> Option<String> {
    if p.runs.len() < 2 || p.text.is_ascii() || !p.text.chars().any(doc4me_fonts::joins_cursively) {
        return None;
    }
    let mut shown = String::with_capacity(p.text.len());
    for (range, props) in p.run_ranges() {
        if !left_out(env.doc, &resolve(props), env.show_hidden, env.hide_deleted)
            && let Some(run) = p.text.get(range)
        {
            shown.push_str(run);
        }
    }
    Some(shown)
}

/// ODF keeps a paragraph's padding on a side without a border (XSL's box model; Word drops it):
/// the room it takes is added to the spacing above or below, or to the indent beside.
fn odf_padding(rp: &mut ResolvedPara) {
    let [top, left, bottom, right] = rp.padding;
    rp.space_before += top;
    rp.space_after += bottom;
    // Padding is on a physical side, the indents on a logical one: in a right-to-left paragraph
    // the left padding is at its end.
    let (start, end) = if rp.bidi { (right, left) } else { (left, right) };
    rp.indent_left += start;
    rp.indent_right += end;
}

/// Lay out one paragraph.
pub fn layout_para(p: &Paragraph, env: &ParaEnv) -> ParaLayout {
    let doc = env.doc;
    let mut rp = doc.styles.resolve_para_in(&p.props, env.table.map(|t| &t.para));
    // Before Word 2013 layout (compatibility mode 15) a row split across pages divides its cells'
    // text at any line: widow/orphan control doesn't apply in a table.
    if env.table.is_some() && doc.settings.compat_mode < doc4me_doc::COMPAT_MODE_CURRENT {
        rp.widow_control = false;
    }
    // An empty paragraph that ends a section shows neither.
    if p.text.is_empty() && p.section.is_some() {
        (rp.shading, rp.borders) = (None, None);
    }
    if let Some(spacing) = env.read_line_spacing.filter(|s| s.is_finite() && (1.0..=2.0).contains(s)) {
        rp.line_spacing = doc4me_doc::props::LineSpacing::Multiple(spacing);
    }
    let para_style = p.props.style.as_deref();
    let table_chr = env.table.map(|t| &t.chr);
    // Spacing in lines: a line is the section's line pitch when it has a line grid.
    if rp.space_lines.iter().any(|l| *l != 0.0) {
        rp.set_line_unit(env.grid.line.unwrap_or(doc4me_doc::resolve::LINE_UNIT));
    }
    // Indents in characters are measured in the paragraph mark's font size.
    if rp.indent_chars.iter().any(|c| *c != 0.0) {
        rp.set_char_unit(doc.styles.resolve_char_in(para_style, table_chr, &p.mark).size);
    }
    // List level indents apply unless the paragraph sets its own; and when the paragraph is in
    // the list through its style (no numbering of its own), unless that style sets them: Word puts
    // the list's indents under the style's (govuk-046: style "Number 3" indents 36 pt with a 36 pt
    // hanging indent, its list level 56.55/38.7 pt; Word's lines start 36 pt in).
    if let Some((_, lvl)) = &env.label {
        // Only the style that brings the list, or one based on it, counts: indents inherited from
        // further up the chain stay under the list's (zenodo-067: "Liste puces - Noir" sets the
        // list, its base style the indents; Word's lines follow the list level).
        let chain = para_style.map(|s| doc.styles.chain(s)).unwrap_or_default();
        let lister = chain.iter().rposition(|s| s.para.numbering.is_some());
        let own = match lister {
            Some(i) if p.props.numbering.is_none() => chain.get(i..).unwrap_or_default(),
            _ => &[],
        };
        let style_left = own.iter().any(|s| s.para.indent_left.is_some() || s.para.indent_left_chars.is_some_and(|c| c != 0.0));
        let style_first = own.iter().any(|s| s.para.indent_first.is_some() || s.para.indent_first_chars.is_some_and(|c| c != 0.0));
        if p.props.indent_left.is_none() && p.props.indent_left_chars.is_none_or(|c| c == 0.0) && !style_left {
            rp.indent_left = lvl.indent;
        }
        if p.props.indent_first.is_none() && p.props.indent_first_chars.is_none_or(|c| c == 0.0) && !style_first {
            rp.indent_first = -lvl.hanging;
        }
    }
    // ODF (XSL's box model): padding takes room whether or not a side has a border.
    if doc.settings.odf.is_some() {
        odf_padding(&mut rp);
    }
    let resolve = |c: &CharProps| -> Arc<ResolvedChar> { Arc::new(doc.styles.resolve_char_in(para_style, table_chr, c)) };
    let levels = bidi_levels(&p.text, rp.bidi);
    // A superscript or subscript paragraph mark keeps its full size's line height: Word gives an
    // empty paragraph whose mark is superscript the same height as one with a plain mark
    // (zenodo-022: 13 such 11pt Overpass paragraphs under a diagram's text boxes take 13.58pt
    // each, not the shrunken glyphs' 8.8pt).
    let mark_rc = match resolve(&p.mark) {
        rc if rc.vert_align != doc4me_doc::props::VertAlign::Baseline => {
            Arc::new(ResolvedChar { vert_align: doc4me_doc::props::VertAlign::Baseline, ..(*rc).clone() })
        }
        rc => rc,
    };
    let legacy_calibri = doc.settings.app_version == Some(14) && mark_rc.font.eq_ignore_ascii_case("Calibri");
    let mut b = Builder {
        env,
        legacy_calibri,
        exact_lines: matches!(rp.line_spacing, doc4me_doc::props::LineSpacing::Exactly(_)),
        styles: Vec::new(),
        style_index: Default::default(),
        glyphs: Vec::new(),
        clusters: Vec::new(),
        levels,
        shown: Vec::new(),
        substituted: Vec::new(),
        wrap_after: Vec::new(),
        keep_with_next: Vec::new(),
    };
    let mark_style = b.style(&mark_rc, None, false);
    let mut has_page_fields = false;
    let mut notes = Vec::new();
    let mut obj_index = 0usize;
    // Drop cap: the first character, sized so its capital spans `lines` lines.
    let drop_first = (rp.drop_cap > 0)
        .then(|| p.text.chars().next())
        .flatten()
        .filter(|c| !matches!(*c, '\t' | LINE_BREAK | PAGE_BREAK | COLUMN_BREAK | OBJ | '\r' | ' '))
        .map(|_| doc4me_doc::cluster::drop_cap_len(&p.text))
        .filter(|len| p.text.len() > *len);
    let mut drop_cap = None;
    let mut drop_cap_w = 0.0;
    let mut maths = Vec::new();
    let mut inline_boxes = Vec::new();
    let mut ptabs = Vec::new();
    let mut break_clears = Vec::new();
    let mut enclosures = Vec::new();
    let mut rubies = Vec::new();
    let mut displays = Vec::new();
    let mut eq_counter = env.eq_number;
    let math_props = doc.settings.math.clone().unwrap_or_default();
    // The byte ranges of runs left out of the layout, in order, adjacent runs merged.
    let mut left: Vec<std::ops::Range<usize>> = Vec::new();
    // Each run's proofing language and whether it is checked (spelling, grammar, hyphenation).
    let mut runs: Vec<ProofRun> = Vec::new();
    let shown = joining_text(p, env, &resolve);
    // How far into `shown` the runs so far reach, and where the text a letter may join starts
    // (after a drop cap).
    let (mut shown_at, mut shown_floor) = (0usize, 0usize);
    for (range, props) in p.run_ranges() {
        let rc = resolve(props);
        runs.push(ProofRun::of(range.clone(), &rc));
        let Some(text) = p.text.get(range.clone()) else { continue };
        if left_out(b.env.doc, &rc, b.env.show_hidden, b.env.hide_deleted) {
            match left.last_mut() {
                Some(last) if last.end == range.start => last.end = range.end,
                _ => left.push(range.clone()),
            }
            let si = b.style(&rc, None, false);
            let g = b.glyphs.len() as u32;
            // Word still prints the note of a hidden reference mark (and numbers it); a deleted
            // reference is gone from the final text, note and all.
            let keeps_notes = !b.env.hide_deleted.hides(b.env.doc, rc.del);
            for (i, c) in text.char_indices() {
                let mut note = None;
                if c == OBJ {
                    if let Some(InlineObject::NoteRef { id, .. }) = p.objects.get(obj_index)
                        && keeps_notes
                    {
                        note = Some(*id);
                    }
                    obj_index += 1;
                }
                if let Some(id) = note {
                    notes.push((b.clusters.len(), id));
                }
                b.clusters.push(Cluster {
                    start: range.start + i,
                    end: range.start + i + c.len_utf8(),
                    adv: 0.0,
                    kind: ClKind::Marker,
                    style: si,
                    g0: g,
                    g1: g,
                    break_after: false,
                    obj_h: 0.0,
                    obj_d: 0.0,
                    dot: false,
                    blank: false,
                    kern: 0.0,
                });
            }
            continue;
        }
        let mut seg = 0;
        // The text shown on either side of this run: its first and last letters may join it.
        let shown_start = shown_at;
        shown_at = shown_start.saturating_add(text.len());
        let (mut prior, after) = match &shown {
            Some(s) => (s.get(shown_floor.min(shown_start)..shown_start).unwrap_or(""), s.get(shown_at..).unwrap_or("")),
            None => ("", ""),
        };
        if range.start == 0
            && let Some(cap_len) = drop_first
            && let Some(first) = text.get(..cap_len.min(text.len()))
        {
            // The lines it spans are as far apart as this text's lines: the font's line height under
            // the paragraph's spacing, on the line grid when it snaps (as `break_lines` does).
            // Thai and other complex-script letters have a font and size of their own.
            let own = if first.chars().any(|c| rc.uses_complex(c)) { Arc::new(rc.complex()) } else { rc.clone() };
            let si = b.style(&own, None, false);
            let natural = b.styles.get(si as usize).map_or(own.size * 1.2, |st| st.ascent + st.descent);
            let grid = Some(&env.grid).filter(|g| g.line.is_some() && rp.snap_to_grid);
            let line_h = match (rp.line_spacing, grid) {
                (LineSpacing::Multiple(m), Some(g)) => g.snap_height(natural) * m,
                (LineSpacing::AtLeast(v), Some(g)) => g.snap_height(natural).max(v),
                (LineSpacing::Multiple(m), None) => natural * m,
                (LineSpacing::AtLeast(v), None) => natural.max(v),
                (LineSpacing::Exactly(v), _) => v,
            }
            .max(1.0);
            let lines = rp.drop_cap as f32;
            // Capital height is ~0.7 em: the letter's cap spans from line 1's caps to line N's baseline.
            let mut big = (*rc).clone();
            // `clamp` would panic here when the text itself is larger than 1000 pt.
            big.size = (((lines - 1.0) * line_h + own.size * 0.7) / 0.7).min(1000.0).max(own.size);
            big.size_cs = big.size;
            let before = b.clusters.len();
            b.shape(first, 0, &Arc::new(big), None);
            let w: f32 = b.clusters.get(before..).map(|c| c.iter().map(|c| c.adv).sum()).unwrap_or(0.0);
            // In the margin the lines beside it keep their indent.
            let indent = if rp.drop_cap_margin { 0.0 } else { w + rp.drop_cap_distance.unwrap_or(rc.size * doc4me_doc::resolve::DROP_CAP_GAP) };
            drop_cap = Some((b.clusters.len() - before, rp.drop_cap, indent));
            drop_cap_w = w;
            // The letter hangs beside the text; lines flow at the indent `break_lines` adds.
            for c in b.clusters.iter_mut().skip(before) {
                c.adv = 0.0;
            }
            seg = first.len();
            // A drop cap is drawn apart from its word: nothing after it joins it, in this run or
            // in the runs after it.
            shown_floor = shown_start.saturating_add(seg);
            prior = "";
        }
        for (i, c) in text.char_indices() {
            if i < seg {
                continue;
            }
            let special = matches!(c, '\t' | LINE_BREAK | PAGE_BREAK | COLUMN_BREAK | OBJ | '\r');
            if !special {
                continue;
            }
            if let Some(s) = text.get(seg..i) {
                b.shape_around(s, range.start + seg, &rc, None, true, ShapeContext { before: prior, after: "" });
            }
            // Nothing joins past a break or an object.
            prior = "";
            seg = i + c.len_utf8();
            let (start, end) = (range.start + i, range.start + i + c.len_utf8());
            let si = b.style(&rc, None, false);
            let g = b.glyphs.len() as u32;
            let push = |b: &mut Builder, kind: ClKind, adv: f32, h: f32| {
                b.clusters.push(Cluster {
                    start,
                    end,
                    adv,
                    kind,
                    style: si,
                    g0: g,
                    g1: g,
                    break_after: false,
                    obj_h: h,
                    obj_d: 0.0,
                    dot: false,
                    blank: false,
                    kern: 0.0,
                })
            };
            match c {
                '\t' => push(&mut b, ClKind::Tab, 0.0, 0.0),
                LINE_BREAK | '\r' => {
                    push(&mut b, ClKind::LineBreak, 0.0, 0.0);
                    if let Some(clear) = props.break_clear.filter(|c| *c != BreakClear::None) {
                        break_clears.push((b.clusters.len().saturating_sub(1), clear));
                    }
                }
                PAGE_BREAK => push(&mut b, ClKind::PageBreak, 0.0, 0.0),
                COLUMN_BREAK => push(&mut b, ClKind::ColumnBreak, 0.0, 0.0),
                _ => {
                    let k = obj_index;
                    obj_index += 1;
                    match p.objects.get(k) {
                        Some(o) if o.is_drawing() => {
                            if let Some((w, h, float)) = o.frame()
                                && float.wrap == doc4me_doc::para::Wrap::Inline
                                // A hidden one takes no room, and its line doesn't draw it.
                                && !float.hidden
                            {
                                // A picture wider than the line keeps its size, as in Word: it runs past
                                // the margin and the page edge clips it (see `ParaEnv::fit_objects`).
                                let maxw = (env.width - rp.indent_left.max(0.0) - rp.indent_right.max(0.0)).max(18.0);
                                // A horizontal rule fills its line; measuring a table column (an
                                // unbounded line), one across a share of its line asks for no width.
                                let w = match o {
                                    InlineObject::Shape { extra, .. } => match extra.hr {
                                        Some(_) if env.width < crate::table::MEASURE_WIDE => maxw,
                                        Some(hr) if hr.pct > 0.0 => 1.0,
                                        _ => w,
                                    },
                                    _ => w,
                                };
                                let h = env.fitted.iter().find(|(i, _)| *i == k).map_or(h, |(_, h)| *h);
                                // ODF uses the drawing's full height.
                                // Word drops what a height has past a whole twip (2,661,310 EMU, 209.552 pt,
                                // is drawn 209.55 pt high). In whole EMUs first: the points stored may
                                // be a rounding short of the twip.
                                let h =
                                    if env.doc.settings.odf.is_some() { h } else { (((h as f64 * 12_700.0).round() / 635.0).floor() / 20.0) as f32 };
                                let (w, h) = (w.clamp(1.0, 4000.0), h.clamp(1.0, 4000.0));
                                let s = if env.fit_objects && w > maxw { maxw / w } else { 1.0 };
                                // The line makes room for the picture's extent and its effect extent
                                // only, as Word does: Word writes a rotated picture's turned bounds and
                                // its shadows there (zenodo-085's picture turned 5° with no effect
                                // extent takes just its height in Word's PDF, 32.7 pt less than its
                                // turned bounds). Rotating in Doc4Me fills it in the same way.
                                let [el, et, er, eb] = float.effect_extent();
                                let (px, py) = float.bare_pad(w * s, h * s, env.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT);
                                if matches!(o, InlineObject::Shape { kind: doc4me_doc::para::ShapeKind::TextBox, .. }) {
                                    inline_boxes.push(k);
                                }
                                push(&mut b, ClKind::Object(k), (w * s + el + er + 2.0 * px).max(1.0), (h * s + et + eb + 2.0 * py).max(1.0));
                                // Raised or lowered with its run (`w:position`), as in Word.
                                if let Some(c) = b.clusters.last_mut() {
                                    c.obj_d = 0.0 - doc4me_geom::finite(rc.position).clamp(-4000.0, 4000.0);
                                }
                            } else {
                                push(&mut b, ClKind::Object(k), 0.0, 0.0);
                            }
                        }
                        Some(InlineObject::Field { instr, result, code, form, .. }) => {
                            if env.field_codes != *code {
                                // The code in braces on grey, like Word's field shading.
                                let mut shaded = (*rc).clone();
                                if shaded.highlight.is_none() && shaded.shading.is_none() {
                                    shaded.shading = Some(FIELD_SHADING);
                                }
                                b.shape_atomic(&field_code_text(instr), start, end, &Arc::new(shaded));
                            } else {
                                match doc4me_doc::eq::parse_overstrike(instr) {
                                    Some(o) => overstrike(&mut b, &o, instr, start, end, &rc, &mut enclosures),
                                    None => match form.as_deref() {
                                        // A legacy form field shows its box, chosen entry or text
                                        // (a sized check box at its own size).
                                        Some(f) => {
                                            let t = f.display(result);
                                            let mut look = (*rc).clone();
                                            if env.form_shading && look.highlight.is_none() && look.shading.is_none() {
                                                look.shading = Some(FIELD_SHADING);
                                            }
                                            let look = Arc::new(look);
                                            if let doc4me_doc::form::FormKind::CheckBox { size, .. } = f.kind {
                                                // Word draws a check box itself, a square of the box's
                                                // size (its own, or the text's) stroked 0.06 of it, on
                                                // the line of the run's font at the run's size, with no
                                                // text: govuk-020's 11 pt Arial lines with a box step
                                                // 12.6 pt in Word's PDF like those without, and
                                                // govuk-031's 12 pt boxes in 11 pt text are paths 11.5
                                                // pt square from 10.9 pt above the baseline, stroked
                                                // 0.72 pt. An em space holds its place; the square
                                                // (crossed when checked) is drawn over it.
                                                let side_of = size.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(look.size).clamp(1.0, 1584.0);
                                                let k0 = b.clusters.len();
                                                b.shape_wrappable("\u{2003}", start, end, &look);
                                                // A box bigger than the text makes the line as tall as
                                                // the text's font's line at the box's size, below the
                                                // baseline: govuk-031's rows of 12 pt boxes in 11 pt
                                                // Arial are as tall as 12 pt Arial lines in Word's PDF,
                                                // their boxes standing on the 11 pt text's baseline.
                                                if side_of > look.size
                                                    && let Some(c) = b.clusters.get_mut(k0)
                                                    && let Some(st) = b.styles.get(c.style as usize)
                                                {
                                                    let k = side_of / look.size.max(0.01);
                                                    c.obj_d = c.obj_d.max((st.ascent + st.descent) * k - st.ascent);
                                                }
                                                if let Some(adv) = b.clusters.get(k0).map(|c| c.adv) {
                                                    let side = side_of * 0.96;
                                                    enclosures.push((
                                                        k0,
                                                        Enclosed {
                                                            kind: doc4me_doc::para::ShapeKind::Rectangle,
                                                            x: (adv - side) / 2.0,
                                                            top: side_of * 0.91,
                                                            w: side,
                                                            h: side,
                                                            stroke: (side_of * 0.06).clamp(0.25, 12.0),
                                                            cross: f.checked() == Some(true),
                                                        },
                                                    ));
                                                }
                                            } else {
                                                b.shape_wrappable(&t, start, end, &look);
                                            }
                                        }
                                        None => {
                                            let (t, page_dep) = field_text_on(instr, result, env.fields, env.fields.page_at(start));
                                            has_page_fields |= page_dep;
                                            b.shape_wrappable(&t, start, end, &linked(&rc, instr));
                                        }
                                    },
                                }
                            }
                        }
                        Some(InlineObject::NoteRef { kind, id, custom }) => {
                            let num = if custom.is_empty() {
                                let fmt = match kind {
                                    NoteKind::Footnote => doc.settings.footnote_format,
                                    NoteKind::Endnote => doc.settings.endnote_format,
                                };
                                env.fields.note_mark(*id, fmt)
                            } else {
                                custom.clone()
                            };
                            let mut sup = (*rc).clone();
                            sup.vert_align = doc4me_doc::props::VertAlign::Superscript;
                            let trailing = p.props_of_char(end);
                            let tracked_separator = p.text.get(end..).is_some_and(|t| t.starts_with(' '))
                                && trailing.position.is_some_and(|rise| rise > 0.0)
                                && trailing.spacing.is_some_and(|spacing| spacing > 0.0)
                                && (sup.font.eq_ignore_ascii_case("Arial") || sup.font.eq_ignore_ascii_case("ArialMT"));
                            if tracked_separator {
                                // A tracked, raised separator and its mark share Word's
                                // printer sizing. Keep the baseline, round two thirds of
                                // the mark's parent size to the closest 600 dpi increment.
                                let rise = sup.baseline_shift();
                                sup.size = (sup.size * (2.0 / 3.0) / 0.12).round() * 0.12 / 0.65;
                                sup.position += rise - sup.baseline_shift();
                            }
                            b.shape_atomic(&num, start, end, &Arc::new(sup));
                            // The reference mark has a small inset when it is attached to a word.
                            // Word's raised Arial footnote marks are offset by about 0.4 pt at 8 pt.
                            if (tracked_separator || p.text.get(..start).and_then(|text| text.chars().next_back()).is_some_and(char::is_alphanumeric))
                                && let Some(cluster) = b.clusters.last_mut()
                                && let Some(style) = b.styles.get(cluster.style as usize)
                            {
                                let inset = style.glyph_size() * if tracked_separator { 0.067 } else { 0.05 };
                                cluster.adv += inset;
                                for glyph in b.glyphs.get_mut(cluster.g0 as usize..cluster.g1 as usize).into_iter().flatten() {
                                    glyph.dx += inset;
                                }
                            }
                            notes.push((b.clusters.len().saturating_sub(1), *id));
                        }
                        Some(InlineObject::Equation { linear, display, math }) => {
                            let avail = (env.width - rp.indent_left.max(0.0) - rp.indent_right.max(0.0)).max(12.0);
                            let ml = crate::math::layout_equation_with_font_aliases(
                                math,
                                linear,
                                &rc,
                                *display,
                                avail,
                                &math_props,
                                &doc.font_aliases,
                                &mut eq_counter,
                            );
                            let st = b.styles.get(si as usize);
                            // The line is at least as tall as the text around it, and as Cambria
                            // Math's line, which Word sets equations in.
                            let (a, d) = st.map(|s| (s.ascent, s.descent)).unwrap_or((0.0, 0.0));
                            let (ma, md) = doc4me_fonts::word::math_line(f64::from(rc.draw_size()));
                            let (a, d) = (a.max(ma as f32), d.max(md as f32));
                            b.clusters.push(Cluster {
                                start,
                                end,
                                adv: ml.width,
                                kind: ClKind::Object(k),
                                style: si,
                                g0: g,
                                g1: g,
                                break_after: false,
                                obj_h: {
                                    // Word 2013 layout (compatibility mode 15) puts Cambria Math's
                                    // line gap above an equation reaching past its ascent
                                    // (zenodo-044); earlier layout doesn't: zenodo-108 (mode 14)
                                    // has its display sums and fractions, and the lines holding
                                    // 10⁻¹⁰ and x², at their bare height in Word's PDF.
                                    if doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT {
                                        let (hhea, gap) = doc4me_fonts::word::math_gap(f64::from(rc.draw_size()));
                                        (ml.ascent.max(hhea as f32) + gap as f32).max(a).max(0.01)
                                    } else {
                                        ml.ascent.max(a).max(0.01)
                                    }
                                },
                                obj_d: ml.descent.max(d),
                                dot: false,
                                blank: false,
                                kern: 0.0,
                            });
                            if *display {
                                displays.push((b.clusters.len() - 1, math.jc));
                            }
                            maths.push((k, Arc::new(ml)));
                        }
                        // A note separator's line: a short one, or one across the column.
                        Some(o) if o.as_note_separator().is_some() => {
                            let cont = o.as_note_separator() == Some(true);
                            let maxw = (env.width - rp.indent_left.max(0.0) - rp.indent_right.max(0.0)).max(1.0);
                            push(&mut b, ClKind::Object(k), if cont { maxw } else { crate::NOTE_SEP_W.min(maxw) }, 0.0);
                        }
                        Some(InlineObject::Ruby { base, ruby, align, size, raise, props: ruby_props, .. }) => {
                            let mut rr = (*resolve(&props.clone().overlaid(ruby_props))).clone();
                            let size = if size.is_finite() { size.clamp(1.0, 1584.0) } else { rc.size * 0.5 };
                            (rr.size, rr.size_cs, rr.position) = (size, size, 0.0);
                            rr.vert_align = doc4me_doc::props::VertAlign::Baseline;
                            let raise = if raise.is_finite() { raise.clamp(0.0, 1584.0) } else { rc.size };
                            if let Some(r) = b.ruby(base, ruby, *align, raise, start, end, &rc, &Arc::new(rr)) {
                                rubies.push(r);
                            }
                        }
                        Some(InlineObject::Opaque { text, .. }) => b.shape_atomic(text, start, end, &rc),
                        Some(InlineObject::PositionalTab { align, relative_to, leader }) => {
                            push(&mut b, ClKind::Tab, 0.0, 0.0);
                            ptabs.push((b.clusters.len() - 1, *align, *relative_to, *leader));
                        }
                        _ => push(&mut b, ClKind::Marker, 0.0, 0.0),
                    }
                }
            }
        }
        if let Some(s) = text.get(seg..) {
            // Two Lines in One: the run's text as two half-size lines within one line.
            if rc.east_asian.is_some_and(|l| l.combine) && !s.is_empty() && !s.contains(OBJ) {
                b.shape_combined(s, range.start + seg, range.end, &rc);
            } else {
                b.shape_around(s, range.start + seg, &rc, None, true, ShapeContext { before: prior, after });
            }
        }
    }
    fit_text(&mut b);
    if env.doc.settings.char_spacing.compresses() {
        compress_punctuation(&mut b, &p.text);
    }
    if rp.snap_to_grid {
        snap_chars(&mut b, &p.text, &env.grid);
    }
    // Text snapping to every cell of a character grid (`snapToChars`) keeps to its cells. On a
    // `linesAndChars` grid Word keeps the automatic space, as on a line grid.
    let auto_space = if p.text.is_ascii() && b.shown.is_empty() || (rp.snap_to_grid && env.grid.snap_all && env.grid.chars.is_some()) {
        Vec::new()
    } else {
        // Each run's end byte and the East Asian font it names, when that is installed.
        let ea: Vec<(usize, Option<FaceRef>)> = if rp.auto_space_de || rp.auto_space_dn {
            p.run_ranges()
                .map(|(range, props)| {
                    let rc = resolve(props);
                    let face = rc.font_ea.as_deref().filter(|f| !f.trim().is_empty()).map(|f| {
                        let family = script_font_for_document(env.doc, f);
                        (doc4me_fonts::word::resolve(&family, rc.bold, rc.italic), doc4me_fonts::word::names_family(f, &family))
                    });
                    (range.end, face.filter(|(r, named)| *named && !r.substituted).map(|(r, _)| r.face))
                })
                .collect()
        } else {
            Vec::new()
        };
        let ea_lacks =
            |at: usize, c: char| ea.get(ea.partition_point(|(end, _)| *end <= at)).and_then(|(_, face)| *face).is_some_and(|f: FaceRef| !f.covers(c));
        auto_space(&mut b, &p.text, rp.auto_space_de, rp.auto_space_dn, ea_lacks)
    };
    // Break opportunities and hyphenation points come from the text as laid out: hidden text that is
    // not shown and, without markup, tracked deletions are left out, so a space or soft hyphen there
    // is no place to break, and words are hyphenated as they read.
    // The text and, for each char of it, its end there and in `p.text`.
    // Zero-width markers (field, bookmark, comment and content-control boundaries) are left out
    // too: Word breaks as if they weren't there, so a citation field's end between ")" and ","
    // is no place to start a line (zenodo-174: lines began with "," and ".").
    let markers = p.objects.iter().any(InlineObject::is_marker);
    let (text, ends): (std::borrow::Cow<str>, Vec<(usize, usize)>) = if left.is_empty() && !markers {
        (p.text.as_str().into(), Vec::new())
    } else {
        let (mut text, mut ends) = (String::new(), Vec::new());
        let mut next = left.iter().peekable();
        // The objects in order, one per object character (counted here, not looked up per char).
        let mut objects = p.objects.iter();
        for (i, c) in p.text.char_indices() {
            let marker = c == OBJ && objects.next().is_some_and(InlineObject::is_marker);
            // `left` is in order: skip the ranges that end here, then is `i` in the next one?
            while next.next_if(|r| r.end <= i).is_some() {}
            if next.peek().is_some_and(|r| r.start <= i) || marker {
                continue;
            }
            text.push(c);
            ends.push((text.len(), i + c.len_utf8()));
        }
        (text.into(), ends)
    };
    // The end of a char in `text` → the same place in `p.text`.
    let to_para = |i: usize| -> Option<usize> {
        if left.is_empty() && !markers { Some(i) } else { ends.binary_search_by_key(&i, |e| e.0).ok().and_then(|k| ends.get(k)).map(|e| e.1) }
    };
    let mut found = Vec::new();
    for (i, o) in unicode_linebreak::linebreaks(&text) {
        // Word keeps "and/or" and web addresses whole: no break right after a slash (a word
        // too long for the line still breaks anywhere).
        // (Nor before "~", "_" or "[" there: zenodo-022's "/~/media", zenodo-146's "/_Remarks".)
        // A slash with Thai next to it does end a line (`slash_and_space_breaks`).
        let after_slash =
            text.get(..i).is_some_and(|t| t.ends_with('/')) && text.get(i..).and_then(|t| t.chars().next()).is_some_and(|c| !c.is_whitespace());
        // Nor between a closing and an opening bracket with no space ("2022)(Adams"), where UAX #14
        // allows one (CP ÷ OP): in the corpus Word keeps all 36 such pairs whole (zenodo-092).
        // An opening bracket joined to the character before it never starts a line in Word's corpus
        // PDFs either ("Ch." | "[arl]es", zenodo-168).
        let between_brackets = text.get(i..).is_some_and(|t| t.starts_with(['(', '[']))
            && text.get(..i).and_then(|t| t.chars().next_back()).is_some_and(|c| !c.is_whitespace());
        // Nor after "?" or "!" with a letter or digit straight after ("watch?v=", UAX #14 EX ÷ AL):
        // Word splits none of the corpus's web addresses there, Doc4Me split 15. Nor before an
        // em dash joined to the word before it ("scenarios—adversarial", B2): Word 0, Doc4Me 7.
        // (A question mark in Chinese or Japanese text keeps its break.)
        let next_alnum = text.get(i..).and_then(|t| t.chars().next()).is_some_and(|c| c.is_alphanumeric() && !east_asian(c));
        let after_query = next_alnum && text.get(..i).is_some_and(|t| t.ends_with(['?', '!']));
        let before_dash = text.get(i..).is_some_and(|t| t.starts_with('\u{2014}'))
            && text.get(..i).and_then(|t| t.chars().next_back()).is_some_and(char::is_alphanumeric);
        // Nor after a hyphen joined to a symbol font's character (private use) on either side:
        // zenodo-141's "π-π" (Symbol's U+F070 either side of "-") stays whole on the next line in
        // Word's PDF, where Doc4Me ended a line with "π-".
        let pua = |c: char| ('\u{E000}'..='\u{F8FF}').contains(&c);
        let symbol_hyphen = text.get(..i).is_some_and(|t| {
            let mut back = t.chars().rev();
            back.next() == Some('-') && back.next().is_some_and(pua)
        }) || (text.get(..i).is_some_and(|t| t.ends_with('-')) && text.get(i..).and_then(|t| t.chars().next()).is_some_and(pua));
        // Nor before a footnote or endnote reference joined to the word before it: govuk-037's
        // "Director¹⁵" moves on whole in Word's PDF, where Doc4Me started page 15 with "15".
        let before_note = text.get(i..).is_some_and(|t| t.starts_with(OBJ))
            && text.get(..i).and_then(|t| t.chars().next_back()).is_some_and(|c| !c.is_whitespace())
            && to_para(i).and_then(|at| p.object_at(at)).is_some_and(|o| matches!(o, InlineObject::NoteRef { .. }));
        if (o == unicode_linebreak::BreakOpportunity::Allowed || i < text.len())
            && !before_note
            && !after_slash
            && !between_brackets
            && !after_query
            && !before_dash
            && !symbol_hyphen
        {
            found.push(i);
        }
    }
    // Word breaks after a hyphen between digits ("98173-" | "4097", "2010-" | "2015"), where
    // UAX #14 (LB25, `HY × NU`) reads the hyphen as a minus sign and keeps the number whole
    // (corpus zenodo-012). A hyphen before a number with no digit ahead of it (-5) stays joined.
    let digit_hyphens = digit_hyphen_breaks(&text);
    if !digit_hyphens.is_empty() {
        found.extend(digit_hyphens);
        found.sort_unstable();
        found.dedup();
    }
    // Unicode 15.1 dropped rule LB15 (`QU SP* × OP`), which `unicode-linebreak` 0.1 still applies:
    // Word breaks after the space in `estratégicos” (según`, as after any other space.
    let quoted = quote_space_open_breaks(&text);
    if !quoted.is_empty() {
        found.extend(quoted);
        found.sort_unstable();
        found.dedup();
    }
    // UAX #14 keeps a space and the full stops after it together (LB13, `× IS` even after
    // spaces); Word breaks there, before a run of dots (govuk-065's "(2) ......" form lines put
    // "(2)" alone on its line, the dots below).
    let dots = space_dot_breaks(&text);
    if !dots.is_empty() {
        found.extend(dots);
        found.sort_unstable();
        found.dedup();
    }
    // The slashes in a complex-script run, as Thai text types them.
    let cs_slashes: std::collections::HashSet<usize> = b
        .clusters
        .iter()
        .filter(|c| p.text.get(c.start..c.end) == Some("/") && b.styles.get(c.style as usize).is_some_and(|s| s.rc.cs || s.rc.rtl))
        .map(|c| c.start)
        .collect();
    let cs_slash = |i: usize| !cs_slashes.is_empty() && to_para(i + 1).is_some_and(|end| cs_slashes.contains(&(end - 1)));
    let more = slash_and_space_breaks(&text, &cs_slash);
    if !more.is_empty() {
        found.extend(more);
        found.sort_unstable();
        found.dedup();
    }
    // Myanmar has no spaces between words: it wraps between syllables.
    if text.chars().any(|c| matches!(u32::from(c), 0x1000..=0x109F | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F)) {
        found.extend(doc4me_doc::cluster::myanmar_breaks(&text));
        found.sort_unstable();
        found.dedup();
    }
    // Neither have Thai, Lao and Khmer: they wrap between words, found with a dictionary.
    let words = doc4me_doc::cluster::dictionary_breaks(&text);
    if !words.is_empty() {
        found.extend(words);
        found.sort_unstable();
        found.dedup();
    }
    // Word keeps "2023.(Example" together, unlike UAX #14's break after the full stop.
    found.retain(|&i| !(text.get(..i).is_some_and(|t| t.ends_with('.')) && text.get(i..).is_some_and(|t| t.starts_with('('))));
    // Asian typography: kinsoku and breaking Latin words anywhere.
    crate::kinsoku::apply(&text, &mut found, rp.kinsoku, rp.word_wrap, &env.doc.settings.kinsoku);
    let opps: std::collections::HashSet<usize> = found.into_iter().filter_map(to_para).collect();
    for c in &mut b.clusters {
        c.break_after = opps.contains(&c.end) || matches!(c.kind, ClKind::Object(_) | ClKind::Tab);
    }
    for &k in &b.wrap_after {
        if let Some(c) = b.clusters.get_mut(k) {
            c.break_after = true;
        }
    }
    glue_objects(&mut b.clusters);
    for &k in &b.keep_with_next {
        if let Some(c) = b.clusters.get_mut(k) {
            c.break_after = false;
        }
    }

    // List label; none on a paragraph containing only a page break: Word hides it there. The list
    // counter has already advanced, so the following item keeps its number.
    let break_only =
        b.clusters.iter().any(|c| c.kind == ClKind::PageBreak) && b.clusters.iter().all(|c| matches!(c.kind, ClKind::PageBreak | ClKind::Marker));
    let label = env.label.as_ref().filter(|_| !break_only && !env.joined).map(|(text, lvl)| {
        let lc = p.mark.clone().overlaid(&lvl.chr);
        let mut rc = resolve(&lc);
        // Word never kerns a list number, whatever the kerning of the paragraph mark or the level
        // (WordCraft measured "11)" in Times New Roman 12 pt: 16 pt wide with kerning on too, so it
        // passes a hanging indent the kerned number would fit in).
        if rc.kern != 0.0 {
            Arc::make_mut(&mut rc).kern = 0.0;
        }
        // A Symbol/Wingdings bullet (U+F0B7…) without that font installed, or in a face that has
        // no glyph at the private-use code: draw the standard character instead, since a
        // substitute has another glyph, or none, there.
        let family = font_for_document(env.doc, &rc.font);
        let r = doc4me_fonts::word::resolve(&family, rc.bold, rc.italic);
        // A bullet no installed font can draw would come from whatever icon font has its
        // private-use code: it shows the level's default bullet instead.
        let private = |c: char| matches!(u32::from(c), 0xE000..=0xF8FF | 0xF0000..=0x10FFFF);
        let drawn = |c: char| symbol_char_for_draw(&rc.font, c, &r);
        let text: String = if lvl.format == doc4me_doc::section::NumFormat::Bullet
            && text.chars().map(drawn).any(|c| private(c) && (r.substituted || r.face.glyph_for(c) == 0))
        {
            doc4me_doc::numbering::default_bullet(usize::from(rp.numbering.map_or(0, |n| n.level))).to_string()
        } else {
            text.chars().map(drawn).collect()
        };
        let before_c = b.clusters.len();
        let before_g = b.glyphs.len();
        // A right-to-left paragraph's label reads right to left too ("1." shows as ".1"), its
        // brackets mirrored, which the shaper does where the levels say right to left: "(1)" reads
        // "(1)" and not ")1(".
        let lv = if rp.bidi { bidi_levels(&text, true) } else { Vec::new() };
        let text_levels = std::mem::replace(&mut b.levels, lv);
        b.shape_with(&text, 0, &rc, None, !b.levels.is_empty());
        let lv = std::mem::replace(&mut b.levels, text_levels);
        let mut cl: Vec<Cluster> = b.clusters.drain(before_c..).collect();
        if !lv.is_empty() {
            let cl_lv: Vec<u8> = cl.iter().map(|c| lv.get(c.start).copied().unwrap_or(1)).collect();
            let order = visual_order(&cl_lv);
            cl = order.iter().filter_map(|&i| cl.get(i).cloned()).collect();
        }
        let mut glyphs = Vec::new();
        let mut runs: Vec<LabelRun> = Vec::new();
        let mut x = 0.0;
        let mut style = mark_style;
        for c in &cl {
            style = c.style;
            let g0 = glyphs.len();
            for g in b.glyphs.get(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                glyphs.push(Glyph { dx: g.dx + x, ..*g });
            }
            let chars: String = text.get(c.start..c.end).unwrap_or("").chars().map(|ch| caps_char(&rc, ch)).collect();
            match runs.last_mut() {
                Some(r) if r.style == c.style => {
                    r.glyphs.end = glyphs.len();
                    r.text.push_str(&chars);
                }
                _ => runs.push(LabelRun { style: c.style, glyphs: g0..glyphs.len(), text: chars }),
            }
            x += c.adv;
        }
        b.glyphs.truncate(before_g);
        Label { text, style, glyphs, runs, x: 0.0, width: x, text_x: 0.0 }
    });

    let list_item = rp.numbering.is_some_and(|n| n.num != 0);
    let mut pl = ParaLayout {
        rp,
        substituted: b.substituted,
        styles: b.styles,
        glyphs: b.glyphs,
        clusters: b.clusters,
        shown: b.shown,
        lines: Vec::new(),
        width: env.width,
        auto_space,
        mark_style: 0,
        joined: env.joined,
        row_est: 0.0,
        label,
        height: 0.0,
        text_len: p.text.len(),
        has_page_fields,
        notes,
        issues: {
            let (spelling, grammar) = (!env.doc.settings.hide_spelling_errors, !env.doc.settings.hide_grammar_errors);
            let shown = env.proofing.filter(|_| spelling || grammar);
            let mut issues = shown.map(|o| proof_issues(p, &runs, &o, env.typing_word, list_item)).unwrap_or_default();
            issues.retain(|&(.., is_grammar)| if is_grammar { grammar } else { spelling });
            issues
        },
        drop_cap,
        hyph_after: Vec::new(),
        syllable_gaps: Vec::new(),
        joined_cluster_starts: Vec::new(),
        bidi_levels: b.levels,
        drop_cap_w,
        maths,
        inline_boxes,
        ptabs,
        break_clears,
        rubies,
        displays,
        left_out: Vec::new(),
        enclosures,
    };
    let auto = env.doc.settings.auto_hyphenation && !pl.rp.suppress_hyphens;
    pl.hyph_after = hyphenation_points(&text, to_para, &pl, auto, env.doc.settings.hyphenate_caps, &runs);
    pl.left_out = left;
    for k in pl.hyph_after.clone() {
        if let Some(c) = pl.clusters.get_mut(k as usize) {
            c.break_after = true;
        }
    }
    pl.mark_style = mark_style;
    pl.joined_cluster_starts = joined_cluster_starts(&p.text, &pl.clusters);
    keep_graphemes_whole(&mut pl);
    mark_syllable_gaps(&mut pl, &p.text);
    break_lines(&mut pl, env, env.label.as_ref().map(|(_, l)| l), 0);
    pl
}

/// Balinese, Javanese and Kawi can run for a whole line without a space. A justified paragraph may
/// wrap and widen between adjacent syllables of the same script. Uses the paragraph's grapheme
/// boundaries even where a style change split the drawing of a consonant stack.
fn mark_syllable_gaps(pl: &mut ParaLayout, text: &str) {
    let script = |c: char| match u32::from(c) {
        0x1B05..=0x1B33 | 0x1B45..=0x1B4C => Some(0u8),
        0xA984..=0xA9B2 => Some(1),
        0x11F02 | 0x11F04..=0x11F10 | 0x11F12..=0x11F33 => Some(2),
        _ => None,
    };
    if pl.rp.align != Align::Justify || text.is_ascii() || !text.chars().any(|c| script(c).is_some()) {
        return;
    }
    let boundaries = doc4me_doc::cluster::cluster_starts(text);
    let mut gaps = vec![false; pl.clusters.len()];
    let mut previous: Option<(usize, ClKind, usize)> = None;
    let mut prior = None;
    let mut breaks = Vec::new();
    for (i, c) in pl.clusters.iter().enumerate() {
        if c.start >= text.len() || boundaries.binary_search(&c.start).is_ok() {
            let here = text.get(c.start..c.end).and_then(|s| s.chars().next()).and_then(script).filter(|_| c.kind == ClKind::Text);
            // A glyphless continuation of a ligature must travel with its head.
            if here.is_some()
                && here == prior
                && c.g1 > c.g0
                && let Some((k, ClKind::Text, end)) = previous
                && end == c.start
            {
                breaks.push(k);
            }
            prior = here;
        }
        previous = Some((i, c.kind, c.end));
    }
    for k in breaks {
        if let (Some(gap), Some(c)) = (gaps.get_mut(k), pl.clusters.get_mut(k)) {
            *gap = true;
            c.break_after = true;
        }
    }
    pl.syllable_gaps = gaps;
}

/// `pl` with its lines from `from` on broken again for `env`'s width and exclusions, where the
/// paragraph goes on in another column or on another page; the lines before it stay as they are.
/// `None` when it has no such line.
pub fn continue_para(pl: &ParaLayout, env: &ParaEnv, from: usize) -> Option<ParaLayout> {
    if from == 0 || from >= pl.lines.len() {
        return None;
    }
    let mut pl = pl.clone();
    break_lines(&mut pl, env, None, from);
    Some(pl)
}

/// An inline object that takes room on the line (an inline picture, equation, legacy form check
/// box or inline shape) is a character of the word it touches: Word keeps it and the text right
/// after it (no space between) on one line. Zero-size objects (float anchors, empty separators)
/// keep their break. Touching objects (only markers between them) go with that word as one unit.
fn glue_objects(clusters: &mut [Cluster]) {
    // Where the run of sized objects starts while only objects and markers follow it.
    let mut glue: Option<usize> = None;
    for i in 0..clusters.len() {
        let Some(kind) = clusters.get(i).map(|c| (c.kind, c.adv > 0.0 || c.obj_h > 0.0)) else { break };
        match kind {
            (ClKind::Marker, _) => {}
            (ClKind::Text, _) => {
                for c in glue.and_then(|g| clusters.get_mut(g..i)).into_iter().flatten() {
                    c.break_after = false;
                }
                glue = None;
            }
            (ClKind::Object(_), true) => glue = glue.or(Some(i)),
            _ => glue = None,
        }
    }
}

/// How far the text after a decimal tab has been looked at for its first '.': the tab, the next
/// cluster to look at, the width before it, and whether that cluster is the '.'.
#[derive(Clone, Copy, Default)]
struct DecimalScan {
    tab: usize,
    next: usize,
    width: f32,
    found: bool,
}

impl DecimalScan {
    /// The width up to the first '.' of the text after the tab at `tj`, up to cluster `j`. The text
    /// is shifted after each of its clusters, so the clusters already looked at aren't walked again:
    /// a long run without a '.' takes one pass, not one for each cluster.
    fn width_to_point(&mut self, pl: &ParaLayout, tj: usize, j: usize) -> Option<f32> {
        if self.tab != tj || self.next <= tj || self.next > j.saturating_add(1) {
            *self = DecimalScan { tab: tj, next: tj + 1, width: 0.0, found: false };
        }
        while !self.found && self.next <= j {
            let c = pl.clusters.get(self.next)?;
            if pl_text_at(c) {
                self.found = true;
            } else {
                self.width += c.adv;
                self.next += 1;
            }
        }
        self.found.then_some(self.width)
    }
}

/// Next tab stop after `x` (column coordinates): explicit stops, the hanging-indent implicit stop,
/// then default stops, every `default_tab` from `origin` (the margin, 0, or for an ODF document
/// whose tabs are measured from the indent, the paragraph's left indent).
fn next_tab(x: f32, tabs: &[TabStop], default_tab: f32, hanging_at: Option<f32>, origin: f32) -> TabStop {
    let mut best: Option<TabStop> = tabs.iter().copied().filter(|t| t.pos > x + 0.01).min_by(|a, b| a.pos.total_cmp(&b.pos));
    if let Some(h) = hanging_at
        && h > x + 0.01
        && best.is_none_or(|t| h < t.pos)
    {
        best = Some(TabStop { pos: h, align: TabAlign::Left, leader: TabLeader::None });
    }
    best.unwrap_or_else(|| {
        let d = if default_tab > 1.0 { default_tab } else { 36.0 };
        // Left of the margin Word's arithmetic truncates toward zero: the next default stop is
        // the first multiple of the interval *at or after* `x`, so a tab that already sits on
        // one (a second tab in a row, or a line starting at -72 pt) stays put. Measured on Word
        // 2016+: a line starting at -72 pt with a leading tab stays at -72, at -60 goes to -36;
        // "a\t\tX" at -60 puts X at -36, not 0. Letterheads with negative indents rely on it.
        let origin = if origin.is_finite() { origin.clamp(-1584.0, 1584.0) } else { 0.0 };
        let x = x - origin;
        let n = if x < -0.01 { ((x - 0.01) / d).ceil() } else { ((x + 0.01) / d).floor() + 1.0 };
        TabStop { pos: (n * d + origin).min(1e6), align: TabAlign::Left, leader: TabLeader::None }
    })
}

/// A positional tab's stop (column coordinates): the left edge, centre or right edge of the
/// column (`margin`) or of the space between the indents (`indent`), whatever the tab stops.
fn ptab_stop(align: PTabAlign, base: PTabBase, leader: TabLeader, width: f32, indents: (f32, f32)) -> TabStop {
    let (lo, hi) = match base {
        PTabBase::Margin => (0.0, width),
        PTabBase::Indent => (indents.0, width - indents.1),
    };
    let (pos, align) = match align {
        PTabAlign::Left => (lo, TabAlign::Left),
        PTabAlign::Center => ((lo + hi) / 2.0, TabAlign::Center),
        PTabAlign::Right => (hi, TabAlign::Right),
    };
    TabStop { pos, align, leader }
}

/// How much wider than the font a document asks for its substitute may set a word (a share of the
/// word) before a line with no other break opportunity breaks that word in the middle. Labels in
/// fixed-width table cells are often set to fit exactly in the requested font (govuk-018: "Name"
/// in Verdana 10 pt in a 40 pt cell with 5.4 pt margins each side), and an open substitute within
/// a few per cent of its widths (DejaVu Sans for Verdana, 1.2%) is wider in some words.
const SUBSTITUTE_SLACK: f32 = 0.03;

/// For a cluster `j` at `x` that doesn't fit before `right_edge`, on a line starting at `line_x`
/// with no break opportunity yet: the last cluster of its word when the whole word, in a
/// substitute font, overflows by at most [`SUBSTITUTE_SLACK`] of the line's text so far.
/// Break opportunities (byte offsets in `text`) after a space and before two or more full stops,
/// or before a comma, semicolon, colon or full stop joined to the word after it: Word breaks
/// zenodo-136's "Jo Widdicombe ,María-Gloria" after "Widdicombe ", where UAX #14 (LB13) keeps
/// the space and the comma together and the long word that leaves was broken in the middle.
pub(crate) fn space_dot_breaks(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut prev_space = false;
    for (i, c) in text.char_indices() {
        let next = text.get(i + c.len_utf8()..).and_then(|t| t.chars().next());
        let dots = c == '.' && next == Some('.');
        let joined = matches!(c, ',' | ';' | ':' | '.') && next.is_some_and(char::is_alphanumeric);
        if prev_space && (dots || joined) {
            out.push(i);
        }
        prev_space = c == ' ';
    }
    out
}

/// Whether a cluster takes room on its line: not a marker, nor a floating object's anchor.
pub(crate) fn takes_room(c: &Cluster) -> bool {
    c.kind != ClKind::Marker && !(matches!(c.kind, ClKind::Object(_)) && c.adv == 0.0 && c.obj_h == 0.0)
}

/// More places a line may end in Word than UAX #14 allows, after WordCraft's measurements in Word:
/// - after a space, whatever follows it ("x " | ":= 1", "( " | "word"), but not before another
///   space, a no-break space, a word joiner or a zero-width space;
/// - after a slash with Thai after it ("2563/" | "แผนการ"), or with Thai before it when the slash
///   is in a complex-script run (`cs_slash`), and before such a slash between Latin and Thai;
/// - before a slash that starts a word after a space ("caption " | "/word");
/// - after a hyphen before another one (a ruled line), before a slash and a letter, and before
///   an opening guillemet.
fn slash_and_space_breaks(text: &str, cs_slash: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let thai = |c: Option<char>| c.is_some_and(|c| matches!(c, '\u{0e00}'..='\u{0e7f}'));
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    for (i, c) in text.char_indices() {
        let mut rest = text.get(i + c.len_utf8()..).unwrap_or_default().chars();
        let (next, after) = (rest.next(), rest.next());
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        match c {
            ' ' if next.is_some_and(|n| !n.is_whitespace() && !matches!(n, '\u{2060}' | '\u{FEFF}' | '\u{200B}')) => out.push(i + 1),
            '/' => {
                let cs = cs_slash(i);
                if next.is_some_and(char::is_alphanumeric) && (thai(next) || (cs && thai(prev))) {
                    out.push(i + 1);
                }
                let spaced = prev.is_some_and(|p| p.is_whitespace() && !matches!(p, '\u{a0}' | '\u{2007}' | '\u{202f}'));
                if (spaced && word(next)) || (cs && thai(next) && prev.is_some_and(|p| p.is_alphanumeric() && !thai(prev))) {
                    out.push(i);
                }
            }
            '-' => match next {
                Some('-') => out.push(i + 1),
                Some('/') if after.is_some_and(char::is_alphabetic) => out.push(i + 1),
                Some('\u{ab}') if after.is_some_and(char::is_alphanumeric) => out.push(i + 1),
                _ => {}
            },
            _ => {}
        }
        prev = Some(c);
    }
    out
}

fn slack_word(pl: &ParaLayout, j: usize, x: f32, line_x: f32, right_edge: f32) -> Option<usize> {
    // (Not a stand-in made to the requested font's widths: zenodo-103's "segmentation" in Times
    // New Roman, 1.4 pt too long for its 54.6 pt cell, breaks as "segmentatio|n" in Word's PDF,
    // and Tinos sets it at the same width.)
    let substituted =
        |style: u32| pl.styles.get(style as usize).is_some_and(|st| st.substituted && !doc4me_fonts::word::same_widths(&st.rc.font, &st.face.family));
    let mut end_x = x;
    let mut k = j;
    loop {
        let c = pl.clusters.get(k)?;
        if c.kind != ClKind::Text || !substituted(c.style) {
            return None;
        }
        end_x += c.adv;
        let next_space = pl.clusters.get(k + 1).is_none_or(|n| !matches!(n.kind, ClKind::Text));
        if c.break_after || next_space {
            break;
        }
        k += 1;
    }
    let word = end_x - line_x;
    (word > 0.0 && end_x - right_edge <= word * SUBSTITUTE_SLACK).then_some(k)
}

/// The room automatic spacing leaves after a Latin character drawn in `st`: half its face's
/// average character width, the figure a platform's text metrics report. Times New Roman gives
/// 0.199 of the font size, Calibri 0.258, Cambria 0.304 (see [`auto_space`]).
fn auto_space_room(st: &StyleRun) -> f32 {
    let ratio = if st.face.upem > 0.0 { st.face.avg_char_width / st.face.upem } else { 0.5 };
    let ratio = if ratio.is_finite() { ratio.clamp(0.0, 1.0) as f32 } else { 0.5 };
    if st.size.is_finite() { (st.size * ratio / 2.0).clamp(0.0, 400.0) } else { 0.0 }
}

/// Automatic spacing (`w:autoSpaceDE`, `w:autoSpaceDN`): room between Asian text and Latin text or
/// digits that touch, across runs. The room goes after the first of the two characters and takes
/// that character's own size: a quarter of it in front of a Latin run, half the Latin face's
/// average character width after it ([`auto_space_room`]), as Word sets it. A field or note
/// number is classed by the text it shows. Returns the room by cluster index.
///
/// `ea_lacks(at, c)`: the run at byte `at` names an installed East Asian font that has no glyph
/// for `c`. Word adds no room beside such a character, though a substituted face draws it.
fn auto_space(b: &mut Builder, text: &str, de: bool, dn: bool, ea_lacks: impl Fn(usize, char) -> bool) -> Vec<(usize, f32)> {
    let mut out = Vec::new();
    if !de && !dn {
        return out;
    }
    let mut shown = b.shown.iter().map(|s| (s.0, s.1.as_str())).peekable();
    // The previous text cluster: index, its last character and its start byte.
    let mut prev: Option<(usize, char, usize)> = None;
    for k in 0..b.clusters.len() {
        let Some(c) = b.clusters.get(k) else { break };
        match c.kind {
            ClKind::Text => {}
            ClKind::Marker if c.adv == 0.0 => continue,
            _ => {
                prev = None;
                continue;
            }
        }
        while shown.next_if(|s| s.0 < k).is_some() {}
        let s = match shown.peek() {
            Some(&(i, t)) if i == k => t,
            _ => text.get(c.start..c.end).unwrap_or(""),
        };
        let (Some(first), Some(last)) = (s.chars().next(), s.chars().next_back()) else {
            prev = None;
            continue;
        };
        let start = c.start;
        if let Some((pk, pc, pstart)) = prev
            && let Some(side) = crate::kinsoku::auto_space(pc, first, de, dn)
            && !match side {
                crate::kinsoku::AsianSide::Left => ea_lacks(pstart, pc),
                crate::kinsoku::AsianSide::Right => ea_lacks(start, first),
            }
        {
            let st = b.clusters.get(pk).and_then(|p| b.styles.get(p.style as usize));
            let gap = match side {
                crate::kinsoku::AsianSide::Left => st.map_or(0.0, |st| if st.size.is_finite() { (st.size / 4.0).clamp(0.0, 400.0) } else { 0.0 }),
                crate::kinsoku::AsianSide::Right => st.map_or(0.0, auto_space_room),
            };
            if let Some(pc) = b.clusters.get_mut(pk) {
                pc.adv += gap;
                out.push((pk, gap));
            }
        }
        prev = Some((k, last, start));
    }
    out
}

/// Character spacing control "compress punctuation" (`w:characterSpacingControl`): where two
/// full-width punctuation marks meet, the blank half of one of them goes, as Japanese
/// typesetting closes up "。」" or "」「" (JIS X 4051): a closing mark loses the right half of
/// its square, else an opening mark after it the left half. Other text keeps its width.
fn compress_punctuation(b: &mut Builder, text: &str) {
    let side = |c: &Cluster| -> Option<bool> {
        if c.kind != ClKind::Text {
            return None;
        }
        let mut chars = text.get(c.start..c.end)?.chars();
        let ch = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        crate::kinsoku::punct_side(ch)
    };
    for i in 1..b.clusters.len() {
        let (Some(a), Some(n)) = (b.clusters.get(i - 1), b.clusters.get(i)) else { continue };
        let (Some(sa), Some(sn)) = (side(a), side(n)) else { continue };
        // Only marks set at full width (a square as wide as the font size) have a blank half.
        let em = |c: &Cluster| b.styles.get(c.style as usize).map_or(0.0, |st| st.rc.size);
        let full = |c: &Cluster| c.adv > em(c) * 0.75;
        if sa && full(a) {
            let half = em(a) / 2.0;
            if let Some(a) = b.clusters.get_mut(i - 1) {
                a.adv = (a.adv - half).max(0.0);
            }
        } else if !sn && full(n) {
            let half = em(n) / 2.0;
            let (g0, g1) = (n.g0 as usize, n.g1 as usize);
            for g in b.glyphs.get_mut(g0..g1).into_iter().flatten() {
                g.dx -= half;
            }
            if let Some(n) = b.clusters.get_mut(i) {
                n.adv = (n.adv - half).max(0.0);
            }
        }
    }
}

/// Fit Text (`w:fitText`): each piece of fitted text (neighbouring clusters whose runs have the
/// same Fit Text) set to its width, every character widened or narrowed by the same amount
/// (ECMA-376 Part 1 §17.3.2.14). Narrowing stops at nothing: characters may overlap but never
/// move backwards.
fn fit_text(b: &mut Builder) {
    let fit_of = |b: &Builder, c: &Cluster| b.styles.get(c.style as usize).and_then(|st| st.rc.fit_text);
    let mut i = 0;
    while i < b.clusters.len() {
        let Some(fit) = b.clusters.get(i).and_then(|c| fit_of(b, c)) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while let Some(c) = b.clusters.get(j) {
            if fit_of(b, c) != Some(fit) || b.clusters.get(j - 1).is_some_and(|p| p.end != c.start) {
                break;
            }
            j += 1;
        }
        let sized = |c: &Cluster| matches!(c.kind, ClKind::Text | ClKind::Space);
        let piece = b.clusters.get_mut(i..j).unwrap_or(&mut []);
        let n = piece.iter().filter(|c| sized(c)).count();
        let total: f32 = piece.iter().filter(|c| sized(c)).map(|c| c.adv).sum();
        if n > 0 && total.is_finite() {
            let delta = (fit.width - total) / n as f32;
            for c in piece.iter_mut().filter(|c| sized(c)) {
                c.adv = (c.adv + delta).max(0.0);
            }
        }
        i = j;
    }
}

/// The places, in `text`, of an opening bracket that follows a quotation mark and spaces
/// (`” (`, `" [`, `» ¿`): a line may start there under Unicode 15.1 (UAX #14 rule LB18, now
/// that LB15 is gone), but `unicode-linebreak` 0.1 still forbids it.
pub(crate) fn quote_space_open_breaks(text: &str) -> Vec<usize> {
    // Line-break class QU (quotation marks) and OP (opening punctuation), the common members.
    let quote = |c: char| matches!(c, '"' | '\'' | '«' | '»' | '‘' | '’' | '‛' | '“' | '”' | '‟' | '‹' | '›' | '❛' | '❜' | '❝' | '❞');
    let open = |c: char| {
        matches!(
            c,
            '(' | '['
                | '{'
                | '¡'
                | '¿'
                | '‚'
                | '„'
                | '⁅'
                | '⁽'
                | '₍'
                | '（'
                | '［'
                | '｛'
                | '｟'
                | '〈'
                | '《'
                | '「'
                | '『'
                | '【'
                | '〔'
                | '〖'
                | '〘'
                | '〚'
        )
    };
    let (mut out, mut after_quote, mut spaced) = (Vec::new(), false, false);
    for (i, c) in text.char_indices() {
        if c == ' ' {
            // LB class SP is U+0020 only.
            spaced |= after_quote;
            continue;
        }
        if spaced && open(c) {
            out.push(i);
        }
        spaced = false;
        after_quote = quote(c);
    }
    out
}

/// The width of the word that starts at each cluster: the clusters up to the first break
/// opportunity that isn't a hyphenation point, their advance, spaces aside (WordCraft #3808).
/// Every word is measured once, before the line is broken. The sum includes negative advances
/// (a font that pulls a glyph back takes the width off again), added from the word's end.
pub(crate) fn word_widths(clusters: &[Cluster], hyph_after: &[u32]) -> Vec<f32> {
    let n = clusters.len();
    let mut width = vec![0.0f32; n + 1];
    for k in (0..n).rev() {
        let Some(c) = clusters.get(k) else { continue };
        let adv = if c.kind == ClKind::Space { 0.0 } else { c.adv };
        // The word ends at a break opportunity. A hyphenation point isn't one: the break there
        // is optional, so the word runs on to the next.
        let next = width.get(k + 1).copied().unwrap_or(0.0);
        let w = if c.break_after && hyph_after.binary_search(&(k as u32)).is_err() { adv } else { adv + next };
        if let Some(slot) = width.get_mut(k) {
            *slot = w;
        }
    }
    width
}

/// Break the paragraph's text into lines, keeping its first `keep` lines (0: none).
fn break_lines(pl: &mut ParaLayout, env: &ParaEnv, level: Option<&Level>, keep: usize) {
    let mark_style = pl.mark_style;
    let suffix = level.map(|l| l.suffix);
    let rp = pl.rp.clone();
    let width = env.width.max(12.0);
    let base_right = (width - rp.indent_right).max(1.0);
    let default_tab = env.doc.settings.default_tab;
    // Where the default stops are counted from: ODF's may be from the indent.
    let tab_origin = if env.doc.settings.odf.is_some_and(|o| o.tabs_from_indent) { rp.indent_left } else { 0.0 };
    // On a line shared with the paragraph before, that one's text holds this one back, not its
    // own indents.
    let first_left = if env.joined { (rp.indent_left + rp.indent_first).min(0.0) } else { rp.indent_left + rp.indent_first };
    // Word 2013+ (compatibility mode 15) fits more text on a justified line by shrinking its
    // spaces, as far as `space_shrink_room` allows; never on lines with tabs.
    let shrink_spaces = rp.align == Align::Justify && env.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT;
    let hanging_at = if rp.indent_first < 0.0 { Some(rp.indent_left) } else { None };
    // Hyphenation Options: the zone, and how many lines in a row may end with a hyphen.
    let zone = Some(env.doc.settings.hyphenation_zone).filter(|z| z.is_finite() && *z >= 0.0).unwrap_or(HYPHENATION_ZONE).min(1584.0);
    let hyph_limit = env.doc.settings.consecutive_hyphen_limit as usize;
    let n = pl.clusters.len();
    // The width of every word, measured once: the word beside a float is measured again for
    // every row it is tried on, and a word with no break opportunity in it (a long URL, or a
    // run of letters) was walked again on every line, quadratic in its length (WordCraft #3808).
    let widths = word_widths(&pl.clusters, &pl.hyph_after);
    // A right-to-left paragraph is laid out from its start edge, as if mirrored: indents, tabs,
    // the list label and alignment are measured from the right. Lines are mirrored back (and
    // bidirectional text reordered) once broken; floating objects are mirrored in.
    let rtl_para = rp.bidi;
    // The document grid's line pitch, for paragraphs that snap to it.
    let grid = Some(env.grid).filter(|g| g.line.is_some() && rp.snap_to_grid);
    let grid = grid.as_ref();
    let bidi = rtl_para || !pl.bidi_levels.is_empty();
    let mirrored: Vec<Exclusion>;
    let exclusions: &[Exclusion] = if rtl_para {
        mirrored = env
            .exclusions
            .iter()
            .map(|e| Exclusion {
                left: width - e.right,
                right: width - e.left,
                contour: e.contour.as_ref().map(|c| Arc::new(c.mirrored(e.right - e.left))),
                // Mirrored, the object's left side is the line's right.
                side: match e.side {
                    WrapText::Left => WrapText::Right,
                    WrapText::Right => WrapText::Left,
                    s => s,
                },
                ..e.clone()
            })
            .collect();
        &mirrored
    } else {
        env.exclusions
    };
    let mut first_x0: Option<f32> = None;
    let mut hcache: Vec<(u32, u32, f32)> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut i = 0usize;
    let mut top = 0.0f32;
    let mut first = true;
    let kept = std::mem::take(&mut pl.lines);
    if keep > 0
        && let Some(next) = kept.get(keep)
    {
        i = next.c0;
        lines.extend(kept.iter().take(keep).cloned());
        top = lines.last().map_or(0.0, |l| l.top + l.height);
        first = false;
    }
    // (An exact line is as tall as its spacing says, whatever its font.)
    let est_h = match rp.line_spacing {
        LineSpacing::Exactly(v) if v.is_finite() => v,
        spacing => pl
            .styles
            .get(mark_style as usize)
            .map_or(14.0, |st| (st.ascent + st.descent) * if let LineSpacing::Multiple(m) = spacing { m } else { 1.0 }),
    }
    .max(1.0);
    pl.row_est = est_h;
    let current = env.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT;
    // How far apart the paragraph's lines stand.
    let slot_h = match rp.line_spacing {
        LineSpacing::Exactly(v) => v,
        LineSpacing::AtLeast(v) => v.max(est_h),
        LineSpacing::Multiple(_) => est_h,
    }
    .max(1.0);
    // Word 2003's indent rules: an unnumbered paragraph's row starts right after a floating object
    // before its indent. (A drop cap sits at the indent: its lines stay clear of the letter.)
    let tight_indent = env.doc.settings.do_not_suppress_indentation && !current && level.is_none() && pl.label.is_none() && pl.drop_cap.is_none();
    // The rest of the current row: spans on the far side of floating objects, left to right.
    let mut row_rest: VecDeque<(f32, f32)> = VecDeque::new();
    let mut row_first = lines.len();
    // Spans skipped in a row because the next word didn't fit (see `skip`).
    let mut skipped = 0;
    // The tab a line ended before, its stop being past the right indent there.
    let mut wrapped_tab: Option<usize> = None;
    // Before Word 2013 mode a tab whose stop is behind a floating object still goes there, and the
    // text after it goes on past the object, from that place at the earliest.
    let tabs_behind = !current;
    let mut carry: Option<f32> = None;
    loop {
        // A span that ends before the carried place is passed over for the row's next one. (On the
        // last one the text starts at its left instead of past the margin.)
        while row_rest.len() > 1 && carry.is_some_and(|c| row_rest.front().is_some_and(|s| c >= s.1 - 0.01)) {
            row_rest.pop_front();
        }
        // A line already sits on this row (a span before this one may have been skipped).
        let beside = !row_rest.is_empty() && lines.len() > row_first;
        // The span is narrowed by a floating object.
        let mut narrowed = !row_rest.is_empty();
        let row_lo = if first { first_left } else { rp.indent_left };
        let (left, right_edge) = if let Some(span) = row_rest.pop_front() {
            span
        } else {
            // Flow around floating objects: the spans beside them, or below them.
            let mut guard = 0;
            loop {
                let mut lo = if first && !(env.joined && top > 0.0) { first_left } else { rp.indent_left };
                if let Some((_, dl, dw)) = pl.drop_cap
                    && lines.len() < dl as usize
                {
                    lo = first_left.max(rp.indent_left) + dw;
                }
                // A drop cap, or the text before on a joined line, takes room; an indent doesn't.
                let indent = if first { first_left } else { rp.indent_left };
                let column_left = if lo != indent || (env.joined && first && top == 0.0) { lo } else { 0.0 };
                let from = if tight_indent { tight_row_start(exclusions, (top, est_h), lo) } else { lo };
                let column = if tight_indent { (from, base_right) } else { (column_left, env.width) };
                match row_spans(exclusions, (top, est_h), (from, base_right), column, Some(current)).map(|mut spans| (spans.pop_front(), spans)) {
                    Ok((Some((a, b)), rest)) => {
                        narrowed = !rest.is_empty() || a > lo || (tight_indent && a < lo - 0.01) || b < base_right;
                        row_rest = rest;
                        row_first = lines.len();
                        break (a, b.max(a + 12.0));
                    }
                    Err(below) if below > top && guard < 50 => {
                        top = slot_top(exclusions, top, below, slot_h, !lines.is_empty());
                        guard += 1;
                    }
                    Ok((None, _)) | Err(_) => {
                        row_first = lines.len();
                        break (lo, base_right.max(lo + 12.0));
                    }
                }
            }
        };
        let line_carry = carry.take();
        let mut x = line_carry.filter(|c| !first && *c < right_edge - 0.01).map_or(left, |c| c.max(left));
        // Where the line's last tab went behind a floating object.
        let mut behind_float: Option<f32> = None;
        // Label on the first line.
        if first && let Some(lab) = pl.label.as_mut() {
            // The number is aligned at the first-line indent: its left edge, centre or right edge.
            lab.x = match level.map(|l| l.align) {
                Some(Align::Center) => left - lab.width / 2.0,
                Some(Align::Right) => left - lab.width,
                _ => left,
            };
            let end = lab.x + lab.width;
            x = match suffix.unwrap_or(LevelSuffix::Tab) {
                // An empty label (a "none" level with no text) that ends right at the left indent
                // takes no tab: the text starts there, as in Word, and not at the next stop.
                LevelSuffix::Tab if lab.width <= 0.01 && (end - rp.indent_left).abs() <= 0.01 => end,
                LevelSuffix::Tab => {
                    let t = next_tab(end, &rp.tabs, default_tab, hanging_at, tab_origin).pos;
                    // The level's own tab stop after the number, when it comes first.
                    match level.and_then(|l| l.tab).filter(|p| p.is_finite() && *p > end + 0.01) {
                        Some(p) if p < t => p,
                        _ => t,
                    }
                }
                LevelSuffix::Space => end + pl.styles.get(lab.style as usize).map(|s| s.size * 0.25).unwrap_or(3.0),
                LevelSuffix::Nothing => end,
            };
            lab.text_x = x;
        }
        let line_start_x = x;
        let c0 = i;
        // The first word doesn't fit a span narrowed by a floating object: it moves on whole.
        let mut skip = false;
        let mut xs: Vec<f32> = Vec::new();
        let mut leaders = Vec::new();
        let mut last_break: Option<usize> = None; // cluster index after which we may break
        // The last cluster of a word kept whole past the right edge ([`slack_word`]).
        let mut slack_until: Option<usize> = None;
        let mut last_plain: Option<(usize, f32)> = None; // last non-hyphen break and the x after it
        // After `hyph_limit` hyphenated lines in a row this one may not end with a hyphen.
        let hyph_ok = hyph_limit == 0 || lines.iter().rev().take_while(|l| l.hyphen.is_some()).count() < hyph_limit;
        let mut end = LineEnd::Para;
        let mut j = i;
        let mut pending_tab: Option<(usize, TabStop, f32)> = None; // tab cluster, stop, x where tab started
        let mut decimal = DecimalScan::default();
        let mut space_w = 0.0f32; // width of the spaces so far on this line
        let mut space_n = 0usize; // and how many there are
        // Leading spaces keep their width in justified lines; they cannot make more room for a
        // later word by shrinking (WordCraft #4307).
        let mut text_seen = false;
        let clamp_far_tabs = env.doc.settings.compat_mode >= 15;
        // A line's spaces shrink from its last tab on, when that is a left tab: the text before a
        // tab, and text set by a centred, right or decimal tab, stays where the tabs put it.
        let mut tab_shrinks = true;
        // The tab to the hanging indent on the first line (a typed number's): it stays with it.
        let mut hanging_tab: Option<usize> = None;
        while j < n {
            let Some(c) = pl.clusters.get(j).cloned() else { break };
            match c.kind {
                ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak => {
                    resolve_tab(pl, &mut pending_tab, &mut xs, c0, x, &mut x);
                    xs.push(x);
                    end = match c.kind {
                        ClKind::LineBreak => LineEnd::LineBreak,
                        ClKind::PageBreak => LineEnd::PageBreak,
                        _ => LineEnd::ColumnBreak,
                    };
                    j += 1;
                    break;
                }
                ClKind::Tab => {
                    resolve_tab(pl, &mut pending_tab, &mut xs, c0, x, &mut x);
                    let ptab = pl
                        .ptabs
                        .iter()
                        .find(|t| t.0 == j)
                        .map(|&(_, align, base, leader)| ptab_stop(align, base, leader, width, (rp.indent_left, rp.indent_right)));
                    let mut stop = ptab.unwrap_or_else(|| next_tab(x, &rp.tabs, default_tab, hanging_at, tab_origin));
                    if ptab.is_none() && clamp_far_tabs && matches!(stop.align, TabAlign::Right | TabAlign::Center) && stop.pos > width + 0.01 {
                        // Past the margin, Word 2013 and later end the text at the right indent, as
                        // a right tab, with the leader.
                        stop = TabStop { pos: right_edge, align: TabAlign::Right, leader: stop.leader };
                    }
                    tab_shrinks = matches!(stop.align, TabAlign::Left | TabAlign::Bar | TabAlign::Clear);
                    (space_w, space_n, text_seen) = (0.0, 0, false);
                    // A positional tab whose place the text has passed goes there on the next line
                    // (ECMA-376 §17.3.3.23); a line with nothing but markers on it is empty.
                    if ptab.is_some() && stop.pos < x - 0.01 && (c0..j).any(|k| pl.clusters.get(k).is_some_and(|c| c.kind != ClKind::Marker)) {
                        end = LineEnd::Wrap;
                        break;
                    }
                    if tabs_behind
                        && ptab.is_none()
                        && stop.align == TabAlign::Left
                        && stop.pos > right_edge + 0.01
                        && row_rest.back().is_some_and(|s| stop.pos < s.1 - 0.01)
                        && (c0..j).any(|k| pl.clusters.get(k).is_some_and(takes_room))
                    {
                        xs.push(x);
                        if let Some(c) = pl.clusters.get_mut(j) {
                            c.adv = 0.0;
                        }
                        x = stop.pos.max(x);
                        behind_float = Some(x);
                        last_break = Some(j);
                        j += 1;
                        continue;
                    }
                    // A tab whose stop is past a floating object (or frame) in the row goes on
                    // from the far side of it, to its stop there, as in Word.
                    if stop.pos > right_edge + 0.01 && j > c0 && !row_rest.is_empty() {
                        end = LineEnd::Wrap;
                        if ptab.is_none() && stop.align == TabAlign::Left {
                            wrapped_tab = Some(j);
                        }
                        break;
                    }
                    if ptab.is_none()
                        && stop.pos > right_edge + 0.01
                        && stop.align == TabAlign::Left
                        && (c0..j).any(|k| pl.clusters.get(k).is_some_and(|c| c.kind != ClKind::Marker))
                    {
                        // A tab past the right indent starts the next line and goes to the first
                        // stop there, as in Word.
                        end = LineEnd::Wrap;
                        wrapped_tab = Some(j);
                        break;
                    }
                    // Past the right indent still, in a span a floating object narrows: it goes on
                    // to the first line clear of the object.
                    if wrapped_tab == Some(j) && narrowed && stop.align == TabAlign::Left && stop.pos > base_right + 0.01 && skipped < 50 {
                        skip = true;
                        break;
                    }
                    xs.push(x);
                    if stop.pos > right_edge + 0.01 && ((ptab.is_some() && j > c0) || wrapped_tab == Some(j)) && stop.align == TabAlign::Left {
                        // Still past it on the line it wrapped to: it takes no room.
                        if let Some(c) = pl.clusters.get_mut(j) {
                            c.adv = 0.0;
                        }
                        last_break = Some(j);
                        j += 1;
                        continue;
                    }
                    match stop.align {
                        TabAlign::Left | TabAlign::Bar | TabAlign::Clear => {
                            let w = (stop.pos - x).max(0.0);
                            if let Some(c) = pl.clusters.get_mut(j) {
                                c.adv = w;
                            }
                            if stop.leader != TabLeader::None {
                                leaders.push((j, stop.leader));
                            }
                            x += w;
                        }
                        _ => {
                            // Its room grows with its text (a tab moved on from the line before
                            // may still hold the width it had there).
                            if let Some(c) = pl.clusters.get_mut(j) {
                                c.adv = 0.0;
                            }
                            pending_tab = Some((j, stop, x));
                            if stop.leader != TabLeader::None {
                                leaders.push((j, stop.leader));
                            }
                        }
                    }
                    if first && hanging_at.is_some_and(|h| (stop.pos - h).abs() < 0.01) {
                        hanging_tab = Some(j);
                    }
                    last_break = Some(j);
                    j += 1;
                    continue;
                }
                _ => {}
            }
            // A display equation sits on a line of its own.
            let is_display = pl.displays.iter().any(|(ci, _)| *ci == j);
            if is_display && (c0..j).any(|k| pl.clusters.get(k).is_some_and(|c| c.kind != ClKind::Marker)) {
                end = LineEnd::Wrap;
                break;
            }
            // Text after a right/centre tab grows leftwards into the tab's space first.
            let absorbs = pending_tab.is_some_and(|(tj, stop, _)| {
                let room = pl.clusters.get(tj).map(|t| t.adv).unwrap_or(0.0);
                match stop.align {
                    TabAlign::Right | TabAlign::Decimal => room >= pl.whole_advance(j),
                    TabAlign::Center => {
                        let half = pl.whole_advance(j) / 2.0;
                        room >= half && x + half <= right_edge + 0.01
                    }
                    _ => false,
                }
            });
            let shrink = if shrink_spaces && tab_shrinks { space_shrink_room(space_w, space_n) } else { 0.0 };
            // The automatic space after the line's last character takes no room.
            // Nor does its kerning with the letter after it, nor what a grapheme drawn in several
            // pieces can't leave behind.
            let end_x = x + pl.whole_advance(j) - pl.auto_space_after(j) - line_end_kern(pl, j);
            let squeezed = !absorbs && shrink > 0.0 && end_x > right_edge + 0.01 && end_x <= right_edge + shrink + 0.01;
            let mut fits = absorbs
                || end_x <= right_edge + shrink + 0.01
                || c.kind == ClKind::Space
                || c.kind == ClKind::Marker
                || slack_until.is_some_and(|e| j <= e);
            // A word that only fits by shrinking the spaces may not stick out too far.
            if fits && squeezed && !matches!(c.kind, ClKind::Space | ClKind::Marker) && slack_until.is_none_or(|e| j > e) {
                let ws = last_break.filter(|b| *b >= c0).map_or(c0, |b| b + 1);
                fits = overhang_fits(pl, (c0, ws, j), x, xs.get(ws.saturating_sub(c0)).copied().unwrap_or(x), right_edge, space_n);
            }
            // A word with nowhere to break before it that overflows only by what a substitute font
            // adds stays whole instead of breaking mid-word.
            if !fits
                && j > c0
                && last_break.filter(|bk| *bk >= c0).is_none()
                && let Some(e) = slack_word(pl, j, x, xs.first().copied().unwrap_or(line_start_x), right_edge)
            {
                slack_until = Some(e);
                fits = true;
            }
            // Zero-width marks (bookmarks, field and comment marks) aren't content: what follows
            // them at the start of a line counts as the line's first item and stays on it, as
            // Word keeps zenodo-128's 471 pt picture after a bookmark on its paragraph's first line
            // (in a 468 pt column) instead of leaving an empty line above it.
            // (Nor is a floating object's anchor.)
            if !fits && j > c0 && (c0..j).all(|k| pl.clusters.get(k).is_some_and(takes_no_width)) {
                fits = true;
            }
            // Nor does a line end between the drawn pieces of one grapheme.
            if !fits && !pl.is_edit_boundary(c.start) {
                fits = true;
            }
            if !fits && j > c0 {
                // Wrap: back up to the last break opportunity on this line.
                end = LineEnd::Wrap;
                // Hyphenate only when the plain break leaves more than the hyphenation zone empty.
                if let (Some(bk), Some((pj, px))) = (last_break, last_plain)
                    && pj >= c0
                    && pj < bk
                    && pl.hyph_after.binary_search(&(bk as u32)).is_ok()
                    && right_edge - px <= zone
                {
                    last_break = Some(pj);
                }
                // A tab right before a word that doesn't fit goes to the next line with it, when the
                // word fits after the tab there (a contents entry's leader and page number).
                if let Some(tj) = last_break.filter(|_| behind_float.is_none())
                    && pl.clusters.get(tj).is_some_and(|c| c.kind == ClKind::Tab)
                    && hanging_tab != Some(tj)
                    && (c0..tj).any(|k| pl.clusters.get(k).is_some_and(takes_room))
                {
                    let ptab = pl.ptabs.iter().find(|t| t.0 == tj);
                    let next = ptab.map_or_else(
                        || next_tab(rp.indent_left, &rp.tabs, default_tab, hanging_at, tab_origin),
                        |&(_, align, base, leader)| ptab_stop(align, base, leader, width, (rp.indent_left, rp.indent_right)),
                    );
                    let from = if matches!(next.align, TabAlign::Left | TabAlign::Bar | TabAlign::Clear) { next.pos } else { rp.indent_left };
                    if widths.get(tj + 1).is_some_and(|w| *w <= base_right - from + 0.01) {
                        last_break = Some(tj - 1);
                        pending_tab = None;
                        leaders.retain(|(k, _)| *k < tj);
                    }
                }
                // A break after nothing but zero-width marks (a field's start, a bookmark) would
                // leave an empty line: zenodo-103's citation fields in 17 pt wide cells break their
                // too-long "[42]" after "[42" in Word's PDF, on the cell's first line.
                let blank = |bk: usize| (c0..=bk).all(|k| pl.clusters.get(k).is_some_and(|c| c.kind == ClKind::Marker));
                if let Some(bk) = last_break.filter(|bk| *bk >= c0 && !blank(*bk)) {
                    xs.truncate(bk + 1 - c0);
                    j = bk + 1;
                    // Recompute x for the kept clusters.
                    x = xs.last().copied().unwrap_or(line_start_x) + pl.clusters.get(bk).map(|c| c.adv).unwrap_or(0.0);
                } else {
                    // No opportunity: break here (a long word), unless the span is beside a
                    // floating object and the word fits the full line; then it tries the row's
                    // next span, or the next row. The word runs to the next break that isn't a
                    // hyphenation point.
                    let full = base_right - row_lo;
                    skip = narrowed && skipped < 50 && widths.get(c0).is_some_and(|w| *w <= full + 0.01);
                    // Never between a ligature's letters: back up to the first of them (unless it
                    // starts the line).
                    let inside =
                        |k: usize| pl.clusters.get(k).is_some_and(|c| (c.kind == ClKind::Text && c.g1 <= c.g0) || !pl.is_edit_boundary(c.start));
                    let mut b = j;
                    while b > c0 && inside(b) {
                        b -= 1;
                    }
                    if b < j
                        && b > c0
                        && !skip
                        && let Some(bx) = xs.get(b - c0).copied()
                    {
                        xs.truncate(b - c0);
                        x = bx;
                        j = b;
                    }
                }
                break;
            }
            xs.push(x);
            x += c.adv;
            if c.kind == ClKind::Space && text_seen {
                space_w += c.adv;
                space_n += 1;
            }
            if !blank_cluster(&c) {
                text_seen = true;
            }
            // Decimal/center/right tab: shift pending text as it grows.
            if let Some((tj, stop, tx)) = pending_tab {
                // For a right or decimal tab `x` includes the room the tab has so far. Counted as
                // text, it took the room away again at every other cluster of a number without a
                // '.', moving the whole line each time (quadratic in the line's clusters).
                let room = pl.clusters.get(tj).map_or(0.0, |c| c.adv);
                let seg_w = x - tx - if matches!(stop.align, TabAlign::Right | TabAlign::Decimal) { room } else { 0.0 };
                let shift = match stop.align {
                    TabAlign::Right => stop.pos - tx - seg_w,
                    TabAlign::Center => stop.pos - tx - seg_w / 2.0,
                    // Up to the first '.' of its text.
                    TabAlign::Decimal => stop.pos - tx - decimal.width_to_point(pl, tj, j).unwrap_or(seg_w),
                    _ => 0.0,
                };
                let shift = shift.max(0.0);
                let old = pl.clusters.get(tj).map(|c| c.adv).unwrap_or(0.0);
                if (shift - old).abs() > 0.001 {
                    let delta = shift - old;
                    if let Some(c) = pl.clusters.get_mut(tj) {
                        c.adv = shift;
                    }
                    let from = tj + 1 - c0;
                    for v in xs.iter_mut().skip(from) {
                        *v += delta;
                    }
                    x += delta;
                }
            }
            if is_display {
                // Markers right after it stay on its line; anything else starts a new one.
                j += 1;
                while j < n && pl.clusters.get(j).is_some_and(|c| c.kind == ClKind::Marker) {
                    xs.push(x);
                    j += 1;
                }
                // A line break right after it ends its line instead of taking one of its own:
                // zenodo-056's scaling equation ends in a break, and Word's PDF leaves one empty
                // line under it, not two.
                if pl.clusters.get(j).is_some_and(|c| c.kind == ClKind::LineBreak) {
                    xs.push(x);
                    j += 1;
                    end = LineEnd::LineBreak;
                    break;
                }
                end = if j >= n { LineEnd::Para } else { LineEnd::Wrap };
                break;
            }
            if c.break_after {
                let hyph = pl.hyph_after.binary_search(&(j as u32)).is_ok();
                if !hyph {
                    last_break = Some(j);
                    last_plain = Some((j, x));
                } else if hyph_ok
                    && !pl.clusters.get(j + 1).is_some_and(|n| n.kind == ClKind::Text && n.g1 <= n.g0)
                    && x - line_end_kern(pl, j) + hyphen_glyph(pl, c.style, &mut hcache).2 <= right_edge + shrink + 0.01
                {
                    last_break = Some(j);
                }
            }
            j += 1;
        }
        if skip {
            skipped += 1;
            if !row_rest.is_empty() {
                // The word goes on to the row's next span, still from the carried place.
                carry = line_carry;
            } else {
                top = if lines.len() > row_first {
                    top + even_row(lines.get_mut(row_first..).unwrap_or_default())
                } else {
                    // Nothing on this row: go below the first object that ends, as when no span is wide enough.
                    exclusions
                        .iter()
                        .filter(|e| e.meets(top, est_h, row_lo, base_right))
                        .map(|e| e.bottom)
                        .reduce(f32::min)
                        .map_or(top + est_h, |below| slot_top(exclusions, top, below, slot_h, !lines.is_empty()))
                };
            }
            continue;
        }
        if let Some(at) = behind_float.filter(|_| end == LineEnd::Wrap) {
            carry = Some(x.max(at));
        }
        if end == LineEnd::Para || end == LineEnd::Wrap {
            let xc = x - if end == LineEnd::Wrap && j > c0 { line_end_kern(pl, j - 1) } else { 0.0 };
            resolve_tab(pl, &mut pending_tab, &mut xs, c0, xc, &mut x);
        }
        if j >= n && end != LineEnd::Wrap && !matches!(end, LineEnd::LineBreak | LineEnd::PageBreak | LineEnd::ColumnBreak) {
            end = LineEnd::Para;
        }
        let c1 = j.max(c0);
        // Ensure progress.
        let (c1, j) = if c1 == c0 && c0 < n { (c0 + 1, c0 + 1) } else { (c1, j) };
        while xs.len() < c1 - c0 {
            let last = xs.last().copied().unwrap_or(line_start_x);
            let adv = pl.clusters.get(c0 + xs.len().saturating_sub(1)).map(|c| c.adv).unwrap_or(0.0);
            xs.push(if xs.is_empty() { line_start_x } else { last + adv });
        }
        xs.truncate(c1 - c0);
        // A line wrapped at a hyphenation point shows a hyphen after its last cluster.
        let hyphen = (end == LineEnd::Wrap && c1 > c0 && pl.hyph_after.binary_search(&((c1 - 1) as u32)).is_ok())
            .then(|| pl.clusters.get(c1 - 1).map(|c| hyphen_glyph(pl, c.style, &mut hcache)))
            .flatten();
        let end_x = match (xs.last(), c1.checked_sub(1).and_then(|k| pl.clusters.get(k).map(|c| (k, c)))) {
            (Some(lx), Some((k, c))) => lx + c.adv - line_end_kern(pl, k) + hyphen.map_or(0.0, |h| h.2),
            _ => line_start_x,
        };
        xs.push(end_x);
        pending_tab = None;
        let _ = pending_tab;

        // Vertical metrics.
        // The list label is on this line: the first, or the one after an opening page break.
        let break_only = |c0: usize, c1: usize| {
            pl.clusters.get(c0..c1).is_some_and(|cs| {
                cs.iter().any(|c| c.kind == ClKind::PageBreak) && cs.iter().all(|c| matches!(c.kind, ClKind::PageBreak | ClKind::Marker))
            })
        };
        let labelled = pl.label.is_some()
            && ((lines.is_empty() && !break_only(c0, c1))
                || (lines.len() == 1 && lines.first().is_some_and(|l| l.end == LineEnd::PageBreak && break_only(l.c0, l.c1))));
        let picture_spacing = env.table.is_none()
            && grid.is_none()
            && match rp.line_spacing {
                LineSpacing::Multiple(_) => true,
                // (A label is text on the line: its descent stays.)
                LineSpacing::AtLeast(_) => !labelled,
                LineSpacing::Exactly(_) => false,
            };
        let (mut asc, mut desc) = (0.0f32, 0.0f32);
        // The text's own ascent and descent, before raising or lowering (exact spacing).
        let (mut raw_asc, mut raw_desc) = (0.0f32, 0.0f32);
        // The tallest picture on the line (it sits on the baseline).
        let mut obj_asc = 0.0f32;
        // And how far the lowest one reaches below the baseline.
        let mut obj_desc = 0.0f32;
        let exact = matches!(rp.line_spacing, LineSpacing::Exactly(_));
        // The tallest of the line's runs by itself: what multiple spacing adds its share of.
        let mut single = 0.0f32;
        // Whether text or an equation needs descent below the baseline. Outside table cells,
        // spaces, alignment tabs and break markers don't add descent to a pictures-only line.
        let mut text = false;
        // Whether a picture is underlined: its font's descent stays below it for the underline (Word).
        let mut underlined = false;
        let mut any = false;
        let dropped = pl.drop_cap.map_or(0, |d| d.0);
        // A tab doesn't make a line holding text taller, whatever its font (zenodo-091: Word steps
        // contents lines of 11 pt Arial around 12 pt Calibri tabs by Arial's line). A line of only
        // tabs, spaces and objects keeps their heights.
        let has_text = pl.clusters.get(c0..c1).is_some_and(|cs| {
            cs.iter().any(|c| match c.kind {
                ClKind::Text => true,
                // An equation is text.
                ClKind::Object(o) => pl.maths.iter().any(|(m, _)| *m == o),
                _ => false,
            })
        });
        // Spaces hanging after a line's last text don't make it taller either (govuk-065 ends
        // paragraphs of 11 pt text with a space in the 12 pt default size; Word steps those last
        // lines like the others).
        // (En spaces too: govuk-048's "Contact for enquiries:" in 10 pt ends in a 12 pt space and
        // an empty form field's five en spaces; Word sets the line by the 10 pt text.)
        let last_text = pl.clusters.get(c0..c1).and_then(|cs| cs.iter().rposition(|c| !matches!(c.kind, ClKind::Space | ClKind::Marker) && !c.blank));
        for (k, c) in pl.clusters.get(c0..c1).into_iter().flatten().enumerate() {
            // Nor do spaces among it: Word sizes a line by its other characters.
            if has_text && (c.kind == ClKind::Space || (c.blank && last_text.is_some_and(|t| k > t))) {
                continue;
            }
            // Nor does a line, page or column break after text make the line taller: zenodo-049 ends a
            // paragraph of 11 pt text with a page break in a 12 pt run, and Word steps that line
            // like the others. govuk-024's 24 pt manual break follows 8 pt form text; Word keeps
            // that first line at 8 pt. A blank line still takes its break's own formatting.
            if c.kind == ClKind::Marker
                || c0 + k < dropped
                || (has_text && matches!(c.kind, ClKind::Tab | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak))
            {
                continue;
            }
            // A floating object's anchor isn't text: its run's font doesn't make the line taller
            // (govuk-005: anchors in runs of the text's size in a paragraph with a 1pt mark,
            // which Word fits below a table at the foot of the page).
            if matches!(c.kind, ClKind::Object(_)) && c.obj_h <= 0.0 && !pl.maths.iter().any(|(m, _)| c.kind == ClKind::Object(*m)) {
                continue;
            }
            if let Some(st) = pl.styles.get(c.style as usize) {
                // A picture sits on the baseline of its run: the line keeps that font's ascent
                // and descent, and grows above the baseline to fit a taller picture.
                let (a, d) = if matches!(c.kind, ClKind::Object(_)) && c.obj_h > 0.0 {
                    if pl.maths.iter().any(|(k, _)| c.kind == ClKind::Object(*k)) {
                        // An equation is text: its ascent and descent count like the text's.
                        text = true;
                        (c.obj_h, c.obj_d)
                    } else {
                        obj_asc = obj_asc.max(c.obj_h - c.obj_d);
                        // A lowered one reaches below the baseline (in an exact line no further than
                        // its height, for the baseline to stay in the line).
                        obj_desc = obj_desc.max(if exact { c.obj_d.min(c.obj_h) } else { c.obj_d });
                        // A text box is no picture: its line keeps the font's descent.
                        text |= pl.inline_boxes.iter().any(|k| c.kind == ClKind::Object(*k));
                        underlined |= st.rc.underline != doc4me_doc::props::Underline::None;
                        (st.ascent, st.descent)
                    }
                } else {
                    text |= if picture_spacing {
                        !matches!(c.kind, ClKind::Space | ClKind::Tab | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak)
                    } else {
                        c.kind != ClKind::Tab
                    };
                    // `obj_h` is set on text clusters only under ruby text, which the line grows to fit.
                    // Lowered text (a negative shift) reaches that much less high and that much lower,
                    // as raised text reaches higher and less low: a line lowered throughout is as tall
                    // as before, only lower (govuk-052: Arial 11 lowered 1 pt steps 12.6 pt in Word,
                    // its first line, with unlowered words too, 13.7 pt), and one raised by more
                    // than its descent has none.
                    raw_asc = raw_asc.max(st.ascent);
                    raw_desc = raw_desc.max(st.descent);
                    // `obj_d` on a text cluster: a form check box bigger than its text reaches
                    // that far below the baseline.
                    // An explicit baseline offset on a blank run does not raise the line.
                    // Word keeps the same line spacing around the raised spaces after footnote
                    // references in govuk-037.
                    let shift = if (c.kind == ClKind::Space || c.blank) && st.rc.position > 0.0 { st.shift - st.rc.position } else { st.shift };
                    // Word sizes a superscript or subscript's line at the full font size and leaves
                    // out its raise or drop: 11 pt subscript beside 11 pt text keeps the text's
                    // line. Only a `w:position` raise or lowering counts.
                    let (ascent, descent, rise) = match st.full_size() {
                        Some(k) => (st.ascent * k, st.descent * k, shift - (st.rc.baseline_shift() - st.rc.position)),
                        None => (st.ascent, st.descent, shift),
                    };
                    ((ascent + rise).max(c.obj_h + shift).max(0.0), (descent - rise).max(0.0).max(c.obj_d))
                };
                asc = asc.max(a);
                desc = desc.max(d);
                single = single.max(a + d);
                any = true;
            }
        }
        if (!any || (asc == 0.0 && desc == 0.0))
            && let Some(st) = pl.styles.get(mark_style as usize)
        {
            // (A raised or lowered mark moves its line as raised text does.)
            (asc, desc) = st.mark_extent();
        } else if c1 >= n
            && end == LineEnd::Para
            && env.table.is_none()
            && pl.clusters.get(c0..c1).is_some_and(|cs| {
                cs.iter().all(|c| {
                    matches!(c.kind, ClKind::Space | ClKind::Tab | ClKind::Marker) || (matches!(c.kind, ClKind::Object(_)) && c.obj_h <= 0.0)
                })
            })
            && let Some(st) = pl.styles.get(mark_style as usize)
        {
            // A last line of only tabs, spaces and floating objects' anchors is as tall as its
            // paragraph mark when that is bigger (govuk-015: a 26pt mark after a tab and a
            // floating text box). Lines with text keep their text's height, and so do lines in
            // table cells (zenodo-072, -093, -118: a bigger mark there doesn't count).
            asc = asc.max(st.ascent);
            desc = desc.max(st.descent);
            single = single.max(st.ascent + st.descent);
        }
        // A line mixing fonts is as much taller as its runs' extents make it, once: spacing in
        // lines adds (m - 1) times the tallest run, not the whole line.
        let lead = if single > 0.0 { single.min(asc + desc) } else { asc + desc };
        let (text_asc, text_desc) = (asc, desc);
        // A list label taller than the text makes the line taller above the baseline only: its
        // descent doesn't count. Word steps lines with Courier New "o" bullets (10 pt, 3.0 pt
        // descent) by their text's line alone: zenodo-083's 11 pt Times New Roman items 12.65 pt
        // apart, zenodo-107's, zenodo-156's, zenodo-067's and govuk-037's likewise.
        if labelled && let Some(lab) = &pl.label {
            for st in lab.runs.iter().filter_map(|r| pl.styles.get(r.style as usize)) {
                // (A number raised with `w:position` reaches that much further up.)
                asc = asc.max(st.ascent + st.rc.position.max(0.0));
            }
        }
        // Multiple spacing adds its share of the font's height to a picture line; it never
        // scales the picture itself (WordCraft dc388cfa, measured in Word). Text beside the
        // picture also keeps its descent. So do table cells: zenodo-157's rows of an 11 pt heading
        // and a picture (1.15 spacing) are 1.9 pt taller than the picture in Word's PDF.
        let natural = asc + desc;
        let below =
            if text || underlined || (labelled && matches!(rp.line_spacing, LineSpacing::AtLeast(_))) { desc.max(obj_desc) } else { obj_desc };
        // (Pictures alone reach from their top to their bottom; beside text the line holds that too.)
        let above = if text || underlined { obj_asc.max(asc) } else { obj_asc };
        let pictures = if obj_asc > asc || obj_desc > 0.0 { above + below } else { 0.0 };
        // Before Word 2013 layout a wrapped line of only pictures takes no extra spacing: it holds
        // neither the paragraph mark nor text (Word, 80 pt pictures one per line at double spacing:
        // 80 pt apart in compatibility mode 14, 80 pt and the font's height in 15). A list label is text.
        let pictures_only = picture_spacing && !text && obj_asc + obj_desc > 0.0;
        let last = c1.checked_sub(1).and_then(|k| pl.clusters.get(k)).map(|c| c.kind);
        let wrapped = c1 < n && !matches!(last, Some(ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak));
        let line_spacing = match rp.line_spacing {
            LineSpacing::Multiple(m) if pictures_only && wrapped && !labelled && env.doc.settings.compat_mode < doc4me_doc::COMPAT_MODE_CURRENT => {
                LineSpacing::Multiple(m.min(1.0))
            }
            other => other,
        };
        // Document grid: the line takes whole line pitches, its text centred in them.
        let (height, centred) = match (line_spacing, grid) {
            (LineSpacing::Multiple(m), Some(g)) => ((g.snap_height(natural) * m).max(g.snap_height(pictures)), true),
            (LineSpacing::AtLeast(v), Some(g)) => (g.snap_height(natural.max(pictures)).max(v), true),
            (LineSpacing::Multiple(m), None) => {
                // A list number or bullet taller than the text adds what sticks out above it,
                // unscaled: the multiple applies to the text's line only, and the number's descent
                // fits in the room the text's line has below its baseline. zenodo-039's Symbol
                // bullets on 11 pt Times New Roman at 1.15 make the line 0.79 pt taller in Word's
                // PDF (Symbol's 11.06 pt ascent over the text's 10.27), zenodo-052's on 14 pt
                // Calibri 0.75 pt (20.4 against 19.65), and zenodo-165's 10 pt numbers on 8 pt text
                // leave the lines below them 18.5 pt on (not 19.0).
                // Beside a picture alone on its line the number adds nothing (Word: a 144 pt
                // picture at 1.25 spacing takes as much with a 24 pt number as without one).
                let picture_alone = pictures_only && !underlined;
                if m >= 1.0 && !picture_alone && (asc > text_asc + 0.001 || desc > text_desc + 0.001) {
                    let text_line = text_asc + text_desc;
                    let scaled = (text_line + (m - 1.0) * lead).max(pictures + (m - 1.0) * lead);
                    let above = (asc - text_asc).max(0.0);
                    let below = (desc - (scaled - text_asc)).max(0.0);
                    (scaled + above + below, false)
                } else {
                    ((natural + (m - 1.0) * lead).max(pictures + (m - 1.0).max(0.0) * lead), false)
                }
            }
            (LineSpacing::AtLeast(v), None) => (natural.max(pictures).max(v), false),
            (LineSpacing::Exactly(v), _) => (v, false),
        };
        let baseline = if centred {
            let up = asc.max(obj_asc);
            top + ((height - up - desc.max(obj_desc)) / 2.0).max(0.0) + up
        } else if pictures_only
            && !underlined
            && let LineSpacing::Multiple(m) = line_spacing
        {
            top + (natural * m.min(1.0) - obj_asc - obj_desc).max(0.0) + obj_asc
        } else if pictures_only && !underlined && matches!(rp.line_spacing, LineSpacing::AtLeast(_)) {
            // Pictures alone stand on the bottom of their line.
            top + height - obj_desc
        } else if let LineSpacing::Exactly(_) = rp.line_spacing
            && raw_asc + raw_desc > height + 0.01
            && obj_asc <= 0.0
        {
            // Text taller than its exact line: Word shares the line between the font's ascent and
            // descent (before any raising or lowering, which then moves the text). govuk-044's
            // page number, 20 pt Tahoma lowered 12 pt in a 10 pt exact line, has its baseline
            // 20.3 pt below the frame's top in Word's PDF: 10 × 20.0 / 24.1 + 12.
            // The share is the paragraph font's, whatever else the line holds: govuk-020's
            // 12 pt exact lines of 11 pt Arial step 12.0 pt in Word's PDF, the first one with a
            // check box drawn by a taller fallback face too.
            let (a, d) = pl.styles.get(mark_style as usize).map_or((raw_asc, raw_desc), |m| (m.ascent, m.descent));
            let (a, d) = if a + d > 0.0 { (a, d) } else { (raw_asc, raw_desc) };
            top + height * a / (a + d)
        } else if let LineSpacing::Exactly(_) = rp.line_spacing
            && holds_only_equations(pl, c0..c1)
            && let Some(m) = pl.styles.get(mark_style as usize)
        {
            // An equation leaves the baseline of an exact line where its text's is, however deep
            // it goes.
            let (a, d) = (m.ascent, m.descent);
            top + if a + d > height && a + d > 0.0 { height * a / (a + d) } else { height - d }
        } else {
            top + baseline_offset(rp.line_spacing, asc, height, desc.max(obj_desc)).max(obj_asc.min(height - below))
        };

        // Alignment / justification (trailing spaces hang).
        let mut content_end = xs.last().copied().unwrap_or(line_start_x);
        for k in (c0..c1).rev() {
            match pl.clusters.get(k).map(|c| c.kind) {
                Some(ClKind::Space) | Some(ClKind::Marker) | Some(ClKind::LineBreak) | Some(ClKind::PageBreak) | Some(ClKind::ColumnBreak) => {
                    content_end = xs.get(k - c0).copied().unwrap_or(content_end);
                }
                _ => {
                    // The automatic space after the line's last character goes with the wrap.
                    content_end -= pl.auto_space_after(k);
                    break;
                }
            }
        }
        let slack = right_edge - content_end;
        let last_tab = (c0..c1).rev().find(|k| pl.clusters.get(*k).is_some_and(|c| c.kind == ClKind::Tab));
        let align_from = last_tab.map(|k| k + 1).unwrap_or(c0);
        let display = pl.displays.iter().find(|(ci, _)| *ci >= c0 && *ci < c1).map(|d| d.1);
        // One whose first word did not fit there and moved below is aligned as an ordinary line.
        let align = if env.joined && lines.is_empty() && top <= 0.0 { Align::Left } else { rp.align };
        let shift = match (display, align) {
            (Some(MathJc::Left), _) => 0.0,
            (Some(MathJc::Right), _) => slack,
            (Some(_), _) => slack / 2.0,
            (None, Align::Center) => slack / 2.0,
            (None, Align::Right) => slack,
            _ => 0.0,
        };
        if shift > 0.0 && slack > 0.0 {
            // With ordinary tabs, paragraph alignment moves the line as a whole. List labels,
            // displayed equations and RTL lines keep their own anchoring rules.
            let whole_line = display.is_none() && pl.label.is_none() && !rtl_para;
            let shift_from = if whole_line { c0 } else { align_from };
            for v in xs.iter_mut().skip(shift_from - c0) {
                *v += shift;
            }
            if first
                && last_tab.is_none()
                && let Some(label) = pl.label.as_mut()
            {
                label.x += shift;
            }
        }
        // Thai Distributed justifies like Justify (not the last line) and spreads the room between
        // characters like Distributed.
        let thai = rp.align == Align::ThaiDistribute;
        let justify = display.is_none()
            && ((rp.align == Align::Justify
                && (end == LineEnd::Wrap || (end == LineEnd::LineBreak && !env.doc.settings.do_not_expand_shift_return)))
                || (thai && matches!(end, LineEnd::Wrap | LineEnd::LineBreak))
                || rp.align == Align::Distribute);
        // A line that only fits with shrunk spaces is shrunk, the last line of the paragraph too.
        let shrink = display.is_none() && shrink_spaces && slack < 0.0 && tab_shrinks;
        if shrink {
            shrink_line_spaces(pl, &mut xs, (c0, align_from), c1, content_end, slack);
        } else if justify && slack > 0.0 {
            // Leading spaces keep their width so text indented with spaces stays where they put
            // it. Markers and floating-object anchors are blank, not the first character.
            let text_from = (align_from..c1).find(|k| pl.clusters.get(*k).is_some_and(|c| !blank_cluster(c))).unwrap_or(c1);
            let spaces: Vec<usize> = (text_from..c1)
                .filter(|k| {
                    // At a wrap the gap belongs to neither line: never after the last syllable.
                    if k + 1 < c1 && pl.syllable_gaps.get(*k) == Some(&true) {
                        return true;
                    }
                    pl.clusters.get(*k).is_some_and(|c| c.kind == ClKind::Space) && xs.get(k - c0).copied().unwrap_or(f32::MAX) < content_end - 0.01
                })
                .collect();
            if rp.align == Align::Distribute || thai || spaces.is_empty() {
                if rp.align == Align::Distribute || thai {
                    // Spread the room up to the last character shown: trailing spaces and marks
                    // hang past the margin, so the text itself ends at it.
                    let last = (text_from..c1).rev().find(|k| pl.clusters.get(*k).is_some_and(|c| !blank_cluster(c))).unwrap_or(text_from);
                    let cnt = (last - text_from).max(1) as f32;
                    let per = slack / cnt;
                    for (q, v) in xs.iter_mut().enumerate().skip(text_from - c0) {
                        let k = (q + c0 - text_from) as f32;
                        *v += per * k.min(cnt);
                    }
                }
            } else {
                let per = slack / spaces.len() as f32;
                let mut add = 0.0;
                let mut si = 0;
                for k in text_from..c1 {
                    if let Some(v) = xs.get_mut(k - c0) {
                        *v += add;
                    }
                    if spaces.get(si) == Some(&k) {
                        add += per;
                        si += 1;
                    }
                }
                if let Some(v) = xs.last_mut() {
                    *v += add;
                }
            }
        }
        let start = pl.clusters.get(c0).map(|c| c.start).unwrap_or(pl.text_len);
        let stop = if c1 > c0 { pl.clusters.get(c1 - 1).map(|c| c.end).unwrap_or(pl.text_len) } else { start };
        if first_x0.is_none() {
            first_x0 = xs.first().copied();
        }
        let mut line = Line {
            top,
            height,
            baseline,
            text_desc: if pictures_only { obj_desc } else { desc.max(obj_desc) },
            caret: (text_asc.max(obj_asc), text_desc),
            c0,
            c1,
            xs,
            leaders,
            end,
            start,
            stop,
            left,
            right: right_edge,
            hyphen,
            beside,
            vis: Vec::new(),
            rtl: rtl_para,
        };
        if bidi {
            reorder_line(pl, &mut line, width);
        }
        lines.push(line);
        first = false;
        skipped = 0;
        i = j;
        // Text that wrapped continues on the row's far side; anything else ends the row.
        if end != LineEnd::Wrap || i >= n {
            row_rest.clear();
        }
        if row_rest.is_empty() {
            top += even_row(lines.get_mut(row_first..).unwrap_or_default());
        }
        // A break that clears floating objects: what follows starts below those on its side.
        if end == LineEnd::LineBreak
            && let Some(clear) = pl.break_clears.iter().find(|(k, _)| (c0..c1.max(j)).contains(k)).map(|(_, c)| *c)
        {
            top = cleared_top(exclusions, top, est_h, clear, rtl_para, width);
        }
        if i >= n {
            // A paragraph ending with a line break gets an empty last line.
            if matches!(end, LineEnd::LineBreak | LineEnd::PageBreak | LineEnd::ColumnBreak) {
                // (Moved up or down with a raised or lowered mark.)
                let (asc, desc) = pl.styles.get(mark_style as usize).map_or((10.0, 3.0), StyleRun::mark_extent);
                let natural = asc + desc;
                let h = match (rp.line_spacing, grid) {
                    (LineSpacing::Multiple(m), Some(g)) => g.snap_height(natural) * m,
                    (LineSpacing::AtLeast(v), Some(g)) => g.snap_height(natural).max(v),
                    (LineSpacing::Multiple(m), None) => natural * m,
                    (LineSpacing::AtLeast(v), None) => natural.max(v),
                    (LineSpacing::Exactly(v), _) => v,
                };
                // The empty line after a trailing break follows paragraph alignment just like
                // an otherwise empty paragraph (WordCraft #4293).
                let empty_slack = (base_right - rp.indent_left).max(0.0);
                let empty_shift = match rp.align {
                    Align::Center => empty_slack / 2.0,
                    Align::Right => empty_slack,
                    _ => 0.0,
                };
                let x0 = rp.indent_left;
                let (x0, left, right) = if rtl_para { (width - x0, width - base_right, width - x0) } else { (x0, x0, base_right) };
                lines.push(Line {
                    top,
                    height: h,
                    baseline: top + if grid.is_some() { h - desc } else { baseline_offset(rp.line_spacing, asc, h, desc) },
                    text_desc: desc,
                    caret: (asc, desc),
                    c0: n,
                    c1: n,
                    xs: vec![if rtl_para { x0 - empty_shift } else { x0 + empty_shift }],
                    leaders: Vec::new(),
                    end: LineEnd::Para,
                    start: pl.text_len,
                    stop: pl.text_len,
                    left,
                    right,
                    hyphen: None,
                    beside: false,
                    vis: Vec::new(),
                    rtl: rtl_para,
                });
                top += h;
            }
            break;
        }
        if lines.len() > 200_000 {
            break;
        }
    }
    // Hang the drop cap from the first line's caps down to line N's baseline, left of the text.
    if keep == 0
        && let Some((nc, dl, dw)) = pl.drop_cap
        && let (Some(l0), Some(ln)) = (lines.first(), lines.get((dl as usize).min(lines.len()).saturating_sub(1)))
    {
        let short = lines.len() < dl as usize;
        let dy = if short { (dl as f32 - 1.0) * l0.height } else { ln.baseline - l0.baseline };
        let lead = first_x0.unwrap_or(0.0) - first_left.max(rp.indent_left);
        let dx = if rp.drop_cap_margin { lead.max(0.0) + pl.drop_cap_w + rp.drop_cap_distance.unwrap_or(0.0) } else { dw.min(lead) };
        // Toward the start edge: left, or right (and from the letter's right edge) when mirrored.
        let dx = if rtl_para { pl.drop_cap_w - dx } else { dx };
        if short {
            top = top.max(l0.top + l0.height * dl as f32);
        }
        for c in pl.clusters.get(..nc).unwrap_or(&[]).to_vec() {
            for g in pl.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                g.dy -= dy;
                g.dx -= dx;
            }
        }
    }
    if keep == 0
        && rtl_para
        && let Some(lab) = pl.label.as_mut()
    {
        lab.x = width - lab.x - lab.width;
    }
    pl.height = top;
    pl.lines = lines;
}

/// Make a row's lines as tall as its tallest, and return that height.
fn even_row(row: &mut [Line]) -> f32 {
    let h = row.iter().map(|l| l.height).fold(0.0f32, f32::max);
    for l in row {
        l.baseline += h - l.height;
        l.height = h;
    }
    h
}

/// Finish a broken line of a bidirectional paragraph: resolve each cluster's level for the line
/// (UAX #9 rule L1), order the clusters visually (rule L2) and give each its box. `line.xs`
/// arrive in logical order measured from the paragraph's start edge (mirrored for a
/// right-to-left paragraph); afterwards `line.vis` holds the boxes and `xs` their left edges.
fn reorder_line(pl: &ParaLayout, line: &mut Line, width: f32) {
    let rtl_para = line.rtl;
    if rtl_para {
        let (l, r) = (line.left, line.right);
        line.left = width - r;
        line.right = width - l;
    }
    let (c0, c1) = (line.c0, line.c1);
    let n = c1.saturating_sub(c0);
    if n == 0 {
        if rtl_para {
            line.xs = line.xs.iter().map(|x| width - x).collect();
        }
        return;
    }
    let para_level = u8::from(rtl_para);
    let mut levels: Vec<u8> = (c0..c1).map(|k| pl.clusters.get(k).and_then(|c| pl.bidi_levels.get(c.start)).copied().unwrap_or(para_level)).collect();
    // L1: tabs and breaks, and the whitespace before them or at the end of the line, take the
    // paragraph level (so trailing spaces stay at the line's end edge).
    let mut trailing = true;
    for (i, k) in (c0..c1).enumerate().rev() {
        let kind = pl.clusters.get(k).map(|c| c.kind);
        let reset = match kind {
            Some(ClKind::Tab | ClKind::LineBreak) => {
                trailing = true;
                true
            }
            Some(ClKind::Space | ClKind::PageBreak | ClKind::ColumnBreak | ClKind::Marker) => trailing,
            _ => {
                trailing = false;
                false
            }
        };
        if reset && let Some(v) = levels.get_mut(i) {
            *v = para_level;
        }
    }
    if !rtl_para && levels.iter().all(|l| *l == 0) {
        return; // A left-to-right line of a paragraph with right-to-left text elsewhere.
    }
    let order = visual_order(&levels);
    let hyph = line.hyphen.map_or(0.0, |h| h.2);
    let mut w: Vec<f32> = (0..n).map(|i| line.xs.get(i + 1).zip(line.xs.get(i)).map_or(0.0, |(b, a)| b - a)).collect();
    if let Some(last) = w.last_mut() {
        *last -= hyph;
    }
    let total: f32 = w.iter().sum();
    let x0 = line.xs.first().copied().unwrap_or(0.0);
    let mut x = if rtl_para { width - x0 - total } else { x0 };
    let mut vis = vec![VisCl { x: 0.0, w: 0.0, level: para_level }; n];
    for &i in &order {
        if let (Some(v), Some(wi), Some(l)) = (vis.get_mut(i), w.get(i), levels.get(i)) {
            *v = VisCl { x, w: *wi, level: *l };
            x += *wi;
        }
    }
    line.vis = vis;
    let end = line.end_x();
    line.xs = line.vis.iter().map(|v| v.x).chain(std::iter::once(end)).collect();
}

/// Whether the line of clusters `range` holds an equation and no other object.
fn holds_only_equations(pl: &ParaLayout, range: std::ops::Range<usize>) -> bool {
    let mut objects = pl.clusters.get(range).unwrap_or_default().iter().filter_map(|c| match c.kind {
        ClKind::Object(k) if c.obj_h > 0.0 => Some(k),
        _ => None,
    });
    let equation = |k: usize| pl.maths.iter().any(|(m, _)| *m == k);
    objects.next().is_some_and(equation) && objects.all(equation)
}

/// Narrowest span text flows into beside a floating table, points. Word puts an empty
/// paragraph beside a floating table in a 21.3pt gap but not in an 18.6pt one.
const MIN_SPAN: f32 = 20.0;

/// Narrowest span text flows into beside a floating picture or shape, points: Word puts a line
/// in an 18pt gap to its wrap area but not in a 17.95pt one, whatever the wrapping and the text.
const MIN_SPAN_OBJECT: f32 = 18.0;

/// Tight and Through wrapping before Word 2013 layout (compatibility mode 14 and below) need
/// only half that: 9pt fits, 8.95pt doesn't.
const MIN_SPAN_CONTOUR_OLD: f32 = 9.0;

/// The narrowest span text goes into beside `e`, with Word 2013 layout or later (`current`).
fn min_span(e: &Exclusion, current: bool) -> f32 {
    match (e.table, e.tight) {
        (true, _) => MIN_SPAN,
        (false, true) if !current => MIN_SPAN_CONTOUR_OLD,
        _ => MIN_SPAN_OBJECT,
    }
}

/// Where a row starts under Word 2003's indent rules: right after the floating objects that end at
/// or before the indent `lo` on this row and let text past their right side (their outline's right
/// edge for Tight and Through wrapping), never left of the paragraph's own left edge (0) or right
/// of `lo`; `lo` if there are none.
fn tight_row_start(exclusions: &[Exclusion], (top, h): (f32, f32), lo: f32) -> f32 {
    exclusions
        .iter()
        .filter(|e| !e.top_bottom && e.side != WrapText::Left && e.right <= lo && e.meets(top, h, f32::NEG_INFINITY, lo))
        .filter_map(|e| match &e.contour {
            None => Some(e.right),
            Some(c) => c.occupied(top - e.top, top + h - e.top).into_iter().map(|(_, b)| b + e.left).reduce(f32::max),
        })
        .reduce(f32::max)
        // A float out in the left margin doesn't pull the text into the margin after it.
        .map_or(lo, |edge| edge.max(0.0).min(lo))
}

/// How far below a line's top its baseline sits. Multiple spacing at or above single keeps the
/// text at the top of the line and puts the extra leading below the baseline; below single it
/// shrinks the whole box, ascent included (Word's output for docxide-pdf's fixtures: 1.15-spaced
/// Times New Roman 12pt sits one ascent below the line top, not 1.8pt lower). Exact and at-least
/// spacing keep the descent below the baseline and the rest above it.
fn baseline_offset(spacing: LineSpacing, asc: f32, height: f32, desc: f32) -> f32 {
    match spacing {
        LineSpacing::Multiple(m) => asc * m.min(1.0),
        LineSpacing::AtLeast(_) | LineSpacing::Exactly(_) => height - desc,
    }
}

/// The look of a field's result: with the link of the cross-reference it makes, unless its run is
/// in a link already.
fn linked(rc: &Arc<ResolvedChar>, instr: &str) -> Arc<ResolvedChar> {
    match reference_link(instr) {
        Some(link) if rc.link.is_none() => Arc::new(ResolvedChar { link: Some(link), ..(**rc).clone() }),
        _ => rc.clone(),
    }
}

/// Where the line at `top` goes to clear an object ending at `below`: right there, but below a
/// Tight or Through object it stands where it would have without it, on the next of the
/// paragraph's line places (`slot_h` apart, once it has lines).
fn slot_top(exclusions: &[Exclusion], top: f32, below: f32, slot_h: f32, has_lines: bool) -> f32 {
    let slots = has_lines && exclusions.iter().any(|e| e.tight && (e.bottom - below).abs() < 0.01);
    if slots { top + ((below - top) / slot_h - 1e-3).ceil().max(0.0) * slot_h } else { below }
}

/// Where the line after a break that clears floating objects starts: below those the line at
/// `top` would stand beside on the side it clears, then below any reached that way. `exclusions`
/// are mirrored in a right-to-left paragraph, whose left is their right.
fn cleared_top(exclusions: &[Exclusion], mut top: f32, height: f32, clear: BreakClear, rtl: bool, width: f32) -> f32 {
    let on_side = |e: &Exclusion| {
        let left = (e.left + e.right) / 2.0 <= width / 2.0;
        match clear {
            BreakClear::None => false,
            BreakClear::All => true,
            BreakClear::Left => left != rtl,
            BreakClear::Right => left == rtl,
        }
    };
    // Each round passes at least one object, so there are no more rounds than objects.
    for _ in 0..exclusions.len() {
        let below = exclusions
            .iter()
            .filter(|e| e.right > 0.0 && e.left < width && e.bottom > top && e.top < top + height && on_side(e))
            .map(|e| e.bottom)
            .fold(top, f32::max);
        if below <= top || !below.is_finite() {
            break;
        }
        top = below;
    }
    top
}

/// Vertical room before a continued paragraph's line when header drawings cover the full
/// column. This does not rebreak continued text beside partial-width drawings.
pub(crate) fn full_width_wrap_top(exclusions: &[Exclusion], mut top: f32, height: f32, width: f32) -> f32 {
    for _ in 0..50 {
        match row_spans(exclusions, (top, height), (0.0, width), (0.0, width), Some(true)) {
            Err(below) if below > top => top = below,
            _ => break,
        }
    }
    top
}

/// The spans between `bounds` clear of the exclusions for the whole of a block `height` tall from
/// the top on, however narrow; `None` when it can't go beside one of them.
pub(crate) fn block_spans(exclusions: &[Exclusion], height: f32, bounds: (f32, f32)) -> Option<VecDeque<(f32, f32)>> {
    row_spans(exclusions, (0.0, height), bounds, bounds, None).ok()
}

/// The spans of a row at `top` (about `h` tall) between `lo` and `hi` that text can use around
/// the exclusions, left to right (Square wrapping uses both sides of an object). `Err(y)`: none
/// here, try again at `y` (below what's in the way). The gap an object leaves must reach the
/// minimum measured from the `column`'s edges, whatever the paragraph's indents (`current`: Word
/// 2013's layout or an older one; `None` for a block, any gap will do).
fn row_spans(
    exclusions: &[Exclusion],
    (top, h): (f32, f32),
    (lo, hi): (f32, f32),
    (column_left, column_right): (f32, f32),
    current: Option<bool>,
) -> Result<VecDeque<(f32, f32)>, f32> {
    // The whole gap up to the column's edges counts, also where an indent takes part of it from
    // the text; a negative indent reaches past the column but adds nothing to the gap.
    let (span_lo, span_hi) = (lo.min(column_left), hi.max(column_right));
    let crosses = |e: &Exclusion, lo: f32, hi: f32| match current {
        Some(_) => e.meets(top, h, lo, hi),
        // (Unlike a line, a block may end where a floating table starts.)
        None => e.bottom > top && e.top < top + h && e.right > lo && e.left < hi,
    };
    let here: Vec<&Exclusion> = exclusions.iter().filter(|e| if e.top_bottom { crosses(e, lo, hi) } else { crosses(e, span_lo, span_hi) }).collect();
    if let Some(below) = here.iter().filter(|e| e.top_bottom).map(|e| e.bottom).reduce(f32::max) {
        return Err(below);
    }
    // What each object takes of the row: its whole area, or (Tight, Through) the stretches its
    // outline takes, as (left, right, bottom of the object's area, the narrowest span beside it).
    let mut taken: Vec<(f32, f32, f32, f32)> = Vec::new();
    for e in &here {
        let first = taken.len();
        let min = current.map_or(0.0, |current| min_span(e, current));
        match &e.contour {
            None => taken.push((e.left, e.right, e.bottom, min)),
            Some(c) => taken.extend(c.occupied(top - e.top, top + h - e.top).into_iter().map(|(a, b)| (a + e.left, b + e.left, e.bottom, min))),
        }
        // Text on one side only: the object's other side of the row is taken too.
        let Some(mine) = taken.get(first..).filter(|t| !t.is_empty() && !e.side.is_both() && crosses(e, lo, hi)) else { continue };
        let left = mine.iter().map(|t| t.0).fold(f32::INFINITY, f32::min);
        let right = mine.iter().map(|t| t.1).fold(f32::NEG_INFINITY, f32::max);
        let text_left = match e.side {
            WrapText::Left => true,
            WrapText::Right => false,
            // The side with more room on this line (left on a tie).
            _ => left - lo >= hi - right,
        };
        taken.truncate(first);
        taken.push(if text_left { (left, span_hi.max(right), e.bottom, min) } else { (span_lo.min(left), right, e.bottom, min) });
    }
    taken.retain(|(l, r, ..)| *r > span_lo && *l < span_hi);
    if taken.is_empty() {
        return Ok(VecDeque::from([(lo, hi)]));
    }
    // Each span with the minimum of what borders it on the left and on the right (none at the
    // row's ends; the larger wins where two objects end at the same place).
    let mut spans = vec![(span_lo, span_hi, 0.0f32, 0.0f32)];
    for &(left, right, _, min) in &taken {
        spans = spans
            .into_iter()
            .flat_map(|(a, b, ml, mr)| {
                if right <= a || left >= b {
                    let ml = if (right - a).abs() < 0.01 { ml.max(min) } else { ml };
                    let mr = if (left - b).abs() < 0.01 { mr.max(min) } else { mr };
                    vec![(a, b, ml, mr)]
                } else {
                    vec![(a, left.min(b), ml, min), (right.max(a), b, min, mr)]
                }
            })
            .collect();
    }
    let spans: VecDeque<(f32, f32)> = spans
        .into_iter()
        .filter_map(|(a, b, ml, mr)| {
            // A span reaching a column edge is measured from there, any other from its object.
            let from = if ml == 0.0 && a == span_lo { column_left } else { a };
            let to = if mr == 0.0 && b == span_hi { column_right } else { b };
            let (left, right) = (a.max(lo), b.min(hi));
            (right > left && to - from >= ml.max(mr)).then_some((left, right))
        })
        .collect();
    if spans.is_empty() {
        // Nothing wide enough: the line goes below the first object that ends.
        return Err(taken.iter().map(|t| t.2).reduce(f32::min).unwrap_or(top));
    }
    Ok(spans)
}

/// Word's default hyphenation zone (0.25"), points.
const HYPHENATION_ZONE: f32 = doc4me_doc::DEFAULT_HYPHENATION_ZONE;

/// How much of their width the spaces of a justified line may give up to fit more text (Word
/// 2013+, compatibility mode 15). Measured over 381 justified lines of Word's PDFs (zenodo-003,
/// -039 and -157; zenodo-165 left out, its kerning makes the widths unmeasurable): with
/// [`word_overhang_share`] this limit disagrees with 10 of them, most with bold or italic words the
/// measurement can't size; zenodo-039 takes in words needing up to 24.6% of its spaces. The
/// refusals once read as a 22% limit (govuk-072 at 23.0%, zenodo-165's 8 pt text at 20.6% and
/// 21.4%) are words sticking out too far.
const MAX_SPACE_SHRINK: f32 = 0.25;

/// The most of a word (with the space before it) that may stick out past the right edge for the
/// line's spaces to shrink and take it in (justified lines, compatibility mode 15). Word's PDFs:
/// zenodo-157 takes in "bastón" sticking out by 0.34 of it (21.6% of the line's spaces) but not
/// "que" at 0.44 (15.7%) nor "de" at 0.61 (18.1%); zenodo-039 refuses "the" at 0.343 and
/// zenodo-053 takes in "in" at about 0.346, so the limit sits about there. With the limit alone
/// 141 of the 381 measured lines disagree, with this rule 10; line ends matching Word across the
/// corpus go from 69,809 to 71,473 of 75,526.
/// (0.35 on a line of 13 spaces, 0.338 on one of 50: the more spaces, the smaller the share.)
fn word_overhang_share(spaces: usize) -> f32 {
    0.3337 + 0.215 / spaces.max(1) as f32
}

/// How far `n` spaces `width` wide in all may shrink together: [`MAX_SPACE_SHRINK`] of their
/// width.
fn space_shrink_room(width: f32, n: usize) -> f32 {
    if n == 0 || width <= 0.0 || !width.is_finite() {
        return 0.0;
    }
    width * MAX_SPACE_SHRINK
}

/// The kerning cluster `j` loses when the line ends after it inside a word: Word measures a line's
/// last letter without its pair with the letter that goes on to the next line (the letters before
/// a broken pair fit only where they fit on their own; WordCraft swept a cell's width in Word).
fn line_end_kern(pl: &ParaLayout, j: usize) -> f32 {
    match (pl.clusters.get(j), pl.clusters.get(j + 1)) {
        (Some(c), Some(next)) if next.kind == ClKind::Text => c.kern,
        _ => 0.0,
    }
}

/// What kerning added to a glyph's advance (in font units) for its pair with the next glyph. An
/// old-style `kern` table's pair is split between its two glyphs, the second's half in its advance
/// and its offset alike: that half is the pair with the glyph before, which stays on the line.
fn pair_with_next(g: &doc4me_fonts::ShapedGlyph, plain_advance: f64) -> f32 {
    let added = g.x_advance as f32 - plain_advance as f32;
    let before = if added != 0.0 { g.x_offset as f32 } else { 0.0 };
    added - before
}

/// Where the shaping splits the paragraph's graphemes: text is shaped one font and style at a
/// time, so the pieces of an emoji sequence or of a Thai consonant and its tone mark formatted
/// apart are drawn separately. The drawn pieces stay; the caret, clicks and line ends skip the
/// places between them.
fn joined_cluster_starts(text: &str, clusters: &[Cluster]) -> Vec<usize> {
    if text.is_ascii() {
        return Vec::new();
    }
    let boundaries = doc4me_doc::cluster::cluster_starts(text);
    let inside = |c: &Cluster| c.start < text.len() && boundaries.binary_search(&c.start).is_err();
    let mut joined: Vec<usize> = clusters.iter().filter(|c| inside(c)).map(|c| c.start).collect();
    joined.sort_unstable();
    joined.dedup();
    joined
}

/// Neither ordinary nor hyphenated wrapping splits the drawn pieces of one grapheme.
fn keep_graphemes_whole(pl: &mut ParaLayout) {
    if pl.joined_cluster_starts.is_empty() {
        return;
    }
    for c in &mut pl.clusters {
        c.break_after &= pl.joined_cluster_starts.binary_search(&c.end).is_err();
    }
    pl.hyph_after.retain(|&k| pl.clusters.get(k as usize).is_some_and(|c| pl.joined_cluster_starts.binary_search(&c.end).is_err()));
}

/// Whether the word around cluster `j` (from `ws`, on a line from `c0`; the cluster starts at `x`,
/// the word at `word_x`) may be taken into a justified line by shrinking its spaces: it may not
/// stick out past `right_edge` by more than [`word_overhang_share`] of its width with the spaces
/// before it.
fn overhang_fits(pl: &ParaLayout, (c0, ws, j): (usize, usize, usize), x: f32, word_x: f32, right_edge: f32, spaces: usize) -> bool {
    let mut end = x;
    for c in pl.clusters.iter().skip(j) {
        match c.kind {
            ClKind::Marker => continue,
            ClKind::Text | ClKind::Object(_) => {}
            _ => break,
        }
        end += c.adv;
        if c.break_after {
            break;
        }
    }
    // The whole run of spaces before the word counts (a bookmark inside doesn't cut it short).
    let space_before: f32 = pl
        .clusters
        .get(c0..ws)
        .unwrap_or_default()
        .iter()
        .rev()
        .take_while(|c| matches!(c.kind, ClKind::Space | ClKind::Marker))
        .filter(|c| c.kind == ClKind::Space)
        .map(|c| c.adv)
        .sum();
    word_overhang_fits(end - right_edge, end - word_x, space_before, spaces)
}

/// [`overhang_fits`]' rule on its measures: how far the word sticks out, its width and the width
/// of the spaces before it, on a line of `spaces` spaces.
fn word_overhang_fits(overhang: f32, word: f32, space_before: f32, spaces: usize) -> bool {
    overhang <= word_overhang_share(spaces) * (word + space_before) + 0.01
}

/// Take `-slack` (an overflow) out of the line's inner spaces, in proportion to their widths and
/// never more than [`space_shrink_room`] allows. Trailing spaces hang and are left alone.
fn shrink_line_spaces(pl: &ParaLayout, xs: &mut [f32], (c0, from): (usize, usize), c1: usize, content_end: f32, slack: f32) {
    // Leading spaces stay at their original width, so only spaces after the first character may
    // shrink to bring another word onto the line.
    // (`from`: after the line's last tab, or its start.)
    let text_from = (from..c1).find(|k| pl.clusters.get(*k).is_some_and(|c| !blank_cluster(c))).unwrap_or(c1);
    let spaces: Vec<(usize, f32)> = (text_from..c1)
        .filter_map(|k| {
            let c = pl.clusters.get(k).filter(|c| c.kind == ClKind::Space)?;
            (xs.get(k - c0).copied().unwrap_or(f32::MAX) < content_end - 0.01).then_some((k, c.adv))
        })
        .collect();
    let total: f32 = spaces.iter().map(|s| s.1).sum();
    if total <= 0.0 || !slack.is_finite() {
        return;
    }
    let ratio = (-slack / total).clamp(0.0, (space_shrink_room(total, spaces.len()) / total).max(0.0));
    let mut take = 0.0;
    let mut next = spaces.iter().peekable();
    for k in c0..c1 {
        if let Some(v) = xs.get_mut(k - c0) {
            *v -= take;
        }
        if let Some((_, adv)) = next.next_if(|s| s.0 == k) {
            take += adv * ratio;
        }
    }
    if let Some(v) = xs.last_mut() {
        *v -= take;
    }
}

/// A cluster that draws no character: whitespace, a marker, a break, or the anchor of a
/// zero-sized floating object (WordCraft #4307).
/// A zero-width mark, or the anchor of a floating object.
fn takes_no_width(c: &Cluster) -> bool {
    c.kind == ClKind::Marker || (matches!(c.kind, ClKind::Object(_)) && c.adv == 0.0 && c.obj_h == 0.0)
}

fn blank_cluster(c: &Cluster) -> bool {
    matches!(c.kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak)
        || (matches!(c.kind, ClKind::Object(_)) && c.adv == 0.0 && c.obj_h == 0.0)
}

/// The hyphen glyph and advance in a style (cached per paragraph).
fn hyphen_glyph(pl: &ParaLayout, style: u32, cache: &mut Vec<(u32, u32, f32)>) -> (u32, u32, f32) {
    if let Some(h) = cache.iter().find(|h| h.0 == style) {
        return *h;
    }
    let h = pl
        .styles
        .get(style as usize)
        .and_then(|st| {
            let g = doc4me_fonts::shape(&st.face, "-", &[], |c| c).into_iter().next()?;
            let hscale = st.rc.scale / 100.0;
            // A substitute standing in for another font takes that font's hyphen width.
            let adv = match st.fit.and_then(|f| f.advance('-')) {
                Some(w) => w * st.size * hscale,
                None => g.x_advance as f32 * st.glyph_size() / st.face.upem.max(1.0) as f32 * hscale,
            };
            Some((style, g.gid, adv))
        })
        .unwrap_or((style, 0, 0.0));
    cache.push(h);
    h
}

/// Clusters after which a line may end with a hyphen: soft hyphens always, and dictionary or
/// pattern hyphenation points of each word, in the language of its run ([`ProofRun`]), when
/// automatic hyphenation is on (words in capitals only with `caps`). Both are found in `text`, the paragraph as laid out (without what
/// the layout leaves out, [`left_out`]), and `to_para` maps the end of a char there to the
/// paragraph's text.
fn hyphenation_points(text: &str, to_para: impl Fn(usize) -> Option<usize>, pl: &ParaLayout, auto: bool, caps: bool, runs: &[ProofRun]) -> Vec<u32> {
    let mut bytes: Vec<usize> = text.char_indices().filter(|(_, c)| *c == SOFT_HYPHEN).map(|(i, c)| i + c.len_utf8()).collect();
    if auto {
        let lim = doc4me_proof::hyphen::Limits::default();
        let mut start: Option<usize> = None;
        let mut before: Option<char> = None;
        for (i, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
            let word_char = c.is_alphabetic() || c == '\'' || c == '\u{2019}' || doc4me_proof::indic::continues_word(before, c);
            before = Some(c);
            match (start, word_char) {
                (None, true) => start = Some(i),
                (Some(a), false) => {
                    // The patterns are for Latin-script languages: never hyphenate Persian/Arabic words.
                    // Words in capitals (`NASA`, `README`) only when the document allows it.
                    let all_caps = |w: &str| w.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
                    if let Some(w) = text.get(a..i)
                        && w.chars().count() >= lim.min_word
                        && !w.chars().any(doc4me_fonts::is_rtl)
                        && (caps || !all_caps(w))
                    {
                        // The word's language: its first letter's run, found by its place in `p.text`.
                        let first = w.chars().next().map_or(1, char::len_utf8);
                        let lang = to_para(a + first).map(|e| lang_at(runs, e.saturating_sub(first))).unwrap_or_default();
                        let offs: Vec<usize> = w.char_indices().map(|(o, _)| o).collect();
                        for pt in doc4me_proof::hyphen::hyphen_points_in(w, &lim, lang) {
                            if let Some(o) = offs.get(pt) {
                                bytes.push(a + o);
                            }
                        }
                    }
                    start = None;
                }
                _ => {}
            }
        }
    }
    let mut bytes: Vec<usize> = bytes.into_iter().filter_map(to_para).collect();
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes.sort_unstable();
    let mut out: Vec<u32> = pl
        .clusters
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.kind, ClKind::Text | ClKind::Marker) && bytes.binary_search(&c.end).is_ok())
        .map(|(i, _)| i as u32)
        .collect();
    out.dedup();
    out
}

fn pl_text_at(c: &Cluster) -> bool {
    c.dot
}

fn resolve_tab(pl: &mut ParaLayout, pending: &mut Option<(usize, TabStop, f32)>, xs: &mut [f32], c0: usize, x: f32, xo: &mut f32) {
    // Finish a centre/right/decimal tab: its text (possibly empty) ends at `x`.
    let Some((tj, stop, tx)) = pending.take() else { return };
    let seg = x - tx - pl.clusters.get(tj).map(|c| c.adv).unwrap_or(0.0);
    let want = match stop.align {
        TabAlign::Right | TabAlign::Decimal => stop.pos - tx - seg,
        TabAlign::Center => stop.pos - tx - seg / 2.0,
        _ => return,
    }
    .max(0.0);
    let old = pl.clusters.get(tj).map(|c| c.adv).unwrap_or(0.0);
    let delta = want - old;
    if delta.abs() > 0.001 {
        if let Some(c) = pl.clusters.get_mut(tj) {
            c.adv = want;
        }
        for v in xs.iter_mut().skip(tj + 1 - c0) {
            *v += delta;
        }
        *xo += delta;
    }
}

impl ParaLayout {
    /// Whether its first line is on the last line of the paragraph before it (one that didn't
    /// fit there starts below it).
    pub fn shares_line(&self) -> bool {
        self.joined && self.lines.first().is_some_and(|l| l.top <= 0.01)
    }
    /// Size of the paragraph mark (¶), points: its first run's size, as the mark is drawn.
    pub fn mark_size(&self) -> f32 {
        self.styles.first().map(|style| style.size).unwrap_or(11.0)
    }

    /// Width the drawn paragraph mark takes in a selection: its 1 pt gap and 0.6 × font size.
    pub fn mark_width(&self) -> f32 {
        (1.0 + self.mark_size() * 0.6).max(PARA_MARK_WIDTH)
    }

    /// The room a horizontal rule at cluster `k` is placed in, from its left edge to the end of
    /// what the line has left. A first-line indent moves that end along: in Word 36 pt of it ends
    /// the room 36 pt past the right margin, so a rule of the whole line runs over it.
    pub(crate) fn rule_room(&self, line: &Line, k: usize) -> f32 {
        if line.rtl {
            return self.clusters.get(k).map_or(0.0, |c| c.adv);
        }
        let first = if line.c0 == 0 { self.rp.indent_first } else { 0.0 };
        (line.right + first - line.cl_left(k).unwrap_or(0.0)).max(0.0)
    }

    /// The line the list label is drawn on: the first, unless the paragraph opens with a page
    /// break, when Word draws it with the text on the next page.
    pub fn label_line(&self) -> usize {
        let opens_with_break = self.lines.len() > 1
            && self.lines.first().is_some_and(|l| {
                l.end == LineEnd::PageBreak
                    && self.clusters.get(l.c0..l.c1).is_some_and(|cs| cs.iter().all(|c| matches!(c.kind, ClKind::PageBreak | ClKind::Marker)))
            });
        usize::from(opens_with_break)
    }
    /// x of byte offset `off` within line `li` (clamped to the line).
    pub fn x_of(&self, li: usize, off: usize) -> Option<f32> {
        let l = self.lines.get(li)?;
        let off = if self.is_edit_boundary(off) {
            off
        } else {
            // A place between the drawn pieces of one grapheme is at its leading edge.
            let k = self.clusters.partition_point(|c| c.start < off);
            self.clusters.get(..k).unwrap_or_default().iter().rev().find(|c| self.is_edit_boundary(c.start)).map_or(0, |c| c.start)
        };
        let mut from = l.c0;
        self.x_from(l, off, &mut from)
    }
    /// [`Self::x_of`] on line `l`, looking for the cluster at `off` from cluster `*from` on (the
    /// clusters before it must all end at or before `off`: so they do when `from` was left there
    /// by an offset no greater), and leaving `from` at the cluster found. Walks a line's carets
    /// in order in one pass over its clusters (WordCraft #3692, finding 5).
    fn x_from(&self, l: &Line, off: usize, from: &mut usize) -> Option<f32> {
        if !l.vis.is_empty() {
            return self.x_of_bidi(l, off, from);
        }
        for k in *from..l.c1 {
            let c = self.clusters.get(k)?;
            if off <= c.start || off < c.end {
                *from = k;
                return l.xs.get(k - l.c0).copied();
            }
        }
        *from = l.c1;
        l.xs.last().copied()
    }
    /// Each caret offset on line `li` ([`Self::line_offsets`]) with its x ([`Self::x_of`]), in one
    /// pass over the line's clusters: a bidirectional line of many zero-width offsets (hidden
    /// text) made clicks and caret steps quadratic.
    pub fn line_carets(&self, li: usize) -> Vec<(usize, Option<f32>)> {
        let Some(l) = self.lines.get(li) else { return Vec::new() };
        let (mut from, mut last) = (l.c0, 0);
        self.line_offsets(li)
            .into_iter()
            .map(|off| {
                if off < last {
                    from = l.c0;
                }
                last = off;
                (off, self.x_from(l, off, &mut from))
            })
            .collect()
    }
    /// The farthest right a caret goes on left-to-right line `li`: spaces at the end of a line
    /// hang past its right edge, but the caret after them stays at the edge, as in Word (#2146);
    /// text that overflows the line still carries it. Markers and breaks after the spaces hang
    /// with them. `None` on bidirectional lines.
    pub fn caret_limit(&self, li: usize) -> Option<f32> {
        let l = self.lines.get(li)?;
        if !l.vis.is_empty() {
            return None;
        }
        let hangs = |c: &Cluster| matches!(c.kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak);
        let ink = (l.c0..l.c1).rev().find(|&k| self.clusters.get(k).is_some_and(|c| !hangs(c)));
        let end = match ink {
            Some(k) => l.xs.get(k + 1 - l.c0).copied(),
            None => l.xs.first().copied(),
        };
        Some(end.unwrap_or(l.left).max(l.right))
    }
    /// The line holding offset `off` (a position at a wrap point belongs to the next line).
    pub fn line_of(&self, off: usize) -> usize {
        for (i, l) in self.lines.iter().enumerate() {
            let next_start = self.lines.get(i + 1).map(|n| n.start);
            match next_start {
                Some(ns) if off < ns => return i,
                Some(_) => {}
                None => return i,
            }
            if matches!(l.end, LineEnd::LineBreak | LineEnd::PageBreak | LineEnd::ColumnBreak) && off < l.stop {
                return i;
            }
        }
        self.lines.len().saturating_sub(1)
    }
    /// Caret x on a bidirectional line: the leading edge of the cluster after `off` (the right
    /// edge of right-to-left text), except where `off` leaves an embedded run (the cluster before
    /// it has the higher level), which keeps the caret at that run's trailing edge, so each
    /// visual boundary of the common mixed cases has its own offset.
    fn x_of_bidi(&self, l: &Line, off: usize, from: &mut usize) -> Option<f32> {
        let k = (*from..l.c1).find(|&k| self.clusters.get(k).is_some_and(|c| off < c.end || off <= c.start));
        *from = k.unwrap_or(l.c1);
        let Some(k) = k else { return Some(l.end_x()) };
        let c = self.clusters.get(k)?;
        let here = l.vis.get(k - l.c0)?;
        if off > c.start || k == l.c0 {
            return Some(here.leading());
        }
        let prev = l.vis.get(k - 1 - l.c0)?;
        Some(if prev.level > here.level { prev.trailing() } else { here.leading() })
    }

    /// Visual extents, left to right, of the text between byte offsets `from..to` on line `li`
    /// (one span unless bidirectional text splits the range).
    pub fn x_spans(&self, li: usize, from: usize, to: usize) -> Vec<(f32, f32)> {
        let Some(l) = self.lines.get(li) else { return Vec::new() };
        if l.vis.is_empty() {
            return match (self.x_of(li, from), self.x_of(li, to)) {
                (Some(a), Some(b)) => vec![(a, b)],
                _ => Vec::new(),
            };
        }
        let ks: Vec<usize> = (l.c0..l.c1).filter(|&k| self.clusters.get(k).is_some_and(|c| c.start < to && c.end > from)).collect();
        match (ks.first(), ks.last()) {
            (Some(&a), Some(&b)) => l.spans(a, b + 1),
            _ => Vec::new(),
        }
    }

    /// Whether the caret may stand at `off` and text be cut there: not between the drawn pieces of
    /// one grapheme ([`joined_cluster_starts`]).
    fn is_edit_boundary(&self, off: usize) -> bool {
        self.joined_cluster_starts.binary_search(&off).is_err()
    }

    /// The width of the grapheme cluster `k` starts: its own and, where the grapheme is drawn in
    /// several pieces, theirs. A later piece answers with its own width.
    fn whole_advance(&self, k: usize) -> f32 {
        let Some(c) = self.clusters.get(k) else { return 0.0 };
        if self.joined_cluster_starts.is_empty() || !self.is_edit_boundary(c.start) {
            return c.adv;
        }
        let rest = self.clusters.get(k + 1..).unwrap_or_default();
        c.adv + rest.iter().take_while(|n| !self.is_edit_boundary(n.start)).map(|n| n.adv).sum::<f32>()
    }

    /// Caret offsets a click or arrow key can reach on line `li`: each grapheme's start and the line
    /// end, except after a line-ending break or past a wrapped line's trailing space.
    pub fn line_offsets(&self, li: usize) -> Vec<usize> {
        let Some(l) = self.lines.get(li) else { return Vec::new() };
        let mut v: Vec<usize> =
            (l.c0..l.c1).filter_map(|k| self.clusters.get(k).filter(|c| self.is_edit_boundary(c.start)).map(|c| c.start)).collect();
        let last_break =
            l.c1 > l.c0 && self.clusters.get(l.c1 - 1).is_some_and(|c| matches!(c.kind, ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak));
        let wrapped = l.c1 > l.c0 && l.end == LineEnd::Wrap && self.lines.get(li + 1).is_some();
        if !last_break && !wrapped || l.c1 == l.c0 {
            v.push(l.stop);
        }
        v
    }

    /// Byte offset closest to x on line `li`.
    pub fn off_at_x(&self, li: usize, x: f32) -> usize {
        let Some(l) = self.lines.get(li) else { return self.text_len };
        if !l.vis.is_empty() {
            let mut best = (l.start, f32::MAX);
            for (off, cx) in self.line_carets(li) {
                let d = cx.map_or(f32::MAX, |cx| (cx - x).abs());
                if d < best.1 {
                    best = (off, d);
                }
            }
            return best.0;
        }
        let mut best = l.start;
        let mut bestd = f32::MAX;
        for k in l.c0..=l.c1 {
            let Some(cx) = l.xs.get(k - l.c0) else { break };
            let off = if k < l.c1 { self.clusters.get(k).map(|c| c.start).unwrap_or(l.stop) } else { l.stop };
            if !self.is_edit_boundary(off) {
                continue;
            }
            // Don't place the caret after a line-ending break or wrap-trailing space on a wrapped line.
            if k == l.c1 && k > l.c0 {
                let lastc = self.clusters.get(k - 1);
                if lastc.is_some_and(|c| matches!(c.kind, ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak)) {
                    continue;
                }
                if l.end == LineEnd::Wrap && self.lines.get(li + 1).is_some() {
                    continue;
                }
            }
            let d = (cx - x).abs();
            if d < bestd {
                bestd = d;
                best = off;
            }
        }
        best
    }
    /// Line ascent/descent of the paragraph mark (for empty paragraphs and caret height).
    pub fn caret_metrics(&self, li: usize) -> (f32, f32) {
        let Some(l) = self.lines.get(li) else { return (10.0, 3.0) };
        (l.caret.0.min(l.baseline - l.top), l.caret.1.min(l.top + l.height - l.baseline))
    }
}

/// One run's proofing: its bytes in the paragraph, its language (`w:lang`, resolved through the
/// styles: the document default, paragraph and character styles, direct formatting) and whether
/// it is left unchecked ("Do not check spelling or grammar", hidden text, hyperlinks).
#[derive(Clone, Debug, PartialEq)]
pub struct ProofRun {
    pub range: std::ops::Range<usize>,
    pub lang: doc4me_proof::ProofLang,
    pub skip: bool,
}

impl ProofRun {
    fn of(range: std::ops::Range<usize>, rc: &ResolvedChar) -> ProofRun {
        ProofRun { range, lang: doc4me_proof::ProofLang::from_tag(rc.lang.as_deref()), skip: rc.no_proof || rc.hidden || rc.link.is_some() }
    }
}

/// The proofing runs of a paragraph, in order. `table` is the cell's table-style character
/// formatting ([`CellText::chr`]) for a paragraph in a table, as layout resolves it.
pub fn proof_runs(doc: &Document, p: &Paragraph, table: Option<&CharProps>) -> Vec<ProofRun> {
    let style = p.props.style.as_deref();
    p.run_ranges().map(|(r, c)| ProofRun::of(r, &doc.styles.resolve_char_in(style, table, c))).collect()
}

/// The language of the run holding byte `off` (English past the last run).
fn lang_at(runs: &[ProofRun], off: usize) -> doc4me_proof::ProofLang {
    let k = runs.partition_point(|r| r.range.end <= off);
    runs.get(k).filter(|r| r.range.start <= off).map(|r| r.lang).unwrap_or_default()
}

/// Spelling and grammar issues in a paragraph, in order: each word in its run's language
/// ([`doc4me_proof::check_text_with`]: what spelling skips, and grammar only with `grammar`),
/// and none touching a run left unchecked. The first word of a `list_item` may start with a small
/// letter.
pub fn paragraph_issues(
    p: &Paragraph,
    runs: &[ProofRun],
    spelling: &doc4me_proof::Options,
    grammar: bool,
    list_item: bool,
) -> Vec<doc4me_proof::Issue> {
    if p.text.trim().is_empty() || p.text.len() > 100_000 {
        return Vec::new();
    }
    let text = proof_text(p);
    let spans: Vec<(std::ops::Range<usize>, doc4me_proof::ProofLang)> = runs.iter().map(|r| (r.range.clone(), r.lang)).collect();
    let skip = |a: usize, b: usize| runs.iter().any(|r| r.skip && r.range.start < b && a < r.range.end);
    let mut issues = doc4me_proof::check_text_with(&text, &spans, spelling, grammar);
    let first = text.char_indices().find(|(_, c)| c.is_alphabetic()).map_or(0, |(i, _)| i);
    let at_first = |i: &doc4me_proof::Issue| i.kind == doc4me_proof::IssueKind::Grammar && i.start == first;
    if list_item && spelling.grammar.capitalization && issues.iter().any(at_first) {
        // Keep what is still found there without the rule for capitals.
        let mut opts = *spelling;
        opts.grammar.capitalization = false;
        let kept = doc4me_proof::check_text_with(&text, &spans, &opts, grammar);
        issues.retain(|i| !at_first(i) || kept.contains(i));
    }
    issues.into_iter().filter(|i| !skip(i.start, i.end)).collect()
}

/// Spelling and grammar issues in a paragraph as squiggles: (start, end, is grammar).
fn proof_issues(
    p: &Paragraph,
    runs: &[ProofRun],
    opts: &crate::ProofOptions,
    typing: Option<(usize, usize)>,
    list_item: bool,
) -> Vec<(usize, usize, bool)> {
    paragraph_issues(p, runs, &opts.spelling, opts.grammar, list_item)
        .into_iter()
        .map(|i| (i.start, i.end, i.kind == doc4me_proof::IssueKind::Grammar))
        .filter(|&(a, b, grammar)| grammar || !typing.is_some_and(|(s, e)| a < e && s < b))
        .collect()
}

/// Text for proofing with the same byte offsets: inline objects and tracked deletions become
/// U+0001 bytes (neither words nor spaces).
pub fn proof_text(p: &doc4me_doc::Paragraph) -> String {
    let mut out = String::with_capacity(p.text.len());
    // ASCII is byte-aligned: proofing offsets and run lengths already use UTF-8 bytes. Avoid
    // decoding each scalar when the common case can walk text and runs with one byte iterator.
    if p.text.is_ascii() {
        let mut runs = p.runs.iter();
        let mut run = runs.next();
        let mut end = run.map_or(0, |r| r.len);
        for (i, b) in p.text.bytes().enumerate() {
            while run.is_some() && i >= end {
                run = runs.next();
                end = end.saturating_add(run.map_or(0, |r| r.len));
            }
            if run.map_or(p.mark.del.is_some(), |r| r.props.del.is_some()) {
                out.push('\u{1}');
            } else {
                out.push(char::from(b));
            }
        }
        return out;
    }
    // The run holding each character ([`Paragraph::props_of_char`]), found by walking the runs
    // along with the text rather than from the first run for every character.
    let mut runs = p.runs.iter();
    let mut run = runs.next();
    let mut end = run.map_or(0, |r| r.len);
    for (i, c) in p.text.char_indices() {
        while run.is_some() && i >= end {
            run = runs.next();
            end = end.saturating_add(run.map_or(0, |r| r.len));
        }
        let props = run.map_or(&p.mark, |r| &r.props);
        let deleted = c == doc4me_doc::para::OBJ || props.del.is_some();
        if deleted {
            for _ in 0..c.len_utf8() {
                out.push('\u{1}');
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod space_shrink_tests {
    use super::space_shrink_room;

    /// The shrink each space may take, as a share of its width.
    fn share(space: f32) -> f32 {
        space_shrink_room(space * 16.0, 16) / (space * 16.0)
    }

    #[test]
    fn spaces_shrink_up_to_the_measured_limits() {
        // A quarter of their width (zenodo-039 takes in words needing up to 24.6%), whatever the
        // size; nothing to give with no spaces.
        assert!((share(2.75) - 0.25).abs() < 1e-4);
        assert!((share(2.0) - 0.25).abs() < 1e-4);
        assert_eq!(space_shrink_room(0.0, 0), 0.0);
        assert_eq!(space_shrink_room(10.0, 0), 0.0);
    }

    #[test]
    fn a_word_sticking_out_too_far_is_not_taken_in() {
        use super::word_overhang_fits;
        // zenodo-157 (11 pt Times New Roman, 2.75 pt spaces): "bastón" (28.72 pt) sticking out
        // 10.69 pt is taken in, "que" (15.88 pt) by 8.22 and "de" (10.38 pt) by 7.96 aren't.
        assert!(word_overhang_fits(10.69, 28.72, 2.75, 14));
        assert!(!word_overhang_fits(8.22, 15.88, 2.75, 14));
        assert!(!word_overhang_fits(7.96, 10.38, 2.75, 14));
    }
}

#[cfg(test)]
mod east_asian_hint_tests {
    use super::{east_asian, east_asian_when_hinted};

    /// A run hinted as East Asian sets only the characters both kinds of font hold in its East
    /// Asian font: zenodo-108's hinted "the ±0.0000" has the ± in 宋体, the letters and digits in
    /// Times New Roman, in Word's PDF.
    #[test]
    fn the_east_asian_hint_covers_shared_symbols_not_latin_letters() {
        for c in ['±', '×', '°', '§', '“', '’', '—', '…', '→', '∑', 'α', 'Ж'] {
            assert!(east_asian_when_hinted(c) && !east_asian(c), "{c}");
        }
        for c in ['a', 'Z', '0', ' ', ',', '.', '(', '-', 'é'] {
            assert!(!east_asian_when_hinted(c), "{c}");
        }
    }
}
