//! Table Layout › View Gridlines: the cell edges that have no border, drawn on screen only. The
//! tables of the header or footer being edited show theirs too, so an unruled one can be seen and
//! typed in. (Behaviour from WordCraft.)

use std::collections::HashMap;

use doc4me_doc::StoryRef;
use doc4me_geom::{Point, Rect};
use doc4me_layout::{Page, Placed};

/// A border this near a cell's edge, in points, is drawn on it.
const ON_EDGE: f32 = 0.25;

/// The cells whose edges are outlined on a page: every table's with `all` (the body's, the
/// header's and the footer's), and those of the story `editing`; none that a merge covers.
fn cells(page: &Page, all: bool, editing: Option<StoryRef>) -> impl Iterator<Item = Rect> + '_ {
    let body = if all { page.items.as_slice() } else { &[] };
    body.iter().chain(&page.header).chain(&page.footer).filter_map(move |it| match it {
        Placed::Cell { rect, covered: false, story, .. } if all || Some(*story) == editing => Some(*rect),
        _ => None,
    })
}

/// The borders printed along one line: horizontal or not, and where it runs in quarter points.
type Borders = HashMap<(bool, i64), Vec<(f32, f32, f32)>>;

fn quarter(at: f32) -> i64 {
    (at * 4.0).round() as i64
}

/// Each visible straight border on the page, by the line it runs along: where it runs, and from
/// where to where.
fn borders(page: &Page, all: bool) -> Borders {
    let body = if all { page.items.as_slice() } else { &[] };
    let mut out = Borders::new();
    for it in body.iter().chain(&page.header).chain(&page.footer) {
        let Placed::Rule { x0, y0, x1, y1, border } = it else { continue };
        if !border.is_visible() {
            continue;
        }
        let horizontal = (y0 - y1).abs() <= ON_EDGE;
        let (at, other, from, to) = if horizontal { (*y0, *y1, *x0, *x1) } else { (*x0, *x1, *y0, *y1) };
        if at.is_finite() && (at - other).abs() <= ON_EDGE {
            out.entry((horizontal, quarter(at))).or_default().push((at, from.min(to), from.max(to)));
        }
    }
    out
}

/// The spans of the line at `at` that a border covers, in order and apart from each other.
fn covered(borders: &Borders, horizontal: bool, at: f32) -> Vec<(f32, f32)> {
    let k = quarter(at);
    let mut on: Vec<(f32, f32)> = [k.saturating_sub(1), k, k.saturating_add(1)]
        .iter()
        .filter_map(|k| borders.get(&(horizontal, *k)))
        .flatten()
        .filter(|(line, ..)| (line - at).abs() <= ON_EDGE)
        .map(|&(_, from, to)| (from, to))
        .collect();
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (from, to) in on {
        match out.last_mut() {
            Some(last) if from <= last.1 + ON_EDGE => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// What of `from..to` the spans leave free.
fn free(spans: &[(f32, f32)], from: f32, to: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let mut at = from;
    for &(a, b) in spans.get(spans.partition_point(|s| s.1 < from)..).unwrap_or_default() {
        if at >= to {
            break;
        }
        if a > at + ON_EDGE {
            out.push((at, a.min(to)));
        }
        at = at.max(b);
    }
    if at + ON_EDGE < to {
        out.push((at, to));
    }
    out
}

/// The gridlines of a page in document points: the parts of the cells' edges without a border.
/// Over a border they would tint it and make its lines look uneven.
pub(crate) fn segments(page: &Page, all: bool, editing: Option<StoryRef>) -> Vec<(Point, Point)> {
    let borders = borders(page, all);
    // Cells share their edges, so each line's borders are put in order once.
    let mut lines: HashMap<(bool, u32), Vec<(f32, f32)>> = HashMap::new();
    let mut out = Vec::new();
    for r in cells(page, all, editing) {
        for (horizontal, at, from, to) in
            [(true, r.y, r.x, r.right()), (true, r.bottom(), r.x, r.right()), (false, r.x, r.y, r.bottom()), (false, r.right(), r.y, r.bottom())]
        {
            let spans = lines.entry((horizontal, at.to_bits())).or_insert_with(|| covered(&borders, horizontal, at));
            out.extend(free(spans, from, to).into_iter().map(|(a, b)| {
                if horizontal { (Point { x: a, y: at }, Point { x: b, y: at }) } else { (Point { x: at, y: a }, Point { x: at, y: b }) }
            }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::WordApp;

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default())
    }

    fn count(a: &mut WordApp, all: bool, editing: Option<StoryRef>) -> usize {
        segments(&a.session.layout().pages[0], all, editing).len()
    }

    #[test]
    fn only_edges_without_a_border_show_gridlines() {
        let mut a = app();
        a.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
        assert_eq!(count(&mut a, true, None), 0, "every edge has a border");
        a.run("table.borders", json!({"kind": "none"})).unwrap();
        assert_eq!(count(&mut a, true, None), 6 * 4, "every edge of the six cells");
        assert_eq!(count(&mut a, false, None), 0, "View Gridlines is off");
    }

    /// A header's own table shows its edges while the header is edited, with View Gridlines off.
    #[test]
    fn the_header_being_edited_outlines_its_own_tables() {
        let mut a = app();
        a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
        a.run("table.borders", json!({"kind": "none"})).unwrap();
        a.run("insert.editHeader", json!({})).unwrap();
        a.run("insert.table", json!({"rows": 1, "cols": 2})).unwrap();
        a.run("table.borders", json!({"kind": "none"})).unwrap();
        let header = a.session.sel.focus.story;
        assert_ne!(header, StoryRef::Body);
        assert_eq!(count(&mut a, false, Some(header)), 2 * 4, "the header's cells, not the body's");
        assert_eq!(count(&mut a, true, None), 2 * 4 + 4 * 4);
    }

    #[test]
    fn a_border_along_part_of_an_edge_leaves_the_rest() {
        assert_eq!(free(&[(10.0, 20.0), (30.0, 40.0)], 0.0, 50.0), [(0.0, 10.0), (20.0, 30.0), (40.0, 50.0)]);
        assert_eq!(free(&[(0.0, 100.0)], 10.0, 50.0), []);
        assert_eq!(free(&[(60.0, 70.0)], 10.0, 50.0), [(10.0, 50.0)]);
        assert_eq!(free(&[], 10.0, 10.1), []);
        assert_eq!(free(&[(f32::NAN, 5.0)], 0.0, f32::NAN), []);
    }
}
