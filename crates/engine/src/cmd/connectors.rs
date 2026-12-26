//! Connectors: gluing a connector's ends to shapes' connection sites (`shape.connect`), and
//! re-routing glued connectors when the shapes they join move or change size ([`reroute`], run by
//! the session after object edits).
//!
//! Floating connectors in the body are routed on the page (from the layout); connectors inside a
//! group, in the group's own space. A glue to a shape that is gone (or on another page) leaves
//! that end where it is.

use std::collections::HashMap;

use doc4me_doc::connector::{ConnEnd, Frame, ends, nearest_site, route, site_point};
use doc4me_doc::para::{Anchor, InlineObject, Wrap};
use doc4me_doc::{Pos, StoryRef};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// How close (points) a dragged end must come to a connection site to glue to it.
pub const SNAP: f32 = 12.0;
/// Largest offset a routed connector gets, points.
const MAX_OFFSET: f32 = 4000.0;

/// `shape.connect` is offered for what it runs on: a floating connector or line in the body text.
fn has_connector(s: &Session) -> Option<&'static str> {
    match super::objects::selected(s) {
        Some((pos, InlineObject::Shape { kind, float, .. })) if kind.is_open() => {
            (pos.story != StoryRef::Body || float.wrap == Wrap::Inline).then_some("only floating connectors in the body text can be glued")
        }
        _ => Some("select a connector first"),
    }
}

/// A floating line in the body whose endpoints can be adjusted independently.
fn movable_line(s: &Session) -> bool {
    matches!(
        super::objects::selected(s),
        Some((pos, InlineObject::Shape { kind: doc4me_doc::para::ShapeKind::Line, float, .. }))
            if pos.story == StoryRef::Body && float.wrap != Wrap::Inline
    )
}

fn has_line(s: &Session) -> Option<&'static str> {
    (!movable_line(s)).then_some("select a floating line in the body text first")
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("shape.lineEnds", "Move Line Ends", "Shape Format › Size", line_ends)
            .params(r#"{"start"?: {"x": pt, "y": pt}, "end"?: {"x": pt, "y": pt}} points on the line's page; the other end stays"#)
            .when(has_line),
        CommandSpec::new("shape.connect", "Connect Shapes", "Shape Format › Insert Shapes", connect)
            .params(
                r#"{"start"?: end, "end"?: end}  end: {"path": [..], "off": n, "site"?: n} (glue to that body shape's connection site; nearest one when omitted) | {"x": pt, "y": pt, "page"?: n} (drag the end there: it glues to a shape's site within 12 pt, else stays free there) | null (unglue). A plain line's ends only move to points: lines don't glue"#,
            )
            .when(has_connector),
    ]
}

/// Move one or both ends of a floating line to page points, keeping the untouched end in place.
fn line_ends(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(reason) = has_line(s) {
        return Err(CmdError::Disabled(reason.into()));
    }
    let (pos, object) = super::objects::selected(s).ok_or_else(|| CmdError::Disabled("select a line first".into()))?;
    let InlineObject::Shape { float, w, h, .. } = &object else { return Err(CmdError::Disabled("select a line first".into())) };
    let (flip_h, flip_v) = (float.flip_h, float.flip_v);
    let layout = s.layout();
    let hit = layout.object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the line isn't laid out".into()))?;
    let rect = hit.rect;
    let (mut start, mut end) = page_ends(doc4me_geom::Rect::new(rect.x, rect.y, *w, *h), flip_h, flip_v, hit.spin.deg);
    let page = layout.pages.get(hit.page).ok_or_else(|| CmdError::Failed("the line isn't laid out".into()))?;
    let (page_w, page_h) = (page.w.min(MAX_OFFSET), page.h.min(MAX_OFFSET));
    for (key, endpoint) in [("start", &mut start), ("end", &mut end)] {
        let Some(value) = v.get(key) else { continue };
        let (Some(x), Some(y)) = (p::f32(value, "x"), p::f32(value, "y")) else {
            return Err(CmdError::Params(format!("`{key}`: {{\"x\": pt, \"y\": pt}}")));
        };
        *endpoint = (doc4me_geom::finite(x).clamp(-page_w, 2.0 * page_w), doc4me_geom::finite(y).clamp(-page_h, 2.0 * page_h));
    }
    place(s, &pos, route(start, end), (rect.x, rect.y), (hit.origin.x, hit.origin.y));
    s.touch();
    let object = s.doc.para_at(&pos).and_then(|para| para.object_at(pos.off)).cloned();
    Ok(json!({"object": serde_json::to_value(object).unwrap_or(Value::Null)}))
}

/// Commands after which glued connectors are re-routed: those that move, resize, turn, add or
/// change drawings.
pub fn reroutes_after(id: &str) -> bool {
    id.starts_with("arrange.") || id.starts_with("shape.") || id.starts_with("picture.") || id == "insert.shape" || id.starts_with("draw.")
}

/// The body's floating drawings with an id (by id) and its glued connectors.
fn scan(s: &Session) -> (HashMap<u32, Pos>, Vec<Pos>, Vec<Pos>) {
    let (mut ids, mut conns, mut groups) = (HashMap::new(), Vec::new(), Vec::new());
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(para) = s.doc.para(StoryRef::Body, &path) else { continue };
        for (off, obj) in para.objects_with_offsets() {
            let pos = Pos { story: StoryRef::Body, path: path.clone(), off };
            match obj {
                InlineObject::Shape { kind, extra, float, .. } => {
                    if extra.id != 0 {
                        ids.entry(extra.id).or_insert(pos.clone());
                    }
                    if kind.is_connector() && float.wrap != Wrap::Inline && (extra.start.is_some() || extra.end.is_some()) {
                        conns.push(pos);
                    }
                }
                InlineObject::Group { children, .. }
                    if children.iter().any(|c| matches!(&c.obj, InlineObject::Shape { kind, extra, .. } if kind.is_connector() && (extra.start.is_some() || extra.end.is_some()))) =>
                {
                    groups.push(pos)
                }
                _ => {}
            }
        }
    }
    (ids, conns, groups)
}

/// Re-route every glued connector to the shapes it joins. Returns whether anything moved.
pub fn reroute(s: &mut Session) -> bool {
    let (ids, conns, groups) = scan(s);
    let mut moved = false;
    for pos in groups {
        if let Ok(para) = s.doc.para_mut(pos.story, &pos.path)
            && let Some(InlineObject::Group { children, .. }) = para.object_at_mut(pos.off)
            && doc4me_doc::connector::reroute_group(children)
        {
            para.touch();
            moved = true;
        }
    }
    if conns.is_empty() || ids.is_empty() {
        return moved;
    }
    if moved {
        s.touch();
    }
    let layout = s.layout();
    // Indexed once: a lookup per connector end searched every page (8,000 pages of glued
    // connectors took minutes).
    let objects = layout.object_index();
    let site = |e: Option<ConnEnd>, page: usize| -> Option<(f32, f32)> {
        let e = e?;
        let target = ids.get(&e.id)?;
        let hit = objects.object(target, page)?;
        let kind = match s.doc.para_at(target)?.object_at(target.off)? {
            InlineObject::Shape { kind, .. } => *kind,
            _ => return None,
        };
        (hit.page == page).then(|| site_point(kind, [hit.rect.x, hit.rect.y, hit.rect.w, hit.rect.h], hit.spin, e.site))?
    };
    let mut plans = Vec::new();
    for pos in conns {
        let Some(hit) = objects.object(&pos, s.page_hint) else { continue };
        let Some(InlineObject::Shape { extra, float, .. }) = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)) else { continue };
        let r = hit.rect;
        let (s0, e0) = page_ends(r, float.flip_h, float.flip_v, hit.spin.deg);
        let to = route(site(extra.start, hit.page).unwrap_or(s0), site(extra.end, hit.page).unwrap_or(e0));
        plans.push((pos, to, (r.x, r.y), (hit.origin.x, hit.origin.y)));
    }
    for (pos, to, at, origin) in plans {
        moved |= place(s, &pos, to, at, origin);
    }
    moved
}

/// Put the floating connector at `pos` (now with its frame's top-left at page point `at`, its
/// anchor's origin at `origin`) in frame `to`. Returns whether it changed.
fn place(s: &mut Session, pos: &Pos, to: Frame, at: (f32, f32), origin: (f32, f32)) -> bool {
    let Ok(para) = s.doc.para_mut(pos.story, &pos.path) else { return false };
    let Some(InlineObject::Shape { w, h, float, .. }) = para.object_at_mut(pos.off) else { return false };
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    if near(to.x, at.0)
        && near(to.y, at.1)
        && near(to.w, *w)
        && near(to.h, *h)
        && to.flip_h == float.flip_h
        && to.flip_v == float.flip_v
        && float.rot == 0.0
    {
        return false;
    }
    let clamp = |v: f32| doc4me_geom::finite(v).clamp(-MAX_OFFSET, MAX_OFFSET);
    // An aligned position becomes an offset from the column / paragraph (where `origin` is).
    if float.h_align.take().is_some() {
        float.h_rel = Anchor::Column;
        float.x = clamp(to.x - origin.0);
    } else {
        float.x = clamp(float.x + to.x - at.0);
    }
    if float.v_align.take().is_some() {
        float.v_rel = Anchor::Paragraph;
        float.y = clamp(to.y - origin.1);
    } else {
        float.y = clamp(float.y + to.y - at.1);
    }
    *w = to.w.clamp(0.0, MAX_OFFSET);
    *h = to.h.clamp(0.0, MAX_OFFSET);
    float.rot = 0.0;
    float.flip_h = to.flip_h;
    float.flip_v = to.flip_v;
    para.touch();
    true
}

/// A body position from `{"path": [..], "off": n}` (or any form `parse_pos` reads).
fn body_pos(e: &Value) -> Option<Pos> {
    let path: Option<Vec<u32>> =
        e.get("path").and_then(Value::as_array).map(|a| a.iter().take(64).filter_map(Value::as_u64).filter_map(|x| u32::try_from(x).ok()).collect());
    match (path, p::u64(e, "off").and_then(|o| usize::try_from(o).ok())) {
        (Some(path), Some(off)) if !path.is_empty() => Some(Pos { story: StoryRef::Body, path: doc4me_doc::Path(path), off }),
        _ => super::parse_pos(e).filter(|t| t.story == StoryRef::Body),
    }
}

/// Give the drawing at `pos` a drawing id if it has none; returns it.
fn ensure_id(s: &mut Session, pos: &Pos) -> Result<u32, CmdError> {
    let next = s.doc.next_shape_id();
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    let (id, fresh) = match para.object_at_mut(pos.off) {
        Some(InlineObject::Shape { extra, kind, .. }) if !kind.is_connector() => {
            let fresh = extra.id == 0;
            if fresh {
                extra.id = next;
            }
            (extra.id, fresh)
        }
        _ => return Err(CmdError::Params("connectors glue to shapes and text boxes".into())),
    };
    if fresh {
        para.touch();
    }
    Ok(id)
}

/// A floating line or connector's start and end on its page: its frame's ends (flips
/// included), turned with the frame by `deg` about its centre.
pub fn page_ends(r: doc4me_geom::Rect, flip_h: bool, flip_v: bool, deg: f32) -> ((f32, f32), (f32, f32)) {
    let (a, b) = ends(r.x, r.y, r.w, r.h, flip_h, flip_v);
    let turn = doc4me_geom::Spin::new(deg, false, false);
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    (turn.apply(cx, cy, a.0, a.1), turn.apply(cx, cy, b.0, b.1))
}

/// `shape.connect`: glue, move or unglue the selected connector's ends, or move a line's.
fn connect(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, obj) = super::objects::selected(s).ok_or_else(|| CmdError::Disabled("select a connector first".into()))?;
    let InlineObject::Shape { kind, float, .. } = &obj else { return Err(CmdError::Disabled("select a connector first".into())) };
    if !kind.is_open() {
        return Err(CmdError::Disabled("select a connector first".into()));
    }
    let line = !kind.is_connector();
    if pos.story != StoryRef::Body || float.wrap == Wrap::Inline {
        return Err(CmdError::Disabled("only floating connectors in the body text can be glued".into()));
    }
    let (fh, fv) = (float.flip_h, float.flip_v);
    let layout = s.layout();
    let hit = layout.object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the connector isn't laid out".into()))?;
    let r = hit.rect;
    let (mut p0, mut p1) = page_ends(r, fh, fv, hit.spin.deg);
    let mut glue: [Option<Option<ConnEnd>>; 2] = [None, None];
    for (i, key) in ["start", "end"].into_iter().enumerate() {
        let Some(e) = v.get(key) else { continue };
        if e.is_null() {
            glue[i] = Some(None);
            continue;
        }
        let here = if i == 0 { p0 } else { p1 };
        if line && e.get("path").is_some() {
            return Err(CmdError::Params(format!("`{key}`: a line's ends move to points; lines don't glue to shapes")));
        }
        let (target, site) = if e.get("path").is_some() {
            let at = body_pos(e).ok_or_else(|| CmdError::Params(format!("`{key}`: no shape there")))?;
            let th = layout
                .object(&at, hit.page)
                .filter(|t| t.page == hit.page)
                .ok_or_else(|| CmdError::Params(format!("`{key}`: no shape there on this page")))?;
            let tkind = match s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) {
                Some(InlineObject::Shape { kind, .. }) if !kind.is_connector() => *kind,
                _ => return Err(CmdError::Params(format!("`{key}`: connectors glue to shapes and text boxes"))),
            };
            let rect = [th.rect.x, th.rect.y, th.rect.w, th.rect.h];
            let site = match p::u64(e, "site") {
                Some(n) => u32::try_from(n)
                    .ok()
                    .filter(|n| site_point(tkind, rect, th.spin, *n).is_some())
                    .ok_or_else(|| CmdError::Params(format!("`{key}`: no such connection site")))?,
                None => nearest_site(tkind, rect, th.spin, here).map(|(n, ..)| n).unwrap_or(0),
            };
            (Some(at), site)
        } else {
            let (x, y) = (p::f32(e, "x").ok_or_else(|| CmdError::Params(format!("`{key}`: a shape or a point")))?, p::f32(e, "y").unwrap_or(here.1));
            let page = p::u64(e, "page").map_or(hit.page, |n| usize::try_from(n).unwrap_or(usize::MAX));
            if page != hit.page {
                return Err(CmdError::Params("a connector's ends stay on its page".into()));
            }
            // The nearest site of a shape (not a connector) within reach; a line's end stays free.
            let mut best: Option<(Pos, u32, f32)> = None;
            if !line && let Some(pg) = layout.pages.get(page) {
                for it in &pg.items {
                    let doc4me_layout::Placed::Object { rect, spin, story: StoryRef::Body, path, off, .. } = it else { continue };
                    let at = Pos { story: StoryRef::Body, path: path.clone(), off: *off };
                    if at == pos {
                        continue;
                    }
                    let Some(InlineObject::Shape { kind, .. }) = s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) else { continue };
                    if kind.is_connector() {
                        continue;
                    }
                    if let Some((n, _, d)) = nearest_site(*kind, [rect.x, rect.y, rect.w, rect.h], *spin, (x, y))
                        && d <= SNAP
                        && best.as_ref().is_none_or(|b| d < b.2)
                    {
                        best = Some((at, n, d));
                    }
                }
            }
            match best {
                Some((at, n, _)) => (Some(at), n),
                None => {
                    // A free end, moved there.
                    if i == 0 {
                        p0 = (x, y);
                    } else {
                        p1 = (x, y);
                    }
                    glue[i] = Some(None);
                    continue;
                }
            }
        };
        if let Some(at) = target {
            let id = ensure_id(s, &at)?;
            glue[i] = Some(Some(ConnEnd { id, site }));
        }
    }
    // Free ends first, then glued ones are routed.
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    if let Some(InlineObject::Shape { extra, .. }) = para.object_at_mut(pos.off) {
        if let Some(g) = glue[0] {
            extra.start = g;
        }
        if let Some(g) = glue[1] {
            extra.end = g;
        }
        para.touch();
    }
    place(s, &pos, route(p0, p1), (r.x, r.y), (hit.origin.x, hit.origin.y));
    s.touch();
    reroute(s);
    let o = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned();
    Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::connector::ShapeExtra;
    use doc4me_doc::para::{Float, ShapeKind};

    fn shape(kind: ShapeKind, extra: ShapeExtra, float: Float) -> InlineObject {
        InlineObject::Shape {
            kind,
            w: 40.0,
            h: 20.0,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float,
            story: None,
            freeform: None,
            effects: Default::default(),
            extra,
        }
    }

    /// Drawing commands must not search every page again for each glued connector.
    #[test]
    fn rerouting_many_pages_does_not_rescan_all_objects_per_connector() {
        use doc4me_doc::{Document, Paragraph, para_block};
        let mut doc = Document::new();
        doc.body = (0..8000u32)
            .map(|i| {
                let mut p = Paragraph::default();
                p.props.page_break_before = Some(i > 0);
                let id = i * 2 + 1;
                for (kind, x, extra) in [
                    (ShapeKind::Rectangle, 100.0, ShapeExtra { id, ..Default::default() }),
                    (ShapeKind::Ellipse, 300.0, ShapeExtra { id: id + 1, ..Default::default() }),
                    (
                        ShapeKind::ElbowConnector,
                        0.0,
                        ShapeExtra { start: Some(ConnEnd { id, site: 3 }), end: Some(ConnEnd { id: id + 1, site: 2 }), ..Default::default() },
                    ),
                ] {
                    let float = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x, y: 200.0, ..Default::default() };
                    p.insert_object(p.len(), shape(kind, extra, float), &Default::default()).unwrap();
                }
                para_block(p)
            })
            .collect();
        let mut s = Session::new(doc);
        s.view.proofing = false;
        s.page_hint = 0;
        assert_eq!(s.layout().pages.len(), 8000);
        let started = std::time::Instant::now();
        assert!(reroute(&mut s));
        let elapsed = started.elapsed();
        eprintln!("8000-page reroute: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(5), "reroute took {elapsed:?}");
        for path in s.doc.para_paths(StoryRef::Body) {
            let para = s.doc.para(StoryRef::Body, &path).unwrap();
            let InlineObject::Shape { w, h, float, .. } = para.object_at(6).unwrap() else { panic!("connector") };
            assert_eq!((*w, *h, float.x, float.y), (160.0, 0.0, 140.0, 210.0));
        }
        s.touch();
        assert!(!reroute(&mut s), "rerouting must settle after refreshing the layout");
    }
}
