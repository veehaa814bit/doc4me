//! Doc4Me rasteriser: draws a page's display list with vello_cpu.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::sync::{Arc, Mutex};

use doc4me_doc::Document;
use doc4me_doc::para::ShapeKind;
use doc4me_doc::preset::Form;
use doc4me_doc::props::Rgb;
use doc4me_fonts::FontDb;
use doc4me_layout::Page;
use doc4me_layout::display::{DisplayOptions, Draw, Stroke, page_layers};
use doc4me_layout::paint::Paint;
use doc4me_layout::wordart::ArtPaint;
use vello_cpu::kurbo::{self, Affine, BezPath, Shape};
use vello_cpu::peniko;
use vello_cpu::{RenderContext, Resources};

mod color_glyph;
pub mod icon_lib;
mod media;
mod metafile;
mod poster;

use media::{MediaCache, lock, pixmap_for};
pub use media::{decode_pixmap, image_size};
pub use metafile::metafile_size;
use metafile::{Vector, draw_vector, vector_for};
pub use poster::video_poster;

/// Worker threads for rasterising (0 on the web, where there are no threads).
pub fn default_threads() -> u16 {
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::available_parallelism().map(|n| (n.get().saturating_sub(1)).clamp(1, 8) as u16).unwrap_or(2)
    }
}

/// Largest raster side vello_cpu handles comfortably.
pub const MAX_SIDE: u32 = 16_000;

/// A rendered image (premultiplied RGBA8, row-major).
#[derive(Clone, Default)]
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rendered {
    pub fn to_straight(&self) -> Vec<u8> {
        let mut out = self.pixels.clone();
        for px in out.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a != 0 && a != 255 {
                for c in px.iter_mut().take(3) {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }
    /// Whether the pixels are exactly `width`×`height` RGBA, within a page raster's budget
    /// ([`doc4me_geom::MAX_RASTER_PIXELS`]): the fields are public, so an encoder is never asked
    /// to pad a short buffer out to a huge claimed size (or, for JPEG, to assert on a mismatch).
    fn encodable(&self) -> bool {
        let budget = doc4me_geom::MAX_RASTER_PIXELS.saturating_mul(4);
        doc4me_geom::rgba_fits(self.width, self.height, budget)
            && doc4me_geom::rgba_bytes(self.width, self.height).is_some_and(|b| b == self.pixels.len() as u64)
    }
    /// PNG bytes (empty on failure, logged).
    pub fn to_png(&self) -> Vec<u8> {
        // Never pad a short buffer out to a huge claimed size (WordCraft #3692).
        if !self.encodable() {
            log::error!("PNG encode: {} bytes for {}×{} pixels", self.pixels.len(), self.width, self.height);
            return Vec::new();
        }
        let Some(img) = image::RgbaImage::from_raw(self.width, self.height, self.to_straight()) else {
            log::error!("PNG encode: bad size {}×{}", self.width, self.height);
            return Vec::new();
        };
        let mut buf = Vec::new();
        if let Err(e) = img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png) {
            log::error!("PNG encode: {e}");
            return Vec::new();
        }
        buf
    }
    /// JPEG bytes at `quality` (1–100), composited on white since JPEG has no transparency
    /// (empty on failure, logged: JPEG stops at 65,535 px a side).
    pub fn to_jpeg(&self, quality: u8) -> Vec<u8> {
        if !self.encodable() {
            log::error!("JPEG encode: {} bytes for {}×{} pixels", self.pixels.len(), self.width, self.height);
            return Vec::new();
        }
        let rgba = self.to_straight();
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = p[3] as u32;
                let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                [mix(p[0]), mix(p[1]), mix(p[2])]
            })
            .collect();
        let mut buf = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
        if let Err(e) = image::ImageEncoder::write_image(enc, &rgb, self.width, self.height, image::ExtendedColorType::Rgb8) {
            log::error!("JPEG encode {}×{}: {e}", self.width, self.height);
            return Vec::new();
        }
        buf
    }
    /// Straight RGBA at (x, y) (transparent outside).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let i = ((y as usize * self.width as usize) + x as usize) * 4;
        let Some(p) = self.pixels.get(i..i + 4) else { return [0; 4] };
        let a = p[3] as u32;
        if a == 0 {
            return [0; 4];
        }
        let un = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
        [un(p[0]), un(p[1]), un(p[2]), p[3]]
    }
}

/// Paint `p` as the context's paint (gradients in page points, under the view transform).
fn set_paint(ctx: &mut RenderContext, p: &Paint, opts: &RenderOptions) {
    let stops = |stops: &[(f32, Rgb, f32)]| -> Vec<peniko::ColorStop> {
        stops.iter().map(|(o, c, a)| peniko::ColorStop::from((o.clamp(0.0, 1.0), color(opts.ink(*c), *a)))).collect()
    };
    match p {
        Paint::Solid(c, a) => ctx.set_paint(color(opts.ink(*c), *a)),
        Paint::Linear { p0, p1, stops: s } => ctx.set_paint(
            peniko::Gradient::new_linear((f64::from(p0.0), f64::from(p0.1)), (f64::from(p1.0), f64::from(p1.1))).with_stops(stops(s).as_slice()),
        ),
        Paint::Radial { c, r, stops: s } => {
            ctx.set_paint(peniko::Gradient::new_radial((f64::from(c.0), f64::from(c.1)), *r).with_stops(stops(s).as_slice()))
        }
    }
}

fn color(c: Rgb, alpha: f32) -> peniko::Color {
    peniko::Color::from_rgba8(c.0, c.1, c.2, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

fn vectors() -> &'static Mutex<MediaCache<Option<Arc<Vector>>>> {
    static C: std::sync::OnceLock<Mutex<MediaCache<Option<Arc<Vector>>>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(MediaCache::default()))
}

/// Can the picture `key` be drawn (a raster picture that decodes, or a metafile that reads)?
pub fn can_render_picture(doc: &Document, key: &str) -> bool {
    vector_for(doc, key).is_some() || pixmap_for(doc, key, Default::default(), (f64::INFINITY, f64::INFINITY)).is_ok()
}

/// Can the page's background picture `key` be drawn (a raster picture that decodes)?
pub fn can_render_background(doc: &Document, key: &str) -> bool {
    doc.media.get(key).is_some_and(|b| image_size(b).is_some()) && pixmap_for(doc, key, Default::default(), (f64::INFINITY, f64::INFINITY)).is_ok()
}

/// Options for a page raster.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub display: DisplayOptions,
    /// Paper colour (page colour from Design › Page Color, else white).
    pub paper: Rgb,
    /// Optional screen paper color, independent of the exported document background.
    pub screen_paper: Option<Rgb>,
    /// Colour for formatting marks.
    pub mark_color: Rgb,
    /// Thicken glyphs slightly the way macOS draws text on screen ("font smoothing"), so pages
    /// look like they do in other Mac apps. For on-screen rasters only: exports stay exact.
    pub text_darkening: bool,
    /// Put every glyph's baseline on a whole device pixel, for text that is neither rotated nor
    /// mirrored: a baseline between two pixel rows spreads the feet of the letters over both,
    /// which reads as blur. A glyph moves by half a pixel at most and never sideways. For
    /// on-screen rasters only: exports stay exact.
    pub baseline_snap: bool,
    /// Hint text lightly, as FreeType's `hintslight` does on Linux desktops: baselines, x-heights
    /// and cap heights sit on whole pixels. Nothing moves sideways, so lines break as without it.
    /// For on-screen rasters only: exports stay exact.
    pub hinting: bool,
    /// Apply RGB subpixel antialiasing at native screen pixel scale.
    pub lcd_text: bool,
    /// Dark page (View › Switch Modes): every colour but pictures has its lightness inverted, so
    /// white paper turns black and black text white while hues stay the same. Screen only.
    pub dark: bool,
    /// The grey that black becomes on a dark page (white paper turns this, not pure black).
    pub dark_paper: u8,
    /// What the box of a picture too large to decode says: a line above its size in pixels and one
    /// below it. None (exported pages) leaves the box grey.
    pub too_large_note: Option<(String, String)>,
}

/// Default grey for a dark page's paper.
pub const DARK_PAPER: u8 = 0x33;
/// The paper of Read Mode's Sepia page colour.
pub const SEPIA_PAPER: Rgb = Rgb(0xE2, 0xD9, 0xD0);

impl RenderOptions {
    /// The on-screen colour of the paper under `doc`'s pages.
    pub fn paper_of(&self, doc: &Document) -> Rgb {
        self.ink(self.screen_paper.or(doc.settings.page_color).unwrap_or(self.paper))
    }

    /// The on-screen colour for a document colour (see [`RenderOptions::dark`]).
    pub fn ink(&self, c: Rgb) -> Rgb {
        if !self.dark {
            return c;
        }
        // Invert, then lift the blacks to the paper grey so the page isn't a black hole.
        let Rgb(r, g, b) = invert_lightness(c);
        let p = self.dark_paper as u32;
        let lift = |v: u8| (p + v as u32 * (255 - p) / 255).min(255) as u8;
        Rgb(lift(r), lift(g), lift(b))
    }

    /// The on-screen colour for a text background (highlight, character shading). A dark page
    /// dims it toward black, keeping its hue, instead of inverting it: inverting leaves bright
    /// hues such as yellow bright, so the white text on them can't be read. Every
    /// colour lands dark enough for white text (WCAG contrast ≥ 4.5); yellow turns a dim olive.
    pub fn ink_bg(&self, c: Rgb) -> Rgb {
        if !self.dark {
            return c;
        }
        let f = |v: u8| (DARK_TEXT_BG_FLOOR as u32 + v as u32 * DARK_TEXT_BG_SPAN as u32 / 255).min(255) as u8;
        Rgb(f(c.0), f(c.1), f(c.2))
    }

    /// The on-screen colour for text (or its underline) drawn on the text background `bg`, if
    /// any. A dark page dims those backgrounds ([`RenderOptions::ink_bg`]), so the text takes the
    /// lighter of its colour and its inverted colour (black, explicit or Automatic, turns white;
    /// Automatic white on a dark highlight stays white), and white if that still falls short of
    /// 4.5:1 against the dimmed background (pure blue or red on a dim olive). White always
    /// reaches it: no dimmed background is lighter than #4A4A4A.
    pub fn ink_text(&self, c: Rgb, bg: Option<Rgb>) -> Rgb {
        let inked = self.ink(c);
        let Some(bg) = bg.filter(|_| self.dark) else { return inked };
        let lighter = if c.luma() > inked.luma() { c } else { inked };
        if contrast(lighter, self.ink_bg(bg)) >= 4.5 { lighter } else { Rgb::WHITE }
    }
}

// The dim assumes the default dark paper grey (`DARK_PAPER`; the app never sets another
// `dark_paper`): the backgrounds stay close to it and under #4A4A4A, so white text on them
// reaches 4.5:1. Revisit both if the paper grey becomes configurable.
/// Darkest channel of a text background on a dark page ([`RenderOptions::ink_bg`]).
const DARK_TEXT_BG_FLOOR: u8 = 0x10;
/// How far a full channel lifts a dark page's text background above the floor.
const DARK_TEXT_BG_SPAN: u8 = 0x3A;

/// WCAG 2 contrast ratio between two sRGB colours (1 to 21).
fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let lum = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Invert HSL lightness, keeping hue and saturation: shifting every channel by
/// `255 - max - min` maps the lightest channel to `255 - min` and the darkest to `255 - max`.
pub fn invert_lightness(c: Rgb) -> Rgb {
    let (r, g, b) = (c.0 as i32, c.1 as i32, c.2 as i32);
    let d = 255 - r.max(g).max(b) - r.min(g).min(b);
    let f = |v: i32| (v + d).clamp(0, 255) as u8;
    Rgb(f(r), f(g), f(b))
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            display: DisplayOptions::default(),
            paper: Rgb::WHITE,
            screen_paper: None,
            mark_color: Rgb(0x2B, 0x57, 0x9A),
            text_darkening: false,
            baseline_snap: false,
            hinting: false,
            lcd_text: false,
            dark: false,
            dark_paper: DARK_PAPER,
            too_large_note: None,
        }
    }
}

/// Render a whole page at `scale` pixels per point.
pub fn render_page(doc: &Document, page: &Page, scale: f32, opts: &RenderOptions) -> Rendered {
    let scale = page_scale(scale);
    let (w, h) = page_size_px(page, scale);
    render_region(doc, page, w, h, Affine::scale(scale as f64), opts)
}

fn page_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

/// The raster size, in pixels, [`render_page`] gives `page` at `scale`.
pub fn page_size_px(page: &Page, scale: f32) -> (u32, u32) {
    let scale = page_scale(scale);
    (((page.w * scale).ceil() as u32).clamp(1, MAX_SIDE), ((page.h.min(1e6) * scale).ceil() as u32).clamp(1, MAX_SIDE))
}

/// The `w`×`h` pixels at `x`, `y` of what [`render_page`] renders at `scale`: redraws the part of a
/// page an edit changed without rasterising the rest.
#[allow(clippy::too_many_arguments)]
pub fn render_page_area(doc: &Document, page: &Page, scale: f32, x: u32, y: u32, w: u32, h: u32, opts: &RenderOptions) -> Rendered {
    let scale = page_scale(scale);
    let view = Affine::translate((-(x as f64), -(y as f64))) * Affine::scale(scale as f64);
    render_region(doc, page, w, h, view, opts)
}

/// Render a page into a `w`×`h` raster with `view` (page points → pixels).
pub fn render_region(doc: &Document, page: &Page, w: u32, h: u32, view: Affine, opts: &RenderOptions) -> Rendered {
    render_region_capped(doc, page, w, h, view, opts, doc4me_geom::MAX_RASTER_PIXELS)
}

/// [`render_region`] with an explicit pixel cap (a small one in tests): over the cap the whole
/// page is drawn smaller, not cropped, so a huge zoom or export size can't take gigabytes
/// (16000×16000 RGBA is 1 GB; WordCraft #1321).
fn render_region_capped(doc: &Document, page: &Page, w: u32, h: u32, view: Affine, opts: &RenderOptions, max_pixels: u64) -> Rendered {
    let (w, h) = (w.clamp(1, MAX_SIDE), h.clamp(1, MAX_SIDE));
    let (cw, ch) = doc4me_geom::fit_pixels(w, h, max_pixels);
    let view = if (cw, ch) == (w, h) { view } else { Affine::scale_non_uniform(cw as f64 / w as f64, ch as f64 / h as f64) * view };
    let (w16, h16) = (cw as u16, ch as u16);
    let mut pixels = raster_page(doc, page, (w16, h16), view, opts, 0.0);
    if opts.lcd_text && (cw, ch) == (w, h) && u64::from(w) * u64::from(h) <= 4_000_000 {
        for (channel, shift) in [(0, 1.0 / 3.0), (2, -1.0 / 3.0)] {
            let side = raster_page(doc, page, (w16, h16), view, opts, shift);
            for (pixel, shifted) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(side.as_chunks::<4>().0) {
                if let (Some(sample), Some(target)) = (shifted.get(channel), pixel.get_mut(channel)) {
                    *target = *sample;
                }
            }
        }
    }
    Rendered { width: w16 as u32, height: h16 as u32, pixels }
}

fn raster_page(doc: &Document, page: &Page, (w16, h16): (u16, u16), view: Affine, opts: &RenderOptions, shift: f64) -> Vec<u8> {
    let mut ctx = RenderContext::new_with(w16, h16, vello_cpu::RenderSettings { num_threads: default_threads(), ..Default::default() });
    ctx.set_transform(Affine::IDENTITY);
    ctx.set_paint(color(opts.paper_of(doc), 1.0));
    ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64));
    if opts.screen_paper.is_none() {
        media::draw_page_picture(&mut ctx, doc, page, view);
    }
    let visible = view.inverse().transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64)).inflate(40.0, 40.0);
    if let Some(marks) = &doc.settings.official_marks {
        draw_official_marks(&mut ctx, view, page, marks, opts);
    }
    if let Some(wm) = &doc.settings.watermark {
        match &wm.picture {
            Some(pic) => draw_watermark_picture(&mut ctx, doc, view, page, pic, &visible, opts),
            None => draw_watermark(&mut ctx, view, page, wm, opts),
        }
    }
    // A dimmed layer is drawn whole, then faded once, so its overlaps don't darken.
    let layers = page_layers(doc, page, &opts.display);
    let _decoded = media::prefetch(doc, &layers, view, &visible);
    for (alpha, items) in layers {
        let faded = alpha < 1.0 && !items.is_empty();
        if faded {
            ctx.push_opacity_layer(alpha);
        }
        for it in &items {
            draw_shifted(&mut ctx, doc, it, view, &visible, opts, shift);
        }
        if faded {
            ctx.pop_layer();
        }
    }
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    pixels
}

/// The on-screen colour behind page point (`x`, `y`): the paper (page colour), then any
/// shading, highlight or filled shape drawn over that point, blended in drawing order. Text and
/// pictures are left out. The caret takes its colour from this so it shows against whatever lies
/// behind it (WordCraft #299).
pub fn background_at(doc: &Document, page: &Page, opts: &RenderOptions, x: f32, y: f32) -> Rgb {
    let paper = opts.paper_of(doc);
    if !(x.is_finite() && y.is_finite()) {
        return paper;
    }
    let mut bg = [paper.0 as f32, paper.1 as f32, paper.2 as f32];
    for (alpha, items) in page_layers(doc, page, &opts.display) {
        // A faded layer: its own colour there, blended in at its opacity.
        let mut layer = bg;
        blend_backgrounds(&items, doc4me_geom::Point::new(x, y), opts, &mut layer, 0);
        for (v, n) in bg.iter_mut().zip(layer) {
            *v += (n - *v) * alpha;
        }
    }
    let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    Rgb(c(bg[0]), c(bg[1]), c(bg[2]))
}

/// The opacity at `p` of a fill with soft edges `radius` deep: the same inset silhouettes and
/// paints the page is drawn with.
fn soft_fill_alpha(rect: doc4me_geom::Rect, kind: ShapeKind, form: Form<'_>, radius: f32, fill: &Paint, p: doc4me_geom::Point) -> f32 {
    let radius = radius.min(rect.w.min(rect.h) / 2.0).max(0.0);
    let frame = kurbo_rect(&rect);
    let point = kurbo::Point::new(p.x as f64, p.y as f64);
    let mut opacity = 0.0;
    for (grow, paint) in fill.soft_bands(radius) {
        let inset = frame.inflate(grow as f64, grow as f64);
        if inset.width() > 0.0 && inset.height() > 0.0 && shape_path_in(kind, inset, form).contains(point) {
            opacity += (1.0 - opacity) * paint.at(p.x, p.y).1;
        }
    }
    opacity
}

fn blend_backgrounds(items: &[Draw], p: doc4me_geom::Point, opts: &RenderOptions, bg: &mut [f32; 3], depth: u32) {
    if depth > 16 {
        return;
    }
    // `p` in the frame `m` maps to the page.
    let within = |m: [f32; 6]| {
        let q = Affine::new(m.map(f64::from)).inverse() * kurbo::Point::new(p.x as f64, p.y as f64);
        q.is_finite().then(|| doc4me_geom::Point::new(q.x as f32, q.y as f32))
    };
    for it in items {
        let (color, alpha) = match it {
            Draw::Fill { rect, color, alpha, text_bg } if rect.contains(p) => (if *text_bg { opts.ink_bg(*color) } else { opts.ink(*color) }, *alpha),
            // The shape's own outline (an ellipse's corners are not inside it), in its fill's
            // colour and opacity there.
            Draw::Shape { rect, kind, fill: Some(fill), corner, effects, look, .. }
                if *kind != ShapeKind::Line
                    && rect.contains(p)
                    && shape_path_in(*kind, kurbo_rect(rect), look.form(*corner)).contains(kurbo::Point::new(p.x as f64, p.y as f64)) =>
            {
                let paint = look.fill_paint(*fill);
                let (color, alpha) = paint.at(p.x, p.y);
                let alpha =
                    effects.sanitized().soft_edge.map_or(alpha, |radius| soft_fill_alpha(*rect, *kind, look.form(*corner), radius, &paint, p));
                (opts.ink(color), alpha)
            }
            Draw::Clip { rect, items } if rect.contains(p) => {
                blend_backgrounds(items, p, opts, bg, depth + 1);
                continue;
            }
            Draw::Figure { draws, .. } => {
                blend_backgrounds(draws, p, opts, bg, depth + 1);
                continue;
            }
            Draw::Turned { x, y, turn, items } => {
                if let Some(q) = within(Draw::turn_matrix(*turn, *x, *y)) {
                    blend_backgrounds(items, q, opts, bg, depth + 1);
                }
                continue;
            }
            Draw::Rotated { cx, cy, spin, items } => {
                if let Some(q) = within(spin.matrix(*cx, *cy)) {
                    blend_backgrounds(items, q, opts, bg, depth + 1);
                }
                continue;
            }
            _ => continue,
        };
        let a = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
        for (v, n) in bg.iter_mut().zip([color.0, color.1, color.2]) {
            *v += (n as f32 - *v) * a;
        }
    }
}

/// `r` as a kurbo rectangle.
fn kurbo_rect(r: &doc4me_geom::Rect) -> kurbo::Rect {
    kurbo::Rect::new(r.x as f64, r.y as f64, r.right() as f64, r.bottom() as f64)
}

/// Writes the lines of `text` centred in the box `r` (drawn under `view`), at most 10 pt and shrunk
/// to fit; nothing when even 3 pt text wouldn't fit.
fn draw_box_label(ctx: &mut RenderContext, opts: &RenderOptions, view: Affine, r: &kurbo::Rect, text: &str) {
    let lines: Vec<_> = text
        .lines()
        .take(8)
        .map(|line| {
            let face = doc4me_fonts::word::resolve_for_text("Source Sans 3", line).face;
            let glyphs = doc4me_fonts::shape(&face, line, &[], |c| c);
            let width = glyphs.iter().map(|g| g.x_advance as f64).sum::<f64>() / face.upem.max(1.0);
            (face, glyphs, width)
        })
        .collect();
    let widest = lines.iter().map(|l| l.2).fold(0.0, f64::max);
    let n = lines.len() as f64;
    let pad = 4.0;
    let size = 10.0f64.min((r.width() - 2.0 * pad) / widest.max(1e-9)).min((r.height() - 2.0 * pad) / (1.4 * n).max(1e-9));
    if !(size.is_finite() && size >= 3.0) {
        return;
    }
    ctx.set_paint(color(opts.ink(Rgb(0x50, 0x50, 0x50)), 1.0));
    let db = FontDb::global();
    let top = r.center().y - 1.4 * size * n / 2.0;
    for (i, (face, glyphs, width)) in lines.iter().enumerate() {
        let k = size / face.upem.max(1.0);
        let baseline = top + 1.4 * size * (i as f64 + 0.75);
        let mut x = r.center().x - width * size / 2.0;
        for g in glyphs {
            ctx.set_transform(view * Affine::translate((x + g.x_offset as f64 * k, baseline - g.y_offset as f64 * k)) * Affine::scale(k));
            ctx.fill_path(&db.outline(face, g.gid));
            x += g.x_advance as f64 * k;
        }
    }
    ctx.set_transform(view);
}

/// One line of `text` in `face` at `size` points, black on white, in a `w`×`h` point raster at
/// `scale` pixels per point, starting `margin` points in with the baseline `margin` + the face's
/// ascent down: a font list entry. Outlines come straight from the face, not the shared outline
/// cache, so a face read just for the preview leaves nothing behind once dropped (#848).
pub fn render_text_line(face: &doc4me_fonts::FontFace, text: &str, size: f32, w: f32, h: f32, margin: f32, scale: f32) -> Rendered {
    let fin = |v: f32, d: f32| if v.is_finite() && v >= 0.0 { v } else { d };
    let (size, w, h, margin) = (fin(size, 12.0).min(1000.0) as f64, fin(w, 1.0), fin(h, 1.0), fin(margin, 0.0).min(1000.0) as f64);
    let scale = if scale.is_finite() && scale > 0.0 { scale.min(16.0) } else { 1.0 };
    let (w16, h16) = (((w * scale).ceil() as u32).clamp(1, MAX_SIDE) as u16, ((h * scale).ceil() as u32).clamp(1, MAX_SIDE) as u16);
    let mut ctx = RenderContext::new_with(w16, h16, vello_cpu::RenderSettings { num_threads: 0, ..Default::default() });
    ctx.set_transform(Affine::IDENTITY);
    ctx.set_paint(color(Rgb(255, 255, 255), 1.0));
    ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64));
    ctx.set_paint(color(Rgb(0, 0, 0), 1.0));
    let upem = if face.upem.is_finite() && face.upem > 0.0 { face.upem } else { 1000.0 };
    let k = size / upem;
    let view = Affine::scale(scale as f64);
    let ascent = if face.ascent.is_finite() { face.ascent.clamp(0.0, upem * 4.0) } else { upem * 0.8 };
    let baseline = margin + ascent * k;
    let mut x = margin;
    let colour = face.has_color_glyphs();
    for g in doc4me_fonts::shape(face, text, &[], |c| c) {
        let at = view * Affine::translate((x + g.x_offset as f64 * k, baseline - g.y_offset as f64 * k)) * Affine::scale(k);
        if colour && let Some(d) = color_glyph::drawable(face, g.gid, size * scale as f64, false) {
            color_glyph::draw(&mut ctx, &d, at, upem, color(Rgb(0, 0, 0), 1.0), 1.0);
            ctx.set_paint(color(Rgb(0, 0, 0), 1.0));
        } else {
            ctx.set_transform(at);
            ctx.fill_path(&face.glyph_outline(g.gid));
        }
        x += g.x_advance as f64 * k;
        if x > w as f64 {
            break;
        }
    }
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    Rendered { width: w16 as u32, height: h16 as u32, pixels }
}

/// A picture watermark: centred in the page's text area at [`WatermarkPicture::size_in`], pale
/// when washed out. Drawn like a picture in the text, so the same decoding limits apply.
fn draw_watermark_picture(
    ctx: &mut RenderContext,
    doc: &Document,
    view: Affine,
    page: &Page,
    pic: &doc4me_doc::WatermarkPicture,
    visible: &kurbo::Rect,
    opts: &RenderOptions,
) {
    if !doc.media.contains_key(&pic.media) {
        return;
    }
    let b = page.body;
    let (w, h) = pic.size_in(b.w, b.h);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    if !(cx.is_finite() && cy.is_finite()) {
        return;
    }
    let rect = doc4me_geom::Rect::new(cx - w / 2.0, cy - h / 2.0, w, h);
    let it = Draw::Image {
        rect,
        media: pic.media.clone(),
        crop: [0.0; 4],
        alpha: pic.alpha(),
        fx: Default::default(),
        alt: String::new(),
        decorative: true,
        link: None,
    };
    draw(ctx, doc, &it, view, visible, opts);
}

/// The secrecy and urgency stamps ([`doc4me_doc::OfficialMarks`]): bold red type in the
/// page's top and bottom margins, emboldened when the font has no bold face.
fn draw_official_marks(ctx: &mut RenderContext, view: Affine, page: &Page, marks: &doc4me_doc::OfficialMarks, opts: &RenderOptions) {
    use doc4me_doc::OfficialMarks;
    let b = page.body;
    for (text, place) in marks.marks() {
        let text: String = text.chars().take(40).collect();
        let face = doc4me_fonts::word::resolve_weight_for_text(OfficialMarks::FONT, &text, true).face;
        let glyphs = doc4me_fonts::shape(&face, &text, &[], |c| c);
        let upem = face.upem.max(1.0);
        let size = OfficialMarks::SIZE as f64;
        let k = size / upem;
        let width: f64 = glyphs.iter().map(|g| g.x_advance as f64).sum::<f64>() * k;
        if !width.is_finite() || width <= 0.0 {
            continue;
        }
        let (x0, y) = OfficialMarks::origin(place, width as f32, page.h.min(2000.0), (b.x, b.y, b.w, b.h));
        ctx.set_paint(color(opts.ink(OfficialMarks::COLOR), 1.0));
        let db = FontDb::global();
        let embolden = face.weight < 600.0;
        let mut x = x0 as f64;
        for g in &glyphs {
            let o = db.outline(&face, g.gid);
            let at = view * Affine::translate((x + g.x_offset as f64 * k, y as f64 - g.y_offset as f64 * k)) * Affine::scale(k);
            ctx.set_transform(at);
            ctx.fill_path(&o);
            if embolden {
                ctx.set_stroke(kurbo::Stroke::new(upem * 0.03));
                ctx.stroke_path(&o);
            }
            x += g.x_advance as f64 * k;
        }
    }
}

fn draw_watermark(ctx: &mut RenderContext, view: Affine, page: &Page, wm: &doc4me_doc::Watermark, opts: &RenderOptions) {
    let r = doc4me_fonts::word::resolve_for_text(&wm.font, &wm.text);
    let face = r.face;
    let glyphs = doc4me_fonts::shape(&face, &wm.text, &[], |c| c);
    let upem = face.upem.max(1.0);
    let raw_w: f64 = glyphs.iter().map(|g| g.x_advance as f64).sum::<f64>() / upem;
    if raw_w <= 0.0 {
        return;
    }
    // The document page, not a Print Markup area beside it. The text is stretched over its box:
    // its advance across the box, its em down it ([`stretched_baseline`](doc4me_fonts::word::stretched_baseline)); the box
    // is centred on the margins and, when diagonal, turned 45°.
    let pw = (page.w - page.markup.max(0.0)).max(1.0) as f64;
    let [bw, bh] = wm.frame(pw as f32, page.h).map(f64::from);
    let size = bh.min(2000.0);
    let k = size / upem;
    let stretch = bw / (raw_w * size);
    let foot = doc4me_fonts::word::stretched_baseline(&face, &glyphs);
    let angle = if wm.diagonal { -std::f64::consts::FRAC_PI_4 } else { 0.0 };
    let b = page.body;
    let (cx, cy) =
        if b.w > 0.0 && b.h > 0.0 { (f64::from(b.x + b.w / 2.0), f64::from(b.y + b.h / 2.0)) } else { (pw / 2.0, page.h.min(2000.0) as f64 / 2.0) };
    let base = Affine::translate((cx, cy))
        * Affine::rotate(angle)
        * Affine::translate((-bw / 2.0, bh / 2.0 - foot * bh))
        * Affine::scale_non_uniform(stretch, 1.0);
    ctx.set_paint(color(opts.ink(wm.color), if wm.semitransparent { 0.35 } else { 0.8 }));
    let db = FontDb::global();
    let mut x = 0.0;
    for g in &glyphs {
        let o = db.outline(&face, g.gid);
        let at = (x + f64::from(g.x_offset) * k, -f64::from(g.y_offset) * k);
        ctx.set_transform(view * base * Affine::translate(at) * Affine::scale(k));
        ctx.fill_path(&o);
        x += g.x_advance as f64 * k;
    }
}

/// Most pieces one dashed stroke may be cut into; past it the stroke is drawn solid. kurbo's dash
/// iterator makes no progress along a segment when a dash is too small next to it (it never ends),
/// and every piece is more stroke to build.
const MAX_DASH_PIECES: f64 = 100_000.0;

/// `dashes` to stroke a path at most `len` long with, or none (solid) when they can't be drawn: a
/// negative or non-finite length, a pattern that adds up to nothing, or more than
/// [`MAX_DASH_PIECES`] pieces along the path.
fn safe_dashes(dashes: impl IntoIterator<Item = f64>, len: f64) -> Vec<f64> {
    let d: Vec<f64> = dashes.into_iter().take(MAX_DASH_PIECES as usize + 1).collect();
    let period: f64 = d.iter().sum();
    let ok = d.iter().all(|v| v.is_finite() && *v >= 0.0) && period > 0.0 && period.is_finite() && len.is_finite();
    // Each repeat of the pattern is up to `d.len()` pieces; a partial repeat at each end counts too.
    if ok && (len / period + 2.0) * d.len() as f64 <= MAX_DASH_PIECES { d } else { Vec::new() }
}

/// An upper bound on `path`'s length: its control polygon's (a curve is no longer than it).
fn path_len_bound(path: &BezPath) -> f64 {
    let (mut len, mut at, mut start) = (0.0, kurbo::Point::ZERO, kurbo::Point::ZERO);
    for el in path.elements() {
        let pts: &[kurbo::Point] = match el {
            kurbo::PathEl::MoveTo(p) => {
                (at, start) = (*p, *p);
                continue;
            }
            kurbo::PathEl::LineTo(p) => std::slice::from_ref(p),
            kurbo::PathEl::QuadTo(a, b) => &[*a, *b],
            kurbo::PathEl::CurveTo(a, b, c) => &[*a, *b, *c],
            kurbo::PathEl::ClosePath => std::slice::from_ref(&start),
        };
        for p in pts {
            len += at.distance(*p);
            at = *p;
        }
    }
    len
}

/// Widest path drawn, in device pixels a side: 64 times the largest canvas. The rasteriser
/// flattens a curve into as many points as its size asks for, before clipping, so a path with
/// coordinates of 1e15 (file data) would take it forever or run out of memory; one this far past
/// every canvas shows nothing a real drawing would.
const MAX_PATH_PIXELS: f64 = 1_048_576.0;

/// Whether `path` under `view` is small enough to draw ([`MAX_PATH_PIXELS`]) and finite.
fn path_extent_ok(view: Affine, path: &BezPath) -> bool {
    let b = view.transform_rect_bbox(path.bounding_box());
    path.is_finite() && [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite() && v.abs() <= MAX_PATH_PIXELS)
}

/// Snap a horizontal or vertical rule to the device pixel grid so every border of one nominal
/// width covers the same number of pixels at any zoom (WordCraft #5967). Returns the stroke width
/// in device pixels and the offset, in points, that moves the line onto the snapped spot; `None`
/// for slanted lines or a view that rotates or skews.
fn snap_rule(view: Affine, raster: (u16, u16), (x0, y0, x1, y1): (f64, f64, f64, f64), width: f64) -> Option<(f64, (f64, f64))> {
    if !is_upright(view, raster) || !width.is_finite() {
        return None;
    }
    let [_, _, _, _, tx, ty] = view.as_coeffs();
    if y0 == y1 && x0 != x1 {
        let k = rule_scale(view, true);
        let (w_px, c) = snap_hairline(y0 * k + ty, width * k);
        Some((w_px, (0.0, (c - ty) / k - y0)))
    } else if x0 == x1 && y0 != y1 {
        let k = rule_scale(view, false);
        let (w_px, c) = snap_hairline(x0 * k + tx, width * k);
        Some((w_px, ((c - tx) / k - x0, 0.0)))
    } else {
        None
    }
}

/// Device pixels per point across a rule: down the page for a level rule, across it for an
/// upright one. An upright view ([`is_upright`]) may scale the two a little differently (a page
/// drawn smaller to stay under the pixel cap), and a rule's place and width are measured across it.
fn rule_scale(view: Affine, level: bool) -> f64 {
    let [across, _, _, down, ..] = view.as_coeffs();
    if level { down } else { across }
}

/// A line `width_px` wide centred at device coordinate `centre`, moved so both edges fall on whole
/// pixels. Returns the width, made a whole number of pixels (at least one), and the new centre.
fn snap_hairline(centre: f64, width_px: f64) -> (f64, f64) {
    let w = width_px.round().max(1.0);
    (w, (centre - w / 2.0).round() + w / 2.0)
}

/// Stroke the line from (`x0`, `y0`) to (`x1`, `y1`), moved by (`ox`, `oy`).
fn stroke_segment(ctx: &mut RenderContext, view: Affine, (x0, y0, x1, y1): (f64, f64, f64, f64), (ox, oy): (f64, f64)) {
    let mut p = BezPath::new();
    p.move_to((x0 + ox, y0 + oy));
    p.line_to((x1 + ox, y1 + oy));
    if path_extent_ok(view, &p) {
        ctx.stroke_path(&p);
    }
}

/// Does `view` map page points to device pixels without rotation, skew or mirroring, scaling both
/// axes alike? Only then do hinted outlines (made on the pixel grid) line up with the screen.
/// A page fitted into a whole number of pixels each way can differ from a uniformly scaled one by a
/// pixel on each axis. Allow those rounding errors in opposite directions, keeping the usual 0.2 %
/// for large pages and capping it at 2 % so a tiny crop cannot hide a real stretch.
fn is_upright(view: Affine, (w, h): (u16, u16)) -> bool {
    let [a, b, c, d, e, f] = view.as_coeffs();
    if ![a, b, c, d, e, f].iter().all(|v| v.is_finite()) || b != 0.0 || c != 0.0 || a <= 0.0 || d <= 0.0 {
        return false;
    }
    let rounding = a / f64::from(w.max(1)) + d / f64::from(h.max(1));
    (a - d).abs() <= rounding.clamp(a * 2e-3, a * 2e-2)
}

/// How far, in device pixels, macOS-style font smoothing pushes each side of a glyph outline out
/// at `ppem` device pixels per em. Values from Pathfinder (MIT/Apache-2.0), which measured them
/// against macOS: 1.21% of the pixel size horizontally and 1.25 times that vertically, each
/// capped at 0.3 px, and no darkening past 72 px per em. We stroke the outline, which grows it
/// evenly, so this is the mean of the two.
pub fn stem_darkening(ppem: f64) -> f64 {
    const FACTOR: [f64; 2] = [0.0121, 0.0121 * 1.25];
    const MAX_PX: f64 = 0.3;
    const MAX_PPEM: f64 = 72.0;
    if !ppem.is_finite() || ppem <= 0.0 || ppem > MAX_PPEM {
        return 0.0;
    }
    FACTOR.iter().map(|f| (ppem * f).min(MAX_PX)).sum::<f64>() / 2.0
}

/// A wavy line from `a` to `b` at height `y`; at most 20 000 units long, so a huge extent can't make it endless.
fn wave_path(a: f64, b: f64, y: f64, amp: f64) -> BezPath {
    let step = amp * 2.0;
    let mut p = BezPath::new();
    p.move_to((a, y));
    let mut x = a;
    let mut up = true;
    while x < b && x - a < 20_000.0 {
        let nx = (x + step).min(b);
        // Past about 1e16 a step no longer changes `x`: stop instead of pushing curves forever.
        if nx <= x {
            break;
        }
        p.quad_to(((x + nx) / 2.0, if up { y - amp } else { y + amp }), (nx, y));
        x = nx;
        up = !up;
    }
    p
}

fn draw_shifted(ctx: &mut RenderContext, doc: &Document, item: &Draw, view: Affine, visible: &kurbo::Rect, opts: &RenderOptions, shift: f64) {
    match item {
        Draw::Figure { draws, .. } => {
            for item in draws {
                draw_shifted(ctx, doc, item, view, visible, opts, shift);
            }
        }
        Draw::Glyphs { .. } => draw(ctx, doc, item, Affine::translate((shift, 0.0)) * view, visible, opts),
        _ => draw(ctx, doc, item, view, visible, opts),
    }
}

fn draw(ctx: &mut RenderContext, doc: &Document, it: &Draw, view: Affine, visible: &kurbo::Rect, opts: &RenderOptions) {
    match it {
        Draw::Figure { draws, .. } => {
            for d in draws {
                draw(ctx, doc, d, view, visible, opts);
            }
        }
        Draw::Fill { rect, color: c, alpha, text_bg } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            if !r.overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            ctx.set_paint(color(if *text_bg { opts.ink_bg(*c) } else { opts.ink(*c) }, *alpha));
            ctx.fill_rect(&r);
        }
        Draw::Line { x0, y0, x1, y1, width, color: c, stroke, alpha, text_bg } => {
            ctx.set_transform(view);
            ctx.set_paint(color(opts.ink_text(*c, *text_bg), *alpha));
            let w = f64::from(*width);
            let (x0, y0, x1, y1) = (f64::from(*x0), f64::from(*y0), f64::from(*x1), f64::from(*y1));
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len = dx.hypot(dy);
            // Flat ends, like the PDF export and Word: a round cap sticks half the width out past
            // every end, over the neighbouring border at a table's corners. Wavy underlines keep
            // round ends, as the PDF draws them.
            let mut st = kurbo::Stroke::new(w).with_caps(kurbo::Cap::Butt);
            if let Some(d) = stroke.dashes() {
                st = st.with_dashes(0.0, safe_dashes(d.iter().map(|k| f64::from(*k) * w), len));
            }
            let len = len.max(1e-3);
            let (nx, ny) = (-dy / len, dx / len);
            match stroke {
                Stroke::Wave => {
                    let amp = (w * 1.2).max(0.8);
                    let p = Affine::new([dx / len, dy / len, nx, ny, x0, y0]) * wave_path(0.0, len, 0.0, amp);
                    if path_extent_ok(view, &p) {
                        ctx.set_stroke(kurbo::Stroke::new(w * 0.8));
                        ctx.stroke_path(&p);
                    }
                }
                Stroke::Double | Stroke::Triple => {
                    ctx.set_stroke(kurbo::Stroke::new(w * 0.6).with_caps(kurbo::Cap::Butt));
                    // Three lines are as far apart as a double's two.
                    let (gap, offsets): (f64, &[f64]) =
                        if *stroke == Stroke::Triple { (w * 1.8, &[-1.0, 0.0, 1.0]) } else { (w * 0.9, &[-1.0, 1.0]) };
                    for k in offsets {
                        stroke_segment(ctx, view, (x0, y0, x1, y1), (nx * gap * k, ny * gap * k));
                    }
                }
                _ => {
                    let (st, off) = match snap_rule(view, (ctx.width(), ctx.height()), (x0, y0, x1, y1), w) {
                        // The width is across the rule: in points by the scale that way.
                        Some((w_px, off)) => (kurbo::Stroke { width: w_px / rule_scale(view, y0 == y1), ..st }, off),
                        None => (st, (0.0, 0.0)),
                    };
                    ctx.set_stroke(st);
                    stroke_segment(ctx, view, (x0, y0, x1, y1), off);
                }
            }
        }
        Draw::Glyphs { face, size, glyphs, color: c, alpha, synth_bold, synth_italic, x_scale, text_bg, .. } => {
            // Invisible glyphs (WordArt letters are drawn from their outlines) carry text only.
            if *alpha <= 0.0 {
                return;
            }
            let db = FontDb::global();
            let k = *size as f64 / face.upem.max(1.0);
            let ink = opts.ink_text(*c, *text_bg);
            ctx.set_paint(color(ink, *alpha));
            let skew = if *synth_italic { Affine::new([1.0, 0.0, -0.21, 1.0, 0.0, 0.0]) } else { Affine::IDENTITY };
            // Scaled letters (`w:w`): each glyph stretched across from its pen position.
            let sx = if x_scale.is_finite() && *x_scale > 0.0 { f64::from(*x_scale) } else { 1.0 };
            let skew = Affine::scale_non_uniform(sx, 1.0) * skew;
            // Outline strokes, in font units: synthetic bold, then on-screen stem darkening (a
            // stroke grows the outline by half its width on each side). Darkening is skipped for
            // translucent text, where the stroke overlapping the fill would show as a darker rim.
            let px_per_pt = view.determinant().abs().sqrt();
            let darken_px = if opts.text_darkening && *alpha >= 1.0 { stem_darkening(*size as f64 * px_per_pt) } else { 0.0 };
            let darken = if darken_px > 0.0 && k * px_per_pt > 0.0 { 2.0 * darken_px / (k * px_per_pt) } else { 0.0 };
            let outline_stroke = if *synth_bold { face.upem * 0.03 } else { 0.0 } + darken;
            let join = if darken > 0.0 { kurbo::Join::Round } else { kurbo::Join::Miter };
            // Emoji and other colour glyphs are drawn from the font's colour data.
            let colour = face.has_color_glyphs();
            // Hinted outlines are in device pixels and a snapped baseline is a row of them: only
            // for an upright, evenly scaled view, where the pixel grid lines up with the glyphs.
            let upright = is_upright(view, (ctx.width(), ctx.height()));
            let hint_ppem = (opts.hinting && !colour && upright).then_some((f64::from(*size) * px_per_pt) as f32);
            // One lift for the whole run, from its first glyph: marks above and below letters (Thai
            // vowels and tone marks) keep their exact distance from the letter.
            let base = glyphs.first().map(|(_, x, y)| (view * kurbo::Point::new(f64::from(*x), f64::from(*y))).y).filter(|y| y.is_finite());
            let lift = base.filter(|_| upright && (opts.baseline_snap || hint_ppem.is_some())).map_or(0.0, |y| y.round() - y);
            for (gid, x, y) in glyphs {
                let (gx, gy) = (*x as f64, *y as f64);
                // Written so a NaN position is skipped too.
                let near = gx >= visible.x0 - 100.0 && gx <= visible.x1 && gy >= visible.y0 && gy <= visible.y1 + 200.0;
                if !near {
                    continue;
                }
                if colour && let Some(d) = color_glyph::drawable(face, *gid, *size as f64 * px_per_pt, true) {
                    let at = view * Affine::translate((gx, gy)) * skew * Affine::scale(k);
                    color_glyph::draw(ctx, &d, at, face.upem, color(ink, 1.0), *alpha);
                    ctx.set_paint(color(ink, *alpha));
                    continue;
                }
                let pen = view * kurbo::Point::new(gx, gy);
                let hinted = hint_ppem.filter(|_| pen.is_finite()).and_then(|p| db.hinted_outline(face, *gid, p));
                let (o, at) = match hinted {
                    // The baseline on a whole pixel, as the hinting assumes.
                    Some(o) => {
                        // The outline strokes in device pixels.
                        ctx.set_stroke(kurbo::Stroke::new(outline_stroke * k * px_per_pt).with_join(join));
                        (o, Affine::translate((pen.x, pen.y + lift)) * skew)
                    }
                    None => {
                        ctx.set_stroke(kurbo::Stroke::new(outline_stroke).with_join(join));
                        (db.outline(face, *gid), Affine::translate((0.0, lift)) * view * Affine::translate((gx, gy)) * skew * Affine::scale(k))
                    }
                };
                if o.elements().is_empty() {
                    continue;
                }
                ctx.set_transform(at);
                ctx.fill_path(&o);
                if outline_stroke > 0.0 {
                    ctx.stroke_path(&o);
                }
            }
        }
        Draw::Mark { x, baseline, size, ch, color: mark, font } => {
            let own = font.filter(|f| f.face.glyph_for(*ch) != 0);
            let (bold, italic) = own.map_or((false, false), |f| (f.synth_bold, f.synth_italic));
            let face = own.map_or_else(|| doc4me_fonts::word::resolve("Source Sans 3", false, false).face, |f| f.face);
            let gid = face.glyph_for(*ch);
            let face = if gid == 0 {
                match FontDb::global().fallback_for(*ch, face.id()) {
                    Some(f) => doc4me_fonts::FaceRef::of(&f),
                    None => return,
                }
            } else {
                face
            };
            let gid = face.glyph_for(*ch);
            let o = FontDb::global().outline(&face, gid);
            let k = *size as f64 / face.upem.max(1.0);
            ctx.set_paint(color(opts.ink(mark.unwrap_or(opts.mark_color)), 0.9));
            let skew = if italic { Affine::new([1.0, 0.0, -0.21, 1.0, 0.0, 0.0]) } else { Affine::IDENTITY };
            ctx.set_transform(view * Affine::translate((*x as f64, *baseline as f64)) * Affine::scale(k) * skew);
            ctx.fill_path(&o);
            if bold {
                ctx.set_stroke(kurbo::Stroke::new(face.upem * 0.03).with_join(kurbo::Join::Miter));
                ctx.stroke_path(&o);
            }
        }
        Draw::MarkText { x, baseline, size, text } => {
            let base_face = doc4me_fonts::word::resolve("Source Sans 3", false, false).face;
            ctx.set_paint(color(opts.ink(opts.mark_color), 0.9));
            let mut gx = *x as f64;
            for ch in text.chars() {
                let mut face = base_face;
                if face.glyph_for(ch) == 0
                    && let Some(f) = FontDb::global().fallback_for(ch, face.id())
                {
                    face = doc4me_fonts::FaceRef::of(&f);
                }
                let gid = face.glyph_for(ch);
                let k = *size as f64 / face.upem.max(1.0);
                let o = FontDb::global().outline(&face, gid);
                ctx.set_transform(view * Affine::translate((gx, *baseline as f64)) * Affine::scale(k));
                ctx.fill_path(&o);
                gx += face.advance(gid) * k;
            }
        }
        Draw::Image { rect, media, crop, alpha, fx, .. } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            if !r.overlaps(*visible) {
                return;
            }
            if let Some(v) = vector_for(doc, media) {
                draw_vector(ctx, &v, &r, crop, *alpha, view);
                return;
            }
            let pm = match pixmap_for(doc, media, *fx, media::picture_need(&r, *crop, view)) {
                Ok(pm) => pm,
                Err(refusal) => {
                    ctx.set_transform(view);
                    ctx.set_paint(color(opts.ink(Rgb(0xD0, 0xD0, 0xD0)), 1.0));
                    ctx.fill_rect(&r);
                    // Say why when the picture is fine but too large to decode (WordCraft #5637).
                    if let (doc4me_geom::picture::Refusal::TooLarge { width, height }, Some(note)) = (refusal, &opts.too_large_note) {
                        draw_box_label(ctx, opts, view, &r, &format!("{}\n{width} × {height}\n{}", note.0, note.1));
                    }
                    return;
                }
            };
            // Samples of the picture's own extent: a partial last sample covers less than a full one.
            let (pw, ph) = pm.extent();
            let [cl, ct, vis_w, vis_h] = doc4me_layout::crop_window(*crop);
            let sx = r.width() / (pw * vis_w);
            let sy = r.height() / (ph * vis_h);
            ctx.set_transform(view);
            // vello_cpu panics on image paints with sampler alpha != 1, so fade through a layer.
            let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
            let faded = alpha < 1.0;
            if faded {
                ctx.push_opacity_layer(alpha);
            }
            ctx.set_paint(vello_cpu::Image {
                image: vello_cpu::ImageSource::Pixmap(Arc::clone(&pm.pixmap)),
                sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium),
            });
            ctx.set_paint_transform(Affine::translate((r.x0 - cl * pw * sx, r.y0 - ct * ph * sy)) * Affine::scale_non_uniform(sx, sy));
            ctx.fill_rect(&r);
            ctx.reset_paint_transform();
            if faded {
                ctx.pop_layer();
            }
        }
        Draw::Path { segs, fill, stroke, stroke_width, look } => {
            let path = doc4me_layout::display::seg_path(segs);
            if path.elements().is_empty() || !path_extent_ok(view, &path) {
                return;
            }
            ctx.set_transform(view);
            if let Some(f) = fill {
                set_paint(ctx, &look.fill_paint(*f), opts);
                ctx.fill_path(&path);
            }
            if let Some(s) = stroke {
                // Width 0 (or none) is a hairline.
                let w = if stroke_width.is_finite() && *stroke_width > 0.0 { stroke_width.clamp(0.25, 200.0) } else { 0.75 };
                ctx.set_paint(color(opts.ink(*s), look.stroke_alpha));
                ctx.set_stroke(dashed(kurbo::Stroke::new(w as f64), w, look, &path));
                ctx.stroke_path(&path);
            }
        }
        Draw::Art { path, fx, color: c, alpha } => {
            let Some(b) = doc4me_layout::wordart::path_box(path) else { return };
            if !b.inflate(200.0, 200.0).overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            for l in doc4me_layout::wordart::art_layers(path, fx, *c, *alpha) {
                match &l.paint {
                    ArtPaint::Solid(c, a) => ctx.set_paint(color(opts.ink(*c), *a)),
                    ArtPaint::Linear { p0, p1, stops } => {
                        let stops: Vec<peniko::ColorStop> =
                            stops.iter().map(|(o, c, a)| peniko::ColorStop::from((o.clamp(0.0, 1.0), color(opts.ink(*c), *a)))).collect();
                        let g = peniko::Gradient::new_linear((f64::from(p0.0), f64::from(p0.1)), (f64::from(p1.0), f64::from(p1.1)))
                            .with_stops(stops.as_slice());
                        ctx.set_paint(g);
                    }
                }
                match l.stroke {
                    Some(w) => {
                        ctx.set_stroke(kurbo::Stroke::new(f64::from(w.clamp(0.1, 400.0))).with_join(kurbo::Join::Round));
                        ctx.stroke_path(&l.path);
                    }
                    None => ctx.fill_path(&l.path),
                }
            }
        }
        Draw::Ink { pts, color: c, width, alpha } => {
            let Some(path) = ink_path(pts) else { return };
            if !path.bounding_box().inflate(*width as f64, *width as f64).overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            ctx.set_paint(color(opts.ink(*c), *alpha));
            let w = if width.is_finite() { width.clamp(0.25, 200.0) } else { 1.0 };
            ctx.set_stroke(kurbo::Stroke::new(w as f64).with_caps(kurbo::Cap::Round).with_join(kurbo::Join::Round));
            ctx.stroke_path(&path);
        }
        Draw::Shape { rect, kind, fill, stroke, stroke_width, effects, corner, look } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            let form = look.form(*corner);
            let path = shape_path_in(*kind, r, form);
            if !path_extent_ok(view, &path) {
                return;
            }
            ctx.set_transform(view);
            let fx = effects.sanitized();
            let can_fill = *kind != ShapeKind::Line && fill.is_some();
            if !fx.is_empty() && (can_fill || stroke.is_some()) {
                let sw = if stroke_width.is_finite() { stroke_width.clamp(0.25, 200.0) as f64 } else { 0.75 };
                // The shape's silhouette grown by `g` points and moved by `d`, in the current paint.
                let silhouette = |ctx: &mut RenderContext, g: f32, d: kurbo::Vec2| {
                    let g = g as f64;
                    if can_fill {
                        let grow = g + if stroke.is_some() { sw / 2.0 } else { 0.0 };
                        let rr = r.inflate(grow, grow) + d;
                        if rr.width() > 0.0 && rr.height() > 0.0 {
                            ctx.fill_path(&shape_path_in(*kind, rr, form));
                        }
                    } else if sw + 2.0 * g > 0.05 {
                        ctx.set_stroke(kurbo::Stroke::new(sw + 2.0 * g));
                        ctx.stroke_path(&shape_path_in(*kind, r + d, form));
                    }
                };
                if let Some(sh) = fx.shadow {
                    let (dx, dy) = sh.offset();
                    for (g, a) in doc4me_doc::effects::bands(-sh.blur / 2.0, sh.blur / 2.0, sh.opacity()) {
                        ctx.set_paint(color(opts.ink(sh.color), a));
                        silhouette(ctx, g, kurbo::Vec2::new(dx as f64, dy as f64));
                    }
                }
                if let Some(gl) = fx.glow {
                    for (g, a) in doc4me_doc::effects::bands(0.0, gl.size, gl.opacity()) {
                        ctx.set_paint(color(opts.ink(gl.color), a));
                        silhouette(ctx, g, kurbo::Vec2::ZERO);
                    }
                }
            }
            // Soft edges: the fill fades out toward the outline (which fades with it).
            if let (Some(rad), Some(f), true) = (fx.soft_edge, fill, can_fill) {
                let rad = rad.min(rect.w.min(rect.h) / 2.0).max(0.0);
                for (g, p) in look.fill_paint(*f).soft_bands(rad) {
                    let rr = r.inflate(g as f64, g as f64);
                    if rr.width() > 0.0 && rr.height() > 0.0 {
                        set_paint(ctx, &p, opts);
                        ctx.fill_path(&shape_path_in(*kind, rr, form));
                    }
                }
                return;
            }
            if let ShapeKind::Preset(id) = kind {
                draw_preset(ctx, *id, r, (*fill, *stroke, *stroke_width), look, opts);
                return;
            }
            if let Some(f) = fill {
                set_paint(ctx, &look.fill_paint(*f), opts);
                ctx.fill_path(&path);
            }
            if let Some(s) = stroke {
                let width = if stroke_width.is_finite() { stroke_width.clamp(0.25, 200.0) } else { 0.75 };
                ctx.set_paint(color(opts.ink(*s), look.stroke_alpha));
                ctx.set_stroke(dashed(kurbo::Stroke::new(width as f64), width, look, &path));
                ctx.stroke_path(&path);
            }
        }
        Draw::Clip { rect, items } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            if !r.is_finite() || !r.overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            ctx.push_clip_layer(&r.to_path(0.1));
            let local = r.intersect(*visible);
            for it in items {
                draw(ctx, doc, it, view, &local, opts);
            }
            ctx.pop_layer();
        }
        Draw::Turned { x, y, turn, items } => {
            let m = Affine::new(Draw::turn_matrix(*turn, *x, *y).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                draw(ctx, doc, it, view * m, &local, opts);
            }
        }
        Draw::Rotated { cx, cy, spin, items } => {
            let m = Affine::new(spin.matrix(*cx, *cy).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                draw(ctx, doc, it, view * m, &local, opts);
            }
        }
    }
}

/// The line through an ink stroke's points (finite ones only); a single point is a dot.
fn ink_path(pts: &[(f32, f32)]) -> Option<BezPath> {
    let mut p = BezPath::new();
    let mut last = None;
    for &(x, y) in pts.iter().filter(|(x, y)| x.is_finite() && y.is_finite() && x.abs() < 1e6 && y.abs() < 1e6) {
        let pt = (x as f64, y as f64);
        if last.is_none() {
            p.move_to(pt);
        } else {
            p.line_to(pt);
        }
        last = Some(pt);
    }
    // Only sanitized points reach the path: a tap is drawn at the one usable point.
    let only = last?;
    if p.elements().len() == 1 {
        // A tap: a zero-length line, which round caps draw as a dot.
        p.line_to(only);
    }
    Some(p)
}

/// A standard shape face by face: its fills, each with the shading the standard gives it, then the
/// outlines over them.
fn draw_preset(
    ctx: &mut RenderContext,
    id: doc4me_doc::preset::PresetId,
    r: kurbo::Rect,
    (fill, stroke, stroke_width): (Option<Rgb>, Option<Rgb>, f32),
    look: &doc4me_layout::display::ShapeLook,
    opts: &RenderOptions,
) {
    let to = Affine::translate((r.x0, r.y0));
    let width = if stroke_width.is_finite() { stroke_width.clamp(0.25, 200.0) } else { 0.75 };
    for face in id.faces(r.width(), r.height(), &look.adjust) {
        let path = to * face.path;
        if let (Some(f), true) = (fill, face.fill) {
            ctx.set_fill_rule(if face.even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
            set_paint(ctx, &look.fill_paint(f), opts);
            ctx.fill_path(&path);
            if face.shade != 0.0 {
                let over = if face.shade > 0.0 { Rgb::WHITE } else { Rgb::BLACK };
                ctx.set_paint(color(opts.ink(over), face.shade.abs() * look.fill_alpha));
                ctx.fill_path(&path);
            }
            ctx.set_fill_rule(peniko::Fill::NonZero);
        }
        if let (Some(s), true) = (stroke, face.stroke) {
            ctx.set_paint(color(opts.ink(s), look.stroke_alpha));
            ctx.set_stroke(dashed(kurbo::Stroke::new(width as f64), width, look, &path));
            ctx.stroke_path(&path);
        }
    }
}

/// Outline of a basic shape in a rectangle.
pub fn shape_path(kind: ShapeKind, r: kurbo::Rect) -> BezPath {
    shape_path_in(kind, r, Form::default())
}

/// `stroke` with a shape outline's caps and dashes, to go along `path`.
fn dashed(stroke: kurbo::Stroke, width: f32, look: &doc4me_layout::display::ShapeLook, path: &BezPath) -> kurbo::Stroke {
    use doc4me_doc::connector::LineCap;
    let stroke = stroke.with_caps(match look.cap {
        LineCap::Flat => kurbo::Cap::Butt,
        LineCap::Square => kurbo::Cap::Square,
        LineCap::Round => kurbo::Cap::Round,
    });
    let lengths = look.dash.lengths(width, look.cap);
    if lengths.is_empty() { stroke } else { stroke.with_dashes(0.0, safe_dashes(lengths.into_iter().map(f64::from), path_len_bound(path))) }
}

/// [`shape_path`] with the shape's rounded corner and adjust values.
fn shape_path_in(kind: ShapeKind, r: kurbo::Rect, form: Form<'_>) -> BezPath {
    let corner = form.corner;
    let (cx, cy) = (r.center().x, r.center().y);
    let poly = |pts: &[(f64, f64)]| {
        let mut p = BezPath::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            if i == 0 {
                p.move_to((*x, *y));
            } else {
                p.line_to((*x, *y));
            }
        }
        p.close_path();
        p
    };
    match kind {
        // A freeform is drawn from its own paths; without them, its frame.
        ShapeKind::Rectangle | ShapeKind::TextBox | ShapeKind::Freeform => r.to_path(0.1),
        ShapeKind::RoundedRectangle => {
            let radius = doc4me_doc::connector::corner_radius(corner, r.width() as f32, r.height() as f32);
            kurbo::RoundedRect::from_rect(r, radius as f64).to_path(0.1)
        }
        ShapeKind::Ellipse => kurbo::Ellipse::from_rect(r).to_path(0.1),
        ShapeKind::FlowchartOr => {
            let mut p = kurbo::Ellipse::from_rect(r).to_path(0.1);
            p.move_to((r.x0, cy));
            p.line_to((r.x1, cy));
            p.move_to((cx, r.y0));
            p.line_to((cx, r.y1));
            p
        }
        ShapeKind::Triangle => poly(&[(cx, r.y0), (r.x1, r.y1), (r.x0, r.y1)]),
        ShapeKind::RightTriangle => poly(&[(r.x0, r.y0), (r.x1, r.y1), (r.x0, r.y1)]),
        ShapeKind::Diamond => poly(&[(cx, r.y0), (r.x1, cy), (cx, r.y1), (r.x0, cy)]),
        // DrawingML's `line`: top-left to bottom-right (flips give the other directions).
        ShapeKind::Line => {
            let mut p = BezPath::new();
            p.move_to((r.x0, r.y0));
            p.line_to((r.x1, r.y1));
            p
        }
        // Connectors are drawn as paths (`Draw::Path`); this is their frame's diagonal.
        ShapeKind::StraightConnector | ShapeKind::ElbowConnector | ShapeKind::CurvedConnector => {
            let mut p = BezPath::new();
            p.move_to((r.x0, r.y0));
            p.line_to((r.x1, r.y1));
            p
        }
        ShapeKind::Arrow | ShapeKind::ArrowLeft | ShapeKind::ArrowUp | ShapeKind::ArrowDown => {
            let (w, h) = (r.width(), r.height());
            let pts: Vec<(f64, f64)> = doc4me_doc::wrap::arrow_outline(kind, w as f32, h as f32)
                .iter()
                .map(|&(u, v)| (r.x0 + f64::from(u) * w, r.y0 + f64::from(v) * h))
                .collect();
            poly(&pts)
        }
        ShapeKind::Star => {
            let mut pts = Vec::new();
            for i in 0..10 {
                let a = std::f64::consts::PI * (i as f64) / 5.0 - std::f64::consts::FRAC_PI_2;
                let rad = if i % 2 == 0 { 1.0 } else { 0.4 };
                pts.push((cx + a.cos() * r.width() / 2.0 * rad, cy + a.sin() * r.height() / 2.0 * rad));
            }
            poly(&pts)
        }
        ShapeKind::Heart => {
            let (w, h) = (r.width(), r.height());
            let mut p = BezPath::new();
            p.move_to((cx, r.y0 + h * 0.3));
            p.curve_to((cx, r.y0), (r.x0, r.y0), (r.x0, r.y0 + h * 0.3));
            p.curve_to((r.x0, r.y0 + h * 0.6), (cx - w * 0.1, r.y0 + h * 0.75), (cx, r.y1));
            p.curve_to((cx + w * 0.1, r.y0 + h * 0.75), (r.x1, r.y0 + h * 0.6), (r.x1, r.y0 + h * 0.3));
            p.curve_to((r.x1, r.y0), (cx, r.y0), (cx, r.y0 + h * 0.3));
            p.close_path();
            p
        }
        ShapeKind::Preset(id) => {
            let mut p = BezPath::new();
            let faces = id.faces(r.width(), r.height(), form.adjust);
            let filled = faces.iter().any(|f| f.fill);
            for f in faces.iter().filter(|f| f.fill || !filled) {
                p.extend(f.path.iter());
            }
            p.apply_affine(Affine::translate((r.x0, r.y0)));
            p
        }
        // The outer rectangle, and the hole wound the other way: a hole under either fill rule.
        ShapeKind::Frame => {
            let mut p = r.to_path(0.1);
            let t = f64::from(doc4me_doc::connector::frame_width(corner, r.width() as f32, r.height() as f32));
            let i = r.inset(-t);
            if i.width() > 0.0 && i.height() > 0.0 {
                p.move_to((i.x0, i.y0));
                p.line_to((i.x0, i.y1));
                p.line_to((i.x1, i.y1));
                p.line_to((i.x1, i.y0));
                p.close_path();
            }
            p
        }
    }
}

/// Render the page area (`x`, `y`, `w`×`h` points) at `scale` px/pt — for previews and thumbnails.
pub fn render_area(doc: &Document, page: &Page, x: f32, y: f32, w: f32, h: f32, scale: f32, opts: &RenderOptions) -> Rendered {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let pw = ((w * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let ph = ((h * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let view = Affine::scale(scale as f64) * Affine::translate((-x as f64, -y as f64));
    render_region(doc, page, pw, ph, view, opts)
}

/// Draw `items` (page points) alone, on nothing, over the page `area` (points) at `scale` px/pt:
/// no paper, no watermark. The picture of a chart for formats that can't write one.
pub fn render_items(doc: &Document, items: &[Draw], area: doc4me_geom::Rect, scale: f32, opts: &RenderOptions) -> Rendered {
    let doc4me_geom::Rect { x, y, w, h } = area;
    let scale = page_scale(scale);
    let (pw, ph) = (((w * scale).ceil() as u32).clamp(1, MAX_SIDE), ((h * scale).ceil() as u32).clamp(1, MAX_SIDE));
    let (cw, ch) = doc4me_geom::fit_pixels(pw, ph, doc4me_geom::MAX_RASTER_PIXELS);
    let (w16, h16) = (cw as u16, ch as u16);
    let view = Affine::scale_non_uniform(cw as f64 / pw as f64, ch as f64 / ph as f64)
        * Affine::scale(scale as f64)
        * Affine::translate((-x as f64, -y as f64));
    let mut ctx = RenderContext::new_with(w16, h16, vello_cpu::RenderSettings { num_threads: 0, ..Default::default() });
    let visible = view.inverse().transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64)).inflate(40.0, 40.0);
    for it in items {
        draw(&mut ctx, doc, it, view, &visible, opts);
    }
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    Rendered { width: w16 as u32, height: h16 as u32, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_layout::display::page_display;
    use doc4me_layout::{LayoutCache, LayoutOptions, layout};

    /// Thai fonts leave half an em under the line, which put a watermark's letters over the top of
    /// its box: to the left of the middle, and off the paper when the text was short.
    #[test]
    fn a_short_watermark_is_in_the_middle_of_the_page() {
        for (text, font, diagonal) in [
            ("ร่าง", "Sarabun", true),
            ("ลับ", "TH Sarabun New", true),
            ("ร่าง", "Sarabun", false),
            ("IT", "Sarabun", true),
            ("DRAFT", "Calibri", true),
            ("DRAFT", "Calibri", false),
        ] {
            let mut d = Document::new();
            d.settings.watermark = Some(doc4me_doc::Watermark { text: text.into(), font: font.into(), diagonal, ..Default::default() });
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let r = render_page(&d, &l.pages[0], 0.5, &RenderOptions::default());
            let (w, h) = (r.width as usize, r.height as usize);
            let inked: Vec<(usize, usize)> = (0..w * h).filter(|i| r.pixels[i * 4] < 250).map(|i| (i % w, i / w)).collect();
            let span = |v: fn(&(usize, usize)) -> usize| (inked.iter().map(v).min().unwrap(), inked.iter().map(v).max().unwrap());
            let (x, y) = (span(|p| p.0), span(|p| p.1));
            assert!(x.0 > 0 && y.0 > 0 && x.1 + 1 < w && y.1 + 1 < h, "{text} {font}: runs off the page {x:?} {y:?}");
            for ((a, b), side) in [(x, w), (y, h)] {
                let middle = (a + b) as f64 / 2.0 / side as f64;
                assert!((middle - 0.5).abs() < 0.07, "{text} {font} diagonal {diagonal}: middle at {middle}");
            }
        }
    }

    #[test]
    fn table_border_patterns_are_distinct_in_both_directions() {
        use doc4me_doc::props::{Border, BorderStyle, Borders};
        use doc4me_doc::{Block, Table};
        let mut images = std::collections::BTreeSet::new();
        for style in [
            BorderStyle::Single,
            BorderStyle::Double,
            BorderStyle::Dotted,
            BorderStyle::Dashed,
            BorderStyle::Thick,
            BorderStyle::Triple,
            BorderStyle::DotDash,
            BorderStyle::Wave,
        ] {
            let mut d = Document::new();
            let mut t = Table::new(1, 1, 100.0);
            t.rows[0].props.height = Some(100.0);
            t.props.borders = Some(Borders::all(Border { style, width: 0.75, color: Some(Rgb(0, 0, 0)), space: 0.0 }));
            d.body.insert(0, Arc::new(Block::Table(t)));
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let r = l.pages[0]
                .items
                .iter()
                .find_map(|it| match it {
                    doc4me_layout::Placed::Cell { rect, .. } => Some(*rect),
                    _ => None,
                })
                .unwrap();
            let image = render_area(&d, &l.pages[0], r.x - 5.0, r.y - 5.0, 110.0, 110.0, 8.0, &RenderOptions::default());
            assert!(images.insert(image.to_png()), "{style:?} duplicates another border pattern");
            if matches!(style, BorderStyle::Double | BorderStyle::Triple) {
                let count = |horizontal: bool| {
                    let mut bands = 0;
                    let mut previous = false;
                    for n in 16..64 {
                        let (x, y) = if horizontal { (400, n) } else { (n, 400) };
                        let ink = image.pixel(x, y)[0] < 128;
                        if ink && !previous {
                            bands += 1;
                        }
                        previous = ink;
                    }
                    bands
                };
                let expected = if style == BorderStyle::Double { 2 } else { 3 };
                assert_eq!(count(true), expected, "horizontal {style:?}");
                assert_eq!(count(false), expected, "vertical {style:?}");
            }
        }
    }

    #[test]
    fn renders_text_dark_pixels() {
        let d = Document::from_text("Hello Doc4Me");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
        assert_eq!((img.width, img.height), (612, 792));
        // Somewhere in the first text line there are dark pixels; the margins are white.
        let dark = (72..300).flat_map(|x| (72..100).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] < 128).count();
        assert!(dark > 30, "dark {dark}");
        assert_eq!(img.pixel(5, 5), [255, 255, 255, 255]);
        assert!(!img.to_png().is_empty());
    }

    /// An area of a page renders the same pixels the whole page has there (the screen redraws only
    /// the lines an edit changed).
    #[test]
    fn page_area_matches_the_whole_page() {
        let d = Document::from_text("Hello Doc4Me, a line of text\nAnd a second paragraph that runs on a little");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let scale = 1.37;
        let whole = render_page(&d, &l.pages[0], scale, &RenderOptions::default());
        assert_eq!(page_size_px(&l.pages[0], scale), (whole.width, whole.height));
        let (x, y, w, h) = (61, 87, 400, 63);
        let part = render_page_area(&d, &l.pages[0], scale, x, y, w, h, &RenderOptions::default());
        assert_eq!((part.width, part.height), (w, h));
        let mut ink = 0;
        for py in 0..h {
            for px in 0..w {
                let (a, b) = (part.pixel(px, py), whole.pixel(px + x, py + y));
                let diff = a.iter().zip(b).map(|(p, q)| p.abs_diff(q)).max().unwrap_or(0);
                assert!(diff <= 2, "pixel {px},{py}: {a:?} vs {b:?}");
                ink += usize::from(a[0] < 128);
            }
        }
        assert!(ink > 50, "the area has text in it ({ink})");
    }

    /// Table Layout › Text Direction (#226): a turned cell's text is painted running down the
    /// cell, not across it.
    #[test]
    fn turned_cell_text_is_painted_turned() {
        use doc4me_doc::props::TextDirection;
        let ink = |dir: TextDirection| {
            // Empty paragraphs keep "after" below the window checked for ink.
            let mut d = Document::from_text("before\n\n\n\nafter");
            let mut t = doc4me_doc::Table::new(1, 2, 400.0);
            t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("WWWWWWWWWWWW", Default::default()))];
            t.rows[0].cells[0].props.text_direction = dir;
            d.insert_block(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            // Dark pixels inside the first cell (x 72..272, clear of its borders), well below
            // the first text line.
            (80..264).flat_map(|x| (140..190).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] < 128).count()
        };
        assert_eq!(ink(TextDirection::Horizontal), 0, "horizontal text stays in its line");
        assert!(ink(TextDirection::Down) > 30, "down");
        assert!(ink(TextDirection::Up) > 30, "up");
    }

    /// Shape Effects (#275): an outer shadow paints dark pixels beside the shape on the side it is
    /// cast to, and none on the other; a glow surrounds it.
    #[test]
    fn shape_shadow_is_cast_offset_from_the_shape() {
        use doc4me_doc::effects::{Glow, Shadow, ShapeEffects};
        use doc4me_doc::para::InlineObject;
        let draw = |effects: ShapeEffects| {
            let mut d = Document::from_text("");
            let shape = InlineObject::Shape {
                kind: ShapeKind::Rectangle,
                w: 100.0,
                h: 60.0,
                fill: Some(Rgb(0, 0, 255)),
                stroke: None,
                stroke_width: 0.0,
                float: Default::default(),
                story: None,
                freeform: None,
                effects,
                extra: Default::default(),
            };
            let at = doc4me_doc::Pos { story: doc4me_doc::StoryRef::Body, path: doc4me_doc::Path::top(0), off: 0 };
            d.insert_object(&at, shape, &Default::default()).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            render_page(&d, &l.pages[0], 1.0, &RenderOptions::default())
        };
        let plain = draw(ShapeEffects::default());
        let blue = |img: &Rendered| {
            let px: Vec<(u32, u32)> = (0..612)
                .flat_map(|x| (0..400).map(move |y| (x, y)))
                .filter(|(x, y)| matches!(img.pixel(*x, *y), [r, _, b, _] if r < 40 && b > 200))
                .collect();
            let (x0, x1) = (px.iter().map(|p| p.0).min().unwrap(), px.iter().map(|p| p.0).max().unwrap());
            let (y0, y1) = (px.iter().map(|p| p.1).min().unwrap(), px.iter().map(|p| p.1).max().unwrap());
            (x0, y0, x1, y1)
        };
        let (x0, y0, x1, y1) = blue(&plain);
        assert!(x1 - x0 > 90 && y1 - y0 > 50, "{:?}", (x0, y0, x1, y1));
        // Grey (not white, not blue) pixels in a strip just outside an edge.
        let grey = |img: &Rendered, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
            xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
                .filter(|(x, y)| matches!(img.pixel(*x, *y), [r, g, b, _] if r < 200 && r == g && g == b))
                .count()
        };
        let right = |img: &Rendered| grey(img, x1 + 2..x1 + 6, y0 + 10..y1);
        let left = |img: &Rendered| grey(img, x0.saturating_sub(6)..x0.saturating_sub(2), y0 + 10..y1);
        assert_eq!((right(&plain), left(&plain)), (0, 0));
        let shadow = Shadow { color: Rgb::BLACK, transparency: 30.0, blur: 2.0, distance: 8.0, angle: 0.0, rot_with_shape: false };
        let img = draw(ShapeEffects { shadow: Some(shadow), ..Default::default() });
        assert_eq!(blue(&img), (x0, y0, x1, y1), "the shape itself is unchanged");
        assert!(right(&img) > 100, "shadow to the right: {}", right(&img));
        assert_eq!(left(&img), 0, "nothing on the left");
        let img = draw(ShapeEffects { glow: Some(Glow { color: Rgb(255, 0, 0), size: 6.0, transparency: 0.0 }), ..Default::default() });
        let reddish = |x: u32, y: u32| matches!(img.pixel(x, y), [r, g, _, _] if r > 200 && g < 200);
        assert!(reddish(x1 + 2, (y0 + y1) / 2) && reddish(x0 - 2, (y0 + y1) / 2), "glow on both sides");
    }

    #[test]
    fn stem_darkening_follows_the_macos_curve() {
        assert_eq!(stem_darkening(0.0), 0.0);
        assert_eq!(stem_darkening(f64::NAN), 0.0);
        assert_eq!(stem_darkening(-5.0), 0.0);
        // Small text grows in proportion to its pixel size...
        assert!((stem_darkening(10.0) - 10.0 * 0.0121 * 2.25 / 2.0).abs() < 1e-9);
        // ...body text on a Retina screen hits the 0.3 px cap...
        assert_eq!(stem_darkening(30.0), 0.3);
        assert_eq!(stem_darkening(72.0), 0.3);
        // ...and display sizes aren't darkened at all.
        assert_eq!(stem_darkening(72.5), 0.0);
    }

    /// Ink in a raster: the sum of how far each pixel is from white.
    fn ink(img: &Rendered) -> u64 {
        img.pixels.as_chunks::<4>().0.iter().map(|p| 255 - p[0] as u64).sum()
    }

    #[test]
    fn text_darkening_adds_ink_on_screen_only() {
        let d = Document::from_text("Marketing analytics lead with twelve years of measurement work.");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let plain = render_page(&d, &l.pages[0], 2.0, &RenderOptions::default());
        let dark = render_page(&d, &l.pages[0], 2.0, &RenderOptions { text_darkening: true, ..Default::default() });
        let (a, b) = (ink(&plain), ink(&dark));
        // About 0.3 px more on every edge of an 11 pt line at 2x: clearly more ink, not bold.
        assert!(b as f64 > a as f64 * 1.08 && (b as f64) < a as f64 * 1.6, "plain {a}, darkened {b}");
        // Off by default: exports and thumbnails are untouched.
        assert!(!RenderOptions::default().text_darkening);
    }

    /// A PNG signature, an IHDR declaring `w`×`h` 8-bit RGBA and a short IDAT (all CRCs valid, so
    /// the header parses), with no real pixel data.
    fn ihdr_only_png(w: u32, h: u32) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            let mut crc = 0xFFFF_FFFFu32;
            for b in &body {
                crc ^= *b as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(&body);
            out.extend_from_slice(&(!crc).to_be_bytes());
        }
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = w.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &[0x78, 0x9c, 0, 0]);
        out
    }

    #[test]
    fn decode_budget_is_checked_from_the_header() {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_fn(16, 8, |x, y| image::Rgba([x as u8, y as u8, 9, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).unwrap();
        // Decode, the RGBA conversion and the premultiplied copy are charged: two buffers at peak.
        assert!(media::decode_pixmap_within(&buf, Default::default(), 1024).is_ok());
        assert!(media::decode_pixmap_within(&buf, Default::default(), 1023).is_err());
        // A header (valid CRC) claiming 60000x60000 with no pixel data reads fine, then the budget refuses it.
        let hdr = ihdr_only_png(60_000, 60_000);
        assert_eq!(image_size(&hdr), Some((60_000, 60_000)));
        assert!(decode_pixmap(&hdr).is_none());
    }

    /// A `Rendered` whose pixels don't match its claimed size isn't padded out to that size: a
    /// 60000×60000 claim over no pixels would allocate 14 GB. It, and any mismatch, encodes to
    /// nothing (JPEG used to assert on the length).
    #[test]
    fn encoders_refuse_pixels_that_dont_match_the_size() {
        let huge = Rendered { width: 60_000, height: 60_000, pixels: Vec::new() };
        assert!(huge.to_png().is_empty());
        assert!(huge.to_jpeg(80).is_empty());
        let short = Rendered { width: 2, height: 2, pixels: vec![255; 4] };
        assert!(short.to_png().is_empty());
        assert!(short.to_jpeg(80).is_empty());
        let long = Rendered { width: 1, height: 1, pixels: vec![255; 8] };
        assert!(long.to_png().is_empty());
        let ok = Rendered { width: 2, height: 2, pixels: vec![255; 16] };
        assert!(!ok.to_png().is_empty());
        assert!(!ok.to_jpeg(80).is_empty());
    }

    #[test]
    fn page_raster_is_capped_by_total_pixels() {
        let d = Document::new();
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let big = render_region_capped(&d, &l.pages[0], 3000, 2000, Affine::scale(4.0), &opts, 100_000);
        assert!(big.width as u64 * big.height as u64 <= 100_000, "{}x{}", big.width, big.height);
        assert!(big.width > 300 && big.height > 200);
        assert_eq!(big.pixels.len() as u64, big.width as u64 * big.height as u64 * 4);
        let ok = render_region_capped(&d, &l.pages[0], 300, 200, Affine::IDENTITY, &opts, 100_000);
        assert_eq!((ok.width, ok.height), (300, 200));
    }

    #[test]
    fn hostile_scale_is_clamped() {
        let d = Document::new();
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let img = render_page(&d, &l.pages[0], f32::NAN, &RenderOptions::default());
        assert_eq!(img.width, 612);
        let big = render_page(&d, &l.pages[0], 1e9, &RenderOptions::default());
        assert!(big.width <= MAX_SIDE);
        assert!(decode_pixmap(b"not an image").is_none());
    }

    #[test]
    fn dimmed_header_image_renders() {
        let mut d = Document::from_text("body");
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let media = d.add_media(png, "png");
        let mut hp = doc4me_doc::Paragraph::new();
        // Two over each other, 20 points apart.
        for x in [100.0, 120.0] {
            use doc4me_doc::para::{Anchor, Float, Wrap};
            let obj = doc4me_doc::para::InlineObject::Image {
                media: media.clone(),
                w: 40.0,
                h: 40.0,
                alt: String::new(),
                float: Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Page, v_rel: Anchor::Page, x, y: 20.0, ..Default::default() },
                crop: [0.0; 4],
                ole: None,
                video: None,
            };
            hp.insert_object(0, obj, &Default::default()).unwrap();
        }
        let id = d.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(hp)]);
        d.last_section.headers.default = Some(id);
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        assert!(opts.display.dim_header);
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        let at = |x: usize| img.pixels[(40 * img.width as usize + x) * 4..][..4].to_vec();
        assert!(at(110)[1] > 60 && at(110)[1] < 250, "faded, not gone: {:?}", at(110));
        assert_eq!((at(130), at(150)), (at(110), at(110)), "no darker where they overlap");
    }

    #[test]
    fn dark_page_inverts_lightness() {
        assert_eq!(invert_lightness(Rgb::WHITE), Rgb::BLACK);
        assert_eq!(invert_lightness(Rgb::BLACK), Rgb::WHITE);
        // Pure hues keep their colour; dark blue turns light blue.
        assert_eq!(invert_lightness(Rgb(255, 0, 0)), Rgb(255, 0, 0));
        assert_eq!(invert_lightness(Rgb(0, 0, 0x80)), Rgb(0x7F, 0x7F, 0xFF));
        let d = Document::from_text("Hello Doc4Me");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions { dark: true, ..Default::default() };
        assert_eq!(opts.ink(Rgb::WHITE), Rgb(DARK_PAPER, DARK_PAPER, DARK_PAPER));
        assert_eq!(opts.ink(Rgb::BLACK), Rgb::WHITE);
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        assert_eq!(img.pixel(5, 5), [DARK_PAPER, DARK_PAPER, DARK_PAPER, 255]);
        let light = (72..300).flat_map(|x| (72..100).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] > 128).count();
        assert!(light > 30, "light {light}");
    }

    /// One EMF record: type, size, payload (a multiple of 4 bytes).
    fn emf_rec(typ: u32, payload: &[u8]) -> Vec<u8> {
        let mut v = typ.to_le_bytes().to_vec();
        v.extend(((8 + payload.len()) as u32).to_le_bytes());
        v.extend(payload);
        v
    }

    fn le32(vals: &[i32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// A 25 mm square EMF (device units 0.04 per 0.01 mm, so 100 device units) with a red rectangle over
    /// its right half.
    pub(crate) fn red_right_half_emf() -> Vec<u8> {
        let mut h = vec![0u8; 88];
        h[0..4].copy_from_slice(&1u32.to_le_bytes());
        h[4..8].copy_from_slice(&88u32.to_le_bytes());
        h[8..24].copy_from_slice(&le32(&[0, 0, 100, 100]));
        h[24..40].copy_from_slice(&le32(&[0, 0, 2500, 2500]));
        h[40..44].copy_from_slice(&0x464D_4520u32.to_le_bytes());
        h[72..88].copy_from_slice(&le32(&[1000, 1000, 250, 250]));
        let brush = emf_rec(39, &le32(&[1, 0, 0x0000_00FF, 0]));
        let select = emf_rec(37, &le32(&[1]));
        let rect = emf_rec(43, &le32(&[50, 0, 100, 100]));
        let eof = emf_rec(14, &[0; 12]);
        [h, brush, select, rect, eof].concat()
    }

    #[test]
    fn metafile_picture_is_drawn_as_vectors() {
        let mut d = Document::new();
        let media = d.add_media(red_right_half_emf(), "emf");
        let mut p = doc4me_doc::Paragraph::new();
        let obj = doc4me_doc::para::InlineObject::Image {
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![doc4me_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| match i {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a picture on the page");
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        let y = (rect.y + rect.h / 2.0) as u32;
        let right = img.pixel((rect.x + rect.w * 0.75) as u32, y);
        let left = img.pixel((rect.x + rect.w * 0.25) as u32, y);
        assert!(right[0] > 200 && right[1] < 60 && right[2] < 60, "right half should be red: {right:?}");
        assert!(left[..3].iter().all(|c| *c > 200), "left half should be paper, not the grey box: {left:?}");
    }

    /// #1899: a crop that keeps a sliver of the picture (3% here; a header's bar can be 2.7% of a
    /// page-sized metafile) stretches that sliver over the frame, as the file says, for vector and
    /// bitmap pictures alike. Both pictures are paper on the left half and red on the right.
    #[test]
    fn a_crop_keeping_a_sliver_fills_the_frame_with_it() {
        let mut png = Vec::new();
        image::RgbaImage::from_fn(100, 100, |x, _| image::Rgba(if x >= 50 { [255, 0, 0, 255] } else { [255; 4] }))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        for (bytes, ext) in [(red_right_half_emf(), "emf"), (png, "png")] {
            // (crop, where in the frame, red?): 47–50% of the source is all paper; 50–53% all red.
            for (crop, at, red) in [([0.47, 0.47, 0.5, 0.5], 0.7, false), ([0.5, 0.47, 0.47, 0.5], 0.3, true)] {
                let mut d = Document::new();
                let media = d.add_media(bytes.clone(), ext);
                let mut p = doc4me_doc::Paragraph::new();
                let obj = doc4me_doc::para::InlineObject::Image {
                    media,
                    w: 70.0,
                    h: 70.0,
                    alt: String::new(),
                    float: Default::default(),
                    crop,
                    ole: None,
                    video: None,
                };
                p.insert_object(0, obj, &Default::default()).unwrap();
                d.body = vec![doc4me_doc::para_block(p)];
                let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
                let opts = RenderOptions::default();
                let rect = page_display(&d, &l.pages[0], &opts.display)
                    .iter()
                    .find_map(|i| match i {
                        Draw::Image { rect, .. } => Some(*rect),
                        _ => None,
                    })
                    .expect("a picture on the page");
                let img = render_page(&d, &l.pages[0], 1.0, &opts);
                let px = img.pixel((rect.x + rect.w * at) as u32, (rect.y + rect.h * at) as u32);
                let is_red = px[0] > 200 && px[1] < 60 && px[2] < 60;
                let is_paper = px[..3].iter().all(|c| *c > 200);
                assert!(if red { is_red } else { is_paper }, "{ext} crop {crop:?} at {at}: {px:?}");
            }
        }
    }

    #[test]
    fn cosmetic_metafile_pen_is_one_device_pixel_wide() {
        // MOVETO (0, 50), LINETO (100, 50) with the default cosmetic black pen: a hairline across the middle.
        let mut emf = red_right_half_emf()[..88].to_vec();
        emf.extend([emf_rec(27, &le32(&[0, 50])), emf_rec(54, &le32(&[100, 50])), emf_rec(14, &[0; 12])].concat());
        let mut d = Document::new();
        let media = d.add_media(emf, "emf");
        let mut p = doc4me_doc::Paragraph::new();
        let obj = doc4me_doc::para::InlineObject::Image {
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![doc4me_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| match i {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a picture on the page");
        let scale = 2.0;
        let img = render_page(&d, &l.pages[0], scale, &opts);
        let (x, y) = (((rect.x + rect.w / 2.0) * scale) as u32, ((rect.y + rect.h / 2.0) * scale) as u32);
        let darkest = (y - 3..=y + 3).map(|y| img.pixel(x, y)[0]).min().unwrap_or(255);
        // A 0.1 pt line would cover a fifth of a pixel (about 204); one device pixel covers at least half of one.
        assert!(darkest < 140, "the hairline should be clearly visible: {darkest}");
    }

    #[test]
    fn unreadable_metafile_keeps_the_grey_box() {
        let mut d = Document::new();
        // The header alone has no records, so the metafile does not parse.
        let media = d.add_media(red_right_half_emf()[..88].to_vec(), "emf");
        let mut p = doc4me_doc::Paragraph::new();
        let obj = doc4me_doc::para::InlineObject::Image {
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![doc4me_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| match i {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a picture on the page");
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        assert_eq!(img.pixel((rect.x + rect.w / 2.0) as u32, (rect.y + rect.h / 2.0) as u32), [0xD0, 0xD0, 0xD0, 255]);
    }

    #[test]
    fn shapes_have_paths() {
        let r = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0);
        for k in [ShapeKind::Rectangle, ShapeKind::Ellipse, ShapeKind::Star, ShapeKind::Heart, ShapeKind::Arrow, ShapeKind::Line] {
            assert!(!shape_path(k, r).elements().is_empty());
        }
    }

    /// #611: a line runs as DrawingML's `line` preset does, top-left to bottom-right (Word's
    /// files flip it for the other diagonal), not bottom-left to top-right.
    #[test]
    fn a_line_runs_from_top_left_to_bottom_right() {
        let p = shape_path(ShapeKind::Line, kurbo::Rect::new(10.0, 20.0, 30.0, 60.0));
        assert_eq!(p.elements(), &[kurbo::PathEl::MoveTo((10.0, 20.0).into()), kurbo::PathEl::LineTo((30.0, 60.0).into())]);
    }

    /// An EMF text run whose anchor sits inside the picture but whose font is billions of units
    /// tall: each glyph's curves would span billions of device pixels, which the rasteriser
    /// subdivides for ever. Glyphs that big (or off the raster) are left out; the page renders.
    #[test]
    fn metafile_text_with_a_huge_font_is_left_out() {
        let mut font = emf_rec(82, &le32(&[1, -2_000_000_000, 0, 0, 0, 400, 0, 0]));
        let mut name: Vec<u8> = "Arial".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        name.resize(64, 0);
        font.extend(name);
        font[4..8].copy_from_slice(&104u32.to_le_bytes());
        let mut text = emf_rec(84, &le32(&[0, 0, 100, 100, 1, 0, 0, 5, 40, 4, 76, 0, 0, 0, 0, 0, 0]));
        text.extend("WOWS".encode_utf16().flat_map(|u| u.to_le_bytes()));
        text[4..8].copy_from_slice(&84u32.to_le_bytes());
        let mut emf = red_right_half_emf()[..88].to_vec();
        emf.extend([font, emf_rec(37, &le32(&[1])), emf_rec(24, &le32(&[0])), text, emf_rec(14, &[0; 12])].concat());
        let mut d = Document::new();
        let media = d.add_media(emf, "emf");
        let mut p = doc4me_doc::Paragraph::new();
        let obj = doc4me_doc::para::InlineObject::Image {
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![doc4me_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let start = std::time::Instant::now();
        let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
        assert_eq!(img.width, 612);
    }
}

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod tests_color_glyphs;
#[cfg(test)]
mod tests_metafile;
#[cfg(test)]
mod tests_rules;

/// A PNG `w` × `h` px: its left half in the first colour, its right half in the second.
#[cfg(test)]
fn halves_png(w: u32, h: u32, left: [u8; 4], right: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| image::Rgba(if x < w / 2 { left } else { right }));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

#[test]
fn a_page_picture_is_tiled_or_stretched_behind_the_page() {
    use doc4me_layout::{LayoutCache, LayoutOptions, layout};
    let mut d = Document::from_text("");
    let media = d.add_media(halves_png(40, 40, [255, 0, 0, 255], [0, 0, 255, 255]), "png");
    d.settings.page_picture = Some(doc4me_doc::PagePicture { media, fill_type: "tile".into(), title: String::new() });
    let draw = |d: &Document| {
        let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
        render_page(d, &l.pages[0], 1.0, &RenderOptions::default())
    };
    let red = |p: [u8; 4]| p[0] > 200 && p[2] < 60;
    let blue = |p: [u8; 4]| p[2] > 200 && p[0] < 60;
    // Tiles are 30 pt across (40 px at 96 dpi).
    let img = draw(&d);
    assert!(red(img.pixel(7, 7)) && blue(img.pixel(22, 7)) && red(img.pixel(37, 700)), "{:?}", img.pixel(37, 700));
    // Stretched: one picture over the whole page.
    d.settings.page_picture.as_mut().unwrap().fill_type = "frame".into();
    let img = draw(&d);
    assert!(red(img.pixel(100, 400)) && blue(img.pixel(500, 400)));
    // A picture that isn't there or can't be read leaves the paper as it is.
    d.settings.page_picture.as_mut().unwrap().media = "gone.png".into();
    assert_eq!(draw(&d).pixel(100, 400), [255, 255, 255, 255]);
}

#[test]
fn picture_corrections_change_the_pixels_and_keep_their_own_cache() {
    use doc4me_doc::picfx::PicFx;
    let mut d = Document::from_text("");
    let key = d.add_media(halves_png(8, 8, [100, 100, 100, 255], [100, 100, 100, 255]), "png");
    let grey = |fx| pixmap_for(&d, &key, fx, (8.0, 8.0)).unwrap().data()[0].r;
    assert_eq!(grey(PicFx::default()), 100);
    let bright = grey(PicFx::new(40_000, 0, 0));
    assert!(bright > 180, "{bright}");
    assert!(grey(PicFx::new(-40_000, 0, 0)) < 20);
    assert_eq!(grey(PicFx::default()), 100, "the plain picture is still plain");
}

#[cfg(test)]
mod screen_text_tests {
    //! On-screen baselines and hinting, ported from WordCraft (MIT OR Apache-2.0).
    use super::*;
    use doc4me_layout::{LayoutCache, LayoutOptions, layout};

    /// How dark a raster is in all.
    fn ink(img: &Rendered) -> u64 {
        img.pixels.as_chunks::<4>().0.iter().map(|p| 255 - u64::from(p[0])).sum()
    }

    /// Inked pixels that are only partly covered (grey): an edge between two pixel rows.
    fn grey(img: &Rendered) -> usize {
        img.pixels.as_chunks::<4>().0.iter().filter(|p| (40..215).contains(&p[0])).count()
    }

    /// The first and last pixel columns with any ink.
    fn ink_columns(img: &Rendered) -> (usize, usize) {
        let w = img.width as usize;
        let inked: Vec<usize> = img.pixels.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[0] < 250).map(|(i, _)| i % w.max(1)).collect();
        (inked.iter().copied().min().unwrap_or(0), inked.iter().copied().max().unwrap_or(0))
    }

    /// The first and last pixel rows with any ink.
    fn ink_row_span(img: &Rendered) -> (usize, usize) {
        let w = img.width as usize;
        let inked: Vec<usize> = img.pixels.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[0] < 250).map(|(i, _)| i / w.max(1)).collect();
        (inked.iter().copied().min().unwrap_or(0), inked.iter().copied().max().unwrap_or(0))
    }

    /// One line of flat-footed capitals in a bundled face: no letter dips under the baseline.
    fn flat_capitals() -> (Document, doc4me_layout::DocLayout) {
        let mut d = Document::from_text("THE FELT HILT FILE LIFT HEFT TILT");
        let styles = std::sync::Arc::make_mut(&mut d.styles);
        styles.default_chr.font = Some("Source Sans 3".into());
        styles.default_chr.size = Some(12.0);
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        (d, l)
    }

    #[test]
    fn a_snapped_baseline_ends_the_letters_on_a_whole_pixel_row() {
        let (d, l) = flat_capitals();
        let snap = RenderOptions { baseline_snap: true, ..Default::default() };
        // Scales that put the baseline at different places between two pixel rows.
        let mut sharper = 0;
        for scale in [1.0, 1.25, 1.45, 96.0 / 72.0 * 1.45, 2.0, 2.3] {
            let plain = render_page(&d, &l.pages[0], scale, &RenderOptions::default());
            let snapped = render_page(&d, &l.pages[0], scale, &snap);
            // The row under the letters' feet: all of it white once the baseline is on a pixel
            // boundary, where the unsnapped feet leave a grey row or end a row early.
            let (_, foot) = ink_row_span(&snapped);
            let w = snapped.width as usize;
            let foot_row = &snapped.pixels[foot * w * 4..(foot + 1) * w * 4];
            let darkest = foot_row.as_chunks::<4>().0.iter().map(|p| p[0]).min().unwrap_or(255);
            assert!(darkest < 16, "scale {scale}: the feet fill their last row (darkest pixel {darkest})");
            let (g0, g1) = (grey(&plain), grey(&snapped));
            assert!(g1 <= g0, "scale {scale}: grey pixels: plain {g0}, snapped {g1}");
            sharper += usize::from(g1 < g0);
            // The same weight, and nothing moves sideways.
            let (a, b) = (ink(&plain), ink(&snapped));
            assert!((b as f64 - a as f64).abs() < a as f64 * 0.02, "scale {scale}: ink: plain {a}, snapped {b}");
            assert_eq!(ink_columns(&plain), ink_columns(&snapped), "scale {scale}");
            // No more than half a pixel up or down.
            let ((t0, b0), (t1, b1)) = (ink_row_span(&plain), ink_row_span(&snapped));
            assert!(t0.abs_diff(t1) <= 1 && b0.abs_diff(b1) <= 1, "scale {scale}: plain {t0}..{b0}, snapped {t1}..{b1}");
        }
        assert!(sharper >= 3, "snapping sharpened {sharper} of 6 scales");
        // Off by default: exports and thumbnails are untouched.
        assert!(!RenderOptions::default().baseline_snap);
    }

    #[test]
    fn rotated_views_keep_their_baselines() {
        let (d, l) = flat_capitals();
        let snap = RenderOptions { baseline_snap: true, ..Default::default() };
        let view = Affine::translate((300.0, -50.0)) * Affine::rotate(0.3) * Affine::scale(1.9);
        let plain = render_region(&d, &l.pages[0], 600, 300, view, &RenderOptions::default());
        assert!(ink(&plain) > 0);
        assert_eq!(plain.pixels, render_region(&d, &l.pages[0], 600, 300, view, &snap).pixels);
    }

    #[test]
    fn hinting_sharpens_screen_text_without_making_it_bolder_or_moving_it() {
        let mut d =
            Document::from_text("Every Thursday evening the old print shop fills with people who make things. Painters set up by the north windows.");
        // A bundled face at a fixed size, so the pixel thresholds below do not follow the machine's
        // default-font substitution.
        let styles = std::sync::Arc::make_mut(&mut d.styles);
        styles.default_chr.font = Some("Source Sans 3".into());
        styles.default_chr.size = Some(12.0);
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        // Zooms and desktop scales that put the unhinted edges at different places between pixels: a
        // single one may happen to land near the grid by itself.
        let (mut g0, mut g1) = (0, 0);
        for scale in [1.0, 1.25, 96.0 / 72.0, 1.45, 1.6, 96.0 / 72.0 * 1.45, 2.0, 2.3] {
            let plain = render_page(&d, &l.pages[0], scale, &RenderOptions::default());
            let hinted = render_page(&d, &l.pages[0], scale, &RenderOptions { hinting: true, ..Default::default() });
            g0 += grey(&plain);
            g1 += grey(&hinted);
            // The same weight, as FreeType's light hinting draws it: no darker than a few percent.
            let (a, b) = (ink(&plain), ink(&hinted));
            assert!(b as f64 > a as f64 * 0.95 && (b as f64) < a as f64 * 1.12, "scale {scale}: ink: plain {a}, hinted {b}");
            // Nothing moves sideways: the text starts and ends in the same pixel columns.
            let ((l0, r0), (l1, r1)) = (ink_columns(&plain), ink_columns(&hinted));
            assert!(l0.abs_diff(l1) <= 1 && r0.abs_diff(r1) <= 1, "scale {scale}: plain {l0}..{r0}, hinted {l1}..{r1}");
        }
        // Fewer grey pixels: the baseline, x-height and cap height fill whole pixel rows. Only
        // horizontal edges snap, so on the bundled face the drop is 4 to 5 %: at least 3 % here.
        assert!((g1 as f64) < g0 as f64 * 0.97, "grey pixels: plain {g0}, hinted {g1}");
        // Off by default: exports and thumbnails are untouched.
        assert!(!RenderOptions::default().hinting);
    }

    #[test]
    fn rotated_or_mirrored_views_are_not_hinted() {
        let d = Document::from_text("Rotated text stays as the font draws it.");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let hint = RenderOptions { hinting: true, ..Default::default() };
        for view in [
            Affine::translate((300.0, -50.0)) * Affine::rotate(0.3) * Affine::scale(1.9),
            Affine::translate((600.0, 0.0)) * Affine::scale_non_uniform(-1.9, 1.9),
            Affine::scale_non_uniform(1.9, 2.4),
        ] {
            let plain = render_region(&d, &l.pages[0], 600, 300, view, &RenderOptions::default());
            let hinted = render_region(&d, &l.pages[0], 600, 300, view, &hint);
            assert!(ink(&plain) > 0, "{view:?}");
            assert_eq!(plain.pixels, hinted.pixels, "{view:?}");
        }
        assert!(is_upright(Affine::translate((3.5, 7.25)) * Affine::scale(1.93), (600, 300)));
        assert!(!is_upright(Affine::scale(f64::NAN), (600, 300)));
        assert!(!is_upright(Affine::scale(0.0), (600, 300)));
    }

    /// Snapping moves a letter and the marks over and under it together.
    #[test]
    fn a_snapped_baseline_keeps_thai_marks_in_place_over_their_letters() {
        let mut d = Document::from_text("ที่นี่ กี่ ปู่ กุ้ง น้ำ");
        let styles = Arc::make_mut(&mut d.styles);
        styles.default_chr.font = Some("Sarabun".into());
        styles.default_chr.font_cs = Some("Sarabun".into());
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let snap = RenderOptions { baseline_snap: true, ..Default::default() };
        for scale in [1.0, 1.25, 1.45, 2.3] {
            let plain = render_page(&d, &l.pages[0], scale, &RenderOptions::default());
            let snapped = render_page(&d, &l.pages[0], scale, &snap);
            let ((t0, b0), (t1, b1)) = (ink_row_span(&plain), ink_row_span(&snapped));
            assert!(t0.abs_diff(t1) <= 1 && b0.abs_diff(b1) <= 1, "scale {scale}: plain {t0}..{b0}, snapped {t1}..{b1}");
            assert_eq!(ink_columns(&plain), ink_columns(&snapped), "scale {scale}");
        }
    }
}
