//! Layout, Review and Mailings dialogs (#407): Line Numbers (Layout › Line Numbers › Line
//! Numbering Options…), Hyphenation (Hyphenation Options… and Manual…), Break (Word's Insert ›
//! Break dialog), Language (Review › Language), and Envelopes and Labels (Mailings › Create). Each
//! ends by running a command (`layout.lineNumbers`, `layout.hyphenation`,
//! `layout.manualHyphenation` with `caret.set` and `text.optionalHyphen`, `layout.break`,
//! `review.language`, `mailings.envelopes`, `mailings.labels`), so scripts and agents get the
//! same result without the dialog. Shown through
//! [`crate::dialogs::Dialog::Layout`].

use crate::widgets::SteadyPick as _;
use egui::{Ui, vec2};
use serde::Serialize;
use serde_json::{Value, json};

use doc4me_doc::section::{LineNumberRestart, NumFormat};
use doc4me_engine::cmd::mailings::{ENVELOPE_SIZES, LABEL_PRODUCTS};

use crate::theme::semibold;
use crate::{WordApp, options::MeasureExt as _};

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "form", rename_all = "camelCase")]
pub enum LayoutDialog {
    LineNumbers(LineNumbersForm),
    Hyphenation(HyphenationForm),
    ManualHyphenation(ManualForm),
    /// The break `layout.break` inserts (its `kind`).
    Break(String),
    PageNumberPosition(PageNumberForm),
    PageNumbers(PageNumbersForm),
    Language(LanguageForm),
    Envelopes(EnvelopeForm),
    Labels(LabelsForm),
}

impl LayoutDialog {
    pub fn name(&self) -> &'static str {
        match self {
            LayoutDialog::LineNumbers(_) => "lineNumbers",
            LayoutDialog::Hyphenation(_) => "hyphenation",
            LayoutDialog::ManualHyphenation(_) => "manualHyphenation",
            LayoutDialog::Break(_) => "insertBreak",
            LayoutDialog::PageNumberPosition(_) => "pageNumberPosition",
            LayoutDialog::PageNumbers(_) => "pageNumbers",
            LayoutDialog::Language(_) => "language",
            LayoutDialog::Envelopes(_) => "envelopes",
            LayoutDialog::Labels(_) => "labels",
        }
    }

    /// The window title (English; the caller translates it).
    pub fn title(&self) -> &'static str {
        match self {
            LayoutDialog::LineNumbers(_) => "Line Numbers",
            LayoutDialog::Hyphenation(_) => "Hyphenation",
            LayoutDialog::ManualHyphenation(_) => "Manual Hyphenation",
            LayoutDialog::Break(_) => "Breaks",
            LayoutDialog::PageNumberPosition(_) => "Page Number Position",
            LayoutDialog::PageNumbers(_) => "Page Number Format",
            LayoutDialog::Language(_) => "Language",
            LayoutDialog::Envelopes(_) => "Envelopes",
            LayoutDialog::Labels(_) => "Labels",
        }
    }
}

/// The dialog `ui.dialog` opens by `name`.
pub fn open(name: &str, app: &mut WordApp) -> Option<LayoutDialog> {
    Some(match name {
        "lineNumbers" => LayoutDialog::LineNumbers(LineNumbersForm::read(app)),
        "hyphenation" => LayoutDialog::Hyphenation(HyphenationForm::read(app)),
        "manualHyphenation" => LayoutDialog::ManualHyphenation(ManualForm::start(app)),
        "insertBreak" => LayoutDialog::Break("page".into()),
        "pageNumberPosition" => LayoutDialog::PageNumberPosition(PageNumberForm::read(app)),
        "pageNumbers" => LayoutDialog::PageNumbers(PageNumbersForm::read(app)),
        "language" => LayoutDialog::Language(LanguageForm::read(app)),
        "envelopes" => LayoutDialog::Envelopes(EnvelopeForm::read(app)),
        "labels" => LayoutDialog::Labels(LabelsForm::read(app)),
        _ => return None,
    })
}

/// Draws the dialog; returns true to close it.
pub fn body(app: &mut WordApp, ui: &mut Ui, d: &mut LayoutDialog) -> bool {
    match d {
        LayoutDialog::LineNumbers(f) => line_numbers_ui(app, ui, f),
        LayoutDialog::Hyphenation(f) => hyphenation_ui(app, ui, f),
        LayoutDialog::ManualHyphenation(f) => manual_ui(app, ui, f),
        LayoutDialog::Break(kind) => break_ui(app, ui, kind),
        LayoutDialog::PageNumberPosition(f) => page_number_ui(app, ui, f),
        LayoutDialog::PageNumbers(f) => page_numbers_ui(app, ui, f),
        LayoutDialog::Language(f) => language_ui(app, ui, f),
        LayoutDialog::Envelopes(f) => envelopes_ui(app, ui, f),
        LayoutDialog::Labels(f) => labels_ui(app, ui, f),
    }
}

/// The accent button and Cancel; returns (ok, cancel).
fn buttons(ui: &mut Ui, ok: &str, ok_enabled: bool) -> (bool, bool) {
    let mut r = (false, false);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                r.1 = true;
            }
            let okb = ui.add_enabled(ok_enabled, crate::widgets::primary_button(ui, tl!(ok)));
            if okb.clicked() {
                r.0 = true;
            }
        });
    });
    r
}

fn heading(ui: &mut Ui, s: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!(s)).font(semibold(12.5)));
}

/// Runs a dialog's command; a refusal shows in the status bar and keeps the dialog open.
fn run(app: &mut WordApp, id: &str, params: Value) -> bool {
    match app.run(id, params) {
        Ok(_) => true,
        Err(e) => {
            app.status(e);
            false
        }
    }
}

fn unit() -> doc4me_geom::Unit {
    crate::options::unit()
}

// ---------------------------------------------------------------------------------------------
// Page Number Position

/// The page number's placement in the selected section, with distances in the interface unit.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageNumberForm {
    pub top: bool,
    pub from_edge: f32,
    /// `left`, `center` or `right`.
    pub horizontal: String,
    pub from_side: f32,
    /// No number on the section's first page (Different First Page).
    pub hide_first: bool,
}

impl PageNumberForm {
    /// The section's positioned number, or 1" from its top and right edges.
    pub fn read(app: &mut WordApp) -> PageNumberForm {
        let per_unit = unit().pt_per_unit();
        let current = doc4me_engine::cmd::insert::page_number_placement(&mut app.session);
        let get = |key: &str| current.as_ref().and_then(|v| v.get(key).cloned());
        PageNumberForm {
            top: get("vertical").and_then(|v| v.as_str().map(|v| v == "top")).unwrap_or(true),
            from_edge: get("fromEdge").and_then(|v| v.as_f64()).unwrap_or(72.0) as f32 / per_unit,
            horizontal: get("horizontal").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "right".into()),
            from_side: get("fromSide").and_then(|v| v.as_f64()).unwrap_or(72.0) as f32 / per_unit,
            hide_first: get("firstPage").and_then(|v| v.as_bool()).is_some_and(|first| !first),
        }
    }

    /// Parameters for `layout.pageNumberPosition`, always sent in points.
    pub fn params(&self) -> Value {
        let per_unit = unit().pt_per_unit();
        json!({
            "vertical": if self.top { "top" } else { "bottom" },
            "fromEdge": (self.from_edge * per_unit).max(0.0),
            "horizontal": self.horizontal,
            "fromSide": (self.from_side * per_unit).max(0.0),
            "firstPage": !self.hide_first,
        })
    }
}

fn page_number_ui(app: &mut WordApp, ui: &mut Ui, f: &mut PageNumberForm) -> bool {
    ui.set_min_width(510.0);
    let section = doc4me_engine::cmd::insert::page_number_section(&mut app.session);
    let (page_w, page_h) = (section.page_w.max(1.0), section.page_h.max(1.0));
    fn length(value: &mut f32, max_pt: f32) -> crate::numfield::NumField<'_> {
        crate::numfield::NumField::new(value).speed(0.01).range(0.0..=max_pt / unit().pt_per_unit()).measure(unit()).max_decimals(2)
    }
    ui.label(egui::RichText::new(tl!("Place the page number at a set distance from the edges of the paper.")).weak());
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            heading(ui, "Vertical");
            egui::Grid::new("page_number_position_vertical").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(tl!("From:"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut f.top, true, tl!("Top edge"));
                    ui.radio_value(&mut f.top, false, tl!("Bottom edge"));
                });
                ui.end_row();
                ui.label(tl!("Distance:"));
                ui.add(length(&mut f.from_edge, page_h));
                ui.end_row();
            });
            ui.label(egui::RichText::new(tl!("Measured to the baseline of the number.")).small().weak());
            heading(ui, "Horizontal");
            egui::Grid::new("page_number_position_horizontal").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(tl!("Position:"));
                ui.horizontal(|ui| {
                    for (value, label) in [("left", "Left"), ("center", "Center"), ("right", "Right")] {
                        if ui.radio(f.horizontal == value, tl!(label)).clicked() {
                            f.horizontal = value.into();
                        }
                    }
                });
                ui.end_row();
                ui.label(tl!("Distance:"));
                ui.add_enabled(f.horizontal != "center", length(&mut f.from_side, page_w));
                ui.end_row();
            });
            let side = match f.horizontal.as_str() {
                "left" => "Measured from the left edge to the start of the number.",
                "center" => "Centred across the page.",
                _ => "Measured from the right edge to the end of the number.",
            };
            ui.label(egui::RichText::new(tl!(side)).small().weak());
            ui.add_space(6.0);
            ui.checkbox(&mut f.hide_first, tl!("Don't show on the first page of the section"));
        });
        ui.add_space(12.0);
        page_number_preview(ui, f, page_w, page_h);
    });
    let (ok, cancel) = buttons(ui, "OK", true);
    if ok {
        return run(app, "layout.pageNumberPosition", f.params());
    }
    cancel
}

// ---------------------------------------------------------------------------------------------
// Page Number Format

/// How the pages of a section are numbered (`layout.pageNumberFormat`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageNumbersForm {
    /// The number format by its file name (`decimal`, `upperRoman`, …).
    pub format: String,
    /// Number on from the section before.
    pub continues: bool,
    pub start: u32,
}

/// The highest page number a section can start at.
const MAX_START: u32 = 100_000;

/// The formats offered: one a document brings that is none of them is offered too.
const PAGE_FORMATS: [NumFormat; 8] = [
    NumFormat::Decimal,
    NumFormat::NumberInDash,
    NumFormat::LowerLetter,
    NumFormat::UpperLetter,
    NumFormat::LowerRoman,
    NumFormat::UpperRoman,
    NumFormat::ThaiNumbers,
    NumFormat::ThaiLetters,
];

/// A format by its first numbers: `i, ii, iii, …`.
fn format_sample(format: NumFormat) -> String {
    format!("{}, {}, {}, …", format.format(1), format.format(2), format.format(3))
}

impl PageNumbersForm {
    /// The numbering of the section being edited.
    pub fn read(app: &mut WordApp) -> PageNumbersForm {
        let section = doc4me_engine::cmd::page::sect_here(&mut app.session);
        PageNumbersForm {
            format: section.page_num_format.ooxml().to_string(),
            continues: section.page_num_start.is_none(),
            start: section.page_num_start.unwrap_or(1).min(MAX_START),
        }
    }

    /// `layout.pageNumberFormat` parameters: `start` is null for pages that number on.
    pub fn params(&self) -> Value {
        json!({"format": self.format, "start": if self.continues { Value::Null } else { json!(self.start) }})
    }
}

/// The page number typed as `text`: a whole number in any digits, or a number as `format` writes
/// it, a Roman numeral or a letter (`iv`, `b`). `None` for anything else, a fraction too.
fn parse_page_start(text: &str, format: NumFormat) -> Option<u32> {
    // Letters and numerals are looked up, so only as far as Roman numerals go.
    const FAR: u32 = 3999;
    let text = text.trim().trim_matches('-').trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    let digits = doc4me_geom::ascii_digits(&text);
    if digits.chars().all(|c| c.is_ascii_digit()) {
        return digits.parse().ok();
    }
    [format, NumFormat::LowerRoman, NumFormat::LowerLetter, NumFormat::ThaiLetters]
        .into_iter()
        .find_map(|f| (1..=FAR).find(|n| f.format(*n).to_lowercase() == text))
}

fn page_numbers_ui(app: &mut WordApp, ui: &mut Ui, f: &mut PageNumbersForm) -> bool {
    ui.set_min_width(300.0);
    let format = NumFormat::from_ooxml(&f.format);
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Number format:"));
        egui::ComboBox::from_id_salt("page_number_format")
            .width(150.0)
            .selected_text(format_sample(format))
            .show_ui(ui, |ui| {
                let own = Some(format).filter(|f| !PAGE_FORMATS.contains(f));
                for choice in PAGE_FORMATS.into_iter().chain(own) {
                    ui.pick_value(&mut f.format, choice.ooxml().to_string(), format_sample(choice));
                }
            })
            .response
            .labelled_by(label.id);
    });
    heading(ui, "Page numbering");
    ui.radio_value(&mut f.continues, true, tl!("Continue from previous section"));
    ui.horizontal(|ui| {
        ui.radio_value(&mut f.continues, false, tl!("Start at:"));
        // The number is shown as the pages will show it; typing one is choosing to start at it.
        let mut start = f.start;
        let field = crate::numfield::NumField::new(&mut start)
            .range(0..=MAX_START)
            .width(80.0)
            .spinner()
            .custom_formatter(move |n, _| if n >= 1.0 { format.format(n.min(f64::from(MAX_START)) as u32) } else { "0".into() })
            .custom_parser(move |text| parse_page_start(text, format).map(f64::from));
        let r = ui.add(field);
        crate::widgets::name_field(&r, tl!("Start at:"));
        if r.changed() {
            f.start = start;
            f.continues = false;
        }
    });
    let (ok, cancel) = buttons(ui, "OK", true);
    if ok {
        return run(app, "layout.pageNumberFormat", f.params());
    }
    cancel
}

/// A page preview with the number and its offsets from the paper edges.
fn page_number_preview(ui: &mut Ui, f: &PageNumberForm, page_w: f32, page_h: f32) {
    let tokens = crate::theme::Tokens::get(ui.ctx());
    let h = 170.0;
    let w = (h * page_w / page_h).clamp(60.0, 200.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let page = r.shrink(2.0);
    ui.painter().rect(page, 2.0, egui::Color32::WHITE, egui::Stroke::new(1.0, tokens.border_strong), egui::StrokeKind::Middle);
    let scale = page.width() / page_w;
    let per_unit = unit().pt_per_unit();
    let edge = (f.from_edge * per_unit * scale).clamp(0.0, page.height());
    let side = (f.from_side * per_unit * scale).clamp(0.0, page.width());
    let baseline = if f.top { page.top() + edge } else { page.bottom() - edge };
    let galley = ui.painter().layout_no_wrap("12".into(), egui::FontId::proportional(8.5), egui::Color32::BLACK);
    let text_width = galley.size().x;
    let x = match f.horizontal.as_str() {
        "left" => page.left() + side,
        "center" => page.center().x - text_width / 2.0,
        _ => page.right() - side - text_width,
    };
    for i in 0..9 {
        let y = page.top() + page.height() * (0.3 + i as f32 * 0.055);
        ui.painter().line_segment(
            [egui::pos2(page.left() + page.width() * 0.18, y), egui::pos2(page.right() - page.width() * 0.18, y)],
            egui::Stroke::new(1.0, egui::Color32::from_gray(205)),
        );
    }
    let dim = egui::Stroke::new(1.0, tokens.accent.gamma_multiply(0.7));
    let x_mid = x + text_width / 2.0;
    let page_edge = if f.top { page.top() } else { page.bottom() };
    ui.painter().line_segment([egui::pos2(x_mid, page_edge), egui::pos2(x_mid, baseline)], dim);
    match f.horizontal.as_str() {
        "left" => {
            ui.painter().line_segment([egui::pos2(page.left(), baseline - 4.0), egui::pos2(x, baseline - 4.0)], dim);
        }
        "right" => {
            ui.painter().line_segment([egui::pos2(x + text_width, baseline - 4.0), egui::pos2(page.right(), baseline - 4.0)], dim);
        }
        _ => {}
    }
    ui.painter().galley(egui::pos2(x, baseline - galley.size().y * 0.8), galley, egui::Color32::BLACK);
    ui.painter().line_segment([egui::pos2(x - 2.0, baseline), egui::pos2(x + text_width + 2.0, baseline)], egui::Stroke::new(1.0, tokens.accent));
}

// ---------------------------------------------------------------------------------------------
// Break

/// Word's Break dialog: the break types, then the section break types (named as in Layout ›
/// Breaks).
const BREAKS: [(&str, &str); 3] = [("page", "Page"), ("column", "Column"), ("textWrapping", "Text Wrapping")];
const SECTION_BREAKS: [(&str, &str); 4] =
    [("nextPage", "Next Page"), ("continuous", "Continuous"), ("evenPage", "Even Page"), ("oddPage", "Odd Page")];

fn break_ui(app: &mut WordApp, ui: &mut Ui, kind: &mut String) -> bool {
    heading(ui, "Page Breaks");
    for (k, label) in BREAKS {
        ui.radio_value(kind, k.to_string(), tl!(label));
    }
    heading(ui, "Section Breaks");
    for (k, label) in SECTION_BREAKS {
        ui.radio_value(kind, k.to_string(), tl!(label));
    }
    let (ok, cancel) = buttons(ui, "OK", true);
    if ok || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        return run(app, "layout.break", json!({"kind": kind}));
    }
    cancel
}

// ---------------------------------------------------------------------------------------------
// Line Numbers

/// The Line Numbers dialog's fields. `distance` is in the interface unit.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineNumbersForm {
    pub on: bool,
    pub start: u32,
    /// From text: automatic, or `distance`.
    pub auto_distance: bool,
    pub distance: f32,
    pub count_by: u32,
    /// `restartPage`, `restartSection` or `continuous`.
    pub restart: String,
}

impl LineNumbersForm {
    pub fn read(app: &WordApp) -> LineNumbersForm {
        let sp = doc4me_engine::cmd::page::sect(&app.session);
        let l = sp.line_numbers.clone();
        let cur = l.clone().unwrap_or_default();
        LineNumbersForm {
            on: l.is_some(),
            start: cur.start.max(1),
            auto_distance: cur.distance <= 0.0,
            distance: if cur.distance > 0.0 { cur.distance / unit().pt_per_unit() } else { 0.25 * 72.0 / unit().pt_per_unit() },
            count_by: cur.count_by.max(1),
            restart: match cur.restart {
                LineNumberRestart::Page => "restartPage",
                LineNumberRestart::Section => "restartSection",
                LineNumberRestart::Continuous => "continuous",
            }
            .into(),
        }
    }

    /// `layout.lineNumbers` parameters.
    pub fn params(&self) -> Value {
        if !self.on {
            return json!({"value": "none"});
        }
        let distance = if self.auto_distance { 0.0 } else { (self.distance * unit().pt_per_unit()).max(0.0) };
        json!({"value": self.restart, "start": self.start, "countBy": self.count_by, "distance": distance})
    }
}

fn line_numbers_ui(app: &mut WordApp, ui: &mut Ui, f: &mut LineNumbersForm) -> bool {
    ui.checkbox(&mut f.on, tl!("Add line numbering"));
    ui.add_enabled_ui(f.on, |ui| {
        egui::Grid::new("lnum").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            ui.label(tl!("Start at:"));
            ui.add(egui::DragValue::new(&mut f.start).range(1..=32_767).clamp_existing_to_range(false));
            ui.end_row();
            ui.label(tl!("From text:"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut f.auto_distance, tl!("Auto"));
                ui.add_enabled(
                    !f.auto_distance,
                    egui::DragValue::new(&mut f.distance)
                        .speed(0.01)
                        .range(0.0..=22.0 * 72.0 / unit().pt_per_unit())
                        .clamp_existing_to_range(false)
                        .measure(unit())
                        .max_decimals(2),
                );
            });
            ui.end_row();
            ui.label(tl!("Count by:"));
            ui.add(egui::DragValue::new(&mut f.count_by).range(1..=100).clamp_existing_to_range(false));
            ui.end_row();
        });
        heading(ui, "Numbering:");
        for (v, l) in [("restartPage", "Restart Each Page"), ("restartSection", "Restart Each Section"), ("continuous", "Continuous")] {
            ui.radio_value(&mut f.restart, v.to_string(), tl!(l));
        }
    });
    let (ok, cancel) = buttons(ui, "OK", true);
    if ok {
        return run(app, "layout.lineNumbers", f.params());
    }
    cancel
}

// ---------------------------------------------------------------------------------------------
// Hyphenation

/// The Hyphenation dialog's fields. `zone` is in the interface unit; `limit` 0 = no limit.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HyphenationForm {
    pub auto: bool,
    pub caps: bool,
    pub zone: f32,
    pub limit: u32,
}

impl HyphenationForm {
    pub fn read(app: &WordApp) -> HyphenationForm {
        let s = &app.session.doc.settings;
        HyphenationForm {
            auto: s.auto_hyphenation,
            caps: s.hyphenate_caps,
            zone: s.hyphenation_zone.max(0.0) / unit().pt_per_unit(),
            limit: s.consecutive_hyphen_limit,
        }
    }

    /// `layout.hyphenation` parameters.
    pub fn params(&self) -> Value {
        json!({"value": self.auto, "caps": self.caps, "zone": (self.zone * unit().pt_per_unit()).max(0.0), "limit": self.limit})
    }
}

fn hyphenation_ui(app: &mut WordApp, ui: &mut Ui, f: &mut HyphenationForm) -> bool {
    ui.checkbox(&mut f.auto, tl!("Automatically hyphenate document"));
    ui.checkbox(&mut f.caps, tl!("Hyphenate words in CAPS"));
    egui::Grid::new("hyph").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Hyphenation zone:"));
        ui.add(
            egui::DragValue::new(&mut f.zone)
                .speed(0.01)
                .range(0.0..=22.0 * 72.0 / unit().pt_per_unit())
                .clamp_existing_to_range(false)
                .measure(unit())
                .max_decimals(2),
        );
        ui.end_row();
        ui.label(tl!("Limit consecutive hyphens to:"));
        let no_limit = tl!("No limit").to_string();
        ui.add(
            egui::DragValue::new(&mut f.limit)
                .range(0..=99)
                .clamp_existing_to_range(false)
                .custom_formatter(move |n, _| if n < 0.5 { no_limit.clone() } else { format!("{n:.0}") }),
        );
        ui.end_row();
    });
    ui.add_space(6.0);
    let manual = ui.button(tl!("Manual…")).clicked();
    let (ok, cancel) = buttons(ui, "OK", true);
    if (ok || manual) && !run(app, "layout.hyphenation", f.params()) {
        return false;
    }
    // Manual… keeps what was set here and moves on to manual hyphenation.
    if manual {
        app.dialog = crate::dialogs::Dialog::open("manualHyphenation", app);
    }
    ok || cancel || manual
}

// ---------------------------------------------------------------------------------------------
// Manual hyphenation

/// One word at a time: where it may be hyphenated and where the hyphen goes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualForm {
    pub word: String,
    /// Where the word starts.
    pub pos: Value,
    /// Char indices a hyphen may go before.
    pub points: Vec<usize>,
    pub choice: usize,
    /// No more words.
    pub done: bool,
}

impl ManualForm {
    /// From the selection, or from the start of the document.
    pub fn start(app: &mut WordApp) -> ManualForm {
        let from = if app.session.sel.is_collapsed() { Value::Null } else { doc4me_engine::cmd::pos_json(&app.session.sel.ordered().0) };
        let from = if from.is_null() { json!({"block": 0, "off": 0}) } else { from };
        Self::next(app, from)
    }

    /// The next word from `from`.
    pub fn next(app: &mut WordApp, from: Value) -> ManualForm {
        let c = app.session.run("layout.manualHyphenation", &json!({"from": from})).unwrap_or_else(|_| json!({"done": true}));
        let points: Vec<usize> =
            c.get("points").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(|n| n as usize).collect()).unwrap_or_default();
        // The word is selected, so the page shows which one is asked about.
        if let (Some(pos), Some(word)) = (c.get("pos"), c.get("word").and_then(Value::as_str)) {
            let end = with_off(pos, pos.get("off").and_then(Value::as_u64).unwrap_or(0).saturating_add(word.len() as u64));
            let _ = app.session.run("select.range", &json!({"anchor": pos, "focus": end}));
        }
        ManualForm {
            word: c.get("word").and_then(Value::as_str).unwrap_or("").to_string(),
            pos: c.get("pos").cloned().unwrap_or(Value::Null),
            choice: c.get("suggest").and_then(Value::as_u64).map(|n| n as usize).or_else(|| points.last().copied()).unwrap_or(0),
            points,
            done: c.get("done").and_then(Value::as_bool).unwrap_or(false) || c.get("word").is_none(),
        }
    }

    /// The word's position plus `bytes`.
    fn at(&self, bytes: usize) -> Value {
        let off = self.pos.get("off").and_then(Value::as_u64).unwrap_or(0);
        with_off(&self.pos, off.saturating_add(bytes as u64))
    }

    fn byte_of(&self, ch: usize) -> usize {
        self.word.char_indices().nth(ch).map_or(self.word.len(), |(i, _)| i)
    }

    /// Yes: an optional hyphen at the chosen point, then the next word.
    pub fn accept(&mut self, app: &mut WordApp) {
        let at = self.at(self.byte_of(self.choice));
        if run(app, "caret.set", json!({"pos": at})) && run(app, "text.optionalHyphen", json!({})) {
            let after = self.at(self.word.len() + '\u{ad}'.len_utf8());
            *self = Self::next(app, after);
        }
    }

    /// No: leave the word alone and go to the next one.
    pub fn skip(&mut self, app: &mut WordApp) {
        let after = self.at(self.word.len());
        *self = Self::next(app, after);
    }
}

/// A position (`{"story", "path", "off"}`) at another offset in the same paragraph.
fn with_off(pos: &Value, off: u64) -> Value {
    let mut p = pos.as_object().cloned().unwrap_or_default();
    p.insert("off".into(), json!(off));
    Value::Object(p)
}

fn manual_ui(app: &mut WordApp, ui: &mut Ui, f: &mut ManualForm) -> bool {
    if f.done {
        ui.label(tl!("Manual hyphenation is complete."));
        ui.add_space(8.0);
        return ui.button(tl!("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter));
    }
    ui.label(tl!("Hyphenate at:"));
    // The word with every possible break; the chosen one is the hyphen that will be inserted.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut from = 0;
        for pt in f.points.clone() {
            ui.label(egui::RichText::new(f.word.chars().skip(from).take(pt.saturating_sub(from)).collect::<String>()).size(16.0));
            if ui.pick_label(f.choice == pt, egui::RichText::new("-").size(16.0)).clicked() {
                f.choice = pt;
            }
            from = pt;
        }
        ui.label(egui::RichText::new(f.word.chars().skip(from).collect::<String>()).size(16.0));
    });
    ui.add_space(8.0);
    let mut close = false;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if ui.button(tl!("No")).clicked() {
                f.skip(app);
            }
            if ui.add(crate::widgets::primary_button(ui, tl!("Yes"))).clicked() {
                f.accept(app);
            }
        });
    });
    close
}

// ---------------------------------------------------------------------------------------------
// Language

/// Proofing languages offered, by BCP 47 tag, with their English names (translated for display).
pub const LANGUAGES: [(&str, &str); 30] = [
    ("en-US", "English (United States)"),
    ("en-GB", "English (United Kingdom)"),
    ("de-DE", "German (Germany)"),
    ("fr-FR", "French (France)"),
    ("es-ES", "Spanish (Spain)"),
    ("es-MX", "Spanish (Mexico)"),
    ("it-IT", "Italian"),
    ("pt-BR", "Portuguese (Brazil)"),
    ("pt-PT", "Portuguese (Portugal)"),
    ("nl-NL", "Dutch"),
    ("sv-SE", "Swedish"),
    ("da-DK", "Danish"),
    ("nb-NO", "Norwegian (Bokmål)"),
    ("fi-FI", "Finnish"),
    ("et-EE", "Estonian"),
    ("pl-PL", "Polish"),
    ("cs-CZ", "Czech"),
    ("uk-UA", "Ukrainian"),
    ("ru-RU", "Russian"),
    ("sr-Cyrl-RS", "Serbian (Cyrillic)"),
    ("sr-Latn-RS", "Serbian (Latin)"),
    ("el-GR", "Greek"),
    ("tr-TR", "Turkish"),
    ("ja-JP", "Japanese"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
    ("ko-KR", "Korean"),
    ("th-TH", "Thai"),
    ("ar-SA", "Arabic"),
    ("he-IL", "Hebrew"),
];

/// The Language dialog's fields.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageForm {
    pub lang: String,
    pub no_proof: bool,
    pub detect: bool,
    /// Mark all of the document's text, not only the selection.
    pub whole: bool,
    /// The language and Do not check at the caret when the dialog opened, and whether the box was
    /// clicked since: the whole document takes only what was changed here.
    #[serde(skip)]
    was: (String, bool),
    #[serde(skip)]
    proof_clicked: bool,
}

impl LanguageForm {
    pub fn read(app: &WordApp) -> LanguageForm {
        let s = &app.session;
        let style = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.as_deref());
        let here = s.doc.styles.resolve_char(style, &s.caret_props());
        let lang = here.lang.unwrap_or_else(|| "en-US".into());
        let was = (lang.clone(), here.no_proof);
        LanguageForm { lang, no_proof: here.no_proof, detect: s.prefs.detect_language, whole: false, was, proof_clicked: false }
    }

    /// `review.language` parameters for OK.
    pub fn params(&self) -> Value {
        if !self.whole {
            return json!({"lang": self.lang, "noProof": self.no_proof, "detect": self.detect, "scope": "selection"});
        }
        // Text of other languages, or left unchecked (code), stays so unless that is what changed.
        let mut v = json!({"detect": self.detect, "scope": "document"});
        let proof = self.proof_clicked || self.no_proof != self.was.1;
        if proof {
            v["noProof"] = json!(self.no_proof);
        }
        if !proof || !self.lang.eq_ignore_ascii_case(&self.was.0) {
            v["lang"] = json!(self.lang);
        }
        v
    }
}

/// A language's name in the interface language (the tag itself when we don't know it).
fn language_name(tag: &str) -> String {
    LANGUAGES
        .iter()
        .find(|(t, _)| t.eq_ignore_ascii_case(tag))
        .map(|(_, n)| tl!(n).to_string())
        .or_else(|| doc4me_engine::proof::packs::find(&tag.to_ascii_lowercase()).map(|pack| pack.name.to_string()))
        .unwrap_or_else(|| tag.to_string())
}

fn language_ui(app: &mut WordApp, ui: &mut Ui, f: &mut LanguageForm) -> bool {
    ui.label(tl!(if f.whole { "Mark the whole document as:" } else { "Mark selected text as:" }));
    let mut list: Vec<(String, String)> = LANGUAGES.iter().map(|(t, _)| (t.to_string(), language_name(t))).collect();
    list.extend(
        doc4me_engine::proof::packs::PACKS
            .iter()
            .filter(|pack| !LANGUAGES.iter().any(|(tag, _)| tag.eq_ignore_ascii_case(pack.locale)))
            .map(|pack| (pack.locale.to_string(), pack.name.to_string())),
    );
    if !list.iter().any(|(tag, _)| tag.eq_ignore_ascii_case(&f.lang)) {
        list.push((f.lang.clone(), f.lang.clone()));
    }
    list.sort_by_key(|a| a.1.to_lowercase());
    egui::Frame::NONE.stroke(egui::Stroke::new(1.0, crate::theme::Tokens::get(ui.ctx()).border_strong)).inner_margin(4.0).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(220.0).min_scrolled_height(220.0).show(ui, |ui| {
            ui.set_min_width(300.0);
            for (tag, name) in &list {
                let on = f.lang.eq_ignore_ascii_case(tag);
                let r = ui.pick_label(on, name.as_str());
                if r.clicked() {
                    f.lang = tag.clone();
                }
            }
        });
    });
    ui.add_space(4.0);
    ui.checkbox(&mut f.whole, tl!("Whole document"));
    f.proof_clicked |= ui.checkbox(&mut f.no_proof, tl!("Do not check spelling or grammar")).changed();
    ui.checkbox(&mut f.detect, tl!("Detect language automatically"));
    ui.add_space(4.0);
    let set_default = ui.button(tl!("Set As Default")).clicked();
    if set_default && run(app, "review.language", json!({"lang": f.lang, "default": true, "detect": f.detect})) {
        if let Err(error) = app.run("review.language.preferred", json!({"lang": f.lang})) {
            app.status(error);
        } else {
            app.status(crate::i18n::fmt(tl!("{language} is now the document's default language."), &[("language", &language_name(&f.lang))]));
        }
    }
    let (ok, cancel) = buttons(ui, "OK", true);
    if ok {
        return run(app, "review.language", f.params());
    }
    cancel
}

// ---------------------------------------------------------------------------------------------
// Envelopes

/// The Envelopes dialog's fields. `size` indexes [`ENVELOPE_SIZES`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvelopeForm {
    pub delivery: String,
    pub ret: String,
    pub omit_return: bool,
    pub size: usize,
    /// What Font… set for each address (`CharProps`, as `mailings.envelopes` takes it).
    pub delivery_font: serde_json::Map<String, Value>,
    pub return_font: serde_json::Map<String, Value>,
}

impl EnvelopeForm {
    /// The delivery address starts as the selected text (an address in the letter).
    pub fn read(app: &WordApp) -> EnvelopeForm {
        let sel = if app.session.sel.is_collapsed() { String::new() } else { app.session.selected_text() };
        EnvelopeForm {
            delivery: sel.trim().replace("\r\n", "\n").replace('\r', "\n"),
            ret: String::new(),
            omit_return: false,
            size: 0,
            delivery_font: Default::default(),
            return_font: Default::default(),
        }
    }

    /// `mailings.envelopes` parameters; `add` puts the envelope at the start of this document.
    pub fn params(&self, add: bool) -> Value {
        let size = ENVELOPE_SIZES.get(self.size).map_or("Envelope #10", |s| s.0);
        let ret = if self.omit_return { "" } else { self.ret.as_str() };
        let mut v = json!({"delivery": self.delivery, "return": ret, "size": size, "add": add});
        for (k, font) in [("deliveryFont", &self.delivery_font), ("returnFont", &self.return_font)] {
            if !font.is_empty() {
                v[k] = Value::Object(font.clone());
            }
        }
        v
    }
}

fn envelopes_ui(app: &mut WordApp, ui: &mut Ui, f: &mut EnvelopeForm) -> bool {
    // Font… (Word's Envelope Address and Envelope Return font dialogs): the Font dialog, then
    // back here.
    let mut font = None;
    ui.horizontal(|ui| {
        ui.label(tl!("Delivery address:"));
        if ui.button(tl!("Font…")).clicked() {
            font = Some(false);
        }
    });
    ui.add(crate::widgets::text_box(&mut f.delivery).desired_rows(4).desired_width(340.0));
    ui.horizontal(|ui| {
        ui.label(tl!("Return address:"));
        ui.checkbox(&mut f.omit_return, tl!("Omit"));
        if ui.add_enabled(!f.omit_return, egui::Button::new(tl!("Font…"))).clicked() {
            font = Some(true);
        }
    });
    if let Some(ret) = font {
        crate::style_format::open_envelope_font(app, f.clone(), ret);
        return true;
    }
    ui.add_enabled(!f.omit_return, crate::widgets::text_box(&mut f.ret).desired_rows(3).desired_width(340.0));
    ui.horizontal(|ui| {
        ui.label(tl!("Envelope size:"));
        let label = |i: usize| ENVELOPE_SIZES.get(i).map(|(n, w, h)| envelope_label(n, *w, *h)).unwrap_or_default();
        egui::ComboBox::from_id_salt("env_size").selected_text(label(f.size)).width(220.0).show_ui(ui, |ui| {
            for i in 0..ENVELOPE_SIZES.len() {
                ui.pick_value(&mut f.size, i, label(i));
            }
        });
    });
    let ready = !f.delivery.trim().is_empty();
    ui.add_space(8.0);
    let (mut add, mut new, mut cancel) = (false, false, false);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            cancel = ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            new = ui.add_enabled(ready, egui::Button::new(tl!("New Document"))).clicked();
            add = ui.add_enabled(ready, crate::widgets::primary_button(ui, tl!("Add to Document"))).clicked();
        });
    });
    if add || new {
        return run(app, "mailings.envelopes", f.params(add));
    }
    cancel
}

/// `DL  110 × 220 mm` / `#10  4.13 × 9.5 in`: metric sizes in millimetres, the others in inches.
pub(crate) fn envelope_label(name: &str, w: f32, h: f32) -> String {
    let short = name.strip_prefix("Envelope ").unwrap_or(name);
    if short.starts_with('#') || short == "Monarch" {
        let i = |pt: f32| ((pt / 72.0) * 100.0).round() / 100.0;
        let shown = |pt: f32| crate::options::localized(&i(pt).to_string());
        let size = crate::i18n::fmt(tl!("{w} × {h} in"), &[("w", &shown(h)), ("h", &shown(w))]);
        format!("{short}   {size}")
    } else {
        let mm = |pt: f32| (pt * 25.4 / 72.0).round();
        let size = crate::i18n::fmt(tl!("{w} × {h} mm"), &[("w", &mm(h).to_string()), ("h", &mm(w).to_string())]);
        format!("{short}   {size}")
    }
}

// ---------------------------------------------------------------------------------------------
// Labels

/// The Labels dialog's fields. `product` indexes [`LABEL_PRODUCTS`]; `row`/`col` count from 1.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelsForm {
    pub text: String,
    pub product: usize,
    pub single: bool,
    pub row: usize,
    pub col: usize,
    /// One label per recipient (when a recipient list is loaded).
    pub recipients: bool,
}

impl LabelsForm {
    pub fn read(app: &WordApp) -> LabelsForm {
        let sel = if app.session.sel.is_collapsed() { String::new() } else { app.session.selected_text() };
        LabelsForm {
            text: sel.trim().replace("\r\n", "\n").replace('\r', "\n"),
            product: 0,
            single: false,
            row: 1,
            col: 1,
            recipients: !app.session.merge.rows.is_empty(),
        }
    }

    /// `mailings.labels` parameters.
    pub fn params(&self) -> Value {
        let id = LABEL_PRODUCTS.get(self.product).map_or("letter-3x10", |p| p.id);
        let mut v = json!({"text": self.text, "product": id, "fromRecipients": self.recipients && !self.single});
        if self.single {
            v["single"] = json!({"row": self.row, "col": self.col});
        }
        v
    }
}

/// `Address labels, 3 × 10, 2.625" × 1" (Letter)`.
fn product_label(i: usize) -> String {
    let Some(p) = LABEL_PRODUCTS.get(i) else { return String::new() };
    let kind = match p.kind {
        "shipping" => tl!("Shipping labels"),
        "return" => tl!("Return address labels"),
        _ => tl!("Address labels"),
    };
    let paper = tl!(p.paper);
    format!("{kind}, {} × {}, {} ({paper})", p.cols, p.rows, p.size_text())
}

fn labels_ui(app: &mut WordApp, ui: &mut Ui, f: &mut LabelsForm) -> bool {
    let has_recipients = !app.session.merge.rows.is_empty();
    if has_recipients {
        ui.checkbox(&mut f.recipients, tl!("One label per recipient"));
    }
    ui.add_enabled_ui(!(has_recipients && f.recipients && !f.single), |ui| {
        ui.label(tl!("Address:"));
        ui.add(crate::widgets::text_box(&mut f.text).desired_rows(4).desired_width(340.0));
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Label:"));
        egui::ComboBox::from_id_salt("label_product").selected_text(product_label(f.product)).width(300.0).show_ui(ui, |ui| {
            for i in 0..LABEL_PRODUCTS.len() {
                ui.pick_value(&mut f.product, i, product_label(i));
            }
        });
    });
    let (rows, cols) = LABEL_PRODUCTS.get(f.product).map_or((1, 1), |p| (p.rows, p.cols));
    heading(ui, "Print");
    ui.radio_value(&mut f.single, false, tl!("Full page of the same label"));
    ui.horizontal(|ui| {
        ui.radio_value(&mut f.single, true, tl!("Single label"));
        ui.add_enabled_ui(f.single, |ui| {
            ui.label(tl!("Row:"));
            ui.add(egui::DragValue::new(&mut f.row).range(1..=rows).clamp_existing_to_range(false));
            ui.label(tl!("Column:"));
            ui.add(egui::DragValue::new(&mut f.col).range(1..=cols).clamp_existing_to_range(false));
        });
    });
    f.row = f.row.clamp(1, rows.max(1));
    f.col = f.col.clamp(1, cols.max(1));
    let ready = (has_recipients && f.recipients && !f.single) || !f.text.trim().is_empty();
    let (ok, cancel) = buttons(ui, "New Document", ready);
    if ok {
        return run(app, "mailings.labels", f.params());
    }
    cancel
}

#[cfg(test)]
mod tests {
    use doc4me_engine::Session;
    use serde_json::json;

    use super::*;
    use crate::dialogs::Dialog;
    use crate::{Services, WordApp};

    fn app() -> WordApp {
        WordApp::new(Session::new(doc4me_doc::Document::from_text("Dear Jo,\nThanks.")), Services::default())
    }

    fn form(a: &mut WordApp) -> LayoutDialog {
        let Some(Dialog::Layout(d)) = a.dialog.take() else { panic!("no dialog: {:?}", a.dialog) };
        *d
    }

    #[test]
    fn page_starts_are_read_in_the_numbers_own_format() {
        use NumFormat as F;
        for (text, format, want) in [
            ("5", F::Decimal, Some(5)),
            (" 12 ", F::LowerRoman, Some(12)),
            ("๑๒", F::ThaiNumbers, Some(12)),
            ("iv", F::Decimal, Some(4)),
            ("C", F::UpperRoman, Some(100)),
            ("C", F::UpperLetter, Some(3)),
            ("aa", F::LowerLetter, Some(27)),
            ("ค", F::ThaiLetters, Some(3)),
            ("- 4 -", F::NumberInDash, Some(4)),
            ("0", F::Decimal, Some(0)),
            ("5.5", F::Decimal, None),
            ("-", F::Decimal, None),
            ("", F::Decimal, None),
            ("iiv", F::Decimal, None),
            ("99999999999", F::Decimal, None),
            ("page 3", F::Decimal, None),
        ] {
            assert_eq!(parse_page_start(text, format), want, "{text:?} as {format:?}");
        }
    }

    /// The language set as the default is there for new documents after a restart.
    #[test]
    fn the_default_language_survives_a_restart() {
        use egui_kittest::kittest::Queryable as _;
        let mut a = app();
        a.run("ui.dialog", json!({"name": "language"})).unwrap();
        let LayoutDialog::Language(mut f) = form(&mut a) else { panic!("language") };
        (f.lang, f.detect) = ("fr-FR".into(), false);
        a.dialog = Some(Dialog::Layout(Box::new(LayoutDialog::Language(f))));
        let mut h = crate::window_app::harness(a);
        h.run_steps(3);
        h.get_by_label("Set As Default").click();
        h.run_steps(3);
        h.get_by_label("OK").click();
        h.run_steps(3);
        let saved = serde_json::to_string(&h.state().prefs()).unwrap();
        let mut b = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert_eq!(LanguageForm::read(&b).lang, "fr-FR");
        assert!(!b.session.prefs.detect_language && !b.session.can_undo());
        b.run("file.new", json!({})).unwrap();
        assert_eq!(LanguageForm::read(&b).lang, "fr-FR");
    }

    /// Envelope sizes in inches have the region's decimal separator.
    #[test]
    fn envelope_sizes_follow_the_region() {
        let mut a = app();
        let label = |i: &str| ENVELOPE_SIZES.iter().find(|s| s.0 == i).map(|(n, w, h)| envelope_label(n, *w, *h)).unwrap();
        for (region, ten) in [("en-US", "#10   4.13 × 9.5 in"), ("it-IT", "#10   4,13 × 9,5 in")] {
            a.run("file.options", json!({"region": region})).unwrap();
            a.logic(&egui::Context::default());
            assert_eq!((label("Envelope #10").as_str(), label("Envelope DL").as_str()), (ten, "DL   110 × 220 mm"));
        }
    }

    /// Language for the whole document takes only what was changed: text in other languages, and
    /// text left unchecked, stays as it is.
    #[test]
    fn the_whole_document_takes_only_what_was_changed() {
        let open = |a: &mut WordApp| {
            a.run("ui.dialog", json!({"name": "language"})).unwrap();
            let LayoutDialog::Language(mut f) = form(a) else { panic!("language") };
            assert_eq!(f.params()["scope"], "selection");
            f.whole = true;
            f
        };
        let langs = |a: &WordApp| {
            let p = a.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).unwrap().clone();
            [0, 5].map(|at| (p.props_of_char(at).lang.clone(), p.props_of_char(at).no_proof))
        };
        let start = || {
            let mut a = app();
            a.run("select.range", json!({"anchor": doc4me_doc::Pos::body(0, 5), "focus": doc4me_doc::Pos::body(0, 7)})).unwrap();
            a.run("review.language", json!({"lang": "fr-FR", "noProof": true})).unwrap();
            a.run("caret.docStart", json!({})).unwrap();
            a
        };
        let fr = || Some("fr-FR".to_string());

        // Another language: `Jo` is French no more, but still not checked.
        let mut a = start();
        let mut f = open(&mut a);
        f.lang = "th-TH".into();
        a.run("review.language", f.params()).unwrap();
        let th = Some("th-TH".to_string());
        assert_eq!(langs(&a), [(th.clone(), Some(false)), (th, Some(true))].map(|(l, n)| (l, n.filter(|n| *n))));

        // Do not check alone: every language stays.
        let mut a = start();
        let mut f = open(&mut a);
        f.no_proof = true;
        a.run("review.language", f.params()).unwrap();
        let [first, jo] = langs(&a);
        assert_eq!((first.1, jo), (Some(true), (fr(), Some(true))));

        // Clicked and clicked back asks for checking everywhere.
        let mut a = start();
        let mut f = open(&mut a);
        f.proof_clicked = true;
        a.run("review.language", f.params()).unwrap();
        let [_, jo] = langs(&a);
        assert_eq!((jo.0, jo.1.unwrap_or(false)), (fr(), false));

        // Nothing changed: the language at the caret goes to all of it, as OK on a selection does.
        let mut a = start();
        let f = open(&mut a);
        assert!(f.params().get("noProof").is_none());
        a.run("review.language", f.params()).unwrap();
        let [first, jo] = langs(&a);
        assert_eq!((jo.0, jo.1), (first.0, Some(true)));
    }

    /// #407: Line Numbering Options… opens with the section's numbering and OK sets every
    /// option; Hyphenation Options sets the document's hyphenation settings.
    #[test]
    fn line_numbers_and_hyphenation_options_apply() {
        let mut a = app();
        a.run("ui.dialog", json!({"name": "lineNumbers"})).unwrap();
        let LayoutDialog::LineNumbers(mut f) = form(&mut a) else { panic!("line numbers") };
        assert!(!f.on && f.auto_distance && f.restart == "restartPage");
        f.on = true;
        f.start = 10;
        f.count_by = 5;
        f.restart = "continuous".into();
        a.run("layout.lineNumbers", f.params()).unwrap();
        let l = a.session.doc.last_section.line_numbers.clone().unwrap();
        assert_eq!((l.start, l.count_by, l.distance, l.restart), (10, 5, 0.0, LineNumberRestart::Continuous));
        a.run("ui.dialog", json!({"name": "lineNumbers"})).unwrap();
        assert!(matches!(form(&mut a), LayoutDialog::LineNumbers(f) if f.on && f.start == 10 && f.restart == "continuous"));

        a.run("ui.dialog", json!({"name": "hyphenation"})).unwrap();
        let LayoutDialog::Hyphenation(mut h) = form(&mut a) else { panic!("hyphenation") };
        assert!(!h.auto && h.caps && h.limit == 0);
        (h.auto, h.caps, h.limit) = (true, false, 2);
        a.run("layout.hyphenation", h.params()).unwrap();
        let s = &a.session.doc.settings;
        assert!(s.auto_hyphenation && !s.hyphenate_caps && s.consecutive_hyphen_limit == 2);
        assert!((s.hyphenation_zone - 18.0).abs() < 0.01, "zone untouched: {}", s.hyphenation_zone);
    }

    /// #755: the Line Numbers "From text" distance and the Hyphenation zone follow the
    /// File › Options unit (centimeters here); `params` sends points whatever the unit.
    #[test]
    fn line_numbers_and_hyphenation_measure_in_the_options_unit() {
        let mut a = app();
        a.run("file.options", json!({"units": "centimeters"})).unwrap();
        a.run("layout.lineNumbers", json!({"value": "restartPage", "start": 1, "countBy": 1, "distance": 18.0})).unwrap();
        a.run("ui.dialog", json!({"name": "lineNumbers"})).unwrap();
        let LayoutDialog::LineNumbers(f) = form(&mut a) else { panic!("line numbers") };
        assert!(!f.auto_distance);
        let cm = 18.0 / doc4me_geom::PT_PER_CM;
        assert!((f.distance - cm).abs() < 0.01, "distance was {} cm", f.distance);
        let sent = f.params()["distance"].as_f64().unwrap_or_default();
        assert!((sent - 18.0).abs() < 0.05, "params sent {sent} pt");

        a.run("layout.hyphenation", json!({"value": true, "zone": 36.0})).unwrap();
        a.run("ui.dialog", json!({"name": "hyphenation"})).unwrap();
        let LayoutDialog::Hyphenation(h) = form(&mut a) else { panic!("hyphenation") };
        assert!((h.zone - 36.0 / doc4me_geom::PT_PER_CM).abs() < 0.01, "zone was {} cm", h.zone);
        let sent = h.params()["zone"].as_f64().unwrap_or_default();
        assert!((sent - 36.0).abs() < 0.05, "params sent {sent} pt");
    }

    /// #407: the Language button opens the dialog (scripts with a language never see it); OK
    /// marks the selection and "do not check", Set As Default changes the document default.
    #[test]
    fn language_dialog_marks_the_selection() {
        let mut a = app();
        a.run("select.all", json!({})).unwrap();
        assert_eq!(a.run("review.language", json!({})).unwrap(), json!({"pending": "language"}));
        let LayoutDialog::Language(mut f) = form(&mut a) else { panic!("language") };
        assert_eq!(f.lang, "en-US");
        f.lang = "sr-Latn-RS".into();
        f.no_proof = true;
        a.run("review.language", f.params()).unwrap();
        let c = a.session.typing_props();
        assert_eq!((c.lang.as_deref(), c.no_proof), (Some("sr-Latn-RS"), Some(true)));
        a.run("review.language", json!({"lang": "fr-FR", "default": true})).unwrap();
        assert_eq!(a.session.doc.styles.default_chr.lang.as_deref(), Some("fr-FR"));
        assert!(a.dialog.is_none());
        assert_eq!(language_name("xx-YY"), "xx-YY", "an unknown tag shows as itself");
    }

    /// #2717: language and no-proof can come from defaults or either kind of style.
    #[test]
    fn language_dialog_reads_inherited_proofing() {
        for source in ["default", "paragraph", "character"] {
            let mut a = app();
            a.run("select.all", json!({})).unwrap();
            let proofing = doc4me_doc::CharProps { lang: Some("en-GB".into()), no_proof: Some(true), ..Default::default() };
            match source {
                "default" => std::sync::Arc::make_mut(&mut a.session.doc.styles).default_chr.overlay(&proofing),
                "paragraph" => {
                    std::sync::Arc::make_mut(&mut a.session.doc.styles).styles.iter_mut().find(|s| s.id == "Normal").unwrap().chr.overlay(&proofing)
                }
                _ => {
                    std::sync::Arc::make_mut(&mut a.session.doc.styles).styles.push(doc4me_doc::Style {
                        id: "ProofingCharacter".into(),
                        kind: doc4me_doc::StyleKind::Character,
                        chr: proofing,
                        ..Default::default()
                    });
                    let (from, to) = a.session.sel.ordered();
                    let (from, to) = (from.clone(), to.clone());
                    a.session.doc.format_range(&from, &to, &|c| c.style = Some("ProofingCharacter".into())).unwrap();
                }
            }
            let f = LanguageForm::read(&a);
            assert_eq!((f.lang.as_str(), f.no_proof), ("en-GB", true), "{source}");
            a.run("review.language", json!({"lang": "fr-FR", "noProof": false})).unwrap();
            let f = LanguageForm::read(&a);
            assert_eq!((f.lang.as_str(), f.no_proof), ("fr-FR", false), "direct formatting overrides {source}");
        }
    }

    /// #2717: opening and accepting the dialog must not reset inherited proofing.
    #[test]
    fn language_dialog_ok_keeps_inherited_proofing() {
        use egui_kittest::kittest::Queryable;
        let mut a = app();
        a.run("ui.language", json!({"value": "en"})).unwrap();
        let normal = std::sync::Arc::make_mut(&mut a.session.doc.styles).styles.iter_mut().find(|s| s.id == "Normal").unwrap();
        normal.chr.lang = Some("en-GB".into());
        normal.chr.no_proof = Some(true);
        a.run("select.all", json!({})).unwrap();
        let before = a.session.doc.clone();
        a.run("review.language", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(3);
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert_eq!(h.state().session.doc, before, "cancel must not format the selection");
        h.state_mut().run("review.language", json!({})).unwrap();
        h.run_steps(3);
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert!(h.state().dialog.is_none());
        let state = h.state_mut().run("format.state", json!({})).unwrap();
        assert_eq!(state["lang"], "en-GB");
        assert_eq!(state["noProof"], true);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(h.state().session.doc, before, "one undo restores the inherited formatting");
    }

    /// #407: Envelopes starts from the selected address; Add to Document puts an envelope
    /// section before the letter without asking to save (nothing is replaced).
    #[test]
    fn envelope_dialog_adds_an_envelope_section() {
        let mut a = app();
        a.run("select.paragraph", json!({})).unwrap();
        a.session.dirty = true;
        assert_eq!(a.run("mailings.envelopes", json!({})).unwrap(), json!({"pending": "envelopes"}));
        let LayoutDialog::Envelopes(mut f) = form(&mut a) else { panic!("envelopes") };
        assert_eq!(f.delivery, "Dear Jo,");
        f.delivery = "Jo Doe\n1 Main St".into();
        f.ret = "Me".into();
        f.size = ENVELOPE_SIZES.iter().position(|s| s.0 == "Envelope DL").unwrap();
        let document = a.session.document_id();
        a.run("mailings.envelopes", f.params(true)).unwrap();
        assert!(a.dialog.is_none(), "no save prompt");
        assert_eq!(a.session.document_id(), document);
        let secs = a.session.doc.sections();
        assert_eq!(secs.len(), 2);
        assert!((secs[0].1.page_w - 623.6).abs() < 0.1);
        assert!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body).contains("Thanks."));
    }

    /// #407: Labels builds a new document of the chosen sheet, or a single label.
    #[test]
    fn labels_dialog_builds_a_sheet() {
        let mut a = app();
        assert_eq!(a.run("mailings.labels", json!({})).unwrap(), json!({"pending": "labels"}));
        let LayoutDialog::Labels(mut f) = form(&mut a) else { panic!("labels") };
        f.text = "Ada Lovelace\nLondon".into();
        f.product = LABEL_PRODUCTS.iter().position(|p| p.id == "a4-3x8").unwrap();
        let r = a.session.run("mailings.labels", &f.params()).unwrap();
        assert_eq!(r["labels"], 24);
        assert_eq!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body).matches("Ada Lovelace").count(), 24);
        f.single = true;
        (f.row, f.col) = (3, 2);
        assert_eq!(a.session.run("mailings.labels", &f.params()).unwrap()["filled"], 1);
        assert!(product_label(f.product).contains("63.5 × 33.9 mm (A4)"));
    }

    /// Word's Break dialog: Breaks without a kind asks for one; the choice is `layout.break`'s.
    #[test]
    fn break_dialog_inserts_the_chosen_break() {
        let mut a = app();
        a.run("caret.docEnd", json!({})).unwrap();
        assert_eq!(a.run("layout.break", json!({})).unwrap(), json!({"pending": "insertBreak"}));
        let LayoutDialog::Break(kind) = form(&mut a) else { panic!() };
        assert_eq!(kind, "page");
        let sections = a.session.doc.sections().len();
        a.run("layout.break", json!({"kind": "continuous"})).unwrap();
        assert_eq!(a.session.doc.sections().len(), sections + 1);
    }
}
