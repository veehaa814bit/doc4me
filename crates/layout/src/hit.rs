//! Hit testing and caret geometry.

use std::collections::HashMap;

use doc4me_doc::para::Wrap;
use doc4me_doc::props::TextDirection;
use doc4me_doc::{Document, Path, Pos, StoryRef};
use doc4me_geom::{Point, Rect, Spin};

use crate::para::ParaLayout;
use crate::{DocLayout, Page, Placed};

/// Caret geometry on a page: a bar from (`x`, `top`) to (`x + width`, `top + height`). It is
/// upright (`width` 0) except in turned text (a table cell's text direction), where it lies
/// across the page (`height` 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub page: usize,
    pub x: f32,
    pub top: f32,
    pub height: f32,
    pub width: f32,
}

/// Result of [`DocLayout::visual_step`].
#[derive(Clone, Debug, PartialEq)]
pub enum VisualStep {
    /// The position one visual step away on the same line.
    Moved(Pos),
    /// Already at that visual end of the line: the line's byte range, whether it is the
    /// paragraph's last line, and whether the paragraph reads right to left.
    Edge { start: usize, stop: usize, last_line: bool, rtl: bool },
}

/// One placed line, resolved to page coordinates.
#[derive(Clone, Debug)]
pub struct LineHit<'a> {
    pub story: StoryRef,
    pub path: &'a Path,
    pub para: &'a ParaLayout,
    pub li: usize,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

/// Object positions in one layout, keeping each page they appear on for page-hinted lookups.
/// Built once for a batch of lookups ([`DocLayout::object_index`]); rebuilt when the layout
/// changes.
pub struct ObjectIndex {
    by_pos: HashMap<Pos, Vec<ObjectHit>>,
}

impl ObjectIndex {
    /// Like [`DocLayout::object`]: on `page_hint` if it is there, otherwise its first page.
    pub fn object(&self, pos: &Pos, page_hint: usize) -> Option<&ObjectHit> {
        let hits = self.by_pos.get(pos)?;
        hits.binary_search_by_key(&page_hint, |h| h.page).ok().and_then(|i| hits.get(i)).or_else(|| hits.first())
    }
}

/// A picture, shape or text box as laid out (see [`Placed::Object`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectHit {
    pub page: usize,
    /// Its unrotated frame; `spin` turns it about the centre.
    pub rect: Rect,
    pub spin: doc4me_geom::Spin,
    pub story: StoryRef,
    pub path: Path,
    pub off: usize,
    pub text_box: Option<u32>,
    /// A drawing canvas's member, by its index there, when the hit stands for it alone: the
    /// position is the canvas's, the frame and turn its own. The app sets it; hits here are whole
    /// objects.
    pub member: Option<usize>,
    pub wrap: Wrap,
    /// Where column- and paragraph-relative offsets start (see [`Placed::Object`]).
    pub origin: Point,
}

impl ObjectHit {
    /// The object's position (its U+FFFC).
    pub fn pos(&self) -> Pos {
        Pos { story: self.story, path: self.path.clone(), off: self.off }
    }
    pub fn floating(&self) -> bool {
        self.wrap != Wrap::Inline
    }
    pub fn behind(&self) -> bool {
        self.wrap == Wrap::BehindText
    }
    /// Page point (`x`, `y`) in the object's own unrotated frame (the point itself unrotated).
    pub fn unspin(&self, x: f32, y: f32) -> Point {
        let (cx, cy) = (self.rect.x + self.rect.w / 2.0, self.rect.y + self.rect.h / 2.0);
        let (u, v) = self.spin.unapply(cx, cy, x, y);
        Point::new(u, v)
    }
    /// The page area it covers: its frame's rotated bounds.
    pub fn bounds(&self) -> Rect {
        self.spin.bounds(self.rect)
    }
}

/// A page's objects (not its header's or footer's), topmost first.
fn objects(page: &Page, index: usize) -> impl Iterator<Item = ObjectHit> + '_ {
    objects_in(&page.items, index)
}

/// A page's objects including its header's and footer's.
fn all_objects(page: &Page, index: usize) -> impl Iterator<Item = ObjectHit> + '_ {
    objects_in(&page.items, index).chain(objects_in(&page.header, index)).chain(objects_in(&page.footer, index))
}

fn objects_in(items: &[Placed], index: usize) -> impl Iterator<Item = ObjectHit> + '_ {
    items.iter().rev().filter_map(move |it| match it {
        Placed::Object { rect, spin, story, path, off, text_box, wrap, origin, .. } => Some(ObjectHit {
            page: index,
            rect: *rect,
            spin: *spin,
            story: *story,
            path: path.clone(),
            off: *off,
            text_box: *text_box,
            member: None,
            wrap: *wrap,
            origin: *origin,
        }),
        _ => None,
    })
}

/// A text box inside a group, on the page: the group's place (`story`, `path`, `off`), the box's
/// upright page frame and the story it shows.
struct GroupBox<'a> {
    story: StoryRef,
    path: &'a Path,
    off: usize,
    rect: Rect,
    part: u32,
}

/// The text boxes of the groups among `items`, topmost first (as [`objects_in`]).
fn group_boxes_in(items: &[Placed]) -> impl Iterator<Item = GroupBox<'_>> + '_ {
    items.iter().rev().flat_map(|it| {
        let boxes = match it {
            Placed::Object { rect, story, path, off, group_boxes, .. } => Some((rect, story, path, off, group_boxes)),
            _ => None,
        };
        boxes.into_iter().flat_map(|(rect, story, path, off, group_boxes)| {
            group_boxes.iter().rev().map(move |(r, part)| GroupBox {
                story: *story,
                path,
                off: *off,
                rect: Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h),
                part: *part,
            })
        })
    })
}

/// The story of the text (not a text box's) near (x, y): body, footnotes, endnotes.
fn text_at(p: &Page, index: usize, x: f32, y: f32) -> Option<StoryRef> {
    let boxes: Vec<StoryRef> = objects(p, index).filter_map(|o| o.text_box.map(StoryRef::Part)).collect();
    p.items.iter().flat_map(visible_items).find_map(|it| match it {
        Placed::Lines { story, .. } if boxes.contains(story) || *story == crate::DECOR_STORY => None,
        Placed::Lines { story, .. } if it.turned_bounds().is_some() => {
            it.turned_bounds().filter(|r| r.expand(2.0).contains(Point::new(x, y))).map(|_| *story)
        }
        Placed::Lines { story, para, l0, l1, x: lx, y: ly, .. } => {
            let first = para.lines.get(*l0)?;
            let last = para.lines.get(l1.checked_sub(1)?)?;
            let bottom = ly + last.top + last.height - first.top;
            (y >= *ly - 2.0 && y <= bottom + 2.0 && x >= *lx - 40.0 && x <= lx + last.right + 40.0).then_some(*story)
        }
        _ => None,
    })
}

/// The pieces of story `story`'s paragraphs on each page, by paragraph, for the pages looked at
/// so far ([`DocLayout::pieces_in`]).
struct PartPages<'a> {
    story: StoryRef,
    pages: HashMap<usize, HashMap<&'a Path, Vec<&'a Placed>>>,
    /// The first page that shows each paragraph, made the first time one is asked for, in one walk
    /// of the pages.
    first: Option<HashMap<&'a Path, usize>>,
}

impl<'a> PartPages<'a> {
    fn new(story: StoryRef) -> Self {
        PartPages { story, pages: HashMap::new(), first: None }
    }

    /// The first page of `lay` that shows a piece of the paragraph at `path`.
    fn first_page(&mut self, lay: &'a DocLayout, path: &Path) -> Option<usize> {
        let story = self.story;
        let first = self.first.get_or_insert_with(|| {
            let mut first: HashMap<&'a Path, usize> = HashMap::new();
            for (pi, p) in lay.pages.iter().enumerate() {
                for it in items_of(p, story) {
                    if let Placed::Lines { story: s, path, .. } = it
                        && *s == story
                    {
                        first.entry(path).or_insert(pi);
                    }
                }
            }
            first
        });
        first.get(path).copied()
    }

    /// The pieces of the paragraph at `path` on page `pi` of `lay`, as [`DocLayout::pieces_on`]
    /// gives them.
    fn on(&mut self, lay: &'a DocLayout, pi: usize, path: &Path) -> Vec<(usize, &'a Placed)> {
        let Some(p) = lay.pages.get(pi) else { return Vec::new() };
        let story = self.story;
        let index = self.pages.entry(pi).or_insert_with(|| {
            let mut index: HashMap<&'a Path, Vec<&'a Placed>> = HashMap::new();
            for it in items_of(p, story) {
                if let Placed::Lines { story: s, path, .. } = it
                    && *s == story
                {
                    index.entry(path).or_default().push(it);
                }
            }
            index
        });
        index.get(path).map(|v| v.iter().map(|it| (pi, *it)).collect()).unwrap_or_default()
    }
}

fn items_of(page: &Page, story: StoryRef) -> Box<dyn Iterator<Item = &Placed> + '_> {
    let items: Box<dyn Iterator<Item = &Placed>> = match story {
        StoryRef::Body => Box::new(page.items.iter()),
        // Headers and footers, and the text boxes in them, are drawn with the page's header and
        // footer; everything else is in its items.
        StoryRef::Part(_) => Box::new(page.header.iter().chain(page.footer.iter()).chain(page.items.iter())),
    };
    Box::new(items.flat_map(visible_items))
}

/// A cut table cell can contain turned text inside a clip. Its visible lines can still be edited.
pub(super) fn visible_items(item: &Placed) -> impl Iterator<Item = &Placed> {
    let (items, clip) = match item {
        Placed::Clip { rect, spin, items } if spin.is_identity() => (items.as_slice(), Some(rect)),
        _ => (std::slice::from_ref(item), None),
    };
    items.iter().filter(move |it| clip.is_none_or(|rect| it.turned_bounds().is_some_and(|bounds| bounds.intersects(rect))))
}

/// Whether header/footer part `id` has text near (x, y) on the page (its header or footer
/// lines). Used so an object behind the header text is only grabbed where there's no text,
/// mirroring `text_at` for the body.
fn hf_text_at(p: &Page, id: u32, x: f32, y: f32) -> bool {
    let story = StoryRef::Part(id);
    p.header
        .iter()
        .chain(p.footer.iter())
        .filter_map(|it| match it {
            Placed::Lines { story: s, para, l0, l1, x: lx, y: ly, .. } if *s == story => Some((para, l0, l1, lx, ly)),
            _ => None,
        })
        .any(|(para, l0, l1, lx, ly)| {
            let Some(first) = para.lines.get(*l0) else { return false };
            // Each line has its own band and extent: lines beside a float are shorter than the
            // ones above them, and a click on a long line past a short one's end is still text.
            (*l0..*l1).filter_map(|li| para.lines.get(li)).any(|l| {
                let top = ly + l.top - first.top;
                y >= top - 2.0 && y <= top + l.height + 2.0 && x >= lx + l.left - 40.0 && x <= lx + l.right + 40.0
            })
        })
}

/// Every upright line on a page that belongs to `story` (body, or a header/footer part).
/// Turned lines (see [`turned_hit`]) are left out.
pub fn page_lines(page: &Page, story: StoryRef) -> Vec<LineHit<'_>> {
    let mut v = Vec::new();
    for it in items_of(page, story) {
        if let Placed::Lines { story: s, path, para, l0, l1, x, y, turn } = it {
            if *s != story || turn.is_turned() {
                continue;
            }
            let Some(first) = para.lines.get(*l0) else { continue };
            for li in *l0..*l1 {
                let Some(l) = para.lines.get(li) else { continue };
                let top = y + (l.top - first.top);
                v.push(LineHit { story: *s, path, para, li, x: *x, top, bottom: top + l.height, left: x + l.left, right: x + l.right });
            }
        }
    }
    // A paragraph going on from the last line of one whose mark is hidden shares that line: the
    // first one's part of it ends where the second one's text starts.
    let joins: Vec<(f32, f32, f32)> = v.iter().filter(|l| l.para.shares_line() && l.li == 0).map(|l| (l.top, l.bottom, l.left)).collect();
    for (top, bottom, left) in joins {
        for l in v.iter_mut().filter(|l| l.top < bottom && top < l.bottom && l.left < left && left < l.right) {
            l.right = left;
        }
    }
    v
}

/// The position in turned text (a table cell's text direction) of `story` under page point
/// (x, y), if there is turned text there in a paragraph `skip` doesn't leave out.
fn turned_hit(page: &Page, story: StoryRef, x: f32, y: f32, skip: &dyn Fn(&Path) -> bool) -> Option<Pos> {
    items_of(page, story).find_map(|it| {
        let Placed::Lines { story: s, path, para, l0, l1, x: ox, y: oy, turn } = it else { return None };
        if *s != story || skip(path) || !it.turned_bounds()?.expand(2.0).contains(Point::new(x, y)) {
            return None;
        }
        let (u, v) = crate::unturn_point(*turn, *ox, *oy, x, y);
        let first = para.lines.get(*l0)?;
        // The line across whose band v falls, else the nearest.
        let li = (*l0..*l1)
            .filter_map(|li| para.lines.get(li).map(|l| (li, l.top - first.top, l.height)))
            .min_by(|a, b| band_dist(v, a.1, a.2).total_cmp(&band_dist(v, b.1, b.2)))?
            .0;
        Some(Pos { story: *s, path: path.clone(), off: para.off_at_x(li, u) })
    })
}

/// The position in the turned text of `story` nearest to page point (x, y), wherever it is, in a
/// paragraph `skip` doesn't leave out.
fn nearest_turned(page: &Page, story: StoryRef, x: f32, y: f32, skip: &dyn Fn(&Path) -> bool) -> Option<Pos> {
    let dist = |r: Rect| band_dist(x, r.x, r.w).hypot(band_dist(y, r.y, r.h));
    let it = items_of(page, story)
        .filter(|it| matches!(it, Placed::Lines { story: s, path, .. } if *s == story && !skip(path)))
        .filter_map(|it| it.turned_bounds().map(|r| (it, dist(r))))
        .min_by(|a, b| a.1.total_cmp(&b.1))?
        .0;
    let Placed::Lines { path, para, l0, l1, x: ox, y: oy, turn, .. } = it else { return None };
    let (u, v) = crate::unturn_point(*turn, *ox, *oy, x, y);
    let first = para.lines.get(*l0)?;
    let li = (*l0..*l1)
        .filter_map(|li| para.lines.get(li).map(|l| (li, l.top - first.top, l.height)))
        .min_by(|a, b| band_dist(v, a.1, a.2).total_cmp(&band_dist(v, b.1, b.2)))?
        .0;
    Some(Pos { story, path: path.clone(), off: para.off_at_x(li, u) })
}

/// The body line on `page` whose band is nearest height `y` (the leftmost on a tie, so in
/// columns the first column wins); only top-level paragraphs' lines when `top_only`.
fn nearest_line_at<'a>(page: &'a Page, y: f32, top_only: bool) -> Option<LineHit<'a>> {
    page_lines(page, StoryRef::Body)
        .into_iter()
        .filter(|l| !top_only || l.path.0.len() <= 1)
        .min_by(|a, b| band_dist(y, a.top, a.bottom - a.top).total_cmp(&band_dist(y, b.top, b.bottom - b.top)).then(a.left.total_cmp(&b.left)))
}

/// Whether line `l` is above (`dir < 0`) or below the caret `c`: past the caret's middle, and
/// not the caret's own line.
fn beyond(l: &LineHit, c: &Caret, dir: i32) -> bool {
    let (mid, cur_mid) = ((l.top + l.bottom) / 2.0, c.top + c.height / 2.0);
    if dir < 0 { mid < cur_mid - 1.0 && l.bottom <= cur_mid } else { mid > cur_mid + 1.0 && l.top >= cur_mid }
}

/// Of `lines`, the one nearest the caret moving up (`dir < 0`) or down: the lowest above it or
/// the highest below it.
fn nearest<'a, 'b>(lines: &[&'b LineHit<'a>], dir: i32) -> Option<&'b LineHit<'a>> {
    if dir < 0 { lines.iter().copied().max_by(|a, b| a.top.total_cmp(&b.top)) } else { lines.iter().copied().min_by(|a, b| a.top.total_cmp(&b.top)) }
}

/// The line of `lines` to go to: of the nearest one and the lines of the other cells in its table
/// row, the one across page x `gx` (else the one horizontally nearest it), on a tie the nearer.
fn in_row<'a, 'b>(lines: &[&'b LineHit<'a>], gx: f32, dir: i32) -> Option<&'b LineHit<'a>> {
    let n = nearest(lines, dir)?;
    let off = |l: &LineHit| (l.left - gx).max(gx - l.right).max(0.0);
    lines
        .iter()
        .copied()
        .filter(|l| (l.path == n.path && l.li == n.li) || beside(n.path, l.path))
        .min_by(|a, b| off(a).total_cmp(&off(b)).then(if dir < 0 { b.top.total_cmp(&a.top) } else { a.top.total_cmp(&b.top) }))
}

/// Whether paragraph `l` comes between paragraphs `a` and `b` (either way round) in document
/// order, not in another cell of a table row either of them is in (that stands beside it).
fn between(a: &Path, b: &Path, l: &Path) -> bool {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    lo < l && l < hi && !beside(a, l) && !beside(b, l)
}

/// Whether paragraph `l` is in another cell of the table row paragraph `p` is in: where their
/// paths part is a cell index (`[block, row, cell, block, …]`).
fn beside(p: &Path, l: &Path) -> bool {
    p.0.iter().zip(&l.0).position(|(x, y)| x != y).is_some_and(|i| i % 3 == 2)
}

/// Each floating body table on `page` with the area its cells cover there.
fn float_table_areas(page: &Page) -> Vec<(&Path, Rect)> {
    page.float_tables
        .iter()
        .filter_map(|t| {
            page.items
                .iter()
                .filter_map(|it| match it {
                    Placed::Cell { rect, table, story: StoryRef::Body, .. } if table == t => Some(*rect),
                    _ => None,
                })
                .reduce(|a, b| a.union(&b))
                .map(|r| (t, r))
        })
        .collect()
}

/// The topmost uncovered table cell in `story` under `(x, y)` on `page`.
fn story_cell_at(page: &Page, story: StoryRef, x: f32, y: f32) -> Option<(&Path, usize, usize)> {
    let pt = Point::new(x, y);
    items_of(page, story)
        .filter_map(|it| match it {
            Placed::Cell { rect, table, row, cell, story: s, covered: false, .. } if *s == story && rect.contains(pt) => Some((table, *row, *cell)),
            _ => None,
        })
        // Nested tables emit their cells before the enclosing cell, so prefer the deepest match
        // and keep the last (topmost) cell on ties at the same nesting level.
        .max_by_key(|(table, _, _)| table.0.len())
}

/// How far `v` is outside the band `top..top + h`.
fn band_dist(v: f32, top: f32, h: f32) -> f32 {
    if v < top {
        top - v
    } else if v > top + h {
        v - top - h
    } else {
        0.0
    }
}

impl DocLayout {
    /// How story `story`'s text is turned with its text box around (`x`, `y`) on `page`, a point of
    /// the text as laid out (unturned): the turn and its centre. `None` for text that isn't turned.
    pub fn text_turn(&self, page: usize, story: StoryRef, x: f32, y: f32) -> Option<(f32, f32, Spin)> {
        let StoryRef::Part(id) = story else { return None };
        let p = self.pages.get(page)?;
        [&p.items, &p.header, &p.footer].into_iter().find_map(|items| {
            let frames = crate::display::text_frames(items);
            let (_, r, spin) = frames.get(crate::display::frame_near(&frames, id, x, y)?)?;
            (!spin.is_identity()).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0, *spin))
        })
    }

    /// Where the point (`x`, `y`) of `page` is in story `story`'s text as laid out: turned back when
    /// the text box it is in is turned.
    pub fn unturned(&self, page: usize, x: f32, y: f32, story: StoryRef) -> (f32, f32) {
        let StoryRef::Part(id) = story else { return (x, y) };
        let Some(p) = self.pages.get(page) else { return (x, y) };
        // Of linked boxes, the one the point is on (or nearest) as it is drawn.
        let away = |r: &Rect, spin: &Spin| {
            let (px, py) = spin.unapply(r.x + r.w / 2.0, r.y + r.h / 2.0, x, y);
            (band_dist(px, r.x, r.w).hypot(band_dist(py, r.y, r.h)), (px, py))
        };
        [&p.items, &p.header, &p.footer]
            .into_iter()
            .flat_map(|items| crate::display::text_frames(items))
            .filter(|(s, ..)| *s == id)
            .map(|(_, r, spin)| away(&r, &spin))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or((x, y), |(_, at)| at)
    }

    /// [`DocLayout::hit`] for a point of the page as it is drawn, such as a click: text turned with
    /// its text box is found where it shows.
    pub fn hit_drawn(&self, page: usize, x: f32, y: f32, story: StoryRef) -> Option<Pos> {
        let (x, y) = self.unturned(page, x, y, story);
        self.hit(page, x, y, story)
    }

    /// The position nearest to (x, y) on `page`, in `story`. The point is in the text as laid out
    /// (see [`DocLayout::hit_drawn`]).
    pub fn hit(&self, page: usize, x: f32, y: f32, story: StoryRef) -> Option<Pos> {
        let p = self.pages.get(page)?;
        // Like Word, a click outside a floating table doesn't land in its cells while there's
        // other text on the page: below one, it goes to the text beside or after it.
        let floats = if story == StoryRef::Body { float_table_areas(p) } else { Vec::new() };
        let away = |path: &Path| floats.iter().any(|(t, r)| path.0.len() > t.0.len() && path.0.starts_with(&t.0) && !r.contains(Point::new(x, y)));
        let cell = story_cell_at(p, story, x, y);
        let in_cell = |path: &Path, table: &Path, row: usize, col: usize| {
            path.0.starts_with(&table.0) && path.0.get(table.0.len()) == Some(&(row as u32)) && path.0.get(table.0.len() + 1) == Some(&(col as u32))
        };
        // Turned cell text takes a click up to 2pt outside it, so outside a floating table too,
        // but a click inside one table cell must never be stolen by a neighbouring cell's text.
        let skip_turned = |path: &Path| away(path) || cell.is_some_and(|(table, row, col)| !in_cell(path, table, row, col));
        if let Some(pos) = turned_hit(p, story, x, y, &skip_turned) {
            return Some(pos);
        }
        let lines = page_lines(p, story);
        let nearest = |a: &&LineHit, b: &&LineHit| score(a, x, y).total_cmp(&score(b, x, y));
        let at = |l: &LineHit| Pos { story: l.story, path: l.path.clone(), off: l.para.off_at_x(l.li, x - l.x) };
        if let Some((table, row, col)) = cell {
            if let Some(best) = lines.iter().filter(|l| in_cell(l.path, table, row, col)).min_by(nearest) {
                return Some(at(best));
            }
            if let Some(pos) = nearest_turned(p, story, x, y, &|path| !in_cell(path, table, row, col)) {
                return Some(pos);
            }
        }
        if lines.is_empty() {
            // A page of turned text (a vertical section): the nearest turned line.
            return nearest_turned(p, story, x, y, &away).or_else(|| nearest_turned(p, story, x, y, &|_: &Path| false));
        }
        if let Some(best) = lines.iter().filter(|l| !away(l.path)).min_by(nearest) {
            return Some(at(best));
        }
        // Only a floating table's upright cells are left: other turned text first, then turned
        // text under the point (the table's too), then the nearest of those cells.
        nearest_turned(p, story, x, y, &away)
            .or_else(|| turned_hit(p, story, x, y, &|_: &Path| false))
            .or_else(|| lines.iter().min_by(nearest).map(at))
    }

    /// The story whose text is under a point (body, footnotes, endnotes, text boxes; not
    /// headers/footers). A text box, on its own or in a group, wins inside its area, except one
    /// behind the text, which only wins where no body text is.
    pub fn story_at(&self, page: usize, x: f32, y: f32) -> Option<StoryRef> {
        let p = self.pages.get(page)?;
        // Topmost first (a group's last member is painted on top).
        let text_box = |behind: bool| {
            p.items.iter().rev().find_map(|it| {
                let Placed::Object { rect, spin, text_box, wrap, group_boxes, .. } = it else { return None };
                if (*wrap == Wrap::BehindText) != behind {
                    return None;
                }
                let (ux, uy) = spin.unapply(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, x, y);
                text_box.filter(|_| rect.contains(Point::new(ux, uy))).or_else(|| {
                    let inside = |r: &Rect| Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h).contains(Point::new(x, y));
                    group_boxes.iter().rev().find(|(r, _)| inside(r)).map(|(_, id)| *id)
                })
            })
        };
        text_box(false).map(StoryRef::Part).or_else(|| text_at(p, page, x, y)).or_else(|| text_box(true).map(StoryRef::Part))
    }

    /// The object a press at (x, y) grabs: a picture or shape anywhere on it, a text box on its
    /// border (within `edge` points either side; inside is its text). Topmost first; objects
    /// behind the text only where there's no text.
    pub fn object_at(&self, page: usize, x: f32, y: f32, edge: f32) -> Option<ObjectHit> {
        self.object_at_in(page, x, y, edge, StoryRef::Body)
    }

    /// The object of `story` a press at (x, y) grabs. Body looks only at the page's own items
    /// (as before); a header/footer part looks only at that part's objects in the page's
    /// header and footer, so a header picture placed over the body never steals body clicks.
    pub fn object_at_in(&self, page: usize, x: f32, y: f32, edge: f32, story: StoryRef) -> Option<ObjectHit> {
        let p = self.pages.get(page)?;
        // A rotated object is grabbed on its rotated shape: the point is taken into its frame.
        let grabs = |o: &ObjectHit| {
            let pt = o.unspin(x, y);
            o.rect.expand(edge).contains(pt) && (o.text_box.is_none() || !o.rect.expand(-edge).contains(pt) || o.rect.w.min(o.rect.h) <= edge * 3.0)
        };
        let cands: Vec<ObjectHit> = match story {
            StoryRef::Body => objects(p, page).collect(),
            StoryRef::Part(_) => all_objects(p, page).filter(|o| o.story == story).collect(),
        };
        let text_here = match story {
            StoryRef::Body => text_at(p, page, x, y).is_some(),
            StoryRef::Part(id) => hf_text_at(p, id, x, y),
        };
        // Inside a text box is its text: a press there grabs nothing, not an object under the box
        // (a form scanned as a picture, with text boxes laid over it to fill in). The same holds
        // among the objects behind the text.
        let inside_text_box = |o: &ObjectHit| o.text_box.is_some() && !grabs(o) && o.rect.contains(o.unspin(x, y));
        // Inside one of a group's text boxes (off its border) is that box's text too.
        let in_group_box = |o: &ObjectHit| {
            [&p.items, &p.header, &p.footer].into_iter().flat_map(|items| group_boxes_in(items)).any(|b| {
                b.story == o.story
                    && *b.path == o.path
                    && b.off == o.off
                    && b.rect.w.min(b.rect.h) > edge * 3.0
                    && b.rect.expand(-edge).contains(Point::new(x, y))
            })
        };
        let topmost = |behind: bool| cands.iter().find(|o| o.behind() == behind && (grabs(o) || inside_text_box(o)));
        match topmost(false) {
            Some(o) if inside_text_box(o) || in_group_box(o) => None,
            Some(o) => Some(o.clone()),
            None if text_here => None,
            None => topmost(true).filter(|o| !inside_text_box(o) && !in_group_box(o)).cloned(),
        }
    }

    /// The text box in the header or footer at (x, y) on `page`.
    pub fn header_footer_text_box_at(&self, page: usize, x: f32, y: f32) -> Option<u32> {
        let p = self.pages.get(page)?;
        objects_in(&p.header, page)
            .chain(objects_in(&p.footer, page))
            .find(|o| o.text_box.is_some() && o.rect.contains(Point::new(x, y)))
            .and_then(|o| o.text_box)
            .or_else(|| group_boxes_in(&p.header).chain(group_boxes_in(&p.footer)).find(|b| b.rect.contains(Point::new(x, y))).map(|b| b.part))
    }

    /// Where the object at `pos` (its U+FFFC) is laid out.
    pub fn object(&self, pos: &Pos, page_hint: usize) -> Option<ObjectHit> {
        self.find_object(page_hint, |o| o.story == pos.story && o.path == pos.path && o.off == pos.off)
    }

    /// Index objects once for repeated [`Self::object`] lookups, preserving their selection
    /// order, including objects repeated on several pages (headers or repeated table rows).
    pub fn object_index(&self) -> ObjectIndex {
        let mut by_pos: HashMap<Pos, Vec<ObjectHit>> = HashMap::new();
        for (i, page) in self.pages.iter().enumerate() {
            for hit in all_objects(page, i) {
                let pos = Pos { story: hit.story, path: hit.path.clone(), off: hit.off };
                let hits = by_pos.entry(pos).or_default();
                // `all_objects` has the same within-page order as `find_object`: first wins.
                if hits.last().is_none_or(|prev| prev.page != i) {
                    hits.push(hit);
                }
            }
        }
        ObjectIndex { by_pos }
    }

    /// Where the text box showing story `part` is laid out.
    pub fn text_box(&self, part: u32, page_hint: usize) -> Option<ObjectHit> {
        self.find_object(page_hint, |o| o.text_box == Some(part))
    }

    /// The story the text box showing `part` sits in (where the box or its group is).
    pub fn text_box_story(&self, part: u32, page_hint: usize) -> Option<StoryRef> {
        self.text_box(part, page_hint).map(|o| o.story).or_else(|| {
            let on = |i: usize| {
                let p = self.pages.get(i)?;
                [&p.items, &p.header, &p.footer].into_iter().flat_map(|items| group_boxes_in(items)).find(|b| b.part == part).map(|b| b.story)
            };
            on(page_hint).or_else(|| (0..self.pages.len()).filter(|i| *i != page_hint).find_map(on))
        })
    }

    /// The first matching object on this page, including its header and footer.
    /// A pointer miss here cannot be a hit on any other page (#7960).
    pub fn find_object_on_page(&self, page: usize, f: impl Fn(&ObjectHit) -> bool) -> Option<ObjectHit> {
        all_objects(self.pages.get(page)?, page).find(f)
    }

    /// The first object matching `f`, looking on `page_hint` first (where the caret is: one page
    /// to scan, not the whole document).
    pub fn find_object(&self, page_hint: usize, f: impl Fn(&ObjectHit) -> bool) -> Option<ObjectHit> {
        let on = |i: usize| self.find_object_on_page(i, &f);
        on(page_hint).or_else(|| (0..self.pages.len()).filter(|i| *i != page_hint).find_map(on))
    }

    /// Which header/footer (if any) is at (x, y) on a page — for double-click editing.
    pub fn header_footer_at(&self, page: usize, y: f32) -> Option<(StoryRef, bool)> {
        let (story, header) = self.header_footer_zone(page, f32::NAN, y)?;
        story.map(|s| (s, header))
    }

    /// Which header or footer zone contains a point on the page. Turned landscape headers run
    /// down the right edge and footers down the left edge, so x decides there.
    pub fn header_footer_zone(&self, page: usize, x: f32, y: f32) -> Option<(Option<StoryRef>, bool)> {
        let p = self.pages.get(page)?;
        if p.hf_turned {
            if !x.is_finite() {
                return None;
            }
            if x > p.body.right() {
                return Some((p.header_story.map(StoryRef::Part), true));
            }
            if x < p.body.x {
                return Some((p.footer_story.map(StoryRef::Part), false));
            }
            return None;
        }
        if !y.is_finite() {
            return None;
        }
        if y < p.body.y {
            return Some((p.header_story.map(StoryRef::Part), true));
        }
        if y > p.body.bottom() {
            return Some((p.footer_story.map(StoryRef::Part), false));
        }
        None
    }

    /// Pieces of a paragraph: (page, item index).
    fn pieces(&self, story: StoryRef, path: &Path, page_hint: usize) -> Vec<(usize, &Placed)> {
        if story == StoryRef::Body {
            return self
                .index
                .get(&(story, path.clone()))
                .map(|v| {
                    v.iter()
                        .filter_map(|(pi, ii)| self.pages.get(*pi).and_then(|p| p.items.get(*ii)).map(|it| (*pi, it)))
                        .flat_map(|(pi, it)| visible_items(it).map(move |it| (pi, it)))
                        .filter(|(_, it)| matches!(it, Placed::Lines { story: s, path: p, .. } if *s == story && p == path))
                        .collect()
                })
                .unwrap_or_default();
        }
        let mut first = || (0..self.pages.len()).find(|pi| !self.pieces_on(*pi, story, path).is_empty());
        self.part_pieces(page_hint, &mut first, &mut |pi| self.pieces_on(pi, story, path))
    }

    /// Pieces of a paragraph of a story part (see [`Self::pieces`]): `on` gives those on a page and
    /// `first` the first page that has any.
    fn part_pieces<'a>(
        &'a self,
        page_hint: usize,
        first: &mut dyn FnMut() -> Option<usize>,
        on: &mut dyn FnMut(usize) -> Vec<(usize, &'a Placed)>,
    ) -> Vec<(usize, &'a Placed)> {
        // Headers/footers repeat: prefer the hinted page, else the first that shows the part.
        let hinted = if page_hint < self.pages.len() { on(page_hint) } else { Vec::new() };
        let start = if hinted.is_empty() { first() } else { Some(page_hint) };
        if let Some(pi) = start {
            let mut found = if hinted.is_empty() { on(pi) } else { hinted };
            if found.is_empty() {
                return found;
            }
            // A note continued over pages has the rest of the paragraph on the pages before or
            // after (a repeated header shows all of it on every page: one page is enough).
            let lines = |v: &[(usize, &Placed)]| {
                v.iter()
                    .filter_map(|(_, it)| if let Placed::Lines { para, l0, l1, .. } = it { Some((*l0, *l1, para.lines.len())) } else { None })
                    .fold((usize::MAX, 0, 0), |(a, b, _), (l0, l1, n)| (a.min(l0), b.max(l1), n))
            };
            let (mut lo, mut hi, n) = lines(&found);
            let mut k = pi;
            while lo > 0 && k > 0 {
                k -= 1;
                let more = on(k);
                if more.is_empty() {
                    break;
                }
                lo = lo.min(lines(&more).0);
                found.extend(more);
            }
            let mut k = pi;
            while hi < n && k + 1 < self.pages.len() {
                k += 1;
                let more = on(k);
                if more.is_empty() {
                    break;
                }
                hi = hi.max(lines(&more).1);
                found.extend(more);
            }
            return found;
        }
        Vec::new()
    }

    /// [`Self::pieces`] for each of many paragraphs of `pages.story`: a part's pieces on a page
    /// are looked up in that page's index, made the first time it is looked at, so a selection
    /// over many header, footer or text box paragraphs walks each page's items once rather than
    /// once for every paragraph.
    fn pieces_in<'a>(&'a self, pages: &mut PartPages<'a>, path: &Path, page_hint: usize) -> Vec<(usize, &'a Placed)> {
        if pages.story == StoryRef::Body {
            return self.pieces(StoryRef::Body, path, page_hint);
        }
        // The index of first pages is made only when the hinted page doesn't show the paragraph.
        let pages = std::cell::RefCell::new(pages);
        self.part_pieces(page_hint, &mut || pages.borrow_mut().first_page(self, path), &mut |pi| pages.borrow_mut().on(self, pi, path))
    }

    /// Pieces of a paragraph of story part `story` on page `pi`.
    fn pieces_on(&self, pi: usize, story: StoryRef, path: &Path) -> Vec<(usize, &Placed)> {
        let Some(p) = self.pages.get(pi) else { return Vec::new() };
        items_of(p, story).filter(|it| matches!(it, Placed::Lines { story: s, path: q, .. } if *s == story && q == path)).map(|it| (pi, it)).collect()
    }

    /// The formatting the paragraph at `pos` is laid out with. Unlike the styles' own answer it has
    /// the list level's indents, indents given in characters as points and, in an ODF document, the
    /// padding beside the text.
    pub fn para_props_at(&self, pos: &Pos, page_hint: usize) -> Option<&doc4me_doc::resolve::ResolvedPara> {
        self.pieces(pos.story, &pos.path, page_hint).into_iter().find_map(|(_, it)| match it {
            Placed::Lines { para, .. } => Some(&para.rp),
            _ => None,
        })
    }

    /// The column the line at `pos` runs in on page `page`: its page x and width, for a paragraph
    /// in the text, a table cell or a text box (none for text turned on its side).
    pub fn para_column_at(&self, pos: &Pos, page: usize) -> Option<(f32, f32)> {
        let p = self.pages.get(page)?;
        // A web page has no height; it mirrors no indents.
        let web = p.h > 1e6;
        self.pieces(pos.story, &pos.path, page).into_iter().filter(|(pi, _)| *pi == page).find_map(|(_, it)| match it {
            Placed::Lines { para, l0, l1, x, turn: TextDirection::Horizontal, .. } if (*l0..*l1).contains(&para.line_of(pos.off)) => {
                Some((*x - crate::mirror_shift(&para.rp, p.number, web), para.width))
            }
            _ => None,
        })
    }

    /// Caret geometry for a position.
    pub fn caret(&self, pos: &Pos) -> Option<Caret> {
        self.caret_on(pos, 0)
    }

    /// The style run text typed at `pos` would take (the character's before it, or at the start
    /// of a paragraph the first character's) and the baseline of its line, on the page. An input
    /// method's composition is drawn with them, as Word draws it in the text's own font and size.
    /// `None` in turned text, whose lines aren't horizontal.
    pub fn typing_run(&self, pos: &Pos, page_hint: usize) -> Option<(crate::para::StyleRun, f32)> {
        self.caret_pieces(pos, page_hint).into_iter().find_map(|(_, it)| {
            let Placed::Lines { para, l0, l1, y, turn, .. } = it else { return None };
            let li = para.line_of(pos.off);
            if !(*l0..*l1).contains(&li) || *turn != TextDirection::Horizontal {
                return None;
            }
            let (first, line) = (para.lines.get(*l0)?, para.lines.get(li)?);
            let at = |off: usize| para.clusters.iter().find(|c| c.start <= off && off < c.end).and_then(|c| para.styles.get(c.style as usize));
            let run = pos.off.checked_sub(1).and_then(at).or_else(|| at(pos.off)).or_else(|| para.styles.first())?;
            Some((run.clone(), y + line.baseline - first.top))
        })
    }

    /// Repeated table headings share a body path and line numbers. Look on the page
    /// that was clicked or paged to first. Keep the other pieces for split paragraphs
    /// and stale hints, and leave the document order used by range selections alone.
    fn caret_pieces(&self, pos: &Pos, page_hint: usize) -> Vec<(usize, &Placed)> {
        let mut pieces = self.pieces(pos.story, &pos.path, page_hint);
        if pos.story == StoryRef::Body
            && pos.path.depth() > 0
            && pieces.len() > 1
            && let Some(i) = pieces.iter().position(|(page, _)| *page == page_hint)
        {
            pieces.rotate_left(i);
        }
        pieces
    }

    pub fn caret_on(&self, pos: &Pos, page_hint: usize) -> Option<Caret> {
        // Hidden with its tracked deletion: the place it closed up to.
        let pos = if pos.story == StoryRef::Body { self.stand_ins.get(&pos.path).unwrap_or(pos) } else { pos };
        for (pi, it) in self.caret_pieces(pos, page_hint) {
            let Placed::Lines { para, l0, l1, x, y, turn, .. } = it else { continue };
            let li = para.line_of(pos.off);
            if li < *l0 || li >= *l1 {
                continue;
            }
            let first = para.lines.get(*l0)?;
            let l = para.lines.get(li)?;
            let cx = para.x_of(li, pos.off)?;
            let cx = para.caret_limit(li).map_or(cx, |m| cx.min(m));
            // In the lines' own frame (turned text turns it onto the page).
            let top = l.top - first.top;
            // Caret spans the text height (ascent + descent), not the full line spacing.
            let (asc, desc) = para.caret_metrics(li);
            let base = top + (l.baseline - l.top);
            let ctop = (base - asc).max(top);
            let r = crate::turn_rect(*turn, *x, *y, Rect::new(cx, ctop, 0.0, (base + desc - ctop).max(4.0)));
            return Some(Caret { page: pi, x: r.x, top: r.y, height: r.h, width: r.w });
        }
        None
    }

    /// The text direction of the lines holding `pos`; `None` for upright (horizontal) text.
    pub fn turn_at(&self, pos: &Pos, page_hint: usize) -> Option<TextDirection> {
        self.pieces(pos.story, &pos.path, page_hint).into_iter().find_map(|(_, it)| match it {
            Placed::Lines { para, l0, l1, turn, .. } if turn.is_turned() && (*l0..*l1).contains(&para.line_of(pos.off)) => Some(*turn),
            _ => None,
        })
    }

    /// In turned text, the position on the next (`next`) or previous line in reading order, at
    /// `goal` along the line (its own frame; `None` keeps the caret's). Returns it with that
    /// along-line coordinate. Only lines of the same flow count (the paragraphs of one story
    /// level or of one table cell, not another cell's). In the body the step crosses page
    /// boundaries, so `None` only at the first/last line of the flow; in any other story (laid
    /// out again on every page) it stops at the first/last line on the page.
    pub fn turned_line(&self, pos: &Pos, goal: Option<f32>, next: bool, page_hint: usize) -> Option<(Pos, f32)> {
        // Only the body flows from page to page: a header, a footer or a text box in one is laid
        // out again on every page, so the adjacent page holds the caret's own lines again.
        let crosses_pages = pos.story == StoryRef::Body;
        let page_lines = |page_idx: usize| -> Vec<(&Path, &std::sync::Arc<ParaLayout>, usize)> {
            let Some(page) = self.pages.get(page_idx) else { return Vec::new() };
            items_of(page, pos.story)
                .filter_map(|it| match it {
                    Placed::Lines { story, path, para, l0, l1, turn, .. }
                        if *story == pos.story && turn.is_turned() && path.parent() == pos.path.parent() =>
                    {
                        Some((path, para, *l0, *l1))
                    }
                    _ => None,
                })
                .flat_map(|(path, para, l0, l1)| (l0..l1).map(move |li| (path, para, li)))
                .collect()
        };
        let c = self.caret_on(pos, page_hint)?;
        let lines = page_lines(c.page);
        let here = lines.iter().position(|(path, para, li)| *path == &pos.path && *li == para.line_of(pos.off))?;
        let adjacent;
        let current = (&pos.path, lines[here].2);
        // A repeated table heading lays out the same paths and line indexes on the adjacent page.
        // Look for a line past the current one in reading order, including another line of this paragraph.
        let (path, para, li) = if next {
            if let Some(t) = lines.get(here + 1) {
                t
            } else {
                adjacent = if crosses_pages { page_lines(c.page + 1) } else { Vec::new() };
                adjacent.iter().find(|(path, _, li)| (*path, *li) > current)?
            }
        } else if let Some(prev) = here.checked_sub(1).and_then(|i| lines.get(i)) {
            prev
        } else {
            adjacent = if crosses_pages { page_lines(c.page.checked_sub(1)?) } else { Vec::new() };
            adjacent.iter().rfind(|(path, _, li)| (*path, *li) < current)?
        };
        let gx = match goal {
            Some(g) => g,
            None => lines[here].1.x_of(lines[here].2, pos.off)?,
        };
        let off = para.off_at_x(*li, gx);
        Some((Pos { story: pos.story, path: (*path).clone(), off }, gx))
    }

    /// The position one line up (`dir < 0`) or down from `pos`, keeping `goal_x` (page x),
    /// together with that `goal_x` and the page the line was taken from.
    pub fn vertical(&self, pos: &Pos, goal_x: Option<f32>, dir: i32, page_hint: usize) -> Option<(Pos, f32, usize)> {
        let c = self.caret_on(pos, page_hint)?;
        let gx = goal_x.unwrap_or(c.x);
        let page = self.pages.get(c.page)?;
        let lines = page_lines(page, pos.story);
        let cands: Vec<&LineHit> = lines.iter().filter(|l| beyond(l, &c, dir)).collect();
        let across: Vec<&LineHit> = cands.iter().copied().filter(|l| gx >= l.left - 2.0 && gx <= l.right + 2.0).collect();
        let target = match nearest(&across, dir) {
            // The nearest line across `gx`, unless lines between the caret's paragraph and that
            // line's in document order come before it on the way: a table row whose cells' text
            // `gx` misses (left of the table, or in the gap between two cells) is the next line,
            // as in Word.
            Some(t) => {
                let skipped: Vec<&LineHit> = cands
                    .iter()
                    .copied()
                    .filter(|l| (if dir < 0 { l.top > t.top } else { l.top < t.top }) && between(&pos.path, t.path, l.path))
                    .collect();
                if skipped.is_empty() { Some(t) } else { in_row(&skipped, gx, dir) }
            }
            None => in_row(&cands, gx, dir),
        };
        if let Some(l) = target {
            let off = l.para.off_at_x(l.li, gx - l.x);
            return Some((Pos { story: l.story, path: l.path.clone(), off }, gx, c.page));
        }
        // Next/previous page.
        let np = if dir < 0 { c.page.checked_sub(1)? } else { c.page + 1 };
        let p = self.pages.get(np)?;
        let lines = page_lines(p, pos.story);
        let l = if dir < 0 { lines.iter().max_by(|a, b| a.top.total_cmp(&b.top))? } else { lines.iter().min_by(|a, b| a.top.total_cmp(&b.top))? };
        let off = l.para.off_at_x(l.li, gx - l.x);
        Some((Pos { story: l.story, path: l.path.clone(), off }, gx, np))
    }

    /// Page Up (`dir < 0`) or Page Down within the caret's page: of the lines above (or below)
    /// the caret at `pos`, the one nearest page height `y`, on a tie the one horizontally nearest
    /// page x `x`; the position at `x` on it. Unlike [`DocLayout::hit`], how far the lines are
    /// sideways never keeps the caret on its own line. `None` when no line is that way.
    pub fn line_toward(&self, pos: &Pos, page_hint: usize, x: f32, y: f32, dir: i32) -> Option<Pos> {
        let c = self.caret_on(pos, page_hint)?;
        let page = self.pages.get(c.page)?;
        let lines = page_lines(page, pos.story);
        let dy = |l: &LineHit| band_dist(y, l.top, l.bottom - l.top);
        let dx = |l: &LineHit| (l.left - x).max(x - l.right).max(0.0);
        let l = lines.iter().filter(|l| beyond(l, &c, dir)).min_by(|a, b| dy(a).total_cmp(&dy(b)).then(dx(a).total_cmp(&dx(b))))?;
        let off = l.para.off_at_x(l.li, x - l.x);
        Some(Pos { story: l.story, path: l.path.clone(), off })
    }

    /// Word's selection bar: when (x, y) is in the page margin beside the text column,
    /// the start of the body line at that height. The bar is the left margin for a left-to-right
    /// paragraph and the right margin for a right-to-left one. Not in the header/footer area,
    /// not beside a table's lines (those are the table's row areas), nothing on an empty page.
    pub fn selection_bar_at(&self, page: usize, x: f32, y: f32) -> Option<Pos> {
        let p = self.pages.get(page)?;
        if !(x.is_finite() && y.is_finite()) || x < 0.0 || x > p.w - p.markup || y < p.body.y || y > p.body.bottom() {
            return None;
        }
        let left = x < p.body.x;
        if !left && x <= p.body.right() {
            return None;
        }
        let l = nearest_line_at(p, y, false)?;
        let line = l.para.lines.get(l.li)?;
        // The line's own side, and no text hanging into that margin.
        let hangs = if line.rtl { l.right > p.body.right() + 0.5 } else { l.left < p.body.x - 0.5 };
        if l.path.0.len() > 1 || line.rtl == left || hangs {
            return None;
        }
        Some(Pos { story: StoryRef::Body, path: l.path.clone(), off: line.start })
    }

    /// The start of the top-level body line nearest height `y` on `page` (dragging in the
    /// selection bar extends line by line, wherever the pointer is across).
    pub fn body_line_at(&self, page: usize, y: f32) -> Option<Pos> {
        let p = self.pages.get(page)?;
        if !y.is_finite() {
            return None;
        }
        let l = nearest_line_at(p, y, true)?;
        Some(Pos { story: StoryRef::Body, path: l.path.clone(), off: l.para.lines.get(l.li)?.start })
    }

    /// The whole visual line holding `pos`, trailing spaces and break included: (start, end,
    /// whether it is the paragraph's last line). What a click in the selection bar selects.
    pub fn line_span(&self, pos: &Pos, page_hint: usize) -> Option<(Pos, Pos, bool)> {
        for (_, it) in self.pieces(pos.story, &pos.path, page_hint) {
            let Placed::Lines { para, l0, l1, .. } = it else { continue };
            let li = para.line_of(pos.off);
            if li < *l0 || li >= *l1 {
                continue;
            }
            let l = para.lines.get(li)?;
            let next = para.lines.get(li.saturating_add(1));
            let end = next.map_or(l.stop, |n| n.start).max(l.start);
            let mk = |off| Pos { story: pos.story, path: pos.path.clone(), off };
            return Some((mk(l.start), mk(end), next.is_none()));
        }
        None
    }

    /// Start and end of the visual line holding `pos` (Home / End).
    pub fn line_bounds(&self, pos: &Pos, page_hint: usize) -> Option<(Pos, Pos)> {
        for (_, it) in self.pieces(pos.story, &pos.path, page_hint) {
            let Placed::Lines { para, l0, l1, .. } = it else { continue };
            let li = para.line_of(pos.off);
            if li < *l0 || li >= *l1 {
                continue;
            }
            let l = para.lines.get(li)?;
            let mut end = l.stop;
            // Don't put the caret after a trailing break on that line, nor past wrap spaces.
            if matches!(l.end, crate::LineEnd::LineBreak | crate::LineEnd::PageBreak | crate::LineEnd::ColumnBreak) && end > l.start {
                end = para.clusters.get(l.c1.saturating_sub(1)).map(|c| c.start).unwrap_or(end);
            } else if l.end == crate::LineEnd::Wrap {
                // Before the wrapped line's trailing space: its last reachable offset, in logical
                // order (the far edge is the left one in right-to-left text).
                end = para.line_offsets(li).into_iter().max().unwrap_or(end);
            }
            let mk = |off| Pos { story: pos.story, path: pos.path.clone(), off };
            return Some((mk(l.start), mk(end)));
        }
        None
    }

    /// Column (block) selection: the piece of every line from the line holding `a` to the line
    /// holding `b` (document order) that lies between page x `left` and `right`. One `(start,
    /// end)` pair per line, both in the same paragraph; lines shorter than `left` give an empty
    /// pair. At most `max` lines.
    pub fn column_segments(&self, doc: &Document, a: &Pos, b: &Pos, left: f32, right: f32, page_hint: usize, max: usize) -> Vec<(Pos, Pos)> {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let (left, right) = if left <= right { (left, right) } else { (right, left) };
        let mut out = Vec::new();
        if a.story != b.story || !left.is_finite() || !right.is_finite() {
            return out;
        }
        let mut pages = PartPages::new(a.story);
        for path in doc.paths_between(a, b) {
            for (_, it) in self.pieces_in(&mut pages, &path, page_hint) {
                let Placed::Lines { para, l0, l1, x, .. } = it else { continue };
                let first = if path == a.path { para.line_of(a.off) } else { 0 };
                let last = if path == b.path { para.line_of(b.off) } else { usize::MAX };
                for li in *l0..*l1 {
                    if li < first || li > last {
                        continue;
                    }
                    if out.len() >= max {
                        return out;
                    }
                    let o0 = para.off_at_x(li, left - x);
                    let o1 = para.off_at_x(li, right - x);
                    let (o0, o1) = if o0 <= o1 { (o0, o1) } else { (o1, o0) };
                    let mk = |off| Pos { story: a.story, path: path.clone(), off };
                    out.push((mk(o0), mk(o1)));
                }
            }
        }
        out
    }

    /// The box of a list paragraph's number in one placed piece (page coordinates), including
    /// the gap up to the first character of its text. Turned text has no clickable number box.
    fn label_box(it: &Placed) -> Option<Rect> {
        let Placed::Lines { para, l0, l1, x, y, turn: TextDirection::Horizontal, .. } = it else { return None };
        let label = para.label.as_ref()?;
        let li = 0;
        if li < *l0 || li >= *l1 {
            return None;
        }
        let first = para.lines.get(*l0)?;
        let line = para.lines.get(li)?;
        let (mut x0, mut x1) = (label.x, label.x + label.width);
        if let Some(text_x) = para.x_of(li, line.start) {
            if line.rtl {
                x0 = x0.min(text_x);
            } else {
                x1 = x1.max(text_x);
            }
        }
        Some(Rect::new(*x + x0, *y + (line.top - first.top), (x1 - x0).max(0.0), line.height))
    }

    /// Where the list number of `story`/`path` is drawn: its page and box.
    pub fn label_rect(&self, story: StoryRef, path: &Path, page_hint: usize) -> Option<(usize, Rect)> {
        self.pieces(story, path, page_hint).into_iter().find_map(|(page, item)| Self::label_box(item).map(|rect| (page, rect)))
    }

    /// The paragraph whose list number is at (`x`, `y`) on page `page`.
    pub fn label_at(&self, page: usize, x: f32, y: f32) -> Option<(StoryRef, Path)> {
        let page = self.pages.get(page)?;
        page.items.iter().find_map(|item| {
            let rect = Self::label_box(item)?;
            let Placed::Lines { story, path, .. } = item else { return None };
            (x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h).then(|| (*story, path.clone()))
        })
    }

    /// Highlight rectangles for the selection `a..b`, per page.
    pub fn selection_rects(&self, doc: &Document, a: &Pos, b: &Pos, page_hint: usize) -> Vec<(usize, Rect)> {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let mut out = Vec::new();
        let mut pages = PartPages::new(a.story);
        for path in doc.paths_between(a, b) {
            for (pi, it) in self.pieces_in(&mut pages, &path, page_hint) {
                let Placed::Lines { para, l0, l1, x, y, turn, .. } = it else { continue };
                let Some(first) = para.lines.get(*l0) else { continue };
                // Rectangles in the lines' own frame, turned onto the page.
                let (ox, oy, turn) = (*x, *y, *turn);
                let mut put = |r: Rect| out.push((pi, crate::turn_rect(turn, ox, oy, r)));
                for li in *l0..*l1 {
                    let Some(l) = para.lines.get(li) else { continue };
                    let from = if path == a.path { a.off.max(l.start) } else { l.start };
                    let to = if path == b.path { b.off.min(l.stop) } else { l.stop };
                    if path == a.path && a.off > l.stop {
                        continue;
                    }
                    if path == b.path && b.off < l.start {
                        continue;
                    }
                    if from > to {
                        continue;
                    }
                    let top = l.top - first.top;
                    if !l.vis.is_empty() {
                        // Bidirectional line: the selected text can be several visual pieces.
                        for (x0, x1) in para.x_spans(li, from, to) {
                            put(Rect::new(x0, top, (x1 - x0).max(0.0), l.height));
                        }
                        // Selection continuing past the paragraph end shows the paragraph mark.
                        if li + 1 == para.lines.len() && path != b.path {
                            // Where the mark is drawn: the line's visual end, which differs from
                            // its logical end when the last text runs the other way.
                            let ex = l.visual_end_x();
                            let w = para.mark_width();
                            let x0 = if l.rtl { ex - w } else { ex };
                            put(Rect::new(x0, top, w, l.height));
                        }
                        continue;
                    }
                    // Spaces hanging past the right margin are highlighted only up to where the
                    // caret stops.
                    let limit = para.caret_limit(li);
                    let clamp = |x: f32| limit.map_or(x, |m| x.min(m));
                    let x0 = clamp(para.x_of(li, from).unwrap_or(l.left));
                    let mut x1 = clamp(para.x_of(li, to).unwrap_or(x0));
                    // Selection continuing past the paragraph end shows the paragraph mark.
                    let last_line = li + 1 == para.lines.len();
                    if last_line && path != b.path {
                        x1 += para.mark_width();
                    }
                    if path == b.path && to >= l.stop && li + 1 < para.lines.len() && b.off > l.stop {
                        x1 = clamp(para.x_of(li, l.stop).unwrap_or(x1));
                    }
                    if x1 <= x0 && !(last_line && path != b.path) {
                        continue;
                    }
                    put(Rect::new(x0, top, (x1 - x0).max(0.0), l.height));
                }
            }
        }
        out
    }

    /// One step left or right from `pos` in visual order on its line (arrow keys in
    /// bidirectional text). `Edge` when `pos` is already at that end of the line.
    pub fn visual_step(&self, pos: &Pos, left: bool, page_hint: usize) -> Option<VisualStep> {
        for (_, it) in self.pieces(pos.story, &pos.path, page_hint) {
            let Placed::Lines { para, l0, l1, .. } = it else { continue };
            let li = para.line_of(pos.off);
            if li < *l0 || li >= *l1 {
                continue;
            }
            let l = para.lines.get(li)?;
            let here = para.x_of(li, pos.off)?;
            let mut best: Option<(usize, f32)> = None;
            for (off, x) in para.line_carets(li) {
                let Some(x) = x else { continue };
                let ahead = if left { x < here - 0.01 } else { x > here + 0.01 };
                let d = (x - here).abs();
                if ahead && best.is_none_or(|b| d < b.1) {
                    best = Some((off, d));
                }
            }
            return Some(match best {
                Some((off, _)) => VisualStep::Moved(Pos { story: pos.story, path: pos.path.clone(), off }),
                None => VisualStep::Edge { start: l.start, stop: l.stop, last_line: li + 1 == para.lines.len(), rtl: l.rtl },
            });
        }
        None
    }

    /// Where the equation at `pos` (its U+FFFC) is drawn: page, x of its left edge and its
    /// baseline (page coordinates), and its layout.
    pub fn equation_geom(&self, pos: &Pos, page_hint: usize) -> Option<(usize, f32, f32, std::sync::Arc<crate::math::MathLayout>)> {
        for (pi, it) in self.caret_pieces(pos, page_hint) {
            // Equations in turned text aren't edited in place.
            let Placed::Lines { para, l0, l1, x, y, turn: TextDirection::Horizontal, .. } = it else { continue };
            let li = para.line_of(pos.off);
            if li < *l0 || li >= *l1 {
                continue;
            }
            let first = para.lines.get(*l0)?;
            let l = para.lines.get(li)?;
            for k in l.c0..l.c1 {
                let Some(c) = para.clusters.get(k) else { continue };
                let crate::para::ClKind::Object(oi) = c.kind else { continue };
                if c.start != pos.off {
                    continue;
                }
                let ml = para.maths.iter().find(|(o, _)| *o == oi)?.1.clone();
                let cx = l.cl_left(k)?;
                let base = y + (l.baseline - first.top);
                return Some((pi, x + cx, base, ml));
            }
        }
        None
    }

    /// The equation under (x, y) on `page` and the caret position inside it nearest the point.
    pub fn equation_hit(&self, page: usize, x: f32, y: f32, story: StoryRef) -> Option<(Pos, doc4me_doc::math_edit::MathPos)> {
        let p = self.pages.get(page)?;
        for l in page_lines(p, story) {
            let Some(line) = l.para.lines.get(l.li) else { continue };
            let base = l.top + (line.baseline - line.top);
            for k in line.c0..line.c1 {
                let Some(c) = l.para.clusters.get(k) else { continue };
                let crate::para::ClKind::Object(oi) = c.kind else { continue };
                let Some((_, ml)) = l.para.maths.iter().find(|(o, _)| *o == oi) else { continue };
                let x0 = l.x + line.cl_left(k).unwrap_or(0.0);
                let pad = 2.0;
                if x < x0 - pad || x > x0 + ml.width + pad || y < base - ml.ascent - pad || y > base + ml.descent + pad {
                    continue;
                }
                let slot = ml.hit(x - x0, base - y)?;
                let pos = Pos { story: l.story, path: l.path.clone(), off: c.start };
                return Some((pos, doc4me_doc::math_edit::MathPos { path: slot.path.clone(), off: slot.off }));
            }
        }
        None
    }

    /// Page index for a body position (first page showing its line).
    pub fn page_of(&self, pos: &Pos) -> Option<usize> {
        self.caret(pos).map(|c| c.page)
    }

    /// Table cell under a point: (story, table path, row, cell).
    pub fn cell_at(&self, page: usize, x: f32, y: f32) -> Option<(StoryRef, Path, usize, usize)> {
        let p = self.pages.get(page)?;
        p.items.iter().rev().find_map(|it| match it {
            Placed::Cell { rect, table, row, cell, story, covered: false } if rect.contains(doc4me_geom::Point::new(x, y)) => {
                Some((*story, table.clone(), *row, *cell))
            }
            _ => None,
        })
    }
}

fn score(l: &LineHit, x: f32, y: f32) -> f32 {
    let dy = if y < l.top {
        l.top - y
    } else if y > l.bottom {
        y - l.bottom
    } else {
        0.0
    };
    let dx = if x < l.left - 4.0 {
        l.left - 4.0 - x
    } else if x > l.right + 4.0 {
        x - l.right - 4.0
    } else {
        0.0
    };
    dy * 4.0 + dx
}
