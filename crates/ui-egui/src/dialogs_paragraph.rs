//! The Paragraph dialog. It opens over the selected paragraphs: a setting they differ in is blank,
//! and OK changes only what was changed, in one undo step (`para.set`).

use doc4me_doc::props::{Align, LineSpacing};
use doc4me_doc::resolve::ResolvedPara;
use egui::{Ui, vec2};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::WordApp;
use crate::dialogs::{buttons, set_default, set_default_menu};
use crate::numfield::NumField;
use crate::options::MeasureExt as _;
use crate::theme::{Tokens, semibold};
use crate::widgets::SteadyPick as _;

/// How the first line starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Special {
    None,
    FirstLine,
    Hanging,
}

/// The dialog's settings, `None` where the paragraphs differ. Lengths are points; the alignment and
/// the indents are as seen on the page.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    pub rtl: Option<bool>,
    pub align: Option<Align>,
    /// 0 is body text, 1 to 9 a heading level.
    pub level: Option<u8>,
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub special: Option<Special>,
    pub by: Option<f32>,
    /// Below 0 it is automatic, as Word's box has it under 0 pt.
    pub before: Option<f32>,
    pub after: Option<f32>,
    pub line: Option<LineSpacing>,
    /// In the order of [`FLAGS`].
    pub flags: [Option<bool>; 16],
}

/// The on/off settings: `para.set`'s name and the label.
const FLAGS: [(&str, &str); 16] = [
    ("mirrorIndents", "Mirror indents"),
    ("adjustRightIndent", "Adjust right indent for document grid"),
    ("contextualSpacing", "Don't add space between paragraphs of the same style"),
    ("snapToGrid", "Snap to grid"),
    ("widowControl", "Widow/Orphan control"),
    ("keepNext", "Keep with next"),
    ("keepLines", "Keep lines together"),
    ("pageBreakBefore", "Page break before"),
    ("suppressLineNumbers", "Suppress line numbers"),
    ("suppressHyphens", "Don't hyphenate"),
    ("kinsoku", "Apply Asian line-breaking rules (kinsoku)"),
    // The model's flag is "wrap whole words"; the box offers the opposite.
    ("wordWrap", "Allow Latin text to wrap in the middle of a word"),
    ("overflowPunct", "Allow hanging punctuation"),
    ("topLinePunct", "Compress punctuation at the start of a line"),
    ("autoSpaceDE", "Add space between Asian and Latin text"),
    ("autoSpaceDN", "Add space between Asian text and numbers"),
];
const MIRROR: usize = 0;
const WORD_WRAP: usize = 11;

const ALIGNS: [(Align, &str); 6] = [
    (Align::Left, "Left"),
    (Align::Center, "Center"),
    (Align::Right, "Right"),
    (Align::Justify, "Justify"),
    (Align::Distribute, "Distributed"),
    (Align::ThaiDistribute, "Thai Distributed"),
];

/// The dialog.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParagraphForm {
    /// Page: 0 Indents and Spacing, 1 Line and Page Breaks, 2 Asian Typography.
    pub tab: u8,
    pub now: Format,
    /// As it opened: OK sends only what differs.
    #[serde(skip)]
    was: Format,
    pub message: String,
}

fn half_inch() -> f32 {
    36.0
}

/// `a` where both agree, nothing where they differ.
fn same<T: PartialEq + Copy>(a: Option<T>, b: Option<T>) -> Option<T> {
    a.filter(|_| a == b)
}

impl Format {
    fn of(p: &ResolvedPara) -> Format {
        let (left, right) = p.visual_indents();
        let space = |points: f32, auto: bool| Some(if auto { -1.0 } else { points });
        Format {
            rtl: Some(p.bidi),
            align: Some(p.align.visual(p.bidi)),
            level: Some(p.outline_level.map_or(0, |l| l.saturating_add(1).min(9))),
            left: Some(left),
            right: Some(right),
            special: Some(match p.indent_first {
                x if x > 0.0 => Special::FirstLine,
                x if x < 0.0 => Special::Hanging,
                _ => Special::None,
            }),
            by: Some(p.indent_first.abs()),
            before: space(p.space_before, p.space_before_auto),
            after: space(p.space_after, p.space_after_auto),
            line: Some(p.line_spacing),
            flags: [
                p.mirror_indents,
                p.adjust_right_indent,
                p.contextual_spacing,
                p.snap_to_grid,
                p.widow_control,
                p.keep_next,
                p.keep_lines,
                p.page_break_before,
                p.suppress_line_numbers,
                p.suppress_hyphens,
                p.kinsoku,
                p.word_wrap,
                p.overflow_punct,
                p.top_line_punct,
                p.auto_space_de,
                p.auto_space_dn,
            ]
            .map(Some),
        }
    }

    /// What two paragraphs share.
    fn shared(self, b: &Format) -> Format {
        let mut flags = self.flags;
        for (a, b) in flags.iter_mut().zip(b.flags) {
            *a = same(*a, b);
        }
        Format {
            rtl: same(self.rtl, b.rtl),
            align: same(self.align, b.align),
            level: same(self.level, b.level),
            left: same(self.left, b.left),
            right: same(self.right, b.right),
            // Indents of different kinds have no size in common either.
            by: same(self.by, b.by).filter(|_| self.special == b.special),
            special: same(self.special, b.special),
            before: same(self.before, b.before),
            after: same(self.after, b.after),
            line: same(self.line, b.line),
            flags,
        }
    }

    /// The first line's indent, negative when hanging.
    fn first(&self) -> Option<f32> {
        match self.special? {
            Special::None => Some(0.0),
            Special::FirstLine => self.by,
            Special::Hanging => self.by.map(|by| -by),
        }
    }

    fn special(&mut self, special: Special) {
        self.special = Some(special);
        if special != Special::None && self.by.is_none_or(|by| by == 0.0) {
            self.by = Some(half_inch());
        }
    }

    /// What was changed since `was`, as `para.set` takes it: the formatting, and the alignment and
    /// indents as seen on the page.
    fn change(&self, was: &Format) -> (Map<String, Value>, Map<String, Value>) {
        let (mut props, mut page) = (Map::new(), Map::new());
        let moved = |a: Option<f32>, b: Option<f32>| a.filter(|a| b.is_none_or(|b| (a - b).abs() > 0.004));
        if let Some(rtl) = self.rtl.filter(|_| self.rtl != was.rtl) {
            props.insert("bidi".into(), json!(rtl));
        }
        // A new direction keeps the text where the dialog shows it.
        let turned = self.rtl != was.rtl;
        if let Some(align) = self.align.filter(|_| turned || self.align != was.align) {
            page.insert("align".into(), json!(crate::dialogs::align_value(align)));
        }
        for (key, now, was) in [("left", self.left, was.left), ("right", self.right, was.right)] {
            if let Some(x) = if turned { now } else { moved(now, was) } {
                page.insert(key.into(), json!(x));
            }
        }
        if let Some(level) = self.level.filter(|_| self.level != was.level) {
            // 9 is body text whatever the style says, as Word stores it.
            props.insert("outlineLevel".into(), json!(level.checked_sub(1).unwrap_or(9)));
        }
        if let Some(first) = moved(self.first(), was.first()) {
            props.insert("indentFirst".into(), json!(first));
        }
        for (key, now, was) in [("spaceBefore", self.before, was.before), ("spaceAfter", self.after, was.after)] {
            match moved(now, was) {
                Some(auto) if auto < 0.0 => props.insert(format!("{key}Auto"), json!(true)),
                Some(points) => props.insert(key.into(), json!(points)),
                None => None,
            };
        }
        if let Some(line) = self.line.filter(|_| self.line != was.line) {
            props.insert("lineSpacing".into(), serde_json::to_value(line).unwrap_or_default());
        }
        for ((key, _), (now, was)) in FLAGS.iter().zip(self.flags.iter().zip(was.flags)) {
            if let Some(on) = now.filter(|_| *now != was) {
                props.insert((*key).into(), json!(on));
            }
        }
        (props, page)
    }

    /// Everything the dialog shows, for Set As Default: with the alignment and indents from the
    /// paragraph's start.
    fn whole(&self) -> Value {
        let blank = Format {
            rtl: None,
            align: None,
            level: None,
            left: None,
            right: None,
            special: None,
            by: None,
            before: None,
            after: None,
            line: None,
            flags: [None; 16],
        };
        let (mut props, _) = self.change(&blank);
        let rtl = self.rtl.unwrap_or(false);
        // A default has no level of its own: body text is what there is without one.
        if self.level == Some(0) {
            props.remove("outlineLevel");
        }
        if let Some(align) = self.align {
            props.insert("align".into(), serde_json::to_value(align.visual(rtl)).unwrap_or_default());
        }
        let (start, end) = if rtl { (self.right, self.left) } else { (self.left, self.right) };
        for (key, x) in [("indentLeft", start), ("indentRight", end)] {
            if let Some(x) = x {
                props.insert(key.into(), json!(x));
            }
        }
        Value::Object(props)
    }
}

impl ParagraphForm {
    /// Over the selected paragraphs, at a page of the dialog.
    pub fn read(app: &WordApp, tab: u8) -> Option<ParagraphForm> {
        let s = &app.session;
        let story = s.sel.focus.story;
        let of = |p: &doc4me_doc::Paragraph| Format::of(&s.doc.styles.resolve_para(&p.props));
        let paths = s.selected_paragraph_paths();
        let mut each = paths.iter().filter_map(|path| s.doc.para(story, path)).map(of);
        let first = each.next().or_else(|| s.doc.para_at(&s.sel.focus).map(of))?;
        let now = each.fold(first, |all, p| all.shared(&p));
        Some(ParagraphForm { tab, was: now.clone(), now, message: String::new() })
    }

    /// OK: one step, or none when nothing was changed. False, with the reason in the dialog, when it
    /// is refused.
    pub fn apply(&mut self, app: &mut WordApp) -> bool {
        let (props, page) = self.now.change(&self.was);
        if props.is_empty() && page.is_empty() {
            return true;
        }
        match app.run("para.set", json!({"props": props, "onPage": page})) {
            Ok(_) => true,
            Err(error) => {
                self.message = error;
                false
            }
        }
    }
}

fn heading(ui: &mut Ui, text: &'static str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(tl!(text)).font(semibold(12.5)));
}

/// A length in the interface's unit; blank while it is `None`.
fn length(ui: &mut Ui, v: &mut Option<f32>, least: f32) -> egui::Response {
    let unit = crate::options::unit();
    let k = unit.pt_per_unit();
    ui.add(
        NumField::maybe(v, k).speed(3.6 / k).range(least / k..=1584.0 / k).clamp_existing_to_range(false).measure(unit).max_decimals(2).width(76.0),
    )
}

/// Space before or after, in points: under 0 it is automatic.
fn space(ui: &mut Ui, v: &mut Option<f32>) {
    let r = ui.add(
        NumField::maybe(v, 1.0)
            .speed(6.0)
            .range(-1.0..=1584.0)
            .clamp_existing_to_range(false)
            .width(76.0)
            .custom_formatter(|n, _| {
                let points = egui::emath::format_with_decimals_in_range(n, 0..=2);
                if n < 0.0 { tl!("Auto").to_string() } else { format!("{} {}", crate::options::localized(&points), tl!("pt")) }
            })
            .custom_parser(|text| {
                let t = text.trim();
                if t.eq_ignore_ascii_case("auto") || t == tl!("Auto") {
                    return Some(-1.0);
                }
                crate::options::parse_length(t, doc4me_geom::Unit::Points)
            }),
    );
    if r.changed() && v.is_some_and(|v| v < 0.0) {
        *v = Some(-1.0);
    }
}

/// A check box for a setting, filled halfway while the paragraphs differ in it.
fn flag(ui: &mut Ui, f: &mut Format, i: usize) {
    let (Some((_, label)), Some(value)) = (FLAGS.get(i), f.flags.get_mut(i)) else { return };
    let opposite = i == WORD_WRAP;
    let mut on = value.unwrap_or(opposite) != opposite;
    if ui.add(egui::Checkbox::new(&mut on, tl!(label)).indeterminate(value.is_none())).changed() {
        *value = Some(on != opposite);
    }
}

/// Word's names for the line spacing: a multiple has three of its own.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    Single,
    OneAndHalf,
    Double,
    AtLeast,
    Exactly,
    Multiple,
}

const LINES: [(Line, &str); 6] = [
    (Line::Single, "Single"),
    (Line::OneAndHalf, "1.5 lines"),
    (Line::Double, "Double"),
    (Line::AtLeast, "At least"),
    (Line::Exactly, "Exactly"),
    (Line::Multiple, "Multiple"),
];

fn line_name(l: LineSpacing) -> Line {
    match l {
        LineSpacing::Multiple(1.0) => Line::Single,
        LineSpacing::Multiple(1.5) => Line::OneAndHalf,
        LineSpacing::Multiple(2.0) => Line::Double,
        LineSpacing::Multiple(_) => Line::Multiple,
        LineSpacing::AtLeast(_) => Line::AtLeast,
        LineSpacing::Exactly(_) => Line::Exactly,
    }
}

/// `now` with another name picked: the size stays where it means something, else Word's start for it.
fn line_as(now: Option<LineSpacing>, name: Line) -> LineSpacing {
    let points = match now {
        Some(LineSpacing::AtLeast(p) | LineSpacing::Exactly(p)) if p >= 0.7 => p,
        _ => 12.0,
    };
    match name {
        Line::Single => LineSpacing::Multiple(1.0),
        Line::OneAndHalf => LineSpacing::Multiple(1.5),
        Line::Double => LineSpacing::Multiple(2.0),
        Line::Multiple => LineSpacing::Multiple(3.0),
        Line::AtLeast => LineSpacing::AtLeast(points),
        Line::Exactly => LineSpacing::Exactly(points),
    }
}

/// Line spacing's "At:": lines for a multiple, points for the others.
fn line_at(ui: &mut Ui, line: &mut Option<LineSpacing>) {
    let (mut at, points, range) = match *line {
        Some(LineSpacing::Multiple(x)) => (Some(x), false, 0.06..=132.0),
        Some(LineSpacing::Exactly(x)) => (Some(x), true, 0.7..=1584.0),
        Some(LineSpacing::AtLeast(x)) => (Some(x), true, 0.0..=1584.0),
        None => (None, false, 0.06..=132.0),
    };
    let field =
        NumField::maybe(&mut at, 1.0).speed(if points { 1.0 } else { 0.5 }).range(range).clamp_existing_to_range(false).max_decimals(2).width(76.0);
    let field = if points { field.suffix(crate::options::suffix(doc4me_geom::Unit::Points)) } else { field };
    let field = field.custom_formatter(|n, _| crate::options::localized(&egui::emath::format_with_decimals_in_range(n, 0..=2)));
    let field = field.custom_parser(move |text| {
        let t = text.trim();
        if points { crate::options::parse_length(t, doc4me_geom::Unit::Points) } else { crate::numfield::parse_plain(t) }
    });
    if ui.add(field).changed()
        && let Some(x) = at
    {
        *line = Some(match *line {
            Some(LineSpacing::Exactly(_)) => LineSpacing::Exactly(x),
            Some(LineSpacing::AtLeast(_)) => LineSpacing::AtLeast(x),
            _ => LineSpacing::Multiple(x),
        });
    }
}

fn indents_and_spacing(ui: &mut Ui, f: &mut Format) {
    heading(ui, "General");
    crate::rtl::Grid::new("para_general").num_columns(4).show(ui, |ui| {
        ui.label(tl!("Alignment:"));
        let shown = f.align.and_then(|a| ALIGNS.iter().find(|(v, _)| *v == a)).map_or("", |(_, l)| *l);
        egui::ComboBox::from_id_salt("para_align").selected_text(tl!(shown)).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (v, l) in ALIGNS {
                    if ui.pick_label(f.align == Some(v), tl!(l)).clicked() {
                        f.align = Some(v);
                    }
                }
            }),
        );
        ui.label(tl!("Outline level:"));
        let level = |l: u8| if l == 0 { tl!("Body Text").to_string() } else { crate::i18n::fmt(tl!("Level {n}"), &[("n", &l.to_string())]) };
        egui::ComboBox::from_id_salt("para_level").selected_text(f.level.map(level).unwrap_or_default()).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for l in 0..=9 {
                    if ui.pick_label(f.level == Some(l), level(l)).clicked() {
                        f.level = Some(l);
                    }
                }
            }),
        );
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.label(tl!("Direction:"));
        for (rtl, label) in [(true, "Right-to-left"), (false, "Left-to-right")] {
            if ui.radio(f.rtl == Some(rtl), tl!(label)).clicked() {
                f.rtl = Some(rtl);
            }
        }
    });
    heading(ui, "Indentation");
    // Mirrored indents are the inside and outside ones (they swap on even pages).
    let mirror = f.flags.get(MIRROR).copied().flatten().unwrap_or(false);
    crate::rtl::Grid::new("para_indent").num_columns(4).show(ui, |ui| {
        ui.label(if mirror { tl!("Inside:") } else { tl!("Left:") });
        length(ui, &mut f.left, -1584.0);
        ui.label(tl!("Special:"));
        let kinds = [(Special::None, "(none)"), (Special::FirstLine, "First line"), (Special::Hanging, "Hanging")];
        let shown = f.special.and_then(|s| kinds.iter().find(|(k, _)| *k == s)).map_or("", |(_, l)| *l);
        egui::ComboBox::from_id_salt("para_special").selected_text(tl!(shown)).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (kind, label) in kinds {
                    if ui.pick_label(f.special == Some(kind), tl!(label)).clicked() {
                        f.special(kind);
                    }
                }
            }),
        );
        ui.end_row();
        ui.label(if mirror { tl!("Outside:") } else { tl!("Right:") });
        length(ui, &mut f.right, -1584.0);
        ui.label(tl!("By:"));
        if f.special == Some(Special::None) {
            f.by = Some(0.0);
        }
        // A size typed without a kind is a first-line indent, as in Word.
        if length(ui, &mut f.by, 0.0).changed() && f.by.is_some_and(|by| by > 0.0) && !matches!(f.special, Some(Special::Hanging)) {
            f.special = Some(Special::FirstLine);
        }
        ui.end_row();
    });
    flag(ui, f, MIRROR);
    flag(ui, f, 1);
    heading(ui, "Spacing");
    crate::rtl::Grid::new("para_spacing").num_columns(4).show(ui, |ui| {
        ui.label(tl!("Before:"));
        space(ui, &mut f.before);
        ui.label(tl!("Line spacing:"));
        let shown = f.line.map(line_name).and_then(|n| LINES.iter().find(|(l, _)| *l == n)).map_or("", |(_, l)| *l);
        egui::ComboBox::from_id_salt("para_line").selected_text(tl!(shown)).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for (name, label) in LINES {
                    let on = f.line.map(line_name) == Some(name);
                    if ui.pick_label(on, tl!(label)).clicked() && !on {
                        f.line = Some(line_as(f.line, name));
                    }
                }
            }),
        );
        ui.end_row();
        ui.label(tl!("After:"));
        space(ui, &mut f.after);
        ui.label(tl!("At:"));
        line_at(ui, &mut f.line);
        ui.end_row();
    });
    flag(ui, f, 2);
    flag(ui, f, 3);
}

/// The paragraph between two others, drawn as grey lines.
fn preview(ui: &mut Ui, f: &Format) {
    let (rect, _) = ui.allocate_exact_size(vec2(360.0, 96.0), egui::Sense::hover());
    let t = Tokens::get(ui.ctx());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 2.0, t.input);
    p.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    // A 6.5 inch column, a third of its size.
    let (x0, x1, scale) = (rect.left() + 24.0, rect.right() - 24.0, (rect.width() - 48.0) / 468.0);
    let bar = |y: f32, a: f32, b: f32, strong: bool| {
        let (a, b) = (a.clamp(rect.left() + 2.0, x1 - 6.0), b.clamp(x0 + 6.0, rect.right() - 2.0));
        if a < b {
            p.line_segment([egui::pos2(a, y), egui::pos2(b, y)], egui::Stroke::new(3.0, t.text.gamma_multiply(if strong { 0.75 } else { 0.2 })));
        }
    };
    let points = |x: Option<f32>| x.unwrap_or(0.0).clamp(-1584.0, 1584.0) * scale;
    let step = match f.line {
        Some(LineSpacing::Multiple(m)) => 7.0 * m.clamp(0.7, 4.0),
        Some(LineSpacing::AtLeast(p)) => 7.0 * (p / 14.0).clamp(1.0, 4.0),
        Some(LineSpacing::Exactly(p)) => 7.0 * (p / 14.0).clamp(0.5, 4.0),
        None => 7.0,
    };
    let mut y = rect.top() + 10.0;
    for _ in 0..2 {
        bar(y, x0, x1, false);
        y += 7.0;
    }
    y += points(f.before.map(|b| if b < 0.0 { 14.0 } else { b }));
    let rtl = f.rtl == Some(true);
    let (left, right) = (x0 + points(f.left), x1 - points(f.right));
    let first = points(f.first());
    for i in 0..4 {
        let (mut a, mut b) = (left, right);
        if i == 0 {
            if rtl {
                b -= first;
            } else {
                a += first;
            }
        }
        // The last line, and any not justified, stops short of the margin.
        let short = match (f.align, i) {
            (Some(Align::Justify), 3) => 0.5,
            (Some(Align::Justify | Align::Distribute | Align::ThaiDistribute), _) => 0.0,
            (_, 3) => 0.5,
            _ => [0.06, 0.14, 0.02][i % 3],
        } * (b - a).max(0.0);
        match f.align.unwrap_or(if rtl { Align::Right } else { Align::Left }) {
            Align::Center => (a, b) = (a + short / 2.0, b - short / 2.0),
            Align::Right => a += short,
            Align::Justify if rtl => a += short,
            _ => b -= short,
        }
        bar(y, a, b, true);
        y += step;
    }
    y += points(f.after.map(|a| if a < 0.0 { 14.0 } else { a }));
    while y < rect.bottom() {
        bar(y, x0, x1, false);
        y += 7.0;
    }
}

pub(crate) fn show(app: &mut WordApp, ui: &mut Ui, form: &mut ParagraphForm) -> bool {
    ui.horizontal(|ui| {
        crate::dialog_keys::tabs(ui, &mut form.tab, &["Indents and Spacing", "Line and Page Breaks", "Asian Typography"]);
    });
    ui.separator();
    let f = &mut form.now;
    match form.tab {
        0 => {
            indents_and_spacing(ui, f);
            ui.add_space(4.0);
            preview(ui, f);
        }
        1 => {
            heading(ui, "Pagination");
            for i in 4..8 {
                flag(ui, f, i);
            }
            heading(ui, "Formatting exceptions");
            flag(ui, f, 8);
            flag(ui, f, 9);
        }
        _ => {
            heading(ui, "Line breaking");
            for i in 10..13 {
                flag(ui, f, i);
            }
            heading(ui, "Character Spacing");
            for i in 13..16 {
                flag(ui, f, i);
            }
        }
    }
    if !form.message.is_empty() {
        ui.colored_label(Tokens::get(ui.ctx()).red, crate::i18n::refusal(form.message.as_str()));
    }
    ui.add_space(6.0);
    let (tabs, default_for) = ui.horizontal(|ui| (ui.button(tl!("Tabs…")).clicked(), set_default_menu(ui))).inner;
    let (ok, cancel) = buttons(ui, tl!("OK"));
    if let Some(scope) = default_for
        && set_default(app, "para.setDefault", form.now.whole(), scope)
    {
        return true;
    }
    if ok || tabs {
        if !form.apply(app) {
            return false;
        }
        // Tabs… keeps what was set here and moves on to the Tabs dialog.
        if tabs {
            app.dialog = crate::dialogs::Dialog::open("tabs", app);
        }
        return true;
    }
    cancel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::Dialog;
    use doc4me_doc::Pos;
    use doc4me_doc::props::ParaProps;
    use doc4me_engine::Selection;

    fn app(text: &str) -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), crate::Services::default())
    }

    fn open(a: &mut WordApp) -> ParagraphForm {
        match Dialog::open("paragraph", a) {
            Some(Dialog::Paragraph { form }) => *form,
            other => panic!("{other:?}"),
        }
    }

    /// Open the dialog, change what it shows and press OK.
    fn ok(a: &mut WordApp, edit: impl FnOnce(&mut Format)) {
        let mut form = open(a);
        edit(&mut form.now);
        assert!(form.apply(a), "{}", form.message);
    }

    fn all(a: &WordApp) -> Vec<ParaProps> {
        a.session.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.props.clone()).collect()
    }

    fn first(a: &WordApp) -> ParaProps {
        all(a).swap_remove(0)
    }

    /// Three paragraphs that differ in nearly everything, all selected.
    fn mixed() -> WordApp {
        let mut a = app("One\nTwo\nThree");
        for (i, props) in [
            json!({"align": "center", "indentLeft": 36, "indentFirst": 18, "spaceAfter": 3, "keepNext": true}),
            json!({"align": "right", "indentLeft": 18, "indentFirst": -18, "lineSpacing": {"rule": "exactly", "value": 20}}),
            json!({"outlineLevel": 2, "wordWrap": false, "bidi": true}),
        ]
        .into_iter()
        .enumerate()
        {
            a.session.sel = Selection::caret(Pos::body(i, 0));
            a.run("para.set", json!({"props": props})).unwrap();
        }
        a.run("select.all", json!({})).unwrap();
        a
    }

    #[test]
    fn what_the_paragraphs_differ_in_is_blank_and_stays() {
        let mut a = mixed();
        let (was, undo) = (all(&a), a.session.undo_depth());
        let f = open(&mut a).now;
        assert_eq!((f.rtl, f.align, f.level, f.left, f.special, f.by, f.after, f.line), (None, None, None, None, None, None, None, None));
        assert_eq!((f.flags[5], f.flags[WORD_WRAP], f.flags[4]), (None, None, Some(true)), "keep with next and word wrap differ");
        ok(&mut a, |_| {});
        assert_eq!((all(&a), a.session.undo_depth()), (was.clone(), undo), "OK without a change changes nothing");
        ok(&mut a, |f| f.before = Some(6.0));
        assert_eq!(a.session.undo_depth(), undo + 1);
        let six: Vec<_> = was.iter().map(|p| ParaProps { space_before: Some(6.0), ..p.clone() }).collect();
        assert_eq!(all(&a), six, "one setting changed: that one, everywhere");
        a.run("edit.undo", json!({})).unwrap();
        ok(&mut a, |f| f.special(Special::Hanging));
        assert_eq!(
            all(&a).iter().map(|p| p.indent_first).collect::<Vec<_>>(),
            [Some(-36.0); 3],
            "a kind picked over a blank one starts at half an inch"
        );
        a.run("edit.undo", json!({})).unwrap();
        assert_eq!(all(&a), was);
    }

    #[test]
    fn only_the_options_changed_are_set() {
        let mut a = app("Hello");
        ok(&mut a, |_| {});
        assert_eq!(first(&a), ParaProps::default());
        ok(&mut a, |f| f.flags = [Some(true); 16]);
        let p = first(&a);
        assert_eq!(
            (p.mirror_indents, p.contextual_spacing, p.suppress_line_numbers, p.suppress_hyphens),
            (Some(true), Some(true), Some(true), Some(true))
        );
        assert_eq!(open(&mut a).now.flags, [Some(true); 16], "each box shows what it set");
        for (i, (name, _)) in FLAGS.iter().enumerate() {
            ok(&mut a, |f| f.flags[i] = Some(false));
            let shown = open(&mut a).now.flags;
            assert!(shown.iter().enumerate().all(|(j, on)| *on == Some(j > i)), "{name} alone");
        }
    }

    #[test]
    fn direction_and_alignment_are_as_seen_on_the_page() {
        let mut a = app("سلام دنیا");
        a.run("para.rtl", json!({})).unwrap();
        a.run("para.set", json!({"props": {"indentLeft": 36.0}})).unwrap();
        let f = open(&mut a).now;
        assert_eq!((f.rtl, f.align, f.left, f.right), (Some(true), Some(Align::Right), Some(0.0), Some(36.0)), "the start is on the right");
        // Left to right, the text stays where the dialog shows it.
        ok(&mut a, |f| f.rtl = Some(false));
        let p = first(&a);
        assert_eq!((p.bidi, p.align, p.indent_left, p.indent_right), (Some(false), Some(Align::Right), Some(0.0), Some(36.0)));
        ok(&mut a, |f| (f.rtl, f.right) = (Some(true), Some(72.0)));
        let p = first(&a);
        assert_eq!((p.bidi, p.align, p.indent_left), (Some(true), Some(Align::Left), Some(72.0)));
    }

    #[test]
    fn ok_keeps_what_it_shows() {
        for align in ["alignCenter", "alignRight", "alignLeft", "distribute", "thaiDistribute"] {
            for dir in ["rtl", "ltr"] {
                let mut a = app("ภาษาไทย");
                a.run(&format!("para.{dir}"), json!({})).unwrap();
                a.run(&format!("para.{align}"), json!({})).unwrap();
                a.run("para.set", json!({"props": {"indentLeft": 18.0, "indentRight": 9.0, "indentFirst": -7.123}})).unwrap();
                let was = first(&a);
                ok(&mut a, |f| f.flags[5] = Some(true));
                assert_eq!(first(&a), ParaProps { keep_next: Some(true), ..was }, "{align} {dir}");
            }
        }
        let mut a = app("ภาษาไทย");
        for (align, _) in ALIGNS {
            ok(&mut a, |f| f.align = Some(align));
            assert_eq!((first(&a).align.unwrap_or_default(), open(&mut a).now.align), (align, Some(align)));
        }
    }

    #[test]
    fn line_spacing_keeps_its_rule() {
        let mut a = app("Example");
        for rule in [LineSpacing::Exactly(24.0), LineSpacing::AtLeast(24.0), LineSpacing::Multiple(1.37)] {
            ok(&mut a, |f| f.line = Some(rule));
            ok(&mut a, |f| f.flags[5] = Some(true));
            assert_eq!((first(&a).line_spacing, open(&mut a).now.line), (Some(rule), Some(rule)));
        }
        // The size stays with a rule in points, and is Word's start for it otherwise.
        assert_eq!(line_as(Some(LineSpacing::Exactly(24.0)), Line::AtLeast), LineSpacing::AtLeast(24.0));
        assert_eq!(line_as(Some(LineSpacing::Multiple(1.0)), Line::Exactly), LineSpacing::Exactly(12.0));
        assert_eq!(line_as(None, Line::Multiple), LineSpacing::Multiple(3.0));
        for (name, _) in LINES {
            assert!(line_name(line_as(None, name)) == name);
        }
    }

    #[test]
    fn first_line_and_hanging_indents() {
        let mut a = app("Some text");
        ok(&mut a, |f| {
            f.special(Special::Hanging);
            f.by = Some(54.0);
        });
        assert_eq!(first(&a).indent_first, Some(-54.0));
        let f = open(&mut a).now;
        assert_eq!((f.special, f.by), (Some(Special::Hanging), Some(54.0)));
        ok(&mut a, |f| f.special(Special::FirstLine));
        assert_eq!(first(&a).indent_first, Some(54.0), "the same size");
        ok(&mut a, |f| f.special(Special::None));
        assert_eq!(first(&a).indent_first, Some(0.0));
    }

    #[test]
    fn outline_level_goes_over_the_style() {
        let mut a = app("Some text");
        a.run("para.style", json!({"style": "Heading2"})).unwrap();
        assert_eq!(open(&mut a).now.level, Some(2));
        ok(&mut a, |f| f.level = Some(0));
        assert_eq!((first(&a).outline_level, open(&mut a).now.level), (Some(9), Some(0)), "body text, whatever the style says");
        ok(&mut a, |f| f.level = Some(9));
        assert_eq!((first(&a).outline_level, open(&mut a).now.level), (Some(8), Some(9)));
    }

    #[test]
    fn automatic_spacing_shows_and_gives_way_to_points() {
        let mut a = app("Some text");
        a.run("para.set", json!({"props": {"spaceBeforeAuto": true}})).unwrap();
        assert_eq!(open(&mut a).now.before, Some(-1.0));
        ok(&mut a, |f| f.before = Some(3.0));
        assert_eq!((first(&a).space_before, first(&a).space_before_auto, open(&mut a).now.before), (Some(3.0), Some(false), Some(3.0)));
        ok(&mut a, |f| f.after = Some(-1.0));
        assert_eq!((first(&a).space_after_auto, open(&mut a).now.after), (Some(true), Some(-1.0)));
    }

    /// Set As Default takes all the dialog shows, from the paragraph's start, but nothing it doesn't.
    #[test]
    fn the_default_is_what_the_dialog_shows() {
        let mut a = app("Some text");
        let mut form = open(&mut a);
        (form.now.rtl, form.now.align, form.now.right, form.now.before) = (Some(true), Some(Align::Right), Some(18.0), None);
        form.now.special(Special::Hanging);
        let v = form.now.whole();
        assert_eq!((&v["align"], &v["bidi"], &v["indentLeft"], &v["indentFirst"]), (&json!("left"), &json!(true), &json!(18.0), &json!(-36.0)));
        assert!(v.get("spaceBefore").is_none() && v.get("outlineLevel").is_none(), "{v}");
        let _: ParaProps = serde_json::from_value(v).unwrap();
    }
}
