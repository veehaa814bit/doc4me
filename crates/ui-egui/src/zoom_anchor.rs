//! A zoom, a resized window or a new number of pages in a row keeps the reader's place.
//!
//! Ctrl + wheel and a pinch hold the place under the pointer or the fingers. The zoom slider, the
//! Zoom dialog and every other zoom hold the middle of the view, a resize holds its top, and
//! Page Width, One Page and Multiple Pages show the page being read from its top edge.

use crate::canvas::{CanvasState, Geometry};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The view as it was last drawn.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    mode: doc4me_layout::ViewMode,
    fit: String,
    scale: f32,
    cols: usize,
    /// The part of the window the pages are seen through.
    view: Rect,
    area: Rect,
    /// The bands of the pages (see [`Geometry::bands`]), in window pixels.
    bands: Vec<(f32, f32)>,
}

/// A place on a page that stays at one point of the window.
#[derive(Clone, Copy, Debug)]
struct Held {
    at: Pos2,
    page: usize,
    /// Share of the page's width and height.
    on: Vec2,
    /// How far beside the page the point is, in window pixels: the space between pages doesn't zoom.
    beside: Vec2,
    /// The scroll offset once the place was held. Another one, and the reader has moved on.
    offset: Vec2,
}

/// What the canvas remembers between frames to keep the reader's place.
#[derive(Clone, Debug, Default)]
pub(crate) struct Place {
    drawn: Option<Drawn>,
    held: Option<Held>,
}

impl Held {
    /// The place at `at`, on the page there or else on the nearest one.
    fn new(rects: &[Rect], bands: &[(f32, f32)], at: Pos2, offset: Vec2) -> Option<Held> {
        let seen = |i: usize, r: &Rect| match bands.get(i) {
            Some(&(top, bottom)) if top <= bottom => Rect::from_min_max(pos2(r.min.x, r.min.y + top), pos2(r.max.x, r.min.y + bottom)),
            _ => *r,
        };
        let usable = |r: &Rect| r.is_finite() && r.is_positive();
        let (page, rect, seen) = rects
            .iter()
            .enumerate()
            .filter(|(_, r)| usable(r))
            .map(|(i, r)| (i, *r, seen(i, r)))
            .min_by(|a, b| a.2.distance_sq_to_pos(at).total_cmp(&b.2.distance_sq_to_pos(at)))?;
        let on = seen.clamp(at);
        Some(Held { at, page, on: (on - rect.min) / rect.size(), beside: at - on, offset })
    }

    /// The scroll offset that shows the place at its point again; `rects` are in the content.
    fn scroll(&self, rects: &[Rect], view: Rect) -> Option<Vec2> {
        let r = rects.get(self.page)?;
        let offset = r.min + self.on * r.size() + self.beside - (self.at - view.min);
        let offset = offset.to_vec2();
        offset.is_finite().then_some(offset)
    }
}

/// The scroll offset that keeps the reader's place in this frame's `geo`, where the pages changed
/// size or moved into other rows since the last frame. `about` is the point a wheel or pinch zoom
/// is about, and how far the fingers of the pinch moved it. `None` where nothing changed, or there is no place to keep yet.
pub(crate) fn keep(
    canvas: &mut CanvasState,
    geo: &Geometry,
    mode: doc4me_layout::ViewMode,
    fit: &str,
    area: Rect,
    about: Option<(Pos2, Vec2)>,
) -> Option<Vec2> {
    let drawn = canvas.place.drawn.take()?;
    let zoomed = (geo.scale - drawn.scale).abs() > drawn.scale.abs() * 1e-5;
    if drawn.mode != mode || !(zoomed || geo.cols != drawn.cols) {
        canvas.place.drawn = Some(drawn);
        return None;
    }
    // The window may have changed size since; the room the scroll bars take is the same.
    let view =
        Rect::from_min_size(area.min + (drawn.view.min - drawn.area.min), (drawn.view.size() + area.size() - drawn.area.size()).max(Vec2::ZERO));
    let resized = (area.size() - drawn.area.size()).length() > 0.5;
    let max = (geo.size - view.size()).max(Vec2::ZERO);
    canvas.scroll_max = max;
    if !fit.is_empty() && fit != drawn.fit {
        // One Page, Page Width or Multiple Pages was picked: the page read now, from its top.
        let page = Held::new(&canvas.page_rects, &drawn.bands, drawn.view.center(), Vec2::ZERO)?.page;
        let rect = geo.rects.get(page)?;
        let top = rect.min.y + geo.bands.get(page).map_or(0.0, |b| b.0) - crate::canvas::GAP;
        canvas.place.held = None;
        return Some(vec2(rect.center().x - view.width() / 2.0, top).clamp(Vec2::ZERO, max));
    }
    let (at, moved) = match about {
        Some((p, moved)) => (drawn.view.clamp(p), moved),
        // (In a row of pages, that is the first one.)
        None if resized => (drawn.view.min, view.min - drawn.view.min),
        None => (drawn.view.center(), Vec2::ZERO),
    };
    // The same point again, with nothing scrolled in between: the place held first. Taking a new
    // one from each frame would drift, and lose the place where the pages are centred or end.
    let same = |h: &Held| (h.at - at).length() < 0.01 && (h.offset - canvas.scroll_offset).length() < 0.5;
    let mut held = match canvas.place.held.filter(same) {
        Some(held) => held,
        None => Held::new(&canvas.page_rects, &drawn.bands, at, canvas.scroll_offset)?,
    };
    held.at = at + moved;
    let offset = held.scroll(&geo.rects, view)?.clamp(Vec2::ZERO, max);
    held.offset = offset;
    canvas.place.held = Some(held);
    Some(offset)
}

/// Remember how the pages were drawn in this frame.
pub(crate) fn drawn(canvas: &mut CanvasState, geo: &Geometry, mode: doc4me_layout::ViewMode, fit: &str, area: Rect, view: Rect) {
    if canvas.place.held.as_ref().is_some_and(|h| (h.offset - canvas.scroll_offset).length() >= 0.5) {
        canvas.place.held = None;
    }
    let bands = if crate::canvas::white_space_hidden(&geo.rects, &geo.bands) { geo.bands.clone() } else { Vec::new() };
    canvas.place.drawn = Some(Drawn { mode, fit: fit.to_string(), scale: geo.scale, cols: geo.cols, view, area, bands });
}

/// The place is another document's or view's: there is nothing to keep.
pub(crate) fn forget(canvas: &mut CanvasState) {
    canvas.place = Place::default();
}
