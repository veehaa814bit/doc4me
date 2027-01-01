//! Pictures, shapes and text boxes on the canvas: click one to select it, drag it to move it,
//! drag a handle to resize it, drag the rotation handle to turn it (Shift: 15° steps), arrow keys
//! nudge a floating one. The frame itself is [`crate::frame`]; changes go through
//! `arrange.bounds` / `arrange.rotation` / `arrange.nudge`, so they're undoable and scriptable like
//! everything else.
//!
//! While moving or resizing, pictures and shapes snap to the page, margins and other floating
//! objects; alignment lines show where they landed. Alt moves freely, View › Gridlines snaps to
//! the drawing grid, and File › Options › Advanced can turn alignment guides off.
//!
//! While dragging, nothing is laid out or rendered: the preview is the object's own pixels taken
//! from its page's cached texture. The drop is one command, one relayout.
//!
//! Inside a drawing canvas a press on a member picks that member (`select.member`): it shows its
//! own frame, and moves, resizes and turns inside the canvas. A press in a text box member's text
//! puts the caret there, and one where no member is picks the canvas.
//!
//! A selected connector shows a handle at each end instead of a frame: dragging one onto a shape
//! glues it to the nearest connection site there (`shape.connect`), elsewhere leaves it free.

use doc4me_doc::para::{InlineObject, OBJ, Wrap};
use doc4me_doc::{PartKind, Pos, StoryRef};
use doc4me_layout::DocLayout;
use doc4me_layout::hit::ObjectHit;
use egui::{Color32, Painter, Pos2, Rect, Ui};
use serde_json::json;

use crate::WordApp;
use crate::frame::{self, Drag, Grab};
use crate::guides;
use crate::theme::Tokens;

/// The band along a text box's border that grabs the box rather than its text, screen points.
const EDGE: f32 = 5.0;
/// How opaque the drag preview of an object's pixels is (0–255).
const PREVIEW_OPACITY: u8 = 170;
/// Arrow-key nudge, points (Ctrl/Alt: fine).
const NUDGE: f32 = 6.0;
const NUDGE_FINE: f32 = 1.0;

/// An object being dragged by its frame.
pub struct ObjectDrag {
    object: ObjectHit,
    drag: Drag,
    /// Smallest size it can be resized to, points.
    min: f32,
    picture: bool,
    /// Ctrl/⌘ was held while moving, so release places a copy.
    copy: bool,
    /// Pressed with Ctrl+Shift on a selected object: a click takes it out of the selection, a
    /// drag places a copy.
    click_adds: bool,
    /// Dragging a connector's end (false: its start, true: its end) to this page point.
    end: Option<(bool, (f32, f32))>,
    /// Alignment guides the drag snapped to, shown until release.
    guides: Vec<guides::Guide>,
    /// Where the pointer was with Alt held (free of guides and grid), and Shift and Ctrl then: the
    /// object keeps that place while the pointer stays there, so letting go of Alt just before the
    /// button doesn't snap it after all.
    free_at: Option<(Pos2, bool, bool)>,
}

/// How near (screen points) a press must be to a connector's end to grab it.
const END_GRAB: f32 = 7.0;

/// The start and end of the selected line or connector on its page (points), and its layout: a
/// floating one in the body, where `shape.connect` moves them. Such a line shows and takes handles
/// at its ends only, as in Word: the frame's handles would sit on a level line, so pressing it there
/// would slant it rather than move it. Any other keeps its frame's handles.
pub(crate) fn connector_ends(app: &WordApp, layout: &DocLayout) -> Option<(ObjectHit, (f32, f32), (f32, f32))> {
    let (pos, InlineObject::Shape { kind, float, .. }) = selected(app)? else { return None };
    if !kind.is_open() || float.locked || pos.story != StoryRef::Body || float.wrap == Wrap::Inline {
        return None;
    }
    let (flip_h, flip_v) = (float.flip_h, float.flip_v);
    let o = layout.object(&pos, app.session.page_hint)?;
    let (a, b) = doc4me_engine::cmd::connectors::page_ends(o.rect, flip_h, flip_v, o.spin.deg);
    Some((o, a, b))
}

fn point_on_screen(pages: &[Rect], scale: f32, page: usize, (x, y): (f32, f32)) -> Option<Pos2> {
    pages.get(page).map(|p| egui::pos2(p.min.x + x * scale, p.min.y + y * scale))
}

/// The selected connector's end under `at` (screen): which (false: start), and the connector.
fn connector_end_at(app: &WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) -> Option<(ObjectHit, bool)> {
    let (o, a, b) = connector_ends(app, layout)?;
    let near = |p: (f32, f32)| point_on_screen(pages, scale, o.page, p).is_some_and(|s| s.distance(at) <= END_GRAB);
    if near(b) {
        Some((o, true))
    } else if near(a) {
        Some((o, false))
    } else {
        None
    }
}

/// The selected object: the selection is exactly one picture, shape or text box, in the body
/// or in a header/footer.
pub fn selected(app: &WordApp) -> Option<(Pos, &InlineObject)> {
    doc4me_engine::cmd::objects::object_selection(&app.session).filter(|(p, _)| selectable_story(app, p.story))
}

/// Whether objects of `story` can be selected and dragged on the canvas: the body and
/// headers/footers.
fn selectable_story(app: &WordApp, story: StoryRef) -> bool {
    match story {
        StoryRef::Body => true,
        StoryRef::Part(id) => app.session.doc.parts.get(&id).is_some_and(|p| matches!(p.kind, PartKind::Header | PartKind::Footer)),
    }
}

/// The story whose objects the canvas handles: the header/footer being edited, else the body.
fn active_story(app: &WordApp, layout: &DocLayout) -> StoryRef {
    let story = crate::canvas::text_box_host(app, layout).unwrap_or(app.session.sel.focus.story);
    match story {
        StoryRef::Body => StoryRef::Body,
        StoryRef::Part(id) if selectable_story(app, StoryRef::Part(id)) => StoryRef::Part(id),
        // Notes and text-box text: no top-level objects live here, so grabs find nothing and
        // the press falls through to text handling.
        other => other,
    }
}

/// Whether the object under `hit` keeps its place and size: a locked object, or a chart or diagram
/// of another program Doc4Me can't lay out again, gets no handles, no move cursor and no drag.
pub(crate) fn fixed(app: &WordApp, hit: &ObjectHit) -> bool {
    hit_object(app, hit).is_some_and(doc4me_engine::cmd::objects::is_frozen) || locked(app, hit)
}

/// Whether the object under `hit` can be turned: no chart or diagram does.
fn turnable(app: &WordApp, hit: &ObjectHit) -> bool {
    !matches!(hit_object(app, hit), Some(InlineObject::Graphic { .. }))
}

/// The object a hit is: the one at its position, or the canvas member it names.
fn hit_object<'a>(app: &'a WordApp, hit: &ObjectHit) -> Option<&'a InlineObject> {
    let pos = hit.pos();
    let o = app.session.doc.para_at(&pos)?.object_at(pos.off)?;
    match (hit.member, o) {
        (None, _) => Some(o),
        (Some(i), InlineObject::Group { children, canvas: Some(_), .. }) => children.get(i).map(|c| &c.obj),
        _ => None,
    }
}

/// The members of the canvas laid out at `canvas` that can be picked on their own, lowest first,
/// each as a hit of its own: its frame where the canvas draws it, and its own turn. None in a
/// turned canvas, whose members are drawn turned with it.
fn member_hits<'a>(app: &'a WordApp, canvas: &'a ObjectHit) -> impl DoubleEndedIterator<Item = ObjectHit> + 'a {
    let pos = canvas.pos();
    let o = app.session.doc.para_at(&pos).and_then(|p| p.object_at(pos.off));
    let o = o.filter(|o| o.is_canvas() && canvas.member.is_none() && canvas.spin.is_identity());
    let r = canvas.rect;
    let rects = o.map(|o| o.member_rects(r.x, r.y, r.w, r.h)).unwrap_or_default();
    let children = match o {
        Some(InlineObject::Group { children, .. }) => children.as_slice(),
        _ => &[],
    };
    rects.into_iter().filter_map(move |(index, [x, y, w, h])| {
        let member = children.get(index).filter(|c| doc4me_engine::cmd::canvas::pickable(c))?;
        let text_box = match &member.obj {
            InlineObject::Shape { story: Some(id), .. } if app.session.doc.parts.get(id).is_some_and(|p| p.kind == PartKind::TextBox) => Some(*id),
            _ => None,
        };
        Some(ObjectHit {
            rect: doc4me_geom::Rect::new(x, y, w, h),
            spin: member.obj.frame().map(|(_, _, f)| f.spin()).unwrap_or_default(),
            text_box,
            // The canvas places it, not the text: any of its handles can move its top-left corner.
            wrap: Wrap::InFrontOfText,
            member: Some(index),
            ..canvas.clone()
        })
    })
}

/// The member of the canvas hit `canvas` under the page point (x, y), topmost first.
fn member_at(app: &WordApp, canvas: &ObjectHit, x: f32, y: f32, edge: f32) -> Option<ObjectHit> {
    // Members are drawn clipped to the canvas: only what shows is grabbed.
    if !canvas.rect.contains(doc4me_geom::Point::new(x, y)) {
        return None;
    }
    member_hits(app, canvas).rev().find(|m| m.rect.expand(edge).contains(m.unspin(x, y)))
}

/// Select the object under a press: a canvas member on its own, in its canvas.
fn select_hit(app: &mut WordApp, hit: &ObjectHit) {
    let pos = hit.pos();
    let end = Pos { off: pos.off + OBJ.len_utf8(), ..pos.clone() };
    let _ = app.run_keep_view("select.range", json!({"anchor": pos, "focus": end}));
    if let Some(index) = hit.member {
        let _ = app.run_keep_view("select.member", json!({"index": index}));
    }
}

/// Whether the object of `hit` is the one selected: a canvas is not while a member of it is, and an
/// object the caret merely stands beside is not either, though its frame shows.
fn is_selected(app: &WordApp, hit: &ObjectHit) -> bool {
    let member = doc4me_engine::cmd::canvas::selected_member(&app.session).map(|(_, i, _)| i);
    member == hit.member && doc4me_engine::cmd::objects::object_selection(&app.session).is_some_and(|(pos, _)| pos == hit.pos())
}

/// Whether the object of `hit` is among the ones selected (the selection's own and those added).
fn is_picked(app: &WordApp, hit: &ObjectHit) -> bool {
    is_selected(app, hit) || (hit.member.is_none() && doc4me_engine::cmd::objects::picked_objects(&app.session).contains(&hit.pos()))
}

/// Whether the drawing under `hit`, or the canvas it is in, is locked against changes.
fn locked(app: &WordApp, hit: &ObjectHit) -> bool {
    let pos = hit.pos();
    let is_locked = |o: Option<&InlineObject>| o.and_then(InlineObject::frame).is_some_and(|(_, _, f)| f.locked);
    is_locked(app.session.doc.para_at(&pos).and_then(|p| p.object_at(pos.off))) || is_locked(hit_object(app, hit))
}

fn locked_press_id() -> egui::Id {
    egui::Id::unique("doc4me_locked_object_press")
}

/// The rounded rectangle's corner radius, for its canvas adjustment handle.
fn corner_of(app: &WordApp, hit: &ObjectHit) -> Option<f32> {
    match hit_object(app, hit)? {
        InlineObject::Shape { kind: doc4me_doc::para::ShapeKind::RoundedRectangle, extra, .. } => {
            Some(doc4me_doc::connector::corner_radius(extra.corner, hit.rect.w, hit.rect.h))
        }
        _ => None,
    }
}

/// The story of the selected text box, a picked canvas member too.
fn selected_text_box(app: &WordApp) -> Option<u32> {
    let member = doc4me_engine::cmd::canvas::selected_member(&app.session).map(|(pos, _, o)| (pos, o));
    match member.or_else(|| selected(app))? {
        (_, InlineObject::Shape { story: Some(id), .. }) if app.session.doc.parts.get(id).is_some_and(|p| p.kind == PartKind::TextBox) => Some(*id),
        _ => None,
    }
}

/// The object showing a frame, and whether its text is being edited (caret in a text box).
pub fn active(app: &WordApp, layout: &DocLayout) -> Option<(ObjectHit, bool)> {
    let hint = app.session.page_hint;
    if let Some((pos, _)) = selected(app) {
        let whole = layout.object(&pos, hint)?;
        let picked = doc4me_engine::cmd::canvas::selected_member(&app.session)
            .and_then(|(_, index, _)| member_hits(app, &whole).find(|m| m.member == Some(index)));
        return Some((picked.unwrap_or(whole), false));
    }
    match app.session.sel.focus.story {
        StoryRef::Part(id) if crate::canvas::in_text_box(app) => layout.text_box(id, hint).map(|o| (o, true)),
        _ => None,
    }
}

fn screen(pages: &[Rect], scale: f32, page: usize, r: doc4me_geom::Rect) -> Option<Rect> {
    pages.get(page).map(|p| frame::to_screen(*p, scale, r))
}

/// Pressing, dragging, releasing or double-clicking on an object (or a frame handle). Returns
/// true when it was about an object, so the text doesn't also get it.
pub fn pointer(app: &mut WordApp, ui: &Ui, resp: &egui::Response, pages: &[Rect], layout: &DocLayout, scale: f32, at: Pos2) -> bool {
    if let Some(taken) = crate::crop::pointer(app, ui, resp, pages, layout, scale, at) {
        return taken;
    }
    if let Some((press, reported)) = ui.ctx().data(|d| d.get_temp::<(Pos2, bool)>(locked_press_id())) {
        if !ui.input(|i| i.pointer.primary_down()) {
            ui.ctx().data_mut(|d| d.remove::<(Pos2, bool)>(locked_press_id()));
        } else {
            if !reported && at.distance(press) > 4.0 {
                app.status(format!("{}: {}", tl!("Locked"), tl!("Unlock")));
                ui.ctx().data_mut(|d| d.insert_temp(locked_press_id(), (press, true)));
            }
            return true;
        }
    }
    // The press went to the text over a Behind Text object: dragged from there, the object moves.
    if let Some((object, press)) = app.canvas.behind_press.take()
        && ui.input(|i| i.pointer.primary_down())
    {
        if at.distance(press) < frame::DRAG_START {
            app.canvas.behind_press = Some((object, press));
        } else {
            app.canvas.cancel_text_drag();
            select_hit(app, &object);
            app.session.page_hint = object.page;
            let (min, picture) = match hit_object(app, &object) {
                Some(o) => (doc4me_engine::cmd::objects::min_size(o), matches!(o, InlineObject::Image { .. })),
                None => return true,
            };
            let drag = Drag::new(Grab::Move, object.page, object.rect, object.spin.deg, press);
            app.canvas.obj_drag =
                Some(ObjectDrag { drag, object, min, picture, copy: false, click_adds: false, end: None, guides: Vec::new(), free_at: None });
        }
    }
    if let Some(mut d) = app.canvas.obj_drag.take() {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return true; // cancelled: dropped without a change
        }
        if let Some((which, _)) = d.end {
            if ui.input(|i| i.pointer.primary_down()) {
                if let Some((_, x, y)) = crate::canvas::page_at(pages, layout, scale, at).filter(|(p, ..)| *p == d.object.page) {
                    d.end = Some((which, (x, y)));
                    d.drag.moved = true;
                }
                app.canvas.obj_drag = Some(d);
            } else if d.drag.moved
                && let Some((_, (x, y))) = d.end
            {
                let key = if which { "end" } else { "start" };
                let _ = app.run_keep_view("shape.connect", json!({key: {"x": x, "y": y, "page": d.object.page}}));
            }
            return true;
        }
        if ui.input(|i| i.pointer.primary_down()) {
            let mods = ui.input(|i| i.modifiers);
            let here = Some((at, mods.shift, mods.command));
            if d.drag.moved && !mods.alt && d.free_at == here {
                app.canvas.obj_drag = Some(d);
                return true;
            }
            d.free_at = here.filter(|_| mods.alt);
            // A canvas member moves, it isn't copied.
            d.copy = ui.input(|i| i.modifiers.command) && d.drag.grab == Grab::Move && d.object.member.is_none();
            let shift = ui.input(|i| i.modifiers.shift);
            if d.drag.grab == Grab::Rotate {
                d.drag.turn_to(at, pages, scale, shift);
            } else if d.drag.grab == Grab::Corner {
                d.drag.corner_to(at, pages, scale);
            } else {
                // Pictures keep their proportions from a corner unless Shift; shapes only with Shift.
                d.drag.update(at, pages, scale, d.min, d.picture != shift);
                d.guides.clear();
                // Ctrl+Shift moves the copy straight across or straight down.
                let across = (d.copy && shift && d.drag.moved && d.object.floating()).then(|| d.drag.along_axis(at, scale));
                let free = ui.input(|i| i.modifiers.alt);
                let g = if free || !d.drag.moved { None } else { grid(app, layout, d.drag.to_page, scale) };
                if let Some(g) = g {
                    snap_to_grid(&mut d, &g);
                } else if d.drag.grab == Grab::Move && d.drag.moved && app.ui.alignment_guides && !free {
                    snap_move(layout, &mut d, scale);
                } else if d.drag.moved && app.ui.alignment_guides && !free {
                    let ratio = d.picture != shift;
                    snap_resize(layout, &mut d, scale, ratio);
                }
                if let Some(across) = across {
                    // Snapping keeps to the axis.
                    let (start, axis) = (d.drag.start, if across { guides::Axis::X } else { guides::Axis::Y });
                    if across {
                        d.drag.rect.y = start.y
                    } else {
                        d.drag.rect.x = start.x
                    }
                    d.guides.retain(|g| g.axis == axis);
                }
            }
            app.canvas.obj_drag = Some(d);
        } else if !d.drag.moved && d.click_adds {
            let _ = app.run_keep_view("select.addObject", json!({"pos": d.object.pos()}));
        } else {
            drop(app, &d);
        }
        return true;
    }
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && resp.contains_pointer();
    if app.canvas.link_from.is_some() && (pressed || ui.input(|i| i.key_pressed(egui::Key::Escape))) {
        link_click(app, layout, pages, scale, at, pressed);
        return true;
    }
    let multi = resp.double_clicked() || resp.triple_clicked();
    if !(pressed || multi) {
        return false;
    }
    // A selected connector's end: drag it to glue it.
    if pressed && let Some((object, which)) = connector_end_at(app, layout, pages, scale, at) {
        let drag = Drag::new(Grab::Move, object.page, object.rect, 0.0, at);
        app.canvas.obj_drag = Some(ObjectDrag {
            drag,
            object,
            min: 0.0,
            picture: false,
            copy: false,
            click_adds: false,
            end: Some((which, (0.0, 0.0))),
            guides: Vec::new(),
            free_at: None,
        });
        return true;
    }
    // Ctrl/⌘+click on a linked picture, shape or text box follows its link, as on linked text.
    if pressed
        && ui.input(|i| i.modifiers.command && !i.modifiers.shift)
        && let Some((link, _)) = link_at(app, layout, pages, scale, at)
    {
        crate::canvas::follow_link(app, &link);
        return true;
    }
    let Some((object, grab)) = grab_at(app, layout, pages, scale, at) else {
        // A Behind Text object under the text: a click edits the text, a drag moves the object.
        if pressed && !multi && !ui.input(|i| i.modifiers.any()) {
            app.canvas.behind_press = behind_at(app, layout, pages, scale, at).map(|object| (object, at));
        }
        return false;
    };
    // Double-click an online video to watch it (Word plays it in place; Doc4Me opens the browser).
    if multi && !pressed && grab == Grab::Move && doc4me_engine::cmd::objects::selected_video(&app.session).is_some() {
        let _ = app.run("picture.playVideo", json!({}));
        return true;
    }
    // Shift/Ctrl+click adds an object to the selected ones (or takes it out), for Group.
    let adding = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    // Added to a selection, a canvas goes in whole.
    let whole = if adding && object.member.is_some() { layout.object(&object.pos(), object.page) } else { None };
    let object = whole.unwrap_or(object);
    let both = ui.input(|i| i.modifiers.shift && i.modifiers.command);
    let already_selected = selected(app).is_some_and(|(pos, _)| pos == object.pos()) || (both && is_picked(app, &object));
    // Ctrl+Shift on the selected object can be either: the release tells (`click_adds`).
    let click_adds = already_selected && grab == Grab::Move && both && !fixed(app, &object) && !locked(app, &object) && movable(app, &object);
    if pressed && adding && !click_adds && grab == Grab::Move && selected(app).is_some() && (!already_selected || ui.input(|i| i.modifiers.shift)) {
        let _ = app.run_keep_view("select.addObject", json!({"pos": object.pos()}));
        return true;
    }
    if pressed {
        // A frame handle belongs to what is selected already.
        if !click_adds && (!is_selected(app, &object) || !app.session.also_selected.is_empty()) {
            select_hit(app, &object);
        }
        // A header or footer picture repeats on every page: the frame shows on the copy clicked.
        app.session.page_hint = object.page;
        let (min, picture) = match selected(app).and_then(|_| hit_object(app, &object)) {
            Some(o) => (doc4me_engine::cmd::objects::min_size(o), matches!(o, InlineObject::Image { .. })),
            None => return true,
        };
        if locked(app, &object) {
            ui.ctx().data_mut(|d| d.insert_temp(locked_press_id(), (at, false)));
            return true;
        }
        // Objects in table cells can be selected and resized, not moved; charts neither.
        if !fixed(app, &object) && (grab != Grab::Move || movable(app, &object)) {
            let copy = grab == Grab::Move && object.member.is_none() && ui.input(|i| i.modifiers.command);
            let drag = Drag::new(grab, object.page, object.rect, object.spin.deg, at).with_corner(corner_of(app, &object).unwrap_or(0.0));
            app.canvas.obj_drag = Some(ObjectDrag { drag, object, min, picture, copy, click_adds, end: None, guides: Vec::new(), free_at: None });
        }
    }
    true
}

/// Create Link's click: link the box it started from to the text box under `at` (anywhere on it),
/// if `pressed`; either way, linking is over.
fn link_click(app: &mut WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2, pressed: bool) {
    let Some(from) = app.canvas.link_from.take() else { return };
    if !pressed {
        return;
    }
    let target = crate::canvas::page_at(pages, layout, scale, at).and_then(|(page, x, y)| {
        layout.find_object(page, |o| o.page == page && o.text_box.is_some() && o.rect.contains(doc4me_geom::Point::new(x, y)))
    });
    let Some(target) = target else {
        app.status(tl!("Not linked: click a text box"));
        return;
    };
    let end = Pos { off: from.off + OBJ.len_utf8(), ..from.clone() };
    let _ = app.run_keep_view("select.range", json!({"anchor": from, "focus": end}));
    if let Err(e) = app.run("shape.link", json!({"target": target.pos()})) {
        app.status(e);
    }
}

/// Right-click at `at`: the picture, shape or text box under it becomes the selection (as a click
/// would, without a drag), so the context menu acts on it. Returns whether there was one.
pub fn select_at(app: &mut WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) -> bool {
    if crate::canvas::editing_header_footer(app, layout) {
        return false;
    }
    let Some((object, _)) = grab_at(app, layout, pages, scale, at) else { return false };
    // Already selected (alone or among several picked for Group): keep the selection.
    let picked = doc4me_engine::cmd::objects::picked_objects(&app.session);
    if !(is_selected(app, &object) || (picked.len() > 1 && picked.contains(&object.pos()))) {
        select_hit(app, &object);
    }
    true
}

/// The hyperlink of the picture, shape or text box under `at` (Insert › Link with it selected, or
/// read from the file) with its ScreenTip: what hovering shows and Ctrl/⌘+click follows.
pub(crate) fn link_at(app: &WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) -> Option<(String, Option<String>)> {
    let object = match grab_at(app, layout, pages, scale, at) {
        Some((object, Grab::Move)) => object,
        Some(_) => return None,
        // Inside a text box its text is what a click reaches, but the box's own link comes first.
        None => {
            let (page, x, y) = crate::canvas::page_at(pages, layout, scale, at)?;
            let StoryRef::Part(id) = layout.story_at(page, x, y)? else { return None };
            layout.text_box(id, page)?
        }
    };
    let pos = object.pos();
    let props = app.session.doc.para_at(&pos)?.props_of_char(pos.off);
    let link = props.link.clone().filter(|l| !l.is_empty())?;
    Some((link, props.link_tooltip().map(|t| t.chars().take(500).collect())))
}

/// What a press at `at` would grab: a handle of the shown frame, else an object of the story
/// being edited (body, or the header/footer).
fn grab_at(app: &WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) -> Option<(ObjectHit, Grab)> {
    let story = active_story(app, layout);
    // A line's own handles are its ends (`connector_end_at`).
    let framed = connector_ends(app, layout).is_none();
    let handle = active(app, layout).filter(|(o, _)| framed && o.story == story && !fixed(app, o)).and_then(|(o, _)| {
        let f = screen(pages, scale, o.page, o.rect)?;
        if turnable(app, &o) && frame::rotate_handle_at(f, o.spin.deg, at) {
            return Some((o, Grab::Rotate));
        }
        if let Some(radius) = corner_of(app, &o) {
            let corner = frame::corner_handle(f, o.spin.deg, radius * scale);
            if frame::corner_handle_wins(f, o.spin.deg, corner, at) {
                return Some((o, Grab::Corner));
            }
        }
        frame::handle_at(f, o.spin.deg, at).map(|h| (o, Grab::Resize(h)))
    });
    handle.or_else(|| {
        let (page, x, y) = crate::canvas::page_at(pages, layout, scale, at)?;
        // Selectable: body objects (table cells too) or the header/footer's own objects;
        // notes' objects aren't yet.
        let edge = EDGE / scale.max(0.01);
        let o = layout.object_at_in(page, x, y, edge, story)?;
        // Inside a canvas, the member there.
        Some((member_at(app, &o, x, y, edge).unwrap_or(o), Grab::Move))
    })
}

/// Whether an object of the story being edited is what a press at `at` would grab, so its text
/// doesn't get it.
pub(crate) fn covers(app: &WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) -> bool {
    grab_at(app, layout, pages, scale, at).is_some()
}

/// The topmost Behind Text picture, shape or group of the story being edited under `at`, where text
/// covers it: a press there is for the text, and a drag for the object.
fn behind_at(app: &WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) -> Option<ObjectHit> {
    let story = active_story(app, layout);
    let (page, x, y) = crate::canvas::page_at(pages, layout, scale, at)?;
    let edge = EDGE / scale.max(0.01);
    let moves = |o: &InlineObject| matches!(o, InlineObject::Image { .. } | InlineObject::Group { .. } | InlineObject::Shape { story: None, .. });
    layout.find_object_on_page(page, |o| {
        o.story == story
            && o.behind()
            && movable(app, o)
            && !fixed(app, o)
            && hit_object(app, o).is_some_and(moves)
            && o.rect.expand(edge).contains(o.unspin(x, y))
    })
}

/// Objects that can be dragged to a new place: those in the own paragraphs of the body or of a
/// header/footer.
fn movable(app: &WordApp, o: &ObjectHit) -> bool {
    // A canvas member moves inside its canvas, wherever the canvas is.
    (o.member.is_some() || o.path.depth() == 0) && selectable_story(app, o.story)
}

/// The drawing grid used while View › Gridlines is on.
struct Grid {
    origin: (f32, f32),
    step: (f32, f32),
}

impl Grid {
    fn snap(v: f32, origin: f32, step: f32) -> f32 {
        if step.is_finite() && step > 0.0 && v.is_finite() { origin + ((v - origin) / step).round() * step } else { v }
    }
    fn x(&self, v: f32) -> f32 {
        Self::snap(v, self.origin.0, self.step.0)
    }
    fn y(&self, v: f32) -> f32 {
        Self::snap(v, self.origin.1, self.step.1)
    }
}

fn grid(app: &WordApp, layout: &DocLayout, page: usize, scale: f32) -> Option<Grid> {
    if !app.session.view.gridlines || app.session.view.mode != doc4me_layout::ViewMode::Print || app.session.view.read_mode {
        return None;
    }
    let pg = layout.pages.get(page)?;
    let sections = app.session.doc.sections();
    let section = sections.get(pg.section).map(|(_, s)| *s);
    let size = app.session.doc.styles.resolve_char(Some("Normal"), &Default::default()).size;
    let steps = match section.and_then(|s| s.grid_line_pitch().map(|line| (s, line))) {
        Some((s, line)) => (
            s.grid_char_pitch(size).map_or(f32::INFINITY, |space| crate::canvas::drawing_grid_step(space, scale)),
            crate::canvas::drawing_grid_step(line, scale),
        ),
        None => (
            crate::canvas::drawing_grid_step(app.session.doc.settings.grid_h, scale),
            crate::canvas::drawing_grid_step(app.session.doc.settings.grid_v, scale),
        ),
    };
    Some(Grid { origin: (pg.body.x, pg.body.y), step: steps })
}

fn snap_to_grid(d: &mut ObjectDrag, g: &Grid) {
    let r = &mut d.drag.rect;
    match d.drag.grab {
        Grab::Move => (r.x, r.y) = (g.x(r.x), g.y(r.y)),
        Grab::Resize(h) if d.object.spin.is_identity() => {
            let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.right(), r.bottom());
            let min = d.min.max(0.0);
            match h.x {
                -1 => x0 = g.x(x0).min(x1 - min),
                1 => x1 = g.x(x1).max(x0 + min),
                _ => {}
            }
            match h.y {
                -1 => y0 = g.y(y0).min(y1 - min),
                1 => y1 = g.y(y1).max(y0 + min),
                _ => {}
            }
            *r = doc4me_geom::Rect::new(x0, y0, x1 - x0, y1 - y0);
        }
        _ => {}
    }
}

fn snap_move(layout: &DocLayout, d: &mut ObjectDrag, scale: f32) {
    let Some(pg) = layout.pages.get(d.drag.to_page) else { return };
    let candidates = guides::candidates(paper_width(pg), pg.h, pg.body, snap_targets(pg, &d.object));
    let s = guides::snap(d.object.spin.bounds(d.drag.rect), &candidates, guides::SNAP_SCREEN / scale.max(0.01));
    d.drag.rect.x += s.dx;
    d.drag.rect.y += s.dy;
    d.guides = s.lines;
}

fn snap_resize(layout: &DocLayout, d: &mut ObjectDrag, scale: f32, ratio: bool) {
    let Grab::Resize(h) = d.drag.grab else { return };
    if !d.object.spin.is_identity() {
        return;
    }
    let Some(pg) = layout.pages.get(d.drag.page) else { return };
    let candidates = guides::candidates(paper_width(pg), pg.h, pg.body, snap_targets(pg, &d.object));
    let (rect, lines) = guides::snap_resize(d.drag.rect, (h.x, h.y), &candidates, guides::SNAP_SCREEN / scale.max(0.01), ratio, d.min.max(1.0));
    d.drag.rect = rect;
    d.guides = lines;
}

fn paper_width(pg: &doc4me_layout::Page) -> f32 {
    (pg.w - pg.markup).max(0.0)
}

fn snap_targets(pg: &doc4me_layout::Page, me: &ObjectHit) -> Vec<doc4me_geom::Rect> {
    let pos = me.pos();
    let own = me.text_box.map(StoryRef::Part);
    pg.items
        .iter()
        .chain(&pg.header)
        .chain(&pg.footer)
        .filter_map(|it| match it {
            doc4me_layout::Placed::Object { rect, spin, story, path, off, wrap, .. }
                if *wrap != Wrap::Inline && !(*story == pos.story && *path == pos.path && *off == pos.off) && Some(*story) != own =>
            {
                Some(spin.bounds(*rect))
            }
            _ => None,
        })
        .collect()
}

fn paint_guide_lines(lines: &[guides::Guide], page: usize, painter: &Painter, t: &Tokens, layout: &DocLayout, pages: &[Rect], scale: f32) {
    let Some(p) = pages.get(page) else { return };
    let right = layout.pages.get(page).map_or(p.max.x, |pg| (p.min.x + paper_width(pg) * scale).min(p.max.x));
    let stroke = egui::Stroke::new(1.0, t.guide);
    for g in lines {
        let ends = match g.axis {
            guides::Axis::X => [egui::pos2(p.min.x + g.at * scale, p.min.y), egui::pos2(p.min.x + g.at * scale, p.max.y)],
            guides::Axis::Y => [egui::pos2(p.min.x, p.min.y + g.at * scale), egui::pos2(right, p.min.y + g.at * scale)],
        };
        painter.line_segment(ends, stroke);
    }
}

fn paint_guides(d: &ObjectDrag, painter: &Painter, t: &Tokens, layout: &DocLayout, pages: &[Rect], scale: f32) {
    paint_guide_lines(&d.guides, d.drag.to_page, painter, t, layout, pages, scale);
}

/// Commit a finished drag as one command.
fn drop(app: &mut WordApp, d: &ObjectDrag) {
    if !d.drag.moved {
        return;
    }
    let r = d.drag.rect;
    let params = match d.drag.grab {
        Grab::Rotate => {
            let _ = app.run_keep_view("arrange.rotation", json!({"degrees": d.drag.deg}));
            return;
        }
        Grab::Corner => {
            let _ = app.run_keep_view("shape.cornerRadius", json!({"radius": d.drag.corner}));
            return;
        }
        Grab::Move if d.copy => {
            // Ctrl+Shift kept the other selected objects: the copy is of the one dragged.
            if d.click_adds && (!is_selected(app, &d.object) || !app.session.also_selected.is_empty()) {
                select_hit(app, &d.object);
            }
            let _ = app.run_keep_view("arrange.copyTo", json!({"page": d.drag.to_page, "x": r.x, "y": r.y}));
            return;
        }
        Grab::Move => json!({"page": d.drag.to_page, "x": r.x, "y": r.y}),
        // An inline object stays in the text; a floating one keeps its far edges put.
        Grab::Resize(_) if d.object.floating() && movable(app, &d.object) => {
            json!({"width": r.w, "height": r.h, "page": d.drag.page, "x": r.x, "y": r.y})
        }
        Grab::Resize(_) => json!({"width": r.w, "height": r.h}),
    };
    let _ = app.run_keep_view("arrange.bounds", params);
}

/// Draw the frame of the active object, or the drag preview.
pub fn paint(app: &WordApp, painter: &Painter, t: &Tokens, layout: &DocLayout, pages: &[Rect], scale: f32) {
    if crate::crop::paint(app, painter, t, layout, pages, scale) {
        return;
    }
    if let Some(d) = app.canvas.obj_drag.as_ref().filter(|d| d.end.is_some()) {
        paint_end_drag(app, d, painter, t, layout, pages, scale);
        return;
    }
    if !app.canvas.obj_drag.as_ref().is_some_and(|d| d.drag.moved)
        && let Some((o, a, b)) = connector_ends(app, layout)
    {
        // A line or connector: a handle at each end (filled when glued).
        let glued = match selected(app) {
            Some((_, InlineObject::Shape { extra, .. })) => (extra.start.is_some(), extra.end.is_some()),
            _ => (false, false),
        };
        for (p, on) in [(a, glued.0), (b, glued.1)] {
            if let Some(c) = point_on_screen(pages, scale, o.page, p) {
                painter.circle(c, 4.5, if on { t.accent } else { Color32::WHITE }, egui::Stroke::new(1.2, t.accent));
            }
        }
        return;
    }
    // After an arrow key moved it: the same guides and distances as while dragging.
    if app.canvas.obj_drag.is_none()
        && crate::drag_readout::nudged_recently(painter.ctx())
        && let Some((o, _)) = active(app, layout).filter(|(o, _)| o.floating())
        && let (Some(pg), Some(to), Some(page)) = (layout.pages.get(o.page), screen(pages, scale, o.page, o.rect), pages.get(o.page))
    {
        let candidates = guides::candidates(paper_width(pg), pg.h, pg.body, snap_targets(pg, &o));
        let lines = guides::snap(o.spin.bounds(o.rect), &candidates, 0.05).lines;
        paint_guide_lines(&lines, o.page, painter, t, layout, pages, scale);
        let text = crate::drag_readout::readout_text(crate::options::unit(), false, o.rect);
        crate::drag_readout::paint_readout(painter, text, to, *page);
    }
    if let Some(d) = app.canvas.obj_drag.as_ref().filter(|d| d.drag.moved) {
        let Some(to) = screen(pages, scale, d.drag.to_page, d.drag.rect) else { return };
        if d.drag.grab == Grab::Rotate {
            frame::paint_turning(painter, t, to, d.drag.deg);
            return;
        }
        if d.drag.grab == Grab::Corner {
            frame::paint_cornering(painter, t, to, d.drag.deg, d.drag.corner * scale);
            return;
        }
        // The object's own pixels, from its page's cached texture: moved, or scaled for an
        // unturned picture. Resizing reflows a text box (and redraws a shape), so that's just the
        // new outline.
        let turned = !d.object.spin.is_identity();
        let pixels = (d.picture && !turned) || d.drag.grab == Grab::Move;
        if !pixels {
            frame::paint_outline(painter, t, to, d.drag.deg);
        } else if let (Some(tex), Some(pg)) = (app.canvas.page_texture(d.object.page), layout.pages.get(d.object.page)) {
            // A turned object's pixels fill its rotated bounds, which move with it.
            let r = d.object.bounds();
            let (dx, dy) = (d.drag.rect.x - d.drag.start.x, d.drag.rect.y - d.drag.start.y);
            let moved = doc4me_geom::Rect::new(r.x + dx, r.y + dy, r.w, r.h);
            let to = if turned { screen(pages, scale, d.drag.to_page, moved).unwrap_or(to) } else { to };
            let (w, h) = (pg.w.max(1.0), pg.h.max(1.0));
            let uv = Rect::from_min_max(egui::pos2(r.x / w, r.y / h), egui::pos2(r.right() / w, r.bottom() / h));
            painter.image(tex.id(), to, uv, Color32::from_white_alpha(PREVIEW_OPACITY));
        }
        frame::paint(painter, t, to, d.drag.deg, false, false, false);
        if let Some(page) = pages.get(d.drag.to_page) {
            let text = crate::drag_readout::readout_text(crate::options::unit(), matches!(d.drag.grab, Grab::Resize(_)), d.drag.rect);
            crate::drag_readout::paint_readout(painter, text, to, *page);
        }
        paint_guides(d, painter, t, layout, pages, scale);
        return;
    }
    // The others selected along with it (Shift+click): their outlines.
    for p in &app.session.also_selected {
        if let Some(o) = layout.object(p, app.session.page_hint)
            && let Some(f) = screen(pages, scale, o.page, o.rect)
        {
            frame::paint(painter, t, f, o.spin.deg, false, false, false);
        }
    }
    if let Some((o, editing)) = active(app, layout)
        && let Some(f) = screen(pages, scale, o.page, o.rect)
    {
        // Handles where it can be resized and turned (body and header/footer objects,
        // not charts): else a plain frame.
        let handles = selectable_story(app, o.story) && !fixed(app, &o);
        if locked(app, &o) && !editing {
            frame::paint_locked(painter, t, f, o.spin.deg);
        } else {
            frame::paint(painter, t, f, o.spin.deg, editing, handles, handles && turnable(app, &o));
            if handles && let Some(radius) = corner_of(app, &o) {
                frame::paint_corner_handle(painter, t, frame::corner_handle(f, o.spin.deg, radius * scale));
            }
        }
    }
    if let Some(at) = painter.ctx().input(|i| i.pointer.latest_pos()) {
        paint_locked_hover(app, painter, t, layout, pages, scale, at);
    }
}

/// Show the padlock on a locked object the pointer is resting over.
fn paint_locked_hover(app: &WordApp, painter: &Painter, t: &Tokens, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2) {
    let Some((object, _)) = grab_at(app, layout, pages, scale, at) else { return };
    if !locked(app, &object) || selected(app).is_some_and(|(pos, _)| pos == object.pos()) {
        return;
    }
    if let Some(f) = screen(pages, scale, object.page, object.rect) {
        let corners = frame::corners(f, object.spin.deg);
        frame::paint_lock_badge(painter, t, corners[1] + egui::vec2(1.0, -1.0));
    }
}

/// A connector's end being dragged: a line from its other end to the pointer, and the connection
/// sites of the shapes near the pointer (the one it would glue to, filled).
fn paint_end_drag(app: &WordApp, d: &ObjectDrag, painter: &Painter, t: &Tokens, layout: &DocLayout, pages: &[Rect], scale: f32) {
    let Some((which, at)) = d.end.filter(|_| d.drag.moved) else { return };
    let Some((_, a, b)) = connector_ends(app, layout) else { return };
    let fixed = if which { a } else { b };
    let snap = doc4me_engine::cmd::connectors::SNAP;
    let mut best: Option<((f32, f32), f32)> = None;
    // A plain line's ends don't glue.
    let glues = matches!(selected(app), Some((_, InlineObject::Shape { kind, .. })) if kind.is_connector());
    if let Some(pg) = layout.pages.get(d.object.page).filter(|_| glues) {
        for it in &pg.items {
            let doc4me_layout::Placed::Object { rect, spin, story: StoryRef::Body, path, off, .. } = it else { continue };
            let pos = Pos { story: StoryRef::Body, path: path.clone(), off: *off };
            let Some(InlineObject::Shape { kind, .. }) = app.session.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)) else { continue };
            if kind.is_open() || pos == d.object.pos() {
                continue;
            }
            let r = [rect.x, rect.y, rect.w, rect.h];
            // Sites of shapes the pointer is near.
            if at.0 < rect.x - 4.0 * snap || at.0 > rect.right() + 4.0 * snap || at.1 < rect.y - 4.0 * snap || at.1 > rect.bottom() + 4.0 * snap {
                continue;
            }
            for (i, _) in doc4me_doc::connector::sites(*kind, rect.w, rect.h).iter().enumerate() {
                let Some(p) = doc4me_doc::connector::site_point(*kind, r, *spin, i as u32) else { continue };
                let dist = ((p.0 - at.0).powi(2) + (p.1 - at.1).powi(2)).sqrt();
                if let Some(c) = point_on_screen(pages, scale, d.object.page, p) {
                    painter.circle_stroke(c, 3.5, egui::Stroke::new(1.0, t.accent));
                }
                if dist <= snap && best.is_none_or(|b| dist < b.1) {
                    best = Some((p, dist));
                }
            }
        }
    }
    let to = best.map_or(at, |b| b.0);
    if let (Some(f), Some(e)) = (point_on_screen(pages, scale, d.object.page, fixed), point_on_screen(pages, scale, d.object.page, to)) {
        painter.line_segment([f, e], egui::Stroke::new(1.5, t.accent));
        painter.circle(e, 4.5, if best.is_some() { t.accent } else { Color32::WHITE }, egui::Stroke::new(1.2, t.accent));
    }
}

/// The pointer over an object or a handle (or dragging): its cursor.
/// `copies`: Ctrl/⌘ is held, so dragging a selected object places a copy.
pub fn cursor(app: &WordApp, layout: &DocLayout, pages: &[Rect], scale: f32, at: Pos2, copies: bool) -> Option<egui::CursorIcon> {
    if let Some(c) = crate::crop::cursor(app, layout, pages, scale, at) {
        return Some(c);
    }
    if let Some(d) = &app.canvas.obj_drag {
        return Some(match d.drag.grab {
            _ if d.end.is_some() => egui::CursorIcon::Crosshair,
            Grab::Move if d.copy => egui::CursorIcon::Copy,
            grab => grab.cursor(),
        });
    }
    if connector_end_at(app, layout, pages, scale, at).is_some() {
        return Some(egui::CursorIcon::Crosshair);
    }
    let (object, grab) = grab_at(app, layout, pages, scale, at)?;
    Some(if fixed(app, &object) {
        egui::CursorIcon::Default
    } else if copies && grab == Grab::Move && object.member.is_none() && is_picked(app, &object) && movable(app, &object) {
        egui::CursorIcon::Copy
    } else {
        grab.cursor()
    })
}

/// Keys for a selected object: arrows nudge a floating one; typing or Enter goes into a text box.
/// Returns true if handled.
pub fn key(app: &mut WordApp, key: egui::Key, m: egui::Modifiers) -> bool {
    if crate::crop::key(app, key) {
        return true;
    }
    if selected(app).is_none() {
        return false;
    }
    let step = if m.ctrl || m.alt || m.command { NUDGE_FINE } else { NUDGE };
    let (dx, dy) = match key {
        egui::Key::ArrowLeft => (-step, 0.0),
        egui::Key::ArrowRight => (step, 0.0),
        egui::Key::ArrowUp => (0.0, -step),
        egui::Key::ArrowDown => (0.0, step),
        egui::Key::Enter => return enter_text_box(app),
        _ => return false,
    };
    // Inline objects move with the text: arrows move the caret as usual.
    let moved = app.run("arrange.nudge", json!({"dx": dx, "dy": dy})).is_ok();
    if moved && let Some(ctx) = &app.ctx {
        crate::drag_readout::mark_nudge(ctx);
    }
    moved
}

/// With a text box selected, put the caret at the end of its text (typing goes there).
pub fn enter_text_box(app: &mut WordApp) -> bool {
    let Some(id) = selected_text_box(app) else { return false };
    // A box linked from another shows (and edits) the first box's story.
    let id = app.session.doc.text_box_chain(id).and_then(|c| c.first().copied()).unwrap_or(id);
    let end = app.session.doc.end_of(StoryRef::Part(id));
    app.run("caret.set", json!({"pos": end})).is_ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use doc4me_doc::para::{InlineObject, ShapeKind};
    use doc4me_doc::{Document, Pos};

    use super::*;

    /// An app whose first paragraph holds `obj`, and where it's laid out.
    fn app_with(obj: InlineObject) -> (WordApp, ObjectHit) {
        let mut app = WordApp::new(doc4me_engine::Session::new(Document::new()), crate::Services::default());
        app.session.doc.insert_object(&Pos::body(0, 0), obj, &Default::default()).unwrap();
        let hit = app.session.layout().object(&Pos::body(0, 0), 0).expect("laid out");
        (app, hit)
    }

    #[test]
    fn charts_get_no_handles_or_drag_but_shapes_do() {
        let chart =
            InlineObject::Graphic { w: 200.0, h: 100.0, alt: String::new(), float: Default::default(), graphic: Arc::new(Default::default()) };
        let (app, hit) = app_with(chart);
        assert!(fixed(&app, &hit));
        let shape = InlineObject::Shape {
            kind: ShapeKind::Rectangle,
            w: 50.0,
            h: 50.0,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float: Default::default(),
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        let (app, hit) = app_with(shape);
        assert!(!fixed(&app, &hit));
    }
}

#[cfg(test)]
#[path = "window_tests/objects.rs"]
mod window_objects;
