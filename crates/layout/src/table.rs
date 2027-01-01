//! Table layout: column widths, cell boxes, row heights, merged cells, borders and shading,
//! table-style conditional formatting. Rows are laid out as free-standing boxes; pagination
//! moves whole rows or splits them between lines (`split_row`).

use doc4me_doc::numbering::Counters;
use doc4me_doc::props::{Align, Border, Borders, CharProps, HeightRule, Rgb, TextDirection, VAlign, VMerge};
use doc4me_doc::styles::{Region, TableStyleParts, TableStyleProps, region_of};
use doc4me_doc::{Block, Blocks, Paragraph, StoryRef, Table};
use doc4me_geom::Rect;

use crate::para::{CellText, ClKind, LineEnd, ParaLayout};
use crate::{BoxLayout, Ctx, Placed, layout_box};

#[derive(Clone, Default)]
pub struct RowLayout {
    pub height: f32,
    /// Items relative to the table's top-left (x) and the row's top (y).
    pub items: Vec<Placed>,
    /// Cells starting in this row (vertically merged or not) whose content is centred or bottom-aligned
    /// in the rows they span (moved again when the table breaks inside the merge).
    pub merged: Vec<MergedSpan>,
    /// Cells (paths) whose text was moved down to the row's largest top margin, and by how much
    /// (a split row's continuation keeps the room it had below its lowest line without it).
    pub lifts: Vec<(Vec<u32>, f32)>,
    /// What a vertical merge running over a page break adds to this row.
    pub merge: MergeEdges,
}

/// Items of a row for vertical merges that cross a page break. Rows are laid out before they meet
/// a page, so these are placed only when the row starts or ends one.
#[derive(Clone, Default)]
pub struct MergeEdges {
    /// When the row is the first on a page: the continuing merge's fill and top border.
    pub top: Vec<Placed>,
    /// When the row is the last on a page: the closing bottom border of a merge running on.
    pub end: Vec<Placed>,
    /// `(x, w)` of each vertical merge in this row that continues onto the following row.
    pub spans: Vec<(f32, f32)>,
    /// `(x, w)` of each vertical merge that ends in this row: it too continues past the first part
    /// of the row when the row is split.
    pub ends: Vec<(f32, f32)>,
}

/// Horizontal rules of a merge's edge moved to `y`.
fn rules_at(items: &[Placed], y: f32) -> Vec<Placed> {
    let mut items = items.to_vec();
    for it in &mut items {
        if let Placed::Rule { y0, y1, .. } = it {
            (*y0, *y1) = (y, y);
        }
    }
    items
}

/// A merge's continuation fills, `by` taller (or shorter, when negative).
fn grown(items: &[Placed], by: f32) -> Vec<Placed> {
    let mut items = items.to_vec();
    for it in &mut items {
        if let Placed::Fill { rect, .. } = it {
            rect.h = (rect.h + by).max(0.0);
        } else if let Some(bottom) = backdrop_rect(it).map(|r| r.bottom() + by) {
            resize_backdrop(it, bottom);
        }
    }
    items
}

/// Most copies drawn of a cell picture tiled at `w` × `h` points. Tiny tiles get fewer: they could
/// fill any number of small cells with that many.
fn max_tiles(w: f32, h: f32) -> usize {
    if w >= 8.0 && h >= 8.0 { 4000 } else { 400 }
}

/// A cell's background picture in `rect` (the cell's area), cut off at its edges: once at its own
/// size where its alignment puts it, tiled from the cell's top left, or stretched over the cell.
fn backdrop(pic: &doc4me_doc::props::CellPicture, rect: Rect, story: StoryRef, path: &[u32]) -> Option<Placed> {
    use doc4me_doc::props::PictureRepeat;
    let [w, h] = pic.size;
    let image = |r: Rect| Placed::Image {
        rect: r,
        media: pic.media.clone(),
        crop: [0.0; 4],
        story,
        path: doc4me_doc::Path(path.to_vec()),
        off: usize::MAX,
        spin: Default::default(),
    };
    let sized = w.is_finite() && h.is_finite() && w > 0.1 && h > 0.1;
    let items = match pic.repeat {
        PictureRepeat::Stretch => vec![image(rect)],
        PictureRepeat::Tile if sized => {
            let (cols, rows) = ((rect.w / w).ceil().max(1.0), (rect.h / h).ceil().max(1.0));
            let tiles = cols * rows;
            // Too many to draw: one stretched over the cell, so it is always covered.
            if !tiles.is_finite() || tiles > max_tiles(w, h) as f32 {
                vec![image(rect)]
            } else {
                let (cols, rows) = (cols as usize, rows as usize);
                (0..rows)
                    .flat_map(|r| (0..cols).map(move |c| (r, c)))
                    .map(|(r, c)| image(Rect::new(rect.x + c as f32 * w, rect.y + r as f32 * h, w, h)))
                    .collect()
            }
        }
        PictureRepeat::None if sized => {
            let at = |a: f32| if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 };
            vec![image(Rect::new(rect.x + (rect.w - w) * at(pic.align[0]), rect.y + (rect.h - h) * at(pic.align[1]), w, h))]
        }
        _ => return None,
    };
    Some(Placed::Clip { rect, spin: Default::default(), items })
}

/// The area of a cell's background picture, if `it` is one: it is split and resized with the
/// cell's shading rather than moved like a picture in the text.
fn backdrop_rect(it: &Placed) -> Option<Rect> {
    match it {
        Placed::Clip { rect, items, .. } if matches!(items.first(), Some(Placed::Image { off: usize::MAX, .. })) => Some(*rect),
        _ => None,
    }
}

pub(crate) fn is_backdrop(it: &Placed) -> bool {
    backdrop_rect(it).is_some()
}

/// A cell's background picture made to end at `bottom`: a stretched one fits the new area, a
/// tiled one gets more rows of tiles or fewer.
pub(crate) fn resize_backdrop(it: &mut Placed, bottom: f32) {
    let Placed::Clip { rect, items, .. } = it else { return };
    let old = *rect;
    rect.h = (bottom - rect.y).max(0.0);
    let area = *rect;
    if let [Placed::Image { rect: image, .. }] = items.as_mut_slice() {
        if *image == old {
            *image = area;
        }
        return;
    }
    let tile = |it: &Placed| if let Placed::Image { rect, .. } = it { *rect } else { Rect::default() };
    items.retain(|it| tile(it).y < area.bottom());
    // The last row of tiles again, further down, while the area goes on.
    let Some(last) = items.last().map(tile).filter(|r| r.h > 0.1) else { return };
    let row: Vec<Placed> = items.iter().filter(|it| tile(it).y == last.y).cloned().collect();
    let mut down = last.h;
    let most = max_tiles(last.w, last.h);
    while last.y + down < area.bottom() && items.len() + row.len() <= most {
        items.extend(row.iter().cloned().map(|mut it| {
            it.translate(0.0, down);
            it
        }));
        down += last.h;
    }
}

/// A vertically merged cell's aligned content within its first row's items.
#[derive(Clone, Debug)]
pub struct MergedSpan {
    /// The cell's content items in [`RowLayout::items`].
    pub items: std::ops::Range<usize>,
    /// How many rows after this one the merge continues into.
    pub rows: usize,
    /// The content's height (margins included).
    pub content: f32,
    pub valign: VAlign,
    /// How far the content was moved down within the whole merge.
    pub dy: f32,
    pub turned: Option<Box<TurnedMerge>>,
}

/// Formatting and geometry needed to wrap turned text to the part of its merge on the page.
#[derive(Clone, Debug)]
pub struct TurnedMerge {
    ci: usize,
    turn: TextDirection,
    valign: VAlign,
    bounds: Rect,
    left: f32,
    wide: f32,
    top: f32,
    insets: f32,
    text: CellText,
    snap: (Counters, u32),
}

impl TurnedMerge {
    pub fn layout_cut(&self, ctx: &mut Ctx, table: &Table, block: usize, row: usize, visible: f32) -> Option<Placed> {
        if visible <= 0.0 || !visible.is_finite() || visible + 0.01 >= self.bounds.h {
            return None;
        }
        let cell = table.rows.get(row)?.cells.get(self.ci)?;
        let path = [block as u32, row as u32, self.ci as u32];
        let len = (visible - self.insets).clamp(4.0, TURNED_LIMIT);
        let now = (std::mem::replace(&mut ctx.counters, self.snap.0.clone()), std::mem::replace(&mut ctx.eq_count, self.snap.1));
        let mut layout = layout_box(ctx, StoryRef::Body, &cell.blocks, &path, len, Some(&self.text), 1, None);
        (ctx.counters, ctx.eq_count) = now;
        turn_items(&mut layout.items, self.turn, self.left, self.top, self.wide, len, self.valign, layout.height.max(layout.floats_bottom));
        let rect = Rect::new(self.bounds.x, self.bounds.y, self.bounds.w, visible);
        Some(Placed::Clip { rect, spin: Default::default(), items: layout.items })
    }
}

#[allow(clippy::too_many_arguments)]
fn turn_items(items: &mut [Placed], turn: TextDirection, left: f32, top: f32, width: f32, len: f32, valign: VAlign, across: f32) {
    let off = match valign {
        VAlign::Top => 0.0,
        VAlign::Center | VAlign::Justify => ((width - across) / 2.0).max(0.0),
        VAlign::Bottom => (width - across).max(0.0),
    };
    let (x, y) = match turn {
        TextDirection::Up => (left + off, top + len),
        _ => (left + width - off, top),
    };
    for item in items {
        item.turn(turn, x, y);
    }
}

impl MergedSpan {
    /// The height the content is aligned within now (its whole merge, unless realigned).
    pub fn room(&self) -> f32 {
        match self.valign {
            VAlign::Top => self.content,
            VAlign::Center | VAlign::Justify => self.content + 2.0 * self.dy,
            VAlign::Bottom => self.content + self.dy,
        }
    }
}

impl RowLayout {
    /// This row with each merged cell's content aligned within `visible` points of its merge
    /// (the part on this page, when the table breaks before the merge ends; Word aligns a merged
    /// cell's text within the part of it on the page: zenodo-003's author table).
    pub fn with_merges_cut(&self, visible: impl Fn(&MergedSpan) -> f32) -> Option<RowLayout> {
        let mut out: Option<RowLayout> = None;
        for (i, m) in self.merged.iter().enumerate() {
            if m.turned.is_some() {
                continue;
            }
            let room = visible(m);
            let dy = match m.valign {
                VAlign::Top => continue,
                VAlign::Center | VAlign::Justify => ((room - m.content) / 2.0).max(0.0),
                VAlign::Bottom => (room - m.content).max(0.0),
            };
            let shift = dy - m.dy;
            if shift.abs() < 0.01 || !shift.is_finite() {
                continue;
            }
            let row = out.get_or_insert_with(|| self.clone());
            // (Kept, so the row can be aligned again for another part of it.)
            if let Some(m) = row.merged.get_mut(i) {
                m.dy = dy;
            }
            if let Some(items) = row.items.get_mut(m.items.clone()) {
                for it in items {
                    it.translate(0.0, shift);
                }
            }
        }
        out
    }
}

pub struct TableLayout {
    /// Table x offset within the column.
    pub x: f32,
    pub width: f32,
    /// Height for fitting a positioned table: natural cell height or the specified row minimum,
    /// before the extra cell insets added to minimum-height rows. Painted rows keep their full
    /// height, including those insets, so a page-sized background can bleed across the edge.
    pub float_fit_height: f32,
    pub rows: Vec<RowLayout>,
}

const DEFAULT_MARGINS: [f32; 4] = [0.0, 5.4, 0.0, 5.4];

/// The longest line turned text gets when its row height isn't exact (a Letter page's body
/// height): longer text wraps.
const TURNED_MAX: f32 = 648.0;
/// The longest line turned text ever gets (Word's largest page, 22 inches).
const TURNED_LIMIT: f32 = 1584.0;

/// A cell whose text is turned, between the two passes of [`layout_table`].
struct Turned {
    turn: TextDirection,
    /// Line length it was laid out with, and how far its lines reach across the cell.
    len: f32,
    across: f32,
    /// List counters and equation count before the cell, to lay it out again the same way.
    snap: (Counters, u32),
    /// Its formatting region (header row, total row, first column, last column, row band, column
    /// band) and cell index in the row.
    region: Region,
    ci: usize,
    /// Top margin plus top border band.
    top: f32,
}

/// The minimum height of all the rows a vertically merged cell starting at row `ri`, grid column
/// `g`, spans, when it spans more than one and each has a minimum (`w:hRule="atLeast"`).
fn merged_min_height(t: &Table, ri: usize, g: usize) -> Option<f32> {
    let starts = t.cell_at_grid(ri, g).and_then(|ci| t.rows.get(ri)?.cells.get(ci)).is_some_and(|c| c.props.vmerge == VMerge::Restart);
    if !starts {
        return None;
    }
    let min = |r: &doc4me_doc::table::Row| r.props.height.filter(|h| h.is_finite() && *h > 0.0 && r.props.height_rule == HeightRule::AtLeast);
    let mut total = min(t.rows.get(ri)?)?;
    let mut k = ri + 1;
    while let Some(r) = t.rows.get(k)
        && t.cell_at_grid(k, g).is_some_and(|ci| t.grid_col(k, ci) == g && r.cells.get(ci).is_some_and(|c| c.props.vmerge == VMerge::Continue))
    {
        total += min(r)?;
        k += 1;
    }
    (k > ri + 1).then_some(total)
}

/// How long the lines laid out in `items` are without the room they didn't use: the length
/// turned text needs so that nothing wraps.
fn natural_length(items: &[Placed]) -> f32 {
    let mut len = 0.0f32;
    for it in items {
        let Placed::Lines { para, l0, l1, x, .. } = it else { continue };
        let indents = para.rp.indent_left.max(0.0) + para.rp.indent_right.max(0.0) + para.rp.indent_first.max(0.0);
        for l in para.lines.get(*l0..*l1).unwrap_or(&[]) {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for v in &l.vis {
                lo = lo.min(v.x);
                hi = hi.max(v.x + v.w);
            }
            if l.vis.is_empty()
                && let (Some(a), Some(b)) = (l.xs.first(), l.xs.last())
            {
                (lo, hi) = (*a, *b);
            }
            let hy = l.hyphen.map_or(0.0, |h| h.2);
            if hi >= lo {
                len = len.max(x.max(0.0) + hi - lo + hy + indents);
            }
        }
    }
    // A little slack, so laying the text out again at this length doesn't wrap it.
    len + 0.5
}

/// The table's style with its based-on chain merged.
fn table_style(ctx: &Ctx, t: &Table) -> Option<TableStyleProps> {
    ctx.doc.styles.table_style(t.props.style.as_deref()?)
}

/// The table's default cell margins: its own, else its style's, else Word's.
fn default_margins(t: &Table, style: Option<&TableStyleProps>) -> [f32; 4] {
    t.props.cell_margins.or(style.and_then(|s| s.parts.cell_margins)).unwrap_or(DEFAULT_MARGINS)
}

/// The margins (top, left, bottom, right; points) of cell `cell` of row `row`: its own, else the
/// table's defaults. Every cell in a row is laid out with the row's largest top and bottom ones.
pub fn cell_margins(doc: &doc4me_doc::Document, t: &Table, row: usize, cell: usize) -> [f32; 4] {
    let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
    let defaults = default_margins(t, style.as_ref());
    t.rows.get(row).and_then(|r| r.cells.get(cell)).map_or(defaults, |c| c.props.resolved_margins(defaults))
}

/// The vertical alignment of cell `cell` of row `row`: its own, else the one its table style gives
/// the parts of the table it is in, else the top.
pub fn cell_valign(doc: &doc4me_doc::Document, t: &Table, row: usize, cell: usize) -> VAlign {
    let Some(c) = t.rows.get(row).and_then(|r| r.cells.get(cell)) else { return VAlign::Top };
    c.props.valign.unwrap_or_else(|| {
        let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
        let span = (c.props.span as usize).max(1);
        let region = region_of(t, style.as_ref(), row, t.grid_col(row, cell), span, t.cols());
        style.and_then(|s| s.v_align(region)).unwrap_or_default()
    })
}

/// The most paragraphs [`measure_table_columns`] lays out: a huge table is measured by its first
/// rows only, so AutoFit stays quick.
const MEASURE_BUDGET: usize = 4000;
/// The line length paragraphs are measured at: wide enough that nothing real wraps.
pub(crate) const MEASURE_WIDE: f32 = 15_840.0;
/// What an empty cell's text needs (about a paragraph mark), points.
const EMPTY_TEXT: f32 = 12.0;

/// An empty paragraph with no list number: it needs no room of its own, whatever its indents.
fn empty_unnumbered(p: &Paragraph, doc: &doc4me_doc::Document) -> bool {
    p.text.is_empty() && p.props.numbering.or_else(|| doc.styles.resolve_para(&p.props).numbering).is_none_or(|n| n.num == 0)
}

/// What one paragraph needs: the longest run of text without a break opportunity (`min`) and
/// its longest line when nothing wraps (`max`), indents included.
fn measure_para(p: &doc4me_doc::Paragraph, env: &crate::para::ParaEnv) -> (f32, f32) {
    use crate::para::ClKind;
    if empty_unnumbered(p, env.doc) {
        return (0.0, 0.0);
    }
    let pl = crate::para::layout_para(p, env);
    let rp = &pl.rp;
    let indents = rp.indent_left.max(0.0) + rp.indent_right.max(0.0) + rp.indent_first.max(0.0);
    let (mut word, mut min) = (0.0f32, 0.0f32);
    for c in &pl.clusters {
        match c.kind {
            ClKind::Text | ClKind::Object(_) => word += c.adv.max(0.0),
            ClKind::Marker => {}
            _ => {
                min = min.max(word);
                word = 0.0;
            }
        }
        if c.break_after {
            min = min.max(word);
            word = 0.0;
        }
    }
    min = min.max(word);
    let mut max = 0.0f32;
    for l in &pl.lines {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for k in l.c0..l.c1 {
            let (Some(c), Some(a), Some(b)) = (pl.clusters.get(k), l.cl_left(k), l.cl_right(k)) else { continue };
            lo = lo.min(a.min(b));
            if !matches!(c.kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak) {
                hi = hi.max(a.max(b));
            }
        }
        if hi > lo {
            max = max.max(hi - lo + l.hyphen.map_or(0.0, |h| h.2));
        }
    }
    let min = if min.is_finite() { min } else { 0.0 };
    let max = if max.is_finite() { max.max(min) } else { min };
    (min + indents, max + indents)
}

/// What each grid column of `t` needs for AutoFit to Contents, as (narrowest, widest) in points
/// with cell margins included: the narrowest fits each cell's longest word (text that can't
/// wrap), the widest fits every paragraph on one line. A cell spanning several columns spreads
/// what its columns lack over them. Paragraphs are laid out with the table style's formatting;
/// after [`MEASURE_BUDGET`] paragraphs the remaining rows are skipped.
pub fn measure_table_columns(doc: &doc4me_doc::Document, t: &Table) -> Vec<(f32, f32)> {
    use doc4me_doc::Block;
    let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
    let margins_def = default_margins(t, style.as_ref());
    let ncols = t.cols().clamp(1, doc4me_doc::table::MAX_COLS);
    let fields = crate::FieldCtx::default();
    let mut cols = vec![(0.0f32, 0.0f32); ncols];
    // Cells spanning several columns: (first column, span, min, max), applied after the others.
    let mut spanned: Vec<(usize, usize, f32, f32)> = Vec::new();
    let mut budget = MEASURE_BUDGET;
    'rows: for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.props.grid_before.min(doc4me_doc::table::MAX_COLS as u32) as usize;
        for cell in &row.cells {
            let span = cell.span();
            let margins = cell.props.resolved_margins(margins_def);
            let side = margins[1].max(0.0) + margins[3].max(0.0);
            let text = style.as_ref().map(|st| region_text(st, region_of(t, style.as_ref(), ri, g, span, ncols)));
            let env = crate::para::ParaEnv {
                joined: false,
                doc,
                width: MEASURE_WIDE,
                label: None,
                fields: &fields,
                show_hidden: false,
                field_codes: false,
                form_shading: false,
                hide_deleted: crate::HideDeleted::default(),
                table: text.as_ref(),
                proofing: None,
                typing_word: None,
                // Measurement uses a fixed environment (like show_hidden/proofing above).
                numeral: crate::NumeralMode::default(),
                exclusions: &[],
                eq_number: 0,
                read_line_spacing: None,
                grid: crate::para::Grid::default(),
                fit_objects: false,
                fitted: &[],
            };
            let (mut min, mut max) = (EMPTY_TEXT, EMPTY_TEXT);
            if cell.props.vmerge != VMerge::Continue && !cell.props.text_direction.is_turned() {
                for b in &cell.blocks {
                    match &**b {
                        Block::Para(p) => {
                            if budget == 0 {
                                break 'rows;
                            }
                            budget -= 1;
                            let (a, b) = measure_para(p, &env);
                            min = min.max(a);
                            max = max.max(b);
                        }
                        // A nested table keeps its own column widths.
                        Block::Table(inner) => {
                            let w = nested_grid_width(inner).min(1584.0);
                            min = min.max(w);
                            max = max.max(w);
                        }
                    }
                }
            }
            // A cell that doesn't wrap its text (`w:noWrap`) needs its lines whole.
            let min = if cell.props.no_wrap { max } else { min };
            let (min, max) = ((min + side).min(1584.0), (max + side).min(1584.0));
            if span == 1 {
                if let Some(c) = cols.get_mut(g) {
                    c.0 = c.0.max(min);
                    c.1 = c.1.max(max);
                }
            } else {
                spanned.push((g, span, min, max));
            }
            g += span;
        }
        spanned.extend(row_gaps(row, g).map(|(g, span, w)| (g, span, w, w)));
    }
    for (g, span, min, max) in spanned {
        let Some(cs) = cols.get_mut(g..(g + span).min(ncols)) else { continue };
        if cs.is_empty() {
            continue;
        }
        let n = cs.len() as f32;
        let (have_min, have_max) = cs.iter().fold((0.0, 0.0), |(a, b), c| (a + c.0, b + c.1));
        for c in cs.iter_mut() {
            c.0 += ((min - have_min) / n).max(0.0);
            c.1 += ((max - have_max) / n).max(0.0);
            c.1 = c.1.max(c.0);
        }
    }
    // A column no cell starts in still needs room for its margins.
    let floor = margins_def[1].max(0.0) + margins_def[3].max(0.0) + EMPTY_TEXT;
    cols.iter_mut().for_each(|c| {
        c.0 = c.0.max(floor);
        c.1 = c.1.max(c.0);
    });
    cols
}

/// Column widths for AutoFit to Contents, the way Word shares the room: every column gets its
/// widest content when that all fits in `avail`; otherwise each gets its narrowest plus a share
/// of the remaining room in proportion to how much wider its content would like to be. When
/// even the narrowest widths don't fit, the columns keep them (the table runs past the margin,
/// as in Word).
pub fn autofit_widths(cols: &[(f32, f32)], avail: f32) -> Vec<f32> {
    let clean = |v: f32| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 };
    let cols: Vec<(f32, f32)> = cols.iter().map(|&(a, b)| (clean(a), clean(b).max(clean(a)))).collect();
    let avail = clean(avail);
    let (sum_min, sum_max) = cols.iter().fold((0.0f32, 0.0f32), |(a, b), c| (a + c.0, b + c.1));
    if sum_max <= avail {
        return cols.iter().map(|c| c.1).collect();
    }
    if sum_min >= avail || sum_max <= sum_min {
        return cols.iter().map(|c| c.0).collect();
    }
    let k = (avail - sum_min) / (sum_max - sum_min);
    cols.iter().map(|c| c.0 + (c.1 - c.0) * k).collect()
}

/// The table's borders: its style's, overlaid by its own side by side.
fn table_borders(t: &Table, style: Option<&TableStyleProps>) -> Borders {
    let mut b = style.and_then(|s| s.parts.borders).unwrap_or_default();
    if let Some(own) = t.props.borders {
        b.overlay(&own);
    }
    b
}

/// How far left of its offset (`w:tblpX`) a floating table placed by one has its edge. Before
/// Word 2013 layout the first cell's text is at the offset, moved by the table's indent; from it
/// the edge is, moved in by half its left border, the indent ignored. A right-to-left table
/// (`w:bidiVisual`) has its left edge at the offset before Word 2013 layout: Word moves it by
/// neither a cell margin nor the indent nor a border. From it Word moves it by the `w:left`
/// borders of its first row's first and last cells (the first cell's is drawn on the table's
/// right): out by half the last cell's, and in by 0.72 pt when the first cell has none.
pub(crate) fn float_offset_shift(ctx: &Ctx, t: &Table) -> f32 {
    let style = table_style(ctx, t);
    if t.props.bidi_visual {
        if ctx.doc.settings.compat_mode < 15 {
            return 0.0;
        }
        let borders = table_borders(t, style.as_ref());
        let last = t.rows.first().map_or(0, |r| r.cells.len().saturating_sub(1));
        let start = if first_row_left_border(t, &borders, 0) > 0.0 { 0.0 } else { RTL_FLOAT_BARE_START };
        return first_row_left_border(t, &borders, last) / 2.0 - start;
    }
    if ctx.doc.settings.compat_mode < 15 {
        first_cell_left_margin_in(t, default_margins(t, style.as_ref())) - ctx.doc.table_indent(t)
    } else {
        -first_row_left_border(t, &table_borders(t, style.as_ref()), 0) / 2.0
    }
}

/// How far in Word (from mode 15) moves a floating right-to-left table whose first cell has no
/// `w:left` border, in points.
const RTL_FLOAT_BARE_START: f32 = 0.72;

/// The width of the `w:left` border of cell `cell` in a table's first row: the cell's own border,
/// else its row's (`w:tblPrEx`), else the table's (`borders`, with its style's): its left border
/// for the first cell and its inside vertical one for the others.
fn first_row_left_border(t: &Table, borders: &Borders, cell: usize) -> f32 {
    let row = t.rows.first();
    let side = |b: Borders| if cell == 0 { b.left } else { b.inside_v };
    let own = row.and_then(|r| r.cells.get(cell)).and_then(|c| c.props.borders.and_then(|b| b.left));
    own.or(row.map(row_borders).and_then(side)).or(side(*borders)).filter(Border::is_visible).map_or(0.0, |b| b.width.clamp(0.0, 12.0))
}

/// The margins table `t` gives cells without their own.
pub(crate) fn table_margins(doc: &doc4me_doc::Document, t: &Table) -> [f32; 4] {
    default_margins(t, t.props.style.as_deref().and_then(|id| doc.styles.table_style(id)).as_ref())
}

/// The right margin of the first row's last cell (the table's default without a row).
fn last_cell_right_margin_in(t: &Table, def: [f32; 4]) -> f32 {
    t.rows.first().and_then(|r| r.cells.last()).map_or(def, |c| c.props.resolved_margins(def))[3]
}

/// How far an older-mode document (compatibility mode below 15) moves a table in the text out
/// past its indent. With an explicit indent (`w:tblInd`, even 0) Word lines the first cell's text
/// up with the text around the table, so the distance is the first cell's own left margin
/// (`w:tcMar`, else the table's default). Without one Word doesn't move the table out at all: its
/// edge stays on the margin and the text is in by the cell's margin. The indent can also come
/// from the table's style, where Word's own Normal Table has one of 0 that a file's styles need not
/// repeat, so a table with a style moves out too.
fn legacy_outdent(t: &Table, style: Option<&TableStyleProps>, def: [f32; 4]) -> f32 {
    if t.props.indent.is_some() || style.is_some() { first_cell_left_margin_in(t, def) } else { 0.0 }
}

fn first_cell_left_margin_in(t: &Table, def: [f32; 4]) -> f32 {
    t.rows.first().and_then(|r| r.cells.first()).map_or(def, |c| c.props.resolved_margins(def))[1]
}

/// A cell's borders from the table style's conditional regions `r` it is in, later regions
/// winning: column bands, row bands, first/last column, header/total row, corner cells. Row
/// regions give their left/right edges at the table's sides and `inside_v` between cells; column
/// regions their top/bottom edges at the table's top and bottom and `between` between rows.
fn region_borders(p: &TableStyleParts, (ri, nrows): (usize, usize), (first_g, last_g): (bool, bool), r: Region) -> Borders {
    let row = |b: Option<Borders>| {
        b.map(|b| Borders {
            top: b.top,
            bottom: b.bottom,
            left: if first_g { b.left } else { b.inside_v },
            right: if last_g { b.right } else { b.inside_v },
            between: None,
            inside_v: None,
        })
    };
    let col = |b: Option<Borders>| {
        b.map(|b| Borders {
            top: if ri == 0 { b.top } else { b.between },
            bottom: if ri + 1 >= nrows { b.bottom } else { b.between },
            left: b.left,
            right: b.right,
            between: None,
            inside_v: None,
        })
    };
    let mut out = Borders::default();
    for (on, b) in [
        (r.col_band, col(p.col_band_borders)),
        (r.col_band2, col(p.col_band2.borders)),
        (r.band, row(p.band_borders)),
        (r.band2, row(p.band2.borders)),
        (r.first_col, col(p.first_col_borders)),
        (r.last_col, col(p.last_col_borders)),
        (r.header, row(p.header_borders)),
        (r.total, row(p.total_borders)),
        (true, p.corner(r).and_then(|c| c.borders)),
    ] {
        if on && let Some(b) = b {
            out.overlay(&b);
        }
    }
    out
}

/// The borders a row's table property exceptions (`w:tblPrEx`) give its cells in place of the
/// table's.
fn row_borders(row: &doc4me_doc::Row) -> Borders {
    row.props.exceptions.as_ref().and_then(|e| e.borders).unwrap_or_default()
}

/// The borders cell `ci` of row `ri` draws: its own, else its row's exceptions, else its style
/// regions', else the table's (the outer ones at the table's edge, the inside ones between cells).
fn effective_borders(t: &Table, parts: Option<&TableStyleParts>, tb: Borders, (ri, ci): (usize, usize), region: Region) -> Borders {
    let Some(row) = t.rows.get(ri) else { return Borders::default() };
    let nrows = t.rows.len();
    let edge = |own: Option<Border>, outer: bool, outer_b: Option<Border>, inner_b: Option<Border>| own.or(if outer { outer_b } else { inner_b });
    let cb = row.cells.get(ci).and_then(|c| c.props.borders).unwrap_or_default();
    // The row's own first and last cells, also when it skips the grid columns beyond them.
    let (first_g, last_g) = (ci == 0, ci + 1 == row.cells.len());
    let rb = parts.map(|p| region_borders(p, (ri, nrows), (first_g, last_g), region)).unwrap_or_default();
    let ex = row_borders(row);
    let mut borders = Borders {
        top: edge(cb.top.or(if ri == 0 { ex.top } else { ex.between }).or(rb.top), ri == 0, tb.top, tb.between),
        bottom: edge(cb.bottom.or(if ri + 1 == nrows { ex.bottom } else { ex.between }).or(rb.bottom), ri + 1 == nrows, tb.bottom, tb.between),
        left: edge(
            cb.left.or(if first_g { ex.left } else { ex.inside_v }).or(if first_g { rb.left } else { rb.inside_v }),
            first_g,
            tb.left,
            tb.inside_v,
        ),
        right: edge(
            cb.right.or(if last_g { ex.right } else { ex.inside_v }).or(if last_g { rb.right } else { rb.inside_v }),
            last_g,
            tb.right,
            tb.inside_v,
        ),
        between: None,
        inside_v: None,
    };
    let is_total = t.props.look.total_row && ri + 1 == nrows && nrows > 1;
    if is_total
        && parts.is_none_or(|p| p.total_borders.is_none_or(|b| b.top.is_none()))
        && let Some(b) = parts.and_then(|p| p.total_border_top)
    {
        borders.top = Some(b);
    }
    borders
}

/// The bottom border a cell has of its own or from its style's regions, not from the table.
fn own_or_region_bottom(t: &Table, parts: Option<&TableStyleParts>, (ri, ci): (usize, usize), region: Region) -> Option<Border> {
    let row = t.rows.get(ri)?;
    let own = row.cells.get(ci).and_then(|c| c.props.borders).and_then(|b| b.bottom);
    own.or_else(|| parts.and_then(|p| region_borders(p, (ri, t.rows.len()), (ci == 0, ci + 1 == row.cells.len()), region).bottom))
}

/// The borders a table's cells draw, its style's lines included: what the Borders button looks at
/// to tell whether a line is there. Left and right are the logical start and end.
pub struct CellBorders<'a> {
    table: &'a Table,
    style: Option<TableStyleProps>,
    ncols: usize,
}

impl<'a> CellBorders<'a> {
    pub fn new(doc: &doc4me_doc::Document, table: &'a Table) -> Self {
        CellBorders { table, style: table.props.style.as_deref().and_then(|id| doc.styles.table_style(id)), ncols: table.cols() }
    }

    pub fn of(&self, row: usize, cell: usize) -> Borders {
        let (t, style) = (self.table, self.style.as_ref());
        let span = t.rows.get(row).and_then(|r| r.cells.get(cell)).map_or(1, doc4me_doc::Cell::span);
        let region = region_of(t, style, row, t.grid_col(row, cell), span, self.ncols);
        effective_borders(t, style.map(|s| &s.parts), table_borders(t, style), (row, cell), region)
    }
}

/// The fill the table style gives a cell in `region`: the corner cell's, then the header or total
/// row's, the first or last column's, the bands' and the whole table's.
fn region_fill(p: &TableStyleParts, region: Region) -> Option<Rgb> {
    let row_fill = if region.header {
        p.header_fill
    } else if region.total {
        p.total_fill
    } else {
        None
    };
    let col_fill = if region.first_col {
        p.first_col_fill
    } else if region.last_col {
        p.last_col_fill
    } else {
        None
    };
    p.corner(region)
        .and_then(|c| c.fill)
        .or(row_fill)
        .or(col_fill)
        .or(if region.band { p.band_fill } else { None })
        .or(if region.band2 { p.band2.fill } else { None })
        .or(if region.col_band { p.col_band_fill } else { None })
        .or(if region.col_band2 { p.col_band2.fill } else { None })
        .or(p.fill)
}

/// The fill and text formatting a table's cells are drawn with, its style's included: what a paste
/// checks the colour of its text against. The style and grid width are resolved once.
pub struct CellLook<'a> {
    table: &'a Table,
    style: Option<TableStyleProps>,
    ncols: usize,
}

impl<'a> CellLook<'a> {
    pub fn new(doc: &doc4me_doc::Document, table: &'a Table) -> Self {
        CellLook { table, style: table.props.style.as_deref().and_then(|id| doc.styles.table_style(id)), ncols: table.cols() }
    }

    fn region(&self, ri: usize, ci: usize) -> Option<Region> {
        let span = self.table.rows.get(ri)?.cells.get(ci)?.span();
        Some(region_of(self.table, self.style.as_ref(), ri, self.table.grid_col(ri, ci), span, self.ncols))
    }

    /// The fill drawn behind cell `ci` of row `ri`. A cell that continues a vertical merge shows the
    /// fill of the cell the merge starts at, not its own.
    pub fn fill(&self, ri: usize, ci: usize) -> Option<Rgb> {
        let t = self.table;
        if t.rows.get(ri)?.cells.get(ci)?.props.vmerge != VMerge::Continue {
            return self.own_fill(ri, ci);
        }
        let g = t.grid_col(ri, ci);
        for k in (0..ri).rev() {
            let above = t.cell_at_grid(k, g).filter(|&c| t.grid_col(k, c) == g)?;
            match t.rows.get(k)?.cells.get(above)?.props.vmerge {
                VMerge::Continue => {}
                VMerge::Restart => return self.own_fill(k, above),
                VMerge::None => return None,
            }
        }
        None
    }

    fn own_fill(&self, ri: usize, ci: usize) -> Option<Rgb> {
        let own = self.table.rows.get(ri)?.cells.get(ci)?.props.shading;
        own.or_else(|| region_fill(&self.style.as_ref()?.parts, self.region(ri, ci)?))
    }

    /// The paragraph formatting the table style gives its text.
    pub fn para(&self) -> Option<&doc4me_doc::ParaProps> {
        self.style.as_ref().map(|s| &s.para)
    }

    /// The character formatting the table style gives cell `ci` of row `ri`.
    pub fn chr(&self, ri: usize, ci: usize) -> Option<CharProps> {
        Some(region_text(self.style.as_ref()?, self.region(ri, ci)?).chr)
    }
}

/// Whether `p.text[r]` is only zero-width markers (bookmarks, comment anchors, field and content
/// control boundaries), which show nothing.
pub(crate) fn markers_only(p: &Paragraph, r: std::ops::Range<usize>) -> bool {
    p.text.get(r.clone()).is_some_and(|t| {
        t.char_indices().all(|(i, c)| c == doc4me_doc::para::OBJ && p.object_at(r.start + i).is_some_and(doc4me_doc::para::InlineObject::is_marker))
    })
}

/// Whether everything in `cell` is hidden text: it holds only paragraphs whose runs (but for
/// zero-width markers such as bookmarks) and paragraph mark are hidden, resolved with its table
/// style's character formatting `chr`, and no table.
fn cell_hidden(ctx: &Ctx, cell: &doc4me_doc::table::Cell, chr: Option<&CharProps>) -> bool {
    cell.blocks.iter().all(|b| match &**b {
        Block::Para(p) => {
            let style = p.props.style.as_deref();
            let hidden = |c: &CharProps| ctx.doc.styles.resolve_char_in(style, chr, c).hidden;
            hidden(&p.mark) && p.run_ranges().all(|(r, c)| r.is_empty() || hidden(c) || markers_only(p, r))
        }
        Block::Table(_) => false,
    })
}

/// Whether `p` holds nothing but its paragraph mark: no text, object (but for zero-width markers
/// such as bookmarks) or list number.
fn mark_only(ctx: &mut Ctx, p: &Paragraph) -> bool {
    markers_only(p, 0..p.text.len()) && p.props.numbering.or_else(|| ctx.resolved(p).numbering).filter(|n| n.num != 0).is_none()
}

/// Lay out the blocks of a cell `cw` wide. With the end-of-cell mark ignored (`w:hideMark`), an
/// empty last paragraph (the mark alone) is still laid out below the rest, so the caret can go
/// there, but its height doesn't count towards the row's (ECMA-376 §17.4.21; govuk-066: a 28.25pt
/// row holding a line, a 15pt line and the empty mark is 29pt tall in Word, not 44pt).
#[allow(clippy::too_many_arguments)]
fn layout_cell(
    ctx: &mut Ctx,
    story: StoryRef,
    cell: &doc4me_doc::table::Cell,
    cpath: &[u32],
    cw: f32,
    text: Option<&CellText>,
    depth: usize,
) -> BoxLayout {
    let n = cell.blocks.len();
    // A cell's text isn't snapped to the document grid unless the document asks for it
    // (`w:adjustLineHeightInTable`): Word lays such a document's table rows out at their natural
    // line heights (zenodo-103: a 36-page layout became Word's 29).
    let saved_grid = ctx.grid;
    if !ctx.doc.settings.adjust_line_height_in_table {
        ctx.grid = crate::para::Grid::default();
    }
    let r = layout_cell_in(ctx, story, cell, cpath, cw, text, depth, n);
    ctx.grid = saved_grid;
    r
}

/// Where the last line of the cell's paragraph `last` starts, in its box, when it holds only the
/// paragraph's mark after a line break.
fn mark_line_top(items: &[Placed], cpath: &[u32], last: usize) -> Option<f32> {
    let own = |p: &doc4me_doc::Path| p.0.split_last().is_some_and(|(k, rest)| rest == cpath && *k as usize == last);
    items.iter().rev().find_map(|it| match it {
        Placed::Lines { path, para, l0, l1, y, .. } if own(path) => {
            let line = para.lines.get(l1.checked_sub(1)?).filter(|_| *l1 == para.lines.len())?;
            let broken = l1.checked_sub(2).and_then(|k| para.lines.get(k)).is_some_and(|l| l.end == LineEnd::LineBreak);
            let bare = para.clusters.get(line.c0..line.c1).is_some_and(|c| c.iter().all(|c| c.kind == crate::para::ClKind::Marker));
            (broken && bare).then_some(y + line.top - para.lines.get(*l0)?.top)
        }
        _ => None,
    })
}

/// Floating table `t`, the last block but one of `cell`'s `n`, leaves the cell's end mark its own
/// line: raised above text before it in the cell, or under a mark that shows something (a number,
/// shading or a border).
fn keeps_mark_below(ctx: &mut Ctx, t: &Table, cell: &doc4me_doc::table::Cell, n: usize) -> bool {
    let Some(f) = t.props.float else { return false };
    let raised = n > 2 && f.v_align.is_none() && f.y < -0.01 && !matches!(f.v_rel, doc4me_doc::para::Anchor::Page | doc4me_doc::para::Anchor::Margin);
    let shows = |rp: &doc4me_doc::resolve::ResolvedPara| {
        rp.numbering.is_some_and(|n| n.num != 0) || rp.shading.is_some() || rp.borders.is_some_and(|b| b.any_visible())
    };
    raised || cell.blocks.last().and_then(|b| b.as_para()).is_some_and(|p| shows(&ctx.resolved(p)))
}

fn layout_cell_in(
    ctx: &mut Ctx,
    story: StoryRef,
    cell: &doc4me_doc::table::Cell,
    cpath: &[u32],
    cw: f32,
    text: Option<&CellText>,
    depth: usize,
    n: usize,
) -> BoxLayout {
    // In modern layout the required final mark after a nested table does not grow the cell:
    // govuk-017/018's outer border ends at the last nested row, not one more blank line below.
    // Retain the mark for caret navigation, just as with hideMark; real text still takes space.
    let nested_tail = ctx.doc.settings.compat_mode >= 15
        && n >= 2
        && matches!(cell.blocks.get(n - 2).map(|b| b.as_ref()), Some(doc4me_doc::Block::Table(t)) if !keeps_mark_below(ctx, t, cell, n));
    // Word 2010 keeps the final empty paragraph in a populated cell even with hideMark
    // (govuk-045, Duration row). An otherwise empty cell still ignores its sole mark.
    let hide_mark = cell.props.hide_mark && (n == 1 || ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT);
    let ignored = (hide_mark || nested_tail) && cell.blocks.last().and_then(|b| b.as_para()).is_some_and(|p| mark_only(ctx, p));
    if !ignored || n == 0 {
        let mut b = layout_box(ctx, story, &cell.blocks, cpath, cw, text, depth, None);
        // Nor does a hidden mark's own line after a closing line break count, nor the space after
        // it: "text<w:br/>¶" rows are as tall as their text.
        if cell.props.hide_mark
            && let Some(top) = mark_line_top(&b.items, cpath, n - 1)
        {
            b.height = top;
        }
        return b;
    }
    // As `layout_box` lays out a cell's blocks.
    let frames = crate::frames_apart(ctx, story, true, depth);
    let edges = ctx.cell_edges;
    let counted = (ctx.counters.clone(), ctx.eq_count);
    let mut rest = crate::layout_blocks(ctx, story, &cell.blocks, cpath, 0..n - 1, cw, text, depth, None, frames);
    ctx.cell_edges = edges;
    // A mark whose own space before already takes it below the floating table before it isn't
    // pushed there by the table: it keeps its line.
    if !hide_mark
        && matches!(cell.blocks.get(n - 2).map(|b| b.as_ref()), Some(doc4me_doc::Block::Table(t)) if t.props.float.is_some())
        && let Some(p) = cell.blocks.last().and_then(|b| b.as_para())
        && let before = ctx.resolved_spaced(p).space_before
        && before > 0.0
        && rest.height + before >= rest.floats_bottom
    {
        (ctx.counters, ctx.eq_count) = counted;
        return layout_box(ctx, story, &cell.blocks, cpath, cw, text, depth, None);
    }
    let mark = crate::layout_blocks(ctx, story, &cell.blocks, cpath, n - 1..n, cw, text, depth, None, frames);
    let top = rest.height;
    rest.items.extend(mark.items.into_iter().map(|mut it| {
        it.translate(0.0, top);
        it
    }));
    rest
}

/// The widths the cells ask for when they come to more than the table's own width `tw`: each
/// column's is the widest of the cells it holds alone. `None` when the grid says enough: a column
/// without such a cell, a merged cell that needs more than its columns, or percentages.
fn wider_cells(t: &Table, ncols: usize, tw: f32) -> Option<Vec<f32>> {
    let mut cols = vec![0.0f32; ncols];
    let mut merged = Vec::new();
    for row in &t.rows {
        let mut g = row.first_grid();
        for cell in &row.cells {
            if cell.props.width_pct.is_some() {
                return None;
            }
            let w = cell.props.width.filter(|w| w.is_finite()).unwrap_or(0.0).clamp(0.0, UNBOUNDED);
            if cell.span() == 1 {
                let col = cols.get_mut(g)?;
                *col = col.max(w);
            } else {
                merged.push((g, cell.span(), w));
            }
            g = g.saturating_add(cell.span());
        }
    }
    let fits = |&(g, span, w): &(usize, usize, f32)| cols.get(g..g.saturating_add(span)).is_some_and(|c| w <= c.iter().sum::<f32>() + 0.5);
    (cols.iter().all(|w| *w > 0.0) && cols.iter().sum::<f32>() > tw + 0.5 && merged.iter().all(fits)).then_some(cols)
}

pub fn layout_table(ctx: &mut Ctx, story: StoryRef, t: &Table, path: &[u32], avail: f32, depth: usize) -> TableLayout {
    // Nested in a table cell: its path goes through one.
    let in_cell = path.len() > 1;
    let style = table_style(ctx, t);
    let spacing = cell_spacing(t, style.as_ref());
    let parts = style.as_ref().map(|s| &s.parts);
    // Cell text formatting per region, built once per table (nothing without a table style).
    let mut cell_text: Vec<(Region, CellText)> = Vec::new();
    let no_style = CellText::default();
    let ncols = t.cols().max(1);
    // Column widths.
    let mut grid: Vec<f32> = if t.grid.len() == ncols {
        // A column can be narrower than any text: the slivers Word leaves where cells of different
        // rows don't line up.
        let width = |w: f32| match w {
            w if !w.is_finite() => 72.0,
            w if w <= 0.0 => 4.0,
            w => w,
        };
        t.grid.iter().map(|w| width(*w)).collect()
    } else {
        vec![avail / ncols as f32; ncols]
    };
    // A fixed-layout table whose first row gives every column its own width (one cell per grid
    // column, each with a width in points) takes those widths where they disagree with the file's
    // grid, as Word does (zenodo-115: grid 298.8/154.8 pt, cells 230.4/230.4 pt; Word draws two
    // equal columns).
    if t.props.fixed
        && let Some(first) = t.rows.first()
        && first.cells.len() == ncols
        && first.cells.iter().all(|c| c.props.span <= 1 && c.props.width_pct.is_none() && c.props.width.is_some_and(|w| w.is_finite() && w > 0.0))
    {
        let widths: Vec<f32> = first.cells.iter().map(|c| c.props.width.unwrap_or(0.0)).collect();
        if widths.iter().sum::<f32>().is_finite() && widths.iter().zip(&grid).any(|(a, b)| (a - b).abs() > 1.0) {
            grid = widths;
        }
    }
    apply_cell_widths(t, &mut grid);
    apply_pct_widths(t, &mut grid, avail);
    let mut total: f32 = grid.iter().sum();
    // (In an inherited header or footer, the text width of the section it comes from.)
    let avail_pct = if depth <= 1 { ctx.pct_base.unwrap_or(avail) } else { avail };
    // Before Word 2013 (compatibility mode 14 and earlier) a table stands out into the margin by
    // its cells' side margins, and a percentage width is of that wider room (govuk-044: 97.76% of
    // 453.15 pt + 2 × 5.4 pt = 453.56 pt, the file's grid; Word draws the table that wide).
    let pct_room = if ctx.doc.settings.compat_mode < 15 && !in_cell {
        let m = default_margins(t, style.as_ref());
        avail_pct + first_cell_left_margin_in(t, m).max(0.0) + last_cell_right_margin_in(t, m).max(0.0)
    } else {
        avail_pct
    };
    // A percentage over 100 makes the table wider than the margins, as in Word: zenodo-136's
    // 104.1% publication table is 728.4 pt wide in a 700.1 pt text width in Word's PDF (as are
    // govuk-066's 106.7% and zenodo-143's 101.5% tables). (At most 600%, against absurd values.)
    let target = match (t.props.width_pct, t.props.width) {
        (Some(p), _) if p > 0.0 => Some(pct_room * (p / 100.0).min(6.0)),
        (_, Some(w)) if w > 0.0 => Some(w),
        _ => None,
    };
    let asked = target.filter(|_| !t.props.fixed).and_then(|tw| wider_cells(t, ncols, tw));
    if let Some(tw) = target {
        if total > 0.0 && total < 1.0 {
            // (Divided first: a tiny total could overflow the factor.)
            grid.iter_mut().for_each(|w| *w = (*w / total) * tw);
        } else {
            let k = tw / total.max(1.0);
            grid.iter_mut().for_each(|w| *w *= k);
        }
        total = tw;
    }
    // A table with its own width keeps it, however far it runs past the margins (as in Word).
    if target.is_none() && total > avail * 1.5 && !t.props.fixed {
        let k = avail / total.max(1.0);
        grid.iter_mut().for_each(|w| *w *= k);
        total = avail;
    }
    if !t.props.fixed {
        // Measuring lays paragraphs out once more; it mustn't count their equations twice.
        let eq_count = ctx.eq_count;
        let (content, any) = column_content(ctx, t, style.as_ref(), depth, (story == StoryRef::Body).then_some(path));
        ctx.eq_count = eq_count;
        if any || asked.is_some() {
            autofit(&mut grid, &content, t, avail, asked.as_deref());
            // Never wider than the room it had, however long an unbreakable word.
            let fitted: f32 = grid.iter().sum();
            let cap = avail.max(total);
            if fitted > cap {
                grid.iter_mut().for_each(|w| *w *= cap / fitted);
            }
            total = grid.iter().sum();
        }
    }
    let mut colx = Vec::with_capacity(ncols + 1);
    let mut acc = 0.0;
    for w in &grid {
        colx.push(acc);
        acc += w;
    }
    colx.push(acc);
    // Word 2013 and later (compatibility mode 15) put the table's border at the margin (plus its
    // indent); earlier modes line the first cell's text up with it instead.
    let margins_def = default_margins(t, style.as_ref());
    let indent = ctx.doc.table_indent(t);
    let tborders = table_borders(t, style.as_ref());
    // A right-to-left table (`w:bidiVisual`) mirrors: its first column stands at the right, its
    // start alignment and indent are measured from the right margin, and each cell's start
    // (left) margin and border are on its right.
    let rtl = t.props.bidi_visual;
    // How far in from the start margin the table's edge sits when it is start-aligned.
    // Mode 15 puts every table's edge at the margin, and in every mode a table nested in a cell
    // keeps its edge at the cell's text, so its own margin insets its text. Before mode 15 a
    // table outside cells, or floating in one, moves out by its margin.
    let start_offset = if ctx.doc.settings.compat_mode >= 15 || (in_cell && t.props.float.is_none()) {
        // The border is centred on the edge, so half of it sits outside: Word moves the table in
        // by that half, and a right-to-left table by half its first row's last cell's `w:left`
        // border too, drawn between that cell and the one before it.
        let last = t.rows.first().map_or(0, |r| r.cells.len().saturating_sub(1));
        let last_half = if rtl { first_row_left_border(t, &tborders, last) / 2.0 } else { 0.0 };
        indent + first_row_left_border(t, &tborders, 0) / 2.0 + last_half
    } else {
        indent - legacy_outdent(t, style.as_ref(), margins_def)
    };
    // The reading view fits the table into what the start offset leaves of the column, mirrored
    // or not; at least half the fitted width stays, so the clamp below can reduce an excessive
    // indent.
    let reading = ctx.opts.view == crate::ViewMode::Read;
    let ends = matches!(t.props.align, Some(Align::Center | Align::Right));
    let room = if ends { avail } else { (avail - start_offset.max(0.0)).max(acc.min(avail) / 2.0) }.max(1.0);
    if reading && acc > room {
        let k = room / acc;
        colx.iter_mut().for_each(|c| *c *= k);
        acc = room;
        total = room;
    }
    let x = match (t.props.align, rtl) {
        (Some(Align::Center), _) => (avail - total) / 2.0,
        // End alignment: the right margin, or the left one in a right-to-left table.
        (Some(Align::Right), false) => avail - total,
        (Some(Align::Right), true) => 0.0,
        (_, true) => avail - total - start_offset,
        (_, false) => start_offset,
    };
    // The reading view has no margin to hang a negative indent into: keep the table inside the
    // column. The clamp also pulls in an over-large positive indent. A table wider than the
    // column keeps its start edge.
    let x = match (reading, total > avail) {
        (false, _) => x,
        (true, false) => x.clamp(0.0, (avail - total).max(0.0)),
        (true, true) if rtl => avail - total,
        (true, true) => 0.0,
    };
    // Spacing between cells also insets the table's content from its start edge.
    let x = if rtl { x - spacing } else { x + spacing };
    let nrows = t.rows.len();
    // First pass: lay out every cell's content.
    struct CellBox {
        items: Vec<Placed>,
        h: f32,
        x: f32,
        w: f32,
        valign: VAlign,
        fill: Option<Rgb>,
        borders: Borders,
        /// The lines across it: from the top left corner down, and from the bottom left up.
        diag: [Option<Border>; 2],
        vmerge: VMerge,
        margins: [f32; 4],
        g: usize,
        span: usize,
        /// Turned text: `items` are still in the turned frame (placed in the second pass).
        turned: Option<Turned>,
        /// Where its text starts below the row's top: its top margin and border band.
        top: f32,
    }
    let mut rows: Vec<Vec<CellBox>> = Vec::with_capacity(nrows);
    let mut row_lifts: Vec<Vec<(Vec<u32>, f32)>> = Vec::with_capacity(nrows);
    let mut heights: Vec<f32> = Vec::with_capacity(nrows);
    // Each cell's first and last paragraph styles, row by row (contextual spacing compares a
    // cell's text with the cells beside it in its row).
    let ends: Vec<Vec<(Option<String>, Option<String>)>> = t
        .rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .map(|c| {
                    let mut style = |b: Option<&std::sync::Arc<Block>>| b.and_then(|b| b.as_para()).map(|p| ctx.resolved(p).style.clone());
                    (style(c.blocks.first()), style(c.blocks.last()))
                })
                .collect()
        })
        .collect();
    let mut float_heights: Vec<f32> = Vec::with_capacity(nrows);
    // Rows Word doesn't show while hidden text isn't shown: the end-of-row mark is hidden and so
    // is everything in the row. They take no room and draw nothing (their cells are still laid
    // out, so list numbers count on as before).
    let mut hidden_rows: Vec<bool> = Vec::with_capacity(nrows);
    for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.props.grid_before.min(doc4me_doc::table::MAX_COLS as u32) as usize;
        let mut cells = Vec::with_capacity(row.cells.len());
        let mut rh = 0.0f32;
        // A deleted row takes no room where deletions don't show.
        let row_gone = row.props.del.is_some() && ctx.opts.hide_deleted;
        let mut row_hidden = (row_gone || (row.props.hidden && !ctx.opts.show_hidden)) && !row.cells.is_empty();
        // The tallest cell margins plus border bands in the row.
        let mut row_insets = 0.0f32;
        // The row's largest top and bottom insets and its tallest cell content (see below).
        let (mut row_top, mut row_bottom, mut content) = (0.0f32, 0.0f32, 0.0f32);
        // The largest bottom margin the row's cells ask for, without borders or cell spacing.
        let exact_extra = row.cells.iter().map(|c| c.props.resolved_margins(margins_def)[2]).fold(0.0f32, f32::max);
        for (ci, cell) in row.cells.iter().enumerate() {
            let span = cell.span();
            let x0 = colx.get(g).copied().unwrap_or(acc);
            let x1 = colx.get((g + span).min(ncols)).copied().unwrap_or(acc);
            // Right to left: grid columns run from the right edge. The cell's margins stay on the
            // sides they name, as in Word.
            let (x0, x1) = if rtl { ((acc - x1).max(0.0), (acc - x0).max(0.0)) } else { (x0, x1) };
            let margins = spaced(cell.props.resolved_margins(margins_def), spacing);
            // The table's own inset from its edge, above the first row and below the last, and
            // with spacing between cells the table's frame border outside the cells' own (Word:
            // govuk-031's frame line stands 2.76 pt above its first cell's border, 0.75 pt of
            // frame and 2 pt of spacing).
            let frame = |b: Option<Border>| if spacing > 0.0 { b.filter(Border::is_visible).map_or(0.0, |b| b.width.clamp(0.0, 12.0)) } else { 0.0 };
            let margins = [
                margins[0] + if ri == 0 { spacing + frame(tborders.top) } else { 0.0 },
                margins[1],
                margins[2] + if ri + 1 == nrows { spacing + frame(tborders.bottom) } else { 0.0 },
                margins[3],
            ];
            let cw = (x1 - x0 - margins[1] - margins[3]).max(4.0);
            let mut fill = cell.props.shading;
            let region = region_of(t, style.as_ref(), ri, g, span, ncols);
            // Conditional formatting, later regions winning (ECMA-376 §17.7.6): whole table,
            // column bands, row bands, first/last column, header/total row, corner cells.
            if let Some(p) = parts {
                fill = fill.or_else(|| region_fill(p, region));
            }
            if let Some(st) = &style
                && !cell_text.iter().any(|(r, _)| *r == region)
            {
                cell_text.push((region, region_text(st, region)));
            }
            // Cell text always has one (empty without a table style), so its paragraphs know
            // they are in a cell.
            let text = Some(cell_text.iter().find(|(r, _)| *r == region).map_or(&no_style, |(_, c)| c));
            if row_hidden && !row_gone {
                row_hidden = cell_hidden(ctx, cell, text.map(|t| &t.chr));
            }
            let mut cpath = path.to_vec();
            cpath.push(ri as u32);
            cpath.push(ci as u32);
            let mut borders = effective_borders(t, parts, tborders, (ri, ci), region);
            // The logical start (left) and end (right) borders, drawn mirrored in an RTL table.
            if rtl {
                std::mem::swap(&mut borders.left, &mut borders.right);
            }
            // Word keeps the cell's text clear of its top border (and the last row's of its bottom
            // border): the border's width sits on top of the cell margin.
            let band = |b: Option<Border>| b.filter(Border::is_visible).map_or(0.0, |b| b.width.clamp(0.0, 12.0));
            // With spacing between cells each cell has all four borders of its own, so every row
            // holds its cells' bottom borders too: govuk-031's rows (1 pt spacing, 0.75 pt inset
            // borders) are 24.6 pt apart in Word's PDF, their 21.05 pt height + two borders + 2 pt.
            // Between rows the border is shared, and the row below holds it as its top border.
            // A cell's own bottom border that the row below has no top border or inside border
            // to share with stays this row's, inside its bottom margin: zenodo-108's Table S13a
            // header cells (8 pt text, no margins, 1 pt bottom border) start the next row
            // 20.16 pt down in Word's PDF, 1 pt more than the text, while Table S10's (1.5 pt
            // margins) start it no further down for theirs.
            let below_holds = tborders.between.is_some_and(|b| b.is_visible())
                // (A top border set to none (`w:val="nil"`) holds nothing: zenodo-138's step tables,
                // whose cells set "nil" on top and a 0.5 pt border below, step their 19 pt rows
                // 19.5 pt in Word's PDF.)
                || t.rows.get(ri + 1).is_some_and(|r| r.cells.iter().any(|c| c.props.borders.is_some_and(|b| b.top.is_some_and(|e| e.is_visible()))));
            let own_bottom = if below_holds { None } else { own_or_region_bottom(t, parts, (ri, ci), region) };
            let band_b = if ri + 1 == nrows || spacing > 0.0 { band(borders.bottom) } else { (band(own_bottom) - margins[2]).max(0.0) };
            let band_t = band(borders.top);
            let insets = margins[0] + margins[2] + band_t + band_b;
            let turn = cell.props.text_direction;
            let mut turned = None;
            let (items, h) = if cell.props.vmerge == VMerge::Continue {
                (Vec::new(), 0.0)
            } else if turn.is_turned() {
                // Turned text: its lines run along the cell's height. An exact row height sets
                // their length; otherwise they get the length the text needs unwrapped and the row
                // grows to fit (the second pass lays them out again if the row ends up taller).
                // A minimum row height wraps them to it: zenodo-138's header row (at least 92.7 pt)
                // of turned column names wraps them onto two lines in Word's PDF instead of growing.
                let snap = (ctx.counters.clone(), ctx.eq_count);
                // (The rows of a vertical merge give their minimums together.)
                let height = merged_min_height(t, ri, g).or(row.props.height);
                let len = match (height, row.props.height_rule) {
                    (Some(h), HeightRule::Exact) if h > 0.0 => (h + exact_extra - insets).clamp(4.0, TURNED_LIMIT),
                    // (Not in a text box, whose own layout decides its size.)
                    (Some(h), HeightRule::AtLeast) if h.is_finite() && h - insets >= 4.0 && !ctx.boxes.inside() => {
                        let min = (h - insets).min(TURNED_LIMIT);
                        let probe = layout_box(ctx, story, &cell.blocks, &cpath, min, text, depth, None);
                        (ctx.counters, ctx.eq_count) = (snap.0.clone(), snap.1);
                        // Lines that would pile up past a narrow cell's sides keep their unwrapped
                        // length instead, and the row grows.
                        if probe.height.max(probe.floats_bottom) > cw + 0.01 {
                            let whole = layout_box(ctx, story, &cell.blocks, &cpath, TURNED_MAX, text, depth, None).items;
                            (ctx.counters, ctx.eq_count) = (snap.0.clone(), snap.1);
                            natural_length(&whole).min(TURNED_MAX).max(min)
                        } else {
                            // A word longer than the minimum breaks over more lines, and a letter
                            // longer than it runs past the row: neither makes it higher in Word.
                            min
                        }
                    }
                    _ => {
                        let probe = layout_box(ctx, story, &cell.blocks, &cpath, TURNED_MAX, text, depth, None).items;
                        (ctx.counters, ctx.eq_count) = (snap.0.clone(), snap.1);
                        natural_length(&probe).clamp(4.0, TURNED_MAX)
                    }
                };
                let BoxLayout { items, height, floats_bottom, .. } = layout_box(ctx, story, &cell.blocks, &cpath, len, text, depth, None);
                let across = height.max(floats_bottom);
                turned = Some(Turned { turn, len, across, snap, region, ci, top: margins[0] + band_t });
                (items, len)
            } else {
                // (Its end margin, less the width of its border there: zenodo-157's Square
                // pictures end at 523.9 pt in Word's PDF, 0.48 pt, the border's width, inside the
                // cell's right border line at 524.38 pt.)
                let outer_end = ctx.cell_end.replace((margins[3] - band(borders.right)).max(0.0));
                let row_ends = ends.get(ri).map_or(&[][..], Vec::as_slice);
                let prev = ci.checked_sub(1).and_then(|k| row_ends.get(k)).and_then(|e| e.1.clone());
                let next = row_ends.get(ci + 1).and_then(|e| e.0.clone());
                let outer_neighbours = ctx.cell_neighbours.replace((prev, next));
                ctx.cell_edges = Some((-margins[1], x1 - x0 - margins[1]));
                let BoxLayout { mut items, height, floats_bottom, .. } = layout_cell(ctx, story, cell, &cpath, cw, text, depth);
                ctx.cell_end = outer_end;
                ctx.cell_neighbours = outer_neighbours;
                ctx.cell_edges = None;
                for it in &mut items {
                    it.translate(x0 + margins[1], margins[0] + band_t);
                }
                // The cell grows to hold its floating tables.
                (items, height.max(floats_bottom))
            };
            if cell.props.vmerge == VMerge::None && !turn.is_turned() {
                content = content.max(h);
            }
            row_top = row_top.max(margins[0] + band_t);
            row_bottom = row_bottom.max(margins[2] + band_b);
            let h = h + insets;
            if cell.props.vmerge != VMerge::Restart {
                rh = rh.max(h);
            }
            row_insets = row_insets.max(insets);
            cells.push(CellBox {
                items,
                h,
                x: x0,
                w: x1 - x0,
                valign: cell.props.valign.or_else(|| style.as_ref().and_then(|s| s.v_align(region))).unwrap_or_default(),
                fill,
                borders,
                diag: [cell.props.diag_down, cell.props.diag_up],
                vmerge: cell.props.vmerge,
                margins,
                g,
                span,
                turned,
                top: margins[0] + band_t,
            });
            g += span;
        }
        // Every cell's text starts below the row's largest top margin and border band: zenodo-173's
        // header and body cells without margins of their own set their text on the same baselines
        // as the first two cells' with 4 pt top margins in Word's PDF (4 pt lower than their own
        // margins would put them).
        let mut lifts = Vec::new();
        for (ci, c) in cells.iter_mut().enumerate().filter(|(_, c)| c.turned.is_none() && c.vmerge != VMerge::Continue) {
            let lower = row_top - c.top;
            if lower > 0.001 {
                for it in &mut c.items {
                    it.translate(0.0, lower);
                }
                c.h += lower;
                let mut cell = path.to_vec();
                cell.extend([ri as u32, ci as u32]);
                lifts.push((cell, lower));
            }
        }
        // The row's largest top and bottom cell margins frame its tallest content, whichever cell
        // they belong to: zenodo-173's rows, whose first two cells have 4 pt top and bottom margins
        // and whose taller example cell has none, are 8 pt taller in Word's PDF than that cell's
        // text.
        rh = rh.max(content + row_top + row_bottom);
        // Word adds the cells' top and bottom margins and border bands to an at-least row height:
        // a 30pt row with 5pt margins and 0.5pt borders is 40.5pt tall even when its text needs less.
        // An exact height gains only the bottom margin: it runs from the top border to the bottom
        // of the text area (a 35pt row with 4pt margins steps 39pt).
        let float_rh = match (row.props.height, row.props.height_rule) {
            (Some(h), HeightRule::Exact) if h > 0.0 => h + exact_extra,
            (Some(h), _) if h > 0.0 => rh.max(h),
            _ => rh,
        };
        let rh = match (row.props.height, row.props.height_rule) {
            (Some(h), HeightRule::Exact) if h > 0.0 => h + exact_extra,
            (Some(h), _) if h > 0.0 => rh.max(h + row_insets),
            _ => rh,
        };
        if row_hidden {
            // Nor does a vertical merge starting here make the rows below taller.
            cells.iter_mut().for_each(|c| c.h = 0.0);
        }
        // (An exact height below 4 pt is kept: rules drawn as rows a few points tall.)
        let least = match (row.props.height, row.props.height_rule) {
            (Some(h), HeightRule::Exact) if h > 0.0 => 0.05,
            // (A row of nothing but hidden marks is only its borders.)
            _ if !row.cells.is_empty() && row.cells.iter().all(|c| c.props.hide_mark) => 0.05,
            _ => 4.0,
        };
        heights.push(if row_hidden { 0.0 } else { rh.max(least) });
        float_heights.push(if row_hidden { 0.0 } else { float_rh.max(least) });
        hidden_rows.push(row_hidden);
        rows.push(cells);
        row_lifts.push(lifts);
    }
    let is_hidden = |ri: usize| hidden_rows.get(ri).copied().unwrap_or(false);
    // Vertically merged cells: grow the last row of the merge if the content is taller.
    for ri in 0..rows.len() {
        let restarts: Vec<(usize, f32, usize)> =
            rows.get(ri).map(|r| r.iter().filter(|c| c.vmerge == VMerge::Restart).map(|c| (c.g, c.h, c.span)).collect()).unwrap_or_default();
        for (g, h, _) in restarts {
            let mut end = ri;
            while rows.get(end + 1).is_some_and(|r| r.iter().any(|c| c.g == g && c.vmerge == VMerge::Continue)) {
                end += 1;
            }
            let have: f32 = heights.get(ri..=end).map(|s| s.iter().sum()).unwrap_or(0.0);
            // The last row of the merge that is shown (a hidden row stays without height).
            let grow = (ri..=end).rev().find(|k| !is_hidden(*k)).unwrap_or(end);
            if h > have
                && let Some(last) = heights.get_mut(grow)
            {
                *last += h - have;
                if let Some(fit) = float_heights.get_mut(grow) {
                    *fit += h - have;
                }
            }
        }
    }
    // Grid columns holding a vertical-merge continuation, per row.
    let cont: Vec<Vec<usize>> = t
        .rows
        .iter()
        .map(|r| {
            let mut gx = r.props.grid_before.min(doc4me_doc::table::MAX_COLS as u32) as usize;
            r.cells
                .iter()
                .filter_map(|x| {
                    let g = gx;
                    gx += x.span();
                    (x.props.vmerge == VMerge::Continue).then_some(g)
                })
                .collect()
        })
        .collect();
    // Second pass: place cells with their row height, fills and borders.
    let mut out = Vec::with_capacity(rows.len());
    // The height of row `ri` and the rows after it that go on with the merge in grid column `g`.
    // (Summed from the end, so a merge over many rows isn't walked again for each of them.)
    let mut lefts: std::collections::HashMap<(usize, usize), f32> = std::collections::HashMap::new();
    for ri in (0..cont.len()).rev() {
        for g in cont.get(ri).into_iter().flatten() {
            let below = lefts.get(&(ri + 1, *g)).copied().unwrap_or(0.0);
            lefts.insert((ri, *g), below + heights.get(ri).copied().unwrap_or(0.0));
        }
    }
    let merge_left = |ri: usize, g: usize| lefts.get(&(ri, g)).copied().unwrap_or(0.0);
    // The fill of the merge going on in each grid column.
    let mut merge_fill: std::collections::HashMap<usize, doc4me_doc::props::Rgb> = std::collections::HashMap::new();
    let mut merge_picture: std::collections::HashMap<usize, &doc4me_doc::props::CellPicture> = std::collections::HashMap::new();
    for (ri, cells) in rows.into_iter().enumerate() {
        if is_hidden(ri) {
            out.push(RowLayout::default());
            continue;
        }
        let rh = heights.get(ri).copied().unwrap_or(0.0);
        let mut items = Vec::new();
        let mut merged = Vec::new();
        let mut merge = MergeEdges::default();
        for (ci, c) in cells.into_iter().enumerate() {
            // A restart cell spans several rows: its height is their sum.
            let mut span_h = rh;
            let mut span_rows = 0;
            if c.vmerge == VMerge::Restart {
                let mut k = ri + 1;
                while cont.get(k).is_some_and(|v| v.contains(&c.g)) {
                    span_h += heights.get(k).copied().unwrap_or(0.0);
                    k += 1;
                }
                span_rows = k - ri - 1;
            }
            let rect = Rect::new(c.x, 0.0, c.w, span_h);
            if c.vmerge != VMerge::Continue
                && let Some(f) = c.fill
            {
                items.push(Placed::Fill { rect, color: f });
            }
            // Its background picture goes over the shading and under the text.
            let picture = t.rows.get(ri).and_then(|r| r.cells.get(ci)).and_then(|cell| cell.props.picture.as_deref());
            if c.vmerge != VMerge::Continue {
                items.extend(picture.and_then(|pic| backdrop(pic, rect, story, path)));
            }
            // Pictures behind or in front of the text count towards the alignment, down to their
            // bottom, without making the row taller.
            let content = c.items.iter().fold(c.h, |h, it| match it {
                Placed::Object { rect, wrap: doc4me_doc::para::Wrap::BehindText | doc4me_doc::para::Wrap::InFrontOfText, .. } => h.max(rect.bottom()),
                _ => h,
            });
            let mut dy = match c.valign {
                VAlign::Top => 0.0,
                VAlign::Center | VAlign::Justify => ((span_h - content) / 2.0).max(0.0),
                VAlign::Bottom => (span_h - content).max(0.0),
            };
            let mut cell_items = c.items;
            let mut turned = None;
            let is_turned = c.turned.is_some();
            if let Some(tn) = c.turned {
                dy = 0.0;
                let m = c.margins;
                // The lines run the cell's whole height (laid out again if the row grew).
                let len = (span_h - (c.h - tn.len)).clamp(4.0, TURNED_LIMIT);
                let mut across = tn.across;
                let text = cell_text.iter().find(|(r, _)| *r == tn.region).map_or(&no_style, |(_, c)| c);
                let left = c.x + m[1];
                let wide = (c.w - m[1] - m[3]).max(0.0);
                if span_rows > 0 && story == StoryRef::Body && path.len() == 1 {
                    turned = Some(Box::new(TurnedMerge {
                        ci: tn.ci,
                        turn: tn.turn,
                        valign: c.valign,
                        bounds: rect,
                        left,
                        wide,
                        top: tn.top,
                        insets: c.h - tn.len,
                        text: text.clone(),
                        snap: tn.snap.clone(),
                    }));
                }
                if (len - tn.len).abs() > 0.01
                    && let Some(cell) = t.rows.get(ri).and_then(|r| r.cells.get(tn.ci))
                {
                    let mut cpath = path.to_vec();
                    cpath.extend([ri as u32, tn.ci as u32]);
                    // Same list numbers as the first layout: lay it out from the same counters.
                    let now = (std::mem::replace(&mut ctx.counters, tn.snap.0), std::mem::replace(&mut ctx.eq_count, tn.snap.1));
                    let b = layout_box(ctx, story, &cell.blocks, &cpath, len, Some(text), depth, None);
                    (cell_items, across) = (b.items, b.height.max(b.floats_bottom));
                    (ctx.counters, ctx.eq_count) = now;
                }
                // Lines stack across the cell from its start edge (right for top-to-bottom text,
                // left for bottom-to-top); the vertical alignment moves them across it.
                turn_items(&mut cell_items, tn.turn, left, tn.top, wide, len, c.valign, across);
            }
            let first = items.len();
            for mut it in cell_items {
                it.translate(0.0, dy);
                items.push(it);
            }
            // (A cell of one row too: when the row splits at a page end, Word aligns its text
            // within the part of the row on the page, zenodo-136's centred "Yes" cells.)
            // (A top-aligned merge too, whose text runs on into the merge's rows on the next page
            // when the table breaks inside it: zenodo-068's website questions.)
            if turned.is_some() || (!is_turned && (span_rows > 0 || c.valign != VAlign::Top)) {
                merged.push(MergedSpan { items: first..items.len(), rows: span_rows, content, valign: c.valign, dy, turned });
            }
            let b = c.borders;
            let (x0, x1, y0, y1) = (c.x, c.x + c.w, 0.0, rh);
            // Horizontal edges run on over half of each visible vertical edge, so the corners close
            // the way Word draws them instead of leaving a notch at thick borders.
            let half = |o: Option<Border>| o.filter(Border::is_visible).map_or(0.0, |e| crate::display::rule_width(&e) / 2.0);
            let (hx0, hx1) = (x0 - half(b.left), x1 + half(b.right));
            // A continuation draws the merge's top border when the rows above it in the merge,
            // its first row included, are all hidden.
            let top_vis = c.vmerge != VMerge::Continue || {
                let mut k = ri;
                loop {
                    let Some(up) = k.checked_sub(1) else { break true };
                    k = up;
                    if !is_hidden(k) {
                        break false;
                    }
                    if !cont.get(k).is_some_and(|v| v.contains(&c.g)) {
                        break true;
                    }
                }
            };
            if top_vis && let Some(e) = b.top.filter(Border::is_visible) {
                items.push(Placed::Rule { x0: hx0, y0, x1: hx1, y1: y0, border: e });
            }
            // The merge ends here when no row below that is shown continues it (a hidden row draws
            // nothing, so the bottom border goes on the last row shown).
            let last_of_merge = c.vmerge == VMerge::None || (ri + 1..).take_while(|k| cont.get(*k).is_some_and(|v| v.contains(&c.g))).all(is_hidden);
            if let Some(e) = b.bottom.filter(Border::is_visible) {
                let to = if last_of_merge { &mut items } else { &mut merge.end };
                to.push(Placed::Rule { x0: hx0, y0: y1, x1: hx1, y1, border: e });
            }
            if !last_of_merge {
                merge.spans.push((c.x, c.w));
            } else if c.vmerge == VMerge::Continue {
                merge.ends.push((c.x, c.w));
            }
            if c.vmerge == VMerge::Restart {
                match picture {
                    Some(pic) => merge_picture.insert(c.g, pic),
                    None => merge_picture.remove(&c.g),
                };
            }
            match (c.vmerge, c.fill) {
                (VMerge::Restart, Some(f)) => {
                    merge_fill.insert(c.g, f);
                }
                (VMerge::Restart, None) => {
                    merge_fill.remove(&c.g);
                }
                (VMerge::Continue, _) => {
                    if let Some(color) = merge_fill.get(&c.g) {
                        merge.top.push(Placed::Fill { rect: Rect::new(c.x, 0.0, c.w, merge_left(ri, c.g)), color: *color });
                    }
                    if let Some(pic) = merge_picture.get(&c.g) {
                        merge.top.extend(backdrop(pic, Rect::new(c.x, 0.0, c.w, merge_left(ri, c.g)), story, path));
                    }
                    if !top_vis && let Some(e) = b.top.filter(Border::is_visible) {
                        merge.top.push(Placed::Rule { x0: hx0, y0, x1: hx1, y1: y0, border: e });
                    }
                }
                _ => {}
            }
            if let Some(e) = b.left.filter(Border::is_visible) {
                items.push(Placed::Rule { x0, y0, x1: x0, y1, border: e });
            }
            if let Some(e) = b.right.filter(Border::is_visible) {
                items.push(Placed::Rule { x0: x1, y0, x1, y1, border: e });
            }
            // Diagonals cross the whole cell, a merged one's every row.
            if c.vmerge != VMerge::Continue && span_h > 0.02 {
                let [down, up] = c.diag.map(|d| d.filter(Border::is_visible));
                items.extend(down.map(|border| Placed::Rule { x0, y0, x1, y1: span_h, border }));
                items.extend(up.map(|border| Placed::Rule { x0: x1, y0, x1: x0, y1: span_h, border }));
            }
            items.push(Placed::Cell {
                rect: Rect::new(c.x, 0.0, c.w, if c.vmerge == VMerge::Continue { rh } else { span_h }),
                covered: c.vmerge == VMerge::Continue,
                table: doc4me_doc::Path(path.to_vec()),
                row: ri,
                cell: ci,
                story,
            });
        }
        out.push(RowLayout { height: rh, items, merged, lifts: row_lifts.get(ri).cloned().unwrap_or_default(), merge });
    }
    TableLayout { x, width: total, float_fit_height: float_heights.iter().sum(), rows: out }
}

/// Split a row at `cut` (points below the row's top) so the part above fits on this page.
/// Paragraph lines break between lines; fills, vertical rules and cell areas are cut; the
/// rest moves up to the top of the continuation. `None` when no line fits above the cut.
/// Where a row's first line of text ends (from the row's top): how much of a row that may break
/// across pages has to fit for it to start on a page. The whole row when it has no text.
pub fn first_line_bottom(row: &RowLayout) -> f32 {
    // Each cell's first line (the topmost text at the cell's left edge), then the lowest of those.
    let mut cells: Vec<(f32, f32)> = Vec::new();
    for it in &row.items {
        let Placed::Lines { para, l0, x, y, .. } = it else { continue };
        let Some(l) = para.lines.get(*l0) else { continue };
        let bottom = y + l.top + l.height;
        match cells.iter_mut().find(|(cx, _)| (cx - x).abs() < 0.5) {
            Some((_, b)) => *b = b.min(bottom),
            None => cells.push((*x, bottom)),
        }
    }
    cells.iter().map(|(_, b)| *b).fold(None, |m: Option<f32>, b| Some(m.map_or(b, |m| m.max(b)))).unwrap_or(row.height)
}

/// `row` made `h` tall (when shorter): its cell areas, shading, side borders and bottom borders
/// reach the new bottom; its text stays where it is.
pub fn stretched(row: &RowLayout, h: f32) -> RowLayout {
    let old = row.height;
    let mut out = row.clone();
    if !h.is_finite() || h <= old + 0.01 {
        return out;
    }
    let at_bottom = |y: f32| (y - old).abs() < 0.01;
    for it in &mut out.items {
        match it {
            Placed::Fill { rect, .. } | Placed::Cell { rect, .. } if at_bottom(rect.bottom()) => rect.h += h - old,
            Placed::Rule { y0, y1, .. } => {
                if at_bottom(*y0) {
                    *y0 = h;
                }
                if at_bottom(*y1) {
                    *y1 = h;
                }
            }
            _ => {
                if backdrop_rect(it).is_some_and(|r| at_bottom(r.bottom())) {
                    resize_backdrop(it, h);
                }
            }
        }
    }
    out.height = h;
    out.merge.end = rules_at(&row.merge.end, h);
    out.merge.top = grown(&row.merge.top, h - old);
    out
}

/// How much of a row that may break across pages has to fit for it to start on a page: to its
/// first line's end ([`first_line_bottom`]), or all of it when no cell has a second line to
/// leave for the next page (govuk-046's one-line rows under their "Table 2.6" title row, which
/// keeps with them: Word moves the title on with the row instead of leaving it at the foot of
/// page 10).
pub fn start_need(row: &RowLayout) -> f32 {
    let mut cells: Vec<(f32, usize)> = Vec::new();
    for it in &row.items {
        let Placed::Lines { l0, l1, x, .. } = it else { continue };
        let n = l1.saturating_sub(*l0);
        match cells.iter_mut().find(|(cx, _)| (cx - x).abs() < 0.5) {
            Some((_, c)) => *c += n,
            None => cells.push((*x, n)),
        }
    }
    if cells.iter().all(|(_, n)| *n <= 1) {
        return row.height;
    }
    first_line_bottom(row).min(row.height)
}

/// Where the first page break typed in one of the row's cells ends (from the row's top): Word
/// starts a new page there and the rest of the row goes on it. `None` without one.
pub fn page_break_cut(row: &RowLayout) -> Option<f32> {
    let mut cut: Option<f32> = None;
    for it in &row.items {
        let Placed::Lines { para, l0, l1, y, .. } = it else { continue };
        let base = para.lines.get(*l0).map_or(0.0, |l| l.top);
        for k in *l0..*l1 {
            let Some(l) = para.lines.get(k) else { continue };
            if l.end == LineEnd::PageBreak {
                let b = y + l.top - base + l.height;
                cut = Some(cut.map_or(b, |c| c.min(b)));
                break;
            }
        }
    }
    cut.filter(|c| *c > 0.01 && *c < row.height - 0.01)
}

pub fn only_page_breaks(row: &RowLayout) -> bool {
    let mut has_page_break = false;
    for item in &row.items {
        match item {
            Placed::Lines { para, l0, l1, .. } => {
                for line in para.lines.get(*l0..*l1).unwrap_or(&[]) {
                    for cluster in para.clusters.get(line.c0..line.c1).unwrap_or(&[]) {
                        if cluster.kind != crate::para::ClKind::PageBreak {
                            return false;
                        }
                    }
                    has_page_break |= line.end == LineEnd::PageBreak;
                }
            }
            it if is_backdrop(it) => {}
            Placed::Image { .. } | Placed::Shape { .. } | Placed::Graphic { .. } | Placed::Clip { .. } | Placed::Object { .. } => return false,
            _ => {}
        }
    }
    has_page_break
}

/// The largest bottom cell margin in row `ri` of `t`: the part of a split row kept on a page
/// closes with it (see `place_table`).
pub fn row_bottom_margin(ctx: &Ctx, t: &Table, ri: usize) -> f32 {
    row_margin(ctx, t, ri, 2)
}

/// The largest top cell margin of row `ri` (see [`row_bottom_margin`]).
pub fn row_top_margin(ctx: &Ctx, t: &Table, ri: usize) -> f32 {
    row_margin(ctx, t, ri, 0)
}

fn row_margin(ctx: &Ctx, t: &Table, ri: usize, side: usize) -> f32 {
    let style = table_style(ctx, t);
    let def = default_margins(t, style.as_ref());
    t.rows.get(ri).map_or(0.0, |row| {
        row.cells
            .iter()
            .filter(|c| c.props.vmerge != VMerge::Continue)
            .map(|c| c.props.resolved_margins(def).get(side).copied().unwrap_or(0.0))
            .filter(|m| m.is_finite())
            .fold(0.0f32, f32::max)
            .clamp(0.0, 72.0)
    })
}

/// Where the lines `l0..l1` of `para` (the first at `y` in the row) split at `cut`: the first line
/// that doesn't fit. With widow control a split never leaves a paragraph's last line alone on the
/// next page nor its first line alone above the cut, as in Word's PDFs although none of these
/// files sets `w:widowControl` (Doc4Me's default): zenodo-072 splits a 7-line cell paragraph 5/2,
/// zenodo-123 moves a row on whole rather than keep one line of a 3-line paragraph.
fn line_split(para: &ParaLayout, l0: usize, l1: usize, y: f32, cut: f32) -> usize {
    line_split_why(para, l0, l1, y, cut, false).0
}

/// [`line_split`], and whether widow control moved the paragraph's first line on. `first`: the
/// paragraph starts its cell's part of a page the row starts too, so moving it on whole would gain
/// nothing (nothing would be kept, and the row would run off the page's end). It splits where its
/// lines fall, as WordCraft measured in Word: a lone first line stays, and three lines with room
/// for two split two and one; only four lines or more take one along with the last.
fn line_split_why(para: &ParaLayout, l0: usize, l1: usize, y: f32, cut: f32, first: bool) -> (usize, bool) {
    let base = para.lines.get(l0).map(|l| l.top).unwrap_or(0.0);
    let mut split = l1;
    for k in l0..l1 {
        let Some(l) = para.lines.get(k) else { continue };
        if y + l.top - base + l.height > cut + 0.01 {
            split = k;
            break;
        }
    }
    if split < l1 && para.rp.widow_control {
        let n = para.lines.len();
        if split + 1 == l1 && l1 == n && split >= 2 && split > l0 && !(first && (split - 1 <= l0 || split == 2)) {
            split -= 1;
        }
        if split == 1 && l0 == 0 && n >= 2 && !first {
            return (0, true);
        }
    }
    (split, false)
}

/// Lower a split row's `cut` so a paragraph set to keep with the next one goes on with it: when
/// the paragraph after it in the same cell keeps no line above the cut, the cut moves to the top
/// of the kept paragraph (chains follow). zenodo-144's "IMPORTANT" heading starts the next page
/// with the paragraph it introduces in Word's PDF. Not for a paragraph already continuing from
/// the page before.
fn keep_with_next_cut(row: &RowLayout, cut: f32) -> f32 {
    let lines: Vec<(&doc4me_doc::Path, &ParaLayout, usize, usize, f32)> = row
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { path, para, l0, l1, y, .. } => Some((path, &**para, *l0, *l1, *y)),
            _ => None,
        })
        .collect();
    let mut c = cut;
    for _ in 0..16 {
        let mut lowered = c;
        for (path, para, l0, l1, y) in &lines {
            if !para.rp.keep_next || *l0 != 0 || line_split(para, *l0, *l1, *y, c) < *l1 {
                continue;
            }
            let Some(last) = path.0.last() else { continue };
            let mut next_path = path.0.clone();
            if let Some(l) = next_path.last_mut() {
                *l = last.saturating_add(1);
            }
            let Some((_, np, n0, n1, ny)) = lines.iter().find(|(p, ..)| p.0 == next_path) else { continue };
            if *n1 > *n0 && line_split_why(np, *n0, *n1, *ny, c, false).0 == *n0 {
                // The kept paragraph's first line stands at `y` (its line 0 starts the item); at
                // the row's top that keeps nothing and the row moves on whole.
                lowered = lowered.min(*y);
            }
        }
        if lowered >= c {
            break;
        }
        c = lowered;
    }
    c
}

/// Whether a cell with text would keep none of it above `cut` (its first paragraph moving on
/// whole, by widow control) while other cells keep lines: Word moves such a row on whole
/// (govuk-031 page 8: a two-line "Get batch learner registration" cell beside one-line cells).
/// A cell whose text starts below the cut (a large space before it, say) doesn't count: no line
/// of it is cut, so the other cells' text stays, as in WordCraft.
fn starts_a_cell_on_the_next_page(row: &RowLayout, cut: f32) -> bool {
    let own_len = row.items.iter().filter_map(|it| if let Placed::Lines { path, .. } = it { Some(path.0.len()) } else { None }).min();
    // Whether each cell keeps a line, and whether a line of it starts above the cut.
    let mut cells: std::collections::HashMap<&[u32], (bool, bool)> = std::collections::HashMap::new();
    for it in &row.items {
        let Placed::Lines { path, para, l0, l1, y, .. } = it else { continue };
        if Some(path.0.len()) != own_len || *l1 <= *l0 || para.lines.iter().all(|l| l.height <= 0.0) {
            continue;
        }
        let cell = path.0.get(..path.0.len().saturating_sub(1)).unwrap_or_default();
        let kept = line_split_why(para, *l0, *l1, *y, cut, false).0 > *l0;
        let entry = cells.entry(cell).or_default();
        entry.0 |= kept;
        entry.1 |= *y < cut - 0.01;
    }
    cells.values().any(|(kept, above)| !kept && *above) && cells.values().any(|(kept, _)| *kept)
}

pub fn split_row(row: &RowLayout, cut: f32) -> Option<(RowLayout, RowLayout)> {
    split_row_with(row, cut, false, f32::MAX)
}

/// [`split_row`] with nothing below `limit` (from the row's top) kept on this page: the line
/// holding a picture's anchor goes on to the next page with the picture.
pub fn split_row_before(row: &RowLayout, cut: f32, limit: f32) -> Option<(RowLayout, RowLayout)> {
    split_row_with(row, cut, false, limit)
}

/// [`split_row`] keeping paragraphs set to keep with the next one with it ([`keep_with_next_cut`]):
/// `None` when that keeps nothing here, so the row moves on whole (zenodo-144's row starting with
/// its "IMPORTANT" heading). For a row not at the top of its page.
pub fn split_row_keeping(row: &RowLayout, cut: f32) -> Option<(RowLayout, RowLayout)> {
    split_row_with(row, cut, true, f32::MAX)
}

/// How far down (in the row) the text and pictures of the cells of `row` that are not aligned
/// apart reach in `first`, its part kept on a page. `None` when they keep nothing there.
pub fn kept_beside(row: &RowLayout, first: &RowLayout) -> Option<f32> {
    // (Paths of this table's cells: its own, then the row and the cell.)
    let own = row.items.iter().filter_map(|it| if let Placed::Cell { table, .. } = it { Some(table.0.len()) } else { None }).min()?;
    let cell_of = |it: &Placed| match it {
        Placed::Lines { path, .. } | Placed::Object { path, .. } => path.0.get(..own + 2).map(<[u32]>::to_vec),
        _ => None,
    };
    let aligned: std::collections::HashSet<Vec<u32>> =
        row.merged.iter().filter(|m| m.rows == 0).filter_map(|m| row.items.get(m.items.clone())?.iter().find_map(cell_of)).collect();
    first
        .items
        .iter()
        .filter(|it| cell_of(it).is_none_or(|c| !aligned.contains(&c)))
        .filter_map(|it| {
            let after = match it {
                // (Automatic and contextual space drops at a cell's end.)
                Placed::Lines { para, l1, .. } if *l1 == para.lines.len() && !para.rp.space_after_auto && !para.rp.contextual_spacing => {
                    para.rp.space_after.max(0.0)
                }
                Placed::Lines { .. } => 0.0,
                _ => return None,
            };
            it.content_bottom().map(|b| b + after)
        })
        .reduce(f32::max)
}

/// Whether the break leaves one whole line by itself in each cell that continues. This is a
/// row-level orphan in a positioned table with a minimum row height, even when each line is
/// in its own paragraph.
pub fn leaves_single_line_cells(first: &RowLayout, rest: &RowLayout) -> bool {
    let mut continued = std::collections::HashMap::new();
    for item in &rest.items {
        let Placed::Lines { path, l0, l1, para, .. } = item else { continue };
        if *l0 != 0 || *l1 != para.lines.len() {
            return false;
        }
        let Some(cell) = path.0.get(..3) else { continue };
        if *l1 != 1 || continued.insert(cell, false).is_some() {
            return false;
        }
    }
    for item in &first.items {
        if let Placed::Lines { path, .. } = item
            && let Some(cell) = path.0.get(..3)
            && let Some(has_first) = continued.get_mut(cell)
        {
            *has_first = true;
        }
    }
    !continued.is_empty() && continued.values().all(|had_text| *had_text)
}

/// The width of the row's bottom border.
pub fn bottom_border(row: &RowLayout) -> f32 {
    row.items
        .iter()
        .filter_map(|it| match it {
            Placed::Rule { y0, y1, border, .. } if (y0 - y1).abs() < 0.01 && *y0 >= row.height - 0.01 && border.is_visible() => {
                Some(border.width.clamp(0.0, 12.0))
            }
            _ => None,
        })
        .fold(0.0f32, f32::max)
}

/// The cut that leaves every row of a nested table marked "can't split" whole: just below the
/// top of the highest such row the cut at `room` runs through, moved up again while it runs
/// through another one, as Word moves such a row on with the rest of the outer row. `margin`: the
/// room kept below the text above the row's bottom border.
pub fn nested_keep_cut(doc: &doc4me_doc::Document, row: &RowLayout, room: f32, margin: f32) -> f32 {
    let own = row.items.iter().filter_map(|it| if let Placed::Cell { table, .. } = it { Some(table.0.len()) } else { None }).min();
    // Each nested row's top and bottom when it can't split. A vertically merged cell runs past
    // its own row, so a row ends where its shortest cell does.
    let mut bands: std::collections::BTreeMap<(StoryRef, &[u32], usize), Option<(f32, f32)>> = std::collections::BTreeMap::new();
    for it in &row.items {
        let Placed::Cell { rect, table, row: r, story, .. } = it else { continue };
        if Some(table.0.len()) <= own {
            continue;
        }
        let band = bands
            .entry((*story, table.0.as_slice(), *r))
            .or_insert_with(|| doc.table(*story, table).and_then(|t| t.rows.get(*r)).filter(|r| r.props.cant_split).map(|_| (rect.y, rect.bottom())));
        if let Some((top, bottom)) = band {
            *top = top.min(rect.y);
            *bottom = bottom.min(rect.bottom());
        }
    }
    let mut bands: Vec<(f32, f32)> = bands.into_values().flatten().collect();
    if bands.is_empty() {
        return room;
    }
    let below = (bottom_border(row) + margin).clamp(0.0, room.max(0.0));
    // From the lowest top up: once the cut moves up to a row, the rows starting below it are
    // wholly under it, and a row the old cut ran through still runs through the new one.
    bands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut cut = room;
    for (top, bottom) in bands {
        let limit = cut - below;
        if top < limit && bottom > limit + 0.01 {
            cut = top + below;
        }
    }
    cut
}

fn split_row_with(row: &RowLayout, cut: f32, keep: bool, limit: f32) -> Option<(RowLayout, RowLayout)> {
    if cut <= 0.0 || cut >= row.height {
        return None;
    }
    // The row's bottom border closes the part kept on this page, under its last line: Word keeps
    // room for it (govuk-040 moves on a line that fits only without the row's border).
    let border = bottom_border(row);
    let cut = (cut - border).min(limit);
    if cut <= 0.0 {
        return None;
    }
    let cut = if keep { keep_with_next_cut(row, cut) } else { cut };
    // The top of each cell's text (a nested table's with it; pictures floating above it don't
    // count) in a row that starts its page: the paragraph there starts the cell's part of the page.
    let cell_len = row.items.iter().filter_map(|it| if let Placed::Cell { table, .. } = it { Some(table.0.len()) } else { None }).min();
    let cell_len = cell_len.unwrap_or(0).saturating_add(2);
    let mut cell_tops: std::collections::HashMap<&[u32], f32> = std::collections::HashMap::new();
    for it in row.items.iter().filter(|_| !keep && limit == f32::MAX) {
        if let Placed::Lines { path, y, .. } = it
            && let Some(cell) = path.0.get(..cell_len)
        {
            let top = it.turned_bounds().map_or(*y, |r| r.y);
            cell_tops.entry(cell).and_modify(|t| *t = t.min(top)).or_insert(top);
        }
    }
    let starts_cell =
        |path: &doc4me_doc::Path, y: f32| path.0.get(..cell_len).and_then(|cell| cell_tops.get(cell)).is_some_and(|top| y <= top + 0.01);
    // Where each paragraph splits, and how far up the continuation moves.
    let mut first_moved = f32::MAX;
    let mut cell_moved: std::collections::HashMap<Vec<u32>, f32> = std::collections::HashMap::new();
    let mut other_moved = false;
    let mut kept_any = false;
    for it in &row.items {
        // Turned text moves as a whole, like a picture.
        if let Some(r) = it.turned_bounds() {
            if r.bottom() <= cut + 0.01 {
                kept_any = true;
            } else {
                first_moved = first_moved.min(r.y);
                other_moved = true;
            }
            continue;
        }
        match it {
            Placed::Lines { para, l0, l1, y, path, .. } => {
                let base = para.lines.get(*l0).map(|l| l.top).unwrap_or(0.0);
                let (k, orphan) = line_split_why(para, *l0, *l1, *y, cut, starts_cell(path, *y));
                if k > *l0 {
                    kept_any = true;
                }
                if k < *l1
                    && let Some(l) = para.lines.get(k)
                {
                    let top = y + l.top - base;
                    // A paragraph that starts the continuation keeps its space before above it:
                    // zenodo-157's heading (10 pt before) on the next page of a split cell stands
                    // 10 pt below the page's top in Word's PDF. (Not with contextual spacing,
                    // where the space between two paragraphs may be suppressed, nor when widow
                    // control moved it on: zenodo-022's list item starts the next page at its top.)
                    let keep_before = !orphan;
                    let before =
                        if k == 0 && !para.rp.contextual_spacing && keep_before { para.rp.space_before.clamp(0.0, top.max(0.0)) } else { 0.0 };
                    // (The row's height counts from where its text would start without the moves
                    // down to the row's largest top margin.)
                    let lift = row.lifts.iter().find(|(cell, _)| path.0.starts_with(cell)).map_or(0.0, |(_, d)| *d);
                    first_moved = first_moved.min(top - before - lift);
                    let cell = path.0.get(..path.0.len().saturating_sub(1)).unwrap_or_default().to_vec();
                    // Each cell's continuation keeps that move too: zenodo-173's cells without
                    // top margins of their own go on 4 pt below the next page's top in Word's PDF.
                    let e = cell_moved.entry(cell).or_insert(f32::MAX);
                    *e = e.min(top - before - lift);
                }
            }
            it if is_backdrop(it) => {}
            Placed::Image { rect, .. } | Placed::Shape { rect, .. } | Placed::Graphic { rect, .. } | Placed::Clip { rect, .. } => {
                if rect.bottom() <= cut + 0.01 {
                    kept_any = true;
                } else {
                    first_moved = first_moved.min(rect.y);
                    other_moved = true;
                }
            }
            _ => {}
        }
    }
    if !kept_any {
        return None;
    }
    if keep && starts_a_cell_on_the_next_page(row, cut) {
        return None;
    }
    // Every line fits and only a nested table's cell runs past the cut (a floating table's
    // fixed-height row, say): split there rather than move the whole row on. A row that is just
    // taller than its text moves on whole, as in Word.
    let own_depth = row.items.iter().filter_map(|it| if let Placed::Cell { table, .. } = it { Some(table.0.len()) } else { None }).min();
    let nested_past_cut =
        row.items.iter().any(|it| matches!(it, Placed::Cell { rect, table, .. } if Some(table.0.len()) > own_depth && rect.bottom() > cut + 0.01));
    if first_moved == f32::MAX && nested_past_cut {
        first_moved = cut;
    }
    if first_moved == f32::MAX {
        return None;
    }
    // The continuation keeps half a point above its first line (zenodo-022 page 16 and
    // zenodo-157 page 3 start their cells' text 0.1-0.6 pt below the page's top in Word's PDFs).
    let keep_top = 0.5f32;
    let shift = (first_moved - keep_top).max(0.0);
    // Each cell's continuation starts at the continuation's top, as in Word (zenodo-072: the
    // cell whose paragraph keeps its last two lines together starts the next page level with the
    // others). Not in a row with a picture or turned text moving on, which keep their place
    // among the text (zenodo-157), nor for a nested table's text.
    let per_cell = !other_moved;
    let own_len = row.items.iter().filter_map(|it| if let Placed::Lines { path, .. } = it { Some(path.0.len()) } else { None }).min().unwrap_or(0);
    let cell_shift = |path: &doc4me_doc::Path| -> f32 {
        if !per_cell || path.0.len() != own_len {
            return shift;
        }
        let cell = path.0.get(..path.0.len().saturating_sub(1)).unwrap_or_default();
        cell_moved.get(cell).map_or(shift, |m| (m - keep_top).max(shift))
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for it in &row.items {
        if let Some(r) = it.turned_bounds() {
            let mut it = it.clone();
            if r.bottom() <= cut + 0.01 {
                a.push(it);
            } else {
                it.translate(0.0, -shift);
                b.push(it);
            }
            continue;
        }
        match it {
            Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
                let base = para.lines.get(*l0).map(|l| l.top).unwrap_or(0.0);
                let split = line_split_why(para, *l0, *l1, *y, cut, starts_cell(path, *y)).0;
                if split > *l0 {
                    a.push(Placed::Lines { story: *story, path: path.clone(), para: para.clone(), l0: *l0, l1: split, x: *x, y: *y, turn: *turn });
                }
                if split < *l1 {
                    let top = para.lines.get(split).map(|l| y + l.top - base).unwrap_or(*y);
                    b.push(Placed::Lines {
                        story: *story,
                        path: path.clone(),
                        para: para.clone(),
                        l0: split,
                        l1: *l1,
                        x: *x,
                        y: top - cell_shift(path),
                        turn: *turn,
                    });
                }
            }
            // A cell's background picture: the part above the cut stays, and the rest of it goes
            // on in the continuation's area.
            Placed::Clip { rect, spin, items } if is_backdrop(it) => {
                let (above, below) = split_rect(*rect, cut, shift);
                a.extend(above.map(|rect| Placed::Clip { rect, spin: *spin, items: items.clone() }));
                b.extend(below.map(|r| {
                    let mut items = items.clone();
                    for p in &mut items {
                        p.translate(0.0, r.y - rect.y.max(cut));
                    }
                    Placed::Clip { rect: r, spin: *spin, items }
                }));
            }
            Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Clip { rect, .. }
            | Placed::Object { rect, .. } => {
                if rect.bottom() <= cut + 0.01 {
                    a.push(it.clone());
                } else {
                    let mut it = it.clone();
                    it.translate(0.0, -shift);
                    b.push(it);
                }
            }
            // Shading and cell areas: the part above the cut stays, the rest moves up with the
            // continuation (a nested table's cell below the cut moves whole).
            Placed::Fill { rect, color } => {
                let (above, below) = split_rect(*rect, cut, shift);
                a.extend(above.map(|rect| Placed::Fill { rect, color: *color }));
                b.extend(below.map(|rect| Placed::Fill { rect, color: *color }));
            }
            Placed::Cell { rect, covered, table, row: r, cell, story } => {
                let (above, below) = split_rect(*rect, cut, shift);
                let cell_at = |rect| Placed::Cell { rect, covered: *covered, table: table.clone(), row: *r, cell: *cell, story: *story };
                a.extend(above.map(cell_at));
                b.extend(below.map(cell_at));
            }
            Placed::Rule { x0, y0, x1, y1, border } => {
                if (y0 - y1).abs() < 0.01 {
                    // Horizontal: the top edge stays, the bottom edge moves; both fragments close.
                    if *y0 <= 0.01 {
                        a.push(it.clone());
                        b.push(Placed::Rule { x0: *x0, y0: 0.0, x1: *x1, y1: 0.0, border: *border });
                    } else if *y0 >= row.height - 0.01 {
                        a.push(Placed::Rule { x0: *x0, y0: cut, x1: *x1, y1: cut, border: *border });
                        b.push(Placed::Rule { x0: *x0, y0: y0 - shift, x1: *x1, y1: y1 - shift, border: *border });
                    } else if *y0 <= cut {
                        a.push(it.clone());
                    } else {
                        b.push(Placed::Rule { x0: *x0, y0: y0 - shift, x1: *x1, y1: y1 - shift, border: *border });
                    }
                } else {
                    let ((xt, t), (xb, bt)) = if y0 <= y1 { ((*x0, *y0), (*x1, *y1)) } else { ((*x1, *y1), (*x0, *y0)) };
                    // A diagonal goes on from where it was cut, at the same slope.
                    let at = |y: f32| if xt == xb { xt } else { xt + (xb - xt) * ((y - t) / (bt - t)).clamp(0.0, 1.0) };
                    if t < cut {
                        a.push(Placed::Rule { x0: xt, y0: t, x1: at(cut), y1: bt.min(cut), border: *border });
                    }
                    if bt > cut {
                        let from = t.max(shift);
                        b.push(Placed::Rule { x0: at(from), y0: from - shift, x1: xb, y1: bt - shift, border: *border });
                    }
                }
            }
        }
    }
    let mut b_height = (row.height - shift).max(4.0);
    if per_cell {
        // The continuation is as tall as its lowest content after each cell moved up, with the
        // room the row had below its lowest line.
        let bottom = |items: &[Placed]| {
            items
                .iter()
                .filter(|it| !is_backdrop(it))
                .filter_map(|it| match it {
                    Placed::Lines { para, l0, l1, y, .. } => {
                        let base = para.lines.get(*l0).map(|l| l.top).unwrap_or(0.0);
                        para.lines.get(l1.saturating_sub(1)).map(|l| y + l.top - base + l.height)
                    }
                    Placed::Image { rect, .. }
                    | Placed::Shape { rect, .. }
                    | Placed::Graphic { rect, .. }
                    | Placed::Clip { rect, .. }
                    | Placed::Object { rect, .. } => Some(rect.bottom()),
                    _ => None,
                })
                .fold(0.0f32, f32::max)
        };
        // (Measured without the moves down to the row's largest top margin, as before them.)
        let lift = |it: &Placed| match it {
            Placed::Lines { path, .. } => row.lifts.iter().find(|(cell, _)| path.0.starts_with(cell)).map_or(0.0, |(_, d)| *d),
            _ => 0.0,
        };
        let unlifted: Vec<Placed> = row
            .items
            .iter()
            .map(|it| {
                let mut it = it.clone();
                it.translate(0.0, -lift(&it));
                it
            })
            .collect();
        let pad = (row.height - bottom(&unlifted)).max(0.0);
        let needed = bottom(&b) + pad;
        if needed > 0.0 && needed < b_height {
            b_height = needed.max(4.0);
            let old_bottom = (row.height - shift).max(4.0);
            for it in &mut b {
                match it {
                    Placed::Fill { rect, .. } | Placed::Cell { rect, .. } => rect.h = rect.h.min((b_height - rect.y).max(0.0)),
                    Placed::Clip { rect, items, .. } if matches!(items.first(), Some(Placed::Image { off: usize::MAX, .. })) => {
                        rect.h = rect.h.min((b_height - rect.y).max(0.0));
                    }
                    Placed::Rule { y0, y1, .. } if (*y0 - *y1).abs() < 0.01 && (*y0 - old_bottom).abs() < 0.02 => {
                        *y0 = b_height;
                        *y1 = b_height;
                    }
                    Placed::Rule { y0, y1, .. } => {
                        *y0 = y0.min(b_height);
                        *y1 = y1.min(b_height);
                    }
                    _ => {}
                }
            }
        }
    }
    Some((
        RowLayout {
            height: cut,
            items: a,
            // Every merge in the row runs on from this part, those ending in the row too.
            merge: MergeEdges {
                top: row.merge.top.clone(),
                end: rules_at(&row.merge.end, cut),
                spans: [row.merge.spans.as_slice(), &row.merge.ends].concat(),
                ends: Vec::new(),
            },
            ..RowLayout::default()
        },
        RowLayout {
            height: b_height,
            items: b,
            merge: MergeEdges {
                top: grown(&row.merge.top, b_height - row.height),
                end: rules_at(&row.merge.end, b_height),
                spans: row.merge.spans.clone(),
                ends: row.merge.ends.clone(),
            },
            ..RowLayout::default()
        },
    ))
}

/// The parts of `r` above `cut` and below it, the latter moved up by `shift` (onto the
/// continuation of a row split at `cut`).
fn split_rect(r: Rect, cut: f32, shift: f32) -> (Option<Rect>, Option<Rect>) {
    let above = (r.y < cut).then(|| Rect::new(r.x, r.y, r.w, (r.bottom().min(cut) - r.y).max(0.0)));
    let top = (r.y - shift).max(0.0);
    let below = (r.bottom() > cut).then(|| Rect::new(r.x, top, r.w, (r.bottom() - shift - top).max(0.0)));
    (above, below)
}

/// The table style's text formatting in `region`.
fn region_text(st: &TableStyleProps, region: Region) -> CellText {
    let mut para = st.para.clone();
    if !st.parts.aligns.is_empty() {
        para.align = region.parts().filter_map(|p| st.parts.aligns.get(p)).last().copied().or(para.align);
    }
    CellText { para, chr: doc4me_doc::styles::region_chr(st, region) }
}

/// The table's spacing between cells (`w:tblCellSpacing`), its own or its style's, points: 0 without, capped.
fn cell_spacing(t: &Table, style: Option<&TableStyleProps>) -> f32 {
    t.props.cell_spacing.or(style.and_then(|s| s.parts.cell_spacing)).filter(|v| v.is_finite()).map_or(0.0, |v| v.clamp(0.0, 72.0))
}

/// Cell margins with the spacing between cells added on every side: Word insets each cell by
/// the spacing within its grid slot (zenodo-036: rows 0.75 pt × 2 taller, a column's text 1.5 pt
/// further in, autofit columns 1.5 pt wider, as Word's PDF draws them).
fn spaced(m: [f32; 4], spacing: f32) -> [f32; 4] {
    if spacing <= 0.0 { m } else { m.map(|v| v + spacing) }
}

/// The grid columns `row` leaves empty before its first cell and after its last one (which ends
/// at grid column `end`) when it gives their width (`w:wBefore`, `w:wAfter`): (first column,
/// columns, width in points). Column widths make room for them like for an empty cell.
fn row_gaps(row: &doc4me_doc::Row, end: usize) -> impl Iterator<Item = (usize, usize, f32)> {
    let p = &row.props;
    let columns = |n: u32| n.min(doc4me_doc::table::MAX_COLS as u32) as usize;
    [(0, columns(p.grid_before), p.w_before), (end, columns(p.grid_after), p.w_after)]
        .into_iter()
        .filter(|&(_, n, _)| n > 0)
        .filter_map(|(g, n, w)| w.filter(|w| w.is_finite() && *w > 0.0).map(|w| (g, n, w.min(1584.0))))
}

/// Each column's narrowest and widest content, cell margins included, and whether any cell holds
/// something. `at` is the body path of the table, for the page numbers its cells' fields show
/// ([`super::with_cell_pages`]).
fn column_content(ctx: &mut Ctx, t: &Table, style: Option<&TableStyleProps>, depth: usize, at: Option<&[u32]>) -> (Vec<(f32, f32)>, bool) {
    let at = at.filter(|_| !ctx.cell_pages.is_empty());
    let margins_def = default_margins(t, style);
    let mut cols = vec![(0.0f32, 0.0f32); t.cols().max(1)];
    let mut spanning = Vec::new();
    let mut any = false;
    for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.props.grid_before.min(doc4me_doc::table::MAX_COLS as u32) as usize;
        for (ci, cell) in row.cells.iter().enumerate() {
            let span = cell.span();
            // Turned text runs along the cell's height: its line length doesn't widen the column
            // (zenodo-049's 32 pt "INDICE" column of btLr text stays 32 pt wide in Word's PDF), as in
            // `measure_table_columns`.
            if cell.props.vmerge != VMerge::Continue && !cell.props.text_direction.is_turned() {
                let text = style.map(|st| region_text(st, region_of(t, style, ri, g, cell.span(), cols.len())));
                let cell_at = at.map(|a| [a, &[ri as u32, ci as u32]].concat());
                let (lo, hi) = blocks_content(ctx, &cell.blocks, text.as_ref(), depth, cell_at.as_deref());
                any |= hi > 0.0;
                let m = spaced(cell.props.resolved_margins(margins_def), cell_spacing(t, style));
                let need = (lo + m[1] + m[3], hi + m[1] + m[3]);
                match cols.get_mut(g) {
                    Some(col) if span == 1 => *col = (col.0.max(need.0), col.1.max(need.1)),
                    _ => spanning.push((g, span, need)),
                }
            }
            g += span;
        }
        spanning.extend(row_gaps(row, g).map(|(g, span, w)| (g, span, (w, w))));
    }
    // The grid's width once: counting it walks every row, and there can be a spanning cell in each.
    let ncols = t.cols();
    for (g, span, need) in spanning {
        let Some(cs) = cols.get_mut(g..g.saturating_add(span).min(ncols)) else { continue };
        let n = cs.len().max(1) as f32;
        let (have_lo, have_hi) = cs.iter().fold((0.0, 0.0), |(l, h), c| (l + c.0, h + c.1));
        for c in cs {
            c.0 += (need.0 - have_lo).max(0.0) / n;
            c.1 += (need.1 - have_hi).max(0.0) / n;
        }
    }
    (cols, any)
}

/// The narrowest and widest a block list can be laid out.
fn blocks_content(ctx: &mut Ctx, blocks: &Blocks, text: Option<&CellText>, depth: usize, at: Option<&[u32]>) -> (f32, f32) {
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    for (i, b) in blocks.iter().enumerate() {
        let here = at.map(|a| [a, &[i as u32]].concat());
        let (l, h) = match &**b {
            Block::Para(p) if empty_unnumbered(p, ctx.doc) => (0.0, 0.0),
            Block::Para(p) => {
                let label = list_level(ctx, p).map(|l| (String::new(), l));
                para_content(&super::with_cell_pages(ctx, here.as_deref(), |ctx| ctx.para_labelled(p, UNBOUNDED, text, &[], label)))
            }
            // A nested table: its fixed width, else its columns' but at least its preferred width
            // (its own, else its grid's when it has preferred widths at all).
            Block::Table(nt) if depth < 8 => {
                let grid = if is_automatic(nt) { 0.0 } else { nested_grid_width(nt) };
                let width = nt.props.width.filter(|w| w.is_finite()).unwrap_or(grid).clamp(0.0, UNBOUNDED);
                if nt.props.fixed && width > 0.0 {
                    (width, width)
                } else {
                    let style = table_style(ctx, nt);
                    let (cols, any) = column_content(ctx, nt, style.as_ref(), depth + 1, here.as_deref());
                    let (l, h) = cols.iter().filter(|_| any).fold((0.0, 0.0), |(l, h), c| (l + c.0, h + c.1));
                    // Its preferred width is what it would like, not the least it needs: Word
                    // keeps zenodo-157's 453.05 pt page-frame cell, whose 444 pt nested table
                    // (8880 twips) is wider than the 442.25 pt inside it, at its grid instead of
                    // widening it to the margins.
                    (l, width.max(h))
                }
            }
            Block::Table(_) => (0.0, 0.0),
        };
        lo = lo.max(l);
        hi = hi.max(h);
    }
    (lo, hi)
}

/// The list level `p` is in, for its indents (without counting it: measuring isn't laying out).
fn list_level(ctx: &Ctx, p: &Paragraph) -> Option<doc4me_doc::numbering::Level> {
    let n = p.props.numbering.or_else(|| ctx.doc.styles.resolve_para(&p.props).numbering).filter(|n| n.num != 0)?;
    ctx.doc.numbering.level(n.num, n.level).cloned()
}

/// A width to lay a paragraph out in so that only its own line breaks end lines.
const UNBOUNDED: f32 = 100_000.0;

/// A paragraph's longest word and longest line (between line breaks), indents included.
fn para_content(pl: &ParaLayout) -> (f32, f32) {
    let indents = pl.rp.indent_left.max(0.0) + pl.rp.indent_right.max(0.0) + pl.rp.indent_first.max(0.0);
    let (mut word, mut line, mut spaces) = (0.0f32, 0.0f32, 0.0f32);
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    for c in &pl.clusters {
        let adv = if c.adv.is_finite() { c.adv.clamp(0.0, UNBOUNDED) } else { 0.0 };
        match c.kind {
            ClKind::Space => {
                lo = lo.max(word);
                word = 0.0;
                spaces += adv;
            }
            ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak => {
                lo = lo.max(word);
                hi = hi.max(line);
                (word, line, spaces) = (0.0, 0.0, 0.0);
            }
            _ => {
                word += adv;
                line += spaces + adv;
                spaces = 0.0;
                if c.break_after {
                    lo = lo.max(word);
                    word = 0.0;
                }
            }
        }
    }
    (lo.max(word) + indents, hi.max(line) + indents)
}

/// Whether nothing in `t` asks for a width (its own or any cell's): its columns then follow
/// their content alone.
fn is_automatic(t: &Table) -> bool {
    t.props.width.is_none()
        && t.props.width_pct.is_none()
        && t.rows.iter().all(|r| r.cells.iter().all(|c| c.props.width.is_none() && c.props.width_pct.is_none()))
}

/// The width a nested table's columns come to where its content doesn't size them: its cells'
/// widths where layout takes those over its grid ([`stale_grid_widths`]), else its saved grid's.
fn nested_grid_width(t: &Table) -> f32 {
    let ncols = t.cols();
    let cells = if t.grid.len() == ncols { stale_grid_widths(t, &t.grid) } else { stale_grid_widths(t, &vec![0.0; ncols]) };
    cells.as_ref().unwrap_or(&t.grid).iter().filter(|w| w.is_finite()).map(|w| w.max(0.0)).sum()
}

/// Consistent cell boundaries replace a stale grid without changing its total width
/// ([`stale_grid_widths`] has the tables whose rows change that too).
/// Every boundary must be declared; missing or conflicting preferences keep the grid.
fn apply_cell_widths(t: &Table, grid: &mut [f32]) {
    if let Some(widths) = stale_grid_widths(t, grid) {
        grid.copy_from_slice(&widths);
        return;
    }
    const WIDTH_EPSILON: f32 = 0.01;
    let total: f32 = grid.iter().sum();
    if grid.is_empty() || !total.is_finite() {
        return;
    }
    let mut edges = vec![None; grid.len() + 1];
    edges[0] = Some(0.0);
    edges[grid.len()] = Some(total);
    for row in &t.rows {
        let Some(pct_total) = rounded_pct_total(row, grid.len()) else { return };
        let (mut g, mut x) = (0usize, 0.0f32);
        for cell in &row.cells {
            let width = match (cell.props.width_pct, cell.props.width) {
                (Some(pct), _) => total * pct / pct_total,
                (_, Some(width)) => width,
                _ => return,
            };
            if !width.is_finite() || width <= 0.0 {
                return;
            }
            if cell.props.width_pct.is_some()
                && cell.props.width.is_some_and(|absolute| !absolute.is_finite() || (absolute - width).abs() > WIDTH_EPSILON)
            {
                return;
            }
            g = g.saturating_add(cell.span());
            x += width;
            let Some(edge) = edges.get_mut(g) else { return };
            if !x.is_finite() || edge.is_some_and(|previous: f32| (previous - x).abs() > WIDTH_EPSILON) {
                return;
            }
            if edge.is_none() {
                *edge = Some(x);
            }
        }
        if g != grid.len() {
            return;
        }
    }
    let widths: Option<Vec<f32>> = edges.windows(2).map(|pair| Some(pair[1]? - pair[0]?)).collect();
    if let Some(widths) = widths.filter(|widths| widths.iter().all(|w| *w > 0.0)) {
        grid.copy_from_slice(&widths);
    }
}

// Word retains a complete percentage row rounded down by one OOXML fiftieth-percent unit.
// Normalize that remainder before solving shared boundaries; real conflicts still reject the row.
fn rounded_pct_total(row: &doc4me_doc::Row, columns: usize) -> Option<f32> {
    const PERCENT_TOTAL: f64 = 100.0;
    const OOXML_PCT_UNIT: f64 = 1.0 / 50.0;
    if row.cells.iter().fold(0usize, |n, c| n.saturating_add(c.span())) != columns {
        return Some(PERCENT_TOTAL as f32);
    }
    let total = row.cells.iter().try_fold((0.0, 0.0), |(sum, error), cell| {
        let pct = cell.props.width_pct.filter(|p| p.is_finite() && *p > 0.0)?;
        // Only the representation error of the supplied f32 values may cross the unit bound.
        let step = if pct.next_up().is_finite() { f64::from(pct.next_up()) - f64::from(pct) } else { f64::from(pct) - f64::from(pct.next_down()) };
        Some((sum + f64::from(pct), error + step / 2.0))
    });
    match total {
        Some((sum, error)) if PERCENT_TOTAL - sum > error && PERCENT_TOTAL - sum <= OOXML_PCT_UNIT + error => Some(sum as f32),
        Some((sum, error)) if (PERCENT_TOTAL - sum).abs() > error => None,
        _ => Some(PERCENT_TOTAL as f32),
    }
}

/// An autofit table whose width matches its complete point-width rows but not its grid takes the
/// rows. Because `preferred_grid` fills in equal shares of `avail` when `tblGrid` is missing or
/// has the wrong column count, this also covers tables with no usable grid whose width differs
/// from `avail`: they take their column widths from the cells instead of equal shares. A fixed table
/// without a width of its own is as wide as its rows ask, whatever its grid says.
fn stale_grid_widths(t: &Table, grid: &[f32]) -> Option<Vec<f32>> {
    const WIDTH_EPSILON: f32 = 0.5;
    const EDGE_EPSILON: f32 = 0.01;
    let width = t.props.width.filter(|w| w.is_finite());
    let stale = match width {
        Some(w) => !t.props.fixed && (w - grid.iter().sum::<f32>()).abs() > WIDTH_EPSILON,
        None => t.props.fixed,
    };
    if !stale || t.props.width_pct.is_some() || t.rows.is_empty() {
        return None;
    }
    let mut edges = vec![None; grid.len() + 1];
    edges[0] = Some(0.0);
    for row in &t.rows {
        if row.first_grid() != 0 || row.props.grid_after != 0 {
            return None;
        }
        let (mut g, mut x) = (0usize, 0.0f32);
        for cell in &row.cells {
            x += cell.props.width.filter(|w| w.is_finite() && *w > 0.0 && cell.props.width_pct.is_none())?;
            g = g.saturating_add(cell.span());
            let edge = edges.get_mut(g)?;
            if edge.is_some_and(|previous: f32| (previous - x).abs() > EDGE_EPSILON) {
                return None;
            }
            edge.get_or_insert(x);
        }
        if g != grid.len() {
            return None;
        }
    }
    let total = edges[grid.len()]?;
    if !total.is_finite() || width.is_some_and(|w| (total - w).abs() > WIDTH_EPSILON) {
        return None;
    }
    let widths: Option<Vec<f32>> = edges.windows(2).map(|pair| Some(pair[1]? - pair[0]?)).collect();
    widths.filter(|widths| widths.iter().all(|w| *w > 0.0))
}

/// Word sizes each column by the percentage its cells ask for, whichever rows ask: cells without a
/// preferred width take no part, so a header row of percentages sizes the automatic rows below it.
/// The percentages are shares of the table's width, scaled up when they come short of 100%; past
/// 100% the columns take their shares left to right until the width runs out
/// (`overfull_shares`). A table without a
/// width of its own takes `avail` when autofit and its grid's width when fixed. Where rows ask
/// different percentages of a column it takes the largest. A merged cell's percentage is shared
/// by the columns under it that ask none of their own, in their grid proportions (Word shares it
/// by their content), and makes no column narrower than it asks. Measured in Word. Columns no cell
/// sizes and absolute widths keep the grid.
fn apply_pct_widths(t: &Table, grid: &mut [f32], avail: f32) {
    let mut pcts: Vec<Option<f32>> = vec![None; grid.len()];
    let mut merged: Vec<(usize, usize, f32)> = Vec::new();
    for row in &t.rows {
        let mut g = row.first_grid();
        for cell in &row.cells {
            if cell.props.width.is_some() {
                return;
            }
            if let Some(p) = cell.props.width_pct {
                if !p.is_finite() || p <= 0.0 {
                    return;
                }
                if cell.span() == 1 {
                    let Some(slot) = pcts.get_mut(g) else { return };
                    *slot = Some(slot.map_or(p, |q| q.max(p)));
                } else {
                    merged.push((g, cell.span(), p));
                }
            }
            g = g.saturating_add(cell.span());
        }
    }
    for (g, span, p) in merged {
        let Some(cols) = pcts.get_mut(g..g.saturating_add(span)) else { return };
        let Some(weights) = grid.get(g..g.saturating_add(span)) else { return };
        let own: f32 = cols.iter().flatten().sum();
        let free: f32 = cols.iter().zip(weights).filter(|(c, _)| c.is_none()).map(|(_, w)| *w).sum();
        let rest = (p - own).max(0.0);
        if free > 0.0 {
            for (c, w) in cols.iter_mut().zip(weights) {
                if c.is_none() {
                    *c = Some(rest * w / free);
                }
            }
        } else if own > 0.0 && rest > 0.0 {
            // Every column asks its own, short of the merged cell's: they grow to it together.
            cols.iter_mut().flatten().for_each(|c| *c *= p / own);
        }
    }
    let Some(pcts) = pcts.into_iter().collect::<Option<Vec<f32>>>() else { return };
    if pcts.iter().any(|p| *p <= 0.0) {
        return;
    }
    let sum: f32 = pcts.iter().sum();
    let own_width = t.props.width_pct.is_some_and(|p| p > 0.0) || t.props.width.is_some_and(|w| w > 0.0);
    // A table with its own width is scaled to it afterwards; any positive total will do. A fixed
    // table without one keeps its grid's width.
    let total = if own_width || t.props.fixed { grid.iter().sum() } else { avail };
    if !sum.is_finite() || sum <= 0.0 || !total.is_finite() || total <= 0.0 {
        return;
    }
    if sum <= 100.0 {
        let shares: Vec<f32> = pcts.iter().map(|p| total * (p / sum)).collect();
        // A grid Word wrote from these same percentages is within its rounding of them (whole
        // twips, and percentages in fiftieths): it is kept exactly. Rebuilt, a column could come
        // out a few hundredths of a point narrower and wrap its text differently.
        let rounding = 0.05 + total * 0.0002;
        if grid.iter().zip(&shares).all(|(g, s)| (g - s).abs() <= rounding) {
            return;
        }
        grid.copy_from_slice(&shares);
        return;
    }
    // A grid too narrow for the floor in every column shares its width out instead, so the table
    // keeps it.
    let floor = if t.props.fixed { FIXED_PCT_MIN_COLUMN.min(total / pcts.len() as f32) } else { 0.0 };
    grid.copy_from_slice(&overfull_shares(&pcts, total, floor));
}

/// Over 100%, as Word lays it out: the columns take their shares left to right until the table's
/// width runs out; the column it runs out in takes what is left, and those after it nothing. In an
/// autofit table autofit then widens them to their longest words at the others' expense. In a
/// fixed table they keep `floor` each, their text clipped, and the shares are of what is left
/// once those are set aside.
fn overfull_shares(pcts: &[f32], total: f32, floor: f32) -> Vec<f32> {
    let mut starved = 0;
    loop {
        let room = (total - floor * starved as f32).max(0.0);
        let mut used = 0.0;
        let mut short = 0;
        let widths: Vec<f32> = pcts
            .iter()
            .map(|p| {
                let w = (room * p / 100.0).min(room - used);
                if w < floor || w <= 0.0 {
                    short += 1;
                    return floor;
                }
                used += w;
                w
            })
            .collect();
        // More columns starved than were set aside for: set aside for them and share again.
        if short <= starved || starved >= pcts.len() {
            return widths;
        }
        starved = short;
    }
}

/// The narrowest a fixed table's columns get when the percentages before them fill the table
/// (measured in Word: 2 pt, with or without a table width).
const FIXED_PCT_MIN_COLUMN: f32 = 2.0;

/// Word's autofit for a table whose widths may follow its content (`tblLayout` not fixed).
/// - With no preferred width anywhere (the table's and every cell's automatic) the columns come
///   from their content alone: each its widest line if they all fit in `avail`, else shared out
///   between narrowest and widest in proportion to how much each can give.
/// - Otherwise the grid stands, but no column is narrower than its longest word: the others give up
///   the difference, each in proportion to its room above its own longest word, or in equal widths
///   when the cells give percentages. Where the cells ask for more than the table's own width
///   (`asked`), every column gives up its part of that in proportion too.
fn autofit(grid: &mut [f32], content: &[(f32, f32)], t: &Table, avail: f32, asked: Option<&[f32]>) {
    if grid.len() != content.len() || !avail.is_finite() {
        return;
    }
    if is_automatic(t) {
        let (lo, hi) = content.iter().fold((0.0f32, 0.0f32), |(l, h), c| (l + c.0, h + c.1.max(c.0)));
        // Content that can't fit even at its narrowest (an unbreakable run longer than the room,
        // which Word breaks at the cell's edge) leaves the file's grid as Word laid it out:
        // zenodo-053's questionnaire has a 600-underscore line across all five columns, and its
        // columns keep their 6313 and 678 twip grid in Word's PDF.
        if lo > avail + 0.01 && hi > avail && grid.iter().sum::<f32>() <= avail + 0.01 && t.grid.len() == grid.len() {
            return;
        }
        // A positioned table with turned labels keeps its saved column grid when its content
        // fits. Recomputing from the short upright entries below a label shrinks that column
        // even though the label does not use its width as a line length.
        if t.props.float.is_some()
            && t.grid.len() == grid.len()
            && grid.iter().sum::<f32>() <= avail + 0.01
            && grid.iter().zip(content).all(|(width, required)| *width + 0.01 >= required.0)
            && t.rows.iter().any(|row| row.cells.iter().any(|cell| cell.props.text_direction.is_turned()))
        {
            return;
        }
        let k = if hi <= avail {
            1.0
        } else if lo >= avail || hi - lo < 0.01 {
            0.0
        } else {
            (avail - lo) / (hi - lo)
        };
        for (w, c) in grid.iter_mut().zip(content) {
            *w = (c.0 + (c.1.max(c.0) - c.0) * k).max(4.0);
        }
        return;
    }
    let total: f32 = grid.iter().sum();
    let short: f32 = grid.iter().zip(content).map(|(w, c)| (c.0 - *w).max(0.0)).sum();
    if let Some(asked) = asked.filter(|a| a.len() == grid.len()) {
        grid.copy_from_slice(asked);
    } else if short < 0.01 {
        return;
    } else if t.rows.iter().any(|r| r.cells.iter().any(|c| c.props.width_pct.is_some())) {
        // Columns sized by percentages give equal widths until they reach their own content minimum.
        let mut rooms: Vec<_> = grid.iter().zip(content).map(|(w, c)| *w - c.0).filter(|room| *room > 0.0).collect();
        rooms.sort_by(f32::total_cmp);
        let mut remaining = short;
        let mut share = 0.0;
        for (i, room) in rooms.iter().enumerate() {
            share = remaining / (rooms.len() - i) as f32;
            if share <= *room {
                break;
            }
            remaining -= room;
        }
        for (w, c) in grid.iter_mut().zip(content) {
            *w = if *w < c.0 { c.0 } else { *w - (*w - c.0).min(share) };
        }
        return;
    }
    // What is left beside every column's longest word is shared in proportion to how much wider
    // than that word each column asks to be.
    let room = total - content.iter().map(|c| c.0).sum::<f32>();
    let more: f32 = grid.iter().zip(content).map(|(w, c)| (*w - c.0).max(0.0)).sum();
    let k = if more > 0.0 { (room / more).clamp(0.0, 1.0) } else { 0.0 };
    for (w, c) in grid.iter_mut().zip(content) {
        *w = c.0 + (*w - c.0).max(0.0) * k;
    }
}

#[cfg(test)]
mod width_tests {
    use super::*;

    #[test]
    fn autofit_shares_donor_loss() {
        let mut table = Table::new(1, 4, 260.0);
        table.rows[0].cells.iter_mut().for_each(|c| c.props.width_pct = Some(25.0));
        let mut grid = [30.0, 120.0, 20.0, 90.0];
        let content = [(28.0, 28.0), (40.0, 120.0), (40.0, 40.0), (30.0, 90.0)];
        autofit(&mut grid, &content, &table, 260.0, None);
        assert_eq!(grid, [28.0, 111.0, 40.0, 81.0]);
    }

    #[test]
    fn autofit_exhausts_donors() {
        let table = Table::new(1, 2, 50.0);
        let mut grid = [30.0, 20.0];
        autofit(&mut grid, &[(25.0, 25.0), (40.0, 40.0)], &table, 50.0, None);
        assert_eq!(grid, [25.0, 40.0]);
    }

    #[test]
    fn autofit_keeps_the_grid_when_content_cannot_fit() {
        // zenodo-053: an automatic table whose narrowest content is wider than the room (a long
        // unbreakable underscore line) keeps the grid Word saved.
        let mut table = Table::new(1, 3, 300.0);
        table.props.width = None;
        table.props.width_pct = None;
        for c in table.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
            c.props.width = None;
            c.props.width_pct = None;
        }
        assert!(is_automatic(&table));
        let mut grid = [200.0, 50.0, 50.0];
        autofit(&mut grid, &[(500.0, 700.0), (450.0, 400.0), (450.0, 400.0)], &table, 300.0, None);
        assert_eq!(grid, [200.0, 50.0, 50.0]);
        // Content that fits still decides.
        let mut grid = [200.0, 50.0, 50.0];
        autofit(&mut grid, &[(20.0, 100.0), (10.0, 40.0), (10.0, 40.0)], &table, 300.0, None);
        assert_eq!(grid, [100.0, 40.0, 40.0]);
    }

    #[test]
    fn autofit_keeps_fitting_widths() {
        let table = Table::new(1, 3, 120.0);
        let mut grid = [30.0, 40.0, 50.0];
        autofit(&mut grid, &[(10.0, 10.0), (20.0, 20.0), (30.0, 30.0)], &table, 120.0, None);
        assert_eq!(grid, [30.0, 40.0, 50.0]);
    }

    // #9142: at exactly half a point the grid is not stale, but a complete
    // row is also close enough to replace a grid that is farther out.
    // This tests only the stale-grid branch; consistent cell boundaries are
    // handled by `apply_cell_widths`.
    #[test]
    fn stale_grid_and_row_totals_have_opposite_half_point_boundaries() {
        let mut table = Table::new(1, 2, 200.0);
        table.props.width = Some(200.0);
        for sign in [-1.0, 1.0] {
            for (grid_delta, row_delta, use_row) in [(0.5, 0.0, false), (0.75, 0.5, true), (0.75, 0.75, false)] {
                let grid = [100.0, 100.0 + sign * grid_delta];
                let widths = [80.0, 120.0 + sign * row_delta];
                for (cell, width) in table.rows[0].cells.iter_mut().zip(widths) {
                    cell.props.width = Some(width);
                }
                assert_eq!(stale_grid_widths(&table, &grid).as_deref(), use_row.then_some(widths.as_slice()), "grid {grid:?}, row {widths:?}");
            }
        }
    }
}

#[cfg(test)]
mod cell_look_tests {
    use super::*;

    /// The merge shows the fill of the cell it starts at, whatever its continuing cells carry.
    #[test]
    fn a_continued_cell_shows_the_fill_of_the_cell_it_continues() {
        let doc = doc4me_doc::Document::default();
        let mut t = Table::new(4, 2, 200.0);
        for (r, merge) in [VMerge::Restart, VMerge::Continue, VMerge::Continue].into_iter().enumerate() {
            t.rows[r].cells[1].props.vmerge = merge;
        }
        let (start, below) = (Rgb(0x10, 0x20, 0x30), Rgb(0x40, 0x50, 0x60));
        t.rows[0].cells[1].props.shading = Some(start);
        t.rows[1].cells[1].props.shading = Some(Rgb::WHITE);
        t.rows[3].cells[1].props.shading = Some(below);
        let look = CellLook::new(&doc, &t);
        let fills: Vec<_> = (0..5).map(|r| look.fill(r, 1)).collect();
        assert_eq!(fills, [Some(start), Some(start), Some(start), Some(below), None]);
        t.rows[0].cells[1].props.shading = None;
        assert_eq!(CellLook::new(&doc, &t).fill(2, 1), None);
    }
}
