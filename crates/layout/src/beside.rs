//! Tables in the text beside drawings: which part of the column a run of rows can stand in, and
//! where it has to stop above, and go on below, what is in its way.
//!
//! Ported from WordCraft (`table_flow.rs`), MIT OR Apache-2.0.

use doc4me_doc::para::WrapText;
use doc4me_doc::props::{Border, BorderStyle};

use crate::para::block_spans;
use crate::{AreaKind, Ctx, PageBuilder, Placed, WrapArea, page_wraps, rel_exclusions, table};

/// Limit on the extra fit checks for complex outlines, apart from the rectangular fallback.
const MAX_CONTOUR_PROBES: usize = 16;

/// A part of a table that fits beside what is around it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    /// The table's left edge on the page.
    pub x: f32,
    /// Where its first row starts.
    pub top: f32,
    /// Where it has to end (infinite when nothing below is in its way).
    pub bottom: f32,
}

/// What a part of a table needs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Need {
    /// The height of all that is left of the table (with the header rows repeated above it).
    pub all: f32,
    /// The height of the rows it starts with, which stay together.
    pub first: f32,
    /// How far those paint above their own top.
    pub leading: f32,
}

/// How far a border's round ends reach past the line (both renderers stroke a wave that way, 0.8
/// times its width thick).
fn cap_radius(b: &Border) -> f32 {
    if b.style == BorderStyle::Wave { 0.4 * crate::display::rule_width(b) } else { 0.0 }
}

/// How far a border reaches to each side of its line; `across` is the share of that which counts
/// (a slanted line's).
fn axis_outset(b: &Border, across: f32) -> f32 {
    let width = crate::display::rule_width(b).clamp(0.0, 1584.0);
    let envelope = match b.style {
        BorderStyle::Double => 1.2 * width,
        BorderStyle::Triple => 2.1 * width,
        BorderStyle::Wave => (width * 1.2).max(0.8) / 2.0,
        _ => width / 2.0,
    };
    envelope * across + cap_radius(b)
}

/// The left and right edges of what the table's borders paint, from its left edge.
pub(crate) fn border_bounds(tl: &table::TableLayout) -> (f32, f32) {
    tl.rows
        .iter()
        .flat_map(|r| r.items.iter().chain(&r.merge.top).chain(&r.merge.end))
        .filter_map(|it| match it {
            Placed::Rule { x0, x1, border, .. } if border.is_visible() => {
                let out = if x0 == x1 { axis_outset(border, 1.0) } else { cap_radius(border) };
                Some((x0.min(*x1) - out, x0.max(*x1) + out))
            }
            _ => None,
        })
        .fold((0.0f32, tl.width), |(l, r), (a, b)| (l.min(a), r.max(b)))
}

/// The top and bottom of what an item paints.
fn painted_span(item: &Placed) -> Option<(f32, f32)> {
    match item {
        Placed::Cell { .. } | Placed::Object { .. } => None,
        Placed::Rule { x0, y0, x1, y1, border } => {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx.hypot(dy);
            (length > 0.0 && border.is_visible()).then(|| {
                let out = axis_outset(border, dx.abs() / length);
                (y0.min(*y1) - out, y0.max(*y1) + out)
            })
        }
        Placed::Image { rect, spin, .. }
        | Placed::Shape { rect, spin, .. }
        | Placed::Graphic { rect, spin, .. }
        | Placed::Clip { rect, spin, .. } => {
            let b = spin.bounds(*rect);
            Some((b.y, b.bottom()))
        }
        Placed::Lines { .. } | Placed::Fill { .. } => Some(item.vertical_span()),
    }
}

/// The top and bottom of the text that merged cells starting in the row draw with it, which can
/// reach outside the row (at the top of its merge, before any vertical alignment).
pub(crate) fn merged_span(row: &table::RowLayout) -> (f32, f32) {
    row.merged
        .iter()
        .filter(|m| m.rows > 0)
        .filter_map(|m| Some((row.items.get(m.items.clone())?, if m.turned.is_some() { 0.0 } else { m.dy })))
        .flat_map(|(items, dy)| items.iter().filter_map(painted_span).map(move |(a, b)| (a - dy, b - dy)))
        .fold((0.0f32, 0.0f32), |(top, bottom), (a, b)| (top.min(a), bottom.max(b)))
}

/// Where a part of a table goes from `y` on. `None` when no drawing is in the way or nothing fits
/// (the table then starts below what it meets). A part that goes on in the same column keeps its
/// place across the page (`fixed`); `start`: it is the table's first part.
pub(crate) fn fit(
    ctx: &mut Ctx,
    pb: &PageBuilder,
    (tl, block): (&table::TableLayout, usize),
    need: Need,
    (start_y, fixed): (f32, Option<f32>),
    start: bool,
) -> Option<Part> {
    let left = pb.col_x();
    let right = left + pb.col_w();
    let own = fixed.unwrap_or(left + tl.x);
    // Its own place may reach past the column (an outdent); a place found for it beside a drawing
    // stays inside.
    let (out_l, out_r) = border_bounds(tl);
    let (own_l, own_r) = (own + out_l, own + out_r);
    let bounds = (left.min(own_l), right.max(own_r));
    let bottom = pb.bottom;
    let Need { all, first, leading } = need;
    if ![start_y, own_l, own_r, bottom, all, first, leading].iter().all(|v| v.is_finite()) {
        return None;
    }
    // Below something in the way what the first row paints above it needs room too.
    let clearance_at = |y: f32| if fixed.is_some() || y > start_y { leading.max(0.0) } else { 0.0 };
    let height_at = |y: f32| {
        let c = clearance_at(y);
        (all + c).min((bottom - y).max(first + c)).max(0.01)
    };
    let reaches = |a: &WrapArea| a.0.right() > bounds.0 && a.0.x < bounds.1;
    let hits = |a: &WrapArea, y: f32, height: f32| reaches(a) && a.0.bottom() > y && a.0.y < y + height;
    let drawing = |a: &WrapArea| matches!(a.4, AreaKind::Object | AreaKind::Tight);
    // A drawing anchored after the table, known early because it reaches above its anchor, only
    // moves the table where it already covers the top of its first start: moving rows after that
    // would push the anchor down, and the drawing with it.
    let early = pb.early.get(&pb.pages.len().saturating_sub(1)).map_or(&[][..], Vec::as_slice);
    let applies =
        |i: usize, a: &WrapArea, y: f32| i >= pb.seeded || (start && a.0.y <= y + 0.01) || early.get(i).is_none_or(|(anchor, ..)| *anchor <= block);
    if fixed.is_none() && !pb.excl.iter().enumerate().any(|(i, a)| drawing(a) && applies(i, a, start_y) && hits(a, start_y, height_at(start_y))) {
        return None;
    }

    let page = page_wraps(ctx, pb);
    let n_page = page.areas.len();
    let mut areas: Vec<WrapArea> = Vec::new();
    let mut edges: Option<(Vec<f32>, Vec<f32>)> = None;
    let (mut end_probes, mut start_probes) = (MAX_CONTOUR_PROBES, MAX_CONTOUR_PROBES);
    let mut y = start_y;
    for _ in 0..64 {
        if fixed.is_some() && y >= bottom {
            return None;
        }
        // (`y` only moves down, so areas only join those that apply.)
        let known = areas.len();
        areas.clear();
        areas.extend(page.areas.iter().cloned());
        areas.extend(pb.excl.iter().enumerate().filter(|(i, a)| applies(*i, a, y)).map(|(_, a)| a.clone()));
        if areas.len() != known {
            edges = None;
        }
        // What the header and footer put in the body blocks the table's own place as before, and
        // cuts a rectangular hole in the room beside a drawing.
        let (fixed_areas, body) = areas.split_at(n_page.min(areas.len()));
        let in_place = |height: f32| {
            fixed_areas
                .iter()
                .chain(body.iter().filter(|a| !drawing(a)))
                .any(|a| hits(a, y, height) && (a.1 || (a.0.right() > own_l && a.0.x < own_r)))
        };
        let mut exclusions = rel_exclusions(fixed_areas, 0.0, y);
        for e in &mut exclusions {
            e.contour = None;
            e.side = WrapText::BothSides;
        }
        exclusions.extend(rel_exclusions(body, 0.0, y));
        let place = |height: f32| -> Option<f32> {
            if fixed.is_none() && in_place(height) {
                return None;
            }
            let spans = block_spans(&exclusions, height, bounds)?;
            if spans.iter().any(|&(a, b)| a <= own_l + 0.001 && own_r <= b + 0.001) {
                return Some(own);
            }
            if fixed.is_some() {
                return None;
            }
            spans
                .into_iter()
                .filter_map(|(a, b)| {
                    let (lo, hi) = (a.max(left) - out_l, b.min(right) - out_r);
                    (lo <= hi).then(|| own.clamp(lo, hi))
                })
                .min_by(|a, b| (a - own).abs().total_cmp(&(b - own).abs()))
        };
        let height = height_at(y);
        let top = y + clearance_at(y);
        if let Some(x) = place(height) {
            return Some(Part { x, top, bottom: f32::INFINITY });
        }

        // Something further down is in the way of the whole: the rows above it stay here, and it
        // ends this part as the end of a column does.
        let least = (first + clearance_at(y)).min(height);
        if fixed.is_none() && in_place(least) {
            return None;
        }
        let mut ends: Vec<f32> =
            areas.iter().filter(|a| reaches(a) && a.0.y > y && a.0.y - y >= least && a.0.y - y < height).map(|a| a.0.y).collect();
        ends.sort_by(|a, b| b.total_cmp(a));
        ends.dedup();
        let by_box = ends.into_iter().take(256).find_map(|end| place(end - y).map(|x| (x, end)));
        // An outline can start taking the room partway down its box.
        let (cuts, resumes) = edges.get_or_insert_with(|| outline_edges(body, bounds));
        let by_outline = cuts
            .iter()
            .rev()
            .copied()
            .filter(|&cut| cut - y >= least && cut - y < height && by_box.is_none_or(|(_, end)| cut > end))
            .take(end_probes)
            .find_map(|cut| {
                end_probes = end_probes.saturating_sub(1);
                place(cut - y).map(|x| (x, cut))
            });
        if let Some((x, bottom)) = by_outline.or(by_box) {
            return Some(Part { x, top, bottom });
        }

        // Try again from the first edge below which there may be more room.
        let below_box = if fixed.is_some() { areas.as_slice() } else { body }
            .iter()
            .filter(|a| (fixed.is_some() || drawing(a)) && hits(a, y, height))
            .map(|a| a.0.bottom())
            .reduce(f32::min);
        let below_outline = resumes.get(resumes.partition_point(|&e| e <= y)).copied();
        if let Some(e) = below_outline.filter(|&e| start_probes > 0 && below_box.is_some_and(|b| e < b)) {
            start_probes -= 1;
            y = e;
        } else {
            y = below_box?;
        }
    }
    None
}

/// Where parts of a table may end and start again inside the outlines of `body`'s drawings.
fn outline_edges(body: &[WrapArea], (left, right): (f32, f32)) -> (Vec<f32>, Vec<f32>) {
    let (mut cuts, mut resumes): (Vec<f32>, Vec<f32>) = body
        .iter()
        .filter(|a| a.0.right() > left && a.0.x < right)
        .filter_map(|a| a.2.as_deref().map(|c| (a.0, c)))
        .flat_map(|(r, c)| c.band_edges(r.y).map(move |(cut, resume)| ((cut - 0.01).max(r.y), (resume + 0.01).min(r.bottom()))))
        .unzip();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    resumes.sort_by(f32::total_cmp);
    resumes.dedup();
    (cuts, resumes)
}
