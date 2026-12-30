//! File › Print (#641): the print settings and a preview of the sheets that print.
//!
//! Doc4Me prints through a PDF that the host opens in the system's print flow, so the settings
//! here are the ones that shape that PDF: which pages, odd/even, copies and collation. They go to
//! `ui.print` / `file.printPdf` as params (see `doc4me_engine::print`). The printer, two-sided
//! printing are chosen in the system print dialog that opens next. The preview takes Word's keys ([`preview_keys`]) and zooms in on a click.

use crate::widgets::SteadyPick as _;
use std::sync::Arc;

use doc4me_engine::print::Sheet;
use doc4me_layout::DocLayout;
use egui::{Rect, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::printer_papers::Paper;
use crate::theme::{Tokens, medium, regular};
use crate::{WordApp, icons};

/// The Print page's settings. Not saved with the document or the UI state.
#[derive(Clone, Debug, PartialEq)]
pub struct PrintSettings {
    /// `all`, `current`, `selection` or `custom`.
    pub range: String,
    /// The custom range text, like `1-3, 5`.
    pub pages: String,
    /// `all`, `odd` or `even`.
    pub parity: String,
    pub copies: u32,
    pub collate: bool,
    /// The sheet shown in the preview (0-based): a page, or several with more of them per sheet.
    pub preview: usize,
    /// A preview magnification from 0.1 to 5. None fits the page.
    pub zoom: Option<f32>,
    pub pan: egui::Vec2,
    /// Chosen format for the Print page's Save a copy as control.
    pub export_format: String,
    /// `auto`, `portrait` or `landscape`.
    pub orientation: String,
    /// Pages per sheet: `1` to `16`, `booklet` or `bookletReverse`.
    pub per_sheet: String,
    /// The paper every sheet is scaled to; `none` keeps the document's.
    pub paper: String,
    /// The paper every sheet is scaled to when it is one of the printer's own.
    pub printer_paper: Option<Paper>,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings {
            range: "all".into(),
            pages: String::new(),
            parity: "all".into(),
            copies: 1,
            collate: true,
            preview: 0,
            zoom: None,
            pan: egui::Vec2::ZERO,
            export_format: "docx".into(),
            orientation: "auto".into(),
            per_sheet: "1".into(),
            paper: "none".into(),
            printer_paper: None,
        }
    }
}

impl PrintSettings {
    /// The params of `ui.print` and `file.printPdf` for these settings.
    pub fn params(&self) -> Value {
        let mut v = json!({"range": self.range, "parity": self.parity, "copies": self.copies, "collate": self.collate});
        if self.range == "custom" {
            v["pages"] = json!(self.pages);
        }
        match self.per_sheet.parse::<u32>() {
            Ok(1) => {}
            Ok(n) => v["pagesPerSheet"] = json!(n),
            Err(_) => v["pagesPerSheet"] = json!(self.per_sheet),
        }
        if let Some(paper) = &self.printer_paper {
            v["paper"] = json!([paper.size.0, paper.size.1]);
        } else if self.paper != "none" {
            v["paper"] = json!(self.paper);
        }
        v
    }

    /// Whether `other` chooses the same pages, in the same order, for the preview to stay where it is.
    fn prints_the_same(&self, other: &PrintSettings) -> bool {
        (&self.range, &self.parity) == (&other.range, &other.parity) && (self.range != "custom" || self.pages == other.pages)
    }

    /// Whether each sheet is one page of the document, all of them in order.
    fn page_by_page(&self) -> bool {
        self.range == "all" && self.parity == "all" && self.per_sheet == "1"
    }
}

/// The sheet sides one copy of the job has: the pages chosen, several on each or as a booklet, on the paper chosen.
/// While the settings choose nothing that prints (a page list half typed, which the panel says), every page alone.
fn sheets_of(app: &WordApp, settings: &PrintSettings, lay: &DocLayout) -> Vec<Sheet> {
    let current = app.session.current_pages(lay);
    let every = || doc4me_engine::print::sheets(&json!({}), lay, current);
    doc4me_engine::print::sheets(&settings.params(), lay, current).or_else(|_| every()).unwrap_or_default()
}

const RANGES: [(&str, &str); 4] = [("all", "All pages"), ("current", "Current page"), ("selection", "Selected pages"), ("custom", "Custom range")];
const PARITIES: [(&str, &str); 3] = [("all", "All pages in the range"), ("odd", "Odd pages only"), ("even", "Even pages only")];

const PER_SHEET: [(&str, &str); 8] = [
    ("1", "1 page per sheet"),
    ("2", "2 pages per sheet"),
    ("4", "4 pages per sheet"),
    ("6", "6 pages per sheet"),
    ("9", "9 pages per sheet"),
    ("16", "16 pages per sheet"),
    ("booklet", "Booklet"),
    ("bookletReverse", "Booklet, right to left"),
];

/// Read or change the current document's print preview without submitting anything.
pub(crate) fn command(app: &mut WordApp, params: &Value) -> Result<Value, String> {
    let p = params.as_object().ok_or("print page settings must be an object")?;
    let allowed = ["range", "pages", "parity", "preview", "zoom", "pagesPerSheet", "paper"];
    if p.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("unknown print page setting".into());
    }
    update_papers(app, false, app.ctx.clone().as_ref());
    let mut next = app.ui.print.clone();
    let mode = |key, choices: &[(&str, &str)]| -> Result<Option<String>, String> {
        p.get(key)
            .map(|value| {
                let value = value.as_str().filter(|v| choices.iter().any(|(id, _)| id == v)).ok_or_else(|| format!("invalid {key}"))?;
                Ok(value.to_owned())
            })
            .transpose()
    };
    if let Some(range) = mode("range", &RANGES)? {
        next.range = range;
    }
    if let Some(parity) = mode("parity", &PARITIES)? {
        next.parity = parity;
    }
    if let Some(n) = p.get("pagesPerSheet") {
        let code = n.as_u64().map(|n| n.to_string()).or_else(|| n.as_str().map(str::to_owned)).unwrap_or_default();
        next.per_sheet = PER_SHEET.iter().find(|(id, _)| *id == code).ok_or("invalid pagesPerSheet")?.0.into();
    }
    if let Some(paper) = p.get("paper") {
        let name = paper.as_str().ok_or("invalid paper")?;
        let standard = if name == "none" { Some("none") } else { doc4me_geom::paper_by_name(name).map(|(name, _, _)| name) };
        next.printer_paper = None;
        if let Some(standard) = standard {
            next.paper = standard.into();
        } else {
            next.printer_paper = Some(app.printing.papers.named(name).ok_or("invalid paper")?.clone());
        }
    }
    if let Some(pages) = p.get("pages") {
        next.pages = pages
            .as_str()
            .filter(|v| v.chars().count() <= doc4me_engine::print::MAX_SPEC_CHARS)
            .ok_or("pages must be a page list of at most 500 characters")?
            .into();
    }
    if !next.prints_the_same(&app.ui.print) {
        next.preview = 0;
        next.pan = egui::Vec2::ZERO;
    }
    let lay = if let Some(ctx) = app.ctx.as_ref() { layout_of(app, ctx) } else { app.session.print_layout(app.session.prefs.print_markup) };
    let page_count = lay.pages.len();
    let sheet_count = sheets_of(app, &next, &lay).len();
    if let Some(page) = p.get("preview") {
        next.preview = page.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|&n| n < sheet_count).ok_or("no such preview page (0-based)")?;
        next.pan = egui::Vec2::ZERO;
    }
    if let Some(zoom) = p.get("zoom") {
        next.zoom = if zoom.is_null() {
            None
        } else {
            Some(zoom.as_f64().filter(|v| (0.1..=5.0).contains(v)).ok_or("zoom must be 0.1–5 or null to fit")? as f32)
        };
        next.pan = egui::Vec2::ZERO;
    }
    next.preview = next.preview.min(sheet_count.saturating_sub(1));
    let mm = |points: f32| (points * 254.0 / 72.0).round() / 10.0;
    let own: Vec<Value> =
        app.printing.papers.list().iter().map(|p| json!({"name": p.name, "media": p.media, "mm": [mm(p.size.0), mm(p.size.1)]})).collect();
    let result = json!({"preview": next.preview, "range": next.range, "pages": next.pages, "parity": next.parity, "zoom": next.zoom, "pagesPerSheet": next.per_sheet,
        "paper": next.printer_paper.as_ref().map_or(next.paper.as_str(), |p| p.media.as_str()), "pageCount": page_count, "sheetCount": sheet_count,
        "printerPapers": own, "findingPapers": app.printing.papers.asking()});
    app.ui.print = next;
    Ok(result)
}

/// Keep the papers offered those of the printer chosen; another printer may not have the one picked.
pub(crate) fn update_papers(app: &mut WordApp, again: bool, ctx: Option<&egui::Context>) {
    let ask = app.services.print_papers;
    app.printing.papers.update(&app.printing.settings.printer, again, ask, ctx);
    if app.ui.print.printer_paper.as_ref().is_some_and(|paper| !app.printing.papers.list().contains(paper)) {
        app.ui.print.printer_paper = None;
        app.ui.print.paper = "none".into();
    }
}

/// The printer's own paper a job is for: the one its `paper` names, whose size takes the name's place, or the one
/// picked on the Print page when the job is of its size.
pub(crate) fn printers_paper(app: &WordApp, params: &mut Value) -> Option<Paper> {
    let asked = params.get("paper")?;
    let size = |p: &Paper| json!([p.size.0, p.size.1]);
    if let Some(name) = asked.as_str() {
        if doc4me_engine::print::paper(params).is_ok() {
            return None;
        }
        let paper = app.printing.papers.named(name)?.clone();
        params["paper"] = size(&paper);
        return Some(paper);
    }
    app.ui.print.printer_paper.clone().filter(|p| size(p) == *asked)
}

/// Scale to paper size: the standard sizes, then the papers of the chosen printer.
fn paper_choice(app: &mut WordApp, ui: &mut Ui) {
    let label = |name: &str, w: f32, h: f32| format!("{name}   {} × {}", crate::options::length(w), crate::options::length(h));
    let own = |p: &Paper| label(&p.name, p.size.0, p.size.1);
    let settings = &mut app.ui.print;
    let standard = || doc4me_geom::paper_by_name(&settings.paper).map_or_else(|| tl!("No scaling").to_owned(), |(name, w, h)| label(name, w, h));
    let shown = settings.printer_paper.as_ref().map_or_else(standard, own);
    egui::ComboBox::from_id_salt("print_paper").width(260.0).height(360.0).selected_text(shown).show_ui(
        ui,
        crate::rtl::inside(|ui| {
            let sizes = doc4me_geom::PAPER_SIZES.iter().map(|&(name, w, h)| (name, label(name, w, h)));
            for (id, name) in std::iter::once(("none", tl!("No scaling").to_owned())).chain(sizes) {
                if ui.pick_label(settings.printer_paper.is_none() && settings.paper == id, name).clicked() {
                    (settings.paper, settings.printer_paper) = (id.into(), None);
                }
            }
            // The same paper under the same name is in the list above.
            for (i, paper) in app.printing.papers.list().iter().filter(|p| doc4me_geom::paper_by_name(&p.name).is_none()).enumerate() {
                if i == 0 {
                    ui.separator();
                }
                if ui.pick_label(settings.printer_paper.as_ref() == Some(paper), own(paper)).clicked() {
                    settings.printer_paper = Some(paper.clone());
                }
            }
        }),
    );
}

/// A choice list over `(id, label)` pairs; true when the choice changed.
fn choice(ui: &mut Ui, salt: &str, current: &mut String, items: &[(&str, &str)]) -> bool {
    choice_of(ui, salt, current, items, None)
}

/// [`choice`], called what the label `by` says: it isn't right below that.
fn choice_of(ui: &mut Ui, salt: &str, current: &mut String, items: &[(&str, &str)], by: Option<egui::Id>) -> bool {
    let shown = items.iter().find(|(id, _)| *id == current.as_str()).map_or("", |(_, l)| *l);
    let mut changed = false;
    let list = egui::ComboBox::from_id_salt(salt).width(260.0).selected_text(tl!(shown)).show_ui(
        ui,
        crate::rtl::inside(|ui| {
            for (id, label) in items {
                if ui.pick_label(current == id, tl!(label)).clicked() && current != id {
                    *current = (*id).to_string();
                    changed = true;
                }
            }
        }),
    );
    if let Some(by) = by {
        list.response.labelled_by(by);
    }
    changed
}

/// What the preview's pages are made from: the document and its revision, the fonts there are, and
/// how the print job marks changes, draws digits and names the file. Fonts and names change with no
/// edit to the document.
type MadeFrom = (u64, u64, u64, doc4me_engine::io::ExportOptions);

fn made_from(app: &WordApp) -> MadeFrom {
    let options = doc4me_engine::cmd::file::export_options(&app.session, &json!({}));
    (app.session.document_id(), app.session.rev(), app.font_generation, options)
}

/// The output layout, kept while what it is made from is unchanged (laying out every frame would
/// be slow).
fn layout_of(app: &WordApp, ctx: &egui::Context) -> Arc<DocLayout> {
    let id = egui::Id::unique("print_page_layout");
    let key = made_from(app);
    if let Some((k, l)) = ctx.data(|d| d.get_temp::<(MadeFrom, Arc<DocLayout>)>(id))
        && k == key
    {
        return l;
    }
    let l = app.session.print_layout(key.3.markup);
    ctx.data_mut(|d| d.insert_temp(id, (key, l.clone())));
    l
}

/// How the preview draws a page: as the print job does, with headers at full strength and tracked
/// changes only with Print Markup, marked as Track Changes Options say.
pub(crate) fn preview_options(app: &WordApp) -> doc4me_render::RenderOptions {
    let export = doc4me_engine::cmd::file::export_options(&app.session, &json!({}));
    let mut opts = doc4me_engine::io_ext::page_image_options(&export);
    opts.display.markup = export.markup;
    opts
}

/// One sheet as it prints, at `scale` pixels to the point: each page in its place, shrunk to it and centred.
fn sheet_picture(app: &WordApp, lay: &DocLayout, sheet: &Sheet, scale: f32) -> egui::ColorImage {
    let side = |points: f32| ((points * scale).round() as usize).clamp(1, doc4me_render::MAX_SIDE as usize);
    let mut image = egui::ColorImage::filled([side(sheet.width), side(sheet.height)], egui::Color32::WHITE);
    let options = preview_options(app);
    for slot in &sheet.slots {
        let Some(page) = lay.pages.get(slot.page) else { continue };
        let fit = (slot.width / page.w.max(1.0)).min(slot.height / page.h.max(1.0));
        if !(fit.is_finite() && fit > 0.0) {
            continue;
        }
        let at = |start: f32, room: f32, size: f32| ((start + (room - size * fit) / 2.0) * scale).round() as i64;
        let picture = doc4me_render::render_page(&app.session.doc, page, fit * scale, &options);
        let (x, y) = (at(slot.x, slot.width, page.w), at(slot.y, slot.height, page.h));
        put_page(&mut image, &picture.to_straight(), picture.width as usize, x, y);
    }
    image
}

/// Lay a page's straight RGBA pixels on the paper with its corner at (`left`, `top`), cut at the paper's edges.
fn put_page(paper: &mut egui::ColorImage, page: &[u8], page_width: usize, left: i64, top: i64) {
    let [width, height] = paper.size;
    let inside = |at: i64, size: usize| usize::try_from(at).ok().filter(|at| *at < size);
    for (row, line) in page.chunks_exact(page_width.max(1).saturating_mul(4)).enumerate() {
        let Some(y) = inside(top.saturating_add(row as i64), height) else { continue };
        for (column, ink) in line.as_chunks::<4>().0.iter().enumerate() {
            let Some(under) = inside(left.saturating_add(column as i64), width).and_then(|x| paper.pixels.get_mut(y * width + x)) else { continue };
            let cover = u32::from(ink[3]);
            let mix = |ink: u8, under: u8| ((u32::from(ink) * cover + u32::from(under) * (255 - cover) + 127) / 255) as u8;
            *under = egui::Color32::from_rgb(mix(ink[0], under.r()), mix(ink[1], under.g()), mix(ink[2], under.b()));
        }
    }
}

/// What a sheet's texture was drawn from: the document, the settings that place its pages, which sheet, how wide, the
/// screen's density and the graphics card's limit.
type SheetKey = (MadeFrom, String, usize, u32, u32, usize);

/// The texture of one sheet, drawn again only when what it shows or its size changes.
fn sheet_texture(
    app: &WordApp,
    ctx: &egui::Context,
    lay: &DocLayout,
    sheets: &[Sheet],
    index: usize,
    width: f32,
    cache: &str,
) -> Option<TextureHandle> {
    // Keep preview and visible thumbnails independently, with a bounded number of textures.
    let id = egui::Id::unique((cache, index % 16));
    // The graphics card's limit changes with it, as when the window moves to another one's display.
    let side = ctx.input(|i| i.max_texture_side);
    let sheet = sheets.get(index)?;
    let placed = format!("{sheet:?}");
    let key: SheetKey = (made_from(app), placed, index, width.to_bits(), ctx.pixels_per_point().to_bits(), side);
    if let Some((k, t)) = ctx.data(|d| d.get_temp::<(SheetKey, TextureHandle)>(id))
        && k == key
    {
        return Some(t);
    }
    // A texture over the device limit panics wgpu outside `Session::run`: the scale is lowered so
    // neither side passes it (the texture is painted into the sheet's rect, only stretched).
    let max_tex = side.min(doc4me_render::MAX_SIDE as usize).max(2) as f32 - 1.0;
    let (w, h) = (sheet.width.max(1.0), sheet.height.max(1.0));
    let scale = (width / w * ctx.pixels_per_point()).clamp(0.05, 4.0).min(max_tex / w).min(max_tex / h);
    let image = sheet_picture(app, lay, sheet, scale);
    if image.size.iter().any(|side| *side as f32 > max_tex + 1.0) {
        return None;
    }
    let tex = ctx.load_texture(cache, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, (key, tex.clone())));
    Some(tex)
}

/// "Page 2 of 5", or "Sheet 2 of 3" where a sheet isn't simply the document's page of that number.
fn sheet_name(settings: &PrintSettings, index: usize, total: usize) -> String {
    let words = if settings.page_by_page() { tl!("Page {page} of {pages}") } else { tl!("Sheet {page} of {pages}") };
    crate::i18n::fmt(words, &[("page", &(index + 1).to_string()), ("pages", &total.to_string())])
}

/// The Print page: page thumbnails, a large preview, and a settings panel.
pub fn show(app: &mut WordApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    if crate::backstage::just_shown(&ctx, "print_page_drawn") {
        app.printing.opened();
        app.printing.properties.forget();
    }
    let lay = layout_of(app, &ctx);
    let sheets = sheets_of(app, &app.ui.print, &lay);
    app.ui.print.preview = app.ui.print.preview.min(sheets.len().saturating_sub(1));
    let full = ui.available_rect_before_wrap();
    let panel_w = 320.0_f32.min(full.width() * 0.6).max(220.0);
    let panel = Rect::from_min_max(pos2(full.max.x - panel_w, full.min.y), full.max);
    let panel = crate::rtl::flip(full, panel);
    let thumbs = full.width() >= panel_w + 96.0 + 40.0 + 320.0;
    let mut left = full.min.x;
    if thumbs {
        let area = Rect::from_min_max(pos2(left, full.min.y), pos2(left + 96.0, full.max.y));
        let area = crate::rtl::flip(full, area);
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| thumbnails(app, ui, &lay, &sheets));
        left += 116.0;
    }
    let center = Rect::from_min_max(pos2(left, full.min.y), pos2((full.max.x - panel_w - 20.0).max(left + 60.0), full.max.y));
    let center = crate::rtl::flip(full, center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
        crate::rtl::left_to_right(ui, |ui| {
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| preview(app, ui, &lay, &sheets));
        });
    });
    settings_panel(app, ui, panel, &lay);
    ui.allocate_rect(full, Sense::hover());
}

fn thumbnails(app: &mut WordApp, ui: &mut Ui, lay: &DocLayout, sheets: &[Sheet]) {
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    let width = 72.0;
    let total = sheets.len();
    let row_h = sheets.first().map_or(120.0, |sheet| width * sheet.height.max(1.0) / sheet.width.max(1.0) + 26.0);
    egui::ScrollArea::vertical().id_salt("print_thumbnails").auto_shrink([false, false]).show_rows(ui, row_h, total, |ui, rows| {
        for page in rows {
            let aspect = sheets.get(page).map_or(1.3, |s| s.height.max(1.0) / s.width.max(1.0));
            let height = (width * aspect).min(row_h - 26.0);
            let (cell, response) = ui.allocate_exact_size(vec2(88.0, row_h), Sense::click());
            let rect = Rect::from_min_size(pos2(cell.center().x - width / 2.0, cell.min.y + 6.0), vec2(width, height));
            let label = sheet_name(&app.ui.print, page, total);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, page == app.ui.print.preview, &label));
            ui.painter().rect_filled(rect.translate(vec2(1.0, 2.0)), 0.0, t.page_shadow);
            ui.painter().rect(rect, 0.0, egui::Color32::WHITE, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            if let Some(texture) = sheet_texture(app, &ctx, lay, sheets, page, width, "print_thumbnail") {
                ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            if page == app.ui.print.preview {
                ui.painter().rect_stroke(rect.expand(3.0), 2.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
            }
            ui.painter().text(
                pos2(cell.center().x, rect.max.y + 12.0),
                egui::Align2::CENTER_CENTER,
                (page + 1).to_string(),
                regular(12.0),
                t.text_dim,
            );
            if response.clicked() {
                app.ui.print.preview = page;
            }
        }
    });
}

fn settings_panel(app: &mut WordApp, ui: &mut Ui, panel: Rect, lay: &DocLayout) {
    let t = Tokens::get(ui.ctx());
    let total = lay.pages.len();
    let before = app.ui.print.clone();
    let current = app.session.current_pages(lay);
    ui.painter().rect(panel, 8.0, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let inner = panel.shrink2(vec2(16.0, 14.0));
    let footer = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 80.0), inner.max);
    let body = Rect::from_min_max(inner.min, pos2(inner.max.x, footer.min.y - 12.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
        egui::ScrollArea::vertical().id_salt("print_settings").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(body.width());
            ui.label(egui::RichText::new(tl!("Print")).font(medium(20.0)));
            ui.add_space(8.0);
            let native = app.services.print_native.is_some();
            if native {
                app.ui.print.copies = app.printing.settings.copies;
            }
            // The button leads the settings, above the printer, where it needs no scrolling.
            let hook = native || app.services.print.is_some();
            let ready = hook && (!native || app.printing.ready());
            // Return prints while no box or button has the keyboard: a focused one takes it itself.
            let free = ui.memory(|m| m.focused().is_none()) && app.dialog.is_none() && !app.file_dialog_open() && !egui::Popup::is_any_open(ui.ctx());
            let enter = ready && free && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            ui.horizontal(|ui| {
                if (hook && ui.add_enabled(ready, crate::widgets::primary_button(ui, tl!("Print"))).clicked()) || enter {
                    let params = app.ui.print.params();
                    let _ = app.run("ui.print", params);
                }
                if ui.button(tl!("Save these pages as PDF…")).clicked() {
                    app.print_pdf_dialog();
                }
            });
            if native && app.printing.busy() && ui.button(tl!("Cancel printing")).clicked() {
                let _ = app.run("ui.printCancel", json!({}));
            }
            crate::backstage::export_refusal(app, ui);
            if !native && hook {
                ui.label(
                    egui::RichText::new(tl!("The printer, two-sided printing and pages per sheet are chosen in that dialog.")).color(t.text_dim),
                );
            } else if !native {
                ui.label(egui::RichText::new(tl!("Printing goes through a PDF you can print from any viewer.")).color(t.text_dim));
            }
            ui.add_space(8.0);
            if native {
                ui.label(tl!("Printer settings"));
                if let Some(discover) = app.services.printers.as_ref() {
                    crate::printing::show(&mut app.printing, ui, discover, |text| tl!(text).to_string());
                } else {
                    ui.label(tl!("Native printer settings are unavailable here."));
                }
                crate::printer_options::show(app, ui);
                ui.add_space(8.0);
            }
            ui.label(egui::RichText::new(tl!("Copies")).font(medium(13.0)));
            ui.horizontal(|ui| {
                let mut copies = app.ui.print.copies;
                ui.add_enabled(
                    !native || !app.printing.busy(),
                    egui::DragValue::new(&mut copies).range(1..=doc4me_engine::print::MAX_COPIES).clamp_existing_to_range(false).speed(0.2),
                );
                app.ui.print.copies = copies.clamp(1, doc4me_engine::print::MAX_COPIES);
                if native {
                    app.printing.settings.copies = app.ui.print.copies;
                }
                if copies > 1 {
                    ui.checkbox(&mut app.ui.print.collate, tl!("Collate copies"));
                }
            });
            let heading = ui.label(egui::RichText::new(tl!("Pages")).font(medium(13.0))).id;
            choice(ui, "print_range", &mut app.ui.print.range, &RANGES);
            // Typing pages chooses the custom range; clearing them prints everything, as in Word.
            let pages = ui.add(
                crate::widgets::text_line(&mut app.ui.print.pages)
                    .hint_text(tl!("Pages like 1-3, 5"))
                    .desired_width(body.width() - 8.0)
                    .char_limit(doc4me_engine::print::MAX_SPEC_CHARS),
            );
            let pages = pages.labelled_by(heading);
            if pages.changed() {
                app.ui.print.range = if app.ui.print.pages.trim().is_empty() { "all" } else { "custom" }.into();
            }
            choice_of(ui, "print_parity", &mut app.ui.print.parity, &PARITIES, Some(heading));
            ui.label(egui::RichText::new(tl!("Pages per sheet")).font(medium(13.0)));
            choice(ui, "print_sheet", &mut app.ui.print.per_sheet, &PER_SHEET);
            ui.label(egui::RichText::new(tl!("Scale to paper size")).font(medium(13.0)));
            paper_choice(app, ui);
            let mut markup = app.session.prefs.print_markup;
            if ui
                .checkbox(&mut markup, tl!("Print Markup"))
                .on_hover_text(tl!(
                    "Comments beside each page and tracked changes in PDFs, prints and images; a comment list at the end of web pages, Markdown and text."
                ))
                .changed()
            {
                let _ = app.run("file.printMarkup", json!({"value": markup}));
            }
            if crate::widgets::say_link(ui.link(tl!("Page Setup"))).clicked() {
                let _ = app.run("ui.dialog", json!({"name": "pageSetup"}));
            }
            match doc4me_engine::print::plan(&app.ui.print.params(), total, current) {
                Ok(plan) => {
                    let message = crate::i18n::fmt(
                        tl!("{count} of {total} pages will print"),
                        &[("count", &plan.chosen.to_string()), ("total", &total.to_string())],
                    );
                    ui.label(egui::RichText::new(message).color(t.text_dim));
                }
                Err(error) => {
                    ui.label(egui::RichText::new(crate::i18n::refusal(&error.to_string())).color(t.red));
                }
            }
        });
    });
    // Other pages: the preview starts at the first sheet that prints.
    if !app.ui.print.prints_the_same(&before) {
        app.ui.print.preview = 0;
        app.ui.print.pan = egui::Vec2::ZERO;
    }
    ui.painter().hline(panel.x_range().shrink(1.0), footer.min.y - 8.0, Stroke::new(1.0, t.border));
    ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
        ui.label(egui::RichText::new(tl!("Save a copy as")).font(medium(12.5)).color(t.text_dim));
        ui.horizontal(|ui| {
            format_picker(app, ui);
            if ui.button(tl!("Save")).clicked() {
                let format = app.ui.print.export_format.clone();
                app.export_dialog(&format);
            }
        });
    });
}

const SAVE_FORMATS: [(&str, &str, &str, (u8, u8, u8)); 12] = [
    ("PDF document (*.pdf)", "pdf", "PDF", (220, 38, 38)),
    ("Word document (*.docx)", "docx", "DOC", (43, 87, 154)),
    ("Word XML Document (*.xml)", "xml", "XML", (79, 122, 199)),
    ("Word 2003 XML Document (*.xml)", EXPORT_WORD_2003, "XML", (106, 121, 153)),
    ("OpenDocument Text (*.odt)", "odt", "ODT", (14, 165, 233)),
    ("Rich Text Format (*.rtf)", "rtf", "RTF", (124, 58, 237)),
    ("Web page (*.html)", "html", "HTM", (234, 88, 12)),
    ("Markdown (*.md)", "md", "MD", (51, 65, 85)),
    ("LaTeX (*.tex)", "tex", "TEX", (5, 150, 105)),
    ("Plain text (*.txt)", "txt", "TXT", (100, 116, 139)),
    ("Page image (*.png)", "png", "PNG", (219, 39, 119)),
    ("Page image (*.jpg, *.jpeg)", "jpg", "JPG", (191, 79, 105)),
];

fn format_picker(app: &mut WordApp, ui: &mut Ui) {
    let selected = SAVE_FORMATS.iter().find(|format| format.1 == app.ui.print.export_format).unwrap_or(&SAVE_FORMATS[1]);
    egui::ComboBox::from_id_salt("print_export_format").selected_text(tl!(selected.0)).width(200.0).show_ui(
        ui,
        crate::rtl::inside(|ui| {
            for (label, ext, tag, (r, g, b)) in SAVE_FORMATS {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tag, regular(7.0), egui::Color32::WHITE);
                    if ui.pick_label(app.ui.print.export_format == ext, tl!(label)).clicked() {
                        app.ui.print.export_format = ext.into();
                    }
                });
            }
        }),
    );
}

/// Word's keys on the print preview, when nothing else has the keyboard: Page Up / Page Down move
/// by a page, Ctrl+Home / Ctrl+End go to the first and last page, and the arrow keys move around a
/// zoomed-in page (or by a page when it isn't zoomed).
pub fn preview_keys(app: &mut WordApp, ctx: &egui::Context, total: usize) {
    if ctx.egui_wants_keyboard_input() || total == 0 {
        return;
    }
    let s = &mut app.ui.print;
    let last = total - 1;
    ctx.input_mut(|i| {
        let step = 0.25;
        if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Home) {
            s.preview = 0;
        }
        if i.consume_key(egui::Modifiers::COMMAND, egui::Key::End) {
            s.preview = last;
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown) {
            s.preview = (s.preview + 1).min(last);
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp) {
            s.preview = s.preview.saturating_sub(1);
        }
        for (key, dx, dy) in [
            (egui::Key::ArrowLeft, -step, 0.0),
            (egui::Key::ArrowRight, step, 0.0),
            (egui::Key::ArrowUp, 0.0, -step),
            (egui::Key::ArrowDown, 0.0, step),
        ] {
            if i.consume_key(egui::Modifiers::NONE, key) {
                if s.zoom.is_some_and(|zoom| zoom > 1.0) {
                    s.pan = (s.pan + vec2(dx, dy)).clamp(egui::Vec2::ZERO, vec2(1.0, 1.0));
                } else if dx + dy > 0.0 {
                    s.preview = (s.preview + 1).min(last);
                } else {
                    s.preview = s.preview.saturating_sub(1);
                }
            }
        }
    });
}

/// The preview: one sheet with Previous/Next, zoomed in by a click.
fn preview(app: &mut WordApp, ui: &mut Ui, lay: &DocLayout, sheets: &[Sheet]) {
    let total = sheets.len();
    let t = Tokens::get(ui.ctx());
    let ctx = ui.ctx().clone();
    preview_keys(app, &ctx, total);
    let width = ui.available_width().clamp(140.0, 620.0);
    let page = app.ui.print.preview.min(total.saturating_sub(1));
    app.ui.print.preview = page;
    let aspect = sheets.get(page).map_or(11.0 / 8.5, |s| s.height.max(1.0) / s.width.max(1.0)).clamp(0.2, 5.0);
    let (r, resp) = ui.allocate_exact_size(vec2(width, width * aspect), Sense::click());
    let label = sheet_name(&app.ui.print, page, total);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    ui.painter().rect_filled(r.translate(vec2(2.0, 3.0)), 0.0, t.page_shadow);
    ui.painter().rect(r, 0.0, egui::Color32::WHITE, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
    // Zoomed in, half the page across and down shows, from `pan` (rendered at twice the width).
    let s = &app.ui.print;
    let scale = s.zoom.unwrap_or(1.0);
    let span = 1.0 / scale.max(1.0);
    let min = pos2(s.pan.x * (1.0 - span), s.pan.y * (1.0 - span));
    let uv = Rect::from_min_max(min, min + vec2(span, span));
    if let Some(tex) = sheet_texture(app, &ctx, lay, sheets, page, width * scale, "print_page_texture") {
        let painted = Rect::from_center_size(r.center(), r.size() * scale.min(1.0));
        ui.painter().image(tex.id(), painted, uv, egui::Color32::WHITE);
    }
    let tip = if app.ui.print.zoom.is_some() { tl!("Zoom to Page") } else { tl!("Zoom In") };
    if resp.on_hover_text(tip).clicked() {
        let s = &mut app.ui.print;
        s.zoom = s.zoom.is_none().then_some(2.0);
        s.pan = egui::Vec2::ZERO;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let nav = |ui: &mut Ui, icon: &str, tip: &str, enabled: bool| {
            let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
            let col = if enabled { t.icon } else { t.text_disabled };
            if enabled && (resp.hovered() || resp.has_focus()) {
                ui.painter().rect_filled(r, 3.0, t.hover);
            }
            icons::paint(ui.painter(), r.shrink(4.0), icon, col, col);
            enabled && resp.on_hover_text(tip).clicked()
        };
        let pages = app.ui.print.page_by_page();
        if nav(ui, "chevronLeft", if pages { tl!("Previous Page") } else { tl!("Previous sheet") }, page > 0) {
            app.ui.print.preview = page - 1;
        }
        ui.label(egui::RichText::new(&label).font(regular(13.0)));
        if nav(ui, "chevronRight", if pages { tl!("Next Page") } else { tl!("Next sheet") }, page + 1 < total) {
            app.ui.print.preview = page + 1;
        }
    });
}

/// The export type that writes Word 2003 XML, whose files end in .xml like Word XML's.
pub(crate) const EXPORT_WORD_2003: &str = doc4me_engine::cmd::file::FORMAT_WORD_2003;

/// The ending of the files the export type `ext` writes.
pub(crate) fn export_file_ext(ext: &str) -> &str {
    if ext == EXPORT_WORD_2003 { "xml" } else { ext }
}

/// The "save a copy" formats: name and type (its extension, but for [`EXPORT_WORD_2003`]).
pub(crate) const EXPORT_FORMATS: [(&str, &str); 14] = [
    ("PDF document (*.pdf)", "pdf"),
    ("Word document (*.docx)", "docx"),
    ("Word XML Document (*.xml)", "xml"),
    ("Word 2003 XML Document (*.xml)", EXPORT_WORD_2003),
    ("OpenDocument Text (*.odt)", "odt"),
    ("OpenDocument Text Template (*.ott)", "ott"),
    ("Flat OpenDocument Text (*.fodt)", "fodt"),
    ("Rich Text Format (*.rtf)", "rtf"),
    ("Web page (*.html)", "html"),
    ("Markdown (*.md)", "md"),
    ("LaTeX (*.tex)", "tex"),
    ("Plain text (*.txt)", "txt"),
    ("Page image (*.png)", "png"),
    ("Page image (*.jpg, *.jpeg)", "jpg"),
];

/// The "save a copy" formats (File › Export, and below the settings on the Print page).
pub fn export_formats(app: &mut WordApp, ui: &mut Ui) {
    for (label, ext) in EXPORT_FORMATS {
        if ui.add(egui::Button::new(egui::RichText::new(tl!(label)).font(medium(13.5))).min_size(vec2(320.0, 34.0))).clicked() {
            app.export_dialog(ext);
        }
        ui.add_space(4.0);
    }
    // Linux and the BSDs: the built-in browser, which lists these formats too, when the system dialog doesn't show up.
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    if ui
        .add(egui::Button::new(egui::RichText::new(tl!("Browse in Doc4Me…")).font(medium(13.5))).min_size(vec2(320.0, 34.0)))
        .on_hover_text(tl!("Choose where to save with Doc4Me's own browser when the system file dialog doesn't appear."))
        .clicked()
    {
        let _ = app.run("ui.fileBrowser", json!({"purpose": "export"}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_command_validates_atomically_and_keeps_unsaved_edits() {
        let mut app = WordApp::new(doc4me_engine::Session::new_blank(), crate::Services::default());
        app.run("text.insert", json!({"text": "First"})).unwrap();
        app.run("insert.pageBreak", json!({})).unwrap();
        app.run("text.insert", json!({"text": "Second"})).unwrap();
        let reply = app.execute("ui.printPage", json!({"preview": 1, "zoom": 3.0})).unwrap();
        assert_eq!(reply["preview"], 1);
        assert_eq!(reply["zoom"], 3.0);
        let before = app.ui.print.clone();
        assert!(app.execute("ui.printPage", json!({"preview": 2, "zoom": 1.5})).is_err());
        assert_eq!(app.ui.print, before);
        assert!(app.session.dirty);
        assert!(app.session.doc.plain_text(doc4me_doc::StoryRef::Body).contains("Second"));
    }

    /// Word's preview keys on File › Print: Page Down / Page Up step through the pages, Ctrl+End
    /// and Ctrl+Home go to the last and first, the arrows step through pages, or move around the
    /// page once it's zoomed in.
    /// Fonts that come or go and a new file name change the printed pages with no edit; another
    /// document at the same revision is another preview.
    #[test]
    fn the_preview_follows_fonts_names_and_the_document() {
        let ctx = egui::Context::default();
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Some text")), crate::Services::default());
        let first = layout_of(&a, &ctx);
        assert!(Arc::ptr_eq(&first, &layout_of(&a, &ctx)), "kept while nothing changes");
        a.font_generation = a.font_generation.wrapping_add(1);
        let fonts = layout_of(&a, &ctx);
        assert!(!Arc::ptr_eq(&first, &fonts));
        let rev = a.session.rev();
        a.run("file.rename", json!({"name": "Quarterly report"})).unwrap();
        assert_eq!(a.session.rev(), rev, "no edit");
        let named = layout_of(&a, &ctx);
        assert!(!Arc::ptr_eq(&fonts, &named));
        let before = made_from(&a);
        let other = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Other text")), crate::Services::default());
        assert_ne!(before.0, made_from(&other).0, "each document has its own preview");
    }

    /// The preview has the print job's pages: without Print Markup tracked deletions take no room.
    #[test]
    fn the_preview_has_the_print_jobs_pages() {
        let ctx = egui::Context::default();
        let text: Vec<String> = (0..200).map(|i| format!("Line {i} of the old text")).collect();
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(&text.join("\n"))), crate::Services::default());
        a.run("review.trackChanges", json!({"value": true})).unwrap();
        a.run("select.all", json!({})).unwrap();
        a.run("text.insert", json!({"text": "Kept"})).unwrap();
        let pages = |a: &WordApp| (layout_of(a, &ctx).pages.len(), a.session.print_pdf(&json!({})).unwrap().1.chosen);
        a.run("file.printMarkup", json!({"value": true})).unwrap();
        let (marked, job) = pages(&a);
        assert!(marked > 1 && marked == job, "{marked} vs {job}");
        a.run("file.printMarkup", json!({"value": false})).unwrap();
        assert_eq!(pages(&a), (1, 1));
        a.run("file.printMarkup", json!({"value": true})).unwrap();
        a.run("review.trackingOptions", json!({"deleteMark": "hidden"})).unwrap();
        assert_eq!(pages(&a), (1, 1));
    }

    /// Two pages side by side on a landscape sheet: each page's ink is in its own half, in order, and the paper round
    /// them stays white.
    #[test]
    fn a_sheet_shows_its_pages_where_they_print() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("\u{c}Text")), Default::default());
        let ctx = egui::Context::default();
        a.ui.print.per_sheet = "2".into();
        let lay = layout_of(&a, &ctx);
        let sheets = sheets_of(&a, &a.ui.print, &lay);
        assert_eq!((lay.pages.len(), sheets.len()), (2, 1));
        let image = sheet_picture(&a, &lay, &sheets[0], 1.0);
        assert!(image.size[0] > image.size[1], "landscape: {:?}", image.size);
        let ink = |from: usize, to: usize| {
            (0..image.size[1]).flat_map(|y| (from..to).map(move |x| (x, y))).filter(|&(x, y)| image.pixels[y * image.size[0] + x].r() < 128).count()
        };
        let half = image.size[0] / 2;
        assert_eq!(ink(0, half), 0, "the first page is empty");
        assert!(ink(half, image.size[0]) > 5, "the second has the text");
        // A page that hangs over the paper is cut at its edges.
        let mut paper = egui::ColorImage::filled([2, 2], egui::Color32::WHITE);
        put_page(&mut paper, &[0, 0, 0, 255].repeat(9), 3, -2, 1);
        assert_eq!(paper.pixels.iter().map(|c| c.r()).collect::<Vec<_>>(), [255, 255, 0, 255]);
        put_page(&mut paper, &[], 0, i64::MAX, i64::MIN);
    }

    #[test]
    fn preview_keys_move_through_the_pages_like_word() {
        let text = (1..=200).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(&text)), Default::default());
        let total = a.session.layout().pages.len();
        assert!(total >= 3, "{total} pages");
        let ctx = egui::Context::default();
        let press = |a: &mut WordApp, key: egui::Key, modifiers: egui::Modifiers| {
            let e = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), e], ..Default::default() }, |ui| {
                preview_keys(a, ui.ctx(), total)
            })
            .drop_without_applying_deltas();
        };
        press(&mut a, egui::Key::PageDown, egui::Modifiers::NONE);
        press(&mut a, egui::Key::PageDown, egui::Modifiers::NONE);
        assert_eq!(a.ui.print.preview, 2);
        press(&mut a, egui::Key::PageUp, egui::Modifiers::NONE);
        assert_eq!(a.ui.print.preview, 1);
        press(&mut a, egui::Key::End, egui::Modifiers::COMMAND);
        assert_eq!(a.ui.print.preview, total - 1);
        press(&mut a, egui::Key::PageDown, egui::Modifiers::NONE);
        assert_eq!(a.ui.print.preview, total - 1, "stays on the last page");
        press(&mut a, egui::Key::Home, egui::Modifiers::COMMAND);
        assert_eq!(a.ui.print.preview, 0);
        press(&mut a, egui::Key::ArrowRight, egui::Modifiers::NONE);
        assert_eq!(a.ui.print.preview, 1, "an arrow moves a page when not zoomed");
        a.ui.print.zoom = Some(2.0);
        press(&mut a, egui::Key::ArrowRight, egui::Modifiers::NONE);
        press(&mut a, egui::Key::ArrowDown, egui::Modifiers::NONE);
        assert_eq!((a.ui.print.preview, a.ui.print.pan), (1, egui::vec2(0.25, 0.25)), "zoomed in, the arrows move around the page");
    }
}
