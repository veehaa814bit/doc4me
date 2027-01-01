//! File tab (Backstage): Home/New, Open, Info, Save As, Print, Export, Close, Options, About.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use crate::theme::{APP_COLOR, Tokens, medium, regular, semibold};
use crate::{WordApp, icons};

const PAGES: [(&str, &str); 10] = [
    ("home", "Home"),
    ("new", "New"),
    ("open", "Open"),
    ("info", "Info"),
    ("save", "Save"),
    ("saveAs", "Save As"),
    ("print", "Print"),
    ("export", "Export"),
    ("close", "Close"),
    ("options", "Options"),
];

/// The pages' KeyTips after Alt, F: Word's letters.
pub(crate) const KEYTIPS: [(&str, &str); 10] = [
    ("home", "H"),
    ("new", "N"),
    ("open", "O"),
    ("info", "I"),
    ("save", "S"),
    ("saveAs", "A"),
    ("print", "P"),
    ("export", "E"),
    ("close", "C"),
    ("options", "T"),
];

pub fn show(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let mac = app.integrated_titlebar;
    crate::rtl::start_panel("backstage_nav")
        .exact_size(200.0)
        // Fixed width, as in Word: without this egui shows a resize handle that does nothing (#502).
        .resizable(false)
        .frame(egui::Frame::NONE.fill(APP_COLOR).inner_margin(egui::Margin { left: 0, right: 0, top: if mac { 0 } else { 12 }, bottom: 12 }))
        .show(
            ui,
            crate::rtl::inside(|ui| {
                let back = if mac {
                    // macOS (#222): the Backstage covers the title bar, so its top band is the title
                    // bar: the back button sits beside the traffic lights, centred with them and as far
                    // from them as the title bar's own controls, and the rest of the band drags the window.
                    let (band, drag) = ui.allocate_exact_size(vec2(200.0, crate::chrome::MAC_TITLE_BAR), Sense::click_and_drag());
                    if drag.drag_started() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    // The chevron's stroke starts at the content edge.
                    // Mirrored, the list is at the other side of the window from the lights.
                    let c = if crate::rtl::on() {
                        pos2(band.max.x - 26.0, band.center().y)
                    } else {
                        pos2(band.min.x + crate::chrome::MAC_CONTENT_LEFT + 3.0, band.center().y)
                    };
                    let resp =
                        ui.interact(Rect::from_center_size(c, vec2(22.0, band.height())), ui.scope_id().with("backstage_back"), Sense::click());
                    icons::paint(
                        ui.painter(),
                        Rect::from_center_size(c, vec2(18.0, 18.0)),
                        if crate::rtl::on() { "chevronRight" } else { "chevronLeft" },
                        egui::Color32::WHITE,
                        egui::Color32::WHITE,
                    );
                    resp
                } else {
                    let (r, resp) = ui.allocate_exact_size(vec2(200.0, 40.0), Sense::click());
                    icons::paint(
                        ui.painter(),
                        crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + 26.0, r.center().y), vec2(18.0, 18.0))),
                        if crate::rtl::on() { "chevronRight" } else { "chevronLeft" },
                        egui::Color32::WHITE,
                        egui::Color32::WHITE,
                    );
                    resp
                };
                crate::widgets::name_button(&back, tl!("Back"));
                // Escape in the built-in file browser closes only the browser.
                if back.clicked() || (!app.file_dialog_open() && !app.modal_open() && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                    app.ui.backstage = false;
                    app.canvas.want_focus = true;
                }
                ui.add_space(if mac { 12.0 } else { 6.0 });
                for (id, label) in PAGES {
                    let (r, resp) = ui.allocate_exact_size(vec2(200.0, 38.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tl!(label)));
                    let active = app.ui.backstage_page == id;
                    if active {
                        ui.painter().rect_filled(r, 0.0, egui::Color32::from_white_alpha(46));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 0.0, egui::Color32::from_white_alpha(26));
                    }
                    ui.painter().text(
                        crate::rtl::flip_pos(r, pos2(r.min.x + 22.0, r.center().y)),
                        crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                        tl!(label),
                        if active { semibold(14.0) } else { medium(14.0) },
                        egui::Color32::WHITE,
                    );
                    if app.ui.keytips == crate::keytips::Phase::Backstage
                        && let Some((_, letter)) = KEYTIPS.iter().find(|(page, _)| *page == id)
                    {
                        // Over the end of the page's name.
                        let at = crate::rtl::flip(r, Rect::from_center_size(pos2(r.max.x - 28.0, r.center().y), vec2(20.0, 17.0)));
                        app.keytip_rects.push((at, (*letter).into()));
                    }
                    if resp.clicked() {
                        go(app, id);
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(if crate::rtl::on() { egui::Align::Max } else { egui::Align::Min }), |ui| {
                    let label = "About";
                    let (r, resp) = ui.allocate_exact_size(vec2(200.0, 32.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tl!(label)));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 0.0, egui::Color32::from_white_alpha(26));
                    }
                    ui.painter().text(
                        crate::rtl::flip_pos(r, pos2(r.min.x + 22.0, r.center().y)),
                        crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                        tl!(label),
                        regular(13.0),
                        egui::Color32::WHITE,
                    );
                    if resp.clicked() {
                        app.dialog = crate::dialogs::Dialog::open("about", app);
                    }
                });
            }),
        );
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin::symmetric(40, 30))).show(
        ui,
        crate::rtl::inside(|ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match app.ui.backstage_page.as_str() {
                "home" => home_page(app, ui),
                "new" => new_page(app, ui),
                "open" => open_page(app, ui),
                "saveAs" => save_as_page(app, ui),
                "info" => info_page(app, ui),
                "recover" => recovery_page(app, ui),
                "print" | "export" => export_page(app, ui),
                "options" => crate::options::page(app, ui),
                _ => home_page(app, ui),
            });
        }),
    );
}

/// What the File page's list does with `id`: turns to the page, or saves or closes the document.
pub(crate) fn go(app: &mut WordApp, id: &str) {
    app.page_error.clear();
    match id {
        // A document without a file goes to the Save As page (as in Word) instead of `file.save`,
        // which would also open the native Save As dialog. In the browser a save is a download, so
        // it saves right away.
        "save" if app.session.path.is_none() && app.services.download.is_none() => app.ui.backstage_page = "saveAs".into(),
        "save" => {
            let r = app.run("file.save", json!({}));
            if r.is_ok_and(|v| v.get("saved").and_then(serde_json::Value::as_bool) == Some(true) || v.get("downloaded").is_some()) {
                app.ui.backstage = false;
                app.canvas.want_focus = true;
            } else {
                app.ui.backstage_page = "saveAs".into();
            }
        }
        // Not a page: `file.close` asks Save / Don't Save / Cancel first when there are unsaved
        // changes, and Cancel leaves the Backstage where it was.
        "close" => {
            let _ = app.run("file.close", json!({}));
        }
        _ => app.ui.backstage_page = id.into(),
    }
}

fn heading(ui: &mut Ui, s: &str) {
    ui.label(egui::RichText::new(tl!(s)).font(semibold(26.0)));
    ui.add_space(16.0);
}

/// A template's page in a gallery, named for screen readers, framed under the pointer and the keyboard.
fn template_page(ui: &mut Ui, label: &str) -> (Rect, egui::Response) {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(150.0, 194.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let on = resp.hovered() || resp.has_focus();
    let frame = Stroke::new(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border_strong });
    ui.painter().rect(r, 2.0, egui::Color32::WHITE, frame, egui::StrokeKind::Inside);
    (r, resp)
}

/// The first page of a new document from `template`, on the region's paper; a blank one with the defaults the
/// user has set, also in another window. Drawn once for each of these.
pub(crate) fn template_picture(ctx: &egui::Context, app: &WordApp, template: &str) -> Option<egui::TextureHandle> {
    let ppp = ctx.pixels_per_point();
    let region = app.session.region();
    let revision = format!("{ppp}:{region:?}:{}", if template == "blank" { defaults_stamp(ctx, app) } else { 0 });
    let slot = egui::Id::unique(("template_picture", template));
    if let Some((of, picture)) = ctx.data(|d| d.get_temp::<(String, egui::TextureHandle)>(slot))
        && of == revision
    {
        return Some(picture);
    }
    let mut s = doc4me_engine::Session::new(doc4me_doc::Document::new());
    s.system_region = region;
    s.normal_store = app.session.normal_store.clone();
    let _ = s.run("file.new", &json!({"template": template}));
    let layout = s.export_layout();
    let page = layout.pages.first()?;
    let scale = (150.0 / page.w.max(1.0)).min(194.0 / page.h.max(1.0)) * ppp;
    let img = doc4me_render::render_page(&s.doc, page, scale, &crate::canvas::screen_render_options());
    let px = img.to_straight();
    let size = [img.width as usize, img.height as usize];
    let picture = ctx.load_texture(format!("tpl:{template}"), egui::ColorImage::from_rgba_unmultiplied(size, &px), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(slot, (revision, picture.clone())));
    Some(picture)
}

/// Changes with the defaults new documents start from. The stored template is read at most once a second while
/// the page is shown: another window may have saved one.
fn defaults_stamp(ctx: &egui::Context, app: &WordApp) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let Some(store) = &app.session.normal_store else { return 0 };
    let slot = egui::Id::unique("normal_template_stamp");
    let now = ctx.input(|i| i.time);
    ctx.request_repaint_after(std::time::Duration::from_secs(1));
    if let Some((at, stamp)) = ctx.data(|d| d.get_temp::<(f64, u64)>(slot))
        && (at..at + 1.0).contains(&now)
    {
        return stamp;
    }
    let stamp = store.load().ok().flatten().map_or(0, |bytes| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut h);
        h.finish()
    });
    ctx.data_mut(|d| d.insert_temp(slot, (now, stamp)));
    stamp
}

fn template_tile(ui: &mut Ui, app: &mut WordApp, label: &str, template: &str) {
    crate::rtl::vertical(ui, |ui| {
        // The label sits right under the thumbnail whatever row gap the gallery uses.
        ui.spacing_mut().item_spacing.y = 0.0;
        let (r, resp) = template_page(ui, tl!(label));
        if let Some(h) = template_picture(ui.ctx(), app, template) {
            // The page in its own shape (A4 and landscape too), as large as the tile has room for.
            let (room, size) = (r.shrink(1.0), h.size_vec2());
            let scale = (room.width() / size.x.max(1.0)).min(room.height() / size.y.max(1.0));
            let at = Rect::from_center_size(room.center(), size * scale);
            ui.painter().image(h.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        ui.label(egui::RichText::new(tl!(label)).font(regular(12.5)));
        if resp.clicked() {
            let _ = app.run("file.new", json!({"template": template, "replaceBlank": true}));
            app.ui.backstage = false;
            app.canvas.want_focus = true;
        }
    });
}

/// The built-in templates in gallery order: display label and the `file.new` template id.
const TEMPLATES: [(&str, &str); 7] = [
    ("Blank document", "blank"),
    ("Studio handbook (sample)", "sample"),
    ("Letter", "letter"),
    ("Résumé", "resume"),
    ("Report", "report"),
    ("Official memo", "memo"),
    ("External letter", "external-letter"),
];

/// How many templates Home shows before "More templates" (the rest are on New).
const HOME_TEMPLATES: usize = 4;

/// The templates whose English or translated label, or id, contains `query` (case-insensitive;
/// the id lets "resume" find "Résumé"); all of them for an empty query.
fn matching_templates(query: &str) -> Vec<(&'static str, &'static str)> {
    let q = query.trim().to_lowercase();
    TEMPLATES
        .into_iter()
        .filter(|(label, id)| q.is_empty() || id.contains(&q) || label.to_lowercase().contains(&q) || tl!(label).to_lowercase().contains(&q))
        .collect()
}

/// Home: a greeting, Blank plus a short row of templates with a link to New, then Recent.
fn home_page(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // The computer's local hour, not UTC's.
    let local = doc4me_engine::cmd::iso_from_unix_secs(doc4me_engine::cmd::now_local());
    let hour = local.get(11..13).and_then(|h| h.parse::<u32>().ok()).unwrap_or(9);
    heading(
        ui,
        if hour < 12 {
            "Good morning"
        } else if hour < 18 {
            "Good afternoon"
        } else {
            "Good evening"
        },
    );
    page_refusal(app, ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(18.0, 0.0);
        for (label, template) in TEMPLATES.into_iter().take(HOME_TEMPLATES) {
            template_tile(ui, app, label, template);
        }
    });
    ui.add_space(8.0);
    let more = ui.add(
        egui::Label::new(egui::RichText::new(crate::rtl::arrows(tl!("More templates →"))).font(medium(13.5)).color(t.accent)).sense(Sense::click()),
    );
    if more.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.ui.backstage_page = "new".into();
    }
    ui.add_space(24.0);
    open_list(app, ui);
}

/// New: the whole template gallery with a search box; no Recent list (that is on Home and Open).
fn new_page(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    heading(ui, "New");
    page_refusal(app, ui);
    let id = egui::Id::unique("backstage_template_search");
    let mut query = ui.ctx().data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    let search = ui.add(crate::widgets::text_line(&mut query).hint_text(tl!("Search for templates")).desired_width(360.0));
    if search.changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, query.clone()));
    }
    ui.add_space(18.0);
    let found = matching_templates(&query);
    if found.is_empty() {
        ui.label(egui::RichText::new(tl!("No built-in templates match your search.")).color(t.text_dim));
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(18.0, 18.0);
            for (label, template) in found {
                template_tile(ui, app, label, template);
            }
        });
    }
    personal_templates(app, ui, &query);
}

/// File › New lists personal `.dotx`/`.dotm` files from the folder in File Locations.
const PERSONAL_TEMPLATES: &str = "backstage_personal_templates";

/// Read the folder of the person's templates again the next time File › New shows them.
pub(crate) fn forget_personal_templates(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<(String, Result<doc4me_engine::cmd::user_templates::Listing, String>)>(egui::Id::unique(PERSONAL_TEMPLATES)));
}

fn personal_templates(app: &mut WordApp, ui: &mut Ui, query: &str) {
    use doc4me_engine::cmd::user_templates::{Listing, PersonalTemplate};
    let Some(dir) = app.user_templates_dir() else { return };
    // The folder is read when New is shown and on Refresh, not on every frame.
    if just_shown(ui.ctx(), "backstage_new_page") {
        forget_personal_templates(ui.ctx());
    }
    let cache_id = egui::Id::unique(PERSONAL_TEMPLATES);
    let cached = ui.ctx().data(|d| d.get_temp::<(String, Result<Listing, String>)>(cache_id));
    let mut result = match cached {
        Some((cached_dir, listing)) if cached_dir == dir => listing,
        _ => {
            let listing = personal_listing(&dir);
            ui.ctx().data_mut(|d| d.insert_temp(cache_id, (dir.clone(), listing.clone())));
            listing
        }
    };
    ui.add_space(22.0);
    ui.separator();
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Personal templates")).font(semibold(18.0)));
        if ui.button(tl!("Refresh")).clicked() {
            result = personal_listing(&dir);
            ui.ctx().data_mut(|d| d.insert_temp(cache_id, (dir.clone(), result.clone())));
        }
    });
    let listing = match result {
        Ok(listing) => listing,
        Err(error) => {
            ui.label(egui::RichText::new(crate::i18n::refusal(&error)).color(Tokens::get(ui.ctx()).text_dim));
            return;
        }
    };
    if listing.templates.is_empty() {
        ui.label(egui::RichText::new(tl!("Templates you save in your templates folder show up here.")).color(Tokens::get(ui.ctx()).text_dim));
        return;
    }
    let truncated = listing.truncated;
    let query = query.trim().to_lowercase();
    let templates: Vec<PersonalTemplate> = listing
        .templates
        .into_iter()
        .filter(|t| {
            query.is_empty()
                || t.label.to_lowercase().contains(&query)
                || t.title.as_deref().is_some_and(|x| x.to_lowercase().contains(&query))
                || t.category.to_lowercase().contains(&query)
        })
        .collect();
    if templates.is_empty() {
        ui.label(egui::RichText::new(tl!("No personal templates found.")).color(Tokens::get(ui.ctx()).text_dim));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(18.0, 18.0);
        for template in templates {
            personal_tile(app, ui, &template);
        }
    });
    if truncated {
        ui.label(
            egui::RichText::new(tl!("Some templates were omitted. Narrow the folder or remove old templates.")).color(Tokens::get(ui.ctx()).text_dim),
        );
    }
}

/// The templates in `dir`; none where it isn't there yet, as before the first one is saved to it.
fn personal_listing(dir: &str) -> Result<doc4me_engine::cmd::user_templates::Listing, String> {
    if !std::path::Path::new(dir).is_dir() {
        return Ok(Default::default());
    }
    doc4me_engine::cmd::user_templates::list_templates(dir).map_err(|e| e.to_string())
}

/// One of the person's own templates: a page with a document on it (the file isn't opened to draw
/// it), its name and the subfolder it is in.
fn personal_tile(app: &mut WordApp, ui: &mut Ui, template: &doc4me_engine::cmd::user_templates::PersonalTemplate) {
    let t = Tokens::get(ui.ctx());
    let caption = if template.category.is_empty() { template.label.clone() } else { format!("{} · {}", template.category, template.label) };
    crate::rtl::vertical(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (r, resp) = template_page(ui, &caption);
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(48.0, 48.0)), "file", t.icon, t.accent);
        let name = egui::RichText::new(&template.label).font(regular(12.5));
        ui.scope(|ui| {
            ui.set_max_width(r.width());
            ui.add(egui::Label::new(name).truncate());
            if !template.category.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&template.category).font(regular(11.0)).color(t.text_dim)).truncate());
            }
        });
        if resp.clicked() {
            leave_with(app, "file.newFromTemplate", json!({"path": template.path}));
        }
        if let Some(title) = template.title.as_deref() {
            resp.on_hover_text(title);
        }
    });
}

/// Whether the page of File called `id` wasn't drawn in the frame before: it has just been opened.
/// Called once in every frame that draws the page.
pub(crate) fn just_shown(ctx: &egui::Context, id: &'static str) -> bool {
    let (now, id) = (ctx.cumulative_frame_nr(), egui::Id::unique(id));
    ctx.data_mut(|d| {
        let last = d.get_temp::<u64>(id);
        d.insert_temp(id, now);
        last.is_none_or(|last| last.saturating_add(1) < now)
    })
}

fn open_list(app: &mut WordApp, ui: &mut Ui) {
    // The browser gives a picked file's contents and name, not where it is: there is nothing to open again.
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width().min(700.0);
    ui.allocate_ui_with_layout(vec2(width, 24.0), crate::rtl::along(ui, egui::Align::Center), |ui| {
        ui.label(egui::RichText::new(tl!("Recent")).font(semibold(16.0)));
        if !app.ui.recent.is_empty() && app.ui.recent_shown() > 0 {
            ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
                if ui.button(tl!("Clear all")).on_hover_text(tl!("Take every document off this list. The files stay where they are.")).clicked() {
                    let _ = app.run("ui.recentClear", json!({}));
                }
            });
        }
    });
    ui.add_space(6.0);
    if !app.ui.remember_recent {
        ui.label(
            egui::RichText::new(tl!("Doc4Me doesn't remember the documents you open. Turn it on in File › Options › Advanced.")).color(t.text_dim),
        );
        return;
    }
    if app.ui.recent.is_empty() {
        ui.label(egui::RichText::new(tl!("Documents you open will show up here.")).color(t.text_dim));
    }
    let shown = app.ui.recent.iter().take(app.ui.recent_shown()).cloned().collect::<Vec<_>>();
    app.recent_files.update(ui.ctx(), &shown);
    for p in shown {
        let missing = app.recent_files.is_missing(&p);
        let name = std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.clone());
        let (r, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
        let changed = app.recent_files.changed(&p);
        // Right of the name's row, clear of the remove button; a screen reader says it after the name.
        let note = if missing { Some(tl!("File not found")) } else { changed };
        let said = match (missing, changed) {
            (true, _) => format!("{name}, {}", tl!("File not found")),
            (false, Some(when)) => format!("{name}, {}", crate::i18n::fmt(tl!("Modified {date}"), &[("date", when)])),
            (false, None) => name.clone(),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
        let x_rect = crate::rtl::flip(r, Rect::from_center_size(pos2(r.max.x - 20.0, r.center().y), vec2(26.0, 26.0)));
        let hovered = ui.rect_contains_pointer(r);
        let x_resp = hovered.then(|| {
            let x = ui.interact(x_rect, resp.id.with("remove"), Sense::click());
            x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Remove from list")));
            x.on_hover_text(tl!("Remove from list"))
        });
        if resp.hovered() {
            ui.painter().rect_filled(r, 4.0, t.hover);
        }
        icons::paint(
            ui.painter(),
            crate::rtl::flip(r, Rect::from_center_size(pos2(r.min.x + 18.0, r.center().y), vec2(22.0, 22.0))),
            "printLayout",
            t.icon,
            t.accent,
        );
        // How far from the row's reading start its first line may go.
        let mut room = r.width() - 40.0;
        if let Some(note) = note {
            let at = crate::rtl::flip_pos(r, pos2(r.min.x + room, r.min.y + 13.0));
            room -= ui.painter().text(at, crate::rtl::anchor(Align2::RIGHT_CENTER), note, regular(11.0), t.text_dim).width() + 12.0;
        }
        // One line each, cut at the end where the row is too narrow for it.
        let line = |text: &str, font: egui::FontId, ink: egui::Color32, y: f32, end: f32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width((end - 40.0).max(0.0));
            let galley = ui.painter().layout_job(job);
            let at = Rect::from_min_size(pos2(r.min.x + 40.0, r.min.y + y - galley.size().y / 2.0), galley.size());
            ui.painter().galley(crate::rtl::flip(r, at).min, galley, ink);
        };
        line(&name, medium(13.0), if missing { t.text_dim } else { t.text }, 13.0, room);
        line(&p, regular(11.0), t.text_dim, 29.0, r.width() - 40.0);
        let mut remove = false;
        if let Some(x) = &x_resp {
            if x.hovered() {
                ui.painter().rect_filled(x_rect, 4.0, t.pressed);
            }
            icons::paint(ui.painter(), x_rect.shrink(6.0), "close", t.icon, t.accent);
            remove = x.clicked();
        }
        resp.context_menu(crate::rtl::inside(|ui| {
            if crate::widgets::menu_choice(ui, tl!("Open")).clicked() {
                leave_with(app, "file.open", json!({"path": p}));
                ui.close();
            }
            if crate::widgets::menu_choice(ui, tl!("Copy path")).clicked() {
                let _ = app.run("ui.recentCopyPath", json!({"path": p}));
                ui.close();
            }
            if crate::widgets::menu_choice(ui, tl!("Remove from list")).clicked() {
                let _ = app.run("ui.recentRemove", json!({"path": p}));
                ui.close();
            }
            ui.separator();
            if crate::widgets::menu_choice(ui, tl!("Clear all")).clicked() {
                let _ = app.run("ui.recentClear", json!({}));
                ui.close();
            }
        }));
        // Delete on the row that has the keyboard takes it off the list, as the button does.
        remove |= resp.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete));
        if remove {
            let _ = app.run("ui.recentRemove", json!({"path": p}));
        } else if resp.clicked() {
            leave_with(app, "file.open", json!({"path": p}));
        }
    }
}

fn open_page(app: &mut WordApp, ui: &mut Ui) {
    heading(ui, "Open");
    page_refusal(app, ui);
    if ui.button(egui::RichText::new(tl!("Browse…")).font(medium(14.0))).clicked() {
        let _ = app.run("ui.openFileDialog", json!({}));
    }
    // Linux and the BSDs (#576): the system dialog needs a file chooser portal or zenity; when it
    // doesn't show up, Doc4Me's own browser is always one click away.
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    if ui
        .button(egui::RichText::new(tl!("Browse in Doc4Me…")).font(medium(14.0)))
        .on_hover_text(tl!("Open a file with Doc4Me's own browser when the system file dialog doesn't appear."))
        .clicked()
    {
        let _ = app.run("ui.fileBrowser", json!({}));
    }
    // That opens the file, whatever else waits for one; this is for the picker of Insert › Object.
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    if app.object_pick_pending() && ui.button(egui::RichText::new(tl!("Continue Insert Object…")).font(medium(14.0))).clicked() {
        let _ = app.run("ui.fileBrowser", json!({"purpose": "object"}));
    }
    if app.services.cloud_drive.is_some() {
        ui.add_space(14.0);
        ui.separator();
        #[cfg(target_arch = "wasm32")]
        ui.label(egui::RichText::new(tl!("Open from Google Drive")).font(medium(15.0)));
        #[cfg(not(target_arch = "wasm32"))]
        ui.label(egui::RichText::new(tl!("Open from Google Drive or OneDrive")).font(medium(15.0)));
        ui.add_space(6.0);
        let can_request = app.cloud_drive.pending.is_none();
        ui.horizontal(|ui| {
            let field_width = (ui.available_width() - 100.0).max(160.0);
            #[cfg(target_arch = "wasm32")]
            ui.add_sized([field_width, 30.0], egui::TextEdit::singleline(&mut app.cloud_drive.link).hint_text(tl!("Paste a Google Drive link")));
            #[cfg(not(target_arch = "wasm32"))]
            ui.add_sized(
                [field_width, 30.0],
                egui::TextEdit::singleline(&mut app.cloud_drive.link).hint_text(tl!("Paste a Google Drive or OneDrive link")),
            );
            if ui.add_enabled(can_request, egui::Button::new(tl!("Open link"))).clicked() {
                let link = app.cloud_drive.link.trim().to_string();
                if !link.is_empty() {
                    app.request_cloud_drive(crate::cloud_drive::CloudDriveAction::OpenLink(link));
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(can_request, egui::Button::new(tl!("Browse Google Drive…"))).clicked() {
                app.request_cloud_drive(crate::cloud_drive::CloudDriveAction::List(crate::cloud_drive::CloudProvider::GoogleDrive));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui.add_enabled(can_request, egui::Button::new(tl!("Browse OneDrive…"))).clicked() {
                app.request_cloud_drive(crate::cloud_drive::CloudDriveAction::List(crate::cloud_drive::CloudProvider::OneDrive));
            }
        });
        if app.cloud_drive.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tl!("Connecting to cloud storage…"));
            });
        }
        if let Some(error) = &app.cloud_drive.error {
            ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(error));
        }
        if !app.cloud_drive.files.is_empty() {
            ui.add_space(6.0);
            ui.label(tl!("Choose a document to open"));
            for file in app.cloud_drive.files.clone() {
                if ui.add_enabled(can_request, egui::Button::new(file.name.clone())).clicked() {
                    app.request_cloud_drive(crate::cloud_drive::CloudDriveAction::Download(file));
                }
            }
        } else if app.cloud_drive.provider.is_some() && app.cloud_drive.pending.is_none() && app.cloud_drive.error.is_none() {
            ui.label(tl!("No supported documents were found in the cloud folder."));
        }
    }
    ui.add_space(18.0);
    open_list(app, ui);
}

/// Save As: Browse… asks where to save. It has no recent-documents list: clicking one of those
/// opens it, which is not what Save As is for.
fn save_as_page(app: &mut WordApp, ui: &mut Ui) {
    heading(ui, "Save As");
    page_refusal(app, ui);
    if ui.button(egui::RichText::new(tl!("Browse…")).font(medium(14.0))).clicked() {
        app.save_as_dialog();
    }
    // Linux and the BSDs: as on the Open page, for a system dialog that doesn't show up.
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    if ui
        .button(egui::RichText::new(tl!("Browse in Doc4Me…")).font(medium(14.0)))
        .on_hover_text(tl!("Choose where to save with Doc4Me's own browser when the system file dialog doesn't appear."))
        .clicked()
    {
        let _ = app.run("ui.fileBrowser", json!({"purpose": "save"}));
    }
    if ui.button(tl!("Save as Word Template…")).clicked() {
        let _ = app.run("ui.saveAsTemplate", json!({}));
    }
}

fn info_page(app: &mut WordApp, ui: &mut Ui) {
    heading(ui, "Info");
    if ui.button(tl!("Rename…")).clicked() {
        let _ = app.run("file.rename", json!({}));
    }
    let info = app.session.run("file.info", &json!({})).unwrap_or_default();
    crate::rtl::columns(ui, 2, |cols| {
        let ui = &mut cols[0];
        ui.label(egui::RichText::new(tl!("Properties")).font(semibold(15.0)));
        // The fields edit a copy of the document's properties that is read afresh every frame,
        // so each change goes into the document as it is typed (#260): waiting for the field to
        // lose focus dropped the keystrokes, and leaving File with Escape never loses it at all.
        // The keystrokes of one visit to a field are a single undo step.
        let mut props = app.session.doc.core.clone();
        let mut edited = None;
        let mut focused = None;
        crate::rtl::Grid::new("props").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            for (l, v) in [
                ("Title", &mut props.title),
                ("Subject", &mut props.subject),
                ("Author", &mut props.creator),
                ("Keywords", &mut props.keywords),
                ("Category", &mut props.category),
            ] {
                let label = ui.label(tl!(l));
                let r = ui.add(crate::widgets::text_line(v).id_salt(("info-prop", l))).labelled_by(label.id);
                if r.changed() {
                    edited = Some(l);
                }
                if r.has_focus() {
                    focused = Some(l);
                }
                ui.end_row();
            }
        });
        if let Some(field) = edited {
            if app.info_editing == Some((field, app.session.rev())) {
                app.session.join_next_undo();
            }
            let ok = app.run("file.properties", json!({"title": props.title, "subject": props.subject, "author": props.creator, "keywords": props.keywords, "category": props.category})).is_ok();
            app.info_editing = ok.then(|| (field, app.session.rev()));
        }
        if focused != app.info_editing.map(|(f, _)| f) {
            app.info_editing = None;
        }
        if ui.button(tl!("Advanced Properties…")).clicked() {
            let _ = app.run("ui.dialog", json!({"name": "customProperties"}));
        }
        // Protect Document › Encrypt with Password (#55).
        ui.add_space(18.0);
        ui.label(egui::RichText::new(tl!("Protect Document")).font(semibold(15.0)));
        let encrypted = info.get("encrypted").and_then(|v| v.as_bool()).unwrap_or(false);
        ui.label(if encrypted {
            tl!("A password is required to open this document.")
        } else {
            tl!("Anyone can open this document. Encrypt it with a password to keep it private.")
        });
        ui.horizontal(|ui| {
            let label = if encrypted { tl!("Change Password…") } else { tl!("Encrypt with Password…") };
            if ui.button(egui::RichText::new(label).font(medium(13.5))).clicked() {
                let _ = app.run("file.encrypt", json!({}));
            }
            if encrypted && ui.button(egui::RichText::new(tl!("Remove Password")).font(medium(13.5))).clicked() {
                let _ = app.run("file.encrypt", json!({"password": null}));
            }
        });
        versions(app, ui);
        ui.add_space(18.0);
        ui.label(egui::RichText::new(tl!("Recover Unsaved Documents")).font(semibold(15.0)));
        ui.label(tl!("Restore an unsaved copy after Doc4Me closes unexpectedly."));
        if ui.button(tl!("Open recovery copies…")).clicked() {
            let _ = app.run("file.recover", json!({}));
        }
        let ui = &mut cols[1];
        ui.label(egui::RichText::new(tl!("Statistics")).font(semibold(15.0)));
        for (l, k) in [("Pages", "pages"), ("Words", "words"), ("Paragraphs", "paragraphs"), ("Sections", "sections"), ("Comments", "comments")] {
            ui.label(format!("{}: {}", tl!(l), info.get(k).map(|v| v.to_string()).unwrap_or_default()));
        }
        let path = info.get("path").and_then(|v| v.as_str()).unwrap_or(tl!("Not saved yet"));
        ui.label(crate::i18n::fmt(tl!("Location: {path}"), &[("path", path)]));
    });
}

fn recovery_page(app: &mut WordApp, ui: &mut Ui) {
    heading(ui, "Recover documents");
    ui.label(tl!("Restore opens an unsaved copy. Your original file stays unchanged."));
    ui.add_space(20.0);
    if app.session.password.is_some() {
        ui.label(tl!("Recovery is disabled while this document has a password."));
    }
    if let Some(error) = app.session.recovery_error() {
        ui.label(error);
    }
    if !app.session.recovery_ready() {
        ui.label(tl!("Local recovery is unavailable or still loading."));
    }
    let documents = app.session.recovery_documents();
    if documents.is_empty() && app.session.recovery_ready() {
        ui.label(tl!("No recovery copies."));
    }
    let busy = app.session.recovery_busy();
    crate::rtl::Grid::new("recovery_documents").min_col_width(180.0).spacing(vec2(24.0, 16.0)).show(ui, |ui| {
        if !documents.is_empty() {
            ui.strong(tl!("Document"));
            ui.strong(tl!("Recovery copy"));
            ui.end_row();
        }
        for doc in documents {
            ui.label(&doc.name);
            ui.label(&doc.saved_at);
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tl!("Restore")).clicked() {
                        let _ = app.run("file.recover", json!({"restore": doc.id}));
                    }
                    if ui.button(tl!("Discard…")).clicked() {
                        app.dialog = Some(crate::dialogs::Dialog::DiscardRecovery { id: doc.id, name: doc.name });
                    }
                });
            });
            ui.end_row();
        }
    });
    ui.add_space(20.0);
    ui.horizontal(|ui| {
        if ui.button(tl!("Continue without restoring")).clicked() {
            let _ = app.run("ui.backstage", json!({"value": false}));
            app.canvas.want_focus = true;
        }
        if ui.add_enabled(!busy && app.session.recovery_ready(), egui::Button::new(tl!("Refresh"))).clicked() {
            let _ = app.run("file.recover", json!({"refresh": true}));
        }
        if ui.add_enabled(!busy && app.session.recovery_ready(), egui::Button::new(tl!("Reclaim backups…"))).clicked() {
            let _ = app.run("ui.recoveryReclaim", json!({}));
        }
    });
}

/// Version History (Word's Save Version, File › Versions): the document as it is now, saved
/// under a comment, and each saved version to go back to. They live as long as the document is
/// open: a .docx file has no versions.
fn versions(app: &mut WordApp, ui: &mut Ui) {
    ui.add_space(18.0);
    ui.label(egui::RichText::new(tl!("Version History")).font(semibold(15.0)));
    ui.label(egui::RichText::new(tl!("Versions are kept while the document is open (a .docx file has no versions).")).small().weak());
    let note_id = ui.scope_id().with("version-note");
    let mut note: String = ui.data(|d| d.get_temp(note_id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Comments on version"));
        let field = ui.add(crate::widgets::text_line(&mut note).desired_width(220.0)).labelled_by(label.id);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button(egui::RichText::new(tl!("Save Version")).font(medium(13.5))).clicked() || enter {
            // As in Word, the comment may be left empty.
            if app.run("file.versions", json!({"save": note.trim()})).is_ok() {
                note.clear();
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(note_id, note));
    let list = app.session.run("file.versions", &json!({})).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    // Newest first, as Word lists them.
    for v in list.iter().rev() {
        let (Some(index), Some(label)) = (v.get("index").and_then(|i| i.as_u64()), v.get("label").and_then(|l| l.as_str())) else { continue };
        // `2026-10-26T14:05:11Z` reads as 2026-10-26 14:05.
        let date = v.get("date").and_then(|d| d.as_str()).unwrap_or("").replace('T', " ");
        let date = date.get(..16).unwrap_or(&date).to_string();
        ui.horizontal(|ui| {
            ui.label(format!("{date}  {label}"));
            if ui.button(tl!("Restore")).clicked() {
                let _ = app.run("file.versions", json!({"restore": index}));
            }
        });
    }
}

fn export_page(app: &mut WordApp, ui: &mut Ui) {
    if app.ui.backstage_page == "print" {
        crate::print_page::show(app, ui);
        return;
    }
    heading(ui, "Export");
    ui.label(tl!("Save a copy in another format. Printing goes through a PDF you can print from any viewer."));
    export_refusal(app, ui);
    ui.add_space(12.0);
    crate::print_page::export_formats(app, ui);
}

/// Open or start a document from a File page and go to it. One that can't be opened leaves the page
/// there, with the reason on it.
fn leave_with(app: &mut WordApp, id: &str, params: serde_json::Value) {
    if app.run(id, params).is_ok() {
        app.ui.backstage = false;
        app.canvas.want_focus = true;
    }
}

/// Why nothing was opened or saved from this page, said to a screen reader too.
fn page_refusal(app: &WordApp, ui: &mut Ui) {
    if app.page_error.is_empty() {
        return;
    }
    let said = ui.colored_label(Tokens::get(ui.ctx()).red, crate::i18n::refusal(app.page_error.as_str()));
    ui.ctx().accesskit_node_builder(said.id, |node| node.set_live(egui::accesskit::Live::Assertive));
    ui.add_space(12.0);
}

/// Why the last export wrote nothing: the File page covers the status bar.
pub(crate) fn export_refusal(app: &WordApp, ui: &mut Ui) {
    if !app.export_error.is_empty() {
        ui.add_space(8.0);
        ui.colored_label(Tokens::get(ui.ctx()).red, crate::i18n::refusal(app.export_error.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use super::matching_templates;
    use crate::{Services, WordApp};

    #[test]
    fn template_search_matches_labels_case_insensitively() {
        let ids = |q: &str| matching_templates(q).into_iter().map(|(_, id)| id).collect::<Vec<_>>();
        assert_eq!(ids(""), ["blank", "sample", "letter", "resume", "report", "memo", "external-letter"]);
        assert_eq!(ids("  LETTER "), ["letter", "external-letter"]);
        assert_eq!(ids("re"), ["resume", "report"]);
        assert_eq!(ids("résumé"), ["resume"]);
        assert!(ids("account").is_empty());
        assert!(ids("no such template").is_empty());
    }

    /// Home and New are different pages (#141): Home has the short template row, the link to New
    /// and Recent; New has every template and no Recent list.
    #[test]
    fn home_and_new_show_different_sections() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("ui.backstage", json!({"value": true, "page": "home"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert!(h.query_by_label("Recent").is_some(), "Home lists recent documents");
        assert!(h.query_all_by_label("Letter").next().is_some(), "Home shows the first templates");
        assert!(h.query_all_by_label("Report").next().is_none(), "Home shows only a short row of templates");
        h.get_by_label("More templates →").click();
        h.run_steps(4);
        assert_eq!(h.state().ui.backstage_page, "new", "the link opens New");
        assert!(h.query_all_by_label("Report").next().is_some(), "New shows every template");
        assert!(h.query_by_label("Recent").is_none(), "New has no Recent list");
    }

    /// dlg-044 (Save Version): File › Info saves the document as a version under a comment and
    /// restores it later.
    #[test]
    fn info_saves_and_restores_versions() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("First draft")), Services::default());
        a.run("ui.backstage", json!({"value": true, "page": "info"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Comments on version").focus();
        h.run_steps(1);
        h.get_by_label("Comments on version").type_text("Sent to the board");
        h.run_steps(2);
        h.get_by_label("Save Version").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("Sent to the board").is_some(), "listed");
        h.state_mut().run("text.insert", json!({"text": "Edited. "})).unwrap();
        assert!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).starts_with("Edited."));
        h.run_steps(2);
        h.get_by_label("Restore").click();
        h.run_steps(3);
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "First draft", "the version came back");
        assert!(h.state().session.can_undo(), "Restore can be undone");
    }

    /// #260: File › Info's Title and Author fields dropped every keystroke (they edited a copy
    /// re-read each frame and only wrote it back when the field lost focus), so a save had no
    /// title or author. Typing now lands in the document as it happens, one undo step per field,
    /// and the browser's Save downloads it with the save stamps advanced (#262).
    #[test]
    fn info_fields_keep_typed_properties_through_a_web_save() {
        use egui::accesskit::Role;
        let got: std::rc::Rc<std::cell::RefCell<Vec<(String, Vec<u8>)>>> = Default::default();
        let sink = got.clone();
        let services = Services {
            download: Some(Box::new(move |n: &str, b: &[u8]| {
                sink.borrow_mut().push((n.to_string(), b.to_vec()));
                Ok(())
            })),
            ..Default::default()
        };
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("XYZ")), services);
        a.session.author = "GAMMA".into();
        a.run("ui.backstage", json!({"value": true, "page": "info"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        for (field, text) in [("Title", "ALPHA"), ("Author", "BETA")] {
            h.get_by_role_and_label(Role::TextInput, field).click();
            h.run_steps(2);
            for c in text.chars() {
                h.get_by_role_and_label(Role::TextInput, field).type_text(&c.to_string());
                h.run_steps(2);
            }
            assert_eq!(h.get_by_role_and_label(Role::TextInput, field).value().as_deref(), Some(text), "{field} shows what was typed");
        }
        let core = h.state().session.doc.core.clone();
        assert_eq!((core.title.as_str(), core.creator.as_str()), ("ALPHA", "BETA"));
        assert!(h.state().session.dirty, "the property edits are unsaved changes");

        // Save (web: a download) writes them into docProps/core.xml, with fresh save stamps.
        let a = h.state_mut();
        let created = a.session.doc.core.created.clone();
        a.run("file.save", json!({})).unwrap();
        a.run("file.save", json!({})).unwrap();
        let (name, bytes) = got.borrow_mut().pop().unwrap();
        let back = doc4me_engine::io::open_bytes(&name, &bytes).unwrap();
        assert_eq!((back.core.title.as_str(), back.core.creator.as_str()), ("ALPHA", "BETA"));
        assert_eq!(back.core.last_modified_by, "GAMMA");
        assert_eq!(back.core.revision, core.revision + 2, "each save advances the revision");
        assert!(created.is_empty() && !back.core.created.is_empty(), "the first save sets the creation time");
        assert!(!back.core.modified.is_empty());
        assert!(!a.session.dirty);

        // Each field's typing is one undo step.
        a.session.run("edit.undo", &json!({})).unwrap();
        assert_eq!((a.session.doc.core.title.as_str(), a.session.doc.core.creator.as_str()), ("ALPHA", ""));
        a.session.run("edit.undo", &json!({})).unwrap();
        assert_eq!(a.session.doc.core.title, "");
    }

    #[test]
    fn save_as_page_shows_browse_and_no_open_list() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("ui.backstage", json!({"value": true, "page": "saveAs"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert!(h.query_by_label("Browse…").is_some(), "Save As has Browse button");
        assert!(h.query_by_label("Recent").is_none(), "Save As has no list that opens documents");
    }

    #[test]
    fn backstage_save_navigates_to_save_as_when_unnamed() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("ui.backstage", json!({"value": true, "page": "home"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Save").click();
        h.run_steps(4);
        assert_eq!(h.state().ui.backstage_page, "saveAs", "unnamed Save opens Save As page");
        assert!(h.state().ui.backstage, "backstage remains open");
    }

    /// Save on a document without a file shows the Save As page only: no native dialog as well.
    #[test]
    fn backstage_save_when_unnamed_opens_no_file_dialog() {
        let shown = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = shown.clone();
        let services = Services {
            file_dialog: Some(Box::new(move |_| {
                count.set(count.get() + 1);
                std::sync::mpsc::channel::<crate::FileDialogAnswer>().1
            })),
            ..Default::default()
        };
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services);
        a.run("ui.backstage", json!({"value": true, "page": "home"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Save").click();
        h.run_steps(4);
        assert_eq!(h.state().ui.backstage_page, "saveAs");
        assert_eq!(shown.get(), 0, "no native Save As dialog");
        assert!(!h.state().file_dialog_open());
    }

    #[test]
    fn backstage_save_closes_when_saved() {
        let got: std::rc::Rc<std::cell::RefCell<Vec<(String, Vec<u8>)>>> = Default::default();
        let sink = got.clone();
        let services = Services {
            download: Some(Box::new(move |n: &str, b: &[u8]| {
                sink.borrow_mut().push((n.to_string(), b.to_vec()));
                Ok(())
            })),
            ..Default::default()
        };
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services);
        a.run("ui.backstage", json!({"value": true, "page": "home"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Save").click();
        h.run_steps(4);
        assert!(!h.state().ui.backstage, "successful save closes backstage");
    }

    /// #1124: the side menu had no Close. It sits after Export and closes the document, asking
    /// first when there are unsaved changes; Cancel leaves the Backstage as it was.
    #[test]
    fn backstage_close_asks_then_closes() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("text.insert", json!({"text": "Draft"})).unwrap();
        a.run("ui.backstage", json!({"value": true, "page": "info"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        let export = h.get_by_label("Export").rect().min.y;
        assert!(h.get_by_label("Close").rect().min.y > export, "Close comes after Export");
        h.get_by_label("Close").click();
        h.run_steps(4);
        assert!(matches!(h.state().dialog, Some(crate::dialogs::Dialog::SaveChanges { .. })), "unsaved changes ask first");
        assert!(!h.state().quit_requested);

        h.state_mut().run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        h.run_steps(4);
        assert!(!h.state().quit_requested, "Cancel keeps the document open");
        assert!(h.state().ui.backstage && h.state().ui.backstage_page == "info", "Cancel leaves the Backstage as it was");

        h.get_by_label("Close").click();
        h.run_steps(4);
        h.state_mut().run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        assert!(h.state().quit_requested, "Don't Save closes");
    }

    /// A document without unsaved changes closes without a prompt.
    #[test]
    fn backstage_close_on_a_clean_document_closes_at_once() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("ui.backstage", json!({"value": true, "page": "home"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Close").click();
        h.run_steps(1);
        assert!(h.state().dialog.is_none(), "no prompt");
        assert!(h.state().quit_requested);
    }

    #[test]
    fn backstage_save_as_sidebar_opens_save_as_page() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        a.run("ui.backstage", json!({"value": true, "page": "home"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Save As").click();
        h.run_steps(4);
        assert_eq!(h.state().ui.backstage_page, "saveAs");
    }
}

#[cfg(test)]
#[path = "window_tests/backstage.rs"]
mod window_backstage;
