//! Pictures on the page: decoding them within a memory budget, keeping them at the size they are
//! drawn at, and decoding the ones a page needs ahead, several at a time.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use doc4me_doc::Document;
use doc4me_geom::picture::Refusal;
use doc4me_layout::Page;
use doc4me_layout::display::Draw;
use vello_cpu::{Pixmap, RenderContext, kurbo, peniko};

use kurbo::Affine;

/// Upper bound on the bytes the two decoded-media caches keep together (about 256 MB), half each;
/// past its half a cache starts over.
pub(crate) const CACHE_BYTES: usize = 256 * 1024 * 1024 / 2;

/// Upper bound on cached entries per cache.
const CACHE_ENTRIES: usize = 256;

/// Decoded media by media key, shared across renders, with an approximate byte budget. An entry knows
/// its source allocation weakly: a hit needs the same allocation, whose address can't be reused while
/// the entry lives, and the source bytes are still freed with the document.
pub(crate) struct MediaCache<T> {
    pub(crate) map: HashMap<String, Entry<T>>,
    pub(crate) bytes: usize,
    clock: u64,
}

impl<T> Default for MediaCache<T> {
    fn default() -> Self {
        Self { map: HashMap::new(), bytes: 0, clock: 0 }
    }
}

pub(crate) struct Entry<T> {
    src: Weak<Vec<u8>>,
    val: T,
    size: usize,
    stamp: u64,
}

impl<T: Clone> MediaCache<T> {
    pub(crate) fn get(&mut self, key: &str, src: &Arc<Vec<u8>>) -> Option<T> {
        let hit = self.map.get(key).is_some_and(|e| std::ptr::eq(e.src.as_ptr(), Arc::as_ptr(src)));
        if hit {
            self.clock = self.clock.wrapping_add(1);
            let stamp = self.clock;
            if let Some(e) = self.map.get_mut(key) {
                e.stamp = stamp;
                return Some(e.val.clone());
            }
        }
        // Reclaim dead entry immediately if its source document/allocation is gone.
        if self.map.get(key).is_some_and(|e| e.src.strong_count() == 0)
            && let Some(dead) = self.map.remove(key)
        {
            self.bytes = self.bytes.saturating_sub(dead.size);
        }
        None
    }

    /// Reclaims decoded media whose source allocations have already been dropped.
    fn prune_dead(&mut self) {
        let bytes = &mut self.bytes;
        self.map.retain(|_, e| {
            let alive = e.src.strong_count() > 0;
            if !alive {
                *bytes = bytes.saturating_sub(e.size);
            }
            alive
        });
    }

    /// Stores `val` (about `size` bytes) for `src`, reclaiming dropped sources and evicting
    /// least-recently-used entries incrementally within the entry and byte caps.
    pub(crate) fn insert(&mut self, key: &str, src: &Arc<Vec<u8>>, val: T, size: usize) {
        self.insert_shedding(key, src, val, size, |_| None);
    }

    /// [`MediaCache::insert`] that, when the byte budget needs room, first asks the other entries to
    /// give up what they only keep for speed: `shed` clears such a part of a value and returns the
    /// entry's new, smaller size, or None when it has nothing to give. The oldest entries are asked
    /// first, and only until the new entry fits; entries are evicted only if that is not enough.
    pub(crate) fn insert_shedding(&mut self, key: &str, src: &Arc<Vec<u8>>, val: T, size: usize, shed: impl Fn(&T) -> Option<usize>) {
        if size > CACHE_BYTES {
            return;
        }
        if let Some(old) = self.map.remove(key) {
            self.bytes = self.bytes.saturating_sub(old.size);
        }
        if self.map.len() >= CACHE_ENTRIES || self.bytes.saturating_add(size) > CACHE_BYTES {
            self.prune_dead();
        }
        if self.bytes.saturating_add(size) > CACHE_BYTES {
            let mut order: Vec<(u64, String)> = self.map.iter().map(|(k, e)| (e.stamp, k.clone())).collect();
            order.sort_unstable();
            for (_, k) in order {
                if self.bytes.saturating_add(size) <= CACHE_BYTES {
                    break;
                }
                if let Some(e) = self.map.get_mut(&k)
                    && let Some(smaller) = shed(&e.val).filter(|s| *s < e.size)
                {
                    self.bytes = self.bytes.saturating_sub(e.size - smaller);
                    e.size = smaller;
                }
            }
        }
        while self.map.len() >= CACHE_ENTRIES || self.bytes.saturating_add(size) > CACHE_BYTES {
            let Some(oldest) = self.map.iter().min_by_key(|(_, e)| e.stamp).map(|(k, _)| k.clone()) else {
                break;
            };
            if let Some(removed) = self.map.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(removed.size);
            }
        }
        if self.map.capacity() > self.map.len().saturating_mul(4).max(32) {
            self.map.shrink_to(self.map.len().saturating_mul(2).max(16));
        }
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        self.map.insert(key.to_string(), Entry { src: Arc::downgrade(src), val, size, stamp });
        self.bytes = self.bytes.saturating_add(size);
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A decoded picture, or why it isn't drawn.
pub(crate) type Decoded = Result<RasterLevel, Refusal>;
/// Largest side (pixels) a document picture may decode to: what a `Pixmap` can hold (`u16`
/// sides, which [`premul_pixmap`] enforces after decoding). Applying it as a decode limit rejects
/// a small file that declares a bigger image at header time, before anything is allocated.
const MAX_DECODE_SIDE: u32 = u16::MAX as u32;

/// Decode an encoded image to a premultiplied pixmap. The dimension limit above and the default
/// allocation cap (512 MB, what `load_from_memory` applied) bound the decode during paint.
pub fn decode_pixmap(bytes: &[u8]) -> Option<Pixmap> {
    decode_pixmap_fx(bytes, doc4me_doc::picfx::PicFx::default())
}

/// [`decode_pixmap`] with a picture's brightness and contrast applied (#1711, #1766), under the
/// same decode limits.
pub fn decode_pixmap_fx(bytes: &[u8], fx: doc4me_doc::picfx::PicFx) -> Option<Pixmap> {
    decode_pixmap_within(bytes, fx, doc4me_geom::MAX_DECODED_BYTES).ok()
}

/// [`decode_pixmap_fx`] with an explicit RGBA byte budget (a small one in tests), and why a
/// picture isn't decoded: a decoder that runs past the budget keeps its "too large" refusal.
pub(crate) fn decode_pixmap_within(bytes: &[u8], fx: doc4me_doc::picfx::PicFx, budget: u64) -> Result<Pixmap, Refusal> {
    let probe = doc4me_geom::picture::probe(bytes)?;
    let (width, height) = (probe.width, probe.height);
    let decoded = if width > MAX_DECODE_SIDE || height > MAX_DECODE_SIDE { Err(Refusal::TooLarge { width, height }) } else { probe.decode(budget) };
    if let Err(Refusal::TooLarge { width, height }) = &decoded {
        // Logged once a picture: its refusal is cached with it (`pixmap_for`).
        log::warn!("a {width}×{height} picture needs more than {budget} bytes to decode: it is not drawn (in the text, a grey box takes its place)");
    }
    premul_image(decoded?, fx).ok_or_else(|| Refusal::Broken("it could not be decoded".into()))
}

/// A decoded picture as a premultiplied pixmap with `fx` applied, in one pass from the decoder's
/// own 8-bit layout (gray, gray and alpha, RGB, RGBA), so an opaque photo isn't first widened
/// to RGBA. Other layouts go through RGBA8. The same pixels as [`premul_pixmap`] of the RGBA8
/// picture with `fx` applied; None as there.
pub(crate) fn premul_image(img: image::DynamicImage, fx: doc4me_doc::picfx::PicFx) -> Option<Pixmap> {
    use image::DynamicImage as D;
    use vello_cpu::color::PremulRgba8;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || w > u16::MAX as u32 || h > u16::MAX as u32 {
        return None;
    }
    let n = w as usize * h as usize;
    let t: [u8; 256] = if fx.changes_pixels() { fx.table() } else { std::array::from_fn(|i| i as u8) };
    let t = |c: u8| t[usize::from(c)];
    let opaque = |r: u8, g: u8, b: u8| PremulRgba8 { r: t(r), g: t(g), b: t(b), a: 255 };
    let premul = |r: u8, g: u8, b: u8, a: u8| {
        let m = |c: u8| ((u16::from(t(c)) * u16::from(a) + 127) / 255) as u8;
        PremulRgba8 { r: m(r), g: m(g), b: m(b), a }
    };
    let data: Vec<PremulRgba8> = match img {
        D::ImageRgb8(b) => b.as_raw().as_chunks::<3>().0.iter().take(n).map(|p| opaque(p[0], p[1], p[2])).collect(),
        D::ImageLuma8(b) => b.as_raw().iter().take(n).map(|&l| opaque(l, l, l)).collect(),
        D::ImageLumaA8(b) => b.as_raw().as_chunks::<2>().0.iter().take(n).map(|p| premul(p[0], p[0], p[0], p[1])).collect(),
        D::ImageRgba8(b) => b.as_raw().as_chunks::<4>().0.iter().take(n).map(|p| premul(p[0], p[1], p[2], p[3])).collect(),
        other => other.into_rgba8().as_raw().as_chunks::<4>().0.iter().take(n).map(|p| premul(p[0], p[1], p[2], p[3])).collect(),
    };
    (data.len() == n).then(|| Pixmap::from_parts(data, w as u16, h as u16))
}

/// A premultiplied pixmap from straight RGBA8 rows. None for empty, oversized or mis-sized input
/// (the pixmap constructor asserts the length).
pub(crate) fn premul_pixmap(w: u32, h: u32, rgba: &[u8]) -> Option<Pixmap> {
    if w == 0 || h == 0 || w > u16::MAX as u32 || h > u16::MAX as u32 {
        return None;
    }
    if rgba.len() != (w as usize * h as usize).saturating_mul(4) {
        return None;
    }
    let data: Vec<vello_cpu::color::PremulRgba8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = p[3] as u16;
            let m = |c: u8| ((c as u16 * a + 127) / 255) as u8;
            vello_cpu::color::PremulRgba8 { r: m(p[0]), g: m(p[1]), b: m(p[2]), a: p[3] }
        })
        .collect();
    Some(Pixmap::from_parts(data, w as u16, h as u16))
}

/// Pixel size of an encoded image.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

fn bitmap_bytes(p: &Pixmap) -> usize {
    usize::from(p.width()) * usize::from(p.height()) * 4
}

/// Draw the page's picture or texture fill (Design › Page Color › Fill Effects) behind the content:
/// tiled at its natural size (96 dpi) for a `tile` fill, stretched over the page otherwise.
pub(crate) fn draw_page_picture(ctx: &mut RenderContext, doc: &Document, page: &Page, view: Affine) {
    let Some(pic) = &doc.settings.page_picture else { return };
    let Some(bytes) = doc.media.get(&pic.media) else { return };
    let Some((nw, nh)) = image_size(bytes).map(|(w, h)| (f64::from(w.max(1)), f64::from(h.max(1)))) else { return };
    let (w, h) = (page.w as f64, (page.h as f64).min(1e6));
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return;
    }
    let tile = pic.fill_type.eq_ignore_ascii_case("tile");
    let center = pic.fill_type.eq_ignore_ascii_case("center");
    // Kept at the size it is drawn at: its natural size (tiled or centred) or the page's, scaled.
    let c = view.as_coeffs();
    let (ax, ay) = (c[0].hypot(c[1]), c[2].hypot(c[3]));
    let need = if tile || center { (0.75 * nw * ax, 0.75 * nh * ay) } else { (w * ax, h * ay) };
    let Ok(pm) = pixmap_for(doc, &pic.media, doc4me_doc::picfx::PicFx::default(), need) else { return };
    let (pw, ph) = pm.extent();
    // Centred once at its natural size (an ODT page background that doesn't repeat).
    if center {
        let (iw, ih) = (0.75 * nw, 0.75 * nh);
        let (x0, y0) = ((w - iw) / 2.0, (h - ih) / 2.0);
        ctx.set_transform(view);
        ctx.set_paint(vello_cpu::Image {
            image: vello_cpu::ImageSource::Pixmap(Arc::clone(&pm.pixmap)),
            sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium).with_extend(peniko::Extend::Pad),
        });
        ctx.set_paint_transform(Affine::translate((x0, y0)) * Affine::scale_non_uniform(iw / pw, ih / ph));
        ctx.fill_rect(&kurbo::Rect::new(x0.max(0.0), y0.max(0.0), (x0 + iw).min(w), (y0 + ih).min(h)));
        ctx.reset_paint_transform();
        return;
    }
    // Tiles at the picture's natural size, whatever size its cached pixmap is kept at. A repeat
    // steps by the pixmap's whole size (a partial last sample included), so a tile is scaled by
    // that and not by the fractional extent, which would make each tile too wide.
    let (sx, sy) = if tile { (0.75 * nw / f64::from(pm.width().max(1)), 0.75 * nh / f64::from(pm.height().max(1))) } else { (w / pw, h / ph) };
    let extend = if tile { peniko::Extend::Repeat } else { peniko::Extend::Pad };
    ctx.set_transform(view);
    ctx.set_paint(vello_cpu::Image {
        image: vello_cpu::ImageSource::Pixmap(Arc::clone(&pm.pixmap)),
        sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium).with_extend(extend),
    });
    ctx.set_paint_transform(Affine::scale_non_uniform(sx, sy));
    ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, w, h));
    ctx.reset_paint_transform();
}

/// The decoded picture for a media key, kept at the size it is drawn at: `need` is the device
/// pixels its whole picture covers ([`picture_need`]). The cache holds it at a power-of-two step
/// of its full size ([`level_for`]), the step in the key, so a page of phone photos fits and
/// redraws without decoding again. A picture drawn at its full size or larger is kept whole,
/// unless it is too large for the cache, when it is reduced by whatever whole factor fits it
/// ([`RasterLevel::cacheable`]). The result also says how much of the picture each sample covers.
pub(crate) fn pixmap_for(doc: &Document, key: &str, fx: doc4me_doc::picfx::PicFx, need: (f64, f64)) -> Decoded {
    let Some(bytes) = doc.media.get(key) else { return Err(Refusal::NotAPicture) };
    let fx = fx.clamped();
    let base = base_key(key, fx);
    let level = wanted_level(bytes, need);
    if let Some(v) = PREFETCHED.with_borrow(|m| if m.is_empty() { None } else { m.get(&(level_key(&base, level), src_id(bytes))).cloned() }) {
        return v;
    }
    pixmap_at(bytes, &base, fx, level)
}

/// The cache key of a picture's pixels with `fx`: corrected pixels are cached apart from the
/// picture's own (the same picture can be shown both ways).
fn base_key(key: &str, fx: doc4me_doc::picfx::PicFx) -> String {
    if fx.changes_pixels() { format!("{key}#fx{},{}", fx.bright, fx.contrast) } else { key.to_string() }
}

/// The cache key of step `level`; step 0 (full size) and refusals are under the base key.
fn level_key(base: &str, level: u32) -> String {
    if level == 0 { base.to_string() } else { format!("{base}@{level}") }
}

/// The source allocation a decode belongs to (media keys are only names within one document).
fn src_id(src: &Arc<Vec<u8>>) -> usize {
    Arc::as_ptr(src) as usize
}

/// Largest exponent of the step a picture is kept at (a step of `1 << level` source pixels): past
/// 2^15 a side of a `Pixmap`, a `u16`, cannot shrink further.
const MAX_LEVEL: u32 = 15;

/// The step a picture `natural` pixels large is kept at to be drawn `need` device pixels large:
/// the largest power-of-two reduction whose box-averaged size still covers `need` on both
/// sides. 0 (full size) when it is drawn at its size or larger, or its size is unknown.
pub(crate) fn level_for(natural: Option<(u32, u32)>, need: (f64, f64)) -> u32 {
    let Some((w, h)) = natural else { return 0 };
    if !(need.0.is_finite() && need.1.is_finite()) {
        return 0;
    }
    let mut level = 0;
    while level < MAX_LEVEL && f64::from(w.div_ceil(2 << level)) >= need.0 && f64::from(h.div_ceil(2 << level)) >= need.1 {
        level += 1;
    }
    level
}

/// Device pixels the whole of a picture drawn into `r` (page points) under `view` covers, its
/// crop window included: the frame's sides under the view's axis scales (turns included), over
/// the share of the picture the crop shows.
pub(crate) fn picture_need(r: &kurbo::Rect, crop: [f32; 4], view: Affine) -> (f64, f64) {
    let c = view.as_coeffs();
    let [_, _, vis_w, vis_h] = doc4me_layout::crop_window(crop);
    (r.width() * c[0].hypot(c[1]) / vis_w, r.height() * c[2].hypot(c[3]) / vis_h)
}

fn wanted_level(src: &[u8], need: (f64, f64)) -> u32 {
    let natural = if need.0.is_finite() && need.1.is_finite() { image_size(src) } else { None };
    level_for(natural, need)
}

/// A pixmap whose samples represent `step` by `step` source blocks, with partial edge blocks.
#[derive(Clone)]
pub(crate) struct RasterLevel {
    pub(crate) pixmap: Arc<Pixmap>,
    source: (usize, usize),
    step: usize,
}

impl std::ops::Deref for RasterLevel {
    type Target = Pixmap;

    fn deref(&self) -> &Pixmap {
        &self.pixmap
    }
}

impl RasterLevel {
    fn full(pixmap: Arc<Pixmap>) -> Self {
        let source = (usize::from(pixmap.width()), usize::from(pixmap.height()));
        Self { pixmap, source, step: 1 }
    }

    /// The picture's sides in samples of this level: the source's sides over the step. The last
    /// sample of a side that is not a multiple of the step covers only part of one, so this is
    /// not the pixmap's size then; paint scales use it so every source pixel keeps its place.
    pub(crate) fn extent(&self) -> (f64, f64) {
        let step = self.step.max(1) as f64;
        ((self.source.0 as f64 / step).max(1.0), (self.source.1 as f64 / step).max(1.0))
    }

    fn reduce(self, factor: usize) -> Self {
        if factor == 1 {
            return self;
        }
        let pixmap = Arc::new(average_blocks(&self.pixmap, factor, self.source, self.step));
        Self { pixmap, source: self.source, step: self.step * factor }
    }

    fn at_level(self, level: u32) -> Self {
        let target = 1usize << level;
        let factor = if target.is_multiple_of(self.step) {
            target / self.step
        } else {
            // A picture larger than the whole cache may already be reduced by a different factor.
            // Keep at least the requested pixel size whenever the budget-sized copy allows it.
            let size = (self.source.0.div_ceil(target), self.source.1.div_ceil(target));
            reduction_factor(&self.pixmap, size)
        };
        self.reduce(factor)
    }

    fn cacheable(self) -> Self {
        let factor = if bitmap_bytes(&self.pixmap) <= CACHE_BYTES { 1 } else { shrink_factor(&self.pixmap, (CACHE_BYTES / 2 / 4) as u64) };
        self.reduce(factor)
    }
}

/// Decodes in progress, by base key and source: a render that needs a picture another render is
/// decoding waits for it and takes its pixels (at its own step), instead of decoding it again. The
/// slot keeps the whole decode only while someone waits on it.
type Slot = Arc<Mutex<Option<Decoded>>>;
type CachedRaster = Result<RasterLevel, Refusal>;

#[derive(Default)]
struct RasterCache {
    levels: MediaCache<CachedRaster>,
    decoding: HashMap<(String, usize), Slot>,
}

impl RasterCache {
    /// The refusal or nearest finer level. The caller reduces it after releasing the cache lock.
    fn get(&mut self, src: &Arc<Vec<u8>>, base: &str, level: u32) -> Option<(u32, CachedRaster)> {
        (0..=level).rev().find_map(|i| self.levels.get(&level_key(base, i), src).map(|v| (i, v)))
    }
}

fn images() -> &'static Mutex<RasterCache> {
    static C: std::sync::OnceLock<Mutex<RasterCache>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(RasterCache::default()))
}

/// Resolves a hit to the requested level; zooming out can use a finer cached pixmap.
fn resolve_hit(src: &Arc<Vec<u8>>, base: &str, level: u32, hit: (u32, CachedRaster)) -> Decoded {
    let (cached_level, result) = hit;
    let raster = result?;
    if cached_level == level {
        return Ok(raster);
    }
    let finer_step = raster.step;
    let raster = raster.at_level(level);
    Ok(if raster.step == finer_step { raster } else { store(src, base, level, raster) })
}

fn store(src: &Arc<Vec<u8>>, base: &str, level: u32, raster: RasterLevel) -> RasterLevel {
    let raster = raster.cacheable();
    lock(images()).levels.insert(&level_key(base, level), src, Ok(raster.clone()), bitmap_bytes(&raster.pixmap));
    raster
}

/// The picture `src` with `fx` at `level`: from the cache, from a decode another render has in
/// progress, or decoded here, once.
fn pixmap_at(src: &Arc<Vec<u8>>, base: &str, fx: doc4me_doc::picfx::PicFx, level: u32) -> Decoded {
    let (id, slot) = {
        // Check for a cached level and register a miss under the same lock used to retire slots.
        let mut cache = lock(images());
        if let Some(hit) = cache.get(src, base, level) {
            drop(cache);
            return resolve_hit(src, base, level, hit);
        }
        #[cfg(test)]
        ON_RASTER_MISS.with_borrow_mut(|hook| {
            if let Some(hook) = hook.take() {
                hook();
            }
        });
        let id = (base.to_string(), src_id(src));
        let slot = cache.decoding.entry(id.clone()).or_default().clone();
        (id, slot)
    };
    let out = {
        let mut full = lock(&slot);
        let hit = lock(images()).get(src, base, level);
        match hit {
            Some(hit) => resolve_hit(src, base, level, hit),
            None => {
                let decoded = full.get_or_insert_with(|| decode_full(src, fx)).clone();
                match decoded {
                    Ok(full) => Ok(store(src, base, level, full.at_level(level))),
                    Err(refusal) => {
                        lock(images()).levels.insert(base, src, Err(refusal.clone()), 0);
                        Err(refusal)
                    }
                }
            }
        }
    };
    // Each one lets go of the slot before looking, so the last one out always sees only the map's.
    let mine = Arc::downgrade(&slot);
    drop(slot);
    let mut cache = lock(images());
    if cache.decoding.get(&id).is_some_and(|s| std::ptr::eq(Arc::as_ptr(s), mine.as_ptr()) && Arc::strong_count(s) == 1) {
        cache.decoding.remove(&id);
    }
    out
}

/// Decodes a picture at its full size.
fn decode_full(src: &Arc<Vec<u8>>, fx: doc4me_doc::picfx::PicFx) -> Decoded {
    #[cfg(test)]
    lock(&DECODED).push((src_id(src), std::thread::current().id()));
    decode_pixmap_within(src, fx, doc4me_geom::MAX_DECODED_BYTES).map(|pm| RasterLevel::full(Arc::new(pm)))
}

/// Every full decode in tests, by source allocation and the thread it ran on ([`decodes`]).
#[cfg(test)]
pub(crate) static DECODED: Mutex<Vec<(usize, std::thread::ThreadId)>> = Mutex::new(Vec::new());

#[cfg(test)]
thread_local! {
    static ON_RASTER_MISS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    static FAIL_PREFETCH_SPAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How often `src` has been decoded in tests.
#[cfg(test)]
pub(crate) fn decodes(src: &Arc<Vec<u8>>) -> usize {
    lock(&DECODED).iter().filter(|(p, _)| *p == src_id(src)).count()
}

/// How often `src` has been decoded in tests on the calling thread.
#[cfg(test)]
pub(crate) fn decodes_here(src: &Arc<Vec<u8>>) -> usize {
    let here = std::thread::current().id();
    lock(&DECODED).iter().filter(|(p, t)| *p == src_id(src) && *t == here).count()
}

thread_local! {
    /// Pictures prepared ahead for the page this thread is drawing ([`prefetch`]), by step key and
    /// source, so the draw loop finds them even when the cache has had to let some go.
    static PREFETCHED: std::cell::RefCell<HashMap<(String, usize), Decoded>> = std::cell::RefCell::new(HashMap::new());
}

/// Drops the pictures [`prefetch`] prepared for a page once the page is drawn.
pub(crate) struct Prefetched;

impl Drop for Prefetched {
    fn drop(&mut self) {
        PREFETCHED.with_borrow_mut(HashMap::clear);
    }
}

/// One picture a page needs.
struct Job {
    src: Arc<Vec<u8>>,
    base: String,
    fx: doc4me_doc::picfx::PicFx,
    level: u32,
}

impl Job {
    fn key(&self) -> (String, usize) {
        (level_key(&self.base, self.level), src_id(&self.src))
    }
}

/// Holds cached pictures until the page is drawn and decodes two or more uncached pictures in
/// parallel. Nothing to do on the web (no threads) or on one core.
pub(crate) fn prefetch(doc: &Document, layers: &[(f32, Vec<Draw>)], view: Affine, visible: &kurbo::Rect) -> Prefetched {
    // One decoding thread a core; with one core there is nothing to win.
    static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let cores = *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, std::num::NonZero::get));
    let threads = if super::default_threads() == 0 { 1 } else { cores.min(usize::from(super::default_threads()) + 1) };
    prefetch_with_threads(doc, layers, view, visible, threads, doc4me_geom::MAX_DECODED_BYTES)
}

fn prefetch_with_threads(
    doc: &Document,
    layers: &[(f32, Vec<Draw>)],
    view: Affine,
    visible: &kurbo::Rect,
    threads: usize,
    mut decode_budget: u64,
) -> Prefetched {
    let guard = Prefetched;
    if threads < 2 {
        return guard;
    }
    let mut pictures = Vec::new();
    let mut seen = HashSet::new();
    for (_, items) in layers {
        for it in items {
            wanted(doc, it, view, visible, &mut pictures, &mut seen);
        }
    }
    let mut hits = Vec::new();
    let mut jobs = Vec::new();
    for j in pictures {
        if let Some(hit) = lock(images()).get(&j.src, &j.base, j.level) {
            hits.push((j, hit));
        } else {
            jobs.push(j);
        }
    }
    // Keep references to all discovery hits before any derived level or decoded picture can
    // evict them. In particular, dropping a finer level here must not cause another full decode.
    PREFETCHED.with_borrow_mut(|m| m.extend(hits.into_iter().map(|(j, hit)| (j.key(), resolve_hit(&j.src, &j.base, j.level, hit)))));
    if jobs.len() < 2 {
        return guard;
    }
    // Reserve the shared decoder's peak for each cold picture, including the pixels kept for
    // drawing. Pictures beyond this combined budget are still available to the serial draw loop.
    jobs.retain(|job| {
        let Ok(probe) = doc4me_geom::picture::probe(&job.src) else { return false };
        let Some(remaining) = decode_budget.checked_sub(probe.peak_bytes()) else { return false };
        decode_budget = remaining;
        true
    });
    if jobs.len() < 2 {
        return guard;
    }

    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(jobs.len()));
    let worker = || {
        while let Some(j) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let v = pixmap_at(&j.src, &j.base, j.fx, j.level);
            lock(&done).push((j.key(), v));
        }
    };
    std::thread::scope(|s| {
        for _ in 0..jobs.len().min(threads) {
            if spawn_prefetch_worker(s, worker).is_err() {
                worker();
                break;
            }
        }
    });
    let done = done.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    PREFETCHED.with_borrow_mut(|m| m.extend(done));
    guard
}

fn spawn_prefetch_worker<'scope, 'env>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    worker: impl FnOnce() + Send + 'scope,
) -> std::io::Result<()> {
    #[cfg(test)]
    if FAIL_PREFETCH_SPAWN.with(|fail| fail.replace(false)) {
        return Err(std::io::ErrorKind::WouldBlock.into());
    }
    std::thread::Builder::new().spawn_scoped(scope, worker).map(|_| ())
}

/// Collects the raster pictures `it` draws, walking it as `draw` does: the same view
/// through turns and rotations, the same culling by `visible` and clips, metafiles left out.
fn wanted(doc: &Document, it: &Draw, view: Affine, visible: &kurbo::Rect, jobs: &mut Vec<Job>, seen: &mut HashSet<(String, usize)>) {
    match it {
        Draw::Figure { draws, .. } => {
            for d in draws {
                wanted(doc, d, view, visible, jobs, seen);
            }
        }
        Draw::Image { rect, media, crop, fx, .. } => {
            let r = super::kurbo_rect(rect);
            let Some(src) = doc.media.get(media) else { return };
            if !r.overlaps(*visible) || craft_metafile::is_metafile(src) {
                return;
            }
            let fx = fx.clamped();
            let base = base_key(media, fx);
            let level = wanted_level(src, picture_need(&r, *crop, view));
            let job = Job { src: src.clone(), base, fx, level };
            if seen.insert(job.key()) {
                jobs.push(job);
            }
        }
        Draw::Clip { rect, items } => {
            let r = super::kurbo_rect(rect);
            if !r.is_finite() || !r.overlaps(*visible) {
                return;
            }
            let local = r.intersect(*visible);
            for it in items {
                wanted(doc, it, view, &local, jobs, seen);
            }
        }
        Draw::Turned { x, y, turn, items } => {
            let m = Affine::new(Draw::turn_matrix(*turn, *x, *y).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                wanted(doc, it, view * m, &local, jobs, seen);
            }
        }
        Draw::Rotated { cx, cy, spin, items } => {
            let m = Affine::new(spin.matrix(*cx, *cy).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                wanted(doc, it, view * m, &local, jobs, seen);
            }
        }
        _ => {}
    }
}

/// A decoded picture at a size the media cache keeps. One too large for the whole cache is
/// box-averaged down to half of it, so it is decoded once instead of on every render (#3665); pages
/// draw it scaled to its frame either way.
#[cfg(test)]
pub(crate) fn cacheable(pm: Arc<Pixmap>) -> Arc<Pixmap> {
    RasterLevel::full(pm).cacheable().pixmap
}

/// The largest whole reduction factor that keeps `pm` at least `size`.
fn reduction_factor(pm: &Pixmap, size: (usize, usize)) -> usize {
    let (w, h) = (usize::from(pm.width()), usize::from(pm.height()));
    let (tw, th) = (size.0.max(1), size.1.max(1));
    let fits = |k: usize| w.div_ceil(k) >= tw && h.div_ceil(k) >= th;
    let mut k = (w / tw).min(h / th).max(1);
    while k > 1 && !fits(k) {
        k -= 1;
    }
    while fits(k + 1) && k < w.max(h) {
        k += 1;
    }
    k
}

/// `pm` averaged over square blocks, the smallest whole number of pixels a side that brings it to
/// at most `max_pixels`; None when it already fits or none are allowed. Premultiplied pixels
/// average without colour fringes.
pub(crate) fn shrink(pm: &Pixmap, max_pixels: u64) -> Option<Pixmap> {
    let k = shrink_factor(pm, max_pixels);
    (k > 1).then(|| average_blocks(pm, k, (usize::from(pm.width()), usize::from(pm.height())), 1))
}

fn shrink_factor(pm: &Pixmap, max_pixels: u64) -> usize {
    let (w, h) = (usize::from(pm.width()), usize::from(pm.height()));
    if (w * h) as u64 <= max_pixels || max_pixels == 0 {
        return 1;
    }
    let mut k = (((w * h) as f64 / max_pixels as f64).sqrt().ceil() as usize).max(2);
    while (w.div_ceil(k) * h.div_ceil(k)) as u64 > max_pixels {
        k += 1;
    }
    k
}

fn row_band_bytes(row_bytes: usize, height: usize, factor: usize) -> usize {
    row_bytes * height.min(factor)
}

/// Average `k` × `k` blocks of premultiplied samples. Full samples have equal weight, and a
/// partial sample on the bottom or right represents only the source pixels it covers.
fn average_blocks(pm: &Pixmap, k: usize, source: (usize, usize), step: usize) -> Pixmap {
    let (w, h) = (usize::from(pm.width()), usize::from(pm.height()));
    let (nw, nh) = (w.div_ceil(k), h.div_ceil(k));
    let tail_w = source.0 - (w - 1) * step;
    let tail_h = source.1 - (h - 1) * step;
    let row_bytes = w * 4;
    let mut out = Vec::with_capacity(nw * nh);
    let mut cols = vec![0u32; row_bytes];
    for (oy, band) in pm.data_as_u8_slice().chunks(row_band_bytes(row_bytes, h, k)).enumerate() {
        cols.fill(0);
        for row in band.chunks_exact(row_bytes) {
            for (c, &v) in cols.iter_mut().zip(row) {
                *c += u32::from(v);
            }
        }
        let rows = (h - oy * k).min(k);
        let weight_y = if oy + 1 == nh && tail_h != step {
            let last_row = &band[band.len() - row_bytes..];
            for (sum, &last) in cols.iter_mut().zip(last_row) {
                let last = u32::from(last);
                *sum = (*sum - last) * step as u32 + last * tail_h as u32;
            }
            (rows - 1) * step + tail_h
        } else {
            rows
        };
        for (ox, block) in cols.chunks(4 * k).enumerate() {
            let mut sum = [0u64; 4];
            for px in block.as_chunks::<4>().0 {
                for (s, v) in sum.iter_mut().zip(px) {
                    *s += u64::from(*v);
                }
            }
            let columns = (w - ox * k).min(k);
            let weight_x = if ox + 1 == nw && tail_w != step {
                let last_column = &block[block.len() - 4..];
                for (sum, &last) in sum.iter_mut().zip(last_column) {
                    let last = u64::from(last);
                    *sum = (*sum - last) * step as u64 + last * tail_w as u64;
                }
                (columns - 1) * step + tail_w
            } else {
                columns
            };
            let n = weight_x as u64 * weight_y as u64;
            let [r, g, b, a] = sum.map(|s| ((s + n / 2) / n) as u8);
            out.push(vello_cpu::color::PremulRgba8 { r, g, b, a });
        }
    }
    Pixmap::from_parts(out, nw as u16, nh as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kurbo_rect;

    fn encode(img: &image::DynamicImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn add_raster(doc: &mut Document, key: &str, img: image::RgbImage) {
        let png = encode(&image::DynamicImage::from(img));
        doc.media.insert(key.to_string(), Arc::new(png));
    }

    fn prefetch_fixture(keys: &[&str]) -> (Document, Vec<Draw>, kurbo::Rect) {
        let mut doc = Document::new();
        let rect = doc4me_geom::Rect::new(0.0, 0.0, 8.0, 8.0);
        let draws = keys
            .iter()
            .map(|&key| {
                add_raster(&mut doc, key, image::RgbImage::new(8, 8));
                Draw::Image {
                    rect,
                    media: key.to_string(),
                    link: None,
                    crop: [0.0; 4],
                    alpha: 1.0,
                    alt: String::new(),
                    fx: Default::default(),
                    decorative: false,
                }
            })
            .collect();
        (doc, draws, kurbo_rect(&rect))
    }

    #[test]
    fn prefetch_limits_the_combined_decode_peak_of_cold_pictures() {
        let keys = ["budget-first.png", "budget-second.png", "budget-third.png"];
        let (doc, draws, visible) = prefetch_fixture(&keys);
        let per_picture = doc4me_geom::picture::probe(&doc.media[keys[0]]).unwrap().peak_bytes();
        let _held = prefetch_with_threads(&doc, &[(1.0, draws)], Affine::IDENTITY, &visible, 3, 2 * per_picture);
        PREFETCHED.with_borrow(|pictures| {
            assert_eq!(pictures.len(), 2);
            for key in &keys[..2] {
                assert!(pictures[&(key.to_string(), src_id(&doc.media[*key]))].is_ok());
            }
        });
        assert!(pixmap_for(&doc, keys[2], Default::default(), (8.0, 8.0)).is_ok(), "the remaining picture is decoded by the draw loop");
    }

    #[test]
    fn prefetch_falls_back_to_the_caller_when_a_worker_cannot_start() {
        let keys = ["fallback-first.png", "fallback-second.png"];
        let (doc, draws, visible) = prefetch_fixture(&keys);
        let before = keys.map(|key| decodes_here(&doc.media[key]));
        FAIL_PREFETCH_SPAWN.with(|fail| fail.set(true));
        let held = prefetch_with_threads(&doc, &[(1.0, draws)], Affine::IDENTITY, &visible, 2, doc4me_geom::MAX_DECODED_BYTES);
        for (key, before) in keys.into_iter().zip(before) {
            assert_eq!(decodes_here(&doc.media[key]) - before, 1);
        }
        assert_eq!(PREFETCHED.with_borrow(HashMap::len), 2);
        drop(held);
        assert!(PREFETCHED.with_borrow(HashMap::is_empty));
    }

    #[test]
    fn prefetch_clears_discovery_hits_when_a_decode_panics() {
        let keys = ["unwind-warm.png", "unwind-first.png", "unwind-second.png"];
        let (doc, draws, visible) = prefetch_fixture(&keys);
        pixmap_for(&doc, keys[0], Default::default(), (8.0, 8.0)).unwrap();
        FAIL_PREFETCH_SPAWN.with(|fail| fail.set(true));
        ON_RASTER_MISS.with_borrow_mut(|hook| {
            *hook = Some(Box::new(|| {
                assert_eq!(PREFETCHED.with_borrow(HashMap::len), 1);
                panic!("injected decode failure");
            }));
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prefetch_with_threads(&doc, &[(1.0, draws)], Affine::IDENTITY, &visible, 2, doc4me_geom::MAX_DECODED_BYTES)
        }));
        let failure = result.err().expect("the decode unwound");
        assert_eq!(failure.downcast_ref::<&str>(), Some(&"injected decode failure"));
        assert!(PREFETCHED.with_borrow(HashMap::is_empty));
    }

    #[test]
    fn a_cold_picture_uses_the_selected_power_of_two_blocks() {
        let key = "cold-power-of-two.png";
        let mut doc = Document::new();
        let img = image::RgbImage::from_fn(255, 255, |x, _| image::Rgb([if x >= 128 { 255 } else { 0 }; 3]));
        add_raster(&mut doc, key, img);
        let pm = pixmap_for(&doc, key, Default::default(), (2.0, 2.0)).unwrap();
        assert_eq!((pm.width(), pm.height()), (2, 2));
        assert!(pm.data()[0].r < 2 && pm.data()[1].r > 253, "the white half stays in the second block");
    }

    #[test]
    fn zooming_out_weights_the_partial_edge_samples() {
        let mut doc = Document::new();
        let (warm, cold) = ("weighted-warm.png", "weighted-cold.png");
        let img = image::RgbImage::from_fn(7, 7, |x, y| image::Rgb([if x == 6 || y == 6 { 255 } else { 0 }; 3]));
        add_raster(&mut doc, warm, img.clone());
        add_raster(&mut doc, cold, img);
        let finer = pixmap_for(&doc, warm, Default::default(), (4.0, 4.0)).unwrap();
        assert_eq!((finer.width(), finer.height()), (4, 4));
        let direct = pixmap_for(&doc, cold, Default::default(), (2.0, 2.0)).unwrap();
        let from_cache = pixmap_for(&doc, warm, Default::default(), (2.0, 2.0)).unwrap();
        assert_eq!((from_cache.width(), from_cache.height()), (2, 2));
        assert!(direct.data().iter().zip(from_cache.data()).all(|(direct, cached)| direct.r.abs_diff(cached.r) <= 1));
    }

    #[test]
    fn a_wide_single_row_picture_averages_a_band_that_fits_on_wasm() {
        let key = "wide-row-tiny-frame.png";
        let mut doc = Document::new();
        let img = image::RgbImage::from_fn(32768, 1, |x, _| image::Rgb([if x % 2 == 0 { 0 } else { 255 }; 3]));
        add_raster(&mut doc, key, img);
        // On 64-bit hosts the old multiplication did not overflow, but included rows that did not exist.
        assert_eq!(row_band_bytes(32768 * 4, 1, 32768), 32768 * 4);
        let pm = pixmap_for(&doc, key, Default::default(), (1.0, 1.0)).unwrap();
        assert_eq!((pm.width(), pm.height()), (1, 1));
        assert!(pm.data()[0].r.abs_diff(128) <= 1, "the single pixel averages the full width");
    }

    #[test]
    fn prefetch_holds_a_discovery_hit_after_its_cache_entries_are_evicted() {
        let key = "held-through-eviction.png";
        let mut doc = Document::new();
        add_raster(&mut doc, key, image::RgbImage::new(32, 32));
        let src = &doc.media[key];
        let before = decodes(src);
        pixmap_for(&doc, key, Default::default(), (16.0, 16.0)).unwrap();
        let rect = doc4me_geom::Rect::new(0.0, 0.0, 8.0, 8.0);
        let draw = Draw::Image {
            rect,
            media: key.to_string(),
            link: None,
            crop: [0.0; 4],
            alpha: 1.0,
            alt: String::new(),
            fx: Default::default(),
            decorative: false,
        };
        let _held = prefetch_with_threads(&doc, &[(1.0, vec![draw])], Affine::IDENTITY, &kurbo_rect(&rect), 2, doc4me_geom::MAX_DECODED_BYTES);
        {
            // Evict only this picture's entries to avoid disturbing independent render tests.
            let mut cache = lock(images());
            for level in 0..=2 {
                if let Some(entry) = cache.levels.map.remove(&level_key(key, level)) {
                    cache.levels.bytes -= entry.size;
                }
            }
        }
        let on_draw = pixmap_for(&doc, key, Default::default(), (8.0, 8.0)).unwrap();
        assert_eq!((on_draw.width(), on_draw.height()), (8, 8));
        assert_eq!(decodes(src) - before, 1, "the page keeps the derived level for drawing");
    }

    #[test]
    fn a_finer_request_can_register_before_an_overlapping_decode_retires() {
        let key = "overlapping-different-levels.png";
        let mut doc = Document::new();
        add_raster(&mut doc, key, image::RgbImage::new(32, 32));
        let src = &doc.media[key];
        let before = decodes(src);
        let id = (key.to_string(), src_id(src));
        // Keep the coarse caller's slot alive after it stores the coarse level, just before retirement.
        let coarse = lock(images()).decoding.entry(id.clone()).or_default().clone();
        pixmap_for(&doc, key, Default::default(), (8.0, 8.0)).unwrap();
        std::thread::scope(|scope| {
            let (missed, ready) = std::sync::mpsc::channel();
            let (resume, wait) = std::sync::mpsc::channel();
            let doc = &doc;
            let finer = scope.spawn(move || {
                ON_RASTER_MISS.with_borrow_mut(|hook| {
                    *hook = Some(Box::new(move || {
                        missed.send(()).unwrap();
                        wait.recv().unwrap();
                    }));
                });
                pixmap_for(doc, key, Default::default(), (32.0, 32.0)).unwrap()
            });
            ready.recv().unwrap();
            drop(coarse);
            // In a split lookup and registration, the coarse caller could retire the slot now.
            if let Ok(mut cache) = images().try_lock() {
                cache.decoding.remove(&id);
            }
            resume.send(()).unwrap();
            assert_eq!(finer.join().unwrap().width(), 32);
        });
        assert_eq!(decodes(src) - before, 1, "the finer request shares the original full decode");
    }
}
