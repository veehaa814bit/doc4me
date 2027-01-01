//! Columns, Symbol and Field dialogs (#321): Layout › Columns › More Columns…, Insert › Symbol ›
//! More Symbols… and Insert › Quick Parts › Field…. Each ends by running one command
//! (`layout.columns`, `insert.symbol`, `insert.field`), so scripts and agents get the same result
//! without the dialog. Shown through [`crate::dialogs::Dialog::Insert`].

use crate::widgets::SteadyPick as _;
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use doc4me_engine::cmd::mailings::mergefield_name as merge_field_name;
use doc4me_layout::fields::CaseSwitch;

use crate::theme::{Tokens, regular, semibold};
use crate::{WordApp, options::MeasureExt as _};

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "form", rename_all = "camelCase")]
pub enum InsertDialog {
    Columns(ColumnsForm),
    DropCap(DropCapForm),
    Symbol(SymbolForm),
    Field(FieldForm),
    SmartArt(crate::dialogs_smart_art::SmartArtForm),
    ChartType(crate::dialogs_chart::ChartTypeForm),
    ChartData(crate::dialogs_chart::ChartDataForm),
    Video(VideoForm),
    InkEquation(InkForm),
    DateTime(crate::dialogs_quick::DateTimeForm),
    CrossRef(crate::dialogs_quick::CrossRefForm),
    ChartTitle(crate::dialogs_quick::ChartTitleForm),
    CellMargins(crate::dialogs_quick::CellMarginsForm),
    QrCode(crate::qr::QrForm),
}

impl InsertDialog {
    pub fn name(&self) -> &'static str {
        match self {
            InsertDialog::Columns(_) => "columns",
            InsertDialog::DropCap(_) => "dropCap",
            InsertDialog::Symbol(_) => "symbol",
            InsertDialog::Field(_) => "field",
            InsertDialog::SmartArt(_) => "insertSmartArt",
            InsertDialog::ChartType(f) if f.change => "changeChartType",
            InsertDialog::ChartType(_) => "insertChart",
            InsertDialog::ChartData(_) => "chartData",
            InsertDialog::Video(_) => "insertVideo",
            InsertDialog::InkEquation(_) => "inkEquation",
            InsertDialog::DateTime(_) => "dateTime",
            InsertDialog::CrossRef(_) => "crossReference",
            InsertDialog::ChartTitle(_) => "chartTitle",
            InsertDialog::CellMargins(_) => "tableCellMargins",
            InsertDialog::QrCode(_) => "qrCode",
        }
    }

    /// The window title (English; the caller translates it).
    pub fn title(&self) -> &'static str {
        match self {
            InsertDialog::Columns(_) => "Columns",
            InsertDialog::DropCap(_) => "Drop Cap",
            InsertDialog::Symbol(_) => "Symbol",
            InsertDialog::Field(_) => "Field",
            InsertDialog::SmartArt(_) => "Insert SmartArt",
            InsertDialog::ChartType(f) if f.change => "Change Chart Type",
            InsertDialog::ChartType(_) => "Insert Chart",
            InsertDialog::ChartData(_) => "Edit Data",
            InsertDialog::Video(_) => "Insert Video",
            InsertDialog::InkEquation(_) => "Math Input Control",
            InsertDialog::DateTime(_) => "Date and Time",
            InsertDialog::CrossRef(_) => "Cross-reference",
            InsertDialog::ChartTitle(_) => "Edit Chart Title",
            InsertDialog::CellMargins(_) => "Cell Margins",
            InsertDialog::QrCode(_) => "QR Code",
        }
    }
}

/// The dialog `ui.dialog` opens by `name`: `columns`, `dropCap`, `symbol`, `specialCharacters`, `field`,
/// `insertChart`, `changeChartType`, `chartData` or `chartTitle` (the last three for the selected
/// chart), `insertSmartArt`, `dateTime`, `crossReference`, `tableCellMargins` (in a table) or `qrCode`.
pub fn open(name: &str, app: &WordApp) -> Option<InsertDialog> {
    Some(match name {
        "columns" => InsertDialog::Columns(ColumnsForm::read(app)),
        "dropCap" => InsertDialog::DropCap(DropCapForm::read(app)?),
        "symbol" => InsertDialog::Symbol(SymbolForm::new(app, 0)),
        "specialCharacters" => InsertDialog::Symbol(SymbolForm::new(app, 1)),
        "field" => InsertDialog::Field(FieldForm::new(app)),
        "insertSmartArt" => InsertDialog::SmartArt(crate::dialogs_smart_art::SmartArtForm::new(app)),
        "insertChart" => InsertDialog::ChartType(crate::dialogs_chart::ChartTypeForm::new(app, false)?),
        "changeChartType" => InsertDialog::ChartType(crate::dialogs_chart::ChartTypeForm::new(app, true)?),
        "chartData" => InsertDialog::ChartData(crate::dialogs_chart::ChartDataForm::new(app)?),
        "insertVideo" => InsertDialog::Video(VideoForm::default()),
        "inkEquation" => InsertDialog::InkEquation(InkForm::default()),
        "dateTime" => InsertDialog::DateTime(crate::dialogs_quick::DateTimeForm::new(app)),
        "crossReference" => InsertDialog::CrossRef(crate::dialogs_quick::CrossRefForm::new(app)),
        "chartTitle" => InsertDialog::ChartTitle(crate::dialogs_quick::ChartTitleForm::new(app)?),
        "tableCellMargins" => InsertDialog::CellMargins(crate::dialogs_quick::CellMarginsForm::new(app)?),
        "qrCode" => InsertDialog::QrCode(crate::qr::QrForm::new(app)),
        _ => return None,
    })
}

impl InsertDialog {
    /// The bullet the Symbol dialog picks a character for.
    pub(crate) fn bullet(&self) -> Option<&crate::dialogs_bullet::DefineBulletForm> {
        match self {
            InsertDialog::Symbol(f) => f.bullet.as_deref(),
            _ => None,
        }
    }
}

/// Draws the dialog; returns true to close it.
pub fn body(app: &mut WordApp, ui: &mut Ui, d: &mut InsertDialog) -> bool {
    match d {
        InsertDialog::Columns(f) => columns_ui(app, ui, f),
        InsertDialog::DropCap(f) => drop_cap_ui(app, ui, f),
        InsertDialog::Symbol(f) => symbol_ui(app, ui, f),
        InsertDialog::Field(f) => field_ui(app, ui, f),
        InsertDialog::SmartArt(f) => crate::dialogs_smart_art::picker_ui(app, ui, f),
        InsertDialog::ChartType(f) => crate::dialogs_chart::type_ui(app, ui, f),
        InsertDialog::ChartData(f) => crate::dialogs_chart::data_ui(app, ui, f),
        InsertDialog::Video(f) => video_ui(app, ui, f),
        InsertDialog::InkEquation(f) => ink_ui(app, ui, f),
        InsertDialog::DateTime(f) => crate::dialogs_quick::date_time_ui(app, ui, f),
        InsertDialog::CrossRef(f) => crate::dialogs_quick::cross_ref_ui(app, ui, f),
        InsertDialog::ChartTitle(f) => crate::dialogs_quick::chart_title_ui(app, ui, f),
        InsertDialog::CellMargins(f) => crate::dialogs_quick::cell_margins_ui(app, ui, f),
        InsertDialog::QrCode(f) => crate::qr::body(app, ui, f),
    }
}

// ---------------------------------------------------------------------------------------------
// Ink Equation (Word's Math Input Control)

/// The writing pad: the strokes so far (pad points, y down), the stroke being drawn, and the
/// recognised linear text, which the user may correct before inserting.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InkForm {
    pub strokes: Vec<Vec<[f32; 2]>>,
    #[serde(skip)]
    drawing: Option<Vec<[f32; 2]>>,
    pub linear: String,
    pub problem: Option<String>,
}

impl InkForm {
    /// Recognise the strokes again (after each one).
    pub fn recognise(&mut self) {
        match doc4me_engine::ink_math::recognize(&self.strokes) {
            Ok(t) => {
                self.linear = t;
                self.problem = None;
            }
            Err(e) => {
                self.linear.clear();
                self.problem = (!self.strokes.is_empty()).then_some(e);
            }
        }
    }
}

fn ink_ui(app: &mut WordApp, ui: &mut Ui, f: &mut InkForm) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.set_width(600.0);
    ui.label(tl!("Write math here with the mouse or a pen."));
    let (r, resp) = ui.allocate_exact_size(vec2(600.0, 240.0), Sense::drag());
    ui.painter().rect_filled(r, 4.0, Color32::WHITE);
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    // Faint ruled line, as on Word's pad.
    let base = r.min.y + r.height() * 0.62;
    ui.painter().line_segment([pos2(r.min.x + 12.0, base), pos2(r.max.x - 12.0, base)], Stroke::new(1.0, Color32::from_gray(225)));
    let local = |p: egui::Pos2| [p.x - r.min.x, p.y - r.min.y];
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.drag_started()) {
        let pt = local(p);
        let stroke = f.drawing.get_or_insert_with(Vec::new);
        if stroke.last().is_none_or(|q| (q[0] - pt[0]).hypot(q[1] - pt[1]) > 1.0) && stroke.len() < 4000 {
            stroke.push(pt);
        }
    }
    if resp.drag_stopped()
        && let Some(s) = f.drawing.take()
        && !s.is_empty()
        && f.strokes.len() < doc4me_engine::ink_math::MAX_STROKES
    {
        f.strokes.push(s);
        f.recognise();
    }
    let pen = Stroke::new(2.5, Color32::from_rgb(0x20, 0x20, 0x60));
    for s in f.strokes.iter().chain(f.drawing.iter()) {
        let pts: Vec<egui::Pos2> = s.iter().map(|p| pos2(r.min.x + p[0], r.min.y + p[1])).collect();
        if pts.len() == 1 {
            ui.painter().circle_filled(pts[0], 1.5, pen.color);
        } else {
            ui.painter().add(egui::Shape::line(pts, pen));
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(tl!("Recognized (you can correct it):"));
        ui.add(crate::widgets::text_line(&mut f.linear).desired_width(300.0).font(egui::TextStyle::Monospace));
    });
    if let Some(p) = &f.problem {
        ui.label(egui::RichText::new(p).small().color(t.text_dim));
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(!f.strokes.is_empty(), egui::Button::new(tl!("Undo Stroke"))).clicked() {
            f.strokes.pop();
            f.recognise();
        }
        if ui.add_enabled(!f.strokes.is_empty(), egui::Button::new(tl!("Clear"))).clicked() {
            f.strokes.clear();
            f.recognise();
        }
    });
    let (ok, cancel) = buttons(ui, "Insert", "Cancel", !f.linear.trim().is_empty());
    if ok {
        let _ = app.run("insert.inkEquation", json!({"linear": f.linear.trim()}));
    }
    ok || cancel
}

// ---------------------------------------------------------------------------------------------
// Insert Video

/// Insert › Online Video: the video's web address or embed code, as Word's Insert Video asks.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoForm {
    pub address: String,
    /// Insert was refused: the address isn't an online video's.
    pub refused: bool,
}

fn video_ui(app: &mut WordApp, ui: &mut Ui, f: &mut VideoForm) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.set_width(460.0);
    ui.label(tl!("Enter the web address or embed code of an online video:"));
    let edit = ui.add(crate::widgets::text_line(&mut f.address).desired_width(f32::INFINITY));
    if edit.changed() {
        f.refused = false;
    }
    ui.label(
        egui::RichText::new(tl!("The video shows as a picture in the document. Double-click it to watch it in your browser."))
            .small()
            .color(t.text_dim),
    );
    if f.refused {
        ui.colored_label(ui.visuals().error_fg_color, tl!("That isn't the web address or embed code of an online video."));
    }
    let (ok, cancel) = buttons(ui, "Insert", "Cancel", !f.address.trim().is_empty());
    if ok {
        if app.run("insert.video", json!({"url": f.address.trim()})).is_ok() {
            return true;
        }
        f.refused = true;
    }
    cancel
}

/// OK / Cancel (or another OK label); returns (ok, cancel). `ok_enabled` greys OK out.
pub(crate) fn buttons(ui: &mut Ui, ok: &str, cancel: &str, ok_enabled: bool) -> (bool, bool) {
    let mut r = (false, false);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
            if ui.button(tl!(cancel)).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                r.1 = true;
            }
            let okb = ui.add_enabled(ok_enabled, crate::widgets::primary_button(ui, tl!(ok)));
            r.0 = crate::dialog_keys::answered(&okb);
        });
    });
    r
}

// ---------------------------------------------------------------------------------------------
// Columns

/// Narrowest column, points (the engine refuses narrower ones).
const MIN_COL_PT: f32 = 18.0;

/// The Columns dialog's fields. Lengths are in the interface unit ([`doc4me_geom::Unit`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnsForm {
    pub count: u32,
    pub equal: bool,
    /// Width and the spacing after it, per column (the last column's spacing is unused).
    pub cols: Vec<(f32, f32)>,
    /// Line between columns.
    pub separator: bool,
    /// Scope for applying column settings.
    pub apply: String,
    /// The section's text width, in the interface unit.
    pub text_width: f32,
    /// The document has more than one section (offer "This section").
    pub sections: bool,
}

impl ColumnsForm {
    fn k() -> f32 {
        crate::options::unit().pt_per_unit()
    }

    pub fn read(app: &WordApp) -> ColumnsForm {
        let k = Self::k();
        let sp = doc4me_engine::cmd::page::sect(&app.session);
        let c = &sp.columns;
        let count = c.count.clamp(1, 12);
        let sections = app.session.doc.sections().len() > 1;
        let mut f = ColumnsForm {
            count,
            equal: true,
            cols: Vec::new(),
            separator: c.separator,
            apply: if doc4me_engine::cmd::page::selection_sectionable(&app.session) {
                "selection"
            } else if sections {
                "section"
            } else {
                "document"
            }
            .into(),
            text_width: sp.text_width() / k,
            sections,
        };
        if c.widths.len() == count as usize && count > 1 {
            f.equal = false;
            f.cols = c.widths.iter().map(|(w, s)| (w / k, s / k)).collect();
        } else {
            f.cols = vec![(0.0, c.space.max(0.0) / k); count as usize];
            f.even_out();
        }
        f
    }

    fn min_w() -> f32 {
        MIN_COL_PT / Self::k()
    }

    /// Spacing the first column has (or the default 0.5").
    fn spacing(&self) -> f32 {
        self.cols.first().map(|c| c.1).unwrap_or(36.0 / Self::k())
    }

    /// Equal widths for `count` columns sharing the first column's spacing.
    fn even_out(&mut self) {
        let n = self.count.clamp(1, 12) as usize;
        let room = (self.text_width - Self::min_w() * n as f32).max(0.0);
        let sp = if n > 1 { self.spacing().clamp(0.0, room / (n - 1) as f32) } else { self.spacing() };
        let w = (self.text_width - sp * (n as f32 - 1.0)) / n as f32;
        self.cols = (0..n).map(|i| (w, if i + 1 < n { sp } else { 0.0 })).collect();
        if n == 1
            && let Some(c) = self.cols.first_mut()
        {
            c.1 = sp;
        }
    }

    pub fn set_count(&mut self, n: u32) {
        self.count = n.clamp(1, 12);
        self.even_out();
    }

    /// One, Two, Three, Left or Right.
    pub fn preset(&mut self, p: &str) {
        let k = Self::k();
        let sp = 36.0 / k;
        match p {
            "left" | "right" => {
                self.count = 2;
                self.equal = false;
                let narrow = (self.text_width - sp) / 3.0;
                let wide = (self.text_width - sp) * 2.0 / 3.0;
                self.cols = if p == "left" { vec![(narrow, sp), (wide, 0.0)] } else { vec![(wide, sp), (narrow, 0.0)] };
            }
            _ => {
                self.count = match p {
                    "two" => 2,
                    "three" => 3,
                    _ => 1,
                };
                self.equal = true;
                if let Some(c) = self.cols.first_mut() {
                    c.1 = sp;
                }
                self.even_out();
            }
        }
    }

    /// The preset the current settings match, if any.
    pub fn current_preset(&self) -> Option<&'static str> {
        let near = |a: f32, b: f32| (a - b).abs() < 0.02;
        if self.equal || self.count == 1 {
            return match self.count {
                1 => Some("one"),
                2 => Some("two"),
                3 => Some("three"),
                _ => None,
            };
        }
        let (a, b) = (self.cols.first()?.0, self.cols.get(1)?.0);
        if self.count == 2 && near(a * 2.0, b) {
            Some("left")
        } else if self.count == 2 && near(b * 2.0, a) {
            Some("right")
        } else {
            None
        }
    }

    /// After column `i`'s width or spacing changed: the next column (the one before, for the
    /// last) takes up the difference so the columns fill the text width.
    pub fn rebalance(&mut self, i: usize) {
        let n = self.cols.len();
        if self.equal {
            if let (Some(&(w, sp)), true) = (self.cols.get(i), n > 1) {
                // Equal columns: a changed width sets the spacing, a changed spacing the width.
                let sp = if i == 0 && (w - self.cols.get(1).map(|c| c.0).unwrap_or(w)).abs() > 1e-4 {
                    (self.text_width - w * n as f32) / (n - 1) as f32
                } else {
                    sp
                };
                if let Some(c) = self.cols.first_mut() {
                    c.1 = sp.max(0.0);
                }
            }
            self.even_out();
            return;
        }
        if n < 2 {
            return;
        }
        if let Some(last) = self.cols.last_mut() {
            last.1 = 0.0;
        }
        let j = if i + 1 < n { i + 1 } else { i.saturating_sub(1) };
        let total: f32 = self.cols.iter().map(|(w, s)| w + s).sum();
        let excess = total - self.text_width;
        let min = Self::min_w();
        let short = match self.cols.get_mut(j) {
            Some(c) => {
                c.0 -= excess;
                let short = (min - c.0).max(0.0);
                c.0 = c.0.max(min);
                short
            }
            None => 0.0,
        };
        // The neighbour can't shrink further: take the rest back from the edited column.
        if short > 0.0
            && let Some(c) = self.cols.get_mut(i)
        {
            let from_w = short.min((c.0 - min).max(0.0));
            c.0 -= from_w;
            c.1 = (c.1 - (short - from_w)).max(0.0);
        }
    }

    /// The `layout.columns` parameters.
    pub fn params(&self) -> Value {
        let k = Self::k();
        let r = |x: f32| (x * k * 100.0).round() / 100.0;
        if self.equal || self.count <= 1 {
            json!({"count": self.count, "space": r(self.spacing()), "separator": self.separator, "apply": self.apply})
        } else {
            let widths: Vec<[f32; 2]> = self.cols.iter().map(|(w, s)| [r(*w), r(*s)]).collect();
            json!({"widths": widths, "separator": self.separator, "apply": self.apply})
        }
    }
}

/// A preset tile: a small page with its columns.
fn preset_tile(ui: &mut Ui, label: &str, widths: &[f32], on: bool, t: &Tokens) -> bool {
    let resp = crate::rtl::vertical(ui, |ui| {
        let (r, resp) = ui.allocate_exact_size(vec2(44.0, 52.0), Sense::click());
        let fill = if on {
            t.checked
        } else if resp.hovered() {
            t.hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect(r, 3.0, fill, Stroke::new(1.0, if on { t.accent } else { t.border }), egui::StrokeKind::Inside);
        let page = Rect::from_min_size(r.min + vec2(9.0, 7.0), vec2(26.0, 38.0));
        ui.painter().rect(page, 0.0, t.input, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
        let inner = page.shrink(4.0);
        let gap = 3.5;
        let total: f32 = widths.iter().sum::<f32>().max(1.0);
        let avail = inner.width() - gap * (widths.len() as f32 - 1.0);
        let mut x = inner.min.x;
        for w in widths {
            let cw = avail * w / total;
            let mut y = inner.min.y;
            while y + 1.5 <= inner.max.y {
                ui.painter().line_segment([pos2(x, y), pos2(x + cw, y)], Stroke::new(1.0, t.text_dim));
                y += 3.0;
            }
            x += cw + gap;
        }
        ui.label(egui::RichText::new(tl!(label)).small());
        resp
    })
    .inner;
    resp.clicked()
}

/// The page preview: the columns (and the line between them) on a page.
fn columns_preview(ui: &mut Ui, f: &ColumnsForm, t: &Tokens) {
    let (r, _) = ui.allocate_exact_size(vec2(96.0, 124.0), Sense::hover());
    let page = Rect::from_center_size(r.center(), vec2(84.0, 110.0));
    ui.painter().rect(page, 0.0, t.input, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
    let inner = page.shrink(9.0);
    let scale = inner.width() / f.text_width.max(0.1);
    let mut x = inner.min.x;
    let n = f.cols.len();
    for (i, (w, sp)) in f.cols.iter().enumerate() {
        let cw = (w * scale).max(2.0);
        let mut y = inner.min.y;
        while y + 2.0 <= inner.max.y {
            ui.painter().line_segment([pos2(x, y), pos2((x + cw).min(inner.max.x), y)], Stroke::new(1.2, t.text_dim));
            y += 4.0;
        }
        x += cw;
        if i + 1 < n {
            let gap = sp * scale;
            if f.separator {
                let mx = x + gap / 2.0;
                ui.painter().line_segment([pos2(mx, inner.min.y), pos2(mx, inner.max.y)], Stroke::new(1.0, t.text));
            }
            x += gap;
        }
    }
}

fn columns_ui(app: &mut WordApp, ui: &mut Ui, f: &mut ColumnsForm) -> bool {
    let t = Tokens::get(ui.ctx());
    let unit = crate::options::unit();
    ui.set_width(420.0);
    ui.label(egui::RichText::new(tl!("Presets")).font(semibold(12.5)));
    let current = f.current_preset();
    ui.horizontal(|ui| {
        for (key, label, widths) in [
            ("one", "One", &[1.0][..]),
            ("two", "Two", &[1.0, 1.0][..]),
            ("three", "Three", &[1.0, 1.0, 1.0][..]),
            ("left", "Left", &[1.0, 2.0][..]),
            ("right", "Right", &[2.0, 1.0][..]),
        ] {
            if preset_tile(ui, label, widths, current == Some(key), &t) {
                f.preset(key);
            }
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(tl!("Number of columns:"));
        let mut n = f.count;
        if ui.add(egui::DragValue::new(&mut n).range(1..=12).clamp_existing_to_range(false)).changed() {
            f.set_count(n);
        }
        ui.add_space(16.0);
        ui.checkbox(&mut f.separator, tl!("Line between"));
    });
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tl!("Width and spacing")).font(semibold(12.5)));
    crate::rtl::horizontal_top(ui, |ui| {
        crate::rtl::vertical(ui, |ui| {
            // Filled from the right, the list would take the room of the preview.
            if crate::rtl::on() {
                ui.set_width(300.0);
            }
            let mut changed = None;
            egui::ScrollArea::vertical().id_salt("columns_widths").max_height(130.0).show(ui, |ui| {
                crate::rtl::Grid::new("columns_grid").num_columns(3).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                    ui.label(tl!("Col #:"));
                    ui.label(tl!("Width:"));
                    ui.label(tl!("Spacing:"));
                    ui.end_row();
                    let n = f.cols.len();
                    let max = f.text_width.max(0.1);
                    for i in 0..n {
                        let editable = i == 0 || !f.equal;
                        ui.label(format!("{}:", i + 1));
                        if let Some(c) = f.cols.get_mut(i) {
                            let w = egui::DragValue::new(&mut c.0)
                                .speed(0.01)
                                .range(ColumnsForm::min_w()..=max)
                                .clamp_existing_to_range(false)
                                .measure(unit)
                                .max_decimals(2);
                            if ui.add_enabled(editable, w).changed() {
                                changed = Some(i);
                            }
                            if i + 1 < n {
                                let s = egui::DragValue::new(&mut c.1)
                                    .speed(0.01)
                                    .range(0.0..=max)
                                    .clamp_existing_to_range(false)
                                    .measure(unit)
                                    .max_decimals(2);
                                if ui.add_enabled(editable, s).changed() {
                                    changed = Some(i);
                                }
                            } else {
                                ui.label("");
                            }
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(i) = changed {
                f.rebalance(i);
            }
            let mut equal = f.equal;
            if ui.add_enabled(f.count > 1, egui::Checkbox::new(&mut equal, tl!("Equal column width"))).changed() {
                f.equal = equal;
                if equal {
                    f.even_out();
                }
            }
        });
        ui.add_space(8.0);
        crate::rtl::vertical(ui, |ui| {
            ui.label(tl!("Preview"));
            columns_preview(ui, f, &t);
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(tl!("Apply to:"));
        let mut options = vec![("document", "Whole document"), ("forward", "This point forward")];
        if f.sections {
            options.insert(0, ("section", "This section"));
        }
        if doc4me_engine::cmd::page::selection_sectionable(&app.session) {
            options.insert(0, ("selection", "Selected text"));
        }
        let shown = options.iter().find(|(k, _)| *k == f.apply).map(|(_, l)| *l).unwrap_or("This section");
        egui::ComboBox::from_id_salt("columns_apply").selected_text(tl!(shown)).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (k, l) in &options {
                    ui.pick_value(&mut f.apply, (*k).to_string(), tl!(l));
                }
            }),
        );
    });
    let (ok, cancel) = buttons(ui, "OK", "Cancel", true);
    if ok {
        let _ = app.run("layout.columns", f.params());
    }
    ok || cancel
}

// ---------------------------------------------------------------------------------------------
// Drop Cap

/// The Drop Cap dialog's fields (Insert › Drop Cap › Options…), ported from WordCraft.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DropCapForm {
    /// `none`, `dropped` or `margin`.
    pub position: String,
    /// The letter's font.
    pub font: String,
    pub lines: u8,
    /// Points.
    pub distance: f32,
    /// The values it opened with: `insert.dropCap` is sent only a font or distance that changed.
    #[serde(skip)]
    was: (String, f32),
}

impl DropCapForm {
    /// The paragraph's drop cap; `None` where it can't take one (the button is greyed out).
    pub fn read(app: &WordApp) -> Option<DropCapForm> {
        if !app.session.why_disabled("insert.dropCap").is_none() {
            return None;
        }
        let st = doc4me_engine::cmd::insert::drop_cap_state(&app.session);
        let was = (st.font.clone(), st.distance);
        Some(DropCapForm { position: st.position.into(), font: st.font, lines: st.lines.clamp(1, 10), distance: st.distance, was })
    }

    /// `insert.dropCap` parameters.
    pub fn params(&self) -> Value {
        if self.position == "none" {
            return json!({"position": "none"});
        }
        let mut v = json!({"position": self.position, "lines": self.lines.clamp(1, 10), "keep": true});
        if !self.font.trim().is_empty() && self.font != self.was.0 {
            v["font"] = json!(self.font);
        }
        if (self.distance - self.was.1).abs() > 0.001 {
            v["distance"] = json!(self.distance);
        }
        v
    }
}

fn drop_cap_ui(app: &mut WordApp, ui: &mut Ui, f: &mut DropCapForm) -> bool {
    ui.set_width(320.0);
    ui.label(egui::RichText::new(tl!("Position")).font(semibold(12.5)));
    for (key, label) in [("none", "None"), ("dropped", "Drop Cap"), ("margin", "Margin")] {
        if ui.radio(f.position == key, tl!(label)).clicked() {
            f.position = key.into();
        }
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tl!("Options")).font(semibold(12.5)));
    let fams = app.previews.families();
    let prev = app.previews.font_preview_fn();
    ui.add_enabled_ui(f.position != "none", |ui| {
        crate::rtl::Grid::new("drop_cap_grid").num_columns(2).spacing(vec2(8.0, 8.0)).show(ui, |ui| {
            ui.label(tl!("Font:"));
            let shown = app.previews.font_shown(&f.font);
            if let Some(pick) = crate::widgets::font_combo(ui, "drop_cap_font", 190.0, &shown, &fams, Some(&*prev)) {
                if pick == crate::widgets::ADD_FONT {
                    let _ = app.run("font.add", json!({}));
                } else if pick == crate::widgets::LOAD_SYSTEM_FONTS {
                    let _ = app.run("font.loadSystem", json!({}));
                } else {
                    f.font = app.previews.font_stored(&pick);
                }
            }
            ui.end_row();
            ui.label(tl!("Lines:"));
            ui.add(egui::DragValue::new(&mut f.lines).range(1..=10).clamp_existing_to_range(false));
            ui.end_row();
            ui.label(tl!("Distance from text:"));
            // Shown in the measurement unit, kept in points.
            let k = crate::options::unit().pt_per_unit();
            let mut shown = f.distance / k;
            let edited = ui.add(
                egui::DragValue::new(&mut shown)
                    .speed(0.01)
                    .range(0.0..=1584.0 / k)
                    .clamp_existing_to_range(false)
                    .measure(crate::options::unit())
                    .max_decimals(2),
            );
            if edited.changed() {
                f.distance = shown * k;
            }
            ui.end_row();
        });
    });
    let (ok, cancel) = buttons(ui, "OK", "Cancel", true);
    if ok {
        let _ = app.run("insert.dropCap", f.params());
    }
    ok || cancel
}

// ---------------------------------------------------------------------------------------------
// Symbol

/// A symbol inserted from the Symbol dialog, kept for its Recently used row and the ribbon's
/// Symbol gallery (`font` empty = the text's own font).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct RecentSymbol {
    pub ch: String,
    pub font: String,
}

/// How many recent symbols are kept.
pub const RECENT_SYMBOLS: usize = 20;

/// Remember an inserted symbol (most recent first).
pub fn remember_symbol(app: &mut WordApp, ch: &str, font: &str) {
    let r = RecentSymbol { ch: ch.to_string(), font: font.to_string() };
    let list = &mut app.ui.recent_symbols;
    list.retain(|x| *x != r);
    list.insert(0, r);
    list.truncate(RECENT_SYMBOLS);
}

/// Unicode blocks the subset list offers (name, first, last code point). The names are the
/// Unicode Standard's block names and stay as they are in every language.
pub const SUBSETS: &[(&str, u32, u32)] = &[
    ("Basic Latin", 0x0020, 0x007F),
    ("Latin-1 Supplement", 0x0080, 0x00FF),
    ("Latin Extended-A", 0x0100, 0x017F),
    ("Latin Extended-B", 0x0180, 0x024F),
    ("IPA Extensions", 0x0250, 0x02AF),
    ("Spacing Modifier Letters", 0x02B0, 0x02FF),
    ("Combining Diacritical Marks", 0x0300, 0x036F),
    ("Greek and Coptic", 0x0370, 0x03FF),
    ("Cyrillic", 0x0400, 0x052F),
    ("Armenian", 0x0530, 0x058F),
    ("Hebrew", 0x0590, 0x05FF),
    ("Arabic", 0x0600, 0x06FF),
    ("Devanagari", 0x0900, 0x097F),
    ("Thai", 0x0E00, 0x0E7F),
    ("Georgian", 0x10A0, 0x10FF),
    ("Hangul Jamo", 0x1100, 0x11FF),
    ("Phonetic Extensions", 0x1D00, 0x1DBF),
    ("Latin Extended Additional", 0x1E00, 0x1EFF),
    ("Greek Extended", 0x1F00, 0x1FFF),
    ("General Punctuation", 0x2000, 0x206F),
    ("Superscripts and Subscripts", 0x2070, 0x209F),
    ("Currency Symbols", 0x20A0, 0x20CF),
    ("Letterlike Symbols", 0x2100, 0x214F),
    ("Number Forms", 0x2150, 0x218F),
    ("Arrows", 0x2190, 0x21FF),
    ("Mathematical Operators", 0x2200, 0x22FF),
    ("Miscellaneous Technical", 0x2300, 0x23FF),
    ("Enclosed Alphanumerics", 0x2460, 0x24FF),
    ("Box Drawing", 0x2500, 0x257F),
    ("Block Elements", 0x2580, 0x259F),
    ("Geometric Shapes", 0x25A0, 0x25FF),
    ("Miscellaneous Symbols", 0x2600, 0x26FF),
    ("Dingbats", 0x2700, 0x27BF),
    ("Supplemental Arrows", 0x27F0, 0x27FF),
    ("Braille Patterns", 0x2800, 0x28FF),
    ("Supplemental Mathematical Operators", 0x2A00, 0x2AFF),
    ("CJK Symbols and Punctuation", 0x3000, 0x303F),
    ("Hiragana", 0x3040, 0x309F),
    ("Katakana", 0x30A0, 0x30FF),
    ("CJK Unified Ideographs", 0x4E00, 0x9FFF),
    ("Hangul Syllables", 0xAC00, 0xD7AF),
    ("Private Use Area", 0xE000, 0xF8FF),
    ("Alphabetic Presentation Forms", 0xFB00, 0xFB4F),
    ("Halfwidth and Fullwidth Forms", 0xFF00, 0xFFEF),
    ("Specials", 0xFFF0, 0xFFFF),
    ("Mathematical Alphanumeric Symbols", 0x1D400, 0x1D7FF),
    ("Emoji and Pictographs", 0x1F300, 0x1FAFF),
];

/// The subset a character belongs to.
pub fn subset_of(c: char) -> Option<&'static str> {
    let cp = c as u32;
    SUBSETS.iter().find(|(_, a, b)| (*a..=*b).contains(&cp)).map(|(n, _, _)| *n)
}

/// Special Characters: (name, character, the command that inserts it, when there is one).
pub const SPECIAL: &[(&str, char, Option<&str>)] = &[
    ("Em Dash", '\u{2014}', None),
    ("En Dash", '\u{2013}', None),
    ("Nonbreaking Hyphen", '\u{2011}', Some("text.nbHyphen")),
    ("Optional Hyphen", '\u{00AD}', Some("text.optionalHyphen")),
    ("Em Space", '\u{2003}', None),
    ("En Space", '\u{2002}', None),
    ("1/4 Em Space", '\u{2005}', None),
    ("Nonbreaking Space", '\u{00A0}', Some("text.nbsp")),
    ("Copyright", '\u{00A9}', None),
    ("Registered", '\u{00AE}', None),
    ("Trademark", '\u{2122}', None),
    ("Section Mark", '\u{00A7}', None),
    ("Paragraph Mark", '\u{00B6}', None),
    ("Ellipsis", '\u{2026}', None),
    ("Single Opening Quote", '\u{2018}', None),
    ("Single Closing Quote", '\u{2019}', None),
    ("Double Opening Quote", '\u{201C}', None),
    ("Double Closing Quote", '\u{201D}', None),
    ("No-Width Optional Break", '\u{200B}', None),
    ("No-Width Non Break", '\u{2060}', None),
];

/// The Symbol dialog: the Symbols tab (a font's characters by Unicode subset) and the Special
/// Characters tab.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolForm {
    /// 0 Symbols, 1 Special Characters.
    pub tab: u8,
    /// The chosen font; empty = (normal text), the text's own font.
    pub font: String,
    pub selected: Option<char>,
    /// Character code, hexadecimal Unicode.
    pub code: String,
    /// Selected row on the Special Characters tab.
    pub special: usize,
    /// The caret's font: what (normal text) shows.
    pub text_font: String,
    /// The bullet of Define New Bullet the character is picked for: nothing goes into the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<Box<crate::dialogs_bullet::DefineBulletForm>>,
    /// The characters the shown font has, sorted.
    #[serde(skip)]
    chars: Vec<char>,
    /// The font `chars` was read from.
    #[serde(skip)]
    chars_of: Option<String>,
    /// Scroll the grid to this row on the next frame.
    #[serde(skip)]
    scroll_to: Option<usize>,
}

/// Grid geometry.
const GRID_COLS: usize = 16;
const CELL: f32 = 30.0;
const GRID_ROWS: usize = 8;

impl SymbolForm {
    pub fn new(app: &WordApp, tab: u8) -> SymbolForm {
        let text_font = app
            .session
            .doc
            .para_at(&app.session.sel.focus)
            .map(|p| app.session.doc.styles.resolve_char(p.props.style.as_deref(), &app.session.caret_props()).font)
            .unwrap_or_else(|| doc4me_doc::styles::BODY_FONT.to_string());
        let recent = app.ui.recent_symbols.first().cloned();
        let font = recent.as_ref().map(|r| r.font.clone()).unwrap_or_default();
        let selected = recent.and_then(|r| r.ch.chars().next());
        let mut f = SymbolForm {
            tab,
            font,
            selected,
            code: String::new(),
            special: 0,
            text_font,
            bullet: None,
            chars: Vec::new(),
            chars_of: None,
            scroll_to: None,
        };
        f.sync_code();
        f
    }

    /// The dialog that picks the character of `bullet`, starting at the one it has.
    pub(crate) fn for_bullet(app: &WordApp, bullet: crate::dialogs_bullet::DefineBulletForm) -> SymbolForm {
        let mut f = SymbolForm::new(app, 0);
        f.font = bullet.font.trim().to_string();
        f.selected = bullet.ch.chars().next();
        f.sync_code();
        f.bullet = Some(Box::new(bullet));
        f
    }

    /// The font the grid shows: the chosen one, or the text's.
    pub fn shown_font(&self) -> &str {
        if self.font.is_empty() { &self.text_font } else { &self.font }
    }

    /// Read the shown font's characters when it changed.
    fn load(&mut self) {
        let family = self.shown_font().to_string();
        if self.chars_of.as_deref() == Some(family.as_str()) {
            return;
        }
        // The face the document's text would use (with Word's font substitutes).
        let face = doc4me_fonts::word::resolve(&family, false, false).face.get();
        self.chars = face.chars().into_iter().map(|(c, _)| c).filter(|c| !c.is_control() && !(0xD800..=0xDFFF).contains(&(*c as u32))).collect();
        self.chars_of = Some(family);
        // Keep the selection when the new font has it; otherwise its first character.
        if self.selected.is_none_or(|c| self.chars.binary_search(&c).is_err()) {
            self.selected = self.chars.iter().copied().find(|c| *c > ' ').or(self.chars.first().copied());
        }
        self.sync_code();
        self.scroll_to = self.selected.and_then(|c| self.row_of(c));
    }

    fn row_of(&self, c: char) -> Option<usize> {
        self.chars.binary_search(&c).ok().map(|i| i / GRID_COLS)
    }

    fn sync_code(&mut self) {
        self.code = self.selected.map(|c| format!("{:04X}", c as u32)).unwrap_or_default();
    }

    /// Select by typed character code (hex): the character, when the font has it.
    pub fn select_code(&mut self, code: &str) -> bool {
        let cp = u32::from_str_radix(code.trim().trim_start_matches("U+").trim_start_matches("u+"), 16).ok();
        let Some(c) = cp.and_then(char::from_u32) else { return false };
        if self.chars.binary_search(&c).is_err() {
            return false;
        }
        self.selected = Some(c);
        self.scroll_to = self.row_of(c);
        true
    }

    /// Jump to a Unicode subset: its first character in this font.
    pub fn jump_to(&mut self, subset: &str) {
        let Some((_, a, b)) = SUBSETS.iter().find(|(n, _, _)| *n == subset) else { return };
        let i = self.chars.partition_point(|c| (*c as u32) < *a);
        if let Some(c) = self.chars.get(i).filter(|c| (**c as u32) <= *b) {
            self.selected = Some(*c);
            self.sync_code();
            self.scroll_to = Some(i / GRID_COLS);
        }
    }

    /// The `insert.symbol` parameters for the selection.
    pub fn params(&self) -> Option<Value> {
        let c = self.selected?;
        Some(if self.font.is_empty() { json!({"char": c.to_string()}) } else { json!({"char": c.to_string(), "font": self.font}) })
    }
}

/// A character rendered in `font` as a coverage mask (tinted when painted), cached; `None`
/// while waiting for this frame's rendering budget.
fn glyph_texture(app: &mut WordApp, ctx: &egui::Context, font: &str, c: char) -> Option<egui::TextureHandle> {
    let ppp = ctx.pixels_per_point();
    let key = format!("symbol:{font}:{:x}:{ppp}", c as u32);
    let font = font.to_string();
    app.previews.get_or(ctx, &key, || glyph_image(&font, c, ppp))
}

fn glyph_image(font: &str, c: char, ppp: f32) -> Option<egui::ColorImage> {
    use doc4me_doc::props::{Align, CharProps, LineSpacing};
    let size = 16.0;
    let mut p = doc4me_doc::Paragraph::with_text(&c.to_string(), CharProps { font: Some(font.to_string()), size: Some(size), ..Default::default() });
    p.props.align = Some(Align::Center);
    p.props.space_before = Some(((CELL - size * 1.3) / 2.0).max(0.0));
    p.props.space_after = Some(0.0);
    p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
    let mut img = crate::previews::snippet(&doc4me_doc::Document::new(), p, CELL - 2.0, CELL - 2.0, ppp, 0.0)?;
    // Ink against the paper (the first pixel) becomes coverage.
    let lum = |p: &Color32| (p.r() as u16 + p.g() as u16 + p.b() as u16) / 3;
    let bg = img.pixels.first().map(lum).unwrap_or(255);
    for px in img.pixels.iter_mut() {
        let a = lum(&*px).abs_diff(bg).min(255) as u8;
        *px = Color32::from_rgba_premultiplied(a, a, a, a);
    }
    Some(img)
}

/// One grid cell; returns the click response.
/// The common symbols Insert › Symbol offers after the recent ones, with their Unicode names.
pub(crate) const COMMON_SYMBOLS: &[(char, &str)] = &[
    ('\u{A9}', "COPYRIGHT SIGN"),
    ('\u{AE}', "REGISTERED SIGN"),
    ('\u{2122}', "TRADE MARK SIGN"),
    ('\u{A7}', "SECTION SIGN"),
    ('\u{B6}', "PILCROW SIGN"),
    ('\u{20AC}', "EURO SIGN"),
    ('\u{A3}', "POUND SIGN"),
    ('\u{A5}', "YEN SIGN"),
    ('\u{B0}', "DEGREE SIGN"),
    ('\u{B1}', "PLUS-MINUS SIGN"),
    ('\u{2260}', "NOT EQUAL TO"),
    ('\u{2264}', "LESS-THAN OR EQUAL TO"),
    ('\u{2265}', "GREATER-THAN OR EQUAL TO"),
    ('\u{F7}', "DIVISION SIGN"),
    ('\u{D7}', "MULTIPLICATION SIGN"),
    ('\u{221E}', "INFINITY"),
    ('\u{B5}', "MICRO SIGN"),
    ('\u{3B1}', "GREEK SMALL LETTER ALPHA"),
    ('\u{3B2}', "GREEK SMALL LETTER BETA"),
    ('\u{3C0}', "GREEK SMALL LETTER PI"),
    ('\u{3A9}', "GREEK CAPITAL LETTER OMEGA"),
    ('\u{2211}', "N-ARY SUMMATION"),
    ('\u{221A}', "SQUARE ROOT"),
    ('\u{2192}', "RIGHTWARDS ARROW"),
    ('\u{2190}', "LEFTWARDS ARROW"),
    ('\u{2713}', "CHECK MARK"),
    ('\u{2605}', "BLACK STAR"),
    ('\u{2665}', "BLACK HEART SUIT"),
    ('\u{2014}', "EM DASH"),
    ('\u{2026}', "HORIZONTAL ELLIPSIS"),
];

/// What a symbol's tile says about it: its name where known, its code and its font.
pub(crate) fn symbol_tip(c: char, font: &str) -> String {
    let code = format!("U+{:04X}", c as u32);
    let named = match COMMON_SYMBOLS.iter().find(|(k, _)| *k == c) {
        Some((_, name)) => format!("{name} ({code})"),
        None => subset_of(c).map_or(code.clone(), |block| format!("{code} ({})", tl!(block))),
    };
    if font.is_empty() { named } else { format!("{named}\n{font}") }
}

fn symbol_cell(app: &mut WordApp, ui: &mut Ui, font: &str, c: char, selected: bool, t: &Tokens) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
    let fill = if selected {
        t.accent
    } else if resp.hovered() {
        t.hover
    } else {
        t.input
    };
    ui.painter().rect(r, 0.0, fill, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    if let Some(tex) = glyph_texture(app, ui.ctx(), font, c) {
        let sz = tex.size_vec2() / ui.ctx().pixels_per_point();
        let tint = if selected { t.on_accent } else { t.text };
        ui.painter().image(tex.id(), Rect::from_center_size(r.center(), sz), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, c));
    resp.on_hover_ui(crate::rtl::inside(|ui| {
        ui.label(symbol_tip(c, font));
    }))
}

fn symbol_ui(app: &mut WordApp, ui: &mut Ui, f: &mut SymbolForm) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.set_width(GRID_COLS as f32 * CELL + 24.0);
    // (A bullet is a font's character: no Special Characters for it.)
    if f.bullet.is_none() {
        ui.horizontal(|ui| {
            crate::dialog_keys::tabs(ui, &mut f.tab, &["Symbols", "Special Characters"]);
        });
        ui.separator();
    }
    let mut insert: Option<(Value, String, String)> = None;
    if f.tab == 1 {
        if special_ui(app, ui, f, &mut insert, &t) {
            return true;
        }
    } else {
        f.load();
        ui.horizontal(|ui| {
            ui.label(tl!("Font:"));
            let normal = tl!("(normal text)").to_string();
            let mut items = vec![normal.clone()];
            items.extend(app.previews.families());
            let shown = if f.font.is_empty() { normal.clone() } else { f.font.clone() };
            let pf = app.previews.font_preview_fn();
            let normal_row = normal.clone();
            let preview = move |ui: &mut Ui, name: &str| -> egui::Response {
                if name == normal_row {
                    let (r, resp) = ui.allocate_exact_size(vec2(260.0, crate::widgets::COMBO_PREVIEW_ROW_H), Sense::click());
                    let t = Tokens::get(ui.ctx());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 3.0, t.hover);
                    }
                    ui.painter().text(
                        crate::rtl::flip_pos(r, pos2(r.min.x + 8.0, r.center().y)),
                        crate::rtl::anchor(egui::Align2::LEFT_CENTER),
                        name,
                        regular(12.0),
                        t.text,
                    );
                    resp
                } else {
                    pf(ui, name)
                }
            };
            if let Some(v) = crate::widgets::combo(ui, "symbol_font", 190.0, &shown, &items, Some(&preview)) {
                f.font = if v == normal || v.trim().is_empty() { String::new() } else { v.trim().to_string() };
                f.load();
            }
            ui.add_space(8.0);
            ui.label(tl!("Subset:"));
            let current = f.selected.and_then(subset_of).unwrap_or("");
            let mut chosen = None;
            egui::ComboBox::from_id_salt("symbol_subset").selected_text(current).width(170.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (name, a, b) in SUBSETS {
                        let i = f.chars.partition_point(|c| (*c as u32) < *a);
                        if f.chars.get(i).is_some_and(|c| (*c as u32) <= *b) && ui.pick_label(*name == current, *name).clicked() {
                            chosen = Some(*name);
                        }
                    }
                }),
            );
            if let Some(s) = chosen {
                f.jump_to(s);
            }
        });
        ui.add_space(4.0);
        let rows = f.chars.len().div_ceil(GRID_COLS);
        let mut area = egui::ScrollArea::vertical().id_salt("symbol_grid").max_height(CELL * GRID_ROWS as f32).auto_shrink([false, false]);
        if let Some(row) = f.scroll_to.take() {
            // Keep the row in view: it lands on the grid's second row when there is room.
            area = area.vertical_scroll_offset(row.saturating_sub(1) as f32 * CELL);
        }
        let font = f.shown_font().to_string();
        let chars = f.chars.clone();
        let mut picked = None;
        let mut double = false;
        area.show_rows(ui, CELL, rows, |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for row in range {
                ui.horizontal(|ui| {
                    for c in chars.iter().skip(row * GRID_COLS).take(GRID_COLS) {
                        let resp = symbol_cell(app, ui, &font, *c, f.selected == Some(*c), &t);
                        if resp.clicked() {
                            picked = Some(*c);
                        }
                        if resp.double_clicked() {
                            picked = Some(*c);
                            double = true;
                        }
                    }
                });
            }
        });
        if chars.is_empty() {
            ui.label(egui::RichText::new(tl!("This font has no characters to show.")).weak());
        }
        if let Some(c) = picked {
            f.selected = Some(c);
            f.sync_code();
        }
        ui.add_space(6.0);
        ui.label(tl!("Recently used symbols:"));
        let recent = app.ui.recent_symbols.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for r in recent.iter().take(GRID_COLS) {
                let Some(c) = r.ch.chars().next() else { continue };
                let rfont = if r.font.is_empty() { f.text_font.clone() } else { r.font.clone() };
                // Named by what it is: an inserted symbol moves to the front with its focus.
                let resp = ui.push_id((&r.ch, &r.font), |ui| symbol_cell(app, ui, &rfont, c, false, &t)).inner;
                if resp.clicked() || resp.double_clicked() {
                    f.font = r.font.clone();
                    f.load();
                    // Also one its font has no glyph for, which the font's characters don't list.
                    f.selected = Some(c);
                    f.sync_code();
                    f.scroll_to = f.row_of(c);
                }
                if resp.double_clicked() {
                    double = true;
                }
            }
            if recent.is_empty() {
                let _ = ui.allocate_exact_size(vec2(CELL, CELL), Sense::hover());
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let name = f.selected.map(|c| format!("U+{:04X}", c as u32)).unwrap_or_default();
            ui.label(egui::RichText::new(name).font(semibold(12.0)));
            ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
                ui.label(tl!("from Unicode (hex)"));
                let resp = ui.add(egui::TextEdit::singleline(&mut f.code).desired_width(70.0).font(egui::TextStyle::Monospace));
                if resp.changed() {
                    let code = f.code.clone();
                    f.select_code(&code);
                }
                ui.label(tl!("Character code:"));
            });
        });
        if double && let Some(p) = f.params() {
            insert = Some((p, f.selected.map(String::from).unwrap_or_default(), f.font.clone()));
        }
        let (accept, leave) = if f.bullet.is_some() { ("OK", "Cancel") } else { ("Insert", "Close") };
        let (ok, close) = buttons(ui, accept, leave, f.selected.is_some());
        if ok && let Some(p) = f.params() {
            insert = Some((p, f.selected.map(String::from).unwrap_or_default(), f.font.clone()));
        }
        if close {
            return true;
        }
    }
    if let Some((params, ch, font)) = insert {
        if let Some(bullet) = f.bullet.as_mut() {
            (bullet.ch, bullet.font) = (ch, font);
            return true;
        }
        // Special characters with their own command insert through it (non-breaking hyphen…).
        let r = match params.get("command").and_then(Value::as_str) {
            Some(id) => app.run(id, json!({})),
            None => app.run("insert.symbol", params),
        };
        if r.is_ok() {
            remember_symbol(app, &ch, &font);
        }
    }
    false
}

/// The Special Characters tab; returns true to close.
fn special_ui(app: &mut WordApp, ui: &mut Ui, f: &mut SymbolForm, insert: &mut Option<(Value, String, String)>, t: &Tokens) -> bool {
    let mut double = false;
    egui::ScrollArea::vertical().id_salt("special_chars").max_height(CELL * GRID_ROWS as f32 + 60.0).auto_shrink([false, false]).show(ui, |ui| {
        crate::rtl::Grid::new("special_grid").num_columns(3).striped(true).spacing(vec2(14.0, 4.0)).show(ui, |ui| {
            ui.label(egui::RichText::new(tl!("Character")).font(semibold(12.0)));
            ui.label("");
            ui.label(egui::RichText::new(tl!("Shortcut key:")).font(semibold(12.0)));
            ui.end_row();
            for (i, (name, c, cmd)) in SPECIAL.iter().enumerate() {
                let shown = if c.is_whitespace() || matches!(*c, '\u{00AD}' | '\u{200B}' | '\u{2060}') { String::new() } else { c.to_string() };
                ui.label(egui::RichText::new(shown).font(regular(15.0)).color(t.text));
                let resp = ui.pick_label(f.special == i, tl!(name));
                if resp.clicked() {
                    f.special = i;
                }
                if resp.double_clicked() {
                    f.special = i;
                    double = true;
                }
                ui.label(cmd.map(|id| crate::widgets::shortcut_text(app, id)).unwrap_or_default());
                ui.end_row();
            }
        });
    });
    let (ok, close) = buttons(ui, "Insert", "Close", true);
    if (ok || double)
        && let Some((_, c, cmd)) = SPECIAL.get(f.special)
    {
        let params = match cmd {
            Some(id) => json!({"command": id}),
            None => json!({"char": c.to_string()}),
        };
        *insert = Some((params, c.to_string(), String::new()));
    }
    close
}

// ---------------------------------------------------------------------------------------------
// Field

/// What a field's options are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Date,
    Number,
    Bookmark,
    Sequence,
    Merge,
    Toc,
    /// STYLEREF: a style, and what of its paragraph to show.
    Style,
    Plain,
}

/// The fields Doc4Me computes, by category: (name, category, description).
pub const FIELDS: &[(&str, &str, &str)] = &[
    ("CREATEDATE", "Date and Time", "When this document was first created"),
    ("DATE", "Date and Time", "The date it is today"),
    ("PRINTDATE", "Date and Time", "When this document was most recently printed"),
    ("SAVEDATE", "Date and Time", "When this document was most recently saved"),
    ("TIME", "Date and Time", "The time right now"),
    ("AUTHOR", "Document Information", "Who the document properties name as author"),
    ("COMMENTS", "Document Information", "Comments from the document properties"),
    ("FILENAME", "Document Information", "Name of the file this document is saved as"),
    ("KEYWORDS", "Document Information", "Tags from the document properties"),
    ("LASTSAVEDBY", "Document Information", "Who saved this document last"),
    ("NUMCHARS", "Document Information", "How many characters the document holds, without spaces"),
    ("NUMPAGES", "Document Information", "How many pages the whole document has"),
    ("NUMWORDS", "Document Information", "How many words the document holds"),
    ("REVNUM", "Document Information", "How many times this document has been saved"),
    ("SUBJECT", "Document Information", "Subject from the document properties"),
    ("TITLE", "Document Information", "Title from the document properties"),
    ("PAGE", "Numbering", "Number of the page the field sits on"),
    ("SECTION", "Numbering", "Number of the section the field sits in"),
    ("SECTIONPAGES", "Numbering", "How many pages this section has"),
    ("SEQ", "Numbering", "A numbered sequence (figures, tables…)"),
    ("PAGEREF", "Links and References", "Page on which a bookmarked passage falls"),
    ("REF", "Links and References", "Copy of the text a bookmark marks"),
    ("STYLEREF", "Links and References", "Text of the nearest paragraph in a style, for running headers"),
    ("TOC", "Index and Tables", "A table of contents"),
    ("MERGEFIELD", "Mail Merge", "A mail merge field"),
];

/// The categories, in list order ("(All)" first).
pub const FIELD_CATEGORIES: &[&str] =
    &["(All)", "Date and Time", "Document Information", "Links and References", "Index and Tables", "Mail Merge", "Numbering"];

/// Date and time pictures for the `\@` switch.
pub const DATE_FORMATS: &[&str] = &[
    "M/d/yyyy",
    "dddd, MMMM d, yyyy",
    "MMMM d, yyyy",
    "M/d/yy",
    "yyyy-MM-dd",
    "d-MMM-yy",
    "M.d.yyyy",
    "d MMMM yyyy",
    "MMMM yy",
    "MMM-yy",
    "M/d/yyyy h:mm am/pm",
    "M/d/yyyy h:mm:ss am/pm",
    "h:mm am/pm",
    "h:mm:ss am/pm",
    "HH:mm",
    "HH:mm:ss",
];

/// Number formats for the `\*` switch: (switch value, example).
pub const NUMBER_FORMATS: &[(&str, &str)] = &[
    ("", "(none)"),
    ("Arabic", "1, 2, 3, …"),
    ("alphabetic", "a, b, c, …"),
    ("ALPHABETIC", "A, B, C, …"),
    ("roman", "i, ii, iii, …"),
    ("ROMAN", "I, II, III, …"),
    ("Ordinal", "1st, 2nd, 3rd, …"),
    ("CardText", "One, Two, Three, …"),
    ("OrdText", "First, Second, Third, …"),
];

/// Capitalization formats for the `\*` switch of a text field: (switch, switch value, label).
const TEXT_FORMATS: &[(Option<CaseSwitch>, &str, &str)] = &[
    (None, "", "(none)"),
    (Some(CaseSwitch::Upper), "Upper", "Uppercase"),
    (Some(CaseSwitch::Lower), "Lower", "Lowercase"),
    (Some(CaseSwitch::FirstCap), "FirstCap", "First capital"),
    (Some(CaseSwitch::Caps), "Caps", "Title case"),
];

/// STYLEREF's options (ECMA-376 Part 1, 17.16.5.59): switch letter and label.
const STYLEREF_SWITCHES: &[(char, &str)] = &[
    ('l', "Take the last match on the page"),
    ('n', "Show its list number"),
    ('r', "Show its number relative to this field"),
    ('w', "Show its number with all higher levels"),
    ('t', "Number only, without the label's words"),
    ('p', "Add whether it is above or below"),
];

/// Whether `name`'s result is text, which the dialog offers a capitalization for.
fn takes_text_format(name: &str) -> bool {
    matches!(name, "AUTHOR" | "COMMENTS" | "FILENAME" | "KEYWORDS" | "LASTSAVEDBY" | "SUBJECT" | "TITLE" | "REF" | "STYLEREF" | "MERGEFIELD")
}

/// The capitalization switches of a field code as their [`TEXT_FORMATS`] values, in order.
fn text_formats(code: &str) -> Vec<&'static str> {
    let value = |case: CaseSwitch| TEXT_FORMATS.iter().find(|f| f.0 == Some(case)).map(|f| f.1);
    doc4me_layout::fields::case_switches(code).into_iter().filter_map(value).collect()
}

pub fn field_kind(name: &str) -> FieldKind {
    match name {
        "DATE" | "TIME" | "CREATEDATE" | "SAVEDATE" | "PRINTDATE" => FieldKind::Date,
        "PAGE" | "NUMPAGES" | "SECTION" | "SECTIONPAGES" | "NUMWORDS" | "NUMCHARS" | "REVNUM" => FieldKind::Number,
        "REF" | "PAGEREF" => FieldKind::Bookmark,
        "SEQ" => FieldKind::Sequence,
        "MERGEFIELD" => FieldKind::Merge,
        "TOC" => FieldKind::Toc,
        "STYLEREF" => FieldKind::Style,
        _ => FieldKind::Plain,
    }
}

/// The Field dialog: a field by category, its options, and the field code it makes (or the code
/// typed directly with Field Codes on).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldForm {
    pub category: String,
    pub name: String,
    /// `\@` picture for date fields; empty for the default of the text's language.
    pub date_format: String,
    /// `\*` value for number fields (empty = none).
    pub number_format: String,
    /// `\*` capitalization value for text fields (empty = none).
    pub text_format: String,
    /// Every capitalization switch of the code typed in Field Codes: the code keeps them all while
    /// the list shows the last of them.
    #[serde(skip)]
    typed_formats: Vec<&'static str>,
    /// Bookmark (REF, PAGEREF), sequence name (SEQ), merge field (MERGEFIELD) or style (STYLEREF).
    pub target: String,
    /// STYLEREF switches, as their letters ([`STYLEREF_SWITCHES`]).
    pub style_switches: String,
    /// Keep the formatting applied to the result when it updates (`\* MERGEFORMAT`).
    pub preserve: bool,
    /// Field Codes: type the code directly.
    pub codes: bool,
    pub code: String,
    #[serde(skip)]
    bookmarks: Vec<String>,
    #[serde(skip)]
    merge_fields: Vec<String>,
    /// Paragraph and character style names, for STYLEREF.
    #[serde(skip)]
    styles: Vec<String>,
}

impl FieldForm {
    pub fn new(app: &WordApp) -> FieldForm {
        let mut bookmarks: Vec<String> = app.session.doc.bookmarks().into_iter().map(|(n, _)| n).filter(|n| !n.starts_with('_')).collect();
        bookmarks.sort();
        bookmarks.dedup();
        let named = |s: &&doc4me_doc::Style| matches!(s.kind, doc4me_doc::StyleKind::Paragraph | doc4me_doc::StyleKind::Character) && !s.hidden;
        let mut styles: Vec<String> = app.session.doc.styles.styles.iter().filter(named).map(|s| s.name.clone()).collect();
        styles.sort_by_key(|n| n.to_lowercase());
        styles.dedup();
        let mut f = FieldForm {
            category: FIELD_CATEGORIES.first().copied().unwrap_or("(All)").to_string(),
            name: "DATE".into(),
            date_format: String::new(),
            number_format: String::new(),
            text_format: String::new(),
            typed_formats: Vec::new(),
            target: String::new(),
            style_switches: String::new(),
            preserve: true,
            codes: false,
            code: String::new(),
            bookmarks,
            merge_fields: app.session.merge.headers.clone(),
            styles,
        };
        f.select("DATE");
        f
    }

    /// Choose a field: its options start from sensible defaults.
    pub fn select(&mut self, name: &str) {
        self.name = name.to_string();
        self.number_format.clear();
        self.date_format.clear();
        self.style_switches.clear();
        self.choose_text_format("");
        self.target = match field_kind(name) {
            FieldKind::Bookmark => self.bookmarks.first().cloned().unwrap_or_default(),
            FieldKind::Sequence => "Figure".into(),
            FieldKind::Merge => self.merge_fields.first().cloned().unwrap_or_default(),
            FieldKind::Style => {
                let heading = self.styles.iter().find(|n| n.eq_ignore_ascii_case("Heading 1"));
                heading.or(self.styles.first()).cloned().unwrap_or_else(|| "Heading 1".into())
            }
            _ => String::new(),
        };
        self.code = self.instruction();
    }

    /// The field code the options make.
    pub fn instruction(&self) -> String {
        let mut s = self.name.clone();
        let target = self.target.trim();
        match field_kind(&self.name) {
            FieldKind::Date if !self.date_format.trim().is_empty() => s.push_str(&format!(" \\@ \"{}\"", self.date_format.trim().replace('"', ""))),
            FieldKind::Bookmark if !target.is_empty() => s.push_str(&format!(" {} \\h", target.split_whitespace().collect::<Vec<_>>().join("_"))),
            FieldKind::Sequence => s.push_str(&format!(
                " {}",
                if target.is_empty() { "Figure".to_string() } else { target.split_whitespace().collect::<Vec<_>>().join("_") }
            )),
            FieldKind::Merge if !target.is_empty() => {
                if target.contains(char::is_whitespace) {
                    s.push_str(&format!(" \"{}\"", target.replace('"', "")));
                } else {
                    s.push_str(&format!(" {target}"));
                }
            }
            FieldKind::Toc => s.push_str(" \\o \"1-3\" \\h \\z \\u"),
            FieldKind::Style if !target.is_empty() => {
                s.push_str(&format!(" \"{}\"", target.replace(['"', '\\'], "")));
                for (c, _) in STYLEREF_SWITCHES.iter().filter(|(c, _)| self.style_switches.contains(*c)) {
                    s.push_str(&format!(" \\{c}"));
                }
            }
            _ => {}
        }
        if matches!(field_kind(&self.name), FieldKind::Number | FieldKind::Sequence) && !self.number_format.is_empty() {
            s.push_str(&format!(" \\* {}", self.number_format));
        }
        if takes_text_format(&self.name) && !self.text_format.is_empty() {
            let chosen = [self.text_format.as_str()];
            let typed = self.typed_formats.last().is_some_and(|v| *v == self.text_format);
            for v in if typed { self.typed_formats.as_slice() } else { &chosen } {
                s.push_str(&format!(" \\* {v}"));
            }
        }
        if self.preserve && field_kind(&self.name) != FieldKind::Toc {
            s.push_str(" \\* MERGEFORMAT");
        }
        s
    }

    /// The code to insert: typed (Field Codes) or built from the options.
    pub fn final_code(&self) -> String {
        if self.codes { self.code.trim().to_string() } else { self.instruction() }
    }

    /// The Format list of a text field: the choice replaces the switches kept from a typed code.
    fn choose_text_format(&mut self, value: &str) {
        self.text_format = value.to_string();
        self.typed_formats.clear();
    }

    /// Field Codes and Hide Codes. Showing the code starts it from the options; hiding it takes the
    /// capitalization of a code typed for the chosen field.
    fn toggle_codes(&mut self) {
        let named = |code: &str| merge_field_name(code).map_or_else(|| doc4me_layout::fields::field_name(code), |_| "MERGEFIELD".into());
        if !self.codes {
            self.code = self.instruction();
        } else if takes_text_format(&self.name) && named(&self.code) == self.name {
            self.typed_formats = text_formats(&self.code);
            self.text_format = self.typed_formats.last().copied().unwrap_or_default().to_string();
        }
        self.codes = !self.codes;
    }

    /// The `insert.field` parameters (a merge field shows «name» until merged).
    pub fn params(&self) -> Option<Value> {
        let code = self.final_code();
        if code.is_empty() || code.len() > 4096 {
            return None;
        }
        Some(match merge_field_name(&code) {
            Some(field) => json!({"instr": code, "result": format!("«{field}»")}),
            None => json!({"instr": code}),
        })
    }
}

fn field_ui(app: &mut WordApp, ui: &mut Ui, f: &mut FieldForm) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.set_width(620.0);
    crate::rtl::horizontal_top(ui, |ui| {
        // Left: category and field names.
        crate::rtl::vertical(ui, |ui| {
            ui.set_width(200.0);
            ui.label(egui::RichText::new(tl!("Pick a field from the list")).font(semibold(12.5)));
            ui.label(tl!("Categories:"));
            let shown = tl!(f.category.as_str()).to_string();
            egui::ComboBox::from_id_salt("field_category").selected_text(shown).width(190.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for c in FIELD_CATEGORIES {
                        ui.pick_value(&mut f.category, (*c).to_string(), tl!(c));
                    }
                }),
            );
            ui.label(tl!("Field names:"));
            let mut picked = None;
            egui::Frame::new().stroke(Stroke::new(1.0, t.border)).inner_margin(2.0).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("field_names").max_height(230.0).auto_shrink([false, false]).show(ui, |ui| {
                    for (name, cat, _) in FIELDS {
                        if (f.category == "(All)" || f.category == *cat) && ui.pick_label(f.name == *name, *name).clicked() {
                            picked = Some(*name);
                        }
                    }
                });
            });
            if let Some(n) = picked {
                f.select(n);
            }
        });
        ui.add_space(14.0);
        // Right: the field's options, or its code.
        crate::rtl::vertical(ui, |ui| {
            ui.label(egui::RichText::new(tl!("Field properties")).font(semibold(12.5)));
            if let Some((_, _, desc)) = FIELDS.iter().find(|(n, _, _)| *n == f.name) {
                ui.label(egui::RichText::new(format!("{} {}", tl!("Description:"), tl!(desc))).small().color(t.text_dim));
            }
            ui.add_space(4.0);
            if f.codes {
                ui.label(tl!("Field codes:"));
                // It wraps, but Enter is OK: a line break would split a code.
                let code = egui::TextEdit::multiline(&mut f.code).return_key(None).desired_rows(3).desired_width(f32::INFINITY);
                ui.add(code.font(egui::TextStyle::Monospace));
                ui.label(egui::RichText::new(tl!("Type the field's name and its switches, for example PAGE \\* roman.")).small().color(t.text_dim));
            } else {
                field_options(ui, f, &t);
                ui.add_space(4.0);
                ui.checkbox(&mut f.preserve, tl!("Preserve formatting during updates"));
            }
        });
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Field code:")).font(semibold(12.0)));
        ui.label(egui::RichText::new(f.final_code()).monospace());
    });
    ui.horizontal(|ui| {
        let label = if f.codes { "Hide Codes" } else { "Field Codes" };
        if ui.button(tl!(label)).clicked() {
            f.toggle_codes();
        }
    });
    let params = f.params();
    let (ok, cancel) = buttons(ui, "OK", "Cancel", params.is_some());
    if ok && let Some(p) = params {
        let _ = app.run("insert.field", p);
    }
    ok || cancel
}

fn field_options(ui: &mut Ui, f: &mut FieldForm, t: &Tokens) {
    match field_kind(&f.name) {
        FieldKind::Date => {
            let label = ui.label(tl!("Date formats:"));
            ui.add(crate::widgets::text_line(&mut f.date_format).desired_width(f32::INFINITY)).labelled_by(label.id);
            egui::Frame::new().stroke(Stroke::new(1.0, t.border)).inner_margin(2.0).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("field_dates").max_height(170.0).auto_shrink([false, false]).show(ui, |ui| {
                    if ui.pick_label(f.date_format.trim().is_empty(), tl!("Default (field language)")).clicked() {
                        f.date_format.clear();
                    }
                    for pic in DATE_FORMATS {
                        let sample = doc4me_engine::cmd::insert::format_date(pic);
                        if ui.pick_label(f.date_format == *pic, sample).on_hover_text(*pic).clicked() {
                            f.date_format = (*pic).to_string();
                        }
                    }
                });
            });
        }
        FieldKind::Number | FieldKind::Sequence => {
            if field_kind(&f.name) == FieldKind::Sequence {
                let label = ui.label(tl!("Sequence name:"));
                ui.add(crate::widgets::text_line(&mut f.target).desired_width(200.0)).labelled_by(label.id);
            }
            let label = ui.label(tl!("Format:"));
            let shown = NUMBER_FORMATS.iter().find(|(v, _)| *v == f.number_format).map(|(_, l)| *l).unwrap_or("(none)");
            egui::ComboBox::from_id_salt("field_number")
                .selected_text(if shown == "(none)" { tl!(shown) } else { shown })
                .width(200.0)
                .show_ui(
                    ui,
                    crate::rtl::inside(|ui| {
                        for (v, l) in NUMBER_FORMATS {
                            ui.pick_value(&mut f.number_format, (*v).to_string(), if *l == "(none)" { tl!(l) } else { l });
                        }
                    }),
                )
                .response
                .labelled_by(label.id);
        }
        FieldKind::Bookmark => {
            let label = ui.label(tl!("Bookmark name:"));
            if f.bookmarks.is_empty() {
                ui.add(crate::widgets::text_line(&mut f.target).desired_width(200.0)).labelled_by(label.id);
                ui.label(egui::RichText::new(tl!("The document has no bookmarks yet.")).small().color(t.text_dim));
            } else {
                egui::ComboBox::from_id_salt("field_bookmark")
                    .selected_text(f.target.clone())
                    .width(200.0)
                    .show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for b in &f.bookmarks {
                                ui.pick_value(&mut f.target, b.clone(), b);
                            }
                        }),
                    )
                    .response
                    .labelled_by(label.id);
            }
        }
        FieldKind::Merge => {
            let label = ui.label(tl!("Field name:"));
            ui.add(crate::widgets::text_line(&mut f.target).desired_width(200.0)).labelled_by(label.id);
            if !f.merge_fields.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for m in f.merge_fields.clone() {
                        if ui.pick_label(f.target == m, &m).clicked() {
                            f.target = m;
                        }
                    }
                });
            }
        }
        FieldKind::Style => {
            let label = ui.label(tl!("Style name:"));
            egui::ComboBox::from_id_salt("field_style")
                .selected_text(tl!(&f.target))
                .width(200.0)
                .show_ui(
                    ui,
                    crate::rtl::inside(|ui| {
                        for name in &f.styles {
                            ui.pick_value(&mut f.target, name.clone(), tl!(name));
                        }
                    }),
                )
                .response
                .labelled_by(label.id);
            for (letter, label) in STYLEREF_SWITCHES {
                let mut on = f.style_switches.contains(*letter);
                if ui.checkbox(&mut on, tl!(label)).changed() {
                    f.style_switches.retain(|c| c != *letter);
                    if on {
                        f.style_switches.push(*letter);
                    }
                }
            }
        }
        FieldKind::Toc | FieldKind::Plain if takes_text_format(&f.name) => {}
        FieldKind::Toc | FieldKind::Plain => {
            ui.label(egui::RichText::new(tl!("This field has no options.")).small().color(t.text_dim));
        }
    }
    if takes_text_format(&f.name) {
        let label = ui.label(tl!("Format:"));
        let shown = TEXT_FORMATS.iter().find(|x| x.1 == f.text_format).map_or("(none)", |x| x.2);
        let mut picked = None;
        egui::ComboBox::from_id_salt("field_text_format")
            .selected_text(tl!(shown))
            .width(200.0)
            .show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (_, value, name) in TEXT_FORMATS {
                        if ui.pick_label(f.text_format == *value, tl!(name)).clicked() {
                            picked = Some(*value);
                        }
                    }
                }),
            )
            .response
            .labelled_by(label.id);
        if let Some(value) = picked {
            f.choose_text_format(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("one\ntwo")), Default::default())
    }

    /// The Drop Cap dialog opens on the paragraph's drop cap, sends only a font or distance that
    /// changed, and isn't there where a drop cap can't go.
    #[test]
    fn drop_cap_dialog_prefills_and_applies() {
        let mut a = app();
        let mut f = DropCapForm::read(&a).expect("the dialog");
        assert_eq!((f.position.as_str(), f.lines), ("none", 3));
        assert_eq!(f.params(), json!({"position": "none"}));
        (f.position, f.lines) = ("margin".into(), 4);
        assert_eq!(f.params(), json!({"position": "margin", "lines": 4, "keep": true}));
        f.distance = 12.0;
        f.font = "Liberation Mono".into();
        a.run("insert.dropCap", f.params()).unwrap();
        let f = DropCapForm::read(&a).expect("the dialog");
        assert_eq!((f.position.as_str(), f.lines, f.distance, f.font.as_str()), ("margin", 4, 12.0, "Liberation Mono"));
        a.run("ui.dialog", json!({"name": "dropCap"})).unwrap();
        assert!(matches!(&a.dialog, Some(crate::dialogs::Dialog::Insert(d)) if d.name() == "dropCap"));
        a.dialog = None;
        a.run("caret.docEnd", json!({})).unwrap();
        a.run("text.newParagraph", json!({})).unwrap();
        assert!(DropCapForm::read(&a).is_none(), "an empty paragraph");
    }

    /// Ink Equation: the pad recognises each stroke; Insert puts in the (corrected) text.
    #[test]
    fn ink_equation_pad_recognises_and_inserts() {
        let mut a = app();
        a.run("insert.inkEquation", json!({})).unwrap();
        let Some(crate::dialogs::Dialog::Insert(d)) = a.dialog.take() else { panic!("no dialog") };
        let InsertDialog::InkEquation(mut f) = *d else { panic!("not the ink pad") };
        f.strokes = vec![vec![[100.0, 60.0], [130.0, 100.0]], vec![[130.0, 60.0], [100.0, 100.0]]];
        f.recognise();
        assert_eq!(f.linear, "x");
        f.linear = "x^2".into();
        let undo = a.session.undo_depth();
        a.run("insert.inkEquation", json!({"linear": f.linear})).unwrap();
        assert_eq!(a.session.undo_depth(), undo + 1);
    }

    /// Online Video: the button asks for an address (no undo step); the inserted poster plays in
    /// the browser, from web addresses only.
    #[test]
    fn online_video_asks_for_an_address_and_plays_in_the_browser() {
        let mut a = app();
        let undo = a.session.undo_depth();
        a.run("insert.video", json!({})).unwrap();
        assert!(matches!(a.dialog.as_ref(), Some(crate::dialogs::Dialog::Insert(d)) if d.name() == "insertVideo"));
        assert_eq!(a.session.undo_depth(), undo, "asking adds no undo step");
        assert!(!a.session.dirty);
        a.dialog = None;
        assert!(a.run("insert.video", json!({"url": "ftp://example.com/v"})).is_err());
        a.run("insert.video", json!({"url": "https://vimeo.com/76979871"})).unwrap();
        assert_eq!(a.session.undo_depth(), undo + 1);
        a.run("picture.playVideo", json!({})).unwrap();
        assert_eq!(a.canvas.open_url.as_deref(), Some("https://vimeo.com/76979871"));
        // A request to open anything but a web address is ignored.
        a.canvas.open_url = None;
        a.session.ui_requests.push(json!({"openUrl": "file:///etc/passwd"}));
        a.run("view.zoom", json!({"percent": 100})).ok();
        assert_eq!(a.canvas.open_url, None);
    }

    /// More Columns: two unequal columns with a line between apply as one undo step.
    #[test]
    fn columns_dialog_applies_unequal_columns_in_one_step() {
        let mut a = app();
        a.run("ui.dialog", json!({"name": "columns"})).unwrap();
        let Some(crate::dialogs::Dialog::Insert(d)) = a.dialog.take() else { panic!("no dialog") };
        let InsertDialog::Columns(mut f) = *d else { panic!("not columns") };
        assert_eq!((f.count, f.equal), (1, true));
        f.preset("left");
        assert_eq!(f.current_preset(), Some("left"));
        // Widen the first column: the second gives up the room, the total stays the text width.
        if let Some(c) = f.cols.first_mut() {
            c.0 += 0.5;
        }
        f.rebalance(0);
        let total: f32 = f.cols.iter().map(|(w, s)| w + s).sum();
        assert!((total - f.text_width).abs() < 0.01, "{total} vs {}", f.text_width);
        f.separator = true;
        let undo_before = a.session.undo_depth();
        a.run("layout.columns", f.params()).unwrap();
        let c = doc4me_engine::cmd::page::sect(&a.session).columns;
        assert_eq!((c.count, c.separator, c.widths.len()), (2, true, 2));
        assert_eq!(a.session.undo_depth(), undo_before + 1, "one undo step");
        // The dialog reopens with what was applied.
        let again = ColumnsForm::read(&a);
        assert!(!again.equal && again.separator && again.cols.len() == 2);
        a.run("edit.undo", json!({})).unwrap();
        assert_eq!(doc4me_engine::cmd::page::sect(&a.session).columns.count, 1);
    }

    /// The Symbol dialog inserts in the chosen font and remembers the symbol.
    #[test]
    fn symbol_dialog_inserts_with_its_font() {
        let mut a = app();
        let mut f = SymbolForm::new(&a, 0);
        f.font = "DejaVu Sans".into();
        f.selected = Some('\u{2665}');
        let p = f.params().unwrap();
        assert_eq!(p, json!({"char": "\u{2665}", "font": "DejaVu Sans"}));
        a.run("insert.symbol", p).unwrap();
        remember_symbol(&mut a, "\u{2665}", "DejaVu Sans");
        assert!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body).starts_with('\u{2665}'));
        assert_eq!(a.ui.recent_symbols.first().map(|r| r.font.as_str()), Some("DejaVu Sans"));
        assert_eq!(subset_of('\u{2665}'), Some("Miscellaneous Symbols"));
        // (normal text) inserts without a font.
        f.font.clear();
        assert_eq!(f.params().unwrap(), json!({"char": "\u{2665}"}));
    }

    /// The Field dialog builds the field code from its options.
    #[test]
    fn field_dialog_builds_the_instruction() {
        let a = app();
        let mut f = FieldForm::new(&a);
        assert_eq!(f.instruction(), r"DATE \* MERGEFORMAT", "in the text's own language");
        f.date_format = "yyyy-MM-dd".into();
        f.preserve = false;
        assert_eq!(f.instruction(), r#"DATE \@ "yyyy-MM-dd""#);
        f.select("PAGE");
        f.number_format = "roman".into();
        assert_eq!(f.instruction(), r"PAGE \* roman");
        f.select("SEQ");
        f.target = "Table".into();
        assert_eq!(f.instruction(), r"SEQ Table");
        f.select("REF");
        f.target = "intro".into();
        assert_eq!(f.instruction(), r"REF intro \h");
        f.select("MERGEFIELD");
        f.target = "First Name".into();
        assert_eq!(f.params().unwrap(), json!({"instr": r#"MERGEFIELD "First Name""#, "result": "«First Name»"}));
        // Field Codes: the typed code wins.
        f.codes = true;
        f.code = "NUMPAGES \\* Arabic".into();
        assert_eq!(f.final_code(), "NUMPAGES \\* Arabic");
        f.code = "  ".into();
        assert!(f.params().is_none());
    }

    /// Text fields take a capitalization, before MERGEFORMAT; the others never do.
    #[test]
    fn a_text_fields_format_is_its_capitalization_switch() {
        let a = app();
        let mut f = FieldForm::new(&a);
        f.select("AUTHOR");
        assert_eq!(f.instruction(), r"AUTHOR \* MERGEFORMAT");
        for v in ["Upper", "Lower", "FirstCap", "Caps"] {
            f.choose_text_format(v);
            assert_eq!(f.instruction(), format!(r"AUTHOR \* {v} \* MERGEFORMAT"));
        }
        f.select("REF");
        f.target = "intro".into();
        f.choose_text_format("Upper");
        assert_eq!(f.instruction(), r"REF intro \h \* Upper \* MERGEFORMAT");
        f.select("STYLEREF");
        f.style_switches = "nl".into();
        f.choose_text_format("Caps");
        f.preserve = false;
        assert_eq!(f.instruction(), r#"STYLEREF "Heading 1" \l \n \* Caps"#);
        f.select("TITLE");
        assert_eq!(f.instruction(), "TITLE", "another field starts afresh");
        for name in ["DATE", "PAGE", "PAGEREF", "SEQ", "TOC"] {
            f.select(name);
            let before = f.instruction();
            f.text_format = "Upper".into();
            assert_eq!(f.instruction(), before, "{name}");
        }
    }

    /// Hide Codes takes over every capitalization switch of a code typed for the chosen field.
    #[test]
    fn hide_codes_keeps_the_typed_capitalization() {
        let a = app();
        let mut f = FieldForm::new(&a);
        let typed = |f: &mut FieldForm, code: &str| {
            f.toggle_codes();
            assert!(f.codes);
            f.code = code.into();
            f.toggle_codes();
        };
        f.select("SUBJECT");
        typed(&mut f, r#"SUBJECT "a \* Upper" \* lower \* CAPS \* MERGEFORMAT"#);
        assert_eq!((f.text_format.as_str(), f.final_code().as_str()), ("Caps", r"SUBJECT \* Lower \* Caps \* MERGEFORMAT"));
        typed(&mut f, r"TITLE \* Upper");
        assert_eq!(f.text_format, "Caps", "a code for another field leaves the list as it was");
        // A chosen format is the only one, and going back to the typed one brings no others.
        f.choose_text_format("Upper");
        f.choose_text_format("Caps");
        assert_eq!(f.final_code(), r"SUBJECT \* Caps \* MERGEFORMAT");
        typed(&mut f, "SUBJECT");
        assert_eq!(f.text_format, "");
        // A merge field's name can follow the type with no space.
        f.select("MERGEFIELD");
        f.toggle_codes();
        f.code = r#"MERGEFIELD"First Name" \* Lower"#.into();
        assert_eq!(f.params().unwrap()["result"], "«First Name»");
        f.toggle_codes();
        assert_eq!(f.text_format, "Lower");
        f.select("MERGEFIELD");
        typed(&mut f, r"MERGEFIELDX \* Lower");
        assert_eq!(f.text_format, "");
    }

    /// DATE and TIME follow the text's language, and stay so when updated.
    #[test]
    fn date_fields_start_in_the_texts_language() {
        let mut a = app();
        a.run("review.language", json!({"lang": "th-TH", "default": true})).unwrap();
        let mut f = FieldForm::new(&a);
        for name in ["DATE", "TIME"] {
            f.select(name);
            a.run("insert.field", f.params().unwrap()).unwrap();
        }
        let shown = |a: &WordApp| -> Vec<String> {
            let p = a.session.doc.body.first().and_then(|b| b.as_para()).unwrap();
            let result =
                |o: &doc4me_doc::InlineObject| if let doc4me_doc::InlineObject::Field { result, .. } = o { Some(result.clone()) } else { None };
            p.objects.iter().filter_map(result).collect()
        };
        let first = shown(&a);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0], doc4me_engine::cmd::insert::format_date_in("d/M/yyyy", Some("th-TH")));
        assert!(first[1].contains(':') && !first[1].to_lowercase().contains('m'), "{first:?}");
        a.run("references.updateFields", json!({"all": true})).unwrap();
        assert_eq!(shown(&a)[0], first[0]);
    }
}

#[cfg(test)]
#[path = "window_tests/insert.rs"]
mod window_insert;
