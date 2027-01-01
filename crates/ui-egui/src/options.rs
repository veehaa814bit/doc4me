//! File › Options (#485): a list of panes on the left (General, Display, Proofing, Save,
//! Language, Accessibility, Advanced, Agents), the chosen pane's settings on the right. Only
//! settings Doc4Me carries out are shown. Each pane is one function below, so a new setting
//! goes into its pane's function. Settings agents can change too go through `file.options`; the
//! rest live in [`crate::UiState`] (saved in `ui.json`).

use crate::widgets::SteadyPick as _;
use std::cell::Cell;

use doc4me_engine::cmd::options::{MAX_WORD_CHARS, PANES};
use doc4me_geom::Unit;
use egui::{RichText, Ui, vec2};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::WordApp;
use crate::theme::{Tokens, semibold};

thread_local! {
    // The unit dialogs and the ribbon show lengths in: File › Options › Advanced, copied from the
    // session each frame so dialog code without the app can read it.
    static UNIT: Cell<Unit> = const { Cell::new(Unit::Inches) };
    static DECIMAL: Cell<char> = const { Cell::new('.') };
}

/// The unit lengths are shown in (File › Options › Advanced › Measurement units).
pub fn unit() -> Unit {
    UNIT.get()
}

/// The decimal separator measurement fields use for display.
pub fn decimal() -> char {
    DECIMAL.get()
}

/// A number as text with the region's decimal separator.
pub(crate) fn localized(number: &str) -> String {
    if decimal() == '.' { number.to_string() } else { number.replace('.', &decimal().to_string()) }
}

/// A length in the selected unit and region's decimal format.
pub fn length(pt: f32) -> String {
    length_in(unit(), pt)
}

/// A length in `unit`, with the region's decimal separator and the unit as the interface's
/// language writes it.
pub fn length_in(unit: Unit, pt: f32) -> String {
    let text = unit.format_with(pt, decimal());
    text.strip_suffix(unit.suffix()).map_or(text.clone(), |number| format!("{number}{}", suffix(unit)))
}

/// What a length in `unit` ends with, as the interface's language writes it (` см` in Russian).
/// Inches are `"` everywhere.
pub fn suffix(unit: Unit) -> String {
    abbreviation(unit).map_or(unit.suffix().to_string(), |name| format!(" {name}"))
}

fn abbreviation(unit: Unit) -> Option<&'static str> {
    Some(match unit {
        Unit::Inches => return None,
        Unit::Centimeters => tl!("cm"),
        Unit::Millimeters => tl!("mm"),
        Unit::Points => tl!("pt"),
        Unit::Picas => tl!("pi"),
    })
}

/// What a notch of the wheel changes a length by, in `unit`.
pub fn step(unit: Unit) -> f64 {
    match unit {
        Unit::Inches | Unit::Centimeters => 0.1,
        Unit::Picas => 0.5,
        Unit::Millimeters | Unit::Points => 1.0,
    }
}

/// Add the selected measurement unit and regional decimal separator to a length field.
pub trait MeasureExt: Sized {
    fn measure(self, unit: Unit) -> Self;
    fn measure_blank(self, unit: Unit) -> Self;
}

impl MeasureExt for crate::numfield::NumField<'_> {
    fn measure(self, unit: Unit) -> Self {
        let sep = decimal();
        self.suffix(suffix(unit))
            .custom_formatter(move |n, decimals| {
                let s = egui::emath::format_with_decimals_in_range(n, decimals);
                if sep == '.' { s } else { s.replace('.', &sep.to_string()) }
            })
            .custom_parser(move |text| parse_length(text, unit))
    }

    fn measure_blank(self, unit: Unit) -> Self {
        self.custom_formatter(|_, _| String::new()).custom_parser(move |text| parse_length(text, unit))
    }
}

impl MeasureExt for egui::DragValue<'_> {
    fn measure(self, unit: Unit) -> Self {
        let sep = decimal();
        // What the field shows, which is rounded: left as it is, it doesn't change the value.
        let shown = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let showing = shown.clone();
        self.suffix(suffix(unit))
            .custom_formatter(move |n, decimals| {
                let s = egui::emath::format_with_decimals_in_range(n, decimals);
                let s = if sep == '.' { s } else { s.replace('.', &sep.to_string()) };
                if let Ok(mut now) = showing.try_borrow_mut() {
                    now.clone_from(&s);
                }
                s
            })
            .custom_parser(move |text| {
                let kept = shown.try_borrow().is_ok_and(|now| text.trim() == *now);
                if kept { None } else { parse_length(text, unit) }
            })
    }

    fn measure_blank(self, unit: Unit) -> Self {
        self.custom_formatter(|_, _| String::new()).custom_parser(move |text| parse_length(text, unit))
    }
}

/// A typed length in `unit`, in any unit, by its English name or as the interface's language
/// writes it.
pub(crate) fn parse_length(text: &str, unit: Unit) -> Option<f64> {
    let mut text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    for (known, _) in UNITS {
        let Some(name) = abbreviation(known) else { continue };
        let name: String = name.chars().filter(|c| !c.is_whitespace()).collect();
        if let Some(number) = text.strip_suffix(name.as_str()).filter(|_| !name.is_ascii()) {
            text = format!("{number}{}", known.suffix().trim());
            break;
        }
    }
    doc4me_geom::parse_measure(&text, unit).map(|pt| f64::from(pt / unit.pt_per_unit()))
}

/// Copy the session's settings the UI reads without the app.
pub(crate) fn sync(app: &WordApp) {
    UNIT.set(app.session.units());
    DECIMAL.set(app.session.region().decimal());
}

const REGIONS: [&str; 16] =
    ["en-US", "en-CA", "en-GB", "en-AU", "en-IN", "es-MX", "es-ES", "pt-BR", "fr-FR", "de-DE", "it-IT", "pl-PL", "ru-RU", "ja-JP", "zh-CN", "ko-KR"];

/// The units offered, with their names.
pub const UNITS: [(Unit, &str); 5] = [
    (Unit::Inches, "Inches"),
    (Unit::Centimeters, "Centimeters"),
    (Unit::Millimeters, "Millimeters"),
    (Unit::Points, "Points"),
    (Unit::Picas, "Picas"),
];

/// The pane names, in [`PANES`] order.
pub(crate) fn pane_label(id: &str) -> &'static str {
    match id {
        "display" => "Display",
        "proofing" => "Proofing",
        "save" => "Save",
        "typography" => "Typography",
        "language" => "Language",
        "accessibility" => "Accessibility",
        "advanced" => "Advanced",
        "trustCenter" => "Trust Center",
        "agents" => "Agents",
        _ => "General",
    }
}

/// The Options page.
pub fn page(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let current = if PANES.contains(&app.ui.options_pane.as_str()) { app.ui.options_pane.clone() } else { "general".to_string() };
    let query = ui
        .horizontal(|ui| {
            ui.label(RichText::new(tl!("Options")).font(semibold(26.0)));
            ui.add_space(24.0);
            crate::options_search::field(ui, &current)
        })
        .inner;
    ui.add_space(16.0);
    crate::rtl::horizontal_top(ui, |ui| {
        crate::rtl::vertical(ui, |ui| {
            ui.set_width(170.0);
            for id in PANES {
                let label = tl!(pane_label(id));
                let active = current == id;
                let (r, resp) = ui.allocate_exact_size(vec2(170.0, 30.0), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
                if active {
                    ui.painter().rect_filled(r, 4.0, t.checked);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 4.0, t.hover);
                }
                let font = if active { semibold(14.0) } else { crate::theme::regular(14.0) };
                ui.painter().text(
                    crate::rtl::flip_pos(r, egui::pos2(r.min.x + 12.0, r.center().y)),
                    crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                    label,
                    font,
                    t.text,
                );
                if resp.clicked() {
                    crate::options_search::clear(ui.ctx());
                    app.ui.options_pane = id.to_string();
                }
            }
        });
        ui.add_space(12.0);
        let (line, _) = ui.allocate_exact_size(vec2(1.0, 420.0), egui::Sense::hover());
        ui.painter().rect_filled(line, 0.0, t.border);
        ui.add_space(20.0);
        crate::rtl::vertical(ui, |ui| {
            ui.set_max_width(640.0);
            if !query.trim().is_empty() {
                crate::options_search::results(app, ui, &query);
                return;
            }
            match current.as_str() {
                "display" => display(app, ui),
                "proofing" => proofing(app, ui),
                "save" => save(app, ui),
                "typography" => typography(app, ui),
                "language" => language(app, ui),
                "accessibility" => accessibility(app, ui),
                "advanced" => advanced(app, ui),
                "trustCenter" => trust_center(app, ui),
                "agents" => agents(app, ui),
                _ => general(app, ui),
            }
        });
    });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    let shown = ui.label(RichText::new(tl!(title)).font(semibold(15.0)));
    crate::options_search::drawn(ui, title, &shown);
    ui.add_space(2.0);
}

pub(crate) fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(tl!(text)).small().weak());
}

/// Change settings through `file.options` (the command agents use).
fn set(app: &mut WordApp, params: Value) {
    if let Err(e) = app.run("file.options", params) {
        app.status(e);
    }
}

/// A checkbox for a `file.options` on/off setting.
fn flag(app: &mut WordApp, ui: &mut Ui, label: &str, key: &str, value: bool) {
    let mut v = value;
    if ui.checkbox(&mut v, tl!(label)).changed() {
        set(app, json!({ key: v }));
    }
}

fn general(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Interface");
    theme_picker(app, ui);
    band_motif_picker(app, ui);
    pointer_picker(app, ui);
    interface_size_picker(app, ui);
    let paper = app.session.prefs.screen_paper.clone();
    screen_choice(app, ui, "Screen paper color:", "view.paperColor", &crate::ribbon::SCREEN_PAPERS, paper.as_deref())
        .on_hover_text(tl!("Screen only. Printing and exports keep the document's colours."));
    let smoothing = app.session.prefs.screen_text_smoothing.clone();
    screen_choice(app, ui, "Screen text smoothing:", "view.textSmoothing", &crate::ribbon::TEXT_SMOOTHING, smoothing.as_deref()).on_hover_text(tl!(
        "Screen only. Subpixel smoothing makes the edges of page text finer sideways, with faint colour in them, and takes longer to draw."
    ));
    ui.checkbox(&mut app.ui.mini_toolbar, tl!("Show the mini toolbar when text is selected"));
    ui.checkbox(&mut app.ui.font_download_notice, tl!("Tell me where to get a document's missing fonts"));
    let mut dark_page = app.session.view.dark_mode;
    if ui
        .checkbox(&mut dark_page, tl!("Dark page (white text on black)"))
        .on_hover_text(tl!("Show documents with their colours inverted, like View › Switch Modes. Saving, printing and PDFs are unchanged."))
        .changed()
    {
        let _ = app.run("view.darkMode", json!({"value": dark_page}));
    }
    let mut text_boundaries = app.session.view.text_boundaries;
    if ui.checkbox(&mut text_boundaries, tl!("Text boundaries around the page text")).changed() {
        let _ = app.run("view.textBoundaries", json!({"value": text_boundaries}));
    }
    default_app_button(app, ui);
    let mut start = app.ui.start_screen;
    if ui.checkbox(&mut start, tl!("Show File › Home when Doc4Me starts")).changed() {
        let _ = app.run("ui.startScreen", json!({"value": start}));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut one = app.ui.one_window_per_file;
        if ui.checkbox(&mut one, tl!("Open each file in one window only")).changed() {
            let _ = app.run("ui.oneWindowPerFile", json!({"value": one}));
        }
    }
    if crate::updates::available(app) {
        ui.add_space(8.0);
        section(ui, "Start-up");
        let mut check = app.ui.check_updates;
        if ui
            .checkbox(&mut check, tl!("Check for updates when Doc4Me starts"))
            .on_hover_text(tl!(
                "Once a day, Doc4Me asks GitHub whether a newer version has been released, then offers its download page. Only the request is sent."
            ))
            .changed()
        {
            let _ = app.run("ui.checkUpdates", json!({"value": check}));
        }
    }
    ui.add_space(8.0);
    section(ui, "Personalize");
    crate::rtl::Grid::new("options_user").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("User name:"));
        // Protection lets people into parts of the document by this name.
        let free = !doc4me_engine::cmd::protect::enforced(&app.session.doc);
        let mut n = app.session.author.clone();
        let field = crate::widgets::text_line(&mut n).desired_width(260.0).char_limit(doc4me_engine::cmd::file::MAX_AUTHOR_CHARS);
        let field = ui.add_enabled(free, field).on_disabled_hover_text(tl!("Stop Protection"));
        crate::widgets::name_field(&field, tl!("User name:"));
        if field.changed() {
            app.session.author = n.chars().filter(|c| !c.is_control()).collect();
        }
        ui.end_row();
        ui.label(tl!("Initials:"));
        let mut i = app.session.initials.clone();
        let hint = app.session.user_initials();
        let limit = doc4me_engine::cmd::options::MAX_INITIALS_CHARS;
        let field = ui.add(crate::widgets::text_line(&mut i).desired_width(80.0).char_limit(limit).hint_text(hint));
        if field.changed() {
            set(app, json!({"initials": i}));
        }
        ui.end_row();
    });
    note(ui, "New comments and tracked changes are recorded under this name and these initials.");
    ui.add_space(8.0);
    section(ui, "When creating new documents");
    new_document_font(app, ui);
}

const DEFAULT_FONT_SIZES: [f32; 17] = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 36.0, 48.0, 72.0];

fn new_document_font(app: &mut WordApp, ui: &mut Ui) {
    let (font, size) = doc4me_engine::cmd::options::new_document_font(&app.session);
    let chosen = {
        let (font, size) = app.session.prefs.user_default_font();
        font.is_some() || size.is_some()
    };
    let families = app.previews.families();
    let shown = |value: f32| if value.fract() == 0.0 { format!("{}", value as i32) } else { format!("{value}") };
    crate::rtl::Grid::new("options_new_document_font").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Default font:"));
        egui::ComboBox::from_id_salt("options_default_font").selected_text(&font).width(220.0).height(320.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for family in &families {
                    if ui.pick_label(family.eq_ignore_ascii_case(&font), family).clicked() {
                        set(app, json!({"defaultFont": family}));
                    }
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("Font size:"));
        egui::ComboBox::from_id_salt("options_default_font_size").selected_text(shown(size)).width(80.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for value in DEFAULT_FONT_SIZES {
                    if ui.pick_label(value == size, shown(value)).clicked() {
                        set(app, json!({"defaultFontSize": value}));
                    }
                }
            }),
        );
        ui.end_row();
    });
    if chosen && ui.button(tl!("Use Doc4Me's default font")).clicked() {
        set(app, json!({"defaultFont": "auto", "defaultFontSize": "auto"}));
    }
    // Everything Set As Default saved, once the question under the button is answered.
    if app.session.normal_store.is_some() {
        let reset = ui.menu_button(
            tl!("Reset"),
            crate::rtl::inside(|ui| {
                note(ui, "Applies to new blank documents. Open documents and templates keep their own fonts.");
                let yes = ui.button(tl!("Reset")).clicked();
                if yes {
                    ui.close();
                }
                yes
            }),
        );
        if reset.inner == Some(true)
            && let Err(e) = app.run("defaults.reset", json!({}))
        {
            app.status(e);
        }
    }
    note(ui, "Applies to new blank documents. Open documents and templates keep their own fonts.");
}

/// Change the document's typography through `file.typography` (an undoable document setting).
fn set_typography(app: &mut WordApp, params: Value) {
    if let Err(e) = app.run("file.typography", params) {
        app.status(e);
    }
}

/// Typography (East Asian text): the document's character spacing control and its first and
/// last characters. A custom list is applied when its box loses focus.
fn typography(app: &mut WordApp, ui: &mut Ui) {
    let v = doc4me_engine::cmd::typography::state(&app.session);
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    section(ui, "Character spacing control");
    let spacing = text("charSpacing");
    for (k, l) in [
        ("doNotCompress", "Don't compress"),
        ("compressPunctuation", "Compress punctuation only"),
        ("compressPunctuationAndJapaneseKana", "Compress punctuation and Japanese kana"),
    ] {
        if ui.radio(spacing == k, tl!(l)).clicked() && spacing != k {
            set_typography(app, json!({"charSpacing": k}));
        }
    }
    ui.add_space(8.0);
    section(ui, "First and last characters");
    let level = text("kinsoku");
    ui.horizontal(|ui| {
        for (k, l) in [("standard", "Standard"), ("strict", "Strict"), ("custom", "Custom")] {
            if ui.radio(level == k, tl!(l)).clicked() && level != k {
                set_typography(app, json!({"kinsoku": k}));
            }
        }
    });
    let custom = level == "custom";
    crate::rtl::Grid::new("options_kinsoku").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        for (label, key) in [("Cannot start a line:", "noLineStart"), ("Cannot end a line:", "noLineEnd")] {
            ui.label(tl!(label));
            let current = text(key);
            let id = ui.scope_id().with(("kinsoku_list", key));
            let mut buf: String = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| current.clone());
            let resp = ui.add_enabled(custom, crate::widgets::text_line(&mut buf).desired_width(320.0).char_limit(doc4me_doc::MAX_KINSOKU_CHARS));
            if resp.lost_focus() && buf != current && !crate::widgets::escaped(ui.ctx()) {
                set_typography(app, json!({ key: buf.clone() }));
            }
            // Away from the box it shows the list in effect again.
            if !resp.has_focus() && !resp.lost_focus() {
                buf = current;
            }
            ui.data_mut(|d| d.insert_temp(id, buf));
            ui.end_row();
        }
    });
}

fn display(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Formatting marks");
    note(ui, "These marks show even when Show/Hide ¶ is off.");
    let m = app.session.prefs.marks;
    for (label, key, on) in [
        ("Tab characters", "tabs", m.tabs),
        ("Spaces", "spaces", m.spaces),
        ("Paragraph marks", "paragraphs", m.paragraphs),
        ("Hidden text", "hidden", m.hidden),
    ] {
        let mut v = on;
        if ui.checkbox(&mut v, tl!(label)).changed() {
            set(app, json!({"marks": { key: v }}));
        }
    }
    let mut marks = app.session.view.marks;
    if ui.checkbox(&mut marks, tl!("Show all formatting marks")).changed() {
        let _ = app.run("view.marks", json!({"value": marks}));
    }
    ui.add_space(8.0);
    section(ui, "Page display");
    let mut ruler = app.session.view.ruler;
    if ui.checkbox(&mut ruler, tl!("Show rulers")).changed() {
        let _ = app.run("view.ruler", json!({"value": ruler}));
    }
    ui.indent("which_rulers", |ui| {
        let v = &app.session.view;
        let (h, vert) = (v.ruler && v.ruler_horizontal, v.ruler && v.ruler_vertical);
        for (label, on, id) in [("Horizontal Ruler", h, "view.rulerHorizontal"), ("Vertical Ruler", vert, "view.rulerVertical")] {
            let mut on = on;
            if ui.checkbox(&mut on, tl!(label)).changed() {
                let _ = app.run(id, json!({"value": on}));
            }
        }
    });
    let mut markers = app.ui.comment_markers;
    if ui.checkbox(&mut markers, tl!("Show comments as markers when the page and the comments don't fit side by side")).changed() {
        let _ = app.run("ui.commentMarkers", json!({"value": markers}));
    }
    numeral_picker(app, ui);
    default_zoom_picker(app, ui);
    ui.add_space(8.0);
    section(ui, "Printing");
    ui.checkbox(&mut app.ui.print_backgrounds, tl!("Print the page color"));
    ui.checkbox(&mut app.ui.update_fields_before_print, tl!("Update fields before printing"));
}

/// The zoom new and opened documents start at, and whether it wins over the one a document saved.
fn default_zoom_picker(app: &mut WordApp, ui: &mut Ui) {
    use doc4me_doc::ZoomFit;
    let zoom = app.session.prefs.default_zoom;
    let fits =
        [(ZoomFit::OnePage, "onePage", "One Page"), (ZoomFit::PageWidth, "pageWidth", "Page Width"), (ZoomFit::TextWidth, "textWidth", "Text Width")];
    let shown = match zoom {
        None => tl!("Use document zoom").to_string(),
        Some(z) => match z.fit {
            Some(fit) => fits.iter().find(|f| f.0 == fit).map(|f| tl!(f.2).to_string()).unwrap_or_default(),
            None => format!("{}%", z.percent),
        },
    };
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Default document zoom:"));
        egui::ComboBox::from_id_salt("default_zoom")
            .selected_text(shown)
            .width(170.0)
            .show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    if ui.pick_label(zoom.is_none(), tl!("Use document zoom")).clicked() {
                        set(app, json!({"defaultZoom": "document"}));
                    }
                    for (fit, id, name) in fits {
                        if ui.pick_label(zoom.is_some_and(|z| z.fit == Some(fit)), tl!(name)).clicked() {
                            set(app, json!({"defaultZoom": id}));
                        }
                    }
                    for percent in [75_u32, 90, 100, 125, 150, 200] {
                        if ui.pick_label(zoom.is_some_and(|z| z.fit.is_none() && z.percent == percent), format!("{percent}%")).clicked() {
                            set(app, json!({"defaultZoom": percent}));
                        }
                    }
                }),
            )
            .response
            .labelled_by(label.id);
        if let Some(z) = zoom.filter(|z| z.fit.is_none()) {
            let mut percent = z.percent;
            if ui.add(crate::numfield::NumField::new(&mut percent).range(10..=500).suffix("%")).changed() {
                set(app, json!({"defaultZoom": percent}));
            }
        }
    });
    ui.add_enabled_ui(zoom.is_some(), |ui| {
        flag(app, ui, "Override zoom saved in documents", "overrideDocumentZoom", app.session.prefs.override_document_zoom);
    });
    note(ui, "Applies to new and opened documents. Saved document zoom takes priority unless you override it.");
}

fn proofing(app: &mut WordApp, ui: &mut Ui) {
    // #476 (AutoCorrect Options…) goes here, at the top.
    section(ui, "Spelling");
    let pr = app.session.prefs.clone();
    flag(app, ui, "Ignore words in capitals", "ignoreUppercase", pr.ignore_uppercase);
    flag(app, ui, "Ignore words with numbers", "ignoreNumbers", pr.ignore_numbers);
    flag(app, ui, "Ignore web and file addresses", "ignoreInternet", pr.ignore_internet);
    ui.add_space(8.0);
    section(ui, "As you type");
    let spelling = app.session.view.proofing;
    flag(app, ui, "Check spelling as you type", "checkSpelling", spelling);
    ui.add_enabled_ui(app.session.view.proofing, |ui| flag(app, ui, "Mark grammar errors as you type", "markGrammar", pr.mark_grammar));
    ui.horizontal(|ui| {
        ui.label(tl!("Writing Style: Grammar"));
        if ui.button(tl!("Settings…")).clicked() {
            let _ = app.run("ui.dialog", json!({"name": "grammarSettings"}));
        }
    });
    // What this document alone shows, saved with it.
    ui.add_space(8.0);
    ui.label(RichText::new(app.title_stem()).font(semibold(13.0)));
    let hidden = (app.session.doc.settings.hide_spelling_errors, app.session.doc.settings.hide_grammar_errors);
    for (label, key, hide) in [("Check spelling as you type", "spelling", hidden.0), ("Mark grammar errors as you type", "grammar", hidden.1)] {
        let mut show = !hide;
        // Its own id: the same words name the setting for every document above.
        ui.push_id(("this_document", key), |ui| {
            if ui.checkbox(&mut show, tl!(label)).changed()
                && let Err(e) = app.run("review.hideErrors", json!({key: !show}))
            {
                app.status(e);
            }
        });
    }
    ui.add_space(8.0);
    section(ui, "Custom dictionary");
    custom_dictionary(app, ui);
    ui.add_space(8.0);
    section(ui, "Dictionaries");
    dictionaries(app, ui);
}

/// The custom dictionary: the words Add to Dictionary kept, each with a Remove button, and a
/// field to add one.
fn custom_dictionary(app: &mut WordApp, ui: &mut Ui) {
    let words = doc4me_engine::proof::user_dictionary();
    if words.is_empty() {
        note(ui, "No words yet. Add to Dictionary on a misspelled word puts it here.");
    }
    egui::ScrollArea::vertical().id_salt("options_dictionary").max_height(180.0).show(ui, |ui| {
        for w in &words {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(220.0, 20.0), crate::rtl::along(ui, egui::Align::Center), |ui| {
                    ui.set_min_width(220.0);
                    ui.add(egui::Label::new(w.as_str()).truncate());
                });
                if ui.small_button(tl!("Remove")).clicked() {
                    set(app, json!({"removeWords": [w]}));
                }
            });
        }
    });
    let id = egui::Id::unique("options_dictionary_new");
    let mut word = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let r = ui.add(crate::widgets::text_line(&mut word).desired_width(220.0).char_limit(MAX_WORD_CHARS).hint_text(tl!("New word")));
        crate::widgets::name_field(&r, tl!("New word"));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let w = word.trim().to_string();
        let ok = !w.is_empty() && !w.chars().any(char::is_whitespace);
        if (ui.add_enabled(ok, egui::Button::new(tl!("Add"))).clicked() || (enter && ok)) && app.run("file.options", json!({"addWords": [w]})).is_ok()
        {
            word.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, word));
    ui.add_space(4.0);
    let saved = app.session.prefs.custom_dictionary.clone().unwrap_or_default();
    path_setting(app, ui, "Dictionary file:", "Not set: kept with the settings", "customDictionary", &saved);
    note(ui, "A text file with one word per line, such as CUSTOM.DIC, that other programs can share.");
}

/// A file or folder setting that is typed: Enter or Apply saves it, not each key, which would pass
/// through shorter names that exist too. Leaving the page, or a change of the setting from
/// elsewhere, drops what was typed and not applied.
fn path_setting(app: &mut WordApp, ui: &mut Ui, label: &str, hint: &str, key: &str, saved: &str) {
    #[derive(Clone, Default)]
    struct Draft {
        text: String,
        saved: String,
        pass: u64,
    }
    let id = egui::Id::unique(("options_path", key));
    let pass = ui.ctx().cumulative_pass_nr();
    let draft: Option<Draft> = ui.data(|d| d.get_temp(id));
    let mut text = draft.filter(|d| d.saved == saved && pass.saturating_sub(d.pass) <= 2).map_or_else(|| saved.to_string(), |d| d.text);
    let name = ui.label(tl!(label)).id;
    let mut apply = None;
    ui.horizontal(|ui| {
        let field = ui.add(crate::widgets::text_line(&mut text).desired_width(320.0).hint_text(tl!(hint))).labelled_by(name);
        crate::widgets::name_field(&field, tl!(label));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let changed = text.trim() != saved;
        if ui.add_enabled(changed, egui::Button::new(tl!("Apply"))).clicked() || (enter && changed) {
            apply = Some(if text.trim().is_empty() { "auto".to_string() } else { text.trim().to_string() });
        }
        if ui.add_enabled(!saved.is_empty(), egui::Button::new(tl!("Clear"))).clicked() {
            apply = Some("auto".into());
        }
    });
    // A refused path stays in the box to be put right.
    if let Some(path) = apply
        && let Err(error) = app.run("file.options", json!({ key: path }))
    {
        app.status(error);
    }
    ui.data_mut(|d| d.insert_temp(id, Draft { text, saved: saved.to_string(), pass }));
}

/// Search a user-selected folder for Hunspell dictionaries before the system locations.
fn dictionaries(app: &mut WordApp, ui: &mut Ui) {
    let saved = app.session.prefs.dictionaries_folder.clone().unwrap_or_default();
    path_setting(app, ui, "Dictionaries folder:", "Not set: the system's usual places", "dictionariesFolder", &saved);
    note(ui, "Hunspell .aff and .dic files here are searched before the system's usual places.");
    for (lang, path) in doc4me_engine::proof::installed_dictionaries() {
        let source = path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| tl!("Not installed").to_string());
        ui.label(format!("{}: {source}", lang.code()));
    }
}

/// The AutoSave box: for every document saved here, this one included.
fn set_autosave_option(app: &mut WordApp, on: bool) {
    app.autosave = on;
    app.session.autosave = on;
    if on {
        app.autosave_file.off = false;
    }
}

fn save(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Save documents");
    // The browser can't write to the user's files, so AutoSave can't be turned on there (#176).
    let browser = app.autosave_block() == Some(crate::AutoSaveBlock::Browser);
    let mut autosave = app.autosave && !app.autosave_file.off && !browser;
    let r = ui.add_enabled(!browser, egui::Checkbox::new(&mut autosave, tl!("AutoSave documents you have saved in Doc4Me")));
    if browser {
        r.on_disabled_hover_text(crate::AutoSaveBlock::Browser.reason());
    } else if r.changed() {
        set_autosave_option(app, autosave);
    }
    note(ui, "AutoSave writes your changes to the file a moment after you stop typing.");
    ui.add_space(8.0);
    section(ui, "Privacy for this document");
    let settings = &app.session.doc.settings;
    for (label, key, current) in [
        ("Remove my name from comments, changes and file properties when saving", "removePersonalInfo", settings.remove_personal_info),
        ("Leave out the date and time of comments and tracked changes when saving", "removeDateTime", settings.remove_date_time),
    ] {
        let mut value = current;
        if ui.checkbox(&mut value, tl!(label)).changed()
            && let Err(e) = app.run("file.privacyOptions", json!({ key: value }))
        {
            app.status(e);
        }
    }
    note(ui, "The document you are editing keeps the names and dates; only the saved file leaves them out.");
    ui.add_space(8.0);
    section(ui, "Preserve fidelity when sharing this document");
    let settings = &app.session.doc.settings;
    let (embed, subset, system_fonts) = (settings.embed_fonts, settings.embed_subset, settings.embed_system_fonts);
    let mut value = embed;
    if ui.checkbox(&mut value, tl!("Embed fonts in the file")).changed()
        && let Err(e) = app.run("file.embedFonts", json!({"embed": value}))
    {
        app.status(e);
    }
    ui.indent("embed_fonts_options", |ui| {
        let mut value = subset;
        if ui
            .add_enabled(embed, egui::Checkbox::new(&mut value, tl!("Embed only the characters used in the document (best for reducing file size)")))
            .changed()
            && let Err(e) = app.run("file.embedFonts", json!({"subset": value}))
        {
            app.status(e);
        }
        let mut leave_out = !system_fonts;
        if ui.add_enabled(embed, egui::Checkbox::new(&mut leave_out, tl!("Do not embed common system fonts"))).changed()
            && let Err(e) = app.run("file.embedFonts", json!({"systemFonts": !leave_out}))
        {
            app.status(e);
        }
    });
    note(
        ui,
        "People who open the document see its text in the fonts you used, even without them installed. A font whose licence doesn't allow embedding is left out.",
    );
    if cfg!(target_arch = "wasm32") {
        note(ui, "In the browser, only the fonts that come with Doc4Me and fonts embedded in documents you opened can be embedded.");
    }
}

fn language(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Interface language");
    language_picker(app, ui);
    ui.add_space(8.0);
    section(ui, "Default proofing language for new documents");
    let chosen = app.session.prefs.default_language.clone();
    let label = chosen.as_deref().map(|tag| crate::language_names::shown(Some(tag))).unwrap_or_else(|| tl!("Use editing language").to_string());
    egui::ComboBox::from_id_salt("default_proofing_language").selected_text(label).width(270.0).show_ui(
        ui,
        crate::rtl::inside(|ui| {
            if ui.pick_label(chosen.is_none(), tl!("Use editing language")).clicked() {
                set(app, json!({"defaultLanguage": "auto"}));
            }
            for (tag, name) in crate::ribbon::menu_languages(app, chosen.as_deref().unwrap_or_default()) {
                if ui.pick_label(chosen.as_deref().is_some_and(|x| crate::language_names::same(x, &tag)), name).clicked() {
                    set(app, json!({"defaultLanguage": tag}));
                }
            }
        }),
    );
    note(ui, "Applies to new blank documents; open documents keep their current language.");
    ui.add_space(8.0);
    section(ui, "Language Packs");
    if !cfg!(target_arch = "wasm32") {
        let mut folder = ui.data(|data| data.get_temp::<String>(egui::Id::unique("proof_pack_folder"))).unwrap_or_default();
        let field = ui.add(crate::widgets::text_line(&mut folder).hint_text(tl!("Local Hunspell dictionary folder")));
        crate::widgets::name_field(&field, tl!("Local Hunspell dictionary folder"));
        ui.data_mut(|data| data.insert_temp(egui::Id::unique("proof_pack_folder"), folder.clone()));
        let refresh = app.ui.online_services && app.services.fetch.is_some() && app.language_pack_refresh.is_none();
        if ui.add_enabled(refresh, egui::Button::new(tl!("Refresh"))).clicked() {
            let _ = app.run("proof.packs", json!({"refresh": true}));
        }
        if let Some(error) = app.language_pack_errors.get("") {
            ui.label(error);
        }
        let id = egui::Id::unique("proof_pack_search");
        let mut query = ui.data(|data| data.get_temp::<String>(id)).unwrap_or_default();
        ui.horizontal(|ui| {
            let name = ui.label(tl!("Search")).id;
            ui.add(crate::widgets::text_line(&mut query).desired_width(220.0)).labelled_by(name);
        });
        let packs = listed_packs(app, &query);
        ui.data_mut(|data| data.insert_temp(id, query));
        if packs.is_empty() {
            note(ui, "No matches");
        }
        for (name, pack) in packs {
            let locale = pack.locale;
            let installed = app.session.prefs.proof_packs.contains_key(locale);
            ui.horizontal(|ui| {
                ui.label(name).on_hover_text(format!("{} ({locale})", pack.name));
                if let Some((done, total)) = app.language_pack_download.as_ref().and_then(|job| job.bytes(locale)) {
                    ui.add(egui::ProgressBar::new(done as f32 / total as f32).show_percentage());
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
                if let Some(error) = app.language_pack_errors.get(locale) {
                    ui.label(error);
                }
                if installed {
                    if ui.button(tl!("Remove")).clicked() {
                        let _ = app.run("proof.removePack", json!({"locale": locale}));
                    }
                } else {
                    if ui.add_enabled(!folder.trim().is_empty(), egui::Button::new(tl!("Install"))).clicked() {
                        let _ = app.run("proof.installPack", json!({"locale": locale, "folder": folder}));
                    }
                    if ui
                        .add_enabled(
                            app.ui.online_services && app.services.language_pack_root.is_some() && app.language_pack_download.is_none(),
                            egui::Button::new(tl!("Download")),
                        )
                        .clicked()
                    {
                        let _ = app.run("proof.installPack", json!({"locale": locale}));
                    }
                }
            });
        }
    }
}

/// The language packs `query` finds by the name shown, their own name or their code, by the name shown: those here
/// already come first, with the one being downloaded.
fn listed_packs(app: &WordApp, query: &str) -> Vec<(String, &'static doc4me_engine::proof::packs::DownloadPack)> {
    let wanted = crate::i18n::lowercase(query.trim());
    let mut packs: Vec<_> = doc4me_engine::proof::packs::PACKS
        .iter()
        .map(|pack| (crate::language_names::shown(Some(&crate::language_names::tag_for_pack(pack.locale))), pack))
        .filter(|(name, pack)| {
            let named = [name.as_str(), pack.name].iter().any(|name| crate::i18n::lowercase(name).contains(&wanted));
            named || pack.locale.to_ascii_lowercase().replace('_', "-").starts_with(&wanted.replace('_', "-"))
        })
        .collect();
    packs.sort_by_cached_key(|(name, pack)| {
        let here = app.session.prefs.proof_packs.contains_key(pack.locale)
            || app.language_pack_download.as_ref().is_some_and(|job| job.bytes(pack.locale).is_some());
        (!here, doc4me_doc::collate::sort_key(name, Some(crate::i18n::current().code())), pack.locale)
    });
    packs
}

fn accessibility(app: &mut WordApp, ui: &mut Ui) {
    use doc4me_engine::speech::{MAX_RATE, MIN_RATE};
    section(ui, "Visual effects");
    animations_picker(app, ui);
    ui.add_space(8.0);
    section(ui, "Read Aloud");
    let mut rate = app.session.read_aloud.rate();
    ui.horizontal(|ui| {
        ui.label(tl!("Speed"));
        let r = ui.add(egui::Slider::new(&mut rate, MIN_RATE..=MAX_RATE).step_by(0.05).custom_formatter(|v, _| format!("{v:.2}×")));
        if r.changed() {
            let _ = app.run("readAloud.speed", json!({"value": rate}));
        }
    });
    let mut skip = app.session.read_aloud.skip_citations;
    if ui.checkbox(&mut skip, tl!("Skip citations & bibliography")).changed() {
        let _ = app.run("readAloud.skipCitations", json!({"value": skip}));
    }
}

fn advanced(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Editing");
    let pr = app.session.prefs.clone();
    flag(app, ui, "Typing replaces selected text", "typingReplacesSelection", pr.typing_replaces_selection);
    flag(app, ui, "Use the Insert key to switch overtype on and off", "insertKeyOvertype", pr.insert_key_overtype);
    flag(app, ui, "Overtype (typing replaces the characters after the caret)", "overtype", pr.overtype);
    ui.add_space(8.0);
    // What Paste keeps by default (Word's Cut, copy, and paste options).
    section(ui, "Cut, copy, and paste");
    flag(app, ui, "Adjust sentence and word spacing when pasting", "pasteAdjustsSpacing", pr.paste_adjusts_spacing);
    crate::rtl::Grid::new("options_paste").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        use doc4me_engine::PasteMode;
        const MODES: [(PasteMode, &str); 3] =
            [(PasteMode::Keep, "Keep Source Formatting"), (PasteMode::Merge, "Merge Formatting"), (PasteMode::Text, "Keep Text Only")];
        for (label, key, current) in [
            ("Pasting within the same document:", "pasteSame", pr.paste_same),
            ("Pasting between documents:", "pasteBetween", pr.paste_between),
            ("Pasting from other programs:", "pasteOther", pr.paste_other),
        ] {
            ui.label(tl!(label));
            let name = MODES.iter().find(|(m, _)| *m == current).map_or("Keep Source Formatting", |(_, n)| n);
            egui::ComboBox::from_id_salt(("options_paste", key)).selected_text(tl!(name)).width(200.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (m, n) in MODES {
                        if ui.pick_label(current == m, tl!(n)).clicked() {
                            set(app, json!({ key: m }));
                        }
                    }
                }),
            );
            ui.end_row();
        }
    });
    note(ui, "Merge Formatting pastes the text in the formatting where it lands, as Keep Text Only does.");
    ui.add_space(8.0);
    // Word's bidirectional (complex scripts) options.
    section(ui, "Bidirectional text");
    crate::rtl::Grid::new("options_bidi").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Default direction:"));
        for (label, rtl) in [("Right-to-left", true), ("Left-to-right", false)] {
            if ui.radio(pr.rtl_default == rtl, tl!(label)).clicked() {
                set(app, json!({"rtlDefault": rtl}));
            }
        }
        ui.end_row();
        ui.label(tl!("Cursor movement:"));
        for (label, logical) in [("Logical", true), ("Visual", false)] {
            if ui.radio(pr.logical_cursor == logical, tl!(label)).clicked() {
                set(app, json!({"logicalCursor": logical}));
            }
        }
        ui.end_row();
    });
    ui.add_space(8.0);
    section(ui, "Display");
    let mut remember = app.ui.remember_recent;
    if ui
        .checkbox(&mut remember, tl!("Remember recently opened documents"))
        .on_hover_text(tl!("Off, File › Home and Open list no documents, and the list is cleared."))
        .changed()
    {
        let _ = app.run("ui.rememberRecent", json!({"value": remember}));
    }
    crate::rtl::Grid::new("options_display").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Recent documents to show:"));
        let mut n = app.ui.recent_shown();
        if ui.add(egui::DragValue::new(&mut n).range(0..=crate::MAX_RECENT).clamp_existing_to_range(false).speed(0.2)).changed() {
            app.ui.recent_count = n;
        }
        ui.end_row();
        ui.label(tl!("Measurement units:"));
        let current_unit = app.session.units();
        let label = UNITS.iter().find(|(u, _)| *u == current_unit).map_or("Inches", |(_, n)| n);
        let shown = if pr.units_auto { format!("{} ({})", tl!("Automatic"), tl!(label)) } else { tl!(label).to_string() };
        egui::ComboBox::from_id_salt("options_units").selected_text(shown).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                if ui.pick_label(pr.units_auto, tl!("Automatic")).clicked() {
                    set(app, json!({"units": "auto"}));
                }
                for (u, label) in UNITS {
                    if ui.pick_label(!pr.units_auto && pr.units == u, tl!(label)).clicked() {
                        set(app, json!({"units": u}));
                    }
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("Region:"));
        let system = &app.session.system_region;
        let system_tag = if system.territory.is_empty() { system.language.clone() } else { format!("{}-{}", system.language, system.territory) };
        let automatic = crate::i18n::fmt(tl!("Automatic ({language})"), &[("language", &system_tag)]);
        let selected_region = pr.region.clone().unwrap_or_else(|| automatic.clone());
        egui::ComboBox::from_id_salt("options_region").selected_text(selected_region).width(200.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                if ui.pick_label(pr.region.is_none(), automatic).clicked() {
                    set(app, json!({"region": "auto"}));
                }
                for region in REGIONS {
                    if ui.pick_label(pr.region.as_deref() == Some(region), region).clicked() {
                        set(app, json!({"region": region}));
                    }
                }
            }),
        );
        ui.end_row();
    });
    note(ui, "Automatic follows the system region for new blank documents, default units, and decimal separators.");
    let mut alignment_guides = app.ui.alignment_guides;
    if ui
        .checkbox(&mut alignment_guides, tl!("Snap objects to alignment guides"))
        .on_hover_text(tl!(
            "While moving or resizing a picture or shape, snap to page edges, margins, centres, and nearby objects. Hold Alt to move freely."
        ))
        .changed()
    {
        let _ = app.run("ui.alignmentGuides", json!({"value": alignment_guides}));
    }
    let mut keytips = app.ui.keytips_enabled;
    if ui.checkbox(&mut keytips, tl!("Show KeyTips (Alt or F10)")).changed() {
        let _ = app.run("ui.keytips", json!({"value": keytips}));
    }
    ui.add_space(8.0);
    // Word's Font Substitution… and Compatibility options (this document's layout options).
    section(ui, "This document");
    ui.horizontal(|ui| {
        if ui.button(tl!("Font Substitution…")).clicked() {
            let _ = app.run("file.fontSubstitution", json!({}));
        }
        if ui.button(tl!("Compatibility Options…")).clicked() {
            let _ = app.run("file.compatibilityOptions", json!({}));
        }
    });
    ui.add_space(8.0);
    section(ui, "Animation");
    let mut caret = app.ui.caret_animation;
    if ui
        .checkbox(&mut caret, tl!("Animate the caret (it glides and fades)"))
        .on_hover_text(tl!(
            "On: the caret glides to its new place when you type or use the arrow keys, and its blink fades. Off: it jumps and blinks on and off."
        ))
        .changed()
    {
        let _ = app.run("ui.caretAnimation", json!({"value": caret}));
    }
    ui.add_space(8.0);
    section(ui, "Customize");
    ui.horizontal(|ui| {
        ui.label(tl!("Keyboard shortcuts:"));
        if ui.button(tl!("Customize…")).clicked() {
            let _ = app.run("tools.customizeKeyboard", json!({}));
        }
    });
    let mut show_qat = app.ui.quick_access_toolbar;
    if ui.checkbox(&mut show_qat, tl!("Quick Access Toolbar")).changed() {
        let _ = app.run("ui.quickAccessToolbar", json!({"value": show_qat}));
    }
    ui.horizontal(|ui| {
        ui.label(tl!("Ribbon and Quick Access Toolbar:"));
        if ui.button(tl!("Customize…")).clicked() {
            let _ = app.run("tools.customizeRibbon", json!({}));
        }
    });
    ui.add_space(8.0);
    // Word's Web Options (this document's, saved in the .docx).
    section(ui, "Web options");
    let web = app.session.doc.settings.web.clone();
    for (label, key, on) in [
        ("Allow PNG as a graphics format", "allowPng", web.allow_png),
        ("Rely on CSS for font formatting", "relyOnCss", web.rely_on_css),
        ("Rely on VML for displaying graphics in browsers", "relyOnVml", web.rely_on_vml),
        ("Organize supporting files in a folder", "organizeInFolder", web.organize_in_folder),
        ("Use long file names whenever possible", "longFileNames", web.long_file_names),
    ] {
        let mut v = on;
        if ui.checkbox(&mut v, tl!(label)).changed() {
            let _ = app.run("file.webOptions", json!({ key: v }));
        }
    }
    crate::rtl::Grid::new("options_web").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Screen size:"));
        let shown = web.target_screen.clone().unwrap_or_else(|| tl!("Default").to_string());
        egui::ComboBox::from_id_salt("options_web_screen").selected_text(shown).width(160.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                if ui.pick_label(web.target_screen.is_none(), tl!("Default")).clicked() {
                    let _ = app.run("file.webOptions", json!({"targetScreen": null}));
                }
                for t in doc4me_doc::TARGET_SCREENS {
                    if ui.pick_label(web.target_screen.as_deref() == Some(t), t).clicked() {
                        let _ = app.run("file.webOptions", json!({"targetScreen": t}));
                    }
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("Pixels per inch:"));
        let ppi = web.pixels_per_inch.unwrap_or(96);
        egui::ComboBox::from_id_salt("options_web_ppi").selected_text(ppi.to_string()).width(160.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for n in [19u32, 72, 96, 120] {
                    if ui.pick_label(ppi == n, n.to_string()).clicked() {
                        let _ = app.run("file.webOptions", json!({"pixelsPerInch": n}));
                    }
                }
            }),
        );
        ui.end_row();
    });
    ui.add_space(8.0);
    // File Locations: Open/Save As, Insert Picture, and personal templates.
    section(ui, "File locations");
    crate::rtl::Grid::new("options_locations").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        for (label, key, current) in [
            ("Documents:", "documents", pr.documents_dir.clone()),
            ("Pictures:", "pictures", pr.pictures_dir.clone()),
            ("User templates:", "userTemplates", pr.user_templates_folder.clone()),
        ] {
            ui.label(tl!(label));
            let current = current.unwrap_or_default();
            let id = ui.scope_id().with(("file_location", key));
            let mut buf: String = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| current.clone());
            // With no folder of the person's own, templates go to the app's.
            let own = app.services.templates_dir.as_ref().filter(|_| key == "userTemplates").map(|d| d.to_string_lossy().into_owned());
            let hint = own.unwrap_or_else(|| tl!("The system's choice").to_string());
            let resp = ui.add(crate::widgets::text_line(&mut buf).desired_width(320.0).char_limit(4096).hint_text(hint));
            if resp.lost_focus()
                && buf.trim() != current
                && !crate::widgets::escaped(ui.ctx())
                && let Err(e) = app.run("file.fileLocations", json!({ key: buf.trim() }))
            {
                app.status(e);
            }
            // Away from the box it shows the folder in effect again.
            if !resp.has_focus() && !resp.lost_focus() {
                buf = current.clone();
            }
            ui.data_mut(|d| d.insert_temp(id, buf));
            if ui.add_enabled(!current.is_empty(), egui::Button::new(tl!("Reset"))).clicked() {
                let _ = app.run("file.fileLocations", json!({ key: null }));
            }
            ui.end_row();
        }
    });
    ui.add_space(8.0);
    section(ui, "Scrolling and status bar");
    crate::rtl::Grid::new("options_scroll").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        use crate::scroll::ScrollSpeed;
        for (label, id, current) in [
            ("Mouse wheel speed:", "ui.scrollSpeed", app.ui.scroll_speed),
            ("Touchpad speed:", "ui.touchpadScrollSpeed", app.ui.touchpad_scroll_speed),
        ] {
            ui.label(tl!(label));
            egui::ComboBox::from_id_salt(id).selected_text(tl!(current.label())).width(200.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for s in ScrollSpeed::ALL {
                        if ui.pick_label(s == current, tl!(s.label())).clicked() {
                            let _ = app.run(id, json!({"value": s.code()}));
                        }
                    }
                }),
            );
            ui.end_row();
        }
        ui.label(tl!("The status bar counts:"));
        let current = app.ui.status_count;
        egui::ComboBox::from_id_salt("ui.statusCount").selected_text(tl!(current.label())).width(200.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for c in crate::ui_commands::StatusCount::ALL {
                    if ui.pick_label(c == current, tl!(c.label())).clicked() {
                        let _ = app.run("ui.statusCount", json!({"value": c.code()}));
                    }
                }
            }),
        );
        ui.end_row();
        if cfg!(all(unix, not(target_os = "macos"))) {
            ui.label(tl!("Linux display server (next start):"));
            let current = app.ui.display_server;
            egui::ComboBox::from_id_salt("ui.displayServer").selected_text(tl!(current.label())).width(200.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for d in crate::ui_commands::DisplayServer::ALL {
                        if ui.pick_label(d == current, tl!(d.label())).clicked() {
                            let _ = app.run("ui.displayServer", json!({"value": d.code()}));
                        }
                    }
                }),
            );
            ui.end_row();
        }
    });
}

/// Trust Center: whether Doc4Me connects to online services at all.
fn trust_center(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Trust Center");
    ui.checkbox(&mut app.ui.online_services, tl!("Allow Doc4Me to use online services"));
    #[cfg(target_arch = "wasm32")]
    note(
        ui,
        "Online Pictures (Openverse), Translate (MyMemory or your LibreTranslate server), Get Add-ins, Dictate's speech model, and Google Drive connect only when you use them. Turned off, Doc4Me makes no connection of its own.",
    );
    #[cfg(not(target_arch = "wasm32"))]
    note(
        ui,
        "Online Pictures (Openverse), Translate (MyMemory or your LibreTranslate server), Get Add-ins, Dictate's speech model, and Google Drive and OneDrive connect only when you use them. Turned off, Doc4Me makes no connection of its own.",
    );
    ui.add_space(10.0);
    if app.ui.google_drive_client_id_managed {
        note(ui, "The Google Drive OAuth client ID is configured by this build.");
    } else {
        ui.label(tl!("Google Drive OAuth client ID"));
        ui.text_edit_singleline(&mut app.ui.google_drive_client_id);
        if cfg!(target_arch = "wasm32") {
            crate::widgets::say_link(ui.hyperlink_to(tl!("Set up a Google web OAuth client"), "https://console.cloud.google.com/apis/credentials"));
        } else {
            crate::widgets::say_link(
                ui.hyperlink_to(tl!("Set up a Google desktop OAuth client"), "https://console.cloud.google.com/apis/credentials"),
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    onedrive_trust_center(app, ui);
}

#[cfg(not(target_arch = "wasm32"))]
fn onedrive_trust_center(app: &mut WordApp, ui: &mut Ui) {
    ui.add_space(8.0);
    if app.ui.onedrive_client_id_managed {
        note(ui, "The OneDrive OAuth client ID is configured by this build.");
    } else {
        ui.label(tl!("OneDrive OAuth client ID"));
        ui.text_edit_singleline(&mut app.ui.onedrive_client_id);
        crate::widgets::say_link(ui.hyperlink_to(tl!("Set up a Microsoft desktop app"), "https://entra.microsoft.com/"));
        note(
            ui,
            "Use a public desktop app registration and PKCE. Google may require its Desktop app client secret during token exchange; if configured, it is included in the built app as a public, extractable value and is not saved in preferences. OAuth tokens stay in memory and in a private, temporary curl config that is removed after each request; tokens aren't saved in preferences. Saving asks for write access (Google Drive: drive; OneDrive: Files.ReadWrite). Doc4Me uses it to save the document you choose.",
        );
    }
}

fn agents(app: &mut WordApp, ui: &mut Ui) {
    section(ui, "Agents");
    crate::agents::page(app, ui);
}

/// Optional Thai pattern on the title bar and ribbon strip; None keeps today's default appearance.
fn band_motif_picker(app: &mut WordApp, ui: &mut Ui) {
    use crate::theme::BandMotif;
    let current = app.ui.band_motif;
    ui.horizontal(|ui| {
        ui.label(tl!("Top bar motif:"));
        egui::ComboBox::from_id_salt("band_motif").selected_text(tl!(current.label())).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for motif in BandMotif::ALL {
                    let row = ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(44.0, 18.0), egui::Sense::hover());
                        let tokens = crate::theme::Tokens::get(ui.ctx());
                        ui.painter().rect_filled(rect, 3.0, tokens.title_bar);
                        crate::band_motifs::paint_sample(&ui.painter().with_clip_rect(rect), rect, motif);
                        ui.pick_label(current == motif, tl!(motif.label()))
                    });
                    if row.inner.clicked() {
                        let _ = app.run("ui.bandMotif", json!({"value": motif.code()}));
                    }
                }
            }),
        );
    });
}

/// The system pointer remains the default; the optional pictures change only the plain arrow.
fn pointer_picker(app: &mut WordApp, ui: &mut Ui) {
    use crate::pointer::Pointer;
    let current = app.ui.pointer;
    ui.horizontal(|ui| {
        ui.label(tl!("Mouse pointer:"));
        current.preview(ui, 20.0);
        let width = crate::pointer::picker_width(ui, 20.0, Pointer::ALL.map(|pointer| tl!(pointer.label())));
        egui::ComboBox::from_id_salt("mouse_pointer").selected_text(tl!(current.label())).width(width).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                ui.set_min_width(ui.available_width());
                for pointer in Pointer::ALL {
                    let row = ui.horizontal(|ui| {
                        pointer.preview(ui, 20.0);
                        ui.pick_label(current == pointer, tl!(pointer.label()))
                    });
                    if row.inner.clicked() {
                        let _ = app.run("ui.pointer", json!({"value": pointer.code()}));
                    }
                }
            }),
        );
    });
    note(ui, "Changes only the arrow. The pointers for typing text, links and resizing stay the system's.");
}

/// Interface theme: Light, Dark, or follow the system's appearance (#115).
fn theme_picker(app: &mut WordApp, ui: &mut Ui) {
    use crate::theme::Appearance;
    ui.horizontal(|ui| {
        ui.label(tl!("Interface theme:"));
        egui::ComboBox::from_id_salt("interface_theme").selected_text(tl!(app.ui.theme.label())).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for a in Appearance::ALL {
                    if ui.pick_label(app.ui.theme == a, tl!(a.label())).clicked() {
                        let _ = app.run("ui.theme", json!({"value": a.code()}));
                    }
                }
            }),
        );
    });
}

/// How the page is drawn on this screen: one of the `choices` of `command`, the first of them its default.
fn screen_choice(app: &mut WordApp, ui: &mut Ui, label: &str, command: &str, choices: &[(&str, &str)], current: Option<&str>) -> egui::Response {
    let chosen = choices.iter().find(|(_, value)| Some(*value) == current).or(choices.first()).copied().unwrap_or_default();
    ui.horizontal(|ui| {
        let name = ui.label(tl!(label)).id;
        let shown = egui::ComboBox::from_id_salt(command).selected_text(tl!(chosen.0)).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (label, value) in choices {
                    if ui.pick_label(chosen.1 == *value, tl!(label)).clicked()
                        && let Err(error) = app.run(command, json!({ "value": value }))
                    {
                        app.status(error);
                    }
                }
            }),
        );
        shown.response.labelled_by(name)
    })
    .inner
}

/// Interface size: 80–200 %, on top of the system's display scale (#475).
fn interface_size_picker(app: &mut WordApp, ui: &mut Ui) {
    use crate::theme::InterfaceSize;
    let current = app.ui.interface_size.percent();
    ui.horizontal(|ui| {
        ui.label(tl!("Interface size:"));
        egui::ComboBox::from_id_salt("interface_size").selected_text(format!("{current}%")).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for pct in InterfaceSize::PRESETS {
                    if ui.pick_label(current == pct, format!("{pct}%")).clicked() {
                        let _ = app.run("ui.interfaceSize", json!({"percent": pct}));
                    }
                }
            }),
        );
        // Any size between the choices. Applied when the box is left, so nothing changes size under
        // the digits.
        let typed = egui::Id::unique("interface_size_typed");
        let mut percent = ui.data(|d| d.get_temp::<u16>(typed)).unwrap_or(current);
        let range = InterfaceSize::MIN..=InterfaceSize::MAX;
        let field = crate::numfield::NumField::new(&mut percent).speed(1.0).range(range).suffix("%");
        let r = ui.add(field).on_hover_text(tl!("Interface size in percent"));
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(typed, percent));
        } else if r.lost_focus() {
            ui.data_mut(|d| d.remove_temp::<u16>(typed));
            if percent != current {
                let _ = app.run("ui.interfaceSize", json!({"percent": percent}));
            }
        }
    });
    ui.label(
        RichText::new(tl!(
            "Makes the ribbon, menus and dialogs larger or smaller, on top of your system's display scaling. Document zoom is separate."
        ))
        .small()
        .weak(),
    );
}

/// Animation effects: on, off, or follow the system's setting (the default). Under "Use system
/// setting" a line says what the system reports, so it is plain what the choice comes to here.
fn animations_picker(app: &mut WordApp, ui: &mut Ui) {
    use crate::theme::Animations;
    ui.horizontal(|ui| {
        ui.label(tl!("Animation effects:"));
        egui::ComboBox::from_id_salt("animation_effects").selected_text(tl!(app.ui.animations.label())).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for a in Animations::ALL {
                    if ui.pick_label(app.ui.animations == a, tl!(a.label())).clicked() {
                        let _ = app.run("ui.animations", json!({"value": a.code()}));
                    }
                }
            }),
        );
    });
    note(ui, "Smooth scrolling and zooming, and menus and buttons that fade in. Off shows every change at once.");
    if app.ui.animations == Animations::System {
        let reported = match app.system_animations() {
            _ if app.software_drawing() => "Animation effects are turned off because the window is drawn without a graphics card.",
            Some(true) => "Your system has animation effects turned on.",
            Some(false) => "Your system has animation effects turned off.",
            None => "Your system doesn't report an animation setting, so animation effects stay on.",
        };
        note(ui, reported);
    }
}

/// Interface language: follow the system (the default) or pick one (#8).
fn language_picker(app: &mut WordApp, ui: &mut Ui) {
    use crate::i18n::{AUTO, Lang};
    // The language names are in their own scripts: fonts for them load from the next frame.
    app.want_system_cjk = true;
    let system = crate::i18n::system_lang();
    let auto_label = crate::i18n::fmt(tl!("Automatic ({language})"), &[("language", system.name())]);
    let current = if app.ui.language == AUTO { auto_label.clone() } else { Lang::from_pref(&app.ui.language).name().to_string() };
    ui.horizontal(|ui| {
        ui.label(tl!("Interface language:"));
        egui::ComboBox::from_id_salt("interface_language").selected_text(current).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                if ui.pick_label(app.ui.language == AUTO, auto_label.as_str()).clicked() {
                    let _ = app.run("ui.language", json!({"value": AUTO}));
                }
                for lang in Lang::for_picker() {
                    if ui.pick_label(app.ui.language == lang.code(), lang.name()).clicked() {
                        let _ = app.run("ui.language", json!({"value": lang.code()}));
                    }
                }
            }),
        );
    });
    ui.label(RichText::new(tl!("Automatic follows your system's language. Menus and commands change; your documents don't.")).small().weak());
}

/// Deserialize `input` over `T`'s defaults one setting at a time: a value of the wrong type is
/// dropped (its default stays) instead of failing the whole read. Objects nest (`editing`).
pub fn lenient<T: Serialize + DeserializeOwned + Default>(input: &Value) -> T {
    let mut base = serde_json::to_value(T::default()).unwrap_or(Value::Null);
    if base.is_object() {
        let mut extra = Vec::new();
        overlay::<T>(&mut base, &mut Vec::new(), input, 0, &mut extra);
        // Keys with no slot in the defaults (write-only legacy settings, or unknown ones) are
        // kept only after the loop, so `base` stays the size of `T` while each key is checked.
        for (path, k, v) in extra {
            if let Some(parent) = object_at(&mut base, &path) {
                parent.insert(k, v);
            }
        }
    }
    serde_json::from_value(base).unwrap_or_default()
}

/// The object at `path` inside `root`.
fn object_at<'a>(root: &'a mut Value, path: &[String]) -> Option<&'a mut Map<String, Value>> {
    let mut v = root;
    for k in path {
        v = v.as_object_mut()?.get_mut(k)?;
    }
    v.as_object_mut()
}

fn overlay<T: DeserializeOwned>(
    root: &mut Value,
    path: &mut Vec<String>,
    input: &Value,
    depth: usize,
    extra: &mut Vec<(Vec<String>, String, Value)>,
) {
    let Some(map) = input.as_object() else { return };
    for (k, v) in map {
        let Some(parent) = object_at(root, path) else { return };
        let old = parent.get(k).cloned();
        if depth < 4 && v.is_object() && old.as_ref().is_some_and(Value::is_object) {
            path.push(k.clone());
            overlay::<T>(root, path, v, depth + 1, extra);
            path.pop();
            continue;
        }
        parent.insert(k.clone(), v.clone());
        if old.is_none() {
            let ok = serde_json::from_value::<T>(root.clone()).is_ok();
            if let Some(parent) = object_at(root, path) {
                parent.remove(k);
            }
            if ok {
                extra.push((path.clone(), k.clone(), v.clone()));
            }
            continue;
        }
        if serde_json::from_value::<T>(root.clone()).is_err()
            && let Some(parent) = object_at(root, path)
        {
            match old {
                Some(o) => parent.insert(k.clone(), o),
                None => parent.remove(k),
            };
        }
    }
}

/// File ▸ Options ▸ General: make Doc4Me the default app for Word documents (#295). Only where
/// the host can (`Services::make_default_app`: Windows opens Default apps, Linux and BSD use
/// `xdg-mime`); macOS shows how to do it in Finder, the web shows nothing.
fn default_app_button(app: &mut WordApp, ui: &mut Ui) {
    if app.services.make_default_app.is_some() {
        let hint = if cfg!(target_os = "windows") {
            tl!("Opens Settings › Default apps, where you choose Doc4Me for .docx and the other document types.")
        } else {
            tl!("Opens .docx, .doc, .rtf and .odt files and Word templates with Doc4Me from now on.")
        };
        if ui.button(tl!("Make Doc4Me the default for Word documents…")).on_hover_text(hint).clicked() {
            // Straight to the hook, not through `run`: only a click may change system defaults.
            let _ = app.make_default_app();
        }
    } else if cfg!(target_os = "macos") {
        ui.label(
            egui::RichText::new(tl!("To open Word documents with Doc4Me by default: select one in Finder, choose File › Get Info, pick Doc4Me under Open with, then click Change All."))
                .small()
                .weak(),
        );
    }
}

/// File ▸ Options ▸ Numerals: how digits look on screen (display only, like Word's
/// File › Options › Advanced › Numeral).
fn numeral_picker(app: &mut WordApp, ui: &mut Ui) {
    use doc4me_layout::NumeralMode;
    ui.horizontal(|ui| {
        ui.label(tl!("Numerals:"));
        let mut sel = app.session.view.numeral;
        egui::ComboBox::from_id_salt("numerals").selected_text(crate::i18n::tc("numeral", sel.label())).width(220.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for m in [NumeralMode::Arabic, NumeralMode::Hindi, NumeralMode::Context, NumeralMode::System] {
                    ui.pick_value(&mut sel, m, crate::i18n::tc("numeral", m.label()));
                }
            }),
        );
        if sel != app.session.view.numeral {
            let _ = app.run("view.numeral", json!({ "value": sel }));
        }
    });
}

#[cfg(test)]
mod tests {
    use doc4me_geom::Unit;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use super::set_autosave_option;
    use crate::theme::Appearance;
    use crate::{Services, UiState, WordApp};

    #[test]
    fn unknown_settings_keys_load_in_linear_time() {
        let mut map = serde_json::Map::new();
        for i in 0..20_000 {
            map.insert(format!("unknownKey{i}"), json!(i));
        }
        map.insert("miniToolbar".into(), json!(false));
        let bytes = serde_json::to_vec(&serde_json::Value::Object(map)).unwrap();
        let state = UiState::from_json(&bytes).unwrap();
        assert!(!state.mini_toolbar);
    }

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default())
    }

    /// File › Options' box turns AutoSave on for documents saved here. It never gives leave to
    /// write a file that was only opened: only that document's own switch does, and turning the
    /// switch off takes the leave back.
    #[test]
    fn the_autosave_option_gives_no_leave_for_opened_files() {
        let dir = std::env::temp_dir().join(format!("doc4me-autosave-option-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saved.docx");
        let mut a = app();
        a.run("file.saveAs", json!({"path": path.to_string_lossy()})).unwrap();
        a.run("file.autosave", json!({"value": false})).unwrap();
        assert!(!a.autosaves());
        set_autosave_option(&mut a, true);
        assert!(a.autosaves(), "a file saved here is covered again");

        let mut b = app();
        b.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        set_autosave_option(&mut b, true);
        assert!(!b.autosaves(), "only opened");
        b.run("file.autosave", json!({"value": true})).unwrap();
        set_autosave_option(&mut b, false);
        assert!(!b.autosaves());
        set_autosave_option(&mut b, true);
        assert!(b.autosaves(), "ticking the box again keeps the switch's leave");
        b.run("file.autosave", json!({"value": false})).unwrap();
        set_autosave_option(&mut b, true);
        assert!(!b.autosaves(), "taken back with the switch");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// File › Options settings come back after a restart, and a `ui.json` with a wrong value in
    /// one setting keeps every other setting (#485).
    #[test]
    fn options_survive_a_restart_and_junk_in_ui_json() {
        let mut a = app();
        a.run(
            "file.options",
            json!({"initials": "VK", "units": "centimeters", "typingReplacesSelection": false, "marks": {"tabs": true}, "ignoreNumbers": false, "addWords": ["zqxoptionsword"]}),
        )
        .unwrap();
        a.ui.recent_count = 30;
        a.ui.print_backgrounds = true;
        let saved = serde_json::to_vec(&a.prefs()).unwrap();
        let mut b = app();
        b.apply_prefs(UiState::from_json(&saved).unwrap());
        assert_eq!(b.session.prefs, a.session.prefs);
        assert_eq!(b.session.prefs.units, Unit::Centimeters);
        assert_eq!(b.session.initials, "VK");
        assert_eq!((b.ui.recent_count, b.ui.print_backgrounds), (30, true));
        assert!(doc4me_engine::proof::user_dictionary().contains(&"zqxoptionsword".to_string()));

        let junk = br#"{"theme": "dark", "recentCount": "lots", "printBackgrounds": 7, "optionsPane": ["x"], "dark": true,
            "editing": {"units": "furlongs", "typingReplacesSelection": false, "marks": {"tabs": "yes", "spaces": true}}}"#;
        let ui = UiState::from_json(junk).unwrap();
        assert_eq!(ui.theme, Appearance::Dark);
        assert_eq!((ui.recent_count, ui.print_backgrounds, ui.options_pane.as_str()), (12, false, "general"));
        assert_eq!(ui.legacy_dark, Some(true));
        assert_eq!(ui.editing.units, Unit::Inches);
        assert!(!ui.editing.typing_replaces_selection);
        assert!(ui.editing.marks.spaces && !ui.editing.marks.tabs);
        assert!(UiState::from_json(b"[1, 2]").is_none() && UiState::from_json(b"not json").is_none());
    }

    /// `file.options` opens the page at a pane; the pane list switches panes, and their
    /// checkboxes change the settings (#485).
    #[test]
    fn options_panes_open_and_change_settings() {
        let mut a = app();
        a.run("file.options", json!({"pane": "display"})).unwrap();
        assert!(a.ui.backstage);
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Spaces").click();
        h.run_steps(2);
        assert!(h.state().session.prefs.marks.spaces, "Display › Spaces");
        h.get_by_label("Proofing").click();
        h.run_steps(4);
        assert_eq!(h.state().ui.options_pane, "proofing");
        h.get_by_label("Ignore words in capitals").click();
        h.run_steps(2);
        assert!(!h.state().session.prefs.ignore_uppercase);
        h.get_by_label("Advanced").click();
        h.run_steps(4);
        h.get_by_label("Typing replaces selected text").click();
        h.run_steps(2);
        assert!(!h.state().session.prefs.typing_replaces_selection);
        assert!(h.query_by_label("Measurement units:").is_some());
    }

    /// File › Options › Typography (`file.typography` without settings opens it): the radio
    /// buttons change the document's character spacing control and kinsoku level, undoably.
    #[test]
    fn typography_pane_changes_the_document_settings() {
        let mut a = app();
        a.run("file.typography", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert_eq!(h.state().ui.options_pane, "typography");
        h.get_by_label("Compress punctuation only").click();
        h.run_steps(2);
        assert_eq!(h.state().session.doc.settings.char_spacing, doc4me_doc::CharSpacing::CompressPunctuation);
        h.get_by_label("Strict").click();
        h.run_steps(2);
        assert!(h.state().session.doc.settings.kinsoku.strict);
        assert!(h.query_by_label("Cannot start a line:").is_some());
    }

    #[test]
    fn web_options_in_advanced_change_the_document() {
        let mut a = app();
        a.run("file.cssLinks", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 2400.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert_eq!(h.state().ui.options_pane, "advanced");
        h.get_by_label("Allow PNG as a graphics format").click();
        h.run_steps(2);
        assert!(h.state().session.doc.settings.web.allow_png);
        h.get_by_label("Rely on CSS for font formatting").click();
        h.run_steps(2);
        assert!(!h.state().session.doc.settings.web.rely_on_css);
    }

    #[test]
    fn file_locations_in_advanced_set_where_dialogs_start() {
        use crate::file_dialogs::FileDialogRequest;
        let mut a = app();
        a.run("file.fileLocations", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 2400.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert_eq!(h.state().ui.options_pane, "advanced");
        assert!(h.query_by_label("Documents:").is_some() && h.query_by_label("Pictures:").is_some());
        let dir = std::env::temp_dir().to_string_lossy().to_string();
        h.state_mut().run("file.fileLocations", json!({"documents": dir})).unwrap();
        let a = h.state();
        // Open starts in Documents; pictures are not documents; a folder already given stays.
        let req = a.with_start_dir(FileDialogRequest::Open { purpose: "document".into(), dir: None });
        assert!(matches!(&req, FileDialogRequest::Open { dir: Some(d), .. } if *d == dir), "{req:?}");
        let req = a.with_start_dir(FileDialogRequest::Open { purpose: "picture".into(), dir: None });
        assert!(matches!(req, FileDialogRequest::Open { dir: None, .. }));
        let req = a.with_start_dir(FileDialogRequest::Save { name: "a.docx".into(), dir: None, types: crate::SaveTypes::Documents });
        assert!(matches!(&req, FileDialogRequest::Save { dir: Some(d), .. } if *d == dir), "an unsaved document saves to Documents");
        let req =
            a.with_start_dir(FileDialogRequest::Save { name: "a.docx".into(), dir: Some("/elsewhere".into()), types: crate::SaveTypes::Documents });
        assert!(matches!(&req, FileDialogRequest::Save { dir: Some(d), .. } if d == "/elsewhere"));
        // Reset: the system's choice again.
        h.get_all_by_label("Reset").next().expect("Documents' Reset").click();
        h.run_steps(2);
        assert!(h.state().session.prefs.documents_dir.is_none());
    }

    #[test]
    fn bidirectional_text_options_in_advanced() {
        let mut a = app();
        a.run("file.bidiOptions", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert_eq!(h.state().ui.options_pane, "advanced");
        h.get_by_label("Logical").click();
        h.run_steps(2);
        assert!(h.state().session.prefs.logical_cursor);
        h.get_by_label("Right-to-left").click();
        h.run_steps(2);
        assert!(h.state().session.prefs.rtl_default);
        h.get_by_label("Visual").click();
        h.run_steps(2);
        assert!(!h.state().session.prefs.logical_cursor);
    }

    /// The language packs are found by the name shown, their own name and their code, and listed by name.
    #[test]
    fn language_packs_are_searched_and_sorted_by_name() {
        let mut a = app();
        let names = |a: &WordApp, query: &str| super::listed_packs(a, query).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        for query in ["dutch", "Dutch", " NL ", "nl"] {
            assert!(names(&a, query).iter().any(|name| name == "Dutch"), "{query}: {:?}", names(&a, query));
        }
        assert!(names(&a, "zzzz").is_empty());
        let all = names(&a, "");
        assert_eq!(all.len(), doc4me_engine::proof::packs::PACKS.len());
        assert!(all.is_sorted_by(|a, b| doc4me_doc::collate::collate(a, b, Some("en")).is_le()), "{all:?}");
        // One that is here already leads the list.
        a.session.prefs.proof_packs.insert("nl".into(), Default::default());
        assert_eq!(names(&a, "").first().map(String::as_str), Some("Dutch"));
        a.run("file.options", json!({"pane": "language"})).unwrap();
        let mut h = crate::window_app::harness(a);
        h.run_steps(4);
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search");
        field.focus();
        h.run_steps(2);
        h.event(egui::Event::Text("zzzz".into()));
        h.run_steps(3);
        assert!(h.query_by_label("No matches").is_some());
    }

    /// File › Options › Accessibility › Animation effects: Use system setting (the default), On
    /// or Off, with a line saying what the system's own setting is while it is followed.
    #[test]
    fn animation_effects_is_an_accessibility_option() {
        use crate::theme::Animations;
        let services = Services { animations_enabled: Some(Box::new(|| Some(false))), ..Default::default() };
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services);
        a.run("file.options", json!({"pane": "accessibility"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert_eq!(h.state().ui.animations, Animations::System);
        assert!(h.query_by_label("Animation effects:").is_some());
        assert!(h.query_by_label("Your system has animation effects turned off.").is_some());
        assert!(!h.state().animations_on());
        // A window the processor draws says so instead: that is why nothing moves.
        let drawn = "Animation effects are turned off because the window is drawn without a graphics card.";
        h.state_mut().services.animations_enabled = Some(Box::new(|| Some(true)));
        for software in [true, false] {
            h.state_mut().set_software_drawing(software);
            h.run_steps(4);
            assert_eq!(h.state().animations_on(), !software);
            assert_eq!(h.query_by_label(drawn).is_some(), software);
            assert_eq!(h.query_by_label("Your system has animation effects turned on.").is_some(), !software);
        }
        h.state_mut().set_software_drawing(true);
        h.get_by_role(egui::accesskit::Role::ComboBox).click();
        h.run_steps(4);
        h.get_by_label("On").click();
        h.run_steps(4);
        assert_eq!(h.state().ui.animations, Animations::On);
        assert!(h.state().animations_on());
        assert!(h.query_by_label("Your system has animation effects turned off.").is_none(), "only said while the system is followed");
    }

    /// A right-to-left language lays the window out from the right: the tabs, a pane's settings and
    /// their fields; English puts it back.
    #[test]
    fn a_right_to_left_language_mirrors_the_window() {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app(),
        );
        for lang in ["ar", "en"] {
            h.state_mut().run("ui.language", json!({"value": lang})).unwrap();
            h.state_mut().run("ui.backstage", json!({"value": false})).unwrap();
            h.run_steps(6);
            let tr = |s| crate::i18n::tr(crate::i18n::Lang::from_pref(lang), s).to_string();
            let tab = |s| h.get_by_role_and_label(egui::accesskit::Role::Tab, &tr(s)).rect();
            let (file, home, help) = (tab("File"), tab("Home"), tab("Help"));
            h.state_mut().run("file.options", json!({"pane": "language"})).unwrap();
            h.run_steps(6);
            let (label, bar) = (h.get_by_label(&tr("Interface language:")).rect(), h.ctx.content_rect());
            if lang == "ar" {
                assert!(h.ctx.global_style().right_to_left);
                assert!(file.min.x >= home.max.x - 1.0 && home.min.x > help.max.x, "{file:?} {home:?} {help:?}");
                assert!(file.max.x > bar.max.x - 40.0, "File is at the right edge: {file:?}");
                assert!(label.center().x > bar.center().x, "{label:?}");
            } else {
                assert!(!h.ctx.global_style().right_to_left);
                assert!(file.max.x <= home.min.x + 1.0 && home.max.x < help.min.x, "{file:?} {home:?} {help:?}");
            }
        }
    }

    /// File › Options › Advanced › Animation: the checkbox is the `ui.caretAnimation` setting,
    /// and the section is translated.
    #[test]
    fn advanced_animation_turns_the_caret_animation_off_and_on() {
        let mut a = app();
        a.run("file.options", json!({"pane": "advanced"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        assert!(h.query_by_label("Animation").is_some(), "the section is there");
        h.get_by_label("Animate the caret (it glides and fades)").click();
        h.run_steps(4);
        assert!(!h.state().ui.caret_animation, "the checkbox turns it off");
        h.get_by_label("Animate the caret (it glides and fades)").click();
        h.run_steps(4);
        assert!(h.state().ui.caret_animation, "and on again");
        h.state_mut().run("ui.language", json!({"value": "es"})).unwrap();
        h.run_steps(4);
        assert!(h.query_by_label("Animación").is_some() && h.query_by_label("Animation").is_none());
    }
}

#[cfg(test)]
#[path = "window_tests/options.rs"]
mod window_options;
