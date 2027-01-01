//! Picture Format, Shape Format and Arrange: commands on the selected inline object.
//!
//! The selected object is the first picture/shape inside the selection (or right before the
//! caret). Picture adjustments re-encode the bitmap (originals are kept for Reset Picture).

use doc4me_doc::para::{Float, InlineObject, Wrap, WrapText};
use doc4me_doc::props::{Rgb, TextVert, VAlign};
use doc4me_doc::{Pos, StoryRef, TextBody};
use doc4me_geom::Spin;
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// What `shape.outline` changes about one end's arrowhead; what is `None` stays as it is.
#[derive(Clone, Copy)]
struct ArrowChange {
    on: bool,
    kind: Option<doc4me_doc::connector::ArrowKind>,
    width: Option<doc4me_doc::connector::ArrowSize>,
    length: Option<doc4me_doc::connector::ArrowSize>,
}

impl ArrowChange {
    fn apply(self, on: &mut bool, style: &mut doc4me_doc::connector::ArrowStyle) {
        *on = self.on;
        style.kind = self.kind.unwrap_or(style.kind);
        style.width = self.width.unwrap_or(style.width);
        style.length = self.length.unwrap_or(style.length);
    }
}

/// The arrowhead parameter `key`: a kind, or an object with a kind, width and length.
fn arrow_params(v: &Value, key: &str) -> Result<Option<ArrowChange>, CmdError> {
    use doc4me_doc::connector::{ArrowKind, ArrowSize};
    let Some(a) = v.get(key).filter(|a| !a.is_null()) else { return Ok(None) };
    let word = |name: &str| -> Result<Option<&str>, CmdError> {
        match a.get(name) {
            None => Ok(None),
            Some(w) => w.as_str().map(Some).ok_or_else(|| CmdError::Params(format!("`{key}.{name}` must be a word"))),
        }
    };
    let kind = match a.as_str() {
        Some(k) => Some(k),
        None if a.is_object() => word("kind")?,
        None => return Err(CmdError::Params(format!("`{key}`: a kind, or an object with a kind, width and length"))),
    };
    let size = |name: &str| match word(name)? {
        None => Ok(None),
        Some(w @ ("sm" | "med" | "lg")) => Ok(Some(ArrowSize::from_ooxml(w))),
        Some(w) => Err(CmdError::Params(format!("`{key}.{name}`: sm, med or lg, not `{w}`"))),
    };
    let known = match kind {
        None | Some("none") => None,
        Some(k @ ("triangle" | "stealth" | "diamond" | "oval" | "arrow")) => Some(ArrowKind::from_ooxml(k)),
        Some(k) => return Err(CmdError::Params(format!("`{key}`: none, triangle, stealth, diamond, oval or arrow, not `{k}`"))),
    };
    Ok(Some(ArrowChange { on: kind != Some("none"), kind: known, width: size("width")?, length: size("length")? }))
}

fn has_picture(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, InlineObject::Image { .. })) => None,
        _ => Some("select a picture first"),
    }
}
/// The online video the selected picture stands for.
pub fn selected_video(s: &Session) -> Option<std::sync::Arc<doc4me_doc::video::WebVideo>> {
    match selected(s) {
        Some((_, InlineObject::Image { video, .. })) => video,
        _ => None,
    }
}
fn has_object(s: &Session) -> Option<&'static str> {
    if selected(s).is_some() { None } else { Some("select a picture or shape first") }
}
fn has_embedded_file(s: &Session) -> Option<&'static str> {
    embedded_file(s).err()
}

fn embedded_file(s: &Session) -> Result<(String, std::sync::Arc<Vec<u8>>), &'static str> {
    const PACKAGE: &str = "/relationships/package";
    const OLE_OBJECT: &str = "/relationships/oleObject";
    let Some((_, InlineObject::Image { ole: Some(object), .. })) = selected(s) else {
        return Err("select an embedded object first");
    };
    let package = object.refs.iter().filter(|r| !r.external && r.kind.ends_with(PACKAGE)).find_map(|r| {
        let part = r.target.trim_start_matches('/');
        s.doc.passthrough.get(part).map(|bytes| (part, std::sync::Arc::clone(bytes)))
    });
    if let Some((part, bytes)) = package {
        return Ok((part.to_string(), bytes));
    }
    match object.refs.iter().filter(|r| r.kind.ends_with(OLE_OBJECT)).map(|r| r.external).reduce(|a, b| a || b) {
        Some(true) => Err("this object is linked to a file outside the document, not stored in it"),
        Some(false) => Err("this object is stored in an older format whose file can't be saved yet"),
        None => Err("this picture holds no embedded file"),
    }
}

/// The file the selected embedded object holds: its name and contents.
#[derive(Clone)]
pub struct EmbeddedFile {
    pub name: String,
    /// The package part that holds it, which says which object it is.
    pub part: String,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

impl std::fmt::Debug for EmbeddedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedFile").field("name", &self.name).field("part", &self.part).field("bytes", &self.bytes.len()).finish()
    }
}

/// The embedded file kept as `part` ([`EmbeddedFile::part`]), if it is still in the document: a
/// question about it is answered later, when something else may be selected.
pub fn embedded_part(s: &Session, part: &str) -> Option<EmbeddedFile> {
    let bytes = s.doc.passthrough.get(part)?;
    Some(EmbeddedFile { name: file_name(part), part: part.to_string(), bytes: std::sync::Arc::clone(bytes) })
}

/// The selected embedded object's file, or why there is none to save or open.
pub fn selected_embedded_file(s: &Session) -> Result<EmbeddedFile, &'static str> {
    let (part, bytes) = embedded_file(s)?;
    Ok(EmbeddedFile { name: file_name(&part), part, bytes })
}

/// A package part's file name, whatever separators its path uses.
fn file_name(part: &str) -> String {
    part.rsplit(['/', '\\', ':']).next().filter(|n| !n.is_empty() && *n != "..").unwrap_or("embedded").to_string()
}

fn has_floating(s: &Session) -> Option<&'static str> {
    // A canvas member moves, and is stacked, inside its canvas.
    if super::canvas::active_member(s).is_some() {
        return None;
    }
    match selected(s) {
        Some((_, o)) if is_frozen(&o) => Some(FROZEN),
        Some((_, o)) if o.is_floating() => None,
        _ => Some("select a floating picture or shape first"),
    }
}
/// Stories whose objects can be moved, resized and arranged: the body and headers/footers.
/// Objects in table cells (deeper paths), notes and text boxes stay where their text is.
fn movable_story(s: &Session, story: StoryRef) -> bool {
    match story {
        StoryRef::Body => true,
        StoryRef::Part(id) => s.doc.parts.get(&id).is_some_and(|p| matches!(p.kind, doc4me_doc::PartKind::Header | doc4me_doc::PartKind::Footer)),
    }
}
/// A chart or diagram another program drew, which Doc4Me can't lay out again: it keeps its size,
/// place and wrapping, and can be selected and deleted. One Doc4Me can edit moves like a picture.
pub(super) const FROZEN: &str = "charts and diagrams can't be moved or resized yet";
pub fn is_frozen(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Graphic { graphic, .. } if graphic.chart.is_none() && graphic.smart_art.is_none())
}
/// `has_movable` for turning and flipping: no chart or diagram does, as in Word.
fn has_turnable(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, InlineObject::Graphic { .. })) => Some("charts and diagrams can't be rotated"),
        _ => has_movable(s),
    }
}
/// `has_object` for the geometry commands, which leave a frozen chart or diagram ([`is_frozen`]).
fn has_movable(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, o)) if is_frozen(&o) => Some(FROZEN),
        _ => has_object(s),
    }
}
/// `has_movable` for what places an object in the text (wrapping, position, alignment, Move with
/// Text): not for a member of a drawing canvas.
fn has_placeable(s: &Session) -> Option<&'static str> {
    if super::canvas::active_member(s).is_some() { Some(IN_CANVAS) } else { has_movable(s) }
}
const IN_CANVAS: &str = "a shape inside a drawing canvas is placed by the canvas";
fn has_group(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, o)) if o.is_canvas() => Some("a drawing canvas can't be ungrouped"),
        // Ink read from a group is saved as a member of one: on its own it would be lost.
        Some((_, InlineObject::Group { children, .. }))
            if children
                .iter()
                .any(|c| matches!(&c.obj, InlineObject::Graphic { graphic, .. } if graphic.kind == doc4me_doc::graphic::GraphicKind::Ink)) =>
        {
            Some("a group holding ink can't be ungrouped")
        }
        Some((_, InlineObject::Group { .. })) => None,
        _ => Some("select a group first"),
    }
}
/// Shape Fill and Shape Outline: a shape, or a Drawing Canvas's background and border.
fn has_shape_or_canvas(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, o)) if o.is_canvas() => None,
        _ => has_shape(s),
    }
}
fn can_group(s: &Session) -> Option<&'static str> {
    if picked_objects(s).len() >= 2 { None } else { Some("select two or more pictures or shapes first (Shift+click)") }
}
fn has_shape(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, InlineObject::Shape { .. })) => None,
        _ => Some("select a shape first"),
    }
}
fn has_rounded_rectangle(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, InlineObject::Shape { kind: doc4me_doc::para::ShapeKind::RoundedRectangle, .. })) => None,
        _ => Some("select a rounded rectangle first"),
    }
}

/// Lock or unlock the selected drawing(s); the default toggles their state.
fn lock_object(s: &mut Session, v: &Value) -> CmdResult {
    if let Some((pos, _, _)) = super::canvas::active_member(s) {
        let to = p::bool(v, "locked").unwrap_or(!member_locked(s));
        edit_float(s, &pos, |f| f.locked = to)?;
        // In a locked canvas it stays locked until the canvas is free too.
        if !to {
            super::canvas::unlock(s, &pos)?;
        }
        return Ok(json!({"locked": to, "objects": 1}));
    }
    let mut positions = picked_objects(s);
    if positions.is_empty() {
        positions = selected_or_text_box(s).map(|(p, _)| vec![p]).unwrap_or_default();
    }
    let locked = positions.first().and_then(|p| s.doc.para_at(p)?.object_at(p.off)).and_then(|o| o.frame()).is_some_and(|(_, _, f)| f.locked);
    let to = p::bool(v, "locked").unwrap_or(!locked);
    for pos in &positions {
        edit_float(s, pos, |f| f.locked = to)?;
    }
    Ok(json!({"locked": to, "objects": positions.len()}))
}

/// Whether any selected or picked drawing is locked (commands refuse mixed selections too).
pub fn selection_locked(s: &Session) -> bool {
    if member_locked(s) {
        return true;
    }
    let mut positions = picked_objects(s);
    if positions.is_empty() {
        positions = selected_or_text_box(s).map(|(p, _)| vec![p]).unwrap_or_default();
    }
    !positions.is_empty()
        && positions.iter().any(|p| {
            s.doc.para_at(p).and_then(|para| para.object_at(p.off)).and_then(|object| object.frame()).is_some_and(|(_, _, frame)| frame.locked)
        })
}

/// Whether the canvas member object commands change is locked, on its own or with its canvas.
fn member_locked(s: &Session) -> bool {
    let locked = |o: &InlineObject| o.frame().is_some_and(|(_, _, f)| f.locked);
    super::canvas::active_member(s)
        .is_some_and(|(pos, _, member)| locked(member) || s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).is_some_and(locked))
}

/// Refuse a command that would change a locked selected drawing.
pub fn object_lock_refuses(s: &Session, id: &str) -> bool {
    const FREE: [&str; 6] = ["shape.lock", "object.altText", "picture.altText", "picture.save", "edit.undo", "edit.redo"];
    let object_cmd =
        ["picture.", "shape.", "arrange.", "canvas.", "wordArt.", "chart.", "smartArt.", "object."].iter().any(|prefix| id.starts_with(prefix));
    if !object_cmd || FREE.contains(&id) {
        return false;
    }
    if id != "select.member" && member_locked(s) {
        return true;
    }
    let positions = picked_objects(s);
    if positions.is_empty() {
        selected_or_text_box(s).is_some_and(|(_, o)| o.frame().is_some_and(|(_, _, f)| f.locked))
    } else {
        positions.iter().any(|p| s.doc.para_at(p).and_then(|q| q.object_at(p.off)).and_then(|o| o.frame()).is_some_and(|(_, _, f)| f.locked))
    }
}

pub fn specs() -> Vec<CommandSpec> {
    object_specs().into_iter().map(with_targets).collect()
}

/// `color`: left out, `null` (or "none") for no color, or a color. Anything else is refused before
/// it could take the color away.
fn color_param(v: &Value) -> Result<Option<Option<Rgb>>, CmdError> {
    match v.get("color") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(c)) if c.eq_ignore_ascii_case("none") => Ok(Some(None)),
        Some(c) => {
            let rgb = c.as_str().and_then(Rgb::parse).ok_or_else(|| CmdError::Params("`color`: \"RRGGBB\" or null".into()))?;
            Ok(Some(Some(rgb)))
        }
    }
}

fn object_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("picture.size", "Size", "Picture Format › Size", size).params(r#"{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "scale"?: percent, "original"?: bool} (scale: of the current size, or with original of the picture's original size, its pixels at 96 ppi less what is cropped; original alone restores that size)"#).when(has_movable),
        CommandSpec::new("shape.size", "Size", "Shape Format › Size", size)
            .params(r#"{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "scale"?: percent}"#)
            .when(has_movable),
        CommandSpec::new("shape.rotation", "Rotation", "Shape Format › Arrange", rotation)
            .params(r#"{"degrees": number, "flipH"?: bool, "flipV"?: bool}"#)
            .when(has_turnable),
        // Word's Format Picture and Format Shape: several settings at once, one undo step.
        CommandSpec::new("picture.format", "Format Picture", "Picture Format › Picture Styles", format_picture)
            .params(r#"{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "crop"?: {"left"?, "top"?, "right"?, "bottom"? (fractions 0–0.95, as in picture.crop)}, "brightness"?: -100..100, "contrast"?: -100..100, "transparency"?: 0..100, "rotation"?: degrees, "alt"?: string, "title"?: string, "decorative"?: bool} (brightness, contrast and transparency change the picture from how it is now; without settings it returns the current ones)"#)
            .when(has_picture),
        CommandSpec::new("shape.format", "Format Shape", "Shape Format › Shape Styles", format_shape)
            .params(r#"{"fill"?: "RRGGBB"|null, "line"?: "RRGGBB"|null, "lineWidth"?: pt, "width"?: pt, "height"?: pt, "rotation"?: degrees, "alt"?: string, "title"?: string, "decorative"?: bool} (without settings it returns the current ones)"#)
            .when(has_shape_or_canvas),
        CommandSpec::new("picture.crop", "Crop", "Picture Format › Size", |s, v| {
            let c = [p::f32(v, "left"), p::f32(v, "top"), p::f32(v, "right"), p::f32(v, "bottom")].map(|x| x.unwrap_or(0.0).clamp(0.0, 0.95));
            // The two sides of an axis keep at least 5% of the picture between them.
            let mut c = c;
            for (lo, hi) in [(0, 2), (1, 3)] {
                c[hi] = c[hi].min(0.95 - c[lo]);
            }
            let c = c;
            let size = |k: &str| p::f32(v, k).map(|x| x.clamp(1.0, 4000.0));
            let (nw, nh) = (size("width"), size("height"));
            let keep_scale = p::bool(v, "keepScale").unwrap_or(false);
            with_obj(s, |o| {
                if let InlineObject::Image { crop, w, h, float, .. } = o {
                    // Keeping the scale, the size follows the visible part of the source.
                    let was = *crop;
                    let kept = |len: f32, lo: usize, hi: usize| {
                        let to = len * (1.0 - c[lo] - c[hi]) / (1.0 - was[lo] - was[hi]).max(0.05);
                        (keep_scale && c != was && to.is_finite()).then(|| to.clamp(1.0, 4000.0))
                    };
                    let (nw, nh) = (nw.or(kept(*w, 0, 2)), nh.or(kept(*h, 1, 3)));
                    // When resizing along with a crop, move a floating picture by the amount
                    // trimmed from its left/top edge so the visible part stays in place.
                    let full = |len: f32, lo: f32, hi: f32| len / (1.0 - lo - hi).max(0.05);
                    let (left, top) = (if float.flip_h { 2 } else { 0 }, if float.flip_v { 3 } else { 1 });
                    if let Some(nw) = nw {
                        if float.wrap != Wrap::Inline && float.h_align.is_none() {
                            float.x += (c[left] - crop[left]) * full(nw, c[0], c[2]);
                        }
                        *w = nw;
                    }
                    if let Some(nh) = nh {
                        if float.wrap != Wrap::Inline && float.v_align.is_none() {
                            float.y += (c[top] - crop[top]) * full(nh, c[1], c[3]);
                        }
                        *h = nh;
                    }
                    *crop = c;
                }
            })
        })
        .params(r#"{"left"?, "top"?, "right"?, "bottom"? (fractions of the source 0–0.95; the two sides of an axis keep at least 5% between them), "width"?: pt, "height"?: pt (new display size in the same undo step; a floating picture also moves by what a left/top crop trims, so the visible part stays put), "keepScale"?: bool (size the picture so what shows keeps its scale, instead of filling the old size; width and height win)}"#)
        .when(has_picture),
        // Kept for scripts written before every object had alt text: `object.altText` on a picture.
        CommandSpec::new("picture.altText", "Alt Text", "Picture Format › Accessibility", |s, v| {
            p::req_str(v, "text")?;
            alt_text(s, v)
        })
        .params(r#"{"text": string, "title"?: string, "decorative"?: bool}"#)
        .when(has_picture),
        CommandSpec::new("object.altText", "Alt Text", "Shape Format › Accessibility", alt_text)
            .params(r#"{"text"?: string, "title"?: string, "decorative"?: bool} (the selected picture, shape, text box, group or chart)"#)
            .when(has_object),
        CommandSpec::new("shape.lock", "Lock", "Shape Format › Arrange", lock_object)
            .params(r#"{"locked"?: bool} (default: toggle the selected object or picked objects)"#)
            .when(|s| if selected_or_text_box(s).is_some() { None } else { has_object(s) }),
        CommandSpec::new("picture.corrections", "Corrections", "Picture Format › Adjust", |s, v| {
            let b = p::f32(v, "brightness").unwrap_or(0.0).clamp(-100.0, 100.0);
            let c = p::f32(v, "contrast").unwrap_or(0.0).clamp(-100.0, 100.0);
            let sharpen = p::f32(v, "sharpen").unwrap_or(0.0).clamp(-100.0, 100.0);
            // Replaces the last corrections and those read from the file; all 0 takes them off.
            // Washout is a brightness and contrast too, so these replace it.
            relook(s, move |l| {
                l.light = [b, c, sharpen].iter().any(|x| *x != 0.0).then_some([b, c, sharpen]);
                l.color.take_if(|(mode, _)| mode == "washout");
            })?;
            edit_pic_fx(s, |fx| (fx.bright, fx.contrast) = (0, 0))
        })
        .params(r#"{"brightness"?: -100..100, "contrast"?: -100..100, "sharpen"?: -100..100}"#)
        .when(has_picture),
        CommandSpec::new("picture.color", "Color", "Picture Format › Adjust", |s, v| {
            let mode = p::str(v, "mode").unwrap_or("grayscale").to_string();
            let sat = p::f32(v, "saturation").unwrap_or(100.0);
            let washout = mode == "washout";
            let known = ["grayscale", "sepia", "washout", "blackAndWhite", "tint"].contains(&mode.as_str());
            // One colour change at a time, from the picture's own colours: saturation 100 is those.
            // (Washout is brightness and contrast in Word, in place of the ones the picture has.)
            relook(s, move |l| {
                if washout {
                    l.light = l.light.map(|[_, _, sharpen]| [0.0, 0.0, sharpen]).filter(|[_, _, sharpen]| *sharpen != 0.0);
                }
                l.color = (known || sat != 100.0).then_some((mode, sat));
            })?;
            edit_pic_fx(s, |fx| if washout { (fx.bright, fx.contrast) = (0, 0) })
        })
        .params(r#"{"mode": "grayscale|sepia|washout|blackAndWhite|saturation|tint", "saturation"?: 0..400}"#)
        .when(has_picture),
        CommandSpec::new("picture.iconColor", "Icon Color", "Picture Format › Adjust", |s, v| {
            let c = p::str(v, "color").and_then(Rgb::parse).ok_or_else(|| CmdError::Params("`color` (RRGGBB) is required".into()))?;
            // One colour everywhere, transparency kept: recolours an inserted icon or other
            // one-colour line art without redrawing it.
            adjust(s, move |img| {
                let mut rgba = img.to_rgba8();
                for px in rgba.pixels_mut() {
                    px.0 = [c.0, c.1, c.2, px.0[3]];
                }
                image::DynamicImage::ImageRgba8(rgba)
            })
        })
        .params(r#"{"color": "RRGGBB"}"#)
        .when(has_picture),
        CommandSpec::new("picture.effects", "Artistic Effects", "Picture Format › Adjust", |s, v| {
            // One effect at a time, as in Word: a second one replaces the first.
            let e = p::str(v, "effect").unwrap_or("blur").to_string();
            if !["blur", "sharpen", "invert", "posterize", "pixelate", "none"].contains(&e.as_str()) {
                return Err(CmdError::Params(format!("unknown effect `{e}` (blur|sharpen|invert|posterize|pixelate|none)")));
            }
            relook(s, move |l| l.effect = (e != "none").then_some(e))
        })
        .params(r#"{"effect": "blur|sharpen|invert|posterize|pixelate|none"} (replaces the picture's effect; none takes it off)"#)
        .when(has_picture),
        CommandSpec::new("picture.transparency", "Transparency", "Picture Format › Adjust", |s, v| {
            let t = p::f32(v, "percent").unwrap_or(50.0).clamp(0.0, 100.0);
            // Counted from the picture as it was, not on top of the last one: 0 is opaque again.
            relook(s, move |l| l.transparency = (t > 0.0).then_some(t))?;
            edit_pic_fx(s, |fx| fx.transparency = 0)
        })
        .params(r#"{"percent": 0..100}"#)
        .when(has_picture),
        CommandSpec::new("picture.removeBackground", "Remove Background", "Picture Format › Adjust", |s, v| {
            let tol = p::f32(v, "tolerance").unwrap_or(30.0).clamp(0.0, 255.0);
            adjust(s, move |img| remove_background(img, tol))
        })
        .params(r#"{"tolerance"?: 0..255}"#)
        .when(has_picture),
        CommandSpec::new("picture.compress", "Compress Pictures", "Picture Format › Adjust", |s, v| {
            if ["ppi", "deleteCropped", "all"].iter().any(|k| v.get(k).is_some()) {
                return super::object_sets::compress(s, v);
            }
            let max = p::u64(v, "maxPixels").unwrap_or(1600).clamp(32, 20000) as u32;
            adjust(s, move |img| if img.width().max(img.height()) > max { img.resize(max, max, image::imageops::FilterType::Lanczos3) } else { img })
        })
        .params(r#"{"maxPixels"?: n}, or {"ppi"?: 36–1200 (default 220: pixels per inch at the size shown), "deleteCropped"?: bool (default true), "all"?: bool (every picture in the document; default the selected one)} → {"pictures", "before", "after" (bytes), "ppi"}"#)
        .when(has_picture),
        CommandSpec::new("picture.reset", "Reset Picture", "Picture Format › Adjust", reset).when(has_picture),
        CommandSpec::new("picture.save", "Save as Picture", "Picture › Context Menu", save_picture)
            .params(r#"{"path": string (the extension of the picture's own format is added when missing)} → {"path", "format", "bytes"}"#)
            .when(has_picture),
        CommandSpec::new("object.saveEmbedded", "Save Embedded File As", "Agents", save_embedded)
            .params(r#"{"path"?: string (without it the window's Save dialog opens)} — write the file carried by the selected embedded object. → {"saved", "path", "name", "part", "bytes"}, or {"saved": false, "dialog", …} when the dialog opens"#)
            .when(has_embedded_file)
            .pure(),
        // Online Video (Insert › Media): Word plays the video in place; Doc4Me opens it in the
        // browser (`doc4me_doc::video::WebVideo::watch_url`).
        CommandSpec::new("picture.playVideo", "Play Video", "Picture Format", |s, _| {
            let url = selected_video(s).and_then(|v| v.watch_url()).ok_or_else(|| CmdError::Disabled("the video has no web address".into()))?;
            s.push_ui_request(json!({"openUrl": url}));
            Ok(json!({"url": url}))
        })
        .pure()
        .when(|s| if selected_video(s).is_some() { None } else { Some("select an online video first") }),
        CommandSpec::new("picture.change", "Change Picture", "Picture Format › Adjust", |s, v| {
            let bytes = if let Some(d) = p::str(v, "data") {
                super::insert::base64_decode(d).ok_or_else(|| CmdError::Params("bad base64".into()))?
            } else if let Some(path) = p::str(v, "path") {
                crate::io::read_file(path).map_err(CmdError::Failed)?
            } else {
                return Err(CmdError::Params("`path` or `data` required".into()));
            };
            let (px_w, px_h) = doc4me_render::image_size(&bytes).ok_or_else(|| CmdError::Failed("not a supported image".into()))?;
            super::insert::readable(&bytes)?;
            let ext = super::insert::image_ext(&bytes);
            let key = s.doc.add_media(bytes, ext);
            with_obj(s, |o| {
                if let InlineObject::Image { media, w, h, crop, .. } = o {
                    *media = key.clone();
                    // The new picture keeps the old one's width and takes its own height, so it
                    // isn't stretched into the old frame; the crop was the old picture's.
                    let own = *w * px_h as f32 / px_w as f32;
                    if own.is_finite() && own > 0.0 {
                        *h = own;
                    }
                    *crop = [0.0; 4];
                }
            })
        })
        .params(r#"{"path"?: string, "data"?: base64}"#)
        .when(has_picture),
        CommandSpec::new("picture.style", "Picture Styles", "Picture Format › Picture Styles", |s, v| {
            let style = p::str(v, "style").unwrap_or("simpleFrame").to_string();
            // A style replaces the picture's style and border, as Word's gallery does.
            relook(s, move |l| {
                l.style = Some(style);
                l.border = None;
            })
        })
        .params(r#"{"style": "simpleFrame|thickFrame|rounded|softEdge|shadow"} (replaces the picture's style and border)"#)
        .when(has_picture),
        CommandSpec::new("picture.border", "Picture Border", "Picture Format › Picture Styles", |s, v| {
            let c = color_param(v)?.flatten().unwrap_or(Rgb::BLACK);
            let w = p::u64(v, "width").unwrap_or(4).clamp(1, 200) as u32;
            // Replaces the picture's border, keeping its style.
            relook(s, move |l| l.border = Some((c, w)))
        })
        .params(r#"{"color"?: "RRGGBB", "width"?: px} (replaces the picture's border)"#)
        .when(has_picture),
        CommandSpec::new("arrange.rotate", "Rotate", "Layout › Arrange", |s, v| {
            // Turns and flips are the object's angle and mirroring (DrawingML `a:xfrm`): the
            // picture's pixels are never rewritten. A flip mirrors what is on the page, so a
            // rotated object's angle reverses too.
            let by = match p::str(v, "direction").unwrap_or("right") {
                "left" => Spin::new(270.0, false, false),
                "flipHorizontal" | "flipH" => Spin::new(0.0, true, false),
                "flipVertical" | "flipV" => Spin::new(0.0, false, true),
                "right" => Spin::new(90.0, false, false),
                other => return Err(CmdError::Params(format!("unknown direction `{other}`"))),
            };
            with_float(s, |f| f.set_spin(f.spin().within(by)))
        })
        .params(r#"{"direction": "right|left|flipVertical|flipHorizontal"}  (turns 90° or mirrors the selected picture, shape or text box; its pixels are kept)"#)
        .when(has_turnable),
        CommandSpec::new("arrange.rotation", "Rotation", "Layout › Arrange", rotation)
        .params(r#"{"degrees": number, "flipH"?: bool, "flipV"?: bool}  (the exact angle, clockwise, of the selected picture, shape or text box; normalised to 0–360)"#)
        .when(has_turnable),
        CommandSpec::new("arrange.wrap", "Wrap Text", "Layout › Arrange", |s, v| {
            let wrap: Wrap = serde_json::from_value(v.get("wrap").cloned().unwrap_or(json!("square"))).map_err(|e| CmdError::Params(e.to_string()))?;
            with_float(s, |f| f.wrap = wrap)
        })
        .params(r#"{"wrap": "inline|square|tight|through|topAndBottom|behindText|inFrontOfText"}"#)
        .when(has_placeable),
        CommandSpec::new("arrange.wrapText", "Wrap Text Sides", "Layout › Arrange", |s, v| {
            let side = p::str(v, "side").unwrap_or("bothSides");
            let side = WrapText::from_ooxml(side).ok_or_else(|| CmdError::Params(format!("unknown side \"{side}\"")))?;
            with_float(s, |f| f.wrap_text = side)
        })
        .params(r#"{"side": "bothSides|left|right|largest"}  (the sides of the selected Square, Tight or Through object text flows on; largest: the wider side, line by line)"#)
        .when(has_placeable),
        CommandSpec::new("arrange.moveWithText", "Move with Text", "Layout › Arrange › Wrap Text", |s, v| move_with_text(s, p::bool(v, "value").unwrap_or(true)))
            .params(r#"{"value": bool}  (true: Move with Text, the floating object's vertical position follows its paragraph; false: Fix Position on Page. It stays where it is)"#)
            .when(|s| if super::canvas::active_member(s).is_some() { Some(IN_CANVAS) } else { has_floating(s) }),
        CommandSpec::new("arrange.position", "Position", "Layout › Arrange", |s, v| {
            let preset = p::str(v, "preset").unwrap_or("middleCenter").to_string();
            let (x, y) = (p::f32(v, "x"), p::f32(v, "y"));
            let sect = super::page::sect(s);
            let size = selected_size(s).unwrap_or((72.0, 72.0));
            with_float(s, |f| {
                if f.wrap == Wrap::Inline {
                    f.wrap = Wrap::Square;
                }
                f.h_rel = doc4me_doc::para::Anchor::Margin;
                f.v_rel = doc4me_doc::para::Anchor::Margin;
                (f.h_align, f.v_align) = (None, None);
                let (tw, th) = (sect.text_width(), sect.text_height());
                let col = if preset.ends_with("Left") { 0.0 } else if preset.ends_with("Right") { tw - size.0 } else { (tw - size.0) / 2.0 };
                let row = if preset.starts_with("top") { 0.0 } else if preset.starts_with("bottom") { th - size.1 } else { (th - size.1) / 2.0 };
                f.x = x.unwrap_or(col);
                f.y = y.unwrap_or(row);
            })
        })
        .params(r#"{"preset"?: "topLeft|topCenter|topRight|middleLeft|middleCenter|middleRight|bottomLeft|bottomCenter|bottomRight", "x"?: pt, "y"?: pt}"#)
        .when(has_placeable),
        CommandSpec::new("arrange.bringToFront", "Bring to Front", "Layout › Arrange", |s, _| reorder(s, true, true)).when(has_floating),
        CommandSpec::new("arrange.bringForward", "Bring Forward", "Layout › Arrange", |s, _| reorder(s, true, false)).when(has_floating),
        CommandSpec::new("arrange.sendBackward", "Send Backward", "Layout › Arrange", |s, _| reorder(s, false, false)).when(has_floating),
        CommandSpec::new("arrange.sendToBack", "Send to Back", "Layout › Arrange", |s, _| reorder(s, false, true)).when(has_floating),
        CommandSpec::new("arrange.bringInFrontOfText", "Bring in Front of Text", "Layout › Arrange", |s, _| {
            with_float(s, |f| f.wrap = Wrap::InFrontOfText)
        })
        .when(has_placeable),
        CommandSpec::new("arrange.sendBehindText", "Send Behind Text", "Layout › Arrange", |s, _| with_float(s, |f| f.wrap = Wrap::BehindText))
            .when(has_placeable),
        CommandSpec::new("arrange.align", "Align", "Layout › Arrange", |s, v| {
            use doc4me_doc::para::Anchor;
            let side = p::str(v, "value").unwrap_or("center");
            // How much of the free room goes before the object.
            let share = match side {
                "left" | "top" => 0.0,
                "center" | "middle" => 0.5,
                "right" | "bottom" => 1.0,
                other => return Err(CmdError::Params(format!("unknown alignment `{other}`"))),
            };
            let sect = super::page::sect(s);
            let (to, room) = match p::str(v, "to").unwrap_or("margin") {
                "margin" => (Anchor::Margin, (sect.text_width(), sect.text_height())),
                "page" => (Anchor::Page, (sect.page_w, sect.page_h)),
                other => return Err(CmdError::Params(format!("unknown place to align to `{other}`"))),
            };
            let down = matches!(side, "top" | "middle" | "bottom");
            let (w, h) = selected_size(s).unwrap_or((72.0, 72.0));
            with_float(s, |f| {
                if f.wrap == Wrap::Inline {
                    f.wrap = Wrap::Square;
                }
                if down {
                    (f.v_rel, f.v_align, f.y) = (to, None, (room.1 - h) * share);
                } else {
                    (f.h_rel, f.h_align, f.x) = (to, None, (room.0 - w) * share);
                }
            })
        })
        .params(r#"{"value"?: "left|center|right|top|middle|bottom" (default center), "to"?: "margin|page" (default margin)}"#)
        .when(has_placeable),
        CommandSpec::new("arrange.selectionPane", "Selection Pane", "Layout › Arrange", objects_list).key("Alt+F10").pure(),
        CommandSpec::new("arrange.bounds", "Move or Resize", "Layout › Arrange", bounds)
            .params(r#"{"width"?: pt, "height"?: pt, "x"?: pt, "y"?: pt, "page"?: n}  (x/y: the top-left on page `page` (0-based, default its page); moving an inline object floats it), or "to": Pos (an In Line with Text object moves to that text position and stays inline)"#)
            .when(has_movable),
        CommandSpec::new("arrange.copyTo", "Copy to", "Layout › Arrange", copy_to)
            .params(r#"{"x": pt, "y": pt, "page"?: n} (Ctrl+drag: copy the selected object to this page point; the original and clipboard stay unchanged) | {"to": Pos} (a copy of an In Line with Text object at that text position)"#)
            .when(has_placeable),
        // Word's Layout dialog (Format Object): Position, Text Wrapping and Size together.
        CommandSpec::new("arrange.layout", "Layout", "Layout › Arrange › Position", layout_options)
            .params(
                r#"{"horizontal"?: "left|center|right|inside|outside"|pt, "horizontalFrom"?: "margin|page|column|character|leftMargin|rightMargin|insideMargin|outsideMargin", "vertical"?: "top|center|bottom|inside|outside"|pt, "verticalFrom"?: "margin|page|paragraph|line|topMargin|bottomMargin|insideMargin|outsideMargin", "moveWithText"?: bool, "wrap"?: "inline|square|tight|through|topAndBottom|behindText|inFrontOfText", "wrapSide"?: "bothSides|left|right|largest", "top"?, "bottom"?, "left"?, "right"? (pt from the text), "width"?: pt, "height"?: pt, "rotation"?: degrees} (the selected picture, shape, text box or group; without settings it returns the current ones)"#,
            )
            .when(has_placeable),
        CommandSpec::new("arrange.nudge", "Nudge", "Layout › Arrange", |s, v| {
            let d = |k| p::f32(v, k).unwrap_or(0.0).clamp(-MAX_OFFSET, MAX_OFFSET);
            let (dx, dy) = (d("dx"), d("dy"));
            if let Some(moved) = super::canvas::member_nudge(s, dx, dy) {
                return moved;
            }
            unalign(s)?;
            with_float(s, |f| {
                f.x = (f.x + dx).clamp(-MAX_OFFSET, MAX_OFFSET);
                f.y = (f.y + dy).clamp(-MAX_OFFSET, MAX_OFFSET);
            })
        })
        .params(r#"{"dx"?: pt, "dy"?: pt}"#)
        .when(has_floating),
        CommandSpec::new("arrange.group", "Group", "Layout › Arrange", group)
            .params(r#"{}  (groups the selected pictures, shapes and text boxes: the selected one plus those added with select.addObject)"#)
            .when(can_group),
        CommandSpec::new("arrange.ungroup", "Ungroup", "Layout › Arrange", ungroup).when(has_group),
        CommandSpec::new("select.addObject", "Add Object to Selection", "Home › Editing › Select", add_object)
            .params(r#"{"pos"?: Pos, "index"?: n, "objects"?: [Pos | n]}  (n: its Selection Pane index; with no object selected yet, the first one becomes the selection)"#)
            .pure(),
        // Ctrl+Alt+5: Word's floating shape navigation. It selects the first floating picture,
        // shape or text box from the caret; Tab (Shift+Tab) goes on to the next (previous) one
        // and Esc leaves it.
        CommandSpec::new("select.floatingShapes", "Select Floating Shapes", "Navigation", floating_shapes)
            .key("Mod+Alt+5")
            .params(r#"{"next"?: bool (from the selected one to the next), "back"?: bool (to the previous)}"#)
            .pure(),
        CommandSpec::new("select.objects", "Select Objects", "Home › Editing › Select", |s, v| {
            let n = p::u64(v, "index").unwrap_or(0) as usize;
            let list = all_objects(s);
            let (pos, _) = list.into_iter().nth(n).ok_or_else(|| CmdError::Failed("no such object".into()))?;
            let end = Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos.clone() };
            s.sel = Selection { anchor: pos, focus: end };
            sel_result(s)
        })
        .params(r#"{"index"?: n}"#)
        .pure(),
        CommandSpec::new("shape.fill", "Shape Fill", "Shape Format › Shape Styles", |s, v| {
            let color = color_param(v)?;
            let (set_color, c) = (color.is_some(), color.flatten());
            let transparency = p::f32(v, "transparency").map(|t| t.clamp(0.0, 100.0));
            let gradient = v.get("gradient").filter(|g| !g.is_null()).map(super::shape_fill::gradient).transpose()?;
            if gradient.is_some() && !matches!(selected(s), Some((_, InlineObject::Shape { .. }))) {
                return Err(CmdError::Disabled("a gradient fills a shape or text box: select one first".into()));
            }
            with_obj(s, |o| {
                if let InlineObject::Shape { fill, extra, .. } = o {
                    if let Some(g) = &gradient {
                        // The fill keeps one colour of it, for what paints with a single colour.
                        *fill = Some(g.main_color());
                        extra.fill_transparency = 0.0;
                        extra.gradient = Some(std::sync::Arc::new(g.clone()));
                        return;
                    }
                    if set_color {
                        *fill = c;
                        extra.gradient = None;
                    }
                    if let Some(t) = transparency {
                        extra.fill_transparency = t;
                    }
                } else if let Some(style) = super::canvas::style_mut(o)
                    && set_color
                {
                    style.fill = c;
                }
            })
        })
        .params(r#"{"color"?: "RRGGBB" | null, "transparency"?: %} | {"gradient": {"stops": [{"pos": %, "color": "RRGGBB", "transparency"?: %}, …] (two or more), "type"?: "linear|radial|rectangular|path", "angle"?: deg (linear only; 0 = left to right, 90 = top to bottom, the default), "scaled"?: bool (the angle follows the shape's proportions), "focus"?: [left, top, right, bottom] (percent insets of where a radial, rectangular or path gradient starts; default its center), "tile"?: [left, top, right, bottom], "rotateWithShape"?: bool}}  (a color replaces a gradient; a selected drawing canvas: its background color)"#)
        .when(has_shape_or_canvas),
        CommandSpec::new("shape.outline", "Shape Outline", "Shape Format › Shape Styles", |s, v| {
            let color = color_param(v)?;
            let (set_color, c) = (color.is_some(), color.flatten());
            let w = p::f32(v, "width").map(|w| w.clamp(0.0, 72.0));
            let transparency = p::f32(v, "transparency").map(|t| t.clamp(0.0, 100.0));
            let dash = match p::str(v, "dash") {
                Some(d) => Some(doc4me_doc::connector::LineDash::from_name(d).ok_or_else(|| CmdError::Params(format!("`dash`: unknown dash `{d}`")))?),
                None => None,
            };
            let cap = match p::str(v, "cap") {
                Some(c @ ("flat" | "rnd" | "sq")) => Some(doc4me_doc::connector::LineCap::from_ooxml(c)),
                Some(c) => return Err(CmdError::Params(format!("`cap`: flat, rnd or sq, not `{c}`"))),
                None => None,
            };
            let (arrow_start, arrow_end) = (p::bool(v, "arrowStart"), p::bool(v, "arrowEnd"));
            let (start_arrow, end_arrow) = (arrow_params(v, "startArrow")?, arrow_params(v, "endArrow")?);
            with_obj(s, |o| {
                if let InlineObject::Shape { stroke, stroke_width, extra, .. } = o {
                    if set_color {
                        extra.line_gradient = None;
                        *stroke = c;
                    }
                    if let Some(w) = w {
                        *stroke_width = w;
                    }
                    if let Some(t) = transparency {
                        extra.line_transparency = t;
                    }
                    if let Some(d) = &dash {
                        extra.dash = d.clone();
                    }
                    if let Some(c) = cap {
                        extra.cap = c;
                    }
                    if let Some(value) = arrow_start {
                        extra.arrow_start = value;
                    }
                    if let Some(value) = arrow_end {
                        extra.arrow_end = value;
                    }
                    if let Some(a) = start_arrow {
                        a.apply(&mut extra.arrow_start, &mut extra.start_style);
                    }
                    if let Some(a) = end_arrow {
                        a.apply(&mut extra.arrow_end, &mut extra.end_style);
                    }
                } else if let Some(style) = super::canvas::style_mut(o) {
                    if set_color {
                        style.stroke = c;
                    }
                    if let Some(w) = w {
                        style.stroke_width = w;
                    }
                }
            })
        })
        .params(r#"{"color"?: "RRGGBB" | null, "width"?: pt, "transparency"?: %, "dash"?: "solid|dot|dash|longDash|dashDot|wideDot|mediumDash|longDashDot|longDashDotDot|systemDashDot|systemDashDotDot" (or the DrawingML names lgDash, lgDashDot, lgDashDotDot, sysDash, sysDot, sysDashDot, sysDashDotDot), "cap"?: "flat|rnd|sq", "arrowStart"?: bool, "arrowEnd"?: bool, "startArrow"?: arrow, "endArrow"?: arrow}, arrow = {"kind"?: "none|triangle|stealth|diamond|oval|arrow", "width"?: "sm|med|lg", "length"?: "sm|med|lg"} or the kind alone (what is left out stays as it is)  (a selected drawing canvas: its border color and width)"#)
        .when(has_shape_or_canvas),
        CommandSpec::new("shape.effects", "Shape Effects", "Shape Format › Shape Styles", shape_effects)
            .params(
                r#"{"merge"?: bool, "shadow"?: preset|{"preset"?, "color"?: "RRGGBB", "transparency"?: %, "blur"?: pt, "distance"?: pt, "angle"?: deg}|null, "glow"?: pt|{"color"?: "RRGGBB", "size"?: pt, "transparency"?: %}|null, "softEdge"?: pt|null}  (merge true keeps each shape’s existing settings for keys omitted from shadow and glow objects unless a preset is chosen. shadow presets: offsetBottomRight, offsetBottom, offsetBottomLeft, offsetRight, offsetCenter, offsetLeft, offsetTopRight, offsetTop, offsetTopLeft; an omitted key is left as it is; applies to every shape in the selection)"#,
            )
            .when(has_shape),
        CommandSpec::new("shape.change", "Change Shape", "Shape Format › Insert Shapes", |s, v| {
            let kind = super::insert::shape_kind(v)?;
            with_obj(s, |o| {
                if let InlineObject::Shape { kind: k, extra, .. } = o {
                    // Adjust values mean something else in another shape.
                    if *k != kind {
                        extra.adjust.clear();
                    }
                    *k = kind;
                }
            })
        })
        .params(r#"{"kind": string}"#)
        .when(has_shape),
        CommandSpec::new("shape.cornerRadius", "Corner Radius", "Shape Format › Size", |s, v| {
            let radius = p::f32(v, "radius").filter(|r| r.is_finite()).ok_or_else(|| CmdError::Params("`radius` must be a number of points".into()))?;
            with_obj(s, |o| {
                let (w, h) = o.frame().map_or((0.0, 0.0), |(w, h, _)| (w, h));
                if let InlineObject::Shape { extra, .. } = o {
                    extra.corner = Some(doc4me_doc::connector::corner_from_radius(radius, w, h));
                }
            })
        })
        .params(r#"{"radius": pt} (0 gives square corners; half the shorter side gives round ends)"#)
        .when(has_rounded_rectangle),
        CommandSpec::new("shape.textDirection", "Text Direction", "Shape Format › Text", |s, v| {
            let dir = p::str(v, "dir").unwrap_or("horz");
            let vert = match dir {
                "horz" | "horizontal" => TextVert::Horz,
                "vert" | "rotate90" => TextVert::Vert,
                "vert270" | "rotate270" => TextVert::Vert270,
                "wordArtVert" | "stacked" => TextVert::Stacked,
                other => return Err(CmdError::Params(format!("unknown text direction `{other}`"))),
            };
            set_text_body(s, |b| b.vert = vert)
        })
        .params(r#"{"dir": "horz|vert|vert270|wordArtVert"}  (horizontal, rotate all text 90°, 270°, stacked; the selected text box or the one the caret is in)"#)
        .when(has_text_box),
        CommandSpec::new("shape.alignText", "Align Text", "Shape Format › Text", |s, v| {
            let anchor = match p::str(v, "anchor").unwrap_or("t") {
                "t" | "top" => VAlign::Top,
                "ctr" | "middle" | "center" => VAlign::Center,
                "b" | "bottom" => VAlign::Bottom,
                other => return Err(CmdError::Params(format!("unknown text alignment `{other}`"))),
            };
            set_text_body(s, |b| b.anchor = anchor)
        })
        .params(r#"{"anchor": "t|ctr|b"}  (top, middle, bottom of the box: for turned text, from the side its lines start on)"#)
        .when(has_text_box),
        CommandSpec::new("shape.link", "Create Link", "Shape Format › Text", link_text_box)
            .params(r#"{"target": Pos | n}  (the empty text box the selected box's text continues in: its position, or its Selection Pane index)"#)
            .when(can_link),
        CommandSpec::new("shape.breakLink", "Break Link", "Shape Format › Text", |s, _| {
            let (pos, id) = text_box_target(s).ok_or_else(|| CmdError::Disabled(NO_TEXT_BOX.into()))?;
            let part = s.doc.parts.get_mut(&id).ok_or_else(|| CmdError::Failed("text box vanished".into()))?;
            if part.body.next.take().is_none() {
                return Err(CmdError::Disabled("this text box isn't linked to another".into()));
            }
            edit_obj(s, &pos, |_| {})?;
            Ok(json!({"textBox": id}))
        })
        .params(r#"{}  (the text stops at the end of the selected box; the boxes after it go back to their own text)"#)
        .when(|s| match text_box_target(s) {
            Some((_, id)) if s.doc.parts.get(&id).is_some_and(|p| p.body.next.is_some()) => None,
            _ => Some("select a text box linked to another first"),
        }),
    ]
}

fn rotation(s: &mut Session, v: &Value) -> CmdResult {
    let deg = p::req_f32(v, "degrees")?;
    let (fh, fv) = (p::bool(v, "flipH"), p::bool(v, "flipV"));
    with_float(s, |f| {
        let cur = f.spin();
        f.set_spin(Spin::new(deg, fh.unwrap_or(cur.flip_h), fv.unwrap_or(cur.flip_v)));
    })
}

const NO_TEXT_BOX: &str = "select a text box first";

fn has_text_box(s: &Session) -> Option<&'static str> {
    if text_box_target(s).is_some() { None } else { Some(NO_TEXT_BOX) }
}

pub(super) fn is_text_box(s: &Session, id: u32) -> bool {
    s.doc.parts.get(&id).is_some_and(|p| p.kind == doc4me_doc::PartKind::TextBox)
}

/// The text box the Shape Format › Text commands work on: the selected one, or the one whose
/// text the caret is in. Its U+FFFC's position and its story.
pub fn text_box_target(s: &Session) -> Option<(Pos, u32)> {
    if let Some((pos, InlineObject::Shape { story: Some(id), .. })) = selected(s)
        && is_text_box(s, id)
    {
        return Some((pos, id));
    }
    let StoryRef::Part(id) = s.sel.focus.story else { return None };
    if !is_text_box(s, id) {
        return None;
    }
    let after = s.doc.text_box_anchor(id)?;
    let off = after.off.checked_sub(doc4me_doc::para::OBJ.len_utf8())?;
    Some((Pos { off, ..after }, id))
}

/// What Shape Format is about: the selected object, or the text box (a drawing canvas's too) whose
/// text the caret is in.
pub fn selected_or_text_box(s: &Session) -> Option<(Pos, InlineObject)> {
    selected(s).or_else(|| super::canvas::text_box_member(s).map(|(pos, _, o)| (pos, o.clone()))).or_else(|| edited_text_box(s))
}

/// The text box whose text the caret is in, standing in the text by itself.
fn edited_text_box(s: &Session) -> Option<(Pos, InlineObject)> {
    let (pos, id) = text_box_target(s).filter(|_| selected(s).is_none())?;
    let o = s.doc.para_at(&pos)?.object_at(pos.off)?;
    matches!(o, InlineObject::Shape { story: Some(story), .. } if *story == id).then(|| (pos.clone(), o.clone()))
}

/// Pick the text box the caret is in as if it were clicked on its border, for a pane that formats
/// it; returns the selection to go back to.
pub fn pick_text_box(s: &mut Session) -> Option<Selection> {
    let member = super::canvas::text_box_member(s).map(|(pos, index, _)| (pos, Some(index)));
    let (pos, index) = member.or_else(|| edited_text_box(s).map(|(pos, _)| (pos, None)))?;
    let end = Pos { off: pos.off.checked_add(doc4me_doc::para::OBJ.len_utf8())?, ..pos.clone() };
    let before = std::mem::replace(&mut s.sel, Selection { anchor: pos, focus: end });
    if let Some(index) = index {
        super::canvas::pick(s, index);
    }
    Some(before)
}

/// Change the target text box's text direction, alignment or link.
pub(crate) fn set_text_body(s: &mut Session, f: impl Fn(&mut TextBody)) -> CmdResult {
    let (pos, id) = text_box_target(s).ok_or_else(|| CmdError::Disabled(NO_TEXT_BOX.into()))?;
    let part = s.doc.parts.get_mut(&id).ok_or_else(|| CmdError::Failed("text box vanished".into()))?;
    f(&mut part.body);
    let body = part.body;
    // Its paragraph is laid out again.
    edit_obj(s, &pos, |_| {})?;
    Ok(json!({"textBox": id, "body": body}))
}

fn can_link(s: &Session) -> Option<&'static str> {
    match text_box_target(s) {
        None => Some(NO_TEXT_BOX),
        Some((_, id)) if s.doc.parts.get(&id).is_some_and(|p| p.body.next.is_some()) => Some("this text box is already linked: break the link first"),
        Some(_) => None,
    }
}

/// `shape.link`: the selected text box's text continues in the target box, which must be an
/// empty text box no other box links to, and not one of those the text already runs through.
fn link_text_box(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, from) = text_box_target(s).ok_or_else(|| CmdError::Disabled(NO_TEXT_BOX.into()))?;
    let target = v.get("target").ok_or_else(|| CmdError::Params("`target`: the text box to link to".into()))?;
    let at = match target.as_u64() {
        Some(n) => all_objects(s).into_iter().nth(usize::try_from(n).unwrap_or(usize::MAX)).map(|(p, _)| p),
        None => super::parse_pos(target),
    }
    .ok_or_else(|| CmdError::Params("no object there".into()))?;
    let to = match s.doc.para_at(&at).and_then(|q| q.object_at(at.off)) {
        Some(InlineObject::Shape { story: Some(id), .. }) if is_text_box(s, *id) => *id,
        _ => return Err(CmdError::Params("the target isn't a text box".into())),
    };
    if s.doc.parts.get(&from).is_some_and(|p| p.body.next.is_some()) {
        return Err(CmdError::Failed("this text box is already linked: break the link first".into()));
    }
    if to == from || s.doc.text_box_chain(from).is_some_and(|c| c.contains(&to)) {
        return Err(CmdError::Failed("a text box can't link to itself or to a box its text already runs through".into()));
    }
    if s.doc.text_box_chains().iter().any(|c| c.iter().skip(1).any(|id| *id == to)) {
        return Err(CmdError::Failed("another text box already links to that one".into()));
    }
    // Linking hides the destination's own blocks while it shows overflow from the chain.
    if !s.doc.story_is_empty(StoryRef::Part(to)) {
        return Err(CmdError::Failed("the text box to link to must be empty".into()));
    }
    if let Some(p) = s.doc.parts.get_mut(&from) {
        p.body.next = Some(to);
    }
    edit_obj(s, &pos, |_| {})?;
    edit_obj(s, &at, |_| {})?;
    Ok(json!({"textBox": from, "next": to}))
}

/// The selection when it is exactly one picture, shape or text box (its U+FFFC), rather than
/// text: what clicking an object selects.
pub fn object_selection(s: &Session) -> Option<(Pos, &InlineObject)> {
    if s.selected_table_cells().is_some() {
        return None;
    }
    let (a, b) = s.sel.ordered();
    if a.story != b.story || a.path != b.path || b.off != a.off + doc4me_doc::para::OBJ.len_utf8() {
        return None;
    }
    let o = s.doc.para_at(&a)?.object_at(a.off)?;
    o.is_drawing().then_some((a, o))
}

/// The first picture/shape in the selection, or just before a collapsed caret.
pub fn selected(s: &Session) -> Option<(Pos, InlineObject)> {
    selected_all(s, 1).into_iter().next()
}

/// The pictures and shapes in the selection (at most `max`), or the one just before a collapsed
/// caret. A canvas member picked on its own stands alone, at its canvas's position: what changes
/// the object there ([`edit_obj`]) changes the member.
pub fn selected_all(s: &Session, max: usize) -> Vec<(Pos, InlineObject)> {
    if let Some((pos, _, member)) = super::canvas::selected_member(s) {
        return vec![(pos, member.clone())];
    }
    let mut out = Vec::new();
    let caret = s.sel.is_collapsed();
    let max = if caret { 1 } else { max };
    // Of selected cells, those in them: not in the cells beside a column.
    let pieces = if caret { vec![s.sel.ordered()] } else { s.selected_pieces() };
    for (a, b) in pieces.into_iter().filter(|(a, b)| caret || a != b) {
        let story = a.story;
        let paths = if caret { vec![a.path.clone()] } else { s.doc.paths_between(&a, &b) };
        for path in paths {
            let Some(p) = s.doc.para(story, &path) else { continue };
            for off in p.object_offsets() {
                let inside = if caret {
                    off + doc4me_doc::para::OBJ.len_utf8() == a.off || off == a.off
                } else {
                    (path != a.path || off >= a.off) && (path != b.path || off < b.off)
                };
                if !inside {
                    continue;
                }
                if let Some(o) = p.object_at(off).filter(|o| o.is_drawing()) {
                    out.push((Pos { story, path: path.clone(), off }, o.clone()));
                    if out.len() >= max {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Whether a picture is among the objects selected, whichever was picked first: those the selection
/// spans and those added to it.
pub fn has_picture_among(s: &Session) -> bool {
    let picture = |o: &InlineObject| matches!(o, InlineObject::Image { .. });
    if let Some((_, _, member)) = super::canvas::selected_member(s) {
        return picture(member);
    }
    if picked_objects(s).iter().any(|pos| s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).is_some_and(picture)) {
        return true;
    }
    if s.sel.is_collapsed() {
        return selected(s).is_some_and(|(_, o)| picture(&o));
    }
    s.selected_pieces().iter().any(|(a, b)| {
        s.doc.paths_between(a, b).iter().filter_map(|path| Some((path, s.doc.para(a.story, path)?))).any(|(path, p)| {
            p.object_offsets()
                .into_iter()
                .filter(|&off| (*path != a.path || off >= a.off) && (*path != b.path || off < b.off))
                .any(|off| p.object_at(off).is_some_and(picture))
        })
    })
}

/// Most shapes one `shape.effects` changes.
const MAX_EFFECT_SHAPES: usize = 10_000;

/// `shape.effects`: set or clear the shadow, glow and soft edges of the selected shapes.
fn shape_effects(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::effects::{Glow, Shadow, ShapeEffects};
    // The pane edits one field at a time. With merge, use each shape's own
    // effect as the base for an object of settings, unless a preset is named.
    let merge = match v.get("merge") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(CmdError::Params("`merge` must be true or false".into())),
    };
    let color = |o: &Value| p::str(o, "color").and_then(Rgb::parse);
    // Each change is `None` (leave as it is) or `Some(new value)`.
    let shadow: Option<Option<Shadow>> = match v.get("shadow") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::Bool(b)) => Some(b.then(Shadow::default)),
        Some(Value::String(id)) if id == "none" => Some(None),
        Some(Value::String(id)) => Some(Some(Shadow::preset(id).ok_or_else(|| CmdError::Params(format!("unknown shadow preset `{id}`")))?)),
        Some(o @ Value::Object(_)) => {
            let sh = match p::str(o, "preset") {
                Some(id) => Shadow::preset(id).ok_or_else(|| CmdError::Params(format!("unknown shadow preset `{id}`")))?,
                None => Shadow::default(),
            };
            Some(Some(sh))
        }
        Some(_) => return Err(CmdError::Params("`shadow`: a preset name, an object or null".into())),
    };
    let glow: Option<Option<Glow>> = match v.get("glow") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(id)) if id == "none" => Some(None),
        Some(n @ Value::Number(_)) => Some(Some(Glow { size: n.as_f64().unwrap_or(0.0) as f32, ..Glow::default() }.sanitized())),
        Some(Value::Object(_)) => Some(Some(Glow::default())),
        Some(_) => return Err(CmdError::Params("`glow`: a size in points, an object or null".into())),
    };
    let soft: Option<Option<f32>> = match v.get("softEdge") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(n @ Value::Number(_)) => Some(n.as_f64().map(|x| x as f32)),
        Some(_) => return Err(CmdError::Params("`softEdge`: a radius in points or null".into())),
    };
    // The shapes in the selection and those added to it (Shift+click).
    let mut targets: Vec<Pos> =
        selected_all(s, MAX_EFFECT_SHAPES).into_iter().filter(|(_, o)| matches!(o, InlineObject::Shape { .. })).map(|(pos, _)| pos).collect();
    for pos in picked_objects(s) {
        if !targets.contains(&pos) && matches!(s.doc.para_at(&pos).and_then(|q| q.object_at(pos.off)), Some(InlineObject::Shape { .. })) {
            targets.push(pos);
        }
    }
    if targets.is_empty() {
        return Err(CmdError::Disabled("no shape selected".into()));
    }
    let mut last = ShapeEffects::default();
    for pos in &targets {
        let o = edit_obj(s, pos, |o| {
            if let InlineObject::Shape { effects, float, w, h, .. } = o {
                let mut e = *effects;
                if let Some(mut next) = shadow {
                    if let (Some(sh), Some(o @ Value::Object(_))) = (&mut next, v.get("shadow")) {
                        if merge && o.get("preset").is_none() {
                            *sh = e.shadow.unwrap_or_default();
                        }
                        sh.color = color(o).unwrap_or(sh.color);
                        sh.transparency = p::f32(o, "transparency").unwrap_or(sh.transparency);
                        sh.blur = p::f32(o, "blur").unwrap_or(sh.blur);
                        sh.distance = p::f32(o, "distance").unwrap_or(sh.distance);
                        sh.angle = p::f32(o, "angle").unwrap_or(sh.angle);
                    }
                    e.shadow = next;
                }
                if let Some(mut next) = glow {
                    if let (Some(g), Some(o @ Value::Object(_))) = (&mut next, v.get("glow")) {
                        if merge {
                            *g = e.glow.unwrap_or_default();
                        }
                        g.color = color(o).unwrap_or(g.color);
                        g.size = p::f32(o, "size").unwrap_or(g.size);
                        g.transparency = p::f32(o, "transparency").unwrap_or(g.transparency);
                    }
                    e.glow = next;
                }
                if let Some(x) = soft {
                    e.soft_edge = x;
                }
                *effects = e.sanitized();
                // Room around the shape for its shadow and glow, as Word's effect extent, with its
                // turned bounds' overhang (which Word's effect extent holds too).
                let (px, py) = float.spin_pad(*w, *h);
                let fx = effects.extent();
                float.effect = [fx[0] + px, fx[1] + py, fx[2] + px, fx[3] + py];
            }
        })?;
        if let InlineObject::Shape { effects, .. } = o {
            last = effects;
        }
    }
    Ok(json!({"shapes": targets.len(), "effects": serde_json::to_value(last).unwrap_or(Value::Null)}))
}

/// Smallest width/height an object can be resized to, points (a text box keeps room for a line).
pub fn min_size(o: &InlineObject) -> f32 {
    if matches!(o, InlineObject::Shape { story: Some(_), .. }) { 18.0 } else { 4.0 }
}

/// Largest object offset or move, points.
pub(super) const MAX_OFFSET: f32 = 4000.0;

/// Resize and/or move the selected object (dragging its frame or handles).
fn bounds(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(moved) = super::canvas::member_bounds(s, v) {
        return moved;
    }
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("no picture or shape selected".into()))?;
    let in_text = text_target(v, &obj)?;
    if let Some(at) = &in_text {
        landing(s, &pos, at)?;
    }
    let to = match (p::f32(v, "x"), p::f32(v, "y")) {
        (Some(x), Some(y)) => Some((x, y)),
        (None, None) => None,
        _ => return Err(CmdError::Params("`x` and `y` go together".into())),
    };
    let (w0, h0) = shown_size(s, &pos, &obj);
    let min = min_size(&obj);
    // A side not given stays as it is: a move must not give a level line (0 high) a height.
    let w = p::f32(v, "width").map_or(w0, |w| w.clamp(min, MAX_OFFSET));
    let h = p::f32(v, "height").map_or(h0, |h| h.clamp(min, MAX_OFFSET));
    if (w, h) != (w0, h0) {
        let theme = s.doc.settings.theme_colors.clone();
        with_obj(s, |o| {
            resize_shown(o, (w0, h0), (w, h));
            super::chart::redraw(o, &theme);
            super::smart_art::redraw(o, &theme);
        })?;
    }
    let pos = match to {
        _ if in_text.is_some() => match &in_text {
            Some(at) => move_in_text(s, pos, at)?,
            None => pos,
        },
        Some((x, y)) => move_object(s, pos, p::u64(v, "page"), x, y, (w, h))?,
        None => pos,
    };
    s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos.clone() } };
    let o = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned();
    Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null), "pos": super::pos_json(&pos)}))
}

/// The `to` text position of an In Line with Text object's move or copy.
fn text_target(v: &Value, obj: &InlineObject) -> Result<Option<Pos>, CmdError> {
    let Some(to) = v.get("to").filter(|t| !t.is_null()) else { return Ok(None) };
    if obj.is_floating() {
        return Err(CmdError::Params("`to` places an In Line with Text object; move a floating one by `x` and `y`".into()));
    }
    if p::f32(v, "x").is_some() || p::f32(v, "y").is_some() {
        return Err(CmdError::Params("`to` or `x`/`y`, not both".into()));
    }
    super::parse_pos(to).map(Some).ok_or_else(|| CmdError::Params("bad `to`".into()))
}

/// The text position `to` an inline object at `pos` can land at: in the object's own story,
/// clamped to a character.
fn landing(s: &Session, pos: &Pos, to: &Pos) -> Result<Pos, CmdError> {
    if pos.path.depth() > 0 || !movable_story(s, pos.story) {
        return Err(CmdError::Disabled("only objects in the body text, headers and footers can be moved".into()));
    }
    if to.story != pos.story || s.doc.para_at(to).is_none() {
        return Err(CmdError::Params("`to` must be a position in the object's own text".into()));
    }
    Ok(s.doc.clamp(to))
}

/// Move the inline object at `pos` to the text position `to`, where it stays in line, keeping its
/// character formatting (Word's drag of an inline picture). Dropped on itself nothing changes.
fn move_in_text(s: &mut Session, pos: Pos, to: &Pos) -> Result<Pos, CmdError> {
    let mut at = landing(s, &pos, to)?;
    let len = doc4me_doc::para::OBJ.len_utf8();
    let same_para = at.path == pos.path;
    if same_para && (at.off == pos.off || at.off == pos.off + len) {
        return Ok(pos);
    }
    let gone = || CmdError::Failed("object vanished".into());
    let para = s.doc.para_at(&pos).ok_or_else(gone)?;
    let obj = para.object_at(pos.off).cloned().ok_or_else(gone)?;
    let props = para.props_of_char(pos.off).clone();
    s.doc.delete_range(&pos, &Pos { off: pos.off + len, ..pos.clone() })?;
    if same_para && at.off > pos.off {
        at.off = at.off.saturating_sub(len);
    }
    let at = s.doc.clamp(&at);
    s.doc.insert_object(&at, obj, &props)?;
    Ok(at)
}

/// Copy a selected object at (`x`, `y`), leaving the source in place and selecting the copy.
fn copy_to(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("no picture or shape selected".into()))?;
    if let Some(to) = text_target(v, &obj)? {
        let at = landing(s, &pos, &to)?;
        let len = doc4me_doc::para::OBJ.len_utf8();
        let frag = s.doc.copy_range(&pos, &Pos { off: pos.off + len, ..pos.clone() });
        s.sel = Selection::caret(at.clone());
        super::paste::insert(s, frag)?;
        s.sel = Selection { anchor: at.clone(), focus: Pos { off: at.off + len, ..at.clone() } };
        let o = s.doc.para_at(&at).and_then(|p| p.object_at(at.off)).cloned();
        return Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null), "pos": super::pos_json(&at)}));
    }
    if p::f32(v, "x").is_none() || p::f32(v, "y").is_none() {
        return Err(CmdError::Params("`x` and `y` are required".into()));
    }
    let len = doc4me_doc::para::OBJ.len_utf8();
    let end = Pos { off: pos.off + len, ..pos.clone() };
    let frag = s.doc.copy_range(&pos, &end);
    s.sel = Selection::caret(end.clone());
    super::paste::insert(s, frag)?;
    s.touch(); // lay out the copy before moving it
    s.sel = Selection { anchor: end.clone(), focus: Pos { off: end.off + len, ..end } };
    bounds(s, v)
}

/// Put the object at `pos` with its top-left at (x, y) on `page` (default: where it is), as a
/// drag does in Word: it floats (an inline object gets Square wrapping) and anchors to the
/// paragraph under its top edge, positioned relative to that paragraph's column and top. So the
/// text it lands on flows around it, and it moves with that text. On a page where no paragraph
/// starts, it anchors to the nearest line and is positioned on the page. Returns the object's
/// position afterwards.
///
/// Taking its character out of the text, or putting it in, can move the lines around it: when it
/// ends up drawn on another page than the one it was dropped on, it is placed again.
fn move_object(s: &mut Session, pos: Pos, page: Option<u64>, x: f32, y: f32, (w, h): (f32, f32)) -> Result<Pos, CmdError> {
    let cur = s.layout().object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?.page;
    let target = page.map_or(cur, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let tries = if target == cur { 1 } else { 3 };
    let mut at = pos;
    for _ in 0..tries {
        at = move_object_once(s, &at, target, x, y, (w, h))?;
        s.touch();
        if s.layout().object(&at, target).is_some_and(|hit| hit.page == target) {
            break;
        }
    }
    Ok(at)
}

/// [`move_object`]'s one placement on `page`.
fn move_object_once(s: &mut Session, pos: &Pos, page: usize, x: f32, y: f32, (w, h): (f32, f32)) -> Result<Pos, CmdError> {
    use doc4me_doc::para::Anchor;
    if pos.path.depth() > 0 || !movable_story(s, pos.story) {
        return Err(CmdError::Disabled("only objects in the body text, headers and footers can be moved".into()));
    }
    let story = pos.story;
    let layout = s.layout();
    let pg = layout.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {page}")))?;
    // Keep a corner of it on the page.
    let x = x.max(12.0 - w).min(pg.w - 12.0);
    let y = y.max(12.0 - h).min(pg.h.min(MAX_OFFSET) - 12.0);
    // The paragraph under the middle of its top edge: in the column it mostly lands in.
    let (anchor, on_page) = match anchor_paragraph(&s.doc, &layout, page, (x + w / 2.0, y), story) {
        Some(path) => (Pos { story, path, off: 0 }, false),
        None => (nearest_line(&layout, page, y, story).ok_or_else(|| CmdError::Params("no text on that page to anchor to".into()))?, true),
    };
    // Move its character to the anchor, unless it's already in that paragraph and drawn on this
    // page (one anchored at a later line of it is drawn on that line's page).
    let at = if anchor.story == pos.story && anchor.path == pos.path && !on_page && layout.object(pos, page).is_some_and(|o| o.page == page) {
        pos.clone()
    } else {
        let obj = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| CmdError::Failed("object vanished".into()))?;
        let len = doc4me_doc::para::OBJ.len_utf8();
        s.doc.delete_range(pos, &Pos { off: pos.off + len, ..pos.clone() })?;
        let mut at = anchor;
        if at.story == pos.story && at.path == pos.path && at.off > pos.off {
            at.off = at.off.saturating_sub(len);
        }
        let at = s.doc.clamp(&at);
        s.doc.insert_object(&at, obj, &doc4me_doc::CharProps::default())?;
        at
    };
    // First on the page where it was dropped, so the text wraps around it as it will in the end.
    edit_float(s, &at, |f| {
        if f.wrap == Wrap::Inline {
            f.wrap = Wrap::Square;
        }
        // A drawing anchored to a page is on this one now.
        if f.page > 0 {
            f.page = u32::try_from(page).map_or(f.page, |p| p.saturating_add(1));
        }
        f.h_rel = Anchor::Page;
        f.v_rel = Anchor::Page;
        f.h_align = None;
        f.v_align = None;
        f.x = x.clamp(-MAX_OFFSET, MAX_OFFSET);
        f.y = y.clamp(-MAX_OFFSET, MAX_OFFSET);
    })?;
    // In a header, footer or note there is no text for it to move with: it stays placed on the
    // page, as every page that shows the header does, whatever is typed above it.
    if on_page
        || matches!(story, StoryRef::Part(id) if s.doc.parts.get(&id).is_some_and(|p| matches!(p.kind, doc4me_doc::PartKind::Header | doc4me_doc::PartKind::Footer)))
    {
        return Ok(at);
    }
    // Then offsets from its paragraph, as laid out with the object there.
    s.touch();
    let origin = s.layout().object(&at, page).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?.origin;
    edit_float(s, &at, |f| {
        // On its paragraph now: the page it was anchored to is gone, not only hidden.
        f.page = 0;
        f.h_rel = Anchor::Column;
        f.v_rel = Anchor::Paragraph;
        f.x = (x - origin.x).clamp(-MAX_OFFSET, MAX_OFFSET);
        f.y = (y - origin.y).clamp(-MAX_OFFSET, MAX_OFFSET);
    })?;
    if let Some(offset) = shifted_float_offset(s, &at, page, y, origin.y) {
        edit_float(s, &at, |f| f.y = offset.clamp(-MAX_OFFSET, MAX_OFFSET))?;
    }
    Ok(at)
}

/// Turn the selected floating object's alignment (left, centred, …) into an offset from its
/// column / paragraph that keeps it where it is, so it can be moved by an offset.
/// Run `id` as part of the command running now (its undo step).
fn part_of(s: &mut Session, id: &str, v: Value) -> Result<(), CmdError> {
    s.join_next_undo();
    s.run(id, &v).map(|_| ())
}

/// The alt text settings in `v`, as `object.altText` takes them, if any.
fn alt_params(v: &Value) -> Option<Value> {
    let mut a = serde_json::Map::new();
    for (k, to) in [("alt", "text"), ("title", "title"), ("decorative", "decorative")] {
        if let Some(x) = v.get(k).filter(|x| !x.is_null()) {
            a.insert(to.into(), x.clone());
        }
    }
    (!a.is_empty()).then_some(Value::Object(a))
}

/// What Format Picture and Format Shape show of the selected object's frame and alt text.
fn frame_json(o: &InlineObject, (w, h): (f32, f32)) -> serde_json::Map<String, Value> {
    let f = o.frame().map(|(_, _, f)| f.clone()).unwrap_or_default();
    let mut m = serde_json::Map::new();
    m.insert("width".into(), json!(w));
    m.insert("height".into(), json!(h));
    m.insert("rotation".into(), json!(f.rot));
    m.insert("alt".into(), json!(o.alt_text()));
    m.insert("title".into(), json!(f.alt.title));
    m.insert("decorative".into(), json!(f.alt.decorative));
    m
}

/// `picture.format`.
fn format_picture(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, o) = selected(s).ok_or_else(|| CmdError::Disabled("select a picture first".into()))?;
    let keys = ["width", "height", "lockAspect", "crop", "brightness", "contrast", "transparency", "rotation", "alt", "title", "decorative"];
    if !keys.iter().any(|k| v.get(*k).is_some()) {
        let mut m = frame_json(&o, shown_size(s, &pos, &o));
        if let InlineObject::Image { crop, .. } = &o {
            m.insert("crop".into(), json!({"left": crop[0], "top": crop[1], "right": crop[2], "bottom": crop[3]}));
        }
        s.only_read();
        return Ok(Value::Object(m));
    }
    if ["width", "height"].iter().any(|k| v.get(*k).is_some()) {
        let mut sz = json!({"lockAspect": p::bool(v, "lockAspect").unwrap_or(false)});
        for k in ["width", "height"] {
            if let Some(x) = p::f32(v, k) {
                sz[k] = json!(x);
            }
        }
        part_of(s, "picture.size", sz)?;
    }
    if let Some(c) = v.get("crop").filter(|c| c.is_object()) {
        part_of(s, "picture.crop", c.clone())?;
    }
    let (b, c) = (p::f32(v, "brightness").unwrap_or(0.0), p::f32(v, "contrast").unwrap_or(0.0));
    if b != 0.0 || c != 0.0 {
        part_of(s, "picture.corrections", json!({"brightness": b, "contrast": c}))?;
    }
    if let Some(t) = p::f32(v, "transparency").filter(|t| *t > 0.0) {
        part_of(s, "picture.transparency", json!({"percent": t}))?;
    }
    if let Some(r) = p::f32(v, "rotation") {
        part_of(s, "arrange.rotation", json!({"degrees": r}))?;
    }
    if let Some(a) = alt_params(v) {
        part_of(s, "object.altText", a)?;
    }
    sel_result(s)
}

/// A shape's (or a drawing canvas's) fill, outline colour and outline width.
fn shape_colors(o: &InlineObject) -> (Option<Rgb>, Option<Rgb>, f32) {
    match o {
        InlineObject::Shape { fill, stroke, stroke_width, .. } => (*fill, *stroke, *stroke_width),
        InlineObject::Group { canvas: Some(c), .. } => (c.fill, c.stroke, c.stroke_width),
        _ => (None, None, 0.0),
    }
}

/// `shape.format`.
fn format_shape(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, o) = selected(s).ok_or_else(|| CmdError::Disabled("select a shape first".into()))?;
    let keys = ["fill", "line", "lineWidth", "width", "height", "rotation", "alt", "title", "decorative"];
    if !keys.iter().any(|k| v.get(*k).is_some()) {
        let mut m = frame_json(&o, shown_size(s, &pos, &o));
        let hex = |c: Option<Rgb>| c.map_or(Value::Null, |c| json!(c.hex()));
        let (fill, line, lw) = shape_colors(&o);
        m.insert("fill".into(), hex(fill));
        m.insert("line".into(), hex(line));
        m.insert("lineWidth".into(), json!(lw));
        s.only_read();
        return Ok(Value::Object(m));
    }
    let color = |k: &str| -> Result<Option<Value>, CmdError> {
        match v.get(k) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(Value::Null)),
            Some(Value::String(c)) if Rgb::parse(c).is_some() => Ok(Some(json!(c))),
            Some(_) => Err(CmdError::Params(format!("`{k}` is RRGGBB or null"))),
        }
    };
    let (fill, line) = (color("fill")?, color("line")?);
    if let Some(f) = fill {
        part_of(s, "shape.fill", json!({"color": f}))?;
    }
    if line.is_some() || v.get("lineWidth").is_some() {
        let current = selected(s).and_then(|(_, o)| shape_colors(&o).1).map_or(Value::Null, |c| json!(c.hex()));
        let mut ol = json!({"color": line.unwrap_or(current)});
        if let Some(w) = p::f32(v, "lineWidth") {
            ol["width"] = json!(w);
        }
        part_of(s, "shape.outline", ol)?;
    }
    if ["width", "height"].iter().any(|k| v.get(*k).is_some()) {
        let mut b = json!({});
        for k in ["width", "height"] {
            if let Some(x) = p::f32(v, k) {
                b[k] = json!(x);
            }
        }
        part_of(s, "arrange.bounds", b)?;
    }
    if let Some(r) = p::f32(v, "rotation") {
        part_of(s, "arrange.rotation", json!({"degrees": r}))?;
    }
    if let Some(a) = alt_params(v) {
        part_of(s, "object.altText", a)?;
    }
    sel_result(s)
}

/// The `arrange.layout` names of the anchors, horizontal and vertical.
const H_FROM: [(&str, doc4me_doc::para::Anchor); 8] = {
    use doc4me_doc::para::Anchor::*;
    [
        ("margin", Margin),
        ("page", Page),
        ("column", Column),
        ("character", Character),
        ("leftMargin", LeftMargin),
        ("rightMargin", RightMargin),
        ("insideMargin", InsideMargin),
        ("outsideMargin", OutsideMargin),
    ]
};
const V_FROM: [(&str, doc4me_doc::para::Anchor); 8] = {
    use doc4me_doc::para::Anchor::*;
    [
        ("margin", Margin),
        ("page", Page),
        ("paragraph", Paragraph),
        ("line", Line),
        ("topMargin", TopMargin),
        ("bottomMargin", BottomMargin),
        ("insideMargin", InsideMargin),
        ("outsideMargin", OutsideMargin),
    ]
};
const WRAPS: [(&str, Wrap); 7] = [
    ("inline", Wrap::Inline),
    ("square", Wrap::Square),
    ("tight", Wrap::Tight),
    ("through", Wrap::Through),
    ("topAndBottom", Wrap::TopAndBottom),
    ("behindText", Wrap::BehindText),
    ("inFrontOfText", Wrap::InFrontOfText),
];
const SIDES: [(&str, WrapText); 4] =
    [("bothSides", WrapText::BothSides), ("left", WrapText::Left), ("right", WrapText::Right), ("largest", WrapText::Largest)];

/// `arrange.layout`: the Layout dialog's Position, Text Wrapping and Size, read or set together
/// (one undo step).
fn layout_options(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::para::FloatAlign;
    let (at, obj) = selected(s).ok_or_else(|| CmdError::Disabled("no picture or shape selected".into()))?;
    let Some(f0) = obj.frame().map(|(_, _, f)| f.clone()) else {
        return Err(CmdError::Disabled("the selection has no layout".into()));
    };
    let (w0, h0) = shown_size(s, &at, &obj);
    let name = |list: &[(&'static str, doc4me_doc::para::Anchor)], a| list.iter().find(|(_, x)| *x == a).map_or("column", |(n, _)| *n);
    let keys = [
        "horizontal",
        "horizontalFrom",
        "vertical",
        "verticalFrom",
        "moveWithText",
        "wrap",
        "wrapSide",
        "top",
        "bottom",
        "left",
        "right",
        "width",
        "height",
        "rotation",
    ];
    if !keys.iter().any(|k| v.get(*k).is_some()) {
        let at = |a: Option<FloatAlign>, off: f32, horizontal: bool| a.map_or(json!(off), |a| json!(a.ooxml(horizontal)));
        s.only_read();
        return Ok(json!({
            "horizontal": at(f0.h_align, f0.x, true), "horizontalFrom": name(&H_FROM, f0.h_rel),
            "vertical": at(f0.v_align, f0.y, false), "verticalFrom": name(&V_FROM, f0.v_rel),
            "moveWithText": matches!(f0.v_rel, doc4me_doc::para::Anchor::Paragraph | doc4me_doc::para::Anchor::Line),
            "wrap": WRAPS.iter().find(|(_, w)| *w == f0.wrap).map_or("inline", |(n, _)| *n),
            "wrapSide": SIDES.iter().find(|(_, w)| *w == f0.wrap_text).map_or("bothSides", |(n, _)| *n),
            "top": f0.dist_top, "bottom": f0.dist_bottom, "left": f0.dist, "right": f0.dist,
            "width": w0, "height": h0, "rotation": f0.rot,
        }));
    }
    let pick = |k: &str, list: &[(&'static str, doc4me_doc::para::Anchor)]| -> Result<Option<doc4me_doc::para::Anchor>, CmdError> {
        p::str(v, k)
            .map(|x| list.iter().find(|(n, _)| *n == x).map(|(_, a)| *a).ok_or_else(|| CmdError::Params(format!("unknown `{k}` `{x}`"))))
            .transpose()
    };
    let place = |k: &str, horizontal: bool| -> Result<Option<(Option<FloatAlign>, f32)>, CmdError> {
        match v.get(k) {
            None => Ok(None),
            Some(Value::String(a)) => FloatAlign::from_ooxml(a)
                .filter(|al| al.ooxml(horizontal) == a)
                .map(|al| Some((Some(al), 0.0)))
                .ok_or_else(|| CmdError::Params(format!("unknown `{k}` `{a}`"))),
            Some(x) => x
                .as_f64()
                .map(|n| n as f32)
                .filter(|n| n.is_finite())
                .map(|n| Some((None, n.clamp(-MAX_OFFSET, MAX_OFFSET))))
                .ok_or_else(|| CmdError::Params(format!("`{k}` is an alignment or a number of points"))),
        }
    };
    let (h_from, v_from) = (pick("horizontalFrom", &H_FROM)?, pick("verticalFrom", &V_FROM)?);
    let (horizontal, vertical) = (place("horizontal", true)?, place("vertical", false)?);
    let wrap = p::str(v, "wrap")
        .map(|x| WRAPS.iter().find(|(n, _)| *n == x).map(|(_, w)| *w).ok_or_else(|| CmdError::Params(format!("unknown wrap `{x}`"))))
        .transpose()?;
    let side = p::str(v, "wrapSide")
        .map(|x| SIDES.iter().find(|(n, _)| *n == x).map(|(_, w)| *w).ok_or_else(|| CmdError::Params(format!("unknown wrapSide `{x}`"))))
        .transpose()?;
    let dist = |k| p::f32(v, k).map(|d| d.clamp(0.0, 1584.0));
    let (top, bottom, left, right) = (dist("top"), dist("bottom"), dist("left"), dist("right"));
    let move_with = p::bool(v, "moveWithText");
    // A chart or diagram isn't turned.
    let rotation = p::f32(v, "rotation").filter(|_| is_turnable(&obj)).map(|r| r.rem_euclid(360.0));
    let theme = s.doc.settings.theme_colors.clone();
    let min = min_size(&obj);
    let (w, h) = (p::f32(v, "width").map(|w| w.clamp(min, MAX_OFFSET)), p::f32(v, "height").map(|h| h.clamp(min, MAX_OFFSET)));
    with_obj(s, |o| {
        if w.is_some() || h.is_some() {
            resize_shown(o, (w0, h0), (w.unwrap_or(w0), h.unwrap_or(h0)));
            super::chart::redraw(o, &theme);
            super::smart_art::redraw(o, &theme);
        }
        let Some(f) = o.float_mut() else { return };
        if let Some(wr) = wrap {
            if f.wrap == Wrap::Inline && wr != Wrap::Inline && f.dist == 0.0 {
                f.dist = 9.0;
            }
            f.wrap = wr;
        }
        if let Some(sd) = side {
            f.wrap_text = sd;
        }
        // A position (or what it's measured from) floats an object in line with text.
        let positioned = horizontal.is_some() || vertical.is_some() || h_from.is_some() || v_from.is_some() || move_with.is_some();
        if positioned && f.wrap == Wrap::Inline {
            f.wrap = Wrap::Square;
            f.dist = 9.0;
        }
        if let Some(a) = h_from {
            f.h_rel = a;
        }
        if let Some((al, x)) = horizontal {
            (f.h_align, f.x) = (al, x);
        }
        if let Some(a) = v_from {
            f.v_rel = a;
        }
        // Move with Text: measured from the paragraph; off, from the margin (unless given).
        match move_with {
            Some(true) if v_from.is_none() => f.v_rel = doc4me_doc::para::Anchor::Paragraph,
            Some(false) if v_from.is_none() && matches!(f.v_rel, doc4me_doc::para::Anchor::Paragraph | doc4me_doc::para::Anchor::Line) => {
                f.v_rel = doc4me_doc::para::Anchor::Margin
            }
            _ => {}
        }
        if let Some((al, y)) = vertical {
            (f.v_align, f.y) = (al, y);
        }
        if let Some(t) = top {
            f.dist_top = t;
        }
        if let Some(b) = bottom {
            f.dist_bottom = b;
        }
        // One distance for both sides (Word keeps left and right; Doc4Me one value).
        if let Some(d) = left.or(right) {
            f.dist = match (left, right) {
                (Some(l), Some(r)) => l.max(r),
                _ => d,
            };
        }
        if let Some(r) = rotation {
            f.rot = r;
        }
    })
}

fn unalign(s: &mut Session) -> Result<(), CmdError> {
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("no picture or shape selected".into()))?;
    unalign_from(s, pos, &obj)
}

/// [`unalign`] for the object at `pos`.
pub(super) fn unalign_at(s: &mut Session, pos: &Pos) -> Result<(), CmdError> {
    let obj = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| CmdError::Failed("object vanished".into()))?;
    unalign_from(s, pos.clone(), &obj)
}

fn unalign_from(s: &mut Session, pos: Pos, obj: &InlineObject) -> Result<(), CmdError> {
    use doc4me_doc::para::Anchor;
    let Some((_, _, float)) = obj.frame() else { return Ok(()) };
    if float.h_align.is_none() && float.v_align.is_none() {
        return Ok(());
    }
    let hit = s.layout().object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
    let (ox, oy) = (hit.rect.x - hit.origin.x, hit.rect.y - hit.origin.y);
    edit_float(s, &pos, |f| {
        if f.h_align.is_some() {
            f.h_align = None;
            f.h_rel = Anchor::Column;
            f.x = ox.clamp(-MAX_OFFSET, MAX_OFFSET);
        }
        if f.v_align.is_some() {
            f.v_align = None;
            f.v_rel = Anchor::Paragraph;
            f.y = oy.clamp(-MAX_OFFSET, MAX_OFFSET);
        }
    })?;
    if float.v_align.is_some()
        && let Some(offset) = shifted_float_offset(s, &pos, hit.page, hit.rect.y, hit.origin.y)
    {
        edit_float(s, &pos, |f| f.y = offset.clamp(-MAX_OFFSET, MAX_OFFSET))?;
    }
    Ok(())
}

/// Whether a floating object moves with its text (Word's "Move with Text"): its vertical position
/// follows its paragraph (as layout places any anchor but the page and its margins), rather than
/// being fixed on the page ("Fix Position on Page").
pub fn moves_with_text(f: &Float) -> bool {
    use doc4me_doc::para::Anchor;
    !matches!(f.v_rel, Anchor::Page | Anchor::Margin | Anchor::TopMargin | Anchor::BottomMargin | Anchor::InsideMargin | Anchor::OutsideMargin)
}

/// Arrange › Wrap Text › Move with Text / Fix Position on Page: anchor the selected floating
/// object's vertical position to its paragraph or to the page, keeping it where it is now.
fn move_with_text(s: &mut Session, with_text: bool) -> CmdResult {
    use doc4me_doc::para::Anchor;
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("no picture or shape selected".into()))?;
    let Some((_, _, float)) = obj.frame() else { return Err(CmdError::Disabled("select a floating picture or shape first".into())) };
    if moves_with_text(float) == with_text {
        return Ok(json!({"object": serde_json::to_value(&obj).unwrap_or(Value::Null)}));
    }
    let hit = s.layout().object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
    // Paragraph offsets start at the paragraph's top (the hit's origin), page offsets at the page's.
    let y = if with_text { hit.rect.y - hit.origin.y } else { hit.rect.y };
    let mut o = edit_float(s, &pos, |f| {
        f.v_rel = if with_text { Anchor::Paragraph } else { Anchor::Page };
        f.v_align = None;
        f.y = y.clamp(-MAX_OFFSET, MAX_OFFSET);
    })?;
    if with_text && let Some(offset) = shifted_float_offset(s, &pos, hit.page, hit.rect.y, hit.origin.y) {
        o = edit_float(s, &pos, |f| f.y = offset.clamp(-MAX_OFFSET, MAX_OFFSET))?;
    }
    Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null)}))
}

/// The top-level paragraph of `story` under `(x, y)` on `page`: in the column under `x` (from
/// the section's column geometry), the last one starting at or above `y` (else the first
/// starting in that column; else, with no paragraph starting in that column, the last starting
/// at or above `y` anywhere on the page, else the first). Body paragraphs come from the page's
/// items; header/footer ones from its header and footer. The column matters (#884): layout
/// places a floating object when it lays out its anchor, so text laid out before that (an
/// earlier column) can't wrap around it. (Nor do lines continuing a paragraph from the column
/// before: layout breaks them once, in the column the paragraph starts in.)
pub(crate) fn anchor_paragraph(
    doc: &doc4me_doc::Document,
    layout: &doc4me_layout::DocLayout,
    page: usize,
    (x, y): (f32, f32),
    story: StoryRef,
) -> Option<doc4me_doc::Path> {
    let pg = layout.pages.get(page)?;
    let items: Box<dyn Iterator<Item = &doc4me_layout::Placed> + '_> = match story {
        StoryRef::Body => Box::new(pg.items.iter()),
        StoryRef::Part(_) => Box::new(pg.header.iter().chain(pg.footer.iter())),
    };
    // Top-level text on the page: (path, left, top, starts the paragraph).
    let pieces: Vec<(&doc4me_doc::Path, f32, f32, bool)> = items
        .filter_map(|it| match it {
            doc4me_layout::Placed::Lines { story: s, path, l0, x, y: top, .. } if *s == story && path.depth() == 0 => {
                Some((path, *x, *top, *l0 == 0))
            }
            _ => None,
        })
        .collect();
    let starts: Vec<(&doc4me_doc::Path, f32)> = pieces.iter().filter(|p| p.3).map(|p| (p.0, p.2)).collect();
    // The page's columns (left, right), from its section's column geometry (headers and footers
    // span the text area); the column under `x` is the rightmost one starting at or left of it.
    let boxes = match story {
        StoryRef::Body => doc.sections().get(pg.section).map(|(_, sp)| sp.column_boxes()).unwrap_or_default(),
        StoryRef::Part(_) => Vec::new(),
    };
    let mut cols: Vec<(f32, f32)> =
        boxes.iter().map(|(cx, w)| (pg.body.x + cx, pg.body.x + cx + w)).filter(|c| c.0.is_finite() && c.1.is_finite()).collect();
    cols.sort_by(|a, b| a.0.total_cmp(&b.0));
    let col_of = |px: f32| cols.iter().rposition(|c| c.0 <= px + 0.5).unwrap_or(0);
    let col = col_of(x);
    let in_col: Vec<(&doc4me_doc::Path, f32)> = pieces.iter().filter(|p| p.3 && col_of(p.1) == col).map(|p| (p.0, p.2)).collect();
    let pick = |v: &[(&doc4me_doc::Path, f32)]| v.iter().rev().find(|(_, top)| *top <= y + 0.5).or(v.first()).map(|(p, _)| (*p).clone());
    pick(&in_col).or_else(|| pick(&starts))
}

/// The start of the top-level line of `story` on `page` nearest to `y`.
pub(crate) fn nearest_line(layout: &doc4me_layout::DocLayout, page: usize, y: f32, story: StoryRef) -> Option<Pos> {
    let lines = doc4me_layout::hit::page_lines(layout.pages.get(page)?, story);
    let best = lines.iter().filter(|l| l.path.depth() == 0).min_by(|a, b| {
        let d = |l: &doc4me_layout::hit::LineHit| if y < l.top { l.top - y } else { (y - l.bottom).max(0.0) };
        d(a).total_cmp(&d(b))
    })?;
    let off = best.para.lines.get(best.li)?.start;
    Some(Pos { story, path: best.path.clone(), off })
}

/// The size object `o` at `pos` shows: its own, or the one the page gives a floating one sized as
/// a share of the page or a margin.
pub fn shown_size(s: &mut Session, pos: &Pos, o: &InlineObject) -> (f32, f32) {
    // The page has only the canvas at a member's place.
    if super::canvas::active_member(s).is_some_and(|(at, ..)| at == *pos) {
        return obj_size(o);
    }
    let shared = o.frame().is_some_and(|(_, _, f)| f.wrap != Wrap::Inline && (f.rel_w.is_some() || f.rel_h.is_some()));
    if shared && let Some(hit) = s.layout().object(pos, s.page_hint) {
        return (hit.rect.w, hit.rect.h);
    }
    obj_size(o)
}

/// The size the selected object shows, `None` with none selected.
pub fn selected_size(s: &mut Session) -> Option<(f32, f32)> {
    let (pos, o) = selected_or_text_box(s)?;
    Some(shown_size(s, &pos, &o))
}

/// Give `o`, which shows at the size `shown`, the size `to`. A side that stays as it shows keeps
/// its share of the page or a margin; one that changes gets the length itself.
fn resize_shown(o: &mut InlineObject, shown: (f32, f32), to: (f32, f32)) {
    let Some((ow, oh, f)) = o.frame() else { return };
    let kept = |rel: bool, shown: f32, to: f32| rel && (shown - to).abs() < 0.05;
    let keep = (kept(f.rel_w.is_some(), shown.0, to.0), kept(f.rel_h.is_some(), shown.1, to.1));
    let size = (if keep.0 { ow } else { to.0 }, if keep.1 { oh } else { to.1 });
    if let Some(f) = o.float_mut() {
        if !keep.0 {
            f.rel_w = None;
        }
        if !keep.1 {
            f.rel_h = None;
        }
    }
    o.set_size(size.0, size.1);
}

fn obj_size(o: &InlineObject) -> (f32, f32) {
    o.frame().map_or((0.0, 0.0), |(w, h, _)| (w, h))
}

/// Alt Text: the selected object's description, title and decorative mark, in one undo step.
fn alt_text(s: &mut Session, v: &Value) -> CmdResult {
    let (text, title, decorative) = (p::str(v, "text"), p::str(v, "title"), p::bool(v, "decorative"));
    if text.is_none() && title.is_none() && decorative.is_none() {
        return Err(CmdError::Params("`text`, `title` or `decorative` is required".into()));
    }
    with_obj(s, |o| {
        if let Some(t) = text {
            o.set_alt_text(&p::line_feeds(t));
        }
        if let Some(f) = o.float_mut() {
            if let Some(t) = title {
                f.alt.title = doc4me_doc::para::cap_alt(&p::line_feeds(t));
            }
            if let Some(d) = decorative {
                f.alt.decorative = d;
            }
        }
    })
}

fn with_obj(s: &mut Session, f: impl Fn(&mut InlineObject)) -> CmdResult {
    let (pos, _) = selected(s).ok_or_else(|| CmdError::Disabled("no picture or shape selected".into()))?;
    let o = edit_obj(s, &pos, f)?;
    Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null)}))
}

/// Change the object at `pos`, or the active member of the canvas there; returns it afterwards.
pub(crate) fn edit_obj(s: &mut Session, pos: &Pos, f: impl Fn(&mut InlineObject)) -> Result<InlineObject, CmdError> {
    if let Some(changed) = super::canvas::edit_member_object(s, pos, &f) {
        return changed;
    }
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    let o = para.object_at_mut(pos.off).ok_or_else(|| CmdError::Failed("object vanished".into()))?;
    f(o);
    let o = o.clone();
    para.touch();
    Ok(o)
}

pub(super) fn edit_float(s: &mut Session, pos: &Pos, f: impl Fn(&mut Float)) -> Result<InlineObject, CmdError> {
    edit_obj(s, pos, |o| {
        let before = o.frame().map(|(_, _, f)| (f.spin(), f.is_bare_turn()));
        if let Some(float) = o.float_mut() {
            f(float);
        }
        keep_rotated_room(o, before);
    })
}

/// The stacking order that puts a drawing over every floating one in the document's text, where
/// Word puts a new one; 0 when there are none.
pub(crate) fn top_of_stack(doc: &doc4me_doc::Document) -> u32 {
    let mut top = None;
    doc.objects_in_reading_order(&mut |o| {
        if let Some((_, _, f)) = o.frame().filter(|(_, _, f)| f.wrap != Wrap::Inline) {
            top = top.max(Some(f.z_order));
        }
    });
    top.map_or(0, |z| z.saturating_add(1))
}

fn with_float(s: &mut Session, f: impl Fn(&mut Float)) -> CmdResult {
    let top = top_of_stack(&s.doc);
    with_obj(s, |o| {
        let before = o.frame().map(|(_, _, f)| (f.spin(), f.is_bare_turn()));
        if let Some(float) = o.float_mut() {
            let was_inline = float.wrap == Wrap::Inline;
            f(float);
            // Word's distance from text for a newly wrapped object: 0.125" at the sides.
            if was_inline && float.wrap != Wrap::Inline {
                if float.dist == 0.0 {
                    float.dist = 9.0;
                }
                if float.z_order == 0 {
                    float.z_order = top;
                }
            }
        }
        keep_rotated_room(o, before);
    })
}

/// After an object's rotation changed: its effect extent moves by the change in its turned
/// bounds' overhang, as Word rewrites it when an object is rotated, keeping the room for its
/// shadow and glow. Layout takes an inline object's room from its size and effect extent only,
/// as Word does (zenodo-085's picture turned 5° with no effect extent takes just its height).
fn keep_rotated_room(o: &mut InlineObject, before: Option<(doc4me_geom::Spin, bool)>) {
    let Some((w, h, f)) = o.frame() else { return };
    let Some((before, bare)) = before.filter(|(b, _)| *b != f.spin()) else { return };
    // One turned with no room for the turn (another program's file) had none to take back.
    let old =
        if bare { (0.0, 0.0) } else { Float { rot: before.deg, flip_h: before.flip_h, flip_v: before.flip_v, ..Float::default() }.spin_pad(w, h) };
    let new = f.spin_pad(w, h);
    let (dx, dy) = (new.0 - old.0, new.1 - old.1);
    if let Some(float) = o.float_mut() {
        for (e, d) in float.effect.iter_mut().zip([dx, dy, dx, dy]) {
            *e = (doc4me_geom::finite(*e) + d).clamp(-1584.0, 1584.0);
        }
    }
}

/// Move one position in the selected drawing's page/story/box layer. Renumber that layer so even
/// duplicate values and u32::MAX have room to move, without changing text wrapping or anchors.
/// Bring the selected floating object to the front of its page's others.
pub(crate) fn bring_to_front(s: &mut Session) -> CmdResult {
    reorder(s, true, true)
}

fn reorder(s: &mut Session, forward: bool, extreme: bool) -> CmdResult {
    if let Some(moved) = super::canvas::member_reorder(s, forward, extreme) {
        return moved;
    }
    let (pos, object) = selected(s).ok_or_else(|| CmdError::Disabled("no object selected".into()))?;
    let (_, _, float) = object.frame().ok_or_else(|| CmdError::Disabled("no floating object selected".into()))?;
    let behind = float.wrap == Wrap::BehindText;
    let hits = s.layout().object_index();
    let page = hits.object(&pos, 0).map(|hit| hit.page).ok_or_else(|| CmdError::Failed("object is not laid out".into()))?;
    let container = pos.path.0.split_last().map(|(_, parent)| parent);
    let mut peers = Vec::new();
    for path in s.doc.para_paths(pos.story) {
        if path.0.split_last().map(|(_, parent)| parent) != container {
            continue;
        }
        let Some(para) = s.doc.para(pos.story, &path) else { continue };
        for off in para.object_offsets() {
            let at = Pos { story: pos.story, path: path.clone(), off };
            let Some((_, _, f)) = para.object_at(off).and_then(InlineObject::frame) else { continue };
            if f.wrap != Wrap::Inline && (f.wrap == Wrap::BehindText) == behind && hits.object(&at, 0).map(|hit| hit.page) == Some(page) {
                peers.push((at, f.z_order));
            }
        }
    }
    peers.sort_by_key(|(_, z)| *z);
    let Some(index) = peers.iter().position(|(at, _)| *at == pos) else { return Err(CmdError::Failed("object is not laid out".into())) };
    let target = if extreme {
        if forward { peers.len().saturating_sub(1) } else { 0 }
    } else if forward {
        index.saturating_add(1).min(peers.len().saturating_sub(1))
    } else {
        index.saturating_sub(1)
    };
    if index == target {
        return Ok(json!({"object": object}));
    }
    let picked = peers.remove(index);
    peers.insert(target.min(peers.len()), picked);
    for (rank, (at, _)) in peers.into_iter().enumerate() {
        let z = u32::try_from(rank).map_err(|_| CmdError::Failed("too many floating objects".into()))?;
        edit_float(s, &at, |f| f.z_order = z)?;
    }
    let object = s.doc.para_at(&pos).and_then(|para| para.object_at(pos.off));
    Ok(json!({"object": object}))
}

/// A picture's original size in points, less what is cropped: the pixels, at 96 per inch, of the
/// bitmap its adjustments started from.
pub(crate) fn original_size(s: &Session, o: &InlineObject) -> Option<(f32, f32)> {
    let (w, h) = original(s, o)?.cropped;
    // Past the largest size both sides shrink together.
    let k = (4000.0 / w.max(h).max(1.0)).min(1.0);
    Some((w * k, h * k))
}

/// The size a picture came with, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OriginalSize {
    /// The whole picture, and what its crop leaves of it.
    pub full: (f32, f32),
    pub cropped: (f32, f32),
    /// A bitmap's pixels; none for a drawing (WMF, EMF).
    pub pixels: Option<(u32, u32)>,
}

fn original(s: &Session, o: &InlineObject) -> Option<OriginalSize> {
    let InlineObject::Image { media, crop, .. } = o else { return None };
    let key = s.originals.get(media).unwrap_or(media);
    let bytes = s.doc.media.get(key).or_else(|| s.doc.media.get(media))?;
    let (full, pixels) = match doc4me_render::image_size(bytes) {
        Some((w, h)) => ((w as f32 * 0.75, h as f32 * 0.75), Some((w, h))),
        None => doc4me_render::metafile_size(bytes).map(|(w, h, _)| ((w, h), None))?,
    };
    let part = |lo: f32, hi: f32| (1.0 - lo - hi).max(0.05);
    Some(OriginalSize { full, cropped: (full.0 * part(crop[0], crop[2]), full.1 * part(crop[1], crop[3])), pixels })
}

/// The original size of the selected picture, `None` with none selected or one that can't be read.
pub fn selected_original(s: &Session) -> Option<OriginalSize> {
    original(s, &selected(s)?.1)
}

fn size(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, o) = selected(s).ok_or_else(|| CmdError::Disabled("no object".into()))?;
    let shown = shown_size(s, &pos, &o);
    let (w0, h0) = shown;
    let lock = p::bool(v, "lockAspect").unwrap_or(true);
    let (mut w, mut h) = (w0, h0);
    if p::bool(v, "original") == Some(true) {
        (w, h) = original_size(s, &o).ok_or_else(|| CmdError::Disabled("only a picture that can be read has an original size".into()))?;
    }
    let original = p::bool(v, "original") == Some(true);
    if let Some(sc) = p::f32(v, "scale") {
        w *= sc / 100.0;
        h *= sc / 100.0;
    }
    let (nw, nh) = (p::f32(v, "width"), p::f32(v, "height"));
    match (nw, nh) {
        (Some(nw), Some(nh)) => {
            w = nw;
            h = nh;
        }
        (Some(nw), None) => {
            if lock && w > 0.0 {
                h *= nw / w;
            }
            w = nw;
        }
        (None, Some(nh)) => {
            if lock && h > 0.0 {
                w *= nh / h;
            }
            h = nh;
        }
        _ => {}
    }
    // A size that keeps the proportions fits the limits on both sides together: a very wide
    // picture made taller stays as wide for its height, rather than being squashed.
    let keep = match (nw, nh) {
        (Some(_), Some(_)) => false,
        (None, None) => true,
        _ => lock,
    };
    let (w, h) = if keep && (original || (w0 > 0.0 && h0 > 0.0 && (w, h) != shown)) {
        fit_together(w, h)
    } else {
        // Each side set fits on its own. One left as it was keeps its size: a straight line's 0,
        // or a side a share of the page makes longer still.
        let fit = |v: f32, shown: f32| if !original && v == shown { v } else { v.clamp(1.0, 4000.0) };
        (fit(w, shown.0), fit(h, shown.1))
    };
    // Any drawing: a group's members scale with its frame (its child space is kept); a chart or
    // SmartArt graphic lays itself out again at the new size.
    let theme = s.doc.settings.theme_colors.clone();
    with_obj(s, |o| {
        resize_shown(o, shown, (w, h));
        super::chart::redraw(o, &theme);
        super::smart_art::redraw(o, &theme);
    })
}

/// `w` × `h` scaled by the one factor nearest 1 that puts both sides at 1 to 4000 points; a shape
/// too long and thin for that keeps to 4000 on its long side and 1 on the other.
pub fn fit_together(w: f32, h: f32) -> (f32, f32) {
    let (long, short) = (w.max(h), w.min(h));
    if !(long.is_finite() && short > 0.0) {
        return (w.clamp(1.0, 4000.0), h.clamp(1.0, 4000.0));
    }
    let k = if long > 4000.0 {
        4000.0 / long
    } else if short < 1.0 {
        (1.0 / short).min(4000.0 / long)
    } else {
        1.0
    };
    ((w * k).clamp(1.0, 4000.0), (h * k).clamp(1.0, 4000.0))
}

/// Apply an image operation to the selected picture's bitmap (stored as a new PNG).
fn adjust(s: &mut Session, f: impl Fn(image::DynamicImage) -> image::DynamicImage) -> CmdResult {
    adjust_try(s, |img| Ok(f(img)))
}

/// [`adjust`] for an edit that can refuse: one that draws a bigger bitmap (a frame, a shadow)
/// checks its size first (WordCraft #3611).
fn adjust_try(s: &mut Session, f: impl Fn(image::DynamicImage) -> Result<image::DynamicImage, CmdError>) -> CmdResult {
    let (_, o) = selected(s).ok_or_else(|| CmdError::Disabled("no picture".into()))?;
    let InlineObject::Image { media, .. } = o else { return Err(CmdError::Disabled("not a picture".into())) };
    adjust_from(s, &media, f)
}

/// Give the selected picture the bitmap `f` makes of picture `media`.
fn adjust_from(s: &mut Session, media: &str, f: impl Fn(image::DynamicImage) -> Result<image::DynamicImage, CmdError>) -> CmdResult {
    let bytes = s.doc.media.get(media).cloned().ok_or_else(|| CmdError::Failed("picture data missing".into()))?;
    let img = doc4me_geom::picture::decode(&bytes, doc4me_geom::MAX_DECODED_BYTES)
        .map_err(|e| CmdError::Failed(format!("can't decode the picture: {e}")))?;
    if (img.width() as u64) * (img.height() as u64) > 80_000_000 {
        return Err(too_large());
    }
    let out = f(img)?;
    let mut png = Vec::new();
    out.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| CmdError::Failed(e.to_string()))?;
    let key = s.doc.add_media(png, "png");
    let orig = s.originals.get(media).cloned().unwrap_or_else(|| media.to_string());
    s.originals.entry(key.clone()).or_insert(orig);
    with_obj(s, |o| {
        if let InlineObject::Image { media, .. } = o {
            *media = key.clone();
        }
    })
}

/// What Color, Corrections, Transparency, Artistic Effects, Picture Styles and Picture Border drew
/// on a picture's bitmap: the bitmap they started from and each one's settings, so the next one draws again
/// from that bitmap instead of over the last result. Picking a second style replaces the first,
/// as in Word, instead of framing the frame. Kept in [`Session::picture_looks`] under the
/// media key of the drawn bitmap.
#[derive(Clone, Debug, Default)]
pub struct PictureLook {
    /// The media key of the bitmap before any of them.
    pub base: String,
    /// Color's mode and saturation.
    pub color: Option<(String, f32)>,
    /// Brightness, contrast and sharpness.
    pub light: Option<[f32; 3]>,
    /// Percent.
    pub transparency: Option<f32>,
    pub effect: Option<String>,
    pub style: Option<String>,
    pub border: Option<(Rgb, u32)>,
    /// The drawn bitmap: a media key that names other bytes later (undo then a new picture
    /// reusing the key) is not this look's.
    pub drawn: std::sync::Arc<Vec<u8>>,
}

impl PictureLook {
    fn is_plain(&self) -> bool {
        self.color.is_none()
            && self.light.is_none()
            && self.transparency.is_none()
            && self.effect.is_none()
            && self.style.is_none()
            && self.border.is_none()
    }
}

/// `img` with brightness, contrast and sharpness changed (each -100 to 100).
fn corrected(mut img: image::DynamicImage, [b, c, sharpen]: [f32; 3]) -> image::DynamicImage {
    if b != 0.0 {
        img = image::DynamicImage::ImageRgba8(image::imageops::colorops::brighten(&img, (b * 2.55) as i32));
    }
    if c != 0.0 {
        img = image::DynamicImage::ImageRgba8(image::imageops::colorops::contrast(&img, c));
    }
    if sharpen > 0.0 {
        img = img.unsharpen(1.0 + sharpen / 50.0, 2);
    } else if sharpen < 0.0 && (-sharpen / 25.0).is_normal() {
        // `blur` asserts on a subnormal width.
        img = img.blur(-sharpen / 25.0);
    }
    img
}

/// `img` faded by `percent`.
fn faded(img: image::DynamicImage, percent: f32) -> image::DynamicImage {
    let mut rgba = img.to_rgba8();
    for px in rgba.pixels_mut() {
        px.0[3] = (px.0[3] as f32 * (1.0 - percent / 100.0)) as u8;
    }
    image::DynamicImage::ImageRgba8(rgba)
}

/// Change the corrections the file gives the selected picture, once a command replaces them.
fn edit_pic_fx(s: &mut Session, change: impl Fn(&mut doc4me_doc::picfx::PicFx)) -> CmdResult {
    with_obj(s, |o| {
        if let InlineObject::Image { float, .. } = o {
            change(&mut float.pic_fx);
        }
    })
}

/// Change one of the selected picture's [`PictureLook`] settings and draw it again from the bitmap
/// under them (colour, corrections, transparency, effect, style, then border).
/// The transparency set on the selected picture since it was inserted or opened, in percent.
pub fn picture_transparency(s: &Session) -> Option<f32> {
    let Some((_, InlineObject::Image { media, .. })) = selected(s) else { return None };
    let current = s.doc.media.get(&media);
    let look = s.picture_looks.get(&media).filter(|l| current.is_some_and(|c| std::sync::Arc::ptr_eq(c, &l.drawn)));
    Some(look.and_then(|l| l.transparency).unwrap_or(0.0))
}

fn relook(s: &mut Session, change: impl FnOnce(&mut PictureLook)) -> CmdResult {
    let (_, o) = selected(s).ok_or_else(|| CmdError::Disabled("no picture".into()))?;
    let InlineObject::Image { media, .. } = o else { return Err(CmdError::Disabled("not a picture".into())) };
    let cur = s.doc.media.get(&media).cloned();
    let mut look = s
        .picture_looks
        .get(&media)
        .filter(|l| cur.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(c, &l.drawn)) && s.doc.media.contains_key(&l.base))
        .cloned()
        .unwrap_or_else(|| PictureLook { base: media.clone(), ..Default::default() });
    change(&mut look);
    if look.is_plain() {
        // Nothing left on it: the bitmap as it was.
        let base = look.base.clone();
        return with_obj(s, |o| {
            if let InlineObject::Image { media, .. } = o {
                *media = base.clone();
            }
        });
    }
    let l = look.clone();
    let out = adjust_from(s, &look.base, move |img| {
        let mut img = match &l.color {
            Some((mode, sat)) => recolor(img, mode, *sat),
            None => img,
        };
        if let Some(light) = l.light {
            img = corrected(img, light);
        }
        if let Some(t) = l.transparency {
            img = faded(img, t);
        }
        if let Some(e) = &l.effect {
            img = artistic_effect(img, e);
        }
        let border = l.border.map(|(c, w)| ([c.0, c.1, c.2, 255], w));
        if let Some(st) = &l.style {
            img = picture_style(img, st, border.map(|(c, _)| c))?;
        }
        if let Some((c, w)) = border {
            img = frame(img, w, c)?;
        }
        Ok(img)
    })?;
    if let Some((_, InlineObject::Image { media, .. })) = selected(s)
        && let Some(drawn) = s.doc.media.get(&media).cloned()
    {
        s.picture_looks.insert(media, PictureLook { drawn, ..look });
    }
    Ok(out)
}

/// Artistic effect `e` drawn on `img`.
fn artistic_effect(img: image::DynamicImage, e: &str) -> image::DynamicImage {
    match e {
        "blur" => img.blur(3.0),
        "sharpen" => img.unsharpen(2.0, 2),
        "invert" => {
            let mut i = img;
            i.invert();
            i
        }
        "posterize" => {
            let mut rgba = img.to_rgba8();
            for px in rgba.pixels_mut() {
                for c in px.0.iter_mut().take(3) {
                    *c = (*c / 64) * 85;
                }
            }
            image::DynamicImage::ImageRgba8(rgba)
        }
        "pixelate" => {
            let (w, h) = (img.width().max(1), img.height().max(1));
            img.resize_exact((w / 12).max(1), (h / 12).max(1), image::imageops::FilterType::Nearest).resize_exact(
                w,
                h,
                image::imageops::FilterType::Nearest,
            )
        }
        _ => img,
    }
}

fn reset(s: &mut Session, _: &Value) -> CmdResult {
    let (_, o) = selected(s).ok_or_else(|| CmdError::Disabled("no picture".into()))?;
    let InlineObject::Image { media, .. } = o else { return Err(CmdError::Disabled("not a picture".into())) };
    let orig = s.originals.get(&media).cloned().unwrap_or(media);
    // Like Word, Reset Picture discards every correction, those read from the file included.
    with_obj(s, |o| {
        if let InlineObject::Image { media, crop, float, .. } = o {
            *media = orig.clone();
            *crop = [0.0; 4];
            float.pic_fx = Default::default();
        }
    })
}

/// The file format of a picture's original bytes, as a file extension. Preserve vector
/// metafiles and SVG when they are embedded alongside raster formats.
pub fn picture_format(bytes: &[u8]) -> &'static str {
    match bytes.get(..4) {
        Some([0xD7, 0xCD, 0xC6, 0x9A]) => "wmf",
        Some([0x01, 0x00, 0x00, 0x00]) if bytes.get(40..44) == Some(b" EMF") => "emf",
        _ if bytes.iter().take(256).copied().skip_while(u8::is_ascii_whitespace).take(5).eq(*b"<?xml") || bytes.starts_with(b"<svg") => "svg",
        _ => super::insert::image_ext(bytes),
    }
}

/// The selected picture's original bytes and a suggested file name in their own format.
pub fn selected_picture_file(s: &Session) -> Option<(String, std::sync::Arc<Vec<u8>>)> {
    let (_, InlineObject::Image { media, .. }) = selected(s)? else { return None };
    let bytes = s.doc.media.get(&media)?.clone();
    let ext = picture_format(&bytes);
    Some((format!("Picture.{ext}"), bytes))
}

/// Save the selected picture's original bytes to a path, adding its extension when missing.
fn save_picture(s: &mut Session, v: &Value) -> CmdResult {
    let path = p::str(v, "path").filter(|p| !p.trim().is_empty()).ok_or_else(|| CmdError::Params("`path` required".into()))?;
    let (_, bytes) = selected_picture_file(s).ok_or_else(|| CmdError::Disabled("select a picture first".into()))?;
    let format = picture_format(&bytes);
    let has_ext = std::path::Path::new(path).extension().is_some_and(|e| !e.is_empty());
    let path = if has_ext { path.to_string() } else { format!("{path}.{format}") };
    crate::io::write_file(&path, &bytes).map_err(CmdError::Failed)?;
    Ok(json!({"path": path, "format": format, "bytes": bytes.len()}))
}

fn save_embedded(s: &mut Session, v: &Value) -> CmdResult {
    let (part, bytes) = embedded_file(s).map_err(|why| CmdError::Disabled(why.into()))?;
    let name = file_name(&part);
    // Without a path the window asks for one, as Save As does.
    let Some(path) = p::str(v, "path").filter(|x| !x.trim().is_empty()) else {
        s.push_ui_request(json!({"open": "saveEmbedded", "part": part}));
        return Ok(json!({"saved": false, "dialog": "saveEmbedded", "name": name, "part": part, "bytes": bytes.len()}));
    };
    write_embedded(s, &EmbeddedFile { name: name.clone(), part: part.clone(), bytes: std::sync::Arc::clone(&bytes) }, path)?;
    Ok(json!({"saved": true, "path": path, "name": name, "part": part, "bytes": bytes.len()}))
}

/// Write an embedded object's file to `path`, never over the open document's own file.
pub fn write_embedded(s: &Session, file: &EmbeddedFile, path: &str) -> Result<(), CmdError> {
    let destination = std::path::Path::new(path);
    if let Some(open) = &s.path {
        let destination = destination.canonicalize().unwrap_or_else(|_| destination.to_path_buf());
        let open = open.canonicalize().unwrap_or_else(|_| open.to_path_buf());
        let same = if cfg!(windows) { destination.to_string_lossy().eq_ignore_ascii_case(&open.to_string_lossy()) } else { destination == open };
        if same {
            return Err(CmdError::Failed("the embedded file can't replace the open document".into()));
        }
    }
    crate::io::write_file(path, &file.bytes).map_err(CmdError::Failed)
}

fn recolor(img: image::DynamicImage, mode: &str, sat: f32) -> image::DynamicImage {
    let mut rgba = img.to_rgba8();
    for px in rgba.pixels_mut() {
        let [r, g, b, a] = px.0;
        let (rf, gf, bf) = (r as f32, g as f32, b as f32);
        let l = 0.299 * rf + 0.587 * gf + 0.114 * bf;
        let out = match mode {
            "grayscale" => [l, l, l],
            "sepia" => [
                (0.393 * rf + 0.769 * gf + 0.189 * bf).min(255.0),
                (0.349 * rf + 0.686 * gf + 0.168 * bf).min(255.0),
                (0.272 * rf + 0.534 * gf + 0.131 * bf).min(255.0),
            ],
            "washout" => [rf * 0.35 + 255.0 * 0.65, gf * 0.35 + 255.0 * 0.65, bf * 0.35 + 255.0 * 0.65],
            "blackAndWhite" => {
                let v = if l > 127.0 { 255.0 } else { 0.0 };
                [v, v, v]
            }
            "tint" => [l * 0.6 + 0.4 * 0x3B as f32, l * 0.6 + 0.4 * 0x5B as f32, l * 0.6 + 0.4 * 0xDB as f32],
            _ => {
                let k = sat / 100.0;
                [l + (rf - l) * k, l + (gf - l) * k, l + (bf - l) * k]
            }
        };
        px.0 = [out[0].clamp(0.0, 255.0) as u8, out[1].clamp(0.0, 255.0) as u8, out[2].clamp(0.0, 255.0) as u8, a];
    }
    image::DynamicImage::ImageRgba8(rgba)
}

/// Flood the border-connected region close to the corner colour with transparency.
fn remove_background(img: image::DynamicImage, tol: f32) -> image::DynamicImage {
    let mut rgba = img.to_rgba8();
    clear_background(&mut rgba, tol);
    image::DynamicImage::ImageRgba8(rgba)
}

/// [`remove_background`] on `rgba`, a row span at a time: besides the border's seeds, the stack
/// holds one for each run of matching pixels beside a filled span, instead of four for every
/// pixel filled (#3647). Returns the most seeds it held.
fn clear_background(rgba: &mut image::RgbaImage, tol: f32) -> usize {
    let (w, h) = rgba.dimensions();
    let Some(bg) = rgba.get_pixel_checked(0, 0).map(|p| p.0) else { return 0 };
    let close = |p: [u8; 4]| (0..3).map(|i| (p[i] as f32 - bg[i] as f32).abs()).fold(0.0f32, f32::max) <= tol;
    let at = |x: u32, y: u32| y as usize * w as usize + x as usize;
    // Not cleared yet, and close to the corner colour.
    let open = |rgba: &image::RgbaImage, seen: &[bool], x: u32, y: u32| {
        !seen.get(at(x, y)).copied().unwrap_or(true) && rgba.get_pixel_checked(x, y).is_some_and(|p| close(p.0))
    };
    let mut seen = vec![false; (w as usize) * (h as usize)];
    let mut stack = border_pixels(w, h);
    let mut most = stack.len();
    while let Some((x, y)) = stack.pop() {
        if !open(rgba, &seen, x, y) {
            continue;
        }
        let (x0, x1) = run_span(x, y, w, |xi, yi| open(rgba, &seen, xi, yi));
        for xi in x0..=x1 {
            if let Some(s) = seen.get_mut(at(xi, y)) {
                *s = true;
            }
            if let Some(p) = rgba.get_pixel_mut_checked(xi, y) {
                p.0[3] = 0;
            }
        }
        for ny in [y.checked_sub(1), y.checked_add(1).filter(|&n| n < h)].into_iter().flatten() {
            push_open_runs(&mut stack, x0, x1, ny, |xi, yi| open(rgba, &seen, xi, yi));
        }
        most = most.max(stack.len());
    }
    most
}

fn too_large() -> CmdError {
    CmdError::Failed("picture is too large to edit".into())
}

/// A `w` × `h` bitmap of `fill` for an edit to draw on, refused when the picture it makes would be
/// too large to draw (two RGBA buffers within the decode budget), before it is allocated
/// (WordCraft #3611: Thick Frame on a 1 × 2,000,000 picture asked for about 1.8 TB and aborted the
/// process, outside `Session::run`'s panic guard).
fn canvas(w: u32, h: u32, fill: [u8; 4]) -> Result<image::RgbaImage, CmdError> {
    if !doc4me_geom::decode_fits(w, h, doc4me_geom::MAX_DECODED_BYTES) {
        return Err(too_large());
    }
    Ok(image::RgbaImage::from_pixel(w, h, image::Rgba(fill)))
}

/// `w` and `h` grown by `pad` on every side, None past `u32`.
fn grown(w: u32, h: u32, pad: u32) -> Option<(u32, u32)> {
    let twice = pad.checked_mul(2)?;
    Some((w.checked_add(twice)?, h.checked_add(twice)?))
}

fn frame(img: image::DynamicImage, border: u32, color: [u8; 4]) -> Result<image::DynamicImage, CmdError> {
    let (w, h) = grown(img.width(), img.height(), border).ok_or_else(too_large)?;
    let mut out = canvas(w, h, color)?;
    // Copied, not blended: the frame goes around the picture and never shows through it.
    image::imageops::replace(&mut out, &img.to_rgba8(), border as i64, border as i64);
    Ok(image::DynamicImage::ImageRgba8(out))
}

/// `p` covering `a` of its pixel (of 255) with `color` covering `b` more of it beside `p`, not
/// under it: `color` fills what a style left clear and never shows through the picture.
fn beside(p: image::Rgba<u8>, a: f32, color: [u8; 4], b: f32) -> image::Rgba<u8> {
    if b <= 0.0 {
        return p;
    }
    let mix = |i: usize| ((p.0[i] as f32 * a + color[i] as f32 * b) / (a + b)).round() as u8;
    image::Rgba([mix(0), mix(1), mix(2), (a + b).round() as u8])
}

/// `img` in a picture style. `behind` is the colour of the border that goes around it next, if
/// one does: it fills what the style cuts away (Rounded, Soft Edge) or adds around the picture
/// (Shadow), as it did when the border was blended under the whole picture, so no gap opens
/// between the two. The picture's own clear pixels stay as the style alone draws them.
fn picture_style(img: image::DynamicImage, style: &str, behind: Option<[u8; 4]>) -> Result<image::DynamicImage, CmdError> {
    let m = (img.width().max(img.height()) / 40).max(4);
    Ok(match style {
        "thickFrame" => frame(frame(img, m * 2, [255, 255, 255, 255])?, m / 2, [40, 40, 40, 255])?,
        "rounded" | "softEdge" => {
            let mut rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let r = (w.min(h) as f32) * if style == "rounded" { 0.12 } else { 0.0 };
            let feather = if style == "softEdge" { (w.min(h) as f32 * 0.08).max(2.0) } else { 1.5 };
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dx = (r - fx).max(fx - (w as f32 - r)).max(0.0);
                    let dy = (r - fy).max(fy - (h as f32 - r)).max(0.0);
                    let edge = (fx.min(w as f32 - fx)).min(fy.min(h as f32 - fy));
                    let inside = if r > 0.0 && dx > 0.0 && dy > 0.0 { r - (dx * dx + dy * dy).sqrt() } else { edge };
                    let k = (inside / feather).clamp(0.0, 1.0);
                    let p = rgba.get_pixel_mut(x, y);
                    let own = p.0[3] as f32;
                    let a = own * k;
                    p.0[3] = a as u8;
                    if let Some(c) = behind {
                        // Only what the style removed of the picture's own alpha: clear stays clear.
                        *p = beside(*p, a, c, own * (1.0 - k));
                    }
                }
            }
            image::DynamicImage::ImageRgba8(rgba)
        }
        "shadow" => {
            let (w, h) = (img.width(), img.height());
            let off = m;
            let (pw, ph) = grown(w, h, off).ok_or_else(too_large)?;
            let mut out = canvas(pw, ph, [0, 0, 0, 0])?;
            // A rectangle of alpha 90 the picture's size, one and a half margins in, blurred. Its
            // blur is the product of its sides' blurs along each axis, so it is drawn from two
            // profiles, not by blurring every pixel with a kernel that grows with the picture.
            let (sigma, start) = (off as f32 / 2.0, off + off / 2);
            let (xs, ys) = (blurred_span(pw, start, w, sigma), blurred_span(ph, start, h, sigma));
            for (x, y, p) in out.enumerate_pixels_mut() {
                let k = xs.get(x as usize).copied().unwrap_or(0.0) * ys.get(y as usize).copied().unwrap_or(0.0);
                p.0[3] = (90.0 * k).round() as u8;
            }
            image::imageops::overlay(&mut out, &img.to_rgba8(), 0, 0);
            if let Some(c) = behind {
                // The margin the shadow falls on, not the picture.
                for (_, _, p) in out.enumerate_pixels_mut().filter(|(x, y, _)| *x >= w || *y >= h) {
                    let a = p.0[3] as f32;
                    *p = beside(*p, a, c, 255.0 - a);
                }
            }
            image::DynamicImage::ImageRgba8(out)
        }
        _ => frame(img, m, [255, 255, 255, 255])?,
    })
}

/// How much of a span `len` long from `start` covers each of `n` positions once blurred with the
/// Gaussian `image::imageops::blur` uses for `sigma` (outside the `n` positions counts as clear):
/// 0 to 1. Each position is one difference of the kernel's running sums.
fn blurred_span(n: u32, start: u32, len: u32, sigma: f32) -> Vec<f32> {
    let kernel = gaussian_kernel(sigma);
    let mut sums = vec![0.0f32];
    for k in &kernel {
        sums.push(sums.last().copied().unwrap_or(0.0) + k);
    }
    let (size, r) = (kernel.len() as i64, (kernel.len() / 2) as i64);
    let sum_to = |k: i64| sums.get(k.clamp(0, size) as usize).copied().unwrap_or(0.0);
    let (start, end) = (i64::from(start), i64::from(start) + i64::from(len));
    // Position i takes weight k from i + k - r, inside the span for k in [start - i + r, end - i + r).
    (0..i64::from(n)).map(|i| sum_to(end - i + r) - sum_to(start - i + r)).collect()
}

/// The normalized kernel `image::imageops::blur` (0.25) uses for `sigma`: odd, about 6.7 σ wide.
fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    let size = ((((sigma - 0.8) / 0.3 + 1.0) * 2.0 + 1.0).max(3.0) as usize) | 1;
    let mean = (size / 2) as f32;
    let weights: Vec<f32> = (0..size).map(|x| (-0.5 * ((x as f32 - mean) / sigma).powi(2)).exp()).collect();
    let total: f32 = weights.iter().sum();
    weights.into_iter().map(|v| v / total).collect()
}

/// Every pixel on the image's edge, the flood-fill seeds.
fn border_pixels(w: u32, h: u32) -> Vec<(u32, u32)> {
    let mut stack = Vec::new();
    for x in 0..w {
        stack.push((x, 0));
        stack.push((x, h - 1));
    }
    for y in 0..h {
        stack.push((0, y));
        stack.push((w - 1, y));
    }
    stack
}

/// The horizontal run of open pixels around `(x, y)`, both ends included.
fn run_span(x: u32, y: u32, w: u32, open: impl Fn(u32, u32) -> bool) -> (u32, u32) {
    let (mut x0, mut x1) = (x, x);
    while x0 > 0 && open(x0 - 1, y) {
        x0 -= 1;
    }
    while x1 + 1 < w && open(x1 + 1, y) {
        x1 += 1;
    }
    (x0, x1)
}

/// Queues the first pixel of each open run in row `ny` between `x0` and `x1`.
fn push_open_runs(stack: &mut Vec<(u32, u32)>, x0: u32, x1: u32, ny: u32, open: impl Fn(u32, u32) -> bool) {
    let mut xi = x0;
    while xi <= x1 {
        if open(xi, ny) {
            stack.push((xi, ny));
            while xi <= x1 && open(xi, ny) {
                xi += 1;
            }
        } else {
            xi += 1;
        }
    }
}

/// The selected pictures, shapes, text boxes and groups: the one the selection holds, then
/// those added to it ([`Session::also_selected`]), each once, in the body.
pub fn picked_objects(s: &Session) -> Vec<Pos> {
    let Some((first, _)) = object_selection(s) else { return Vec::new() };
    let mut out = vec![first];
    for p in &s.also_selected {
        if !out.contains(p) && s.doc.para_at(p).and_then(|q| q.object_at(p.off)).is_some_and(InlineObject::is_drawing) {
            out.push(p.clone());
        }
    }
    out
}

/// The colour the shapes and canvases a colour command would change all have now, for a colour picker to start from:
/// their solid fill (`shape.fill`), outline (`shape.outline`) or glow (`shape.effects`). `None` without one, or where
/// they differ.
pub fn current_color(s: &Session, command: &str) -> Option<Rgb> {
    let one = |o: &InlineObject| match (command, o) {
        ("shape.fill", InlineObject::Shape { fill, extra, .. }) => fill.filter(|_| extra.gradient.is_none()),
        ("shape.fill", o) => o.canvas_style().and_then(|c| c.fill),
        ("shape.outline", InlineObject::Shape { stroke, .. }) => *stroke,
        ("shape.outline", o) => o.canvas_style().and_then(|c| c.stroke),
        ("shape.effects", InlineObject::Shape { effects, .. }) => effects.glow.as_ref().map(|g| g.color),
        _ => None,
    };
    let takes = if command == "shape.effects" { is_shape } else { is_shape_or_canvas };
    let mut all = target_objects(s, crate::ObjectTargets { takes, each: true })
        .into_iter()
        .filter_map(|pos| s.doc.para_at(&pos).and_then(|q| q.object_at(pos.off)).map(one));
    let first = all.next()??;
    all.all(|c| c == Some(first)).then_some(first)
}

/// The objects `targets` takes among those selected (the selection's own and those added to it), or,
/// with no object selected, the text box whose text the caret is in.
fn target_objects(s: &Session, targets: crate::ObjectTargets) -> Vec<Pos> {
    /// Most objects one command changes.
    const MOST: usize = 10_000;
    let mut out: Vec<Pos> = selected_all(s, MOST).into_iter().filter(|(_, o)| (targets.takes)(o)).map(|(p, _)| p).collect();
    for pos in picked_objects(s) {
        if !out.contains(&pos) && s.doc.para_at(&pos).and_then(|q| q.object_at(pos.off)).is_some_and(targets.takes) {
            out.push(pos);
        }
    }
    if out.is_empty()
        && selected(s).is_none()
        && let Some((pos, id)) = text_box_target(s)
        && let Some(o) = s.doc.para_at(&pos).and_then(|q| q.object_at(pos.off))
        && matches!(o, InlineObject::Shape { story: Some(story), .. } if *story == id)
        && (targets.takes)(o)
    {
        out.push(pos);
    }
    out
}

/// The shapes, text boxes and drawing canvases that Shape Fill and Shape Outline change: those
/// selected, the member picked in a canvas, or the text box whose text the caret is in.
pub fn styled_shapes(s: &Session) -> Vec<InlineObject> {
    let member = super::canvas::selected_member(s).or_else(|| super::canvas::text_box_member(s));
    if let Some((_, _, member)) = member {
        return if is_shape_or_canvas(member) { vec![member.clone()] } else { Vec::new() };
    }
    let targets = crate::ObjectTargets { takes: is_shape_or_canvas, each: true };
    target_objects(s, targets).iter().filter_map(|pos| s.doc.para_at(pos)?.object_at(pos.off).cloned()).collect()
}

/// Why a command that changes objects can't run, given `enabled`'s answer for the selected one.
pub(crate) fn why_no_target(s: &Session, targets: crate::ObjectTargets, enabled: Option<&'static str>) -> Option<&'static str> {
    if enabled.is_none() || enabled == Some(IN_CANVAS) || super::canvas::selected_member(s).is_some() {
        return enabled;
    }
    if let Some((_, _, member)) = super::canvas::text_box_member(s) {
        return if (targets.takes)(member) { None } else { enabled };
    }
    // The selected object's own reason stands; another one, or the caret's text box, can still do.
    let first = selected(s).map(|(p, _)| p);
    if !targets.each && first.is_some() {
        return enabled;
    }
    if target_objects(s, targets).iter().all(|p| Some(p) == first.as_ref()) { enabled } else { None }
}

/// Run a command that changes the selected object on each object it is for, then put the
/// selection back.
pub(crate) fn run_on_objects(s: &mut Session, targets: crate::ObjectTargets, run: fn(&mut Session, &Value) -> CmdResult, v: &Value) -> CmdResult {
    // The caret in a canvas's text box: the command changes that member.
    if let Some((pos, index, member)) = super::canvas::text_box_member(s)
        && (targets.takes)(member)
    {
        return super::canvas::with_member(s, pos, index, |s| run(s, v));
    }
    let mut at = if super::canvas::selected_member(s).is_some() { Vec::new() } else { target_objects(s, targets) };
    if !targets.each {
        at.truncate(1);
    }
    // One selected object, the usual case: the command as it is.
    if at.is_empty() || (at.len() == 1 && selected(s).is_some_and(|(p, _)| Some(&p) == at.first())) {
        return run(s, v);
    }
    let locked = |pos: &Pos| s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)?.frame()).is_some_and(|(_, _, f)| f.locked);
    if at.iter().any(locked) {
        return Err(CmdError::Disabled("the object is locked".into()));
    }
    let (sel, also) = (s.sel.clone(), s.also_selected.clone());
    let (originals, looks) = (s.originals.clone(), s.picture_looks.clone());
    let mut out = Ok(Value::Null);
    for pos in at {
        s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos } };
        s.also_selected.clear();
        out = run(s, v);
        if out.is_err() {
            (s.originals, s.picture_looks) = (originals, looks);
            break;
        }
    }
    (s.sel, s.also_selected) = (sel, also);
    out
}

fn is_image(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Image { .. })
}
fn is_shape(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Shape { .. })
}
fn is_shape_or_canvas(o: &InlineObject) -> bool {
    is_shape(o) || o.is_canvas()
}
fn is_text_shape(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Shape { story: Some(_), .. })
}
/// A drawing whose place and size on the page can change.
fn is_movable(o: &InlineObject) -> bool {
    o.is_drawing() && !is_frozen(o)
}
fn is_turnable(o: &InlineObject) -> bool {
    o.is_drawing() && !matches!(o, InlineObject::Graphic { .. })
}

/// The commands that change every selected object, and those that change one.
fn with_targets(spec: CommandSpec) -> CommandSpec {
    match spec.id {
        "picture.size" => spec.each(is_movable),
        "arrange.rotate" | "arrange.rotation" => spec.each(is_turnable),
        "arrange.wrap" | "arrange.wrapText" | "arrange.align" | "arrange.position" => spec.each(is_movable),
        "shape.size" | "shape.rotation" | "shape.fill" | "shape.outline" => spec.each(is_shape_or_canvas),
        "shape.effects" | "shape.change" => spec.each(is_shape),
        "shape.textDirection" | "shape.alignText" => spec.each(is_text_shape),
        "picture.corrections"
        | "picture.color"
        | "picture.iconColor"
        | "picture.effects"
        | "picture.transparency"
        | "picture.removeBackground"
        | "picture.reset"
        | "picture.style"
        | "picture.border" => spec.each(is_image),
        "arrange.bounds" | "arrange.layout" | "object.altText" | "shape.format" => spec.object(is_movable),
        "arrange.moveWithText"
        | "arrange.nudge"
        | "arrange.bringToFront"
        | "arrange.bringForward"
        | "arrange.sendBackward"
        | "arrange.sendToBack" => spec.object(|o| is_movable(o) && o.is_floating()),
        "shape.cornerRadius" => spec.object(|o| matches!(o, InlineObject::Shape { kind: doc4me_doc::para::ShapeKind::RoundedRectangle, .. })),
        _ => spec,
    }
}

/// The object a `select.addObject` item names: a position, or a Selection Pane index.
fn object_ref(s: &Session, v: &Value) -> Result<Pos, CmdError> {
    let pos = match v.as_u64() {
        Some(n) => all_objects(s).into_iter().nth(usize::try_from(n).unwrap_or(usize::MAX)).map(|(p, _)| p),
        None => super::parse_pos(v),
    };
    pos.filter(|p| movable_story(s, p.story) && s.doc.para_at(p).and_then(|q| q.object_at(p.off)).is_some_and(InlineObject::is_drawing))
        .ok_or_else(|| CmdError::Params("no picture or shape there".into()))
}

/// Add objects to the selection (Shift+click): the first one is selected if no object is yet;
/// one already selected is taken out again.
fn add_object(s: &mut Session, v: &Value) -> CmdResult {
    let mut items: Vec<Value> = match v.get("objects").and_then(Value::as_array) {
        Some(a) => a.iter().take(1000).cloned().collect(),
        None => Vec::new(),
    };
    if let Some(p) = v.get("pos") {
        items.push(p.clone());
    }
    if let Some(i) = v.get("index") {
        items.push(i.clone());
    }
    if items.is_empty() {
        return Err(CmdError::Params("`pos`, `index` or `objects` required".into()));
    }
    for it in &items {
        let pos = object_ref(s, it)?;
        match object_selection(s).map(|(p, _)| p) {
            None => {
                s.also_selected.clear();
                s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos } };
            }
            Some(first) if first == pos => {}
            Some(_) => {
                if let Some(i) = s.also_selected.iter().position(|p| *p == pos) {
                    s.also_selected.remove(i);
                } else {
                    s.also_selected.push(pos);
                }
            }
        }
    }
    Ok(json!({"selected": picked_objects(s).iter().map(super::pos_json).collect::<Vec<_>>()}))
}

/// Group the selected objects (Layout › Arrange › Group): one floating group object, anchored
/// where the first of them was, in the box around them all; they keep their places and sizes.
/// A group among them is merged in (its members join the new group).
fn group(s: &mut Session, _: &Value) -> CmdResult {
    use doc4me_doc::para::GroupChild;
    let mut picks = picked_objects(s);
    if picks.len() < 2 {
        return Err(CmdError::Disabled("select two or more pictures or shapes first".into()));
    }
    picks.sort();
    let layout = s.layout();
    let mut found = Vec::new();
    let story = picks.first().cloned().map(|p| p.story).ok_or_else(|| CmdError::Failed("nothing to group".into()))?;
    if picks.iter().any(|p| p.story != story) {
        return Err(CmdError::Disabled("objects in different stories (body, header, footer) can't be grouped".into()));
    }
    for pos in &picks {
        if pos.path.depth() > 0 || !movable_story(s, pos.story) {
            return Err(CmdError::Disabled("only objects in the body text, headers and footers (not in tables) can be grouped".into()));
        }
        let obj = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| CmdError::Failed("object vanished".into()))?;
        if matches!(obj, InlineObject::Graphic { .. }) {
            return Err(CmdError::Disabled(FROZEN.into()));
        }
        if obj.is_canvas() {
            return Err(CmdError::Disabled("a drawing canvas can't be grouped".into()));
        }
        if !obj.is_floating() {
            return Err(CmdError::Disabled("objects in line with text can't be grouped: choose a text wrapping for them first".into()));
        }
        let hit = layout.object(pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        found.push((obj, hit));
    }
    let page = found.first().map(|(_, h)| h.page).unwrap_or(0);
    if found.iter().any(|(_, h)| h.page != page) {
        return Err(CmdError::Disabled("objects on different pages can't be grouped".into()));
    }
    // The members as they show on the page: each one's unturned frame and turn (a group among
    // them gives its members, its turn taken into theirs).
    let mut shown: Vec<([f32; 4], Spin, &InlineObject)> = Vec::new();
    for (obj, hit) in &found {
        let r = hit.rect;
        match obj {
            InlineObject::Group { .. } => shown.extend(shown_members(obj, [r.x, r.y, r.w, r.h])),
            _ => shown.push(([r.x, r.y, r.w, r.h], hit.spin, obj)),
        }
    }
    // The group's box takes in what they cover, turned.
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for ([x, y, w, h], spin, _) in &shown {
        let b = spin.bounds(doc4me_geom::Rect::new(*x, *y, *w, *h));
        (x0, y0) = (x0.min(b.x), y0.min(b.y));
        (x1, y1) = (x1.max(b.right()), y1.max(b.bottom()));
    }
    if shown.is_empty() {
        return Err(CmdError::Failed("nothing to group".into()));
    }
    // `shown` already has the members of any picked group merged in, so this counts the
    // flattened members. Readers stop at the cap and would drop the rest.
    if shown.len() > doc4me_doc::para::MAX_GROUP_CHILDREN {
        return Err(CmdError::Disabled(format!("too many objects to group (at most {})", doc4me_doc::para::MAX_GROUP_CHILDREN)));
    }
    let (w, h) = ((x1 - x0).clamp(1.0, MAX_OFFSET), (y1 - y0).clamp(1.0, MAX_OFFSET));
    // Each member keeps its turn: the group itself starts unturned.
    let children: Vec<GroupChild> = shown
        .into_iter()
        .map(|([x, y, cw, ch], spin, obj)| {
            let mut obj = obj.clone();
            obj.set_size(cw, ch);
            if let Some(f) = obj.float_mut() {
                // Each member keeps its own alt text.
                let alt = std::mem::take(&mut f.alt);
                *f = Float { alt, ..Float::default() };
                f.set_spin(spin);
            }
            GroupChild { x: x - x0, y: y - y0, obj }
        })
        .collect();
    // The group takes the first member's placement; its members keep their own alt text.
    let mut float = found
        .first()
        .and_then(|(o, _)| o.frame())
        .map(|(_, _, f)| Float { alt: Default::default(), rel_w: None, rel_h: None, ..f.clone() })
        .unwrap_or_default();
    float.set_spin(Spin::default());
    let grouped = InlineObject::Group { w, h, float, ch_w: w, ch_h: h, children, canvas: None };
    // Take the members out, last first so the earlier positions hold, and put the group where
    // the first one was.
    let len = doc4me_doc::para::OBJ.len_utf8();
    for pos in picks.iter().rev() {
        s.doc.delete_range(pos, &Pos { off: pos.off + len, ..pos.clone() })?;
    }
    let first = picks.first().cloned().ok_or_else(|| CmdError::Failed("nothing to group".into()))?;
    let at = s.doc.clamp(&first);
    s.doc.insert_object(&at, grouped, &doc4me_doc::CharProps::default())?;
    s.touch();
    let pos = move_object(s, at, Some(page as u64), x0, y0, (w, h))?;
    s.also_selected.clear();
    s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + len, ..pos.clone() } };
    let o = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned();
    Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null), "pos": super::pos_json(&pos)}))
}

/// Split the selected group back into its pictures and shapes (Layout › Arrange › Ungroup), in
/// the places and sizes the group shows them, anchored where the group was. They stay
/// selected, so Group puts them back together.
fn ungroup(s: &mut Session, _: &Value) -> CmdResult {
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("select a group first".into()))?;
    if let Some(why) = has_group(s) {
        return Err(CmdError::Disabled(why.into()));
    }
    let InlineObject::Group { w, h, float, .. } = &obj else { return Err(CmdError::Disabled("select a group first".into())) };
    // Its offsets, explicit: the members are placed from the same anchor.
    // In line with text it is drawn at its own size, whatever share it holds.
    let was_inline = float.wrap == Wrap::Inline;
    let pos = if was_inline {
        if pos.path.depth() > 0 || !movable_story(s, pos.story) {
            return Err(CmdError::Disabled("only groups in the body text, headers and footers can be ungrouped in line with text".into()));
        }
        let hit = s.layout().object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        move_object(s, pos, Some(hit.page as u64), hit.rect.x, hit.rect.y, (*w, *h))?
    } else {
        unalign(s)?;
        pos
    };
    let obj = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| CmdError::Failed("object vanished".into()))?;
    // A group sized as a share of the page shows its members at the size it is drawn at: they
    // take their places and sizes there, not the share (each would be all of it).
    let (w, h) = if was_inline { obj_size(&obj) } else { shown_size(s, &pos, &obj) };
    let Some((_, _, float)) = obj.frame() else { return Err(CmdError::Failed("object vanished".into())) };
    let shares = if was_inline { (None, None) } else { (float.rel_w, float.rel_h) };
    let float = Float { rel_w: None, rel_h: None, ..float.clone() };
    // A member drawn past the 4000 pt an object's own size stops at keeps the size it showed, as
    // a share of what the group's is a share of; a smaller one takes its size outright.
    let whole = share_wholes(s, &pos, shares, (w, h))?;
    let part = |share: Option<doc4me_doc::para::RelSize>, member: f32, whole: f32| {
        let r = share.filter(|_| member > MAX_OFFSET && whole > 0.0)?;
        let pct = 100_000.0 * f64::from(member) / f64::from(whole);
        Some(doc4me_doc::para::RelSize { pct: pct.round().clamp(1.0, f64::from(u32::MAX)) as u32, ..r })
    };
    // Each member where the group shows it: the group's turn moves its centre about the group's
    // centre and adds to its own turn.
    let members: Vec<InlineObject> = shown_members(&obj, [0.0, 0.0, w, h])
        .into_iter()
        .map(|([x, y, cw, ch], spin, c)| {
            let mut c = c.clone();
            let (mw, mh) = (cw.max(min_size(&c)), ch.max(min_size(&c)));
            c.set_size(mw, mh);
            // Grown to its smallest size about its centre, so it stays centred where it was.
            let (x, y) = (x - (mw - cw) / 2.0, y - (mh - ch) / 2.0);
            if let Some(f) = c.float_mut() {
                // Each member keeps its own alt text; the group's placement is shared out.
                let alt = std::mem::take(&mut f.alt);
                *f = Float { x: (float.x + x).clamp(-MAX_OFFSET, MAX_OFFSET), y: (float.y + y).clamp(-MAX_OFFSET, MAX_OFFSET), alt, ..float.clone() };
                f.set_spin(spin);
                (f.rel_w, f.rel_h) = (part(shares.0, mw, whole.0), part(shares.1, mh, whole.1));
            }
            c
        })
        .collect();
    if members.is_empty() {
        return Err(CmdError::Failed("the group is empty".into()));
    }
    let len = doc4me_doc::para::OBJ.len_utf8();
    s.doc.delete_range(&pos, &Pos { off: pos.off + len, ..pos.clone() })?;
    let mut at = s.doc.clamp(&pos);
    let mut placed = Vec::new();
    for m in members {
        placed.push(at.clone());
        at = s.doc.insert_object(&at, m, &doc4me_doc::CharProps::default())?;
    }
    let first = placed.first().cloned().unwrap_or(pos);
    s.sel = Selection { anchor: first.clone(), focus: Pos { off: first.off + len, ..first } };
    s.also_selected = placed.into_iter().skip(1).collect();
    sel_result(s)
}

/// The lengths (across, down) the shares of the object at `pos`, drawn `shown`, are shares of on
/// its page in this view; 0 without a share. A share is drawn at most [`MAX_SHARE_LEN`] long: past
/// that the length is read from the object laid out at the whole of it.
fn share_wholes(
    s: &mut Session,
    pos: &Pos,
    shares: (Option<doc4me_doc::para::RelSize>, Option<doc4me_doc::para::RelSize>),
    shown: (f32, f32),
) -> Result<(f32, f32), CmdError> {
    use doc4me_doc::para::{MAX_SHARE_LEN, RelSize};
    // Only lengths past an object's own limit are kept as shares.
    if shown.0.max(shown.1) <= MAX_OFFSET || shares == (None, None) {
        return Ok((0.0, 0.0));
    }
    let of = |r: Option<RelSize>, len: f32| r.filter(|r| r.pct > 0).map_or(0.0, |r| len / (r.pct as f32 / 100_000.0));
    if shown.0.max(shown.1) < MAX_SHARE_LEN {
        return Ok((of(shares.0, shown.0), of(shares.1, shown.1)));
    }
    let whole = |r: Option<RelSize>| r.map(|r| RelSize { pct: 100_000, ..r });
    let full = (whole(shares.0), whole(shares.1));
    edit_float(s, pos, |f| (f.rel_w, f.rel_h) = full)?;
    s.touch();
    let rect = s.layout().object(pos, s.page_hint).map(|h| h.rect);
    edit_float(s, pos, |f| (f.rel_w, f.rel_h) = shares)?;
    s.touch();
    Ok(rect.map_or((0.0, 0.0), |r| (of(full.0, r.w), of(full.1, r.h))))
}

/// A group's members as it shows them in its frame `[x, y, w, h]`: each member's unturned frame
/// and the turn it is drawn with (its own inside the group's). The group's turn, about its
/// centre, moves each member's centre. Empty for anything but a group.
fn shown_members(group: &InlineObject, [x, y, w, h]: [f32; 4]) -> Vec<([f32; 4], Spin, &InlineObject)> {
    let outer = group.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
    let [x, y, w, h] = [x, y, w, h].map(doc4me_geom::finite);
    let (gx, gy) = (x + w / 2.0, y + h / 2.0);
    group
        .group_rects(x, y, w, h)
        .into_iter()
        .map(|([mx, my, mw, mh], c)| {
            let own = c.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
            let (cx, cy) = outer.apply(gx, gy, mx + mw / 2.0, my + mh / 2.0);
            ([cx - mw / 2.0, cy - mh / 2.0, mw, mh], own.within(outer), c)
        })
        .collect()
}

pub(crate) fn all_objects(s: &Session) -> Vec<(Pos, InlineObject)> {
    let mut v = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        for off in p.object_offsets() {
            if let Some(o) = p.object_at(off).filter(|o| o.is_drawing()) {
                v.push((Pos { story: StoryRef::Body, path: path.clone(), off }, o.clone()));
            }
        }
    }
    v
}

/// The drawings of the body text, in the order the select commands number them.
pub fn document_objects(s: &Session) -> Vec<(Pos, InlineObject)> {
    all_objects(s)
}

/// `select.floatingShapes`.
fn floating_shapes(s: &mut Session, v: &Value) -> CmdResult {
    let list: Vec<Pos> =
        all_objects(s).into_iter().filter(|(_, o)| o.frame().is_some_and(|(_, _, f)| f.wrap != Wrap::Inline)).map(|(p, _)| p).collect();
    let n = list.len();
    if n == 0 {
        s.shape_nav = false;
        return Err(CmdError::Failed("there are no floating shapes".into()));
    }
    let at = s.sel.ordered().0;
    let i = match list.iter().position(|p| *p == at) {
        Some(i) if p::bool(v, "next") == Some(true) => {
            if p::bool(v, "back") == Some(true) {
                (i + n - 1) % n
            } else {
                (i + 1) % n
            }
        }
        Some(i) => i,
        None => list.iter().position(|p| *p >= at).unwrap_or(0),
    };
    let pos = list[i.min(n - 1)].clone();
    let end = Pos { off: pos.off + doc4me_doc::para::OBJ.len_utf8(), ..pos.clone() };
    s.sel = Selection { anchor: pos, focus: end };
    s.shape_nav = true;
    Ok(json!({"index": i, "count": n}))
}

fn objects_list(s: &mut Session, _: &Value) -> CmdResult {
    Ok(Value::Array(
        all_objects(s)
            .into_iter()
            .enumerate()
            .map(|(i, (pos, o))| {
                let (kind, name) = match &o {
                    InlineObject::Image { alt, .. } => ("picture", if alt.is_empty() { format!("Picture {}", i + 1) } else { alt.clone() }),
                    InlineObject::Shape { kind, .. } => ("shape", format!("{kind:?} {}", i + 1)),
                    InlineObject::Graphic { graphic, .. } => ("graphic", format!("{:?} {}", graphic.kind, i + 1)),
                    InlineObject::Group { .. } => ("group", format!("Group {}", i + 1)),
                    _ => ("object", format!("Object {}", i + 1)),
                };
                json!({"index": i, "kind": kind, "name": name, "pos": super::pos_json(&pos), "size": obj_size(&o), "hidden": o.is_hidden()})
            })
            .collect(),
    ))
}

/// A page-to-paragraph conversion can make a float move from the unpushed paragraph top to
/// the pushed first line. Once layout has resolved that choice, offset from the origin it used.
/// Leave other layout effects, such as wrapping settlement or a change of page, to the caller.
pub(crate) fn shifted_float_offset(s: &mut Session, at: &Pos, page: usize, y: f32, old_origin: f32) -> Option<f32> {
    let offset = y - old_origin;
    if offset >= 0.0
        || at.story != StoryRef::Body
        || at.path.depth() != 0
        || (!s.view.read_mode && !matches!(s.view.mode, doc4me_layout::ViewMode::Print | doc4me_layout::ViewMode::Read))
    {
        return None;
    }
    s.touch();
    let hit = s.layout().object(at, page)?;
    (hit.page == page && hit.origin.y > old_origin + 0.01 && (hit.rect.y - hit.origin.y - offset).abs() < 0.01).then_some(y - hit.origin.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arranging_moves_one_layer_without_changing_wrapping_and_undo_restores_it() {
        use doc4me_doc::para::{Anchor, ShapeKind};
        for wrap in [Wrap::Square, Wrap::BehindText, Wrap::InFrontOfText] {
            let mut doc = doc4me_doc::Document::from_text("one\ntwo\nthree\nother page");
            doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(3)).unwrap().props.page_break_before = Some(true);
            for (block, z_order) in [u32::MAX, u32::MAX, 0, 42].into_iter().enumerate() {
                let object = InlineObject::Shape {
                    kind: ShapeKind::Rectangle,
                    w: 30.0,
                    h: 20.0,
                    fill: Some(Rgb::WHITE),
                    stroke: None,
                    stroke_width: 0.0,
                    float: Float { wrap, z_order, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 300.0, y: 400.0, ..Default::default() },
                    story: None,
                    freeform: None,
                    effects: Default::default(),
                    extra: Default::default(),
                };
                doc.insert_object(&Pos::body(block, 0), object, &Default::default()).unwrap();
            }
            let mut s = Session::new(doc);
            let pos = Pos::body(0, 0);
            s.sel = Selection { anchor: pos.clone(), focus: Pos::body(0, 3) };
            let before = s.doc.clone();
            let area = s.layout().object(&pos, 0).unwrap().rect;
            s.run("arrange.bringForward", &json!({})).unwrap();
            assert_eq!(s.layout().object_at(0, 310.0, 410.0, 0.0).unwrap().pos(), pos);
            assert_eq!(s.layout().object(&pos, 0).unwrap().rect, area);
            for block in 0..4 {
                let original = before.para_at(&Pos::body(block, 0)).unwrap().object_at(0).unwrap();
                let mut changed = s.doc.para_at(&Pos::body(block, 0)).unwrap().object_at(0).unwrap().clone();
                if block != 3 {
                    changed.float_mut().unwrap().z_order = original.frame().unwrap().2.z_order;
                }
                assert_eq!(&changed, original, "only the current page's order changes");
            }
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(s.doc.para_at(&pos).unwrap().object_at(0), before.para_at(&pos).unwrap().object_at(0));
            s.run("edit.redo", &json!({})).unwrap();
            assert_eq!(s.layout().object_at(0, 310.0, 410.0, 0.0).unwrap().pos(), pos);
            s.run("arrange.sendBackward", &json!({})).unwrap();
            assert_eq!(s.layout().object_at(0, 310.0, 410.0, 0.0).unwrap().pos(), Pos::body(1, 0));
            let bytes = doc4me_docx::write(&s.doc).unwrap();
            let mut reopened = Session::new(doc4me_docx::read(&bytes).unwrap());
            assert_eq!(reopened.layout().object_at(0, 310.0, 410.0, 0.0).unwrap().pos(), Pos::body(1, 0));
            s.run("arrange.bringToFront", &json!({})).unwrap();
            assert_eq!(s.layout().object_at(0, 310.0, 410.0, 0.0).unwrap().pos(), pos);
            s.run("arrange.sendToBack", &json!({})).unwrap();
            assert_eq!(s.layout().object_at(0, 310.0, 410.0, 0.0).unwrap().pos(), Pos::body(1, 0));
            s.run("arrange.bringInFrontOfText", &json!({})).unwrap();
            assert_eq!(selected(&s).unwrap().1.frame().unwrap().2.wrap, Wrap::InFrontOfText);
            s.run("arrange.sendBehindText", &json!({})).unwrap();
            assert_eq!(selected(&s).unwrap().1.frame().unwrap().2.wrap, Wrap::BehindText);
        }
    }

    #[test]
    fn arranging_in_a_header_keeps_the_body_and_text_layers_separate() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.editHeader", &json!({})).unwrap();
        let story = s.sel.focus.story;
        let mut positions = Vec::new();
        for wrap in ["behindText", "inFrontOfText", "inFrontOfText"] {
            s.run("insert.shape", &json!({"kind":"rectangle"})).unwrap();
            s.run("arrange.wrap", &json!({"wrap":wrap})).unwrap();
            positions.push(selected(&s).unwrap().0);
            s.run("select.collapse", &json!({"end":true})).unwrap();
        }
        let at = positions[1].clone();
        s.sel = Selection { anchor: at.clone(), focus: Pos { off: at.off + 3, ..at } };
        s.run("arrange.bringForward", &json!({})).unwrap();
        let order: Vec<_> = positions.iter().map(|pos| s.doc.para_at(pos).unwrap().object_at(pos.off).unwrap().frame().unwrap().2.z_order).collect();
        assert_eq!(order, [0, 1, 0]);
        assert_eq!(selected(&s).unwrap().0.story, story);
        assert_eq!(s.doc.para_at(&positions[0]).unwrap().object_at(positions[0].off).unwrap().frame().unwrap().2.wrap, Wrap::BehindText);
        edit_float(&mut s, &positions[1], |f| f.z_order = u32::MAX).unwrap();
        s.run("arrange.bringForward", &json!({})).unwrap();
        assert_eq!(selected(&s).unwrap().1.frame().unwrap().2.z_order, u32::MAX, "already topmost: preserve the stored order");
    }

    #[test]
    fn arranging_body_drawings_does_not_renumber_a_table_cells_layer() {
        use doc4me_doc::{Block, Paragraph, Path, Table, para_block};
        let mut s = Session::new(doc4me_doc::Document::from_text("one\ntwo"));
        for block in 0..2 {
            s.sel = Selection::caret(Pos::body(block, 0));
            s.run("insert.shape", &json!({"kind":"rectangle"})).unwrap();
            s.run("arrange.wrap", &json!({"wrap":"inFrontOfText"})).unwrap();
        }
        let mut object = selected(&s).unwrap().1;
        object.float_mut().unwrap().z_order = u32::MAX;
        let mut paragraph = Paragraph::with_text("cell", Default::default());
        paragraph.insert_object(0, object, &Default::default()).unwrap();
        let mut table = Table::new(1, 1, 200.0);
        table.rows[0].cells[0].blocks = vec![para_block(paragraph)];
        s.doc.insert_block(StoryRef::Body, &Path::top(2), Block::Table(table)).unwrap();
        s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 3) };
        s.run("arrange.bringForward", &json!({})).unwrap();
        assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().object_at(0).unwrap().frame().unwrap().2.z_order, 1);
        assert_eq!(s.doc.para_at(&Pos::body(1, 0)).unwrap().object_at(0).unwrap().frame().unwrap().2.z_order, 0);
        let cell = s.doc.para(StoryRef::Body, &Path(vec![2, 0, 0, 0])).unwrap();
        assert_eq!(cell.object_at(0).unwrap().frame().unwrap().2.z_order, u32::MAX);
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            if x > 2 && x < w - 3 && y > 2 && y < h - 3 { image::Rgba([200, 30, 30, 255]) } else { image::Rgba([255, 255, 255, 255]) }
        });
        let mut b = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
        b
    }
    /// The laid-out area of the only picture or shape (not a text box).
    fn object_area(s: &mut Session) -> doc4me_layout::hit::ObjectHit {
        s.layout().find_object(0, |o| o.text_box.is_none()).unwrap()
    }

    /// What a click and a handle or body drag do in the editor (#142, #82): hit-test the object,
    /// select it, then resize and move it with `arrange.bounds`.
    fn click_resize_and_drag(insert: &str, params: Value) {
        use doc4me_doc::para::Wrap;
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("text.insert", &json!({"text": "Some text "})).unwrap();
        s.run(insert, &params).unwrap();
        assert!(selected(&s).is_some(), "{insert}: a new object is selected");
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("text.insert", &json!({"text": " more text"})).unwrap();
        assert!(selected(&s).is_none(), "{insert}: typing moved off the object");
        // Click: the hit test finds it, and selecting its character selects the object.
        let o = object_area(&mut s);
        let (cx, cy) = (o.rect.x + o.rect.w / 2.0, o.rect.y + o.rect.h / 2.0);
        let hit = s.layout().object_at(o.page, cx, cy, 4.0).unwrap_or_else(|| panic!("{insert}: click misses it"));
        assert_eq!(hit.pos(), o.pos());
        let end = Pos { off: o.off + doc4me_doc::para::OBJ.len_utf8(), ..o.pos() };
        s.run("select.range", &json!({"anchor": o.pos(), "focus": end})).unwrap();
        assert!(selected(&s).is_some(), "{insert}: not selected");
        // Resize by a handle: stays inline.
        s.run("arrange.bounds", &json!({"width": 160, "height": 90})).unwrap();
        let o = object_area(&mut s);
        assert_eq!((o.rect.w, o.rect.h, o.wrap), (160.0, 90.0, Wrap::Inline), "{insert}");
        // Drag the body: it floats with Square wrap where it was dropped, still selected.
        let r = s.run("arrange.bounds", &json!({"page": 0, "x": 250, "y": 300})).unwrap();
        assert_eq!(r["object"]["float"]["wrap"], "square", "{insert}");
        let o = object_area(&mut s);
        assert_eq!((o.page, o.rect.x, o.rect.y, o.rect.w, o.rect.h), (0, 250.0, 300.0, 160.0, 90.0), "{insert}");
        assert!(selected(&s).is_some());
        // Arrow keys nudge it once it floats.
        s.run("arrange.nudge", &json!({"dx": 6, "dy": -2})).unwrap();
        let n = object_area(&mut s).rect;
        assert!((n.x - 256.0).abs() < 0.01 && (n.y - 298.0).abs() < 0.01, "{insert}: {n:?}");
        // The text around it is untouched, and each change is one undo step.
        assert_eq!(s.doc.plain_text(StoryRef::Body).replace(doc4me_doc::para::OBJ, ""), "Some text  more text");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!((object_area(&mut s).rect.x, object_area(&mut s).rect.y), (250.0, 300.0), "{insert}");
    }

    #[test]
    fn shapes_can_be_clicked_resized_and_dragged() {
        for kind in ["rectangle", "ellipse", "star", "arrow"] {
            click_resize_and_drag("insert.shape", json!({"kind": kind}));
        }
    }

    #[test]
    fn pictures_can_be_clicked_resized_and_dragged() {
        let data = super::super::insert::base64_encode(&png(20, 10));
        click_resize_and_drag("insert.picture", json!({"data": data, "width": 100}));
    }

    #[test]
    fn picture_pipeline() {
        let mut s = Session::new(doc4me_doc::Document::new());
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data})).unwrap();
        assert!(selected(&s).is_some());
        s.run("picture.size", &json!({"width": 100})).unwrap();
        let (_, o) = selected(&s).unwrap();
        assert_eq!(obj_size(&o), (100.0, 50.0));
        let before = s.doc.media.len();
        s.run("picture.color", &json!({"mode": "grayscale"})).unwrap();
        s.run("picture.removeBackground", &json!({})).unwrap();
        assert!(s.doc.media.len() > before);
        s.run("arrange.rotate", &json!({"direction": "right"})).unwrap();
        // The frame keeps its size; it turns.
        assert_eq!(obj_size(&selected(&s).unwrap().1), (100.0, 50.0));
        s.run("picture.reset", &json!({})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
        // Text on one side only (#354), one undo step; an unknown side is refused.
        let side = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.wrap_text;
        s.run("arrange.wrapText", &json!({"side": "largest"})).unwrap();
        assert_eq!(side(&s), WrapText::Largest);
        assert!(s.run("arrange.wrapText", &json!({"side": "middle"})).is_err());
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(side(&s), WrapText::BothSides);
        s.run("arrange.position", &json!({"preset": "topRight"})).unwrap();
        let l = s.run("arrange.selectionPane", &json!({})).unwrap();
        assert_eq!(l.as_array().unwrap().len(), 1);
        let _ = s.layout();
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("text.insert", &json!({"text": "x"})).unwrap();
        assert!(s.run("picture.crop", &json!({"left": 0.1})).is_err());
    }

    /// #513: Wrap Text › Fix Position on Page / Move with Text re-anchor a floating picture
    /// vertically without moving it; one undo step each; an inline picture can't.
    #[test]
    fn move_with_text_and_fix_position_keep_the_picture_in_place() {
        use doc4me_doc::para::Anchor;
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("text.insert", &json!({"text": "First paragraph\nSecond"})).unwrap();
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data, "width": 100})).unwrap();
        assert!(s.run("arrange.moveWithText", &json!({"value": false})).is_err(), "inline: no anchoring");
        s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
        let v_rel = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.v_rel;
        let with_text = |s: &Session| moves_with_text(selected(s).unwrap().1.frame().unwrap().2);
        let rect = |s: &mut Session| {
            let pos = selected(s).unwrap().0;
            s.layout().object(&pos, 0).unwrap().rect
        };
        let before = rect(&mut s);
        s.run("arrange.moveWithText", &json!({"value": false})).unwrap();
        assert_eq!(v_rel(&s), Anchor::Page);
        assert!(!with_text(&s));
        assert!((rect(&mut s).y - before.y).abs() < 0.01, "it stays put");
        s.run("arrange.moveWithText", &json!({"value": true})).unwrap();
        assert!(with_text(&s));
        assert!((rect(&mut s).y - before.y).abs() < 0.01, "it stays put");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(v_rel(&s), Anchor::Page);
    }

    #[test]
    fn rotating_moves_the_effect_extent_by_the_turned_bounds() {
        // Word's effect extent holds a rotated object's overhang; Doc4Me's rotation commands keep
        // it so, and turning back leaves the room it had before.
        let mut s = Session::new(doc4me_doc::Document::new());
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data, "width": 200})).unwrap();
        let effect = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.effect;
        assert_eq!(effect(&s), [0.0; 4]);
        s.run("arrange.rotation", &json!({"degrees": 90})).unwrap();
        // 200 × 100 turned 90°: 50 narrower on each side, 50 taller above and below.
        let e = effect(&s);
        assert!((e[0] + 50.0).abs() < 0.01 && (e[1] - 50.0).abs() < 0.01 && (e[2] + 50.0).abs() < 0.01 && (e[3] - 50.0).abs() < 0.01, "{e:?}");
        s.run("arrange.rotation", &json!({"degrees": 0})).unwrap();
        assert!(effect(&s).iter().all(|v| v.abs() < 0.01), "{:?}", effect(&s));
    }

    /// #332: Rotate and Flip turn the frame (an angle and mirroring), never the pixels; an exact
    /// angle is normalised; each is one undo step; the rotated frame takes its rotated room.
    /// A picture another program turned with no room for the turn: turning it on gives its line the
    /// room of its new turned bounds, not the change from bounds it never had.
    #[test]
    fn turning_a_picture_that_kept_no_room_gives_it_its_turned_bounds() {
        let mut s = Session::new(doc4me_doc::Document::from_text(""));
        s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": "inline"})).unwrap();
        with_float(&mut s, |f| f.rot = 90.0).unwrap();
        with_float(&mut s, |f| f.effect = [0.0; 4]).unwrap();
        let float = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.clone();
        assert!(float(&s).is_bare_turn(), "{:?}", float(&s));
        s.run("arrange.rotation", &json!({"degrees": 45})).unwrap();
        let (w, h, f) = selected(&s).unwrap().1.frame().map(|(w, h, f)| (w, h, f.clone())).unwrap();
        let (x, y) = f.spin_pad(w, h);
        assert!(f.effect.iter().zip([x, y, x, y]).all(|(a, b)| (a - b).abs() < 0.01), "{f:?} against {x}, {y}");
    }

    #[test]
    fn rotate_and_flip_turn_the_frame_not_the_pixels() {
        let mut s = Session::new(doc4me_doc::Document::new());
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data, "width": 200})).unwrap();
        let (pos, before) = selected(&s).unwrap();
        let InlineObject::Image { media, .. } = &before else { panic!("a picture") };
        let (media, media_count) = (media.clone(), s.doc.media.len());
        let spin = |s: &Session| selected(s).unwrap().1.frame().unwrap().2.spin();
        s.run("arrange.rotate", &json!({"direction": "right"})).unwrap();
        assert_eq!(spin(&s).deg, 90.0);
        let (_, o) = selected(&s).unwrap();
        assert!(matches!(&o, InlineObject::Image { media: m, w: 200.0, h: 100.0, .. } if *m == media), "{o:?}");
        assert_eq!(s.doc.media.len(), media_count, "no new bitmap");
        // Inline, the line makes room for the turned picture: 100 wide, 200 tall.
        let r = s.layout().object(&pos, 0).unwrap();
        let b = r.bounds();
        assert!((b.w - 100.0).abs() < 0.5 && (b.h - 200.0).abs() < 0.5, "{b:?}");
        s.run("arrange.rotate", &json!({"direction": "left"})).unwrap();
        s.run("arrange.rotate", &json!({"direction": "left"})).unwrap();
        assert_eq!(spin(&s).deg, 270.0);
        // A flip mirrors the page view: the angle reverses.
        s.run("arrange.rotate", &json!({"direction": "flipHorizontal"})).unwrap();
        assert_eq!(spin(&s), doc4me_geom::Spin::new(90.0, true, false));
        s.run("arrange.rotation", &json!({"degrees": -30.0})).unwrap();
        assert_eq!(spin(&s), doc4me_geom::Spin::new(330.0, true, false));
        assert!(s.run("arrange.rotation", &json!({"degrees": "NaN"})).is_err());
        assert!(s.run("arrange.rotate", &json!({"direction": "sideways"})).is_err());
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(spin(&s), doc4me_geom::Spin::new(90.0, true, false));
        // Shapes and text boxes turn too.
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("insert.shape", &json!({"kind": "textBox"})).unwrap();
        s.run("arrange.rotation", &json!({"degrees": 45})).unwrap();
        assert_eq!(spin(&s).deg, 45.0);
    }

    /// The page rectangle of the object at `pos`.
    fn rect_of(s: &mut Session, pos: &Pos) -> [f32; 4] {
        let r = s.layout().object(pos, 0).unwrap().rect;
        [r.x, r.y, r.w, r.h]
    }

    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5)
    }

    /// Two floating shapes, Shift+clicked together and grouped: one object that moves as one with
    /// its members in place; ungrouping puts them back where the group showed them, still
    /// selected, so Group regroups them.
    #[test]
    fn group_moves_as_one_and_ungroups() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("document.setText", &json!({"text": "one\ntwo\nthree\nfour"})).unwrap();
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        s.run("insert.shape", &json!({"kind": "rectangle", "width": 100, "height": 50})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150})).unwrap();
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200})).unwrap();
        // One shape selected: nothing to group yet.
        assert!(s.run("arrange.group", &json!({})).is_err());
        let r = s.run("select.addObject", &json!({"index": 0})).unwrap();
        assert_eq!(r["selected"].as_array().unwrap().len(), 2);
        let g = s.run("arrange.group", &json!({})).unwrap();
        let pos: Pos = serde_json::from_value(g["pos"].clone()).unwrap();
        let list = s.run("arrange.selectionPane", &json!({})).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
        assert_eq!(list[0]["kind"], "group");
        assert!(s.also_selected.is_empty());
        assert!(near(rect_of(&mut s, &pos), [100.0, 150.0, 260.0, 90.0]), "{:?}", rect_of(&mut s, &pos));

        // Moving the group moves its members with it.
        s.run("arrange.nudge", &json!({"dx": 20, "dy": 10})).unwrap();
        let (pos, obj) = selected(&s).unwrap();
        let [x, y, w, h] = rect_of(&mut s, &pos);
        let members: Vec<[f32; 4]> = obj.group_rects(x, y, w, h).into_iter().map(|(r, _)| r).collect();
        assert!(near(members[0], [120.0, 160.0, 100.0, 50.0]) && near(members[1], [320.0, 210.0, 60.0, 40.0]), "{members:?}");
        // Drawn there too: the page shows both shapes inside the group's frame.
        let shapes = s.layout().pages[0].items.iter().filter(|i| matches!(i, doc4me_layout::Placed::Shape { .. })).count();
        assert_eq!(shapes, 2);

        // Ungroup: two shapes again, where the group showed them, both still selected.
        s.run("arrange.ungroup", &json!({})).unwrap();
        let list = all_objects(&s);
        assert_eq!(list.len(), 2);
        let rects: Vec<[f32; 4]> = list.iter().map(|(p, _)| rect_of(&mut s, p)).collect();
        assert!(rects.iter().any(|r| near(*r, [120.0, 160.0, 100.0, 50.0])), "{rects:?}");
        assert!(rects.iter().any(|r| near(*r, [320.0, 210.0, 60.0, 40.0])), "{rects:?}");
        assert_eq!(picked_objects(&s).len(), 2);
        s.run("arrange.group", &json!({})).unwrap();
        assert_eq!(all_objects(&s).len(), 1);
        // Undo goes back step by step.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(all_objects(&s).len(), 2);
    }

    /// Select the objects at `at` in the list of all objects (the first as the selection, the rest added).
    fn pick_objects(s: &mut Session, at: &[usize]) {
        let list = all_objects(s);
        let first = &list[at[0]].0;
        s.sel = Selection { anchor: first.clone(), focus: Pos { off: first.off + doc4me_doc::para::OBJ.len_utf8(), ..first.clone() } };
        s.also_selected = at[1..].iter().map(|i| list[*i].0.clone()).collect();
    }

    #[test]
    fn group_refuses_more_than_the_child_cap() {
        let cap = doc4me_doc::para::MAX_GROUP_CHILDREN;
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("document.setText", &json!({"text": "one"})).unwrap();
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        for _ in 0..=cap {
            s.run("insert.shape", &json!({"kind": "rectangle", "width": 10, "height": 10})).unwrap();
            s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 100})).unwrap();
            s.run("select.collapse", &json!({"end": true})).unwrap();
        }
        let n = all_objects(&s).len();
        assert_eq!(n, cap + 1);

        // Flat: every shape picked.
        pick_objects(&mut s, &(0..n).collect::<Vec<_>>());
        assert_eq!(picked_objects(&s).len(), n);
        let before = s.doc.clone();
        assert!(s.run("arrange.group", &json!({})).is_err());
        assert_eq!(s.doc, before);

        // Nested: a group of cap - 1 and a group of 2; grouping those two would hold cap + 1 members.
        pick_objects(&mut s, &(0..cap - 1).collect::<Vec<_>>());
        s.run("arrange.group", &json!({})).unwrap();
        let rest = all_objects(&s).len();
        assert_eq!(rest, 3);
        pick_objects(&mut s, &[1, 2]);
        s.run("arrange.group", &json!({})).unwrap();
        assert_eq!(all_objects(&s).len(), 2);
        pick_objects(&mut s, &[0, 1]);
        assert_eq!(picked_objects(&s).len(), 2);
        let before = s.doc.clone();
        assert!(s.run("arrange.group", &json!({})).is_err());
        assert_eq!(s.doc, before);
    }

    /// Page 1 as exported (`file.exportPng` at scale 1), its pixels.
    fn page_pixels(s: &Session) -> Vec<u8> {
        let l = s.export_layout();
        doc4me_render::render_page(&s.doc, &l.pages[0], 1.0, &Default::default()).pixels
    }

    /// How many pixels of two renders clearly differ (not just in antialiasing).
    fn pixels_differing(a: &[u8], b: &[u8]) -> usize {
        assert_eq!(a.len(), b.len());
        a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 96)).count()
    }

    /// A rectangle at (100, 100) and an arrow at (250, 100), both 80 × 40, on a blank page; the
    /// arrow turned `arrow_deg`.
    fn rectangle_and_arrow(arrow_deg: f32) -> Session {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.shape", &json!({"kind": "rectangle", "width": 80, "height": 40})).unwrap();
        s.run("arrange.bounds", &json!({"x": 100, "y": 100})).unwrap();
        s.run("select.collapse", &json!({"end": true})).unwrap();
        s.run("insert.shape", &json!({"kind": "arrow", "width": 80, "height": 40})).unwrap();
        s.run("arrange.bounds", &json!({"x": 250, "y": 100})).unwrap();
        s.run("arrange.rotation", &json!({"degrees": arrow_deg})).unwrap();
        s
    }

    fn select_both(s: &mut Session) {
        s.run("select.objects", &json!({"index": 0})).unwrap();
        s.run("select.addObject", &json!({"index": 1})).unwrap();
    }

    /// #441: grouping keeps a turned member's orientation, through save and reopen too.
    #[test]
    fn group_keeps_a_rotated_members_orientation() {
        for deg in [90.0, 0.0] {
            let mut s = rectangle_and_arrow(deg);
            let before = page_pixels(&s);
            select_both(&mut s);
            s.run("arrange.group", &json!({})).unwrap();
            let (_, g) = selected(&s).unwrap();
            let InlineObject::Group { children, float, .. } = &g else { panic!("a group: {g:?}") };
            assert_eq!(children.len(), 2, "both members stay shapes");
            assert!(children.iter().all(|c| matches!(c.obj, InlineObject::Shape { .. })));
            let rots: Vec<f32> = children.iter().filter_map(|c| c.obj.frame().map(|(_, _, f)| f.rot)).collect();
            assert_eq!(rots, vec![0.0, deg], "the rectangle unturned, the arrow keeps its turn");
            assert_eq!(float.rot, 0.0, "the group itself is unturned");
            assert!(pixels_differing(&before, &page_pixels(&s)) < 20, "{deg}°: grouping changes nothing on the page");
            // Saved and reopened, it looks the same.
            let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
            let reopened = Session::new(back);
            assert!(pixels_differing(&before, &page_pixels(&reopened)) < 20, "{deg}°: reopened");
            // Undo gives back the two objects.
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(all_objects(&s).len(), 2);
            assert!(pixels_differing(&before, &page_pixels(&s)) < 20);
        }
    }

    /// #442: Size resizes a selected group, its members scaled with it, as Move or Resize does.
    #[test]
    fn size_resizes_a_group() {
        let grouped = || {
            let mut s = Session::new(doc4me_doc::Document::new());
            s.run("insert.shape", &json!({"kind": "rectangle", "width": 80, "height": 40})).unwrap();
            s.run("arrange.bounds", &json!({"x": 100, "y": 100})).unwrap();
            s.run("select.collapse", &json!({"end": true})).unwrap();
            s.run("insert.shape", &json!({"kind": "rectangle", "width": 80, "height": 40})).unwrap();
            s.run("arrange.bounds", &json!({"x": 250, "y": 100})).unwrap();
            s.run("select.addObject", &json!({"index": 0})).unwrap();
            s.run("arrange.group", &json!({})).unwrap();
            assert_eq!(s.run("arrange.selectionPane", &json!({})).unwrap()[0]["size"], json!([230.0, 40.0]));
            s
        };
        let mut sized = grouped();
        sized.run("picture.size", &json!({"width": 400, "height": 200})).unwrap();
        let list = sized.run("arrange.selectionPane", &json!({})).unwrap();
        assert_eq!((list.as_array().unwrap().len(), &list[0]["kind"], &list[0]["size"]), (1, &json!("group"), &json!([400.0, 200.0])));
        let mut moved = grouped();
        moved.run("arrange.bounds", &json!({"width": 400, "height": 200})).unwrap();
        let (_, a) = selected(&sized).unwrap();
        let (_, b) = selected(&moved).unwrap();
        assert_eq!(a, b, "the same group, members and all, as Move or Resize makes");
        let InlineObject::Group { children, .. } = &a else { panic!() };
        assert_eq!(children.len(), 2);
        let members: Vec<[f32; 4]> = a.group_rects(0.0, 0.0, 400.0, 200.0).into_iter().map(|(r, _)| r).collect();
        assert!(near(members[1], [400.0 * 150.0 / 230.0, 0.0, 400.0 * 80.0 / 230.0, 200.0]), "scaled with the group: {members:?}");
    }

    /// #443: ungrouping a turned group keeps its members where, and as turned as, it showed them.
    #[test]
    fn ungroup_keeps_a_rotated_groups_arrangement() {
        for turn in [true, false] {
            let mut s = rectangle_and_arrow(0.0);
            select_both(&mut s);
            s.run("arrange.group", &json!({})).unwrap();
            if turn {
                s.run("arrange.rotation", &json!({"degrees": 90})).unwrap();
            }
            let before = page_pixels(&s);
            s.run("arrange.ungroup", &json!({})).unwrap();
            let list = all_objects(&s);
            assert_eq!(list.len(), 2, "two separate objects");
            let want = if turn { 90.0 } else { 0.0 };
            assert!(list.iter().all(|(_, o)| o.frame().is_some_and(|(_, _, f)| f.rot == want)));
            assert!(pixels_differing(&before, &page_pixels(&s)) < 20, "turned {turn}: ungrouping changes nothing on the page");
            if turn {
                // The rectangle is above the arrow now, as the turned group showed it.
                let r: Vec<[f32; 4]> = list.iter().map(|(p, _)| rect_of(&mut s, p)).collect();
                assert!((r[0][0] - r[1][0]).abs() < 0.5 && r[0][1] < r[1][1], "{r:?}");
            }
            s.run("edit.undo", &json!({})).unwrap();
            assert!(matches!(all_objects(&s).as_slice(), [(_, InlineObject::Group { .. })]));
            assert_eq!(pixels_differing(&before, &page_pixels(&s)), 0);
        }
    }

    #[test]
    fn picture_alt_and_crop_round_trip() {
        let mut s = Session::new(doc4me_doc::Document::new());
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data})).unwrap();
        s.run("picture.altText", &json!({"text": "A red box"})).unwrap();
        s.run("picture.crop", &json!({"left": 0.1, "top": 0.2, "right": 0.05, "bottom": 0.0})).unwrap();
        let (_, o) = selected(&s).unwrap();
        let InlineObject::Image { alt, crop, .. } = o else { panic!("expected image") };
        assert_eq!(alt, "A red box");
        assert_eq!(crop, [0.1, 0.2, 0.05, 0.0]);
    }

    /// A header picture resizes and drags like a body one: the move stays in the header story
    /// and lands where dropped; the header hit test finds it.
    #[test]
    fn header_pictures_can_be_resized_and_dragged() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.editHeader", &json!({})).unwrap();
        let story = s.sel.focus.story;
        assert!(matches!(story, StoryRef::Part(_)), "editing the header, got {story:?}");
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data, "width": 100})).unwrap();
        let (pos, _) = selected(&s).expect("a new header picture is selected");
        assert_eq!(pos.story, story);
        s.run("arrange.bounds", &json!({"width": 160, "height": 90})).unwrap();
        let r = s.run("arrange.bounds", &json!({"page": 0, "x": 200, "y": 60})).unwrap();
        assert_eq!(r["object"]["float"]["wrap"], "square");
        let o = s.layout().object(&selected(&s).unwrap().0, 0).expect("laid out");
        assert_eq!(o.story, story);
        assert!((o.rect.x - 200.0).abs() < 1.0 && (o.rect.y - 60.0).abs() < 1.0, "{:?}", o.rect);
        let hit = s.layout().object_at_in(o.page, o.rect.x + 5.0, o.rect.y + 5.0, 4.0, story).expect("header hit");
        assert_eq!(hit.pos(), o.pos());
        s.run("arrange.nudge", &json!({"dx": 6, "dy": 4})).unwrap();
        let n = s.layout().object(&selected(&s).unwrap().0, 0).expect("laid out");
        assert!((n.rect.x - 206.0).abs() < 1.0 && (n.rect.y - 64.0).abs() < 1.0, "{:?}", n.rect);
        s.run("edit.undo", &json!({})).unwrap();
        let u = s.layout().object(&selected(&s).unwrap().0, 0).expect("laid out");
        assert!((u.rect.x - 200.0).abs() < 1.0 && (u.rect.y - 60.0).abs() < 1.0, "{:?}", u.rect);
    }

    /// Shape Format › Text (#369): direction and alignment on the box the caret is in, then
    /// Create Link to an empty box and Break Link, each one undo step.
    #[test]
    fn text_direction_alignment_and_links() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.textBox", &json!({"text": "Some text that flows on"})).unwrap();
        let a = text_box_target(&s).unwrap().1;
        s.run("shape.textDirection", &json!({"dir": "vert270"})).unwrap();
        s.run("shape.alignText", &json!({"anchor": "ctr"})).unwrap();
        let body = |s: &Session, id: u32| s.doc.parts.get(&id).unwrap().body;
        assert_eq!((body(&s, a).vert, body(&s, a).anchor), (TextVert::Vert270, VAlign::Center));
        assert!(s.run("shape.textDirection", &json!({"dir": "sideways"})).is_err());
        assert_eq!(body(&s, a).vert, TextVert::Vert270, "a bad value changes nothing");

        // A second, empty box after the first; link the first to it by its pane index.
        s.run("caret.set", &json!({"pos": Pos::body(0, 3)})).unwrap();
        s.run("insert.textBox", &json!({})).unwrap();
        let b = text_box_target(&s).unwrap().1;
        s.run("select.objects", &json!({"index": 0})).unwrap();
        assert_eq!(text_box_target(&s).map(|t| t.1), Some(a));
        s.run("shape.link", &json!({"target": 1})).unwrap();
        assert_eq!(s.doc.text_box_chains(), vec![vec![a, b]]);
        assert!(can_link(&s).is_some(), "linked once: Break Link first");
        // The second box shows the first one's story.
        let l = s.layout();
        assert_eq!(l.pages[0].items.iter().filter(|it| matches!(it, doc4me_layout::Placed::Object { text_box: Some(t), .. } if *t == a)).count(), 2);
        // Linking back to the start, or to a box with text, is refused.
        s.run("select.objects", &json!({"index": 1})).unwrap();
        assert!(s.run("shape.link", &json!({"target": 0})).is_err());
        s.run("select.objects", &json!({"index": 0})).unwrap();
        s.run("shape.breakLink", &json!({})).unwrap();
        assert!(s.doc.text_box_chains().is_empty());
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.text_box_chains(), vec![vec![a, b]]);
        s.run("edit.undo", &json!({})).unwrap();
        assert!(s.doc.text_box_chains().is_empty());
    }

    #[test]
    fn shape_alt_text_and_decorative_are_one_undo_step_each() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.shape", &json!({"kind": "ellipse"})).unwrap();
        s.run("object.altText", &json!({"text": "A green circle", "title": "Logo"})).unwrap();
        let (_, o) = selected(&s).unwrap();
        assert_eq!((o.alt_text(), o.frame().map(|f| f.2.alt.title.as_str()), o.is_decorative()), ("A green circle", Some("Logo"), false));
        s.run("object.altText", &json!({"decorative": true})).unwrap();
        assert!(selected(&s).unwrap().1.is_decorative());
        s.run("edit.undo", &json!({})).unwrap();
        let (_, o) = selected(&s).unwrap();
        assert!(!o.is_decorative() && o.alt_text() == "A green circle");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(selected(&s).unwrap().1.alt_text(), "");
        // Hostile input is capped, and nothing to set is an error.
        s.run("object.altText", &json!({"text": "x".repeat(50_000)})).unwrap();
        assert_eq!(selected(&s).unwrap().1.alt_text().len(), doc4me_doc::para::MAX_ALT_TEXT);
        assert!(s.run("object.altText", &json!({})).is_err());
        // A picture-only alias stays a picture-only alias.
        assert!(s.run("picture.altText", &json!({"text": "no"})).is_err());
    }

    #[test]
    fn table_alt_text_sets_title_and_description() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
        s.run("table.altText", &json!({"title": "Prices", "text": "Prices by year"})).unwrap();
        let t = s.doc.body.iter().find_map(|b| if let doc4me_doc::Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        assert_eq!((t.props.caption.as_deref(), t.props.description.as_deref()), (Some("Prices"), Some("Prices by year")));
        s.run("table.altText", &json!({"text": ""})).unwrap();
        let t = s.doc.body.iter().find_map(|b| if let doc4me_doc::Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        assert_eq!((t.props.caption.as_deref(), t.props.description.as_deref()), (Some("Prices"), None));
    }

    /// The lines of `page` beside `r` vertically (top above its bottom, bottom below its top).
    fn lines_beside(s: &mut Session, page: usize, r: doc4me_geom::Rect) -> Vec<(f32, f32, f32)> {
        let layout = s.layout();
        doc4me_layout::hit::page_lines(&layout.pages[page], StoryRef::Body)
            .iter()
            .filter(|l| l.top < r.bottom() - 0.5 && l.bottom > r.y + 0.5)
            .map(|l| (l.top, l.left, l.right))
            .collect()
    }

    /// #884: a Square-wrapped shape dragged across a two-column page: the text in whichever
    /// column it lands in wraps around it there, and its old place closes up.
    #[test]
    fn dragged_square_shape_wraps_text_in_its_new_column() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("layout.columns", &json!({"count": 2})).unwrap();
        for i in 0..40 {
            if i > 0 {
                s.run("text.newParagraph", &json!({})).unwrap();
            }
            s.run("text.insert", &json!({"text": format!("Paragraph {i} has words enough to run over two or three lines of a narrow column.")}))
                .unwrap();
        }
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
        s.run("arrange.bounds", &json!({"width": 80, "height": 60})).unwrap();
        let cols: Vec<(f32, f32)> = {
            let layout = s.layout();
            let mut v: Vec<(f32, f32)> = doc4me_layout::hit::page_lines(&layout.pages[0], StoryRef::Body).iter().map(|l| (l.left, l.right)).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.dedup_by(|a, b| (a.0 - b.0).abs() < 1.0);
            v
        };
        assert_eq!(cols.len(), 2, "two columns: {cols:?}");
        let mid = |c: (f32, f32)| (c.0 + c.1) / 2.0 - 40.0;
        let wrapped = |s: &mut Session, r: doc4me_geom::Rect| {
            let beside = lines_beside(s, 0, r);
            assert!(!beside.is_empty(), "text beside {r:?}");
            for (top, left, right) in beside {
                assert!(right <= r.x + 0.5 || left >= r.right() - 0.5, "line at {top} ({left}..{right}) runs into {r:?}");
            }
        };
        let full = |s: &mut Session, r: doc4me_geom::Rect, c: (f32, f32)| {
            for (top, left, right) in lines_beside(s, 0, r) {
                if left < c.1 && right > c.0 {
                    assert!((left - c.0).abs() < 0.5 && (right - c.1).abs() < 0.5, "line at {top} ({left}..{right}) still kept clear in {c:?}");
                }
            }
        };
        // Into the second column, then back into the first, then again to the second, lower.
        for (col, y, from) in [(1, 300.0, None), (0, 200.0, Some(1)), (1, 400.0, Some(0))] {
            let old = object_area(&mut s).rect;
            s.run("arrange.bounds", &json!({"page": 0, "x": mid(cols[col]), "y": y})).unwrap();
            let o = object_area(&mut s);
            assert_eq!((o.page, o.rect.x, o.rect.y), (0, mid(cols[col]), y), "dropped where asked");
            wrapped(&mut s, o.rect);
            if let Some(c) = from {
                full(&mut s, old, cols[c]);
            }
        }
    }

    /// Two columns of `n` paragraphs.
    fn two_column_doc(n: usize) -> Session {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("layout.columns", &json!({"count": 2})).unwrap();
        for i in 0..n {
            if i > 0 {
                s.run("text.newParagraph", &json!({})).unwrap();
            }
            let text = format!("Paragraph {i} has words enough to run over several lines of a narrow column, and then some more words. ");
            s.run("text.insert", &json!({"text": text.repeat(3)})).unwrap();
        }
        s
    }

    /// The page's columns (left, right) from its section's geometry.
    fn page_columns(s: &mut Session, page: usize) -> Vec<(f32, f32)> {
        let layout = s.layout();
        let pg = &layout.pages[page];
        let boxes = s.doc.sections()[pg.section].1.column_boxes();
        boxes.iter().map(|(x, w)| (pg.body.x + x, pg.body.x + x + w)).collect()
    }

    /// #884 review: mirrored indents shift some paragraphs on even pages; that shift isn't taken
    /// for a column of its own, so the drop anchors to the paragraph under it, mirrored or not.
    #[test]
    fn mirrored_indents_make_no_extra_column() {
        let mut s = two_column_doc(40);
        for i in (1..40).step_by(2) {
            let p = s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(i)).unwrap();
            p.props.mirror_indents = Some(true);
            p.props.indent_right = Some(36.0);
            p.touch();
        }
        s.touch();
        assert!(s.layout().pages.len() > 1);
        let cols = page_columns(&mut s, 1);
        // On page 2, a plain paragraph starting in the first column below a mirrored one.
        let layout = s.layout();
        let starts: Vec<(usize, f32, f32)> = layout.pages[1]
            .items
            .iter()
            .filter_map(|it| match it {
                doc4me_layout::Placed::Lines { path, l0: 0, x, y, .. } if path.depth() == 0 && *x < cols[1].0 - 0.5 => Some((path.last(), *x, *y)),
                _ => None,
            })
            .collect();
        assert!(starts.iter().any(|p| p.1 > cols[0].0 + 1.0), "mirrored paragraphs shift right: {starts:?}");
        let &(plain, _, top) = starts.iter().skip(1).find(|p| p.0 % 2 == 0).unwrap();
        let mid = (cols[0].0 + cols[0].1) / 2.0;
        let got = anchor_paragraph(&s.doc, &layout, 1, (mid, top + 1.0), StoryRef::Body);
        assert_eq!(got, Some(doc4me_doc::Path::top(plain)));
    }

    /// A `sharpen` too small to be a normal blur width must not reach the blur, which asserts on
    /// it (WordCraft #3646).
    #[test]
    fn a_tiny_sharpen_value_does_not_panic() {
        let mut s = Session::new(doc4me_doc::Document::new());
        let data = super::super::insert::base64_encode(&png(20, 10));
        s.run("insert.picture", &json!({"data": data})).unwrap();
        for sharpen in [-1e-40_f64, -1e-45, -1e-38, 1e-40, -1e-30, 0.0, -0.5] {
            s.run("picture.corrections", &json!({"sharpen": sharpen})).unwrap_or_else(|e| panic!("sharpen {sharpen}: {e:?}"));
        }
    }

    /// WordCraft #3611: a style or border is drawn only when the picture it makes can still be
    /// drawn. On a 1 × 2,000,000 picture Thick Frame asked for about 1.8 TB and aborted the process.
    #[test]
    fn picture_styles_and_borders_check_the_size_they_draw() {
        let mut thin = Vec::new();
        image::GrayImage::new(1, 2_000_000).write_to(&mut std::io::Cursor::new(&mut thin), image::ImageFormat::Png).unwrap();
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("insert.picture", &json!({"data": super::super::insert::base64_encode(&thin)})).unwrap();
        let media = s.doc.media.len();
        for (id, v) in [
            ("picture.style", json!({"style": "thickFrame"})),
            ("picture.style", json!({"style": "shadow"})),
            ("picture.style", json!({})),
            ("picture.border", json!({"width": 200})),
        ] {
            let e = s.run(id, &v).unwrap_err().to_string();
            assert!(e.contains("too large to edit"), "{id} {v}: {e}");
        }
        assert_eq!(s.doc.media.len(), media, "nothing was drawn");
        assert_eq!(grown(u32::MAX, 1, 1), None);
    }

    /// The Shadow style before #3647: the rectangle blurred with `image`'s Gaussian.
    fn blurred_shadow(img: &image::DynamicImage) -> image::RgbaImage {
        let (w, h) = (img.width(), img.height());
        let off = (w.max(h) / 40).max(4);
        let mut out = image::RgbaImage::from_pixel(w + off * 2, h + off * 2, image::Rgba([0, 0, 0, 0]));
        let shadow = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 90]));
        let mut padded = image::RgbaImage::from_pixel(w + off * 2, h + off * 2, image::Rgba([0, 0, 0, 0]));
        image::imageops::overlay(&mut padded, &shadow, (off + off / 2) as i64, (off + off / 2) as i64);
        let blurred = image::DynamicImage::ImageRgba8(padded).blur(off as f32 / 2.0).to_rgba8();
        image::imageops::overlay(&mut out, &blurred, 0, 0);
        image::imageops::overlay(&mut out, &img.to_rgba8(), 0, 0);
        out
    }

    /// #3647: the shadow drawn from two profiles looks like the blur it replaces.
    #[test]
    fn the_shadow_style_matches_the_blur_it_replaces() {
        for (w, h) in [(80, 40), (400, 220), (37, 300)] {
            let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| {
                image::Rgba([(x * 7) as u8, (y * 5) as u8, 90, if (x + y) % 3 == 0 { 255 } else { 120 }])
            }));
            let new = picture_style(img.clone(), "shadow", None).unwrap().to_rgba8();
            let old = blurred_shadow(&img);
            assert_eq!(new.dimensions(), old.dimensions());
            let worst = new.pixels().zip(old.pixels()).flat_map(|(a, b)| a.0.into_iter().zip(b.0).map(|(a, b)| a.abs_diff(b))).max();
            assert!(worst.is_some_and(|d| d <= 2), "{w} x {h}: {worst:?}");
        }
    }

    /// #3647: Remove Background fills a span at a time, so its stack stays near the border's seeds
    /// instead of growing with the picture, and it clears the same region.
    #[test]
    fn remove_background_keeps_a_small_stack() {
        let mut uniform = image::RgbaImage::from_pixel(2000, 2000, image::Rgba([250, 250, 250, 255]));
        let most = clear_background(&mut uniform, 30.0);
        assert!(most <= 4 * (2000 + 2000) + 8, "{most}");
        assert!(uniform.pixels().all(|p| p.0[3] == 0));
        // A square ring keeps what it encloses: only background reachable from the border goes.
        let mut ring = image::RgbaImage::from_fn(60, 60, |x, y| {
            let d = (x as i32 - 30).abs().max((y as i32 - 30).abs());
            if (10..14).contains(&d) { image::Rgba([200, 20, 20, 255]) } else { image::Rgba([255, 255, 255, 255]) }
        });
        clear_background(&mut ring, 30.0);
        assert_eq!(ring.get_pixel(0, 0).0, [255, 255, 255, 0], "outside: cleared, colour kept");
        assert_eq!(ring.get_pixel(5, 30).0[3], 0);
        assert_eq!(ring.get_pixel(30, 18).0[3], 255, "the ring");
        assert_eq!(ring.get_pixel(30, 30).0[3], 255, "inside the ring");
        assert_eq!(clear_background(&mut image::RgbaImage::new(0, 0), 30.0), 0);
    }
}
