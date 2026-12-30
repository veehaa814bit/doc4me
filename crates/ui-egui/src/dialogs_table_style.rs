//! Table Design › New / Modify Table Style: one part of the table at a time ("Apply formatting
//! to") with its font, size, bold, italic, underline and colour, cell shading, borders (line
//! style, width, colour and which edges) and cell alignment, over a live preview. OK runs
//! `table.newStyle` / `table.modifyStyle` with only what changed, so the rest stays inherited.

use crate::widgets::SteadyPick as _;
use doc4me_doc::props::{Align, Border, BorderStyle, Borders, TableLook, Underline, VAlign};
use doc4me_doc::styles::{StyleKind, TableStyleProps, region_of};
use doc4me_doc::table_part::{NO_LINE, TablePart};
use doc4me_doc::{CharProps, Rgb, Table, TextColor};
use doc4me_engine::cmd::table_style::{self, CELL_ALIGNS};
use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use serde::Serialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::dialogs::{Dialog, buttons, color_field, color_menu, current_table_style};
use crate::theme::Tokens;

/// One table style part as the dialog shows it, resolved through the based-on chain: colours are
/// hex, empty for none.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableRegion {
    pub font: String,
    /// Points as typed; empty when the style doesn't set one.
    pub size: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: String,
    pub fill: String,
    pub borders: Borders,
    /// One of the `cellAlign` names (`topLeft`…), empty when the part doesn't set one.
    pub align: String,
}

/// The line the border choices draw.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderPen {
    pub style: BorderStyle,
    pub width: f32,
    /// Hex, empty for automatic.
    pub color: String,
}

impl Default for BorderPen {
    fn default() -> Self {
        BorderPen { style: BorderStyle::Single, width: 0.5, color: String::new() }
    }
}

impl BorderPen {
    fn line(&self) -> Border {
        Border { style: self.style, width: self.width, color: Rgb::parse(&self.color), space: 0.0 }
    }
}

/// The dialog's state.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableStyleForm {
    /// The style being modified; `None` creates one.
    pub id: Option<String>,
    pub name: String,
    /// Style id, empty for none.
    pub based_on: String,
    /// Index into `regions` (see [`PARTS`]).
    pub region: usize,
    pub regions: Box<[TableRegion; 13]>,
    /// What the parts showed when the dialog opened (or the base style changed): only changes
    /// are sent.
    #[serde(skip)]
    pub basis: Box<[TableRegion; 13]>,
    pub pen: BorderPen,
}

/// The parts "Apply formatting to" offers, in its order.
pub const PARTS: [(TablePart, &str); 13] = [
    (TablePart::WholeTable, "Whole Table"),
    (TablePart::FirstRow, "Header Row"),
    (TablePart::LastRow, "Total Row"),
    (TablePart::FirstCol, "First Column"),
    (TablePart::LastCol, "Last Column"),
    (TablePart::Band1Horz, "Odd Banded Rows"),
    (TablePart::Band2Horz, "Even Banded Rows"),
    (TablePart::Band1Vert, "Odd Banded Columns"),
    (TablePart::Band2Vert, "Even Banded Columns"),
    (TablePart::NwCell, "Top Left Cell"),
    (TablePart::NeCell, "Top Right Cell"),
    (TablePart::SwCell, "Bottom Left Cell"),
    (TablePart::SeCell, "Bottom Right Cell"),
];

/// The border menu's choices: label and the `edges` param.
const EDGES: [(&str, &str); 10] = [
    ("All Borders", "all"),
    ("No Border", "none"),
    ("Outside Borders", "outside"),
    ("Inside Borders", "inside"),
    ("Top Border", "top"),
    ("Bottom Border", "bottom"),
    ("Left Border", "left"),
    ("Right Border", "right"),
    ("Inside Horizontal Border", "insideH"),
    ("Inside Vertical Border", "insideV"),
];

const LINE_STYLES: [(BorderStyle, &str); 8] = [
    (BorderStyle::Single, "Single"),
    (BorderStyle::Dotted, "Dotted"),
    (BorderStyle::Dashed, "Dashed"),
    (BorderStyle::DotDash, "Dot dash"),
    (BorderStyle::Double, "Double"),
    (BorderStyle::Triple, "Triple"),
    (BorderStyle::Thick, "Thick"),
    (BorderStyle::Wave, "Wave"),
];

const WIDTHS: [f32; 9] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.25, 3.0, 4.5, 6.0];

/// What each alignment button says, in the order of [`CELL_ALIGNS`].
const ALIGN_LABELS: [&str; 9] = [
    "Align Top Left",
    "Align Top Center",
    "Align Top Right",
    "Align Center Left",
    "Align Center",
    "Align Center Right",
    "Align Bottom Left",
    "Align Bottom Center",
    "Align Bottom Right",
];

/// Open the table-style editor for the New or Modify Table Style command.
pub(crate) fn open(app: &WordApp, kind: &str) -> Option<Dialog> {
    let form = match kind {
        "newTableStyle" => {
            let based_on = current_table_style(app).unwrap_or_else(|| "TableGrid".into());
            let name = (1..1000).map(|i| format!("Table Style {i}")).find(|name| app.session.doc.styles.find(name).is_none()).unwrap_or_default();
            let regions = table_regions(app, &based_on);
            TableStyleForm { id: None, name, based_on, basis: regions.clone(), regions, ..Default::default() }
        }
        "modifyTableStyle" => {
            let id = current_table_style(app)?;
            let style = app.session.doc.styles.get(&id)?;
            let (name, based_on) = (style.name.clone(), style.based_on.clone().unwrap_or_default());
            let regions = table_regions(app, &id);
            TableStyleForm { id: Some(id), name, based_on, basis: regions.clone(), regions, ..Default::default() }
        }
        _ => return None,
    };
    Some(Dialog::TableStyle(form))
}

/// The `cellAlign` name for a part's alignments, empty when it sets neither.
fn align_name(h: Option<Align>, v: Option<VAlign>) -> String {
    if h.is_none() && v.is_none() {
        return String::new();
    }
    let (h, v) = (h.unwrap_or(Align::Left), v.unwrap_or(VAlign::Top));
    let h = if matches!(h, Align::Center | Align::Right) { h } else { Align::Left };
    CELL_ALIGNS.iter().find(|(_, va, ha)| *va == v && *ha == h).map(|(n, _, _)| n.to_string()).unwrap_or_default()
}

/// A size in points as the box shows it.
fn size_text(pt: f32) -> String {
    if (pt - pt.round()).abs() < 0.01 { format!("{pt:.0}") } else { format!("{pt:.1}") }
}

/// The parts of table style `id` as resolved through its based-on chain, in the order of
/// [`PARTS`]. A part's text shows the whole table's formatting with its own over it.
pub(crate) fn table_regions(app: &WordApp, id: &str) -> Box<[TableRegion; 13]> {
    let Some(st) = app.session.doc.styles.table_style(id) else { return Default::default() };
    Box::new(PARTS.map(|(part, _)| {
        let f = st.part(part);
        let mut c = st.chr.clone();
        c.overlay(&f.chr);
        TableRegion {
            font: c.font.clone().unwrap_or_default(),
            size: c.size.map(size_text).unwrap_or_default(),
            bold: c.bold.unwrap_or(false),
            italic: c.italic.unwrap_or(false),
            underline: c.underline.is_some_and(|u| u != Underline::None),
            color: match c.color {
                Some(TextColor::Rgb(c)) => c.hex(),
                _ => String::new(),
            },
            fill: f.fill.map(Rgb::hex).unwrap_or_default(),
            borders: f.borders.unwrap_or_default(),
            align: align_name(f.align, f.v_align),
        }
    }))
}

/// The other parts go on showing the whole table's text formatting where they have none of their
/// own, so when that changes from `before` they change with it, and picking the old value for a
/// part afterwards is a change that is sent.
fn follow_whole_table(app: &WordApp, f: &mut TableStyleForm, before: &TableRegion) {
    let whole = f.regions[0].clone();
    let text = |r: &TableRegion| (r.font.clone(), r.size.clone(), r.bold, r.italic, r.underline, r.color.clone());
    if text(&whole) == text(before) {
        return;
    }
    let style = app.session.doc.styles.table_style(f.id.as_deref().unwrap_or(&f.based_on));
    for (((part, _), r), b) in PARTS.iter().zip(f.regions.iter_mut()).zip(f.basis.iter_mut()).skip(1) {
        let own = style.as_ref().map(|st| st.part(*part).chr).unwrap_or_default();
        macro_rules! follow {
            ($field:ident, $own:expr) => {
                if !$own && r.$field == b.$field {
                    r.$field = whole.$field.clone();
                    b.$field = whole.$field.clone();
                }
            };
        }
        follow!(font, own.font.is_some());
        follow!(size, own.size.is_some());
        follow!(bold, own.bold.is_some());
        follow!(italic, own.italic.is_some());
        follow!(underline, own.underline.is_some());
        follow!(color, own.color.is_some());
    }
}

/// The params `table.newStyle` / `table.modifyStyle` take for the dialog's state: only what
/// changed from `basis`, part by part, so the rest stays inherited.
fn params(f: &TableStyleForm) -> Value {
    let mut v = json!({"name": f.name.trim()});
    if !f.based_on.is_empty() {
        v["basedOn"] = json!(f.based_on);
    }
    for (((part, _), r), b) in PARTS.iter().zip(f.regions.iter()).zip(f.basis.iter()) {
        let ch = region_changes(r, b);
        if ch.as_object().is_some_and(|o| !o.is_empty()) {
            v[part.ooxml()] = ch;
        }
    }
    if let Some(id) = &f.id {
        v["style"] = json!(id);
    }
    v
}

/// The params for what changed in one part.
fn region_changes(r: &TableRegion, basis: &TableRegion) -> Value {
    // An emptied field makes the part's font, colour… inherited again.
    let text = |c: &str| if c.trim().is_empty() { Value::Null } else { json!(c.trim()) };
    let mut v = json!({});
    if r.font.trim() != basis.font.trim() {
        v["font"] = text(&r.font);
    }
    if r.size.trim() != basis.size.trim()
        && let Ok(pt) = r.size.trim().parse::<f32>()
        && pt.is_finite()
        && pt > 0.0
    {
        v["size"] = json!(pt);
    }
    for (k, a, b) in [("bold", r.bold, basis.bold), ("italic", r.italic, basis.italic), ("underline", r.underline, basis.underline)] {
        if a != b {
            v[k] = json!(a);
        }
    }
    for (k, a, b) in [("color", &r.color, &basis.color), ("fill", &r.fill, &basis.fill), ("cellAlign", &r.align, &basis.align)] {
        if a != b {
            v[k] = text(a);
        }
    }
    let edges =
        |b: &Borders| [("top", b.top), ("bottom", b.bottom), ("left", b.left), ("right", b.right), ("insideH", b.between), ("insideV", b.inside_v)];
    // An explicit "no line" edge differs from an unset one: it hides the lines a lower part (or
    // the based-on style) draws. The menu never unsets an edge.
    let changed: Vec<Value> = edges(&r.borders)
        .into_iter()
        .zip(edges(&basis.borders))
        .filter(|((_, a), (_, b))| a != b)
        .filter_map(|((e, a), _)| match a {
            Some(l) if l.is_visible() => Some(json!({"edges": e, "style": l.style.ooxml(), "width": l.width, "color": l.color.map(Rgb::hex)})),
            Some(_) => Some(json!({"edges": e, "style": "none"})),
            None => None,
        })
        .collect();
    if !changed.is_empty() {
        v["borders"] = Value::Array(changed);
    }
    v
}

/// Apply the border menu's `edges` choice to `b` with `pen`: All, None, Outside and Inside set
/// their edges; a single edge toggles.
fn pick_edges(b: &mut Borders, edges: &str, pen: &BorderPen) {
    let line = Some(pen.line());
    let toggle = |e: &mut Option<Border>| *e = if e.is_some_and(|x| x.is_visible()) { Some(NO_LINE) } else { line };
    match edges {
        "all" => *b = Borders::all(pen.line()),
        "none" => *b = Borders::all(NO_LINE),
        "outside" => (b.top, b.bottom, b.left, b.right) = (line, line, line, line),
        "inside" => (b.between, b.inside_v) = (line, line),
        "top" => toggle(&mut b.top),
        "bottom" => toggle(&mut b.bottom),
        "left" => toggle(&mut b.left),
        "right" => toggle(&mut b.right),
        "insideH" => toggle(&mut b.between),
        "insideV" => toggle(&mut b.inside_v),
        _ => {}
    }
}

/// Whether `edges` are all drawn in `b` (the menu shows those choices checked).
fn edges_on(b: &Borders, edges: &str) -> bool {
    let on = |e: Option<Border>| e.is_some_and(|x| x.is_visible());
    let all = [b.top, b.bottom, b.left, b.right, b.between, b.inside_v];
    match edges {
        "all" => all.into_iter().all(on),
        // Only explicit "no line" edges: unset ones still show what the part inherits.
        "none" => all.into_iter().all(|e| e.is_some_and(|x| !x.is_visible())),
        "outside" => [b.top, b.bottom, b.left, b.right].into_iter().all(on),
        "inside" => on(b.between) && on(b.inside_v),
        "top" => on(b.top),
        "bottom" => on(b.bottom),
        "left" => on(b.left),
        "right" => on(b.right),
        "insideH" => on(b.between),
        "insideV" => on(b.inside_v),
        _ => false,
    }
}

/// The dialog's fields; whether it is done.
pub(crate) fn body(app: &mut WordApp, ui: &mut Ui, f: &mut TableStyleForm) -> bool {
    let styles: Vec<(String, String)> = app
        .session
        .doc
        .styles
        .styles
        .iter()
        .filter(|s| s.kind == StyleKind::Table && Some(&s.id) != f.id.as_ref())
        .map(|s| (s.id.clone(), s.name.clone()))
        .collect();
    let base_name = styles.iter().find(|(i, _)| *i == f.based_on).map_or_else(|| f.based_on.clone(), |(_, n)| n.clone());
    let mut rebased = false;
    crate::rtl::Grid::new("tstyle").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Name:"));
        ui.add(crate::widgets::text_line(&mut f.name));
        ui.end_row();
        ui.label(tl!("Style based on:"));
        egui::ComboBox::from_id_salt("tstyle_base").width(200.0).selected_text(base_name).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (sid, sname) in &styles {
                    if ui.pick_label(*sid == f.based_on, sname).clicked() && *sid != f.based_on {
                        f.based_on = sid.clone();
                        rebased = true;
                    }
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("Apply formatting to:"));
        let shown = PARTS.get(f.region).map_or("Whole Table", |(_, n)| n);
        egui::ComboBox::from_id_salt("tstyle_region").width(200.0).selected_text(tl!(shown)).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (i, (_, n)) in PARTS.iter().enumerate() {
                    ui.pick_value(&mut f.region, i, tl!(n));
                }
            }),
        );
        ui.end_row();
    });
    if rebased && f.id.is_none() {
        f.regions = table_regions(app, &f.based_on);
        f.basis = f.regions.clone();
    }
    ui.separator();
    let whole = f.regions[0].clone();
    let (region, pen) = (f.region, &mut f.pen);
    if let Some(r) = f.regions.get_mut(region) {
        ui.push_id(("tstyle_part", region), |ui| part_fields(app, ui, r, pen));
    }
    follow_whole_table(app, f, &whole);
    let v = params(f);
    let look = look_for(caret_look(app), PARTS.get(f.region).map_or(TablePart::WholeTable, |(p, _)| *p));
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!("Preview")).small().weak());
    preview(ui, table_style::preview(&app.session, &v).as_ref(), look);
    let (ok, cancel) = buttons(ui, tl!("OK"));
    if ok {
        let cmd = if f.id.is_some() { "table.modifyStyle" } else { "table.newStyle" };
        if let Err(e) = app.run(cmd, v) {
            app.status(e);
            return false;
        }
    }
    ok || cancel
}

/// The formatting of one part.
fn part_fields(app: &mut WordApp, ui: &mut Ui, r: &mut TableRegion, pen: &mut BorderPen) {
    let theme = app.session.doc.settings.theme_colors.clone();
    let fams = app.previews.families();
    let prev = app.previews.font_preview_fn();
    let sizes: Vec<String> = doc4me_engine::cmd::format::SIZES.iter().map(|s| s.to_string()).collect();
    crate::rtl::Grid::new("tstyle_fields").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Font:"));
        let shown = app.previews.font_shown(&r.font);
        if let Some(pick) = crate::widgets::font_combo(ui, "tstyle_font", 190.0, &shown, &fams, Some(&*prev)) {
            if pick == crate::widgets::ADD_FONT {
                let _ = app.run("font.add", json!({}));
            } else if pick == crate::widgets::LOAD_SYSTEM_FONTS {
                let _ = app.run("font.loadSystem", json!({}));
            } else {
                r.font = app.previews.font_stored(&pick);
            }
        }
        ui.end_row();
        ui.label(tl!("Size:"));
        ui.horizontal(|ui| {
            if let Some(s) = crate::widgets::combo(ui, "tstyle_size", 56.0, &r.size, &sizes, None) {
                r.size = s;
            }
            ui.checkbox(&mut r.bold, tl!("Bold"));
            ui.checkbox(&mut r.italic, tl!("Italic"));
            ui.checkbox(&mut r.underline, tl!("Underline"));
        });
        ui.end_row();
        ui.label(tl!("Font color:"));
        ui.push_id("font", |ui| color_menu(ui, tl!("Font color:"), &theme, &mut r.color));
        ui.end_row();
        ui.label(tl!("Fill color:"));
        ui.push_id("fill", |ui| color_menu(ui, tl!("Fill color:"), &theme, &mut r.fill));
        ui.end_row();
        ui.label(tl!("Borders"));
        ui.horizontal(|ui| {
            let line = LINE_STYLES.iter().find(|(s, _)| *s == pen.style).map_or("Single", |(_, n)| n);
            egui::ComboBox::from_id_salt("tstyle_line").width(90.0).selected_text(tl!(line)).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for (s, n) in LINE_STYLES {
                        ui.pick_value(&mut pen.style, s, tl!(n));
                    }
                }),
            );
            egui::ComboBox::from_id_salt("tstyle_width").width(64.0).selected_text(width_text(pen.width)).show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    for w in WIDTHS {
                        ui.pick_value(&mut pen.width, w, width_text(w));
                    }
                }),
            );
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            ui.push_id("pen", |ui| color_field(ui, tl!("Color:"), &theme, &mut pen.color, "Automatic", ""));
            // Stays open: several edges are often set in one go.
            egui::containers::menu::MenuButton::new(tl!("Apply to edges"))
                .config(egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
                .ui(ui, |ui| {
                    for (label, edges) in EDGES {
                        if edge_item(ui, tl!(label), edges, edges_on(&r.borders, edges)).clicked() {
                            pick_edges(&mut r.borders, edges, pen);
                        }
                    }
                });
        });
        ui.end_row();
        ui.label(tl!("Alignment:"));
        alignment(ui, &mut r.align);
        ui.end_row();
    });
}

fn width_text(w: f32) -> String {
    crate::i18n::fmt(tl!("{n} pt"), &[("n", &w.to_string())])
}

/// One choice of the border menu: a square showing the edges it draws, then its name.
fn edge_item(ui: &mut Ui, label: &str, edges: &str, on: bool) -> egui::Response {
    let resp =
        ui.add(egui::Button::selectable(on, if crate::rtl::on() { format!("{label}      ") } else { format!("      {label}") }).stroke(Stroke::NONE));
    let t = Tokens::get(ui.ctx());
    let r = crate::rtl::flip(resp.rect, Rect::from_center_size(pos2(resp.rect.left() + 14.0, resp.rect.center().y), vec2(12.0, 12.0)));
    let c = r.center();
    for (e, seg) in [
        ("top", [r.left_top(), r.right_top()]),
        ("bottom", [r.left_bottom(), r.right_bottom()]),
        ("left", [r.left_top(), r.left_bottom()]),
        ("right", [r.right_top(), r.right_bottom()]),
        ("insideH", [pos2(r.left(), c.y), pos2(r.right(), c.y)]),
        ("insideV", [pos2(c.x, r.top()), pos2(c.x, r.bottom())]),
    ] {
        let drawn = match edges {
            "all" => true,
            "outside" => !e.starts_with("inside"),
            "inside" => e.starts_with("inside"),
            x => x == e,
        };
        if drawn {
            ui.painter().line_segment(seg, Stroke::new(1.5, t.icon));
        } else {
            ui.painter().extend(Shape::dotted_line(&seg, t.text_dim, 3.0, 0.5));
        }
    }
    resp
}

/// The nine cell alignments; clicking the one that is set makes it the lower parts' again.
fn alignment(ui: &mut Ui, align: &mut String) {
    let t = Tokens::get(ui.ctx());
    crate::rtl::Grid::new("tstyle_align").num_columns(3).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        for (i, ((name, v, h), label)) in CELL_ALIGNS.iter().zip(ALIGN_LABELS).enumerate() {
            let on = align == name;
            let (r, resp) = ui.allocate_exact_size(vec2(26.0, 18.0), Sense::click());
            let fill = if on {
                t.checked
            } else if resp.hovered() {
                t.hover
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect(r, 2.0, fill, Stroke::new(1.0, if on || resp.has_focus() { t.accent } else { t.border }), egui::StrokeKind::Inside);
            let y = match v {
                VAlign::Center | VAlign::Justify => r.center().y - 2.5,
                VAlign::Bottom => r.bottom() - 9.0,
                VAlign::Top => r.top() + 4.0,
            };
            for (k, w) in [14.0, 9.0].into_iter().enumerate() {
                let x = match h {
                    Align::Center => r.center().x - w / 2.0,
                    Align::Right => r.right() - 5.0 - w,
                    _ => r.left() + 5.0,
                };
                let y = y + k as f32 * 5.0;
                ui.painter().line_segment([pos2(x, y), pos2(x + w, y)], Stroke::new(1.3, t.icon));
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(label)));
            if resp.on_hover_text(tl!(label)).clicked() {
                *align = if on { String::new() } else { name.to_string() };
            }
            if i % 3 == 2 {
                ui.end_row();
            }
        }
    });
}

/// The table style options of the table at the caret.
fn caret_look(app: &WordApp) -> TableLook {
    let s = &app.session;
    s.sel.focus.path.cell().and_then(|(tp, _, _)| s.doc.table(s.sel.focus.story, &tp)).map(|t| t.props.look).unwrap_or_default()
}

/// The table style options that show `part` in the preview.
fn look_for(mut look: TableLook, part: TablePart) -> TableLook {
    look.header_row |= matches!(part, TablePart::FirstRow | TablePart::NwCell | TablePart::NeCell);
    look.total_row |= matches!(part, TablePart::LastRow | TablePart::SwCell | TablePart::SeCell);
    look.first_column |= matches!(part, TablePart::FirstCol | TablePart::NwCell | TablePart::SwCell);
    look.last_column |= matches!(part, TablePart::LastCol | TablePart::NeCell | TablePart::SeCell);
    look.banded_rows |= matches!(part, TablePart::Band1Horz | TablePart::Band2Horz);
    look.banded_columns |= matches!(part, TablePart::Band1Vert | TablePart::Band2Vert);
    look
}

/// A small sample table drawn with `style` (5 columns, a header, three body rows and a total
/// row), showing the parts `look` turns on: the dialog's live preview.
fn preview(ui: &mut Ui, style: Option<&TableStyleProps>, look: TableLook) {
    const COLS: usize = 5;
    const ROWS: usize = 5;
    const TEXT: [[&str; COLS]; ROWS] = [
        ["", "Mon", "Tue", "Wed", "Sum"],
        ["North", "4", "7", "2", "13"],
        ["South", "6", "1", "5", "12"],
        ["West", "3", "8", "4", "15"],
        ["Total", "13", "16", "11", "40"],
    ];
    let (rect, _) = ui.allocate_exact_size(vec2(320.0, 130.0), Sense::hover());
    let painter = ui.painter_at(rect);
    // The page is white whatever the interface theme.
    painter.rect_filled(rect, 2.0, Color32::WHITE);
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, Tokens::get(ui.ctx()).border), egui::StrokeKind::Inside);
    let Some(st) = style else { return };
    let mut sample = Table::new(ROWS, COLS, 100.0);
    sample.props.look = look;
    let whole = st.part(TablePart::WholeTable);
    let tb = whole.borders.unwrap_or_default();
    let table = rect.shrink2(vec2(14.0, 10.0));
    let (cw, rh) = (table.width() / COLS as f32, table.height() / ROWS as f32);
    let rgb = crate::theme::c32;
    for (ri, row) in TEXT.iter().enumerate() {
        for (ci, txt) in row.iter().enumerate() {
            // Sample words in the interface language; numbers as they are.
            let txt = if txt.chars().any(char::is_alphabetic) { tl!(*txt) } else { *txt };
            let cell = Rect::from_min_size(table.min + vec2(ci as f32 * cw, ri as f32 * rh), vec2(cw, rh));
            let (mut fill, mut chr) = (whole.fill, CharProps::default());
            chr.overlay(&whole.chr);
            let (mut h, mut v) = (st.para.align, whole.v_align);
            let (first, last) = (ci == 0, ci + 1 == COLS);
            let mut b = Borders {
                top: if ri == 0 { tb.top } else { tb.between },
                bottom: if ri + 1 == ROWS { tb.bottom } else { tb.between },
                left: if first { tb.left } else { tb.inside_v },
                right: if last { tb.right } else { tb.inside_v },
                between: None,
                inside_v: None,
            };
            // Parts from lowest to highest precedence, as layout applies them.
            for part in region_of(&sample, Some(st), ri, ci, 1, COLS).parts().filter_map(TablePart::from_ooxml) {
                let f = st.part(part);
                fill = f.fill.or(fill);
                chr.overlay(&f.chr);
                h = f.align.or(h);
                v = f.v_align.or(v);
                let Some(mut rb) = f.borders else { continue };
                if part.is_row() {
                    rb.left = if first { rb.left } else { rb.inside_v };
                    rb.right = if last { rb.right } else { rb.inside_v };
                } else if part.is_column() {
                    rb.top = if ri == 0 { rb.top } else { rb.between };
                    rb.bottom = if ri + 1 == ROWS { rb.bottom } else { rb.between };
                }
                b.overlay(&Borders { between: None, inside_v: None, ..rb });
            }
            if let Some(f) = fill {
                painter.rect_filled(cell, 0.0, rgb(f));
            }
            let edge = |from: egui::Pos2, to: egui::Pos2, e: Option<Border>| {
                let Some(e) = e.filter(Border::is_visible) else { return };
                let stroke = Stroke::new(e.width.clamp(0.5, 3.0) * 1.3, e.color.map_or(Color32::BLACK, rgb));
                if matches!(e.style, BorderStyle::Dotted | BorderStyle::Dashed | BorderStyle::DotDash) {
                    painter.extend(Shape::dashed_line(&[from, to], stroke, 3.0, 2.0));
                } else {
                    painter.line_segment([from, to], stroke);
                }
            };
            edge(cell.left_top(), cell.right_top(), b.top);
            edge(cell.left_bottom(), cell.right_bottom(), b.bottom);
            edge(cell.left_top(), cell.left_bottom(), b.left);
            edge(cell.right_top(), cell.right_bottom(), b.right);
            let color = match chr.color {
                Some(TextColor::Rgb(c)) => rgb(c),
                _ => Color32::BLACK,
            };
            let (ax, x) = match h {
                Some(Align::Center) => (egui::Align::Center, cell.center().x),
                Some(Align::Right) => (egui::Align::Max, cell.right() - 4.0),
                _ => (egui::Align::Min, cell.left() + 4.0),
            };
            let (ay, y) = match v {
                Some(VAlign::Center) => (egui::Align::Center, cell.center().y),
                Some(VAlign::Bottom) => (egui::Align::Max, cell.bottom() - 2.0),
                _ => (egui::Align::Min, cell.top() + 2.0),
            };
            let on = |x: Option<bool>| x.unwrap_or(false);
            let mut job = egui::text::LayoutJob::simple_singleline(txt.to_string(), egui::FontId::proportional(11.0), color);
            for s in &mut job.sections {
                s.format.italics = on(chr.italic);
                if chr.underline.is_some_and(|u| u != Underline::None) {
                    s.format.underline = Stroke::new(0.8, color);
                }
            }
            let galley = painter.layout_job(job);
            let r = egui::Align2([ax, ay]).anchor_size(pos2(x, y), galley.size());
            if on(chr.bold) {
                // A second pass a hair to the right reads as bold at this size.
                painter.galley(r.min + vec2(0.6, 0.0), galley.clone(), color);
            }
            painter.galley(r.min, galley, color);
        }
    }
}

impl TableStyleForm {
    pub(crate) fn name(&self) -> &'static str {
        if self.id.is_some() { "modifyTableStyle" } else { "newTableStyle" }
    }
    pub(crate) fn title(&self) -> &'static str {
        if self.id.is_some() { "Modify Table Style" } else { "New Table Style" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::Document;
    use doc4me_engine::Session;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn app(rows: usize, cols: usize) -> WordApp {
        let mut app = WordApp::new(Session::new(Document::new()), crate::Services::default());
        app.run("insert.table", json!({"rows": rows, "cols": cols})).unwrap();
        app
    }

    /// The dialog open over the app, the ribbon showing a tab without character controls.
    fn open_modify(mut app: WordApp) -> Harness<'static, WordApp> {
        app.run("ui.dialog", json!({"name": "modifyTableStyle"})).unwrap();
        app.ui.tab = "Insert".into();
        let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        h
    }

    fn form<'a>(h: &'a mut Harness<'_, WordApp>) -> &'a mut TableStyleForm {
        match h.state_mut().dialog.as_mut() {
            Some(Dialog::TableStyle(f)) => f,
            other => panic!("{:?}", other.map(|d| d.name())),
        }
    }

    fn index(part: TablePart) -> usize {
        PARTS.iter().position(|(p, _)| *p == part).unwrap()
    }

    fn click(h: &mut Harness<'_, WordApp>, role: Role, label: &str) {
        h.query_all_by_role_and_label(role, label).last().unwrap_or_else(|| panic!("no {role:?} {label}")).click();
        h.run_steps(4);
    }

    fn pick_part(h: &mut Harness<'_, WordApp>, from: &str, to: &str) {
        h.query_all_by_role(Role::ComboBox).find(|n| n.value().as_deref() == Some(from)).unwrap_or_else(|| panic!("no picker at {from}")).click();
        h.run_steps(4);
        h.query_all_by_label(to).last().unwrap().click();
        h.run_steps(4);
    }

    #[test]
    fn alignment_buttons_have_names_and_toggle() {
        let mut a = app(4, 3);
        a.run("table.newStyle", json!({"name": "AlignTest"})).unwrap();
        let mut h = open_modify(a);
        assert_eq!(form(&mut h).regions[0].align, "");
        click(&mut h, Role::Button, "Align Bottom Right");
        assert_eq!(form(&mut h).regions[0].align, "bottomRight");
        click(&mut h, Role::Button, "Align Bottom Right");
        assert_eq!(form(&mut h).regions[0].align, "");
    }

    #[test]
    fn an_empty_base_is_left_out_of_the_params() {
        let mut f = TableStyleForm { id: Some("TableGrid".into()), name: "Table Grid".into(), ..Default::default() };
        assert!(params(&f).get("basedOn").is_none());
        f.based_on = "TableGrid".into();
        assert_eq!(params(&f)["basedOn"], "TableGrid");
    }

    /// Picking what the whole table had for one part, after the whole table changed, is a change.
    #[test]
    fn a_part_follows_the_whole_table_until_it_is_given_its_own() {
        let mut a = app(2, 2);
        a.run("table.newStyle", json!({"name": "Follow", "wholeTable": {"font": "Liberation Serif", "size": 11}, "lastRow": {"size": 11}})).unwrap();
        let mut h = open_modify(a);
        let head = index(TablePart::FirstRow);
        let total = index(TablePart::LastRow);
        assert_eq!(form(&mut h).regions[head].font, "Liberation Serif");
        let before = form(&mut h).regions[0].clone();
        let mut f = form(&mut h).clone();
        (f.regions[0].font, f.regions[0].size) = ("Liberation Mono".into(), "9".into());
        follow_whole_table(h.state(), &mut f, &before);
        assert_eq!((f.regions[head].font.as_str(), f.regions[head].size.as_str()), ("Liberation Mono", "9"));
        assert_eq!(f.regions[total].size, "11", "a part with a size of its own keeps it");
        assert!(params(&f).get("firstRow").is_none(), "following isn't a change of the part");
        (f.regions[head].font, f.regions[head].size) = ("Liberation Serif".into(), "11".into());
        *form(&mut h) = f;
        h.run_steps(2);
        click(&mut h, Role::Button, "OK");
        assert!(h.state().dialog.is_none());
        let st = h.state().session.doc.styles.find("Follow").cloned().unwrap();
        let chr = st.table_part(TablePart::WholeTable).chr;
        assert_eq!((chr.font.as_deref(), chr.size), (Some("Liberation Mono"), Some(9.0)));
        let chr = st.table_part(TablePart::FirstRow).chr;
        assert_eq!((chr.font.as_deref(), chr.font_cs.as_deref(), chr.size), (Some("Liberation Serif"), Some("Liberation Serif"), Some(11.0)));
    }

    /// Modifying the default Table Grid style without a change sends no part and closes.
    #[test]
    fn table_grid_opens_and_closes_unchanged() {
        let mut h = open_modify(app(2, 2));
        let p = params(form(&mut h));
        assert!(PARTS.iter().all(|(part, _)| p.get(part.ooxml()).is_none()), "{p}");
        let before = h.state().session.doc.styles.get("TableGrid").cloned();
        click(&mut h, Role::Button, "OK");
        assert!(h.state().dialog.is_none(), "OK closes the dialog");
        assert_eq!(h.state().session.doc.styles.get("TableGrid").cloned(), before);
    }

    #[test]
    fn the_part_picker_edits_the_part_it_shows() {
        let mut a = app(4, 3);
        a.run("table.newStyle", json!({"name": "Parts"})).unwrap();
        let mut h = open_modify(a);
        pick_part(&mut h, "Whole Table", "Even Banded Rows");
        assert_eq!(form(&mut h).region, index(TablePart::Band2Horz));
        for label in ["Bold", "Italic", "Underline"] {
            click(&mut h, Role::CheckBox, label);
        }
        click(&mut h, Role::Button, "OK");
        assert!(h.state().dialog.is_none(), "OK closes the dialog");
        let st = h.state().session.doc.styles.find("Parts").cloned().unwrap();
        let chr = st.table_part(TablePart::Band2Horz).chr;
        assert_eq!((chr.bold, chr.italic), (Some(true), Some(true)));
        assert!(chr.underline.is_some_and(|u| u != Underline::None));
        for other in [TablePart::WholeTable, TablePart::Band1Horz, TablePart::FirstRow, TablePart::Band2Vert] {
            let chr = st.table_part(other).chr;
            assert!(chr.bold != Some(true) && chr.italic != Some(true) && chr.underline.is_none(), "{}", other.ooxml());
        }
    }

    /// The border menu sets and toggles edges with the pen, and only changed edges are sent.
    #[test]
    fn border_menu_sends_only_changed_edges() {
        let pen = BorderPen { style: BorderStyle::Double, width: 1.5, color: "FF0000".into() };
        let basis = TableRegion::default();
        let mut r = basis.clone();
        pick_edges(&mut r.borders, "outside", &pen);
        pick_edges(&mut r.borders, "left", &pen);
        assert!(edges_on(&r.borders, "top") && !edges_on(&r.borders, "left") && !edges_on(&r.borders, "inside"));
        r.align = "bottomRight".into();
        let v = region_changes(&r, &basis);
        let edges: Vec<&str> = v["borders"].as_array().unwrap().iter().map(|e| e["edges"].as_str().unwrap()).collect();
        // Left was turned off again: an explicit "no line" now, not the inherited one.
        assert_eq!(edges, ["top", "bottom", "left", "right"]);
        assert_eq!(v["borders"][0]["style"], "double");
        assert_eq!(v["borders"][2]["style"], "none");
        assert_eq!(v["cellAlign"], "bottomRight");
        assert_eq!(align_name(Some(Align::Center), Some(VAlign::Bottom)), "bottomCenter");
        assert_eq!(align_name(None, None), "");
    }

    /// "No Border" on a part that inherits its lines (the header row of a style based on Table
    /// Grid) sends explicit "no line" edges, and the header row draws none.
    #[test]
    fn no_border_hides_inherited_lines() {
        use doc4me_layout::Placed;
        let mut a = app(2, 3);
        a.run("table.look", json!({"headerRow": true})).unwrap();
        a.run("table.newStyle", json!({"name": "Parts", "basedOn": "Table Grid"})).unwrap();
        // The table's horizontal rules, by y.
        let rules = |app: &mut WordApp| -> Vec<f32> {
            app.session.layout().pages[0]
                .items
                .iter()
                .filter_map(|i| match i {
                    Placed::Rule { y0, y1, border, .. } if border.is_visible() && (y0 - y1).abs() < 0.01 => Some(*y0),
                    _ => None,
                })
                .collect()
        };
        let before = rules(&mut a);
        let top = before.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(top.is_finite(), "Table Grid draws the table's top edge");
        let id = a.session.doc.styles.find("Parts").unwrap().id.clone();
        assert!(!edges_on(&table_regions(&a, &id)[index(TablePart::FirstRow)].borders, "none"), "inherited lines aren't \"No Border\"");
        let mut h = open_modify(a);
        pick_part(&mut h, "Whole Table", "Header Row");
        click(&mut h, Role::Button, "Apply to edges");
        h.query_all_by_label_contains("No Border").last().unwrap().click();
        h.run_steps(4);
        assert!(edges_on(&form(&mut h).regions[index(TablePart::FirstRow)].borders, "none"));
        // The menu stays open for more edges, over the buttons; it closes as it opened.
        click(&mut h, Role::Button, "Apply to edges");
        click(&mut h, Role::Button, "OK");
        assert!(h.state().dialog.is_none(), "OK closes the dialog");
        let b = h.state().session.doc.styles.find("Parts").unwrap().table_part(TablePart::FirstRow).borders.unwrap();
        for e in [b.top, b.bottom, b.left, b.right, b.between, b.inside_v] {
            assert_eq!(e.map(|x| x.style), Some(BorderStyle::None));
        }
        let after = rules(h.state_mut());
        assert!(after.iter().all(|y| (y - top).abs() > 0.01), "the header row's top edge is gone: {after:?}");
        assert!(after.len() < before.len());
    }
}

#[cfg(test)]
#[path = "window_tests/table_style.rs"]
mod window_table_style;
