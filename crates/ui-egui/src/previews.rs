//! Rendered previews: the Styles gallery, font menu entries, table and style-set tiles. Each is a
//! tiny document laid out and rasterised by the real engine, cached as a texture.

use std::collections::HashMap;
use std::sync::Arc;

use doc4me_doc::props::CharProps;
use doc4me_doc::{Block, Document, Paragraph, Table, para_block};
use egui::{Rect, Response, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::theme::{Tokens, regular};

#[derive(Default)]
pub struct Previews {
    tex: HashMap<String, TextureHandle>,
    /// The font list, for the interface language it was made in.
    families: Option<(&'static str, Vec<String>)>,
    /// Lowercase English family → its name in that language (simsun → 宋体), and back.
    local_names: HashMap<String, String>,
    english_names: HashMap<String, String>,
    /// The Chinese, Japanese and Korean fonts of the font list (the Asian text font box).
    east_asian: Option<Vec<String>>,
    styles_hash: (u64, u64),
    /// Previews rendered this frame (rendering is spread over frames).
    budget: std::cell::Cell<u32>,
    frame: u64,
}

impl Previews {
    /// The font list: installed families, each by its name in the interface language when it has
    /// one (宋体 for SimSun in Chinese, #505), like Word's.
    pub fn families(&mut self) -> Vec<String> {
        let lang = crate::i18n::current().code();
        if self.families.as_ref().is_none_or(|(l, _)| *l != lang) {
            let db = doc4me_fonts::FontDb::global();
            let mut f: Vec<String> = db.families_in(lang).into_iter().filter(|f| !f.starts_with('.')).collect();
            for w in [doc4me_doc::styles::BODY_FONT, doc4me_doc::styles::HEADING_FONT] {
                if !f.iter().any(|x| x == w) {
                    f.push(w.to_string());
                }
            }
            f.sort_by_key(|a| a.to_lowercase());
            f.dedup();
            let names = db.localized_names(lang);
            self.local_names = names.iter().map(|(e, l)| (e.to_lowercase(), l.clone())).collect();
            self.english_names = names.into_iter().map(|(e, l)| (l, e)).collect();
            self.families = Some((lang, f));
            self.east_asian = None;
        }
        self.families.as_ref().map(|(_, f)| f.clone()).unwrap_or_default()
    }

    /// The Font dialog's Asian text font list: the installed Chinese, Japanese and Korean fonts,
    /// named as in [`Previews::families`].
    pub fn east_asian_families(&mut self) -> Vec<String> {
        self.families();
        if self.east_asian.is_none() {
            let mut f: Vec<String> = doc4me_fonts::FontDb::global()
                .east_asian_families()
                .into_iter()
                .filter(|f| !f.starts_with('.'))
                .map(|f| self.local_names.get(&f.to_lowercase()).cloned().unwrap_or(f))
                .collect();
            f.sort_by_key(|a| a.to_lowercase());
            f.dedup();
            self.east_asian = Some(f);
        }
        self.east_asian.clone().unwrap_or_default()
    }

    /// The name the font box shows for the document's font `family`: its name in the interface
    /// language when the font has one.
    pub fn font_shown(&mut self, family: &str) -> String {
        self.families();
        self.local_names.get(&family.to_lowercase()).cloned().unwrap_or_else(|| family.to_string())
    }

    /// The family name a font chosen in the font box is stored as: the English name for a font
    /// listed by its localized name (宋体 → SimSun), so the document reads the same anywhere.
    pub fn font_stored(&mut self, shown: &str) -> String {
        self.families();
        self.english_names.get(shown).cloned().unwrap_or_else(|| shown.to_string())
    }

    /// Fonts were added or removed: list the families again and redraw the entries of
    /// `families` (an entry drawn before its font was added shows the fallback face).
    pub fn fonts_changed(&mut self, ctx: &egui::Context, families: impl Iterator<Item = String>) {
        self.families = None;
        ctx.data_mut(|d| {
            for f in families {
                d.remove::<TextureHandle>(egui::Id::unique(format!("font:{f}")));
            }
        });
    }

    /// A closure drawing a font-menu entry in its own face.
    pub fn font_preview_fn(&mut self) -> Box<dyn Fn(&mut Ui, &str) -> Response> {
        Box::new(|ui: &mut Ui, name: &str| {
            let key = format!("font:{name}");
            let tex: Option<TextureHandle> = ui.ctx().data(|d| d.get_temp::<TextureHandle>(egui::Id::unique(&key)));
            let (r, resp) = ui.allocate_exact_size(vec2(260.0, crate::widgets::COMBO_PREVIEW_ROW_H), Sense::click());
            let t = Tokens::get(ui.ctx());
            if resp.hovered() {
                ui.painter().rect_filled(r, 3.0, t.hover);
            }
            let tex = tex.or_else(|| {
                // Context accessors share a lock: read input before taking the data write lock.
                let now = ui.input(|i| i.time);
                let n = ui.ctx().data_mut(|d| {
                    let c = d.get_temp_mut_or_default::<(f64, u32)>(egui::Id::unique("font_preview_budget"));
                    if c.0 != now {
                        *c = (now, 0);
                    }
                    c.1 += 1;
                    c.1
                });
                if n > 12 {
                    ui.ctx().request_repaint();
                    return None;
                }
                let ppp = ui.ctx().pixels_per_point();
                let mut img = font_entry_image(name, ppp);
                ink_mask(&mut img);
                let h = ui.ctx().load_texture(&key, img, egui::TextureOptions::LINEAR);
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(&key), h.clone()));
                Some(h)
            });
            match tex {
                Some(h) => {
                    let sz = h.size_vec2() / ui.ctx().pixels_per_point();
                    ui.painter().image(
                        h.id(),
                        crate::rtl::flip(r, Rect::from_min_size(pos2(r.min.x + 6.0, r.center().y - sz.y / 2.0), sz)),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        t.text,
                    );
                }
                None => {
                    ui.painter().text(
                        crate::rtl::flip_pos(r, pos2(r.min.x + 8.0, r.center().y)),
                        crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                        name,
                        regular(12.0),
                        t.text,
                    );
                }
            }
            resp
        })
    }

    pub(crate) fn get_or(&mut self, ctx: &egui::Context, key: &str, make: impl FnOnce() -> Option<egui::ColorImage>) -> Option<TextureHandle> {
        if let Some(t) = self.tex.get(key) {
            return Some(t.clone());
        }
        let frame = ctx.cumulative_frame_nr();
        if frame != self.frame {
            self.frame = frame;
            self.budget.set(0);
        }
        if self.budget.get() > 8 {
            ctx.request_repaint();
            return None;
        }
        self.budget.set(self.budget.get() + 1);
        let img = make()?;
        let h = ctx.load_texture(key, img, egui::TextureOptions::LINEAR);
        if self.tex.len() > 400 {
            self.tex.clear();
        }
        self.tex.insert(key.to_string(), h.clone());
        Some(h)
    }

    /// Hash of the style sheet (recomputed only when the document revision changes).
    fn styles_key(&mut self, app_doc: &Document, rev: u64) -> u64 {
        if self.styles_hash.0 != rev {
            let s = serde_json::to_string(&(&app_doc.styles, &app_doc.settings.theme_colors)).unwrap_or_default();
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            s.hash(&mut h);
            self.styles_hash = (rev, h.finish());
        }
        self.styles_hash.1
    }
}

/// An equation rasterised for a gallery tile or a button (`pt`: font size; `size`: the tile in
/// points), with its empty slots shown. Cached by `key`; `None` while waiting for this frame's
/// rendering budget.
pub fn math_texture(
    app: &mut WordApp,
    ctx: &egui::Context,
    key: &str,
    nodes: &doc4me_doc::math::Arg,
    display: bool,
    pt: f32,
    size: egui::Vec2,
) -> Option<TextureHandle> {
    let ppp = ctx.pixels_per_point();
    let k = format!("math:{key}:{pt}:{}x{}:{ppp}", size.x, size.y);
    app.previews.get_or(ctx, &k, || math_image(nodes, display, pt, size.x, size.y, ppp))
}

fn math_image(nodes: &doc4me_doc::math::Arg, display: bool, pt: f32, w: f32, h: f32, ppp: f32) -> Option<egui::ColorImage> {
    use doc4me_doc::math::{Math, to_linear};
    let props = CharProps { size: Some(pt), ..Default::default() };
    let mut p = Paragraph::with_text("", props.clone());
    p.props.align = Some(doc4me_doc::props::Align::Center);
    p.props.space_before = Some(0.0);
    p.props.space_after = Some(0.0);
    p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(1.0));
    let eq = doc4me_doc::InlineObject::Equation { linear: to_linear(nodes), display, math: Math { nodes: nodes.clone(), ..Default::default() } };
    p.insert_object(0, eq, &props).ok()?;
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    d.last_section.page_w = w;
    d.last_section.page_h = 2000.0;
    d.last_section.margin_left = 0.0;
    d.last_section.margin_right = 0.0;
    d.last_section.margin_top = 0.0;
    d.last_section.margin_bottom = 0.0;
    let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &Default::default());
    let page = l.pages.first()?;
    // Centre the equation's line in the tile.
    let mid = page
        .items
        .iter()
        .find_map(|it| match it {
            doc4me_layout::Placed::Lines { para, y, .. } => Some(y + para.height / 2.0),
            _ => None,
        })
        .unwrap_or(h / 2.0);
    let mut opts = doc4me_render::RenderOptions::default();
    opts.display.placeholders = true;
    let img = doc4me_render::render_area(&d, page, 0.0, mid - h / 2.0, w, h, ppp, &opts);
    let px = img.to_straight();
    let mut out = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &px);
    // An ink mask, tinted with the theme's text colour when drawn, so the pictures read on dark tiles (#817).
    ink_mask(&mut out);
    Some(out)
}

/// Turn a snippet rendered black on white paper into an ink mask: white whose alpha is the ink's
/// coverage, on a transparent background. Painted with the theme's text colour as the tint, a font
/// menu entry then reads like the rest of the menu in light and dark mode instead of sitting on a
/// white strip (#535).
pub fn ink_mask(img: &mut egui::ColorImage) {
    for p in &mut img.pixels {
        let [r, g, b, a] = p.to_srgba_unmultiplied();
        let lum = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
        let ink = 255u32.saturating_sub(lum.min(255)) * u32::from(a) / 255;
        *p = egui::Color32::from_white_alpha(u8::try_from(ink).unwrap_or(u8::MAX));
    }
}

/// A font list entry: `name` in its own face, 240×20 pt. The face is read for the preview alone
/// and dropped (#848): browsing the list used to load every family shown for good, so each trip
/// through the Font box grew memory by tens of megabytes. A name the font has no glyphs for (a
/// symbol font's), or a font that can't be read, shows in the default face.
pub fn font_entry_image(name: &str, ppp: f32) -> egui::ColorImage {
    let db = doc4me_fonts::FontDb::global();
    let face = db
        .preview_face(name)
        .filter(|f| name.chars().filter(|c| !c.is_whitespace()).all(|c| f.covers(c)))
        .unwrap_or_else(|| db.face(doc4me_fonts::FALLBACK_FAMILY, "Regular"));
    let img = doc4me_render::render_text_line(&face, name, 13.0, 244.0, 22.0, 2.0, ppp);
    egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_straight())
}

/// Lay out `para` (with `base`'s styles) in a `w`×`h` pt box and rasterise it.
pub fn snippet(base: &Document, para: Paragraph, w: f32, h: f32, ppp: f32, margin: f32) -> Option<egui::ColorImage> {
    snippet_blocks(base, vec![Block::Para(para)], w, h, ppp, margin, None, false)
}

/// [`snippet`] on the dark page of View › Switch Modes when `dark` (the Styles gallery, #663).
pub fn style_snippet(base: &Document, para: Paragraph, w: f32, h: f32, ppp: f32, margin: f32, dark: bool) -> Option<egui::ColorImage> {
    snippet_blocks(base, vec![Block::Para(para)], w, h, ppp, margin, None, dark)
}

/// The Font dialog's sample: `text` with `props`, then a raised or lowered "2" when the properties are superscript's or
/// subscript's, drawn as the document draws text on `paper`, in the middle of a `w`×`h` pt box.
pub fn font_sample(text: &str, props: &CharProps, (w, h, ppp): (f32, f32, f32), paper: doc4me_doc::Rgb, dark: bool) -> Option<egui::ColorImage> {
    use doc4me_doc::props::{TextColor, Underline, VertAlign};
    let mut props = props.clone();
    // Automatic text is black, or white on a dark page.
    if !matches!(props.color, Some(TextColor::Rgb(_))) {
        let bright = u32::from(paper.0) * 299 + u32::from(paper.1) * 587 + u32::from(paper.2) * 114 >= 128_000;
        props.color = Some(TextColor::Rgb(if bright { doc4me_doc::Rgb::BLACK } else { doc4me_doc::Rgb::WHITE }));
    }
    // Hidden text is dotted, as it is where hidden text is shown.
    if props.hidden.take() == Some(true) && matches!(props.underline, None | Some(Underline::None)) {
        props.underline = Some(Underline::Dotted);
    }
    let mark = props.vert_align.take().filter(|v| !matches!(v, VertAlign::Baseline));
    let mut p = Paragraph::with_text(text, props.clone());
    if let Some(v) = mark {
        p.text.push('2');
        p.runs.push(doc4me_doc::Run { len: 1, props: CharProps { vert_align: Some(v), ..props } });
    }
    p.props.align = Some(doc4me_doc::props::Align::Center);
    p.props.space_before = Some(0.0);
    p.props.space_after = Some(0.0);
    p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(1.0));
    let d = snippet_doc(&Document::new(), vec![Block::Para(p)], w, 0.0);
    let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &Default::default());
    let page = l.pages.first()?;
    let line = page.items.iter().find_map(|it| match it {
        doc4me_layout::Placed::Lines { para, y, .. } => Some((*y, para.height)),
        _ => None,
    });
    // Text taller than the box shows from its top.
    let top = line.map_or(0.0, |(y, height)| if height > h { y } else { y + (height - h) / 2.0 });
    let mut opts = crate::canvas::screen_render_options();
    opts.paper = paper;
    opts.dark = dark;
    let img = doc4me_render::render_area(&d, page, 0.0, top, w, h, ppp, &opts);
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_straight()))
}

/// How a gallery draws a page preview: as rendered on a light interface or on Switch Modes' dark
/// page, and dimmed in the dark theme so a white page isn't the brightest thing on screen (#663).
pub fn preview_tint(t: &Tokens, dark_page: bool) -> egui::Color32 {
    if t.dark && !dark_page { egui::Color32::from_gray(0xC8) } else { egui::Color32::WHITE }
}

/// A tall page `w` points wide (plus `margin` at the sides and top) holding `blocks` in `base`'s
/// styles and numbering, for [`snippet_blocks`] to draw.
fn snippet_doc(base: &Document, blocks: Vec<Block>, w: f32, margin: f32) -> Document {
    let mut d = Document::new();
    d.styles = base.styles.clone();
    d.numbering = base.numbering.clone();
    d.body = blocks.into_iter().map(Arc::new).collect();
    d.last_section.page_w = w + 2.0 * margin;
    d.last_section.page_h = 2000.0;
    d.last_section.margin_left = margin;
    d.last_section.margin_right = margin;
    d.last_section.margin_top = margin;
    d.last_section.margin_bottom = 0.0;
    d
}

fn snippet_blocks(
    base: &Document,
    blocks: Vec<Block>,
    w: f32,
    h: f32,
    ppp: f32,
    margin: f32,
    paper: Option<doc4me_doc::Rgb>,
    dark: bool,
) -> Option<egui::ColorImage> {
    let d = snippet_doc(base, blocks, w, margin);
    let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &Default::default());
    let page = l.pages.first()?;
    let mut opts = crate::canvas::screen_render_options();
    if let Some(p) = paper {
        opts.paper = p;
    }
    opts.dark = dark;
    let img = doc4me_render::render_area(&d, page, 0.0, 0.0, w + 2.0 * margin, h + margin, ppp, &opts);
    let px = img.to_straight();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &px))
}

/// Modify Style's preview: a paragraph of sample Latin and Thai text in style `id` (a character
/// style's text, when `character`) as the dialog's fields change. `edit` changes a copy of the
/// document's styles, so the preview follows the pending values without applying them to the file.
#[allow(clippy::too_many_arguments)]
pub fn style_edit_preview(
    app: &mut WordApp,
    ui: &mut Ui,
    id: &str,
    character: bool,
    key: &str,
    edit: &dyn Fn(&mut doc4me_doc::styles::StyleSheet),
    size: egui::Vec2,
) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(r, 3.0, preview_tint(&t, false), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let ppp = ui.ctx().pixels_per_point();
    let (w, h) = (size.x - 12.0, size.y - 8.0);
    let cache = format!("modify:{id}:{ppp}:{w}x{h}:{key}");
    let doc = &app.session.doc;
    let tex = app.previews.get_or(ui.ctx(), &cache, || {
        let mut base = Document::new();
        base.styles = doc.styles.clone();
        base.numbering = doc.numbering.clone();
        edit(std::sync::Arc::make_mut(&mut base.styles));
        let sample = "AaBbCcYyZz ภาษาไทย สวัสดีครับ";
        let mut p = if character {
            Paragraph::with_text(sample, CharProps { style: Some(id.to_string()), ..CharProps::default() })
        } else {
            Paragraph::with_text(sample, CharProps::default()).styled(id)
        };
        p.props.space_before = Some(0.0);
        p.props.numbering = None;
        snippet_blocks(&base, vec![Block::Para(p)], w, h, ppp, 4.0, None, false)
    });
    if let Some(hd) = tex {
        let sz = hd.size_vec2() / ppp;
        let ir = egui::Rect::from_min_size(egui::pos2(r.min.x + 2.0, r.min.y + 2.0), sz.min(r.size() - vec2(4.0, 4.0)));
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2((ir.width() / sz.x).min(1.0), (ir.height() / sz.y).min(1.0)));
        ui.painter().with_clip_rect(r).image(hd.id(), ir, uv, preview_tint(&t, false));
    }
}

/// Manage Styles' preview of one style (`ty`: the `styles.manage` type), `size` points wide and
/// tall: a line of sample text, or a small table for a table style.
pub fn style_preview(app: &mut WordApp, ui: &mut Ui, id: &str, ty: &str, size: egui::Vec2) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(r, 3.0, preview_tint(&t, false), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let rev = app.session.rev();
    let skey = app.previews.styles_key(&app.session.doc, rev);
    let ppp = ui.ctx().pixels_per_point();
    let (w, h) = (size.x - 12.0, size.y - 8.0);
    let key = format!("manage:{id}:{ty}:{skey}:{ppp}:{w}x{h}");
    let doc = &app.session.doc;
    let tex = app.previews.get_or(ui.ctx(), &key, || {
        let block = match ty {
            "table" => {
                let mut tb = Table::new(3, 4, w - 4.0);
                tb.props.style = Some(id.to_string());
                for (ri, row) in tb.rows.iter_mut().enumerate() {
                    for (ci, cell) in row.cells.iter_mut().enumerate() {
                        let txt = match (ri, ci) {
                            (0, c) => ["", "A", "B", "C"].get(c).copied().unwrap_or(""),
                            (_, 0) => "Row",
                            _ => "1",
                        };
                        cell.blocks = vec![para_block(Paragraph::with_text(txt, CharProps::default()))];
                    }
                }
                Block::Table(tb)
            }
            "character" => Block::Para(Paragraph::with_text("AaBbCcYyZz", CharProps { style: Some(id.to_string()), ..CharProps::default() })),
            _ => {
                let mut p = Paragraph::with_text("AaBbCcYyZz", CharProps::default()).styled(id);
                p.props.space_before = Some(0.0);
                p.props.indent_left = Some(0.0);
                p.props.indent_first = Some(0.0);
                p.props.numbering = None;
                Block::Para(p)
            }
        };
        snippet_blocks(doc, vec![block], w, h, ppp, 4.0, None, false)
    });
    if let Some(hd) = tex {
        let sz = hd.size_vec2() / ppp;
        let ir = Rect::from_min_size(pos2(r.min.x + 2.0, r.min.y + 2.0), sz.min(r.size() - vec2(4.0, 4.0)));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2((ir.width() / sz.x).min(1.0), (ir.height() / sz.y).min(1.0)));
        ui.painter().with_clip_rect(r).image(hd.id(), ir, uv, preview_tint(&t, false));
    }
}

/// The Home tab's Styles gallery.
pub fn style_gallery(app: &mut WordApp, ui: &mut Ui, state: &Value) {
    let t = Tokens::get(ui.ctx());
    let current = state.get("style").and_then(Value::as_str).unwrap_or("Normal").to_string();
    let styles: Vec<(String, String)> = app.session.doc.styles.gallery().iter().map(|s| (s.id.clone(), crate::i18n::style_name(s))).collect();
    let skey = app.previews.styles_key(&app.session.doc, app.session.rev());
    let visible = 6usize;
    let (start_id, shown_id) = (egui::Id::unique("gallery_start"), egui::Id::unique("gallery_shown"));
    let mut start = ui.data(|d| d.get_temp::<usize>(start_id)).unwrap_or(0).min(styles.len().saturating_sub(1));
    // The caret came to a paragraph in another style: its tile is shown.
    if ui.data(|d| d.get_temp::<String>(shown_id)).is_none_or(|shown| shown != current) {
        if let Some(at) = styles.iter().position(|(id, _)| *id == current)
            && !(start..start + visible).contains(&at)
        {
            start = at / visible * visible;
            ui.data_mut(|d| d.insert_temp(start_id, start));
        }
        ui.data_mut(|d| d.insert_temp(shown_id, current.clone()));
    }
    let (area, _) =
        ui.allocate_exact_size(vec2(visible as f32 * STYLE_TILE.x + 18.0 + visible as f32 * 2.0, crate::widgets::CONTENT_H), Sense::hover());
    ui.painter().rect(area.shrink(1.0), 4.0, t.input, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let mut over = None;
    for (k, (id, name)) in styles.iter().skip(start).take(visible).enumerate() {
        let r =
            Rect::from_min_size(pos2(area.min.x + 3.0 + k as f32 * (STYLE_TILE.x + 2.0), area.min.y + 3.0), vec2(STYLE_TILE.x, area.height() - 6.0));
        let r = crate::rtl::flip(area, r);
        let resp = style_tile(app, ui, r, (id, name), *id == current, skey);
        if resp.hovered() {
            over = Some(id.clone());
        }
    }
    // Scroll arrows and "more".
    let ar = Rect::from_min_max(pos2(area.max.x - 16.0, area.min.y + 2.0), pos2(area.max.x - 2.0, area.max.y - 2.0));
    let ar = crate::rtl::flip(area, ar);
    let thirds = ar.height() / 3.0;
    for (i, (icon, delta)) in [("chevronUp", -1i32), ("chevronDown", 1), ("more", 0)].iter().enumerate() {
        let br = Rect::from_min_size(pos2(ar.min.x, ar.min.y + thirds * i as f32), vec2(ar.width(), thirds));
        let resp = ui.interact(br, ui.scope_id().with(("gal_arrow", i)), Sense::click());
        crate::widgets::name_button(&resp, tl!(["Previous Styles", "Next Styles", "More Styles"][i]));
        if resp.hovered() {
            ui.painter().rect_filled(br, 2.0, t.hover);
        }
        crate::icons::paint(ui.painter(), br.shrink(2.0), icon, t.icon, t.accent);
        if *delta == 0 {
            let picked = all_styles(app, ui, (&resp, area), &styles, &current, skey);
            over = picked.or(over);
        } else if resp.clicked() {
            let n = if *delta < 0 { start.saturating_sub(visible) } else { (start + visible).min(styles.len().saturating_sub(1)) };
            ui.data_mut(|d| d.insert_temp(start_id, n));
        }
    }
    // The page shows the text in the style pointed at.
    crate::mini_toolbar::preview(app, "style_gallery", None, over.map(|id| ("para.style", json!({"style": id}))));
}

/// Room for one tile of the Styles gallery, points.
const STYLE_TILE: egui::Vec2 = vec2(74.0, 60.0);

/// The whole gallery, under the strip in the ribbon: every style of it, then what makes and clears styles. `more` is the
/// button that opens it and `strip` where it goes. Returns the style pointed at, with the pointer or the arrow keys.
fn all_styles(
    app: &mut WordApp,
    ui: &Ui,
    (more, strip): (&egui::Response, Rect),
    styles: &[(String, String)],
    current: &str,
    skey: u64,
) -> Option<String> {
    crate::widgets::keytip_badge(ui, more.rect, "para.style", "More Styles");
    crate::ribbon_keys::control(ui, more, Some(more), false);
    if crate::keytips::pressed(ui.ctx(), "para.style", "More Styles").is_some() {
        crate::ribbon_keys::open_list(ui.ctx(), more);
    }
    // Enter or Space opened it: its first item takes the focus.
    if more.clicked() && !more.clicked_by(egui::PointerButton::Primary) {
        crate::ribbon_keys::opened_from_keys(ui.ctx(), egui::Popup::default_response_id(more));
    }
    let mut over = None;
    egui::Popup::menu(more).anchor(strip).show(crate::rtl::inside(|ui| {
        const ACROSS: usize = 6;
        crate::ribbon_keys::focus_first(ui);
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        ui.set_width(ACROSS as f32 * (STYLE_TILE.x + 2.0) + 12.0);
        egui::ScrollArea::vertical().max_height(5.0 * (STYLE_TILE.y + 2.0)).show(ui, |ui| {
            for row in styles.chunks(ACROSS) {
                ui.horizontal(|ui| {
                    for (id, name) in row {
                        let (r, _) = ui.allocate_exact_size(STYLE_TILE, Sense::hover());
                        let resp = style_tile(app, ui, r, (id, name), *id == current, skey);
                        if resp.has_focus() {
                            crate::ribbon_keys::ring(ui, r);
                        }
                        if resp.gained_focus() {
                            resp.scroll_to_me(None);
                        }
                        if resp.hovered() || resp.has_focus() {
                            over = Some(id.clone());
                        }
                        if resp.clicked() {
                            ui.close();
                        }
                    }
                });
            }
        });
        ui.separator();
        crate::ribbon::mi(ui, app, "Create a Style", "styles.create", json!({}));
        crate::ribbon::mi(ui, app, "Clear All Formatting", "format.clear", json!({}));
        crate::ribbon::mi(ui, app, "Apply Styles", "styles.apply", json!({}));
    }));
    over
}

/// One style of the gallery in `r`: a sample, its name and the menu of its own. A click applies it.
fn style_tile(app: &mut WordApp, ui: &mut Ui, r: Rect, (id, name): (&str, &str), active: bool, skey: u64) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let ppp = ui.ctx().pixels_per_point();
    let resp = ui.interact(r, ui.scope_id().with(("style_tile", id)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, tl!(name)));
    if active {
        ui.painter().rect(r, 3.0, t.checked, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let lang = crate::i18n::current().code();
    let dark_page = app.session.view.dark_mode;
    let key = format!("style:{id}:{skey}:{ppp}:{lang}:{dark_page}");
    let doc = &app.session.doc;
    let tex = app.previews.get_or(ui.ctx(), &key, || {
        // Sample letters in the interface's script (`АаБбВвГг` in Russian).
        let mut p = Paragraph::with_text(tl!("AaBbCcDd"), CharProps::default()).styled(id);
        p.props.space_before = Some(0.0);
        p.props.align = Some(doc4me_doc::Align::Left);
        // Keep hanging indents (bullets) but start the first line at the tile's left edge.
        let first = doc.styles.resolve_para(&p.props).indent_first;
        p.props.indent_left = Some(if first.is_finite() { (-first).max(0.0) } else { 0.0 });
        p.props.borders = None;
        p.props.shading = None;
        style_snippet(doc, p, 220.0, 30.0, ppp, 1.0, dark_page)
    });
    if let Some(h) = tex {
        let sz = h.size_vec2() / ppp;
        let ir = Rect::from_min_size(pos2(r.min.x + 3.0, r.min.y + 4.0), sz.min(vec2(68.0, 32.0)));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2((ir.width() / sz.x).min(1.0), (ir.height() / sz.y).min(1.0)));
        ui.painter().with_clip_rect(r).image(h.id(), ir, uv, preview_tint(&t, dark_page));
    }
    let mut job = egui::text::LayoutJob::single_section(name.to_owned(), egui::TextFormat::simple(regular(10.5), t.text));
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 6.0);
    let galley = ui.painter().layout_job(job);
    let label_pos = pos2(r.center().x - galley.size().x / 2.0, r.max.y - 9.0 - galley.size().y / 2.0);
    ui.painter().with_clip_rect(r).galley(label_pos, galley, t.text);
    // Right-click a tile: the same style actions as the Styles pane.
    resp.context_menu(crate::rtl::inside(|ui| {
        if crate::widgets::menu_choice(ui, tl!("Update to Match Selection")).clicked() {
            let _ = app.run("styles.updateToMatch", json!({"style": id}));
            ui.close();
        }
        if crate::widgets::menu_choice(ui, tl!("Modify…")).clicked() {
            app.dialog = crate::dialogs::Dialog::modify_style(app, id);
            ui.close();
        }
    }));
    if resp.clicked() {
        app.canvas.preview_spent = Some("style_gallery");
        let _ = app.run("para.style", json!({"style": id}));
    }
    resp.on_hover_text(name)
}

/// Style sets shown in the Design tab's gallery, in order.
const STYLE_SETS: [&str; 7] = ["default", "basic", "lines", "shaded", "casual", "centered", "minimalist"];
/// Width of one gallery thumbnail, points.
const STYLE_SET_W: f32 = 56.0;
/// Width the whole gallery takes with the ribbon's 1 pt item spacing.
pub const STYLE_SET_GALLERY_W: f32 = STYLE_SETS.len() as f32 * (STYLE_SET_W + 1.0) - 1.0;
/// Page area a style set thumbnail draws (width, height without the 6 pt margins), points, and
/// the scale it is drawn at. Tall enough for the title, heading and first body line of every set
/// at Word's line heights, which made them taller in 1.1.0.
const STYLE_SET_PAGE: (f32, f32) = (120.0, 150.0);
const STYLE_SET_SCALE: f32 = 0.38;

/// A blank document in style set `name` and the paragraphs its thumbnail shows.
fn style_set_sample(name: &str) -> (Document, Vec<Block>) {
    let mut s = doc4me_engine::Session::new(Document::new());
    let _ = s.run("design.styleSet", &json!({"name": name}));
    let blocks = vec![
        Block::Para(Paragraph::with_text(crate::i18n::tc("preview", "Title"), CharProps::default()).styled("Title")),
        Block::Para(Paragraph::with_text(tl!("Heading 1"), CharProps::default()).styled("Heading1")),
        Block::Para(Paragraph::with_text(tl!("Body text in a short paragraph to show spacing."), CharProps::default())),
    ];
    (s.doc, blocks)
}

/// Design tab: style set tiles.
pub fn style_set_gallery(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let ppp = ui.ctx().pixels_per_point();
    for name in STYLE_SETS {
        let (r, resp) = ui.allocate_exact_size(vec2(STYLE_SET_W, crate::widgets::CONTENT_H), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 3.0, t.hover);
        }
        let key = format!("set:{name}:{ppp}:{}", crate::i18n::current().code());
        let tex = app.previews.get_or(ui.ctx(), &key, || {
            let (doc, blocks) = style_set_sample(name);
            let (w, h) = STYLE_SET_PAGE;
            snippet_blocks(&doc, blocks, w, h, ppp * STYLE_SET_SCALE, 6.0, None, false)
        });
        if let Some(h) = tex {
            let sz = h.size_vec2() / ppp;
            let ir = Rect::from_min_size(pos2(r.min.x + 3.0, r.min.y + 3.0), sz.min(vec2(50.0, 60.0)));
            ui.painter().rect_stroke(ir, 0.0, Stroke::new(1.0, t.border), egui::StrokeKind::Outside);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2((ir.width() / sz.x).min(1.0), (ir.height() / sz.y).min(1.0)));
            ui.painter().image(h.id(), ir, uv, preview_tint(&t, false));
        }
        // The names are commands' parameters: "basic" reads "Basic".
        let mut shown = name.chars();
        let shown: String = shown.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(shown).collect();
        let tip = crate::i18n::fmt(tl!("Style set: {name}"), &[("name", tl!(&shown))]);
        crate::widgets::name_button(&resp, &tip);
        if resp.on_hover_text(tip).clicked() {
            let _ = app.run("design.styleSet", json!({"name": name}));
        }
    }
}

/// Table Design: a tile previewing the table style `style`, called `name`.
pub fn table_style_tile(ui: &mut Ui, app: &mut WordApp, style: &str, name: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    let ppp = ui.ctx().pixels_per_point();
    let (r, resp) = crate::widgets::tile(ui, vec2(58.0, 46.0), name);
    crate::ribbon_keys::control(ui, &resp, None, false);
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    // Keyed by the style sheet too, so a modified table style redraws.
    let skey = app.previews.styles_key(&app.session.doc, app.session.rev());
    let key = format!("tstyle:{style}:{skey}:{ppp}");
    let doc = &app.session.doc;
    let tex = app.previews.get_or(ui.ctx(), &key, || {
        let mut tb = Table::new(5, 4, 100.0);
        tb.props.style = Some(style.to_string());
        for row in &mut tb.rows {
            for c in &mut row.cells {
                c.blocks = vec![para_block(Paragraph::with_text(" ", CharProps { size: Some(5.0), ..Default::default() }))];
            }
        }
        snippet_blocks(doc, vec![Block::Table(tb), Block::Para(Paragraph::new())], 104.0, 70.0, ppp * 0.48, 4.0, None, false)
    });
    if let Some(h) = tex {
        let sz = h.size_vec2() / ppp;
        let ir = Rect::from_center_size(r.center(), sz.min(vec2(54.0, 42.0)));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2((ir.width() / sz.x).min(1.0), (ir.height() / sz.y).min(1.0)));
        ui.painter().image(h.id(), ir, uv, preview_tint(&t, false));
    }
    resp.on_hover_text(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    type H = egui_kittest::Harness<'static, WordApp>;

    fn gallery() -> (H, Vec<(String, String)>) {
        let mut a = crate::window_app::app();
        a.run("text.insert", json!({"text": "Words"})).unwrap();
        let names = a.session.doc.styles.gallery().iter().map(|s| (s.id.clone(), crate::i18n::style_name(s))).collect();
        let mut h = crate::window_app::harness(a);
        h.run_steps(4);
        (h, names)
    }

    fn tiles(h: &H, name: &str) -> usize {
        h.query_all_by_label(name).filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).count()
    }

    /// The strip goes to the style of the paragraph the caret comes to, and stays where it is scrolled until then.
    #[test]
    fn the_gallery_shows_the_carets_style() {
        let (mut h, names) = gallery();
        let (last, first) = (names.last().unwrap().clone(), names[0].clone());
        assert_eq!((tiles(&h, &first.1), tiles(&h, &last.1)), (1, 0));
        h.state_mut().run("para.style", json!({"style": last.0})).unwrap();
        h.run_steps(3);
        assert_eq!((tiles(&h, &first.1), tiles(&h, &last.1)), (0, 1));
        h.get_by_label("Previous Styles").click_accesskit();
        h.run_steps(3);
        assert_eq!(tiles(&h, &last.1), 0, "scrolled away by hand");
    }

    /// More Styles shows every style of the gallery at once; the arrow keys go from tile to tile, the page shows the
    /// style they are on, and Enter applies it.
    #[test]
    fn the_whole_gallery_opens_from_the_keyboard() {
        let (mut h, names) = gallery();
        assert!(crate::keytips::open_menu(h.state_mut(), "para.style"));
        h.run_steps(8);
        for (_, name) in &names {
            assert!(tiles(&h, name) >= 1, "{name}");
        }
        for item in ["Create a Style", "Clear All Formatting", "Apply Styles"] {
            assert!(h.query_all_by_label(item).count() >= 1, "{item}");
        }
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(3);
        let on = |h: &H| {
            let focused = h.ctx.memory(|m| m.focused())?;
            names
                .iter()
                .find(|(_, name)| h.query_all_by_label(name).any(|n| n.accesskit_node().is_focused()))
                .filter(|_| focused != egui::Id::NULL)
                .cloned()
        };
        let (id, _) = on(&h).expect("a tile has the keyboard");
        assert_eq!(h.state().canvas.command_previewed().map(|c| c.1["style"].clone()), Some(json!(id)));
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(h.state().session.doc.body[0].as_para().unwrap().props.style.as_deref(), Some(id.as_str()));
        assert!(names.iter().map(|(_, name)| tiles(&h, name)).sum::<usize>() <= 6, "the gallery is closed");
        assert!(crate::keytips::tips(h.state(), "Home").contains(&("More Styles", "L".to_string())));
    }

    /// The Font dialog's sample is drawn as the document draws text: every property shows, and the paper and Switch
    /// Modes count.
    #[test]
    fn the_font_sample_shows_what_the_fields_say() {
        use doc4me_doc::props::{Underline, VertAlign};
        let white = doc4me_doc::Rgb::WHITE;
        let plain = CharProps { size: Some(20.0), ..Default::default() };
        let draw = |p: &CharProps, paper, dark| font_sample("AaBbYyZz", p, (200.0, 40.0, 1.0), paper, dark).unwrap();
        let usual = draw(&plain, white, false);
        assert_eq!(usual.size, [200, 40]);
        for (what, p) in [
            ("font", CharProps { font: Some("Source Code Pro".into()), ..plain.clone() }),
            ("size", CharProps { size: Some(30.0), ..plain.clone() }),
            ("bold", CharProps { bold: Some(true), ..plain.clone() }),
            ("small caps", CharProps { small_caps: Some(true), ..plain.clone() }),
            ("underline", CharProps { underline: Some(Underline::Wave), ..plain.clone() }),
            ("superscript", CharProps { vert_align: Some(VertAlign::Superscript), ..plain.clone() }),
            ("hidden", CharProps { hidden: Some(true), ..plain.clone() }),
            ("spacing", CharProps { spacing: Some(3.0), ..plain.clone() }),
        ] {
            assert_ne!(draw(&p, white, false).pixels, usual.pixels, "{what}");
        }
        assert_ne!(draw(&plain, white, true).pixels, usual.pixels, "Switch Modes");
        // Automatic text reads on a dark page too, and text taller than the box still shows.
        let navy = doc4me_doc::Rgb(0, 0, 64);
        assert!(draw(&plain, navy, false).pixels.iter().any(|p| p.r() > 200), "white on a dark page");
        let tall = CharProps { size: Some(72.0), ..plain };
        assert!(draw(&tall, white, false).pixels.iter().any(|p| p.r() < 60));
    }

    /// #848: each trip through the Font box loaded every family it showed, for good. Entries are
    /// now drawn with a face read for the preview alone: installed families stay unloaded.
    #[test]
    fn font_menu_entries_leave_installed_families_unloaded() {
        let db = doc4me_fonts::FontDb::global();
        let ink = |img: &egui::ColorImage| img.pixels.iter().filter(|p| p.r() < 128).count();
        assert!(ink(&font_entry_image("Source Sans 3", 1.0)) > 20, "the bundled face draws");
        assert!(ink(&font_entry_image("No Such Font 848", 1.0)) > 20, "an unknown font shows in the default face");
        // Tests running alongside share this database and may load a fallback (a math font for
        // an equation, a font for a script) at any time: leave the math fonts out, and allow a
        // stray load or two. Before #848 every family previewed was loaded.
        let shared = |f: &str| doc4me_fonts::math::MATH_SUBSTITUTES.iter().any(|n| f.eq_ignore_ascii_case(n));
        let unloaded: Vec<String> = db.families().into_iter().filter(|f| !db.is_loaded(f) && !shared(f)).take(25).collect();
        let mut loaded = Vec::new();
        for f in &unloaded {
            let img = font_entry_image(f, 1.0);
            assert_eq!(img.size, [244, 22]);
            if db.is_loaded(f) {
                loaded.push(f.clone());
            }
        }
        assert!(loaded.len() <= 2, "previewing loaded {loaded:?}");
    }

    /// #663: gallery previews are dimmed in the dark theme, unless they show Switch Modes' dark
    /// page; the light theme keeps a white page.
    #[test]
    fn previews_are_dimmed_in_the_dark_theme() {
        let (light, dark) = (crate::theme::Tokens::light(), crate::theme::Tokens::dark());
        assert_eq!(super::preview_tint(&light, false), egui::Color32::WHITE);
        assert_eq!(super::preview_tint(&dark, true), egui::Color32::WHITE, "the dark page is already dark");
        let dim = super::preview_tint(&dark, false);
        assert!(dim.r() < 0xE0 && dim.r() > 0xA0, "{dim:?}");
    }

    #[test]
    fn font_menu_previews_render_defer_and_reuse_without_deadlocking() {
        // A nested Context lock used to hang the first uncached menu entry. Bound the wait so
        // a regression fails the test instead of hanging the entire test suite.
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let ctx = egui::Context::default();
            let preview = Previews::default().font_preview_fn();
            let budget_id = egui::Id::unique("font_preview_budget");
            let sans_id = egui::Id::unique("font:Source Sans 3");
            let inter_id = egui::Id::unique("font:Inter");
            ctx.data_mut(|d| d.insert_temp(budget_id, (1.0_f64, 11_u32)));

            for time in [1.0, 2.0, 3.0] {
                let input = egui::RawInput { time: Some(time), ..Default::default() };
                ctx.run_ui(input, |ui| {
                    preview(ui, "Source Sans 3");
                    preview(ui, "Inter");
                })
                .drop_without_applying_deltas();
                ctx.data(|d| {
                    assert!(d.get_temp::<TextureHandle>(sans_id).is_some());
                    if time == 1.0 {
                        assert!(d.get_temp::<TextureHandle>(inter_id).is_none(), "over-budget entry should defer");
                        assert_eq!(d.get_temp::<(f64, u32)>(budget_id), Some((1.0, 13)));
                    } else {
                        assert!(d.get_temp::<TextureHandle>(inter_id).is_some(), "deferred entry should render next frame");
                        assert_eq!(d.get_temp::<(f64, u32)>(budget_id), Some((2.0, 1)), "cached entries should not consume budget");
                    }
                });
            }
            tx.send(()).unwrap();
        });
        rx.recv_timeout(std::time::Duration::from_secs(30)).expect("font menu preview rendering hung or failed");
        worker.join().unwrap();
    }

    /// #817: equation pictures were black on white; they are now an ink mask (white, transparent paper).
    #[test]
    fn math_pictures_are_ink_masks() {
        use doc4me_doc::math::parse_linear;
        let img = math_image(&parse_linear("x/y"), false, 12.0, 40.0, 34.0, 1.0).expect("renders");
        assert!(img.pixels.iter().any(|p| p.a() == 0), "paper is transparent");
        assert!(img.pixels.iter().any(|p| p.a() > 0), "ink is kept");
        assert!(img.pixels.iter().all(|p| *p == egui::Color32::from_white_alpha(p.a())), "ink is white, to be tinted");
    }

    #[test]
    fn ink_mask_keeps_the_ink_and_drops_the_paper() {
        let mut img = egui::ColorImage::new([3, 1], vec![egui::Color32::WHITE, egui::Color32::BLACK, egui::Color32::from_gray(128)]);
        ink_mask(&mut img);
        assert_eq!(img.pixels[0].a(), 0, "paper becomes transparent");
        assert_eq!(img.pixels[1], egui::Color32::from_white_alpha(255), "full ink stays opaque");
        assert_eq!(img.pixels[2].a(), 127, "antialiased ink keeps its coverage");
    }

    /// #535: font menu entries drew on a white strip in dark mode. They are now tinted with the
    /// theme's text colour and draw no background of their own.
    #[test]
    fn font_menu_entries_take_the_theme_text_colour() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, crate::theme::Appearance::System);
            ctx.set_theme(theme);
            let preview = Previews::default().font_preview_fn();
            let mut out = None;
            for time in [1.0, 2.0] {
                let input = egui::RawInput { time: Some(time), ..Default::default() };
                let mut o = ctx.run_ui(input, |ui| {
                    preview(ui, "Source Sans 3");
                });
                o.textures_delta.clear();
                out = Some(o);
            }
            let want = if theme == egui::Theme::Dark { Tokens::dark().text } else { Tokens::light().text };
            let shapes = out.map(|o| o.shapes).unwrap_or_default();
            let mut images = 0;
            for s in &shapes {
                match &s.shape {
                    egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                        images += 1;
                        assert!(m.vertices.iter().all(|v| v.color == want), "{theme:?}: the entry is not tinted with the text colour");
                    }
                    egui::Shape::Rect(r) => panic!("{theme:?}: an idle entry paints no background, got {:?}", r.fill),
                    _ => {}
                }
            }
            assert_eq!(images, 1, "{theme:?}: the entry draws its rendered name");
        }
    }

    /// Every style set thumbnail shows its title, heading and first body line: Word's taller line
    /// heights (1.1.0) pushed the body text below the drawn area and Heading 1 onto its edge.
    #[test]
    fn style_set_thumbnails_show_all_three_paragraphs() {
        let (w, h) = STYLE_SET_PAGE;
        let margin = 6.0;
        // The tile shows at most 60 pt of the drawing.
        assert!((h + margin) * STYLE_SET_SCALE <= 60.0, "drawn {} pt tall", (h + margin) * STYLE_SET_SCALE);
        let mut short = Vec::new();
        for name in STYLE_SETS {
            let (base, blocks) = style_set_sample(name);
            let d = snippet_doc(&base, blocks, w, margin);
            let l = doc4me_layout::layout(&d, &mut doc4me_layout::LayoutCache::new(), &Default::default());
            let mut paras = 0;
            let mut bottom = 0.0f32;
            for item in &l.pages[0].items {
                if let doc4me_layout::Placed::Lines { para, l0, y, .. } = item
                    && let (Some(first), Some(line)) = (para.lines.get(*l0), para.lines.get(*l0))
                {
                    paras += 1;
                    bottom = bottom.max(y + line.top + line.height - first.top);
                }
            }
            assert_eq!(paras, 3, "{name}");
            if bottom > h + margin {
                short.push(format!("{name}: {bottom} pt"));
            }
        }
        assert!(short.is_empty(), "first body line ends below the drawn {} pt: {short:?}", h + margin);
    }
}
