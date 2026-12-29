//! Decoded pictures: what the cache keeps and lets go, the size pictures are kept at, and decoding
//! the ones a page needs ahead.

use super::*;
use crate::media::*;
use doc4me_layout::display::page_display;
use doc4me_layout::{LayoutCache, LayoutOptions, layout};
use vello_cpu::Pixmap;

fn encode(img: image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[test]
fn media_cache_only_hits_the_same_allocation() {
    let mut c: MediaCache<u32> = MediaCache::default();
    let a = Arc::new(vec![1u8, 2, 3]);
    let b = Arc::new(vec![1u8, 2, 3]);
    c.insert("pic", &a, 7, 3);
    assert_eq!(c.get("pic", &a), Some(7));
    assert_eq!(c.get("pic", &b), None, "equal bytes in another allocation are another picture");
    drop(a);
    assert_eq!(c.get("pic", &Arc::new(vec![1u8, 2, 3])), None, "a freed source's address isn't reused");
}

#[test]
fn media_cache_is_bounded_by_bytes_and_evicts_lru() {
    let mut c: MediaCache<u32> = MediaCache::default();
    let src = Arc::new(vec![0u8]);
    let third = CACHE_BYTES / 3;
    c.insert("a", &src, 1, third);
    c.insert("b", &src, 2, third);
    // Touch "a" so "b" becomes the least recently used entry.
    assert_eq!(c.get("a", &src), Some(1));
    c.insert("c", &src, 3, CACHE_BYTES / 2);
    assert_eq!(c.get("a", &src), Some(1), "recently used entry stays cached");
    assert_eq!(c.get("b", &src), None, "least recently used entry is evicted to make room");
    assert_eq!(c.get("c", &src), Some(3));
    assert!(c.bytes <= CACHE_BYTES);
    c.insert("huge", &src, 4, CACHE_BYTES + 1);
    assert_eq!(c.get("huge", &src), None, "a value over the whole budget is not kept");
}

#[test]
fn media_cache_prunes_dropped_sources_and_lets_sources_go() {
    let mut c: MediaCache<Option<u32>> = MediaCache::default();
    let src = Arc::new(vec![0u8; 1000]);
    c.insert("broken", &src, None, 0);
    c.insert("pic", &src, Some(1), 24);
    assert_eq!(c.bytes, 24, "an entry counts what it decoded to");
    assert_eq!(Arc::strong_count(&src), 1, "and doesn't keep its source alive");
    // A source over the whole budget is cached by what it decoded to (calloc'd, so cheap), so a
    // broken one isn't decoded again on every render either.
    let huge = Arc::new(vec![0u8; CACHE_BYTES + 1]);
    c.insert("huge", &huge, None, 0);
    assert_eq!(c.get("huge", &huge), Some(None));
    assert_eq!(CACHE_BYTES * 2, 256 * 1024 * 1024, "the image and vector caches share about 256 MB");

    let live = Arc::new(vec![1u8]);
    let dead = Arc::new(vec![2u8]);
    let half = CACHE_BYTES / 2 + 1;
    c.insert("live", &live, Some(2), half);
    c.insert("dead", &dead, Some(3), half / 2);
    drop(dead);
    // Inserting another half-budget entry prunes the dropped source without evicting "live".
    c.insert("live2", &live, Some(4), half / 2);
    assert_eq!(c.get("live", &live), Some(Some(2)), "live entry kept when dropped source is reclaimed");
    assert_eq!(c.get("live2", &live), Some(Some(4)));
}

/// `rgb_jpeg` with `tag` in a comment segment, so each copy is a picture of its own (the document
/// keeps equal bytes once).
fn photo(rgb_jpeg: &[u8], tag: u8) -> Vec<u8> {
    let mut jpeg = rgb_jpeg.to_vec();
    jpeg.splice(2..2, [0xFF, 0xFE, 0, 3, tag]);
    jpeg
}

/// Adds `bytes` to `d` under `name`: a media name no other test uses, as the picture cache is
/// shared by every test running at once.
fn add_named(d: &mut Document, name: String, bytes: Vec<u8>) -> String {
    d.media.insert(name.clone(), Arc::new(bytes));
    name
}

/// A `w` × `h` JPEG with detail in it.
fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let rgb: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x / 16) as u8, (y / 12) as u8, ((x ^ y) & 0xFF) as u8])).collect();
    encode(image::RgbImage::from_raw(w, h, rgb).unwrap().into(), image::ImageFormat::Jpeg)
}

/// An inline picture `w` × `h` points.
fn inline_picture(media: String, w: f32, h: f32, crop: [f32; 4]) -> doc4me_doc::para::InlineObject {
    doc4me_doc::para::InlineObject::Image { media, w, h, alt: String::new(), float: Default::default(), crop, ole: None, video: None }
}

/// A paragraph holding `objects`.
fn picture_paragraph(objects: Vec<doc4me_doc::para::InlineObject>) -> Arc<doc4me_doc::Block> {
    let mut p = doc4me_doc::Paragraph::new();
    for o in objects {
        p.insert_object(0, o, &Default::default()).unwrap();
    }
    doc4me_doc::para_block(p)
}

/// Seven phone photos (one with sides that are not a multiple of the reduction), one a page, are
/// far more than the picture cache holds at full size. Kept at the size they are drawn at, they
/// are decoded once: zooming out reuses them and drawing the pages again decodes nothing.
#[test]
fn photo_pages_redraw_without_decoding_again() {
    let (full, odd) = (jpeg(4032, 3024), jpeg(4031, 3023));
    let mut d = Document::new();
    let keys: Vec<String> =
        (0..7u8).map(|i| add_named(&mut d, format!("redraw-photo{i}.jpg"), photo(if i == 6 { &odd } else { &full }, i))).collect();
    d.body = keys.iter().map(|k| picture_paragraph(vec![inline_picture(k.clone(), 450.0, 500.0, [0.0; 4])])).collect();
    let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &doc4me_layout::LayoutOptions::default());
    assert!(l.pages.len() >= 7, "a photo a page");
    let srcs: Vec<Arc<Vec<u8>>> = keys.iter().map(|k| d.media[k].clone()).collect();
    let before: usize = srcs.iter().map(decodes).sum();
    let count = || srcs.iter().map(decodes).sum::<usize>() - before;
    let opts = RenderOptions::default();
    let render_all = |scale: f32| {
        for p in &l.pages {
            render_page(&d, p, scale, &opts);
        }
    };
    render_all(1.0);
    assert_eq!(count(), 7, "each photo decoded once");
    render_all(0.5);
    assert_eq!(count(), 7, "zooming out reduces the pictures already kept");
    render_all(1.0);
    render_all(0.5);
    assert_eq!(count(), 7, "drawn again at the same zoom: nothing decoded");
}

/// The same picture drawn by several renders at once (a header photo on pages rendered side by
/// side, and the whole page beside a part of it at the same zoom) is decoded once; the others wait for it.
#[test]
fn a_picture_drawn_by_concurrent_renders_is_decoded_once() {
    let mut d = Document::from_text(&"line\n".repeat(300));
    let key = add_named(&mut d, "concurrent-photo.jpg".into(), photo(&jpeg(4032, 3024), 200));
    let id = d.add_part(doc4me_doc::PartKind::Header, vec![picture_paragraph(vec![inline_picture(key.clone(), 200.0, 150.0, [0.0; 4])])]);
    d.last_section.headers.default = Some(id);
    let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &doc4me_layout::LayoutOptions::default());
    assert!(l.pages.len() >= 4);
    let src = d.media[&key].clone();
    let before = decodes(&src);
    let opts = RenderOptions::default();
    let start = std::sync::Barrier::new(5);
    std::thread::scope(|s| {
        for p in &l.pages[..4] {
            s.spawn(|| {
                start.wait();
                render_page(&d, p, 1.0, &opts);
            });
        }
        s.spawn(|| {
            start.wait();
            render_area(&d, &l.pages[0], 0.0, 0.0, 400.0, 250.0, 1.0, &opts);
        });
    });
    assert_eq!(decodes(&src) - before, 1);
}

/// A page's new pictures are decoded ahead, off the drawing thread, at the size the draw loop
/// asks for (crop included), so drawing the page decodes none of them again.
#[test]
fn pictures_decoded_ahead_are_the_ones_drawn() {
    let mut d = Document::new();
    let pic = jpeg(1600, 1200);
    let keys: Vec<String> = (0..4u8).map(|i| add_named(&mut d, format!("ahead-photo{i}.jpg"), photo(&pic, i))).collect();
    let crops = [[0.0; 4], [0.25, 0.0, 0.25, 0.0], [0.0, 0.3, 0.0, 0.3], [0.1, 0.1, 0.1, 0.1]];
    d.body = vec![picture_paragraph(keys.iter().zip(crops).map(|(k, c)| inline_picture(k.clone(), 100.0, 75.0, c)).collect())];
    let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &doc4me_layout::LayoutOptions::default());
    let srcs: Vec<Arc<Vec<u8>>> = keys.iter().map(|k| d.media[k].clone()).collect();
    let before: Vec<usize> = srcs.iter().map(decodes).collect();
    render_page(&d, &l.pages[0], 1.5, &RenderOptions::default());
    let after: Vec<usize> = srcs.iter().map(decodes).collect();
    assert!(before.iter().zip(&after).all(|(b, a)| a - b == 1), "{before:?} {after:?}");
    if std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
        assert!(srcs.iter().all(|s| decodes_here(s) == 0), "decoded on worker threads");
    }
}

/// A picture drawn at its full size or larger is kept whole (when it fits the cache), the same
/// pixels as decoding it; one drawn smaller is kept at the power-of-two step that still covers it.
#[test]
fn pictures_are_kept_whole_unless_drawn_smaller() {
    let img = image::RgbaImage::from_fn(64, 48, |x, y| image::Rgba([(x * 7 + y) as u8, (y * 5) as u8, (x * y) as u8, (x * 3 + 40) as u8]));
    let png = encode(image::DynamicImage::from(img), image::ImageFormat::Png);
    let mut d = Document::new();
    let key = add_named(&mut d, "kept-whole.png".into(), png.clone());
    let whole = decode_pixmap(&png).unwrap();
    let px = |p: &vello_cpu::Pixmap| p.data().iter().map(|q| [q.r, q.g, q.b, q.a]).collect::<Vec<_>>();
    for need in [(64.0, 48.0), (64.0, 30.0), (300.0, 200.0)] {
        let pm = pixmap_for(&d, &key, Default::default(), need).unwrap();
        assert_eq!((pm.width(), pm.height()), (64, 48), "{need:?}");
        assert_eq!(px(&pm), px(&whole), "{need:?}");
    }
    for need in [(31.0, 24.0), (16.0, 12.0)] {
        let pm = pixmap_for(&d, &key, Default::default(), need).unwrap();
        let (w, h) = (f64::from(pm.width()), f64::from(pm.height()));
        assert!(w >= need.0 && h >= need.1 && w < 64.0 && w < 2.0 * need.0 + 1.0, "{need:?}: {w} x {h}");
    }
}

/// A picture drawn at a quarter of its size shows its box average, not a few of its pixels:
/// stripes one column in four are a flat 1/4 grey, within one level of a box filter of the
/// decoded picture.
#[test]
fn a_picture_drawn_smaller_matches_its_box_average() {
    let img = image::RgbImage::from_fn(512, 128, |x, _| if x % 4 == 3 { image::Rgb([255, 255, 255]) } else { image::Rgb([0, 0, 0]) });
    let png = encode(image::DynamicImage::from(img), image::ImageFormat::Png);
    let mut d = Document::new();
    let media = add_named(&mut d, "box-average.png".into(), png.clone());
    let full = decode_pixmap(&png).unwrap();
    let rect = doc4me_geom::Rect::new(0.0, 0.0, 128.0, 32.0);
    let item = Draw::Image { rect, media, link: None, crop: [0.0; 4], alpha: 1.0, alt: String::new(), fx: Default::default(), decorative: false };
    let r = render_items(&d, &[item], rect, 1.0, &RenderOptions::default());
    for y in 1..31u32 {
        for x in 1..127u32 {
            let mut sum = 0u32;
            for dy in 0..4 {
                for dx in 0..4 {
                    sum += u32::from(full.data()[((y * 4 + dy) * 512 + x * 4 + dx) as usize].r);
                }
            }
            let want = sum as f64 / 16.0;
            let got = f64::from(r.pixel(x, y)[0]);
            assert!((got - want).abs() <= 1.0, "({x}, {y}): {got} against {want}");
        }
    }
}

/// The one-pass premultiply gives the pixels of widening to RGBA8, applying brightness and
/// contrast and premultiplying, for every 8-bit layout a decoder gives (sizes with odd tails).
#[test]
fn one_pass_premultiply_matches_rgba_then_premultiply() {
    use image::DynamicImage as D;
    let v = |x: u32, y: u32, c: u32| ((x * 37 + y * 101 + c * 59) % 256) as u8;
    let (w, h) = (17, 3);
    let images = [
        D::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| image::Rgb([v(x, y, 0), v(x, y, 1), v(x, y, 2)]))),
        D::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([v(x, y, 0), v(x, y, 1), v(x, y, 2), v(x, y, 3)]))),
        D::ImageLumaA8(image::GrayAlphaImage::from_fn(w, h, |x, y| image::LumaA([v(x, y, 0), v(x, y, 3)]))),
        D::ImageLuma8(image::GrayImage::from_fn(w, h, |x, y| image::Luma([v(x, y, 0)]))),
        D::ImageRgba16(image::ImageBuffer::from_fn(w, h, |x, y| image::Rgba([u16::from(v(x, y, 0)) * 257, 9, 65535, u16::from(v(x, y, 3)) * 257]))),
    ];
    let px = |p: &vello_cpu::Pixmap| p.data().iter().map(|q| [q.r, q.g, q.b, q.a]).collect::<Vec<_>>();
    for fx in [doc4me_doc::picfx::PicFx::default(), doc4me_doc::picfx::PicFx::new(40_000, -40_000, 0)] {
        for img in &images {
            let mut rgba = img.to_rgba8();
            fx.apply_rgba(&mut rgba);
            let want = premul_pixmap(w, h, rgba.as_raw()).unwrap();
            assert_eq!(px(&premul_image(img.clone(), fx).unwrap()), px(&want), "{:?}", img.color());
        }
    }
}

/// A wave stroke starting around 1e20 never advanced (`x + step == x`), pushing curves until memory ran out.
#[test]
fn wave_stroke_at_a_huge_coordinate_ends() {
    assert!(wave_path(1e20, 2e20, 0.0, 1.0).elements().len() < 3);
    assert!(wave_path(0.0, 1e20, 0.0, 1.0).elements().len() < 20_100);
    assert!(wave_path(0.0, 100.0, 0.0, 1.0).elements().len() > 10);
}

/// A tiled page picture repeats at its natural size at any zoom, also when it is kept reduced
/// by a step that does not divide its sides (101 px at half size: a tile every 37.875 px).
#[test]
fn tiled_page_picture_repeats_at_its_natural_size_when_zoomed_out() {
    let tile = image::RgbaImage::from_fn(101, 8, |x, _| if x < 4 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) });
    let png = encode(image::DynamicImage::from(tile), image::ImageFormat::Png);
    let mut d = Document::new();
    d.media.insert("bg.png".into(), Arc::new(png));
    d.settings.page_picture = Some(doc4me_doc::PagePicture { media: "bg.png".into(), fill_type: "tile".into(), title: String::new() });
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let img = render_page(&d, &l.pages[0], 0.5, &RenderOptions::default());
    let row = |x: u32| img.pixels[((100 * img.width + x) * 4) as usize];
    let starts: Vec<u32> = (1..img.width).filter(|&x| row(x) < 128 && row(x - 1) >= 128).collect();
    assert!(starts.len() >= 6, "{starts:?}");
    for (k, x) in starts.iter().enumerate() {
        let want = (k + 1) as f64 * 37.875;
        assert!((f64::from(*x) - want).abs() <= 1.5, "band {k} starts at {x}, want {want}: {starts:?}");
    }
}

/// #3665: a picture too large for the whole cache is kept at half of it, so it is cached
/// instead of decoded again on every render.
#[test]
fn pictures_too_large_for_the_cache_are_kept_smaller() {
    let px = vello_cpu::color::PremulRgba8 { r: 40, g: 80, b: 120, a: 200 };
    // 6000 × 6000 is 144 MB of RGBA, past the 128 MB cache.
    let big = Pixmap::from_parts(vec![px; 6000 * 6000], 6000, 6000);
    let small = cacheable(Arc::new(big));
    let bytes = small.width() as usize * small.height() as usize * 4;
    assert!(bytes <= CACHE_BYTES / 2, "{} x {}", small.width(), small.height());
    assert!(small.width() >= 3000 && small.width() == small.height(), "aspect kept");
    assert!(small.data().iter().all(|p| (p.r, p.g, p.b, p.a) == (40, 80, 120, 200)), "flat stays flat");
    let mut cache = MediaCache::default();
    // A source file larger than the whole cache (an uncompressed BMP, say) doesn't count against it.
    let src = Arc::new(vec![0u8; CACHE_BYTES + 1]);
    cache.insert("big", &src, Some(small), bytes);
    assert!(cache.get("big", &src).is_some(), "cached");
    // Pictures the cache holds as they are keep their size.
    assert_eq!(cacheable(Arc::new(Pixmap::from_parts(vec![px; 100 * 50], 100, 50))).width(), 100);
}

/// #299: the caret's background is the page colour, a highlight, or the dark page.
#[test]
fn background_at_caret_follows_page_colour_highlight_and_dark_mode() {
    use doc4me_doc::Pos;
    use doc4me_doc::props::Highlight;
    let mut d = Document::from_text("Hello Doc4Me");
    let mid = |d: &Document, off: usize| {
        let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
        let c = l.caret_on(&Pos::body(0, off), 0).unwrap();
        let page = l.pages[c.page].clone();
        (page, c.x, c.top + c.height / 2.0)
    };
    let light = RenderOptions::default();
    let dark = RenderOptions { dark: true, ..Default::default() };
    let (page, x, y) = mid(&d, 2);
    assert_eq!(background_at(&d, &page, &light, x, y), Rgb::WHITE);
    assert_eq!(background_at(&d, &page, &dark, x, y), Rgb(DARK_PAPER, DARK_PAPER, DARK_PAPER));
    assert_eq!(background_at(&d, &page, &light, f32::NAN, f32::INFINITY), Rgb::WHITE, "junk points fall back to the paper");
    d.settings.page_color = Some(Rgb(0x10, 0x10, 0x40));
    assert_eq!(background_at(&d, &page, &light, x, y), Rgb(0x10, 0x10, 0x40));
    d.settings.page_color = None;
    d.format_range(&Pos::body(0, 0), &Pos::body(0, 5), &|c| c.highlight = Some(Highlight::Black)).unwrap();
    let (page, x, y) = mid(&d, 2);
    assert_eq!(background_at(&d, &page, &light, x, y), Rgb::BLACK, "inside the highlight");
    let (page, x, y) = mid(&d, 9);
    assert_eq!(background_at(&d, &page, &light, x, y), Rgb::WHITE, "past the highlight");
}

/// #299: a filled shape colours the caret's background only inside its outline: an
/// ellipse's corner shows what lies beneath, its centre the fill.
#[test]
fn background_follows_a_shapes_outline_not_its_box() {
    let opts = RenderOptions::default();
    let ellipse = Draw::Shape {
        rect: doc4me_geom::Rect::new(100.0, 100.0, 200.0, 100.0),
        kind: ShapeKind::Ellipse,
        fill: Some(Rgb::BLACK),
        stroke: None,
        stroke_width: 0.0,
        effects: Default::default(),
        corner: None,
        look: Default::default(),
    };
    let at = |x: f32, y: f32| {
        let mut bg = [255.0; 3];
        blend_backgrounds(std::slice::from_ref(&ellipse), doc4me_geom::Point::new(x, y), &opts, &mut bg, 0);
        bg
    };
    assert_eq!(at(200.0, 150.0), [0.0; 3], "the centre is the fill");
    assert_eq!(at(103.0, 103.0), [255.0; 3], "the box's corner is outside the ellipse");
    assert_eq!(at(350.0, 150.0), [255.0; 3], "outside the box");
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

/// The placeholder for a picture `bytes` shown 200 × 150 pt, one row per pixel row: `Some(true)`
/// for dark (text) pixels, `Some(false)` for the grey fill, `None` for anything else.
fn placeholder_pixels(bytes: Vec<u8>) -> Vec<Vec<Option<bool>>> {
    let mut d = Document::new();
    let media = d.add_media(bytes, "png");
    let mut p = doc4me_doc::Paragraph::new();
    let obj = doc4me_doc::para::InlineObject::Image {
        media,
        w: 200.0,
        h: 150.0,
        alt: String::new(),
        float: Default::default(),
        crop: [0.0; 4],
        ole: None,
        video: None,
    };
    p.insert_object(0, obj, &Default::default()).unwrap();
    d.body = vec![doc4me_doc::para_block(p)];
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let note = ("Picture too large to display".to_string(), "รูปใหญ่เกินไป".to_string());
    let opts = RenderOptions { too_large_note: Some(note), ..Default::default() };
    let rect = page_display(&d, &l.pages[0], &opts.display)
        .iter()
        .find_map(|i| match i {
            Draw::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("a picture on the page");
    let img = render_page(&d, &l.pages[0], 1.0, &opts);
    ((rect.y.ceil() as u32)..((rect.y + rect.h).floor() as u32))
        .map(|y| {
            ((rect.x.ceil() as u32)..((rect.x + rect.w).floor() as u32))
                .map(|x| {
                    let px = img.pixel(x, y);
                    if px[..3] == [0xD0; 3] {
                        Some(false)
                    } else if px[..3].iter().all(|c| *c < 0x90) {
                        Some(true)
                    } else {
                        None
                    }
                })
                .collect()
        })
        .collect()
}

/// #5637: a picture too large to decode is not just a grey box: the box says why, in three
/// upright lines centred in it.
#[test]
fn a_picture_too_large_to_decode_says_so_in_its_box() {
    let huge = ihdr_only_png(8333, 8333);
    assert!(decode_pixmap(&huge).is_none(), "the decode budget refuses it");
    let grid = placeholder_pixels(huge);
    let (h, w) = (grid.len() as f64, grid[0].len() as f64);
    assert!(grid.iter().flatten().any(|p| *p == Some(false)), "the grey placeholder is drawn");
    let inked: Vec<bool> = grid.iter().map(|row| row.contains(&Some(true))).collect();
    let rows: Vec<usize> = (0..inked.len()).filter(|y| inked[*y]).collect();
    assert!(!rows.is_empty(), "the placeholder carries a message, not a plain grey box");
    // Three lines of text: three bands of inked rows with blank rows between them.
    let bands = (0..inked.len()).filter(|y| inked[*y] && (*y == 0 || !inked[*y - 1])).count();
    assert_eq!(bands, 3, "three lines of text, inked rows {rows:?}");
    // Centred both ways; glyphs flipped about their baselines would sit several pixels low.
    let (top, bottom) = (rows[0] as f64, *rows.last().unwrap() as f64);
    assert!(((top + bottom) / 2.0 - h / 2.0).abs() < 3.0, "centred vertically: rows {top}..{bottom} of {h}");
    let cols: Vec<usize> = (0..grid[0].len()).filter(|x| grid.iter().any(|row| row[*x] == Some(true))).collect();
    let (left, right) = (cols[0] as f64, *cols.last().unwrap() as f64);
    assert!(((left + right) / 2.0 - w / 2.0).abs() < 3.0, "centred horizontally: columns {left}..{right} of {w}");
    // The first line starts with the stem of an upright "P": its leftmost inked column runs at
    // least 5 px down from the line's top.
    let first = rows[0]..rows.iter().zip(&rows[1..]).find(|(a, b)| **b != **a + 1).map_or(rows.len(), |(a, _)| *a + 1);
    let lead = (0..grid[0].len()).find(|x| grid[first.clone()].iter().any(|row| row[*x] == Some(true))).unwrap();
    let stem = grid[first.clone()].iter().filter(|row| row[lead] == Some(true) || row.get(lead + 1) == Some(&Some(true))).count();
    assert!(stem >= 5, "the first line starts with an upright P stem ({stem} px)");
    // A damaged picture still gets its plain grey placeholder.
    let grid = placeholder_pixels(b"\x89PNG\r\n\x1a\njunk".to_vec());
    assert!(grid.iter().flatten().any(|p| *p == Some(false)), "a damaged picture keeps its grey placeholder");
    assert!(!grid.iter().flatten().any(|p| *p == Some(true)), "with no size message");
}

#[test]
fn shrinking_averages_premultiplied_pixels() {
    let p = |v: u8| vello_cpu::color::PremulRgba8 { r: v, g: v, b: v, a: 255 };
    let pm = Pixmap::from_parts(vec![p(0), p(100), p(200), p(40)], 4, 1);
    let out = shrink(&pm, 2).unwrap();
    assert_eq!((out.width(), out.height()), (2, 1));
    assert_eq!(out.data().iter().map(|q| q.r).collect::<Vec<_>>(), [50, 120]);
    assert!(shrink(&pm, 4).is_none() && shrink(&pm, 0).is_none());
}

/// A caret in a turned or rotated frame takes the colour of what is drawn there.
#[test]
fn background_is_found_inside_turned_and_rotated_frames() {
    let opts = RenderOptions::default();
    let fill = |x: f32, y: f32| Draw::Fill { rect: doc4me_geom::Rect::new(x, y, 40.0, 10.0), color: Rgb::BLACK, alpha: 1.0, text_bg: false };
    let at = |it: &Draw, x: f32, y: f32| {
        let mut bg = [255.0; 3];
        blend_backgrounds(std::slice::from_ref(it), doc4me_geom::Point::new(x, y), &opts, &mut bg, 0);
        bg[0]
    };
    // Turned down: the frame's x runs down the page, its y to the left of the origin.
    let turned = Draw::Turned { x: 100.0, y: 50.0, turn: doc4me_doc::props::TextDirection::Down, items: vec![fill(0.0, 0.0)] };
    assert_eq!((at(&turned, 95.0, 80.0), at(&turned, 130.0, 55.0)), (0.0, 255.0));
    let spin = doc4me_geom::Spin { deg: 90.0, ..Default::default() };
    let rotated = Draw::Rotated { cx: 120.0, cy: 55.0, spin, items: vec![fill(100.0, 50.0)] };
    assert_eq!((at(&rotated, 120.0, 70.0), at(&rotated, 137.0, 55.0)), (0.0, 255.0));
}
