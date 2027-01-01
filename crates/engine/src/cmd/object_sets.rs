//! Commands for several objects at once and for a picture's file size (ported from KhianKrub):
//! line the picked objects up with each other, space them evenly, delete them, give a shape text,
//! and compress pictures to a resolution.

use doc4me_doc::para::{InlineObject, OBJ};
use doc4me_doc::props::VAlign;
use doc4me_doc::{Pos, StoryRef};
use serde_json::{Value, json};

use super::objects::{self, FROZEN, MAX_OFFSET, edit_float, edit_obj, picked_objects, selected};
use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

const NO_OBJECT: &str = "no picture or shape selected";
const LOCKED: &str = "the object is locked";
const NO_TEXT_SHAPE: &str = "select a shape that takes text";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("arrange.alignObjects", "Align Selected Objects", "Layout › Arrange › Align", align_objects)
            .params(r#"{"value"?: "left|center|right|top|middle|bottom" (default center)}  (lines the selected floating objects of one page up with each other: the selected one plus those added with select.addObject)"#)
            .when(has_several),
        CommandSpec::new("arrange.distribute", "Distribute spacing", "Layout › Arrange › Align", distribute_objects)
            .params(r#"{"direction"?: "horizontal|vertical", "to"?: "selected|margin|page"}  (equal gaps between the selected floating objects of one page: within the outermost two (selected, the default: three or more objects), or from edge to edge of the margins or the page)"#)
            .when(has_several),
        CommandSpec::new("object.delete", "Delete", "Layout › Arrange", delete_objects)
            .params(r#"{}  (every selected picture, shape, text box, group and chart, as one edit)"#)
            .when(has_picked),
        CommandSpec::new("shape.addText", "Add Text", "Shape Format › Text", add_text)
            .params(r#"{} → {"story": n}  (the selected shape takes text, with the caret in it; any shape but a line)"#)
            .when(takes_text),
    ]
}

fn has_picked(s: &Session) -> Option<&'static str> {
    if super::canvas::selected_member(s).is_some() {
        return Some("a shape inside a drawing canvas is placed by the canvas");
    }
    if picked_objects(s).is_empty() { Some(NO_OBJECT) } else { None }
}

/// For lining objects up with each other: two or more of them, none a chart or diagram from another program.
fn has_several(s: &Session) -> Option<&'static str> {
    if let Some(why) = has_picked(s) {
        return Some(why);
    }
    let picks = picked_objects(s);
    if picks.len() < 2 {
        return Some("select two or more objects");
    }
    let frozen = |p: &Pos| s.doc.para_at(p).and_then(|q| q.object_at(p.off)).is_some_and(objects::is_frozen);
    if picks.iter().any(frozen) { Some(FROZEN) } else { None }
}

fn takes_text(s: &Session) -> Option<&'static str> {
    if super::canvas::selected_member(s).is_some() || text_shape(s).is_none() { Some(NO_TEXT_SHAPE) } else { None }
}

fn object_at<'a>(s: &'a Session, pos: &Pos) -> Option<&'a InlineObject> {
    s.doc.para_at(pos).and_then(|p| p.object_at(pos.off))
}

fn is_locked(o: &InlineObject) -> bool {
    o.frame().is_some_and(|(_, _, f)| f.locked)
}

fn refuse_locked(s: &Session, picks: &[Pos]) -> Result<(), CmdError> {
    if picks.iter().any(|p| object_at(s, p).is_some_and(is_locked)) { Err(CmdError::Disabled(LOCKED.into())) } else { Ok(()) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlignTo {
    Selected,
    Margin,
    Page,
}

fn picked_frames(s: &mut Session, picks: &[Pos]) -> Result<Vec<(Pos, doc4me_geom::Rect)>, CmdError> {
    let layout = s.page_layout();
    let mut out = Vec::new();
    let mut page = None;
    for pos in picks {
        let floating = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).is_some_and(InlineObject::is_floating);
        if !floating {
            return Err(CmdError::Disabled(
                "objects in line with text can't be lined up with each other: choose a text wrapping for them first, or align them to the margin"
                    .into(),
            ));
        }
        let hit = layout.object(pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        if *page.get_or_insert(hit.page) != hit.page {
            return Err(CmdError::Disabled("the objects are on different pages".into()));
        }
        out.push((pos.clone(), hit.rect));
    }
    Ok(out)
}

fn move_side_to(s: &mut Session, pos: &Pos, horizontal: bool, want: f32) -> Result<(), CmdError> {
    let rect = s.page_layout().object(pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?.rect;
    let d = want - if horizontal { rect.x } else { rect.y };
    if d.abs() < 0.01 {
        return Ok(());
    }
    objects::unalign_at(s, pos)?;
    edit_float(s, pos, |f| {
        if horizontal {
            f.x = (f.x + d).clamp(-MAX_OFFSET, MAX_OFFSET);
        } else {
            f.y = (f.y + d).clamp(-MAX_OFFSET, MAX_OFFSET);
        }
    })?;
    Ok(())
}

/// Line the picked objects up with each other, by the outermost edges of them all.
fn align_objects(s: &mut Session, v: &Value) -> CmdResult {
    let side = p::str(v, "value").unwrap_or("center");
    let (horizontal, share) = match side {
        "left" => (true, 0.0),
        "center" => (true, 0.5),
        "right" => (true, 1.0),
        "top" => (false, 0.0),
        "middle" => (false, 0.5),
        "bottom" => (false, 1.0),
        x => return Err(CmdError::Params(format!("unknown alignment `{x}`"))),
    };
    let picks = picked_objects(s);
    refuse_locked(s, &picks)?;
    let frames = picked_frames(s, &picks)?;
    let start = |r: &doc4me_geom::Rect| if horizontal { r.x } else { r.y };
    let len = |r: &doc4me_geom::Rect| if horizontal { r.w } else { r.h };
    let lo = frames.iter().map(|(_, r)| start(r)).fold(f32::INFINITY, f32::min);
    let hi = frames.iter().map(|(_, r)| start(r) + len(r)).fold(f32::NEG_INFINITY, f32::max);
    for (pos, r) in &frames {
        move_side_to(s, pos, horizontal, lo + (hi - lo - len(r)) * share)?;
    }
    sel_result(s)
}

fn distribute_objects(s: &mut Session, v: &Value) -> CmdResult {
    let horizontal = match p::str(v, "direction").unwrap_or("horizontal") {
        "horizontal" => true,
        "vertical" => false,
        x => return Err(CmdError::Params(format!("unknown direction {x:?}: horizontal or vertical"))),
    };
    let to = match p::str(v, "to") {
        None | Some("selected") => AlignTo::Selected,
        Some("margin") => AlignTo::Margin,
        Some("page") => AlignTo::Page,
        Some(x) => return Err(CmdError::Params(format!("unknown `to` {x:?}: selected, margin or page"))),
    };
    let picks = picked_objects(s);
    refuse_locked(s, &picks)?;
    if to == AlignTo::Selected && picks.len() < 3 {
        return Err(CmdError::Disabled("select three or more objects to distribute them".into()));
    }
    let mut frames = picked_frames(s, &picks)?;
    let start = |r: &doc4me_geom::Rect| if horizontal { r.x } else { r.y };
    let len = |r: &doc4me_geom::Rect| if horizontal { r.w } else { r.h };
    frames.sort_by(|a, b| (start(&a.1) + len(&a.1) / 2.0).total_cmp(&(start(&b.1) + len(&b.1) / 2.0)));
    let (lo, hi) = match to {
        AlignTo::Selected => (
            frames.iter().map(|(_, r)| start(r)).fold(f32::INFINITY, f32::min),
            frames.iter().map(|(_, r)| start(r) + len(r)).fold(f32::NEG_INFINITY, f32::max),
        ),
        AlignTo::Page | AlignTo::Margin => {
            let sect = super::page::sect(s);
            match (to, horizontal) {
                (AlignTo::Page, true) => (0.0, sect.page_w),
                (AlignTo::Page, false) => (0.0, sect.page_h),
                (_, true) => {
                    let x0 = sect.page_w - sect.margin_right - sect.text_width();
                    (x0, x0 + sect.text_width())
                }
                (_, false) => (sect.margin_top, sect.margin_top + sect.text_height()),
            }
        }
    };
    let total: f32 = frames.iter().map(|(_, r)| len(r)).sum();
    let n = frames.len();
    let mut at = lo;
    let gap = if n >= 2 { (hi - lo - total) / (n - 1) as f32 } else { 0.0 };
    if n == 1 {
        at = lo + (hi - lo - total) / 2.0;
    }
    for (pos, r) in &frames {
        move_side_to(s, pos, horizontal, at)?;
        at += len(r) + gap;
    }
    sel_result(s)
}

fn delete_objects(s: &mut Session, _: &Value) -> CmdResult {
    let mut found = picked_objects(s);
    refuse_locked(s, &found)?;
    // Last first, so the places before it stay where they are.
    found.sort();
    let at = found.first().cloned().ok_or_else(|| CmdError::Disabled(NO_OBJECT.into()))?;
    let len = OBJ.len_utf8();
    for pos in found.iter().rev() {
        s.doc.delete_range(pos, &Pos { off: pos.off + len, ..pos.clone() })?;
    }
    s.touch();
    s.also_selected.clear();
    s.sel = Selection::caret(s.doc.clamp(&at));
    Ok(json!({"deleted": found.len()}))
}

fn text_shape(s: &Session) -> Option<(Pos, InlineObject)> {
    let (pos, o) = objects::object_selection(s).map(|(p, o)| (p, o.clone())).or_else(|| selected(s))?;
    match &o {
        InlineObject::Shape { kind, .. } if !kind.is_open() => Some((pos, o)),
        _ => None,
    }
}

fn add_text(s: &mut Session, _: &Value) -> CmdResult {
    let (pos, o) = text_shape(s).ok_or_else(|| CmdError::Disabled(NO_TEXT_SHAPE.into()))?;
    if is_locked(&o) {
        return Err(CmdError::Disabled(LOCKED.into()));
    }
    let id = match o.text_box() {
        Some(id) if objects::is_text_box(s, id) => id,
        _ => {
            let mut para = doc4me_doc::para::Paragraph::with_text("", s.typing_props());
            para.props.align = Some(doc4me_doc::props::Align::Center);
            let id = s.doc.add_part(doc4me_doc::PartKind::TextBox, vec![doc4me_doc::para_block(para)]);
            if let Some(part) = s.doc.parts.get_mut(&id) {
                part.body.anchor = VAlign::Center;
            }
            edit_obj(s, &pos, |o| {
                if let InlineObject::Shape { story, .. } = o {
                    *story = Some(id);
                }
            })?;
            id
        }
    };
    // A box linked from another shows (and edits) the first box's story.
    let id = s.doc.text_box_chain(id).and_then(|c| c.first().copied()).unwrap_or(id);
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

/// Fewest and most pixels per inch [`compress`] takes.
const PPI: std::ops::RangeInclusive<f64> = 36.0..=1200.0;

/// Picture Format › Compress Pictures to a resolution: the selected picture, or every picture of
/// the document (`all`), re-encoded at `ppi` for the size it is shown at, with its cropped areas
/// taken off (`deleteCropped`). A picture no smaller afterwards keeps its data.
pub(super) fn compress(s: &mut Session, v: &Value) -> CmdResult {
    let ppi = v.get("ppi").map_or(Some(220.0), Value::as_f64).filter(|x| PPI.contains(x));
    let ppi = ppi.ok_or_else(|| CmdError::Params("`ppi` must be between 36 and 1200".into()))?;
    let mut job = Compress {
        ppi,
        delete_cropped: p::bool(v, "deleteCropped").unwrap_or(true),
        media: s.doc.media.clone(),
        done: Default::default(),
        added: Vec::new(),
        pictures: 0,
        before: 0,
        after: 0,
    };
    if p::bool(v, "all").unwrap_or(false) {
        job.blocks(&mut s.doc.body, 0);
        for part in s.doc.parts.values_mut() {
            job.blocks(&mut part.blocks, 0);
        }
    } else {
        let (pos, _) = selected(s).ok_or_else(|| CmdError::Disabled("no picture".into()))?;
        let para = s.doc.para_mut(pos.story, &pos.path)?;
        let o = para.object_at_mut(pos.off).ok_or_else(|| CmdError::Disabled("no picture".into()))?;
        job.object(o, 0);
        if job.pictures > 0 {
            para.touch();
        }
    }
    for (key, bytes) in std::mem::take(&mut job.added) {
        s.doc.media.insert(key, std::sync::Arc::new(bytes));
    }
    Ok(json!({"pictures": job.pictures, "before": job.before, "after": job.after, "ppi": ppi}))
}

/// What a picture's data becomes for its crop and size: its new media key and crop.
type Packed = std::collections::HashMap<(String, [u32; 4], u32, u32), Option<(String, [f32; 4])>>;

struct Compress {
    ppi: f64,
    delete_cropped: bool,
    media: std::collections::BTreeMap<String, std::sync::Arc<Vec<u8>>>,
    done: Packed,
    added: Vec<(String, Vec<u8>)>,
    pictures: usize,
    before: usize,
    after: usize,
}

impl Compress {
    fn blocks(&mut self, blocks: &mut [std::sync::Arc<doc4me_doc::Block>], depth: usize) {
        if depth > 64 {
            return;
        }
        for b in blocks {
            match std::sync::Arc::make_mut(b) {
                doc4me_doc::Block::Para(p) => {
                    let n = self.pictures;
                    for o in &mut p.objects {
                        self.object(o, depth + 1);
                    }
                    if self.pictures != n {
                        p.touch();
                    }
                }
                doc4me_doc::Block::Table(t) => {
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        self.blocks(&mut cell.blocks, depth + 1);
                    }
                }
            }
        }
    }

    fn object(&mut self, o: &mut InlineObject, depth: usize) {
        if depth > 64 {
            return;
        }
        match o {
            InlineObject::Image { media, w, h, crop, .. } => {
                let key = (media.clone(), crop.map(f32::to_bits), w.to_bits(), h.to_bits());
                let hit = match self.done.get(&key) {
                    Some(hit) => hit.clone(),
                    None => {
                        let hit = self.pack(media, *crop, *w, *h);
                        self.done.insert(key, hit.clone());
                        hit
                    }
                };
                if let Some((key, cut)) = hit {
                    (*media, *crop) = (key, cut);
                    self.pictures += 1;
                }
            }
            InlineObject::Group { children, .. } => {
                for child in children {
                    self.object(&mut child.obj, depth + 1);
                }
            }
            _ => {}
        }
    }

    fn pack(&mut self, media: &str, crop: [f32; 4], w: f32, h: f32) -> Option<(String, [f32; 4])> {
        let data = self.media.get(media).filter(|m| !m.is_empty())?;
        let (bytes, ext, cut) = pack_image(data, crop, w, h, self.ppi, self.delete_cropped)?;
        self.before = self.before.saturating_add(data.len());
        self.after = self.after.saturating_add(bytes.len());
        let mut n = self.media.len() + self.added.len() + 1;
        let taken = |k: &String| self.media.contains_key(k) || self.added.iter().any(|(a, _)| a == k);
        let mut key = format!("image{n}.{ext}");
        while taken(&key) {
            n += 1;
            key = format!("image{n}.{ext}");
        }
        self.added.push((key.clone(), bytes));
        Some((key, cut))
    }
}

/// Largest picture decoded for compression, in pixels (61 MP camera frame fits).
const COMPRESS_MAX_PIXELS: u64 = 64_000_000;
/// Most memory the decoder may allocate for one picture.
const COMPRESS_MAX_DECODE_BYTES: u64 = 512 << 20;

fn decode_for_compress(data: &[u8], format: image::ImageFormat) -> Option<image::DynamicImage> {
    let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(data), format).into_dimensions().ok()?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > COMPRESS_MAX_PIXELS {
        return None;
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some(COMPRESS_MAX_DECODE_BYTES);
    reader.limits(limits);
    reader.decode().ok()
}

fn real_crop(c: &[f32; 4]) -> bool {
    c.iter().all(|v| (0.0..1.0).contains(v)) && c.iter().any(|v| *v > 0.0) && c[0] + c[2] < 1.0 && c[1] + c[3] < 1.0
}

/// Compress `data` for a picture shown `w_pt` × `h_pt` with `crop`, at `ppi`. `None` when the
/// format isn't a raster we re-encode (SVG, EMF, GIF…) or nothing would get smaller.
fn pack_image(data: &[u8], crop: [f32; 4], w_pt: f32, h_pt: f32, ppi: f64, delete_cropped: bool) -> Option<(Vec<u8>, &'static str, [f32; 4])> {
    use image::ImageFormat as F;
    let format = image::guess_format(data).ok()?;
    if !matches!(format, F::Png | F::Jpeg | F::Bmp | F::Tiff | F::WebP) {
        return None;
    }
    let mut img = decode_for_compress(data, format)?;
    let (iw, ih) = (f64::from(img.width()), f64::from(img.height()));
    if iw < 1.0 || ih < 1.0 {
        return None;
    }
    let cut = delete_cropped && real_crop(&crop);
    let mut new_crop = crop;
    let (mut fx, mut fy) = ((1.0 - f64::from(crop[0]) - f64::from(crop[2])).max(0.01), (1.0 - f64::from(crop[1]) - f64::from(crop[3])).max(0.01));
    if cut {
        let x = (f64::from(crop[0]) * iw).floor() as u32;
        let y = (f64::from(crop[1]) * ih).floor() as u32;
        let max_w = img.width().saturating_sub(x.min(img.width().saturating_sub(1))).max(1);
        let max_h = img.height().saturating_sub(y.min(img.height().saturating_sub(1))).max(1);
        let w = ((fx * iw).round() as u32).clamp(1, max_w);
        let h = ((fy * ih).round() as u32).clamp(1, max_h);
        img = img.crop_imm(x, y, w, h);
        new_crop = [0.0; 4];
        (fx, fy) = (1.0, 1.0);
    } else if !crop.iter().all(|v| v.is_finite()) {
        return None;
    }
    let need_w = (f64::from(w_pt.abs()) / 72.0 * ppi / fx).ceil().max(1.0);
    let need_h = (f64::from(h_pt.abs()) / 72.0 * ppi / fy).ceil().max(1.0);
    let k = (need_w / f64::from(img.width())).max(need_h / f64::from(img.height()));
    let resized = k < 1.0;
    if resized {
        let w = ((f64::from(img.width()) * k).round() as u32).max(1);
        let h = ((f64::from(img.height()) * k).round() as u32).max(1);
        img = img.resize_exact(w, h, image::imageops::FilterType::Lanczos3);
    }
    if !resized && !cut {
        return None;
    }
    let alpha = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut out = std::io::Cursor::new(Vec::new());
    let ext = if format == F::Jpeg && !alpha {
        let rgb = img.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&rgb).ok()?;
        "jpg"
    } else {
        img.write_to(&mut out, F::Png).ok()?;
        "png"
    };
    let bytes = out.into_inner();
    if bytes.len() >= data.len() && !cut {
        return None;
    }
    Some((bytes, ext, new_crop))
}
