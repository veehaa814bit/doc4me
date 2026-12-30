//! Insert › Bookmark (add, delete, go to), View › Macros (run, delete, record), and the table
//! Formula and Sort dialogs. Each button runs a command (`insert.bookmark`,
//! `insert.deleteBookmark`, `edit.goto`, `tools.macros`, `tools.recordMacro`, `table.formula`,
//! `table.sort`), so scripts and agents get the same result without the dialog. Shown through
//! [`crate::dialogs::Dialog::Tools`].

use doc4me_doc::InlineObject;
use doc4me_doc::locale_number::parse_number;
use doc4me_engine::cmd::insert::bookmark_name_ok;
use egui::Ui;
use serde::Serialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::widgets::{SteadyPick as _, primary_button, text_line};

/// The functions Paste function offers; `table.formula` works out more.
const FUNCTIONS: [&str; 16] =
    ["ABS", "AND", "AVERAGE", "COUNT", "DEFINED", "FALSE", "IF", "INT", "MAX", "MIN", "MOD", "NOT", "OR", "PRODUCT", "ROUND", "SUM"];

/// Number formats (numeric pictures) for a formula's result.
const NUMBER_FORMATS: [&str; 6] = ["#,##0", "#,##0.00", "0", "0%", "0.00", "0.00%"];

/// Longest list drawn, so a hostile document can't stall the dialog.
const MAX_LISTED: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "form", rename_all = "camelCase")]
pub enum ToolDialog {
    Bookmark { name: String, by_location: bool, hidden: bool },
    Macros { name: String },
    Formula { formula: String, format: String },
    Sort { column: usize, descending: bool, header: bool, headers: Vec<String> },
}

impl ToolDialog {
    pub fn name(&self) -> &'static str {
        match self {
            ToolDialog::Bookmark { .. } => "bookmark",
            ToolDialog::Macros { .. } => "macros",
            ToolDialog::Formula { .. } => "tableFormula",
            ToolDialog::Sort { .. } => "tableSort",
        }
    }

    /// The window title (English; the caller translates it).
    pub fn title(&self) -> &'static str {
        match self {
            ToolDialog::Bookmark { .. } => "Bookmark",
            ToolDialog::Macros { .. } => "Macros",
            ToolDialog::Formula { .. } => "Formula",
            ToolDialog::Sort { .. } => "Sort",
        }
    }
}

/// The dialog `name` opens; `None` for other names, and for the table dialogs outside a table.
pub fn open(name: &str, app: &WordApp) -> Option<ToolDialog> {
    Some(match name {
        "bookmark" => ToolDialog::Bookmark { name: bookmark_at_caret(app), by_location: false, hidden: false },
        "macros" => ToolDialog::Macros { name: String::new() },
        "tableFormula" => ToolDialog::Formula { formula: suggested_formula(app)?, format: String::new() },
        "tableSort" => {
            let (path, _, _) = app.session.sel.focus.path.cell()?;
            let first = app.session.doc.table(app.session.sel.focus.story, &path)?.rows.first()?;
            // One name per grid column: a merged cell names each column it covers.
            let mut headers = vec![String::new(); first.props.grid_before as usize % 64];
            for cell in &first.cells {
                let text = cell_text(cell);
                headers.extend(std::iter::repeat_n(text, cell.span().min(64)));
            }
            ToolDialog::Sort { column: 0, descending: false, header: first.props.header, headers }
        }
        _ => return None,
    })
}

fn cell_text(cell: &doc4me_doc::table::Cell) -> String {
    cell.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<Vec<_>>().join(" ").trim().to_string()
}

/// The innermost visible bookmark around the caret in its paragraph; empty when there is none.
fn bookmark_at_caret(app: &WordApp) -> String {
    let at = &app.session.sel.focus;
    let Some(para) = app.session.doc.para_at(at) else { return String::new() };
    let mut open: Vec<&str> = Vec::new();
    for (off, object) in para.objects_with_offsets() {
        match object {
            InlineObject::BookmarkStart { name } if off <= at.off && !name.starts_with('_') => open.push(name),
            InlineObject::BookmarkEnd { name } if off < at.off => open.retain(|n| n != name),
            _ => {}
        }
    }
    open.last().map(|n| n.to_string()).unwrap_or_default()
}

/// The document's bookmarks, each once: by name, or in document order.
fn bookmark_names(doc: &doc4me_doc::Document, by_location: bool, hidden: bool) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut names: Vec<String> =
        doc.bookmarks().into_iter().map(|(n, _)| n).filter(|n| (hidden || !n.starts_with('_')) && seen.insert(n.clone())).collect();
    if !by_location {
        names.sort_by_key(|n| n.to_lowercase());
    }
    names.truncate(MAX_LISTED);
    names
}

/// The formula offered for the caret's cell, from the numbers beside it; `None` outside a table.
fn suggested_formula(app: &WordApp) -> Option<String> {
    let s = &app.session;
    let (path, row, col) = s.sel.focus.path.cell()?;
    let table = s.doc.table(s.sel.focus.story, &path)?;
    let lang = doc4me_engine::cmd::default_lang(s);
    let number = |r: Option<usize>, c: Option<usize>| {
        r.zip(c).and_then(|(r, c)| table.rows.get(r)?.cells.get(c)).is_some_and(|cell| parse_number(&cell_text(cell), lang.as_deref()).is_some())
    };
    Some(
        if number(row.checked_sub(1), Some(col)) {
            "=SUM(ABOVE)"
        } else if number(Some(row), col.checked_sub(1)) {
            "=SUM(LEFT)"
        } else {
            "="
        }
        .to_string(),
    )
}

/// The formula with its number format, as `table.formula` takes them.
fn formula_text(formula: &str, format: &str) -> String {
    let format = format.trim().replace('"', "");
    if format.is_empty() { formula.trim().to_string() } else { format!("{} \\# \"{format}\"", formula.trim()) }
}

/// Put `NAME()` after the formula, which starts with `=`.
fn paste_function(formula: &mut String, name: &str) {
    if formula.trim().is_empty() {
        *formula = "=".into();
    }
    formula.push_str(name);
    formula.push_str("()");
}

/// A list of names to pick from; returns the picked one.
fn name_list(ui: &mut Ui, names: &[String], current: &str, empty: &str) -> Option<String> {
    let mut picked = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(180.0).min_scrolled_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
            if names.is_empty() {
                ui.label(egui::RichText::new(empty).weak());
            }
            for name in names {
                if ui.pick_label(name == current, name).clicked() {
                    picked = Some(name.clone());
                }
            }
        });
    });
    picked
}

/// Run `id`, telling a refusal in the status bar; true when it went through.
fn run(app: &mut WordApp, id: &str, params: Value) -> bool {
    match app.run(id, params) {
        Ok(_) => true,
        Err(e) => {
            app.status(e);
            false
        }
    }
}

/// OK / Cancel; returns (ok, cancel).
fn buttons(ui: &mut Ui, enabled: bool) -> (bool, bool) {
    crate::dialogs_insert::buttons(ui, "OK", "Cancel", enabled)
}

/// Draw the dialog's body; true closes it.
pub fn body(app: &mut WordApp, ui: &mut Ui, d: &mut ToolDialog) -> bool {
    match d {
        ToolDialog::Bookmark { name, by_location, hidden } => bookmark(app, ui, name, by_location, hidden),
        ToolDialog::Macros { name } => macros(app, ui, name),
        ToolDialog::Formula { formula, format } => {
            crate::rtl::Grid::new("table_formula").num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
                let label = ui.label(tl!("Formula:"));
                ui.add(text_line(formula).desired_width(220.0).char_limit(1_000)).labelled_by(label.id);
                ui.end_row();
                let label = ui.label(tl!("Number format:"));
                egui::ComboBox::from_id_salt("formula_format")
                    .selected_text(if format.is_empty() { tl!("None") } else { format.as_str() })
                    .show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            ui.pick_value(format, String::new(), tl!("None"));
                            for f in NUMBER_FORMATS {
                                ui.pick_value(format, f.to_string(), f);
                            }
                        }),
                    )
                    .response
                    .labelled_by(label.id);
                ui.end_row();
                let label = ui.label(tl!("Paste function:"));
                egui::ComboBox::from_id_salt("formula_function")
                    .selected_text("")
                    .show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for f in FUNCTIONS {
                                if ui.pick_label(false, f).clicked() {
                                    paste_function(formula, f);
                                }
                            }
                        }),
                    )
                    .response
                    .labelled_by(label.id);
                ui.end_row();
            });
            let typed = formula.trim();
            let (ok, cancel) = buttons(ui, typed.strip_prefix('=').is_some_and(|f| !f.trim().is_empty()));
            cancel || (ok && run(app, "table.formula", json!({"formula": formula_text(formula, format)})))
        }
        ToolDialog::Sort { column, descending, header, headers } => {
            let shown = |at: usize| match headers.get(at).filter(|h| *header && !h.is_empty()) {
                Some(h) => h.chars().take(60).collect(),
                None => crate::i18n::fmt(tl!("Column {n}"), &[("n", &(at + 1).to_string())]),
            };
            ui.horizontal(|ui| {
                let label = ui.label(tl!("Sort by"));
                egui::ComboBox::from_id_salt("table_sort_column")
                    .selected_text(shown(*column))
                    .show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for at in 0..headers.len() {
                                ui.pick_value(column, at, shown(at));
                            }
                        }),
                    )
                    .response
                    .labelled_by(label.id);
            });
            ui.horizontal(|ui| {
                ui.radio_value(descending, false, tl!("Ascending"));
                ui.radio_value(descending, true, tl!("Descending"));
            });
            ui.checkbox(header, tl!("Header Row"));
            let (ok, cancel) = buttons(ui, true);
            cancel || (ok && run(app, "table.sort", json!({"column": *column, "descending": *descending, "header": *header})))
        }
    }
}

/// Add closes the dialog; Delete and Go To leave it open.
fn bookmark(app: &mut WordApp, ui: &mut Ui, name: &mut String, by_location: &mut bool, hidden: &mut bool) -> bool {
    let names = bookmark_names(&app.session.doc, *by_location, *hidden);
    let label = ui.label(tl!("Bookmark name:"));
    ui.add(text_line(name).desired_width(300.0).char_limit(40)).labelled_by(label.id);
    if let Some(picked) = name_list(ui, &names, name.trim(), tl!("The document has no bookmarks yet.")) {
        *name = picked;
    }
    ui.horizontal(|ui| {
        ui.label(tl!("Sort by"));
        ui.radio_value(by_location, false, tl!("Name"));
        ui.radio_value(by_location, true, tl!("Location"));
    });
    ui.checkbox(hidden, tl!("Hidden bookmarks"));
    let typed = name.trim().to_string();
    let listed = names.contains(&typed);
    let mut close = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if crate::dialog_keys::answered(&ui.add_enabled(bookmark_name_ok(&typed), primary_button(ui, tl!("Add")))) {
            close = run(app, "insert.bookmark", json!({"name": typed}));
        }
        if ui.add_enabled(listed, egui::Button::new(tl!("Delete"))).clicked() && run(app, "insert.deleteBookmark", json!({"name": typed})) {
            name.clear();
        }
        if ui.add_enabled(listed, egui::Button::new(tl!("Go To"))).clicked() {
            run(app, "edit.goto", json!({"bookmark": typed}));
        }
        close |= ui.button(tl!("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
    });
    close
}

/// Run and Record close the dialog; Delete leaves it open. A name in use can't be recorded over.
fn macros(app: &mut WordApp, ui: &mut Ui, name: &mut String) -> bool {
    let names: Vec<String> = app.session.macros.keys().take(MAX_LISTED).cloned().collect();
    let label = ui.label(tl!("Macro name:"));
    ui.add(text_line(name).desired_width(300.0).char_limit(80)).labelled_by(label.id);
    if let Some(picked) = name_list(ui, &names, name, tl!("There are no macros yet. Record one to add it here.")) {
        *name = picked;
    }
    let listed = names.contains(name);
    let recording = app.session.recording.is_some();
    let mut close = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if crate::dialog_keys::answered(&ui.add_enabled(listed && !recording, primary_button(ui, tl!("Run")))) {
            close = run(app, "tools.macros", json!({"run": name}));
        }
        if ui.add_enabled(listed, egui::Button::new(tl!("Delete"))).clicked() && run(app, "tools.macros", json!({"delete": name})) {
            name.clear();
        }
        if recording {
            if ui.button(tl!("Stop Recording")).clicked() {
                close = run(app, "tools.recordMacro", json!({}));
            }
        } else if ui.add_enabled(!name.trim().is_empty() && !listed, egui::Button::new(tl!("Record…"))).clicked() {
            let new = name.trim().to_string();
            close = run(app, "tools.recordMacro", json!({"name": new}));
            if close {
                app.status(crate::i18n::fmt(tl!("Recording “{name}”. Open Macros again to stop."), &[("name", &new)]));
            }
        }
        close |= ui.button(tl!("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
    });
    close
}

#[cfg(test)]
mod tests {
    use doc4me_engine::Session;
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::*;
    use crate::Services;
    use crate::dialogs::Dialog;

    type H = egui_kittest::Harness<'static, WordApp>;

    fn harness(a: WordApp) -> H {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h
    }

    fn app(text: &str) -> WordApp {
        WordApp::new(Session::new(doc4me_doc::Document::from_text(text)), Services::default())
    }

    fn tool(h: &H) -> Option<&ToolDialog> {
        match &h.state().dialog {
            Some(Dialog::Tools(d)) => Some(d),
            _ => None,
        }
    }

    fn press(h: &mut H, label: &str) {
        // The dialog is drawn last, over a ribbon that may have a button of the same name.
        h.get_all_by_label(label).last().expect("a button").click();
        h.run_steps(4);
    }

    #[test]
    fn bookmarks_are_listed_sorted_gone_to_and_deleted() {
        let mut a = app("Zebra apple mango");
        for (word, name) in [("Zebra", "zebra"), ("apple", "Apple"), ("mango", "_Ref1")] {
            a.run("select.text", json!({"text": word})).unwrap();
            a.run("insert.bookmark", json!({"name": name})).unwrap();
        }
        assert_eq!(bookmark_names(&a.session.doc, false, false), ["Apple", "zebra"]);
        assert_eq!(bookmark_names(&a.session.doc, true, true), ["zebra", "Apple", "_Ref1"]);
        a.run("caret.docEnd", json!({})).unwrap();
        assert_eq!(a.run("insert.bookmark", json!({})).unwrap(), json!({"pending": "bookmark"}));
        let mut h = harness(a);
        press(&mut h, "zebra");
        press(&mut h, "Go To");
        assert!(h.state().session.sel.anchor.off < 8, "{:?}", h.state().session.sel);
        assert!(tool(&h).is_some(), "Go To leaves it open");
        press(&mut h, "Delete");
        assert!(matches!(tool(&h), Some(ToolDialog::Bookmark { name, .. }) if name.is_empty()));
        assert_eq!(bookmark_names(&h.state().session.doc, false, true), ["_Ref1", "Apple"]);
        press(&mut h, "Close");
        assert!(tool(&h).is_none());
    }

    #[test]
    fn a_macro_is_recorded_run_and_deleted_from_its_dialog() {
        let mut a = app("");
        assert_eq!(a.run("tools.macros", json!({})).unwrap(), json!({"pending": "macros"}));
        a.dialog = Some(Dialog::Tools(Box::new(ToolDialog::Macros { name: "Hello".into() })));
        let mut h = harness(a);
        assert!(h.get_all_by_label("Run").last().unwrap().accesskit_node().is_disabled());
        press(&mut h, "Record…");
        assert!(tool(&h).is_none() && h.state().session.recording.is_some());
        h.state_mut().run("text.insert", json!({"text": "Hi "})).unwrap();
        h.state_mut().run("tools.macros", json!({})).unwrap();
        h.run_steps(4);
        press(&mut h, "Stop Recording");
        assert!(h.state().session.recording.is_none());
        h.state_mut().run("tools.macros", json!({})).unwrap();
        h.run_steps(4);
        press(&mut h, "Hello");
        press(&mut h, "Run");
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim_end_matches('\n'), "Hi Hi ");
        h.state_mut().run("tools.macros", json!({})).unwrap();
        h.run_steps(4);
        press(&mut h, "Hello");
        press(&mut h, "Delete");
        assert!(h.state().session.macros.is_empty() && tool(&h).is_some());
    }

    #[test]
    fn the_table_dialogs_start_from_the_table_and_apply() {
        let mut a = app("");
        assert!(open("tableFormula", &a).is_none() && open("tableSort", &a).is_none(), "only in a table");
        a.run("insert.table", json!({"rows": 3, "cols": 2})).unwrap();
        let at = |r: u32, c: u32| json!({"pos": {"story": "body", "path": [0, r, c, 0], "off": 0}});
        for (r, c, text) in [(0, 0, "Name"), (0, 1, "Sum"), (1, 0, "Pear"), (1, 1, "2"), (2, 0, "Fig")] {
            a.run("caret.set", at(r, c)).unwrap();
            a.run("text.insert", json!({"text": text})).unwrap();
        }
        a.run("caret.set", at(2, 1)).unwrap();
        assert_eq!(a.run("table.formula", json!({})).unwrap(), json!({"pending": "tableFormula"}));
        assert!(matches!(open("tableFormula", &a), Some(ToolDialog::Formula { formula, .. }) if formula == "=SUM(ABOVE)"));
        let mut h = harness(a);
        press(&mut h, "OK");
        let text = |h: &H| h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body);
        assert!(tool(&h).is_none() && text(&h).matches('2').count() == 2, "{}", text(&h));
        assert_eq!(h.state_mut().run("table.sort", json!({})).unwrap(), json!({"pending": "tableSort"}));
        h.run_steps(4);
        press(&mut h, "Header Row");
        press(&mut h, "OK");
        let t = text(&h);
        assert!(t.find("Name") < t.find("Fig") && t.find("Fig") < t.find("Pear"), "{t}");
    }

    #[test]
    fn a_function_and_a_number_format_join_the_formula() {
        let mut f = String::new();
        paste_function(&mut f, "MAX");
        assert_eq!(f, "=MAX()");
        assert_eq!(formula_text(" =SUM(ABOVE) ", "0.00"), "=SUM(ABOVE) \\# \"0.00\"");
        assert_eq!(formula_text("=1+1", ""), "=1+1");
    }
}
