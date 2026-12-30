//! Date and Time, Cross-reference, Edit Chart Title and Cell Margins: small dialogs that each end
//! in one command (`insert.dateTime`, `insert.crossReference`, `chart.title`, `table.cellMargins`),
//! so scripts and agents get the same result without them. Shown through
//! [`crate::dialogs_insert::InsertDialog`].

use crate::options::MeasureExt as _;
use crate::widgets::SteadyPick as _;
use doc4me_engine::cmd::insert::{format_date_in, valid_date_picture};
use egui::{RichText, ScrollArea, Ui};
use serde::Serialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::dialogs_insert::DATE_FORMATS;

// ---------------------------------------------------------------------------------------------
// Date and Time

/// Day-first date and time pictures, for every language but English and Thai.
const DAY_FIRST: &[&str] = &[
    "dd/MM/yyyy",
    "dddd, d MMMM yyyy",
    "d MMMM yyyy",
    "dd/MM/yy",
    "yyyy-MM-dd",
    "d-MMM-yy",
    "dd.MM.yyyy",
    "MMM-yy",
    "dd/MM/yyyy HH:mm",
    "dd/MM/yyyy HH:mm:ss",
    "HH:mm",
    "HH:mm:ss",
];

const PORTUGUESE: &[&str] = &[
    "dd/MM/yyyy",
    "dddd, d 'de' MMMM 'de' yyyy",
    "d 'de' MMMM 'de' yyyy",
    "dd/MM/yy",
    "yyyy-MM-dd",
    "d-MMM-yy",
    "dd.MM.yyyy",
    "d MMMM yyyy",
    "MMM-yy",
    "dd/MM/yyyy HH:mm",
    "dd/MM/yyyy HH:mm:ss",
    "HH:mm",
    "HH:mm:ss",
];

const THAI: &[&str] = &[
    "d/M/yyyy",
    "d MMMM yyyy",
    "'วัน'dddd'ที่' d MMMM yyyy",
    "d MMM yy",
    "d MMM yyyy",
    "dd/MM/yyyy",
    "yyyy-MM-dd",
    "MMMM yyyy",
    "d/M/yyyy HH:mm",
    "HH:mm 'น.'",
    "HH:mm:ss 'น.'",
];

/// The languages with month and day names of their own (tag, name in that language).
const LANGUAGES: [(&str, &str); 6] = [
    ("th-TH", "ไทย"),
    ("en-US", "English (United States)"),
    ("pt-BR", "Português (Brasil)"),
    ("es-ES", "Español"),
    ("fr-FR", "Français"),
    ("de-DE", "Deutsch"),
];

fn date_formats(language: &str) -> Vec<&'static str> {
    match language {
        "th-TH" => THAI.to_vec(),
        "pt-BR" => PORTUGUESE.to_vec(),
        "en-US" => {
            let mut list = DATE_FORMATS.to_vec();
            list.insert(list.len().min(1), "dd/MM/yyyy");
            list
        }
        _ => DAY_FIRST.to_vec(),
    }
}

/// The offered language `tag` reads as, by its first part.
fn offered(tag: &str) -> Option<&'static str> {
    let first = |t: &str| t.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
    LANGUAGES.iter().map(|(t, _)| *t).find(|t| first(t) == first(tag))
}

/// What the Date & Time dialog shows as it goes into the document: every format, today's date in it, and
/// the languages' names.
#[cfg(test)]
pub(crate) fn date_samples() -> Vec<String> {
    let mut out = Vec::new();
    for (tag, name) in LANGUAGES {
        out.push(name.to_string());
        for picture in date_formats(tag) {
            out.extend([picture.to_string(), format_date_in(picture, Some(tag))]);
        }
    }
    out
}

/// Insert › Date & Time.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateTimeForm {
    /// A Word date picture, picked or typed.
    pub format: String,
    pub language: String,
    /// Insert a DATE field rather than text.
    pub update: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl DateTimeForm {
    /// The saved default, or the first format of the interface's language.
    pub fn new(app: &WordApp) -> DateTimeForm {
        let language = offered(&app.ui.date_time_language).or_else(|| offered(crate::i18n::current().code())).unwrap_or("en-US");
        let saved = &app.ui.date_time_format;
        let format =
            if valid_date_picture(saved) { saved.clone() } else { date_formats(language).first().copied().unwrap_or("M/d/yyyy").to_string() };
        DateTimeForm { format, language: language.to_string(), update: app.ui.date_time_update, message: String::new() }
    }

    /// `insert.dateTime` parameters. An empty format leaves the engine its own default.
    pub fn params(&self) -> Value {
        let mut params = json!({"language": self.language, "update": self.update});
        if !self.format.is_empty() {
            params["format"] = json!(self.format);
        }
        params
    }

    fn choose_language(&mut self, tag: &str) {
        // A format of the old language's list gives way to the new one's first; a typed one stays.
        if date_formats(&self.language).contains(&self.format.as_str()) {
            self.format = date_formats(tag).first().copied().unwrap_or_default().to_string();
        }
        self.language = tag.to_string();
    }

    fn set_default(&mut self, app: &mut WordApp) {
        self.message = if self.format.is_empty() {
            tl!("Defaults were kept. Choose a date format to save new defaults.")
        } else if valid_date_picture(&self.format) {
            app.ui.date_time_format = self.format.clone();
            app.ui.date_time_language = self.language.clone();
            app.ui.date_time_update = self.update;
            tl!("Default format saved.")
        } else {
            tl!("Invalid date format. Default was not changed.")
        }
        .to_string();
    }
}

pub fn date_time_ui(app: &mut WordApp, ui: &mut Ui, f: &mut DateTimeForm) -> bool {
    ui.set_min_width(420.0);
    crate::rtl::horizontal_top(ui, |ui| {
        crate::rtl::vertical(ui, |ui| {
            ui.set_width(230.0);
            ui.label(tl!("Date formats:"));
            egui::Frame::new().stroke(ui.visuals().widgets.noninteractive.bg_stroke).inner_margin(2.0).show(ui, |ui| {
                ScrollArea::vertical().id_salt("date_formats").max_height(230.0).auto_shrink([false, false]).show(ui, |ui| {
                    for picture in date_formats(&f.language) {
                        if ui.pick_label(f.format == picture, format_date_in(picture, Some(&f.language))).clicked() {
                            f.format = picture.to_string();
                            f.message.clear();
                        }
                    }
                });
            });
        });
        ui.add_space(12.0);
        crate::rtl::vertical(ui, |ui| {
            ui.label(tl!("Language"));
            let shown = LANGUAGES.iter().find(|(t, _)| *t == f.language).map_or("", |(_, n)| n);
            egui::ComboBox::from_id_salt("date_language").selected_text(shown).width(170.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (tag, name) in LANGUAGES {
                        if ui.pick_label(f.language == tag, name).clicked() {
                            f.choose_language(tag);
                        }
                    }
                }),
            );
            ui.add_space(8.0);
            let label = ui.label(tl!("Custom format"));
            let field = ui.add(crate::widgets::text_line(&mut f.format).char_limit(120).desired_width(170.0)).labelled_by(label.id);
            if field.changed() {
                f.message.clear();
            }
            if valid_date_picture(&f.format) {
                ui.label(RichText::new(format_date_in(&f.format, Some(&f.language))).weak());
            }
            ui.add_space(8.0);
            ui.checkbox(&mut f.update, tl!("Update automatically"));
        });
    });
    if ui.button(tl!("Set as Default")).clicked() {
        f.set_default(app);
    }
    if !f.message.is_empty() {
        ui.label(RichText::new(crate::i18n::refusal(f.message.as_str())).weak());
    }
    let (ok, cancel) = crate::dialogs::buttons(ui, tl!("OK"));
    if ok && let Err(error) = app.run("insert.dateTime", f.params()) {
        f.message = error;
        return false;
    }
    ok || cancel
}

// ---------------------------------------------------------------------------------------------
// Cross-reference

/// Reference types (`insert.crossReference`'s `to`, label).
const REF_TYPES: [(&str, &str); 5] =
    [("heading", "Heading"), ("bookmark", "Bookmark"), ("equation", "Equation"), ("figure", "Figure"), ("table", "Table")];

/// Insert › Cross-reference. It stays open after Insert, so several references can go in one
/// after another.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossRefForm {
    /// `heading`, `bookmark`, `equation`, `figure`, `table`, or `label:<Name>`.
    pub to: String,
    /// `text`, `page`, `number` or `aboveBelow`.
    pub show: String,
    /// The document's targets of this type.
    pub targets: Vec<String>,
    pub selected: Option<usize>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// The document, its revision and the type `targets` was read for.
    #[serde(skip)]
    read: Option<(u64, u64, String)>,
}

impl CrossRefForm {
    pub fn new(app: &WordApp) -> CrossRefForm {
        let mut f = CrossRefForm { to: "heading".into(), show: "text".into(), ..Default::default() };
        f.refresh(app);
        f
    }

    /// Reads the targets again when the document or the type changed. The target picked stays
    /// picked while it is still listed; one whose text was edited keeps its place in the list.
    fn refresh(&mut self, app: &WordApp) {
        let now = (app.session.document_id(), app.session.rev(), self.to.clone());
        if self.read.as_ref() == Some(&now) {
            return;
        }
        let same_type = self.read.as_ref().is_some_and(|r| r.0 == now.0 && r.2 == now.2);
        let targets = doc4me_engine::cmd::citations::cross_reference_targets(&app.session, &self.to);
        let kept = self.selected.and_then(|i| self.targets.get(i)).and_then(|t| targets.iter().position(|x| x == t));
        let same_place = self.selected.filter(|&i| same_type && self.targets.len() == targets.len() && i < targets.len());
        self.selected = kept.or(same_place).or(if targets.is_empty() { None } else { Some(0) });
        self.targets = targets;
        self.read = Some(now);
    }

    /// What can be inserted for this type: (`show`, label).
    fn shows(&self) -> &'static [(&'static str, &'static str)] {
        match self.to.as_str() {
            "heading" => &[("text", "Heading text"), ("page", "Page number"), ("aboveBelow", "Above/below")],
            "bookmark" => &[("text", "Bookmark text"), ("page", "Page number"), ("aboveBelow", "Above/below")],
            _ => &[("text", "Entire caption"), ("number", "Only label and number"), ("page", "Page number"), ("aboveBelow", "Above/below")],
        }
    }

    /// `insert.crossReference` parameters, `None` with nothing picked.
    pub fn params(&self) -> Option<Value> {
        let target = self.targets.get(self.selected?)?;
        Some(json!({"to": self.to, "target": target, "show": self.show}))
    }
}

pub fn cross_ref_ui(app: &mut WordApp, ui: &mut Ui, f: &mut CrossRefForm) -> bool {
    ui.set_width(420.0);
    f.refresh(app);
    let mut types: Vec<(String, String)> = REF_TYPES.iter().map(|(v, l)| ((*v).to_string(), tl!(l).to_string())).collect();
    for label in crate::dialogs_refs::own_caption_labels(app) {
        types.push((format!("label:{label}"), label));
    }
    ui.horizontal(|ui| {
        crate::rtl::vertical(ui, |ui| {
            ui.label(tl!("Reference type:"));
            let shown = types.iter().find(|(v, _)| *v == f.to).map(|(_, l)| l.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("reference_type").selected_text(shown).width(180.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (value, label) in &types {
                        if ui.pick_label(f.to == *value, label.as_str()).clicked() {
                            f.to = value.clone();
                            f.message.clear();
                        }
                    }
                }),
            );
        });
        crate::rtl::vertical(ui, |ui| {
            ui.label(tl!("Insert reference to:"));
            if !f.shows().iter().any(|(v, _)| *v == f.show) {
                f.show = "text".into();
            }
            let shown = f.shows().iter().find(|(v, _)| *v == f.show).map(|(_, l)| tl!(l)).unwrap_or_default();
            egui::ComboBox::from_id_salt("reference_show").selected_text(shown).width(200.0).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (value, label) in f.shows() {
                        if ui.pick_label(f.show == *value, tl!(label)).clicked() {
                            f.show = (*value).to_string();
                        }
                    }
                }),
            );
        });
    });
    f.refresh(app);
    ui.add_space(6.0);
    ui.label(tl!("For which item:"));
    egui::Frame::new().stroke(ui.visuals().widgets.noninteractive.bg_stroke).inner_margin(2.0).show(ui, |ui| {
        let row = ui.spacing().interact_size.y;
        ScrollArea::vertical().id_salt("reference_targets").max_height(200.0).auto_shrink([false, false]).show_rows(
            ui,
            row,
            f.targets.len().max(1),
            |ui, rows| {
                if f.targets.is_empty() {
                    ui.label(RichText::new(tl!("Nothing of this type in the document.")).weak());
                }
                for i in rows {
                    let Some(target) = f.targets.get(i) else { continue };
                    if ui.pick_label(f.selected == Some(i), target.as_str()).clicked() {
                        f.selected = Some(i);
                        f.message.clear();
                    }
                }
            },
        );
    });
    if !f.message.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(f.message.as_str()));
    }
    let mut close = false;
    ui.add_space(8.0);
    ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
        close = ui.button(tl!("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
        let params = f.params();
        let insert = ui.add_enabled(params.is_some(), crate::widgets::primary_button(ui, tl!("Insert"))).clicked()
            || (params.is_some() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if insert && let Some(params) = params {
            f.message = app.run("insert.crossReference", params).err().unwrap_or_default();
        }
    });
    close
}

// ---------------------------------------------------------------------------------------------
// Edit Chart Title

/// Chart Design › Chart Title › Edit Title….
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartTitleForm {
    pub text: String,
    #[serde(skip)]
    was: String,
    /// The selection it opened on: its chart is the one to change.
    #[serde(skip)]
    over: doc4me_engine::Selection,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl ChartTitleForm {
    /// `None` without a selected chart.
    pub fn new(app: &WordApp) -> Option<ChartTitleForm> {
        let text = doc4me_engine::cmd::chart::selected_chart(&app.session)?.title.clone().unwrap_or_default();
        Some(ChartTitleForm { was: text.clone(), text, over: app.session.sel.clone(), message: String::new() })
    }
}

pub fn chart_title_ui(app: &mut WordApp, ui: &mut Ui, f: &mut ChartTitleForm) -> bool {
    ui.set_min_width(320.0);
    let label = ui.label(tl!("Title"));
    let field = ui.add(crate::widgets::text_line(&mut f.text).char_limit(doc4me_doc::chart::MAX_TEXT).desired_width(300.0)).labelled_by(label.id);
    if ui.memory(|m| m.focused().is_none()) {
        field.request_focus();
    }
    if !f.message.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(f.message.as_str()));
    }
    let (ok, cancel) = crate::dialogs::buttons(ui, tl!("OK"));
    if ok && f.text != f.was {
        // A control client can move the selection behind the dialog.
        if app.session.sel != f.over || doc4me_engine::cmd::chart::selected_chart(&app.session).is_none() {
            f.message = tl!("The selection changed while this dialog was open. Cancel, then choose Edit Title again.").to_string();
            return false;
        }
        let text = f.text.trim();
        let text = if text.is_empty() { Value::Null } else { json!(text) };
        if let Err(error) = app.run("chart.title", json!({"text": text})) {
            f.message = error;
            return false;
        }
    }
    ok || cancel
}

// ---------------------------------------------------------------------------------------------
// Cell Margins

const SIDES: [(&str, &str); 4] = [("top", "Top"), ("left", "Left"), ("bottom", "Bottom"), ("right", "Right")];
const MAX_MARGIN: f32 = 144.0;

/// Table Layout › Cell Margins: the table's default margins in points (top, left, bottom, right).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellMarginsForm {
    pub margins: [f32; 4],
    #[serde(skip)]
    was: [f32; 4],
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl CellMarginsForm {
    /// `None` outside a table. Word's default stands in where the table and its style set none.
    pub fn new(app: &WordApp) -> Option<CellMarginsForm> {
        const WORD: [f32; 4] = [0.0, 5.4, 0.0, 5.4];
        let (tp, _, _) = app.session.sel.focus.path.cell()?;
        let table = app.session.doc.table(app.session.sel.focus.story, &tp)?;
        let style = table.props.style.as_deref().and_then(|id| app.session.doc.styles.table_style(id));
        let set = table.props.cell_margins.or_else(|| style.and_then(|s| s.parts.cell_margins)).unwrap_or(WORD);
        let mut margins = WORD;
        for (slot, v) in margins.iter_mut().zip(set) {
            if v.is_finite() {
                *slot = v.clamp(0.0, MAX_MARGIN);
            }
        }
        Some(CellMarginsForm { margins, was: margins, message: String::new() })
    }
}

pub fn cell_margins_ui(app: &mut WordApp, ui: &mut Ui, f: &mut CellMarginsForm) -> bool {
    ui.set_min_width(240.0);
    let unit = app.session.units();
    let k = unit.pt_per_unit();
    crate::rtl::Grid::new("cell_margins").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        for ((_, name), margin) in SIDES.iter().zip(f.margins.iter_mut()) {
            let label = ui.label(tl!(name));
            let mut v = *margin / k;
            if ui
                .add(crate::numfield::NumField::new(&mut v).speed(0.5 / k).range(0.0..=MAX_MARGIN / k).measure(unit).max_decimals(2))
                .labelled_by(label.id)
                .changed()
            {
                *margin = (v * k).clamp(0.0, MAX_MARGIN);
            }
            ui.end_row();
        }
    });
    if !f.message.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(f.message.as_str()));
    }
    let (ok, cancel) = crate::dialogs::buttons(ui, tl!("OK"));
    // OK with nothing changed keeps the margins as the table or its style has them.
    if ok && f.margins != f.was {
        let params: serde_json::Map<String, Value> = SIDES.iter().zip(f.margins).map(|((key, _), v)| ((*key).to_string(), json!(v))).collect();
        if let Err(error) = app.run("table.cellMargins", Value::Object(params)) {
            f.message = error;
            return false;
        }
    }
    ok || cancel
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(text: &str) -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), Default::default())
    }

    #[test]
    fn a_custom_date_format_is_sent_and_only_a_valid_one_becomes_the_default() {
        let mut a = app("");
        a.ui.date_time_language = "en-GB".into();
        let mut f = DateTimeForm::new(&a);
        assert_eq!((f.format.as_str(), f.language.as_str()), ("M/d/yyyy", "en-US"));
        f.choose_language("th-TH");
        assert_eq!(f.format, "d/M/yyyy", "a listed format follows the language");
        f.format = "'Day 'dd/MM/yyyy".into();
        f.choose_language("en-US");
        assert_eq!(f.params(), json!({"format": "'Day 'dd/MM/yyyy", "language": "en-US", "update": false}), "a typed one stays");
        f.set_default(&mut a);
        assert_eq!(DateTimeForm::new(&a).format, "'Day 'dd/MM/yyyy");
        for bad in ["bad\\picture", ""] {
            f.format = bad.into();
            f.set_default(&mut a);
            assert_eq!(a.ui.date_time_format, "'Day 'dd/MM/yyyy", "{bad:?}");
        }
        assert_eq!(f.params(), json!({"language": "en-US", "update": false}));
        for (tag, _) in LANGUAGES {
            for picture in date_formats(tag) {
                assert!(valid_date_picture(picture), "{picture}");
            }
        }
    }

    #[test]
    fn a_cross_reference_target_keeps_its_place_when_its_text_is_edited() {
        let mut a = app("One\nTwo\nThree");
        for i in 0..3 {
            a.run("caret.set", json!({"pos": doc4me_doc::Pos::body(i, 0)})).unwrap();
            a.run("para.style", json!({"style": "Heading1"})).unwrap();
        }
        assert_eq!(a.run("insert.crossReference", json!({})).unwrap(), json!({"pending": "crossReference"}));
        let mut f = CrossRefForm::new(&a);
        assert_eq!(f.targets, ["One", "Two", "Three"]);
        f.selected = Some(1);
        a.run("caret.set", json!({"pos": doc4me_doc::Pos::body(1, 3)})).unwrap();
        a.run("text.insert", json!({"text": "!"})).unwrap();
        f.refresh(&a);
        assert_eq!(f.params(), Some(json!({"to": "heading", "target": "Two!", "show": "text"})));
        a.run("caret.docEnd", json!({})).unwrap();
        a.run("insert.crossReference", f.params().unwrap()).unwrap();
        f.to = "table".into();
        f.refresh(&a);
        assert_eq!((f.targets.len(), f.params()), (0, None));
    }

    #[test]
    fn cell_margins_and_chart_title_open_only_where_they_apply() {
        let mut a = app("text");
        assert!(CellMarginsForm::new(&a).is_none() && ChartTitleForm::new(&a).is_none());
        a.run("insert.table", json!({"rows": 1, "cols": 1})).unwrap();
        assert_eq!(a.run("table.cellMargins", json!({})).unwrap(), json!({"pending": "tableCellMargins"}));
        a.run("table.cellMargins", json!({"top": 3, "left": 4, "bottom": 5, "right": 6})).unwrap();
        assert_eq!(CellMarginsForm::new(&a).unwrap().margins, [3.0, 4.0, 5.0, 6.0]);
    }
}
