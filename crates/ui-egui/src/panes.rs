//! Side panes: Navigation (headings, pages, search results), Clipboard, Styles, Style Inspector,
//! Accessibility and Alt Text (see `a11y_pane`), Restrict Editing ([`crate::dialogs_review`]), Comments,
//! the Reviewing Pane and the SmartArt Text Pane.

use crate::widgets::SteadyPick as _;
use doc4me_doc::{Pos, StoryRef};
use egui::{Stroke, Ui, vec2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::theme::{Tokens, regular, semibold};

type Show = fn(&mut WordApp, &mut Ui);

/// The task panes by key, in the order they take their places: the first one of a side is the
/// outermost.
const PANES: [(&str, Show); 17] = [
    ("table", crate::table_pane::show),
    ("formatShape", crate::object_pane::show),
    ("formatting", show_formatting),
    ("headerFooter", show_header_footer),
    ("lists", crate::lists_pane::show),
    ("chart", crate::chart_format_pane::show),
    ("smartArtText", show_smart_art_text),
    ("reviewing", show_reviewing),
    ("navigation", show_navigation),
    ("clipboard", show_clipboard),
    ("styles", show_styles),
    ("styleInspector", show_style_inspector),
    ("accessibility", show_accessibility),
    ("altText", show_alt_text),
    ("spelling", show_spelling),
    ("restrictEditing", show_restrict_editing),
    ("comments", show_comments),
];

/// The pane keys in the order the user put them.
fn order(app: &WordApp) -> Vec<&'static str> {
    let known: Vec<&'static str> = PANES.iter().map(|(k, _)| *k).collect();
    let mut order: Vec<&'static str> = Vec::with_capacity(known.len());
    for key in app.ui.pane_order.iter().filter_map(|k| known.iter().find(|x| *x == k)).chain(&known) {
        if !order.contains(key) {
            order.push(key);
        }
    }
    order
}

pub fn show(app: &mut WordApp, ui: &mut Ui) {
    for key in order(app) {
        if let Some((_, show)) = PANES.iter().find(|(k, _)| *k == key) {
            show(app, ui);
        }
    }
}

/// Where a task pane is: where the user put it, else its usual side.
fn place<'a>(app: &'a WordApp, key: &str, usual: &'a str) -> &'a str {
    let saved = if key == "styles" { app.session.view.styles_pane_dock.as_deref() } else { app.ui.pane_docks.get(key).map(String::as_str) };
    saved.filter(|d| matches!(*d, "left" | "right" | "float")).unwrap_or(usual)
}

fn put(app: &mut WordApp, key: &str, dock: &str) {
    if key == "styles" {
        let _ = app.run("view.stylesPaneDock", json!({"dock": dock}));
    } else {
        app.ui.pane_docks.insert(key.into(), dock.into());
    }
}

fn dock_request() -> egui::Id {
    egui::Id::new("task_pane_dock_request")
}

/// Show a task pane where the user keeps it: docked on the left or right, or floating over the
/// document. `usual` is its side until it is moved.
pub(crate) fn dock(app: &mut WordApp, ui: &mut Ui, key: &'static str, usual: &str, width: f32, add: impl FnOnce(&mut WordApp, &mut Ui)) {
    let t = Tokens::get(ui.ctx());
    let frame = egui::Frame::NONE.fill(t.panel).inner_margin(10).stroke(Stroke::new(1.0, t.border));
    let place = place(app, key, usual).to_string();
    let contents = |ui: &mut Ui| {
        crate::ribbon_keys::stop(ui, crate::ribbon_keys::Region::Pane, ui.max_rect());
        add(app, ui);
    };
    if place == "float" {
        let screen = ui.ctx().content_rect();
        egui::Window::new(key)
            .id(egui::Id::new(("task_pane_float", key)))
            .title_bar(false)
            .resizable(true)
            .default_pos(egui::pos2((screen.center().x - width / 2.0).max(screen.min.x), screen.min.y + 160.0))
            .default_size(vec2(width, 420.0))
            .constrain_to(screen)
            .frame(frame.corner_radius(6).shadow(ui.style().visuals.window_shadow))
            .show(ui.ctx(), contents);
    } else {
        // Each side keeps its own width.
        let id = egui::Id::new((key, place == "left"));
        let panel = if place == "left" { egui::Panel::left(id) } else { egui::Panel::right(id) };
        panel.default_size(width).resizable(true).frame(frame).show(ui, contents);
    }
    // The header's menu asked to move it.
    if let Some(to) = ui.ctx().data_mut(|d| d.remove_temp::<&'static str>(dock_request())) {
        put(app, key, to);
        ui.ctx().request_repaint();
    }
}

/// `ui.paneDock`: where a task pane is, or move it.
pub(crate) fn dock_command(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    let known = |k: &str| PANES.iter().map(|(x, _)| *x).find(|x| *x == k);
    let keys = || PANES.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ");
    let key = p.get("pane").and_then(Value::as_str).and_then(known).ok_or_else(|| format!("`pane` must be one of {}", keys()))?;
    let to = match p.get("dock") {
        None => None,
        Some(d) => Some(d.as_str().filter(|d| matches!(*d, "left" | "right" | "float")).ok_or("`dock` must be left, right or float")?),
    };
    let before = match p.get("before") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(b) => Some(Some(b.as_str().and_then(known).filter(|b| *b != key).ok_or("`before` must be another task pane's key or null")?)),
    };
    if let Some(before) = before {
        let mut keys = order(app);
        keys.retain(|k| *k != key);
        let at = before.and_then(|b| keys.iter().position(|k| *k == b)).unwrap_or(keys.len());
        keys.insert(at, key);
        app.ui.pane_order = keys.into_iter().map(str::to_string).collect();
    }
    if let Some(to) = to {
        put(app, key, to);
    }
    let usual = if matches!(key, "smartArtText" | "reviewing" | "navigation" | "clipboard" | "lists") { "left" } else { "right" };
    Ok(json!({"pane": key, "dock": place(app, key, usual)}))
}

fn show_formatting(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.format_pane {
        crate::panes::dock(app, ui, "formatting", "right", 300.0, |app, ui| {
            if header(ui, "Formatting") {
                let _ = app.run("view.formatPane", json!({"value": false}));
                return;
            }
            let id = egui::Id::new("formatting_pane_tab");
            let mut tab = ui.ctx().data_mut(|d| d.get_persisted::<usize>(id)).unwrap_or(0).min(3);
            ui.horizontal_wrapped(|ui| {
                for (i, title) in ["Text", "Paragraph", "Page", "Design"].into_iter().enumerate() {
                    if ui.pick_value(&mut tab, i, tl!(title)).changed() {
                        ui.ctx().data_mut(|d| d.insert_persisted(id, tab));
                    }
                }
            });
            ui.separator();
            match tab {
                0 => crate::format_panes::text(app, ui),
                1 => crate::format_panes::paragraph(app, ui),
                2 => crate::format_panes::page(app, ui),
                _ => crate::format_panes::design(app, ui),
            }
        });
    }
}

fn show_header_footer(app: &mut WordApp, ui: &mut Ui) {
    if crate::hf_pane::wanted(app, ui.ctx()) {
        crate::panes::dock(app, ui, "headerFooter", "right", 290.0, |app, ui| {
            crate::hf_pane::show(app, ui);
        });
    }
}

/// SmartArt Design › Text Pane, while a SmartArt graphic Doc4Me can edit is selected.
fn show_smart_art_text(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.smart_art_pane && doc4me_engine::cmd::smart_art::selected_smart_art(&app.session).is_some() {
        crate::panes::dock(app, ui, "smartArtText", "left", 250.0, |app, ui| {
            if header(ui, "Text Pane") {
                let _ = app.run("smartArt.textPane", json!({"value": false}));
                return;
            }
            crate::dialogs_smart_art::text_pane(app, ui);
        });
    }
}

/// Review › Reviewing Pane (Word's vertical one, on the left).
fn show_reviewing(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.track_changes_pane {
        crate::panes::dock(app, ui, "reviewing", "left", 270.0, reviewing);
    }
}

fn show_navigation(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.nav_pane {
        crate::panes::dock(app, ui, "navigation", "left", 260.0, nav);
    }
}

fn show_clipboard(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.clipboard_pane {
        crate::panes::dock(app, ui, "clipboard", "left", 250.0, clipboard);
    }
}

fn show_styles(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.styles_pane {
        dock(app, ui, "styles", "right", 250.0, styles);
    }
}

fn show_style_inspector(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.style_inspector {
        crate::panes::dock(app, ui, "styleInspector", "right", 240.0, inspector);
    }
}

fn show_accessibility(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.accessibility_pane {
        crate::panes::dock(app, ui, "accessibility", "right", 280.0, crate::a11y_pane::accessibility);
    }
}

fn show_alt_text(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.alt_text_pane {
        crate::panes::dock(app, ui, "altText", "right", 260.0, crate::a11y_pane::alt_text);
    }
}

fn show_spelling(app: &mut WordApp, ui: &mut Ui) {
    if app.spelling.is_some() {
        crate::panes::dock(app, ui, "spelling", "right", 280.0, crate::spelling_pane::show);
    }
}

fn show_restrict_editing(app: &mut WordApp, ui: &mut Ui) {
    if app.restrict.open {
        crate::panes::dock(app, ui, "restrictEditing", "right", 270.0, |app, ui| {
            if header(ui, "Restrict Editing") {
                app.restrict.open = false;
                return;
            }
            crate::dialogs_review::restrict_pane(app, ui);
        });
    }
}

fn show_comments(app: &mut WordApp, ui: &mut Ui) {
    if app.session.view.comments_pane {
        crate::panes::dock(app, ui, "comments", "right", 290.0, comments);
    }
}

pub(crate) fn header(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        let title = ui.add(egui::Label::new(egui::RichText::new(tl!(title)).font(semibold(15.0))).sense(egui::Sense::click()));
        title.on_hover_text(tl!("Right-click to move this pane")).context_menu(|ui| {
            for (dock, label) in [("left", "Dock on the Left"), ("right", "Dock on the Right"), ("float", "Float")] {
                if ui.button(tl!(label)).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp::<&'static str>(dock_request(), dock));
                    ui.close();
                }
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Drawn, not the "✕" character: the interface fonts have no glyph for it.
            if crate::widgets::icon_button(ui, "close", tl!("Close")).clicked() {
                close = true;
            }
        });
    });
    ui.add_space(4.0);
    close
}

/// The Navigation pane's search box.
#[derive(Default)]
pub(crate) struct NavSearch {
    /// What is in it.
    pub query: String,
    /// The search it ran last: Find's current results are the pane's for as long as they are of that one.
    pub found: Option<doc4me_engine::FindKey>,
    /// Ctrl+F: the box takes the keyboard next, with the text selected in the document in it.
    pub focus: bool,
}

/// The longest selection Ctrl+F searches for, in characters.
const MAX_PICKED: usize = 255;

/// The selected text as Ctrl+F puts it in the search box, when it is something to search for: text
/// within one line. A `^` in it stands for itself.
fn picked_text(app: &WordApp) -> Option<String> {
    if app.session.sel.is_collapsed() {
        return None;
    }
    let text = app.session.selected_text();
    let usable = !text.trim().is_empty() && !text.contains(['\n', '\r', '\u{fffc}']) && text.chars().count() <= MAX_PICKED;
    usable.then(|| if app.session.find.literal || app.session.find.regex { text } else { text.replace('^', "^^") })
}

/// Search the document for what is in the pane's box, from the start of the selection: more of the
/// word narrows the match already shown, and the selected text is its own first match.
fn search_from_navigation(app: &mut WordApp) {
    // The list of what the search finds, as in Word.
    app.ui.nav_tab = "results".into();
    let before = app.session.sel.clone();
    let start = app.session.sel.ordered().0;
    app.session.set_selection(doc4me_engine::Selection::caret(start));
    let found = app.session.run("edit.find", &json!({"text": app.nav_search.query}));
    if found.is_err() || app.session.find.results.is_empty() {
        app.session.set_selection(before.clone());
    }
    app.nav_search.found = found.ok().and_then(|_| app.session.find_key().cloned());
    crate::mini_toolbar::put_away_if_moved(app, &before);
}

/// Whether Find's current results are of the search in the pane's box, not of another one (the Find
/// dialog's, or one with other options or within a selection).
pub(crate) fn results_are_navigations(app: &WordApp) -> bool {
    !app.nav_search.query.is_empty() && app.nav_search.found.is_some() && app.session.find_key() == app.nav_search.found.as_ref()
}

/// Open the Navigation pane on its results for `text`.
pub(crate) fn find_in_navigation(app: &mut WordApp, text: &str) {
    app.nav_search.query = text.to_string();
    app.ui.nav_tab = "results".into();
    let _ = app.run("view.navigationPane", json!({"value": true}));
    let found = app.run("edit.find", json!({"text": text}));
    app.nav_search.found = found.ok().and_then(|_| app.session.find_key().cloned());
}

fn nav(app: &mut WordApp, ui: &mut Ui) {
    if header(ui, "Navigation") {
        let _ = app.run("view.navigationPane", json!({"value": false}));
        return;
    }
    let focus = std::mem::take(&mut app.nav_search.focus);
    let picked = if focus { picked_text(app) } else { None };
    let mut q = picked.clone().unwrap_or_else(|| app.nav_search.query.clone());
    let r = ui.add(crate::widgets::text_line(&mut q).hint_text(tl!("Search document")).desired_width(f32::INFINITY));
    crate::widgets::name_field(&r, tl!("Search document"));
    if focus {
        // The page doesn't take the keyboard back, and the formatting bar leaves the selection.
        app.canvas.want_focus = false;
        crate::mini_toolbar::put_away(app);
        crate::dialogs::select_field(ui, &r, &q);
    }
    if r.changed() || picked.is_some() {
        app.nav_search.query = q.clone();
        if !q.is_empty() {
            search_from_navigation(app);
        } else {
            app.session.clear_find_results();
            app.nav_search.found = None;
        }
    }
    // Enter goes to the next result and Shift+Enter to the previous one. With Ctrl, Cmd or Alt held,
    // Enter is another command's key.
    if r.lost_focus() && !q.is_empty() {
        let step = ui.input(|i| {
            i.key_pressed(egui::Key::Enter)
                .then_some(i.modifiers)
                .filter(|m| !m.any() || m.shift_only())
                .map(|m| if m.shift { "edit.findPrevious" } else { "edit.findNext" })
        });
        if let Some(step) = step {
            // The Enter that confirms composed text comes with it: the search has just gone to its first result.
            let confirms = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Commit(_)))));
            if !confirms && app.run(step, json!({"text": q})).is_ok() {
                app.nav_search.found = app.session.find_key().cloned();
            }
            r.request_focus();
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for (k, l) in [("headings", "Headings"), ("pages", "Pages"), ("objects", "Objects"), ("results", "Results")] {
            if ui.pick_label(app.ui.nav_tab == k, tl!(l)).clicked() {
                app.ui.nav_tab = k.into();
            }
        }
    });
    ui.separator();
    if app.ui.nav_tab == "pages" {
        pages_columns_toggle(app, ui);
    }
    egui::ScrollArea::vertical().show(ui, |ui| match app.ui.nav_tab.as_str() {
        "pages" => page_thumbnails(app, ui),
        "objects" => navigation_objects(app, ui),
        "results" => {
            // Another search (the Find dialog's) goes on without the field's results.
            let results = if results_are_navigations(app) { app.session.find_results().to_vec() } else { Vec::new() };
            ui.label(egui::RichText::new(crate::i18n::fmt(tl!("{n} results"), &[("n", &results.len().to_string())])).small().weak());
            for (a, b) in results.iter().take(500) {
                let Some(p) = app.session.doc.para_at(a) else { continue };
                let from = p.clamp(a.off.saturating_sub(30));
                let to = p.clamp((b.off + 40).min(p.len()));
                let pre = p.text.get(from..a.off).unwrap_or("");
                let hit = p.text.get(a.off..b.off).unwrap_or("");
                let post = p.text.get(b.off..to).unwrap_or("");
                let mut job = egui::text::LayoutJob::default();
                let fmt = |c| egui::TextFormat { font_id: regular(12.0), color: c, ..Default::default() };
                job.append(pre, 0.0, fmt(ui.visuals().text_color()));
                // The match is marked the way Find marks it on the page, per theme (#656).
                let mark = Tokens::get(ui.ctx()).find_highlight;
                job.append(hit, 0.0, egui::TextFormat { font_id: semibold(12.0), background: mark, color: ui.visuals().text_color(), ..Default::default() });
                job.append(post, 0.0, fmt(ui.visuals().text_color()));
                job.wrap.max_width = ui.available_width();
                if ui.add(egui::Button::new(job).frame(false)).clicked() {
                    let _ = app.run("select.range", json!({"anchor": a, "focus": b}));
                    crate::mini_toolbar::put_away(app);
                }
                ui.separator();
            }
        }
        _ => {
            let caret = app.session.sel.focus.clone();
            let mut current: Option<usize> = None;
            let mut items = Vec::new();
            // Read numbered heading labels from the rendered first line, as the page shows them.
            let numbers: std::collections::HashMap<doc4me_doc::Path, String> = app
                .session
                .layout()
                .pages
                .iter()
                .flat_map(|page| &page.items)
                .filter_map(|item| match item {
                    doc4me_layout::Placed::Lines { story: StoryRef::Body, path, para, l0: 0, .. } => {
                        para.label.as_ref().map(|label| (path.clone(), label.text.trim().to_string())).filter(|(_, text)| !text.is_empty())
                    }
                    _ => None,
                })
                .collect();
            for path in app.session.doc.para_paths(StoryRef::Body) {
                let Some(p) = app.session.doc.para(StoryRef::Body, &path) else { continue };
                let rp = app.session.doc.styles.resolve_para(&p.props);
                if let Some(lv) = rp.outline_level {
                    let txt = p.plain_text().trim().to_string();
                    if txt.is_empty() || rp.style.starts_with("TOC") {
                        continue;
                    }
                    if path <= caret.path {
                        current = Some(items.len());
                    }
                    let txt = match numbers.get(&path) {
                        Some(number) => format!("{number} {txt}"),
                        None => txt,
                    };
                    items.push((path, lv, txt));
                }
            }
            if items.is_empty() {
                ui.label(egui::RichText::new(tl!("Create an interactive outline of your document.\n\nIt's a great way to keep track of where you are or quickly move your content around.\n\nTo get started, go to the Home tab and apply Heading styles to the headings in your document.")).weak());
            }
            for (i, (path, lv, txt)) in items.into_iter().enumerate() {
                if nav_heading(ui, lv, &txt, current == Some(i)).clicked() {
                    let _ = app.run("caret.set", json!({"pos": Pos { story: StoryRef::Body, path, off: 0 }}));
                    // Align the chosen heading's page immediately against this pane, rather
                    // than the indeterminate minimum movement from scroll_to_rect.
                    app.canvas.nav_to_caret = true;
                    app.canvas.scroll_to_caret = false;
                    app.canvas.want_focus = true;
                }
            }
        }
    });
}

/// Navigate to body tables, pictures, drawings and bookmarks using their document positions.
fn navigation_objects(app: &mut WordApp, ui: &mut Ui) {
    let mut tables = Vec::new();
    let mut figures = Vec::new();
    let mut drawings = Vec::new();
    let mut seen_tables = std::collections::HashSet::new();
    for path in app.session.doc.para_paths(StoryRef::Body) {
        for len in (1..path.0.len()).step_by(3) {
            let Some(prefix) = path.0.get(..len) else { continue };
            let table = doc4me_doc::Path(prefix.to_vec());
            if app.session.doc.table(StoryRef::Body, &table).is_some() && seen_tables.insert(table) {
                tables.push((format!("{} {}", tl!("Table"), tables.len() + 1), Pos { story: StoryRef::Body, path: path.clone(), off: 0 }));
            }
        }
        let Some(p) = app.session.doc.para(StoryRef::Body, &path) else { continue };
        for off in p.object_offsets() {
            let (items, label, alt) = match p.object_at(off) {
                Some(doc4me_doc::para::InlineObject::Image { alt, .. }) => (&mut figures, "Image", Some(alt.as_str())),
                Some(doc4me_doc::para::InlineObject::Graphic { alt, .. }) => (&mut drawings, "Drawing Object", Some(alt.as_str())),
                Some(doc4me_doc::para::InlineObject::Shape { .. } | doc4me_doc::para::InlineObject::Group { .. }) => {
                    (&mut drawings, "Drawing Object", None)
                }
                _ => continue,
            };
            let name = alt.filter(|s| !s.trim().is_empty()).map(str::to_string).unwrap_or_else(|| format!("{} {}", tl!(label), items.len() + 1));
            items.push((name, Pos { story: StoryRef::Body, path: path.clone(), off }));
        }
    }
    let bookmarks = app.session.doc.bookmarks();
    for (label, items) in [("Tables", tables), ("Images", figures), ("Drawing Objects", drawings), ("Bookmarks", bookmarks)] {
        egui::CollapsingHeader::new(format!("{} ({})", tl!(label), items.len())).default_open(true).show(ui, |ui| {
            for (name, pos) in items {
                if ui.add(egui::Button::new(name).truncate()).clicked() {
                    let _ = app.run("caret.set", json!({"pos": pos}));
                    app.canvas.nav_to_caret = true;
                    app.canvas.scroll_to_caret = false;
                    app.canvas.want_focus = true;
                }
            }
        });
    }
}

const THUMBS_PER_FRAME: usize = 2;
type ThumbCache = std::collections::HashMap<usize, (u64, egui::TextureHandle)>;

/// Navigation › Pages: visible pages are rendered as small previews, with page spreads available
/// for documents that use mirror margins. Page selection keeps using `edit.goto` as before.
fn page_thumbnails(app: &mut WordApp, ui: &mut Ui) {
    let layout = app.session.layout();
    let cache_id = egui::Id::new("doc4me_nav_page_thumbs");
    let mut cache: ThumbCache = ui.ctx().data_mut(|d| d.get_temp(cache_id)).unwrap_or_default();
    cache.retain(|i, _| *i < layout.pages.len());
    let mut budget = THUMBS_PER_FRAME;
    let mut go = None;
    let formats: Vec<doc4me_doc::section::NumFormat> = app.session.doc.sections().iter().map(|(_, s)| s.page_num_format).collect();
    let number = |page: &doc4me_layout::Page| {
        let text = formats.get(page.section).copied().unwrap_or_default().format(page.number);
        if text.trim().is_empty() { page.number.to_string() } else { text }
    };
    if two_columns(app, ui.ctx()) {
        const GAP: f32 = 8.0;
        let width = ((ui.available_width() - 24.0 - GAP) / 2.0).clamp(40.0, 160.0);
        let indent = ((ui.available_width() - 2.0 * width - GAP) / 2.0).max(0.0);
        for row in spread_rows(layout.pages.len()) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                for (column, slot) in row.into_iter().enumerate() {
                    if column == 1 {
                        ui.add_space(GAP);
                    }
                    let Some((index, page)) = slot.and_then(|i| layout.pages.get(i).map(|p| (i, p))) else {
                        ui.add_space(width);
                        continue;
                    };
                    let size = vec2(width, width * page.h / page.w.max(1.0) + 30.0);
                    let corner = if column == 0 { egui::Align::Min } else { egui::Align::Max };
                    ui.allocate_ui_with_layout(size, egui::Layout::top_down(corner), |ui| {
                        if thumbnail(app, ui, (index, page), width, &number(page), Some(corner), &mut cache, &mut budget).is_some_and(|r| r.clicked())
                        {
                            go = Some(index);
                        }
                    });
                }
            });
        }
    } else {
        let width = (ui.available_width() - 40.0).clamp(60.0, 150.0);
        for (index, page) in layout.pages.iter().enumerate() {
            ui.vertical_centered(|ui| {
                if thumbnail(app, ui, (index, page), width, &number(page), None, &mut cache, &mut budget).is_some_and(|r| r.clicked()) {
                    go = Some(index);
                }
            });
        }
    }
    if let Some(index) = go {
        let _ = app.run("edit.goto", json!({"page": index + 1}));
    }
    ui.add_space(6.0);
    ui.ctx().data_mut(|d| d.insert_temp(cache_id, cache));
}

const TWO_COLUMNS: &str = "doc4me_nav_pages_two_columns";

fn two_columns(app: &WordApp, ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.get_persisted::<bool>(egui::Id::new(TWO_COLUMNS))).unwrap_or(app.session.doc.settings.mirror_margins)
}

fn set_two_columns(ctx: &egui::Context, two: bool) {
    ctx.data_mut(|d| d.insert_persisted(egui::Id::new(TWO_COLUMNS), two));
}

fn pages_columns_toggle(app: &WordApp, ui: &mut Ui) {
    let two = two_columns(app, ui.ctx());
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.pick_label(two, tl!("Facing pages")).clicked() {
                set_two_columns(ui.ctx(), true);
            }
            if ui.pick_label(!two, tl!("Single pages")).clicked() {
                set_two_columns(ui.ctx(), false);
            }
        });
    });
    ui.add_space(2.0);
}

fn spread_rows(n: usize) -> Vec<[Option<usize>; 2]> {
    let mut rows = Vec::new();
    if n > 0 {
        rows.push([None, Some(0)]);
    }
    let mut i = 1;
    while i < n {
        rows.push([Some(i), (i + 1 < n).then_some(i + 1)]);
        i += 2;
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn thumbnail(
    app: &WordApp,
    ui: &mut Ui,
    (index, page): (usize, &doc4me_layout::Page),
    width: f32,
    number: &str,
    corner: Option<egui::Align>,
    cache: &mut ThumbCache,
    budget: &mut usize,
) -> Option<egui::Response> {
    use std::hash::{Hash, Hasher};
    if page.w <= 0.0 || page.h <= 0.0 {
        return None;
    }
    let theme = Tokens::get(ui.ctx());
    let ppp = ui.ctx().pixels_per_point();
    let size = vec2(width, width * page.h / page.w);
    let current = app.session.page_hint == index;
    ui.add_space(6.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (page_content_key(page), width.to_bits(), ppp.to_bits(), app.session.view.dark_mode).hash(&mut hasher);
        let key = hasher.finish();
        let fresh = cache.get(&index).is_some_and(|(cached, _)| *cached == key);
        if !fresh && *budget > 0 {
            *budget -= 1;
            let max_tex = ui.ctx().input(|i| i.max_texture_side).min(doc4me_render::MAX_SIDE as usize).max(2) as f32 - 1.0;
            let scale = (width / page.w * ppp).clamp(0.05, 4.0).min(max_tex / page.w).min(max_tex / page.h);
            let image = doc4me_render::render_page(&app.session.doc, page, scale, &crate::canvas::screen_render_options());
            let texture = ui.ctx().load_texture(
                format!("doc4me nav page {index}"),
                egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.to_straight()),
                egui::TextureOptions::LINEAR,
            );
            cache.insert(index, (key, texture));
        } else if !fresh {
            ui.ctx().request_repaint();
        }
        ui.painter().rect_filled(rect, 0.0, egui::Color32::WHITE);
        if let Some((_, texture)) = cache.get(&index) {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), rect, uv, egui::Color32::WHITE);
        }
        let (stroke_width, color) = if current {
            (3.0, theme.accent)
        } else if response.hovered() {
            (2.0, theme.accent.linear_multiply(0.6))
        } else {
            (1.0, theme.border_strong)
        };
        ui.painter().rect_stroke(rect.expand(if current { 2.0 } else { 0.0 }), 2.0, Stroke::new(stroke_width, color), egui::StrokeKind::Outside);
    }
    let label = crate::i18n::fmt(tl!("Page {page}"), &[("page", number)]);
    ui.add_space(if current { 5.0 } else { 3.0 });
    let shown = if corner.is_some() { number } else { label.as_str() };
    let font = if current { semibold(11.5) } else { regular(11.5) };
    ui.add(egui::Label::new(egui::RichText::new(shown).font(font).color(if current { theme.accent_text } else { theme.text_dim })).truncate());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, current, &label));
    Some(response)
}

fn page_content_key(page: &doc4me_layout::Page) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (page.w.to_bits(), page.h.to_bits()).hash(&mut hasher);
    for items in [&page.items, &page.header, &page.footer] {
        items.len().hash(&mut hasher);
        for item in items {
            crate::canvas::item_hash(item, &mut hasher);
        }
    }
    hasher.finish()
}

/// Constrain each heading to the available pane width so long document text cannot
/// enlarge the panel. The full heading stays accessible on hover. The text keeps to the left
/// (the trailing `grow` atom takes the spare width), so the levels' indents line up.
fn nav_heading(ui: &mut Ui, level: u8, text: &str, selected: bool) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_space(level as f32 * 14.0);
        let label = egui::RichText::new(text).font(if level == 0 { semibold(12.5) } else { regular(12.5) });
        ui.add_sized(
            vec2(ui.available_width(), ui.spacing().interact_size.y),
            egui::Button::selectable(selected, (label, egui::Atom::grow())).truncate(),
        )
        .on_hover_text(text)
    })
    .inner
}

/// Items collected by Copy and Cut, newest first; clicking one pastes it at the caret.
fn clipboard(app: &mut WordApp, ui: &mut Ui) {
    if header(ui, "Clipboard") {
        let _ = app.run("edit.clipboardPane", json!({"value": false}));
        return;
    }
    let items: Vec<String> = app.session.clip_history.items().iter().map(|i| i.preview()).collect();
    ui.horizontal(|ui| {
        if ui.add_enabled(!items.is_empty(), egui::Button::new(tl!("Paste All"))).clicked() {
            let _ = app.run("edit.pasteAllClipboard", json!({}));
            app.canvas.want_focus = true;
        }
        if ui.add_enabled(!items.is_empty(), egui::Button::new(tl!("Clear All"))).clicked() {
            let _ = app.run("edit.clearClipboard", json!({}));
            app.canvas.want_focus = true;
        }
    });
    ui.add_space(4.0);
    let hint = if items.is_empty() { "Nothing collected yet. Items you copy or cut appear here." } else { "Click an item to paste it." };
    ui.label(egui::RichText::new(tl!(hint)).small().weak());
    ui.separator();
    let t = Tokens::get(ui.ctx());
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (i, preview) in items.iter().enumerate() {
            egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let text = if preview.is_empty() { tl!("(picture or object)").to_string() } else { preview.clone() };
                let mut job =
                    egui::text::LayoutJob::single_section(text, egui::TextFormat { font_id: regular(12.5), color: t.text, ..Default::default() });
                job.wrap.max_width = ui.available_width();
                job.wrap.max_rows = 3;
                if ui.add(egui::Button::new(job).frame(false)).on_hover_text(tl!("Paste")).clicked() {
                    let _ = app.run("edit.pasteClipboardItem", json!({"index": i}));
                    app.canvas.want_focus = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.small_button(tl!("Delete")).clicked() {
                        let _ = app.run("edit.deleteClipboardItem", json!({"index": i}));
                        app.canvas.want_focus = true;
                    }
                });
            });
            ui.add_space(6.0);
        }
    });
}

fn styles(app: &mut WordApp, ui: &mut Ui) {
    ui.menu_button(tl!("Position"), |ui| {
        for (label, dock) in [("Left", "left"), ("Right", "right"), ("Floating", "float")] {
            if ui.button(tl!(label)).clicked() {
                let _ = app.run("view.stylesPaneDock", json!({"dock": dock}));
                ui.close();
            }
        }
    });

    if header(ui, "Styles") {
        let _ = app.run("view.stylesPane", json!({"value": false}));
        return;
    }
    let st = app.session.run("format.state", &json!({})).unwrap_or_default();
    let cur = st.get("style").and_then(Value::as_str).unwrap_or("Normal").to_string();
    let current_name = app
        .session
        .doc
        .styles
        .get(&cur)
        .map(crate::i18n::style_name)
        .unwrap_or_else(|| st.get("styleName").and_then(Value::as_str).unwrap_or("").to_string());
    ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Current style: {style}"), &[("style", &current_name)])).small());
    ui.horizontal(|ui| {
        if ui.button(tl!("New Style…")).clicked() {
            app.dialog = crate::dialogs::Dialog::open("newStyle", app);
        }
        if ui.button(tl!("Update to Match")).clicked() {
            let _ = app.run("styles.updateToMatch", json!({}));
        }
        if ui.button(tl!("Clear")).clicked() {
            let _ = app.run("format.clear", json!({}));
        }
    });
    if ui.button(tl!("Manage Styles…")).clicked() {
        let _ = app.run("styles.manage", json!({}));
    }
    if ui.pick_label(app.session.view.style_inspector, tl!("Style Inspector")).clicked() {
        let _ = app.run("styles.inspector", json!({}));
    }
    ui.separator();
    let mut list: Vec<(String, String, bool)> = app
        .session
        .doc
        .styles
        .styles
        .iter()
        .filter(|s| !s.hidden && s.kind != doc4me_doc::StyleKind::Table)
        .map(|s| (s.id.clone(), crate::i18n::style_name(s), s.kind == doc4me_doc::StyleKind::Character))
        .collect();
    list.sort_by_key(|s| s.1.to_lowercase());
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (id, name, is_char) in list {
            ui.horizontal(|ui| {
                let r = ui.pick_label(id == cur, &name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(if is_char { "a" } else { "¶" }).weak());
                });
                if r.clicked() {
                    let _ = app.run("para.style", json!({"style": id}));
                    app.canvas.want_focus = true;
                }
                r.context_menu(|ui| {
                    if ui.button(tl!("Modify…")).clicked() {
                        app.dialog = crate::dialogs::Dialog::modify_style(app, &id);
                        ui.close();
                    }
                    if ui.button(tl!("Update to Match Selection")).clicked() {
                        let _ = app.run("styles.updateToMatch", json!({"style": id}));
                        ui.close();
                    }
                    // Built-in styles stay in the document, as in Word.
                    let custom = app.session.doc.styles.get(&id).is_some_and(|s| !s.builtin);
                    if ui.add_enabled(custom, egui::Button::new(tl!("Delete"))).clicked() {
                        let _ = app.run("styles.delete", json!({"style": id}));
                        ui.close();
                    }
                });
            });
        }
    });
}

/// Height of a comment's text in the Comments pane before it scrolls.
const MAX_COMMENT_H: f32 = 220.0;

fn comments(app: &mut WordApp, ui: &mut Ui) {
    if header(ui, "Comments") {
        let _ = app.run("view.commentsPane", json!({"value": false}));
        return;
    }
    if crate::widgets::icon_text_button(ui, "newComment", tl!("New Comment"), regular(12.5)).clicked() {
        let _ = app.run("review.newComment", json!({"text": ""}));
    }
    ui.separator();
    let list = app.session.run("review.comments", &json!({})).unwrap_or_default();
    // A comment just made has the keyboard: the page doesn't take it back.
    let document = app.session.document_id();
    let typing_in = app.canvas.new_comment.take().filter(|(of, _)| *of == document).map(|(_, id)| id);
    if typing_in.is_some() {
        app.canvas.want_focus = false;
    }
    let t = Tokens::get(ui.ctx());
    egui::ScrollArea::vertical().show(ui, |ui| {
        for c in list.as_array().cloned().unwrap_or_default() {
            let id = c.get("id").and_then(Value::as_u64).unwrap_or(0);
            let reply = c.get("parent").is_some_and(|p| !p.is_null());
            // A reply stands in from the comment it answers.
            let indent = egui::Margin { left: if reply { 14 } else { 0 }, ..Default::default() };
            egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(6).inner_margin(8).outer_margin(indent).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(c.get("author").and_then(Value::as_str).unwrap_or("")).font(semibold(12.0)));
                    // In this computer's time zone (`review.comments` works it out).
                    ui.label(egui::RichText::new(c.get("localDate").and_then(Value::as_str).unwrap_or("")).small().weak());
                    if c.get("resolved").and_then(Value::as_bool).unwrap_or(false) {
                        ui.label(egui::RichText::new(tl!("Resolved")).small().color(t.resolved_text));
                    }
                });
                // Editable comment text (one undo step per edit, like the balloons). A long one scrolls
                // in its card: the buttons and the next comment stay in reach.
                let text = egui::ScrollArea::vertical().id_salt(("comment_text", id)).max_height(MAX_COMMENT_H);
                if text
                    .show(ui, |ui| {
                        let new = typing_in == Some(id as u32);
                        let focused = comment_editor(app, ui, id as u32, None, new);
                        if new {
                            ui.scroll_to_cursor(None);
                        }
                        focused
                    })
                    .inner
                {
                    crate::comment_mark::choose_in_pane(app, id as u32);
                }
                let open_key = reply_open_key(document, id as u32);
                let mut replying = ui.data(|d| d.get_temp::<bool>(open_key)).unwrap_or(false);
                ui.horizontal(|ui| {
                    if ui.small_button(tl!("Go to")).clicked() {
                        crate::comment_mark::choose_in_pane(app, id as u32);
                        let on = crate::comment_mark::go_to(&app.session, id as u32).and_then(|p| serde_json::to_value(&p).ok());
                        if let Some(a) = on.or_else(|| c.get("anchor").filter(|a| !a.is_null()).cloned()) {
                            let _ = app.run("caret.set", json!({"pos": a}));
                        }
                    }
                    if command_button(app, ui, tl!("Reply"), "review.reply") {
                        replying = true;
                        ui.data_mut(|d| d.insert_temp(open_key, true));
                        ui.data_mut(|d| d.insert_temp(open_key.with("focus"), true));
                    }
                    let resolved = c.get("resolved").and_then(Value::as_bool).unwrap_or(false);
                    if command_button(app, ui, if resolved { tl!("Reopen") } else { tl!("Resolve") }, "review.resolveComment") {
                        let _ = app.run("review.resolveComment", json!({"id": id, "value": !resolved}));
                    }
                    if command_button(app, ui, tl!("Delete"), "review.deleteComment") {
                        let _ = app.run("review.deleteComment", json!({"id": id}));
                    }
                });
                if replying {
                    let focus = ui.data_mut(|d| d.remove_temp::<bool>(open_key.with("focus"))).unwrap_or(false);
                    if reply_editor(app, ui, id as u32, None, focus) {
                        ui.data_mut(|d| d.remove::<bool>(open_key));
                    }
                }
            });
            ui.add_space(6.0);
        }
    });
}

/// A small button on a comment, greyed out while `command` can't run.
fn command_button(app: &WordApp, ui: &mut Ui, label: &str, command: &str) -> bool {
    ui.add_enabled(crate::widgets::enabled(app, command), egui::Button::new(label).small()).clicked()
}

/// What a revision is, as the Reviewing Pane says it.
fn change_kind(kind: &str) -> &'static str {
    match kind {
        "insert" => "Inserted",
        "delete" => "Deleted",
        "format" => "Formatted",
        "moveFrom" => "Moved from",
        "moveTo" => "Moved to",
        "cellMerge" => "Merge Cells",
        "cellSplit" => "Split Cells",
        "rowInsert" => "Insert Rows",
        "rowDelete" => "Delete Rows",
        "cellInsert" => "Insert Cells",
        "cellDelete" => "Delete Cells",
        _ => "Changed",
    }
}

/// The Reviewing Pane: how many revisions there are, then each tracked change (Go to, Accept,
/// Reject) and each comment (Go to), in document order.
fn reviewing(app: &mut WordApp, ui: &mut Ui) {
    if header(ui, "Revisions") {
        let _ = app.run("view.reviewingPane", json!({"value": false}));
        return;
    }
    let list = |v: Result<Value, doc4me_engine::CmdError>| v.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let changes = list(app.session.run("review.changes", &json!({})));
    let comments = list(app.session.run("review.comments", &json!({})));
    let count = |k: &str| changes.iter().filter(|c| c["kind"] == k).count();
    let n = changes.len() + comments.len();
    ui.label(egui::RichText::new(crate::i18n::fmt(tl!("{n} revisions"), &[("n", &n.to_string())])).font(semibold(12.5)));
    ui.label(
        egui::RichText::new(crate::i18n::fmt(
            tl!("Insertions: {ins}, deletions: {del}, moves: {moves}, formatting: {fmt}, comments: {comments}"),
            &[
                ("ins", &count("insert").to_string()),
                ("del", &count("delete").to_string()),
                ("moves", &(count("moveFrom") + count("moveTo")).to_string()),
                ("fmt", &count("format").to_string()),
                ("comments", &comments.len().to_string()),
            ],
        ))
        .small()
        .weak(),
    );
    ui.separator();
    if n == 0 {
        ui.label(egui::RichText::new(tl!("No revisions")).weak());
        return;
    }
    let t = Tokens::get(ui.ctx());
    let clip = |s: &str| if s.chars().count() > 160 { format!("{}…", s.chars().take(160).collect::<String>()) } else { s.to_string() };
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (i, c) in changes.iter().enumerate() {
            egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(c["author"].as_str().unwrap_or("")).font(semibold(12.0)));
                    ui.label(egui::RichText::new(tl!(change_kind(c["kind"].as_str().unwrap_or("")))).small().weak());
                });
                let text = c["description"]
                    .as_str()
                    .filter(|_| c["kind"] == "format")
                    .map_or_else(|| clip(c["text"].as_str().unwrap_or("")), str::to_string);
                // A change of a style's definition: which style.
                let text = c["styleName"].as_str().map(|name| format!("{name}: {text}")).unwrap_or(text);
                ui.label(egui::RichText::new(text).font(regular(12.0)));
                ui.horizontal(|ui| {
                    // By its place in the list: several changes can share one position.
                    if ui.small_button(tl!("Go to")).clicked() {
                        let _ = app.run("review.nextChange", json!({"change": i}));
                    }
                    if ui.push_id(("accept", i), |ui| ui.small_button(tl!("Accept"))).inner.clicked() {
                        let _ = app.run("review.accept", json!({"change": i}));
                    }
                    if ui.push_id(("reject", i), |ui| ui.small_button(tl!("Reject"))).inner.clicked() {
                        let _ = app.run("review.reject", json!({"change": i}));
                    }
                });
            });
            ui.add_space(6.0);
        }
        for c in &comments {
            egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(c["author"].as_str().unwrap_or("")).font(semibold(12.0)));
                    ui.label(egui::RichText::new(tl!("Comment")).small().weak());
                });
                ui.label(egui::RichText::new(clip(c["text"].as_str().unwrap_or(""))).font(regular(12.0)));
                if ui.small_button(tl!("Go to")).clicked()
                    && let Some(a) = c.get("anchor").filter(|a| !a.is_null())
                {
                    let _ = app.run("caret.set", json!({"pos": a}));
                }
            });
            ui.add_space(6.0);
        }
    });
}

/// Drafts belong to a comment of one document: ids start afresh in each.
fn edit_key(document: u64, id: u32) -> egui::Id {
    egui::Id::new(("comment_edit", document, id))
}

fn reply_key(document: u64, id: u32) -> egui::Id {
    egui::Id::new(("comment_reply", document, id))
}

/// Whether comment `id`'s card in the pane shows its reply field.
fn reply_open_key(document: u64, id: u32) -> egui::Id {
    egui::Id::new(("comment_reply_open", document, id))
}

/// A comment or reply was made: it starts clean, though a deleted one may have left a draft under
/// its number.
pub(crate) fn forget_drafts(app: &WordApp, id: u32) {
    let (Some(ctx), document) = (app.ctx.as_ref(), app.session.document_id()) else { return };
    ctx.data_mut(|d| {
        d.remove::<String>(edit_key(document, id));
        d.remove::<String>(reply_key(document, id));
        d.remove::<bool>(reply_open_key(document, id));
    });
}

/// Takes the keyboard to comment `id`, just made with nothing in it: what is typed next is the
/// comment, and never replaces the text it is on.
pub(crate) fn type_in_new_comment(app: &mut WordApp, id: u32) {
    let Some(ctx) = app.ctx.clone() else { return };
    if app.session.view.comments_pane {
        app.canvas.new_comment = Some((app.session.document_id(), id));
        crate::comment_mark::choose_in_pane(app, id);
    } else {
        crate::canvas::select_balloon(app, &ctx, id);
    }
    // Nothing typed before the field is drawn goes to the page.
    if let Some(page) = app.canvas.id {
        ctx.memory_mut(|m| m.surrender_focus(page));
    }
    ctx.request_repaint();
}

/// A comment's text, editable in place (the Comments pane and the balloons). Typing stays in a
/// draft until the field loses focus; then [`commit_comment`] writes it back with one
/// `review.editComment`, so each editing session is one undo step.
pub(crate) fn comment_editor(app: &mut WordApp, ui: &mut Ui, id: u32, font: Option<egui::FontId>, focus: bool) -> bool {
    let Some((part, resolved)) = app.session.doc.comments.get(&id).map(|c| (c.part, c.resolved)) else { return false };
    let key = edit_key(app.session.document_id(), id);
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| app.session.doc.plain_text(StoryRef::Part(part)));
    // A resolved comment is read-only until it is reopened, and every one where comments can't
    // change: its text can still be selected.
    let read_only = resolved || !crate::widgets::enabled(app, "review.editComment");
    let locked = if read_only { text.clone() } else { String::new() };
    let mut locked = locked.as_str();
    let buffer: &mut dyn egui::TextBuffer = if read_only { &mut locked } else { &mut text };
    let mut edit = crate::widgets::text_box(buffer).desired_rows(1).desired_width(f32::INFINITY).hint_text(tl!("Add a comment"));
    if let Some(f) = font {
        edit = edit.font(f);
    }
    let r = ui.add(edit);
    if focus {
        r.request_focus();
    }
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(key, text));
    }
    // Ctrl+Enter (Cmd+Enter) is done with it, Escape puts the comment's text back.
    if r.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
        r.surrender_focus();
        commit_comment(app, ui.ctx(), id);
    } else if r.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.data_mut(|d| d.remove::<String>(key));
        }
        commit_comment(app, ui.ctx(), id);
    }
    r.has_focus()
}

/// Write a comment's draft text back, when it has one that differs from the comment.
pub(crate) fn commit_comment(app: &mut WordApp, ctx: &egui::Context, id: u32) {
    let key = edit_key(app.session.document_id(), id);
    let Some(text) = ctx.data_mut(|d| d.remove_temp::<String>(key)) else { return };
    let Some(part) = app.session.doc.comments.get(&id).map(|c| c.part) else { return };
    if text != app.session.doc.plain_text(StoryRef::Part(part)) {
        // A refused edit (a protected document) keeps the text typed, and says why.
        if let Err(e) = app.run("review.editComment", json!({"id": id, "text": text.clone()})) {
            ctx.data_mut(|d| d.insert_temp(key, text));
            app.status(e);
        }
    }
}

/// Write the comments and replies still being typed into their documents, all the open ones: a save
/// has them, and a close sees them as unsaved changes. A refused one stays a draft, and says why:
/// the reason is returned too.
pub(crate) fn flush_comment_drafts(app: &mut WordApp) -> Option<String> {
    let documents: Vec<u64> = app.session.documents().iter().map(|d| d.id).collect();
    let refused = flush_drafts_of(app, &documents, None);
    crate::a11y_pane::flush_draft(app);
    refused
}

/// Whether text typed in a comment or reply of open document `document` isn't in the document: still
/// being typed, or refused by a protected document.
pub(crate) fn has_drafts(app: &WordApp, document: u64) -> bool {
    let Some(ctx) = &app.ctx else { return false };
    let Some(doc) = app.session.open_doc(document) else { return false };
    doc.comments.iter().any(|(id, c)| {
        let (edit, reply) = ctx.data(|d| (d.get_temp::<String>(edit_key(document, *id)), d.get_temp::<String>(reply_key(document, *id))));
        edit.is_some_and(|text| text != doc.plain_text(StoryRef::Part(c.part))) || reply.is_some_and(|text| !text.trim().is_empty())
    })
}

/// As if `text` were being typed over comment `id` of `document`.
#[cfg(test)]
pub(crate) fn type_draft(ctx: &egui::Context, document: u64, id: u32, text: &str) {
    ctx.data_mut(|d| d.insert_temp(edit_key(document, id), text.to_string()));
}

/// Before the discussion of comment `v` names is resolved: what is still being typed in it is written,
/// as a resolved comment is read-only. Drafts in other discussions stay drafts. `document` is the open
/// document it is in, not always the one shown.
pub(crate) fn flush_discussion(app: &mut WordApp, document: u64, v: &Value) {
    use doc4me_engine::cmd::review::{discussion_root, resolve_comment_target};
    let root = app.session.with_document(document, |s| {
        let id = resolve_comment_target(s, v).ok()?;
        let open = s.doc.comments.get(&id).is_none_or(|c| !c.resolved);
        open.then(|| discussion_root(&s.doc, id))
    });
    if let Ok(Some(root)) = root {
        flush_drafts_of(app, &[document], Some(root));
    }
}

/// Write the drafts of `documents`, only those in the discussion of comment `root` when one is given.
/// Returns why one was refused.
fn flush_drafts_of(app: &mut WordApp, documents: &[u64], root: Option<u32>) -> Option<String> {
    let ctx = app.ctx.clone()?;
    let mut refused = None;
    for &document in documents {
        let drafts = |s: &doc4me_engine::Session| -> Vec<(u32, bool, String)> {
            let typed = |id: &u32| {
                let edit = ctx.data(|d| d.get_temp::<String>(edit_key(document, *id))).map(|t| (*id, false, t));
                let reply = ctx.data(|d| d.get_temp::<String>(reply_key(document, *id))).map(|t| (*id, true, t));
                [edit, reply].into_iter().flatten()
            };
            s.doc.comments.keys().flat_map(typed).collect()
        };
        let _ = app.session.with_document(document, |s| {
            for (id, reply, text) in drafts(s) {
                if root.is_some_and(|root| doc4me_engine::cmd::review::discussion_root(&s.doc, id) != root) {
                    continue;
                }
                let key = if reply { reply_key(document, id) } else { edit_key(document, id) };
                let Some((part, parent)) = s.doc.comments.get(&id).map(|c| (c.part, c.parent)) else { continue };
                let done = if reply && text.trim().is_empty() {
                    continue;
                } else if reply {
                    let root = parent.filter(|p| s.doc.comments.contains_key(p)).unwrap_or(id);
                    s.run("review.reply", &json!({"id": root, "text": text.trim_end()}))
                } else if text == s.doc.plain_text(StoryRef::Part(part)) {
                    continue;
                } else {
                    s.run("review.editComment", &json!({"id": id, "text": text}))
                };
                match done {
                    Ok(_) => ctx.data_mut(|d| d.remove::<String>(key)),
                    Err(e) => refused = Some(e.to_string()),
                }
            }
        });
    }
    if let Some(e) = &refused {
        app.status(e.clone());
    }
    refused
}

/// The comment a reply to `id` answers: replies to a reply join its thread.
fn thread_root(app: &WordApp, id: u32) -> u32 {
    match app.session.doc.comments.get(&id).and_then(|c| c.parent) {
        Some(p) if app.session.doc.comments.contains_key(&p) => p,
        _ => id,
    }
}

/// A field for replying to a comment. When it loses focus a non-empty reply is posted with
/// `review.reply`; returns true when the field is done (posted or left empty).
pub(crate) fn reply_editor(app: &mut WordApp, ui: &mut Ui, id: u32, font: Option<egui::FontId>, focus: bool) -> bool {
    let key = reply_key(app.session.document_id(), id);
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
    let mut edit = crate::widgets::text_box(&mut text).desired_rows(1).desired_width(f32::INFINITY).hint_text(tl!("Write a reply"));
    if let Some(f) = font {
        edit = edit.font(f);
    }
    let r = ui.add(edit);
    if focus {
        r.request_focus();
    }
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(key, text));
    }
    // Ctrl+Enter (Cmd+Enter) sends it; Enter alone starts a new line. The draft is taken when it
    // is posted, so losing the focus afterwards can't post it again.
    let send = r.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    if send {
        r.surrender_focus();
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        // Escape drops the reply.
        ui.data_mut(|d| d.remove::<String>(key));
        return true;
    }
    if send || r.lost_focus() {
        commit_reply(app, ui.ctx(), id);
        return true;
    }
    false
}

/// Post a pending reply draft to comment `id` (nothing when there is none or it is blank).
pub(crate) fn commit_reply(app: &mut WordApp, ctx: &egui::Context, id: u32) {
    let key = reply_key(app.session.document_id(), id);
    let Some(text) = ctx.data_mut(|d| d.remove_temp::<String>(key)) else { return };
    if !text.trim().is_empty() {
        let root = thread_root(app, id);
        if let Err(e) = app.run("review.reply", json!({"id": root, "text": text.trim_end()})) {
            ctx.data_mut(|d| d.insert_temp(key, text));
            app.status(e);
        }
    }
}

/// Style Inspector: the paragraph and character levels at the caret, each with its style and the
/// direct formatting on top, and a button to clear each level.
fn inspector(app: &mut WordApp, ui: &mut Ui) {
    if header(ui, "Style Inspector") {
        let _ = app.run("styles.inspector", json!({"value": false}));
        return;
    }
    // Read-only, so call it directly: running the command every frame would pay for the command
    // machinery and consume per-command state (a pending `join_next_undo`) just to draw the pane.
    let r = doc4me_engine::cmd::inspector::inspect(&app.session);
    let t = Tokens::get(ui.ctx());
    let none = tl!("None").to_string();
    let para = &r["paragraph"];
    let chr = &r["character"];
    let pstyle = para["styleName"].as_str().unwrap_or("Normal").to_string();
    let cstyle = chr["styleName"].as_str().map(str::to_string);
    // Built-in style names show in the interface language; the document keeps the English ones.
    let shown = |id: &Value, name: &str| {
        id.as_str().and_then(|id| app.session.doc.styles.get(id)).map(crate::i18n::style_name).unwrap_or_else(|| name.to_string())
    };
    let pstyle_shown = shown(&para["style"], &pstyle);
    let cstyle_shown = cstyle.as_deref().map(|n| shown(&chr["style"], n));
    let pdirect = direct_list(&para["direct"]);
    let cdirect = direct_list(&chr["direct"]);
    let mut clear: Option<&str> = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        section(ui, &t, "Paragraph", |ui| {
            if level_row(ui, &t, "Style", &pstyle_shown, false, "Reset to Normal", pstyle == "Normal" && para["style"] == "Normal") {
                clear = Some("paragraphStyle");
            }
            let (txt, empty) = if pdirect.is_empty() { (none.clone(), true) } else { (pdirect.join(", "), false) };
            if level_row(ui, &t, "Direct formatting", &txt, empty, "Clear Paragraph Formatting", empty) {
                clear = Some("paragraphFormatting");
            }
        });
        ui.add_space(8.0);
        section(ui, &t, "Characters", |ui| {
            let (txt, empty) = match &cstyle_shown {
                Some(n) => (n.clone(), false),
                None => (none.clone(), true),
            };
            if level_row(ui, &t, "Style", &txt, empty, "Clear Character Style", empty) {
                clear = Some("characterStyle");
            }
            let (txt, empty) = if cdirect.is_empty() { (none.clone(), true) } else { (cdirect.join(", "), false) };
            if level_row(ui, &t, "Direct formatting", &txt, empty, "Clear Character Formatting", empty) {
                clear = Some("characterFormatting");
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button(tl!("Clear All")).on_hover_text(tl!("Clear All Formatting")).clicked() {
                let _ = app.run("format.clear", json!({}));
                app.canvas.want_focus = true;
            }
            if ui.button(tl!("Styles Pane")).clicked() {
                let _ = app.run("view.stylesPane", json!({"value": true}));
            }
        });
    });
    if let Some(level) = clear {
        let _ = app.run("styles.inspectorClear", json!({"level": level}));
        app.canvas.want_focus = true;
    }
}

/// A titled, bordered group in the inspector.
fn section(ui: &mut Ui, t: &Tokens, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.label(egui::RichText::new(tl!(title)).font(semibold(12.5)).color(t.text));
    ui.add_space(2.0);
    egui::Frame::NONE.fill(t.input).stroke(Stroke::new(1.0, t.border)).corner_radius(4).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
}

/// One level: a caption, its value, and a clear button (disabled when there's nothing to clear).
/// Returns true when the button was clicked.
fn level_row(ui: &mut Ui, t: &Tokens, caption: &str, value: &str, dim: bool, tip: &str, disabled: bool) -> bool {
    ui.label(egui::RichText::new(tl!(caption)).font(regular(11.0)).color(t.text_dim));
    let mut clicked = false;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 26.0).max(40.0);
        ui.allocate_ui(vec2(w, 18.0), |ui| {
            ui.set_width(w);
            let text = egui::RichText::new(value).font(regular(12.5)).color(if dim { t.text_disabled } else { t.text });
            ui.add(egui::Label::new(text).wrap());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(22.0, 20.0), egui::Sense::click());
            let enabled = !disabled;
            if enabled && resp.hovered() {
                ui.painter().rect_filled(r, 3.0, t.hover);
            }
            let c = if enabled { t.icon } else { t.text_disabled };
            crate::icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(r.center(), vec2(16.0, 16.0)),
                "clear",
                c,
                if enabled { t.accent } else { c },
            );
            crate::widgets::name_button(&resp, tl!(tip));
            let resp = resp.on_hover_text(tl!(tip));
            clicked = enabled && resp.clicked();
        });
    });
    ui.add_space(4.0);
    clicked
}

/// Readable descriptions of the inspector's `direct` entries (`[{"prop", "value"}]`).
fn direct_list(v: &Value) -> Vec<String> {
    v.as_array().map(|a| describe_props(a)).unwrap_or_default()
}

/// Each `{"prop", "value"}` of a list (the Style Inspector's, or a formatting change's) as text.
pub(crate) fn describe_props(list: &[Value]) -> Vec<String> {
    // A style's change holds its paragraph and character properties as lists of their own.
    let has = |key: &str| list.iter().any(|d| d["prop"].as_str() == Some(key));
    // Setting a point indent also zeroes the matching character-based one (to cancel an inherited
    // value): not something the user set, so it is left out next to its point indent.
    // The theme slot a font comes from goes with the font.
    let bookkeeping = |d: &&Value| {
        let point = match d["prop"].as_str() {
            Some("fontAsciiTheme" | "fontHansiTheme") => return has("font"),
            Some("fontEaTheme") => return has("fontEa"),
            Some("fontCsTheme") => return has("fontCs"),
            Some("indentLeftChars") => "indentLeft",
            Some("indentRightChars") => "indentRight",
            Some("indentFirstChars") => "indentFirst",
            _ => return false,
        };
        d["value"].as_f64() == Some(0.0) && has(point)
    };
    list.iter()
        .filter(|d| !bookkeeping(d))
        .flat_map(|d| {
            d["value"].as_array().filter(|_| matches!(d["prop"].as_str(), Some("para" | "chr"))).map_or(std::slice::from_ref(d), Vec::as_slice)
        })
        .take(64)
        .map(|d| describe(d["prop"].as_str().unwrap_or(""), &d["value"]))
        .collect()
}

/// The English label (the translation key) of a serialized character or paragraph property.
fn label_for(prop: &str) -> Option<&'static str> {
    Some(match prop {
        "font" => "Font",
        "fontCs" => "Complex-script font",
        "fontEa" => "East Asian font",
        "fontAsciiTheme" | "fontHansiTheme" | "fontEaTheme" | "fontCsTheme" => "Theme Fonts",
        "hintEa" => "East Asian font for shared characters",
        "symFont" => "Symbol font",
        "size" => "Size",
        "sizeCs" => "Complex-script size",
        "bold" => "Bold",
        "boldCs" => "Complex-script bold",
        "italic" => "Italic",
        "italicCs" => "Complex-script italic",
        "underline" => "Underline",
        "underlineColor" => "Underline color",
        "emphasis" => "Emphasis mark",
        "strike" => "Strikethrough",
        "doubleStrike" => "Double strikethrough",
        "color" => "Font color",
        "highlight" => "Highlight",
        "shading" => "Shading",
        "border" => "Character border",
        "vertAlign" => "Position",
        "caps" => "All caps",
        "smallCaps" => "Small caps",
        "hidden" => "Hidden",
        "webHidden" => "Hidden in web view",
        "snapToGrid" => "Snap to grid",
        "spacing" => "Character spacing",
        "scale" => "Scale",
        "position" => "Raised/lowered",
        "kern" => "Kerning for fonts",
        "ligatures" => "Ligatures",
        "outline" => "Outline",
        "shadow" => "Shadow",
        "emboss" => "Emboss",
        "engrave" => "Engrave",
        "textEffects" => "Text effects",
        "lang" => "Language",
        "langBidi" => "Complex-script language",
        "langEa" => "East Asian language",
        "noProof" => "Don't check spelling or grammar",
        "rtl" => "Right-to-left text",
        "cs" => "Complex script",
        "fitText" => "Fit Text",
        "eastAsian" => "East Asian typography",
        "link" | "linkInfo" => "Hyperlink",
        "breakClear" => "Text Wrapping",
        "align" => "Alignment",
        "textAlignment" => "Text alignment",
        "textDirection" => "Text direction",
        "indentLeft" => "Left indent",
        "indentRight" => "Right indent",
        "indentFirst" => "First line",
        "indentLeftChars" => "Left indent (characters)",
        "indentRightChars" => "Right indent (characters)",
        "indentFirstChars" => "First line (characters)",
        "spaceBefore" => "Space before",
        "spaceAfter" => "Space after",
        "spaceBeforeLines" => "Space before (lines)",
        "spaceAfterLines" => "Space after (lines)",
        "spaceBeforeAuto" => "Automatic space before",
        "spaceAfterAuto" => "Automatic space after",
        "lineSpacing" => "Line spacing",
        "contextualSpacing" => "Don't add space between paragraphs of the same style",
        "mirrorIndents" => "Mirror indents",
        "adjustRightIndent" => "Adjust right indent for document grid",
        "keepNext" => "Keep with next",
        "keepLines" => "Keep lines together",
        "pageBreakBefore" => "Page break before",
        "widowControl" => "Widow/Orphan control",
        "outlineLevel" => "Outline level",
        "numbering" => "Numbering",
        "listItem" => "List item level",
        "tabs" => "Tabs",
        "borders" => "Borders",
        "suppressHyphens" => "Don't hyphenate",
        "suppressLineNumbers" => "Suppress line numbers",
        "bidi" => "Right-to-left",
        "dropCap" => "Drop cap",
        "dropCapMargin" => "In margin",
        "dropCapDistance" => "Distance from text",
        "kinsoku" => "Kinsoku line breaking",
        "wordWrap" => "Break Latin words at line end",
        "overflowPunct" => "Hanging punctuation",
        "topLinePunct" => "Compress punctuation at line start",
        "autoSpaceDE" => "Space between East Asian and Latin text",
        "autoSpaceDN" => "Space between East Asian text and numbers",
        "frame" => "Frame",
        "style" => "Style",
        _ => return None,
    })
}

/// "Bold", "Not Italic", "Font: Arial", "Size: 14 pt"…
fn describe(prop: &str, v: &Value) -> String {
    let label = label_for(prop).unwrap_or(prop);
    let label = tl!(label);
    let pt = |x: f64| crate::i18n::fmt(tl!("{n} pt"), &[("n", &trim_num(x))]);
    let hex = |c: &Value| -> Option<String> {
        let a = c.as_array()?;
        let ch = |i: usize| a.get(i).and_then(Value::as_u64).unwrap_or(0).min(255);
        Some(format!("#{:02X}{:02X}{:02X}", ch(0), ch(1), ch(2)))
    };
    let value = match (prop, v) {
        (_, Value::Bool(true)) => return label.to_string(),
        (_, Value::Bool(false)) => return crate::i18n::fmt(tl!("Not {name}"), &[("name", label)]),
        ("scale", Value::Number(n)) => format!("{}%", trim_num(n.as_f64().unwrap_or(100.0))),
        ("outlineLevel", Value::Number(n)) => match n.as_u64().unwrap_or(9) {
            l @ 0..=8 => crate::i18n::fmt(tl!("Level {n}"), &[("n", &(l + 1).to_string())]),
            _ => tl!("Body Text").to_string(),
        },
        ("font" | "fontCs" | "fontEa" | "symFont" | "lang" | "langEa" | "langBidi" | "style" | "link", Value::String(s)) => {
            s.chars().take(64).collect()
        }
        ("fontAsciiTheme" | "fontHansiTheme" | "fontEaTheme" | "fontCsTheme", Value::String(s)) => {
            tl!(if s.starts_with("major") { "Headings" } else { "Body Text" }).to_string()
        }
        ("kern", Value::Number(n)) => match n.as_f64().unwrap_or(0.0) {
            x if x > 0.0 => crate::i18n::fmt(tl!("{n} pt and above"), &[("n", &trim_num(x))]),
            _ => tl!("Off").to_string(),
        },
        ("indentLeftChars" | "indentRightChars" | "indentFirstChars", Value::Number(n)) => {
            crate::i18n::fmt(tl!("{n} characters"), &[("n", &trim_num(n.as_f64().unwrap_or(0.0)))])
        }
        ("spaceBeforeLines" | "spaceAfterLines", Value::Number(n)) => {
            crate::i18n::fmt(tl!("{n} lines"), &[("n", &trim_num(n.as_f64().unwrap_or(0.0)))])
        }
        ("listItem", Value::Number(n)) => crate::i18n::fmt(tl!("Level {n}"), &[("n", &(n.as_u64().unwrap_or(0) + 1).to_string())]),
        ("emphasis", Value::String(s)) => tl!(match s.as_str() {
            "dot" => "Dot above",
            "comma" => "Comma above",
            "circle" => "Circle above",
            "underDot" => "Dot below",
            _ => "None",
        })
        .to_string(),
        ("dropCap", Value::Number(n)) => crate::i18n::fmt(tl!("{n} lines"), &[("n", &n.to_string())]),
        (_, Value::Number(n)) => pt(n.as_f64().unwrap_or(0.0)),
        ("align", Value::String(s)) => tl!(match s.as_str() {
            "center" => "Centered",
            "right" => "Right",
            "justify" => "Justified",
            "distribute" => "Distributed",
            "thaiDistribute" => "Thai Distributed",
            _ => "Left",
        })
        .to_string(),
        ("color", Value::String(_)) => tl!("Automatic").to_string(),
        ("color", Value::Object(o)) => o.get("Rgb").and_then(hex).unwrap_or_default(),
        (_, Value::Array(_)) if prop != "tabs" => hex(v).unwrap_or_default(),
        ("lineSpacing", Value::Object(o)) => {
            let x = o.get("value").and_then(Value::as_f64).unwrap_or(1.0);
            match o.get("rule").and_then(Value::as_str) {
                Some("atLeast") => crate::i18n::fmt(tl!("At least {n}"), &[("n", &pt(x))]),
                Some("exactly") => crate::i18n::fmt(tl!("Exactly {n}"), &[("n", &pt(x))]),
                _ => crate::i18n::fmt(tl!("{n} lines"), &[("n", &trim_num(x))]),
            }
        }
        (_, Value::String(s)) => tl!(&camel_words(s)).to_string(),
        _ => return label.to_string(),
    };
    format!("{label}: {value}")
}

/// `1.50` → `1.5`, `12.0` → `12`.
fn trim_num(x: f64) -> String {
    let s = format!("{:.2}", if x.is_finite() { x } else { 0.0 });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `dotDash` → `Dot dash` (enum values from the document model).
fn camel_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().take(64).enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod inspector_tests {
    use super::*;

    fn one(prop: &str, value: Value) -> String {
        describe(prop, &value)
    }

    #[test]
    fn properties_are_described_in_words() {
        assert_eq!(one("emphasis", json!("underDot")), "Emphasis mark: Dot below");
        assert_eq!(one("snapToGrid", json!(false)), "Not Snap to grid");
        assert_eq!(one("symFont", json!("wingDings")), "Symbol font: wingDings", "a font name is shown as it is");
        assert_eq!(one("langEa", json!("ja-JP")), "East Asian language: ja-JP");
        assert_eq!(one("kern", json!(12.0)), "Kerning for fonts: 12 pt and above");
        assert_eq!(one("indentLeftChars", json!(1.5)), "Left indent (characters): 1.5 characters");
        assert_eq!(one("spaceAfterLines", json!(0.5)), "Space after (lines): 0.5 lines");
        assert_eq!(one("fontCsTheme", json!("minorBidi")), "Theme Fonts: Body Text");
        let themed = [json!({"prop": "font", "value": "Tahoma"}), json!({"prop": "fontAsciiTheme", "value": "majorHAnsi"})];
        assert_eq!(describe_props(&themed), ["Font: Tahoma"], "the slot goes with its font");
        assert_eq!(describe_props(&themed[1..]), ["Theme Fonts: Headings"]);
        let list = |items: &[(&str, f64)]| describe_props(&items.iter().map(|(k, v)| json!({"prop": k, "value": v})).collect::<Vec<_>>());
        assert_eq!(list(&[("indentLeft", 36.0), ("indentLeftChars", 0.0)]).len(), 1);
        assert_eq!(list(&[("indentLeftChars", 0.0)]).len(), 1);
        assert_eq!(list(&[("indentRight", 36.0), ("indentLeftChars", 0.0)]).len(), 2);
    }

    /// Every property the model has shows under a label, not its raw key.
    #[test]
    fn every_shown_property_has_a_label() {
        let source = include_str!("../../doc/src/props.rs");
        for name in ["CharProps", "ParaProps"] {
            let body = source.split_once(&format!("pub struct {name} {{")).unwrap().1.split_once("\n}").unwrap().0;
            let mut renamed = None;
            let mut seen = 0;
            for line in body.lines().map(str::trim) {
                if let Some((_, r)) = line.split_once("rename = \"") {
                    renamed = r.split_once('"').map(|r| r.0.to_string());
                }
                let Some(field) = line.strip_prefix("pub ").and_then(|l| l.split_once(':')).map(|l| l.0) else { continue };
                let mut words = field.split('_');
                let camel = words.next().unwrap().to_string() + &words.map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>();
                let key = renamed.take().unwrap_or(camel);
                seen += 1;
                // Tracked-change bookkeeping is never listed as a property.
                assert!(matches!(&*key, "ins" | "del" | "fmtChange" | "numChange") || label_for(&key).is_some(), "{name}.{key}");
            }
            assert!(seen > 30);
        }
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn long_headings_truncate_without_stretching_navigation() {
        let text = "An extremely long heading with words that must stay inside the navigation pane ".repeat(20);
        for (width, level) in [(260.0, 0), (180.0, 5)] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 600.0));
            let mut panel_rect = egui::Rect::NOTHING;
            let mut heading_rect = egui::Rect::NOTHING;
            let output = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                let result = egui::Panel::left("navigation_test")
                    .default_size(width)
                    .resizable(true)
                    .show(ui, |ui| egui::ScrollArea::vertical().show(ui, |ui| nav_heading(ui, level, &text, true)).inner);
                panel_rect = result.response.rect;
                heading_rect = result.inner.rect;
            });

            assert!(panel_rect.width() < width + 20.0, "long heading expanded the {width}px pane to {panel_rect:?}");
            assert!(heading_rect.max.x <= panel_rect.max.x, "heading escaped pane: {heading_rect:?} / {panel_rect:?}");
            assert!(
                output.shapes.iter().any(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        t.galley.elided && t.galley.rows.last().is_some_and(|r| r.row.glyphs.last().is_some_and(|g| g.chr == '…'))
                    }
                    _ => false,
                }),
                "long heading must render a trailing ellipsis at {width}px"
            );
            output.drop_without_applying_deltas();
        }
    }

    /// Review › Reviewing Pane lists the tracked changes and comments; Accept there accepts one;
    /// Alt+Shift+C closes the pane.
    #[test]
    fn reviewing_pane_lists_and_accepts_changes() {
        use egui_kittest::kittest::Queryable;
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Kept. ")), Default::default());
        a.run("caret.docEnd", json!({})).unwrap();
        a.run("review.trackChanges", json!({"value": true})).unwrap();
        a.run("text.insert", json!({"text": "Tracked words"})).unwrap();
        a.run("view.reviewingPane", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(3);
        h.get_by_label("1 revisions");
        h.get_by_label("Tracked words");
        h.get_by_label("Accept").click();
        h.run_steps(3);
        assert_eq!(h.state_mut().session.run("review.changes", &json!({})).unwrap(), json!([]));
        h.get_by_label("No revisions");
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "Kept. Tracked words");
        h.state_mut().run("view.closeReviewingPane", json!({})).unwrap();
        h.run_steps(2);
        assert!(h.query_by_label("No revisions").is_none(), "closed");
    }

    #[test]
    fn a_refused_comment_edit_keeps_what_was_typed() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Some text")), Default::default());
        a.run("select.all", json!({})).unwrap();
        a.run("review.newComment", json!({"text": "Original"})).unwrap();
        let id = *a.session.doc.comments.keys().next().unwrap();
        a.run("review.restrict", json!({"mode": "readOnly"})).unwrap();
        let ctx = egui::Context::default();
        let key = edit_key(a.session.document_id(), id);
        ctx.data_mut(|d| d.insert_temp(key, "Typed".to_string()));
        commit_comment(&mut a, &ctx, id);
        assert_eq!(ctx.data(|d| d.get_temp::<String>(key)).as_deref(), Some("Typed"));
        let reply = reply_key(a.session.document_id(), id);
        ctx.data_mut(|d| d.insert_temp(reply, "Answer".to_string()));
        commit_reply(&mut a, &ctx, id);
        assert_eq!(ctx.data(|d| d.get_temp::<String>(reply)).as_deref(), Some("Answer"));
        a.run("review.restrict", json!({"stop": true})).unwrap();
        commit_comment(&mut a, &ctx, id);
        assert!(ctx.data(|d| d.get_temp::<String>(key)).is_none());
        let part = a.session.doc.comments[&id].part;
        assert_eq!(a.session.doc.plain_text(StoryRef::Part(part)), "Typed");
    }

    /// Escape puts a comment's text back, Ctrl+Enter writes it, and a resolved one is read-only.
    #[test]
    fn a_comment_edit_is_written_or_dropped_and_a_resolved_one_is_locked() {
        use egui_kittest::kittest::Queryable;
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Alpha one.")), Default::default());
        a.run("select.text", json!({"text": "Alpha"})).unwrap();
        a.run("review.newComment", json!({"text": "Parent"})).unwrap();
        a.run("view.commentsPane", json!({"value": true})).unwrap();
        let (id, part) = a.session.doc.comments.iter().map(|(id, c)| (*id, c.part)).next().unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                comment_editor(app, ui, id, None, false);
            },
            a,
        );
        h.run_steps(2);
        let edit = |h: &mut egui_kittest::Harness<'_, WordApp>, typed: &str, key: egui::Key, modifiers: egui::Modifiers| {
            h.get_by_role(egui::accesskit::Role::MultilineTextInput).focus();
            h.run_steps(2);
            h.event(egui::Event::Text(typed.into()));
            h.run_steps(2);
            for pressed in [true, false] {
                h.event(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            }
            h.run_steps(3);
            h.state().session.doc.plain_text(StoryRef::Part(part)).trim_end().to_string()
        };
        assert_eq!(edit(&mut h, "zzz", egui::Key::Escape, egui::Modifiers::NONE), "Parent");
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        let written = edit(&mut h, "!", egui::Key::Enter, ctrl);
        assert!(written.contains('!') && !written.contains("zzz") && !written.contains('\n'), "{written}");
        h.state_mut().run("review.resolveComment", json!({"id": id})).unwrap();
        h.run_steps(2);
        assert_eq!(edit(&mut h, "?", egui::Key::Enter, ctrl), written);
    }

    /// Enter starts a new line in a reply; Ctrl+Enter posts it once and leaves the body alone. A
    /// middle click on a style applies nothing.
    #[test]
    fn a_reply_is_sent_with_ctrl_enter_and_a_middle_click_applies_no_style() {
        use egui_kittest::kittest::Queryable;
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Alpha one.")), Default::default());
        a.run("select.text", json!({"text": "Alpha"})).unwrap();
        a.run("review.newComment", json!({"text": "Parent."})).unwrap();
        a.run("view.commentsPane", json!({"value": true})).unwrap();
        let id = a.session.doc.comments.keys().next().copied().unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(3);
        h.get_by_label("Reply").click();
        h.run_steps(4);
        let key = |h: &mut egui_kittest::Harness<'_, WordApp>, modifiers| {
            for pressed in [true, false] {
                h.event(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers });
            }
            h.run_steps(3);
        };
        h.event(egui::Event::Text("one".into()));
        h.run_steps(2);
        key(&mut h, egui::Modifiers::NONE);
        h.event(egui::Event::Text("two".into()));
        h.run_steps(2);
        assert_eq!(h.state().session.doc.comments.len(), 1, "still a draft");
        key(&mut h, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
        h.run_steps(3);
        let doc = &h.state().session.doc;
        let replies: Vec<_> = doc.comments.values().filter(|c| c.parent == Some(id)).collect();
        assert_eq!(replies.len(), 1, "posted once");
        assert_eq!(doc.plain_text(doc4me_doc::StoryRef::Part(replies[0].part)).lines().collect::<Vec<_>>(), ["one", "two"]);
        assert_eq!(doc.plain_text(doc4me_doc::StoryRef::Body), "Alpha one.");

        h.state_mut().run("view.commentsPane", json!({"value": false})).unwrap();
        h.state_mut().run("view.stylesPane", json!({"value": true})).unwrap();
        h.run_steps(3);
        let undo = h.state().session.undo_depth();
        let over = h.get_by_label("Manage Styles…").rect().center() - vec2(0.0, 150.0);
        h.event(egui::Event::PointerMoved(over));
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: over, button: egui::PointerButton::Middle, pressed, modifiers: Default::default() });
            h.run_steps(1);
        }
        assert_eq!(h.state().session.undo_depth(), undo, "a middle click changes nothing");
    }
}

#[cfg(test)]
#[path = "window_tests/panes.rs"]
mod window_panes;

#[cfg(test)]
#[path = "window_tests/panes_inspector.rs"]
mod window_panes_inspector;
