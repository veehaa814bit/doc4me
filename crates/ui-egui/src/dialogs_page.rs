//! Layout › Page Setup: margins, paper, layout and the document grid. OK applies what was changed as
//! one undo step; settings that don't fit keep the dialog open and say why.

use doc4me_doc::section::{DocGridType, SectionProps, SectionStart};
use egui::Ui;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::WordApp;
use crate::dialogs::{book_fold_preview, buttons, set_default};
use crate::numfield::NumField;
use crate::options::MeasureExt as _;
use crate::theme::semibold;
use crate::widgets::SteadyPick as _;

/// What the dialog shows: lengths in points, `grid` as (kind, lines, characters).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub width: f32,
    pub height: f32,
    pub landscape: bool,
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    pub gutter: f32,
    pub gutter_at_top: bool,
    pub mirror: bool,
    pub book_fold: bool,
    pub sheets: u32,
    pub header: f32,
    pub footer: f32,
    pub start: SectionStart,
    pub valign: doc4me_doc::props::VAlign,
    pub first: bool,
    pub odd_even: bool,
    pub rtl: bool,
    pub grid: (u8, u32, u32),
}

/// The dialog.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageForm {
    pub tab: usize,
    pub now: Shown,
    /// As it opened: only what differs is applied.
    #[serde(skip)]
    was: Shown,
    pub apply: String,
    /// The document has several sections, so This section isn't all of it.
    sections: bool,
    pub message: String,
}

/// The page's tabs.
const TABS: [&str; 4] = ["Margins", "Paper", "Layout", "Document Grid"];
/// The Paper tab, where Size › More Paper Sizes goes.
pub(crate) const PAPER_TAB: usize = 1;

const STARTS: [(SectionStart, &str); 5] = [
    (SectionStart::Continuous, "Continuous"),
    (SectionStart::NextColumn, "New Column"),
    (SectionStart::NextPage, "Next Page"),
    (SectionStart::EvenPage, "Even Page"),
    (SectionStart::OddPage, "Odd Page"),
];

impl PageForm {
    /// The setup of the section holding the caret.
    pub fn read(app: &WordApp, tab: usize) -> PageForm {
        let sp = doc4me_engine::cmd::page::sect(&app.session);
        let settings = &app.session.doc.settings;
        let kind = match sp.doc_grid.map(|g| g.kind) {
            Some(DocGridType::Lines) => 1,
            Some(DocGridType::LinesAndChars) => 2,
            Some(DocGridType::SnapToChars) => 3,
            _ => 0,
        };
        let size = app.session.doc.styles.resolve_char(Some("Normal"), &Default::default()).size;
        // A booklet's page is half a sheet: the dialog shows the paper.
        let (w, h) = if settings.book_fold { (sp.page_h.min(sp.page_w * 2.0), sp.page_h.max(sp.page_w * 2.0)) } else { (sp.page_w, sp.page_h) };
        let now = Shown {
            width: w,
            height: h,
            landscape: sp.landscape,
            top: sp.margin_top,
            bottom: sp.margin_bottom,
            left: sp.margin_left,
            right: sp.margin_right,
            gutter: sp.gutter,
            gutter_at_top: settings.gutter_at_top,
            mirror: settings.mirror_margins,
            book_fold: settings.book_fold,
            sheets: settings.book_fold_sheets,
            header: sp.header,
            footer: sp.footer,
            start: sp.start,
            valign: sp.valign,
            first: sp.title_page,
            odd_even: settings.even_odd_headers,
            rtl: sp.rtl,
            grid: (kind, sp.grid_lines_per_page().min(1000), sp.grid_chars_per_line(size).min(1000)),
        };
        PageForm { tab, was: now.clone(), now, apply: "section".into(), sections: app.session.doc.sections().len() > 1, message: String::new() }
    }

    /// What the dialog changed, for `layout.pageSetup`: empty when nothing.
    pub fn change(&self) -> Map<String, Value> {
        let (now, was) = (&self.now, &self.was);
        let mut c = Map::new();
        let turned = now.landscape != was.landscape;
        // Either way round it is the same paper: turning the page is its orientation.
        let paper = |s: &Shown| (s.width.min(s.height), s.width.max(s.height));
        let (new, old) = (paper(now), paper(was));
        if moved(new.0, old.0) || moved(new.1, old.1) {
            c.insert("width".into(), json!(now.width));
            c.insert("height".into(), json!(now.height));
        }
        if turned {
            c.insert("orientation".into(), json!(if now.landscape { "landscape" } else { "portrait" }));
        }
        for (key, a, b) in
            [("top", now.top, was.top), ("bottom", now.bottom, was.bottom), ("left", now.left, was.left), ("right", now.right, was.right)]
        {
            if turned || moved(a, b) {
                c.insert(key.into(), json!(a));
            }
        }
        for (key, a, b) in [("gutter", now.gutter, was.gutter), ("header", now.header, was.header), ("footer", now.footer, was.footer)] {
            if moved(a, b) {
                c.insert(key.into(), json!(a));
            }
        }
        for (key, a, b) in [
            ("gutterAtTop", now.gutter_at_top, was.gutter_at_top),
            ("mirror", now.mirror, was.mirror),
            ("bookFold", now.book_fold, was.book_fold),
            ("differentFirstPage", now.first, was.first),
            ("differentOddEven", now.odd_even, was.odd_even),
            ("rtl", now.rtl, was.rtl),
        ] {
            if a != b {
                c.insert(key.into(), json!(a));
            }
        }
        if now.book_fold && now.sheets != was.sheets {
            c.insert("sheets".into(), json!(now.sheets));
        }
        if now.start != was.start {
            c.insert("start".into(), json!(doc4me_engine::cmd::page::start_name(now.start)));
        }
        if now.valign != was.valign {
            c.insert("verticalAlign".into(), json!(valign_name(now.valign)));
        }
        if now.grid != was.grid {
            let kind = ["none", "lines", "linesAndChars", "snapToChars"].get(usize::from(now.grid.0)).copied().unwrap_or("none");
            let mut grid = json!({"type": kind});
            if now.grid.1 != was.grid.1 {
                grid["linesPerPage"] = json!(now.grid.1);
            }
            if now.grid.2 != was.grid.2 {
                grid["charsPerLine"] = json!(now.grid.2);
            }
            c.insert("grid".into(), grid);
        }
        c
    }

    /// Turn the page: its sides trade places and the margins go round with the text, as Word shows.
    fn turn(&mut self, landscape: bool) {
        let s = &mut self.now;
        let mut x = SectionProps { page_w: s.width, page_h: s.height, landscape: s.landscape, ..Default::default() };
        (x.margin_top, x.margin_bottom, x.margin_left, x.margin_right) = (s.top, s.bottom, s.left, s.right);
        x.set_landscape(landscape);
        (s.width, s.height, s.landscape) = (x.page_w, x.page_h, x.landscape);
        (s.top, s.bottom, s.left, s.right) = (x.margin_top, x.margin_bottom, x.margin_left, x.margin_right);
    }
}

/// `layout.verticalAlign`'s name for a value.
fn valign_name(v: doc4me_doc::props::VAlign) -> &'static str {
    use doc4me_doc::props::VAlign;
    match v {
        VAlign::Top => "top",
        VAlign::Center => "center",
        VAlign::Justify => "justify",
        VAlign::Bottom => "bottom",
    }
}

/// Whether a length was changed, not only read back from its box.
fn moved(a: f32, b: f32) -> bool {
    (a - b).abs() > 0.004
}

fn heading(ui: &mut Ui, text: &'static str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!(text)).font(semibold(12.5)));
}

/// A length box, `least`–`most` in points.
fn length(ui: &mut Ui, v: &mut f32, least: f32, most: f32) -> egui::Response {
    let unit = crate::options::unit();
    let k = unit.pt_per_unit();
    let field = NumField::scaled(v, k).speed(3.6 / k).range(least / k..=most / k).clamp_existing_to_range(false).measure(unit);
    ui.add(field.max_decimals(2).width(76.0))
}

pub(crate) fn show(app: &mut WordApp, ui: &mut Ui, f: &mut PageForm) -> bool {
    ui.horizontal(|ui| {
        crate::dialog_keys::tabs(ui, &mut f.tab, &TABS);
    });
    ui.separator();
    ui.set_min_width(400.0);
    match f.tab {
        PAPER_TAB => paper(ui, f),
        2 => layout(ui, f),
        3 => grid(ui, f),
        _ => margins(ui, f),
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(tl!("Apply to:"));
        let mut options = vec![("document", "Whole document"), ("forward", "This point forward")];
        if doc4me_engine::cmd::page::selection_sectionable(&app.session) {
            options.insert(0, ("selection", "Selected text"));
        }
        if f.sections {
            options.insert(0, ("section", "This section"));
        }
        // With one section it is the whole document.
        let shown = options.iter().find(|(key, _)| *key == f.apply).map_or("Whole document", |(_, label)| *label);
        egui::ComboBox::from_id_salt("page_apply").selected_text(tl!(shown)).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (key, label) in &options {
                    ui.pick_value(&mut f.apply, (*key).to_string(), tl!(label));
                }
            }),
        );
    });
    if !f.message.is_empty() {
        ui.colored_label(crate::theme::Tokens::get(ui.ctx()).red, crate::i18n::refusal(f.message.as_str()));
    }
    let save_default = ui.button(tl!("Set As Default")).on_hover_text(tl!("When creating new documents")).clicked();
    let (ok, cancel) = buttons(ui, tl!("OK"));
    if ok || save_default {
        let change = f.change();
        if !change.is_empty()
            && let Err(error) = app.run("layout.pageSetup", json!({"change": change, "apply": f.apply}))
        {
            f.message = error;
            return false;
        }
        if save_default {
            set_default(app, "layout.setDefault", Value::Null, "new");
        }
        return true;
    }
    cancel
}

fn margins(ui: &mut Ui, f: &mut PageForm) {
    let s = &mut f.now;
    heading(ui, "Margins");
    crate::rtl::Grid::new("ps").num_columns(4).show(ui, |ui| {
        // A top or bottom below zero is exact: the text runs under a tall header or footer.
        ui.label(tl!("Top:"));
        length(ui, &mut s.top, -1584.0, 1584.0);
        ui.label(tl!("Bottom:"));
        length(ui, &mut s.bottom, -1584.0, 1584.0);
        ui.end_row();
        ui.label(if s.mirror { tl!("Inside:") } else { tl!("Left:") });
        length(ui, &mut s.left, 0.0, 1584.0);
        ui.label(if s.mirror { tl!("Outside:") } else { tl!("Right:") });
        length(ui, &mut s.right, 0.0, 1584.0);
        ui.end_row();
        ui.label(tl!("Gutter:"));
        length(ui, &mut s.gutter, 0.0, 1000.0);
        // Mirrored pages and booklets keep the gutter at the binding edge, as in Word.
        if s.mirror || s.book_fold {
            s.gutter_at_top = false;
        }
        ui.add_enabled_ui(!s.mirror && !s.book_fold, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut s.gutter_at_top, false, tl!("Left"));
                ui.radio_value(&mut s.gutter_at_top, true, tl!("Top"));
            })
        });
        ui.end_row();
    });
    heading(ui, "Orientation");
    let mut landscape = s.landscape;
    ui.add_enabled_ui(!s.book_fold, |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut landscape, false, tl!("Portrait"));
            ui.radio_value(&mut landscape, true, tl!("Landscape"));
        });
    });
    if landscape != f.now.landscape {
        f.turn(landscape);
    }
    let s = &mut f.now;
    heading(ui, "Pages");
    ui.horizontal(|ui| {
        ui.label(tl!("Multiple pages:"));
        let selected = match (s.book_fold, s.mirror) {
            (true, _) => tl!("Book fold"),
            (_, true) => tl!("Mirror margins"),
            _ => tl!("Normal"),
        };
        egui::ComboBox::from_id_salt("ps_multiple").selected_text(selected).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (label, mirror, fold) in [("Normal", false, false), ("Mirror margins", true, false), ("Book fold", true, true)] {
                    if ui.pick_label(s.book_fold == fold && (fold || s.mirror == mirror), tl!(label)).clicked() {
                        (s.mirror, s.book_fold) = (mirror, fold);
                    }
                }
            }),
        );
    });
    if s.book_fold {
        ui.horizontal(|ui| {
            ui.label(tl!("Sheets in booklet:"));
            let shown = if s.sheets == 0 { tl!("All").to_string() } else { s.sheets.to_string() };
            egui::ComboBox::from_id_salt("ps_sheets").selected_text(shown).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    ui.pick_value(&mut s.sheets, 0, tl!("All"));
                    for n in 1..=doc4me_doc::MAX_BOOK_FOLD_SHEETS {
                        ui.pick_value(&mut s.sheets, n, n.to_string());
                    }
                }),
            );
        });
        book_fold_preview(ui);
        ui.label(egui::RichText::new(tl!("A booklet is printed on landscape sheets with two pages side by side, then folded.")).small().weak());
    }
}

fn paper(ui: &mut Ui, f: &mut PageForm) {
    let s = &mut f.now;
    ui.horizontal(|ui| {
        ui.label(tl!("Paper size:"));
        let named = doc4me_geom::paper_name(s.width, s.height);
        egui::ComboBox::from_id_salt("ps_paper").selected_text(named.unwrap_or(tl!("Custom size"))).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (name, w, h) in doc4me_geom::PAPER_SIZES {
                    if ui.pick_label(named == Some(*name), *name).clicked() {
                        let (w, h) = if s.landscape { (w.max(*h), w.min(*h)) } else { (w.min(*h), w.max(*h)) };
                        (s.width, s.height) = (w, h);
                    }
                }
            }),
        );
    });
    let before = (s.width, s.height);
    crate::rtl::Grid::new("ps_paper_sides").num_columns(4).show(ui, |ui| {
        ui.label(tl!("Width:"));
        length(ui, &mut s.width, 7.2, 1584.0);
        ui.label(tl!("Height:"));
        length(ui, &mut s.height, 7.2, 1584.0);
        ui.end_row();
    });
    // Sides typed wider than high turn the page, as in Word. The margins stay as they are shown.
    if (s.width, s.height) != before && !s.book_fold && s.width != s.height {
        s.landscape = s.width > s.height;
    }
}

fn layout(ui: &mut Ui, f: &mut PageForm) {
    use doc4me_doc::props::VAlign;
    let s = &mut f.now;
    crate::rtl::Grid::new("ps_layout").num_columns(2).show(ui, |ui| {
        ui.label(tl!("Section start:"));
        let shown = STARTS.iter().find(|(start, _)| *start == s.start).map_or("", |(_, label)| *label);
        egui::ComboBox::from_id_salt("ps_start").selected_text(tl!(shown)).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (start, label) in STARTS {
                    ui.pick_value(&mut s.start, start, tl!(label));
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("Vertical alignment:"));
        let options = [(VAlign::Top, "Top"), (VAlign::Center, "Center"), (VAlign::Justify, "Justified"), (VAlign::Bottom, "Bottom")];
        let shown = options.iter().find(|(v, _)| *v == s.valign).map_or("", |(_, label)| *label);
        egui::ComboBox::from_id_salt("ps_valign").selected_text(tl!(shown)).width(180.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (value, label) in options {
                    ui.pick_value(&mut s.valign, value, tl!(label));
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("Header from Top"));
        length(ui, &mut s.header, 0.0, 300.0);
        ui.end_row();
        ui.label(tl!("Footer from Bottom"));
        length(ui, &mut s.footer, 0.0, 300.0);
        ui.end_row();
    });
    ui.checkbox(&mut s.odd_even, tl!("Different Odd & Even Pages"));
    ui.checkbox(&mut s.first, tl!("Different First Page"));
    ui.horizontal(|ui| {
        ui.label(tl!("Section direction:"));
        ui.radio_value(&mut s.rtl, false, tl!("Left-to-right"));
        ui.radio_value(&mut s.rtl, true, tl!("Right-to-left"));
    });
}

fn grid(ui: &mut Ui, f: &mut PageForm) {
    let grid = &mut f.now.grid;
    crate::rtl::vertical(ui, |ui| {
        ui.radio_value(&mut grid.0, 0, tl!("No grid"));
        ui.radio_value(&mut grid.0, 1, tl!("Lines only"));
        ui.radio_value(&mut grid.0, 2, tl!("Lines and characters"));
        ui.radio_value(&mut grid.0, 3, tl!("Text snaps to characters"));
    });
    crate::rtl::Grid::new("ps_grid").num_columns(4).show(ui, |ui| {
        ui.add_enabled(grid.0 >= 2, egui::Label::new(tl!("Characters per line:")));
        ui.add_enabled(grid.0 >= 2, NumField::new(&mut grid.2).range(1..=1000).clamp_existing_to_range(false).width(60.0));
        ui.add_enabled(grid.0 >= 1, egui::Label::new(tl!("Lines per page:")));
        ui.add_enabled(grid.0 >= 1, NumField::new(&mut grid.1).range(1..=1000).clamp_existing_to_range(false).width(60.0));
        ui.end_row();
    });
}
